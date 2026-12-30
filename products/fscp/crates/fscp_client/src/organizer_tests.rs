//! Parity tests ported from `products/fscp/ts/src/chat_organizer.test.ts` (all five
//! cases) plus negative coverage for malformed wire, the plaintext limits and the
//! AAD binding of the revision and the key epoch.

use fscp_core::{ORGANIZER_WIRE_PREFIX, canonical_json};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::random::{SecureRandom, random_bytes};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    BuildFscpOrganizerWireEnvelopeParams, DecryptFscpOrganizerWireEnvelopeParams,
    FSCP_ORGANIZER_LABEL_MAX, FSCP_ORGANIZER_MAX_ENTITIES, FscpDecryptError,
    FscpDecryptFailureCategory, FscpOrganizerAvatarUri, FscpOrganizerDecrypted,
    FscpOrganizerEntityKind, FscpOrganizerNormalizeFallback, ORGANIZER_SIGNATURE_DOMAIN,
    OrganizerEnvelopeBuildError, OrganizerKeyEnvelopeAadParams, OrganizerStateAadParams,
    build_fscp_organizer_wire_envelope, decrypt_fscp_organizer_wire_envelope,
    empty_fscp_organizer_state, is_fscp_group_wire_payload, is_fscp_organizer_wire_payload,
    is_fscp_wire_payload, normalize_fscp_organizer_state, organizer_key_envelope_aad_line,
    organizer_state_aad_line,
};

const OWNER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const OTHER_OWNER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const PEER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const ARCHIVED_PEER: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const CONV: &str = "11111111-2222-4333-8444-555555555555";
const UPDATED_AT: &str = "2026-08-02T10:00:00.000Z";
const NOW_MS: i64 = 1_754_000_000_000;

// ── Fixtures ─────────────────────────────────────────────────────────────────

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

/// The owner: agreement (X25519) and signing (Ed25519) keys plus identity.
struct Owner {
    id: Uuid,
    agreement_secret: [u8; 32],
    signing_private: Vec<u8>,
}

fn owner(rng: &mut impl SecureRandom, user_uuid: &str) -> Owner {
    let agreement_secret = rand_bytes::<32>(rng);
    let sign_seed = rand_bytes::<32>(rng);
    let signing_keypair = Ed25519Keypair::from_seed(&sign_seed);
    let mut signing_private = Vec::with_capacity(64);
    signing_private.extend_from_slice(&sign_seed);
    signing_private.extend_from_slice(signing_keypair.public_key().as_bytes());
    Owner {
        id: Uuid::parse_str(user_uuid).expect("owner uuid is valid"),
        agreement_secret,
        signing_private,
    }
}

/// The `sampleState()` of `chat_organizer.test.ts`.
fn sample_state() -> Value {
    json!({
        "type": "chat-organizer",
        "version": 1,
        "entities": [{
            "id": "fld_1",
            "kind": "folder",
            "label": "Работа",
            "icon": "briefcase-outline",
            "memberPeerUuids": ["bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"],
            "memberConversationUuids": ["11111111-2222-4333-8444-555555555555"],
            "createdAtMs": 1_754_000_000_000_i64,
        }],
        "archivedByPeer": { "cccccccc-cccc-4ccc-8ccc-cccccccccccc": true },
        "mutedByPeer": {},
        "archivedByConversation": { "11111111-2222-4333-8444-555555555555": true },
        "mutedByConversation": {},
        "clientUpdatedAt": "2026-08-02T10:00:00.000Z",
    })
}

fn empty_state_value() -> Value {
    serde_json::to_value(empty_fscp_organizer_state(UPDATED_AT)).expect("empty state serializes")
}

fn fallback() -> FscpOrganizerNormalizeFallback<'static> {
    FscpOrganizerNormalizeFallback {
        created_at_ms: NOW_MS,
        client_updated_at: UPDATED_AT,
    }
}

fn build(rng: &mut impl SecureRandom, owner: &Owner, revision: u64, state: &Value) -> String {
    build_fscp_organizer_wire_envelope(
        rng,
        &BuildFscpOrganizerWireEnvelopeParams {
            owner_user_uuid: owner.id,
            owner_agreement_private_key: owner.agreement_secret,
            owner_signing_private_key: &owner.signing_private,
            revision,
            state,
            updated_at: UPDATED_AT,
            now_ms: NOW_MS,
        },
    )
    .expect("organizer build succeeds")
}

