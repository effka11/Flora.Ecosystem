//! Parity tests ported from `products/fscp/ts/src/group.test.ts` (all nine cases)
//! plus negative wire coverage the TS suite leaves to `fscp-core`.

use std::collections::HashSet;

use fscp_core::{GROUP_MAX_MEMBERS, GROUP_WIRE_PREFIX, WIRE_PREFIX, canonical_json};
use fscp_crypto::aad::{
    MessageBodyAadParams, RecipientKeyEnvelopeAadParams, message_body_aad_line,
    recipient_key_envelope_aad_line,
};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::x25519::X25519SecretKey;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    BuildFscpGroupWireEnvelopeParams, DecryptFscpGroupWireEnvelopeParams,
    DecryptFscpWireEnvelopeParams, FscpDecryptError, FscpDecryptFailureCategory,
    FscpGroupDecryptedMessage, FscpGroupRecipientInput, FscpMessageBlock, FscpWireClock,
    GROUP_ENVELOPE_SIGNATURE_CONTEXT_V1, GROUP_MESSAGE_BODY_AAD_DOMAIN_V1,
    GROUP_RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V1, GroupMessageBodyAadParams,
    GroupRecipientKeyEnvelopeAadParams, build_fscp_group_wire_envelope,
    decrypt_fscp_group_wire_envelope, decrypt_fscp_wire_envelope, extract_text_from_plaintext,
    fscp_decrypt_failure_category, group_message_body_aad_line,
    group_recipient_key_envelope_aad_line, is_fscp_group_wire_payload, is_fscp_wire_payload,
};

const CONV: &str = "11111111-2222-4333-8444-555555555555";
const SENDER_UUID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const MEMBER_B_UUID: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const MEMBER_C_UUID: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const OUTSIDER_UUID: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const DEVICE_UUID: &str = "00000000-0000-4000-8000-000000000002";
const EPOCH_UUID: &str = "00000000-0000-4000-8000-000000000001";
const CREATED_AT: &str = "2026-08-02T00:00:00.000Z";

// ── Fixtures ─────────────────────────────────────────────────────────────────

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("test uuid is valid")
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

/// One member: agreement (X25519) and signing (Ed25519) keys plus identity.
struct Member {
    user_uuid: Uuid,
    agreement_secret: [u8; 32],
    agreement_public: [u8; 32],
    signing_private: Vec<u8>,
}

fn member(rng: &mut impl SecureRandom, user_uuid: &str) -> Member {
    let agreement_secret = rand_bytes::<32>(rng);
    let agreement_public = *X25519SecretKey::from_bytes(agreement_secret)
        .public_key()
        .as_bytes();
    let sign_seed = rand_bytes::<32>(rng);
    let signing_keypair = Ed25519Keypair::from_seed(&sign_seed);
    let mut signing_private = Vec::with_capacity(64);
    signing_private.extend_from_slice(&sign_seed);
    signing_private.extend_from_slice(signing_keypair.public_key().as_bytes());
    Member {
        user_uuid: uuid(user_uuid),
        agreement_secret,
        agreement_public,
        signing_private,
    }
}

impl Member {
    fn recipient(&self) -> FscpGroupRecipientInput {
        FscpGroupRecipientInput {
            user_uuid: self.user_uuid,
            agreement_public_key: self.agreement_public,
        }
    }
}

fn test_clock() -> FscpWireClock {
    FscpWireClock {
        message_uuid: uuid("99999999-9999-4999-8999-999999999999"),
        message_key_id: uuid("88888888-8888-4888-8888-888888888888"),
        created_at: CREATED_AT.to_string(),
    }
}

fn params(
    sender: &Member,
    recipients: Vec<FscpGroupRecipientInput>,
    message_body: Option<String>,
    message_payload: Option<Value>,
) -> BuildFscpGroupWireEnvelopeParams {
    BuildFscpGroupWireEnvelopeParams {
        conversation_uuid: uuid(CONV),
        sender_user_uuid: sender.user_uuid,
        sender_agreement_private_key: sender.agreement_secret,
        sender_signing_private_key: sender.signing_private.clone(),
        recipients,
        message_body,
        message_payload,
    }
}

