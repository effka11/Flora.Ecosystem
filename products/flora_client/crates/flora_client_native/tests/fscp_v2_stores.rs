#![cfg(feature = "fcs2")]

//! Native FCS-2 storage seam (`src/fscp_v2.rs`) against the real `flora-client-fscp::v2`
//! orchestrators.
//!
//! The inbound fixture is a genuine DM envelope: a real ratchet message key builds it, a real
//! hybrid Ed25519 + ML-DSA-65 signer signs it, and the recipient half opens it with that key. The
//! store is then driven by `record_opened_inbound_dm_v2`, `gate_inbound_dm_v2`,
//! `persist_outbound_send_v2`, `retry_outbound_send_v2`, `acknowledge_outbound_send_v2` and the
//! device import/load functions; no crypto is mocked.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    AccountIdentityPublicV2, FSCP_V2_MAX_IDENTITY_ANCHORS, FSCP_V2_MAX_RATCHET_POSITIONS,
    FSCP_V2_MAX_STORED_INBOUND, FscpV2DeviceError, FscpV2DeviceStore, FscpV2OutboundError,
    FscpV2OutboxStore, FscpV2ReplayStore, FscpV2StoredDeviceStatus, InboundReplayKeysV2,
    MessageReplayKeyV2, RatchetPositionV2, SealedAccountIdentityV2, StoredInboundResultV2,
    acknowledge_outbound_send_v2, gate_inbound_dm_v2, import_active_device_v2,
    import_pending_device_v2, load_active_device_v2, persist_outbound_send_v2,
    record_opened_inbound_dm_v2, retry_outbound_send_v2, store_sealed_account_identity_v2,
};
use flora_client_native::{NativeV2StoreError, NativeV2Stores};
use fscp_client::v2::{
    BuiltDmEnvelopeV2, DmEnvelopeInputV2, EnvelopeSignerV2, InboundReplayVerdictV2,
    OwnEnvelopeRecipientV2, RatchetState, RecipientEnvelopeInputV2, SendAttemptOutcomeV2,
    SendRetryActionV2, SenderDeviceStatusV2, SenderInboundStateV2, build_dm_envelope_v2,
    device_key_id_v2, encode_base64url_v2, inbound_replay_keys_v2,
    open_dm_envelope_with_message_key_v2,
};
use fscp_core::v2::bundle::DEVICE_KEY_BUNDLE_DOMAIN;
use fscp_core::v2::{
    DeviceKeyRefV2, EnvelopeRecipientPolicyV2, SenderSignatureV2, SenderSigningPublicKeyV2,
    canonical_json_v2, conversation_uuid_dm_v2,
};
use fscp_crypto::CryptoError;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::random::SecureRandom;
use fscp_crypto::v2::{MessageKey, RootKey, X25519Keypair};
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;

const BUNDLE_GOLDEN: &str =
    include_str!("../../../../../tools/fscp_harness/goldens/device_bundle_v2.json");

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const OTHER_OWNER: &str = "33333333-3333-4333-8333-333333333333";
const DEVICE_UUID: &str = "22222222-2222-4222-8222-222222222222";
const PENDING_DEVICE_UUID: &str = "66666666-6666-4666-8666-666666666666";
const KEY_EPOCH_ID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-23456789abcd";
const MESSAGE_KEY_ID: &str = "0192f3a4-5b6c-7abc-8def-23456789abcd";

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
// Deterministic entropy (test fixture; the production seam never owns entropy)
// ---------------------------------------------------------------------------

struct SequentialRng {
    next: u8,
}

impl SequentialRng {
    fn new(seed: u8) -> Self {
        Self { next: seed }
    }
}

impl SecureRandom for SequentialRng {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        for byte in dst {
            *byte = self.next;
            self.next = self.next.wrapping_add(1);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Real hybrid signer (test key material only)
// ---------------------------------------------------------------------------

struct HybridSigner {
    ed25519_seed: [u8; 32],
    ml_dsa_seed: [u8; 32],
}

impl HybridSigner {
    fn new(seed: u8) -> Self {
        Self {
            ed25519_seed: [seed; 32],
            ml_dsa_seed: [seed ^ 0x5a; 32],
        }
    }

    fn ml_dsa_key(&self) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
        ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(self.ml_dsa_seed))
    }
}

