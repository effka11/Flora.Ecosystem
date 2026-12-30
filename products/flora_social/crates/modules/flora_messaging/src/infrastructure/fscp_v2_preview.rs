//! Preview v2 read ports over Messaging-owned state (`fscp_v2.md` §14; task `FCS2-4a`).
//!
//! `flora-notifications` never reads Messaging tables: it asks these two ports.
//!
//! * [`FscpV2MessageWireDigestPort`] returns the §14.1 digest, participants and
//!   the active registry sender signing keys of the referenced exact wire. The
//!   wire itself stays inside Messaging.
//! * [`FscpV2PreviewKeyRegistry`] returns the active `UserDeviceKey.previewKey`
//!   of a recipient installation; `previewKey: null` is `Absent` (D39), never a
//!   legacy `user_push_tokens` capability row.

use std::collections::HashMap;

use flora_messaging_contracts::{
    ActivePreviewKeyV2, BoxFuture, MessageWireDigestPort, MessageWireDigestV2,
    PreviewKeyRegistryPort, PreviewKeyV2Dto,
};
use fscp_core::v2::envelope::parse_fscp2_wire_v2;
use fscp_core::v2::ids::encode_base64url_v2;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::application::fscp_v2::registry;

/// `MessageWireDigestPort` over `user_message_send_replays_v2` +
/// `user_device_keys_v2`.
///
/// §14.1 step 5: a stored wire that no longer parses, a hash mismatch or a
/// non-v2 wire is not an error — the lookup returns `Ok(None)` so Notifications
/// falls back to the generic push. `Err` is reserved for database failures.
pub struct FscpV2MessageWireDigestPort {
    pool: PgPool,
}

