//! Chat-list folders, overlay state and server DTO mapping.
//!
//! Byte-for-byte behavioural mirror of
//! `packages/flora_client_core/src/messaging/chat_list_folders.ts` (`W2d`, `P3-5`). The TypeScript
//! module stays the fallback until `W2c1b-chat`; this crate is the Rust owner of the same rules
//! (`architecture.md` §8.1).
//!
//! Pure functions only: no I/O, no ambient clock and no ambient RNG. A parser that mirrors
//! `Date.now()` fallbacks takes the instant it should denote as an explicit `now_ms` argument.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// System archive folder id — always the rightmost icon, just before «+».
pub const CHAT_LIST_ARCHIVE_FOLDER_ID: &str = "archived";

/// Maximum number of folder icons in the row (custom + archive); «+» is not counted.
pub const CHAT_LIST_MAX_FOLDER_ICONS: usize = 4;

/// Matches the server / SQL `label` `VARCHAR(80)`.
pub const CHAT_LIST_FOLDER_LABEL_MAX: usize = 80;

/// Wire/API folder icon names — the Ionicons glyph names the Mobile picker uses.
pub const CHAT_LIST_FOLDER_ICON_NAMES: [&str; 12] = [
    "folder-outline",
    "briefcase-outline",
    "heart-outline",
    "star-outline",
    "flash-outline",
    "home-outline",
    "game-controller-outline",
    "musical-notes-outline",
    "airplane-outline",
    "cafe-outline",
    "book-outline",
    "construct-outline",
];

/// Whether `value` is one of [`CHAT_LIST_FOLDER_ICON_NAMES`].
#[must_use]
pub fn is_chat_list_folder_icon_name(value: &str) -> bool {
    CHAT_LIST_FOLDER_ICON_NAMES.contains(&value)
}

/// Kind of a chat-list entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatListEntityKind {
    /// A user folder.
    Folder,
    /// A group label.
    Group,
}

impl ChatListEntityKind {
    /// Wire name (`"folder"` / `"group"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Group => "group",
        }
    }

    /// Parse the wire name.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "folder" => Some(Self::Folder),
            "group" => Some(Self::Group),
            _ => None,
        }
    }
}

/// Page/folder selector of the chat list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChatListFolderId {
    /// The main list (`"all"`).
    All,
    /// The system archive (`"archived"`).
    Archived,
    /// A custom folder/group id.
    Custom(String),
}

impl ChatListFolderId {
    /// Parse the wire name.
    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value {
            "all" => Self::All,
            "archived" => Self::Archived,
            other => Self::Custom(other.to_string()),
        }
    }

    /// Wire name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::All => "all",
            Self::Archived => "archived",
            Self::Custom(id) => id,
        }
    }
}

/// One folder as the UI renders it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatListFolderDef {
    /// Folder id.
    pub id: String,
    /// Display label.
    pub label: String,
    /// Entity kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ChatListEntityKind>,
    /// Ionicon name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Local avatar URI (no server asset yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_uri: Option<String>,
}

/// One cached folder/group entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatListCustomEntity {
    /// Client-issued id.
    pub id: String,
    /// Entity kind.
    pub kind: ChatListEntityKind,
    /// Display label.
    pub label: String,
    /// Ionicon name (`folder` only in the current picker).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Local avatar URI (`group` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_uri: Option<String>,
    /// DM peers in the folder.
    pub member_peer_uuids: Vec<String>,
    /// Group conversations in the folder (`conversationUuid`).
    #[serde(default)]
    pub member_conversation_uuids: Vec<String>,
    /// Client creation timestamp in milliseconds.
    pub created_at_ms: i64,
}

/// Flag map mirroring the TS `Record<string, true>` (only `true` entries are kept).
pub type ChatListFlagMap = BTreeMap<String, bool>;

/// Cached chat-list overlay state (local cache; the FSCP-ORG blob is the server SoT).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatListOverlayState {
    /// Schema version (`1`).
    pub v: u8,
    /// Folders and group labels.
    pub entities: Vec<ChatListCustomEntity>,
    /// Archived DM chats by peer uuid.
    pub archived_by_peer: ChatListFlagMap,
    /// Muted DM chats by peer uuid.
    pub muted_by_peer: ChatListFlagMap,
    /// Archived group conversations by conversation uuid.
    #[serde(default)]
    pub archived_by_conversation: ChatListFlagMap,
    /// Muted group conversations by conversation uuid.
    #[serde(default)]
    pub muted_by_conversation: ChatListFlagMap,
    /// Last known server revision (`0` = none).
    #[serde(default)]
    pub revision: u64,
    /// Local flag: the plaintext overlay was already seeded into the ORG blob.
    #[serde(default)]
    pub migrated_to_org: bool,
}

/// The system archive entry (`chat_list_folders.ts` `CHAT_LIST_FOLDER_ARCHIVE`).
#[must_use]
pub fn chat_list_folder_archive() -> ChatListFolderDef {
    ChatListFolderDef {
        id: CHAT_LIST_ARCHIVE_FOLDER_ID.to_string(),
        label: "Архив".to_string(),
        kind: Some(ChatListEntityKind::Folder),
        icon: None,
        avatar_uri: None,
    }
}

