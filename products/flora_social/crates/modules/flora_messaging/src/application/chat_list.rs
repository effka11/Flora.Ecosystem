//! Chat list overlay: folders (+ members) and per-peer archive/mute. No FSCP.

use std::collections::HashMap;
use std::sync::Arc;

use flora_messaging_contracts::{
    AddChatFolderMemberRequest, ChatListEntityDto, ChatListEntityKindDto, ChatListOverlayDto,
    CreateChatFolderRequest,
};
use flora_shared::time_fmt::format_utc_millis;
use flora_shared::uuid_v5::dm_conversation_uuid;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::infrastructure::ChatListRepo;

/// Совпадает с `CHAT_LIST_MAX_FOLDER_ICONS` в `@flora/client-core/messaging`.
const CHAT_LIST_MAX_FOLDER_ICONS: i64 = 4;

/// Hard bound on folder membership: `memberPeerUuids` comes straight from the client.
const CHAT_LIST_MAX_FOLDER_MEMBERS: usize = 200;

fn normalize_folder_members(owner: Uuid, raw: Vec<Uuid>) -> Result<Vec<Uuid>, ChatListError> {
    let mut seen = std::collections::HashSet::new();
    let mut members = Vec::new();
    for peer in raw {
        if peer.is_nil() || peer == owner || !seen.insert(peer) {
            continue;
        }
        if members.len() >= CHAT_LIST_MAX_FOLDER_MEMBERS {
            return Err(ChatListError::BadRequest(format!(
                "В папке может быть не больше {CHAT_LIST_MAX_FOLDER_MEMBERS} участников."
            )));
        }
        members.push(peer);
    }
    Ok(members)
}

