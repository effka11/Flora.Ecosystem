//! FCS-2 (`fscp_v2.md`) client storage ports and orchestration (`FCS2-3b-1`).
//!
//! The I/O-free kernel (`fscp_client::v2`) owns every crypto/session/replay
//! decision; this module owns the *side effects* those decisions need and
//! exposes them as named ports, exactly like [`crate::KeyStorage`] does for
//! the v1 profile:
//!
//! - [`FscpV2ReplayStore`] — persisted exact-replay records and consumed
//!   ratchet positions, consulted **before** unwrap/decrypt (D37).
//! - [`FscpV2OutboxStore`] — the exact `fscp2:` wire kept until ack, so a
//!   retry of the same `messageUuid` never re-signs (§7.16a).
//! - [`FscpV2DeviceStore`] — the device bundle records and the *sealed* account
//!   identity material (D38).
//!
//! # Storage rules
//!
//! Production implementations are host adapters only: a sealed vault / native
//! secure store (`flora-client-native`, `flora-client-ffi`) or an encrypted
//! IndexedDB profile (`flora-client-web`). This crate defines the ports and
//! never persists anything itself. `localStorage`/`sessionStorage` are not an
//! implementation: plaintext private keys and the replay/outbox state must not
//! live where any same-origin script can read them. There is deliberately no
//! in-memory default implementation in production code — a caller that wants
//! one must write it explicitly (the tests do).
//!
//! # Async without a runtime
//!
//! Port methods are `-> impl Future` (RPITIT), the orchestrators are
//! `async fn`, and the crate keeps no `tokio`/`futures` dependency, matching
//! the rest of `flora-client-fscp`.

use std::error::Error;

use fscp_client::v2::{
    ActiveDeviceBundleV2, BuiltDmEnvelopeV2, EnvelopeError, InboundRejectV2,
    InboundReplayRejectionV2, InboundReplayVerdictV2, MessageEnvelopeV2, OpenedDmEnvelopeV2,
    OutboundError, OwnEnvelopeRecipientV2, PendingDeviceBundleV2, RecipientV2,
    SendAttemptOutcomeV2, SendRetryActionV2, SenderInboundStateV2, classify_inbound_replay_v2,
    inbound_gate_from_verdict_v2, inbound_replay_keys_v2, retry_wire_v2, send_retry_action_v2,
    stored_inbound_result_v2,
};

// The port payload types a platform adapter must name to implement
// [`FscpV2ReplayStore`]/[`FscpV2OutboxStore`]. Re-exported so clients reach the kernel through
// this orchestration crate instead of adding a direct `fscp-client` edge (`next_architecture.md`
// §8.1).
pub use fscp_client::v2::{
    MessageReplayKeyV2, PersistedOutboundSendV2, RatchetPositionV2, StoredInboundResultV2,
};
use serde_json::Value;
use uuid::Uuid;

use crate::keys::normalize_owner;

// ---------------------------------------------------------------------------
// Ports
// ---------------------------------------------------------------------------

/// Persisted exact-replay store for FCS-2 inbound messages.
///
/// The two lookups are exactly the §5.3/§6.5 duplicate keys. The orchestrator
/// consults them before any unwrap; a stored result is returned as-is even if
/// the sender device is now `pending`/`revoked`, its epoch rotated or its
/// `bundleRevision` window evicted (D37/D42).
///
/// Implementations persist durably across restarts. A process-local map is only
/// acceptable as a test double.
pub trait FscpV2ReplayStore {
    /// Store failure.
    type Error: Error + 'static;

