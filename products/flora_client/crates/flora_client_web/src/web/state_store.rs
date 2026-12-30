//! `IdbStateStore` — IndexedDB implementation of [`StateStore`] for the `fscp` profile.
//!
//! Schema and key layout: `documents/plan/p3_3c5_idb_state.md` §2. Envelopes and non-extractable
//! `CryptoKey` handles live in one database, separated by the profile namespace that is part of
//! every primary key, so the shadow namespace and a future production namespace never see each
//! other.
//!
//! # Transaction note
//!
//! `write` reads the current envelope and writes the new one in **two** transactions instead of one.
//! IndexedDB auto-commits a transaction when control returns to the event loop without pending
//! requests, and a Rust `.await` between `get` and `put` does exactly that; chaining the requests
//! through JS callbacks would avoid it at the cost of an unreadable state machine. The race that
//! opens is closed above this crate: the driver holds the `flora-fscp-import` Web Lock and every
//! write is additionally guarded by [`flora_client_state::accept_write`] (strictly monotonic
//! `revision`), so a stale writer cannot win.

use flora_client_state::{ClientStateEnvelope, EnvelopeError, StateKind, StateStore, accept_write};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{IdbDatabase, IdbTransactionMode};

use super::state_db::{StateDbError, open_state_db, wait};

pub use super::state_db::{ENVELOPES_STORE, KEY_META_STORE, KEYS_STORE, STATE_DB_NAME};

/// Why a state-store operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StateStoreError {
    /// The envelope format rejected the write.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// IndexedDB is unavailable (private mode, SSR, blocked storage).
    #[error("IndexedDB is unavailable")]
    Unavailable,
    /// The platform request failed.
    #[error("IndexedDB operation failed")]
    Platform,
}

impl From<StateDbError> for StateStoreError {
    fn from(error: StateDbError) -> Self {
        match error {
            StateDbError::Unavailable => Self::Unavailable,
            StateDbError::Platform => Self::Platform,
        }
    }
}

/// IndexedDB-backed [`StateStore`] for one profile namespace.
pub struct IdbStateStore {
    db: IdbDatabase,
    profile_id: String,
}

impl IdbStateStore {
    /// Open (and upgrade on first use) the state database.
    ///
    /// # Errors
    ///
    /// [`StateStoreError::Unavailable`] without `indexedDB`,
    /// [`StateStoreError::Platform`] when opening fails.
    pub async fn open(profile_id: &str) -> Result<Self, StateStoreError> {
        Ok(Self {
            db: open_state_db().await?,
            profile_id: profile_id.to_owned(),
        })
    }

    fn envelope_key(&self, kind: StateKind) -> String {
        format!("{}\u{0}{}", self.profile_id, kind.as_str())
    }
}

impl StateStore for IdbStateStore {
    type Error = StateStoreError;

    async fn read(&self, kind: StateKind) -> Result<Option<ClientStateEnvelope>, Self::Error> {
        let transaction = self
            .db
            .transaction_with_str_and_mode(ENVELOPES_STORE, IdbTransactionMode::Readonly)
            .map_err(|_| StateStoreError::Platform)?;
        let store = transaction
            .object_store(ENVELOPES_STORE)
            .map_err(|_| StateStoreError::Platform)?;
        let request = store
            .get(&JsValue::from_str(&self.envelope_key(kind)))
            .map_err(|_| StateStoreError::Platform)?;
        let value = wait(&request).await?;
        if value.is_undefined() || value.is_null() {
            return Ok(None);
        }
        let json = value.as_string().ok_or(StateStoreError::Platform)?;
        serde_json::from_str(&json)
            .map(Some)
            .map_err(|_| StateStoreError::Platform)
    }

    async fn write(&mut self, envelope: ClientStateEnvelope) -> Result<(), Self::Error> {
        let stored = self.read(envelope.kind).await?;
        accept_write(stored.as_ref(), &envelope)?;
        let json = serde_json::to_string(&envelope).map_err(|_| StateStoreError::Platform)?;

        let transaction = self
            .db
            .transaction_with_str_and_mode(ENVELOPES_STORE, IdbTransactionMode::Readwrite)
            .map_err(|_| StateStoreError::Platform)?;
        let store = transaction
            .object_store(ENVELOPES_STORE)
            .map_err(|_| StateStoreError::Platform)?;
        let request = store
            .put_with_key(
                &JsValue::from_str(&json),
                &JsValue::from_str(&self.envelope_key(envelope.kind)),
            )
            .map_err(|_| StateStoreError::Platform)?;
        wait(&request).await?;
        Ok(())
    }

