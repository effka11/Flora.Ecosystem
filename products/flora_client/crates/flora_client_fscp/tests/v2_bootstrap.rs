#![cfg(feature = "fcs2")]

//! FCS-2 cutover/new-account v2 epoch bootstrap orchestration
//! (`src/v2_bootstrap.rs`) against in-memory doubles: the four FSM states and
//! their exact conditional request fields, persist-before-send, exact-body
//! resume after a lost response, the terminal `409` path, and the atomic apply
//! that starts the fresh v2 history.
//!
//! The doubles are test-only; production implementations are the host adapters
//! (sealed vault / native secure store and the `POST .../epochs` route adapter).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt;
use std::future::{Future, ready};
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client::TransportError;
use flora_client_fscp::v2::FscpV2StoredDeviceRecord;
use flora_client_fscp::v2::FscpV2StoredDeviceStatus;
use flora_client_fscp::v2_bootstrap::{
    FscpV2AppliedBootstrapV2, FscpV2BootstrapAccountStateV2, FscpV2BootstrapError,
    FscpV2BootstrapVault, FscpV2EpochBootstrapOutcomeV2, FscpV2EpochBootstrapV2,
    FscpV2PendingBootstrapV2, bootstrap_epoch_v2, discard_pending_epoch_bootstrap_v2,
    retry_pending_epoch_bootstrap_v2,
};
use flora_client_fscp::v2_rotation::{
    FscpV2EpochApi, FscpV2EpochPostOutcomeV2, FscpV2RotationEpochMaterialV2,
};
use fscp_client::v2::{
    BackupAccountIdentityKeysV2, BackupRevisionPinV2, BackupSealParamsV2, BackupWatermarkV2,
    EpochRotationErrorV2, EpochRotationRejectV2, EpochRotationSignerV2, RotationDevicePublicKeysV2,
    RotationOneTimePreKeyV2, RotationSignatureHalvesV2, canonical_json_v2_bytes, device_key_id_v2,
    encode_base64url_v2,
};
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::{MlKem768DecapsulationKey, RootKey, X25519SecretKey};
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Deterministic executor (same shape as `tests/v2_rotation.rs`)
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

/// Port call order shared by the API and the vault doubles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Get,
    Put,
    Post,
    Apply,
    Clear,
}

type Log = Rc<RefCell<Vec<Event>>>;

fn log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

enum PostStep {
    Accept,
    Refuse(EpochRotationRejectV2),
    Fail(TransportError),
}

struct FakeEpochApi {
    posted: RefCell<Vec<Value>>,
    plan: RefCell<VecDeque<PostStep>>,
    log: Log,
}

impl FakeEpochApi {
    fn new(log: &Log) -> Self {
        Self {
            posted: RefCell::new(Vec::new()),
            plan: RefCell::new(VecDeque::new()),
            log: Rc::clone(log),
        }
    }
}

impl FscpV2EpochApi for FakeEpochApi {
    fn post_epochs(
        &self,
        body: &Value,
    ) -> impl Future<Output = Result<FscpV2EpochPostOutcomeV2, TransportError>> {
        self.log.borrow_mut().push(Event::Post);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VaultError {
    Apply,
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Apply => f.write_str("apply failed"),
        }
    }
}

impl std::error::Error for VaultError {}

fn copy_pending(pending: &FscpV2PendingBootstrapV2) -> FscpV2PendingBootstrapV2 {
    let identity = BackupAccountIdentityKeysV2 {
        ed25519_private_key: pending.epoch_material.ed25519_private_key(),
        ml_dsa65_private_key: pending.epoch_material.ml_dsa_65_private_key(),
        ed25519_public_key: &pending.epoch_material.ed25519_public_key,
        ml_dsa65_public_key: &pending.epoch_material.ml_dsa_65_public_key,
    };
    FscpV2PendingBootstrapV2 {
        new_key_epoch_id: pending.new_key_epoch_id,
        idempotency_key: pending.idempotency_key,
        body: pending.body.clone(),
        new_device: pending.new_device.clone(),
        epoch_material: FscpV2RotationEpochMaterialV2::new(
            pending.epoch_material.key_epoch_id,
            pending.epoch_material.root_key.clone(),
            &identity,
        )
        .expect("fake material"),
        revision_pin: pending.revision_pin,
        backup_watermark: pending.backup_watermark,
    }
}

