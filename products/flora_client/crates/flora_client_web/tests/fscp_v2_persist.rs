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
    FscpV2DeviceStore, FscpV2OutboxStore, FscpV2ReplayStore, FscpV2SessionRecordV2,
    FscpV2SessionStatus, FscpV2SessionStore, FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus,
    MessageReplayKeyV2, PersistedOutboundSendV2, RatchetPositionV2, SealedAccountIdentityV2,
    StoredInboundResultV2, encode_base64url_v2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsV2,
};
use flora_client_state::{
    Aead, AeadAdapter, ClientStateEnvelope, EnvelopeHeader, StateError, accept_write,
};
use flora_client_web::web::{
    FSCP_V2_DEK_ID, FSCP_V2_KIND, SealedV2Platform, V2StateSealer, V2StateVault, WebFscpV2Store,
    WebFscpV2StoreError,
};
use fscp_client::v2::{ActiveDeviceBundleV2, InboundReplayKeysV2, PendingDeviceBundleV2};
use serde_json::json;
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
const WRONG_KEY: [u8; 32] = [0x5b; 32];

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
            r#"{"version":2,"material":null,"sessions":[],"storedInbound":[],"ratchetPositions":[],"outbox":[],"devices":[],"sealedIdentities":[]}"#,
        );
        let error = WebFscpV2Store::open_with_platform(USER, platform(&vault, SEAL_KEY))
            .await
            .expect_err("version 2 must fail closed");
        assert!(matches!(
            error,
            WebFscpV2StoreError::UnsupportedVersion { found: 2 }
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
