#![cfg(feature = "fcs2")]

//! FCS-2 backup/recovery orchestration (`src/v2_backup.rs`) against in-memory
//! doubles: CAS loss → merge → retry, D22/D26 admission, the D62/D66 refusal
//! paths, D33 recovery rotation and the `unlock-complete.v2` request.
//!
//! The doubles are test-only; production implementations are the host adapters
//! (sealed vault / native secure store and the `FCS2-3a-2b` route adapter).

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::convert::Infallible;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client::TransportError;
use flora_client_fscp::v2_backup::{
    FscpV2BackupApi, FscpV2BackupError, FscpV2BackupRejectReasonV2, FscpV2BackupRestoreV2,
    FscpV2BackupSnapshotV2, FscpV2BackupVault, FscpV2BackupWriteOutcomeV2,
    FscpV2KeyBackupPublishOutcomeV2, FscpV2KeyBackupPublishV2, FscpV2KeyBackupRestoreOutcomeV2,
    FscpV2RecoveryBackupPublishV2, FscpV2RecoveryPublishModeV2, FscpV2RecoveryRestoreOutcomeV2,
    FscpV2UnlockCompleteV2, complete_unlock_v2, publish_key_backup_v2, publish_recovery_backup_v2,
    restore_key_backup_v2, restore_recovery_backup_v2,
};
use fscp_client::v2::{
    BackupOpenExpectationV2, BackupRevisionPinV2, BackupSealInputV2, BackupSealParamsV2,
    BackupSessionKeyV2, BackupSessionUsageV2, BackupWatermarkV2, EpochUnlockSignatureHalvesV2,
    OpenedBackupV2, RecoverySealInputV2, UnlockCompleteSignerV2, encode_base64url_v2,
    open_backup_v2, seal_backup_v2, seal_recovery_v2,
};
use serde_json::{Value, json};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Deterministic executor (same shape as `tests/v2.rs`)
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
// Doubles
// ---------------------------------------------------------------------------

enum KeyPutStep {
    Accept,
    ConflictThenStore(Value),
    Reject(FscpV2BackupRejectReasonV2),
    BelowWatermark(u64),
}

#[derive(Default)]
struct FakeBackupApi {
    key_backup: RefCell<Option<FscpV2BackupSnapshotV2>>,
    key_puts: RefCell<Vec<(Value, Value)>>,
    key_plan: RefCell<VecDeque<KeyPutStep>>,
    recovery_backup: RefCell<Option<FscpV2BackupSnapshotV2>>,
    recovery_puts: RefCell<Vec<Value>>,
    recovery_plan: RefCell<VecDeque<KeyPutStep>>,
    unlock_bodies: RefCell<Vec<Value>>,
    primary: Uuid,
}

impl FakeBackupApi {
    fn new(primary: Uuid) -> Self {
        Self {
            primary,
            ..Self::default()
        }
    }

    fn snapshot(&self, record: Value) -> FscpV2BackupSnapshotV2 {
        let revision = record
            .get("backupRevision")
            .or_else(|| record.get("recoveryRevision"))
            .and_then(Value::as_u64)
            .unwrap_or(1);
        FscpV2BackupSnapshotV2 {
            record,
            watermark: BackupWatermarkV2 {
                primary_key_epoch_id: self.primary,
                last_backup_revision: revision,
                last_recovery_revision: revision,
            },
        }
    }
}

impl FscpV2BackupApi for FakeBackupApi {
    fn get_key_backup(
        &self,
    ) -> impl Future<Output = Result<Option<FscpV2BackupSnapshotV2>, TransportError>> {
        ready(Ok(self.key_backup.borrow().clone()))
    }

    fn put_key_backup(
        &self,
        key_backup: &Value,
        epoch_set_manifest: &Value,
    ) -> impl Future<Output = Result<FscpV2BackupWriteOutcomeV2, TransportError>> {
        self.key_puts
            .borrow_mut()
            .push((key_backup.clone(), epoch_set_manifest.clone()));
        let step = self
            .key_plan
            .borrow_mut()
            .pop_front()
            .unwrap_or(KeyPutStep::Accept);
        let outcome = match step {
            KeyPutStep::Accept => {
                let snapshot = self.snapshot(key_backup.clone());
                *self.key_backup.borrow_mut() = Some(snapshot.clone());
                FscpV2BackupWriteOutcomeV2::Accepted(snapshot)
            }
            KeyPutStep::ConflictThenStore(record) => {
                *self.key_backup.borrow_mut() = Some(self.snapshot(record));
                FscpV2BackupWriteOutcomeV2::RevisionConflict { stored_revision: 0 }
            }
            KeyPutStep::Reject(reason) => FscpV2BackupWriteOutcomeV2::Rejected(reason),
            KeyPutStep::BelowWatermark(watermark) => {
                FscpV2BackupWriteOutcomeV2::RevisionBelowWatermark { watermark }
            }
        };
        ready(Ok(outcome))
    }

    fn get_recovery_backup(
        &self,
    ) -> impl Future<Output = Result<Option<FscpV2BackupSnapshotV2>, TransportError>> {
        ready(Ok(self.recovery_backup.borrow().clone()))
    }