fn decrypt(wire: &str, owner: &Owner) -> Result<FscpOrganizerDecrypted, FscpDecryptError> {
    decrypt_with(wire, &owner.id.to_string(), &owner.agreement_secret)
}

fn decrypt_with(
    wire: &str,
    owner_user_uuid: &str,
    agreement_private_key: &[u8; 32],
) -> Result<FscpOrganizerDecrypted, FscpDecryptError> {
    decrypt_fscp_organizer_wire_envelope(&DecryptFscpOrganizerWireEnvelopeParams {
        wire,
        owner_user_uuid,
        agreement_private_key,
        normalize_fallback: fallback(),
    })
}

fn decode_wire_text(wire: &str) -> String {
    let inner = wire
        .strip_prefix(ORGANIZER_WIRE_PREFIX)
        .expect("fscporg1 wire");
    String::from_utf8(base64url::decode(inner).expect("base64url envelope")).expect("utf-8 json")
}

fn decode_envelope(wire: &str) -> Value {
    serde_json::from_str(&decode_wire_text(wire)).expect("envelope json")
}

fn wire_from_value(value: &Value) -> String {
    let json = serde_json::to_string(value).expect("value serializes");
    format!(
        "{ORGANIZER_WIRE_PREFIX}{}",
        base64url::encode(json.as_bytes())
    )
}

fn wire_from_json_text(json_text: &str) -> String {
    format!(
        "{ORGANIZER_WIRE_PREFIX}{}",
        base64url::encode(json_text.as_bytes())
    )
}

/// Re-sign a hand-edited envelope, so only the AAD (not the signature) can
/// reject it — the "authentic but rebound" case.
fn sign_envelope(value: &mut Value, signing_private: &[u8]) {
    let seed: [u8; 32] = signing_private
        .get(..32)
        .expect("seed present")
        .try_into()
        .expect("32-byte seed");
    let signing_keypair = Ed25519Keypair::from_seed(&seed);

    let mut unsigned = value.clone();
    unsigned
        .as_object_mut()
        .expect("envelope object")
        .remove("ownerSignatureBase64Url");
    let payload = format!(
        "{ORGANIZER_SIGNATURE_DOMAIN} | {}",
        canonical_json(&unsigned)
    );
    let signature = signing_keypair.sign_detached(payload.as_bytes());

    value.as_object_mut().expect("envelope object").insert(
        "ownerSignatureBase64Url".to_string(),
        Value::String(base64url::encode(signature.as_bytes())),
    );
}

// ── chat_organizer.test.ts case 1 ─────────────────────────────────────────────

#[test]
fn round_trips_folder_and_archive_state_through_the_self_encrypted_wire() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);

    let wire = build(&mut rng, &owner, 3, &sample_state());

    assert!(is_fscp_organizer_wire_payload(Some(&wire)));
    // The three wire domains are separated at the prefix.
    assert!(!is_fscp_wire_payload(Some(&wire)));
    assert!(!is_fscp_group_wire_payload(Some(&wire)));

    let opened = decrypt(&wire, &owner).expect("the owner decrypts the state");
    assert_eq!(opened.revision, 3);
    assert_eq!(opened.updated_at, UPDATED_AT);

    assert_eq!(opened.state.entities.len(), 1);
    let entity = &opened.state.entities[0];
    assert_eq!(entity.id, "fld_1");
    assert_eq!(entity.kind, FscpOrganizerEntityKind::Folder);
    assert_eq!(entity.label, "Работа");
    assert_eq!(entity.icon.as_deref(), Some("briefcase-outline"));
    assert_eq!(entity.avatar_uri, FscpOrganizerAvatarUri::Absent);
    assert_eq!(entity.member_peer_uuids, vec![PEER.to_string()]);
    assert_eq!(entity.member_conversation_uuids, vec![CONV.to_string()]);
    assert_eq!(entity.created_at_ms, NOW_MS);
    assert_eq!(
        opened.state.archived_by_peer.get(ARCHIVED_PEER),
        Some(&true)
    );
    assert_eq!(opened.state.archived_by_conversation.get(CONV), Some(&true));
    assert!(opened.state.muted_by_peer.is_empty());
    assert!(opened.state.muted_by_conversation.is_empty());
    assert_eq!(opened.state.client_updated_at, UPDATED_AT);

    // Owner matching is case-insensitive, as `trim().toLowerCase()` in the SoT.
    let uppercase = decrypt_with(&wire, &OWNER.to_uppercase(), &owner.agreement_secret)
        .expect("an upper-cased owner id still matches");
    assert_eq!(uppercase.revision, 3);
}

