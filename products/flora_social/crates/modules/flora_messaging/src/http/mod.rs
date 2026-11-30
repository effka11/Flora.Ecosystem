//! HTTP Messaging — unread, conversations, messages, assets, E2E state (Messaging:ServeNative).

mod account_block;
mod assets;
// v1-обработчики этих путей заменяются v2 в `fcs2`-профиле (D15 activation позже);
// сам код остаётся для default-профиля и pre-cutover сборки.
#[cfg_attr(feature = "fcs2", allow(dead_code))]
mod e2e;
#[cfg(feature = "fcs2")]
mod e2e_v2;
mod franking;
mod fscp_epoch_check;
mod legacy;

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use flora_messaging_contracts::{
    AddChatFolderMemberRequest, AddGroupMemberRequest, CreateChatFolderRequest, CreateGroupRequest,
    DeleteConversationOutcome, DeleteMessageOutcome, FscpV2ErrorCode, PatchGroupRequest,
    PostConversationMessageRequest, PostGroupMessageRequest,
};
use flora_users_contracts::AccountSanctionStatus;
use serde::Deserialize;
use uuid::Uuid;

pub(crate) use account_block::ACCOUNT_BLOCKED_MESSAGE;

use crate::application::{
    AssetService, ChatListError, ChatListService, ConversationService, E2eEpochService,
    E2eKeyBackupService, FrankingService, FscpEpochCheckService, GroupSendError, GroupService,
    SendMessageError, signing_unavailable_body,
};

/// JWT user (тот же тип, что внедряет flora-social).
#[derive(Clone, Copy, Debug)]
pub struct CurrentUser(pub Uuid);

/// ~37 MiB — паритет C# RequestSizeLimit (36 MiB video + 1 MiB buffer).
const MESSAGING_BODY_LIMIT: usize = 37 * 1024 * 1024;

#[derive(Clone)]
pub struct MessagingState {
    pub conversations: Arc<ConversationService>,
    pub groups: Arc<GroupService>,
    pub chat_list: Arc<ChatListService>,
    pub assets: Arc<AssetService>,
    pub e2e: Arc<E2eKeyBackupService>,
    pub epochs: Arc<E2eEpochService>,
    pub epoch_check: Arc<FscpEpochCheckService>,
    pub franking: Arc<FrankingService>,
    #[cfg(feature = "fcs2")]
    pub pre_key_lease: Arc<crate::application::fscp_v2::PreKeyLeaseService>,
    #[cfg(feature = "fcs2")]
    pub fscp_v2_backup: Arc<crate::application::fscp_v2::FscpV2BackupService>,
    #[cfg(feature = "fcs2")]
    pub fscp_v2_epochs: Arc<crate::application::fscp_v2::FscpV2EpochService>,
    #[cfg(feature = "fcs2")]
    pub fscp_v2_unlock: Arc<crate::application::fscp_v2::FscpV2UnlockService>,
    #[cfg(feature = "fcs2")]
    pub fscp_v2_devices: Arc<crate::application::fscp_v2::FscpV2DeviceService>,
    #[cfg(feature = "fcs2")]
    pub fscp_v2_d2d: Arc<crate::application::fscp_v2::FscpV2D2dService>,
}

