//! Backup budget and prune policy (`fscp_v2.md` §10.1/§10.2/§18, D62/D66).
//!
//! Every limit is checked **after** a merge, before a write:
//!
//! | Limit | Value | Where enforced |
//! | --- | --- | --- |
//! | outer record (canonical JSON) | 12 MiB | [`super::backup::seal_backup_v2`], server |
//! | plaintext, all epochs | 8 MiB | here |
//! | one `keyEpochs[]` element | 4 MiB | here |
//! | one encoded `ratchetStateBase64Url` | 96 KiB | here |
//! | sessions per epoch | 256 | here |
//! | skipped keys per session | 512 | here |
//!
//! When over, the policy is fixed and ordered:
//!
//! 1. the device's own **skipped** entries are dropped oldest-first
//!    (accepted residual: already-skipped out-of-order messages may become
//!    undecryptable);
//! 2. an own session is auto-pruned only when it is **fully unused**:
//!    `sendN == 0`, `recvN == 0`, empty `skipped` and no locally recorded sent
//!    message referencing it; oldest first;
//! 3. a session that was used (counters, skipped, or sent messages) is deleted
//!    only after an explicit user confirmation with a visible data-loss warning;
//!    a confirmed key matches an **own** session only — a foreign
//!    `ownDeviceUuid` record is never deleted, even when the confirmation
//!    carries the same epoch/conversation/`sessionId` tuple (§18);
//! 4. foreign `ownDeviceUuid` sessions are never pruned;
//! 5. otherwise the write is refused with `413 key_backup.too_large` and
//!    nothing is written — there is no silent eviction.
//!
//! "Used" is decided from the session state **as it arrived**, so pruning its
//! skipped entries in step 1 never turns a used session into an auto-prunable
//! one. Age comes from the host (`BackupSessionUsageV2::age_seconds`); a session
//! without a known age is treated as the newest.

use std::collections::{BTreeMap, BTreeSet};

use fscp_core::v2::{
    MAX_BACKUP_EPOCH_BYTES_V2, MAX_BACKUP_PLAINTEXT_BYTES_V2, MAX_SESSION_STATE_BYTES_V2,
    MAX_SESSIONS_PER_EPOCH_V2, MAX_SKIPPED_KEYS_V2, canonical_json_v2_bytes,
    decode_base64url_strict_v2, encode_base64url_v2,
};
use serde_json::Value;
use uuid::Uuid;

use crate::v2::backup::{normalize_backup_plaintext_v2, parse_lower_uuid};
use crate::v2::error::{BackupBudgetError, BackupSealError};

/// Conservative size of one `skipped` entry in encoded state bytes
/// (`{"dhPublic":"<43>","n":<n>,"messageKey":"<43>"},` — D62 measures ≤ 176).
const SKIPPED_ENTRY_ENCODED_ESTIMATE: usize = 176;
/// Headroom added to a byte deficit so one batch of drops is enough.
const BYTE_DEFICIT_MARGIN: usize = 1024;
/// `TooLarge` detail for the all-epochs cap (matches `fscp_core`).
const LIMIT_PLAINTEXT: &str = "backup plaintext";
/// `TooLarge` detail for one epoch.
const LIMIT_EPOCH: &str = "keyEpoch canonical bytes";
/// `TooLarge` detail for the session count.
const LIMIT_SESSIONS: &str = "sessions per epoch";
/// `TooLarge` detail for one encoded session state.
const LIMIT_SESSION_BYTES: &str = "ratchetStateBase64Url";
/// `TooLarge` detail for the skipped-key cap.
const LIMIT_SKIPPED: &str = "skipped keys";

/// §5.4 address of one backed-up session: enclosing local epoch plus
/// `conversationUuid` and `sessionIdBase64Url`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BackupSessionKeyV2 {
    /// `keyEpochs[].keyEpochId` (the local user's epoch, not the peer's).
    pub key_epoch_id: Uuid,
    /// DM `conversationUuid`.
    pub conversation_uuid: Uuid,
    /// `sessionIdBase64Url`.
    pub session_id_base64_url: String,
}

