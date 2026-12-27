//! Device recovery — the trusted-device D2D transport and the `unlock-complete` flow
//! (`documents/security/e2e_security.md` §Devices, §Unlock-complete contract).
//!
//! The server half already exists: `POST`/`GET .../devices/{deviceUuid}/recover-key` store and
//! return the opaque `DeviceToDeviceRecoveryEnvelope`, and
//! `POST .../unlock-complete/challenge` + `POST .../unlock-complete` finish a recovery session in
//! the `recovering` FSM. This module is the I/O-free client orchestration between them; the
//! envelope crypto itself stays in `fscp_client::device_recovery` (build/open, golden-vector
//! pinned) and the device registry stays in [`crate::devices`].
//!
//! # Why a separate port
//!
//! [`crate::FscpDeviceApi`] is the registry surface and [`crate::E2eApi`] the bootstrap/backup
//! surface; recovery has its own routes and its own proof-token vocabulary, so it gets its own
//! port instead of widening the established traits for every adapter and fake.
//!
//! # The two halves
//!
//! - **Source** ([`deliver_recovery_envelope`]): an already-trusted device reads the target's
//!   registry row, builds a signed envelope encrypted to the target agreement key and posts it to
//!   the target's `recover-key` route. The target agreement key is taken from the registry, never
//!   from the caller, so an envelope cannot be encrypted to a key the server did not attest.
//! - **Target** ([`complete_unlock_recovery`]): the new device fetches the stored envelope,
//!   verifies the source against the registry, opens the payload with its own agreement key,
//!   re-encrypts the recovered epochs into a fresh password backup, signs the server's canonical
//!   `flora.messaging.unlock-complete.v1` line with every recovered epoch identity and posts the
//!   request. Afterwards it re-reads the registry to learn the device id the server minted for the
//!   now-active row.
//!
//! # Security invariants
//!
//! - The envelope is opened only with the target agreement private key and only after the source
//!   signing key was read from the epoch registry (`Active` row); a key carried by the envelope is
//!   never trusted.
//! - Recovered epochs are written into the new backup with [`KeyEpochStatus::Recovered`], so the
//!   epoch-set commitment genuinely differs from the pre-recovery one — the server rejects a
//!   successful `unlock-complete` whose commitment did not change.
//! - The recovered signing secrets are normalised to the 64-byte libsodium layout, so
//!   `restore_local_material_from_backup_plaintext` can read the new backup and a 32-byte seed in
//!   the D2D payload never silently truncates.
//! - Device public halves sent to `unlock-complete` are decoded and length-checked before the
//!   write; an empty or malformed key fails closed instead of minting a broken registry row.
//! - The kernel never persists: it returns the restored [`FscpLocalMaterial`] and the host
//!   overwrites the profile record, which is the wipe of the pre-recovery identity.
//!
//! # Replays and the commitment
//!
//! `unlock-complete` succeeds only when the new epoch-set commitment differs from the stored one.
//! Recovered epochs are written as [`KeyEpochStatus::Recovered`], which changes the commitment of
//! a pre-recovery `active` set. A repeated recovery of an already-`recovered` set reproduces the
//! same commitment; the server rejects it with `409 epoch_set_hash_unchanged`, and the kernel
//! passes the status through unchanged instead of masking it as success.
//!
//! # Deliberately deferred
//!
//! The target-side UI (waiting panel, password form), storage wipes beyond the profile record and
//! the push notification are separate slices; this module owns the transport orchestration, the
//! pending-device enrollment and the crypto composition.
//!
//! # Target-side enrollment
//!
//! A browser with no material cannot open the password backup of a reset account (the backup is
//! still wrapped with the old password). [`begin_pending_enrollment`] creates a fresh device
//! identity, registers it pending in the epoch named by the backup's `primaryKeyEpochId` and marks
//! the returned material as pending: [`crate::resolve_fscp_material_on_device`] then reports
//! `registration_pending` without reconciling a device identity against the epoch keys. Once the
//! trusted device approved the row and delivered the envelope, [`complete_unlock_recovery`] finishes
//! the recovery and [`adopt_recovered_material`] composes the usable profile (recovered epoch halves
//! plus the pending identity as the device keypair).

use std::fmt;
use std::future::Future;

use flora_client::{Rng, TransportError};
use fscp_client::{
    BuildDeviceRecoveryEnvelopeParams, ConversationKeyBackup, CreateKeyBackupParams,
    DeviceRecoveryBuildError, DeviceRecoveryExpectations, FscpDeviceKeys,
    FscpDeviceRecoveryEnvelope, FscpDeviceRecoveryEpoch, FscpDeviceRecoveryOpenErrorCategory,
    FscpDeviceRecoveryPayload, FscpLocalMaterial, FscpLocalMaterialError, FscpProfileRecord,
    KeyBackupBuildError, KeyBackupPlaintext, KeyEpochBackupEntry, KeyEpochStatus,
    OpenDeviceRecoveryEnvelopeParams, build_device_recovery_envelope, create_initial_fscp_identity,
    create_key_backup, local_material_from_profile_record, open_device_recovery_envelope,
};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{ED25519_SECRET_KEY_BYTES, ED25519_SEED_BYTES, Ed25519Keypair};
use serde_json::Value;

use crate::devices::{
    FscpDeviceApi, FscpDeviceEntry, FscpDeviceError, FscpDeviceStatus, FscpEnrollmentState,
    device_signing_public_key_base64_url, list_devices, register_pending_device,
};
use crate::keys::normalize_owner;
use crate::port::E2eApi;
use crate::resolve::fill_from_rng;
use crate::sync::{read_backup_revision, read_epoch_set_revision, uuid_v4_from_rng};

/// Domain of the `unlock-complete` canonical signing line (frozen server contract).
pub const UNLOCK_COMPLETE_CANONICAL_DOMAIN: &str = "flora.messaging.unlock-complete.v1";

/// Width of an Ed25519 public key.
const ED25519_PUBLIC_KEY_BYTES: usize = 32;
/// Width of an X25519 public key.
const X25519_PUBLIC_KEY_BYTES: usize = 32;

/// The recovery routes of `e2e_security.md` §Devices and §Unlock-complete.
///
/// Payloads stay [`Value`]: the server DTOs are generated in `flora-messaging-contracts`, but the
/// client crate does not depend on Social contracts, and the shapes are flat objects.
pub trait FscpRecoveryApi {
    /// `GET /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/recover-key`.
    ///
    /// The target device fetches the envelope another device stored for it.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails (`404` when nothing is stored or expired).
    fn get_recovery_envelope(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
    ) -> impl Future<Output = Result<Value, TransportError>>;

    /// `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/recover-key`.
    ///
    /// The trusted source device hands the envelope to the target device through the server.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn post_recovery_envelope(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
        payload: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;

    /// `POST /api/messaging/e2e/unlock-complete/challenge`.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails (only the `recovering` FSM answers).
    fn request_unlock_challenge(&self) -> impl Future<Output = Result<Value, TransportError>>;

