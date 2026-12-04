//! Native FCS-2 storage seam — the three `flora-client-fscp::v2` ports over process-local maps.
//!
//! Owner: `Flora.Client`. Placement and dependency rule: `next_architecture.md` §8.1; storage
//! rules: `fscp_v2.md` §5.3/§6.5/§7.16a, D37/D38.
//!
//! This is the seam, not the production store: state survives only the process, so a restart is
//! "nothing stored yet" and never a silent plaintext write. The OS keystore/keychain adapter is
//! host glue and implements the same three ports.
//!
//! # One store, one owner
//!
//! [`FscpV2ReplayStore`] and [`FscpV2OutboxStore`] carry no owner in their methods, so
//! [`NativeV2Stores`] binds the normalized owner at construction and keeps every map inside that
//! binding. The device methods do name an owner; a call for a different owner fails closed with
//! [`NativeV2StoreError::ForeignOwner`] instead of reading or writing across accounts.
//!
//! # What is stored
//!
//! Only what the ports define: stored inbound results, consumed ratchet positions, the exact
//! `fscp2:` outbound wire, device bundle records and host-sealed account identity bytes. No private
//! key or passphrase is a field of this module: [`Debug`] for the store prints the owner and
//! nothing else, and [`SealedAccountIdentityV2`] already redacts its bytes.
//!
//! [`Debug`]: core::fmt::Debug

use std::collections::{BTreeMap, BTreeSet};
use std::future::{Future, ready};
use std::sync::{Mutex, MutexGuard};

use flora_client_fscp::normalize_owner;
use flora_client_fscp::v2::{
    FscpV2DeviceStore, FscpV2OutboxStore, FscpV2ReplayStore, FscpV2StoredDeviceRecord,
    MessageReplayKeyV2, PersistedOutboundSendV2, RatchetPositionV2, SealedAccountIdentityV2,
    StoredInboundResultV2,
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
}

#[derive(Default)]
struct NativeV2State {
    stored_inbound: BTreeMap<MessageReplayKeyV2, StoredInboundResultV2>,
    ratchet_positions: BTreeSet<RatchetPositionV2>,
    outbox: BTreeMap<Uuid, PersistedOutboundSendV2>,
    devices: BTreeMap<Uuid, FscpV2StoredDeviceRecord>,
    sealed_identities: BTreeMap<Uuid, SealedAccountIdentityV2>,
}

/// The FCS-2 storage ports over a process-local map bound to one normalized owner.
///
/// One value implements [`FscpV2ReplayStore`], [`FscpV2OutboxStore`] and [`FscpV2DeviceStore`] with
/// a single [`NativeV2StoreError`], so it can be passed to every orchestrator of
/// `flora_client_fscp::v2` without splitting the state across adapters.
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
