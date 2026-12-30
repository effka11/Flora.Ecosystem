#![cfg(feature = "fcs2")]

//! Durable sealed store (`src/web/fscp_v2_persist.rs`) over an in-memory sealer and vault.
//!
//! The real `flora-client-fscp` v2 ports and device material drive every case; only the platform
//! AEAD and the envelope slot are replaced, so the `open`/`persist` path under test is the same one
//! the browser runs. No crypto is mocked: the fake AEAD is a deterministic reversible stand-in for
//! WebCrypto, and the material is the real hybrid keygen.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    AccountIdentityPublicV2, FscpV2DeviceStore, FscpV2OutboxStore, FscpV2ReplayStore,
    FscpV2SessionRecordV2, FscpV2SessionRole, FscpV2SessionStatus, FscpV2SessionStore,
    FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus, MessageReplayKeyV2,
    PersistedOutboundSendV2, RatchetPositionV2, SealedAccountIdentityV2, SecureRandom,
    StoredInboundResultV2, encode_base64url_v2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsV2,
};
use flora_client_state::{
    Aead, AeadAdapter, ClientStateEnvelope, EnvelopeHeader, StateError, accept_write,
};
use flora_client_web::web::{
    FSCP_V2_DEK_ID, FSCP_V2_KIND, SealedV2Platform, V2StateSealer, V2StateVault,
    WebFscpV2FacadeError, WebFscpV2Store, WebFscpV2StoreError, WebV2SendRequest,
};
use fscp_client::v2::{ActiveDeviceBundleV2, InboundReplayKeysV2, PendingDeviceBundleV2};
use fscp_crypto::CryptoError;
use serde_json::{Value, json};
use uuid::Uuid;

const PROFILE: &str = "fscp.v2.web.test.v1";
const USER: &str = "11111111-1111-4111-8111-111111111111";
const DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const EPOCH: &str = "33333333-3333-4333-8333-333333333333";
const SIGNED_PRE_KEY: &str = "44444444-4444-4444-8444-444444444444";
const ONE_TIME_PRE_KEY: &str = "55555555-5555-4555-8555-555555555555";
const MESSAGE: &str = "0192f3a4-5b6c-7d8e-9f01-23456789abcd";
const SESSION_ID: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
const WIRE: &str = "fscp2:exact-wire-bytes";

const PEER_USER: &str = "cdcdcdcd-cdcd-4cdc-8cdc-cdcdcdcdcdcd";
const PEER_DEVICE: &str = "cdcdcdcd-cdcd-4cdc-8cdc-cdcdcdcdcdce";
const PEER_EPOCH: &str = "cdcdcdcd-cdcd-4cdc-8cdc-cdcdcdcdcdcf";
const PEER_SIGNED_PRE_KEY: &str = "cececece-cece-4ece-8ece-cececececece";
const PEER_ONE_TIME_PRE_KEY: &str = "cfcfcfcf-cfcf-4fcf-8fcf-cfcfcfcfcfcf";

/// One v7 `messageUuid` of the own-plaintext cases; unrelated to [`MESSAGE`].
const SENT_MESSAGE: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006b0";
const SENT_CREATED_AT: &str = "2026-12-06T10:00:00.000Z";

/// Length of the own-plaintext wire index (frozen `FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS`).
const OWN_WIRE_PREFIX_CHARS: usize = 96;

const IDENTITY_DH_SECRET: &[u8] = &[0x11; 32];
const SIGNING_ED25519_SEED: &[u8] = &[0x12; 32];
const SIGNING_ML_DSA_SEED: &[u8] = &[0x13; 32];
const SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x14; 32];
const SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x15; 64];
const ACCOUNT_ED25519_SEED: &[u8] = &[0x16; 32];
const ACCOUNT_ML_DSA_SEED: &[u8] = &[0x17; 32];
const ONE_TIME_DH_SECRET: &[u8] = &[0x18; 32];
const ONE_TIME_ML_KEM_SEED: &[u8] = &[0x19; 64];

const PEER_IDENTITY_DH_SECRET: &[u8] = &[0x41; 32];
const PEER_SIGNING_ED25519_SEED: &[u8] = &[0x42; 32];
const PEER_SIGNING_ML_DSA_SEED: &[u8] = &[0x43; 32];
const PEER_SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x44; 32];
const PEER_SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x45; 64];
const PEER_ACCOUNT_ED25519_SEED: &[u8] = &[0x46; 32];
const PEER_ACCOUNT_ML_DSA_SEED: &[u8] = &[0x47; 32];
const PEER_ONE_TIME_DH_SECRET: &[u8] = &[0x48; 32];
const PEER_ONE_TIME_ML_KEM_SEED: &[u8] = &[0x49; 64];

const SEAL_KEY: [u8; 32] = [0x5a; 32];
const WRONG_KEY: [u8; 32] = [0x5b; 32];

