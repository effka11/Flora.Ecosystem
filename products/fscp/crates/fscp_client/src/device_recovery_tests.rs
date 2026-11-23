//! Ported from `products/fscp/ts/src/device_recovery.test.ts`:
//! `DeviceToDeviceRecoveryEnvelope` roundtrip, shape, AAD line, the signature /
//! binding / AEAD negatives, the build-side payload rules and the errata-5
//! device-approve canonical payload, plus extra negatives for malformed envelope
//! fields, the epoch cap, duplicate ids and a payload/envelope epoch-set mismatch.

use serde_json::json;
use uuid::Uuid;

use fscp_crypto::aead::{AeadKey, AeadNonce, encrypt};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::rke::derive_wrap_key;
use fscp_crypto::x25519::{X25519SecretKey, scalarmult};

use crate::device_recovery::{normalize_payload, signature_payload};
use crate::{
    BuildDeviceRecoveryEnvelopeParams, DEVICE_RECOVERY_AEAD_NAME, DEVICE_RECOVERY_VERSION,
    DeviceApproveFields, DeviceRecoveryAadFields, DeviceRecoveryBuildError,
    DeviceRecoveryExpectations, FSCP_MAX_TRANSFERRED_KEY_EPOCHS, FscpDeviceRecoveryEnvelope,
    FscpDeviceRecoveryEpoch, FscpDeviceRecoveryOpenError, FscpDeviceRecoveryOpenErrorCategory,
    FscpDeviceRecoveryPayload, OpenDeviceRecoveryEnvelopeParams, build_device_recovery_envelope,
    device_agreement_public_key_id, device_approve_canonical, device_recovery_aad_line,
    open_device_recovery_envelope,
};

const USER: &str = "11111111-1111-4111-8111-111111111111";
const SOURCE_DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const TARGET_DEVICE: &str = "33333333-3333-4333-8333-333333333333";
const RECOVERY_REQUEST: &str = "44444444-4444-4444-8444-444444444444";
const EPOCH_A: &str = "55555555-5555-4555-8555-555555555555";
const EPOCH_B: &str = "66666666-6666-4666-8666-666666666666";

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid literal")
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

fn epoch(key_epoch_id: &str, suffix: &str) -> FscpDeviceRecoveryEpoch {
    FscpDeviceRecoveryEpoch {
        key_epoch_id: key_epoch_id.to_string(),
        root_key_base64_url: format!("root-{suffix}"),
        epoch_account_identity_private_key_base64_url: format!("priv-{suffix}"),
        epoch_account_identity_public_key_base64_url: format!("pub-{suffix}"),
        conversation_key_backups: Vec::new(),
    }
}

fn payload() -> FscpDeviceRecoveryPayload {
    // Same order as the SoT fixture: B first, A second, so the sorted envelope
    // list proves the builder sorts.
    FscpDeviceRecoveryPayload {
        key_epochs: vec![epoch(EPOCH_B, "b"), epoch(EPOCH_A, "a")],
    }
}

fn source_signing() -> Ed25519Keypair {
    Ed25519Keypair::from_seed(&[0x11; 32])
}

fn target_agreement() -> X25519SecretKey {
    X25519SecretKey::from_bytes([0x22; 32])
}

fn build(
    payload: &FscpDeviceRecoveryPayload,
) -> Result<FscpDeviceRecoveryEnvelope, DeviceRecoveryBuildError> {
    let signing = source_signing();
    let signing_secret = signing.secret_key_bytes();
    let agreement = target_agreement();
    let mut rng = sequence_random();
    build_device_recovery_envelope(
        &mut rng,
        &BuildDeviceRecoveryEnvelopeParams {
            recovery_request_id: RECOVERY_REQUEST,
            user_uuid: USER,
            source_device_uuid: SOURCE_DEVICE,
            target_device_uuid: TARGET_DEVICE,
            target_device_agreement_public_key: agreement.public_key().as_bytes(),
            source_device_signing_private_key: signing_secret.as_slice(),
            payload,
        },
    )
}

fn fixture() -> FscpDeviceRecoveryEnvelope {
    build(&payload()).expect("fixture builds")
}