    fn put_recovery_backup(
        &self,
        recovery_backup: &Value,
    ) -> impl Future<Output = Result<FscpV2BackupWriteOutcomeV2, TransportError>> {
        self.recovery_puts
            .borrow_mut()
            .push(recovery_backup.clone());
        let step = self
            .recovery_plan
            .borrow_mut()
            .pop_front()
            .unwrap_or(KeyPutStep::Accept);
        let outcome = match step {
            KeyPutStep::Accept => {
                let snapshot = self.snapshot(recovery_backup.clone());
                *self.recovery_backup.borrow_mut() = Some(snapshot.clone());
                FscpV2BackupWriteOutcomeV2::Accepted(snapshot)
            }
            KeyPutStep::ConflictThenStore(record) => {
                *self.recovery_backup.borrow_mut() = Some(self.snapshot(record));
                FscpV2BackupWriteOutcomeV2::RevisionConflict { stored_revision: 0 }
            }
            KeyPutStep::Reject(reason) => FscpV2BackupWriteOutcomeV2::Rejected(reason),
            KeyPutStep::BelowWatermark(watermark) => {
                FscpV2BackupWriteOutcomeV2::RevisionBelowWatermark { watermark }
            }
        };
        ready(Ok(outcome))
    }

    fn put_unlock_complete(
        &self,
        request: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>> {
        self.unlock_bodies.borrow_mut().push(request.clone());
        ready(Ok(json!({ "ok": true })))
    }
}

#[derive(Default)]
struct FakeVault {
    pin: Option<BackupRevisionPinV2>,
    watermark: Option<BackupWatermarkV2>,
    writes: usize,
}

impl FscpV2BackupVault for FakeVault {
    type Error = Infallible;

