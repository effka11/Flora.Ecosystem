//! Device enrollment kernel (`src/devices.rs`) against a scriptable `FscpDeviceApi` fake.
//!
//! Every server call is captured, so the tests assert both the request shape and the Ed25519
//! approve signature over the server's canonical line. `block_on` is the same hand-written executor
//! the rest of this crate's tests use; each fake future completes on its first poll.

use std::cell::RefCell;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    FscpDeviceApi, FscpDeviceConversion, FscpDeviceError, FscpEnrollmentState, Rng, TransportError,
    approve_pending_device, convert_legacy_device_identity, ensure_registered_device, list_devices,
    register_pending_device,
};
use fscp_client::FscpLocalMaterial;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{Ed25519Keypair, Ed25519PublicKey, Ed25519Signature, verify_detached};
use serde_json::{Value, json};

// ---------------------------------------------------------------------------
// Deterministic executor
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

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const OWNER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const APPROVER: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const NEW_DEVICE: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";

fn identity(seed: u8, device: Option<&str>) -> FscpLocalMaterial {
    let signing = Ed25519Keypair::from_seed(&[seed; 32]);
    FscpLocalMaterial::new(
        [seed; 32],
        *signing.secret_key_bytes(),
        device.map(str::to_owned),
    )
}

/// Deterministic entropy for the device-keypair generation.
struct CounterRng(u64);

impl Rng for CounterRng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        self.0
            .wrapping_mul(6_364_136_223_846_793_005)
            .rotate_left(17)
    }
}

// ---------------------------------------------------------------------------
// Fake server
// ---------------------------------------------------------------------------

#[derive(Default)]
struct FakeDeviceApi {
    pending: RefCell<Option<Value>>,
    lists: RefCell<Vec<Value>>,
    approve: RefCell<Option<Value>>,
    migrate: RefCell<Option<Value>>,
    pending_calls: RefCell<Vec<(String, Value)>>,
    list_calls: RefCell<Vec<String>>,
    approve_calls: RefCell<Vec<(String, String, Value)>>,
    migrate_calls: RefCell<Vec<(String, Value)>>,
}

impl FakeDeviceApi {
    fn with_pending(value: Value) -> Self {
        let api = Self::default();
        *api.pending.borrow_mut() = Some(value);
        api
    }

    fn with_list(value: Value) -> Self {
        let api = Self::default();
        api.lists.borrow_mut().push(value);
        api
    }

    fn with_approve(value: Value) -> Self {
        let api = Self::default();
        *api.approve.borrow_mut() = Some(value);
        api
    }
}

impl FscpDeviceApi for FakeDeviceApi {
    async fn migrate_legacy_device(
        &self,
        key_epoch_id: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        self.migrate_calls
            .borrow_mut()
            .push((key_epoch_id.to_string(), payload.clone()));
        self.migrate.borrow().clone().ok_or(TransportError::Network)
    }

    async fn add_pending_device(
        &self,
        key_epoch_id: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        self.pending_calls
            .borrow_mut()
            .push((key_epoch_id.to_string(), payload.clone()));
        self.pending.borrow().clone().ok_or(TransportError::Network)
    }

    async fn list_devices(&self, key_epoch_id: &str) -> Result<Value, TransportError> {
        self.list_calls.borrow_mut().push(key_epoch_id.to_string());
        let mut lists = self.lists.borrow_mut();
        if lists.is_empty() {
            return Err(TransportError::Network);
        }
        Ok(lists.remove(0))
    }

