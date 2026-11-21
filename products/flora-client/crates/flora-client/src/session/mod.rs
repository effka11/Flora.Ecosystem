//! Auth/session state (`W2b2`).
//!
//! Two layers, split by `token-lifecycle.md`:
//!
//! - [`state`] and [`controller`] are **token-free** and always compiled: the session state, the
//!   two-factor challenge and the refresh single-flight the shell and the UI consume.
//! - [`tokens`] is the native owner surface (`TokenStore`/`SessionTransport`) behind the
//!   `native-session` feature. Web never enables it: the browser shell owns `__Host-` cookies and
//!   the wasm artifact cannot name a token type.
//!
//! Persistence of `session.meta` is still absent: `flora-client-state` gains
//! `StateStore`/`ClientStateEnvelope` in P3-4, and the core must not write state before that.

pub mod controller;
pub mod state;
#[cfg(feature = "native-session")]
pub mod tokens;

pub use controller::{RefreshRefusal, SessionController};
pub use state::{RefreshResult, SessionMeta, SessionState};
#[cfg(feature = "native-session")]
pub use tokens::{
    BearerSessionTransport, SessionTokens, SessionTransport, TokenStore, TokenStoreError,
};
