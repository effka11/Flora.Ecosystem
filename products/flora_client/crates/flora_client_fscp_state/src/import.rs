//! Shadow import plan: legacy TS FSCP storage → `ClientStateEnvelope` payloads
//! (`legacy_state_migration.md` §2/§3, `W2c1a`).
//!
//! This is the I/O-free half of the migration. The web/native adapter reads the legacy sources
//! (sealed vault → `localStorage` profile → flat keys, and the decrypted server key backup) and
//! hands them here; the planner decides what to write, under which kind and with which
//! `migration_id`, but writes nothing itself.
//!
//! Rules implemented here, all from the spec:
//!
//! - **Owner guard.** `account_id` is the server session's `userUuid.trim().to_lowercase()`, never
//!   the legacy tag. A legacy tag that names another account aborts the import and leaves the
//!   sources untouched ([`ShadowImportError::ForeignOwner`]).
//! - **First import only.** Each step carries `revision = 1` and a deterministic
//!   `migration_id = uuidv5(account | kind | canonical payload)`; a re-run produces the same ids,
//!   and [`existing_import_decision`] turns a stored envelope into a no-op or a fail-closed error.
//!   `fscp.keyBackup`/`fscp.session` carry the id inside their payload (the spec's payload shape);
//!   `fscp.profile` payload is the record itself, so its id lives on the step and in the non-secret
//!   import marker.
//! - **No ciphertext copy.** `fscp.keyBackup` keeps metadata plus the epoch set; the server
//!   ciphertext stays the server's source of truth.
//! - **Shadow namespace.** The caller passes `profile_id` (`social.web.shadow.v1` for the Social
//!   shadow import); the production namespace is never a parameter of this slice.

use flora_client_state::StateKind;
use fscp_client::{FscpProfileRecord, KeyBackupPayload, KeyBackupPlaintext, KeyEpochStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Revision of the first import of a kind (`legacy_state_migration.md` §2.2).
pub const FIRST_IMPORT_REVISION: u64 = 1;

/// The decrypted server key backup the adapter opened during the import.
#[derive(Clone, Copy)]
pub struct ShadowKeyBackupSource<'a> {
    /// The server payload (`KeyBackupPayloadOut`); its ciphertext is not copied.
    pub payload: &'a KeyBackupPayload,
    /// The plaintext the kernel decrypted with the account password.
    pub plaintext: &'a KeyBackupPlaintext,
}

impl core::fmt::Debug for ShadowKeyBackupSource<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ShadowKeyBackupSource")
            .field("payload", &"<redacted>")
            .field("plaintext", &"<redacted>")
            .finish()
    }
}

/// Everything the adapter managed to read from the legacy sources.
#[derive(Clone, Copy)]
pub struct ShadowImportInput<'a> {
    /// `userUuid.trim().to_lowercase()` of the current server session.
    pub account_id: &'a str,
    /// Storage namespace of the import (`social.web.shadow.v1` for Social web).
    pub profile_id: &'a str,
    /// Legacy owner tag (`flora.fscp.ownerUserUuid`), raw; the guard normalizes it.
    pub legacy_owner: Option<&'a str>,
    /// Resolved profile: sealed vault, then `localStorage`, then the legacy flat keys.
    pub profile: Option<&'a FscpProfileRecord>,
    /// Decrypted key backup, when the account has one and it opened.
    pub key_backup: Option<ShadowKeyBackupSource<'a>>,
}

impl core::fmt::Debug for ShadowImportInput<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ShadowImportInput")
            .field("account_id", &self.account_id)
            .field("profile_id", &self.profile_id)
            .field("legacy_owner", &self.legacy_owner)
            .field("profile", &self.profile.map(|_| "<redacted>"))
            .field("key_backup", &self.key_backup.map(|_| "<redacted>"))
            .finish()
    }
}

