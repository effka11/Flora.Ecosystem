#![forbid(unsafe_code)]
//! Durable sealed storage of the web FCS-2 store (`FCS2-5a` slice 4).
//!
//! Owner: `Flora.Client`. The v2 store ([`super::fscp_v2_store::WebFscpV2Store`]) is a
//! single-realm [`RefCell`](std::cell::RefCell) seam; this module is the durability adapter that
//! keeps the same ports across a reload. It seals the whole v2 state as one `fscp.v2`
//! [`ClientStateEnvelope`] and never writes plaintext private halves to IndexedDB.
//!
//! # Two halves, one seam
//!
//! - [`V2StateSealer`] owns the AEAD and the nonce: production wraps [`WebCryptoAead`] with a
//!   non-extractable AES-256-GCM DEK ([`FSCP_V2_DEK_ID`], separate from the v1 profile DEK);
//!   host tests plug in a deterministic in-memory AEAD.
//! - [`V2StateVault`] owns the envelope slot: production is [`IdbStateStore`] under
//!   [`StateKind::FscpV2`]; host tests plug in a map.
//!
//! [`SealedV2Platform`] composes one sealer with one vault into the object-safe
//! [`V2StatePlatform`] the store holds. The store never names the platform AEAD or the database
//! directly, so the host tests exercise the same `open`/`persist` code the browser runs.
//!
//! # Multi-tab writers
//!
//! The in-memory store is a snapshot: two documents of one origin may open the same slot and
//! then persist stale snapshots. `SealedV2Platform` therefore remembers the stored `revision` it
//! was loaded at (and last wrote) and only writes when the slot is still at that revision; a
//! document that lost the race fails closed with `EnvelopeError::StaleRevision` instead of
//! overwriting the newer state. Production additionally runs the whole read/check/seal/write
//! window under one origin-wide Web Lock (`flora.fscp.v2.<profile>`, see [`super::fscp::with_web_lock`]),
//! so two documents serialize their persists; the stale-revision check still protects hosts
//! without the Web Locks API.
//!
//! # Format
//!
//! The payload is versioned camelCase JSON. Version 5 is
//! `{"version":5,"material":…|null,"sessions":[…],"storedInbound":[…],"ratchetPositions":[…],
//! "outbox":[…],"ownPlaintexts":[…],"devices":[…],"sealedIdentities":[…],
//! "pendingRotation":…|null,"pendingBootstrap":…|null,"appliedEpochs":[…],
//! "revisionPin":…|null,"watermark":…|null,"senderIdentityAnchors":[…],
//! "sessionMetadata":[…]}`; every `sessions[]` entry carries `role`.
//! Version 4 payloads are still read: their sessions carry no `role` and rebuild it from
//! `initiatorDeviceUuid` like the old restore path did.
//! Version 3 payloads are still read: they carry no session metadata (absent or empty).
//! Version 2 payloads are still read: they carry no sender identity anchors (absent or empty).
//! Version 1 payloads are still read: their epoch state and own plaintexts are absent (or empty)
//! and rebuild an empty counterpart. Anchors are public account identity halves, written once and
//! sorted by `(senderUserUuid, keyEpochId)`; session metadata is written once and sorted by
//! `sessionId`. Every byte and secret key is strict unpadded
//! base64url; private halves are deserialized straight into [`Zeroizing`] buffers, so no base64
//! `String` survives in the rebuilt state. An unknown version, an unknown field, a bad key length
//! or a duplicated map key fails closed: the store is never silently reset to empty.
//!
//! # At rest
//!
//! IndexedDB only ever sees the [`ClientStateEnvelope`] — public header plus AEAD ciphertext. The
//! AAD binds `fscp.v2`, the revision, the key id, the normalized owner and the origin namespace, so
//! a swapped or foreign envelope cannot authenticate.

use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use flora_client_fscp::normalize_owner;
use flora_client_fscp::v2::{
    AccountIdentityPublicV2, FSCP_V2_MAX_APPLIED_EPOCHS, FSCP_V2_MAX_DEVICE_RECORDS,
    FSCP_V2_MAX_IDENTITY_ANCHORS, FSCP_V2_MAX_OUTBOX_SENDS, FSCP_V2_MAX_RATCHET_POSITIONS,
    FSCP_V2_MAX_SEALED_IDENTITIES, FSCP_V2_MAX_SESSION_METADATA, FSCP_V2_MAX_STATE_BYTES,
    FSCP_V2_MAX_STORED_INBOUND, FSCP_V2_MAX_STORED_SESSIONS, FscpV2SessionRecordV2,
    FscpV2SessionRole, FscpV2SessionStatus, FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus,
    MessageReplayKeyV2, PersistedOutboundSendV2, RatchetPositionV2, SealedAccountIdentityV2,
    StoredInboundResultV2, decode_base64url_strict_v2, encode_base64url_v2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
use flora_client_fscp::v2_bootstrap::FscpV2PendingBootstrapV2;
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsOwnedV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsOwnedV2,
    FscpV2PreviewKeyPartsOwnedV2,
};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, FscpV2PendingRotationV2, FscpV2RotationEpochMaterialV2,
};
use flora_client_state::{
    Aead, ClientStateEnvelope, EnvelopeError, EnvelopeHeader, StateError, StateKind, StateStore,
    open, seal,
};
use fscp_client::v2::{EpochRotationResetV2, InboundReplayKeysV2};
use fscp_crypto::ed25519::ED25519_SEED_BYTES;
use fscp_crypto::random::SecureRandom;
use fscp_crypto::v2::{
    ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES, ROOT_KEY_BYTES, RootKey, X25519_SECRET_KEY_BYTES,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::fscp::WebSecureRandom;
use super::fscp_v2_store::{
    WebFscpV2State, WebFscpV2StoreError, WebV2OwnPlaintext, WebV2SessionMetadata,
};
use super::state::{WebCryptoAead, WebCryptoError};
use super::state_store::{IdbStateStore, StateStoreError};

/// State kind the durable FCS-2 store is sealed under (`fscp.v2`).
pub const FSCP_V2_KIND: StateKind = StateKind::FscpV2;

/// Stable `key_id` of the v2 DEK; separate from the v1 `fscp-profile-dek-v1`.
pub const FSCP_V2_DEK_ID: &str = "fscp-v2-dek-v1";

/// Format version of the sealed `fscp.v2` payload this build reads and writes.
const STATE_VERSION: u8 = 5;

/// First format version, still readable: it has no epoch state.
const STATE_VERSION_V1: u8 = 1;

/// Second format version, still readable: it has no sender identity anchors.
const STATE_VERSION_V2: u8 = 2;

/// Third format version, still readable: it has no session metadata.
const STATE_VERSION_V3: u8 = 3;

/// Fourth format version, still readable: its sessions carry no explicit role.
const STATE_VERSION_V4: u8 = 4;

/// Upper bound of own sent plaintexts kept for the local sender read path.
pub(super) const FSCP_V2_MAX_OWN_PLAINTEXTS: usize = 256;

/// Length of the wire prefix that indexes an own plaintext record. The first 96 characters of
/// `fscp2:…` carry the envelope id material, so they identify one send without keeping the wire.
pub const FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS: usize = 96;

/// Upper bound of the `createdAt` string of an own plaintext record (§8 timestamp format).
const OWN_PLAINTEXT_CREATED_AT_MAX_CHARS: usize = 64;

/// ML-DSA-65 signing-key seed length (FIPS 204 `ξ`).
const ML_DSA_65_SEED_BYTES: usize = 32;

/// Ed25519 public-key length.
const ED25519_PUBLIC_KEY_BYTES: usize = 32;

/// AES-256-GCM nonce length.
const AES_GCM_NONCE_BYTES: usize = 12;

/// A boxed future borrowing the platform; keeps [`V2StatePlatform`] object-safe.
type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// AEAD half of the durable v2 path: seal/authenticate the `fscp.v2` payload.
///
/// Production implementations hold a non-extractable platform key; host tests hold plain bytes.
pub trait V2StateSealer {
    /// Seal `plaintext` into a fresh `fscp.v2` envelope at `revision` for `account_id`.
    fn seal(
        &self,
        revision: u64,
        account_id: &str,
        plaintext: &[u8],
    ) -> impl Future<Output = Result<ClientStateEnvelope, WebFscpV2StoreError>>;

    /// Authenticate `envelope` and return its plaintext.
    fn open(
        &self,
        envelope: &ClientStateEnvelope,
        account_id: &str,
    ) -> impl Future<Output = Result<Vec<u8>, WebFscpV2StoreError>>;
}

/// Envelope storage half of the durable v2 path.
///
/// Production is IndexedDB (`IdbStateStore`); host tests use an in-memory slot.
pub trait V2StateVault {
    /// Read the stored `fscp.v2` envelope; `None` when the slot is empty.
    fn read(
        &self,
    ) -> impl Future<Output = Result<Option<ClientStateEnvelope>, WebFscpV2StoreError>>;

    /// Persist `envelope`, enforcing the caller's monotonic-revision rule.
    fn write(
        &self,
        envelope: ClientStateEnvelope,
    ) -> impl Future<Output = Result<(), WebFscpV2StoreError>>;
}

/// Object-safe durable platform the store holds: the authenticated payload of one profile/owner.
pub trait V2StatePlatform {
    /// Load and authenticate the payload for `owner_norm`; `None` when nothing is stored.
    fn load<'a>(
        &'a self,
        owner_norm: &'a str,
    ) -> BoxFuture<'a, Result<Option<Vec<u8>>, WebFscpV2StoreError>>;

    /// Seal `plaintext` for `owner_norm` at the next revision and persist it.
    fn store<'a>(
        &'a self,
        owner_norm: &'a str,
        plaintext: &'a [u8],
    ) -> BoxFuture<'a, Result<(), WebFscpV2StoreError>>;
}

/// One sealer and one vault composed into the platform the store consumes.
pub struct SealedV2Platform<S, V> {
    sealer: S,
    vault: V,
    /// Revision the slot held when this platform was loaded or last wrote it.
    last_revision: Cell<u64>,
    /// Origin-wide Web Lock serializing v2 slot writes; `None` for hosts without it.
    lock_name: Option<String>,
}

impl<S, V> SealedV2Platform<S, V> {
    /// Compose a sealer with a vault; the slot is expected to be empty until [`Self::load`].
    #[must_use]
    pub fn new(sealer: S, vault: V) -> Self {
        Self {
            sealer,
            vault,
            last_revision: Cell::new(0),
            lock_name: None,
        }
    }

    /// Serialize every write window of this platform under the origin-wide Web Lock `lock_name`.
    #[must_use]
    fn with_lock(mut self, lock_name: Option<String>) -> Self {
        self.lock_name = lock_name;
        self
    }
}

impl<S, V> SealedV2Platform<S, V>
where
    S: V2StateSealer,
    V: V2StateVault,
{
    /// Read the slot, require it to still be at [`Self::last_revision`], seal the next revision
    /// and write it. A mismatch means another document advanced the slot since this one loaded
    /// or last persisted; the write is refused with [`EnvelopeError::StaleRevision`] instead of
    /// overwriting the newer state. `StaleRevision::found` carries this writer's expected base
    /// revision, not the revision of an incoming envelope.
    async fn store_locked(
        &self,
        owner_norm: &str,
        plaintext: &[u8],
    ) -> Result<(), WebFscpV2StoreError> {
        let expected = self.last_revision.get();
        let (revision, stored_revision) = match self.vault.read().await? {
            None => (1, 0),
            Some(stored) => {
                // Authenticate before bumping: a foreign or corrupt envelope is never
                // overwritten by a fresh revision.
                let opened = self.sealer.open(&stored, owner_norm).await?;
                drop(Zeroizing::new(opened));
                (stored.revision.saturating_add(1), stored.revision)
            }
        };
        if stored_revision != expected {
            return Err(WebFscpV2StoreError::Envelope(
                EnvelopeError::StaleRevision {
                    stored: stored_revision,
                    found: expected,
                },
            ));
        }
        let envelope = self.sealer.seal(revision, owner_norm, plaintext).await?;
        self.vault.write(envelope).await?;
        self.last_revision.set(revision);
        Ok(())
    }
}

impl<S, V> V2StatePlatform for SealedV2Platform<S, V>
where
    S: V2StateSealer + 'static,
    V: V2StateVault + 'static,
{
    fn load<'a>(
        &'a self,
        owner_norm: &'a str,
    ) -> BoxFuture<'a, Result<Option<Vec<u8>>, WebFscpV2StoreError>> {
        Box::pin(async move {
            let Some(envelope) = self.vault.read().await? else {
                self.last_revision.set(0);
                return Ok(None);
            };
            let revision = envelope.revision;
            let plaintext = self.sealer.open(&envelope, owner_norm).await?;
            self.last_revision.set(revision);
            Ok(Some(plaintext))
        })
    }

    fn store<'a>(
        &'a self,
        owner_norm: &'a str,
        plaintext: &'a [u8],
    ) -> BoxFuture<'a, Result<(), WebFscpV2StoreError>> {
        Box::pin(async move {
            with_profile_lock(self.lock_name.as_deref(), || {
                self.store_locked(owner_norm, plaintext)
            })
            .await
        })
    }
}

/// Runs `body` under the v2 slot Web Lock when one is configured and the platform provides it.
async fn with_profile_lock<T, F, Fut>(lock_name: Option<&str>, body: F) -> T
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = T>,
{
    match lock_name {
        Some(name) => super::fscp::with_web_lock(name, body).await,
        None => body().await,
    }
}

/// Origin-wide Web Lock name serializing writes of the v2 slot of `profile_id`; `None` when the
/// profile id cannot name a lock (empty, control characters or too long).
fn v2_lock_name(profile_id: &str) -> Option<String> {
    let id = profile_id.trim();
    if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
        return None;
    }
    Some(format!("flora.fscp.v2.{id}"))
}

