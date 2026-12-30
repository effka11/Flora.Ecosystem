//! Backup merge v2: union epochs and CAS-loser reconciliation (`fscp_v2.md`
//! §10.1, D44/D45).
//!
//! The backup is user-level: several devices of one account write the same
//! record. A device keeps its own `ownDeviceUuid` sessions current and copies
//! every other device's sessions as opaque bytes; epochs are unioned by
//! `keyEpochId` with byte-equal material. A duplicate epoch whose `status`,
//! `rootKey` or identity halves differ is a `merge_conflict` — the merge never
//! picks a winner (no silent overwrite).
//!
//! Only a change of the epoch set bumps `epochSetRevision`; a session-only merge
//! keeps it, because the server rejects a cosmetic bump whose commitment hash
//! did not change (D45). The hash itself is always recomputed from the union,
//! which yields the same bytes when the set is unchanged.
//!
//! Size limits are deliberately not enforced here: the union of two valid
//! backups may exceed the D62 budget, and [`super::backup_budget`] decides
//! whether the client may still write (prune or refuse). Structure is
//! validated, limits are not.

use std::collections::BTreeMap;

use fscp_core::v2::{BackupErrorV2, validate_backup_plaintext_v2};
use serde_json::Value;
use uuid::Uuid;

use crate::v2::backup::{
    backup_plaintext_primary_key_epoch_id_v2, epoch_set_entries_v2,
    epoch_set_hash_for_plaintext_v2, normalize_backup_plaintext_v2,
};
use crate::v2::error::{BackupMergeError, BackupSealError};

const EPOCH_KEYS: &[&str] = &[
    "accountIdentityEd25519PrivateKeyBase64Url",
    "accountIdentityEd25519PublicKeyBase64Url",
    "accountIdentityMlDsa65PrivateKeyBase64Url",
    "accountIdentityMlDsa65PublicKeyBase64Url",
    "conversationSessions",
    "keyEpochId",
    "rootKeyBase64Url",
    "status",
];

/// Input of one user-level merge.
#[derive(Clone, Copy)]
pub struct BackupMergeInputV2<'a> {
    /// This installation's device; its sessions are the only ones updated.
    pub own_device_uuid: Uuid,
    /// Locally built plaintext (fresh state of this device).
    pub own: &'a Value,
    /// Plaintext opened from the server record the write lost against.
    pub foreign: &'a Value,
    /// `epochSetRevision` of the server record being replaced.
    pub previous_epoch_set_revision: u64,
    /// Current primary epoch from the epoch registry; both sides must agree.
    pub authorized_primary_key_epoch_id: Uuid,
}

impl core::fmt::Debug for BackupMergeInputV2<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("BackupMergeInputV2")
            .field("own_device_uuid", &self.own_device_uuid)
            .field("own", &"<redacted>")
            .field("foreign", &"<redacted>")
            .field(
                "previous_epoch_set_revision",
                &self.previous_epoch_set_revision,
            )
            .field(
                "authorized_primary_key_epoch_id",
                &self.authorized_primary_key_epoch_id,
            )
            .finish()
    }
}

/// Result of the merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupMergeResultV2 {
    /// Union plaintext, sorted and shape-validated.
    pub plaintext: Value,
    /// Whether the epoch set (id/status/identity) changed against the server.
    pub epoch_set_changed: bool,
    /// `epochSetRevision` to seal: `previous + 1` only when changed.
    pub epoch_set_revision: u64,
    /// Commitment hash of the union.
    pub epoch_set_hash_base64_url: String,
    /// Sessions owned by this device in the result.
    pub own_sessions: usize,
    /// Sessions owned by other devices in the result.
    pub foreign_sessions: usize,
}

