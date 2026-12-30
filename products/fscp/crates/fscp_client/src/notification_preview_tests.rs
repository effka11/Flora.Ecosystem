//! Ported from `products/fscp/ts/src/notification_preview.test.ts`: build for one
//! installation, open only there, expiry, shape and signature negatives, plus the
//! checked-in `documents/test-vectors/fscp-notification-preview-v1.json` vector,
//! plaintext normalization/truncation and the bundle fan-out rules.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use fscp_core::{canonical_json, dm_conversation_uuid};
use fscp_crypto::aead::{AeadKey, AeadNonce, encrypt};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::rke::derive_wrap_key;
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey, scalarmult};

use crate::notification_preview::RFC3339_MILLIS_UTC;
use crate::{
    BuildFscpWireEnvelopeParams, BuildNotificationPreviewBundleParams,
    BuildNotificationPreviewParams, FscpAead, FscpWireClock, NOTIFICATION_PREVIEW_AEAD_NAME,
    NOTIFICATION_PREVIEW_MAX_WIRE_BYTES, NOTIFICATION_PREVIEW_SIGNATURE_DOMAIN,
    NotificationPreviewAadFields, NotificationPreviewBuildError, NotificationPreviewBundleTarget,
    NotificationPreviewEnvelope, NotificationPreviewError, NotificationPreviewKind,
    NotificationPreviewPlaintext, OpenNotificationPreviewParams, build_fscp_wire_envelope,
    build_notification_preview_bundle, build_notification_preview_envelope,
    notification_preview_aad_line, open_notification_preview_envelope,
    parse_notification_preview_envelope, truncate_notification_preview,
};

const PREVIEW_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-notification-preview-v1.json");

const SENDER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const RECIPIENT: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const INSTALLATION: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const PREVIEW_KEY_ID: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const PREVIEW_ID: &str = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
const MESSAGE_UUID: &str = "33333333-3333-4333-8333-333333333333";
const MESSAGE_KEY_ID: &str = "44444444-4444-4444-8444-444444444444";
const ISSUED_AT: &str = "2026-07-23T00:00:00.000Z";
const EXPIRES_AT: &str = "2026-07-24T00:00:00.000Z";

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid literal")
}

/// Parses an RFC 3339 literal and normalises it to UTC.
fn utc(value: &str) -> OffsetDateTime {
    OffsetDateTime::parse(value, &Rfc3339)
        .expect("rfc3339 literal")
        .to_offset(UtcOffset::UTC)
}

fn b64u(value: &str) -> Vec<u8> {
    base64url::decode(value).expect("canonical base64url")
}

fn sequence_random() -> impl FnMut(&mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
    let mut next = 0_u8;
    move |dst: &mut [u8]| {
        for slot in dst {
            *slot = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    }
}

fn rand_bytes<const N: usize>(rng: &mut impl SecureRandom) -> [u8; N] {
    random_bytes::<N, _>(rng).expect("test rng never fails")
}

struct Party {
    agreement_secret: [u8; 32],
    agreement_public: [u8; 32],
    signing_private: Vec<u8>,
}

fn new_party(rng: &mut impl SecureRandom) -> Party {
    let agreement_secret = rand_bytes::<32>(rng);
    let agreement_public = *X25519SecretKey::from_bytes(agreement_secret)
        .public_key()
        .as_bytes();
    let sign_seed = rand_bytes::<32>(rng);
    let sign_keypair = Ed25519Keypair::from_seed(&sign_seed);
    let mut signing_private = Vec::with_capacity(64);
    signing_private.extend_from_slice(&sign_seed);
    signing_private.extend_from_slice(sign_keypair.public_key().as_bytes());
    Party {
        agreement_secret,
        agreement_public,
        signing_private,
    }
}

fn preview_keypair(rng: &mut impl SecureRandom) -> (X25519SecretKey, [u8; 32]) {
    let secret = X25519SecretKey::from_bytes(rand_bytes::<32>(rng));
    let public = *secret.public_key().as_bytes();
    (secret, public)
}

fn build_main_wire(
    rng: &mut impl SecureRandom,
    sender: &Party,
    receiver: &Party,
    body: &str,
) -> String {
    build_fscp_wire_envelope(
        rng,
        &FscpWireClock {
            message_uuid: uuid(MESSAGE_UUID),
            message_key_id: uuid(MESSAGE_KEY_ID),
            created_at: ISSUED_AT.to_string(),
        },
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: uuid(SENDER),
            receiver_user_uuid: uuid(RECIPIENT),
            sender_agreement_private_key: sender.agreement_secret,
            sender_signing_private_key: sender.signing_private.clone(),
            receiver_agreement_public_key: receiver.agreement_public,
            message_body: Some(body.to_string()),
            message_payload: None,
            emit_frank_tag: false,
        },
    )
    .expect("main wire builds")
}

