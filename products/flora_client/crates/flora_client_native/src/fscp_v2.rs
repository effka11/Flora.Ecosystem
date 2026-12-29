//! Native FCS-2 storage seam — the `flora-client-fscp` v2 ports over process-local maps.
//!
//! Owner: `Flora.Client`. Placement and dependency rule: `architecture.md` §8.1; storage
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
//! binding. The device, backup, D2D, rotation, bootstrap and session methods do name an owner; a
//! call for a different owner fails closed with [`NativeV2StoreError::ForeignOwner`] instead of
//! reading or writing across accounts.
//!
//! # What is stored
//!
//! Only what the ports and the facade define: stored inbound results, consumed ratchet positions,
//! the exact `fscp2:` outbound wire, device bundle records, host-sealed account identity bytes,
//! the sealed backup revision pin/watermark (D22/D26), the received D2D envelope, the pending
//! rotation/bootstrap with their epoch material, the directed-session snapshots (D36) and the
//! private v2 device material of one device/epoch ([`FscpV2DeviceMaterialV2`], `FCS2-5b`). The
//! material is the only field that owns private keys; it is kept behind `Arc` and leaves through
//! the kernel's signing
//! ports, never as copied halves. [`Debug`] for the store prints the owner and the material's
//! public `deviceKeyId`, nothing else; [`SealedAccountIdentityV2`] redacts its bytes,
//! [`FscpV2D2dStoredEnvelopeV2`] redacts the approve token,
//! [`FscpV2RotationEpochMaterialV2`] redacts the epoch keys and [`FscpV2SessionRecordV2`] redacts
//! its §10.1 ratchet state.
//!
//! # Device material is one device and one epoch
//!
//! [`NativeV2Stores::ensure_device_material`] generates the material once and returns the stored
//! instance on every later call, [`NativeV2Stores::import_device_material`] fills an empty store
//! from backup parts and fails closed instead of overwriting, and
//! [`NativeV2Stores::clear_device_material`] drops it. Replacing live material in place
//! (`replace_device_material`) lands with the rotation slice; until then a rotation clears and
//! ensures explicitly. The store seals nothing: durability belongs to the host keystore adapter
//! behind the same seam.
//!
//! # Sender identity anchors are a process-local cache
//!
//! [`NativeV2Stores::record_sender_identity`] keeps the public account identity of a sender for
//! one `(senderUserUuid, keyEpochId)` pair, and [`NativeV2Stores::cached_sender_identity`]
//! returns it to the D54 comparison on a later receive. [`NativeV2Stores::receive_dm`] checks a
//! fresh wire's sender bundle against the cached anchor and records the verified identity after
//! a successful open. The map is neither serialized nor exported: only
//! [`NativeV2Stores::clear_sender_identities`] drops it, and rotation/bootstrap do not touch it.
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
//! # Bootstrap is one step
//!
//! [`FscpV2BootstrapVault`] persists the first-epoch bootstrap before the first `POST .../epochs`
//! and applies an accepted one under the same lock: the new epoch material, the genesis device,
//! the initial revision pin and the empty watermark land together with a wipe of every other v2
//! memory — device records, sealed identities, sessions, replay records, outbox entries, applied
//! epochs and any pending rotation. After
//! [`apply_bootstrap`](FscpV2BootstrapVault::apply_bootstrap) returns `Ok`, the store matches a
//! fresh v2 history. Replacing the live `device_material` stays with the host adapter, exactly as
//! for rotation.
//!
//! [`Debug`]: core::fmt::Debug

use std::collections::{BTreeMap, BTreeSet};
use std::future::{Future, ready};
use std::mem::size_of;
use std::sync::{Arc, Mutex, MutexGuard};
use zeroize::Zeroizing;

mod persist;

use flora_client::{Rng, TransportError};
use flora_client_fscp::normalize_owner;
use flora_client_fscp::v2::FscpV2StoredDeviceStatus;
use flora_client_fscp::v2::{
    AccountIdentityPublicV2, ActiveDeviceBundleV2, DeviceApproveApproverStatusV2,
    DeviceApproveApproverV2, DeviceApproveError, DeviceApproveInputV2, DeviceApproveTargetV2,
    DeviceKeyRefV2, EnvelopeRecipientPolicyV2, ExpectedInboundSenderV2,
    FSCP_V2_MAX_IDENTITY_ANCHORS, FSCP_V2_MAX_RATCHET_POSITIONS, FSCP_V2_MAX_STORED_INBOUND,
    FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES, FscpV2CheckedReceiveError, FscpV2DeviceStore,
    FscpV2EstablishedInboundSessionV2, FscpV2EstablishedOutboundSessionV2, FscpV2FirstContactError,
    FscpV2IdentityAnchorSourceV2, FscpV2OutboundError, FscpV2OutboxStore, FscpV2ReceiveDmInputV2,
    FscpV2ReceiveError, FscpV2ReceiveOutcomeV2, FscpV2ReplayStore, FscpV2SendDmInputV2,
    FscpV2SendError, FscpV2SendRecipientV2, FscpV2SentDmV2, FscpV2SessionRecordV2,
    FscpV2SessionStore, FscpV2StoredDeviceRecord, HandshakeInputV2, IdentityBindingVerdictV2,
    MessageReplayKeyV2, MlKem768Ciphertext, OwnEnvelopeRecipientV2, PersistedOutboundSendV2,
    PqxdhError, RatchetPositionV2, SafetyNumberError, SafetyNumberIdentityV2,
    SealedAccountIdentityV2, SendAttemptOutcomeV2, SendRetryActionV2, SenderBundleError,
    SenderDeviceStatusV2, SenderInboundStateV2, StoredInboundResultV2, V2CryptoError,
    X25519PublicKey, answer_inbound_handshake_v2, build_device_approve_v2, conversation_uuid_dm_v2,
    decode_base64url_strict_v2, encode_base64url_v2, receive_dm_checked_v2, retry_outbound_send_v2,
    safety_number_v2, send_dm_v2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2, FscpV2BackupVault};
use flora_client_fscp::v2_bootstrap::{
    FscpV2AppliedBootstrapV2, FscpV2BootstrapVault, FscpV2PendingBootstrapV2,
};
use flora_client_fscp::v2_d2d::{
    BackupSessionEntryV2, D2dBuildInputV2, D2dEpochInputV2, D2dEpochMaterialV2, D2dRecoveryError,
    D2dSealParamsV2, D2dTargetExpectationV2, D2dTargetV2, D2dUserConfirmationV2,
    FscpV2D2dDevicesApi, FscpV2D2dEnvelopeStore, FscpV2D2dError, FscpV2D2dRecoveryVault,
    FscpV2D2dStoredEnvelopeV2, FscpV2D2dTargetLookupV2, FscpV2DeviceBundleV2,
    build_d2d_recovery_v2, open_d2d_recovery_for_device_v2, prepare_d2d_target_v2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialError, FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialSpecV2,
    FscpV2DeviceMaterialV2, FscpV2MaterialSessionError, verify_recovered_account_identity_v2,
};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, FscpV2AppliedRotationV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2, FscpV2RotationVault,
};
use uuid::Uuid;

use crate::fscp_v2_bootstrap::NativeV2SecureRandom;
use crate::rng::NativeCryptoRng;

/// Why the native FCS-2 store refused an operation.
#[derive(Debug, thiserror::Error)]
pub enum NativeV2StoreError {
    /// Another thread panicked while holding the lock; the store cannot be trusted afterwards.
    #[error("native FCS-2 store is poisoned")]
    Poisoned,
    /// The store was constructed for an owner that normalizes to an empty string.
    #[error("native FCS-2 store requires a non-empty owner")]
    EmptyOwner,
    /// A call named an owner other than the one this store is bound to, including the
    /// `userUuid` of a device-material spec or import.
    #[error("native FCS-2 store is bound to another owner")]
    ForeignOwner,
    /// The store already holds v2 device material; import never overwrites it.
    #[error("native FCS-2 store already holds v2 device material")]
    MaterialExists,
    /// Generating or importing the v2 device material failed.
    #[error(transparent)]
    DeviceMaterial(#[from] FscpV2DeviceMaterialError),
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
    /// The store already holds a bootstrap with a different `(newKeyEpochId, idempotencyKey)`.
    #[error("native FCS-2 store already holds a different pending bootstrap")]
    PendingBootstrapMismatch,
    /// `apply_bootstrap` ran while no bootstrap was persisted.
    #[error("native FCS-2 store has no pending bootstrap to apply")]
    MissingPendingBootstrap,
    /// A persisted bootstrap could not be re-materialized from its own epoch material.
    ///
    /// [`FscpV2RotationEpochMaterialV2::new`] validates the Ed25519 public half, so a record this
    /// store accepted can never fail the copy; the variant keeps that copy fail-closed instead of
    /// panicking if the invariant is ever broken.
    #[error("native FCS-2 pending bootstrap material is malformed")]
    MalformedPendingBootstrap,
    /// A recovered D2D epoch or session failed validation; nothing was applied.
    #[error("native FCS-2 store: malformed recovered D2D material")]
    MalformedRecoveredD2d,
    /// Applying recovered D2D epochs requires stored v2 device material.
    #[error("native FCS-2 store has no v2 device material")]
    MissingDeviceMaterial,
    /// Persisted state payload is malformed or violates the codec invariants.
    #[error("native FCS-2 persisted state is corrupt")]
    PersistedCorrupt,
    /// Persisted state payload carries a format version this build does not read.
    #[error("native FCS-2 persisted state version {found} is unsupported")]
    PersistedVersionUnsupported { found: u8 },
    /// Persisted state could not be encoded.
    #[error("native FCS-2 persisted state could not be serialized")]
    PersistedSerialization,
}

/// Redacted outcome of one native D2D envelope apply.
///
/// Carries only the server-visible recovery request id and the number of
/// epochs written; no key half or ratchet state can leave through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeV2D2dApplySummary {
    /// `recoveryRequestId` of the opened and applied envelope.
    pub recovery_request_id: Uuid,
    /// Number of recovered epochs applied in the one transaction.
    pub epochs_applied: usize,
}

