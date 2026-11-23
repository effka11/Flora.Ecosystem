//! Mapping between the local chat-list overlay and the FSCP-ORG plaintext.
//!
//! Mirrors `packages/flora_client_core/src/messaging/chat_organizer_map.ts`. The FSCP-ORG types are
//! owned by `fscp-client` (`organizer.rs`, byte parity with `chat_organizer.ts`); this module only
//! maps the UI cache onto them and back. No crypto and no I/O.

use fscp_client::{
    FscpOrganizerAvatarUri, FscpOrganizerEntity, FscpOrganizerEntityKind,
    FscpOrganizerStatePlaintext,
};

use crate::folders::{
    ChatListCustomEntity, ChatListEntityKind, ChatListOverlayState, empty_chat_list_overlay_state,
    truncate_label,
};

fn ai_to_entity(entity: &ChatListCustomEntity) -> FscpOrganizerEntity {
    FscpOrganizerEntity {
        id: entity.id.clone(),
        kind: match entity.kind {
            ChatListEntityKind::Folder => FscpOrganizerEntityKind::Folder,
            ChatListEntityKind::Group => FscpOrganizerEntityKind::Group,
        },
        label: truncate_label(&entity.label),
        icon: entity.icon.clone(),
        avatar_uri: entity
            .avatar_uri
            .clone()
            .map_or(FscpOrganizerAvatarUri::Null, FscpOrganizerAvatarUri::Uri),
        member_peer_uuids: entity.member_peer_uuids.clone(),
        member_conversation_uuids: entity.member_conversation_uuids.clone(),
        created_at_ms: entity.created_at_ms,
    }
}

fn entity_to_ai(entity: &FscpOrganizerEntity) -> ChatListCustomEntity {
    ChatListCustomEntity {
        id: entity.id.clone(),
        kind: match entity.kind {
            FscpOrganizerEntityKind::Folder => ChatListEntityKind::Folder,
            FscpOrganizerEntityKind::Group => ChatListEntityKind::Group,
        },
        label: truncate_label(&entity.label),
        icon: entity.icon.clone(),
        avatar_uri: match &entity.avatar_uri {
            FscpOrganizerAvatarUri::Uri(uri) => Some(uri.clone()),
            FscpOrganizerAvatarUri::Null | FscpOrganizerAvatarUri::Absent => None,
        },
        member_peer_uuids: entity.member_peer_uuids.clone(),
        member_conversation_uuids: entity.member_conversation_uuids.clone(),
        created_at_ms: entity.created_at_ms,
    }
}

/// `overlayStateToOrganizerPlaintext`.
#[must_use]
pub fn overlay_state_to_organizer_plaintext(
    state: &ChatListOverlayState,
    client_updated_at: impl Into<String>,
) -> FscpOrganizerStatePlaintext {
    FscpOrganizerStatePlaintext {
        state_type: fscp_client::FSCP_ORGANIZER_STATE_TYPE.to_string(),
        version: fscp_client::FSCP_ORGANIZER_STATE_VERSION,
        entities: state.entities.iter().map(ai_to_entity).collect(),
        archived_by_peer: state.archived_by_peer.clone(),
        muted_by_peer: state.muted_by_peer.clone(),
        archived_by_conversation: state.archived_by_conversation.clone(),
        muted_by_conversation: state.muted_by_conversation.clone(),
        client_updated_at: client_updated_at.into(),
    }
}

/// `organizerPlaintextToOverlayState`.
#[must_use]
pub fn organizer_plaintext_to_overlay_state(
    plain: &FscpOrganizerStatePlaintext,
    revision: u64,
    migrated_to_org: bool,
) -> ChatListOverlayState {
    ChatListOverlayState {
        v: 1,
        entities: plain.entities.iter().map(entity_to_ai).collect(),
        archived_by_peer: plain.archived_by_peer.clone(),
        muted_by_peer: plain.muted_by_peer.clone(),
        archived_by_conversation: plain.archived_by_conversation.clone(),
        muted_by_conversation: plain.muted_by_conversation.clone(),
        revision,
        migrated_to_org,
    }
}

/// `mergeOverlayForMigrate`: local entries and flags win; new API entities keep their order.
#[must_use]
pub fn merge_overlay_for_migrate(
    local: &ChatListOverlayState,
    from_api: Option<&ChatListOverlayState>,
) -> ChatListOverlayState {
    let Some(from_api) = from_api else {
        return local.clone();
    };

    let mut entities: Vec<ChatListCustomEntity> = Vec::new();
    let mut indexes = std::collections::BTreeMap::new();
    for entity in from_api.entities.iter().chain(local.entities.iter()) {
        if let Some(index) = indexes.get(&entity.id).copied() {
            entities[index] = entity.clone();
        } else {
            indexes.insert(entity.id.clone(), entities.len());
            entities.push(entity.clone());
        }
    }

    let mut archived_by_peer = from_api.archived_by_peer.clone();
    archived_by_peer.extend(local.archived_by_peer.clone());
    let mut muted_by_peer = from_api.muted_by_peer.clone();
    muted_by_peer.extend(local.muted_by_peer.clone());
    let mut archived_by_conversation = from_api.archived_by_conversation.clone();
    archived_by_conversation.extend(local.archived_by_conversation.clone());
    let mut muted_by_conversation = from_api.muted_by_conversation.clone();
    muted_by_conversation.extend(local.muted_by_conversation.clone());

    ChatListOverlayState {
        v: 1,
        entities,
        archived_by_peer,
        muted_by_peer,
        archived_by_conversation,
        muted_by_conversation,
        revision: 0,
        migrated_to_org: false,
    }
}

