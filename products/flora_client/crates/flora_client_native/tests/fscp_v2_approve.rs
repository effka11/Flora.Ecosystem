#![cfg(feature = "fcs2")]

//! Native §3.4 device approval (`NativeV2Stores::sign_device_approval`).
//!
//! The approving device is the store's imported material; the target keys are a second
//! deterministic material under the same owner and epoch, so `newDeviceKeyId` is the kernel's
//! UUIDv5 derivation. The success case rebuilds the exact §3.4 preimage, reconstructs a
//! `DeviceApproveRecordV2` from the returned halves and verifies both halves against the stored
//! material's public keys; the negatives cover what the kernel must refuse.

use flora_client_fscp::v2::{
    DeviceApproveApproverStatusV2, DeviceApproveHalvesV2, DeviceApproveRecordV2,
    encode_base64url_v2,
};
use flora_client_fscp::v2_material::{FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2};
use flora_client_native::{
    NativeV2DeviceApproval, NativeV2SessionError, NativeV2SignDeviceApproval, NativeV2Stores,
};
use fscp_client::v2::{DeviceApprovePayloadV2, DeviceApproveVerifierV2};
use uuid::Uuid;

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const APPROVING_DEVICE: &str = "11111111-1111-4111-8111-111111111112";
const KEY_EPOCH: &str = "11111111-1111-4111-8111-111111111113";
const APPROVING_SIGNED_PRE_KEY: &str = "11111111-1111-4111-8111-111111111114";
const SIBLING_EPOCH: &str = "11111111-1111-4111-8111-111111111115";

const NEW_DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const NEW_DEVICE_SIGNED_PRE_KEY: &str = "22222222-2222-4222-8222-222222222223";

const APPROVING_IDENTITY_DH: [u8; 32] = [0x21; 32];
const APPROVING_SIGNING_ED25519: [u8; 32] = [0x22; 32];
const APPROVING_SIGNING_ML_DSA: [u8; 32] = [0x23; 32];
const APPROVING_SIGNED_PRE_KEY_DH: [u8; 32] = [0x24; 32];
const APPROVING_SIGNED_PRE_KEY_ML_KEM: [u8; 64] = [0x25; 64];
const APPROVING_ACCOUNT_ED25519: [u8; 32] = [0x26; 32];
const APPROVING_ACCOUNT_ML_DSA: [u8; 32] = [0x27; 32];

const TARGET_IDENTITY_DH: [u8; 32] = [0x41; 32];
const TARGET_SIGNING_ED25519: [u8; 32] = [0x42; 32];
const TARGET_SIGNING_ML_DSA: [u8; 32] = [0x43; 32];
const TARGET_SIGNED_PRE_KEY_DH: [u8; 32] = [0x44; 32];
const TARGET_SIGNED_PRE_KEY_ML_KEM: [u8; 64] = [0x45; 64];
const TARGET_ACCOUNT_ED25519: [u8; 32] = [0x46; 32];
const TARGET_ACCOUNT_ML_DSA: [u8; 32] = [0x47; 32];

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

fn approving_parts() -> FscpV2DeviceMaterialPartsV2<'static> {
    FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(OWNER),
        device_uuid: uuid(APPROVING_DEVICE),
        key_epoch_id: uuid(KEY_EPOCH),
        signed_pre_key_id: uuid(APPROVING_SIGNED_PRE_KEY),
        identity_dh_secret_key: &APPROVING_IDENTITY_DH,
        signing_ed25519_secret_key: &APPROVING_SIGNING_ED25519,
        signing_ml_dsa_65_seed: &APPROVING_SIGNING_ML_DSA,
        signed_pre_key_dh_secret_key: &APPROVING_SIGNED_PRE_KEY_DH,
        signed_pre_key_ml_kem_seed: &APPROVING_SIGNED_PRE_KEY_ML_KEM,
        one_time_pre_keys: &[],
        account_identity_ed25519_secret_key: &APPROVING_ACCOUNT_ED25519,
        account_identity_ml_dsa_65_seed: &APPROVING_ACCOUNT_ML_DSA,
        preview_key: None,
    }
}

