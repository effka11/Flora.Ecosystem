#![cfg(feature = "fcs2")]
//! Device approve v2 and D2D recovery source flow on the web facade
//! (`src/web/fscp_v2_facade.rs`), plus session metadata persistence inputs.
//!
//! The tests drive the closed camelCase request DTOs, real hybrid signatures and a real PQXDH
//! session, then open the built D2D envelope with the target device material to inspect the
//! epoch material and `conversationSessions` it carries.

use std::cell::Cell;
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    ActiveDeviceBundleV2, FscpV2SessionStore, FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus,
    SecureRandom, conversation_uuid_dm_v2, decode_base64url_strict_v2, encode_base64url_v2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
use flora_client_fscp::v2_bootstrap::{
    FscpV2AppliedBootstrapV2, FscpV2BootstrapVault, FscpV2PendingBootstrapV2,
};
use flora_client_fscp::v2_d2d::{D2dTargetExpectationV2, open_d2d_recovery_for_device_v2};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsV2,
};
use flora_client_fscp::v2_rotation::{BackupAccountIdentityKeysV2, FscpV2RotationEpochMaterialV2};
use flora_client_web::web::fscp_v2_facade::{
    WebV2ApproveDeviceRequest, WebV2D2dSendRequest, WebV2D2dTargetRequest,
};
use flora_client_web::web::{WebFscpV2FacadeError, WebFscpV2FacadeErrorCode, WebFscpV2Store};
use fscp_client::v2::{
    DeviceApproveApproverStatusV2, DeviceApproveError, DeviceApproveRecordContextV2,
    DeviceApproveRecordV2, DeviceApproveVerifierV2,
};
use fscp_crypto::CryptoError;
use fscp_crypto::v2::RootKey;
use serde_json::{Value, json};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Deterministic executor and entropy
// ---------------------------------------------------------------------------

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

struct CountingRandom {
    state: Cell<u64>,
}

impl CountingRandom {
    fn new(seed: u64) -> Self {
        Self {
            state: Cell::new(seed),
        }
    }
}

impl SecureRandom for CountingRandom {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        let mut state = self.state.get();
        for byte in dst {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *byte = (state >> 33) as u8;
        }
        self.state.set(state);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const SOURCE_DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const TARGET_DEVICE: &str = "33333333-3333-4333-8333-333333333333";
const EPOCH: &str = "55555555-5555-4555-8555-555555555555";
const OTHER_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const SOURCE_SIGNED_PRE_KEY: &str = "66666666-6666-4666-8666-666666666666";
const TARGET_SIGNED_PRE_KEY: &str = "77777777-7777-4777-8777-777777777777";
const TARGET_ONE_TIME_PRE_KEY: &str = "88888888-8888-4888-8888-888888888888";
const RECOVERY_REQUEST: &str = "99999999-9999-4999-8999-999999999999";
const BOOTSTRAP_IDEMPOTENCY: &str = "12345678-1234-4234-8234-123456789abc";
const CREATED_AT: &str = "2026-12-04T09:10:11.012Z";

const SOURCE_IDENTITY_DH_SECRET: &[u8] = &[0x21; 32];
const SOURCE_SIGNING_ED25519_SEED: &[u8] = &[0x22; 32];
const SOURCE_SIGNING_ML_DSA_SEED: &[u8] = &[0x23; 32];
const SOURCE_SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x24; 32];
const SOURCE_SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x25; 64];
const ACCOUNT_ED25519_SEED: &[u8] = &[0x26; 32];
const ACCOUNT_ML_DSA_SEED: &[u8] = &[0x27; 32];

const TARGET_IDENTITY_DH_SECRET: &[u8] = &[0x31; 32];
const TARGET_SIGNING_ED25519_SEED: &[u8] = &[0x32; 32];
const TARGET_SIGNING_ML_DSA_SEED: &[u8] = &[0x33; 32];
const TARGET_SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x34; 32];
const TARGET_SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x35; 64];
const TARGET_ONE_TIME_DH_SECRET: &[u8] = &[0x38; 32];
const TARGET_ONE_TIME_ML_KEM_SEED: &[u8] = &[0x39; 64];

