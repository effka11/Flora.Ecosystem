//! WebCrypto keyring adapters and the IndexedDB key-meta store (`P3-4b`).
//!
//! `client_state_envelope.md` §3/§4 keep every key on the platform side: the KEK, the profile MAC key
//! and the DEK are `CryptoKey` handles this crate never sees as bytes. This module supplies the three
//! ports that [`flora_client_state::rotate_kind`] and [`flora_client_state::seal_for_meta`] need —
//! [`KekAdapter`], [`MacAdapter`] and [`KeyMetaStore`] — plus the record store that keeps
//! `ClientStateKeyMeta` next to the envelopes of the same namespace.
//!
//! | Port | Adapter | Platform source |
//! | --- | --- | --- |
//! | [`KekAdapter`] | [`WebCryptoKek`] | `crypto.subtle.wrapKey`/`unwrapKey`, AES-256-GCM |
//! | [`MacAdapter`] | [`WebCryptoMac`] | `crypto.subtle.sign`/`verify`, HMAC-SHA-256 |
//! | [`KeyMetaStore`] | [`IdbKeyMetaStore`] | IndexedDB store `keyMeta` |
//!
//! # Why the wrap AEAD is AES-GCM
//!
//! The wrap AAD ([`flora_client_state::wrap_aad`]) binds the DEK to its kind, account, profile, KEK
//! and key id. WebCrypto `AES-KW` has no `additionalData`, so a WebCrypto KEK that claimed to honour
//! that binding with `AES-KW` would be lying; this adapter therefore wraps with `AES-256-GCM`, where
//! `additionalData` is the AAD, and rejects `AES-KW` with
//! [`WebCryptoError::WrapAeadUnsupported`]. Native adapters may still use `AES-KW` with their own
//! binding.
//!
//! # Extractability window
//!
//! `SubtleCrypto.wrapKey` refuses a non-extractable key, so [`KekAdapter::generate_dek`] produces a
//! **transiently** extractable DEK. Two consumers exist: at creation the caller wraps it and
//! immediately unwraps the ciphertext into the handle it uses (`extractable = false`); during the
//! rotation transaction [`flora_client_state::rotate_kind`] re-encrypts that one kind's envelope with
//! the transient handle and commits the wrapped DEK, after which every read unwraps a
//! non-extractable handle. No raw key bytes exist in Rust or JavaScript, and no zeroize is claimed
//! for WebCrypto handles (`client_state_envelope.md` §5.2 documents the same residual risk for the
//! KEK rotation worker).

use flora_client_state::{
    Aead, CURRENT_META_VERSION, ClientStateKeyMeta, KekAdapter, KeyMetaStore, KeyState, MacAdapter,
    MetaMacError, RotationContext, RotationError, RotationPlan, StateKind, StateStore, WrapAead,
    WrapContext, WriteContext, open, rotate_kind, seal_for_meta, sign_meta, unwrap_dek,
    verify_meta, wrap_dek, write_policy,
};
use js_sys::{Array, Object, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Crypto, CryptoKey, IdbDatabase, IdbTransactionMode};

use super::state::{WebCryptoAead, WebCryptoError, crypto, data_from, set, subtle};
use super::state_db::{KEY_META_STORE, StateDbError, open_state_db, wait};
use super::state_store::IdbStateStore;

/// AES-256-GCM KEK adapter: the KEK wraps DEKs, never data.
#[derive(Debug, Default, Clone, Copy)]
pub struct WebCryptoKek;

impl WebCryptoKek {
    /// Generate a fresh non-extractable KEK (`wrapKey`/`unwrapKey` usages).
    ///
    /// # Errors
    ///
    /// [`WebCryptoError::Unavailable`] without `window.crypto`,
    /// [`WebCryptoError::Operation`] when the platform refuses key generation.
    pub async fn generate(&self) -> Result<CryptoKey, WebCryptoError> {
        generate_kek().await
    }
}

