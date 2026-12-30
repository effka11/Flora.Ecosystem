//! Deterministic tests for the FSCP local-material store functions (`src/keys.rs`).
//!
//! Persistence is a fake [`KeyStorage`] that records every call, so the tests prove both the
//! round-trip and that the functions actually hit the store. `block_on` is the same hand-written
//! executor used by `tests/resilience.rs` (no async runtime); every fake future completes on its
//! first poll, so each run is deterministic.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    FscpKeyMaterialError, FscpLocalMaterial, FscpLocalMaterialError, FscpProfileRecord, KeyStorage,
    clear_fscp_material_for_user, load_fscp_local_material, persist_fscp_local_material,
};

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
// Fake store
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct StorageError;

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("storage unavailable")
    }
}

impl std::error::Error for StorageError {}

/// A store that keeps the profile per owner and counts every call.
#[derive(Default)]
struct FakeKeyStorage {
    profiles: RefCell<HashMap<String, FscpProfileRecord>>,
    reads: Cell<u32>,
    writes: Cell<u32>,
    clears: Cell<u32>,
}

impl FakeKeyStorage {
    fn stored(&self, owner_norm: &str) -> Option<FscpProfileRecord> {
        self.profiles.borrow().get(owner_norm).cloned()
    }

    fn reads(&self) -> u32 {
        self.reads.get()
    }

    fn writes(&self) -> u32 {
        self.writes.get()
    }

    fn clears(&self) -> u32 {
        self.clears.get()
    }
}

impl KeyStorage for FakeKeyStorage {
    type Error = StorageError;

