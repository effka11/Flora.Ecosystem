#![forbid(unsafe_code)]
//! Web FCS-2 storage seam — the `flora-client-fscp` v2 ports over a single-realm `RefCell`.
//!
//! Owner: `Flora.Client`. Placement and dependency rule: `architecture.md` §8.1; storage
//! rules: `fscp_v2.md` §5.3/§6.5/§7.16a and D22/D26/D35/D37/D38.
//!
//! [`WebFscpV2Store::new`] is the realm-local seam: state lives only in this realm, so a reload is
//! "nothing stored yet" and never a silent plaintext write. [`WebFscpV2Store::open`] is the
//! durable adapter: the same ports are sealed as one `fscp.v2` envelope under a non-extractable
//! DEK ([`super::fscp_v2_persist`]), and [`WebFscpV2Store::persist`] writes the next revision. The
//! wasm realm is single-threaded, so the state sits in a [`RefCell`] instead of the native seam's
//! `Mutex`; a borrow that is already taken fails closed with [`WebFscpV2StoreError::Borrowed`]
//! instead of panicking.
//!
//! # One store, one owner
//!
//! [`FscpV2ReplayStore`] and [`FscpV2OutboxStore`] carry no owner in their methods, so
//! [`WebFscpV2Store`] binds the normalized owner at construction and keeps every map inside that
//! binding. The device and session methods do name an owner; a call for a different owner fails
//! closed with [`WebFscpV2StoreError::ForeignOwner`] instead of reading or writing across accounts.
//!
//! # What is stored
//!
//! Only what the ports define: stored inbound results and consumed ratchet positions, the exact
//! `fscp2:` outbound wire kept until ack, device bundle records, host-sealed account identity
//! bytes, directed-session snapshots, the pending rotation/bootstrap records, every applied epoch
//! material, the backup revision pin/watermark and the private v2 device material of one
//! device/epoch ([`FscpV2DeviceMaterialV2`]). The material types own private keys and are kept
//! zeroizing; they leave through the kernel's ports, never as copied halves. [`Debug`] for the
//! store prints the owner and the material's public `deviceKeyId`, nothing else.
//!
//! # Sender identity anchors
//!
//! [`WebFscpV2Store::record_sender_identity`] caches the account identity a sender presented for
//! `(senderUserUuid, keyEpochId)` in [`WebFscpV2State`]. The anchors are public key halves and are
//! sealed by [`WebFscpV2Store::persist`] with the rest of the state; [`WebFscpV2Store::open`]
//! restores them, so the D54 comparison keeps its anchor across a reload. Stores of different
//! owners share nothing.
//!
//! # Entropy
//!
//! [`WebFscpV2Store::ensure_device_material`] draws every key from [`WebSecureRandom`], which is
//! the browser CSPRNG: it works in the wasm artifact and has no usable non-wasm backend, so a host
//! harness calls [`WebFscpV2Store::ensure_device_material_with_rng`] with its own
//! `fscp_crypto::random::SecureRandom` instead. The RNG-free entry point is the production path;
//! the RNG-taking one is the seam every target can drive.
//!
//! # Rotation and bootstrap vaults
//!
//! [`FscpV2RotationVault`] and [`FscpV2BootstrapVault`] run over the same state: the pending
//! record, applied epoch materials and the backup revision pin/watermark live next to the delivery
//! maps and are sealed by the same durable adapter. Both applies run inside one `RefCell` borrow
//! and drop the previous epoch's local material before they return.
//!
//! # Deliberately absent in this slice
//!
//! No v2 backup/D2D vaults and no facade wiring: the inbound/outbound orchestration
//! (`gate_inbound_dm_v2`, `persist_outbound_send_v2`, …) and the remaining backup ports land in
//! their own slices, exactly as in `flora-client-native`. The durable adapter seals and restores
//! whatever the ports hold; it does not decide when persistence runs, so the caller batches
//! mutations and calls [`WebFscpV2Store::persist`] under its owner serializer.
//!
//! [`Debug`]: core::fmt::Debug

use std::cell::{Ref, RefCell, RefMut};
use std::collections::{BTreeMap, BTreeSet};
use std::future::{Future, ready};
use std::rc::Rc;

use zeroize::Zeroizing;

use flora_client_fscp::normalize_owner;
use flora_client_fscp::v2::{
    AccountIdentityPublicV2, FSCP_V2_MAX_IDENTITY_ANCHORS, FSCP_V2_MAX_RATCHET_POSITIONS,
    FSCP_V2_MAX_STORED_INBOUND, FscpV2DeviceStore, FscpV2OutboxStore, FscpV2ReplayStore,
    FscpV2SessionRecordV2, FscpV2SessionStore, FscpV2StoredDeviceRecord, MessageReplayKeyV2,
    PersistedOutboundSendV2, RatchetPositionV2, SealedAccountIdentityV2, StoredInboundResultV2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2, FscpV2BackupVault};
use flora_client_fscp::v2_bootstrap::{
    FscpV2AppliedBootstrapV2, FscpV2BootstrapVault, FscpV2PendingBootstrapV2,
};
use flora_client_fscp::v2_d2d::D2dEpochMaterialV2;
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialError, FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialSpecV2,
    FscpV2DeviceMaterialV2, verify_recovered_account_identity_v2,
};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, FscpV2AppliedRotationV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2, FscpV2RotationVault,
};
use fscp_client::v2::BackupSessionEntryV2;
use fscp_crypto::random::SecureRandom;
use fscp_crypto::v2::RootKey;
use uuid::Uuid;

use super::WebSecureRandom;
use super::fscp_v2_persist::{
    FSCP_V2_MAX_OWN_PLAINTEXTS, V2StatePlatform, decode_state, encode_state, web_v2_platform,
};