/// `emptyOrganizerPlaintext`.
#[must_use]
pub fn empty_organizer_plaintext(
    client_updated_at: impl Into<String>,
) -> FscpOrganizerStatePlaintext {
    overlay_state_to_organizer_plaintext(&empty_chat_list_overlay_state(), client_updated_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::{ChatListEntityKind, ChatListFlagMap, create_chat_list_folder_entity};

    fn state() -> ChatListOverlayState {
        let folder = create_chat_list_folder_entity(
            "fld_1",
            Some("Работа"),
            "briefcase-outline",
            &["u1".to_string(), "u2".to_string()],
            10,
        );
        let group = ChatListCustomEntity {
            id: "grp_1".to_string(),
            kind: ChatListEntityKind::Group,
            label: "Команда".to_string(),
            icon: None,
            avatar_uri: Some("file://a.jpg".to_string()),
            member_peer_uuids: vec!["u3".to_string()],
            member_conversation_uuids: vec!["c1".to_string()],
            created_at_ms: 11,
        };
        ChatListOverlayState {
            v: 1,
            entities: vec![folder, group],
            archived_by_peer: ChatListFlagMap::from([("u9".to_string(), true)]),
            muted_by_peer: ChatListFlagMap::from([("u8".to_string(), true)]),
            archived_by_conversation: ChatListFlagMap::from([("c9".to_string(), true)]),
            muted_by_conversation: ChatListFlagMap::from([("c8".to_string(), true)]),
            revision: 3,
            migrated_to_org: true,
        }
    }

    #[test]
    fn overlay_round_trips_through_the_organizer_plaintext() {
        let original = state();
        let plain = overlay_state_to_organizer_plaintext(&original, "2026-11-21T00:00:00.000Z");
        assert_eq!(plain.state_type, "chat-organizer");
        assert_eq!(plain.version, 1);
        assert_eq!(plain.client_updated_at, "2026-11-21T00:00:00.000Z");
        assert_eq!(plain.entities.len(), 2);
        assert_eq!(
            plain.entities[1].avatar_uri,
            FscpOrganizerAvatarUri::Uri("file://a.jpg".into())
        );
        assert_eq!(plain.archived_by_peer.get("u9"), Some(&true));

        let restored = organizer_plaintext_to_overlay_state(&plain, 3, true);
        assert_eq!(restored, original);
    }

    #[test]
    fn labels_are_capped_at_the_folder_label_limit() {
        let mut original = state();
        original.entities[0].label = "x".repeat(120);
        let plain = overlay_state_to_organizer_plaintext(&original, "t");
        assert_eq!(plain.entities[0].label.chars().count(), 80);
    }

    #[test]
    fn merge_lets_local_entities_and_flags_win() {
        let local = ChatListOverlayState {
            v: 1,
            entities: vec![ChatListCustomEntity {
                id: "same".to_string(),
                kind: ChatListEntityKind::Folder,
                label: "local".to_string(),
                icon: None,
                avatar_uri: None,
                member_peer_uuids: vec!["l".to_string()],
                member_conversation_uuids: Vec::new(),
                created_at_ms: 1,
            }],
            archived_by_peer: ChatListFlagMap::from([("peer".to_string(), true)]),
            muted_by_peer: ChatListFlagMap::new(),
            archived_by_conversation: ChatListFlagMap::new(),
            muted_by_conversation: ChatListFlagMap::new(),
            revision: 1,
            migrated_to_org: false,
        };
        let from_api = ChatListOverlayState {
            v: 1,
            entities: vec![
                ChatListCustomEntity {
                    id: "same".to_string(),
                    kind: ChatListEntityKind::Folder,
                    label: "api".to_string(),
                    icon: None,
                    avatar_uri: None,
                    member_peer_uuids: Vec::new(),
                    member_conversation_uuids: Vec::new(),
                    created_at_ms: 2,
                },
                ChatListCustomEntity {
                    id: "api-only".to_string(),
                    kind: ChatListEntityKind::Group,
                    label: "api".to_string(),
                    icon: None,
                    avatar_uri: None,
                    member_peer_uuids: Vec::new(),
                    member_conversation_uuids: Vec::new(),
                    created_at_ms: 3,
                },
            ],
            archived_by_peer: ChatListFlagMap::from([("peer".to_string(), true)]),
            muted_by_peer: ChatListFlagMap::from([("api-muted".to_string(), true)]),
            archived_by_conversation: ChatListFlagMap::new(),
            muted_by_conversation: ChatListFlagMap::new(),
            revision: 9,
            migrated_to_org: true,
        };
        let merged = merge_overlay_for_migrate(&local, Some(&from_api));
        assert_eq!(merged.revision, 0);
        assert!(!merged.migrated_to_org);
        assert_eq!(merged.entities.len(), 2);
        assert_eq!(merged.entities[0].id, "same");
        assert_eq!(merged.entities[0].label, "local");
        assert_eq!(merged.entities[1].id, "api-only");
        assert_eq!(merged.muted_by_peer.get("api-muted"), Some(&true));

        assert_eq!(merge_overlay_for_migrate(&local, None), local);
    }

    #[test]
    fn empty_plaintext_is_the_empty_overlay() {
        let plain = empty_organizer_plaintext("t");
        assert!(plain.entities.is_empty());
        assert!(plain.archived_by_peer.is_empty());
        assert_eq!(plain.client_updated_at, "t");
    }
}
