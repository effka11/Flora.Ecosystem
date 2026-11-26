//! `flora-client-native` — native adapters of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. Role and dependency rule: `next_architecture.md` §8.1; crate rules:
//! `architecture.md` §2.3; mobile security: `documents/security/ffi_abi.md`,
//! `documents/security/token_lifecycle.md`.
//!
//! This crate is the native compositor the FFI consumes: it re-exports the core surface the
//! native host is allowed to see (session controller, ports, token seam) and supplies the two
//! platform adapters the core requires — a wall clock and an OS randomness source — plus a
//! telemetry sink. Kernel adapters (`economy`, `personhood`, `frc`) are feature-gated modules and
//! are deliberately absent from the base build.
//!
//! ## Boundaries
//!
//! - **No I/O beyond the OS adapters.** No network, no HTTP client: the FFI host drives transport
//!   in a later W9a slice.
//! - **No secrets in the UI path.** [`MemoryTokenStore`] keeps the pair in process memory only;
//!   the OS keystore adapter is host glue and lands with W9a (`ffi_abi.md` §6).
//! - **Only `flora-client` internally.** No FSCP, no Social, no apps (`architecture.md` §2.3).

mod clock;
mod rng;
mod telemetry;
mod token_store;

pub use clock::NativeClock;
pub use rng::NativeRng;
pub use telemetry::{NativeTelemetry, NativeTelemetryCounters};
pub use token_store::MemoryTokenStore;

// The core surface the FFI is allowed to reach through this crate (no direct `flora-client`
// dependency exists in `flora-client-ffi`, `tools/architecture.toml` adjacency).
pub use flora_client::{
    BearerSessionTransport, Clock, DisconnectReason, RefreshRefusal, RefreshResult, Rng,
    SessionController, SessionMeta, SessionState, SessionTokens, SessionTransport, Telemetry,
    TelemetryEvent, TokenStore, TokenStoreError, TransportFailureClass,
};
