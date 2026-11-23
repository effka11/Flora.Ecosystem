//! `flora-client-chat` — chat domain mirrors of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. Target of `W2d` / `P3-5` (`next_architecture.md` §8.1): the crate owns
//! the client-side chat-list cache and the FSCP-ORG organizer sync that the TS
//! `@flora/client-core/messaging` modules implement today. Production chat stays off until
//! `W7b2a2`; this crate is a domain mirror, not a production surface.
//!
//! ## Boundaries
//!
//! - **No I/O.** No network, filesystem, ambient clock/RNG or storage. The organizer session takes
//!   ports (`ChatOrganizerHttp`, `ChatOrganizerCrypto`, `ChatOrganizerPersistence`) and an injected
//!   [`flora_client::Clock`]; the FSCP-ORG wire itself is built by `fscp-client`.
//! - **No UI.** The modules return data and pre-rendered labels only; a Leptos/native view renders
//!   them.
//! - **No secrets.** Keys live in the host adapter; the session only passes them through the
//!   crypto port. `flora-client-state`/`flora-client-fscp-state` stay in the dependency set for the
//!   chat state kinds, but no envelope is written from this crate in `W2d`.
//!
//! ## Modules
//!
//! - [`folders`] — chat-list folders, overlay state, caps and server DTO parsing (mirror of
//!   `chat_list_folders.ts`).
//! - [`organizer_map`] — overlay ↔ FSCP-ORG plaintext mapping (mirror of `chat_organizer_map.ts`).
//! - [`mute`] — forever/until mute entries and the countdown tooltip.
//! - [`group_preview`] — group list previews and the member-count label.

pub mod folders;
pub mod group_preview;
pub mod mute;
pub mod organizer_map;
pub mod organizer_session;

pub use folders::{
    CHAT_LIST_ARCHIVE_FOLDER_ID, CHAT_LIST_FOLDER_ICON_NAMES, CHAT_LIST_FOLDER_LABEL_MAX,
    CHAT_LIST_MAX_FOLDER_ICONS, ChatListCustomEntity, ChatListEntityError, ChatListEntityKind,
    ChatListFlagMap, ChatListFolderDef, ChatListFolderId, ChatListOverlayState,
    add_peer_to_chat_list_entity, can_archive_chat_list_peer, can_create_chat_list_folder,
    chat_list_entity_from_api, chat_list_folder_archive, chat_list_folder_page_ids,
    chat_list_folder_page_index, chat_list_overlay_from_api, count_archived_for_folder_icon,
    count_archived_group_conversations, count_archived_peers, create_chat_list_folder_entity,
    create_chat_list_group_entity, empty_chat_list_overlay_state, entities_to_folder_defs,
    filter_conversations_by_folder, filter_groups_by_folder, is_chat_list_folder_icon_name,
    is_chat_list_overlay_payload, is_conversation_archived, is_peer_archived,
    list_visible_chat_folders, max_custom_chat_list_folders, membership_by_entity_id,
    normalize_chat_list_folder, order_chat_list_folders, parse_chat_list_overlay_state,
    prune_archived_conversations, prune_archived_peers, remove_chat_list_entity,
    set_peer_archived_flag, set_peer_muted_flag,
};
pub use group_preview::{
    GROUP_CHAT_MAX_MEMBERS, GROUP_LIST_PREVIEW_MAX_LEN, GROUP_LIST_UNKNOWN_SENDER_LABEL,
    format_group_list_preview, format_group_members_label,
};
pub use mute::{
    CONVERSATION_MUTE_DEFAULT_DURATION_MS, ConversationMuteEntry, format_conversation_mute_tooltip,
    is_conversation_mute_active,
};
pub use organizer_map::{
    empty_organizer_plaintext, merge_overlay_for_migrate, organizer_plaintext_to_overlay_state,
    overlay_state_to_organizer_plaintext,
};
pub use organizer_session::{
    ChatOrganizerBlob, ChatOrganizerConversationIds, ChatOrganizerCrypto, ChatOrganizerCryptoError,
    ChatOrganizerDecrypted, ChatOrganizerHttp, ChatOrganizerHttpError, ChatOrganizerIdSource,
    ChatOrganizerKeys, ChatOrganizerPersistence, ChatOrganizerSession, ChatOrganizerSessionError,
    ChatOrganizerSnapshot, ChatOrganizerTelemetry, NoChatOrganizerTelemetry,
};