/// Failure of one native D2D envelope apply.
///
/// Every variant is safe to map across FFI later: ids, counts and typed
/// redacted errors only, never a private key half or ratchet state.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NativeV2D2dError {
    /// The store refused the apply or held malformed recovered material.
    #[error(transparent)]
    Store(#[from] NativeV2StoreError),
    /// The envelope, source bundle or TTL check rejected the recovery.
    #[error(transparent)]
    D2d(#[from] D2dRecoveryError),
    /// The store holds no v2 device material to recover into.
    #[error("native FCS-2 D2D: the store holds no device material")]
    MissingDeviceMaterial,
    /// The source material belongs to another user or epoch than the request.
    #[error("native FCS-2 D2D: source device material belongs to another {0}")]
    SourceMaterial(&'static str),
    /// The registry view has no published bundle for the target device.
    #[error("native FCS-2 D2D: target device {device_uuid} has no published bundle")]
    MissingTarget { device_uuid: Uuid },
    /// The target's approve record did not parse or did not verify.
    #[error(transparent)]
    Approve(#[from] DeviceApproveError),
    /// The owner id is empty.
    #[error("native FCS-2 D2D: owner is empty")]
    Owner,
    /// The request's public target/approver fields violate a closed invariant.
    #[error("native FCS-2 D2D: {0}")]
    Invalid(&'static str),
    /// Applied epoch material for the target epoch is missing from the store.
    #[error("native FCS-2 D2D: applied epoch material is missing")]
    MissingEpochMaterial,
    /// A stored directed session could not be exported into a §10.1 backup entry.
    #[error("native FCS-2 D2D: stored session state is malformed")]
    MalformedSession,
    /// The host entropy source failed while drawing the seal salt/nonce.
    #[error("native FCS-2 D2D: seal entropy source failed")]
    Entropy,
}

/// Public fields of one §10.4 D2D target resolve (prepare) request.
///
/// Only published bundles, server statuses and the optional approve record travel here; no key
/// half or token is part of the type.
#[derive(Debug, Clone)]
pub struct NativeV2D2dTargetRequest {
    /// Account both devices belong to.
    pub user_uuid: Uuid,
    /// Epoch of the recovery.
    pub key_epoch_id: Uuid,
    /// Target device.
    pub target_device_uuid: Uuid,
    /// `deviceKeyId` of the target.
    pub target_device_key_id: Uuid,
    /// Published target bundle (active or pending).
    pub target_bundle: serde_json::Value,
    /// Registry lifecycle of the target.
    pub target_status: FscpV2StoredDeviceStatus,
    /// Approve record of a pending target, if any.
    pub approve_record: Option<serde_json::Value>,
    /// Active bundle of the approving device, if any.
    pub approver_bundle: Option<serde_json::Value>,
    /// Registry lifecycle of the approving device.
    pub approver_status: Option<FscpV2StoredDeviceStatus>,
}

/// Public outcome of one native §10.4 target prepare: ids and the fingerprint only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeV2D2dPreparedTarget {
    /// `deviceUuid` of the verified target.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the verified target.
    pub device_key_id: Uuid,
    /// 64 lowercase hex characters over the target ids and signing keys.
    pub fingerprint_hex: String,
}

/// Request of one native §10.4 D2D recovery envelope build (the owner comes from the store).
#[derive(Debug, Clone)]
pub struct NativeV2D2dSendRequest {
    /// Target and approver fields shared with prepare.
    pub target: NativeV2D2dTargetRequest,
    /// `recoveryRequestId` the envelope is bound to.
    pub recovery_request_id: Uuid,
    /// Fingerprint the user explicitly confirmed.
    pub confirmation_hex: String,
}

/// Built §10.4 recovery envelope ready for `POST .../recover-key`.
///
/// The envelope is the public sealed `DeviceToDeviceRecoveryEnvelopeV2` JSON object; no private
/// key or ratchet state is part of it.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeV2D2dRecoveryEnvelope {
    /// `recoveryRequestId` the envelope was built for.
    pub recovery_request_id: Uuid,
    /// Exact wire object for `POST .../recover-key`.
    pub envelope: serde_json::Value,
}

/// In-memory device-registry view built from the public D2D target fields.
struct NativeV2LocalD2dDevices<'a> {
    request: &'a NativeV2D2dTargetRequest,
}

impl FscpV2D2dDevicesApi for NativeV2LocalD2dDevices<'_> {
    fn get_device_bundle(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2DeviceBundleV2>, TransportError>> {
        let result = if key_epoch_id == &self.request.key_epoch_id {
            if device_uuid == &self.request.target_device_uuid {
                Some(FscpV2DeviceBundleV2 {
                    bundle: self.request.target_bundle.clone(),
                    status: self.request.target_status,
                })
            } else {
                match (&self.request.approver_bundle, self.request.approver_status) {
                    (Some(bundle), Some(status)) => Some(FscpV2DeviceBundleV2 {
                        bundle: bundle.clone(),
                        status,
                    }),
                    _ => None,
                }
            }
        } else {
            None
        };
        ready(Ok(result))
    }

    fn get_approve_record(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<serde_json::Value>, TransportError>> {
        let result = if key_epoch_id == &self.request.key_epoch_id
            && device_uuid == &self.request.target_device_uuid
        {
            self.request.approve_record.clone()
        } else {
            None
        };
        ready(Ok(result))
    }
}

/// Map one kernel prepare failure onto the native D2D error vocabulary.
fn map_prepare_d2d_error(error: FscpV2D2dError<NativeV2StoreError>) -> NativeV2D2dError {
    match error {
        FscpV2D2dError::Transport(_) => {
            NativeV2D2dError::Invalid("local device registry transport failed")
        }
        FscpV2D2dError::D2d(error) => NativeV2D2dError::D2d(error),
        FscpV2D2dError::Approve(error) => NativeV2D2dError::Approve(error),
        FscpV2D2dError::MissingTarget { device_uuid } => {
            NativeV2D2dError::MissingTarget { device_uuid }
        }
        FscpV2D2dError::Owner => NativeV2D2dError::Owner,
        FscpV2D2dError::Storage(error) => NativeV2D2dError::Store(error),
        // A future orchestration failure is still a refused D2D operation.
        _ => NativeV2D2dError::Invalid("D2D request failed"),
    }
}

/// Resolve and verify one §10.4 target from the request's public fields.
async fn resolve_native_d2d_target(
    request: &NativeV2D2dTargetRequest,
) -> Result<D2dTargetV2, NativeV2D2dError> {
    match (&request.approver_bundle, request.approver_status) {
        (Some(_), None) => {
            return Err(NativeV2D2dError::Invalid(
                "approverStatus is required when approverBundle is present",
            ));
        }
        (None, Some(_)) => {
            return Err(NativeV2D2dError::Invalid(
                "approverBundle is required when approverStatus is present",
            ));
        }
        _ => {}
    }
    let devices = NativeV2LocalD2dDevices { request };
    let user_uuid = request.user_uuid.to_string();
    let lookup = FscpV2D2dTargetLookupV2 {
        owner_user_uuid: &user_uuid,
        user_uuid: request.user_uuid,
        key_epoch_id: request.key_epoch_id,
        target_device_uuid: request.target_device_uuid,
        target_device_key_id: request.target_device_key_id,
    };
    prepare_d2d_target_v2::<_, NativeV2StoreError>(&devices, &lookup)
        .await
        .map_err(map_prepare_d2d_error)
}

/// Resolve and fingerprint one §10.4 D2D target without touching any store.
///
/// The request carries only public fields, so no material, owner store or ratchet state is
/// required; the fingerprint is the value the UI shows before the user confirms it.
///
/// # Errors
///
/// [`NativeV2D2dError::Invalid`] for inconsistent approver fields, missing target bundle or a
/// revoked target; [`NativeV2D2dError::Approve`] when the approve record does not parse or
/// verify; and the kernel's [`D2dRecoveryError`] for target key or id refusals.
pub async fn prepare_d2d_target_v2_native(
    request: &NativeV2D2dTargetRequest,
) -> Result<NativeV2D2dPreparedTarget, NativeV2D2dError> {
    let target = resolve_native_d2d_target(request).await?;
    let fingerprint = target.fingerprint(request.user_uuid);
    Ok(NativeV2D2dPreparedTarget {
        device_uuid: fingerprint.device_uuid,
        device_key_id: fingerprint.device_key_id,
        fingerprint_hex: fingerprint.hex,
    })
}

/// DM binding metadata of one directed session (§10.1 `conversationSessions`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NativeV2SessionMetadata {
    conversation_uuid: Uuid,
    peer_user_uuid: Uuid,
    peer_device_uuid: Uuid,
}

/// Extract the session id and §10.1 DM binding metadata of one backup session object.
fn session_metadata_from_backup(
    session: &serde_json::Value,
) -> Option<(String, NativeV2SessionMetadata)> {
    let object = session.as_object()?;
    let session_id = object.get("sessionIdBase64Url")?.as_str()?.to_owned();
    let conversation_uuid = Uuid::parse_str(object.get("conversationUuid")?.as_str()?).ok()?;
    let peer_user_uuid = Uuid::parse_str(object.get("peerUserUuid")?.as_str()?).ok()?;
    let peer_device_uuid = Uuid::parse_str(object.get("peerDeviceUuid")?.as_str()?).ok()?;
    Some((
        session_id,
        NativeV2SessionMetadata {
            conversation_uuid,
            peer_user_uuid,
            peer_device_uuid,
        },
    ))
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
    pending_bootstrap: Option<FscpV2PendingBootstrapV2>,
    applied_epochs: BTreeMap<Uuid, FscpV2RotationEpochMaterialV2>,
    /// Directed sessions keyed by `sessionId` (base64url, 32 bytes).
    sessions: BTreeMap<String, FscpV2SessionRecordV2>,
    /// DM binding metadata of each stored session, keyed by `sessionId`.
    session_metadata: BTreeMap<String, NativeV2SessionMetadata>,
    /// Private v2 device material of this store's one device/epoch, shared with signers by `Arc`.
    device_material: Option<Arc<FscpV2DeviceMaterialV2>>,
    /// Cached sender account identities keyed by `(senderUserUuid, keyEpochId)` (D54).
    ///
    /// Process-local and never serialized: this is the trust anchor a later checked receive
    /// compares a sender bundle against, not durable state.
    identity_anchors: BTreeMap<(Uuid, Uuid), AccountIdentityPublicV2>,
}

/// The FCS-2 storage ports over a process-local map bound to one normalized owner.
///
/// One value implements [`FscpV2ReplayStore`], [`FscpV2OutboxStore`], [`FscpV2DeviceStore`],
/// [`FscpV2BackupVault`], [`FscpV2D2dEnvelopeStore`], [`FscpV2RotationVault`],
/// [`FscpV2BootstrapVault`] and [`FscpV2SessionStore`] with a single [`NativeV2StoreError`], so it
/// can be passed to every orchestrator of `flora_client_fscp::v2`, `v2_backup`, `v2_d2d`,
/// `v2_rotation` and `v2_bootstrap` without splitting the state across adapters.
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

    /// The v2 device material this store holds, or `None` before generation/import.
    ///
    /// The `Arc` shares the one instance: callers sign through it and never clone private
    /// halves.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::Poisoned`] when another thread panicked while holding the lock.
    pub fn device_material(
        &self,
    ) -> Result<Option<Arc<FscpV2DeviceMaterialV2>>, NativeV2StoreError> {
        self.with_state(|state| state.device_material.clone())
    }

    /// Whether this store holds v2 device material.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::Poisoned`] when another thread panicked while holding the lock.
    pub fn has_device_material(&self) -> Result<bool, NativeV2StoreError> {
        self.with_state(|state| state.device_material.is_some())
    }

    /// Return the stored v2 device material, generating it from `spec` if the store is empty.
    ///
    /// Idempotent and no-overwrite: the material stored first wins, so a later `spec` never
    /// replaces it (a rotation clears before ensuring the next epoch). Generation draws every
    /// key from the fail-closed [`NativeCryptoRng`]; a failed OS read panics there instead of
    /// storing predictable material.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::ForeignOwner`] when `spec.user_uuid` is not this store's owner,
    /// [`NativeV2StoreError::DeviceMaterial`] when the spec is malformed, and
    /// [`NativeV2StoreError::Poisoned`] when another thread panicked while holding the lock.
    pub fn ensure_device_material(
        &self,
        spec: &FscpV2DeviceMaterialSpecV2,
    ) -> Result<Arc<FscpV2DeviceMaterialV2>, NativeV2StoreError> {
        if normalize_owner(&spec.user_uuid.to_string()) != self.owner_norm {
            return Err(NativeV2StoreError::ForeignOwner);
        }
        let mut state = self.lock()?;
        if let Some(material) = &state.device_material {
            return Ok(Arc::clone(material));
        }
        let mut rng = NativeCryptoRng;
        let mut random = |dst: &mut [u8]| {
            fill_from_rng(&mut rng, dst);
            Ok(())
        };
        let material = FscpV2DeviceMaterialV2::generate(&mut random, spec)
            .map_err(NativeV2StoreError::from)?;
        let material = Arc::new(material);
        state.device_material = Some(Arc::clone(&material));
        Ok(material)
    }

    /// Import v2 device material into an empty store (backup/recovery path).
    ///
    /// Fail-closed: the store never overwrites existing material, so a second import returns
    /// [`NativeV2StoreError::MaterialExists`] and leaves the stored value untouched. The
    /// validated material is stored before the `Arc` is returned, so the caller signs with the
    /// same instance later reads see.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::ForeignOwner`] when `parts.user_uuid` is not this store's owner,
    /// [`NativeV2StoreError::MaterialExists`] when material is already stored,
    /// [`NativeV2StoreError::DeviceMaterial`] when a key length or pre-key id is invalid, and
    /// [`NativeV2StoreError::Poisoned`] when another thread panicked while holding the lock.
    pub fn import_device_material(
        &self,
        parts: FscpV2DeviceMaterialPartsV2<'_>,
    ) -> Result<Arc<FscpV2DeviceMaterialV2>, NativeV2StoreError> {
        if normalize_owner(&parts.user_uuid.to_string()) != self.owner_norm {
            return Err(NativeV2StoreError::ForeignOwner);
        }
        let mut state = self.lock()?;
        if state.device_material.is_some() {
            return Err(NativeV2StoreError::MaterialExists);
        }
        let material =
            Arc::new(FscpV2DeviceMaterialV2::from_parts(parts).map_err(NativeV2StoreError::from)?);
        state.device_material = Some(Arc::clone(&material));
        Ok(material)
    }

    /// Drop the stored v2 device material.
    ///
    /// This is the explicit epoch transition of this slice; no other port's state is touched.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::Poisoned`] when another thread panicked while holding the lock.
    pub fn clear_device_material(&self) -> Result<(), NativeV2StoreError> {
        self.with_state(|state| {
            state.device_material = None;
        })
    }

    /// Whether the stored device material belongs to a bootstrap the server has not accepted yet.
    ///
    /// A bootstrap persists its pending record and genesis material before `POST .../epochs`;
    /// after a transport or protocol failure the pair stays so the exact body can be retried.
    /// Until one of those outcomes lands, that material names an epoch no other party has seen
    /// and must not be presented as a published device bundle.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::Poisoned`] when another thread panicked while holding the lock.
    pub fn has_unaccepted_bootstrap_material(&self) -> Result<bool, NativeV2StoreError> {
        self.with_state(|state| Self::unaccepted_bootstrap_epoch(state).is_some())
    }

    /// Discard an unaccepted bootstrap whose genesis material cannot serve
    /// `target_key_epoch_id`.
    ///
    /// The enrollment path calls this when the server already has a primary epoch: the pending
    /// bootstrap can never be accepted (a second bootstrap is refused), so its genesis material
    /// and pending body are dropped together and the caller generates material for the server
    /// epoch. A matching target epoch or any other stored state is left untouched.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::Poisoned`] when another thread panicked while holding the lock.
    pub fn discard_unaccepted_bootstrap_material_for_epoch(
        &self,
        target_key_epoch_id: Uuid,
    ) -> Result<bool, NativeV2StoreError> {
        self.with_state(|state| {
            let Some(epoch) = Self::unaccepted_bootstrap_epoch(state) else {
                return false;
            };
            if epoch == target_key_epoch_id {
                return false;
            }
            state.pending_bootstrap = None;
            state.device_material = None;
            true
        })
    }

    /// `(pending bootstrap epoch)` when the pending record and the stored genesis material agree
    /// on one epoch that has no applied device/epoch record yet.
    fn unaccepted_bootstrap_epoch(state: &NativeV2State) -> Option<Uuid> {
        let pending = state.pending_bootstrap.as_ref()?;
        let epoch = pending.new_key_epoch_id;
        if state.applied_epochs.contains_key(&epoch)
            || state
                .devices
                .values()
                .any(|device| device.key_epoch_id == epoch)
        {
            return None;
        }
        let material = state.device_material.as_ref()?;
        (material.key_epoch_id() == epoch).then_some(epoch)
    }

    /// Cached account identity of `(sender_user_uuid, key_epoch_id)`, if one was recorded.
    ///
    /// A poisoned lock is a cache miss instead of a panic: the anchor only feeds the D54
    /// identity comparison, so losing it never gates storage or crypto.
    #[must_use]
    pub fn cached_sender_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        let state = self.lock().ok()?;
        state
            .identity_anchors
            .get(&(sender_user_uuid, key_epoch_id))
            .cloned()
    }

    /// Record the verified account identity of `(sender_user_uuid, key_epoch_id)`.
    ///
    /// Insert-or-overwrite under the store lock for an existing key. Once the map holds
    /// [`FSCP_V2_MAX_IDENTITY_ANCHORS`] keys a new key is ignored: existing anchors are never
    /// evicted because dropping one would weaken D54 rebind detection. The value never leaves
    /// process memory, no v2 payload or snapshot carries it, and a poisoned lock turns the write
    /// into a no-op instead of a panic.
    pub fn record_sender_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
        identity: AccountIdentityPublicV2,
    ) {
        if let Ok(mut state) = self.lock() {
            let key = (sender_user_uuid, key_epoch_id);
            if state.identity_anchors.contains_key(&key)
                || state.identity_anchors.len() < FSCP_V2_MAX_IDENTITY_ANCHORS
            {
                state.identity_anchors.insert(key, identity);
            }
        }
    }

    /// Drop every cached sender account identity.
    ///
    /// Only the anchors are wiped; replay records, sessions, devices, backup state and device
    /// material stay as they were. A poisoned lock turns the wipe into a no-op instead of a
    /// panic.
    pub fn clear_sender_identities(&self) {
        if let Ok(mut state) = self.lock() {
            state.identity_anchors.clear();
        }
    }

    /// Record the §10.1 DM binding metadata of a stored session.
    ///
    /// The write is ignored when the session is not stored, so the metadata map stays keyed by
    /// live session ids only.
    fn set_session_metadata(
        &self,
        session_id: &str,
        conversation_uuid: Uuid,
        peer_user_uuid: Uuid,
        peer_device_uuid: Uuid,
    ) -> Result<(), NativeV2StoreError> {
        self.with_state(|state| {
            if state.sessions.contains_key(session_id) {
                state.session_metadata.insert(
                    session_id.to_owned(),
                    NativeV2SessionMetadata {
                        conversation_uuid,
                        peer_user_uuid,
                        peer_device_uuid,
                    },
                );
            }
        })
    }

    /// All stored directed-session ids in ascending order.
    fn session_ids(&self) -> Result<BTreeSet<String>, NativeV2StoreError> {
        self.with_state(|state| state.sessions.keys().cloned().collect())
    }

    /// Clone the sender account-identity anchors for one checked receive.
    ///
    /// [`receive_dm_checked_v2`] takes the store as `&mut NativeV2Stores`, so its anchor source
    /// cannot borrow the same store; the map is copied under the lock before the call and never
    /// sees this receive's own record. A poisoned lock yields an empty snapshot: the anchors only
    /// feed the D54 comparison, and the receive reports the poisoned store through its own port
    /// call.
    fn identity_anchors_snapshot(&self) -> SnapshotIdentityAnchors {
        match self.lock() {
            Ok(state) => SnapshotIdentityAnchors(state.identity_anchors.clone()),
            Err(_) => SnapshotIdentityAnchors(BTreeMap::new()),
        }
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

    /// Rebuild a pending bootstrap as an owned value.
    ///
    /// [`FscpV2PendingBootstrapV2`] is not `Clone`: its epoch material owns zeroizing private
    /// halves, so the copy goes back through [`FscpV2RotationEpochMaterialV2::new`], which
    /// re-validates the Ed25519 public half.
    fn copy_pending_bootstrap(
        pending: &FscpV2PendingBootstrapV2,
    ) -> Result<FscpV2PendingBootstrapV2, NativeV2StoreError> {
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
        .map_err(|_| NativeV2StoreError::MalformedPendingBootstrap)?;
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

/// Read-only copy of the sender anchors for one checked receive.
///
/// [`receive_dm_checked_v2`] borrows the store mutably, so the anchor source cannot read the
/// store's own map; [`NativeV2Stores::receive_dm`] clones it into this snapshot first. The
/// registry is always `None`: this seam has no device-registry client, so D54 compares only the
/// cached anchor (documented residual) until the host supplies one.
struct SnapshotIdentityAnchors(BTreeMap<(Uuid, Uuid), AccountIdentityPublicV2>);

impl FscpV2IdentityAnchorSourceV2 for SnapshotIdentityAnchors {
    fn cached_account_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        self.0.get(&(sender_user_uuid, key_epoch_id)).cloned()
    }

    fn registry_account_identity(
        &self,
        _sender_user_uuid: Uuid,
        _key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        None
    }
}

impl core::fmt::Debug for NativeV2Stores {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut debug = f.debug_struct("NativeV2Stores");
        debug.field("owner_norm", &self.owner_norm);
        // Public identifier only: the store's `Debug` is diagnostic output, never a secret dump.
        // `try_lock` keeps formatting non-blocking when another thread is mid-operation.
        if let Ok(state) = self.state.try_lock()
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
fn remember_ratchet_position(state: &mut NativeV2State, position: RatchetPositionV2) {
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
fn record_stored_inbound(state: &mut NativeV2State, result: StoredInboundResultV2) {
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
        ready(self.with_state(|state| record_stored_inbound(state, result.clone())))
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
        ready(self.with_state(|state| remember_ratchet_position(state, position.clone())))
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
            state.session_metadata.remove(session_id);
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

impl FscpV2D2dRecoveryVault for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn apply_recovered_epochs(
        &mut self,
        owner_norm: &str,
        epochs: &[D2dEpochMaterialV2],
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_checked(owner_norm, |state| {
            let existing_material = state
                .device_material
                .clone()
                .ok_or(NativeV2StoreError::MissingDeviceMaterial)?;
            if epochs.is_empty() {
                return Err(NativeV2StoreError::MalformedRecoveredD2d);
            }
            let target_epoch_id = existing_material.key_epoch_id();
            let mut epoch_materials = Vec::with_capacity(epochs.len());
            let mut seen_epochs = BTreeSet::new();
            let mut session_records = Vec::new();
            let mut session_metadata = Vec::new();
            let mut rebuilt_material = None;
            // Validate and build every piece before the first mutation, so a
            // malformed epoch or session leaves the store exactly as it was.
            for epoch in epochs {
                if !seen_epochs.insert(epoch.key_epoch_id) {
                    return Err(NativeV2StoreError::MalformedRecoveredD2d);
                }
                verify_recovered_account_identity_v2(
                    epoch.ed25519_private_key(),
                    epoch.ml_dsa_65_private_key(),
                    &epoch.ed25519_public_key,
                    &epoch.ml_dsa_65_public_key,
                )
                .map_err(|_| NativeV2StoreError::MalformedRecoveredD2d)?;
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
                .map_err(|_| NativeV2StoreError::MalformedRecoveredD2d)?;
                epoch_materials.push(epoch_material);
                for session in epoch.conversation_sessions() {
                    let record = FscpV2SessionRecordV2::from_backup_json_v2(session)
                        .map_err(|_| NativeV2StoreError::MalformedRecoveredD2d)?;
                    let metadata = session_metadata_from_backup(session)
                        .ok_or(NativeV2StoreError::MalformedRecoveredD2d)?;
                    session_records.push(record);
                    session_metadata.push(metadata);
                }
                if epoch.key_epoch_id == target_epoch_id {
                    if rebuilt_material.is_some() {
                        return Err(NativeV2StoreError::MalformedRecoveredD2d);
                    }
                    rebuilt_material = Some(
                        existing_material
                            .with_recovered_account_identity(
                                epoch.ed25519_private_key(),
                                epoch.ml_dsa_65_private_key(),
                                &epoch.ed25519_public_key,
                                &epoch.ml_dsa_65_public_key,
                            )
                            .map_err(|_| NativeV2StoreError::MalformedRecoveredD2d)?,
                    );
                }
            }
            let rebuilt_material =
                rebuilt_material.ok_or(NativeV2StoreError::MalformedRecoveredD2d)?;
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
            state.device_material = Some(Arc::new(rebuilt_material));
            Ok(())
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
            state.pending_bootstrap = None;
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
            Ok(())
        }))
    }
}

impl FscpV2BootstrapVault for NativeV2Stores {
    type Error = NativeV2StoreError;

    fn get_pending_bootstrap(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingBootstrapV2>, Self::Error>> {
        ready(self.with_owner_checked(owner_norm, |state| {
            state
                .pending_bootstrap
                .as_ref()
                .map(Self::copy_pending_bootstrap)
                .transpose()
        }))
    }

    fn put_pending_bootstrap(
        &mut self,
        owner_norm: &str,
        pending: &FscpV2PendingBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_checked(owner_norm, |state| {
            if let Some(existing) = state.pending_bootstrap.as_ref()
                && (existing.new_key_epoch_id != pending.new_key_epoch_id
                    || existing.idempotency_key != pending.idempotency_key)
            {
                return Err(NativeV2StoreError::PendingBootstrapMismatch);
            }
            state.pending_bootstrap = Some(Self::copy_pending_bootstrap(pending)?);
            Ok(())
        }))
    }

    fn clear_pending_bootstrap(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_state(owner_norm, |state| {
            state.pending_bootstrap = None;
        }))
    }

    fn apply_bootstrap(
        &mut self,
        owner_norm: &str,
        applied: &FscpV2AppliedBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        ready(self.with_owner_checked(owner_norm, |state| {
            let pending = state
                .pending_bootstrap
                .as_ref()
                .ok_or(NativeV2StoreError::MissingPendingBootstrap)?;
            if pending.new_device != applied.new_device
                || pending.revision_pin != applied.revision_pin
                || pending.backup_watermark != applied.backup_watermark
            {
                return Err(NativeV2StoreError::PendingBootstrapMismatch);
            }
            let pending = state
                .pending_bootstrap
                .take()
                .ok_or(NativeV2StoreError::MissingPendingBootstrap)?;
            // One transaction: after `Ok` the store is a fresh v2 history whose primary epoch
            // is the persisted bootstrap, and no earlier local v2 memory survives it.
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
                .insert(pending.new_key_epoch_id, pending.epoch_material);
            state
                .devices
                .insert(applied.new_device.device_uuid, applied.new_device.clone());
            state.revision_pin = Some(applied.revision_pin);
            state.watermark = Some(applied.backup_watermark);
            Ok(())
        }))
    }
}

/// Fill `dst` from the platform entropy port.
///
/// [`flora_client::Rng`] yields 64-bit words while the kernel's `SecureRandom` asks for bytes;
/// `flora_client_fscp` adapts the same port the same word-at-a-time way (`resolve.rs`), so a
/// platform keeps one entropy source instead of a second generator.
fn fill_from_rng(rng: &mut impl Rng, dst: &mut [u8]) {
    for chunk in dst.chunks_mut(size_of::<u64>()) {
        let word = rng.next_u64().to_le_bytes();
        chunk.copy_from_slice(&word[..chunk.len()]);
    }
}

// ---------------------------------------------------------------------------
// Native directed-session facade (FCS2-5b)
// ---------------------------------------------------------------------------

/// One device identity as the §7.8 recipient policy sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeV2DeviceRef {
    /// Owning user.
    pub user_uuid: Uuid,
    /// Device id.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the device in its own epoch.
    pub device_key_id: Uuid,
}

