//! Trusted-device recovery envelope v2 (`fscp_v2.md` §10.4; D14/D30/D61/D64/
//! D65/D67).
//!
//! Build and open of `DeviceToDeviceRecoveryEnvelopeV2`: root keys, account
//! identity (both halves) and 1:1 `conversationSessions` of the transferred
//! epochs (D14). Group sender keys and organizer state are not part of the
//! envelope (§10.4; D11/D13).
//!
//! # G1/G2 shape: one envelope, whole epochs (D67)
//!
//! Only `subsetCount = 1`, `subsetIndex = 0`, `subsetKeyEpochIds ==
//! transferredKeyEpochIds` is produced or accepted, and the plaintext
//! `keyEpochs[].keyEpochId` set must be exactly that list. An epoch is never
//! split, so a set that does not fit one envelope is a recovery-phrase case, not
//! a subset case ([`D2dRecoveryPhraseReasonV2`]). D64 subset transfer, staged
//! material and the completion protocol across subsets are post-G2; this module
//! keeps no staged state.
//!
//! # Caps
//!
//! | Limit | Value | Basis |
//! | --- | --- | --- |
//! | envelope | 4 MiB | canonical JSON of the outer object (D61) |
//! | one epoch plaintext | 2 MiB | canonical JSON of one `keyEpochs[]` element (D65) |
//! | transferred epochs | 64 | list length |
//! | total staged plaintext | 8 MiB | sum of the epoch plaintexts (§10.4) |
//!
//! # Order of work
//!
//! [`build_d2d_recovery_v2`] verifies the target *before* wrapping: the pending
//! bundle's `deviceSignature`, the active device's approve v2 over its signing
//! keys, and the target fingerprint the user confirmed. Auto-approve cannot be
//! expressed: [`D2dUserConfirmationV2`] has no default and must carry the hex
//! fingerprint of the verified target.
//!
//! [`open_d2d_recovery_v2`] first compares the caller-supplied acceptance time
//! with the server TTL of the stored envelope (at or past it the call fails
//! with [`D2dRecoveryError::Expired`]). It then verifies both source signature
//! halves against the **account-bound source bundle** (never
//! `sourceSigningPublicKey` from the envelope), then the user/target ids and the
//! epoch set, and only then unwraps. The returned [`OpenedD2dRecoveryV2`] is
//! applied atomically by the caller's vault; nothing is written here.
//!
//! # AEAD AAD
//!
//! §10.4 pins the AAD line as the HKDF `info` and names no separate AEAD AAD.
//! This module uses the same line for both, so the envelope metadata is
//! authenticated by the KDF *and* by the AEAD, and the ciphertext is covered by
//! the source signature.

use fscp_core::v2::d2d::{
    D2D_AEAD_NAME_V2, D2dAadInputV2, MAX_D2D_ENVELOPE_BYTES_V2, MAX_D2D_EPOCH_PLAINTEXT_BYTES_V2,
    MAX_D2D_STAGED_PLAINTEXT_BYTES_V2, MAX_D2D_TRANSFERRED_EPOCHS_V2, d2d_aad_v2,
    d2d_canonical_without_signature_v2, d2d_signature_preimage_v2, validate_d2d_envelope_limits_v2,
    validate_d2d_epoch_lists_v2, validate_d2d_plaintext_v2,
};
use fscp_core::v2::{
    canonical_json_v2, canonical_json_v2_bytes, decode_base64url_strict_v2, encode_base64url_v2,
};
use fscp_crypto::v2::{
    AEAD_NONCE_BYTES, ML_KEM_768_CIPHERTEXT_BYTES, MlKem768Ciphertext, MlKem768DecapsulationKey,
    MlKem768EncapsulationKey, RootKey, SecureRandom, V2CryptoError, X25519_PUBLIC_KEY_BYTES,
    X25519Keypair, X25519PublicKey, X25519SecretKey, aead_decrypt_v2, aead_encrypt_v2,
    derive_d2d_wrap_key_v2, diffie_hellman, random_bytes_v2,
};
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::v2::approve::{
    DeviceApproveApproverStatusV2, DeviceApproveRecordV2, DeviceApproveVerifierV2,
    check_approve_covers_pending_target_v2,
};
use crate::v2::backup::{BackupAccountIdentityKeysV2, parse_lower_uuid};
use crate::v2::bundle::ActiveDeviceBundleV2;
use crate::v2::device::PendingDeviceBundleV2;
use crate::v2::error::{D2dRecoveryError, DeviceApproveError};

/// `version` of a `DeviceToDeviceRecoveryEnvelopeV2` (§10.4).
pub const D2D_RECOVERY_VERSION_V2: u64 = 2;

/// Envelope cap (D61): 4 MiB of canonical JSON.
pub const FSCP_V2_MAX_D2D_ENVELOPE_BYTES: usize = MAX_D2D_ENVELOPE_BYTES_V2;
/// Per-epoch plaintext cap (D65): 2 MiB of canonical JSON.
pub const FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES: usize = MAX_D2D_EPOCH_PLAINTEXT_BYTES_V2;
/// Total staged plaintext cap (§10.4): 8 MiB.
pub const FSCP_V2_MAX_D2D_STAGED_PLAINTEXT_BYTES: usize = MAX_D2D_STAGED_PLAINTEXT_BYTES_V2;
/// Maximum `transferredKeyEpochIds` (§10.4): 64.
pub const FSCP_V2_MAX_D2D_TRANSFERRED_EPOCHS: usize = MAX_D2D_TRANSFERRED_EPOCHS_V2;

const SALT_BYTES: usize = 32;
const ED25519_PUBLIC_KEY_BYTES: usize = 32;
const ED25519_SIGNATURE_BYTES: usize = 64;
const ROOT_KEY_BYTES: usize = 32;
const ML_DSA_65_PUBLIC_KEY_BYTES: usize = 1952;
const ML_DSA_65_SIGNATURE_BYTES: usize = 3309;
const REDACTED: &str = "<redacted>";

const ENVELOPE_KEYS: &[&str] = &[
    "aead",
    "ciphertextBase64Url",
    "ephemeralPublicKeyBase64Url",
    "kemCiphertextBase64Url",
    "recoveryRequestId",
    "saltBase64Url",
    "sourceDeviceSignature",
    "sourceDeviceUuid",
    "sourceSigningPublicKey",
    "subsetCount",
    "subsetIndex",
    "subsetKeyEpochIds",
    "targetDeviceKeyId",
    "targetDeviceUuid",
    "transferredKeyEpochIds",
    "userUuid",
    "version",
];
const AEAD_KEYS: &[&str] = &["name", "nonceBase64Url"];
const HYBRID_KEYS: &[&str] = &["ed25519Base64Url", "mlDsa65Base64Url"];

/// Why device-to-device recovery cannot be used (§10.4).
///
/// Every reason means: offer the recovery phrase instead. It is not a failure of
/// the account, only of the chosen transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum D2dRecoveryPhraseReasonV2 {
    /// One epoch's plaintext exceeds 2 MiB; an epoch is indivisible (D65).
    EpochTooLarge,
    /// The epoch set exceeds the 8 MiB total staged plaintext cap.
    TotalStagedTooLarge,
    /// Every epoch fits, but the whole set does not fit one 4 MiB envelope and
    /// subsets are post-G2 (D67).
    FullSetDoesNotFit,
    /// The target is `pending` and its approve record or approver binding is
    /// absent, so the source cannot anchor its signing keys (D30).
    TargetApprovalUnavailable,
}