    fn get_revision_pin(
        &self,
        _owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupRevisionPinV2>, Self::Error>> {
        ready(Ok(self.pin))
    }

    fn put_revision_pin(
        &mut self,
        _owner_norm: &str,
        pin: &BackupRevisionPinV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.pin = Some(*pin);
        self.writes += 1;
        ready(Ok(()))
    }

    fn get_watermark(
        &self,
        _owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupWatermarkV2>, Self::Error>> {
        ready(Ok(self.watermark))
    }

    fn put_watermark(
        &mut self,
        _owner_norm: &str,
        watermark: &BackupWatermarkV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.watermark = Some(*watermark);
        ready(Ok(()))
    }
}

#[derive(Default)]
struct FakeUsage {
    ages: Vec<(BackupSessionKeyV2, i64)>,
    sent: BTreeSet<BackupSessionKeyV2>,
}

impl BackupSessionUsageV2 for FakeUsage {
    fn age_seconds(&self, session: &BackupSessionKeyV2) -> Option<i64> {
        self.ages
            .iter()
            .find(|(key, _)| key == session)
            .map(|(_, age)| *age)
    }

    fn has_sent_messages(&self, session: &BackupSessionKeyV2) -> bool {
        self.sent.contains(session)
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const OWNER: &str = "7d3a4c19-5b2e-4f60-9a81-2c6b4e8d1f03";
const PASSPHRASE: &str = "backup passphrase";
const PHRASE: &str = "abandon ability able about above absent absorb abstract absurd abuse access accident account accuse achieve acid acoustic acquire across act action actor actress actual";

/// Frozen field set of the `POST .../unlock-complete` v2 body, copied as data
/// from `UnlockCompleteV2RequestDto` (`flora_messaging_contracts::fscp_v2`): the
/// client crate has no dependency on the contracts crate. The two hashes are
/// not body fields — the server recomputes them from the body and the client
/// binds them inside the signed payload (§10.3).
const UNLOCK_COMPLETE_V2_REQUEST_KEYS: &str = r#"{
  "required": [
    "resetRequestId",
    "idempotencyKey",
    "challengeId",
    "recoveredKeyEpochIds",
    "epochIdentityPublicKeys",
    "epochUnlockSignatures",
    "keyBackup",
    "newDeviceKeyId",
    "newDeviceKeyBundle"
  ],
  "optional": ["recoveryUnlockToken", "trustedDeviceApprovalToken"]
}"#;

fn uuid(index: u32) -> Uuid {
    Uuid::parse_str(&format!("00000000-0000-4000-8000-{index:012x}")).expect("uuid")
}

fn primary() -> Uuid {
    uuid(10)
}

fn key32(tag: u32) -> String {
    let mut bytes = [0_u8; 32];
    for (position, byte) in bytes.iter_mut().enumerate() {
        *byte = (tag as u8).wrapping_add(position as u8);
    }
    encode_base64url_v2(&bytes)
}

fn state_json(skipped: usize, send_n: u64, recv_n: u64, tag: u32) -> Value {
    let skipped_entries: Vec<Value> = (0..skipped)
        .map(|index| {
            json!({
                "dhPublic": key32(tag.wrapping_add(index as u32)),
                "n": index as u64,
                "messageKey": key32(tag.wrapping_mul(7).wrapping_add(index as u32)),
            })
        })
        .collect();
    json!({
        "version": 2,
        "sessionIdBase64Url": key32(tag),
        "initiatorDeviceUuid": uuid(1).to_string(),
        "initiatorKeyEpochId": primary().to_string(),
        "responderKeyEpochId": uuid(11).to_string(),
        "rootKey": key32(tag.wrapping_add(1)),
        "dhSelfPrivate": key32(tag.wrapping_add(2)),
        "dhSelfPublic": key32(tag.wrapping_add(2)),
        "dhPeerPublic": key32(tag.wrapping_add(3)),
        "sendChainKey": key32(tag.wrapping_add(4)),
        "recvChainKey": key32(tag.wrapping_add(5)),
        "sendN": send_n,
        "recvN": recv_n,
        "pn": 0,
        "skipped": skipped_entries,
    })
}

fn session_value(
    own_device: Uuid,
    conversation: Uuid,
    tag: u32,
    send_n: u64,
    recv_n: u64,
) -> Value {
    let state = state_json(0, send_n, recv_n, tag);
    let canonical = fscp_client::v2::canonical_json_v2_bytes(&state).expect("canonical");
    json!({
        "ownDeviceUuid": own_device.to_string(),
        "conversationUuid": conversation.to_string(),
        "peerUserUuid": uuid(2).to_string(),
        "peerDeviceUuid": uuid(3).to_string(),
        "sessionIdBase64Url": key32(tag),
        "initiatorDeviceUuid": uuid(1).to_string(),
        "initiatorKeyEpochId": primary().to_string(),
        "responderKeyEpochId": uuid(11).to_string(),
        "ratchetStateBase64Url": encode_base64url_v2(&canonical),
    })
}

fn epoch_value(sessions: Vec<Value>) -> Value {
    json!({
        "keyEpochId": primary().to_string(),
        "status": "active",
        "rootKeyBase64Url": key32(20),
        "accountIdentityEd25519PrivateKeyBase64Url": key32(21),
        "accountIdentityMlDsa65PrivateKeyBase64Url": key32(22),
        "accountIdentityEd25519PublicKeyBase64Url": key32(21),
        "accountIdentityMlDsa65PublicKeyBase64Url": encode_base64url_v2(&[7_u8; 1952]),
        "conversationSessions": sessions,
    })
}

fn plaintext(sessions: Vec<Value>) -> Value {
    json!({
        "primaryKeyEpochId": primary().to_string(),
        "keyEpochs": [epoch_value(sessions)],
    })
}

fn backup_seal() -> BackupSealParamsV2 {
    BackupSealParamsV2::backup_defaults([1_u8; 16], [2_u8; 24])
}

fn recovery_seal() -> BackupSealParamsV2 {
    BackupSealParamsV2::recovery_defaults([3_u8; 16], [4_u8; 24])
}

fn sealed_record(
    plaintext: &Value,
    revision: u64,
    epoch_set_revision: u64,
    key_id: Uuid,
    passphrase: &str,
) -> Value {
    seal_backup_v2(&BackupSealInputV2 {
        plaintext,
        passphrase,
        user_uuid: uuid(7),
        backup_key_id: key_id,
        backup_revision: revision,
        epoch_set_revision,
        seal: &backup_seal(),
        created_at: "2026-11-28T00:00:00.000Z",
        updated_at: "2026-11-28T00:00:00.000Z",
    })
    .expect("seal")
    .to_json_v2()
}

fn sealed_recovery(
    plaintext: &Value,
    revision: u64,
    epoch_set_revision: u64,
    key_id: Uuid,
    phrase: &str,
) -> Value {
    seal_recovery_v2(&RecoverySealInputV2 {
        plaintext,
        phrase,
        user_uuid: uuid(7),
        recovery_key_id: key_id,
        recovery_revision: revision,
        epoch_set_revision,
        seal: &recovery_seal(),
        created_at: "2026-11-28T00:00:00.000Z",
        updated_at: "2026-11-28T00:00:00.000Z",
    })
    .expect("seal recovery")
    .to_json_v2()
}

fn own_device() -> Uuid {
    uuid(1)
}

fn foreign_device() -> Uuid {
    uuid(2)
}

fn opened(record: &Value) -> OpenedBackupV2 {
    open_backup_v2(record, PASSPHRASE, &BackupOpenExpectationV2::any(uuid(7))).expect("open")
}

// ---------------------------------------------------------------------------
// Publish
// ---------------------------------------------------------------------------

#[test]
fn publish_merges_on_cas_loss_and_keeps_foreign_sessions() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();

    // The server holds device D1's record at revision 3.
    let foreign_plaintext = plaintext(vec![session_value(foreign_device(), uuid(40), 100, 5, 4)]);
    let foreign_record = sealed_record(&foreign_plaintext, 3, 2, uuid(30), PASSPHRASE);
    *api.key_backup.borrow_mut() = Some(api.snapshot(foreign_record));

    // Meanwhile D2 (this device) adds its own session.
    let own_plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);

    // The first PUT loses the race: the server moved to revision 4 with D1's
    // newer session; the retry merges and writes revision 5.
    let newer_foreign = plaintext(vec![
        session_value(foreign_device(), uuid(40), 100, 5, 4),
        session_value(foreign_device(), uuid(42), 102, 1, 0),
    ]);
    api.key_plan
        .borrow_mut()
        .push_back(KeyPutStep::ConflictThenStore(sealed_record(
            &newer_foreign,
            4,
            2,
            uuid(30),
            PASSPHRASE,
        )));

    let outcome = block_on(publish_key_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2KeyBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            backup_key_id: uuid(31),
            passphrase: PASSPHRASE,
            plaintext: &own_plaintext,
            seal: &backup_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:01.000Z",
            confirmed_deletions: &[],
            max_attempts: Some(3),
        },
    ))
    .expect("publish");