/// Why the web FCS-2 store refused an operation.
#[derive(Debug, thiserror::Error)]
pub enum WebFscpV2StoreError {
    /// The store was constructed for an owner that normalizes to an empty string.
    #[error("web FCS-2 store requires a non-empty owner")]
    EmptyOwner,
    /// A call named an owner other than the one this store is bound to, including the `userUuid`
    /// of a device-material spec or import.
    #[error("web FCS-2 store is bound to another owner")]
    ForeignOwner,
    /// The single-realm state is already borrowed; re-entering the store fails closed instead of
    /// panicking or yielding stale data.
    #[error("web FCS-2 store state is already borrowed")]
    Borrowed,
    /// The store already holds v2 device material; import never overwrites it.
    #[error("web FCS-2 store already holds v2 device material")]
    MaterialExists,
    /// Generating or importing the v2 device material failed.
    #[error(transparent)]
    DeviceMaterial(#[from] FscpV2DeviceMaterialError),
    /// The store already holds a rotation with a different `(newKeyEpochId, idempotencyKey)`.
    #[error("web FCS-2 store already holds a different pending rotation")]
    PendingRotationMismatch,
    /// `apply_rotation` ran while no rotation was persisted.
    #[error("web FCS-2 store has no pending rotation to apply")]
    MissingPendingRotation,
    /// A persisted rotation could not be re-materialized from its own epoch material.
    #[error("web FCS-2 pending rotation material is malformed")]
    MalformedPendingRotation,
    /// The store already holds a bootstrap with a different `(newKeyEpochId, idempotencyKey)`.
    #[error("web FCS-2 store already holds a different pending bootstrap")]
    PendingBootstrapMismatch,
    /// `apply_bootstrap` ran while no bootstrap was persisted.
    #[error("web FCS-2 store has no pending bootstrap to apply")]
    MissingPendingBootstrap,
    /// A persisted bootstrap could not be re-materialized from its own epoch material.
    #[error("web FCS-2 pending bootstrap material is malformed")]
    MalformedPendingBootstrap,
    /// The store holds no v2 device material for an operation that requires it.
    #[error("web FCS-2 store has no v2 device material")]
    MissingDeviceMaterial,
    /// A D2D-recovered epoch or session could not be validated before apply.
    #[error("web FCS-2 recovered D2D material is malformed")]
    MalformedRecoveredD2d,
    /// The store was created realm-local ([`WebFscpV2Store::new`]) and has no durable vault.
    #[error("web FCS-2 store is not backed by a durable vault")]
    NotDurable,
    /// The stored `fscp.v2` envelope exists but does not authenticate for this account: a lost
    /// DEK, another owner or origin, or tampering. Fail closed, never reset to empty.
    #[error("the stored FCS-2 v2 state does not authenticate for this account")]
    Unreadable,
    /// The stored payload is not a supported `fscp.v2` document (bad field, length or duplicate).
    #[error("the stored FCS-2 v2 state is not decodable")]
    Corrupt,
    /// The stored payload names a format version this build does not read. Fail closed, never
    /// reset to empty.
    #[error("stored FCS-2 v2 state version {found} is not supported")]
    UnsupportedVersion {
        /// Version found in the payload.
        found: u8,
    },
    /// The state could not be serialized for persistence or exceeds a persisted state bound.
    #[error("web FCS-2 store state is not serializable")]
    Serialization,
    /// The state envelope was rejected (format version, kind, nonce or revision).
    #[error(transparent)]
    Envelope(#[from] flora_client_state::EnvelopeError),
    /// The platform vault or DEK failed.
    #[error("web FCS-2 store persistence failed")]
    Persistence(#[source] Box<dyn std::error::Error>),
}

/// One plaintext this device sent.
///
/// §6.3 does not make the sending device a recipient of its own send and keeps the `bodyKey`
/// local, so the own wire cannot be opened from its recipients. This record is the local copy
/// that lets the thread and the preview re-render a sent message after a reload.
#[derive(Clone, Debug)]
pub(super) struct WebV2OwnPlaintext {
    pub(super) message_uuid: Uuid,
    pub(super) conversation_uuid: Uuid,
    /// First [`FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS`](super::fscp_v2_persist::FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS)
    /// characters of the exact `fscp2:` wire, the index the host looks a record up by.
    pub(super) wire_prefix: String,
    pub(super) created_at: String,
    pub(super) plaintext: serde_json::Value,
}

/// DM binding metadata of one directed session (§10.1 `conversationSessions`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WebV2SessionMetadata {
    pub(super) conversation_uuid: Uuid,
    pub(super) peer_user_uuid: Uuid,
    pub(super) peer_device_uuid: Uuid,
}

fn session_metadata_from_backup(
    session: &serde_json::Value,
) -> Option<(String, WebV2SessionMetadata)> {
    let object = session.as_object()?;
    let session_id = object.get("sessionIdBase64Url")?.as_str()?.to_owned();
    let conversation_uuid = Uuid::parse_str(object.get("conversationUuid")?.as_str()?).ok()?;
    let peer_user_uuid = Uuid::parse_str(object.get("peerUserUuid")?.as_str()?).ok()?;
    let peer_device_uuid = Uuid::parse_str(object.get("peerDeviceUuid")?.as_str()?).ok()?;
    Some((
        session_id,
        WebV2SessionMetadata {
            conversation_uuid,
            peer_user_uuid,
            peer_device_uuid,
        },
    ))
}

/// Owned applied-epoch material and its §10.1 `conversationSessions` for D2D.
///
/// Private halves stay in [`Zeroizing`] buffers; [`Debug`] never prints them.
pub(super) struct WebV2D2dEpochData {
    pub(super) root_key: RootKey,
    pub(super) ed25519_private_key: Zeroizing<Vec<u8>>,
    pub(super) ml_dsa_65_private_key: Zeroizing<Vec<u8>>,
    pub(super) ed25519_public_key: [u8; 32],
    pub(super) ml_dsa_65_public_key: Vec<u8>,
    pub(super) conversation_sessions: Vec<serde_json::Value>,
}

impl core::fmt::Debug for WebV2D2dEpochData {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2D2dEpochData")
            .field("root_key", &"<redacted>")
            .field("ed25519_private_key", &"<redacted>")
            .field("ml_dsa_65_private_key", &"<redacted>")
            .field("ed25519_public_key", &"<redacted>")
            .field("ml_dsa_65_public_key", &"<redacted>")
            .field("conversation_sessions", &self.conversation_sessions.len())
            .finish_non_exhaustive()
    }
}

/// Every map the ports write, plus the one device/epoch of private material.
#[derive(Default)]
pub(super) struct WebFscpV2State {
    pub(super) stored_inbound: BTreeMap<MessageReplayKeyV2, StoredInboundResultV2>,
    pub(super) ratchet_positions: BTreeSet<RatchetPositionV2>,
    pub(super) outbox: BTreeMap<Uuid, PersistedOutboundSendV2>,
    /// Own sent plaintexts keyed by `messageUuid`, capped at
    /// [`FSCP_V2_MAX_OWN_PLAINTEXTS`](super::fscp_v2_persist::FSCP_V2_MAX_OWN_PLAINTEXTS).
    pub(super) own_plaintexts: BTreeMap<Uuid, WebV2OwnPlaintext>,
    pub(super) devices: BTreeMap<Uuid, FscpV2StoredDeviceRecord>,
    pub(super) sealed_identities: BTreeMap<Uuid, SealedAccountIdentityV2>,
    /// Directed sessions keyed by `sessionId` (base64url, 32 bytes).
    pub(super) sessions: BTreeMap<String, FscpV2SessionRecordV2>,
    /// DM binding metadata of each stored session, keyed by `sessionId`.
    pub(super) session_metadata: BTreeMap<String, WebV2SessionMetadata>,
    /// One rotation persisted before the first `POST .../epochs`.
    pub(super) pending_rotation: Option<FscpV2PendingRotationV2>,
    /// One bootstrap persisted before the first `POST .../epochs`.
    pub(super) pending_bootstrap: Option<FscpV2PendingBootstrapV2>,
    /// Material of every applied epoch, keyed by `keyEpochId`.
    pub(super) applied_epochs: BTreeMap<Uuid, FscpV2RotationEpochMaterialV2>,
    /// Largest backup/recovery/epoch-set revisions this installation has seen.
    pub(super) revision_pin: Option<BackupRevisionPinV2>,
    /// Last server backup/recovery watermark of the current primary epoch.
    pub(super) watermark: Option<BackupWatermarkV2>,
    /// Private v2 device material of this store's one device/epoch, shared with signers by `Rc`.
    pub(super) device_material: Option<Rc<FscpV2DeviceMaterialV2>>,
    /// Account identity a sender presented, keyed by `(senderUserUuid, keyEpochId)`.
    pub(super) identity_anchors: BTreeMap<(Uuid, Uuid), AccountIdentityPublicV2>,
}

/// Receive-relevant snapshot of [`WebFscpV2State`].
///
/// Every map a receive reads — the replay rows and ratchet positions, the directed sessions, the
/// device records and sealed identities, the device material `Rc`, the sender identity anchors,
/// plus the local send caches — is cloned here. The epoch-vault fields
/// (`pending_rotation`/`pending_bootstrap`/`applied_epochs`) are left empty: their kernel types
/// own zeroizing private epoch halves and are deliberately not `Clone`, only rebuilt costfully and
/// fallibly by the vault getters ([`WebFscpV2Store::copy_pending_rotation`] and friends). A receive
/// preview never reads that vault, so the clone stays infallible and its only failure is a taken
/// borrow.
impl Clone for WebFscpV2State {
    fn clone(&self) -> Self {
        Self {
            stored_inbound: self.stored_inbound.clone(),
            ratchet_positions: self.ratchet_positions.clone(),
            outbox: self.outbox.clone(),
            own_plaintexts: self.own_plaintexts.clone(),
            devices: self.devices.clone(),
            sealed_identities: self.sealed_identities.clone(),
            sessions: self.sessions.clone(),
            session_metadata: self.session_metadata.clone(),
            pending_rotation: None,
            pending_bootstrap: None,
            applied_epochs: BTreeMap::new(),
            revision_pin: self.revision_pin,
            watermark: self.watermark,
            device_material: self.device_material.clone(),
            identity_anchors: self.identity_anchors.clone(),
        }
    }
}

/// The FCS-2 storage ports over one bounded map, realm-local or vault-backed.
///
/// One value implements [`FscpV2ReplayStore`], [`FscpV2OutboxStore`], [`FscpV2DeviceStore`] and
/// [`FscpV2SessionStore`] with a single [`WebFscpV2StoreError`], so it can be passed to every v2
/// orchestrator that accepts those ports without splitting the state across adapters. A store from
/// [`Self::open`] additionally holds the sealed [`V2StatePlatform`] that [`Self::persist`] writes.
pub struct WebFscpV2Store {
    owner_norm: String,
    state: RefCell<WebFscpV2State>,
    /// Durable platform; `None` for a realm-local [`Self::new`] store.
    platform: Option<Box<dyn V2StatePlatform>>,
}

impl WebFscpV2Store {
    /// An empty store for `owner_user_uuid`.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::EmptyOwner`] when the owner normalizes to an empty string.
    pub fn new(owner_user_uuid: &str) -> Result<Self, WebFscpV2StoreError> {
        let owner_norm = normalize_owner(owner_user_uuid);
        if owner_norm.is_empty() {
            return Err(WebFscpV2StoreError::EmptyOwner);
        }
        Ok(Self {
            owner_norm,
            state: RefCell::new(WebFscpV2State::default()),
            platform: None,
        })
    }

    /// Open the durable sealed store of one origin namespace.
    ///
    /// Reads the `fscp.v2` envelope for `owner_user_uuid`, authenticates it under the v2 DEK and
    /// rebuilds the ports' state. An empty slot opens an empty store; an envelope this build cannot
    /// authenticate or decode fails closed instead of being reset.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::EmptyOwner`] when the owner normalizes to an empty string,
    /// [`WebFscpV2StoreError::Unreadable`]/[`WebFscpV2StoreError::Corrupt`] for a foreign or
    /// malformed stored payload, and [`WebFscpV2StoreError::Persistence`] when IndexedDB or
    /// WebCrypto is unavailable.
    pub async fn open(
        profile_id: &str,
        owner_user_uuid: &str,
    ) -> Result<Self, WebFscpV2StoreError> {
        Self::open_with_platform(owner_user_uuid, web_v2_platform(profile_id)).await
    }

    /// Open the store over an explicit durable platform.
    ///
    /// This is the seam a host test drives with an in-memory sealer and vault; production calls it
    /// through [`Self::open`] with the WebCrypto/IndexedDB platform.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::EmptyOwner`] when the owner normalizes to an empty string, and every
    /// [`WebFscpV2StoreError`] the platform or the payload decoder returns.
    pub async fn open_with_platform<P>(
        owner_user_uuid: &str,
        platform: P,
    ) -> Result<Self, WebFscpV2StoreError>
    where
        P: V2StatePlatform + 'static,
    {
        let owner_norm = normalize_owner(owner_user_uuid);
        if owner_norm.is_empty() {
            return Err(WebFscpV2StoreError::EmptyOwner);
        }
        let payload = platform.load(&owner_norm).await?;
        let state = match payload {
            Some(plaintext) => decode_state(&Zeroizing::new(plaintext), &owner_norm)?,
            None => WebFscpV2State::default(),
        };
        Ok(Self {
            owner_norm,
            state: RefCell::new(state),
            platform: Some(Box::new(platform)),
        })
    }