    /// Stored result of `(senderDeviceUuid, messageUuid)`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_stored_inbound(
        &self,
        key: &MessageReplayKeyV2,
    ) -> impl Future<Output = Result<Option<StoredInboundResultV2>, Self::Error>>;

    /// Persist the first accepted result for its two replay keys.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_stored_inbound(
        &mut self,
        result: &StoredInboundResultV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Whether `(sessionId, dhPublic, n)` was already consumed.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn has_ratchet_position(
        &self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<bool, Self::Error>>;

    /// Mark `(sessionId, dhPublic, n)` consumed.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_ratchet_position(
        &mut self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

/// Persisted outbound send, kept byte-for-byte until ack (§7.16a).
pub trait FscpV2OutboxStore {
    /// Store failure.
    type Error: Error + 'static;

    /// The pending send for `message_uuid`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_pending_send(
        &self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<PersistedOutboundSendV2>, Self::Error>>;

    /// Persist a freshly built wire before the first send attempt.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_pending_send(
        &mut self,
        send: &PersistedOutboundSendV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Drop the stored wire after ack (or after a `recipients_incomplete`
    /// rebuild made it unreusable).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn clear_pending_send(
        &mut self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

/// Device bundle and sealed account-identity storage (D30/D38).
///
/// The bundle record is public material (the published `UserDeviceKey` v2).
/// Account identity private halves cross this port only as
/// [`SealedAccountIdentityV2`]: the host seals them with the platform keystore
/// before `put` and unseals them only inside its own signing adapter.
pub trait FscpV2DeviceStore {
    /// Store failure.
    type Error: Error + 'static;

    /// Stored device record for `device_uuid`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_device_record(
        &self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2StoredDeviceRecord>, Self::Error>>;

    /// Persist a device record (pending or active bundle).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_device_record(
        &mut self,
        owner_norm: &str,
        record: &FscpV2StoredDeviceRecord,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Remove a device record (revoke/re-enroll).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn delete_device_record(
        &mut self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Sealed account identity material for `key_epoch_id`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_sealed_account_identity(
        &self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
    ) -> impl Future<Output = Result<Option<SealedAccountIdentityV2>, Self::Error>>;

    /// Persist sealed account identity material.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_sealed_account_identity(
        &mut self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
        sealed: &SealedAccountIdentityV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

// ---------------------------------------------------------------------------
// Stored values
// ---------------------------------------------------------------------------

/// Server-side lifecycle of a device (`pending|active|revoked`), stored beside
/// the bundle because `status` is not part of the signed bundle (§3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2StoredDeviceStatus {
    /// Registered, awaiting approve; never used for handshake.
    Pending,
    /// Approved with account identity transfer; may handshake.
    Active,
    /// Revoked.
    Revoked,
}

impl FscpV2StoredDeviceStatus {
    /// The wire literal.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Revoked => "revoked",
        }
    }
}

/// One persisted device bundle record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StoredDeviceRecord {
    /// `deviceUuid`.
    pub device_uuid: Uuid,
    /// `keyEpochId`.
    pub key_epoch_id: Uuid,
    /// Server lifecycle status.
    pub status: FscpV2StoredDeviceStatus,
    /// The exact published `UserDeviceKey` v2 (pending or active).
    pub bundle: Value,
}

/// Account identity private halves, sealed by the host before storage.
///
/// The bytes are whatever the platform's sealed vault/secure store produced
/// (AEAD under a non-exportable keystore key, an OS keychain blob, ...). This
/// crate never inspects, decrypts or logs them, and never holds plaintext
/// identity private keys.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedAccountIdentityV2 {
    sealed: Vec<u8>,
}

impl SealedAccountIdentityV2 {
    /// Wrap host-sealed bytes.
    ///
    /// The caller guarantees the bytes are already sealed; passing plaintext
    /// key material here violates the D38 storage rule.
    #[must_use]
    pub fn from_host_sealed(sealed: Vec<u8>) -> Self {
        Self { sealed }
    }

    /// Sealed bytes, for the host's own unseal adapter.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.sealed
    }

    /// Consume and return the sealed bytes.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.sealed
    }
}