    let FscpV2KeyBackupPublishOutcomeV2::Written {
        backup_revision,
        epoch_set_revision,
        merged_with_server,
        ..
    } = outcome
    else {
        panic!("expected a write, got {outcome:?}");
    };
    assert_eq!(backup_revision, 5);
    assert_eq!(
        epoch_set_revision, 2,
        "session-only merge keeps the revision"
    );
    assert!(merged_with_server);
    assert_eq!(api.key_puts.borrow().len(), 2);

    let stored = api.key_backup.borrow().clone().expect("stored record");
    let stored_revision = stored.record["backupRevision"].as_u64().expect("revision");
    assert_eq!(stored_revision, 5);
    assert_eq!(
        stored.record["backupKeyId"].as_str().expect("key id"),
        uuid(30).to_string(),
        "the existing backupKeyId is kept"
    );
    let opened = opened(&stored.record);
    let sessions = opened.plaintext()["keyEpochs"][0]["conversationSessions"]
        .as_array()
        .expect("sessions");
    assert_eq!(sessions.len(), 3);
    assert_eq!(
        sessions
            .iter()
            .filter(|session| session["ownDeviceUuid"] == json!(foreign_device().to_string()))
            .count(),
        2,
        "foreign sessions survive byte-equal"
    );
    assert_eq!(
        sessions
            .iter()
            .filter(|session| session["ownDeviceUuid"] == json!(own_device().to_string()))
            .count(),
        1
    );
    // D45 companion manifest covers exactly the sealed epoch set.
    let manifest = &api.key_puts.borrow()[1].1;
    assert_eq!(
        manifest["primaryKeyEpochId"],
        stored.record["primaryKeyEpochId"]
    );
    assert_eq!(
        manifest["epochSetRevision"],
        stored.record["epochSetRevision"]
    );
    assert_eq!(manifest["keyEpochs"].as_array().expect("epochs").len(), 1);

    let pin = vault.pin.expect("pin persisted");
    assert_eq!(pin.backup_revision, 5);
    assert_eq!(pin.primary_key_epoch_id, primary());
    assert_eq!(vault.watermark.expect("watermark").last_backup_revision, 5);
}

#[test]
fn publish_reports_watermark_and_pin_refusals() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();
    let own_plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);

    api.key_plan
        .borrow_mut()
        .push_back(KeyPutStep::BelowWatermark(9));
    let error = block_on(publish_key_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2KeyBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            backup_key_id: uuid(31),
            passphrase: PASSPHRASE,
            plaintext: &own_plaintext,
            seal: &backup_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:00.000Z",
            confirmed_deletions: &[],
            max_attempts: Some(1),
        },
    ))
    .expect_err("watermark refusal");
    assert!(matches!(
        error,
        FscpV2BackupError::Sync(fscp_client::v2::BackupSyncError::RevisionBelowWatermark {
            watermark: 9,
            ..
        })
    ));

    // A stored record below the sealed pin is not overwritten silently (D22).
    vault.pin = Some(BackupRevisionPinV2::initial(primary(), 10, 0, 4));
    let old = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);
    *api.key_backup.borrow_mut() =
        Some(api.snapshot(sealed_record(&old, 4, 2, uuid(30), PASSPHRASE)));
    let outcome = block_on(publish_key_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2KeyBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            backup_key_id: uuid(31),
            passphrase: PASSPHRASE,
            plaintext: &own_plaintext,
            seal: &backup_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:00.000Z",
            confirmed_deletions: &[],
            max_attempts: Some(1),
        },
    ))
    .expect("outcome");
    assert_eq!(
        outcome,
        FscpV2KeyBackupPublishOutcomeV2::StoredBackupBelowPin {
            pinned: 10,
            found: 4
        }
    );
}