impl D2dRecoveryPhraseReasonV2 {
    /// Stable client-facing reason code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::EpochTooLarge => "recovery_phrase_epoch_too_large",
            Self::TotalStagedTooLarge => "recovery_phrase_total_too_large",
            Self::FullSetDoesNotFit => "recovery_phrase_full_set_too_large",
            Self::TargetApprovalUnavailable => "recovery_phrase_target_not_approved",
        }
    }
}

// ---------------------------------------------------------------------------
// Signer port and seal parameters
// ---------------------------------------------------------------------------

/// Hybrid signing halves returned by the host signer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct D2dSignatureHalvesV2 {
    /// Ed25519 half (base64url, 64 bytes for a signature, 32 for a key).
    pub ed25519_base64_url: String,
    /// ML-DSA-65 half (base64url, 3309 bytes for a signature, 1952 for a key).
    pub ml_dsa65_base64_url: String,
}

/// Signer port for the D2D envelope (§10.4 signature).
///
/// `sourceSigningPublicKey` comes from the same signer, so the source cannot
/// publish a key it does not hold. The host unseals the device signing key; the
/// kernel never sees it.
pub trait D2dRecoverySignerV2 {
    /// `sourceSigningPublicKey` of the signing device.
    fn signing_public_key(&self) -> D2dSignatureHalvesV2;

    /// Sign the exact `domain | canonical` preimage (§8).
    ///
    /// # Errors
    ///
    /// Caller-defined; surfaced as [`D2dRecoveryError::Signer`].
    fn sign_recovery_envelope(&self, preimage: &[u8]) -> Result<D2dSignatureHalvesV2, String>;
}

/// Salt and nonce of one envelope; public, unique per envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D2dSealParamsV2 {
    /// HKDF salt (32 bytes).
    pub salt: [u8; SALT_BYTES],
    /// XChaCha20-Poly1305 nonce (24 bytes).
    pub nonce: [u8; AEAD_NONCE_BYTES],
}

impl D2dSealParamsV2 {
    /// Draw a fresh salt and nonce from the host CSPRNG.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::RandomSource`] when the host source fails.
    pub fn generate<R>(random: &mut R) -> Result<Self, V2CryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        Ok(Self {
            salt: random_bytes_v2(random)?,
            nonce: random_bytes_v2(random)?,
        })
    }
}

// ---------------------------------------------------------------------------
// Target resolution (source side, before wrap)
// ---------------------------------------------------------------------------

/// How the target became trusted (§3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum D2dTargetApprovalV2 {
    /// The target published an active bundle; both bundle signatures verified.
    Active,
    /// The target is `pending`; an active device of the same epoch approved its
    /// signing keys with approve v2.
    Pending {
        /// The device whose approve signature anchors the target's keys.
        approving_device_uuid: Uuid,
    },
}

/// A target whose signing keys are anchored (§3.4/§10.4).
///
/// Construct only through [`resolve_d2d_target_v2`]: the wrap keys and the
/// approval anchor are outputs of verification, never caller input.
pub struct D2dTargetV2 {
    device_uuid: Uuid,
    device_key_id: Uuid,
    key_epoch_id: Uuid,
    identity_dh_public_key: X25519PublicKey,
    signed_pre_key_ml_kem_public_key: MlKem768EncapsulationKey,
    signing_ed25519_public_key: [u8; ED25519_PUBLIC_KEY_BYTES],
    signing_ml_dsa_65_public_key: Vec<u8>,
    approval: D2dTargetApprovalV2,
}

impl D2dTargetV2 {
    /// `deviceUuid`.
    #[must_use]
    pub fn device_uuid(&self) -> Uuid {
        self.device_uuid
    }

    /// `deviceKeyId`.
    #[must_use]
    pub fn device_key_id(&self) -> Uuid {
        self.device_key_id
    }

    /// `keyEpochId`.
    #[must_use]
    pub fn key_epoch_id(&self) -> Uuid {
        self.key_epoch_id
    }

    /// How the target became trusted.
    #[must_use]
    pub fn approval(&self) -> D2dTargetApprovalV2 {
        self.approval
    }

    /// The fingerprint the user must compare and confirm (§10.4).
    ///
    /// Domain-separated SHA-256 over the account, the two ids and both signing
    /// keys. The UI may group the 64 hex characters for display; the compared
    /// value is [`D2dTargetFingerprintV2::hex`].
    #[must_use]
    pub fn fingerprint(&self, user_uuid: Uuid) -> D2dTargetFingerprintV2 {
        let preimage = format!(
            "flora.messaging.d2d-target-fingerprint.v2 | {user_uuid} | {} | {} | {} | {}",
            self.device_uuid,
            self.device_key_id,
            encode_base64url_v2(&self.signing_ed25519_public_key),
            encode_base64url_v2(&self.signing_ml_dsa_65_public_key),
        );
        use sha2::{Digest, Sha256};
        D2dTargetFingerprintV2 {
            device_uuid: self.device_uuid,
            device_key_id: self.device_key_id,
            hex: format!("{:x}", Sha256::digest(preimage.as_bytes())),
        }
    }
}

impl core::fmt::Debug for D2dTargetV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("D2dTargetV2")
            .field("device_uuid", &self.device_uuid)
            .field("device_key_id", &self.device_key_id)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("approval", &self.approval)
            .finish_non_exhaustive()
    }
}

/// The fingerprint of a target as shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct D2dTargetFingerprintV2 {
    /// `deviceUuid` of the target.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the target.
    pub device_key_id: Uuid,
    /// 64 lowercase hex characters over the ids and both signing keys.
    pub hex: String,
}

impl D2dTargetFingerprintV2 {
    /// One-line display form: both ids plus the hex digest.
    #[must_use]
    pub fn text(&self) -> String {
        format!(
            "{} / {} / {}",
            self.device_uuid, self.device_key_id, self.hex
        )
    }
}

/// The user's explicit confirmation of a shown fingerprint.
///
/// There is no default and no empty form: a value exists only when the host
/// echoed a fingerprint the user saw, so an automatic approve cannot be
/// expressed (§3.4/D30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct D2dUserConfirmationV2 {
    confirmed_hex: String,
}

impl D2dUserConfirmationV2 {
    /// Record that the user confirmed `hex` (the value of
    /// [`D2dTargetFingerprintV2::hex`] shown by the UI).
    #[must_use]
    pub fn confirmed(hex: impl Into<String>) -> Self {
        Self {
            confirmed_hex: hex.into(),
        }
    }

    /// The fingerprint the user confirmed.
    #[must_use]
    pub fn confirmed_hex(&self) -> &str {
        &self.confirmed_hex
    }
}

