//! In-memory fake store + ветки v2 send/lease без PostgreSQL (`fscp_v2.md` §3.3/§7).
//!
//! Positive-фикстуры — подписанные golden `tools/fscp_harness/goldens/envelope_v2.json`
//! (independent harness). Негативные ветки §7 проверяются на golden wire и его
//! структурных мутациях: каждая проверка, которую они тестируют, стоит до проверки
//! подписи, поэтому re-sign не нужен; финальные accepted-кейсы идут на исходном
//! подписанном wire.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flora_auth_contracts::AccountDirectory;
use flora_messaging_contracts::{
    DeviceKeyStatusV2, EpochStatusV2, FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH,
    FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH, FSCP_V2_PENDING_DEVICE_TTL_SECONDS,
    FSCP_V2_RESERVED_PREKEY_TTL_SECONDS, FscpV2ErrorCode, MessageSentContext, MessageSentNotifier,
    NoopMessageReadNotifier, NoopMessageTypingNotifier, NoopPushPreviewTargetProvider,
    PostConversationMessageRequest, PreKeyLeaseRequestV2Dto, PreKeyLeaseResponseV2Dto,
    PreKeyStateV2,
};
use flora_users_contracts::{BoxFuture as UsersBoxFuture, MessagesAccess};
use fscp_core::v2::envelope::{FSCP_V2_WIRE_PREFIX, encode_fscp2_wire_v2, parse_fscp2_wire_v2};
use fscp_core::v2::ids::{decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime, macros::datetime};
use uuid::Uuid;

use crate::application::franking::FrankingService;
use crate::application::fscp_v2::devices::FscpV2DeviceService;
use crate::application::fscp_v2::epochs::EPOCHS_V2_IDEMPOTENCY_SCOPE;
use crate::application::fscp_v2::error::{FscpV2LeaseReject, FscpV2SendReject};
use crate::application::fscp_v2::lease::{PreKeyLeaseService, derive_lease_id};
use crate::application::fscp_v2::registry;
use crate::application::fscp_v2::send::{FscpV2Accepted, FscpV2SendService};
use crate::application::fscp_v2::types::{
    BoxFuture, FscpV2AcceptedSend, FscpV2AccountState, FscpV2ActiveDevice, FscpV2ApproveOutcome,
    FscpV2ApproveWrite, FscpV2D2dEnvelopeWrite, FscpV2D2dStoreError, FscpV2DeviceBundleOutcome,
    FscpV2DeviceBundleWrite, FscpV2DeviceRecord, FscpV2EpochIdentity, FscpV2EpochRecord,
    FscpV2EpochWrite, FscpV2EpochWriteOutcome, FscpV2HistoryBackupWrite, FscpV2HistoryWriteOutcome,
    FscpV2Idempotency, FscpV2KeyBackupWrite, FscpV2LeaseKey, FscpV2LeaseRow, FscpV2PendingDevice,
    FscpV2PersistOutcome, FscpV2RecoveryBackupWrite, FscpV2ReserveLease, FscpV2ReserveOutcome,
    FscpV2RetainedBundle, FscpV2StateTransition, FscpV2Store, FscpV2StoredApproval,
    FscpV2StoredD2dEnvelope, FscpV2StoredHistoryBackup, FscpV2StoredKeyBackup,
    FscpV2StoredRecoveryBackup, FscpV2StoredSend, FscpV2UnlockWrite, FscpV2UnlockWriteOutcome,
    FscpV2WriteOutcome,
};
use crate::application::fscp_v2::unlock::UNLOCK_V2_IDEMPOTENCY_SCOPE;
use crate::application::test_ports::{
    RecordingSanctions, StubAccounts, StubMessagesAccess, StubOnlineStatus, StubPresence,
    StubProfiles, lazy_pool,
};
use crate::application::{ConversationService, SendMessageError};
use crate::infrastructure::{E2eProofTokens, FrankingRepo, MessagingRepo};

const SENDER: Uuid = uuid::uuid!("11111111-1111-4111-8111-111111111111");
const SENDER_DEVICE: Uuid = uuid::uuid!("22222222-2222-4222-8222-222222222222");
const SELF_DEVICE: Uuid = uuid::uuid!("55555555-5555-4555-8555-555555555555");
const RECEIVER: Uuid = uuid::uuid!("33333333-3333-4333-8333-333333333333");
const RECEIVER_DEVICE: Uuid = uuid::uuid!("44444444-4444-4444-8444-444444444444");
const SENDER_EPOCH: Uuid = uuid::uuid!("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
const RECEIVER_EPOCH: Uuid = uuid::uuid!("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb");
const OTHER_EPOCH: Uuid = uuid::uuid!("cccccccc-cccc-4ccc-8ccc-cccccccccccc");
const SENDER_DEVICE_KEY_ID: Uuid = uuid::uuid!("8f4f0e94-5072-59c1-82ae-b8f15265aa41");
const SELF_DEVICE_KEY_ID: Uuid = uuid::uuid!("b5b3fc4c-777e-524f-82cc-2af778a417a4");
const RECEIVER_DEVICE_KEY_ID: Uuid = uuid::uuid!("2379160a-7aaa-56d2-b336-e064824af3a0");
const SELF_SIGNED_PRE_KEY: Uuid = uuid::uuid!("88888888-8888-4888-8888-888888888888");
const RECEIVER_SIGNED_PRE_KEY: Uuid = uuid::uuid!("66666666-6666-4666-8666-666666666666");
const RECEIVER_OPK: Uuid = uuid::uuid!("77777777-7777-4777-8777-777777777777");
const SELF_OPK_A: Uuid = uuid::uuid!("99999999-9999-4999-8999-999999999999");
const SELF_OPK_B: Uuid = uuid::uuid!("9a9a9a9a-9a9a-4a9a-8a9a-9a9a9a9a9a9a");

type LeaseTuple = (Uuid, Uuid, Uuid, Uuid);
type RetainedKey = (Uuid, Uuid, Uuid, u64);

fn golden_conversation() -> Uuid {
    golden_envelope()["conversationUuid"]
        .as_str()
        .expect("conversationUuid")
        .parse()
        .expect("uuid")
}

pub(super) fn now() -> OffsetDateTime {
    datetime!(2026-11-27 12:35:00 UTC)
}

fn golden() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../../tools/fscp_harness/goldens/envelope_v2.json");
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&raw).expect("golden json")
}

fn golden_envelope() -> Value {
    golden()["message"]["envelope"].clone()
}

fn golden_wire() -> String {
    golden()["message"]["wire"]
        .as_str()
        .expect("golden wire")
        .to_string()
}

fn wire_of(value: &Value) -> String {
    encode_fscp2_wire_v2(value).expect("encode envelope")
}

fn mutated_wire(mutate: impl FnOnce(&mut Value)) -> String {
    let mut envelope = golden_envelope();
    mutate(&mut envelope);
    wire_of(&envelope)
}

fn sender_bundle() -> Value {
    golden_envelope()["senderDeviceKeyBundle"].clone()
}

fn sha256(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

fn pool_entry(pre_key_id: Uuid) -> Value {
    json!({
        "preKeyId": pre_key_id.to_string(),
        "dhPublicKeyBase64Url": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "mlKemPublicKeyBase64Url": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    })
}

fn published_with_pool(bundle: &Value, pre_keys: &[Uuid]) -> Value {
    let mut bundle = bundle.clone();
    bundle["oneTimePreKeys"] = Value::Array(pre_keys.iter().copied().map(pool_entry).collect());
    bundle
}

/// Published bundle отправляющего устройства (полный пул, §3.2) — registry-запись.
fn sender_published_bundle() -> Value {
    published_with_pool(&sender_bundle(), &[RECEIVER_OPK])
}

/// Published bundle другого устройства отправителя (self-copy адресат).
fn self_published_bundle() -> Value {
    let mut bundle = published_with_pool(&sender_bundle(), &[SELF_OPK_A, SELF_OPK_B]);
    bundle["deviceUuid"] = json!(SELF_DEVICE.to_string());
    bundle["deviceKeyId"] = json!(SELF_DEVICE_KEY_ID.to_string());
    bundle["signedPreKeyId"] = json!(SELF_SIGNED_PRE_KEY.to_string());
    bundle
}

/// Published bundle получателя: только поля, которые читает send (§7.10).
fn receiver_published_bundle() -> Value {
    json!({
        "signedPreKeyId": RECEIVER_SIGNED_PRE_KEY.to_string(),
        "oneTimePreKeys": [pool_entry(RECEIVER_OPK)]
    })
}

fn epoch_identity() -> FscpV2EpochIdentity {
    let account = &sender_bundle()["accountIdentity"];
    FscpV2EpochIdentity {
        ed25519_public_key_base64_url: account["ed25519PublicKeyBase64Url"]
            .as_str()
            .expect("ed25519")
            .to_string(),
        ml_dsa65_public_key_base64_url: account["mlDsa65PublicKeyBase64Url"]
            .as_str()
            .expect("ml-dsa")
            .to_string(),
    }
}

pub(super) fn record(
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    device_uuid: Uuid,
    device_key_id: Uuid,
    status: DeviceKeyStatusV2,
    bundle_revision: u64,
    bundle: Value,
) -> FscpV2DeviceRecord {
    FscpV2DeviceRecord {
        user_uuid,
        key_epoch_id,
        device_uuid,
        device_key_id,
        status,
        bundle_revision,
        bundle_canonical_json: serde_json::to_string(&bundle).expect("bundle json"),
        account_identity_ed25519_public_key_base64_url: None,
        account_identity_ml_dsa65_public_key_base64_url: None,
    }
}

fn reserved_lease(
    pre_key_id: Uuid,
    recipient_device_key_id: Uuid,
    sender_device_uuid: Uuid,
    expires_at: OffsetDateTime,
    session_id: &str,
) -> FscpV2LeaseRow {
    FscpV2LeaseRow {
        pre_key_id,
        recipient_device_key_id,
        state: PreKeyStateV2::Reserved,
        lease_id: Some(Uuid::from_u128(0x9999)),
        reserved_by_device_uuid: Some(sender_device_uuid),
        expires_at: Some(expires_at),
        consumed_sender_device_uuid: Some(sender_device_uuid),
        consumed_session_id: Some(session_id.to_string()),
    }
}

fn receiver_session_id() -> String {
    parse_fscp2_wire_v2(&golden_wire())
        .expect("golden parses")
        .recipients
        .iter()
        .find(|recipient| recipient.user_uuid == RECEIVER)
        .and_then(|recipient| recipient.handshake.clone())
        .expect("receiver handshake")
        .session_id_base64_url
}

fn base_state() -> FakeState {
    let mut state = FakeState::default();
    state.primaries.insert(SENDER, SENDER_EPOCH);
    state.primaries.insert(RECEIVER, RECEIVER_EPOCH);
    state
        .identities
        .insert((SENDER, SENDER_EPOCH), epoch_identity());
    state.records.push(record(
        SENDER,
        SENDER_EPOCH,
        SENDER_DEVICE,
        SENDER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        sender_published_bundle(),
    ));
    state.records.push(record(
        SENDER,
        SENDER_EPOCH,
        SELF_DEVICE,
        SELF_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        self_published_bundle(),
    ));
    state.records.push(record(
        RECEIVER,
        RECEIVER_EPOCH,
        RECEIVER_DEVICE,
        RECEIVER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        receiver_published_bundle(),
    ));
    state.leases.insert(
        (RECEIVER, RECEIVER_EPOCH, RECEIVER_DEVICE, RECEIVER_OPK),
        reserved_lease(
            RECEIVER_OPK,
            RECEIVER_DEVICE_KEY_ID,
            SENDER_DEVICE,
            now()
                + Duration::seconds(
                    i64::try_from(FSCP_V2_RESERVED_PREKEY_TTL_SECONDS).expect("ttl"),
                ),
            &receiver_session_id(),
        ),
    );
    state
}

pub(super) fn store(state: FakeState) -> Arc<FakeStore> {
    Arc::new(FakeStore {
        state: Mutex::new(state),
    })
}

pub(super) fn send_service(store: Arc<FakeStore>, can_send: bool) -> FscpV2SendService {
    FscpV2SendService::new(store, Arc::new(FakeAccess(can_send)), franking_service())
}

fn device_service(store: Arc<FakeStore>) -> FscpV2DeviceService {
    FscpV2DeviceService::new(store, Arc::new(E2eProofTokens::disabled()))
}

fn franking_service() -> Arc<FrankingService> {
    let _context = runtime().enter();
    let accounts: Arc<dyn AccountDirectory> = Arc::new(StubAccounts);
    Arc::new(FrankingService::new(
        Arc::new(FrankingRepo::new(lazy_pool())),
        None,
        accounts,
        Arc::new(RecordingSanctions::default()),
    ))
}

struct FakeAccess(bool);

impl MessagesAccess for FakeAccess {
    fn can_send_messages(&self, _: Uuid, _: Uuid) -> UsersBoxFuture<'_, Result<bool, String>> {
        let can_send = self.0;
        Box::pin(async move { Ok(can_send) })
    }
}

fn expect_send_code(result: Result<FscpV2Accepted, FscpV2SendReject>, code: FscpV2ErrorCode) {
    match result {
        Err(FscpV2SendReject::Wire(actual)) => assert_eq!(actual, code),
        other => panic!("ожидался {code}, получено {other:?}"),
    }
}

fn send(
    service: &FscpV2SendService,
    wire: &str,
    conversation_uuid: Uuid,
    at: OffsetDateTime,
) -> Result<FscpV2Accepted, FscpV2SendReject> {
    block_on(service.send(SENDER, conversation_uuid, wire, wire, at))
}

pub(super) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    runtime().block_on(future)
}

/// Один runtime на все тесты: `sqlx`-пул (даже lazy) требует Tokio-контекст при
/// создании, а franking-сервис строится вне async-функций.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime")
    })
}

// ---------------------------------------------------------------------------
// Fake store
// ---------------------------------------------------------------------------

