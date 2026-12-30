//! Versioned codec of the native FCS-2 store (`NativeV2Stores`).
//!
//! The document is the plaintext that the mobile host seals with an OS-keystore key before it
//! reaches durable storage. It mirrors the web `fscp.v2` payload for the fields the native store
//! owns: the v2 device material, directed sessions, replay rows, ratchet positions, outbox,
//! device records, host-sealed account identities, the pending rotation/bootstrap, applied
//! epochs, revision pin/watermark, session binding metadata and the pending D2D envelope.
//!
//! The process-local D54 sender identity anchors are deliberately absent: the store documents
//! them as a cache that is neither serialized nor exported (see `fscp_v2.rs`).
//!
//! Strict decoding: unknown fields, unsupported versions, wrong secret lengths, duplicate keys
//! and reordered `appliedEpochs`/`sessionMetadata` entries fail closed. Every document written by
//! this build embeds the normalized owner, so a document with or without device material is bound
//! to one account. No secret is ever logged; the document is returned in a [`Zeroizing`] buffer
//! and all private halves deserialize into [`Zeroizing`] buffers.

use flora_client_fscp::v2::{
    FSCP_V2_MAX_APPLIED_EPOCHS, FSCP_V2_MAX_DEVICE_RECORDS, FSCP_V2_MAX_OUTBOX_SENDS,
    FSCP_V2_MAX_RATCHET_POSITIONS, FSCP_V2_MAX_SEALED_IDENTITIES, FSCP_V2_MAX_SESSION_METADATA,
    FSCP_V2_MAX_STATE_BYTES, FSCP_V2_MAX_STORED_INBOUND, FSCP_V2_MAX_STORED_SESSIONS,
    FscpV2SessionRecordV2, FscpV2SessionRole, FscpV2SessionStatus, FscpV2StoredDeviceRecord,
    FscpV2StoredDeviceStatus, InboundReplayKeysV2, MessageReplayKeyV2, PersistedOutboundSendV2,
    RatchetPositionV2, SealedAccountIdentityV2, StoredInboundResultV2, decode_base64url_strict_v2,
    encode_base64url_v2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
use flora_client_fscp::v2_bootstrap::{FscpV2PendingBootstrapV2, RootKey};
use flora_client_fscp::v2_d2d::FscpV2D2dStoredEnvelopeV2;
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsOwnedV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsOwnedV2,
    FscpV2PreviewKeyPartsOwnedV2,
};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, EpochRotationResetV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{NativeV2SessionMetadata, NativeV2State};
use crate::fscp_v2::NativeV2StoreError;
use crate::normalize_owner;

/// Format version of the persisted v2 document this build reads and writes.
const STATE_VERSION: u8 = 3;
/// First format version, still readable: it carries no embedded owner.
const STATE_VERSION_V1: u8 = 1;
/// Second format version, still readable: its sessions carry no explicit role.
const STATE_VERSION_V2: u8 = 2;

/// X25519 secret key length (32 bytes).
const X25519_SECRET_LEN: usize = 32;
/// Ed25519 seed length (32 bytes).
const ED25519_SEED_LEN: usize = 32;
/// ML-DSA-65 signing seed length (FIPS 204 `ξ`, 32 bytes).
const ML_DSA_65_SEED_LEN: usize = 32;
/// ML-KEM-768 decapsulation seed length (FIPS 203 `d ‖ z`, 64 bytes).
const ML_KEM_768_SEED_LEN: usize = 64;
/// Epoch root key length (32 bytes).
const ROOT_KEY_LEN: usize = 32;

/// Versioned camelCase document of the whole native v2 store.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedV2State {
    version: u8,
    owner_user_uuid: Option<String>,
    material: Option<PersistedMaterialV2>,
    sessions: Vec<PersistedSessionV2>,
    stored_inbound: Vec<PersistedStoredInboundV2>,
    ratchet_positions: Vec<PersistedRatchetPositionV2>,
    outbox: Vec<PersistedOutboundV2>,
    devices: Vec<PersistedDeviceRecordV2>,
    sealed_identities: Vec<PersistedSealedIdentityV2>,
    pending_rotation: Option<PersistedPendingRotationV2>,
    pending_bootstrap: Option<PersistedPendingBootstrapV2>,
    applied_epochs: Vec<PersistedEpochMaterialV2>,
    revision_pin: Option<PersistedRevisionPinV2>,
    watermark: Option<PersistedWatermarkV2>,
    session_metadata: Vec<PersistedSessionMetadataV2>,
    pending_envelope: Option<PersistedPendingEnvelopeV2>,
}

/// Private halves of [`FscpV2DeviceMaterialV2`]; all secrets are [`Zeroizing`].
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedMaterialV2 {
    user_uuid: Uuid,
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    signed_pre_key_id: Uuid,
    #[serde(with = "base64_array")]
    identity_dh_secret_key: Zeroizing<[u8; X25519_SECRET_LEN]>,
    #[serde(with = "base64_array")]
    signing_ed25519_secret_key: Zeroizing<[u8; ED25519_SEED_LEN]>,
    #[serde(with = "base64_array")]
    signing_ml_dsa_65_seed: Zeroizing<[u8; ML_DSA_65_SEED_LEN]>,
    #[serde(with = "base64_array")]
    signed_pre_key_dh_secret_key: Zeroizing<[u8; X25519_SECRET_LEN]>,
    #[serde(with = "base64_array")]
    signed_pre_key_ml_kem_seed: Zeroizing<[u8; ML_KEM_768_SEED_LEN]>,
    one_time_pre_keys: Vec<PersistedOneTimePreKeyV2>,
    #[serde(with = "base64_array")]
    account_identity_ed25519_secret_key: Zeroizing<[u8; ED25519_SEED_LEN]>,
    #[serde(with = "base64_array")]
    account_identity_ml_dsa_65_seed: Zeroizing<[u8; ML_DSA_65_SEED_LEN]>,
    preview_key: Option<PersistedPreviewKeyV2>,
}

/// One owned one-time pre-key of the sealed material.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedOneTimePreKeyV2 {
    pre_key_id: Uuid,
    #[serde(with = "base64_array")]
    dh_secret_key: Zeroizing<[u8; X25519_SECRET_LEN]>,
    #[serde(with = "base64_array")]
    ml_kem_seed: Zeroizing<[u8; ML_KEM_768_SEED_LEN]>,
}

/// Optional preview key of the sealed material.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedPreviewKeyV2 {
    key_id: Uuid,
    #[serde(with = "base64_array")]
    dh_secret_key: Zeroizing<[u8; X25519_SECRET_LEN]>,
    #[serde(with = "base64_array")]
    ml_kem_seed: Zeroizing<[u8; ML_KEM_768_SEED_LEN]>,
}

/// One stored inbound replay result.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedStoredInboundV2 {
    message: PersistedMessageKeyV2,
    position: PersistedRatchetPositionV2,
    padded_plaintext: String,
    plaintext_json: String,
    stored_at_unix_seconds: i64,
}

/// `(senderDeviceUuid, messageUuid)` replay key.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedMessageKeyV2 {
    sender_device_uuid: Uuid,
    message_uuid: Uuid,
}

/// `(sessionId, dhPublic, n)` ratchet position.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedRatchetPositionV2 {
    session_id: String,
    #[serde(with = "base64_array")]
    dh_public: Zeroizing<[u8; 32]>,
    n: u32,
}

/// One persisted outbound send.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedOutboundV2 {
    message_uuid: Uuid,
    wire: String,
    created_at: String,
    acknowledged: bool,
}

/// One persisted device bundle record.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedDeviceRecordV2 {
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    status: PersistedDeviceStatusV2,
    bundle: serde_json::Value,
}

/// Wire lifecycle of a stored device record.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum PersistedDeviceStatusV2 {
    Pending,
    Active,
    Revoked,
}

/// One persisted directed-session snapshot.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedSessionV2 {
    session_id: String,
    own_device_uuid: Uuid,
    /// Direction of this side; absent in version 2 and older documents.
    #[serde(default)]
    role: Option<PersistedSessionRoleV2>,
    state: serde_json::Value,
    status: PersistedSessionStatusV2,
    consecutive_key_mismatches: u8,
}

/// Wire direction of a persisted session.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum PersistedSessionRoleV2 {
    Initiator,
    Responder,
}

/// Wire lifecycle of a persisted session.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum PersistedSessionStatusV2 {
    Ready,
    CompromisedLocal,
}

/// One host-sealed account identity blob.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedSealedIdentityV2 {
    key_epoch_id: Uuid,
    #[serde(with = "base64_bytes")]
    sealed: Vec<u8>,
}

/// Private material of one applied epoch.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedEpochMaterialV2 {
    key_epoch_id: Uuid,
    #[serde(with = "base64_array")]
    root_key: Zeroizing<[u8; ROOT_KEY_LEN]>,
    #[serde(with = "base64_bytes")]
    ed25519_public_key: Vec<u8>,
    #[serde(with = "base64_bytes")]
    ml_dsa_65_public_key: Vec<u8>,
    #[serde(with = "base64_secret_bytes")]
    ed25519_private_key: Zeroizing<Vec<u8>>,
    #[serde(with = "base64_secret_bytes")]
    ml_dsa_65_private_key: Zeroizing<Vec<u8>>,
}

/// Client revision pin of one primary epoch.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedRevisionPinV2 {
    primary_key_epoch_id: Uuid,
    backup_revision: u64,
    recovery_revision: u64,
    epoch_set_revision: u64,
}