/// Wire-имена из `CHAT_LIST_FOLDER_ICON_NAMES` (client-core).
const CHAT_LIST_FOLDER_ICONS: &[&str] = &[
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

#[derive(Debug, Clone)]
pub enum ChatListError {
    BadRequest(String),
    NotFound(String),
    Internal(String),
}

fn map_repo_err(e: String) -> ChatListError {
    if let Some(msg) = e.strip_prefix("LIMIT:") {
        ChatListError::BadRequest(msg.to_string())
    } else if e.contains("Некорректный") {
        ChatListError::BadRequest(e)
    } else {
        ChatListError::Internal(e)
    }
}

fn is_allowed_folder_icon(icon: &str) -> bool {
    CHAT_LIST_FOLDER_ICONS.contains(&icon)
}

/// Folder avatars are not rendered yet (groups are disabled), but persisted values must stay
/// harmless if a client later sends one: absolute HTTPS URLs with a plain host (no credentials
/// or port), bounded length.
fn is_allowed_avatar_uri(uri: &str) -> bool {
    if uri.is_empty() || uri.len() > 512 {
        return false;
    }
    if uri.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some(rest) = uri
        .strip_prefix("https://")
        .or_else(|| uri.strip_prefix("HTTPS://"))
    else {
        return false;
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let valid_authority = !authority.is_empty()
        && !authority.starts_with('.')
        && !authority.ends_with('.')
        && authority
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    valid_authority && !rest[authority_end..].starts_with("//")
}

/// RFC3339 с миллисекундами — wire-формат заморожен (`...00.000Z`).
/// `Err` недостижим: `OffsetDateTime` из `timestamptz` укладывается в год 0..=9999.
fn format_utc(at: OffsetDateTime) -> String {
    format_utc_millis(at).unwrap_or_default()
}

pub struct ChatListService {
    repo: Arc<ChatListRepo>,
}

impl ChatListService {
    pub fn new(repo: Arc<ChatListRepo>) -> Self {
        Self { repo }
    }

    pub async fn overlay(&self, owner: Uuid) -> Result<ChatListOverlayDto, ChatListError> {
        let (folders, members, flags) = tokio::join!(
            self.repo.list_folders(owner),
            self.repo.list_all_folder_members(owner),
            self.repo.list_flags(owner),
        );
        let folders = folders.map_err(ChatListError::Internal)?;
        let members = members.map_err(ChatListError::Internal)?;
        let flags = flags.map_err(ChatListError::Internal)?;
        let mut members_by_folder: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for (folder_id, peer) in members {
            members_by_folder.entry(folder_id).or_default().push(peer);
        }

        let mut entities = Vec::with_capacity(folders.len());
        for row in folders {
            let kind = match row.kind.as_str() {
                "folder" => ChatListEntityKindDto::Folder,
                "group" => ChatListEntityKindDto::Group,
                _ => continue,
            };
            entities.push(ChatListEntityDto {
                id: row.folder_id,
                kind,
                label: row.label,
                icon: row.icon,
                avatar_uri: row.avatar_uri,
                member_peer_uuids: members_by_folder.remove(&row.folder_id).unwrap_or_default(),
                created_at: format_utc(row.created_at),
            });
        }

        let mut archived_peer_uuids = Vec::new();
        let mut muted_peer_uuids = Vec::new();
        for f in flags {
            if f.is_archived {
                archived_peer_uuids.push(f.other_user_uuid);
            }
            if f.is_muted {
                muted_peer_uuids.push(f.other_user_uuid);
            }
        }

        Ok(ChatListOverlayDto {
            entities,
            archived_peer_uuids,
            muted_peer_uuids,
        })
    }

    pub async fn create_folder(
        &self,
        owner: Uuid,
        req: CreateChatFolderRequest,
    ) -> Result<ChatListEntityDto, ChatListError> {
        let label = req.label.trim().to_string();
        if label.is_empty() || label.len() > 80 {
            return Err(ChatListError::BadRequest(
                "Название папки: 1–80 символов.".into(),
            ));
        }
        let kind_dto = req.kind;
        let kind = match &kind_dto {
            ChatListEntityKindDto::Folder => "folder",
            ChatListEntityKindDto::Group => {
                return Err(ChatListError::BadRequest("Группы пока недоступны.".into()));
            }
        };
        let folder_id = Uuid::now_v7();
        let now = OffsetDateTime::now_utc();
        let members = normalize_folder_members(owner, req.member_peer_uuids)?;
        let icon = req
            .icon
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref name) = icon
            && !is_allowed_folder_icon(name)
        {
            return Err(ChatListError::BadRequest(
                "Недопустимая иконка папки.".into(),
            ));
        }
        let avatar_uri = req
            .avatar_uri
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref uri) = avatar_uri
            && !is_allowed_avatar_uri(uri)
        {
            return Err(ChatListError::BadRequest(
                "Недопустимый аватар папки.".into(),
            ));
        }

        self.repo
            .create_folder(
                owner,
                folder_id,
                kind,
                &label,
                icon.as_deref(),
                avatar_uri.as_deref(),
                &members,
                now,
                CHAT_LIST_MAX_FOLDER_ICONS,
            )
            .await
            .map_err(map_repo_err)?;

        Ok(ChatListEntityDto {
            id: folder_id,
            kind: kind_dto,
            label,
            icon,
            avatar_uri,
            member_peer_uuids: members,
            created_at: format_utc(now),
        })
    }

    pub async fn delete_folder(&self, owner: Uuid, folder_id: Uuid) -> Result<(), ChatListError> {
        let ok = self
            .repo
            .delete_folder(owner, folder_id)
            .await
            .map_err(ChatListError::Internal)?;
        if !ok {
            return Err(ChatListError::NotFound("Папка не найдена.".into()));
        }
        Ok(())
    }

    pub async fn add_folder_member(
        &self,
        owner: Uuid,
        folder_id: Uuid,
        req: AddChatFolderMemberRequest,
    ) -> Result<(), ChatListError> {
        if req.other_user_uuid.is_nil() || req.other_user_uuid == owner {
            return Err(ChatListError::BadRequest("Некорректный собеседник.".into()));
        }
        let ok = self
            .repo
            .add_folder_member(
                owner,
                folder_id,
                req.other_user_uuid,
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(|e| {
                if e.contains("Нельзя") {
                    ChatListError::BadRequest(e)
                } else {
                    ChatListError::Internal(e)
                }
            })?;
        if !ok {
            return Err(ChatListError::NotFound("Папка не найдена.".into()));
        }
        Ok(())
    }

    pub async fn set_archived(
        &self,
        owner: Uuid,
        conversation_uuid: Uuid,
        other_user_uuid: Uuid,
        archived: bool,
    ) -> Result<(), ChatListError> {
        let other = require_peer(owner, conversation_uuid, other_user_uuid)?;
        self.repo
            .set_archived_checked(
                owner,
                other,
                archived,
                OffsetDateTime::now_utc(),
                CHAT_LIST_MAX_FOLDER_ICONS,
            )
            .await
            .map_err(map_repo_err)
    }

    pub async fn set_muted(
        &self,
        owner: Uuid,
        conversation_uuid: Uuid,
        other_user_uuid: Uuid,
        muted: bool,
    ) -> Result<(), ChatListError> {
        let other = require_peer(owner, conversation_uuid, other_user_uuid)?;
        self.repo
            .set_muted(owner, other, muted, OffsetDateTime::now_utc())
            .await
            .map_err(|e| {
                if e.contains("Некорректный") {
                    ChatListError::BadRequest(e)
                } else {
                    ChatListError::Internal(e)
                }
            })
    }
}

fn require_peer(
    owner: Uuid,
    conversation_uuid: Uuid,
    other_user_uuid: Uuid,
) -> Result<Uuid, ChatListError> {
    if other_user_uuid.is_nil() || other_user_uuid == owner {
        return Err(ChatListError::BadRequest(
            "Укажите otherUserUuid собеседника.".into(),
        ));
    }
    if dm_conversation_uuid(&owner, &other_user_uuid) != conversation_uuid {
        return Err(ChatListError::BadRequest(
            "conversationUuid не совпадает с участниками.".into(),
        ));
    }
    Ok(other_user_uuid)
}

#[cfg(test)]
mod tests {
    use super::{ChatListError, is_allowed_avatar_uri, normalize_folder_members};
    use uuid::Uuid;

    #[test]
    fn folder_members_are_deduped_and_bounded() {
        let owner = Uuid::now_v7();
        let duplicate = Uuid::now_v7();
        let members = normalize_folder_members(
            owner,
            vec![owner, Uuid::nil(), duplicate, duplicate, Uuid::now_v7()],
        )
        .expect("within cap");
        assert_eq!(members.len(), 2);
        assert!(members.contains(&duplicate));

        let too_many: Vec<Uuid> = (0..=super::CHAT_LIST_MAX_FOLDER_MEMBERS)
            .map(|_| Uuid::now_v7())
            .collect();
        assert!(matches!(
            normalize_folder_members(owner, too_many),
            Err(ChatListError::BadRequest(_))
        ));
    }

    #[test]
    fn avatar_uri_only_accepts_bounded_https_urls() {
        assert!(is_allowed_avatar_uri(
            "https://social.flora-s.net/api/media/avatar.jpg"
        ));
        for uri in [
            "",
            "file:///data/user/0/social.flora.mobile/files/secret",
            "content://media/external/images/1",
            "javascript:alert(1)",
            "data:image/svg+xml,<svg/>",
            "http://social.flora-s.net/avatar.jpg",
            "https://user:pass@social.flora-s.net/avatar.jpg",
            "https://social.flora-s.net:8443/avatar.jpg",
            "https://.evil.example/avatar.jpg",
            "https://?x",
            "https://social.flora-s.net/avatar with space.jpg",
            "https://",
            "not a url",
        ] {
            assert!(!is_allowed_avatar_uri(uri), "expected rejection for {uri}");
        }
        assert!(!is_allowed_avatar_uri(&format!(
            "https://social.flora-s.net/{}",
            "a".repeat(600)
        )));
    }
}
