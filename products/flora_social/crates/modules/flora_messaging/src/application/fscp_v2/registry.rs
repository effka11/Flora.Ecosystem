//! FCS-2 registry-правила: сравнение signed bundle по security-полям (§3.2/D42),
//! pending cap 16 / TTL 24 h (§3.3) и разбор полей published bundle.
//!
//! Здесь нет SQL и HTTP: только чистые функции над `serde_json::Value` и записями
//! порта, поэтому правила проверяются без PostgreSQL.

use flora_messaging_contracts::{
    EpochStatusV2, FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH, FSCP_V2_PENDING_DEVICE_TTL_SECONDS,
};
use fscp_core::v2::ids::decode_base64url_strict_v2;
use serde_json::Value;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::application::fscp_v2::types::FscpV2PendingDevice;

/// Security-поля bucket'а §3.2: различие любого из них — другой device bundle,
/// а не «более старая revision». `previewKey`, `bundleRevision`,
/// `deviceSignature`, `accountIdentity.signature` и `oneTimePreKeys` исключены.
const BUNDLE_SECURITY_FIELDS: [&str; 10] = [
    "deviceKeyId",
    "userUuid",
    "deviceUuid",
    "keyEpochId",
    "identityDhPublicKeyBase64Url",
    "signingEd25519PublicKeyBase64Url",
    "signingMlDsa65PublicKeyBase64Url",
    "signedPreKeyId",
    "signedPreKeyDhPublicKeyBase64Url",
    "signedPreKeyMlKemPublicKeyBase64Url",
];

/// Итог pending-адмиссии: сверх cap — `devices.pending_limit_exceeded`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingAdmission {
    Allowed,
    /// Истёкшие pending reaped перед подсчётом.
    AllowedAfterReaping(Vec<Uuid>),
    LimitExceeded,
}

/// Parse published bundle JSON.
pub fn bundle_value(bundle_canonical_json: &str) -> Result<Value, String> {
    serde_json::from_str(bundle_canonical_json)
        .map_err(|e| format!("FCS-2 bundle: невалидный JSON: {e}"))
}

fn string_field<'a>(bundle: &'a Value, field: &'static str) -> Result<&'a str, String> {
    bundle
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("FCS-2 bundle: нет строкового поля {field}"))
}

/// Гибридные signing keys устройства (decoded) для §7.13 registry comparison.
pub fn bundle_signing_keys(bundle: &Value) -> Result<(Vec<u8>, Vec<u8>), String> {
    let ed25519 =
        decode_base64url_strict_v2(string_field(bundle, "signingEd25519PublicKeyBase64Url")?)?;
    let ml_dsa =
        decode_base64url_strict_v2(string_field(bundle, "signingMlDsa65PublicKeyBase64Url")?)?;
    Ok((ed25519, ml_dsa))
}

/// Account identity keys bundle (обе половины, D54).
pub fn bundle_account_identity_keys(bundle: &Value) -> Result<(String, String), String> {
    let identity = bundle
        .get("accountIdentity")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            "FCS-2 bundle: нет accountIdentity (active bundle обязателен)".to_string()
        })?;
    let ed25519 = identity
        .get("ed25519PublicKeyBase64Url")
        .and_then(Value::as_str)
        .ok_or_else(|| "FCS-2 bundle: нет accountIdentity.ed25519PublicKeyBase64Url".to_string())?;
    let ml_dsa = identity
        .get("mlDsa65PublicKeyBase64Url")
        .and_then(Value::as_str)
        .ok_or_else(|| "FCS-2 bundle: нет accountIdentity.mlDsa65PublicKeyBase64Url".to_string())?;
    Ok((ed25519.to_string(), ml_dsa.to_string()))
}

/// `signedPreKeyId` published bundle.
pub fn bundle_signed_pre_key_id(bundle: &Value) -> Result<Uuid, String> {
    let raw = string_field(bundle, "signedPreKeyId")?;
    Uuid::parse_str(raw).map_err(|_| "FCS-2 bundle: невалидный signedPreKeyId".to_string())
}

/// Все `preKeyId` опубликованного пула (публичные половины).
pub fn bundle_one_time_pre_key_ids(bundle: &Value) -> Result<Vec<Uuid>, String> {
    let keys = bundle
        .get("oneTimePreKeys")
        .and_then(Value::as_array)
        .ok_or_else(|| "FCS-2 bundle: oneTimePreKeys не массив".to_string())?;
    let mut ids = Vec::with_capacity(keys.len());
    for key in keys {
        let raw = key
            .get("preKeyId")
            .and_then(Value::as_str)
            .ok_or_else(|| "FCS-2 bundle: нет oneTimePreKeys[].preKeyId".to_string())?;
        let id =
            Uuid::parse_str(raw).map_err(|_| "FCS-2 bundle: невалидный preKeyId".to_string())?;
        if ids.contains(&id) {
            return Err("FCS-2 bundle: duplicate preKeyId".to_string());
        }
        ids.push(id);
    }
    Ok(ids)
}

