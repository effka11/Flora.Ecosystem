//! FCS-2 session state (D36, `fscp_v2.md` §5.3/§5.4).
//!
//! A session is keyed by `sessionId`; the state additionally carries
//! `initiatorDeviceUuid`, `initiatorKeyEpochId` and `responderKeyEpochId`.
//! The wire header never repeats the epochs: an envelope's `keyEpochId` is the
//! sender's own current primary epoch (D36), which [`Self::key_epoch_id_for`]
//! resolves from this state.
//!
//! `compromised_local` pauses outgoing messages of this session only. Successful
//! decrypts reset the consecutive `key_mismatch_suspect` counter; duplicates are
//! rejected by the ratchet before decrypt and must not call
//! [`Self::note_key_mismatch_suspect`] (D37).

use fscp_crypto::v2::{
    MessageKey, RootKey, SecureRandom, X25519Keypair, X25519PublicKey, X25519SecretKey,
};
use uuid::Uuid;

use crate::v2::error::RatchetError;
use crate::v2::pqxdh::{PqxdhInitiatorDerivation, PqxdhResponderDerivation, PqxdhSessionContext};
use crate::v2::ratchet::{RatchetHeader, RatchetState};

/// Consecutive `key_mismatch_suspect` results before `compromised_local`
/// (`fscp_v2.md` §5.3).
pub const FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD: u8 = 3;

/// Direction of one directed session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2SessionRole {
    /// This device initiated the PQXDH handshake.
    Initiator,
    /// This device answered the PQXDH handshake.
    Responder,
}

/// Session lifecycle (`fscp_v2.md` §5.4); `uninitialized` is the absence of
/// [`FscpV2SessionState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2SessionStatus {
    /// Normal send/receive.
    Ready,
    /// Outgoing messages of this session are paused until a new handshake.
    CompromisedLocal,
}

/// One directed FCS-2 session.
pub struct FscpV2SessionState {
    context: PqxdhSessionContext,
    role: FscpV2SessionRole,
    ratchet: RatchetState,
    status: FscpV2SessionStatus,
    consecutive_key_mismatches: u8,
}

impl FscpV2SessionState {
    pub(crate) fn initiator(
        context: PqxdhSessionContext,
        root_key: RootKey,
        ratchet_keypair: X25519Keypair,
        responder_signed_pre_key_dh_public: X25519PublicKey,
    ) -> Result<Self, RatchetError> {
        let ratchet = RatchetState::initiator(
            context.session_id().to_owned(),
            root_key,
            ratchet_keypair,
            responder_signed_pre_key_dh_public,
        )?;
        Ok(Self::new(context, FscpV2SessionRole::Initiator, ratchet))
    }

    pub(crate) fn responder(
        context: PqxdhSessionContext,
        root_key: RootKey,
        signed_pre_key_dh_secret_key: &X25519SecretKey,
        initiator_ratchet_dh_public: X25519PublicKey,
    ) -> Result<Self, RatchetError> {
        let keypair = X25519Keypair::from_secret(X25519SecretKey::from_bytes(
            *signed_pre_key_dh_secret_key.as_bytes(),
        ));
        let ratchet = RatchetState::responder(
            context.session_id().to_owned(),
            root_key,
            keypair,
            initiator_ratchet_dh_public,
        )?;
        Ok(Self::new(context, FscpV2SessionRole::Responder, ratchet))
    }

    fn new(context: PqxdhSessionContext, role: FscpV2SessionRole, ratchet: RatchetState) -> Self {
        Self {
            context,
            role,
            ratchet,
            status: FscpV2SessionStatus::Ready,
            consecutive_key_mismatches: 0,
        }
    }

    /// Restore a `ready` session from a §10.1 ratchet-state backup.
    ///
    /// The backup carries only the ratchet; the D36 context (session id, both
    /// epochs and the initiator device) and the direction are reconstructed by
    /// the caller from the owning session record.
    pub(crate) fn from_restored_ratchet(
        ratchet: RatchetState,
        initiator_device_uuid: Uuid,
        initiator_key_epoch_id: Uuid,
        responder_key_epoch_id: Uuid,
        role: FscpV2SessionRole,
    ) -> Self {
        let context = PqxdhSessionContext::new(
            ratchet.session_id().to_owned(),
            initiator_device_uuid,
            initiator_key_epoch_id,
            responder_key_epoch_id,
        );
        Self::new(context, role, ratchet)
    }

    /// D36 binding: `sessionId`, `initiatorDeviceUuid` and both epochs.
    #[must_use]
    pub fn context(&self) -> &PqxdhSessionContext {
        &self.context
    }

    /// `sessionId` — the storage key of this session.
    #[must_use]
    pub fn session_id(&self) -> &str {
        self.context.session_id()
    }

