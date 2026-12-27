//! FSCP-ORG organizer session — the client-side sync state machine.
//!
//! Behavioural mirror of `packages/flora_client_core/src/messaging/chat_organizer_session.ts`
//! (`W2d`, `P3-5`). The TS session keeps a promise chain that serialises writes; this crate is
//! I/O-free and takes `&mut self` for every mutation, so a single session cannot interleave two
//! writes — the host owns the cross-tab/Web-Lock mutual exclusion (the same contract as
//! `flora-client-fscp`'s `OwnerSerializer`).
//!
//! Ports:
//! - [`ChatOrganizerHttp`] — blob/overlay reads, blob writes and the best-effort archive mirrors;
//! - [`ChatOrganizerCrypto`] — FSCP-ORG wire build/open (implemented with `fscp-client` by the
//!   host; keys never enter this crate's data model beyond pass-through);
//! - [`ChatOrganizerPersistence`] — local decrypted-cache read/write;
//! - [`flora_client::Clock`] — `clientUpdatedAt` / `createdAtMs` and the local id source;
//! - [`ChatOrganizerConversationIds`] — `dmConversationUuid(owner, peer)` for exact icon-slot
//!   dedupe (the derivation stays in `fscp-client`/the host adapter).

use std::collections::BTreeSet;
use std::future::Future;

use flora_client::Clock;
use fscp_client::FscpOrganizerStatePlaintext;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::folders::{
    CHAT_LIST_MAX_FOLDER_ICONS, ChatListCustomEntity, ChatListEntityKind, ChatListFlagMap,
    ChatListOverlayState, add_peer_to_chat_list_entity, can_archive_chat_list_peer,
    can_create_chat_list_folder, chat_list_overlay_from_api, count_archived_for_folder_icon,
    empty_chat_list_overlay_state, is_chat_list_folder_icon_name, is_conversation_archived,
    is_peer_archived, prune_archived_conversations, remove_chat_list_entity,
    set_peer_archived_flag, set_peer_muted_flag, truncate_label,
};
use crate::organizer_map::{
    merge_overlay_for_migrate, organizer_plaintext_to_overlay_state,
    overlay_state_to_organizer_plaintext,
};

const MAX_409_RETRIES: usize = 3;

/// FSCP material the host hands to the crypto port. Never formatted as bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatOrganizerKeys {
    /// X25519 agreement private key (32 bytes).
    pub agreement_private_key: Vec<u8>,
    /// Ed25519 signing private key seed (32 bytes).
    pub signing_private_key: Vec<u8>,
}

impl std::fmt::Debug for ChatOrganizerKeys {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChatOrganizerKeys")
            .field("agreement_private_key", &"<redacted>")
            .field("signing_private_key", &"<redacted>")
            .finish()
    }
}

impl Drop for ChatOrganizerKeys {
    fn drop(&mut self) {
        self.agreement_private_key.fill(0);
        self.signing_private_key.fill(0);
    }
}

/// Opaque server blob (`GET /api/chat-organizer`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatOrganizerBlob {
    /// Monotonic server revision.
    pub revision: u64,
    /// Signed/encrypted `fscporg1:` wire.
    pub wire: String,
    /// Server `updatedAt` (informational).
    pub updated_at: String,
}

/// Failure of the organizer HTTP port.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChatOrganizerHttpError {
    /// The server answered with an HTTP status.
    #[error("HTTP {status}: {message}")]
    Status {
        /// HTTP status code.
        status: u16,
        /// Safe message; never contains key material.
        message: String,
    },
    /// Transport-level failure (no HTTP status).
    #[error("transport: {0}")]
    Transport(String),
}

impl ChatOrganizerHttpError {
    /// A `409 Conflict` (the TS retry trigger).
    #[must_use]
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Status {
            status: 409,
            message: message.into(),
        }
    }

    /// Whether the failure is a `409 Conflict`.
    #[must_use]
    pub fn is_conflict(&self) -> bool {
        matches!(self, Self::Status { status: 409, .. })
    }

    /// HTTP status when the failure came from the server.
    #[must_use]
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Status { status, .. } => Some(*status),
            Self::Transport(_) => None,
        }
    }
}

/// Failure of the organizer crypto port.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ChatOrganizerCryptoError {
    /// Safe message; never contains key material.
    pub message: String,
}

impl ChatOrganizerCryptoError {
    /// Build an error from a safe message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// One decrypted organizer blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatOrganizerDecrypted {
    /// Decrypted organizer plaintext.
    pub state: FscpOrganizerStatePlaintext,
    /// Revision carried by the wire.
    pub revision: u64,
}

/// Organizer HTTP port.
pub trait ChatOrganizerHttp {
    /// `GET /api/chat-organizer`; `None` is the first-time (404/missing) path.
    fn get_blob(
        &self,
    ) -> impl Future<Output = Result<Option<ChatOrganizerBlob>, ChatOrganizerHttpError>>;

    /// `PUT /api/chat-organizer` with the opaque wire.
    fn put_blob(&self, wire: String) -> impl Future<Output = Result<(), ChatOrganizerHttpError>>;

    /// Whether the legacy plaintext overlay read is wired (migrate + archive reconcile).
    fn has_plaintext_overlay(&self) -> bool {
        false
    }

    /// Legacy plaintext overlay; used only for the first migrate and archive reconcile.
    fn get_plaintext_overlay(
        &self,
    ) -> impl Future<Output = Result<Option<Value>, ChatOrganizerHttpError>> {
        async { Ok(None) }
    }

    /// Whether the DM archive mirror is wired (`user_conversation_flags`).
    fn has_conversation_archive_mirror(&self) -> bool {
        false
    }

    /// Best-effort DM archive mirror.
    fn set_conversation_archived(
        &self,
        _conversation_uuid: String,
        _peer_uuid: String,
        _archived: bool,
    ) -> impl Future<Output = Result<(), ChatOrganizerHttpError>> {
        async { Ok(()) }
    }

    /// Whether the group archive mirror is wired (`user_group_conversation_flags`).
    fn has_group_archive_mirror(&self) -> bool {
        false
    }

    /// Best-effort group archive mirror.
    fn set_group_conversation_archived(
        &self,
        _conversation_uuid: String,
        _archived: bool,
    ) -> impl Future<Output = Result<(), ChatOrganizerHttpError>> {
        async { Ok(()) }
    }

    /// Whether the server archived-group list is wired.
    fn has_archived_group_list(&self) -> bool {
        false
    }

    /// Server archived group conversation uuids (for the bidirectional reconcile).
    fn list_archived_group_conversations(
        &self,
    ) -> impl Future<Output = Result<Vec<String>, ChatOrganizerHttpError>> {
        async { Ok(Vec::new()) }
    }
}

/// Organizer crypto port (FSCP-ORG wire build/open).
pub trait ChatOrganizerCrypto {
    /// Build the signed/encrypted `fscporg1:` wire for `revision`.
    fn build_wire(
        &self,
        owner_user_uuid: &str,
        revision: u64,
        state: &FscpOrganizerStatePlaintext,
        keys: &ChatOrganizerKeys,
    ) -> impl Future<Output = Result<String, ChatOrganizerCryptoError>>;