/// Сравнение bundle по security-полям §3.2 (без пула/подписей/revision/preview).
#[must_use]
pub fn security_fields_equal(left: &Value, right: &Value) -> bool {
    if !BUNDLE_SECURITY_FIELDS
        .iter()
        .all(|field| left.get(*field).is_some() && left.get(*field) == right.get(*field))
    {
        return false;
    }
    let (Some(left_account), Some(right_account)) =
        (left.get("accountIdentity"), right.get("accountIdentity"))
    else {
        return false;
    };
    ["ed25519PublicKeyBase64Url", "mlDsa65PublicKeyBase64Url"]
        .iter()
        .all(|field| {
            left_account.get(*field).is_some()
                && left_account.get(*field) == right_account.get(*field)
        })
}

/// Device-поля §3.2 без `accountIdentity` (pending bundle их не несёт):
/// `deviceKeyId`/user/device/epoch, identity DH, оба signing key, signed pre-key.
#[must_use]
pub fn bundle_device_fields_equal(left: &Value, right: &Value) -> bool {
    BUNDLE_SECURITY_FIELDS
        .iter()
        .all(|field| left.get(*field).is_some() && left.get(*field) == right.get(*field))
}

/// Обе половины `accountIdentity` совпадают; `false` — rebind (D54).
#[must_use]
pub fn bundle_account_identity_equal(left: &Value, right: &Value) -> bool {
    let (Ok(left), Ok(right)) = (
        bundle_account_identity_keys(left),
        bundle_account_identity_keys(right),
    ) else {
        return false;
    };
    left == right
}

/// `status` v2 epoch-строки для SQL (§10.1 wire-значения).
#[must_use]
pub fn epoch_status_str(status: EpochStatusV2) -> &'static str {
    match status {
        EpochStatusV2::Active => "active",
        EpochStatusV2::Locked => "locked",
        EpochStatusV2::Recovered => "recovered",
        EpochStatusV2::Retired => "retired",
    }
}

/// Обратный разбор DB-значения `user_e2e_key_epochs_v2.status`.
#[must_use]
pub fn parse_epoch_status(raw: &str) -> Option<EpochStatusV2> {
    match raw {
        "active" => Some(EpochStatusV2::Active),
        "locked" => Some(EpochStatusV2::Locked),
        "recovered" => Some(EpochStatusV2::Recovered),
        "retired" => Some(EpochStatusV2::Retired),
        _ => None,
    }
}