/// Merge the local plaintext into the server plaintext (D44).
///
/// # Errors
///
/// [`BackupMergeError::EpochMismatch`] when either side is not on the
/// authorized primary epoch, [`BackupMergeError::Conflict`] for a duplicate
/// epoch with different material, and [`BackupMergeError::Plaintext`]/
/// [`BackupMergeError::Malformed`] for a structurally broken input.
pub fn merge_backup_plaintext_v2(
    input: &BackupMergeInputV2<'_>,
) -> Result<BackupMergeResultV2, BackupMergeError> {
    let own_primary = backup_plaintext_primary_key_epoch_id_v2(input.own)?;
    let foreign_primary = backup_plaintext_primary_key_epoch_id_v2(input.foreign)?;
    if own_primary != input.authorized_primary_key_epoch_id
        || foreign_primary != input.authorized_primary_key_epoch_id
    {
        return Err(BackupMergeError::EpochMismatch);
    }
    validate_shape_v2(input.own)?;
    validate_shape_v2(input.foreign)?;

    let own_epochs = epoch_map_v2(input.own)?;
    let foreign_epochs = epoch_map_v2(input.foreign)?;

    let mut merged: BTreeMap<String, Value> = BTreeMap::new();
    for (epoch_id, foreign_epoch) in &foreign_epochs {
        match own_epochs.get(epoch_id) {
            Some(own_epoch) => {
                merged.insert(
                    epoch_id.clone(),
                    union_epoch_v2(epoch_id, own_epoch, foreign_epoch, input)?,
                );
            }
            None => {
                merged.insert(epoch_id.clone(), (*foreign_epoch).clone());
            }
        }
    }
    for (epoch_id, own_epoch) in &own_epochs {
        if !foreign_epochs.contains_key(epoch_id) {
            merged.insert(epoch_id.clone(), (*own_epoch).clone());
        }
    }

    let mut plaintext = serde_json::json!({
        "primaryKeyEpochId": own_primary.to_string(),
        "keyEpochs": merged.into_values().collect::<Vec<_>>(),
    });
    plaintext = normalize_backup_plaintext_v2(&plaintext).map_err(map_seal_error)?;
    validate_shape_v2(&plaintext)?;

    let epoch_set_changed = epoch_commitment_v2(&plaintext)? != epoch_commitment_v2(input.foreign)?;
    let epoch_set_revision = if epoch_set_changed || input.previous_epoch_set_revision == 0 {
        input.previous_epoch_set_revision.saturating_add(1)
    } else {
        input.previous_epoch_set_revision
    };
    let epoch_set_hash_base64_url = epoch_set_hash_for_plaintext_v2(&plaintext)?;
    let (own_sessions, foreign_sessions) = count_sessions_v2(&plaintext, input.own_device_uuid)?;

    Ok(BackupMergeResultV2 {
        plaintext,
        epoch_set_changed,
        epoch_set_revision,
        epoch_set_hash_base64_url,
        own_sessions,
        foreign_sessions,
    })
}

fn map_seal_error(error: BackupSealError) -> BackupMergeError {
    match error {
        BackupSealError::Plaintext(error) => BackupMergeError::Plaintext(error),
        _ => BackupMergeError::Malformed("plaintext"),
    }
}

fn validate_shape_v2(plaintext: &Value) -> Result<(), BackupMergeError> {
    match validate_backup_plaintext_v2(plaintext) {
        Err(BackupErrorV2::TooLarge(_)) => Ok(()),
        other => other.map_err(BackupMergeError::Plaintext),
    }
}

fn epoch_map_v2(plaintext: &Value) -> Result<BTreeMap<String, &Value>, BackupMergeError> {
    let epochs = plaintext
        .get("keyEpochs")
        .and_then(Value::as_array)
        .ok_or(BackupMergeError::Malformed("keyEpochs"))?;
    let mut map = BTreeMap::new();
    for epoch in epochs {
        let epoch_id = epoch
            .get("keyEpochId")
            .and_then(Value::as_str)
            .ok_or(BackupMergeError::Malformed("keyEpochId"))?;
        if map.insert(epoch_id.to_owned(), epoch).is_some() {
            return Err(BackupMergeError::Malformed("duplicate keyEpochId"));
        }
    }
    Ok(map)
}