impl EnvelopeSignerV2 for HybridSigner {
    fn signing_public_key(&self) -> SenderSigningPublicKeyV2 {
        SenderSigningPublicKeyV2 {
            ed25519_public_key: *Ed25519Keypair::from_seed(&self.ed25519_seed)
                .public_key()
                .as_bytes(),
            ml_dsa_65_public_key: self
                .ml_dsa_key()
                .verifying_key()
                .encode()
                .as_slice()
                .to_vec(),
        }
    }

    fn sign(&self, preimage: &[u8]) -> Result<SenderSignatureV2, String> {
        let ed25519 = Ed25519Keypair::from_seed(&self.ed25519_seed).sign_detached(preimage);
        let ml_dsa = ml_dsa::Signer::try_sign(&self.ml_dsa_key(), preimage)
            .map_err(|error| format!("ML-DSA-65 signing failed: {error}"))?;
        Ok(SenderSignatureV2 {
            ed25519_signature: *ed25519.as_bytes(),
            ml_dsa_65_signature: ml_dsa.encode().as_slice().to_vec(),
        })
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

struct Fixture {
    built: BuiltDmEnvelopeV2,
    message_key: MessageKey,
    own: OwnEnvelopeRecipientV2,
}

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

fn active_sender() -> SenderInboundStateV2 {
    SenderInboundStateV2 {
        status: SenderDeviceStatusV2::Active,
        epoch_current: true,
        bundle_revision_retained: true,
    }
}

fn revoked_sender() -> SenderInboundStateV2 {
    SenderInboundStateV2 {
        status: SenderDeviceStatusV2::Revoked,
        epoch_current: false,
        bundle_revision_retained: false,
    }
}

fn published_bundle() -> Value {
    let golden: Value = serde_json::from_str(BUNDLE_GOLDEN).expect("bundle golden");
    golden["publishedActiveBundle"].clone()
}

/// A pending `UserDeviceKey` v2 signed by its own real hybrid signing keys.
fn pending_bundle() -> Value {
    let user = uuid(OWNER);
    let device = uuid(PENDING_DEVICE_UUID);
    let epoch = uuid(KEY_EPOCH_ID);
    let golden = published_bundle();
    let signer = HybridSigner::new(0x77);
    let signing = signer.signing_public_key();
    let mut bundle = json!({
        "version": 2,
        "bundleRevision": 1,
        "deviceKeyId": device_key_id_v2(&user, &device, &epoch).to_string(),
        "userUuid": user.to_string(),
        "deviceUuid": device.to_string(),
        "keyEpochId": epoch.to_string(),
        "identityDhPublicKeyBase64Url": golden["identityDhPublicKeyBase64Url"],
        "signingEd25519PublicKeyBase64Url": encode_base64url_v2(&signing.ed25519_public_key),
        "signingMlDsa65PublicKeyBase64Url": encode_base64url_v2(&signing.ml_dsa_65_public_key),
        "signedPreKeyId": golden["signedPreKeyId"],
        "signedPreKeyDhPublicKeyBase64Url": golden["signedPreKeyDhPublicKeyBase64Url"],
        "signedPreKeyMlKemPublicKeyBase64Url": golden["signedPreKeyMlKemPublicKeyBase64Url"],
        "oneTimePreKeys": [],
        "previewKey": null,
    });
    let canonical = canonical_json_v2(&bundle).expect("pending bundle canonical JSON");
    let signature = signer
        .sign(format!("{DEVICE_KEY_BUNDLE_DOMAIN} | {canonical}").as_bytes())
        .expect("pending bundle signature");
    bundle["deviceSignature"] = json!({
        "ed25519Base64Url": encode_base64url_v2(&signature.ed25519_signature),
        "mlDsa65Base64Url": encode_base64url_v2(&signature.ml_dsa_65_signature),
    });
    bundle
}

/// A real self-DM envelope built over a real ratchet and signed by both hybrid halves.
fn fixture() -> Fixture {
    let user = uuid(OWNER);
    let device = uuid(DEVICE_UUID);
    let epoch = uuid(KEY_EPOCH_ID);
    let device_key_id = device_key_id_v2(&user, &device, &epoch);
    let conversation_uuid = conversation_uuid_dm_v2(&user, &user);

    let mut rng = SequentialRng::new(0x40);
    let local = X25519Keypair::generate(&mut rng).expect("ratchet keypair");
    let remote = X25519Keypair::generate(&mut rng).expect("remote keypair");
    let mut ratchet = RatchetState::initiator(
        encode_base64url_v2(&[0x11; 32]),
        RootKey::from_bytes([0x22; 32]),
        local,
        remote.public_key(),
    )
    .expect("ratchet state");
    let (ratchet_header, message_key) = ratchet
        .next_sending_message_key(&mut rng)
        .expect("sending message key");

    let recipients = [RecipientEnvelopeInputV2 {
        user_uuid: user,
        device_uuid: device,
        recipient_device_key_id: device_key_id,
        ratchet_header,
        handshake: None,
        message_key: message_key.clone(),
    }];
    let devices = [DeviceKeyRefV2 {
        user_uuid: user,
        device_uuid: device,
        device_key_id,
    }];
    let plaintext = json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "FCS-2 native storage seam"}],
        "clientCreatedAt": "2026-11-27T12:34:50.123Z",
        "frankingKeyBase64Url": null,
    });
    let input = DmEnvelopeInputV2 {
        conversation_uuid,
        key_epoch_id: epoch,
        message_uuid: uuid(MESSAGE_UUID),
        message_key_id: uuid(MESSAGE_KEY_ID),
        sender_user_uuid: user,
        sender_device_uuid: device,
        created_at: "2026-11-27T12:34:56.789Z",
        plaintext: &plaintext,
        recipients: &recipients,
        sender_device_key_bundle: None,
        frank_tag_base64_url: None,
    };
    let policy = EnvelopeRecipientPolicyV2 {
        sender_user_uuid: user,
        sender_device_uuid: device,
        receiver_user_uuid: user,
        sender_devices: &devices,
        receiver_devices: &devices,
        sender_other_epoch_devices: &[],
    };
    let built = build_dm_envelope_v2(&mut rng, &HybridSigner::new(0x33), &input, &policy)
        .expect("DM envelope build");
    Fixture {
        built,
        message_key,
        own: OwnEnvelopeRecipientV2 {
            user_uuid: user,
            device_uuid: device,
            device_key_id,
        },
    }
}