const ANCHOR_SENDER: &str = "fefefefe-fefe-4efe-8efe-fefefefefefe";
const ANCHOR_EPOCH_LOW: &str = "01010101-0101-4101-8101-010101010101";
const ANCHOR_EPOCH_HIGH: &str = "02020202-0202-4202-8202-020202020202";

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

impl MemoryVault {
    fn stored(&self) -> Option<ClientStateEnvelope> {
        self.slot.borrow().clone()
    }

    fn replace(&self, envelope: ClientStateEnvelope) {
        *self.slot.borrow_mut() = Some(envelope);
    }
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

fn sealed_payload(vault: &MemoryVault, payload: &str) {
    let header = EnvelopeHeader {
        kind: FSCP_V2_KIND,
        revision: 1,
        key_id: FSCP_V2_DEK_ID,
        aead: Aead::Aes256Gcm,
        nonce: &[7_u8; 12],
        account_id: USER,
        profile_id: PROFILE,
    };
    let envelope = block_on(flora_client_state::seal(
        &XorAead,
        &SEAL_KEY,
        &header,
        payload.as_bytes(),
    ))
    .expect("seal fixture payload");
    vault.replace(envelope);
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

/// Open the sealed payload of `vault` with the fixture key and parse its JSON.
fn sealed_payload_value(vault: &MemoryVault) -> Value {
    let envelope = vault.stored().expect("stored envelope");
    let plaintext = block_on(flora_client_state::open(
        &XorAead,
        &SEAL_KEY,
        FSCP_V2_KIND,
        &envelope,
        USER,
        PROFILE,
    ))
    .expect("open the sealed payload");
    serde_json::from_slice(&plaintext).expect("payload json")
}

/// Seal `payload` into a fresh vault and expect the store to reject it as corrupt.
fn expect_corrupt_payload(payload: &Value) {
    let vault = MemoryVault::default();
    sealed_payload(
        &vault,
        &serde_json::to_string(payload).expect("reserialize"),
    );
    let error = block_on(WebFscpV2Store::open_with_platform(
        USER,
        platform(&vault, SEAL_KEY),
    ))
    .expect_err("a malformed payload must fail closed");
    assert!(matches!(error, WebFscpV2StoreError::Corrupt));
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
            key_epoch_id: uuid(EPOCH),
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

fn device_record() -> FscpV2StoredDeviceRecord {
    FscpV2StoredDeviceRecord {
        device_uuid: uuid(DEVICE),
        key_epoch_id: uuid(EPOCH),
        status: FscpV2StoredDeviceStatus::Pending,
        bundle: json!({"version": 2, "deviceUuid": DEVICE}),
    }
}

fn session_record() -> FscpV2SessionRecordV2 {
    FscpV2SessionRecordV2 {
        session_id: SESSION_ID.to_owned(),
        own_device_uuid: uuid(DEVICE),
        role: FscpV2SessionRole::Responder,
        state: json!({"sessionId": SESSION_ID}),
        status: FscpV2SessionStatus::Ready,
        consecutive_key_mismatches: 0,
    }
}

fn outbound() -> PersistedOutboundSendV2 {
    PersistedOutboundSendV2 {
        message_uuid: uuid(MESSAGE),
        wire: WIRE.to_owned(),
        created_at: "2026-12-04T09:00:00.000Z".to_owned(),
        acknowledged: false,
    }
}

fn anchor_identity_a() -> AccountIdentityPublicV2 {
    AccountIdentityPublicV2::from_public_keys([0x71; 32], vec![0x72; 1952])
        .expect("test anchor identity")
}

fn anchor_identity_b() -> AccountIdentityPublicV2 {
    AccountIdentityPublicV2::from_public_keys([0x73; 32], vec![0x74; 1952])
        .expect("test anchor identity")
}

// ---------------------------------------------------------------------------
// Round-trip
// ---------------------------------------------------------------------------

#[test]
fn every_port_and_the_signing_material_survive_persist_and_open() {
    block_on(async {
        let vault = MemoryVault::default();
        let mut store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        assert!(store.device_material().expect("material").is_none());

        let material = import_into(&store);
        let device_key_id = material.device_key_id();
        let pending_before = material.pending_device_bundle().expect("pending");
        let active_before = material.active_device_bundle().expect("active");
        let signing_public_before = material.signing_ed25519_public_key();
        let identity_public_before = material.identity_dh_public_key();
        let account_before = material.account_identity_public();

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
        let device = device_record();
        store
            .put_device_record(USER, &device)
            .await
            .expect("device");
        let identity = SealedAccountIdentityV2::from_host_sealed(vec![1, 2, 3]);
        store
            .put_sealed_account_identity(USER, &uuid(EPOCH), &identity)
            .await
            .expect("sealed identity");
        let session = session_record();
        store.put_session(USER, &session).await.expect("session");

        store.persist().await.expect("persist");
        assert_eq!(vault.stored().expect("envelope").revision, 1);

        drop(store);
        let reopened = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("reopen");

        let restored = reopened
            .device_material()
            .expect("material")
            .expect("restored material");
        assert_eq!(restored.device_key_id(), device_key_id);
        assert_eq!(restored.signing_ed25519_public_key(), signing_public_before);
        assert_eq!(restored.identity_dh_public_key(), identity_public_before);
        assert_eq!(restored.account_identity_public(), account_before);
        assert_eq!(
            restored.pending_device_bundle().expect("pending"),
            pending_before,
            "the pending bundle, signatures included, is byte-identical"
        );
        assert_eq!(
            restored.active_device_bundle().expect("active"),
            active_before,
            "the active bundle, both hybrid signatures included, is byte-identical"
        );
        PendingDeviceBundleV2::verify(&restored.pending_device_bundle().expect("pending"))
            .expect("the kernel accepts the restored pending bundle");
        ActiveDeviceBundleV2::verify(&restored.active_device_bundle().expect("active"))
            .expect("the kernel accepts the restored active bundle");

        assert_eq!(
            reopened
                .get_stored_inbound(&inbound.keys.message)
                .await
                .expect("inbound read"),
            Some(inbound.clone())
        );
        assert!(
            reopened
                .has_ratchet_position(&inbound.keys.position)
                .await
                .expect("position read")
        );
        assert!(
            reopened
                .has_ratchet_position(&extra_position)
                .await
                .expect("position read")
        );
        assert_eq!(
            reopened
                .get_pending_send(&outbound_record.message_uuid)
                .await
                .expect("outbox read"),
            Some(outbound_record)
        );
        assert_eq!(
            reopened
                .get_device_record(USER, &device.device_uuid)
                .await
                .expect("device read"),
            Some(device)
        );
        assert_eq!(
            reopened
                .get_sealed_account_identity(USER, &uuid(EPOCH))
                .await
                .expect("identity read"),
            Some(identity)
        );
        assert_eq!(
            reopened
                .get_session(USER, SESSION_ID)
                .await
                .expect("session read"),
            Some(session)
        );

        reopened
            .persist()
            .await
            .expect("persist the reopened state");
        assert_eq!(
            vault.stored().expect("envelope").revision,
            2,
            "the revision is strictly monotonic"
        );
    });
}

#[test]
fn an_empty_slot_opens_an_empty_store_and_writes_nothing() {
    block_on(async {
        let vault = MemoryVault::default();
        let store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        assert!(
            vault.stored().is_none(),
            "opening an empty slot writes nothing"
        );
        assert!(store.device_material().expect("material").is_none());

        store.persist().await.expect("persist empty state");
        let envelope = vault.stored().expect("envelope");
        assert_eq!(envelope.kind, FSCP_V2_KIND);
        assert_eq!(envelope.revision, 1);

        drop(store);
        let reopened = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("reopen");
        assert!(reopened.device_material().expect("material").is_none());
        assert!(vault.stored().is_some());
    });
}

// ---------------------------------------------------------------------------
// Fail-closed
// ---------------------------------------------------------------------------

#[test]
fn a_wrong_key_or_a_corrupt_envelope_fails_closed_and_is_not_overwritten() {
    block_on(async {
        let vault = MemoryVault::default();
        let store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        import_into(&store);
        store.persist().await.expect("persist");
        let sealed = vault.stored().expect("envelope");

        let error = WebFscpV2Store::open_with_platform(USER, platform(&vault, WRONG_KEY))
            .await
            .expect_err("a wrong DEK must not authenticate");
        assert!(matches!(error, WebFscpV2StoreError::Unreadable));
        assert_eq!(
            vault.stored().expect("envelope"),
            sealed,
            "a failed open never resets or rewrites the stored state"
        );

        let mut tampered = sealed.clone();
        tampered.ciphertext[0] ^= 0xff;
        vault.replace(tampered);
        let error = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect_err("tampering must fail closed");
        assert!(matches!(error, WebFscpV2StoreError::Unreadable));

        // `persist` authenticates before bumping: a corrupt slot is never clobbered.
        let error = store
            .persist()
            .await
            .expect_err("persist must refuse a corrupt slot");
        assert!(matches!(error, WebFscpV2StoreError::Unreadable));
    });
}

#[test]
fn an_unsupported_version_and_an_unknown_field_fail_closed() {
    block_on(async {
        let vault = MemoryVault::default();
        sealed_payload(
            &vault,
            r#"{"version":6,"material":null,"sessions":[],"storedInbound":[],"ratchetPositions":[],"outbox":[],"devices":[],"sealedIdentities":[]}"#,
        );
        let error = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect_err("version 6 must fail closed");
        assert!(matches!(
            error,
            WebFscpV2StoreError::UnsupportedVersion { found: 6 }
        ));

        let vault = MemoryVault::default();
        sealed_payload(
            &vault,
            r#"{"version":1,"material":null,"sessions":[],"storedInbound":[],"ratchetPositions":[],"outbox":[],"devices":[],"sealedIdentities":[],"extra":true}"#,
        );
        let error = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect_err("an unknown field must fail closed");
        assert!(matches!(error, WebFscpV2StoreError::Corrupt));
    });
}

#[test]
fn persist_on_a_realm_local_store_fails_closed() {
    let store = WebFscpV2Store::new(USER).expect("store");
    let error = block_on(store.persist()).expect_err("a realm-local store is not durable");
    assert!(matches!(error, WebFscpV2StoreError::NotDurable));
}

// ---------------------------------------------------------------------------
// At rest
// ---------------------------------------------------------------------------

#[test]
fn the_vault_only_ever_sees_the_sealed_envelope() {
    block_on(async {
        let vault = MemoryVault::default();
        let mut store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        import_into(&store);
        store
            .put_session(USER, &session_record())
            .await
            .expect("session");
        store.persist().await.expect("persist");

        let envelope = vault.stored().expect("envelope");
        assert_eq!(envelope.kind, FSCP_V2_KIND);
        assert_eq!(envelope.key_id, FSCP_V2_DEK_ID);
        assert_eq!(envelope.nonce.len(), Aead::Aes256Gcm.nonce_len());
        assert!(!envelope.ciphertext.is_empty());

        let on_disk = serde_json::to_string(&envelope).expect("serialize envelope");
        for secret in [
            IDENTITY_DH_SECRET,
            SIGNING_ED25519_SEED,
            SIGNING_ML_DSA_SEED,
            SIGNED_PRE_KEY_DH_SECRET,
            SIGNED_PRE_KEY_ML_KEM_SEED,
            ACCOUNT_ED25519_SEED,
            ACCOUNT_ML_DSA_SEED,
            ONE_TIME_DH_SECRET,
            ONE_TIME_ML_KEM_SEED,
        ] {
            assert!(
                !on_disk.contains(&encode_base64url_v2(secret)),
                "a plaintext key fragment reached the vault"
            );
        }
        assert!(
            !on_disk.contains("identityDhSecretKey"),
            "the plaintext payload schema reached the vault"
        );
    });
}

#[test]
fn debug_never_prints_the_sealed_material() {
    block_on(async {
        let vault = MemoryVault::default();
        let store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        import_into(&store);
        store.persist().await.expect("persist");

        let debug = format!("{store:?}");
        assert!(debug.contains(USER));
        for secret in [
            IDENTITY_DH_SECRET,
            SIGNING_ED25519_SEED,
            SIGNING_ML_DSA_SEED,
            SIGNED_PRE_KEY_ML_KEM_SEED,
        ] {
            assert!(
                !debug.contains(&encode_base64url_v2(secret)),
                "`Debug` leaked a private half: {debug}"
            );
        }
    });
}

#[test]
fn material_of_another_owner_fails_closed() {
    block_on(async {
        let vault = MemoryVault::default();
        let store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        import_into(&store);
        store.persist().await.expect("persist");
        let sealed = vault.stored().expect("envelope");

        // Re-seal the same payload for `USER` with the material claiming another owner: the
        // envelope authenticates, but the store must not adopt foreign material.
        let plaintext = block_on(flora_client_state::open(
            &XorAead,
            &SEAL_KEY,
            FSCP_V2_KIND,
            &sealed,
            USER,
            PROFILE,
        ))
        .expect("open the fixture payload");
        let mut value: serde_json::Value =
            serde_json::from_slice(&plaintext).expect("payload json");
        value["material"]["userUuid"] =
            serde_json::Value::String("99999999-9999-4999-8999-999999999999".to_owned());
        let payload = serde_json::to_string(&value).expect("reserialize");
        let header = EnvelopeHeader {
            kind: FSCP_V2_KIND,
            revision: sealed.revision.saturating_add(1),
            key_id: FSCP_V2_DEK_ID,
            aead: Aead::Aes256Gcm,
            nonce: &[9_u8; 12],
            account_id: USER,
            profile_id: PROFILE,
        };
        let envelope = block_on(flora_client_state::seal(
            &XorAead,
            &SEAL_KEY,
            &header,
            payload.as_bytes(),
        ))
        .expect("seal");
        vault.replace(envelope);

        let error = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect_err("foreign material must fail closed");
        assert!(matches!(error, WebFscpV2StoreError::ForeignOwner));
    });
}

// ---------------------------------------------------------------------------
// Sender identity anchors: D54 anchors inside the sealed payload
// ---------------------------------------------------------------------------

#[test]
fn sender_identity_anchors_survive_persist_and_reopen() {
    let vault = MemoryVault::default();
    let sender = uuid(ANCHOR_SENDER);
    let low = uuid(ANCHOR_EPOCH_LOW);
    let high = uuid(ANCHOR_EPOCH_HIGH);

    block_on(async {
        let store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        // Inserted in descending epoch order: the encoder must write ascending keys.
        store.record_sender_identity(sender, high, anchor_identity_b());
        store.record_sender_identity(sender, low, anchor_identity_a());
        store.persist().await.expect("persist");
    });

    let value = sealed_payload_value(&vault);
    assert_eq!(value["version"], json!(5));
    let anchors = value["senderIdentityAnchors"]
        .as_array()
        .expect("senderIdentityAnchors array");
    assert_eq!(anchors.len(), 2);
    assert_eq!(anchors[0]["senderUserUuid"], json!(ANCHOR_SENDER));
    assert_eq!(anchors[0]["keyEpochId"], json!(ANCHOR_EPOCH_LOW));
    assert_eq!(anchors[1]["keyEpochId"], json!(ANCHOR_EPOCH_HIGH));
    assert_eq!(
        anchors[0]["ed25519PublicKeyBase64Url"],
        json!(encode_base64url_v2(&[0x71; 32]))
    );
    assert_eq!(
        anchors[0]["mlDsa65PublicKeyBase64Url"],
        json!(encode_base64url_v2(&[0x72; 1952]))
    );

    let reopened = block_on(WebFscpV2Store::open_with_platform(
        USER,
        platform(&vault, SEAL_KEY),
    ))
    .expect("reopen the same owner");
    assert_eq!(
        reopened.cached_sender_identity(sender, low),
        Some(anchor_identity_a())
    );
    assert_eq!(
        reopened.cached_sender_identity(sender, high),
        Some(anchor_identity_b())
    );
    assert!(
        reopened
            .cached_sender_identity(uuid(PEER_USER), low)
            .is_none(),
        "an unrecorded pair stays empty after the reopen"
    );
    let debug = format!("{reopened:?}");
    assert!(!debug.contains(&encode_base64url_v2(&[0x71; 32])));

    block_on(reopened.persist()).expect("the restored document is decodable and writable");
    assert_eq!(
        vault.stored().expect("envelope").revision,
        2,
        "the revision is strictly monotonic"
    );
}

#[test]
fn sender_identity_anchors_are_only_accepted_in_version_three() {
    let vault = MemoryVault::default();
    let sender = uuid(ANCHOR_SENDER);
    let low = uuid(ANCHOR_EPOCH_LOW);
    block_on(async {
        let store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        store.record_sender_identity(sender, low, anchor_identity_a());
        store.persist().await.expect("persist");
    });
    let base = sealed_payload_value(&vault);

    for version in [1_u8, 2_u8] {
        let mut value = base.clone();
        value["version"] = json!(version);
        expect_corrupt_payload(&value);
    }

    let mut without_anchors = base.clone();
    without_anchors
        .as_object_mut()
        .expect("payload object")
        .remove("senderIdentityAnchors");
    for version in [1_u8, 2_u8] {
        let mut value = without_anchors.clone();
        value["version"] = json!(version);
        let vault = MemoryVault::default();
        sealed_payload(&vault, &serde_json::to_string(&value).expect("reserialize"));
        let store = block_on(WebFscpV2Store::open_with_platform(
            USER,
            platform(&vault, SEAL_KEY),
        ))
        .expect("an older version without anchors decodes");
        assert!(store.cached_sender_identity(sender, low).is_none());
    }

    // An empty list is the absent-or-empty shape an older version may legitimately carry.
    let mut empty_anchors = base;
    empty_anchors["version"] = json!(2);
    empty_anchors["senderIdentityAnchors"] = json!([]);
    let vault = MemoryVault::default();
    sealed_payload(
        &vault,
        &serde_json::to_string(&empty_anchors).expect("reserialize"),
    );
    block_on(WebFscpV2Store::open_with_platform(
        USER,
        platform(&vault, SEAL_KEY),
    ))
    .expect("an empty version-2 anchor list decodes");
}

#[test]
fn malformed_sender_identity_anchors_fail_closed() {
    let vault = MemoryVault::default();
    block_on(async {
        let store = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        store.record_sender_identity(
            uuid(ANCHOR_SENDER),
            uuid(ANCHOR_EPOCH_LOW),
            anchor_identity_a(),
        );
        store.persist().await.expect("persist");
    });
    let base = sealed_payload_value(&vault);

    let mutations: [(&str, Value); 6] = [
        ("senderUserUuid", json!("not-a-uuid")),
        ("keyEpochId", json!("00000000-0000-4000-8000-00000000000z")),
        ("ed25519PublicKeyBase64Url", json!("***")),
        (
            "ed25519PublicKeyBase64Url",
            json!(encode_base64url_v2(&[0x71; 31])),
        ),
        ("mlDsa65PublicKeyBase64Url", json!("***")),
        (
            "mlDsa65PublicKeyBase64Url",
            json!(encode_base64url_v2(&[0x72; 1951])),
        ),
    ];
    for (field, bad_value) in mutations {
        let mut value = base.clone();
        value["senderIdentityAnchors"][0][field] = bad_value;
        expect_corrupt_payload(&value);
    }

    let mut duplicate = base;
    let first = duplicate["senderIdentityAnchors"][0].clone();
    duplicate["senderIdentityAnchors"]
        .as_array_mut()
        .expect("anchor array")
        .push(first);
    expect_corrupt_payload(&duplicate);
}

// ---------------------------------------------------------------------------
// Own sent plaintext: the local read path of a sending device (FCS-2 §6.3)
// ---------------------------------------------------------------------------

/// A host-side [`SecureRandom`] for the `_with_rng` entries; the kernel draws real crypto keys.
struct CountingRandom {
    state: u64,
}

impl CountingRandom {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }
}

impl SecureRandom for CountingRandom {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        for byte in dst {
            self.state = self
                .state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *byte = (self.state >> 33) as u8;
        }
        Ok(())
    }
}

/// Frozen `conversationUuid` derivation (§7.6); `fscp-core` is not a dependency of this crate.
fn dm_conversation_uuid(user_a: &Uuid, user_b: &Uuid) -> Uuid {
    let first = user_a.to_string();
    let second = user_b.to_string();
    let (low, high) = if first <= second {
        (first, second)
    } else {
        (second, first)
    };
    let namespace = uuid("6ba7b810-9dad-11d1-80b4-00c04fd430c8");
    Uuid::new_v5(&namespace, format!("{low}|{high}|fscp-dm-v1").as_bytes())
}

fn import_peer(store: &WebFscpV2Store) {
    let one_time_pre_keys = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: uuid(PEER_ONE_TIME_PRE_KEY),
        dh_secret_key: PEER_ONE_TIME_DH_SECRET,
        ml_kem_seed: PEER_ONE_TIME_ML_KEM_SEED,
    }];
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: uuid(PEER_USER),
            device_uuid: uuid(PEER_DEVICE),
            key_epoch_id: uuid(PEER_EPOCH),
            signed_pre_key_id: uuid(PEER_SIGNED_PRE_KEY),
            identity_dh_secret_key: PEER_IDENTITY_DH_SECRET,
            signing_ed25519_secret_key: PEER_SIGNING_ED25519_SEED,
            signing_ml_dsa_65_seed: PEER_SIGNING_ML_DSA_SEED,
            signed_pre_key_dh_secret_key: PEER_SIGNED_PRE_KEY_DH_SECRET,
            signed_pre_key_ml_kem_seed: PEER_SIGNED_PRE_KEY_ML_KEM_SEED,
            one_time_pre_keys: &one_time_pre_keys,
            account_identity_ed25519_secret_key: PEER_ACCOUNT_ED25519_SEED,
            account_identity_ml_dsa_65_seed: PEER_ACCOUNT_ML_DSA_SEED,
            preview_key: None,
        })
        .expect("peer material");
}