/// One `fscp.session` conversation entry: opaque legacy material, never reinterpreted.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacySessionConversation {
    /// Conversation the key belongs to.
    pub conversation_uuid: String,
    /// Conversation key, base64url.
    pub conversation_key_base64_url: String,
    /// Legacy ratchet state, base64url; opaque.
    pub ratchet_state_base64_url: String,
    /// Status of the epoch the key came from.
    pub status: KeyEpochStatus,
}

impl core::fmt::Debug for LegacySessionConversation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LegacySessionConversation")
            .field("conversation_uuid", &self.conversation_uuid)
            .field("conversation_key_base64_url", &"<redacted>")
            .field("ratchet_state_base64_url", &"<redacted>")
            .field("status", &self.status)
            .finish()
    }
}

/// `fscp.session` payload: the legacy conversation material of the decrypted backup.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacySessionMigration {
    /// Deterministic id of this import step.
    pub migration_id: String,
    /// `backupRevision` of the server backup the material came from.
    pub backup_revision: u64,
    /// `epochSetRevision` of that backup.
    pub epoch_set_revision: u64,
    /// Conversation keys, in backup order (all epochs).
    pub conversations: Vec<LegacySessionConversation>,
}

impl core::fmt::Debug for LegacySessionMigration {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LegacySessionMigration")
            .field("migration_id", &self.migration_id)
            .field("backup_revision", &self.backup_revision)
            .field("epoch_set_revision", &self.epoch_set_revision)
            .field("conversations", &self.conversations.len())
            .finish()
    }
}

/// `fscp.keyBackup` payload: backup metadata and the epoch set, without the ciphertext.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyKeyBackupMigration {
    /// Deterministic id of this import step.
    pub migration_id: String,
    /// `backupRevision` of the server backup.
    pub backup_revision: u64,
    /// `backupKeyId` of the server backup.
    pub backup_key_id: String,
    /// `primaryKeyEpochId` of the decrypted plaintext.
    pub primary_key_epoch_id: String,
    /// `epochSetRevision` of the server backup.
    pub epoch_set_revision: u64,
    /// `epochSetHashBase64Url` binding the epoch set.
    pub epoch_set_hash_base64_url: String,
    /// Argon2id parameters the backup was sealed with.
    pub kdf: fscp_client::KdfParams,
    /// The epoch set from the decrypted plaintext.
    pub key_epochs: Vec<fscp_client::KeyEpochBackupEntry>,
}

impl core::fmt::Debug for LegacyKeyBackupMigration {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LegacyKeyBackupMigration")
            .field("migration_id", &self.migration_id)
            .field("backup_revision", &self.backup_revision)
            .field("backup_key_id", &self.backup_key_id)
            .field("primary_key_epoch_id", &self.primary_key_epoch_id)
            .field("epoch_set_revision", &self.epoch_set_revision)
            .field("epoch_set_hash_base64_url", &self.epoch_set_hash_base64_url)
            .field("kdf", &self.kdf)
            .field("key_epochs", &self.key_epochs.len())
            .finish()
    }
}

/// Envelope plaintext of one import step.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShadowPayload {
    /// `fscp.profile` — the record as the legacy storage holds it.
    Profile(FscpProfileRecord),
    /// `fscp.keyBackup`.
    KeyBackup(LegacyKeyBackupMigration),
    /// `fscp.session`.
    Session(LegacySessionMigration),
}

impl core::fmt::Debug for ShadowPayload {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Profile(_) => f.write_str("Profile(<redacted>)"),
            Self::KeyBackup(_) => f.write_str("KeyBackup(<redacted>)"),
            Self::Session(_) => f.write_str("Session(<redacted>)"),
        }
    }
}

impl ShadowPayload {
    /// Kind this payload is stored under.
    #[must_use]
    pub const fn kind(&self) -> StateKind {
        match self {
            Self::Profile(_) => StateKind::FscpProfile,
            Self::KeyBackup(_) => StateKind::FscpKeyBackup,
            Self::Session(_) => StateKind::FscpSession,
        }
    }