    /// Seal the current state and persist it at the next revision.
    ///
    /// The platform authenticates the stored envelope before bumping the revision, so a foreign or
    /// corrupt envelope is never overwritten. It also requires the slot to still be at the revision
    /// this store was loaded at or last wrote: another document that persisted in between makes
    /// this write fail closed with [`WebFscpV2StoreError::Envelope`] (`StaleRevision`) instead of
    /// overwriting the newer state. Only the sealed envelope reaches the vault; the serialized
    /// payload is zeroized once the write settles.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::NotDurable`] for a realm-local [`Self::new`] store,
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed,
    /// [`WebFscpV2StoreError::Envelope`] when the state envelope was rejected (including a
    /// `StaleRevision` conflict with another document), [`WebFscpV2StoreError::Serialization`] when
    /// the state cannot be encoded, plus every platform error from the vault, the DEK or the AEAD.
    pub async fn persist(&self) -> Result<(), WebFscpV2StoreError> {
        let Some(platform) = self.platform.as_ref() else {
            return Err(WebFscpV2StoreError::NotDurable);
        };
        let plaintext = {
            let state = self.borrowed()?;
            encode_state(&state)?
        };
        platform.store(&self.owner_norm, plaintext.as_bytes()).await
    }

    /// Whether this store is backed by a durable platform ([`Self::open`]) instead of being
    /// realm-local ([`Self::new`]).
    #[must_use]
    pub fn is_durable(&self) -> bool {
        self.platform.is_some()
    }

    /// Normalized owner every entry of this store belongs to.
    #[must_use]
    pub fn owner_norm(&self) -> &str {
        &self.owner_norm
    }

    /// A realm-local copy of this store for a non-persisting receive preview.
    ///
    /// The copy keeps the same owner and a snapshot of the current state (device material, replay
    /// rows, directed sessions and sender identity anchors), so a D54 verdict and session-based
    /// decryption behave exactly as they would against this store. Because it carries no platform,
    /// nothing it writes can reach this store or the vault: a preview leaves the base state
    /// byte-identical.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub(super) fn preview_clone(&self) -> Result<Self, WebFscpV2StoreError> {
        let state = WebFscpV2State::clone(&*self.borrowed()?);
        Ok(Self {
            owner_norm: self.owner_norm.clone(),
            state: RefCell::new(state),
            platform: None,
        })
    }