/// Generate a fresh non-extractable AES-256-GCM key with `wrapKey`/`unwrapKey` usages.
///
/// # Errors
///
/// As [`WebCryptoKek::generate`].
pub async fn generate_kek() -> Result<CryptoKey, WebCryptoError> {
    let algorithm = Object::new();
    set(&algorithm, "name", &JsValue::from_str("AES-GCM"))?;
    set(&algorithm, "length", &JsValue::from_f64(256.0))?;
    generate_platform_key(&algorithm, false, &["wrapKey", "unwrapKey"]).await
}

impl KekAdapter for WebCryptoKek {
    type Kek = CryptoKey;
    type Dek = CryptoKey;
    type Error = WebCryptoError;

    async fn generate_dek(&self) -> Result<Self::Dek, Self::Error> {
        let algorithm = Object::new();
        set(&algorithm, "name", &JsValue::from_str("AES-GCM"))?;
        set(&algorithm, "length", &JsValue::from_f64(256.0))?;
        // Extractable only until the caller has wrapped it; the active handle comes from
        // `KekAdapter::unwrap` with `extractable = false`.
        generate_platform_key(&algorithm, true, &["encrypt", "decrypt"]).await
    }

    async fn wrap(
        &self,
        kek: &Self::Kek,
        dek: &Self::Dek,
        aead: WrapAead,
        nonce: &[u8],
        aad: &[u8],
    ) -> Result<Vec<u8>, Self::Error> {
        let params = wrap_params(aead, nonce, aad)?;
        let promise = subtle()?
            .wrap_key_with_object("raw", dek, kek, &params)
            .map_err(|_| WebCryptoError::Operation)?;
        data_from(JsFuture::from(promise).await)
    }

    async fn unwrap(
        &self,
        kek: &Self::Kek,
        wrapped: &[u8],
        aead: WrapAead,
        nonce: &[u8],
        aad: &[u8],
    ) -> Result<Self::Dek, Self::Error> {
        let params = wrap_params(aead, nonce, aad)?;
        let key_algorithm = Object::new();
        set(&key_algorithm, "name", &JsValue::from_str("AES-GCM"))?;
        set(&key_algorithm, "length", &JsValue::from_f64(256.0))?;
        let usages = string_array(&["encrypt", "decrypt"]);

        let promise = subtle()?
            .unwrap_key_with_u8_array_and_object_and_object(
                "raw",
                wrapped,
                kek,
                &params,
                &key_algorithm,
                false,
                &usages,
            )
            .map_err(|_| WebCryptoError::Operation)?;
        JsFuture::from(promise)
            .await
            .map_err(|_| WebCryptoError::Operation)?
            .dyn_into::<CryptoKey>()
            .map_err(|_| WebCryptoError::Operation)
    }
}

/// HMAC-SHA-256 profile MAC adapter.
#[derive(Debug, Default, Clone, Copy)]
pub struct WebCryptoMac;

impl WebCryptoMac {
    /// Generate a fresh non-extractable HMAC-SHA-256 key (`sign`/`verify` usages).
    ///
    /// # Errors
    ///
    /// [`WebCryptoError::Unavailable`] without `window.crypto`,
    /// [`WebCryptoError::Operation`] when the platform refuses key generation.
    pub async fn generate_key(&self) -> Result<CryptoKey, WebCryptoError> {
        let params = hmac_params()?;
        generate_platform_key(&params, false, &["sign", "verify"]).await
    }
}

impl MacAdapter for WebCryptoMac {
    type Key = CryptoKey;
    type Error = WebCryptoError;

    async fn sign(&self, key: &Self::Key, message: &[u8]) -> Result<Vec<u8>, Self::Error> {
        let promise = subtle()?
            .sign_with_object_and_u8_array(&hmac_params()?, key, message)
            .map_err(|_| WebCryptoError::Operation)?;
        data_from(JsFuture::from(promise).await)
    }

    async fn verify(
        &self,
        key: &Self::Key,
        message: &[u8],
        tag: &[u8],
    ) -> Result<bool, Self::Error> {
        let promise = subtle()?
            .verify_with_object_and_u8_array_and_u8_array(&hmac_params()?, key, tag, message)
            .map_err(|_| WebCryptoError::Operation)?;
        JsFuture::from(promise)
            .await
            .map_err(|_| WebCryptoError::Operation)?
            .as_bool()
            .ok_or(WebCryptoError::Operation)
    }
}

