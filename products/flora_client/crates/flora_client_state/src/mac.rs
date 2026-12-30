//! Meta MAC: the integrity half of the keyring (`client_state_envelope.md` §3).
//!
//! The profile MAC key is a non-extractable HMAC key (WebCrypto) or a RustCrypto HMAC key; this
//! crate never sees it. The port takes an opaque key handle and decides nothing about the MAC
//! input — [`ClientStateKeyMeta::canonical`] is the only message that gets signed, so a field
//! cannot be silently left out of the MAC by an adapter.
//!
//! Verification is fail-closed and happens **before** any envelope read or write: a meta whose MAC
//! does not verify is a tamper event, not a cache miss.

use std::future::Future;

use crate::key_meta::{ClientStateKeyMeta, MetaError};

/// Platform MAC implementation (`Mac` in `client_state_envelope.md` §4).
///
/// `sign` returns the tag; `verify` compares it in constant time and reports `Ok(false)` instead of
/// inventing an error. The adapter owns the key handle, so no key bytes cross this boundary.
pub trait MacAdapter {
    /// Opaque MAC key handle owned by the adapter.
    type Key;

    /// Adapter error; a failed MAC operation must surface, never be swallowed.
    type Error: std::error::Error + 'static;

    /// Sign `message` under `key`.
    ///
    /// # Errors
    ///
    /// Returns the adapter's error when the platform refuses the operation.
    fn sign(
        &self,
        key: &Self::Key,
        message: &[u8],
    ) -> impl Future<Output = Result<Vec<u8>, Self::Error>>;

    /// Constant-time verification of `tag` over `message` under `key`.
    ///
    /// # Errors
    ///
    /// Returns the adapter's error when the platform refuses the operation.
    fn verify(
        &self,
        key: &Self::Key,
        message: &[u8],
        tag: &[u8],
    ) -> impl Future<Output = Result<bool, Self::Error>>;
}