/// Pending cap 16 / TTL 24 h: истёкшие устройства не занимают слот (§3.3).
#[must_use]
pub fn pending_admission(pending: &[FscpV2PendingDevice], now: OffsetDateTime) -> PendingAdmission {
    let ttl =
        Duration::seconds(i64::try_from(FSCP_V2_PENDING_DEVICE_TTL_SECONDS).unwrap_or(i64::MAX));
    let mut stale = Vec::new();
    let mut live = 0_usize;
    for device in pending {
        if device.created_at + ttl <= now {
            stale.push(device.device_uuid);
        } else {
            live += 1;
        }
    }
    if live >= FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH {
        return PendingAdmission::LimitExceeded;
    }
    if stale.is_empty() {
        PendingAdmission::Allowed
    } else {
        stale.sort_unstable();
        PendingAdmission::AllowedAfterReaping(stale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle() -> Value {
        serde_json::json!({
            "version": 2,
            "bundleRevision": 3,
            "deviceKeyId": "a0daff2d-6da9-5079-b08c-b1ab5f573035",
            "userUuid": "11111111-1111-4111-8111-111111111111",
            "deviceUuid": "22222222-2222-4222-8222-222222222222",
            "keyEpochId": "33333333-3333-4333-8333-333333333333",
            "identityDhPublicKeyBase64Url": "g_jWNSXA3DJqos5KdgmLeKLpdXAyRvfKs28F7l5b-kY",
            "signingEd25519PublicKeyBase64Url": "5zFc9s0_6cY1eUMC4Y1RNMOOnfhnUYilQrYeZCmUI38",
            "signingMlDsa65PublicKeyBase64Url": "5zFc9s0_6cY1eUMC4Y1RNMOOnfhnUYilQrYeZCmUI38",
            "signedPreKeyId": "55555555-5555-4555-8555-555555555555",
            "signedPreKeyDhPublicKeyBase64Url": "g_jWNSXA3DJqos5KdgmLeKLpdXAyRvfKs28F7l5b-kY",
            "signedPreKeyMlKemPublicKeyBase64Url": "te2KGWKu5adkCfLYat6N03_Nr0xl7vQXRJ2v9fdxPTT",
            "oneTimePreKeys": [{ "preKeyId": "66666666-6666-4666-8666-666666666666" }],
            "previewKey": null,
            "accountIdentity": {
                "ed25519PublicKeyBase64Url": "Il6WLXcKManeB7xNHoWVL4Fwx1CmgJ05nWtYQM2bUA4",
                "mlDsa65PublicKeyBase64Url": "I9uFKeMHRjU3GbS9H97Ms_lZbat9ZfaSZQewfQwI2m0",
                "signature": { "ed25519Base64Url": "x", "mlDsa65Base64Url": "y" }
            },
            "deviceSignature": { "ed25519Base64Url": "x", "mlDsa65Base64Url": "y" }
        })
    }

    #[test]
    fn security_comparison_ignores_pool_revision_preview_and_signatures() {
        let left = bundle();
        let mut right = bundle();
        right["bundleRevision"] = serde_json::json!(9);
        right["oneTimePreKeys"] = serde_json::json!([]);
        right["previewKey"] = serde_json::json!({ "keyId": "1" });
        right["deviceSignature"] =
            serde_json::json!({ "ed25519Base64Url": "", "mlDsa65Base64Url": "" });
        assert!(security_fields_equal(&left, &right));
    }

    #[test]
    fn security_comparison_rejects_any_security_field_or_identity_change() {
        for field in [
            "deviceKeyId",
            "userUuid",
            "deviceUuid",
            "keyEpochId",
            "identityDhPublicKeyBase64Url",
            "signingEd25519PublicKeyBase64Url",
            "signedPreKeyId",
            "signedPreKeyDhPublicKeyBase64Url",
            "signedPreKeyMlKemPublicKeyBase64Url",
        ] {
            let left = bundle();
            let mut right = bundle();
            right[field] = serde_json::json!("different");
            assert!(!security_fields_equal(&left, &right), "{field}");
        }
        let left = bundle();
        let mut right = bundle();
        right["accountIdentity"]["mlDsa65PublicKeyBase64Url"] = serde_json::json!("other");
        assert!(!security_fields_equal(&left, &right));
    }

    #[test]
    fn pending_cap_is_sixteen_live_devices() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp");
        let devices: Vec<FscpV2PendingDevice> = (0..16)
            .map(|index| FscpV2PendingDevice {
                device_uuid: Uuid::from_u128(u128::try_from(index).expect("index") + 1),
                created_at: now,
            })
            .collect();
        // 16 живых — уже предел: 17-е устройство отклоняется.
        assert_eq!(
            pending_admission(&devices, now),
            PendingAdmission::LimitExceeded
        );
        assert_eq!(
            pending_admission(&devices[..15], now),
            PendingAdmission::Allowed
        );
        let mut seventeen = devices;
        seventeen.push(FscpV2PendingDevice {
            device_uuid: Uuid::from_u128(99),
            created_at: now,
        });
        assert_eq!(
            pending_admission(&seventeen, now),
            PendingAdmission::LimitExceeded
        );
    }

    #[test]
    fn pending_ttl_is_24h_and_reaped_devices_free_a_slot() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp");
        let ttl =
            Duration::seconds(i64::try_from(FSCP_V2_PENDING_DEVICE_TTL_SECONDS).expect("ttl"));
        let stale = FscpV2PendingDevice {
            device_uuid: Uuid::from_u128(1),
            created_at: now - ttl,
        };
        assert_eq!(
            pending_admission(std::slice::from_ref(&stale), now),
            PendingAdmission::AllowedAfterReaping(vec![stale.device_uuid])
        );
        let fresh = FscpV2PendingDevice {
            device_uuid: Uuid::from_u128(2),
            created_at: now - ttl + Duration::seconds(1),
        };
        assert_eq!(
            pending_admission(std::slice::from_ref(&fresh), now),
            PendingAdmission::Allowed
        );
    }

    #[test]
    fn published_bundle_fields_round_trip() {
        let bundle = bundle();
        assert_eq!(
            bundle_signed_pre_key_id(&bundle).expect("signed"),
            Uuid::parse_str("55555555-5555-4555-8555-555555555555").expect("uuid")
        );
        assert_eq!(
            bundle_one_time_pre_key_ids(&bundle).expect("pool"),
            vec![Uuid::parse_str("66666666-6666-4666-8666-666666666666").expect("uuid")]
        );
        assert!(bundle_signing_keys(&bundle).is_ok());
        assert!(bundle_account_identity_keys(&bundle).is_ok());
    }
}