/// `emptyChatListOverlayState`.
#[must_use]
pub fn empty_chat_list_overlay_state() -> ChatListOverlayState {
    ChatListOverlayState {
        v: 1,
        entities: Vec::new(),
        archived_by_peer: ChatListFlagMap::new(),
        muted_by_peer: ChatListFlagMap::new(),
        archived_by_conversation: ChatListFlagMap::new(),
        muted_by_conversation: ChatListFlagMap::new(),
        revision: 0,
        migrated_to_org: false,
    }
}

/// `String.prototype.slice(0, CHAT_LIST_FOLDER_LABEL_MAX)` in UTF-16 code units.
pub(crate) fn truncate_label(label: &str) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for character in label.chars() {
        let width = character.len_utf16();
        if units + width > CHAT_LIST_FOLDER_LABEL_MAX {
            break;
        }
        units += width;
        out.push(character);
    }
    out
}

/// Trim, drop blanks and keep the first occurrence of every peer uuid.
fn unique_peer_uuids(peers: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for peer in peers {
        let id = peer.trim();
        if id.is_empty() || !seen.insert(id) {
            continue;
        }
        out.push(id.to_string());
    }
    out
}

/// Failure creating a group entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChatListEntityError {
    /// The group name is blank.
    #[error("Укажите название группы.")]
    MissingName,
    /// The group has no members.
    #[error("Добавьте хотя бы одного участника.")]
    MissingMembers,
}

/// `createChatListFolderEntity` with the id and clock injected.
#[must_use]
pub fn create_chat_list_folder_entity(
    id: impl Into<String>,
    label: Option<&str>,
    icon: impl Into<String>,
    member_peer_uuids: &[String],
    now_ms: i64,
) -> ChatListCustomEntity {
    let label = label.map(str::trim).filter(|value| !value.is_empty());
    ChatListCustomEntity {
        id: id.into(),
        kind: ChatListEntityKind::Folder,
        label: truncate_label(label.unwrap_or("Папка")),
        icon: Some(icon.into()),
        avatar_uri: None,
        member_peer_uuids: unique_peer_uuids(member_peer_uuids),
        member_conversation_uuids: Vec::new(),
        created_at_ms: now_ms,
    }
}

/// `createChatListGroupEntity` with the id and clock injected.
///
/// # Errors
///
/// [`ChatListEntityError::MissingName`] for a blank name,
/// [`ChatListEntityError::MissingMembers`] when every member id is blank.
pub fn create_chat_list_group_entity(
    id: impl Into<String>,
    name: &str,
    avatar_uri: Option<String>,
    member_peer_uuids: &[String],
    now_ms: i64,
) -> Result<ChatListCustomEntity, ChatListEntityError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ChatListEntityError::MissingName);
    }
    let members = unique_peer_uuids(member_peer_uuids);
    if members.is_empty() {
        return Err(ChatListEntityError::MissingMembers);
    }
    Ok(ChatListCustomEntity {
        id: id.into(),
        kind: ChatListEntityKind::Group,
        label: truncate_label(name),
        icon: None,
        avatar_uri,
        member_peer_uuids: members,
        member_conversation_uuids: Vec::new(),
        created_at_ms: now_ms,
    })
}

/// `entitiesToFolderDefs`.
#[must_use]
pub fn entities_to_folder_defs(entities: &[ChatListCustomEntity]) -> Vec<ChatListFolderDef> {
    entities
        .iter()
        .map(|entity| ChatListFolderDef {
            id: entity.id.clone(),
            label: entity.label.clone(),
            kind: Some(entity.kind),
            icon: entity.icon.clone(),
            avatar_uri: entity.avatar_uri.clone(),
        })
        .collect()
}

/// `membershipByEntityId`: entity id → peer member ids.
#[must_use]
pub fn membership_by_entity_id(entities: &[ChatListCustomEntity]) -> BTreeMap<String, Vec<String>> {
    entities
        .iter()
        .map(|entity| (entity.id.clone(), entity.member_peer_uuids.clone()))
        .collect()
}

/// `addPeerToChatListEntity`: `None` when nothing changed (mirrors the TS reference identity).
#[must_use]
pub fn add_peer_to_chat_list_entity(
    entities: &[ChatListCustomEntity],
    entity_id: &str,
    peer_uuid: &str,
) -> Option<Vec<ChatListCustomEntity>> {
    let peer = peer_uuid.trim();
    if peer.is_empty() {
        return None;
    }
    let target = entities.iter().position(|entity| entity.id == entity_id)?;
    if entities[target]
        .member_peer_uuids
        .iter()
        .any(|id| id == peer)
    {
        return None;
    }
    let mut next = entities.to_vec();
    next[target].member_peer_uuids.push(peer.to_string());
    Some(next)
}

/// `removeChatListEntity`: `None` when the id is absent.
#[must_use]
pub fn remove_chat_list_entity(
    entities: &[ChatListCustomEntity],
    entity_id: &str,
) -> Option<Vec<ChatListCustomEntity>> {
    if !entities.iter().any(|entity| entity.id == entity_id) {
        return None;
    }
    Some(
        entities
            .iter()
            .filter(|entity| entity.id != entity_id)
            .cloned()
            .collect(),
    )
}

/// `countArchivedPeers`; with `known_peer_uuids`, counts only peers still known.
#[must_use]
pub fn count_archived_peers(
    archived_by_peer: &ChatListFlagMap,
    known_peer_uuids: Option<&BTreeSet<String>>,
) -> usize {
    match known_peer_uuids {
        None => archived_by_peer.len(),
        Some(known) => archived_by_peer
            .keys()
            .filter(|uuid| known.contains(*uuid))
            .count(),
    }
}