    async fn approve_device(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        self.approve_calls.borrow_mut().push((
            key_epoch_id.to_string(),
            device_uuid.to_string(),
            payload.clone(),
        ));
        self.approve.borrow().clone().ok_or(TransportError::Network)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn pending_registration_publishes_the_local_public_keys() {
    let material = identity(1, None);
    let api = FakeDeviceApi::with_pending(json!({ "deviceUuid": NEW_DEVICE }));
    let pending = block_on(register_pending_device(&api, &material, EPOCH, "Shell"))
        .expect("pending registration");

    assert_eq!(pending.device_uuid, NEW_DEVICE);
    let calls = api.pending_calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, EPOCH);
    let signing =
        Ed25519Keypair::from_secret_key_bytes(material.signing_private_key()).expect("signing key");
    assert_eq!(
        calls[0].1["signingPublicKeyBase64Url"],
        base64url::encode(signing.public_key().as_bytes())
    );
    assert_eq!(
        calls[0].1["agreementPublicKeyBase64Url"],
        flora_client_fscp::agreement_public_key_base64_url(&material)
    );
    assert_eq!(calls[0].1["displayName"], "Shell");
}

#[test]
fn approve_signs_the_server_canonical_line() {
    let material = identity(2, Some(APPROVER));
    let api = FakeDeviceApi::with_approve(json!({
        "deviceUuid": NEW_DEVICE,
        "trustedDeviceApprovalToken": "approval-token",
        "trustedDeviceApprovalTokenExpiresAt": "2026-11-26T11:00:00Z"
    }));
    let approval = block_on(approve_pending_device(
        &api, &material, OWNER, EPOCH, NEW_DEVICE,
    ))
    .expect("approve");

    assert_eq!(approval.device_uuid, NEW_DEVICE);
    assert_eq!(
        approval.trusted_device_approval_token.as_deref(),
        Some("approval-token")
    );
    let calls = api.approve_calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, EPOCH);
    assert_eq!(calls[0].1, NEW_DEVICE);
    assert_eq!(calls[0].2["approvingDeviceUuid"], APPROVER);

    let canonical = format!(
        "flora.messaging.device-approve.v1 | {OWNER} | {EPOCH} | {NEW_DEVICE} | {APPROVER}"
    );
    let signature = calls[0].2["approvalSignatureBase64Url"]
        .as_str()
        .expect("signature");
    let signature = Ed25519Signature::from_slice(&base64url::decode(signature).expect("decode"))
        .expect("signature shape");
    let public =
        Ed25519PublicKey::from_slice(&material.signing_private_key()[32..]).expect("public key");
    verify_detached(&public, canonical.as_bytes(), &signature).expect("signature verifies");
}

#[test]
fn an_unregistered_device_cannot_approve_and_never_calls_the_server() {
    let material = identity(3, None);
    let api = FakeDeviceApi::with_approve(json!({ "deviceUuid": NEW_DEVICE }));
    let error = block_on(approve_pending_device(
        &api, &material, OWNER, EPOCH, NEW_DEVICE,
    ))
    .expect_err("unregistered");
    assert!(matches!(error, FscpDeviceError::NotRegistered));
    assert!(api.approve_calls.borrow().is_empty());
}

#[test]
fn the_device_list_maps_statuses_and_rejects_incomplete_rows() {
    let api = FakeDeviceApi::with_list(json!([
        {
            "deviceUuid": APPROVER,
            "keyEpochId": EPOCH,
            "displayName": "Old phone",
            "signingPublicKeyBase64Url": "s",
            "agreementPublicKeyBase64Url": "a",
            "status": "Active",
            "createdAt": "2026-11-20T10:00:00Z"
        },
        {
            "deviceUuid": NEW_DEVICE,
            "keyEpochId": EPOCH,
            "signingPublicKeyBase64Url": "s",
            "agreementPublicKeyBase64Url": "a",
            "status": "Pending",
            "createdAt": "2026-11-26T10:00:00Z"
        }
    ]));
    let devices = block_on(list_devices(&api, EPOCH)).expect("list");
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].status.as_str(), "Active");
    assert_eq!(devices[1].status.as_str(), "Pending");
    assert_eq!(devices[1].display_name, "");

    let incomplete = FakeDeviceApi::with_list(json!([{ "deviceUuid": APPROVER }]));
    assert!(matches!(
        block_on(list_devices(&incomplete, EPOCH)),
        Err(FscpDeviceError::Protocol)
    ));
}

