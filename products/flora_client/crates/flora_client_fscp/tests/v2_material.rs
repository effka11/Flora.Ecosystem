#![cfg(feature = "fcs2")]

//! FCS-2 v2 device material (`src/v2_material.rs`): generated and imported
//! material against the real kernel verifiers, the hybrid signing ports, the
//! pending/active §3.2 bundles and the redaction contract.
//!
//! Every signature here is real Ed25519 + ML-DSA-65 checked by
//! `verify_hybrid_signature_v2`; nothing in the verify path is mocked.

use flora_client_fscp::v2::SecureRandom;
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialError, FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialSpecV2,
    FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsV2, FscpV2PreviewKeyPartsV2,
};
use fscp_client::v2::{EnvelopeSignerV2, FSCP_V2_MAX_ONE_TIME_PREKEYS, PendingDeviceBundleV2};
use fscp_core::v2::bundle::{ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN};
use fscp_core::v2::device_proof::{
    DEVICE_REQUEST_PROOF_NONCE_BYTES_V2, DeviceRequestProofFieldsV2,
    device_request_proof_preimage_v2,
};
use fscp_core::v2::{
    canonical_json_v2, canonical_json_v2_bytes, decode_base64url_strict_v2, device_key_id_v2,
    encode_base64url_v2, verify_active_device_bundle_v2, verify_hybrid_signature_v2,
};
use fscp_crypto::CryptoError;
use serde_json::Value;
use uuid::Uuid;

const USER: &str = "11111111-1111-4111-8111-111111111111";
const DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const EPOCH: &str = "33333333-3333-4333-8333-333333333333";
const SIGNED_PRE_KEY: &str = "44444444-4444-4444-8444-444444444444";
const ONE_TIME_PRE_KEY_A: &str = "55555555-5555-4555-8555-555555555555";
const ONE_TIME_PRE_KEY_B: &str = "66666666-6666-4666-8666-666666666666";
const PREVIEW_KEY: &str = "77777777-7777-4777-8777-777777777777";

const IDENTITY_DH_SECRET: &[u8] = &[0x11; 32];
const SIGNING_ED25519_SEED: &[u8] = &[0x12; 32];
const SIGNING_ML_DSA_SEED: &[u8] = &[0x13; 32];
const SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x14; 32];
const SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x15; 64];
const ACCOUNT_ED25519_SEED: &[u8] = &[0x16; 32];
const ACCOUNT_ML_DSA_SEED: &[u8] = &[0x17; 32];
const ONE_TIME_PRE_KEY_DH_SECRET: &[u8] = &[0x18; 32];
const ONE_TIME_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x19; 64];
const PREVIEW_DH_SECRET: &[u8] = &[0x1a; 32];
const PREVIEW_ML_KEM_SEED: &[u8] = &[0x1b; 64];

struct CountingRng {
    next: u8,
    calls: usize,
}

impl CountingRng {
    fn new(seed: u8) -> Self {
        Self {
            next: seed,
            calls: 0,
        }
    }
}

impl SecureRandom for CountingRng {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        self.calls += 1;
        for byte in dst {
            *byte = self.next;
            self.next = self.next.wrapping_add(1);
        }
        Ok(())
    }
}

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

fn spec() -> FscpV2DeviceMaterialSpecV2 {
    FscpV2DeviceMaterialSpecV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(DEVICE),
        key_epoch_id: uuid(EPOCH),
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        one_time_pre_key_ids: vec![uuid(ONE_TIME_PRE_KEY_A), uuid(ONE_TIME_PRE_KEY_B)],
    }
}

fn generated(seed: u8) -> FscpV2DeviceMaterialV2 {
    let mut random = CountingRng::new(seed);
    FscpV2DeviceMaterialV2::generate(&mut random, &spec()).expect("generated material")
}

