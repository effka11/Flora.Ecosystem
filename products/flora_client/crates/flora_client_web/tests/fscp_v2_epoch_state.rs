#![cfg(feature = "fcs2")]

//! Epoch rotation/bootstrap vaults (`src/web/fscp_v2_store.rs`) over the durable sealed store
//! (`src/web/fscp_v2_persist.rs`).
//!
//! The real `flora-client-fscp` v2 ports and hybrid device material drive every case; only the
//! platform AEAD and the envelope slot are replaced, so the `open`/`persist` path under test is
//! the same one the browser runs. Epoch material uses real Ed25519 halves; the vault treats the
//! ML-DSA-65 halves as opaque bytes, so those use a fixed-width fixture.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    FscpV2DeviceStore, FscpV2OutboxStore, FscpV2ReplayStore, FscpV2SessionRecordV2,
    FscpV2SessionRole, FscpV2SessionStatus, FscpV2SessionStore, FscpV2StoredDeviceRecord,
    FscpV2StoredDeviceStatus, MessageReplayKeyV2, PersistedOutboundSendV2, RatchetPositionV2,
    SealedAccountIdentityV2, StoredInboundResultV2, encode_base64url_v2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
use flora_client_fscp::v2_bootstrap::{
    FscpV2AppliedBootstrapV2, FscpV2BootstrapVault, FscpV2PendingBootstrapV2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsV2,
};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, FscpV2AppliedRotationV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2, FscpV2RotationVault,
};
use flora_client_state::{
    Aead, AeadAdapter, ClientStateEnvelope, EnvelopeHeader, StateError, accept_write,
};
use flora_client_web::web::{
    FSCP_V2_DEK_ID, FSCP_V2_KIND, SealedV2Platform, V2StateSealer, V2StateVault, WebFscpV2Store,
    WebFscpV2StoreError,
};
use fscp_client::v2::{EpochRotationResetV2, InboundReplayKeysV2};
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::RootKey;
use serde_json::{Value, json};
use uuid::Uuid;

const PROFILE: &str = "fscp.v2.web.epoch.test.v1";
const USER: &str = "11111111-1111-4111-8111-111111111111";
const FOREIGN_USER: &str = "99999999-9999-4999-8999-999999999999";
const DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const OTHER_DEVICE: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const NEW_DEVICE: &str = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
const BOOTSTRAP_DEVICE: &str = "ffffffff-ffff-4fff-8fff-ffffffffffff";
const PREVIOUS_EPOCH: &str = "66666666-6666-4666-8666-666666666666";
const NEW_EPOCH: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const OTHER_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const SIGNED_PRE_KEY: &str = "44444444-4444-4444-8444-444444444444";
const ONE_TIME_PRE_KEY: &str = "55555555-5555-4555-8555-555555555555";
const MESSAGE: &str = "0192f3a4-5b6c-7d8e-9f01-23456789abcd";
const SESSION_ID: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
const SESSION_PREVIOUS: &str = "previous-session";
const SESSION_OTHER: &str = "other-session";
const SESSION_RESPONDER_PREVIOUS: &str = "responder-previous-session";
const SESSION_UNKNOWN: &str = "unknown-session";
const ROTATION_IDEMPOTENCY: &str = "12345678-1234-4234-8234-123456789abc";
const OTHER_ROTATION_IDEMPOTENCY: &str = "abcdefab-cdef-4def-8def-abcdefabcdef";
const BOOTSTRAP_IDEMPOTENCY: &str = "87654321-4321-4432-8432-210987654321";
const OTHER_BOOTSTRAP_IDEMPOTENCY: &str = "fedcba98-7654-4321-8765-43210fedcba9";

const IDENTITY_DH_SECRET: &[u8] = &[0x11; 32];
const SIGNING_ED25519_SEED: &[u8] = &[0x12; 32];
const SIGNING_ML_DSA_SEED: &[u8] = &[0x13; 32];
const SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x14; 32];
const SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x15; 64];
const ACCOUNT_ED25519_SEED: &[u8] = &[0x16; 32];
const ACCOUNT_ML_DSA_SEED: &[u8] = &[0x17; 32];
const ONE_TIME_DH_SECRET: &[u8] = &[0x18; 32];
const ONE_TIME_ML_KEM_SEED: &[u8] = &[0x19; 64];

const SEAL_KEY: [u8; 32] = [0x5a; 32];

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
// Deterministic reversible AEAD for the platform seam
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct TestAeadError;

impl std::fmt::Display for TestAeadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("test aead authentication failed")
    }
}

impl std::error::Error for TestAeadError {}

/// XOR with a 32-byte key plus an 8-byte FNV-style tag over `aad || nonce || plaintext`.
struct XorAead;