#[test]
fn transport_failures_surface_unchanged() {
    let material = identity(4, None);
    let api = FakeDeviceApi::default();
    assert!(matches!(
        block_on(register_pending_device(&api, &material, EPOCH, "Shell")),
        Err(FscpDeviceError::Transport(TransportError::Network))
    ));
}

fn device_row(material: &FscpLocalMaterial, device_uuid: &str, status: &str, epoch: &str) -> Value {
    let signing =
        Ed25519Keypair::from_secret_key_bytes(material.signing_private_key()).expect("signing key");
    json!({
        "deviceUuid": device_uuid,
        "keyEpochId": epoch,
        "displayName": "Shell",
        "signingPublicKeyBase64Url": base64url::encode(signing.public_key().as_bytes()),
        "agreementPublicKeyBase64Url": flora_client_fscp::agreement_public_key_base64_url(material),
        "status": status,
        "createdAt": "2026-11-26T10:00:00Z"
    })
}

#[test]
fn an_empty_epoch_migrates_the_legacy_binding() {
    let material = identity(5, Some(NEW_DEVICE));
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![
            json!([]),
            json!([device_row(&material, NEW_DEVICE, "Active", EPOCH)]),
        ]),
        migrate: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        ..FakeDeviceApi::default()
    };

    let enrollment =
        block_on(ensure_registered_device(&api, &material, EPOCH, "Shell")).expect("enrollment");

    assert_eq!(enrollment.state, FscpEnrollmentState::Active);
    assert_eq!(enrollment.device_uuid.as_deref(), Some(NEW_DEVICE));
    assert_eq!(enrollment.devices.len(), 1);
    assert_eq!(api.migrate_calls.borrow().len(), 1);
    let calls = api.migrate_calls.borrow();
    assert_eq!(calls[0].0, EPOCH);
    assert_eq!(calls[0].1["displayName"], "Shell");
    assert_eq!(
        calls[0].1["agreementPublicKeyBase64Url"],
        flora_client_fscp::agreement_public_key_base64_url(&material)
    );
    assert!(api.pending_calls.borrow().is_empty());
}

#[test]
fn an_active_row_is_reused_without_a_write() {
    let material = identity(6, Some(NEW_DEVICE));
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![json!([device_row(
            &material, NEW_DEVICE, "Active", EPOCH
        )])]),
        ..FakeDeviceApi::default()
    };

    let enrollment =
        block_on(ensure_registered_device(&api, &material, EPOCH, "Shell")).expect("enrollment");

    assert_eq!(enrollment.state, FscpEnrollmentState::Active);
    assert_eq!(enrollment.device_uuid.as_deref(), Some(NEW_DEVICE));
    assert!(api.migrate_calls.borrow().is_empty());
    assert!(api.pending_calls.borrow().is_empty());
}

#[test]
fn a_pending_self_is_reported_and_never_self_approved() {
    let material = identity(7, Some(NEW_DEVICE));
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![json!([device_row(
            &material, NEW_DEVICE, "Pending", EPOCH
        )])]),
        ..FakeDeviceApi::default()
    };

    let enrollment =
        block_on(ensure_registered_device(&api, &material, EPOCH, "Shell")).expect("enrollment");

    assert_eq!(enrollment.state, FscpEnrollmentState::Pending);
    assert!(api.migrate_calls.borrow().is_empty());
    assert!(api.approve_calls.borrow().is_empty());
}

#[test]
fn another_owner_of_the_epoch_is_never_overwritten() {
    let material = identity(8, Some(NEW_DEVICE));
    let other = identity(9, Some(APPROVER));
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![json!([device_row(&other, APPROVER, "Active", EPOCH)])]),
        ..FakeDeviceApi::default()
    };

    let enrollment =
        block_on(ensure_registered_device(&api, &material, EPOCH, "Shell")).expect("enrollment");

    assert_eq!(enrollment.state, FscpEnrollmentState::Foreign);
    assert_eq!(enrollment.device_uuid, None);
    assert!(api.migrate_calls.borrow().is_empty());
    assert!(api.pending_calls.borrow().is_empty());
}