fn deterministic_material(preview: bool) -> FscpV2DeviceMaterialV2 {
    let one_time_pre_keys = [
        FscpV2OneTimePreKeyPartsV2 {
            pre_key_id: uuid(ONE_TIME_PRE_KEY_A),
            dh_secret_key: ONE_TIME_PRE_KEY_DH_SECRET,
            ml_kem_seed: ONE_TIME_PRE_KEY_ML_KEM_SEED,
        },
        FscpV2OneTimePreKeyPartsV2 {
            pre_key_id: uuid(ONE_TIME_PRE_KEY_B),
            dh_secret_key: ONE_TIME_PRE_KEY_DH_SECRET,
            ml_kem_seed: ONE_TIME_PRE_KEY_ML_KEM_SEED,
        },
    ];
    let preview_key = preview.then(|| FscpV2PreviewKeyPartsV2 {
        key_id: uuid(PREVIEW_KEY),
        dh_secret_key: PREVIEW_DH_SECRET,
        ml_kem_seed: PREVIEW_ML_KEM_SEED,
    });
    FscpV2DeviceMaterialV2::from_parts(FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(DEVICE),
        key_epoch_id: uuid(EPOCH),
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        identity_dh_secret_key: IDENTITY_DH_SECRET,
        signing_ed25519_secret_key: SIGNING_ED25519_SEED,
        signing_ml_dsa_65_seed: SIGNING_ML_DSA_SEED,
        signed_pre_key_dh_secret_key: SIGNED_PRE_KEY_DH_SECRET,
        signed_pre_key_ml_kem_seed: SIGNED_PRE_KEY_ML_KEM_SEED,
        one_time_pre_keys: &one_time_pre_keys,
        account_identity_ed25519_secret_key: ACCOUNT_ED25519_SEED,
        account_identity_ml_dsa_65_seed: ACCOUNT_ML_DSA_SEED,
        preview_key,
    })
    .expect("deterministic material")
}

fn decode(value: &Value) -> Vec<u8> {
    decode_base64url_strict_v2(value.as_str().expect("base64url string")).expect("base64url")
}

fn decode_array<const N: usize>(value: &Value) -> [u8; N] {
    decode(value).try_into().expect("fixed-length value")
}

fn pending_preimage(bundle: &Value) -> Vec<u8> {
    let mut unsigned = bundle.clone();
    unsigned
        .as_object_mut()
        .expect("bundle object")
        .remove("deviceSignature");
    let canonical = canonical_json_v2(&unsigned).expect("canonical pending bundle");
    format!("{DEVICE_KEY_BUNDLE_DOMAIN} | {canonical}").into_bytes()
}

fn active_preimages(bundle: &Value) -> (Vec<u8>, Vec<u8>) {
    let mut unsigned = bundle.clone();
    let object = unsigned.as_object_mut().expect("bundle object");
    object.remove("deviceSignature");
    object["accountIdentity"]
        .as_object_mut()
        .expect("accountIdentity object")
        .remove("signature");
    let canonical = canonical_json_v2(&unsigned).expect("canonical active bundle");
    (
        format!("{DEVICE_KEY_BUNDLE_DOMAIN} | {canonical}").into_bytes(),
        format!("{ACCOUNT_DEVICE_BINDING_DOMAIN} | {canonical}").into_bytes(),
    )
}

fn canonical_pending(material: &FscpV2DeviceMaterialV2) -> Vec<u8> {
    canonical_json_v2_bytes(&material.pending_device_bundle().expect("pending bundle"))
        .expect("canonical pending bundle")
}

fn canonical_active(material: &FscpV2DeviceMaterialV2) -> Vec<u8> {
    canonical_json_v2_bytes(&material.active_device_bundle().expect("active bundle"))
        .expect("canonical active bundle")
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").expect("write to string");
    }
    out
}

#[test]
fn generated_pending_bundle_verifies() {
    let material = generated(0x21);
    let bundle = material.pending_device_bundle().expect("pending bundle");
    let pending =
        PendingDeviceBundleV2::verify(&bundle).expect("kernel accepts the pending bundle");
    assert_eq!(pending.facts().bundle_revision, 1);
    assert_eq!(pending.facts().user_uuid, material.user_uuid());
    assert_eq!(pending.facts().device_uuid, material.device_uuid());
    assert_eq!(pending.facts().key_epoch_id, material.key_epoch_id());
    assert_eq!(pending.facts().device_key_id, material.device_key_id());
    assert_eq!(
        pending.facts().signed_pre_key_id,
        material.signed_pre_key_id()
    );
    assert_eq!(pending.facts().one_time_pre_key_count, 2);
    assert!(!pending.facts().preview_key_present);
    assert!(bundle.get("accountIdentity").is_none());
    assert_eq!(bundle["version"].as_u64(), Some(2));
    assert_eq!(bundle["bundleRevision"].as_u64(), Some(1));
}