fn build(
    rng: &mut impl SecureRandom,
    sender: &Member,
    recipients: &[&Member],
    body: &str,
) -> String {
    let recipients = recipients.iter().map(|member| member.recipient()).collect();
    build_fscp_group_wire_envelope(
        rng,
        &test_clock(),
        &params(sender, recipients, Some(body.to_string()), None),
    )
    .expect("group build succeeds")
}

fn decrypt(wire: &str, viewer: &Member) -> Result<FscpGroupDecryptedMessage, FscpDecryptError> {
    let viewer_uuid = viewer.user_uuid.to_string();
    decrypt_with_key(wire, &viewer_uuid, &viewer.agreement_secret)
}

fn decrypt_with_key(
    wire: &str,
    viewer_uuid: &str,
    agreement_private_key: &[u8; 32],
) -> Result<FscpGroupDecryptedMessage, FscpDecryptError> {
    decrypt_fscp_group_wire_envelope(&DecryptFscpGroupWireEnvelopeParams {
        wire,
        viewer_user_uuid: viewer_uuid,
        agreement_private_key,
    })
}

fn decode_wire_text(wire: &str) -> String {
    let inner = wire.strip_prefix(GROUP_WIRE_PREFIX).expect("fscpg1 wire");
    String::from_utf8(base64url::decode(inner).expect("base64url envelope")).expect("utf-8 json")
}

fn decode_envelope(wire: &str) -> Value {
    serde_json::from_str(&decode_wire_text(wire)).expect("envelope json")
}

fn wire_from_value(value: &Value) -> String {
    let json = serde_json::to_string(value).expect("value serializes");
    format!("{GROUP_WIRE_PREFIX}{}", base64url::encode(json.as_bytes()))
}

fn wire_from_json_text(json_text: &str) -> String {
    format!(
        "{GROUP_WIRE_PREFIX}{}",
        base64url::encode(json_text.as_bytes())
    )
}

/// Re-sign a hand-edited envelope, so only the parser (not the signature) can
/// reject it — the "authentic but malformed" case.
fn sign_envelope(value: &mut Value, signing_private: &[u8]) {
    let seed: [u8; 32] = signing_private
        .get(..32)
        .expect("seed present")
        .try_into()
        .expect("32-byte seed");
    let signing_keypair = Ed25519Keypair::from_seed(&seed);

    let mut unsigned = value.clone();
    let object = unsigned.as_object_mut().expect("envelope object");
    object.remove("senderSignatureBase64Url");
    let payload = format!(
        "{GROUP_ENVELOPE_SIGNATURE_CONTEXT_V1} | {}",
        canonical_json(&unsigned)
    );
    let signature = signing_keypair.sign_detached(payload.as_bytes());

    let object = value.as_object_mut().expect("envelope object");
    object.insert(
        "senderSignatureBase64Url".to_string(),
        Value::String(base64url::encode(signature.as_bytes())),
    );
}

// ── group.test.ts case 1 ─────────────────────────────────────────────────────

#[test]
fn encrypts_once_and_decrypts_for_every_member_including_the_sender_self_copy() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);
    let member_c = member(&mut rng, MEMBER_C_UUID);

    let wire = build(
        &mut rng,
        &sender,
        &[&member_b, &member_c],
        "Привет, группа!",
    );

    assert!(wire.starts_with(GROUP_WIRE_PREFIX));
    assert!(is_fscp_group_wire_payload(Some(&wire)));
    // A group wire is not a DM wire: the two domains are separated at the prefix.
    assert!(!is_fscp_wire_payload(Some(&wire)));

    for viewer in [&sender, &member_b, &member_c] {
        let opened = decrypt(&wire, viewer).expect("every member decrypts");
        assert_eq!(
            extract_text_from_plaintext(&opened.plaintext),
            "Привет, группа!"
        );
        assert_eq!(opened.conversation_uuid, CONV);
        assert_eq!(opened.sender_user_uuid, SENDER_UUID);
        assert_eq!(opened.created_at, CREATED_AT);
    }
}

// ── group.test.ts case 2 ─────────────────────────────────────────────────────

