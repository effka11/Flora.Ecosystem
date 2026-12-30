#![cfg(feature = "fcs2")]

//! Native FCS-2 sender account-identity anchors (`src/fscp_v2.rs`, D54): the process-local
//! `(senderUserUuid, keyEpochId)` cache a later checked receive compares a sender bundle against.
//!
//! The anchors are storage only in this slice: recording, isolation by key and owner, overwrite,
//! clear, and independence from the replay/session memory the same store keeps. No receive path
//! reads them yet, so no crypto is involved.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    AccountIdentityPublicV2, FscpV2ReplayStore, FscpV2SessionRecordV2, FscpV2SessionRole,
    FscpV2SessionStatus, FscpV2SessionStore, MessageReplayKeyV2, RatchetPositionV2,
    StoredInboundResultV2,
};
use flora_client_native::NativeV2Stores;
use fscp_client::v2::InboundReplayKeysV2;
use serde_json::json;
use uuid::Uuid;

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const OTHER_OWNER: &str = "33333333-3333-4333-8333-333333333333";
const SENDER_USER: &str = "44444444-4444-4444-8444-444444444444";
const OTHER_SENDER_USER: &str = "55555555-5555-4555-8555-555555555555";
const KEY_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const OTHER_KEY_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const SENDER_DEVICE: &str = "d4444444-4444-4444-8444-444444444444";
const MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-23456789abcd";
const SESSION_ID: &str = "session-anchors";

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

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

/// Public account identity halves of one sender epoch.
fn identity(ed25519_seed: u8, ml_dsa65_seed: u8) -> AccountIdentityPublicV2 {
    AccountIdentityPublicV2::from_public_keys([ed25519_seed; 32], vec![ml_dsa65_seed; 1952])
        .expect("account identity public keys")
}

// ---------------------------------------------------------------------------
// Round trip
// ---------------------------------------------------------------------------

#[test]
fn record_then_cache_returns_an_equal_clone() {
    let stores = NativeV2Stores::new(OWNER).expect("store");
    let sender = uuid(SENDER_USER);
    let epoch = uuid(KEY_EPOCH);
    let anchor = identity(7, 9);

    assert_eq!(stores.cached_sender_identity(sender, epoch), None);
    stores.record_sender_identity(sender, epoch, anchor.clone());
    assert_eq!(
        stores.cached_sender_identity(sender, epoch),
        Some(anchor.clone())
    );

    // Every read is an equal, independent clone of the stored anchor.
    assert_eq!(stores.cached_sender_identity(sender, epoch), Some(anchor));
}

// ---------------------------------------------------------------------------
// Key isolation and overwrite
// ---------------------------------------------------------------------------

#[test]
fn different_keys_are_isolated_and_overwrite_replaces() {
    let stores = NativeV2Stores::new(OWNER).expect("store");
    let sender = uuid(SENDER_USER);
    let other_sender = uuid(OTHER_SENDER_USER);
    let epoch = uuid(KEY_EPOCH);
    let other_epoch = uuid(OTHER_KEY_EPOCH);
    let first = identity(7, 9);
    let second = identity(8, 10);

    stores.record_sender_identity(sender, epoch, first.clone());
    // Another epoch of the same sender and the same epoch of another sender stay empty.
    assert_eq!(stores.cached_sender_identity(sender, other_epoch), None);
    assert_eq!(stores.cached_sender_identity(other_sender, epoch), None);

    stores.record_sender_identity(sender, other_epoch, second.clone());
    stores.record_sender_identity(other_sender, epoch, second.clone());
    assert_eq!(stores.cached_sender_identity(sender, epoch), Some(first));
    assert_eq!(
        stores.cached_sender_identity(sender, other_epoch),
        Some(second.clone())
    );
    assert_eq!(
        stores.cached_sender_identity(other_sender, epoch),
        Some(second.clone())
    );

    // Recording the same key again replaces the earlier anchor instead of adding a second one.
    stores.record_sender_identity(sender, epoch, second.clone());
    assert_eq!(stores.cached_sender_identity(sender, epoch), Some(second));
}

// ---------------------------------------------------------------------------
// Clear
// ---------------------------------------------------------------------------