// ── chat_organizer.test.ts case 2 ─────────────────────────────────────────────

#[test]
fn server_or_another_user_cannot_read_folder_names_from_the_wire() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);

    let wire = build(&mut rng, &owner, 1, &sample_state());

    // The label must not appear in the open part of the wire in any encoding.
    let inner = decode_wire_text(&wire);
    assert!(!inner.contains("Работа"));
    assert!(!inner.contains(&base64url::encode("Работа".as_bytes())));

    // A stranger's agreement key does not unwrap the state key.
    let stranger = self::owner(&mut rng, OTHER_OWNER);
    let error = decrypt_with(&wire, OWNER, &stranger.agreement_secret)
        .expect_err("a foreign agreement key must fail");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::RkeUnwrapFailed
    );
}

// ── chat_organizer.test.ts case 3 ─────────────────────────────────────────────

#[test]
fn revision_is_bound_by_aad_swapping_the_revision_field_breaks_decrypt() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);

    let wire = build(&mut rng, &owner, 5, &sample_state());

    let mut envelope = decode_envelope(&wire);
    envelope["revision"] = json!(6);
    let tampered = wire_from_value(&envelope);

    // The signature covers the revision — the first line of defence.
    let error = decrypt(&tampered, &owner).expect_err("a swapped revision must fail");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::SignatureInvalid
    );

    // The AAD binds it as well: an authentic envelope re-signed over another
    // revision still fails to unwrap the state key.
    let mut rebound = decode_envelope(&wire);
    rebound["revision"] = json!(6);
    sign_envelope(&mut rebound, &owner.signing_private);
    let error = decrypt(&wire_from_value(&rebound), &owner)
        .expect_err("the revision is part of the key envelope AAD");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::RkeUnwrapFailed
    );
}

// ── chat_organizer.test.ts case 4 ─────────────────────────────────────────────

#[test]
fn rejects_envelope_of_another_owner() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);

    let wire = build(&mut rng, &owner, 1, &empty_state_value());

    let error = decrypt_with(&wire, OTHER_OWNER, &owner.agreement_secret)
        .expect_err("another user must not open the blob");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::NoRecipientEntry
    );
}

// ── chat_organizer.test.ts case 5 ─────────────────────────────────────────────

#[test]
fn normalize_drops_unknown_entity_kinds_and_tolerates_unknown_top_level_fields() {
    let raw = json!({
        "type": "chat-organizer",
        "version": 1,
        "entities": [
            {
                "id": "fld_1",
                "kind": "folder",
                "label": "A",
                "memberPeerUuids": ["x", "x", " "],
                "memberConversationUuids": [],
                "createdAtMs": 1,
            },
            { "id": "future_1", "kind": "smart-folder", "label": "Z" },
        ],
        "archivedByPeer": { "p1": true, "p2": false },
        "mutedByPeer": {},
        "archivedByConversation": {},
        "mutedByConversation": {},
        "clientUpdatedAt": "2026-08-02T10:00:00.000Z",
        "pad": "0000",
        "futureField": { "anything": 1 },
    });
    let state = normalize_fscp_organizer_state(&raw, &fallback()).expect("state normalises");

    assert_eq!(state.entities.len(), 1);
    assert_eq!(state.entities[0].member_peer_uuids, vec!["x"]);
    assert_eq!(state.archived_by_peer.get("p1"), Some(&true));
    assert_eq!(state.archived_by_peer.len(), 1, "only `true` flags survive");
    assert_eq!(state.client_updated_at, "2026-08-02T10:00:00.000Z");

    // A state of another type/version fails closed.
    let wrong_type = json!({ "type": "chat-list", "version": 1 });
    assert_eq!(
        normalize_fscp_organizer_state(&wrong_type, &fallback()),
        Err(crate::OrganizerStateError)
    );
    let wrong_version = json!({ "type": "chat-organizer", "version": 2 });
    assert_eq!(
        normalize_fscp_organizer_state(&wrong_version, &fallback()),
        Err(crate::OrganizerStateError)
    );
    assert_eq!(
        normalize_fscp_organizer_state(&json!([]), &fallback()),
        Err(crate::OrganizerStateError)
    );
}