/// Production sealer: a non-extractable AES-256-GCM DEK under `fscp.v2`.
#[derive(Debug, Clone)]
pub struct WebCryptoV2Sealer {
    profile_id: String,
}

impl WebCryptoV2Sealer {
    /// Sealer for `profile_id` (the origin namespace of the state database).
    #[must_use]
    pub fn new(profile_id: &str) -> Self {
        Self {
            profile_id: profile_id.to_owned(),
        }
    }

    async fn load_or_create_key(&self) -> Result<web_sys::CryptoKey, WebFscpV2StoreError> {
        let store = IdbStateStore::open(&self.profile_id)
            .await
            .map_err(map_store_error)?;
        store
            .load_or_create_dek(FSCP_V2_DEK_ID)
            .await
            .map_err(map_store_error)
    }
}

impl V2StateSealer for WebCryptoV2Sealer {
    async fn seal(
        &self,
        revision: u64,
        account_id: &str,
        plaintext: &[u8],
    ) -> Result<ClientStateEnvelope, WebFscpV2StoreError> {
        let key = self.load_or_create_key().await?;
        let mut nonce = [0_u8; AES_GCM_NONCE_BYTES];
        WebSecureRandom
            .fill_bytes(&mut nonce)
            .map_err(|error| WebFscpV2StoreError::Persistence(Box::new(error)))?;
        let header = EnvelopeHeader {
            kind: FSCP_V2_KIND,
            revision,
            key_id: FSCP_V2_DEK_ID,
            aead: Aead::Aes256Gcm,
            nonce: &nonce,
            account_id,
            profile_id: &self.profile_id,
        };
        seal(&WebCryptoAead, &key, &header, plaintext)
            .await
            .map_err(map_seal_error)
    }

    async fn open(
        &self,
        envelope: &ClientStateEnvelope,
        account_id: &str,
    ) -> Result<Vec<u8>, WebFscpV2StoreError> {
        let key = self.load_or_create_key().await?;
        open(
            &WebCryptoAead,
            &key,
            FSCP_V2_KIND,
            envelope,
            account_id,
            &self.profile_id,
        )
        .await
        .map_err(map_open_error)
    }
}

/// Production vault: the `fscp.v2` slot of one origin namespace.
#[derive(Debug, Clone)]
pub struct IdbV2Vault {
    profile_id: String,
}

impl IdbV2Vault {
    /// Vault for `profile_id`.
    #[must_use]
    pub fn new(profile_id: &str) -> Self {
        Self {
            profile_id: profile_id.to_owned(),
        }
    }
}

impl V2StateVault for IdbV2Vault {
    async fn read(&self) -> Result<Option<ClientStateEnvelope>, WebFscpV2StoreError> {
        let store = IdbStateStore::open(&self.profile_id)
            .await
            .map_err(map_store_error)?;
        store.read(FSCP_V2_KIND).await.map_err(map_store_error)
    }

    async fn write(&self, envelope: ClientStateEnvelope) -> Result<(), WebFscpV2StoreError> {
        let mut store = IdbStateStore::open(&self.profile_id)
            .await
            .map_err(map_store_error)?;
        store.write(envelope).await.map_err(map_store_error)
    }
}

/// The browser platform: WebCrypto sealer plus the IndexedDB vault of one origin namespace,
/// serialized under the `flora.fscp.v2.<profile>` Web Lock.
#[must_use]
pub fn web_v2_platform(profile_id: &str) -> SealedV2Platform<WebCryptoV2Sealer, IdbV2Vault> {
    SealedV2Platform::new(
        WebCryptoV2Sealer::new(profile_id),
        IdbV2Vault::new(profile_id),
    )
    .with_lock(v2_lock_name(profile_id))
}

/// Remove the sealed `fscp.v2` envelope of `profile_id` from this origin namespace.
///
/// The namespace holds one envelope, AAD-bound to its owner. The host calls this only after
/// opening the durable store for another owner failed (account switch or an unreadable
/// document), so the next `open` starts from an empty store instead of failing forever, like
/// the v1 profile store drops a foreign document on account switch. This is a raw namespace
/// removal, not an owner check: the same-origin trust boundary is recorded in
/// `documents/known/security.md` (`fscp-web-clear-exports`).
#[cfg(target_arch = "wasm32")]
pub async fn clear_v2_store(profile_id: &str) -> Result<(), WebFscpV2StoreError> {
    let lock = v2_lock_name(profile_id);
    with_profile_lock(lock.as_deref(), || async {
        let mut store = IdbStateStore::open(profile_id)
            .await
            .map_err(map_store_error)?;
        store.remove(FSCP_V2_KIND).await.map_err(map_store_error)?;
        Ok::<(), WebFscpV2StoreError>(())
    })
    .await
}

fn map_store_error(error: StateStoreError) -> WebFscpV2StoreError {
    match error {
        StateStoreError::Envelope(inner) => WebFscpV2StoreError::Envelope(inner),
        other => WebFscpV2StoreError::Persistence(Box::new(other)),
    }
}

fn map_seal_error(error: StateError<super::state::WebCryptoError>) -> WebFscpV2StoreError {
    match error {
        StateError::Envelope(inner) => WebFscpV2StoreError::Envelope(inner),
        StateError::Adapter(inner) => WebFscpV2StoreError::Persistence(Box::new(inner)),
    }
}

fn map_open_error(error: StateError<WebCryptoError>) -> WebFscpV2StoreError {
    match error {
        StateError::Envelope(inner) => WebFscpV2StoreError::Envelope(inner),
        // A missing WebCrypto is a platform failure, not a foreign or tampered document: the
        // caller must not treat it as an account switch and wipe a readable store.
        StateError::Adapter(WebCryptoError::Unavailable) => {
            WebFscpV2StoreError::Persistence(Box::new(WebCryptoError::Unavailable))
        }
        StateError::Adapter(_) => WebFscpV2StoreError::Unreadable,
    }
}

// ---------------------------------------------------------------------------
// Sealed payload codec
// ---------------------------------------------------------------------------

/// Versioned camelCase document of the whole v2 store.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedV2StateV2 {
    version: u8,
    material: Option<PersistedMaterialV2>,
    sessions: Vec<PersistedSessionV2>,
    stored_inbound: Vec<PersistedStoredInboundV2>,
    ratchet_positions: Vec<PersistedRatchetPositionV2>,
    outbox: Vec<PersistedOutboundV2>,
    #[serde(default)]
    own_plaintexts: Vec<PersistedOwnPlaintextV2>,
    devices: Vec<PersistedDeviceRecordV2>,
    sealed_identities: Vec<PersistedSealedIdentityV2>,
    #[serde(default)]
    pending_rotation: Option<PersistedPendingRotationV2>,
    #[serde(default)]
    pending_bootstrap: Option<PersistedPendingBootstrapV2>,
    #[serde(default)]
    applied_epochs: Vec<PersistedEpochMaterialV2>,
    #[serde(default)]
    revision_pin: Option<PersistedRevisionPinV2>,
    #[serde(default)]
    watermark: Option<PersistedWatermarkV2>,
    #[serde(default, rename = "senderIdentityAnchors")]
    sender_identity_anchors: Vec<PersistedSenderIdentityAnchorV2>,
    #[serde(default)]
    session_metadata: Vec<PersistedSessionMetadataV2>,
}

/// Private halves of [`FscpV2DeviceMaterialV2`]; all secrets are [`Zeroizing`].
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedMaterialV2 {
    user_uuid: Uuid,
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    signed_pre_key_id: Uuid,
    #[serde(with = "base64_array")]
    identity_dh_secret_key: Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>,
    #[serde(with = "base64_array")]
    signing_ed25519_secret_key: Zeroizing<[u8; ED25519_SEED_BYTES]>,
    #[serde(with = "base64_array")]
    signing_ml_dsa_65_seed: Zeroizing<[u8; ML_DSA_65_SEED_BYTES]>,
    #[serde(with = "base64_array")]
    signed_pre_key_dh_secret_key: Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>,
    #[serde(with = "base64_array")]
    signed_pre_key_ml_kem_seed: Zeroizing<[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]>,
    one_time_pre_keys: Vec<PersistedOneTimePreKeyV2>,
    #[serde(with = "base64_array")]
    account_identity_ed25519_secret_key: Zeroizing<[u8; ED25519_SEED_BYTES]>,
    #[serde(with = "base64_array")]
    account_identity_ml_dsa_65_seed: Zeroizing<[u8; ML_DSA_65_SEED_BYTES]>,
    preview_key: Option<PersistedPreviewKeyV2>,
}

/// One owned one-time pre-key of the sealed material.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedOneTimePreKeyV2 {
    pre_key_id: Uuid,
    #[serde(with = "base64_array")]
    dh_secret_key: Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>,
    #[serde(with = "base64_array")]
    ml_kem_seed: Zeroizing<[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]>,
}

/// Optional preview key of the sealed material.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedPreviewKeyV2 {
    key_id: Uuid,
    #[serde(with = "base64_array")]
    dh_secret_key: Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>,
    #[serde(with = "base64_array")]
    ml_kem_seed: Zeroizing<[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]>,
}

/// One stored inbound replay result.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedStoredInboundV2 {
    message: PersistedMessageKeyV2,
    position: PersistedRatchetPositionV2,
    padded_plaintext: String,
    plaintext_json: String,
    stored_at_unix_seconds: i64,
}

/// `(senderDeviceUuid, messageUuid)` replay key.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedMessageKeyV2 {
    sender_device_uuid: Uuid,
    message_uuid: Uuid,
}

/// `(sessionId, dhPublic, n)` ratchet position.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedRatchetPositionV2 {
    session_id: String,
    #[serde(with = "base64_array")]
    dh_public: Zeroizing<[u8; 32]>,
    n: u32,
}

/// One persisted outbound send.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedOutboundV2 {
    message_uuid: Uuid,
    wire: String,
    created_at: String,
    acknowledged: bool,
}

/// One plaintext this device sent.
///
/// §6.3 does not make the sending device a recipient of its own send and keeps the `bodyKey`
/// local; this record is the sealed copy the reload read path opens instead of the own wire.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedOwnPlaintextV2 {
    message_uuid: Uuid,
    conversation_uuid: Uuid,
    wire_prefix: String,
    created_at: String,
    plaintext: serde_json::Value,
}

/// One persisted device bundle record.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedDeviceRecordV2 {
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    status: PersistedDeviceStatusV2,
    bundle: serde_json::Value,
}

/// Wire lifecycle of a stored device record.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum PersistedDeviceStatusV2 {
    Pending,
    Active,
    Revoked,
}

/// One persisted directed-session snapshot.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedSessionV2 {
    session_id: String,
    own_device_uuid: Uuid,
    /// Direction of this side; absent in version 4 and older payloads.
    #[serde(default)]
    role: Option<PersistedSessionRoleV2>,
    state: serde_json::Value,
    status: PersistedSessionStatusV2,
    consecutive_key_mismatches: u8,
}

/// Wire direction of a persisted session.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum PersistedSessionRoleV2 {
    Initiator,
    Responder,
}

/// Wire lifecycle of a persisted session.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum PersistedSessionStatusV2 {
    Ready,
    CompromisedLocal,
}

/// One host-sealed account identity blob.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedSealedIdentityV2 {
    key_epoch_id: Uuid,
    #[serde(with = "base64_bytes")]
    sealed: Vec<u8>,
}

/// Private material of one applied epoch.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedEpochMaterialV2 {
    key_epoch_id: Uuid,
    #[serde(with = "base64_array")]
    root_key: Zeroizing<[u8; ROOT_KEY_BYTES]>,
    #[serde(with = "base64_bytes")]
    ed25519_public_key: Vec<u8>,
    #[serde(with = "base64_bytes")]
    ml_dsa_65_public_key: Vec<u8>,
    #[serde(with = "base64_secret_bytes")]
    ed25519_private_key: Zeroizing<Vec<u8>>,
    #[serde(with = "base64_secret_bytes")]
    ml_dsa_65_private_key: Zeroizing<Vec<u8>>,
}

/// Client revision pin of one primary epoch.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedRevisionPinV2 {
    primary_key_epoch_id: Uuid,
    backup_revision: u64,
    recovery_revision: u64,
    epoch_set_revision: u64,
}

/// Server watermark of one primary epoch.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedWatermarkV2 {
    primary_key_epoch_id: Uuid,
    last_backup_revision: u64,
    last_recovery_revision: u64,
}

/// Local reset plan of one rotation.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedEpochResetV2 {
    previous_primary_key_epoch_id: Uuid,
    new_key_epoch_id: Uuid,
    backup_watermark: PersistedWatermarkV2,
    revision_pin: PersistedRevisionPinV2,
}

/// One rotation persisted before the first `POST .../epochs`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedPendingRotationV2 {
    new_key_epoch_id: Uuid,
    idempotency_key: Uuid,
    body: serde_json::Value,
    reset: PersistedEpochResetV2,
    new_device: PersistedDeviceRecordV2,
    epoch_material: PersistedEpochMaterialV2,
}

/// One stored session's DM binding metadata (§10.1 `conversationSessions`).
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedSessionMetadataV2 {
    session_id: String,
    conversation_uuid: Uuid,
    peer_user_uuid: Uuid,
    peer_device_uuid: Uuid,
}

/// Public account identity a sender presented for one `(senderUserUuid, keyEpochId)`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedSenderIdentityAnchorV2 {
    sender_user_uuid: Uuid,
    key_epoch_id: Uuid,
    #[serde(with = "base64_bytes")]
    ed25519_public_key_base64_url: Vec<u8>,
    #[serde(with = "base64_bytes")]
    ml_dsa_65_public_key_base64_url: Vec<u8>,
}

