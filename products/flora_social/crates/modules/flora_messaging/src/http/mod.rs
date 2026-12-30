//! HTTP Messaging — unread, conversations, messages, assets, E2E state (Messaging:ServeNative).

mod account_block;
mod assets;
#[cfg(feature = "fcs2")]
mod device_proof;
// v1-обработчики этих путей заменяются v2 в `fcs2`-профиле (D15 activation позже);
// сам код остаётся для default-профиля и pre-cutover сборки.
#[cfg_attr(feature = "fcs2", allow(dead_code))]
mod e2e;
#[cfg(feature = "fcs2")]
mod e2e_v2;
mod franking;
mod fscp_epoch_check;
mod legacy;
pub mod rate_limit;

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Extension, Path, Query, State};
use axum::http::{Method, Request, StatusCode};
use axum::middleware::Next;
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
use crate::http::rate_limit::{FixedWindowLimiter, client_ip_key};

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
    pub upload_limiter: Arc<FixedWindowLimiter>,
    /// Bounds authenticated messaging mutations per client IP+user.
    pub write_limiter: Arc<FixedWindowLimiter>,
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
    #[cfg(feature = "fcs2")]
    pub fscp_v2_proof: Arc<crate::application::fscp_v2::FscpV2DeviceProofService>,
}