    /// Decrypt and verify a `fscporg1:` wire.
    fn decrypt_wire(
        &self,
        owner_user_uuid: &str,
        wire: &str,
        keys: &ChatOrganizerKeys,
    ) -> impl Future<Output = Result<ChatOrganizerDecrypted, ChatOrganizerCryptoError>>;
}

/// Local decrypted-cache port.
pub trait ChatOrganizerPersistence {
    /// Read the cached overlay for `owner_user_uuid` (empty state when absent).
    fn read(&self, owner_user_uuid: &str) -> ChatListOverlayState;

    /// Write the cached overlay for `owner_user_uuid`.
    fn write(&self, owner_user_uuid: &str, state: &ChatListOverlayState);
}

/// Non-fatal diagnostics sink.
pub trait ChatOrganizerTelemetry {
    /// Report a handled failure; the message and detail never contain secrets.
    fn warn(&self, message: &str, detail: Option<&str>);
}

/// Telemetry sink that drops every warning.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoChatOrganizerTelemetry;

impl ChatOrganizerTelemetry for NoChatOrganizerTelemetry {
    fn warn(&self, _message: &str, _detail: Option<&str>) {}
}

/// Id source for new folders (UUID v7 in production, deterministic in tests).
pub trait ChatOrganizerIdSource {
    /// Allocate the next entity id.
    fn next_id(&mut self) -> String;
}

/// `dmConversationUuid(owner, peer)` for exact archived-icon dedupe.
pub trait ChatOrganizerConversationIds {
    /// Derive the DM conversation uuid for a peer.
    fn dm_conversation_uuid(&self, owner_user_uuid: &str, peer_user_uuid: &str) -> String;
}

/// Failure of one organizer session operation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChatOrganizerSessionError {
    /// A mutation needs the FSCP keys first.
    #[error("FSCP keys not ready")]
    KeysNotReady,
    /// The blob disappeared between a `409` and the re-read.
    #[error("chat organizer conflict: blob missing on server after 409")]
    ConflictBlobMissing,
    /// An older remote revision would overwrite a newer local one.
    #[error("chat organizer rollback rejected: remote rev {remote} < local {local}")]
    RollbackRejected {
        /// Local revision.
        local: u64,
        /// Remote revision.
        remote: u64,
    },
    /// Every `409` retry was exhausted.
    #[error("chat organizer: 409 retries exhausted")]
    RetriesExhausted,
    /// HTTP port failure.
    #[error(transparent)]
    Http(#[from] ChatOrganizerHttpError),
    /// Crypto port failure.
    #[error(transparent)]
    Crypto(#[from] ChatOrganizerCryptoError),
}

/// Observable session state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatOrganizerSnapshot {
    /// Hydrated owner, if any.
    pub owner_user_uuid: Option<String>,
    /// Cached overlay state.
    pub state: ChatListOverlayState,
    /// A server sync is in flight.
    pub syncing: bool,
    /// FSCP keys were supplied.
    pub keys_ready: bool,
    /// Last decrypt/rollback/missing-blob error (never contains secrets).
    pub decrypt_error: Option<String>,
}

enum Intent {
    CreateFolder(ChatListCustomEntity),
    AddPeer {
        entity_id: String,
        peer_uuid: String,
    },
    RemoveFolder {
        entity_id: String,
        removed: Option<ChatListCustomEntity>,
    },
    SetArchived {
        peer_uuid: String,
        conversation_uuid: String,
        archived: bool,
    },
    SetGroupArchived {
        conversation_uuid: String,
        archived: bool,
    },
    SetMuted {
        peer_uuid: String,
        conversation_uuid: String,
        muted: bool,
    },
}

enum IntentOutcome {
    Changed(ChatListOverlayState),
    Unchanged,
    Blocked,
}

/// FSCP-ORG organizer session.
pub struct ChatOrganizerSession<H, C, P, K, T, I, D>
where
    H: ChatOrganizerHttp,
    C: ChatOrganizerCrypto,
    P: ChatOrganizerPersistence,
    K: Clock,
    T: ChatOrganizerTelemetry,
    I: ChatOrganizerIdSource,
    D: ChatOrganizerConversationIds,
{
    http: H,
    crypto: C,
    persistence: P,
    clock: K,
    telemetry: T,
    ids: I,
    conversations: D,
    snapshot: ChatOrganizerSnapshot,
    keys: Option<ChatOrganizerKeys>,
    refresh_seq: u64,
    archive_flags_reconciled_for_owner: Option<String>,
    sticky_known_group_uuids: Option<BTreeSet<String>>,
    last_group_reconcile_fingerprint: Option<String>,
    pending_group_mirror_retries: Vec<(String, bool)>,
}

