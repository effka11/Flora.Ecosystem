//! FCS-2 (`fscp_v2.md`) client storage ports and orchestration (`FCS2-3b-1`).
//!
//! The I/O-free kernel (`fscp_client::v2`) owns every crypto/session/replay
//! decision; this module owns the *side effects* those decisions need and
//! exposes them as named ports, exactly like [`crate::KeyStorage`] does for
//! the v1 profile:
//!
//! - [`FscpV2ReplayStore`] — persisted exact-replay records and consumed
//!   ratchet positions, consulted **before** unwrap/decrypt (D37).
//! - [`FscpV2OutboxStore`] — the exact `fscp2:` wire kept until ack, so a
//!   retry of the same `messageUuid` never re-signs (§7.16a).
//! - [`FscpV2DeviceStore`] — the device bundle records and the *sealed* account
//!   identity material (D38).
//!
//! # Storage rules
//!
//! Production implementations are host adapters only: a sealed vault / native
//! secure store (`flora-client-native`, `flora-client-ffi`) or an encrypted
//! IndexedDB profile (`flora-client-web`). This crate defines the ports and
//! never persists anything itself. `localStorage`/`sessionStorage` are not an
//! implementation: plaintext private keys and the replay/outbox state must not
//! live where any same-origin script can read them. There is deliberately no
//! in-memory default implementation in production code — a caller that wants
//! one must write it explicitly (the tests do).
//!
//! # Async without a runtime
//!
//! Port methods are `-> impl Future` (RPITIT), the orchestrators are
//! `async fn`, and the crate keeps no `tokio`/`futures` dependency, matching
//! the rest of `flora-client-fscp`.

use std::error::Error;

use fscp_client::v2::{
    BuiltDmEnvelopeV2, DmEnvelopeInputV2, EnvelopeError, InboundRejectV2, InboundReplayRejectionV2,
    InboundReplayVerdictV2, MessageEnvelopeV2, OutboundError, PendingDeviceBundleV2,
    PqxdhInitiatorInput, PqxdhResponderInput, RecipientV2, build_dm_envelope_v2,
    classify_inbound_replay_v2, derive_pqxdh_initiator, derive_pqxdh_responder,
    inbound_gate_from_verdict_v2, inbound_replay_keys_v2, retry_wire_v2, send_retry_action_v2,
    stored_inbound_result_v2,
};

// The port payload types a platform adapter must name to implement
// [`FscpV2ReplayStore`]/[`FscpV2OutboxStore`]. Re-exported so clients reach the kernel through
// this orchestration crate instead of adding a direct `fscp-client` edge (`architecture.md`
// §8.1).
pub use fscp_client::v2::{
    ActiveDeviceBundleV2, EnvelopeRecipientPolicyV2, EnvelopeSignerV2,
    FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD, FscpV2SessionRole, FscpV2SessionState,
    FscpV2SessionStatus, HandshakeInputV2, InboundReplayKeysV2, MessageReplayKeyV2,
    OpenedDmEnvelopeV2, OwnEnvelopeRecipientV2, PersistedOutboundSendV2, PqxdhError, RatchetError,
    RatchetHeader, RatchetPositionV2, RecipientEnvelopeInputV2, ResponderOneTimePreKey,
    SafetyNumberError, SafetyNumberIdentityV2, SafetyNumberV2, SendAttemptOutcomeV2,
    SendRetryActionV2, SenderDeviceStatusV2, SenderInboundStateV2, StateBackupError,
    StoredInboundResultV2, VerifiedDmEnvelopeV2, decode_base64url_strict_v2, encode_base64url_v2,
    open_verified_dm_envelope_v2, recipient_entry_for_device_v2,
    restore_session_from_ratchet_state_v2, restore_session_from_ratchet_state_with_role_v2,
    safety_number_v2, verify_dm_envelope_v2,
};
// D54 account-identity binding surface: hosts compare a sender bundle against
// cached/registry anchors and act on the verdict. Re-exported so platform
// adapters reach the kernel through this crate (`architecture.md` §8.1).
pub use fscp_client::v2::{
    AccountIdentityPublicV2, IdentityBindingVerdictV2, IdentityVerdictActionV2,
    SenderBundleCheckV2, SenderBundleError, SenderBundleVerdictV2, check_sender_device_bundle_v2,
    classify_account_identity_binding_v2, identity_verdict_action_v2,
};
pub use fscp_client::v2::{
    DeviceApproveApproverStatusV2, DeviceApproveApproverV2, DeviceApproveError,
    DeviceApproveHalvesV2, DeviceApproveInputV2, DeviceApproveRecordV2, DeviceApproveSignerV2,
    DeviceApproveTargetV2, build_device_approve_v2,
};
// `EnvelopeRecipientPolicyV2` names these per-device entries; hosts build the
// policy snapshot, so the entry type is part of the same public surface.
use fscp_core::v2::EnvelopeErrorV2;
pub use fscp_core::v2::{
    DeviceKeyRefV2, FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES, conversation_uuid_dm_v2,
};
// The §3.4 device request proof header DTO and nonce length are kernel-owned; hosts draw the
// nonce from their OS source and send the closed header object the server verifies.
pub use fscp_core::v2::{
    DeviceRequestProofHeaderV2, device_proof::DEVICE_REQUEST_PROOF_NONCE_BYTES_V2,
    parse_device_request_proof_header_v2,
};
// The RNG trait and the key/ciphertext types the v2 orchestration signatures name. Adapters bound
// their own RNG wrapper on the trait and name the crypto types through this crate, without adding
// a direct `fscp-crypto` edge (`architecture.md` §8.1).
pub use fscp_crypto::v2::{
    ML_KEM_768_SHARED_SECRET_BYTES, MlKem768Ciphertext, MlKem768DecapsulationKey, SecureRandom,
    V2CryptoError, X25519_SECRET_KEY_BYTES, X25519Keypair, X25519PublicKey, X25519SecretKey,
    random_bytes_v2,
};
use serde_json::Value;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Persisted store bounds
// ---------------------------------------------------------------------------
//
// Shared by the web and native v2 codecs and stores so no persisted document can grow without a
// ceiling. Decoding and encoding reject a state outside these bounds instead of allocating an
// unbounded payload; the two replay collections are additionally pruned at write time so normal
// use always stays within them.

/// Maximum stored inbound replay results; the oldest entry is evicted first at write time.
pub const FSCP_V2_MAX_STORED_INBOUND: usize = 512;
/// Maximum consumed ratchet positions kept in a store.
pub const FSCP_V2_MAX_RATCHET_POSITIONS: usize = 16_384;
/// Maximum pending outbound sends kept in the outbox.
pub const FSCP_V2_MAX_OUTBOX_SENDS: usize = 1_024;
/// Maximum directed sessions kept in a store.
pub const FSCP_V2_MAX_STORED_SESSIONS: usize = 4_096;
/// Maximum session metadata records kept in a store.
pub const FSCP_V2_MAX_SESSION_METADATA: usize = 4_096;
/// Maximum device bundle records kept in a store.
pub const FSCP_V2_MAX_DEVICE_RECORDS: usize = 2_048;
/// Maximum host-sealed account identity blobs kept in a store.
pub const FSCP_V2_MAX_SEALED_IDENTITIES: usize = 256;
/// Maximum applied epoch materials kept in a store.
pub const FSCP_V2_MAX_APPLIED_EPOCHS: usize = 256;
/// Maximum D54 sender identity anchors kept by one store (never evicted: a dropped anchor
/// would weaken rebind detection).
pub const FSCP_V2_MAX_IDENTITY_ANCHORS: usize = 8_192;
/// Maximum size in bytes of one persisted v2 state document.
pub const FSCP_V2_MAX_STATE_BYTES: usize = 32 * 1024 * 1024;

use crate::keys::normalize_owner;
use crate::v2_material::{FscpV2DeviceMaterialV2, FscpV2MaterialSessionError};

// ---------------------------------------------------------------------------
// Ports
// ---------------------------------------------------------------------------

/// Persisted exact-replay store for FCS-2 inbound messages.
///
/// The two lookups are exactly the §5.3/§6.5 duplicate keys. The orchestrator
/// consults them before any unwrap; a stored result is returned as-is even if
/// the sender device is now `pending`/`revoked`, its epoch rotated or its
/// `bundleRevision` window evicted (D37/D42).
///
/// Implementations persist durably across restarts. A process-local map is only
/// acceptable as a test double.
pub trait FscpV2ReplayStore {
    /// Store failure.
    type Error: Error + 'static;