/// Resolve the target the source is about to wrap to, verifying its anchoring
/// (§3.4/§10.4).
///
/// `bundle` is the target's published `UserDeviceKey` v2. An active bundle is
/// verified with both signatures. A pending bundle requires a verifying
/// `deviceSignature` **and** an approve v2 record (`DeviceApproveRecordV2`,
/// parsed with the caller's user/epoch/target context) plus the registry binding
/// of its approving device; the approve must cover exactly this bundle's signing
/// keys, and the approver must be `active` in the same epoch.
///
/// # Errors
///
/// [`D2dRecoveryError::EnvelopeRejected`] for an id mismatch or a bundle that
/// does not verify, [`D2dRecoveryError::ApprovalRequired`] when a pending target
/// arrives without an approve record (it has not been approved yet),
/// [`D2dRecoveryError::RecoveryPhraseOnly`] with
/// [`D2dRecoveryPhraseReasonV2::TargetApprovalUnavailable`] when the approver
/// binding is absent from the registry, and [`D2dRecoveryError::Approve`] when
/// the approve record is present but does not verify or does not cover this
/// bundle (abort, never fallback).
pub fn resolve_d2d_target_v2(
    user_uuid: Uuid,
    target_device_uuid: Uuid,
    target_device_key_id: Uuid,
    bundle: &Value,
    approve_record: Option<&DeviceApproveRecordV2>,
    approve_verifier: Option<&DeviceApproveVerifierV2>,
) -> Result<D2dTargetV2, D2dRecoveryError> {
    if bundle.get("accountIdentity").is_some() {
        let active = ActiveDeviceBundleV2::verify(bundle).map_err(|error| {
            D2dRecoveryError::EnvelopeRejectedOwned(format!("target bundle: {error}"))
        })?;
        require_target_ids(
            user_uuid,
            target_device_uuid,
            target_device_key_id,
            active.user_uuid(),
            active.device_uuid(),
            active.device_key_id(),
        )?;
        return Ok(D2dTargetV2 {
            device_uuid: active.device_uuid(),
            device_key_id: active.device_key_id(),
            key_epoch_id: active.key_epoch_id(),
            identity_dh_public_key: *active.identity_dh_public_key(),
            signed_pre_key_ml_kem_public_key: active.signed_pre_key_ml_kem_public_key().clone(),
            signing_ed25519_public_key: *active.signing_ed25519_public_key(),
            signing_ml_dsa_65_public_key: active.signing_ml_dsa_65_public_key().to_vec(),
            approval: D2dTargetApprovalV2::Active,
        });
    }

    let pending = PendingDeviceBundleV2::verify(bundle).map_err(|error| {
        D2dRecoveryError::EnvelopeRejectedOwned(format!("target bundle: {error}"))
    })?;
    let facts = pending.facts();
    require_target_ids(
        user_uuid,
        target_device_uuid,
        target_device_key_id,
        facts.user_uuid,
        facts.device_uuid,
        facts.device_key_id,
    )?;
    let Some(record) = approve_record else {
        return Err(D2dRecoveryError::ApprovalRequired);
    };
    let Some(verifier) = approve_verifier else {
        return Err(D2dRecoveryError::RecoveryPhraseOnly(
            D2dRecoveryPhraseReasonV2::TargetApprovalUnavailable,
        ));
    };
    if verifier.status != DeviceApproveApproverStatusV2::Active {
        return Err(D2dRecoveryError::Approve(
            DeviceApproveError::ApproverNotActive,
        ));
    }
    record.verify(verifier).map_err(D2dRecoveryError::Approve)?;
    check_approve_covers_pending_target_v2(record, facts).map_err(D2dRecoveryError::Approve)?;
    let identity_dh_public_key =
        X25519PublicKey::from_bytes(base64_array::<X25519_PUBLIC_KEY_BYTES>(
            &facts.identity_dh_public_key_base64_url,
            "target identityDhPublicKey",
        )?);
    let signed_pre_key_ml_kem_public_key = MlKem768EncapsulationKey::from_bytes(
        &decode_base64url_strict_v2(&facts.signed_pre_key_ml_kem_public_key_base64_url)
            .map_err(|_| D2dRecoveryError::EnvelopeRejected("target signedPreKeyMlKemPublicKey"))?,
    )
    .map_err(|_| D2dRecoveryError::EnvelopeRejected("target signedPreKeyMlKemPublicKey"))?;
    Ok(D2dTargetV2 {
        device_uuid: facts.device_uuid,
        device_key_id: facts.device_key_id,
        key_epoch_id: facts.key_epoch_id,
        identity_dh_public_key,
        signed_pre_key_ml_kem_public_key,
        signing_ed25519_public_key: facts.signing_ed25519_public_key,
        signing_ml_dsa_65_public_key: facts.signing_ml_dsa_65_public_key.clone(),
        approval: D2dTargetApprovalV2::Pending {
            approving_device_uuid: record.payload.approving_device_uuid,
        },
    })
}

fn require_target_ids(
    expected_user: Uuid,
    expected_device: Uuid,
    expected_device_key_id: Uuid,
    user_uuid: Uuid,
    device_uuid: Uuid,
    device_key_id: Uuid,
) -> Result<(), D2dRecoveryError> {
    if user_uuid != expected_user {
        return Err(D2dRecoveryError::EnvelopeRejected("target userUuid"));
    }
    if device_uuid != expected_device {
        return Err(D2dRecoveryError::EnvelopeRejected("target deviceUuid"));
    }
    if device_key_id != expected_device_key_id {
        return Err(D2dRecoveryError::EnvelopeRejected("target deviceKeyId"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Build (source side)
// ---------------------------------------------------------------------------

/// One epoch of the D2D plaintext (§10.4: the §10.1 per-epoch material without
/// `status`).
pub struct D2dEpochInputV2<'a> {
    /// Epoch this group belongs to.
    pub key_epoch_id: Uuid,
    /// Epoch root key.
    pub root_key: &'a RootKey,
    /// Account identity private and public halves of the epoch.
    pub identity: BackupAccountIdentityKeysV2<'a>,
    /// §10.1 `conversationSessions` objects filed under this epoch.
    pub conversation_sessions: &'a [Value],
}

/// Input of one envelope build.
pub struct D2dBuildInputV2<'a> {
    /// `recoveryRequestId` of this recovery.
    pub recovery_request_id: Uuid,
    /// Account owning both devices.
    pub user_uuid: Uuid,
    /// Sending (already approved) device.
    pub source_device_uuid: Uuid,
    /// Verified target from [`resolve_d2d_target_v2`].
    pub target: &'a D2dTargetV2,
    /// The user's confirmation of [`D2dTargetV2::fingerprint`]; `None` is an
    /// automatic approve and is rejected.
    pub confirmation: Option<&'a D2dUserConfirmationV2>,
    /// Transferred epochs; the whole set travels in this one envelope (D67).
    pub epochs: &'a [D2dEpochInputV2<'a>],
    /// Salt and nonce of this envelope.
    pub seal: &'a D2dSealParamsV2,
}

/// A built envelope with the bytes that were signed and the sizes that were
/// checked.
pub struct BuiltD2dRecoveryV2 {
    envelope: Value,
    canonical: Vec<u8>,
    aad: String,
    epoch_plaintext_bytes: usize,
}

impl BuiltD2dRecoveryV2 {
    /// The exact wire object to `POST .../recover-key`.
    #[must_use]
    pub fn envelope(&self) -> &Value {
        &self.envelope
    }

    /// Consume and return the wire object.
    #[must_use]
    pub fn into_envelope(self) -> Value {
        self.envelope
    }

    /// Canonical JSON bytes of the envelope (what the 4 MiB cap measures).
    #[must_use]
    pub fn canonical(&self) -> &[u8] {
        &self.canonical
    }

    /// The §10.4 AAD line (also the HKDF info and the AEAD AAD).
    #[must_use]
    pub fn aad(&self) -> &str {
        &self.aad
    }

    /// Sum of the epoch plaintexts (what the 8 MiB staged cap measures).
    #[must_use]
    pub fn epoch_plaintext_bytes(&self) -> usize {
        self.epoch_plaintext_bytes
    }
}

impl core::fmt::Debug for BuiltD2dRecoveryV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("BuiltD2dRecoveryV2")
            .field("canonical_bytes", &self.canonical.len())
            .field("epoch_plaintext_bytes", &self.epoch_plaintext_bytes)
            .finish_non_exhaustive()
    }
}