/// Per-IP+user ceil for messaging mutations: GET/HEAD/OPTIONS pass,
/// authenticated non-GET requests share a 120/min fixed window.
async fn limit_messaging_writes(
    State(limiter): State<Arc<FixedWindowLimiter>>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let method = request.method();
    if *method == Method::GET || *method == Method::HEAD || *method == Method::OPTIONS {
        return next.run(request).await;
    }
    let Some(user_uuid) = request.extensions().get::<CurrentUser>().map(|user| user.0) else {
        return next.run(request).await;
    };
    let ip = client_ip_key(request.headers());
    if !limiter.check_and_increment(&format!("write:{ip}:{user_uuid}")) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(axum::http::header::RETRY_AFTER, "60")],
            Json(serde_json::json!({ "error": "Слишком много запросов. Попробуйте позже." })),
        )
            .into_response();
    }
    next.run(request).await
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
            "/api/messaging/e2e/history-backup",
            get(e2e_v2::get_history_backup)
                .put(e2e_v2::put_history_backup)
                .post(e2e_v2::put_history_backup),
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
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/auto-approve-consent",
            post(e2e_v2::register_auto_approve_consent),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/recover-key",
            post(e2e_v2::post_recovery_envelope).get(e2e_v2::get_recovery_envelope),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/bundle",
            put(e2e_v2::put_device_bundle),
        )
        // D2D source flow: owner-scoped read of one device bundle plus status,
        // merged with the legacy DELETE route on the same path.
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}",
            get(e2e_v2::get_device_bundle),
        )
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/pre-key",
            get(e2e_v2::get_pre_key_lease).post(e2e_v2::get_pre_key_lease),
        )
        // FCS2-5a: recipient device list for building `recipients[]` on send.
        .route(
            "/api/messaging/e2e/users/{user_uuid}/devices",
            get(e2e_v2::get_user_devices_v2),
        )
        // Published active bundle of one device for the signed-pre-key fallback
        // when the pre-key lease is denied (OPK pool exhausted / rate limit).
        .route(
            "/api/messaging/e2e/users/{user_uuid}/devices/{device_uuid}/bundle",
            get(e2e_v2::get_published_device_bundle),
        )
        // Wave 193d: owner-scoped pending devices of the caller's account in
        // one epoch for the D2D source flow (distinct from POST `.../devices/pending`).
        .route(
            "/api/messaging/e2e/epochs/{key_epoch_id}/pending-devices",
            get(e2e_v2::list_pending_devices),
        )
        // G1: pending-target D2D read of the durable approve record (owner-scoped).
        .route(
            "/api/messaging/devices/{device_id}/approve",
            get(e2e_v2::get_device_approval),
        )
        // §11 media v2 upload: exists only in the `fcs2` profile; the v1
        // per-kind upload routes above stay untouched (D15 activation later).
        .route("/api/messaging/media-assets", post(assets::upload_media_v2));
    #[cfg(feature = "fcs2")]
    let proof_service = state.fscp_v2_proof.clone();
    let router = router
        .layer(DefaultBodyLimit::max(MESSAGING_BODY_LIMIT))
        .layer(axum::middleware::from_fn_with_state(
            state.write_limiter.clone(),
            limit_messaging_writes,
        ))
        .with_state(state);
    #[cfg(feature = "fcs2")]
    let router = device_proof::gate(router, proof_service);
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
        state_with(lazy_pool(), None, None)
    }

    /// Same state over `pool`; the optional Auth gates back the FCS-2 `POST epochs`
    /// step-up/recovery paths and stay inert in the default profile.
    #[cfg_attr(
        not(feature = "fcs2"),
        allow(
            unused_variables,
            reason = "the gates are consumed only by the fcs2 `POST epochs` paths"
        )
    )]
    fn state_with(
        pool: sqlx::PgPool,
        step_up: Option<Arc<dyn flora_auth_contracts::StepUpTokenVerifier>>,
        recovery: Option<Arc<dyn flora_auth_contracts::AccountRecoverySessionVerifier>>,
    ) -> MessagingState {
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
        let assets = Arc::new(AssetService::new(
            pool.clone(),
            accounts,
            messages_access.clone(),
        ));
        let epochs = Arc::new(E2eEpochService::new(pool.clone(), tokens.clone()));
        #[cfg(feature = "fcs2")]
        let fscp_v2_store: Arc<dyn crate::application::fscp_v2::types::FscpV2Store> =
            Arc::new(crate::infrastructure::FscpV2PgStore::new(pool.clone()));
        #[cfg(feature = "fcs2")]
        let pre_key_lease = Arc::new(crate::application::fscp_v2::PreKeyLeaseService::new(
            fscp_v2_store.clone(),
            messages_access.clone(),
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
            upload_limiter: crate::http::rate_limit::default_upload_limiter(),
            write_limiter: crate::http::rate_limit::default_write_limiter(),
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
                Arc::new(crate::application::fscp_v2::StepUpGate::new(
                    step_up.clone(),
                )),
                Arc::new(crate::application::fscp_v2::RecoverySessionGate::new(
                    recovery,
                )),
            )),
            #[cfg(feature = "fcs2")]
            fscp_v2_unlock: Arc::new(crate::application::fscp_v2::FscpV2UnlockService::new(
                fscp_v2_store.clone(),
                tokens.clone(),
            )),
            #[cfg(feature = "fcs2")]
            fscp_v2_devices: Arc::new(crate::application::fscp_v2::FscpV2DeviceService::new(
                fscp_v2_store.clone(),
                Arc::new(crate::infrastructure::E2eProofTokens::disabled()),
            )),
            #[cfg(feature = "fcs2")]
            fscp_v2_proof: Arc::new(crate::application::fscp_v2::FscpV2DeviceProofService::new(
                fscp_v2_store.clone(),
                None,
                None,
            )),
            #[cfg(feature = "fcs2")]
            fscp_v2_d2d: Arc::new(crate::application::fscp_v2::FscpV2D2dService::new(
                fscp_v2_store,
                tokens,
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

    /// D2D source flow: `GET .../epochs/{keyEpochId}/devices/{deviceUuid}` is
    /// mounted only in the `fcs2` profile, merged with the legacy DELETE route.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn device_bundle_read_route_is_wired_in_the_fcs2_profile() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/e2e/epochs/00000000-0000-4000-8000-0000000000e1/devices/00000000-0000-4000-8000-0000000000e2";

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
        assert_eq!(
            send(&router, Method::DELETE, path).await,
            StatusCode::INTERNAL_SERVER_ERROR,
            "DELETE {path}: legacy revoke handler stays mounted on the same path"
        );
    }

    /// Default profile (no `fcs2`): the bundle read route is not mounted; the
    /// legacy path stays DELETE-only.
    #[cfg(not(feature = "fcs2"))]
    #[tokio::test]
    async fn device_bundle_read_route_is_absent_without_fcs2() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/e2e/epochs/00000000-0000-4000-8000-0000000000e1/devices/00000000-0000-4000-8000-0000000000e2";

        assert_eq!(
            send(&router, Method::GET, path).await,
            StatusCode::METHOD_NOT_ALLOWED,
            "GET {path}: no GET handler outside fcs2"
        );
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

    /// FCS2-5a: `GET .../e2e/users/{userUuid}/devices` is mounted only in the
    /// `fcs2` profile.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn user_devices_route_is_wired_in_the_fcs2_profile() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/e2e/users/00000000-0000-4000-8000-0000000000d3/devices";

        // The handler needs no `CurrentUser`; the lazy pool fails the store read,
        // so a 500 (not 404) proves the route is wired.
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

    /// Published active bundle read for the signed-pre-key fallback is mounted
    /// only in the `fcs2` profile and requires an authenticated caller.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn published_device_bundle_route_is_wired_in_the_fcs2_profile() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/e2e/users/00000000-0000-4000-8000-0000000000d3/devices/00000000-0000-4000-8000-0000000000d4/bundle";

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

    #[cfg(not(feature = "fcs2"))]
    #[tokio::test]
    async fn published_device_bundle_route_is_absent_without_fcs2() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/e2e/users/00000000-0000-4000-8000-0000000000d3/devices/00000000-0000-4000-8000-0000000000d4/bundle";

        assert_eq!(
            send(&router, Method::GET, path).await,
            StatusCode::NOT_FOUND,
            "GET {path}: no route outside fcs2"
        );
    }

    /// Wave 193d: `GET .../e2e/epochs/{keyEpochId}/pending-devices` is mounted
    /// only in the `fcs2` profile and owner-scoped via `CurrentUser`.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn pending_devices_route_is_wired_in_the_fcs2_profile() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/e2e/epochs/00000000-0000-4000-8000-0000000000e1/pending-devices";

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

    /// Default profile (no `fcs2`): the pending-devices read route is not mounted.
    #[cfg(not(feature = "fcs2"))]
    #[tokio::test]
    async fn pending_devices_route_is_absent_without_fcs2() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/e2e/epochs/00000000-0000-4000-8000-0000000000e1/pending-devices";

        assert_eq!(
            send(&router, Method::GET, path).await,
            StatusCode::NOT_FOUND,
            "GET {path}: no route outside fcs2"
        );
    }

    #[cfg(feature = "fcs2")]
    async fn send_json_with_user(
        router: &axum::Router,
        method: Method,
        path: &str,
        user_uuid: Uuid,
        body: &str,
    ) -> (StatusCode, serde_json::Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("request");
        request
            .extensions_mut()
            .insert(super::CurrentUser(user_uuid));
        let response = router.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).expect("json body")
        };
        (status, value)
    }

    /// Auto-approve consent route (fcs2): automatic trust approval is disabled
    /// and the stale route answers an explicit 403 code.
    #[cfg(feature = "fcs2")]
    #[tokio::test]
    async fn auto_approve_consent_route_is_disabled() {
        let user = Uuid::from_u128(0x196);
        let epoch = Uuid::from_u128(0xe1);
        let device = Uuid::from_u128(0xe2);
        let router = protected_router(
            state_with(lazy_pool(), None, None),
            Arc::new(StubSanctionStatus),
        );
        let path =
            format!("/api/messaging/e2e/epochs/{epoch}/devices/{device}/auto-approve-consent");

        let (status, error) = send_json_with_user(
            &router,
            Method::POST,
            &path,
            user,
            r#"{"stepUpToken":"route-step-up-token"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            error["code"], "messaging.e2e.devices.auto_approve_disabled",
            "{error}"
        );

        let (status, _) = send_json_with_user(&router, Method::GET, &path, user, "").await;
        assert_eq!(
            status,
            StatusCode::METHOD_NOT_ALLOWED,
            "GET {path}: the route is registered for POST only"
        );
    }

    #[cfg(not(feature = "fcs2"))]
    #[tokio::test]
    async fn auto_approve_consent_route_is_absent_without_fcs2() {
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
        let router = protected_router(test_state(), status);
        let path = "/api/messaging/e2e/epochs/00000000-0000-4000-8000-0000000000e1/devices/00000000-0000-4000-8000-0000000000e2/auto-approve-consent";

        assert_eq!(
            send(&router, Method::POST, path).await,
            StatusCode::NOT_FOUND,
            "POST {path}: no route outside fcs2"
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

    #[tokio::test]
    async fn messaging_upload_routes_are_rate_limited_before_body_parsing() {
        use super::CurrentUser;

        let user = Uuid::from_u128(0x0f1ce);
        let other = Uuid::from_u128(0x0f1cf);
        #[cfg_attr(not(feature = "fcs2"), allow(unused_mut))]
        let mut routes = vec![
            "/api/messaging/image-assets".to_string(),
            "/api/messaging/voice-assets".to_string(),
            "/api/messaging/video-assets".to_string(),
            format!("/api/messaging/groups/{user}/image-assets"),
            format!("/api/messaging/groups/{user}/voice-assets"),
        ];
        #[cfg(feature = "fcs2")]
        routes.push("/api/messaging/media-assets".to_string());

        for uri in routes {
            let mut state = test_state();
            state.upload_limiter = Arc::new(crate::http::rate_limit::FixedWindowLimiter::new(
                1,
                std::time::Duration::from_secs(60),
            ));
            let router = protected_router(state, Arc::new(StubSanctionStatus));
            let request = |owner: Uuid| {
                let mut request = Request::builder()
                    .method(Method::POST)
                    .uri(&uri)
                    .header("content-type", "multipart/form-data; boundary=x")
                    .body(Body::from("--x--\r\n"))
                    .expect("request");
                request.extensions_mut().insert(CurrentUser(owner));
                request
            };
            let first = router
                .clone()
                .oneshot(request(user))
                .await
                .expect("response")
                .status();
            assert_eq!(
                first,
                StatusCode::BAD_REQUEST,
                "{uri}: the first upload passes the limiter and reaches multipart validation"
            );
            let second = router
                .clone()
                .oneshot(request(user))
                .await
                .expect("response")
                .status();
            assert_eq!(
                second,
                StatusCode::TOO_MANY_REQUESTS,
                "{uri}: the next upload from the same user/ip is rate limited"
            );
            let other_user = router
                .clone()
                .oneshot(request(other))
                .await
                .expect("response")
                .status();
            assert_eq!(
                other_user,
                StatusCode::BAD_REQUEST,
                "{uri}: the limiter bucket is scoped per user/ip"
            );
        }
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

    // ── FCS2-3a-1b: cutover bootstrap E2E/FSM over real PostgreSQL ────────────
    //
    // Plan row `FCS2-3a-1b`: the HTTP+DB journey of an existing v1 account to v2
    // plus the neighbouring route-level FSM negatives (`fscp_v2.md`
    // §3.5/§3.6/§3.7/§10). Every test drives `protected_router` with a
    // `CurrentUser` extension over the real `FscpV2PgStore`; the Auth gates are
    // stubs modelled on `application::fscp_v2::lifecycle_tests`. Every PostgreSQL
    // test prints the skip reason and returns without `FLORA_FCS2_PG=1`, like
    // `tests/fscp_v2_pg.rs`.
    #[cfg(feature = "fcs2")]
    mod fcs2_pg {
        use std::path::PathBuf;
        use std::sync::Arc;

        use axum::body::Body;
        use axum::http::{Method, Request, StatusCode};
        use flora_auth_contracts::{
            AccountRecoverySessionError, AccountRecoverySessionVerifier,
            BoxFuture as AuthBoxFuture, StepUpTokenError, StepUpTokenVerifier,
            VerifiedAccountRecoverySession, VerifiedStepUpToken,
        };
        use flora_messaging_contracts::CreateEpochV2RequestDto;
        use flora_shared::config::FloraConfig;
        use flora_shared::npgsql::NpgsqlConnectionString;
        use flora_users_contracts::AccountSanctionStatus;
        use fscp_core::v2::backup::{BackupAadInputV2, BackupKdfParamsV2, backup_aad_v2};
        use fscp_core::v2::bundle::{
            ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN, verify_active_device_bundle_v2,
        };
        use fscp_core::v2::canonical::canonical_json_v2_bytes;
        use fscp_core::v2::hybrid_signature::verify_hybrid_signature_v2;
        use fscp_core::v2::ids::{
            decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2,
        };
        use serde_json::{Value, json};
        use sqlx::PgPool;
        use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
        use time::OffsetDateTime;
        use tower::util::ServiceExt;
        use uuid::Uuid;

        use super::StubSanctionStatus;
        use super::state_with;
        use crate::application::fscp_v2::devices::DEVICE_APPROVE_DOMAIN_V2;
        use crate::http::{CurrentUser, protected_router};

        /// A device bundle is signed over a fixed signed-pre-key id; the D34
        /// update rule requires byte-equality inside one key epoch.
        const SIGNED_PRE_KEY: Uuid = uuid::uuid!("55550000-0000-4000-8000-000000000001");
        const EPOCHS_PATH: &str = "/api/messaging/e2e/epochs";

        fn enabled() -> bool {
            std::env::var("FLORA_FCS2_PG").ok().as_deref() == Some("1")
        }

        /// Same connection resolution as `tests/fscp_v2_pg.rs`: the explicit
        /// `FLORA_FCS2_PG_URL` wins, otherwise `ConnectionStrings:FloraDatabase`
        /// from `backend/appsettings.*` is parsed as an Npgsql string.
        async fn connect() -> PgPool {
            let raw = if let Ok(url) = std::env::var("FLORA_FCS2_PG_URL") {
                url
            } else {
                let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
                for _ in 0..5 {
                    path.pop();
                }
                path.push("backend");
                let cfg = FloraConfig::load("Development", &path).expect("backend/appsettings");
                cfg.get_non_empty("ConnectionStrings:FloraDatabase")
                    .expect("ConnectionStrings:FloraDatabase")
                    .to_string()
            };
            let parsed = NpgsqlConnectionString::parse(&raw).expect("npgsql");
            let mut options = PgConnectOptions::new()
                .host(parsed.host.as_deref().unwrap_or("localhost"))
                .port(parsed.port.unwrap_or(5432));
            if let Some(database) = &parsed.database {
                options = options.database(database);
            }
            if let Some(username) = &parsed.username {
                options = options.username(username);
            }
            if let Some(password) = &parsed.password {
                options = options.password(password);
            }
            PgPoolOptions::new()
                .max_connections(2)
                .connect_with(options)
                .await
                .expect("connect")
        }

        async fn cleanup(pool: &PgPool, user: Uuid) {
            for statement in [
                "DELETE FROM flora_core.user_device_key_bundle_revisions_v2 WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_device_keys_v2 WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_device_approvals_v2 WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_e2e_key_backups_v2 WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_e2e_recovery_backups_v2 WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_device_recovery_envelopes WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_e2e_idempotency_records WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
                "DELETE FROM flora_core.user_fscp_epoch_watermarks WHERE user_uuid = $1",
            ] {
                let _ = sqlx::query(statement).bind(user).execute(pool).await;
            }
        }

        async fn set_state(pool: &PgPool, user: Uuid, state: &str) {
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_e2e_account_states
                    (user_uuid, state, "freeze", created_at, updated_at)
                VALUES ($1, $2, false, $3, $3)
                "#,
            )
            .bind(user)
            .bind(state)
            .bind(OffsetDateTime::now_utc())
            .execute(pool)
            .await
            .expect("account state");
        }

        async fn account_state(pool: &PgPool, user: Uuid) -> String {
            sqlx::query_scalar(
                "SELECT state FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
            )
            .bind(user)
            .fetch_one(pool)
            .await
            .expect("account state row")
        }

        async fn count(pool: &PgPool, sql: &'static str, user: Uuid) -> i64 {
            sqlx::query_scalar(sql)
                .bind(user)
                .fetch_one(pool)
                .await
                .expect("count")
        }

        async fn epoch_count(pool: &PgPool, user: Uuid) -> i64 {
            count(
                pool,
                "SELECT count(*) FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1",
                user,
            )
            .await
        }

        async fn device_status(pool: &PgPool, user: Uuid, epoch: Uuid, device: Uuid) -> String {
            sqlx::query_scalar(
                r#"
                SELECT status FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                "#,
            )
            .bind(user)
            .bind(epoch)
            .bind(device)
            .fetch_one(pool)
            .await
            .expect("device row")
        }

        // ── Signing fixtures (runtime user uuid, so tests never share rows) ──

        struct Signer {
            ed_seed: [u8; 32],
            ml_seed: [u8; 32],
        }

        impl Signer {
            fn new(seed: u8) -> Self {
                Self {
                    ed_seed: [seed; 32],
                    ml_seed: [seed ^ 0x5a; 32],
                }
            }

            fn ed_public(&self) -> String {
                encode_base64url_v2(
                    &ed25519_dalek::SigningKey::from_bytes(&self.ed_seed)
                        .verifying_key()
                        .to_bytes(),
                )
            }

            fn ml_public(&self) -> String {
                use ml_dsa::Keypair as _;
                encode_base64url_v2(ml_key(self).verifying_key().encode().as_slice())
            }
        }

        fn ml_key(signer: &Signer) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
            ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(signer.ml_seed))
        }

        fn hybrid_sign(signer: &Signer, message: &[u8]) -> (String, String) {
            let ed_key = ed25519_dalek::SigningKey::from_bytes(&signer.ed_seed);
            let ed_signature = ed25519_dalek::Signer::sign(&ed_key, message);
            let ml_signature =
                ml_dsa::Signer::try_sign(&ml_key(signer), message).expect("ml-dsa sign");
            (
                encode_base64url_v2(&ed_signature.to_bytes()),
                encode_base64url_v2(ml_signature.encode().as_slice()),
            )
        }

        /// Active bundle when `identity` is set, pending bundle (`deviceSignature`
        /// only, `accountIdentity` absent) when it is `None` (§3.2, D30).
        fn device_bundle(
            user_uuid: Uuid,
            device_uuid: Uuid,
            key_epoch_id: Uuid,
            device_signer: &Signer,
            identity: Option<&Signer>,
        ) -> Value {
            let mut bundle = json!({
                "version": 2,
                "bundleRevision": 1,
                "deviceKeyId": device_key_id_v2(&user_uuid, &device_uuid, &key_epoch_id).to_string(),
                "userUuid": user_uuid.to_string(),
                "deviceUuid": device_uuid.to_string(),
                "keyEpochId": key_epoch_id.to_string(),
                "identityDhPublicKeyBase64Url": encode_base64url_v2(&[0x11; 32]),
                "signingEd25519PublicKeyBase64Url": device_signer.ed_public(),
                "signingMlDsa65PublicKeyBase64Url": device_signer.ml_public(),
                "signedPreKeyId": SIGNED_PRE_KEY.to_string(),
                "signedPreKeyDhPublicKeyBase64Url": encode_base64url_v2(&[0x22; 32]),
                "signedPreKeyMlKemPublicKeyBase64Url": encode_base64url_v2(&[0x33; 1184]),
                "oneTimePreKeys": [],
                "previewKey": Value::Null,
            });
            if let Some(identity) = identity {
                bundle["accountIdentity"] = json!({
                    "ed25519PublicKeyBase64Url": identity.ed_public(),
                    "mlDsa65PublicKeyBase64Url": identity.ml_public(),
                });
            }
            let mut preimage = bundle.clone();
            let object = preimage.as_object_mut().expect("bundle object");
            object.remove("deviceSignature");
            if let Some(account) = object.get_mut("accountIdentity") {
                account
                    .as_object_mut()
                    .expect("account identity")
                    .remove("signature");
            }
            let canonical = canonical_json_v2_bytes(&preimage).expect("bundle canonical");
            let (ed25519, ml_dsa) = hybrid_sign(
                device_signer,
                &[
                    DEVICE_KEY_BUNDLE_DOMAIN.as_bytes(),
                    b" | ",
                    canonical.as_slice(),
                ]
                .concat(),
            );
            bundle["deviceSignature"] = json!({
                "ed25519Base64Url": ed25519,
                "mlDsa65Base64Url": ml_dsa,
            });
            if let Some(identity) = identity {
                let (ed25519, ml_dsa) = hybrid_sign(
                    identity,
                    &[
                        ACCOUNT_DEVICE_BINDING_DOMAIN.as_bytes(),
                        b" | ",
                        canonical.as_slice(),
                    ]
                    .concat(),
                );
                bundle["accountIdentity"]["signature"] = json!({
                    "ed25519Base64Url": ed25519,
                    "mlDsa65Base64Url": ml_dsa,
                });
            }
            bundle
        }

        /// v2 `UserE2EKeyBackup` outer record at the new-epoch watermark
        /// (`backupRevision` 1, `epochSetRevision` 1; §3.5/§10.3).
        fn key_backup(user_uuid: Uuid, primary_key_epoch_id: Uuid) -> Value {
            json!({
                "version": 2,
                "backupFormatVersion": 2,
                "backupRevision": 1,
                "backupKeyId": Uuid::from_u128(0xbacc_0000_0000_0001).to_string(),
                "userUuid": user_uuid.to_string(),
                "primaryKeyEpochId": primary_key_epoch_id.to_string(),
                "epochSetRevision": 1,
                "epochSetHashBase64Url": encode_base64url_v2(&[0x90; 32]),
                "kdf": {
                    "name": "argon2id",
                    "memoryKiB": 65536,
                    "iterations": 3,
                    "parallelism": 1,
                    "saltBase64Url": encode_base64url_v2(&[0x66; 16]),
                },
                "aead": {
                    "name": "xchacha20-poly1305",
                    "nonceBase64Url": encode_base64url_v2(&[0x77; 24]),
                },
                "ciphertextBase64Url": encode_base64url_v2(b"opaque-ciphertext"),
                "createdAt": "2026-11-28T00:00:00.000Z",
                "updatedAt": "2026-11-28T00:00:00.000Z",
            })
        }

        /// `POST .../epochs` v2 body; `stepUpToken`/`accountRecoverySessionId` are
        /// added by the caller so the same fixture drives every FSM branch.
        fn epoch_request(
            user_uuid: Uuid,
            epoch: Uuid,
            device_uuid: Uuid,
            identity: &Signer,
            device_signer: &Signer,
            idempotency_key: Uuid,
        ) -> Value {
            json!({
                "idempotencyKey": idempotency_key.to_string(),
                "uxConfirmationId": Uuid::from_u128(0x1234).to_string(),
                "newKeyEpochId": epoch.to_string(),
                "newEpochAccountIdentityPublicKeyBase64Url": identity.ed_public(),
                "newEpochAccountIdentityMlDsa65PublicKeyBase64Url": identity.ml_public(),
                "newDeviceKeyId": device_key_id_v2(&user_uuid, &device_uuid, &epoch).to_string(),
                "newDeviceKeyBundle": device_bundle(
                    user_uuid,
                    device_uuid,
                    epoch,
                    device_signer,
                    Some(identity),
                ),
                "keyBackup": key_backup(user_uuid, epoch),
            })
        }

        fn approve_payload(
            user_uuid: Uuid,
            epoch: Uuid,
            approving_device: Uuid,
            new_device: Uuid,
            new_device_key_id: Uuid,
            new_signer: &Signer,
        ) -> String {
            [
                DEVICE_APPROVE_DOMAIN_V2,
                &user_uuid.to_string(),
                &epoch.to_string(),
                &new_device.to_string(),
                &approving_device.to_string(),
                &new_device_key_id.to_string(),
                &new_signer.ed_public(),
                &new_signer.ml_public(),
            ]
            .join(" | ")
        }

        fn approve_request(
            user_uuid: Uuid,
            epoch: Uuid,
            approving_device: Uuid,
            approving_signer: &Signer,
            new_device: Uuid,
            new_signer: &Signer,
        ) -> Value {
            let new_device_key_id = device_key_id_v2(&user_uuid, &new_device, &epoch);
            let payload = approve_payload(
                user_uuid,
                epoch,
                approving_device,
                new_device,
                new_device_key_id,
                new_signer,
            );
            let (ed25519, ml_dsa) = hybrid_sign(approving_signer, payload.as_bytes());
            json!({
                "approvingDeviceUuid": approving_device.to_string(),
                "approvalSignatureBase64Url": ed25519,
                "approvalMlDsa65SignatureBase64Url": ml_dsa,
                "newDeviceKeyId": new_device_key_id.to_string(),
                "newDeviceSigningEd25519PublicKeyBase64Url": new_signer.ed_public(),
                "newDeviceSigningMlDsa65PublicKeyBase64Url": new_signer.ml_public(),
            })
        }

        // ── Auth port stubs (`lifecycle_tests` shape) ────────────────────────

        struct StubStepUp {
            user_uuid: Uuid,
            valid: bool,
        }

        impl StepUpTokenVerifier for StubStepUp {
            fn verify_step_up_token<'a>(
                &'a self,
                _user_uuid: Uuid,
                token: &'a str,
            ) -> AuthBoxFuture<'a, Result<VerifiedStepUpToken, StepUpTokenError>> {
                let user_uuid = self.user_uuid;
                let valid = self.valid && token == "step-up-token";
                Box::pin(async move {
                    if valid {
                        Ok(VerifiedStepUpToken { user_uuid })
                    } else {
                        Err(StepUpTokenError::Malformed)
                    }
                })
            }
        }

        struct StubRecoverySession {
            session_id: Uuid,
            verdict: Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>,
        }

        impl AccountRecoverySessionVerifier for StubRecoverySession {
            fn verify_account_recovery_session<'a>(
                &'a self,
                _user_uuid: Uuid,
                session_id: Uuid,
            ) -> AuthBoxFuture<
                'a,
                Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>,
            > {
                let verdict = if session_id == self.session_id {
                    self.verdict
                } else {
                    Err(AccountRecoverySessionError::Invalid)
                };
                Box::pin(async move { verdict })
            }
        }

        fn step_up_gate(user: Uuid, valid: bool) -> Option<Arc<dyn StepUpTokenVerifier>> {
            let verifier: Arc<dyn StepUpTokenVerifier> = Arc::new(StubStepUp {
                user_uuid: user,
                valid,
            });
            Some(verifier)
        }

        fn recovery_gate(
            user: Uuid,
            session_id: Uuid,
        ) -> Option<Arc<dyn AccountRecoverySessionVerifier>> {
            let verifier: Arc<dyn AccountRecoverySessionVerifier> = Arc::new(StubRecoverySession {
                session_id,
                verdict: Ok(VerifiedAccountRecoverySession { user_uuid: user }),
            });
            Some(verifier)
        }

        fn router(
            pool: PgPool,
            step_up: Option<Arc<dyn StepUpTokenVerifier>>,
            recovery: Option<Arc<dyn AccountRecoverySessionVerifier>>,
        ) -> axum::Router {
            let status: Arc<dyn AccountSanctionStatus> = Arc::new(StubSanctionStatus);
            protected_router(state_with(pool, step_up, recovery), status)
        }

        async fn send_json(
            router: &axum::Router,
            method: Method,
            path: &str,
            user: Uuid,
            body: Option<&Value>,
        ) -> (StatusCode, Value) {
            let mut builder = Request::builder().method(method).uri(path);
            let payload = match body {
                Some(body) => {
                    builder = builder.header("content-type", "application/json");
                    Body::from(serde_json::to_vec(body).expect("json body"))
                }
                None => Body::empty(),
            };
            let mut request = builder.body(payload).expect("request");
            request.extensions_mut().insert(CurrentUser(user));
            let response = router.clone().oneshot(request).await.expect("response");
            let status = response.status();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("body bytes");
            let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            (status, json)
        }

        fn canonical(value: &Value) -> String {
            String::from_utf8(canonical_json_v2_bytes(value).expect("canonical"))
                .expect("canonical utf8")
        }

        fn skip_or() -> bool {
            if enabled() {
                false
            } else {
                eprintln!("skip: set FLORA_FCS2_PG=1");
                true
            }
        }

        // ── 1. New v2 account: `not_initialized -> active` (D32) ─────────────

        #[tokio::test]
        async fn new_v2_account_bootstrap_moves_not_initialized_to_active() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            let epoch = Uuid::now_v7();
            let device = Uuid::now_v7();
            let identity = Signer::new(0x31);
            let device_signer = Signer::new(0x41);
            let request = epoch_request(
                user,
                epoch,
                device,
                &identity,
                &device_signer,
                Uuid::now_v7(),
            );
            let router = router(pool.clone(), None, None);

            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&request)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(account_state(&pool, user).await, "Active");

            let epoch_row: (String, bool, String, String) = sqlx::query_as(
                r#"
                SELECT status, is_primary, epoch_account_identity_public_key_base64_url,
                       epoch_account_identity_ml_dsa65_public_key_base64_url
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2
                "#,
            )
            .bind(user)
            .bind(epoch)
            .fetch_one(&pool)
            .await
            .expect("epoch row");
            assert_eq!(epoch_row.0, "active");
            assert!(epoch_row.1, "the initial epoch is primary");
            assert_eq!(epoch_row.2, identity.ed_public());
            assert_eq!(epoch_row.3, identity.ml_public());

            let backup_row: (Uuid, i64, i64, String) = sqlx::query_as(
                r#"
                SELECT primary_key_epoch_id, backup_revision, epoch_set_revision,
                       record_canonical_json
                FROM flora_core.user_e2e_key_backups_v2
                WHERE user_uuid = $1
                "#,
            )
            .bind(user)
            .fetch_one(&pool)
            .await
            .expect("key backup row");
            assert_eq!(backup_row.0, epoch);
            assert_eq!((backup_row.1, backup_row.2), (1, 1));
            assert_eq!(backup_row.3, canonical(&request["keyBackup"]));

            let device_row: (String, i64, String) = sqlx::query_as(
                r#"
                SELECT status, bundle_revision, bundle_canonical_json
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                "#,
            )
            .bind(user)
            .bind(epoch)
            .bind(device)
            .fetch_one(&pool)
            .await
            .expect("genesis device row");
            assert_eq!(device_row.0, "active", "the first device is genesis-active");
            assert_eq!(device_row.1, 1);
            assert_eq!(device_row.2, canonical(&request["newDeviceKeyBundle"]));

            // Exact replay: same idempotency key and body return the stored result
            // (§3.6 idempotency) and never create a second epoch.
            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&request)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(epoch_count(&pool, user).await, 1);
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_e2e_key_backups_v2 WHERE user_uuid = $1",
                    user,
                )
                .await,
                1
            );
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_device_keys_v2 WHERE user_uuid = $1",
                    user,
                )
                .await,
                1
            );
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_e2e_idempotency_records WHERE user_uuid = $1",
                    user,
                )
                .await,
                1
            );

            cleanup(&pool, user).await;
        }

        // ── 1b. Recipient device list for send (FCS2-5a) ────────────────────

        /// The bootstrap leaves one active genesis device in the primary epoch;
        /// the route returns that epoch and device, and `200` with an empty list
        /// for an account without a v2 epoch (no existence leak).
        #[tokio::test]
        async fn user_devices_route_lists_the_primary_epoch_devices() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            let epoch = Uuid::now_v7();
            let device = Uuid::now_v7();
            let identity = Signer::new(0x33);
            let device_signer = Signer::new(0x43);
            let request = epoch_request(
                user,
                epoch,
                device,
                &identity,
                &device_signer,
                Uuid::now_v7(),
            );
            let router = router(pool.clone(), None, None);

            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&request)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

            let (status, body) = send_json(
                &router,
                Method::GET,
                &format!("/api/messaging/e2e/users/{user}/devices"),
                user,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["primaryKeyEpochId"], epoch.to_string());
            let devices = body["devices"].as_array().expect("devices array");
            assert_eq!(devices.len(), 1, "{body}");
            assert_eq!(devices[0]["deviceUuid"], device.to_string());
            assert_eq!(
                devices[0]["deviceKeyId"],
                device_key_id_v2(&user, &device, &epoch).to_string()
            );

            // An account without a v2 epoch yields an empty list, not `404`.
            let stranger = Uuid::now_v7();
            let (status, body) = send_json(
                &router,
                Method::GET,
                &format!("/api/messaging/e2e/users/{stranger}/devices"),
                user,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(body["primaryKeyEpochId"].is_null(), "{body}");
            assert_eq!(body["devices"], json!([]));

            cleanup(&pool, user).await;
        }

        // ── 2. Existing v1 account: bootstrap behind the step-up gate (D29) ──

        #[tokio::test]
        async fn existing_v1_account_bootstrap_with_step_up_keeps_v1_rows() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            set_state(&pool, user, "Active").await;

            // v1-era rows the migrations keep: the epoch watermark and a D2D
            // recovery envelope. The v2 path must neither read nor rewrite them.
            let v1_epoch = Uuid::now_v7();
            let v1_target = Uuid::now_v7();
            let seeded_at = OffsetDateTime::now_utc();
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_fscp_epoch_watermarks
                    (user_uuid, last_epoch, last_sequence, updated_at)
                VALUES ($1, $2, $3, $4)
                "#,
            )
            .bind(user)
            .bind(7_i64)
            .bind(42_i64)
            .bind(seeded_at)
            .execute(&pool)
            .await
            .expect("v1 watermark");
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_device_recovery_envelopes
                    (user_uuid, key_epoch_id, target_device_uuid, source_device_uuid,
                     recovery_request_id, transferred_key_epoch_ids,
                     envelope_canonical_json, request_body_hash, created_at, expires_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                "#,
            )
            .bind(user)
            .bind(v1_epoch)
            .bind(v1_target)
            .bind(Uuid::now_v7())
            .bind(Uuid::now_v7())
            .bind(vec![v1_epoch])
            .bind(r#"{"version":1,"ciphertext":"v1-history"}"#)
            .bind("ab".repeat(32))
            .bind(seeded_at)
            .bind(seeded_at + time::Duration::hours(1))
            .execute(&pool)
            .await
            .expect("v1 recovery envelope");

            let epoch = Uuid::now_v7();
            let device = Uuid::now_v7();
            let identity = Signer::new(0x32);
            let device_signer = Signer::new(0x42);
            let mut request = epoch_request(
                user,
                epoch,
                device,
                &identity,
                &device_signer,
                Uuid::now_v7(),
            );
            request["stepUpToken"] = json!("step-up-token");
            let router = router(pool.clone(), step_up_gate(user, true), None);

            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&request)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(account_state(&pool, user).await, "Active");

            // The new v2 primary epoch exists and carries exactly the posted v2
            // account identity — a bootstrap never upgrades or reuses a v1 identity
            // (D18/§3.5).
            assert_eq!(epoch_count(&pool, user).await, 1);
            let epoch_row: (String, bool, String, String) = sqlx::query_as(
                r#"
                SELECT status, is_primary,
                       epoch_account_identity_public_key_base64_url,
                       epoch_account_identity_ml_dsa65_public_key_base64_url
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2
                "#,
            )
            .bind(user)
            .bind(epoch)
            .fetch_one(&pool)
            .await
            .expect("new epoch row");
            assert_eq!(epoch_row.0, "active");
            assert!(epoch_row.1, "the bootstrapped epoch is primary");
            assert_eq!(
                epoch_row.2,
                identity.ed_public(),
                "the v2 epoch carries the posted account identity, not a v1-derived one"
            );
            assert_eq!(epoch_row.3, identity.ml_public());

            // v1 history is not carried over: the only v2 backup is the new epoch and
            // it holds exactly the posted ciphertext.
            let backup: (Uuid, String) = sqlx::query_as(
                "SELECT primary_key_epoch_id, record_canonical_json FROM flora_core.user_e2e_key_backups_v2 WHERE user_uuid = $1",
            )
            .bind(user)
            .fetch_one(&pool)
            .await
            .expect("v2 backup row");
            assert_eq!(backup.0, epoch);
            assert_eq!(backup.1, canonical(&request["keyBackup"]));
            let (status, body) = send_json(
                &router,
                Method::GET,
                "/api/messaging/e2e/key-backup",
                user,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["keyBackup"]["primaryKeyEpochId"], epoch.to_string());
            assert_eq!(body["keyBackup"]["backupRevision"], 1);

            // The seeded v1 rows are byte-identical after the bootstrap.
            let watermark: (i64, i64, OffsetDateTime) = sqlx::query_as(
                "SELECT last_epoch, last_sequence, updated_at FROM flora_core.user_fscp_epoch_watermarks WHERE user_uuid = $1",
            )
            .bind(user)
            .fetch_one(&pool)
            .await
            .expect("v1 watermark row");
            assert_eq!((watermark.0, watermark.1), (7, 42));
            assert_eq!(
                watermark.2.unix_timestamp(),
                seeded_at.unix_timestamp(),
                "v1 watermark is not rewritten"
            );
            let envelope: (String, String, OffsetDateTime) = sqlx::query_as(
                r#"
                SELECT envelope_canonical_json, request_body_hash, expires_at
                FROM flora_core.user_device_recovery_envelopes
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND target_device_uuid = $3
                "#,
            )
            .bind(user)
            .bind(v1_epoch)
            .bind(v1_target)
            .fetch_one(&pool)
            .await
            .expect("v1 envelope row");
            assert_eq!(envelope.0, r#"{"version":1,"ciphertext":"v1-history"}"#);
            assert_eq!(envelope.1, "ab".repeat(32));
            assert_eq!(
                envelope.2.unix_timestamp(),
                (seeded_at + time::Duration::hours(1)).unix_timestamp()
            );

            // The seeded v1 recovery envelope is not addressable through the v2 route:
            // the v2 registry has no device row for the v1 epoch (v1 read-path absent).
            let (status, body) = send_json(
                &router,
                Method::GET,
                &format!("/api/messaging/e2e/epochs/{v1_epoch}/devices/{v1_target}/recover-key"),
                user,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
            assert!(
                body.get("code").is_none(),
                "the route has no §16 code for an unknown v2 device"
            );

            cleanup(&pool, user).await;
        }

        // ── 3. `active` bootstrap without step-up (D29) ────────────────────────

        #[tokio::test]
        async fn active_bootstrap_without_step_up_is_forbidden() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            set_state(&pool, user, "Active").await;
            let request = epoch_request(
                user,
                Uuid::now_v7(),
                Uuid::now_v7(),
                &Signer::new(0x33),
                &Signer::new(0x43),
                Uuid::now_v7(),
            );
            let router = router(pool.clone(), step_up_gate(user, true), None);

            for body in [request.clone(), {
                // A verifier that rejects the token collapses to the same code.
                let mut wrong = request.clone();
                wrong["stepUpToken"] = json!("wrong-token");
                wrong
            }] {
                let (status, response) =
                    send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&body)).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{response}");
                assert_eq!(response["code"], "messaging.e2e.epochs.step_up_required");
            }

            // Fail-closed: the refusal wrote nothing.
            assert_eq!(epoch_count(&pool, user).await, 0);
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_e2e_key_backups_v2 WHERE user_uuid = $1",
                    user,
                )
                .await,
                0
            );
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_device_keys_v2 WHERE user_uuid = $1",
                    user,
                )
                .await,
                0
            );
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_e2e_idempotency_records WHERE user_uuid = $1",
                    user,
                )
                .await,
                0
            );
            assert_eq!(account_state(&pool, user).await, "Active");

            cleanup(&pool, user).await;
        }

        // ── 4. One-time bootstrap: a second `POST epochs` is refused ────────────

        #[tokio::test]
        async fn second_bootstrap_on_an_active_account_is_refused() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            set_state(&pool, user, "Active").await;
            let identity = Signer::new(0x34);
            let device_signer = Signer::new(0x44);
            let epoch = Uuid::now_v7();
            let mut first = epoch_request(
                user,
                epoch,
                Uuid::now_v7(),
                &identity,
                &device_signer,
                Uuid::now_v7(),
            );
            first["stepUpToken"] = json!("step-up-token");
            let router = router(pool.clone(), step_up_gate(user, true), None);

            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&first)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

            // A new epoch id with a new idempotency key is a second bootstrap.
            let mut second = epoch_request(
                user,
                Uuid::now_v7(),
                Uuid::now_v7(),
                &identity,
                &device_signer,
                Uuid::now_v7(),
            );
            second["stepUpToken"] = json!("step-up-token");
            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&second)).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(
                body["code"],
                "messaging.e2e.epochs.not_allowed_in_current_account_state"
            );

            assert_eq!(epoch_count(&pool, user).await, 1, "no second epoch row");
            // The same idempotency key with a different body is the §3.6 conflict:
            // also `409`, also without a write.
            let mut conflicting = second.clone();
            conflicting["idempotencyKey"] = first["idempotencyKey"].clone();
            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&conflicting)).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(
                body["code"],
                "messaging.e2e.epochs.not_allowed_in_current_account_state"
            );
            assert_eq!(epoch_count(&pool, user).await, 1, "no second epoch row");
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_device_keys_v2 WHERE user_uuid = $1",
                    user,
                )
                .await,
                1
            );
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_e2e_idempotency_records WHERE user_uuid = $1",
                    user,
                )
                .await,
                1,
                "the refused call records no idempotency key"
            );
            assert_eq!(account_state(&pool, user).await, "Active");

            cleanup(&pool, user).await;
        }

        // ── 5. `locked`: bootstrap and rotation behind the recovery gate ───────

        #[tokio::test]
        async fn locked_bootstrap_with_recovery_session_moves_to_active_new_epoch() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            set_state(&pool, user, "Locked").await;

            let session = Uuid::now_v7();
            let epoch = Uuid::now_v7();
            let device = Uuid::now_v7();
            let identity = Signer::new(0x35);
            let device_signer = Signer::new(0x45);
            let request = epoch_request(
                user,
                epoch,
                device,
                &identity,
                &device_signer,
                Uuid::now_v7(),
            );
            let router = router(pool.clone(), None, recovery_gate(user, session));

            // Without a recovery session the bootstrap is refused before any write.
            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&request)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
            assert!(
                body.get("code").is_none(),
                "no §16 code for a missing session"
            );
            assert_eq!(epoch_count(&pool, user).await, 0);
            assert_eq!(account_state(&pool, user).await, "Locked");

            // A verified recovery session is enough: no step-up token (D29).
            let mut recovery = request.clone();
            recovery["accountRecoverySessionId"] = json!(session.to_string());
            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&recovery)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(account_state(&pool, user).await, "ActiveNewEpoch");

            let epoch_row: (String, bool) = sqlx::query_as(
                "SELECT status, is_primary FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1 AND key_epoch_id = $2",
            )
            .bind(user)
            .bind(epoch)
            .fetch_one(&pool)
            .await
            .expect("new epoch row");
            assert_eq!(epoch_row, ("active".to_string(), true));
            assert_eq!(epoch_count(&pool, user).await, 1);
            assert_eq!(device_status(&pool, user, epoch, device).await, "active");

            cleanup(&pool, user).await;
        }

        #[tokio::test]
        async fn active_new_epoch_bootstrap_needs_recovery_and_keeps_the_state() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            set_state(&pool, user, "ActiveNewEpoch").await;

            let session = Uuid::now_v7();
            let epoch = Uuid::now_v7();
            let device = Uuid::now_v7();
            let identity = Signer::new(0x37);
            let device_signer = Signer::new(0x47);
            let request = epoch_request(
                user,
                epoch,
                device,
                &identity,
                &device_signer,
                Uuid::now_v7(),
            );
            let router = router(
                pool.clone(),
                step_up_gate(user, true),
                recovery_gate(user, session),
            );

            // A step-up token is not a substitute for the fresh recovery session
            // on a v1 account already in `active_new_epoch` (D18/§3.5).
            let mut step_up_only = request.clone();
            step_up_only["stepUpToken"] = json!("step-up-token");
            let (status, body) = send_json(
                &router,
                Method::POST,
                EPOCHS_PATH,
                user,
                Some(&step_up_only),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
            assert!(
                body.get("code").is_none(),
                "no §16 code for a missing recovery session"
            );
            assert_eq!(epoch_count(&pool, user).await, 0);
            assert_eq!(account_state(&pool, user).await, "ActiveNewEpoch");

            // A verified recovery session bootstraps the v2 primary epoch; the FSM
            // state itself is already the post-recovery state and is not rewritten.
            let mut recovery = request.clone();
            recovery["accountRecoverySessionId"] = json!(session.to_string());
            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&recovery)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(account_state(&pool, user).await, "ActiveNewEpoch");

            let epoch_row: (String, bool) = sqlx::query_as(
                "SELECT status, is_primary FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1 AND key_epoch_id = $2",
            )
            .bind(user)
            .bind(epoch)
            .fetch_one(&pool)
            .await
            .expect("new epoch row");
            assert_eq!(epoch_row, ("active".to_string(), true));
            assert_eq!(epoch_count(&pool, user).await, 1);
            assert_eq!(device_status(&pool, user, epoch, device).await, "active");

            cleanup(&pool, user).await;
        }

        #[tokio::test]
        async fn locked_rotation_with_recovery_session_locks_the_previous_epoch() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            set_state(&pool, user, "Locked").await;

            // A v2 primary epoch in `locked` with one active device (§3.7, D41).
            let previous = Uuid::now_v7();
            let previous_device = Uuid::now_v7();
            let previous_identity = Signer::new(0x36);
            let previous_device_key = Uuid::now_v7();
            let now = OffsetDateTime::now_utc();
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_e2e_key_epochs_v2
                    (user_uuid, key_epoch_id, status, is_primary,
                     epoch_account_identity_public_key_base64_url,
                     epoch_account_identity_ml_dsa65_public_key_base64_url,
                     last_backup_revision, last_recovery_revision, created_at, updated_at)
                VALUES ($1, $2, 'locked', true, $3, $4, 1, 0, $5, $5)
                "#,
            )
            .bind(user)
            .bind(previous)
            .bind(previous_identity.ed_public())
            .bind(previous_identity.ml_public())
            .bind(now)
            .execute(&pool)
            .await
            .expect("previous epoch");
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_device_keys_v2
                    (user_uuid, key_epoch_id, device_uuid, device_key_id, status,
                     bundle_revision, bundle_canonical_json,
                     account_identity_ed25519_public_key_base64_url,
                     account_identity_ml_dsa65_public_key_base64_url,
                     created_at, updated_at, last_seen_at)
                VALUES ($1, $2, $3, $4, 'active', 1, $5, $6, $7, $8, $8, $8)
                "#,
            )
            .bind(user)
            .bind(previous)
            .bind(previous_device)
            .bind(previous_device_key)
            .bind(r#"{"deviceUuid":"previous"}"#)
            .bind(previous_identity.ed_public())
            .bind(previous_identity.ml_public())
            .bind(now)
            .execute(&pool)
            .await
            .expect("previous device");

            let session = Uuid::now_v7();
            let epoch = Uuid::now_v7();
            let mut request = epoch_request(
                user,
                epoch,
                Uuid::now_v7(),
                &Signer::new(0x37),
                &Signer::new(0x47),
                Uuid::now_v7(),
            );
            request["accountRecoverySessionId"] = json!(session.to_string());
            let router = router(pool.clone(), None, recovery_gate(user, session));

            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&request)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(account_state(&pool, user).await, "ActiveNewEpoch");

            let previous_row: (String, bool) = sqlx::query_as(
                "SELECT status, is_primary FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1 AND key_epoch_id = $2",
            )
            .bind(user)
            .bind(previous)
            .fetch_one(&pool)
            .await
            .expect("previous epoch row");
            assert_eq!(previous_row.0, "locked");
            assert!(!previous_row.1, "the previous epoch is no longer primary");
            assert_eq!(
                device_status(&pool, user, previous, previous_device).await,
                "revoked"
            );
            let (new_status, new_primary): (String, bool) = sqlx::query_as(
                "SELECT status, is_primary FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1 AND key_epoch_id = $2",
            )
            .bind(user)
            .bind(epoch)
            .fetch_one(&pool)
            .await
            .expect("new epoch row");
            assert_eq!((new_status.as_str(), new_primary), ("active", true));

            cleanup(&pool, user).await;
        }

        // ── 6. Pending bundle → approve → active (§3.4/D30) ────────────────────

        #[tokio::test]
        async fn pending_bundle_goes_active_only_after_an_active_device_approves() {
            if skip_or() {
                return;
            }
            let pool = connect().await;
            let user = Uuid::now_v7();
            cleanup(&pool, user).await;
            set_state(&pool, user, "Active").await;

            let epoch = Uuid::now_v7();
            let genesis_device = Uuid::now_v7();
            let new_device = Uuid::now_v7();
            let identity = Signer::new(0x38);
            let genesis_signer = Signer::new(0x48);
            let new_signer = Signer::new(0x58);
            let mut request = epoch_request(
                user,
                epoch,
                genesis_device,
                &identity,
                &genesis_signer,
                Uuid::now_v7(),
            );
            request["stepUpToken"] = json!("step-up-token");
            let router = router(pool.clone(), step_up_gate(user, true), None);
            let (status, body) =
                send_json(&router, Method::POST, EPOCHS_PATH, user, Some(&request)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

            let bundle_path =
                format!("/api/messaging/e2e/epochs/{epoch}/devices/{new_device}/bundle");
            let approve_path =
                format!("/api/messaging/e2e/epochs/{epoch}/devices/{new_device}/approve");

            // Pending enrollment: only `deviceSignature`, no `accountIdentity`.
            let pending = device_bundle(user, new_device, epoch, &new_signer, None);
            let (status, body) =
                send_json(&router, Method::PUT, &bundle_path, user, Some(&pending)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(
                device_status(&pool, user, epoch, new_device).await,
                "pending"
            );

            // An active bundle before the approve row exists is refused and the
            // row stays pending (no server-side TOFU; D30).
            let active = device_bundle(user, new_device, epoch, &new_signer, Some(&identity));
            let (status, body) =
                send_json(&router, Method::PUT, &bundle_path, user, Some(&active)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(
                device_status(&pool, user, epoch, new_device).await,
                "pending"
            );
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_device_approvals_v2 WHERE user_uuid = $1",
                    user,
                )
                .await,
                0
            );

            // Approve from the same-epoch active genesis device.
            let approve = approve_request(
                user,
                epoch,
                genesis_device,
                &genesis_signer,
                new_device,
                &new_signer,
            );
            let (status, body) =
                send_json(&router, Method::POST, &approve_path, user, Some(&approve)).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["deviceUuid"], new_device.to_string());
            let approval_row: (Uuid, i64) = sqlx::query_as(
                r#"
                SELECT device_key_id, count(*) OVER ()
                FROM flora_core.user_device_approvals_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                "#,
            )
            .bind(user)
            .bind(epoch)
            .bind(new_device)
            .fetch_one(&pool)
            .await
            .expect("approval row");
            assert_eq!(approval_row.0, device_key_id_v2(&user, &new_device, &epoch));
            assert_eq!(approval_row.1, 1);

            // The active bundle publishes byte-exactly once the approve exists.
            let (status, body) =
                send_json(&router, Method::PUT, &bundle_path, user, Some(&active)).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(
                device_status(&pool, user, epoch, new_device).await,
                "active"
            );
            let stored: (i64, String) = sqlx::query_as(
                "SELECT bundle_revision, bundle_canonical_json FROM flora_core.user_device_keys_v2 WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3",
            )
            .bind(user)
            .bind(epoch)
            .bind(new_device)
            .fetch_one(&pool)
            .await
            .expect("active device row");
            assert_eq!(stored.0, 1, "pending -> active keeps the revision (D30)");
            assert_eq!(stored.1, canonical(&active));

            // Repeat approve follows `AlreadyActive`: `200` and no second record.
            let (status, _) =
                send_json(&router, Method::POST, &approve_path, user, Some(&approve)).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                count(
                    &pool,
                    "SELECT count(*) FROM flora_core.user_device_approvals_v2 WHERE user_uuid = $1",
                    user,
                )
                .await,
                1
            );

            cleanup(&pool, user).await;
        }

        /// The fixture itself is checked against the production validators on every
        /// machine: the v2 field set deserializes, both bundle signatures verify,
        /// the account binding matches the requested identity, the backup AAD/header
        /// pass and the approve fixture signs the exact §3.4 payload. This is the
        /// part of `FCS2-3a-1b` that runs without PostgreSQL.
        #[test]
        fn epoch_fixture_passes_the_v2_bundle_and_backup_validators() {
            let user = Uuid::from_u128(0xf1c2_0000_0000_0001);
            let epoch = Uuid::from_u128(0xf1c2_0000_0000_0002);
            let device = Uuid::from_u128(0xf1c2_0000_0000_0003);
            let identity = Signer::new(0x39);
            let device_signer = Signer::new(0x49);
            let request = epoch_request(
                user,
                epoch,
                device,
                &identity,
                &device_signer,
                Uuid::from_u128(0xf1c2_0000_0000_0004),
            );

            let dto: CreateEpochV2RequestDto =
                serde_json::from_value(request.clone()).expect("v2 field set");
            assert_eq!(dto.new_key_epoch_id, epoch);
            assert_eq!(
                dto.new_device_key_id,
                device_key_id_v2(&user, &device, &epoch)
            );
            assert_eq!(
                dto.new_epoch_account_identity_public_key_base64_url,
                identity.ed_public()
            );
            assert_eq!(
                dto.new_epoch_account_identity_ml_dsa65_public_key_base64_url,
                identity.ml_public()
            );

            let verified = verify_active_device_bundle_v2(&request["newDeviceKeyBundle"])
                .expect("active bundle");
            assert_eq!(verified.user_uuid, user);
            assert_eq!(verified.device_uuid, device);
            assert_eq!(verified.key_epoch_id, epoch);
            assert_eq!(verified.device_key_id, dto.new_device_key_id);
            assert_eq!(verified.bundle_revision, 1);
            let identity_ed25519 =
                decode_base64url_strict_v2(&identity.ed_public()).expect("ed25519 half");
            assert_eq!(
                verified.account_identity_ed25519_public_key.as_slice(),
                identity_ed25519.as_slice()
            );
            assert_eq!(
                verified.account_identity_ml_dsa_65_public_key,
                decode_base64url_strict_v2(&identity.ml_public()).expect("ml-dsa half")
            );

            let backup = &dto.key_backup;
            backup_aad_v2(&BackupAadInputV2 {
                user_uuid: &backup.user_uuid.to_string(),
                backup_revision: backup.backup_revision,
                backup_key_id: &backup.backup_key_id.to_string(),
                primary_key_epoch_id: &backup.primary_key_epoch_id.to_string(),
                epoch_set_revision: backup.epoch_set_revision,
                epoch_set_hash_base64_url: &backup.epoch_set_hash_base64_url,
                kdf: BackupKdfParamsV2 {
                    name: &backup.kdf.name,
                    memory_kib: u32::try_from(backup.kdf.memory_ki_b).expect("memory"),
                    iterations: u32::try_from(backup.kdf.iterations).expect("iterations"),
                    parallelism: u32::try_from(backup.kdf.parallelism).expect("parallelism"),
                    salt_base64_url: &backup.kdf.salt_base64_url,
                },
                aead_name: &backup.aead.name,
            })
            .expect("backup AAD");

            // The approve fixture signs the exact §3.4 payload with the approving
            // device key; the signature must verify against its stored bundle keys.
            let approving = Uuid::from_u128(0xf1c2_0000_0000_0005);
            let new_device = Uuid::from_u128(0xf1c2_0000_0000_0006);
            let new_signer = Signer::new(0x59);
            let approve = approve_request(
                user,
                epoch,
                approving,
                &device_signer,
                new_device,
                &new_signer,
            );
            let payload = approve_payload(
                user,
                epoch,
                approving,
                new_device,
                device_key_id_v2(&user, &new_device, &epoch),
                &new_signer,
            );
            let approving_ed25519: [u8; 32] =
                decode_base64url_strict_v2(&device_signer.ed_public())
                    .expect("approving ed25519 key")
                    .try_into()
                    .expect("32 bytes");
            let approving_ml_dsa = decode_base64url_strict_v2(&device_signer.ml_public())
                .expect("approving ml-dsa key");
            let signature_ed25519: [u8; 64] = decode_base64url_strict_v2(
                approve["approvalSignatureBase64Url"]
                    .as_str()
                    .expect("ed25519 signature"),
            )
            .expect("ed25519 signature bytes")
            .try_into()
            .expect("64 bytes");
            let signature_ml_dsa = decode_base64url_strict_v2(
                approve["approvalMlDsa65SignatureBase64Url"]
                    .as_str()
                    .expect("ml-dsa signature"),
            )
            .expect("ml-dsa signature bytes");
            verify_hybrid_signature_v2(
                &approving_ed25519,
                &approving_ml_dsa,
                payload.as_bytes(),
                &signature_ed25519,
                &signature_ml_dsa,
            )
            .expect("approve signature");
        }
    }
}

