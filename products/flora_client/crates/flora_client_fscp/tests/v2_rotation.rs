#![cfg(feature = "fcs2")]

//! FCS-2 normal epoch rotation orchestration (`src/v2_rotation.rs`) against
//! in-memory doubles: persist-before-send, exact-body retry after a lost
//! response, the terminal `409` path that leaves the local epoch untouched, and
//! the atomic apply that drops the previous epoch's material.
//!
//! The doubles are test-only; production implementations are the host adapters
//! (sealed vault / native secure store and the `FCS2-3a-2b` route adapter).

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::convert::Infallible;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client::TransportError;
use flora_client_fscp::v2::FscpV2StoredDeviceRecord;
use flora_client_fscp::v2::FscpV2StoredDeviceStatus;
use flora_client_fscp::v2_rotation::{
    FscpV2AppliedRotationV2, FscpV2EpochApi, FscpV2EpochPostOutcomeV2,
    FscpV2EpochRotationOutcomeV2, FscpV2EpochRotationV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2, FscpV2RotationError, FscpV2RotationVault,
    retry_pending_epoch_rotation_v2, rotate_epoch_v2,
};
use fscp_client::v2::{
    BackupAccountIdentityKeysV2, BackupRevisionPinV2, BackupSealParamsV2, BackupWatermarkV2,
    EpochRotationErrorV2, EpochRotationRejectV2, EpochRotationSignerV2, RotationDevicePublicKeysV2,
    RotationOneTimePreKeyV2, RotationSignatureHalvesV2, canonical_json_v2_bytes,
    encode_base64url_v2,
};
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::{MlKem768DecapsulationKey, RootKey, X25519SecretKey};
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Deterministic executor (same shape as `tests/v2_backup.rs`)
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
// Doubles
// ---------------------------------------------------------------------------

enum PostStep {
    Accept,
    Refuse(EpochRotationRejectV2),
    Fail(TransportError),
}

#[derive(Default)]
struct FakeEpochApi {
    posted: RefCell<Vec<Value>>,
    plan: RefCell<VecDeque<PostStep>>,
}

impl FscpV2EpochApi for FakeEpochApi {
    fn post_epochs(
        &self,
        body: &Value,
    ) -> impl Future<Output = Result<FscpV2EpochPostOutcomeV2, TransportError>> {
        self.posted.borrow_mut().push(body.clone());
        let step = self
            .plan
            .borrow_mut()
            .pop_front()
            .unwrap_or(PostStep::Accept);
        ready(match step {
            PostStep::Accept => Ok(FscpV2EpochPostOutcomeV2::Accepted),
            PostStep::Refuse(reason) => Ok(FscpV2EpochPostOutcomeV2::Rejected(reason)),
            PostStep::Fail(error) => Err(error),
        })
    }
}

fn copy_pending(pending: &FscpV2PendingRotationV2) -> FscpV2PendingRotationV2 {
    let identity = BackupAccountIdentityKeysV2 {
        ed25519_private_key: pending.epoch_material.ed25519_private_key(),
        ml_dsa65_private_key: pending.epoch_material.ml_dsa_65_private_key(),
        ed25519_public_key: &pending.epoch_material.ed25519_public_key,
        ml_dsa65_public_key: &pending.epoch_material.ml_dsa_65_public_key,
    };
    FscpV2PendingRotationV2 {
        new_key_epoch_id: pending.new_key_epoch_id,
        idempotency_key: pending.idempotency_key,
        body: pending.body.clone(),
        reset: pending.reset,
        new_device: pending.new_device.clone(),
        epoch_material: FscpV2RotationEpochMaterialV2::new(
            pending.epoch_material.key_epoch_id,
            pending.epoch_material.root_key.clone(),
            &identity,
        )
        .expect("fake material"),
    }
}

struct FakeVault {
    pending: Option<FscpV2PendingRotationV2>,
    /// Exact body persisted before the send, in order.
    pending_bodies: Vec<Value>,
    applied: Vec<FscpV2AppliedRotationV2>,
    epochs: BTreeSet<Uuid>,
    sessions: BTreeSet<Uuid>,
    device: Option<FscpV2StoredDeviceRecord>,
    pin: Option<BackupRevisionPinV2>,
    watermark: Option<BackupWatermarkV2>,
    clears: usize,
}