const EPOCH_ROOT_KEY: [u8; 32] = [0x41; 32];
const EPOCH_IDENTITY_ED25519_PRIVATE: [u8; 32] = [0x42; 32];
const EPOCH_IDENTITY_ML_DSA_PRIVATE: [u8; 32] = [0x43; 32];
const EPOCH_IDENTITY_ED25519_PUBLIC: [u8; 32] = [0x44; 32];
const EPOCH_IDENTITY_ML_DSA_PUBLIC: [u8; 1952] = [0x45; 1952];

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

fn epoch_material(key_epoch_id: Uuid) -> FscpV2RotationEpochMaterialV2 {
    FscpV2RotationEpochMaterialV2::new(
        key_epoch_id,
        RootKey::from_bytes(EPOCH_ROOT_KEY),
        &BackupAccountIdentityKeysV2 {
            ed25519_private_key: &EPOCH_IDENTITY_ED25519_PRIVATE,
            ml_dsa65_private_key: &EPOCH_IDENTITY_ML_DSA_PRIVATE,
            ed25519_public_key: &EPOCH_IDENTITY_ED25519_PUBLIC,
            ml_dsa65_public_key: &EPOCH_IDENTITY_ML_DSA_PUBLIC,
        },
    )
    .expect("fixture epoch material")
}

fn apply_epoch(store: &mut WebFscpV2Store, key_epoch_id: Uuid) {
    let pending = FscpV2PendingBootstrapV2 {
        new_key_epoch_id: key_epoch_id,
        idempotency_key: uuid(BOOTSTRAP_IDEMPOTENCY),
        body: json!({}),
        new_device: FscpV2StoredDeviceRecord {
            device_uuid: uuid(SOURCE_DEVICE),
            key_epoch_id,
            status: FscpV2StoredDeviceStatus::Active,
            bundle: json!({"version": 2}),
        },
        epoch_material: epoch_material(key_epoch_id),
        revision_pin: BackupRevisionPinV2::initial(key_epoch_id, 1, 0, 1),
        backup_watermark: BackupWatermarkV2::empty(key_epoch_id),
    };
    let applied = FscpV2AppliedBootstrapV2 {
        new_device: pending.new_device.clone(),
        revision_pin: pending.revision_pin,
        backup_watermark: pending.backup_watermark,
    };
    block_on(store.put_pending_bootstrap(OWNER, &pending)).expect("put pending bootstrap");
    block_on(store.apply_bootstrap(OWNER, &applied)).expect("apply bootstrap");
}

fn source_store(apply_epoch_material: bool) -> WebFscpV2Store {
    let mut store = WebFscpV2Store::new(OWNER).expect("source store");
    if apply_epoch_material {
        apply_epoch(&mut store, uuid(EPOCH));
    }
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: uuid(OWNER),
            device_uuid: uuid(SOURCE_DEVICE),
            key_epoch_id: uuid(EPOCH),
            signed_pre_key_id: uuid(SOURCE_SIGNED_PRE_KEY),
            identity_dh_secret_key: SOURCE_IDENTITY_DH_SECRET,
            signing_ed25519_secret_key: SOURCE_SIGNING_ED25519_SEED,
            signing_ml_dsa_65_seed: SOURCE_SIGNING_ML_DSA_SEED,
            signed_pre_key_dh_secret_key: SOURCE_SIGNED_PRE_KEY_DH_SECRET,
            signed_pre_key_ml_kem_seed: SOURCE_SIGNED_PRE_KEY_ML_KEM_SEED,
            one_time_pre_keys: &[],
            account_identity_ed25519_secret_key: ACCOUNT_ED25519_SEED,
            account_identity_ml_dsa_65_seed: ACCOUNT_ML_DSA_SEED,
            preview_key: None,
        })
        .expect("source material");
    store
}