    /// Plaintext as the adapter serializes it into the envelope.
    ///
    /// # Errors
    ///
    /// [`ShadowImportError::Serialization`] when a payload cannot be serialized (cannot happen for
    /// these shapes, but the adapter must not unwrap).
    pub fn to_json(&self) -> Result<Value, ShadowImportError> {
        match self {
            Self::Profile(record) => {
                serde_json::to_value(record).map_err(|_| ShadowImportError::Serialization)
            }
            Self::KeyBackup(migration) => {
                serde_json::to_value(migration).map_err(|_| ShadowImportError::Serialization)
            }
            Self::Session(migration) => {
                serde_json::to_value(migration).map_err(|_| ShadowImportError::Serialization)
            }
        }
    }
}

/// One planned envelope write.
#[derive(Clone, PartialEq, Eq)]
pub struct ShadowImportStep {
    /// Kind the envelope is written to.
    pub kind: StateKind,
    /// First and only import revision (`1`).
    pub revision: u64,
    /// Deterministic id of this import step.
    pub migration_id: String,
    /// Envelope plaintext.
    pub payload: ShadowPayload,
}

impl core::fmt::Debug for ShadowImportStep {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ShadowImportStep")
            .field("kind", &self.kind)
            .field("revision", &self.revision)
            .field("migration_id", &self.migration_id)
            .field("payload", &self.payload)
            .finish()
    }
}

/// What the adapter should do with a kind that already has a stored envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportDecision {
    /// The stored envelope carries this plan's `migration_id`: the import already ran.
    NoOp,
    /// Nothing stored yet (or the stored marker has no envelope): write the step.
    Write,
}

/// The complete shadow import of one account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowImportPlan {
    /// Normalized account the plan belongs to.
    pub account_id: String,
    /// Storage namespace the adapter writes into.
    pub profile_id: String,
    /// Steps in write order: profile, key backup, session.
    pub steps: Vec<ShadowImportStep>,
}

/// Why the shadow import did not produce a plan.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShadowImportError {
    /// `account_id` was empty after normalization; importing without an owner is forbidden.
    #[error("shadow import needs a non-empty account id")]
    InvalidAccount,
    /// The legacy owner tag names another account: the source is left untouched.
    #[error("legacy owner does not match the signed-in account")]
    ForeignOwner,
    /// The key-backup payload and its decrypted plaintext describe different backups.
    #[error("key backup payload and plaintext do not match")]
    MismatchedBackup,
    /// The plan was built for another storage namespace.
    #[error("shadow import plan profile does not match the write options")]
    ProfileMismatch,
    /// A planned step has an invalid kind or revision.
    #[error("shadow import step kind or revision is invalid")]
    InvalidPlan,
    /// The stored envelope carries another `migration_id`: fail closed, never overwrite.
    #[error("kind `{kind}` already holds another import (`{stored}`), not `{planned}`")]
    ForeignSource {
        /// Kind of the existing envelope.
        kind: &'static str,
        /// `migration_id` inside the stored envelope.
        stored: String,
        /// `migration_id` the plan would write.
        planned: String,
    },
    /// A payload could not be serialized.
    #[error("shadow import payload is not serializable")]
    Serialization,
}

/// Decide whether a stored envelope lets the import run.
///
/// `stored_migration_id` is the id read from the stored envelope: the payload field for
/// `fscp.keyBackup`/`fscp.session`, the import marker for `fscp.profile`.
///
/// # Errors
///
/// [`ShadowImportError::ForeignSource`] when the stored envelope belongs to another import: the
/// spec forbids overwriting it, and a silent reset is not an option.
pub fn existing_import_decision(
    stored_migration_id: Option<&str>,
    step: &ShadowImportStep,
) -> Result<ImportDecision, ShadowImportError> {
    match stored_migration_id {
        None => Ok(ImportDecision::Write),
        Some(stored) if stored == step.migration_id => Ok(ImportDecision::NoOp),
        Some(stored) => Err(ShadowImportError::ForeignSource {
            kind: step.kind.as_str(),
            stored: stored.to_owned(),
            planned: step.migration_id.clone(),
        }),
    }
}