    /// The v2 device material this store holds, or `None` before generation/import.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub fn device_material(
        &self,
    ) -> Result<Option<Rc<FscpV2DeviceMaterialV2>>, WebFscpV2StoreError> {
        self.read(|state| state.device_material.clone())
    }

    /// Whether this store holds v2 device material.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub fn has_device_material(&self) -> Result<bool, WebFscpV2StoreError> {
        self.read(|state| state.device_material.is_some())
    }

    /// Record the §10.1 DM binding metadata of a stored session.
    ///
    /// The write is ignored when the session is not stored, keeping the metadata map keyed by
    /// live session ids only.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub(super) fn set_session_metadata(
        &self,
        session_id: &str,
        conversation_uuid: Uuid,
        peer_user_uuid: Uuid,
        peer_device_uuid: Uuid,
    ) -> Result<(), WebFscpV2StoreError> {
        self.write(|state| {
            if state.sessions.contains_key(session_id) {
                state.session_metadata.insert(
                    session_id.to_owned(),
                    WebV2SessionMetadata {
                        conversation_uuid,
                        peer_user_uuid,
                        peer_device_uuid,
                    },
                );
            }
        })
    }

    /// All stored directed-session ids in ascending order.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub(super) fn session_ids(&self) -> Result<BTreeSet<String>, WebFscpV2StoreError> {
        self.read(|state| state.sessions.keys().cloned().collect())
    }

    /// Apply every D2D-recovered epoch and session atomically after kernel validation.
    ///
    /// Mirrors the native store contract: every epoch identity, epoch material and session record
    /// validates before the first map mutation, so a malformed set leaves the store untouched.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::ForeignOwner`] for another owner,
    /// [`WebFscpV2StoreError::Borrowed`] for a taken borrow,
    /// [`WebFscpV2StoreError::MissingDeviceMaterial`] when the store holds no material, and
    /// [`WebFscpV2StoreError::MalformedRecoveredD2d`] for an empty, duplicate or invalid set.
    pub(super) fn apply_recovered_epochs(
        &self,
        owner_norm: &str,
        epochs: &[D2dEpochMaterialV2],
    ) -> Result<(), WebFscpV2StoreError> {
        self.check_owner(owner_norm)?;
        let mut state = self.borrowed_mut()?;
        let existing_material = state
            .device_material
            .clone()
            .ok_or(WebFscpV2StoreError::MissingDeviceMaterial)?;
        if epochs.is_empty() {
            return Err(WebFscpV2StoreError::MalformedRecoveredD2d);
        }
        let target_epoch_id = existing_material.key_epoch_id();
        let mut epoch_materials = Vec::with_capacity(epochs.len());
        let mut seen_epochs = BTreeSet::new();
        let mut session_records = Vec::new();
        let mut session_metadata = Vec::new();
        let mut rebuilt_material = None;
        for epoch in epochs {
            if !seen_epochs.insert(epoch.key_epoch_id) {
                return Err(WebFscpV2StoreError::MalformedRecoveredD2d);
            }
            verify_recovered_account_identity_v2(
                epoch.ed25519_private_key(),
                epoch.ml_dsa_65_private_key(),
                &epoch.ed25519_public_key,
                &epoch.ml_dsa_65_public_key,
            )
            .map_err(|_| WebFscpV2StoreError::MalformedRecoveredD2d)?;
            let epoch_material = FscpV2RotationEpochMaterialV2::new(
                epoch.key_epoch_id,
                epoch.root_key.clone(),
                &BackupAccountIdentityKeysV2 {
                    ed25519_private_key: epoch.ed25519_private_key(),
                    ml_dsa65_private_key: epoch.ml_dsa_65_private_key(),
                    ed25519_public_key: &epoch.ed25519_public_key,
                    ml_dsa65_public_key: &epoch.ml_dsa_65_public_key,
                },
            )
            .map_err(|_| WebFscpV2StoreError::MalformedRecoveredD2d)?;
            epoch_materials.push(epoch_material);
            for session in epoch.conversation_sessions() {
                let record = FscpV2SessionRecordV2::from_backup_json_v2(session)
                    .map_err(|_| WebFscpV2StoreError::MalformedRecoveredD2d)?;
                let metadata = session_metadata_from_backup(session)
                    .ok_or(WebFscpV2StoreError::MalformedRecoveredD2d)?;
                session_records.push(record);
                session_metadata.push(metadata);
            }
            if epoch.key_epoch_id == target_epoch_id {
                if rebuilt_material.is_some() {
                    return Err(WebFscpV2StoreError::MalformedRecoveredD2d);
                }
                rebuilt_material = Some(
                    existing_material
                        .with_recovered_account_identity(
                            epoch.ed25519_private_key(),
                            epoch.ml_dsa_65_private_key(),
                            &epoch.ed25519_public_key,
                            &epoch.ml_dsa_65_public_key,
                        )
                        .map_err(|_| WebFscpV2StoreError::MalformedRecoveredD2d)?,
                );
            }
        }
        let rebuilt_material =
            rebuilt_material.ok_or(WebFscpV2StoreError::MalformedRecoveredD2d)?;
        for epoch_material in epoch_materials {
            state
                .applied_epochs
                .insert(epoch_material.key_epoch_id, epoch_material);
        }
        for record in session_records {
            state.sessions.insert(record.session_id.clone(), record);
        }
        for (session_id, metadata) in session_metadata {
            state.session_metadata.insert(session_id, metadata);
        }
        state.device_material = Some(Rc::new(rebuilt_material));
        Ok(())
    }

    /// Applied epoch material and its §10.1 `conversationSessions` for D2D recovery.
    ///
    /// Sessions without metadata are skipped; a stored session that cannot be restored fails
    /// closed with [`WebFscpV2StoreError::Corrupt`].
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed and
    /// [`WebFscpV2StoreError::Corrupt`] when a session record or its exported state is malformed.
    pub(super) fn d2d_epoch_data(
        &self,
        key_epoch_id: Uuid,
    ) -> Result<Option<WebV2D2dEpochData>, WebFscpV2StoreError> {
        let state = self.borrowed()?;
        let Some(material) = state.applied_epochs.get(&key_epoch_id) else {
            return Ok(None);
        };
        let mut conversation_sessions = Vec::new();
        for (session_id, record) in &state.sessions {
            if Self::session_own_epoch(record) != Some(key_epoch_id) {
                continue;
            }
            let Some(metadata) = state.session_metadata.get(session_id) else {
                continue;
            };
            let session = record
                .into_session()
                .map_err(|_| WebFscpV2StoreError::Corrupt)?;
            let entry = BackupSessionEntryV2 {
                own_device_uuid: record.own_device_uuid,
                conversation_uuid: metadata.conversation_uuid,
                peer_user_uuid: metadata.peer_user_uuid,
                peer_device_uuid: metadata.peer_device_uuid,
                session: &session,
            }
            .to_json_v2()
            .map_err(|_| WebFscpV2StoreError::Corrupt)?;
            conversation_sessions.push(entry);
        }
        Ok(Some(WebV2D2dEpochData {
            root_key: RootKey::from_bytes(*material.root_key.as_bytes()),
            ed25519_private_key: Zeroizing::new(material.ed25519_private_key().to_vec()),
            ml_dsa_65_private_key: Zeroizing::new(material.ml_dsa_65_private_key().to_vec()),
            ed25519_public_key: material.ed25519_public_key,
            ml_dsa_65_public_key: material.ml_dsa_65_public_key.clone(),
            conversation_sessions,
        }))
    }

    /// Return the stored v2 device material, generating it from `spec` if the store is empty.
    ///
    /// Idempotent and no-overwrite: the material stored first wins, so a later `spec` never
    /// replaces it (a rotation clears before ensuring the next epoch). Keys come from the browser
    /// CSPRNG through [`WebSecureRandom`], which is defined for the wasm artifact only; a host
    /// harness drives [`Self::ensure_device_material_with_rng`] instead.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::ForeignOwner`] when `spec.user_uuid` is not this store's owner,
    /// [`WebFscpV2StoreError::DeviceMaterial`] when the spec is malformed, and
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub fn ensure_device_material(
        &self,
        spec: &FscpV2DeviceMaterialSpecV2,
    ) -> Result<Rc<FscpV2DeviceMaterialV2>, WebFscpV2StoreError> {
        self.ensure_device_material_with_rng(&mut WebSecureRandom, spec)
    }

    /// [`Self::ensure_device_material`] with an explicit host entropy source.
    ///
    /// Every target can drive this entry: production passes [`WebSecureRandom`], a host harness
    /// passes its own [`SecureRandom`]. The owner gate and the no-overwrite rule are the same.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::ForeignOwner`] when `spec.user_uuid` is not this store's owner,
    /// [`WebFscpV2StoreError::DeviceMaterial`] when the spec is malformed or the source fails, and
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub fn ensure_device_material_with_rng<R>(
        &self,
        rng: &mut R,
        spec: &FscpV2DeviceMaterialSpecV2,
    ) -> Result<Rc<FscpV2DeviceMaterialV2>, WebFscpV2StoreError>
    where
        R: SecureRandom + ?Sized,
    {
        if normalize_owner(&spec.user_uuid.to_string()) != self.owner_norm {
            return Err(WebFscpV2StoreError::ForeignOwner);
        }
        self.write_checked(|state| {
            if let Some(material) = &state.device_material {
                return Ok(Rc::clone(material));
            }
            let material = Rc::new(FscpV2DeviceMaterialV2::generate(rng, spec)?);
            state.device_material = Some(Rc::clone(&material));
            Ok(material)
        })
    }

    /// Import v2 device material into an empty store (backup/recovery path).
    ///
    /// Fail-closed: the store never overwrites existing material, so a second import returns
    /// [`WebFscpV2StoreError::MaterialExists`] and leaves the stored value untouched.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::ForeignOwner`] when `parts.user_uuid` is not this store's owner,
    /// [`WebFscpV2StoreError::MaterialExists`] when material is already stored,
    /// [`WebFscpV2StoreError::DeviceMaterial`] when a key length or pre-key id is invalid, and
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub fn import_device_material(
        &self,
        parts: FscpV2DeviceMaterialPartsV2<'_>,
    ) -> Result<Rc<FscpV2DeviceMaterialV2>, WebFscpV2StoreError> {
        if normalize_owner(&parts.user_uuid.to_string()) != self.owner_norm {
            return Err(WebFscpV2StoreError::ForeignOwner);
        }
        self.write_checked(|state| {
            if state.device_material.is_some() {
                return Err(WebFscpV2StoreError::MaterialExists);
            }
            let material = Rc::new(FscpV2DeviceMaterialV2::from_parts(parts)?);
            state.device_material = Some(Rc::clone(&material));
            Ok(material)
        })
    }

    /// Drop the stored v2 device material; no other port's state is touched.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2StoreError::Borrowed`] when the state is already borrowed.
    pub fn clear_device_material(&self) -> Result<(), WebFscpV2StoreError> {
        self.write(|state| {
            state.device_material = None;
        })
    }

    /// The cached account identity of `(sender_user_uuid, key_epoch_id)`, if this store recorded
    /// one.
    ///
    /// The anchor map lives in the sealed state: [`Self::persist`] writes it and [`Self::open`]
    /// restores it. A taken borrow also reads as absent, matching the other local caches.
    #[must_use]
    pub fn cached_sender_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        self.read(|state| {
            state
                .identity_anchors
                .get(&(sender_user_uuid, key_epoch_id))
                .cloned()
        })
        .ok()
        .flatten()
    }

    /// Record the account identity a sender presented for `(sender_user_uuid, key_epoch_id)`,
    /// replacing any earlier value for the same key.
    ///
    /// The anchor is part of the sealed state, so the next [`Self::persist`] writes it. Once the
    /// map holds [`FSCP_V2_MAX_IDENTITY_ANCHORS`] keys, a new key is ignored: existing anchors are
    /// never evicted because dropping one would weaken D54 rebind detection. Taking `&self`
    /// follows the store's [`RefCell`] interior-mutability pattern; a taken borrow leaves the map
    /// unchanged.
    pub fn record_sender_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
        identity: AccountIdentityPublicV2,
    ) {
        let Ok(mut state) = self.borrowed_mut() else {
            return;
        };
        let key = (sender_user_uuid, key_epoch_id);
        if state.identity_anchors.contains_key(&key)
            || state.identity_anchors.len() < FSCP_V2_MAX_IDENTITY_ANCHORS
        {
            state.identity_anchors.insert(key, identity);
        }
    }

    /// Wipe every sender identity anchor this store holds.
    ///
    /// The wipe is part of the sealed state and is written by the next [`Self::persist`]. A taken
    /// borrow leaves the map unchanged.
    pub fn clear_sender_identities(&self) {
        let Ok(mut state) = self.borrowed_mut() else {
            return;
        };
        state.identity_anchors.clear();
    }

    /// Record the plaintext of a message this device sent, then prune to the newest entries.
    ///
    /// Insert-or-replace by `messageUuid`, then drop the smallest `(createdAt, messageUuid)` until
    /// the map holds at most [`FSCP_V2_MAX_OWN_PLAINTEXTS`]. A taken borrow leaves no record: this
    /// write only serves the local display of an already-persisted send, so it never fails a send.
    pub(super) fn put_own_plaintext(&self, record: WebV2OwnPlaintext) {
        let Ok(mut state) = self.borrowed_mut() else {
            return;
        };
        state.own_plaintexts.insert(record.message_uuid, record);
        while state.own_plaintexts.len() > FSCP_V2_MAX_OWN_PLAINTEXTS {
            let oldest = state
                .own_plaintexts
                .iter()
                .min_by(|left, right| {
                    (left.1.created_at.as_str(), left.1.message_uuid)
                        .cmp(&(right.1.created_at.as_str(), right.1.message_uuid))
                })
                .map(|(message_uuid, _)| *message_uuid);
            let Some(oldest) = oldest else {
                break;
            };
            state.own_plaintexts.remove(&oldest);
        }
    }

    /// The plaintext this device sent as `message_uuid`; a taken borrow reads as absent.
    pub(super) fn own_plaintext_record(&self, message_uuid: Uuid) -> Option<WebV2OwnPlaintext> {
        self.read(|state| state.own_plaintexts.get(&message_uuid).cloned())
            .ok()
            .flatten()
    }

    /// The plaintext whose recorded wire prefix starts with `prefix`, newest `createdAt` first.
    ///
    /// A caller may pass a shorter slice of the same wire; an empty prefix matches nothing.
    pub(super) fn own_plaintext_record_by_wire_prefix(
        &self,
        prefix: &str,
    ) -> Option<WebV2OwnPlaintext> {
        if prefix.is_empty() {
            return None;
        }
        self.read(|state| {
            state
                .own_plaintexts
                .values()
                .filter(|record| record.wire_prefix.starts_with(prefix))
                .max_by(|left, right| {
                    (left.created_at.as_str(), left.message_uuid)
                        .cmp(&(right.created_at.as_str(), right.message_uuid))
                })
                .cloned()
        })
        .ok()
        .flatten()
    }

    fn check_owner(&self, owner_norm: &str) -> Result<(), WebFscpV2StoreError> {
        if normalize_owner(owner_norm) == self.owner_norm {
            Ok(())
        } else {
            Err(WebFscpV2StoreError::ForeignOwner)
        }
    }

    fn borrowed(&self) -> Result<Ref<'_, WebFscpV2State>, WebFscpV2StoreError> {
        self.state
            .try_borrow()
            .map_err(|_| WebFscpV2StoreError::Borrowed)
    }

    fn borrowed_mut(&self) -> Result<RefMut<'_, WebFscpV2State>, WebFscpV2StoreError> {
        self.state
            .try_borrow_mut()
            .map_err(|_| WebFscpV2StoreError::Borrowed)
    }

    fn read<T>(&self, body: impl FnOnce(&WebFscpV2State) -> T) -> Result<T, WebFscpV2StoreError> {
        Ok(body(&*self.borrowed()?))
    }

    fn write<T>(
        &self,
        body: impl FnOnce(&mut WebFscpV2State) -> T,
    ) -> Result<T, WebFscpV2StoreError> {
        Ok(body(&mut *self.borrowed_mut()?))
    }

    fn write_checked<T>(
        &self,
        body: impl FnOnce(&mut WebFscpV2State) -> Result<T, WebFscpV2StoreError>,
    ) -> Result<T, WebFscpV2StoreError> {
        body(&mut *self.borrowed_mut()?)
    }

    fn read_for_owner<T>(
        &self,
        owner_norm: &str,
        body: impl FnOnce(&WebFscpV2State) -> T,
    ) -> Result<T, WebFscpV2StoreError> {
        self.check_owner(owner_norm)?;
        self.read(body)
    }

    fn write_for_owner<T>(
        &self,
        owner_norm: &str,
        body: impl FnOnce(&mut WebFscpV2State) -> T,
    ) -> Result<T, WebFscpV2StoreError> {
        self.check_owner(owner_norm)?;
        self.write(body)
    }

    fn read_for_owner_checked<T>(
        &self,
        owner_norm: &str,
        body: impl FnOnce(&WebFscpV2State) -> Result<T, WebFscpV2StoreError>,
    ) -> Result<T, WebFscpV2StoreError> {
        self.check_owner(owner_norm)?;
        let state = self.borrowed()?;
        body(&state)
    }

    fn write_for_owner_checked<T>(
        &self,
        owner_norm: &str,
        body: impl FnOnce(&mut WebFscpV2State) -> Result<T, WebFscpV2StoreError>,
    ) -> Result<T, WebFscpV2StoreError> {
        self.check_owner(owner_norm)?;
        self.write_checked(body)
    }

    /// Rebuild a pending rotation as an owned value.
    ///
    /// [`FscpV2PendingRotationV2`] is not `Clone`: its epoch material owns zeroizing private
    /// halves, so the copy goes back through [`FscpV2RotationEpochMaterialV2::new`], which
    /// re-validates the Ed25519 public half.
    fn copy_pending_rotation(
        pending: &FscpV2PendingRotationV2,
    ) -> Result<FscpV2PendingRotationV2, WebFscpV2StoreError> {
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
        .map_err(|_| WebFscpV2StoreError::MalformedPendingRotation)?;
        Ok(FscpV2PendingRotationV2 {
            new_key_epoch_id: pending.new_key_epoch_id,
            idempotency_key: pending.idempotency_key,
            body: pending.body.clone(),
            reset: pending.reset,
            new_device: pending.new_device.clone(),
            epoch_material,
        })
    }

    /// Rebuild a pending bootstrap as an owned value, for the same reason as
    /// [`Self::copy_pending_rotation`].
    fn copy_pending_bootstrap(
        pending: &FscpV2PendingBootstrapV2,
    ) -> Result<FscpV2PendingBootstrapV2, WebFscpV2StoreError> {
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
        .map_err(|_| WebFscpV2StoreError::MalformedPendingBootstrap)?;
        Ok(FscpV2PendingBootstrapV2 {
            new_key_epoch_id: pending.new_key_epoch_id,
            idempotency_key: pending.idempotency_key,
            body: pending.body.clone(),
            new_device: pending.new_device.clone(),
            epoch_material,
            revision_pin: pending.revision_pin,
            backup_watermark: pending.backup_watermark,
        })
    }

    /// Read the persisted bootstrap of `owner_norm`.
    ///
    /// Both [`FscpV2BootstrapVault`] impls (owned and shared reference) route through these
    /// helpers, so the owner gate and the copy semantics have one definition.
    fn pending_bootstrap_for(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpV2PendingBootstrapV2>, WebFscpV2StoreError> {
        self.read_for_owner_checked(owner_norm, |state| {
            state
                .pending_bootstrap
                .as_ref()
                .map(Self::copy_pending_bootstrap)
                .transpose()
        })
    }

    /// Persist the bootstrap, refusing a different `(newKeyEpochId, idempotencyKey)`.
    fn persist_pending_bootstrap_for(
        &self,
        owner_norm: &str,
        pending: &FscpV2PendingBootstrapV2,
    ) -> Result<(), WebFscpV2StoreError> {
        self.write_for_owner_checked(owner_norm, |state| {
            if let Some(existing) = state.pending_bootstrap.as_ref()
                && (existing.new_key_epoch_id != pending.new_key_epoch_id
                    || existing.idempotency_key != pending.idempotency_key)
            {
                return Err(WebFscpV2StoreError::PendingBootstrapMismatch);
            }
            state.pending_bootstrap = Some(Self::copy_pending_bootstrap(pending)?);
            Ok(())
        })
    }

    /// Drop the persisted bootstrap; the local history is untouched.
    fn clear_pending_bootstrap_for(&self, owner_norm: &str) -> Result<(), WebFscpV2StoreError> {
        self.write_for_owner(owner_norm, |state| {
            state.pending_bootstrap = None;
        })
    }

    /// Apply an accepted bootstrap atomically (see [`FscpV2BootstrapVault::apply_bootstrap`]).
    fn apply_bootstrap_for(
        &self,
        owner_norm: &str,
        applied: &FscpV2AppliedBootstrapV2,
    ) -> Result<(), WebFscpV2StoreError> {
        self.write_for_owner_checked(owner_norm, |state| {
            let pending = state
                .pending_bootstrap
                .as_ref()
                .ok_or(WebFscpV2StoreError::MissingPendingBootstrap)?;
            if pending.new_device != applied.new_device
                || pending.revision_pin != applied.revision_pin
                || pending.backup_watermark != applied.backup_watermark
            {
                return Err(WebFscpV2StoreError::PendingBootstrapMismatch);
            }
            let new_key_epoch_id = pending.new_key_epoch_id;
            let pending = state
                .pending_bootstrap
                .take()
                .ok_or(WebFscpV2StoreError::MissingPendingBootstrap)?;
            // A bootstrap starts a fresh v2 history: every map scoped to any earlier epoch is
            // dropped in the same borrow, so the store matches the new epoch's genesis state.
            state.devices.clear();
            state.sealed_identities.clear();
            state.sessions.clear();
            state.session_metadata.clear();
            state.stored_inbound.clear();
            state.ratchet_positions.clear();
            state.outbox.clear();
            state.applied_epochs.clear();
            state.pending_rotation = None;
            state
                .applied_epochs
                .insert(new_key_epoch_id, pending.epoch_material);
            state
                .devices
                .insert(pending.new_device.device_uuid, pending.new_device);
            state.revision_pin = Some(pending.revision_pin);
            state.watermark = Some(pending.backup_watermark);
            Ok(())
        })
    }

    /// Own-side key epoch of a stored session snapshot.
    ///
    /// A session belongs to the initiator when the record's device is the state's
    /// `initiatorDeviceUuid`, so its own-side epoch is `initiatorKeyEpochId`; otherwise it is the
    /// responder's and the epoch is `responderKeyEpochId`. The store does not validate the state,
    /// so a missing or non-UUID field leaves the scope unknown and yields `None`; the rotation
    /// treats such a record as previous-epoch material.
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

impl core::fmt::Debug for WebFscpV2Store {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut debug = f.debug_struct("WebFscpV2Store");
        debug.field("owner_norm", &self.owner_norm);
        // Public identifier only: `Debug` is diagnostic output, never a secret dump.
        // `try_borrow` keeps formatting non-blocking mid-operation.
        if let Ok(state) = self.state.try_borrow()
            && let Some(material) = &state.device_material
        {
            debug.field("device_key_id", &material.device_key_id());
        }
        debug.finish_non_exhaustive()
    }
}