/// PQXDH handshake block of one unacknowledged directed session (§6.1).
///
/// The two base64url fields are decoded with [`decode_base64url_strict_v2`]
/// before they reach the kernel: a non-canonical alphabet or a wrong X25519
/// length is refused as [`NativeV2SessionError::Malformed`], a malformed
/// ML-KEM-768 ciphertext as [`NativeV2SessionError::Crypto`].
#[derive(Clone)]
pub struct NativeV2Handshake {
    /// Recipient `deviceKeyId` the handshake is addressed to.
    pub recipient_device_key_id: Uuid,
    /// Recipient signed pre-key used by the PQXDH transcript.
    pub recipient_signed_pre_key_id: Uuid,
    /// Recipient one-time pre-key, or `None` for the signed-pre-key fallback.
    pub recipient_one_time_pre_key_id: Option<Uuid>,
    /// Initiator ephemeral X25519 public key (base64url, 32 bytes).
    pub ephemeral_public_key_base64_url: String,
    /// ML-KEM-768 ciphertext (base64url, 1088 bytes).
    pub ml_kem_ciphertext_base64_url: String,
}

impl NativeV2Handshake {
    /// Decode the wire fields into the kernel handshake block.
    fn to_kernel(&self) -> Result<HandshakeInputV2, NativeV2SessionError> {
        let ephemeral = decode_base64url_strict_v2(&self.ephemeral_public_key_base64_url)
            .map_err(|_| NativeV2SessionError::Malformed("ephemeralPublicKeyBase64Url"))?;
        let ephemeral_public_key = X25519PublicKey::from_slice(&ephemeral)
            .map_err(|_| NativeV2SessionError::Malformed("ephemeralPublicKeyBase64Url"))?;
        let raw_ciphertext = decode_base64url_strict_v2(&self.ml_kem_ciphertext_base64_url)
            .map_err(|_| NativeV2SessionError::Malformed("mlKemCiphertextBase64Url"))?;
        // The typed round trip is the length guard for the 1088-byte field.
        let ml_kem_ciphertext = MlKem768Ciphertext::from_bytes(&raw_ciphertext)?
            .as_bytes()
            .to_vec();
        Ok(HandshakeInputV2 {
            recipient_device_key_id: self.recipient_device_key_id,
            recipient_signed_pre_key_id: self.recipient_signed_pre_key_id,
            recipient_one_time_pre_key_id: self.recipient_one_time_pre_key_id,
            ephemeral_public_key,
            ml_kem_ciphertext,
        })
    }
}

impl core::fmt::Debug for NativeV2Handshake {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // Public identifiers only: the base64 blobs are long and carry no diagnostic value.
        f.debug_struct("NativeV2Handshake")
            .field("recipient_device_key_id", &self.recipient_device_key_id)
            .field(
                "recipient_signed_pre_key_id",
                &self.recipient_signed_pre_key_id,
            )
            .field(
                "recipient_one_time_pre_key_id",
                &self.recipient_one_time_pre_key_id,
            )
            .finish_non_exhaustive()
    }
}

/// One recipient of an outbound DM.
#[derive(Debug, Clone)]
pub struct NativeV2SendRecipient {
    /// Recipient user.
    pub user_uuid: Uuid,
    /// Recipient device.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the recipient device in its own epoch.
    pub recipient_device_key_id: Uuid,
    /// `sessionId` (base64url, 32 bytes) of the directed session to advance.
    pub session_id: String,
    /// Handshake of the first message of an unacknowledged session, else `None`.
    pub handshake: Option<NativeV2Handshake>,
}

/// Everything the native host hands over to send one DM over persisted sessions.
///
/// [`Debug`] redacts the message `plaintext` and the frank tag; both never reach a log.
pub struct NativeV2SendDmRequest {
    /// DM `conversationUuid`; the kernel re-derives and checks it.
    pub conversation_uuid: Uuid,
    /// Sender's primary epoch (`keyEpochId` of the envelope).
    pub key_epoch_id: Uuid,
    /// `messageUuid` the wire is signed with.
    pub message_uuid: Uuid,
    /// `messageKeyId`.
    pub message_key_id: Uuid,
    /// Sender user.
    pub sender_user_uuid: Uuid,
    /// Sender device that owns the sessions.
    pub sender_device_uuid: Uuid,
    /// `YYYY-MM-DDTHH:MM:SS.sssZ`.
    pub created_at: String,
    /// Compact plaintext JSON object (§6.2).
    pub plaintext: serde_json::Value,
    /// Recipient entries, one per directed session to advance.
    pub recipients: Vec<NativeV2SendRecipient>,
    /// Active-bundle copy; required exactly when a handshake is present.
    pub sender_device_key_bundle: Option<serde_json::Value>,
    /// Base64url frank tag or `None`.
    pub frank_tag_base64_url: Option<String>,
    /// Active devices of the sender in the envelope epoch.
    pub sender_devices: Vec<NativeV2DeviceRef>,
    /// Active devices of the receiver in their current primary epoch.
    pub receiver_devices: Vec<NativeV2DeviceRef>,
    /// Active sender devices outside the envelope epoch (must be empty).
    pub sender_other_epoch_devices: Vec<NativeV2DeviceRef>,
}

impl core::fmt::Debug for NativeV2SendDmRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NativeV2SendDmRequest")
            .field("conversation_uuid", &self.conversation_uuid)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("message_uuid", &self.message_uuid)
            .field("message_key_id", &self.message_key_id)
            .field("sender_user_uuid", &self.sender_user_uuid)
            .field("sender_device_uuid", &self.sender_device_uuid)
            .field("created_at", &self.created_at)
            .field("plaintext", &"<redacted>")
            .field("recipients", &self.recipients)
            .field(
                "sender_device_key_bundle",
                &self.sender_device_key_bundle.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "frank_tag_base64_url",
                &self.frank_tag_base64_url.as_ref().map(|_| "<redacted>"),
            )
            .field("sender_devices", &self.sender_devices)
            .field("receiver_devices", &self.receiver_devices)
            .field(
                "sender_other_epoch_devices",
                &self.sender_other_epoch_devices,
            )
            .finish()
    }
}

/// Registry status of the sender device (client mirror of the kernel vocabulary).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeV2SenderDeviceStatus {
    /// Trusted in its epoch.
    Active,
    /// Registered, awaiting approve.
    Pending,
    /// Revoked.
    Revoked,
    /// Not in the local registry snapshot.
    Unknown,
}

impl From<NativeV2SenderDeviceStatus> for SenderDeviceStatusV2 {
    fn from(status: NativeV2SenderDeviceStatus) -> Self {
        match status {
            NativeV2SenderDeviceStatus::Active => Self::Active,
            NativeV2SenderDeviceStatus::Pending => Self::Pending,
            NativeV2SenderDeviceStatus::Revoked => Self::Revoked,
            NativeV2SenderDeviceStatus::Unknown => Self::Unknown,
        }
    }
}

/// Everything the native host hands over to receive one DM.
///
/// [`Debug`] redacts the `fscp2:` wire.
pub struct NativeV2ReceiveDmRequest {
    /// Exact `fscp2:` wire received from the transport.
    pub wire: String,
    /// Expected sender user: the wire must name the same sender.
    pub sender_user_uuid: Uuid,
    /// Expected sender device: the wire must name the same device.
    pub sender_device_uuid: Uuid,
    /// Registry status of the sender device.
    pub sender_device_status: NativeV2SenderDeviceStatus,
    /// Whether the sender epoch is its current primary epoch.
    pub sender_epoch_current: bool,
    /// Whether the sender `bundleRevision` is stored or inside the retained window.
    pub sender_bundle_revision_retained: bool,
    /// Local acceptance time recorded on the stored replay result.
    pub received_at_unix_seconds: i64,
}

impl core::fmt::Debug for NativeV2ReceiveDmRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NativeV2ReceiveDmRequest")
            .field("wire", &"<redacted>")
            .field("sender_user_uuid", &self.sender_user_uuid)
            .field("sender_device_uuid", &self.sender_device_uuid)
            .field("sender_device_status", &self.sender_device_status)
            .field("sender_epoch_current", &self.sender_epoch_current)
            .field(
                "sender_bundle_revision_retained",
                &self.sender_bundle_revision_retained,
            )
            .field("received_at_unix_seconds", &self.received_at_unix_seconds)
            .finish()
    }
}

/// One checked inbound DM: the replay verdict plus the D54 sender-identity result.
///
/// [`NativeV2Stores::receive_dm_with_identity`] returns this;
/// [`NativeV2Stores::receive_dm`] returns only the outcome.
#[derive(Debug, Clone)]
pub struct NativeV2ReceiveDmV2 {
    /// The same outcome [`NativeV2Stores::receive_dm`] returns.
    pub outcome: FscpV2ReceiveOutcomeV2,
    /// D54 verdict when the fresh envelope carried `senderDeviceKeyBundle`; `None` for a
    /// bundle-less wire and for both terminal replay outcomes.
    pub identity: Option<IdentityBindingVerdictV2>,
    /// Account identity extracted from the verified sender bundle when the check ran; `None`
    /// for a bundle-less wire and for both terminal replay outcomes. A host caches this value
    /// as its anchor for the next receive.
    pub account_identity: Option<AccountIdentityPublicV2>,
}

/// Everything the native host hands over to answer one PQXDH handshake.
#[derive(Debug)]
pub struct NativeV2InboundSessionRequest<'a> {
    /// Sender user from the verified sender bundle.
    pub sender_user_uuid: Uuid,
    /// Sender device from the verified sender bundle.
    pub sender_device_uuid: Uuid,
    /// Sender key epoch (`initiatorKeyEpochId`).
    pub sender_key_epoch_id: Uuid,
    /// `identityDhPublicKey` of the verified sender bundle (base64url).
    pub sender_identity_dh_public_key_base64_url: &'a str,
    /// Handshake as received on the first `fscp2:` wire.
    pub handshake: &'a NativeV2Handshake,
    /// `handshake.sessionIdBase64Url` as received.
    pub received_session_id: &'a str,
    /// First `ratchetHeader.dhPublic` of the initiator (base64url).
    pub initiator_ratchet_dh_public_key_base64_url: &'a str,
}

/// The two public §3.2 device bundles of one stored material.
///
/// Both values are the signed `UserDeviceKey` objects the kernel verifiers accept: `pending`
/// carries the device signature only (enrollment), `active` adds the account identity binding
/// (approved state). Private key halves stay in [`FscpV2DeviceMaterialV2`].
pub struct NativeV2DeviceBundles {
    /// Pending §3.2 bundle: device signature, no `accountIdentity`.
    pub pending: serde_json::Value,
    /// Active §3.2 bundle: device signature plus `accountIdentity`.
    pub active: serde_json::Value,
}