#[test]
fn generated_active_bundle_verifies() {
    let material = generated(0x31);
    let bundle = material.active_device_bundle().expect("active bundle");
    let verified =
        verify_active_device_bundle_v2(&bundle).expect("kernel accepts the active bundle");
    assert_eq!(verified.bundle_revision, 1);
    assert_eq!(verified.device_key_id, material.device_key_id());
    assert_eq!(verified.user_uuid, material.user_uuid());
    assert_eq!(verified.device_uuid, material.device_uuid());
    assert_eq!(verified.key_epoch_id, material.key_epoch_id());
    assert_eq!(verified.one_time_pre_key_count, 2);
    assert!(!verified.preview_key_present);
}

#[test]
fn envelope_bundle_drops_the_pool_and_re_signs_the_copy() {
    let material = deterministic_material(false);
    let published = material.active_device_bundle().expect("active bundle");
    assert_eq!(
        published["oneTimePreKeys"]
            .as_array()
            .expect("published pool")
            .len(),
        2
    );

    let envelope = material.envelope_device_bundle().expect("envelope bundle");
    let verified =
        verify_active_device_bundle_v2(&envelope).expect("kernel accepts the envelope copy");
    assert_eq!(verified.bundle_revision, 1);
    assert_eq!(verified.device_key_id, material.device_key_id());
    assert_eq!(verified.user_uuid, material.user_uuid());
    assert_eq!(verified.device_uuid, material.device_uuid());
    assert_eq!(verified.key_epoch_id, material.key_epoch_id());
    assert_eq!(verified.one_time_pre_key_count, 0);
    assert_eq!(
        envelope["oneTimePreKeys"]
            .as_array()
            .expect("envelope pool")
            .len(),
        0
    );

    assert_ne!(
        published["deviceSignature"], envelope["deviceSignature"],
        "deviceSignature is recomputed over the empty pool"
    );
    assert_ne!(
        published["accountIdentity"]["signature"], envelope["accountIdentity"]["signature"],
        "accountIdentity.signature is recomputed over the empty pool"
    );
}

#[test]
fn bundle_signatures_are_real_hybrid_signatures() {
    let material = generated(0x41);
    let active = material.active_device_bundle().expect("active bundle");
    let (device_preimage, account_preimage) = active_preimages(&active);
    let device_ed25519: [u8; 32] = decode_array(&active["signingEd25519PublicKeyBase64Url"]);
    let device_ml_dsa = decode(&active["signingMlDsa65PublicKeyBase64Url"]);
    let device_signature = &active["deviceSignature"];
    verify_hybrid_signature_v2(
        &device_ed25519,
        &device_ml_dsa,
        &device_preimage,
        &decode_array(&device_signature["ed25519Base64Url"]),
        &decode(&device_signature["mlDsa65Base64Url"]),
    )
    .expect("deviceSignature verifies");

    let account_identity = &active["accountIdentity"];
    let account_signature = &account_identity["signature"];
    verify_hybrid_signature_v2(
        &decode_array(&account_identity["ed25519PublicKeyBase64Url"]),
        &decode(&account_identity["mlDsa65PublicKeyBase64Url"]),
        &account_preimage,
        &decode_array(&account_signature["ed25519Base64Url"]),
        &decode(&account_signature["mlDsa65Base64Url"]),
    )
    .expect("accountIdentity.signature verifies");

    let pending = material.pending_device_bundle().expect("pending bundle");
    let pending_preimage = pending_preimage(&pending);
    let pending_signature = &pending["deviceSignature"];
    verify_hybrid_signature_v2(
        &device_ed25519,
        &device_ml_dsa,
        &pending_preimage,
        &decode_array(&pending_signature["ed25519Base64Url"]),
        &decode(&pending_signature["mlDsa65Base64Url"]),
    )
    .expect("pending deviceSignature verifies");
}