#[test]
fn publish_refuses_a_server_watermark_above_the_record_without_a_put() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();
    let stored_plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);
    // The record says 4 while the watermark says 9 (a rolled-back record):
    // `stored + 1` must be refused before a doomed PUT (§10.3/D26).
    *api.key_backup.borrow_mut() = Some(FscpV2BackupSnapshotV2 {
        record: sealed_record(&stored_plaintext, 4, 2, uuid(30), PASSPHRASE),
        watermark: BackupWatermarkV2 {
            primary_key_epoch_id: primary(),
            last_backup_revision: 9,
            last_recovery_revision: 0,
        },
    });
    let error = block_on(publish_key_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2KeyBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            backup_key_id: uuid(31),
            passphrase: PASSPHRASE,
            plaintext: &stored_plaintext,
            seal: &backup_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:04.000Z",
            confirmed_deletions: &[],
            max_attempts: Some(1),
        },
    ))
    .expect_err("watermark above the record");
    assert!(matches!(
        error,
        FscpV2BackupError::Sync(fscp_client::v2::BackupSyncError::RevisionBelowWatermark {
            watermark: 9,
            found: 5
        })
    ));
    assert!(api.key_puts.borrow().is_empty(), "no PUT is attempted");
}

#[test]
fn publish_refuses_v1_and_never_overwrites_it() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();
    *api.key_backup.borrow_mut() = Some(api.snapshot(json!({
        "version": 1,
        "backupRevision": 9,
        "backupKeyId": uuid(30).to_string(),
        "userUuid": uuid(7).to_string(),
        "kdf": {"name": "argon2id", "saltBase64Url": key32(50)},
        "aead": {"name": "xchacha20-poly1305", "nonceBase64Url": encode_base64url_v2(&[0_u8; 24])},
        "ciphertextBase64Url": "AAAA"
    })));
    let own_plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);
    let outcome = block_on(publish_key_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2KeyBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            backup_key_id: uuid(31),
            passphrase: PASSPHRASE,
            plaintext: &own_plaintext,
            seal: &backup_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:00.000Z",
            confirmed_deletions: &[],
            max_attempts: Some(1),
        },
    ))
    .expect("outcome");
    assert_eq!(
        outcome,
        FscpV2KeyBackupPublishOutcomeV2::StoredBackupUnreadable(
            fscp_client::v2::BackupOpenError::UnsupportedVersion
        )
    );
    assert!(api.key_puts.borrow().is_empty(), "v1 is never overwritten");
}

#[test]
fn publish_maps_a_server_epoch_mismatch_to_a_sync_error() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();
    let own_plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);
    api.key_plan.borrow_mut().push_back(KeyPutStep::Reject(
        FscpV2BackupRejectReasonV2::EpochMismatch,
    ));
    let error = block_on(publish_key_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2KeyBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            backup_key_id: uuid(31),
            passphrase: PASSPHRASE,
            plaintext: &own_plaintext,
            seal: &backup_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:00.000Z",
            confirmed_deletions: &[],
            max_attempts: Some(1),
        },
    ))
    .expect_err("epoch mismatch");
    assert!(matches!(
        error,
        FscpV2BackupError::Sync(fscp_client::v2::BackupSyncError::EpochMismatch)
    ));
}

#[test]
fn publish_refuses_an_unauthorized_local_primary_before_any_put() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();
    let own_plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);
    let error = block_on(publish_key_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2KeyBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            backup_key_id: uuid(31),
            passphrase: PASSPHRASE,
            plaintext: &own_plaintext,
            seal: &backup_seal(),
            authorized_primary_key_epoch_id: uuid(99),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:00.000Z",
            confirmed_deletions: &[],
            max_attempts: Some(1),
        },
    ))
    .expect_err("unauthorized primary");
    assert!(matches!(
        error,
        FscpV2BackupError::Sync(fscp_client::v2::BackupSyncError::EpochMismatch)
    ));
    assert!(api.key_puts.borrow().is_empty());
}

#[test]
fn publish_asks_for_confirmation_before_any_used_session_is_dropped() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();
    // 260 used own sessions exceed the 256/epoch cap and none may be evicted
    // silently (D66).
    let sessions: Vec<Value> = (0..260_u32)
        .map(|index| session_value(own_device(), uuid(1000 + index), 500 + index, 1, 0))
        .collect();
    let own_plaintext = plaintext(sessions);
    let outcome = block_on(publish_key_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2KeyBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            backup_key_id: uuid(31),
            passphrase: PASSPHRASE,
            plaintext: &own_plaintext,
            seal: &backup_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:00.000Z",
            confirmed_deletions: &[],
            max_attempts: Some(1),
        },
    ))
    .expect("outcome");
    match outcome {
        FscpV2KeyBackupPublishOutcomeV2::ConfirmationRequired { candidates } => {
            assert_eq!(candidates.len(), 260);
        }
        other => panic!("expected confirmation, got {other:?}"),
    }
    assert!(api.key_puts.borrow().is_empty(), "no write without consent");
    assert_eq!(vault.writes, 0);
}

// ---------------------------------------------------------------------------
// Restore
// ---------------------------------------------------------------------------

