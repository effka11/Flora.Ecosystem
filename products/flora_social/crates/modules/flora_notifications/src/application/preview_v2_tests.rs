//! §14 preview v2 goldens and generic-push negatives.

use std::sync::{Arc, Mutex};

use flora_messaging_contracts::{
    ActivePreviewKeyV2, MessageWireDigestPort, MessageWireDigestV2, PreviewKeyRegistryPort,
    PreviewKeyV2Dto,
};
use fscp_core::v2::canonical::canonical_json_v2_bytes;
use fscp_core::v2::ids::{decode_base64url_strict_v2, encode_base64url_v2};
use fscp_core::v2::preview::{
    PreviewAadInputV2, preview_aad_v2, preview_canonical_without_signature_v2,
    preview_signature_preimage_v2,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::macros::datetime;
use uuid::Uuid;

use super::*;

const PREVIEW_GOLDEN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../../tools/fscp_harness/goldens/preview_v2.json"
));

fn golden() -> Value {
    serde_json::from_str(PREVIEW_GOLDEN).expect("preview golden")
}

/// Golden envelope + golden signature re-encoded as the exact `fscpnp2:` wire.
fn golden_wire() -> (String, Value, PreviewEnvelopeV2Dto) {
    let golden = golden();
    let mut envelope = golden["envelope"].clone();
    envelope["senderSignature"] = golden["signature"]["senderSignature"].clone();
    let canonical = canonical_json_v2_bytes(&envelope).expect("canonical envelope");
    let wire = format!(
        "{PREVIEW_V2_WIRE_PREFIX}{}",
        encode_base64url_v2(&canonical)
    );
    let dto: PreviewEnvelopeV2Dto = serde_json::from_value(envelope.clone()).expect("envelope dto");
    (wire, envelope, dto)
}

fn at(value: &str) -> OffsetDateTime {
    OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339).expect("timestamp")
}

/// Mid-window clock: the golden preview is issued 12:34:56.789Z, expires 12:44:56.789Z.
fn now() -> OffsetDateTime {
    datetime!(2026-11-27 12:39:00 UTC)
}

fn golden_digest(dto: &PreviewEnvelopeV2Dto) -> MessageWireDigestV2 {
    let golden = golden();
    MessageWireDigestV2 {
        message_uuid: dto.wire_message_uuid,
        conversation_uuid: dto.conversation_uuid,
        sender_user_uuid: dto.sender_user_uuid,
        recipient_user_uuid: dto.recipient_user_uuid,
        sender_device_uuid: Uuid::from_u128(0xdead),
        sender_signing_ed25519_public_key_base64_url: golden["signature"]["senderSigningPublicKey"]
            ["ed25519Base64Url"]
            .as_str()
            .expect("ed25519")
            .to_string(),
        sender_signing_ml_dsa65_public_key_base64_url:
            golden["signature"]["senderSigningPublicKey"]["mlDsa65Base64Url"]
                .as_str()
                .expect("ml-dsa65")
                .to_string(),
        wire_sha256_base64_url: dto.wire_sha256_base64_url.clone(),
    }
}

struct StubDigest {
    digest: Option<MessageWireDigestV2>,
}

impl MessageWireDigestPort for StubDigest {
    fn message_wire_digest(
        &self,
        _sender_user_uuid: Uuid,
        _wire_message_uuid: Uuid,
    ) -> flora_messaging_contracts::BoxFuture<'_, Result<Option<MessageWireDigestV2>, String>> {
        let digest = self.digest.clone();
        Box::pin(async move { Ok(digest) })
    }
}

struct StubKeys {
    active: ActivePreviewKeyV2,
}

impl PreviewKeyRegistryPort for StubKeys {
    fn active_preview_key(
        &self,
        _user_uuid: Uuid,
        _installation_uuid: Uuid,
    ) -> flora_messaging_contracts::BoxFuture<'_, Result<ActivePreviewKeyV2, String>> {
        let active = self.active.clone();
        Box::pin(async move { Ok(active) })
    }
}

fn present_key(key_id: Uuid) -> ActivePreviewKeyV2 {
    ActivePreviewKeyV2::Present(PreviewKeyV2Dto {
        key_id,
        dh_public_key_base64_url: "dh".into(),
        ml_kem_public_key_base64_url: "ml-kem".into(),
    })
}