/// One bootstrap persisted before the first `POST .../epochs`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedPendingBootstrapV2 {
    new_key_epoch_id: Uuid,
    idempotency_key: Uuid,
    body: serde_json::Value,
    new_device: PersistedDeviceRecordV2,
    epoch_material: PersistedEpochMaterialV2,
    revision_pin: PersistedRevisionPinV2,
    backup_watermark: PersistedWatermarkV2,
}

/// Strict unpadded base64url for a fixed-size secret array.
mod base64_array {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use zeroize::Zeroizing;

    use super::{decode_base64url_strict_v2, encode_base64url_v2};

    pub fn serialize<const N: usize, S>(
        value: &Zeroizing<[u8; N]>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&encode_base64url_v2(&value[..]))
    }

    pub fn deserialize<'de, const N: usize, D>(
        deserializer: D,
    ) -> Result<Zeroizing<[u8; N]>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Zeroizing::new(String::deserialize(deserializer)?);
        let decoded =
            Zeroizing::new(decode_base64url_strict_v2(&raw).map_err(serde::de::Error::custom)?);
        let bytes: [u8; N] = decoded
            .as_slice()
            .try_into()
            .map_err(|_| serde::de::Error::custom("FCS-2 v2 state: wrong secret length"))?;
        Ok(Zeroizing::new(bytes))
    }
}

/// Strict unpadded base64url for a byte string.
mod base64_bytes {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use zeroize::Zeroizing;

    use super::{decode_base64url_strict_v2, encode_base64url_v2};

    pub fn serialize<S>(value: &[u8], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&encode_base64url_v2(value))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Zeroizing::new(String::deserialize(deserializer)?);
        decode_base64url_strict_v2(&raw).map_err(serde::de::Error::custom)
    }
}

/// Strict unpadded base64url for a secret byte string; the decoded buffer zeroizes on drop.
mod base64_secret_bytes {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use zeroize::Zeroizing;

    use super::{decode_base64url_strict_v2, encode_base64url_v2};

    pub fn serialize<S>(value: &Zeroizing<Vec<u8>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&encode_base64url_v2(value.as_slice()))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Zeroizing<Vec<u8>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Zeroizing::new(String::deserialize(deserializer)?);
        decode_base64url_strict_v2(&raw)
            .map(Zeroizing::new)
            .map_err(serde::de::Error::custom)
    }
}

impl PersistedMaterialV2 {
    fn from_owned(parts: FscpV2DeviceMaterialPartsOwnedV2) -> Self {
        Self {
            user_uuid: parts.user_uuid,
            device_uuid: parts.device_uuid,
            key_epoch_id: parts.key_epoch_id,
            signed_pre_key_id: parts.signed_pre_key_id,
            identity_dh_secret_key: parts.identity_dh_secret_key,
            signing_ed25519_secret_key: parts.signing_ed25519_secret_key,
            signing_ml_dsa_65_seed: parts.signing_ml_dsa_65_seed,
            signed_pre_key_dh_secret_key: parts.signed_pre_key_dh_secret_key,
            signed_pre_key_ml_kem_seed: parts.signed_pre_key_ml_kem_seed,
            one_time_pre_keys: parts
                .one_time_pre_keys
                .into_iter()
                .map(PersistedOneTimePreKeyV2::from_owned)
                .collect(),
            account_identity_ed25519_secret_key: parts.account_identity_ed25519_secret_key,
            account_identity_ml_dsa_65_seed: parts.account_identity_ml_dsa_65_seed,
            preview_key: parts.preview_key.map(PersistedPreviewKeyV2::from_owned),
        }
    }

    fn into_owned(self) -> FscpV2DeviceMaterialPartsOwnedV2 {
        FscpV2DeviceMaterialPartsOwnedV2 {
            user_uuid: self.user_uuid,
            device_uuid: self.device_uuid,
            key_epoch_id: self.key_epoch_id,
            signed_pre_key_id: self.signed_pre_key_id,
            identity_dh_secret_key: self.identity_dh_secret_key,
            signing_ed25519_secret_key: self.signing_ed25519_secret_key,
            signing_ml_dsa_65_seed: self.signing_ml_dsa_65_seed,
            signed_pre_key_dh_secret_key: self.signed_pre_key_dh_secret_key,
            signed_pre_key_ml_kem_seed: self.signed_pre_key_ml_kem_seed,
            one_time_pre_keys: self
                .one_time_pre_keys
                .into_iter()
                .map(PersistedOneTimePreKeyV2::into_owned)
                .collect(),
            account_identity_ed25519_secret_key: self.account_identity_ed25519_secret_key,
            account_identity_ml_dsa_65_seed: self.account_identity_ml_dsa_65_seed,
            preview_key: self.preview_key.map(PersistedPreviewKeyV2::into_owned),
        }
    }
}

impl PersistedOneTimePreKeyV2 {
    fn from_owned(parts: FscpV2OneTimePreKeyPartsOwnedV2) -> Self {
        Self {
            pre_key_id: parts.pre_key_id,
            dh_secret_key: parts.dh_secret_key,
            ml_kem_seed: parts.ml_kem_seed,
        }
    }

    fn into_owned(self) -> FscpV2OneTimePreKeyPartsOwnedV2 {
        FscpV2OneTimePreKeyPartsOwnedV2 {
            pre_key_id: self.pre_key_id,
            dh_secret_key: self.dh_secret_key,
            ml_kem_seed: self.ml_kem_seed,
        }
    }
}

impl PersistedPreviewKeyV2 {
    fn from_owned(parts: FscpV2PreviewKeyPartsOwnedV2) -> Self {
        Self {
            key_id: parts.key_id,
            dh_secret_key: parts.dh_secret_key,
            ml_kem_seed: parts.ml_kem_seed,
        }
    }

    fn into_owned(self) -> FscpV2PreviewKeyPartsOwnedV2 {
        FscpV2PreviewKeyPartsOwnedV2 {
            key_id: self.key_id,
            dh_secret_key: self.dh_secret_key,
            ml_kem_seed: self.ml_kem_seed,
        }
    }
}

impl PersistedEpochMaterialV2 {
    fn from_material(material: &FscpV2RotationEpochMaterialV2) -> Self {
        Self {
            key_epoch_id: material.key_epoch_id,
            root_key: Zeroizing::new(*material.root_key.as_bytes()),
            ed25519_public_key: material.ed25519_public_key.to_vec(),
            ml_dsa_65_public_key: material.ml_dsa_65_public_key.clone(),
            ed25519_private_key: Zeroizing::new(material.ed25519_private_key().to_vec()),
            ml_dsa_65_private_key: Zeroizing::new(material.ml_dsa_65_private_key().to_vec()),
        }
    }

    fn into_material(self) -> Result<FscpV2RotationEpochMaterialV2, WebFscpV2StoreError> {
        if self.ed25519_public_key.len() != 32 {
            return Err(WebFscpV2StoreError::Corrupt);
        }
        FscpV2RotationEpochMaterialV2::new(
            self.key_epoch_id,
            RootKey::from_bytes(*self.root_key),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: self.ed25519_private_key.as_slice(),
                ml_dsa65_private_key: self.ml_dsa_65_private_key.as_slice(),
                ed25519_public_key: &self.ed25519_public_key,
                ml_dsa65_public_key: &self.ml_dsa_65_public_key,
            },
        )
        .map_err(|_| WebFscpV2StoreError::Corrupt)
    }
}

impl PersistedRevisionPinV2 {
    fn from_pin(pin: &BackupRevisionPinV2) -> Self {
        Self {
            primary_key_epoch_id: pin.primary_key_epoch_id,
            backup_revision: pin.backup_revision,
            recovery_revision: pin.recovery_revision,
            epoch_set_revision: pin.epoch_set_revision,
        }
    }

    fn into_pin(self) -> BackupRevisionPinV2 {
        BackupRevisionPinV2 {
            primary_key_epoch_id: self.primary_key_epoch_id,
            backup_revision: self.backup_revision,
            recovery_revision: self.recovery_revision,
            epoch_set_revision: self.epoch_set_revision,
        }
    }
}

impl PersistedWatermarkV2 {
    fn from_watermark(watermark: &BackupWatermarkV2) -> Self {
        Self {
            primary_key_epoch_id: watermark.primary_key_epoch_id,
            last_backup_revision: watermark.last_backup_revision,
            last_recovery_revision: watermark.last_recovery_revision,
        }
    }

    fn into_watermark(self) -> BackupWatermarkV2 {
        BackupWatermarkV2 {
            primary_key_epoch_id: self.primary_key_epoch_id,
            last_backup_revision: self.last_backup_revision,
            last_recovery_revision: self.last_recovery_revision,
        }
    }
}

impl PersistedEpochResetV2 {
    fn from_reset(reset: &EpochRotationResetV2) -> Self {
        Self {
            previous_primary_key_epoch_id: reset.previous_primary_key_epoch_id,
            new_key_epoch_id: reset.new_key_epoch_id,
            backup_watermark: PersistedWatermarkV2::from_watermark(&reset.backup_watermark),
            revision_pin: PersistedRevisionPinV2::from_pin(&reset.revision_pin),
        }
    }

    fn into_reset(self) -> EpochRotationResetV2 {
        EpochRotationResetV2 {
            previous_primary_key_epoch_id: self.previous_primary_key_epoch_id,
            new_key_epoch_id: self.new_key_epoch_id,
            backup_watermark: self.backup_watermark.into_watermark(),
            revision_pin: self.revision_pin.into_pin(),
        }
    }
}

impl PersistedPendingRotationV2 {
    fn from_pending(pending: &FscpV2PendingRotationV2) -> Result<Self, WebFscpV2StoreError> {
        Ok(Self {
            new_key_epoch_id: pending.new_key_epoch_id,
            idempotency_key: pending.idempotency_key,
            body: pending.body.clone(),
            reset: PersistedEpochResetV2::from_reset(&pending.reset),
            new_device: PersistedDeviceRecordV2::from_record(&pending.new_device)?,
            epoch_material: PersistedEpochMaterialV2::from_material(&pending.epoch_material),
        })
    }

    fn into_pending(self) -> Result<FscpV2PendingRotationV2, WebFscpV2StoreError> {
        if self.reset.new_key_epoch_id != self.new_key_epoch_id
            || self.reset.previous_primary_key_epoch_id == self.reset.new_key_epoch_id
            || self.new_device.key_epoch_id != self.new_key_epoch_id
            || self.epoch_material.key_epoch_id != self.new_key_epoch_id
        {
            return Err(WebFscpV2StoreError::Corrupt);
        }
        let new_device = self.new_device.into_record();
        let epoch_material = self.epoch_material.into_material()?;
        Ok(FscpV2PendingRotationV2 {
            new_key_epoch_id: self.new_key_epoch_id,
            idempotency_key: self.idempotency_key,
            body: self.body,
            reset: self.reset.into_reset(),
            new_device,
            epoch_material,
        })
    }
}

impl PersistedPendingBootstrapV2 {
    fn from_pending(pending: &FscpV2PendingBootstrapV2) -> Result<Self, WebFscpV2StoreError> {
        Ok(Self {
            new_key_epoch_id: pending.new_key_epoch_id,
            idempotency_key: pending.idempotency_key,
            body: pending.body.clone(),
            new_device: PersistedDeviceRecordV2::from_record(&pending.new_device)?,
            epoch_material: PersistedEpochMaterialV2::from_material(&pending.epoch_material),
            revision_pin: PersistedRevisionPinV2::from_pin(&pending.revision_pin),
            backup_watermark: PersistedWatermarkV2::from_watermark(&pending.backup_watermark),
        })
    }

    fn into_pending(self) -> Result<FscpV2PendingBootstrapV2, WebFscpV2StoreError> {
        if self.new_device.key_epoch_id != self.new_key_epoch_id
            || self.epoch_material.key_epoch_id != self.new_key_epoch_id
            || self.revision_pin.primary_key_epoch_id != self.new_key_epoch_id
            || self.backup_watermark.primary_key_epoch_id != self.new_key_epoch_id
        {
            return Err(WebFscpV2StoreError::Corrupt);
        }
        let new_device = self.new_device.into_record();
        let epoch_material = self.epoch_material.into_material()?;
        Ok(FscpV2PendingBootstrapV2 {
            new_key_epoch_id: self.new_key_epoch_id,
            idempotency_key: self.idempotency_key,
            body: self.body,
            new_device,
            epoch_material,
            revision_pin: self.revision_pin.into_pin(),
            backup_watermark: self.backup_watermark.into_watermark(),
        })
    }
}

impl PersistedSenderIdentityAnchorV2 {
    fn from_anchor(
        (sender_user_uuid, key_epoch_id): (Uuid, Uuid),
        identity: &AccountIdentityPublicV2,
    ) -> Self {
        Self {
            sender_user_uuid,
            key_epoch_id,
            ed25519_public_key_base64_url: identity.ed25519_public_key().to_vec(),
            ml_dsa_65_public_key_base64_url: identity.ml_dsa_65_public_key().to_vec(),
        }
    }

    fn into_anchor(self) -> Result<((Uuid, Uuid), AccountIdentityPublicV2), WebFscpV2StoreError> {
        let ed25519_public_key: [u8; ED25519_PUBLIC_KEY_BYTES] = self
            .ed25519_public_key_base64_url
            .as_slice()
            .try_into()
            .map_err(|_| WebFscpV2StoreError::Corrupt)?;
        let identity = AccountIdentityPublicV2::from_public_keys(
            ed25519_public_key,
            self.ml_dsa_65_public_key_base64_url,
        )
        .map_err(|_| WebFscpV2StoreError::Corrupt)?;
        Ok(((self.sender_user_uuid, self.key_epoch_id), identity))
    }
}

