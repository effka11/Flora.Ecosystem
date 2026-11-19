//! `flora-client-fscp` — the FSCP transport/orchestration surface of the functional product
//! Flora.Client.
//!
//! Owner: `Flora.Client`. Placement, role and dependency rule: `next-architecture.md` §8.1.
//!
//! # Role
//!
//! This crate is the transport half of `products/FSCP/ts/src/resilience.ts` and the bootstrap/sync
//! orchestration (`bootstrap.ts`, `syncOnLogin.ts`, `keys.ts`) that the I/O-free kernel
//! `fscp-client` deliberately leaves out. Landed so far: the resilience layer
//! (`with_fscp_retry`, `FscpDeadline`, `classify_transport_failure`), the ports the orchestration
//! pulls its side effects through, local-material storage
//! ([`load_fscp_local_material`] / [`persist_fscp_local_material`] /
//! [`clear_fscp_material_for_user`]) and the key-backup bootstrap helpers
//! ([`bootstrap_plaintext_from_local_material`] /
//! [`restore_local_material_from_backup_plaintext`]). The remaining orchestration arrives in later
//! waves.
//!
//! # Boundaries
//!
//! - **No I/O.** No network, no filesystem, no `std::time::now`, no ambient RNG, no globals and no
//!   `cfg(target_arch)`. Every side effect is pulled through a port: time from `Clock`, randomness
//!   from `Rng`, timers from [`Sleeper`], the server from [`E2eApi`], Argon2id from [`Kdf`],
//!   profile storage from [`KeyStorage`] and reporting from `Telemetry`.
//! - **Async without a runtime.** Trait methods that await are declared `-> impl Future` (RPITIT),
//!   the retry driver and the store functions are `async fn`, and there is no `tokio`/`futures`
//!   dependency, so tests drive the code synchronously with a hand-written executor.
//! - **One taxonomy.** Failure classes are `fscp_client::FscpTransportFailureClass` and
//!   `fscp_client::FscpBackupErrorKind`; transport failures reuse `flora_client::TransportError`;
//!   material decoding reuses `fscp_client::FscpLocalMaterialError`. No parallel taxonomy is
//!   introduced.
//! - **No state ownership.** This crate only reads the `fscp.profile` state-kind mapping
//!   ([`FSCP_PROFILE_STATE_KIND`]); persistence stays with the host adapter behind [`KeyStorage`],
//!   and the writer of `fscp.*` state remains `flora-client-fscp-state`.

mod key_backup_bootstrap;
mod keys;
mod port;
mod resilience;

pub use key_backup_bootstrap::{
    ConversationKeyBackup, FscpKeyBackupBootstrapError, KeyBackupPlaintext, KeyEpochBackupEntry,
    KeyEpochStatus, bootstrap_plaintext_from_local_material,
    restore_local_material_from_backup_plaintext,
};
pub use keys::{
    FscpKeyMaterialError, FscpLocalMaterial, FscpLocalMaterialError, FscpProfileRecord,
    agreement_public_key_base64_url, clear_fscp_material_for_user,
    derive_agreement_public_key_bytes, load_fscp_local_material, local_material_self_check,
    persist_fscp_local_material,
};
pub use port::{Argon2idParams, E2eApi, FSCP_PROFILE_STATE_KIND, Kdf, KeyStorage, Sleeper};
pub use resilience::{
    FSCP_RESOLVE_DEADLINE_MS, FSCP_RETRY_ATTEMPTS, FSCP_RETRY_DELAYS_MS, FscpDeadline,
    FscpOperationError, FscpRetryOptions, RetryAttemptObserver, classify_transport_failure,
    create_fscp_deadline, with_fscp_retry,
};

// Reused unchanged from `flora-client` (`next-architecture.md` §8.1): the core defines these
// ports and this crate pulls its side effects through them, so it re-exports rather than redefines.
pub use flora_client::{Clock, Rng, Telemetry, TransportError};