// ── Negative: malformed wire and shape ───────────────────────────────────────

#[test]
fn malformed_wire_and_shape_are_rejected() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);
    let key = owner.agreement_secret;

    let error =
        decrypt_with("fscp1:AAAA", OWNER, &key).expect_err("a DM wire is not an organizer wire");
    assert_eq!(error.category(), FscpDecryptFailureCategory::NotFscpWire);

    let error = decrypt_with(&format!("{ORGANIZER_WIRE_PREFIX}!!!"), OWNER, &key)
        .expect_err("a non-base64url body is malformed");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );

    for text in ["not json", "[]", r#"{"version":1}"#] {
        let error = decrypt_with(&wire_from_json_text(text), OWNER, &key)
            .expect_err("a non-envelope body is malformed");
        assert_eq!(
            error.category(),
            FscpDecryptFailureCategory::MalformedEnvelope,
            "{text}"
        );
    }

    let wire = build(&mut rng, &owner, 2, &sample_state());

    // Unsupported version, checked before the signature.
    let mut envelope = decode_envelope(&wire);
    envelope["version"] = json!(2);
    let error = decrypt(&wire_from_value(&envelope), &owner).expect_err("version 2 is unsupported");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );

    // Revision 0 is never a valid revision.
    let mut envelope = decode_envelope(&wire);
    envelope["revision"] = json!(0);
    let error = decrypt(&wire_from_value(&envelope), &owner).expect_err("revision 0 is invalid");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );

    // A signed envelope with a foreign key-envelope algorithm is refused.
    let mut envelope = decode_envelope(&wire);
    envelope["keyEnvelope"]["algorithm"] = json!("x25519-plain");
    sign_envelope(&mut envelope, &owner.signing_private);
    let error = decrypt(&wire_from_value(&envelope), &owner)
        .expect_err("a foreign RKE algorithm is refused");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );
}

// ── Negative: signature ──────────────────────────────────────────────────────

#[test]
fn signature_is_required_and_tampering_is_rejected() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);
    let wire = build(&mut rng, &owner, 1, &sample_state());

    let mut unsigned = decode_envelope(&wire);
    unsigned
        .as_object_mut()
        .expect("envelope object")
        .remove("ownerSigningPublicKeyBase64Url");
    let error = decrypt(&wire_from_value(&unsigned), &owner)
        .expect_err("a nameless signing key is a downgrade");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::SignatureMissing
    );

    // A missing signature string is verified (and fails) exactly like a wrong
    // one in the SoT: `signature_missing` is reserved for the absent public key.
    let mut unsigned = decode_envelope(&wire);
    unsigned
        .as_object_mut()
        .expect("envelope object")
        .remove("ownerSignatureBase64Url");
    let error = decrypt(&wire_from_value(&unsigned), &owner).expect_err("a signature is required");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::SignatureInvalid
    );

    let mut tampered = decode_envelope(&wire);
    tampered["ciphertextBase64Url"] = json!(base64url::encode(&[0_u8; 48]));
    let error = decrypt(&wire_from_value(&tampered), &owner)
        .expect_err("a substituted ciphertext breaks the signature");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::SignatureInvalid
    );
}

// ── Negative: AAD bindings ───────────────────────────────────────────────────

#[test]
fn key_epoch_and_updated_at_are_bound_by_the_aad_lines() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);
    let wire = build(&mut rng, &owner, 4, &sample_state());

    // `keyEpochId` is part of the key-envelope AAD: a re-signed envelope with
    // another epoch cannot unwrap the state key.
    let mut rebound = decode_envelope(&wire);
    rebound["keyEpochId"] = json!("00000000-0000-4000-8000-000000000099");
    sign_envelope(&mut rebound, &owner.signing_private);
    let error = decrypt(&wire_from_value(&rebound), &owner)
        .expect_err("the key epoch is part of the key envelope AAD");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::RkeUnwrapFailed
    );

    // `updatedAt` is part of the body AAD only, so the key unwraps and the body
    // tag fails.
    let mut rebound = decode_envelope(&wire);
    rebound["updatedAt"] = json!("2026-08-02T10:00:01.000Z");
    sign_envelope(&mut rebound, &owner.signing_private);
    let error =
        decrypt(&wire_from_value(&rebound), &owner).expect_err("updatedAt is part of the body AAD");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::BodyDecryptFailed
    );
}

