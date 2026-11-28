//! FCS-2 v2 tests against the independent Python harness goldens.

use serde_json::Value;
use uuid::Uuid;

use super::{
    canonical_json_v2, conversation_uuid_dm_v2, decode_base64url_strict_v2, device_key_id_v2,
    session_id_v2, verify_active_device_bundle_v2,
};

const DEVICE_BUNDLE_GOLDEN: &str =
    include_str!("../../../../../../tools/fscp_harness/goldens/device_bundle_v2.json");
const IDS_GOLDEN: &str = include_str!("../../../../../../tools/fscp_harness/goldens/ids_v2.json");
const CANONICAL_GOLDEN: &str =
    include_str!("../../../../../../tools/fscp_harness/goldens/canonical_v2.json");

#[test]
fn harness_device_bundles_verify() {
    let golden: Value = serde_json::from_str(DEVICE_BUNDLE_GOLDEN).expect("golden json");
    let published = verify_active_device_bundle_v2(&golden["publishedActiveBundle"])
        .expect("published active bundle");
    let envelope = verify_active_device_bundle_v2(&golden["envelopeCopyBundle"])
        .expect("envelope copy bundle");

    assert_eq!(published.bundle_revision, 1);
    assert_eq!(published.one_time_pre_key_count, 1);
    assert_eq!(envelope.one_time_pre_key_count, 0);
    assert!(!published.preview_key_present);
    assert_eq!(published.device_key_id, envelope.device_key_id);
    assert_eq!(
        published.account_identity_ed25519_public_key,
        envelope.account_identity_ed25519_public_key
    );
}

#[test]
fn tampered_device_signature_is_rejected() {
    let golden: Value = serde_json::from_str(DEVICE_BUNDLE_GOLDEN).expect("golden json");
    let mut tampered = golden["publishedActiveBundle"].clone();
    let signature = tampered["deviceSignature"]["ed25519Base64Url"]
        .as_str()
        .expect("signature")
        .to_string();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    tampered["deviceSignature"]["ed25519Base64Url"] =
        Value::String(format!("{first}{}", &signature[1..]));

    assert!(
        verify_active_device_bundle_v2(&tampered).is_err(),
        "tampered device signature must be rejected"
    );
}

#[test]
fn missing_account_identity_signature_is_rejected() {
    let golden: Value = serde_json::from_str(DEVICE_BUNDLE_GOLDEN).expect("golden json");
    let mut tampered = golden["publishedActiveBundle"].clone();
    tampered["accountIdentity"]
        .as_object_mut()
        .expect("account identity")
        .remove("signature");

    assert!(
        verify_active_device_bundle_v2(&tampered).is_err(),
        "active bundle without accountIdentity.signature must be rejected"
    );
}

#[test]
fn harness_identifiers_match() {
    let golden: Value = serde_json::from_str(IDS_GOLDEN).expect("ids golden");
    let user: Uuid = golden["inputs"]["userUuid"]
        .as_str()
        .expect("userUuid")
        .parse()
        .expect("uuid");
    let device: Uuid = golden["inputs"]["deviceUuid"]
        .as_str()
        .expect("deviceUuid")
        .parse()
        .expect("uuid");
    let epoch: Uuid = golden["inputs"]["keyEpochId"]
        .as_str()
        .expect("keyEpochId")
        .parse()
        .expect("uuid");
    let other: Uuid = golden["inputs"]["otherUserUuid"]
        .as_str()
        .expect("otherUserUuid")
        .parse()
        .expect("uuid");

    assert_eq!(
        device_key_id_v2(&user, &device, &epoch).to_string(),
        golden["deviceKeyId"].as_str().expect("deviceKeyId")
    );
    assert_eq!(
        conversation_uuid_dm_v2(&user, &other).to_string(),
        golden["conversationUuidDm"]
            .as_str()
            .expect("conversationUuidDm")
    );
    assert_eq!(
        conversation_uuid_dm_v2(&other, &user).to_string(),
        golden["conversationUuidDmReversed"]
            .as_str()
            .expect("conversationUuidDmReversed")
    );
    assert_eq!(
        session_id_v2(&[0u8; 32]).expect("sessionId"),
        golden["sessionIdForTranscriptHex"]
            .as_str()
            .expect("sessionIdForTranscriptHex")
    );
}

#[test]
fn harness_canonical_json_matches() {
    let golden: Value = serde_json::from_str(CANONICAL_GOLDEN).expect("canonical golden");
    for case in golden["cases"].as_array().expect("cases") {
        assert_eq!(
            canonical_json_v2(&case["input"]).expect("canonical"),
            case["canonical"].as_str().expect("canonical string")
        );
    }
    assert!(
        canonical_json_v2(&serde_json::json!({ "n": 1.5 })).is_err(),
        "floating point must be rejected"
    );
    assert!(
        decode_base64url_strict_v2("AA==").is_err(),
        "base64url padding must be rejected"
    );
}