    /// Stored result of `(senderDeviceUuid, messageUuid)`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_stored_inbound(
        &self,
        key: &MessageReplayKeyV2,
    ) -> impl Future<Output = Result<Option<StoredInboundResultV2>, Self::Error>>;

    /// Persist the first accepted result for its two replay keys.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_stored_inbound(
        &mut self,
        result: &StoredInboundResultV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Whether `(sessionId, dhPublic, n)` was already consumed.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn has_ratchet_position(
        &self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<bool, Self::Error>>;

    /// Mark `(sessionId, dhPublic, n)` consumed.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_ratchet_position(
        &mut self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

/// Persisted outbound send, kept byte-for-byte until ack (§7.16a).
pub trait FscpV2OutboxStore {
    /// Store failure.
    type Error: Error + 'static;

    /// The pending send for `message_uuid`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_pending_send(
        &self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<PersistedOutboundSendV2>, Self::Error>>;

    /// Persist a freshly built wire before the first send attempt.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_pending_send(
        &mut self,
        send: &PersistedOutboundSendV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Drop the stored wire after ack (or after a `recipients_incomplete`
    /// rebuild made it unreusable).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn clear_pending_send(
        &mut self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

/// Device bundle and sealed account-identity storage (D30/D38).
///
/// The bundle record is public material (the published `UserDeviceKey` v2).
/// Account identity private halves cross this port only as
/// [`SealedAccountIdentityV2`]: the host seals them with the platform keystore
/// before `put` and unseals them only inside its own signing adapter.
pub trait FscpV2DeviceStore {
    /// Store failure.
    type Error: Error + 'static;

    /// Stored device record for `device_uuid`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_device_record(
        &self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2StoredDeviceRecord>, Self::Error>>;

    /// Persist a device record (pending or active bundle).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_device_record(
        &mut self,
        owner_norm: &str,
        record: &FscpV2StoredDeviceRecord,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Remove a device record (revoke/re-enroll).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn delete_device_record(
        &mut self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Sealed account identity material for `key_epoch_id`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_sealed_account_identity(
        &self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
    ) -> impl Future<Output = Result<Option<SealedAccountIdentityV2>, Self::Error>>;

    /// Persist sealed account identity material.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_sealed_account_identity(
        &mut self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
        sealed: &SealedAccountIdentityV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

// ---------------------------------------------------------------------------
// Directed-session persistence (FCS2-5b)
// ---------------------------------------------------------------------------

/// Persisted state of one directed session.
///
/// The §10.1 `state` object is the ratchet backup form; the record adds the
/// owning device (the backup carries it in `conversationSessions[]`) and the
/// local lifecycle (`status` and the mismatch counter), which the backup format
/// does not carry. `role` is the live session direction: one browser or
/// installation can enroll two accounts under the same device id, so
/// `own_device_uuid == initiator_device_uuid` alone cannot tell an initiator
/// from a responder and the direction must be stored explicitly.
///
/// A `compromised_local` record is never restored: the caller re-handshakes
/// instead (D37/§5.4). [`FscpV2SessionRecordV2::into_session`] enforces that.
#[derive(Clone, PartialEq)]
pub struct FscpV2SessionRecordV2 {
    /// `sessionId` (base64url, 32 bytes) — the storage key.
    pub session_id: String,
    /// Device owned by this side.
    pub own_device_uuid: Uuid,
    /// Direction of this side in the session.
    pub role: FscpV2SessionRole,
    /// §10.1 `state` object; re-validated on restore.
    pub state: Value,
    /// Lifecycle at the time of persistence.
    pub status: FscpV2SessionStatus,
    /// Consecutive `key_mismatch_suspect` results at the time of persistence.
    pub consecutive_key_mismatches: u8,
}

impl FscpV2SessionRecordV2 {
    /// Snapshot a live session for `own_device_uuid`.
    ///
    /// # Errors
    ///
    /// [`StateBackupError::Malformed`] when the session direction contradicts
    /// an initiator-owned snapshot (an initiator record must own the initiator
    /// device id) or the ratchet state cannot be exported.
    pub fn from_session(
        own_device_uuid: Uuid,
        session: &FscpV2SessionState,
    ) -> Result<Self, StateBackupError> {
        let role = session.role();
        let role_matches = match role {
            FscpV2SessionRole::Initiator => own_device_uuid == session.initiator_device_uuid(),
            // A responder may carry the initiator's device id: two accounts of
            // one browser or installation share the device id, and the live
            // session's direction, not the id comparison, is authoritative.
            FscpV2SessionRole::Responder => true,
            _ => false,
        };
        if !role_matches {
            return Err(StateBackupError::Malformed(
                "ownDeviceUuid contradicts the session role",
            ));
        }
        Ok(Self {
            session_id: session.session_id().to_owned(),
            own_device_uuid,
            role,
            state: session.ratchet_state_json_v2()?,
            status: session.status(),
            consecutive_key_mismatches: session.consecutive_key_mismatches(),
        })
    }

    /// Convert one §10.1 `conversationSessions[]` object to a persisted record
    /// and validate it without touching any store.
    ///
    /// `ownDeviceUuid` and `sessionIdBase64Url` come from the record around the
    /// base64url-encoded canonical `ratchetStateBase64Url` JSON, which becomes
    /// `state`. The record starts `Ready` with zero mismatches, as a recovered
    /// session does, and is validated through [`Self::into_session`] before it
    /// is returned, so a malformed ratchet state is refused before any caller
    /// can commit it.
    ///
    /// # Errors
    ///
    /// [`StateBackupError::Malformed`] when a field is missing or not the
    /// expected shape, the state is not base64url JSON, or [`Self::into_session`]
    /// rejects the reconstructed session.
    pub fn from_backup_json_v2(value: &Value) -> Result<Self, StateBackupError> {
        let object = value
            .as_object()
            .ok_or(StateBackupError::Malformed("conversationSession"))?;
        let own_device_raw = object
            .get("ownDeviceUuid")
            .and_then(Value::as_str)
            .ok_or(StateBackupError::Malformed("ownDeviceUuid"))?;
        let own_device_uuid = Uuid::parse_str(own_device_raw)
            .map_err(|_| StateBackupError::Malformed("ownDeviceUuid"))?;
        if own_device_uuid.to_string() != own_device_raw {
            return Err(StateBackupError::Malformed("ownDeviceUuid"));
        }
        let session_id = object
            .get("sessionIdBase64Url")
            .and_then(Value::as_str)
            .ok_or(StateBackupError::Malformed("sessionIdBase64Url"))?;
        let state_encoded = object
            .get("ratchetStateBase64Url")
            .and_then(Value::as_str)
            .ok_or(StateBackupError::Malformed("ratchetStateBase64Url"))?;
        let state_bytes = decode_base64url_strict_v2(state_encoded)
            .map_err(|_| StateBackupError::Malformed("ratchetStateBase64Url"))?;
        let state: Value = serde_json::from_slice(&state_bytes)
            .map_err(|_| StateBackupError::Malformed("ratchetStateBase64Url"))?;
        // The backup format carries no direction: it is inferred from the
        // initiator device id, as [`restore_session_from_ratchet_state_v2`]
        // does. A persisted record keeps its own explicit role.
        let role = match state
            .get("initiatorDeviceUuid")
            .and_then(Value::as_str)
            .and_then(|raw| Uuid::parse_str(raw).ok())
        {
            Some(initiator) if initiator == own_device_uuid => FscpV2SessionRole::Initiator,
            _ => FscpV2SessionRole::Responder,
        };
        let record = Self {
            session_id: session_id.to_owned(),
            own_device_uuid,
            role,
            state,
            status: FscpV2SessionStatus::Ready,
            consecutive_key_mismatches: 0,
        };
        record.into_session()?;
        Ok(record)
    }

    /// Rebuild the live session.
    ///
    /// # Errors
    ///
    /// [`StateBackupError::Malformed`] when the record is a compromised
    /// session, `sessionId` differs from the state, or the counter contradicts
    /// the stored status.
    pub fn into_session(&self) -> Result<FscpV2SessionState, StateBackupError> {
        if self.status != FscpV2SessionStatus::Ready {
            return Err(StateBackupError::Malformed(
                "a compromised session is not restorable",
            ));
        }
        if self.consecutive_key_mismatches >= FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD {
            return Err(StateBackupError::Malformed(
                "the mismatch counter implies a compromised session",
            ));
        }
        let mut session = restore_session_from_ratchet_state_with_role_v2(&self.state, self.role)?;
        if session.session_id() != self.session_id {
            return Err(StateBackupError::Malformed(
                "sessionId differs from the ratchet state",
            ));
        }
        for _ in 0..self.consecutive_key_mismatches {
            session.note_key_mismatch_suspect();
        }
        Ok(session)
    }
}

impl core::fmt::Debug for FscpV2SessionRecordV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2SessionRecordV2")
            .field("session_id", &self.session_id)
            .field("own_device_uuid", &self.own_device_uuid)
            .field("role", &self.role)
            .field("status", &self.status)
            .field(
                "consecutive_key_mismatches",
                &self.consecutive_key_mismatches,
            )
            .finish_non_exhaustive()
    }
}

/// Persisted directed sessions (D36 state, platform-sealed storage).
///
/// Production implementations are host adapters: a sealed vault / native
/// secure store or an encrypted IndexedDB profile. The §10.1 state carries
/// ratchet private material, so a plaintext `localStorage` record is not an
/// implementation (D38).
pub trait FscpV2SessionStore {
    /// Store failure.
    type Error: Error + 'static;

    /// Record for `session_id`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_session(
        &self,
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Option<FscpV2SessionRecordV2>, Self::Error>>;

    /// Persist a session snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_session(
        &mut self,
        owner_norm: &str,
        record: &FscpV2SessionRecordV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Remove a session (re-handshake, revoke or epoch reset).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn delete_session(
        &mut self,
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

// ---------------------------------------------------------------------------
// Stored values
// ---------------------------------------------------------------------------

/// Server-side lifecycle of a device (`pending|active|revoked`), stored beside
/// the bundle because `status` is not part of the signed bundle (§3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2StoredDeviceStatus {
    /// Registered, awaiting approve; never used for handshake.
    Pending,
    /// Approved with account identity transfer; may handshake.
    Active,
    /// Revoked.
    Revoked,
}

impl FscpV2StoredDeviceStatus {
    /// The wire literal.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Revoked => "revoked",
        }
    }
}

/// One persisted device bundle record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StoredDeviceRecord {
    /// `deviceUuid`.
    pub device_uuid: Uuid,
    /// `keyEpochId`.
    pub key_epoch_id: Uuid,
    /// Server lifecycle status.
    pub status: FscpV2StoredDeviceStatus,
    /// The exact published `UserDeviceKey` v2 (pending or active).
    pub bundle: Value,
}

/// Account identity private halves, sealed by the host before storage.
///
/// The bytes are whatever the platform's sealed vault/secure store produced
/// (AEAD under a non-exportable keystore key, an OS keychain blob, ...). This
/// crate never inspects, decrypts or logs them, and never holds plaintext
/// identity private keys.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedAccountIdentityV2 {
    sealed: Vec<u8>,
}

impl SealedAccountIdentityV2 {
    /// Wrap host-sealed bytes.
    ///
    /// The caller guarantees the bytes are already sealed; passing plaintext
    /// key material here violates the D38 storage rule.
    #[must_use]
    pub fn from_host_sealed(sealed: Vec<u8>) -> Self {
        Self { sealed }
    }

    /// Sealed bytes, for the host's own unseal adapter.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.sealed
    }

    /// Consume and return the sealed bytes.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.sealed
    }
}