struct FakeVault {
    pending: Option<FscpV2PendingBootstrapV2>,
    /// Exact body persisted before the send, in order.
    pending_bodies: Vec<Value>,
    applied: Vec<FscpV2AppliedBootstrapV2>,
    clears: usize,
    fail_apply: bool,
    log: Log,
}

impl FakeVault {
    fn new(log: &Log) -> Self {
        Self {
            pending: None,
            pending_bodies: Vec::new(),
            applied: Vec::new(),
            clears: 0,
            fail_apply: false,
            log: Rc::clone(log),
        }
    }
}

impl FscpV2BootstrapVault for FakeVault {
    type Error = VaultError;

    fn get_pending_bootstrap(
        &self,
        _owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingBootstrapV2>, Self::Error>> {
        self.log.borrow_mut().push(Event::Get);
        ready(Ok(self.pending.as_ref().map(copy_pending)))
    }

    fn put_pending_bootstrap(
        &mut self,
        _owner_norm: &str,
        pending: &FscpV2PendingBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.log.borrow_mut().push(Event::Put);
        self.pending_bodies.push(pending.body.clone());
        self.pending = Some(copy_pending(pending));
        ready(Ok(()))
    }

    fn clear_pending_bootstrap(
        &mut self,
        _owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.log.borrow_mut().push(Event::Clear);
        self.clears += 1;
        self.pending = None;
        ready(Ok(()))
    }

    fn apply_bootstrap(
        &mut self,
        _owner_norm: &str,
        applied: &FscpV2AppliedBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.log.borrow_mut().push(Event::Apply);
        if self.fail_apply {
            return ready(Err(VaultError::Apply));
        }
        let pending = self
            .pending
            .as_ref()
            .expect("apply reads the persisted bootstrap");
        // The port contract: exactly the persisted pin, watermark and device.
        assert_eq!(pending.new_key_epoch_id, applied.new_device.key_epoch_id);
        assert_eq!(pending.new_device, applied.new_device);
        assert_eq!(pending.revision_pin, applied.revision_pin);
        assert_eq!(pending.backup_watermark, applied.backup_watermark);
        self.applied.push(applied.clone());
        ready(Ok(()))
    }
}

// ---------------------------------------------------------------------------
// Deterministic bootstrap material
// ---------------------------------------------------------------------------

const USER: Uuid = uuid::uuid!("11111111-1111-4111-8111-111111111111");
const NEW_EPOCH: Uuid = uuid::uuid!("dddddddd-dddd-4ddd-8ddd-dddddddddddd");
const NEW_DEVICE: Uuid = uuid::uuid!("eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee");
const SIGNED_PRE_KEY: Uuid = uuid::uuid!("99999999-9999-4999-8999-999999999999");
const ONE_TIME_PRE_KEY: Uuid = uuid::uuid!("77777777-7777-4777-8777-777777777777");
const IDEMPOTENCY_KEY: Uuid = uuid::uuid!("12345678-1234-4234-8234-123456789abc");
const UX_CONFIRMATION: Uuid = uuid::uuid!("87654321-4321-4432-8432-210987654321");
const RECOVERY_SESSION: Uuid = uuid::uuid!("0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f");
const BACKUP_KEY_ID: Uuid = uuid::uuid!("5f0a9c2e-7b31-4d84-a6c5-8e2b1f7d3a90");
const ISSUED_AT: &str = "2026-12-05T10:00:00.000Z";
const STEP_UP_TOKEN: &str = "fresh-step-up-token";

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

/// Deterministic key material of one bootstrap.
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
    state: FscpV2BootstrapAccountStateV2,
    new_key_epoch_id: Uuid,
    idempotency_key: Uuid,
    recovery_session: Option<Uuid>,
    step_up_token: Option<&'a str>,
}