#[derive(Default)]
pub(super) struct FakeState {
    pub(super) records: Vec<FscpV2DeviceRecord>,
    pub(super) primaries: HashMap<Uuid, Uuid>,
    pub(super) identities: HashMap<(Uuid, Uuid), FscpV2EpochIdentity>,
    retained: BTreeMap<RetainedKey, FscpV2RetainedBundle>,
    pub(super) leases: BTreeMap<LeaseTuple, FscpV2LeaseRow>,
    pub(super) stored: HashMap<(Uuid, Uuid), FscpV2StoredSend>,
    messages: Vec<FscpV2AcceptedSend>,
    /// Симуляция проигранной гонки: параллельный retry уже записал wire.
    race_replay_on_persist: Option<FscpV2StoredSend>,
    /// Время «внутри транзакции» для проверки истечения lease на persist.
    pub(super) persist_now: Option<OffsetDateTime>,
    // ── FCS2-3a-2b lifecycle ─────────────────────────────────────────────
    accounts: HashMap<Uuid, FscpV2AccountState>,
    epochs: Vec<FscpV2EpochRecord>,
    /// `keyEpochId -> userUuid` (проверка принадлежности в fake).
    epoch_owners: HashMap<Uuid, Uuid>,
    key_backups: HashMap<Uuid, FscpV2StoredKeyBackup>,
    recovery_backups: HashMap<Uuid, FscpV2StoredRecoveryBackup>,
    history_backups: HashMap<Uuid, FscpV2StoredHistoryBackup>,
    /// `(idempotencyKey) -> (userUuid, operation, bodyHash, expiresAt)`.
    idempotency: HashMap<Uuid, FakeIdempotencyRecord>,
    approvals: BTreeMap<(Uuid, Uuid, Uuid), FscpV2ApproveWrite>,
    pending_created: HashMap<(Uuid, Uuid, Uuid), OffsetDateTime>,
    envelopes: HashMap<(Uuid, Uuid, Uuid), FscpV2StoredD2dEnvelope>,
    envelope_bodies: HashMap<Uuid, String>,
    /// Consumed per-request device proof nonces `(user, device, nonce)`.
    proof_nonces: BTreeSet<(Uuid, Uuid, String)>,
    /// `POST .../unlock-complete/challenge` rows (`challengeId` → binding).
    unlock_challenges: HashMap<Uuid, FakeUnlockChallenge>,
    /// Test clock of the D2D envelope TTL (`None` → wall clock, as in production).
    d2d_now: Option<OffsetDateTime>,
    /// Injected store failure for the recipient device-list read.
    fail_current_primary_epoch: Option<String>,
}

/// `user_e2e_idempotency_records` row in the in-memory store.
#[derive(Debug, Clone)]
pub(super) struct FakeIdempotencyRecord {
    pub(super) user_uuid: Uuid,
    pub(super) operation: String,
    pub(super) body_hash: String,
    pub(super) expires_at: OffsetDateTime,
}

/// `user_e2e_unlock_challenges` row in the in-memory store.
#[derive(Debug, Clone)]
pub(super) struct FakeUnlockChallenge {
    pub(super) user_uuid: Uuid,
    pub(super) reset_request_id: Uuid,
    pub(super) expires_at: OffsetDateTime,
    pub(super) is_used: bool,
}

/// Active idempotency row: `expires_at <= now` is absent, matching the PG
/// store's `expires_at > $2` filter (U3-005-R1).
fn live_idempotency(
    state: &FakeState,
    idempotency_key: Uuid,
    now: OffsetDateTime,
) -> Option<FakeIdempotencyRecord> {
    state
        .idempotency
        .get(&idempotency_key)
        .filter(|record| record.expires_at > now)
        .cloned()
}

pub(super) struct FakeStore {
    state: Mutex<FakeState>,
}

impl FakeStore {
    fn with<R>(&self, f: impl FnOnce(&mut FakeState) -> R) -> R {
        f(&mut self.state.lock().expect("fake store"))
    }
}