fn peer_store() -> WebFscpV2Store {
    let store = WebFscpV2Store::new(PEER_USER).expect("peer store");
    import_peer(&store);
    store
}

fn device_key_id(store: &WebFscpV2Store) -> Uuid {
    store
        .device_material()
        .expect("material read")
        .expect("material stored")
        .device_key_id()
}

fn active_bundle(store: &WebFscpV2Store) -> Value {
    store
        .device_material()
        .expect("material read")
        .expect("material stored")
        .active_device_bundle()
        .expect("active bundle")
}

fn sent_plaintext() -> Value {
    json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "FCS-2 own plaintext on the web"}],
        "clientCreatedAt": SENT_CREATED_AT,
        "frankingKeyBase64Url": null,
    })
}

fn send_request_json(
    store_a: &WebFscpV2Store,
    store_b: &WebFscpV2Store,
    conversation_uuid: Uuid,
    session_id: &str,
    handshake: Value,
    plaintext: &Value,
) -> Value {
    json!({
        "conversationUuid": conversation_uuid.to_string(),
        "keyEpochId": EPOCH,
        "messageUuid": SENT_MESSAGE,
        "messageKeyId": SENT_MESSAGE,
        "senderUserUuid": USER,
        "senderDeviceUuid": DEVICE,
        "createdAt": SENT_CREATED_AT,
        "plaintext": plaintext,
        "recipients": [{
            "userUuid": PEER_USER,
            "deviceUuid": PEER_DEVICE,
            "recipientDeviceKeyId": device_key_id(store_b).to_string(),
            "sessionId": session_id,
            "handshake": handshake,
        }],
        "senderDeviceKeyBundle": active_bundle(store_a),
        "frankTagBase64Url": null,
        "senderDevices": [{
            "userUuid": USER,
            "deviceUuid": DEVICE,
            "deviceKeyId": device_key_id(store_a).to_string(),
        }],
        "receiverDevices": [{
            "userUuid": PEER_USER,
            "deviceUuid": PEER_DEVICE,
            "deviceKeyId": device_key_id(store_b).to_string(),
        }],
        "senderOtherEpochDevices": [],
    })
}