/// Server watermark of one primary epoch.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedWatermarkV2 {
    primary_key_epoch_id: Uuid,
    last_backup_revision: u64,
    last_recovery_revision: u64,
}

/// Local reset plan of one rotation.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedEpochResetV2 {
    previous_primary_key_epoch_id: Uuid,
    new_key_epoch_id: Uuid,
    backup_watermark: PersistedWatermarkV2,
    revision_pin: PersistedRevisionPinV2,
}

/// One rotation persisted before the first `POST .../epochs`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedPendingRotationV2 {
    new_key_epoch_id: Uuid,
    idempotency_key: Uuid,
    body: serde_json::Value,
    reset: PersistedEpochResetV2,
    new_device: PersistedDeviceRecordV2,
    epoch_material: PersistedEpochMaterialV2,
}

/// One bootstrap persisted before the first `POST .../epochs`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedPendingBootstrapV2 {
    new_key_epoch_id: Uuid,
    idempotency_key: Uuid,
    body: serde_json::Value,
    new_device: PersistedDeviceRecordV2,
    epoch_material: PersistedEpochMaterialV2,
    revision_pin: PersistedRevisionPinV2,
    backup_watermark: PersistedWatermarkV2,
}

/// One stored session's DM binding metadata (§10.1 `conversationSessions`).
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedSessionMetadataV2 {
    session_id: String,
    conversation_uuid: Uuid,
    peer_user_uuid: Uuid,
    peer_device_uuid: Uuid,
}

/// Pending D2D recovery envelope kept until the user opens it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedPendingEnvelopeV2 {
    envelope: serde_json::Value,
    source_device_uuid: Uuid,
    recovery_request_id: Uuid,
    expires_at: String,
    trusted_device_approval_token: Option<String>,
}

/// Strict unpadded base64url for a fixed-size secret array.
mod base64_array {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use zeroize::Zeroizing;

    use super::{decode_base64url_strict_v2, encode_base64url_v2};

    pub fn serialize<const N: usize, S>(
        value: &Zeroizing<[u8; N]>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&encode_base64url_v2(&value[..]))
    }

    pub fn deserialize<'de, const N: usize, D>(
        deserializer: D,
    ) -> Result<Zeroizing<[u8; N]>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Zeroizing::new(String::deserialize(deserializer)?);
        let decoded =
            Zeroizing::new(decode_base64url_strict_v2(&raw).map_err(serde::de::Error::custom)?);
        let bytes: [u8; N] = decoded
            .as_slice()
            .try_into()
            .map_err(|_| serde::de::Error::custom("FCS-2 v2 state: wrong secret length"))?;
        Ok(Zeroizing::new(bytes))
    }
}

/// Strict unpadded base64url for a byte string.
mod base64_bytes {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use zeroize::Zeroizing;

    use super::{decode_base64url_strict_v2, encode_base64url_v2};

    pub fn serialize<S>(value: &[u8], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&encode_base64url_v2(value))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Zeroizing::new(String::deserialize(deserializer)?);
        decode_base64url_strict_v2(&raw).map_err(serde::de::Error::custom)
    }
}

/// Strict unpadded base64url for a secret byte string; the decoded buffer zeroizes on drop.
mod base64_secret_bytes {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use zeroize::Zeroizing;

    use super::{decode_base64url_strict_v2, encode_base64url_v2};

    pub fn serialize<S>(value: &Zeroizing<Vec<u8>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&encode_base64url_v2(value.as_slice()))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Zeroizing<Vec<u8>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Zeroizing::new(String::deserialize(deserializer)?);
        decode_base64url_strict_v2(&raw)
            .map(Zeroizing::new)
            .map_err(serde::de::Error::custom)
    }
}

impl PersistedMaterialV2 {
    fn from_owned(parts: FscpV2DeviceMaterialPartsOwnedV2) -> Self {
        Self {
            user_uuid: parts.user_uuid,
            device_uuid: parts.device_uuid,
            key_epoch_id: parts.key_epoch_id,
            signed_pre_key_id: parts.signed_pre_key_id,
            identity_dh_secret_key: parts.identity_dh_secret_key,
            signing_ed25519_secret_key: parts.signing_ed25519_secret_key,
            signing_ml_dsa_65_seed: parts.signing_ml_dsa_65_seed,
            signed_pre_key_dh_secret_key: parts.signed_pre_key_dh_secret_key,
            signed_pre_key_ml_kem_seed: parts.signed_pre_key_ml_kem_seed,
            one_time_pre_keys: parts
                .one_time_pre_keys
                .into_iter()
                .map(PersistedOneTimePreKeyV2::from_owned)
                .collect(),
            account_identity_ed25519_secret_key: parts.account_identity_ed25519_secret_key,
            account_identity_ml_dsa_65_seed: parts.account_identity_ml_dsa_65_seed,
            preview_key: parts.preview_key.map(PersistedPreviewKeyV2::from_owned),
        }
    }

    fn into_owned(self) -> FscpV2DeviceMaterialPartsOwnedV2 {
        FscpV2DeviceMaterialPartsOwnedV2 {
            user_uuid: self.user_uuid,
            device_uuid: self.device_uuid,
            key_epoch_id: self.key_epoch_id,
            signed_pre_key_id: self.signed_pre_key_id,
            identity_dh_secret_key: self.identity_dh_secret_key,
            signing_ed25519_secret_key: self.signing_ed25519_secret_key,
            signing_ml_dsa_65_seed: self.signing_ml_dsa_65_seed,
            signed_pre_key_dh_secret_key: self.signed_pre_key_dh_secret_key,
            signed_pre_key_ml_kem_seed: self.signed_pre_key_ml_kem_seed,
            one_time_pre_keys: self
                .one_time_pre_keys
                .into_iter()
                .map(PersistedOneTimePreKeyV2::into_owned)
                .collect(),
            account_identity_ed25519_secret_key: self.account_identity_ed25519_secret_key,
            account_identity_ml_dsa_65_seed: self.account_identity_ml_dsa_65_seed,
            preview_key: self.preview_key.map(PersistedPreviewKeyV2::into_owned),
        }
    }
}

impl PersistedOneTimePreKeyV2 {
    fn from_owned(parts: FscpV2OneTimePreKeyPartsOwnedV2) -> Self {
        Self {
            pre_key_id: parts.pre_key_id,
            dh_secret_key: parts.dh_secret_key,
            ml_kem_seed: parts.ml_kem_seed,
        }
    }

    fn into_owned(self) -> FscpV2OneTimePreKeyPartsOwnedV2 {
        FscpV2OneTimePreKeyPartsOwnedV2 {
            pre_key_id: self.pre_key_id,
            dh_secret_key: self.dh_secret_key,
            ml_kem_seed: self.ml_kem_seed,
        }
    }
}

impl PersistedPreviewKeyV2 {
    fn from_owned(parts: FscpV2PreviewKeyPartsOwnedV2) -> Self {
        Self {
            key_id: parts.key_id,
            dh_secret_key: parts.dh_secret_key,
            ml_kem_seed: parts.ml_kem_seed,
        }
    }

    fn into_owned(self) -> FscpV2PreviewKeyPartsOwnedV2 {
        FscpV2PreviewKeyPartsOwnedV2 {
            key_id: self.key_id,
            dh_secret_key: self.dh_secret_key,
            ml_kem_seed: self.ml_kem_seed,
        }
    }
}

impl PersistedEpochMaterialV2 {
    fn from_material(material: &FscpV2RotationEpochMaterialV2) -> Self {
        Self {
            key_epoch_id: material.key_epoch_id,
            root_key: Zeroizing::new(*material.root_key.as_bytes()),
            ed25519_public_key: material.ed25519_public_key.to_vec(),
            ml_dsa_65_public_key: material.ml_dsa_65_public_key.clone(),
            ed25519_private_key: Zeroizing::new(material.ed25519_private_key().to_vec()),
            ml_dsa_65_private_key: Zeroizing::new(material.ml_dsa_65_private_key().to_vec()),
        }
    }

    fn into_material(self) -> Result<FscpV2RotationEpochMaterialV2, NativeV2StoreError> {
        if self.ed25519_public_key.len() != 32 {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
        FscpV2RotationEpochMaterialV2::new(
            self.key_epoch_id,
            RootKey::from_bytes(*self.root_key),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: self.ed25519_private_key.as_slice(),
                ml_dsa65_private_key: self.ml_dsa_65_private_key.as_slice(),
                ed25519_public_key: &self.ed25519_public_key,
                ml_dsa65_public_key: &self.ml_dsa_65_public_key,
            },
        )
        .map_err(|_| NativeV2StoreError::PersistedCorrupt)
    }
}

impl PersistedRevisionPinV2 {
    fn from_pin(pin: &BackupRevisionPinV2) -> Self {
        Self {
            primary_key_epoch_id: pin.primary_key_epoch_id,
            backup_revision: pin.backup_revision,
            recovery_revision: pin.recovery_revision,
            epoch_set_revision: pin.epoch_set_revision,
        }
    }

    fn into_pin(self) -> BackupRevisionPinV2 {
        BackupRevisionPinV2 {
            primary_key_epoch_id: self.primary_key_epoch_id,
            backup_revision: self.backup_revision,
            recovery_revision: self.recovery_revision,
            epoch_set_revision: self.epoch_set_revision,
        }
    }
}

impl PersistedWatermarkV2 {
    fn from_watermark(watermark: &BackupWatermarkV2) -> Self {
        Self {
            primary_key_epoch_id: watermark.primary_key_epoch_id,
            last_backup_revision: watermark.last_backup_revision,
            last_recovery_revision: watermark.last_recovery_revision,
        }
    }

