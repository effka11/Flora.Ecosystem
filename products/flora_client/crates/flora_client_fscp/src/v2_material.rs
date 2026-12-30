//! FCS-2 v2 device key material, hybrid signer and device bundles (`FCS2-5a`).
//!
//! One [`FscpV2DeviceMaterialV2`] holds the private halves of one v2 device of
//! one key epoch and acts as the three signing ports the kernel expects:
//! [`EnvelopeSignerV2`] for DM envelopes, [`EpochRotationSignerV2`] for the
//! genesis/rotation device bundle and [`DeviceApproveSignerV2`] for the §3.4
//! device approval. It also assembles the two published bundle forms:
//!
//! - [`FscpV2DeviceMaterialV2::pending_device_bundle`] — the §3.2 pending
//!   `UserDeviceKey` (only `deviceSignature`, `bundleRevision` 1, no
//!   `accountIdentity`), signed over
//!   `DEVICE_KEY_BUNDLE_DOMAIN | canonical_json(bundle without deviceSignature)`;
//! - [`FscpV2DeviceMaterialV2::active_device_bundle`] — the active bundle with
//!   both hybrid signatures, built and verified by the kernel
//!   ([`build_rotation_device_bundle_v2`]), so `accountIdentity.signature` is
//!   always the kernel's `ACCOUNT_DEVICE_BINDING_DOMAIN` preimage.
//!
//! # Boundaries
//!
//! This module owns key material and signing only. It never persists, seals,
//! sends or logs anything: the host keeps the material in its sealed vault and
//! the orchestration in [`crate::v2`] / [`crate::v2_d2d`] moves the bundles.
//!
//! [`FscpV2DeviceMaterialV2::establish_outbound_session`] and
//! [`FscpV2DeviceMaterialV2::establish_inbound_session`] additionally assemble
//! the PQXDH kernel input from the private halves, so native/FFI hosts can
//! establish directed sessions without ever reading a key.
//! Randomness for [`FscpV2DeviceMaterialV2::generate`] enters only through
//! [`SecureRandom`]; [`FscpV2DeviceMaterialV2::from_parts`] is the explicit
//! import path for backup/web and tests and validates every key length and id.
//!
//! [`FscpV2DeviceMaterialV2::export_parts`] and
//! [`FscpV2DeviceMaterialV2::from_owned_parts`] carry the same halves in owned
//! form for the durable web path (`FCS2-5a`): a host seals the bytes with the
//! platform keystore (sealed IndexedDB vault, key backup) and rebuilds the
//! material through the same validation as any backup import. Export exists for
//! that vault only — never log it, print it, or hand it across the JS boundary.
//!
//! # Redaction
//!
//! `Debug` prints ids and counts only. There are deliberately no getters for
//! private halves; the wrapped key types zeroize their own memory on drop where
//! they support it (`X25519SecretKey`, `Ed25519Keypair`,
//! `MlKem768DecapsulationKey`, and `ml_dsa::SigningKey` with its `zeroize`
//! feature enabled).

use std::collections::BTreeSet;

use fscp_client::v2::{
    D2dRecoverySignerV2, D2dSignatureHalvesV2, D2dTargetPrivateKeysV2, DeviceApproveHalvesV2,
    DeviceApproveSignerV2, DeviceIdentityError, EnvelopeSignerV2, EpochRotationErrorV2,
    EpochRotationSignerV2, FSCP_V2_MAX_ONE_TIME_PREKEYS, PendingDeviceBundleV2,
    RotationDevicePublicKeysV2, RotationOneTimePreKeyV2, RotationPreviewKeyV2,
    RotationSignatureHalvesV2, build_rotation_device_bundle_v2, canonical_json_v2_bytes,
    device_key_id_v2, encode_base64url_v2,
};
use fscp_core::v2::bundle::DEVICE_KEY_BUNDLE_DOMAIN;
use fscp_core::v2::device_proof::{
    DEVICE_REQUEST_PROOF_NONCE_BYTES_V2, DeviceRequestProofFieldsV2,
    device_request_proof_preimage_v2,
};

/// Length of the random nonce carried by one device request proof.
pub const DEVICE_REQUEST_PROOF_NONCE_BYTES: usize = DEVICE_REQUEST_PROOF_NONCE_BYTES_V2;
use fscp_core::v2::{SenderSignatureV2, SenderSigningPublicKeyV2};
use fscp_crypto::ed25519::{
    ED25519_PUBLIC_KEY_BYTES, ED25519_SECRET_KEY_BYTES, ED25519_SEED_BYTES,
    ED25519_SIGNATURE_BYTES, Ed25519Keypair,
};
use fscp_crypto::v2::{
    ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES, ML_KEM_768_ENCAPSULATION_KEY_BYTES,
    MlKem768Ciphertext, MlKem768DecapsulationKey, MlKem768EncapsulationKey, SecureRandom,
    X25519_PUBLIC_KEY_BYTES, X25519_SECRET_KEY_BYTES, X25519PublicKey, X25519SecretKey,
    random_bytes_v2,
};
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::v2::{
    ActiveDeviceBundleV2, FscpV2EstablishedInboundSessionV2, FscpV2EstablishedOutboundSessionV2,
    FscpV2InboundSessionInputV2, FscpV2OutboundSessionInputV2, FscpV2SessionError,
    FscpV2SessionStore, HandshakeInputV2, ResponderOneTimePreKey, establish_inbound_session_v2,
    establish_outbound_session_v2,
};

/// ML-DSA-65 signing-key seed length (FIPS 204 `ξ`).
const ML_DSA_65_SEED_BYTES: usize = 32;

/// One private pre-key: `(id, X25519 secret, ML-KEM-768 decapsulation key)`.
type PreKeyMaterialV2 = (Uuid, X25519SecretKey, MlKem768DecapsulationKey);

/// Validated account-identity seeds: `(Ed25519 seed, ML-DSA-65 seed)`.
type RecoveredAccountIdentitySeedsV2 = (
    Zeroizing<[u8; ED25519_SEED_BYTES]>,
    Zeroizing<[u8; ML_DSA_65_SEED_BYTES]>,
);

/// Everything [`FscpV2DeviceMaterialV2::from_parts`] imports, keyed by id.
///
/// Ed25519 fields accept either the 32-byte seed or the 64-byte libsodium
/// secret key (`seed ‖ public`); ML-DSA and ML-KEM take their seeds. Passing
/// raw bytes keeps the backup/web import path typed at the boundary and lets
/// [`FscpV2DeviceMaterialV2::from_parts`] reject every wrong length instead of
/// trusting the caller.
pub struct FscpV2DeviceMaterialPartsV2<'a> {
    /// `userUuid` the device belongs to.
    pub user_uuid: Uuid,
    /// `deviceUuid` of this device.
    pub device_uuid: Uuid,
    /// `keyEpochId` this device signs for.
    pub key_epoch_id: Uuid,
    /// `signedPreKeyId`.
    pub signed_pre_key_id: Uuid,
    /// X25519 identity DH secret (32 bytes).
    pub identity_dh_secret_key: &'a [u8],
    /// Ed25519 device signing key (32-byte seed or 64-byte secret key).
    pub signing_ed25519_secret_key: &'a [u8],
    /// ML-DSA-65 device signing seed (32 bytes).
    pub signing_ml_dsa_65_seed: &'a [u8],
    /// X25519 signed pre-key secret (32 bytes).
    pub signed_pre_key_dh_secret_key: &'a [u8],
    /// ML-KEM-768 decapsulation seed (`d ‖ z`, 64 bytes).
    pub signed_pre_key_ml_kem_seed: &'a [u8],
    /// Signed one-time pre-keys (≤ 48; the pool may be empty).
    pub one_time_pre_keys: &'a [FscpV2OneTimePreKeyPartsV2<'a>],
    /// Account identity Ed25519 key (32-byte seed or 64-byte secret key).
    pub account_identity_ed25519_secret_key: &'a [u8],
    /// Account identity ML-DSA-65 signing seed (32 bytes).
    pub account_identity_ml_dsa_65_seed: &'a [u8],
    /// Optional preview key (`None` for a native device, D28/D39).
    pub preview_key: Option<FscpV2PreviewKeyPartsV2<'a>>,
}

/// One imported one-time pre-key.
pub struct FscpV2OneTimePreKeyPartsV2<'a> {
    /// `preKeyId`.
    pub pre_key_id: Uuid,
    /// X25519 secret (32 bytes).
    pub dh_secret_key: &'a [u8],
    /// ML-KEM-768 decapsulation seed (`d ‖ z`, 64 bytes).
    pub ml_kem_seed: &'a [u8],
}

