#![cfg(feature = "fcs2")]

//! Native FCS-2 device-material storage (`src/fscp_v2.rs`, `FCS2-5b`).
//!
//! Import fixtures use fixed seeds so the stored material is deterministic; `ensure` draws from
//! the production fail-closed CSPRNG. Every bundle and signature is checked by the real kernel
//! verifiers (`PendingDeviceBundleV2::verify`, `verify_active_device_bundle_v2`,
//! `verify_hybrid_signature_v2`); no crypto is mocked.

use std::fmt::Write as _;
use std::sync::Arc;

use flora_client_fscp::v2::EnvelopeSignerV2;
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialSpecV2, FscpV2DeviceMaterialV2,
    FscpV2OneTimePreKeyPartsV2,
};
use flora_client_native::{NativeV2StoreError, NativeV2Stores};
use fscp_client::v2::{PendingDeviceBundleV2, encode_base64url_v2};
use fscp_core::v2::{device_key_id_v2, verify_active_device_bundle_v2, verify_hybrid_signature_v2};
use uuid::Uuid;

const USER: &str = "11111111-1111-4111-8111-111111111111";
const OTHER_USER: &str = "99999999-9999-4999-8999-999999999999";
const DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const EPOCH: &str = "33333333-3333-4333-8333-333333333333";
const EPOCH_NEXT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const SIGNED_PRE_KEY: &str = "44444444-4444-4444-8444-444444444444";
const ONE_TIME_PRE_KEY: &str = "55555555-5555-4555-8555-555555555555";

const IDENTITY_DH_SECRET: &[u8] = &[0x11; 32];
const SIGNING_ED25519_SEED: &[u8] = &[0x12; 32];
const SIGNING_ML_DSA_SEED: &[u8] = &[0x13; 32];
const SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x14; 32];
const SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x15; 64];
const ACCOUNT_ED25519_SEED: &[u8] = &[0x16; 32];
const ACCOUNT_ML_DSA_SEED: &[u8] = &[0x17; 32];
const ONE_TIME_DH_SECRET: &[u8] = &[0x18; 32];
const ONE_TIME_ML_KEM_SEED: &[u8] = &[0x19; 64];

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

fn spec(epoch: Uuid) -> FscpV2DeviceMaterialSpecV2 {
    FscpV2DeviceMaterialSpecV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(DEVICE),
        key_epoch_id: epoch,
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        one_time_pre_key_ids: vec![uuid(ONE_TIME_PRE_KEY)],
    }
}

fn import_into(
    store: &NativeV2Stores,
    user: Uuid,
    epoch: Uuid,
) -> Result<Arc<FscpV2DeviceMaterialV2>, NativeV2StoreError> {
    let one_time = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: uuid(ONE_TIME_PRE_KEY),
        dh_secret_key: ONE_TIME_DH_SECRET,
        ml_kem_seed: ONE_TIME_ML_KEM_SEED,
    }];
    store.import_device_material(FscpV2DeviceMaterialPartsV2 {
        user_uuid: user,
        device_uuid: uuid(DEVICE),
        key_epoch_id: epoch,
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        identity_dh_secret_key: IDENTITY_DH_SECRET,
        signing_ed25519_secret_key: SIGNING_ED25519_SEED,
        signing_ml_dsa_65_seed: SIGNING_ML_DSA_SEED,
        signed_pre_key_dh_secret_key: SIGNED_PRE_KEY_DH_SECRET,
        signed_pre_key_ml_kem_seed: SIGNED_PRE_KEY_ML_KEM_SEED,
        one_time_pre_keys: &one_time,
        account_identity_ed25519_secret_key: ACCOUNT_ED25519_SEED,
        account_identity_ml_dsa_65_seed: ACCOUNT_ML_DSA_SEED,
        preview_key: None,
    })
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").expect("write to string");
    }
    out
}

#[test]
fn ensure_is_idempotent_and_the_first_material_wins() {
    let stores = NativeV2Stores::new(USER).expect("store");
    assert!(!stores.has_device_material().expect("read"));
    assert!(stores.device_material().expect("read").is_none());

    let first = stores
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect("ensure");
    assert!(stores.has_device_material().expect("read"));
    assert_eq!(
        first.device_key_id(),
        device_key_id_v2(&uuid(USER), &uuid(DEVICE), &uuid(EPOCH))
    );

    let second = stores
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect("ensure again");
    assert!(
        Arc::ptr_eq(&first, &second),
        "ensure returns the stored instance"
    );
    assert_eq!(first.device_key_id(), second.device_key_id());
    assert_eq!(
        first.pending_device_bundle().expect("pending"),
        second.pending_device_bundle().expect("pending"),
        "no-overwrite: the stored material is never regenerated"
    );
    let stored = stores.device_material().expect("read").expect("material");
    assert!(Arc::ptr_eq(&first, &stored));

    // A later spec never replaces the first material (rotation clears before ensuring again).
    let later = stores
        .ensure_device_material(&spec(uuid(EPOCH_NEXT)))
        .expect("ensure with a later spec");
    assert!(Arc::ptr_eq(&first, &later));
    assert_eq!(later.key_epoch_id(), uuid(EPOCH));
}