/// `isConversationArchived`.
#[must_use]
pub fn is_conversation_archived(
    conversation_uuid: &str,
    archived_by_conversation: &ChatListFlagMap,
) -> bool {
    archived_by_conversation.contains_key(conversation_uuid)
}

/// `countArchivedForFolderIcon` — avoids double-counting DM side-writes.
#[must_use]
pub fn count_archived_for_folder_icon(
    archived_by_peer: &ChatListFlagMap,
    archived_by_conversation: &ChatListFlagMap,
    dm_conversation_uuids_of_archived_peers: Option<&BTreeSet<String>>,
) -> usize {
    let peer_count = count_archived_peers(archived_by_peer, None);
    if let Some(dm) = dm_conversation_uuids_of_archived_peers {
        let group_only = archived_by_conversation
            .keys()
            .filter(|id| !dm.contains(*id) && !dm.contains(&id.to_lowercase()))
            .count();
        return peer_count + group_only;
    }
    peer_count + archived_by_conversation.len().saturating_sub(peer_count)
}

/// `countArchivedGroupConversations`.
#[must_use]
pub fn count_archived_group_conversations(
    archived_by_conversation: &ChatListFlagMap,
    known_group_uuids: &BTreeSet<String>,
) -> usize {
    archived_by_conversation
        .keys()
        .filter(|id| known_group_uuids.contains(*id))
        .count()
}

/// `filterGroupsByFolder`: `all` hides archived, `archived` keeps them, custom folders are empty.
#[must_use]
pub fn filter_groups_by_folder<'a, T>(
    items: &'a [T],
    folder: &ChatListFolderId,
    archived_by_conversation: &ChatListFlagMap,
    conversation_uuid: impl Fn(&T) -> &str,
) -> Vec<&'a T> {
    match folder {
        ChatListFolderId::Archived => items
            .iter()
            .filter(|item| {
                is_conversation_archived(conversation_uuid(item), archived_by_conversation)
            })
            .collect(),
        ChatListFolderId::All => items
            .iter()
            .filter(|item| {
                !is_conversation_archived(conversation_uuid(item), archived_by_conversation)
            })
            .collect(),
        ChatListFolderId::Custom(_) => Vec::new(),
    }
}

/// `pruneArchivedConversations`: `None` when nothing changed.
#[must_use]
pub fn prune_archived_conversations(
    archived_by_conversation: &ChatListFlagMap,
    gone_group_uuids: &BTreeSet<String>,
) -> Option<ChatListFlagMap> {
    if gone_group_uuids.is_empty() {
        return None;
    }
    let mut next = archived_by_conversation.clone();
    let mut changed = false;
    for uuid in gone_group_uuids {
        if next.remove(uuid).is_some() {
            changed = true;
        }
        let lower = uuid.to_lowercase();
        if lower != *uuid && next.remove(&lower).is_some() {
            changed = true;
        }
    }
    changed.then_some(next)
}

/// `orderChatListFolders`: custom folders first, the system archive last, duplicates dropped.
#[must_use]
pub fn order_chat_list_folders(folders: &[ChatListFolderDef]) -> Vec<ChatListFolderDef> {
    let mut seen = BTreeSet::new();
    let mut custom = Vec::new();
    let mut archive = None;
    for folder in folders {
        if folder.id == CHAT_LIST_ARCHIVE_FOLDER_ID {
            archive = Some(chat_list_folder_archive());
            continue;
        }
        if !seen.insert(folder.id.clone()) {
            continue;
        }
        custom.push(folder.clone());
    }
    if let Some(archive) = archive {
        custom.push(archive);
    }
    custom
}

/// `maxCustomChatListFolders`.
#[must_use]
pub fn max_custom_chat_list_folders(archived_count: usize, max_icons: usize) -> usize {
    let reserve_archive = usize::from(archived_count > 0);
    max_icons.saturating_sub(reserve_archive)
}

/// `canCreateChatListFolder`.
#[must_use]
pub fn can_create_chat_list_folder(
    archived_count: usize,
    custom_folder_count: usize,
    max_icons: usize,
) -> bool {
    custom_folder_count < max_custom_chat_list_folders(archived_count, max_icons)
}

/// `canArchiveChatListPeer`.
#[must_use]
pub fn can_archive_chat_list_peer(
    archived_count: usize,
    custom_folder_count: usize,
    max_icons: usize,
) -> bool {
    archived_count > 0 || custom_folder_count < max_icons
}

/// `listVisibleChatFolders`: capped custom folders, then the archive when non-empty.
#[must_use]
pub fn list_visible_chat_folders(
    archived_count: usize,
    custom_folders: &[ChatListFolderDef],
    max_icons: usize,
) -> Vec<ChatListFolderDef> {
    let custom_cap = max_custom_chat_list_folders(archived_count, max_icons);
    let mut folders: Vec<ChatListFolderDef> =
        custom_folders.iter().take(custom_cap).cloned().collect();
    if archived_count > 0 {
        folders.push(chat_list_folder_archive());
    }
    order_chat_list_folders(&folders)
}

/// `chatListFolderPageIds`: `all` is always the leftmost page.
#[must_use]
pub fn chat_list_folder_page_ids(visible_folders: &[ChatListFolderDef]) -> Vec<ChatListFolderId> {
    let mut pages = vec![ChatListFolderId::All];
    pages.extend(
        visible_folders
            .iter()
            .map(|folder| ChatListFolderId::parse(&folder.id)),
    );
    pages
}