/// One imported preview key.
pub struct FscpV2PreviewKeyPartsV2<'a> {
    /// `keyId`.
    pub key_id: Uuid,
    /// X25519 secret (32 bytes).
    pub dh_secret_key: &'a [u8],
    /// ML-KEM-768 decapsulation seed (`d ‖ z`, 64 bytes).
    pub ml_kem_seed: &'a [u8],
}

/// Owned copy of every private half of [`FscpV2DeviceMaterialV2`].
///
/// This is the export surface of the durable web path (`FCS2-5a`): a host seals
/// these bytes with the platform keystore and rebuilds the material with
/// [`FscpV2DeviceMaterialV2::from_owned_parts`]. The value is key material — it
/// must never be logged, printed or returned across the JS boundary, and its
/// `Debug` prints ids and counts only.
///
/// Canonical forms: Ed25519 halves are 32-byte seeds (not the 64-byte libsodium
/// `seed ‖ public` secret key), ML-DSA-65 halves are 32-byte FIPS 204 `ξ` seeds,
/// ML-KEM-768 halves are 64-byte FIPS 203 `d ‖ z` seeds, X25519 halves are
/// 32-byte scalars. Every secret is [`Zeroizing`] and is wiped on drop; the type
/// is not `Clone`.
pub struct FscpV2DeviceMaterialPartsOwnedV2 {
    /// `userUuid` the device belongs to.
    pub user_uuid: Uuid,
    /// `deviceUuid` of this device.
    pub device_uuid: Uuid,
    /// `keyEpochId` this device signs for.
    pub key_epoch_id: Uuid,
    /// `signedPreKeyId`.
    pub signed_pre_key_id: Uuid,
    /// X25519 identity DH secret (32 bytes).
    pub identity_dh_secret_key: Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>,
    /// Ed25519 device signing seed (32 bytes).
    pub signing_ed25519_secret_key: Zeroizing<[u8; ED25519_SEED_BYTES]>,
    /// ML-DSA-65 device signing seed (32 bytes).
    pub signing_ml_dsa_65_seed: Zeroizing<[u8; ML_DSA_65_SEED_BYTES]>,
    /// X25519 signed pre-key secret (32 bytes).
    pub signed_pre_key_dh_secret_key: Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>,
    /// ML-KEM-768 decapsulation seed (`d ‖ z`, 64 bytes).
    pub signed_pre_key_ml_kem_seed: Zeroizing<[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]>,
    /// Signed one-time pre-keys (≤ 48; the pool may be empty).
    pub one_time_pre_keys: Vec<FscpV2OneTimePreKeyPartsOwnedV2>,
    /// Account identity Ed25519 seed (32 bytes).
    pub account_identity_ed25519_secret_key: Zeroizing<[u8; ED25519_SEED_BYTES]>,
    /// Account identity ML-DSA-65 signing seed (32 bytes).
    pub account_identity_ml_dsa_65_seed: Zeroizing<[u8; ML_DSA_65_SEED_BYTES]>,
    /// Optional preview key (`None` for a native device, D28/D39).
    pub preview_key: Option<FscpV2PreviewKeyPartsOwnedV2>,
}

impl core::fmt::Debug for FscpV2DeviceMaterialPartsOwnedV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2DeviceMaterialPartsOwnedV2")
            .field("user_uuid", &self.user_uuid)
            .field("device_uuid", &self.device_uuid)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("signed_pre_key_id", &self.signed_pre_key_id)
            .field("one_time_pre_key_count", &self.one_time_pre_keys.len())
            .field("has_preview_key", &self.preview_key.is_some())
            .finish_non_exhaustive()
    }
}

/// Owned one-time pre-key of [`FscpV2DeviceMaterialPartsOwnedV2`].
pub struct FscpV2OneTimePreKeyPartsOwnedV2 {
    /// `preKeyId`.
    pub pre_key_id: Uuid,
    /// X25519 secret scalar (32 bytes).
    pub dh_secret_key: Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>,
    /// ML-KEM-768 decapsulation seed (`d ‖ z`, 64 bytes).
    pub ml_kem_seed: Zeroizing<[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]>,
}

impl core::fmt::Debug for FscpV2OneTimePreKeyPartsOwnedV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2OneTimePreKeyPartsOwnedV2")
            .field("pre_key_id", &self.pre_key_id)
            .finish_non_exhaustive()
    }
}

/// Owned preview key of [`FscpV2DeviceMaterialPartsOwnedV2`].
pub struct FscpV2PreviewKeyPartsOwnedV2 {
    /// `keyId`.
    pub key_id: Uuid,
    /// X25519 secret scalar (32 bytes).
    pub dh_secret_key: Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>,
    /// ML-KEM-768 decapsulation seed (`d ‖ z`, 64 bytes).
    pub ml_kem_seed: Zeroizing<[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]>,
}

impl core::fmt::Debug for FscpV2PreviewKeyPartsOwnedV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2PreviewKeyPartsOwnedV2")
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

/// Ids [`FscpV2DeviceMaterialV2::generate`] needs before it draws randomness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2DeviceMaterialSpecV2 {
    /// `userUuid` the device belongs to.
    pub user_uuid: Uuid,
    /// `deviceUuid` of this device.
    pub device_uuid: Uuid,
    /// `keyEpochId` this device signs for.
    pub key_epoch_id: Uuid,
    /// `signedPreKeyId`.
    pub signed_pre_key_id: Uuid,
    /// `preKeyId` values of the one-time pre-key pool (≤ 48, unique).
    pub one_time_pre_key_ids: Vec<Uuid>,
}