/// Input of one §3.4 device approval.
///
/// The approving device is the store's own material: the host names its uuid and registry
/// status, the epoch and the new device's public signing halves. `ownerUserUuid` is not a field
/// because the store already binds the owner.
pub struct NativeV2SignDeviceApproval<'a> {
    /// `approvingDeviceUuid`; must be the stored material's device.
    pub approving_device_uuid: &'a str,
    /// `approvingDeviceStatus` (`active`/`pending`/`revoked`).
    pub approving_device_status: &'a str,
    /// `keyEpochId`; must be the stored material's epoch.
    pub key_epoch_id: &'a str,
    /// `newDeviceUuid` of the pending device.
    pub new_device_uuid: &'a str,
    /// `newDeviceKeyId` (UUIDv5 of user/device/epoch).
    pub new_device_key_id: &'a str,
    /// `newDeviceSigningEd25519PublicKeyBase64Url` (public half only).
    pub new_device_signing_ed25519_public_key_base64_url: &'a str,
    /// `newDeviceSigningMlDsa65PublicKeyBase64Url` (public half only).
    pub new_device_signing_ml_dsa65_public_key_base64_url: &'a str,
}

/// The two hybrid halves of one §3.4 device approval plus the approving device.
///
/// Private signing keys never leave the store: only the signatures and the public uuid cross
/// this boundary.
pub struct NativeV2DeviceApproval {
    /// Device whose stored signing keys produced both halves.
    pub approving_device_uuid: String,
    /// Ed25519 half over the exact §3.4 preimage (base64url, 64 bytes).
    pub approval_signature_base64_url: String,
    /// ML-DSA-65 half over the exact §3.4 preimage (base64url, 3309 bytes).
    pub approval_ml_dsa65_signature_base64_url: String,
}

/// One signed per-request device proof anchored to the stored active device material.
///
/// Private signing keys never leave the store: only the public device uuid, the signed
/// timestamp, the nonce and both signature halves cross this boundary.
pub struct NativeV2DeviceRequestProof {
    /// Device whose stored signing keys produced both halves.
    pub device_uuid: String,
    /// UTC Unix seconds covered by the proof.
    pub timestamp_unix_seconds: i64,
    /// Base64url (no padding) of the 16-byte nonce.
    pub nonce_base64_url: String,
    /// Ed25519 half over the exact proof preimage (base64url, 64 bytes).
    pub ed25519_signature_base64_url: String,
    /// ML-DSA-65 half over the exact proof preimage (base64url).
    pub ml_dsa65_signature_base64_url: String,
}