/// Host facts the prune policy needs.
pub trait BackupSessionUsageV2 {
    /// Age used for "oldest first" ordering, in Unix seconds.
    ///
    /// `None` means unknown and sorts last (pruned only after known ages).
    fn age_seconds(&self, session: &BackupSessionKeyV2) -> Option<i64>;

    /// Whether a locally recorded sent message still references the session
    /// (such a session may be awaiting a reply and is never auto-pruned).
    fn has_sent_messages(&self, session: &BackupSessionKeyV2) -> bool;
}

/// Outcome of [`plan_backup_write_v2`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupWritePlanV2 {
    /// The pruned plaintext fits; seal and write it.
    Write {
        /// Plaintext to write (sorted, after pruning).
        plaintext: Value,
        /// Own skipped entries dropped.
        pruned_skipped_keys: usize,
        /// Fully unused own sessions dropped automatically.
        pruned_unused_sessions: usize,
        /// Sessions dropped because the user confirmed them.
        pruned_confirmed_sessions: usize,
    },
    /// Still over budget; these used own sessions must be confirmed (with a
    /// visible data-loss warning) before they can be deleted.
    ConfirmationRequired {
        /// Used own sessions whose deletion would bring the backup under budget.
        candidates: Vec<BackupSessionKeyV2>,
        /// The limit that is still exceeded.
        limit: &'static str,
    },
    /// Over budget with nothing safe or confirmable left: `413
    /// messaging.e2e.key_backup.too_large`, nothing written.
    TooLarge {
        /// The limit that cannot be satisfied.
        limit: &'static str,
    },
}

/// Plan a backup write under the D62/D66 policy.
///
/// `confirmed_deletions` is the user's recorded consent for deleting specific
/// used sessions of **this device**; pass an empty set to ask. A confirmed key
/// never matches a foreign `ownDeviceUuid` record.
///
/// # Errors
///
/// [`BackupBudgetError`] when the plaintext is structurally broken.
pub fn plan_backup_write_v2<U>(
    plaintext: &Value,
    own_device_uuid: Uuid,
    confirmed_deletions: &BTreeSet<BackupSessionKeyV2>,
    usage: &U,
) -> Result<BackupWritePlanV2, BackupBudgetError>
where
    U: BackupSessionUsageV2 + ?Sized,
{
    let mut current = normalize_backup_plaintext_v2(plaintext).map_err(map_seal_error)?;
    let original = session_views_v2(&current, own_device_uuid)?;

    let mut pruned_skipped_keys = 0;
    let mut pruned_unused_sessions = 0;
    let mut pruned_confirmed_sessions = 0;

    for key in confirmed_deletions {
        if remove_session_v2(&mut current, own_device_uuid, key)? {
            pruned_confirmed_sessions += 1;
        }
    }

    // Step 1: own skipped entries, oldest first, only as many as needed.
    while let Some(limit) = backup_budget_violation_v2(&current)? {
        let wanted = skipped_entries_to_drop_v2(&current, limit)?;
        if wanted == 0 {
            break;
        }
        let dropped = prune_own_skipped_v2(&mut current, own_device_uuid, wanted)?;
        if dropped == 0 {
            break;
        }
        pruned_skipped_keys += dropped;
    }

    // Step 2: fully unused own sessions, oldest first.
    let mut unused: Vec<&SessionView> = original
        .iter()
        .filter(|view| view.own && !is_used_v2(view, usage))
        .collect();
    unused.sort_by_cached_key(|view| {
        (
            usage.age_seconds(&view.key).unwrap_or(i64::MAX),
            view.key.clone(),
        )
    });
    for view in unused {
        if backup_budget_violation_v2(&current)?.is_none() {
            break;
        }
        if remove_session_v2(&mut current, own_device_uuid, &view.key)? {
            pruned_unused_sessions += 1;
        }
    }

    // Steps 3–5: confirmation or refusal.
    if let Some(limit) = backup_budget_violation_v2(&current)? {
        let mut candidates: Vec<BackupSessionKeyV2> = original
            .iter()
            .filter(|view| view.own && is_used_v2(view, usage))
            .map(|view| view.key.clone())
            .filter(|key| !confirmed_deletions.contains(key))
            .collect();
        candidates
            .sort_by_cached_key(|key| (usage.age_seconds(key).unwrap_or(i64::MAX), key.clone()));
        candidates.dedup();
        let mut simulated = current.clone();
        let mut removable = 0;
        for key in &candidates {
            if remove_session_v2(&mut simulated, own_device_uuid, key)? {
                removable += 1;
            }
        }
        let remaining = backup_budget_violation_v2(&simulated)?;
        if removable > 0 && remaining.is_none() {
            return Ok(BackupWritePlanV2::ConfirmationRequired { candidates, limit });
        }
        return Ok(BackupWritePlanV2::TooLarge {
            limit: remaining.unwrap_or(limit),
        });
    }

    Ok(BackupWritePlanV2::Write {
        plaintext: current,
        pruned_skipped_keys,
        pruned_unused_sessions,
        pruned_confirmed_sessions,
    })
}