impl FscpV2Store for FakeStore {
    fn stored_send<'a>(
        &'a self,
        sender_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredSend>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .stored
                    .get(&(sender_user_uuid, wire_message_uuid))
                    .cloned()
            }))
        })
    }

    fn device_records<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2DeviceRecord>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .records
                    .iter()
                    .filter(|record| {
                        record.user_uuid == user_uuid && record.device_uuid == device_uuid
                    })
                    .cloned()
                    .collect()
            }))
        })
    }

    fn current_primary_epoch<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<Uuid>, String>> {
        Box::pin(async move {
            self.with(|state| match &state.fail_current_primary_epoch {
                Some(error) => Err(error.clone()),
                None => Ok(state.primaries.get(&user_uuid).copied()),
            })
        })
    }

    fn active_devices<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2ActiveDevice>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .records
                    .iter()
                    .filter(|record| {
                        record.user_uuid == user_uuid
                            && record.key_epoch_id == key_epoch_id
                            && record.is_active()
                    })
                    .map(active_of)
                    .collect()
            }))
        })
    }

    fn active_devices_outside_epoch<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2ActiveDevice>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .records
                    .iter()
                    .filter(|record| {
                        record.user_uuid == user_uuid
                            && record.key_epoch_id != key_epoch_id
                            && record.is_active()
                    })
                    .map(active_of)
                    .collect()
            }))
        })
    }

    fn epoch_identity<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2EpochIdentity>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| state.identities.get(&(user_uuid, key_epoch_id)).cloned()))
        })
    }

    fn retained_bundle<'a>(
        &'a self,
        key: FscpV2LeaseKey,
        bundle_revision: u64,
    ) -> BoxFuture<'a, Result<Option<FscpV2RetainedBundle>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .retained
                    .get(&(
                        key.user_uuid,
                        key.key_epoch_id,
                        key.device_uuid,
                        bundle_revision,
                    ))
                    .cloned()
            }))
        })
    }

    fn lease<'a>(
        &'a self,
        key: FscpV2LeaseKey,
        pre_key_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2LeaseRow>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .leases
                    .get(&(key.user_uuid, key.key_epoch_id, key.device_uuid, pre_key_id))
                    .cloned()
            }))
        })
    }

    fn reserve_lease<'a>(
        &'a self,
        request: FscpV2ReserveLease,
    ) -> BoxFuture<'a, Result<FscpV2ReserveOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                for row in state.leases.values_mut() {
                    if row.state == PreKeyStateV2::Reserved
                        && row
                            .expires_at
                            .is_some_and(|expires_at| expires_at <= request.now)
                    {
                        row.state = PreKeyStateV2::Discarded;
                    }
                }
                // Publish-scope: `available` вне текущего пула больше не выдаётся.
                for (key, row) in state.leases.iter_mut() {
                    if key.0 == request.target.user_uuid
                        && key.1 == request.target.key_epoch_id
                        && key.2 == request.target.device_uuid
                        && row.state == PreKeyStateV2::Available
                        && !request.candidate_pre_key_ids.contains(&key.3)
                    {
                        row.state = PreKeyStateV2::Discarded;
                    }
                }
                if let Some(existing) = state
                    .leases
                    .values()
                    .find(|row| row.lease_id == Some(request.lease_id))
                {
                    let same_target =
                        existing.recipient_device_key_id == request.recipient_device_key_id;
                    let live = existing.state == PreKeyStateV2::Reserved
                        && existing.reserved_by_device_uuid == Some(request.requesting_device_uuid)
                        && existing
                            .expires_at
                            .is_some_and(|expires_at| expires_at > request.now);
                    let Some(expires_at) = existing.expires_at.filter(|_| same_target && live)
                    else {
                        return FscpV2ReserveOutcome::LeaseIdConflict;
                    };
                    return FscpV2ReserveOutcome::AlreadyReserved {
                        pre_key_id: existing.pre_key_id,
                        expires_at,
                    };
                }
                for pre_key_id in &request.candidate_pre_key_ids {
                    state
                        .leases
                        .entry((
                            request.target.user_uuid,
                            request.target.key_epoch_id,
                            request.target.device_uuid,
                            *pre_key_id,
                        ))
                        .or_insert_with(|| FscpV2LeaseRow {
                            pre_key_id: *pre_key_id,
                            recipient_device_key_id: request.recipient_device_key_id,
                            state: PreKeyStateV2::Available,
                            lease_id: None,
                            reserved_by_device_uuid: None,
                            expires_at: None,
                            consumed_sender_device_uuid: None,
                            consumed_session_id: None,
                        });
                }
                let picked = state
                    .leases
                    .iter()
                    .find(|(key, row)| {
                        key.0 == request.target.user_uuid
                            && key.1 == request.target.key_epoch_id
                            && key.2 == request.target.device_uuid
                            && row.state == PreKeyStateV2::Available
                            && request.candidate_pre_key_ids.contains(&key.3)
                    })
                    .map(|(key, _)| key.3);
                let Some(pre_key_id) = picked else {
                    return FscpV2ReserveOutcome::Exhausted;
                };
                let row = state
                    .leases
                    .get_mut(&(
                        request.target.user_uuid,
                        request.target.key_epoch_id,
                        request.target.device_uuid,
                        pre_key_id,
                    ))
                    .expect("available row");
                row.state = PreKeyStateV2::Reserved;
                row.lease_id = Some(request.lease_id);
                row.reserved_by_device_uuid = Some(request.requesting_device_uuid);
                row.expires_at = Some(request.expires_at);
                FscpV2ReserveOutcome::Reserved {
                    pre_key_id,
                    expires_at: request.expires_at,
                }
            }))
        })
    }

    fn persist_accepted_send<'a>(
        &'a self,
        accepted: FscpV2AcceptedSend,
    ) -> BoxFuture<'a, Result<FscpV2PersistOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                let replay_key = (accepted.sender_user_uuid, accepted.wire_message_uuid);
                if let Some(stored) = state.stored.get(&replay_key) {
                    return if stored.wire_sha256 == accepted.wire_sha256 {
                        FscpV2PersistOutcome::ExactReplay(stored.clone())
                    } else {
                        FscpV2PersistOutcome::MessageUuidConflict
                    };
                }
                if let Some(stored) = state.race_replay_on_persist.clone() {
                    state.stored.insert(replay_key, stored.clone());
                    return FscpV2PersistOutcome::ExactReplay(stored);
                }
                let persist_now = state.persist_now.unwrap_or(accepted.now);
                // Сначала проверка всех OPK, затем мутация — как в PostgreSQL-сторе.
                let mut to_consume = Vec::new();
                let mut expired = false;
                for pre_key in &accepted.pre_keys {
                    let key = (
                        pre_key.key.user_uuid,
                        pre_key.key.key_epoch_id,
                        pre_key.key.device_uuid,
                        pre_key.pre_key_id,
                    );
                    let Some(row) = state.leases.get(&key) else {
                        return FscpV2PersistOutcome::LeaseConflict;
                    };
                    match row.state {
                        PreKeyStateV2::Reserved => {
                            if row.reserved_by_device_uuid != Some(pre_key.sender_device_uuid) {
                                return FscpV2PersistOutcome::LeaseConflict;
                            }
                            if !row
                                .expires_at
                                .is_some_and(|expires_at| expires_at > persist_now)
                            {
                                expired = true;
                                continue;
                            }
                            to_consume.push(pre_key);
                        }
                        PreKeyStateV2::Consumed => {
                            if row.consumed_sender_device_uuid != Some(pre_key.sender_device_uuid)
                                || row.consumed_session_id.as_deref()
                                    != Some(pre_key.session_id_base64_url.as_str())
                            {
                                return FscpV2PersistOutcome::LeaseConflict;
                            }
                        }
                        PreKeyStateV2::Available | PreKeyStateV2::Discarded => {
                            return FscpV2PersistOutcome::LeaseConflict;
                        }
                    }
                }
                if expired {
                    for row in state.leases.values_mut() {
                        if row.state == PreKeyStateV2::Reserved
                            && row
                                .expires_at
                                .is_some_and(|expires_at| expires_at <= persist_now)
                        {
                            row.state = PreKeyStateV2::Discarded;
                        }
                    }
                    return FscpV2PersistOutcome::LeaseExpired;
                }
                for pre_key in to_consume {
                    let key = (
                        pre_key.key.user_uuid,
                        pre_key.key.key_epoch_id,
                        pre_key.key.device_uuid,
                        pre_key.pre_key_id,
                    );
                    let row = state.leases.get_mut(&key).expect("reserved row");
                    row.state = PreKeyStateV2::Consumed;
                    row.consumed_sender_device_uuid = Some(pre_key.sender_device_uuid);
                    row.consumed_session_id = Some(pre_key.session_id_base64_url.clone());
                }
                let persisted_message_uuid = Uuid::now_v7();
                let created_at = accepted.now;
                let stored = FscpV2StoredSend {
                    wire_sha256: accepted.wire_sha256,
                    persisted_message_uuid,
                    receiver_user_uuid: accepted.receiver_user_uuid,
                    created_at,
                    encrypted_for_sender: accepted.encrypted_for_sender.clone(),
                };
                let encrypted_for_sender = stored.encrypted_for_sender.clone();
                state.stored.insert(replay_key, stored);
                state.messages.push(accepted);
                FscpV2PersistOutcome::Stored {
                    persisted_message_uuid,
                    created_at,
                    encrypted_for_sender,
                }
            }))
        })
    }

    fn discard_expired_reserved<'a>(
        &'a self,
        now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<u64, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                let mut discarded = 0_u64;
                for row in state.leases.values_mut() {
                    if row.state == PreKeyStateV2::Reserved
                        && row.expires_at.is_some_and(|expires_at| expires_at <= now)
                    {
                        row.state = PreKeyStateV2::Discarded;
                        discarded += 1;
                    }
                }
                discarded
            }))
        })
    }

    // ── Lifecycle: in-memory копия CAS-правил PostgreSQL-store ──────────────

    fn account_state<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2AccountState>, String>> {
        Box::pin(async move { Ok(self.with(|state| state.accounts.get(&user_uuid).cloned())) })
    }

    fn epoch_records<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2EpochRecord>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .epochs
                    .iter()
                    .filter(|epoch| epoch_user(state, epoch) == user_uuid)
                    .cloned()
                    .collect()
            }))
        })
    }

    fn key_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredKeyBackup>, String>> {
        Box::pin(async move { Ok(self.with(|state| state.key_backups.get(&user_uuid).cloned())) })
    }

    fn recovery_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredRecoveryBackup>, String>> {
        Box::pin(
            async move { Ok(self.with(|state| state.recovery_backups.get(&user_uuid).cloned())) },
        )
    }

    fn history_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredHistoryBackup>, String>> {
        Box::pin(
            async move { Ok(self.with(|state| state.history_backups.get(&user_uuid).cloned())) },
        )
    }

    fn put_history_backup<'a>(
        &'a self,
        write: FscpV2HistoryBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2HistoryWriteOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                let stored_revision = state
                    .history_backups
                    .get(&write.user_uuid)
                    .map(|stored| stored.history_revision)
                    .unwrap_or(0);
                if write.history_revision != stored_revision + 1 {
                    return FscpV2HistoryWriteOutcome::RevisionConflict;
                }
                state.history_backups.insert(
                    write.user_uuid,
                    FscpV2StoredHistoryBackup {
                        history_revision: write.history_revision,
                        record_canonical_json: write.record_canonical_json,
                    },
                );
                FscpV2HistoryWriteOutcome::Written
            }))
        })
    }

    fn put_key_backup<'a>(
        &'a self,
        write: FscpV2KeyBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2WriteOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                let Some(primary_index) = state.epochs.iter().position(|epoch| {
                    state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                        && epoch.key_epoch_id == write.primary_key_epoch_id
                        && epoch.is_primary
                }) else {
                    return FscpV2WriteOutcome::EpochMismatch;
                };
                if write.backup_revision < state.epochs[primary_index].last_backup_revision {
                    return FscpV2WriteOutcome::RevisionBelowWatermark;
                }
                let stored_revision = state
                    .key_backups
                    .get(&write.user_uuid)
                    .map(|stored| stored.backup_revision)
                    .unwrap_or(0);
                if write.backup_revision != stored_revision + 1 {
                    return FscpV2WriteOutcome::RevisionConflict;
                }
                for identity in &write.identities {
                    let existing = state.epochs.iter().find(|epoch| {
                        state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                            && epoch.key_epoch_id == identity.key_epoch_id
                    });
                    if let Some(existing) = existing
                        && (existing.ed25519_public_key_base64_url
                            != identity.ed25519_public_key_base64_url
                            || existing.ml_dsa65_public_key_base64_url
                                != identity.ml_dsa65_public_key_base64_url)
                    {
                        return FscpV2WriteOutcome::IdentityConflict;
                    }
                }
                for identity in &write.identities {
                    let known = state.epochs.iter().any(|epoch| {
                        state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                            && epoch.key_epoch_id == identity.key_epoch_id
                    });
                    if known {
                        continue;
                    }
                    seed_epoch(
                        state,
                        write.user_uuid,
                        FscpV2EpochRecord {
                            key_epoch_id: identity.key_epoch_id,
                            status: identity.status,
                            is_primary: false,
                            ed25519_public_key_base64_url: identity
                                .ed25519_public_key_base64_url
                                .clone(),
                            ml_dsa65_public_key_base64_url: identity
                                .ml_dsa65_public_key_base64_url
                                .clone(),
                            last_backup_revision: 0,
                            last_recovery_revision: 0,
                            updated_at: write.now,
                        },
                    );
                }
                state.epochs[primary_index].last_backup_revision = write.backup_revision;
                state.epochs[primary_index].updated_at = write.now;
                state.key_backups.insert(
                    write.user_uuid,
                    FscpV2StoredKeyBackup {
                        primary_key_epoch_id: write.primary_key_epoch_id,
                        backup_key_id: write.backup_key_id,
                        backup_revision: write.backup_revision,
                        epoch_set_revision: write.epoch_set_revision,
                        epoch_set_hash_base64_url: write.epoch_set_hash_base64_url,
                        record_canonical_json: write.record_canonical_json,
                    },
                );
                FscpV2WriteOutcome::Written
            }))
        })
    }

    fn put_recovery_backup<'a>(
        &'a self,
        write: FscpV2RecoveryBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2WriteOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                let Some(primary_index) = state.epochs.iter().position(|epoch| {
                    state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                        && epoch.key_epoch_id == write.primary_key_epoch_id
                        && epoch.is_primary
                }) else {
                    return FscpV2WriteOutcome::EpochMismatch;
                };
                if write.recovery_revision < state.epochs[primary_index].last_recovery_revision {
                    return FscpV2WriteOutcome::RevisionBelowWatermark;
                }
                let stored_revision = state
                    .recovery_backups
                    .get(&write.user_uuid)
                    .map(|stored| stored.recovery_revision)
                    .unwrap_or(0);
                if write.recovery_revision != stored_revision + 1 {
                    return FscpV2WriteOutcome::RevisionConflict;
                }
                state.epochs[primary_index].last_recovery_revision = write.recovery_revision;
                state.epochs[primary_index].updated_at = write.now;
                state.recovery_backups.insert(
                    write.user_uuid,
                    FscpV2StoredRecoveryBackup {
                        primary_key_epoch_id: write.primary_key_epoch_id,
                        recovery_key_id: write.recovery_key_id,
                        recovery_revision: write.recovery_revision,
                        epoch_set_revision: write.epoch_set_revision,
                        epoch_set_hash_base64_url: write.epoch_set_hash_base64_url,
                        record_canonical_json: write.record_canonical_json,
                        used_at: None,
                        updated_at: write.now,
                    },
                );
                FscpV2WriteOutcome::Written
            }))
        })
    }

    fn create_epoch<'a>(
        &'a self,
        write: FscpV2EpochWrite,
    ) -> BoxFuture<'a, Result<FscpV2EpochWriteOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                if let Some(record) = live_idempotency(state, write.idempotency_key, write.now) {
                    if record.user_uuid != write.user_uuid
                        || record.operation != EPOCHS_V2_IDEMPOTENCY_SCOPE
                        || !record
                            .body_hash
                            .eq_ignore_ascii_case(&write.idempotency_body_hash)
                    {
                        return FscpV2EpochWriteOutcome::NotAllowed;
                    }
                    return FscpV2EpochWriteOutcome::Idempotent;
                }
                // CAS предусловия FSM до записей: fake не транзакционен, отказ не
                // должен оставлять epoch/backup/device (в PG tx откатывается).
                if let Some(transition) = write.state_transition.as_ref()
                    && !can_apply_state_transition(state, write.user_uuid, transition)
                {
                    return FscpV2EpochWriteOutcome::NotAllowed;
                }
                let existing_primary_index = state.epochs.iter().position(|epoch| {
                    state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                        && epoch.is_primary
                });
                let existing_primary =
                    existing_primary_index.map(|index| state.epochs[index].key_epoch_id);
                if existing_primary != write.previous_primary {
                    return FscpV2EpochWriteOutcome::NotAllowed;
                }
                if state.epochs.iter().any(|epoch| {
                    state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                        && epoch.key_epoch_id == write.new_key_epoch_id
                }) {
                    return FscpV2EpochWriteOutcome::NotAllowed;
                }
                if let Some(previous) = write.previous_primary {
                    let previous_index = state.epochs.iter().position(|epoch| {
                        state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                            && epoch.key_epoch_id == previous
                    });
                    if let Some(index) = previous_index {
                        state.epochs[index].is_primary = false;
                        state.epochs[index].status = EpochStatusV2::Locked;
                        state.epochs[index].updated_at = write.now;
                    }
                    for record in state.records.iter_mut() {
                        if record.user_uuid == write.user_uuid
                            && record.key_epoch_id == previous
                            && record.status != DeviceKeyStatusV2::Revoked
                        {
                            record.status = DeviceKeyStatusV2::Revoked;
                        }
                    }
                }
                seed_epoch(
                    state,
                    write.user_uuid,
                    FscpV2EpochRecord {
                        key_epoch_id: write.new_key_epoch_id,
                        status: EpochStatusV2::Active,
                        is_primary: true,
                        ed25519_public_key_base64_url: write
                            .new_identity
                            .ed25519_public_key_base64_url
                            .clone(),
                        ml_dsa65_public_key_base64_url: write
                            .new_identity
                            .ml_dsa65_public_key_base64_url
                            .clone(),
                        last_backup_revision: write.backup.backup_revision,
                        last_recovery_revision: 0,
                        updated_at: write.now,
                    },
                );
                // The PG store reads the epoch identity from the epoch row; the
                // fake keeps it in its own map, so the insert must mirror it.
                state.identities.insert(
                    (write.user_uuid, write.new_key_epoch_id),
                    FscpV2EpochIdentity {
                        ed25519_public_key_base64_url: write
                            .new_identity
                            .ed25519_public_key_base64_url
                            .clone(),
                        ml_dsa65_public_key_base64_url: write
                            .new_identity
                            .ml_dsa65_public_key_base64_url
                            .clone(),
                    },
                );
                state.records.push(FscpV2DeviceRecord {
                    user_uuid: write.user_uuid,
                    key_epoch_id: write.new_key_epoch_id,
                    device_uuid: write.genesis_device.device_uuid,
                    device_key_id: write.genesis_device.device_key_id,
                    status: DeviceKeyStatusV2::Active,
                    bundle_revision: write.genesis_device.bundle_revision,
                    bundle_canonical_json: write.genesis_device.bundle_canonical_json,
                    account_identity_ed25519_public_key_base64_url: Some(
                        write.new_identity.ed25519_public_key_base64_url.clone(),
                    ),
                    account_identity_ml_dsa65_public_key_base64_url: Some(
                        write.new_identity.ml_dsa65_public_key_base64_url.clone(),
                    ),
                });
                state.key_backups.insert(
                    write.user_uuid,
                    FscpV2StoredKeyBackup {
                        primary_key_epoch_id: write.backup.primary_key_epoch_id,
                        backup_key_id: write.backup.backup_key_id,
                        backup_revision: write.backup.backup_revision,
                        epoch_set_revision: write.backup.epoch_set_revision,
                        epoch_set_hash_base64_url: write.backup.epoch_set_hash_base64_url,
                        record_canonical_json: write.backup.record_canonical_json,
                    },
                );
                state.idempotency.insert(
                    write.idempotency_key,
                    FakeIdempotencyRecord {
                        user_uuid: write.user_uuid,
                        operation: EPOCHS_V2_IDEMPOTENCY_SCOPE.to_string(),
                        body_hash: write.idempotency_body_hash,
                        expires_at: write.now + Duration::hours(24),
                    },
                );
                if let Some(transition) = write.state_transition.as_ref() {
                    apply_state_transition(state, write.user_uuid, transition);
                }
                FscpV2EpochWriteOutcome::Created
            }))
        })
    }

    fn unlock_complete<'a>(
        &'a self,
        write: FscpV2UnlockWrite,
    ) -> BoxFuture<'a, Result<FscpV2UnlockWriteOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                if let Some(record) = live_idempotency(state, write.idempotency_key, write.now) {
                    if record.user_uuid != write.user_uuid
                        || record.operation != UNLOCK_V2_IDEMPOTENCY_SCOPE
                        || !record
                            .body_hash
                            .eq_ignore_ascii_case(&write.idempotency_body_hash)
                    {
                        return FscpV2UnlockWriteOutcome::RevisionConflict;
                    }
                    return FscpV2UnlockWriteOutcome::Idempotent;
                }
                // CAS предусловия FSM до записей: fake не транзакционен, отказ не
                // должен оставлять epoch/backup/identity (в PG tx откатывается).
                if let Some(transition) = write.state_transition.as_ref()
                    && !can_apply_state_transition(state, write.user_uuid, transition)
                {
                    return FscpV2UnlockWriteOutcome::StateConflict;
                }
                let Some(challenge) = state.unlock_challenges.get(&write.challenge_id) else {
                    return FscpV2UnlockWriteOutcome::ChallengeExpiredOrUsed;
                };
                if challenge.user_uuid != write.user_uuid
                    || challenge.is_used
                    || write.now > challenge.expires_at
                    || challenge.reset_request_id != write.reset_request_id
                {
                    return FscpV2UnlockWriteOutcome::ChallengeExpiredOrUsed;
                }
                let primary_index = state.epochs.iter().position(|epoch| {
                    state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                        && epoch.is_primary
                });
                let watermark = primary_index
                    .map(|index| state.epochs[index].last_backup_revision)
                    .unwrap_or(0);
                if let Some(index) = primary_index
                    && state.epochs[index].key_epoch_id != write.backup.primary_key_epoch_id
                {
                    return FscpV2UnlockWriteOutcome::EpochMismatch;
                }
                if write.backup.backup_revision < watermark {
                    return FscpV2UnlockWriteOutcome::RevisionBelowWatermark;
                }
                let stored_revision = state
                    .key_backups
                    .get(&write.user_uuid)
                    .map(|stored| stored.backup_revision)
                    .unwrap_or(0);
                if write.backup.backup_revision != stored_revision + 1 {
                    return FscpV2UnlockWriteOutcome::RevisionConflict;
                }
                for identity in &write.identities {
                    let existing = state.epochs.iter().find(|epoch| {
                        state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                            && epoch.key_epoch_id == identity.key_epoch_id
                    });
                    if let Some(existing) = existing
                        && (existing.ed25519_public_key_base64_url
                            != identity.ed25519_public_key_base64_url
                            || existing.ml_dsa65_public_key_base64_url
                                != identity.ml_dsa65_public_key_base64_url)
                    {
                        return FscpV2UnlockWriteOutcome::IdentityConflict;
                    }
                }
                for identity in &write.identities {
                    let known = state.epochs.iter().any(|epoch| {
                        state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                            && epoch.key_epoch_id == identity.key_epoch_id
                    });
                    if known {
                        continue;
                    }
                    seed_epoch(
                        state,
                        write.user_uuid,
                        FscpV2EpochRecord {
                            key_epoch_id: identity.key_epoch_id,
                            status: identity.status,
                            is_primary: identity.key_epoch_id == write.backup.primary_key_epoch_id,
                            ed25519_public_key_base64_url: identity
                                .ed25519_public_key_base64_url
                                .clone(),
                            ml_dsa65_public_key_base64_url: identity
                                .ml_dsa65_public_key_base64_url
                                .clone(),
                            last_backup_revision: 0,
                            last_recovery_revision: 0,
                            updated_at: write.now,
                        },
                    );
                }
                if let Some(index) = state.epochs.iter().position(|epoch| {
                    state.epoch_owners.get(&epoch.key_epoch_id) == Some(&write.user_uuid)
                        && epoch.key_epoch_id == write.backup.primary_key_epoch_id
                }) {
                    state.epochs[index].is_primary = true;
                    state.epochs[index].last_backup_revision = write.backup.backup_revision;
                    state.epochs[index].updated_at = write.now;
                }
                state.key_backups.insert(
                    write.user_uuid,
                    FscpV2StoredKeyBackup {
                        primary_key_epoch_id: write.backup.primary_key_epoch_id,
                        backup_key_id: write.backup.backup_key_id,
                        backup_revision: write.backup.backup_revision,
                        epoch_set_revision: write.backup.epoch_set_revision,
                        epoch_set_hash_base64_url: write.backup.epoch_set_hash_base64_url,
                        record_canonical_json: write.backup.record_canonical_json,
                    },
                );
                state.idempotency.insert(
                    write.idempotency_key,
                    FakeIdempotencyRecord {
                        user_uuid: write.user_uuid,
                        operation: UNLOCK_V2_IDEMPOTENCY_SCOPE.to_string(),
                        body_hash: write.idempotency_body_hash,
                        expires_at: write.now + Duration::hours(24),
                    },
                );
                if let Some(transition) = write.state_transition.as_ref() {
                    apply_state_transition(state, write.user_uuid, transition);
                }
                if let Some(challenge) = state.unlock_challenges.get_mut(&write.challenge_id) {
                    challenge.is_used = true;
                }
                FscpV2UnlockWriteOutcome::Written
            }))
        })
    }

    fn idempotency<'a>(
        &'a self,
        user_uuid: Uuid,
        idempotency_key: Uuid,
        operation: &'a str,
        body_hash: &'a str,
        now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<FscpV2Idempotency, String>> {
        Box::pin(async move {
            Ok(self.with(
                |state| match live_idempotency(state, idempotency_key, now) {
                    None => FscpV2Idempotency::NotSeen,
                    Some(record) => {
                        if record.user_uuid == user_uuid
                            && record.operation == operation
                            && record.body_hash.eq_ignore_ascii_case(body_hash)
                        {
                            FscpV2Idempotency::Replay
                        } else {
                            FscpV2Idempotency::Conflict
                        }
                    }
                },
            ))
        })
    }

    fn pending_devices<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2PendingDevice>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .records
                    .iter()
                    .filter(|record| {
                        record.user_uuid == user_uuid
                            && record.key_epoch_id == key_epoch_id
                            && record.status == DeviceKeyStatusV2::Pending
                    })
                    .map(|record| FscpV2PendingDevice {
                        device_uuid: record.device_uuid,
                        created_at: state
                            .pending_created
                            .get(&(record.user_uuid, record.key_epoch_id, record.device_uuid))
                            .copied()
                            .unwrap_or_else(now),
                    })
                    .collect()
            }))
        })
    }

    fn put_device_bundle<'a>(
        &'a self,
        write: FscpV2DeviceBundleWrite,
    ) -> BoxFuture<'a, Result<FscpV2DeviceBundleOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                let ttl = Duration::seconds(
                    i64::try_from(FSCP_V2_PENDING_DEVICE_TTL_SECONDS).expect("ttl"),
                );
                for device in &write.reap {
                    let created = state
                        .pending_created
                        .get(&(write.user_uuid, write.key_epoch_id, *device))
                        .copied()
                        .unwrap_or_else(now);
                    if created + ttl <= write.now {
                        state.records.retain(|record| {
                            !(record.user_uuid == write.user_uuid
                                && record.key_epoch_id == write.key_epoch_id
                                && record.device_uuid == *device
                                && record.status == DeviceKeyStatusV2::Pending)
                        });
                        state.pending_created.remove(&(
                            write.user_uuid,
                            write.key_epoch_id,
                            *device,
                        ));
                    }
                }
                let existing_index = state.records.iter().position(|record| {
                    record.user_uuid == write.user_uuid
                        && record.key_epoch_id == write.key_epoch_id
                        && record.device_uuid == write.device_uuid
                });
                match (existing_index, write.active) {
                    (None, true) => FscpV2DeviceBundleOutcome::EnrollmentRequired,
                    (None, false) => {
                        if write.bundle_revision != 1 {
                            return FscpV2DeviceBundleOutcome::RevisionConflict;
                        }
                        let live = state
                            .records
                            .iter()
                            .filter(|record| {
                                record.user_uuid == write.user_uuid
                                    && record.key_epoch_id == write.key_epoch_id
                                    && record.status == DeviceKeyStatusV2::Pending
                            })
                            .filter(|record| {
                                state
                                    .pending_created
                                    .get(&(
                                        record.user_uuid,
                                        record.key_epoch_id,
                                        record.device_uuid,
                                    ))
                                    .is_none_or(|created| *created + ttl > write.now)
                            })
                            .count();
                        if live >= FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH {
                            return FscpV2DeviceBundleOutcome::PendingLimitExceeded;
                        }
                        state.records.push(FscpV2DeviceRecord {
                            user_uuid: write.user_uuid,
                            key_epoch_id: write.key_epoch_id,
                            device_uuid: write.device_uuid,
                            device_key_id: write.device_key_id,
                            status: DeviceKeyStatusV2::Pending,
                            bundle_revision: write.bundle_revision,
                            bundle_canonical_json: write.bundle_canonical_json,
                            account_identity_ed25519_public_key_base64_url: None,
                            account_identity_ml_dsa65_public_key_base64_url: None,
                        });
                        state.pending_created.insert(
                            (write.user_uuid, write.key_epoch_id, write.device_uuid),
                            write.now,
                        );
                        FscpV2DeviceBundleOutcome::Written
                    }
                    (Some(index), false) => {
                        let _ = index;
                        FscpV2DeviceBundleOutcome::RevisionConflict
                    }
                    (Some(index), true) => {
                        let record = &state.records[index];
                        if record.device_key_id != write.device_key_id
                            || record.status == DeviceKeyStatusV2::Revoked
                        {
                            return FscpV2DeviceBundleOutcome::RevisionConflict;
                        }
                        if record.status == DeviceKeyStatusV2::Pending {
                            if write.bundle_revision != record.bundle_revision {
                                return FscpV2DeviceBundleOutcome::RevisionConflict;
                            }
                            let active = state
                                .records
                                .iter()
                                .filter(|record| {
                                    record.user_uuid == write.user_uuid
                                        && record.key_epoch_id == write.key_epoch_id
                                        && record.status == DeviceKeyStatusV2::Active
                                })
                                .count();
                            if active >= FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH {
                                return FscpV2DeviceBundleOutcome::PendingLimitExceeded;
                            }
                            let key = (write.user_uuid, write.key_epoch_id, write.device_uuid);
                            let approval_ok = state.approvals.get(&key).is_some_and(|approval| {
                                let approved = (
                                    approval
                                        .new_device_signing_ed25519_public_key_base64_url
                                        .clone(),
                                    approval
                                        .new_device_signing_ml_dsa65_public_key_base64_url
                                        .clone(),
                                );
                                let bundle = registry::bundle_value(&write.bundle_canonical_json)
                                    .expect("bundle json");
                                let (ed25519, ml_dsa) =
                                    registry::bundle_signing_keys(&bundle).expect("bundle keys");
                                approval.device_key_id == write.device_key_id
                                    && ed25519
                                        == decode_base64url_strict_v2(&approved.0)
                                            .unwrap_or_default()
                                    && ml_dsa
                                        == decode_base64url_strict_v2(&approved.1)
                                            .unwrap_or_default()
                                    && write.account_identity.is_some()
                            });
                            if !approval_ok
                                && !(write.allow_unapproved_activation
                                    && write.account_identity.is_some())
                            {
                                return FscpV2DeviceBundleOutcome::ApprovalMissing;
                            }
                        } else if write.bundle_revision != record.bundle_revision + 1 {
                            return FscpV2DeviceBundleOutcome::RevisionConflict;
                        } else {
                            state.retained.insert(
                                (
                                    write.user_uuid,
                                    write.key_epoch_id,
                                    write.device_uuid,
                                    record.bundle_revision,
                                ),
                                FscpV2RetainedBundle {
                                    bundle_canonical_json: record.bundle_canonical_json.clone(),
                                    accepted_at: write.now,
                                },
                            );
                        }
                        let identity = write.account_identity.clone();
                        let record = &mut state.records[index];
                        record.status = DeviceKeyStatusV2::Active;
                        record.bundle_revision = write.bundle_revision;
                        record.bundle_canonical_json = write.bundle_canonical_json;
                        record.account_identity_ed25519_public_key_base64_url = identity
                            .as_ref()
                            .map(|identity| identity.ed25519_public_key_base64_url.clone());
                        record.account_identity_ml_dsa65_public_key_base64_url =
                            identity.map(|identity| identity.ml_dsa65_public_key_base64_url);
                        state.pending_created.remove(&(
                            write.user_uuid,
                            write.key_epoch_id,
                            write.device_uuid,
                        ));
                        FscpV2DeviceBundleOutcome::Written
                    }
                }
            }))
        })
    }

    fn approve_device<'a>(
        &'a self,
        write: FscpV2ApproveWrite,
    ) -> BoxFuture<'a, Result<FscpV2ApproveOutcome, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                let Some(record) = state.records.iter().find(|record| {
                    record.user_uuid == write.user_uuid
                        && record.key_epoch_id == write.key_epoch_id
                        && record.device_uuid == write.device_uuid
                }) else {
                    return FscpV2ApproveOutcome::ApprovalConflict;
                };
                if record.status == DeviceKeyStatusV2::Active {
                    return FscpV2ApproveOutcome::AlreadyActive;
                }
                if record.status == DeviceKeyStatusV2::Revoked
                    || record.device_key_id != write.device_key_id
                {
                    return FscpV2ApproveOutcome::ApprovalConflict;
                }
                let key = (write.user_uuid, write.key_epoch_id, write.device_uuid);
                if let Some(existing) = state.approvals.get(&key) {
                    let same = existing.device_key_id == write.device_key_id
                        && existing.approving_device_uuid == write.approving_device_uuid
                        && existing.new_device_signing_ed25519_public_key_base64_url
                            == write.new_device_signing_ed25519_public_key_base64_url
                        && existing.new_device_signing_ml_dsa65_public_key_base64_url
                            == write.new_device_signing_ml_dsa65_public_key_base64_url;
                    return if same {
                        FscpV2ApproveOutcome::Recorded
                    } else {
                        FscpV2ApproveOutcome::ApprovalConflict
                    };
                }
                state.approvals.insert(key, write);
                FscpV2ApproveOutcome::Recorded
            }))
        })
    }

    fn device_approval<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredApproval>, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                let primary = state
                    .epochs
                    .iter()
                    .find(|epoch| {
                        state.epoch_owners.get(&epoch.key_epoch_id) == Some(&user_uuid)
                            && epoch.is_primary
                    })
                    .map(|epoch| epoch.key_epoch_id);
                state
                    .approvals
                    .iter()
                    .filter(|((user, _, device), _)| *user == user_uuid && *device == device_uuid)
                    .max_by_key(|((_, epoch, _), write)| (primary == Some(*epoch), write.now))
                    .map(|((_, epoch, _), write)| FscpV2StoredApproval {
                        key_epoch_id: *epoch,
                        device_key_id: write.device_key_id,
                        approving_device_uuid: write.approving_device_uuid,
                        new_device_signing_ed25519_public_key_base64_url: write
                            .new_device_signing_ed25519_public_key_base64_url
                            .clone(),
                        new_device_signing_ml_dsa65_public_key_base64_url: write
                            .new_device_signing_ml_dsa65_public_key_base64_url
                            .clone(),
                        approval_signature_base64_url: write.approval_signature_base64_url.clone(),
                        approval_ml_dsa65_signature_base64_url: write
                            .approval_ml_dsa65_signature_base64_url
                            .clone(),
                        approved_at: write.now,
                    })
            }))
        })
    }

    fn store_recovery_envelope_v2<'a>(
        &'a self,
        write: FscpV2D2dEnvelopeWrite,
    ) -> BoxFuture<'a, Result<OffsetDateTime, FscpV2D2dStoreError>> {
        Box::pin(async move {
            let now = self
                .with(|state| state.d2d_now)
                .unwrap_or_else(OffsetDateTime::now_utc);
            let mut outcome = Err(FscpV2D2dStoreError::Internal("unset".into()));
            self.with(|state| {
                let key = (
                    write.user_uuid,
                    write.key_epoch_id,
                    write.target_device_uuid,
                );
                if let Some(existing) = state.envelopes.get(&key).cloned()
                    && existing.expires_at > now
                    && existing.recovery_request_id == write.recovery_request_id
                {
                    let same = state
                        .envelope_bodies
                        .get(&write.recovery_request_id)
                        .is_some_and(|body| body == &write.envelope_canonical_json);
                    outcome = if same {
                        if write.trusted_device_approval_token.is_some()
                            && existing.trusted_device_approval_token
                                != write.trusted_device_approval_token
                        {
                            let mut updated = existing.clone();
                            updated.trusted_device_approval_token =
                                write.trusted_device_approval_token.clone();
                            state.envelopes.insert(key, updated);
                        }
                        Ok(existing.expires_at)
                    } else {
                        Err(FscpV2D2dStoreError::SubsetConflict)
                    };
                    return;
                }
                let expires_at = now + Duration::minutes(15);
                state.envelope_bodies.insert(
                    write.recovery_request_id,
                    write.envelope_canonical_json.clone(),
                );
                state.envelopes.insert(
                    key,
                    FscpV2StoredD2dEnvelope {
                        source_device_uuid: write.source_device_uuid,
                        recovery_request_id: write.recovery_request_id,
                        transferred_key_epoch_ids: write.transferred_key_epoch_ids,
                        envelope_canonical_json: write.envelope_canonical_json,
                        trusted_device_approval_token: write.trusted_device_approval_token,
                        created_at: now,
                        expires_at,
                    },
                );
                outcome = Ok(expires_at);
            });
            outcome
        })
    }

    fn recovery_envelope_v2<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        target_device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredD2dEnvelope>, String>> {
        Box::pin(async move {
            let now = self
                .with(|state| state.d2d_now)
                .unwrap_or_else(OffsetDateTime::now_utc);
            Ok(self.with(|state| {
                state
                    .envelopes
                    .get(&(user_uuid, key_epoch_id, target_device_uuid))
                    .filter(|stored| stored.expires_at > now)
                    .cloned()
            }))
        })
    }

    fn consume_device_request_nonce<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
        nonce_base64_url: &'a str,
        _expires_at: OffsetDateTime,
        _now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state
                    .proof_nonces
                    .insert((user_uuid, device_uuid, nonce_base64_url.to_owned()))
            }))
        })
    }
}

