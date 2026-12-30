//! Web adapters for the `core` profile and the minimal wasm-bindgen facade.
//!
//! `architecture.md` §8.1 splits the family by direction: `flora-client` *defines* the ports
//! and *uses* them; `flora-client-web` *implements* them over browser APIs. Nothing here makes a
//! transport or domain decision — each adapter translates one platform call into exactly one
//! `flora_client` shape and maps every platform failure into [`flora_client::TransportError`], so
//! the core keeps classifying without knowing it runs under wasm.
//!
//! | Port | Adapter | Platform source |
//! | --- | --- | --- |
//! | [`flora_client::Clock`] | [`WebClock`] | `Date.now()` |
//! | [`flora_client::Rng`] | [`WebRng`] | `crypto.getRandomValues` |
//! | [`flora_client::Telemetry`] | [`ConsoleTelemetry`] | `console.log` |
//! | [`flora_client::Transport`] | [`FetchTransport`] | `fetch` |
//! | [`flora_client::TransportStream`] | [`FetchStream`] | `Response.body` `ReadableStream` reader |
//!
//! The `fscp` profile adds the client-state surface (`client_state_envelope.md` §3/§4):
//!
//! | Port | Adapter | Platform source |
//! | --- | --- | --- |
//! | [`flora_client_state::AeadAdapter`] | [`WebCryptoAead`] | `crypto.subtle.encrypt`/`decrypt`, AES-256-GCM |
//! | [`flora_client_state::KekAdapter`] | [`WebCryptoKek`] | `crypto.subtle.wrapKey`/`unwrapKey`, AES-256-GCM |
//! | [`flora_client_state::MacAdapter`] | [`WebCryptoMac`] | `crypto.subtle.sign`/`verify`, HMAC-SHA-256 |
//! | [`flora_client_state::StateStore`] | [`IdbStateStore`] | IndexedDB `envelopes`/`keys` |
//! | [`flora_client_state::KeyMetaStore`] | [`IdbKeyMetaStore`] | IndexedDB `keyMeta` |
//! | `flora_client_fscp::E2eApi` | [`fscp_transport::WebE2eApi`] | the host JS callback stored by `fscp_transport_set` |
//!
//! The `fcs2` feature adds the FCS-2 storage seam ([`fscp_v2_store`]): the v2 replay, outbox,
//! device and session ports over one bounded `RefCell`, plus the private device material of one
//! device/epoch. [`fscp_v2_persist`] is its durability adapter: the whole state is sealed as one
//! `fscp.v2` envelope under a non-extractable DEK in the same IndexedDB profile, and only the
//! ciphertext ever reaches disk. [`fscp_v2_epoch`] is the platform-neutral bootstrap host: the
//! `postEpochs` transport operation, the closed request/outcome DTOs and the persist-before-POST
//! orchestration; the wasm export is a later slice.
//!
//! The adapters are Rust API for the later `wasm-entry` composition (Stage 2B, P4). Only the
//! facade functions are exported across the wasm boundary: [`SignalsCore`], the state self-checks,
//! `planShadowImport`/`applyShadowImport`, `dryRunProductionImport` and the `fscp` facade
//! ([`fscp_facade`]: ABI version, opaque session state, DM open, safety number, the transport-free
//! profile surface and the four orchestration entries over [`fscp_transport`]).
//!
//! # Deliberately absent
//!
//! The production entry facade (`entry_abi_version`, `start`, `hydrate`, `on_sw_message`,
//! `on_browser_event`), the `apps/<App>/wasm-entry` cdylib and the export-allowlist gate are
//! Stage 2B (P4), not this slice: `architecture.md` §8.1 «Entry contract» fixes that surface
//! for the route-group entry artifact, and `flora-client-web` stays a library that the entry calls.
//! `localStorage`/`Storage` adapters, the session/token surfaces and the `chat` profile likewise
//! belong to later slices.

pub mod clock;
#[cfg(feature = "bindings")]
pub mod facade;
#[cfg(feature = "fscp")]
pub mod fscp;
#[cfg(feature = "fscp")]
pub mod fscp_facade;
#[cfg(feature = "fscp")]
pub mod fscp_transport;
#[cfg(feature = "fcs2")]
pub mod fscp_v2_epoch;
#[cfg(feature = "fcs2")]
pub mod fscp_v2_facade;
#[cfg(feature = "fcs2")]
pub mod fscp_v2_history;
#[cfg(feature = "fcs2")]
pub mod fscp_v2_persist;
#[cfg(feature = "fcs2")]
pub mod fscp_v2_store;
#[cfg(all(feature = "bindings", feature = "fscp"))]
pub mod production_import;
pub mod rng;
#[cfg(feature = "fscp")]
pub mod state;
#[cfg(feature = "fscp")]
pub mod state_db;
#[cfg(feature = "fscp")]
pub mod state_keys;
#[cfg(feature = "fscp")]
pub mod state_store;
pub mod telemetry;
pub mod transport;

