//! Organizer v2 owner device-registry read port over Messaging-owned state
//! (`fscp_v2.md` §13; task `FCS2-4c-organizer`).
//!
//! `flora-chat-organizer` never reads Messaging tables: it asks this port for
//! the owner's current primary v2 epoch, the epoch account identity and the
//! active `UserDeviceKey` v2 public halves of that epoch.
//!
//! The port is read-only and returns public material only — no private key, no
//! ciphertext, no wire. A registry row that cannot be mapped (missing signature
//! keys, malformed bundle) fails closed with an `Err`, so the organizer write
//! is refused instead of stored unchecked.

use flora_chat_organizer_contracts::{
    BoxFuture, OrganizerDeviceKeysV2, OrganizerDeviceRegistryPort, OrganizerOwnerRegistryV2,
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::application::fscp_v2::registry;

/// `OrganizerDeviceRegistryPort` over `user_e2e_key_epochs_v2` +
/// `user_device_keys_v2`.
pub struct FscpV2OrganizerDeviceRegistry {
    pool: PgPool,
}

impl FscpV2OrganizerDeviceRegistry {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl OrganizerDeviceRegistryPort for FscpV2OrganizerDeviceRegistry {
    fn owner_primary_registry(
        &self,
        owner_user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<OrganizerOwnerRegistryV2>, String>> {
        Box::pin(async move {
            let epoch = sqlx::query_as::<_, (Uuid, String, String)>(
                r#"
                SELECT key_epoch_id,
                       epoch_account_identity_public_key_base64_url,
                       epoch_account_identity_ml_dsa65_public_key_base64_url
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND is_primary AND status = 'active'
                "#,
            )
            .bind(owner_user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            let Some((key_epoch_id, epoch_ed25519, epoch_ml_dsa65)) = epoch else {
                return Ok(None);
            };

            let rows = sqlx::query_as::<_, (Uuid, Uuid, String)>(
                r#"
                SELECT device_uuid, device_key_id, bundle_canonical_json
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND status = 'active'
                ORDER BY device_uuid, device_key_id
                "#,
            )
            .bind(owner_user_uuid)
            .bind(key_epoch_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| error.to_string())?;

            let mut active_devices = Vec::with_capacity(rows.len());
            for (device_uuid, device_key_id, bundle_json) in rows {
                let device = device_keys_from_bundle(&bundle_json)?;
                // The indexed columns are the lookup authority; a bundle that
                // disagrees with its own row is a registry inconsistency.
                if device.device_uuid != device_uuid || device.device_key_id != device_key_id {
                    return Err("device bundle: identity differs from the registry row".into());
                }
                active_devices.push(device);
            }
            Ok(Some(OrganizerOwnerRegistryV2 {
                owner_user_uuid,
                key_epoch_id,
                epoch_account_identity_ed25519_public_key_base64_url: epoch_ed25519,
                epoch_account_identity_ml_dsa65_public_key_base64_url: epoch_ml_dsa65,
                active_devices,
            }))
        })
    }
}

/// Map a published active `UserDeviceKey` v2 bundle to the organizer port DTO.
///
/// # Errors
///
/// `Err` when the stored bundle cannot be mapped; the organizer write then
/// fails closed instead of accepting an unverifiable device set.
fn device_keys_from_bundle(bundle_json: &str) -> Result<OrganizerDeviceKeysV2, String> {
    let bundle = registry::bundle_value(bundle_json)?;
    let device_uuid = bundle
        .get("deviceUuid")
        .and_then(serde_json::Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or_else(|| "device bundle: deviceUuid".to_string())?;
    let device_key_id = bundle
        .get("deviceKeyId")
        .and_then(serde_json::Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or_else(|| "device bundle: deviceKeyId".to_string())?;
    let signed_pre_key_dh_public_key_base64_url =
        bundle_string(&bundle, "signedPreKeyDhPublicKeyBase64Url")?;
    let signed_pre_key_ml_kem_public_key_base64_url =
        bundle_string(&bundle, "signedPreKeyMlKemPublicKeyBase64Url")?;
    let signing_ed25519_public_key_base64_url =
        bundle_string(&bundle, "signingEd25519PublicKeyBase64Url")?;
    let signing_ml_dsa65_public_key_base64_url =
        bundle_string(&bundle, "signingMlDsa65PublicKeyBase64Url")?;
    let (
        account_identity_ed25519_public_key_base64_url,
        account_identity_ml_dsa65_public_key_base64_url,
    ) = registry::bundle_account_identity_keys(&bundle)?;
    Ok(OrganizerDeviceKeysV2 {
        device_uuid,
        device_key_id,
        signed_pre_key_dh_public_key_base64_url,
        signed_pre_key_ml_kem_public_key_base64_url,
        signing_ed25519_public_key_base64_url,
        signing_ml_dsa65_public_key_base64_url,
        account_identity_ed25519_public_key_base64_url,
        account_identity_ml_dsa65_public_key_base64_url,
    })
}

fn bundle_string(bundle: &serde_json::Value, field: &str) -> Result<String, String> {
    bundle
        .get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("device bundle: {field}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORGANIZER_GOLDEN: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tools/fscp_harness/goldens/organizer_v2.json"
    ));

    fn golden_bundle() -> (serde_json::Value, String) {
        let golden: serde_json::Value =
            serde_json::from_str(ORGANIZER_GOLDEN).expect("organizer golden");
        let bundle = golden["ownerBundles"][0]["bundle"].clone();
        let json = serde_json::to_string(&bundle).expect("bundle json");
        (bundle, json)
    }

    #[test]
    fn golden_bundle_maps_to_the_port_dto() {
        let (bundle, json) = golden_bundle();
        let device = device_keys_from_bundle(&json).expect("mapped");
        assert_eq!(
            device.device_uuid.to_string(),
            bundle["deviceUuid"].as_str().unwrap()
        );
        assert_eq!(
            device.device_key_id.to_string(),
            bundle["deviceKeyId"].as_str().unwrap()
        );
        assert_eq!(
            device.signed_pre_key_dh_public_key_base64_url,
            bundle["signedPreKeyDhPublicKeyBase64Url"].as_str().unwrap()
        );
        assert_eq!(
            device.signing_ml_dsa65_public_key_base64_url,
            bundle["signingMlDsa65PublicKeyBase64Url"].as_str().unwrap()
        );
        assert_eq!(
            device.account_identity_ed25519_public_key_base64_url,
            bundle["accountIdentity"]["ed25519PublicKeyBase64Url"]
                .as_str()
                .unwrap()
        );
    }

    #[test]
    fn port_dto_debug_redacts_key_material() {
        let (_, json) = golden_bundle();
        let device = device_keys_from_bundle(&json).expect("mapped");
        let rendered = format!("{device:?}");
        assert!(rendered.contains("<redacted>"));
        assert!(!rendered.contains(&device.signing_ed25519_public_key_base64_url[..16]));
    }

    #[test]
    fn unmappable_bundle_fails_closed() {
        assert!(device_keys_from_bundle("not json").is_err());
        assert!(device_keys_from_bundle(r#"{"deviceUuid":"not-a-uuid"}"#).is_err());
        let (_, json) = golden_bundle();
        let mut bundle: serde_json::Value = serde_json::from_str(&json).unwrap();
        bundle
            .as_object_mut()
            .unwrap()
            .remove("signedPreKeyMlKemPublicKeyBase64Url");
        assert!(device_keys_from_bundle(&serde_json::to_string(&bundle).unwrap()).is_err());
    }
}
