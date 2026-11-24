//! WebCrypto AEAD adapter for the `fscp` profile (shadow import writer, `W2c1a`).
//!
//! `client_state_envelope.md` §4 makes the adapter the owner of the AEAD: the key never leaves
//! WebCrypto — it is a non-extractable `CryptoKey`, which is exactly what [`AeadAdapter::Key`]
//! holds. The crate-side orchestration builds the AAD and the nonce length; this module only calls
//! `crypto.subtle` and maps every platform failure into one typed error.
//!
//! AES-256-GCM is the web at-rest AEAD (`ADR-21`): nonce 12 bytes, `tagLength` 128, `additionalData`
//! is the envelope AAD. The shadow import stores one non-extractable key per kind; the key handle
//! is structured-cloneable, so a later IndexedDB store persists it without ever exporting bytes.

use flora_client_state::AeadAdapter;
use js_sys::{Array, Object, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Crypto, CryptoKey};

/// Why a WebCrypto operation did not complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WebCryptoError {
    /// No `window.crypto` / `subtle` in this context (SSR, insecure context, worker scope).
    #[error("browser WebCrypto is unavailable")]
    Unavailable,
    /// The platform rejected the call or the promise failed (authentication, parameters).
    #[error("WebCrypto operation failed")]
    Operation,
    /// The key adapter cannot perform the requested wrap AEAD (`AES-KW` cannot bind the wrap AAD).
    #[error("the WebCrypto key adapter cannot perform this wrap AEAD")]
    WrapAeadUnsupported,
}

/// AES-256-GCM adapter over `crypto.subtle`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WebCryptoAead;

impl AeadAdapter for WebCryptoAead {
    type Key = CryptoKey;
    type Error = WebCryptoError;

    async fn seal(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<Vec<u8>, Self::Error> {
        let params = aes_gcm_params(nonce, aad)?;
        let subtle = subtle()?;
        let promise = subtle
            .encrypt_with_object_and_u8_array(&params, key, plaintext)
            .map_err(|_| WebCryptoError::Operation)?;
        data_from(JsFuture::from(promise).await)
    }

    async fn open(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, Self::Error> {
        let params = aes_gcm_params(nonce, aad)?;
        let subtle = subtle()?;
        let promise = subtle
            .decrypt_with_object_and_u8_array(&params, key, ciphertext)
            .map_err(|_| WebCryptoError::Operation)?;
        data_from(JsFuture::from(promise).await)
    }
}

/// Generate a non-extractable AES-256-GCM key for one state kind.
///
/// # Errors
///
/// [`WebCryptoError::Unavailable`] without `window.crypto`, [`WebCryptoError::Operation`] when the
/// platform refuses key generation.
pub async fn generate_aes_gcm_key() -> Result<CryptoKey, WebCryptoError> {
    let crypto = crypto()?;
    let algorithm = Object::new();
    set(&algorithm, "name", &JsValue::from_str("AES-GCM"))?;
    set(&algorithm, "length", &JsValue::from_f64(256.0))?;
    let usages = Array::new();
    usages.push(&JsValue::from_str("encrypt"));
    usages.push(&JsValue::from_str("decrypt"));

    let promise = crypto
        .subtle()
        .generate_key_with_object(&algorithm, false, &usages)
        .map_err(|_| WebCryptoError::Operation)?;
    JsFuture::from(promise)
        .await
        .map_err(|_| WebCryptoError::Operation)?
        .dyn_into::<CryptoKey>()
        .map_err(|_| WebCryptoError::Operation)
}

pub(super) fn crypto() -> Result<Crypto, WebCryptoError> {
    web_sys::window()
        .and_then(|window| window.crypto().ok())
        .ok_or(WebCryptoError::Unavailable)
}

pub(super) fn subtle() -> Result<web_sys::SubtleCrypto, WebCryptoError> {
    crypto().map(|crypto| crypto.subtle())
}

fn aes_gcm_params(nonce: &[u8], aad: &[u8]) -> Result<Object, WebCryptoError> {
    let params = Object::new();
    set(&params, "name", &JsValue::from_str("AES-GCM"))?;
    set(&params, "iv", &Uint8Array::from(nonce).into())?;
    set(&params, "additionalData", &Uint8Array::from(aad).into())?;
    set(&params, "tagLength", &JsValue::from_f64(128.0))?;
    Ok(params)
}

pub(super) fn set(target: &Object, key: &str, value: &JsValue) -> Result<(), WebCryptoError> {
    js_sys::Reflect::set(target, &JsValue::from_str(key), value)
        .map(|_| ())
        .map_err(|_| WebCryptoError::Operation)
}

pub(super) fn data_from(value: Result<JsValue, JsValue>) -> Result<Vec<u8>, WebCryptoError> {
    let value = value.map_err(|_| WebCryptoError::Operation)?;
    Ok(Uint8Array::new(&value).to_vec())
}

/// Browser self-check of the adapter: generate → seal → open → wrong-AAD rejection.
///
/// Exported for the `fscp` profile so the cutover can be exercised without a Rust test runner
/// (WebCrypto needs a real browser). Returns a small JSON object; never returns key material.
///
/// # Errors
///
/// Throws a message when WebCrypto is unavailable or the round-trip fails.
#[cfg_attr(
    feature = "bindings",
    wasm_bindgen::prelude::wasm_bindgen(js_name = stateAeadSelfCheck)
)]
pub async fn state_aead_self_check() -> Result<String, wasm_bindgen::JsValue> {
    let run = async {
        let crypto = crypto()?;
        let key = generate_aes_gcm_key().await?;
        let mut nonce = [0_u8; 12];
        crypto
            .get_random_values_with_u8_array(&mut nonce)
            .map_err(|_| WebCryptoError::Operation)?;

        let adapter = WebCryptoAead;
        let aad = b"flora-client-state probe aad";
        let ciphertext = adapter.seal(&key, &nonce, aad, b"probe plaintext").await?;
        let plaintext = adapter.open(&key, &nonce, aad, &ciphertext).await?;
        let wrong_aad_rejected = adapter
            .open(&key, &nonce, b"another aad", &ciphertext)
            .await
            .is_err();

        Ok::<_, WebCryptoError>(format!(
            "{{\"plaintextMatches\":{},\"wrongAadRejected\":{},\"extractable\":{},\"nonceLen\":{}}}",
            plaintext == b"probe plaintext",
            wrong_aad_rejected,
            key.extractable(),
            nonce.len(),
        ))
    };

    run.await
        .map_err(|error| JsValue::from_str(&error.to_string()))
}