impl FakeVault {
    fn with_previous(
        previous: Uuid,
        pin: BackupRevisionPinV2,
        watermark: BackupWatermarkV2,
    ) -> Self {
        let mut epochs = BTreeSet::new();
        epochs.insert(previous);
        let mut sessions = BTreeSet::new();
        sessions.insert(previous);
        Self {
            pending: None,
            pending_bodies: Vec::new(),
            applied: Vec::new(),
            epochs,
            sessions,
            device: None,
            pin: Some(pin),
            watermark: Some(watermark),
            clears: 0,
        }
    }
}

impl FscpV2RotationVault for FakeVault {
    type Error = Infallible;

    fn get_pending_rotation(
        &self,
        _owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingRotationV2>, Self::Error>> {
        ready(Ok(self.pending.as_ref().map(copy_pending)))
    }

    fn put_pending_rotation(
        &mut self,
        _owner_norm: &str,
        pending: &FscpV2PendingRotationV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.pending_bodies.push(pending.body.clone());
        self.pending = Some(copy_pending(pending));
        ready(Ok(()))
    }

    fn clear_pending_rotation(
        &mut self,
        _owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.clears += 1;
        self.pending = None;
        ready(Ok(()))
    }

    fn apply_rotation(
        &mut self,
        _owner_norm: &str,
        applied: &FscpV2AppliedRotationV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        let pending = self
            .pending
            .as_ref()
            .expect("apply reads the persisted epoch material");
        assert_eq!(pending.new_key_epoch_id, applied.reset.new_key_epoch_id);
        assert_eq!(pending.new_key_epoch_id, applied.new_device.key_epoch_id);
        // The port contract: the previous epoch and everything scoped to it go.
        self.epochs
            .remove(&applied.reset.previous_primary_key_epoch_id);
        self.sessions
            .remove(&applied.reset.previous_primary_key_epoch_id);
        self.epochs.insert(applied.reset.new_key_epoch_id);
        self.device = Some(applied.new_device.clone());
        self.pin = Some(applied.reset.revision_pin);
        self.watermark = Some(applied.reset.backup_watermark);
        self.applied.push(applied.clone());
        ready(Ok(()))
    }
}

// ---------------------------------------------------------------------------
// Deterministic rotation material
// ---------------------------------------------------------------------------

const USER: Uuid = uuid::uuid!("11111111-1111-4111-8111-111111111111");
const PREVIOUS_EPOCH: Uuid = uuid::uuid!("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
const NEW_EPOCH: Uuid = uuid::uuid!("dddddddd-dddd-4ddd-8ddd-dddddddddddd");
const NEW_DEVICE: Uuid = uuid::uuid!("eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee");
const SIGNED_PRE_KEY: Uuid = uuid::uuid!("99999999-9999-4999-8999-999999999999");
const ONE_TIME_PRE_KEY: Uuid = uuid::uuid!("77777777-7777-4777-8777-777777777777");
const IDEMPOTENCY_KEY: Uuid = uuid::uuid!("12345678-1234-4234-8234-123456789abc");
const UX_CONFIRMATION: Uuid = uuid::uuid!("87654321-4321-4432-8432-210987654321");
const RECOVERY_SESSION: Uuid = uuid::uuid!("0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f");
const BACKUP_KEY_ID: Uuid = uuid::uuid!("5f0a9c2e-7b31-4d84-a6c5-8e2b1f7d3a90");
const ISSUED_AT: &str = "2026-11-29T10:00:00.000Z";

fn ml_key(seed: &[u8; 32]) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
    ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(*seed))
}

fn ml_public(seed: &[u8; 32]) -> Vec<u8> {
    ml_key(seed).verifying_key().encode().as_slice().to_vec()
}

struct LocalSigner {
    device_ed: [u8; 32],
    device_ml: [u8; 32],
    identity_ed: [u8; 32],
    identity_ml: [u8; 32],
}

impl LocalSigner {
    fn halves(ed: &[u8; 32], ml: &[u8; 32], message: &[u8]) -> RotationSignatureHalvesV2 {
        let signature = Ed25519Keypair::from_seed(ed).sign_detached(message);
        let ml_signature = ml_dsa::Signer::try_sign(&ml_key(ml), message).expect("ml-dsa sign");
        RotationSignatureHalvesV2 {
            ed25519_base64_url: encode_base64url_v2(signature.as_bytes()),
            ml_dsa65_base64_url: encode_base64url_v2(ml_signature.encode().as_slice()),
        }
    }
}

