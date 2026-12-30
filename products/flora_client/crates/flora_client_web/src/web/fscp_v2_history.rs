//! Encrypted history backup v2 (`fscp_v2.md` §10.5, D73): web-facing re-export of the
//! `fscp-client` record/plaintext primitives.
//!
//! The chat profile (`social.web` route group) owns the HTTP sync, the device-scoped state and
//! the password handoff; the byte layout (AAD, deterministic default KDF, seal/open, merge,
//! `FscpMessagePlaintext` normalization) stays in `fscp-client` and is shared with Android/TS.

pub use fscp_client::v2::history_backup::*;
