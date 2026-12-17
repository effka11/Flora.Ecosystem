//! Device keys v2, approve v2 и pre-key lease (`fscp_v2.md` §3.2–§3.4, §7;
//! D27/D30/D39/D42/D43/D54/D55/D63).
//!
//! Все имена полей — точные wire-имена §3.2: `serde(rename_all = "camelCase")`
//! даёт `signingEd25519PublicKeyBase64Url`, `signedPreKeyMlKemPublicKeyBase64Url`,
//! `accountIdentityMlDsa65PublicKeyBase64Url` и т. д.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Гибридная подпись Ed25519 + ML-DSA-65 (`ed25519Base64Url`/`mlDsa65Base64Url`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HybridSignatureV2Dto {
    pub ed25519_base64_url: String,
    pub ml_dsa65_base64_url: String,
}

/// Пара гибридных публичных ключей подписи (`ed25519Base64Url`/`mlDsa65Base64Url`).
///
/// Отдельный тип от [`HybridSignatureV2Dto`] с теми же именами полей: семантика
/// (публичный ключ, не подпись) не должна теряться в принимающем коде.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HybridPublicKeyV2Dto {
    pub ed25519_base64_url: String,
    pub ml_dsa65_base64_url: String,
}

/// Account identity пары §3.1: обе публичные половины и их подпись устройству.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountIdentityV2Dto {
    pub ed25519_public_key_base64_url: String,
    pub ml_dsa65_public_key_base64_url: String,
    pub signature: HybridSignatureV2Dto,
}

/// Один one-time pre-key (`X25519 + ML-KEM-768`); пул ≤ 48 на bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OneTimePreKeyV2Dto {
    pub pre_key_id: Uuid,
    pub dh_public_key_base64_url: String,
    pub ml_kem_public_key_base64_url: String,
}

/// Installation preview key (`X25519 + ML-KEM-768`, §14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewKeyV2Dto {
    pub key_id: Uuid,
    pub dh_public_key_base64_url: String,
    pub ml_kem_public_key_base64_url: String,
}

/// Опубликованный `UserDeviceKey` v2 в подписанной форме §3.2.
///
/// `status` (`pending|active|revoked`) — server-side lifecycle и в подписанный
/// bundle не входит (§3.2); API отдаёт его отдельно — см.
/// [`UserDeviceKeyV2RecordDto`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDeviceKeyV2Dto {
    pub version: i32,
    /// Монотонный `u64`, первый bundle — `1` (D42).
    pub bundle_revision: u64,
    pub device_key_id: Uuid,
    pub user_uuid: Uuid,
    pub device_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub identity_dh_public_key_base64_url: String,
    pub signing_ed25519_public_key_base64_url: String,
    pub signing_ml_dsa65_public_key_base64_url: String,
    pub signed_pre_key_id: Uuid,
    pub signed_pre_key_dh_public_key_base64_url: String,
    pub signed_pre_key_ml_kem_public_key_base64_url: String,
    pub one_time_pre_keys: Vec<OneTimePreKeyV2Dto>,
    /// Всегда присутствует: объект или `null` (D28/D39). `null` — устройство без
    /// preview (web); `null` входит в canonical bundle и обе подписи.
    pub preview_key: Option<PreviewKeyV2Dto>,
    pub device_signature: HybridSignatureV2Dto,
    /// `pending` bundle: поле отсутствует (не `null`) — есть только `deviceSignature`
    /// (D30). `active` bundle: обе половины + `signature` (D54).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_identity: Option<AccountIdentityV2Dto>,
}

/// Server-side lifecycle устройства; не входит в подписанный bundle (§3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKeyStatusV2 {
    Pending,
    Active,
    Revoked,
}

/// Ответ devices API: подписанный bundle + отдельный server-side lifecycle и метки времени.
///
/// Bundle поля развёрнуты на верхнем уровне (как v1 `DeviceKeyEntryDto`); подпись
/// проверяется на точной копии этого объекта, а сравнение с registry исключает
/// `oneTimePreKeys` (§3.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDeviceKeyV2RecordDto {
    #[serde(flatten)]
    pub bundle: UserDeviceKeyV2Dto,
    pub status: DeviceKeyStatusV2,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<String>,
}

/// Тело `GET .../epochs/{keyEpochId}/devices/{deviceId}/pre-key` (D63).
///
/// Все четыре поля обязательны; `recipientDeviceKeyId` — запрошенный `deviceKeyId`
/// из §4 step 0; `idempotencyKey` возвращает тот же lease/OPK (D43).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreKeyLeaseRequestV2Dto {
    pub recipient_user_uuid: Uuid,
    pub recipient_device_uuid: Uuid,
    pub recipient_device_key_id: Uuid,
    pub idempotency_key: Uuid,
}