#[test]
fn stored_material_bundles_pass_the_kernel_verifiers() {
    let stores = NativeV2Stores::new(USER).expect("store");
    let material = stores
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect("ensure");

    let pending =
        PendingDeviceBundleV2::verify(&material.pending_device_bundle().expect("pending bundle"))
            .expect("the kernel accepts the pending bundle");
    assert_eq!(pending.facts().device_key_id, material.device_key_id());
    assert_eq!(pending.facts().user_uuid, material.user_uuid());
    assert_eq!(pending.facts().device_uuid, material.device_uuid());
    assert_eq!(pending.facts().key_epoch_id, material.key_epoch_id());
    assert_eq!(pending.facts().one_time_pre_key_count, 1);

    let active = material.active_device_bundle().expect("active bundle");
    let verified =
        verify_active_device_bundle_v2(&active).expect("the kernel accepts the active bundle");
    assert_eq!(verified.device_key_id, material.device_key_id());
    assert_eq!(verified.user_uuid, material.user_uuid());
    assert_eq!(verified.key_epoch_id, material.key_epoch_id());
    assert_eq!(verified.one_time_pre_key_count, 1);
}

#[test]
fn stored_material_signs_and_the_hybrid_signature_verifies() {
    let stores = NativeV2Stores::new(USER).expect("store");
    let material = stores
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect("ensure");

    let public = material.signing_public_key();
    let signature = material
        .sign(b"fscp2 native store preimage")
        .expect("hybrid signature");
    verify_hybrid_signature_v2(
        &public.ed25519_public_key,
        &public.ml_dsa_65_public_key,
        b"fscp2 native store preimage",
        &signature.ed25519_signature,
        &signature.ml_dsa_65_signature,
    )
    .expect("the stored material's signature verifies");
}

#[test]
fn import_fills_an_empty_store_and_a_second_import_fails_closed() {
    let stores = NativeV2Stores::new(USER).expect("store");
    let imported = import_into(&stores, uuid(USER), uuid(EPOCH)).expect("import");
    assert_eq!(
        imported.device_key_id(),
        device_key_id_v2(&uuid(USER), &uuid(DEVICE), &uuid(EPOCH))
    );
    let stored = stores.device_material().expect("read").expect("material");
    assert!(
        Arc::ptr_eq(&imported, &stored),
        "the returned Arc is the stored instance"
    );
    let bundle = imported.pending_device_bundle().expect("pending bundle");
    PendingDeviceBundleV2::verify(&bundle).expect("the imported bundle verifies");
    verify_active_device_bundle_v2(&imported.active_device_bundle().expect("active bundle"))
        .expect("the imported active bundle verifies");

    let error =
        import_into(&stores, uuid(USER), uuid(EPOCH_NEXT)).expect_err("a second import must fail");
    assert!(matches!(error, NativeV2StoreError::MaterialExists));
    let kept = stores.device_material().expect("read").expect("material");
    assert!(
        Arc::ptr_eq(&imported, &kept),
        "a refused import leaves the stored material untouched"
    );
    assert_eq!(kept.key_epoch_id(), uuid(EPOCH));
    assert_eq!(
        kept.pending_device_bundle().expect("pending bundle"),
        bundle
    );
}

#[test]
fn clear_drops_the_material_and_the_next_ensure_regenerates() {
    let stores = NativeV2Stores::new(USER).expect("store");
    let first = stores
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect("ensure");
    let first_public = first.signing_ed25519_public_key();

    stores.clear_device_material().expect("clear");
    assert!(!stores.has_device_material().expect("read"));
    assert!(stores.device_material().expect("read").is_none());

    let second = stores
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect("ensure after clear");
    assert_eq!(
        second.device_key_id(),
        first.device_key_id(),
        "the id derives from user + device + epoch"
    );
    assert_ne!(
        second.signing_ed25519_public_key(),
        first_public,
        "the keys are regenerated, not retained"
    );

    stores.clear_device_material().expect("clear");
    let next = stores
        .ensure_device_material(&spec(uuid(EPOCH_NEXT)))
        .expect("ensure the next epoch");
    assert_ne!(
        next.device_key_id(),
        first.device_key_id(),
        "a new epoch yields a new deviceKeyId"
    );
}

#[test]
fn stores_of_different_owners_do_not_share_material() {
    let alice = NativeV2Stores::new(USER).expect("alice store");
    let bob = NativeV2Stores::new(OTHER_USER).expect("bob store");
    alice
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect("alice ensure");

    assert!(!bob.has_device_material().expect("read"));
    assert!(bob.device_material().expect("read").is_none());

    let error = bob
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect_err("a foreign owner must not generate into this store");
    assert!(matches!(error, NativeV2StoreError::ForeignOwner));
    let error = import_into(&bob, uuid(USER), uuid(EPOCH))
        .expect_err("a foreign import must not land in this store");
    assert!(matches!(error, NativeV2StoreError::ForeignOwner));
    assert!(!bob.has_device_material().expect("read"));
}

#[test]
fn store_debug_never_prints_key_material() {
    let stores = NativeV2Stores::new(USER).expect("store");
    let material = stores
        .ensure_device_material(&spec(uuid(EPOCH)))
        .expect("ensure");

    let debug = format!("{stores:?}");
    assert!(debug.contains(USER));
    assert!(debug.contains(&material.device_key_id().to_string()));

    let signing_public_key = material.signing_ed25519_public_key();
    assert!(
        !debug.contains(&encode_base64url_v2(&signing_public_key)),
        "the signing public key never reaches `Debug`: {debug}"
    );
    assert!(
        !debug.contains(&hex(&signing_public_key)),
        "the signing public key never reaches `Debug` as hex: {debug}"
    );
}
