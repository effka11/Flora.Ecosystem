//! Shared IndexedDB plumbing of the client state database (`p3_3c5_idb_state.md` §2).
//!
//! One database per origin holds every namespace: the profile id is part of each primary key, so
//! the shadow import and a future production namespace never see each other's records. Three object
//! stores make up the schema:
//!
//! | Store | Key | Value |
//! | --- | --- | --- |
//! | `envelopes` | `${profileId}\u0000${kind}` | JSON [`flora_client_state::ClientStateEnvelope`] |
//! | `keys` | `${profileId}\u0000*\u0000${keyId}` | structured-cloned non-extractable `CryptoKey` |
//! | `keyMeta` | `${profileId}\u0000${kind}` | JSON [`flora_client_state::ClientStateKeyMeta`] (P3-4b) |
//!
//! # Upgrades are additive
//!
//! The version only moves forward, and `onupgradeneeded` creates the stores that are missing instead
//! of recreating the schema: a version-1 database keeps its envelopes and key handles when it opens
//! at version 2 and gains `keyMeta`. An already present store is left untouched — IndexedDB throws
//! `ConstraintError` on a duplicate `createObjectStore`.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{DomStringList, IdbDatabase, IdbOpenDbRequest, IdbRequest};

/// Database the state stores own (one per origin, shared by namespaces).
pub const STATE_DB_NAME: &str = "flora-client-state";
/// Schema version of the database: `1` introduced `envelopes`/`keys`, `2` adds `keyMeta`.
pub const STATE_DB_VERSION: u32 = 2;
/// Object store of sealed envelopes.
pub const ENVELOPES_STORE: &str = "envelopes";
/// Object store of non-extractable key handles.
pub const KEYS_STORE: &str = "keys";
/// Object store of keyring records (`ClientStateKeyMeta`).
pub const KEY_META_STORE: &str = "keyMeta";

/// Every object store of the schema, in creation order.
pub const STATE_DB_STORES: [&str; 3] = [ENVELOPES_STORE, KEYS_STORE, KEY_META_STORE];

/// Why the state database could not be opened or a request failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StateDbError {
    /// IndexedDB is unavailable (private mode, SSR, blocked storage).
    #[error("IndexedDB is unavailable")]
    Unavailable,
    /// The platform request failed.
    #[error("IndexedDB operation failed")]
    Platform,
}

/// Open (and upgrade on first use) the state database.
///
/// # Errors
///
/// [`StateDbError::Unavailable`] without `indexedDB`, [`StateDbError::Platform`] when opening
/// fails — including a database written by a newer schema version.
pub async fn open_state_db() -> Result<IdbDatabase, StateDbError> {
    let factory = web_sys::window()
        .and_then(|window| window.indexed_db().ok().flatten())
        .ok_or(StateDbError::Unavailable)?;

    let request: IdbOpenDbRequest = factory
        .open_with_u32(STATE_DB_NAME, STATE_DB_VERSION)
        .map_err(|_| StateDbError::Platform)?;

    let upgrade_request = request.clone();
    let on_upgrade = Closure::<dyn FnMut()>::new(move || {
        if let Ok(value) = upgrade_request.result()
            && let Ok(db) = value.dyn_into::<IdbDatabase>()
        {
            let existing: DomStringList = db.object_store_names();
            for name in STATE_DB_STORES {
                if !existing.contains(name) {
                    let _ = db.create_object_store(name);
                }
            }
        }
    });
    request.set_onupgradeneeded(Some(on_upgrade.as_ref().unchecked_ref()));

    let value = wait(&request).await?;
    drop(on_upgrade);

    value
        .dyn_into::<IdbDatabase>()
        .map_err(|_| StateDbError::Platform)
}

#[derive(Default)]
struct RequestState {
    result: Option<Result<JsValue, ()>>,
    waker: Option<Waker>,
}

/// Await one IndexedDB request (`onsuccess` / `onerror`).
pub fn wait(request: &IdbRequest) -> impl Future<Output = Result<JsValue, StateDbError>> {
    let state = Rc::new(RefCell::new(RequestState::default()));

    let success_state = Rc::clone(&state);
    let success_request = request.clone();
    let on_success = Closure::<dyn FnMut()>::new(move || {
        let mut slot = success_state.borrow_mut();
        slot.result = Some(success_request.result().map_err(|_| ()));
        if let Some(waker) = slot.waker.take() {
            waker.wake();
        }
    });

    let error_state = Rc::clone(&state);
    let on_error = Closure::<dyn FnMut()>::new(move || {
        let mut slot = error_state.borrow_mut();
        slot.result = Some(Err(()));
        if let Some(waker) = slot.waker.take() {
            waker.wake();
        }
    });

    request.set_onsuccess(Some(on_success.as_ref().unchecked_ref()));
    request.set_onerror(Some(on_error.as_ref().unchecked_ref()));

    RequestFuture {
        state,
        _on_success: on_success,
        _on_error: on_error,
    }
}

struct RequestFuture {
    state: Rc<RefCell<RequestState>>,
    _on_success: Closure<dyn FnMut()>,
    _on_error: Closure<dyn FnMut()>,
}

impl Future for RequestFuture {
    type Output = Result<JsValue, StateDbError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.state.borrow_mut();
        if let Some(result) = slot.result.take() {
            return Poll::Ready(result.map_err(|()| StateDbError::Platform));
        }
        slot.waker = Some(context.waker().clone());
        Poll::Pending
    }
}