impl core::fmt::Debug for SealedAccountIdentityV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SealedAccountIdentityV2(<sealed>)")
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Failure of the inbound replay gate or of storing an opened message.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2InboundError<E>
where
    E: Error + 'static,
{
    /// The wire is structurally broken or has no entry for this device.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// A fresh wire failed a sender-credential check.
    #[error(transparent)]
    Rejected(#[from] InboundRejectV2),
    /// A stored `messageUuid` carries a different wire.
    #[error(transparent)]
    Replay(#[from] InboundReplayRejectionV2),
    /// The replay store failed.
    #[error(transparent)]
    Storage(E),
}

/// Failure of the outbound persistence/retry orchestration.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2OutboundError<E>
where
    E: Error + 'static,
{
    /// The send has no persisted wire (never built, or already cleared).
    #[error("FSCP v2 outbound: message {message_uuid} has no persisted wire")]
    MissingPersistedSend {
        /// Message looked up.
        message_uuid: Uuid,
    },
    /// The kernel rejected the retry policy.
    #[error(transparent)]
    Policy(#[from] OutboundError),
    /// The outbox store failed.
    #[error(transparent)]
    Storage(E),
}

/// Failure of the device-material import.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2DeviceError<E>
where
    E: Error + 'static,
{
    /// The bundle failed verification (v1, wrong shape or bad signature).
    #[error(transparent)]
    Identity(#[from] fscp_client::v2::DeviceIdentityError),
    /// The active bundle failed PQXDH material parsing.
    #[error(transparent)]
    Bundle(#[from] fscp_client::v2::PqxdhError),
    /// The device store failed.
    #[error(transparent)]
    Storage(E),
}

// ---------------------------------------------------------------------------
// Inbound orchestration
// ---------------------------------------------------------------------------

/// Consult the persisted store and apply the sender gate **before** unwrap.
///
/// Returns the kernel verdict:
///
/// - [`InboundReplayVerdictV2::ExactStoredReplay`] — return the stored result
///   immediately, whatever the current sender status/epoch/revision says;
/// - [`InboundReplayVerdictV2::DuplicateWithoutStoredResult`] — drop silently;
/// - [`InboundReplayVerdictV2::Fresh`] — continue with signature/bundle
///   verification and unwrap.
///
/// # Errors
///
/// [`FscpV2InboundError`] for a malformed wire, a stored `messageUuid` with a
/// different wire, a fresh wire whose sender is no longer acceptable, or a
/// store failure.
pub async fn gate_inbound_dm_v2<S>(
    store: &S,
    wire: &str,
    own: &OwnEnvelopeRecipientV2,
    sender: &SenderInboundStateV2,
) -> Result<InboundReplayVerdictV2, FscpV2InboundError<S::Error>>
where
    S: FscpV2ReplayStore,
{
    let keys = inbound_replay_keys_v2(wire, own)?;
    let stored = store
        .get_stored_inbound(&keys.message)
        .await
        .map_err(FscpV2InboundError::Storage)?;
    let position_seen = store
        .has_ratchet_position(&keys.position)
        .await
        .map_err(FscpV2InboundError::Storage)?;
    let verdict = classify_inbound_replay_v2(keys, stored, position_seen)?;
    Ok(inbound_gate_from_verdict_v2(verdict, sender)?)
}

/// Persist an opened message as the stored replay result for its two keys.
///
/// Call only after a successful decrypt; a failed decrypt must not create a
/// record.
///
/// # Errors
///
/// [`FscpV2InboundError`] if the parsed position is malformed (defensive) or
/// the store fails.
pub async fn record_opened_inbound_dm_v2<S>(
    store: &mut S,
    opened: &OpenedDmEnvelopeV2,
    stored_at_unix_seconds: i64,
) -> Result<StoredInboundResultV2, FscpV2InboundError<S::Error>>
where
    S: FscpV2ReplayStore,
{
    let result = stored_inbound_result_v2(
        &opened.envelope,
        &opened.recipient,
        &opened.padded_plaintext,
        &opened.plaintext_json,
        stored_at_unix_seconds,
    )?;
    put_stored_result(store, &result).await?;
    Ok(result)
}

/// Persist an already assembled stored result (for a store import/migration).
///
/// # Errors
///
/// [`FscpV2InboundError::Storage`] when the store fails.
pub async fn put_stored_result<S>(
    store: &mut S,
    result: &StoredInboundResultV2,
) -> Result<(), FscpV2InboundError<S::Error>>
where
    S: FscpV2ReplayStore,
{
    store
        .put_stored_inbound(result)
        .await
        .map_err(FscpV2InboundError::Storage)?;
    store
        .put_ratchet_position(&result.keys.position)
        .await
        .map_err(FscpV2InboundError::Storage)?;
    Ok(())
}

/// Build the stored result for a parsed envelope without any store access.
///
/// # Errors
///
/// [`EnvelopeError`] if the ratchet position is malformed.
pub fn stored_result_for_envelope(
    envelope: &MessageEnvelopeV2,
    recipient: &RecipientV2,
    padded_plaintext: &str,
    plaintext_json: &str,
    stored_at_unix_seconds: i64,
) -> Result<StoredInboundResultV2, EnvelopeError> {
    stored_inbound_result_v2(
        envelope,
        recipient,
        padded_plaintext,
        plaintext_json,
        stored_at_unix_seconds,
    )
}

// ---------------------------------------------------------------------------
// Outbound orchestration
// ---------------------------------------------------------------------------

/// Result of one retry decision, including the exact bytes to resend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2SendRetryV2 {
    /// Action to apply.
    pub action: SendRetryActionV2,
    /// Exact stored wire when the action is [`SendRetryActionV2::RetryPersistedWire`].
    pub wire: Option<String>,
}

/// Persist a freshly built envelope's exact wire before the first attempt.
///
/// # Errors
///
/// [`FscpV2OutboundError::Storage`] when the outbox cannot be written.
pub async fn persist_outbound_send_v2<S>(
    store: &mut S,
    built: &BuiltDmEnvelopeV2,
) -> Result<PersistedOutboundSendV2, FscpV2OutboundError<S::Error>>
where
    S: FscpV2OutboxStore,
{
    let send = PersistedOutboundSendV2::from_built(built);
    put_outbound_send_v2(store, &send).await?;
    Ok(send)
}

/// Persist an already assembled outbound record (import or a host that built
/// the envelope itself).
///
/// # Errors
///
/// [`FscpV2OutboundError::Storage`] when the outbox cannot be written.
pub async fn put_outbound_send_v2<S>(
    store: &mut S,
    send: &PersistedOutboundSendV2,
) -> Result<(), FscpV2OutboundError<S::Error>>
where
    S: FscpV2OutboxStore,
{
    store
        .put_pending_send(send)
        .await
        .map_err(FscpV2OutboundError::Storage)
}

/// Decide the retry for `message_uuid` and return the exact wire to resend.
///
/// A transport failure re-sends the persisted bytes under the same
/// `messageUuid` (no re-sign). A `recipients_incomplete` outcome drops the old
/// wire and asks for a rebuild under a new `messageUuid`. An ack clears the
/// stored wire.
///
/// # Errors
///
/// [`FscpV2OutboundError::MissingPersistedSend`] when there is no stored wire,
/// [`FscpV2OutboundError::Policy`] for an invalid rebuild, and
/// [`FscpV2OutboundError::Storage`] when the outbox fails.
pub async fn retry_outbound_send_v2<S>(
    store: &mut S,
    message_uuid: &Uuid,
    outcome: SendAttemptOutcomeV2,
    regenerated_message_uuid: Uuid,
) -> Result<FscpV2SendRetryV2, FscpV2OutboundError<S::Error>>
where
    S: FscpV2OutboxStore,
{
    let persisted = store
        .get_pending_send(message_uuid)
        .await
        .map_err(FscpV2OutboundError::Storage)?
        .ok_or(FscpV2OutboundError::MissingPersistedSend {
            message_uuid: *message_uuid,
        })?;
    let action = send_retry_action_v2(&persisted, outcome, regenerated_message_uuid)?;
    let wire = retry_wire_v2(&persisted, &action)?.map(str::to_owned);
    match &action {
        SendRetryActionV2::ClearStored { .. } | SendRetryActionV2::Rebuild { .. } => {
            store
                .clear_pending_send(message_uuid)
                .await
                .map_err(FscpV2OutboundError::Storage)?;
        }
        SendRetryActionV2::RetryPersistedWire { .. } | SendRetryActionV2::Fail { .. } => {}
        _ => {}
    }
    Ok(FscpV2SendRetryV2 { action, wire })
}

/// Clear a persisted send after an out-of-band ack.
///
/// # Errors
///
/// [`FscpV2OutboundError::Storage`] when the outbox cannot be written.
pub async fn acknowledge_outbound_send_v2<S>(
    store: &mut S,
    message_uuid: &Uuid,
) -> Result<(), FscpV2OutboundError<S::Error>>
where
    S: FscpV2OutboxStore,
{
    store
        .clear_pending_send(message_uuid)
        .await
        .map_err(FscpV2OutboundError::Storage)
}

// ---------------------------------------------------------------------------
// Directed DM send orchestration (FCS2-5b)
// ---------------------------------------------------------------------------

/// One recipient of an outbound DM: the target device and the directed session
/// that carries its message key.
///
/// `handshake` is the PQXDH block announcing a freshly established session
/// (§6.1). It is passed through to the envelope builder unchanged; while it is
/// `Some` the send must also carry
/// [`FscpV2SendDmInputV2::sender_device_key_bundle`], and the kernel rejects a
/// handshake whose `recipientDeviceKeyId` differs from this entry
/// ([`EnvelopeError::HandshakeDeviceKeyMismatch`]) or a handshake/bundle
/// disagreement ([`EnvelopeError::HandshakeBundleMismatch`]) before anything is
/// persisted. `HandshakeInputV2` carries no equality, so this type keeps only
/// `Debug + Clone`.
#[derive(Debug, Clone)]
pub struct FscpV2SendRecipientV2 {
    /// Recipient user.
    pub user_uuid: Uuid,
    /// Recipient device.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the recipient device in its own epoch.
    pub recipient_device_key_id: Uuid,
    /// `sessionId` (base64url, 32 bytes) of the directed session to that device.
    pub session_id: String,
    /// PQXDH handshake for the first message of an unacknowledged session, or
    /// `None` once the peer replied on this `sessionId`.
    pub handshake: Option<HandshakeInputV2>,
}

/// Everything needed to send one DM over persisted directed sessions.
#[derive(Debug)]
pub struct FscpV2SendDmInputV2<'a> {
    /// DM `conversationUuid`; the envelope policy re-derives and checks it.
    pub conversation_uuid: Uuid,
    /// Sender's primary epoch (`keyEpochId` of the envelope, D36).
    pub key_epoch_id: Uuid,
    /// `messageUuid` (UUIDv7) the wire is signed with; a persisted-wire retry
    /// reuses it verbatim.
    pub message_uuid: Uuid,
    /// `messageKeyId` (UUIDv7).
    pub message_key_id: Uuid,
    /// Sender user.
    pub sender_user_uuid: Uuid,
    /// Sender device that owns the sessions; decides the session direction.
    pub sender_device_uuid: Uuid,
    /// `YYYY-MM-DDTHH:MM:SS.sssZ`.
    pub created_at: &'a str,
    /// Compact plaintext JSON object (§6.2).
    pub plaintext: &'a Value,
    /// Recipient entries, one per directed session to advance.
    pub recipients: &'a [FscpV2SendRecipientV2],
    /// Active-bundle copy; required exactly when a handshake is present (the
    /// kernel rejects either mismatch as `HandshakeBundleMismatch`).
    pub sender_device_key_bundle: Option<&'a Value>,
    /// Base64url frank tag or `None` (`frank:-`).
    pub frank_tag_base64_url: Option<&'a str>,
}

/// A built DM plus the outbox record holding its exact wire.
#[derive(Debug, Clone)]
pub struct FscpV2SentDmV2 {
    /// Signed envelope and the local body key.
    pub built: BuiltDmEnvelopeV2,
    /// Exact wire persisted before the first attempt (§7.16a).
    pub persisted: PersistedOutboundSendV2,
}

/// Failure of the directed-session DM send.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2SendError<E: Error + 'static> {
    /// The session store failed.
    #[error(transparent)]
    SessionStore(E),
    /// The outbox store failed.
    #[error(transparent)]
    Outbox(E),
    /// A stored session cannot be restored (compromised or malformed record).
    #[error(transparent)]
    Session(#[from] StateBackupError),
    /// A recipient names a session the store does not hold.
    #[error("FSCP v2 send: session {session_id} is not in the store")]
    MissingSession {
        /// Session looked up.
        session_id: String,
    },
    /// The owner id normalized to an empty string.
    #[error("FSCP v2 send: the owner id is empty")]
    EmptyOwner,
    /// The stored session's own-side epoch differs from the envelope epoch
    /// (D36: `keyEpochId` is the sender's primary epoch).
    #[error("FSCP v2 send: session {session_id} has a different own-side key epoch")]
    EpochMismatch {
        /// Session that was checked.
        session_id: String,
    },
    /// The ratchet refused to advance a session (paused or exhausted).
    #[error(transparent)]
    Ratchet(#[from] RatchetError),
    /// The envelope was not built, signed or accepted by the recipient policy.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
}

/// Advance the directed sessions of every recipient, then build, sign and
/// persist one DM.
///
/// The steps run in the order build → outbox → sessions:
///
/// 1. every recipient's stored session is restored and advanced in input
///    order; a missing or non-restorable (compromised) record aborts the send
///    before any write;
/// 2. one envelope is built and signed for all advanced recipients; each
///    recipient's [`FscpV2SendRecipientV2::handshake`] is passed through
///    unchanged, so the first message of a new session announces its PQXDH
///    transcript (§6.1);
/// 3. the exact wire is persisted under `input.message_uuid` (D37/D42), so a
///    retry of that `messageUuid` re-sends these bytes and never re-signs;
/// 4. every advanced session snapshot is saved.
///
/// When the outbox write fails the advanced sessions are saved before
/// [`FscpV2SendError::Outbox`] is returned: the ratchet counters already moved,
/// and dropping them would desynchronize the session. The wire of that failed
/// send is not available for retry, so the caller must rebuild under a new
/// `messageUuid`. If that session write fails too, `SessionStore` is returned
/// instead: the lost ratchet advance is the more severe failure.
///
/// Both ports must report one store error type, as a single host vault does.
///
/// # Errors
///
/// - [`FscpV2SendError::EmptyOwner`] for an owner id that normalizes to an
///   empty string; checked before any store access;
/// - [`FscpV2SendError::MissingSession`] when a recipient's session is absent
///   from the store, and [`FscpV2SendError::Session`] when a stored record
///   cannot be restored;
/// - [`FscpV2SendError::EpochMismatch`] when a restored session's own-side
///   epoch differs from `input.key_epoch_id`; checked before any ratchet
///   advance or write;
/// - [`FscpV2SendError::Ratchet`] when the ratchet refuses to advance a session;
/// - [`FscpV2SendError::Envelope`] when the envelope build, signature or the
///   recipient policy fails, including a handshake that names another device
///   key ([`EnvelopeError::HandshakeDeviceKeyMismatch`]) or disagrees with the
///   sender bundle ([`EnvelopeError::HandshakeBundleMismatch`]); nothing is
///   written in that case;
/// - [`FscpV2SendError::Outbox`] when the exact wire cannot be persisted (the
///   advanced sessions are saved first), and
///   [`FscpV2SendError::SessionStore`] when a session write fails.
pub async fn send_dm_v2<S, R, G>(
    store: &mut S,
    signer: &G,
    rng: &mut R,
    owner_user_uuid: &str,
    input: &FscpV2SendDmInputV2<'_>,
    policy: &EnvelopeRecipientPolicyV2<'_>,
) -> Result<FscpV2SentDmV2, FscpV2SendError<<S as FscpV2SessionStore>::Error>>
where
    S: FscpV2SessionStore + FscpV2OutboxStore<Error = <S as FscpV2SessionStore>::Error>,
    R: SecureRandom + ?Sized,
    G: EnvelopeSignerV2 + ?Sized,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2SendError::EmptyOwner);
    }

    let mut recipients = Vec::with_capacity(input.recipients.len());
    let mut advanced = Vec::with_capacity(input.recipients.len());
    for recipient in input.recipients {
        let Some(record) = store
            .get_session(&owner_norm, &recipient.session_id)
            .await
            .map_err(FscpV2SendError::SessionStore)?
        else {
            return Err(FscpV2SendError::MissingSession {
                session_id: recipient.session_id.clone(),
            });
        };
        let mut session = record.into_session()?;
        // D36: the envelope carries the sender's own primary epoch. A session
        // bound to another epoch must not advance under this wire; nothing is
        // written for the whole send yet.
        if session.key_epoch_id_for(session.role()) != input.key_epoch_id {
            return Err(FscpV2SendError::EpochMismatch {
                session_id: recipient.session_id.clone(),
            });
        }
        let (ratchet_header, message_key) = session.next_sending_message_key(rng)?;
        advanced.push(FscpV2SessionRecordV2::from_session(
            input.sender_device_uuid,
            &session,
        )?);
        recipients.push(RecipientEnvelopeInputV2 {
            user_uuid: recipient.user_uuid,
            device_uuid: recipient.device_uuid,
            recipient_device_key_id: recipient.recipient_device_key_id,
            ratchet_header,
            handshake: recipient.handshake.clone(),
            message_key,
        });
    }

    let built = build_dm_envelope_v2(
        rng,
        signer,
        &DmEnvelopeInputV2 {
            conversation_uuid: input.conversation_uuid,
            key_epoch_id: input.key_epoch_id,
            message_uuid: input.message_uuid,
            message_key_id: input.message_key_id,
            sender_user_uuid: input.sender_user_uuid,
            sender_device_uuid: input.sender_device_uuid,
            created_at: input.created_at,
            plaintext: input.plaintext,
            recipients: &recipients,
            sender_device_key_bundle: input.sender_device_key_bundle,
            frank_tag_base64_url: input.frank_tag_base64_url,
        },
        policy,
    )?;

    // D37/D42: persist exactly these bytes. This is the record
    // `persist_outbound_send_v2` writes and `retry_outbound_send_v2` replays;
    // the port is called directly so the only failure stays the store error.
    let persisted = PersistedOutboundSendV2::from_built(&built);
    if let Err(error) = store.put_pending_send(&persisted).await {
        persist_advanced_sessions(store, &owner_norm, &advanced).await?;
        return Err(FscpV2SendError::Outbox(error));
    }
    persist_advanced_sessions(store, &owner_norm, &advanced).await?;

    Ok(FscpV2SentDmV2 { built, persisted })
}

/// Persist every advanced session snapshot, in recipient input order.
async fn persist_advanced_sessions<S>(
    store: &mut S,
    owner_norm: &str,
    records: &[FscpV2SessionRecordV2],
) -> Result<(), FscpV2SendError<<S as FscpV2SessionStore>::Error>>
where
    S: FscpV2SessionStore,
{
    for record in records {
        store
            .put_session(owner_norm, record)
            .await
            .map_err(FscpV2SendError::SessionStore)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Directed DM receive orchestration (FCS2-5b)
// ---------------------------------------------------------------------------

/// Sender pair an inbound `fscp2:` wire must name, pinned by the caller.
///
/// The pair is compared with the wire's validated `senderUserUuid`/`senderDeviceUuid`
/// (authenticated by `senderSignature`) before the replay gate, so a rendered row
/// can only open a wire that names its expected sender, even when the wire is
/// otherwise valid for this device. `None` in [`FscpV2ReceiveDmInputV2`] leaves the
/// sender unpinned for hosts without a sender expectation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpectedInboundSenderV2 {
    /// Expected `senderUserUuid`.
    pub user_uuid: Uuid,
    /// Expected `senderDeviceUuid`.
    pub device_uuid: Uuid,
}

/// Everything needed to receive one DM over a persisted directed session.
#[derive(Debug)]
pub struct FscpV2ReceiveDmInputV2<'a> {
    /// Exact `fscp2:` wire received from the transport (opaque bytes).
    pub wire: &'a str,
    /// Receiver owner id; normalized before any store access.
    pub owner_user_uuid: &'a str,
    /// This device's recipient view on the envelope.
    pub own: &'a OwnEnvelopeRecipientV2,
    /// Sender-device facts read from the registry cache (D37 gate input).
    pub sender: &'a SenderInboundStateV2,
    /// Sender pair the wire must name, or `None` to leave the wire sender unpinned.
    pub expected_sender: Option<ExpectedInboundSenderV2>,
    /// Local acceptance time recorded on the stored replay result.
    pub received_at_unix_seconds: i64,
}

/// An opened DM plus its persisted replay record.
#[derive(Debug, Clone)]
pub struct FscpV2OpenedDmV2 {
    /// Decrypted envelope.
    pub opened: OpenedDmEnvelopeV2,
    /// Stored replay result for both replay keys.
    pub stored: StoredInboundResultV2,
}

/// Result of one inbound DM wire.
// The outcome carries the opened payload by value, as frozen; boxing it would
// force every caller to unbox and change the agreed shape.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum FscpV2ReceiveOutcomeV2 {
    /// Exact replay of an accepted wire; the stored result is returned as-is
    /// (D37/D42), whatever the sender registry says now.
    Stored(StoredInboundResultV2),
    /// Ratchet position already consumed without a stored result; dropped
    /// silently (D37).
    Duplicate,
    /// Fresh wire decrypted and recorded.
    Opened(FscpV2OpenedDmV2),
}