#[test]
fn envelope_contains_one_sorted_rke_per_member_with_fresh_ephemerals() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    let wire = build(&mut rng, &sender, &[&member_b], "x");

    let envelope = decode_envelope(&wire);
    assert_eq!(envelope["version"], json!(1));
    let recipients = envelope["recipients"].as_array().expect("recipients array");
    assert_eq!(recipients.len(), 2);

    let user_uuids: Vec<String> = recipients
        .iter()
        .map(|row| {
            row["userUuid"]
                .as_str()
                .expect("userUuid string")
                .to_string()
        })
        .collect();
    let mut sorted = user_uuids.clone();
    sorted.sort();
    assert_eq!(user_uuids, sorted, "recipients are sorted by userUuid");
    assert!(
        user_uuids.contains(&SENDER_UUID.to_string()),
        "the sender self-copy is always a recipient row"
    );

    let ephemerals: Vec<&str> = recipients
        .iter()
        .map(|row| {
            row["recipientKeyEnvelope"]["ephemeralPublicKeyBase64Url"]
                .as_str()
                .expect("ephemeral public key")
        })
        .collect();
    let unique: HashSet<&str> = ephemerals.iter().copied().collect();
    assert_eq!(
        unique.len(),
        ephemerals.len(),
        "every row carries a fresh ephemeral"
    );
}

// ── group.test.ts case 3 ─────────────────────────────────────────────────────

#[test]
fn non_member_has_no_recipient_entry_and_cannot_decrypt() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);
    let outsider = member(&mut rng, OUTSIDER_UUID);

    let wire = build(&mut rng, &sender, &[&member_b], "секрет");

    let error = decrypt(&wire, &outsider).expect_err("an outsider has no RKE row");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::NoRecipientEntry
    );
}

// ── group.test.ts case 4 ─────────────────────────────────────────────────────

#[test]
fn wrong_agreement_key_fails_as_rke_unwrap_failed() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);
    let wrong_keys = member(&mut rng, "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee");

    let wire = build(&mut rng, &sender, &[&member_b], "x");

    let error = decrypt_with_key(&wire, MEMBER_B_UUID, &wrong_keys.agreement_secret)
        .expect_err("a foreign agreement key must fail");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::RkeUnwrapFailed
    );
    // Same category through the foreign-error classifier (session FSM input).
    assert_eq!(
        fscp_decrypt_failure_category(&error),
        FscpDecryptFailureCategory::RkeUnwrapFailed
    );
}

// ── group.test.ts case 5 ─────────────────────────────────────────────────────

#[test]
fn tampering_with_signed_fields_is_rejected_as_signature_invalid() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    let wire = build(&mut rng, &sender, &[&member_b], "x");

    // A server/attacker silently drops one member from `recipients`.
    let mut envelope = decode_envelope(&wire);
    let remaining = envelope["recipients"][0].clone();
    envelope["recipients"] = json!([remaining]);

    let error = decrypt(&wire_from_value(&envelope), &sender).expect_err("tampering must fail");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::SignatureInvalid
    );
}

// ── group.test.ts case 6 ─────────────────────────────────────────────────────

#[test]
fn unsigned_group_envelope_is_always_rejected() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    let wire = build(&mut rng, &sender, &[&member_b], "x");

    let mut envelope = decode_envelope(&wire);
    envelope
        .as_object_mut()
        .expect("envelope object")
        .remove("senderSigningPublicKeyBase64Url");

    // No group legacy archive exists, so there is no unsigned read path.
    let error = decrypt(&wire_from_value(&envelope), &member_b).expect_err("unsigned must fail");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::SignatureMissing
    );
}

// ── group.test.ts case 7 ─────────────────────────────────────────────────────

fn media_payload() -> Value {
    json!({
        "type": "blocks",
        "version": 1,
        "blocks": [
            {
                "kind": "voice",
                "assetUuid": "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
                "durationMs": 1500,
                "waveform": [1, 5, 2],
                "contentType": "audio/webm",
                "encryption": {
                    "algorithm": "aes-gcm",
                    "keyBase64Url": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                    "nonceBase64Url": "AAAAAAAAAAAAAAAA",
                },
            },
            {
                "kind": "image",
                "assetUuid": "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
                "contentType": "image/jpeg",
                "encryption": {
                    "algorithm": "aes-gcm",
                    "keyBase64Url": "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
                    "nonceBase64Url": "BBBBBBBBBBBBBBBB",
                },
            },
        ],
        "clientCreatedAt": CREATED_AT,
    })
}