/// Build and sign one G1/G2 envelope for the whole epoch set.
///
/// # Errors
///
/// [`D2dRecoveryError::ConfirmationRequired`] /
/// [`D2dRecoveryError::FingerprintMismatch`] when the user did not confirm this
/// target, [`D2dRecoveryError::Malformed`] for an empty or malformed epoch set,
/// [`D2dRecoveryError::RecoveryPhraseOnly`] when an epoch is over 2 MiB, the set
/// is over 8 MiB or the envelope would exceed 4 MiB, and
/// [`D2dRecoveryError::Signer`]/[`D2dRecoveryError::Crypto`] when signing or the
/// wrap fails.
pub fn build_d2d_recovery_v2<S, R>(
    input: &D2dBuildInputV2<'_>,
    signer: &S,
    random: &mut R,
) -> Result<BuiltD2dRecoveryV2, D2dRecoveryError>
where
    S: D2dRecoverySignerV2 + ?Sized,
    R: SecureRandom + ?Sized,
{
    let fingerprint = input.target.fingerprint(input.user_uuid);
    let Some(confirmation) = input.confirmation else {
        return Err(D2dRecoveryError::ConfirmationRequired);
    };
    if confirmation.confirmed_hex() != fingerprint.hex {
        return Err(D2dRecoveryError::FingerprintMismatch);
    }

    let epochs = sorted_epochs(input.epochs)?;
    let plaintext = plaintext_object(&epochs);
    let epoch_ids: Vec<String> = epochs
        .iter()
        .map(|epoch| epoch.key_epoch_id.to_string())
        .collect();
    let epoch_refs: Vec<&str> = epoch_ids.iter().map(String::as_str).collect();
    let epoch_plaintext_bytes = epoch_plaintext_bytes(&plaintext, &epoch_refs)?;

    let canonical_plaintext = canonical_json_v2_bytes(&plaintext)
        .map_err(|_| D2dRecoveryError::Malformed("D2D plaintext"))?;
    let ephemeral = X25519Keypair::generate(random)?;
    let x25519_shared =
        diffie_hellman(ephemeral.secret_key(), &input.target.identity_dh_public_key)?;
    let (kem_ciphertext, ml_kem_shared) = input
        .target
        .signed_pre_key_ml_kem_public_key
        .encapsulate_with_rng(random)?;
    let aad = d2d_aad(&D2dAadInputV2 {
        recovery_request_id: &input.recovery_request_id.to_string(),
        user_uuid: &input.user_uuid.to_string(),
        source_device_uuid: &input.source_device_uuid.to_string(),
        target_device_uuid: &input.target.device_uuid.to_string(),
        target_device_key_id: &input.target.device_key_id.to_string(),
        transferred_key_epoch_ids: &epoch_refs,
        subset_key_epoch_ids: &epoch_refs,
        subset_index: 0,
        subset_count: 1,
    })?;
    let wrap_key = derive_d2d_wrap_key_v2(
        x25519_shared.as_bytes(),
        ml_kem_shared.as_bytes(),
        &input.seal.salt,
        &aad,
    )?;
    let ciphertext = aead_encrypt_v2(
        &wrap_key,
        &input.seal.nonce,
        aad.as_bytes(),
        &canonical_plaintext,
    )?;
    let signing_public_key = signer.signing_public_key();
    require_b64_len(
        &signing_public_key.ed25519_base64_url,
        ED25519_PUBLIC_KEY_BYTES,
        "sourceSigningPublicKey.ed25519Base64Url",
    )?;
    require_b64_len(
        &signing_public_key.ml_dsa65_base64_url,
        ML_DSA_65_PUBLIC_KEY_BYTES,
        "sourceSigningPublicKey.mlDsa65Base64Url",
    )?;

    let mut envelope = json!({
        "version": D2D_RECOVERY_VERSION_V2,
        "recoveryRequestId": input.recovery_request_id.to_string(),
        "userUuid": input.user_uuid.to_string(),
        "sourceDeviceUuid": input.source_device_uuid.to_string(),
        "targetDeviceUuid": input.target.device_uuid.to_string(),
        "targetDeviceKeyId": input.target.device_key_id.to_string(),
        "transferredKeyEpochIds": epoch_ids,
        "subsetKeyEpochIds": epoch_ids,
        "subsetIndex": 0,
        "subsetCount": 1,
        "ephemeralPublicKeyBase64Url": encode_base64url_v2(ephemeral.public_key().as_bytes()),
        "kemCiphertextBase64Url": encode_base64url_v2(kem_ciphertext.as_bytes()),
        "saltBase64Url": encode_base64url_v2(&input.seal.salt),
        "aead": {
            "name": D2D_AEAD_NAME_V2,
            "nonceBase64Url": encode_base64url_v2(&input.seal.nonce),
        },
        "ciphertextBase64Url": encode_base64url_v2(&ciphertext),
        "sourceSigningPublicKey": {
            "ed25519Base64Url": signing_public_key.ed25519_base64_url,
            "mlDsa65Base64Url": signing_public_key.ml_dsa65_base64_url,
        },
    });
    let object = envelope
        .as_object()
        .ok_or(D2dRecoveryError::Malformed("D2D envelope"))?;
    let canonical_without_signature = d2d_canonical_without_signature_v2(object)?;
    let preimage = d2d_signature_preimage_v2(&canonical_without_signature);
    let signature = signer
        .sign_recovery_envelope(&preimage)
        .map_err(D2dRecoveryError::Signer)?;
    require_b64_len(
        &signature.ed25519_base64_url,
        ED25519_SIGNATURE_BYTES,
        "sourceDeviceSignature.ed25519Base64Url",
    )?;
    require_b64_len(
        &signature.ml_dsa65_base64_url,
        ML_DSA_65_SIGNATURE_BYTES,
        "sourceDeviceSignature.mlDsa65Base64Url",
    )?;
    envelope["sourceDeviceSignature"] = json!({
        "ed25519Base64Url": signature.ed25519_base64_url,
        "mlDsa65Base64Url": signature.ml_dsa65_base64_url,
    });

    let canonical = canonical_json_v2_bytes(&envelope)
        .map_err(|_| D2dRecoveryError::Malformed("D2D envelope"))?;
    if canonical.len() > FSCP_V2_MAX_D2D_ENVELOPE_BYTES {
        return Err(D2dRecoveryError::RecoveryPhraseOnly(
            D2dRecoveryPhraseReasonV2::FullSetDoesNotFit,
        ));
    }
    validate_d2d_envelope_limits_v2(&canonical, &epoch_refs)?;
    Ok(BuiltD2dRecoveryV2 {
        envelope,
        canonical,
        aad,
        epoch_plaintext_bytes,
    })
}