fn target_parts() -> FscpV2DeviceMaterialPartsV2<'static> {
    FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(OWNER),
        device_uuid: uuid(NEW_DEVICE),
        key_epoch_id: uuid(KEY_EPOCH),
        signed_pre_key_id: uuid(NEW_DEVICE_SIGNED_PRE_KEY),
        identity_dh_secret_key: &TARGET_IDENTITY_DH,
        signing_ed25519_secret_key: &TARGET_SIGNING_ED25519,
        signing_ml_dsa_65_seed: &TARGET_SIGNING_ML_DSA,
        signed_pre_key_dh_secret_key: &TARGET_SIGNED_PRE_KEY_DH,
        signed_pre_key_ml_kem_seed: &TARGET_SIGNED_PRE_KEY_ML_KEM,
        one_time_pre_keys: &[],
        account_identity_ed25519_secret_key: &TARGET_ACCOUNT_ED25519,
        account_identity_ml_dsa_65_seed: &TARGET_ACCOUNT_ML_DSA,
        preview_key: None,
    }
}

fn store_with_approving_material() -> NativeV2Stores {
    let store = NativeV2Stores::new(OWNER).expect("store");
    store
        .import_device_material(approving_parts())
        .expect("approving material");
    store
}

/// The target's public signing halves and kernel-derived `deviceKeyId`.
struct TargetKeys {
    ed25519_base64_url: String,
    ml_dsa65_base64_url: String,
    device_key_id: String,
}

fn target_keys() -> TargetKeys {
    let material = FscpV2DeviceMaterialV2::from_parts(target_parts()).expect("target material");
    TargetKeys {
        ed25519_base64_url: encode_base64url_v2(&material.signing_ed25519_public_key()),
        ml_dsa65_base64_url: encode_base64url_v2(&material.signing_ml_dsa_65_public_key()),
        device_key_id: material.device_key_id().to_string(),
    }
}

fn approval_input<'a>(
    target: &'a TargetKeys,
    approving_device_uuid: &'a str,
    approving_device_status: &'a str,
    key_epoch_id: &'a str,
    new_device_uuid: &'a str,
    new_device_key_id: &'a str,
) -> NativeV2SignDeviceApproval<'a> {
    NativeV2SignDeviceApproval {
        approving_device_uuid,
        approving_device_status,
        key_epoch_id,
        new_device_uuid,
        new_device_key_id,
        new_device_signing_ed25519_public_key_base64_url: &target.ed25519_base64_url,
        new_device_signing_ml_dsa65_public_key_base64_url: &target.ml_dsa65_base64_url,
    }
}

fn expect_malformed(
    result: Result<NativeV2DeviceApproval, NativeV2SessionError>,
    field: &'static str,
) {
    match result {
        Ok(_) => panic!("expected Malformed(\"{field}\"), got an approval"),
        Err(NativeV2SessionError::Malformed(value)) => assert_eq!(value, field),
        Err(other) => panic!("expected Malformed(\"{field}\"), got {other:?}"),
    }
}