impl FscpV2MessageWireDigestPort {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl MessageWireDigestPort for FscpV2MessageWireDigestPort {
    fn message_wire_digest(
        &self,
        sender_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<MessageWireDigestV2>, String>> {
        Box::pin(async move {
            // §7.7 replay key scopes the lookup to the authenticated sender.
            let row = sqlx::query(
                r#"
                SELECT replay.receiver_user_uuid, replay.wire_sha256,
                       message.encrypted_for_receiver
                FROM flora_core.user_message_send_replays_v2 AS replay
                JOIN flora_core.user_messages AS message
                  ON message.message_uuid = replay.persisted_message_uuid
                WHERE replay.sender_user_uuid = $1
                  AND replay.wire_message_uuid = $2
                "#,
            )
            .bind(sender_user_uuid)
            .bind(wire_message_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            let Some(row) = row else {
                return Ok(None);
            };
            let stored_sha: Vec<u8> = row.try_get("wire_sha256").map_err(|e| e.to_string())?;
            let receiver_user_uuid: Uuid = row
                .try_get("receiver_user_uuid")
                .map_err(|e| e.to_string())?;
            let wire: String = row
                .try_get("encrypted_for_receiver")
                .map_err(|e| e.to_string())?;

            let Some(stored) =
                stored_wire_v2(sender_user_uuid, wire_message_uuid, &wire, &stored_sha)
            else {
                return Ok(None);
            };

            // Registry authority (§7.13): the active key of the referenced
            // sender device — not the envelope copy.
            let bundle_json: Option<String> = sqlx::query_scalar(
                r#"
                SELECT bundle_canonical_json
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                  AND status = 'active'
                "#,
            )
            .bind(sender_user_uuid)
            .bind(stored.key_epoch_id)
            .bind(stored.sender_device_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            let Some(bundle_json) = bundle_json else {
                // The referencing device is no longer active: no preview authority.
                return Ok(None);
            };
            let Ok(bundle) = registry::bundle_value(&bundle_json) else {
                tracing::warn!(
                    %sender_user_uuid,
                    %wire_message_uuid,
                    "preview digest port: sender bundle is not a JSON object; generic push"
                );
                return Ok(None);
            };
            let Ok((ed25519, ml_dsa65)) = registry::bundle_signing_keys(&bundle) else {
                tracing::warn!(
                    %sender_user_uuid,
                    %wire_message_uuid,
                    "preview digest port: sender bundle has no signing keys; generic push"
                );
                return Ok(None);
            };

            Ok(Some(MessageWireDigestV2 {
                message_uuid: wire_message_uuid,
                conversation_uuid: stored.conversation_uuid,
                sender_user_uuid,
                recipient_user_uuid: receiver_user_uuid,
                sender_device_uuid: stored.sender_device_uuid,
                sender_signing_ed25519_public_key_base64_url: encode_base64url_v2(&ed25519),
                sender_signing_ml_dsa65_public_key_base64_url: encode_base64url_v2(&ml_dsa65),
                wire_sha256_base64_url: stored.wire_sha256_base64_url,
            }))
        })
    }
}

/// Parsed §14.1 reference from a stored exact wire.
struct StoredWireV2 {
    conversation_uuid: Uuid,
    sender_device_uuid: Uuid,
    key_epoch_id: Uuid,
    wire_sha256_base64_url: String,
}

/// Pure §14.1 mapping of a stored wire to its digest reference.
///
/// `None` covers every non-DB failure (hash mismatch, non-v2/unparseable wire,
/// lookup-key mismatch) — Notifications turns that into the generic push. Only
/// SQL failures surface as `Err` from the port.
fn stored_wire_v2(
    sender_user_uuid: Uuid,
    wire_message_uuid: Uuid,
    wire: &str,
    stored_sha: &[u8],
) -> Option<StoredWireV2> {
    let digest = Sha256::digest(wire.as_bytes());
    if stored_sha != digest.as_slice() {
        tracing::warn!(
            %sender_user_uuid,
            %wire_message_uuid,
            "preview digest port: stored wire sha256 mismatch; generic push"
        );
        return None;
    }
    let Ok(envelope) = parse_fscp2_wire_v2(wire) else {
        tracing::warn!(
            %sender_user_uuid,
            %wire_message_uuid,
            "preview digest port: stored wire is not a v2 envelope; generic push"
        );
        return None;
    };
    if envelope.sender_user_uuid != sender_user_uuid || envelope.message_uuid != wire_message_uuid {
        tracing::warn!(
            %sender_user_uuid,
            %wire_message_uuid,
            "preview digest port: stored wire does not match the lookup key; generic push"
        );
        return None;
    }
    Some(StoredWireV2 {
        conversation_uuid: envelope.conversation_uuid,
        sender_device_uuid: envelope.sender_device_uuid,
        key_epoch_id: envelope.key_epoch_id,
        wire_sha256_base64_url: encode_base64url_v2(&digest),
    })
}

/// `PreviewKeyRegistryPort` over `user_device_keys_v2.previewKey`.
pub struct FscpV2PreviewKeyRegistry {
    pool: PgPool,
}

impl FscpV2PreviewKeyRegistry {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl PreviewKeyRegistryPort for FscpV2PreviewKeyRegistry {
    fn active_preview_key(
        &self,
        user_uuid: Uuid,
        installation_uuid: Uuid,
    ) -> BoxFuture<'_, Result<ActivePreviewKeyV2, String>> {
        Box::pin(async move {
            let epoch: Option<Uuid> = sqlx::query_scalar(
                r#"
                SELECT key_epoch_id
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND is_primary
                "#,
            )
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            let Some(key_epoch_id) = epoch else {
                return Ok(ActivePreviewKeyV2::Unknown);
            };
            let bundle_json: Option<String> = sqlx::query_scalar(
                r#"
                SELECT bundle_canonical_json
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                  AND status = 'active'
                "#,
            )
            .bind(user_uuid)
            .bind(key_epoch_id)
            .bind(installation_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            let Some(bundle_json) = bundle_json else {
                return Ok(ActivePreviewKeyV2::Unknown);
            };
            preview_key_from_bundle(&bundle_json)
        })
    }

    fn active_preview_keys(
        &self,
        user_uuid: Uuid,
        installation_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<(Uuid, ActivePreviewKeyV2)>, String>> {
        let installation_uuids = installation_uuids.to_vec();
        Box::pin(async move {
            if installation_uuids.is_empty() {
                return Ok(Vec::new());
            }
            let epoch: Option<Uuid> = sqlx::query_scalar(
                r#"
                SELECT key_epoch_id
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND is_primary
                "#,
            )
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            let Some(key_epoch_id) = epoch else {
                return Ok(installation_uuids
                    .into_iter()
                    .map(|id| (id, ActivePreviewKeyV2::Unknown))
                    .collect());
            };
            let rows: Vec<(Uuid, String)> = sqlx::query_as(
                r#"
                SELECT device_uuid, bundle_canonical_json
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2
                  AND device_uuid = ANY($3)
                  AND status = 'active'
                "#,
            )
            .bind(user_uuid)
            .bind(key_epoch_id)
            .bind(&installation_uuids)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            let mut bundles: HashMap<Uuid, String> = rows.into_iter().collect();
            let mut result = Vec::with_capacity(installation_uuids.len());
            for installation_uuid in installation_uuids {
                let Some(bundle_json) = bundles.remove(&installation_uuid) else {
                    result.push((installation_uuid, ActivePreviewKeyV2::Unknown));
                    continue;
                };
                result.push((installation_uuid, preview_key_from_bundle(&bundle_json)?));
            }
            Ok(result)
        })
    }
}

/// Map a published `UserDeviceKey` v2 bundle to the active preview-key state.
///
/// §3.2: `previewKey` is always present, as an object or `null`; `null` is the
/// D28/D39 generic-push answer, not an error.
pub(crate) fn preview_key_from_bundle(bundle_json: &str) -> Result<ActivePreviewKeyV2, String> {
    let bundle = registry::bundle_value(bundle_json)?;
    let Some(preview_key) = bundle.get("previewKey") else {
        return Err("device bundle: previewKey field is missing".to_string());
    };
    if preview_key.is_null() {
        return Ok(ActivePreviewKeyV2::Absent);
    }
    let key_id = preview_key
        .get("keyId")
        .and_then(serde_json::Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or_else(|| "device bundle: previewKey.keyId".to_string())?;
    let dh_public_key_base64_url = preview_key
        .get("dhPublicKeyBase64Url")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "device bundle: previewKey.dhPublicKeyBase64Url".to_string())?
        .to_string();
    let ml_kem_public_key_base64_url = preview_key
        .get("mlKemPublicKeyBase64Url")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "device bundle: previewKey.mlKemPublicKeyBase64Url".to_string())?
        .to_string();
    Ok(ActivePreviewKeyV2::Present(PreviewKeyV2Dto {
        key_id,
        dh_public_key_base64_url,
        ml_kem_public_key_base64_url,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ENVELOPE_GOLDEN: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tools/fscp_harness/goldens/envelope_v2.json"
    ));

    fn bundle(preview_key: serde_json::Value) -> String {
        json!({ "version": 2, "previewKey": preview_key }).to_string()
    }

    /// Golden v2 wire with its exact SHA-256 and envelope identities.
    fn golden_wire() -> (String, Vec<u8>, Uuid, Uuid) {
        let golden: serde_json::Value =
            serde_json::from_str(ENVELOPE_GOLDEN).expect("envelope golden");
        let wire = golden["message"]["wire"]
            .as_str()
            .expect("wire")
            .to_string();
        let envelope = parse_fscp2_wire_v2(&wire).expect("v2 envelope");
        let sha = Sha256::digest(wire.as_bytes()).to_vec();
        (wire, sha, envelope.sender_user_uuid, envelope.message_uuid)
    }

    #[test]
    fn stored_wire_accepts_the_v2_golden_and_maps_the_reference() {
        let (wire, sha, sender, message_uuid) = golden_wire();
        let envelope = parse_fscp2_wire_v2(&wire).expect("parse");
        let stored = stored_wire_v2(sender, message_uuid, &wire, &sha).expect("v2 reference");
        assert_eq!(stored.wire_sha256_base64_url, encode_base64url_v2(&sha));
        assert_eq!(stored.sender_device_uuid, envelope.sender_device_uuid);
        assert_eq!(stored.conversation_uuid, envelope.conversation_uuid);
    }

    #[test]
    fn stored_wire_failures_are_generic_push_not_errors() {
        let (wire, sha, sender, message_uuid) = golden_wire();

        // Hash mismatch (stored row inconsistent with the exact wire).
        assert!(stored_wire_v2(sender, message_uuid, &wire, &[0_u8; 32]).is_none());
        // Non-v2 stored wire: v1 prefix + its own correct hash.
        let legacy = "fscp1:legacy";
        let legacy_sha = Sha256::digest(legacy.as_bytes()).to_vec();
        assert!(stored_wire_v2(sender, message_uuid, legacy, &legacy_sha).is_none());
        // Lookup key does not match the envelope.
        assert!(stored_wire_v2(Uuid::from_u128(0xdead), message_uuid, &wire, &sha).is_none());
        assert!(stored_wire_v2(sender, Uuid::from_u128(0xdead), &wire, &sha).is_none());
    }

    #[test]
    fn preview_key_null_is_absent_and_object_is_present() {
        assert_eq!(
            preview_key_from_bundle(&bundle(serde_json::Value::Null)),
            Ok(ActivePreviewKeyV2::Absent)
        );
        let key_id = Uuid::from_u128(0x0f4c8a26_9d71_4b53_8e0a_2c6d1b7f9a35);
        let parsed = preview_key_from_bundle(&bundle(json!({
            "keyId": key_id.to_string(),
            "dhPublicKeyBase64Url": "dh",
            "mlKemPublicKeyBase64Url": "ml-kem",
        })))
        .expect("present");
        assert_eq!(
            parsed,
            ActivePreviewKeyV2::Present(PreviewKeyV2Dto {
                key_id,
                dh_public_key_base64_url: "dh".into(),
                ml_kem_public_key_base64_url: "ml-kem".into(),
            })
        );
    }

    #[test]
    fn missing_or_malformed_preview_key_is_an_invariant_error() {
        assert!(preview_key_from_bundle(r#"{"version":2}"#).is_err());
        assert!(preview_key_from_bundle(&bundle(json!({ "keyId": "not-a-uuid" }))).is_err());
        assert!(preview_key_from_bundle("not json").is_err());
    }
}