    /// `POST /api/messaging/e2e/unlock-complete`.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails; a rejection keeps its HTTP status.
    fn unlock_complete(
        &self,
        payload: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;
}

/// Failure of one recovery step.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpRecoveryError {
    /// The server call failed (network, status, deadline).
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// The server payload lacks a field the kernel consumes or contradicts itself.
    #[error("FSCP recovery: malformed server payload.")]
    Protocol,
    /// This device has no registry row in the epoch (or it is neither pending nor active).
    #[error("FSCP recovery: this device is not a recovery target in the epoch.")]
    NotRegistered,
    /// The source device has no `Active` row in the epoch.
    #[error("FSCP recovery: the source device is missing or not active.")]
    SourceNotActive,
    /// The envelope failed the kernel open (binding, signature, AEAD, payload shape).
    #[error("FSCP recovery: envelope rejected ({category}): {message}")]
    Envelope {
        /// Frozen failure category of the open.
        category: FscpDeviceRecoveryOpenErrorCategory,
        /// The SoT message text.
        message: String,
    },
    /// A recovered key is not decodable local material.
    #[error(transparent)]
    Material(#[from] FscpLocalMaterialError),
    /// The payload carries no epoch with the requested primary id.
    #[error("FSCP recovery: the envelope carries no primary key epoch.")]
    MissingPrimaryEpoch,
    /// An Ed25519 key is not a 32-byte seed or a 64-byte libsodium secret.
    #[error("FSCP recovery: a signing key is invalid.")]
    Signing,
    /// The new password backup could not be built.
    #[error("FSCP recovery: key backup build failed: {0}")]
    Build(#[from] KeyBackupBuildError),
    /// The envelope could not be built by the source device.
    #[error("FSCP recovery: envelope build failed: {0}")]
    EnvelopeBuild(#[from] DeviceRecoveryBuildError),
    /// The account password is empty, so the recovered backup cannot be rewrapped.
    #[error("FSCP recovery: the account password is empty.")]
    NoPassword,
    /// `unlock-complete` needs a proof token and neither the caller nor the stored envelope
    /// supplied one.
    #[error("FSCP recovery: unlock-complete needs a trusted-device approval token.")]
    MissingProof,
    /// The injected entropy source refused the identity generation (the port cannot fail, so
    /// this is defensive).
    #[error("FSCP recovery: the entropy source failed.")]
    RandomSource,
}

impl From<FscpDeviceError> for FscpRecoveryError {
    fn from(error: FscpDeviceError) -> Self {
        match error {
            FscpDeviceError::Transport(error) => Self::Transport(error),
            FscpDeviceError::Protocol => Self::Protocol,
            FscpDeviceError::NotRegistered => Self::NotRegistered,
            FscpDeviceError::Signing => Self::Signing,
            FscpDeviceError::RandomSource => Self::RandomSource,
        }
    }
}

/// `GET .../recover-key` body, parsed strictly.
#[derive(Clone, PartialEq, Eq)]
pub struct FscpRecoveryEnvelopeResponse {
    /// The opaque envelope, exactly as the source device signed it.
    pub envelope: FscpDeviceRecoveryEnvelope,
    /// Server-attested source device id (must agree with the envelope).
    pub source_device_uuid: String,
    /// Server-attested recovery request id (must agree with the envelope).
    pub recovery_request_id: String,
    /// Server `createdAt` string, passed through.
    pub created_at: String,
    /// Server `expiresAt` string; the server refuses an expired envelope before this read.
    pub expires_at: String,
    /// Short-lived approval token the source relayed with the envelope, when present.
    ///
    /// `unlock-complete` accepts it as its `trustedDeviceApprovalToken` proof; the
    /// server bound it to this epoch and target device when the envelope was stored.
    pub trusted_device_approval_token: Option<String>,
}

impl fmt::Debug for FscpRecoveryEnvelopeResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FscpRecoveryEnvelopeResponse")
            .field("envelope", &self.envelope)
            .field("source_device_uuid", &self.source_device_uuid)
            .field("recovery_request_id", &self.recovery_request_id)
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .field(
                "trusted_device_approval_token",
                &self
                    .trusted_device_approval_token
                    .as_ref()
                    .map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// `POST .../unlock-complete/challenge` body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpUnlockChallenge {
    /// Single-use challenge id.
    pub challenge_id: String,
    /// Reset/recovery session the challenge belongs to.
    pub reset_request_id: String,
    /// Server expiry string, passed through.
    pub expires_at: String,
    /// Human-readable canonical preview (informational).
    pub canonical_payload_preview: String,
}

/// One epoch recovered from the envelope, in the canonical 64-byte signing form.
///
/// `Debug` redacts both private halves: the struct travels through logs and soft errors, and the
/// root key / epoch identity are exactly the secrets the whole recovery protects.
#[derive(Clone, PartialEq, Eq)]
pub struct FscpRecoveredEpoch {
    /// Key epoch id, lowercased.
    pub key_epoch_id: String,
    /// Epoch root (agreement) private key, unpadded base64url.
    pub root_key_base64_url: String,
    /// Epoch identity secret in the 64-byte libsodium layout, unpadded base64url.
    pub signing_private_key_base64_url: String,
    /// Epoch identity public key, unpadded base64url.
    pub signing_public_key_base64_url: String,
    /// Conversation key backups passed through from the envelope.
    pub conversation_key_backups: Vec<Value>,
}

impl fmt::Debug for FscpRecoveredEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FscpRecoveredEpoch")
            .field("key_epoch_id", &self.key_epoch_id)
            .field("root_key_base64_url", &"<redacted>")
            .field("signing_private_key_base64_url", &"<redacted>")
            .field(
                "signing_public_key_base64_url",
                &self.signing_public_key_base64_url,
            )
            .field("conversation_key_backups", &self.conversation_key_backups)
            .finish()
    }
}

/// Everything the envelope carried, plus the primary epoch's local material.
#[derive(Debug)]
pub struct FscpRecoveredMaterial {
    /// Epoch the caller asked to restore as the active one.
    pub primary_key_epoch_id: String,
    /// Every transferred epoch, sorted by id.
    pub epochs: Vec<FscpRecoveredEpoch>,
    /// Primary epoch halves; `device_uuid_from_server` is the recovery target's row id.
    pub material: FscpLocalMaterial,
}

/// Inputs of [`open_recovered_material`].
#[derive(Clone, Copy)]
pub struct OpenRecoveredMaterialParams<'a> {
    /// Parsed `recover-key` body.
    pub response: &'a FscpRecoveryEnvelopeResponse,
    /// Registry rows of the epoch (`GET .../devices`).
    pub devices: &'a [FscpDeviceEntry],
    /// Account id (owner).
    pub owner_user_uuid: &'a str,
    /// This device's server id — the recovery target the envelope was stored for.
    pub target_device_uuid: &'a str,
    /// This device's X25519 agreement private scalar.
    pub target_agreement_private_key: &'a [u8],
    /// Epoch the caller wants as the primary one (`primaryKeyEpochId` of the new backup).
    pub primary_key_epoch_id: &'a str,
}

impl fmt::Debug for OpenRecoveredMaterialParams<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenRecoveredMaterialParams")
            .field("response", &self.response)
            .field("devices", &self.devices)
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("target_device_uuid", &self.target_device_uuid)
            .field("target_agreement_private_key", &&"<redacted>")
            .field("primary_key_epoch_id", &self.primary_key_epoch_id)
            .finish()
    }
}

/// Result of a delivered envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpRecoveryDelivery {
    /// Request id the source signed into the envelope.
    pub recovery_request_id: String,
    /// Server expiry of the stored envelope.
    pub expires_at: String,
}