/// The first D62 limit a plaintext violates, if any.
///
/// # Errors
///
/// [`BackupBudgetError`] when the plaintext is structurally broken.
pub fn backup_budget_violation_v2(
    plaintext: &Value,
) -> Result<Option<&'static str>, BackupBudgetError> {
    let report = budget_report_v2(plaintext)?;
    Ok(report.first_violation())
}

struct BudgetReport {
    plaintext_bytes: usize,
    epoch_bytes: Vec<usize>,
    sessions_per_epoch: Vec<usize>,
    session_state_bytes: Vec<Vec<usize>>,
    skipped_per_session: Vec<Vec<usize>>,
}

impl BudgetReport {
    fn first_violation(&self) -> Option<&'static str> {
        if self.plaintext_bytes > MAX_BACKUP_PLAINTEXT_BYTES_V2 {
            return Some(LIMIT_PLAINTEXT);
        }
        if self
            .epoch_bytes
            .iter()
            .any(|bytes| *bytes > MAX_BACKUP_EPOCH_BYTES_V2)
        {
            return Some(LIMIT_EPOCH);
        }
        if self
            .sessions_per_epoch
            .iter()
            .any(|count| *count > MAX_SESSIONS_PER_EPOCH_V2)
        {
            return Some(LIMIT_SESSIONS);
        }
        if self
            .session_state_bytes
            .iter()
            .flatten()
            .any(|bytes| *bytes > MAX_SESSION_STATE_BYTES_V2)
        {
            return Some(LIMIT_SESSION_BYTES);
        }
        if self
            .skipped_per_session
            .iter()
            .flatten()
            .any(|count| *count > MAX_SKIPPED_KEYS_V2)
        {
            return Some(LIMIT_SKIPPED);
        }
        None
    }
}

fn budget_report_v2(plaintext: &Value) -> Result<BudgetReport, BackupBudgetError> {
    let plaintext_bytes = canonical_bytes_len_v2(plaintext)?;
    let epochs = epochs_v2(plaintext)?;
    let mut epoch_bytes = Vec::with_capacity(epochs.len());
    let mut sessions_per_epoch = Vec::with_capacity(epochs.len());
    let mut session_state_bytes = Vec::with_capacity(epochs.len());
    let mut skipped_per_session = Vec::with_capacity(epochs.len());
    for epoch in epochs {
        epoch_bytes.push(canonical_bytes_len_v2(epoch)?);
        let sessions = sessions_v2(epoch)?;
        sessions_per_epoch.push(sessions.len());
        let mut state_bytes = Vec::with_capacity(sessions.len());
        let mut skipped = Vec::with_capacity(sessions.len());
        for session in sessions {
            let encoded = session_string_v2(session, "ratchetStateBase64Url")?;
            state_bytes.push(encoded.len());
            // An over-cap encoded value is already a violation; decoding it is
            // pointless and may fail.
            if encoded.len() > MAX_SESSION_STATE_BYTES_V2 {
                skipped.push(0);
                continue;
            }
            let state = decode_state_v2(encoded)?;
            skipped.push(skipped_len_v2(&state)?);
        }
        session_state_bytes.push(state_bytes);
        skipped_per_session.push(skipped);
    }
    Ok(BudgetReport {
        plaintext_bytes,
        epoch_bytes,
        sessions_per_epoch,
        session_state_bytes,
        skipped_per_session,
    })
}