#[test]
fn envelope_signer_signs_and_binds_the_preimage() {
    let material = generated(0x51);
    let public = material.signing_public_key();
    let signature = material
        .sign(b"fscp2 envelope preimage")
        .expect("hybrid signature");
    verify_hybrid_signature_v2(
        &public.ed25519_public_key,
        &public.ml_dsa_65_public_key,
        b"fscp2 envelope preimage",
        &signature.ed25519_signature,
        &signature.ml_dsa_65_signature,
    )
    .expect("signature verifies");
    assert!(
        verify_hybrid_signature_v2(
            &public.ed25519_public_key,
            &public.ml_dsa_65_public_key,
            b"another preimage",
            &signature.ed25519_signature,
            &signature.ml_dsa_65_signature,
        )
        .is_err()
    );
    assert_eq!(
        public.ed25519_public_key,
        material.signing_ed25519_public_key()
    );
    assert_eq!(
        public.ml_dsa_65_public_key,
        material.signing_ml_dsa_65_public_key()
    );
}

#[test]
fn account_identity_public_matches_the_active_bundle() {
    let material = deterministic_material(false);
    let (ed25519, ml_dsa) = material.account_identity_public();
    let bundle = material.active_device_bundle().expect("active bundle");
    assert_eq!(
        decode(&bundle["accountIdentity"]["ed25519PublicKeyBase64Url"]),
        ed25519.to_vec()
    );
    assert_eq!(
        decode(&bundle["accountIdentity"]["mlDsa65PublicKeyBase64Url"]),
        ml_dsa
    );
}

#[test]
fn from_parts_reproduces_byte_identical_material() {
    let first = deterministic_material(false);
    let second = deterministic_material(false);
    assert_eq!(
        first.account_identity_public(),
        second.account_identity_public()
    );
    assert_eq!(
        first.identity_dh_public_key().as_bytes(),
        second.identity_dh_public_key().as_bytes()
    );
    assert_eq!(
        first.signing_ed25519_public_key(),
        second.signing_ed25519_public_key()
    );
    assert_eq!(
        first.signing_ml_dsa_65_public_key(),
        second.signing_ml_dsa_65_public_key()
    );
    assert_eq!(
        first.signed_pre_key_dh_public_key().as_bytes(),
        second.signed_pre_key_dh_public_key().as_bytes()
    );
    assert_eq!(
        first.signed_pre_key_ml_kem_public_key().to_bytes(),
        second.signed_pre_key_ml_kem_public_key().to_bytes()
    );
    assert_eq!(canonical_pending(&first), canonical_pending(&second));
    assert_eq!(canonical_active(&first), canonical_active(&second));
}

#[test]
fn independent_generations_produce_different_keys() {
    let first = generated(0x61);
    let second = generated(0x91);
    assert_ne!(
        first.identity_dh_public_key().as_bytes(),
        second.identity_dh_public_key().as_bytes()
    );
    assert_ne!(
        first.signing_ed25519_public_key(),
        second.signing_ed25519_public_key()
    );
    assert_ne!(
        first.signing_ml_dsa_65_public_key(),
        second.signing_ml_dsa_65_public_key()
    );
    assert_ne!(
        first.account_identity_public(),
        second.account_identity_public()
    );
    assert_ne!(
        first.signed_pre_key_dh_public_key().as_bytes(),
        second.signed_pre_key_dh_public_key().as_bytes()
    );
    assert_ne!(canonical_active(&first), canonical_active(&second));
}

#[test]
fn device_key_id_matches_the_bundles() {
    let material = deterministic_material(false);
    let expected = device_key_id_v2(
        &material.user_uuid(),
        &material.device_uuid(),
        &material.key_epoch_id(),
    );
    assert_eq!(material.device_key_id(), expected);
    for bundle in [
        material.pending_device_bundle().expect("pending bundle"),
        material.active_device_bundle().expect("active bundle"),
    ] {
        assert_eq!(
            bundle["deviceKeyId"].as_str().expect("deviceKeyId"),
            material.device_key_id().to_string()
        );
    }
}