    /// Initiator device (A) of the handshake.
    #[must_use]
    pub fn initiator_device_uuid(&self) -> Uuid {
        self.context.initiator_device_uuid()
    }

    /// Direction of this directed session.
    #[must_use]
    pub fn role(&self) -> FscpV2SessionRole {
        self.role
    }

    /// Current lifecycle status.
    #[must_use]
    pub fn status(&self) -> FscpV2SessionStatus {
        self.status
    }

    /// Outgoing messages are allowed only while `ready`.
    #[must_use]
    pub fn can_send(&self) -> bool {
        self.status == FscpV2SessionStatus::Ready
    }

    /// Consecutive `key_mismatch_suspect` count.
    #[must_use]
    pub fn consecutive_key_mismatches(&self) -> u8 {
        self.consecutive_key_mismatches
    }

    /// Epoch of the participant that sent (D36: envelope epoch = sender).
    #[must_use]
    pub fn key_epoch_id_for(&self, role: FscpV2SessionRole) -> Uuid {
        match role {
            FscpV2SessionRole::Initiator => self.context.initiator_key_epoch_id(),
            FscpV2SessionRole::Responder => self.context.responder_key_epoch_id(),
        }
    }

    /// Derive the next outgoing message key and header.
    ///
    /// # Errors
    ///
    /// [`RatchetError::SessionCompromised`] when `compromised_local` paused
    /// this session; otherwise the ratchet errors.
    pub fn next_sending_message_key<R>(
        &mut self,
        rng: &mut R,
    ) -> Result<(RatchetHeader, MessageKey), RatchetError>
    where
        R: SecureRandom + ?Sized,
    {
        if !self.can_send() {
            return Err(RatchetError::SessionCompromised);
        }
        self.ratchet.next_sending_message_key(rng)
    }

    /// Resolve the message key for an inbound header.
    ///
    /// # Errors
    ///
    /// The ratchet errors; duplicates do not change the state.
    pub fn receive_message_key<R>(
        &mut self,
        header: &RatchetHeader,
        rng: &mut R,
    ) -> Result<MessageKey, RatchetError>
    where
        R: SecureRandom + ?Sized,
    {
        self.ratchet.receive_message_key(header, rng)
    }

    /// Count one `key_mismatch_suspect` and flip to `compromised_local` at the
    /// threshold. Duplicates must be dropped before this call (D37).
    pub fn note_key_mismatch_suspect(&mut self) -> FscpV2SessionStatus {
        self.consecutive_key_mismatches = self.consecutive_key_mismatches.saturating_add(1);
        if self.consecutive_key_mismatches >= FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD {
            self.status = FscpV2SessionStatus::CompromisedLocal;
        }
        self.status
    }

    /// Reset the mismatch counter after a successful decrypt.
    pub fn note_decrypted(&mut self) {
        self.consecutive_key_mismatches = 0;
    }

    /// Read-only ratchet view (counters, skipped keys, classification).
    #[must_use]
    pub fn ratchet(&self) -> &RatchetState {
        &self.ratchet
    }
}

impl core::fmt::Debug for FscpV2SessionState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2SessionState")
            .field("context", &self.context)
            .field("role", &self.role)
            .field("status", &self.status)
            .field(
                "consecutive_key_mismatches",
                &self.consecutive_key_mismatches,
            )
            .finish_non_exhaustive()
    }
}

impl PqxdhInitiatorDerivation {
    /// Build the initiator session state from §4 step 6.
    ///
    /// # Errors
    ///
    /// [`RatchetError::Crypto`] on a low-order signed pre-key point or a KDF
    /// failure.
    pub fn into_initiator_session(
        self,
        ratchet_dh_keypair: X25519Keypair,
    ) -> Result<FscpV2SessionState, RatchetError> {
        FscpV2SessionState::initiator(
            self.context,
            self.root_key,
            ratchet_dh_keypair,
            self.responder_signed_pre_key_dh_public_key,
        )
    }
}

impl PqxdhResponderDerivation {
    /// Build the responder session state from §4 step 7 once the first
    /// `ratchetHeader.dhPublic` is known.
    ///
    /// # Errors
    ///
    /// [`RatchetError::Crypto`] on a low-order ratchet point or a KDF failure.
    pub fn into_responder_session(
        self,
        signed_pre_key_dh_secret_key: &X25519SecretKey,
        initiator_ratchet_dh_public: X25519PublicKey,
    ) -> Result<FscpV2SessionState, RatchetError> {
        FscpV2SessionState::responder(
            self.context,
            self.root_key,
            signed_pre_key_dh_secret_key,
            initiator_ratchet_dh_public,
        )
    }
}