fn sorted_epochs<'a>(
    epochs: &'a [D2dEpochInputV2<'a>],
) -> Result<Vec<&'a D2dEpochInputV2<'a>>, D2dRecoveryError> {
    if epochs.is_empty() || epochs.len() > FSCP_V2_MAX_D2D_TRANSFERRED_EPOCHS {
        return Err(D2dRecoveryError::Malformed("D2D epoch set"));
    }
    let mut sorted: Vec<&D2dEpochInputV2<'a>> = epochs.iter().collect();
    sorted.sort_by_key(|epoch| epoch.key_epoch_id);
    if sorted
        .windows(2)
        .any(|pair| pair[0].key_epoch_id == pair[1].key_epoch_id)
    {
        return Err(D2dRecoveryError::Malformed("D2D epoch set"));
    }
    Ok(sorted)
}

fn plaintext_object(epochs: &[&D2dEpochInputV2<'_>]) -> Value {
    let key_epochs: Vec<Value> = epochs
        .iter()
        .map(|epoch| {
            json!({
                "keyEpochId": epoch.key_epoch_id.to_string(),
                "rootKeyBase64Url": encode_base64url_v2(epoch.root_key.as_bytes()),
                "accountIdentityEd25519PrivateKeyBase64Url":
                    encode_base64url_v2(epoch.identity.ed25519_private_key),
                "accountIdentityMlDsa65PrivateKeyBase64Url":
                    encode_base64url_v2(epoch.identity.ml_dsa65_private_key),
                "accountIdentityEd25519PublicKeyBase64Url":
                    encode_base64url_v2(epoch.identity.ed25519_public_key),
                "accountIdentityMlDsa65PublicKeyBase64Url":
                    encode_base64url_v2(epoch.identity.ml_dsa65_public_key),
                "conversationSessions": epoch.conversation_sessions,
            })
        })
        .collect();
    json!({ "keyEpochs": key_epochs })
}

/// Validate the epoch set through the single `fscp_core` rule (exact set, exact
/// fields, per-epoch 2 MiB) and sum the plaintexts for the 8 MiB cap.
fn epoch_plaintext_bytes(
    plaintext: &Value,
    epoch_refs: &[&str],
) -> Result<usize, D2dRecoveryError> {
    validate_d2d_plaintext_v2(plaintext, epoch_refs).map_err(|error| match error {
        fscp_core::v2::D2dErrorV2::EnvelopeTooLarge(_) => {
            D2dRecoveryError::RecoveryPhraseOnly(D2dRecoveryPhraseReasonV2::EpochTooLarge)
        }
        _ => D2dRecoveryError::Malformed("D2D epoch set"),
    })?;
    let mut total = 0_usize;
    for epoch in plaintext["keyEpochs"].as_array().into_iter().flatten() {
        total += canonical_json_v2_bytes(epoch)
            .map_err(|_| D2dRecoveryError::Malformed("D2D epoch"))?
            .len();
    }
    if total > FSCP_V2_MAX_D2D_STAGED_PLAINTEXT_BYTES {
        return Err(D2dRecoveryError::RecoveryPhraseOnly(
            D2dRecoveryPhraseReasonV2::TotalStagedTooLarge,
        ));
    }
    Ok(total)
}

// ---------------------------------------------------------------------------
// Open (target side)
// ---------------------------------------------------------------------------

/// What the target expects to receive (§10.4 target checks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D2dTargetExpectationV2 {
    /// Account the recovery belongs to.
    pub user_uuid: Uuid,
    /// Receiving device.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the receiving device.
    pub device_key_id: Uuid,
    /// `recoveryRequestId` the transport reported.
    pub recovery_request_id: Uuid,
    /// `sourceDeviceUuid` the transport reported.
    pub source_device_uuid: Uuid,
    /// Server expiry of the stored envelope, Unix seconds (§10.4 TTL ≤ 15 min).
    pub expires_at_unix_seconds: i64,
    /// Caller-supplied acceptance time, Unix seconds; the kernel owns no clock.
    pub now_unix_seconds: i64,
}

/// Private halves the target uses to unwrap.
pub struct D2dTargetPrivateKeysV2<'a> {
    /// `identityDhPublicKey` private half.
    pub identity_dh_secret: &'a X25519SecretKey,
    /// `signedPreKeyMlKemPublicKey` private half.
    pub signed_pre_key_ml_kem: &'a MlKem768DecapsulationKey,
}

impl core::fmt::Debug for D2dTargetPrivateKeysV2<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("D2dTargetPrivateKeysV2(<redacted>)")
    }
}

/// One epoch of applied D2D material.
///
/// Private halves are plaintext in memory only; the caller's vault seals them on
/// apply and must never persist them as-is (D38).
pub struct D2dEpochMaterialV2 {
    /// Epoch the material belongs to.
    pub key_epoch_id: Uuid,
    /// Epoch root key.
    pub root_key: RootKey,
    /// Account identity Ed25519 public half.
    pub ed25519_public_key: [u8; ED25519_PUBLIC_KEY_BYTES],
    /// Account identity ML-DSA-65 public half.
    pub ml_dsa_65_public_key: Vec<u8>,
    ed25519_private_key: Zeroizing<Vec<u8>>,
    ml_dsa_65_private_key: Zeroizing<Vec<u8>>,
    conversation_sessions: Vec<Value>,
}

impl D2dEpochMaterialV2 {
    /// Project an already-opened §10.1 key-backup plaintext into the epoch
    /// material an atomic store apply consumes.
    ///
    /// `open_backup_v2` has validated the plaintext shape, limits and
    /// commitment; this helper reads the same fields as D2D recovery.
    ///
    /// # Errors
    ///
    /// [`D2dRecoveryError::EnvelopeRejected`] for a missing or malformed epoch.
    pub fn from_backup_plaintext_v2(plaintext: &Value) -> Result<Vec<Self>, D2dRecoveryError> {
        epoch_material(plaintext)
    }

    /// Account identity Ed25519 private half.
    #[must_use]
    pub fn ed25519_private_key(&self) -> &[u8] {
        &self.ed25519_private_key
    }

    /// Account identity ML-DSA-65 private half.
    #[must_use]
    pub fn ml_dsa_65_private_key(&self) -> &[u8] {
        &self.ml_dsa_65_private_key
    }

    /// §10.1 `conversationSessions` objects to import.
    #[must_use]
    pub fn conversation_sessions(&self) -> &[Value] {
        &self.conversation_sessions
    }
}

