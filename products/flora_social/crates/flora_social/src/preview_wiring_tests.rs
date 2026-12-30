//! FCS2-4a: preview v2 port wiring seam (`fcs2` only).
//!
//! Full `compose_product` needs a live database and `*:ServeNative=true`, so the
//! composition is exercised through [`super::PreviewWiring`] instead: this suite
//! proves the single wiring point attaches the Messaging read ports to the
//! Notifications validator, and that a partial set stays fail-closed (generic
//! push). The digest/registry implementations themselves are covered by
//! `flora-notifications` preview tests and `flora-messaging` port tests.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flora_messaging_contracts::{
    ActivePreviewKeyV2, BoxFuture, MessageWireDigestPort, MessageWireDigestV2,
    PreviewKeyRegistryPort, PreviewKeyV2Dto,
};
use flora_notifications::application::{
    PreviewStoreFuture, PreviewV2Outcome, PreviewV2Reject, PreviewV2Row, PreviewV2Service,
    PreviewV2Store, PreviewV2Write,
};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::PreviewWiring;

/// Returns one live row for the configured `(recipient, wire)` so `pending`
/// exercises the registry port.
struct RowStore {
    recipient: Uuid,
    wire: Uuid,
    key_id: Uuid,
}

impl PreviewV2Store for RowStore {
    fn upsert(&self, _write: PreviewV2Write) -> PreviewStoreFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn previews_for(
        &self,
        recipient_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> PreviewStoreFuture<'_, Result<Vec<PreviewV2Row>, String>> {
        let row =
            (recipient_user_uuid == self.recipient && wire_message_uuid == self.wire).then(|| {
                PreviewV2Row {
                    preview_id: Uuid::from_u128(0x71),
                    recipient_installation_uuid: Uuid::from_u128(0x72),
                    recipient_preview_key_id: self.key_id,
                    envelope: "fscpnp2:opaque".into(),
                    expires_at: OffsetDateTime::now_utc() + Duration::hours(1),
                }
            });
        Box::pin(async move { Ok(row.into_iter().collect()) })
    }

    fn delete_expired(&self, _now: OffsetDateTime) -> PreviewStoreFuture<'_, Result<u64, String>> {
        Box::pin(async { Ok(0) })
    }
}

struct EmptyStore;

impl PreviewV2Store for EmptyStore {
    fn upsert(&self, _write: PreviewV2Write) -> PreviewStoreFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn previews_for(
        &self,
        _recipient_user_uuid: Uuid,
        _wire_message_uuid: Uuid,
    ) -> PreviewStoreFuture<'_, Result<Vec<PreviewV2Row>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn delete_expired(&self, _now: OffsetDateTime) -> PreviewStoreFuture<'_, Result<u64, String>> {
        Box::pin(async { Ok(0) })
    }
}

struct PresentKey {
    key_id: Uuid,
}

impl PreviewKeyRegistryPort for PresentKey {
    fn active_preview_key(
        &self,
        _user_uuid: Uuid,
        _installation_uuid: Uuid,
    ) -> BoxFuture<'_, Result<ActivePreviewKeyV2, String>> {
        let key_id = self.key_id;
        Box::pin(async move {
            Ok(ActivePreviewKeyV2::Present(PreviewKeyV2Dto {
                key_id,
                dh_public_key_base64_url: "dh".into(),
                ml_kem_public_key_base64_url: "ml-kem".into(),
            }))
        })
    }
}

struct DigestStub(Option<MessageWireDigestV2>);