/// Failure of the directed-session DM receive.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2ReceiveError<E: Error + 'static> {
    /// The replay gate or the replay-record write failed.
    #[error(transparent)]
    Inbound(#[from] FscpV2InboundError<E>),
    /// The session store failed.
    #[error(transparent)]
    SessionStore(E),
    /// A stored session cannot be restored (compromised or malformed record).
    #[error(transparent)]
    Session(#[from] StateBackupError),
    /// The wire names a session the store does not hold.
    #[error("FSCP v2 receive: session {session_id} is not in the store")]
    MissingSession {
        /// Session looked up.
        session_id: String,
    },
    /// The owner id normalized to an empty string.
    #[error("FSCP v2 receive: the owner id is empty")]
    EmptyOwner,
    /// The kernel returned a replay verdict this build does not know; the wire
    /// is refused instead of being treated as fresh.
    #[error("FSCP v2 receive: unknown inbound replay verdict")]
    UnexpectedVerdict,
    /// Envelope verification, session binding or decryption failed.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// The wire names another sender than the pair the caller pinned.
    #[error("FSCP v2 receive: the wire sender does not match the expected sender")]
    SenderMismatch,
}

/// Cached and registry account-identity anchors for one sender epoch (D54).
///
/// This is the simple [`FscpV2IdentityAnchorSourceV2`] implementation for
/// callers that already know the sender epoch (tests, single-sender wiring):
/// it returns the two values regardless of the resolved keys.
#[derive(Debug)]
pub struct FscpV2IdentityAnchorsV2<'a> {
    /// Account identity cached by the host for `(senderUserUuid, keyEpochId)`.
    pub cached: Option<&'a AccountIdentityPublicV2>,
    /// Account identity from the device registry for
    /// `(senderUserUuid, keyEpochId)`.
    pub registry: Option<&'a AccountIdentityPublicV2>,
}