    fn into_watermark(self) -> BackupWatermarkV2 {
        BackupWatermarkV2 {
            primary_key_epoch_id: self.primary_key_epoch_id,
            last_backup_revision: self.last_backup_revision,
            last_recovery_revision: self.last_recovery_revision,
        }
    }
}

impl PersistedEpochResetV2 {
    fn from_reset(reset: &EpochRotationResetV2) -> Self {
        Self {
            previous_primary_key_epoch_id: reset.previous_primary_key_epoch_id,
            new_key_epoch_id: reset.new_key_epoch_id,
            backup_watermark: PersistedWatermarkV2::from_watermark(&reset.backup_watermark),
            revision_pin: PersistedRevisionPinV2::from_pin(&reset.revision_pin),
        }
    }

    fn into_reset(self) -> EpochRotationResetV2 {
        EpochRotationResetV2 {
            previous_primary_key_epoch_id: self.previous_primary_key_epoch_id,
            new_key_epoch_id: self.new_key_epoch_id,
            backup_watermark: self.backup_watermark.into_watermark(),
            revision_pin: self.revision_pin.into_pin(),
        }
    }
}

impl PersistedPendingRotationV2 {
    fn from_pending(pending: &FscpV2PendingRotationV2) -> Result<Self, NativeV2StoreError> {
        Ok(Self {
            new_key_epoch_id: pending.new_key_epoch_id,
            idempotency_key: pending.idempotency_key,
            body: pending.body.clone(),
            reset: PersistedEpochResetV2::from_reset(&pending.reset),
            new_device: PersistedDeviceRecordV2::from_record(&pending.new_device)?,
            epoch_material: PersistedEpochMaterialV2::from_material(&pending.epoch_material),
        })
    }

    fn into_pending(self) -> Result<FscpV2PendingRotationV2, NativeV2StoreError> {
        if self.reset.new_key_epoch_id != self.new_key_epoch_id
            || self.reset.previous_primary_key_epoch_id == self.reset.new_key_epoch_id
            || self.new_device.key_epoch_id != self.new_key_epoch_id
            || self.epoch_material.key_epoch_id != self.new_key_epoch_id
        {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
        let new_device = self.new_device.into_record();
        let epoch_material = self.epoch_material.into_material()?;
        Ok(FscpV2PendingRotationV2 {
            new_key_epoch_id: self.new_key_epoch_id,
            idempotency_key: self.idempotency_key,
            body: self.body,
            reset: self.reset.into_reset(),
            new_device,
            epoch_material,
        })
    }
}

impl PersistedPendingBootstrapV2 {
    fn from_pending(pending: &FscpV2PendingBootstrapV2) -> Result<Self, NativeV2StoreError> {
        Ok(Self {
            new_key_epoch_id: pending.new_key_epoch_id,
            idempotency_key: pending.idempotency_key,
            body: pending.body.clone(),
            new_device: PersistedDeviceRecordV2::from_record(&pending.new_device)?,
            epoch_material: PersistedEpochMaterialV2::from_material(&pending.epoch_material),
            revision_pin: PersistedRevisionPinV2::from_pin(&pending.revision_pin),
            backup_watermark: PersistedWatermarkV2::from_watermark(&pending.backup_watermark),
        })
    }

    fn into_pending(self) -> Result<FscpV2PendingBootstrapV2, NativeV2StoreError> {
        if self.new_device.key_epoch_id != self.new_key_epoch_id
            || self.epoch_material.key_epoch_id != self.new_key_epoch_id
            || self.revision_pin.primary_key_epoch_id != self.new_key_epoch_id
            || self.backup_watermark.primary_key_epoch_id != self.new_key_epoch_id
        {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
        let new_device = self.new_device.into_record();
        let epoch_material = self.epoch_material.into_material()?;
        Ok(FscpV2PendingBootstrapV2 {
            new_key_epoch_id: self.new_key_epoch_id,
            idempotency_key: self.idempotency_key,
            body: self.body,
            new_device,
            epoch_material,
            revision_pin: self.revision_pin.into_pin(),
            backup_watermark: self.backup_watermark.into_watermark(),
        })
    }
}

impl PersistedStoredInboundV2 {
    fn from_record(record: &StoredInboundResultV2) -> Self {
        Self {
            message: PersistedMessageKeyV2 {
                sender_device_uuid: record.keys.message.sender_device_uuid,
                message_uuid: record.keys.message.message_uuid,
            },
            position: PersistedRatchetPositionV2::from_position(&record.keys.position),
            padded_plaintext: record.padded_plaintext.clone(),
            plaintext_json: record.plaintext_json.clone(),
            stored_at_unix_seconds: record.stored_at_unix_seconds,
        }
    }

    fn into_record(self) -> StoredInboundResultV2 {
        StoredInboundResultV2 {
            keys: InboundReplayKeysV2 {
                message: MessageReplayKeyV2::new(
                    self.message.sender_device_uuid,
                    self.message.message_uuid,
                ),
                position: self.position.into_position(),
            },
            padded_plaintext: self.padded_plaintext,
            plaintext_json: self.plaintext_json,
            stored_at_unix_seconds: self.stored_at_unix_seconds,
        }
    }
}

impl PersistedRatchetPositionV2 {
    fn from_position(position: &RatchetPositionV2) -> Self {
        Self {
            session_id: position.session_id.clone(),
            dh_public: Zeroizing::new(position.dh_public),
            n: position.n,
        }
    }

    fn into_position(self) -> RatchetPositionV2 {
        RatchetPositionV2 {
            session_id: self.session_id,
            dh_public: *self.dh_public,
            n: self.n,
        }
    }
}

impl PersistedOutboundV2 {
    fn from_record(record: &PersistedOutboundSendV2) -> Self {
        Self {
            message_uuid: record.message_uuid,
            wire: record.wire.clone(),
            created_at: record.created_at.clone(),
            acknowledged: record.acknowledged,
        }
    }

    fn into_record(self) -> PersistedOutboundSendV2 {
        PersistedOutboundSendV2 {
            message_uuid: self.message_uuid,
            wire: self.wire,
            created_at: self.created_at,
            acknowledged: self.acknowledged,
        }
    }
}

impl PersistedDeviceRecordV2 {
    fn from_record(record: &FscpV2StoredDeviceRecord) -> Result<Self, NativeV2StoreError> {
        Ok(Self {
            device_uuid: record.device_uuid,
            key_epoch_id: record.key_epoch_id,
            status: PersistedDeviceStatusV2::from_status(record.status)?,
            bundle: record.bundle.clone(),
        })
    }

    fn into_record(self) -> FscpV2StoredDeviceRecord {
        FscpV2StoredDeviceRecord {
            device_uuid: self.device_uuid,
            key_epoch_id: self.key_epoch_id,
            status: self.status.into_status(),
            bundle: self.bundle,
        }
    }
}

impl PersistedDeviceStatusV2 {
    fn from_status(status: FscpV2StoredDeviceStatus) -> Result<Self, NativeV2StoreError> {
        match status {
            FscpV2StoredDeviceStatus::Pending => Ok(Self::Pending),
            FscpV2StoredDeviceStatus::Active => Ok(Self::Active),
            FscpV2StoredDeviceStatus::Revoked => Ok(Self::Revoked),
            // The kernel enum is `#[non_exhaustive]`: an unknown lifecycle must not be stored
            // under a known literal.
            _ => Err(NativeV2StoreError::PersistedSerialization),
        }
    }

    fn into_status(self) -> FscpV2StoredDeviceStatus {
        match self {
            Self::Pending => FscpV2StoredDeviceStatus::Pending,
            Self::Active => FscpV2StoredDeviceStatus::Active,
            Self::Revoked => FscpV2StoredDeviceStatus::Revoked,
        }
    }
}

impl PersistedSessionV2 {
    fn from_record(record: &FscpV2SessionRecordV2) -> Result<Self, NativeV2StoreError> {
        Ok(Self {
            session_id: record.session_id.clone(),
            own_device_uuid: record.own_device_uuid,
            role: Some(PersistedSessionRoleV2::from_role(record.role)?),
            state: record.state.clone(),
            status: PersistedSessionStatusV2::from_status(record.status)?,
            consecutive_key_mismatches: record.consecutive_key_mismatches,
        })
    }

    fn into_record(self) -> FscpV2SessionRecordV2 {
        let role = self
            .role
            .map(PersistedSessionRoleV2::into_role)
            .unwrap_or_else(|| {
                // Version 2 and older: the direction was inferred from the initiator device id.
                match self
                    .state
                    .get("initiatorDeviceUuid")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|raw| Uuid::parse_str(raw).ok())
                {
                    Some(initiator) if initiator == self.own_device_uuid => {
                        FscpV2SessionRole::Initiator
                    }
                    _ => FscpV2SessionRole::Responder,
                }
            });
        FscpV2SessionRecordV2 {
            session_id: self.session_id,
            own_device_uuid: self.own_device_uuid,
            role,
            state: self.state,
            status: self.status.into_status(),
            consecutive_key_mismatches: self.consecutive_key_mismatches,
        }
    }
}

impl PersistedSessionRoleV2 {
    fn from_role(role: FscpV2SessionRole) -> Result<Self, NativeV2StoreError> {
        match role {
            FscpV2SessionRole::Initiator => Ok(Self::Initiator),
            FscpV2SessionRole::Responder => Ok(Self::Responder),
            _ => Err(NativeV2StoreError::PersistedSerialization),
        }
    }