fn skipped_entries_to_drop_v2(
    plaintext: &Value,
    limit: &'static str,
) -> Result<usize, BackupBudgetError> {
    match limit {
        LIMIT_SKIPPED => {
            let report = budget_report_v2(plaintext)?;
            Ok(report
                .skipped_per_session
                .iter()
                .flatten()
                .map(|count| count.saturating_sub(MAX_SKIPPED_KEYS_V2))
                .max()
                .unwrap_or(0))
        }
        LIMIT_SESSION_BYTES => Ok(usize::MAX),
        LIMIT_PLAINTEXT | LIMIT_EPOCH => {
            let report = budget_report_v2(plaintext)?;
            let deficit = report
                .plaintext_bytes
                .saturating_sub(MAX_BACKUP_PLAINTEXT_BYTES_V2)
                .max(
                    report
                        .epoch_bytes
                        .iter()
                        .map(|bytes| bytes.saturating_sub(MAX_BACKUP_EPOCH_BYTES_V2))
                        .max()
                        .unwrap_or(0),
                );
            Ok(deficit
                .saturating_add(BYTE_DEFICIT_MARGIN)
                .div_ceil(SKIPPED_ENTRY_ENCODED_ESTIMATE)
                .max(1))
        }
        _ => Ok(0),
    }
}

fn canonical_bytes_len_v2(value: &Value) -> Result<usize, BackupBudgetError> {
    canonical_json_v2_bytes(value)
        .map(|bytes| bytes.len())
        .map_err(|_| BackupBudgetError::Malformed("value has no canonical JSON form"))
}

struct SessionView {
    key: BackupSessionKeyV2,
    own: bool,
    send_n: u64,
    recv_n: u64,
    skipped: usize,
}

fn is_used_v2<U>(view: &SessionView, usage: &U) -> bool
where
    U: BackupSessionUsageV2 + ?Sized,
{
    view.send_n > 0 || view.recv_n > 0 || view.skipped > 0 || usage.has_sent_messages(&view.key)
}

fn session_views_v2(
    plaintext: &Value,
    own_device_uuid: Uuid,
) -> Result<Vec<SessionView>, BackupBudgetError> {
    let own_device = own_device_uuid.to_string();
    let mut views = Vec::new();
    let mut seen: BTreeSet<BackupSessionKeyV2> = BTreeSet::new();
    for epoch in epochs_v2(plaintext)? {
        let epoch_id = parse_lower_uuid(session_string_v2(epoch, "keyEpochId")?)
            .ok_or(BackupBudgetError::Malformed("keyEpochId"))?;
        for session in sessions_v2(epoch)? {
            let key = BackupSessionKeyV2 {
                key_epoch_id: epoch_id,
                conversation_uuid: parse_lower_uuid(session_string_v2(
                    session,
                    "conversationUuid",
                )?)
                .ok_or(BackupBudgetError::Malformed("conversationUuid"))?,
                session_id_base64_url: session_string_v2(session, "sessionIdBase64Url")?.to_owned(),
            };
            if !seen.insert(key.clone()) {
                return Err(BackupBudgetError::Malformed("duplicate session key"));
            }
            let state = decode_state_v2(session_string_v2(session, "ratchetStateBase64Url")?)?;
            views.push(SessionView {
                own: session_string_v2(session, "ownDeviceUuid")? == own_device,
                key,
                send_n: state_u64_v2(&state, "sendN")?,
                recv_n: state_u64_v2(&state, "recvN")?,
                skipped: skipped_len_v2(&state)?,
            });
        }
    }
    Ok(views)
}