/// `chatListFolderPageIndex`: unknown folder falls back to the first page.
#[must_use]
pub fn chat_list_folder_page_index(pages: &[ChatListFolderId], folder: &ChatListFolderId) -> usize {
    pages.iter().position(|page| page == folder).unwrap_or(0)
}

/// `normalizeChatListFolder`: a vanished active folder falls back to `all`.
#[must_use]
pub fn normalize_chat_list_folder(
    folder: &ChatListFolderId,
    archived_count: usize,
    known_custom_ids: Option<&BTreeSet<String>>,
) -> ChatListFolderId {
    match folder {
        ChatListFolderId::Archived if archived_count == 0 => ChatListFolderId::All,
        ChatListFolderId::Custom(id)
            if known_custom_ids.is_some_and(|known| !known.contains(id)) =>
        {
            ChatListFolderId::All
        }
        other => other.clone(),
    }
}

/// `isPeerArchived`.
#[must_use]
pub fn is_peer_archived(peer_uuid: &str, archived_by_peer: &ChatListFlagMap) -> bool {
    archived_by_peer.contains_key(peer_uuid)
}

/// `filterConversationsByFolder`: custom folders use membership, archived peers stay hidden.
#[must_use]
pub fn filter_conversations_by_folder<'a, T>(
    items: &'a [T],
    folder: &ChatListFolderId,
    archived_by_peer: &ChatListFlagMap,
    membership_by_folder_id: &BTreeMap<String, Vec<String>>,
    other_user_uuid: impl Fn(&T) -> &str,
) -> Vec<&'a T> {
    match folder {
        ChatListFolderId::Archived => items
            .iter()
            .filter(|item| is_peer_archived(other_user_uuid(item), archived_by_peer))
            .collect(),
        ChatListFolderId::All => items
            .iter()
            .filter(|item| !is_peer_archived(other_user_uuid(item), archived_by_peer))
            .collect(),
        ChatListFolderId::Custom(id) => {
            let Some(members) = membership_by_folder_id.get(id) else {
                return Vec::new();
            };
            let members: BTreeSet<&str> = members.iter().map(String::as_str).collect();
            items
                .iter()
                .filter(|item| {
                    let peer = other_user_uuid(item);
                    members.contains(peer) && !is_peer_archived(peer, archived_by_peer)
                })
                .collect()
        }
    }
}

/// `pruneArchivedPeers`: `None` when every archived peer is still known.
#[must_use]
pub fn prune_archived_peers(
    archived_by_peer: &ChatListFlagMap,
    known_peer_uuids: &BTreeSet<String>,
) -> Option<ChatListFlagMap> {
    let next: ChatListFlagMap = archived_by_peer
        .iter()
        .filter(|(uuid, _)| known_peer_uuids.contains(*uuid))
        .map(|(uuid, flag)| (uuid.clone(), *flag))
        .collect();
    (next.len() != archived_by_peer.len()).then_some(next)
}

/// `setPeerArchivedFlag`: `None` when the flag is already in the requested state.
#[must_use]
pub fn set_peer_archived_flag(
    archived_by_peer: &ChatListFlagMap,
    peer_uuid: &str,
    archived: bool,
) -> Option<ChatListFlagMap> {
    if archived {
        if archived_by_peer.contains_key(peer_uuid) {
            return None;
        }
        let mut next = archived_by_peer.clone();
        next.insert(peer_uuid.to_string(), true);
        return Some(next);
    }
    if !archived_by_peer.contains_key(peer_uuid) {
        return None;
    }
    let mut next = archived_by_peer.clone();
    next.remove(peer_uuid);
    Some(next)
}

/// `setPeerMutedFlag`.
#[must_use]
pub fn set_peer_muted_flag(
    muted_by_peer: &ChatListFlagMap,
    peer_uuid: &str,
    muted: bool,
) -> Option<ChatListFlagMap> {
    set_peer_archived_flag(muted_by_peer, peer_uuid, muted)
}

/// `parsePeerFlagMap`: only `true` values with a non-blank key survive.
fn parse_peer_flag_map(raw: Option<&Value>) -> ChatListFlagMap {
    let mut out = ChatListFlagMap::new();
    let Some(Value::Object(map)) = raw else {
        return out;
    };
    for (key, value) in map {
        if value.as_bool() == Some(true) && !key.trim().is_empty() {
            out.insert(key.clone(), true);
        }
    }
    out
}

/// `peerUuidsToFlagMap`: string entries only, trimmed, first occurrence wins.
fn peer_uuids_to_flag_map(raw: Option<&Value>) -> ChatListFlagMap {
    let mut out = ChatListFlagMap::new();
    let Some(Value::Array(items)) = raw else {
        return out;
    };
    for item in items {
        if let Some(value) = item.as_str() {
            let id = value.trim();
            if !id.is_empty() {
                out.insert(id.to_string(), true);
            }
        }
    }
    out
}

fn string_members(raw: Option<&Value>) -> Option<Vec<String>> {
    let Value::Array(items) = raw? else {
        return None;
    };
    let values: Vec<String> = items
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    Some(unique_peer_uuids(&values))
}

fn created_at_ms(raw: Option<&Value>, now_ms: i64) -> i64 {
    raw.and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .map_or(now_ms, |value| value as i64)
}