/// Пользователь epoch-строки: `FscpV2EpochRecord` не несёт `userUuid`, fake хранит
/// соответствие отдельно и паникует на незарегистрированной строке.
fn epoch_user(state: &FakeState, epoch: &FscpV2EpochRecord) -> Uuid {
    *state
        .epoch_owners
        .get(&epoch.key_epoch_id)
        .expect("fake epoch owner is registered")
}

/// Зарегистрировать epoch-строку вместе с владельцем (для сидов тестов).
fn seed_epoch(state: &mut FakeState, user_uuid: Uuid, epoch: FscpV2EpochRecord) {
    state.epoch_owners.insert(epoch.key_epoch_id, user_uuid);
    state.epochs.push(epoch);
}

/// Предусловие FSM-перехода (CAS) без записи — зеркало PG `apply_state_transition`.
fn can_apply_state_transition(
    state: &FakeState,
    user_uuid: Uuid,
    transition: &FscpV2StateTransition,
) -> bool {
    match &transition.from {
        None => !state.accounts.contains_key(&user_uuid),
        Some(from) => state
            .accounts
            .get(&user_uuid)
            .is_some_and(|account| account.state == *from),
    }
}

/// Применение FSM-перехода (зеркало PG). Вызывать только после
/// `can_apply_state_transition`: fake не транзакционен, поэтому проверка идёт до
/// записей, а сам переход — после успешных проверок, как commit в PG.
fn apply_state_transition(
    state: &mut FakeState,
    user_uuid: Uuid,
    transition: &FscpV2StateTransition,
) {
    if transition.from.is_none() {
        state.accounts.insert(
            user_uuid,
            FscpV2AccountState {
                state: transition.to.to_string(),
                freeze: false,
            },
        );
    } else if let Some(account) = state.accounts.get_mut(&user_uuid) {
        account.state = transition.to.to_string();
    }
}