/// IndexedDB [`KeyMetaStore`] for one profile namespace.
///
/// The primary key is `${profileId}\u0000${kind}`, the same shape the envelopes use, so a keyring
/// record can never be read by another namespace.
pub struct IdbKeyMetaStore {
    db: IdbDatabase,
    profile_id: String,
}

impl IdbKeyMetaStore {
    /// Open the state database of `profile_id`.
    ///
    /// # Errors
    ///
    /// [`StateDbError`] when IndexedDB is unavailable or the open fails.
    pub async fn open(profile_id: &str) -> Result<Self, StateDbError> {
        Ok(Self {
            db: open_state_db().await?,
            profile_id: profile_id.to_owned(),
        })
    }

    fn meta_key(&self, kind: StateKind) -> String {
        format!("{}\u{0}{}", self.profile_id, kind.as_str())
    }

    /// Delete the record of `kind`; an empty slot is not an error.
    ///
    /// # Errors
    ///
    /// [`KeyMetaStoreError`] when IndexedDB refuses the transaction.
    pub async fn remove(&self, kind: StateKind) -> Result<(), KeyMetaStoreError> {
        let transaction = self
            .db
            .transaction_with_str_and_mode(KEY_META_STORE, IdbTransactionMode::Readwrite)
            .map_err(|_| StateDbError::Platform)?;
        let store = transaction
            .object_store(KEY_META_STORE)
            .map_err(|_| StateDbError::Platform)?;
        let request = store
            .delete(&JsValue::from_str(&self.meta_key(kind)))
            .map_err(|_| StateDbError::Platform)?;
        wait(&request).await?;
        Ok(())
    }
}

impl KeyMetaStore for IdbKeyMetaStore {
    type Error = KeyMetaStoreError;

    async fn read(&self, kind: StateKind) -> Result<Option<ClientStateKeyMeta>, Self::Error> {
        let transaction = self
            .db
            .transaction_with_str_and_mode(KEY_META_STORE, IdbTransactionMode::Readonly)
            .map_err(|_| StateDbError::Platform)?;
        let store = transaction
            .object_store(KEY_META_STORE)
            .map_err(|_| StateDbError::Platform)?;
        let request = store
            .get(&JsValue::from_str(&self.meta_key(kind)))
            .map_err(|_| StateDbError::Platform)?;
        let value = wait(&request).await?;
        if value.is_undefined() || value.is_null() {
            return Ok(None);
        }
        let json = value.as_string().ok_or(KeyMetaStoreError::Serialization)?;
        serde_json::from_str(&json)
            .map(Some)
            .map_err(|_| KeyMetaStoreError::Serialization)
    }

    async fn write(&mut self, meta: ClientStateKeyMeta) -> Result<(), Self::Error> {
        let json = serde_json::to_string(&meta).map_err(|_| KeyMetaStoreError::Serialization)?;
        let transaction = self
            .db
            .transaction_with_str_and_mode(KEY_META_STORE, IdbTransactionMode::Readwrite)
            .map_err(|_| StateDbError::Platform)?;
        let store = transaction
            .object_store(KEY_META_STORE)
            .map_err(|_| StateDbError::Platform)?;
        let request = store
            .put_with_key(
                &JsValue::from_str(&json),
                &JsValue::from_str(&self.meta_key(meta.kind)),
            )
            .map_err(|_| StateDbError::Platform)?;
        wait(&request).await?;
        Ok(())
    }
}

/// Why a key-meta operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyMetaStoreError {
    /// IndexedDB is unavailable or the transaction failed.
    #[error(transparent)]
    Db(#[from] StateDbError),
    /// The stored value is not a key-meta record.
    #[error("stored key meta is not JSON")]
    Serialization,
}