#[test]
fn a_row_of_another_epoch_is_a_protocol_error() {
    let material = identity(10, Some(NEW_DEVICE));
    let other_epoch = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![json!([device_row(
            &material,
            NEW_DEVICE,
            "Active",
            other_epoch
        )])]),
        ..FakeDeviceApi::default()
    };

    assert!(matches!(
        block_on(ensure_registered_device(&api, &material, EPOCH, "Shell")),
        Err(FscpDeviceError::Protocol)
    ));
    assert!(api.migrate_calls.borrow().is_empty());
}

#[test]
fn an_accepted_migration_with_no_visible_row_fails_closed() {
    let material = identity(11, Some(NEW_DEVICE));
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![json!([]), json!([])]),
        migrate: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        ..FakeDeviceApi::default()
    };

    assert!(matches!(
        block_on(ensure_registered_device(&api, &material, EPOCH, "Shell")),
        Err(FscpDeviceError::Protocol)
    ));
}

#[test]
fn conversion_registers_a_fresh_keypair_approved_by_the_epoch_row() {
    // Legacy profile: epoch halves, the migrated genesis row carries the very same halves.
    let material = identity(12, Some(APPROVER));
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![json!([device_row(
            &material, APPROVER, "Active", EPOCH
        )])]),
        pending: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        approve: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        ..FakeDeviceApi::default()
    };
    let mut rng = CounterRng(7);

    let outcome = block_on(convert_legacy_device_identity(
        &api, &material, OWNER, EPOCH, "Shell", &mut rng,
    ))
    .expect("conversion");

    let FscpDeviceConversion::Converted {
        material: converted,
        device_uuid,
    } = outcome
    else {
        panic!("expected a converted identity, got {outcome:?}");
    };
    assert_eq!(device_uuid, NEW_DEVICE);
    assert_eq!(converted.device_uuid_from_server(), Some(NEW_DEVICE));
    assert!(converted.device_keys().is_some());
    // The epoch halves (messages, password backup) are untouched.
    assert_eq!(
        converted.agreement_private_key(),
        material.agreement_private_key()
    );
    assert_eq!(
        converted.signing_private_key(),
        material.signing_private_key()
    );
    assert_ne!(
        converted.device_signing_private_key(),
        material.signing_private_key()
    );

    // The pending registration publishes the *new* device halves, not the epoch identity.
    let pending_calls = api.pending_calls.borrow();
    assert_eq!(pending_calls.len(), 1);
    let device_signing =
        Ed25519Keypair::from_secret_key_bytes(converted.device_signing_private_key())
            .expect("device signing key");
    assert_eq!(
        pending_calls[0].1["signingPublicKeyBase64Url"],
        base64url::encode(device_signing.public_key().as_bytes())
    );
    assert_eq!(pending_calls[0].1["displayName"], "Shell");
    assert_ne!(
        pending_calls[0].1["signingPublicKeyBase64Url"],
        device_row(&material, APPROVER, "Active", EPOCH)["signingPublicKeyBase64Url"]
    );

    // The approve is signed by the *epoch* key of the active row over the server canonical line.
    let approve_calls = api.approve_calls.borrow();
    assert_eq!(approve_calls.len(), 1);
    assert_eq!(approve_calls[0].0, EPOCH);
    assert_eq!(approve_calls[0].1, NEW_DEVICE);
    assert_eq!(approve_calls[0].2["approvingDeviceUuid"], APPROVER);
    let canonical = format!(
        "flora.messaging.device-approve.v1 | {OWNER} | {EPOCH} | {NEW_DEVICE} | {APPROVER}"
    );
    let signature = Ed25519Signature::from_slice(
        &base64url::decode(
            approve_calls[0].2["approvalSignatureBase64Url"]
                .as_str()
                .expect("signature"),
        )
        .expect("decode"),
    )
    .expect("signature shape");
    let epoch_public =
        Ed25519PublicKey::from_slice(&material.signing_private_key()[32..]).expect("public key");
    verify_detached(&epoch_public, canonical.as_bytes(), &signature).expect("signature verifies");
}