impl core::fmt::Debug for D2dEpochMaterialV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("D2dEpochMaterialV2")
            .field("key_epoch_id", &self.key_epoch_id)
            .field("root_key", &REDACTED)
            .field("ed25519_private_key", &REDACTED)
            .field("ml_dsa_65_private_key", &REDACTED)
            .field("conversation_sessions", &self.conversation_sessions.len())
            .finish_non_exhaustive()
    }
}

/// A verified and decrypted D2D envelope, ready for an atomic apply.
pub struct OpenedD2dRecoveryV2 {
    recovery_request_id: Uuid,
    user_uuid: Uuid,
    source_device_uuid: Uuid,
    target_device_uuid: Uuid,
    target_device_key_id: Uuid,
    transferred_key_epoch_ids: Vec<Uuid>,
    epochs: Vec<D2dEpochMaterialV2>,
    aad: String,
}

impl OpenedD2dRecoveryV2 {
    /// `recoveryRequestId`.
    #[must_use]
    pub fn recovery_request_id(&self) -> Uuid {
        self.recovery_request_id
    }

    /// Account the recovery belongs to.
    #[must_use]
    pub fn user_uuid(&self) -> Uuid {
        self.user_uuid
    }

    /// Device that signed the envelope.
    #[must_use]
    pub fn source_device_uuid(&self) -> Uuid {
        self.source_device_uuid
    }

    /// Device the envelope was wrapped to.
    #[must_use]
    pub fn target_device_uuid(&self) -> Uuid {
        self.target_device_uuid
    }

    /// `deviceKeyId` the envelope was wrapped to.
    #[must_use]
    pub fn target_device_key_id(&self) -> Uuid {
        self.target_device_key_id
    }

    /// The full epoch set of the recovery (identical to the subset in G1/G2).
    #[must_use]
    pub fn transferred_key_epoch_ids(&self) -> &[Uuid] {
        &self.transferred_key_epoch_ids
    }

    /// Verified per-epoch material.
    #[must_use]
    pub fn epochs(&self) -> &[D2dEpochMaterialV2] {
        &self.epochs
    }

    /// The §10.4 AAD line the envelope was opened under.
    #[must_use]
    pub fn aad(&self) -> &str {
        &self.aad
    }

    /// Consume and return the per-epoch material for one atomic apply.
    #[must_use]
    pub fn into_epochs(self) -> Vec<D2dEpochMaterialV2> {
        self.epochs
    }
}

impl core::fmt::Debug for OpenedD2dRecoveryV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OpenedD2dRecoveryV2")
            .field("recovery_request_id", &self.recovery_request_id)
            .field("source_device_uuid", &self.source_device_uuid)
            .field("target_device_uuid", &self.target_device_uuid)
            .field("epochs", &self.epochs.len())
            .finish_non_exhaustive()
    }
}