#[test]
fn an_approval_signs_the_exact_preimage_with_both_stored_halves() {
    let store = store_with_approving_material();
    let approving = store
        .device_material()
        .expect("readable store")
        .expect("imported material");
    let target = target_keys();

    let approval = store
        .sign_device_approval(approval_input(
            &target,
            APPROVING_DEVICE,
            "active",
            KEY_EPOCH,
            NEW_DEVICE,
            &target.device_key_id,
        ))
        .expect("approval");
    assert_eq!(approval.approving_device_uuid, APPROVING_DEVICE);

    let payload = DeviceApprovePayloadV2 {
        user_uuid: uuid(OWNER),
        key_epoch_id: uuid(KEY_EPOCH),
        new_device_uuid: uuid(NEW_DEVICE),
        approving_device_uuid: uuid(APPROVING_DEVICE),
        new_device_key_id: uuid(&target.device_key_id),
        new_device_signing_ed25519_public_key_base64_url: target.ed25519_base64_url.clone(),
        new_device_signing_ml_dsa_65_public_key_base64_url: target.ml_dsa65_base64_url.clone(),
    };
    assert_eq!(
        payload.preimage(),
        format!(
            "flora.messaging.device-approve.v2 | {OWNER} | {KEY_EPOCH} | {NEW_DEVICE} | \
             {APPROVING_DEVICE} | {} | {} | {}",
            target.device_key_id, target.ed25519_base64_url, target.ml_dsa65_base64_url,
        )
    );

    let record = DeviceApproveRecordV2 {
        payload,
        signature: DeviceApproveHalvesV2 {
            ed25519_base64_url: approval.approval_signature_base64_url,
            ml_dsa65_base64_url: approval.approval_ml_dsa65_signature_base64_url,
        },
    };
    let verifier = DeviceApproveVerifierV2 {
        device_uuid: uuid(APPROVING_DEVICE),
        key_epoch_id: uuid(KEY_EPOCH),
        status: DeviceApproveApproverStatusV2::Active,
        signing_ed25519_public_key_base64_url: encode_base64url_v2(
            &approving.signing_ed25519_public_key(),
        ),
        signing_ml_dsa_65_public_key_base64_url: encode_base64url_v2(
            &approving.signing_ml_dsa_65_public_key(),
        ),
    };
    record
        .verify(&verifier)
        .expect("both halves verify against the stored material");
}

#[test]
fn a_pending_approving_device_is_refused() {
    let store = store_with_approving_material();
    let target = target_keys();
    let result = store.sign_device_approval(approval_input(
        &target,
        APPROVING_DEVICE,
        "pending",
        KEY_EPOCH,
        NEW_DEVICE,
        &target.device_key_id,
    ));
    expect_malformed(result, "deviceApprove");
}

#[test]
fn a_device_cannot_approve_itself() {
    let store = store_with_approving_material();
    let approving = store
        .device_material()
        .expect("readable store")
        .expect("imported material");
    let target = target_keys();
    let approving_key_id = approving.device_key_id().to_string();
    let result = store.sign_device_approval(approval_input(
        &target,
        APPROVING_DEVICE,
        "active",
        KEY_EPOCH,
        APPROVING_DEVICE,
        &approving_key_id,
    ));
    expect_malformed(result, "deviceApprove");
}

#[test]
fn an_epoch_other_than_the_stored_material_is_refused() {
    let store = store_with_approving_material();
    let target = target_keys();
    let result = store.sign_device_approval(approval_input(
        &target,
        APPROVING_DEVICE,
        "active",
        SIBLING_EPOCH,
        NEW_DEVICE,
        &target.device_key_id,
    ));
    expect_malformed(result, "keyEpochId");
}

#[test]
fn a_key_id_outside_the_uuidv5_derivation_is_refused() {
    let store = store_with_approving_material();
    let target = target_keys();
    let wrong_key_id = Uuid::nil().to_string();
    let result = store.sign_device_approval(approval_input(
        &target,
        APPROVING_DEVICE,
        "active",
        KEY_EPOCH,
        NEW_DEVICE,
        &wrong_key_id,
    ));
    expect_malformed(result, "deviceApprove");
}

#[test]
fn a_store_without_material_cannot_sign_an_approval() {
    let empty = NativeV2Stores::new(OWNER).expect("store");
    let target = target_keys();
    let error = match empty.sign_device_approval(approval_input(
        &target,
        APPROVING_DEVICE,
        "active",
        KEY_EPOCH,
        NEW_DEVICE,
        &target.device_key_id,
    )) {
        Ok(_) => panic!("a store without material must not sign an approval"),
        Err(error) => error,
    };
    assert!(
        matches!(error, NativeV2SessionError::MissingDeviceMaterial),
        "expected MissingDeviceMaterial, got {error:?}"
    );
}