#[test]
fn aad_lines_match_the_typescript_layout() {
    let state_line = organizer_state_aad_line(&OrganizerStateAadParams {
        owner_user_uuid: "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA",
        key_epoch_id: "00000000-0000-4000-8000-000000000001",
        revision: 3,
        updated_at: "2026-08-02T10:00:00.000Z",
    });
    assert_eq!(
        state_line,
        "flora.messaging.chat-organizer.v1 | aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa | 00000000-0000-4000-8000-000000000001 | 3 | 2026-08-02T10:00:00.000Z"
    );

    let key_line = organizer_key_envelope_aad_line(&OrganizerKeyEnvelopeAadParams {
        owner_user_uuid: "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA",
        key_epoch_id: "00000000-0000-4000-8000-000000000001",
        revision: 3,
        recipient_agreement_public_key_id: "23971987-91DA-5B01-A5D7-4B857B80031C",
    });
    assert_eq!(
        key_line,
        "flora.messaging.chat-organizer-key-envelope.v1 | aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa | 00000000-0000-4000-8000-000000000001 | 3 | 23971987-91da-5b01-a5d7-4b857b80031c"
    );
}

// ── Negative: plaintext limits ───────────────────────────────────────────────

#[test]
fn labels_are_capped_at_the_typescript_limit() {
    let raw = json!({
        "type": "chat-organizer",
        "version": 1,
        "entities": [
            { "id": "fld_1", "kind": "folder", "label": "A".repeat(200), "createdAtMs": 1 },
            { "id": "fld_2", "kind": "folder", "label": "😀".repeat(41), "createdAtMs": 1 },
            { "id": "fld_3", "kind": "folder", "label": "   ", "createdAtMs": 1 },
            {
                "id": "fld_4",
                "kind": "group",
                "label": " x ",
                "icon": "  ",
                "avatarUri": null,
                "memberPeerUuids": [1, null, "p"],
                "createdAtMs": "not a number",
            },
        ],
    });
    let state = normalize_fscp_organizer_state(&raw, &fallback()).expect("state normalises");

    // The blank label is dropped, the three others survive.
    assert_eq!(state.entities.len(), 3);
    assert_eq!(
        state.entities[0].label,
        "A".repeat(FSCP_ORGANIZER_LABEL_MAX)
    );
    // 82 UTF-16 code units truncate to 80: 40 astral characters, no split pair.
    assert_eq!(state.entities[1].label, "😀".repeat(40));

    let group = &state.entities[2];
    assert_eq!(group.kind, FscpOrganizerEntityKind::Group);
    assert_eq!(group.label, "x");
    assert_eq!(group.icon, None, "a blank icon is absent");
    assert_eq!(group.avatar_uri, FscpOrganizerAvatarUri::Null);
    assert_eq!(group.member_peer_uuids, vec!["p"]);
    assert_eq!(group.member_conversation_uuids, Vec::<String>::new());
    assert_eq!(
        group.created_at_ms, NOW_MS,
        "the fallback instant is injected"
    );
}

#[test]
fn entity_cap_is_rejected_on_build_and_truncated_on_normalize() {
    let entities: Vec<Value> = (0..FSCP_ORGANIZER_MAX_ENTITIES + 6)
        .map(|index| {
            json!({
                "id": format!("fld_{index}"),
                "kind": "folder",
                "label": "L",
                "createdAtMs": 1,
            })
        })
        .collect();
    let raw = json!({
        "type": "chat-organizer",
        "version": 1,
        "entities": entities,
        "clientUpdatedAt": UPDATED_AT,
    });

    let state = normalize_fscp_organizer_state(&raw, &fallback()).expect("state normalises");
    assert_eq!(state.entities.len(), FSCP_ORGANIZER_MAX_ENTITIES);

    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);
    let error = build_fscp_organizer_wire_envelope(
        &mut rng,
        &BuildFscpOrganizerWireEnvelopeParams {
            owner_user_uuid: owner.id,
            owner_agreement_private_key: owner.agreement_secret,
            owner_signing_private_key: &owner.signing_private,
            revision: 1,
            state: &raw,
            updated_at: UPDATED_AT,
            now_ms: NOW_MS,
        },
    )
    .expect_err("an oversized state must not be sealed");
    assert!(matches!(
        error,
        OrganizerEnvelopeBuildError::TooManyEntities { requested, max }
            if requested == FSCP_ORGANIZER_MAX_ENTITIES + 6 && max == FSCP_ORGANIZER_MAX_ENTITIES
    ));
}