#[test]
fn roundtrips_voice_and_image_blocks_in_group_plaintext() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    let wire = build_fscp_group_wire_envelope(
        &mut rng,
        &test_clock(),
        &params(
            &sender,
            vec![member_b.recipient()],
            None,
            Some(media_payload()),
        ),
    )
    .expect("group build succeeds");

    let opened = decrypt(&wire, &member_b).expect("member decrypts media");
    let blocks = &opened.plaintext.blocks;
    assert_eq!(blocks.len(), 2);

    match &blocks[0] {
        FscpMessageBlock::Voice {
            asset_uuid,
            duration_ms,
            waveform,
            content_type,
            ..
        } => {
            assert_eq!(asset_uuid, "dddddddd-dddd-4ddd-8ddd-dddddddddddd");
            assert_eq!(*duration_ms, 1500);
            assert_eq!(waveform.as_slice(), [1.0, 5.0, 2.0]);
            assert_eq!(content_type, "audio/webm");
        }
        other => panic!("expected a voice block, got {other:?}"),
    }

    match &blocks[1] {
        FscpMessageBlock::Image { asset_uuid, .. } => {
            assert_eq!(asset_uuid, "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee");
        }
        other => panic!("expected an image block, got {other:?}"),
    }
}

// ── group.test.ts case 8 ─────────────────────────────────────────────────────

#[test]
fn rejects_more_than_the_member_limit() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let one = member(&mut rng, MEMBER_B_UUID);

    let recipients: Vec<FscpGroupRecipientInput> = (0..GROUP_MAX_MEMBERS)
        .map(|index| FscpGroupRecipientInput {
            user_uuid: uuid(&format!("00000000-0000-4000-8000-{:012}", index + 1)),
            agreement_public_key: one.agreement_public,
        })
        .collect();

    let error = build_fscp_group_wire_envelope(
        &mut rng,
        &test_clock(),
        &params(&sender, recipients, Some("x".to_string()), None),
    )
    .expect_err("GROUP_MAX_MEMBERS + sender must be rejected");
    assert!(error.to_string().contains("участников"), "{error}");

    // The boundary itself (sender + 127 others = 128 rows) is still accepted.
    let recipients: Vec<FscpGroupRecipientInput> = (0..GROUP_MAX_MEMBERS - 1)
        .map(|index| FscpGroupRecipientInput {
            user_uuid: uuid(&format!("00000000-0000-4000-8000-{:012}", index + 1)),
            agreement_public_key: one.agreement_public,
        })
        .collect();
    let wire = build_fscp_group_wire_envelope(
        &mut rng,
        &test_clock(),
        &params(&sender, recipients, Some("x".to_string()), None),
    )
    .expect("the full roster is accepted");
    assert_eq!(
        decode_envelope(&wire)["recipients"]
            .as_array()
            .expect("recipients")
            .len(),
        GROUP_MAX_MEMBERS
    );
}

// ── group.test.ts case 9 ─────────────────────────────────────────────────────