/// Source of the D54 account-identity anchors for one sender epoch.
///
/// [`receive_dm_checked_v2`] resolves `(senderUserUuid, keyEpochId)` from the
/// verified envelope and asks the host for the two anchors, so a host never has
/// to parse or verify the wire ahead of the call. Implementations read their
/// own trust store: the cached value is the locally pinned identity, the
/// registry value the device-registry identity.
pub trait FscpV2IdentityAnchorSourceV2 {
    /// Locally cached account identity for `(sender_user_uuid, key_epoch_id)`.
    fn cached_account_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2>;

    /// Device-registry account identity for `(sender_user_uuid, key_epoch_id)`.
    fn registry_account_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2>;
}

impl FscpV2IdentityAnchorSourceV2 for FscpV2IdentityAnchorsV2<'_> {
    fn cached_account_identity(
        &self,
        _sender_user_uuid: Uuid,
        _key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        self.cached.cloned()
    }

    fn registry_account_identity(
        &self,
        _sender_user_uuid: Uuid,
        _key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        self.registry.cloned()
    }
}

/// Result of one checked inbound DM wire.
#[derive(Debug, Clone)]
pub struct FscpV2CheckedDmV2 {
    /// The same outcome [`receive_dm_v2`] returns.
    pub outcome: FscpV2ReceiveOutcomeV2,
    /// D54 verdict when the fresh envelope carried `senderDeviceKeyBundle`;
    /// `None` for a bundle-less wire and for both terminal replay outcomes.
    pub identity: Option<IdentityBindingVerdictV2>,
    /// Account identity extracted from the verified sender bundle when the
    /// check ran (`Bound` or `FirstContact`); `None` for a bundle-less wire
    /// and for both terminal replay outcomes. A host caches this value as its
    /// anchor for the next receive.
    pub account_identity: Option<AccountIdentityPublicV2>,
}

/// Failure of the checked DM receive.
#[derive(Debug, thiserror::Error)]
pub enum FscpV2CheckedReceiveError<E: Error + 'static> {
    /// The replay gate, session access, unwrap or store write failed.
    #[error(transparent)]
    Receive(#[from] FscpV2ReceiveError<E>),
    /// The fresh envelope's sender bundle was rejected, including a D54
    /// identity rebind; checked before any session access.
    #[error(transparent)]
    SenderBundle(#[from] SenderBundleError),
}

/// Gate, verify, decrypt and record one inbound DM over a persisted session.
///
/// The steps run strictly in this order:
///
/// 1. the owner id is normalized; an empty owner is refused before any store
///    access;
/// 2. a pinned expected sender (when present) is compared with the wire's
///    `senderUserUuid`/`senderDeviceUuid` before any replay lookup: a wire that
///    names another sender is [`FscpV2ReceiveError::SenderMismatch`], even when
///    it would be an exact stored replay of another row;
/// 3. the replay gate and sender-credential gate run **before** signature
///    verification and unwrap (D37/§6.5): an exact stored replay returns its
///    stored result with no session access, a position-only duplicate is
///    dropped silently, and only a fresh wire continues;
/// 4. the wire is verified (bundle, `senderSigningPublicKey`, both signatures),
///    this device's recipient entry is located, and the session is loaded from
///    the store; a compromised record is never restored;
/// 5. the envelope is opened through the session ratchet;
/// 6. on success the advanced session is persisted **before** the replay record
///    (see below), then the stored result is written.
///
/// The session write precedes the replay record on purpose: the ratchet has
/// already advanced and the decrypted position must never be re-openable after
/// a crash. A replay-record failure then surfaces as
/// [`FscpV2ReceiveError::Inbound`]`::Storage` and a retry of the same wire is
/// dropped by the ratchet as a duplicate.
///
/// A failed open persists the session snapshot too, because
/// [`open_verified_dm_envelope_v2`] may have advanced the ratchet before the
/// AEAD check failed. [`EnvelopeError::Duplicate`] never counts a mismatch
/// (D37); every other failure increments the consecutive mismatch counter and
/// may flip the session to `compromised_local`. A session-write failure after
/// a failed decrypt is the more severe error and surfaces as
/// [`FscpV2ReceiveError::SessionStore`].
///
/// Both ports must report one store error type, as a single host vault does.
///
/// # Errors
///
/// - [`FscpV2ReceiveError::EmptyOwner`] for an owner id that normalizes to an
///   empty string; checked before any store access;
/// - [`FscpV2ReceiveError::SenderMismatch`] when the wire parses and names a
///   sender other than the pinned `expected_sender`;
/// - [`FscpV2ReceiveError::Inbound`] for a malformed wire, a stored
///   `messageUuid` conflict, a rejected sender, or a replay-store failure;
/// - [`FscpV2ReceiveError::Envelope`] when sender verification, recipient
///   lookup, the ratchet position or the AEAD unwrap fails behind the gate;
/// - [`FscpV2ReceiveError::MissingSession`] when the wire names a session the
///   store does not hold, and [`FscpV2ReceiveError::Session`] when a stored
///   record cannot be restored;
/// - [`FscpV2ReceiveError::SessionStore`] when the advanced (or mismatch)
///   snapshot cannot be persisted; a replay record is not written afterwards.
pub async fn receive_dm_v2<S, R>(
    store: &mut S,
    input: &FscpV2ReceiveDmInputV2<'_>,
    rng: &mut R,
) -> Result<FscpV2ReceiveOutcomeV2, FscpV2ReceiveError<<S as FscpV2ReplayStore>::Error>>
where
    S: FscpV2ReplayStore + FscpV2SessionStore<Error = <S as FscpV2ReplayStore>::Error>,
    R: SecureRandom + ?Sized,
{
    let owner_norm = normalize_owner(input.owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2ReceiveError::EmptyOwner);
    }
    if !inbound_sender_matches_pins(input.wire, input.expected_sender) {
        return Err(FscpV2ReceiveError::SenderMismatch);
    }

    // D37/D42: the replay store and the sender gate run before any signature
    // work, unwrap or session access. Both duplicate verdicts are terminal and
    // mutate nothing.
    match gate_inbound_dm_v2(store, input.wire, input.own, input.sender).await? {
        InboundReplayVerdictV2::ExactStoredReplay { stored, .. } => {
            return Ok(FscpV2ReceiveOutcomeV2::Stored(stored));
        }
        InboundReplayVerdictV2::DuplicateWithoutStoredResult { .. } => {
            return Ok(FscpV2ReceiveOutcomeV2::Duplicate);
        }
        InboundReplayVerdictV2::Fresh { .. } => {}
        // A future kernel verdict is not treated as fresh: an unknown result
        // must not reach verification, unwrap or storage.
        _ => return Err(FscpV2ReceiveError::UnexpectedVerdict),
    }

    let verified = verify_dm_envelope_v2(input.wire)?;
    let opened = open_fresh_dm_v2(store, &owner_norm, input, verified, rng).await?;
    Ok(FscpV2ReceiveOutcomeV2::Opened(opened))
}

/// Whether an inbound wire satisfies the caller's expected sender pins.
///
/// A wire that does not parse is admitted here and refused by the replay gate
/// with its usual envelope error; a parseable wire must name exactly the pinned
/// `senderUserUuid`/`senderDeviceUuid` (both are part of the signed envelope
/// preimage, so the verified envelope carries the same pair).
fn inbound_sender_matches_pins(wire: &str, expected: Option<ExpectedInboundSenderV2>) -> bool {
    let Some(expected) = expected else {
        return true;
    };
    let Ok(envelope) = MessageEnvelopeV2::from_wire(wire) else {
        return true;
    };
    envelope.sender_user_uuid == expected.user_uuid
        && envelope.sender_device_uuid == expected.device_uuid
}

/// Load, open and record a fresh verified envelope.
///
/// Shared by [`receive_dm_v2`] and [`receive_dm_checked_v2`]. The caller has
/// already run the replay gate and envelope verification; this helper performs
/// exactly the session load, unwrap, session persist and replay record, in that
/// order.
async fn open_fresh_dm_v2<S, R>(
    store: &mut S,
    owner_norm: &str,
    input: &FscpV2ReceiveDmInputV2<'_>,
    verified: VerifiedDmEnvelopeV2,
    rng: &mut R,
) -> Result<FscpV2OpenedDmV2, FscpV2ReceiveError<<S as FscpV2ReplayStore>::Error>>
where
    S: FscpV2ReplayStore + FscpV2SessionStore<Error = <S as FscpV2ReplayStore>::Error>,
    R: SecureRandom + ?Sized,
{
    let recipient = recipient_entry_for_device_v2(verified.envelope(), input.own)?;
    let session_id = recipient.ratchet_header.session_id_base64_url.clone();

    let Some(record) = store
        .get_session(owner_norm, &session_id)
        .await
        .map_err(FscpV2ReceiveError::SessionStore)?
    else {
        return Err(FscpV2ReceiveError::MissingSession { session_id });
    };
    // D37/§5.4: a compromised record is never restored; the caller re-handshakes.
    let mut session = record.into_session()?;

    match open_verified_dm_envelope_v2(&verified, input.own, &mut session, rng) {
        Ok(opened) => {
            let advanced = FscpV2SessionRecordV2::from_session(input.own.device_uuid, &session)?;
            store
                .put_session(owner_norm, &advanced)
                .await
                .map_err(FscpV2ReceiveError::SessionStore)?;
            let stored =
                record_opened_inbound_dm_v2(store, &opened, input.received_at_unix_seconds).await?;
            Ok(FscpV2OpenedDmV2 { opened, stored })
        }
        Err(error) => {
            // A duplicate is a silent drop (D37): never count a mismatch.
            if !matches!(error, EnvelopeError::Duplicate) {
                session.note_key_mismatch_suspect();
            }
            // `receive_message_key` may have advanced the ratchet before the
            // AEAD failed, so the snapshot is persisted for both outcomes.
            let snapshot = FscpV2SessionRecordV2::from_session(input.own.device_uuid, &session)?;
            store
                .put_session(owner_norm, &snapshot)
                .await
                .map_err(FscpV2ReceiveError::SessionStore)?;
            Err(FscpV2ReceiveError::Envelope(error))
        }
    }
}