/// Open a G1/G2 envelope: the caller's acceptance time against the envelope
/// TTL, ids, epoch set, both source signatures against the account-bound source
/// bundle, then unwrap and exact epoch-set validation.
///
/// The TTL check runs before the envelope is parsed, so an expired envelope
/// never reaches signature verification, key agreement or decrypt. No material
/// is returned until every check passed; the caller applies the epochs in one
/// transaction.
///
/// # Errors
///
/// [`D2dRecoveryError::Expired`] when `now_unix_seconds >=
/// expires_at_unix_seconds` (client-local `envelope_rejected`),
/// [`D2dRecoveryError::EnvelopeInvalid`] for a v1/unknown version or a
/// structural violation, [`D2dRecoveryError::EnvelopeTooLarge`] over the 4 MiB /
/// 2 MiB / 8 MiB caps, and [`D2dRecoveryError::EnvelopeRejected`] for an id
/// mismatch, a source signature that does not verify against the registry
/// bundle, a failed unwrap or a plaintext epoch set that differs from
/// `subsetKeyEpochIds`.
pub fn open_d2d_recovery_v2(
    envelope: &Value,
    expectation: &D2dTargetExpectationV2,
    source_bundle: &ActiveDeviceBundleV2,
    keys: &D2dTargetPrivateKeysV2<'_>,
) -> Result<OpenedD2dRecoveryV2, D2dRecoveryError> {
    // Client-side TTL: an expired server-stored envelope never reaches parsing,
    // signature verification or unwrap.
    if expectation.now_unix_seconds >= expectation.expires_at_unix_seconds {
        return Err(D2dRecoveryError::Expired);
    }
    let parsed = D2dEnvelopeV2::from_json_v2(envelope)?;
    if parsed.user_uuid != expectation.user_uuid {
        return Err(D2dRecoveryError::EnvelopeRejected("userUuid"));
    }
    if parsed.target_device_uuid != expectation.device_uuid {
        return Err(D2dRecoveryError::EnvelopeRejected("targetDeviceUuid"));
    }
    if parsed.target_device_key_id != expectation.device_key_id {
        return Err(D2dRecoveryError::EnvelopeRejected("targetDeviceKeyId"));
    }
    if parsed.recovery_request_id != expectation.recovery_request_id {
        return Err(D2dRecoveryError::EnvelopeRejected("recoveryRequestId"));
    }
    if parsed.source_device_uuid != expectation.source_device_uuid {
        return Err(D2dRecoveryError::EnvelopeRejected("sourceDeviceUuid"));
    }
    if source_bundle.user_uuid() != parsed.user_uuid
        || source_bundle.device_uuid() != parsed.source_device_uuid
    {
        return Err(D2dRecoveryError::EnvelopeRejected("source bundle ids"));
    }

    let epoch_ids: Vec<String> = parsed
        .transferred_key_epoch_ids
        .iter()
        .map(Uuid::to_string)
        .collect();
    let subset_ids: Vec<String> = parsed
        .subset_key_epoch_ids
        .iter()
        .map(Uuid::to_string)
        .collect();
    let epoch_refs: Vec<&str> = epoch_ids.iter().map(String::as_str).collect();
    let subset_refs: Vec<&str> = subset_ids.iter().map(String::as_str).collect();
    validate_d2d_epoch_lists_v2(
        &epoch_refs,
        &subset_refs,
        parsed.subset_index,
        parsed.subset_count,
    )?;

    let canonical = canonical_json_v2_bytes(envelope)
        .map_err(|_| D2dRecoveryError::EnvelopeInvalid("D2D envelope"))?;
    validate_d2d_envelope_limits_v2(&canonical, &epoch_refs)?;

    // Signatures first: the account-bound source bundle is the only anchor, the
    // envelope's own `sourceSigningPublicKey` is compared with it and never
    // trusted on its own (§10.4).
    if parsed.source_signing_public_key.0 != *source_bundle.signing_ed25519_public_key()
        || parsed.source_signing_public_key.1 != source_bundle.signing_ml_dsa_65_public_key()
    {
        return Err(D2dRecoveryError::EnvelopeRejected("sourceSigningPublicKey"));
    }
    let canonical_without_signature = d2d_canonical_without_signature_v2(
        envelope
            .as_object()
            .ok_or(D2dRecoveryError::EnvelopeInvalid("D2D envelope"))?,
    )?;
    let preimage = d2d_signature_preimage_v2(&canonical_without_signature);
    fscp_core::v2::verify_hybrid_signature_v2(
        &parsed.source_signing_public_key.0,
        &parsed.source_signing_public_key.1,
        &preimage,
        &parsed.signature.0,
        &parsed.signature.1,
    )
    .map_err(|_| D2dRecoveryError::EnvelopeRejected("sourceDeviceSignature"))?;

    let aad = d2d_aad(&D2dAadInputV2 {
        recovery_request_id: &parsed.recovery_request_id.to_string(),
        user_uuid: &parsed.user_uuid.to_string(),
        source_device_uuid: &parsed.source_device_uuid.to_string(),
        target_device_uuid: &parsed.target_device_uuid.to_string(),
        target_device_key_id: &parsed.target_device_key_id.to_string(),
        transferred_key_epoch_ids: &epoch_refs,
        subset_key_epoch_ids: &subset_refs,
        subset_index: parsed.subset_index,
        subset_count: parsed.subset_count,
    })?;
    let x25519_shared = diffie_hellman(keys.identity_dh_secret, &parsed.ephemeral_public_key)?;
    let ml_kem_shared = keys
        .signed_pre_key_ml_kem
        .decapsulate(&MlKem768Ciphertext::from_array(parsed.kem_ciphertext));
    let wrap_key = derive_d2d_wrap_key_v2(
        x25519_shared.as_bytes(),
        ml_kem_shared.as_bytes(),
        &parsed.salt,
        &aad,
    )?;
    let plaintext_bytes =
        aead_decrypt_v2(&wrap_key, &parsed.nonce, aad.as_bytes(), &parsed.ciphertext)
            .map_err(|_| D2dRecoveryError::EnvelopeRejected("ciphertext"))?;
    let plaintext: Value = serde_json::from_slice(&plaintext_bytes)
        .map_err(|_| D2dRecoveryError::EnvelopeRejected("plaintext is not JSON"))?;
    if canonical_json_v2(&plaintext)
        .map_err(|_| D2dRecoveryError::EnvelopeRejected("plaintext is not canonical"))?
        .as_bytes()
        != plaintext_bytes.as_slice()
    {
        return Err(D2dRecoveryError::EnvelopeRejected(
            "plaintext is not canonical JSON",
        ));
    }
    validate_d2d_plaintext_v2(&plaintext, &subset_refs)?;
    let total = plaintext["keyEpochs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|epoch| canonical_json_v2_bytes(epoch).map(|bytes| bytes.len()))
        .collect::<Result<Vec<usize>, _>>()
        .map_err(|_| D2dRecoveryError::EnvelopeRejected("D2D epoch"))?
        .into_iter()
        .sum::<usize>();
    if total > FSCP_V2_MAX_D2D_STAGED_PLAINTEXT_BYTES {
        return Err(D2dRecoveryError::EnvelopeTooLarge(
            "D2D total staged plaintext",
        ));
    }

    let epochs = epoch_material(&plaintext)?;
    Ok(OpenedD2dRecoveryV2 {
        recovery_request_id: parsed.recovery_request_id,
        user_uuid: parsed.user_uuid,
        source_device_uuid: parsed.source_device_uuid,
        target_device_uuid: parsed.target_device_uuid,
        target_device_key_id: parsed.target_device_key_id,
        transferred_key_epoch_ids: parsed.transferred_key_epoch_ids,
        epochs,
        aad,
    })
}

fn epoch_material(plaintext: &Value) -> Result<Vec<D2dEpochMaterialV2>, D2dRecoveryError> {
    // The exact epoch field set, value lengths and per-epoch cap were already
    // enforced by the single `fscp_core` rule (`validate_d2d_plaintext_v2`);
    // this function only projects the validated fields into typed material.
    let epochs = plaintext["keyEpochs"]
        .as_array()
        .ok_or(D2dRecoveryError::EnvelopeRejected("keyEpochs"))?;
    let mut material = Vec::with_capacity(epochs.len());
    for epoch in epochs {
        let object = epoch
            .as_object()
            .ok_or(D2dRecoveryError::EnvelopeRejected("keyEpoch"))?;
        let key_epoch_id = object
            .get("keyEpochId")
            .and_then(Value::as_str)
            .and_then(parse_lower_uuid)
            .ok_or(D2dRecoveryError::EnvelopeRejected("keyEpochId"))?;
        let root_key = RootKey::from_bytes(base64_array::<ROOT_KEY_BYTES>(
            field_str(object, "rootKeyBase64Url")?,
            "rootKeyBase64Url",
        )?);
        let ed25519_public_key = base64_array::<ED25519_PUBLIC_KEY_BYTES>(
            field_str(object, "accountIdentityEd25519PublicKeyBase64Url")?,
            "accountIdentityEd25519PublicKeyBase64Url",
        )?;
        let ml_dsa_65_public_key = decode_base64url_strict_v2(field_str(
            object,
            "accountIdentityMlDsa65PublicKeyBase64Url",
        )?)
        .map_err(|_| {
            D2dRecoveryError::EnvelopeRejected("accountIdentityMlDsa65PublicKeyBase64Url")
        })?;
        let ed25519_private_key = Zeroizing::new(
            decode_base64url_strict_v2(field_str(
                object,
                "accountIdentityEd25519PrivateKeyBase64Url",
            )?)
            .map_err(|_| {
                D2dRecoveryError::EnvelopeRejected("accountIdentityEd25519PrivateKeyBase64Url")
            })?,
        );
        let ml_dsa_65_private_key = Zeroizing::new(
            decode_base64url_strict_v2(field_str(
                object,
                "accountIdentityMlDsa65PrivateKeyBase64Url",
            )?)
            .map_err(|_| {
                D2dRecoveryError::EnvelopeRejected("accountIdentityMlDsa65PrivateKeyBase64Url")
            })?,
        );
        let conversation_sessions = object
            .get("conversationSessions")
            .and_then(Value::as_array)
            .ok_or(D2dRecoveryError::EnvelopeRejected("conversationSessions"))?
            .clone();
        material.push(D2dEpochMaterialV2 {
            key_epoch_id,
            root_key,
            ed25519_public_key,
            ml_dsa_65_public_key,
            ed25519_private_key,
            ml_dsa_65_private_key,
            conversation_sessions,
        });
    }
    Ok(material)
}

// ---------------------------------------------------------------------------
// Parsed envelope
// ---------------------------------------------------------------------------

struct D2dEnvelopeV2 {
    recovery_request_id: Uuid,
    user_uuid: Uuid,
    source_device_uuid: Uuid,
    target_device_uuid: Uuid,
    target_device_key_id: Uuid,
    transferred_key_epoch_ids: Vec<Uuid>,
    subset_key_epoch_ids: Vec<Uuid>,
    subset_index: u32,
    subset_count: u32,
    ephemeral_public_key: X25519PublicKey,
    kem_ciphertext: [u8; ML_KEM_768_CIPHERTEXT_BYTES],
    salt: [u8; SALT_BYTES],
    nonce: [u8; AEAD_NONCE_BYTES],
    ciphertext: Vec<u8>,
    source_signing_public_key: ([u8; ED25519_PUBLIC_KEY_BYTES], Vec<u8>),
    signature: ([u8; ED25519_SIGNATURE_BYTES], Vec<u8>),
}

impl D2dEnvelopeV2 {
    fn from_json_v2(value: &Value) -> Result<Self, D2dRecoveryError> {
        let object = exact_keys(value, ENVELOPE_KEYS, "D2D envelope")?;
        if field_u64(object, "version")? != D2D_RECOVERY_VERSION_V2 {
            return Err(D2dRecoveryError::EnvelopeInvalid("version"));
        }
        let aead = exact_keys(
            object
                .get("aead")
                .ok_or(D2dRecoveryError::EnvelopeInvalid("aead"))?,
            AEAD_KEYS,
            "aead",
        )?;
        if field_str(aead, "name")? != D2D_AEAD_NAME_V2 {
            return Err(D2dRecoveryError::EnvelopeInvalid("aead.name"));
        }
        let source_signing_public_key = exact_keys(
            object
                .get("sourceSigningPublicKey")
                .ok_or(D2dRecoveryError::EnvelopeInvalid("sourceSigningPublicKey"))?,
            HYBRID_KEYS,
            "sourceSigningPublicKey",
        )?;
        let signature = exact_keys(
            object
                .get("sourceDeviceSignature")
                .ok_or(D2dRecoveryError::EnvelopeInvalid("sourceDeviceSignature"))?,
            HYBRID_KEYS,
            "sourceDeviceSignature",
        )?;
        let ciphertext = decode_base64url_strict_v2(field_str(object, "ciphertextBase64Url")?)
            .map_err(|_| D2dRecoveryError::EnvelopeInvalid("ciphertextBase64Url"))?;
        if ciphertext.len() < fscp_crypto::v2::AEAD_TAG_BYTES {
            return Err(D2dRecoveryError::EnvelopeInvalid("ciphertextBase64Url"));
        }
        Ok(Self {
            recovery_request_id: field_lower_uuid(object, "recoveryRequestId")?,
            user_uuid: field_lower_uuid(object, "userUuid")?,
            source_device_uuid: field_lower_uuid(object, "sourceDeviceUuid")?,
            target_device_uuid: field_lower_uuid(object, "targetDeviceUuid")?,
            target_device_key_id: field_lower_uuid(object, "targetDeviceKeyId")?,
            transferred_key_epoch_ids: field_epoch_list(object, "transferredKeyEpochIds")?,
            subset_key_epoch_ids: field_epoch_list(object, "subsetKeyEpochIds")?,
            subset_index: field_u32(object, "subsetIndex")?,
            subset_count: field_u32(object, "subsetCount")?,
            ephemeral_public_key: X25519PublicKey::from_bytes(base64_array::<
                X25519_PUBLIC_KEY_BYTES,
            >(
                field_str(object, "ephemeralPublicKeyBase64Url")?,
                "ephemeralPublicKeyBase64Url",
            )?),
            kem_ciphertext: base64_array::<ML_KEM_768_CIPHERTEXT_BYTES>(
                field_str(object, "kemCiphertextBase64Url")?,
                "kemCiphertextBase64Url",
            )?,
            salt: base64_array::<SALT_BYTES>(field_str(object, "saltBase64Url")?, "saltBase64Url")?,
            nonce: base64_array::<AEAD_NONCE_BYTES>(
                field_str(aead, "nonceBase64Url")?,
                "aead.nonceBase64Url",
            )?,
            ciphertext,
            source_signing_public_key: (
                base64_array::<ED25519_PUBLIC_KEY_BYTES>(
                    field_str(source_signing_public_key, "ed25519Base64Url")?,
                    "sourceSigningPublicKey.ed25519Base64Url",
                )?,
                decode_base64url_strict_v2(field_str(
                    source_signing_public_key,
                    "mlDsa65Base64Url",
                )?)
                .map_err(|_| {
                    D2dRecoveryError::EnvelopeInvalid("sourceSigningPublicKey.mlDsa65Base64Url")
                })?,
            ),
            signature: (
                base64_array::<ED25519_SIGNATURE_BYTES>(
                    field_str(signature, "ed25519Base64Url")?,
                    "sourceDeviceSignature.ed25519Base64Url",
                )?,
                decode_base64url_strict_v2(field_str(signature, "mlDsa65Base64Url")?).map_err(
                    |_| D2dRecoveryError::EnvelopeInvalid("sourceDeviceSignature.mlDsa65Base64Url"),
                )?,
            ),
        })
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn d2d_aad(input: &D2dAadInputV2<'_>) -> Result<String, D2dRecoveryError> {
    d2d_aad_v2(input).map_err(D2dRecoveryError::from)
}

fn exact_keys<'a>(
    value: &'a Value,
    allowed: &[&str],
    field: &'static str,
) -> Result<&'a Map<String, Value>, D2dRecoveryError> {
    let object = value
        .as_object()
        .ok_or(D2dRecoveryError::EnvelopeInvalid(field))?;
    if object.len() != allowed.len() || object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(D2dRecoveryError::EnvelopeInvalid(field));
    }
    Ok(object)
}