/// Valid options for every state: exactly the conditional proof that state needs.
fn options<'a>(
    material: &'a Material,
    signer: &'a LocalSigner,
    state: FscpV2BootstrapAccountStateV2,
) -> Options<'a> {
    let (recovery_session, step_up_token) = match state {
        FscpV2BootstrapAccountStateV2::NotInitialized => (None, None),
        FscpV2BootstrapAccountStateV2::Locked | FscpV2BootstrapAccountStateV2::ActiveNewEpoch => {
            (Some(RECOVERY_SESSION), None)
        }
        FscpV2BootstrapAccountStateV2::Active => (None, Some(STEP_UP_TOKEN)),
    };
    Options {
        material,
        signer,
        state,
        new_key_epoch_id: NEW_EPOCH,
        idempotency_key: IDEMPOTENCY_KEY,
        recovery_session,
        step_up_token,
    }
}

fn bootstrap(
    api: &FakeEpochApi,
    vault: &mut FakeVault,
    owner: &str,
    options: &Options<'_>,
) -> Result<FscpV2EpochBootstrapOutcomeV2, FscpV2BootstrapError<VaultError>> {
    let material = options.material;
    let one_time_pre_keys = [RotationOneTimePreKeyV2 {
        pre_key_id: ONE_TIME_PRE_KEY,
        dh_public_key: &material.one_time_pre_key_dh_public_key,
        ml_kem_public_key: &material.one_time_pre_key_ml_kem_public_key,
    }];
    let device_keys = material.device_keys(&one_time_pre_keys);
    let identity = material.identity();
    let params = FscpV2EpochBootstrapV2 {
        owner_user_uuid: owner,
        user_uuid: USER,
        account_state: options.state,
        new_key_epoch_id: options.new_key_epoch_id,
        idempotency_key: options.idempotency_key,
        ux_confirmation_id: UX_CONFIRMATION,
        account_recovery_session_id: options.recovery_session,
        step_up_token: options.step_up_token,
        identity,
        root_key: &material.root_key,
        device: &device_keys,
        signer: options.signer,
        passphrase: "bootstrap passphrase",
        seal: &material.seal,
        backup_key_id: BACKUP_KEY_ID,
        created_at: ISSUED_AT,
        updated_at: ISSUED_AT,
    };
    block_on(bootstrap_epoch_v2(api, vault, &params))
}

fn run(
    api: &FakeEpochApi,
    vault: &mut FakeVault,
    options: &Options<'_>,
) -> Result<FscpV2EpochBootstrapOutcomeV2, FscpV2BootstrapError<VaultError>> {
    bootstrap(api, vault, &USER.to_string(), options)
}