#[test]
fn restore_admits_at_the_watermark_and_persists_the_pin() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);
    let record = sealed_record(&plaintext, 7, 3, uuid(30), PASSPHRASE);
    *api.key_backup.borrow_mut() = Some(api.snapshot(record));

    let outcome = block_on(restore_key_backup_v2(
        &api,
        &mut vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: PASSPHRASE,
            current_primary_key_epoch_id: primary(),
        },
    ))
    .expect("restore");
    let FscpV2KeyBackupRestoreOutcomeV2::Restored { opened, watermark } = outcome else {
        panic!("expected restore, got {outcome:?}");
    };
    assert_eq!(
        opened.plaintext()["primaryKeyEpochId"],
        json!(primary().to_string())
    );
    assert_eq!(watermark.last_backup_revision, 7);
    let pin = vault.pin.expect("pin persisted");
    assert_eq!(pin.backup_revision, 7);
    assert_eq!(pin.epoch_set_revision, 3);
    assert_eq!(
        api.key_backup.borrow().clone().expect("record").record["backupRevision"].as_u64(),
        Some(7),
        "restore never rewrites the server record"
    );
}

#[test]
fn restore_rejects_rollback_wrong_epoch_and_v1() {
    let plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 2, 1)]);

    // Server watermark 8, record 7 → D26 refusal.
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let snapshot = FscpV2BackupSnapshotV2 {
        record: sealed_record(&plaintext, 7, 3, uuid(30), PASSPHRASE),
        watermark: BackupWatermarkV2 {
            primary_key_epoch_id: primary(),
            last_backup_revision: 8,
            last_recovery_revision: 0,
        },
    };
    *api.key_backup.borrow_mut() = Some(snapshot);
    let outcome = block_on(restore_key_backup_v2(
        &api,
        &mut vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: PASSPHRASE,
            current_primary_key_epoch_id: primary(),
        },
    ))
    .expect("outcome");
    assert_eq!(
        outcome,
        FscpV2KeyBackupRestoreOutcomeV2::RevisionBelowWatermark {
            watermark: 8,
            found: 7
        }
    );

    // Sealed pin 9 → D22 refusal.
    vault.pin = Some(BackupRevisionPinV2::initial(primary(), 9, 0, 3));
    *api.key_backup.borrow_mut() =
        Some(api.snapshot(sealed_record(&plaintext, 7, 3, uuid(30), PASSPHRASE)));
    let outcome = block_on(restore_key_backup_v2(
        &api,
        &mut vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: PASSPHRASE,
            current_primary_key_epoch_id: primary(),
        },
    ))
    .expect("outcome");
    assert_eq!(
        outcome,
        FscpV2KeyBackupRestoreOutcomeV2::RevisionBelowPin {
            field: "backupRevision",
            pinned: 9,
            found: 7
        }
    );

    // A record for another primary epoch → D26 epoch mismatch.
    let mut epoch_vault = FakeVault::default();
    let outcome = block_on(restore_key_backup_v2(
        &api,
        &mut epoch_vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: PASSPHRASE,
            current_primary_key_epoch_id: uuid(99),
        },
    ))
    .expect("outcome");
    assert_eq!(outcome, FscpV2KeyBackupRestoreOutcomeV2::EpochMismatch);

    // A v1 record is a decrypt-class failure and is not applied.
    let v1_api = FakeBackupApi::new(primary());
    *v1_api.key_backup.borrow_mut() = Some(v1_api.snapshot(json!({
        "version": 1,
        "backupRevision": 4,
        "backupKeyId": uuid(30).to_string(),
        "userUuid": uuid(7).to_string(),
        "kdf": {"name": "argon2id", "saltBase64Url": key32(50)},
        "aead": {"name": "xchacha20-poly1305", "nonceBase64Url": encode_base64url_v2(&[0_u8; 24])},
        "ciphertextBase64Url": "AAAA"
    })));
    let mut v1_vault = FakeVault::default();
    let outcome = block_on(restore_key_backup_v2(
        &v1_api,
        &mut v1_vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: PASSPHRASE,
            current_primary_key_epoch_id: primary(),
        },
    ))
    .expect("outcome");
    let FscpV2KeyBackupRestoreOutcomeV2::Unreadable(error) = outcome else {
        panic!("expected unreadable, got {outcome:?}");
    };
    assert!(error.is_decrypt_failure());
    assert!(v1_vault.pin.is_none());
}

// ---------------------------------------------------------------------------
// Recovery (D33): one current record, rotation
// ---------------------------------------------------------------------------