fn build_preview(
    rng: &mut impl SecureRandom,
    main_wire: &str,
    preview_public_key: [u8; 32],
    signing_private: &[u8],
    preview: &str,
    kind: NotificationPreviewKind,
    issued_at: &str,
) -> Result<String, NotificationPreviewBuildError> {
    build_notification_preview_envelope(
        rng,
        &BuildNotificationPreviewParams {
            message_wire: main_wire,
            recipient_user_uuid: uuid(RECIPIENT),
            recipient_installation_uuid: uuid(INSTALLATION),
            preview_key_id: uuid(PREVIEW_KEY_ID),
            recipient_preview_public_key: preview_public_key,
            sender_signing_private_key: signing_private,
            preview,
            kind,
            preview_id: uuid(PREVIEW_ID),
            issued_at,
            vector_overrides: None,
        },
    )
}

fn open_preview(
    wire: &str,
    recipient_uuid: Uuid,
    installation_uuid: Uuid,
    preview_key_id: Uuid,
    private_key: &[u8; 32],
    expected_sender: Option<&str>,
    now: &str,
) -> Result<NotificationPreviewPlaintext, NotificationPreviewError> {
    open_notification_preview_envelope(&OpenNotificationPreviewParams {
        wire,
        recipient_user_uuid: recipient_uuid,
        recipient_installation_uuid: installation_uuid,
        preview_key_id,
        recipient_preview_private_key: private_key,
        expected_sender_signing_public_key_base64_url: expected_sender,
        now: utc(now),
    })
}

fn wrap(value: &Value) -> String {
    format!(
        "fscpnp1:{}",
        base64url::encode(
            serde_json::to_string(value)
                .expect("value serializes")
                .as_bytes()
        )
    )
}

