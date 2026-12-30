//! PQXDH handshake derivation (`fscp_v2.md` §4).
//!
//! Both directions consume the hybrid primitives of [`fscp_crypto::v2`] and
//! only the verified public material of the peer bundle (signature checking
//! lives in [`crate::v2::bundle`] and delegates to the single `fscp_core`
//! verifier). The module is I/O-free and never draws randomness itself: the
//! ML-KEM-768 `m` value is an explicit input, and the initial ratchet keypair
//! is supplied by the caller from [`fscp_crypto::v2::SecureRandom`].
//!
//! D36: the produced session context always carries `initiatorDeviceUuid`,
//! `initiatorKeyEpochId` and `responderKeyEpochId`. The wire header carries
//! only `sessionId`; epochs are state/backup fields.

use sha2::{Digest, Sha256};
use uuid::Uuid;

use fscp_core::v2::session_id_v2;
use fscp_crypto::v2::{
    ML_KEM_768_ENCAPSULATION_KEY_BYTES, ML_KEM_768_SHARED_SECRET_BYTES, MlKem768Ciphertext,
    MlKem768DecapsulationKey, PQXDH_TRANSCRIPT_BYTES, PqxdhClassicalSecret, RootKey,
    X25519PublicKey, X25519SecretKey, combine_hybrid_secret, derive_root_key, diffie_hellman,
};
#[cfg(test)]
use fscp_crypto::v2::{MlKem768SharedSecret, X25519SharedSecret};

use crate::v2::bundle::PqxdhRecipientPublicMaterial;
use crate::v2::error::PqxdhError;

/// PQXDH transcript domain (`fscp_v2.md` §8).
pub const PQXDH_TRANSCRIPT_DOMAIN: &str = "flora.fscp.v2.pqxdh";

/// D36 session binding: `sessionId` plus both participants' device and epoch ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PqxdhSessionContext {
    session_id: String,
    initiator_device_uuid: Uuid,
    initiator_key_epoch_id: Uuid,
    responder_key_epoch_id: Uuid,
}

impl PqxdhSessionContext {
    pub(crate) fn new(
        session_id: String,
        initiator_device_uuid: Uuid,
        initiator_key_epoch_id: Uuid,
        responder_key_epoch_id: Uuid,
    ) -> Self {
        Self {
            session_id,
            initiator_device_uuid,
            initiator_key_epoch_id,
            responder_key_epoch_id,
        }
    }

    /// `sessionId = b64u(SHA-256("flora.fscp.v2.session-id" ‖ transcript))`.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Initiator device (A).
    #[must_use]
    pub fn initiator_device_uuid(&self) -> Uuid {
        self.initiator_device_uuid
    }

    /// Epoch of the initiator's bundle used in this handshake.
    #[must_use]
    pub fn initiator_key_epoch_id(&self) -> Uuid {
        self.initiator_key_epoch_id
    }

    /// Epoch of the responder's bundle used in this handshake.
    #[must_use]
    pub fn responder_key_epoch_id(&self) -> Uuid {
        self.responder_key_epoch_id
    }
}

/// Intermediate DH/KEM outputs of a PQXDH derivation.
///
/// Test-only: the harness golden asserts every value of §4, while shipped code
/// exposes only the session context, transcript, ephemeral public key,
/// ciphertext and root key.
#[cfg(test)]
pub(crate) struct PqxdhDhOutputs {
    pub(crate) dh1: X25519SharedSecret,
    pub(crate) dh2: X25519SharedSecret,
    pub(crate) dh3: X25519SharedSecret,
    pub(crate) dh4: Option<X25519SharedSecret>,
    pub(crate) ss_x25519: PqxdhClassicalSecret,
    pub(crate) ss_mlkem: MlKem768SharedSecret,
}