/// `parseCustomEntity` (local cache shape).
fn parse_custom_entity(raw: &Value, now_ms: i64) -> Option<ChatListCustomEntity> {
    let object = raw.as_object()?;
    let id = object.get("id")?.as_str()?;
    if id.is_empty() {
        return None;
    }
    let kind = ChatListEntityKind::parse(object.get("kind")?.as_str()?)?;
    let label = object.get("label")?.as_str()?.trim();
    if label.is_empty() {
        return None;
    }
    let member_peer_uuids = string_members(object.get("memberPeerUuids"))?;
    Some(ChatListCustomEntity {
        id: id.to_string(),
        kind,
        label: truncate_label(label),
        icon: object
            .get("icon")
            .and_then(Value::as_str)
            .map(str::to_string),
        avatar_uri: match object.get("avatarUri") {
            Some(Value::String(uri)) => Some(uri.clone()),
            _ => None,
        },
        member_peer_uuids,
        member_conversation_uuids: string_members(object.get("memberConversationUuids"))
            .unwrap_or_default(),
        created_at_ms: created_at_ms(object.get("createdAtMs"), now_ms),
    })
}

fn parse_rfc3339_ms(raw: &str) -> Option<i64> {
    let parsed = OffsetDateTime::parse(raw, &Rfc3339).ok()?;
    Some(
        parsed
            .unix_timestamp()
            .saturating_mul(1_000)
            .saturating_add(i64::from(parsed.millisecond())),
    )
}

/// Remote (server DTO) avatar URIs must be absolute HTTPS URLs with a plain host (no
/// credentials or port); local `file://` cache values stay confined to the local entity shape
/// (`parse_custom_entity`) and the mobile renderer still accepts only HTTPS URLs.
fn safe_remote_avatar_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return None;
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("HTTPS://"))?;
    if rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let valid_authority = !authority.is_empty()
        && !authority.starts_with('.')
        && !authority.ends_with('.')
        && authority
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if !valid_authority || rest[authority_end..].starts_with("//") {
        return None;
    }
    Some(trimmed.to_string())
}

/// `parseApiEntity` (server DTO shape).
fn parse_api_entity(raw: &Value, now_ms: i64) -> Option<ChatListCustomEntity> {
    let object = raw.as_object()?;
    let id = object.get("id")?.as_str()?;
    if id.is_empty() {
        return None;
    }
    let kind = match object.get("kind")?.as_str()? {
        "folder" | "Folder" => ChatListEntityKind::Folder,
        "group" | "Group" => ChatListEntityKind::Group,
        _ => return None,
    };
    let label = object.get("label")?.as_str()?.trim();
    if label.is_empty() {
        return None;
    }
    let members = object
        .get("memberPeerUuids")
        .or_else(|| object.get("member_peer_uuids"));
    let member_peer_uuids = string_members(members)?;
    let created_at = object
        .get("createdAt")
        .or_else(|| object.get("created_at"))
        .and_then(Value::as_str)
        .and_then(parse_rfc3339_ms)
        .unwrap_or(now_ms);
    Some(ChatListCustomEntity {
        id: id.to_string(),
        kind,
        label: truncate_label(label),
        icon: object
            .get("icon")
            .and_then(Value::as_str)
            .map(str::to_string),
        avatar_uri: match object.get("avatarUri") {
            Some(Value::String(uri)) => safe_remote_avatar_uri(uri),
            Some(Value::Null) | None => object
                .get("avatar_uri")
                .and_then(Value::as_str)
                .and_then(safe_remote_avatar_uri),
            _ => object
                .get("avatar_uri")
                .and_then(Value::as_str)
                .and_then(safe_remote_avatar_uri),
        },
        member_peer_uuids,
        member_conversation_uuids: Vec::new(),
        created_at_ms: created_at,
    })
}

/// `parseChatListOverlayState` — lenient local-cache parser; `now_ms` replaces `Date.now()`.
#[must_use]
pub fn parse_chat_list_overlay_state(raw: &Value, now_ms: i64) -> Option<ChatListOverlayState> {
    let object = raw.as_object()?;
    if object.get("v").and_then(Value::as_u64) != Some(1) {
        return None;
    }
    let Value::Array(items) = object.get("entities")? else {
        return None;
    };
    let entities = items
        .iter()
        .filter_map(|item| parse_custom_entity(item, now_ms))
        .collect();
    let revision = object
        .get("revision")
        .and_then(Value::as_u64)
        .or_else(|| {
            object
                .get("revision")
                .and_then(Value::as_i64)
                .and_then(|value| u64::try_from(value).ok())
        })
        .unwrap_or(0);
    Some(ChatListOverlayState {
        v: 1,
        entities,
        archived_by_peer: parse_peer_flag_map(object.get("archivedByPeer")),
        muted_by_peer: parse_peer_flag_map(object.get("mutedByPeer")),
        archived_by_conversation: parse_peer_flag_map(object.get("archivedByConversation")),
        muted_by_conversation: parse_peer_flag_map(object.get("mutedByConversation")),
        revision,
        migrated_to_org: object.get("migratedToOrg").and_then(Value::as_bool) == Some(true),
    })
}

/// `chatListEntityFromApi`.
#[must_use]
pub fn chat_list_entity_from_api(raw: &Value, now_ms: i64) -> Option<ChatListCustomEntity> {
    parse_api_entity(raw, now_ms)
}