/// Hand-assembles a `fscpnp1:` envelope around arbitrary plaintext bytes.
///
/// The builder cannot emit an invalid plaintext, so the field checks of the open
/// path (kind, pad, preview length, extra fields) are only reachable through a
/// wire sealed here. The envelope is the one the builder would produce for the
/// same inputs, except that the ephemeral key, salt and nonce are fixed.
fn sealed_preview_wire(
    main_wire: &str,
    signing_private: &[u8],
    preview_public: [u8; 32],
    plaintext: &str,
    issued_at: &str,
) -> String {
    let main: Value = serde_json::from_slice(&b64u(
        main_wire
            .strip_prefix("fscp1:")
            .expect("main wire carries the fscp1 prefix"),
    ))
    .expect("main wire is json");
    let metadata = |key: &str| {
        main[key]
            .as_str()
            .expect("main wire metadata is a string")
            .to_string()
    };

    let seed: [u8; 32] = signing_private[..32]
        .try_into()
        .expect("libsodium secret key starts with its 32-byte seed");
    let signing = Ed25519Keypair::from_seed(&seed);
    let signing_public = base64url::encode(signing.public_key().as_bytes());
    assert_eq!(
        signing_public,
        metadata("senderSigningPublicKeyBase64Url"),
        "the sealed envelope must carry the key of the main wire"
    );

    let expires_at = (utc(issued_at) + Duration::hours(24))
        .format(RFC3339_MILLIS_UTC)
        .expect("frozen RFC 3339 millisecond form");
    let wire_message_uuid = metadata("messageUuid").to_lowercase();
    let wire_sha256_base64_url = base64url::encode(Sha256::digest(main_wire.as_bytes()).as_slice());
    let conversation_uuid = metadata("conversationUuid").to_lowercase();
    let sender_user_uuid = metadata("senderUserUuid").to_lowercase();

    let aad = notification_preview_aad_line(&NotificationPreviewAadFields {
        preview_id: PREVIEW_ID,
        wire_message_uuid: &wire_message_uuid,
        wire_sha256_base64_url: &wire_sha256_base64_url,
        conversation_uuid: &conversation_uuid,
        sender_user_uuid: &sender_user_uuid,
        recipient_user_uuid: RECIPIENT,
        recipient_installation_uuid: INSTALLATION,
        preview_key_id: PREVIEW_KEY_ID,
        issued_at,
        expires_at: &expires_at,
    });

    let ephemeral = X25519SecretKey::from_bytes([7_u8; 32]);
    let salt = [9_u8; 32];
    let nonce = [3_u8; 24];
    let shared = scalarmult(&ephemeral, &X25519PublicKey::from_bytes(preview_public))
        .expect("preview key is a valid X25519 point");
    let wrap_key = derive_wrap_key(&shared, &salt, &aad).expect("hkdf derives the wrap key");
    let ciphertext = encrypt(
        &AeadKey::from_bytes(*wrap_key),
        &AeadNonce::from_bytes(nonce),
        Some(aad.as_bytes()),
        plaintext.as_bytes(),
    )
    .expect("plaintext of a bucket size encrypts");

    let mut envelope = NotificationPreviewEnvelope {
        version: 1,
        preview_id: PREVIEW_ID.to_string(),
        wire_message_uuid,
        wire_sha256_base64_url,
        conversation_uuid,
        sender_user_uuid,
        recipient_user_uuid: RECIPIENT.to_string(),
        recipient_installation_uuid: INSTALLATION.to_string(),
        preview_key_id: PREVIEW_KEY_ID.to_string(),
        issued_at: issued_at.to_string(),
        expires_at,
        ephemeral_public_key_base64_url: base64url::encode(ephemeral.public_key().as_bytes()),
        salt_base64_url: base64url::encode(&salt),
        aead: FscpAead {
            name: NOTIFICATION_PREVIEW_AEAD_NAME.to_string(),
            nonce_base64_url: base64url::encode(&nonce),
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
        sender_signing_public_key_base64_url: signing_public,
        sender_signature_base64_url: String::new(),
    };

    let mut unsigned = serde_json::to_value(&envelope).expect("envelope value");
    let _ = unsigned
        .as_object_mut()
        .expect("envelope object")
        .remove("senderSignatureBase64Url");
    let payload = format!(
        "{NOTIFICATION_PREVIEW_SIGNATURE_DOMAIN} | {}",
        canonical_json(&unsigned)
    );
    envelope.sender_signature_base64_url =
        base64url::encode(signing.sign_detached(payload.as_bytes()).as_bytes());

    wrap(&serde_json::to_value(&envelope).expect("envelope value"))
}

/// Plaintext JSON of a bucket size around arbitrary field values.
fn bucket_plaintext(preview_json: &str, kind: &str, pad: char, extra: &str) -> String {
    let base = format!(r#"{{"preview":{preview_json},"kind":"{kind}","pad":""{extra}}}"#);
    let bucket = [128_usize, 256, 512, 768]
        .into_iter()
        .find(|size| *size >= base.len())
        .expect("plaintext fits a bucket");
    format!(
        r#"{{"preview":{preview_json},"kind":"{kind}","pad":"{}"{extra}}}"#,
        pad.to_string().repeat(bucket - base.len())
    )
}

#[test]
fn builds_for_one_installation_and_opens_only_there() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "Секретный текст");
    let (preview_secret, preview_public) = preview_keypair(&mut rng);
    let wire = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &sender.signing_private,
        "Секретный текст",
        NotificationPreviewKind::Text,
        ISSUED_AT,
    )
    .expect("preview builds");

    let envelope = parse_notification_preview_envelope(&wire).expect("preview parses");
    assert_eq!(envelope.version, 1);
    assert_eq!(envelope.preview_id, PREVIEW_ID);
    assert_eq!(envelope.wire_message_uuid, MESSAGE_UUID);
    assert_eq!(
        envelope.wire_sha256_base64_url,
        base64url::encode(Sha256::digest(main_wire.as_bytes()).as_slice())
    );
    assert_eq!(
        envelope.conversation_uuid,
        dm_conversation_uuid(&uuid(SENDER), &uuid(RECIPIENT)).to_string()
    );
    assert_eq!(envelope.sender_user_uuid, SENDER);
    assert_eq!(envelope.recipient_user_uuid, RECIPIENT);
    assert_eq!(envelope.recipient_installation_uuid, INSTALLATION);
    assert_eq!(envelope.preview_key_id, PREVIEW_KEY_ID);
    assert_eq!(envelope.issued_at, ISSUED_AT);
    assert_eq!(envelope.expires_at, EXPIRES_AT);
    assert_eq!(envelope.aead.name, "xchacha20-poly1305");

    let opened = open_preview(
        &wire,
        uuid(RECIPIENT),
        uuid(INSTALLATION),
        uuid(PREVIEW_KEY_ID),
        preview_secret.as_bytes(),
        Some(&envelope.sender_signing_public_key_base64_url),
        ISSUED_AT,
    )
    .expect("preview opens for the bound installation");
    assert_eq!(
        opened,
        NotificationPreviewPlaintext {
            preview: "Секретный текст".to_string(),
            kind: NotificationPreviewKind::Text,
        }
    );

    let decoded: Value =
        serde_json::from_slice(&b64u(&wire["fscpnp1:".len()..])).expect("preview wire json");
    assert_eq!(
        decoded
            .as_object()
            .expect("envelope object")
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "version",
            "previewId",
            "wireMessageUuid",
            "wireSha256Base64Url",
            "conversationUuid",
            "senderUserUuid",
            "recipientUserUuid",
            "recipientInstallationUuid",
            "previewKeyId",
            "issuedAt",
            "expiresAt",
            "ephemeralPublicKeyBase64Url",
            "saltBase64Url",
            "aead",
            "ciphertextBase64Url",
            "senderSigningPublicKeyBase64Url",
            "senderSignatureBase64Url",
        ],
        "the wire carries exactly the frozen 17 keys in TS insertion order"
    );

    let error = open_preview(
        &wire,
        uuid(RECIPIENT),
        uuid("ffffffff-ffff-4fff-8fff-ffffffffffff"),
        uuid(PREVIEW_KEY_ID),
        preview_secret.as_bytes(),
        None,
        ISSUED_AT,
    )
    .expect_err("another installation is not bound");
    assert_eq!(error, NotificationPreviewError::Binding);

    let (other_secret, _) = preview_keypair(&mut rng);
    let error = open_preview(
        &wire,
        uuid(RECIPIENT),
        uuid(INSTALLATION),
        uuid(PREVIEW_KEY_ID),
        other_secret.as_bytes(),
        None,
        ISSUED_AT,
    )
    .expect_err("another preview key cannot decrypt");
    assert_eq!(error, NotificationPreviewError::Decrypt);

    let error = open_preview(
        &wire,
        uuid(RECIPIENT),
        uuid(INSTALLATION),
        uuid(PREVIEW_KEY_ID),
        preview_secret.as_bytes(),
        Some("BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc"),
        ISSUED_AT,
    )
    .expect_err("an unexpected sender key is rejected before decrypting");
    assert_eq!(error, NotificationPreviewError::SenderSigningKeyMismatch);
}

