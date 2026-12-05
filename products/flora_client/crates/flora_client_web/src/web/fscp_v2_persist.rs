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
//! # Format
//!
//! The payload is versioned camelCase JSON: `{"version":1,"material":…|null,"sessions":[…],
//! "storedInbound":[…],"ratchetPositions":[…],"outbox":[…],"devices":[…],"sealedIdentities":[…]}`.
//! Every byte and secret key is strict unpadded base64url; private halves are deserialized straight
//! into [`Zeroizing`] arrays, so no base64 `String` survives in the rebuilt state. An unknown
//! version, an unknown field, a bad key length or a duplicated map key fails closed: the store is
//! never silently reset to empty.
//!
//! # At rest
//!
//! IndexedDB only ever sees the [`ClientStateEnvelope`] — public header plus AEAD ciphertext. The
//! AAD binds `fscp.v2`, the revision, the key id, the normalized owner and the origin namespace, so
//! a swapped or foreign envelope cannot authenticate.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use flora_client_fscp::normalize_owner;
use flora_client_fscp::v2::{
    FscpV2SessionRecordV2, FscpV2SessionStatus, FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus,
    MessageReplayKeyV2, PersistedOutboundSendV2, RatchetPositionV2, SealedAccountIdentityV2,
    StoredInboundResultV2, decode_base64url_strict_v2, encode_base64url_v2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsOwnedV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsOwnedV2,
    FscpV2PreviewKeyPartsOwnedV2,
};
use flora_client_state::{
    Aead, ClientStateEnvelope, EnvelopeHeader, StateError, StateKind, StateStore, open, seal,
};
use fscp_client::v2::InboundReplayKeysV2;
use fscp_crypto::ed25519::ED25519_SEED_BYTES;
use fscp_crypto::random::SecureRandom;
use fscp_crypto::v2::{ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES, X25519_SECRET_KEY_BYTES};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::fscp::WebSecureRandom;
use super::fscp_v2_store::{WebFscpV2State, WebFscpV2StoreError};
use super::state::WebCryptoAead;
use super::state_store::{IdbStateStore, StateStoreError};

/// State kind the durable FCS-2 store is sealed under (`fscp.v2`).
pub const FSCP_V2_KIND: StateKind = StateKind::FscpV2;

/// Stable `key_id` of the v2 DEK; separate from the v1 `fscp-profile-dek-v1`.
pub const FSCP_V2_DEK_ID: &str = "fscp-v2-dek-v1";

/// Format version of the sealed `fscp.v2` payload this build reads and writes.
const STATE_VERSION: u8 = 1;

/// ML-DSA-65 signing-key seed length (FIPS 204 `ξ`).
const ML_DSA_65_SEED_BYTES: usize = 32;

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
}

impl<S, V> SealedV2Platform<S, V> {
    /// Compose a sealer with a vault.
    #[must_use]
    pub fn new(sealer: S, vault: V) -> Self {
        Self { sealer, vault }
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
                return Ok(None);
            };
            self.sealer.open(&envelope, owner_norm).await.map(Some)
        })
    }

    fn store<'a>(
        &'a self,
        owner_norm: &'a str,
        plaintext: &'a [u8],
    ) -> BoxFuture<'a, Result<(), WebFscpV2StoreError>> {
        Box::pin(async move {
            let revision = match self.vault.read().await? {
                None => 1,
                Some(stored) => {
                    // Authenticate before bumping: a foreign or corrupt envelope is never
                    // overwritten by a fresh revision.
                    let opened = self.sealer.open(&stored, owner_norm).await?;
                    drop(Zeroizing::new(opened));
                    stored.revision.saturating_add(1)
                }
            };
            let envelope = self.sealer.seal(revision, owner_norm, plaintext).await?;
            self.vault.write(envelope).await
        })
    }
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
            .map_err(|_| WebFscpV2StoreError::Serialization)?;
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

