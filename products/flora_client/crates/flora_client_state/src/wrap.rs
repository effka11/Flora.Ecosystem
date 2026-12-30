//! KEK→DEK wrapping: the wrap policy and the wrap AAD (`client_state_envelope.md` §3).
//!
//! The KEK never leaves the adapter (a non-extractable WebCrypto key or an OS keystore handle), and
//! the DEK travels as `wrapped_dek` bytes. This module owns the two rules an adapter must not
//! re-decide:
//!
//! - **wrap nonce policy** — `AES-KW` carries no nonce, `AES-256-GCM` carries exactly 12 random
//!   bytes, unique per KEK and never reused;
//! - **wrap AAD** — binds the DEK id to its KEK, kind, account and profile, so a wrapped DEK moved
//!   to another record or another origin does not unwrap.
//!
//! [Rotation](crate::keyring::rotate_kind) re-wraps the DEK under the same KEK with a fresh nonce
//! (`client_state_envelope.md` §3, «rewrap on KEK rotation uses fresh nonce»); envelope data is not
//! re-encrypted when only the KEK changes, which is why the wrap AAD never contains envelope
//! fields such as `revision`.

use std::future::Future;

use crate::StateKind;
use crate::key_meta::WrapAead;

/// Domain separator of the wrap AAD; distinct from the envelope AAD on purpose.
pub const WRAP_AAD_DOMAIN: &[u8] = b"flora.client-state.wrap.v1";

/// Platform KEK implementation.
///
/// The KEK handle is opaque to this crate; the DEK handle is opaque too, so an adapter can keep the
/// DEK non-extractable between unwrap and the next wrap.
pub trait KekAdapter {
    /// Opaque KEK handle (non-extractable `CryptoKey` on web, OS keystore handle native).
    type Kek;

    /// Opaque DEK handle.
    type Dek;

    /// Adapter error; a failed wrap must surface, never be swallowed.
    type Error: std::error::Error + 'static;

    /// Generate a fresh DEK for one kind.
    ///
    /// # Errors
    ///
    /// Returns the adapter's error when the platform refuses the operation.
    fn generate_dek(&self) -> impl Future<Output = Result<Self::Dek, Self::Error>>;

    /// Wrap `dek` under `kek` with `aad` bound.
    ///
    /// # Errors
    ///
    /// Returns the adapter's error when the platform refuses the operation.
    fn wrap(
        &self,
        kek: &Self::Kek,
        dek: &Self::Dek,
        aead: WrapAead,
        nonce: &[u8],
        aad: &[u8],
    ) -> impl Future<Output = Result<Vec<u8>, Self::Error>>;

    /// Unwrap `wrapped` under `kek` with `aad` bound.
    ///
    /// # Errors
    ///
    /// Returns the adapter's error when authentication fails (wrong KEK, wrong AAD, tampered
    /// ciphertext) or the platform refuses the operation.
    fn unwrap(
        &self,
        kek: &Self::Kek,
        wrapped: &[u8],
        aead: WrapAead,
        nonce: &[u8],
        aad: &[u8],
    ) -> impl Future<Output = Result<Self::Dek, Self::Error>>;
}

/// Identity bound by the wrap AAD.
#[derive(Debug, Clone, Copy)]
pub struct WrapContext<'a> {
    /// State kind the DEK belongs to.
    pub kind: StateKind,
    /// Account id of the record.
    pub account_id: &'a str,
    /// Origin namespace of the record.
    pub profile_id: &'a str,
    /// DEK identifier being wrapped.
    pub key_id: &'a str,
    /// KEK identifier the DEK is wrapped under.
    pub kek_id: &'a str,
}

/// The wrap AAD: domain, kind, account, profile, KEK id, DEK id, all length-prefixed.
#[must_use]
pub fn wrap_aad(context: &WrapContext<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    put(&mut out, WRAP_AAD_DOMAIN);
    put(&mut out, context.kind.as_str().as_bytes());
    put(&mut out, context.account_id.as_bytes());
    put(&mut out, context.profile_id.as_bytes());
    put(&mut out, context.kek_id.as_bytes());
    put(&mut out, context.key_id.as_bytes());
    out
}

