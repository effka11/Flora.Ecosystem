//! Seal/open orchestration: the envelope header, the golden AAD and the platform AEAD port.
//!
//! The AEAD operation is the adapter's job (`client-state-envelope.md` §4): WebCrypto with a
//! non-extractable `CryptoKey` on web, RustCrypto on native. The adapter owns the key handle —
//! [`AeadAdapter::Key`] — so this crate never sees key bytes, which is what makes the "raw-key
//! export is forbidden in the web build" rule structural rather than a review note.
//!
//! What lives here is everything an adapter must not re-decide: the header of a fresh envelope, the
//! length-prefixed AAD, the nonce/version checks and the slot check on read.

use std::future::Future;

use crate::StateKind;
use crate::envelope::{Aead, CURRENT_ENVELOPE_VERSION, ClientStateEnvelope, EnvelopeError};

/// Platform AEAD implementation (`Aead` in `client-state-envelope.md` §4).
///
/// The key is an opaque adapter handle (a `CryptoKey` on web, a RustCrypto key on native); the
/// crate passes it back unchanged. `nonce` is always [`Aead::nonce_len`] bytes and `aad` is the
/// golden AAD built by [`ClientStateEnvelope::aad`], so an adapter never assembles either.
/// The operations are async because WebCrypto is promise-only (`crypto.subtle.*`); a native
/// adapter wraps its synchronous RustCrypto call in an `async` block.
pub trait AeadAdapter {
    /// Opaque key handle owned by the adapter.
    type Key;

    /// Adapter error; a failed AEAD operation must surface, never be swallowed.
    type Error: std::error::Error + 'static;

    /// Encrypt `plaintext` under `key`/`nonce` with `aad` bound.
    ///
    /// # Errors
    ///
    /// Returns the adapter's error when the platform refuses the operation.
    fn seal(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        plaintext: &[u8],
    ) -> impl Future<Output = Result<Vec<u8>, Self::Error>>;

    /// Decrypt `ciphertext` under `key`/`nonce` with `aad` bound.
    ///
    /// # Errors
    ///
    /// Returns the adapter's error when authentication fails (wrong key, wrong AAD, tampered
    /// ciphertext) or the platform refuses the operation.
    fn open(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        ciphertext: &[u8],
    ) -> impl Future<Output = Result<Vec<u8>, Self::Error>>;
}

/// Header of an envelope about to be written.
///
/// `version` is fixed to [`CURRENT_ENVELOPE_VERSION`]; the identity fields are the storage
/// namespace, not part of the stored envelope.
#[derive(Debug, Clone, Copy)]
pub struct EnvelopeHeader<'a> {
    /// State kind the payload belongs to.
    pub kind: StateKind,
    /// Monotonic revision the writer claims.
    pub revision: u64,
    /// DEK identifier.
    pub key_id: &'a str,
    /// AEAD of the payload.
    pub aead: Aead,
    /// CSPRNG nonce.
    pub nonce: &'a [u8],
    /// Normalized account id (storage namespace).
    pub account_id: &'a str,
    /// Origin namespace (storage namespace).
    pub profile_id: &'a str,
}

/// Seal `plaintext` into a fresh envelope.
///
/// # Errors
///
/// [`StateError::Envelope`] with [`EnvelopeError::NonceLength`] when the nonce does not match the
/// AEAD, plus [`StateError::Adapter`] from the platform AEAD.
pub async fn seal<K: AeadAdapter>(
    adapter: &K,
    key: &K::Key,
    header: &EnvelopeHeader<'_>,
    plaintext: &[u8],
) -> Result<ClientStateEnvelope, StateError<K::Error>> {
    let empty = ClientStateEnvelope::sealed(
        CURRENT_ENVELOPE_VERSION,
        header.kind,
        header.revision,
        header.key_id.to_owned(),
        header.aead,
        header.nonce.to_vec(),
        Vec::new(),
    )?;
    let aad = empty.aad(header.account_id, header.profile_id);
    let ciphertext = adapter
        .seal(key, header.nonce, &aad, plaintext)
        .await
        .map_err(StateError::Adapter)?;
    Ok(ClientStateEnvelope {
        ciphertext,
        ..empty
    })
}