/// Failure of one v2 device-material operation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2DeviceMaterialError {
    /// A field has the wrong length or shape.
    #[error("FCS-2 device material: malformed `{0}`")]
    Malformed(&'static str),
    /// The one-time pre-key pool exceeds the §3.3 limit.
    #[error("FCS-2 device material: at most {max} one-time pre-keys are allowed")]
    TooManyOneTimePreKeys {
        /// Maximum accepted by the bundle (§3.3).
        max: usize,
    },
    /// Two one-time pre-keys share an id.
    #[error("FCS-2 device material: duplicate one-time pre-key id `{0}`")]
    DuplicateOneTimePreKeyId(Uuid),
    /// The same id is used by different pre-key roles.
    #[error("FCS-2 device material: pre-key id `{0}` is reused across roles")]
    PreKeyIdCollision(Uuid),
    /// The host CSPRNG failed.
    #[error("FCS-2 device material: host random source failed")]
    RandomSource,
    /// The hybrid signer refused (ML-DSA-65 failure).
    #[error("FCS-2 device material: signing failed: {0}")]
    Signing(String),
    /// The assembled pending bundle failed the kernel verifier.
    #[error(transparent)]
    DeviceBundle(#[from] DeviceIdentityError),
    /// The kernel refused to assemble or verify the active bundle.
    #[error(transparent)]
    Rotation(#[from] EpochRotationErrorV2),
}

/// Owned public halves of one one-time pre-key of [`FscpV2DeviceMaterialV2`].
///
/// [`FscpV2DeviceMaterialV2::one_time_pre_key_publics`] returns the pool in
/// pool order with the same values [`FscpV2DeviceMaterialV2::active_device_bundle`]
/// publishes, so a host can assemble [`RotationDevicePublicKeysV2`] for a fresh
/// device without reading a private field. The value carries nothing secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2OneTimePreKeyPublicV2 {
    /// `preKeyId`.
    pub pre_key_id: Uuid,
    /// `dhPublicKeyBase64Url` half, decoded.
    pub dh_public_key: [u8; X25519_PUBLIC_KEY_BYTES],
    /// `mlKemPublicKeyBase64Url` half, decoded.
    pub ml_kem_public_key: Vec<u8>,
}

/// Private halves of one v2 device for one key epoch.
///
/// Built by [`FscpV2DeviceMaterialV2::generate`] for a genesis device or by
/// [`FscpV2DeviceMaterialV2::from_parts`] when the material comes from a
/// backup, the web client or a test. The type is deliberately not `Clone`:
/// signing material has exactly one owner.
pub struct FscpV2DeviceMaterialV2 {
    user_uuid: Uuid,
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    signed_pre_key_id: Uuid,
    identity_dh_secret_key: X25519SecretKey,
    signing_ed25519: Ed25519Keypair,
    signing_ml_dsa: ml_dsa::SigningKey<ml_dsa::MlDsa65>,
    signed_pre_key_dh_secret_key: X25519SecretKey,
    signed_pre_key_ml_kem: MlKem768DecapsulationKey,
    one_time_pre_keys: Vec<PreKeyMaterialV2>,
    account_identity_ed25519: Ed25519Keypair,
    account_identity_ml_dsa: ml_dsa::SigningKey<ml_dsa::MlDsa65>,
    preview_key: Option<PreKeyMaterialV2>,
}

impl FscpV2DeviceMaterialV2 {
    /// Generate a fresh device: every private half comes from `random`, and the
    /// one-time pre-keys use exactly the ids in `spec`.
    ///
    /// # Errors
    ///
    /// [`FscpV2DeviceMaterialError::RandomSource`] when the host CSPRNG fails,
    /// and the id/count errors of [`FscpV2DeviceMaterialV2::from_parts`].
    pub fn generate<R>(
        random: &mut R,
        spec: &FscpV2DeviceMaterialSpecV2,
    ) -> Result<Self, FscpV2DeviceMaterialError>
    where
        R: SecureRandom + ?Sized,
    {
        // Validate the pool before any key generation: a hostile spec must not burn CSPRNG and
        // CPU on a pool the contract refuses anyway.
        validate_pre_key_ids(spec.signed_pre_key_id, None, &spec.one_time_pre_key_ids)?;
        let identity_dh_secret_key = generate_x25519(random)?;
        let signing_ed25519 = Ed25519Keypair::generate(random)
            .map_err(|_| FscpV2DeviceMaterialError::RandomSource)?;
        let signing_ml_dsa = generate_ml_dsa(random)?;
        let signed_pre_key_dh_secret_key = generate_x25519(random)?;
        let signed_pre_key_ml_kem = MlKem768DecapsulationKey::generate(random)
            .map_err(|_| FscpV2DeviceMaterialError::RandomSource)?;
        let mut one_time_pre_keys = Vec::with_capacity(spec.one_time_pre_key_ids.len());
        for pre_key_id in &spec.one_time_pre_key_ids {
            one_time_pre_keys.push((
                *pre_key_id,
                generate_x25519(random)?,
                MlKem768DecapsulationKey::generate(random)
                    .map_err(|_| FscpV2DeviceMaterialError::RandomSource)?,
            ));
        }
        let account_identity_ed25519 = Ed25519Keypair::generate(random)
            .map_err(|_| FscpV2DeviceMaterialError::RandomSource)?;
        let account_identity_ml_dsa = generate_ml_dsa(random)?;
        OwnedParts {
            user_uuid: spec.user_uuid,
            device_uuid: spec.device_uuid,
            key_epoch_id: spec.key_epoch_id,
            signed_pre_key_id: spec.signed_pre_key_id,
            identity_dh_secret_key,
            signing_ed25519,
            signing_ml_dsa,
            signed_pre_key_dh_secret_key,
            signed_pre_key_ml_kem,
            one_time_pre_keys,
            account_identity_ed25519,
            account_identity_ml_dsa,
            preview_key: None,
        }
        .finish()
    }

    /// Import existing material from raw private bytes.
    ///
    /// This is the backup/web/test path: every key length and every pre-key id
    /// is validated before the material exists, and no input is ever
    /// `unwrap`ped.
    ///
    /// # Errors
    ///
    /// [`FscpV2DeviceMaterialError::Malformed`] for a wrong key length,
    /// [`FscpV2DeviceMaterialError::TooManyOneTimePreKeys`],
    /// [`FscpV2DeviceMaterialError::DuplicateOneTimePreKeyId`] or
    /// [`FscpV2DeviceMaterialError::PreKeyIdCollision`] for a bad pool.
    pub fn from_parts(
        parts: FscpV2DeviceMaterialPartsV2<'_>,
    ) -> Result<Self, FscpV2DeviceMaterialError> {
        let preview_key = match parts.preview_key {
            None => None,
            Some(preview) => Some((
                preview.key_id,
                x25519_secret(preview.dh_secret_key, "previewKey.dhSecretKey")?,
                ml_kem_decapsulation(preview.ml_kem_seed, "previewKey.mlKemSeed")?,
            )),
        };
        let mut one_time_pre_keys = Vec::with_capacity(parts.one_time_pre_keys.len());
        for entry in parts.one_time_pre_keys {
            one_time_pre_keys.push((
                entry.pre_key_id,
                x25519_secret(entry.dh_secret_key, "oneTimePreKeys.dhSecretKey")?,
                ml_kem_decapsulation(entry.ml_kem_seed, "oneTimePreKeys.mlKemSeed")?,
            ));
        }
        OwnedParts {
            user_uuid: parts.user_uuid,
            device_uuid: parts.device_uuid,
            key_epoch_id: parts.key_epoch_id,
            signed_pre_key_id: parts.signed_pre_key_id,
            identity_dh_secret_key: x25519_secret(
                parts.identity_dh_secret_key,
                "identityDhSecretKey",
            )?,
            signing_ed25519: ed25519_keypair(
                parts.signing_ed25519_secret_key,
                "signingEd25519SecretKey",
            )?,
            signing_ml_dsa: ml_dsa_signing_key(parts.signing_ml_dsa_65_seed, "signingMlDsa65Seed")?,
            signed_pre_key_dh_secret_key: x25519_secret(
                parts.signed_pre_key_dh_secret_key,
                "signedPreKeyDhSecretKey",
            )?,
            signed_pre_key_ml_kem: ml_kem_decapsulation(
                parts.signed_pre_key_ml_kem_seed,
                "signedPreKeyMlKemSeed",
            )?,
            one_time_pre_keys,
            account_identity_ed25519: ed25519_keypair(
                parts.account_identity_ed25519_secret_key,
                "accountIdentityEd25519SecretKey",
            )?,
            account_identity_ml_dsa: ml_dsa_signing_key(
                parts.account_identity_ml_dsa_65_seed,
                "accountIdentityMlDsa65Seed",
            )?,
            preview_key,
        }
        .finish()
    }

    /// Export every private half as owned, zeroizing bytes.
    ///
    /// The durable web path (`FCS2-5a`) seals the result with the platform
    /// keystore (sealed IndexedDB vault, key backup) and rebuilds the material
    /// with [`Self::from_owned_parts`]. This is the only way private halves
    /// leave the material, and it is deliberately bulk rather than per-key: no
    /// getter exposes a single half. Never log or print the result, and never
    /// return it across the JS boundary.
    ///
    /// Ed25519 halves are exported as the canonical 32-byte seed (the 64-byte
    /// libsodium `seed ‖ public` secret key is never produced here), ML-DSA-65
    /// as the 32-byte FIPS 204 `ξ` seed, and ML-KEM-768 as the 64-byte FIPS 203
    /// `d ‖ z` seed, so the export equals what [`Self::from_parts`] accepts.
    #[must_use]
    pub fn export_parts(&self) -> FscpV2DeviceMaterialPartsOwnedV2 {
        FscpV2DeviceMaterialPartsOwnedV2 {
            user_uuid: self.user_uuid,
            device_uuid: self.device_uuid,
            key_epoch_id: self.key_epoch_id,
            signed_pre_key_id: self.signed_pre_key_id,
            identity_dh_secret_key: Zeroizing::new(*self.identity_dh_secret_key.as_bytes()),
            signing_ed25519_secret_key: ed25519_seed(&self.signing_ed25519),
            signing_ml_dsa_65_seed: ml_dsa_seed(&self.signing_ml_dsa),
            signed_pre_key_dh_secret_key: Zeroizing::new(
                *self.signed_pre_key_dh_secret_key.as_bytes(),
            ),
            signed_pre_key_ml_kem_seed: Zeroizing::new(*self.signed_pre_key_ml_kem.as_seed_bytes()),
            one_time_pre_keys: self
                .one_time_pre_keys
                .iter()
                .map(|(pre_key_id, dh, ml_kem)| FscpV2OneTimePreKeyPartsOwnedV2 {
                    pre_key_id: *pre_key_id,
                    dh_secret_key: Zeroizing::new(*dh.as_bytes()),
                    ml_kem_seed: Zeroizing::new(*ml_kem.as_seed_bytes()),
                })
                .collect(),
            account_identity_ed25519_secret_key: ed25519_seed(&self.account_identity_ed25519),
            account_identity_ml_dsa_65_seed: ml_dsa_seed(&self.account_identity_ml_dsa),
            preview_key: self.preview_key.as_ref().map(|(key_id, dh, ml_kem)| {
                FscpV2PreviewKeyPartsOwnedV2 {
                    key_id: *key_id,
                    dh_secret_key: Zeroizing::new(*dh.as_bytes()),
                    ml_kem_seed: Zeroizing::new(*ml_kem.as_seed_bytes()),
                }
            }),
        }
    }

    /// Rebuild material from an [`Self::export_parts`] value.
    ///
    /// Every secret is handed to [`Self::from_parts`] as a borrow, so the id and
    /// pool rules are exactly those of a backup import: a duplicated one-time
    /// pre-key id, a role collision or an over-full pool fails with the same
    /// typed error, and nothing is copied twice. Length errors cannot surface
    /// on this path — the owned fields are fixed-size arrays.
    ///
    /// # Errors
    ///
    /// [`FscpV2DeviceMaterialError::TooManyOneTimePreKeys`],
    /// [`FscpV2DeviceMaterialError::DuplicateOneTimePreKeyId`] or
    /// [`FscpV2DeviceMaterialError::PreKeyIdCollision`] for a bad pool.
    pub fn from_owned_parts(
        parts: FscpV2DeviceMaterialPartsOwnedV2,
    ) -> Result<Self, FscpV2DeviceMaterialError> {
        let one_time_pre_keys: Vec<FscpV2OneTimePreKeyPartsV2<'_>> = parts
            .one_time_pre_keys
            .iter()
            .map(|entry| FscpV2OneTimePreKeyPartsV2 {
                pre_key_id: entry.pre_key_id,
                dh_secret_key: &entry.dh_secret_key[..],
                ml_kem_seed: &entry.ml_kem_seed[..],
            })
            .collect();
        let preview_key = parts
            .preview_key
            .as_ref()
            .map(|preview| FscpV2PreviewKeyPartsV2 {
                key_id: preview.key_id,
                dh_secret_key: &preview.dh_secret_key[..],
                ml_kem_seed: &preview.ml_kem_seed[..],
            });
        Self::from_parts(FscpV2DeviceMaterialPartsV2 {
            user_uuid: parts.user_uuid,
            device_uuid: parts.device_uuid,
            key_epoch_id: parts.key_epoch_id,
            signed_pre_key_id: parts.signed_pre_key_id,
            identity_dh_secret_key: &parts.identity_dh_secret_key[..],
            signing_ed25519_secret_key: &parts.signing_ed25519_secret_key[..],
            signing_ml_dsa_65_seed: &parts.signing_ml_dsa_65_seed[..],
            signed_pre_key_dh_secret_key: &parts.signed_pre_key_dh_secret_key[..],
            signed_pre_key_ml_kem_seed: &parts.signed_pre_key_ml_kem_seed[..],
            one_time_pre_keys: &one_time_pre_keys,
            account_identity_ed25519_secret_key: &parts.account_identity_ed25519_secret_key[..],
            account_identity_ml_dsa_65_seed: &parts.account_identity_ml_dsa_65_seed[..],
            preview_key,
        })
    }

    /// `userUuid`.
    #[must_use]
    pub fn user_uuid(&self) -> Uuid {
        self.user_uuid
    }

    /// `deviceUuid`.
    #[must_use]
    pub fn device_uuid(&self) -> Uuid {
        self.device_uuid
    }

    /// `keyEpochId`.
    #[must_use]
    pub fn key_epoch_id(&self) -> Uuid {
        self.key_epoch_id
    }

    /// `signedPreKeyId`.
    #[must_use]
    pub fn signed_pre_key_id(&self) -> Uuid {
        self.signed_pre_key_id
    }

    /// Number of one-time pre-keys in the pool.
    #[must_use]
    pub fn one_time_pre_key_count(&self) -> usize {
        self.one_time_pre_keys.len()
    }

    /// Public halves of the one-time pre-key pool, in pool order.
    ///
    /// The values match `oneTimePreKeys` in [`Self::active_device_bundle`], so a
    /// host can assemble [`RotationDevicePublicKeysV2`] for a fresh device
    /// without reading a private half.
    #[must_use]
    pub fn one_time_pre_key_publics(&self) -> Vec<FscpV2OneTimePreKeyPublicV2> {
        self.one_time_pre_keys
            .iter()
            .map(|(pre_key_id, dh, ml_kem)| FscpV2OneTimePreKeyPublicV2 {
                pre_key_id: *pre_key_id,
                dh_public_key: *dh.public_key().as_bytes(),
                ml_kem_public_key: ml_kem.encapsulation_key().to_bytes().to_vec(),
            })
            .collect()
    }

    /// Whether this device publishes a preview key.
    #[must_use]
    pub fn has_preview_key(&self) -> bool {
        self.preview_key.is_some()
    }

    /// `deviceKeyId` derived by the kernel's UUIDv5 rule (§3.2).
    #[must_use]
    pub fn device_key_id(&self) -> Uuid {
        device_key_id_v2(&self.user_uuid, &self.device_uuid, &self.key_epoch_id)
    }

    /// Account identity public halves: Ed25519 and ML-DSA-65.
    #[must_use]
    pub fn account_identity_public(&self) -> ([u8; ED25519_PUBLIC_KEY_BYTES], Vec<u8>) {
        let ed25519 = self.account_identity_ed25519.public_key();
        let ml_dsa = self.account_identity_ml_dsa.verifying_key().encode();
        (*ed25519.as_bytes(), ml_dsa.as_slice().to_vec())
    }

    /// `identityDhPublicKeyBase64Url` half, decoded.
    #[must_use]
    pub fn identity_dh_public_key(&self) -> X25519PublicKey {
        self.identity_dh_secret_key.public_key()
    }

    /// `signingEd25519PublicKeyBase64Url` half, decoded.
    #[must_use]
    pub fn signing_ed25519_public_key(&self) -> [u8; ED25519_PUBLIC_KEY_BYTES] {
        *self.signing_ed25519.public_key().as_bytes()
    }

    /// `signingMlDsa65PublicKeyBase64Url` half, decoded.
    #[must_use]
    pub fn signing_ml_dsa_65_public_key(&self) -> Vec<u8> {
        self.signing_ml_dsa
            .verifying_key()
            .encode()
            .as_slice()
            .to_vec()
    }

    /// `signedPreKeyDhPublicKeyBase64Url` half, decoded.
    #[must_use]
    pub fn signed_pre_key_dh_public_key(&self) -> X25519PublicKey {
        self.signed_pre_key_dh_secret_key.public_key()
    }

    /// `signedPreKeyMlKemPublicKeyBase64Url` half.
    #[must_use]
    pub fn signed_pre_key_ml_kem_public_key(&self) -> MlKem768EncapsulationKey {
        self.signed_pre_key_ml_kem.encapsulation_key()
    }

    /// Borrow the D2D target unwrap keys without exposing a private half.
    ///
    /// Crate-internal only: [`crate::v2_d2d`] hands the borrow straight to the
    /// kernel's opener, so callers of the orchestration cannot read or copy the
    /// identity DH secret or the signed pre-key ML-KEM secret.
    pub(crate) fn d2d_target_private_keys_v2(&self) -> D2dTargetPrivateKeysV2<'_> {
        D2dTargetPrivateKeysV2 {
            identity_dh_secret: &self.identity_dh_secret_key,
            signed_pre_key_ml_kem: &self.signed_pre_key_ml_kem,
        }
    }

    /// Rebuild this device with the recovered epoch's account identity keys.
    ///
    /// Device signing, identity-DH and pre-key halves stay exactly as stored;
    /// only the account identity halves are replaced. The recovered halves must
    /// be canonical 32-byte seeds whose derived public halves equal the expected
    /// ones (fail closed otherwise). The returned value owns the new private
    /// halves; no seed is copied into an error or `Debug` output.
    ///
    /// # Errors
    ///
    /// [`FscpV2DeviceMaterialError::Malformed`] when a recovered seed has the
    /// wrong length or derives a different public half, and the pre-key pool
    /// errors of [`Self::from_owned_parts`].
    pub fn with_recovered_account_identity(
        &self,
        ed25519_private_key: &[u8],
        ml_dsa_65_private_key: &[u8],
        ed25519_public_key: &[u8],
        ml_dsa_65_public_key: &[u8],
    ) -> Result<Self, FscpV2DeviceMaterialError> {
        let (ed25519_seed, ml_dsa_65_seed) = validated_account_identity_seeds(
            ed25519_private_key,
            ml_dsa_65_private_key,
            ed25519_public_key,
            ml_dsa_65_public_key,
        )?;
        let mut parts = self.export_parts();
        parts.account_identity_ed25519_secret_key = ed25519_seed;
        parts.account_identity_ml_dsa_65_seed = ml_dsa_65_seed;
        Self::from_owned_parts(parts)
    }

    /// Assemble and verify the §3.2 pending `UserDeviceKey`.
    ///
    /// The signature covers `DEVICE_KEY_BUNDLE_DOMAIN | canonical_json(bundle
    /// without deviceSignature)` with the device signing keys. The result
    /// passes [`PendingDeviceBundleV2::verify`]; the function runs that verifier
    /// itself so a canonicalisation slip cannot leave the module.
    ///
    /// # Errors
    ///
    /// [`FscpV2DeviceMaterialError::Signing`] when ML-DSA-65 refuses, and
    /// [`FscpV2DeviceMaterialError::DeviceBundle`] when the kernel rejects the
    /// assembled bundle.
    pub fn pending_device_bundle(&self) -> Result<Value, FscpV2DeviceMaterialError> {
        let mut bundle = self.unsigned_pending_bundle();
        let canonical = canonical_json_v2_bytes(&bundle)
            .map_err(|_| FscpV2DeviceMaterialError::Malformed("bundle"))?;
        let preimage = domain_preimage(DEVICE_KEY_BUNDLE_DOMAIN, &canonical);
        let (ed25519_signature, ml_dsa_65_signature) =
            sign_hybrid(&self.signing_ed25519, &self.signing_ml_dsa, &preimage)
                .map_err(FscpV2DeviceMaterialError::Signing)?;
        bundle
            .as_object_mut()
            .ok_or(FscpV2DeviceMaterialError::Malformed("bundle"))?
            .insert(
                "deviceSignature".to_owned(),
                json!({
                    "ed25519Base64Url": encode_base64url_v2(&ed25519_signature),
                    "mlDsa65Base64Url": encode_base64url_v2(&ml_dsa_65_signature),
                }),
            );
        PendingDeviceBundleV2::verify(&bundle)?;
        Ok(bundle)
    }

    /// Assemble and sign a §3.2 active `UserDeviceKey` over `one_time_pre_keys`.
    ///
    /// The public halves of the identity, signing, signed pre-key and preview key
    /// come from this material; the caller supplies the published pool — the full
    /// slice for [`Self::active_device_bundle`], an empty slice for the §3.3
    /// envelope copy in [`Self::envelope_device_bundle`]. Both hybrid signatures
    /// are produced through [`build_rotation_device_bundle_v2`], so the device
    /// half uses `DEVICE_KEY_BUNDLE_DOMAIN` and the account half uses
    /// `ACCOUNT_DEVICE_BINDING_DOMAIN`; that builder runs the kernel verifier
    /// before returning, so a canonicalisation or signature slip cannot leave the
    /// module.
    ///
    /// # Errors
    ///
    /// [`FscpV2DeviceMaterialError::Rotation`] when the kernel rejects the
    /// assembly or either signature.
    fn signed_device_bundle(
        &self,
        one_time_pre_keys: &[RotationOneTimePreKeyV2<'_>],
    ) -> Result<Value, FscpV2DeviceMaterialError> {
        let (identity_ed25519, identity_ml_dsa) = self.account_identity_public();
        let identity_dh = self.identity_dh_secret_key.public_key();
        let signing_ed25519 = self.signing_ed25519.public_key();
        let signing_ml_dsa = self.signing_ml_dsa.verifying_key().encode();
        let signing_ml_dsa = signing_ml_dsa.as_slice().to_vec();
        let signed_pre_key_dh = self.signed_pre_key_dh_secret_key.public_key();
        let signed_pre_key_ml_kem = self.signed_pre_key_ml_kem.encapsulation_key();
        let signed_pre_key_ml_kem = signed_pre_key_ml_kem.to_bytes();

        let preview_key_public =
            self.preview_key
                .as_ref()
                .map(|(key_id, dh, ml_kem)| PreviewKeyPublicV2 {
                    key_id: *key_id,
                    dh_public_key: *dh.public_key().as_bytes(),
                    ml_kem_public_key: ml_kem.encapsulation_key().to_bytes(),
                });
        let preview_key = preview_key_public.as_ref().map(|key| RotationPreviewKeyV2 {
            key_id: key.key_id,
            dh_public_key: &key.dh_public_key,
            ml_kem_public_key: &key.ml_kem_public_key,
        });

        let device = RotationDevicePublicKeysV2 {
            device_uuid: self.device_uuid,
            identity_dh_public_key: identity_dh.as_bytes(),
            signing_ed25519_public_key: signing_ed25519.as_bytes(),
            signing_ml_dsa_65_public_key: &signing_ml_dsa,
            signed_pre_key_id: self.signed_pre_key_id,
            signed_pre_key_dh_public_key: signed_pre_key_dh.as_bytes(),
            signed_pre_key_ml_kem_public_key: &signed_pre_key_ml_kem,
            one_time_pre_keys,
            preview_key,
        };
        build_rotation_device_bundle_v2(
            self.user_uuid,
            self.key_epoch_id,
            &identity_ed25519,
            &identity_ml_dsa,
            &device,
            self,
        )
        .map_err(FscpV2DeviceMaterialError::from)
    }

    /// Assemble the published §3.2 active `UserDeviceKey` over the full pre-key pool.
    ///
    /// The bundle carries this material's whole `oneTimePreKeys` pool and is signed
    /// through [`Self::signed_device_bundle`]; the kernel verifies the result before
    /// it is returned. `bundleRevision` stays `1` (§3.4). This is the published
    /// form; a wire carries the §3.3 envelope copy from
    /// [`Self::envelope_device_bundle`].
    ///
    /// # Errors
    ///
    /// [`FscpV2DeviceMaterialError::Rotation`] when the kernel rejects the
    /// assembly or either signature.
    pub fn active_device_bundle(&self) -> Result<Value, FscpV2DeviceMaterialError> {
        let one_time_pre_keys_public = self.one_time_pre_key_publics();
        let one_time_pre_keys: Vec<RotationOneTimePreKeyV2<'_>> = one_time_pre_keys_public
            .iter()
            .map(|key| RotationOneTimePreKeyV2 {
                pre_key_id: key.pre_key_id,
                dh_public_key: &key.dh_public_key,
                ml_kem_public_key: &key.ml_kem_public_key,
            })
            .collect();
        self.signed_device_bundle(&one_time_pre_keys)
    }

    /// Assemble the §3.3 envelope copy of the active `UserDeviceKey`.
    ///
    /// The envelope copy carries an empty `oneTimePreKeys` pool (§3.3/§6.1) and
    /// re-signs both halves over that copy, so it passes
    /// [`ActiveDeviceBundleV2::verify`] while still matching the published bundle
    /// by security fields (§6.5). A send that opens a PQXDH handshake assigns it
    /// to the envelope's `senderDeviceKeyBundle`.
    ///
    /// # Errors
    ///
    /// [`FscpV2DeviceMaterialError::Rotation`] when the kernel rejects the
    /// assembly or either signature.
    pub fn envelope_device_bundle(&self) -> Result<Value, FscpV2DeviceMaterialError> {
        self.signed_device_bundle(&[])
    }

    fn unsigned_pending_bundle(&self) -> Value {
        let identity_dh = self.identity_dh_secret_key.public_key();
        let signing_ed25519 = self.signing_ed25519.public_key();
        let signing_ml_dsa = self.signing_ml_dsa.verifying_key().encode();
        let signed_pre_key_dh = self.signed_pre_key_dh_secret_key.public_key();
        let signed_pre_key_ml_kem = self.signed_pre_key_ml_kem.encapsulation_key();
        let one_time_pre_keys: Vec<Value> = self
            .one_time_pre_keys
            .iter()
            .map(|(pre_key_id, dh, ml_kem)| {
                json!({
                    "preKeyId": pre_key_id.to_string(),
                    "dhPublicKeyBase64Url": encode_base64url_v2(dh.public_key().as_bytes()),
                    "mlKemPublicKeyBase64Url":
                        encode_base64url_v2(&ml_kem.encapsulation_key().to_bytes()),
                })
            })
            .collect();
        let preview_key = match &self.preview_key {
            None => Value::Null,
            Some((key_id, dh, ml_kem)) => json!({
                "keyId": key_id.to_string(),
                "dhPublicKeyBase64Url": encode_base64url_v2(dh.public_key().as_bytes()),
                "mlKemPublicKeyBase64Url":
                    encode_base64url_v2(&ml_kem.encapsulation_key().to_bytes()),
            }),
        };
        json!({
            "version": 2,
            "bundleRevision": 1,
            "deviceKeyId": self.device_key_id().to_string(),
            "userUuid": self.user_uuid.to_string(),
            "deviceUuid": self.device_uuid.to_string(),
            "keyEpochId": self.key_epoch_id.to_string(),
            "identityDhPublicKeyBase64Url": encode_base64url_v2(identity_dh.as_bytes()),
            "signingEd25519PublicKeyBase64Url":
                encode_base64url_v2(signing_ed25519.as_bytes()),
            "signingMlDsa65PublicKeyBase64Url":
                encode_base64url_v2(signing_ml_dsa.as_slice()),
            "signedPreKeyId": self.signed_pre_key_id.to_string(),
            "signedPreKeyDhPublicKeyBase64Url":
                encode_base64url_v2(signed_pre_key_dh.as_bytes()),
            "signedPreKeyMlKemPublicKeyBase64Url":
                encode_base64url_v2(&signed_pre_key_ml_kem.to_bytes()),
            "oneTimePreKeys": one_time_pre_keys,
            "previewKey": preview_key,
        })
    }
}

// ---------------------------------------------------------------------------
// Directed session establishment (FCS2-5b)
// ---------------------------------------------------------------------------

/// Failure of one directed-session establishment on device material.
///
/// Carries ids and the kernel's own typed failures only; no variant can print
/// a private key half.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2MaterialSessionError<E: std::error::Error + 'static> {
    /// The handshake names a one-time pre-key the local pool does not hold.
    #[error("FCS-2 device material: one-time pre-key `{pre_key_id}` is not in the pool")]
    MissingOneTimePreKey {
        /// `preKeyId` named by the handshake.
        pre_key_id: String,
    },
    /// The kernel refused to establish or persist the session.
    #[error(transparent)]
    Session(#[from] FscpV2SessionError<E>),
}

impl FscpV2DeviceMaterialV2 {
    /// Establish the initiator side of a directed session against `recipient`
    /// and persist it without exposing this device's private halves.
    ///
    /// The sender ids and the identity DH secret come from this material, the
    /// verified `recipient` bundle supplies the public PQXDH side, and the
    /// kernel in [`crate::v2`] owns derivation and persistence. A derived
    /// `sessionId` that is already stored is never overwritten, so a live
    /// ratchet cannot be reset by a repeated establishment.
    ///
    /// # Errors
    ///
    /// [`FscpV2MaterialSessionError::Session`] wrapping the kernel failure:
    /// [`FscpV2SessionError::EmptyOwner`] for an empty owner id,
    /// [`FscpV2SessionError::Pqxdh`] when the bundle publishes no selected
    /// one-time pre-key, [`FscpV2SessionError::Crypto`] when the host CSPRNG
    /// fails, [`FscpV2SessionError::SessionAlreadyExists`] when the derived
    /// session is already stored, and the store/session errors of the kernel.
    pub async fn establish_outbound_session<S, R>(
        &self,
        store: &mut S,
        rng: &mut R,
        owner_user_uuid: &str,
        recipient: &ActiveDeviceBundleV2,
        recipient_one_time_pre_key_id: Option<&str>,
    ) -> Result<
        FscpV2EstablishedOutboundSessionV2,
        FscpV2MaterialSessionError<<S as FscpV2SessionStore>::Error>,
    >
    where
        S: FscpV2SessionStore,
        R: SecureRandom + ?Sized,
    {
        let input = FscpV2OutboundSessionInputV2 {
            owner_user_uuid,
            sender_user_uuid: self.user_uuid,
            sender_device_uuid: self.device_uuid,
            sender_key_epoch_id: self.key_epoch_id,
            recipient,
            recipient_one_time_pre_key_id,
            initiator_identity_dh_secret_key: &self.identity_dh_secret_key,
        };
        establish_outbound_session_v2(store, rng, &input)
            .await
            .map_err(FscpV2MaterialSessionError::Session)
    }

    /// Establish the responder side from a received `handshake` and persist it
    /// without exposing this device's private halves.
    ///
    /// The one-time pre-key private halves are selected from this material's
    /// pool by `handshake.recipient_one_time_pre_key_id`; a named but absent
    /// key is refused before any store access. `HandshakeInputV2` carries no
    /// session id, so the wire `sessionIdBase64Url` travels separately in
    /// `received_session_id`; the kernel compares it with the transcript.
    ///
    /// # Errors
    ///
    /// [`FscpV2MaterialSessionError::MissingOneTimePreKey`] when the handshake
    /// names a one-time pre-key that is not in this material's pool, and
    /// [`FscpV2MaterialSessionError::Session`] wrapping the kernel failure:
    /// [`FscpV2SessionError::EmptyOwner`] for an empty owner id,
    /// [`FscpV2SessionError::Pqxdh`] when the handshake names another device or
    /// pre-key or the transcript disagrees, [`FscpV2SessionError::Crypto`] for a
    /// malformed ML-KEM ciphertext, and the store/session errors of the kernel.
    // The flat scalars mirror the frozen `FscpV2InboundSessionInputV2`; hosts
    // pass decoded wire values and a bag type would only rename the fields.
    #[allow(clippy::too_many_arguments)]
    pub async fn establish_inbound_session<S>(
        &self,
        store: &mut S,
        owner_user_uuid: &str,
        sender_user_uuid: Uuid,
        sender_device_uuid: Uuid,
        sender_key_epoch_id: Uuid,
        sender_identity_dh_public_key: X25519PublicKey,
        handshake: &HandshakeInputV2,
        received_session_id: &str,
        initiator_ratchet_dh_public_key: X25519PublicKey,
    ) -> Result<
        FscpV2EstablishedInboundSessionV2,
        FscpV2MaterialSessionError<<S as FscpV2SessionStore>::Error>,
    >
    where
        S: FscpV2SessionStore,
    {
        let signed_pre_key_id = self.signed_pre_key_id.to_string();
        let handshake_recipient_device_key_id = handshake.recipient_device_key_id.to_string();
        let handshake_signed_pre_key_id = handshake.recipient_signed_pre_key_id.to_string();
        let mut handshake_one_time_pre_key_id = None;
        let mut one_time_pre_key_halves = None;
        if let Some(pre_key_id) = handshake.recipient_one_time_pre_key_id {
            let (_, dh_secret_key, ml_kem_secret_key) = self
                .one_time_pre_keys
                .iter()
                .find(|(stored_id, _, _)| *stored_id == pre_key_id)
                .ok_or_else(|| FscpV2MaterialSessionError::MissingOneTimePreKey {
                    pre_key_id: pre_key_id.to_string(),
                })?;
            handshake_one_time_pre_key_id = Some(pre_key_id.to_string());
            one_time_pre_key_halves = Some((dh_secret_key, ml_kem_secret_key));
        }
        let one_time_pre_key = match (
            handshake_one_time_pre_key_id.as_deref(),
            one_time_pre_key_halves,
        ) {
            (Some(pre_key_id), Some((dh_secret_key, ml_kem_secret_key))) => {
                Some(ResponderOneTimePreKey {
                    pre_key_id,
                    dh_secret_key,
                    ml_kem_secret_key,
                })
            }
            _ => None,
        };
        let ml_kem_ciphertext = MlKem768Ciphertext::from_bytes(&handshake.ml_kem_ciphertext)
            .map_err(|error| {
                FscpV2MaterialSessionError::Session(FscpV2SessionError::Crypto(error))
            })?;

        let input = FscpV2InboundSessionInputV2 {
            owner_user_uuid,
            recipient_user_uuid: self.user_uuid,
            recipient_device_uuid: self.device_uuid,
            recipient_key_epoch_id: self.key_epoch_id,
            recipient_device_key_id: self.device_key_id(),
            signed_pre_key_id: &signed_pre_key_id,
            one_time_pre_key,
            identity_dh_secret_key: &self.identity_dh_secret_key,
            signed_pre_key_dh_secret_key: &self.signed_pre_key_dh_secret_key,
            signed_pre_key_ml_kem_secret_key: &self.signed_pre_key_ml_kem,
            sender_user_uuid,
            sender_device_uuid,
            sender_key_epoch_id,
            sender_identity_dh_public_key,
            initiator_ephemeral_public_key: handshake.ephemeral_public_key,
            handshake_recipient_device_key_id: &handshake_recipient_device_key_id,
            handshake_signed_pre_key_id: &handshake_signed_pre_key_id,
            handshake_one_time_pre_key_id: handshake_one_time_pre_key_id.as_deref(),
            initiator_ratchet_dh_public_key,
            received_session_id,
            ml_kem_ciphertext: &ml_kem_ciphertext,
        };
        establish_inbound_session_v2(store, &input)
            .await
            .map_err(FscpV2MaterialSessionError::Session)
    }
}

impl core::fmt::Debug for FscpV2DeviceMaterialV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2DeviceMaterialV2")
            .field("user_uuid", &self.user_uuid)
            .field("device_uuid", &self.device_uuid)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("signed_pre_key_id", &self.signed_pre_key_id)
            .field("one_time_pre_key_count", &self.one_time_pre_keys.len())
            .field("has_preview_key", &self.preview_key.is_some())
            .finish_non_exhaustive()
    }
}

