//! Consumer golden vector `documents/test-vectors/fscp-d2d-recovery-v1.json`
//! (`e2e_security.md` §DeviceToDeviceRecoveryEnvelope) — ported from
//! `products/fscp/ts/src/d2d_recovery_vector.test.ts`.
//!
//! The client side is `open` (source signature, AAD binding, AEAD decrypt) and
//! `build`; both must reproduce the reference generator byte for byte. The vector
//! is regenerate-only (`python documents/test-vectors/_gen_fscp_d2d_recovery_v1.py`),
//! and the server-side consumer is `fscp_d2d_recovery_vectors.rs` in
//! `backend/tests/parity`.

use serde_json::Value;
use uuid::Uuid;

use fscp_crypto::CryptoError;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;

use crate::device_recovery::{normalize_payload, signature_payload};
use crate::{
    BuildDeviceRecoveryEnvelopeParams, DeviceRecoveryAadFields, DeviceRecoveryExpectations,
    FscpDeviceRecoveryEnvelope, FscpDeviceRecoveryOpenError, FscpDeviceRecoveryPayload,
    OpenDeviceRecoveryEnvelopeParams, build_device_recovery_envelope,
    device_agreement_public_key_id, device_recovery_aad_line, open_device_recovery_envelope,
};

const D2D_RECOVERY_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-d2d-recovery-v1.json");

fn vector() -> Value {
    serde_json::from_str(D2D_RECOVERY_VECTOR).expect("checked-in vector is valid JSON")
}

fn text<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("vector field {pointer} must be a string"))
}

fn b64u(value: &Value, pointer: &str) -> Vec<u8> {
    base64url::decode(text(value, pointer)).expect("vector field is canonical base64url")
}

fn envelope_of(value: &Value) -> FscpDeviceRecoveryEnvelope {
    serde_json::from_value(value.clone()).expect("vector envelope matches the frozen shape")
}

fn transferred_ids(v: &Value) -> Vec<String> {
    v["uuids"]["transferredKeyEpochIds"]
        .as_array()
        .expect("transferredKeyEpochIds array")
        .iter()
        .map(|id| id.as_str().expect("epoch id").to_string())
        .collect()
}

fn open_vector_envelope(
    envelope: &FscpDeviceRecoveryEnvelope,
    v: &Value,
) -> Result<FscpDeviceRecoveryPayload, FscpDeviceRecoveryOpenError> {
    let source_signing_public_key = b64u(v, "/keys/sourceSigningPublicKeyBase64Url");
    let target_agreement_private_key = b64u(v, "/keys/targetAgreementPrivateKeyBase64Url");

    open_device_recovery_envelope(&OpenDeviceRecoveryEnvelopeParams {
        envelope,
        expected: &DeviceRecoveryExpectations {
            recovery_request_id: text(v, "/uuids/recoveryRequestId"),
            user_uuid: text(v, "/uuids/userUuid"),
            target_device_uuid: text(v, "/uuids/targetDeviceUuid"),
            source_device_uuid: Some(text(v, "/uuids/sourceDeviceUuid")),
        },
        source_device_signing_public_key: &source_signing_public_key,
        target_device_agreement_private_key: &target_agreement_private_key,
    })
}

#[test]
fn target_agreement_public_key_id_is_deterministic() {
    let v = vector();
    let user = Uuid::parse_str(text(&v, "/uuids/userUuid")).expect("user uuid");
    let target = Uuid::parse_str(text(&v, "/uuids/targetDeviceUuid")).expect("target device uuid");

    assert_eq!(
        device_agreement_public_key_id(&user, &target).to_string(),
        text(&v, "/uuids/targetAgreementPublicKeyId")
    );
}

#[test]
fn aad_line_is_byte_identical() {
    let v = vector();
    let epoch_ids = transferred_ids(&v);

    let line = device_recovery_aad_line(&DeviceRecoveryAadFields {
        recovery_request_id: text(&v, "/uuids/recoveryRequestId"),
        user_uuid: text(&v, "/uuids/userUuid"),
        source_device_uuid: text(&v, "/uuids/sourceDeviceUuid"),
        target_device_uuid: text(&v, "/uuids/targetDeviceUuid"),
        target_agreement_public_key_id: text(&v, "/uuids/targetAgreementPublicKeyId"),
        transferred_key_epoch_ids: &epoch_ids,
    });

    assert_eq!(line, text(&v, "/aadUtf8"));
}

