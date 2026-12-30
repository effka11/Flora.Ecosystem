//! `DeviceToDeviceRecoveryEnvelope` v2 (`fscp_v2.md` §10.4; D14/D30/D61/D64/D65/D67).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{AeadParamsDto, HybridPublicKeyV2Dto, HybridSignatureV2Dto};

/// Trusted-device recovery envelope v2.
///
/// G1/G2 принимают только single-envelope: `subsetCount = 1`, `subsetIndex = 0`,
/// `subsetKeyEpochIds == transferredKeyEpochIds` (D67); `subsetCount > 1` →
/// `messaging.e2e.devices.recover_key_envelope_invalid`, D64 subsets — post-G2.
/// `transferredKeyEpochIds` — полный набор (≤ 64, sorted, unique),
/// `subsetKeyEpochIds` — epoch этого envelope; пустые списки запрещены.
/// Envelope ≤ `FSCP_V2_MAX_D2D_ENVELOPE_BYTES` (4 MiB), plaintext одного epoch ≤
/// `FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES` (2 MiB; D61/D65).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceToDeviceRecoveryEnvelopeV2Dto {
    pub version: i32,
    pub recovery_request_id: Uuid,
    pub user_uuid: Uuid,
    pub source_device_uuid: Uuid,
    pub target_device_uuid: Uuid,
    /// `deviceKeyId` target-устройства (замена v1 `targetAgreementPublicKeyId`).
    pub target_device_key_id: Uuid,
    pub transferred_key_epoch_ids: Vec<Uuid>,
    pub subset_key_epoch_ids: Vec<Uuid>,
    pub subset_index: u32,
    pub subset_count: u32,
    pub ephemeral_public_key_base64_url: String,
    pub kem_ciphertext_base64_url: String,
    pub salt_base64_url: String,
    pub aead: AeadParamsDto,
    pub ciphertext_base64_url: String,
    pub source_signing_public_key: HybridPublicKeyV2Dto,
    pub source_device_signature: HybridSignatureV2Dto,
}