/// Serialize the whole store into the sealed payload.
///
/// A state outside the persisted count bounds or an encoded document above
/// [`FSCP_V2_MAX_STATE_BYTES`] is refused with [`WebFscpV2StoreError::Serialization`], so an
/// oversized state can never be persisted into a document that decoding would reject.
pub(super) fn encode_state(
    state: &WebFscpV2State,
) -> Result<Zeroizing<String>, WebFscpV2StoreError> {
    if !state_counts_within_bounds(state) {
        return Err(WebFscpV2StoreError::Serialization);
    }
    let persisted = PersistedV2StateV2 {
        version: STATE_VERSION,
        material: state
            .device_material
            .as_ref()
            .map(|material| PersistedMaterialV2::from_owned(material.export_parts())),
        sessions: state
            .sessions
            .values()
            .map(PersistedSessionV2::from_record)
            .collect::<Result<_, _>>()?,
        stored_inbound: state
            .stored_inbound
            .values()
            .map(PersistedStoredInboundV2::from_record)
            .collect(),
        ratchet_positions: state
            .ratchet_positions
            .iter()
            .map(PersistedRatchetPositionV2::from_position)
            .collect(),
        outbox: state
            .outbox
            .values()
            .map(PersistedOutboundV2::from_record)
            .collect(),
        // `BTreeMap` order is ascending `messageUuid`, the order the decoder demands.
        own_plaintexts: state
            .own_plaintexts
            .values()
            .map(PersistedOwnPlaintextV2::from_record)
            .collect(),
        devices: state
            .devices
            .values()
            .map(PersistedDeviceRecordV2::from_record)
            .collect::<Result<_, _>>()?,
        sealed_identities: state
            .sealed_identities
            .iter()
            .map(|(key_epoch_id, sealed)| PersistedSealedIdentityV2 {
                key_epoch_id: *key_epoch_id,
                sealed: sealed.as_bytes().to_vec(),
            })
            .collect(),
        pending_rotation: state
            .pending_rotation
            .as_ref()
            .map(PersistedPendingRotationV2::from_pending)
            .transpose()?,
        pending_bootstrap: state
            .pending_bootstrap
            .as_ref()
            .map(PersistedPendingBootstrapV2::from_pending)
            .transpose()?,
        applied_epochs: state
            .applied_epochs
            .values()
            .map(PersistedEpochMaterialV2::from_material)
            .collect(),
        revision_pin: state
            .revision_pin
            .as_ref()
            .map(PersistedRevisionPinV2::from_pin),
        watermark: state
            .watermark
            .as_ref()
            .map(PersistedWatermarkV2::from_watermark),
        // `BTreeMap` order is ascending `(senderUserUuid, keyEpochId)`, the order the encoder must
        // write for a deterministic payload.
        sender_identity_anchors: state
            .identity_anchors
            .iter()
            .map(|(key, identity)| PersistedSenderIdentityAnchorV2::from_anchor(*key, identity))
            .collect(),
        session_metadata: state
            .session_metadata
            .iter()
            .map(|(session_id, metadata)| PersistedSessionMetadataV2 {
                session_id: session_id.clone(),
                conversation_uuid: metadata.conversation_uuid,
                peer_user_uuid: metadata.peer_user_uuid,
                peer_device_uuid: metadata.peer_device_uuid,
            })
            .collect(),
    };
    let encoded =
        serde_json::to_string(&persisted).map_err(|_| WebFscpV2StoreError::Serialization)?;
    if !state_bytes_within_bounds(encoded.len()) {
        return Err(WebFscpV2StoreError::Serialization);
    }
    Ok(Zeroizing::new(encoded))
}

/// Whether a payload fits the persisted state byte bound; checked before any JSON parsing so a
/// huge document is refused without being materialized.
fn state_bytes_within_bounds(len: usize) -> bool {
    len <= FSCP_V2_MAX_STATE_BYTES
}

/// Whether every collection of `state` fits its persisted count bound.
fn state_counts_within_bounds(state: &WebFscpV2State) -> bool {
    state.sessions.len() <= FSCP_V2_MAX_STORED_SESSIONS
        && state.stored_inbound.len() <= FSCP_V2_MAX_STORED_INBOUND
        && state.ratchet_positions.len() <= FSCP_V2_MAX_RATCHET_POSITIONS
        && state.outbox.len() <= FSCP_V2_MAX_OUTBOX_SENDS
        && state.own_plaintexts.len() <= FSCP_V2_MAX_OWN_PLAINTEXTS
        && state.devices.len() <= FSCP_V2_MAX_DEVICE_RECORDS
        && state.sealed_identities.len() <= FSCP_V2_MAX_SEALED_IDENTITIES
        && state.applied_epochs.len() <= FSCP_V2_MAX_APPLIED_EPOCHS
        && state.identity_anchors.len() <= FSCP_V2_MAX_IDENTITY_ANCHORS
        && state.session_metadata.len() <= FSCP_V2_MAX_SESSION_METADATA
}

/// Whether every collection of a decoded document fits its persisted count bound.
fn persisted_counts_within_bounds(persisted: &PersistedV2StateV2) -> bool {
    persisted.sessions.len() <= FSCP_V2_MAX_STORED_SESSIONS
        && persisted.stored_inbound.len() <= FSCP_V2_MAX_STORED_INBOUND
        && persisted.ratchet_positions.len() <= FSCP_V2_MAX_RATCHET_POSITIONS
        && persisted.outbox.len() <= FSCP_V2_MAX_OUTBOX_SENDS
        && persisted.own_plaintexts.len() <= FSCP_V2_MAX_OWN_PLAINTEXTS
        && persisted.devices.len() <= FSCP_V2_MAX_DEVICE_RECORDS
        && persisted.sealed_identities.len() <= FSCP_V2_MAX_SEALED_IDENTITIES
        && persisted.applied_epochs.len() <= FSCP_V2_MAX_APPLIED_EPOCHS
        && persisted.sender_identity_anchors.len() <= FSCP_V2_MAX_IDENTITY_ANCHORS
        && persisted.session_metadata.len() <= FSCP_V2_MAX_SESSION_METADATA
}

/// Rebuild the store from the sealed payload, failing closed on any unknown shape or an
/// out-of-bounds document.
pub(super) fn decode_state(
    plaintext: &[u8],
    owner_norm: &str,
) -> Result<WebFscpV2State, WebFscpV2StoreError> {
    if !state_bytes_within_bounds(plaintext.len()) {
        return Err(WebFscpV2StoreError::Corrupt);
    }
    let persisted: PersistedV2StateV2 =
        serde_json::from_slice(plaintext).map_err(|_| WebFscpV2StoreError::Corrupt)?;
    if !matches!(
        persisted.version,
        STATE_VERSION_V1 | STATE_VERSION_V2 | STATE_VERSION_V3 | STATE_VERSION_V4 | STATE_VERSION
    ) {
        return Err(WebFscpV2StoreError::UnsupportedVersion {
            found: persisted.version,
        });
    }
    // Version 1 has no epoch state and no anchors: every field added in a later version must be
    // absent or empty, and anything else is a forged shape hidden behind the old version number.
    if persisted.version == STATE_VERSION_V1
        && (persisted.pending_rotation.is_some()
            || persisted.pending_bootstrap.is_some()
            || !persisted.applied_epochs.is_empty()
            || persisted.revision_pin.is_some()
            || persisted.watermark.is_some()
            || !persisted.own_plaintexts.is_empty()
            || !persisted.sender_identity_anchors.is_empty()
            || !persisted.session_metadata.is_empty())
    {
        return Err(WebFscpV2StoreError::Corrupt);
    }
    // Version 2 added the epoch state and own plaintexts but not the anchors.
    if persisted.version == STATE_VERSION_V2
        && (!persisted.sender_identity_anchors.is_empty() || !persisted.session_metadata.is_empty())
    {
        return Err(WebFscpV2StoreError::Corrupt);
    }
    // Version 3 added the anchors but not the session metadata.
    if persisted.version == STATE_VERSION_V3 && !persisted.session_metadata.is_empty() {
        return Err(WebFscpV2StoreError::Corrupt);
    }
    // Version 4 added the session metadata but not the explicit session role: a role hidden
    // behind an older version number is a forged shape.
    if persisted.version <= STATE_VERSION_V4
        && persisted
            .sessions
            .iter()
            .any(|session| session.role.is_some())
    {
        return Err(WebFscpV2StoreError::Corrupt);
    }
    if !persisted_counts_within_bounds(&persisted) {
        return Err(WebFscpV2StoreError::Corrupt);
    }

    let mut state = WebFscpV2State::default();

    if let Some(material) = persisted.material {
        let material = FscpV2DeviceMaterialV2::from_owned_parts(material.into_owned())?;
        if normalize_owner(&material.user_uuid().to_string()) != owner_norm {
            return Err(WebFscpV2StoreError::ForeignOwner);
        }
        state.device_material = Some(Rc::new(material));
    }

    for session in persisted.sessions {
        let key = session.session_id.clone();
        if state.sessions.insert(key, session.into_record()).is_some() {
            return Err(WebFscpV2StoreError::Corrupt);
        }
    }

    for stored in persisted.stored_inbound {
        let record = stored.into_record();
        state.ratchet_positions.insert(record.keys.position.clone());
        if state
            .stored_inbound
            .insert(record.keys.message, record)
            .is_some()
        {
            return Err(WebFscpV2StoreError::Corrupt);
        }
    }

    for position in persisted.ratchet_positions {
        // Positions are a set and a stored inbound result already consumes its own position; a
        // repeated entry is redundant, not a conflict.
        state.ratchet_positions.insert(position.into_position());
    }

    for outbound in persisted.outbox {
        let record = outbound.into_record();
        if state.outbox.insert(record.message_uuid, record).is_some() {
            return Err(WebFscpV2StoreError::Corrupt);
        }
    }

    let mut previous_message: Option<Uuid> = None;
    for own in persisted.own_plaintexts {
        let record = own.into_record()?;
        // Ascending `messageUuid` on the way out, strictly ascending on the way back: a duplicate
        // or a reordered entry is not the shape this build wrote.
        if previous_message.is_some_and(|previous| record.message_uuid <= previous) {
            return Err(WebFscpV2StoreError::Corrupt);
        }
        previous_message = Some(record.message_uuid);
        state.own_plaintexts.insert(record.message_uuid, record);
    }

    for device in persisted.devices {
        let record = device.into_record();
        if state.devices.insert(record.device_uuid, record).is_some() {
            return Err(WebFscpV2StoreError::Corrupt);
        }
    }

    for identity in persisted.sealed_identities {
        let key_epoch_id = identity.key_epoch_id;
        if state
            .sealed_identities
            .insert(
                key_epoch_id,
                SealedAccountIdentityV2::from_host_sealed(identity.sealed),
            )
            .is_some()
        {
            return Err(WebFscpV2StoreError::Corrupt);
        }
    }

    let mut previous_epoch: Option<Uuid> = None;
    for entry in persisted.applied_epochs {
        let material = entry.into_material()?;
        let key_epoch_id = material.key_epoch_id;
        // The entries are written by `BTreeMap` order and must come back strictly ascending: a
        // duplicate or a reordered entry is not the shape this build wrote.
        if previous_epoch.is_some_and(|previous| key_epoch_id <= previous) {
            return Err(WebFscpV2StoreError::Corrupt);
        }
        previous_epoch = Some(key_epoch_id);
        state.applied_epochs.insert(key_epoch_id, material);
    }

    if let Some(pending) = persisted.pending_rotation {
        state.pending_rotation = Some(pending.into_pending()?);
    }
    if let Some(pending) = persisted.pending_bootstrap {
        state.pending_bootstrap = Some(pending.into_pending()?);
    }
    state.revision_pin = persisted.revision_pin.map(PersistedRevisionPinV2::into_pin);
    state.watermark = persisted
        .watermark
        .map(PersistedWatermarkV2::into_watermark);

    for anchor in persisted.sender_identity_anchors {
        let (key, identity) = anchor.into_anchor()?;
        if state.identity_anchors.insert(key, identity).is_some() {
            return Err(WebFscpV2StoreError::Corrupt);
        }
    }

    let mut previous_session_id: Option<String> = None;
    for metadata in persisted.session_metadata {
        let session_id = metadata.session_id;
        if previous_session_id
            .as_deref()
            .is_some_and(|previous| session_id.as_str() <= previous)
        {
            return Err(WebFscpV2StoreError::Corrupt);
        }
        if !state.sessions.contains_key(&session_id) {
            return Err(WebFscpV2StoreError::Corrupt);
        }
        previous_session_id = Some(session_id.clone());
        state.session_metadata.insert(
            session_id,
            WebV2SessionMetadata {
                conversation_uuid: metadata.conversation_uuid,
                peer_user_uuid: metadata.peer_user_uuid,
                peer_device_uuid: metadata.peer_device_uuid,
            },
        );
    }

    Ok(state)
}

impl PersistedStoredInboundV2 {
    fn from_record(record: &StoredInboundResultV2) -> Self {
        Self {
            message: PersistedMessageKeyV2 {
                sender_device_uuid: record.keys.message.sender_device_uuid,
                message_uuid: record.keys.message.message_uuid,
            },
            position: PersistedRatchetPositionV2::from_position(&record.keys.position),
            padded_plaintext: record.padded_plaintext.clone(),
            plaintext_json: record.plaintext_json.clone(),
            stored_at_unix_seconds: record.stored_at_unix_seconds,
        }
    }