fn canonical(value: &Value) -> Vec<u8> {
    canonical_json_v2_bytes(value).expect("canonical JSON")
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn every_account_state_bootstraps_with_the_exact_conditional_fields() {
    for state in [
        FscpV2BootstrapAccountStateV2::NotInitialized,
        FscpV2BootstrapAccountStateV2::Locked,
        FscpV2BootstrapAccountStateV2::ActiveNewEpoch,
        FscpV2BootstrapAccountStateV2::Active,
    ] {
        let log = log();
        let api = FakeEpochApi::new(&log);
        let mut vault = FakeVault::new(&log);
        let material = Material::new();
        let signer = LocalSigner::from(&material);
        let opts = options(&material, &signer, state);

        let outcome = run(&api, &mut vault, &opts).expect("bootstrap");
        assert_eq!(
            outcome,
            FscpV2EpochBootstrapOutcomeV2::Bootstrapped {
                new_key_epoch_id: NEW_EPOCH
            },
            "{state:?}"
        );

        // The persisted body is the posted body byte for byte.
        assert_eq!(vault.pending_bodies.len(), 1);
        let posted = api.posted.borrow();
        assert_eq!(posted.len(), 1);
        assert_eq!(canonical(&vault.pending_bodies[0]), canonical(&posted[0]));
        let body = posted[0].as_object().expect("body object");
        assert_eq!(body["newKeyEpochId"], Value::String(NEW_EPOCH.to_string()));
        assert_eq!(
            body["newDeviceKeyId"],
            Value::String(device_key_id_v2(&USER, &NEW_DEVICE, &NEW_EPOCH).to_string())
        );
        assert_eq!(body["keyBackup"]["backupRevision"], Value::from(1));
        assert_eq!(body["keyBackup"]["epochSetRevision"], Value::from(1));
        assert_eq!(
            body["keyBackup"]["primaryKeyEpochId"],
            Value::String(NEW_EPOCH.to_string())
        );
        // A bootstrap never names a previous epoch and never carries request
        // signatures (D46): both signature halves live inside the bundle.
        assert!(!body.contains_key("previousPrimaryKeyEpochId"));
        assert!(!body.contains_key("deviceSignature"));
        assert!(!body.contains_key("accountIdentity"));
        match state {
            FscpV2BootstrapAccountStateV2::NotInitialized => {
                assert!(!body.contains_key("accountRecoverySessionId"));
                assert!(!body.contains_key("stepUpToken"));
            }
            FscpV2BootstrapAccountStateV2::Locked
            | FscpV2BootstrapAccountStateV2::ActiveNewEpoch => {
                assert_eq!(
                    body["accountRecoverySessionId"],
                    Value::String(RECOVERY_SESSION.to_string())
                );
                assert!(!body.contains_key("stepUpToken"));
            }
            FscpV2BootstrapAccountStateV2::Active => {
                assert!(!body.contains_key("accountRecoverySessionId"));
                assert_eq!(body["stepUpToken"], Value::String(STEP_UP_TOKEN.to_owned()));
            }
        }

        // Persist strictly before the send; apply strictly before the clear.
        assert_eq!(
            *log.borrow(),
            [
                Event::Get,
                Event::Put,
                Event::Post,
                Event::Apply,
                Event::Clear
            ],
            "{state:?}"
        );
        assert_eq!(vault.applied.len(), 1);
        assert!(vault.pending.is_none());
        assert_eq!(vault.clears, 1);
    }
}

#[test]
fn a_lost_response_resumes_the_persisted_body_without_the_fsm_check() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    api.plan
        .borrow_mut()
        .push_back(PostStep::Fail(TransportError::Network));
    let mut vault = FakeVault::new(&log);
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(&material, &signer, FscpV2BootstrapAccountStateV2::Active);

    let error = run(&api, &mut vault, &opts).expect_err("transport failure");
    assert!(matches!(error, FscpV2BootstrapError::Transport(_)));
    assert!(
        vault.applied.is_empty(),
        "nothing is applied before the ack"
    );
    assert!(
        vault.pending.is_some(),
        "the exact body is kept for the retry"
    );

    // Same ids without the step-up token: the persisted attempt is finished,
    // not rebuilt and not re-checked against the FSM.
    let resumed = Options {
        step_up_token: None,
        ..opts
    };
    let outcome = run(&api, &mut vault, &resumed).expect("resume");
    assert_eq!(
        outcome,
        FscpV2EpochBootstrapOutcomeV2::Bootstrapped {
            new_key_epoch_id: NEW_EPOCH
        }
    );
    let posted = api.posted.borrow();
    assert_eq!(posted.len(), 2);
    assert_eq!(
        canonical(&posted[0]),
        canonical(&posted[1]),
        "a retry re-sends the persisted body byte for byte"
    );
    assert_eq!(
        posted[1]["idempotencyKey"],
        Value::String(IDEMPOTENCY_KEY.to_string())
    );
    assert_eq!(vault.pending_bodies.len(), 1, "the body is not rebuilt");
    assert_eq!(vault.applied.len(), 1, "the history starts exactly once");
    assert!(vault.pending.is_none());
    assert_eq!(
        *log.borrow(),
        [
            Event::Get,
            Event::Put,
            Event::Post,
            Event::Get,
            Event::Post,
            Event::Apply,
            Event::Clear
        ]
    );
}