#[cfg(test)]
mod write_limit_tests {
    use super::*;

    use http_body_util::BodyExt;
    use tower::util::ServiceExt;
    use uuid::Uuid;

    fn app(limiter: Arc<FixedWindowLimiter>) -> Router {
        Router::new()
            .route(
                "/api/messaging/groups",
                post(|| async { "ok" }).get(|| async { "list" }),
            )
            .layer(axum::middleware::from_fn_with_state(
                limiter,
                limit_messaging_writes,
            ))
    }

    async fn send(router: &Router, method: Method, uri: &str) -> StatusCode {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .expect("request");
        request
            .extensions_mut()
            .insert(CurrentUser(Uuid::from_u128(7)));
        let response = router.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let _ = response.into_body().collect().await;
        status
    }

    #[tokio::test]
    async fn authenticated_mutations_are_rate_limited_but_reads_pass() {
        let router = app(Arc::new(FixedWindowLimiter::new(
            2,
            std::time::Duration::from_secs(60),
        )));
        assert_eq!(
            send(&router, Method::POST, "/api/messaging/groups").await,
            StatusCode::OK
        );
        assert_eq!(
            send(&router, Method::POST, "/api/messaging/groups").await,
            StatusCode::OK
        );
        assert_eq!(
            send(&router, Method::POST, "/api/messaging/groups").await,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            send(&router, Method::GET, "/api/messaging/groups").await,
            StatusCode::OK
        );
    }
}