impl LocalSigner {
    fn from(material: &Material) -> Self {
        Self {
            device_ed: material.device_ed,
            device_ml: material.device_ml,
            identity_ed: material.identity_ed,
            identity_ml: material.identity_ml,
        }
    }
}

impl EpochRotationSignerV2 for LocalSigner {
    fn sign_device_bundle(&self, preimage: &[u8]) -> Result<RotationSignatureHalvesV2, String> {
        Ok(Self::halves(&self.device_ed, &self.device_ml, preimage))
    }

    fn sign_account_binding(&self, preimage: &[u8]) -> Result<RotationSignatureHalvesV2, String> {
        Ok(Self::halves(&self.identity_ed, &self.identity_ml, preimage))
    }
}

/// Deterministic key material of one rotation.
struct Material {
    identity_ed: [u8; 32],
    identity_ml: [u8; 32],
    device_ed: [u8; 32],
    device_ml: [u8; 32],
    root_key: RootKey,
    seal: BackupSealParamsV2,
    identity_ml_dsa_public_key: Vec<u8>,
    identity_ed25519_public_key: [u8; 32],
    device_ed25519_public_key: [u8; 32],
    device_ml_dsa_public_key: Vec<u8>,
    identity_dh_public_key: [u8; 32],
    signed_pre_key_dh_public_key: [u8; 32],
    signed_pre_key_ml_kem_public_key: Vec<u8>,
    one_time_pre_key_dh_public_key: [u8; 32],
    one_time_pre_key_ml_kem_public_key: Vec<u8>,
}

impl Material {
    fn new() -> Self {
        let identity_ed = [0x11; 32];
        let identity_ml = [0x12; 32];
        let device_ed = [0x13; 32];
        let device_ml = [0x14; 32];
        let identity_dh = [0x15; 32];
        let signed_pre_key_dh = [0x16; 32];
        let signed_pre_key_ml_kem = [0x17; 64];
        let one_time_pre_key_dh = [0x18; 32];
        let one_time_pre_key_ml_kem = [0x19; 64];
        let identity_ml_dsa_public_key = ml_public(&identity_ml);
        let device_ml_dsa_public_key = ml_public(&device_ml);
        let identity_ed25519_public_key = *Ed25519Keypair::from_seed(&identity_ed)
            .public_key()
            .as_bytes();
        let device_ed25519_public_key = *Ed25519Keypair::from_seed(&device_ed)
            .public_key()
            .as_bytes();
        let identity_dh_public_key = *X25519SecretKey::from_bytes(identity_dh)
            .public_key()
            .as_bytes();
        let signed_pre_key_dh_public_key = *X25519SecretKey::from_bytes(signed_pre_key_dh)
            .public_key()
            .as_bytes();
        let signed_pre_key_ml_kem_public_key =
            MlKem768DecapsulationKey::from_seed(&signed_pre_key_ml_kem)
                .encapsulation_key()
                .to_bytes()
                .to_vec();
        let one_time_pre_key_dh_public_key = *X25519SecretKey::from_bytes(one_time_pre_key_dh)
            .public_key()
            .as_bytes();
        let one_time_pre_key_ml_kem_public_key =
            MlKem768DecapsulationKey::from_seed(&one_time_pre_key_ml_kem)
                .encapsulation_key()
                .to_bytes()
                .to_vec();
        Self {
            identity_ed,
            identity_ml,
            device_ed,
            device_ml,
            root_key: RootKey::from_bytes([0x21; 32]),
            seal: BackupSealParamsV2::backup_defaults([0x22; 16], [0x23; 24]),
            identity_ml_dsa_public_key,
            identity_ed25519_public_key,
            device_ed25519_public_key,
            device_ml_dsa_public_key,
            identity_dh_public_key,
            signed_pre_key_dh_public_key,
            signed_pre_key_ml_kem_public_key,
            one_time_pre_key_dh_public_key,
            one_time_pre_key_ml_kem_public_key,
        }
    }