#[test]
fn rejects_expiry_shape_and_tampering() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "test");
    let (preview_secret, preview_public) = preview_keypair(&mut rng);
    let issued_at = "2026-07-20T00:00:00.000Z";
    let wire = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &sender.signing_private,
        "test",
        NotificationPreviewKind::Text,
        issued_at,
    )
    .expect("preview builds");

    let error = open_preview(
        &wire,
        uuid(RECIPIENT),
        uuid(INSTALLATION),
        uuid(PREVIEW_KEY_ID),
        preview_secret.as_bytes(),
        None,
        "2026-07-21T01:00:00.000Z",
    )
    .expect_err("25h after issue is expired");
    assert_eq!(error, NotificationPreviewError::Expired);

    let envelope = parse_notification_preview_envelope(&wire).expect("preview parses");
    let mut with_unknown = serde_json::to_value(&envelope).expect("envelope value");
    let _ = with_unknown
        .as_object_mut()
        .expect("object")
        .insert("futureField".to_string(), json!("must be rejected"));
    assert_eq!(
        parse_notification_preview_envelope(&wrap(&with_unknown)).expect_err("unknown key"),
        NotificationPreviewError::Shape
    );

    let mut tampered = envelope.clone();
    tampered.conversation_uuid = "ffffffff-ffff-4fff-8fff-ffffffffffff".to_string();
    let tampered_wire = wrap(&serde_json::to_value(&tampered).expect("envelope value"));
    let error = open_preview(
        &tampered_wire,
        uuid(RECIPIENT),
        uuid(INSTALLATION),
        uuid(PREVIEW_KEY_ID),
        preview_secret.as_bytes(),
        None,
        issued_at,
    )
    .expect_err("a tampered conversation breaks the signature");
    assert_eq!(error, NotificationPreviewError::Signature);
}