#[test]
fn recovery_publish_rotates_the_single_record_and_restore_reads_it() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();
    let first_plaintext = plaintext(vec![session_value(own_device(), uuid(40), 100, 1, 0)]);
    *api.recovery_backup.borrow_mut() =
        Some(api.snapshot(sealed_recovery(&first_plaintext, 2, 2, uuid(60), PHRASE)));

    let rotated_plaintext = plaintext(vec![
        session_value(own_device(), uuid(40), 100, 1, 0),
        session_value(own_device(), uuid(41), 101, 1, 1),
    ]);
    let outcome = block_on(publish_recovery_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2RecoveryBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            recovery_key_id: uuid(61),
            phrase: PHRASE,
            plaintext: &rotated_plaintext,
            seal: &recovery_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:02.000Z",
            confirmed_deletions: &[],
            mode: FscpV2RecoveryPublishModeV2::Rotate,
            max_attempts: Some(1),
        },
    ))
    .expect("publish recovery");
    let FscpV2KeyBackupPublishOutcomeV2::Written {
        backup_revision: recovery_revision,
        epoch_set_revision,
        merged_with_server,
        ..
    } = outcome
    else {
        panic!("expected a write, got {outcome:?}");
    };
    assert_eq!(recovery_revision, 3, "rotation replaces the current record");
    assert_eq!(
        epoch_set_revision, 3,
        "rotation keeps epochSetRevision monotone: stored 2 + 1"
    );
    assert!(!merged_with_server);

    let stored = api.recovery_backups().expect("stored recovery record");
    assert_eq!(stored["recoveryKeyId"], json!(uuid(61).to_string()));
    assert_eq!(stored["recoveryRevision"], json!(3));

    // The new record opens with the phrase and refreshes the pin.
    let outcome = block_on(restore_recovery_backup_v2(
        &api,
        &mut vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: PHRASE,
            current_primary_key_epoch_id: primary(),
        },
    ))
    .expect("restore recovery");
    let FscpV2RecoveryRestoreOutcomeV2::Restored { opened, .. } = outcome else {
        panic!("expected restore, got {outcome:?}");
    };
    assert_eq!(
        opened.plaintext()["keyEpochs"][0]["conversationSessions"]
            .as_array()
            .expect("sessions")
            .len(),
        2
    );
    assert_eq!(vault.pin.expect("pin").recovery_revision, 3);
}

#[test]
fn recovery_rotation_from_a_prepopulated_pin_publishes_and_restores() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let usage = FakeUsage::default();
    // This installation already pinned a newer epoch set than the record it can
    // still read, so sealing `1` into the rotation would lock it out of its own
    // record (B3).
    vault.pin = Some(BackupRevisionPinV2::initial(primary(), 0, 5, 5));
    let stored_plaintext = plaintext(vec![session_value(own_device(), uuid(40), 100, 1, 0)]);
    *api.recovery_backup.borrow_mut() =
        Some(api.snapshot(sealed_recovery(&stored_plaintext, 5, 5, uuid(60), PHRASE)));

    let rotated_plaintext = plaintext(vec![session_value(own_device(), uuid(41), 101, 1, 1)]);
    let outcome = block_on(publish_recovery_backup_v2(
        &api,
        &mut vault,
        &usage,
        &FscpV2RecoveryBackupPublishV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            own_device_uuid: own_device(),
            recovery_key_id: uuid(61),
            phrase: PHRASE,
            plaintext: &rotated_plaintext,
            seal: &recovery_seal(),
            authorized_primary_key_epoch_id: primary(),
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:03.000Z",
            confirmed_deletions: &[],
            mode: FscpV2RecoveryPublishModeV2::Rotate,
            max_attempts: Some(1),
        },
    ))
    .expect("rotate");
    let FscpV2KeyBackupPublishOutcomeV2::Written {
        backup_revision,
        epoch_set_revision,
        ..
    } = outcome
    else {
        panic!("expected a write, got {outcome:?}");
    };
    assert_eq!(backup_revision, 6);
    assert_eq!(
        epoch_set_revision, 6,
        "rotation seals stored + 1 so the D22 pin never moves back"
    );
    let pin = vault.pin.expect("pin");
    assert_eq!(pin.recovery_revision, 6);
    assert_eq!(pin.epoch_set_revision, 6);

    // The same pinned installation restores its own new record.
    let outcome = block_on(restore_recovery_backup_v2(
        &api,
        &mut vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: PHRASE,
            current_primary_key_epoch_id: primary(),
        },
    ))
    .expect("restore");
    let FscpV2RecoveryRestoreOutcomeV2::Restored { opened, .. } = outcome else {
        panic!("expected restore, got {outcome:?}");
    };
    assert_eq!(
        opened.plaintext()["keyEpochs"][0]["conversationSessions"]
            .as_array()
            .expect("sessions")
            .len(),
        1
    );
}

#[test]
fn recovery_restore_rejects_a_wrong_phrase_and_a_v1_record() {
    let api = FakeBackupApi::new(primary());
    let mut vault = FakeVault::default();
    let plaintext = plaintext(vec![session_value(own_device(), uuid(40), 100, 1, 0)]);
    *api.recovery_backup.borrow_mut() =
        Some(api.snapshot(sealed_recovery(&plaintext, 1, 1, uuid(60), PHRASE)));
    let outcome = block_on(restore_recovery_backup_v2(
        &api,
        &mut vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: "abandon abandon abandon abandon",
            current_primary_key_epoch_id: primary(),
        },
    ))
    .expect("outcome");
    let FscpV2RecoveryRestoreOutcomeV2::Unreadable(error) = outcome else {
        panic!("expected unreadable, got {outcome:?}");
    };
    assert!(error.is_decrypt_failure());

    let v1_api = FakeBackupApi::new(primary());
    *v1_api.recovery_backup.borrow_mut() = Some(v1_api.snapshot(json!({
        "version": 1,
        "recoveryRevision": 1,
        "recoveryKeyId": uuid(60).to_string(),
        "userUuid": uuid(7).to_string(),
        "kdf": {"name": "argon2id", "saltBase64Url": key32(50)},
        "aead": {"name": "xchacha20-poly1305", "nonceBase64Url": encode_base64url_v2(&[0_u8; 24])},
        "ciphertextBase64Url": "AAAA"
    })));
    let mut v1_vault = FakeVault::default();
    let outcome = block_on(restore_recovery_backup_v2(
        &v1_api,
        &mut v1_vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: OWNER,
            user_uuid: uuid(7),
            passphrase: PHRASE,
            current_primary_key_epoch_id: primary(),
        },
    ))
    .expect("outcome");
    assert!(matches!(
        outcome,
        FscpV2RecoveryRestoreOutcomeV2::Unreadable(_)
    ));
}