impl MessageWireDigestPort for DigestStub {
    fn message_wire_digest(
        &self,
        _sender_user_uuid: Uuid,
        _wire_message_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<MessageWireDigestV2>, String>> {
        let digest = self.0.clone();
        Box::pin(async move { Ok(digest) })
    }
}

fn b64(length: usize) -> String {
    URL_SAFE_NO_PAD.encode(vec![0_u8; length])
}

/// Structurally valid preview envelope with zeroed PQ material.
///
/// The parser (§14.1 steps 1–2) accepts it; the signature is invalid, so a wired
/// digest port is observable as `SignatureInvalid` instead of `WireUnknown`.
fn synthetic_preview() -> (String, MessageWireDigestV2) {
    let now = OffsetDateTime::now_utc();
    let issued_at = flora_shared::time_fmt::format_utc_millis(now).expect("issuedAt");
    let expires_at =
        flora_shared::time_fmt::format_utc_millis(now + Duration::hours(1)).expect("expiresAt");
    let sender_user_uuid = Uuid::from_u128(0x11);
    let recipient_user_uuid = Uuid::from_u128(0x22);
    let conversation_uuid = Uuid::from_u128(0x33);
    let wire_message_uuid = Uuid::from_u128(0x44);
    let wire_sha256_base64_url = b64(32);
    let ed25519_key = b64(32);
    let ml_dsa_key = b64(1952);
    let envelope = json!({
        "version": 2,
        "cryptoSuite": "FCS-2",
        "previewId": Uuid::from_u128(0x55).to_string(),
        "wireMessageUuid": wire_message_uuid.to_string(),
        "wireSha256Base64Url": wire_sha256_base64_url,
        "conversationUuid": conversation_uuid.to_string(),
        "senderUserUuid": sender_user_uuid.to_string(),
        "recipientUserUuid": recipient_user_uuid.to_string(),
        "recipientInstallationUuid": Uuid::from_u128(0x66).to_string(),
        "recipientPreviewKeyId": Uuid::from_u128(0x67).to_string(),
        "issuedAt": issued_at,
        "expiresAt": expires_at,
        "ephemeralPublicKeyBase64Url": b64(32),
        "kemCiphertextBase64Url": b64(1088),
        "saltBase64Url": b64(32),
        "ciphertextBase64Url": b64(16),
        "aead": { "name": "xchacha20-poly1305", "nonceBase64Url": b64(24) },
        "senderSigningPublicKey": {
            "ed25519Base64Url": ed25519_key.clone(),
            "mlDsa65Base64Url": ml_dsa_key.clone(),
        },
        "senderSignature": {
            "ed25519Base64Url": b64(64),
            "mlDsa65Base64Url": b64(3309),
        },
    });
    let json_text = serde_json::to_string(&envelope).expect("envelope json");
    let wire = format!("fscpnp2:{}", URL_SAFE_NO_PAD.encode(json_text.as_bytes()));
    let digest = MessageWireDigestV2 {
        message_uuid: wire_message_uuid,
        conversation_uuid,
        sender_user_uuid,
        recipient_user_uuid,
        sender_device_uuid: Uuid::from_u128(0x68),
        sender_signing_ed25519_public_key_base64_url: ed25519_key,
        sender_signing_ml_dsa65_public_key_base64_url: ml_dsa_key,
        wire_sha256_base64_url,
    };
    (wire, digest)
}

#[tokio::test]
async fn connect_wires_the_registry_port_into_preview_pending() {
    let recipient = Uuid::from_u128(0x81);
    let wire = Uuid::from_u128(0x82);
    let key_id = Uuid::from_u128(0x83);
    let service = Arc::new(PreviewV2Service::new(Arc::new(RowStore {
        recipient,
        wire,
        key_id,
    })));
    let wiring = PreviewWiring {
        service: Some(Arc::clone(&service)),
        digest: Some(Arc::new(DigestStub(None))),
        registry: Some(Arc::new(PresentKey { key_id })),
    };
    assert!(wiring.connect(), "all three parts must connect");
    let items = service.pending(recipient, wire).await.expect("pending");
    assert_eq!(
        items.len(),
        1,
        "the wired registry port must authorize the active preview key"
    );
}

#[tokio::test]
async fn partial_wiring_keeps_the_service_fail_closed() {
    let recipient = Uuid::from_u128(0x91);
    let wire = Uuid::from_u128(0x92);
    let key_id = Uuid::from_u128(0x93);
    let service = Arc::new(PreviewV2Service::new(Arc::new(RowStore {
        recipient,
        wire,
        key_id,
    })));
    let wiring = PreviewWiring {
        service: Some(Arc::clone(&service)),
        digest: Some(Arc::new(DigestStub(None))),
        registry: None,
    };
    assert!(!wiring.connect(), "a partial set must not report wiring");
    assert!(
        service
            .pending(recipient, wire)
            .await
            .expect("pending")
            .is_empty(),
        "without ports the registry stays noop (`Unknown`) and no preview is delivered"
    );
}

#[tokio::test]
async fn connect_wires_the_digest_port_into_preview_submission() {
    let (wire, digest) = synthetic_preview();
    let sender_user_uuid = digest.sender_user_uuid;

    let wired = Arc::new(PreviewV2Service::new(Arc::new(EmptyStore)));
    let wiring = PreviewWiring {
        service: Some(Arc::clone(&wired)),
        digest: Some(Arc::new(DigestStub(Some(digest)))),
        registry: Some(Arc::new(PresentKey {
            key_id: Uuid::from_u128(0x67),
        })),
    };
    assert!(wiring.connect());
    assert_eq!(
        wired.submit(sender_user_uuid, &wire).await.expect("submit"),
        PreviewV2Outcome::GenericPush(PreviewV2Reject::SignatureInvalid),
        "a wired digest port moves the flow past WireUnknown into signature verification"
    );

    let unwired = Arc::new(PreviewV2Service::new(Arc::new(EmptyStore)));
    assert_eq!(
        unwired
            .submit(sender_user_uuid, &wire)
            .await
            .expect("submit"),
        PreviewV2Outcome::GenericPush(PreviewV2Reject::WireUnknown),
        "the noop digest port keeps the service fail-closed"
    );
}