/// Build the shadow import plan from what the adapter read.
///
/// # Errors
///
/// [`ShadowImportError::InvalidAccount`] for an empty account id,
/// [`ShadowImportError::ForeignOwner`] when the legacy owner tag names another account.
pub fn plan_shadow_import(
    input: &ShadowImportInput<'_>,
) -> Result<ShadowImportPlan, ShadowImportError> {
    let account_id = input.account_id.trim().to_lowercase();
    if account_id.is_empty() {
        return Err(ShadowImportError::InvalidAccount);
    }
    if let Some(owner) = input.legacy_owner
        && owner.trim().to_lowercase() != account_id
    {
        return Err(ShadowImportError::ForeignOwner);
    }

    let mut steps = Vec::new();

    if let Some(record) = input.profile {
        let migration_id = migration_id(&account_id, StateKind::FscpProfile, record)?;
        steps.push(ShadowImportStep {
            kind: StateKind::FscpProfile,
            revision: FIRST_IMPORT_REVISION,
            migration_id,
            payload: ShadowPayload::Profile(record.clone()),
        });
    }

    if let Some(backup) = input.key_backup {
        if backup.payload.user_uuid.trim().to_lowercase() != account_id {
            return Err(ShadowImportError::ForeignOwner);
        }
        if !backup
            .payload
            .primary_key_epoch_id
            .trim()
            .eq_ignore_ascii_case(&backup.plaintext.primary_key_epoch_id)
        {
            return Err(ShadowImportError::MismatchedBackup);
        }
        let mut key_backup = LegacyKeyBackupMigration {
            migration_id: String::new(),
            backup_revision: backup.payload.backup_revision,
            backup_key_id: backup.payload.backup_key_id.clone(),
            primary_key_epoch_id: backup.plaintext.primary_key_epoch_id.clone(),
            epoch_set_revision: backup.payload.epoch_set_revision,
            epoch_set_hash_base64_url: backup.payload.epoch_set_hash_base64_url.clone(),
            kdf: backup.payload.kdf.clone(),
            key_epochs: backup.plaintext.key_epochs.clone(),
        };
        key_backup.migration_id = migration_id(&account_id, StateKind::FscpKeyBackup, &key_backup)?;
        steps.push(ShadowImportStep {
            kind: StateKind::FscpKeyBackup,
            revision: FIRST_IMPORT_REVISION,
            migration_id: key_backup.migration_id.clone(),
            payload: ShadowPayload::KeyBackup(key_backup),
        });

        let conversations = backup
            .plaintext
            .key_epochs
            .iter()
            .flat_map(|epoch| {
                epoch
                    .conversation_key_backups
                    .iter()
                    .map(move |key| LegacySessionConversation {
                        conversation_uuid: key.conversation_uuid.clone(),
                        conversation_key_base64_url: key.conversation_key_base64_url.clone(),
                        ratchet_state_base64_url: key.ratchet_state_base64_url.clone(),
                        status: epoch.status,
                    })
            })
            .collect::<Vec<_>>();
        let mut session = LegacySessionMigration {
            migration_id: String::new(),
            backup_revision: backup.payload.backup_revision,
            epoch_set_revision: backup.payload.epoch_set_revision,
            conversations,
        };
        session.migration_id = migration_id(&account_id, StateKind::FscpSession, &session)?;
        steps.push(ShadowImportStep {
            kind: StateKind::FscpSession,
            revision: FIRST_IMPORT_REVISION,
            migration_id: session.migration_id.clone(),
            payload: ShadowPayload::Session(session),
        });
    }

    Ok(ShadowImportPlan {
        account_id,
        profile_id: input.profile_id.to_owned(),
        steps,
    })
}