/// Gate, verify, check the sender account identity and decrypt one inbound DM.
///
/// This is [`receive_dm_v2`] plus the §3.2/§6.5 (D54) account-identity check on
/// a fresh wire, in this strict order:
///
/// 1. the owner id is normalized; an empty owner is refused before any store
///    access;
/// 2. a pinned expected sender (when present) is compared with the wire's
///    `senderUserUuid`/`senderDeviceUuid` before any replay lookup: a wire that
///    names another sender is [`FscpV2ReceiveError::SenderMismatch`];
/// 3. the replay and sender-credential gate runs **before** signature
///    verification and unwrap (D37/§6.5); both terminal outcomes are returned
///    with `identity: None`, ignoring the anchors (a replay is decided before
///    anchors, D37/D42);
/// 4. the fresh wire is verified (bundle, `senderSigningPublicKey`, both
///    signatures);
/// 5. when the envelope carries `senderDeviceKeyBundle`, the cached and
///    registry anchors are resolved through
///    [`FscpV2IdentityAnchorSourceV2`] with the verified envelope's
///    `senderUserUuid` and `keyEpochId`, and the bundle is checked against
///    those ids, the envelope `senderSigningPublicKey` and the anchors. Any
///    failure, including an identity rebind, returns
///    [`FscpV2CheckedReceiveError::SenderBundle`] with no session read or
///    write, no unwrap and no replay record. A first contact or a bound
///    identity is reported in [`FscpV2CheckedDmV2::identity`], and the
///    account identity extracted from the already verified bundle (no second
///    wire parse) in [`FscpV2CheckedDmV2::account_identity`]; a bundle-less
///    wire leaves both `None`;
/// 6. the rest is exactly [`receive_dm_v2`]: session load, unwrap, session
///    persist, replay record.
///
/// Both ports must report one store error type, as a single host vault does.
///
/// # Errors
///
/// [`FscpV2CheckedReceiveError::Receive`] carries every [`receive_dm_v2`]
/// failure; [`FscpV2CheckedReceiveError::SenderBundle`] is returned for a fresh
/// envelope whose sender bundle fails verification or is an identity rebind.
pub async fn receive_dm_checked_v2<S, R, A>(
    store: &mut S,
    input: &FscpV2ReceiveDmInputV2<'_>,
    anchors: &A,
    rng: &mut R,
) -> Result<FscpV2CheckedDmV2, FscpV2CheckedReceiveError<<S as FscpV2ReplayStore>::Error>>
where
    S: FscpV2ReplayStore + FscpV2SessionStore<Error = <S as FscpV2ReplayStore>::Error>,
    R: SecureRandom + ?Sized,
    A: FscpV2IdentityAnchorSourceV2 + ?Sized,
{
    let owner_norm = normalize_owner(input.owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2ReceiveError::EmptyOwner.into());
    }
    if !inbound_sender_matches_pins(input.wire, input.expected_sender) {
        return Err(FscpV2ReceiveError::SenderMismatch.into());
    }

    // D37/D42: the gate decides replays before verification and before the
    // anchors are consulted; both duplicate verdicts mutate nothing.
    match gate_inbound_dm_v2(store, input.wire, input.own, input.sender)
        .await
        .map_err(FscpV2ReceiveError::Inbound)?
    {
        InboundReplayVerdictV2::ExactStoredReplay { stored, .. } => {
            return Ok(FscpV2CheckedDmV2 {
                outcome: FscpV2ReceiveOutcomeV2::Stored(stored),
                identity: None,
                account_identity: None,
            });
        }
        InboundReplayVerdictV2::DuplicateWithoutStoredResult { .. } => {
            return Ok(FscpV2CheckedDmV2 {
                outcome: FscpV2ReceiveOutcomeV2::Duplicate,
                identity: None,
                account_identity: None,
            });
        }
        InboundReplayVerdictV2::Fresh { .. } => {}
        // A future kernel verdict is not treated as fresh: an unknown result
        // must not reach verification, unwrap or storage.
        _ => return Err(FscpV2ReceiveError::UnexpectedVerdict.into()),
    }

    let verified = verify_dm_envelope_v2(input.wire).map_err(FscpV2ReceiveError::Envelope)?;
    let envelope = verified.envelope();
    let (identity, account_identity) = match envelope.sender_device_key_bundle.as_ref() {
        Some(bundle) => {
            // D54: the host is asked for the anchors only after verification,
            // keyed by the ids the verified envelope actually carries.
            let cached_identity =
                anchors.cached_account_identity(envelope.sender_user_uuid, envelope.key_epoch_id);
            let registry_identity =
                anchors.registry_account_identity(envelope.sender_user_uuid, envelope.key_epoch_id);
            let verdict = check_sender_device_bundle_v2(&SenderBundleCheckV2 {
                bundle,
                sender_user_uuid: envelope.sender_user_uuid,
                sender_device_uuid: envelope.sender_device_uuid,
                key_epoch_id: envelope.key_epoch_id,
                signing_ed25519_public_key: &envelope.sender_signing_public_key.ed25519_public_key,
                signing_ml_dsa_65_public_key: &envelope
                    .sender_signing_public_key
                    .ml_dsa_65_public_key,
                cached_account_identity: cached_identity.as_ref(),
                registry_account_identity: registry_identity.as_ref(),
            })?;
            // The §6.5 check above already verified this bundle; expose its
            // account identity without re-parsing the wire.
            let verified_bundle = ActiveDeviceBundleV2::verify(bundle)
                .map_err(|error| SenderBundleError::Rejected(error.to_string()))?;
            (
                Some(verdict.identity),
                Some(AccountIdentityPublicV2::from_verified_bundle(
                    &verified_bundle,
                )),
            )
        }
        None => (None, None),
    };

    let opened = open_fresh_dm_v2(store, &owner_norm, input, verified, rng).await?;
    Ok(FscpV2CheckedDmV2 {
        outcome: FscpV2ReceiveOutcomeV2::Opened(opened),
        identity,
        account_identity,
    })
}

// ---------------------------------------------------------------------------
// Directed session establishment orchestration (FCS2-5b)
// ---------------------------------------------------------------------------

/// Everything the initiator side needs to create one directed session.
///
/// The recipient bundle must already be verified
/// ([`ActiveDeviceBundleV2::verify`]); this input treats it as trusted and only
/// reads its PQXDH public material.
#[derive(Debug)]
pub struct FscpV2OutboundSessionInputV2<'a> {
    /// Owner of the persisted session; normalized before any store access.
    pub owner_user_uuid: &'a str,
    /// `senderUserUuid` (A) of the PQXDH transcript.
    pub sender_user_uuid: Uuid,
    /// `senderDeviceUuid` (A); stored as the record's `ownDeviceUuid`.
    pub sender_device_uuid: Uuid,
    /// A's `keyEpochId` (`initiatorKeyEpochId`).
    pub sender_key_epoch_id: Uuid,
    /// Verified active bundle of the target device (B).
    pub recipient: &'a ActiveDeviceBundleV2,
    /// Published one-time pre-key to use, or `None` for the signed-pre-key
    /// fallback.
    pub recipient_one_time_pre_key_id: Option<&'a str>,
    /// A's `identityDhPublicKey` private half.
    pub initiator_identity_dh_secret_key: &'a X25519SecretKey,
}

/// A persisted initiator session and the handshake that announces it.
#[derive(Debug, Clone)]
pub struct FscpV2EstablishedOutboundSessionV2 {
    /// `sessionId` (base64url, 32 bytes) — the storage key.
    pub session_id: String,
    /// Handshake block for the first message of this session (§6.1).
    pub handshake: HandshakeInputV2,
}

/// Everything the responder side needs to answer one PQXDH handshake.
///
/// The handshake ids travel as received: the kernel compares them with this
/// device's own pre-key ids and rejects a mismatch before any derivation.
pub struct FscpV2InboundSessionInputV2<'a> {
    /// Owner of the persisted session; normalized before any store access.
    pub owner_user_uuid: &'a str,
    /// This device's `userUuid` (B).
    pub recipient_user_uuid: Uuid,
    /// This device's `deviceUuid` (B); stored as the record's `ownDeviceUuid`.
    pub recipient_device_uuid: Uuid,
    /// This device's `keyEpochId` (`responderKeyEpochId`).
    pub recipient_key_epoch_id: Uuid,
    /// This device's `deviceKeyId`.
    pub recipient_device_key_id: Uuid,
    /// This device's `signedPreKeyId` as published in its own bundle.
    pub signed_pre_key_id: &'a str,
    /// Private halves of the selected one-time pre-key, if the handshake names
    /// one.
    pub one_time_pre_key: Option<ResponderOneTimePreKey<'a>>,
    /// This device's identity DH private half.
    pub identity_dh_secret_key: &'a X25519SecretKey,
    /// This device's signed pre-key DH private half.
    pub signed_pre_key_dh_secret_key: &'a X25519SecretKey,
    /// This device's signed pre-key ML-KEM-768 private half.
    pub signed_pre_key_ml_kem_secret_key: &'a MlKem768DecapsulationKey,
    /// `senderUserUuid` (A) from the verified sender bundle.
    pub sender_user_uuid: Uuid,
    /// `senderDeviceUuid` (A) from the verified sender bundle.
    pub sender_device_uuid: Uuid,
    /// A's `keyEpochId` (`initiatorKeyEpochId`).
    pub sender_key_epoch_id: Uuid,
    /// `identityDhPublicKey` of the verified sender bundle.
    pub sender_identity_dh_public_key: X25519PublicKey,
    /// `handshake.ephemeralPublicKeyBase64Url`.
    pub initiator_ephemeral_public_key: X25519PublicKey,
    /// `handshake.recipientDeviceKeyId`.
    pub handshake_recipient_device_key_id: &'a str,
    /// `handshake.recipientSignedPreKeyId`.
    pub handshake_signed_pre_key_id: &'a str,
    /// `handshake.recipientOneTimePreKeyId`.
    pub handshake_one_time_pre_key_id: Option<&'a str>,
    /// First `ratchetHeader.dhPublic` of the initiator (§4 step 7).
    pub initiator_ratchet_dh_public_key: X25519PublicKey,
    /// `handshake.sessionIdBase64Url` as received.
    pub received_session_id: &'a str,
    /// `handshake.mlKemCiphertextBase64Url`.
    pub ml_kem_ciphertext: &'a MlKem768Ciphertext,
}

/// Result of answering one PQXDH handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2EstablishedInboundSessionV2 {
    /// `sessionId` — equal to the initiator's value or the handshake was
    /// rejected.
    pub session_id: String,
}