#[test]
fn a_different_bootstrap_cannot_replace_a_pending_one() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    let mut vault = FakeVault::new(&log);
    let other_epoch = Uuid::from_u128(0xF00D);
    vault.pending = Some(FscpV2PendingBootstrapV2 {
        new_key_epoch_id: other_epoch,
        idempotency_key: Uuid::from_u128(0xBEEF),
        body: json!({}),
        new_device: FscpV2StoredDeviceRecord {
            device_uuid: NEW_DEVICE,
            key_epoch_id: other_epoch,
            status: FscpV2StoredDeviceStatus::Active,
            bundle: Value::Null,
        },
        epoch_material: FscpV2RotationEpochMaterialV2::new(
            other_epoch,
            RootKey::from_bytes([0; 32]),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: &[],
                ml_dsa65_private_key: &[],
                ed25519_public_key: &[0; 32],
                ml_dsa65_public_key: &[],
            },
        )
        .expect("epoch material"),
        revision_pin: BackupRevisionPinV2::initial(other_epoch, 1, 0, 1),
        backup_watermark: BackupWatermarkV2::empty(other_epoch),
    });
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(
        &material,
        &signer,
        FscpV2BootstrapAccountStateV2::NotInitialized,
    );

    let error = run(&api, &mut vault, &opts).expect_err("pending conflict");
    assert!(matches!(
        error,
        FscpV2BootstrapError::PendingBootstrapConflict
    ));
    assert!(api.posted.borrow().is_empty(), "nothing is sent");
    assert!(vault.applied.is_empty());
    assert_eq!(vault.clears, 0);
    assert_eq!(*log.borrow(), [Event::Get]);
}

#[test]
fn retry_without_a_pending_bootstrap_fails() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    let mut vault = FakeVault::new(&log);

    let error = block_on(retry_pending_epoch_bootstrap_v2(
        &api,
        &mut vault,
        &USER.to_string(),
    ))
    .expect_err("no pending");
    assert!(matches!(error, FscpV2BootstrapError::NoPendingBootstrap));
    assert!(api.posted.borrow().is_empty());
}

#[test]
fn retry_finishes_the_persisted_bootstrap_exactly_once() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    api.plan
        .borrow_mut()
        .push_back(PostStep::Fail(TransportError::Network));
    let mut vault = FakeVault::new(&log);
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(
        &material,
        &signer,
        FscpV2BootstrapAccountStateV2::NotInitialized,
    );

    run(&api, &mut vault, &opts).expect_err("transport failure");
    let outcome = block_on(retry_pending_epoch_bootstrap_v2(
        &api,
        &mut vault,
        &USER.to_string(),
    ))
    .expect("retry");
    assert_eq!(
        outcome,
        FscpV2EpochBootstrapOutcomeV2::Bootstrapped {
            new_key_epoch_id: NEW_EPOCH
        }
    );
    let posted = api.posted.borrow();
    assert_eq!(posted.len(), 2);
    assert_eq!(canonical(&posted[0]), canonical(&posted[1]));
    assert_eq!(vault.applied.len(), 1);
    assert!(vault.pending.is_none());
    assert_eq!(vault.clears, 1);
}

#[test]
fn discard_clears_the_pending_bootstrap_so_the_next_call_rebuilds() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    api.plan
        .borrow_mut()
        .push_back(PostStep::Fail(TransportError::Network));
    let mut vault = FakeVault::new(&log);
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(
        &material,
        &signer,
        FscpV2BootstrapAccountStateV2::NotInitialized,
    );

    run(&api, &mut vault, &opts).expect_err("transport failure");
    assert!(vault.pending.is_some());

    block_on(discard_pending_epoch_bootstrap_v2(
        &mut vault,
        &USER.to_string(),
    ))
    .expect("discard");
    assert!(vault.pending.is_none());
    assert_eq!(vault.clears, 1);

    let outcome = run(&api, &mut vault, &opts).expect("fresh attempt");
    assert_eq!(
        outcome,
        FscpV2EpochBootstrapOutcomeV2::Bootstrapped {
            new_key_epoch_id: NEW_EPOCH
        }
    );
    assert_eq!(
        vault.pending_bodies.len(),
        2,
        "the discarded body is rebuilt, not resumed"
    );
    assert_eq!(vault.applied.len(), 1);
    assert!(vault.pending.is_none());
}

