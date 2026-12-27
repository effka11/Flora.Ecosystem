//! Deterministic tests for [`apply_shadow_import`] (`src/shadow.rs`).
//!
//! The store and the AEAD are fakes: an in-memory `StateStore` that enforces the write rule and a
//! reversible XOR AEAD with a tag over `aad || nonce || plaintext`, so a wrong AAD fails exactly
//! like a real one. `block_on` is the hand-written executor used across the client crates.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp_state::import::{
    ShadowImportError, ShadowImportInput, ShadowKeyBackupSource, plan_shadow_import,
};
use flora_client_fscp_state::shadow::{
    ShadowImportApplyError, ShadowWriteOptions, apply_shadow_import,
};
use flora_client_state::{
    Aead, AeadAdapter, ClientStateEnvelope, EnvelopeError, EnvelopeHeader, StateKind, StateStore,
    accept_write, seal,
};
use fscp_client::{
    ConversationKeyBackup, FscpAead, FscpProfileRecord, KdfParams, KeyBackupPayload,
    KeyBackupPlaintext, KeyEpochBackupEntry, KeyEpochStatus,
};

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

struct XorAead;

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

#[derive(Debug)]
enum StoreError {
    Envelope(EnvelopeError),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Envelope(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<EnvelopeError> for StoreError {
    fn from(error: EnvelopeError) -> Self {
        Self::Envelope(error)
    }
}

#[derive(Default)]
struct MemoryStore {
    slots: RefCell<HashMap<StateKind, ClientStateEnvelope>>,
    writes: Cell<usize>,
}

impl StateStore for MemoryStore {
    type Error = StoreError;

    async fn read(&self, kind: StateKind) -> Result<Option<ClientStateEnvelope>, Self::Error> {
        Ok(self.slots.borrow().get(&kind).cloned())
    }

    async fn write(&mut self, envelope: ClientStateEnvelope) -> Result<(), Self::Error> {
        let stored = self.slots.borrow().get(&envelope.kind).cloned();
        accept_write(stored.as_ref(), &envelope)?;
        self.slots.borrow_mut().insert(envelope.kind, envelope);
        self.writes.set(self.writes.get() + 1);
        Ok(())
    }

    async fn remove(&mut self, kind: StateKind) -> Result<(), Self::Error> {
        self.slots.borrow_mut().remove(&kind);
        Ok(())
    }
}

fn profile_record(agreement: &str) -> FscpProfileRecord {
    FscpProfileRecord {
        agreement_private_b64: agreement.to_owned(),
        signing_private_b64: "signing-private".to_owned(),
        device_uuid_from_server: Some("device-1".to_owned()),
        device_agreement_private_b64: None,
        device_signing_private_b64: None,
        pending_device_epoch: None,
    }
}

fn backup_parts() -> (KeyBackupPayload, KeyBackupPlaintext) {
    let payload = KeyBackupPayload {
        version: 1,
        backup_revision: 4,
        backup_key_id: "backup-key-4".to_owned(),
        user_uuid: "alice".to_owned(),
        primary_key_epoch_id: "epoch-1".to_owned(),
        epoch_set_revision: 2,
        epoch_set_hash_base64_url: "epoch-hash".to_owned(),
        kdf: KdfParams {
            name: "argon2id13".to_owned(),
            memory_kib: 65_536,
            iterations: 3,
            parallelism: 1,
            salt_base64_url: "salt".to_owned(),
        },
        aead: FscpAead {
            name: "xchacha20-poly1305".to_owned(),
            nonce_base64_url: "nonce".to_owned(),
        },
        ciphertext_base64_url: "CIPHERTEXT".to_owned(),
    };
    let plaintext = KeyBackupPlaintext {
        primary_key_epoch_id: "epoch-1".to_owned(),
        key_epochs: vec![KeyEpochBackupEntry {
            key_epoch_id: "epoch-1".to_owned(),
            status: KeyEpochStatus::Active,
            root_key_base64_url: "root".to_owned(),
            epoch_account_identity_private_key_base64_url: "priv".to_owned(),
            epoch_account_identity_public_key_base64_url: "pub".to_owned(),
            conversation_key_backups: vec![ConversationKeyBackup {
                conversation_uuid: "conv-1".to_owned(),
                conversation_key_base64_url: "key-1".to_owned(),
                ratchet_state_base64_url: "state-1".to_owned(),
            }],
        }],
    };
    (payload, plaintext)
}

fn fixture(account: &str) -> flora_client_fscp_state::import::ShadowImportPlan {
    let record = profile_record("agreement-private");
    let (payload, plaintext) = backup_parts();
    plan_shadow_import(&ShadowImportInput {
        account_id: account,
        profile_id: "social.web.shadow.v1",
        legacy_owner: None,
        profile: Some(&record),
        key_backup: Some(ShadowKeyBackupSource {
            payload: &payload,
            plaintext: &plaintext,
        }),
    })
    .expect("plan")
}

fn options<'a>(account: &'a str) -> ShadowWriteOptions<'a> {
    ShadowWriteOptions {
        account_id: account,
        profile_id: "social.web.shadow.v1",
        key_id: "shadow-dek",
        aead: Aead::XChaCha20Poly1305,
    }
}