fn migration_id(
    account_id: &str,
    kind: StateKind,
    payload: &impl Serialize,
) -> Result<String, ShadowImportError> {
    let canonical = serde_json::to_string(payload).map_err(|_| ShadowImportError::Serialization)?;
    let namespace = Uuid::new_v5(&Uuid::NAMESPACE_DNS, b"flora.client.state.migration.v1");
    let name = format!("{account_id}|{}|{canonical}", kind.as_str());
    Ok(Uuid::new_v5(&namespace, name.as_bytes()).to_string())
}

/// Recompute the content-addressed id of a profile payload.
///
/// The `fscp.profile` payload is the record itself (no id field), so an already stored envelope is
/// compared by recomputing this id from the decrypted record.
pub(crate) fn migration_id_for_profile(
    account_id: &str,
    record: &FscpProfileRecord,
) -> Result<String, ShadowImportError> {
    migration_id(account_id, StateKind::FscpProfile, record)
}

#[cfg(test)]
mod tests {
    use fscp_client::{
        ConversationKeyBackup, FscpAead, KdfParams, KeyEpochBackupEntry, KeyEpochStatus,
    };

    use super::*;

    fn profile() -> FscpProfileRecord {
        FscpProfileRecord {
            agreement_private_b64: "agreement-private".to_owned(),
            signing_private_b64: "signing-private".to_owned(),
            device_uuid_from_server: Some("device-1".to_owned()),
            device_agreement_private_b64: None,
            device_signing_private_b64: None,
            pending_device_epoch: None,
        }
    }

    fn backup_payload(revision: u64) -> KeyBackupPayload {
        KeyBackupPayload {
            version: 1,
            backup_revision: revision,
            backup_key_id: format!("backup-key-{revision}"),
            user_uuid: "alice".to_owned(),
            primary_key_epoch_id: "epoch-2".to_owned(),
            epoch_set_revision: 3,
            epoch_set_hash_base64_url: "epoch-set-hash".to_owned(),
            kdf: KdfParams {
                name: "argon2id13".to_owned(),
                memory_kib: 65_536,
                iterations: 3,
                parallelism: 1,
                salt_base64_url: "salt".to_owned(),
            },
            aead: FscpAead {
                name: "xchacha20-poly1305".to_owned(),
                nonce_base64_url: "nonce".to_owned(),
            },
            ciphertext_base64_url: "SUPER-SECRET-CIPHERTEXT".to_owned(),
        }
    }

    fn epoch(
        id: &str,
        status: KeyEpochStatus,
        conversations: &[(&str, &str, &str)],
    ) -> KeyEpochBackupEntry {
        KeyEpochBackupEntry {
            key_epoch_id: id.to_owned(),
            status,
            root_key_base64_url: format!("root-{id}"),
            epoch_account_identity_private_key_base64_url: format!("priv-{id}"),
            epoch_account_identity_public_key_base64_url: format!("pub-{id}"),
            conversation_key_backups: conversations
                .iter()
                .map(|(uuid, key, state)| ConversationKeyBackup {
                    conversation_uuid: (*uuid).to_owned(),
                    conversation_key_base64_url: (*key).to_owned(),
                    ratchet_state_base64_url: (*state).to_owned(),
                })
                .collect(),
        }
    }

    fn plaintext() -> KeyBackupPlaintext {
        KeyBackupPlaintext {
            primary_key_epoch_id: "epoch-2".to_owned(),
            key_epochs: vec![
                epoch(
                    "epoch-1",
                    KeyEpochStatus::Retired,
                    &[("conv-1", "key-1", "state-1")],
                ),
                epoch(
                    "epoch-2",
                    KeyEpochStatus::Active,
                    &[
                        ("conv-2", "key-2", "state-2"),
                        ("conv-3", "key-3", "state-3"),
                    ],
                ),
            ],
        }
    }

    const PROFILE_ID: &str = "social.web.shadow.v1";