fn epochs_v2(plaintext: &Value) -> Result<&Vec<Value>, BackupBudgetError> {
    plaintext
        .get("keyEpochs")
        .and_then(Value::as_array)
        .ok_or(BackupBudgetError::Malformed("keyEpochs"))
}

fn sessions_v2(epoch: &Value) -> Result<&Vec<Value>, BackupBudgetError> {
    epoch
        .get("conversationSessions")
        .and_then(Value::as_array)
        .ok_or(BackupBudgetError::Malformed("conversationSessions"))
}

fn session_string_v2<'a>(
    object: &'a Value,
    field: &'static str,
) -> Result<&'a str, BackupBudgetError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(BackupBudgetError::Malformed(field))
}

fn decode_state_v2(encoded: &str) -> Result<Value, BackupBudgetError> {
    let bytes =
        decode_base64url_strict_v2(encoded).map_err(|_| BackupBudgetError::Malformed("state"))?;
    serde_json::from_slice(&bytes).map_err(|_| BackupBudgetError::Malformed("state"))
}

fn state_u64_v2(state: &Value, field: &'static str) -> Result<u64, BackupBudgetError> {
    state
        .get(field)
        .and_then(Value::as_u64)
        .ok_or(BackupBudgetError::Malformed(field))
}

fn skipped_len_v2(state: &Value) -> Result<usize, BackupBudgetError> {
    state
        .get("skipped")
        .and_then(Value::as_array)
        .map(Vec::len)
        .ok_or(BackupBudgetError::Malformed("skipped"))
}

/// Drop up to `wanted` skipped entries of this device's sessions, lowest `n`
/// first (ties broken by `dhPublic`), and rewrite the affected states
/// canonically.
fn prune_own_skipped_v2(
    plaintext: &mut Value,
    own_device_uuid: Uuid,
    wanted: usize,
) -> Result<usize, BackupBudgetError> {
    let own_device = own_device_uuid.to_string();
    let mut candidates: Vec<(u64, String, usize, usize, usize)> = Vec::new();
    let mut states: BTreeMap<(usize, usize), Value> = BTreeMap::new();
    {
        let epochs = plaintext
            .get_mut("keyEpochs")
            .and_then(Value::as_array_mut)
            .ok_or(BackupBudgetError::Malformed("keyEpochs"))?;
        for (epoch_index, epoch) in epochs.iter_mut().enumerate() {
            let sessions = epoch
                .get_mut("conversationSessions")
                .and_then(Value::as_array_mut)
                .ok_or(BackupBudgetError::Malformed("conversationSessions"))?;
            for (session_index, session) in sessions.iter_mut().enumerate() {
                if session_string_v2(session, "ownDeviceUuid")? != own_device {
                    continue;
                }
                let state = decode_state_v2(session_string_v2(session, "ratchetStateBase64Url")?)?;
                let skipped = state
                    .get("skipped")
                    .and_then(Value::as_array)
                    .ok_or(BackupBudgetError::Malformed("skipped"))?;
                for (entry_index, entry) in skipped.iter().enumerate() {
                    let n = entry
                        .get("n")
                        .and_then(Value::as_u64)
                        .ok_or(BackupBudgetError::Malformed("skipped.n"))?;
                    let dh = entry
                        .get("dhPublic")
                        .and_then(Value::as_str)
                        .ok_or(BackupBudgetError::Malformed("skipped.dhPublic"))?;
                    candidates.push((n, dh.to_owned(), epoch_index, session_index, entry_index));
                }
                states.insert((epoch_index, session_index), state);
            }
        }
    }
    if candidates.is_empty() || wanted == 0 {
        return Ok(0);
    }
    candidates.sort();
    let drop_count = wanted.min(candidates.len());
    let mut removals: BTreeMap<(usize, usize), BTreeSet<usize>> = BTreeMap::new();
    for (_, _, epoch_index, session_index, entry_index) in candidates.into_iter().take(drop_count) {
        removals
            .entry((epoch_index, session_index))
            .or_default()
            .insert(entry_index);
    }

    let mut dropped = 0;
    let epochs = plaintext
        .get_mut("keyEpochs")
        .and_then(Value::as_array_mut)
        .ok_or(BackupBudgetError::Malformed("keyEpochs"))?;
    for ((epoch_index, session_index), removed) in removals {
        dropped += removed.len();
        let state = states
            .get_mut(&(epoch_index, session_index))
            .ok_or(BackupBudgetError::Malformed("state"))?;
        let skipped = state
            .get_mut("skipped")
            .and_then(Value::as_array_mut)
            .ok_or(BackupBudgetError::Malformed("skipped"))?;
        let mut remaining = Vec::with_capacity(skipped.len().saturating_sub(removed.len()));
        for (index, entry) in skipped.drain(..).enumerate() {
            if !removed.contains(&index) {
                remaining.push(entry);
            }
        }
        remaining.sort_by(skipped_order_v2);
        *skipped = remaining;
        let canonical =
            canonical_json_v2_bytes(state).map_err(|_| BackupBudgetError::Malformed("state"))?;
        let session = epochs
            .get_mut(epoch_index)
            .and_then(|epoch| {
                epoch
                    .get_mut("conversationSessions")
                    .and_then(Value::as_array_mut)
            })
            .and_then(|sessions| sessions.get_mut(session_index))
            .ok_or(BackupBudgetError::Malformed("conversationSessions"))?;
        session
            .as_object_mut()
            .ok_or(BackupBudgetError::Malformed("conversationSession"))?
            .insert(
                "ratchetStateBase64Url".to_owned(),
                Value::String(encode_base64url_v2(&canonical)),
            );
    }
    Ok(dropped)
}

