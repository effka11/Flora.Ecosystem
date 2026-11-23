//! Port of `products/fscp/ts/src/franking_disclosure_bundle_vector.test.ts`: the
//! regenerate-only golden `documents/test-vectors/fscp-franking-disclosure-bundle-v2.json`.
//!
//! The vector pins one canonical disclosure v1 record, one canonical bundle v2
//! record, the fixed bundle seal (`reportContentKey ‖ nonce`) and one v2 report-key
//! wrap with its deterministic random inputs. Regeneration belongs to the
//! TypeScript generator: `npm run generate:franking-disclosure-bundle-v2-vector
//! --workspace=@flora/fscp`.

use fscp_crypto::CryptoError;
use fscp_crypto::aead::AeadKey;
use fscp_crypto::base64url;
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey};
use serde::Deserialize;

use crate::{
    FrankingComplaintBundleInputV2, FrankingComplaintDisclosureInputV1, FrankingWrapTarget,
    ServerFrankReceiptV1, decode_franking_complaint_bundle_v2,
    decode_franking_complaint_disclosure_v1, encode_franking_complaint_bundle_v2,
    encode_franking_complaint_disclosure_v1, franking_wrap_aad_v2, open_franking_disclosure_v1,
    seal_franking_complaint_bundle_v2, unwrap_report_content_key_v2, wrap_report_content_key_v2,
};