/// Result of a completed target-side recovery.
#[derive(Debug)]
pub struct FscpRecoveryCompleted {
    /// Server id of the now-active device row this device's keys are bound to.
    pub device_uuid: String,
    /// Primary epoch written into the new backup.
    pub primary_key_epoch_id: String,
    /// Every recovered epoch, sorted by id.
    pub epochs: Vec<FscpRecoveredEpoch>,
    /// Restored material with [`FscpLocalMaterial::device_uuid_from_server`] set.
    pub material: FscpLocalMaterial,
}

/// Inputs of [`deliver_recovery_envelope`].
#[derive(Clone, Copy)]
pub struct DeliverRecoveryParams<'a> {
    /// Account id (owner).
    pub owner_user_uuid: &'a str,
    /// Key epoch the envelope belongs to.
    pub key_epoch_id: &'a str,
    /// This (trusted) device's server id.
    pub source_device_uuid: &'a str,
    /// This device's Ed25519 signing key: a 32-byte seed or the 64-byte libsodium secret.
    pub source_device_signing_private_key: &'a [u8],
    /// Target (new) device's server id.
    pub target_device_uuid: &'a str,
    /// Epoch material to transfer.
    pub payload: &'a FscpDeviceRecoveryPayload,
    /// Short-lived approval token the approving device relays with the envelope.
    ///
    /// The target needs it for `unlock-complete`; the server stores it next to the
    /// envelope after binding it to this epoch and target, and returns it on
    /// `GET recover-key`.
    pub trusted_device_approval_token: Option<&'a str>,
}

impl fmt::Debug for DeliverRecoveryParams<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeliverRecoveryParams")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("source_device_uuid", &self.source_device_uuid)
            .field("source_device_signing_private_key", &&"<redacted>")
            .field("target_device_uuid", &self.target_device_uuid)
            .field("payload", &&"<redacted>")
            .field(
                "trusted_device_approval_token",
                &self.trusted_device_approval_token.map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// Fields of the `unlock-complete` canonical line, in the order the server joins them.
#[derive(Debug, Clone, Copy)]
pub struct UnlockCompleteCanonical<'a> {
    /// Account id.
    pub owner_user_uuid: &'a str,
    /// Reset/recovery session id from the challenge.
    pub reset_request_id: &'a str,
    /// Challenge id.
    pub challenge_id: &'a str,
    /// `backupKeyId` of the new password backup.
    pub backup_key_id: &'a str,
    /// `backupRevision` of the new password backup.
    pub backup_revision: u64,
    /// `epochSetHashBase64Url` of the new password backup.
    pub epoch_set_hash_base64_url: &'a str,
    /// Recovered epoch ids; sorted inside.
    pub recovered_key_epoch_ids: &'a [String],
}

/// Inputs of [`build_unlock_complete_payload`].
#[derive(Clone, Copy)]
pub struct BuildUnlockCompleteParams<'a> {
    /// Account id (owner).
    pub owner_user_uuid: &'a str,
    /// Challenge answered with this request.
    pub challenge: &'a FscpUnlockChallenge,
    /// Material opened from the envelope.
    pub recovered: &'a FscpRecoveredMaterial,
    /// The account password the new backup is wrapped under.
    pub password: &'a str,
    /// `backupRevision` of the server backup being replaced (`0` when none exists).
    pub existing_backup_revision: u64,
    /// `epochSetRevision` of the server backup being replaced (`0` when none exists).
    pub existing_epoch_set_revision: u64,
    /// This device's Ed25519 public key (the one registered as pending).
    pub device_signing_public_key_base64_url: &'a str,
    /// This device's X25519 agreement public key (the one registered as pending).
    pub device_agreement_public_key_base64_url: &'a str,
    /// Short-lived proof token issued by `approve` or the recovery-backup read.
    pub proof: FscpUnlockProof<'a>,
}

impl fmt::Debug for BuildUnlockCompleteParams<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BuildUnlockCompleteParams")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("challenge", &self.challenge)
            .field("recovered", &self.recovered)
            .field("password", &&"<redacted>")
            .field("existing_backup_revision", &self.existing_backup_revision)
            .field(
                "existing_epoch_set_revision",
                &self.existing_epoch_set_revision,
            )
            .field(
                "device_signing_public_key_base64_url",
                &self.device_signing_public_key_base64_url,
            )
            .field(
                "device_agreement_public_key_base64_url",
                &self.device_agreement_public_key_base64_url,
            )
            .field("proof", &self.proof)
            .finish()
    }
}

/// The short-lived proof `unlock-complete` requires; exactly one kind is sent.
#[derive(Clone, Copy)]
pub enum FscpUnlockProof<'a> {
    /// `recoveryUnlockToken` from `GET recovery-backup/{recoveryKeyId}` in `recovering`.
    RecoveryUnlock(&'a str),
    /// `trustedDeviceApprovalToken` from `POST .../devices/{deviceUuid}/approve`.
    TrustedDeviceApproval(&'a str),
}

impl fmt::Debug for FscpUnlockProof<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RecoveryUnlock(_) => f.write_str("RecoveryUnlock(<redacted>)"),
            Self::TrustedDeviceApproval(_) => f.write_str("TrustedDeviceApproval(<redacted>)"),
        }
    }
}

/// Inputs of [`complete_unlock_recovery`].
#[derive(Clone, Copy)]
pub struct FscpUnlockRecoveryOptions<'a> {
    /// Account id (owner).
    pub owner_user_uuid: &'a str,
    /// Key epoch being recovered.
    pub key_epoch_id: &'a str,
    /// This device's server id (the pending recovery target).
    pub target_device_uuid: &'a str,
    /// This device's X25519 agreement private scalar.
    pub target_agreement_private_key: &'a [u8],
    /// Epoch to restore as the active one.
    pub primary_key_epoch_id: &'a str,
    /// Password that wraps the new backup; blank is refused before any write.
    pub password: &'a str,
    /// This device's Ed25519 public key registered as pending.
    pub device_signing_public_key_base64_url: &'a str,
    /// This device's X25519 agreement public key registered as pending.
    pub device_agreement_public_key_base64_url: &'a str,
    /// Proof token; `None` takes the approval token the source relayed with the envelope.
    pub proof: Option<FscpUnlockProof<'a>>,
}

impl fmt::Debug for FscpUnlockRecoveryOptions<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FscpUnlockRecoveryOptions")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("target_device_uuid", &self.target_device_uuid)
            .field("target_agreement_private_key", &&"<redacted>")
            .field("primary_key_epoch_id", &self.primary_key_epoch_id)
            .field("password", &&"<redacted>")
            .field(
                "device_signing_public_key_base64_url",
                &self.device_signing_public_key_base64_url,
            )
            .field(
                "device_agreement_public_key_base64_url",
                &self.device_agreement_public_key_base64_url,
            )
            .field("proof", &self.proof)
            .finish()
    }
}