    fn into_role(self) -> FscpV2SessionRole {
        match self {
            Self::Initiator => FscpV2SessionRole::Initiator,
            Self::Responder => FscpV2SessionRole::Responder,
        }
    }
}

impl PersistedSessionStatusV2 {
    fn from_status(status: FscpV2SessionStatus) -> Result<Self, NativeV2StoreError> {
        match status {
            FscpV2SessionStatus::Ready => Ok(Self::Ready),
            FscpV2SessionStatus::CompromisedLocal => Ok(Self::CompromisedLocal),
            _ => Err(NativeV2StoreError::PersistedSerialization),
        }
    }

    fn into_status(self) -> FscpV2SessionStatus {
        match self {
            Self::Ready => FscpV2SessionStatus::Ready,
            Self::CompromisedLocal => FscpV2SessionStatus::CompromisedLocal,
        }
    }
}

impl PersistedPendingEnvelopeV2 {
    fn from_stored(stored: &FscpV2D2dStoredEnvelopeV2) -> Self {
        Self {
            envelope: stored.envelope.clone(),
            source_device_uuid: stored.source_device_uuid,
            recovery_request_id: stored.recovery_request_id,
            expires_at: stored.expires_at.clone(),
            trusted_device_approval_token: stored.trusted_device_approval_token.clone(),
        }
    }