/// Write-gate вешается снаружи `with_state`, чтобы JWT-слой `flora-social`
/// остался ещё выше и `Extension<CurrentUser>` уже лежал в запросе.
pub fn protected_router(
    state: MessagingState,
    account_status: Arc<dyn AccountSanctionStatus>,
) -> Router {
    let router = Router::new()
        .route("/api/messaging/unread-count", get(get_unread_count))
        .route("/api/messaging/conversations", get(get_conversations))
        .route("/api/messaging/groups", get(list_groups).post(create_group))
        .route(
            "/api/messaging/group-archive-flags",
            get(list_group_archive_flags),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}",
            get(get_group).patch(patch_group),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/members",
            get(list_group_members).post(add_group_member),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/members/{user_uuid}",
            delete(remove_group_member),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/leave",
            post(leave_group),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/archive",
            post(archive_group),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/unarchive",
            post(unarchive_group),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/messages",
            get(get_group_messages).post(post_group_message),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/voice-assets",
            post(assets::upload_group_voice),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/image-assets",
            post(assets::upload_group_image),
        )
        .route(
            "/api/messaging/groups/{conversation_uuid}/read",
            post(mark_group_read),
        )
        .route(
            "/api/messaging/push-preview-targets/{recipient_uuid}",
            get(get_push_preview_targets),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}/messages",
            get(get_messages).post(post_message),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}/messages/{message_uuid}",
            delete(delete_message),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}/read",
            post(mark_read),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}/typing",
            post(post_typing),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}",
            delete(delete_conversation),
        )
        .route(
            "/api/messaging/chat-list-overlay",
            get(get_chat_list_overlay),
        )
        .route("/api/messaging/chat-folders", post(create_chat_folder))
        .route(
            "/api/messaging/chat-folders/{folder_id}",
            delete(delete_chat_folder),
        )
        .route(
            "/api/messaging/chat-folders/{folder_id}/members",
            post(add_chat_folder_member),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}/archive",
            post(archive_conversation),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}/unarchive",
            post(unarchive_conversation),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}/mute",
            post(mute_conversation),
        )
        .route(
            "/api/messaging/conversations/{conversation_uuid}/unmute",
            post(unmute_conversation),
        )
        .route("/api/messaging/image-assets", post(assets::upload_image))
        .route(
            "/api/messaging/image-assets/{asset_uuid}",
            get(assets::get_image),
        )
        .route("/api/messaging/voice-assets", post(assets::upload_voice))
        .route(
            "/api/messaging/voice-assets/{asset_uuid}",
            get(assets::get_voice),
        )
        .route("/api/messaging/video-assets", post(assets::upload_video))
        .route(
            "/api/messaging/video-assets/{asset_uuid}",
            get(assets::get_video),
        )
        .route("/api/messaging/e2e/state", get(e2e::get_e2e_state))
        .route(
            "/api/messaging/e2e/recovery-backups",
            get(e2e::get_recovery_backups),
        )
        .route("/api/messaging/e2e/lock", post(e2e::lock_e2e))
        // FSCP epoch check: shell-internal + native public; один сервис и один handler.
        .route(
            "/_internal/fscp/epoch-check",
            post(fscp_epoch_check::post_epoch_check),
        )
        .route(
            "/fscp/epoch-check",
            post(fscp_epoch_check::post_epoch_check),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/pending",
            post(e2e::add_pending_device),
        )
        // Errata-7: legacy registration migration; static segment wins over the DELETE
        // `/devices/{device_uuid}` route and is only mounted for POST.
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/migrate-legacy",
            post(e2e::migrate_legacy_device),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices",
            get(e2e::get_devices),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}",
            delete(e2e::revoke_device),
        )
        // POST-алиас revoke — паритет с таблицей Devices в e2e_security.md.
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/revoke",
            post(e2e::revoke_device),
        )
        // FCS-2 pre-key lease: `GET .../devices/{deviceId}/pre-key` монтируется
        // ниже только в `fcs2`-профиле (§3.3/D63).
        // Legacy auth-prefixed public key (ImportedSocialController / FSCP bootstrap).
        .route(
            "/api/auth/me/e2e-public-key",
            put(e2e::set_my_e2e_public_key).post(e2e::set_my_e2e_public_key),
        )
        .route(
            "/api/auth/users/{user_uuid}/e2e-public-key",
            get(e2e::get_user_e2e_public_key),
        )
        // Legacy auth-prefixed conversations/messages (ImportedSocialController; Web social_api.ts).
        .route("/api/auth/conversations", get(legacy::get_conversations))
        .route(
            "/api/auth/conversations/with/{other_user_uuid}",
            get(legacy::get_messages_with).delete(legacy::delete_conversation),
        )
        .route(
            "/api/auth/conversations/with/{other_user_uuid}/read",
            patch(legacy::mark_read),
        )
        .route("/api/auth/messages", post(legacy::send_message))
        .route(
            "/api/auth/messages/voice-assets",
            post(assets::upload_voice),
        )
        .route(
            "/api/auth/messages/voice-assets/{asset_uuid}",
            get(assets::get_voice),
        )
        .route(
            "/api/auth/messages/image-assets",
            post(assets::upload_image),
        )
        .route(
            "/api/auth/messages/image-assets/{asset_uuid}",
            get(assets::get_image),
        )
        .route(
            "/api/auth/messages/{message_uuid}",
            delete(legacy::delete_message),
        )
        .route(
            "/api/messaging/franking/server-key",
            get(franking::server_key),
        )
        .route(
            "/api/messaging/franking/reports",
            post(franking::create_report),
        )
        .route(
            "/api/messaging/franking/reports/{report_uuid}",
            get(franking::get_report),
        )
        .route(
            "/api/messaging/franking/reports/{report_uuid}/wraps",
            post(franking::add_wraps),
        )
        .route("/api/messaging/franking/queue", get(franking::queue))
        .route(
            "/api/messaging/franking/reports/{report_uuid}/claim",
            post(franking::claim),
        )
        .route(
            "/api/messaging/franking/reports/{report_uuid}/release",
            post(franking::release),
        )
        .route(
            "/api/messaging/franking/reports/{report_uuid}/disclosure",
            get(franking::disclosure),
        )
        .route(
            "/api/messaging/franking/reports/{report_uuid}/forward",
            post(franking::forward),
        )
        .route(
            "/api/messaging/franking/reports/{report_uuid}/resolve",
            post(franking::resolve),
        )
        .route(
            "/api/messaging/franking/reports/{report_uuid}/audit",
            get(franking::audit),
        );
    #[cfg(not(feature = "fcs2"))]
    let router = router
        .route(
            "/api/messaging/e2e/key-backup",
            get(e2e::get_key_backup)
                .put(e2e::put_key_backup)
                .post(e2e::put_key_backup),
        )
        .route(
            "/api/messaging/e2e/recovery-backup/{recovery_key_id}",
            get(e2e::get_recovery_backup),
        )
        .route(
            "/api/messaging/e2e/recovery-backup",
            put(e2e::put_recovery_backup),
        )
        .route("/api/messaging/e2e/epochs", post(e2e::create_epoch))
        .route(
            "/api/messaging/e2e/unlock-complete/challenge",
            post(e2e::request_unlock_challenge),
        )
        .route(
            "/api/messaging/e2e/unlock-complete",
            post(e2e::unlock_complete),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/approve",
            post(e2e::approve_device),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/recover-key",
            post(e2e::post_device_recovery_envelope).get(e2e::get_device_recovery_envelope),
        );
    #[cfg(feature = "fcs2")]
    let router = router
        .route(
            "/api/messaging/e2e/key-backup",
            get(e2e_v2::get_key_backup)
                .put(e2e_v2::put_key_backup)
                .post(e2e_v2::put_key_backup),
        )
        .route(
            "/api/messaging/e2e/recovery-backup/{recovery_key_id}",
            get(e2e_v2::get_recovery_backup),
        )
        .route(
            "/api/messaging/e2e/recovery-backup",
            put(e2e_v2::put_recovery_backup),
        )
        .route("/api/messaging/e2e/epochs", post(e2e_v2::create_epoch))
        .route(
            "/api/messaging/e2e/unlock-complete/challenge",
            post(e2e::request_unlock_challenge),
        )
        .route(
            "/api/messaging/e2e/unlock-complete",
            post(e2e_v2::unlock_complete),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/approve",
            post(e2e_v2::approve_device),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/recover-key",
            post(e2e_v2::post_recovery_envelope).get(e2e_v2::get_recovery_envelope),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/bundle",
            put(e2e_v2::put_device_bundle),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/pre-key",
            get(e2e_v2::get_pre_key_lease),
        )
        // G1: pending-target D2D read of the durable approve record (owner-scoped).
        .route(
            "/api/messaging/devices/{device_id}/approve",
            get(e2e_v2::get_device_approval),
        )
        // §11 media v2 upload: exists only in the `fcs2` profile; the v1
        // per-kind upload routes above stay untouched (D15 activation later).
        .route("/api/messaging/media-assets", post(assets::upload_media_v2));
    let router = router
        .layer(DefaultBodyLimit::max(MESSAGING_BODY_LIMIT))
        .with_state(state);
    account_block::write_gate(router, account_status)
}