fn target_store() -> WebFscpV2Store {
    let store = WebFscpV2Store::new(OWNER).expect("target store");
    let one_time_pre_keys = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: uuid(TARGET_ONE_TIME_PRE_KEY),
        dh_secret_key: TARGET_ONE_TIME_DH_SECRET,
        ml_kem_seed: TARGET_ONE_TIME_ML_KEM_SEED,
    }];
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: uuid(OWNER),
            device_uuid: uuid(TARGET_DEVICE),
            key_epoch_id: uuid(EPOCH),
            signed_pre_key_id: uuid(TARGET_SIGNED_PRE_KEY),
            identity_dh_secret_key: TARGET_IDENTITY_DH_SECRET,
            signing_ed25519_secret_key: TARGET_SIGNING_ED25519_SEED,
            signing_ml_dsa_65_seed: TARGET_SIGNING_ML_DSA_SEED,
            signed_pre_key_dh_secret_key: TARGET_SIGNED_PRE_KEY_DH_SECRET,
            signed_pre_key_ml_kem_seed: TARGET_SIGNED_PRE_KEY_ML_KEM_SEED,
            one_time_pre_keys: &one_time_pre_keys,
            account_identity_ed25519_secret_key: ACCOUNT_ED25519_SEED,
            account_identity_ml_dsa_65_seed: ACCOUNT_ML_DSA_SEED,
            preview_key: None,
        })
        .expect("target material");
    store
}

fn material_of(store: &WebFscpV2Store) -> Rc<FscpV2DeviceMaterialV2> {
    store
        .device_material()
        .expect("material read")
        .expect("material stored")
}

fn active_bundle(store: &WebFscpV2Store) -> Value {
    material_of(store)
        .active_device_bundle()
        .expect("active bundle")
}

fn approve_request_json(target: &FscpV2DeviceMaterialV2, approver_status: &str) -> Value {
    json!({
        "userUuid": OWNER,
        "keyEpochId": EPOCH,
        "approverStatus": approver_status,
        "newDeviceUuid": TARGET_DEVICE,
        "newDeviceKeyId": target.device_key_id().to_string(),
        "newDeviceSigningEd25519PublicKeyBase64Url":
            encode_base64url_v2(&target.signing_ed25519_public_key()),
        "newDeviceSigningMlDsa65PublicKeyBase64Url":
            encode_base64url_v2(&target.signing_ml_dsa_65_public_key()),
    })
}

fn server_approve_record(record: &DeviceApproveRecordV2) -> Value {
    let mut value = record.to_request_json_v2();
    value["approvedAt"] = json!(CREATED_AT);
    value
}

fn target_request_json(
    target: &FscpV2DeviceMaterialV2,
    target_bundle: Value,
    target_status: &str,
    approve_record: Option<Value>,
    approver_bundle: Option<Value>,
    approver_status: Option<&str>,
) -> Value {
    json!({
        "userUuid": OWNER,
        "keyEpochId": EPOCH,
        "targetDeviceUuid": TARGET_DEVICE,
        "targetDeviceKeyId": target.device_key_id().to_string(),
        "targetBundle": target_bundle,
        "targetStatus": target_status,
        "approveRecord": approve_record,
        "approverBundle": approver_bundle,
        "approverStatus": approver_status,
    })
}

// ---------------------------------------------------------------------------
// Approve v2
// ---------------------------------------------------------------------------