/// Open `envelope` read from the `slot` of one storage namespace.
///
/// # Errors
///
/// - [`StateError::Envelope`] with [`EnvelopeError::UnsupportedVersion`] for an unknown format
///   (fail closed, never reset), [`EnvelopeError::NonceLength`] for a corrupted header, or
///   [`EnvelopeError::KindMismatch`] when the envelope is read from another kind's slot;
/// - [`StateError::Adapter`] when authentication fails (wrong key, cross-account or cross-origin
///   swap, tampered ciphertext).
pub async fn open<K: AeadAdapter>(
    adapter: &K,
    key: &K::Key,
    slot: StateKind,
    envelope: &ClientStateEnvelope,
    account_id: &str,
    profile_id: &str,
) -> Result<Vec<u8>, StateError<K::Error>> {
    envelope.check_version()?;
    if envelope.kind != slot {
        return Err(EnvelopeError::KindMismatch {
            slot: slot.as_str(),
            envelope: envelope.kind.as_str(),
        }
        .into());
    }
    if envelope.nonce.len() != envelope.aead.nonce_len() {
        return Err(EnvelopeError::NonceLength {
            aead: envelope.aead.as_str(),
            expected: envelope.aead.nonce_len(),
            found: envelope.nonce.len(),
        }
        .into());
    }
    let aad = envelope.aad(account_id, profile_id);
    adapter
        .open(key, &envelope.nonce, &aad, &envelope.ciphertext)
        .await
        .map_err(StateError::Adapter)
}