#[test]
fn the_first_run_writes_every_kind_at_revision_one() {
    let plan = fixture("alice");
    let mut store = MemoryStore::default();
    let key = TestKey(vec![0x21]);
    let mut nonces = 0_usize;

    let applied = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| {
            nonces += 1;
            vec![nonces as u8; len]
        },
    ))
    .expect("first run");

    assert_eq!(
        applied.written,
        [
            StateKind::FscpProfile,
            StateKind::FscpKeyBackup,
            StateKind::FscpSession
        ]
    );
    assert!(applied.already_imported.is_empty());
    assert_eq!(store.writes.get(), 3);
    for kind in [
        StateKind::FscpProfile,
        StateKind::FscpKeyBackup,
        StateKind::FscpSession,
    ] {
        let envelope = store.slots.borrow().get(&kind).cloned().expect("stored");
        assert_eq!(envelope.revision, 1);
        assert_eq!(envelope.key_id, "shadow-dek");
        assert_eq!(envelope.nonce.len(), 24);
    }
}

#[test]
fn a_second_run_is_a_no_op_and_draws_no_nonce() {
    let plan = fixture("alice");
    let mut store = MemoryStore::default();
    let key = TestKey(vec![0x21]);
    let mut nonces = 0_usize;

    block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| {
            nonces += 1;
            vec![nonces as u8; len]
        },
    ))
    .expect("first run");
    let writes_after_first = store.writes.get();

    let applied = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| {
            nonces += 1;
            vec![nonces as u8; len]
        },
    ))
    .expect("second run");

    assert_eq!(
        applied.already_imported,
        [
            StateKind::FscpProfile,
            StateKind::FscpKeyBackup,
            StateKind::FscpSession
        ]
    );
    assert!(applied.written.is_empty());
    assert_eq!(store.writes.get(), writes_after_first, "nothing rewritten");
    assert_eq!(nonces, 3, "only the first run draws nonces");
}

#[test]
fn another_account_cannot_read_or_replace_the_shadow_state() {
    let plan = fixture("alice");
    let mut store = MemoryStore::default();
    let key = TestKey(vec![0x21]);

    block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| vec![0x31; len],
    ))
    .expect("alice import");

    let outcome = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("bob"),
        |len| vec![0x32; len],
    ));

    assert!(
        matches!(
            outcome,
            Err(ShadowImportApplyError::Import(
                ShadowImportError::ForeignOwner
            ))
        ),
        "a plan of another account is refused before any envelope is opened"
    );
    assert_eq!(store.writes.get(), 3, "nothing was overwritten");
}