fn open_envelope(
    envelope: &FscpDeviceRecoveryEnvelope,
    signing_public_key: &[u8],
    agreement_private_key: &[u8],
    expected_recovery_request: &str,
    expected_source_device: Option<&str>,
) -> Result<FscpDeviceRecoveryPayload, FscpDeviceRecoveryOpenError> {
    open_device_recovery_envelope(&OpenDeviceRecoveryEnvelopeParams {
        envelope,
        expected: &DeviceRecoveryExpectations {
            recovery_request_id: expected_recovery_request,
            user_uuid: USER,
            target_device_uuid: TARGET_DEVICE,
            source_device_uuid: expected_source_device,
        },
        source_device_signing_public_key: signing_public_key,
        target_device_agreement_private_key: agreement_private_key,
    })
}

fn open_fixture(
    envelope: &FscpDeviceRecoveryEnvelope,
) -> Result<FscpDeviceRecoveryPayload, FscpDeviceRecoveryOpenError> {
    let signing = source_signing();
    let agreement = target_agreement();
    open_envelope(
        envelope,
        signing.public_key().as_bytes(),
        agreement.as_bytes(),
        RECOVERY_REQUEST,
        Some(SOURCE_DEVICE),
    )
}

fn assert_category(
    result: Result<FscpDeviceRecoveryPayload, FscpDeviceRecoveryOpenError>,
    expected: FscpDeviceRecoveryOpenErrorCategory,
) {
    let error = result.expect_err("open must fail closed");
    assert_eq!(error.category(), expected, "{error}");
}