#[test]
fn approve_device_builds_and_verifies_the_exact_six_field_record() {
    let source = source_store(false);
    let target = target_store();
    let target_material = material_of(&target);

    let request_json = approve_request_json(&target_material, "active");
    let request = WebV2ApproveDeviceRequest::from_json(&request_json).expect("approve request");
    let record = source.approve_device(&request).expect("approve record");
    let body = record.to_request_json_v2();
    let object = body.as_object().expect("record object");
    assert_eq!(object.len(), 6);
    assert_eq!(object["approvingDeviceUuid"], json!(SOURCE_DEVICE));
    assert_eq!(
        object["newDeviceKeyId"],
        json!(target_material.device_key_id().to_string())
    );
    assert_eq!(
        object["newDeviceSigningEd25519PublicKeyBase64Url"],
        json!(encode_base64url_v2(
            &target_material.signing_ed25519_public_key()
        ))
    );
    assert_eq!(
        object["newDeviceSigningMlDsa65PublicKeyBase64Url"],
        json!(encode_base64url_v2(
            &target_material.signing_ml_dsa_65_public_key()
        ))
    );
    assert!(
        object["approvalSignatureBase64Url"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
    );
    assert!(
        object["approvalMlDsa65SignatureBase64Url"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
    );

    // The kernel verifies both halves against the approving device's active binding.
    let server = server_approve_record(&record);
    let parsed = DeviceApproveRecordV2::from_server_json_v2(
        &server,
        &DeviceApproveRecordContextV2 {
            user_uuid: uuid(OWNER),
            key_epoch_id: uuid(EPOCH),
            new_device_uuid: uuid(TARGET_DEVICE),
        },
    )
    .expect("server record parse");
    let source_material = material_of(&source);
    parsed
        .verify(&DeviceApproveVerifierV2 {
            device_uuid: source_material.device_uuid(),
            key_epoch_id: uuid(EPOCH),
            status: DeviceApproveApproverStatusV2::Active,
            signing_ed25519_public_key_base64_url: encode_base64url_v2(
                &source_material.signing_ed25519_public_key(),
            ),
            signing_ml_dsa_65_public_key_base64_url: encode_base64url_v2(
                &source_material.signing_ml_dsa_65_public_key(),
            ),
        })
        .expect("approve verifies");
}

#[test]
fn approve_device_denies_inactive_self_and_mismatched_requests() {
    let source = source_store(false);
    let target = target_store();
    let target_material = material_of(&target);

    for status in ["pending", "revoked"] {
        let request =
            WebV2ApproveDeviceRequest::from_json(&approve_request_json(&target_material, status))
                .expect("request");
        let error = source
            .approve_device(&request)
            .expect_err("inactive approver");
        assert!(
            matches!(
                error,
                WebFscpV2FacadeError::Approve(DeviceApproveError::ApproverNotActive)
            ),
            "{error}"
        );
        assert_eq!(error.code(), WebFscpV2FacadeErrorCode::Approve);
    }

    let source_material = material_of(&source);
    let mut self_approve = approve_request_json(&target_material, "active");
    self_approve["newDeviceUuid"] = json!(SOURCE_DEVICE);
    self_approve["newDeviceKeyId"] = json!(source_material.device_key_id().to_string());
    self_approve["newDeviceSigningEd25519PublicKeyBase64Url"] = json!(encode_base64url_v2(
        &source_material.signing_ed25519_public_key()
    ));
    self_approve["newDeviceSigningMlDsa65PublicKeyBase64Url"] = json!(encode_base64url_v2(
        &source_material.signing_ml_dsa_65_public_key()
    ));
    let request = WebV2ApproveDeviceRequest::from_json(&self_approve).expect("self approve");
    let error = source
        .approve_device(&request)
        .expect_err("self approval denied");
    assert!(
        matches!(
            error,
            WebFscpV2FacadeError::Approve(DeviceApproveError::ApproverIsTarget)
        ),
        "{error}"
    );
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::Approve);

    let mut wrong_key_id = approve_request_json(&target_material, "active");
    wrong_key_id["newDeviceKeyId"] = json!(uuid(OTHER_EPOCH).to_string());
    let request = WebV2ApproveDeviceRequest::from_json(&wrong_key_id).expect("wrong key id");
    let error = source
        .approve_device(&request)
        .expect_err("key id mismatch");
    assert!(
        matches!(
            error,
            WebFscpV2FacadeError::Approve(DeviceApproveError::KeyIdDerivation)
        ),
        "{error}"
    );

    let mut wrong_epoch = approve_request_json(&target_material, "active");
    wrong_epoch["keyEpochId"] = json!(OTHER_EPOCH);
    let request = WebV2ApproveDeviceRequest::from_json(&wrong_epoch).expect("wrong epoch");
    let error = source.approve_device(&request).expect_err("epoch mismatch");
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::Approve);

    let mut wrong_user = approve_request_json(&target_material, "active");
    wrong_user["userUuid"] = json!(uuid(OTHER_EPOCH).to_string());
    let request = WebV2ApproveDeviceRequest::from_json(&wrong_user).expect("wrong user");
    let error = source.approve_device(&request).expect_err("user mismatch");
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::Approve);

    let empty = WebFscpV2Store::new(OWNER).expect("empty store");
    let request =
        WebV2ApproveDeviceRequest::from_json(&approve_request_json(&target_material, "active"))
            .expect("request");
    let error = empty
        .approve_device(&request)
        .expect_err("missing material");
    assert_eq!(
        error.code(),
        WebFscpV2FacadeErrorCode::MissingDeviceMaterial
    );

    let mut unknown_field = approve_request_json(&target_material, "active");
    unknown_field["extra"] = json!(true);
    assert!(matches!(
        WebV2ApproveDeviceRequest::from_json(&unknown_field),
        Err(WebFscpV2FacadeError::Malformed("approve_device_request"))
    ));
    let mut bad_status = approve_request_json(&target_material, "active");
    bad_status["approverStatus"] = json!("bogus");
    assert!(matches!(
        WebV2ApproveDeviceRequest::from_json(&bad_status),
        Err(WebFscpV2FacadeError::Malformed("approverStatus"))
    ));
}