/// Establish a real PQXDH session and send one real DM through the facade.
fn send_once(
    store_a: &WebFscpV2Store,
    store_b: &WebFscpV2Store,
    conversation_uuid: Uuid,
) -> (String, Value) {
    let bundle = active_bundle(store_b);
    let mut session_rng = CountingRandom::new(0x5eed_a001);
    let established = block_on(store_a.establish_outbound_session_with_rng(
        &mut session_rng,
        &bundle,
        Some(PEER_ONE_TIME_PRE_KEY),
    ))
    .expect("outbound establishment");
    let plaintext = sent_plaintext();
    let session_id = established["sessionId"].as_str().expect("sessionId");
    let request = WebV2SendRequest::from_json(&send_request_json(
        store_a,
        store_b,
        conversation_uuid,
        session_id,
        established["handshake"].clone(),
        &plaintext,
    ))
    .expect("send request");
    let mut send_rng = CountingRandom::new(0x5eed_b002);
    let wire = block_on(store_a.send_dm_with_rng(&mut send_rng, request)).expect("send");
    (wire, plaintext)
}

fn durable_sender(vault: &MemoryVault) -> WebFscpV2Store {
    let store = block_on(WebFscpV2Store::open_with_platform(
        USER,
        platform(vault, SEAL_KEY),
    ))
    .expect("open sender");
    import_sender(&store);
    store
}