impl EnvelopeSignerV2 for FscpV2DeviceMaterialV2 {
    fn signing_public_key(&self) -> SenderSigningPublicKeyV2 {
        SenderSigningPublicKeyV2 {
            ed25519_public_key: self.signing_ed25519_public_key(),
            ml_dsa_65_public_key: self.signing_ml_dsa_65_public_key(),
        }
    }

    fn sign(&self, preimage: &[u8]) -> Result<SenderSignatureV2, String> {
        let (ed25519_signature, ml_dsa_65_signature) =
            sign_hybrid(&self.signing_ed25519, &self.signing_ml_dsa, preimage)?;
        Ok(SenderSignatureV2 {
            ed25519_signature,
            ml_dsa_65_signature,
        })
    }
}

impl EpochRotationSignerV2 for FscpV2DeviceMaterialV2 {
    fn sign_device_bundle(&self, preimage: &[u8]) -> Result<RotationSignatureHalvesV2, String> {
        signature_halves(&self.signing_ed25519, &self.signing_ml_dsa, preimage)
    }

    fn sign_account_binding(&self, preimage: &[u8]) -> Result<RotationSignatureHalvesV2, String> {
        signature_halves(
            &self.account_identity_ed25519,
            &self.account_identity_ml_dsa,
            preimage,
        )
    }
}