fn active_of(record: &FscpV2DeviceRecord) -> FscpV2ActiveDevice {
    FscpV2ActiveDevice {
        user_uuid: record.user_uuid,
        key_epoch_id: record.key_epoch_id,
        device_uuid: record.device_uuid,
        device_key_id: record.device_key_id,
    }
}

// ---------------------------------------------------------------------------
// Send: accepted / replay / registry / freshness / layout
// ---------------------------------------------------------------------------

#[test]
fn accepted_send_persists_and_consumes_the_single_opk() {
    let store = store(base_state());
    let service = send_service(store.clone(), true);
    let accepted = send(&service, &golden_wire(), golden_conversation(), now()).expect("accepted");
    // conversation_uuid из пути совпадает с wire: golden dm(1111,3333).
    assert_eq!(accepted.receiver_user_uuid, RECEIVER);
    assert!(!accepted.replayed);
    assert_eq!(accepted.encrypted_for_sender, golden_wire());
    store.with(|state| {
        assert_eq!(state.messages.len(), 1);
        let row = state
            .leases
            .get(&(RECEIVER, RECEIVER_EPOCH, RECEIVER_DEVICE, RECEIVER_OPK))
            .expect("lease");
        assert_eq!(row.state, PreKeyStateV2::Consumed);
        assert_eq!(row.consumed_sender_device_uuid, Some(SENDER_DEVICE));
        assert_eq!(
            row.consumed_session_id.as_deref(),
            Some(receiver_session_id().as_str())
        );
    });
}

#[test]
fn exact_replay_returns_the_stored_result_before_registry_epoch_and_freshness() {
    let wire = golden_wire();
    let mut state = base_state();
    state.records.clear(); // registry пуст: replay не имеет права его читать
    state.leases.clear(); // OPK state тоже не читается
    state.primaries.clear(); // epoch не читается
    state.stored.insert(
        (
            SENDER,
            parse_fscp2_wire_v2(&wire).expect("parse").message_uuid,
        ),
        FscpV2StoredSend {
            wire_sha256: sha256(&wire),
            persisted_message_uuid: uuid::uuid!("0192f3a4-5b6c-7d8e-9f01-000000000001"),
            receiver_user_uuid: RECEIVER,
            created_at: datetime!(2026-11-01 00:00:00 UTC),
            encrypted_for_sender: wire.clone(),
        },
    );
    let store = store(state);
    let service = send_service(store.clone(), false);
    let accepted = send(
        &service,
        &wire,
        golden_conversation(),
        now() + Duration::hours(48), // stale createdAt: replay его не проверяет
    )
    .expect("stored result");
    assert!(accepted.replayed);
    assert_eq!(
        accepted.message_uuid,
        uuid::uuid!("0192f3a4-5b6c-7d8e-9f01-000000000001")
    );
    assert_eq!(accepted.created_at, datetime!(2026-11-01 00:00:00 UTC));
    store.with(|state| assert!(state.messages.is_empty(), "replay не пишет"));
}

#[test]
fn exact_replay_works_for_a_revoked_sender_device() {
    let wire = golden_wire();
    let mut state = base_state();
    for record in &mut state.records {
        if record.user_uuid == SENDER && record.device_uuid == SENDER_DEVICE {
            record.status = DeviceKeyStatusV2::Revoked;
        }
    }
    state.stored.insert(
        (
            SENDER,
            parse_fscp2_wire_v2(&wire).expect("parse").message_uuid,
        ),
        FscpV2StoredSend {
            wire_sha256: sha256(&wire),
            persisted_message_uuid: Uuid::from_u128(7),
            receiver_user_uuid: RECEIVER,
            created_at: now(),
            encrypted_for_sender: wire.clone(),
        },
    );
    let service = send_service(store(state), true);
    let accepted = send(&service, &wire, golden_conversation(), now()).expect("stored result");
    assert!(accepted.replayed);
}

#[test]
fn pending_sender_exact_replay_returns_the_stored_result_without_state_change() {
    let wire = golden_wire();
    let accepted_store = store(base_state());
    let service = send_service(accepted_store.clone(), true);

    // First acceptance persists the message and consumes the single OPK.
    let stored = send(&service, &wire, golden_conversation(), now()).expect("accepted");
    assert!(!stored.replayed);

    // Re-enrollment leaves the persisted sender device `pending` before approve.
    accepted_store.with(|state| {
        let record = state
            .records
            .iter_mut()
            .find(|record| record.user_uuid == SENDER && record.device_uuid == SENDER_DEVICE)
            .expect("sender device record");
        record.status = DeviceKeyStatusV2::Pending;
    });

    let fingerprint = accepted_store.with(|state| {
        (
            state.records.clone(),
            state.leases.clone(),
            state.stored.clone(),
            state.messages.len(),
        )
    });

    // §7.7: exact replay runs before the active-device registry check.
    let replayed = send(&service, &wire, golden_conversation(), now()).expect("stored result");
    assert!(replayed.replayed, "replay marker");
    assert_eq!(
        replayed,
        FscpV2Accepted {
            replayed: true,
            ..stored.clone()
        }
    );

    assert_eq!(
        fingerprint,
        accepted_store.with(|state| {
            (
                state.records.clone(),
                state.leases.clone(),
                state.stored.clone(),
                state.messages.len(),
            )
        }),
        "exact replay must not mutate the fixture state"
    );
    accepted_store.with(|state| {
        assert_eq!(state.messages.len(), 1, "no second message");
        assert_eq!(state.stored.len(), 1, "no second stored record");
        assert_eq!(state.leases.len(), 1, "no second OPK consumed");
        let lease = state
            .leases
            .get(&(RECEIVER, RECEIVER_EPOCH, RECEIVER_DEVICE, RECEIVER_OPK))
            .expect("receiver OPK lease");
        assert_eq!(lease.state, PreKeyStateV2::Consumed);
        assert_eq!(lease.consumed_sender_device_uuid, Some(SENDER_DEVICE));
    });

    // Same `messageUuid`, different bytes: 409 even from a pending sender device.
    let conflict = mutated_wire(|envelope| {
        envelope["ciphertextBase64Url"] = json!("AAECAwQFBgcICQoLDA0ODw");
    });
    expect_send_code(
        send(&service, &conflict, golden_conversation(), now()),
        FscpV2ErrorCode::WireMessageUuidConflict,
    );

    // Without a stored record the pending sender is rejected on §7.5, before persist.
    let mut pending_state = base_state();
    pending_state
        .records
        .iter_mut()
        .find(|record| record.user_uuid == SENDER && record.device_uuid == SENDER_DEVICE)
        .expect("sender device record")
        .status = DeviceKeyStatusV2::Pending;
    let fresh_service = send_service(store(pending_state), true);
    expect_send_code(
        send(&fresh_service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn same_message_uuid_with_a_different_wire_is_a_conflict() {
    let wire = golden_wire();
    let mut state = base_state();
    state.stored.insert(
        (
            SENDER,
            parse_fscp2_wire_v2(&wire).expect("parse").message_uuid,
        ),
        FscpV2StoredSend {
            wire_sha256: sha256(&wire),
            persisted_message_uuid: Uuid::from_u128(7),
            receiver_user_uuid: RECEIVER,
            created_at: now(),
            encrypted_for_sender: wire.clone(),
        },
    );
    let other_wire = mutated_wire(|envelope| {
        envelope["ciphertextBase64Url"] = json!("AAECAwQFBgcICQoLDA0ODw");
    });
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &other_wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireMessageUuidConflict,
    );
}

#[test]
fn conflicting_wire_with_a_foreign_participant_is_still_uuid_conflict() {
    // §7.7: запись существует, байты другие → 409, и только потом structure/policy.
    let wire = golden_wire();
    let mut state = base_state();
    state.stored.insert(
        (
            SENDER,
            parse_fscp2_wire_v2(&wire).expect("parse").message_uuid,
        ),
        FscpV2StoredSend {
            wire_sha256: sha256(&wire),
            persisted_message_uuid: Uuid::from_u128(7),
            receiver_user_uuid: RECEIVER,
            created_at: now(),
            encrypted_for_sender: wire.clone(),
        },
    );
    let conflicting = mutated_wire(|envelope| {
        envelope["ciphertextBase64Url"] = json!("AAECAwQFBgcICQoLDA0ODw");
        for recipient in envelope["recipients"].as_array_mut().expect("recipients") {
            recipient["userUuid"] = json!("99999999-9999-4999-8999-999999999999");
        }
    });
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &conflicting, golden_conversation(), now()),
        FscpV2ErrorCode::WireMessageUuidConflict,
    );
}

#[test]
fn missing_pending_or_revoked_sender_record_is_malformed() {
    for status in [
        None,
        Some(DeviceKeyStatusV2::Pending),
        Some(DeviceKeyStatusV2::Revoked),
    ] {
        let mut state = base_state();
        state
            .records
            .retain(|record| !(record.user_uuid == SENDER && record.device_uuid == SENDER_DEVICE));
        if let Some(status) = status {
            state.records.push(record(
                SENDER,
                SENDER_EPOCH,
                SENDER_DEVICE,
                SENDER_DEVICE_KEY_ID,
                status,
                1,
                sender_published_bundle(),
            ));
        }
        let service = send_service(store(state), true);
        expect_send_code(
            send(&service, &golden_wire(), golden_conversation(), now()),
            FscpV2ErrorCode::WireMalformedEnvelope,
        );
    }
}

#[test]
fn authenticated_sender_must_match_the_wire() {
    let store = store(base_state());
    let service = send_service(store, true);
    let wire = golden_wire();
    let result = block_on(service.send(RECEIVER, golden_conversation(), &wire, &wire, now()));
    expect_send_code(result, FscpV2ErrorCode::WireMalformedEnvelope);
}

#[test]
fn conversation_uuid_must_match_the_wire_participants() {
    let store = store(base_state());
    let service = send_service(store, true);
    expect_send_code(
        send(&service, &golden_wire(), Uuid::from_u128(42), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn non_current_envelope_epoch_is_malformed() {
    let mut state = base_state();
    state.primaries.insert(SENDER, OTHER_EPOCH);
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn created_at_freshness_is_five_minutes() {
    let store = store(base_state());
    let service = send_service(store.clone(), true);
    let wire = golden_wire();
    let created_at_ms = parse_fscp2_wire_v2(&wire)
        .expect("parse")
        .created_at_unix_millis;
    let at_ms = |millis: i64| {
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
            .expect("timestamp")
    };
    expect_send_code(
        send(
            &service,
            &wire,
            golden_conversation(),
            at_ms(created_at_ms + 300_001),
        ),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
    let accepted = send(
        &service,
        &wire,
        golden_conversation(),
        at_ms(created_at_ms + 299_999),
    )
    .expect("в пределах ±5 минут");
    assert!(!accepted.replayed);
}

#[test]
fn oversized_wire_is_envelope_too_large() {
    let service = send_service(store(base_state()), true);
    let wire = format!("{FSCP_V2_WIRE_PREFIX}{}", "A".repeat(300_001));
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireEnvelopeTooLarge,
    );
}

#[test]
fn more_than_32_recipients_is_recipients_limit_exceeded() {
    let service = send_service(store(base_state()), true);
    let wire = mutated_wire(|envelope| {
        envelope["recipients"] = Value::Array(vec![json!({}); 33]);
    });
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireRecipientsLimitExceeded,
    );
}

#[test]
fn missing_self_copy_is_recipients_incomplete() {
    let service = send_service(store(base_state()), true);
    let wire = mutated_wire(|envelope| {
        envelope["recipients"]
            .as_array_mut()
            .expect("recipients")
            .retain(|recipient| recipient["deviceUuid"] != json!(SELF_DEVICE.to_string()));
    });
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireRecipientsIncomplete,
    );
}

#[test]
fn unknown_or_inactive_recipient_device_is_recipients_incomplete() {
    let service = send_service(store(base_state()), true);
    let wire = mutated_wire(|envelope| {
        let mut extra = envelope["recipients"][1].clone();
        extra["deviceUuid"] = json!("77777777-7777-4777-8777-777777777777");
        extra["recipientDeviceKeyId"] = json!("00000000-0000-5000-8000-000000000000");
        extra["handshake"]["recipientDeviceKeyId"] = json!("00000000-0000-5000-8000-000000000000");
        envelope["recipients"]
            .as_array_mut()
            .expect("recipients")
            .push(extra);
    });
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireRecipientsIncomplete,
    );
}

#[test]
fn active_sender_device_outside_the_envelope_epoch_is_recipients_incomplete() {
    let mut state = base_state();
    state.records.push(record(
        SENDER,
        OTHER_EPOCH,
        uuid::uuid!("77777777-7777-4777-8777-777777777777"),
        uuid::uuid!("00000000-0000-5000-8000-000000000001"),
        DeviceKeyStatusV2::Active,
        1,
        sender_published_bundle(),
    ));
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireRecipientsIncomplete,
    );
}

#[test]
fn recipient_device_key_id_must_bind_to_the_active_epoch_device() {
    let service = send_service(store(base_state()), true);
    let wire = mutated_wire(|envelope| {
        envelope["recipients"][1]["recipientDeviceKeyId"] = json!(SELF_DEVICE_KEY_ID.to_string());
        envelope["recipients"][1]["handshake"]["recipientDeviceKeyId"] =
            json!(SELF_DEVICE_KEY_ID.to_string());
    });
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireRecipientsIncomplete,
    );
}