/// The sender material of the own-plaintext cases.
///
/// §3.3 exposes an empty one-time pool in the `senderDeviceKeyBundle` envelope copy, so this
/// sender is imported without one-time pre-keys.
fn import_sender(store: &WebFscpV2Store) {
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: uuid(USER),
            device_uuid: uuid(DEVICE),
            key_epoch_id: uuid(EPOCH),
            signed_pre_key_id: uuid(SIGNED_PRE_KEY),
            identity_dh_secret_key: IDENTITY_DH_SECRET,
            signing_ed25519_secret_key: SIGNING_ED25519_SEED,
            signing_ml_dsa_65_seed: SIGNING_ML_DSA_SEED,
            signed_pre_key_dh_secret_key: SIGNED_PRE_KEY_DH_SECRET,
            signed_pre_key_ml_kem_seed: SIGNED_PRE_KEY_ML_KEM_SEED,
            one_time_pre_keys: &[],
            account_identity_ed25519_secret_key: ACCOUNT_ED25519_SEED,
            account_identity_ml_dsa_65_seed: ACCOUNT_ML_DSA_SEED,
            preview_key: None,
        })
        .expect("sender material");
}

#[test]
fn a_successful_send_records_the_own_plaintext_by_uuid_and_prefix() {
    block_on(async {
        let vault = MemoryVault::default();
        let store_a = durable_sender(&vault);
        let store_b = peer_store();
        let conversation_uuid = dm_conversation_uuid(&uuid(USER), &uuid(PEER_USER));
        let (wire, plaintext) = send_once(&store_a, &store_b, conversation_uuid);

        let record_json = store_a
            .own_plaintext(uuid(SENT_MESSAGE))
            .expect("read")
            .expect("record for the sent message");
        let record: Value = serde_json::from_str(&record_json).expect("record json");
        assert_eq!(record["messageUuid"], json!(SENT_MESSAGE));
        assert_eq!(
            record["conversationUuid"],
            json!(conversation_uuid.to_string())
        );
        assert_eq!(record["createdAt"], json!(SENT_CREATED_AT));
        assert_eq!(record["plaintext"], plaintext);
        let wire_prefix: String = wire.chars().take(OWN_WIRE_PREFIX_CHARS).collect();
        assert_eq!(record["wirePrefix"], json!(wire_prefix));

        let by_prefix = store_a
            .own_plaintext_by_wire_prefix(&wire_prefix)
            .expect("read")
            .expect("record by wire prefix");
        assert_eq!(by_prefix, record_json);
    });
}