/// Failure of one native directed-session operation.
///
/// Every variant carries ids or the kernel's own typed failure; none can print
/// a private key half.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NativeV2SessionError {
    /// The store holds no v2 device material, so no session can be owned.
    #[error("native FCS-2 session: the store holds no device material")]
    MissingDeviceMaterial,
    /// Generating or importing the v2 device material failed.
    #[error(transparent)]
    DeviceMaterial(#[from] FscpV2DeviceMaterialError),
    /// The native store failed.
    #[error(transparent)]
    Store(#[from] NativeV2StoreError),
    /// The directed-session establishment was refused.
    #[error(transparent)]
    Session(#[from] FscpV2MaterialSessionError<NativeV2StoreError>),
    /// The directed-session send was refused.
    #[error(transparent)]
    Send(#[from] FscpV2SendError<NativeV2StoreError>),
    /// The directed-session receive was refused.
    #[error(transparent)]
    Receive(#[from] FscpV2ReceiveError<NativeV2StoreError>),
    /// The directed-session receive was refused because a fresh wire's sender bundle failed
    /// the §6.5 check: a D54 identity rebind or a rejected bundle. The wire is rejected before
    /// any session read or write, unwrap or replay record, so nothing is written.
    #[error(transparent)]
    SenderIdentityRebind(#[from] SenderBundleError),
    /// The outbound retry policy was refused (missing persisted send, policy or store error).
    #[error(transparent)]
    Outbound(#[from] FscpV2OutboundError<NativeV2StoreError>),
    /// The recipient active bundle does not verify.
    #[error(transparent)]
    Bundle(#[from] PqxdhError),
    /// A request field is not the base64url/UUID shape the kernel expects.
    #[error("native FCS-2 session: malformed `{0}`")]
    Malformed(&'static str),
    /// A crypto field is malformed (for example the ML-KEM-768 ciphertext length).
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
}

impl From<FscpV2CheckedReceiveError<NativeV2StoreError>> for NativeV2SessionError {
    fn from(error: FscpV2CheckedReceiveError<NativeV2StoreError>) -> Self {
        // The kernel enum is exhaustive: a future checked-receive variant fails the build here
        // instead of silently dropping the D54 verdict.
        match error {
            FscpV2CheckedReceiveError::Receive(error) => Self::Receive(error),
            FscpV2CheckedReceiveError::SenderBundle(error) => Self::SenderIdentityRebind(error),
        }
    }
}

/// One participant of a 1:1 conversation for the §9 safety number.
///
/// Only public account-identity halves are named: the caller keeps every private key in its own
/// vault, and the derivation never needs one.
#[derive(Debug, Clone, Copy)]
pub struct NativeV2SafetyIdentity<'a> {
    /// Account `userUuid`.
    pub user_uuid: &'a str,
    /// Epoch identity used in this conversation (each side may differ).
    pub key_epoch_id: &'a str,
    /// Account-identity Ed25519 public key (base64url, 32 bytes).
    pub ed25519_public_key_base64_url: &'a str,
    /// Account-identity ML-DSA-65 public key (base64url, 1952 bytes).
    pub ml_dsa65_public_key_base64_url: &'a str,
}

/// Why the native safety-number derivation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NativeV2SafetyNumberError {
    /// A field is not the UUID/base64url/key-length shape the §9 preimage expects.
    #[error("native FCS-2 safety number: malformed `{0}`")]
    Malformed(&'static str),
    /// The kernel refused the identity pair.
    #[error(transparent)]
    Kernel(#[from] SafetyNumberError),
}

/// Parse one public identity into the kernel's §9 view, naming the refused field.
fn safety_identity(
    identity: NativeV2SafetyIdentity<'_>,
    user_uuid_field: &'static str,
    key_epoch_id_field: &'static str,
    ed25519_field: &'static str,
    ml_dsa_field: &'static str,
) -> Result<SafetyNumberIdentityV2, NativeV2SafetyNumberError> {
    let user_uuid = Uuid::parse_str(identity.user_uuid)
        .map_err(|_| NativeV2SafetyNumberError::Malformed(user_uuid_field))?;
    let key_epoch_id = Uuid::parse_str(identity.key_epoch_id)
        .map_err(|_| NativeV2SafetyNumberError::Malformed(key_epoch_id_field))?;
    let ed25519_bytes = decode_base64url_strict_v2(identity.ed25519_public_key_base64_url)
        .map_err(|_| NativeV2SafetyNumberError::Malformed(ed25519_field))?;
    let ed25519_public_key: [u8; 32] = ed25519_bytes
        .as_slice()
        .try_into()
        .map_err(|_| NativeV2SafetyNumberError::Malformed(ed25519_field))?;
    let ml_dsa_65_public_key = decode_base64url_strict_v2(identity.ml_dsa65_public_key_base64_url)
        .map_err(|_| NativeV2SafetyNumberError::Malformed(ml_dsa_field))?;
    if ml_dsa_65_public_key.len() != FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES {
        return Err(NativeV2SafetyNumberError::Malformed(ml_dsa_field));
    }
    Ok(SafetyNumberIdentityV2 {
        user_uuid,
        key_epoch_id,
        ed25519_public_key,
        ml_dsa_65_public_key,
    })
}

/// Compute the §9 safety number of `first`/`second` as 128 lowercase hex characters.
///
/// The kernel orders both identities by their public keys, so the argument order is irrelevant;
/// only public identity halves enter. A malformed id or key is a typed rejection instead of a
/// panic.
///
/// # Errors
///
/// [`NativeV2SafetyNumberError::Malformed`] for a non-UUID id, non-base64url text or an
/// Ed25519/ML-DSA-65 key of the wrong length, and [`NativeV2SafetyNumberError::Kernel`] when the
/// kernel refuses the pair (for example identical signing keys).
pub fn safety_number_v2_hex(
    conversation_uuid: &str,
    first: NativeV2SafetyIdentity<'_>,
    second: NativeV2SafetyIdentity<'_>,
) -> Result<String, NativeV2SafetyNumberError> {
    let conversation_uuid = Uuid::parse_str(conversation_uuid)
        .map_err(|_| NativeV2SafetyNumberError::Malformed("conversationUuid"))?;
    let first = safety_identity(
        first,
        "first.userUuid",
        "first.keyEpochId",
        "first.ed25519PublicKeyBase64Url",
        "first.mlDsa65PublicKeyBase64Url",
    )?;
    let second = safety_identity(
        second,
        "second.userUuid",
        "second.keyEpochId",
        "second.ed25519PublicKeyBase64Url",
        "second.mlDsa65PublicKeyBase64Url",
    )?;
    let number = safety_number_v2(&conversation_uuid, &first, &second)?;
    Ok(number.as_str().to_owned())
}

/// Outcome of one transport attempt, as the host reports it (§7.16a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeV2SendAttemptOutcome {
    /// Stored and accepted.
    Acked,
    /// Network/timeout/deadline: the server may or may not have stored it.
    TransportFailure,
    /// `409 messaging.e2e.wire.recipients_incomplete`.
    RecipientsIncomplete,
    /// `409 messaging.e2e.wire.message_uuid_conflict`.
    MessageUuidConflict,
    /// Any other non-retryable rejection.
    Rejected,
}

impl From<NativeV2SendAttemptOutcome> for SendAttemptOutcomeV2 {
    fn from(outcome: NativeV2SendAttemptOutcome) -> Self {
        match outcome {
            NativeV2SendAttemptOutcome::Acked => Self::Acked,
            NativeV2SendAttemptOutcome::TransportFailure => Self::TransportFailure,
            NativeV2SendAttemptOutcome::RecipientsIncomplete => Self::RecipientsIncomplete,
            NativeV2SendAttemptOutcome::MessageUuidConflict => Self::MessageUuidConflict,
            NativeV2SendAttemptOutcome::Rejected => Self::Rejected,
        }
    }
}

/// What to do with the persisted wire after the attempt (§7.16a, D37/D42).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeV2SendRetryAction {
    /// Clear the stored wire; the send is done.
    ClearStored,
    /// Re-send the exact stored `fscp2:` bytes under the same `messageUuid`.
    RetryPersistedWire,
    /// Re-fetch devices and rebuild/sign under a fresh `messageUuid`.
    Rebuild,
    /// Stop retrying.
    Fail,
}

/// Kernel retry decision for one `message_uuid`.
///
/// `wire` is the exact stored `fscp2:` text and is present only for
/// [`NativeV2SendRetryAction::RetryPersistedWire`]; `new_message_uuid` only for `Rebuild`, `code`
/// only for `Fail`. The manual [`Debug`] redacts the wire so a log line never carries it.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeV2SendRetryDecision {
    /// Action to apply.
    pub action: NativeV2SendRetryAction,
    /// `messageUuid` the decision was made for.
    pub message_uuid: Uuid,
    /// Fresh `messageUuid` assigned by a rebuild.
    pub new_message_uuid: Option<Uuid>,
    /// Exact stored wire to re-upload unchanged on a same-`messageUuid` retry.
    pub wire: Option<String>,
    /// Stable failure code of a `Fail` decision.
    pub code: Option<&'static str>,
}

impl core::fmt::Debug for NativeV2SendRetryDecision {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NativeV2SendRetryDecision")
            .field("action", &self.action)
            .field("message_uuid", &self.message_uuid)
            .field("new_message_uuid", &self.new_message_uuid)
            .field("wire", &self.wire.as_ref().map(|_| "<redacted>"))
            .field("code", &self.code)
            .finish()
    }
}

/// Decode one base64url X25519 public key, naming the field in the refusal.
fn decode_public_key(
    field: &'static str,
    value: &str,
) -> Result<X25519PublicKey, NativeV2SessionError> {
    let bytes =
        decode_base64url_strict_v2(value).map_err(|_| NativeV2SessionError::Malformed(field))?;
    X25519PublicKey::from_slice(&bytes).map_err(|_| NativeV2SessionError::Malformed(field))
}

/// Map the kernel first-contact refusal onto the native session error.
fn map_first_contact_error(
    error: FscpV2FirstContactError<NativeV2StoreError>,
) -> NativeV2SessionError {
    match error {
        FscpV2FirstContactError::Envelope(error) => {
            NativeV2SessionError::Receive(FscpV2ReceiveError::Envelope(error))
        }
        FscpV2FirstContactError::Malformed(field) => NativeV2SessionError::Malformed(field),
        FscpV2FirstContactError::Material(error) => NativeV2SessionError::Session(error),
        // A future kernel variant is refused instead of being treated as a known answer.
        _ => NativeV2SessionError::Malformed("firstContact"),
    }
}

/// Narrow the owned device references to the kernel's policy snapshot type.
fn policy_devices(refs: &[NativeV2DeviceRef]) -> Vec<DeviceKeyRefV2> {
    refs.iter()
        .map(|device| DeviceKeyRefV2 {
            user_uuid: device.user_uuid,
            device_uuid: device.device_uuid,
            device_key_id: device.device_key_id,
        })
        .collect()
}

/// Fill the §3.3 envelope bundle from the stored material for a handshake-bearing send.
///
/// The host may pass `sender_device_key_bundle: None` because mobile has no bundle
/// getter. The envelope then carries this device's own envelope copy: an empty
/// `oneTimePreKeys` pool with both signatures recomputed by the material, so no
/// private half leaves the store. An explicit host bundle and a send without a
/// handshake stay untouched. A request that names another device or epoch than the
/// stored material fails closed before anything is built: such a bundle could not
/// bind to the envelope's `keyEpochId`.
fn resolve_sender_device_bundle(
    material: &FscpV2DeviceMaterialV2,
    request: &mut NativeV2SendDmRequest,
) -> Result<(), NativeV2SessionError> {
    let any_handshake = request
        .recipients
        .iter()
        .any(|recipient| recipient.handshake.is_some());
    if !any_handshake || request.sender_device_key_bundle.is_some() {
        return Ok(());
    }
    if material.device_uuid() != request.sender_device_uuid {
        return Err(NativeV2SessionError::Malformed("senderDeviceUuid"));
    }
    if material.key_epoch_id() != request.key_epoch_id {
        return Err(NativeV2SessionError::Malformed("keyEpochId"));
    }
    request.sender_device_key_bundle = Some(material.envelope_device_bundle()?);
    Ok(())
}

/// DM peer of the request.
///
/// A DM has one receiver user; the policy needs it to re-derive
/// `conversationUuid`. It comes from the receiver device snapshot, falling back
/// to the recipient entries when the host published no receiver devices.
fn receiver_user_uuid(request: &NativeV2SendDmRequest) -> Result<Uuid, NativeV2SessionError> {
    let candidate = request
        .receiver_devices
        .first()
        .map(|device| device.user_uuid)
        .or_else(|| {
            request
                .recipients
                .first()
                .map(|recipient| recipient.user_uuid)
        })
        .ok_or(NativeV2SessionError::Malformed("receiver_devices"))?;
    if request
        .receiver_devices
        .iter()
        .any(|device| device.user_uuid != candidate)
    {
        return Err(NativeV2SessionError::Malformed("receiver_devices"));
    }
    Ok(candidate)
}

impl NativeV2Stores {
    /// Return the two public §3.2 device bundles of the stored material.
    ///
    /// The material assembles and verifies both objects itself; this method only reads them, so
    /// no private half or ratchet state is copied out of the store.
    ///
    /// # Errors
    ///
    /// [`NativeV2SessionError::MissingDeviceMaterial`] when the store holds no material,
    /// [`NativeV2SessionError::DeviceMaterial`] when signing or a bundle verifier fails, and
    /// [`NativeV2SessionError::Store`] when the store lock is poisoned.
    pub fn device_bundles(&self) -> Result<NativeV2DeviceBundles, NativeV2SessionError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2SessionError::MissingDeviceMaterial)?;
        Ok(NativeV2DeviceBundles {
            pending: material.pending_device_bundle()?,
            active: material.active_device_bundle()?,
        })
    }

    /// Serialize the whole store into the versioned persisted document.
    ///
    /// The document embeds the store's normalized owner, so [`Self::from_persisted_json`] binds it
    /// to that owner even when the store holds no device material. The document is plaintext for
    /// the mobile host's sealed-storage adapter: the host seals it with an OS-keystore key before
    /// it reaches durable storage and never sends it across the JS bridge. Process-local sender
    /// identity anchors are excluded by design.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::Poisoned`] when the store lock is poisoned and
    /// [`NativeV2StoreError::PersistedSerialization`] when a record cannot be encoded.
    pub fn export_persisted_json(&self) -> Result<Zeroizing<String>, NativeV2StoreError> {
        let state = self.lock()?;
        persist::encode_state(&state, &self.owner_norm)
    }

    /// Rebuild a store from a persisted document written by [`Self::export_persisted_json`].
    ///
    /// Fail-closed: an unknown version, unknown field, malformed secret, duplicate key, foreign
    /// owner or out-of-order vault entry is refused without returning a store.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::EmptyOwner`] when the owner normalizes to an empty string,
    /// [`NativeV2StoreError::ForeignOwner`] when the document belongs to another owner,
    /// [`NativeV2StoreError::PersistedVersionUnsupported`] for an unreadable version and
    /// [`NativeV2StoreError::PersistedCorrupt`] for every malformed document.
    pub fn from_persisted_json(
        owner_user_uuid: &str,
        plaintext: &[u8],
    ) -> Result<Self, NativeV2StoreError> {
        let owner_norm = normalize_owner(owner_user_uuid);
        if owner_norm.is_empty() {
            return Err(NativeV2StoreError::EmptyOwner);
        }
        let state = persist::decode_state(plaintext, &owner_norm)?;
        Ok(Self {
            owner_norm,
            state: Mutex::new(state),
        })
    }

    /// Sign one §3.4 device approval with the stored device signing keys.
    ///
    /// The approving device is this store's material, so `approvingDeviceUuid` and `keyEpochId`
    /// must name it; the kernel then enforces `active` status, same-epoch, no self-approval, the
    /// `newDeviceKeyId` UUIDv5 derivation and both target public key shapes before signing the
    /// exact §3.4 preimage. Only the two signature halves and the approving uuid leave the
    /// store; private keys never do.
    ///
    /// # Errors
    ///
    /// [`NativeV2SessionError::MissingDeviceMaterial`] when the store holds no material,
    /// [`NativeV2SessionError::Malformed`] for a non-UUID id, a uuid/epoch that is not the stored
    /// material's, an unknown status literal, or any kernel approve rejection (wrong status,
    /// self-approval, key-id derivation, key shape), and [`NativeV2SessionError::Store`] when the
    /// store lock is poisoned.
    pub fn sign_device_approval(
        &self,
        input: NativeV2SignDeviceApproval<'_>,
    ) -> Result<NativeV2DeviceApproval, NativeV2SessionError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2SessionError::MissingDeviceMaterial)?;
        let approving_device_uuid = Uuid::parse_str(input.approving_device_uuid)
            .map_err(|_| NativeV2SessionError::Malformed("approvingDeviceUuid"))?;
        let key_epoch_id = Uuid::parse_str(input.key_epoch_id)
            .map_err(|_| NativeV2SessionError::Malformed("keyEpochId"))?;
        let new_device_uuid = Uuid::parse_str(input.new_device_uuid)
            .map_err(|_| NativeV2SessionError::Malformed("newDeviceUuid"))?;
        let new_device_key_id = Uuid::parse_str(input.new_device_key_id)
            .map_err(|_| NativeV2SessionError::Malformed("newDeviceKeyId"))?;
        if approving_device_uuid != material.device_uuid() {
            return Err(NativeV2SessionError::Malformed("approvingDeviceUuid"));
        }
        if key_epoch_id != material.key_epoch_id() {
            return Err(NativeV2SessionError::Malformed("keyEpochId"));
        }
        let status = DeviceApproveApproverStatusV2::parse(input.approving_device_status)
            .ok_or(NativeV2SessionError::Malformed("approvingDeviceStatus"))?;
        let new_device = DeviceApproveTargetV2 {
            device_uuid: new_device_uuid,
            device_key_id: new_device_key_id,
            signing_ed25519_public_key_base64_url: input
                .new_device_signing_ed25519_public_key_base64_url
                .to_owned(),
            signing_ml_dsa_65_public_key_base64_url: input
                .new_device_signing_ml_dsa65_public_key_base64_url
                .to_owned(),
        };
        let approving_device = DeviceApproveApproverV2 {
            device_uuid: approving_device_uuid,
            key_epoch_id,
            status,
        };
        let record = build_device_approve_v2(
            &DeviceApproveInputV2 {
                user_uuid: material.user_uuid(),
                key_epoch_id,
                new_device: &new_device,
                approving_device: &approving_device,
            },
            material.as_ref(),
        )
        .map_err(|_| NativeV2SessionError::Malformed("deviceApprove"))?;
        Ok(NativeV2DeviceApproval {
            approving_device_uuid: record.payload.approving_device_uuid.to_string(),
            approval_signature_base64_url: record.signature.ed25519_base64_url,
            approval_ml_dsa65_signature_base64_url: record.signature.ml_dsa65_base64_url,
        })
    }

    /// Sign one canonical per-request device proof with the stored device signing keys.
    ///
    /// The proof binds the uppercase HTTP `method`, the exact `pathAndQuery`, the UTC
    /// `timestamp_unix_seconds` and a fresh 16-byte nonce drawn from the OS source. Only
    /// the device uuid, the nonce and both signature halves leave the store; private keys
    /// never do.
    ///
    /// # Errors
    ///
    /// [`NativeV2SessionError::MissingDeviceMaterial`] when the store holds no material,
    /// and [`NativeV2SessionError::Malformed`] when a proof field is out of contract or
    /// the OS entropy source refuses the nonce.
    pub fn sign_device_request_proof(
        &self,
        method: &str,
        path_and_query: &str,
        timestamp_unix_seconds: i64,
    ) -> Result<NativeV2DeviceRequestProof, NativeV2SessionError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2SessionError::MissingDeviceMaterial)?;
        let mut nonce = [0_u8; flora_client_fscp::v2::DEVICE_REQUEST_PROOF_NONCE_BYTES_V2];
        getrandom::fill(&mut nonce).map_err(|_| NativeV2SessionError::Malformed("nonce"))?;
        let halves = material
            .sign_device_request_proof(method, path_and_query, timestamp_unix_seconds, &nonce)
            .map_err(|_| NativeV2SessionError::Malformed("deviceRequestProof"))?;
        Ok(NativeV2DeviceRequestProof {
            device_uuid: material.device_uuid().to_string(),
            timestamp_unix_seconds,
            nonce_base64_url: encode_base64url_v2(&nonce),
            ed25519_signature_base64_url: halves.ed25519_base64_url,
            ml_dsa65_signature_base64_url: halves.ml_dsa65_base64_url,
        })
    }

    /// Open and atomically apply one verified FCS-2 D2D recovery envelope.
    ///
    /// Requires the store's own device material: its user/device/deviceKeyId
    /// build the kernel expectation, and its unwrap keys open the envelope
    /// without exposing a private half. The envelope is checked against the
    /// caller's `source_device_uuid`, `recovery_request_id` and TTL before any
    /// crypto, then opened with the verified `source_bundle`; the whole epoch
    /// set is applied under one lock only after every epoch, rebuilt device
    /// material and session record validates. The returned summary carries the
    /// recovery request id and epoch count only.
    ///
    /// # Errors
    ///
    /// [`NativeV2D2dError::MissingDeviceMaterial`] when the store holds no
    /// material, [`NativeV2D2dError::D2d`] for the TTL, envelope, source
    /// signature or target-id refusal, and [`NativeV2D2dError::Store`] for a
    /// poisoned lock, foreign owner or malformed recovered epoch/session.
    #[allow(clippy::too_many_arguments)]
    pub async fn apply_d2d_envelope(
        &mut self,
        recovery_request_id: Uuid,
        source_device_uuid: Uuid,
        expires_at_unix_seconds: i64,
        now_unix_seconds: i64,
        envelope: &serde_json::Value,
        source_bundle: &serde_json::Value,
    ) -> Result<NativeV2D2dApplySummary, NativeV2D2dError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2D2dError::MissingDeviceMaterial)?;
        let expectation = D2dTargetExpectationV2 {
            user_uuid: material.user_uuid(),
            device_uuid: material.device_uuid(),
            device_key_id: material.device_key_id(),
            recovery_request_id,
            source_device_uuid,
            expires_at_unix_seconds,
            now_unix_seconds,
        };
        let opened = open_d2d_recovery_for_device_v2(
            envelope,
            &expectation,
            source_bundle,
            material.as_ref(),
        )?;
        let recovery_request_id = opened.recovery_request_id();
        let epochs_applied = opened.epochs().len();
        let owner = self.owner_norm().to_owned();
        let epochs = opened.into_epochs();
        <Self as FscpV2D2dRecoveryVault>::apply_recovered_epochs(self, &owner, &epochs).await?;
        Ok(NativeV2D2dApplySummary {
            recovery_request_id,
            epochs_applied,
        })
    }

    /// Build and sign one §10.4 D2D recovery envelope from this store's material and epoch.
    ///
    /// The source material must belong to the request's user and epoch; the target is resolved
    /// and verified from the request's public fields before any seal. The applied epoch material
    /// of the same epoch and the §10.1 `conversationSessions` of every live directed session
    /// annotated with its DM binding metadata are wrapped; salt (32 B) and nonce (24 B) come from
    /// the fail-closed OS source. Only the public sealed envelope leaves this method.
    ///
    /// # Errors
    ///
    /// [`NativeV2D2dError::MissingDeviceMaterial`] when the store holds no material,
    /// [`NativeV2D2dError::SourceMaterial`] when it belongs to another user/epoch,
    /// [`NativeV2D2dError::MissingEpochMaterial`] when the applied epoch material is absent,
    /// [`NativeV2D2dError::MalformedSession`] when a stored session cannot be exported,
    /// [`NativeV2D2dError::D2d`] for a refused target, confirmation mismatch or seal failure,
    /// and the prepare/approve errors for an invalid target or approve record.
    pub async fn send_d2d_recovery(
        &mut self,
        request: &NativeV2D2dSendRequest,
    ) -> Result<NativeV2D2dRecoveryEnvelope, NativeV2D2dError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2D2dError::MissingDeviceMaterial)?;
        if material.user_uuid() != request.target.user_uuid {
            return Err(NativeV2D2dError::SourceMaterial("user"));
        }
        if material.key_epoch_id() != request.target.key_epoch_id {
            return Err(NativeV2D2dError::SourceMaterial("epoch"));
        }
        let target = resolve_native_d2d_target(&request.target).await?;
        let key_epoch_id = request.target.key_epoch_id;
        let state = self.lock()?;
        let epoch_material = state
            .applied_epochs
            .get(&key_epoch_id)
            .ok_or(NativeV2D2dError::MissingEpochMaterial)?;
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
                .map_err(|_| NativeV2D2dError::MalformedSession)?;
            let entry = BackupSessionEntryV2 {
                own_device_uuid: record.own_device_uuid,
                conversation_uuid: metadata.conversation_uuid,
                peer_user_uuid: metadata.peer_user_uuid,
                peer_device_uuid: metadata.peer_device_uuid,
                session: &session,
            }
            .to_json_v2()
            .map_err(|_| NativeV2D2dError::MalformedSession)?;
            conversation_sessions.push(entry);
        }
        let identity = BackupAccountIdentityKeysV2 {
            ed25519_private_key: epoch_material.ed25519_private_key(),
            ml_dsa65_private_key: epoch_material.ml_dsa_65_private_key(),
            ed25519_public_key: &epoch_material.ed25519_public_key,
            ml_dsa65_public_key: &epoch_material.ml_dsa_65_public_key,
        };
        let epochs = [D2dEpochInputV2 {
            key_epoch_id,
            root_key: &epoch_material.root_key,
            identity,
            conversation_sessions: &conversation_sessions,
        }];
        let mut rng = NativeV2SecureRandom(NativeCryptoRng);
        let mut salt = [0_u8; 32];
        let mut nonce = [0_u8; 24];
        {
            use flora_client_fscp::v2::SecureRandom;
            rng.fill_bytes(&mut salt)
                .map_err(|_| NativeV2D2dError::Entropy)?;
            rng.fill_bytes(&mut nonce)
                .map_err(|_| NativeV2D2dError::Entropy)?;
        }
        let seal = D2dSealParamsV2 { salt, nonce };
        let confirmation = D2dUserConfirmationV2::confirmed(request.confirmation_hex.clone());
        let input = D2dBuildInputV2 {
            recovery_request_id: request.recovery_request_id,
            user_uuid: request.target.user_uuid,
            source_device_uuid: material.device_uuid(),
            target: &target,
            confirmation: Some(&confirmation),
            epochs: &epochs,
            seal: &seal,
        };
        let built = build_d2d_recovery_v2(&input, material.as_ref(), &mut rng)
            .map_err(NativeV2D2dError::D2d)?;
        let envelope = built.into_envelope();
        if !envelope.is_object() {
            return Err(NativeV2D2dError::Invalid("D2D envelope is not an object"));
        }
        Ok(NativeV2D2dRecoveryEnvelope {
            recovery_request_id: request.recovery_request_id,
            envelope,
        })
    }

    /// Establish the initiator side of a directed session against `recipient_bundle`.
    ///
    /// The bundle is re-verified with the single kernel verifier
    /// ([`ActiveDeviceBundleV2::verify`]); a rejected bundle writes nothing. The
    /// PQXDH secret halves stay inside the stored material — this method only
    /// passes the store, the owner and the verified public side — and the kernel
    /// persists the derived session under `sessionId`. A repeated call draws a
    /// fresh ephemeral, so it derives and stores a *new* session instead of
    /// resetting the previous ratchet.
    ///
    /// # Errors
    ///
    /// [`NativeV2SessionError::MissingDeviceMaterial`] when the store holds no
    /// material, [`NativeV2SessionError::Bundle`] when the bundle does not
    /// verify, and [`NativeV2SessionError::Session`] wrapping the kernel
    /// establishment failure (owner, PQXDH, CSPRNG, already-stored `sessionId`
    /// or store error).
    pub async fn establish_outbound_session(
        &mut self,
        recipient_bundle: &serde_json::Value,
        recipient_one_time_pre_key_id: Option<&str>,
    ) -> Result<FscpV2EstablishedOutboundSessionV2, NativeV2SessionError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2SessionError::MissingDeviceMaterial)?;
        let recipient = ActiveDeviceBundleV2::verify(recipient_bundle)?;
        let owner = self.owner_norm().to_owned();
        let mut rng = NativeCryptoRng;
        let mut random = |dst: &mut [u8]| {
            fill_from_rng(&mut rng, dst);
            Ok(())
        };
        let established = material
            .establish_outbound_session(
                self,
                &mut random,
                &owner,
                &recipient,
                recipient_one_time_pre_key_id,
            )
            .await?;
        self.set_session_metadata(
            &established.session_id,
            conversation_uuid_dm_v2(&material.user_uuid(), &recipient.user_uuid()),
            recipient.user_uuid(),
            recipient.device_uuid(),
        )?;
        Ok(established)
    }

    /// Answer one PQXDH handshake and persist the responder side.
    ///
    /// The handshake ids travel as received; the kernel compares them with this
    /// device's own pre-keys and the recomputed `sessionId`, and refuses a
    /// mismatch before anything is written. A redelivered handshake is refused
    /// as `SessionAlreadyExists` so an advanced ratchet is never reset.
    ///
    /// # Errors
    ///
    /// [`NativeV2SessionError::MissingDeviceMaterial`] when the store holds no
    /// material, [`NativeV2SessionError::Malformed`] / `Crypto` for a bad
    /// base64url or ciphertext field, and [`NativeV2SessionError::Session`]
    /// wrapping the kernel establishment failure.
    pub async fn establish_inbound_session(
        &mut self,
        request: NativeV2InboundSessionRequest<'_>,
    ) -> Result<FscpV2EstablishedInboundSessionV2, NativeV2SessionError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2SessionError::MissingDeviceMaterial)?;
        let handshake = request.handshake.to_kernel()?;
        let sender_identity_dh_public_key = decode_public_key(
            "sender_identity_dh_public_key_base64_url",
            request.sender_identity_dh_public_key_base64_url,
        )?;
        let initiator_ratchet_dh_public_key = decode_public_key(
            "initiator_ratchet_dh_public_key_base64_url",
            request.initiator_ratchet_dh_public_key_base64_url,
        )?;
        let owner = self.owner_norm().to_owned();
        let established = material
            .establish_inbound_session(
                self,
                &owner,
                request.sender_user_uuid,
                request.sender_device_uuid,
                request.sender_key_epoch_id,
                sender_identity_dh_public_key,
                &handshake,
                request.received_session_id,
                initiator_ratchet_dh_public_key,
            )
            .await?;
        self.set_session_metadata(
            &established.session_id,
            conversation_uuid_dm_v2(&material.user_uuid(), &request.sender_user_uuid),
            request.sender_user_uuid,
            request.sender_device_uuid,
        )?;
        Ok(established)
    }

    /// Advance every recipient session, then build, sign and persist one DM.
    ///
    /// Signing uses the stored material through [`EnvelopeSignerV2`], so the
    /// device signing key never leaves the store. A handshake-bearing send with no
    /// host-supplied `senderDeviceKeyBundle` gets the §3.3 envelope copy resolved
    /// from the stored material (mobile has no bundle getter, unlike
    /// `FscpV2Facade::deviceBundle` on the web); a request that names another
    /// device or epoch than the stored material fails closed before anything is
    /// built. An explicit host bundle and a send without a handshake are forwarded
    /// unchanged. The kernel owns the ratchet advance, the envelope, the recipient
    /// policy and the exact-wire outbox write; this method only translates the
    /// owned request into its input.
    ///
    /// # Errors
    ///
    /// [`NativeV2SessionError::MissingDeviceMaterial`] when the store holds no
    /// material, [`NativeV2SessionError::Malformed`] / `Crypto` for a bad
    /// handshake field or a sender device/epoch that differs from the stored
    /// material, [`NativeV2SessionError::Store`] when the material lookup fails,
    /// and [`NativeV2SessionError::Send`] wrapping every kernel send refusal
    /// (missing session, epoch mismatch, ratchet, envelope, outbox).
    pub async fn send_dm(
        &mut self,
        mut request: NativeV2SendDmRequest,
    ) -> Result<FscpV2SentDmV2, NativeV2SessionError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2SessionError::MissingDeviceMaterial)?;
        resolve_sender_device_bundle(material.as_ref(), &mut request)?;
        let owner = self.owner_norm().to_owned();

        let mut recipients = Vec::with_capacity(request.recipients.len());
        for recipient in &request.recipients {
            let handshake = recipient
                .handshake
                .as_ref()
                .map(NativeV2Handshake::to_kernel)
                .transpose()?;
            recipients.push(FscpV2SendRecipientV2 {
                user_uuid: recipient.user_uuid,
                device_uuid: recipient.device_uuid,
                recipient_device_key_id: recipient.recipient_device_key_id,
                session_id: recipient.session_id.clone(),
                handshake,
            });
        }

        let sender_devices = policy_devices(&request.sender_devices);
        let receiver_devices = policy_devices(&request.receiver_devices);
        let sender_other_epoch_devices = policy_devices(&request.sender_other_epoch_devices);
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid: request.sender_user_uuid,
            sender_device_uuid: request.sender_device_uuid,
            receiver_user_uuid: receiver_user_uuid(&request)?,
            sender_devices: &sender_devices,
            receiver_devices: &receiver_devices,
            sender_other_epoch_devices: &sender_other_epoch_devices,
        };

        let input = FscpV2SendDmInputV2 {
            conversation_uuid: request.conversation_uuid,
            key_epoch_id: request.key_epoch_id,
            message_uuid: request.message_uuid,
            message_key_id: request.message_key_id,
            sender_user_uuid: request.sender_user_uuid,
            sender_device_uuid: request.sender_device_uuid,
            created_at: request.created_at.as_str(),
            plaintext: &request.plaintext,
            recipients: &recipients,
            sender_device_key_bundle: request.sender_device_key_bundle.as_ref(),
            frank_tag_base64_url: request.frank_tag_base64_url.as_deref(),
        };

        let mut rng = NativeCryptoRng;
        let mut random = |dst: &mut [u8]| {
            fill_from_rng(&mut rng, dst);
            Ok(())
        };
        let sent = send_dm_v2(
            self,
            material.as_ref(),
            &mut random,
            &owner,
            &input,
            &policy,
        )
        .await?;
        for recipient in &request.recipients {
            self.set_session_metadata(
                &recipient.session_id,
                request.conversation_uuid,
                recipient.user_uuid,
                recipient.device_uuid,
            )?;
        }
        Ok(sent)
    }

    /// A disposable copy of the receive-relevant state for a non-persisting preview.
    ///
    /// [`NativeV2Stores::receive_dm_preview`] runs the exact checked-receive logic against this
    /// copy and drops it, so a chat-list preview reports the same verdict and plaintext as a real
    /// receive while the base store keeps its replay rows, sessions and D54 anchors. Only the
    /// state a checked receive reads is copied: stored inbound results, consumed ratchet
    /// positions, device records, directed sessions, the shared device material and the sender
    /// anchors. The epoch vault (outbox, sealed identities, backup pin/watermark, pending
    /// rotation/bootstrap and applied epochs) is not read on the receive path and stays empty in
    /// the copy.
    ///
    /// # Errors
    ///
    /// [`NativeV2StoreError::Poisoned`] when another thread panicked while holding the lock.
    pub fn preview_clone(&self) -> Result<NativeV2Stores, NativeV2StoreError> {
        let state = self.lock()?;
        Ok(Self {
            owner_norm: self.owner_norm.clone(),
            state: Mutex::new(NativeV2State {
                stored_inbound: state.stored_inbound.clone(),
                ratchet_positions: state.ratchet_positions.clone(),
                devices: state.devices.clone(),
                sessions: state.sessions.clone(),
                session_metadata: state.session_metadata.clone(),
                device_material: state.device_material.clone(),
                identity_anchors: state.identity_anchors.clone(),
                // The epoch vault is never read on the receive path; the copy starts empty.
                ..NativeV2State::default()
            }),
        })
    }

    /// Gate, verify, decrypt and record one inbound DM against a discarded store copy.
    ///
    /// Same checks and result as [`NativeV2Stores::receive_dm`], including the first-contact
    /// handshake answer and the D54 verdict, but every write lands in a
    /// [`preview_clone`](NativeV2Stores::preview_clone) that is dropped when this returns. The
    /// base store keeps its replay records, sessions and anchors, so a later real receive of the
    /// same wire still opens it (`firstContact`/`bound`) instead of reporting `Stored`.
    ///
    /// # Errors
    ///
    /// The same errors as [`NativeV2Stores::receive_dm`]; the base store is unchanged on every
    /// path, including a refused wire.
    pub async fn receive_dm_preview(
        &mut self,
        request: NativeV2ReceiveDmRequest,
    ) -> Result<NativeV2ReceiveDmV2, NativeV2SessionError> {
        let mut preview = self.preview_clone()?;
        preview.receive_dm_with_identity(request).await
    }

    /// Gate, verify, decrypt and record one inbound DM.
    ///
    /// This device's recipient view is built from the stored material ids, so
    /// the recipient entry is located without the host naming its own key. The
    /// kernel owns the replay gate, verification, the D54 sender-identity check,
    /// unwrap and both persistence writes. A wire announcing a session this
    /// device does not hold yet is a first contact: its PQXDH handshake is
    /// answered from the verified envelope, then the same wire is opened. A
    /// fresh open whose sender bundle carries an account identity records it as
    /// the anchor for `(senderUserUuid, keyEpochId)`; replays and duplicates
    /// carry no identity and write nothing.
    ///
    /// # Errors
    ///
    /// [`NativeV2SessionError::MissingDeviceMaterial`] when the store holds no
    /// material, [`NativeV2SessionError::Store`] when the material lookup fails,
    /// [`NativeV2SessionError::SenderIdentityRebind`] when a fresh wire's sender
    /// bundle fails the §6.5 check (a D54 rebind; nothing is written), and
    /// [`NativeV2SessionError::Receive`] wrapping every kernel receive
    /// refusal (sender-pin mismatch, replay conflict, rejected sender,
    /// envelope). A first-contact
    /// answer failure maps as [`NativeV2SessionError::Receive`] for an envelope
    /// refusal, [`NativeV2SessionError::Malformed`] for a bad handshake field and
    /// [`NativeV2SessionError::Session`] for a refused establishment.
    pub async fn receive_dm(
        &mut self,
        request: NativeV2ReceiveDmRequest,
    ) -> Result<FscpV2ReceiveOutcomeV2, NativeV2SessionError> {
        Ok(self.receive_dm_with_identity(request).await?.outcome)
    }

    /// Gate, verify, decrypt and record one inbound DM, returning the D54 verdict too.
    ///
    /// Same checks and writes as [`NativeV2Stores::receive_dm`]: the device recipient view is
    /// built from the stored material ids, the kernel owns the replay gate, verification, the
    /// D54 sender-identity check, unwrap and both persistence writes, a first contact is
    /// answered from the verified envelope, and a fresh open whose sender bundle carries an
    /// account identity records it as the anchor for `(senderUserUuid, keyEpochId)`; replays
    /// and duplicates carry no identity and write nothing. The returned
    /// [`NativeV2ReceiveDmV2`] adds the §6.5 verdict and the verified account identity of a
    /// fresh envelope that carried `senderDeviceKeyBundle`.
    ///
    /// # Errors
    ///
    /// The same errors as [`NativeV2Stores::receive_dm`], including
    /// [`NativeV2SessionError::SenderIdentityRebind`] when a fresh wire's sender bundle fails
    /// the §6.5 check (a D54 rebind; nothing is written).
    pub async fn receive_dm_with_identity(
        &mut self,
        request: NativeV2ReceiveDmRequest,
    ) -> Result<NativeV2ReceiveDmV2, NativeV2SessionError> {
        let material = self
            .device_material()?
            .ok_or(NativeV2SessionError::MissingDeviceMaterial)?;
        let owner = self.owner_norm().to_owned();
        let sender_user_uuid = request.sender_user_uuid;
        let sender_device_uuid = request.sender_device_uuid;
        let sessions_before = self.session_ids()?;
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: material.user_uuid(),
            device_uuid: material.device_uuid(),
            device_key_id: material.device_key_id(),
        };
        let sender = SenderInboundStateV2 {
            status: request.sender_device_status.into(),
            epoch_current: request.sender_epoch_current,
            bundle_revision_retained: request.sender_bundle_revision_retained,
        };
        let input = FscpV2ReceiveDmInputV2 {
            wire: &request.wire,
            owner_user_uuid: &owner,
            own: &own,
            sender: &sender,
            expected_sender: Some(ExpectedInboundSenderV2 {
                user_uuid: sender_user_uuid,
                device_uuid: sender_device_uuid,
            }),
            received_at_unix_seconds: request.received_at_unix_seconds,
        };
        // The checked receive borrows the store mutably, so the D54 anchors are raised into a
        // read-only snapshot first; it never includes this receive's own record.
        let anchors = self.identity_anchors_snapshot();

        let mut rng = NativeCryptoRng;
        let mut random = |dst: &mut [u8]| {
            fill_from_rng(&mut rng, dst);
            Ok(())
        };
        let checked = match receive_dm_checked_v2(self, &input, &anchors, &mut random).await {
            Ok(checked) => checked,
            // First contact: the wire announces a PQXDH handshake this device has not answered
            // yet. The kernel answers it from the verified envelope, then the same wire is opened.
            Err(FscpV2CheckedReceiveError::Receive(FscpV2ReceiveError::MissingSession {
                session_id,
            })) => {
                answer_inbound_handshake_v2(
                    &material,
                    self,
                    &owner,
                    &request.wire,
                    &own,
                    &session_id,
                )
                .await
                .map_err(map_first_contact_error)?;
                receive_dm_checked_v2(self, &input, &anchors, &mut random).await?
            }
            Err(error) => return Err(error.into()),
        };
        // D54: the verified bundle's account identity becomes the anchor for the next receive
        // from this sender epoch. Replays and duplicates carry no identity and write nothing.
        if let Some(identity) = checked.account_identity.as_ref()
            && let FscpV2ReceiveOutcomeV2::Opened(opened) = &checked.outcome
        {
            self.record_sender_identity(
                opened.opened.envelope.sender_user_uuid,
                opened.opened.envelope.key_epoch_id,
                identity.clone(),
            );
        }
        let sessions_after = self.session_ids()?;
        let conversation_uuid = conversation_uuid_dm_v2(&material.user_uuid(), &sender_user_uuid);
        for session_id in sessions_after.difference(&sessions_before) {
            self.set_session_metadata(
                session_id,
                conversation_uuid,
                sender_user_uuid,
                sender_device_uuid,
            )?;
        }
        Ok(NativeV2ReceiveDmV2 {
            outcome: checked.outcome,
            identity: checked.identity,
            account_identity: checked.account_identity,
        })
    }

    /// Decide the retry for one persisted outbound wire (§7.16a, D37/D42).
    ///
    /// The kernel owns the policy: a transport failure re-sends the stored bytes under the same
    /// `messageUuid` without re-signing, an ack clears the record, an incomplete recipient set
    /// demands a rebuild under `regenerated_message_uuid`, and a rejection stops with a stable
    /// code. This method only projects the kernel action; the exact wire leaves the store only for
    /// [`NativeV2SendRetryAction::RetryPersistedWire`].
    ///
    /// # Errors
    ///
    /// [`NativeV2SessionError::Outbound`] wrapping [`FscpV2OutboundError::MissingPersistedSend`]
    /// when `message_uuid` has no stored wire (never built or already cleared),
    /// [`FscpV2OutboundError::Policy`] for a rebuild that reuses the stored `messageUuid` or an
    /// acknowledged record, and [`FscpV2OutboundError::Storage`] when the outbox fails.
    /// A future kernel action is refused as [`NativeV2SessionError::Malformed`].
    pub async fn retry_pending_send(
        &mut self,
        message_uuid: Uuid,
        outcome: NativeV2SendAttemptOutcome,
        regenerated_message_uuid: Uuid,
    ) -> Result<NativeV2SendRetryDecision, NativeV2SessionError> {
        let retry = retry_outbound_send_v2(
            self,
            &message_uuid,
            outcome.into(),
            regenerated_message_uuid,
        )
        .await?;
        let (action, new_message_uuid, code) = match retry.action {
            SendRetryActionV2::ClearStored { .. } => {
                (NativeV2SendRetryAction::ClearStored, None, None)
            }
            SendRetryActionV2::RetryPersistedWire { .. } => {
                (NativeV2SendRetryAction::RetryPersistedWire, None, None)
            }
            SendRetryActionV2::Rebuild { new_message_uuid } => (
                NativeV2SendRetryAction::Rebuild,
                Some(new_message_uuid),
                None,
            ),
            SendRetryActionV2::Fail { code, .. } => {
                (NativeV2SendRetryAction::Fail, None, Some(code))
            }
            // The kernel action enum is non-exhaustive: a future action is refused instead of
            // being treated as a known answer.
            _ => return Err(NativeV2SessionError::Malformed("retryAction")),
        };
        Ok(NativeV2SendRetryDecision {
            action,
            message_uuid,
            new_message_uuid,
            wire: retry.wire,
            code,
        })
    }
}