#[test]
fn duplicate_recipient_is_malformed() {
    let service = send_service(store(base_state()), true);
    let wire = mutated_wire(|envelope| {
        let duplicate = envelope["recipients"][1].clone();
        envelope["recipients"]
            .as_array_mut()
            .expect("recipients")
            .push(duplicate);
    });
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn conflicting_wire_with_a_structural_defect_is_still_uuid_conflict() {
    // §7.7 стоит после 7.2–7.4, но до structural parse: другой wire с тем же
    // messageUuid → 409 `message_uuid_conflict`, а не 400.
    let wire = golden_wire();
    let mut state = base_state();
    state.stored.insert(
        (
            SENDER,
            parse_fscp2_wire_v2(&wire).expect("parse").message_uuid,
        ),
        FscpV2StoredSend {
            wire_sha256: sha256(&wire),
            persisted_message_uuid: Uuid::from_u128(7),
            receiver_user_uuid: RECEIVER,
            created_at: now(),
            encrypted_for_sender: wire.clone(),
        },
    );
    let conflicting = mutated_wire(|envelope| {
        envelope
            .as_object_mut()
            .expect("envelope")
            .remove("recipients");
        envelope["ciphertextBase64Url"] = json!("AAECAwQFBgcICQoLDA0ODw");
    });
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &conflicting, golden_conversation(), now()),
        FscpV2ErrorCode::WireMessageUuidConflict,
    );
}

#[test]
fn more_than_16_active_sender_devices_is_recipients_limit_exceeded() {
    let mut state = base_state();
    for index in 0..16_u128 {
        state.records.push(record(
            SENDER,
            SENDER_EPOCH,
            Uuid::from_u128(0x1000 + index),
            Uuid::from_u128(0x2000 + index),
            DeviceKeyStatusV2::Active,
            1,
            sender_published_bundle(),
        ));
    }
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireRecipientsLimitExceeded,
    );
}

#[test]
fn receiver_without_a_primary_epoch_is_recipients_incomplete() {
    let mut state = base_state();
    state.primaries.remove(&RECEIVER);
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireRecipientsIncomplete,
    );
}

#[test]
fn messages_access_denial_is_a_forbidden_send() {
    let service = send_service(store(base_state()), false);
    match send(&service, &golden_wire(), golden_conversation(), now()) {
        Err(FscpV2SendReject::RecipientForbidden) => {}
        other => panic!("ожидался RecipientForbidden, получено {other:?}"),
    }
}

#[test]
fn failures_leave_no_message_and_no_consumed_pre_key() {
    let store = store(base_state());
    let service = send_service(store.clone(), true);
    let wire = mutated_wire(|envelope| {
        envelope["recipients"]
            .as_array_mut()
            .expect("recipients")
            .retain(|recipient| recipient["deviceUuid"] != json!(SELF_DEVICE.to_string()));
    });
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireRecipientsIncomplete,
    );
    store.with(|state| {
        assert!(state.messages.is_empty());
        assert!(state.stored.is_empty());
        let row = state
            .leases
            .get(&(RECEIVER, RECEIVER_EPOCH, RECEIVER_DEVICE, RECEIVER_OPK))
            .expect("lease");
        assert_eq!(row.state, PreKeyStateV2::Reserved);
    });
}

// ---------------------------------------------------------------------------
// Send: bundle / account identity / retained revisions
// ---------------------------------------------------------------------------

#[test]
fn envelope_bundle_with_a_non_empty_pre_key_pool_is_malformed() {
    let service = send_service(store(base_state()), true);
    let wire = mutated_wire(|envelope| {
        envelope["senderDeviceKeyBundle"]["oneTimePreKeys"] = json!([{}]);
    });
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn envelope_bundle_with_an_invalid_signature_is_malformed() {
    let service = send_service(store(base_state()), true);
    let wire = mutated_wire(|envelope| {
        envelope["senderDeviceKeyBundle"]["deviceSignature"]["ed25519Base64Url"] =
            json!(encode_base64url_v2(&[0_u8; 64]));
        envelope["senderDeviceKeyBundle"]["deviceSignature"]["mlDsa65Base64Url"] =
            json!(encode_base64url_v2(&vec![0_u8; 3309]));
    });
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn account_identity_rebind_is_malformed() {
    let mut state = base_state();
    state.identities.insert(
        (SENDER, SENDER_EPOCH),
        FscpV2EpochIdentity {
            ed25519_public_key_base64_url: "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB"
                .to_string(),
            ml_dsa65_public_key_base64_url: "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC"
                .to_string(),
        },
    );
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn sender_signing_key_must_match_the_registry_record() {
    let mut state = base_state();
    let mut bundle = sender_published_bundle();
    let mut key = fscp_core::v2::ids::decode_base64url_strict_v2(
        bundle["signingEd25519PublicKeyBase64Url"]
            .as_str()
            .expect("ed25519"),
    )
    .expect("decode");
    key[0] ^= 1;
    bundle["signingEd25519PublicKeyBase64Url"] = json!(encode_base64url_v2(&key));
    state.records[0] = record(
        SENDER,
        SENDER_EPOCH,
        SENDER_DEVICE,
        SENDER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        bundle,
    );
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn same_revision_with_different_security_fields_is_malformed() {
    let mut state = base_state();
    let mut bundle = sender_published_bundle();
    bundle["identityDhPublicKeyBase64Url"] = json!("BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB");
    state.records[0].bundle_canonical_json = serde_json::to_string(&bundle).expect("bundle");
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

fn state_with_previous_active_revision(
    accepted_at: OffsetDateTime,
    retained_mutator: Option<impl FnOnce(&mut Value)>,
) -> FakeState {
    let mut state = base_state();
    let mut stored_bundle = sender_published_bundle();
    stored_bundle["bundleRevision"] = json!(2);
    state.records[0].bundle_revision = 2;
    state.records[0].bundle_canonical_json = serde_json::to_string(&stored_bundle).expect("bundle");
    let mut retained_bundle = sender_bundle();
    if let Some(mutate) = retained_mutator {
        mutate(&mut retained_bundle);
    }
    state.retained.insert(
        (SENDER, SENDER_EPOCH, SENDER_DEVICE, 1),
        FscpV2RetainedBundle {
            bundle_canonical_json: serde_json::to_string(&retained_bundle).expect("retained"),
            accepted_at,
        },
    );
    state
}

#[test]
fn older_revision_inside_the_retained_window_is_accepted() {
    let window = Duration::seconds(
        i64::try_from(flora_messaging_contracts::FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS)
            .expect("window"),
    );
    let state = state_with_previous_active_revision(
        now() - window + Duration::seconds(1),
        None::<fn(&mut Value)>,
    );
    let service = send_service(store(state), true);
    let accepted =
        send(&service, &golden_wire(), golden_conversation(), now()).expect("in-flight wire");
    assert!(!accepted.replayed);
}

#[test]
fn older_revision_outside_the_retained_window_is_malformed() {
    let window = Duration::seconds(
        i64::try_from(flora_messaging_contracts::FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS)
            .expect("window"),
    );
    let state = state_with_previous_active_revision(
        now() - window - Duration::seconds(1),
        None::<fn(&mut Value)>,
    );
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn older_revision_with_different_security_fields_is_malformed() {
    let state = state_with_previous_active_revision(
        now(),
        Some(|bundle: &mut Value| {
            bundle["signedPreKeyId"] = json!("00000000-0000-4000-8000-000000000000");
        }),
    );
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

// ---------------------------------------------------------------------------
// Send: OPK state machine (§7.10/§7.16)
// ---------------------------------------------------------------------------

fn with_receiver_lease(row: FscpV2LeaseRow) -> FakeState {
    let mut state = base_state();
    state.leases.insert(
        (RECEIVER, RECEIVER_EPOCH, RECEIVER_DEVICE, RECEIVER_OPK),
        row,
    );
    state
}

fn expect_opk_reject(row: FscpV2LeaseRow, code: FscpV2ErrorCode) {
    let service = send_service(store(with_receiver_lease(row)), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        code,
    );
}

#[test]
fn available_or_discarded_pre_key_is_rejected() {
    for state in [PreKeyStateV2::Available, PreKeyStateV2::Discarded] {
        let mut row = reserved_lease(
            RECEIVER_OPK,
            RECEIVER_DEVICE_KEY_ID,
            SENDER_DEVICE,
            now() + Duration::seconds(600),
            &receiver_session_id(),
        );
        row.state = state;
        expect_opk_reject(row, FscpV2ErrorCode::WireMalformedEnvelope);
    }
}

#[test]
fn missing_pre_key_row_is_malformed() {
    let mut state = base_state();
    state.leases.clear();
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn expired_reserved_lease_is_prekey_lease_expired() {
    let row = reserved_lease(
        RECEIVER_OPK,
        RECEIVER_DEVICE_KEY_ID,
        SENDER_DEVICE,
        now() - Duration::seconds(1),
        &receiver_session_id(),
    );
    expect_opk_reject(row, FscpV2ErrorCode::WirePreKeyLeaseExpired);
}

#[test]
fn foreign_lease_owner_is_malformed() {
    let row = reserved_lease(
        RECEIVER_OPK,
        RECEIVER_DEVICE_KEY_ID,
        SELF_DEVICE,
        now() + Duration::seconds(600),
        &receiver_session_id(),
    );
    expect_opk_reject(row, FscpV2ErrorCode::WireMalformedEnvelope);
}

#[test]
fn consumed_pre_key_is_accepted_only_for_the_same_sender_and_session() {
    let mut same = reserved_lease(
        RECEIVER_OPK,
        RECEIVER_DEVICE_KEY_ID,
        SENDER_DEVICE,
        now() + Duration::seconds(600),
        &receiver_session_id(),
    );
    same.state = PreKeyStateV2::Consumed;
    let store = store(with_receiver_lease(same));
    let service = send_service(store.clone(), true);
    let accepted =
        send(&service, &golden_wire(), golden_conversation(), now()).expect("same session");
    assert!(!accepted.replayed);
    store.with(|state| {
        let row = state
            .leases
            .get(&(RECEIVER, RECEIVER_EPOCH, RECEIVER_DEVICE, RECEIVER_OPK))
            .expect("lease");
        assert_eq!(row.state, PreKeyStateV2::Consumed);
    });

    let mut other = reserved_lease(
        RECEIVER_OPK,
        RECEIVER_DEVICE_KEY_ID,
        SENDER_DEVICE,
        now() + Duration::seconds(600),
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    );
    other.state = PreKeyStateV2::Consumed;
    expect_opk_reject(other, FscpV2ErrorCode::WireMalformedEnvelope);
}

#[test]
fn lease_expiry_inside_the_send_transaction_is_prekey_lease_expired() {
    let row = reserved_lease(
        RECEIVER_OPK,
        RECEIVER_DEVICE_KEY_ID,
        SENDER_DEVICE,
        now() + Duration::seconds(600),
        &receiver_session_id(),
    );
    let mut state = with_receiver_lease(row);
    state.persist_now = Some(now() + Duration::seconds(601));
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WirePreKeyLeaseExpired,
    );
}

#[test]
fn pre_key_must_stay_in_the_published_bundle() {
    let mut state = base_state();
    for record in &mut state.records {
        if record.user_uuid == RECEIVER && record.device_uuid == RECEIVER_DEVICE {
            record.bundle_canonical_json = serde_json::to_string(&json!({
                "signedPreKeyId": RECEIVER_SIGNED_PRE_KEY.to_string(),
                "oneTimePreKeys": []
            }))
            .expect("bundle");
        }
    }
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn signed_pre_key_id_must_match_the_recipient_bundle() {
    let mut state = base_state();
    for record in &mut state.records {
        if record.user_uuid == RECEIVER && record.device_uuid == RECEIVER_DEVICE {
            record.bundle_canonical_json = serde_json::to_string(&json!({
                "signedPreKeyId": "00000000-0000-4000-8000-000000000000",
                "oneTimePreKeys": [pool_entry(RECEIVER_OPK)]
            }))
            .expect("bundle");
        }
    }
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &golden_wire(), golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

#[test]
fn concurrent_duplicate_inside_persist_returns_the_stored_result() {
    let wire = golden_wire();
    let mut state = base_state();
    state.race_replay_on_persist = Some(FscpV2StoredSend {
        wire_sha256: sha256(&wire),
        persisted_message_uuid: Uuid::from_u128(77),
        receiver_user_uuid: RECEIVER,
        created_at: now(),
        encrypted_for_sender: wire.clone(),
    });
    let store = store(state);
    let service = send_service(store.clone(), true);
    let accepted = send(&service, &wire, golden_conversation(), now()).expect("stored result");
    assert!(accepted.replayed);
    assert_eq!(accepted.message_uuid, Uuid::from_u128(77));
    store.with(|state| assert!(state.messages.is_empty()));
}

// ---------------------------------------------------------------------------
// Lease (`GET .../pre-key`)
// ---------------------------------------------------------------------------

fn lease_service(store: Arc<FakeStore>) -> PreKeyLeaseService {
    PreKeyLeaseService::new(store, Arc::new(FakeAccess(true)))
}

fn lease_request(
    device: Uuid,
    device_key_id: Uuid,
    idempotency_key: Uuid,
) -> PreKeyLeaseRequestV2Dto {
    PreKeyLeaseRequestV2Dto {
        recipient_user_uuid: SENDER,
        recipient_device_uuid: device,
        recipient_device_key_id: device_key_id,
        idempotency_key,
    }
}

fn lease(
    service: &PreKeyLeaseService,
    request: PreKeyLeaseRequestV2Dto,
) -> Result<PreKeyLeaseResponseV2Dto, FscpV2LeaseReject> {
    block_on(service.lease(SENDER, SENDER_EPOCH, SENDER_DEVICE, request, now()))
}

#[test]
fn lease_is_denied_when_messages_access_forbids() {
    let store = store(base_state());
    let service = PreKeyLeaseService::new(store.clone(), Arc::new(FakeAccess(false)));
    let request = lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(9));
    assert!(matches!(
        lease(&service, request),
        Err(FscpV2LeaseReject::RequestInvalid)
    ));
    store.with(|state| {
        let reserved: Vec<_> = state
            .leases
            .iter()
            .filter(|(key, row)| {
                key.0 == SENDER && key.2 == SELF_DEVICE && row.state == PreKeyStateV2::Reserved
            })
            .collect();
        assert!(reserved.is_empty(), "no OPK is reserved");
    });
}

#[test]
fn lease_reserves_exactly_one_published_opk() {
    let store = store(base_state());
    let service = lease_service(store.clone());
    let idempotency_key = Uuid::from_u128(0x1234);
    let request = lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, idempotency_key);
    let response = lease(&service, request.clone()).expect("lease");
    let expected_lease_id = derive_lease_id(SENDER_DEVICE, &request, SENDER_EPOCH);
    assert_eq!(response.lease.lease_id, expected_lease_id);
    assert_eq!(response.lease.reserved_by_device_uuid, SENDER_DEVICE);
    assert_eq!(response.lease.expires_at, {
        let expires = now()
            + Duration::seconds(i64::try_from(FSCP_V2_RESERVED_PREKEY_TTL_SECONDS).expect("ttl"));
        flora_shared::time_fmt::format_utc_millis(expires).expect("format")
    });
    assert!(response.device_key_bundle.one_time_pre_keys.len() >= 2);
    assert!(
        response
            .device_key_bundle
            .one_time_pre_keys
            .iter()
            .any(|key| key.pre_key_id == response.lease.pre_key_id)
    );
    assert!(
        response
            .device_key_bundle
            .one_time_pre_keys
            .iter()
            .any(|key| key.pre_key_id == response.lease.pre_key_id)
    );
    store.with(|state| {
        let reserved: Vec<_> = state
            .leases
            .iter()
            .filter(|(key, row)| {
                key.0 == SENDER && key.2 == SELF_DEVICE && row.state == PreKeyStateV2::Reserved
            })
            .map(|(_, row)| row)
            .collect();
        assert_eq!(reserved.len(), 1, "ровно один OPK на lease");
        assert_eq!(reserved[0].pre_key_id, response.lease.pre_key_id);
    });
}

#[test]
fn repeated_idempotency_key_returns_the_same_opk_without_burning_another() {
    let store = store(base_state());
    let service = lease_service(store.clone());
    let request = lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(5));
    let first = lease(&service, request.clone()).expect("first");
    let second = lease(&service, request).expect("retry");
    assert_eq!(first.lease, second.lease);
    store.with(|state| {
        let reserved = state
            .leases
            .iter()
            .filter(|(key, row)| {
                key.0 == SENDER && key.2 == SELF_DEVICE && row.state == PreKeyStateV2::Reserved
            })
            .count();
        assert_eq!(reserved, 1);
    });
}

#[test]
fn lease_request_invalid_for_unknown_mismatched_or_inactive_devices() {
    let fake = store(base_state());
    let service = lease_service(fake.clone());
    // Неизвестное устройство.
    assert_eq!(
        lease(
            &service,
            lease_request(Uuid::from_u128(404), SELF_DEVICE_KEY_ID, Uuid::from_u128(1))
        ),
        Err(FscpV2LeaseReject::RequestInvalid)
    );
    // deviceKeyId не принадлежит устройству.
    assert_eq!(
        lease(
            &service,
            lease_request(SELF_DEVICE, RECEIVER_DEVICE_KEY_ID, Uuid::from_u128(2))
        ),
        Err(FscpV2LeaseReject::RequestInvalid)
    );
    // Запрашивающее устройство неактивно в epoch пути.
    assert_eq!(
        block_on(service.lease(
            SENDER,
            RECEIVER_EPOCH,
            SENDER_DEVICE,
            lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(3)),
            now(),
        )),
        Err(FscpV2LeaseReject::RequestInvalid)
    );
    // Pending-цель не получает OPK (§3.3).
    let mut state = base_state();
    for record in &mut state.records {
        if record.user_uuid == SENDER && record.device_uuid == SELF_DEVICE {
            record.status = DeviceKeyStatusV2::Pending;
        }
    }
    let pending_store = store(state);
    assert_eq!(
        lease(
            &lease_service(pending_store),
            lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(4))
        ),
        Err(FscpV2LeaseReject::RequestInvalid)
    );
}

#[test]
fn exhausted_pool_means_client_uses_signed_pre_key_fallback_from_last_bundle() {
    let mut state = base_state();
    for pre_key_id in [SELF_OPK_A, SELF_OPK_B] {
        let mut row = reserved_lease(
            pre_key_id,
            SELF_DEVICE_KEY_ID,
            SENDER_DEVICE,
            now() + Duration::seconds(600),
            "session",
        );
        row.state = PreKeyStateV2::Discarded;
        state
            .leases
            .insert((SENDER, SENDER_EPOCH, SELF_DEVICE, pre_key_id), row);
    }
    let service = lease_service(store(state));
    assert_eq!(
        lease(
            &service,
            lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(6))
        ),
        Err(FscpV2LeaseReject::Exhausted)
    );
}

#[test]
fn expired_reserved_lease_is_discarded_and_the_next_lease_uses_another_opk() {
    let mut state = base_state();
    let mut expired = reserved_lease(
        SELF_OPK_A,
        SELF_DEVICE_KEY_ID,
        SENDER_DEVICE,
        now() - Duration::seconds(1),
        "session",
    );
    expired.lease_id = Some(Uuid::from_u128(0x1111));
    state
        .leases
        .insert((SENDER, SENDER_EPOCH, SELF_DEVICE, SELF_OPK_A), expired);
    let store = store(state);
    let service = lease_service(store.clone());
    let response = lease(
        &service,
        lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(7)),
    )
    .expect("next lease");
    assert_ne!(
        response.lease.pre_key_id, SELF_OPK_A,
        "discarded не переиздаётся"
    );
    store.with(|state| {
        assert_eq!(
            state
                .leases
                .get(&(SENDER, SENDER_EPOCH, SELF_DEVICE, SELF_OPK_A))
                .expect("expired row")
                .state,
            PreKeyStateV2::Discarded
        );
    });
}

#[test]
fn stale_idempotency_key_after_expiry_is_rejected() {
    let mut state = base_state();
    let request = lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(8));
    let lease_id = derive_lease_id(SENDER_DEVICE, &request, SENDER_EPOCH);
    let mut expired = reserved_lease(
        SELF_OPK_A,
        SELF_DEVICE_KEY_ID,
        SENDER_DEVICE,
        now() - Duration::seconds(1),
        "session",
    );
    expired.lease_id = Some(lease_id);
    state
        .leases
        .insert((SENDER, SENDER_EPOCH, SELF_DEVICE, SELF_OPK_A), expired);
    let service = lease_service(store(state));
    assert_eq!(
        lease(&service, request),
        Err(FscpV2LeaseReject::RequestInvalid)
    );
}

#[test]
fn nil_fields_in_the_lease_request_are_rejected_without_reservation() {
    let store = store(base_state());
    let service = lease_service(store.clone());
    let mut request = lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(9));
    request.idempotency_key = Uuid::nil();
    assert_eq!(
        lease(&service, request),
        Err(FscpV2LeaseReject::RequestInvalid)
    );
    store.with(|state| {
        let self_rows: Vec<_> = state
            .leases
            .iter()
            .filter(|(key, _)| key.0 == SENDER && key.2 == SELF_DEVICE)
            .map(|(_, row)| row)
            .collect();
        assert!(
            self_rows
                .iter()
                .all(|row| row.state != PreKeyStateV2::Reserved),
            "invalid request не должен резервировать OPK"
        );
    });
}