impl DeviceApproveSignerV2 for FscpV2DeviceMaterialV2 {
    fn sign_device_approve(&self, preimage: &str) -> Result<DeviceApproveHalvesV2, String> {
        let halves = signature_halves(
            &self.signing_ed25519,
            &self.signing_ml_dsa,
            preimage.as_bytes(),
        )?;
        Ok(DeviceApproveHalvesV2 {
            ed25519_base64_url: halves.ed25519_base64_url,
            ml_dsa65_base64_url: halves.ml_dsa65_base64_url,
        })
    }
}

/// Both signature halves of one device request proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRequestProofHalvesV2 {
    /// Ed25519 half (base64url).
    pub ed25519_base64_url: String,
    /// ML-DSA-65 half (base64url).
    pub ml_dsa65_base64_url: String,
}

impl FscpV2DeviceMaterialV2 {
    /// Sign the canonical per-request device proof with this device's signing keys.
    ///
    /// `nonce` must be exactly 16 random bytes; they are encoded canonically for the
    /// preimage. The returned halves leave the module; private keys never do.
    ///
    /// # Errors
    ///
    /// Returns a malformed-field error when `method`, `pathAndQuery`, `timestamp` or the
    /// nonce do not satisfy the preimage contract, or the ML-DSA-65 signing failure.
    pub fn sign_device_request_proof(
        &self,
        method: &str,
        path_and_query: &str,
        timestamp_unix_seconds: i64,
        nonce: &[u8],
    ) -> Result<DeviceRequestProofHalvesV2, String> {
        let nonce: [u8; DEVICE_REQUEST_PROOF_NONCE_BYTES_V2] = nonce
            .try_into()
            .map_err(|_| "FCS-2 device request proof: nonce must be 16 bytes".to_owned())?;
        let nonce_base64_url = encode_base64url_v2(&nonce);
        let preimage = device_request_proof_preimage_v2(&DeviceRequestProofFieldsV2 {
            method,
            path_and_query,
            timestamp_unix_seconds,
            nonce_base64_url: &nonce_base64_url,
        })
        .map_err(|error| error.to_string())?;
        let halves = signature_halves(
            &self.signing_ed25519,
            &self.signing_ml_dsa,
            preimage.as_bytes(),
        )?;
        Ok(DeviceRequestProofHalvesV2 {
            ed25519_base64_url: halves.ed25519_base64_url,
            ml_dsa65_base64_url: halves.ml_dsa65_base64_url,
        })
    }
}