#[cfg(test)]
impl NativeV2Stores {
    /// Applied epoch ids and stored device record ids (test-only: the state `apply_bootstrap`
    /// writes; no private half is read).
    pub(crate) fn stored_bootstrap_state_for_test(
        &self,
    ) -> Result<(Vec<Uuid>, Vec<Uuid>), NativeV2StoreError> {
        self.with_state(|state| {
            (
                state.applied_epochs.keys().copied().collect(),
                state.devices.keys().copied().collect(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

    use flora_client_fscp::v2::{
        ActiveDeviceBundleV2, FscpV2SessionRecordV2, FscpV2SessionStatus, FscpV2SessionStore,
        FscpV2StoredDeviceStatus, conversation_uuid_dm_v2, encode_base64url_v2,
    };
    use flora_client_fscp::v2_d2d::open_d2d_recovery_for_device_v2;
    use flora_client_fscp::v2_material::{FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2};
    use fscp_client::v2::{
        BackupAccountIdentityKeysV2, D2dBuildInputV2, D2dEpochInputV2, D2dRecoveryError,
        D2dSealParamsV2, D2dTargetExpectationV2, D2dUserConfirmationV2,
        DeviceApproveApproverStatusV2, DeviceApproveApproverV2, DeviceApproveInputV2,
        DeviceApproveTargetV2, build_d2d_recovery_v2, build_device_approve_v2,
        resolve_d2d_target_v2,
    };
    use fscp_core::v2::canonical_json_v2_bytes;
    use fscp_crypto::v2::{RootKey, SecureRandom, X25519SecretKey};
    use serde_json::{Value, json};

    use super::{
        FscpV2RotationEpochMaterialV2, NativeV2D2dApplySummary, NativeV2D2dError,
        NativeV2D2dSendRequest, NativeV2D2dTargetRequest, NativeV2StoreError, NativeV2Stores,
        prepare_d2d_target_v2_native,
    };

    const OWNER: &str = "11111111-1111-4111-8111-111111111111";
    const SOURCE_DEVICE: &str = "11111111-1111-4111-8111-111111111112";
    const TARGET_DEVICE: &str = "11111111-1111-4111-8111-111111111113";
    const EPOCH: &str = "11111111-1111-4111-8111-111111111114";
    const SOURCE_SIGNED_PRE_KEY: &str = "11111111-1111-4111-8111-111111111115";
    const TARGET_SIGNED_PRE_KEY: &str = "11111111-1111-4111-8111-111111111116";
    const RECOVERY_REQUEST: &str = "11111111-1111-4111-8111-111111111117";
    const CONVERSATION: &str = "11111111-1111-4111-8111-111111111118";
    const OTHER_DEVICE: &str = "11111111-1111-4111-8111-111111111119";

    const SOURCE_IDENTITY_DH: [u8; 32] = [0x11; 32];
    const SOURCE_SIGNING_ED25519: [u8; 32] = [0x12; 32];
    const SOURCE_SIGNING_ML_DSA: [u8; 32] = [0x13; 32];
    const SOURCE_SIGNED_PRE_KEY_DH: [u8; 32] = [0x14; 32];
    const SOURCE_SIGNED_PRE_KEY_ML_KEM: [u8; 64] = [0x15; 64];
    const SOURCE_ACCOUNT_ED25519: [u8; 32] = [0x51; 32];
    const SOURCE_ACCOUNT_ML_DSA: [u8; 32] = [0x52; 32];

    const TARGET_IDENTITY_DH: [u8; 32] = [0x21; 32];
    const TARGET_SIGNING_ED25519: [u8; 32] = [0x22; 32];
    const TARGET_SIGNING_ML_DSA: [u8; 32] = [0x23; 32];
    const TARGET_SIGNED_PRE_KEY_DH: [u8; 32] = [0x24; 32];
    const TARGET_SIGNED_PRE_KEY_ML_KEM: [u8; 64] = [0x25; 64];
    const TARGET_ACCOUNT_ED25519: [u8; 32] = [0x61; 32];
    const TARGET_ACCOUNT_ML_DSA: [u8; 32] = [0x62; 32];

    const RECOVERED_ROOT_KEY: [u8; 32] = [0x71; 32];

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

    fn uuid(value: &str) -> uuid::Uuid {
        uuid::Uuid::parse_str(value).expect("fixture uuid")
    }

    struct SeedRandom;

    impl SecureRandom for SeedRandom {
        fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
            for (index, byte) in dst.iter_mut().enumerate() {
                *byte = 0x70_u8.wrapping_add(index as u8);
            }
            Ok(())
        }
    }

    fn source_parts() -> FscpV2DeviceMaterialPartsV2<'static> {
        FscpV2DeviceMaterialPartsV2 {
            user_uuid: uuid(OWNER),
            device_uuid: uuid(SOURCE_DEVICE),
            key_epoch_id: uuid(EPOCH),
            signed_pre_key_id: uuid(SOURCE_SIGNED_PRE_KEY),
            identity_dh_secret_key: &SOURCE_IDENTITY_DH,
            signing_ed25519_secret_key: &SOURCE_SIGNING_ED25519,
            signing_ml_dsa_65_seed: &SOURCE_SIGNING_ML_DSA,
            signed_pre_key_dh_secret_key: &SOURCE_SIGNED_PRE_KEY_DH,
            signed_pre_key_ml_kem_seed: &SOURCE_SIGNED_PRE_KEY_ML_KEM,
            one_time_pre_keys: &[],
            account_identity_ed25519_secret_key: &SOURCE_ACCOUNT_ED25519,
            account_identity_ml_dsa_65_seed: &SOURCE_ACCOUNT_ML_DSA,
            preview_key: None,
        }
    }

    fn target_parts() -> FscpV2DeviceMaterialPartsV2<'static> {
        FscpV2DeviceMaterialPartsV2 {
            user_uuid: uuid(OWNER),
            device_uuid: uuid(TARGET_DEVICE),
            key_epoch_id: uuid(EPOCH),
            signed_pre_key_id: uuid(TARGET_SIGNED_PRE_KEY),
            identity_dh_secret_key: &TARGET_IDENTITY_DH,
            signing_ed25519_secret_key: &TARGET_SIGNING_ED25519,
            signing_ml_dsa_65_seed: &TARGET_SIGNING_ML_DSA,
            signed_pre_key_dh_secret_key: &TARGET_SIGNED_PRE_KEY_DH,
            signed_pre_key_ml_kem_seed: &TARGET_SIGNED_PRE_KEY_ML_KEM,
            one_time_pre_keys: &[],
            account_identity_ed25519_secret_key: &TARGET_ACCOUNT_ED25519,
            account_identity_ml_dsa_65_seed: &TARGET_ACCOUNT_ML_DSA,
            preview_key: None,
        }
    }

    fn source_material() -> FscpV2DeviceMaterialV2 {
        FscpV2DeviceMaterialV2::from_parts(source_parts()).expect("source material")
    }

    fn target_store() -> (NativeV2Stores, Arc<FscpV2DeviceMaterialV2>) {
        let store = NativeV2Stores::new(OWNER).expect("target store");
        let material = store
            .import_device_material(target_parts())
            .expect("target material");
        (store, material)
    }

    fn session_entry(tag: u8, dh_self_public: [u8; 32]) -> Value {
        let session_id = encode_base64url_v2(&[tag; 32]);
        let dh_self_private = X25519SecretKey::from_bytes([tag.wrapping_add(1); 32]);
        let state = json!({
            "version": 2,
            "sessionIdBase64Url": session_id,
            "initiatorDeviceUuid": uuid(SOURCE_DEVICE).to_string(),
            "initiatorKeyEpochId": uuid(EPOCH).to_string(),
            "responderKeyEpochId": uuid(EPOCH).to_string(),
            "rootKey": encode_base64url_v2(&[tag.wrapping_add(2); 32]),
            "dhSelfPrivate": encode_base64url_v2(dh_self_private.as_bytes()),
            "dhSelfPublic": encode_base64url_v2(&dh_self_public),
            "dhPeerPublic": encode_base64url_v2(&[tag.wrapping_add(3); 32]),
            "sendChainKey": encode_base64url_v2(&[tag.wrapping_add(4); 32]),
            "recvChainKey": encode_base64url_v2(&[tag.wrapping_add(5); 32]),
            "sendN": 0,
            "recvN": 0,
            "pn": 0,
            "skipped": [],
        });
        let canonical = canonical_json_v2_bytes(&state).expect("state canonical");
        json!({
            "ownDeviceUuid": uuid(TARGET_DEVICE).to_string(),
            "conversationUuid": uuid(CONVERSATION).to_string(),
            "peerUserUuid": uuid(OWNER).to_string(),
            "peerDeviceUuid": uuid(SOURCE_DEVICE).to_string(),
            "sessionIdBase64Url": session_id,
            "initiatorDeviceUuid": uuid(SOURCE_DEVICE).to_string(),
            "initiatorKeyEpochId": uuid(EPOCH).to_string(),
            "responderKeyEpochId": uuid(EPOCH).to_string(),
            "ratchetStateBase64Url": encode_base64url_v2(&canonical),
        })
    }

    fn valid_session_entry(tag: u8) -> Value {
        let dh_self_private = X25519SecretKey::from_bytes([tag.wrapping_add(1); 32]);
        session_entry(tag, *dh_self_private.public_key().as_bytes())
    }

    fn malformed_session_entry(tag: u8) -> Value {
        // The kernel backup shape check does not re-derive `dhSelfPublic`; the
        // session restore does, so this entry passes the envelope wrapper and
        // must fail the native pre-commit conversion.
        session_entry(tag, [0x99; 32])
    }

    fn build_envelope(
        source: &FscpV2DeviceMaterialV2,
        target_material: &FscpV2DeviceMaterialV2,
        sessions: &[Value],
    ) -> (Value, Value) {
        let source_parts = source.export_parts();
        build_envelope_with_identity(
            source,
            target_material,
            sessions,
            &source_parts.account_identity_ed25519_secret_key[..],
            &source_parts.account_identity_ml_dsa_65_seed[..],
        )
    }

    fn build_envelope_with_identity(
        source: &FscpV2DeviceMaterialV2,
        target_material: &FscpV2DeviceMaterialV2,
        sessions: &[Value],
        ed25519_private_key: &[u8],
        ml_dsa_65_private_key: &[u8],
    ) -> (Value, Value) {
        let source_bundle = source.active_device_bundle().expect("source active bundle");
        let target_bundle = target_material
            .active_device_bundle()
            .expect("target active bundle");
        let target = resolve_d2d_target_v2(
            uuid(OWNER),
            target_material.device_uuid(),
            target_material.device_key_id(),
            &target_bundle,
            None,
            None,
        )
        .expect("resolve target");
        let (ed25519_public_key, ml_dsa_65_public_key) = source.account_identity_public();
        let root_key = RootKey::from_bytes(RECOVERED_ROOT_KEY);
        let epochs = [D2dEpochInputV2 {
            key_epoch_id: uuid(EPOCH),
            root_key: &root_key,
            identity: BackupAccountIdentityKeysV2 {
                ed25519_private_key,
                ml_dsa65_private_key: ml_dsa_65_private_key,
                ed25519_public_key: &ed25519_public_key,
                ml_dsa65_public_key: &ml_dsa_65_public_key,
            },
            conversation_sessions: sessions,
        }];
        let confirmation = D2dUserConfirmationV2::confirmed(target.fingerprint(uuid(OWNER)).hex);
        let seal = D2dSealParamsV2 {
            salt: [0x51; 32],
            nonce: [0x52; 24],
        };
        let input = D2dBuildInputV2 {
            recovery_request_id: uuid(RECOVERY_REQUEST),
            user_uuid: uuid(OWNER),
            source_device_uuid: source.device_uuid(),
            target: &target,
            confirmation: Some(&confirmation),
            epochs: &epochs,
            seal: &seal,
        };
        let built = build_d2d_recovery_v2(&input, source, &mut SeedRandom).expect("build envelope");
        (built.into_envelope(), source_bundle)
    }

    fn apply<'a>(
        store: &'a mut NativeV2Stores,
        envelope: &'a Value,
        source_bundle: &'a Value,
        expires_at: i64,
        now: i64,
    ) -> impl Future<Output = Result<NativeV2D2dApplySummary, NativeV2D2dError>> + 'a {
        store.apply_d2d_envelope(
            uuid(RECOVERY_REQUEST),
            uuid(SOURCE_DEVICE),
            expires_at,
            now,
            envelope,
            source_bundle,
        )
    }