/// Remember one consumed ratchet position, keeping the set within
/// [`FSCP_V2_MAX_RATCHET_POSITIONS`]. The ratchet state itself still rejects replayed counters;
/// the bounded set is the durable duplicate hint.
fn remember_ratchet_position(state: &mut WebFscpV2State, position: RatchetPositionV2) {
    state.ratchet_positions.insert(position);
    while state.ratchet_positions.len() > FSCP_V2_MAX_RATCHET_POSITIONS {
        if state.ratchet_positions.pop_first().is_none() {
            break;
        }
    }
}

/// Record one inbound replay result and keep the replay cache within
/// [`FSCP_V2_MAX_STORED_INBOUND`]: the oldest `(storedAtUnixSeconds, replayKey)` entry is evicted
/// first together with its ratchet position.
fn record_stored_inbound(state: &mut WebFscpV2State, result: StoredInboundResultV2) {
    remember_ratchet_position(state, result.keys.position.clone());
    state.stored_inbound.insert(result.keys.message, result);
    while state.stored_inbound.len() > FSCP_V2_MAX_STORED_INBOUND {
        let oldest = state
            .stored_inbound
            .iter()
            .min_by(|left, right| {
                (left.1.stored_at_unix_seconds, left.0)
                    .cmp(&(right.1.stored_at_unix_seconds, right.0))
            })
            .map(|(key, _)| *key);
        let Some(oldest) = oldest else {
            break;
        };
        if let Some(evicted) = state.stored_inbound.remove(&oldest) {
            state.ratchet_positions.remove(&evicted.keys.position);
        }
    }
}

impl FscpV2ReplayStore for WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_stored_inbound(
        &self,
        key: &MessageReplayKeyV2,
    ) -> impl Future<Output = Result<Option<StoredInboundResultV2>, Self::Error>> {
        ready(self.read(|state| state.stored_inbound.get(key).cloned()))
    }

    fn put_stored_inbound(
        &mut self,
        result: &StoredInboundResultV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write(|state| record_stored_inbound(state, result.clone())))
    }

    fn has_ratchet_position(
        &self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<bool, Self::Error>> {
        ready(self.read(|state| state.ratchet_positions.contains(position)))
    }

    fn put_ratchet_position(
        &mut self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write(|state| remember_ratchet_position(state, position.clone())))
    }
}

impl FscpV2OutboxStore for WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_pending_send(
        &self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<PersistedOutboundSendV2>, Self::Error>> {
        ready(self.read(|state| state.outbox.get(message_uuid).cloned()))
    }

    fn put_pending_send(
        &mut self,
        send: &PersistedOutboundSendV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write(|state| {
            state.outbox.insert(send.message_uuid, send.clone());
        }))
    }

    fn clear_pending_send(
        &mut self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write(|state| {
            state.outbox.remove(message_uuid);
        }))
    }
}

impl FscpV2DeviceStore for WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_device_record(
        &self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2StoredDeviceRecord>, Self::Error>> {
        ready(self.read_for_owner(owner_norm, |state| state.devices.get(device_uuid).cloned()))
    }

    fn put_device_record(
        &mut self,
        owner_norm: &str,
        record: &FscpV2StoredDeviceRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
            state.devices.insert(record.device_uuid, record.clone());
        }))
    }

    fn delete_device_record(
        &mut self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
            state.devices.remove(device_uuid);
        }))
    }

    fn get_sealed_account_identity(
        &self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
    ) -> impl Future<Output = Result<Option<SealedAccountIdentityV2>, Self::Error>> {
        ready(self.read_for_owner(owner_norm, |state| {
            state.sealed_identities.get(key_epoch_id).cloned()
        }))
    }

    fn put_sealed_account_identity(
        &mut self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
        sealed: &SealedAccountIdentityV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
            state
                .sealed_identities
                .insert(*key_epoch_id, sealed.clone());
        }))
    }
}