/// Initiator inputs for one PQXDH handshake.
pub struct PqxdhInitiatorInput<'a> {
    /// `senderUserUuid` (A).
    pub sender_user_uuid: Uuid,
    /// `senderDeviceUuid` (A).
    pub sender_device_uuid: Uuid,
    /// A's `keyEpochId` (`initiatorKeyEpochId`).
    pub sender_key_epoch_id: Uuid,
    /// `recipientUserUuid` (B).
    pub recipient_user_uuid: Uuid,
    /// `recipientDeviceUuid` (B).
    pub recipient_device_uuid: Uuid,
    /// B's `keyEpochId` (`responderKeyEpochId`).
    pub recipient_key_epoch_id: Uuid,
    /// A's `identityDhPublicKey` private half.
    pub initiator_identity_dh_secret_key: &'a X25519SecretKey,
    /// Fresh X3DH ephemeral scalar `EK_A`.
    pub initiator_ephemeral_dh_secret_key: &'a X25519SecretKey,
    /// Verified public material of B (signed pre-key, optional one-time pre-key).
    pub recipient: &'a PqxdhRecipientPublicMaterial,
    /// FIPS 203 Encaps randomness `m`; production draws it from `SecureRandom`.
    pub ml_kem_encapsulation_random: [u8; ML_KEM_768_SHARED_SECRET_BYTES],
}

/// Initiator result of one PQXDH handshake.
pub struct PqxdhInitiatorDerivation {
    pub(crate) context: PqxdhSessionContext,
    pub(crate) transcript: [u8; PQXDH_TRANSCRIPT_BYTES],
    pub(crate) ephemeral_public_key: X25519PublicKey,
    pub(crate) ml_kem_ciphertext: MlKem768Ciphertext,
    pub(crate) root_key: RootKey,
    pub(crate) responder_signed_pre_key_dh_public_key: X25519PublicKey,
    #[cfg(test)]
    pub(crate) dh_outputs: PqxdhDhOutputs,
}

impl PqxdhInitiatorDerivation {
    /// D36 session context.
    #[must_use]
    pub fn context(&self) -> &PqxdhSessionContext {
        &self.context
    }

    /// `sessionId` for `handshake.sessionIdBase64Url`.
    #[must_use]
    pub fn session_id(&self) -> &str {
        self.context.session_id()
    }

    /// 32-byte PQXDH transcript.
    #[must_use]
    pub fn transcript(&self) -> &[u8; PQXDH_TRANSCRIPT_BYTES] {
        &self.transcript
    }

    /// `EK_A` public half for `handshake.ephemeralPublicKeyBase64Url`.
    #[must_use]
    pub fn ephemeral_public_key(&self) -> &X25519PublicKey {
        &self.ephemeral_public_key
    }

    /// `ct_mlkem` for `handshake.mlKemCiphertextBase64Url`.
    #[must_use]
    pub fn ml_kem_ciphertext(&self) -> &MlKem768Ciphertext {
        &self.ml_kem_ciphertext
    }

    /// Hybrid root key `SK`.
    #[must_use]
    pub fn root_key(&self) -> &RootKey {
        &self.root_key
    }
}

impl core::fmt::Debug for PqxdhInitiatorDerivation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PqxdhInitiatorDerivation")
            .field("context", &self.context)
            .field("ephemeral_public_key", &self.ephemeral_public_key)
            .finish_non_exhaustive()
    }
}

/// Responder one-time pre-key private material selected by the handshake.
pub struct ResponderOneTimePreKey<'a> {
    /// `preKeyId` from the handshake.
    pub pre_key_id: &'a str,
    /// X25519 private half of the one-time pre-key.
    pub dh_secret_key: &'a X25519SecretKey,
    /// ML-KEM-768 private half of the one-time pre-key.
    pub ml_kem_secret_key: &'a MlKem768DecapsulationKey,
}