#[test]
fn canonical_signing_payload_is_byte_identical() {
    let v = vector();
    let envelope = envelope_of(&v["envelope"]);

    assert_eq!(
        signature_payload(&envelope).expect("envelope canonicalizes"),
        text(&v, "/canonicalSigningPayloadUtf8")
    );
}

#[test]
fn success_case_opens_to_the_byte_identical_plaintext() {
    let v = vector();
    let envelope = envelope_of(&v["envelope"]);

    let opened = open_vector_envelope(&envelope, &v).expect("the reference envelope opens");
    assert_eq!(
        serde_json::to_string(&opened).expect("payload serializes"),
        text(&v, "/payloadPlaintextUtf8")
    );
    assert_eq!(
        opened
            .key_epochs
            .iter()
            .map(|epoch| epoch.key_epoch_id.as_str())
            .collect::<Vec<_>>(),
        transferred_ids(&v)
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
}

#[test]
fn build_reproduces_the_reference_envelope_byte_for_byte() {
    let v = vector();
    let reference = envelope_of(&v["envelope"]);

    // The generator draws the ephemeral secret, the salt and the nonce in this
    // order; feeding them back must rebuild the identical envelope, including the
    // deterministic Ed25519 signature.
    let draws = vec![
        b64u(&v, "/keys/ephemeralPrivateKeyBase64Url"),
        b64u(&v, "/hkdfSaltBase64Url"),
        b64u(&v, "/envelope/aead/nonceBase64Url"),
    ];
    let mut rng = scripted_random(draws);

    let plaintext: Value =
        serde_json::from_str(text(&v, "/payloadPlaintextUtf8")).expect("plaintext JSON");
    let payload = normalize_payload(&plaintext).expect("reference payload normalizes");
    let signing_seed = b64u(&v, "/keys/sourceSigningSeedBase64Url");
    let signing = Ed25519Keypair::from_seed_slice(&signing_seed).expect("32-byte signing seed");
    let signing_secret = signing.secret_key_bytes();
    let target_agreement_public_key = b64u(&v, "/keys/targetAgreementPublicKeyBase64Url");

    let built = build_device_recovery_envelope(
        &mut rng,
        &BuildDeviceRecoveryEnvelopeParams {
            recovery_request_id: text(&v, "/uuids/recoveryRequestId"),
            user_uuid: text(&v, "/uuids/userUuid"),
            source_device_uuid: text(&v, "/uuids/sourceDeviceUuid"),
            target_device_uuid: text(&v, "/uuids/targetDeviceUuid"),
            target_device_agreement_public_key: &target_agreement_public_key,
            source_device_signing_private_key: signing_secret.as_slice(),
            payload: &payload,
        },
    )
    .expect("the reference envelope rebuilds");

    assert_eq!(built, reference);
}

#[test]
fn negative_cases_return_the_declared_category() {
    let v = vector();
    let cases = v["cases"].as_array().expect("cases array");
    let mut checked = 0_u32;

    for case in cases {
        let case_id = text(case, "/caseId");
        let envelope_value = &case["envelope"];
        let envelope = envelope_of(envelope_value);

        match case.get("expectedClientErrorCategory") {
            None => {
                assert_eq!(
                    case.get("expectedClient").and_then(Value::as_str),
                    Some("ok"),
                    "{case_id}: a case without an expected error must be a success case"
                );
                open_vector_envelope(&envelope, &v)
                    .unwrap_or_else(|error| panic!("{case_id}: expected success, got {error}"));
            }
            Some(expected) => {
                let expected = expected.as_str().expect("category string");
                let error = match open_vector_envelope(&envelope, &v) {
                    Ok(_) => panic!("{case_id}: expected {expected}, got success"),
                    Err(error) => error,
                };
                assert_eq!(error.category().as_str(), expected, "{case_id}: {error}");
                checked += 1;
            }
        }
    }

    assert!(
        checked >= 4,
        "the vector must pin at least four negative client cases, found {checked}"
    );
}

/// One 32-byte draw plus the 24-byte nonce, in the order the builder asks for them.
fn scripted_random(chunks: Vec<Vec<u8>>) -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
    let mut remaining = chunks;
    move |dst: &mut [u8]| {
        assert!(
            !remaining.is_empty(),
            "the builder asked for more entropy than the vector provides"
        );
        let chunk = remaining.remove(0);
        assert_eq!(
            chunk.len(),
            dst.len(),
            "draw sizes must follow the SoT order"
        );
        dst.copy_from_slice(&chunk);
        Ok(())
    }
}
