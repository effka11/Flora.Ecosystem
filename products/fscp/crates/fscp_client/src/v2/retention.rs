//! Pre-key private-half retention (`fscp_v2.md` §3.3, D43/D58).
//!
//! Three independent retention rules:
//!
//! - a **reserved** OPK private half is deleted only after the server confirmed
//!   `reserved → discarded`; lease TTL expiry alone never authorizes deletion
//!   (the OPK is discarded, not returned to `available`);
//! - a **consumed** OPK private half stays until every stored message that
//!   references its `preKeyId` is decrypted; if no referencing message exists
//!   yet, it stays until the user explicitly deletes history. The same
//!   `consumed` OPK may be re-referenced only by the same
//!   `(senderDeviceUuid, sessionId)` handshake;
//! - the **signed pre-key** private half stays for the whole `keyEpochId` and
//!   for every outstanding lease; it becomes deletable only when the epoch is
//!   retired.
//!
//! The module is pure bookkeeping: bytes never pass through it, so it can be
//! persisted as counters/ids by the host without exposing private material.

use std::collections::BTreeMap;

use uuid::Uuid;

/// Failure of a retention rule.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PreKeyRetentionError {
    /// A different signed pre-key was published for an epoch (D34 forbids it).
    #[error("pre-keys: signed pre-key cannot change within an epoch")]
    SignedPreKeyChangedWithinEpoch,
    /// A `consumed` OPK was referenced by another sender device or session.
    #[error("pre-keys: consumed pre-key belongs to another sender/session handshake")]
    ForeignSessionReuse,
    /// The pre-key is unknown to this device's retention state.
    #[error("pre-keys: pre-key is not retained by this device")]
    UnknownPreKey,
}

/// Signed pre-key retention for the current and retired epochs.
#[derive(Debug, Default, Clone)]
pub struct SignedPreKeyRetentionV2 {
    entries: BTreeMap<Uuid, SignedPreKeyEntryV2>,
}

#[derive(Debug, Clone, Copy)]
struct SignedPreKeyEntryV2 {
    signed_pre_key_id: Uuid,
    retired: bool,
}

impl SignedPreKeyRetentionV2 {
    /// Empty retention state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the signed pre-key a device published for an epoch.
    ///
    /// # Errors
    ///
    /// [`PreKeyRetentionError::SignedPreKeyChangedWithinEpoch`] when the epoch
    /// already carries another signed pre-key (D34: unchanged within an epoch).
    pub fn note_published(
        &mut self,
        key_epoch_id: Uuid,
        signed_pre_key_id: Uuid,
    ) -> Result<(), PreKeyRetentionError> {
        match self.entries.get_mut(&key_epoch_id) {
            Some(entry) if entry.signed_pre_key_id != signed_pre_key_id => {
                Err(PreKeyRetentionError::SignedPreKeyChangedWithinEpoch)
            }
            Some(_) => Ok(()),
            None => {
                self.entries.insert(
                    key_epoch_id,
                    SignedPreKeyEntryV2 {
                        signed_pre_key_id,
                        retired: false,
                    },
                );
                Ok(())
            }
        }
    }

    /// Mark an epoch as retired (rotation/recovery moved away from it).
    pub fn note_epoch_retired(&mut self, key_epoch_id: Uuid) {
        if let Some(entry) = self.entries.get_mut(&key_epoch_id) {
            entry.retired = true;
        }
    }

    /// The signed pre-key currently published for an epoch.
    #[must_use]
    pub fn signed_pre_key_id(&self, key_epoch_id: Uuid) -> Option<Uuid> {
        self.entries
            .get(&key_epoch_id)
            .map(|entry| entry.signed_pre_key_id)
    }

    /// Whether the private half may be deleted.
    ///
    /// Only a retired epoch allows deletion: while the epoch is current, any
    /// outstanding lease may still reference the signed pre-key.
    #[must_use]
    pub fn may_delete_private_half(&self, key_epoch_id: Uuid, signed_pre_key_id: Uuid) -> bool {
        self.entries
            .get(&key_epoch_id)
            .is_some_and(|entry| entry.retired && entry.signed_pre_key_id == signed_pre_key_id)
    }

    /// Epochs with a retained signed pre-key.
    #[must_use]
    pub fn retained_epochs(&self) -> Vec<Uuid> {
        self.entries.keys().copied().collect()
    }
}

/// A `consumed` one-time pre-key and the handshake that owns it.
#[derive(Debug, Clone, Copy)]
struct ConsumedPreKeyRecordV2 {
    undecrypted_messages: u32,
    decrypted_messages: u32,
    released_by_user: bool,
}

/// Retention of `consumed` one-time pre-key private halves.
#[derive(Debug, Default, Clone)]
pub struct ConsumedPreKeyRetentionV2 {
    session_by_pre_key: BTreeMap<String, (Uuid, String)>,
    records: BTreeMap<String, ConsumedPreKeyRecordV2>,
}