#[test]
fn opens_the_checked_in_typescript_vector() {
    let vector: Value = serde_json::from_str(PREVIEW_VECTOR).expect("vector is json");
    let string = |key: &str| vector[key].as_str().expect("vector string");

    let wire = string("previewWire");
    let envelope = parse_notification_preview_envelope(wire).expect("vector parses");
    assert_eq!(envelope.version, 1);
    assert_eq!(envelope.recipient_user_uuid, string("recipientUserUuid"));
    assert_eq!(
        envelope.recipient_installation_uuid,
        string("recipientInstallationUuid")
    );
    assert_eq!(envelope.preview_key_id, string("previewKeyId"));
    assert_eq!(envelope.issued_at, ISSUED_AT);
    assert_eq!(envelope.expires_at, EXPIRES_AT);
    assert_eq!(
        envelope.wire_sha256_base64_url,
        base64url::encode(Sha256::digest(string("messageWire").as_bytes()).as_slice())
    );

    let main_json: Value = serde_json::from_slice(&b64u(
        string("messageWire")
            .strip_prefix("fscp1:")
            .expect("fscp1 prefix"),
    ))
    .expect("main wire json");
    assert_eq!(
        envelope.wire_message_uuid,
        main_json["messageUuid"].as_str().expect("messageUuid")
    );
    assert_eq!(
        envelope.conversation_uuid,
        main_json["conversationUuid"]
            .as_str()
            .expect("conversationUuid")
    );
    assert_eq!(
        envelope.sender_user_uuid,
        main_json["senderUserUuid"]
            .as_str()
            .expect("senderUserUuid")
    );
    assert_eq!(
        envelope.sender_signing_public_key_base64_url,
        main_json["senderSigningPublicKeyBase64Url"]
            .as_str()
            .expect("senderSigningPublicKeyBase64Url")
    );

    let private_key: [u8; 32] = b64u(string("previewPrivateKeyBase64Url"))
        .try_into()
        .expect("32-byte preview key");
    let opened = open_preview(
        wire,
        uuid(string("recipientUserUuid")),
        uuid(string("recipientInstallationUuid")),
        uuid(string("previewKeyId")),
        &private_key,
        Some(&envelope.sender_signing_public_key_base64_url),
        string("openAt"),
    )
    .expect("Rust client opens the TS vector");
    assert_eq!(
        opened.preview,
        vector["expected"]["preview"].as_str().expect("preview")
    );
    assert_eq!(opened.kind, NotificationPreviewKind::Text);
}