/// Encrypt `plaintext_json` under the fixture keys with the AAD the target will
/// rebuild from the envelope, then sign it with the real source device key.
///
/// This is what a malicious-but-legitimately-keyed source device could send; it is
/// the only way to reach the post-decrypt checks of `open`.
fn craft(
    plaintext_json: &str,
    transferred_key_epoch_ids: &[&str],
    target_agreement_public_key_id: Option<&str>,
) -> FscpDeviceRecoveryEnvelope {
    let signing = source_signing();
    let agreement = target_agreement();
    let target_agreement_id = target_agreement_public_key_id.map_or_else(
        || device_agreement_public_key_id(&uuid(USER), &uuid(TARGET_DEVICE)).to_string(),
        str::to_owned,
    );
    let transferred: Vec<String> = transferred_key_epoch_ids
        .iter()
        .map(|id| id.to_lowercase())
        .collect();

    let aad = device_recovery_aad_line(&DeviceRecoveryAadFields {
        recovery_request_id: RECOVERY_REQUEST,
        user_uuid: USER,
        source_device_uuid: SOURCE_DEVICE,
        target_device_uuid: TARGET_DEVICE,
        target_agreement_public_key_id: &target_agreement_id,
        transferred_key_epoch_ids: &transferred,
    });

    let ephemeral_secret = X25519SecretKey::from_bytes([0x33; 32]);
    let salt = [0x44_u8; 32];
    let shared_secret =
        scalarmult(&ephemeral_secret, &agreement.public_key()).expect("craft: scalarmult");
    let wrap_key = derive_wrap_key(&shared_secret, &salt, &aad).expect("craft: hkdf");
    let nonce = AeadNonce::from_bytes([0x55; 24]);
    let ciphertext = encrypt(
        &AeadKey::from_bytes(*wrap_key),
        &nonce,
        Some(aad.as_bytes()),
        plaintext_json.as_bytes(),
    )
    .expect("craft: encrypt");

    let mut envelope = FscpDeviceRecoveryEnvelope {
        version: DEVICE_RECOVERY_VERSION,
        recovery_request_id: RECOVERY_REQUEST.to_string(),
        user_uuid: USER.to_string(),
        source_device_uuid: SOURCE_DEVICE.to_string(),
        target_device_uuid: TARGET_DEVICE.to_string(),
        transferred_key_epoch_ids: transferred,
        target_agreement_public_key_id: target_agreement_id,
        ephemeral_public_key_base64_url: base64url::encode(
            ephemeral_secret.public_key().as_bytes(),
        ),
        salt_base64_url: base64url::encode(&salt),
        aead: crate::FscpAead {
            name: DEVICE_RECOVERY_AEAD_NAME.to_string(),
            nonce_base64_url: base64url::encode(nonce.as_bytes()),
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
        source_device_signature_base64_url: String::new(),
    };
    let signing_payload = signature_payload(&envelope).expect("craft: canonical payload");
    envelope.source_device_signature_base64_url =
        base64url::encode(signing.sign_detached(signing_payload.as_bytes()).as_bytes());
    envelope
}

/// Re-sign an envelope with the source device key after a test mutation, so the
/// signature stops masking the check under test.
fn resign(envelope: &mut FscpDeviceRecoveryEnvelope) {
    let signing_payload = signature_payload(envelope).expect("canonical payload");
    envelope.source_device_signature_base64_url = base64url::encode(
        source_signing()
            .sign_detached(signing_payload.as_bytes())
            .as_bytes(),
    );
}

#[test]
fn roundtrip_target_opens_and_receives_every_epoch() {
    let envelope = fixture();
    let opened = open_fixture(&envelope).expect("target opens the envelope");

    assert_eq!(opened.key_epochs.len(), 2);
    let by_id = |id: &str| {
        opened
            .key_epochs
            .iter()
            .find(|entry| entry.key_epoch_id.eq_ignore_ascii_case(id))
            .expect("epoch present")
    };
    assert_eq!(by_id(EPOCH_A).root_key_base64_url, "root-a");
    assert_eq!(
        by_id(EPOCH_B).epoch_account_identity_private_key_base64_url,
        "priv-b"
    );
}

#[test]
fn envelope_shape_matches_the_spec() {
    let envelope = fixture();

    assert_eq!(envelope.version, 1);
    assert_eq!(
        envelope.transferred_key_epoch_ids,
        vec![EPOCH_A.to_string(), EPOCH_B.to_string()]
    );
    assert_eq!(
        envelope.target_agreement_public_key_id,
        device_agreement_public_key_id(&uuid(USER), &uuid(TARGET_DEVICE)).to_string()
    );
    assert_eq!(envelope.aead.name, DEVICE_RECOVERY_AEAD_NAME);
    assert_eq!(
        base64url::decode(&envelope.ephemeral_public_key_base64_url)
            .expect("base64url")
            .len(),
        32
    );
    assert_eq!(
        base64url::decode(&envelope.salt_base64_url)
            .expect("base64url")
            .len(),
        32
    );
    assert_eq!(
        base64url::decode(&envelope.aead.nonce_base64_url)
            .expect("base64url")
            .len(),
        24
    );
    assert_eq!(
        base64url::decode(&envelope.source_device_signature_base64_url)
            .expect("base64url")
            .len(),
        64
    );
}

#[test]
fn aad_line_follows_the_normative_template() {
    let line = device_recovery_aad_line(&DeviceRecoveryAadFields {
        recovery_request_id: RECOVERY_REQUEST,
        user_uuid: USER,
        source_device_uuid: SOURCE_DEVICE,
        target_device_uuid: TARGET_DEVICE,
        target_agreement_public_key_id: "77777777-7777-4777-8777-777777777777",
        transferred_key_epoch_ids: &[EPOCH_B.to_string(), EPOCH_A.to_string()],
    });

    assert_eq!(
        line,
        format!(
            "flora.messaging.device-to-device-recovery.v1 | {RECOVERY_REQUEST} | {USER} | \
             {SOURCE_DEVICE} | {TARGET_DEVICE} | 77777777-7777-4777-8777-777777777777 | \
             {EPOCH_A},{EPOCH_B}"
        )
    );
}

#[test]
fn foreign_signing_key_is_rejected() {
    let envelope = fixture();
    let foreign = Ed25519Keypair::from_seed(&[0x99; 32]);
    let agreement = target_agreement();

    assert_category(
        open_envelope(
            &envelope,
            foreign.public_key().as_bytes(),
            agreement.as_bytes(),
            RECOVERY_REQUEST,
            Some(SOURCE_DEVICE),
        ),
        FscpDeviceRecoveryOpenErrorCategory::SignatureInvalid,
    );
}

#[test]
fn tampered_transferred_epoch_ids_break_the_signature() {
    let mut envelope = fixture();
    envelope.transferred_key_epoch_ids = vec![EPOCH_A.to_string()];

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::SignatureInvalid,
    );
}