// ---------------------------------------------------------------------------
// Inbound replay
// ---------------------------------------------------------------------------

#[test]
fn stored_opened_result_is_replayed_without_mutation() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let fixture = fixture();
    let opened = open_dm_envelope_with_message_key_v2(
        &fixture.built.wire,
        &fixture.own,
        &fixture.message_key,
    )
    .expect("open built envelope");

    let stored = block_on(record_opened_inbound_dm_v2(
        &mut stores,
        &opened,
        1_700_000_000,
    ))
    .expect("record");
    assert_eq!(stored.plaintext_json, opened.plaintext_json);
    assert_eq!(stored.stored_at_unix_seconds, 1_700_000_000);

    // A revoked sender does not matter: the exact replay is served from the store before any
    // credential check, and the stored bytes are returned unchanged.
    let verdict = block_on(gate_inbound_dm_v2(
        &stores,
        &fixture.built.wire,
        &fixture.own,
        &revoked_sender(),
    ))
    .expect("stored replay gate");
    match verdict {
        InboundReplayVerdictV2::ExactStoredReplay { stored: got, .. } => {
            assert_eq!(got, stored);
            assert_eq!(got.plaintext_json, opened.plaintext_json);
            assert_eq!(got.stored_at_unix_seconds, 1_700_000_000);
        }
        other => panic!("expected an exact stored replay, got {other:?}"),
    }

    // `record_opened_inbound_dm_v2` consumed both replay keys.
    let keys = inbound_replay_keys_v2(&fixture.built.wire, &fixture.own).expect("replay keys");
    assert!(
        block_on(stores.has_ratchet_position(&keys.position)).expect("position read"),
        "the accepted ratchet position is consumed"
    );
    assert!(
        block_on(stores.get_stored_inbound(&keys.message))
            .expect("stored read")
            .is_some(),
        "the accepted message result is stored"
    );
}