/// Strict parse of the `GET .../recover-key` body.
///
/// # Errors
///
/// [`FscpRecoveryError::Protocol`] when the body is not the generated response shape or the
/// envelope contradicts the server-attested ids.
pub fn parse_recovery_envelope_response(
    value: &Value,
) -> Result<FscpRecoveryEnvelopeResponse, FscpRecoveryError> {
    let object = value.as_object().ok_or(FscpRecoveryError::Protocol)?;
    let envelope_value = object.get("envelope").ok_or(FscpRecoveryError::Protocol)?;
    let envelope: FscpDeviceRecoveryEnvelope =
        serde_json::from_value(envelope_value.clone()).map_err(|_| FscpRecoveryError::Protocol)?;
    if envelope.transferred_key_epoch_ids.is_empty() {
        return Err(FscpRecoveryError::Protocol);
    }
    let source_device_uuid = required_string(object, "sourceDeviceUuid")?;
    let recovery_request_id = required_string(object, "recoveryRequestId")?;
    let created_at = required_string(object, "createdAt")?;
    let expires_at = required_string(object, "expiresAt")?;
    let trusted_device_approval_token = object
        .get("trustedDeviceApprovalToken")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_owned);
    // The server reports the envelope's own binding; a disagreement means one of the two was
    // substituted, so neither can be trusted.
    if !envelope
        .source_device_uuid
        .eq_ignore_ascii_case(&source_device_uuid)
        || !envelope
            .recovery_request_id
            .eq_ignore_ascii_case(&recovery_request_id)
    {
        return Err(FscpRecoveryError::Protocol);
    }
    Ok(FscpRecoveryEnvelopeResponse {
        envelope,
        source_device_uuid: source_device_uuid.to_ascii_lowercase(),
        recovery_request_id: recovery_request_id.to_ascii_lowercase(),
        created_at,
        expires_at,
        trusted_device_approval_token,
    })
}

/// Strict parse of the `POST .../unlock-complete/challenge` body.
///
/// # Errors
///
/// [`FscpRecoveryError::Protocol`] when a consumed field is missing.
pub fn parse_unlock_challenge(value: &Value) -> Result<FscpUnlockChallenge, FscpRecoveryError> {
    let object = value.as_object().ok_or(FscpRecoveryError::Protocol)?;
    Ok(FscpUnlockChallenge {
        challenge_id: required_string(object, "challengeId")?.to_ascii_lowercase(),
        reset_request_id: required_string(object, "resetRequestId")?.to_ascii_lowercase(),
        expires_at: required_string(object, "expiresAt")?,
        canonical_payload_preview: required_string(object, "canonicalPayloadPreview")?,
    })
}

/// Bind, verify and open the stored envelope into typed epoch material.
///
/// The source signing key and both device statuses come from the epoch registry; the envelope's
/// own claims are checked against the server-attested ids in [`Self`]-adjacent
/// [`DeviceRecoveryExpectations`] and never trusted on their own.
///
/// # Errors
///
/// [`FscpRecoveryError::NotRegistered`] when the target row is missing or not pending/active,
/// [`FscpRecoveryError::SourceNotActive`] when the source has no active row,
/// [`FscpRecoveryError::Envelope`] with the kernel open category for a binding/signature/AEAD/
/// payload failure, [`FscpRecoveryError::Signing`] for an undecodable epoch identity key,
/// [`FscpRecoveryError::Material`] for undecodable key material, and
/// [`FscpRecoveryError::MissingPrimaryEpoch`] when the payload has no requested epoch.
pub fn open_recovered_material(
    params: &OpenRecoveredMaterialParams<'_>,
) -> Result<FscpRecoveredMaterial, FscpRecoveryError> {
    let owner = normalize_owner(params.owner_user_uuid);
    let target = params.target_device_uuid.trim().to_ascii_lowercase();
    if owner.is_empty() || target.is_empty() {
        return Err(FscpRecoveryError::Protocol);
    }

    let target_row = device_by_uuid(params.devices, &target)
        .filter(|entry| is_recovery_target(&entry.status))
        .ok_or(FscpRecoveryError::NotRegistered)?;
    let source_uuid = params.response.envelope.source_device_uuid.trim();
    let source_row = device_by_uuid(params.devices, source_uuid)
        .filter(|entry| entry.status == FscpDeviceStatus::Active)
        .ok_or(FscpRecoveryError::SourceNotActive)?;
    let source_signing_key =
        base64url::decode(&source_row.signing_public_key_base64_url).map_err(|_| {
            FscpRecoveryError::Envelope {
                category: FscpDeviceRecoveryOpenErrorCategory::SignatureInvalid,
                message: "source device signing key is not base64url".to_owned(),
            }
        })?;
    if source_signing_key.len() != ED25519_PUBLIC_KEY_BYTES {
        return Err(FscpRecoveryError::Envelope {
            category: FscpDeviceRecoveryOpenErrorCategory::SignatureInvalid,
            message: "source device signing key has the wrong width".to_owned(),
        });
    }

    let expectations = DeviceRecoveryExpectations {
        recovery_request_id: &params.response.recovery_request_id,
        user_uuid: &owner,
        target_device_uuid: &target,
        source_device_uuid: Some(&params.response.source_device_uuid),
    };
    let payload = open_device_recovery_envelope(&OpenDeviceRecoveryEnvelopeParams {
        envelope: &params.response.envelope,
        expected: &expectations,
        source_device_signing_public_key: &source_signing_key,
        target_device_agreement_private_key: params.target_agreement_private_key,
    })
    .map_err(|error| FscpRecoveryError::Envelope {
        category: error.category(),
        message: error.message().to_owned(),
    })?;

    let mut epochs = payload
        .key_epochs
        .iter()
        .map(decode_epoch)
        .collect::<Result<Vec<_>, _>>()?;
    epochs.sort_by(|left, right| left.key_epoch_id.cmp(&right.key_epoch_id));

    let primary_id = params.primary_key_epoch_id.trim().to_ascii_lowercase();
    let primary = epochs
        .iter()
        .find(|epoch| epoch.key_epoch_id == primary_id)
        .ok_or(FscpRecoveryError::MissingPrimaryEpoch)?;
    let material = local_material_from_profile_record(&FscpProfileRecord {
        agreement_private_b64: primary.root_key_base64_url.clone(),
        signing_private_b64: primary.signing_private_key_base64_url.clone(),
        device_uuid_from_server: Some(target_row.device_uuid.clone()),
        device_agreement_private_b64: None,
        device_signing_private_b64: None,
        pending_device_epoch: None,
    })?;

    Ok(FscpRecoveredMaterial {
        primary_key_epoch_id: primary.key_epoch_id.clone(),
        epochs,
        material,
    })
}

/// The frozen `unlock-complete` canonical line.
///
/// `flora.messaging.unlock-complete.v1 | userUuid | resetRequestId | challengeId | backupKeyId |
/// backupRevision | epochSetHashBase64Url | recoveredKeyEpochIds_sorted`, epoch ids lowercased and
/// sorted as strings (canonical UUID strings sort like the server's `Uuid` order).
#[must_use]
pub fn build_unlock_complete_canonical(fields: &UnlockCompleteCanonical<'_>) -> String {
    let mut sorted: Vec<String> = fields
        .recovered_key_epoch_ids
        .iter()
        .map(|id| id.trim().to_ascii_lowercase())
        .collect();
    sorted.sort();
    format!(
        "{UNLOCK_COMPLETE_CANONICAL_DOMAIN} | {} | {} | {} | {} | {} | {} | {}",
        normalize_owner(fields.owner_user_uuid),
        fields.reset_request_id.trim().to_ascii_lowercase(),
        fields.challenge_id.trim().to_ascii_lowercase(),
        fields.backup_key_id.trim(),
        fields.backup_revision,
        fields.epoch_set_hash_base64_url,
        sorted.join(","),
    )
}

