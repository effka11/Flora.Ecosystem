//! Native FCS-2 storage seam — the `flora-client-fscp` v2 ports over process-local maps.
//!
//! Owner: `Flora.Client`. Placement and dependency rule: `next_architecture.md` §8.1; storage
//! rules: `fscp_v2.md` §5.3/§6.5/§7.16a, D22/D26/D35/D37/D38.
//!
//! This is the seam, not the production store: state survives only the process, so a restart is
//! "nothing stored yet" and never a silent plaintext write. The OS keystore/keychain adapter is
//! host glue and implements the same ports.
//!
//! # One store, one owner
//!
//! [`FscpV2ReplayStore`] and [`FscpV2OutboxStore`] carry no owner in their methods, so
//! [`NativeV2Stores`] binds the normalized owner at construction and keeps every map inside that
//! binding. The device, backup, D2D, rotation and session methods do name an owner; a call for a
//! different owner fails closed with [`NativeV2StoreError::ForeignOwner`] instead of reading or
//! writing across accounts.
//!
//! # What is stored
//!
//! Only what the ports define: stored inbound results, consumed ratchet positions, the exact
//! `fscp2:` outbound wire, device bundle records, host-sealed account identity bytes, the sealed
//! backup revision pin/watermark (D22/D26), the received D2D envelope, the pending rotation with
//! its epoch material and the directed-session snapshots (D36). No private key or passphrase is a
//! field of this module: [`Debug`] for the store prints the owner and nothing else,
//! [`SealedAccountIdentityV2`] redacts its bytes, [`FscpV2D2dStoredEnvelopeV2`] redacts the approve
//! token, [`FscpV2RotationEpochMaterialV2`] redacts the epoch keys and [`FscpV2SessionRecordV2`]
//! redacts its §10.1 ratchet state.
//!
//! # Sessions are ratchet material
//!
//! [`FscpV2SessionStore`] keeps a §10.1 session snapshot as-is: the store does no crypto and never
//! reads `state`. The snapshot is ratchet private material, so it lives only in this process-local
//! seam and leaves through [`FscpV2SessionRecordV2::into_session`], which re-validates it; there is
//! no other getter.
//!
//! # Rotation is one step
//!
//! [`FscpV2RotationVault`] persists a rotation before the first `POST .../epochs` and applies an
//! accepted one under a single lock: the new device record, the epoch material and the reset
//! pin/watermark land together with the purge of the previous epoch's devices, epoch material,
//! sealed identity, sessions, replay records and outbox. After
//! [`apply_rotation`](FscpV2RotationVault::apply_rotation) returns `Ok`, nothing stored for the
//! previous epoch can decrypt its history.
//!
//! [`Debug`]: core::fmt::Debug

use std::collections::{BTreeMap, BTreeSet};
use std::future::{Future, ready};
use std::sync::{Mutex, MutexGuard};

use flora_client_fscp::normalize_owner;
use flora_client_fscp::v2::{
    FscpV2DeviceStore, FscpV2OutboxStore, FscpV2ReplayStore, FscpV2SessionRecordV2,
    FscpV2SessionStore, FscpV2StoredDeviceRecord, MessageReplayKeyV2, PersistedOutboundSendV2,
    RatchetPositionV2, SealedAccountIdentityV2, StoredInboundResultV2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2, FscpV2BackupVault};
use flora_client_fscp::v2_d2d::{FscpV2D2dEnvelopeStore, FscpV2D2dStoredEnvelopeV2};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, FscpV2AppliedRotationV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2, FscpV2RotationVault,
};
use uuid::Uuid;

/// Why the native FCS-2 store refused an operation.
#[derive(Debug, thiserror::Error)]
pub enum NativeV2StoreError {
    /// Another thread panicked while holding the lock; the store cannot be trusted afterwards.
    #[error("native FCS-2 store is poisoned")]
    Poisoned,
    /// The store was constructed for an owner that normalizes to an empty string.
    #[error("native FCS-2 store requires a non-empty owner")]
    EmptyOwner,
    /// A device-store call named an owner other than the one this store is bound to.
    #[error("native FCS-2 store is bound to another owner")]
    ForeignOwner,
    /// The store already holds a rotation with a different `(newKeyEpochId, idempotencyKey)`.
    #[error("native FCS-2 store already holds a different pending rotation")]
    PendingRotationMismatch,
    /// `apply_rotation` ran while no rotation was persisted.
    #[error("native FCS-2 store has no pending rotation to apply")]
    MissingPendingRotation,
    /// A persisted rotation could not be re-materialized from its own epoch material.
    ///
    /// [`FscpV2RotationEpochMaterialV2::new`] validates the Ed25519 public half, so a record this
    /// store accepted can never fail the copy; the variant keeps that copy fail-closed instead of
    /// panicking if the invariant is ever broken.
    #[error("native FCS-2 pending rotation material is malformed")]
    MalformedPendingRotation,
}