impl<H, C, P, K, T, I, D> ChatOrganizerSession<H, C, P, K, T, I, D>
where
    H: ChatOrganizerHttp,
    C: ChatOrganizerCrypto,
    P: ChatOrganizerPersistence,
    K: Clock,
    T: ChatOrganizerTelemetry,
    I: ChatOrganizerIdSource,
    D: ChatOrganizerConversationIds,
{
    /// Build a session over the host ports.
    pub fn new(
        http: H,
        crypto: C,
        persistence: P,
        clock: K,
        telemetry: T,
        ids: I,
        conversations: D,
    ) -> Self {
        Self {
            http,
            crypto,
            persistence,
            clock,
            telemetry,
            ids,
            conversations,
            snapshot: ChatOrganizerSnapshot {
                owner_user_uuid: None,
                state: empty_chat_list_overlay_state(),
                syncing: false,
                keys_ready: false,
                decrypt_error: None,
            },
            keys: None,
            refresh_seq: 0,
            archive_flags_reconciled_for_owner: None,
            sticky_known_group_uuids: None,
            last_group_reconcile_fingerprint: None,
            pending_group_mirror_retries: Vec::new(),
        }
    }

    /// Current snapshot.
    #[must_use]
    pub fn snapshot(&self) -> &ChatOrganizerSnapshot {
        &self.snapshot
    }

    /// `hydrate`: set the owner and load its cache; syncs when keys are already present.
    pub async fn hydrate(&mut self, owner_user_uuid: Option<&str>) {
        let owner = owner_user_uuid
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if self.snapshot.owner_user_uuid == owner && owner.is_some() {
            if self.keys.is_some() {
                self.sync_from_server().await;
            }
            return;
        }
        self.archive_flags_reconciled_for_owner = None;
        self.sticky_known_group_uuids = None;
        self.last_group_reconcile_fingerprint = None;
        self.pending_group_mirror_retries.clear();
        // Keys are bound to the previous owner; drop them (zeroized on drop) so a
        // logout or account switch cannot reuse them for the next owner's blobs.
        self.keys = None;
        self.snapshot.keys_ready = false;
        let state = owner
            .as_ref()
            .map_or_else(empty_chat_list_overlay_state, |owner| {
                self.persistence.read(owner)
            });
        self.snapshot.owner_user_uuid = owner.clone();
        self.snapshot.state = state;
        self.snapshot.decrypt_error = None;
        if owner.is_some() && self.keys.is_some() {
            self.sync_from_server().await;
        }
    }

    /// `setKeys`: install (or clear) the FSCP material; syncs when an owner is hydrated.
    pub async fn set_keys(&mut self, keys: Option<ChatOrganizerKeys>) {
        self.keys = keys;
        self.snapshot.keys_ready = self.keys.is_some();
        if self.keys.is_some() && self.snapshot.owner_user_uuid.is_some() {
            self.sync_from_server().await;
        }
    }

    /// `refresh`: pull the server blob (or migrate on 404).
    pub async fn refresh(&mut self) {
        self.sync_from_server().await;
    }

    /// `createFolder`; `None` when blocked by the icon limit, a bad icon or missing keys/owner.
    pub async fn create_folder(
        &mut self,
        icon: &str,
        member_peer_uuids: &[String],
        label: Option<&str>,
    ) -> Result<Option<ChatListCustomEntity>, ChatOrganizerSessionError> {
        let Some(owner) = self.snapshot.owner_user_uuid.clone() else {
            return Ok(None);
        };
        if self.keys.is_none() {
            return Ok(None);
        }
        let archived = self.archived_slot_count(&self.snapshot.state);
        if !can_create_chat_list_folder(
            archived,
            self.snapshot.state.entities.len(),
            CHAT_LIST_MAX_FOLDER_ICONS,
        ) {
            self.warn("chat organizer create blocked: folder icon limit", "");
            return Ok(None);
        }
        if !is_chat_list_folder_icon_name(icon) {
            self.warn("chat organizer create blocked: bad icon", icon);
            return Ok(None);
        }
        let label = label
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("Папка");
        let entity = ChatListCustomEntity {
            id: self.ids.next_id(),
            kind: ChatListEntityKind::Folder,
            label: truncate_label(label),
            icon: Some(icon.to_string()),
            avatar_uri: None,
            member_peer_uuids: member_peer_uuids.to_vec(),
            member_conversation_uuids: Vec::new(),
            created_at_ms: self.now_ms(),
        };
        let intent = Intent::CreateFolder(entity.clone());
        let next = match self.apply_intent(&self.snapshot.state, &intent) {
            IntentOutcome::Changed(next) => next,
            IntentOutcome::Unchanged | IntentOutcome::Blocked => return Ok(None),
        };
        self.mutate_with_intent(&owner, intent, next).await?;
        Ok(self
            .snapshot
            .state
            .entities
            .iter()
            .find(|candidate| candidate.id == entity.id)
            .cloned()
            .or(Some(entity)))
    }

    /// `addPeerToFolder`.
    pub async fn add_peer_to_folder(
        &mut self,
        entity_id: &str,
        peer_uuid: &str,
    ) -> Result<(), ChatOrganizerSessionError> {
        let Some(owner) = self.snapshot.owner_user_uuid.clone() else {
            return Ok(());
        };
        let intent = Intent::AddPeer {
            entity_id: entity_id.to_string(),
            peer_uuid: peer_uuid.to_string(),
        };
        let next = match self.apply_intent(&self.snapshot.state, &intent) {
            IntentOutcome::Changed(next) => next,
            IntentOutcome::Unchanged | IntentOutcome::Blocked => return Ok(()),
        };
        self.mutate_with_intent(&owner, intent, next).await
    }

    /// `removeFolder`.
    pub async fn remove_folder(
        &mut self,
        entity_id: &str,
    ) -> Result<(), ChatOrganizerSessionError> {
        let Some(owner) = self.snapshot.owner_user_uuid.clone() else {
            return Ok(());
        };
        let removed = self
            .snapshot
            .state
            .entities
            .iter()
            .find(|entity| entity.id == entity_id)
            .cloned();
        let intent = Intent::RemoveFolder {
            entity_id: entity_id.to_string(),
            removed,
        };
        let next = match self.apply_intent(&self.snapshot.state, &intent) {
            IntentOutcome::Changed(next) => next,
            IntentOutcome::Unchanged | IntentOutcome::Blocked => return Ok(()),
        };
        self.mutate_with_intent(&owner, intent, next).await
    }

    /// `setArchived` (DM); mirrors the archive flag when wired.
    pub async fn set_archived(
        &mut self,
        peer_uuid: &str,
        conversation_uuid: &str,
        archived: bool,
    ) -> Result<bool, ChatOrganizerSessionError> {
        let peer = peer_uuid.trim();
        if peer.is_empty() {
            return Ok(false);
        }
        if self.keys.is_none() {
            self.warn("chat organizer setArchived blocked: keys not ready", "");
            return Ok(false);
        }
        let conv = conversation_uuid.trim().to_string();
        let intent = Intent::SetArchived {
            peer_uuid: peer.to_string(),
            conversation_uuid: conv.clone(),
            archived,
        };
        match self.apply_intent(&self.snapshot.state, &intent) {
            IntentOutcome::Blocked => Ok(false),
            IntentOutcome::Unchanged => {
                if !conv.is_empty() {
                    self.mirror_conversation_archived(&conv, peer, archived)
                        .await;
                }
                Ok(true)
            }
            IntentOutcome::Changed(next) => {
                let Some(owner) = self.snapshot.owner_user_uuid.clone() else {
                    return Ok(false);
                };
                self.mutate_with_intent(&owner, intent, next).await?;
                let ok = is_peer_archived(peer, &self.snapshot.state.archived_by_peer) == archived;
                if ok && !conv.is_empty() {
                    self.mirror_conversation_archived(&conv, peer, archived)
                        .await;
                }
                Ok(ok)
            }
        }
    }

    /// `setGroupArchived` (ORG `archivedByConversation` only).
    pub async fn set_group_archived(
        &mut self,
        conversation_uuid: &str,
        archived: bool,
    ) -> Result<bool, ChatOrganizerSessionError> {
        let conv = conversation_uuid.trim();
        if conv.is_empty() {
            return Ok(false);
        }
        if self.keys.is_none() {
            self.warn(
                "chat organizer setGroupArchived blocked: keys not ready",
                "",
            );
            return Ok(false);
        }
        let intent = Intent::SetGroupArchived {
            conversation_uuid: conv.to_string(),
            archived,
        };
        match self.apply_intent(&self.snapshot.state, &intent) {
            IntentOutcome::Blocked => Ok(false),
            IntentOutcome::Unchanged => {
                self.mirror_group_conversation_archived(conv, archived)
                    .await;
                self.flush_group_mirror_retries().await;
                Ok(true)
            }
            IntentOutcome::Changed(next) => {
                let Some(owner) = self.snapshot.owner_user_uuid.clone() else {
                    return Ok(false);
                };
                self.mutate_with_intent(&owner, intent, next).await?;
                let ok =
                    is_conversation_archived(conv, &self.snapshot.state.archived_by_conversation)
                        == archived;
                if ok {
                    self.mirror_group_conversation_archived(conv, archived)
                        .await;
                    self.flush_group_mirror_retries().await;
                }
                Ok(ok)
            }
        }
    }

    /// `setMuted` (peer + conversation flags).
    pub async fn set_muted(
        &mut self,
        peer_uuid: &str,
        conversation_uuid: &str,
        muted: bool,
    ) -> Result<(), ChatOrganizerSessionError> {
        let peer = peer_uuid.trim();
        if peer.is_empty() {
            return Ok(());
        }
        let intent = Intent::SetMuted {
            peer_uuid: peer.to_string(),
            conversation_uuid: conversation_uuid.to_string(),
            muted,
        };
        let next = match self.apply_intent(&self.snapshot.state, &intent) {
            IntentOutcome::Changed(next) => next,
            IntentOutcome::Unchanged | IntentOutcome::Blocked => return Ok(()),
        };
        let Some(owner) = self.snapshot.owner_user_uuid.clone() else {
            return Ok(());
        };
        self.mutate_with_intent(&owner, intent, next).await
    }

    /// `setKnownGroupUuids`: sticky group list; prunes vanished archives and reconciles mirrors.
    pub async fn set_known_group_uuids(&mut self, conversation_uuids: &[String]) {
        let mut next = BTreeSet::new();
        for id in conversation_uuids {
            let id = id.trim();
            if id.is_empty() {
                continue;
            }
            next.insert(id.to_string());
            next.insert(id.to_lowercase());
        }
        let previous = self.sticky_known_group_uuids.replace(next.clone());
        let Some(owner) = self.snapshot.owner_user_uuid.clone() else {
            return;
        };
        if let Some(previous) = previous {
            let gone: BTreeSet<String> = previous.difference(&next).cloned().collect();
            if let Some(pruned) =
                prune_archived_conversations(&self.snapshot.state.archived_by_conversation, &gone)
            {
                let mut state = self.snapshot.state.clone();
                state.archived_by_conversation = pruned;
                self.persist(&owner, state.clone());
                if self.keys.is_some() {
                    let base = state.revision;
                    match self.put_state(&owner, base, &state, None).await {
                        Ok(saved) => self.persist(&owner, saved),
                        Err(error) => {
                            self.warn(
                                "chat organizer prune group archives put failed",
                                &error.to_string(),
                            );
                        }
                    }
                }
            }
        }
        let state = self.snapshot.state.clone();
        self.reconcile_group_archive_flags(&owner, &state).await;
    }

    fn archived_slot_count(&self, state: &ChatListOverlayState) -> usize {
        let dm_set = self.snapshot.owner_user_uuid.as_deref().map(|owner| {
            let mut set = BTreeSet::new();
            for peer in state.archived_by_peer.keys() {
                let id = self.conversations.dm_conversation_uuid(owner, peer);
                set.insert(id.clone());
                set.insert(id.to_lowercase());
            }
            set
        });
        count_archived_for_folder_icon(
            &state.archived_by_peer,
            &state.archived_by_conversation,
            dm_set.as_ref(),
        )
    }

    fn apply_intent(&self, state: &ChatListOverlayState, intent: &Intent) -> IntentOutcome {
        match intent {
            Intent::CreateFolder(entity) => {
                let mut next = state.clone();
                if let Some(index) = next
                    .entities
                    .iter()
                    .position(|candidate| candidate.id == entity.id)
                {
                    next.entities[index] = entity.clone();
                } else {
                    next.entities.push(entity.clone());
                }
                IntentOutcome::Changed(next)
            }
            Intent::AddPeer {
                entity_id,
                peer_uuid,
            } => match add_peer_to_chat_list_entity(&state.entities, entity_id, peer_uuid) {
                Some(entities) => {
                    let mut next = state.clone();
                    next.entities = entities;
                    IntentOutcome::Changed(next)
                }
                None => IntentOutcome::Blocked,
            },
            Intent::RemoveFolder { entity_id, .. } => {
                match remove_chat_list_entity(&state.entities, entity_id) {
                    Some(entities) => {
                        let mut next = state.clone();
                        next.entities = entities;
                        IntentOutcome::Changed(next)
                    }
                    None => IntentOutcome::Blocked,
                }
            }
            Intent::SetArchived {
                peer_uuid,
                conversation_uuid,
                archived,
            } => {
                if *archived
                    && !can_archive_chat_list_peer(
                        self.archived_slot_count(state),
                        state.entities.len(),
                        CHAT_LIST_MAX_FOLDER_ICONS,
                    )
                {
                    return IntentOutcome::Blocked;
                }
                let peer_map =
                    set_peer_archived_flag(&state.archived_by_peer, peer_uuid, *archived);
                let conv = conversation_uuid.trim();
                let conv_map = if conv.is_empty() {
                    None
                } else {
                    set_peer_archived_flag(&state.archived_by_conversation, conv, *archived)
                };
                if peer_map.is_none() && conv_map.is_none() {
                    return IntentOutcome::Unchanged;
                }
                let mut next = state.clone();
                if let Some(map) = peer_map {
                    next.archived_by_peer = map;
                }
                if let Some(map) = conv_map {
                    next.archived_by_conversation = map;
                }
                IntentOutcome::Changed(next)
            }
            Intent::SetGroupArchived {
                conversation_uuid,
                archived,
            } => {
                let conv = conversation_uuid.trim();
                if conv.is_empty() {
                    return IntentOutcome::Blocked;
                }
                if *archived
                    && !can_archive_chat_list_peer(
                        self.archived_slot_count(state),
                        state.entities.len(),
                        CHAT_LIST_MAX_FOLDER_ICONS,
                    )
                {
                    return IntentOutcome::Blocked;
                }
                match set_peer_archived_flag(&state.archived_by_conversation, conv, *archived) {
                    Some(map) => {
                        let mut next = state.clone();
                        next.archived_by_conversation = map;
                        IntentOutcome::Changed(next)
                    }
                    None => IntentOutcome::Unchanged,
                }
            }
            Intent::SetMuted {
                peer_uuid,
                conversation_uuid,
                muted,
            } => {
                let peer_map = set_peer_muted_flag(&state.muted_by_peer, peer_uuid, *muted);
                let conv = conversation_uuid.trim();
                let conv_map = if conv.is_empty() {
                    None
                } else {
                    set_peer_muted_flag(&state.muted_by_conversation, conv, *muted)
                };
                if peer_map.is_none() && conv_map.is_none() {
                    return IntentOutcome::Unchanged;
                }
                let mut next = state.clone();
                if let Some(map) = peer_map {
                    next.muted_by_peer = map;
                }
                if let Some(map) = conv_map {
                    next.muted_by_conversation = map;
                }
                IntentOutcome::Changed(next)
            }
        }
    }

    fn revert_intent(&self, state: &ChatListOverlayState, intent: &Intent) -> ChatListOverlayState {
        match intent {
            Intent::CreateFolder(entity) => {
                let mut next = state.clone();
                next.entities.retain(|candidate| candidate.id != entity.id);
                next
            }
            Intent::AddPeer {
                entity_id,
                peer_uuid,
            } => {
                let mut next = state.clone();
                for entity in &mut next.entities {
                    if entity.id == *entity_id {
                        entity.member_peer_uuids.retain(|peer| peer != peer_uuid);
                    }
                }
                next
            }
            Intent::RemoveFolder { entity_id, removed } => {
                if let Some(removed) = removed
                    && !state.entities.iter().any(|entity| entity.id == *entity_id)
                {
                    let mut next = state.clone();
                    next.entities.push(removed.clone());
                    return next;
                }
                state.clone()
            }
            Intent::SetArchived {
                peer_uuid,
                conversation_uuid,
                archived,
            } => {
                let inverted = Intent::SetArchived {
                    peer_uuid: peer_uuid.clone(),
                    conversation_uuid: conversation_uuid.clone(),
                    archived: !*archived,
                };
                match self.apply_intent(state, &inverted) {
                    IntentOutcome::Changed(next) => next,
                    IntentOutcome::Unchanged | IntentOutcome::Blocked => state.clone(),
                }
            }
            Intent::SetGroupArchived {
                conversation_uuid,
                archived,
            } => {
                let inverted = Intent::SetGroupArchived {
                    conversation_uuid: conversation_uuid.clone(),
                    archived: !*archived,
                };
                match self.apply_intent(state, &inverted) {
                    IntentOutcome::Changed(next) => next,
                    IntentOutcome::Unchanged | IntentOutcome::Blocked => state.clone(),
                }
            }
            Intent::SetMuted {
                peer_uuid,
                conversation_uuid,
                muted,
            } => {
                let inverted = Intent::SetMuted {
                    peer_uuid: peer_uuid.clone(),
                    conversation_uuid: conversation_uuid.clone(),
                    muted: !*muted,
                };
                match self.apply_intent(state, &inverted) {
                    IntentOutcome::Changed(next) => next,
                    IntentOutcome::Unchanged | IntentOutcome::Blocked => state.clone(),
                }
            }
        }
    }

    async fn put_state(
        &self,
        owner: &str,
        base_revision: u64,
        state: &ChatListOverlayState,
        intent: Option<&Intent>,
    ) -> Result<ChatListOverlayState, ChatOrganizerSessionError> {
        let keys = self
            .keys
            .as_ref()
            .ok_or(ChatOrganizerSessionError::KeysNotReady)?;
        let mut working = state.clone();
        let mut revision = base_revision;
        for attempt in 0..=MAX_409_RETRIES {
            let next_revision = revision.saturating_add(1);
            let plain = overlay_state_to_organizer_plaintext(&working, self.now_iso());
            let wire = self
                .crypto
                .build_wire(owner, next_revision, &plain, keys)
                .await?;
            match self.http.put_blob(wire).await {
                Ok(()) => {
                    working.revision = next_revision;
                    working.migrated_to_org = true;
                    return Ok(working);
                }
                Err(error) if error.is_conflict() => {
                    if attempt == MAX_409_RETRIES {
                        return Err(ChatOrganizerSessionError::Http(error));
                    }
                    let blob = self.http.get_blob().await?;
                    let Some(blob) = blob else {
                        return Err(ChatOrganizerSessionError::ConflictBlobMissing);
                    };
                    let decrypted = self.crypto.decrypt_wire(owner, &blob.wire, keys).await?;
                    if revision >= 1 && decrypted.revision < revision {
                        return Err(ChatOrganizerSessionError::RollbackRejected {
                            local: revision,
                            remote: decrypted.revision,
                        });
                    }
                    working = organizer_plaintext_to_overlay_state(
                        &decrypted.state,
                        decrypted.revision,
                        true,
                    );
                    revision = decrypted.revision;
                    if let Some(intent) = intent
                        && let IntentOutcome::Changed(next) = self.apply_intent(&working, intent)
                    {
                        working = next;
                    }
                }
                Err(error) => return Err(ChatOrganizerSessionError::Http(error)),
            }
        }
        Err(ChatOrganizerSessionError::RetriesExhausted)
    }

    async fn sync_from_server(&mut self) {
        let Some(owner) = self.snapshot.owner_user_uuid.clone() else {
            return;
        };
        if self.keys.is_none() {
            return;
        }
        self.refresh_seq = self.refresh_seq.wrapping_add(1);
        let seq = self.refresh_seq;
        self.snapshot.syncing = true;
        self.snapshot.decrypt_error = None;
        self.sync_inner(&owner, seq).await;
        if self.snapshot.owner_user_uuid.as_deref() == Some(owner.as_str())
            && self.refresh_seq == seq
        {
            self.snapshot.syncing = false;
        }
    }

    async fn sync_inner(&mut self, owner: &str, seq: u64) {
        let blob = match self.http.get_blob().await {
            Ok(blob) => blob,
            Err(error) => {
                self.warn("chat organizer refresh failed", &error.to_string());
                return;
            }
        };
        if self.snapshot.owner_user_uuid.as_deref() != Some(owner) || self.refresh_seq != seq {
            return;
        }

        if let Some(blob) = blob {
            let decrypted = match self.decrypt_wire(owner, &blob.wire).await {
                Ok(decrypted) => decrypted,
                Err(error) => {
                    self.warn("chat organizer decrypt failed", &error.to_string());
                    self.snapshot.decrypt_error = Some(error.to_string());
                    return;
                }
            };
            if self.snapshot.owner_user_uuid.as_deref() != Some(owner) || self.refresh_seq != seq {
                return;
            }
            let local_revision = self.snapshot.state.revision;
            if local_revision >= 1 && decrypted.revision < local_revision {
                let message = format!(
                    "Chat organizer rollback rejected: remote rev {} < local {}.",
                    decrypted.revision, local_revision
                );
                self.warn("chat organizer rejected older remote revision", &message);
                self.snapshot.decrypt_error = Some(message);
                return;
            }
            let next =
                organizer_plaintext_to_overlay_state(&decrypted.state, decrypted.revision, true);
            self.persist(owner, next.clone());
            self.reconcile_server_archive_flags(owner, &next).await;
            self.reconcile_group_archive_flags(owner, &next).await;
            return;
        }

        let local = self.persistence.read(owner);
        if local.migrated_to_org || local.revision > 0 {
            self.warn(
                "chat organizer server blob missing but local migrated",
                "keeping local cache, no re-seed",
            );
            self.snapshot.decrypt_error =
                Some("Chat organizer blob missing on server (local cache kept).".to_string());
            return;
        }

        let mut seed = local.clone();
        if self.http.has_plaintext_overlay() {
            match self.http.get_plaintext_overlay().await {
                Ok(Some(raw)) => {
                    if let Some(from_api) = chat_list_overlay_from_api(&raw, self.now_ms()) {
                        seed = merge_overlay_for_migrate(&local, Some(&from_api));
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    self.warn(
                        "chat organizer plaintext overlay migrate read failed",
                        &error.to_string(),
                    );
                }
            }
        }
        seed.revision = 0;

        match self.put_state(owner, 0, &seed, None).await {
            Ok(saved) => self.persist(owner, saved),
            Err(ChatOrganizerSessionError::Http(error)) if error.is_conflict() => {
                if let Ok(Some(again)) = self.http.get_blob().await
                    && let Ok(decrypted) = self.decrypt_wire(owner, &again.wire).await
                {
                    let next = organizer_plaintext_to_overlay_state(
                        &decrypted.state,
                        decrypted.revision,
                        true,
                    );
                    self.persist(owner, next);
                }
            }
            Err(error) => {
                self.warn("chat organizer migrate failed", &error.to_string());
            }
        }
    }

    async fn decrypt_wire(
        &self,
        owner: &str,
        wire: &str,
    ) -> Result<ChatOrganizerDecrypted, ChatOrganizerSessionError> {
        let keys = self
            .keys
            .as_ref()
            .ok_or(ChatOrganizerSessionError::KeysNotReady)?;
        Ok(self.crypto.decrypt_wire(owner, wire, keys).await?)
    }

    async fn mutate_with_intent(
        &mut self,
        owner: &str,
        intent: Intent,
        optimistic: ChatListOverlayState,
    ) -> Result<(), ChatOrganizerSessionError> {
        if self.keys.is_none() {
            return Ok(());
        }
        self.persist(owner, optimistic);
        let live = self.snapshot.state.clone();
        let with_intent = match self.apply_intent(&live, &intent) {
            IntentOutcome::Changed(next) => next,
            IntentOutcome::Unchanged | IntentOutcome::Blocked => live,
        };
        let base = with_intent.revision;
        match self
            .put_state(owner, base, &with_intent, Some(&intent))
            .await
        {
            Ok(saved) => {
                self.persist(owner, saved);
                Ok(())
            }
            Err(error) => {
                self.warn("chat organizer mutate failed", &error.to_string());
                let reverted = self.revert_intent(&self.snapshot.state, &intent);
                self.persist(owner, reverted);
                Err(error)
            }
        }
    }

    async fn mirror_conversation_archived(
        &mut self,
        conversation_uuid: &str,
        peer_uuid: &str,
        archived: bool,
    ) {
        if !self.http.has_conversation_archive_mirror() {
            return;
        }
        if let Err(error) = self
            .http
            .set_conversation_archived(
                conversation_uuid.to_string(),
                peer_uuid.to_string(),
                archived,
            )
            .await
        {
            self.warn(
                "chat organizer archive flag mirror failed",
                &error.to_string(),
            );
        }
    }

    async fn mirror_group_conversation_archived(
        &mut self,
        conversation_uuid: &str,
        archived: bool,
    ) -> bool {
        if !self.http.has_group_archive_mirror() {
            return true;
        }
        match self
            .http
            .set_group_conversation_archived(conversation_uuid.to_string(), archived)
            .await
        {
            Ok(()) => true,
            Err(error) => {
                self.warn(
                    "chat organizer group archive flag mirror failed",
                    &error.to_string(),
                );
                self.pending_group_mirror_retries
                    .push((conversation_uuid.to_string(), archived));
                false
            }
        }
    }

    async fn flush_group_mirror_retries(&mut self) {
        if !self.http.has_group_archive_mirror() || self.pending_group_mirror_retries.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.pending_group_mirror_retries);
        for (conversation_uuid, archived) in batch {
            self.mirror_group_conversation_archived(&conversation_uuid, archived)
                .await;
        }
    }

    async fn reconcile_server_archive_flags(&mut self, owner: &str, state: &ChatListOverlayState) {
        if !self.http.has_conversation_archive_mirror() {
            return;
        }
        if self.archive_flags_reconciled_for_owner.as_deref() == Some(owner) {
            return;
        }
        self.archive_flags_reconciled_for_owner = Some(owner.to_string());

        let mut server = BTreeSet::new();
        if self.http.has_plaintext_overlay() {
            match self.http.get_plaintext_overlay().await {
                Ok(Some(raw)) => {
                    if let Some(from_api) = chat_list_overlay_from_api(&raw, self.now_ms()) {
                        server = from_api.archived_by_peer.keys().cloned().collect();
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    self.warn(
                        "chat organizer archive reconcile: overlay read failed",
                        &error.to_string(),
                    );
                }
            }
        }

        let desired: BTreeSet<String> = state.archived_by_peer.keys().cloned().collect();
        for peer in desired.difference(&server) {
            let conversation = self.conversations.dm_conversation_uuid(owner, peer);
            self.mirror_conversation_archived(&conversation, peer, true)
                .await;
        }
        for peer in server.difference(&desired) {
            let conversation = self.conversations.dm_conversation_uuid(owner, peer);
            self.mirror_conversation_archived(&conversation, peer, false)
                .await;
        }
    }

    async fn reconcile_group_archive_flags(&mut self, owner: &str, state: &ChatListOverlayState) {
        if !self.http.has_group_archive_mirror() {
            return;
        }
        let Some(sticky) = self.sticky_known_group_uuids.clone() else {
            return;
        };
        let desired_map = state.archived_by_conversation.clone();
        let fingerprint = format!(
            "{owner}:{}",
            group_archive_reconcile_fingerprint(&sticky, &desired_map)
        );
        if self.last_group_reconcile_fingerprint.as_deref() == Some(fingerprint.as_str())
            && self.pending_group_mirror_retries.is_empty()
        {
            return;
        }

        let mut server = BTreeSet::new();
        if self.http.has_archived_group_list() {
            match self.http.list_archived_group_conversations().await {
                Ok(list) => {
                    server = list
                        .iter()
                        .map(|id| id.trim().to_lowercase())
                        .filter(|id| !id.is_empty())
                        .collect();
                }
                Err(error) => {
                    self.warn(
                        "chat organizer group archive reconcile: list failed",
                        &error.to_string(),
                    );
                }
            }
        }
        if self.snapshot.owner_user_uuid.as_deref() != Some(owner)
            || self.sticky_known_group_uuids.as_ref() != Some(&sticky)
        {
            return;
        }

        let desired: BTreeSet<String> = desired_map
            .keys()
            .filter(|id| sticky.contains(*id) || sticky.contains(&id.to_lowercase()))
            .cloned()
            .collect();
        for conversation in &desired {
            let key = conversation.to_lowercase();
            if server.contains(&key) || server.contains(conversation) {
                continue;
            }
            self.mirror_group_conversation_archived(conversation, true)
                .await;
        }
        for conversation in &server {
            let still_desired = desired
                .iter()
                .any(|id| id == conversation || id.to_lowercase() == conversation.as_str());
            if still_desired {
                continue;
            }
            if !sticky.contains(conversation) && !sticky.contains(&conversation.to_lowercase()) {
                continue;
            }
            self.mirror_group_conversation_archived(conversation, false)
                .await;
        }
        self.flush_group_mirror_retries().await;
        if self.snapshot.owner_user_uuid.as_deref() == Some(owner)
            && self.sticky_known_group_uuids.as_ref() == Some(&sticky)
        {
            self.last_group_reconcile_fingerprint = Some(fingerprint);
        }
    }

    fn persist(&mut self, owner: &str, state: ChatListOverlayState) {
        self.persistence.write(owner, &state);
        self.snapshot.state = state;
    }

    fn warn(&self, message: &str, detail: &str) {
        let detail = (!detail.is_empty()).then_some(detail);
        self.telemetry.warn(message, detail);
    }

    fn now_ms(&self) -> i64 {
        i64::try_from(self.clock.now_ms()).unwrap_or(i64::MAX)
    }

    fn now_iso(&self) -> String {
        let milliseconds = self.now_ms();
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(milliseconds) * 1_000_000)
            .ok()
            .and_then(|instant| instant.format(&Rfc3339).ok())
            .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string())
    }
}