#[derive(Default)]
struct MemoryStore {
    writes: Mutex<Vec<PreviewV2Write>>,
}

impl MemoryStore {
    fn is_empty(&self) -> bool {
        self.writes.lock().expect("store lock").is_empty()
    }
}

impl PreviewV2Store for MemoryStore {
    fn upsert(&self, write: PreviewV2Write) -> PreviewStoreFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let mut writes = self.writes.lock().expect("store lock");
            writes.retain(|existing| {
                !(existing.recipient_user_uuid == write.recipient_user_uuid
                    && existing.wire_message_uuid == write.wire_message_uuid
                    && existing.recipient_installation_uuid == write.recipient_installation_uuid)
            });
            writes.push(write);
            Ok(())
        })
    }

    fn previews_for(
        &self,
        recipient_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> PreviewStoreFuture<'_, Result<Vec<PreviewV2Row>, String>> {
        Box::pin(async move {
            let writes = self.writes.lock().expect("store lock");
            Ok(writes
                .iter()
                .filter(|write| {
                    write.recipient_user_uuid == recipient_user_uuid
                        && write.wire_message_uuid == wire_message_uuid
                })
                .map(|write| PreviewV2Row {
                    preview_id: write.preview_id,
                    recipient_installation_uuid: write.recipient_installation_uuid,
                    recipient_preview_key_id: write.recipient_preview_key_id,
                    envelope: write.envelope.clone(),
                    expires_at: write.expires_at,
                })
                .collect())
        })
    }

    fn delete_expired(&self, now: OffsetDateTime) -> PreviewStoreFuture<'_, Result<u64, String>> {
        Box::pin(async move {
            let mut writes = self.writes.lock().expect("store lock");
            let before = writes.len();
            writes.retain(|write| write.expires_at > now);
            Ok(u64::try_from(before - writes.len()).unwrap_or(0))
        })
    }
}

fn as_store(store: &Arc<MemoryStore>) -> Arc<dyn PreviewV2Store> {
    Arc::clone(store) as Arc<dyn PreviewV2Store>
}

fn build_service(
    store: &Arc<MemoryStore>,
    digest: Option<MessageWireDigestV2>,
    keys: ActivePreviewKeyV2,
) -> PreviewV2Service {
    PreviewV2Service::new(as_store(store))
        .with_ports(
            Arc::new(StubDigest { digest }),
            Arc::new(StubKeys { active: keys }),
        )
        .with_clock(now)
}

fn reencode(envelope: &Value) -> String {
    let canonical = canonical_json_v2_bytes(envelope).expect("canonical envelope");
    format!(
        "{PREVIEW_V2_WIRE_PREFIX}{}",
        encode_base64url_v2(&canonical)
    )
}

#[tokio::test]
async fn golden_envelope_is_accepted_and_stored_verbatim() {
    let store = Arc::new(MemoryStore::default());
    let (wire, _envelope, dto) = golden_wire();
    let subject = build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(dto.recipient_preview_key_id),
    );
    let outcome = subject
        .submit(dto.sender_user_uuid, &wire)
        .await
        .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::Accepted {
            preview_id: dto.preview_id
        }
    );
    let result = submit_result(outcome);
    assert!(result.preview_accepted);
    assert!(result.generic_push);

    let writes = store.writes.lock().expect("store lock");
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].envelope, wire);
    assert_eq!(
        writes[0].recipient_preview_key_id,
        dto.recipient_preview_key_id
    );
    assert_eq!(writes[0].conversation_uuid, dto.conversation_uuid);
    assert_eq!(writes[0].issued_at, at(&dto.issued_at));
    assert_eq!(writes[0].expires_at, at(&dto.expires_at));
}