#[derive(Default)]
struct NativeV2State {
    stored_inbound: BTreeMap<MessageReplayKeyV2, StoredInboundResultV2>,
    ratchet_positions: BTreeSet<RatchetPositionV2>,
    outbox: BTreeMap<Uuid, PersistedOutboundSendV2>,
    devices: BTreeMap<Uuid, FscpV2StoredDeviceRecord>,
    sealed_identities: BTreeMap<Uuid, SealedAccountIdentityV2>,
    revision_pin: Option<BackupRevisionPinV2>,
    watermark: Option<BackupWatermarkV2>,
    pending_envelope: Option<FscpV2D2dStoredEnvelopeV2>,
    pending_rotation: Option<FscpV2PendingRotationV2>,
    applied_epochs: BTreeMap<Uuid, FscpV2RotationEpochMaterialV2>,
    /// Directed sessions keyed by `sessionId` (base64url, 32 bytes).
    sessions: BTreeMap<String, FscpV2SessionRecordV2>,
}

/// The FCS-2 storage ports over a process-local map bound to one normalized owner.
///
/// One value implements [`FscpV2ReplayStore`], [`FscpV2OutboxStore`], [`FscpV2DeviceStore`],
/// [`FscpV2BackupVault`], [`FscpV2D2dEnvelopeStore`], [`FscpV2RotationVault`] and
/// [`FscpV2SessionStore`] with a single [`NativeV2StoreError`], so it can be passed to every
/// orchestrator of `flora_client_fscp::v2`, `v2_backup`, `v2_d2d` and `v2_rotation` without
/// splitting the state across adapters.
///
/// Like the profile store in `fscp.rs`, this is the seam: the platform secure store replaces it
/// behind the same ports and this type never becomes production durability.
pub struct NativeV2Stores {
    owner_norm: String,
    state: Mutex<NativeV2State>,
}

impl NativeV2Stores {
    /// An empty store for `owner_user_uuid`.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::EmptyOwner`] when the owner normalizes to an empty string.
    pub fn new(owner_user_uuid: &str) -> Result<Self, NativeV2StoreError> {
        let owner_norm = normalize_owner(owner_user_uuid);
        if owner_norm.is_empty() {
            return Err(NativeV2StoreError::EmptyOwner);
        }
        Ok(Self {
            owner_norm,
            state: Mutex::new(NativeV2State::default()),
        })
    }

    /// Normalized owner every entry of this store belongs to.
    #[must_use]
    pub fn owner_norm(&self) -> &str {
        &self.owner_norm
    }