#[test]
fn a_fresh_wire_is_forwarded_and_a_rejection_stores_nothing() {
    let stores = NativeV2Stores::new(OWNER).expect("store");
    let fixture = fixture();
    let verdict = block_on(gate_inbound_dm_v2(
        &stores,
        &fixture.built.wire,
        &fixture.own,
        &active_sender(),
    ))
    .expect("fresh gate");
    assert!(matches!(verdict, InboundReplayVerdictV2::Fresh { .. }));

    let empty = NativeV2Stores::new(OWNER).expect("store");
    let error = block_on(gate_inbound_dm_v2(
        &empty,
        &fixture.built.wire,
        &fixture.own,
        &revoked_sender(),
    ))
    .expect_err("a fresh wire from a revoked sender is rejected");
    assert!(matches!(
        error,
        flora_client_fscp::v2::FscpV2InboundError::Rejected(_)
    ));
    let keys = inbound_replay_keys_v2(&fixture.built.wire, &fixture.own).expect("replay keys");
    assert!(
        !block_on(empty.has_ratchet_position(&keys.position)).expect("position read"),
        "a rejection must not consume the position"
    );
}

// ---------------------------------------------------------------------------
// Outbound exact wire
// ---------------------------------------------------------------------------

#[test]
fn persisted_wire_is_retried_byte_for_byte_and_ack_clears_it() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let fixture = fixture();
    let persisted =
        block_on(persist_outbound_send_v2(&mut stores, &fixture.built)).expect("persist");
    assert_eq!(persisted.wire, fixture.built.wire);
    assert!(persisted.wire.starts_with("fscp2:"));
    assert_eq!(persisted.message_uuid, fixture.built.parsed.message_uuid);
    assert_eq!(persisted.created_at, fixture.built.parsed.created_at);

    let regenerated = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-000000000001").expect("uuid");
    let retry = block_on(retry_outbound_send_v2(
        &mut stores,
        &persisted.message_uuid,
        SendAttemptOutcomeV2::TransportFailure,
        regenerated,
    ))
    .expect("retry decision");
    assert_eq!(
        retry.action,
        SendRetryActionV2::RetryPersistedWire {
            message_uuid: persisted.message_uuid
        }
    );
    assert_eq!(retry.wire.as_deref(), Some(fixture.built.wire.as_str()));

    let still_stored = block_on(stores.get_pending_send(&persisted.message_uuid))
        .expect("outbox read")
        .expect("the wire stays persisted until ack");
    assert_eq!(still_stored, persisted);

    block_on(acknowledge_outbound_send_v2(
        &mut stores,
        &persisted.message_uuid,
    ))
    .expect("ack");
    assert!(
        block_on(stores.get_pending_send(&persisted.message_uuid))
            .expect("outbox read")
            .is_none(),
        "ack clears the outbox entry"
    );
    assert!(matches!(
        block_on(retry_outbound_send_v2(
            &mut stores,
            &persisted.message_uuid,
            SendAttemptOutcomeV2::TransportFailure,
            regenerated,
        )),
        Err(FscpV2OutboundError::MissingPersistedSend { .. })
    ));
}

// ---------------------------------------------------------------------------
// Device material
// ---------------------------------------------------------------------------

#[test]
fn active_device_import_loads_back_and_pending_import_fails_closed() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");

    // A signed pending bundle is stored as pending and is never usable as active.
    let pending_bundle = pending_bundle();
    let pending = block_on(import_pending_device_v2(
        &mut stores,
        OWNER,
        &pending_bundle,
    ))
    .expect("pending import");
    assert_eq!(pending.status, FscpV2StoredDeviceStatus::Pending);
    assert_eq!(pending.bundle, pending_bundle);
    assert!(
        block_on(load_active_device_v2(&stores, OWNER, &pending.device_uuid))
            .expect("pending load")
            .is_none(),
        "a pending record never loads as active"
    );

    let bundle = published_bundle();
    let record = block_on(import_active_device_v2(&mut stores, OWNER, &bundle)).expect("import");
    assert_eq!(record.status, FscpV2StoredDeviceStatus::Active);
    assert_eq!(
        record.device_uuid,
        uuid(bundle["deviceUuid"].as_str().expect("deviceUuid"))
    );

    let loaded = block_on(load_active_device_v2(&stores, OWNER, &record.device_uuid))
        .expect("load")
        .expect("active record");
    assert_eq!(loaded.device_uuid(), record.device_uuid);

    // The pending import verifies its bundle first: an active-shaped bundle without account
    // identity is rejected and the stored active record is untouched.
    let mut shaped = bundle.clone();
    shaped
        .as_object_mut()
        .expect("bundle object")
        .remove("accountIdentity");
    let error = block_on(import_pending_device_v2(&mut stores, OWNER, &shaped))
        .expect_err("an active-shaped bundle is not a pending bundle");
    assert!(matches!(error, FscpV2DeviceError::Identity(_)));

    let kept = block_on(stores.get_device_record(OWNER, &record.device_uuid))
        .expect("device read")
        .expect("the active record survives the rejected import");
    assert_eq!(kept.status, FscpV2StoredDeviceStatus::Active);
    assert_eq!(kept.bundle, bundle);

    // An empty owner fails before any store write.
    let error =
        block_on(import_active_device_v2(&mut stores, "   ", &bundle)).expect_err("empty owner");
    assert!(matches!(error, FscpV2DeviceError::Identity(_)));
}