#[tokio::test]
async fn digest_mismatch_registry_key_and_unknown_wire_are_generic_push() {
    let store = Arc::new(MemoryStore::default());
    let (wire, _envelope, dto) = golden_wire();
    let digest = golden_digest(&dto);

    let mut digest_mismatch = digest.clone();
    digest_mismatch.wire_sha256_base64_url = encode_base64url_v2(&[0_u8; 32]);
    let outcome = build_service(
        &store,
        Some(digest_mismatch),
        present_key(dto.recipient_preview_key_id),
    )
    .submit(dto.sender_user_uuid, &wire)
    .await
    .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::GenericPush(PreviewV2Reject::WireMismatch)
    );

    let mut participants_mismatch = digest.clone();
    participants_mismatch.recipient_user_uuid = Uuid::from_u128(0xfeed);
    let outcome = build_service(
        &store,
        Some(participants_mismatch),
        present_key(dto.recipient_preview_key_id),
    )
    .submit(dto.sender_user_uuid, &wire)
    .await
    .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::GenericPush(PreviewV2Reject::WireMismatch)
    );

    let mut registry_key = digest.clone();
    registry_key.sender_signing_ed25519_public_key_base64_url = encode_base64url_v2(&[7_u8; 32]);
    let outcome = build_service(
        &store,
        Some(registry_key),
        present_key(dto.recipient_preview_key_id),
    )
    .submit(dto.sender_user_uuid, &wire)
    .await
    .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::GenericPush(PreviewV2Reject::SenderKeyMismatch)
    );

    let outcome = build_service(&store, None, present_key(dto.recipient_preview_key_id))
        .submit(dto.sender_user_uuid, &wire)
        .await
        .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::GenericPush(PreviewV2Reject::WireUnknown)
    );

    // A different authenticated sender cannot reuse another user's preview.
    let outcome = build_service(
        &store,
        Some(digest),
        present_key(dto.recipient_preview_key_id),
    )
    .submit(Uuid::from_u128(0xacc7), &wire)
    .await
    .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::GenericPush(PreviewV2Reject::WireMismatch)
    );

    assert!(store.is_empty());
}

#[tokio::test]
async fn tampered_signature_and_aad_fields_are_rejected() {
    let store = Arc::new(MemoryStore::default());
    let (wire, envelope, dto) = golden_wire();

    let mut tampered = envelope.clone();
    let bytes = decode_base64url_strict_v2(
        tampered["senderSignature"]["ed25519Base64Url"]
            .as_str()
            .expect("signature"),
    )
    .expect("signature bytes");
    let mut flipped = bytes.clone();
    flipped[0] ^= 0x01;
    tampered["senderSignature"]["ed25519Base64Url"] = json!(encode_base64url_v2(&flipped));
    let outcome = build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(dto.recipient_preview_key_id),
    )
    .submit(dto.sender_user_uuid, &reencode(&tampered))
    .await
    .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::GenericPush(PreviewV2Reject::SignatureInvalid)
    );

    // Every AAD-bound field is inside the signature preimage: rebinding one
    // without re-signing must fail.
    let mut rebound = envelope.clone();
    rebound["recipientInstallationUuid"] = json!(Uuid::from_u128(0xabcd).to_string());
    let outcome = build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(dto.recipient_preview_key_id),
    )
    .submit(dto.sender_user_uuid, &reencode(&rebound))
    .await
    .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::GenericPush(PreviewV2Reject::SignatureInvalid)
    );

    // The recomputed §14 AAD line and preimage match the harness bytes for the
    // untouched envelope — the same two checks a client performs before display.
    let aad = preview_aad_v2(&PreviewAadInputV2 {
        preview_id: &dto.preview_id.to_string(),
        wire_message_uuid: &dto.wire_message_uuid.to_string(),
        wire_sha256_base64_url: &dto.wire_sha256_base64_url,
        conversation_uuid: &dto.conversation_uuid.to_string(),
        sender_user_uuid: &dto.sender_user_uuid.to_string(),
        recipient_user_uuid: &dto.recipient_user_uuid.to_string(),
        recipient_installation_uuid: &dto.recipient_installation_uuid.to_string(),
        recipient_preview_key_id: &dto.recipient_preview_key_id.to_string(),
        issued_at: &dto.issued_at,
        expires_at: &dto.expires_at,
    })
    .expect("AAD");
    assert_eq!(aad, golden()["aad"].as_str().expect("golden AAD"));
    let canonical =
        preview_canonical_without_signature_v2(envelope.as_object().expect("envelope object"))
            .expect("canonical");
    assert_eq!(
        encode_base64url_v2(&preview_signature_preimage_v2(&canonical)),
        golden()["signature"]["preimageBase64Url"]
            .as_str()
            .expect("preimage")
    );
    let _ = wire;
    assert!(store.is_empty());
}