#[test]
fn foreign_target_agreement_key_fails_decrypt() {
    let envelope = fixture();
    let foreign = X25519SecretKey::from_bytes([0x77; 32]);
    let signing = source_signing();

    assert_category(
        open_envelope(
            &envelope,
            signing.public_key().as_bytes(),
            foreign.as_bytes(),
            RECOVERY_REQUEST,
            Some(SOURCE_DEVICE),
        ),
        FscpDeviceRecoveryOpenErrorCategory::DecryptFailed,
    );
}

#[test]
fn corrupted_ciphertext_is_caught_by_the_signature() {
    let mut envelope = fixture();
    // Flip the first base64 character of the ciphertext, as the SoT test does.
    let first = envelope.ciphertext_base64_url.remove(0);
    let replacement = if first == 'A' { 'B' } else { 'A' };
    envelope.ciphertext_base64_url.insert(0, replacement);

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::SignatureInvalid,
    );
}

#[test]
fn envelope_for_another_recovery_request_is_rejected_by_binding() {
    let envelope = fixture();
    let signing = source_signing();
    let agreement = target_agreement();

    assert_category(
        open_envelope(
            &envelope,
            signing.public_key().as_bytes(),
            agreement.as_bytes(),
            "99999999-9999-4999-8999-999999999999",
            Some(SOURCE_DEVICE),
        ),
        FscpDeviceRecoveryOpenErrorCategory::BindingMismatch,
    );
}

#[test]
fn envelope_for_another_source_device_is_rejected_by_binding() {
    let envelope = fixture();
    let signing = source_signing();
    let agreement = target_agreement();

    assert_category(
        open_envelope(
            &envelope,
            signing.public_key().as_bytes(),
            agreement.as_bytes(),
            RECOVERY_REQUEST,
            Some("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"),
        ),
        FscpDeviceRecoveryOpenErrorCategory::BindingMismatch,
    );
}

#[test]
fn wrong_target_agreement_id_is_rejected_by_binding_after_a_valid_signature() {
    let envelope = craft(
        &serde_json::to_string(&payload()).expect("payload serializes"),
        &[EPOCH_A, EPOCH_B],
        Some("00000000-0000-4000-8000-0000000000ff"),
    );

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::BindingMismatch,
    );
}

#[test]
fn empty_payload_is_rejected_on_build() {
    let error = build(&FscpDeviceRecoveryPayload {
        key_epochs: Vec::new(),
    })
    .expect_err("empty payload must be rejected");

    assert!(
        matches!(error, DeviceRecoveryBuildError::EmptyPayload),
        "{error}"
    );
    assert!(error.to_string().contains("keyEpochs"), "{error}");
}

#[test]
fn epoch_cap_is_enforced_on_build() {
    let key_epochs = (0..=FSCP_MAX_TRANSFERRED_KEY_EPOCHS)
        .map(|index| epoch(&index.to_string(), &index.to_string()))
        .collect();
    let error = build(&FscpDeviceRecoveryPayload { key_epochs })
        .expect_err("more than the cap must be rejected");

    assert!(
        matches!(error, DeviceRecoveryBuildError::TooManyEpochs { max } if max == FSCP_MAX_TRANSFERRED_KEY_EPOCHS),
        "{error}"
    );
    assert!(
        error.to_string().contains("не должен превышать 64"),
        "{error}"
    );
}

#[test]
fn duplicate_epoch_ids_are_rejected_on_build() {
    let error = build(&FscpDeviceRecoveryPayload {
        key_epochs: vec![epoch(EPOCH_A, "a"), epoch(&EPOCH_A.to_uppercase(), "a2")],
    })
    .expect_err("duplicate ids must be rejected");

    assert!(
        matches!(error, DeviceRecoveryBuildError::DuplicateEpochIds),
        "{error}"
    );
}