    fn into_record(self) -> StoredInboundResultV2 {
        StoredInboundResultV2 {
            keys: InboundReplayKeysV2 {
                message: MessageReplayKeyV2::new(
                    self.message.sender_device_uuid,
                    self.message.message_uuid,
                ),
                position: self.position.into_position(),
            },
            padded_plaintext: self.padded_plaintext,
            plaintext_json: self.plaintext_json,
            stored_at_unix_seconds: self.stored_at_unix_seconds,
        }
    }
}

impl PersistedRatchetPositionV2 {
    fn from_position(position: &RatchetPositionV2) -> Self {
        Self {
            session_id: position.session_id.clone(),
            dh_public: Zeroizing::new(position.dh_public),
            n: position.n,
        }
    }

    fn into_position(self) -> RatchetPositionV2 {
        RatchetPositionV2 {
            session_id: self.session_id,
            dh_public: *self.dh_public,
            n: self.n,
        }
    }
}

impl PersistedOutboundV2 {
    fn from_record(record: &PersistedOutboundSendV2) -> Self {
        Self {
            message_uuid: record.message_uuid,
            wire: record.wire.clone(),
            created_at: record.created_at.clone(),
            acknowledged: record.acknowledged,
        }
    }

    fn into_record(self) -> PersistedOutboundSendV2 {
        PersistedOutboundSendV2 {
            message_uuid: self.message_uuid,
            wire: self.wire,
            created_at: self.created_at,
            acknowledged: self.acknowledged,
        }
    }
}

impl PersistedOwnPlaintextV2 {
    fn from_record(record: &WebV2OwnPlaintext) -> Self {
        Self {
            message_uuid: record.message_uuid,
            conversation_uuid: record.conversation_uuid,
            wire_prefix: record.wire_prefix.clone(),
            created_at: record.created_at.clone(),
            plaintext: record.plaintext.clone(),
        }
    }

    fn into_record(self) -> Result<WebV2OwnPlaintext, WebFscpV2StoreError> {
        // The shape this build writes, or nothing: a wrong-length index, an empty or oversized
        // timestamp and a non-object plaintext are not records the sender path can serve.
        if self.wire_prefix.chars().count() != FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS
            || self.created_at.is_empty()
            || self.created_at.chars().count() > OWN_PLAINTEXT_CREATED_AT_MAX_CHARS
            || !self.plaintext.is_object()
        {
            return Err(WebFscpV2StoreError::Corrupt);
        }
        Ok(WebV2OwnPlaintext {
            message_uuid: self.message_uuid,
            conversation_uuid: self.conversation_uuid,
            wire_prefix: self.wire_prefix,
            created_at: self.created_at,
            plaintext: self.plaintext,
        })
    }
}

impl PersistedDeviceRecordV2 {
    fn from_record(record: &FscpV2StoredDeviceRecord) -> Result<Self, WebFscpV2StoreError> {
        Ok(Self {
            device_uuid: record.device_uuid,
            key_epoch_id: record.key_epoch_id,
            status: PersistedDeviceStatusV2::from_status(record.status)?,
            bundle: record.bundle.clone(),
        })
    }

    fn into_record(self) -> FscpV2StoredDeviceRecord {
        FscpV2StoredDeviceRecord {
            device_uuid: self.device_uuid,
            key_epoch_id: self.key_epoch_id,
            status: self.status.into_status(),
            bundle: self.bundle,
        }
    }
}

impl PersistedDeviceStatusV2 {
    fn from_status(status: FscpV2StoredDeviceStatus) -> Result<Self, WebFscpV2StoreError> {
        match status {
            FscpV2StoredDeviceStatus::Pending => Ok(Self::Pending),
            FscpV2StoredDeviceStatus::Active => Ok(Self::Active),
            FscpV2StoredDeviceStatus::Revoked => Ok(Self::Revoked),
            // `FscpV2StoredDeviceStatus` is `#[non_exhaustive]`: a future lifecycle this format
            // does not name must not be persisted under a known value.
            _ => Err(WebFscpV2StoreError::Serialization),
        }
    }

    fn into_status(self) -> FscpV2StoredDeviceStatus {
        match self {
            Self::Pending => FscpV2StoredDeviceStatus::Pending,
            Self::Active => FscpV2StoredDeviceStatus::Active,
            Self::Revoked => FscpV2StoredDeviceStatus::Revoked,
        }
    }
}

impl PersistedSessionV2 {
    fn from_record(record: &FscpV2SessionRecordV2) -> Result<Self, WebFscpV2StoreError> {
        Ok(Self {
            session_id: record.session_id.clone(),
            own_device_uuid: record.own_device_uuid,
            role: Some(PersistedSessionRoleV2::from_role(record.role)?),
            state: record.state.clone(),
            status: PersistedSessionStatusV2::from_status(record.status)?,
            consecutive_key_mismatches: record.consecutive_key_mismatches,
        })
    }

    fn into_record(self) -> FscpV2SessionRecordV2 {
        let role = self
            .role
            .map(PersistedSessionRoleV2::into_role)
            .unwrap_or_else(|| {
                // Version 4 and older: the direction was inferred from the initiator device id.
                match self
                    .state
                    .get("initiatorDeviceUuid")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|raw| Uuid::parse_str(raw).ok())
                {
                    Some(initiator) if initiator == self.own_device_uuid => {
                        FscpV2SessionRole::Initiator
                    }
                    _ => FscpV2SessionRole::Responder,
                }
            });
        FscpV2SessionRecordV2 {
            session_id: self.session_id,
            own_device_uuid: self.own_device_uuid,
            role,
            state: self.state,
            status: self.status.into_status(),
            consecutive_key_mismatches: self.consecutive_key_mismatches,
        }
    }
}

impl PersistedSessionRoleV2 {
    fn from_role(role: FscpV2SessionRole) -> Result<Self, WebFscpV2StoreError> {
        match role {
            FscpV2SessionRole::Initiator => Ok(Self::Initiator),
            FscpV2SessionRole::Responder => Ok(Self::Responder),
            // `FscpV2SessionRole` is `#[non_exhaustive]`: a future direction must not be
            // persisted under a known value.
            _ => Err(WebFscpV2StoreError::Serialization),
        }
    }

    fn into_role(self) -> FscpV2SessionRole {
        match self {
            Self::Initiator => FscpV2SessionRole::Initiator,
            Self::Responder => FscpV2SessionRole::Responder,
        }
    }
}

impl PersistedSessionStatusV2 {
    fn from_status(status: FscpV2SessionStatus) -> Result<Self, WebFscpV2StoreError> {
        match status {
            FscpV2SessionStatus::Ready => Ok(Self::Ready),
            FscpV2SessionStatus::CompromisedLocal => Ok(Self::CompromisedLocal),
            // `FscpV2SessionStatus` is `#[non_exhaustive]`: a future lifecycle this format does not
            // name must not be persisted under a known value.
            _ => Err(WebFscpV2StoreError::Serialization),
        }
    }

    fn into_status(self) -> FscpV2SessionStatus {
        match self {
            Self::Ready => FscpV2SessionStatus::Ready,
            Self::CompromisedLocal => FscpV2SessionStatus::CompromisedLocal,
        }
    }
}