/// Wrap `dek` under `kek_key`, enforcing the nonce policy of `aead`.
///
/// # Errors
///
/// [`WrapError::EmptyField`] for an empty identity field, [`WrapError::NonceLength`] when the nonce
/// does not match [`WrapAead::nonce_len`], plus the adapter error. A wrap failure means no envelope
/// write (`client_state_envelope.md` §3).
pub async fn wrap_dek<K: KekAdapter>(
    adapter: &K,
    kek_key: &K::Kek,
    dek: &K::Dek,
    context: &WrapContext<'_>,
    aead: WrapAead,
    nonce: &[u8],
) -> Result<Vec<u8>, WrapError<K::Error>> {
    check_context(context)?;
    check_nonce(aead, nonce)?;
    adapter
        .wrap(kek_key, dek, aead, nonce, &wrap_aad(context))
        .await
        .map_err(WrapError::Adapter)
}

/// Unwrap `wrapped` under `kek_key`, enforcing the nonce policy of `aead`.
///
/// # Errors
///
/// As [`wrap_dek`]; an authentication failure is the adapter's error (wrong KEK, wrong AAD,
/// tampered ciphertext).
pub async fn unwrap_dek<K: KekAdapter>(
    adapter: &K,
    kek_key: &K::Kek,
    wrapped: &[u8],
    context: &WrapContext<'_>,
    aead: WrapAead,
    nonce: &[u8],
) -> Result<K::Dek, WrapError<K::Error>> {
    check_context(context)?;
    check_nonce(aead, nonce)?;
    adapter
        .unwrap(kek_key, wrapped, aead, nonce, &wrap_aad(context))
        .await
        .map_err(WrapError::Adapter)
}

fn check_context<E: std::error::Error + 'static>(
    context: &WrapContext<'_>,
) -> Result<(), WrapError<E>> {
    for (field, value) in [
        ("account_id", context.account_id),
        ("profile_id", context.profile_id),
        ("key_id", context.key_id),
        ("kek_id", context.kek_id),
    ] {
        if value.is_empty() {
            return Err(WrapError::EmptyField { field });
        }
    }
    Ok(())
}

fn check_nonce<E: std::error::Error + 'static>(
    aead: WrapAead,
    nonce: &[u8],
) -> Result<(), WrapError<E>> {
    if nonce.len() != aead.nonce_len() {
        return Err(WrapError::NonceLength {
            aead: aead.as_str(),
            expected: aead.nonce_len(),
            found: nonce.len(),
        });
    }
    Ok(())
}

/// Append `len(bytes) as u32 BE` followed by `bytes` (the shared length-prefix width).
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
}