#[test]
fn revision_zero_is_rejected_on_build() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);
    let error = build_fscp_organizer_wire_envelope(
        &mut rng,
        &BuildFscpOrganizerWireEnvelopeParams {
            owner_user_uuid: owner.id,
            owner_agreement_private_key: owner.agreement_secret,
            owner_signing_private_key: &owner.signing_private,
            revision: 0,
            state: &sample_state(),
            updated_at: UPDATED_AT,
            now_ms: NOW_MS,
        },
    )
    .expect_err("revision 0 must not be sealed");
    assert!(matches!(
        error,
        OrganizerEnvelopeBuildError::RevisionMustBePositive
    ));
}

// ── Layout parity (pinned strings) ───────────────────────────────────────────

#[test]
fn plaintext_json_layout_matches_the_typescript_stringify_output() {
    let state = normalize_fscp_organizer_state(&sample_state(), &fallback()).expect("state");
    let json = serde_json::to_string(&state).expect("state serializes");
    assert_eq!(
        json,
        r#"{"type":"chat-organizer","version":1,"entities":[{"id":"fld_1","kind":"folder","label":"Работа","icon":"briefcase-outline","memberPeerUuids":["bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"],"memberConversationUuids":["11111111-2222-4333-8444-555555555555"],"createdAtMs":1754000000000}],"archivedByPeer":{"cccccccc-cccc-4ccc-8ccc-cccccccccccc":true},"mutedByPeer":{},"archivedByConversation":{"11111111-2222-4333-8444-555555555555":true},"mutedByConversation":{},"clientUpdatedAt":"2026-08-02T10:00:00.000Z"}"#,
        "an absent avatarUri is omitted, exactly like `undefined` in the SoT"
    );

    // The padded form only appends the `pad` field and always reaches its bucket.
    let padded = crate::pad_plaintext_json_v1(&json);
    assert!(padded.ends_with("\"}"), "{padded}");
    assert!(padded.contains("\"pad\":\""), "{padded}");
    assert_eq!(
        padded.len(),
        crate::fscp_plaintext_bucket_bytes(json.len()),
        "padding fills the length bucket"
    );
}

#[test]
fn wire_json_field_order_matches_the_typescript_layout() {
    let mut rng = sequence_random();
    let owner = owner(&mut rng, OWNER);
    let wire = build(&mut rng, &owner, 3, &sample_state());
    let envelope = decode_envelope(&wire);

    let keys: Vec<&str> = envelope
        .as_object()
        .expect("envelope object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "version",
            "ownerUserUuid",
            "keyEpochId",
            "revision",
            "updatedAt",
            "ciphertextBase64Url",
            "aead",
            "keyEnvelope",
            "ownerSigningPublicKeyBase64Url",
            "ownerSignatureBase64Url",
        ]
    );

    let key_envelope_keys: Vec<&str> = envelope["keyEnvelope"]
        .as_object()
        .expect("keyEnvelope object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        key_envelope_keys,
        [
            "version",
            "algorithm",
            "ephemeralPublicKeyBase64Url",
            "recipientAgreementPublicKeyId",
            "preKeyId",
            "saltBase64Url",
            "aead",
            "ciphertextBase64Url",
        ]
    );

    assert_eq!(envelope["keyEnvelope"]["preKeyId"], Value::Null);
    assert_eq!(
        envelope["keyEnvelope"]["algorithm"],
        "x25519-hkdf-xchacha20poly1305"
    );
    assert_eq!(envelope["aead"]["name"], "xchacha20-poly1305");
}

#[test]
fn wire_prefix_detection_is_exclusive() {
    assert!(is_fscp_organizer_wire_payload(Some("fscporg1:AAAA")));
    assert!(!is_fscp_organizer_wire_payload(None));
    assert!(!is_fscp_organizer_wire_payload(Some("fscp1:AAAA")));
    assert!(!is_fscp_organizer_wire_payload(Some("fscpg1:AAAA")));
}
