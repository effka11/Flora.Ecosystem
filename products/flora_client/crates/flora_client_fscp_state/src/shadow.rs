//! Apply a shadow import plan: read, decide, seal, write (`legacy_state_migration.md` §2.2).
//!
//! The adapter supplies the two platform pieces — [`StateStore`] and [`AeadAdapter`] — and this
//! function owns the order and the idempotency:
//!
//! 1. read the stored envelope of the kind;
//! 2. recover the stored `migration_id` from the decrypted payload (`fscp.profile` recomputes the
//!    content-addressed id from the stored record, because its payload carries no id);
//! 3. [`existing_import_decision`] — same id is a no-op, another id fails closed;
//! 4. seal a fresh revision-1 envelope and write it.
//!
//! A failure between two kinds leaves the earlier ones written; re-running the plan is idempotent,
//! which is exactly the `torn-write` fixture's expectation. Nothing is ever overwritten and no
//! legacy source is touched here.

use flora_client_state::{
    Aead, AeadAdapter, ClientStateEnvelope, EnvelopeHeader, StateError, StateKind, StateStore,
    open, seal,
};
use fscp_client::FscpProfileRecord;

use crate::import::{
    FIRST_IMPORT_REVISION, ImportDecision, LegacyKeyBackupMigration, LegacySessionMigration,
    ShadowImportError, ShadowImportPlan, ShadowImportStep, existing_import_decision,
    migration_id_for_profile,
};

/// The single shadow DEK and the AEAD tag the platform uses.
///
/// `kind → DEK` (one DEK per kind) is the `W2c4` keyring; the minimal `W2c1a` writer seals every
/// shadow kind with one non-extractable key.
#[derive(Debug, Clone, Copy)]
pub struct ShadowWriteOptions<'a> {
    /// Normalized account id; part of the AAD.
    pub account_id: &'a str,
    /// Origin namespace (`<origin>.shadow.v1`); part of the AAD.
    pub profile_id: &'a str,
    /// DEK identifier recorded in the envelope header.
    pub key_id: &'a str,
    /// AEAD tag; fixes the nonce length.
    pub aead: Aead,
}

/// What the run did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShadowImportApplied {
    /// Kinds written by this run.
    pub written: Vec<StateKind>,
    /// Kinds already holding this import (no-op).
    pub already_imported: Vec<StateKind>,
}

impl ShadowImportApplied {
    /// Render the result for the wasm facade: `{written: [kind], alreadyImported: [kind]}`.
    ///
    /// Kind names are the frozen wire strings, so the driver never maps variants.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        let names = |kinds: &[StateKind]| {
            kinds
                .iter()
                .map(|kind| serde_json::Value::from(kind.as_str()))
                .collect::<Vec<_>>()
        };
        serde_json::json!({
            "written": names(&self.written),
            "alreadyImported": names(&self.already_imported),
        })
    }
}

/// Why the run stopped.
#[derive(Debug, thiserror::Error)]
pub enum ShadowImportApplyError<StoreError, AeadError>
where
    StoreError: std::error::Error + 'static,
    AeadError: std::error::Error + 'static,
{
    /// The plan or an existing envelope belongs to another import.
    #[error(transparent)]
    Import(#[from] ShadowImportError),
    /// The storage engine failed.
    #[error("state store failed")]
    Store(#[source] StoreError),
    /// The platform AEAD failed.
    #[error(transparent)]
    State(#[from] StateError<AeadError>),
}

/// Apply `plan` to `store`, sealing with `aead`/`key` and drawing nonces from `nonces`.
///
/// `nonces(len)` must return a fresh CSPRNG nonce of exactly `len` bytes; it is consulted only for
/// kinds this run actually writes.
///
/// # Errors
///
/// [`ShadowImportApplyError::Import`] for a foreign source,
/// [`ShadowImportApplyError::Store`] for a storage failure,
/// [`ShadowImportApplyError::State`] for an AEAD/header failure,
/// [`ShadowImportApplyError::StoredPayload`] when a stored payload cannot be read.
pub async fn apply_shadow_import<S, K, N>(
    store: &mut S,
    aead: &K,
    key: &K::Key,
    plan: &ShadowImportPlan,
    options: &ShadowWriteOptions<'_>,
    mut nonces: N,
) -> Result<ShadowImportApplied, ShadowImportApplyError<S::Error, K::Error>>
where
    S: StateStore,
    K: AeadAdapter,
    N: FnMut(usize) -> Vec<u8>,
{
    let mut applied = ShadowImportApplied::default();

    if plan.account_id != options.account_id.trim().to_lowercase() {
        return Err(ShadowImportError::ForeignOwner.into());
    }
    if plan.profile_id != options.profile_id {
        return Err(ShadowImportError::ProfileMismatch.into());
    }

    for step in &plan.steps {
        if step.kind != step.payload.kind() || step.revision != FIRST_IMPORT_REVISION {
            return Err(ShadowImportError::InvalidPlan.into());
        }
        let stored = store
            .read(step.kind)
            .await
            .map_err(ShadowImportApplyError::Store)?;

        let stored_migration_id = match &stored {
            None => None,
            Some(envelope) => {
                let plaintext = open(
                    aead,
                    key,
                    step.kind,
                    envelope,
                    options.account_id,
                    options.profile_id,
                )
                .await?;
                Some(stored_id(step, &plaintext, options.account_id)?)
            }
        };

        match existing_import_decision(stored_migration_id.as_deref(), step)? {
            ImportDecision::NoOp => {
                applied.already_imported.push(step.kind);
                continue;
            }
            ImportDecision::Write => {}
        }

        let plaintext = step.payload.to_json()?;
        let plaintext =
            serde_json::to_vec(&plaintext).map_err(|_| ShadowImportError::Serialization)?;
        let nonce = nonces(options.aead.nonce_len());
        let envelope: ClientStateEnvelope = seal(
            aead,
            key,
            &EnvelopeHeader {
                kind: step.kind,
                revision: step.revision,
                key_id: options.key_id,
                aead: options.aead,
                nonce: &nonce,
                account_id: options.account_id,
                profile_id: options.profile_id,
            },
            &plaintext,
        )
        .await?;
        store
            .write(envelope)
            .await
            .map_err(ShadowImportApplyError::Store)?;
        applied.written.push(step.kind);
    }

    Ok(applied)
}

/// Recover the `migration_id` a stored payload was written with.
fn stored_id(
    step: &ShadowImportStep,
    plaintext: &[u8],
    account_id: &str,
) -> Result<String, ShadowImportError> {
    match step.kind {
        StateKind::FscpProfile => {
            let record: FscpProfileRecord =
                serde_json::from_slice(plaintext).map_err(|_| ShadowImportError::Serialization)?;
            migration_id_for_profile(account_id, &record)
        }
        StateKind::FscpKeyBackup => {
            let migration: LegacyKeyBackupMigration =
                serde_json::from_slice(plaintext).map_err(|_| ShadowImportError::Serialization)?;
            Ok(migration.migration_id)
        }
        StateKind::FscpSession => {
            let migration: LegacySessionMigration =
                serde_json::from_slice(plaintext).map_err(|_| ShadowImportError::Serialization)?;
            Ok(migration.migration_id)
        }
        _ => Err(ShadowImportError::Serialization),
    }
}