#[test]
fn one_time_pre_key_pool_is_capped() {
    let ids: Vec<Uuid> = (0..=FSCP_V2_MAX_ONE_TIME_PREKEYS)
        .map(|index| Uuid::from_u128(0x1000 + index as u128))
        .collect();
    assert_eq!(ids.len(), FSCP_V2_MAX_ONE_TIME_PREKEYS + 1);

    let mut random = CountingRng::new(0xa1);
    let spec = FscpV2DeviceMaterialSpecV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(DEVICE),
        key_epoch_id: uuid(EPOCH),
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        one_time_pre_key_ids: ids.clone(),
    };
    assert!(matches!(
        FscpV2DeviceMaterialV2::generate(&mut random, &spec),
        Err(FscpV2DeviceMaterialError::TooManyOneTimePreKeys { .. })
    ));
    assert_eq!(
        random.calls, 0,
        "the pool cap is refused before any key material is generated"
    );

    let entries: Vec<FscpV2OneTimePreKeyPartsV2<'_>> = ids
        .iter()
        .map(|pre_key_id| FscpV2OneTimePreKeyPartsV2 {
            pre_key_id: *pre_key_id,
            dh_secret_key: ONE_TIME_PRE_KEY_DH_SECRET,
            ml_kem_seed: ONE_TIME_PRE_KEY_ML_KEM_SEED,
        })
        .collect();
    let parts = FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(DEVICE),
        key_epoch_id: uuid(EPOCH),
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        identity_dh_secret_key: IDENTITY_DH_SECRET,
        signing_ed25519_secret_key: SIGNING_ED25519_SEED,
        signing_ml_dsa_65_seed: SIGNING_ML_DSA_SEED,
        signed_pre_key_dh_secret_key: SIGNED_PRE_KEY_DH_SECRET,
        signed_pre_key_ml_kem_seed: SIGNED_PRE_KEY_ML_KEM_SEED,
        one_time_pre_keys: &entries,
        account_identity_ed25519_secret_key: ACCOUNT_ED25519_SEED,
        account_identity_ml_dsa_65_seed: ACCOUNT_ML_DSA_SEED,
        preview_key: None,
    };
    assert!(matches!(
        FscpV2DeviceMaterialV2::from_parts(parts),
        Err(FscpV2DeviceMaterialError::TooManyOneTimePreKeys { .. })
    ));
}

#[test]
fn debug_never_prints_key_material() {
    let material = deterministic_material(true);
    let debug = format!("{material:?}");
    for secret in [
        IDENTITY_DH_SECRET,
        SIGNING_ED25519_SEED,
        SIGNING_ML_DSA_SEED,
        SIGNED_PRE_KEY_DH_SECRET,
        SIGNED_PRE_KEY_ML_KEM_SEED,
        ACCOUNT_ED25519_SEED,
        ACCOUNT_ML_DSA_SEED,
        ONE_TIME_PRE_KEY_DH_SECRET,
        ONE_TIME_PRE_KEY_ML_KEM_SEED,
        PREVIEW_DH_SECRET,
        PREVIEW_ML_KEM_SEED,
    ] {
        assert!(
            !debug.contains(&encode_base64url_v2(secret)),
            "base64 key material leaked: {debug}"
        );
        assert!(
            !debug.contains(&hex(secret)),
            "hex key material leaked: {debug}"
        );
    }
    assert!(!debug.contains("secret"));
    assert!(!debug.contains("seed"));
    assert!(!debug.contains("base64"));
    assert!(!debug.contains("private"));
}

#[test]
fn repeated_bundle_assembly_is_canonical() {
    let material = deterministic_material(false);
    assert_eq!(canonical_pending(&material), canonical_pending(&material));
    assert_eq!(canonical_active(&material), canonical_active(&material));

    let first = material
        .active_device_bundle()
        .expect("first active bundle");
    let second = material
        .active_device_bundle()
        .expect("second active bundle");
    assert_eq!(first, second);
}

#[test]
fn from_parts_supports_a_preview_key() {
    let material = deterministic_material(true);
    assert!(material.has_preview_key());

    let pending = material.pending_device_bundle().expect("pending bundle");
    assert!(pending["previewKey"].is_object());
    assert_eq!(
        pending["previewKey"]["keyId"].as_str().expect("keyId"),
        uuid(PREVIEW_KEY).to_string()
    );
    PendingDeviceBundleV2::verify(&pending).expect("pending bundle with preview verifies");

    let active = material.active_device_bundle().expect("active bundle");
    verify_active_device_bundle_v2(&active).expect("active bundle with preview verifies");
    assert_eq!(
        active["previewKey"]["keyId"].as_str().expect("keyId"),
        uuid(PREVIEW_KEY).to_string()
    );
}