#[test]
fn a_terminal_refusal_drops_the_attempt_and_a_retryable_one_keeps_it() {
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(
        &material,
        &signer,
        FscpV2BootstrapAccountStateV2::NotInitialized,
    );

    // `409 not_allowed`: this exact body can never be accepted.
    let refusal_log = log();
    let api = FakeEpochApi::new(&refusal_log);
    api.plan
        .borrow_mut()
        .push_back(PostStep::Refuse(EpochRotationRejectV2::NotAllowed));
    let mut vault = FakeVault::new(&refusal_log);
    let outcome = run(&api, &mut vault, &opts).expect("refusal is an outcome");
    assert_eq!(
        outcome,
        FscpV2EpochBootstrapOutcomeV2::Rejected(EpochRotationRejectV2::NotAllowed)
    );
    assert!(vault.applied.is_empty());
    assert!(
        vault.pending.is_none(),
        "a terminal refusal drops the attempt"
    );
    assert_eq!(vault.clears, 1);

    // `409 key_backup.revision_conflict`: the same body may be retried.
    let retry_log = log();
    let api = FakeEpochApi::new(&retry_log);
    api.plan
        .borrow_mut()
        .push_back(PostStep::Refuse(EpochRotationRejectV2::RevisionConflict));
    api.plan.borrow_mut().push_back(PostStep::Accept);
    let mut vault = FakeVault::new(&retry_log);
    let outcome = run(&api, &mut vault, &opts).expect("refusal is an outcome");
    assert_eq!(
        outcome,
        FscpV2EpochBootstrapOutcomeV2::Rejected(EpochRotationRejectV2::RevisionConflict)
    );
    assert!(
        vault.pending.is_some(),
        "a retryable refusal keeps the exact body"
    );
    assert_eq!(vault.clears, 0);
    assert!(vault.applied.is_empty());

    let outcome = block_on(retry_pending_epoch_bootstrap_v2(
        &api,
        &mut vault,
        &USER.to_string(),
    ))
    .expect("retry");
    assert_eq!(
        outcome,
        FscpV2EpochBootstrapOutcomeV2::Bootstrapped {
            new_key_epoch_id: NEW_EPOCH
        }
    );
    let posted = api.posted.borrow();
    assert_eq!(posted.len(), 2);
    assert_eq!(canonical(&posted[0]), canonical(&posted[1]));
    assert_eq!(vault.applied.len(), 1);
    assert!(vault.pending.is_none());
    assert_eq!(vault.clears, 1);
}

fn expect_build_refusal(
    options: &Options<'_>,
    check: impl Fn(&FscpV2BootstrapError<VaultError>) -> bool,
) {
    let log = log();
    let api = FakeEpochApi::new(&log);
    let mut vault = FakeVault::new(&log);
    let error = run(&api, &mut vault, options).expect_err("fsm refusal");
    assert!(check(&error), "unexpected error: {error}");
    assert!(api.posted.borrow().is_empty(), "nothing is sent");
    assert!(vault.pending_bodies.is_empty(), "nothing is persisted");
    assert!(vault.applied.is_empty());
    assert_eq!(vault.clears, 0);
}