    fn into_stored(self) -> FscpV2D2dStoredEnvelopeV2 {
        FscpV2D2dStoredEnvelopeV2 {
            envelope: self.envelope,
            source_device_uuid: self.source_device_uuid,
            recovery_request_id: self.recovery_request_id,
            expires_at: self.expires_at,
            trusted_device_approval_token: self.trusted_device_approval_token,
        }
    }
}

/// Serialize the whole store into the persisted document.
///
/// The document embeds the normalized owner (`ownerUserUuid`) so a reload binds it to that account
/// even without device material. A state outside the persisted count bounds or an encoded document
/// above [`FSCP_V2_MAX_STATE_BYTES`] is refused with [`NativeV2StoreError::PersistedSerialization`],
/// so an oversized state can never be persisted into a document that decoding would reject.
pub(super) fn encode_state(
    state: &NativeV2State,
    owner_norm: &str,
) -> Result<Zeroizing<String>, NativeV2StoreError> {
    if !state_counts_within_bounds(state) {
        return Err(NativeV2StoreError::PersistedSerialization);
    }
    let persisted = PersistedV2State {
        version: STATE_VERSION,
        owner_user_uuid: Some(owner_norm.to_owned()),
        material: state
            .device_material
            .as_ref()
            .map(|material| PersistedMaterialV2::from_owned(material.export_parts())),
        sessions: state
            .sessions
            .values()
            .map(PersistedSessionV2::from_record)
            .collect::<Result<_, _>>()?,
        stored_inbound: state
            .stored_inbound
            .values()
            .map(PersistedStoredInboundV2::from_record)
            .collect(),
        ratchet_positions: state
            .ratchet_positions
            .iter()
            .map(PersistedRatchetPositionV2::from_position)
            .collect(),
        outbox: state
            .outbox
            .values()
            .map(PersistedOutboundV2::from_record)
            .collect(),
        devices: state
            .devices
            .values()
            .map(PersistedDeviceRecordV2::from_record)
            .collect::<Result<_, _>>()?,
        sealed_identities: state
            .sealed_identities
            .iter()
            .map(|(key_epoch_id, sealed)| PersistedSealedIdentityV2 {
                key_epoch_id: *key_epoch_id,
                sealed: sealed.as_bytes().to_vec(),
            })
            .collect(),
        pending_rotation: state
            .pending_rotation
            .as_ref()
            .map(PersistedPendingRotationV2::from_pending)
            .transpose()?,
        pending_bootstrap: state
            .pending_bootstrap
            .as_ref()
            .map(PersistedPendingBootstrapV2::from_pending)
            .transpose()?,
        applied_epochs: state
            .applied_epochs
            .values()
            .map(PersistedEpochMaterialV2::from_material)
            .collect(),
        revision_pin: state
            .revision_pin
            .as_ref()
            .map(PersistedRevisionPinV2::from_pin),
        watermark: state
            .watermark
            .as_ref()
            .map(PersistedWatermarkV2::from_watermark),
        session_metadata: state
            .session_metadata
            .iter()
            .map(|(session_id, metadata)| PersistedSessionMetadataV2 {
                session_id: session_id.clone(),
                conversation_uuid: metadata.conversation_uuid,
                peer_user_uuid: metadata.peer_user_uuid,
                peer_device_uuid: metadata.peer_device_uuid,
            })
            .collect(),
        pending_envelope: state
            .pending_envelope
            .as_ref()
            .map(PersistedPendingEnvelopeV2::from_stored),
    };
    let encoded = serde_json::to_string(&persisted)
        .map_err(|_| NativeV2StoreError::PersistedSerialization)?;
    if !state_bytes_within_bounds(encoded.len()) {
        return Err(NativeV2StoreError::PersistedSerialization);
    }
    Ok(Zeroizing::new(encoded))
}

/// Whether a payload fits the persisted state byte bound; checked before any JSON parsing so a
/// huge document is refused without being materialized.
fn state_bytes_within_bounds(len: usize) -> bool {
    len <= FSCP_V2_MAX_STATE_BYTES
}

/// Whether every persisted collection of `state` fits its count bound.
fn state_counts_within_bounds(state: &NativeV2State) -> bool {
    state.sessions.len() <= FSCP_V2_MAX_STORED_SESSIONS
        && state.stored_inbound.len() <= FSCP_V2_MAX_STORED_INBOUND
        && state.ratchet_positions.len() <= FSCP_V2_MAX_RATCHET_POSITIONS
        && state.outbox.len() <= FSCP_V2_MAX_OUTBOX_SENDS
        && state.devices.len() <= FSCP_V2_MAX_DEVICE_RECORDS
        && state.sealed_identities.len() <= FSCP_V2_MAX_SEALED_IDENTITIES
        && state.applied_epochs.len() <= FSCP_V2_MAX_APPLIED_EPOCHS
        && state.session_metadata.len() <= FSCP_V2_MAX_SESSION_METADATA
}

/// Whether every persisted collection of a decoded document fits its count bound.
fn persisted_counts_within_bounds(persisted: &PersistedV2State) -> bool {
    persisted.sessions.len() <= FSCP_V2_MAX_STORED_SESSIONS
        && persisted.stored_inbound.len() <= FSCP_V2_MAX_STORED_INBOUND
        && persisted.ratchet_positions.len() <= FSCP_V2_MAX_RATCHET_POSITIONS
        && persisted.outbox.len() <= FSCP_V2_MAX_OUTBOX_SENDS
        && persisted.devices.len() <= FSCP_V2_MAX_DEVICE_RECORDS
        && persisted.sealed_identities.len() <= FSCP_V2_MAX_SEALED_IDENTITIES
        && persisted.applied_epochs.len() <= FSCP_V2_MAX_APPLIED_EPOCHS
        && persisted.session_metadata.len() <= FSCP_V2_MAX_SESSION_METADATA
}

/// Whether a legacy document without device material carries no state at all.
///
/// Version 1 did not embed the owner: without material such a document has nothing that binds it
/// to an account, so only the empty shape is readable.
fn persisted_has_no_state(persisted: &PersistedV2State) -> bool {
    persisted.sessions.is_empty()
        && persisted.stored_inbound.is_empty()
        && persisted.ratchet_positions.is_empty()
        && persisted.outbox.is_empty()
        && persisted.devices.is_empty()
        && persisted.sealed_identities.is_empty()
        && persisted.pending_rotation.is_none()
        && persisted.pending_bootstrap.is_none()
        && persisted.applied_epochs.is_empty()
        && persisted.revision_pin.is_none()
        && persisted.watermark.is_none()
        && persisted.session_metadata.is_empty()
        && persisted.pending_envelope.is_none()
}

/// Rebuild the store state from the persisted document, failing closed on any unknown shape, an
/// out-of-bounds document or a document of another owner.
pub(super) fn decode_state(
    plaintext: &[u8],
    owner_norm: &str,
) -> Result<NativeV2State, NativeV2StoreError> {
    if !state_bytes_within_bounds(plaintext.len()) {
        return Err(NativeV2StoreError::PersistedCorrupt);
    }
    let persisted: PersistedV2State =
        serde_json::from_slice(plaintext).map_err(|_| NativeV2StoreError::PersistedCorrupt)?;
    if !matches!(
        persisted.version,
        STATE_VERSION_V1 | STATE_VERSION_V2 | STATE_VERSION
    ) {
        return Err(NativeV2StoreError::PersistedVersionUnsupported {
            found: persisted.version,
        });
    }
    if persisted.version == STATE_VERSION_V1 {
        // Version 1 carries no embedded owner; the material check below binds documents that have
        // material, and a document without material is accepted only while it is empty.
        if persisted.owner_user_uuid.is_some() {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
    } else {
        // Versions 2 and 3 embed the normalized owner.
        let Some(owner) = persisted.owner_user_uuid.as_deref() else {
            return Err(NativeV2StoreError::PersistedCorrupt);
        };
        if normalize_owner(owner).is_empty() {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
        if normalize_owner(owner) != owner_norm {
            return Err(NativeV2StoreError::ForeignOwner);
        }
    }
    // Version 2 and older sessions carry no explicit role: a role hidden behind an older version
    // number is a forged shape.
    if persisted.version != STATE_VERSION
        && persisted
            .sessions
            .iter()
            .any(|session| session.role.is_some())
    {
        return Err(NativeV2StoreError::PersistedCorrupt);
    }
    if !persisted_counts_within_bounds(&persisted) {
        return Err(NativeV2StoreError::PersistedCorrupt);
    }
    if persisted.version == STATE_VERSION_V1
        && persisted.material.is_none()
        && !persisted_has_no_state(&persisted)
    {
        return Err(NativeV2StoreError::PersistedCorrupt);
    }

    let mut state = NativeV2State::default();

    if let Some(material) = persisted.material {
        let material = FscpV2DeviceMaterialV2::from_owned_parts(material.into_owned())
            .map_err(|_| NativeV2StoreError::PersistedCorrupt)?;
        if normalize_owner(&material.user_uuid().to_string()) != owner_norm {
            return Err(NativeV2StoreError::ForeignOwner);
        }
        state.device_material = Some(std::sync::Arc::new(material));
    }

    for session in persisted.sessions {
        let key = session.session_id.clone();
        if state.sessions.insert(key, session.into_record()).is_some() {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
    }

    for stored in persisted.stored_inbound {
        let record = stored.into_record();
        state.ratchet_positions.insert(record.keys.position.clone());
        if state
            .stored_inbound
            .insert(record.keys.message, record)
            .is_some()
        {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
    }

    for position in persisted.ratchet_positions {
        state.ratchet_positions.insert(position.into_position());
    }

    for outbound in persisted.outbox {
        let record = outbound.into_record();
        if state.outbox.insert(record.message_uuid, record).is_some() {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
    }

    for device in persisted.devices {
        let record = device.into_record();
        if state.devices.insert(record.device_uuid, record).is_some() {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
    }

    for identity in persisted.sealed_identities {
        let key_epoch_id = identity.key_epoch_id;
        if state
            .sealed_identities
            .insert(
                key_epoch_id,
                SealedAccountIdentityV2::from_host_sealed(identity.sealed),
            )
            .is_some()
        {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
    }

    let mut previous_epoch: Option<Uuid> = None;
    for entry in persisted.applied_epochs {
        let material = entry.into_material()?;
        let key_epoch_id = material.key_epoch_id;
        if previous_epoch.is_some_and(|previous| key_epoch_id <= previous) {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
        previous_epoch = Some(key_epoch_id);
        state.applied_epochs.insert(key_epoch_id, material);
    }

    if let Some(pending) = persisted.pending_rotation {
        state.pending_rotation = Some(pending.into_pending()?);
    }
    if let Some(pending) = persisted.pending_bootstrap {
        state.pending_bootstrap = Some(pending.into_pending()?);
    }
    state.revision_pin = persisted.revision_pin.map(PersistedRevisionPinV2::into_pin);
    state.watermark = persisted
        .watermark
        .map(PersistedWatermarkV2::into_watermark);

    let mut previous_session_id: Option<String> = None;
    for metadata in persisted.session_metadata {
        let session_id = metadata.session_id;
        if previous_session_id
            .as_deref()
            .is_some_and(|previous| session_id.as_str() <= previous)
        {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
        if !state.sessions.contains_key(&session_id) {
            return Err(NativeV2StoreError::PersistedCorrupt);
        }
        previous_session_id = Some(session_id.clone());
        state.session_metadata.insert(
            session_id,
            NativeV2SessionMetadata {
                conversation_uuid: metadata.conversation_uuid,
                peer_user_uuid: metadata.peer_user_uuid,
                peer_device_uuid: metadata.peer_device_uuid,
            },
        );
    }

    state.pending_envelope = persisted
        .pending_envelope
        .map(PersistedPendingEnvelopeV2::into_stored);

    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FscpV2DeviceMaterialSpecV2;
    use crate::NativeV2Stores;
    use crate::fscp_v2::NativeV2SessionMetadata;
    use flora_client_fscp::v2::{
        FscpV2SessionRecordV2, FscpV2SessionRole, FscpV2SessionStatus, FscpV2StoredDeviceRecord,
        FscpV2StoredDeviceStatus, MessageReplayKeyV2, PersistedOutboundSendV2, RatchetPositionV2,
        SealedAccountIdentityV2, StoredInboundResultV2,
    };
    use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
    use flora_client_fscp::v2_bootstrap::FscpV2PendingBootstrapV2;
    use flora_client_fscp::v2_rotation::{
        BackupAccountIdentityKeysV2, EpochRotationResetV2, FscpV2PendingRotationV2,
        FscpV2RotationEpochMaterialV2,
    };
    use serde_json::json;

    const OWNER: &str = "11111111-1111-4111-8111-111111111111";
    const OTHER_OWNER: &str = "22222222-2222-4222-8222-222222222222";
    const DEVICE: &str = "33333333-3333-4333-8333-333333333333";
    const PEER_USER: &str = "44444444-4444-4444-8444-444444444444";
    const PEER_DEVICE: &str = "55555555-5555-4555-8555-555555555555";
    const EPOCH: &str = "66666666-6666-4666-8666-666666666666";
    const NEXT_EPOCH: &str = "77777777-7777-4777-8777-777777777777";
    const CONVERSATION: &str = "88888888-8888-4888-8888-888888888888";
    const MESSAGE: &str = "99999999-9999-4999-8999-999999999999";
    const IDEMPOTENCY: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const RECOVERY_REQUEST: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

    fn id(value: &str) -> Uuid {
        Uuid::parse_str(value).expect("uuid")
    }

    fn epoch_material(
        material: &FscpV2DeviceMaterialV2,
        key_epoch_id: Uuid,
    ) -> FscpV2RotationEpochMaterialV2 {
        let parts = material.export_parts();
        let (ed25519_public_key, ml_dsa_65_public_key) = material.account_identity_public();
        FscpV2RotationEpochMaterialV2::new(
            key_epoch_id,
            RootKey::from_bytes([0x42; ROOT_KEY_LEN]),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: &parts.account_identity_ed25519_secret_key[..],
                ml_dsa65_private_key: &parts.account_identity_ml_dsa_65_seed[..],
                ed25519_public_key: &ed25519_public_key,
                ml_dsa65_public_key: &ml_dsa_65_public_key,
            },
        )
        .expect("epoch material")
    }

    fn seeded_store() -> NativeV2Stores {
        let owner = id(OWNER);
        let device = id(DEVICE);
        let epoch = id(EPOCH);
        let store = NativeV2Stores::new(OWNER).expect("store");
        let spec = FscpV2DeviceMaterialSpecV2 {
            user_uuid: owner,
            device_uuid: device,
            key_epoch_id: epoch,
            signed_pre_key_id: id("cccccccc-cccc-4ccc-8ccc-cccccccccccc"),
            one_time_pre_key_ids: vec![id("dddddddd-dddd-4ddd-8ddd-dddddddddddd")],
        };
        let material = store.ensure_device_material(&spec).expect("material");
        let applied_epoch = epoch_material(&material, epoch);
        let pending_rotation_epoch = epoch_material(&material, id(NEXT_EPOCH));
        let device_record = FscpV2StoredDeviceRecord {
            device_uuid: device,
            key_epoch_id: epoch,
            status: FscpV2StoredDeviceStatus::Active,
            bundle: json!({"bundleUuid": "seeded"}),
        };
        let pin = BackupRevisionPinV2 {
            primary_key_epoch_id: epoch,
            backup_revision: 3,
            recovery_revision: 1,
            epoch_set_revision: 1,
        };
        let watermark = BackupWatermarkV2 {
            primary_key_epoch_id: epoch,
            last_backup_revision: 2,
            last_recovery_revision: 1,
        };
        let pending_reset = EpochRotationResetV2 {
            previous_primary_key_epoch_id: epoch,
            new_key_epoch_id: id(NEXT_EPOCH),
            backup_watermark: BackupWatermarkV2 {
                primary_key_epoch_id: id(NEXT_EPOCH),
                last_backup_revision: 0,
                last_recovery_revision: 0,
            },
            revision_pin: BackupRevisionPinV2 {
                primary_key_epoch_id: id(NEXT_EPOCH),
                backup_revision: 1,
                recovery_revision: 0,
                epoch_set_revision: 1,
            },
        };
        let pending_bootstrap = FscpV2PendingBootstrapV2 {
            new_key_epoch_id: epoch,
            idempotency_key: id(IDEMPOTENCY),
            body: json!({"operation": "bootstrap"}),
            new_device: device_record.clone(),
            epoch_material: epoch_material(&material, epoch),
            revision_pin: pin,
            backup_watermark: watermark,
        };
        let pending_rotation = FscpV2PendingRotationV2 {
            new_key_epoch_id: id(NEXT_EPOCH),
            idempotency_key: id(IDEMPOTENCY),
            body: json!({"operation": "rotate"}),
            reset: pending_reset,
            new_device: FscpV2StoredDeviceRecord {
                device_uuid: device,
                key_epoch_id: id(NEXT_EPOCH),
                status: FscpV2StoredDeviceStatus::Active,
                bundle: json!({"bundleUuid": "next"}),
            },
            epoch_material: pending_rotation_epoch,
        };

        let mut state = store.state.lock().expect("state lock");
        state.sessions.insert(
            "session-1".to_owned(),
            FscpV2SessionRecordV2 {
                session_id: "session-1".to_owned(),
                own_device_uuid: device,
                role: FscpV2SessionRole::Initiator,
                state: json!({"initiatorDeviceUuid": device.to_string()}),
                status: FscpV2SessionStatus::Ready,
                consecutive_key_mismatches: 2,
            },
        );
        state.session_metadata.insert(
            "session-1".to_owned(),
            NativeV2SessionMetadata {
                conversation_uuid: id(CONVERSATION),
                peer_user_uuid: id(PEER_USER),
                peer_device_uuid: id(PEER_DEVICE),
            },
        );
        let position = RatchetPositionV2 {
            session_id: "session-1".to_owned(),
            dh_public: [7; 32],
            n: 1,
        };
        state.stored_inbound.insert(
            MessageReplayKeyV2::new(id(PEER_DEVICE), id(MESSAGE)),
            StoredInboundResultV2 {
                keys: InboundReplayKeysV2 {
                    message: MessageReplayKeyV2::new(id(PEER_DEVICE), id(MESSAGE)),
                    position: position.clone(),
                },
                padded_plaintext: "{}".to_owned(),
                plaintext_json: "{\"plaintext\":\"hi\"}".to_owned(),
                stored_at_unix_seconds: 1_700_000_000,
            },
        );
        state.ratchet_positions.insert(position);
        state.outbox.insert(
            id(MESSAGE),
            PersistedOutboundSendV2 {
                message_uuid: id(MESSAGE),
                wire: "fscp2:seeded-wire".to_owned(),
                created_at: "2026-12-18T10:00:00.000Z".to_owned(),
                acknowledged: false,
            },
        );
        state.devices.insert(device, device_record);
        state.sealed_identities.insert(
            epoch,
            SealedAccountIdentityV2::from_host_sealed(vec![1, 2, 3]),
        );
        state.revision_pin = Some(pin);
        state.watermark = Some(watermark);
        state.applied_epochs.insert(epoch, applied_epoch);
        state.pending_bootstrap = Some(pending_bootstrap);
        state.pending_rotation = Some(pending_rotation);
        state.pending_envelope = Some(FscpV2D2dStoredEnvelopeV2 {
            envelope: json!({"version": 2}),
            source_device_uuid: id(PEER_DEVICE),
            recovery_request_id: id(RECOVERY_REQUEST),
            expires_at: "2026-12-18T12:00:00Z".to_owned(),
            trusted_device_approval_token: Some("approval-token".to_owned()),
        });
        drop(state);
        store
    }

    #[test]
    fn roundtrip_preserves_the_whole_store_and_is_deterministic() {
        let store = seeded_store();
        let encoded = store.export_persisted_json().expect("encode");
        assert!(!encoded.contains("identityAnchors"));
        let encoded_value: serde_json::Value = serde_json::from_str(&encoded).expect("json");
        assert_eq!(encoded_value["version"], json!(STATE_VERSION));
        assert_eq!(encoded_value["ownerUserUuid"], json!(OWNER));
        let restored =
            NativeV2Stores::from_persisted_json(OWNER, encoded.as_bytes()).expect("decode");
        let encoded_again = restored.export_persisted_json().expect("re-encode");
        assert_eq!(encoded.as_str(), encoded_again.as_str());
        let state = restored.state.lock().expect("state");
        assert!(state.device_material.is_some());
        assert_eq!(state.sessions.len(), 1);
        assert_eq!(state.session_metadata.len(), 1);
        assert_eq!(state.stored_inbound.len(), 1);
        assert_eq!(state.ratchet_positions.len(), 1);
        assert_eq!(state.outbox.len(), 1);
        assert_eq!(state.devices.len(), 1);
        assert_eq!(state.sealed_identities.len(), 1);
        assert_eq!(state.applied_epochs.len(), 1);
        assert!(state.pending_bootstrap.is_some());
        assert!(state.pending_rotation.is_some());
        assert_eq!(
            state.revision_pin,
            Some(BackupRevisionPinV2 {
                primary_key_epoch_id: id(EPOCH),
                backup_revision: 3,
                recovery_revision: 1,
                epoch_set_revision: 1,
            })
        );
        assert_eq!(
            state.watermark,
            Some(BackupWatermarkV2 {
                primary_key_epoch_id: id(EPOCH),
                last_backup_revision: 2,
                last_recovery_revision: 1,
            })
        );
        let pending = state.pending_envelope.as_ref().expect("pending envelope");
        assert_eq!(
            pending.trusted_device_approval_token.as_deref(),
            Some("approval-token")
        );
        drop(state);
        // The rebuilt material signs the same public bundle as the original device.
        let bundles = restored.device_bundles().expect("bundles");
        assert!(bundles.active.is_object());
        assert!(bundles.pending.is_object());
    }

    #[test]
    fn corrupt_or_foreign_documents_fail_closed() {
        let store = seeded_store();
        let encoded = store.export_persisted_json().expect("encode");
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OTHER_OWNER, encoded.as_bytes()),
            Err(NativeV2StoreError::ForeignOwner)
        ));
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OWNER, b"not json"),
            Err(NativeV2StoreError::PersistedCorrupt)
        ));
        let mut value: serde_json::Value = serde_json::from_str(&encoded).expect("json");
        let mut newer = value.clone();
        newer["version"] = json!(4);
        assert!(matches!(
            NativeV2Stores::from_persisted_json(
                OWNER,
                serde_json::to_string(&newer).expect("json").as_bytes()
            ),
            Err(NativeV2StoreError::PersistedVersionUnsupported { found: 4 })
        ));
        value["unknownField"] = json!(true);
        assert!(matches!(
            NativeV2Stores::from_persisted_json(
                OWNER,
                serde_json::to_string(&value).expect("json").as_bytes()
            ),
            Err(NativeV2StoreError::PersistedCorrupt)
        ));
    }

    #[test]
    fn empty_store_roundtrips() {
        let store = NativeV2Stores::new(OWNER).expect("store");
        let encoded = store.export_persisted_json().expect("encode");
        let restored =
            NativeV2Stores::from_persisted_json(OWNER, encoded.as_bytes()).expect("decode");
        assert!(
            restored
                .state
                .lock()
                .expect("state")
                .device_material
                .is_none()
        );
        assert_eq!(
            restored
                .export_persisted_json()
                .expect("re-encode")
                .as_str(),
            encoded.as_str()
        );
    }

    #[test]
    fn a_store_without_material_is_still_bound_to_its_owner() {
        let store = NativeV2Stores::new(OWNER).expect("store");
        {
            let mut state = store.state.lock().expect("state");
            let result = StoredInboundResultV2 {
                keys: InboundReplayKeysV2 {
                    message: MessageReplayKeyV2::new(id(DEVICE), id(MESSAGE)),
                    position: RatchetPositionV2 {
                        session_id: "session-without-material".to_owned(),
                        dh_public: [0x24; 32],
                        n: 1,
                    },
                },
                padded_plaintext: "{}".to_owned(),
                plaintext_json: "{}".to_owned(),
                stored_at_unix_seconds: 1_700_000_000,
            };
            state.stored_inbound.insert(result.keys.message, result);
        }
        assert!(!store.has_device_material().expect("material flag"));
        let encoded = store.export_persisted_json().expect("encode");
        let restored =
            NativeV2Stores::from_persisted_json(OWNER, encoded.as_bytes()).expect("decode");
        assert!(!restored.has_device_material().expect("material flag"));
        assert_eq!(
            restored.state.lock().expect("state").stored_inbound.len(),
            1
        );
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OTHER_OWNER, encoded.as_bytes()),
            Err(NativeV2StoreError::ForeignOwner)
        ));
    }