fn field_str<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, D2dRecoveryError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(D2dRecoveryError::EnvelopeInvalid(field))
}

fn field_u64(object: &Map<String, Value>, field: &'static str) -> Result<u64, D2dRecoveryError> {
    object
        .get(field)
        .and_then(Value::as_u64)
        .ok_or(D2dRecoveryError::EnvelopeInvalid(field))
}

fn field_u32(object: &Map<String, Value>, field: &'static str) -> Result<u32, D2dRecoveryError> {
    u32::try_from(field_u64(object, field)?).map_err(|_| D2dRecoveryError::EnvelopeInvalid(field))
}

fn field_lower_uuid(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Uuid, D2dRecoveryError> {
    field_str(object, field)
        .ok()
        .and_then(parse_lower_uuid)
        .ok_or(D2dRecoveryError::EnvelopeInvalid(field))
}

fn field_epoch_list(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Vec<Uuid>, D2dRecoveryError> {
    object
        .get(field)
        .and_then(Value::as_array)
        .ok_or(D2dRecoveryError::EnvelopeInvalid(field))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .and_then(parse_lower_uuid)
                .ok_or(D2dRecoveryError::EnvelopeInvalid(field))
        })
        .collect()
}

fn base64_array<const N: usize>(
    value: &str,
    field: &'static str,
) -> Result<[u8; N], D2dRecoveryError> {
    decode_base64url_strict_v2(value)
        .map_err(|_| D2dRecoveryError::EnvelopeInvalid(field))?
        .try_into()
        .map_err(|_| D2dRecoveryError::EnvelopeInvalid(field))
}

fn require_b64_len(
    value: &str,
    expected: usize,
    field: &'static str,
) -> Result<(), D2dRecoveryError> {
    if decode_base64url_strict_v2(value)
        .map_err(|_| D2dRecoveryError::Malformed(field))?
        .len()
        != expected
    {
        return Err(D2dRecoveryError::Malformed(field));
    }
    Ok(())
}