#[test]
fn malformed_envelope_fields_are_rejected_before_any_crypto() {
    let base = fixture();

    let mut wrong_version = base.clone();
    wrong_version.version = 2;
    assert_category(
        open_fixture(&wrong_version),
        FscpDeviceRecoveryOpenErrorCategory::MalformedEnvelope,
    );

    let mut wrong_aead = base.clone();
    wrong_aead.aead.name = String::from("aes-256-gcm");
    assert_category(
        open_fixture(&wrong_aead),
        FscpDeviceRecoveryOpenErrorCategory::MalformedEnvelope,
    );

    let mut no_epochs = base.clone();
    no_epochs.transferred_key_epoch_ids = Vec::new();
    assert_category(
        open_fixture(&no_epochs),
        FscpDeviceRecoveryOpenErrorCategory::MalformedEnvelope,
    );

    let mut too_many = base;
    too_many.transferred_key_epoch_ids =
        vec![EPOCH_A.to_string(); FSCP_MAX_TRANSFERRED_KEY_EPOCHS + 1];
    assert_category(
        open_fixture(&too_many),
        FscpDeviceRecoveryOpenErrorCategory::MalformedEnvelope,
    );
}

#[test]
fn malformed_signature_encoding_is_a_signature_failure() {
    let mut envelope = fixture();
    envelope.source_device_signature_base64_url = String::from("not-base64url!");

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::SignatureInvalid,
    );
}

#[test]
fn tampered_ephemeral_key_is_caught_by_the_signature() {
    let mut envelope = fixture();
    envelope.ephemeral_public_key_base64_url = base64url::encode(&[1_u8, 2, 3]);

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::SignatureInvalid,
    );
}

#[test]
fn malformed_ephemeral_key_with_a_valid_signature_fails_decrypt() {
    // A source device may legitimately sign an out-of-shape ephemeral key; the
    // target must then fail at the AEAD, not at the shape check.
    let mut envelope = craft(
        &serde_json::to_string(&payload()).expect("payload serializes"),
        &[EPOCH_A, EPOCH_B],
        None,
    );
    envelope.ephemeral_public_key_base64_url = base64url::encode(&[1_u8, 2, 3]);
    resign(&mut envelope);

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::DecryptFailed,
    );
}

#[test]
fn malformed_nonce_with_a_valid_signature_fails_decrypt() {
    let mut envelope = craft(
        &serde_json::to_string(&payload()).expect("payload serializes"),
        &[EPOCH_A, EPOCH_B],
        None,
    );
    envelope.aead.nonce_base64_url = base64url::encode(&[4_u8; 12]);
    resign(&mut envelope);

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::DecryptFailed,
    );
}

#[test]
fn payload_epoch_set_must_match_the_envelope() {
    let envelope = craft(
        &json!({
            "keyEpochs": [{
                "keyEpochId": EPOCH_A,
                "rootKeyBase64Url": "root-a",
                "epochAccountIdentityPrivateKeyBase64Url": "priv-a",
                "epochAccountIdentityPublicKeyBase64Url": "pub-a",
                "conversationKeyBackups": [],
            }],
        })
        .to_string(),
        &[EPOCH_A, EPOCH_B],
        None,
    );

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::MalformedPayload,
    );
}

#[test]
fn payload_without_key_epochs_is_malformed() {
    let envelope = craft(&json!({ "notKeyEpochs": [] }).to_string(), &[EPOCH_A], None);

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::MalformedPayload,
    );
}

#[test]
fn payload_epoch_without_identity_keys_is_malformed() {
    let envelope = craft(
        &json!({
            "keyEpochs": [{ "keyEpochId": EPOCH_A, "rootKeyBase64Url": "root-a" }],
        })
        .to_string(),
        &[EPOCH_A],
        None,
    );

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::MalformedPayload,
    );
}

#[test]
fn payload_epoch_that_is_not_an_object_is_malformed() {
    let envelope = craft(
        &json!({ "keyEpochs": ["nope"] }).to_string(),
        &[EPOCH_A],
        None,
    );

    assert_category(
        open_fixture(&envelope),
        FscpDeviceRecoveryOpenErrorCategory::MalformedPayload,
    );
}