    fn device_keys<'a>(
        &'a self,
        one_time_pre_keys: &'a [RotationOneTimePreKeyV2<'a>],
    ) -> RotationDevicePublicKeysV2<'a> {
        RotationDevicePublicKeysV2 {
            device_uuid: NEW_DEVICE,
            identity_dh_public_key: &self.identity_dh_public_key,
            signing_ed25519_public_key: &self.device_ed25519_public_key,
            signing_ml_dsa_65_public_key: &self.device_ml_dsa_public_key,
            signed_pre_key_id: SIGNED_PRE_KEY,
            signed_pre_key_dh_public_key: &self.signed_pre_key_dh_public_key,
            signed_pre_key_ml_kem_public_key: &self.signed_pre_key_ml_kem_public_key,
            one_time_pre_keys,
            preview_key: None,
        }
    }

    fn identity(&self) -> BackupAccountIdentityKeysV2<'_> {
        BackupAccountIdentityKeysV2 {
            ed25519_private_key: &self.identity_ed,
            ml_dsa65_private_key: &self.identity_ml,
            ed25519_public_key: &self.identity_ed25519_public_key,
            ml_dsa65_public_key: &self.identity_ml_dsa_public_key,
        }
    }
}

#[derive(Clone, Copy)]
struct Options<'a> {
    material: &'a Material,
    signer: &'a LocalSigner,
    new_key_epoch_id: Uuid,
    idempotency_key: Uuid,
    recovery_session: Uuid,
}

fn options<'a>(material: &'a Material, signer: &'a LocalSigner) -> Options<'a> {
    Options {
        material,
        signer,
        new_key_epoch_id: NEW_EPOCH,
        idempotency_key: IDEMPOTENCY_KEY,
        recovery_session: RECOVERY_SESSION,
    }
}

fn run(
    api: &FakeEpochApi,
    vault: &mut FakeVault,
    options: &Options<'_>,
) -> Result<FscpV2EpochRotationOutcomeV2, FscpV2RotationError<Infallible>> {
    let material = options.material;
    let one_time_pre_keys = [RotationOneTimePreKeyV2 {
        pre_key_id: ONE_TIME_PRE_KEY,
        dh_public_key: &material.one_time_pre_key_dh_public_key,
        ml_kem_public_key: &material.one_time_pre_key_ml_kem_public_key,
    }];
    let device_keys = material.device_keys(&one_time_pre_keys);
    let identity = material.identity();
    let params = FscpV2EpochRotationV2 {
        owner_user_uuid: &USER.to_string(),
        user_uuid: USER,
        previous_primary_key_epoch_id: PREVIOUS_EPOCH,
        new_key_epoch_id: options.new_key_epoch_id,
        idempotency_key: options.idempotency_key,
        ux_confirmation_id: UX_CONFIRMATION,
        account_recovery_session_id: options.recovery_session,
        identity,
        root_key: &material.root_key,
        device: &device_keys,
        signer: options.signer,
        passphrase: "rotation passphrase",
        seal: &material.seal,
        backup_key_id: BACKUP_KEY_ID,
        created_at: ISSUED_AT,
        updated_at: ISSUED_AT,
    };
    block_on(rotate_epoch_v2(api, vault, &params))
}

fn previous_pin() -> BackupRevisionPinV2 {
    BackupRevisionPinV2::initial(PREVIOUS_EPOCH, 3, 2, 2)
}