#[derive(Debug, Deserialize)]
struct ConversationsQuery {
    cursor: Option<String>,
    #[serde(default = "default_take")]
    take: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessagesQuery {
    cursor: Option<String>,
    #[serde(default = "default_messages_take")]
    take: i32,
    #[serde(alias = "other_user_uuid")]
    other_user_uuid: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConversationPeerQuery {
    #[serde(alias = "other_user_uuid")]
    other_user_uuid: Option<Uuid>,
}

fn default_take() -> i32 {
    20
}

fn default_messages_take() -> i32 {
    50
}

async fn get_unread_count(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    let dm = match state.conversations.total_unread_count(user.0).await {
        Ok(count) => count,
        Err(e) => return internal(e),
    };
    let group = match state.groups.group_unread_count(user.0).await {
        Ok(count) => count,
        Err(e) => return internal(e),
    };
    Json(serde_json::json!({ "unreadCount": dm + group })).into_response()
}

async fn create_group(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<CreateGroupRequest>,
) -> Response {
    match state.groups.create_group(user.0, body).await {
        Ok(detail) => (StatusCode::CREATED, Json(detail)).into_response(),
        Err(e) => map_send_err(e),
    }
}

async fn list_groups(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    match state.groups.list_groups(user.0).await {
        Ok(page) => Json(page).into_response(),
        Err(e) => internal(e),
    }
}

async fn get_group(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
) -> Response {
    match state.groups.group_detail(user.0, conversation_uuid).await {
        Ok(Some(detail)) => Json(detail).into_response(),
        Ok(None) => not_found_conversation(),
        Err(e) => map_send_err(e),
    }
}

async fn patch_group(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Json(body): Json<PatchGroupRequest>,
) -> Response {
    match state
        .groups
        .patch_title(user.0, conversation_uuid, body)
        .await
    {
        Ok(Some(detail)) => Json(detail).into_response(),
        Ok(None) => not_found_conversation(),
        Err(e) => map_send_err(e),
    }
}

async fn list_group_members(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
) -> Response {
    match state.groups.group_detail(user.0, conversation_uuid).await {
        Ok(Some(detail)) => Json(detail.members).into_response(),
        Ok(None) => not_found_conversation(),
        Err(e) => map_send_err(e),
    }
}

async fn add_group_member(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Json(body): Json<AddGroupMemberRequest>,
) -> Response {
    match state
        .groups
        .add_member(user.0, conversation_uuid, body)
        .await
    {
        Ok(Some(detail)) => Json(detail).into_response(),
        Ok(None) => not_found_conversation(),
        Err(e) => map_send_err(e),
    }
}

async fn remove_group_member(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((conversation_uuid, user_uuid)): Path<(Uuid, Uuid)>,
) -> Response {
    match state
        .groups
        .remove_member(user.0, conversation_uuid, user_uuid)
        .await
    {
        Ok(Some(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(None) => not_found_conversation(),
        Err(e) => map_send_err(e),
    }
}

async fn leave_group(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
) -> Response {
    match state.groups.leave(user.0, conversation_uuid).await {
        Ok(Some(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(None) => not_found_conversation(),
        Err(e) => map_send_err(e),
    }
}

async fn list_group_archive_flags(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    match state.groups.list_archived_group_uuids(user.0).await {
        Ok(uuids) => Json(serde_json::json!({
            "archivedConversationUuids": uuids,
        }))
        .into_response(),
        Err(e) => internal(e),
    }
}

async fn archive_group(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
) -> Response {
    match state
        .groups
        .set_group_archived(user.0, conversation_uuid, true)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => map_send_err(e),
    }
}

async fn unarchive_group(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
) -> Response {
    match state
        .groups
        .set_group_archived(user.0, conversation_uuid, false)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => map_send_err(e),
    }
}

async fn get_group_messages(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<MessagesQuery>,
) -> Response {
    match state
        .groups
        .messages_page(user.0, conversation_uuid, q.cursor.as_deref(), q.take)
        .await
    {
        Ok(Some(page)) => Json(page).into_response(),
        Ok(None) => not_found_conversation(),
        Err(e) => map_send_err(e),
    }
}

async fn post_group_message(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Json(body): Json<PostGroupMessageRequest>,
) -> Response {
    match state
        .groups
        .send_message(user.0, conversation_uuid, body)
        .await
    {
        Ok(result) => Json(result).into_response(),
        Err(GroupSendError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(GroupSendError::Forbidden(msg)) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(GroupSendError::NotFound) => not_found_conversation(),
        Err(GroupSendError::Conflict) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Сообщение с таким messageUuid уже существует с другим содержимым."
            })),
        )
            .into_response(),
    }
}

async fn mark_group_read(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
) -> Response {
    match state.groups.mark_read(user.0, conversation_uuid).await {
        Ok(Some(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(None) => not_found_conversation(),
        Err(e) => map_send_err(e),
    }
}

fn not_found_conversation() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "error": "Разговор не найден." })),
    )
        .into_response()
}