fn tag(aad: &[u8], nonce: &[u8], body: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in aad.iter().chain(nonce).chain(body) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl AeadAdapter for XorAead {
    type Key = [u8; 32];
    type Error = TestAeadError;

    async fn seal(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<Vec<u8>, Self::Error> {
        let mut out: Vec<u8> = plaintext
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ key[index % key.len()])
            .collect();
        out.extend_from_slice(&tag(aad, nonce, plaintext).to_be_bytes());
        Ok(out)
    }

    async fn open(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, Self::Error> {
        let (body, tag_bytes) =
            ciphertext.split_at(ciphertext.len().checked_sub(8).ok_or(TestAeadError)?);
        let plaintext: Vec<u8> = body
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ key[index % key.len()])
            .collect();
        if tag(aad, nonce, &plaintext).to_be_bytes() != tag_bytes {
            return Err(TestAeadError);
        }
        Ok(plaintext)
    }
}

// ---------------------------------------------------------------------------
// In-memory platform: deterministic sealer plus one envelope slot
// ---------------------------------------------------------------------------

struct TestSealer {
    profile_id: String,
    key: [u8; 32],
    nonce: Cell<u64>,
}

impl TestSealer {
    fn new(profile_id: &str, key: [u8; 32]) -> Self {
        Self {
            profile_id: profile_id.to_owned(),
            key,
            nonce: Cell::new(0),
        }
    }
}

impl V2StateSealer for TestSealer {
    async fn seal(
        &self,
        revision: u64,
        account_id: &str,
        plaintext: &[u8],
    ) -> Result<ClientStateEnvelope, WebFscpV2StoreError> {
        let counter = self.nonce.get();
        self.nonce.set(counter.wrapping_add(1));
        let mut nonce = [0_u8; 12];
        nonce[..8].copy_from_slice(&counter.to_be_bytes());
        let header = EnvelopeHeader {
            kind: FSCP_V2_KIND,
            revision,
            key_id: FSCP_V2_DEK_ID,
            aead: Aead::Aes256Gcm,
            nonce: &nonce,
            account_id,
            profile_id: &self.profile_id,
        };
        flora_client_state::seal(&XorAead, &self.key, &header, plaintext)
            .await
            .map_err(|error| WebFscpV2StoreError::Persistence(Box::new(error)))
    }

    async fn open(
        &self,
        envelope: &ClientStateEnvelope,
        account_id: &str,
    ) -> Result<Vec<u8>, WebFscpV2StoreError> {
        flora_client_state::open(
            &XorAead,
            &self.key,
            FSCP_V2_KIND,
            envelope,
            account_id,
            &self.profile_id,
        )
        .await
        .map_err(|error| match error {
            StateError::Envelope(inner) => WebFscpV2StoreError::Envelope(inner),
            StateError::Adapter(_) => WebFscpV2StoreError::Unreadable,
        })
    }
}

#[derive(Clone, Default)]
struct MemoryVault {
    slot: Rc<RefCell<Option<ClientStateEnvelope>>>,
}

impl V2StateVault for MemoryVault {
    async fn read(&self) -> Result<Option<ClientStateEnvelope>, WebFscpV2StoreError> {
        Ok(self.slot.borrow().clone())
    }

    async fn write(&self, envelope: ClientStateEnvelope) -> Result<(), WebFscpV2StoreError> {
        let stored = self.slot.borrow().clone();
        accept_write(stored.as_ref(), &envelope).map_err(WebFscpV2StoreError::Envelope)?;
        *self.slot.borrow_mut() = Some(envelope);
        Ok(())
    }
}

fn platform(vault: &MemoryVault, key: [u8; 32]) -> SealedV2Platform<TestSealer, MemoryVault> {
    SealedV2Platform::new(TestSealer::new(PROFILE, key), vault.clone())
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

fn import_into(store: &WebFscpV2Store) -> Rc<FscpV2DeviceMaterialV2> {
    let one_time = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: uuid(ONE_TIME_PRE_KEY),
        dh_secret_key: ONE_TIME_DH_SECRET,
        ml_kem_seed: ONE_TIME_ML_KEM_SEED,
    }];
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: uuid(USER),
            device_uuid: uuid(DEVICE),
            key_epoch_id: uuid(PREVIOUS_EPOCH),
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
        .expect("import material")
}

fn position(n: u32) -> RatchetPositionV2 {
    RatchetPositionV2 {
        session_id: SESSION_ID.to_owned(),
        dh_public: [0x42; 32],
        n,
    }
}

fn stored_result() -> StoredInboundResultV2 {
    StoredInboundResultV2 {
        keys: InboundReplayKeysV2 {
            message: MessageReplayKeyV2::new(uuid(DEVICE), uuid(MESSAGE)),
            position: position(1),
        },
        padded_plaintext: "{\"type\":\"blocks\"}".to_owned(),
        plaintext_json: "{\"type\":\"blocks\"}".to_owned(),
        stored_at_unix_seconds: 1_700_000_000,
    }
}

fn outbound() -> PersistedOutboundSendV2 {
    PersistedOutboundSendV2 {
        message_uuid: uuid(MESSAGE),
        wire: "fscp2:exact-wire-bytes".to_owned(),
        created_at: "2026-12-05T09:00:00.000Z".to_owned(),
        acknowledged: false,
    }
}

fn device_record(device_uuid: Uuid, key_epoch_id: Uuid) -> FscpV2StoredDeviceRecord {
    FscpV2StoredDeviceRecord {
        device_uuid,
        key_epoch_id,
        status: FscpV2StoredDeviceStatus::Active,
        bundle: json!({"version": 2, "deviceUuid": device_uuid}),
    }
}

fn session_record(
    session_id: &str,
    own_device_uuid: Uuid,
    initiator_device_uuid: Uuid,
    initiator_key_epoch_id: Uuid,
    responder_key_epoch_id: Uuid,
) -> FscpV2SessionRecordV2 {
    FscpV2SessionRecordV2 {
        session_id: session_id.to_owned(),
        own_device_uuid,
        role: if own_device_uuid == initiator_device_uuid {
            FscpV2SessionRole::Initiator
        } else {
            FscpV2SessionRole::Responder
        },
        state: json!({
            "initiatorDeviceUuid": initiator_device_uuid,
            "initiatorKeyEpochId": initiator_key_epoch_id,
            "responderKeyEpochId": responder_key_epoch_id,
        }),
        status: FscpV2SessionStatus::Ready,
        consecutive_key_mismatches: 0,
    }
}

fn unknown_epoch_session(session_id: &str) -> FscpV2SessionRecordV2 {
    FscpV2SessionRecordV2 {
        session_id: session_id.to_owned(),
        own_device_uuid: uuid(DEVICE),
        role: FscpV2SessionRole::Responder,
        state: json!({}),
        status: FscpV2SessionStatus::Ready,
        consecutive_key_mismatches: 0,
    }
}

fn epoch_material(key_epoch_id: Uuid, seed: u8) -> FscpV2RotationEpochMaterialV2 {
    let ed25519_private = [seed; 32];
    let ml_dsa_private = [seed.wrapping_add(1); 32];
    let ed25519_public = *Ed25519Keypair::from_seed(&ed25519_private)
        .public_key()
        .as_bytes();
    FscpV2RotationEpochMaterialV2::new(
        key_epoch_id,
        RootKey::from_bytes([seed.wrapping_add(2); 32]),
        &BackupAccountIdentityKeysV2 {
            ed25519_private_key: &ed25519_private,
            ml_dsa65_private_key: &ml_dsa_private,
            ed25519_public_key: &ed25519_public,
            ml_dsa65_public_key: &[seed.wrapping_add(4); 1952],
        },
    )
    .expect("epoch material")
}