#[test]
fn aad_lines_are_domain_separated_from_dm_v1() {
    let body_params = GroupMessageBodyAadParams {
        conversation_uuid: CONV,
        key_epoch_id: EPOCH_UUID,
        message_uuid: "99999999-9999-4999-8999-999999999999",
        message_key_id: "88888888-8888-4888-8888-888888888888",
        sender_user_uuid: SENDER_UUID,
        sender_device_uuid: DEVICE_UUID,
        created_at: CREATED_AT,
    };
    let body = group_message_body_aad_line(&body_params);
    assert_eq!(
        body,
        "flora.messaging.group-message.v1 | 11111111-2222-4333-8444-555555555555 | \
         00000000-0000-4000-8000-000000000001 | 99999999-9999-4999-8999-999999999999 | \
         88888888-8888-4888-8888-888888888888 | aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa | \
         00000000-0000-4000-8000-000000000002 | 2026-08-02T00:00:00.000Z"
    );

    let rke_params = GroupRecipientKeyEnvelopeAadParams {
        conversation_uuid: CONV,
        key_epoch_id: EPOCH_UUID,
        message_uuid: "99999999-9999-4999-8999-999999999999",
        message_key_id: "88888888-8888-4888-8888-888888888888",
        sender_user_uuid: SENDER_UUID,
        sender_device_uuid: DEVICE_UUID,
        recipient_user_uuid: MEMBER_B_UUID,
        recipient_device_uuid: DEVICE_UUID,
        recipient_agreement_public_key_id: "77777777-7777-4777-8777-777777777777",
    };
    let rke = group_recipient_key_envelope_aad_line(&rke_params);
    assert!(rke.starts_with("flora.messaging.group-recipient-key-envelope.v1 | "));
    assert_eq!(
        rke,
        "flora.messaging.group-recipient-key-envelope.v1 | \
         11111111-2222-4333-8444-555555555555 | 00000000-0000-4000-8000-000000000001 | \
         99999999-9999-4999-8999-999999999999 | 88888888-8888-4888-8888-888888888888 | \
         aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa | 00000000-0000-4000-8000-000000000002 | \
         bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb | 00000000-0000-4000-8000-000000000002 | \
         77777777-7777-4777-8777-777777777777"
    );

    // Same components, different domain line: DM v1 and FSCP-G v1 never collide.
    let dm_body = message_body_aad_line(&MessageBodyAadParams {
        conversation_uuid: CONV,
        key_epoch_id: EPOCH_UUID,
        message_uuid: "99999999-9999-4999-8999-999999999999",
        message_key_id: "88888888-8888-4888-8888-888888888888",
        sender_user_uuid: SENDER_UUID,
        sender_device_uuid: DEVICE_UUID,
        created_at: CREATED_AT,
        frank_tag_base64_url: None,
    });
    assert_ne!(dm_body, body);
    assert!(dm_body.starts_with("flora.messaging.message.v1 | "));

    let dm_rke = recipient_key_envelope_aad_line(&RecipientKeyEnvelopeAadParams {
        conversation_uuid: CONV,
        key_epoch_id: EPOCH_UUID,
        message_uuid: "99999999-9999-4999-8999-999999999999",
        message_key_id: "88888888-8888-4888-8888-888888888888",
        sender_user_uuid: SENDER_UUID,
        sender_device_uuid: DEVICE_UUID,
        recipient_user_uuid: MEMBER_B_UUID,
        recipient_device_uuid: DEVICE_UUID,
        recipient_agreement_public_key_id: "77777777-7777-4777-8777-777777777777",
    });
    assert_ne!(dm_rke, rke);

    // UUID components are lowercased; `createdAt` is copied verbatim.
    let upper = group_message_body_aad_line(&GroupMessageBodyAadParams {
        conversation_uuid: &CONV.to_uppercase(),
        sender_user_uuid: &SENDER_UUID.to_uppercase(),
        ..body_params
    });
    assert_eq!(upper, body);

    assert_eq!(
        GROUP_MESSAGE_BODY_AAD_DOMAIN_V1,
        "flora.messaging.group-message.v1"
    );
    assert_eq!(
        GROUP_RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V1,
        "flora.messaging.group-recipient-key-envelope.v1"
    );
    assert_eq!(
        GROUP_ENVELOPE_SIGNATURE_CONTEXT_V1,
        "flora.messaging.group-envelope-signature.v1"
    );
}

// ── Negative coverage the TS suite leaves to `fscp-core` ─────────────────────

#[test]
fn duplicate_and_self_recipients_are_deduplicated() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    let wire = build(&mut rng, &sender, &[&member_b, &member_b, &sender], "x");

    let envelope = decode_envelope(&wire);
    let user_uuids: Vec<&str> = envelope["recipients"]
        .as_array()
        .expect("recipients")
        .iter()
        .map(|row| row["userUuid"].as_str().expect("userUuid"))
        .collect();
    assert_eq!(user_uuids, vec![SENDER_UUID, MEMBER_B_UUID]);
}

#[test]
fn envelope_fields_follow_the_frozen_wire_order() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    let wire = build(&mut rng, &sender, &[&member_b], "x");
    let json_text = decode_wire_text(&wire);

    let expected = [
        "version",
        "messageUuid",
        "conversationUuid",
        "keyEpochId",
        "senderUserUuid",
        "senderDeviceUuid",
        "messageKeyId",
        "createdAt",
        "ciphertextBase64Url",
        "aead",
        "recipients",
        "senderSigningPublicKeyBase64Url",
        "senderSignatureBase64Url",
    ];
    let positions: Vec<usize> = expected
        .iter()
        .map(|field| {
            json_text
                .find(&format!("\"{field}\":"))
                .unwrap_or_else(|| panic!("field {field} is missing from the wire"))
        })
        .collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "wire fields are out of order: {json_text}"
    );
}