    async fn remove(&mut self, kind: StateKind) -> Result<(), Self::Error> {
        let transaction = self
            .db
            .transaction_with_str_and_mode(ENVELOPES_STORE, IdbTransactionMode::Readwrite)
            .map_err(|_| StateStoreError::Platform)?;
        let store = transaction
            .object_store(ENVELOPES_STORE)
            .map_err(|_| StateStoreError::Platform)?;
        let request = store
            .delete(&JsValue::from_str(&self.envelope_key(kind)))
            .map_err(|_| StateStoreError::Platform)?;
        wait(&request).await?;
        Ok(())
    }
}

/// Browser self-check of the store: seal → write → read → open → stale write → remove.
///
/// Exported for the `fscp` profile so the IndexedDB path can be exercised without a Rust test
/// runner. Returns a small JSON object; never returns key material or plaintext.
///
/// # Errors
///
/// Throws a message when IndexedDB/WebCrypto is unavailable or a step fails.
#[cfg_attr(
    feature = "bindings",
    wasm_bindgen::prelude::wasm_bindgen(js_name = stateStoreSelfCheck)
)]
pub async fn state_store_self_check() -> Result<String, wasm_bindgen::JsValue> {
    use flora_client_state::{Aead, EnvelopeHeader, open, seal};

    use super::state::{WebCryptoAead, generate_aes_gcm_key};

    const ACCOUNT: &str = "alice";
    const PROFILE: &str = "social.web.shadow.v1";

    let run = async {
        let key = generate_aes_gcm_key()
            .await
            .map_err(|_| StateStoreError::Platform)?;
        let mut store = IdbStateStore::open(PROFILE).await?;
        let nonce = [7_u8; 12];
        let envelope = seal(
            &WebCryptoAead,
            &key,
            &EnvelopeHeader {
                kind: StateKind::FscpProfile,
                revision: 1,
                key_id: "probe-dek",
                aead: Aead::Aes256Gcm,
                nonce: &nonce,
                account_id: ACCOUNT,
                profile_id: PROFILE,
            },
            b"{\"probe\":true}",
        )
        .await
        .map_err(|_| StateStoreError::Platform)?;

        store.write(envelope.clone()).await?;
        let stored = store
            .read(StateKind::FscpProfile)
            .await?
            .ok_or(StateStoreError::Platform)?;
        let plaintext = open(
            &WebCryptoAead,
            &key,
            StateKind::FscpProfile,
            &stored,
            ACCOUNT,
            PROFILE,
        )
        .await
        .map_err(|_| StateStoreError::Platform)?;

        let stale_rejected = matches!(
            store.write(envelope).await,
            Err(StateStoreError::Envelope(
                EnvelopeError::StaleRevision { .. }
            ))
        );
        store.remove(StateKind::FscpProfile).await?;
        let empty = store.read(StateKind::FscpProfile).await?.is_none();

        Ok::<_, StateStoreError>(format!(
            "{{\"revision\":{},\"plaintextMatches\":{},\"staleRejected\":{},\"removed\":{}}}",
            stored.revision,
            plaintext == b"{\"probe\":true}",
            stale_rejected,
            empty,
        ))
    };

    run.await
        .map_err(|error| wasm_bindgen::JsValue::from_str(&error.to_string()))
}