/// One epoch of the source device's local material as a D2D payload.
///
/// The source sends its own halves: the agreement scalar as the epoch root key and the libsodium
/// signing secret as the epoch identity. Conversation key backups stay empty — v1 keeps them
/// reserved for later slices.
///
/// # Errors
///
/// [`FscpRecoveryError::Signing`] when the stored signing key is malformed, and
/// [`FscpRecoveryError::Protocol`] for an empty epoch id.
pub fn recovery_payload_from_local_material(
    material: &FscpLocalMaterial,
    key_epoch_id: &str,
) -> Result<FscpDeviceRecoveryPayload, FscpRecoveryError> {
    let epoch = key_epoch_id.trim().to_ascii_lowercase();
    if epoch.is_empty() {
        return Err(FscpRecoveryError::Protocol);
    }
    let signing = Ed25519Keypair::from_secret_key_bytes(material.signing_private_key())
        .map_err(|_| FscpRecoveryError::Signing)?;
    Ok(FscpDeviceRecoveryPayload {
        key_epochs: vec![FscpDeviceRecoveryEpoch {
            key_epoch_id: epoch,
            root_key_base64_url: base64url::encode(material.agreement_private_key()),
            epoch_account_identity_private_key_base64_url: base64url::encode(
                signing.secret_key_bytes().as_slice(),
            ),
            epoch_account_identity_public_key_base64_url: base64url::encode(
                signing.public_key().as_bytes(),
            ),
            conversation_key_backups: Vec::new(),
        }],
    })
}

/// Build the `POST .../unlock-complete` body from the recovered material.
///
/// The new password backup is built here: every recovered epoch is wrapped with
/// [`KeyEpochStatus::Recovered`] (which also changes the epoch-set commitment), the backup and
/// epoch-set revisions move one past the server copy, and each epoch identity signs the canonical
/// line. The request carries this device's public halves, not the recovered epoch keys.
///
/// # Errors
///
/// [`FscpRecoveryError::NoPassword`] for a blank password, [`FscpRecoveryError::Protocol`] for an
/// empty owner or a malformed device key, [`FscpRecoveryError::Signing`] for an undecodable epoch
/// identity, and [`FscpRecoveryError::Build`] when the backup cannot be built.
pub fn build_unlock_complete_payload<R: Rng>(
    rng: &mut R,
    params: &BuildUnlockCompleteParams<'_>,
) -> Result<Value, FscpRecoveryError> {
    let owner = normalize_owner(params.owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpRecoveryError::Protocol);
    }
    if params.password.trim().is_empty() {
        return Err(FscpRecoveryError::NoPassword);
    }
    let device_signing = check_public_key(
        params.device_signing_public_key_base64_url,
        ED25519_PUBLIC_KEY_BYTES,
    )?;
    let device_agreement = check_public_key(
        params.device_agreement_public_key_base64_url,
        X25519_PUBLIC_KEY_BYTES,
    )?;

    let plaintext = plaintext_from_recovered(params.recovered)?;
    let backup_key_id = uuid_v4_from_rng(rng);
    let payload = {
        let mut fill = |dst: &mut [u8]| {
            fill_from_rng(rng, dst);
            Ok(())
        };
        create_key_backup(
            &mut fill,
            &CreateKeyBackupParams {
                user_uuid: &owner,
                password: params.password,
                plaintext: &plaintext,
                backup_revision: params.existing_backup_revision.saturating_add(1),
                epoch_set_revision: params.existing_epoch_set_revision.saturating_add(1),
                backup_key_id: &backup_key_id,
                kdf: None,
            },
        )?
    };

    let recovered_key_epoch_ids: Vec<String> = params
        .recovered
        .epochs
        .iter()
        .map(|epoch| epoch.key_epoch_id.clone())
        .collect();
    let canonical = build_unlock_complete_canonical(&UnlockCompleteCanonical {
        owner_user_uuid: &owner,
        reset_request_id: &params.challenge.reset_request_id,
        challenge_id: &params.challenge.challenge_id,
        backup_key_id: &payload.backup_key_id,
        backup_revision: payload.backup_revision,
        epoch_set_hash_base64_url: &payload.epoch_set_hash_base64_url,
        recovered_key_epoch_ids: &recovered_key_epoch_ids,
    });

    let mut public_keys = Vec::with_capacity(params.recovered.epochs.len());
    let mut signatures = Vec::with_capacity(params.recovered.epochs.len());
    for epoch in &params.recovered.epochs {
        let private = decode_base64(&epoch.signing_private_key_base64_url)?;
        let signing = signing_keypair(&private)?;
        let signature = signing.sign_detached(canonical.as_bytes());
        public_keys.push(unlock_entry(
            &epoch.key_epoch_id,
            &epoch.signing_public_key_base64_url,
        ));
        signatures.push(unlock_entry(
            &epoch.key_epoch_id,
            &base64url::encode(signature.as_bytes()),
        ));
    }

    let mut body = serde_json::Map::new();
    body.insert(
        "resetRequestId".to_owned(),
        Value::String(params.challenge.reset_request_id.clone()),
    );
    body.insert(
        "idempotencyKey".to_owned(),
        Value::String(uuid_v4_from_rng(rng)),
    );
    body.insert(
        "challengeId".to_owned(),
        Value::String(params.challenge.challenge_id.clone()),
    );
    body.insert(
        "recoveredKeyEpochIds".to_owned(),
        serde_json::to_value(&recovered_key_epoch_ids).map_err(|_| FscpRecoveryError::Protocol)?,
    );
    body.insert(
        "epochIdentityPublicKeys".to_owned(),
        Value::Array(public_keys),
    );
    body.insert("epochUnlockSignatures".to_owned(), Value::Array(signatures));
    body.insert(
        "keyBackup".to_owned(),
        serde_json::to_value(&payload).map_err(|_| FscpRecoveryError::Protocol)?,
    );
    body.insert(
        "newDeviceSigningPublicKeyBase64Url".to_owned(),
        Value::String(device_signing),
    );
    body.insert(
        "newDeviceAgreementPublicKeyBase64Url".to_owned(),
        Value::String(device_agreement),
    );
    match params.proof {
        FscpUnlockProof::RecoveryUnlock(token) => {
            body.insert(
                "recoveryUnlockToken".to_owned(),
                Value::String(token.trim().to_owned()),
            );
        }
        FscpUnlockProof::TrustedDeviceApproval(token) => {
            body.insert(
                "trustedDeviceApprovalToken".to_owned(),
                Value::String(token.trim().to_owned()),
            );
        }
    }
    Ok(Value::Object(body))
}