impl FscpV2SessionStore for WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_session(
        &self,
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Option<FscpV2SessionRecordV2>, Self::Error>> {
        ready(self.read_for_owner(owner_norm, |state| state.sessions.get(session_id).cloned()))
    }

    fn put_session(
        &mut self,
        owner_norm: &str,
        record: &FscpV2SessionRecordV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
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
        ready(self.write_for_owner(owner_norm, |state| {
            state.sessions.remove(session_id);
            state.session_metadata.remove(session_id);
        }))
    }
}

// ---------------------------------------------------------------------------
// Epoch rotation and bootstrap vaults
// ---------------------------------------------------------------------------

impl FscpV2RotationVault for WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_pending_rotation(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingRotationV2>, Self::Error>> {
        ready(self.read_for_owner_checked(owner_norm, |state| {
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
        ready(self.write_for_owner_checked(owner_norm, |state| {
            if let Some(existing) = state.pending_rotation.as_ref()
                && (existing.new_key_epoch_id != pending.new_key_epoch_id
                    || existing.idempotency_key != pending.idempotency_key)
            {
                return Err(WebFscpV2StoreError::PendingRotationMismatch);
            }
            state.pending_rotation = Some(Self::copy_pending_rotation(pending)?);
            Ok(())
        }))
    }

    fn clear_pending_rotation(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
            state.pending_rotation = None;
        }))
    }

    fn apply_rotation(
        &mut self,
        owner_norm: &str,
        applied: &FscpV2AppliedRotationV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner_checked(owner_norm, |state| {
            let pending = state
                .pending_rotation
                .as_ref()
                .ok_or(WebFscpV2StoreError::MissingPendingRotation)?;
            if pending.new_key_epoch_id != applied.reset.new_key_epoch_id
                || applied.new_device.key_epoch_id != applied.reset.new_key_epoch_id
            {
                return Err(WebFscpV2StoreError::PendingRotationMismatch);
            }
            let previous = applied.reset.previous_primary_key_epoch_id;
            let pending = state
                .pending_rotation
                .take()
                .ok_or(WebFscpV2StoreError::MissingPendingRotation)?;
            // Everything below runs under the one borrow, so a reader sees either the previous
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
            let sessions = &state.sessions;
            state
                .session_metadata
                .retain(|session_id, _| sessions.contains_key(session_id));
            // Conservative purge: replay keys and the outbox carry no epoch tag, so the previous
            // epoch's entries cannot be filtered out. Dropping them wholesale keeps the port
            // invariant: after the rotation nothing local decrypts previous-epoch history and a
            // replayed old wire is unwrapped (and fails) instead of being served from the store.
            state.stored_inbound.clear();
            state.ratchet_positions.clear();
            state.outbox.clear();
            state.revision_pin = Some(applied.reset.revision_pin);
            state.watermark = Some(applied.reset.backup_watermark);
            state.pending_bootstrap = None;
            Ok(())
        }))
    }
}

impl FscpV2BackupVault for WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_revision_pin(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupRevisionPinV2>, Self::Error>> {
        ready(self.read_for_owner_checked(owner_norm, |state| Ok(state.revision_pin)))
    }

    fn put_revision_pin(
        &mut self,
        owner_norm: &str,
        pin: &BackupRevisionPinV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner_checked(owner_norm, |state| {
            state.revision_pin = Some(*pin);
            Ok(())
        }))
    }

    fn get_watermark(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupWatermarkV2>, Self::Error>> {
        ready(self.read_for_owner_checked(owner_norm, |state| Ok(state.watermark)))
    }

    fn put_watermark(
        &mut self,
        owner_norm: &str,
        watermark: &BackupWatermarkV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner_checked(owner_norm, |state| {
            state.watermark = Some(*watermark);
            Ok(())
        }))
    }
}

impl FscpV2BackupVault for &WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_revision_pin(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupRevisionPinV2>, Self::Error>> {
        ready(self.read_for_owner_checked(owner_norm, |state| Ok(state.revision_pin)))
    }

    fn put_revision_pin(
        &mut self,
        owner_norm: &str,
        pin: &BackupRevisionPinV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner_checked(owner_norm, |state| {
            state.revision_pin = Some(*pin);
            Ok(())
        }))
    }

    fn get_watermark(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupWatermarkV2>, Self::Error>> {
        ready(self.read_for_owner_checked(owner_norm, |state| Ok(state.watermark)))
    }

    fn put_watermark(
        &mut self,
        owner_norm: &str,
        watermark: &BackupWatermarkV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner_checked(owner_norm, |state| {
            state.watermark = Some(*watermark);
            Ok(())
        }))
    }
}

impl FscpV2BootstrapVault for WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_pending_bootstrap(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingBootstrapV2>, Self::Error>> {
        ready(self.pending_bootstrap_for(owner_norm))
    }

    fn put_pending_bootstrap(
        &mut self,
        owner_norm: &str,
        pending: &FscpV2PendingBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.persist_pending_bootstrap_for(owner_norm, pending))
    }

    fn clear_pending_bootstrap(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.clear_pending_bootstrap_for(owner_norm))
    }

    fn apply_bootstrap(
        &mut self,
        owner_norm: &str,
        applied: &FscpV2AppliedBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.apply_bootstrap_for(owner_norm, applied))
    }
}

// The host orchestration takes `&mut V` while the store is already interior-mutable and the
// realm-local caller holds it by `Rc`: this impl lets the owner-bound reference itself be that
// vault without a second adapter, and both impls share the same helpers.
impl FscpV2BootstrapVault for &WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_pending_bootstrap(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingBootstrapV2>, Self::Error>> {
        ready(self.pending_bootstrap_for(owner_norm))
    }

    fn put_pending_bootstrap(
        &mut self,
        owner_norm: &str,
        pending: &FscpV2PendingBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.persist_pending_bootstrap_for(owner_norm, pending))
    }

    fn clear_pending_bootstrap(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.clear_pending_bootstrap_for(owner_norm))
    }

    fn apply_bootstrap(
        &mut self,
        owner_norm: &str,
        applied: &FscpV2AppliedBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.apply_bootstrap_for(owner_norm, applied))
    }
}

// ---------------------------------------------------------------------------
// Shared-reference ports
// ---------------------------------------------------------------------------

// A v2 orchestrator takes `&mut S`, while the state here is already interior-mutable and the
// realm-local caller can only hand out `&WebFscpV2Store`. These four impls let an owner-bound
// reference be that `S` without a second adapter; every method re-enters the same maps and keeps
// the same owner gate.

impl FscpV2ReplayStore for &WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_stored_inbound(
        &self,
        key: &MessageReplayKeyV2,
    ) -> impl Future<Output = Result<Option<StoredInboundResultV2>, Self::Error>> {
        ready(self.read(|state| state.stored_inbound.get(key).cloned()))
    }

    fn put_stored_inbound(
        &mut self,
        result: &StoredInboundResultV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write(|state| record_stored_inbound(state, result.clone())))
    }

    fn has_ratchet_position(
        &self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<bool, Self::Error>> {
        ready(self.read(|state| state.ratchet_positions.contains(position)))
    }

    fn put_ratchet_position(
        &mut self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write(|state| remember_ratchet_position(state, position.clone())))
    }
}

impl FscpV2OutboxStore for &WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_pending_send(
        &self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<PersistedOutboundSendV2>, Self::Error>> {
        ready(self.read(|state| state.outbox.get(message_uuid).cloned()))
    }

    fn put_pending_send(
        &mut self,
        send: &PersistedOutboundSendV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write(|state| {
            state.outbox.insert(send.message_uuid, send.clone());
        }))
    }

    fn clear_pending_send(
        &mut self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write(|state| {
            state.outbox.remove(message_uuid);
        }))
    }
}

impl FscpV2DeviceStore for &WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_device_record(
        &self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2StoredDeviceRecord>, Self::Error>> {
        ready(self.read_for_owner(owner_norm, |state| state.devices.get(device_uuid).cloned()))
    }

    fn put_device_record(
        &mut self,
        owner_norm: &str,
        record: &FscpV2StoredDeviceRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
            state.devices.insert(record.device_uuid, record.clone());
        }))
    }

    fn delete_device_record(
        &mut self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
            state.devices.remove(device_uuid);
        }))
    }

    fn get_sealed_account_identity(
        &self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
    ) -> impl Future<Output = Result<Option<SealedAccountIdentityV2>, Self::Error>> {
        ready(self.read_for_owner(owner_norm, |state| {
            state.sealed_identities.get(key_epoch_id).cloned()
        }))
    }

    fn put_sealed_account_identity(
        &mut self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
        sealed: &SealedAccountIdentityV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
            state
                .sealed_identities
                .insert(*key_epoch_id, sealed.clone());
        }))
    }
}

impl FscpV2SessionStore for &WebFscpV2Store {
    type Error = WebFscpV2StoreError;