impl IdbStateStore {
    /// Load the non-extractable DEK of the shadow writer, generating and storing it on first use.
    ///
    /// One key covers every shadow kind (minimal `W2c1a` writer); per-kind DEKs arrive with the
    /// `W2c2` keyring. The handle is structured-cloned into the `keys` store, so the raw bytes never
    /// exist in JS or in Rust.
    ///
    /// # Errors
    ///
    /// [`StateStoreError::Unavailable`]/[`StateStoreError::Platform`] from IndexedDB or WebCrypto.
    pub async fn load_or_create_dek(
        &self,
        key_id: &str,
    ) -> Result<web_sys::CryptoKey, StateStoreError> {
        let slot = format!("{}\u{0}*\u{0}{}", self.profile_id, key_id);

        let transaction = self
            .db
            .transaction_with_str_and_mode(KEYS_STORE, IdbTransactionMode::Readonly)
            .map_err(|_| StateStoreError::Platform)?;
        let store = transaction
            .object_store(KEYS_STORE)
            .map_err(|_| StateStoreError::Platform)?;
        let request = store
            .get(&JsValue::from_str(&slot))
            .map_err(|_| StateStoreError::Platform)?;
        let existing = wait(&request).await?;
        if !existing.is_undefined() && !existing.is_null() {
            return existing
                .dyn_into::<web_sys::CryptoKey>()
                .map_err(|_| StateStoreError::Platform);
        }

        let key = super::state::generate_aes_gcm_key()
            .await
            .map_err(|_| StateStoreError::Platform)?;
        let transaction = self
            .db
            .transaction_with_str_and_mode(KEYS_STORE, IdbTransactionMode::Readwrite)
            .map_err(|_| StateStoreError::Platform)?;
        let store = transaction
            .object_store(KEYS_STORE)
            .map_err(|_| StateStoreError::Platform)?;
        let request = store
            .put_with_key(key.unchecked_ref(), &JsValue::from_str(&slot))
            .map_err(|_| StateStoreError::Platform)?;
        wait(&request).await?;
        Ok(key)
    }
}
/// Build the shadow import plan from the driver's JSON and return it as JSON.
///
/// Input is the same payload `applyShadowImport` takes; output is the planner's
/// `{accountId, profileId, steps[]}` (`flora_client_fscp_state/src/import.rs`). The driver needs
/// the ordered steps — kind and `migration_id` — before the write, so the non-secret import marker
/// can record the primary id without inventing a second format. This export performs no I/O.
///
/// # Errors
///
/// Throws a message when the input is not JSON or the planner rejects the account/owner; never key
/// material or plaintext.
#[cfg_attr(
    feature = "bindings",
    wasm_bindgen::prelude::wasm_bindgen(js_name = planShadowImport)
)]
pub fn plan_shadow_import_facade(input_json: &str) -> Result<String, wasm_bindgen::JsValue> {
    let value: serde_json::Value = serde_json::from_str(input_json)
        .map_err(|_| wasm_bindgen::JsValue::from_str("shadow import input is not JSON"))?;
    let plan = flora_client_fscp_state::import::plan_shadow_import_json(&value)
        .map_err(|error| wasm_bindgen::JsValue::from_str(&error.to_string()))?;
    serde_json::to_string(&plan)
        .map_err(|_| wasm_bindgen::JsValue::from_str("shadow plan is not serializable"))
}

/// Apply a shadow import from the driver's JSON and return what was written.
///
/// Input is the driver payload accepted by `plan_from_json`; output is
/// `ShadowImportApplied::to_json()` (`{written, alreadyImported}`). One non-extractable DEK per
/// profile namespace, sealed with AES-256-GCM; nonces come from `crypto.getRandomValues`.
///
/// # Errors
///
/// Throws the error message (planner, store or AEAD) — never key material or plaintext.
#[cfg_attr(
    feature = "bindings",
    wasm_bindgen::prelude::wasm_bindgen(js_name = applyShadowImport)
)]
pub async fn apply_shadow_import(input_json: String) -> Result<String, wasm_bindgen::JsValue> {
    use flora_client_fscp_state::import::plan_from_json;
    use flora_client_fscp_state::shadow::{ShadowWriteOptions, apply_shadow_import as apply};
    use flora_client_state::Aead;

    use super::state::WebCryptoAead;

    let to_js = |error: &dyn std::fmt::Display| wasm_bindgen::JsValue::from_str(&error.to_string());

    let run = async {
        let value: serde_json::Value = serde_json::from_str(&input_json)
            .map_err(|_| wasm_bindgen::JsValue::from_str("shadow import input is not JSON"))?;
        let plan = plan_from_json(&value).map_err(|error| to_js(&error))?;
        let mut store = IdbStateStore::open(&plan.profile_id)
            .await
            .map_err(|error| to_js(&error))?;
        let key = store
            .load_or_create_dek("shadow-dek")
            .await
            .map_err(|error| to_js(&error))?;

        let options = ShadowWriteOptions {
            account_id: &plan.account_id,
            profile_id: &plan.profile_id,
            key_id: "shadow-dek",
            aead: Aead::Aes256Gcm,
        };
        let crypto = web_sys::window()
            .and_then(|window| window.crypto().ok())
            .ok_or_else(|| wasm_bindgen::JsValue::from_str("WebCrypto is unavailable"))?;

        // Draw every nonce before the first write so a refused CSPRNG aborts the import instead
        // of sealing an envelope with a zero nonce. An exhausted pool yields an empty nonce,
        // which `seal` rejects before the AEAD runs (fail closed).
        let mut nonces = Vec::with_capacity(plan.steps.len());
        for _ in &plan.steps {
            let mut nonce = vec![0_u8; options.aead.nonce_len()];
            crypto
                .get_random_values_with_u8_array(&mut nonce)
                .map_err(|_| wasm_bindgen::JsValue::from_str("WebCrypto RNG unavailable"))?;
            nonces.push(nonce);
        }

        let applied = apply(&mut store, &WebCryptoAead, &key, &plan, &options, |len| {
            nonces
                .pop()
                .filter(|nonce| nonce.len() == len)
                .unwrap_or_default()
        })
        .await
        .map_err(|error| to_js(&error))?;

        Ok::<String, wasm_bindgen::JsValue>(applied.to_json().to_string())
    };

    run.await
}