/// Source side: build the signed envelope and post it to the target's `recover-key` route.
///
/// The target agreement key comes from the registry row, so the envelope can only be encrypted to
/// a server-attested key.
///
/// # Errors
///
/// [`FscpRecoveryError::NotRegistered`] when the target has no pending/active row,
/// [`FscpRecoveryError::Protocol`] for a malformed registry key or a response that does not echo
/// the request id, and the port/transport errors of [`FscpRecoveryApi`].
pub async fn deliver_recovery_envelope<A, R>(
    api: &A,
    params: &DeliverRecoveryParams<'_>,
    rng: &mut R,
) -> Result<FscpRecoveryDelivery, FscpRecoveryError>
where
    A: FscpRecoveryApi + FscpDeviceApi,
    R: Rng,
{
    let epoch = params.key_epoch_id.trim().to_ascii_lowercase();
    let target_uuid = params.target_device_uuid.trim().to_ascii_lowercase();
    let devices = list_devices(api, &epoch).await?;
    let target = device_by_uuid(&devices, &target_uuid)
        .filter(|entry| is_recovery_target(&entry.status))
        .ok_or(FscpRecoveryError::NotRegistered)?;
    let source_uuid = params.source_device_uuid.trim().to_ascii_lowercase();
    device_by_uuid(&devices, &source_uuid)
        .filter(|entry| entry.status == FscpDeviceStatus::Active)
        .ok_or(FscpRecoveryError::SourceNotActive)?;
    let target_agreement_key = decode_public_key(
        &target.agreement_public_key_base64_url,
        X25519_PUBLIC_KEY_BYTES,
    )?;

    let recovery_request_id = uuid_v4_from_rng(rng);
    let envelope = {
        let mut fill = |dst: &mut [u8]| {
            fill_from_rng(rng, dst);
            Ok(())
        };
        build_device_recovery_envelope(
            &mut fill,
            &BuildDeviceRecoveryEnvelopeParams {
                recovery_request_id: &recovery_request_id,
                user_uuid: params.owner_user_uuid.trim(),
                source_device_uuid: params.source_device_uuid.trim(),
                target_device_uuid: &target_uuid,
                target_device_agreement_public_key: &target_agreement_key,
                source_device_signing_private_key: params.source_device_signing_private_key,
                payload: params.payload,
            },
        )?
    };

    let body = match params
        .trusted_device_approval_token
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        Some(token) => serde_json::json!({
            "envelope": envelope,
            "trustedDeviceApprovalToken": token,
        }),
        None => serde_json::json!({ "envelope": envelope }),
    };
    let raw = api
        .post_recovery_envelope(&epoch, &target_uuid, &body)
        .await?;
    let object = raw.as_object().ok_or(FscpRecoveryError::Protocol)?;
    let returned_id = required_string(object, "recoveryRequestId")?;
    let expires_at = required_string(object, "expiresAt")?;
    if !returned_id.eq_ignore_ascii_case(&recovery_request_id) {
        return Err(FscpRecoveryError::Protocol);
    }
    Ok(FscpRecoveryDelivery {
        recovery_request_id,
        expires_at,
    })
}

/// Target side: fetch, open, rewrap and complete the recovery.
///
/// Order of the side effects: read devices and the envelope, open it locally, request the
/// challenge, read the current backup revision, post `unlock-complete`, then re-read the registry
/// to learn the device id of the now-active row. Nothing is written while the password is blank.
///
/// # Errors
///
/// [`FscpRecoveryError::NoPassword`] before any call, the target-side open errors of
/// [`open_recovered_material`], and [`FscpRecoveryError::Protocol`] when the registry does not
/// show an active row with this device's keys after the server accepted the request.
pub async fn complete_unlock_recovery<A, R>(
    api: &A,
    options: &FscpUnlockRecoveryOptions<'_>,
    rng: &mut R,
) -> Result<FscpRecoveryCompleted, FscpRecoveryError>
where
    A: FscpRecoveryApi + FscpDeviceApi + E2eApi,
    R: Rng,
{
    if options.password.trim().is_empty() {
        return Err(FscpRecoveryError::NoPassword);
    }
    let epoch = options.key_epoch_id.trim().to_ascii_lowercase();
    let target_uuid = options.target_device_uuid.trim().to_ascii_lowercase();

    let response =
        parse_recovery_envelope_response(&api.get_recovery_envelope(&epoch, &target_uuid).await?)?;
    let proof = options.proof.or_else(|| {
        response
            .trusted_device_approval_token
            .as_deref()
            .map(FscpUnlockProof::TrustedDeviceApproval)
    });
    let Some(proof) = proof else {
        return Err(FscpRecoveryError::MissingProof);
    };
    let devices = list_devices(api, &epoch).await?;
    let recovered = open_recovered_material(&OpenRecoveredMaterialParams {
        response: &response,
        devices: &devices,
        owner_user_uuid: options.owner_user_uuid,
        target_device_uuid: &target_uuid,
        target_agreement_private_key: options.target_agreement_private_key,
        primary_key_epoch_id: options.primary_key_epoch_id,
    })?;

    let challenge = parse_unlock_challenge(&api.request_unlock_challenge().await?)?;
    // No backup yet is the documented `404` answer, not a transport failure: the request then
    // creates the first revision. Any other failure is real and stops before the write.
    let (backup_revision, epoch_set_revision) = match api.get_key_backup().await {
        Ok(raw) => (read_backup_revision(&raw), read_epoch_set_revision(&raw)),
        Err(TransportError::Status { status: 404 }) => (0, 0),
        Err(error) => return Err(FscpRecoveryError::Transport(error)),
    };

    let body = build_unlock_complete_payload(
        rng,
        &BuildUnlockCompleteParams {
            owner_user_uuid: options.owner_user_uuid,
            challenge: &challenge,
            recovered: &recovered,
            password: options.password,
            existing_backup_revision: backup_revision,
            existing_epoch_set_revision: epoch_set_revision,
            device_signing_public_key_base64_url: options.device_signing_public_key_base64_url,
            device_agreement_public_key_base64_url: options.device_agreement_public_key_base64_url,
            proof,
        },
    )?;
    api.unlock_complete(&body).await?;

    // `unlock-complete` mints a new active row and does not return its id; the row carries this
    // device's keys, so the registry is the source of the id.
    let signing = options.device_signing_public_key_base64_url.trim();
    let agreement = options.device_agreement_public_key_base64_url.trim();
    let devices = list_devices(api, &epoch).await?;
    let row = devices
        .iter()
        .find(|entry| {
            entry.status == FscpDeviceStatus::Active
                && entry.signing_public_key_base64_url.trim() == signing
                && entry.agreement_public_key_base64_url.trim() == agreement
        })
        .ok_or(FscpRecoveryError::Protocol)?;

    let FscpRecoveredMaterial {
        primary_key_epoch_id,
        epochs,
        mut material,
    } = recovered;
    material.set_device_uuid_from_server(Some(row.device_uuid.clone()));
    Ok(FscpRecoveryCompleted {
        device_uuid: row.device_uuid.clone(),
        primary_key_epoch_id,
        epochs,
        material,
    })
}

/// A browser `Pending` device identity prepared for trusted-device recovery.
#[derive(Debug)]
pub struct FscpPendingEnrollment {
    /// Epoch the identity is enrolled in (the backup's `primaryKeyEpochId`).
    pub key_epoch_id: String,
    /// Server id of the pending registry row.
    pub device_uuid: String,
    /// Identity material marked pending; the epoch slots hold the device halves until the
    /// recovery replaces them.
    pub material: FscpLocalMaterial,
}

/// Reads `primaryKeyEpochId` from the `GET key-backup` metadata.
///
/// The metadata is readable without the password, which is exactly what a material-less browser
/// needs: the epoch id it must enroll its pending device identity in. A missing or malformed value
/// is `None`; the caller treats that as "no backup to recover from".
#[must_use]
pub fn primary_key_epoch_id_from_backup(raw: &Value) -> Option<String> {
    ["primaryKeyEpochId", "PrimaryKeyEpochId"]
        .iter()
        .find_map(|key| raw.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| uuid::Uuid::parse_str(value).ok())
        .map(|parsed| parsed.to_string())
}