impl D2dRecoverySignerV2 for FscpV2DeviceMaterialV2 {
    fn signing_public_key(&self) -> D2dSignatureHalvesV2 {
        D2dSignatureHalvesV2 {
            ed25519_base64_url: encode_base64url_v2(&self.signing_ed25519_public_key()),
            ml_dsa65_base64_url: encode_base64url_v2(&self.signing_ml_dsa_65_public_key()),
        }
    }

    fn sign_recovery_envelope(&self, preimage: &[u8]) -> Result<D2dSignatureHalvesV2, String> {
        let (ed25519_signature, ml_dsa_65_signature) =
            sign_hybrid(&self.signing_ed25519, &self.signing_ml_dsa, preimage)?;
        Ok(D2dSignatureHalvesV2 {
            ed25519_base64_url: encode_base64url_v2(&ed25519_signature),
            ml_dsa65_base64_url: encode_base64url_v2(&ml_dsa_65_signature),
        })
    }
}

/// Owned input of the private constructors; validates ids once and then moves
/// the keys into the material.
struct OwnedParts {
    user_uuid: Uuid,
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    signed_pre_key_id: Uuid,
    identity_dh_secret_key: X25519SecretKey,
    signing_ed25519: Ed25519Keypair,
    signing_ml_dsa: ml_dsa::SigningKey<ml_dsa::MlDsa65>,
    signed_pre_key_dh_secret_key: X25519SecretKey,
    signed_pre_key_ml_kem: MlKem768DecapsulationKey,
    one_time_pre_keys: Vec<PreKeyMaterialV2>,
    account_identity_ed25519: Ed25519Keypair,
    account_identity_ml_dsa: ml_dsa::SigningKey<ml_dsa::MlDsa65>,
    preview_key: Option<PreKeyMaterialV2>,
}