/// Responder inputs for one PQXDH handshake.
pub struct PqxdhResponderInput<'a> {
    /// `senderUserUuid` (A) from the verified sender bundle.
    pub sender_user_uuid: Uuid,
    /// `senderDeviceUuid` (A) from the verified sender bundle.
    pub sender_device_uuid: Uuid,
    /// A's `keyEpochId` (`initiatorKeyEpochId`).
    pub sender_key_epoch_id: Uuid,
    /// This device's `userUuid`.
    pub recipient_user_uuid: Uuid,
    /// This device's `deviceUuid`.
    pub recipient_device_uuid: Uuid,
    /// This device's `keyEpochId` (`responderKeyEpochId`).
    pub recipient_key_epoch_id: Uuid,
    /// `identityDhPublicKey` of the verified sender bundle.
    pub sender_identity_dh_public_key: X25519PublicKey,
    /// `handshake.ephemeralPublicKeyBase64Url`.
    pub initiator_ephemeral_public_key: X25519PublicKey,
    /// This device's `deviceKeyId`.
    pub recipient_device_key_id: Uuid,
    /// `handshake.recipientDeviceKeyId`.
    pub handshake_recipient_device_key_id: &'a str,
    /// This device's `signedPreKeyId`.
    pub signed_pre_key_id: &'a str,
    /// `handshake.recipientSignedPreKeyId`.
    pub handshake_signed_pre_key_id: &'a str,
    /// Selected one-time pre-key private halves, if the handshake names one.
    pub one_time_pre_key: Option<ResponderOneTimePreKey<'a>>,
    /// `handshake.recipientOneTimePreKeyId`.
    pub handshake_one_time_pre_key_id: Option<&'a str>,
    /// `handshake.sessionIdBase64Url` as received.
    pub received_session_id: &'a str,
    /// This device's identity DH private half.
    pub identity_dh_secret_key: &'a X25519SecretKey,
    /// This device's signed pre-key DH private half.
    pub signed_pre_key_dh_secret_key: &'a X25519SecretKey,
    /// This device's signed pre-key ML-KEM-768 private half.
    pub signed_pre_key_ml_kem_secret_key: &'a MlKem768DecapsulationKey,
    /// `handshake.mlKemCiphertextBase64Url`.
    pub ml_kem_ciphertext: &'a MlKem768Ciphertext,
}

/// Responder result of one PQXDH handshake.
pub struct PqxdhResponderDerivation {
    pub(crate) context: PqxdhSessionContext,
    pub(crate) transcript: [u8; PQXDH_TRANSCRIPT_BYTES],
    pub(crate) root_key: RootKey,
    #[cfg(test)]
    pub(crate) dh_outputs: PqxdhDhOutputs,
}

impl PqxdhResponderDerivation {
    /// D36 session context.
    #[must_use]
    pub fn context(&self) -> &PqxdhSessionContext {
        &self.context
    }

    /// `sessionId`; equal to the initiator's value or the handshake was rejected.
    #[must_use]
    pub fn session_id(&self) -> &str {
        self.context.session_id()
    }

    /// 32-byte PQXDH transcript.
    #[must_use]
    pub fn transcript(&self) -> &[u8; PQXDH_TRANSCRIPT_BYTES] {
        &self.transcript
    }

    /// Hybrid root key `SK`.
    #[must_use]
    pub fn root_key(&self) -> &RootKey {
        &self.root_key
    }
}

impl core::fmt::Debug for PqxdhResponderDerivation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PqxdhResponderDerivation")
            .field("context", &self.context)
            .finish_non_exhaustive()
    }
}