#[test]
fn group_wire_is_never_readable_as_a_dm_wire() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);
    let wire = build(&mut rng, &sender, &[&member_b], "x");

    assert!(!is_fscp_group_wire_payload(None));
    assert!(!is_fscp_group_wire_payload(Some("fscp1:AAAA")));
    assert!(!is_fscp_wire_payload(None));
    assert!(!is_fscp_wire_payload(Some(GROUP_WIRE_PREFIX)));
    assert!(!GROUP_WIRE_PREFIX.starts_with(WIRE_PREFIX));

    let error = decrypt_fscp_wire_envelope(&DecryptFscpWireEnvelopeParams {
        wire: &wire,
        viewer_user_uuid: SENDER_UUID,
        agreement_private_key: &sender.agreement_secret,
        allow_unsigned_legacy: false,
    })
    .expect_err("the DM reader must reject a group wire");
    assert_eq!(error.category(), FscpDecryptFailureCategory::NotFscpWire);
}

#[test]
fn rejects_a_foreign_prefix() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);

    for wire in ["", "fscp1:AAAA", "fscporg1:AAAA"] {
        let error = decrypt_with_key(wire, SENDER_UUID, &sender.agreement_secret)
            .expect_err("a non-fscpg1 wire must be rejected");
        assert_eq!(error.category(), FscpDecryptFailureCategory::NotFscpWire);
    }
}

#[test]
fn rejects_malformed_envelope_shapes() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    // Not base64url at all.
    let error = decrypt_with_key(
        &format!("{GROUP_WIRE_PREFIX}!!!not-base64!!!"),
        SENDER_UUID,
        &sender.agreement_secret,
    )
    .expect_err("bad base64url must be rejected");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );

    // Valid base64url, JSON that is not an object.
    let error = decrypt_with_key(
        &wire_from_json_text("[]"),
        SENDER_UUID,
        &sender.agreement_secret,
    )
    .expect_err("a non-object envelope must be rejected");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );

    let wire = build(&mut rng, &sender, &[&member_b], "x");

    // `recipients` is not an array.
    let mut envelope = decode_envelope(&wire);
    envelope["recipients"] = json!({});
    let error = decrypt_with_key(
        &wire_from_value(&envelope),
        SENDER_UUID,
        &sender.agreement_secret,
    )
    .expect_err("a non-array recipients field must be rejected");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );

    // Unsupported version (checked before the signature, as in the TS SoT).
    let mut envelope = decode_envelope(&wire);
    envelope["version"] = json!(2);
    let error = decrypt_with_key(
        &wire_from_value(&envelope),
        SENDER_UUID,
        &sender.agreement_secret,
    )
    .expect_err("version 2 must be rejected");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );
}

#[test]
fn rejects_a_malformed_recipient_row_of_an_authentic_envelope() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    let wire = build(&mut rng, &sender, &[&member_b], "x");

    // Sorted rows start with the sender (`aaaa…`), so the broken row is the one
    // the viewer would read.
    let mut envelope = decode_envelope(&wire);
    envelope["recipients"][0]["recipientKeyEnvelope"] = Value::Null;
    sign_envelope(&mut envelope, &sender.signing_private);

    let error = decrypt_with_key(
        &wire_from_value(&envelope),
        SENDER_UUID,
        &sender.agreement_secret,
    )
    .expect_err("a malformed row must be rejected");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );
}

#[test]
fn rejects_a_body_that_does_not_belong_to_the_rke_key() {
    let mut rng = sequence_random();
    let sender = member(&mut rng, SENDER_UUID);
    let member_b = member(&mut rng, MEMBER_B_UUID);

    let wire = build(&mut rng, &sender, &[&member_b], "x");

    // Re-sign a body ciphertext that the (unchanged) wrapped message key cannot
    // open: the RKE succeeds, the body AEAD fails.
    let mut envelope = decode_envelope(&wire);
    envelope["ciphertextBase64Url"] = Value::String(base64url::encode(&[0_u8; 64]));
    sign_envelope(&mut envelope, &sender.signing_private);

    let error = decrypt_with_key(
        &wire_from_value(&envelope),
        MEMBER_B_UUID,
        &member_b.agreement_secret,
    )
    .expect_err("a foreign body must fail the AEAD tag");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::BodyDecryptFailed
    );
}