    struct Snapshot {
        material: Arc<FscpV2DeviceMaterialV2>,
        active: Value,
        applied_epochs: Vec<uuid::Uuid>,
        sessions: BTreeMap<String, FscpV2SessionRecordV2>,
    }

    fn snapshot(store: &NativeV2Stores) -> Snapshot {
        let state = store.lock().expect("store state");
        let material = Arc::clone(
            state
                .device_material
                .as_ref()
                .expect("stored target material"),
        );
        Snapshot {
            active: material.active_device_bundle().expect("active bundle"),
            material,
            applied_epochs: state.applied_epochs.keys().copied().collect(),
            sessions: state.sessions.clone(),
        }
    }

    fn assert_unchanged(store: &NativeV2Stores, snapshot: &Snapshot) {
        let state = store.lock().expect("store state");
        let material = state
            .device_material
            .as_ref()
            .expect("stored target material");
        assert!(
            Arc::ptr_eq(material, &snapshot.material),
            "a failed apply must not replace the device material"
        );
        assert_eq!(
            material.active_device_bundle().expect("active bundle"),
            snapshot.active,
            "the active bundle must be byte-identical after a failed apply"
        );
        assert_eq!(
            state.applied_epochs.keys().copied().collect::<Vec<_>>(),
            snapshot.applied_epochs,
            "a failed apply must not write a recovered epoch"
        );
        assert_eq!(state.sessions, snapshot.sessions);
    }

    #[test]
    fn apply_d2d_envelope_rebuilds_identity_stores_epoch_and_imports_sessions() {
        let (mut store, target_material) = target_store();
        let source = source_material();
        let (target_old_ed25519, target_old_ml_dsa) = target_material.account_identity_public();
        let (source_ed25519, source_ml_dsa) = source.account_identity_public();
        let old_sign_ed25519 = target_material.signing_ed25519_public_key();
        let old_sign_ml_dsa = target_material.signing_ml_dsa_65_public_key();
        let sessions = vec![valid_session_entry(0x90)];
        let (envelope, source_bundle) = build_envelope(&source, &target_material, &sessions);

        let summary = block_on(apply(
            &mut store,
            &envelope,
            &source_bundle,
            2_000_000_000,
            1_999_999_999,
        ))
        .expect("apply");
        assert_eq!(
            summary,
            NativeV2D2dApplySummary {
                recovery_request_id: uuid(RECOVERY_REQUEST),
                epochs_applied: 1,
            }
        );

        let session_id = sessions[0]["sessionIdBase64Url"]
            .as_str()
            .expect("session id")
            .to_owned();
        {
            let state = store.lock().expect("store state");
            let epoch_material = state
                .applied_epochs
                .get(&uuid(EPOCH))
                .expect("recovered epoch stored");
            assert_eq!(epoch_material.key_epoch_id, uuid(EPOCH));
            assert_eq!(
                encode_base64url_v2(epoch_material.root_key.as_bytes()),
                encode_base64url_v2(&RECOVERED_ROOT_KEY)
            );
            assert_eq!(epoch_material.ed25519_public_key, source_ed25519);
            assert_eq!(epoch_material.ml_dsa_65_public_key, source_ml_dsa);
            let stored_session = state
                .sessions
                .get(&session_id)
                .expect("recovered session stored");
            assert_eq!(stored_session.status, FscpV2SessionStatus::Ready);
            assert_eq!(stored_session.consecutive_key_mismatches, 0);
            assert_eq!(stored_session.own_device_uuid, uuid(TARGET_DEVICE));
        }

        let new_material = store
            .device_material()
            .expect("read material")
            .expect("rebuilt material");
        assert!(!Arc::ptr_eq(&target_material, &new_material));
        assert_eq!(
            new_material.account_identity_public(),
            (source_ed25519, source_ml_dsa.clone())
        );
        assert_ne!(
            new_material.account_identity_public(),
            (target_old_ed25519, target_old_ml_dsa.clone())
        );
        assert_eq!(new_material.device_uuid(), target_material.device_uuid());
        assert_eq!(
            new_material.device_key_id(),
            target_material.device_key_id()
        );
        assert_eq!(new_material.signing_ed25519_public_key(), old_sign_ed25519);
        assert_eq!(new_material.signing_ml_dsa_65_public_key(), old_sign_ml_dsa);

        let active = new_material.active_device_bundle().expect("active bundle");
        let verified = ActiveDeviceBundleV2::verify(&active).expect("active bundle verifies");
        assert_eq!(verified.device_uuid(), uuid(TARGET_DEVICE));
        assert_eq!(verified.device_key_id(), target_material.device_key_id());
        assert_eq!(
            verified.verified().account_identity_ed25519_public_key,
            source_ed25519
        );
        assert_eq!(
            verified.verified().account_identity_ml_dsa_65_public_key,
            source_ml_dsa
        );
        assert_ne!(
            verified.verified().account_identity_ed25519_public_key,
            target_old_ed25519
        );
        assert_ne!(
            verified.verified().account_identity_ml_dsa_65_public_key,
            target_old_ml_dsa
        );

        let loaded = block_on(store.get_session(OWNER, &session_id))
            .expect("read session")
            .expect("imported session");
        assert_eq!(loaded.session_id, session_id);
        let restored = loaded.into_session().expect("session restores");
        assert_eq!(restored.session_id(), session_id);
        assert_eq!(restored.status(), FscpV2SessionStatus::Ready);
    }