/// Derive the initiator side of PQXDH (§4 steps 1–6).
///
/// # Errors
///
/// [`PqxdhError::Crypto`] on a low-order X25519 point or a KDF failure, and
/// [`PqxdhError::TranscriptFieldTooLong`] if a transcript field exceeds `u16`.
pub fn derive_pqxdh_initiator(
    input: &PqxdhInitiatorInput<'_>,
) -> Result<PqxdhInitiatorDerivation, PqxdhError> {
    let identity_public_key = input.initiator_identity_dh_secret_key.public_key();
    let ephemeral_public_key = input.initiator_ephemeral_dh_secret_key.public_key();
    let recipient = input.recipient;

    let (kem_public_key, one_time_pre_key_id) = match &recipient.one_time_pre_key {
        Some(one_time) => (
            one_time.ml_kem_public_key.to_bytes(),
            Some(one_time.pre_key_id.clone()),
        ),
        None => (recipient.signed_pre_key_ml_kem_public_key.to_bytes(), None),
    };
    let kem_encapsulation_key = match &recipient.one_time_pre_key {
        Some(one_time) => &one_time.ml_kem_public_key,
        None => &recipient.signed_pre_key_ml_kem_public_key,
    };
    let (ml_kem_ciphertext, ss_mlkem) =
        kem_encapsulation_key.encapsulate_deterministic(&input.ml_kem_encapsulation_random);

    let dh1 = diffie_hellman(
        input.initiator_identity_dh_secret_key,
        &recipient.signed_pre_key_dh_public_key,
    )?;
    let dh2 = diffie_hellman(
        input.initiator_ephemeral_dh_secret_key,
        &recipient.identity_dh_public_key,
    )?;
    let dh3 = diffie_hellman(
        input.initiator_ephemeral_dh_secret_key,
        &recipient.signed_pre_key_dh_public_key,
    )?;
    #[cfg(test)]
    let mut dh4 = None;
    let ss_x25519 = match &recipient.one_time_pre_key {
        Some(one_time) => {
            let one_time_dh = diffie_hellman(
                input.initiator_ephemeral_dh_secret_key,
                &one_time.dh_public_key,
            )?;
            let secret =
                PqxdhClassicalSecret::with_one_time_pre_key(&dh1, &dh2, &dh3, &one_time_dh);
            #[cfg(test)]
            {
                dh4 = Some(one_time_dh);
            }
            secret
        }
        None => PqxdhClassicalSecret::without_one_time_pre_key(&dh1, &dh2, &dh3),
    };

    let transcript = TranscriptFields {
        sender_user_uuid: input.sender_user_uuid,
        sender_device_uuid: input.sender_device_uuid,
        recipient_user_uuid: input.recipient_user_uuid,
        recipient_device_uuid: input.recipient_device_uuid,
        initiator_identity_dh_public: &identity_public_key,
        responder_identity_dh_public: &recipient.identity_dh_public_key,
        initiator_ephemeral_public: &ephemeral_public_key,
        responder_signed_pre_key_dh_public: &recipient.signed_pre_key_dh_public_key,
        responder_one_time_pre_key_dh_public: recipient
            .one_time_pre_key
            .as_ref()
            .map(|one_time| &one_time.dh_public_key),
        kem_public_key: &kem_public_key,
        kem_ciphertext: ml_kem_ciphertext.as_bytes(),
        signed_pre_key_id: &recipient.signed_pre_key_id,
        one_time_pre_key_id: one_time_pre_key_id.as_deref(),
    }
    .digest()?;

    let session_id = session_id_v2(&transcript).map_err(|_| PqxdhError::SessionIdDerivation)?;
    let hybrid = combine_hybrid_secret(&ss_x25519, &ss_mlkem);
    let root_key = derive_root_key(&hybrid, &transcript)?;

    Ok(PqxdhInitiatorDerivation {
        context: PqxdhSessionContext::new(
            session_id,
            input.sender_device_uuid,
            input.sender_key_epoch_id,
            input.recipient_key_epoch_id,
        ),
        transcript,
        ephemeral_public_key,
        ml_kem_ciphertext,
        root_key,
        responder_signed_pre_key_dh_public_key: recipient.signed_pre_key_dh_public_key,
        #[cfg(test)]
        dh_outputs: PqxdhDhOutputs {
            dh1,
            dh2,
            dh3,
            dh4,
            ss_x25519,
            ss_mlkem,
        },
    })
}