    #[test]
    fn a_profile_only_source_plans_one_step() {
        let record = profile();
        let plan = plan_shadow_import(&ShadowImportInput {
            account_id: "  Alice ",
            profile_id: PROFILE_ID,
            legacy_owner: Some("alice"),
            profile: Some(&record),
            key_backup: None,
        })
        .expect("import allowed");

        assert_eq!(plan.account_id, "alice", "the account id is normalized");
        assert_eq!(plan.profile_id, PROFILE_ID);
        assert_eq!(plan.steps.len(), 1);
        let step = &plan.steps[0];
        assert_eq!(step.kind, StateKind::FscpProfile);
        assert_eq!(step.revision, FIRST_IMPORT_REVISION);
        assert_eq!(step.payload.kind(), StateKind::FscpProfile);
        assert_eq!(
            step.payload.to_json().expect("profile serializes"),
            serde_json::json!({
                "agreementPrivateB64": "agreement-private",
                "signingPrivateB64": "signing-private",
                "deviceUuidFromServer": "device-1",
            })
        );
    }

    #[test]
    fn a_foreign_owner_aborts_before_any_step() {
        let record = profile();
        let error = plan_shadow_import(&ShadowImportInput {
            account_id: "alice",
            profile_id: PROFILE_ID,
            legacy_owner: Some(" Bob "),
            profile: Some(&record),
            key_backup: None,
        })
        .expect_err("another account's source must not import");
        assert_eq!(error, ShadowImportError::ForeignOwner);
    }

    #[test]
    fn an_empty_account_is_rejected() {
        let error = plan_shadow_import(&ShadowImportInput {
            account_id: "   ",
            profile_id: PROFILE_ID,
            legacy_owner: None,
            profile: None,
            key_backup: None,
        })
        .expect_err("no owner, no import");
        assert_eq!(error, ShadowImportError::InvalidAccount);
    }

    #[test]
    fn an_empty_source_plans_nothing() {
        let plan = plan_shadow_import(&ShadowImportInput {
            account_id: "alice",
            profile_id: PROFILE_ID,
            legacy_owner: None,
            profile: None,
            key_backup: None,
        })
        .expect("nothing to import is not an error");
        assert!(plan.steps.is_empty());
    }

    #[test]
    fn the_plan_is_deterministic() {
        let record = profile();
        let payload = backup_payload(7);
        let plain = plaintext();
        let input = ShadowImportInput {
            account_id: "alice",
            profile_id: PROFILE_ID,
            legacy_owner: None,
            profile: Some(&record),
            key_backup: Some(ShadowKeyBackupSource {
                payload: &payload,
                plaintext: &plain,
            }),
        };

        let first = plan_shadow_import(&input).expect("first plan");
        let second = plan_shadow_import(&input).expect("second plan");
        assert_eq!(first, second, "a re-run must produce identical ids");
        assert_ne!(
            first.steps[0].migration_id, first.steps[1].migration_id,
            "each kind has its own id"
        );
    }

    #[test]
    fn a_key_backup_adds_metadata_and_session_steps_without_ciphertext() {
        let record = profile();
        let payload = backup_payload(7);
        let plain = plaintext();
        let plan = plan_shadow_import(&ShadowImportInput {
            account_id: "alice",
            profile_id: PROFILE_ID,
            legacy_owner: None,
            profile: Some(&record),
            key_backup: Some(ShadowKeyBackupSource {
                payload: &payload,
                plaintext: &plain,
            }),
        })
        .expect("import allowed");

        assert_eq!(
            plan.steps.iter().map(|step| step.kind).collect::<Vec<_>>(),
            [
                StateKind::FscpProfile,
                StateKind::FscpKeyBackup,
                StateKind::FscpSession
            ],
            "profile, then backup, then session"
        );

        let backup_json = plan.steps[1].payload.to_json().expect("backup serializes");
        let serialized = serde_json::to_string(&backup_json).expect("json to string");
        assert!(
            !serialized.contains("SUPER-SECRET-CIPHERTEXT"),
            "the ciphertext stays on the server"
        );
        for field in ["ciphertextBase64Url", "aead", "userUuid"] {
            assert!(
                backup_json.get(field).is_none(),
                "{field} must not be copied into the envelope"
            );
        }
        assert_eq!(backup_json["backupRevision"], serde_json::json!(7));
        assert_eq!(
            backup_json["backupKeyId"],
            serde_json::json!("backup-key-7")
        );
        assert_eq!(
            backup_json["primaryKeyEpochId"],
            serde_json::json!("epoch-2")
        );
        assert_eq!(
            backup_json["keyEpochs"].as_array().expect("epochs").len(),
            2
        );

        let session_json = plan.steps[2].payload.to_json().expect("session serializes");
        let conversations = session_json["conversations"]
            .as_array()
            .expect("conversations");
        assert_eq!(
            conversations
                .iter()
                .map(|item| item["conversationUuid"].as_str().expect("uuid"))
                .collect::<Vec<_>>(),
            ["conv-1", "conv-2", "conv-3"],
            "backup order is preserved, including retired epochs"
        );
        assert_eq!(conversations[0]["status"], serde_json::json!("retired"));
        assert_eq!(conversations[1]["status"], serde_json::json!("active"));
        assert_eq!(
            conversations[1]["ratchetStateBase64Url"],
            serde_json::json!("state-2")
        );
    }