/// Why a meta MAC operation failed.
#[derive(Debug, thiserror::Error)]
pub enum MetaMacError<E: std::error::Error + 'static> {
    /// The record is structurally invalid, so its MAC must not even be computed.
    #[error(transparent)]
    Meta(#[from] MetaError),
    /// The stored tag does not match the canonical record.
    #[error("key meta MAC does not match the record")]
    Mismatch,
    /// The platform MAC failed.
    #[error("key meta MAC adapter failed")]
    Adapter(#[source] E),
}

/// Sign the canonical bytes of `meta`.
///
/// # Errors
///
/// [`MetaMacError::Meta`] when [`ClientStateKeyMeta::check`] rejects the record, plus the adapter
/// error.
pub async fn sign_meta<K: MacAdapter>(
    adapter: &K,
    key: &K::Key,
    meta: &ClientStateKeyMeta,
) -> Result<Vec<u8>, MetaMacError<K::Error>> {
    meta.check()?;
    adapter
        .sign(key, &meta.canonical())
        .await
        .map_err(MetaMacError::Adapter)
}

/// Verify `tag` against the canonical bytes of `meta`.
///
/// # Errors
///
/// - [`MetaMacError::Meta`] when the record is structurally invalid (fail closed before the MAC);
/// - [`MetaMacError::Mismatch`] when the tag does not authenticate the record — tampered field,
///   cross-account or cross-profile swap;
/// - the adapter error.
pub async fn verify_meta<K: MacAdapter>(
    adapter: &K,
    key: &K::Key,
    meta: &ClientStateKeyMeta,
    tag: &[u8],
) -> Result<(), MetaMacError<K::Error>> {
    meta.check()?;
    let matches = adapter
        .verify(key, &meta.canonical(), tag)
        .await
        .map_err(MetaMacError::Adapter)?;
    if matches {
        Ok(())
    } else {
        Err(MetaMacError::Mismatch)
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

    use super::*;
    use crate::StateKind;
    use crate::key_meta::{CURRENT_META_VERSION, KeyState, WRAP_NONCE_BYTES, WrapAead};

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

    /// Deterministic FNV-style MAC: enough to detect any canonical-byte change, no crypto claim.
    struct FnvMac;

    struct TestMacKey(Vec<u8>);

    #[derive(Debug)]
    struct TestMacError;

    impl std::fmt::Display for TestMacError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("test mac failed")
        }
    }

    impl std::error::Error for TestMacError {}

    fn fnv(key: &[u8], message: &[u8]) -> Vec<u8> {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in key.iter().chain(message) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash.to_be_bytes().to_vec()
    }

    impl MacAdapter for FnvMac {
        type Key = TestMacKey;
        type Error = TestMacError;

        async fn sign(&self, key: &Self::Key, message: &[u8]) -> Result<Vec<u8>, Self::Error> {
            Ok(fnv(&key.0, message))
        }

        async fn verify(
            &self,
            key: &Self::Key,
            message: &[u8],
            tag: &[u8],
        ) -> Result<bool, Self::Error> {
            Ok(fnv(&key.0, message) == tag)
        }
    }

    fn meta() -> ClientStateKeyMeta {
        ClientStateKeyMeta {
            meta_version: CURRENT_META_VERSION,
            kind: StateKind::FscpKeyBackup,
            account_id: "account-1".to_owned(),
            profile_id: "social.web.v1".to_owned(),
            key_id: "dek-1".to_owned(),
            kek_id: "kek-1".to_owned(),
            mac_key_id: "mac-1".to_owned(),
            wrapped_dek: vec![9, 8, 7],
            wrap_nonce: vec![1; WRAP_NONCE_BYTES],
            wrap_aead: WrapAead::Aes256Gcm,
            created_at: 1,
            writes: 0,
            write_limit: 1024,
            state: KeyState::Active,
            old_key_id: None,
            new_key_id: None,
            rotation_txn_id: None,
            committed: true,
            mac: Vec::new(),
        }
    }

    fn sign(record: &ClientStateKeyMeta, key: &TestMacKey) -> Vec<u8> {
        block_on(super::sign_meta(&FnvMac, key, record)).expect("sign")
    }

    fn verify(
        record: &ClientStateKeyMeta,
        key: &TestMacKey,
        tag: &[u8],
    ) -> Result<(), MetaMacError<TestMacError>> {
        block_on(super::verify_meta(&FnvMac, key, record, tag))
    }

    #[test]
    fn a_signed_record_verifies_under_the_same_key() {
        let key = TestMacKey(b"profile-mac".to_vec());
        let tag = sign(&meta(), &key);
        verify(&meta(), &key, &tag).expect("round-trip");
    }

    #[test]
    fn another_mac_key_does_not_authenticate_the_record() {
        let tag = sign(&meta(), &TestMacKey(b"mac-key-1".to_vec()));
        assert!(matches!(
            verify(&meta(), &TestMacKey(b"mac-key-2".to_vec()), &tag),
            Err(MetaMacError::Mismatch)
        ));
    }

    #[test]
    fn every_field_tamper_is_rejected() {
        let key = TestMacKey(b"profile-mac".to_vec());
        let tag = sign(&meta(), &key);

        let mutations: [fn(&mut ClientStateKeyMeta); 12] = [
            |m| m.kind = StateKind::FscpSession,
            |m| m.account_id = "account-2".to_owned(),
            |m| m.profile_id = "social.shell.v1".to_owned(),
            |m| m.key_id = "dek-2".to_owned(),
            |m| m.kek_id = "kek-2".to_owned(),
            |m| m.mac_key_id = "mac-2".to_owned(),
            |m| m.wrapped_dek.push(0),
            |m| m.writes += 1,
            |m| m.write_limit += 1,
            |m| m.state = KeyState::Retiring,
            |m| m.rotation_txn_id = Some(1),
            |m| m.created_at += 1,
        ];

        for mutate in mutations {
            let mut tampered = meta();
            mutate(&mut tampered);
            // Keep the record structurally valid so only the MAC can reject it.
            tampered.mac.clear();
            if tampered.state == KeyState::Retiring {
                tampered.old_key_id = Some("dek-0".to_owned());
            }
            if tampered.check().is_err() {
                continue;
            }
            assert!(
                matches!(verify(&tampered, &key, &tag), Err(MetaMacError::Mismatch)),
                "a tampered field slipped past the MAC"
            );
        }
    }

    #[test]
    fn a_structurally_invalid_record_is_rejected_before_the_adapter() {
        let key = TestMacKey(b"profile-mac".to_vec());
        let mut broken = meta();
        broken.account_id.clear();
        assert!(matches!(
            verify(&broken, &key, &sign(&meta(), &key)),
            Err(MetaMacError::Meta(MetaError::EmptyField { .. }))
        ));
    }

    #[test]
    fn signing_a_broken_record_fails_closed() {
        let mut broken = meta();
        broken.wrapped_dek.clear();
        assert!(matches!(
            block_on(super::sign_meta(
                &FnvMac,
                &TestMacKey(b"k".to_vec()),
                &broken
            )),
            Err(MetaMacError::Meta(MetaError::EmptyWrappedDek))
        ));
    }
}