    #[test]
    fn apply_d2d_envelope_stores_the_epoch_even_without_sessions() {
        let (mut store, target_material) = target_store();
        let source = source_material();
        let (source_ed25519, source_ml_dsa) = source.account_identity_public();
        let (envelope, source_bundle) = build_envelope(&source, &target_material, &[]);

        let summary = block_on(apply(
            &mut store,
            &envelope,
            &source_bundle,
            2_000_000_000,
            1_999_999_999,
        ))
        .expect("apply without sessions");
        assert_eq!(summary.epochs_applied, 1);
        {
            let state = store.lock().expect("store state");
            assert!(state.sessions.is_empty());
            let epoch_material = state
                .applied_epochs
                .get(&uuid(EPOCH))
                .expect("epoch stored without sessions");
            assert_eq!(epoch_material.ed25519_public_key, source_ed25519);
            assert_eq!(epoch_material.ml_dsa_65_public_key, source_ml_dsa);
        }
        let new_material = store
            .device_material()
            .expect("read material")
            .expect("rebuilt material");
        assert_eq!(
            new_material.account_identity_public(),
            (source_ed25519, source_ml_dsa.clone())
        );
    }

    #[test]
    fn rejected_d2d_envelopes_leave_material_epochs_and_sessions_unchanged() {
        let (mut store, target_material) = target_store();
        let source = source_material();
        let existing = FscpV2SessionRecordV2::from_backup_json_v2(&valid_session_entry(0x89))
            .expect("existing session record");
        let existing_session_id = existing.session_id.clone();
        block_on(store.put_session(OWNER, &existing)).expect("seed existing session");
        let before = snapshot(&store);

        let sessions = vec![valid_session_entry(0x90)];
        let (valid_envelope, source_bundle) = build_envelope(&source, &target_material, &sessions);

        // Wrong target device id.
        let mut wrong_target = valid_envelope.clone();
        wrong_target["targetDeviceUuid"] = json!(uuid(OTHER_DEVICE).to_string());
        let error = block_on(apply(
            &mut store,
            &wrong_target,
            &source_bundle,
            2_000_000_000,
            1_999_999_999,
        ))
        .expect_err("wrong target device rejects");
        assert!(
            matches!(
                error,
                NativeV2D2dError::D2d(D2dRecoveryError::EnvelopeRejected("targetDeviceUuid"))
            ),
            "unexpected wrong-target error: {error:?}"
        );
        assert_unchanged(&store, &before);

        // Expired envelope at the TTL boundary.
        let error = block_on(apply(
            &mut store,
            &valid_envelope,
            &source_bundle,
            2_000_000_000,
            2_000_000_000,
        ))
        .expect_err("expired envelope rejects");
        assert!(
            matches!(error, NativeV2D2dError::D2d(D2dRecoveryError::Expired)),
            "unexpected expiry error: {error:?}"
        );
        assert_unchanged(&store, &before);

        // Malformed hybrid signature half.
        let mut bad_signature = valid_envelope.clone();
        bad_signature["sourceDeviceSignature"]["ed25519Base64Url"] =
            json!(encode_base64url_v2(&[0_u8; 64]));
        let error = block_on(apply(
            &mut store,
            &bad_signature,
            &source_bundle,
            2_000_000_000,
            1_999_999_999,
        ))
        .expect_err("malformed signature rejects");
        assert!(
            matches!(
                error,
                NativeV2D2dError::D2d(D2dRecoveryError::EnvelopeRejected("sourceDeviceSignature"))
            ),
            "unexpected signature error: {error:?}"
        );
        assert_unchanged(&store, &before);

        // Malformed session ratchet state: the envelope wrapper accepts the
        // shape, the native session conversion must fail before any commit.
        let malformed_sessions = vec![malformed_session_entry(0x91)];
        let (malformed_session_envelope, malformed_session_source) =
            build_envelope(&source, &target_material, &malformed_sessions);
        let error = block_on(apply(
            &mut store,
            &malformed_session_envelope,
            &malformed_session_source,
            2_000_000_000,
            1_999_999_999,
        ))
        .expect_err("malformed session rejects");
        assert!(
            matches!(
                error,
                NativeV2D2dError::Store(NativeV2StoreError::MalformedRecoveredD2d)
            ),
            "unexpected malformed-session error: {error:?}"
        );
        assert_unchanged(&store, &before);

        // Malformed recovered identity seed: 64-byte Ed25519 secret key is not
        // the canonical 32-byte seed the native apply accepts.
        let legacy_ed25519_secret = [SOURCE_ACCOUNT_ED25519; 2].concat();
        let (malformed_epoch_envelope, malformed_epoch_source) = build_envelope_with_identity(
            &source,
            &target_material,
            &sessions,
            &legacy_ed25519_secret,
            &SOURCE_ACCOUNT_ML_DSA,
        );
        let error = block_on(apply(
            &mut store,
            &malformed_epoch_envelope,
            &malformed_epoch_source,
            2_000_000_000,
            1_999_999_999,
        ))
        .expect_err("malformed recovered seed rejects");
        assert!(
            matches!(
                error,
                NativeV2D2dError::Store(NativeV2StoreError::MalformedRecoveredD2d)
            ),
            "unexpected malformed-epoch error: {error:?}"
        );
        assert_unchanged(&store, &before);

        // The store is still usable after every failed apply.
        let summary = block_on(apply(
            &mut store,
            &valid_envelope,
            &source_bundle,
            2_000_000_000,
            1_999_999_999,
        ))
        .expect("store remains usable");
        assert_eq!(summary.epochs_applied, 1);
        let after = snapshot(&store);
        assert_eq!(after.applied_epochs, vec![uuid(EPOCH)]);
        assert!(after.sessions.contains_key(&existing_session_id));
        assert!(
            after.sessions.contains_key(
                sessions[0]["sessionIdBase64Url"]
                    .as_str()
                    .expect("session id")
            )
        );
    }

    fn source_store() -> (NativeV2Stores, Arc<FscpV2DeviceMaterialV2>) {
        let store = NativeV2Stores::new(OWNER).expect("source store");
        let material = store
            .import_device_material(source_parts())
            .expect("source material");
        (store, material)
    }

    fn source_epoch_material(material: &FscpV2DeviceMaterialV2) -> FscpV2RotationEpochMaterialV2 {
        let parts = material.export_parts();
        let (ed25519_public_key, ml_dsa_65_public_key) = material.account_identity_public();
        FscpV2RotationEpochMaterialV2::new(
            uuid(EPOCH),
            RootKey::from_bytes(RECOVERED_ROOT_KEY),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: &parts.account_identity_ed25519_secret_key[..],
                ml_dsa65_private_key: &parts.account_identity_ml_dsa_65_seed[..],
                ed25519_public_key: &ed25519_public_key,
                ml_dsa65_public_key: &ml_dsa_65_public_key,
            },
        )
        .expect("epoch material")
    }

    fn source_session_entry(tag: u8) -> Value {
        let mut entry = valid_session_entry(tag);
        entry["ownDeviceUuid"] = json!(uuid(SOURCE_DEVICE).to_string());
        entry
    }

    fn approve_record_for(
        target: &FscpV2DeviceMaterialV2,
        source: &FscpV2DeviceMaterialV2,
    ) -> Value {
        let new_device = DeviceApproveTargetV2 {
            device_uuid: uuid(TARGET_DEVICE),
            device_key_id: target.device_key_id(),
            signing_ed25519_public_key_base64_url: encode_base64url_v2(
                &target.signing_ed25519_public_key(),
            ),
            signing_ml_dsa_65_public_key_base64_url: encode_base64url_v2(
                &target.signing_ml_dsa_65_public_key(),
            ),
        };
        let approving_device = DeviceApproveApproverV2 {
            device_uuid: uuid(SOURCE_DEVICE),
            key_epoch_id: uuid(EPOCH),
            status: DeviceApproveApproverStatusV2::Active,
        };
        let record = build_device_approve_v2(
            &DeviceApproveInputV2 {
                user_uuid: uuid(OWNER),
                key_epoch_id: uuid(EPOCH),
                new_device: &new_device,
                approving_device: &approving_device,
            },
            source,
        )
        .expect("approve record");
        let mut server = record.to_request_json_v2();
        server["approvedAt"] = json!("2026-12-06T10:20:30.400Z");
        server
    }

    fn pending_target_request(
        target: &FscpV2DeviceMaterialV2,
        source: &FscpV2DeviceMaterialV2,
    ) -> NativeV2D2dTargetRequest {
        NativeV2D2dTargetRequest {
            user_uuid: uuid(OWNER),
            key_epoch_id: uuid(EPOCH),
            target_device_uuid: uuid(TARGET_DEVICE),
            target_device_key_id: target.device_key_id(),
            target_bundle: target
                .pending_device_bundle()
                .expect("pending target bundle"),
            target_status: FscpV2StoredDeviceStatus::Pending,
            approve_record: Some(approve_record_for(target, source)),
            approver_bundle: Some(source.active_device_bundle().expect("source active bundle")),
            approver_status: Some(FscpV2StoredDeviceStatus::Active),
        }
    }

    #[test]
    fn prepare_and_send_d2d_recovery_build_an_openable_envelope() {
        let (mut store, source) = source_store();
        store
            .lock()
            .expect("store state")
            .applied_epochs
            .insert(uuid(EPOCH), source_epoch_material(&source));
        let session_value = source_session_entry(0xA0);
        let record =
            FscpV2SessionRecordV2::from_backup_json_v2(&session_value).expect("source session");
        let session_id = record.session_id.clone();
        block_on(store.put_session(OWNER, &record)).expect("store source session");
        let conversation = conversation_uuid_dm_v2(&uuid(OWNER), &uuid(OWNER));
        store
            .set_session_metadata(&session_id, conversation, uuid(OWNER), uuid(TARGET_DEVICE))
            .expect("session metadata");

        let target = FscpV2DeviceMaterialV2::from_parts(target_parts()).expect("target material");
        let request = pending_target_request(&target, &source);
        let prepared = block_on(prepare_d2d_target_v2_native(&request)).expect("prepare");
        assert_eq!(prepared.device_uuid, uuid(TARGET_DEVICE));
        assert_eq!(prepared.device_key_id, target.device_key_id());
        assert_eq!(prepared.fingerprint_hex.len(), 64);
        assert!(
            prepared
                .fingerprint_hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
            "{}",
            prepared.fingerprint_hex
        );

        let built = block_on(store.send_d2d_recovery(&NativeV2D2dSendRequest {
            target: request,
            recovery_request_id: uuid(RECOVERY_REQUEST),
            confirmation_hex: prepared.fingerprint_hex.clone(),
        }))
        .expect("send D2D recovery");
        assert_eq!(built.recovery_request_id, uuid(RECOVERY_REQUEST));
        assert_eq!(built.envelope["recoveryRequestId"], RECOVERY_REQUEST);
        assert_eq!(
            built.envelope["targetDeviceUuid"],
            target.device_uuid().to_string()
        );
        assert_eq!(
            built.envelope["sourceDeviceUuid"],
            source.device_uuid().to_string()
        );
        assert_eq!(built.envelope["version"], 2);
        assert!(!built.envelope.to_string().contains("PrivateKey"));

        let source_bundle = source.active_device_bundle().expect("source active bundle");
        let expectation = D2dTargetExpectationV2 {
            user_uuid: uuid(OWNER),
            device_uuid: target.device_uuid(),
            device_key_id: target.device_key_id(),
            recovery_request_id: uuid(RECOVERY_REQUEST),
            source_device_uuid: uuid(SOURCE_DEVICE),
            expires_at_unix_seconds: 2_000_000_000,
            now_unix_seconds: 1_000_000_000,
        };
        let opened =
            open_d2d_recovery_for_device_v2(&built.envelope, &expectation, &source_bundle, &target)
                .expect("open envelope with target material");
        assert_eq!(opened.recovery_request_id(), uuid(RECOVERY_REQUEST));
        let epochs = opened.epochs();
        assert_eq!(epochs.len(), 1);
        assert_eq!(epochs[0].key_epoch_id, uuid(EPOCH));
        assert_eq!(epochs[0].conversation_sessions().len(), 1);
        assert_eq!(
            epochs[0].conversation_sessions()[0]["sessionIdBase64Url"],
            session_id.as_str()
        );
        assert_eq!(
            epochs[0].conversation_sessions()[0]["ownDeviceUuid"],
            uuid(SOURCE_DEVICE).to_string()
        );
    }

    #[test]
    fn d2d_source_refuses_wrong_confirmation_revoked_target_and_bad_approver_fields() {
        let (mut store, source) = source_store();
        store
            .lock()
            .expect("store state")
            .applied_epochs
            .insert(uuid(EPOCH), source_epoch_material(&source));
        let target = FscpV2DeviceMaterialV2::from_parts(target_parts()).expect("target material");
        let request = pending_target_request(&target, &source);
        let prepared = block_on(prepare_d2d_target_v2_native(&request)).expect("prepare");

        let error = block_on(store.send_d2d_recovery(&NativeV2D2dSendRequest {
            target: request.clone(),
            recovery_request_id: uuid(RECOVERY_REQUEST),
            confirmation_hex: "00".repeat(32),
        }))
        .expect_err("wrong confirmation must fail");
        assert!(
            matches!(
                error,
                NativeV2D2dError::D2d(D2dRecoveryError::FingerprintMismatch)
            ),
            "{error:?}"
        );

        let mut revoked = request.clone();
        revoked.target_status = FscpV2StoredDeviceStatus::Revoked;
        let error =
            block_on(prepare_d2d_target_v2_native(&revoked)).expect_err("revoked target must fail");
        assert!(
            matches!(
                error,
                NativeV2D2dError::D2d(D2dRecoveryError::EnvelopeRejected(
                    "target device is revoked"
                ))
            ),
            "{error:?}"
        );

        let mut approver_without_status = request.clone();
        approver_without_status.approver_status = None;
        let error = block_on(prepare_d2d_target_v2_native(&approver_without_status))
            .expect_err("approver bundle without status must fail");
        assert!(
            matches!(error, NativeV2D2dError::Invalid(message) if message.contains("approverStatus")),
            "{error:?}"
        );

        let mut status_without_approver = request.clone();
        status_without_approver.approver_bundle = None;
        let error = block_on(prepare_d2d_target_v2_native(&status_without_approver))
            .expect_err("approver status without bundle must fail");
        assert!(
            matches!(error, NativeV2D2dError::Invalid(message) if message.contains("approverBundle")),
            "{error:?}"
        );

        let mut wrong_epoch = request.clone();
        wrong_epoch.key_epoch_id = uuid(RECOVERY_REQUEST);
        let error = block_on(store.send_d2d_recovery(&NativeV2D2dSendRequest {
            target: wrong_epoch,
            recovery_request_id: uuid(RECOVERY_REQUEST),
            confirmation_hex: prepared.fingerprint_hex,
        }))
        .expect_err("wrong source epoch must fail");
        assert!(
            matches!(error, NativeV2D2dError::SourceMaterial("epoch")),
            "{error:?}"
        );

        let (mut without_epoch, source_without_epoch) = source_store();
        let request = pending_target_request(&target, &source_without_epoch);
        let prepared = block_on(prepare_d2d_target_v2_native(&request)).expect("prepare");
        let error = block_on(without_epoch.send_d2d_recovery(&NativeV2D2dSendRequest {
            target: request,
            recovery_request_id: uuid(RECOVERY_REQUEST),
            confirmation_hex: prepared.fingerprint_hex,
        }))
        .expect_err("missing epoch material must fail");
        assert!(
            matches!(error, NativeV2D2dError::MissingEpochMaterial),
            "{error:?}"
        );
    }

    #[test]
    fn session_metadata_is_cleaned_with_the_session() {
        let (mut store, _) = source_store();
        let record = FscpV2SessionRecordV2::from_backup_json_v2(&source_session_entry(0xB0))
            .expect("session record");
        block_on(store.put_session(OWNER, &record)).expect("store session");
        store
            .set_session_metadata(
                &record.session_id,
                uuid(CONVERSATION),
                uuid(OWNER),
                uuid(TARGET_DEVICE),
            )
            .expect("set metadata");
        assert!(
            store
                .lock()
                .expect("store state")
                .session_metadata
                .contains_key(&record.session_id)
        );
        block_on(store.delete_session(OWNER, &record.session_id)).expect("delete session");
        assert!(
            store
                .lock()
                .expect("store state")
                .session_metadata
                .is_empty()
        );
    }
}