/// Why a wrap or unwrap was rejected.
#[derive(Debug, thiserror::Error)]
pub enum WrapError<E: std::error::Error + 'static> {
    /// An identity field of the wrap context is empty.
    #[error("wrap context field `{field}` is empty")]
    EmptyField {
        /// Offending field.
        field: &'static str,
    },
    /// The nonce does not match the wrap AEAD.
    #[error("wrap nonce is {found} bytes; {aead} needs {expected}")]
    NonceLength {
        /// Wire name of the wrap AEAD.
        aead: &'static str,
        /// Exact nonce length of that AEAD.
        expected: usize,
        /// Length that was supplied.
        found: usize,
    },
    /// The platform KEK operation failed.
    #[error("DEK wrap adapter failed")]
    Adapter(#[source] E),
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

    use super::*;
    use crate::key_meta::WRAP_NONCE_BYTES;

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

    /// XOR "wrapping" with an 8-byte tag over `aad || nonce || body` — reversible and
    /// AAD-sensitive, which is the only property these tests need.
    #[derive(Default)]
    struct XorKek {
        generate_count: RefCell<u32>,
        last_aad: RefCell<Vec<u8>>,
    }

    struct TestKek(Vec<u8>);

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct TestDek(Vec<u8>);

    #[derive(Debug)]
    struct TestWrapError;

    impl std::fmt::Display for TestWrapError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("wrap authentication failed")
        }
    }

    impl std::error::Error for TestWrapError {}

    fn tag(aad: &[u8], nonce: &[u8], body: &[u8]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in aad.iter().chain(nonce).chain(body) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    impl KekAdapter for XorKek {
        type Kek = TestKek;
        type Dek = TestDek;
        type Error = TestWrapError;

        async fn generate_dek(&self) -> Result<Self::Dek, Self::Error> {
            let mut count = self.generate_count.borrow_mut();
            *count += 1;
            Ok(TestDek(vec![*count as u8; 4]))
        }

        async fn wrap(
            &self,
            kek: &Self::Kek,
            dek: &Self::Dek,
            _aead: WrapAead,
            nonce: &[u8],
            aad: &[u8],
        ) -> Result<Vec<u8>, Self::Error> {
            *self.last_aad.borrow_mut() = aad.to_vec();
            let mut out: Vec<u8> = dek
                .0
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ kek.0[index % kek.0.len()])
                .collect();
            out.extend_from_slice(&tag(aad, nonce, &dek.0).to_be_bytes());
            Ok(out)
        }

        async fn unwrap(
            &self,
            kek: &Self::Kek,
            wrapped: &[u8],
            _aead: WrapAead,
            nonce: &[u8],
            aad: &[u8],
        ) -> Result<Self::Dek, Self::Error> {
            let (body, tag_bytes) =
                wrapped.split_at(wrapped.len().checked_sub(8).ok_or(TestWrapError)?);
            let dek: Vec<u8> = body
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ kek.0[index % kek.0.len()])
                .collect();
            if tag(aad, nonce, &dek).to_be_bytes() != tag_bytes {
                return Err(TestWrapError);
            }
            Ok(TestDek(dek))
        }
    }

    const ACCOUNT: &str = "account-1";
    const PROFILE: &str = "social.web.v1";

    fn context(key_id: &str) -> WrapContext<'_> {
        WrapContext {
            kind: StateKind::FscpSession,
            account_id: ACCOUNT,
            profile_id: PROFILE,
            key_id,
            kek_id: "kek-1",
        }
    }

    fn nonce() -> Vec<u8> {
        vec![0x33; WRAP_NONCE_BYTES]
    }

    fn wrap(
        adapter: &XorKek,
        kek: &TestKek,
        dek: &TestDek,
        ctx: &WrapContext<'_>,
        aead: WrapAead,
        nonce: &[u8],
    ) -> Result<Vec<u8>, WrapError<TestWrapError>> {
        block_on(super::wrap_dek(adapter, kek, dek, ctx, aead, nonce))
    }

    fn unwrap(
        adapter: &XorKek,
        kek: &TestKek,
        wrapped: &[u8],
        ctx: &WrapContext<'_>,
        aead: WrapAead,
        nonce: &[u8],
    ) -> Result<TestDek, WrapError<TestWrapError>> {
        block_on(super::unwrap_dek(adapter, kek, wrapped, ctx, aead, nonce))
    }

    #[test]
    fn a_wrapped_dek_unwraps_under_the_same_context() {
        let adapter = XorKek::default();
        let kek = TestKek(vec![0x5a, 0x11]);
        let dek = TestDek(vec![1, 2, 3, 4]);

        let wrapped = wrap(
            &adapter,
            &kek,
            &dek,
            &context("dek-1"),
            WrapAead::Aes256Gcm,
            &nonce(),
        )
        .expect("wrap");
        assert_eq!(
            *adapter.last_aad.borrow(),
            wrap_aad(&context("dek-1")),
            "the adapter wraps with exactly the wrap AAD"
        );
        let back = unwrap(
            &adapter,
            &kek,
            &wrapped,
            &context("dek-1"),
            WrapAead::Aes256Gcm,
            &nonce(),
        )
        .expect("unwrap");
        assert_eq!(back, dek);
    }

    #[test]
    fn another_context_does_not_unwrap_the_dek() {
        let adapter = XorKek::default();
        let kek = TestKek(vec![0x5a]);
        let dek = TestDek(vec![1, 2, 3, 4]);
        let wrapped = wrap(
            &adapter,
            &kek,
            &dek,
            &context("dek-1"),
            WrapAead::Aes256Gcm,
            &nonce(),
        )
        .expect("wrap");

        for other in [
            WrapContext {
                kind: StateKind::FscpProfile,
                ..context("dek-1")
            },
            WrapContext {
                account_id: "account-2",
                ..context("dek-1")
            },
            WrapContext {
                profile_id: "social.shell.v1",
                ..context("dek-1")
            },
            WrapContext {
                kek_id: "kek-2",
                ..context("dek-1")
            },
            context("dek-2"),
        ] {
            assert!(
                matches!(
                    unwrap(
                        &adapter,
                        &kek,
                        &wrapped,
                        &other,
                        WrapAead::Aes256Gcm,
                        &nonce()
                    ),
                    Err(WrapError::Adapter(_))
                ),
                "a wrapped DEK moved to another record must not unwrap"
            );
        }

        assert!(
            matches!(
                unwrap(
                    &adapter,
                    &TestKek(vec![0x99]),
                    &wrapped,
                    &context("dek-1"),
                    WrapAead::Aes256Gcm,
                    &nonce()
                ),
                Err(WrapError::Adapter(_))
            ),
            "another KEK must not unwrap"
        );
    }

    #[test]
    fn the_wrap_nonce_policy_is_enforced_before_the_adapter() {
        let adapter = XorKek::default();
        let kek = TestKek(vec![0x5a]);
        let dek = TestDek(vec![1]);
        assert!(matches!(
            wrap(
                &adapter,
                &kek,
                &dek,
                &context("dek-1"),
                WrapAead::AesKw,
                &nonce()
            ),
            Err(WrapError::NonceLength {
                aead: "aes-kw",
                expected: 0,
                found: WRAP_NONCE_BYTES
            })
        ));
        assert!(
            adapter.last_aad.borrow().is_empty(),
            "the adapter must not run for an invalid nonce"
        );

        wrap(
            &adapter,
            &kek,
            &dek,
            &context("dek-1"),
            WrapAead::AesKw,
            &[],
        )
        .expect("AES-KW carries no nonce");
    }

    #[test]
    fn an_empty_identity_is_rejected() {
        let adapter = XorKek::default();
        let empty = WrapContext {
            key_id: "",
            ..context("dek-1")
        };
        assert!(matches!(
            wrap(
                &adapter,
                &TestKek(vec![1]),
                &TestDek(vec![1]),
                &empty,
                WrapAead::AesKw,
                &[]
            ),
            Err(WrapError::EmptyField { field: "key_id" })
        ));
    }

    #[test]
    fn the_aad_is_length_prefixed_and_domain_separated() {
        let aad = wrap_aad(&context("dek-1"));
        let mut expected = Vec::new();
        expected.extend_from_slice(&26_u32.to_be_bytes());
        expected.extend_from_slice(WRAP_AAD_DOMAIN);
        expected.extend_from_slice(&12_u32.to_be_bytes());
        expected.extend_from_slice(b"fscp.session");
        expected.extend_from_slice(&9_u32.to_be_bytes());
        expected.extend_from_slice(ACCOUNT.as_bytes());
        expected.extend_from_slice(&13_u32.to_be_bytes());
        expected.extend_from_slice(PROFILE.as_bytes());
        expected.extend_from_slice(&5_u32.to_be_bytes());
        expected.extend_from_slice(b"kek-1");
        expected.extend_from_slice(&5_u32.to_be_bytes());
        expected.extend_from_slice(b"dek-1");
        assert_eq!(aad, expected);
    }
}