pub(crate) fn map_send_err(e: SendMessageError) -> Response {
    match e {
        SendMessageError::BadRequest(msg) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        SendMessageError::NotFound(msg) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        SendMessageError::Forbidden(msg) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        SendMessageError::SigningUnavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(signing_unavailable_body()),
        )
            .into_response(),
        SendMessageError::Rejected {
            status,
            code,
            error,
        } => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            Json(serde_json::json!({ "code": code, "error": error })),
        )
            .into_response(),
        SendMessageError::Internal(msg) => internal(msg),
        SendMessageError::V2MediaNotSupported => {
            let code = FscpV2ErrorCode::WireMalformedEnvelope;
            (
                StatusCode::from_u16(code.http_status()).unwrap_or(StatusCode::BAD_REQUEST),
                Json(serde_json::json!({
                    "code": code.as_str(),
                    "error": "FCS-2 media (§11) ещё не подключён: v1 asset arrays для v2 wire не принимаются."
                })),
            )
                .into_response()
        }
    }
}

async fn get_conversations(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Query(q): Query<ConversationsQuery>,
) -> Response {
    match state
        .conversations
        .conversations_page(user.0, q.cursor.as_deref(), q.take)
        .await
    {
        Ok(page) => Json(page).into_response(),
        Err(e) => internal(e),
    }
}