impl OwnedParts {
    fn finish(self) -> Result<FscpV2DeviceMaterialV2, FscpV2DeviceMaterialError> {
        let preview_key_id = self.preview_key.as_ref().map(|(key_id, _, _)| *key_id);
        let one_time_pre_key_ids: Vec<Uuid> = self
            .one_time_pre_keys
            .iter()
            .map(|(pre_key_id, _, _)| *pre_key_id)
            .collect();
        validate_pre_key_ids(
            self.signed_pre_key_id,
            preview_key_id,
            &one_time_pre_key_ids,
        )?;
        Ok(FscpV2DeviceMaterialV2 {
            user_uuid: self.user_uuid,
            device_uuid: self.device_uuid,
            key_epoch_id: self.key_epoch_id,
            signed_pre_key_id: self.signed_pre_key_id,
            identity_dh_secret_key: self.identity_dh_secret_key,
            signing_ed25519: self.signing_ed25519,
            signing_ml_dsa: self.signing_ml_dsa,
            signed_pre_key_dh_secret_key: self.signed_pre_key_dh_secret_key,
            signed_pre_key_ml_kem: self.signed_pre_key_ml_kem,
            one_time_pre_keys: self.one_time_pre_keys,
            account_identity_ed25519: self.account_identity_ed25519,
            account_identity_ml_dsa: self.account_identity_ml_dsa,
            preview_key: self.preview_key,
        })
    }
}

/// Public halves allocated while building the active bundle.
struct PreviewKeyPublicV2 {
    key_id: Uuid,
    dh_public_key: [u8; X25519_PUBLIC_KEY_BYTES],
    ml_kem_public_key: [u8; ML_KEM_768_ENCAPSULATION_KEY_BYTES],
}

fn validate_pre_key_ids(
    signed_pre_key_id: Uuid,
    preview_key_id: Option<Uuid>,
    one_time_pre_key_ids: &[Uuid],
) -> Result<(), FscpV2DeviceMaterialError> {
    if one_time_pre_key_ids.len() > FSCP_V2_MAX_ONE_TIME_PREKEYS {
        return Err(FscpV2DeviceMaterialError::TooManyOneTimePreKeys {
            max: FSCP_V2_MAX_ONE_TIME_PREKEYS,
        });
    }
    if preview_key_id == Some(signed_pre_key_id) {
        return Err(FscpV2DeviceMaterialError::PreKeyIdCollision(
            signed_pre_key_id,
        ));
    }
    let mut seen = BTreeSet::new();
    for pre_key_id in one_time_pre_key_ids {
        if !seen.insert(*pre_key_id) {
            return Err(FscpV2DeviceMaterialError::DuplicateOneTimePreKeyId(
                *pre_key_id,
            ));
        }
        if *pre_key_id == signed_pre_key_id || Some(*pre_key_id) == preview_key_id {
            return Err(FscpV2DeviceMaterialError::PreKeyIdCollision(*pre_key_id));
        }
    }
    Ok(())
}