    fn get_session(
        &self,
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Option<FscpV2SessionRecordV2>, Self::Error>> {
        ready(self.read_for_owner(owner_norm, |state| state.sessions.get(session_id).cloned()))
    }

    fn put_session(
        &mut self,
        owner_norm: &str,
        record: &FscpV2SessionRecordV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.write_for_owner(owner_norm, |state| {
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
        ready(self.write_for_owner(owner_norm, |state| {
            state.sessions.remove(session_id);
            state.session_metadata.remove(session_id);
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

    use flora_client_fscp::v2::{
        FscpV2SessionRecordV2, FscpV2SessionRole, FscpV2SessionStatus, FscpV2StoredDeviceStatus,
        InboundReplayKeysV2,
    };
    use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
    use flora_client_fscp::v2_bootstrap::{
        FscpV2AppliedBootstrapV2, FscpV2BootstrapVault, FscpV2PendingBootstrapV2,
    };
    use flora_client_fscp::v2_rotation::{
        BackupAccountIdentityKeysV2, FscpV2AppliedRotationV2, FscpV2PendingRotationV2,
        FscpV2RotationEpochMaterialV2, FscpV2RotationVault,
    };
    use fscp_client::v2::EpochRotationResetV2;
    use fscp_crypto::v2::RootKey;
    use serde_json::json;

    use crate::web::fscp_v2_persist::FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS;

    use super::*;

    const OWNER: &str = "11111111-1111-4111-8111-111111111111";
    const DEVICE: &str = "22222222-2222-4222-8222-222222222222";
    const OTHER_DEVICE: &str = "33333333-3333-4333-8333-333333333333";
    const PREVIOUS_EPOCH: &str = "66666666-6666-4666-8666-666666666666";
    const NEW_EPOCH: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
    const OTHER_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const BOOTSTRAP_IDEMPOTENCY: &str = "87654321-4321-4432-8432-210987654321";
    const ROTATION_IDEMPOTENCY: &str = "12345678-1234-4234-8234-123456789abc";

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

    fn uuid(value: &str) -> Uuid {
        Uuid::parse_str(value).expect("fixture uuid")
    }

    fn epoch_material(key_epoch_id: Uuid, seed: u8) -> FscpV2RotationEpochMaterialV2 {
        let ed_private = [seed.wrapping_add(1); 32];
        let ml_dsa_private = [seed.wrapping_add(2); 32];
        let ed_public = [seed.wrapping_add(3); 32];
        let ml_dsa_public = [seed.wrapping_add(4); 1952];
        FscpV2RotationEpochMaterialV2::new(
            key_epoch_id,
            RootKey::from_bytes([seed; 32]),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: &ed_private,
                ml_dsa65_private_key: &ml_dsa_private,
                ed25519_public_key: &ed_public,
                ml_dsa65_public_key: &ml_dsa_public,
            },
        )
        .expect("fixture epoch material")
    }

    fn device(device_uuid: Uuid, key_epoch_id: Uuid) -> FscpV2StoredDeviceRecord {
        FscpV2StoredDeviceRecord {
            device_uuid,
            key_epoch_id,
            status: FscpV2StoredDeviceStatus::Active,
            bundle: json!({"version": 2}),
        }
    }

    fn session(
        session_id: &str,
        initiator_epoch: Uuid,
        responder_epoch: Uuid,
    ) -> FscpV2SessionRecordV2 {
        FscpV2SessionRecordV2 {
            session_id: session_id.to_owned(),
            own_device_uuid: uuid(DEVICE),
            role: FscpV2SessionRole::Initiator,
            state: json!({
                "initiatorDeviceUuid": DEVICE,
                "initiatorKeyEpochId": initiator_epoch.to_string(),
                "responderKeyEpochId": responder_epoch.to_string(),
            }),
            status: FscpV2SessionStatus::Ready,
            consecutive_key_mismatches: 0,
        }
    }

    fn set_metadata(store: &WebFscpV2Store, session_id: &str) {
        store
            .set_session_metadata(
                session_id,
                uuid(OTHER_EPOCH),
                uuid(DEVICE),
                uuid(OTHER_DEVICE),
            )
            .expect("set metadata");
    }

    #[test]
    fn session_metadata_stays_keyed_by_live_sessions() {
        let mut store = WebFscpV2Store::new(OWNER).expect("store");
        set_metadata(&store, "missing-session");
        assert!(store.state.borrow().session_metadata.is_empty());

        let record = session("session-a", uuid(NEW_EPOCH), uuid(NEW_EPOCH));
        block_on(store.put_session(OWNER, &record)).expect("put session");
        assert_eq!(
            store.session_ids().expect("ids"),
            BTreeSet::from(["session-a".to_owned()])
        );
        set_metadata(&store, "session-a");
        assert_eq!(store.state.borrow().session_metadata.len(), 1);

        block_on(store.delete_session(OWNER, "session-a")).expect("delete session");
        assert!(store.state.borrow().sessions.is_empty());
        assert!(store.state.borrow().session_metadata.is_empty());

        let mut shared: &WebFscpV2Store = &store;
        block_on(shared.put_session(OWNER, &record)).expect("put via shared");
        set_metadata(&store, "session-a");
        assert_eq!(store.state.borrow().session_metadata.len(), 1);
        block_on(shared.delete_session(OWNER, "session-a")).expect("delete via shared");
        assert!(store.state.borrow().session_metadata.is_empty());
    }

    #[test]
    fn rotation_and_bootstrap_drop_removed_session_metadata() {
        let mut store = WebFscpV2Store::new(OWNER).expect("store");
        let dropped = session("dropped-session", uuid(PREVIOUS_EPOCH), uuid(NEW_EPOCH));
        let kept = session("kept-session", uuid(OTHER_EPOCH), uuid(NEW_EPOCH));
        block_on(store.put_session(OWNER, &dropped)).expect("put dropped");
        block_on(store.put_session(OWNER, &kept)).expect("put kept");
        set_metadata(&store, "dropped-session");
        set_metadata(&store, "kept-session");

        let pending_rotation = FscpV2PendingRotationV2 {
            new_key_epoch_id: uuid(NEW_EPOCH),
            idempotency_key: uuid(ROTATION_IDEMPOTENCY),
            body: json!({}),
            reset: EpochRotationResetV2 {
                previous_primary_key_epoch_id: uuid(PREVIOUS_EPOCH),
                new_key_epoch_id: uuid(NEW_EPOCH),
                backup_watermark: BackupWatermarkV2::empty(uuid(NEW_EPOCH)),
                revision_pin: BackupRevisionPinV2::initial(uuid(NEW_EPOCH), 1, 0, 1),
            },
            new_device: device(uuid(DEVICE), uuid(NEW_EPOCH)),
            epoch_material: epoch_material(uuid(NEW_EPOCH), 0x31),
        };
        let applied_rotation = FscpV2AppliedRotationV2 {
            reset: pending_rotation.reset,
            new_device: pending_rotation.new_device.clone(),
        };
        block_on(store.put_pending_rotation(OWNER, &pending_rotation)).expect("put rotation");
        block_on(store.apply_rotation(OWNER, &applied_rotation)).expect("apply rotation");

        assert!(
            !store
                .state
                .borrow()
                .sessions
                .contains_key("dropped-session")
        );
        assert!(store.state.borrow().sessions.contains_key("kept-session"));
        assert!(
            !store
                .state
                .borrow()
                .session_metadata
                .contains_key("dropped-session")
        );
        assert!(
            store
                .state
                .borrow()
                .session_metadata
                .contains_key("kept-session")
        );

        let pending_bootstrap = FscpV2PendingBootstrapV2 {
            new_key_epoch_id: uuid(NEW_EPOCH),
            idempotency_key: uuid(BOOTSTRAP_IDEMPOTENCY),
            body: json!({}),
            new_device: device(uuid(OTHER_DEVICE), uuid(NEW_EPOCH)),
            epoch_material: epoch_material(uuid(NEW_EPOCH), 0x41),
            revision_pin: BackupRevisionPinV2::initial(uuid(NEW_EPOCH), 1, 0, 1),
            backup_watermark: BackupWatermarkV2::empty(uuid(NEW_EPOCH)),
        };
        let applied_bootstrap = FscpV2AppliedBootstrapV2 {
            new_device: pending_bootstrap.new_device.clone(),
            revision_pin: pending_bootstrap.revision_pin,
            backup_watermark: pending_bootstrap.backup_watermark,
        };
        block_on(store.put_pending_bootstrap(OWNER, &pending_bootstrap)).expect("put bootstrap");
        block_on(store.apply_bootstrap(OWNER, &applied_bootstrap)).expect("apply bootstrap");
        assert!(store.state.borrow().sessions.is_empty());
        assert!(store.state.borrow().session_metadata.is_empty());
    }

    // A borrow that is already taken must surface as `Borrowed`, not as a `RefCell` panic: the
    // realm is single-threaded, but a re-entrant call is still a programming error the ports must
    // fail closed on.
    #[test]
    fn a_held_borrow_fails_closed_instead_of_panicking() {
        let store = WebFscpV2Store::new("11111111-1111-4111-8111-111111111111").expect("store");
        let guard = store.state.borrow_mut();
        assert!(matches!(
            store.has_device_material(),
            Err(WebFscpV2StoreError::Borrowed)
        ));
        assert!(matches!(
            store.clear_device_material(),
            Err(WebFscpV2StoreError::Borrowed)
        ));
        drop(guard);
        assert!(!store.has_device_material().expect("read"));
    }

    #[test]
    fn an_owner_that_normalizes_to_empty_is_rejected() {
        assert!(matches!(
            WebFscpV2Store::new("   "),
            Err(WebFscpV2StoreError::EmptyOwner)
        ));
    }

    fn own_plaintext(
        message_uuid: Uuid,
        wire_prefix_head: &str,
        created_at: &str,
    ) -> WebV2OwnPlaintext {
        let mut wire_prefix = wire_prefix_head.to_owned();
        assert!(wire_prefix.len() <= FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS);
        wire_prefix
            .push_str(&"w".repeat(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS - wire_prefix.len()));
        WebV2OwnPlaintext {
            message_uuid,
            conversation_uuid: Uuid::from_u128(0x900),
            wire_prefix,
            created_at: created_at.to_owned(),
            plaintext: serde_json::json!({"type": "blocks", "version": 2}),
        }
    }

    #[test]
    fn own_plaintexts_replace_by_uuid_and_prune_the_oldest_entries() {
        let store = WebFscpV2Store::new("11111111-1111-4111-8111-111111111111").expect("store");

        // A second put of the same message replaces the record instead of growing the map.
        let first = own_plaintext(
            Uuid::from_u128(0x100),
            "fscp2:first",
            "2026-12-06T10:00:00.000Z",
        );
        store.put_own_plaintext(first);
        store.put_own_plaintext(own_plaintext(
            Uuid::from_u128(0x100),
            "fscp2:first",
            "2026-12-06T10:00:59.000Z",
        ));
        assert_eq!(store.state.borrow().own_plaintexts.len(), 1);
        assert_eq!(
            store
                .own_plaintext_record(Uuid::from_u128(0x100))
                .expect("replaced record")
                .created_at,
            "2026-12-06T10:00:59.000Z"
        );

        for index in 1..=FSCP_V2_MAX_OWN_PLAINTEXTS {
            store.put_own_plaintext(own_plaintext(
                Uuid::from_u128(0x100 + index as u128),
                &format!("fscp2:{index}"),
                &format!("2026-12-06T11:{:02}:{:02}.000Z", index / 60, index % 60),
            ));
        }
        // 1 replaced record plus `FSCP_V2_MAX_OWN_PLAINTEXTS` fresh ones: the oldest
        // `(createdAt, messageUuid)` is pruned, the newest survives.
        assert_eq!(
            store.state.borrow().own_plaintexts.len(),
            FSCP_V2_MAX_OWN_PLAINTEXTS
        );
        assert!(
            !store
                .state
                .borrow()
                .own_plaintexts
                .contains_key(&Uuid::from_u128(0x100))
        );
        assert!(
            store
                .state
                .borrow()
                .own_plaintexts
                .contains_key(&Uuid::from_u128(0x100 + FSCP_V2_MAX_OWN_PLAINTEXTS as u128))
        );
    }

    #[test]
    fn own_plaintext_by_wire_prefix_prefers_the_newest_report() {
        let store = WebFscpV2Store::new("11111111-1111-4111-8111-111111111111").expect("store");
        store.put_own_plaintext(own_plaintext(
            Uuid::from_u128(0x200),
            "fscp2:shared",
            "2026-12-06T10:00:00.000Z",
        ));
        store.put_own_plaintext(own_plaintext(
            Uuid::from_u128(0x201),
            "fscp2:shared",
            "2026-12-06T10:00:01.000Z",
        ));

        // A shorter slice of the same wire still matches: the recorded prefix starts with it.
        let hit = store
            .own_plaintext_record_by_wire_prefix("fscp2:sh")
            .expect("prefix hit");
        assert_eq!(hit.message_uuid, Uuid::from_u128(0x201));
        assert!(
            store.own_plaintext_record_by_wire_prefix("").is_none(),
            "an empty prefix must not match every record"
        );
        assert!(
            store
                .own_plaintext_record_by_wire_prefix("fscp2:absent")
                .is_none()
        );
    }

    fn replay_result(index: u128, timestamp: i64) -> StoredInboundResultV2 {
        StoredInboundResultV2 {
            keys: InboundReplayKeysV2 {
                message: MessageReplayKeyV2::new(uuid(DEVICE), Uuid::from_u128(index)),
                position: RatchetPositionV2 {
                    session_id: "session-bounded".to_owned(),
                    dh_public: [0x31; 32],
                    n: index as u32,
                },
            },
            padded_plaintext: "{}".to_owned(),
            plaintext_json: "{}".to_owned(),
            stored_at_unix_seconds: timestamp,
        }
    }

    #[test]
    fn stored_inbound_keeps_the_cache_bounded_and_evicts_the_oldest_entry() {
        let mut store = WebFscpV2Store::new(OWNER).expect("store");
        let base_timestamp = 1_700_000_000_i64;
        for index in 0..FSCP_V2_MAX_STORED_INBOUND {
            let result = replay_result(0x500 + index as u128, base_timestamp + index as i64);
            block_on(store.put_stored_inbound(&result)).expect("seed stored inbound");
        }
        assert_eq!(
            store.state.borrow().stored_inbound.len(),
            FSCP_V2_MAX_STORED_INBOUND
        );

        let newest = replay_result(0x900, base_timestamp + FSCP_V2_MAX_STORED_INBOUND as i64);
        block_on(store.put_stored_inbound(&newest)).expect("evicting put");
        {
            let state = store.state.borrow();
            assert_eq!(state.stored_inbound.len(), FSCP_V2_MAX_STORED_INBOUND);
            let oldest = replay_result(0x500, base_timestamp);
            assert!(!state.stored_inbound.contains_key(&oldest.keys.message));
            assert!(!state.ratchet_positions.contains(&oldest.keys.position));
            assert!(state.stored_inbound.contains_key(&newest.keys.message));
            assert!(state.ratchet_positions.contains(&newest.keys.position));
            assert!(state.stored_inbound.contains_key(&MessageReplayKeyV2::new(
                uuid(DEVICE),
                Uuid::from_u128(0x501)
            )));
        }

        // Eviction is by `(storedAtUnixSeconds, replayKey)`, not insertion order: a later write
        // whose timestamp is the oldest is evicted itself.
        let stale = replay_result(0xa00, base_timestamp - 1);
        block_on(store.put_stored_inbound(&stale)).expect("stale put");
        let state = store.state.borrow();
        assert_eq!(state.stored_inbound.len(), FSCP_V2_MAX_STORED_INBOUND);
        assert!(!state.stored_inbound.contains_key(&stale.keys.message));
        assert!(!state.ratchet_positions.contains(&stale.keys.position));
        assert!(state.stored_inbound.contains_key(&newest.keys.message));
    }

    #[test]
    fn stored_inbound_eviction_breaks_timestamp_ties_by_replay_key() {
        let mut store = WebFscpV2Store::new(OWNER).expect("store");
        let timestamp = 1_700_000_000_i64;
        for index in 0..FSCP_V2_MAX_STORED_INBOUND {
            let result = replay_result(0x1000 + index as u128, timestamp);
            block_on(store.put_stored_inbound(&result)).expect("seed stored inbound");
        }

        // Same timestamp, smaller replay key than every stored entry: the new entry is the lowest
        // `(storedAtUnixSeconds, replayKey)` pair and is evicted itself.
        let low_key = replay_result(0x0f, timestamp);
        block_on(store.put_stored_inbound(&low_key)).expect("low key put");
        assert!(
            !store
                .state
                .borrow()
                .stored_inbound
                .contains_key(&low_key.keys.message)
        );

        // Same timestamp, larger replay key: the smallest stored key is evicted.
        let high_key = replay_result(0x1fff, timestamp);
        block_on(store.put_stored_inbound(&high_key)).expect("high key put");
        let state = store.state.borrow();
        assert_eq!(state.stored_inbound.len(), FSCP_V2_MAX_STORED_INBOUND);
        assert!(state.stored_inbound.contains_key(&high_key.keys.message));
        assert!(!state.stored_inbound.contains_key(&MessageReplayKeyV2::new(
            uuid(DEVICE),
            Uuid::from_u128(0x1000)
        )));
    }

    #[test]
    fn ratchet_positions_keep_the_set_bounded() {
        let mut store = WebFscpV2Store::new(OWNER).expect("store");
        for n in 0..=FSCP_V2_MAX_RATCHET_POSITIONS {
            let position = RatchetPositionV2 {
                session_id: "session-bounded".to_owned(),
                dh_public: [0x32; 32],
                n: n as u32,
            };
            block_on(store.put_ratchet_position(&position)).expect("put position");
        }
        let state = store.state.borrow();
        assert_eq!(state.ratchet_positions.len(), FSCP_V2_MAX_RATCHET_POSITIONS);
        assert!(!state.ratchet_positions.contains(&RatchetPositionV2 {
            session_id: "session-bounded".to_owned(),
            dh_public: [0x32; 32],
            n: 0,
        }));
        assert!(state.ratchet_positions.contains(&RatchetPositionV2 {
            session_id: "session-bounded".to_owned(),
            dh_public: [0x32; 32],
            n: FSCP_V2_MAX_RATCHET_POSITIONS as u32,
        }));
    }

    #[test]
    fn sender_identity_anchors_are_capped_without_evicting_existing_keys() {
        let store = WebFscpV2Store::new(OWNER).expect("store");
        let epoch = uuid(PREVIOUS_EPOCH);
        let identity = AccountIdentityPublicV2::from_public_keys([0x71; 32], vec![0x72; 1952])
            .expect("fixture anchor identity");
        for index in 0..FSCP_V2_MAX_IDENTITY_ANCHORS {
            store.record_sender_identity(
                Uuid::from_u128(1 + index as u128),
                epoch,
                identity.clone(),
            );
        }
        assert_eq!(
            store.state.borrow().identity_anchors.len(),
            FSCP_V2_MAX_IDENTITY_ANCHORS
        );

        // An existing key is still replaced in place at the bound.
        let existing_sender = Uuid::from_u128(1);
        let replacement = AccountIdentityPublicV2::from_public_keys([0x81; 32], vec![0x82; 1952])
            .expect("replacement identity");
        store.record_sender_identity(existing_sender, epoch, replacement.clone());
        assert_eq!(
            store.cached_sender_identity(existing_sender, epoch),
            Some(replacement)
        );

        // A new key at the bound is ignored: an existing anchor is never evicted.
        let new_sender = Uuid::from_u128(1 + FSCP_V2_MAX_IDENTITY_ANCHORS as u128);
        store.record_sender_identity(new_sender, epoch, identity);
        assert!(store.cached_sender_identity(new_sender, epoch).is_none());
        assert_eq!(
            store.state.borrow().identity_anchors.len(),
            FSCP_V2_MAX_IDENTITY_ANCHORS
        );
        assert!(
            store
                .cached_sender_identity(existing_sender, epoch)
                .is_some()
        );
    }
}