// ---------------------------------------------------------------------------
// Review findings (wave 3): publish-scope, strict replay head, wired dispatch
// ---------------------------------------------------------------------------

#[derive(Default)]
pub(super) struct RecordingNotifier {
    calls: Mutex<Vec<MessageSentContext>>,
}

impl RecordingNotifier {
    fn calls(&self) -> Vec<MessageSentContext> {
        self.calls.lock().expect("notifier calls").clone()
    }
}

impl MessageSentNotifier for RecordingNotifier {
    fn notify(&self, context: MessageSentContext) -> BoxFuture<'_, ()> {
        self.calls.lock().expect("notifier calls").push(context);
        Box::pin(async {})
    }
}

pub(super) fn conversation_service(
    store: Arc<FakeStore>,
    notifier: Arc<RecordingNotifier>,
) -> ConversationService {
    let _context = runtime().enter();
    ConversationService::new(
        Arc::new(MessagingRepo::new(lazy_pool())),
        Arc::new(StubAccounts),
        Arc::new(StubProfiles),
        Arc::new(StubPresence),
        Arc::new(StubOnlineStatus),
        Arc::new(StubMessagesAccess(true)),
        notifier,
        Arc::new(NoopMessageTypingNotifier),
        Arc::new(NoopMessageReadNotifier),
        Arc::new(NoopPushPreviewTargetProvider),
        franking_service(),
    )
    .with_fscp_v2(Arc::new(send_service(store, true)))
    .with_fscp_v2_clock(now)
}

fn post_message_request(wire: &str) -> PostConversationMessageRequest {
    PostConversationMessageRequest {
        encrypted_for_receiver: wire.to_string(),
        encrypted_for_sender: wire.to_string(),
        voice_asset_uuids: Vec::new(),
        image_asset_uuids: Vec::new(),
        video_asset_uuids: Vec::new(),
        encrypted_push_previews: Vec::new(),
        push_preview: None,
    }
}

fn expect_rejected(
    result: Result<flora_messaging_contracts::SendMessageResultDto, SendMessageError>,
    status: u16,
    code: &str,
) {
    match result {
        Err(SendMessageError::Rejected {
            status: actual_status,
            code: actual_code,
            ..
        }) => {
            assert_eq!(actual_status, status);
            assert_eq!(actual_code, code);
        }
        other => panic!("ожидался Rejected({status}, {code}), получено {other:?}"),
    }
}

/// C1: wired v2 dispatch + D37 notify suppression + §16 status/code mapping.
#[test]
fn v2_dispatch_notifies_once_and_maps_section16_codes() {
    let store = store(base_state());
    let notifier = Arc::new(RecordingNotifier::default());
    let conversations = conversation_service(store, notifier.clone());
    let wire = golden_wire();
    let request = post_message_request(&wire);

    let first =
        block_on(conversations.send_message(SENDER, golden_conversation(), request.clone()))
            .expect("first v2 send");
    let second = block_on(conversations.send_message(SENDER, golden_conversation(), request))
        .expect("exact replay");
    assert_eq!(first.message_uuid, second.message_uuid);
    assert_eq!(first.created_at, second.created_at);
    let calls = notifier.calls();
    assert_eq!(calls.len(), 1, "exact replay не уведомляет повторно");
    assert_eq!(calls[0].recipient_user_uuid, RECEIVER);
    assert_eq!(
        calls[0].wire_message_uuid,
        parse_fscp2_wire_v2(&wire).expect("parse").message_uuid
    );
    assert!(calls[0].encrypted_push_previews.is_empty());

    let conflicting = mutated_wire(|envelope| {
        envelope["ciphertextBase64Url"] = json!("AAECAwQFBgcICQoLDA0ODw");
    });
    expect_rejected(
        block_on(conversations.send_message(
            SENDER,
            golden_conversation(),
            post_message_request(&conflicting),
        )),
        409,
        "messaging.e2e.wire.message_uuid_conflict",
    );

    let oversized = format!("{FSCP_V2_WIRE_PREFIX}{}", "A".repeat(300_001));
    expect_rejected(
        block_on(conversations.send_message(
            SENDER,
            golden_conversation(),
            post_message_request(&oversized),
        )),
        400,
        "messaging.e2e.wire.envelope_too_large",
    );
    assert_eq!(notifier.calls().len(), 1, "rejections не уведомляют");
}

/// M(a): v1-only asset arrays на v2 wire — fail-closed типизированной ошибкой.
#[test]
fn v2_send_rejects_v1_only_asset_arrays() {
    let store = store(base_state());
    let notifier = Arc::new(RecordingNotifier::default());
    let conversations = conversation_service(store.clone(), notifier.clone());
    let mut request = post_message_request(&golden_wire());
    request.voice_asset_uuids = vec![Uuid::from_u128(5)];
    match block_on(conversations.send_message(SENDER, golden_conversation(), request)) {
        Err(SendMessageError::V2MediaNotSupported) => {}
        other => panic!("ожидался V2MediaNotSupported, получено {other:?}"),
    }
    assert!(notifier.calls().is_empty());
    store.with(|state| assert!(state.messages.is_empty(), "запись не создаётся"));
}

/// G1: stale `available` из прежнего пула не выдаётся и уходит в `discarded`.
#[test]
fn lease_only_reserves_keys_from_the_current_published_pool() {
    let new_key = uuid::uuid!("12345678-1234-4678-8234-123456789abc");
    let mut state = base_state();
    let mut pool_b2 = self_published_bundle();
    pool_b2["oneTimePreKeys"] = json!([pool_entry(SELF_OPK_B), pool_entry(new_key)]);
    for record in &mut state.records {
        if record.user_uuid == SENDER && record.device_uuid == SELF_DEVICE {
            record.bundle_canonical_json = serde_json::to_string(&pool_b2).expect("B2");
        }
    }
    // B1 оставил A `available`; после B2 он вне пула.
    state.leases.insert(
        (SENDER, SENDER_EPOCH, SELF_DEVICE, SELF_OPK_A),
        FscpV2LeaseRow {
            pre_key_id: SELF_OPK_A,
            recipient_device_key_id: SELF_DEVICE_KEY_ID,
            state: PreKeyStateV2::Available,
            lease_id: None,
            reserved_by_device_uuid: None,
            expires_at: None,
            consumed_sender_device_uuid: None,
            consumed_session_id: None,
        },
    );
    let store = store(state);
    let response = lease(
        &lease_service(store.clone()),
        lease_request(SELF_DEVICE, SELF_DEVICE_KEY_ID, Uuid::from_u128(0xB2)),
    )
    .expect("lease from B2");
    assert!(
        response.lease.pre_key_id == SELF_OPK_B || response.lease.pre_key_id == new_key,
        "выдан OPK вне B2: {}",
        response.lease.pre_key_id
    );
    store.with(|state| {
        assert_eq!(
            state
                .leases
                .get(&(SENDER, SENDER_EPOCH, SELF_DEVICE, SELF_OPK_A))
                .expect("stale row")
                .state,
            PreKeyStateV2::Discarded,
            "stale available вне пула обязан стать discarded"
        );
        let reserved = state
            .leases
            .iter()
            .filter(|(key, row)| {
                key.0 == SENDER && key.2 == SELF_DEVICE && row.state == PreKeyStateV2::Reserved
            })
            .count();
        assert_eq!(reserved, 1);
    });
}

/// M(d): duplicate JSON keys должны отклоняться до replay-lookup: для того же
/// `(sender, messageUuid)` уже есть stored replay, но wire структурно невалиден —
/// ответ 400 `malformed_envelope`, не 409 `message_uuid_conflict`.
#[test]
fn replay_head_rejects_duplicate_json_keys() {
    let envelope = serde_json::to_string(&golden_envelope()).expect("envelope json");
    let duplicated = format!("{{\"version\":2,{}", &envelope[1..]);
    let wire = format!(
        "{FSCP_V2_WIRE_PREFIX}{}",
        encode_base64url_v2(duplicated.as_bytes())
    );
    let mut state = base_state();
    let message_uuid = parse_fscp2_wire_v2(&golden_wire())
        .expect("parse")
        .message_uuid;
    state.stored.insert(
        (SENDER, message_uuid),
        FscpV2StoredSend {
            wire_sha256: [0_u8; 32],
            persisted_message_uuid: Uuid::from_u128(0xDEAD),
            receiver_user_uuid: RECEIVER,
            created_at: now(),
            encrypted_for_sender: golden_wire(),
        },
    );
    let service = send_service(store(state), true);
    expect_send_code(
        send(&service, &wire, golden_conversation(), now()),
        FscpV2ErrorCode::WireMalformedEnvelope,
    );
}