#[test]
fn a_shorter_wire_prefix_still_matches_the_record() {
    block_on(async {
        let vault = MemoryVault::default();
        let store_a = durable_sender(&vault);
        let store_b = peer_store();
        let (wire, _plaintext) = send_once(
            &store_a,
            &store_b,
            dm_conversation_uuid(&uuid(USER), &uuid(PEER_USER)),
        );

        let record_json = store_a
            .own_plaintext(uuid(SENT_MESSAGE))
            .expect("read")
            .expect("record");
        // `own_plaintext_for_wire` slices the wire in Rust; a shorter slice of that same wire
        // must still find the record through the same lookup.
        let short: String = wire.chars().take(24).collect();
        let by_short = store_a
            .own_plaintext_by_wire_prefix(&short)
            .expect("read")
            .expect("record by a short wire prefix");
        assert_eq!(by_short, record_json);
    });
}

#[test]
fn a_failed_send_leaves_no_own_plaintext() {
    block_on(async {
        let vault = MemoryVault::default();
        let store_a = durable_sender(&vault);
        let store_b = peer_store();
        let plaintext = sent_plaintext();
        let request = WebV2SendRequest::from_json(&send_request_json(
            &store_a,
            &store_b,
            dm_conversation_uuid(&uuid(USER), &uuid(PEER_USER)),
            SESSION_ID,
            Value::Null,
            &plaintext,
        ))
        .expect("send request");
        let mut rng = CountingRandom::new(0x5eed_e001);
        let error = block_on(store_a.send_dm_with_rng(&mut rng, request))
            .expect_err("a send without a session must be refused");
        assert!(matches!(error, WebFscpV2FacadeError::Send(_)), "{error}");

        assert!(
            store_a
                .own_plaintext(uuid(SENT_MESSAGE))
                .expect("read")
                .is_none(),
            "a refused send must not leave a plaintext record"
        );
        assert!(
            store_a
                .own_plaintext_by_wire_prefix("fscp2:")
                .expect("read")
                .is_none()
        );
    });
}