/// Lease descriptor §3.3: `leaseId` — opaque idempotency handle, не trust anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreKeyLeaseDescriptorV2Dto {
    pub lease_id: Uuid,
    pub reserved_by_device_uuid: Uuid,
    pub expires_at: String,
    pub pre_key_id: Uuid,
}

/// Lease response §3.3: published active bundle в подписанной форме §3.2 (полный
/// `oneTimePreKeys`) + descriptor. Bundle и OPK обязаны быть из одной выдачи.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreKeyLeaseResponseV2Dto {
    pub device_key_bundle: UserDeviceKeyV2Dto,
    pub lease: PreKeyLeaseDescriptorV2Dto,
}

/// Состояния single-OPK lease (§3.3): `reserved → discarded` по TTL 600 s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreKeyStateV2 {
    Available,
    Reserved,
    Consumed,
    Discarded,
}

/// Серверная строка состояния OPK/replay (§3.3/§7): не клиентский trust anchor.
///
/// `consumed` допускает повторное использование только тем же
/// `consumedSenderDeviceUuid`/`consumedSessionId` (`consumedSessionId` — `sessionIdBase64Url`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreKeyLeaseStateV2Dto {
    pub pre_key_id: Uuid,
    pub recipient_device_key_id: Uuid,
    pub state: PreKeyStateV2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reserved_by_device_uuid: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumed_sender_device_uuid: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumed_session_id: Option<String>,
    pub updated_at: String,
}

/// One active device reference of a recipient's primary epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDeviceRefV2Dto {
    pub device_uuid: Uuid,
    pub device_key_id: Uuid,
}

/// Response of `GET .../e2e/users/{userUuid}/devices` (fcs2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDevicesV2Dto {
    /// Current v2 primary epoch; `None` when the account has no v2 epoch yet.
    pub primary_key_epoch_id: Option<Uuid>,
    /// Active devices of that epoch (empty without a primary epoch).
    pub devices: Vec<UserDeviceRefV2Dto>,
}

/// Response of `GET .../e2e/epochs/{keyEpochId}/pending-devices` (fcs2):
/// pending devices of the caller's own account in one epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDevicesV2Dto {
    /// Pending devices sorted by `deviceUuid`; empty when the account has no
    /// pending rows for that epoch.
    pub devices: Vec<UserDeviceRefV2Dto>,
    /// Pending devices of the same epoch that currently hold a live
    /// auto-approve consent, sorted by `deviceUuid`. `#[serde(default)]` keeps
    /// older payloads (without the field) readable as an empty list.
    #[serde(default)]
    pub auto_approve_device_uuids: Vec<Uuid>,
}

/// Body of `POST .../epochs/{keyEpochId}/devices/{deviceUuid}/auto-approve-consent`
/// (fcs2): an opaque Auth-issued step-up token.
///
/// `deny_unknown_fields` and the non-blank check keep the body closed: unknown
/// keys, a missing `stepUpToken` and a blank token are rejected with `400`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutoApproveConsentV2RequestDto {
    #[serde(deserialize_with = "deserialize_non_blank_step_up_token")]
    pub step_up_token: String,
}

fn deserialize_non_blank_step_up_token<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let token = String::deserialize(deserializer)?;
    if token.trim().is_empty() {
        return Err(serde::de::Error::custom("stepUpToken must not be empty"));
    }
    Ok(token)
}

/// Approve v2 (`fscp_v2.md` §3.4; e2e_security.md §Devices; D30).
///
/// Canonical payload `flora.messaging.device-approve.v2 | userUuid | keyEpochId |
/// newDeviceUuid | approvingDeviceUuid | newDeviceKeyId |
/// newDeviceSigningEd25519PublicKey | newDeviceSigningMlDsa65PublicKey`.
/// Обе подписи обязательны; одной Ed25519-половины недостаточно.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApproveDeviceV2RequestDto {
    pub approving_device_uuid: Uuid,
    /// Ed25519-половина approve-подписи (v1 имя поля сохраняется).
    pub approval_signature_base64_url: String,
    pub approval_ml_dsa65_signature_base64_url: String,
    pub new_device_key_id: Uuid,
    pub new_device_signing_ed25519_public_key_base64_url: String,
    pub new_device_signing_ml_dsa65_public_key_base64_url: String,
}