fn skipped_order_v2(left: &Value, right: &Value) -> std::cmp::Ordering {
    let lhs = (
        left.get("dhPublic")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        left.get("n").and_then(Value::as_u64).unwrap_or_default(),
    );
    let rhs = (
        right
            .get("dhPublic")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        right.get("n").and_then(Value::as_u64).unwrap_or_default(),
    );
    lhs.cmp(&rhs)
}

/// Delete the session `key` names **if this device owns it**.
///
/// The tuple `(keyEpochId, conversationUuid, sessionIdBase64Url)` does not
/// contain `ownDeviceUuid`, so a confirmed or planned key could address another
/// device's record; those are copied byte-equal and never deleted (§10.1/§18),
/// hence the explicit owner check.
fn remove_session_v2(
    plaintext: &mut Value,
    own_device_uuid: Uuid,
    key: &BackupSessionKeyV2,
) -> Result<bool, BackupBudgetError> {
    let epoch_id = key.key_epoch_id.to_string();
    let own_device = own_device_uuid.to_string();
    let conversation = key.conversation_uuid.to_string();
    let Some(epochs) = plaintext.get_mut("keyEpochs").and_then(Value::as_array_mut) else {
        return Err(BackupBudgetError::Malformed("keyEpochs"));
    };
    for epoch in epochs {
        if session_string_v2(epoch, "keyEpochId")? != epoch_id {
            continue;
        }
        let Some(sessions) = epoch
            .get_mut("conversationSessions")
            .and_then(Value::as_array_mut)
        else {
            return Err(BackupBudgetError::Malformed("conversationSessions"));
        };
        let before = sessions.len();
        let mut kept = Vec::with_capacity(before);
        for session in sessions.drain(..) {
            let matches = session_string_v2(&session, "ownDeviceUuid")? == own_device
                && session_string_v2(&session, "conversationUuid")? == conversation
                && session_string_v2(&session, "sessionIdBase64Url")? == key.session_id_base64_url;
            if !matches {
                kept.push(session);
            }
        }
        let removed = before != kept.len();
        *sessions = kept;
        return Ok(removed);
    }
    Ok(false)
}

fn map_seal_error(error: BackupSealError) -> BackupBudgetError {
    match error {
        BackupSealError::Plaintext(error) => BackupBudgetError::Plaintext(error),
        _ => BackupBudgetError::Malformed("plaintext"),
    }
}