fn union_epoch_v2(
    epoch_id: &str,
    own: &Value,
    foreign: &Value,
    input: &BackupMergeInputV2<'_>,
) -> Result<Value, BackupMergeError> {
    for field in [
        "status",
        "rootKeyBase64Url",
        "accountIdentityEd25519PrivateKeyBase64Url",
        "accountIdentityMlDsa65PrivateKeyBase64Url",
        "accountIdentityEd25519PublicKeyBase64Url",
        "accountIdentityMlDsa65PublicKeyBase64Url",
    ] {
        let own_value = own
            .get(field)
            .ok_or(BackupMergeError::Malformed("keyEpoch field"))?;
        let foreign_value = foreign
            .get(field)
            .ok_or(BackupMergeError::Malformed("keyEpoch field"))?;
        if own_value != foreign_value {
            return Err(BackupMergeError::Conflict {
                key_epoch_id: epoch_id.to_owned(),
                field,
            });
        }
    }

    let own_sessions = session_array_v2(own)?;
    let foreign_sessions = session_array_v2(foreign)?;
    let mut sessions: BTreeMap<SessionSortKey, Value> = BTreeMap::new();
    for session in foreign_sessions {
        if sessions
            .insert(session_sort_key(session)?, session.clone())
            .is_some()
        {
            return Err(BackupMergeError::Malformed("duplicate session key"));
        }
    }
    for session in own_sessions {
        let key = session_sort_key(session)?;
        let own_device = session
            .get("ownDeviceUuid")
            .and_then(Value::as_str)
            .ok_or(BackupMergeError::Malformed("ownDeviceUuid"))?;
        let is_own = own_device == input.own_device_uuid.to_string();
        match sessions.entry(key) {
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                if is_own {
                    // Our local state is authoritative for our own sessions.
                    entry.insert(session.clone());
                }
                // Foreign bytes win; the owner updates them on its next write.
            }
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(session.clone());
            }
        }
    }

    let mut object = serde_json::Map::new();
    for field in EPOCH_KEYS {
        let value = own
            .get(*field)
            .ok_or(BackupMergeError::Malformed("keyEpoch field"))?;
        if *field != "conversationSessions" {
            object.insert((*field).to_owned(), value.clone());
        }
    }
    object.insert(
        "conversationSessions".to_owned(),
        Value::Array(sessions.into_values().collect()),
    );
    Ok(Value::Object(object))
}

fn session_array_v2(epoch: &Value) -> Result<&Vec<Value>, BackupMergeError> {
    epoch
        .get("conversationSessions")
        .and_then(Value::as_array)
        .ok_or(BackupMergeError::Malformed("conversationSessions"))
}

type SessionSortKey = (String, String, String, String, String);

fn session_sort_key(session: &Value) -> Result<SessionSortKey, BackupMergeError> {
    let field = |name: &'static str| -> Result<String, BackupMergeError> {
        session
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(BackupMergeError::Malformed(name))
    };
    Ok((
        field("conversationUuid")?,
        field("ownDeviceUuid")?,
        field("peerUserUuid")?,
        field("peerDeviceUuid")?,
        field("sessionIdBase64Url")?,
    ))
}

fn epoch_commitment_v2(
    plaintext: &Value,
) -> Result<Vec<(String, String, String, String)>, BackupMergeError> {
    let entries = epoch_set_entries_v2(plaintext)?;
    Ok(entries
        .into_iter()
        .map(|entry| {
            (
                entry.key_epoch_id,
                entry.status,
                entry.ed25519_public_key_base64_url,
                entry.ml_dsa65_public_key_base64_url,
            )
        })
        .collect())
}

fn count_sessions_v2(
    plaintext: &Value,
    own_device_uuid: Uuid,
) -> Result<(usize, usize), BackupMergeError> {
    let own_device = own_device_uuid.to_string();
    let mut own = 0;
    let mut foreign = 0;
    for epoch in plaintext
        .get("keyEpochs")
        .and_then(Value::as_array)
        .ok_or(BackupMergeError::Malformed("keyEpochs"))?
    {
        for session in session_array_v2(epoch)? {
            let device = session
                .get("ownDeviceUuid")
                .and_then(Value::as_str)
                .ok_or(BackupMergeError::Malformed("ownDeviceUuid"))?;
            if device == own_device {
                own += 1;
            } else {
                foreign += 1;
            }
        }
    }
    Ok((own, foreign))
}