const BUNDLE_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-franking-disclosure-bundle-v2.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DisclosureBundleVector {
    vector_id: String,
    fscp_protocol_version: f64,
    disclosure_v1: DisclosureV1,
    bundle_v2: BundleV2,
    wrap_v2: WrapV2,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DisclosureV1 {
    input: SerializedComplaint,
    expected: CanonicalRecord,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CanonicalRecord {
    canonical_utf8: String,
    canonical_bytes_base64_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BundleV2 {
    input: BundleInputJson,
    expected: CanonicalRecord,
    sealed: SealedJson,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BundleInputJson {
    bundle_uuid: String,
    messages: Vec<SerializedComplaint>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SealedJson {
    report_content_key_base64_url: String,
    nonce_base64_url: String,
    disclosure_ciphertext_base64_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WrapV2 {
    target: WrapTargetJson,
    random_inputs: WrapRandomInputs,
    expected: WrapExpected,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WrapTargetJson {
    user_uuid: String,
    device_uuid: String,
    agreement_private_key_base64_url: String,
    agreement_public_key_base64_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WrapRandomInputs {
    salt_base64_url: String,
    ephemeral_secret_base64_url: String,
    nonce_base64_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WrapExpected {
    aad_utf8: String,
    wrapped_key: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SerializedComplaint {
    plaintext_utf8: String,
    franking_key_base64_url: Option<String>,
    frank_tag_base64_url: Option<String>,
    server_frank_receipt: Option<ReceiptJson>,
    message_uuid: String,
    persisted_message_uuid: String,
    conversation_uuid: String,
    sender_user_uuid: String,
    sender_device_uuid: String,
    receiver_user_uuid: String,
    created_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReceiptJson {
    signature_base64_url: String,
    server_franking_key_id: String,
    server_received_at: String,
}

fn vector() -> DisclosureBundleVector {
    serde_json::from_str(BUNDLE_VECTOR).expect("checked-in bundle vector is valid JSON")
}

fn bytes(value: &str) -> Vec<u8> {
    base64url::decode(value).expect("vector value is canonical base64url")
}

fn array<const N: usize>(value: &str) -> [u8; N] {
    bytes(value)
        .try_into()
        .unwrap_or_else(|_| panic!("vector value has length {N}"))
}

fn complaint(input: &SerializedComplaint) -> FrankingComplaintDisclosureInputV1 {
    FrankingComplaintDisclosureInputV1 {
        plaintext_utf8: input.plaintext_utf8.as_bytes().to_vec(),
        franking_key_base64_url: input.franking_key_base64_url.clone(),
        frank_tag_base64_url: input.frank_tag_base64_url.clone(),
        server_frank_receipt: input.server_frank_receipt.as_ref().map(|receipt| {
            ServerFrankReceiptV1 {
                signature_base64_url: receipt.signature_base64_url.clone(),
                server_franking_key_id: receipt.server_franking_key_id.clone(),
                server_received_at: receipt.server_received_at.clone(),
            }
        }),
        message_uuid: input.message_uuid.clone(),
        persisted_message_uuid: input.persisted_message_uuid.clone(),
        conversation_uuid: input.conversation_uuid.clone(),
        sender_user_uuid: input.sender_user_uuid.clone(),
        sender_device_uuid: input.sender_device_uuid.clone(),
        receiver_user_uuid: input.receiver_user_uuid.clone(),
        created_at: input.created_at.clone(),
    }
}

fn sequence_random(items: Vec<Vec<u8>>) -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
    let mut index = 0;
    move |dst: &mut [u8]| {
        let Some(next) = items.get(index) else {
            return Err(CryptoError::RandomSource);
        };
        assert_eq!(next.len(), dst.len(), "unexpected draw length");
        dst.copy_from_slice(next);
        index += 1;
        Ok(())
    }
}

#[test]
fn the_vector_declares_its_identity_and_protocol_version() {
    let vector = vector();
    assert_eq!(vector.vector_id, "fscp_franking_disclosure_bundle_v2");
    assert!((vector.fscp_protocol_version - 1.1).abs() < f64::EPSILON);
}

#[test]
fn the_canonical_disclosure_v1_bytes_reproduce_exactly() {
    let vector = vector();
    let encoded = encode_franking_complaint_disclosure_v1(&complaint(&vector.disclosure_v1.input));
    let decoded = decode_franking_complaint_disclosure_v1(&encoded).expect("record decodes");

    assert_eq!(
        String::from_utf8(encoded.clone()).expect("utf8"),
        vector.disclosure_v1.expected.canonical_utf8
    );
    assert_eq!(
        base64url::encode(&encoded),
        vector.disclosure_v1.expected.canonical_bytes_base64_url
    );
    assert_eq!(
        decoded.message_uuid,
        vector.disclosure_v1.input.message_uuid
    );
    assert_eq!(
        decoded.plaintext_utf8_base64_url,
        base64url::encode(vector.disclosure_v1.input.plaintext_utf8.as_bytes())
    );
}

#[test]
fn the_canonical_bundle_v2_bytes_reproduce_and_decode_both_tuples() {
    let vector = vector();
    let messages = vector
        .bundle_v2
        .input
        .messages
        .iter()
        .map(complaint)
        .collect::<Vec<_>>();
    let encoded = encode_franking_complaint_bundle_v2(&FrankingComplaintBundleInputV2 {
        bundle_uuid: vector.bundle_v2.input.bundle_uuid.clone(),
        messages,
    })
    .expect("bundle encodes");
    let decoded = decode_franking_complaint_bundle_v2(&encoded).expect("bundle decodes");

    assert_eq!(
        String::from_utf8(encoded.clone()).expect("utf8"),
        vector.bundle_v2.expected.canonical_utf8
    );
    assert_eq!(
        base64url::encode(&encoded),
        vector.bundle_v2.expected.canonical_bytes_base64_url
    );
    assert_eq!(decoded.bundle_uuid, vector.bundle_v2.input.bundle_uuid);
    assert_eq!(
        decoded
            .messages
            .iter()
            .map(|message| message.message_uuid.clone())
            .collect::<Vec<_>>(),
        vector
            .bundle_v2
            .input
            .messages
            .iter()
            .map(|message| message.message_uuid.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn the_fixed_bundle_seal_reproduces_and_opens() {
    let vector = vector();
    let messages = vector
        .bundle_v2
        .input
        .messages
        .iter()
        .map(complaint)
        .collect::<Vec<_>>();
    let report_content_key = array::<32>(&vector.bundle_v2.sealed.report_content_key_base64_url);
    let nonce = bytes(&vector.bundle_v2.sealed.nonce_base64_url);
    let mut rng = sequence_random(vec![report_content_key.to_vec(), nonce]);
    let reproduced = seal_franking_complaint_bundle_v2(
        &mut rng,
        &FrankingComplaintBundleInputV2 {
            bundle_uuid: vector.bundle_v2.input.bundle_uuid.clone(),
            messages,
        },
    )
    .expect("bundle seals");

    assert_eq!(
        base64url::encode(reproduced.report_content_key.as_bytes()),
        vector.bundle_v2.sealed.report_content_key_base64_url
    );
    assert_eq!(
        reproduced.disclosure_ciphertext,
        vector.bundle_v2.sealed.disclosure_ciphertext_base64_url
    );

    let opened = open_franking_disclosure_v1(
        &bytes(&vector.bundle_v2.sealed.disclosure_ciphertext_base64_url),
        &AeadKey::from_bytes(report_content_key),
    )
    .expect("seal opens");
    assert_eq!(
        String::from_utf8(opened.to_vec()).expect("utf8"),
        vector.bundle_v2.expected.canonical_utf8
    );
    assert_eq!(
        decode_franking_complaint_bundle_v2(&opened)
            .expect("bundle decodes")
            .messages
            .len(),
        2
    );
}

#[test]
fn the_wrap_v2_bytes_reproduce_and_unwrap_the_report_key() {
    let vector = vector();
    let target = &vector.wrap_v2.target;
    let report_content_key = array::<32>(&vector.bundle_v2.sealed.report_content_key_base64_url);
    let mut rng = sequence_random(vec![
        bytes(&vector.wrap_v2.random_inputs.salt_base64_url),
        bytes(&vector.wrap_v2.random_inputs.ephemeral_secret_base64_url),
        bytes(&vector.wrap_v2.random_inputs.nonce_base64_url),
    ]);
    let wrapped = wrap_report_content_key_v2(
        &mut rng,
        &AeadKey::from_bytes(report_content_key),
        &vector.bundle_v2.input.bundle_uuid,
        &FrankingWrapTarget {
            user_uuid: &target.user_uuid,
            device_uuid: &target.device_uuid,
            agreement_public_key: X25519PublicKey::from_bytes(array::<32>(
                &target.agreement_public_key_base64_url,
            )),
        },
    )
    .expect("wrap reproduces");

    assert_eq!(
        franking_wrap_aad_v2(&crate::FrankingWrapAadParamsV2 {
            bundle_uuid: &vector.bundle_v2.input.bundle_uuid,
            user_uuid: &target.user_uuid,
            device_uuid: &target.device_uuid,
        }),
        vector.wrap_v2.expected.aad_utf8
    );
    assert_eq!(wrapped.wrapped_key, vector.wrap_v2.expected.wrapped_key);

    let unwrapped = unwrap_report_content_key_v2(
        &vector.wrap_v2.expected.wrapped_key,
        &vector.bundle_v2.input.bundle_uuid,
        &target.user_uuid,
        &target.device_uuid,
        &X25519SecretKey::from_bytes(array::<32>(&target.agreement_private_key_base64_url)),
    )
    .expect("own scope unwraps");
    assert_eq!(
        base64url::encode(unwrapped.as_bytes()),
        vector.bundle_v2.sealed.report_content_key_base64_url
    );
}

#[test]
fn unwrap_under_a_different_bundle_scope_is_rejected() {
    let vector = vector();
    let target = &vector.wrap_v2.target;

    assert!(
        unwrap_report_content_key_v2(
            &vector.wrap_v2.expected.wrapped_key,
            "ffffffff-ffff-4fff-8fff-ffffffffffff",
            &target.user_uuid,
            &target.device_uuid,
            &X25519SecretKey::from_bytes(array::<32>(&target.agreement_private_key_base64_url)),
        )
        .is_err(),
        "a foreign bundle uuid must fail the wrap AAD"
    );
}