#[test]
fn one_time_pre_key_publics_match_the_active_bundle() {
    let material = deterministic_material(false);
    let publics = material.one_time_pre_key_publics();
    assert_eq!(publics.len(), material.one_time_pre_key_count());
    assert_eq!(publics.len(), 2);
    assert_eq!(publics[0].pre_key_id, uuid(ONE_TIME_PRE_KEY_A));
    assert_eq!(publics[1].pre_key_id, uuid(ONE_TIME_PRE_KEY_B));

    let bundle = material.active_device_bundle().expect("active bundle");
    let published = bundle["oneTimePreKeys"].as_array().expect("published pool");
    assert_eq!(published.len(), publics.len());

    for (public, entry) in publics.iter().zip(published) {
        assert_eq!(
            entry["preKeyId"].as_str().expect("preKeyId"),
            public.pre_key_id.to_string()
        );
        assert_eq!(
            decode_array::<32>(&entry["dhPublicKeyBase64Url"]),
            public.dh_public_key
        );
        assert_eq!(
            decode(&entry["mlKemPublicKeyBase64Url"]),
            public.ml_kem_public_key
        );
    }
}

#[test]
fn one_time_pre_key_publics_are_empty_for_an_empty_pool() {
    let mut parts = deterministic_material(false).export_parts();
    assert_eq!(parts.one_time_pre_keys.len(), 2);
    parts.one_time_pre_keys.clear();
    let material = FscpV2DeviceMaterialV2::from_owned_parts(parts).expect("empty pool material");

    assert_eq!(material.one_time_pre_key_count(), 0);
    assert!(material.one_time_pre_key_publics().is_empty());
}

#[test]
fn device_request_proof_signs_the_canonical_preimage() {
    let material = deterministic_material(false);
    let nonce = [0x5Au8; DEVICE_REQUEST_PROOF_NONCE_BYTES_V2];
    let timestamp = 1_800_000_000_i64;
    let method = "POST";
    let path_and_query = "/api/messaging/e2e/history-backup?deviceUuid=abc";

    let halves = material
        .sign_device_request_proof(method, path_and_query, timestamp, &nonce)
        .expect("signed proof");
    let nonce_base64_url = encode_base64url_v2(&nonce);
    let preimage = device_request_proof_preimage_v2(&DeviceRequestProofFieldsV2 {
        method,
        path_and_query,
        timestamp_unix_seconds: timestamp,
        nonce_base64_url: &nonce_base64_url,
    })
    .expect("proof preimage");
    let public = material.signing_public_key();
    let ed25519_signature: [u8; 64] = decode_base64url_strict_v2(&halves.ed25519_base64_url)
        .expect("Ed25519 signature base64url")
        .try_into()
        .expect("64-byte Ed25519 signature");
    let ml_dsa_signature =
        decode_base64url_strict_v2(&halves.ml_dsa65_base64_url).expect("ML-DSA-65 signature");
    verify_hybrid_signature_v2(
        &public.ed25519_public_key,
        &public.ml_dsa_65_public_key,
        preimage.as_bytes(),
        &ed25519_signature,
        &ml_dsa_signature,
    )
    .expect("proof signature verifies");

    let other_preimage = device_request_proof_preimage_v2(&DeviceRequestProofFieldsV2 {
        method,
        path_and_query: "/api/messaging/e2e/history-backup?deviceUuid=other",
        timestamp_unix_seconds: timestamp,
        nonce_base64_url: &nonce_base64_url,
    })
    .expect("other proof preimage");
    assert!(
        verify_hybrid_signature_v2(
            &public.ed25519_public_key,
            &public.ml_dsa_65_public_key,
            other_preimage.as_bytes(),
            &ed25519_signature,
            &ml_dsa_signature,
        )
        .is_err()
    );
}

#[test]
fn device_request_proof_rejects_malformed_inputs() {
    let material = deterministic_material(false);
    let nonce = [0x11u8; DEVICE_REQUEST_PROOF_NONCE_BYTES_V2];
    assert!(
        material
            .sign_device_request_proof("POST", "/api/x", 1, &[0u8; 15])
            .is_err()
    );
    assert!(
        material
            .sign_device_request_proof("post", "/api/x", 1, &nonce)
            .is_err()
    );
    assert!(
        material
            .sign_device_request_proof("POST", "api/x", 1, &nonce)
            .is_err()
    );
}