impl core::fmt::Debug for SealedAccountIdentityV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SealedAccountIdentityV2(<sealed>)")
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Failure of the inbound replay gate or of storing an opened message.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2InboundError<E>
where
    E: Error + 'static,
{
    /// The wire is structurally broken or has no entry for this device.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// A fresh wire failed a sender-credential check.
    #[error(transparent)]
    Rejected(#[from] InboundRejectV2),
    /// A stored `messageUuid` carries a different wire.
    #[error(transparent)]
    Replay(#[from] InboundReplayRejectionV2),
    /// The replay store failed.
    #[error(transparent)]
    Storage(E),
}

/// Failure of the outbound persistence/retry orchestration.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2OutboundError<E>
where
    E: Error + 'static,
{
    /// The send has no persisted wire (never built, or already cleared).
    #[error("FSCP v2 outbound: message {message_uuid} has no persisted wire")]
    MissingPersistedSend {
        /// Message looked up.
        message_uuid: Uuid,
    },
    /// The kernel rejected the retry policy.
    #[error(transparent)]
    Policy(#[from] OutboundError),
    /// The outbox store failed.
    #[error(transparent)]
    Storage(E),
}

/// Failure of the device-material import.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2DeviceError<E>
where
    E: Error + 'static,
{
    /// The bundle failed verification (v1, wrong shape or bad signature).
    #[error(transparent)]
    Identity(#[from] fscp_client::v2::DeviceIdentityError),
    /// The active bundle failed PQXDH material parsing.
    #[error(transparent)]
    Bundle(#[from] fscp_client::v2::PqxdhError),
    /// The device store failed.
    #[error(transparent)]
    Storage(E),
}

// ---------------------------------------------------------------------------
// Inbound orchestration
// ---------------------------------------------------------------------------

/// Consult the persisted store and apply the sender gate **before** unwrap.
///
/// Returns the kernel verdict:
///
/// - [`InboundReplayVerdictV2::ExactStoredReplay`] — return the stored result
///   immediately, whatever the current sender status/epoch/revision says;
/// - [`InboundReplayVerdictV2::DuplicateWithoutStoredResult`] — drop silently;
/// - [`InboundReplayVerdictV2::Fresh`] — continue with signature/bundle
///   verification and unwrap.
///
/// # Errors
///
/// [`FscpV2InboundError`] for a malformed wire, a stored `messageUuid` with a
/// different wire, a fresh wire whose sender is no longer acceptable, or a
/// store failure.
pub async fn gate_inbound_dm_v2<S>(
    store: &S,
    wire: &str,
    own: &OwnEnvelopeRecipientV2,
    sender: &SenderInboundStateV2,
) -> Result<InboundReplayVerdictV2, FscpV2InboundError<S::Error>>
where
    S: FscpV2ReplayStore,
{
    let keys = inbound_replay_keys_v2(wire, own)?;
    let stored = store
        .get_stored_inbound(&keys.message)
        .await
        .map_err(FscpV2InboundError::Storage)?;
    let position_seen = store
        .has_ratchet_position(&keys.position)
        .await
        .map_err(FscpV2InboundError::Storage)?;
    let verdict = classify_inbound_replay_v2(keys, stored, position_seen)?;
    Ok(inbound_gate_from_verdict_v2(verdict, sender)?)
}

/// Persist an opened message as the stored replay result for its two keys.
///
/// Call only after a successful decrypt; a failed decrypt must not create a
/// record.
///
/// # Errors
///
/// [`FscpV2InboundError`] if the parsed position is malformed (defensive) or
/// the store fails.
pub async fn record_opened_inbound_dm_v2<S>(
    store: &mut S,
    opened: &OpenedDmEnvelopeV2,
    stored_at_unix_seconds: i64,
) -> Result<StoredInboundResultV2, FscpV2InboundError<S::Error>>
where
    S: FscpV2ReplayStore,
{
    let result = stored_inbound_result_v2(
        &opened.envelope,
        &opened.recipient,
        &opened.padded_plaintext,
        &opened.plaintext_json,
        stored_at_unix_seconds,
    )?;
    put_stored_result(store, &result).await?;
    Ok(result)
}

/// Persist an already assembled stored result (for a store import/migration).
///
/// # Errors
///
/// [`FscpV2InboundError::Storage`] when the store fails.
pub async fn put_stored_result<S>(
    store: &mut S,
    result: &StoredInboundResultV2,
) -> Result<(), FscpV2InboundError<S::Error>>
where
    S: FscpV2ReplayStore,
{
    store
        .put_stored_inbound(result)
        .await
        .map_err(FscpV2InboundError::Storage)?;
    store
        .put_ratchet_position(&result.keys.position)
        .await
        .map_err(FscpV2InboundError::Storage)?;
    Ok(())
}

/// Build the stored result for a parsed envelope without any store access.
///
/// # Errors
///
/// [`EnvelopeError`] if the ratchet position is malformed.
pub fn stored_result_for_envelope(
    envelope: &MessageEnvelopeV2,
    recipient: &RecipientV2,
    padded_plaintext: &str,
    plaintext_json: &str,
    stored_at_unix_seconds: i64,
) -> Result<StoredInboundResultV2, EnvelopeError> {
    stored_inbound_result_v2(
        envelope,
        recipient,
        padded_plaintext,
        plaintext_json,
        stored_at_unix_seconds,
    )
}

// ---------------------------------------------------------------------------
// Outbound orchestration
// ---------------------------------------------------------------------------

/// Result of one retry decision, including the exact bytes to resend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2SendRetryV2 {
    /// Action to apply.
    pub action: SendRetryActionV2,
    /// Exact stored wire when the action is [`SendRetryActionV2::RetryPersistedWire`].
    pub wire: Option<String>,
}

/// Persist a freshly built envelope's exact wire before the first attempt.
///
/// # Errors
///
/// [`FscpV2OutboundError::Storage`] when the outbox cannot be written.
pub async fn persist_outbound_send_v2<S>(
    store: &mut S,
    built: &BuiltDmEnvelopeV2,
) -> Result<PersistedOutboundSendV2, FscpV2OutboundError<S::Error>>
where
    S: FscpV2OutboxStore,
{
    let send = PersistedOutboundSendV2::from_built(built);
    put_outbound_send_v2(store, &send).await?;
    Ok(send)
}

/// Persist an already assembled outbound record (import or a host that built
/// the envelope itself).
///
/// # Errors
///
/// [`FscpV2OutboundError::Storage`] when the outbox cannot be written.
pub async fn put_outbound_send_v2<S>(
    store: &mut S,
    send: &PersistedOutboundSendV2,
) -> Result<(), FscpV2OutboundError<S::Error>>
where
    S: FscpV2OutboxStore,
{
    store
        .put_pending_send(send)
        .await
        .map_err(FscpV2OutboundError::Storage)
}

/// Decide the retry for `message_uuid` and return the exact wire to resend.
///
/// A transport failure re-sends the persisted bytes under the same
/// `messageUuid` (no re-sign). A `recipients_incomplete` outcome drops the old
/// wire and asks for a rebuild under a new `messageUuid`. An ack clears the
/// stored wire.
///
/// # Errors
///
/// [`FscpV2OutboundError::MissingPersistedSend`] when there is no stored wire,
/// [`FscpV2OutboundError::Policy`] for an invalid rebuild, and
/// [`FscpV2OutboundError::Storage`] when the outbox fails.
pub async fn retry_outbound_send_v2<S>(
    store: &mut S,
    message_uuid: &Uuid,
    outcome: SendAttemptOutcomeV2,
    regenerated_message_uuid: Uuid,
) -> Result<FscpV2SendRetryV2, FscpV2OutboundError<S::Error>>
where
    S: FscpV2OutboxStore,
{
    let persisted = store
        .get_pending_send(message_uuid)
        .await
        .map_err(FscpV2OutboundError::Storage)?
        .ok_or(FscpV2OutboundError::MissingPersistedSend {
            message_uuid: *message_uuid,
        })?;
    let action = send_retry_action_v2(&persisted, outcome, regenerated_message_uuid)?;
    let wire = retry_wire_v2(&persisted, &action)?.map(str::to_owned);
    match &action {
        SendRetryActionV2::ClearStored { .. } | SendRetryActionV2::Rebuild { .. } => {
            store
                .clear_pending_send(message_uuid)
                .await
                .map_err(FscpV2OutboundError::Storage)?;
        }
        SendRetryActionV2::RetryPersistedWire { .. } | SendRetryActionV2::Fail { .. } => {}
        _ => {}
    }
    Ok(FscpV2SendRetryV2 { action, wire })
}

/// Clear a persisted send after an out-of-band ack.
///
/// # Errors
///
/// [`FscpV2OutboundError::Storage`] when the outbox cannot be written.
pub async fn acknowledge_outbound_send_v2<S>(
    store: &mut S,
    message_uuid: &Uuid,
) -> Result<(), FscpV2OutboundError<S::Error>>
where
    S: FscpV2OutboxStore,
{
    store
        .clear_pending_send(message_uuid)
        .await
        .map_err(FscpV2OutboundError::Storage)
}

// ---------------------------------------------------------------------------
// Device material orchestration
// ---------------------------------------------------------------------------

/// Verify and persist an active device bundle for `owner_norm` (D30/D38).
///
/// The bundle is verified with the single `fscp_core` verifier (both
/// signatures + account-identity binding) before anything is stored.
///
/// # Errors
///
/// [`FscpV2DeviceError::Bundle`] for an invalid active bundle,
/// [`FscpV2DeviceError::Identity`] for an empty owner and
/// [`FscpV2DeviceError::Storage`] when the store fails.
pub async fn import_active_device_v2<S>(
    store: &mut S,
    owner_user_uuid: &str,
    bundle: &Value,
) -> Result<FscpV2StoredDeviceRecord, FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let active = ActiveDeviceBundleV2::verify(bundle)?;
    let record = FscpV2StoredDeviceRecord {
        device_uuid: active.device_uuid(),
        key_epoch_id: active.key_epoch_id(),
        status: FscpV2StoredDeviceStatus::Active,
        bundle: bundle.clone(),
    };
    store_record(store, owner_user_uuid, &record).await?;
    Ok(record)
}

/// Verify and persist a pending device bundle (approve target only; never
/// usable for handshake).
///
/// # Errors
///
/// [`FscpV2DeviceError::Identity`] for an invalid/v1 bundle and
/// [`FscpV2DeviceError::Storage`] when the store fails.
pub async fn import_pending_device_v2<S>(
    store: &mut S,
    owner_user_uuid: &str,
    bundle: &Value,
) -> Result<FscpV2StoredDeviceRecord, FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let pending = PendingDeviceBundleV2::verify(bundle)?;
    let record = FscpV2StoredDeviceRecord {
        device_uuid: pending.facts().device_uuid,
        key_epoch_id: pending.facts().key_epoch_id,
        status: FscpV2StoredDeviceStatus::Pending,
        bundle: bundle.clone(),
    };
    store_record(store, owner_user_uuid, &record).await?;
    Ok(record)
}

/// Load and re-verify a stored active device bundle.
///
/// # Errors
///
/// [`FscpV2DeviceError::Bundle`] when the stored active bundle no longer
/// verifies, and [`FscpV2DeviceError::Storage`] when the store fails.
pub async fn load_active_device_v2<S>(
    store: &S,
    owner_user_uuid: &str,
    device_uuid: &Uuid,
) -> Result<Option<ActiveDeviceBundleV2>, FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    let Some(record) = store
        .get_device_record(&owner_norm, device_uuid)
        .await
        .map_err(FscpV2DeviceError::Storage)?
    else {
        return Ok(None);
    };
    if record.status != FscpV2StoredDeviceStatus::Active {
        return Ok(None);
    }
    let active = ActiveDeviceBundleV2::verify(&record.bundle)?;
    Ok(Some(active))
}

/// Persist sealed account identity material for an epoch.
///
/// # Errors
///
/// [`FscpV2DeviceError::Storage`] when the store fails or the owner is empty.
pub async fn store_sealed_account_identity_v2<S>(
    store: &mut S,
    owner_user_uuid: &str,
    key_epoch_id: &Uuid,
    sealed: &SealedAccountIdentityV2,
) -> Result<(), FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2DeviceError::Identity(
            fscp_client::v2::DeviceIdentityError::Malformed("owner"),
        ));
    }
    store
        .put_sealed_account_identity(&owner_norm, key_epoch_id, sealed)
        .await
        .map_err(FscpV2DeviceError::Storage)
}

async fn store_record<S>(
    store: &mut S,
    owner_user_uuid: &str,
    record: &FscpV2StoredDeviceRecord,
) -> Result<(), FscpV2DeviceError<S::Error>>
where
    S: FscpV2DeviceStore,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2DeviceError::Identity(
            fscp_client::v2::DeviceIdentityError::Malformed("owner"),
        ));
    }
    store
        .put_device_record(&owner_norm, record)
        .await
        .map_err(FscpV2DeviceError::Storage)
}
