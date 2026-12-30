//! §13 organizer v2 client-verification tests against the harness golden.
//!
//! The golden (`tools/fscp_harness/goldens/organizer_v2.json`) is produced by
//! the independent Python reference; the tests read its exact wire, the
//! account-bound owner bundles, the AAD lines and the negative table.

use serde_json::Value;
use uuid::Uuid;

use super::organizer::{
    OrganizerStateKeyWrapV2, OrganizerVerificationContextV2, OrganizerVerifyErrorV2,
    plan_organizer_state_key_rewrap_v2, verify_organizer_envelope_v2,
};

const GOLDEN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../tools/fscp_harness/goldens/organizer_v2.json"
));

fn golden() -> Value {
    serde_json::from_str(GOLDEN).expect("organizer golden")
}

fn uuid_at(value: &Value, pointer: &str) -> Uuid {
    Uuid::parse_str(
        value
            .pointer(pointer)
            .and_then(Value::as_str)
            .expect(pointer),
    )
    .expect("uuid")
}

fn owner_bundle(golden: &Value, index: usize) -> &Value {
    &golden["ownerBundles"][index]["bundle"]
}

fn context<'a>(
    golden: &'a Value,
    bundle: &'a Value,
    local_device: Uuid,
    cached_revision: Option<u64>,
) -> OrganizerVerificationContextV2<'a> {
    OrganizerVerificationContextV2 {
        owner_user_uuid: uuid_at(golden, "/inputs/ownerUserUuid"),
        key_epoch_id: uuid_at(golden, "/inputs/keyEpochId"),
        local_device_uuid: local_device,
        cached_revision,
        owner_bundle: bundle,
    }
}

fn golden_wire(golden: &Value) -> &str {
    golden["wire"].as_str().expect("wire")
}