#[test]
fn conversion_migrates_an_empty_registry_before_enrolling() {
    let material = identity(13, None);
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![
            json!([]),
            json!([device_row(&material, APPROVER, "Active", EPOCH)]),
        ]),
        migrate: RefCell::new(Some(json!({ "deviceUuid": APPROVER }))),
        pending: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        approve: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        ..FakeDeviceApi::default()
    };
    let mut rng = CounterRng(11);

    let outcome = block_on(convert_legacy_device_identity(
        &api, &material, OWNER, EPOCH, "Shell", &mut rng,
    ))
    .expect("conversion");

    assert!(matches!(outcome, FscpDeviceConversion::Converted { .. }));
    assert_eq!(api.migrate_calls.borrow().len(), 1);
    assert_eq!(api.pending_calls.borrow().len(), 1);
    assert_eq!(api.approve_calls.borrow().len(), 1);
}

#[test]
fn a_profile_with_its_own_device_keys_is_not_converted() {
    let epoch = identity(14, Some(APPROVER));
    let material = identity(15, None)
        .with_device_keys(fscp_client::FscpDeviceKeys::from_epoch_material(&epoch));
    let api = FakeDeviceApi::default();
    let mut rng = CounterRng(3);

    let outcome = block_on(convert_legacy_device_identity(
        &api, &material, OWNER, EPOCH, "Shell", &mut rng,
    ))
    .expect("no-op");

    assert!(matches!(
        outcome,
        FscpDeviceConversion::AlreadyDeviceIdentity { device_uuid: None }
    ));
    assert!(api.list_calls.borrow().is_empty());
    assert!(api.pending_calls.borrow().is_empty());
    assert!(api.approve_calls.borrow().is_empty());
}

#[test]
fn a_foreign_registry_is_not_converted() {
    let material = identity(16, Some(APPROVER));
    let other = identity(17, Some(NEW_DEVICE));
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![json!([device_row(
            &other, NEW_DEVICE, "Active", EPOCH
        )])]),
        pending: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        approve: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        ..FakeDeviceApi::default()
    };
    let mut rng = CounterRng(5);

    let outcome = block_on(convert_legacy_device_identity(
        &api, &material, OWNER, EPOCH, "Shell", &mut rng,
    ))
    .expect("no-op");

    assert!(matches!(
        outcome,
        FscpDeviceConversion::NotEligible {
            state: FscpEnrollmentState::Foreign
        }
    ));
    assert!(api.pending_calls.borrow().is_empty());
    assert!(api.approve_calls.borrow().is_empty());
}

#[test]
fn a_pending_profile_never_converts_itself() {
    let mut material = identity(18, Some(APPROVER));
    material.set_pending_device_epoch(Some(EPOCH.to_string()));
    let api = FakeDeviceApi::default();
    let mut rng = CounterRng(9);

    let outcome = block_on(convert_legacy_device_identity(
        &api, &material, OWNER, EPOCH, "Shell", &mut rng,
    ))
    .expect("no-op");

    assert!(matches!(
        outcome,
        FscpDeviceConversion::NotEligible {
            state: FscpEnrollmentState::Pending
        }
    ));
    assert!(api.list_calls.borrow().is_empty());
    assert!(api.pending_calls.borrow().is_empty());
}

#[test]
fn an_approve_response_for_another_row_is_a_protocol_error() {
    let material = identity(19, Some(APPROVER));
    let api = FakeDeviceApi {
        lists: RefCell::new(vec![json!([device_row(
            &material, APPROVER, "Active", EPOCH
        )])]),
        pending: RefCell::new(Some(json!({ "deviceUuid": NEW_DEVICE }))),
        approve: RefCell::new(Some(json!({ "deviceUuid": APPROVER }))),
        ..FakeDeviceApi::default()
    };
    let mut rng = CounterRng(13);

    assert!(matches!(
        block_on(convert_legacy_device_identity(
            &api, &material, OWNER, EPOCH, "Shell", &mut rng,
        )),
        Err(FscpDeviceError::Protocol)
    ));
}