    #[test]
    fn another_account_gets_another_migration_id() {
        let record = profile();
        let alice = plan_shadow_import(&ShadowImportInput {
            account_id: "alice",
            profile_id: PROFILE_ID,
            legacy_owner: None,
            profile: Some(&record),
            key_backup: None,
        })
        .expect("alice");
        let bob = plan_shadow_import(&ShadowImportInput {
            account_id: "bob",
            profile_id: PROFILE_ID,
            legacy_owner: None,
            profile: Some(&record),
            key_backup: None,
        })
        .expect("bob");

        assert_ne!(alice.steps[0].migration_id, bob.steps[0].migration_id);
    }

    #[test]
    fn a_stored_envelope_is_a_no_op_or_a_fail_closed_error() {
        let record = profile();
        let plan = plan_shadow_import(&ShadowImportInput {
            account_id: "alice",
            profile_id: PROFILE_ID,
            legacy_owner: None,
            profile: Some(&record),
            key_backup: None,
        })
        .expect("plan");
        let step = &plan.steps[0];

        assert_eq!(
            existing_import_decision(None, step),
            Ok(ImportDecision::Write)
        );
        assert_eq!(
            existing_import_decision(Some(&step.migration_id), step),
            Ok(ImportDecision::NoOp),
            "the same import is idempotent"
        );

        let foreign = existing_import_decision(Some("another-migration"), step)
            .expect_err("another source must not be overwritten");
        assert!(matches!(
            foreign,
            ShadowImportError::ForeignSource {
                kind: "fscp.profile",
                ..
            }
        ));
    }
}

/// The JS-facing shape of the planner input (`W2c1a` driver, `flora-client-web` contract).
///
/// The browser reads the legacy sources itself (sealed vault, `localStorage`, flat keys, the
/// decrypted server backup) and hands them here as one JSON value; the planner stays the only place
/// that decides what the shadow import writes. Closed on unknown fields: a renamed source field must
/// fail loudly instead of being silently ignored.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ShadowImportInputJson {
    account_id: String,
    profile_id: String,
    #[serde(default)]
    legacy_owner: Option<String>,
    #[serde(default)]
    profile: Option<FscpProfileRecord>,
    #[serde(default)]
    key_backup: Option<ShadowKeyBackupJson>,
}

/// The decrypted key backup as the driver passes it: server payload plus plaintext.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ShadowKeyBackupJson {
    payload: KeyBackupPayload,
    plaintext: KeyBackupPlaintext,
}

/// Build the shadow import plan from the driver's JSON and return it as JSON.
///
/// Input: `{ accountId, profileId, legacyOwner?, profile?, keyBackup?: { payload, plaintext } }`.
/// Output: `{ accountId, profileId, steps: [{ kind, revision, migrationId, payload }] }`, ready for
/// the wasm writer. This function performs no I/O and touches no storage.
///
/// # Errors
///
/// [`ShadowImportError::Serialization`] when the input is not this shape,
/// [`ShadowImportError::InvalidAccount`]/[`ShadowImportError::ForeignOwner`] from the planner.
pub fn plan_shadow_import_json(input: &Value) -> Result<Value, ShadowImportError> {
    plan_to_json(&plan_from_json(input)?)
}