/// Failure of the directed-session establishment.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2SessionError<E: Error + 'static> {
    /// The session store failed.
    #[error(transparent)]
    SessionStore(E),
    /// The session snapshot cannot be exported or restored.
    #[error(transparent)]
    Session(#[from] StateBackupError),
    /// PQXDH material selection, derivation or handshake binding failed.
    #[error(transparent)]
    Pqxdh(#[from] PqxdhError),
    /// The ratchet refused to initialise the session.
    #[error(transparent)]
    Ratchet(#[from] RatchetError),
    /// The host CSPRNG failed.
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
    /// The owner id normalized to an empty string.
    #[error("FSCP v2 session: the owner id is empty")]
    EmptyOwner,
    /// A record for `sessionId` already exists; a live ratchet is never reset.
    #[error("FSCP v2 session: session {session_id} already exists")]
    SessionAlreadyExists {
        /// Session found in the store.
        session_id: String,
    },
    /// A bundle pre-key id is not a UUID.
    #[error("FSCP v2 session: signedPreKeyId is not a UUID")]
    MalformedSignedPreKeyId,
}

/// Establish the initiator side of a directed session and persist it.
///
/// The steps run strictly in this order:
///
/// 1. the owner id is normalized; an empty owner is refused before any store
///    access;
/// 2. the PQXDH public material of the verified recipient bundle is selected,
///    with the signed-pre-key fallback when `recipient_one_time_pre_key_id` is
///    `None`;
/// 3. the X25519 ephemeral scalar, the ML-KEM-768 encapsulation random `m` and
///    the initial ratchet keypair are drawn only from `rng`;
/// 4. the transcript, `sessionId` and root key are derived (§4 steps 1–6) and
///    the initiator session state is built (§4 step 6);
/// 5. a stored record for the derived `sessionId` is never overwritten: a
///    repeated handshake must not reset a live ratchet;
/// 6. the session snapshot is persisted, then the handshake that announces it
///    is returned.
///
/// # Errors
///
/// - [`FscpV2SessionError::EmptyOwner`] for an owner id that normalizes to an
///   empty string; checked before any store access;
/// - [`FscpV2SessionError::Pqxdh`] when the bundle publishes no selected
///   one-time pre-key or the transcript/`sessionId` derivation fails;
/// - [`FscpV2SessionError::Crypto`] when the host CSPRNG fails;
/// - [`FscpV2SessionError::Ratchet`] when the initial ratchet state cannot be
///   built;
/// - [`FscpV2SessionError::Session`] when the fresh session cannot be exported;
/// - [`FscpV2SessionError::SessionAlreadyExists`] when `sessionId` is already
///   stored; nothing is written in that case;
/// - [`FscpV2SessionError::SessionStore`] when the store read or write fails;
/// - [`FscpV2SessionError::MalformedSignedPreKeyId`] when a bundle pre-key id
///   is not a UUID (defensive: a verified bundle carries canonical UUIDs).
pub async fn establish_outbound_session_v2<S, R>(
    store: &mut S,
    rng: &mut R,
    input: &FscpV2OutboundSessionInputV2<'_>,
) -> Result<FscpV2EstablishedOutboundSessionV2, FscpV2SessionError<<S as FscpV2SessionStore>::Error>>
where
    S: FscpV2SessionStore,
    R: SecureRandom + ?Sized,
{
    let owner_norm = normalize_owner(input.owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2SessionError::EmptyOwner);
    }

    let material = input
        .recipient
        .pqxdh_public_material(input.recipient_one_time_pre_key_id)?;

    let ephemeral_bytes: [u8; X25519_SECRET_KEY_BYTES] = random_bytes_v2(rng)?;
    let ephemeral = X25519SecretKey::from_bytes(ephemeral_bytes);
    let ml_kem_encapsulation_random: [u8; ML_KEM_768_SHARED_SECRET_BYTES] = random_bytes_v2(rng)?;
    let ratchet_secret: [u8; X25519_SECRET_KEY_BYTES] = random_bytes_v2(rng)?;
    let ratchet_keypair = X25519Keypair::from_secret(X25519SecretKey::from_bytes(ratchet_secret));

    let derivation = derive_pqxdh_initiator(&PqxdhInitiatorInput {
        sender_user_uuid: input.sender_user_uuid,
        sender_device_uuid: input.sender_device_uuid,
        sender_key_epoch_id: input.sender_key_epoch_id,
        recipient_user_uuid: input.recipient.user_uuid(),
        recipient_device_uuid: input.recipient.device_uuid(),
        recipient_key_epoch_id: input.recipient.key_epoch_id(),
        initiator_identity_dh_secret_key: input.initiator_identity_dh_secret_key,
        initiator_ephemeral_dh_secret_key: &ephemeral,
        recipient: &material,
        ml_kem_encapsulation_random,
    })?;

    // `into_initiator_session` consumes the derivation, so the handshake
    // fields are read before it.
    let ephemeral_public_key = *derivation.ephemeral_public_key();
    let ml_kem_ciphertext = derivation.ml_kem_ciphertext().as_bytes().to_vec();
    let session = derivation.into_initiator_session(ratchet_keypair)?;
    let record = FscpV2SessionRecordV2::from_session(input.sender_device_uuid, &session)?;
    let session_id = record.session_id.clone();

    // A stored record means this session already exists: its ratchet may have
    // advanced, so a repeated handshake never overwrites it.
    if store
        .get_session(&owner_norm, session_id.as_str())
        .await
        .map_err(FscpV2SessionError::SessionStore)?
        .is_some()
    {
        return Err(FscpV2SessionError::SessionAlreadyExists { session_id });
    }
    store
        .put_session(&owner_norm, &record)
        .await
        .map_err(FscpV2SessionError::SessionStore)?;

    let handshake = HandshakeInputV2 {
        recipient_device_key_id: input.recipient.device_key_id(),
        recipient_signed_pre_key_id: parse_pre_key_id(input.recipient.signed_pre_key_id())
            .ok_or(FscpV2SessionError::MalformedSignedPreKeyId)?,
        recipient_one_time_pre_key_id: input
            .recipient_one_time_pre_key_id
            .map(|raw| parse_pre_key_id(raw).ok_or(FscpV2SessionError::MalformedSignedPreKeyId))
            .transpose()?,
        ephemeral_public_key,
        ml_kem_ciphertext,
    };

    Ok(FscpV2EstablishedOutboundSessionV2 {
        session_id,
        handshake,
    })
}

/// Answer one PQXDH handshake and persist the responder side of the session.
///
/// The steps run strictly in this order:
///
/// 1. the owner id is normalized; an empty owner is refused before any store
///    access;
/// 2. the responder derivation checks the received handshake ids against this
///    device's own pre-keys, rebuilds the transcript and compares the
///    recomputed `sessionId` with `received_session_id` (§4);
/// 3. the responder session state is built from the first
///    `ratchetHeader.dhPublic` of the initiator (§4 step 7);
/// 4. a stored record for that `sessionId` is never overwritten: a redelivered
///    first message must not reset the advanced ratchet, and the caller
///    proceeds to [`receive_dm_v2`] with the stored session instead;
/// 5. the session snapshot is persisted and its `sessionId` returned.
///
/// # Errors
///
/// - [`FscpV2SessionError::EmptyOwner`] for an owner id that normalizes to an
///   empty string; checked before any store access;
/// - [`FscpV2SessionError::Pqxdh`] when the handshake names another device key
///   or pre-key, the one-time pre-key halves disagree, the transcript or
///   `sessionId` differs, or the derivation crypto fails; nothing is written
///   in that case;
/// - [`FscpV2SessionError::Ratchet`] when the responder ratchet state cannot be
///   built;
/// - [`FscpV2SessionError::Session`] when the fresh session cannot be exported;
/// - [`FscpV2SessionError::SessionAlreadyExists`] when `sessionId` is already
///   stored; nothing is written in that case;
/// - [`FscpV2SessionError::SessionStore`] when the store read or write fails.
pub async fn establish_inbound_session_v2<S>(
    store: &mut S,
    input: &FscpV2InboundSessionInputV2<'_>,
) -> Result<FscpV2EstablishedInboundSessionV2, FscpV2SessionError<<S as FscpV2SessionStore>::Error>>
where
    S: FscpV2SessionStore,
{
    let owner_norm = normalize_owner(input.owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2SessionError::EmptyOwner);
    }

    let one_time_pre_key = input
        .one_time_pre_key
        .as_ref()
        .map(|pre_key| ResponderOneTimePreKey {
            pre_key_id: pre_key.pre_key_id,
            dh_secret_key: pre_key.dh_secret_key,
            ml_kem_secret_key: pre_key.ml_kem_secret_key,
        });
    let derivation = derive_pqxdh_responder(&PqxdhResponderInput {
        sender_user_uuid: input.sender_user_uuid,
        sender_device_uuid: input.sender_device_uuid,
        sender_key_epoch_id: input.sender_key_epoch_id,
        recipient_user_uuid: input.recipient_user_uuid,
        recipient_device_uuid: input.recipient_device_uuid,
        recipient_key_epoch_id: input.recipient_key_epoch_id,
        sender_identity_dh_public_key: input.sender_identity_dh_public_key,
        initiator_ephemeral_public_key: input.initiator_ephemeral_public_key,
        recipient_device_key_id: input.recipient_device_key_id,
        handshake_recipient_device_key_id: input.handshake_recipient_device_key_id,
        signed_pre_key_id: input.signed_pre_key_id,
        handshake_signed_pre_key_id: input.handshake_signed_pre_key_id,
        one_time_pre_key,
        handshake_one_time_pre_key_id: input.handshake_one_time_pre_key_id,
        received_session_id: input.received_session_id,
        identity_dh_secret_key: input.identity_dh_secret_key,
        signed_pre_key_dh_secret_key: input.signed_pre_key_dh_secret_key,
        signed_pre_key_ml_kem_secret_key: input.signed_pre_key_ml_kem_secret_key,
        ml_kem_ciphertext: input.ml_kem_ciphertext,
    })?;
    let session = derivation.into_responder_session(
        input.signed_pre_key_dh_secret_key,
        input.initiator_ratchet_dh_public_key,
    )?;
    let record = FscpV2SessionRecordV2::from_session(input.recipient_device_uuid, &session)?;
    let session_id = record.session_id.clone();

    // A redelivered first message must not reset the advanced ratchet: the
    // caller proceeds to `receive_dm_v2` with the stored session.
    if store
        .get_session(&owner_norm, session_id.as_str())
        .await
        .map_err(FscpV2SessionError::SessionStore)?
        .is_some()
    {
        return Err(FscpV2SessionError::SessionAlreadyExists { session_id });
    }
    store
        .put_session(&owner_norm, &record)
        .await
        .map_err(FscpV2SessionError::SessionStore)?;

    Ok(FscpV2EstablishedInboundSessionV2 { session_id })
}