/// The browser platform: WebCrypto sealer plus the IndexedDB vault of one origin namespace.
#[must_use]
pub fn web_v2_platform(profile_id: &str) -> SealedV2Platform<WebCryptoV2Sealer, IdbV2Vault> {
    SealedV2Platform::new(
        WebCryptoV2Sealer::new(profile_id),
        IdbV2Vault::new(profile_id),
    )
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

fn map_open_error(error: StateError<super::state::WebCryptoError>) -> WebFscpV2StoreError {
    match error {
        StateError::Envelope(inner) => WebFscpV2StoreError::Envelope(inner),
        StateError::Adapter(_) => WebFscpV2StoreError::Unreadable,
    }
}

// ---------------------------------------------------------------------------
// Sealed payload codec
// ---------------------------------------------------------------------------

/// Versioned camelCase document of the whole v2 store.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedV2StateV1 {
    version: u8,
    material: Option<PersistedMaterialV2>,
    sessions: Vec<PersistedSessionV2>,
    stored_inbound: Vec<PersistedStoredInboundV2>,
    ratchet_positions: Vec<PersistedRatchetPositionV2>,
    outbox: Vec<PersistedOutboundV2>,
    devices: Vec<PersistedDeviceRecordV2>,
    sealed_identities: Vec<PersistedSealedIdentityV2>,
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
    state: serde_json::Value,
    status: PersistedSessionStatusV2,
    consecutive_key_mismatches: u8,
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

/// Serialize the whole store into the sealed payload.
pub(super) fn encode_state(
    state: &WebFscpV2State,
) -> Result<Zeroizing<String>, WebFscpV2StoreError> {
    let persisted = PersistedV2StateV1 {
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
    };
    serde_json::to_string(&persisted)
        .map(Zeroizing::new)
        .map_err(|_| WebFscpV2StoreError::Serialization)
}

/// Rebuild the store from the sealed payload, failing closed on any unknown shape.
pub(super) fn decode_state(
    plaintext: &[u8],
    owner_norm: &str,
) -> Result<WebFscpV2State, WebFscpV2StoreError> {
    let persisted: PersistedV2StateV1 =
        serde_json::from_slice(plaintext).map_err(|_| WebFscpV2StoreError::Corrupt)?;
    if persisted.version != STATE_VERSION {
        return Err(WebFscpV2StoreError::UnsupportedVersion {
            found: persisted.version,
        });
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
            state: record.state.clone(),
            status: PersistedSessionStatusV2::from_status(record.status)?,
            consecutive_key_mismatches: record.consecutive_key_mismatches,
        })
    }

    fn into_record(self) -> FscpV2SessionRecordV2 {
        FscpV2SessionRecordV2 {
            session_id: self.session_id,
            own_device_uuid: self.own_device_uuid,
            state: self.state,
            status: self.status.into_status(),
            consecutive_key_mismatches: self.consecutive_key_mismatches,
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
impl core::fmt::Debug for PersistedV2StateV1 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PersistedV2StateV1")
            .field("version", &self.version)
            .field("has_material", &self.material.is_some())
            .field("sessions", &self.sessions.len())
            .field("stored_inbound", &self.stored_inbound.len())
            .field("ratchet_positions", &self.ratchet_positions.len())
            .field("outbox", &self.outbox.len())
            .field("devices", &self.devices.len())
            .field("sealed_identities", &self.sealed_identities.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_kind_and_dek_ids_are_pinned() {
        assert_eq!(FSCP_V2_KIND.as_str(), "fscp.v2");
        assert_eq!(FSCP_V2_DEK_ID, "fscp-v2-dek-v1");
        assert_ne!(FSCP_V2_DEK_ID, super::super::fscp::FSCP_PROFILE_DEK_ID);
    }

    #[test]
    fn an_unknown_version_fails_closed() {
        let error = decode_state(
            br#"{"version":2,"material":null,"sessions":[],"storedInbound":[],"ratchetPositions":[],"outbox":[],"devices":[],"sealedIdentities":[]}"#,
            "owner",
        )
        .err()
        .expect("version 2 must be rejected");
        assert!(matches!(
            error,
            WebFscpV2StoreError::UnsupportedVersion { found: 2 }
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
    }
}