// ---------------------------------------------------------------------------
// FCS2-5a: recipient device list for send
// ---------------------------------------------------------------------------

/// `list_devices` reads the current primary epoch and returns its active set,
/// preserving the store order.
#[test]
fn list_devices_returns_the_primary_epoch_and_its_active_devices() {
    let service = device_service(store(base_state()));
    let dto = block_on(service.list_devices(SENDER)).expect("device list");
    assert_eq!(dto.primary_key_epoch_id, Some(SENDER_EPOCH));
    let devices: Vec<_> = dto
        .devices
        .iter()
        .map(|device| (device.device_uuid, device.device_key_id))
        .collect();
    assert_eq!(
        devices,
        vec![
            (SENDER_DEVICE, SENDER_DEVICE_KEY_ID),
            (SELF_DEVICE, SELF_DEVICE_KEY_ID),
        ]
    );
}

/// Pending and revoked records never reach the recipient's send list.
#[test]
fn list_devices_excludes_pending_and_revoked_devices() {
    let mut state = base_state();
    state.records.push(record(
        SENDER,
        SENDER_EPOCH,
        Uuid::from_u128(0x71),
        Uuid::from_u128(0x72),
        DeviceKeyStatusV2::Pending,
        1,
        sender_published_bundle(),
    ));
    state.records.push(record(
        SENDER,
        SENDER_EPOCH,
        Uuid::from_u128(0x73),
        Uuid::from_u128(0x74),
        DeviceKeyStatusV2::Revoked,
        2,
        sender_published_bundle(),
    ));
    let service = device_service(store(state));

    let dto = block_on(service.list_devices(SENDER)).expect("device list");
    assert_eq!(dto.devices.len(), 2);
    assert!(
        dto.devices
            .iter()
            .all(|device| device.device_uuid != Uuid::from_u128(0x71)
                && device.device_uuid != Uuid::from_u128(0x73)),
        "pending/revoked devices must be filtered out"
    );
}

/// Without a v2 primary epoch the response is empty, even if the account has
/// device rows in another epoch.
#[test]
fn list_devices_without_a_primary_epoch_is_empty() {
    let mut state = FakeState::default();
    state.records.push(record(
        SENDER,
        OTHER_EPOCH,
        SENDER_DEVICE,
        SENDER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        sender_published_bundle(),
    ));
    let service = device_service(store(state));

    let dto = block_on(service.list_devices(SENDER)).expect("device list");
    assert_eq!(dto.primary_key_epoch_id, None);
    assert!(dto.devices.is_empty());
}

/// A store failure is propagated to the caller (mapped to `500` by the handler).
#[test]
fn list_devices_propagates_a_store_error() {
    let state = FakeState {
        fail_current_primary_epoch: Some("store unavailable".to_string()),
        ..FakeState::default()
    };
    let service = device_service(store(state));

    let error = block_on(service.list_devices(SENDER)).expect_err("store failure");
    assert_eq!(error, "store unavailable");
}

// ---------------------------------------------------------------------------
// Wave 193d: owner-scoped pending device list (D2D source)
// ---------------------------------------------------------------------------

/// `list_pending_devices` maps the owner's pending rows of one epoch, derives
/// `deviceKeyId` server-side from `(user, device, epoch)` (ignoring the stored
/// value) and sorts by `deviceUuid` for deterministic output.
#[test]
fn list_pending_devices_maps_owner_rows_derives_key_ids_and_sorts_by_device_uuid() {
    let low = Uuid::from_u128(0x91);
    let mid = Uuid::from_u128(0x92);
    let high = Uuid::from_u128(0x93);
    let mut state = base_state();
    for device_uuid in [high, low, mid] {
        state.records.push(record(
            SENDER,
            SENDER_EPOCH,
            device_uuid,
            Uuid::from_u128(0xdead),
            DeviceKeyStatusV2::Pending,
            1,
            json!({}),
        ));
    }
    let service = device_service(store(state));

    let dto = block_on(service.list_pending_devices(SENDER, SENDER_EPOCH, now()))
        .expect("pending devices");
    let devices: Vec<_> = dto
        .devices
        .iter()
        .map(|device| (device.device_uuid, device.device_key_id))
        .collect();
    let expected: Vec<_> = [low, mid, high]
        .into_iter()
        .map(|device_uuid| {
            (
                device_uuid,
                device_key_id_v2(&SENDER, &device_uuid, &SENDER_EPOCH),
            )
        })
        .collect();
    assert_eq!(devices, expected);

    let response = serde_json::to_value(&dto).expect("response json");
    assert_eq!(
        response,
        json!({
            "devices": [
                {
                    "deviceUuid": low.to_string(),
                    "deviceKeyId": device_key_id_v2(&SENDER, &low, &SENDER_EPOCH).to_string(),
                },
                {
                    "deviceUuid": mid.to_string(),
                    "deviceKeyId": device_key_id_v2(&SENDER, &mid, &SENDER_EPOCH).to_string(),
                },
                {
                    "deviceUuid": high.to_string(),
                    "deviceKeyId": device_key_id_v2(&SENDER, &high, &SENDER_EPOCH).to_string(),
                },
            ],
            "autoApproveDeviceUuids": []
        })
    );
}

/// Owner and epoch scoping: foreign-account or other-epoch pending rows never
/// appear, and an owner/epoch without pending rows yields an empty list.
#[test]
fn list_pending_devices_is_owner_and_epoch_scoped_and_empty_without_rows() {
    let foreign_owner = Uuid::from_u128(0xbeef_0001);
    let foreign_pending = Uuid::from_u128(0xbeef_0002);
    let other_epoch_pending = Uuid::from_u128(0xbeef_0003);
    let mut state = base_state();
    state.records.push(record(
        foreign_owner,
        SENDER_EPOCH,
        foreign_pending,
        Uuid::from_u128(0xbeef_0004),
        DeviceKeyStatusV2::Pending,
        1,
        json!({}),
    ));
    state.records.push(record(
        SENDER,
        OTHER_EPOCH,
        other_epoch_pending,
        Uuid::from_u128(0xbeef_0005),
        DeviceKeyStatusV2::Pending,
        1,
        json!({}),
    ));
    let service = device_service(store(state));

    let own = block_on(service.list_pending_devices(SENDER, SENDER_EPOCH, now()))
        .expect("owner pending devices");
    assert!(
        own.devices.is_empty(),
        "foreign/other-epoch pending rows leaked: {own:?}"
    );

    let foreign = block_on(service.list_pending_devices(foreign_owner, SENDER_EPOCH, now()))
        .expect("foreign pending devices");
    assert_eq!(
        foreign
            .devices
            .iter()
            .map(|device| device.device_uuid)
            .collect::<Vec<_>>(),
        vec![foreign_pending]
    );

    let wrong_epoch = block_on(service.list_pending_devices(foreign_owner, OTHER_EPOCH, now()))
        .expect("wrong-epoch pending devices");
    assert!(wrong_epoch.devices.is_empty());
}

// ---------------------------------------------------------------------------
// D2D source flow: owner-scoped single device bundle read
// ---------------------------------------------------------------------------

/// `get_device_bundle` returns the stored bundle verbatim and the lowercase
/// lifecycle status for pending, active and revoked rows of the owner.
#[test]
fn get_device_bundle_returns_status_and_bundle_for_every_owner_status() {
    let cases = [
        (
            Uuid::from_u128(0x81),
            Uuid::from_u128(0x181),
            DeviceKeyStatusV2::Pending,
            "pending",
        ),
        (
            Uuid::from_u128(0x82),
            Uuid::from_u128(0x182),
            DeviceKeyStatusV2::Active,
            "active",
        ),
        (
            Uuid::from_u128(0x83),
            Uuid::from_u128(0x183),
            DeviceKeyStatusV2::Revoked,
            "revoked",
        ),
    ];
    let mut state = base_state();
    for (device_uuid, device_key_id, status, _) in cases {
        let mut bundle = sender_published_bundle();
        bundle["deviceUuid"] = json!(device_uuid.to_string());
        bundle["deviceKeyId"] = json!(device_key_id.to_string());
        state.records.push(record(
            SENDER,
            SENDER_EPOCH,
            device_uuid,
            device_key_id,
            status,
            1,
            bundle,
        ));
    }
    let service = device_service(store(state));

    for (device_uuid, device_key_id, _, expected_status) in cases {
        let dto = block_on(service.get_device_bundle(SENDER, SENDER_EPOCH, device_uuid))
            .expect("device bundle");
        assert_eq!(dto.status, expected_status);
        assert_eq!(dto.bundle["deviceUuid"], device_uuid.to_string());
        assert_eq!(dto.bundle["deviceKeyId"], device_key_id.to_string());
        let json = serde_json::to_value(&dto).expect("response json");
        let mut keys: Vec<&str> = json
            .as_object()
            .expect("response object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["bundle", "status"]);
        assert_eq!(json["status"], expected_status);
        assert_eq!(json["bundle"]["deviceUuid"], device_uuid.to_string());
    }
}

/// Missing, foreign or wrong-epoch lookups yield `404` and never expose another
/// owner's stored bundle.
#[test]
fn get_device_bundle_is_owner_and_epoch_scoped() {
    let foreign_owner = Uuid::from_u128(0xdead_0200);
    let foreign_device = Uuid::from_u128(0xdead_0201);
    let mut state = base_state();
    state.records.push(record(
        foreign_owner,
        SENDER_EPOCH,
        foreign_device,
        Uuid::from_u128(0xdead_0202),
        DeviceKeyStatusV2::Active,
        1,
        sender_published_bundle(),
    ));
    let service = device_service(store(state));

    for (owner, epoch, device) in [
        (SENDER, OTHER_EPOCH, SENDER_DEVICE),
        (SENDER, SENDER_EPOCH, Uuid::from_u128(0xdead_0203)),
        (SENDER, SENDER_EPOCH, foreign_device),
        (foreign_owner, SENDER_EPOCH, SENDER_DEVICE),
        (Uuid::from_u128(0xdead_0204), SENDER_EPOCH, SENDER_DEVICE),
    ] {
        match block_on(service.get_device_bundle(owner, epoch, device)) {
            Err(reject) => assert_eq!(reject.status(), 404, "{reject:?}"),
            Ok(value) => panic!("expected 404, got {value:?}"),
        }
    }

    let own = block_on(service.get_device_bundle(foreign_owner, SENDER_EPOCH, foreign_device))
        .expect("foreign owner reads its own bundle");
    assert_eq!(own.status, "active");
}

/// Broken stored canonical JSON fails closed as an internal error.
#[test]
fn get_device_bundle_fails_closed_on_broken_stored_json() {
    let device = Uuid::from_u128(0x91);
    let mut state = FakeState::default();
    let mut stored = record(
        SENDER,
        SENDER_EPOCH,
        device,
        Uuid::from_u128(0x92),
        DeviceKeyStatusV2::Active,
        1,
        json!({}),
    );
    stored.bundle_canonical_json = "{broken".into();
    state.records.push(stored);
    let service = device_service(store(state));

    match block_on(service.get_device_bundle(SENDER, SENDER_EPOCH, device)) {
        Err(reject) => assert_eq!(reject.status(), 500, "{reject:?}"),
        Ok(value) => panic!("expected internal error, got {value:?}"),
    }
}

// ---------------------------------------------------------------------------
// Published active bundle read for the signed-pre-key fallback
// ---------------------------------------------------------------------------

#[test]
fn published_active_bundle_returns_the_current_primary_epoch_active_bundle() {
    let state = base_state();
    let expected: Value = serde_json::from_str(
        &state
            .records
            .iter()
            .find(|record| record.user_uuid == SENDER && record.device_uuid == SENDER_DEVICE)
            .expect("sender record")
            .bundle_canonical_json,
    )
    .expect("stored bundle json");
    let service = device_service(store(state));

    let dto = block_on(service.published_active_bundle(SENDER, SENDER_DEVICE)).expect("bundle");

    assert_eq!(serde_json::to_value(&dto).expect("dto json"), expected);
}

#[test]
fn published_active_bundle_rejects_non_active_non_primary_and_unknown_devices() {
    for status in [DeviceKeyStatusV2::Pending, DeviceKeyStatusV2::Revoked] {
        let mut state = base_state();
        for record in &mut state.records {
            if record.user_uuid == SENDER && record.device_uuid == SENDER_DEVICE {
                record.status = status;
            }
        }
        let service = device_service(store(state));
        match block_on(service.published_active_bundle(SENDER, SENDER_DEVICE)) {
            Err(reject) => assert_eq!(reject.status(), 404, "{status:?}: {reject:?}"),
            Ok(value) => panic!("{status:?}: expected 404, got {value:?}"),
        }
    }

    let mut no_primary = base_state();
    no_primary.primaries.remove(&SENDER);
    let service = device_service(store(no_primary));
    match block_on(service.published_active_bundle(SENDER, SENDER_DEVICE)) {
        Err(reject) => assert_eq!(reject.status(), 404, "{reject:?}"),
        Ok(value) => panic!("no primary: expected 404, got {value:?}"),
    }

    let mut wrong_epoch = base_state();
    wrong_epoch.primaries.insert(SENDER, OTHER_EPOCH);
    let service = device_service(store(wrong_epoch));
    for device in [SENDER_DEVICE, Uuid::from_u128(0xdead_0400)] {
        match block_on(service.published_active_bundle(SENDER, device)) {
            Err(reject) => assert_eq!(reject.status(), 404, "{device}: {reject:?}"),
            Ok(value) => panic!("{device}: expected 404, got {value:?}"),
        }
    }
}

#[test]
fn published_active_bundle_fails_closed_on_broken_stored_json() {
    let mut state = base_state();
    for record in &mut state.records {
        if record.user_uuid == SENDER && record.device_uuid == SENDER_DEVICE {
            record.bundle_canonical_json = "{broken".into();
        }
    }
    let service = device_service(store(state));

    match block_on(service.published_active_bundle(SENDER, SENDER_DEVICE)) {
        Err(reject) => assert_eq!(reject.status(), 500, "{reject:?}"),
        Ok(value) => panic!("expected internal error, got {value:?}"),
    }
}

#[path = "lifecycle_tests.rs"]
pub(super) mod lifecycle_tests;