impl ConsumedPreKeyRetentionV2 {
    /// Empty retention state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The handshake of a retained `consumed` OPK, when known.
    #[must_use]
    pub fn owning_handshake<'a>(&'a self, pre_key_id: &str) -> Option<(Uuid, &'a str)> {
        self.session_by_pre_key
            .get(pre_key_id)
            .map(|(device_uuid, session_id)| (*device_uuid, session_id.as_str()))
    }

    /// Note an inbound (or repeated handshake-carrying) message that references
    /// a `consumed` OPK of this session.
    ///
    /// # Errors
    ///
    /// [`PreKeyRetentionError::ForeignSessionReuse`] when the pre-key was
    /// consumed by a different sender device or a different `sessionId`.
    pub fn note_referencing_message(
        &mut self,
        pre_key_id: &str,
        sender_device_uuid: Uuid,
        session_id: &str,
    ) -> Result<(), PreKeyRetentionError> {
        match self.session_by_pre_key.get(pre_key_id) {
            Some((owner_device, owner_session)) => {
                if *owner_device != sender_device_uuid || owner_session.as_str() != session_id {
                    return Err(PreKeyRetentionError::ForeignSessionReuse);
                }
                let record = self
                    .records
                    .get_mut(pre_key_id)
                    .ok_or(PreKeyRetentionError::UnknownPreKey)?;
                record.undecrypted_messages = record.undecrypted_messages.saturating_add(1);
                Ok(())
            }
            None => {
                self.session_by_pre_key.insert(
                    pre_key_id.to_string(),
                    (sender_device_uuid, session_id.to_string()),
                );
                self.records.insert(
                    pre_key_id.to_string(),
                    ConsumedPreKeyRecordV2 {
                        undecrypted_messages: 1,
                        decrypted_messages: 0,
                        released_by_user: false,
                    },
                );
                Ok(())
            }
        }
    }

    /// Note that one stored message referencing the pre-key was decrypted.
    ///
    /// Unknown ids are ignored: a decrypted message that never stored a
    /// reference cannot extend retention.
    pub fn note_message_decrypted(&mut self, pre_key_id: &str) {
        if let Some(record) = self.records.get_mut(pre_key_id) {
            record.undecrypted_messages = record.undecrypted_messages.saturating_sub(1);
            record.decrypted_messages = record.decrypted_messages.saturating_add(1);
        }
    }

    /// Explicit user history deletion lifts the "no message yet" retention.
    pub fn release_for_user_history_delete(&mut self, pre_key_id: &str) {
        if let Some(record) = self.records.get_mut(pre_key_id) {
            record.released_by_user = true;
        }
    }

    /// Whether the private half may be deleted.
    ///
    /// `true` only when every referencing message was decrypted, or the user
    /// explicitly deleted history; a consumed OPK with no referencing message
    /// is retained.
    #[must_use]
    pub fn may_delete_private_half(&self, pre_key_id: &str) -> bool {
        match self.records.get(pre_key_id) {
            Some(record) => {
                record.released_by_user
                    || (record.decrypted_messages > 0 && record.undecrypted_messages == 0)
            }
            None => false,
        }
    }

    /// Number of undecrypted messages still referencing the pre-key.
    #[must_use]
    pub fn undecrypted_references(&self, pre_key_id: &str) -> u32 {
        self.records
            .get(pre_key_id)
            .map_or(0, |record| record.undecrypted_messages)
    }

    /// Retained pre-key ids.
    #[must_use]
    pub fn retained_pre_key_ids(&self) -> Vec<String> {
        self.records.keys().cloned().collect()
    }
}

/// Lifecycle of a `reserved` one-time pre-key private half (D43).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservedPreKeyPrivateHalfV2 {
    pre_key_id: String,
    discarded_confirmed: bool,
}

impl ReservedPreKeyPrivateHalfV2 {
    /// A freshly leased (`reserved`) pre-key.
    #[must_use]
    pub fn new(pre_key_id: &str) -> Self {
        Self {
            pre_key_id: pre_key_id.to_string(),
            discarded_confirmed: false,
        }
    }

    /// The lease TTL elapsed; the server discards the reservation.
    ///
    /// This alone never authorizes deletion: only the server-confirmed
    /// `reserved → discarded` transition does.
    pub fn note_lease_expired(&mut self) {
        // Intentionally no state change: expiry is not a deletion permission.
    }

    /// The server confirmed `reserved → discarded`.
    pub fn note_discarded_confirmed(&mut self) {
        self.discarded_confirmed = true;
    }

    /// Whether the private half may be deleted.
    #[must_use]
    pub fn may_delete(&self) -> bool {
        self.discarded_confirmed
    }

    /// The pre-key id.
    #[must_use]
    pub fn pre_key_id(&self) -> &str {
        &self.pre_key_id
    }
}