#[tokio::test]
async fn preview_key_null_rotation_and_unknown_are_generic_push() {
    let store = Arc::new(MemoryStore::default());
    let (wire, _envelope, dto) = golden_wire();

    for (active, expected) in [
        (
            ActivePreviewKeyV2::Absent,
            PreviewV2Reject::PreviewKeyAbsent,
        ),
        (
            ActivePreviewKeyV2::Unknown,
            PreviewV2Reject::PreviewKeyUnknown,
        ),
        (
            present_key(Uuid::from_u128(0xbeef)),
            PreviewV2Reject::PreviewKeyMismatch,
        ),
    ] {
        let outcome = build_service(&store, Some(golden_digest(&dto)), active)
            .submit(dto.sender_user_uuid, &wire)
            .await
            .expect("submit");
        assert_eq!(outcome, PreviewV2Outcome::GenericPush(expected));
    }

    assert!(store.is_empty());
}

#[tokio::test]
async fn expired_oversized_and_malformed_wires_are_generic_push() {
    let store = Arc::new(MemoryStore::default());
    let (wire, envelope, dto) = golden_wire();

    let late = build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(dto.recipient_preview_key_id),
    )
    .with_clock(|| datetime!(2026-11-27 13:00:00 UTC));
    assert_eq!(
        late.submit(dto.sender_user_uuid, &wire)
            .await
            .expect("submit"),
        PreviewV2Outcome::GenericPush(PreviewV2Reject::Stale)
    );

    let huge = format!(
        "{PREVIEW_V2_WIRE_PREFIX}{}",
        encode_base64url_v2(&vec![b' '; PREVIEW_V2_MAX_WIRE_BYTES + 1])
    );
    assert_eq!(
        build_service(
            &store,
            Some(golden_digest(&dto)),
            present_key(dto.recipient_preview_key_id)
        )
        .submit(dto.sender_user_uuid, &huge)
        .await
        .expect("submit"),
        PreviewV2Outcome::GenericPush(PreviewV2Reject::MalformedWire)
    );

    let mut wrong_suite = envelope.clone();
    wrong_suite["cryptoSuite"] = json!("FCS-1");
    assert_eq!(
        build_service(
            &store,
            Some(golden_digest(&dto)),
            present_key(dto.recipient_preview_key_id)
        )
        .submit(dto.sender_user_uuid, &reencode(&wrong_suite))
        .await
        .expect("submit"),
        PreviewV2Outcome::GenericPush(PreviewV2Reject::MalformedWire)
    );

    let mut unknown_field = envelope.clone();
    unknown_field["extra"] = json!("x");
    assert_eq!(
        build_service(
            &store,
            Some(golden_digest(&dto)),
            present_key(dto.recipient_preview_key_id)
        )
        .submit(dto.sender_user_uuid, &reencode(&unknown_field))
        .await
        .expect("submit"),
        PreviewV2Outcome::GenericPush(PreviewV2Reject::MalformedWire)
    );

    let mut uppercase = envelope.clone();
    uppercase["recipientInstallationUuid"] =
        json!(dto.recipient_installation_uuid.to_string().to_uppercase());
    assert_eq!(
        build_service(
            &store,
            Some(golden_digest(&dto)),
            present_key(dto.recipient_preview_key_id)
        )
        .submit(dto.sender_user_uuid, &reencode(&uppercase))
        .await
        .expect("submit"),
        PreviewV2Outcome::GenericPush(PreviewV2Reject::MalformedWire)
    );

    assert!(store.is_empty());
}

#[tokio::test]
async fn duplicate_json_keys_are_rejected() {
    let store = Arc::new(MemoryStore::default());
    let (_wire, envelope, dto) = golden_wire();
    let text =
        String::from_utf8(canonical_json_v2_bytes(&envelope).expect("canonical")).expect("utf8");
    let duplicate = text.replacen(
        "\"cryptoSuite\":\"FCS-2\"",
        "\"cryptoSuite\":\"FCS-2\",\"cryptoSuite\":\"FCS-2\"",
        1,
    );
    let wire = format!(
        "{PREVIEW_V2_WIRE_PREFIX}{}",
        encode_base64url_v2(duplicate.as_bytes())
    );
    let outcome = build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(dto.recipient_preview_key_id),
    )
    .submit(dto.sender_user_uuid, &wire)
    .await
    .expect("submit");
    assert_eq!(
        outcome,
        PreviewV2Outcome::GenericPush(PreviewV2Reject::MalformedWire)
    );
    assert!(store.is_empty());
}