#[test]
fn a_foreign_stored_profile_aborts_the_run() {
    let plan = fixture("alice");
    let mut store = MemoryStore::default();
    let key = TestKey(vec![0x21]);

    // Another import already wrote the profile slot with a different record: the content-addressed
    // id differs, so the run must fail closed instead of overwriting it.
    let other = profile_record("another-agreement");
    let plaintext = serde_json::to_vec(&other).expect("json");
    let envelope = block_on(seal(
        &XorAead,
        &key,
        &EnvelopeHeader {
            kind: StateKind::FscpProfile,
            revision: 1,
            key_id: "shadow-dek",
            aead: Aead::XChaCha20Poly1305,
            nonce: &[0x77; 24],
            account_id: "alice",
            profile_id: "social.web.shadow.v1",
        },
        &plaintext,
    ))
    .expect("seed envelope");
    store
        .slots
        .borrow_mut()
        .insert(StateKind::FscpProfile, envelope);

    let outcome = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| vec![0x41; len],
    ));

    assert!(
        matches!(
            outcome,
            Err(ShadowImportApplyError::Import(
                ShadowImportError::ForeignSource { .. }
            ))
        ),
        "another source must not be overwritten"
    );
    assert_eq!(store.writes.get(), 0, "the run wrote nothing");
}

#[test]
fn a_torn_run_is_completed_by_the_next_one() {
    let plan = fixture("alice");
    let record = profile_record("agreement-private");
    let profile_only = plan_shadow_import(&ShadowImportInput {
        account_id: "alice",
        profile_id: "social.web.shadow.v1",
        legacy_owner: None,
        profile: Some(&record),
        key_backup: None,
    })
    .expect("profile-only plan");

    let mut store = MemoryStore::default();
    let key = TestKey(vec![0x21]);
    let mut nonces = 0_usize;

    let first = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &profile_only,
        &options("alice"),
        |len| {
            nonces += 1;
            vec![nonces as u8; len]
        },
    ))
    .expect("profile step");
    assert_eq!(first.written, [StateKind::FscpProfile]);

    // The run died between kinds (crash, tab close, quota); the next one completes it.
    let second = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| {
            nonces += 1;
            vec![nonces as u8; len]
        },
    ))
    .expect("resumed run");

    assert_eq!(second.already_imported, [StateKind::FscpProfile]);
    assert_eq!(
        second.written,
        [StateKind::FscpKeyBackup, StateKind::FscpSession]
    );
    let profile = store
        .slots
        .borrow()
        .get(&StateKind::FscpProfile)
        .cloned()
        .expect("profile");
    assert_eq!(profile.revision, 1, "the completed kind keeps its revision");
}

#[test]
fn without_a_decrypted_backup_only_the_profile_is_written() {
    // `key-backup-kdf-failed` / `key-backup-malformed`: the driver passes no backup, so no
    // `fscp.keyBackup` and no `fscp.session` (the session derives from the backup plaintext).
    let record = profile_record("agreement-private");
    let plan = plan_shadow_import(&ShadowImportInput {
        account_id: "alice",
        profile_id: "social.web.shadow.v1",
        legacy_owner: None,
        profile: Some(&record),
        key_backup: None,
    })
    .expect("plan");

    let mut store = MemoryStore::default();
    block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &TestKey(vec![0x21]),
        &plan,
        &options("alice"),
        |len| vec![0x51; len],
    ))
    .expect("import");

    assert_eq!(store.writes.get(), 1);
    assert!(
        store
            .slots
            .borrow()
            .get(&StateKind::FscpKeyBackup)
            .is_none()
    );
    assert!(store.slots.borrow().get(&StateKind::FscpSession).is_none());
}