/// Why a seal/open operation failed.
#[derive(Debug, thiserror::Error)]
pub enum StateError<E: std::error::Error + 'static> {
    /// The envelope format rejected the operation before the AEAD ran.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// The platform AEAD failed.
    #[error("state AEAD failed")]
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

    struct ThreadWaker(Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    /// The crate is async-only through the port; this is the same hand-written executor the
    /// other client crates use (no async runtime).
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

    /// Test-local wrappers that drive the async orchestration on the hand-written executor, so the
    /// cases below read like the sync calls they replaced.
    fn seal(
        adapter: &XorAead,
        key: &TestKey,
        header: &EnvelopeHeader<'_>,
        plaintext: &[u8],
    ) -> Result<ClientStateEnvelope, StateError<TestAeadError>> {
        block_on(super::seal(adapter, key, header, plaintext))
    }

    fn open(
        adapter: &XorAead,
        key: &TestKey,
        slot: StateKind,
        envelope: &ClientStateEnvelope,
        account_id: &str,
        profile_id: &str,
    ) -> Result<Vec<u8>, StateError<TestAeadError>> {
        block_on(super::open(
            adapter, key, slot, envelope, account_id, profile_id,
        ))
    }

    /// Deterministic reversible AEAD for the orchestration tests: XOR with the key, then an
    /// 8-byte FNV-style tag over `aad || nonce || ciphertext` appended to the output.
    struct XorAead {
        last_aad: RefCell<Vec<u8>>,
    }

    impl XorAead {
        fn new() -> Self {
            Self {
                last_aad: RefCell::new(Vec::new()),
            }
        }
    }

    struct TestKey(Vec<u8>);

    #[derive(Debug)]
    struct TestAeadError;

    impl std::fmt::Display for TestAeadError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("aead authentication failed")
        }
    }

    impl std::error::Error for TestAeadError {}

    fn tag(aad: &[u8], nonce: &[u8], body: &[u8]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in aad.iter().chain(nonce).chain(body) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    impl AeadAdapter for XorAead {
        type Key = TestKey;
        type Error = TestAeadError;

        async fn seal(
            &self,
            key: &Self::Key,
            nonce: &[u8],
            aad: &[u8],
            plaintext: &[u8],
        ) -> Result<Vec<u8>, Self::Error> {
            *self.last_aad.borrow_mut() = aad.to_vec();
            let mut out: Vec<u8> = plaintext
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ key.0[index % key.0.len()])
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
            *self.last_aad.borrow_mut() = aad.to_vec();
            let (body, tag_bytes) =
                ciphertext.split_at(ciphertext.len().checked_sub(8).ok_or(TestAeadError)?);
            let plaintext: Vec<u8> = body
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ key.0[index % key.0.len()])
                .collect();
            if tag(aad, nonce, &plaintext).to_be_bytes() != tag_bytes {
                return Err(TestAeadError);
            }
            Ok(plaintext)
        }
    }

    const ACCOUNT: &str = "alice";
    const PROFILE: &str = "social.web.shadow.v1";

    fn header(nonce: &[u8]) -> EnvelopeHeader<'_> {
        EnvelopeHeader {
            kind: StateKind::FscpProfile,
            revision: 1,
            key_id: "dek-1",
            aead: Aead::XChaCha20Poly1305,
            nonce,
            account_id: ACCOUNT,
            profile_id: PROFILE,
        }
    }

    #[test]
    fn seal_builds_the_header_and_open_round_trips() {
        let adapter = XorAead::new();
        let key = TestKey(vec![0x5a, 0x11, 0x03]);
        let nonce = [0x42_u8; 24];

        let envelope = seal(&adapter, &key, &header(&nonce), b"{\"k\":1}").expect("seal");

        assert_eq!(envelope.version, CURRENT_ENVELOPE_VERSION);
        assert_eq!(envelope.kind, StateKind::FscpProfile);
        assert_eq!(envelope.revision, 1);
        assert_eq!(envelope.key_id, "dek-1");
        assert_eq!(envelope.aead, Aead::XChaCha20Poly1305);
        assert_eq!(envelope.nonce, nonce);
        assert_ne!(envelope.ciphertext, b"{\"k\":1}");
        assert_eq!(
            *adapter.last_aad.borrow(),
            envelope.aad(ACCOUNT, PROFILE),
            "the adapter seals exactly the golden AAD"
        );

        let plaintext = open(
            &adapter,
            &key,
            StateKind::FscpProfile,
            &envelope,
            ACCOUNT,
            PROFILE,
        )
        .expect("open");
        assert_eq!(plaintext, b"{\"k\":1}");
    }

    #[test]
    fn another_account_or_namespace_does_not_authenticate() {
        let adapter = XorAead::new();
        let key = TestKey(vec![0x5a]);
        let nonce = [0x01_u8; 24];
        let envelope = seal(&adapter, &key, &header(&nonce), b"payload").expect("seal");

        assert!(
            open(
                &adapter,
                &key,
                StateKind::FscpProfile,
                &envelope,
                "bob",
                PROFILE
            )
            .is_err(),
            "cross-account read must fail"
        );
        assert!(
            open(
                &adapter,
                &key,
                StateKind::FscpProfile,
                &envelope,
                ACCOUNT,
                "social.shell.v1"
            )
            .is_err(),
            "cross-origin read must fail"
        );
    }

    #[test]
    fn a_tampered_ciphertext_or_header_is_rejected() {
        let adapter = XorAead::new();
        let key = TestKey(vec![0x5a]);
        let nonce = [0x02_u8; 24];
        let envelope = seal(&adapter, &key, &header(&nonce), b"payload").expect("seal");

        let mut tampered = envelope.clone();
        tampered.ciphertext[0] ^= 0xff;
        assert!(
            open(
                &adapter,
                &key,
                StateKind::FscpProfile,
                &tampered,
                ACCOUNT,
                PROFILE
            )
            .is_err()
        );

        let mut bumped = envelope;
        bumped.revision += 1;
        assert!(
            open(
                &adapter,
                &key,
                StateKind::FscpProfile,
                &bumped,
                ACCOUNT,
                PROFILE
            )
            .is_err(),
            "the revision is authenticated"
        );
    }

    #[test]
    fn a_wrong_slot_is_rejected_before_the_aead() {
        let adapter = XorAead::new();
        let key = TestKey(vec![0x5a]);
        let nonce = [0x03_u8; 24];
        let envelope = seal(&adapter, &key, &header(&nonce), b"payload").expect("seal");

        match open(
            &adapter,
            &key,
            StateKind::FscpSession,
            &envelope,
            ACCOUNT,
            PROFILE,
        ) {
            Err(StateError::Envelope(EnvelopeError::KindMismatch { slot, envelope })) => {
                assert_eq!(slot, "fscp.session");
                assert_eq!(envelope, "fscp.profile");
            }
            other => panic!("expected a kind mismatch, got {other:?}"),
        }
    }

    #[test]
    fn a_nonce_of_the_wrong_length_never_reaches_the_adapter() {
        let adapter = XorAead::new();
        let key = TestKey(vec![0x5a]);
        let short = [0x04_u8; 12];

        match seal(&adapter, &key, &header(&short), b"payload") {
            Err(StateError::Envelope(EnvelopeError::NonceLength {
                aead: "xchacha20-poly1305",
                expected: 24,
                found: 12,
            })) => {}
            other => panic!("expected a nonce length error, got {other:?}"),
        }
        assert!(
            adapter.last_aad.borrow().is_empty(),
            "the AEAD must not run for an invalid header"
        );
    }

    #[test]
    fn a_future_format_version_fails_closed_on_read() {
        let adapter = XorAead::new();
        let key = TestKey(vec![0x5a]);
        let nonce = [0x05_u8; 24];
        let mut envelope = seal(&adapter, &key, &header(&nonce), b"payload").expect("seal");
        envelope.version = CURRENT_ENVELOPE_VERSION + 1;

        match open(
            &adapter,
            &key,
            StateKind::FscpProfile,
            &envelope,
            ACCOUNT,
            PROFILE,
        ) {
            Err(StateError::Envelope(EnvelopeError::UnsupportedVersion { .. })) => {}
            other => panic!("expected a version error, got {other:?}"),
        }
    }
}
