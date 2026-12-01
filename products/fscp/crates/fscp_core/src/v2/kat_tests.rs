//! FIPS 204 ACVP KAT consumption (`tools/fscp_harness/kat/ml_dsa_65.json`).
//!
//! The harness produces the vectors with an independent implementation; this test proves the
//! pinned RustCrypto build agrees on key generation and on rejecting an invalid signature. Valid
//! signature verification is covered by the harness `sigGen` self-test and by the differential
//! `device_bundle_v2` goldens, which carry real ML-DSA-65 signatures.

use ml_dsa::{
    EncodedVerifyingKey, KeyInit, Keypair, MlDsa65, Seed, Signature as MlDsaSignature, SigningKey,
};
use serde_json::Value;

const KAT: &str = include_str!("../../../../../../tools/fscp_harness/kat/ml_dsa_65.json");

fn hex_bytes(value: &str) -> Vec<u8> {
    assert_eq!(value.len() % 2, 0, "hex string must have an even length");
    let nibble = |byte: u8| match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => panic!("invalid hex digit"),
    };
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| (nibble(pair[0]) << 4) | nibble(pair[1]))
        .collect()
}

fn kat() -> Value {
    serde_json::from_str(KAT).expect("FIPS 204 KAT parses")
}

#[test]
fn fips_204_key_gen_matches_the_acvp_vector() {
    let kat = kat();
    let seed_bytes = hex_bytes(kat["keyGen"]["seed"].as_str().expect("keyGen.seed"));
    let seed = Seed::try_from(seed_bytes.as_slice()).expect("32-byte ML-DSA seed");
    let signing = SigningKey::<MlDsa65>::from_seed(&seed);
    let encoded: EncodedVerifyingKey<MlDsa65> = signing.verifying_key().encode();
    assert_eq!(
        encoded.as_slice(),
        hex_bytes(kat["keyGen"]["pk"].as_str().expect("keyGen.pk")).as_slice(),
    );
}

#[test]
fn fips_204_rejects_the_acvp_invalid_signature() {
    let kat = kat();
    let invalid = &kat["sigVer"]["invalid"];
    let public_key = hex_bytes(invalid["pk"].as_str().expect("sigVer.pk"));
    let message = hex_bytes(invalid["message"].as_str().expect("sigVer.message"));
    let context = hex_bytes(invalid["context"].as_str().expect("sigVer.context"));
    let signature_bytes = hex_bytes(invalid["signature"].as_str().expect("sigVer.signature"));

    let verifying = ml_dsa::VerifyingKey::<MlDsa65>::new_from_slice(&public_key)
        .expect("ACVP public key decodes");
    let signature =
        MlDsaSignature::<MlDsa65>::try_from(signature_bytes.as_slice()).expect("signature decodes");
    assert!(
        !verifying.verify_with_context(&message, &context, &signature),
        "the ACVP invalid signature must be rejected",
    );
}
