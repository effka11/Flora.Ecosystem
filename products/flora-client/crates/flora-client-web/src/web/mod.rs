//! Web adapters for the `core` profile and the minimal wasm-bindgen facade.
//!
//! `next-architecture.md` §8.1 splits the family by direction: `flora-client` *defines* the ports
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
//! The adapters are Rust API for the later `wasm-entry` composition (Stage 2B, P4). Only
//! [`SignalsCore`] is exported across the wasm boundary.
//!
//! # Deliberately absent
//!
//! The production entry facade (`entry_abi_version`, `start`, `hydrate`, `on_sw_message`,
//! `on_browser_event`), the `apps/<App>/wasm-entry` cdylib and the export-allowlist gate are
//! Stage 2B (P4), not this slice: `next-architecture.md` §8.1 «Entry contract» fixes that surface
//! for the route-group entry artifact, and `flora-client-web` stays a library that the entry calls.
//! IndexedDB/`Storage` adapters, the session/token surfaces and the `chat` profile likewise belong
//! to later slices.

pub mod clock;
pub mod facade;
pub mod rng;
#[cfg(feature = "fscp")]
pub mod state;
#[cfg(feature = "fscp")]
pub mod state_store;
pub mod telemetry;
pub mod transport;

mod outcome;

pub use clock::WebClock;
pub use facade::{CoreInitError, SignalsCore};
pub use rng::WebRng;
#[cfg(feature = "fscp")]
pub use state::{WebCryptoAead, WebCryptoError, generate_aes_gcm_key, state_aead_self_check};
#[cfg(feature = "fscp")]
pub use state_store::{IdbStateStore, StateStoreError, state_store_self_check};
pub use telemetry::ConsoleTelemetry;
pub use transport::{FetchStream, FetchTransport};