#[test]
fn missing_conversation_key_backups_default_to_empty() {
    for backups in [None, Some(json!(null)), Some(json!({}))] {
        let mut epoch_json = json!({
            "keyEpochId": EPOCH_A,
            "rootKeyBase64Url": "root-a",
            "epochAccountIdentityPrivateKeyBase64Url": "priv-a",
            "epochAccountIdentityPublicKeyBase64Url": "pub-a",
        });
        if let Some(backups) = backups {
            epoch_json["conversationKeyBackups"] = backups;
        }
        let envelope = craft(
            &json!({ "keyEpochs": [epoch_json] }).to_string(),
            &[EPOCH_A],
            None,
        );

        let opened = open_fixture(&envelope).expect("open succeeds");
        assert_eq!(opened.key_epochs.len(), 1);
        assert!(opened.key_epochs[0].conversation_key_backups.is_empty());
    }
}

#[test]
fn normalize_payload_keeps_a_backup_array_verbatim() {
    let value = json!({
        "keyEpochs": [{
            "keyEpochId": EPOCH_A,
            "rootKeyBase64Url": "root-a",
            "epochAccountIdentityPrivateKeyBase64Url": "priv-a",
            "epochAccountIdentityPublicKeyBase64Url": "pub-a",
            "conversationKeyBackups": [{ "conversationUuid": USER }],
        }],
        "unknownField": true,
    });
    let payload = normalize_payload(&value).expect("known shape normalizes");

    assert_eq!(
        payload.key_epochs[0].conversation_key_backups,
        vec![json!({ "conversationUuid": USER })]
    );
}

#[test]
fn build_normalizes_case_of_binding_ids_and_epoch_ids() {
    let uppercase_payload = FscpDeviceRecoveryPayload {
        key_epochs: vec![epoch(&EPOCH_A.to_uppercase(), "a")],
    };
    let signing = source_signing();
    let signing_secret = signing.secret_key_bytes();
    let agreement = target_agreement();
    let mut rng = sequence_random();
    let envelope = build_device_recovery_envelope(
        &mut rng,
        &BuildDeviceRecoveryEnvelopeParams {
            recovery_request_id: &RECOVERY_REQUEST.to_uppercase(),
            user_uuid: &USER.to_uppercase(),
            source_device_uuid: &SOURCE_DEVICE.to_uppercase(),
            target_device_uuid: &TARGET_DEVICE.to_uppercase(),
            target_device_agreement_public_key: agreement.public_key().as_bytes(),
            source_device_signing_private_key: signing_secret.as_slice(),
            payload: &uppercase_payload,
        },
    )
    .expect("uppercase ids build");

    assert_eq!(
        envelope.transferred_key_epoch_ids,
        vec![EPOCH_A.to_string()]
    );
    assert_eq!(envelope.user_uuid, USER);
    assert_eq!(envelope.recovery_request_id, RECOVERY_REQUEST);

    let opened = open_fixture(&envelope).expect("open accepts the normalized envelope");
    assert_eq!(opened.key_epochs[0].key_epoch_id, EPOCH_A);
}

