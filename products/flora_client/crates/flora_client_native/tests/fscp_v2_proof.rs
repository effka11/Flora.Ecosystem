#![cfg(feature = "fcs2")]

//! Native per-request device proof (`NativeV2Stores::sign_device_request_proof`).
//!
//! The stored material is deterministic; the proof is rebuilt from its canonical preimage
//! and verified against the material's public signing keys, so nothing in the verify path
//! is mocked. The nonce is drawn from the OS source inside the store, so the test reads it
//! back from the proof.

use flora_client_fscp::v2::DEVICE_REQUEST_PROOF_NONCE_BYTES_V2;
use flora_client_fscp::v2::{decode_base64url_strict_v2, encode_base64url_v2};
use flora_client_fscp::v2_material::{FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2};
use flora_client_native::{NativeV2DeviceRequestProof, NativeV2SessionError, NativeV2Stores};
use fscp_core::v2::device_proof::{DeviceRequestProofFieldsV2, device_request_proof_preimage_v2};
use fscp_core::v2::verify_hybrid_signature_v2;
use uuid::Uuid;

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const DEVICE: &str = "11111111-1111-4111-8111-111111111112";
const KEY_EPOCH: &str = "11111111-1111-4111-8111-111111111113";
const SIGNED_PRE_KEY: &str = "11111111-1111-4111-8111-111111111114";

const IDENTITY_DH: [u8; 32] = [0x21; 32];
const SIGNING_ED25519: [u8; 32] = [0x22; 32];
const SIGNING_ML_DSA: [u8; 32] = [0x23; 32];
const SIGNED_PRE_KEY_DH: [u8; 32] = [0x24; 32];
const SIGNED_PRE_KEY_ML_KEM: [u8; 64] = [0x25; 64];
const ACCOUNT_ED25519: [u8; 32] = [0x26; 32];
const ACCOUNT_ML_DSA: [u8; 32] = [0x27; 32];

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

fn parts() -> FscpV2DeviceMaterialPartsV2<'static> {
    FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(OWNER),
        device_uuid: uuid(DEVICE),
        key_epoch_id: uuid(KEY_EPOCH),
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        identity_dh_secret_key: &IDENTITY_DH,
        signing_ed25519_secret_key: &SIGNING_ED25519,
        signing_ml_dsa_65_seed: &SIGNING_ML_DSA,
        signed_pre_key_dh_secret_key: &SIGNED_PRE_KEY_DH,
        signed_pre_key_ml_kem_seed: &SIGNED_PRE_KEY_ML_KEM,
        one_time_pre_keys: &[],
        account_identity_ed25519_secret_key: &ACCOUNT_ED25519,
        account_identity_ml_dsa_65_seed: &ACCOUNT_ML_DSA,
        preview_key: None,
    }
}

fn store_with_material() -> NativeV2Stores {
    let store = NativeV2Stores::new(OWNER).expect("store");
    store
        .import_device_material(parts())
        .expect("device material");
    store
}

fn decode<const N: usize>(value: &str) -> [u8; N] {
    decode_base64url_strict_v2(value)
        .expect("base64url")
        .try_into()
        .expect("fixed length")
}

fn verify_proof(proof: &NativeV2DeviceRequestProof, method: &str, path_and_query: &str) {
    let material = FscpV2DeviceMaterialV2::from_parts(parts()).expect("material");
    let preimage = device_request_proof_preimage_v2(&DeviceRequestProofFieldsV2 {
        method,
        path_and_query,
        timestamp_unix_seconds: proof.timestamp_unix_seconds,
        nonce_base64_url: &proof.nonce_base64_url,
    })
    .expect("preimage");
    verify_hybrid_signature_v2(
        &material.signing_ed25519_public_key(),
        &material.signing_ml_dsa_65_public_key(),
        preimage.as_bytes(),
        &decode::<64>(&proof.ed25519_signature_base64_url),
        &decode_base64url_strict_v2(&proof.ml_dsa65_signature_base64_url).expect("ml-dsa65 half"),
    )
    .expect("proof verifies");
}

#[test]
fn a_device_request_proof_signs_the_exact_preimage_with_both_stored_halves() {
    let store = store_with_material();
    let method = "POST";
    let path_and_query = "/api/messaging/e2e/history-backup?deviceUuid=abc";
    let timestamp = 1_800_000_000_i64;

    let proof: NativeV2DeviceRequestProof = store
        .sign_device_request_proof(method, path_and_query, timestamp)
        .expect("proof");
    assert_eq!(proof.device_uuid, DEVICE);
    assert_eq!(proof.timestamp_unix_seconds, timestamp);
    let nonce = decode_base64url_strict_v2(&proof.nonce_base64_url).expect("nonce base64url");
    assert_eq!(nonce.len(), DEVICE_REQUEST_PROOF_NONCE_BYTES_V2);
    assert_eq!(encode_base64url_v2(&nonce), proof.nonce_base64_url);
    assert_eq!(decode::<64>(&proof.ed25519_signature_base64_url).len(), 64);

    verify_proof(&proof, method, path_and_query);

    let other = format!("{path_and_query}&extra=1");
    let material = FscpV2DeviceMaterialV2::from_parts(parts()).expect("material");
    let other_preimage = device_request_proof_preimage_v2(&DeviceRequestProofFieldsV2 {
        method,
        path_and_query: &other,
        timestamp_unix_seconds: timestamp,
        nonce_base64_url: &proof.nonce_base64_url,
    })
    .expect("other preimage");
    assert!(
        verify_hybrid_signature_v2(
            &material.signing_ed25519_public_key(),
            &material.signing_ml_dsa_65_public_key(),
            other_preimage.as_bytes(),
            &decode::<64>(&proof.ed25519_signature_base64_url),
            &decode_base64url_strict_v2(&proof.ml_dsa65_signature_base64_url)
                .expect("ml-dsa65 half"),
        )
        .is_err()
    );

    let second = store
        .sign_device_request_proof(method, path_and_query, timestamp)
        .expect("second proof");
    assert_ne!(proof.nonce_base64_url, second.nonce_base64_url);
}

#[test]
fn a_device_request_proof_requires_material_and_valid_fields() {
    let empty = NativeV2Stores::new(OWNER).expect("store");
    assert!(matches!(
        empty.sign_device_request_proof("GET", "/api/x", 1),
        Err(NativeV2SessionError::MissingDeviceMaterial)
    ));

    let store = store_with_material();
    for result in [
        store.sign_device_request_proof("get", "/api/x", 1),
        store.sign_device_request_proof("GET", "api/x", 1),
        store.sign_device_request_proof("GET", "/api/x\n", 1),
    ] {
        assert!(matches!(
            result,
            Err(NativeV2SessionError::Malformed("deviceRequestProof"))
        ));
    }
}