#[cfg(feature = "bindings")]
mod outcome;

pub use clock::WebClock;
#[cfg(feature = "bindings")]
pub use facade::{CoreInitError, SignalsCore};
#[cfg(feature = "fscp")]
pub use fscp::{
    FSCP_PROFILE_DEK_ID, FSCP_PROFILE_KIND, SerialExecutor, WebFscpKeyStorage, WebFscpStorageError,
    WebLocksExecutor, WebSecureRandom, WebSleeper, lock_name, profile_dek_slot,
};
#[cfg(feature = "fscp")]
pub use fscp_facade::{
    FSCP_FACADE_ABI_VERSION, FscpFacadeErrorCode, FscpSessionState, fscp_abi_version,
    fscp_check_epoch, fscp_ensure_key_backup, fscp_import_session_state, fscp_open_dm_envelope,
    fscp_resolve_material, fscp_safety_number, fscp_sync_on_login,
};
#[cfg(all(feature = "bindings", feature = "fscp"))]
pub use fscp_transport::set_transport;
#[cfg(feature = "fscp")]
pub use fscp_transport::{
    FscpTransportOperation, FscpTransportReply, FscpTransportRequest, FscpV2EpochReply,
    JsTransport, WasmJsTransport, WebE2eApi, configured_api, parse_epoch_reply,
    parse_transport_reply,
};
#[cfg(feature = "fcs2")]
pub use fscp_v2_epoch::{
    WebV2BootstrapOutcomeV2, WebV2BootstrapRequestV2, WebV2EpochApi, bootstrap_epoch_with,
    discard_pending_bootstrap,
};
#[cfg(all(feature = "fcs2", feature = "bindings", target_arch = "wasm32"))]
pub use fscp_v2_facade::FscpV2Handle;
#[cfg(feature = "fcs2")]
pub use fscp_v2_facade::{
    WebFscpV2FacadeError, WebFscpV2FacadeErrorCode, WebV2ApplyD2dRequest, WebV2BackupApi,
    WebV2CheckedReceiveOutcome, WebV2DeviceRef, WebV2Handshake, WebV2InboundRequest,
    WebV2MaterialSpec, WebV2MaterialState, WebV2ReceiveOutcome, WebV2ReceiveOutcomeKind,
    WebV2ReceiveRequest, WebV2RestoreBackupRequest, WebV2SendAttemptOutcome, WebV2SendRecipient,
    WebV2SendRequest, WebV2SendRetryAction, WebV2SendRetryActionKind, WebV2SenderDeviceStatus,
    restore_key_backup_with_api, rotate_key_backup_passphrase_with_api,
};
#[cfg(all(feature = "fcs2", target_arch = "wasm32"))]
pub use fscp_v2_persist::clear_v2_store;
#[cfg(feature = "fcs2")]
pub use fscp_v2_persist::{
    FSCP_V2_DEK_ID, FSCP_V2_KIND, FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS, IdbV2Vault,
    SealedV2Platform, V2StatePlatform, V2StateSealer, V2StateVault, WebCryptoV2Sealer,
    web_v2_platform,
};
#[cfg(feature = "fcs2")]
pub use fscp_v2_store::{WebFscpV2Store, WebFscpV2StoreError};
#[cfg(all(feature = "bindings", feature = "fscp"))]
pub use production_import::dry_run_production_import_facade;
pub use rng::WebRng;
#[cfg(feature = "fscp")]
pub use state::{WebCryptoAead, WebCryptoError, generate_aes_gcm_key, state_aead_self_check};
#[cfg(feature = "fscp")]
pub use state_db::{
    ENVELOPES_STORE, KEY_META_STORE, KEYS_STORE, STATE_DB_NAME, STATE_DB_STORES, STATE_DB_VERSION,
    StateDbError, open_state_db,
};
#[cfg(feature = "fscp")]
pub use state_keys::{
    IdbKeyMetaStore, KeyMetaStoreError, WebCryptoKek, WebCryptoMac, generate_kek,
    state_keyring_self_check,
};
#[cfg(feature = "fscp")]
pub use state_store::{IdbStateStore, StateStoreError, state_store_self_check};
pub use telemetry::ConsoleTelemetry;
pub use transport::{FetchStream, FetchTransport};