// ---------------------------------------------------------------------------
// Prepare D2D target
// ---------------------------------------------------------------------------

#[test]
fn prepare_d2d_target_returns_the_verified_fingerprint() {
    let source = source_store(false);
    let target = target_store();
    let target_material = material_of(&target);
    let request_json = target_request_json(
        &target_material,
        active_bundle(&target),
        "active",
        None,
        None,
        None,
    );
    let request = WebV2D2dTargetRequest::from_json(&request_json).expect("target request");
    let fingerprint = block_on(source.prepare_d2d_target(&request)).expect("fingerprint");
    assert_eq!(fingerprint.device_uuid, uuid(TARGET_DEVICE));
    assert_eq!(fingerprint.device_key_id, target_material.device_key_id());
    assert_eq!(fingerprint.fingerprint_hex.len(), 64);
    assert!(
        fingerprint
            .fingerprint_hex
            .chars()
            .all(|character| character.is_ascii_digit() || character.is_ascii_lowercase())
    );
    let response = fingerprint.to_json();
    assert_eq!(response.as_object().expect("response object").len(), 3);
    assert_eq!(response["deviceUuid"], json!(TARGET_DEVICE));
    assert_eq!(
        response["deviceKeyId"],
        json!(target_material.device_key_id().to_string())
    );
    assert_eq!(
        response["fingerprintHex"],
        json!(fingerprint.fingerprint_hex)
    );
    assert_eq!(
        block_on(source.prepare_d2d_target(&request)).expect("deterministic"),
        fingerprint
    );
}

#[test]
fn prepare_d2d_target_anchors_a_pending_target_with_an_active_approver() {
    let source = source_store(false);
    let target = target_store();
    let target_material = material_of(&target);
    let pending_bundle = target_material
        .pending_device_bundle()
        .expect("pending bundle");

    let approve_request =
        WebV2ApproveDeviceRequest::from_json(&approve_request_json(&target_material, "active"))
            .expect("approve request");
    let approve_record = server_approve_record(
        &source
            .approve_device(&approve_request)
            .expect("approve record"),
    );
    let request = WebV2D2dTargetRequest::from_json(&target_request_json(
        &target_material,
        pending_bundle,
        "pending",
        Some(approve_record),
        Some(active_bundle(&source)),
        Some("active"),
    ))
    .expect("pending target request");
    let fingerprint = block_on(source.prepare_d2d_target(&request)).expect("pending fingerprint");
    assert_eq!(fingerprint.device_uuid, uuid(TARGET_DEVICE));
    assert_eq!(fingerprint.device_key_id, target_material.device_key_id());
}