#[test]
fn clear_sender_identities_empties_the_cache() {
    let stores = NativeV2Stores::new(OWNER).expect("store");
    let sender = uuid(SENDER_USER);
    let other_sender = uuid(OTHER_SENDER_USER);
    let epoch = uuid(KEY_EPOCH);
    let other_epoch = uuid(OTHER_KEY_EPOCH);

    stores.record_sender_identity(sender, epoch, identity(7, 9));
    stores.record_sender_identity(other_sender, other_epoch, identity(8, 10));

    stores.clear_sender_identities();
    assert_eq!(stores.cached_sender_identity(sender, epoch), None);
    assert_eq!(
        stores.cached_sender_identity(other_sender, other_epoch),
        None
    );

    // Clearing an already empty cache is a no-op.
    stores.clear_sender_identities();
    assert_eq!(stores.cached_sender_identity(sender, epoch), None);
}

// ---------------------------------------------------------------------------
// Owner isolation
// ---------------------------------------------------------------------------

#[test]
fn stores_for_different_owners_do_not_share_anchors() {
    let own = NativeV2Stores::new(OWNER).expect("own store");
    let other = NativeV2Stores::new(OTHER_OWNER).expect("other store");
    let sender = uuid(SENDER_USER);
    let epoch = uuid(KEY_EPOCH);
    let own_anchor = identity(7, 9);
    let other_anchor = identity(8, 10);

    own.record_sender_identity(sender, epoch, own_anchor.clone());
    assert_eq!(other.cached_sender_identity(sender, epoch), None);

    other.record_sender_identity(sender, epoch, other_anchor.clone());
    assert_eq!(
        own.cached_sender_identity(sender, epoch),
        Some(own_anchor.clone())
    );
    assert_eq!(
        other.cached_sender_identity(sender, epoch),
        Some(other_anchor)
    );

    // Clearing one owner's anchors leaves the other owner's cache untouched.
    other.clear_sender_identities();
    assert_eq!(own.cached_sender_identity(sender, epoch), Some(own_anchor));
    assert_eq!(other.cached_sender_identity(sender, epoch), None);
}

// ---------------------------------------------------------------------------
// Independence from the replay/session memory
// ---------------------------------------------------------------------------

#[test]
fn anchors_are_independent_of_replay_and_session_storage() {
    let mut stores = NativeV2Stores::new(OWNER).expect("plain store still constructs");
    assert_eq!(stores.owner_norm(), OWNER);
    let sender = uuid(SENDER_USER);
    let epoch = uuid(KEY_EPOCH);
    let anchor = identity(7, 9);
    let replay_keys = InboundReplayKeysV2 {
        message: MessageReplayKeyV2::new(uuid(SENDER_DEVICE), uuid(MESSAGE_UUID)),
        position: RatchetPositionV2 {
            session_id: SESSION_ID.to_owned(),
            dh_public: [0x31; 32],
            n: 1,
        },
    };
    let stored_inbound = StoredInboundResultV2 {
        keys: replay_keys.clone(),
        padded_plaintext: "{}".to_owned(),
        plaintext_json: "{}".to_owned(),
        stored_at_unix_seconds: 1_700_000_000,
    };
    let session = FscpV2SessionRecordV2 {
        session_id: SESSION_ID.to_owned(),
        own_device_uuid: uuid(SENDER_DEVICE),
        role: FscpV2SessionRole::Responder,
        state: json!({"sessionId": SESSION_ID}),
        status: FscpV2SessionStatus::Ready,
        consecutive_key_mismatches: 0,
    };

    block_on(stores.put_stored_inbound(&stored_inbound)).expect("seed replay");
    block_on(stores.put_session(OWNER, &session)).expect("seed session");
    stores.record_sender_identity(sender, epoch, anchor.clone());

    // The anchor is readable beside the replay result and the session, and writing it left both
    // payloads byte-identical.
    assert_eq!(
        stores.cached_sender_identity(sender, epoch),
        Some(anchor.clone())
    );
    assert_eq!(
        block_on(stores.get_stored_inbound(&replay_keys.message)).expect("replay read"),
        Some(stored_inbound)
    );
    assert_eq!(
        block_on(stores.get_session(OWNER, SESSION_ID)).expect("session read"),
        Some(session)
    );

    // Clearing the anchors leaves the replay and session memory as it was.
    stores.clear_sender_identities();
    assert_eq!(stores.cached_sender_identity(sender, epoch), None);
    assert!(
        block_on(stores.get_stored_inbound(&replay_keys.message))
            .expect("replay read after clear")
            .is_some()
    );
    assert!(
        block_on(stores.get_session(OWNER, SESSION_ID))
            .expect("session read after clear")
            .is_some()
    );
}