fn previous_watermark() -> BackupWatermarkV2 {
    BackupWatermarkV2 {
        primary_key_epoch_id: PREVIOUS_EPOCH,
        last_backup_revision: 3,
        last_recovery_revision: 2,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn rotation_persists_the_exact_body_then_applies_the_reset_once() {
    let api = FakeEpochApi::default();
    let mut vault = FakeVault::with_previous(PREVIOUS_EPOCH, previous_pin(), previous_watermark());
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(&material, &signer);

    let outcome = run(&api, &mut vault, &opts).expect("rotation");
    assert_eq!(
        outcome,
        FscpV2EpochRotationOutcomeV2::Rotated {
            new_key_epoch_id: NEW_EPOCH
        }
    );

    // Persisted before the send, and the wire carries exactly those bytes.
    assert_eq!(vault.pending_bodies.len(), 1);
    let posted = api.posted.borrow();
    assert_eq!(posted.len(), 1);
    assert_eq!(
        canonical_json_v2_bytes(&vault.pending_bodies[0]).expect("pending canonical"),
        canonical_json_v2_bytes(&posted[0]).expect("posted canonical")
    );
    let body = posted[0].as_object().expect("body object");
    assert_eq!(body["newKeyEpochId"], Value::String(NEW_EPOCH.to_string()));
    assert_eq!(
        body["accountRecoverySessionId"],
        Value::String(RECOVERY_SESSION.to_string())
    );
    assert!(!body.contains_key("stepUpToken"));
    assert_eq!(body["keyBackup"]["backupRevision"], Value::from(1));

    // Applied once, atomically: the previous epoch's material and sessions are
    // gone, the new epoch and the new active device are present, and the backup
    // memories restart at the new epoch's first revisions.
    assert_eq!(vault.applied.len(), 1);
    assert!(!vault.epochs.contains(&PREVIOUS_EPOCH));
    assert!(!vault.sessions.contains(&PREVIOUS_EPOCH));
    assert!(vault.epochs.contains(&NEW_EPOCH));
    let device = vault.device.as_ref().expect("new device record");
    assert_eq!(device.status, FscpV2StoredDeviceStatus::Active);
    assert_eq!(device.key_epoch_id, NEW_EPOCH);
    assert_eq!(device.device_uuid, NEW_DEVICE);
    let pin = vault.pin.expect("pin");
    assert_eq!(pin.primary_key_epoch_id, NEW_EPOCH);
    assert_eq!(
        (
            pin.backup_revision,
            pin.recovery_revision,
            pin.epoch_set_revision
        ),
        (1, 0, 1)
    );
    let watermark = vault.watermark.expect("watermark");
    assert_eq!(watermark.primary_key_epoch_id, NEW_EPOCH);
    assert_eq!(
        (
            watermark.last_backup_revision,
            watermark.last_recovery_revision
        ),
        (0, 0)
    );
    assert!(vault.pending.is_none());
    assert_eq!(vault.clears, 1);
}

#[test]
fn a_lost_response_is_retried_with_the_same_idempotency_key_and_bytes() {
    let api = FakeEpochApi::default();
    api.plan
        .borrow_mut()
        .push_back(PostStep::Fail(TransportError::Network));
    let mut vault = FakeVault::with_previous(PREVIOUS_EPOCH, previous_pin(), previous_watermark());
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(&material, &signer);

    let error = run(&api, &mut vault, &opts).expect_err("transport failure");
    assert!(matches!(error, FscpV2RotationError::Transport(_)));
    assert!(
        vault.applied.is_empty(),
        "nothing is applied before the ack"
    );
    assert!(
        vault.pending.is_some(),
        "the exact body is kept for the retry"
    );

    let outcome = block_on(retry_pending_epoch_rotation_v2(
        &api,
        &mut vault,
        &USER.to_string(),
    ))
    .expect("retry");
    assert_eq!(
        outcome,
        FscpV2EpochRotationOutcomeV2::Rotated {
            new_key_epoch_id: NEW_EPOCH
        }
    );
    let posted = api.posted.borrow();
    assert_eq!(posted.len(), 2);
    assert_eq!(
        canonical_json_v2_bytes(&posted[0]).expect("first canonical"),
        canonical_json_v2_bytes(&posted[1]).expect("retry canonical"),
        "a retry re-sends the persisted body byte for byte"
    );
    assert_eq!(
        posted[1]["idempotencyKey"],
        Value::String(IDEMPOTENCY_KEY.to_string())
    );
    assert_eq!(vault.applied.len(), 1, "the reset is applied exactly once");
}

#[test]
fn a_refused_rotation_leaves_the_old_epoch_untouched() {
    let api = FakeEpochApi::default();
    api.plan
        .borrow_mut()
        .push_back(PostStep::Refuse(EpochRotationRejectV2::NotAllowed));
    let mut vault = FakeVault::with_previous(PREVIOUS_EPOCH, previous_pin(), previous_watermark());
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(&material, &signer);

    let outcome = run(&api, &mut vault, &opts).expect("refusal is an outcome");
    assert_eq!(
        outcome,
        FscpV2EpochRotationOutcomeV2::Rejected(EpochRotationRejectV2::NotAllowed)
    );
    assert!(vault.applied.is_empty());
    assert!(vault.epochs.contains(&PREVIOUS_EPOCH));
    assert!(vault.sessions.contains(&PREVIOUS_EPOCH));
    assert_eq!(vault.pin, Some(previous_pin()));
    assert_eq!(vault.watermark, Some(previous_watermark()));
    assert!(
        vault.pending.is_none(),
        "a terminal refusal drops the attempt"
    );
}

#[test]
fn a_retryable_refusal_keeps_the_pending_body_and_retries_exactly() {
    let api = FakeEpochApi::default();
    api.plan
        .borrow_mut()
        .push_back(PostStep::Refuse(EpochRotationRejectV2::RevisionConflict));
    api.plan.borrow_mut().push_back(PostStep::Accept);
    let mut vault = FakeVault::with_previous(PREVIOUS_EPOCH, previous_pin(), previous_watermark());
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(&material, &signer);

    let outcome = run(&api, &mut vault, &opts).expect("refusal is an outcome");
    assert_eq!(
        outcome,
        FscpV2EpochRotationOutcomeV2::Rejected(EpochRotationRejectV2::RevisionConflict)
    );
    assert!(
        vault.pending.is_some(),
        "a retryable refusal keeps the exact body"
    );
    assert_eq!(vault.clears, 0, "nothing is dropped on a retryable refusal");
    assert!(vault.applied.is_empty());
    assert!(vault.epochs.contains(&PREVIOUS_EPOCH));

    let outcome = block_on(retry_pending_epoch_rotation_v2(
        &api,
        &mut vault,
        &USER.to_string(),
    ))
    .expect("retry");
    assert_eq!(
        outcome,
        FscpV2EpochRotationOutcomeV2::Rotated {
            new_key_epoch_id: NEW_EPOCH
        }
    );
    let posted = api.posted.borrow();
    assert_eq!(posted.len(), 2);
    assert_eq!(
        canonical_json_v2_bytes(&posted[0]).expect("first canonical"),
        canonical_json_v2_bytes(&posted[1]).expect("retry canonical"),
        "the retry re-sends the persisted bytes unchanged"
    );
    assert_eq!(vault.applied.len(), 1, "the reset is applied exactly once");
    assert!(vault.pending.is_none());
    assert_eq!(vault.clears, 1);
}

#[test]
fn a_different_rotation_cannot_replace_a_pending_one() {
    let api = FakeEpochApi::default();
    let mut vault = FakeVault::with_previous(PREVIOUS_EPOCH, previous_pin(), previous_watermark());
    vault.pending = Some(FscpV2PendingRotationV2 {
        new_key_epoch_id: Uuid::from_u128(0xF00D),
        idempotency_key: Uuid::from_u128(0xBEEF),
        body: json!({}),
        reset: fscp_client::v2::rotation_reset_plan_v2(PREVIOUS_EPOCH, Uuid::from_u128(0xF00D))
            .expect("reset"),
        new_device: FscpV2StoredDeviceRecord {
            device_uuid: NEW_DEVICE,
            key_epoch_id: Uuid::from_u128(0xF00D),
            status: FscpV2StoredDeviceStatus::Active,
            bundle: Value::Null,
        },
        epoch_material: FscpV2RotationEpochMaterialV2::new(
            Uuid::from_u128(0xF00D),
            RootKey::from_bytes([0; 32]),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: &[],
                ml_dsa65_private_key: &[],
                ed25519_public_key: &[0; 32],
                ml_dsa65_public_key: &[],
            },
        )
        .expect("epoch material"),
    });
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(&material, &signer);

    let error = run(&api, &mut vault, &opts).expect_err("pending conflict");
    assert!(matches!(
        error,
        FscpV2RotationError::PendingRotationConflict
    ));
    assert!(api.posted.borrow().is_empty(), "nothing is sent");
    assert!(vault.applied.is_empty());
}

#[test]
fn retry_without_a_pending_rotation_fails() {
    let api = FakeEpochApi::default();
    let mut vault = FakeVault::with_previous(PREVIOUS_EPOCH, previous_pin(), previous_watermark());
    let error = block_on(retry_pending_epoch_rotation_v2(
        &api,
        &mut vault,
        &USER.to_string(),
    ))
    .expect_err("no pending");
    assert!(matches!(error, FscpV2RotationError::NoPendingRotation));
    assert!(api.posted.borrow().is_empty());
}

#[test]
fn a_rotation_without_the_recovery_session_is_refused_before_any_send() {
    let api = FakeEpochApi::default();
    let mut vault = FakeVault::with_previous(PREVIOUS_EPOCH, previous_pin(), previous_watermark());
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(&material, &signer);

    let error = run(
        &api,
        &mut vault,
        &Options {
            recovery_session: Uuid::nil(),
            ..opts
        },
    )
    .expect_err("missing recovery session");
    assert!(matches!(
        error,
        FscpV2RotationError::Rotation(EpochRotationErrorV2::RecoverySessionRequired)
    ));
    assert!(api.posted.borrow().is_empty());
    assert!(vault.pending.is_none());
}