// ---------------------------------------------------------------------------
// unlock-complete.v2
// ---------------------------------------------------------------------------

struct FixedSigner;

impl UnlockCompleteSignerV2 for FixedSigner {
    fn sign_unlock_complete(
        &self,
        _key_epoch_id: &Uuid,
        _payload: &str,
    ) -> Result<EpochUnlockSignatureHalvesV2, String> {
        Ok(EpochUnlockSignatureHalvesV2 {
            ed25519_base64_url: encode_base64url_v2(&[0_u8; 64]),
            ml_dsa65_base64_url: encode_base64url_v2(&[0_u8; 3309]),
        })
    }
}

#[test]
fn unlock_posts_both_halves_bound_to_the_outer_key_backup() {
    let api = FakeBackupApi::new(primary());
    let plaintext = plaintext(vec![session_value(own_device(), uuid(40), 100, 1, 0)]);
    let record = sealed_record(&plaintext, 3, 2, uuid(30), PASSPHRASE);
    let opened = opened(&record);
    let bundle = json!({
        "deviceUuid": uuid(1).to_string(),
        "keyEpochId": primary().to_string(),
        "signature": {"ed25519Base64Url": key32(1), "mlDsa65Base64Url": key32(2)},
    });
    let signer = FixedSigner;
    let response = block_on(complete_unlock_v2(
        &api,
        &FscpV2UnlockCompleteV2 {
            opened: &opened,
            reset_request_id: uuid(70),
            challenge_id: uuid(71),
            recovered_key_epoch_ids: None,
            idempotency_key: uuid(72),
            new_device_key_id: uuid(1),
            new_device_key_bundle: &bundle,
            recovery_unlock_token: Some("recovery-proof"),
            trusted_device_approval_token: None,
            signer: &signer,
        },
    ))
    .expect("unlock");
    assert_eq!(response["response"]["ok"], json!(true));
    let bodies = api.unlock_bodies.borrow();
    let body = bodies.first().expect("body");
    assert_eq!(
        body["keyBackup"], record,
        "the exact outer keyBackup is sent"
    );
    assert_eq!(
        body["newDeviceKeyId"].as_str().expect("id"),
        uuid(1).to_string()
    );
    assert_eq!(body["newDeviceKeyBundle"], bundle);
    let signatures = body["epochUnlockSignatures"]
        .as_array()
        .expect("signatures");
    assert_eq!(signatures.len(), 1);
    assert!(signatures[0]["ed25519Base64Url"].is_string());
    assert!(signatures[0]["mlDsa65Base64Url"].is_string());
    let ids = body["epochIdentityPublicKeys"]
        .as_array()
        .expect("identity keys");
    assert_eq!(ids.len(), 1);
    assert_eq!(ids[0]["keyEpochId"], json!(primary().to_string()));

    // The body carries exactly the frozen `UnlockCompleteV2RequestDto` field
    // set: a missing required field or a drifted extra field fails here.
    let fixture: Value =
        serde_json::from_str(UNLOCK_COMPLETE_V2_REQUEST_KEYS).expect("unlock key fixture");
    let keys = |field: &str| -> BTreeSet<String> {
        fixture[field]
            .as_array()
            .expect("key list")
            .iter()
            .map(|key| key.as_str().expect("key").to_owned())
            .collect()
    };
    let required = keys("required");
    let optional = keys("optional");
    let body_keys: BTreeSet<String> = body
        .as_object()
        .expect("object body")
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        body_keys,
        required
            .union(&BTreeSet::from(["recoveryUnlockToken".to_owned()]))
            .cloned()
            .collect::<BTreeSet<_>>(),
        "the request carries the required DTO fields plus the supplied recovery proof"
    );
    assert_eq!(body["recoveryUnlockToken"], json!("recovery-proof"));
    assert!(!body_keys.contains("trustedDeviceApprovalToken"));
    assert!(optional.contains("recoveryUnlockToken"));
    assert!(optional.contains("trustedDeviceApprovalToken"));
}

// Helper for the recovery test: read back the stored record without exposing
// the fake's fields outside this file.
impl FakeBackupApi {
    fn recovery_backups(&self) -> Result<Value, TransportError> {
        let snapshot = self.recovery_backup.borrow().clone();
        match snapshot {
            Some(snapshot) => Ok(snapshot.record),
            None => Err(TransportError::Protocol),
        }
    }
}