/// Derive the responder side of PQXDH (§4 steps 0a, 2, 3, 5).
///
/// # Errors
///
/// [`PqxdhError::RecipientDeviceKeyMismatch`],
/// [`PqxdhError::SignedPreKeyMismatch`],
/// [`PqxdhError::OneTimePreKeyMismatch`] or
/// [`PqxdhError::SessionIdMismatch`] when the handshake does not name this
/// device's pre-keys or yields another transcript; plus [`PqxdhError::Crypto`].
pub fn derive_pqxdh_responder(
    input: &PqxdhResponderInput<'_>,
) -> Result<PqxdhResponderDerivation, PqxdhError> {
    if input.recipient_device_key_id.to_string() != input.handshake_recipient_device_key_id {
        return Err(PqxdhError::RecipientDeviceKeyMismatch);
    }
    if input.signed_pre_key_id != input.handshake_signed_pre_key_id {
        return Err(PqxdhError::SignedPreKeyMismatch);
    }
    match (&input.one_time_pre_key, input.handshake_one_time_pre_key_id) {
        (Some(one_time), Some(pre_key_id)) if one_time.pre_key_id == pre_key_id => {}
        (None, None) => {}
        _ => return Err(PqxdhError::OneTimePreKeyMismatch),
    }

    let signed_pre_key_dh_public = input.signed_pre_key_dh_secret_key.public_key();
    let signed_pre_key_ml_kem_public = input
        .signed_pre_key_ml_kem_secret_key
        .encapsulation_key()
        .to_bytes();
    let one_time_dh_public = input
        .one_time_pre_key
        .as_ref()
        .map(|one_time| one_time.dh_secret_key.public_key());
    let one_time_kem_public: Option<[u8; ML_KEM_768_ENCAPSULATION_KEY_BYTES]> = input
        .one_time_pre_key
        .as_ref()
        .map(|one_time| one_time.ml_kem_secret_key.encapsulation_key().to_bytes());
    let kem_public_key = match &one_time_kem_public {
        Some(public) => public.as_slice(),
        None => signed_pre_key_ml_kem_public.as_slice(),
    };

    let dh1 = diffie_hellman(
        input.signed_pre_key_dh_secret_key,
        &input.sender_identity_dh_public_key,
    )?;
    let dh2 = diffie_hellman(
        input.identity_dh_secret_key,
        &input.initiator_ephemeral_public_key,
    )?;
    let dh3 = diffie_hellman(
        input.signed_pre_key_dh_secret_key,
        &input.initiator_ephemeral_public_key,
    )?;
    #[cfg(test)]
    let mut dh4 = None;
    let ss_x25519 = match &input.one_time_pre_key {
        Some(one_time) => {
            let one_time_dh = diffie_hellman(
                one_time.dh_secret_key,
                &input.initiator_ephemeral_public_key,
            )?;
            let secret =
                PqxdhClassicalSecret::with_one_time_pre_key(&dh1, &dh2, &dh3, &one_time_dh);
            #[cfg(test)]
            {
                dh4 = Some(one_time_dh);
            }
            secret
        }
        None => PqxdhClassicalSecret::without_one_time_pre_key(&dh1, &dh2, &dh3),
    };
    let ss_mlkem = match &input.one_time_pre_key {
        Some(one_time) => one_time
            .ml_kem_secret_key
            .decapsulate(input.ml_kem_ciphertext),
        None => input
            .signed_pre_key_ml_kem_secret_key
            .decapsulate(input.ml_kem_ciphertext),
    };

    let one_time_pre_key_id = input
        .one_time_pre_key
        .as_ref()
        .map(|one_time| one_time.pre_key_id);
    let responder_identity_dh_public = input.identity_dh_secret_key.public_key();
    let transcript = TranscriptFields {
        sender_user_uuid: input.sender_user_uuid,
        sender_device_uuid: input.sender_device_uuid,
        recipient_user_uuid: input.recipient_user_uuid,
        recipient_device_uuid: input.recipient_device_uuid,
        initiator_identity_dh_public: &input.sender_identity_dh_public_key,
        responder_identity_dh_public: &responder_identity_dh_public,
        initiator_ephemeral_public: &input.initiator_ephemeral_public_key,
        responder_signed_pre_key_dh_public: &signed_pre_key_dh_public,
        responder_one_time_pre_key_dh_public: one_time_dh_public.as_ref(),
        kem_public_key,
        kem_ciphertext: input.ml_kem_ciphertext.as_bytes(),
        signed_pre_key_id: input.signed_pre_key_id,
        one_time_pre_key_id,
    }
    .digest()?;

    let session_id = session_id_v2(&transcript).map_err(|_| PqxdhError::SessionIdDerivation)?;
    if session_id != input.received_session_id {
        return Err(PqxdhError::SessionIdMismatch);
    }
    let hybrid = combine_hybrid_secret(&ss_x25519, &ss_mlkem);
    let root_key = derive_root_key(&hybrid, &transcript)?;

    Ok(PqxdhResponderDerivation {
        context: PqxdhSessionContext::new(
            session_id,
            input.sender_device_uuid,
            input.sender_key_epoch_id,
            input.recipient_key_epoch_id,
        ),
        transcript,
        root_key,
        #[cfg(test)]
        dh_outputs: PqxdhDhOutputs {
            dh1,
            dh2,
            dh3,
            dh4,
            ss_x25519,
            ss_mlkem,
        },
    })
}