#[test]
fn sealed_identity_round_trips_and_store_debug_is_redacted() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let epoch = uuid(KEY_EPOCH_ID);
    let sealed = SealedAccountIdentityV2::from_host_sealed(vec![9, 8, 7, 6]);
    block_on(store_sealed_account_identity_v2(
        &mut stores,
        OWNER,
        &epoch,
        &sealed,
    ))
    .expect("store sealed identity");

    let loaded = block_on(stores.get_sealed_account_identity(OWNER, &epoch))
        .expect("sealed read")
        .expect("sealed identity");
    assert_eq!(loaded, sealed);
    assert_eq!(loaded.as_bytes(), &[9, 8, 7, 6]);
    let sealed_debug = format!("{loaded:?}");
    assert!(sealed_debug.contains("<sealed>"));
    assert!(!sealed_debug.contains("9, 8"));

    let store_debug = format!("{stores:?}");
    assert!(store_debug.contains(OWNER));
    assert!(store_debug.contains("<process-local>") || store_debug.contains("NativeV2Stores"));
    assert!(!store_debug.contains("9, 8"));
}

// ---------------------------------------------------------------------------
// Owner isolation
// ---------------------------------------------------------------------------

#[test]
fn owners_cannot_see_or_write_each_others_state() {
    let mut alice = NativeV2Stores::new(OWNER).expect("alice store");
    let mut bob = NativeV2Stores::new(OTHER_OWNER).expect("bob store");
    let fixture = fixture();
    let opened = open_dm_envelope_with_message_key_v2(
        &fixture.built.wire,
        &fixture.own,
        &fixture.message_key,
    )
    .expect("open built envelope");
    block_on(record_opened_inbound_dm_v2(
        &mut alice,
        &opened,
        1_700_000_000,
    ))
    .expect("record");
    let send = block_on(persist_outbound_send_v2(&mut alice, &fixture.built)).expect("persist");
    let record = block_on(import_active_device_v2(
        &mut alice,
        OWNER,
        &published_bundle(),
    ))
    .expect("import");
    let epoch = uuid(KEY_EPOCH_ID);
    let sealed = SealedAccountIdentityV2::from_host_sealed(vec![1, 2, 3]);
    block_on(store_sealed_account_identity_v2(
        &mut alice, OWNER, &epoch, &sealed,
    ))
    .expect("sealed store");

    // Bob's replay store has no result and no consumed position for Alice's wire.
    let verdict = block_on(gate_inbound_dm_v2(
        &bob,
        &fixture.built.wire,
        &fixture.own,
        &active_sender(),
    ))
    .expect("bob gate");
    assert!(matches!(verdict, InboundReplayVerdictV2::Fresh { .. }));

    // Bob's outbox is empty.
    assert!(
        block_on(bob.get_pending_send(&send.message_uuid))
            .expect("bob outbox read")
            .is_none()
    );

    // Bob's own owner cannot see Alice's active device.
    assert!(
        block_on(load_active_device_v2(
            &bob,
            OTHER_OWNER,
            &record.device_uuid
        ))
        .expect("bob device load")
        .is_none()
    );

    // Naming Alice's owner against Bob's store fails closed for every device method.
    assert!(matches!(
        block_on(bob.get_device_record(OWNER, &record.device_uuid)),
        Err(NativeV2StoreError::ForeignOwner)
    ));
    assert!(matches!(
        block_on(bob.put_device_record(OWNER, &record)),
        Err(NativeV2StoreError::ForeignOwner)
    ));
    assert!(matches!(
        block_on(bob.delete_device_record(OWNER, &record.device_uuid)),
        Err(NativeV2StoreError::ForeignOwner)
    ));
    assert!(matches!(
        block_on(bob.get_sealed_account_identity(OWNER, &epoch)),
        Err(NativeV2StoreError::ForeignOwner)
    ));
    assert!(matches!(
        block_on(bob.put_sealed_account_identity(OWNER, &epoch, &sealed)),
        Err(NativeV2StoreError::ForeignOwner)
    ));

    // Alice's record is intact after Bob's rejected writes.
    let kept = block_on(alice.get_device_record(OWNER, &record.device_uuid))
        .expect("alice device read")
        .expect("alice record");
    assert_eq!(kept, record);

    assert!(matches!(
        NativeV2Stores::new("   "),
        Err(NativeV2StoreError::EmptyOwner)
    ));
}