async fn get_messages(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<MessagesQuery>,
) -> Response {
    match state
        .conversations
        .messages_page(
            user.0,
            conversation_uuid,
            q.other_user_uuid,
            q.cursor.as_deref(),
            q.take,
        )
        .await
    {
        Ok(Some(page)) => Json(page).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Разговор не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn get_push_preview_targets(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(recipient_uuid): Path<Uuid>,
) -> Response {
    match state
        .conversations
        .push_preview_targets(user.0, recipient_uuid)
        .await
    {
        Ok(targets) => Json(targets).into_response(),
        Err(SendMessageError::Forbidden(msg)) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(SendMessageError::NotFound(msg)) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(SendMessageError::BadRequest(msg)) => internal(msg),
        Err(e) => map_send_err(e),
    }
}

async fn post_message(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Json(body): Json<PostConversationMessageRequest>,
) -> Response {
    match state
        .conversations
        .send_message(user.0, conversation_uuid, body)
        .await
    {
        Ok(result) => Json(result).into_response(),
        Err(SendMessageError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(SendMessageError::NotFound(msg)) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(SendMessageError::Forbidden(msg)) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(e) => map_send_err(e),
    }
}

async fn mark_read(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<ConversationPeerQuery>,
) -> Response {
    match state
        .conversations
        .mark_read(user.0, conversation_uuid, q.other_user_uuid)
        .await
    {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Разговор не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TypingBody {
    is_typing: bool,
}

async fn post_typing(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<ConversationPeerQuery>,
    Json(body): Json<TypingBody>,
) -> Response {
    match state
        .conversations
        .set_typing(user.0, conversation_uuid, q.other_user_uuid, body.is_typing)
        .await
    {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Разговор не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn delete_conversation(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<ConversationPeerQuery>,
) -> Response {
    match state
        .conversations
        .delete_conversation(user.0, conversation_uuid, q.other_user_uuid)
        .await
    {
        Ok(DeleteConversationOutcome::Success) => StatusCode::NO_CONTENT.into_response(),
        Ok(DeleteConversationOutcome::NotFound) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Разговор не найден." })),
        )
            .into_response(),
        Ok(DeleteConversationOutcome::Conflict) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Диалог сейчас нельзя удалить."
            })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn delete_message(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((conversation_uuid, message_uuid)): Path<(Uuid, Uuid)>,
) -> Response {
    match state
        .conversations
        .delete_message(user.0, conversation_uuid, message_uuid)
        .await
    {
        Ok(DeleteMessageOutcome::Success) => {
            Json(serde_json::json!({ "message": "Сообщение удалено." })).into_response()
        }
        Ok(DeleteMessageOutcome::NotFound) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Сообщение не найдено." })),
        )
            .into_response(),
        Ok(DeleteMessageOutcome::Forbidden) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Можно удалить только своё сообщение." })),
        )
            .into_response(),
        Ok(DeleteMessageOutcome::Conflict) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Сообщение сейчас нельзя удалить."
            })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn get_chat_list_overlay(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    match state.chat_list.overlay(user.0).await {
        Ok(dto) => Json(dto).into_response(),
        Err(e) => chat_list_err(e),
    }
}

async fn create_chat_folder(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<CreateChatFolderRequest>,
) -> Response {
    match state.chat_list.create_folder(user.0, body).await {
        Ok(dto) => (StatusCode::CREATED, Json(dto)).into_response(),
        Err(e) => chat_list_err(e),
    }
}

async fn delete_chat_folder(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(folder_id): Path<Uuid>,
) -> Response {
    match state.chat_list.delete_folder(user.0, folder_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => chat_list_err(e),
    }
}

async fn add_chat_folder_member(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(folder_id): Path<Uuid>,
    Json(body): Json<AddChatFolderMemberRequest>,
) -> Response {
    match state
        .chat_list
        .add_folder_member(user.0, folder_id, body)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => chat_list_err(e),
    }
}

async fn archive_conversation(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<ConversationPeerQuery>,
) -> Response {
    set_conversation_flag(
        &state,
        user.0,
        conversation_uuid,
        q.other_user_uuid,
        Some(true),
        None,
    )
    .await
}

async fn unarchive_conversation(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<ConversationPeerQuery>,
) -> Response {
    set_conversation_flag(
        &state,
        user.0,
        conversation_uuid,
        q.other_user_uuid,
        Some(false),
        None,
    )
    .await
}

async fn mute_conversation(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<ConversationPeerQuery>,
) -> Response {
    set_conversation_flag(
        &state,
        user.0,
        conversation_uuid,
        q.other_user_uuid,
        None,
        Some(true),
    )
    .await
}

async fn unmute_conversation(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    Query(q): Query<ConversationPeerQuery>,
) -> Response {
    set_conversation_flag(
        &state,
        user.0,
        conversation_uuid,
        q.other_user_uuid,
        None,
        Some(false),
    )
    .await
}

async fn set_conversation_flag(
    state: &MessagingState,
    owner: Uuid,
    conversation_uuid: Uuid,
    other_user_uuid: Option<Uuid>,
    archived: Option<bool>,
    muted: Option<bool>,
) -> Response {
    let Some(other) = other_user_uuid.filter(|u| !u.is_nil()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Укажите otherUserUuid." })),
        )
            .into_response();
    };
    let result = match (archived, muted) {
        (Some(a), None) => {
            state
                .chat_list
                .set_archived(owner, conversation_uuid, other, a)
                .await
        }
        (None, Some(m)) => {
            state
                .chat_list
                .set_muted(owner, conversation_uuid, other, m)
                .await
        }
        _ => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response();
        }
    };
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => chat_list_err(e),
    }
}

fn chat_list_err(e: ChatListError) -> Response {
    match e {
        ChatListError::BadRequest(msg) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        ChatListError::NotFound(msg) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        ChatListError::Internal(msg) => internal(msg),
    }
}