    fn lock(&self) -> Result<MutexGuard<'_, NativeV2State>, NativeV2StoreError> {
        self.state.lock().map_err(|_| NativeV2StoreError::Poisoned)
    }

    fn lock_for_owner(
        &self,
        owner_norm: &str,
    ) -> Result<MutexGuard<'_, NativeV2State>, NativeV2StoreError> {
        if normalize_owner(owner_norm) != self.owner_norm {
            return Err(NativeV2StoreError::ForeignOwner);
        }
        self.lock()
    }

    fn with_state<T>(
        &self,
        body: impl FnOnce(&mut NativeV2State) -> T,
    ) -> Result<T, NativeV2StoreError> {
        let mut state = self.lock()?;
        Ok(body(&mut state))
    }

    fn with_owner_state<T>(
        &self,
        owner_norm: &str,
        body: impl FnOnce(&mut NativeV2State) -> T,
    ) -> Result<T, NativeV2StoreError> {
        let mut state = self.lock_for_owner(owner_norm)?;
        Ok(body(&mut state))
    }

    fn with_owner_checked<T>(
        &self,
        owner_norm: &str,
        body: impl FnOnce(&mut NativeV2State) -> Result<T, NativeV2StoreError>,
    ) -> Result<T, NativeV2StoreError> {
        self.with_owner_state(owner_norm, body)
            .and_then(std::convert::identity)
    }

    /// Rebuild a pending rotation as an owned value.
    ///
    /// [`FscpV2PendingRotationV2`] is not `Clone`: its epoch material owns zeroizing private
    /// halves, so the copy goes back through [`FscpV2RotationEpochMaterialV2::new`], which
    /// re-validates the Ed25519 public half.
    fn copy_pending_rotation(
        pending: &FscpV2PendingRotationV2,
    ) -> Result<FscpV2PendingRotationV2, NativeV2StoreError> {
        let material = &pending.epoch_material;
        let epoch_material = FscpV2RotationEpochMaterialV2::new(
            material.key_epoch_id,
            material.root_key.clone(),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: material.ed25519_private_key(),
                ml_dsa65_private_key: material.ml_dsa_65_private_key(),
                ed25519_public_key: &material.ed25519_public_key,
                ml_dsa65_public_key: &material.ml_dsa_65_public_key,
            },
        )
        .map_err(|_| NativeV2StoreError::MalformedPendingRotation)?;
        Ok(FscpV2PendingRotationV2 {
            new_key_epoch_id: pending.new_key_epoch_id,
            idempotency_key: pending.idempotency_key,
            body: pending.body.clone(),
            reset: pending.reset,
            new_device: pending.new_device.clone(),
            epoch_material,
        })
    }

    /// Own-side key epoch of a stored session snapshot.
    ///
    /// A session belongs to the initiator when the record's device is the state's
    /// `initiatorDeviceUuid`, so its own-side epoch is `initiatorKeyEpochId`; otherwise it is
    /// the responder's and the epoch is `responderKeyEpochId`. The store does not validate the
    /// state, so a missing or non-UUID field leaves the scope unknown and yields `None`; the
    /// rotation treats such a record as previous-epoch material.
    fn session_own_epoch(record: &FscpV2SessionRecordV2) -> Option<Uuid> {
        let state = record.state.as_object()?;
        let initiator_device = Uuid::parse_str(state.get("initiatorDeviceUuid")?.as_str()?).ok()?;
        let epoch_field = if initiator_device == record.own_device_uuid {
            "initiatorKeyEpochId"
        } else {
            "responderKeyEpochId"
        };
        Uuid::parse_str(state.get(epoch_field)?.as_str()?).ok()
    }
}

impl core::fmt::Debug for NativeV2Stores {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NativeV2Stores")
            .field("owner_norm", &self.owner_norm)
            .finish_non_exhaustive()
    }
}

impl FscpV2ReplayStore for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn get_stored_inbound(
        &self,
        key: &MessageReplayKeyV2,
    ) -> impl Future<Output = Result<Option<StoredInboundResultV2>, Self::Error>> {
        ready(self.with_state(|state| state.stored_inbound.get(key).cloned()))
    }

    fn put_stored_inbound(
        &mut self,
        result: &StoredInboundResultV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_state(|state| {
            state.ratchet_positions.insert(result.keys.position.clone());
            state
                .stored_inbound
                .insert(result.keys.message, result.clone());
        }))
    }

    fn has_ratchet_position(
        &self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<bool, Self::Error>> {
        ready(self.with_state(|state| state.ratchet_positions.contains(position)))
    }

    fn put_ratchet_position(
        &mut self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_state(|state| {
            state.ratchet_positions.insert(position.clone());
        }))
    }
}

impl FscpV2OutboxStore for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn get_pending_send(
        &self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<PersistedOutboundSendV2>, Self::Error>> {
        ready(self.with_state(|state| state.outbox.get(message_uuid).cloned()))
    }

    fn put_pending_send(
        &mut self,
        send: &PersistedOutboundSendV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_state(|state| {
            state.outbox.insert(send.message_uuid, send.clone());
        }))
    }

    fn clear_pending_send(
        &mut self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_state(|state| {
            state.outbox.remove(message_uuid);
        }))
    }
}

impl FscpV2DeviceStore for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn get_device_record(
        &self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2StoredDeviceRecord>, Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| state.devices.get(device_uuid).cloned()))
    }

    fn put_device_record(
        &mut self,
        owner_norm: &str,
        record: &FscpV2StoredDeviceRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.devices.insert(record.device_uuid, record.clone());
        }))
    }

    fn delete_device_record(
        &mut self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.devices.remove(device_uuid);
        }))
    }

    fn get_sealed_account_identity(
        &self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
    ) -> impl Future<Output = Result<Option<SealedAccountIdentityV2>, Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.sealed_identities.get(key_epoch_id).cloned()
        }))
    }

    fn put_sealed_account_identity(
        &mut self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
        sealed: &SealedAccountIdentityV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state
                .sealed_identities
                .insert(*key_epoch_id, sealed.clone());
        }))
    }
}