fn rotation_reset(previous_epoch_id: Uuid, new_epoch_id: Uuid) -> EpochRotationResetV2 {
    EpochRotationResetV2 {
        previous_primary_key_epoch_id: previous_epoch_id,
        new_key_epoch_id: new_epoch_id,
        backup_watermark: BackupWatermarkV2::empty(new_epoch_id),
        revision_pin: BackupRevisionPinV2::initial(new_epoch_id, 7, 3, 2),
    }
}

fn pending_rotation(
    new_epoch_id: Uuid,
    idempotency_key: Uuid,
    previous_epoch_id: Uuid,
) -> FscpV2PendingRotationV2 {
    FscpV2PendingRotationV2 {
        new_key_epoch_id: new_epoch_id,
        idempotency_key,
        body: json!({
            "idempotencyKey": idempotency_key,
            "newKeyEpochId": new_epoch_id,
            "kind": "rotation"
        }),
        reset: rotation_reset(previous_epoch_id, new_epoch_id),
        new_device: device_record(uuid(NEW_DEVICE), new_epoch_id),
        epoch_material: epoch_material(new_epoch_id, 0x31),
    }
}

fn pending_bootstrap(new_epoch_id: Uuid, idempotency_key: Uuid) -> FscpV2PendingBootstrapV2 {
    FscpV2PendingBootstrapV2 {
        new_key_epoch_id: new_epoch_id,
        idempotency_key,
        body: json!({
            "idempotencyKey": idempotency_key,
            "newKeyEpochId": new_epoch_id,
            "kind": "bootstrap"
        }),
        new_device: device_record(uuid(BOOTSTRAP_DEVICE), new_epoch_id),
        epoch_material: epoch_material(new_epoch_id, 0x41),
        revision_pin: BackupRevisionPinV2::initial(new_epoch_id, 5, 2, 1),
        backup_watermark: BackupWatermarkV2::empty(new_epoch_id),
    }
}

fn applied_rotation(pending: &FscpV2PendingRotationV2) -> FscpV2AppliedRotationV2 {
    FscpV2AppliedRotationV2 {
        reset: pending.reset,
        new_device: pending.new_device.clone(),
    }
}

fn applied_bootstrap(pending: &FscpV2PendingBootstrapV2) -> FscpV2AppliedBootstrapV2 {
    FscpV2AppliedBootstrapV2 {
        new_device: pending.new_device.clone(),
        revision_pin: pending.revision_pin,
        backup_watermark: pending.backup_watermark,
    }
}

fn assert_material_eq(left: &FscpV2RotationEpochMaterialV2, right: &FscpV2RotationEpochMaterialV2) {
    assert_eq!(left.key_epoch_id, right.key_epoch_id);
    assert_eq!(left.root_key.as_bytes(), right.root_key.as_bytes());
    assert_eq!(left.ed25519_public_key, right.ed25519_public_key);
    assert_eq!(left.ml_dsa_65_public_key, right.ml_dsa_65_public_key);
    assert_eq!(left.ed25519_private_key(), right.ed25519_private_key());
    assert_eq!(left.ml_dsa_65_private_key(), right.ml_dsa_65_private_key());
}

/// Open the sealed `fscp.v2` envelope the way `open_with_platform` does and parse its payload.
async fn open_persisted_payload(envelope: &ClientStateEnvelope) -> Value {
    let sealer = TestSealer::new(PROFILE, SEAL_KEY);
    let plaintext = sealer
        .open(envelope, USER)
        .await
        .expect("open the persisted payload");
    serde_json::from_slice(&plaintext).expect("persisted payload json")
}

fn assert_persisted_epoch_material(entry: &Value, material: &FscpV2RotationEpochMaterialV2) {
    for field in [
        "keyEpochId",
        "rootKey",
        "ed25519PublicKey",
        "mlDsa65PublicKey",
        "ed25519PrivateKey",
        "mlDsa65PrivateKey",
    ] {
        assert!(
            entry.get(field).and_then(Value::as_str).is_some(),
            "persisted epoch material is missing {field}"
        );
    }
    assert_eq!(entry["keyEpochId"], json!(material.key_epoch_id));
    assert_eq!(
        entry["rootKey"],
        json!(encode_base64url_v2(material.root_key.as_bytes()))
    );
    assert_eq!(
        entry["ed25519PublicKey"],
        json!(encode_base64url_v2(&material.ed25519_public_key))
    );
    assert_eq!(
        entry["mlDsa65PublicKey"],
        json!(encode_base64url_v2(&material.ml_dsa_65_public_key))
    );
    assert_eq!(
        entry["ed25519PrivateKey"],
        json!(encode_base64url_v2(material.ed25519_private_key()))
    );
    assert_eq!(
        entry["mlDsa65PrivateKey"],
        json!(encode_base64url_v2(material.ml_dsa_65_private_key()))
    );
}

fn assert_persisted_pin_and_watermark(
    payload: &Value,
    pin: BackupRevisionPinV2,
    watermark: BackupWatermarkV2,
) {
    assert_eq!(
        payload["revisionPin"],
        json!({
            "primaryKeyEpochId": pin.primary_key_epoch_id,
            "backupRevision": pin.backup_revision,
            "recoveryRevision": pin.recovery_revision,
            "epochSetRevision": pin.epoch_set_revision,
        })
    );
    assert_eq!(
        payload["watermark"],
        json!({
            "primaryKeyEpochId": watermark.primary_key_epoch_id,
            "lastBackupRevision": watermark.last_backup_revision,
            "lastRecoveryRevision": watermark.last_recovery_revision,
        })
    );
}

// ---------------------------------------------------------------------------
// Rotation vault
// ---------------------------------------------------------------------------