#[test]
fn out_of_shape_keys_are_rejected_on_build() {
    let signing = source_signing();
    let signing_secret = signing.secret_key_bytes();
    let agreement = target_agreement();
    let payload = payload();
    let mut rng = sequence_random();

    let error = build_device_recovery_envelope(
        &mut rng,
        &BuildDeviceRecoveryEnvelopeParams {
            recovery_request_id: RECOVERY_REQUEST,
            user_uuid: USER,
            source_device_uuid: SOURCE_DEVICE,
            target_device_uuid: TARGET_DEVICE,
            target_device_agreement_public_key: &[7_u8; 31],
            source_device_signing_private_key: signing_secret.as_slice(),
            payload: &payload,
        },
    )
    .expect_err("31-byte agreement key must be rejected");
    assert!(
        matches!(error, DeviceRecoveryBuildError::InvalidAgreementPublicKey),
        "{error}"
    );

    let error = build_device_recovery_envelope(
        &mut rng,
        &BuildDeviceRecoveryEnvelopeParams {
            recovery_request_id: RECOVERY_REQUEST,
            user_uuid: USER,
            source_device_uuid: SOURCE_DEVICE,
            target_device_uuid: TARGET_DEVICE,
            target_device_agreement_public_key: agreement.public_key().as_bytes(),
            source_device_signing_private_key: &[9_u8; 48],
            payload: &payload,
        },
    )
    .expect_err("48-byte signing key must be rejected");
    assert!(
        matches!(error, DeviceRecoveryBuildError::InvalidSigningKey),
        "{error}"
    );

    let error = build_device_recovery_envelope(
        &mut rng,
        &BuildDeviceRecoveryEnvelopeParams {
            recovery_request_id: RECOVERY_REQUEST,
            user_uuid: "not-a-uuid",
            source_device_uuid: SOURCE_DEVICE,
            target_device_uuid: TARGET_DEVICE,
            target_device_agreement_public_key: agreement.public_key().as_bytes(),
            source_device_signing_private_key: signing_secret.as_slice(),
            payload: &payload,
        },
    )
    .expect_err("non-UUID binding id must be rejected");
    assert!(
        matches!(
            error,
            DeviceRecoveryBuildError::InvalidUuid { field: "userUuid" }
        ),
        "{error}"
    );
}

#[test]
fn device_approve_canonical_matches_the_server_format() {
    assert_eq!(
        device_approve_canonical(&DeviceApproveFields {
            user_uuid: USER,
            key_epoch_id: EPOCH_A,
            new_device_uuid: TARGET_DEVICE,
            approving_device_uuid: SOURCE_DEVICE,
        }),
        format!(
            "flora.messaging.device-approve.v1 | {USER} | {EPOCH_A} | {TARGET_DEVICE} | {SOURCE_DEVICE}"
        )
    );
}

#[test]
fn error_messages_carry_the_sot_text() {
    let mut tampered = fixture();
    tampered.aead.name = String::from("aes-256-gcm");
    let error = open_fixture(&tampered).expect_err("shape failure");
    assert_eq!(
        error.message(),
        "Повреждённый или неподдерживаемый D2D recovery конверт."
    );
    assert_eq!(error.to_string(), error.message());
}

#[test]
fn open_error_is_a_std_error_with_a_frozen_category_string() {
    let error: &dyn std::error::Error = &FscpDeviceRecoveryOpenError::new(
        FscpDeviceRecoveryOpenErrorCategory::MalformedPayload,
        "Plaintext D2D recovery конверта имеет неверную форму.",
    );
    assert_eq!(
        FscpDeviceRecoveryOpenErrorCategory::MalformedPayload.as_str(),
        "malformed_payload"
    );
    assert_eq!(
        error.to_string(),
        "Plaintext D2D recovery конверта имеет неверную форму."
    );
    assert_eq!(
        FscpDeviceRecoveryOpenErrorCategory::DecryptFailed.to_string(),
        "decrypt_failed"
    );
}

#[test]
fn secure_random_failure_is_surfaced_on_build() {
    let signing = source_signing();
    let signing_secret = signing.secret_key_bytes();
    let agreement = target_agreement();
    let payload = payload();
    let mut failing = |_dst: &mut [u8]| Err(fscp_crypto::CryptoError::RandomSource);

    let error = build_device_recovery_envelope(
        &mut failing,
        &BuildDeviceRecoveryEnvelopeParams {
            recovery_request_id: RECOVERY_REQUEST,
            user_uuid: USER,
            source_device_uuid: SOURCE_DEVICE,
            target_device_uuid: TARGET_DEVICE,
            target_device_agreement_public_key: agreement.public_key().as_bytes(),
            source_device_signing_private_key: signing_secret.as_slice(),
            payload: &payload,
        },
    )
    .expect_err("a failing entropy source must fail the build");

    assert!(
        matches!(error, DeviceRecoveryBuildError::Crypto(_)),
        "{error}"
    );
}