#[test]
fn an_unknown_newer_envelope_is_not_overwritten() {
    let plan = fixture("alice");
    let mut store = MemoryStore::default();
    let key = TestKey(vec![0x21]);

    let mut future = block_on(seal(
        &XorAead,
        &key,
        &EnvelopeHeader {
            kind: StateKind::FscpProfile,
            revision: 1,
            key_id: "shadow-dek",
            aead: Aead::XChaCha20Poly1305,
            nonce: &[0x77; 24],
            account_id: "alice",
            profile_id: "social.web.shadow.v1",
        },
        b"{\"written\":\"by a newer build\"}",
    ))
    .expect("seed envelope");
    future.version = flora_client_state::CURRENT_ENVELOPE_VERSION + 1;
    store
        .slots
        .borrow_mut()
        .insert(StateKind::FscpProfile, future.clone());

    let outcome = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| vec![0x61; len],
    ));

    assert!(
        matches!(
            outcome,
            Err(ShadowImportApplyError::State(
                flora_client_state::StateError::Envelope(EnvelopeError::UnsupportedVersion { .. })
            ))
        ),
        "a newer format must fail closed, not be reset"
    );
    assert_eq!(store.writes.get(), 0, "the newer record is untouched");
    assert_eq!(
        store
            .slots
            .borrow()
            .get(&StateKind::FscpProfile)
            .cloned()
            .expect("kept")
            .version,
        flora_client_state::CURRENT_ENVELOPE_VERSION + 1
    );
}

#[test]
fn a_plan_for_another_profile_is_refused() {
    let mut plan = fixture("alice");
    plan.profile_id = "social.web.other.v1".to_owned();
    let mut store = MemoryStore::default();
    let key = TestKey(vec![0x21]);
    let outcome = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| vec![0x31; len],
    ));
    assert!(matches!(
        outcome,
        Err(ShadowImportApplyError::Import(
            ShadowImportError::ProfileMismatch
        ))
    ));
    assert_eq!(store.writes.get(), 0);
}

#[test]
fn a_plan_step_with_a_mismatched_revision_or_kind_is_refused() {
    let mut store = MemoryStore::default();
    let key = TestKey(vec![0x21]);

    let mut plan = fixture("alice");
    plan.steps[0].revision = 2;
    let outcome = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| vec![0x31; len],
    ));
    assert!(matches!(
        outcome,
        Err(ShadowImportApplyError::Import(
            ShadowImportError::InvalidPlan
        ))
    ));
    assert_eq!(store.writes.get(), 0);

    let mut plan = fixture("alice");
    plan.steps[0].kind = StateKind::FscpSession;
    let outcome = block_on(apply_shadow_import(
        &mut store,
        &XorAead,
        &key,
        &plan,
        &options("alice"),
        |len| vec![0x32; len],
    ));
    assert!(matches!(
        outcome,
        Err(ShadowImportApplyError::Import(
            ShadowImportError::InvalidPlan
        ))
    ));
    assert_eq!(store.writes.get(), 0);
}

#[test]
fn the_planner_rejects_a_foreign_backup_and_mismatched_epochs() {
    let record = profile_record("agreement-private");
    let (mut payload, plaintext) = backup_parts();
    payload.user_uuid = "bob".to_owned();
    let foreign = plan_shadow_import(&ShadowImportInput {
        account_id: "alice",
        profile_id: "social.web.shadow.v1",
        legacy_owner: None,
        profile: Some(&record),
        key_backup: Some(ShadowKeyBackupSource {
            payload: &payload,
            plaintext: &plaintext,
        }),
    });
    assert!(matches!(foreign, Err(ShadowImportError::ForeignOwner)));

    let (mut payload, plaintext) = backup_parts();
    payload.primary_key_epoch_id = "epoch-other".to_owned();
    let mismatched = plan_shadow_import(&ShadowImportInput {
        account_id: "alice",
        profile_id: "social.web.shadow.v1",
        legacy_owner: None,
        profile: Some(&record),
        key_backup: Some(ShadowKeyBackupSource {
            payload: &payload,
            plaintext: &plaintext,
        }),
    });
    assert!(matches!(
        mismatched,
        Err(ShadowImportError::MismatchedBackup)
    ));
}