/// Creates a fresh device identity marked pending for `key_epoch_id`.
///
/// No server call: the caller registers it with [`begin_pending_enrollment`] or posts the pending
/// row itself. An invalid epoch id is refused before any entropy is spent.
///
/// # Errors
///
/// [`FscpRecoveryError::Protocol`] for an empty or non-UUID epoch and
/// [`FscpRecoveryError::RandomSource`] for a refused entropy source.
pub fn create_pending_device_material<R: Rng>(
    rng: &mut R,
    key_epoch_id: &str,
) -> Result<FscpLocalMaterial, FscpRecoveryError> {
    let epoch = uuid::Uuid::parse_str(key_epoch_id.trim())
        .map(|parsed| parsed.to_string())
        .map_err(|_| FscpRecoveryError::Protocol)?;
    let mut fill = |dst: &mut [u8]| {
        fill_from_rng(rng, dst);
        Ok(())
    };
    let mut material =
        create_initial_fscp_identity(&mut fill).map_err(|_| FscpRecoveryError::RandomSource)?;
    material.set_pending_device_epoch(Some(epoch));
    Ok(material)
}

/// Registers a pending device identity in the epoch named by the backup metadata.
///
/// The whole target-side start in one call: read the epoch from the metadata, create the identity,
/// post it as pending and return the material marked pending with the server row id. A backup
/// without `primaryKeyEpochId` fails with [`FscpRecoveryError::MissingPrimaryEpoch`] before any
/// server write.
///
/// # Errors
///
/// [`FscpRecoveryError::MissingPrimaryEpoch`] when the metadata names no epoch, the identity
/// errors of [`create_pending_device_material`], and the transport/protocol errors of
/// [`register_pending_device`].
pub async fn begin_pending_enrollment<A, R>(
    api: &A,
    backup_metadata: &Value,
    display_name: &str,
    rng: &mut R,
) -> Result<FscpPendingEnrollment, FscpRecoveryError>
where
    A: FscpDeviceApi,
    R: Rng,
{
    let key_epoch_id = primary_key_epoch_id_from_backup(backup_metadata)
        .ok_or(FscpRecoveryError::MissingPrimaryEpoch)?;
    let material = create_pending_device_material(rng, &key_epoch_id)?;
    let pending = register_pending_device(api, &material, &key_epoch_id, display_name).await?;
    let device_uuid = pending.device_uuid.trim().to_ascii_lowercase();
    if uuid::Uuid::parse_str(&device_uuid).is_err() {
        return Err(FscpRecoveryError::Protocol);
    }
    let material = material.with_device_uuid_from_server(Some(device_uuid.clone()));
    Ok(FscpPendingEnrollment {
        key_epoch_id,
        device_uuid,
        material,
    })
}

/// Re-reads the registry and reports the state of the pending identity's row.
///
/// `Foreign` means the row disappeared (revoked or replaced by another device); the caller should
/// stop waiting and offer a fresh enrollment.
///
/// # Errors
///
/// [`FscpRecoveryError::Protocol`] when `material` is not a pending identity and the
/// transport/protocol errors of [`list_devices`].
pub async fn pending_enrollment_state<A: FscpDeviceApi>(
    api: &A,
    material: &FscpLocalMaterial,
) -> Result<FscpEnrollmentState, FscpRecoveryError> {
    let epoch = material
        .pending_device_epoch()
        .ok_or(FscpRecoveryError::Protocol)?;
    let devices = list_devices(api, epoch).await?;
    let signing = device_signing_public_key_base64_url(material)?;
    let agreement = crate::keys::device_agreement_public_key_base64_url(material);
    let row = devices.iter().find(|entry| {
        entry.signing_public_key_base64_url == signing
            && entry.agreement_public_key_base64_url == agreement
    });
    Ok(row.map_or(FscpEnrollmentState::Foreign, |entry| {
        crate::devices::enrollment_state(&entry.status)
    }))
}

/// Finishes the recovery of a pending identity with the given password.
///
/// The proof token is taken from the stored envelope (the source relays the approval token with
/// `POST recover-key`); the device keys are the pending identity's own halves.
///
/// # Errors
///
/// [`FscpRecoveryError::Protocol`] when `pending.material` is not a pending identity, the target
/// errors of [`complete_unlock_recovery`] and [`FscpRecoveryError::MissingProof`] when the stored
/// envelope carries no approval token.
pub async fn complete_pending_recovery<A, R>(
    api: &A,
    owner_user_uuid: &str,
    pending: &FscpPendingEnrollment,
    password: &str,
    rng: &mut R,
) -> Result<FscpRecoveryCompleted, FscpRecoveryError>
where
    A: FscpRecoveryApi + FscpDeviceApi + E2eApi,
    R: Rng,
{
    if pending.material.pending_device_epoch().is_none() {
        return Err(FscpRecoveryError::Protocol);
    }
    let signing =
        Ed25519Keypair::from_secret_key_bytes(pending.material.device_signing_private_key())
            .map_err(|_| FscpRecoveryError::Signing)?;
    let signing_public = base64url::encode(signing.public_key().as_bytes());
    let agreement_public = crate::keys::device_agreement_public_key_base64_url(&pending.material);
    complete_unlock_recovery(
        api,
        &FscpUnlockRecoveryOptions {
            owner_user_uuid,
            key_epoch_id: &pending.key_epoch_id,
            target_device_uuid: &pending.device_uuid,
            target_agreement_private_key: pending.material.device_agreement_private_key(),
            primary_key_epoch_id: &pending.key_epoch_id,
            password,
            device_signing_public_key_base64_url: &signing_public,
            device_agreement_public_key_base64_url: &agreement_public,
            proof: None,
        },
        rng,
    )
    .await
}

/// Composes the usable profile after a completed recovery.
///
/// The recovered epoch halves become the epoch material and the pending identity halves become the
/// device keypair, so the registry row and the D2D envelope keep using the keys the server approved.
/// The pending marker is cleared; the host persists the result as the profile.
///
/// # Errors
///
/// [`FscpRecoveryError::Protocol`] when `pending` carries no pending marker (it is not the identity
/// that started the recovery).
pub fn adopt_recovered_material(
    completed: FscpRecoveryCompleted,
    pending: &FscpLocalMaterial,
) -> Result<FscpLocalMaterial, FscpRecoveryError> {
    if pending.pending_device_epoch().is_none() {
        return Err(FscpRecoveryError::Protocol);
    }
    let device_keys = FscpDeviceKeys::from_epoch_material(pending);
    let mut material = completed.material.with_device_keys(device_keys);
    material.set_pending_device_epoch(None);
    material.set_device_uuid_from_server(Some(completed.device_uuid));
    Ok(material)
}

fn decode_epoch(epoch: &FscpDeviceRecoveryEpoch) -> Result<FscpRecoveredEpoch, FscpRecoveryError> {
    let key_epoch_id = epoch.key_epoch_id.trim().to_ascii_lowercase();
    if key_epoch_id.is_empty() {
        return Err(FscpRecoveryError::Protocol);
    }
    let signing = signing_keypair(&decode_base64(
        &epoch.epoch_account_identity_private_key_base64_url,
    )?)?;
    let public = decode_base64(&epoch.epoch_account_identity_public_key_base64_url)?;
    if public.as_slice() != signing.public_key().as_bytes() {
        return Err(FscpRecoveryError::Signing);
    }
    Ok(FscpRecoveredEpoch {
        key_epoch_id,
        root_key_base64_url: epoch.root_key_base64_url.clone(),
        // Always store the 64-byte libsodium layout: the backup plaintext and
        // `restore_local_material_from_backup_plaintext` require it.
        signing_private_key_base64_url: base64url::encode(signing.secret_key_bytes().as_slice()),
        signing_public_key_base64_url: epoch.epoch_account_identity_public_key_base64_url.clone(),
        conversation_key_backups: epoch.conversation_key_backups.clone(),
    })
}