fn group_archive_reconcile_fingerprint(
    sticky: &BTreeSet<String>,
    desired: &ChatListFlagMap,
) -> String {
    let mut sticky_keys: Vec<String> = sticky
        .iter()
        .map(|id| id.trim().to_lowercase())
        .filter(|id| !id.is_empty())
        .collect();
    sticky_keys.sort();
    sticky_keys.dedup();
    let sticky_lower: BTreeSet<&str> = sticky_keys.iter().map(String::as_str).collect();
    let mut desired_keys: Vec<String> = desired
        .keys()
        .map(|id| id.trim().to_lowercase())
        .filter(|id| !id.is_empty() && sticky_lower.contains(id.as_str()))
        .collect();
    desired_keys.sort();
    desired_keys.dedup();
    format!("{}|{}", sticky_keys.join(","), desired_keys.join(","))
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::task::{Context, Poll, Waker};

    use serde_json::json;

    use super::*;
    use crate::folders::{ChatListOverlayState, create_chat_list_folder_entity};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn keys() -> ChatOrganizerKeys {
        ChatOrganizerKeys {
            agreement_private_key: vec![1; 32],
            signing_private_key: vec![2; 32],
        }
    }

    #[derive(Default)]
    struct FakeHttp {
        blob: RefCell<Option<ChatOrganizerBlob>>,
        overlay: RefCell<Option<Value>>,
        conflicts: Cell<usize>,
        archived_groups: RefCell<Vec<String>>,
    }

    impl FakeHttp {
        fn with_blob(revision: u64, state: FscpOrganizerStatePlaintext) -> Self {
            let http = Self::default();
            let wire = serde_json::to_string(&(revision, state)).unwrap();
            *http.blob.borrow_mut() = Some(ChatOrganizerBlob {
                revision,
                wire,
                updated_at: "t".to_string(),
            });
            http
        }
    }

    impl ChatOrganizerHttp for FakeHttp {
        fn get_blob(
            &self,
        ) -> impl Future<Output = Result<Option<ChatOrganizerBlob>, ChatOrganizerHttpError>>
        {
            let blob = self.blob.borrow().clone();
            async move { Ok(blob) }
        }

        fn put_blob(
            &self,
            wire: String,
        ) -> impl Future<Output = Result<(), ChatOrganizerHttpError>> {
            let conflict = self.conflicts.get() > 0;
            if conflict {
                self.conflicts.set(self.conflicts.get() - 1);
            }
            let blob = &self.blob;
            async move {
                if conflict {
                    return Err(ChatOrganizerHttpError::conflict("conflict"));
                }
                let parsed: (u64, FscpOrganizerStatePlaintext) =
                    serde_json::from_str(&wire).unwrap();
                *blob.borrow_mut() = Some(ChatOrganizerBlob {
                    revision: parsed.0,
                    wire,
                    updated_at: "t".to_string(),
                });
                Ok(())
            }
        }

        fn has_plaintext_overlay(&self) -> bool {
            true
        }

        fn get_plaintext_overlay(
            &self,
        ) -> impl Future<Output = Result<Option<Value>, ChatOrganizerHttpError>> {
            let overlay = self.overlay.borrow().clone();
            async move { Ok(overlay) }
        }

        fn has_conversation_archive_mirror(&self) -> bool {
            true
        }

        async fn set_conversation_archived(
            &self,
            _conversation_uuid: String,
            _peer_uuid: String,
            _archived: bool,
        ) -> Result<(), ChatOrganizerHttpError> {
            Ok(())
        }

        fn has_group_archive_mirror(&self) -> bool {
            true
        }

        async fn set_group_conversation_archived(
            &self,
            _conversation_uuid: String,
            _archived: bool,
        ) -> Result<(), ChatOrganizerHttpError> {
            Ok(())
        }

        fn has_archived_group_list(&self) -> bool {
            true
        }

        fn list_archived_group_conversations(
            &self,
        ) -> impl Future<Output = Result<Vec<String>, ChatOrganizerHttpError>> {
            let list = self.archived_groups.borrow().clone();
            async move { Ok(list) }
        }
    }

    #[derive(Default)]
    struct FakeCrypto;

    impl ChatOrganizerCrypto for FakeCrypto {
        fn build_wire(
            &self,
            _owner_user_uuid: &str,
            revision: u64,
            state: &FscpOrganizerStatePlaintext,
            _keys: &ChatOrganizerKeys,
        ) -> impl Future<Output = Result<String, ChatOrganizerCryptoError>> {
            let wire = serde_json::to_string(&(revision, state)).unwrap();
            async move { Ok(wire) }
        }

        fn decrypt_wire(
            &self,
            _owner_user_uuid: &str,
            wire: &str,
            _keys: &ChatOrganizerKeys,
        ) -> impl Future<Output = Result<ChatOrganizerDecrypted, ChatOrganizerCryptoError>>
        {
            let parsed: Result<(u64, FscpOrganizerStatePlaintext), _> = serde_json::from_str(wire);
            async move {
                let (revision, state) = parsed.map_err(|error| {
                    ChatOrganizerCryptoError::new(format!("bad fake wire: {error}"))
                })?;
                Ok(ChatOrganizerDecrypted { state, revision })
            }
        }
    }

    #[derive(Default)]
    struct FakePersistence {
        states: RefCell<BTreeMap<String, ChatListOverlayState>>,
    }

    impl ChatOrganizerPersistence for FakePersistence {
        fn read(&self, owner_user_uuid: &str) -> ChatListOverlayState {
            self.states
                .borrow()
                .get(owner_user_uuid)
                .cloned()
                .unwrap_or_else(empty_chat_list_overlay_state)
        }

        fn write(&self, owner_user_uuid: &str, state: &ChatListOverlayState) {
            self.states
                .borrow_mut()
                .insert(owner_user_uuid.to_string(), state.clone());
        }
    }

    struct FixedClock(u64);

    impl Clock for FixedClock {
        fn now_ms(&self) -> u64 {
            self.0
        }
    }

    #[derive(Default)]
    struct RecordingTelemetry;

    impl ChatOrganizerTelemetry for RecordingTelemetry {
        fn warn(&self, _message: &str, _detail: Option<&str>) {}
    }

    #[derive(Default)]
    struct CounterIds(usize);

    impl ChatOrganizerIdSource for CounterIds {
        fn next_id(&mut self) -> String {
            self.0 += 1;
            format!("fld_{}", self.0)
        }
    }

    struct FakeConversations;

    impl ChatOrganizerConversationIds for FakeConversations {
        fn dm_conversation_uuid(&self, owner_user_uuid: &str, peer_user_uuid: &str) -> String {
            format!("dm-{owner_user_uuid}-{peer_user_uuid}")
        }
    }

    type TestSession = ChatOrganizerSession<
        FakeHttp,
        FakeCrypto,
        FakePersistence,
        FixedClock,
        RecordingTelemetry,
        CounterIds,
        FakeConversations,
    >;

    fn new_session(http: FakeHttp, persistence: FakePersistence) -> TestSession {
        ChatOrganizerSession::new(
            http,
            FakeCrypto,
            persistence,
            FixedClock(1_700_000_000_000),
            RecordingTelemetry,
            CounterIds::default(),
            FakeConversations,
        )
    }

    #[test]
    fn first_refresh_migrates_the_plaintext_overlay() {
        let http = FakeHttp::default();
        *http.overlay.borrow_mut() = Some(json!({
            "entities": [],
            "archivedPeerUuids": ["u1"],
            "mutedPeerUuids": [],
        }));
        let mut session = new_session(http, FakePersistence::default());
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        assert_eq!(session.snapshot().state.revision, 1);
        assert!(session.snapshot().state.migrated_to_org);
        assert_eq!(
            session.snapshot().state.archived_by_peer,
            BTreeMap::from([("u1".to_string(), true)])
        );
        assert_eq!(session.snapshot().decrypt_error, None);
    }

    #[test]
    fn does_not_reseed_when_the_local_cache_was_already_migrated() {
        let persistence = FakePersistence::default();
        let mut local = empty_chat_list_overlay_state();
        local.revision = 3;
        local.migrated_to_org = true;
        persistence
            .states
            .borrow_mut()
            .insert("owner".to_string(), local);
        let mut session = new_session(FakeHttp::default(), persistence);
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        assert!(
            session
                .snapshot()
                .decrypt_error
                .as_deref()
                .unwrap()
                .contains("blob missing on server")
        );
        assert_eq!(session.snapshot().state.revision, 3);
    }

    #[test]
    fn rejects_an_older_remote_revision() {
        let mut local = empty_chat_list_overlay_state();
        local.revision = 3;
        local.migrated_to_org = true;
        let persistence = FakePersistence::default();
        persistence
            .states
            .borrow_mut()
            .insert("owner".to_string(), local);
        let remote = fscp_client::empty_fscp_organizer_state("t");
        let http = FakeHttp::with_blob(2, remote);
        let mut session = new_session(http, persistence);
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        assert!(
            session
                .snapshot()
                .decrypt_error
                .as_deref()
                .unwrap()
                .contains("rollback rejected")
        );
        assert_eq!(session.snapshot().state.revision, 3);
    }

    #[test]
    fn retries_a_409_with_a_fresh_revision() {
        let http = FakeHttp::default();
        http.conflicts.set(1);
        let remote = fscp_client::empty_fscp_organizer_state("t");
        let wire = serde_json::to_string(&(2u64, remote)).unwrap();
        *http.blob.borrow_mut() = Some(ChatOrganizerBlob {
            revision: 2,
            wire,
            updated_at: "t".to_string(),
        });
        let persistence = FakePersistence::default();
        let mut session = new_session(http, persistence);
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        // `set_keys` syncs from the remote revision 2; the folder write then starts at rev 2.
        let created =
            block_on(session.create_folder("folder-outline", &["u1".to_string()], Some("Работа")))
                .unwrap()
                .unwrap();
        assert_eq!(created.id, "fld_1");
        assert_eq!(session.snapshot().state.revision, 3);
        assert!(
            session
                .snapshot()
                .state
                .entities
                .iter()
                .any(|entity| entity.id == "fld_1")
        );
    }

    #[test]
    fn create_folder_is_optimistic_and_persists() {
        let mut session = new_session(FakeHttp::default(), FakePersistence::default());
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        let created = block_on(session.create_folder(
            "briefcase-outline",
            &["u1".to_string()],
            Some("Работа"),
        ))
        .unwrap()
        .unwrap();
        assert_eq!(created.label, "Работа");
        assert_eq!(session.snapshot().state.revision, 2);
        assert_eq!(session.snapshot().state.entities.len(), 1);
    }

    #[test]
    fn set_archived_updates_both_maps_and_mirrors() {
        let mut session = new_session(FakeHttp::default(), FakePersistence::default());
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        let archived = block_on(session.set_archived("peer", "conv", true)).unwrap();
        assert!(archived);
        assert!(
            session
                .snapshot()
                .state
                .archived_by_peer
                .contains_key("peer")
        );
        assert!(
            session
                .snapshot()
                .state
                .archived_by_conversation
                .contains_key("conv")
        );
    }

    #[test]
    fn set_muted_updates_peer_and_conversation() {
        let mut session = new_session(FakeHttp::default(), FakePersistence::default());
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        block_on(session.set_muted("peer", "conv", true)).unwrap();
        assert!(session.snapshot().state.muted_by_peer.contains_key("peer"));
        assert!(
            session
                .snapshot()
                .state
                .muted_by_conversation
                .contains_key("conv")
        );
    }

    #[test]
    fn known_group_prune_removes_the_archived_conversation() {
        let mut session = new_session(FakeHttp::default(), FakePersistence::default());
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        block_on(session.set_known_group_uuids(&["g1".to_string()]));
        assert!(block_on(session.set_group_archived("g1", true)).unwrap());
        assert!(
            session
                .snapshot()
                .state
                .archived_by_conversation
                .contains_key("g1")
        );
        block_on(session.set_known_group_uuids(&[]));
        assert!(session.snapshot().state.archived_by_conversation.is_empty());
    }

    #[test]
    fn archive_is_blocked_when_the_icon_row_is_full() {
        let mut state = empty_chat_list_overlay_state();
        state.revision = 3;
        state.migrated_to_org = true;
        for index in 0..4 {
            state.entities.push(create_chat_list_folder_entity(
                format!("fld_{index}"),
                Some("F"),
                "folder-outline",
                &[],
                1,
            ));
        }
        let persistence = FakePersistence::default();
        persistence
            .states
            .borrow_mut()
            .insert("owner".to_string(), state);
        let mut session = new_session(FakeHttp::default(), persistence);
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        assert!(!block_on(session.set_archived("peer", "conv", true)).unwrap());
        assert!(
            !session
                .snapshot()
                .state
                .archived_by_peer
                .contains_key("peer")
        );
    }

    #[test]
    fn hydrate_clears_organizer_keys_when_the_owner_changes_or_logs_out() {
        let mut session = new_session(FakeHttp::default(), FakePersistence::default());
        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        assert!(session.snapshot().keys_ready);
        assert!(session.keys.is_some());

        block_on(session.hydrate(None));
        assert!(!session.snapshot().keys_ready);
        assert!(session.keys.is_none());

        block_on(session.hydrate(Some("owner")));
        block_on(session.set_keys(Some(keys())));
        block_on(session.hydrate(Some("another-owner")));
        assert!(!session.snapshot().keys_ready);
        assert!(session.keys.is_none());
    }
}