struct TranscriptFields<'a> {
    sender_user_uuid: Uuid,
    sender_device_uuid: Uuid,
    recipient_user_uuid: Uuid,
    recipient_device_uuid: Uuid,
    initiator_identity_dh_public: &'a X25519PublicKey,
    responder_identity_dh_public: &'a X25519PublicKey,
    initiator_ephemeral_public: &'a X25519PublicKey,
    responder_signed_pre_key_dh_public: &'a X25519PublicKey,
    responder_one_time_pre_key_dh_public: Option<&'a X25519PublicKey>,
    kem_public_key: &'a [u8],
    kem_ciphertext: &'a [u8],
    signed_pre_key_id: &'a str,
    one_time_pre_key_id: Option<&'a str>,
}

impl TranscriptFields<'_> {
    fn digest(&self) -> Result<[u8; PQXDH_TRANSCRIPT_BYTES], PqxdhError> {
        let mut preimage = Vec::new();
        preimage.extend_from_slice(PQXDH_TRANSCRIPT_DOMAIN.as_bytes());
        for uuid in [
            self.sender_user_uuid,
            self.sender_device_uuid,
            self.recipient_user_uuid,
            self.recipient_device_uuid,
        ] {
            append_lp(&mut preimage, uuid.to_string().as_bytes())?;
        }
        for key in [
            self.initiator_identity_dh_public,
            self.responder_identity_dh_public,
            self.initiator_ephemeral_public,
            self.responder_signed_pre_key_dh_public,
        ] {
            append_lp(&mut preimage, key.as_bytes())?;
        }
        append_lp(
            &mut preimage,
            self.responder_one_time_pre_key_dh_public
                .map_or(&[][..], |key| key.as_bytes()),
        )?;
        append_lp(&mut preimage, self.kem_public_key)?;
        append_lp(&mut preimage, self.kem_ciphertext)?;
        append_lp(&mut preimage, self.signed_pre_key_id.as_bytes())?;
        append_lp(
            &mut preimage,
            self.one_time_pre_key_id.unwrap_or("").as_bytes(),
        )?;

        let mut transcript = [0_u8; PQXDH_TRANSCRIPT_BYTES];
        transcript.copy_from_slice(&Sha256::digest(&preimage));
        Ok(transcript)
    }
}

fn append_lp(out: &mut Vec<u8>, value: &[u8]) -> Result<(), PqxdhError> {
    let length = u16::try_from(value.len()).map_err(|_| PqxdhError::TranscriptFieldTooLong)?;
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(value);
    Ok(())
}