// ---------------------------------------------------------------------------
// First-contact inbound establishment (FCS2-5b)
// ---------------------------------------------------------------------------

/// Failure of the first-contact inbound handshake answer.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2FirstContactError<E: Error + 'static> {
    /// The wire, its sender bundle or this device's recipient entry did not
    /// verify.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// A wire field the answer needs is missing or malformed.
    #[error("FSCP v2 first contact: malformed `{0}`")]
    Malformed(&'static str),
    /// The device material refused to establish or persist the responder
    /// session.
    #[error(transparent)]
    Material(#[from] FscpV2MaterialSessionError<E>),
}

/// Answer the PQXDH handshake a first-contact wire announces.
///
/// This is the responder half of a first inbound `fscp2:` DM: the wire is
/// verified first (the embedded sender bundle, the sender signing key and both
/// signatures), so the sender identity DH key and the envelope ids come from
/// the authenticated bundle, never from caller-supplied facts. The `sessionId`
/// of the recipient entry and of the handshake must agree with
/// `announced_session_id` — the id [`receive_dm_v2`] reported as
/// [`FscpV2ReceiveError::MissingSession`]. After a successful answer the caller
/// retries [`receive_dm_v2`] with the very same wire.
///
/// A session that already exists is not an error: a redelivered first message
/// must not reset the advanced ratchet, so nothing is written and the caller
/// just retries the receive. Every wire field the session establishment needs
/// is decoded here, and nothing is written before the handshake verifies.
///
/// # Errors
///
/// - [`FscpV2FirstContactError::Envelope`] when the wire, its sender bundle or
///   this device's recipient entry does not verify;
/// - [`FscpV2FirstContactError::Malformed`] for a missing handshake, a
///   `sessionId` that disagrees with `announced_session_id`, or a handshake key
///   or ciphertext that is not canonical base64url or the right length;
/// - [`FscpV2FirstContactError::Material`] when the device material cannot
///   establish or persist the responder session, including an owner id that
///   normalizes to an empty string and a handshake naming a one-time pre-key
///   absent from the local pool.
pub async fn answer_inbound_handshake_v2<S>(
    material: &FscpV2DeviceMaterialV2,
    store: &mut S,
    owner_user_uuid: &str,
    wire: &str,
    own: &OwnEnvelopeRecipientV2,
    announced_session_id: &str,
) -> Result<(), FscpV2FirstContactError<<S as FscpV2SessionStore>::Error>>
where
    S: FscpV2SessionStore,
{
    let verified = verify_dm_envelope_v2(wire)?;
    let envelope = verified.envelope();
    let recipient = recipient_entry_for_device_v2(envelope, own)?;
    if recipient.ratchet_header.session_id_base64_url != announced_session_id {
        return Err(FscpV2FirstContactError::Malformed("receive session id"));
    }
    let handshake = recipient
        .handshake
        .as_ref()
        .ok_or(FscpV2FirstContactError::Malformed("missing handshake"))?;
    if handshake.session_id_base64_url != announced_session_id {
        return Err(FscpV2FirstContactError::Malformed("handshake session id"));
    }
    let bundle_value = envelope
        .sender_device_key_bundle
        .as_ref()
        .ok_or(FscpV2FirstContactError::Malformed("senderDeviceKeyBundle"))?;
    // The envelope verifier already checked the bundle copy; this second pass
    // parses the PQXDH public fields. Keep its failure in the envelope class
    // (`envelope_rejected`), the spec code the envelope verifier uses for a
    // rejected sender bundle.
    let sender_bundle = ActiveDeviceBundleV2::verify(bundle_value)
        .map_err(|error| EnvelopeError::Core(EnvelopeErrorV2::BundleRejected(error.to_string())))?;

    let raw_ephemeral = decode_base64url_strict_v2(&handshake.ephemeral_public_key_base64_url)
        .map_err(|_| FscpV2FirstContactError::Malformed("ephemeralPublicKeyBase64Url"))?;
    let ephemeral_public_key = X25519PublicKey::from_slice(&raw_ephemeral)
        .map_err(|_| FscpV2FirstContactError::Malformed("ephemeralPublicKeyBase64Url"))?;
    let raw_ciphertext = decode_base64url_strict_v2(&handshake.kem_ciphertext_base64_url)
        .map_err(|_| FscpV2FirstContactError::Malformed("mlKemCiphertextBase64Url"))?;
    let ml_kem_ciphertext = MlKem768Ciphertext::from_bytes(&raw_ciphertext)
        .map_err(|_| FscpV2FirstContactError::Malformed("mlKemCiphertextBase64Url"))?
        .as_bytes()
        .to_vec();
    let handshake_input = HandshakeInputV2 {
        recipient_device_key_id: handshake.recipient_device_key_id,
        recipient_signed_pre_key_id: handshake.recipient_signed_pre_key_id,
        recipient_one_time_pre_key_id: handshake.recipient_one_time_pre_key_id,
        ephemeral_public_key,
        ml_kem_ciphertext,
    };
    let raw_ratchet_dh = decode_base64url_strict_v2(&recipient.ratchet_header.dh_public_base64_url)
        .map_err(|_| FscpV2FirstContactError::Malformed("ratchetHeader.dhPublicBase64Url"))?;
    let initiator_ratchet_dh_public_key = X25519PublicKey::from_slice(&raw_ratchet_dh)
        .map_err(|_| FscpV2FirstContactError::Malformed("ratchetHeader.dhPublicBase64Url"))?;

    match material
        .establish_inbound_session(
            store,
            owner_user_uuid,
            envelope.sender_user_uuid,
            envelope.sender_device_uuid,
            envelope.key_epoch_id,
            *sender_bundle.identity_dh_public_key(),
            &handshake_input,
            &recipient.ratchet_header.session_id_base64_url,
            initiator_ratchet_dh_public_key,
        )
        .await
    {
        Ok(_) => Ok(()),
        Err(FscpV2MaterialSessionError::Session(FscpV2SessionError::SessionAlreadyExists {
            ..
        })) => Ok(()),
        Err(error) => Err(FscpV2FirstContactError::Material(error)),
    }
}

/// Parse a bundle pre-key id into the UUID the handshake block carries.
fn parse_pre_key_id(raw: &str) -> Option<Uuid> {
    Uuid::parse_str(raw).ok()
}

// ---------------------------------------------------------------------------
// Device material orchestration
// ---------------------------------------------------------------------------

/// Verify and persist an active device bundle for `owner_norm` (D30/D38).
///
/// The bundle is verified with the single `fscp_core` verifier (both
/// signatures + account-identity binding) before anything is stored.
///
/// # Errors
///
/// [`FscpV2DeviceError::Bundle`] for an invalid active bundle,
/// [`FscpV2DeviceError::Identity`] for an empty owner and
/// [`FscpV2DeviceError::Storage`] when the store fails.
pub async fn import_active_device_v2<S>(
    store: &mut S,
    owner_user_uuid: &str,
    bundle: &Value,
) -> Result<FscpV2StoredDeviceRecord, FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let active = ActiveDeviceBundleV2::verify(bundle)?;
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2DeviceError::Identity(
            fscp_client::v2::DeviceIdentityError::Malformed("owner"),
        ));
    }
    if active.user_uuid().to_string() != owner_norm {
        return Err(FscpV2DeviceError::Identity(
            fscp_client::v2::DeviceIdentityError::Malformed("userUuid"),
        ));
    }
    let record = FscpV2StoredDeviceRecord {
        device_uuid: active.device_uuid(),
        key_epoch_id: active.key_epoch_id(),
        status: FscpV2StoredDeviceStatus::Active,
        bundle: bundle.clone(),
    };
    store_record(store, owner_user_uuid, &record).await?;
    Ok(record)
}

/// Verify and persist a pending device bundle (approve target only; never
/// usable for handshake).
///
/// # Errors
///
/// [`FscpV2DeviceError::Identity`] for an invalid/v1 bundle and
/// [`FscpV2DeviceError::Storage`] when the store fails.
pub async fn import_pending_device_v2<S>(
    store: &mut S,
    owner_user_uuid: &str,
    bundle: &Value,
) -> Result<FscpV2StoredDeviceRecord, FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let pending = PendingDeviceBundleV2::verify(bundle)?;
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2DeviceError::Identity(
            fscp_client::v2::DeviceIdentityError::Malformed("owner"),
        ));
    }
    if pending.facts().user_uuid.to_string() != owner_norm {
        return Err(FscpV2DeviceError::Identity(
            fscp_client::v2::DeviceIdentityError::Malformed("userUuid"),
        ));
    }
    let record = FscpV2StoredDeviceRecord {
        device_uuid: pending.facts().device_uuid,
        key_epoch_id: pending.facts().key_epoch_id,
        status: FscpV2StoredDeviceStatus::Pending,
        bundle: bundle.clone(),
    };
    store_record(store, owner_user_uuid, &record).await?;
    Ok(record)
}

/// Load and re-verify a stored active device bundle.
///
/// # Errors
///
/// [`FscpV2DeviceError::Bundle`] when the stored active bundle no longer
/// verifies, and [`FscpV2DeviceError::Storage`] when the store fails.
pub async fn load_active_device_v2<S>(
    store: &S,
    owner_user_uuid: &str,
    device_uuid: &Uuid,
) -> Result<Option<ActiveDeviceBundleV2>, FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    let Some(record) = store
        .get_device_record(&owner_norm, device_uuid)
        .await
        .map_err(FscpV2DeviceError::Storage)?
    else {
        return Ok(None);
    };
    if record.status != FscpV2StoredDeviceStatus::Active {
        return Ok(None);
    }
    let active = ActiveDeviceBundleV2::verify(&record.bundle)?;
    Ok(Some(active))
}

/// Persist sealed account identity material for an epoch.
///
/// # Errors
///
/// [`FscpV2DeviceError::Storage`] when the store fails or the owner is empty.
pub async fn store_sealed_account_identity_v2<S>(
    store: &mut S,
    owner_user_uuid: &str,
    key_epoch_id: &Uuid,
    sealed: &SealedAccountIdentityV2,
) -> Result<(), FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2DeviceError::Identity(
            fscp_client::v2::DeviceIdentityError::Malformed("owner"),
        ));
    }
    store
        .put_sealed_account_identity(&owner_norm, key_epoch_id, sealed)
        .await
        .map_err(FscpV2DeviceError::Storage)
}

async fn store_record<S>(
    store: &mut S,
    owner_user_uuid: &str,
    record: &FscpV2StoredDeviceRecord,
) -> Result<(), FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2DeviceError::Identity(
            fscp_client::v2::DeviceIdentityError::Malformed("owner"),
        ));
    }
    store
        .put_device_record(&owner_norm, record)
        .await
        .map_err(FscpV2DeviceError::Storage)
}