fn signing_keypair(bytes: &[u8]) -> Result<Ed25519Keypair, FscpRecoveryError> {
    match bytes.len() {
        ED25519_SECRET_KEY_BYTES => {
            Ed25519Keypair::from_secret_key_slice(bytes).map_err(|_| FscpRecoveryError::Signing)
        }
        ED25519_SEED_BYTES => {
            Ed25519Keypair::from_seed_slice(bytes).map_err(|_| FscpRecoveryError::Signing)
        }
        _ => Err(FscpRecoveryError::Signing),
    }
}

fn plaintext_from_recovered(
    recovered: &FscpRecoveredMaterial,
) -> Result<KeyBackupPlaintext, FscpRecoveryError> {
    let key_epochs = recovered
        .epochs
        .iter()
        .map(|epoch| {
            let conversation_key_backups = epoch
                .conversation_key_backups
                .iter()
                .map(|value| {
                    serde_json::from_value::<ConversationKeyBackup>(value.clone())
                        .map_err(|_| FscpRecoveryError::Protocol)
                })
                .collect::<Result<Vec<_>, FscpRecoveryError>>()?;
            Ok(KeyEpochBackupEntry {
                key_epoch_id: epoch.key_epoch_id.clone(),
                status: KeyEpochStatus::Recovered,
                root_key_base64_url: epoch.root_key_base64_url.clone(),
                epoch_account_identity_private_key_base64_url: epoch
                    .signing_private_key_base64_url
                    .clone(),
                epoch_account_identity_public_key_base64_url: epoch
                    .signing_public_key_base64_url
                    .clone(),
                conversation_key_backups,
            })
        })
        .collect::<Result<Vec<_>, FscpRecoveryError>>()?;
    Ok(KeyBackupPlaintext {
        primary_key_epoch_id: recovered.primary_key_epoch_id.clone(),
        key_epochs,
    })
}

fn unlock_entry(key_epoch_id: &str, value_base64_url: &str) -> Value {
    serde_json::json!({
        "keyEpochId": key_epoch_id,
        "valueBase64Url": value_base64_url,
    })
}

fn device_by_uuid<'a>(devices: &'a [FscpDeviceEntry], uuid: &str) -> Option<&'a FscpDeviceEntry> {
    devices
        .iter()
        .find(|entry| entry.device_uuid.trim().eq_ignore_ascii_case(uuid.trim()))
}

fn is_recovery_target(status: &FscpDeviceStatus) -> bool {
    matches!(status, FscpDeviceStatus::Pending | FscpDeviceStatus::Active)
}

/// Decode a public key and require its exact width, returning its canonical base64url form.
fn check_public_key(value: &str, width: usize) -> Result<String, FscpRecoveryError> {
    decode_public_key(value, width)?;
    Ok(value.trim().to_owned())
}

/// Decode a public key and require its exact width.
fn decode_public_key(value: &str, width: usize) -> Result<Vec<u8>, FscpRecoveryError> {
    let bytes = decode_base64(value)?;
    if bytes.len() != width {
        return Err(FscpRecoveryError::Protocol);
    }
    Ok(bytes)
}

/// Canonical base64url decode; a non-canonical value is undecodable key material.
fn decode_base64(value: &str) -> Result<Vec<u8>, FscpRecoveryError> {
    base64url::decode(value).map_err(|error| FscpRecoveryError::Material(error.into()))
}

fn required_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<String, FscpRecoveryError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or(FscpRecoveryError::Protocol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canonical_line_sorts_and_lowercases_epoch_ids() {
        let ids = [
            "dddddddd-dddd-4ddd-8ddd-dddddddddddd".to_string(),
            "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA".to_string(),
        ];
        let line = build_unlock_complete_canonical(&UnlockCompleteCanonical {
            owner_user_uuid: " 55555555-5555-4555-8555-555555555555 ",
            reset_request_id: "88888888-8888-4888-8888-888888888888",
            challenge_id: "99999999-9999-4999-8999-999999999999",
            backup_key_id: "backup-key",
            backup_revision: 4,
            epoch_set_hash_base64_url: "hash",
            recovered_key_epoch_ids: &ids,
        });
        assert_eq!(
            line,
            "flora.messaging.unlock-complete.v1 | 55555555-5555-4555-8555-555555555555 | \
             88888888-8888-4888-8888-888888888888 | 99999999-9999-4999-8999-999999999999 | \
             backup-key | 4 | hash | \
             aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa,dddddddd-dddd-4ddd-8ddd-dddddddddddd"
        );
    }

    #[test]
    fn a_target_that_is_neither_pending_nor_active_is_not_registered() {
        assert!(is_recovery_target(&FscpDeviceStatus::Pending));
        assert!(is_recovery_target(&FscpDeviceStatus::Active));
        assert!(!is_recovery_target(&FscpDeviceStatus::Revoked));
        assert!(!is_recovery_target(&FscpDeviceStatus::Unknown(
            "migrating".to_owned()
        )));
    }

    #[test]
    fn recovery_debug_output_redacts_secret_keys_passwords_and_proof_tokens() {
        let options = FscpUnlockRecoveryOptions {
            owner_user_uuid: "owner",
            key_epoch_id: "epoch",
            target_device_uuid: "device",
            target_agreement_private_key: b"secret-target-key",
            primary_key_epoch_id: "primary",
            password: "secret-password",
            device_signing_public_key_base64_url: "pub-sign",
            device_agreement_public_key_base64_url: "pub-agree",
            proof: Some(FscpUnlockProof::TrustedDeviceApproval("secret-proof")),
        };
        let rendered = format!("{options:?}");
        for secret in ["secret-target-key", "secret-password", "secret-proof"] {
            assert!(!rendered.contains(secret), "{secret} leaked into Debug");
        }
        assert!(rendered.contains("<redacted>"));
        assert!(
            !format!("{:?}", FscpUnlockProof::RecoveryUnlock("another-secret"))
                .contains("another-secret")
        );

        let payload = FscpDeviceRecoveryPayload {
            key_epochs: vec![FscpDeviceRecoveryEpoch {
                key_epoch_id: "epoch".to_owned(),
                root_key_base64_url: "secret-root-key".to_owned(),
                epoch_account_identity_private_key_base64_url: "secret-identity-key".to_owned(),
                epoch_account_identity_public_key_base64_url: "pub-identity".to_owned(),
                conversation_key_backups: Vec::new(),
            }],
        };
        let deliver = DeliverRecoveryParams {
            owner_user_uuid: "owner",
            key_epoch_id: "epoch",
            source_device_uuid: "source-device",
            source_device_signing_private_key: b"secret-source-key",
            target_device_uuid: "target-device",
            payload: &payload,
            trusted_device_approval_token: Some("secret-delivery-proof"),
        };
        let rendered_deliver = format!("{deliver:?}");
        for secret in [
            "secret-source-key",
            "secret-root-key",
            "secret-identity-key",
            "secret-delivery-proof",
        ] {
            assert!(
                !rendered_deliver.contains(secret),
                "{secret} leaked into DeliverRecoveryParams Debug"
            );
        }
        assert!(rendered_deliver.contains("<redacted>"));
    }
}