#[tokio::test]
async fn pending_returns_only_live_previews_for_the_active_key() {
    let store = Arc::new(MemoryStore::default());
    let (wire, _envelope, dto) = golden_wire();
    let subject = build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(dto.recipient_preview_key_id),
    );
    subject
        .submit(dto.sender_user_uuid, &wire)
        .await
        .expect("submit");
    let items = subject
        .pending(dto.recipient_user_uuid, dto.wire_message_uuid)
        .await
        .expect("pending");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].envelope, wire);
    assert_eq!(items[0].expires_at, dto.expires_at);

    // `previewKey` rotation (new keyId) invalidates the stored row.
    let rotated = build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(Uuid::from_u128(0xbeef)),
    );
    assert!(
        rotated
            .pending(dto.recipient_user_uuid, dto.wire_message_uuid)
            .await
            .expect("pending")
            .is_empty()
    );

    // `previewKey: null`/removed device returns nothing (generic push).
    let absent = build_service(
        &store,
        Some(golden_digest(&dto)),
        ActivePreviewKeyV2::Absent,
    );
    assert!(
        absent
            .pending(dto.recipient_user_uuid, dto.wire_message_uuid)
            .await
            .expect("pending")
            .is_empty()
    );
}

#[tokio::test]
async fn expired_rows_are_not_returned() {
    let store = Arc::new(MemoryStore::default());
    let (wire, _envelope, dto) = golden_wire();
    build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(dto.recipient_preview_key_id),
    )
    .submit(dto.sender_user_uuid, &wire)
    .await
    .expect("submit");
    let after = build_service(
        &store,
        Some(golden_digest(&dto)),
        present_key(dto.recipient_preview_key_id),
    )
    .with_clock(|| datetime!(2026-11-28 00:00:00 UTC));
    assert!(
        after
            .pending(dto.recipient_user_uuid, dto.wire_message_uuid)
            .await
            .expect("pending")
            .is_empty()
    );
    assert!(store.is_empty(), "expired rows are swept");
}

#[tokio::test]
async fn noop_ports_fail_closed_into_generic_push() {
    let store = Arc::new(MemoryStore::default());
    let (wire, _envelope, dto) = golden_wire();
    let subject = PreviewV2Service::new(as_store(&store)).with_clock(now);
    assert_eq!(
        subject
            .submit(dto.sender_user_uuid, &wire)
            .await
            .expect("submit"),
        PreviewV2Outcome::GenericPush(PreviewV2Reject::WireUnknown)
    );
}

#[test]
fn v2_preview_paths_do_not_read_legacy_columns_or_messaging_tables() {
    // §14/D28/D39: the v2 path is port-only. A source guard keeps a future edit
    // from sneaking the legacy push-token capability or a Messaging table back in.
    for (name, source) in [
        ("application/preview_v2.rs", include_str!("preview_v2.rs")),
        ("http/preview_v2.rs", include_str!("../http/preview_v2.rs")),
        (
            "infrastructure/previews_v2.rs",
            include_str!("../infrastructure/previews_v2.rs"),
        ),
    ] {
        for forbidden in [
            "user_push_tokens",
            "SecurePreviewVersion",
            "PreviewPublicKey",
            "user_device_keys_v2",
            "user_message_send_replays_v2",
            "user_messages",
        ] {
            assert!(
                !source.contains(forbidden),
                "{name} must not reference {forbidden}"
            );
        }
    }
    // The digest port carries no ciphertext: only digest/participants/keys.
    let port = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../flora_messaging_contracts/src/fscp_v2/preview.rs"
    ));
    assert!(!port.contains("pub wire:"));
    assert!(!port.contains("pub encrypted_wire"));
    assert!(!port.contains("pub ciphertext"));
}