/// `chatListOverlayFromApi` — `GET /api/messaging/chat-list-overlay` DTO to local state.
#[must_use]
pub fn chat_list_overlay_from_api(raw: &Value, now_ms: i64) -> Option<ChatListOverlayState> {
    let object = raw.as_object()?;
    let Value::Array(items) = object.get("entities")? else {
        return None;
    };
    let entities = items
        .iter()
        .filter_map(|item| parse_api_entity(item, now_ms))
        .collect();
    let archived = match object.get("archivedPeerUuids") {
        Some(Value::Null) | None => object.get("archived_peer_uuids"),
        value => value,
    };
    let muted = match object.get("mutedPeerUuids") {
        Some(Value::Null) | None => object.get("muted_peer_uuids"),
        value => value,
    };
    Some(ChatListOverlayState {
        v: 1,
        entities,
        archived_by_peer: peer_uuids_to_flag_map(archived),
        muted_by_peer: peer_uuids_to_flag_map(muted),
        archived_by_conversation: ChatListFlagMap::new(),
        muted_by_conversation: ChatListFlagMap::new(),
        revision: 0,
        migrated_to_org: false,
    })
}

/// Whether a JSON object carries the overlay `entities` array (helper for the session).
#[must_use]
pub fn is_chat_list_overlay_payload(raw: &Value) -> bool {
    raw.as_object()
        .is_some_and(|object| object.contains_key("entities"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entity(id: &str, label: &str) -> ChatListFolderDef {
        ChatListFolderDef {
            id: id.to_string(),
            label: label.to_string(),
            kind: Some(ChatListEntityKind::Folder),
            icon: None,
            avatar_uri: None,
        }
    }

    fn conversation_uuid(value: &Value) -> &str {
        value["conversationUuid"].as_str().unwrap()
    }

    fn other_user_uuid(value: &Value) -> &str {
        value["otherUserUuid"].as_str().unwrap()
    }

    #[test]
    fn shows_archive_folder_only_when_there_is_at_least_one_archived_peer() {
        assert!(list_visible_chat_folders(0, &[], CHAT_LIST_MAX_FOLDER_ICONS).is_empty());
        assert_eq!(
            list_visible_chat_folders(1, &[], CHAT_LIST_MAX_FOLDER_ICONS)
                .iter()
                .map(|folder| folder.id.as_str())
                .collect::<Vec<_>>(),
            vec!["archived"]
        );
    }

    #[test]
    fn keeps_custom_folders_left_of_archive() {
        let custom = [entity("work", "Работа"), entity("friends", "Друзья")];
        assert_eq!(
            list_visible_chat_folders(0, &custom, CHAT_LIST_MAX_FOLDER_ICONS)
                .iter()
                .map(|folder| folder.id.as_str())
                .collect::<Vec<_>>(),
            vec!["work", "friends"]
        );
        assert_eq!(
            list_visible_chat_folders(2, &custom, CHAT_LIST_MAX_FOLDER_ICONS)
                .iter()
                .map(|folder| folder.id.as_str())
                .collect::<Vec<_>>(),
            vec!["work", "friends", "archived"]
        );
        assert_eq!(
            order_chat_list_folders(&[entity("archived", "Архив"), entity("work", "Работа")])
                .iter()
                .map(|folder| folder.id.as_str())
                .collect::<Vec<_>>(),
            vec!["work", "archived"]
        );
    }

    #[test]
    fn orders_pager_pages_with_all_leftmost() {
        let visible = list_visible_chat_folders(
            1,
            &[entity("work", "Работа"), entity("friends", "Друзья")],
            CHAT_LIST_MAX_FOLDER_ICONS,
        );
        let pages = chat_list_folder_page_ids(&visible);
        assert_eq!(
            pages
                .iter()
                .map(ChatListFolderId::as_str)
                .collect::<Vec<_>>(),
            vec!["all", "work", "friends", "archived"]
        );
        assert_eq!(
            chat_list_folder_page_index(&pages, &ChatListFolderId::All),
            0
        );
        assert_eq!(
            chat_list_folder_page_index(&pages, &ChatListFolderId::Archived),
            3
        );
        assert_eq!(
            chat_list_folder_page_index(&pages, &ChatListFolderId::Custom("missing".into())),
            0
        );
    }

    #[test]
    fn caps_folder_icons_at_four_including_archive() {
        let custom = [
            entity("a", "A"),
            entity("b", "B"),
            entity("c", "C"),
            entity("d", "D"),
            entity("e", "E"),
        ];
        assert_eq!(
            list_visible_chat_folders(0, &custom, CHAT_LIST_MAX_FOLDER_ICONS)
                .iter()
                .map(|folder| folder.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c", "d"]
        );
        assert_eq!(
            list_visible_chat_folders(1, &custom, CHAT_LIST_MAX_FOLDER_ICONS)
                .iter()
                .map(|folder| folder.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c", "archived"]
        );
        assert_eq!(max_custom_chat_list_folders(0, 4), 4);
        assert_eq!(max_custom_chat_list_folders(2, 4), 3);
        assert!(can_create_chat_list_folder(0, 3, 4));
        assert!(!can_create_chat_list_folder(0, 4, 4));
        assert!(!can_create_chat_list_folder(1, 3, 4));
        assert!(can_archive_chat_list_peer(0, 3, 4));
        assert!(!can_archive_chat_list_peer(0, 4, 4));
        assert!(can_archive_chat_list_peer(1, 4, 4));
    }

    #[test]
    fn falls_back_to_all_when_the_archive_becomes_empty() {
        assert_eq!(
            normalize_chat_list_folder(&ChatListFolderId::Archived, 0, None),
            ChatListFolderId::All
        );
        assert_eq!(
            normalize_chat_list_folder(&ChatListFolderId::Archived, 2, None),
            ChatListFolderId::Archived
        );
        assert_eq!(
            normalize_chat_list_folder(&ChatListFolderId::All, 0, None),
            ChatListFolderId::All
        );
        let known = BTreeSet::from(["fld_y".to_string()]);
        assert_eq!(
            normalize_chat_list_folder(&ChatListFolderId::Custom("fld_x".into()), 1, Some(&known)),
            ChatListFolderId::All
        );
        let known = BTreeSet::from(["fld_x".to_string()]);
        assert_eq!(
            normalize_chat_list_folder(&ChatListFolderId::Custom("fld_x".into()), 1, Some(&known)),
            ChatListFolderId::Custom("fld_x".into())
        );
    }

    #[test]
    fn count_archived_for_folder_icon_avoids_dm_double_count() {
        let peer = BTreeMap::from([("a".to_string(), true)]);
        let conv = BTreeMap::from([("dmA".to_string(), true)]);
        assert_eq!(count_archived_for_folder_icon(&peer, &conv, None), 1);
        let conv = BTreeMap::from([("dmA".to_string(), true), ("group1".to_string(), true)]);
        assert_eq!(count_archived_for_folder_icon(&peer, &conv, None), 2);
        let conv = BTreeMap::from([("group1".to_string(), true), ("group2".to_string(), true)]);
        assert_eq!(
            count_archived_for_folder_icon(&BTreeMap::new(), &conv, None),
            2
        );

        let dm_set = BTreeSet::from(["dmA".to_string()]);
        let conv = BTreeMap::from([("group1".to_string(), true)]);
        assert_eq!(
            count_archived_for_folder_icon(&peer, &conv, Some(&dm_set)),
            2
        );
        let conv = BTreeMap::from([("dmA".to_string(), true), ("group1".to_string(), true)]);
        assert_eq!(
            count_archived_for_folder_icon(&peer, &conv, Some(&dm_set)),
            2
        );

        let groups = [
            json!({ "conversationUuid": "g1" }),
            json!({ "conversationUuid": "g2" }),
        ];
        let archived = BTreeMap::from([("g1".to_string(), true)]);
        assert_eq!(
            filter_groups_by_folder(
                &groups,
                &ChatListFolderId::All,
                &archived,
                conversation_uuid
            )
            .iter()
            .map(|value| value["conversationUuid"].as_str().unwrap())
            .collect::<Vec<_>>(),
            vec!["g2"]
        );
        assert_eq!(
            filter_groups_by_folder(
                &groups,
                &ChatListFolderId::Archived,
                &archived,
                conversation_uuid
            )
            .iter()
            .map(|value| value["conversationUuid"].as_str().unwrap())
            .collect::<Vec<_>>(),
            vec!["g1"]
        );
    }

    #[test]
    fn filters_by_folder_and_custom_membership() {
        let items = [
            json!({ "otherUserUuid": "a" }),
            json!({ "otherUserUuid": "b" }),
            json!({ "otherUserUuid": "c" }),
        ];
        let archived = BTreeMap::from([("a".to_string(), true), ("c".to_string(), true)]);
        let uuid = other_user_uuid;
        let membership = BTreeMap::new();
        assert_eq!(
            filter_conversations_by_folder(
                &items,
                &ChatListFolderId::All,
                &archived,
                &membership,
                uuid
            )
            .iter()
            .map(|value| value["otherUserUuid"].as_str().unwrap())
            .collect::<Vec<_>>(),
            vec!["b"]
        );
        assert_eq!(
            filter_conversations_by_folder(
                &items,
                &ChatListFolderId::Archived,
                &archived,
                &membership,
                uuid
            )
            .iter()
            .map(|value| value["otherUserUuid"].as_str().unwrap())
            .collect::<Vec<_>>(),
            vec!["a", "c"]
        );

        let membership =
            BTreeMap::from([("work".to_string(), vec!["b".to_string(), "c".to_string()])]);
        assert_eq!(
            filter_conversations_by_folder(
                &items,
                &ChatListFolderId::Custom("work".into()),
                &BTreeMap::new(),
                &membership,
                uuid
            )
            .iter()
            .map(|value| value["otherUserUuid"].as_str().unwrap())
            .collect::<Vec<_>>(),
            vec!["b", "c"]
        );
        assert_eq!(
            filter_conversations_by_folder(
                &items,
                &ChatListFolderId::Custom("work".into()),
                &archived,
                &membership,
                uuid
            )
            .iter()
            .map(|value| value["otherUserUuid"].as_str().unwrap())
            .collect::<Vec<_>>(),
            vec!["b"]
        );
    }

    #[test]
    fn creates_folder_and_group_entities_and_maps_them_to_defs() {
        let folder = create_chat_list_folder_entity(
            "fld_1",
            None,
            "heart-outline",
            &["u1".to_string(), "u1".to_string(), "u2".to_string()],
            1,
        );
        assert_eq!(folder.kind, ChatListEntityKind::Folder);
        assert_eq!(folder.member_peer_uuids, vec!["u1", "u2"]);
        assert_eq!(folder.icon.as_deref(), Some("heart-outline"));
        assert_eq!(folder.label, "Папка");

        let group = create_chat_list_group_entity(
            "grp_1",
            "  Команда  ",
            Some("file://a.jpg".to_string()),
            &["u3".to_string()],
            2,
        )
        .unwrap();
        assert_eq!(group.kind, ChatListEntityKind::Group);
        assert_eq!(group.label, "Команда");
        assert_eq!(group.avatar_uri.as_deref(), Some("file://a.jpg"));

        let defs = entities_to_folder_defs(&[folder.clone(), group.clone()]);
        assert_eq!(
            defs.iter().map(|def| def.kind).collect::<Vec<_>>(),
            vec![
                Some(ChatListEntityKind::Folder),
                Some(ChatListEntityKind::Group)
            ]
        );
        assert_eq!(
            membership_by_entity_id(&[folder.clone(), group])
                .get(&folder.id)
                .cloned()
                .unwrap(),
            vec!["u1", "u2"]
        );
    }

    #[test]
    fn api_entities_only_keep_https_avatar_uris() {
        let base = json!({
            "id": "grp_1",
            "kind": "group",
            "label": "Команда",
            "memberPeerUuids": ["u1"],
        });
        let mut trusted = base.clone();
        trusted["avatarUri"] = json!("https://social.flora-s.net/api/media/avatar.jpg");
        assert_eq!(
            parse_api_entity(&trusted, 7).unwrap().avatar_uri.as_deref(),
            Some("https://social.flora-s.net/api/media/avatar.jpg")
        );
        for avatar in [
            "file:///data/user/0/social.flora.mobile/files/secret",
            "content://media/external/images/1",
            "javascript:alert(1)",
            "data:image/svg+xml,<svg/>",
            "http://social.flora-s.net/avatar.jpg",
            "https://user:pass@social.flora-s.net/avatar.jpg",
            "https://social.flora-s.net:8443/avatar.jpg",
            "https://.evil.example/avatar.jpg",
            "https://?x",
            "https://",
            "not a url",
        ] {
            let mut raw = base.clone();
            raw["avatarUri"] = json!(avatar);
            assert!(
                parse_api_entity(&raw, 7).unwrap().avatar_uri.is_none(),
                "expected rejection for {avatar}"
            );
        }
    }

    #[test]
    fn adds_peer_removes_entity_and_parses_overlay_state() {
        let folder =
            create_chat_list_folder_entity("fld_1", None, "folder-outline", &["u1".to_string()], 1);
        let next =
            add_peer_to_chat_list_entity(std::slice::from_ref(&folder), &folder.id, "u2").unwrap();
        assert_eq!(next[0].member_peer_uuids, vec!["u1", "u2"]);
        assert!(add_peer_to_chat_list_entity(&next, &folder.id, "u2").is_none());
        assert!(remove_chat_list_entity(&next, &folder.id).is_some());
        assert!(remove_chat_list_entity(&next, "missing").is_none());

        let raw = json!({
            "v": 1,
            "entities": [next[0].clone()],
            "archivedByPeer": { "u1": true },
            "mutedByPeer": {},
        });
        let parsed = parse_chat_list_overlay_state(&raw, 7).unwrap();
        assert_eq!(parsed.entities.len(), 1);
        assert_eq!(
            parsed.archived_by_peer,
            BTreeMap::from([("u1".to_string(), true)])
        );
    }

    #[test]
    fn prunes_deleted_peers_and_counts_only_known_ones() {
        let archived = BTreeMap::from([("a".to_string(), true), ("gone".to_string(), true)]);
        let known = BTreeSet::from(["a".to_string(), "b".to_string()]);
        assert_eq!(count_archived_peers(&archived, Some(&known)), 1);
        assert_eq!(
            prune_archived_peers(&archived, &known),
            Some(BTreeMap::from([("a".to_string(), true)]))
        );
    }

    #[test]
    fn toggles_archive_flag_immutably() {
        let empty = BTreeMap::new();
        let with_a = set_peer_archived_flag(&empty, "a", true).unwrap();
        assert_eq!(with_a, BTreeMap::from([("a".to_string(), true)]));
        assert!(set_peer_archived_flag(&with_a, "a", true).is_none());
        assert_eq!(
            set_peer_archived_flag(&with_a, "a", false),
            Some(BTreeMap::new())
        );
    }

    #[test]
    fn maps_server_overlay_dto_into_local_state() {
        let raw = json!({
            "entities": [{
                "id": "0193abcd-0000-7000-8000-000000000001",
                "kind": "folder",
                "label": "Работа",
                "icon": "briefcase-outline",
                "memberPeerUuids": ["u1", "u2"],
                "createdAt": "2026-08-02T10:00:00.000Z",
            }],
            "archivedPeerUuids": ["u3"],
            "mutedPeerUuids": ["u1"],
        });
        let mapped = chat_list_overlay_from_api(&raw, 7).unwrap();
        assert_eq!(mapped.entities.len(), 1);
        assert_eq!(
            mapped.entities[0].id,
            "0193abcd-0000-7000-8000-000000000001"
        );
        let expected = parse_rfc3339_ms("2026-08-02T10:00:00.000Z").unwrap();
        assert_eq!(mapped.entities[0].created_at_ms, expected);
        assert_eq!(
            mapped.archived_by_peer,
            BTreeMap::from([("u3".to_string(), true)])
        );
        assert_eq!(
            mapped.muted_by_peer,
            BTreeMap::from([("u1".to_string(), true)])
        );
    }
}