#[test]
fn an_unknown_message_or_prefix_returns_none() {
    block_on(async {
        let vault = MemoryVault::default();
        let store_a = durable_sender(&vault);
        assert!(
            store_a
                .own_plaintext(uuid(SENT_MESSAGE))
                .expect("read")
                .is_none()
        );
        assert!(
            store_a
                .own_plaintext_by_wire_prefix("fscp2:never-sent")
                .expect("read")
                .is_none()
        );
    });
}

#[test]
fn the_own_plaintext_survives_persist_and_reopen() {
    block_on(async {
        let vault = MemoryVault::default();
        let store_a = durable_sender(&vault);
        let store_b = peer_store();
        let (wire, _plaintext) = send_once(
            &store_a,
            &store_b,
            dm_conversation_uuid(&uuid(USER), &uuid(PEER_USER)),
        );
        let before = store_a
            .own_plaintext(uuid(SENT_MESSAGE))
            .expect("read")
            .expect("record");

        store_a.persist().await.expect("persist");
        drop(store_a);

        let reopened = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("reopen");
        let after = reopened
            .own_plaintext(uuid(SENT_MESSAGE))
            .expect("read")
            .expect("record after reload");
        assert_eq!(after, before);

        let prefix: String = wire.chars().take(OWN_WIRE_PREFIX_CHARS).collect();
        assert_eq!(
            reopened
                .own_plaintext_by_wire_prefix(&prefix)
                .expect("read"),
            Some(before)
        );
    });
}