/// The sealed envelope header is public; `Debug` of the payload is deliberately absent.
impl core::fmt::Debug for PersistedV2StateV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PersistedV2StateV2")
            .field("version", &self.version)
            .field("has_material", &self.material.is_some())
            .field("sessions", &self.sessions.len())
            .field("stored_inbound", &self.stored_inbound.len())
            .field("ratchet_positions", &self.ratchet_positions.len())
            .field("outbox", &self.outbox.len())
            .field("own_plaintexts", &self.own_plaintexts.len())
            .field("devices", &self.devices.len())
            .field("sealed_identities", &self.sealed_identities.len())
            .field("has_pending_rotation", &self.pending_rotation.is_some())
            .field("has_pending_bootstrap", &self.pending_bootstrap.is_some())
            .field("applied_epochs", &self.applied_epochs.len())
            .field("has_revision_pin", &self.revision_pin.is_some())
            .field("has_watermark", &self.watermark.is_some())
            .field(
                "sender_identity_anchors",
                &self.sender_identity_anchors.len(),
            )
            .field("session_metadata", &self.session_metadata.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use flora_client_fscp::v2::{
        FscpV2SessionRecordV2, FscpV2SessionStatus, FscpV2StoredDeviceRecord,
        FscpV2StoredDeviceStatus,
    };
    use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
    use flora_client_fscp::v2_bootstrap::FscpV2PendingBootstrapV2;
    use flora_client_fscp::v2_rotation::{
        BackupAccountIdentityKeysV2, FscpV2PendingRotationV2, FscpV2RotationEpochMaterialV2,
    };
    use fscp_client::v2::EpochRotationResetV2;
    use fscp_crypto::v2::RootKey;
    use serde_json::{Value, json};

    use super::*;

    const OWNER: &str = "11111111-1111-4111-8111-111111111111";
    const DEVICE: &str = "22222222-2222-4222-8222-222222222222";
    const OWN_MESSAGE_A: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006b0";
    const OWN_MESSAGE_B: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006b1";
    const PREVIOUS_EPOCH: &str = "66666666-6666-4666-8666-666666666666";
    const NEW_EPOCH: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
    const OTHER_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const ROTATION_IDEMPOTENCY: &str = "12345678-1234-4234-8234-123456789abc";
    const BOOTSTRAP_IDEMPOTENCY: &str = "87654321-4321-4432-8432-210987654321";
    const ANCHOR_SENDER: &str = "fefefefe-fefe-4efe-8efe-fefefefefefe";
    const ANCHOR_EPOCH_LOW: &str = "01010101-0101-4101-8101-010101010101";
    const ANCHOR_EPOCH_HIGH: &str = "02020202-0202-4202-8202-020202020202";

    fn uuid(value: &str) -> Uuid {
        Uuid::parse_str(value).expect("fixture uuid")
    }

    #[test]
    fn v2_lock_names_are_scoped_to_the_profile() {
        assert_eq!(
            v2_lock_name("social.web.v2"),
            Some("flora.fscp.v2.social.web.v2".to_owned())
        );
        assert_eq!(v2_lock_name("   "), None);
        assert_eq!(v2_lock_name("bad\nname"), None);
        assert_eq!(v2_lock_name(&"p".repeat(129)), None);
    }

    #[test]
    fn a_missing_webcrypto_is_a_persistence_error_not_a_foreign_document() {
        assert!(matches!(
            map_open_error(StateError::Adapter(WebCryptoError::Unavailable)),
            WebFscpV2StoreError::Persistence(_)
        ));
        assert!(matches!(
            map_open_error(StateError::Adapter(WebCryptoError::Operation)),
            WebFscpV2StoreError::Unreadable
        ));
    }

    fn epoch_material(key_epoch_id: Uuid, seed: u8) -> FscpV2RotationEpochMaterialV2 {
        let ed25519_private = [seed; 32];
        let ml_dsa_private = [seed.wrapping_add(1); 32];
        FscpV2RotationEpochMaterialV2::new(
            key_epoch_id,
            RootKey::from_bytes([seed.wrapping_add(2); ROOT_KEY_BYTES]),
            &BackupAccountIdentityKeysV2 {
                ed25519_private_key: &ed25519_private,
                ml_dsa65_private_key: &ml_dsa_private,
                ed25519_public_key: &[seed.wrapping_add(3); 32],
                ml_dsa65_public_key: &[seed.wrapping_add(4); 1952],
            },
        )
        .expect("fixture epoch material")
    }

    fn reset(previous: Uuid, new: Uuid) -> EpochRotationResetV2 {
        EpochRotationResetV2 {
            previous_primary_key_epoch_id: previous,
            new_key_epoch_id: new,
            backup_watermark: BackupWatermarkV2::empty(new),
            revision_pin: BackupRevisionPinV2::initial(new, 7, 3, 2),
        }
    }

    /// A 96-character wire index derived from the message id, so fixtures stay distinct.
    fn wire_prefix(message_uuid: Uuid) -> String {
        let mut prefix = message_uuid.to_string();
        prefix.push_str(&"0".repeat(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS - prefix.len()));
        prefix
    }

    fn own_plaintext(message_uuid: Uuid, created_at: &str) -> WebV2OwnPlaintext {
        WebV2OwnPlaintext {
            message_uuid,
            conversation_uuid: uuid(OTHER_EPOCH),
            wire_prefix: wire_prefix(message_uuid),
            created_at: created_at.to_owned(),
            plaintext: json!({"type": "blocks", "version": 2}),
        }
    }

    fn own_state(records: [WebV2OwnPlaintext; 2]) -> WebFscpV2State {
        WebFscpV2State {
            own_plaintexts: records
                .into_iter()
                .map(|record| (record.message_uuid, record))
                .collect(),
            ..WebFscpV2State::default()
        }
    }

    fn device(key_epoch_id: Uuid) -> FscpV2StoredDeviceRecord {
        FscpV2StoredDeviceRecord {
            device_uuid: uuid(DEVICE),
            key_epoch_id,
            status: FscpV2StoredDeviceStatus::Active,
            bundle: json!({"version": 2, "deviceUuid": DEVICE}),
        }
    }

    fn pending_rotation(new_epoch: Uuid, previous_epoch: Uuid) -> FscpV2PendingRotationV2 {
        FscpV2PendingRotationV2 {
            new_key_epoch_id: new_epoch,
            idempotency_key: uuid(ROTATION_IDEMPOTENCY),
            body: json!({"newKeyEpochId": new_epoch, "idempotencyKey": ROTATION_IDEMPOTENCY}),
            reset: reset(previous_epoch, new_epoch),
            new_device: device(new_epoch),
            epoch_material: epoch_material(new_epoch, 0x31),
        }
    }

    fn pending_bootstrap(new_epoch: Uuid) -> FscpV2PendingBootstrapV2 {
        FscpV2PendingBootstrapV2 {
            new_key_epoch_id: new_epoch,
            idempotency_key: uuid(BOOTSTRAP_IDEMPOTENCY),
            body: json!({"newKeyEpochId": new_epoch, "idempotencyKey": BOOTSTRAP_IDEMPOTENCY}),
            new_device: device(new_epoch),
            epoch_material: epoch_material(new_epoch, 0x41),
            revision_pin: BackupRevisionPinV2::initial(new_epoch, 1, 0, 1),
            backup_watermark: BackupWatermarkV2::empty(new_epoch),
        }
    }

    fn anchor_identity_a() -> AccountIdentityPublicV2 {
        AccountIdentityPublicV2::from_public_keys([0x71; 32], vec![0x72; 1952])
            .expect("fixture anchor identity")
    }

    fn anchor_identity_b() -> AccountIdentityPublicV2 {
        AccountIdentityPublicV2::from_public_keys([0x73; 32], vec![0x74; 1952])
            .expect("fixture anchor identity")
    }

    fn assert_material_eq(
        left: &FscpV2RotationEpochMaterialV2,
        right: &FscpV2RotationEpochMaterialV2,
    ) {
        assert_eq!(left.key_epoch_id, right.key_epoch_id);
        assert_eq!(left.root_key.as_bytes(), right.root_key.as_bytes());
        assert_eq!(left.ed25519_public_key, right.ed25519_public_key);
        assert_eq!(left.ml_dsa_65_public_key, right.ml_dsa_65_public_key);
        assert_eq!(left.ed25519_private_key(), right.ed25519_private_key());
        assert_eq!(left.ml_dsa_65_private_key(), right.ml_dsa_65_private_key());
    }

    #[test]
    fn the_wire_kind_and_dek_ids_are_pinned() {
        assert_eq!(FSCP_V2_KIND.as_str(), "fscp.v2");
        assert_eq!(FSCP_V2_DEK_ID, "fscp-v2-dek-v1");
        assert_ne!(FSCP_V2_DEK_ID, super::super::fscp::FSCP_PROFILE_DEK_ID);
    }

    #[test]
    fn an_unknown_version_fails_closed() {
        let error = decode_state(
            br#"{"version":6,"material":null,"sessions":[],"storedInbound":[],"ratchetPositions":[],"outbox":[],"devices":[],"sealedIdentities":[]}"#,
            "owner",
        )
        .err()
        .expect("version 6 must be rejected");
        assert!(matches!(
            error,
            WebFscpV2StoreError::UnsupportedVersion { found: 6 }
        ));
    }

    #[test]
    fn an_unknown_field_fails_closed() {
        assert!(matches!(
            decode_state(
                br#"{"version":1,"material":null,"sessions":[],"storedInbound":[],"ratchetPositions":[],"outbox":[],"devices":[],"sealedIdentities":[],"extra":true}"#,
                "owner",
            ),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn an_empty_state_round_trips() {
        let state = WebFscpV2State::default();
        let encoded = encode_state(&state).expect("encode");
        let decoded = decode_state(encoded.as_bytes(), "owner").expect("decode");
        assert!(decoded.device_material.is_none());
        assert!(decoded.sessions.is_empty());
        assert!(decoded.outbox.is_empty());
        assert!(decoded.pending_rotation.is_none());
        assert!(decoded.pending_bootstrap.is_none());
        assert!(decoded.applied_epochs.is_empty());
        assert!(decoded.revision_pin.is_none());
        assert!(decoded.watermark.is_none());
    }

    #[test]
    fn a_v1_payload_keeps_its_fields_and_starts_with_empty_epoch_state() {
        let payload = json!({
            "version": 1,
            "material": null,
            "sessions": [{
                "sessionId": "v1-session",
                "ownDeviceUuid": DEVICE,
                "state": {},
                "status": "ready",
                "consecutiveKeyMismatches": 0
            }],
            "storedInbound": [],
            "ratchetPositions": [],
            "outbox": [],
            "devices": [{
                "deviceUuid": DEVICE,
                "keyEpochId": PREVIOUS_EPOCH,
                "status": "active",
                "bundle": {"version": 2}
            }],
            "sealedIdentities": []
        });
        let decoded = decode_state(payload.to_string().as_bytes(), OWNER).expect("v1 decode");
        assert_eq!(decoded.sessions.len(), 1);
        assert_eq!(decoded.devices.len(), 1);
        assert!(decoded.pending_rotation.is_none());
        assert!(decoded.pending_bootstrap.is_none());
        assert!(decoded.applied_epochs.is_empty());
        assert!(decoded.revision_pin.is_none());
        assert!(decoded.watermark.is_none());
    }

    #[test]
    fn a_v1_payload_with_epoch_state_fails_closed() {
        let state = WebFscpV2State {
            pending_rotation: Some(pending_rotation(uuid(NEW_EPOCH), uuid(PREVIOUS_EPOCH))),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let mut value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        value["version"] = json!(1);
        let payload = serde_json::to_string(&value).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn a_state_with_epoch_state_round_trips() {
        let previous_epoch = uuid(PREVIOUS_EPOCH);
        let new_epoch = uuid(NEW_EPOCH);
        let other_epoch = uuid(OTHER_EPOCH);
        let pin = BackupRevisionPinV2::initial(other_epoch, 9, 4, 2);
        let watermark = BackupWatermarkV2::empty(other_epoch);

        let state = WebFscpV2State {
            pending_rotation: Some(pending_rotation(new_epoch, previous_epoch)),
            pending_bootstrap: Some(pending_bootstrap(other_epoch)),
            applied_epochs: BTreeMap::from([
                (previous_epoch, epoch_material(previous_epoch, 0x51)),
                (other_epoch, epoch_material(other_epoch, 0x52)),
            ]),
            revision_pin: Some(pin),
            watermark: Some(watermark),
            ..WebFscpV2State::default()
        };

        let encoded = encode_state(&state).expect("encode");
        let value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        assert_eq!(value["version"], json!(STATE_VERSION));

        let decoded = decode_state(encoded.as_bytes(), OWNER).expect("decode");
        let expected_rotation = pending_rotation(new_epoch, previous_epoch);
        let restored_rotation = decoded.pending_rotation.expect("rotation");
        assert_eq!(restored_rotation.new_key_epoch_id, new_epoch);
        assert_eq!(
            restored_rotation.idempotency_key,
            expected_rotation.idempotency_key
        );
        assert_eq!(restored_rotation.body, expected_rotation.body);
        assert_eq!(restored_rotation.reset, expected_rotation.reset);
        assert_eq!(restored_rotation.new_device, expected_rotation.new_device);
        assert_material_eq(
            &restored_rotation.epoch_material,
            &expected_rotation.epoch_material,
        );

        let expected_bootstrap = pending_bootstrap(other_epoch);
        let restored_bootstrap = decoded.pending_bootstrap.expect("bootstrap");
        assert_eq!(restored_bootstrap.new_key_epoch_id, other_epoch);
        assert_eq!(
            restored_bootstrap.idempotency_key,
            expected_bootstrap.idempotency_key
        );
        assert_eq!(restored_bootstrap.body, expected_bootstrap.body);
        assert_eq!(restored_bootstrap.new_device, expected_bootstrap.new_device);
        assert_eq!(
            restored_bootstrap.revision_pin,
            expected_bootstrap.revision_pin
        );
        assert_eq!(
            restored_bootstrap.backup_watermark,
            expected_bootstrap.backup_watermark
        );
        assert_material_eq(
            &restored_bootstrap.epoch_material,
            &expected_bootstrap.epoch_material,
        );

        assert_eq!(
            decoded.applied_epochs.keys().copied().collect::<Vec<_>>(),
            vec![previous_epoch, other_epoch]
        );
        assert_material_eq(
            &decoded.applied_epochs[&previous_epoch],
            &epoch_material(previous_epoch, 0x51),
        );
        assert_material_eq(
            &decoded.applied_epochs[&other_epoch],
            &epoch_material(other_epoch, 0x52),
        );
        assert_eq!(decoded.revision_pin, Some(pin));
        assert_eq!(decoded.watermark, Some(watermark));
    }

    #[test]
    fn a_malformed_pending_rotation_fails_closed() {
        let state = WebFscpV2State {
            pending_rotation: Some(pending_rotation(uuid(NEW_EPOCH), uuid(PREVIOUS_EPOCH))),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let mut value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        value["pendingRotation"]["newDevice"]["keyEpochId"] = json!(OTHER_EPOCH);
        let payload = serde_json::to_string(&value).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn a_malformed_pending_bootstrap_fails_closed() {
        let state = WebFscpV2State {
            pending_bootstrap: Some(pending_bootstrap(uuid(OTHER_EPOCH))),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let mut value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        value["pendingBootstrap"]["backupWatermark"]["primaryKeyEpochId"] = json!(NEW_EPOCH);
        let payload = serde_json::to_string(&value).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn own_plaintexts_round_trip_in_ascending_uuid_order() {
        let first = own_plaintext(uuid(OWN_MESSAGE_A), "2026-12-06T10:00:00.000Z");
        let second = own_plaintext(uuid(OWN_MESSAGE_B), "2026-12-06T10:00:01.000Z");
        assert!(first.message_uuid < second.message_uuid);

        // Inserted newest first: the encoder must still write ascending `messageUuid`.
        let encoded = encode_state(&own_state([second.clone(), first.clone()])).expect("encode");
        let value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        let entries = value["ownPlaintexts"]
            .as_array()
            .expect("ownPlaintexts array");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["messageUuid"], json!(OWN_MESSAGE_A));
        assert_eq!(entries[1]["messageUuid"], json!(OWN_MESSAGE_B));
        assert_eq!(entries[0]["wirePrefix"], json!(first.wire_prefix));
        assert_eq!(entries[1]["conversationUuid"], json!(OTHER_EPOCH));

        let decoded = decode_state(encoded.as_bytes(), OWNER).expect("decode");
        let restored: Vec<_> = decoded.own_plaintexts.values().collect();
        assert_eq!(restored.len(), 2);
        assert_eq!(restored[0].message_uuid, first.message_uuid);
        assert_eq!(restored[0].wire_prefix, first.wire_prefix);
        assert_eq!(restored[0].created_at, first.created_at);
        assert_eq!(restored[0].plaintext, first.plaintext);
        assert_eq!(restored[1].message_uuid, second.message_uuid);
        assert_eq!(restored[1].conversation_uuid, second.conversation_uuid);
    }

    #[test]
    fn a_v2_payload_without_own_plaintexts_decodes_empty() {
        let encoded = encode_state(&own_state([
            own_plaintext(uuid(OWN_MESSAGE_A), "2026-12-06T10:00:00.000Z"),
            own_plaintext(uuid(OWN_MESSAGE_B), "2026-12-06T10:00:01.000Z"),
        ]))
        .expect("encode");
        let mut value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        value
            .as_object_mut()
            .expect("payload object")
            .remove("ownPlaintexts");
        let payload = serde_json::to_string(&value).expect("reserialize");
        let decoded = decode_state(payload.as_bytes(), OWNER).expect("older v2 decode");
        assert!(decoded.own_plaintexts.is_empty());
    }

    #[test]
    fn sender_identity_anchors_round_trip_sorted() {
        let sender = uuid(ANCHOR_SENDER);
        let low = uuid(ANCHOR_EPOCH_LOW);
        let high = uuid(ANCHOR_EPOCH_HIGH);
        let state = WebFscpV2State {
            identity_anchors: BTreeMap::from([
                ((sender, high), anchor_identity_b()),
                ((sender, low), anchor_identity_a()),
            ]),
            ..WebFscpV2State::default()
        };

        let encoded = encode_state(&state).expect("encode");
        let value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        assert_eq!(value["version"], json!(STATE_VERSION));
        let anchors = value["senderIdentityAnchors"]
            .as_array()
            .expect("senderIdentityAnchors array");
        assert_eq!(anchors.len(), 2);
        // Inserted in descending epoch order: the encoder must write ascending keys.
        assert_eq!(anchors[0]["senderUserUuid"], json!(ANCHOR_SENDER));
        assert_eq!(anchors[0]["keyEpochId"], json!(ANCHOR_EPOCH_LOW));
        assert_eq!(anchors[1]["keyEpochId"], json!(ANCHOR_EPOCH_HIGH));
        assert_eq!(
            anchors[0]["ed25519PublicKeyBase64Url"],
            json!(encode_base64url_v2(&[0x71; ED25519_PUBLIC_KEY_BYTES]))
        );
        assert_eq!(
            anchors[0]["mlDsa65PublicKeyBase64Url"],
            json!(encode_base64url_v2(&[0x72; 1952]))
        );

        let decoded = decode_state(encoded.as_bytes(), OWNER).expect("decode");
        assert_eq!(decoded.identity_anchors.len(), 2);
        assert_eq!(
            decoded.identity_anchors.get(&(sender, low)),
            Some(&anchor_identity_a())
        );
        assert_eq!(
            decoded.identity_anchors.get(&(sender, high)),
            Some(&anchor_identity_b())
        );
    }

    #[test]
    fn sender_identity_anchors_are_only_valid_in_version_three() {
        let state = WebFscpV2State {
            identity_anchors: BTreeMap::from([(
                (uuid(ANCHOR_SENDER), uuid(ANCHOR_EPOCH_LOW)),
                anchor_identity_a(),
            )]),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let base: Value = serde_json::from_str(encoded.as_str()).expect("json");

        for version in [STATE_VERSION_V1, STATE_VERSION_V2] {
            let mut value = base.clone();
            value["version"] = json!(version);
            let payload = serde_json::to_string(&value).expect("reserialize");
            assert!(
                matches!(
                    decode_state(payload.as_bytes(), OWNER),
                    Err(WebFscpV2StoreError::Corrupt)
                ),
                "version {version} accepted non-empty anchors"
            );
        }

        let mut without_anchors = base;
        without_anchors
            .as_object_mut()
            .expect("payload object")
            .remove("senderIdentityAnchors");
        for version in [STATE_VERSION_V1, STATE_VERSION_V2] {
            let mut value = without_anchors.clone();
            value["version"] = json!(version);
            let payload = serde_json::to_string(&value).expect("reserialize");
            let decoded = decode_state(payload.as_bytes(), OWNER)
                .expect("an older version without anchors decodes");
            assert!(decoded.identity_anchors.is_empty());
        }
    }

    #[test]
    fn a_v1_payload_with_own_plaintexts_fails_closed() {
        let encoded = encode_state(&own_state([
            own_plaintext(uuid(OWN_MESSAGE_A), "2026-12-06T10:00:00.000Z"),
            own_plaintext(uuid(OWN_MESSAGE_B), "2026-12-06T10:00:01.000Z"),
        ]))
        .expect("encode");
        let mut value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        value["version"] = json!(1);
        let payload = serde_json::to_string(&value).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn own_plaintexts_must_be_strictly_ascending() {
        let encoded = encode_state(&own_state([
            own_plaintext(uuid(OWN_MESSAGE_A), "2026-12-06T10:00:00.000Z"),
            own_plaintext(uuid(OWN_MESSAGE_B), "2026-12-06T10:00:01.000Z"),
        ]))
        .expect("encode");

        let mut reordered: Value = serde_json::from_str(encoded.as_str()).expect("json");
        reordered["ownPlaintexts"]
            .as_array_mut()
            .expect("ownPlaintexts array")
            .swap(0, 1);
        let payload = serde_json::to_string(&reordered).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));

        let mut duplicated: Value = serde_json::from_str(encoded.as_str()).expect("json");
        let first = duplicated["ownPlaintexts"][0].clone();
        duplicated["ownPlaintexts"][1] = first;
        let payload = serde_json::to_string(&duplicated).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn a_malformed_own_plaintext_fails_closed() {
        let encoded = encode_state(&own_state([
            own_plaintext(uuid(OWN_MESSAGE_A), "2026-12-06T10:00:00.000Z"),
            own_plaintext(uuid(OWN_MESSAGE_B), "2026-12-06T10:00:01.000Z"),
        ]))
        .expect("encode");
        let base: Value = serde_json::from_str(encoded.as_str()).expect("json");

        let mutations: [(&str, Value); 8] = [
            ("extraField", json!(true)),
            ("messageUuid", json!("not-a-uuid")),
            (
                "conversationUuid",
                json!("00000000-0000-4000-8000-00000000000z"),
            ),
            ("wirePrefix", json!("too-short")),
            ("createdAt", json!(String::new())),
            (
                "createdAt",
                json!("x".repeat(OWN_PLAINTEXT_CREATED_AT_MAX_CHARS + 1)),
            ),
            ("plaintext", json!([])),
            ("plaintext", json!("text")),
        ];
        for (field, bad_value) in mutations {
            let mut value = base.clone();
            value["ownPlaintexts"][0][field] = bad_value;
            let payload = serde_json::to_string(&value).expect("reserialize");
            assert!(
                matches!(
                    decode_state(payload.as_bytes(), OWNER),
                    Err(WebFscpV2StoreError::Corrupt)
                ),
                "`{field}` accepted a malformed value"
            );
        }
    }

    #[test]
    fn applied_epochs_must_be_strictly_ascending() {
        let previous_epoch = uuid(PREVIOUS_EPOCH);
        let other_epoch = uuid(OTHER_EPOCH);
        assert!(previous_epoch < other_epoch);

        let state = WebFscpV2State {
            applied_epochs: BTreeMap::from([
                (previous_epoch, epoch_material(previous_epoch, 0x51)),
                (other_epoch, epoch_material(other_epoch, 0x52)),
            ]),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");

        let mut reordered: Value = serde_json::from_str(encoded.as_str()).expect("json");
        let entries = reordered["appliedEpochs"]
            .as_array_mut()
            .expect("applied epochs array");
        entries.swap(0, 1);
        let payload = serde_json::to_string(&reordered).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));

        let mut duplicated: Value = serde_json::from_str(encoded.as_str()).expect("json");
        let first = duplicated["appliedEpochs"][0].clone();
        duplicated["appliedEpochs"][1] = first;
        let payload = serde_json::to_string(&duplicated).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    fn session(session_id: &str) -> FscpV2SessionRecordV2 {
        FscpV2SessionRecordV2 {
            session_id: session_id.to_owned(),
            own_device_uuid: uuid(DEVICE),
            role: FscpV2SessionRole::Initiator,
            state: json!({}),
            status: FscpV2SessionStatus::Ready,
            consecutive_key_mismatches: 0,
        }
    }

    /// Drops the explicit session role so an encoded payload looks like a version 4 document.
    fn without_session_roles(value: &mut Value) {
        if let Some(sessions) = value["sessions"].as_array_mut() {
            for session in sessions {
                if let Some(object) = session.as_object_mut() {
                    object.remove("role");
                }
            }
        }
    }

    fn metadata() -> WebV2SessionMetadata {
        WebV2SessionMetadata {
            conversation_uuid: uuid(OTHER_EPOCH),
            peer_user_uuid: uuid(ANCHOR_SENDER),
            peer_device_uuid: uuid(DEVICE),
        }
    }

    #[test]
    fn session_metadata_round_trips_sorted_by_session_id() {
        let state = WebFscpV2State {
            sessions: BTreeMap::from([
                ("session-a".to_owned(), session("session-a")),
                ("session-b".to_owned(), session("session-b")),
            ]),
            session_metadata: BTreeMap::from([
                ("session-b".to_owned(), metadata()),
                ("session-a".to_owned(), metadata()),
            ]),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        assert_eq!(value["version"], json!(STATE_VERSION));
        let entries = value["sessionMetadata"]
            .as_array()
            .expect("sessionMetadata array");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["sessionId"], json!("session-a"));
        assert_eq!(entries[1]["sessionId"], json!("session-b"));
        assert_eq!(entries[0]["conversationUuid"], json!(OTHER_EPOCH));
        assert_eq!(entries[0]["peerUserUuid"], json!(ANCHOR_SENDER));
        assert_eq!(entries[0]["peerDeviceUuid"], json!(DEVICE));

        let decoded = decode_state(encoded.as_bytes(), OWNER).expect("decode");
        assert_eq!(decoded.session_metadata, state.session_metadata);
    }

    #[test]
    fn a_v3_payload_without_session_metadata_decodes_empty() {
        let state = WebFscpV2State {
            sessions: BTreeMap::from([("v3-session".to_owned(), session("v3-session"))]),
            identity_anchors: BTreeMap::from([(
                (uuid(ANCHOR_SENDER), uuid(ANCHOR_EPOCH_LOW)),
                anchor_identity_a(),
            )]),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let mut value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        value["version"] = json!(STATE_VERSION_V3);
        value
            .as_object_mut()
            .expect("payload object")
            .remove("sessionMetadata");
        without_session_roles(&mut value);
        let payload = serde_json::to_string(&value).expect("reserialize");
        let decoded = decode_state(payload.as_bytes(), OWNER).expect("v3 decode");
        assert_eq!(decoded.sessions.len(), 1);
        assert_eq!(decoded.identity_anchors.len(), 1);
        assert!(decoded.session_metadata.is_empty());
    }

    #[test]
    fn older_versions_reject_session_metadata() {
        let state = WebFscpV2State {
            sessions: BTreeMap::from([("session-a".to_owned(), session("session-a"))]),
            session_metadata: BTreeMap::from([("session-a".to_owned(), metadata())]),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let base: Value = serde_json::from_str(encoded.as_str()).expect("json");
        for version in [STATE_VERSION_V1, STATE_VERSION_V2, STATE_VERSION_V3] {
            let mut value = base.clone();
            value["version"] = json!(version);
            without_session_roles(&mut value);
            let payload = serde_json::to_string(&value).expect("reserialize");
            assert!(
                matches!(
                    decode_state(payload.as_bytes(), OWNER),
                    Err(WebFscpV2StoreError::Corrupt)
                ),
                "version {version} accepted session metadata"
            );
        }
    }

    #[test]
    fn version_four_keeps_its_inferred_role_and_rejects_an_explicit_one() {
        let state = WebFscpV2State {
            sessions: BTreeMap::from([("session-a".to_owned(), session("session-a"))]),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let base: Value = serde_json::from_str(encoded.as_str()).expect("json");

        let mut v4 = base.clone();
        v4["version"] = json!(STATE_VERSION_V4);
        without_session_roles(&mut v4);
        let payload = serde_json::to_string(&v4).expect("reserialize");
        let decoded = decode_state(payload.as_bytes(), OWNER).expect("v4 decode");
        let record = decoded.sessions.get("session-a").expect("session");
        // Version 4 inferred the direction from `initiatorDeviceUuid` (absent in `{}`).
        assert_eq!(record.role, FscpV2SessionRole::Responder);

        let mut forged = base;
        forged["version"] = json!(STATE_VERSION_V4);
        let payload = serde_json::to_string(&forged).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn an_explicit_responder_role_survives_a_round_trip_with_a_shared_device_id() {
        let shared_device = uuid(DEVICE);
        let mut responder = session("shared-device-session");
        responder.role = FscpV2SessionRole::Responder;
        // The responder's initiator device is the same id: only the stored role tells them apart.
        responder.state = json!({"initiatorDeviceUuid": shared_device.to_string()});
        let state = WebFscpV2State {
            sessions: BTreeMap::from([("shared-device-session".to_owned(), responder)]),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        assert_eq!(value["sessions"][0]["role"], json!("responder"));
        let decoded = decode_state(encoded.as_bytes(), OWNER).expect("decode");
        let record = decoded
            .sessions
            .get("shared-device-session")
            .expect("session");
        assert_eq!(record.role, FscpV2SessionRole::Responder);
    }

    #[test]
    fn malformed_session_metadata_fails_closed() {
        let state = WebFscpV2State {
            sessions: BTreeMap::from([
                ("session-a".to_owned(), session("session-a")),
                ("session-b".to_owned(), session("session-b")),
            ]),
            session_metadata: BTreeMap::from([
                ("session-a".to_owned(), metadata()),
                ("session-b".to_owned(), metadata()),
            ]),
            ..WebFscpV2State::default()
        };
        let encoded = encode_state(&state).expect("encode");
        let base: Value = serde_json::from_str(encoded.as_str()).expect("json");

        let mut reordered = base.clone();
        reordered["sessionMetadata"]
            .as_array_mut()
            .expect("sessionMetadata array")
            .swap(0, 1);
        let payload = serde_json::to_string(&reordered).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));

        let mut duplicated = base.clone();
        let first = duplicated["sessionMetadata"][0].clone();
        duplicated["sessionMetadata"][1] = first;
        let payload = serde_json::to_string(&duplicated).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));

        let mut unknown_field = base.clone();
        unknown_field["sessionMetadata"][0]["extra"] = json!(true);
        let payload = serde_json::to_string(&unknown_field).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));

        let mut orphan = base.clone();
        orphan["sessionMetadata"][0]["sessionId"] = json!("missing-session");
        let payload = serde_json::to_string(&orphan).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn debug_never_prints_epoch_private_halves() {
        let rotation = pending_rotation(uuid(NEW_EPOCH), uuid(PREVIOUS_EPOCH));
        let persisted = PersistedV2StateV2 {
            version: STATE_VERSION,
            material: None,
            sessions: Vec::new(),
            stored_inbound: Vec::new(),
            ratchet_positions: Vec::new(),
            outbox: Vec::new(),
            own_plaintexts: Vec::new(),
            devices: Vec::new(),
            sealed_identities: Vec::new(),
            pending_rotation: Some(
                PersistedPendingRotationV2::from_pending(&rotation).expect("rotation dto"),
            ),
            pending_bootstrap: None,
            applied_epochs: vec![PersistedEpochMaterialV2::from_material(&epoch_material(
                uuid(OTHER_EPOCH),
                0x51,
            ))],
            revision_pin: None,
            watermark: None,
            sender_identity_anchors: Vec::new(),
            session_metadata: Vec::new(),
        };
        let debug = format!("{persisted:?}");
        for secret in [[0x31_u8; 32], [0x32_u8; 32], [0x51_u8; 32], [0x52_u8; 32]] {
            assert!(
                !debug.contains(&super::encode_base64url_v2(&secret)),
                "`Debug` leaked a private half: {debug}"
            );
        }
    }

    fn stored_inbound_result(index: u128, timestamp: i64) -> StoredInboundResultV2 {
        StoredInboundResultV2 {
            keys: InboundReplayKeysV2 {
                message: MessageReplayKeyV2::new(uuid(DEVICE), Uuid::from_u128(index)),
                position: RatchetPositionV2 {
                    session_id: format!("session-{index}"),
                    dh_public: [0x21; 32],
                    n: index as u32,
                },
            },
            padded_plaintext: "{}".to_owned(),
            plaintext_json: "{}".to_owned(),
            stored_at_unix_seconds: timestamp,
        }
    }

    fn state_with_stored_inbound(count: usize) -> WebFscpV2State {
        let mut state = WebFscpV2State::default();
        for index in 0..count {
            let result = stored_inbound_result(0x500 + index as u128, 1_700_000_000 + index as i64);
            state.ratchet_positions.insert(result.keys.position.clone());
            state.stored_inbound.insert(result.keys.message, result);
        }
        state
    }

    #[test]
    fn a_state_above_any_count_bound_is_refused_by_the_encoder() {
        assert!(state_counts_within_bounds(&WebFscpV2State::default()));

        macro_rules! assert_bounded {
            ($field:ident, $cap:expr, $insert:expr) => {{
                let mut state = WebFscpV2State::default();
                for index in 0..$cap {
                    ($insert)(&mut state, index);
                }
                assert_eq!(
                    state.$field.len(),
                    $cap,
                    "{} fixture did not fill the collection to its bound",
                    stringify!($field)
                );
                assert!(
                    state_counts_within_bounds(&state),
                    "{} at the bound must be accepted",
                    stringify!($field)
                );
                ($insert)(&mut state, $cap);
                assert_eq!(
                    state.$field.len(),
                    $cap + 1,
                    "{} fixture did not exceed the collection bound",
                    stringify!($field)
                );
                assert!(
                    !state_counts_within_bounds(&state),
                    "{} above the bound must be refused",
                    stringify!($field)
                );
                assert!(
                    matches!(
                        encode_state(&state),
                        Err(WebFscpV2StoreError::Serialization)
                    ),
                    "{} above its bound was encoded",
                    stringify!($field)
                );
            }};
        }

        assert_bounded!(
            sessions,
            FSCP_V2_MAX_STORED_SESSIONS,
            |state: &mut WebFscpV2State, index: usize| {
                let session_id = format!("session-{index}");
                state
                    .sessions
                    .insert(session_id.clone(), session(&session_id));
            }
        );
        assert_bounded!(
            stored_inbound,
            FSCP_V2_MAX_STORED_INBOUND,
            |state: &mut WebFscpV2State, index: usize| {
                let result = stored_inbound_result(0x600 + index as u128, 1_700_000_000);
                state.stored_inbound.insert(result.keys.message, result);
            }
        );
        assert_bounded!(
            ratchet_positions,
            FSCP_V2_MAX_RATCHET_POSITIONS,
            |state: &mut WebFscpV2State, index: usize| {
                state.ratchet_positions.insert(RatchetPositionV2 {
                    session_id: "session-bounded".to_owned(),
                    dh_public: [0x22; 32],
                    n: index as u32,
                });
            }
        );
        assert_bounded!(
            outbox,
            FSCP_V2_MAX_OUTBOX_SENDS,
            |state: &mut WebFscpV2State, index: usize| {
                let message_uuid = Uuid::from_u128(0x700 + index as u128);
                state.outbox.insert(
                    message_uuid,
                    PersistedOutboundSendV2 {
                        message_uuid,
                        wire: "fscp2:bounded".to_owned(),
                        created_at: "2026-12-06T10:00:00.000Z".to_owned(),
                        acknowledged: false,
                    },
                );
            }
        );
        assert_bounded!(
            own_plaintexts,
            FSCP_V2_MAX_OWN_PLAINTEXTS,
            |state: &mut WebFscpV2State, index: usize| {
                let message_uuid = Uuid::from_u128(0x800 + index as u128);
                state.own_plaintexts.insert(
                    message_uuid,
                    own_plaintext(message_uuid, "2026-12-06T10:00:00.000Z"),
                );
            }
        );
        assert_bounded!(
            devices,
            FSCP_V2_MAX_DEVICE_RECORDS,
            |state: &mut WebFscpV2State, index: usize| {
                state.devices.insert(
                    Uuid::from_u128(0x900 + index as u128),
                    device(uuid(OTHER_EPOCH)),
                );
            }
        );
        assert_bounded!(
            sealed_identities,
            FSCP_V2_MAX_SEALED_IDENTITIES,
            |state: &mut WebFscpV2State, index: usize| {
                state.sealed_identities.insert(
                    Uuid::from_u128(0xa00 + index as u128),
                    SealedAccountIdentityV2::from_host_sealed(vec![1, 2, 3]),
                );
            }
        );
        assert_bounded!(
            applied_epochs,
            FSCP_V2_MAX_APPLIED_EPOCHS,
            |state: &mut WebFscpV2State, index: usize| {
                let epoch = Uuid::from_u128(0xb00 + index as u128);
                state
                    .applied_epochs
                    .insert(epoch, epoch_material(epoch, (index % 200) as u8 + 1));
            }
        );
        let anchor = anchor_identity_a();
        assert_bounded!(
            identity_anchors,
            FSCP_V2_MAX_IDENTITY_ANCHORS,
            |state: &mut WebFscpV2State, index: usize| {
                state.identity_anchors.insert(
                    (
                        Uuid::from_u128(0xc00 + index as u128),
                        uuid(ANCHOR_EPOCH_LOW),
                    ),
                    anchor.clone(),
                );
            }
        );
        assert_bounded!(
            session_metadata,
            FSCP_V2_MAX_SESSION_METADATA,
            |state: &mut WebFscpV2State, index: usize| {
                state
                    .session_metadata
                    .insert(format!("meta-{index}"), metadata());
            }
        );
    }

    #[test]
    fn every_persisted_collection_is_bounded_on_decode() {
        fn persisted_session(index: usize) -> PersistedSessionV2 {
            PersistedSessionV2 {
                session_id: format!("session-{index}"),
                own_device_uuid: uuid(DEVICE),
                role: None,
                state: Value::Null,
                status: PersistedSessionStatusV2::Ready,
                consecutive_key_mismatches: 0,
            }
        }
        fn persisted_inbound(index: usize) -> PersistedStoredInboundV2 {
            PersistedStoredInboundV2 {
                message: PersistedMessageKeyV2 {
                    sender_device_uuid: uuid(DEVICE),
                    message_uuid: Uuid::from_u128(0x500 + index as u128),
                },
                position: PersistedRatchetPositionV2 {
                    session_id: format!("session-{index}"),
                    dh_public: Zeroizing::new([0x21; 32]),
                    n: index as u32,
                },
                padded_plaintext: "{}".to_owned(),
                plaintext_json: "{}".to_owned(),
                stored_at_unix_seconds: 1_700_000_000,
            }
        }
        fn persisted_position(index: usize) -> PersistedRatchetPositionV2 {
            PersistedRatchetPositionV2 {
                session_id: "session-bounded".to_owned(),
                dh_public: Zeroizing::new([0x22; 32]),
                n: index as u32,
            }
        }
        fn persisted_outbound(index: usize) -> PersistedOutboundV2 {
            PersistedOutboundV2 {
                message_uuid: Uuid::from_u128(0x700 + index as u128),
                wire: "fscp2:bounded".to_owned(),
                created_at: "2026-12-06T10:00:00.000Z".to_owned(),
                acknowledged: false,
            }
        }
        fn persisted_own(index: usize) -> PersistedOwnPlaintextV2 {
            let message_uuid = Uuid::from_u128(0x800 + index as u128);
            PersistedOwnPlaintextV2 {
                message_uuid,
                conversation_uuid: uuid(OTHER_EPOCH),
                wire_prefix: wire_prefix(message_uuid),
                created_at: "2026-12-06T10:00:00.000Z".to_owned(),
                plaintext: json!({"type": "blocks", "version": 2}),
            }
        }
        fn persisted_device(index: usize) -> PersistedDeviceRecordV2 {
            PersistedDeviceRecordV2 {
                device_uuid: Uuid::from_u128(0x900 + index as u128),
                key_epoch_id: uuid(OTHER_EPOCH),
                status: PersistedDeviceStatusV2::Active,
                bundle: json!({"version": 2}),
            }
        }
        fn persisted_sealed(index: usize) -> PersistedSealedIdentityV2 {
            PersistedSealedIdentityV2 {
                key_epoch_id: Uuid::from_u128(0xa00 + index as u128),
                sealed: vec![1, 2, 3],
            }
        }
        fn persisted_epoch(index: usize) -> PersistedEpochMaterialV2 {
            let epoch = Uuid::from_u128(0xb00 + index as u128);
            PersistedEpochMaterialV2::from_material(&epoch_material(epoch, (index % 200) as u8 + 1))
        }
        fn persisted_anchor(index: usize) -> PersistedSenderIdentityAnchorV2 {
            PersistedSenderIdentityAnchorV2 {
                sender_user_uuid: Uuid::from_u128(0xc00 + index as u128),
                key_epoch_id: uuid(ANCHOR_EPOCH_LOW),
                ed25519_public_key_base64_url: vec![0x71; 32],
                ml_dsa_65_public_key_base64_url: vec![0x72; 1952],
            }
        }
        fn persisted_metadata(index: usize) -> PersistedSessionMetadataV2 {
            PersistedSessionMetadataV2 {
                session_id: format!("meta-{index}"),
                conversation_uuid: uuid(OTHER_EPOCH),
                peer_user_uuid: uuid(ANCHOR_SENDER),
                peer_device_uuid: uuid(DEVICE),
            }
        }

        let mut doc = PersistedV2StateV2 {
            version: STATE_VERSION,
            material: None,
            sessions: Vec::new(),
            stored_inbound: Vec::new(),
            ratchet_positions: Vec::new(),
            outbox: Vec::new(),
            own_plaintexts: Vec::new(),
            devices: Vec::new(),
            sealed_identities: Vec::new(),
            pending_rotation: None,
            pending_bootstrap: None,
            applied_epochs: Vec::new(),
            revision_pin: None,
            watermark: None,
            sender_identity_anchors: Vec::new(),
            session_metadata: Vec::new(),
        };
        assert!(persisted_counts_within_bounds(&doc));

        macro_rules! assert_bounded {
            ($field:ident, $cap:expr, $make:expr) => {{
                doc.$field = (0..$cap).map($make).collect();
                assert!(
                    persisted_counts_within_bounds(&doc),
                    "{} at the bound must be accepted",
                    stringify!($field)
                );
                doc.$field = (0..=$cap).map($make).collect();
                assert!(
                    !persisted_counts_within_bounds(&doc),
                    "{} above the bound must be refused",
                    stringify!($field)
                );
                doc.$field.clear();
            }};
        }

        assert_bounded!(sessions, FSCP_V2_MAX_STORED_SESSIONS, persisted_session);
        assert_bounded!(
            stored_inbound,
            FSCP_V2_MAX_STORED_INBOUND,
            persisted_inbound
        );
        assert_bounded!(
            ratchet_positions,
            FSCP_V2_MAX_RATCHET_POSITIONS,
            persisted_position
        );
        assert_bounded!(outbox, FSCP_V2_MAX_OUTBOX_SENDS, persisted_outbound);
        assert_bounded!(own_plaintexts, FSCP_V2_MAX_OWN_PLAINTEXTS, persisted_own);
        assert_bounded!(devices, FSCP_V2_MAX_DEVICE_RECORDS, persisted_device);
        assert_bounded!(
            sealed_identities,
            FSCP_V2_MAX_SEALED_IDENTITIES,
            persisted_sealed
        );
        assert_bounded!(applied_epochs, FSCP_V2_MAX_APPLIED_EPOCHS, persisted_epoch);
        assert_bounded!(
            sender_identity_anchors,
            FSCP_V2_MAX_IDENTITY_ANCHORS,
            persisted_anchor
        );
        assert_bounded!(
            session_metadata,
            FSCP_V2_MAX_SESSION_METADATA,
            persisted_metadata
        );
    }

    #[test]
    fn a_document_above_a_count_bound_is_refused_by_the_decoder() {
        let state = state_with_stored_inbound(FSCP_V2_MAX_STORED_INBOUND);
        let encoded = encode_state(&state).expect("encode at the bound");
        let decoded = decode_state(encoded.as_bytes(), OWNER).expect("decode at the bound");
        assert_eq!(decoded.stored_inbound.len(), FSCP_V2_MAX_STORED_INBOUND);

        // A distinct 513th entry appended after the sorted ones: without the count bound the
        // decoder would accept this document.
        let mut value: Value = serde_json::from_str(encoded.as_str()).expect("json");
        let mut extra = value["storedInbound"][0].clone();
        extra["message"]["messageUuid"] = json!(Uuid::from_u128(0xffff_0001));
        extra["position"]["sessionId"] = json!("session-extra");
        value["storedInbound"]
            .as_array_mut()
            .expect("storedInbound array")
            .push(extra);
        let payload = serde_json::to_string(&value).expect("reserialize");
        assert!(matches!(
            decode_state(payload.as_bytes(), OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn a_document_above_the_byte_bound_is_refused_before_parsing() {
        assert!(state_bytes_within_bounds(FSCP_V2_MAX_STATE_BYTES));
        assert!(!state_bytes_within_bounds(FSCP_V2_MAX_STATE_BYTES + 1));

        let encoded = encode_state(&WebFscpV2State::default()).expect("encode");
        let mut padded = encoded.as_bytes().to_vec();
        padded.resize(FSCP_V2_MAX_STATE_BYTES, b' ');
        assert!(decode_state(&padded, OWNER).is_ok());
        padded.push(b' ');
        assert_eq!(padded.len(), FSCP_V2_MAX_STATE_BYTES + 1);
        assert!(matches!(
            decode_state(&padded, OWNER),
            Err(WebFscpV2StoreError::Corrupt)
        ));
    }

    #[test]
    fn an_encoded_document_above_the_byte_bound_is_refused() {
        let mut state = WebFscpV2State::default();
        let message_uuid = Uuid::from_u128(0x710);
        state.own_plaintexts.insert(
            message_uuid,
            WebV2OwnPlaintext {
                message_uuid,
                conversation_uuid: uuid(OTHER_EPOCH),
                wire_prefix: wire_prefix(message_uuid),
                created_at: "2026-12-06T10:00:00.000Z".to_owned(),
                plaintext: Value::String("x".repeat(FSCP_V2_MAX_STATE_BYTES)),
            },
        );
        assert!(state_counts_within_bounds(&state));
        assert!(matches!(
            encode_state(&state),
            Err(WebFscpV2StoreError::Serialization)
        ));
    }
}