// ---------------------------------------------------------------------------
// Persisted collection bounds
// ---------------------------------------------------------------------------

fn replay_result(sender: Uuid, index: u128, timestamp: i64) -> StoredInboundResultV2 {
    StoredInboundResultV2 {
        keys: InboundReplayKeysV2 {
            message: MessageReplayKeyV2::new(sender, Uuid::from_u128(index)),
            position: RatchetPositionV2 {
                session_id: "session-bounded".to_owned(),
                dh_public: [0x21; 32],
                n: index as u32,
            },
        },
        padded_plaintext: "{}".to_owned(),
        plaintext_json: "{}".to_owned(),
        stored_at_unix_seconds: timestamp,
    }
}

#[test]
fn stored_inbound_evicts_the_oldest_entry_and_its_ratchet_position_at_the_bound() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let sender = Uuid::parse_str(DEVICE_UUID).expect("device uuid");
    let base_timestamp = 1_700_000_000_i64;
    for index in 0..FSCP_V2_MAX_STORED_INBOUND {
        let result = replay_result(sender, 0x500 + index as u128, base_timestamp + index as i64);
        block_on(stores.put_stored_inbound(&result)).expect("seed stored inbound");
    }
    let oldest = replay_result(sender, 0x500, base_timestamp);
    assert!(
        block_on(stores.get_stored_inbound(&oldest.keys.message))
            .expect("read")
            .is_some()
    );

    let newest = replay_result(
        sender,
        0x900,
        base_timestamp + FSCP_V2_MAX_STORED_INBOUND as i64,
    );
    block_on(stores.put_stored_inbound(&newest)).expect("evicting put");
    assert!(
        block_on(stores.get_stored_inbound(&oldest.keys.message))
            .expect("read")
            .is_none()
    );
    assert!(!block_on(stores.has_ratchet_position(&oldest.keys.position)).expect("position read"));
    assert!(
        block_on(stores.get_stored_inbound(&newest.keys.message))
            .expect("read")
            .is_some()
    );
    assert!(block_on(stores.has_ratchet_position(&newest.keys.position)).expect("position read"));

    // A stale insertion is evicted itself instead of pushing out a newer result.
    let stale = replay_result(sender, 0xa00, base_timestamp - 1);
    block_on(stores.put_stored_inbound(&stale)).expect("stale put");
    assert!(
        block_on(stores.get_stored_inbound(&stale.keys.message))
            .expect("read")
            .is_none()
    );
    assert!(!block_on(stores.has_ratchet_position(&stale.keys.position)).expect("position read"));
    assert!(
        block_on(stores.get_stored_inbound(&newest.keys.message))
            .expect("read")
            .is_some()
    );
}