#[test]
fn normalizes_controls_trims_and_counts_code_points() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "body");
    let (preview_secret, preview_public) = preview_keypair(&mut rng);

    let wire = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &sender.signing_private,
        "  Привет\u{0007} мир  ",
        NotificationPreviewKind::Text,
        ISSUED_AT,
    )
    .expect("preview builds");
    let opened = open_preview(
        &wire,
        uuid(RECIPIENT),
        uuid(INSTALLATION),
        uuid(PREVIEW_KEY_ID),
        preview_secret.as_bytes(),
        None,
        ISSUED_AT,
    )
    .expect("preview opens");
    assert_eq!(opened.preview, "Привет  мир");

    // 70 code points are 140 UTF-16 units: a UTF-16 counter would truncate here.
    let astral = "😀".repeat(70);
    let wire = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &sender.signing_private,
        &astral,
        NotificationPreviewKind::Mixed,
        ISSUED_AT,
    )
    .expect("preview builds");
    let opened = open_preview(
        &wire,
        uuid(RECIPIENT),
        uuid(INSTALLATION),
        uuid(PREVIEW_KEY_ID),
        preview_secret.as_bytes(),
        None,
        ISSUED_AT,
    )
    .expect("preview opens");
    assert_eq!(opened.preview, astral);
    assert_eq!(opened.kind, NotificationPreviewKind::Mixed);

    let long_ascii = "ä".repeat(121);
    let wire = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &sender.signing_private,
        &long_ascii,
        NotificationPreviewKind::Text,
        ISSUED_AT,
    )
    .expect("preview builds");
    let opened = open_preview(
        &wire,
        uuid(RECIPIENT),
        uuid(INSTALLATION),
        uuid(PREVIEW_KEY_ID),
        preview_secret.as_bytes(),
        None,
        ISSUED_AT,
    )
    .expect("preview opens");
    assert_eq!(opened.preview.chars().count(), 120);
    assert_eq!(opened.preview, format!("{}…", "ä".repeat(119)));

    // Truncation itself keeps 120 code points...
    let truncated = truncate_notification_preview(&"😀".repeat(121));
    assert_eq!(truncated.chars().count(), 120);
    assert_eq!(truncated, format!("{}…", "😀".repeat(119)));
    // ...but a four-byte preview at that length outgrows the frozen wire cap.
    let error = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &sender.signing_private,
        &"😀".repeat(121),
        NotificationPreviewKind::Text,
        ISSUED_AT,
    )
    .expect_err("the padded astral preview exceeds 2700 bytes on the wire");
    assert!(matches!(error, NotificationPreviewBuildError::WireTooLarge));
}