pub(crate) fn internal(e: String) -> Response {
    tracing::error!(error = %e, "messaging http failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
    )
        .into_response()
}

#[cfg(test)]
mod route_tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Method, Request, StatusCode};
    use flora_auth_contracts::AccountDirectory;
    use flora_messaging_contracts::{
        NoopMessageReadNotifier, NoopMessageSentNotifier, NoopMessageTypingNotifier,
        NoopPushPreviewTargetProvider,
    };
    use flora_users_contracts::{
        AccountSanctionStatus, AccountSanctions, FeedAuthorProfiles, MessagesAccess,
        OnlineStatusAccess, UserPresence,
    };
    use tower::util::ServiceExt;
    use uuid::Uuid;

    use super::{MessagingState, protected_router};
    use crate::application::test_ports::{
        RecordingSanctions, StubAccounts, StubMessagesAccess, StubOnlineStatus, StubPresence,
        StubProfiles, StubSanctionStatus, lazy_pool,
    };
    use crate::application::{
        AssetService, ChatListService, ConversationService, E2eEpochService, E2eKeyBackupService,
        FrankingService, FscpEpochCheckService, GroupService,
    };
    use crate::infrastructure::{
        ChatListRepo, E2eProofTokens, FrankingRepo, GroupRepo, MessagingRepo,
    };

    fn test_state() -> MessagingState {
        let pool = lazy_pool();
        let accounts: Arc<dyn AccountDirectory> = Arc::new(StubAccounts);
        let profiles: Arc<dyn FeedAuthorProfiles> = Arc::new(StubProfiles);
        let presence: Arc<dyn UserPresence> = Arc::new(StubPresence);
        let online: Arc<dyn OnlineStatusAccess> = Arc::new(StubOnlineStatus);
        let messages_access: Arc<dyn MessagesAccess> = Arc::new(StubMessagesAccess(true));
        let sanctions: Arc<dyn AccountSanctions> = Arc::new(RecordingSanctions::default());
        let tokens = Arc::new(E2eProofTokens::new(None));

        let repo = Arc::new(MessagingRepo::new(pool.clone()));
        let franking = Arc::new(FrankingService::new(
            Arc::new(FrankingRepo::new(pool.clone())),
            None,
            accounts.clone(),
            sanctions,
        ));
        let conversations = Arc::new(ConversationService::new(
            repo.clone(),
            accounts.clone(),
            profiles.clone(),
            presence,
            online,
            messages_access.clone(),
            Arc::new(NoopMessageSentNotifier),
            Arc::new(NoopMessageTypingNotifier),
            Arc::new(NoopMessageReadNotifier),
            Arc::new(NoopPushPreviewTargetProvider),
            franking.clone(),
        ));
        let e2e = Arc::new(E2eKeyBackupService::new(pool.clone(), tokens.clone()));
        let groups = Arc::new(GroupService::new(
            Arc::new(GroupRepo::new(pool.clone())),
            repo,
            accounts.clone(),
            profiles,
            messages_access.clone(),
            e2e.clone(),
            Arc::new(NoopMessageSentNotifier),
        ));
        let chat_list = Arc::new(ChatListService::new(Arc::new(ChatListRepo::new(
            pool.clone(),
        ))));
        let assets = Arc::new(AssetService::new(pool.clone(), accounts, messages_access));
        let epochs = Arc::new(E2eEpochService::new(pool.clone(), tokens.clone()));
        #[cfg(feature = "fcs2")]
        let fscp_v2_store: Arc<dyn crate::application::fscp_v2::types::FscpV2Store> =
            Arc::new(crate::infrastructure::FscpV2PgStore::new(pool.clone()));
        #[cfg(feature = "fcs2")]
        let pre_key_lease = Arc::new(crate::application::fscp_v2::PreKeyLeaseService::new(
            fscp_v2_store.clone(),
        ));
        let epoch_check = Arc::new(FscpEpochCheckService::new(pool));

        MessagingState {
            conversations,
            groups,
            chat_list,
            assets,
            e2e,
            epochs,
            epoch_check,
            franking,
            #[cfg(feature = "fcs2")]
            pre_key_lease,
            #[cfg(feature = "fcs2")]
            fscp_v2_backup: Arc::new(crate::application::fscp_v2::FscpV2BackupService::new(
                fscp_v2_store.clone(),
                tokens.clone(),
            )),
            #[cfg(feature = "fcs2")]
            fscp_v2_epochs: Arc::new(crate::application::fscp_v2::FscpV2EpochService::new(
                fscp_v2_store.clone(),
                Arc::new(crate::application::fscp_v2::StepUpGate::new(None)),
                Arc::new(crate::application::fscp_v2::RecoverySessionGate::new(None)),
            )),
            #[cfg(feature = "fcs2")]
            fscp_v2_unlock: Arc::new(crate::application::fscp_v2::FscpV2UnlockService::new(
                fscp_v2_store.clone(),
                tokens,
            )),
            #[cfg(feature = "fcs2")]
            fscp_v2_devices: Arc::new(crate::application::fscp_v2::FscpV2DeviceService::new(
                fscp_v2_store.clone(),
                Arc::new(crate::infrastructure::E2eProofTokens::disabled()),
            )),
            #[cfg(feature = "fcs2")]
            fscp_v2_d2d: Arc::new(crate::application::fscp_v2::FscpV2D2dService::new(
                fscp_v2_store,
            )),
        }
    }

    async fn send(router: &axum::Router, method: Method, path: &str) -> StatusCode {
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"lastEpoch":1,"lastSequence":1}"#))
                    .expect("request"),
            )
            .await
            .expect("response")
            .status()
    }

    /// P2-S1b: оба epoch-check пути живут в module-роутере и вызывают один handler.
    /// Bearer/JWT — слой `flora-social`; здесь проверяется только проводка маршрутов.
    #[tokio::test]
    async fn epoch_check_routes_are_wired_on_both_paths() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);

        for path in ["/_internal/fscp/epoch-check", "/fscp/epoch-check"] {
            assert_eq!(
                send(&router, Method::GET, path).await,
                StatusCode::METHOD_NOT_ALLOWED,
                "GET {path}: маршрут зарегистрирован только под POST"
            );
            // Без `CurrentUser` handler не может пройти extractor — 404 исключён.
            assert_eq!(
                send(&router, Method::POST, path).await,
                StatusCode::INTERNAL_SERVER_ERROR,
                "POST {path}: handler достигнут"
            );
        }
    }

    /// G1: `GET .../devices/{deviceId}/approve` is mounted only in the `fcs2` profile.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn approval_read_route_is_wired_in_the_fcs2_profile() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/devices/00000000-0000-4000-8000-0000000000d2/approve";

        // Without `CurrentUser` the handler cannot pass the extractor, so 404 is excluded.
        assert_eq!(
            send(&router, Method::GET, path).await,
            StatusCode::INTERNAL_SERVER_ERROR,
            "GET {path}: handler reached"
        );
        assert_eq!(
            send(&router, Method::POST, path).await,
            StatusCode::METHOD_NOT_ALLOWED,
            "POST {path}: the route is registered for GET only"
        );
    }

    /// C3 (D46): a v1 field set on the v2 `POST .../epochs` route is rejected by
    /// the JSON extractor as `400` before any account/DB access.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn create_epoch_route_rejects_v1_fields_with_400() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);

        let mut request = rotation_golden_request();
        request["newDeviceSigningPublicKeyBase64Url"] = serde_json::json!("v1-signing-key");
        request["newDeviceAgreementPublicKeyBase64Url"] = serde_json::json!("v1-agreement-key");
        let body = serde_json::to_vec(&request).expect("body");

        let response = router
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/messaging/e2e/epochs")
                    .header("content-type", "application/json")
                    .extension(super::CurrentUser(Uuid::now_v7()))
                    .body(Body::from(body))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    /// The vector's exact v2 field set deserializes (the same body the golden
    /// test posts at the application layer), so the 400 above is caused by the
    /// v1 fields alone.
    #[cfg(feature = "fcs2")]
    #[test]
    fn rotation_golden_request_is_a_valid_v2_body() {
        let request = rotation_golden_request();
        serde_json::from_value::<flora_messaging_contracts::CreateEpochV2RequestDto>(request)
            .expect("golden request is the v2 field set");
    }

    #[cfg(feature = "fcs2")]
    fn rotation_golden_request() -> serde_json::Value {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../../tools/fscp_harness/goldens/normal_epoch_rotation_v2.json");
        let raw =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let golden: serde_json::Value = serde_json::from_str(&raw).expect("rotation golden");
        golden["request"]["object"].clone()
    }

    /// C1: §16-коды v2 send не теряются на HTTP-маппинге.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn rejected_send_errors_carry_section16_codes_and_statuses() {
        use crate::application::SendMessageError;

        for (error, status, code) in [
            (
                SendMessageError::Rejected {
                    status: 409,
                    code: "messaging.e2e.wire.message_uuid_conflict",
                    error: "conflict".into(),
                },
                StatusCode::CONFLICT,
                "messaging.e2e.wire.message_uuid_conflict",
            ),
            (
                SendMessageError::Rejected {
                    status: 400,
                    code: "messaging.e2e.wire.envelope_too_large",
                    error: "too large".into(),
                },
                StatusCode::BAD_REQUEST,
                "messaging.e2e.wire.envelope_too_large",
            ),
            (
                SendMessageError::Rejected {
                    status: 400,
                    code: "messaging.e2e.wire.unsupported_suite",
                    error: "only fscp2 is accepted".into(),
                },
                StatusCode::BAD_REQUEST,
                "messaging.e2e.wire.unsupported_suite",
            ),
            (
                SendMessageError::V2MediaNotSupported,
                StatusCode::BAD_REQUEST,
                "messaging.e2e.wire.malformed_envelope",
            ),
        ] {
            let response = super::map_send_err(error);
            assert_eq!(response.status(), status);
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("body");
            let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
            assert_eq!(json["code"], code);
            assert!(json["error"].is_string());
        }
    }
    // ── FCS2-4a media v2 route (`fcs2` only) ─────────────────────────────────

    #[cfg(feature = "fcs2")]
    fn multipart_body(fields: &[(&str, &str)], file: &[u8]) -> (String, Vec<u8>) {
        const BOUNDARY: &str = "fcs2-media-test-boundary";
        let mut body = Vec::new();
        for (name, value) in fields {
            let part = format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            );
            body.extend_from_slice(part.as_bytes());
        }
        let file_header = format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"blob\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        );
        body.extend_from_slice(file_header.as_bytes());
        body.extend_from_slice(file);
        body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
        (format!("multipart/form-data; boundary={BOUNDARY}"), body)
    }

    #[cfg(feature = "fcs2")]
    async fn media_v2_status(router_items: &[(String, String)], file: &[u8]) -> StatusCode {
        use super::CurrentUser;

        let router = protected_router(test_state(), Arc::new(StubSanctionStatus));
        let fields: Vec<(&str, &str)> = router_items
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let (content_type, body) = multipart_body(&fields, file);
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/api/messaging/media-assets")
            .header("content-type", content_type)
            .body(Body::from(body))
            .expect("request");
        request
            .extensions_mut()
            .insert(CurrentUser(Uuid::from_u128(0x0f1ce)));
        router.oneshot(request).await.expect("response").status()
    }

    /// §11: a `chunkSize` other than 65536 is rejected before any storage call,
    /// so the check is reachable without a database.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn media_v2_upload_rejects_bad_chunk_size_before_storage() {
        let to_user = Uuid::from_u128(0xbeef).to_string();
        for chunk_size in ["0", "65535", "65537"] {
            let encryption = format!(
                r#"{{"version":2,"algorithm":"xchacha20-poly1305-stream","chunkSize":{chunk_size},"size":10}}"#
            );
            let status = media_v2_status(
                &[
                    ("kind".to_string(), "image".to_string()),
                    ("toUserUuid".to_string(), to_user.clone()),
                    ("encryption".to_string(), encryption),
                ],
                &[0_u8; 51],
            )
            .await;
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "chunkSize {chunk_size} must be rejected"
            );
        }
    }

    /// §11 stream-length mismatch and over-cap are the existing asset-limit
    /// errors, before any storage call.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn media_v2_upload_rejects_stream_length_mismatch_and_over_cap() {
        let to_user = Uuid::from_u128(0xbeef).to_string();
        let valid =
            r#"{"version":2,"algorithm":"xchacha20-poly1305-stream","chunkSize":65536,"size":10}"#;
        let status = media_v2_status(
            &[
                ("kind".to_string(), "image".to_string()),
                ("toUserUuid".to_string(), to_user.clone()),
                ("encryption".to_string(), valid.to_string()),
            ],
            &[0_u8; 50],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "length mismatch");

        let over_cap = r#"{"version":2,"algorithm":"xchacha20-poly1305-stream","chunkSize":65536,"size":5241497}"#;
        let status = media_v2_status(
            &[
                ("kind".to_string(), "image".to_string()),
                ("toUserUuid".to_string(), to_user),
                ("encryption".to_string(), over_cap.to_string()),
            ],
            &vec![0_u8; 5_241_549],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "over cap");
    }

    /// A fully valid framing passes validation and only fails at storage, which
    /// proves the route reached the service with a lazy (unconnected) pool.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn media_v2_upload_reaches_storage_after_valid_framing() {
        let to_user = Uuid::from_u128(0xbeef).to_string();
        let encryption =
            r#"{"version":2,"algorithm":"xchacha20-poly1305-stream","chunkSize":65536,"size":10}"#;
        let status = media_v2_status(
            &[
                ("kind".to_string(), "image".to_string()),
                ("toUserUuid".to_string(), to_user),
                ("encryption".to_string(), encryption.to_string()),
            ],
            &[0_u8; 51],
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// Default profile (no `fcs2`): the v2 media route does not exist.
    #[cfg(not(feature = "fcs2"))]
    #[tokio::test]
    async fn media_v2_upload_route_is_absent_without_fcs2() {
        use super::CurrentUser;

        let router = protected_router(test_state(), Arc::new(StubSanctionStatus));
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/api/messaging/media-assets")
            .header("content-type", "multipart/form-data; boundary=x")
            .body(Body::from("--x--\r\n"))
            .expect("request");
        request
            .extensions_mut()
            .insert(CurrentUser(Uuid::from_u128(0x0f1ce)));
        assert_eq!(
            router.oneshot(request).await.expect("response").status(),
            StatusCode::NOT_FOUND
        );
    }
}