#[test]
fn prepare_d2d_target_refuses_missing_approval_mismatch_and_bad_static_inputs() {
    let source = source_store(false);
    let target = target_store();
    let target_material = material_of(&target);
    let pending_bundle = target_material
        .pending_device_bundle()
        .expect("pending bundle");

    let unapproved = WebV2D2dTargetRequest::from_json(&target_request_json(
        &target_material,
        pending_bundle.clone(),
        "pending",
        None,
        None,
        None,
    ))
    .expect("unapproved request");
    let error = block_on(source.prepare_d2d_target(&unapproved)).expect_err("approval required");
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::D2d);
    assert!(error.to_string().contains("approve record"), "{error}");

    let mut mismatched_json = target_request_json(
        &target_material,
        active_bundle(&target),
        "active",
        None,
        None,
        None,
    );
    mismatched_json["targetDeviceKeyId"] = json!(uuid(OTHER_EPOCH).to_string());
    let mismatched =
        WebV2D2dTargetRequest::from_json(&mismatched_json).expect("mismatched request");
    let error = block_on(source.prepare_d2d_target(&mismatched)).expect_err("key mismatch");
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::D2d);

    let approver_without_status = WebV2D2dTargetRequest::from_json(&target_request_json(
        &target_material,
        pending_bundle,
        "pending",
        None,
        Some(active_bundle(&source)),
        None,
    ))
    .expect("approver without status");
    let error = block_on(source.prepare_d2d_target(&approver_without_status))
        .expect_err("approverStatus malformed");
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::D2d);

    let mut wrong_epoch_json = target_request_json(
        &target_material,
        active_bundle(&target),
        "active",
        None,
        None,
        None,
    );
    wrong_epoch_json["keyEpochId"] = json!(OTHER_EPOCH);
    let wrong_epoch =
        WebV2D2dTargetRequest::from_json(&wrong_epoch_json).expect("wrong epoch request");
    let error = block_on(source.prepare_d2d_target(&wrong_epoch)).expect_err("epoch mismatch");
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::D2d);

    let mut unknown_field = target_request_json(
        &target_material,
        active_bundle(&target),
        "active",
        None,
        None,
        None,
    );
    unknown_field["extra"] = json!(true);
    assert!(matches!(
        WebV2D2dTargetRequest::from_json(&unknown_field),
        Err(WebFscpV2FacadeError::Malformed("d2d_target_request"))
    ));
}

// ---------------------------------------------------------------------------
// Send D2D recovery
// ---------------------------------------------------------------------------