fn generate_x25519<R>(random: &mut R) -> Result<X25519SecretKey, FscpV2DeviceMaterialError>
where
    R: SecureRandom + ?Sized,
{
    let bytes = random_bytes_v2::<X25519_SECRET_KEY_BYTES, R>(random)
        .map_err(|_| FscpV2DeviceMaterialError::RandomSource)?;
    Ok(X25519SecretKey::from_bytes(bytes))
}

fn generate_ml_dsa<R>(
    random: &mut R,
) -> Result<ml_dsa::SigningKey<ml_dsa::MlDsa65>, FscpV2DeviceMaterialError>
where
    R: SecureRandom + ?Sized,
{
    let seed = random_bytes_v2::<ML_DSA_65_SEED_BYTES, R>(random)
        .map_err(|_| FscpV2DeviceMaterialError::RandomSource)?;
    ml_dsa_signing_key(&seed, "signingMlDsa65Seed")
}

fn x25519_secret(
    bytes: &[u8],
    field: &'static str,
) -> Result<X25519SecretKey, FscpV2DeviceMaterialError> {
    X25519SecretKey::from_slice(bytes).map_err(|_| FscpV2DeviceMaterialError::Malformed(field))
}

fn ml_kem_decapsulation(
    seed: &[u8],
    field: &'static str,
) -> Result<MlKem768DecapsulationKey, FscpV2DeviceMaterialError> {
    MlKem768DecapsulationKey::from_seed_slice(seed)
        .map_err(|_| FscpV2DeviceMaterialError::Malformed(field))
}

fn ed25519_keypair(
    secret: &[u8],
    field: &'static str,
) -> Result<Ed25519Keypair, FscpV2DeviceMaterialError> {
    match secret.len() {
        ED25519_SEED_BYTES => Ed25519Keypair::from_seed_slice(secret)
            .map_err(|_| FscpV2DeviceMaterialError::Malformed(field)),
        ED25519_SECRET_KEY_BYTES => Ed25519Keypair::from_secret_key_slice(secret)
            .map_err(|_| FscpV2DeviceMaterialError::Malformed(field)),
        _ => Err(FscpV2DeviceMaterialError::Malformed(field)),
    }
}

fn ml_dsa_signing_key(
    seed: &[u8],
    field: &'static str,
) -> Result<ml_dsa::SigningKey<ml_dsa::MlDsa65>, FscpV2DeviceMaterialError> {
    let seed: [u8; ML_DSA_65_SEED_BYTES] = seed
        .try_into()
        .map_err(|_| FscpV2DeviceMaterialError::Malformed(field))?;
    let seed = Zeroizing::new(seed);
    Ok(ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(*seed)))
}

/// Verify recovered account-identity seed halves derive the expected public halves.
///
/// Recovered Ed25519 halves must be canonical 32-byte seeds and ML-DSA-65 halves
/// canonical 32-byte FIPS 204 `ξ` seeds; any other encoding fails closed with a
/// static field error instead of being guessed. No seed is returned or printed.
///
/// # Errors
///
/// [`FscpV2DeviceMaterialError::Malformed`] when a recovered seed has the wrong
/// length or derives a different public half.
pub fn verify_recovered_account_identity_v2(
    ed25519_private_key: &[u8],
    ml_dsa_65_private_key: &[u8],
    ed25519_public_key: &[u8],
    ml_dsa_65_public_key: &[u8],
) -> Result<(), FscpV2DeviceMaterialError> {
    let _ = validated_account_identity_seeds(
        ed25519_private_key,
        ml_dsa_65_private_key,
        ed25519_public_key,
        ml_dsa_65_public_key,
    )?;
    Ok(())
}

fn validated_account_identity_seeds(
    ed25519_private_key: &[u8],
    ml_dsa_65_private_key: &[u8],
    ed25519_public_key: &[u8],
    ml_dsa_65_public_key: &[u8],
) -> Result<RecoveredAccountIdentitySeedsV2, FscpV2DeviceMaterialError> {
    let ed25519_seed: [u8; ED25519_SEED_BYTES] = ed25519_private_key
        .try_into()
        .map_err(|_| FscpV2DeviceMaterialError::Malformed("accountIdentityEd25519PrivateKey"))?;
    let ed25519_seed = Zeroizing::new(ed25519_seed);
    let ed25519_keypair = Ed25519Keypair::from_seed_slice(&ed25519_seed[..])
        .map_err(|_| FscpV2DeviceMaterialError::Malformed("accountIdentityEd25519PrivateKey"))?;
    let expected_ed25519: [u8; ED25519_PUBLIC_KEY_BYTES] = ed25519_public_key
        .try_into()
        .map_err(|_| FscpV2DeviceMaterialError::Malformed("accountIdentityEd25519PublicKey"))?;
    if ed25519_keypair.public_key().as_bytes() != &expected_ed25519 {
        return Err(FscpV2DeviceMaterialError::Malformed(
            "accountIdentityEd25519PublicKey",
        ));
    }
    let ml_dsa_65_seed: [u8; ML_DSA_65_SEED_BYTES] = ml_dsa_65_private_key
        .try_into()
        .map_err(|_| FscpV2DeviceMaterialError::Malformed("accountIdentityMlDsa65PrivateKey"))?;
    let ml_dsa_65_seed = Zeroizing::new(ml_dsa_65_seed);
    let signing_key = ml_dsa_signing_key(&ml_dsa_65_seed[..], "accountIdentityMlDsa65PrivateKey")?;
    if signing_key.verifying_key().encode().as_slice() != ml_dsa_65_public_key {
        return Err(FscpV2DeviceMaterialError::Malformed(
            "accountIdentityMlDsa65PublicKey",
        ));
    }
    Ok((ed25519_seed, ml_dsa_65_seed))
}

/// Canonical 32-byte seed of an Ed25519 keypair (`seed ‖ public`, first half).
///
/// The libsodium secret key is copied byte by byte instead of sliced so no
/// unchecked length conversion can panic; the pair is fixed at 64/32 bytes.
fn ed25519_seed(keypair: &Ed25519Keypair) -> Zeroizing<[u8; ED25519_SEED_BYTES]> {
    let secret_key = keypair.secret_key_bytes();
    let mut seed = Zeroizing::new([0_u8; ED25519_SEED_BYTES]);
    for (dst, src) in seed.iter_mut().zip(secret_key.iter()) {
        *dst = *src;
    }
    seed
}

/// FIPS 204 `ξ` seed of an ML-DSA-65 signing key.
fn ml_dsa_seed(key: &ml_dsa::SigningKey<ml_dsa::MlDsa65>) -> Zeroizing<[u8; ML_DSA_65_SEED_BYTES]> {
    let mut seed = Zeroizing::new([0_u8; ML_DSA_65_SEED_BYTES]);
    for (dst, src) in seed.iter_mut().zip(key.as_seed().iter()) {
        *dst = *src;
    }
    seed
}

fn domain_preimage(domain: &str, canonical: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(domain.len() + 3 + canonical.len());
    preimage.extend_from_slice(domain.as_bytes());
    preimage.extend_from_slice(b" | ");
    preimage.extend_from_slice(canonical);
    preimage
}

fn sign_hybrid(
    ed25519: &Ed25519Keypair,
    ml_dsa: &ml_dsa::SigningKey<ml_dsa::MlDsa65>,
    preimage: &[u8],
) -> Result<([u8; ED25519_SIGNATURE_BYTES], Vec<u8>), String> {
    let ed25519_signature = ed25519.sign_detached(preimage);
    let ml_dsa_signature = ml_dsa::Signer::try_sign(ml_dsa, preimage)
        .map_err(|error| format!("ML-DSA-65 signing failed: {error}"))?;
    Ok((
        *ed25519_signature.as_bytes(),
        ml_dsa_signature.encode().as_slice().to_vec(),
    ))
}

fn signature_halves(
    ed25519: &Ed25519Keypair,
    ml_dsa: &ml_dsa::SigningKey<ml_dsa::MlDsa65>,
    preimage: &[u8],
) -> Result<RotationSignatureHalvesV2, String> {
    let (ed25519_signature, ml_dsa_65_signature) = sign_hybrid(ed25519, ml_dsa, preimage)?;
    Ok(RotationSignatureHalvesV2 {
        ed25519_base64_url: encode_base64url_v2(&ed25519_signature),
        ml_dsa65_base64_url: encode_base64url_v2(&ml_dsa_65_signature),
    })
}