#[test]
fn session_metadata_survives_persist_and_reopen_and_clears_on_delete() {
    block_on(async {
        let vault = MemoryVault::default();
        let store_a = durable_sender(&vault);
        let store_b = peer_store();
        let mut rng = CountingRandom::new(0x5eed_a123);
        let established = store_a
            .establish_outbound_session_with_rng(
                &mut rng,
                &active_bundle(&store_b),
                Some(PEER_ONE_TIME_PRE_KEY),
            )
            .await
            .expect("outbound session");
        let session_id = established["sessionId"]
            .as_str()
            .expect("sessionId")
            .to_owned();

        store_a.persist().await.expect("persist");
        let value = sealed_payload_value(&vault);
        assert_eq!(value["version"], json!(5));
        let metadata = value["sessionMetadata"]
            .as_array()
            .expect("sessionMetadata array");
        assert_eq!(metadata.len(), 1);
        assert_eq!(metadata[0]["sessionId"], json!(session_id.as_str()));
        assert_eq!(
            metadata[0]["conversationUuid"],
            json!(dm_conversation_uuid(&uuid(USER), &uuid(PEER_USER)).to_string())
        );
        assert_eq!(metadata[0]["peerUserUuid"], json!(PEER_USER));
        assert_eq!(metadata[0]["peerDeviceUuid"], json!(PEER_DEVICE));

        drop(store_a);
        let reopened = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect("reopen");
        reopened.persist().await.expect("persist decoded state");
        let value = sealed_payload_value(&vault);
        assert_eq!(
            value["sessionMetadata"][0]["sessionId"],
            json!(session_id.as_str())
        );

        let mut shared: &WebFscpV2Store = &reopened;
        shared
            .delete_session(USER, &session_id)
            .await
            .expect("delete session");
        reopened.persist().await.expect("persist delete");
        let value = sealed_payload_value(&vault);
        assert!(
            value["sessionMetadata"]
                .as_array()
                .expect("sessionMetadata array")
                .is_empty()
        );
    });
}