fn establish_source_session_with_metadata(
    source: &WebFscpV2Store,
    target: &WebFscpV2Store,
) -> String {
    let bundle = active_bundle(target);
    let mut rng = CountingRandom::new(0x5eed_a001);
    let established = block_on(source.establish_outbound_session_with_rng(
        &mut rng,
        &bundle,
        Some(TARGET_ONE_TIME_PRE_KEY),
    ))
    .expect("outbound session");
    established["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_owned()
}

fn establish_metadata_less_session(source: &WebFscpV2Store, target: &WebFscpV2Store) -> String {
    let source_material = material_of(source);
    let recipient =
        ActiveDeviceBundleV2::verify(&active_bundle(target)).expect("verified target bundle");
    let mut store: &WebFscpV2Store = source;
    let mut rng = CountingRandom::new(0x5eed_b002);
    let established = block_on(source_material.establish_outbound_session(
        &mut store,
        &mut rng,
        OWNER,
        &recipient,
        Some(TARGET_ONE_TIME_PRE_KEY),
    ))
    .expect("metadata-less session");
    established.session_id
}

fn send_request_json(
    target: &FscpV2DeviceMaterialV2,
    target_bundle: Value,
    fingerprint_hex: &str,
) -> Value {
    let mut request = target_request_json(target, target_bundle, "active", None, None, None);
    let object = request.as_object_mut().expect("request object");
    object.insert("recoveryRequestId".to_owned(), json!(RECOVERY_REQUEST));
    object.insert("confirmationHex".to_owned(), json!(fingerprint_hex));
    object.insert(
        "trustedDeviceApprovalToken".to_owned(),
        json!("approval-token"),
    );
    request
}

fn open_sent_envelope(
    source: &WebFscpV2Store,
    target: &WebFscpV2Store,
    envelope: &Value,
) -> flora_client_fscp::v2_d2d::OpenedD2dRecoveryV2 {
    let expectation = D2dTargetExpectationV2 {
        user_uuid: uuid(OWNER),
        device_uuid: uuid(TARGET_DEVICE),
        device_key_id: material_of(target).device_key_id(),
        recovery_request_id: uuid(RECOVERY_REQUEST),
        source_device_uuid: uuid(SOURCE_DEVICE),
        expires_at_unix_seconds: 2_000_000_000,
        now_unix_seconds: 1_000_000_000,
    };
    let target_material = material_of(target);
    open_d2d_recovery_for_device_v2(
        envelope,
        &expectation,
        &active_bundle(source),
        target_material.as_ref(),
    )
    .expect("open envelope with target material")
}

#[test]
fn send_d2d_recovery_builds_the_envelope_with_session_metadata_only_for_annotated_sessions() {
    let source = source_store(true);
    let target = target_store();
    let target_material = material_of(&target);
    let session_with_metadata = establish_source_session_with_metadata(&source, &target);
    let metadata_less_session = establish_metadata_less_session(&source, &target);
    assert_ne!(session_with_metadata, metadata_less_session);
    assert!(
        block_on(source.get_session(OWNER, &session_with_metadata))
            .expect("session read")
            .is_some()
    );
    assert!(
        block_on(source.get_session(OWNER, &metadata_less_session))
            .expect("session read")
            .is_some()
    );

    let target_bundle = active_bundle(&target);
    let target_request = WebV2D2dTargetRequest::from_json(&target_request_json(
        &target_material,
        target_bundle.clone(),
        "active",
        None,
        None,
        None,
    ))
    .expect("target request");
    let fingerprint = block_on(source.prepare_d2d_target(&target_request)).expect("fingerprint");
    let send_request = WebV2D2dSendRequest::from_json(&send_request_json(
        &target_material,
        target_bundle,
        &fingerprint.fingerprint_hex,
    ))
    .expect("send request");
    let mut rng = CountingRandom::new(0x5eed_c003);
    let envelope = block_on(source.send_d2d_recovery_with_rng(&mut rng, &send_request))
        .expect("send d2d recovery");

    let object = envelope.as_object().expect("envelope object");
    assert_eq!(object["version"], json!(2));
    assert_eq!(object["recoveryRequestId"], json!(RECOVERY_REQUEST));
    assert_eq!(object["userUuid"], json!(OWNER));
    assert_eq!(object["sourceDeviceUuid"], json!(SOURCE_DEVICE));
    assert_eq!(object["targetDeviceUuid"], json!(TARGET_DEVICE));
    assert_eq!(
        object["targetDeviceKeyId"],
        json!(target_material.device_key_id().to_string())
    );
    assert_eq!(object["transferredKeyEpochIds"], json!([EPOCH]));
    assert_eq!(object["subsetKeyEpochIds"], json!([EPOCH]));
    assert_eq!(object["subsetIndex"], json!(0));
    assert_eq!(object["subsetCount"], json!(1));
    assert_eq!(object["aead"]["name"], json!("xchacha20-poly1305"));
    assert_eq!(
        decode_base64url_strict_v2(object["saltBase64Url"].as_str().expect("salt"))
            .expect("salt b64")
            .len(),
        32
    );
    assert_eq!(
        decode_base64url_strict_v2(object["aead"]["nonceBase64Url"].as_str().expect("nonce"))
            .expect("nonce b64")
            .len(),
        24
    );
    assert_eq!(
        decode_base64url_strict_v2(
            object["ephemeralPublicKeyBase64Url"]
                .as_str()
                .expect("ephemeral")
        )
        .expect("ephemeral b64")
        .len(),
        32
    );
    assert!(
        object["sourceDeviceSignature"]["ed25519Base64Url"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert!(
        object["sourceDeviceSignature"]["mlDsa65Base64Url"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );

    // No private epoch or signing half reaches the public envelope JSON.
    let serialized = envelope.to_string();
    assert!(!serialized.contains("PrivateKeyBase64Url"));
    for secret in [
        SOURCE_SIGNING_ED25519_SEED,
        SOURCE_SIGNING_ML_DSA_SEED,
        &EPOCH_IDENTITY_ED25519_PRIVATE,
        &EPOCH_IDENTITY_ML_DSA_PRIVATE,
        &EPOCH_ROOT_KEY,
    ] {
        assert!(!serialized.contains(&encode_base64url_v2(secret)));
    }

    let opened = open_sent_envelope(&source, &target, &envelope);
    let epochs = opened.epochs();
    assert_eq!(epochs.len(), 1);
    let epoch = &epochs[0];
    assert_eq!(epoch.key_epoch_id, uuid(EPOCH));
    assert_eq!(epoch.root_key.as_bytes(), &EPOCH_ROOT_KEY);
    assert_eq!(epoch.ed25519_private_key(), EPOCH_IDENTITY_ED25519_PRIVATE);
    assert_eq!(epoch.ml_dsa_65_private_key(), EPOCH_IDENTITY_ML_DSA_PRIVATE);
    assert_eq!(epoch.ed25519_public_key, EPOCH_IDENTITY_ED25519_PUBLIC);
    assert_eq!(epoch.ml_dsa_65_public_key, EPOCH_IDENTITY_ML_DSA_PUBLIC);

    let sessions = epoch.conversation_sessions();
    assert_eq!(
        sessions.len(),
        1,
        "the metadata-less session must be skipped"
    );
    let session = sessions[0].as_object().expect("session object");
    assert_eq!(session["ownDeviceUuid"], json!(SOURCE_DEVICE));
    assert_eq!(
        session["conversationUuid"],
        json!(conversation_uuid_dm_v2(&uuid(OWNER), &uuid(OWNER)).to_string())
    );
    assert_eq!(session["peerUserUuid"], json!(OWNER));
    assert_eq!(session["peerDeviceUuid"], json!(TARGET_DEVICE));
    assert_eq!(
        session["sessionIdBase64Url"],
        json!(session_with_metadata.as_str())
    );
    assert_ne!(
        session["sessionIdBase64Url"],
        json!(metadata_less_session.as_str())
    );
    assert!(
        session["ratchetStateBase64Url"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
}

#[test]
fn send_d2d_recovery_refuses_missing_confirmation_and_missing_epoch_material() {
    let source = source_store(true);
    let target = target_store();
    let target_material = material_of(&target);
    let target_bundle = active_bundle(&target);
    let target_request = WebV2D2dTargetRequest::from_json(&target_request_json(
        &target_material,
        target_bundle.clone(),
        "active",
        None,
        None,
        None,
    ))
    .expect("target request");
    let fingerprint = block_on(source.prepare_d2d_target(&target_request)).expect("fingerprint");

    let mut refused_json =
        send_request_json(&target_material, target_bundle.clone(), &"0".repeat(64));
    refused_json["confirmationHex"] = json!("00".repeat(32));
    assert_ne!(
        refused_json["confirmationHex"],
        json!(fingerprint.fingerprint_hex)
    );
    let refused = WebV2D2dSendRequest::from_json(&refused_json).expect("send request");
    let mut rng = CountingRandom::new(0x5eed_d004);
    let error = block_on(source.send_d2d_recovery_with_rng(&mut rng, &refused))
        .expect_err("wrong confirmation");
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::D2d);
    assert!(error.to_string().contains("fingerprint"), "{error}");

    let mut missing_confirmation = send_request_json(
        &target_material,
        target_bundle.clone(),
        &fingerprint.fingerprint_hex,
    );
    missing_confirmation
        .as_object_mut()
        .expect("object")
        .remove("confirmationHex");
    assert!(matches!(
        WebV2D2dSendRequest::from_json(&missing_confirmation),
        Err(WebFscpV2FacadeError::Malformed("confirmationHex"))
    ));

    // The source material matches the request epoch, but no applied epoch material is stored.
    let without_epoch = source_store(false);
    let fingerprint =
        block_on(without_epoch.prepare_d2d_target(&target_request)).expect("target still resolves");
    let request = WebV2D2dSendRequest::from_json(&send_request_json(
        &target_material,
        target_bundle,
        &fingerprint.fingerprint_hex,
    ))
    .expect("send request");
    let mut rng = CountingRandom::new(0x5eed_e005);
    let error = block_on(without_epoch.send_d2d_recovery_with_rng(&mut rng, &request))
        .expect_err("missing epoch material");
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::D2d);
    assert!(error.to_string().contains("epoch material"), "{error}");
}