#[test]
fn bundle_keeps_first_eight_v1_targets_and_one_envelope_per_target() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "bundle");

    let mut targets = Vec::new();
    let mut secrets = Vec::new();
    for index in 0..12_u128 {
        let (secret, public) = preview_keypair(&mut rng);
        targets.push(NotificationPreviewBundleTarget {
            installation_uuid: Uuid::from_u128(0x1000 + index),
            preview_key_id: Uuid::from_u128(0x2000 + index),
            public_key_base64_url: base64url::encode(&public),
            protocol_version: if index == 0 || index == 4 { 2 } else { 1 },
        });
        secrets.push(secret);
    }
    let preview_ids: Vec<Uuid> = (0..8)
        .map(|index| Uuid::from_u128(0x3000 + index))
        .collect();

    let entries = build_notification_preview_bundle(
        &mut rng,
        &BuildNotificationPreviewBundleParams {
            message_wire: &main_wire,
            recipient_user_uuid: uuid(RECIPIENT),
            sender_signing_private_key: &sender.signing_private,
            preview: "bundle",
            kind: NotificationPreviewKind::Text,
            issued_at: ISSUED_AT,
            targets: &targets,
            preview_ids: &preview_ids,
        },
    )
    .expect("bundle builds");
    assert_eq!(entries.len(), 8);

    let retained: Vec<usize> = (0..12).filter(|index| *index != 0 && *index != 4).collect();
    let retained = &retained[..8];
    for (entry, index) in entries.iter().zip(retained.iter().copied()) {
        assert_eq!(entry.installation_uuid, targets[index].installation_uuid);
        assert_eq!(entry.preview_key_id, targets[index].preview_key_id);
        let opened = open_notification_preview_envelope(&OpenNotificationPreviewParams {
            wire: &entry.envelope,
            recipient_user_uuid: uuid(RECIPIENT),
            recipient_installation_uuid: targets[index].installation_uuid,
            preview_key_id: targets[index].preview_key_id,
            recipient_preview_private_key: secrets[index].as_bytes(),
            expected_sender_signing_public_key_base64_url: None,
            now: utc(ISSUED_AT),
        })
        .expect("bundle entry opens for its own installation");
        assert_eq!(opened.preview, "bundle");
    }

    let error = build_notification_preview_bundle(
        &mut rng,
        &BuildNotificationPreviewBundleParams {
            message_wire: &main_wire,
            recipient_user_uuid: uuid(RECIPIENT),
            sender_signing_private_key: &sender.signing_private,
            preview: "bundle",
            kind: NotificationPreviewKind::Text,
            issued_at: ISSUED_AT,
            targets: &targets[..3],
            preview_ids: &preview_ids[..1],
        },
    )
    .expect_err("each retained target needs its own preview id");
    assert!(matches!(
        error,
        NotificationPreviewBuildError::MissingPreviewId { index: 1 }
    ));
}

#[test]
fn build_rejects_a_signing_key_that_is_not_on_the_main_wire() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let other = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "body");
    let (_, preview_public) = preview_keypair(&mut rng);

    let error = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &other.signing_private,
        "test",
        NotificationPreviewKind::Text,
        ISSUED_AT,
    )
    .expect_err("a foreign signing key is rejected");
    assert!(matches!(
        error,
        NotificationPreviewBuildError::SigningKeyMismatch
    ));
}

#[test]
fn parse_rejects_prefix_version_aead_and_field_types() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "body");
    let (_, preview_public) = preview_keypair(&mut rng);
    let wire = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &sender.signing_private,
        "test",
        NotificationPreviewKind::Text,
        ISSUED_AT,
    )
    .expect("preview builds");
    let envelope = parse_notification_preview_envelope(&wire).expect("preview parses");

    assert_eq!(
        parse_notification_preview_envelope("fscp1:AAAA").expect_err("wrong prefix"),
        NotificationPreviewError::UnsupportedPrefix
    );
    assert_eq!(
        parse_notification_preview_envelope("fscpnp1:%%%").expect_err("bad base64"),
        NotificationPreviewError::Malformed
    );

    let mut with_aead_extra = serde_json::to_value(&envelope).expect("envelope value");
    let _ = with_aead_extra["aead"]
        .as_object_mut()
        .expect("aead object")
        .insert("tagBase64Url".to_string(), json!("x"));
    assert_eq!(
        parse_notification_preview_envelope(&wrap(&with_aead_extra)).expect_err("aead shape"),
        NotificationPreviewError::Shape
    );

    let mut with_version_two = serde_json::to_value(&envelope).expect("envelope value");
    with_version_two["version"] = json!(2);
    assert_eq!(
        parse_notification_preview_envelope(&wrap(&with_version_two)).expect_err("version 2"),
        NotificationPreviewError::Shape
    );

    let mut with_numeric_field = serde_json::to_value(&envelope).expect("envelope value");
    with_numeric_field["previewId"] = json!(7);
    assert_eq!(
        parse_notification_preview_envelope(&wrap(&with_numeric_field)).expect_err("field type"),
        NotificationPreviewError::FieldNotString { field: "previewId" }
    );
}