impl FscpV2SessionStore for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn get_session(
        &self,
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Option<FscpV2SessionRecordV2>, Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| state.sessions.get(session_id).cloned()))
    }

    fn put_session(
        &mut self,
        owner_norm: &str,
        record: &FscpV2SessionRecordV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state
                .sessions
                .insert(record.session_id.clone(), record.clone());
        }))
    }

    fn delete_session(
        &mut self,
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.sessions.remove(session_id);
        }))
    }
}

impl FscpV2BackupVault for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn get_revision_pin(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupRevisionPinV2>, Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| state.revision_pin))
    }

    fn put_revision_pin(
        &mut self,
        owner_norm: &str,
        pin: &BackupRevisionPinV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.revision_pin = Some(*pin);
        }))
    }

    fn get_watermark(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupWatermarkV2>, Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| state.watermark))
    }

    fn put_watermark(
        &mut self,
        owner_norm: &str,
        watermark: &BackupWatermarkV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.watermark = Some(*watermark);
        }))
    }
}

impl FscpV2D2dEnvelopeStore for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn get_pending_envelope(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2D2dStoredEnvelopeV2>, Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| state.pending_envelope.clone()))
    }

    fn put_pending_envelope(
        &mut self,
        owner_norm: &str,
        envelope: &FscpV2D2dStoredEnvelopeV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.pending_envelope = Some(envelope.clone());
        }))
    }

    fn clear_pending_envelope(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.pending_envelope = None;
        }))
    }
}

impl FscpV2RotationVault for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn get_pending_rotation(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingRotationV2>, Self::Error>> {
        ready(self.with_owner_checked(owner_norm, |state| {
            state
                .pending_rotation
                .as_ref()
                .map(Self::copy_pending_rotation)
                .transpose()
        }))
    }

    fn put_pending_rotation(
        &mut self,
        owner_norm: &str,
        pending: &FscpV2PendingRotationV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_checked(owner_norm, |state| {
            if let Some(existing) = state.pending_rotation.as_ref()
                && (existing.new_key_epoch_id != pending.new_key_epoch_id
                    || existing.idempotency_key != pending.idempotency_key)
            {
                return Err(NativeV2StoreError::PendingRotationMismatch);
            }
            state.pending_rotation = Some(Self::copy_pending_rotation(pending)?);
            Ok(())
        }))
    }

    fn clear_pending_rotation(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.pending_rotation = None;
        }))
    }

    fn apply_rotation(
        &mut self,
        owner_norm: &str,
        applied: &FscpV2AppliedRotationV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_checked(owner_norm, |state| {
            let pending = state
                .pending_rotation
                .as_ref()
                .ok_or(NativeV2StoreError::MissingPendingRotation)?;
            if pending.new_key_epoch_id != applied.reset.new_key_epoch_id
                || applied.new_device.key_epoch_id != applied.reset.new_key_epoch_id
            {
                return Err(NativeV2StoreError::PendingRotationMismatch);
            }
            let previous = applied.reset.previous_primary_key_epoch_id;
            let pending = state
                .pending_rotation
                .take()
                .ok_or(NativeV2StoreError::MissingPendingRotation)?;
            // Everything below runs under the one lock, so a reader sees either the previous
            // epoch fully intact or the new one fully applied. The material an earlier rotation
            // stored for the epoch just dropped must not survive it.
            state.applied_epochs.remove(&previous);
            state
                .applied_epochs
                .insert(pending.new_key_epoch_id, pending.epoch_material);
            state
                .devices
                .retain(|_, record| record.key_epoch_id != previous);
            state
                .devices
                .insert(applied.new_device.device_uuid, applied.new_device.clone());
            state.sealed_identities.remove(&previous);
            // Sessions are ratchet material scoped to the epoch that owns this side: a session
            // whose own side belongs to the previous epoch cannot be advanced after the rotation,
            // so it must not survive it. A record whose epoch cannot be read is un-classifiable
            // and dropped fail-closed; sessions of any other epoch stay byte-identical.
            state.sessions.retain(|_, record| {
                Self::session_own_epoch(record).is_some_and(|epoch| epoch != previous)
            });
            // Conservative purge: replay keys and the outbox carry no epoch tag, so the previous
            // epoch's entries cannot be filtered out. Dropping them wholesale keeps the port
            // invariant: after the rotation nothing local decrypts previous-epoch history and a
            // replayed old wire is unwrapped (and fails) instead of being served from the store.
            state.stored_inbound.clear();
            state.ratchet_positions.clear();
            state.outbox.clear();
            state.revision_pin = Some(applied.reset.revision_pin);
            state.watermark = Some(applied.reset.backup_watermark);
            Ok(())
        }))
    }
}