fn wrap_params(aead: WrapAead, nonce: &[u8], aad: &[u8]) -> Result<Object, WebCryptoError> {
    match aead {
        WrapAead::Aes256Gcm => {
            let params = Object::new();
            set(&params, "name", &JsValue::from_str("AES-GCM"))?;
            set(&params, "iv", &Uint8Array::from(nonce).into())?;
            set(&params, "additionalData", &Uint8Array::from(aad).into())?;
            set(&params, "tagLength", &JsValue::from_f64(128.0))?;
            Ok(params)
        }
        // AES-KW has no `additionalData`, so the wrap AAD could not be bound (`wrap.rs`).
        WrapAead::AesKw => Err(WebCryptoError::WrapAeadUnsupported),
    }
}

fn hmac_params() -> Result<Object, WebCryptoError> {
    let hash = Object::new();
    set(&hash, "name", &JsValue::from_str("SHA-256"))?;
    let params = Object::new();
    set(&params, "name", &JsValue::from_str("HMAC"))?;
    set(&params, "hash", &hash)?;
    Ok(params)
}

async fn generate_platform_key(
    algorithm: &Object,
    extractable: bool,
    usages: &[&str],
) -> Result<CryptoKey, WebCryptoError> {
    let usages = string_array(usages);
    let promise = subtle()?
        .generate_key_with_object(algorithm, extractable, &usages)
        .map_err(|_| WebCryptoError::Operation)?;
    JsFuture::from(promise)
        .await
        .map_err(|_| WebCryptoError::Operation)?
        .dyn_into::<CryptoKey>()
        .map_err(|_| WebCryptoError::Operation)
}

fn string_array(values: &[&str]) -> Array {
    let array = Array::new();
    for value in values {
        array.push(&JsValue::from_str(value));
    }
    array
}

/// One CSPRNG draw of `len` bytes; a platform failure is an error, never a zero nonce.
fn random_bytes(crypto: &Crypto, len: usize) -> Result<Vec<u8>, WebCryptoError> {
    let mut bytes = vec![0_u8; len];
    crypto
        .get_random_values_with_u8_array(&mut bytes)
        .map_err(|_| WebCryptoError::Operation)?;
    Ok(bytes)
}

fn now_seconds() -> u64 {
    (js_sys::Date::now() / 1000.0) as u64
}