#[test]
fn rotation_vault_put_get_conflict_clear_and_copy_isolation() {
    block_on(async {
        let mut store = WebFscpV2Store::new(USER).expect("store");
        assert!(
            store
                .get_pending_rotation(USER)
                .await
                .expect("read empty")
                .is_none()
        );

        let pending = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        store
            .put_pending_rotation(USER, &pending)
            .await
            .expect("put");

        let stored = store
            .get_pending_rotation(USER)
            .await
            .expect("get")
            .expect("pending");
        assert_eq!(stored.new_key_epoch_id, pending.new_key_epoch_id);
        assert_eq!(stored.idempotency_key, pending.idempotency_key);
        assert_eq!(stored.body, pending.body);
        assert_eq!(stored.reset, pending.reset);
        assert_eq!(stored.new_device, pending.new_device);
        assert_material_eq(&stored.epoch_material, &pending.epoch_material);

        // `get` returns an owned copy: mutating it cannot reach the vault.
        let mut detached = stored;
        detached.body = json!({"mutated": true});
        let again = store
            .get_pending_rotation(USER)
            .await
            .expect("get")
            .expect("pending");
        assert_eq!(again.body, pending.body);

        let conflicting_idempotency = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(OTHER_ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        assert!(matches!(
            store
                .put_pending_rotation(USER, &conflicting_idempotency)
                .await,
            Err(WebFscpV2StoreError::PendingRotationMismatch)
        ));
        let conflicting_epoch = pending_rotation(
            uuid(OTHER_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        assert!(matches!(
            store.put_pending_rotation(USER, &conflicting_epoch).await,
            Err(WebFscpV2StoreError::PendingRotationMismatch)
        ));
        assert_eq!(
            store
                .get_pending_rotation(USER)
                .await
                .expect("get")
                .expect("pending")
                .body,
            pending.body,
            "a refused put leaves the stored record untouched"
        );

        store.clear_pending_rotation(USER).await.expect("clear");
        assert!(
            store
                .get_pending_rotation(USER)
                .await
                .expect("read cleared")
                .is_none()
        );
    });
}

#[test]
fn apply_rotation_purges_the_previous_epoch() {
    block_on(async {
        let mut store = WebFscpV2Store::new(USER).expect("store");
        let device_material = import_into(&store);
        let device_key_id = device_material.device_key_id();

        let previous_device = device_record(uuid(DEVICE), uuid(PREVIOUS_EPOCH));
        store
            .put_device_record(USER, &previous_device)
            .await
            .expect("device");
        let other_device = device_record(uuid(OTHER_DEVICE), uuid(OTHER_EPOCH));
        store
            .put_device_record(USER, &other_device)
            .await
            .expect("device");

        let previous_identity = SealedAccountIdentityV2::from_host_sealed(vec![0x01]);
        store
            .put_sealed_account_identity(USER, &uuid(PREVIOUS_EPOCH), &previous_identity)
            .await
            .expect("identity");
        let other_identity = SealedAccountIdentityV2::from_host_sealed(vec![0x02]);
        store
            .put_sealed_account_identity(USER, &uuid(OTHER_EPOCH), &other_identity)
            .await
            .expect("identity");

        let previous_session = session_record(
            SESSION_PREVIOUS,
            uuid(DEVICE),
            uuid(DEVICE),
            uuid(PREVIOUS_EPOCH),
            uuid(OTHER_EPOCH),
        );
        store
            .put_session(USER, &previous_session)
            .await
            .expect("session");
        let other_session = session_record(
            SESSION_OTHER,
            uuid(DEVICE),
            uuid(DEVICE),
            uuid(OTHER_EPOCH),
            uuid(PREVIOUS_EPOCH),
        );
        store
            .put_session(USER, &other_session)
            .await
            .expect("session");
        let responder_previous = session_record(
            SESSION_RESPONDER_PREVIOUS,
            uuid(DEVICE),
            uuid(OTHER_DEVICE),
            uuid(OTHER_EPOCH),
            uuid(PREVIOUS_EPOCH),
        );
        store
            .put_session(USER, &responder_previous)
            .await
            .expect("session");
        let unknown_session = unknown_epoch_session(SESSION_UNKNOWN);
        store
            .put_session(USER, &unknown_session)
            .await
            .expect("session");

        let inbound = stored_result();
        store.put_stored_inbound(&inbound).await.expect("inbound");
        let extra_position = position(9);
        store
            .put_ratchet_position(&extra_position)
            .await
            .expect("position");
        let outbound_record = outbound();
        store
            .put_pending_send(&outbound_record)
            .await
            .expect("outbox");

        let bootstrap = pending_bootstrap(uuid(OTHER_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        store
            .put_pending_bootstrap(USER, &bootstrap)
            .await
            .expect("bootstrap");

        let pending = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        store
            .put_pending_rotation(USER, &pending)
            .await
            .expect("rotation");
        let applied = applied_rotation(&pending);
        store.apply_rotation(USER, &applied).await.expect("apply");

        assert!(
            store
                .get_pending_rotation(USER)
                .await
                .expect("rotation read")
                .is_none()
        );
        assert!(
            store
                .get_pending_bootstrap(USER)
                .await
                .expect("bootstrap read")
                .is_none(),
            "a rotation drops a pending bootstrap"
        );

        assert!(
            store
                .get_device_record(USER, &uuid(DEVICE))
                .await
                .expect("device read")
                .is_none(),
            "the previous epoch's device record is dropped"
        );
        assert_eq!(
            store
                .get_device_record(USER, &uuid(OTHER_DEVICE))
                .await
                .expect("device read"),
            Some(other_device)
        );
        assert_eq!(
            store
                .get_device_record(USER, &uuid(NEW_DEVICE))
                .await
                .expect("device read"),
            Some(applied.new_device.clone())
        );

        assert!(
            store
                .get_sealed_account_identity(USER, &uuid(PREVIOUS_EPOCH))
                .await
                .expect("identity read")
                .is_none(),
            "the previous epoch's sealed identity is dropped"
        );
        assert_eq!(
            store
                .get_sealed_account_identity(USER, &uuid(OTHER_EPOCH))
                .await
                .expect("identity read"),
            Some(other_identity)
        );

        assert!(
            store
                .get_session(USER, SESSION_PREVIOUS)
                .await
                .expect("session read")
                .is_none(),
            "a session owned by the previous epoch is dropped"
        );
        assert!(
            store
                .get_session(USER, SESSION_RESPONDER_PREVIOUS)
                .await
                .expect("session read")
                .is_none(),
            "the responder-side previous epoch is dropped"
        );
        assert!(
            store
                .get_session(USER, SESSION_UNKNOWN)
                .await
                .expect("session read")
                .is_none(),
            "a session with an unreadable epoch is dropped fail-closed"
        );
        assert_eq!(
            store
                .get_session(USER, SESSION_OTHER)
                .await
                .expect("session read"),
            Some(other_session)
        );

        assert!(
            store
                .get_stored_inbound(&inbound.keys.message)
                .await
                .expect("inbound read")
                .is_none()
        );
        assert!(
            !store
                .has_ratchet_position(&extra_position)
                .await
                .expect("position read")
        );
        assert!(
            store
                .get_pending_send(&outbound_record.message_uuid)
                .await
                .expect("outbox read")
                .is_none()
        );

        assert_eq!(
            store
                .device_material()
                .expect("material read")
                .expect("material")
                .device_key_id(),
            device_key_id,
            "the rotation leaves the live device material to the host adapter"
        );
    });
}

#[test]
fn apply_rotation_requires_a_matching_pending_record() {
    block_on(async {
        let mut store = WebFscpV2Store::new(USER).expect("store");
        let without_pending = FscpV2AppliedRotationV2 {
            reset: rotation_reset(uuid(PREVIOUS_EPOCH), uuid(NEW_EPOCH)),
            new_device: device_record(uuid(NEW_DEVICE), uuid(NEW_EPOCH)),
        };
        assert!(matches!(
            store.apply_rotation(USER, &without_pending).await,
            Err(WebFscpV2StoreError::MissingPendingRotation)
        ));

        let pending = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        store
            .put_pending_rotation(USER, &pending)
            .await
            .expect("put");

        let wrong_reset = FscpV2AppliedRotationV2 {
            reset: rotation_reset(uuid(PREVIOUS_EPOCH), uuid(OTHER_EPOCH)),
            new_device: device_record(uuid(NEW_DEVICE), uuid(NEW_EPOCH)),
        };
        assert!(matches!(
            store.apply_rotation(USER, &wrong_reset).await,
            Err(WebFscpV2StoreError::PendingRotationMismatch)
        ));
        let wrong_device = FscpV2AppliedRotationV2 {
            reset: pending.reset,
            new_device: device_record(uuid(NEW_DEVICE), uuid(OTHER_EPOCH)),
        };
        assert!(matches!(
            store.apply_rotation(USER, &wrong_device).await,
            Err(WebFscpV2StoreError::PendingRotationMismatch)
        ));
        assert!(
            store
                .get_pending_rotation(USER)
                .await
                .expect("get")
                .is_some(),
            "a refused apply leaves the pending record intact"
        );
    });
}

// ---------------------------------------------------------------------------
// Bootstrap vault
// ---------------------------------------------------------------------------

#[test]
fn bootstrap_vault_put_get_conflict_clear_and_copy_isolation() {
    block_on(async {
        let mut store = WebFscpV2Store::new(USER).expect("store");
        assert!(
            store
                .get_pending_bootstrap(USER)
                .await
                .expect("read empty")
                .is_none()
        );

        let pending = pending_bootstrap(uuid(OTHER_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        store
            .put_pending_bootstrap(USER, &pending)
            .await
            .expect("put");

        let stored = store
            .get_pending_bootstrap(USER)
            .await
            .expect("get")
            .expect("pending");
        assert_eq!(stored.new_key_epoch_id, pending.new_key_epoch_id);
        assert_eq!(stored.idempotency_key, pending.idempotency_key);
        assert_eq!(stored.body, pending.body);
        assert_eq!(stored.new_device, pending.new_device);
        assert_eq!(stored.revision_pin, pending.revision_pin);
        assert_eq!(stored.backup_watermark, pending.backup_watermark);
        assert_material_eq(&stored.epoch_material, &pending.epoch_material);

        // `get` returns an owned copy: mutating it cannot reach the vault.
        let mut detached = stored;
        detached.body = json!({"mutated": true});
        let again = store
            .get_pending_bootstrap(USER)
            .await
            .expect("get")
            .expect("pending");
        assert_eq!(again.body, pending.body);

        let conflicting_idempotency =
            pending_bootstrap(uuid(OTHER_EPOCH), uuid(OTHER_BOOTSTRAP_IDEMPOTENCY));
        assert!(matches!(
            store
                .put_pending_bootstrap(USER, &conflicting_idempotency)
                .await,
            Err(WebFscpV2StoreError::PendingBootstrapMismatch)
        ));
        let conflicting_epoch = pending_bootstrap(uuid(NEW_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        assert!(matches!(
            store.put_pending_bootstrap(USER, &conflicting_epoch).await,
            Err(WebFscpV2StoreError::PendingBootstrapMismatch)
        ));
        assert_eq!(
            store
                .get_pending_bootstrap(USER)
                .await
                .expect("get")
                .expect("pending")
                .body,
            pending.body,
            "a refused put leaves the stored record untouched"
        );

        store.clear_pending_bootstrap(USER).await.expect("clear");
        assert!(
            store
                .get_pending_bootstrap(USER)
                .await
                .expect("read cleared")
                .is_none()
        );
    });
}

#[test]
fn apply_bootstrap_wipes_every_local_map() {
    block_on(async {
        let mut store = WebFscpV2Store::new(USER).expect("store");
        let device_material = import_into(&store);
        let device_key_id = device_material.device_key_id();

        store
            .put_device_record(USER, &device_record(uuid(DEVICE), uuid(PREVIOUS_EPOCH)))
            .await
            .expect("device");
        store
            .put_sealed_account_identity(
                USER,
                &uuid(PREVIOUS_EPOCH),
                &SealedAccountIdentityV2::from_host_sealed(vec![0x01]),
            )
            .await
            .expect("identity");
        store
            .put_session(
                USER,
                &session_record(
                    SESSION_PREVIOUS,
                    uuid(DEVICE),
                    uuid(DEVICE),
                    uuid(PREVIOUS_EPOCH),
                    uuid(OTHER_EPOCH),
                ),
            )
            .await
            .expect("session");

        // Populate an applied epoch and the revision pin/watermark through a real rotation.
        let seeding_rotation = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        store
            .put_pending_rotation(USER, &seeding_rotation)
            .await
            .expect("seed rotation");
        store
            .apply_rotation(USER, &applied_rotation(&seeding_rotation))
            .await
            .expect("seed apply");

        // State the bootstrap must wipe: a pending rotation and post-rotation maps.
        store
            .put_pending_rotation(
                USER,
                &pending_rotation(
                    uuid(OTHER_EPOCH),
                    uuid(OTHER_ROTATION_IDEMPOTENCY),
                    uuid(NEW_EPOCH),
                ),
            )
            .await
            .expect("stale rotation");
        store
            .put_session(
                USER,
                &session_record(
                    SESSION_OTHER,
                    uuid(DEVICE),
                    uuid(DEVICE),
                    uuid(NEW_EPOCH),
                    uuid(NEW_EPOCH),
                ),
            )
            .await
            .expect("session");
        store
            .put_device_record(USER, &device_record(uuid(OTHER_DEVICE), uuid(OTHER_EPOCH)))
            .await
            .expect("device");
        store
            .put_sealed_account_identity(
                USER,
                &uuid(OTHER_EPOCH),
                &SealedAccountIdentityV2::from_host_sealed(vec![0x02]),
            )
            .await
            .expect("identity");
        let inbound = stored_result();
        store.put_stored_inbound(&inbound).await.expect("inbound");
        let extra_position = position(9);
        store
            .put_ratchet_position(&extra_position)
            .await
            .expect("position");
        let outbound_record = outbound();
        store
            .put_pending_send(&outbound_record)
            .await
            .expect("outbox");

        let bootstrap = pending_bootstrap(uuid(OTHER_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        store
            .put_pending_bootstrap(USER, &bootstrap)
            .await
            .expect("bootstrap");
        let applied = applied_bootstrap(&bootstrap);
        store.apply_bootstrap(USER, &applied).await.expect("apply");

        assert!(
            store
                .get_pending_rotation(USER)
                .await
                .expect("rotation read")
                .is_none(),
            "a bootstrap drops a pending rotation"
        );
        assert!(
            store
                .get_pending_bootstrap(USER)
                .await
                .expect("bootstrap read")
                .is_none()
        );

        for device_uuid in [uuid(DEVICE), uuid(OTHER_DEVICE), uuid(NEW_DEVICE)] {
            assert!(
                store
                    .get_device_record(USER, &device_uuid)
                    .await
                    .expect("device read")
                    .is_none(),
                "every pre-bootstrap device record is dropped"
            );
        }
        assert_eq!(
            store
                .get_device_record(USER, &uuid(BOOTSTRAP_DEVICE))
                .await
                .expect("device read"),
            Some(applied.new_device.clone())
        );

        for key_epoch_id in [uuid(PREVIOUS_EPOCH), uuid(NEW_EPOCH), uuid(OTHER_EPOCH)] {
            assert!(
                store
                    .get_sealed_account_identity(USER, &key_epoch_id)
                    .await
                    .expect("identity read")
                    .is_none(),
                "every pre-bootstrap sealed identity is dropped"
            );
        }

        for session_id in [SESSION_PREVIOUS, SESSION_OTHER] {
            assert!(
                store
                    .get_session(USER, session_id)
                    .await
                    .expect("session read")
                    .is_none(),
                "every pre-bootstrap session is dropped"
            );
        }

        assert!(
            store
                .get_stored_inbound(&inbound.keys.message)
                .await
                .expect("inbound read")
                .is_none()
        );
        assert!(
            !store
                .has_ratchet_position(&extra_position)
                .await
                .expect("position read")
        );
        assert!(
            store
                .get_pending_send(&outbound_record.message_uuid)
                .await
                .expect("outbox read")
                .is_none()
        );

        assert_eq!(
            store
                .device_material()
                .expect("material read")
                .expect("material")
                .device_key_id(),
            device_key_id,
            "the bootstrap leaves the live device material to the host adapter"
        );
    });
}

#[test]
fn apply_bootstrap_requires_a_matching_pending_record() {
    block_on(async {
        let mut store = WebFscpV2Store::new(USER).expect("store");
        let bootstrap = pending_bootstrap(uuid(OTHER_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        assert!(matches!(
            store
                .apply_bootstrap(USER, &applied_bootstrap(&bootstrap))
                .await,
            Err(WebFscpV2StoreError::MissingPendingBootstrap)
        ));

        store
            .put_pending_bootstrap(USER, &bootstrap)
            .await
            .expect("put");

        let mut wrong_device = bootstrap.new_device.clone();
        wrong_device.status = FscpV2StoredDeviceStatus::Pending;
        let wrong_device = FscpV2AppliedBootstrapV2 {
            new_device: wrong_device,
            revision_pin: bootstrap.revision_pin,
            backup_watermark: bootstrap.backup_watermark,
        };
        assert!(matches!(
            store.apply_bootstrap(USER, &wrong_device).await,
            Err(WebFscpV2StoreError::PendingBootstrapMismatch)
        ));

        let wrong_pin = FscpV2AppliedBootstrapV2 {
            new_device: bootstrap.new_device.clone(),
            revision_pin: BackupRevisionPinV2 {
                backup_revision: bootstrap.revision_pin.backup_revision + 1,
                ..bootstrap.revision_pin
            },
            backup_watermark: bootstrap.backup_watermark,
        };
        assert!(matches!(
            store.apply_bootstrap(USER, &wrong_pin).await,
            Err(WebFscpV2StoreError::PendingBootstrapMismatch)
        ));

        let wrong_watermark = FscpV2AppliedBootstrapV2 {
            new_device: bootstrap.new_device.clone(),
            revision_pin: bootstrap.revision_pin,
            backup_watermark: BackupWatermarkV2 {
                last_backup_revision: 1,
                ..bootstrap.backup_watermark
            },
        };
        assert!(matches!(
            store.apply_bootstrap(USER, &wrong_watermark).await,
            Err(WebFscpV2StoreError::PendingBootstrapMismatch)
        ));
        assert!(
            store
                .get_pending_bootstrap(USER)
                .await
                .expect("get")
                .is_some(),
            "a refused apply leaves the pending record intact"
        );
    });
}

// ---------------------------------------------------------------------------
// Owner boundary
// ---------------------------------------------------------------------------

#[test]
fn rotation_and_bootstrap_vaults_are_owner_bound() {
    block_on(async {
        let mut store = WebFscpV2Store::new(USER).expect("store");
        let rotation = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        assert!(matches!(
            store.get_pending_rotation(FOREIGN_USER).await,
            Err(WebFscpV2StoreError::ForeignOwner)
        ));
        assert!(matches!(
            store.put_pending_rotation(FOREIGN_USER, &rotation).await,
            Err(WebFscpV2StoreError::ForeignOwner)
        ));
        assert!(matches!(
            store.clear_pending_rotation(FOREIGN_USER).await,
            Err(WebFscpV2StoreError::ForeignOwner)
        ));
        assert!(matches!(
            store
                .apply_rotation(FOREIGN_USER, &applied_rotation(&rotation))
                .await,
            Err(WebFscpV2StoreError::ForeignOwner)
        ));

        let bootstrap = pending_bootstrap(uuid(OTHER_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        assert!(matches!(
            store.get_pending_bootstrap(FOREIGN_USER).await,
            Err(WebFscpV2StoreError::ForeignOwner)
        ));
        assert!(matches!(
            store.put_pending_bootstrap(FOREIGN_USER, &bootstrap).await,
            Err(WebFscpV2StoreError::ForeignOwner)
        ));
        assert!(matches!(
            store.clear_pending_bootstrap(FOREIGN_USER).await,
            Err(WebFscpV2StoreError::ForeignOwner)
        ));
        assert!(matches!(
            store
                .apply_bootstrap(FOREIGN_USER, &applied_bootstrap(&bootstrap))
                .await,
            Err(WebFscpV2StoreError::ForeignOwner)
        ));

        assert!(
            store
                .get_pending_rotation(USER)
                .await
                .expect("own rotation read")
                .is_none()
        );
        assert!(
            store
                .get_pending_bootstrap(USER)
                .await
                .expect("own bootstrap read")
                .is_none()
        );
    });
}

// ---------------------------------------------------------------------------
// Durable round-trip
// ---------------------------------------------------------------------------

#[test]
fn epoch_state_survives_persist_and_open() {
    block_on(async {
        let vault = MemoryVault::default();
        let mut store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        let device_material = import_into(&store);
        let device_key_id = device_material.device_key_id();

        let inbound = stored_result();
        store.put_stored_inbound(&inbound).await.expect("inbound");
        let outbound_record = outbound();
        store
            .put_pending_send(&outbound_record)
            .await
            .expect("outbox");
        let device = device_record(uuid(DEVICE), uuid(PREVIOUS_EPOCH));
        store
            .put_device_record(USER, &device)
            .await
            .expect("device");
        let identity = SealedAccountIdentityV2::from_host_sealed(vec![0x31]);
        store
            .put_sealed_account_identity(USER, &uuid(PREVIOUS_EPOCH), &identity)
            .await
            .expect("identity");
        let session = session_record(
            SESSION_PREVIOUS,
            uuid(DEVICE),
            uuid(DEVICE),
            uuid(PREVIOUS_EPOCH),
            uuid(OTHER_EPOCH),
        );
        store.put_session(USER, &session).await.expect("session");

        let rotation = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        store
            .put_pending_rotation(USER, &rotation)
            .await
            .expect("rotation");
        let bootstrap = pending_bootstrap(uuid(OTHER_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        store
            .put_pending_bootstrap(USER, &bootstrap)
            .await
            .expect("bootstrap");

        store.persist().await.expect("persist");
        drop(store);

        let mut reopened = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("reopen");

        // The v1 payload fields survive next to the new epoch state.
        assert_eq!(
            reopened
                .device_material()
                .expect("material read")
                .expect("material")
                .device_key_id(),
            device_key_id
        );
        assert_eq!(
            reopened
                .get_stored_inbound(&inbound.keys.message)
                .await
                .expect("inbound read"),
            Some(inbound.clone())
        );
        assert_eq!(
            reopened
                .get_pending_send(&outbound_record.message_uuid)
                .await
                .expect("outbox read"),
            Some(outbound_record.clone())
        );
        assert_eq!(
            reopened
                .get_device_record(USER, &device.device_uuid)
                .await
                .expect("device read"),
            Some(device.clone())
        );
        assert_eq!(
            reopened
                .get_sealed_account_identity(USER, &uuid(PREVIOUS_EPOCH))
                .await
                .expect("identity read"),
            Some(identity)
        );
        assert_eq!(
            reopened
                .get_session(USER, SESSION_PREVIOUS)
                .await
                .expect("session read"),
            Some(session)
        );

        // Both pending records and every private half come back intact.
        let expected_rotation = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        let restored_rotation = reopened
            .get_pending_rotation(USER)
            .await
            .expect("rotation read")
            .expect("rotation");
        assert_eq!(
            restored_rotation.new_key_epoch_id,
            expected_rotation.new_key_epoch_id
        );
        assert_eq!(
            restored_rotation.idempotency_key,
            expected_rotation.idempotency_key
        );
        assert_eq!(restored_rotation.body, expected_rotation.body);
        assert_eq!(restored_rotation.reset, expected_rotation.reset);
        assert_eq!(restored_rotation.new_device, expected_rotation.new_device);
        assert_material_eq(
            &restored_rotation.epoch_material,
            &expected_rotation.epoch_material,
        );

        let expected_bootstrap = pending_bootstrap(uuid(OTHER_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        let restored_bootstrap = reopened
            .get_pending_bootstrap(USER)
            .await
            .expect("bootstrap read")
            .expect("bootstrap");
        assert_eq!(
            restored_bootstrap.new_key_epoch_id,
            expected_bootstrap.new_key_epoch_id
        );
        assert_eq!(
            restored_bootstrap.idempotency_key,
            expected_bootstrap.idempotency_key
        );
        assert_eq!(restored_bootstrap.body, expected_bootstrap.body);
        assert_eq!(restored_bootstrap.new_device, expected_bootstrap.new_device);
        assert_eq!(
            restored_bootstrap.revision_pin,
            expected_bootstrap.revision_pin
        );
        assert_eq!(
            restored_bootstrap.backup_watermark,
            expected_bootstrap.backup_watermark
        );
        assert_material_eq(
            &restored_bootstrap.epoch_material,
            &expected_bootstrap.epoch_material,
        );

        // The restored rotation is usable and the recovery path still purges the old epoch.
        reopened
            .apply_rotation(USER, &applied_rotation(&restored_rotation))
            .await
            .expect("apply restored rotation");
        assert!(
            reopened
                .get_pending_rotation(USER)
                .await
                .expect("rotation read")
                .is_none()
        );
        assert!(
            reopened
                .get_pending_bootstrap(USER)
                .await
                .expect("bootstrap read")
                .is_none()
        );
        assert!(
            reopened
                .get_device_record(USER, &uuid(DEVICE))
                .await
                .expect("device read")
                .is_none()
        );
        assert!(
            reopened
                .get_session(USER, SESSION_PREVIOUS)
                .await
                .expect("session read")
                .is_none()
        );
        assert!(
            reopened
                .get_stored_inbound(&inbound.keys.message)
                .await
                .expect("inbound read")
                .is_none()
        );

        reopened
            .persist()
            .await
            .expect("persist the reopened state");
    });
}

#[test]
fn persisted_payload_records_the_applied_pin_watermark_and_epoch_material() {
    block_on(async {
        let vault = MemoryVault::default();
        let mut store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");

        // Rotation: the applied reset pin/watermark and the new epoch material reach the payload.
        let rotation_pending = pending_rotation(
            uuid(NEW_EPOCH),
            uuid(ROTATION_IDEMPOTENCY),
            uuid(PREVIOUS_EPOCH),
        );
        store
            .put_pending_rotation(USER, &rotation_pending)
            .await
            .expect("put rotation");
        let rotation_applied = applied_rotation(&rotation_pending);
        store
            .apply_rotation(USER, &rotation_applied)
            .await
            .expect("apply rotation");
        store.persist().await.expect("persist rotation");

        let rotation_envelope = vault.slot.borrow().clone().expect("rotation envelope");
        let rotation_payload = open_persisted_payload(&rotation_envelope).await;
        assert_eq!(rotation_payload["version"].as_u64(), Some(5));
        assert_persisted_pin_and_watermark(
            &rotation_payload,
            rotation_applied.reset.revision_pin,
            rotation_applied.reset.backup_watermark,
        );
        let rotation_epochs = rotation_payload["appliedEpochs"]
            .as_array()
            .expect("appliedEpochs array");
        assert_eq!(rotation_epochs.len(), 1);
        assert_eq!(
            rotation_epochs[0]["keyEpochId"],
            json!(rotation_applied.reset.new_key_epoch_id)
        );
        assert_persisted_epoch_material(&rotation_epochs[0], &rotation_pending.epoch_material);

        // Bootstrap: its pin/watermark and material replace everything, and both pending
        // records are gone from the payload.
        let stale_rotation = pending_rotation(
            uuid(OTHER_EPOCH),
            uuid(OTHER_ROTATION_IDEMPOTENCY),
            uuid(NEW_EPOCH),
        );
        store
            .put_pending_rotation(USER, &stale_rotation)
            .await
            .expect("stale rotation");
        let bootstrap_pending = pending_bootstrap(uuid(OTHER_EPOCH), uuid(BOOTSTRAP_IDEMPOTENCY));
        store
            .put_pending_bootstrap(USER, &bootstrap_pending)
            .await
            .expect("put bootstrap");
        let bootstrap_applied = applied_bootstrap(&bootstrap_pending);
        store
            .apply_bootstrap(USER, &bootstrap_applied)
            .await
            .expect("apply bootstrap");
        store.persist().await.expect("persist bootstrap");

        let bootstrap_envelope = vault.slot.borrow().clone().expect("bootstrap envelope");
        let bootstrap_payload = open_persisted_payload(&bootstrap_envelope).await;
        assert_eq!(bootstrap_payload["version"].as_u64(), Some(5));
        assert_persisted_pin_and_watermark(
            &bootstrap_payload,
            bootstrap_pending.revision_pin,
            bootstrap_pending.backup_watermark,
        );
        let bootstrap_epochs = bootstrap_payload["appliedEpochs"]
            .as_array()
            .expect("appliedEpochs array");
        assert_eq!(bootstrap_epochs.len(), 1);
        assert_eq!(
            bootstrap_epochs[0]["keyEpochId"],
            json!(bootstrap_pending.new_key_epoch_id)
        );
        assert_persisted_epoch_material(&bootstrap_epochs[0], &bootstrap_pending.epoch_material);
        assert!(
            bootstrap_payload
                .get("pendingRotation")
                .is_none_or(Value::is_null),
            "the bootstrap payload has no pending rotation"
        );
        assert!(
            bootstrap_payload
                .get("pendingBootstrap")
                .is_none_or(Value::is_null),
            "the bootstrap payload has no pending bootstrap"
        );
    });
}