/// Build the typed plan from the driver's JSON (`W2c1a` wasm facade).
///
/// # Errors
///
/// [`ShadowImportError::Serialization`] when the input is not the driver shape, plus the planner's
/// [`ShadowImportError::InvalidAccount`]/[`ShadowImportError::ForeignOwner`].
pub fn plan_from_json(input: &Value) -> Result<ShadowImportPlan, ShadowImportError> {
    let parsed: ShadowImportInputJson =
        serde_json::from_value(input.clone()).map_err(|_| ShadowImportError::Serialization)?;
    plan_shadow_import(&ShadowImportInput {
        account_id: &parsed.account_id,
        profile_id: &parsed.profile_id,
        legacy_owner: parsed.legacy_owner.as_deref(),
        profile: parsed.profile.as_ref(),
        key_backup: parsed
            .key_backup
            .as_ref()
            .map(|backup| ShadowKeyBackupSource {
                payload: &backup.payload,
                plaintext: &backup.plaintext,
            }),
    })
}

/// Render a plan for the driver (`accountId`, `profileId`, ordered steps).
///
/// # Errors
///
/// [`ShadowImportError::Serialization`] when a payload cannot be serialized.
pub fn plan_to_json(plan: &ShadowImportPlan) -> Result<Value, ShadowImportError> {
    let steps = plan
        .steps
        .iter()
        .map(|step| {
            Ok(serde_json::json!({
                "kind": step.kind.as_str(),
                "revision": step.revision,
                "migrationId": step.migration_id,
                "payload": step.payload.to_json()?,
            }))
        })
        .collect::<Result<Vec<_>, ShadowImportError>>()?;
    Ok(serde_json::json!({
        "accountId": plan.account_id,
        "profileId": plan.profile_id,
        "steps": steps,
    }))
}

#[cfg(test)]
mod json_tests {
    use super::*;
    use serde_json::json;

    fn profile_json() -> Value {
        json!({
            "agreementPrivateB64": "agreement-private",
            "signingPrivateB64": "signing-private",
            "deviceUuidFromServer": "device-1",
        })
    }

    #[test]
    fn a_profile_only_input_plans_the_profile_step() {
        let value = plan_shadow_import_json(&json!({
            "accountId": " Alice ",
            "profileId": "social.web.shadow.v1",
            "profile": profile_json(),
        }))
        .expect("plan");

        assert_eq!(value["accountId"], json!("alice"));
        assert_eq!(value["profileId"], json!("social.web.shadow.v1"));
        let steps = value["steps"].as_array().expect("steps");
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0]["kind"], json!("fscp.profile"));
        assert_eq!(steps[0]["revision"], json!(1));
        assert_eq!(
            steps[0]["payload"],
            json!({
                "agreementPrivateB64": "agreement-private",
                "signingPrivateB64": "signing-private",
                "deviceUuidFromServer": "device-1",
            })
        );
        assert!(
            steps[0]["migrationId"]
                .as_str()
                .is_some_and(|id| !id.is_empty())
        );
    }

    #[test]
    fn the_input_is_closed_to_unknown_fields_and_foreign_owners() {
        let unknown = plan_shadow_import_json(&json!({
            "accountId": "alice",
            "profileId": "social.web.shadow.v1",
            "deviceId": "01900000-0000-7000-8000-0000000000c3",
        }));
        assert_eq!(unknown, Err(ShadowImportError::Serialization));

        let foreign = plan_shadow_import_json(&json!({
            "accountId": "alice",
            "profileId": "social.web.shadow.v1",
            "legacyOwner": "bob",
            "profile": profile_json(),
        }));
        assert_eq!(foreign, Err(ShadowImportError::ForeignOwner));
    }
}