/// Browser self-check of the keyring: meta round-trip, MAC, wrap policy, tamper, rotation.
///
/// Exported for the `fscp` profile so the keyring can be exercised without a Rust test runner
/// (IndexedDB and WebCrypto need a real browser). The probe runs in the shadow namespace under a
/// fixed non-account id, removes its own records and returns a small JSON object of booleans; it
/// never returns key material or plaintext.
///
/// # Errors
///
/// Throws a message when WebCrypto/IndexedDB is unavailable or a step fails.
#[cfg_attr(
    feature = "bindings",
    wasm_bindgen::prelude::wasm_bindgen(js_name = stateKeyringSelfCheck)
)]
pub async fn state_keyring_self_check() -> Result<String, wasm_bindgen::JsValue> {
    const ACCOUNT: &str = "keyring-probe";
    const PROFILE: &str = "social.web.shadow.v1";
    const KIND: StateKind = StateKind::FscpProfile;
    const KEK_ID: &str = "probe-kek";
    const MAC_KEY_ID: &str = "probe-mac";
    const FIRST_KEY_ID: &str = "probe-dek-1";
    const NEXT_KEY_ID: &str = "probe-dek-2";

    let to_js = |error: &dyn std::fmt::Display| JsValue::from_str(&error.to_string());

    let run = async {
        let ctx = crypto().map_err(|error| to_js(&error))?;
        let kek_key = generate_kek().await.map_err(|error| to_js(&error))?;
        let mac = WebCryptoMac;
        let mac_key = mac.generate_key().await.map_err(|error| to_js(&error))?;
        let kek = WebCryptoKek;

        let mut envelopes = IdbStateStore::open(PROFILE)
            .await
            .map_err(|error| to_js(&error))?;
        let mut metas = IdbKeyMetaStore::open(PROFILE)
            .await
            .map_err(|error| to_js(&error))?;

        // A previous probe may have crashed mid-way; the probe owns its namespace only.
        envelopes
            .remove(KIND)
            .await
            .map_err(|error| to_js(&error))?;
        metas.remove(KIND).await.map_err(|error| to_js(&error))?;

        // Create the DEK: generate (transient extractable) → wrap → unwrap to the active handle.
        let wrap_nonce =
            random_bytes(&ctx, WrapAead::Aes256Gcm.nonce_len()).map_err(|error| to_js(&error))?;
        let first_context = WrapContext {
            kind: KIND,
            account_id: ACCOUNT,
            profile_id: PROFILE,
            key_id: FIRST_KEY_ID,
            kek_id: KEK_ID,
        };
        let transient = kek.generate_dek().await.map_err(|error| to_js(&error))?;
        let wrapped = wrap_dek(
            &kek,
            &kek_key,
            &transient,
            &first_context,
            WrapAead::Aes256Gcm,
            &wrap_nonce,
        )
        .await
        .map_err(|error| to_js(&error))?;
        let dek = unwrap_dek(
            &kek,
            &kek_key,
            &wrapped,
            &first_context,
            WrapAead::Aes256Gcm,
            &wrap_nonce,
        )
        .await
        .map_err(|error| to_js(&error))?;
        drop(transient);
        let active_dek_non_extractable = !dek.extractable();

        let policy = write_policy(Aead::Aes256Gcm);
        let mut meta = ClientStateKeyMeta {
            meta_version: CURRENT_META_VERSION,
            kind: KIND,
            account_id: ACCOUNT.to_owned(),
            profile_id: PROFILE.to_owned(),
            key_id: FIRST_KEY_ID.to_owned(),
            kek_id: KEK_ID.to_owned(),
            mac_key_id: MAC_KEY_ID.to_owned(),
            wrapped_dek: wrapped,
            wrap_nonce,
            wrap_aead: WrapAead::Aes256Gcm,
            created_at: now_seconds(),
            writes: 0,
            write_limit: policy.hard_limit,
            state: KeyState::Active,
            old_key_id: None,
            new_key_id: None,
            rotation_txn_id: None,
            committed: true,
            mac: Vec::new(),
        };
        meta.mac = sign_meta(&mac, &mac_key, &meta)
            .await
            .map_err(|error| to_js(&error))?;
        metas
            .write(meta.clone())
            .await
            .map_err(|error| to_js(&error))?;

        let stored = metas
            .read(KIND)
            .await
            .map_err(|error| to_js(&error))?
            .ok_or_else(|| JsValue::from_str("the keyring record disappeared"))?;
        let meta_round_trip = stored == meta;
        let meta_mac_verified = verify_meta(&mac, &mac_key, &stored, &stored.mac)
            .await
            .is_ok();

        // `seal_for_meta` draws exactly one nonce, so one upfront CSPRNG draw is exact.
        let envelope_nonce =
            random_bytes(&ctx, Aead::Aes256Gcm.nonce_len()).map_err(|error| to_js(&error))?;
        let (envelope, next_meta) = seal_for_meta(
            &WebCryptoAead,
            &dek,
            &stored,
            &WriteContext {
                envelope_aead: Aead::Aes256Gcm,
                revision: 1,
                plaintext: b"{\"probe\":true}",
                writes_enabled: true,
            },
            |_| envelope_nonce.clone(),
        )
        .await
        .map_err(|error| to_js(&error))?;

        // §3 order: the incremented meta is signed and written before the envelope.
        let mut signed = next_meta;
        signed.mac = sign_meta(&mac, &mac_key, &signed)
            .await
            .map_err(|error| to_js(&error))?;
        let writes_incremented = signed.writes == stored.writes + 1;
        metas.write(signed).await.map_err(|error| to_js(&error))?;
        envelopes
            .write(envelope.clone())
            .await
            .map_err(|error| to_js(&error))?;
        let plaintext = open(&WebCryptoAead, &dek, KIND, &envelope, ACCOUNT, PROFILE)
            .await
            .map_err(|error| to_js(&error))?;
        let plaintext_matches = plaintext == b"{\"probe\":true}";

        let cross_account_envelope_rejected =
            open(&WebCryptoAead, &dek, KIND, &envelope, "mallory", PROFILE)
                .await
                .is_err();
        let cross_profile_envelope_rejected = open(
            &WebCryptoAead,
            &dek,
            KIND,
            &envelope,
            ACCOUNT,
            "social.web.v1",
        )
        .await
        .is_err();

        let mut tampered = stored.clone();
        tampered.writes += 7;
        let meta_tamper_rejected = matches!(
            verify_meta(&mac, &mac_key, &tampered, &stored.mac).await,
            Err(MetaMacError::Mismatch)
        );

        let mut swapped = stored.clone();
        swapped.wrapped_dek[0] ^= 0x01;
        let wrapped_dek_tamper_rejected = unwrap_dek(
            &kek,
            &kek_key,
            &swapped.wrapped_dek,
            &first_context,
            WrapAead::Aes256Gcm,
            &swapped.wrap_nonce,
        )
        .await
        .is_err();

        // Rotation: a fresh DEK, the envelope at revision 2, the committed record on top.
        let rotation_nonce =
            random_bytes(&ctx, WrapAead::Aes256Gcm.nonce_len()).map_err(|error| to_js(&error))?;
        let rotated_nonce =
            random_bytes(&ctx, Aead::Aes256Gcm.nonce_len()).map_err(|error| to_js(&error))?;
        let rotation = rotate_kind(
            &RotationContext {
                aead: &WebCryptoAead,
                kek: &kek,
                mac: &mac,
                mac_key: &mac_key,
                kek_key: &kek_key,
                old_dek: &dek,
            },
            &mut envelopes,
            &mut metas,
            &RotationPlan {
                kind: KIND,
                account_id: ACCOUNT,
                profile_id: PROFILE,
                mac_key_id: MAC_KEY_ID,
                envelope_aead: Aead::Aes256Gcm,
                wrap_aead: WrapAead::Aes256Gcm,
                wrap_nonce: &rotation_nonce,
                next_key_id: NEXT_KEY_ID,
                created_at: now_seconds(),
                txn_id: 1,
                expected_key_id: FIRST_KEY_ID,
                write_limit: policy.hard_limit,
            },
            |_| rotated_nonce.clone(),
        )
        .await
        .map_err(|error| to_js(&error))?;

        let rotation_committed = rotation.meta.key_id == NEXT_KEY_ID
            && rotation.meta.state == KeyState::Active
            && rotation.meta.committed
            && rotation.meta.writes == 0;
        let rotation_rewrote_envelope = rotation.envelope_rewritten && !rotation.resumed;

        let rotated = envelopes
            .read(KIND)
            .await
            .map_err(|error| to_js(&error))?
            .ok_or_else(|| JsValue::from_str("the rotated envelope disappeared"))?;
        let old_dek_rejected = open(&WebCryptoAead, &dek, KIND, &rotated, ACCOUNT, PROFILE)
            .await
            .is_err();

        let next_context = WrapContext {
            kind: KIND,
            account_id: ACCOUNT,
            profile_id: PROFILE,
            key_id: NEXT_KEY_ID,
            kek_id: KEK_ID,
        };
        let active = unwrap_dek(
            &kek,
            &kek_key,
            &rotation.meta.wrapped_dek,
            &next_context,
            rotation.meta.wrap_aead,
            &rotation.meta.wrap_nonce,
        )
        .await
        .map_err(|error| to_js(&error))?;
        let new_dek_opens = open(&WebCryptoAead, &active, KIND, &rotated, ACCOUNT, PROFILE)
            .await
            .is_ok();
        let rotated_dek_non_extractable = !active.extractable();

        // Two tabs: a stale `expected_key_id` is refused before any key material is created.
        let stale_nonce =
            random_bytes(&ctx, WrapAead::Aes256Gcm.nonce_len()).map_err(|error| to_js(&error))?;
        let stale_envelope_nonce =
            random_bytes(&ctx, Aead::Aes256Gcm.nonce_len()).map_err(|error| to_js(&error))?;
        let stale = rotate_kind(
            &RotationContext {
                aead: &WebCryptoAead,
                kek: &kek,
                mac: &mac,
                mac_key: &mac_key,
                kek_key: &kek_key,
                old_dek: &dek,
            },
            &mut envelopes,
            &mut metas,
            &RotationPlan {
                kind: KIND,
                account_id: ACCOUNT,
                profile_id: PROFILE,
                mac_key_id: MAC_KEY_ID,
                envelope_aead: Aead::Aes256Gcm,
                wrap_aead: WrapAead::Aes256Gcm,
                wrap_nonce: &stale_nonce,
                next_key_id: "probe-dek-3",
                created_at: now_seconds(),
                txn_id: 2,
                expected_key_id: FIRST_KEY_ID,
                write_limit: policy.hard_limit,
            },
            |_| stale_envelope_nonce.clone(),
        )
        .await;
        let stale_tab_rejected = matches!(stale, Err(RotationError::StaleMeta));

        let cross_account_nonce =
            random_bytes(&ctx, WrapAead::Aes256Gcm.nonce_len()).map_err(|error| to_js(&error))?;
        let cross_account_envelope_nonce =
            random_bytes(&ctx, Aead::Aes256Gcm.nonce_len()).map_err(|error| to_js(&error))?;
        let cross_account_meta = rotate_kind(
            &RotationContext {
                aead: &WebCryptoAead,
                kek: &kek,
                mac: &mac,
                mac_key: &mac_key,
                kek_key: &kek_key,
                old_dek: &dek,
            },
            &mut envelopes,
            &mut metas,
            &RotationPlan {
                kind: KIND,
                account_id: "mallory",
                profile_id: PROFILE,
                mac_key_id: MAC_KEY_ID,
                envelope_aead: Aead::Aes256Gcm,
                wrap_aead: WrapAead::Aes256Gcm,
                wrap_nonce: &cross_account_nonce,
                next_key_id: "probe-dek-4",
                created_at: now_seconds(),
                txn_id: 2,
                expected_key_id: NEXT_KEY_ID,
                write_limit: policy.hard_limit,
            },
            |_| cross_account_envelope_nonce.clone(),
        )
        .await;
        let cross_account_meta_rejected =
            matches!(cross_account_meta, Err(RotationError::IdentityMismatch));

        envelopes
            .remove(KIND)
            .await
            .map_err(|error| to_js(&error))?;
        metas.remove(KIND).await.map_err(|error| to_js(&error))?;
        let removed = envelopes
            .read(KIND)
            .await
            .map_err(|error| to_js(&error))?
            .is_none()
            && metas
                .read(KIND)
                .await
                .map_err(|error| to_js(&error))?
                .is_none();

        Ok::<_, JsValue>(
            serde_json::json!({
                "activeDekNonExtractable": active_dek_non_extractable,
                "rotatedDekNonExtractable": rotated_dek_non_extractable,
                "metaRoundTrip": meta_round_trip,
                "metaMacVerified": meta_mac_verified,
                "metaTamperRejected": meta_tamper_rejected,
                "wrappedDekTamperRejected": wrapped_dek_tamper_rejected,
                "writesIncremented": writes_incremented,
                "plaintextMatches": plaintext_matches,
                "envelopeRevision": envelope.revision,
                "rotatedRevision": rotated.revision,
                "crossAccountEnvelopeRejected": cross_account_envelope_rejected,
                "crossProfileEnvelopeRejected": cross_profile_envelope_rejected,
                "crossAccountMetaRejected": cross_account_meta_rejected,
                "oldDekRejected": old_dek_rejected,
                "newDekOpens": new_dek_opens,
                "rotationCommitted": rotation_committed,
                "rotationRewroteEnvelope": rotation_rewrote_envelope,
                "staleTabRejected": stale_tab_rejected,
                "removed": removed,
            })
            .to_string(),
        )
    };

    run.await
}