    async fn get_profile(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpProfileRecord>, Self::Error> {
        self.reads.set(self.reads.get() + 1);
        Ok(self.stored(owner_norm))
    }

    async fn set_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> Result<(), Self::Error> {
        self.writes.set(self.writes.get() + 1);
        self.profiles
            .borrow_mut()
            .insert(owner_norm.to_owned(), record.clone());
        Ok(())
    }

    async fn clear_profile(&mut self, owner_norm: &str) -> Result<(), Self::Error> {
        self.clears.set(self.clears.get() + 1);
        self.profiles.borrow_mut().remove(owner_norm);
        Ok(())
    }

    async fn clear_all_profiles(&mut self) -> Result<(), Self::Error> {
        self.clears.set(self.clears.get() + 1);
        self.profiles.borrow_mut().clear();
        Ok(())
    }
}

fn material() -> FscpLocalMaterial {
    FscpLocalMaterial::new([0x11; 32], [0x22; 64], Some("dev-1".to_owned()))
}

// ---------------------------------------------------------------------------
// Round-trip through the store
// ---------------------------------------------------------------------------

#[test]
fn persist_then_load_round_trips_through_the_store() {
    let mut storage = FakeKeyStorage::default();

    block_on(persist_fscp_local_material(
        &mut storage,
        "owner-1",
        &material(),
    ))
    .expect("persist");
    assert_eq!(storage.writes(), 1);
    assert_eq!(storage.reads(), 0);

    // The record really is in the store, keyed by the normalised owner.
    let record = storage.stored("owner-1").expect("stored record");
    assert_eq!(record.device_uuid_from_server.as_deref(), Some("dev-1"));

    let loaded = block_on(load_fscp_local_material(&storage, "owner-1"))
        .expect("load")
        .expect("some material");
    assert_eq!(loaded.agreement_private_key(), &[0x11_u8; 32]);
    assert_eq!(loaded.signing_private_key(), &[0x22_u8; 64]);
    assert_eq!(loaded.device_uuid_from_server(), Some("dev-1"));
    assert_eq!(storage.reads(), 1);
}

#[test]
fn load_returns_none_when_nothing_is_stored() {
    let storage = FakeKeyStorage::default();
    let loaded = block_on(load_fscp_local_material(&storage, "owner-1")).expect("load");
    assert!(loaded.is_none());
    // The store was consulted, so the `None` is "empty", not "skipped".
    assert_eq!(storage.reads(), 1);
}

#[test]
fn owner_is_trimmed_and_lowercased_before_the_store_sees_it() {
    let mut storage = FakeKeyStorage::default();
    block_on(persist_fscp_local_material(
        &mut storage,
        "  Owner@Example.COM  ",
        &material(),
    ))
    .expect("persist");

    assert!(storage.stored("owner@example.com").is_some());
    let loaded = block_on(load_fscp_local_material(&storage, "owner@example.com"))
        .expect("load")
        .expect("some material");
    assert_eq!(loaded.device_uuid_from_server(), Some("dev-1"));
}

#[test]
fn device_id_absent_round_trips_as_none() {
    let mut storage = FakeKeyStorage::default();
    let without_device = FscpLocalMaterial::new([0x33; 32], [0x44; 64], None);
    block_on(persist_fscp_local_material(
        &mut storage,
        "owner-1",
        &without_device,
    ))
    .expect("persist");
    assert_eq!(
        storage
            .stored("owner-1")
            .expect("record")
            .device_uuid_from_server,
        None
    );

    let loaded = block_on(load_fscp_local_material(&storage, "owner-1"))
        .expect("load")
        .expect("some material");
    assert_eq!(loaded.device_uuid_from_server(), None);
}

#[test]
fn an_empty_stored_device_id_loads_as_none() {
    // The kernel treats `""` like `null`; this pins that rule through the store path.
    let mut storage = FakeKeyStorage::default();
    block_on(persist_fscp_local_material(
        &mut storage,
        "owner-1",
        &material(),
    ))
    .expect("persist");
    let mut record = storage.stored("owner-1").expect("stored record");
    record.device_uuid_from_server = Some(String::new());
    block_on(storage.set_profile("owner-1", &record)).expect("seed");

    let loaded = block_on(load_fscp_local_material(&storage, "owner-1"))
        .expect("load")
        .expect("some material");
    assert_eq!(loaded.device_uuid_from_server(), None);
}

#[test]
fn clear_removes_the_stored_profile() {
    let mut storage = FakeKeyStorage::default();
    block_on(persist_fscp_local_material(
        &mut storage,
        "owner-1",
        &material(),
    ))
    .expect("persist");
    assert!(storage.stored("owner-1").is_some());

    block_on(clear_fscp_material_for_user(&mut storage, "owner-1")).expect("clear");
    assert!(storage.stored("owner-1").is_none());
    assert_eq!(storage.clears(), 1);
}

// ---------------------------------------------------------------------------
// Asymmetric empty-owner behaviour
// ---------------------------------------------------------------------------

#[test]
fn empty_owner_is_a_no_op_for_clear_a_none_for_load_and_an_error_for_persist() {
    let mut storage = FakeKeyStorage::default();

    // clear: silent no-op — the store is never touched.
    block_on(clear_fscp_material_for_user(&mut storage, "   ")).expect("clear no-op");
    assert_eq!(storage.clears(), 0);

    // load: nothing stored — the store is never touched.
    let loaded = block_on(load_fscp_local_material(&storage, "\t")).expect("load");
    assert!(loaded.is_none());
    assert_eq!(storage.reads(), 0);

    // persist: an error, and the store is never touched.
    let outcome = block_on(persist_fscp_local_material(&mut storage, "", &material()));
    assert!(matches!(outcome, Err(FscpKeyMaterialError::EmptyOwner)));
    assert_eq!(storage.writes(), 0);
}

// ---------------------------------------------------------------------------
// Decode failures stay typed
// ---------------------------------------------------------------------------

#[test]
fn a_corrupt_stored_record_is_a_typed_material_error() {
    let mut storage = FakeKeyStorage::default();
    block_on(storage.set_profile(
        "owner-1",
        &FscpProfileRecord {
            // Not canonical base64url (`+` is the standard alphabet).
            agreement_private_b64: "not+canonical".to_owned(),
            signing_private_b64: "AAAA".to_owned(),
            device_uuid_from_server: None,
            device_agreement_private_b64: None,
            device_signing_private_b64: None,
            pending_device_epoch: None,
        },
    ))
    .expect("seed");

    let outcome = block_on(load_fscp_local_material(&storage, "owner-1"));
    assert!(matches!(
        outcome,
        Err(FscpKeyMaterialError::Material(
            FscpLocalMaterialError::Decode(_)
        ))
    ));
}
