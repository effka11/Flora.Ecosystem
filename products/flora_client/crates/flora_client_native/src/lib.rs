//! `flora-client-native` — native adapters of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. Role and dependency rule: `next_architecture.md` §8.1; crate rules:
//! `architecture.md` §2.3; mobile security: `documents/security/ffi_abi.md`,
//! `documents/security/token_lifecycle.md`.
//!
//! This crate is the native compositor the FFI consumes: it re-exports the core surface the
//! native host is allowed to see (session controller, ports, token seam), composes the FSCP
//! orchestration over native adapters ([`NativeFscpFacade`]), and supplies the platform adapters
//! the core requires — a wall clock, an OS randomness source for jitter, a fail-closed CSPRNG for
//! key material — plus a telemetry sink. Kernel adapters (`economy`, `personhood`, `frc`) are
//! feature-gated modules and are deliberately absent from the base build.
//!
//! ## Boundaries
//!
//! - **No I/O beyond the OS adapters.** No network, no HTTP client: the FFI host drives transport
//!   in a later W9a slice.
//! - **No secrets in the UI path.** [`MemoryTokenStore`] keeps the pair in process memory only;
//!   the OS keystore adapter is host glue and lands with W9a (`ffi_abi.md` §6).
//! - **Only `flora-client` and the FSCP orchestration internally.** No Social, no apps
//!   (`architecture.md` §2.3); the FSCP facade is composed here, not in the FFI crate.

mod clock;
mod fscp;
mod rng;
mod telemetry;
mod token_store;

pub use clock::NativeClock;
pub use fscp::{
    NativeFscpFacade, NativeOwnerGate, NativeProfileStore, NativeProfileStoreError,
    NativeProfileSummary, NativeSleeper,
};
pub use rng::{NativeCryptoRng, NativeRng};
pub use telemetry::{NativeTelemetry, NativeTelemetryCounters};
pub use token_store::MemoryTokenStore;

// The core surface the FFI is allowed to reach through this crate (no direct `flora-client`
// dependency exists in `flora-client-ffi`, `tools/architecture.toml` adjacency).
pub use flora_client::{
    BearerSessionTransport, Clock, DisconnectReason, RefreshRefusal, RefreshResult, Rng,
    SessionController, SessionMeta, SessionState, SessionTokens, SessionTransport, Telemetry,
    TelemetryEvent, TokenStore, TokenStoreError, TransportFailureClass,
};