#[test]
fn the_fsm_presence_rules_reject_a_wrong_proof_before_any_write() {
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let not_initialized = options(
        &material,
        &signer,
        FscpV2BootstrapAccountStateV2::NotInitialized,
    );
    let locked = options(&material, &signer, FscpV2BootstrapAccountStateV2::Locked);
    let active = options(&material, &signer, FscpV2BootstrapAccountStateV2::Active);

    // `not_initialized` never carries a recovery session or a token.
    expect_build_refusal(
        &Options {
            recovery_session: Some(RECOVERY_SESSION),
            ..not_initialized
        },
        |error| {
            matches!(
                error,
                FscpV2BootstrapError::Bootstrap(EpochRotationErrorV2::Malformed(
                    "accountRecoverySessionId"
                ))
            )
        },
    );
    expect_build_refusal(
        &Options {
            step_up_token: Some(STEP_UP_TOKEN),
            ..not_initialized
        },
        |error| {
            matches!(
                error,
                FscpV2BootstrapError::Bootstrap(EpochRotationErrorV2::Malformed("stepUpToken"))
            )
        },
    );

    // `locked` needs the fresh recovery session and no step-up token.
    expect_build_refusal(
        &Options {
            recovery_session: None,
            ..locked
        },
        |error| {
            matches!(
                error,
                FscpV2BootstrapError::Bootstrap(EpochRotationErrorV2::RecoverySessionRequired)
            )
        },
    );
    expect_build_refusal(
        &Options {
            step_up_token: Some(STEP_UP_TOKEN),
            ..locked
        },
        |error| {
            matches!(
                error,
                FscpV2BootstrapError::Bootstrap(EpochRotationErrorV2::Malformed("stepUpToken"))
            )
        },
    );

    // `active` must not smuggle the recovery session into the request.
    expect_build_refusal(
        &Options {
            recovery_session: Some(RECOVERY_SESSION),
            ..active
        },
        |error| {
            matches!(
                error,
                FscpV2BootstrapError::Bootstrap(EpochRotationErrorV2::Malformed(
                    "accountRecoverySessionId"
                ))
            )
        },
    );
}

#[test]
fn active_without_a_step_up_token_is_rejected_before_any_write() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    let mut vault = FakeVault::new(&log);
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = Options {
        step_up_token: None,
        ..options(&material, &signer, FscpV2BootstrapAccountStateV2::Active)
    };

    let outcome = run(&api, &mut vault, &opts).expect("step-up is an outcome");
    assert_eq!(
        outcome,
        FscpV2EpochBootstrapOutcomeV2::Rejected(EpochRotationRejectV2::StepUpRequired)
    );
    assert!(api.posted.borrow().is_empty(), "nothing is sent");
    assert!(vault.pending_bodies.is_empty(), "nothing is persisted");
    assert!(vault.applied.is_empty());
    assert_eq!(vault.clears, 0);
    assert_eq!(
        *log.borrow(),
        [Event::Get],
        "the rejection stops before any write and before the POST"
    );
}

#[test]
fn check_proof_presence_covers_the_fsm_matrix() {
    use FscpV2BootstrapAccountStateV2::{Active, ActiveNewEpoch, Locked, NotInitialized};

    // `not_initialized` carries neither proof field.
    assert_eq!(NotInitialized.check_proof_presence(None, None), Ok(None));
    assert_eq!(
        NotInitialized.check_proof_presence(Some(RECOVERY_SESSION), None),
        Err(EpochRotationErrorV2::Malformed("accountRecoverySessionId"))
    );
    assert_eq!(
        NotInitialized.check_proof_presence(None, Some(STEP_UP_TOKEN)),
        Err(EpochRotationErrorV2::Malformed("stepUpToken"))
    );

    // `locked` and `active_new_epoch` need a non-nil recovery session and no token.
    for state in [Locked, ActiveNewEpoch] {
        assert_eq!(
            state.check_proof_presence(Some(RECOVERY_SESSION), None),
            Ok(None)
        );
        assert_eq!(
            state.check_proof_presence(None, None),
            Err(EpochRotationErrorV2::RecoverySessionRequired)
        );
        assert_eq!(
            state.check_proof_presence(Some(Uuid::nil()), None),
            Err(EpochRotationErrorV2::RecoverySessionRequired)
        );
        assert_eq!(
            state.check_proof_presence(Some(RECOVERY_SESSION), Some(STEP_UP_TOKEN)),
            Err(EpochRotationErrorV2::Malformed("stepUpToken"))
        );
        assert_eq!(
            state.check_proof_presence(None, Some(STEP_UP_TOKEN)),
            Err(EpochRotationErrorV2::RecoverySessionRequired),
            "the missing session is reported before the extra token"
        );
    }

    // `active` checks the token first, then refuses any recovery session.
    assert_eq!(
        Active.check_proof_presence(None, Some(STEP_UP_TOKEN)),
        Ok(None)
    );
    assert_eq!(
        Active.check_proof_presence(None, None),
        Ok(Some(EpochRotationRejectV2::StepUpRequired))
    );
    assert_eq!(
        Active.check_proof_presence(None, Some("")),
        Ok(Some(EpochRotationRejectV2::StepUpRequired))
    );
    assert_eq!(
        Active.check_proof_presence(Some(RECOVERY_SESSION), None),
        Ok(Some(EpochRotationRejectV2::StepUpRequired)),
        "the missing token is reported before the extra recovery session"
    );
    assert_eq!(
        Active.check_proof_presence(Some(RECOVERY_SESSION), Some(STEP_UP_TOKEN)),
        Err(EpochRotationErrorV2::Malformed("accountRecoverySessionId"))
    );
    assert_eq!(
        Active.check_proof_presence(Some(Uuid::nil()), Some(STEP_UP_TOKEN)),
        Err(EpochRotationErrorV2::Malformed("accountRecoverySessionId"))
    );
}

