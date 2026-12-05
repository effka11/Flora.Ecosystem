#![cfg(feature = "fcs2")]

//! Owned export/import of v2 device material (`FCS2-5a`): the sealed-vault path
//! that carries every private half out of [`FscpV2DeviceMaterialV2`], through
//! [`FscpV2DeviceMaterialPartsOwnedV2`], and back into material that behaves
//! exactly like the original.
//!
//! Every signature asserted here is real Ed25519 + ML-DSA-65 checked by
//! `verify_hybrid_signature_v2`, and every bundle is checked by the kernel
//! verifier; nothing is mocked.

use flora_client_fscp::v2::SecureRandom;
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialError, FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialSpecV2,
    FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsV2, FscpV2PreviewKeyPartsV2,
};
use fscp_client::v2::{EnvelopeSignerV2, PendingDeviceBundleV2};
use fscp_core::v2::{
    canonical_json_v2_bytes, encode_base64url_v2, verify_active_device_bundle_v2,
    verify_hybrid_signature_v2,
};
use fscp_crypto::CryptoError;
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
}

impl CountingRng {
    fn new(seed: u8) -> Self {
        Self { next: seed }
    }
}

impl SecureRandom for CountingRng {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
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
fn export_and_restore_reproduce_byte_identical_bundles() {
    let original = generated(0x71);
    let restored = FscpV2DeviceMaterialV2::from_owned_parts(original.export_parts())
        .expect("restored material");

    assert_eq!(restored.user_uuid(), original.user_uuid());
    assert_eq!(restored.device_uuid(), original.device_uuid());
    assert_eq!(restored.key_epoch_id(), original.key_epoch_id());
    assert_eq!(restored.signed_pre_key_id(), original.signed_pre_key_id());
    assert_eq!(restored.device_key_id(), original.device_key_id());
    assert_eq!(
        restored.account_identity_public(),
        original.account_identity_public()
    );
    assert_eq!(
        restored.identity_dh_public_key().as_bytes(),
        original.identity_dh_public_key().as_bytes()
    );
    assert_eq!(
        restored.signing_ed25519_public_key(),
        original.signing_ed25519_public_key()
    );
    assert_eq!(
        restored.signing_ml_dsa_65_public_key(),
        original.signing_ml_dsa_65_public_key()
    );
    assert_eq!(
        restored.signed_pre_key_dh_public_key().as_bytes(),
        original.signed_pre_key_dh_public_key().as_bytes()
    );
    assert_eq!(
        restored.signed_pre_key_ml_kem_public_key().to_bytes(),
        original.signed_pre_key_ml_kem_public_key().to_bytes()
    );
    assert_eq!(
        restored.one_time_pre_key_count(),
        original.one_time_pre_key_count()
    );
    assert!(!restored.has_preview_key());

    assert_eq!(canonical_pending(&restored), canonical_pending(&original));
    assert_eq!(canonical_active(&restored), canonical_active(&original));

    let pending = restored.pending_device_bundle().expect("pending bundle");
    PendingDeviceBundleV2::verify(&pending).expect("restored pending bundle verifies");
    let active = restored.active_device_bundle().expect("active bundle");
    verify_active_device_bundle_v2(&active).expect("restored active bundle verifies");
}

#[test]
fn preview_key_and_one_time_pool_survive_the_round_trip() {
    let original = deterministic_material(true);
    let exported = original.export_parts();

    assert_eq!(exported.one_time_pre_keys.len(), 2);
    assert_eq!(
        exported.one_time_pre_keys[0].pre_key_id,
        uuid(ONE_TIME_PRE_KEY_A)
    );
    assert_eq!(
        exported.one_time_pre_keys[1].pre_key_id,
        uuid(ONE_TIME_PRE_KEY_B)
    );
    assert_eq!(
        exported.preview_key.as_ref().map(|key| key.key_id),
        Some(uuid(PREVIEW_KEY))
    );

    let restored = FscpV2DeviceMaterialV2::from_owned_parts(exported).expect("restored material");
    assert!(restored.has_preview_key());
    assert_eq!(restored.one_time_pre_key_count(), 2);
    assert_eq!(canonical_pending(&restored), canonical_pending(&original));
    assert_eq!(canonical_active(&restored), canonical_active(&original));

    let pending = restored.pending_device_bundle().expect("pending bundle");
    let pending_preview_id = pending["previewKey"]["keyId"]
        .as_str()
        .expect("previewKey.keyId")
        .to_owned();
    assert_eq!(pending_preview_id, uuid(PREVIEW_KEY).to_string());
    let active = restored.active_device_bundle().expect("active bundle");
    let active_preview_id = active["previewKey"]["keyId"]
        .as_str()
        .expect("previewKey.keyId")
        .to_owned();
    assert_eq!(active_preview_id, uuid(PREVIEW_KEY).to_string());
    assert_eq!(
        active["oneTimePreKeys"]
            .as_array()
            .expect("oneTimePreKeys")
            .len(),
        2
    );
}

#[test]
fn owned_parts_debug_never_prints_key_material() {
    let parts = deterministic_material(true).export_parts();
    let debug = format!("{parts:?}");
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

    // Nested owned entries redact too, so a host logging one entry is safe.
    let one_time_debug = format!("{:?}", parts.one_time_pre_keys[0]);
    let preview_debug = format!("{:?}", parts.preview_key.as_ref().expect("preview key"));
    for nested in [&one_time_debug, &preview_debug] {
        for secret in [
            ONE_TIME_PRE_KEY_DH_SECRET,
            ONE_TIME_PRE_KEY_ML_KEM_SEED,
            PREVIEW_DH_SECRET,
            PREVIEW_ML_KEM_SEED,
        ] {
            assert!(!nested.contains(&encode_base64url_v2(secret)));
            assert!(!nested.contains(&hex(secret)));
        }
        assert!(!nested.contains("secret"));
        assert!(!nested.contains("seed"));
        assert!(!nested.contains("base64"));
    }
}

#[test]
fn duplicate_and_colliding_ids_are_rejected_with_typed_errors() {
    // Key lengths cannot be wrong on this path: the owned fields are fixed-size
    // arrays, so the only way to present bad input is an id that breaks the
    // pool rules of `from_parts`.
    let mut parts = generated(0x81).export_parts();
    let first_id = parts.one_time_pre_keys[0].pre_key_id;
    parts.one_time_pre_keys[1].pre_key_id = first_id;
    assert!(matches!(
        FscpV2DeviceMaterialV2::from_owned_parts(parts),
        Err(FscpV2DeviceMaterialError::DuplicateOneTimePreKeyId(id)) if id == first_id
    ));

    let mut parts = generated(0x82).export_parts();
    let signed_pre_key_id = parts.signed_pre_key_id;
    parts.one_time_pre_keys[0].pre_key_id = signed_pre_key_id;
    assert!(matches!(
        FscpV2DeviceMaterialV2::from_owned_parts(parts),
        Err(FscpV2DeviceMaterialError::PreKeyIdCollision(id)) if id == signed_pre_key_id
    ));

    let mut parts = deterministic_material(true).export_parts();
    let preview_key_id = parts.preview_key.as_ref().map(|key| key.key_id);
    parts.one_time_pre_keys[0].pre_key_id = preview_key_id.expect("preview key id in the fixture");
    assert!(matches!(
        FscpV2DeviceMaterialV2::from_owned_parts(parts),
        Err(FscpV2DeviceMaterialError::PreKeyIdCollision(id))
            if Some(id) == preview_key_id
    ));
}

#[test]
fn restored_material_signs_verifiable_hybrid_signatures() {
    let restored =
        FscpV2DeviceMaterialV2::from_owned_parts(deterministic_material(false).export_parts())
            .expect("restored material");

    let public = restored.signing_public_key();
    let preimage = b"fscp2 envelope preimage after sealed-vault restore";
    let signature = restored.sign(preimage).expect("hybrid signature");
    verify_hybrid_signature_v2(
        &public.ed25519_public_key,
        &public.ml_dsa_65_public_key,
        preimage,
        &signature.ed25519_signature,
        &signature.ml_dsa_65_signature,
    )
    .expect("restored signature verifies");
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
}