#[test]
fn stored_inbound_eviction_breaks_timestamp_ties_by_replay_key() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let sender = Uuid::parse_str(DEVICE_UUID).expect("device uuid");
    let timestamp = 1_700_000_000_i64;
    for index in 0..FSCP_V2_MAX_STORED_INBOUND {
        let result = replay_result(sender, 0x1000 + index as u128, timestamp);
        block_on(stores.put_stored_inbound(&result)).expect("seed stored inbound");
    }
    let lowest = replay_result(sender, 0x1000, timestamp);
    assert!(block_on(stores.has_ratchet_position(&lowest.keys.position)).expect("position read"));

    // Same timestamp, smaller replay key than every stored entry: the new entry is the lowest
    // `(storedAtUnixSeconds, replayKey)` pair and is evicted itself together with its position.
    let low_key = replay_result(sender, 0x0f, timestamp);
    block_on(stores.put_stored_inbound(&low_key)).expect("low key put");
    assert!(
        block_on(stores.get_stored_inbound(&low_key.keys.message))
            .expect("read")
            .is_none()
    );
    assert!(!block_on(stores.has_ratchet_position(&low_key.keys.position)).expect("position read"));
    assert!(
        block_on(stores.get_stored_inbound(&lowest.keys.message))
            .expect("read")
            .is_some()
    );
    assert!(block_on(stores.has_ratchet_position(&lowest.keys.position)).expect("position read"));

    // Same timestamp, larger replay key: the smallest stored entry is evicted with its position.
    let high_key = replay_result(sender, 0x1fff, timestamp);
    block_on(stores.put_stored_inbound(&high_key)).expect("high key put");
    assert!(
        block_on(stores.get_stored_inbound(&high_key.keys.message))
            .expect("read")
            .is_some()
    );
    assert!(block_on(stores.has_ratchet_position(&high_key.keys.position)).expect("position read"));
    assert!(
        block_on(stores.get_stored_inbound(&lowest.keys.message))
            .expect("read")
            .is_none()
    );
    assert!(!block_on(stores.has_ratchet_position(&lowest.keys.position)).expect("position read"));
}

#[test]
fn ratchet_positions_keep_the_set_bounded() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    for n in 0..=FSCP_V2_MAX_RATCHET_POSITIONS {
        let position = RatchetPositionV2 {
            session_id: "session-bounded".to_owned(),
            dh_public: [0x22; 32],
            n: n as u32,
        };
        block_on(stores.put_ratchet_position(&position)).expect("put position");
    }
    assert!(
        !block_on(stores.has_ratchet_position(&RatchetPositionV2 {
            session_id: "session-bounded".to_owned(),
            dh_public: [0x22; 32],
            n: 0,
        }))
        .expect("position read")
    );
    assert!(
        block_on(stores.has_ratchet_position(&RatchetPositionV2 {
            session_id: "session-bounded".to_owned(),
            dh_public: [0x22; 32],
            n: FSCP_V2_MAX_RATCHET_POSITIONS as u32,
        }))
        .expect("position read")
    );
}

#[test]
fn sender_identity_anchors_are_capped_without_evicting_existing_keys() {
    let stores = NativeV2Stores::new(OWNER).expect("store");
    let epoch = Uuid::parse_str(KEY_EPOCH_ID).expect("epoch uuid");
    let identity = AccountIdentityPublicV2::from_public_keys([0x71; 32], vec![0x72; 1952])
        .expect("fixture anchor identity");
    for index in 0..FSCP_V2_MAX_IDENTITY_ANCHORS {
        stores.record_sender_identity(Uuid::from_u128(1 + index as u128), epoch, identity.clone());
    }
    assert_eq!(
        stores.cached_sender_identity(Uuid::from_u128(1), epoch),
        Some(identity.clone())
    );

    // An existing key is still replaced in place at the bound.
    let existing_sender = Uuid::from_u128(1);
    let replacement = AccountIdentityPublicV2::from_public_keys([0x81; 32], vec![0x82; 1952])
        .expect("replacement identity");
    stores.record_sender_identity(existing_sender, epoch, replacement.clone());
    assert_eq!(
        stores.cached_sender_identity(existing_sender, epoch),
        Some(replacement)
    );

    // A new key at the bound is ignored: existing anchors are never evicted.
    let new_sender = Uuid::from_u128(1 + FSCP_V2_MAX_IDENTITY_ANCHORS as u128);
    stores.record_sender_identity(new_sender, epoch, identity);
    assert!(stores.cached_sender_identity(new_sender, epoch).is_none());
    assert!(
        stores
            .cached_sender_identity(existing_sender, epoch)
            .is_some()
    );
}