#[test]
fn golden_wire_is_accepted_for_every_owner_device() {
    let golden = golden();
    let bundle = owner_bundle(&golden, 0);
    let golden_envelope = golden["envelope"].clone();
    let mut accepted = 0;
    for device in golden_envelope["recipients"]
        .as_array()
        .expect("recipients")
    {
        let device_uuid = Uuid::parse_str(device["deviceUuid"].as_str().unwrap()).unwrap();
        let verified = verify_organizer_envelope_v2(
            golden_wire(&golden),
            &context(&golden, bundle, device_uuid, None),
        )
        .expect("accepted");

        assert_eq!(verified.revision, 3);
        assert_eq!(verified.body_aad, golden["body"]["aad"].as_str().unwrap());
        assert_eq!(verified.recipient.device_uuid, device_uuid);
        assert_eq!(
            verified.recipient.recipient_device_key_id.to_string(),
            device["recipientDeviceKeyId"].as_str().unwrap()
        );
        let expected_key_aad = golden["devices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["deviceUuid"].as_str() == Some(&device_uuid.to_string()))
            .and_then(|entry| entry["keyAad"].as_str())
            .expect("golden key aad");
        assert_eq!(verified.key_aad, expected_key_aad);
        accepted += 1;
    }
    assert_eq!(accepted, 3);
}

#[test]
fn cached_revision_must_be_strictly_lower() {
    let golden = golden();
    let bundle = owner_bundle(&golden, 0);
    let device = uuid_at(&golden, "/inputs/signingDeviceUuid");

    let error = verify_organizer_envelope_v2(
        golden_wire(&golden),
        &context(&golden, bundle, device, Some(3)),
    )
    .expect_err("same revision");
    assert_eq!(error.rule(), "revision_rollback");

    let error = verify_organizer_envelope_v2(
        golden_wire(&golden),
        &context(&golden, bundle, device, Some(4)),
    )
    .expect_err("cached ahead");
    assert_eq!(error.rule(), "revision_rollback");

    assert!(
        verify_organizer_envelope_v2(
            golden_wire(&golden),
            &context(&golden, bundle, device, Some(2)),
        )
        .is_ok()
    );
}

#[test]
fn owner_and_epoch_mismatches_are_rejected_before_the_signature() {
    let golden = golden();
    let bundle = owner_bundle(&golden, 0);
    let device = uuid_at(&golden, "/inputs/signingDeviceUuid");

    let mut wrong_owner = context(&golden, bundle, device, None);
    wrong_owner.owner_user_uuid = Uuid::from_u128(0xdead_beef);
    assert_eq!(
        verify_organizer_envelope_v2(golden_wire(&golden), &wrong_owner)
            .unwrap_err()
            .rule(),
        "owner_mismatch"
    );

    let mut wrong_epoch = context(&golden, bundle, device, None);
    wrong_epoch.key_epoch_id = Uuid::from_u128(0xfeed_face);
    assert_eq!(
        verify_organizer_envelope_v2(golden_wire(&golden), &wrong_epoch)
            .unwrap_err()
            .rule(),
        "epoch_mismatch"
    );
}

#[test]
fn owner_bundle_of_another_device_is_rejected() {
    let golden = golden();
    let other_bundle = owner_bundle(&golden, 1);
    let device = uuid_at(&golden, "/inputs/signingDeviceUuid");
    let error = verify_organizer_envelope_v2(
        golden_wire(&golden),
        &context(&golden, other_bundle, device, None),
    )
    .expect_err("foreign signing keys");
    assert_eq!(error.rule(), "sender_key_mismatch");
}

#[test]
fn tampered_owner_bundle_is_rejected() {
    let golden = golden();
    let mut bundle = owner_bundle(&golden, 0).clone();
    let signature = bundle["accountIdentity"]["signature"]["ed25519Base64Url"]
        .as_str()
        .unwrap()
        .to_string();
    let mut bytes = fscp_core::v2::decode_base64url_strict_v2(&signature).unwrap();
    bytes[0] ^= 0x01;
    bundle["accountIdentity"]["signature"]["ed25519Base64Url"] =
        Value::String(fscp_core::v2::encode_base64url_v2(&bytes));
    let device = uuid_at(&golden, "/inputs/signingDeviceUuid");
    let error = verify_organizer_envelope_v2(
        golden_wire(&golden),
        &context(&golden, &bundle, device, None),
    )
    .expect_err("bundle signature");
    assert_eq!(error.rule(), "bundle_rejected");
}

#[test]
fn a_device_outside_recipients_cannot_apply_state() {
    let golden = golden();
    let bundle = owner_bundle(&golden, 0);
    let stranger = Uuid::from_u128(0x0123_4567_89ab_4cde_8123_4567_89ab_cdef);
    let error = verify_organizer_envelope_v2(
        golden_wire(&golden),
        &context(&golden, bundle, stranger, None),
    )
    .expect_err("no recipient entry");
    assert_eq!(error.rule(), "no_recipient_entry");
}

#[test]
fn golden_negatives_carry_the_pinned_rule() {
    let golden = golden();
    let bundle = owner_bundle(&golden, 0);
    let device = uuid_at(&golden, "/inputs/signingDeviceUuid");
    let mut checked = 0;
    for case in golden["negatives"].as_array().expect("negatives") {
        let Some(wire) = case["wire"].as_str() else {
            continue;
        };
        let expected = case["expectedRule"].as_str().expect("expectedRule");
        let error = verify_organizer_envelope_v2(wire, &context(&golden, bundle, device, None))
            .expect_err("negative wire");
        assert_eq!(
            error.rule(),
            expected,
            "negative: {}",
            case["label"].as_str().unwrap_or("<unlabelled>")
        );
        checked += 1;
    }
    assert!(checked >= 10);
}

#[test]
fn v1_organizer_wire_is_not_applied() {
    let golden = golden();
    let bundle = owner_bundle(&golden, 0);
    let device = uuid_at(&golden, "/inputs/signingDeviceUuid");
    let error =
        verify_organizer_envelope_v2("fscporg1:AAAA", &context(&golden, bundle, device, None))
            .expect_err("v1 wire");
    assert_eq!(error.rule(), "prefix");
}

fn golden_wraps(golden: &Value) -> Vec<OrganizerStateKeyWrapV2> {
    golden["envelope"]["recipients"]
        .as_array()
        .expect("recipients")
        .iter()
        .map(|entry| OrganizerStateKeyWrapV2 {
            device_uuid: Uuid::parse_str(entry["deviceUuid"].as_str().unwrap()).unwrap(),
            ephemeral_public_key_base64_url: entry["ephemeralPublicKeyBase64Url"]
                .as_str()
                .unwrap()
                .to_string(),
            kem_ciphertext_base64_url: entry["kemCiphertextBase64Url"].as_str().unwrap().into(),
            salt_base64_url: entry["saltBase64Url"].as_str().unwrap().into(),
            key_aead_nonce_base64_url: entry["keyAead"]["nonceBase64Url"].as_str().unwrap().into(),
            wrapped_state_key_base64_url: entry["wrappedStateKeyBase64Url"]
                .as_str()
                .unwrap()
                .into(),
        })
        .collect()
}

#[test]
fn rewrap_plan_increments_the_revision_and_sorts_recipients() {
    let golden = golden();
    let wraps = golden_wraps(&golden);
    let plan = plan_organizer_state_key_rewrap_v2(
        uuid_at(&golden, "/inputs/ownerUserUuid"),
        uuid_at(&golden, "/inputs/keyEpochId"),
        3,
        &wraps,
    )
    .expect("plan");
    assert_eq!(plan.revision, 4);
    assert_eq!(plan.recipients.len(), 3);
    let order: Vec<Uuid> = plan
        .recipients
        .iter()
        .map(|entry| entry.wrap.device_uuid)
        .collect();
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(order, sorted);
    for entry in &plan.recipients {
        assert_eq!(
            entry.recipient_device_key_id,
            fscp_core::v2::device_key_id_v2(
                &uuid_at(&golden, "/inputs/ownerUserUuid"),
                &entry.wrap.device_uuid,
                &uuid_at(&golden, "/inputs/keyEpochId"),
            )
        );
        // The revision is part of the key AAD, so a rotation changes it.
        assert!(entry.key_aad.contains(" | 4 | "));
        assert_ne!(
            entry.key_aad,
            golden["devices"]
                .as_array()
                .unwrap()
                .iter()
                .find(|device| device["deviceUuid"].as_str()
                    == Some(&entry.wrap.device_uuid.to_string()))
                .and_then(|device| device["keyAad"].as_str())
                .unwrap()
        );
    }
}

#[test]
fn rewrap_plan_rejects_invalid_device_sets() {
    let golden = golden();
    let wraps = golden_wraps(&golden);
    let owner = uuid_at(&golden, "/inputs/ownerUserUuid");
    let epoch = uuid_at(&golden, "/inputs/keyEpochId");

    let mut duplicated = wraps.clone();
    duplicated.push(wraps[0].clone());
    let error = plan_organizer_state_key_rewrap_v2(owner, epoch, 1, &duplicated)
        .expect_err("duplicate device");
    assert_eq!(error.rule(), "recipients_duplicate");

    let error = plan_organizer_state_key_rewrap_v2(owner, epoch, 1, &[]).expect_err("empty");
    assert_eq!(error.rule(), "recipients_limit");

    let mut oversized = Vec::new();
    for index in 0..17u128 {
        let mut wrap = wraps[0].clone();
        wrap.device_uuid = Uuid::from_u128(0x1000 + index);
        oversized.push(wrap);
    }
    let error =
        plan_organizer_state_key_rewrap_v2(owner, epoch, 1, &oversized).expect_err("17 devices");
    assert_eq!(error.rule(), "recipients_limit");

    let mut truncated = wraps.clone();
    truncated[0].wrapped_state_key_base64_url = fscp_core::v2::encode_base64url_v2(&[7u8; 47]);
    let error =
        plan_organizer_state_key_rewrap_v2(owner, epoch, 1, &truncated).expect_err("47-byte wrap");
    assert_eq!(error.rule(), "key_length");

    let error = plan_organizer_state_key_rewrap_v2(owner, epoch, u64::MAX, &wraps)
        .expect_err("revision overflow");
    assert_eq!(error, OrganizerVerifyErrorV2::RevisionRollback);
}

#[test]
fn verified_envelope_debug_redacts_the_key_aad() {
    let golden = golden();
    let bundle = owner_bundle(&golden, 0);
    let device = uuid_at(&golden, "/inputs/signingDeviceUuid");
    let verified = verify_organizer_envelope_v2(
        golden_wire(&golden),
        &context(&golden, bundle, device, None),
    )
    .expect("accepted");
    let rendered = format!("{verified:?}");
    assert!(rendered.contains("<redacted>"));
    assert!(!rendered.contains(verified.key_aad.as_str()));
    assert!(rendered.contains(&verified.body_aad));
}