#[test]
fn an_apply_failure_keeps_the_pending_bootstrap() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    let mut vault = FakeVault::new(&log);
    vault.fail_apply = true;
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(
        &material,
        &signer,
        FscpV2BootstrapAccountStateV2::NotInitialized,
    );

    let error = run(&api, &mut vault, &opts).expect_err("apply failure");
    assert!(matches!(
        error,
        FscpV2BootstrapError::Vault(VaultError::Apply)
    ));
    assert!(
        vault.pending.is_some(),
        "the accepted body stays for the repeated apply"
    );
    assert_eq!(vault.clears, 0);
    assert!(vault.applied.is_empty());
    assert_eq!(
        *log.borrow(),
        [Event::Get, Event::Put, Event::Post, Event::Apply]
    );
}

#[test]
fn an_empty_owner_is_malformed_before_any_vault_access() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    let mut vault = FakeVault::new(&log);
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(
        &material,
        &signer,
        FscpV2BootstrapAccountStateV2::NotInitialized,
    );

    let error = bootstrap(&api, &mut vault, "   ", &opts).expect_err("empty owner");
    assert!(matches!(error, FscpV2BootstrapError::Malformed("owner")));
    let error =
        block_on(retry_pending_epoch_bootstrap_v2(&api, &mut vault, "")).expect_err("empty owner");
    assert!(matches!(error, FscpV2BootstrapError::Malformed("owner")));
    let error =
        block_on(discard_pending_epoch_bootstrap_v2(&mut vault, " ")).expect_err("empty owner");
    assert!(matches!(error, FscpV2BootstrapError::Malformed("owner")));
    assert!(api.posted.borrow().is_empty());
    assert!(
        log.borrow().is_empty(),
        "the owner is checked before any vault access"
    );
}

#[test]
fn apply_receives_exactly_the_persisted_bootstrap_memories() {
    let log = log();
    let api = FakeEpochApi::new(&log);
    let mut vault = FakeVault::new(&log);
    let material = Material::new();
    let signer = LocalSigner::from(&material);
    let opts = options(
        &material,
        &signer,
        FscpV2BootstrapAccountStateV2::NotInitialized,
    );

    run(&api, &mut vault, &opts).expect("bootstrap");
    assert_eq!(vault.applied.len(), 1);
    let applied = &vault.applied[0];
    assert_eq!(
        applied.revision_pin,
        BackupRevisionPinV2::initial(NEW_EPOCH, 1, 0, 1)
    );
    assert_eq!(
        applied.backup_watermark,
        BackupWatermarkV2::empty(NEW_EPOCH)
    );
    assert_eq!(applied.new_device.device_uuid, NEW_DEVICE);
    assert_eq!(applied.new_device.key_epoch_id, NEW_EPOCH);
    assert_eq!(applied.new_device.status, FscpV2StoredDeviceStatus::Active);
    // The stored genesis bundle is the exact bundle that was sent.
    assert_eq!(
        applied.new_device.bundle,
        api.posted.borrow()[0]["newDeviceKeyBundle"],
        "the applied device record carries the persisted signed bundle"
    );
}