#[test]
fn parse_rejects_a_missing_key_an_oversized_wire_and_a_foreign_aead() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "body");
    let (_, preview_public) = preview_keypair(&mut rng);
    let wire = build_preview(
        &mut rng,
        &main_wire,
        preview_public,
        &sender.signing_private,
        "test",
        NotificationPreviewKind::Text,
        ISSUED_AT,
    )
    .expect("preview builds");
    let envelope = parse_notification_preview_envelope(&wire).expect("preview parses");

    let mut without_salt = serde_json::to_value(&envelope).expect("envelope value");
    let _ = without_salt
        .as_object_mut()
        .expect("object")
        .remove("saltBase64Url");
    assert_eq!(
        parse_notification_preview_envelope(&wrap(&without_salt)).expect_err("missing key"),
        NotificationPreviewError::Shape
    );

    let oversized = format!(
        "fscpnp1:{}",
        "A".repeat(NOTIFICATION_PREVIEW_MAX_WIRE_BYTES)
    );
    assert_eq!(
        parse_notification_preview_envelope(&oversized).expect_err("oversized wire"),
        NotificationPreviewError::WireTooLarge
    );

    let mut foreign_aead = serde_json::to_value(&envelope).expect("envelope value");
    foreign_aead["aead"]["name"] = json!("chacha20-poly1305");
    assert_eq!(
        parse_notification_preview_envelope(&wrap(&foreign_aead)).expect_err("aead name"),
        NotificationPreviewError::Shape
    );
}

#[test]
fn padding_fills_the_first_bucket_on_the_wire() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "body");
    let (_, preview_public) = preview_keypair(&mut rng);

    let cases = [("test", 128_usize), (&"a".repeat(120), 256)];
    for (preview, bucket) in cases {
        let wire = build_preview(
            &mut rng,
            &main_wire,
            preview_public,
            &sender.signing_private,
            preview,
            NotificationPreviewKind::Text,
            ISSUED_AT,
        )
        .expect("preview builds");
        let envelope = parse_notification_preview_envelope(&wire).expect("preview parses");
        assert_eq!(
            b64u(&envelope.ciphertext_base64_url).len(),
            bucket + 16,
            "a {bucket}-byte plaintext plus its 16-byte tag is the ciphertext"
        );
    }
}

#[test]
fn open_rejects_malformed_plaintext_fields() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let main_wire = build_main_wire(&mut rng, &sender, &receiver, "body");
    let (preview_secret, preview_public) = preview_keypair(&mut rng);

    let ok = json!("ok").to_string();
    let open = |wire: &str| {
        open_preview(
            wire,
            uuid(RECIPIENT),
            uuid(INSTALLATION),
            uuid(PREVIEW_KEY_ID),
            preview_secret.as_bytes(),
            None,
            ISSUED_AT,
        )
    };

    let valid = sealed_preview_wire(
        &main_wire,
        &sender.signing_private,
        preview_public,
        &bucket_plaintext(&ok, "text", ' ', ""),
        ISSUED_AT,
    );
    let opened = open(&valid).expect("the sealed envelope is otherwise well formed");
    assert_eq!(opened.preview, "ok");
    assert_eq!(opened.kind, NotificationPreviewKind::Text);

    let too_long = json!("a".repeat(121)).to_string();
    let cases = [
        (bucket_plaintext(&ok, "sticker", ' ', ""), "an unknown kind"),
        (bucket_plaintext(&ok, "text", 'x', ""), "a non-space pad"),
        (
            bucket_plaintext(&too_long, "text", ' ', ""),
            "a preview over 120 code points",
        ),
        (
            bucket_plaintext(&ok, "text", ' ', r#",\"extra\":1"#),
            "an extra plaintext field",
        ),
    ];
    for (plaintext, description) in cases {
        let wire = sealed_preview_wire(
            &main_wire,
            &sender.signing_private,
            preview_public,
            &plaintext,
            ISSUED_AT,
        );
        assert_eq!(
            open(&wire).expect_err(description),
            NotificationPreviewError::Malformed,
            "{description} must be rejected"
        );
    }
}