    #[test]
    fn legacy_ownerless_documents_need_material_or_must_be_empty() {
        let seeded = seeded_store();
        let seeded_value: serde_json::Value =
            serde_json::from_str(&seeded.export_persisted_json().expect("encode")).expect("json");

        // A v2 document without the embedded owner is rejected.
        let mut missing_owner = seeded_value.clone();
        missing_owner
            .as_object_mut()
            .expect("object")
            .remove("ownerUserUuid");
        let payload = serde_json::to_string(&missing_owner).expect("json");
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes()),
            Err(NativeV2StoreError::PersistedCorrupt)
        ));

        // A v2 document naming another owner is refused.
        let mut foreign_owner = seeded_value.clone();
        foreign_owner["ownerUserUuid"] = json!(OTHER_OWNER);
        let payload = serde_json::to_string(&foreign_owner).expect("json");
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes()),
            Err(NativeV2StoreError::ForeignOwner)
        ));

        // A legacy (version 1) document carrying an owner field is a forged shape.
        let mut legacy_with_owner = seeded_value.clone();
        legacy_with_owner["version"] = json!(STATE_VERSION_V1);
        let payload = serde_json::to_string(&legacy_with_owner).expect("json");
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes()),
            Err(NativeV2StoreError::PersistedCorrupt)
        ));

        // A legacy document with material is bound by the material owner.
        let mut legacy_seeded = seeded_value;
        legacy_seeded["version"] = json!(STATE_VERSION_V1);
        legacy_seeded
            .as_object_mut()
            .expect("object")
            .remove("ownerUserUuid");
        without_session_roles(&mut legacy_seeded);
        let payload = serde_json::to_string(&legacy_seeded).expect("json");
        assert!(
            NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes()).is_ok(),
            "a legacy material-bound document still loads for its owner"
        );
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OTHER_OWNER, payload.as_bytes()),
            Err(NativeV2StoreError::ForeignOwner)
        ));

        // A legacy document without material is readable only while it is empty.
        let empty = NativeV2Stores::new(OWNER).expect("store");
        let mut legacy_empty: serde_json::Value =
            serde_json::from_str(&empty.export_persisted_json().expect("encode")).expect("json");
        legacy_empty["version"] = json!(STATE_VERSION_V1);
        legacy_empty
            .as_object_mut()
            .expect("object")
            .remove("ownerUserUuid");
        let payload = serde_json::to_string(&legacy_empty).expect("json");
        assert!(NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes()).is_ok());

        // A legacy ownerless document carrying any state must fail closed; the stored inbound
        // record decodes on its own (see a_store_without_material_is_still_bound_to_its_owner),
        // so only the ownerless-state guard rejects it.
        let stateful = NativeV2Stores::new(OWNER).expect("store");
        {
            let mut state = stateful.state.lock().expect("state");
            let result = StoredInboundResultV2 {
                keys: InboundReplayKeysV2 {
                    message: MessageReplayKeyV2::new(id(DEVICE), id(MESSAGE)),
                    position: RatchetPositionV2 {
                        session_id: "legacy-ownerless-session".to_owned(),
                        dh_public: [0x24; 32],
                        n: 1,
                    },
                },
                padded_plaintext: "{}".to_owned(),
                plaintext_json: "{}".to_owned(),
                stored_at_unix_seconds: 1_700_000_000,
            };
            state.stored_inbound.insert(result.keys.message, result);
        }
        let mut legacy_stateful: serde_json::Value =
            serde_json::from_str(&stateful.export_persisted_json().expect("encode")).expect("json");
        legacy_stateful["version"] = json!(STATE_VERSION_V1);
        legacy_stateful
            .as_object_mut()
            .expect("object")
            .remove("ownerUserUuid");
        let payload = serde_json::to_string(&legacy_stateful).expect("json");
        for owner in [OWNER, OTHER_OWNER] {
            assert!(
                matches!(
                    NativeV2Stores::from_persisted_json(owner, payload.as_bytes()),
                    Err(NativeV2StoreError::PersistedCorrupt)
                ),
                "a legacy ownerless document with state must fail closed"
            );
        }
    }

    /// Drops the explicit session role so an encoded document looks like a version 2 payload.
    fn without_session_roles(value: &mut serde_json::Value) {
        if let Some(sessions) = value["sessions"].as_array_mut() {
            for session in sessions {
                if let Some(object) = session.as_object_mut() {
                    object.remove("role");
                }
            }
        }
    }

    #[test]
    fn version_two_keeps_its_inferred_role_and_rejects_an_explicit_one() {
        let seeded = seeded_store();
        let base: serde_json::Value =
            serde_json::from_str(&seeded.export_persisted_json().expect("encode")).expect("json");

        let mut v2 = base.clone();
        v2["version"] = json!(STATE_VERSION_V2);
        without_session_roles(&mut v2);
        let payload = serde_json::to_string(&v2).expect("json");
        let decoded = NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes())
            .expect("v2 document decodes");
        // Version 2 inferred the direction from `initiatorDeviceUuid` (the seeded own device).
        let state = decoded.state.lock().expect("state");
        assert_eq!(
            state
                .sessions
                .get("session-1")
                .expect("seeded session")
                .role,
            FscpV2SessionRole::Initiator
        );

        let mut forged = base;
        forged["version"] = json!(STATE_VERSION_V2);
        let payload = serde_json::to_string(&forged).expect("json");
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes()),
            Err(NativeV2StoreError::PersistedCorrupt)
        ));
    }

    #[test]
    fn an_explicit_responder_role_survives_a_round_trip_with_a_shared_device_id() {
        let store = NativeV2Stores::new(OWNER).expect("store");
        let device = id(DEVICE);
        {
            let mut state = store.state.lock().expect("state");
            state.sessions.insert(
                "shared-device-session".to_owned(),
                FscpV2SessionRecordV2 {
                    session_id: "shared-device-session".to_owned(),
                    own_device_uuid: device,
                    role: FscpV2SessionRole::Responder,
                    state: json!({"initiatorDeviceUuid": device.to_string()}),
                    status: FscpV2SessionStatus::Ready,
                    consecutive_key_mismatches: 0,
                },
            );
        }
        let encoded = store.export_persisted_json().expect("encode");
        let value: serde_json::Value = serde_json::from_str(&encoded).expect("json");
        assert_eq!(value["sessions"][0]["role"], json!("responder"));
        let decoded =
            NativeV2Stores::from_persisted_json(OWNER, encoded.as_bytes()).expect("decode");
        let state = decoded.state.lock().expect("state");
        assert_eq!(
            state
                .sessions
                .get("shared-device-session")
                .expect("stored session")
                .role,
            FscpV2SessionRole::Responder
        );
    }

    fn stored_inbound_json(message_uuid: u128) -> serde_json::Value {
        json!({
            "message": {
                "senderDeviceUuid": id(DEVICE),
                "messageUuid": Uuid::from_u128(message_uuid),
            },
            "position": {
                "sessionId": "session-bounded",
                "dhPublic": encode_base64url_v2(&[0x21; 32]),
                "n": 0,
            },
            "paddedPlaintext": "{}",
            "plaintextJson": "{}",
            "storedAtUnixSeconds": 1_700_000_000_i64,
        })
    }

    #[test]
    fn state_counts_are_bounded_for_every_persisted_collection() {
        let seeded = seeded_store();
        let material = seeded
            .device_material()
            .expect("material read")
            .expect("seeded material");
        assert!(state_counts_within_bounds(
            &seeded.state.lock().expect("state")
        ));

        macro_rules! assert_bounded {
            ($cap:expr, $fill:expr) => {{
                let mut state = NativeV2State::default();
                for index in 0..$cap {
                    $fill(&mut state, index);
                }
                assert!(
                    state_counts_within_bounds(&state),
                    "{} at the bound must pass",
                    stringify!($cap)
                );
                $fill(&mut state, $cap);
                assert!(
                    !state_counts_within_bounds(&state),
                    "{} above the bound must fail",
                    stringify!($cap)
                );
            }};
        }

        assert_bounded!(
            FSCP_V2_MAX_STORED_SESSIONS,
            |state: &mut NativeV2State, index: usize| {
                let session_id = format!("session-{index}");
                state.sessions.insert(
                    session_id.clone(),
                    FscpV2SessionRecordV2 {
                        session_id,
                        own_device_uuid: id(DEVICE),
                        role: FscpV2SessionRole::Responder,
                        state: json!({}),
                        status: FscpV2SessionStatus::Ready,
                        consecutive_key_mismatches: 0,
                    },
                );
            }
        );
        assert_bounded!(
            FSCP_V2_MAX_STORED_INBOUND,
            |state: &mut NativeV2State, index: usize| {
                let result = StoredInboundResultV2 {
                    keys: InboundReplayKeysV2 {
                        message: MessageReplayKeyV2::new(
                            id(DEVICE),
                            Uuid::from_u128(0x500 + index as u128),
                        ),
                        position: RatchetPositionV2 {
                            session_id: format!("session-{index}"),
                            dh_public: [0x21; 32],
                            n: index as u32,
                        },
                    },
                    padded_plaintext: "{}".to_owned(),
                    plaintext_json: "{}".to_owned(),
                    stored_at_unix_seconds: 1_700_000_000,
                };
                state.stored_inbound.insert(result.keys.message, result);
            }
        );
        assert_bounded!(
            FSCP_V2_MAX_RATCHET_POSITIONS,
            |state: &mut NativeV2State, index: usize| {
                state.ratchet_positions.insert(RatchetPositionV2 {
                    session_id: "session-bounded".to_owned(),
                    dh_public: [0x22; 32],
                    n: index as u32,
                });
            }
        );
        assert_bounded!(
            FSCP_V2_MAX_OUTBOX_SENDS,
            |state: &mut NativeV2State, index: usize| {
                let message_uuid = Uuid::from_u128(0x700 + index as u128);
                state.outbox.insert(
                    message_uuid,
                    PersistedOutboundSendV2 {
                        message_uuid,
                        wire: "fscp2:bounded".to_owned(),
                        created_at: "2026-12-06T10:00:00.000Z".to_owned(),
                        acknowledged: false,
                    },
                );
            }
        );
        assert_bounded!(
            FSCP_V2_MAX_DEVICE_RECORDS,
            |state: &mut NativeV2State, index: usize| {
                let device_uuid = Uuid::from_u128(0x900 + index as u128);
                state.devices.insert(
                    device_uuid,
                    FscpV2StoredDeviceRecord {
                        device_uuid,
                        key_epoch_id: id(EPOCH),
                        status: FscpV2StoredDeviceStatus::Active,
                        bundle: json!({}),
                    },
                );
            }
        );
        assert_bounded!(
            FSCP_V2_MAX_SEALED_IDENTITIES,
            |state: &mut NativeV2State, index: usize| {
                state.sealed_identities.insert(
                    Uuid::from_u128(0xa00 + index as u128),
                    SealedAccountIdentityV2::from_host_sealed(vec![1, 2, 3]),
                );
            }
        );
        assert_bounded!(
            FSCP_V2_MAX_APPLIED_EPOCHS,
            |state: &mut NativeV2State, index: usize| {
                let epoch = Uuid::from_u128(0xb00 + index as u128);
                state
                    .applied_epochs
                    .insert(epoch, epoch_material(&material, epoch));
            }
        );
        assert_bounded!(
            FSCP_V2_MAX_SESSION_METADATA,
            |state: &mut NativeV2State, index: usize| {
                state.session_metadata.insert(
                    format!("meta-{index}"),
                    NativeV2SessionMetadata {
                        conversation_uuid: id(CONVERSATION),
                        peer_user_uuid: id(PEER_USER),
                        peer_device_uuid: id(PEER_DEVICE),
                    },
                );
            }
        );
    }

    #[test]
    fn persisted_counts_are_bounded_for_every_decoded_collection() {
        fn persisted_session(index: usize) -> PersistedSessionV2 {
            PersistedSessionV2 {
                session_id: format!("session-{index}"),
                own_device_uuid: id(DEVICE),
                role: None,
                state: json!({}),
                status: PersistedSessionStatusV2::Ready,
                consecutive_key_mismatches: 0,
            }
        }
        fn persisted_inbound(index: usize) -> PersistedStoredInboundV2 {
            PersistedStoredInboundV2 {
                message: PersistedMessageKeyV2 {
                    sender_device_uuid: id(DEVICE),
                    message_uuid: Uuid::from_u128(0x500 + index as u128),
                },
                position: PersistedRatchetPositionV2 {
                    session_id: format!("session-{index}"),
                    dh_public: Zeroizing::new([0x21; 32]),
                    n: index as u32,
                },
                padded_plaintext: "{}".to_owned(),
                plaintext_json: "{}".to_owned(),
                stored_at_unix_seconds: 1_700_000_000,
            }
        }
        fn persisted_position(index: usize) -> PersistedRatchetPositionV2 {
            PersistedRatchetPositionV2 {
                session_id: "session-bounded".to_owned(),
                dh_public: Zeroizing::new([0x22; 32]),
                n: index as u32,
            }
        }
        fn persisted_outbound(index: usize) -> PersistedOutboundV2 {
            PersistedOutboundV2 {
                message_uuid: Uuid::from_u128(0x700 + index as u128),
                wire: "fscp2:bounded".to_owned(),
                created_at: "2026-12-06T10:00:00.000Z".to_owned(),
                acknowledged: false,
            }
        }
        fn persisted_device(index: usize) -> PersistedDeviceRecordV2 {
            PersistedDeviceRecordV2 {
                device_uuid: Uuid::from_u128(0x900 + index as u128),
                key_epoch_id: id(EPOCH),
                status: PersistedDeviceStatusV2::Active,
                bundle: json!({}),
            }
        }
        fn persisted_sealed(index: usize) -> PersistedSealedIdentityV2 {
            PersistedSealedIdentityV2 {
                key_epoch_id: Uuid::from_u128(0xa00 + index as u128),
                sealed: vec![1, 2, 3],
            }
        }
        fn persisted_epoch(index: usize) -> PersistedEpochMaterialV2 {
            PersistedEpochMaterialV2 {
                key_epoch_id: Uuid::from_u128(0xb00 + index as u128),
                root_key: Zeroizing::new([0; ROOT_KEY_LEN]),
                ed25519_public_key: vec![1; 32],
                ml_dsa_65_public_key: vec![2; 1952],
                ed25519_private_key: Zeroizing::new(vec![3; 32]),
                ml_dsa_65_private_key: Zeroizing::new(vec![4; 32]),
            }
        }
        fn persisted_metadata(index: usize) -> PersistedSessionMetadataV2 {
            PersistedSessionMetadataV2 {
                session_id: format!("meta-{index}"),
                conversation_uuid: id(CONVERSATION),
                peer_user_uuid: id(PEER_USER),
                peer_device_uuid: id(PEER_DEVICE),
            }
        }

        let mut doc = PersistedV2State {
            version: STATE_VERSION,
            owner_user_uuid: Some(OWNER.to_owned()),
            material: None,
            sessions: Vec::new(),
            stored_inbound: Vec::new(),
            ratchet_positions: Vec::new(),
            outbox: Vec::new(),
            devices: Vec::new(),
            sealed_identities: Vec::new(),
            pending_rotation: None,
            pending_bootstrap: None,
            applied_epochs: Vec::new(),
            revision_pin: None,
            watermark: None,
            session_metadata: Vec::new(),
            pending_envelope: None,
        };
        assert!(persisted_counts_within_bounds(&doc));

        macro_rules! assert_bounded {
            ($field:ident, $cap:expr, $make:expr) => {{
                doc.$field = (0..$cap).map($make).collect();
                assert!(
                    persisted_counts_within_bounds(&doc),
                    "{} at the bound must be accepted",
                    stringify!($field)
                );
                doc.$field = (0..=$cap).map($make).collect();
                assert!(
                    !persisted_counts_within_bounds(&doc),
                    "{} above the bound must be refused",
                    stringify!($field)
                );
                doc.$field.clear();
            }};
        }

        assert_bounded!(sessions, FSCP_V2_MAX_STORED_SESSIONS, persisted_session);
        assert_bounded!(
            stored_inbound,
            FSCP_V2_MAX_STORED_INBOUND,
            persisted_inbound
        );
        assert_bounded!(
            ratchet_positions,
            FSCP_V2_MAX_RATCHET_POSITIONS,
            persisted_position
        );
        assert_bounded!(outbox, FSCP_V2_MAX_OUTBOX_SENDS, persisted_outbound);
        assert_bounded!(devices, FSCP_V2_MAX_DEVICE_RECORDS, persisted_device);
        assert_bounded!(
            sealed_identities,
            FSCP_V2_MAX_SEALED_IDENTITIES,
            persisted_sealed
        );
        assert_bounded!(applied_epochs, FSCP_V2_MAX_APPLIED_EPOCHS, persisted_epoch);
        assert_bounded!(
            session_metadata,
            FSCP_V2_MAX_SESSION_METADATA,
            persisted_metadata
        );
    }

    #[test]
    fn a_state_above_a_count_bound_is_not_encoded() {
        let store = NativeV2Stores::new(OWNER).expect("store");
        {
            let mut state = store.state.lock().expect("state");
            for index in 0..=FSCP_V2_MAX_STORED_INBOUND {
                let result = StoredInboundResultV2 {
                    keys: InboundReplayKeysV2 {
                        message: MessageReplayKeyV2::new(
                            id(DEVICE),
                            Uuid::from_u128(0x600 + index as u128),
                        ),
                        position: RatchetPositionV2 {
                            session_id: format!("session-{index}"),
                            dh_public: [0x23; 32],
                            n: index as u32,
                        },
                    },
                    padded_plaintext: "{}".to_owned(),
                    plaintext_json: "{}".to_owned(),
                    stored_at_unix_seconds: 1_700_000_000,
                };
                state.stored_inbound.insert(result.keys.message, result);
            }
        }
        assert!(matches!(
            store.export_persisted_json(),
            Err(NativeV2StoreError::PersistedSerialization)
        ));
    }

    #[test]
    fn a_document_above_a_count_bound_is_not_decoded() {
        let store = NativeV2Stores::new(OWNER).expect("store");
        let base: serde_json::Value =
            serde_json::from_str(&store.export_persisted_json().expect("encode")).expect("json");
        let mut entries: Vec<serde_json::Value> = (0..FSCP_V2_MAX_STORED_INBOUND)
            .map(|index| stored_inbound_json(0x500 + index as u128))
            .collect();

        let mut in_bound = base.clone();
        in_bound["storedInbound"] = serde_json::Value::Array(entries.clone());
        let payload = serde_json::to_string(&in_bound).expect("json");
        let decoded = NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes())
            .expect("decode at the bound");
        assert_eq!(
            decoded.state.lock().expect("state").stored_inbound.len(),
            FSCP_V2_MAX_STORED_INBOUND
        );

        let mut over_bound = base;
        entries.push(stored_inbound_json(0xffff));
        over_bound["storedInbound"] = serde_json::Value::Array(entries);
        let payload = serde_json::to_string(&over_bound).expect("json");
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OWNER, payload.as_bytes()),
            Err(NativeV2StoreError::PersistedCorrupt)
        ));
    }

    #[test]
    fn a_document_above_the_byte_bound_is_not_decoded() {
        assert!(state_bytes_within_bounds(FSCP_V2_MAX_STATE_BYTES));
        assert!(!state_bytes_within_bounds(FSCP_V2_MAX_STATE_BYTES + 1));

        let store = NativeV2Stores::new(OWNER).expect("store");
        let encoded = store.export_persisted_json().expect("encode");
        let mut padded = encoded.as_bytes().to_vec();
        padded.resize(FSCP_V2_MAX_STATE_BYTES, b' ');
        assert!(NativeV2Stores::from_persisted_json(OWNER, &padded).is_ok());
        padded.push(b' ');
        assert_eq!(padded.len(), FSCP_V2_MAX_STATE_BYTES + 1);
        assert!(matches!(
            NativeV2Stores::from_persisted_json(OWNER, &padded),
            Err(NativeV2StoreError::PersistedCorrupt)
        ));
    }

    #[test]
    fn an_encoded_document_above_the_byte_bound_is_not_encoded() {
        let store = NativeV2Stores::new(OWNER).expect("store");
        {
            let mut state = store.state.lock().expect("state");
            state.sessions.insert(
                "session-large".to_owned(),
                FscpV2SessionRecordV2 {
                    session_id: "session-large".to_owned(),
                    own_device_uuid: id(DEVICE),
                    role: FscpV2SessionRole::Responder,
                    state: json!("x".repeat(FSCP_V2_MAX_STATE_BYTES)),
                    status: FscpV2SessionStatus::Ready,
                    consecutive_key_mismatches: 0,
                },
            );
        }
        assert!(state_counts_within_bounds(
            &store.state.lock().expect("state")
        ));
        assert!(matches!(
            store.export_persisted_json(),
            Err(NativeV2StoreError::PersistedSerialization)
        ));
    }
}
