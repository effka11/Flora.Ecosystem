//! Multipart upload + bytea GET for image/voice/video assets.

use axum::Json;
use axum::extract::{Extension, Multipart, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use uuid::Uuid;

#[cfg(feature = "fcs2")]
use flora_messaging_contracts::{MediaEncryptionDescriptorV2Dto, MediaKindV2Dto};

use crate::application::AssetError;
#[cfg(feature = "fcs2")]
use crate::application::{MediaV2Upload, empty_media_message};
use crate::http::rate_limit::client_ip_key;
use crate::http::{CurrentUser, MessagingState};

fn upload_rate_limited(
    state: &MessagingState,
    user: Uuid,
    headers: &HeaderMap,
) -> Option<Response> {
    let ip = client_ip_key(headers);
    let key = format!("upload:{ip}:{user}");
    if state.upload_limiter.check_and_increment(&key) {
        return None;
    }
    Some(StatusCode::TOO_MANY_REQUESTS.into_response())
}

pub async fn upload_image(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    if let Some(response) = upload_rate_limited(&state, user.0, &headers) {
        return response;
    }
    match parse_image_upload(user.0, multipart).await {
        Ok(input) => match state
            .assets
            .upload_image(
                user.0,
                input.to_user_uuid,
                input.content_type.as_deref(),
                input.file_content_type.as_deref(),
                &input.bytes,
            )
            .await
        {
            Ok(dto) => Json(dto).into_response(),
            Err(e) => asset_err(e),
        },
        Err(resp) => resp,
    }
}

pub async fn upload_voice(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    if let Some(response) = upload_rate_limited(&state, user.0, &headers) {
        return response;
    }
    match parse_voice_upload(user.0, multipart).await {
        Ok(input) => match state
            .assets
            .upload_voice(
                user.0,
                input.to_user_uuid,
                input.duration_ms,
                input.file_content_type.as_deref(),
                &input.bytes,
            )
            .await
        {
            Ok(dto) => Json(dto).into_response(),
            Err(e) => asset_err(e),
        },
        Err(resp) => resp,
    }
}

pub async fn upload_video(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    if let Some(response) = upload_rate_limited(&state, user.0, &headers) {
        return response;
    }
    match parse_video_upload(user.0, multipart).await {
        Ok(input) => match state
            .assets
            .upload_video(
                user.0,
                input.to_user_uuid,
                input.duration_ms,
                input.content_type.as_deref(),
                input.file_content_type.as_deref(),
                &input.bytes,
            )
            .await
        {
            Ok(dto) => Json(dto).into_response(),
            Err(e) => asset_err(e),
        },
        Err(resp) => resp,
    }
}

/// §11 v2 media upload (`fcs2` profile only): opaque encrypted stream plus the
/// server-visible `encryption` descriptor.
#[cfg(feature = "fcs2")]
pub async fn upload_media_v2(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    if let Some(response) = upload_rate_limited(&state, user.0, &headers) {
        return response;
    }
    match parse_media_v2_upload(multipart).await {
        Ok(input) => match state
            .assets
            .upload_media_v2(
                user.0,
                MediaV2Upload {
                    kind: input.kind,
                    to_user_uuid: input.to_user_uuid,
                    descriptor: &input.descriptor,
                    bytes: &input.bytes,
                    duration_ms: input.duration_ms,
                    content_type: input.content_type.as_deref(),
                    file_content_type: input.file_content_type.as_deref(),
                },
            )
            .await
        {
            Ok(dto) => Json(dto).into_response(),
            Err(e) => asset_err(e),
        },
        Err(resp) => resp,
    }
}

pub async fn upload_group_image(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    if let Some(response) = upload_rate_limited(&state, user.0, &headers) {
        return response;
    }
    match parse_group_image_upload(multipart).await {
        Ok(input) => match state
            .assets
            .upload_group_image(
                user.0,
                conversation_uuid,
                input.content_type.as_deref(),
                input.file_content_type.as_deref(),
                &input.bytes,
            )
            .await
        {
            Ok(dto) => Json(dto).into_response(),
            Err(e) => asset_err(e),
        },
        Err(resp) => resp,
    }
}

pub async fn upload_group_voice(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(conversation_uuid): Path<Uuid>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    if let Some(response) = upload_rate_limited(&state, user.0, &headers) {
        return response;
    }
    match parse_group_voice_upload(multipart).await {
        Ok(input) => match state
            .assets
            .upload_group_voice(
                user.0,
                conversation_uuid,
                input.duration_ms,
                input.file_content_type.as_deref(),
                &input.bytes,
            )
            .await
        {
            Ok(dto) => Json(dto).into_response(),
            Err(e) => asset_err(e),
        },
        Err(resp) => resp,
    }
}

pub async fn get_image(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(asset_uuid): Path<Uuid>,
) -> Response {
    match state.assets.get_image(user.0, asset_uuid).await {
        Ok(blob) => {
            image_video_blob_response(blob.bytes, &blob.content_type, "X-Flora-Image-Content-Type")
        }
        Err(e) => asset_err(e),
    }
}

pub async fn get_voice(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(asset_uuid): Path<Uuid>,
) -> Response {
    match state.assets.get_voice(user.0, asset_uuid).await {
        Ok(blob) => voice_blob_response(
            blob.bytes,
            &blob.content_type,
            blob.duration_ms.unwrap_or(0),
        ),
        Err(e) => asset_err(e),
    }
}

pub async fn get_video(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(asset_uuid): Path<Uuid>,
) -> Response {
    match state.assets.get_video(user.0, asset_uuid).await {
        Ok(blob) => {
            image_video_blob_response(blob.bytes, &blob.content_type, "X-Flora-Video-Content-Type")
        }
        Err(e) => asset_err(e),
    }
}

struct UploadInput {
    to_user_uuid: Uuid,
    content_type: Option<String>,
    file_content_type: Option<String>,
    duration_ms: i32,
    bytes: Vec<u8>,
}

struct GroupUploadInput {
    content_type: Option<String>,
    file_content_type: Option<String>,
    duration_ms: i32,
    bytes: Vec<u8>,
}

async fn parse_group_image_upload(mut multipart: Multipart) -> Result<GroupUploadInput, Response> {
    let mut content_type = None;
    let mut file_content_type = None;
    let mut bytes = None;

    while let Some(field) = multipart.next_field().await.map_err(multipart_bad)? {
        match field.name().unwrap_or("") {
            "contentType" => content_type = Some(field_text(field).await?),
            "file" => {
                file_content_type = field.content_type().map(|m| m.to_string());
                bytes = Some(field_bytes(field).await?);
            }
            _ => {
                let _ = field.bytes().await;
            }
        }
    }

    let Some(bytes) = bytes else {
        return Err(bad_request("Файл фото пуст."));
    };
    Ok(GroupUploadInput {
        content_type,
        file_content_type,
        duration_ms: 0,
        bytes,
    })
}

async fn parse_group_voice_upload(mut multipart: Multipart) -> Result<GroupUploadInput, Response> {
    let mut duration_ms = 0;
    let mut file_content_type = None;
    let mut bytes = None;

    while let Some(field) = multipart.next_field().await.map_err(multipart_bad)? {
        match field.name().unwrap_or("") {
            "durationMs" => {
                let t = field_text(field).await?;
                duration_ms = t.parse().unwrap_or(0);
            }
            "file" => {
                file_content_type = field.content_type().map(|m| m.to_string());
                bytes = Some(field_bytes(field).await?);
            }
            _ => {
                let _ = field.bytes().await;
            }
        }
    }

    let Some(bytes) = bytes else {
        return Err(bad_request("Файл голосового сообщения пуст."));
    };
    Ok(GroupUploadInput {
        content_type: None,
        file_content_type,
        duration_ms,
        bytes,
    })
}

async fn parse_image_upload(user: Uuid, mut multipart: Multipart) -> Result<UploadInput, Response> {
    let mut to_user_uuid = None;
    let mut content_type = None;
    let mut file_content_type = None;
    let mut bytes = None;

    while let Some(field) = multipart.next_field().await.map_err(multipart_bad)? {
        match field.name().unwrap_or("") {
            "toUserUuid" => {
                to_user_uuid = Some(parse_uuid_field(field, "toUserUuid").await?);
            }
            "contentType" => content_type = Some(field_text(field).await?),
            "file" => {
                file_content_type = field.content_type().map(|m| m.to_string());
                bytes = Some(field_bytes(field).await?);
            }
            _ => {
                let _ = field.bytes().await;
            }
        }
    }

    let Some(to_user_uuid) = to_user_uuid else {
        return Err(bad_request("toUserUuid обязателен."));
    };
    let Some(bytes) = bytes else {
        return Err(bad_request("Файл фото пуст."));
    };
    let _ = user;
    Ok(UploadInput {
        to_user_uuid,
        content_type,
        file_content_type,
        duration_ms: 0,
        bytes,
    })
}

async fn parse_voice_upload(user: Uuid, mut multipart: Multipart) -> Result<UploadInput, Response> {
    let mut to_user_uuid = None;
    let mut duration_ms = 0;
    let mut file_content_type = None;
    let mut bytes = None;

    while let Some(field) = multipart.next_field().await.map_err(multipart_bad)? {
        match field.name().unwrap_or("") {
            "toUserUuid" => {
                to_user_uuid = Some(parse_uuid_field(field, "toUserUuid").await?);
            }
            "durationMs" => {
                let t = field_text(field).await?;
                duration_ms = t.parse().unwrap_or(0);
            }
            "file" => {
                file_content_type = field.content_type().map(|m| m.to_string());
                bytes = Some(field_bytes(field).await?);
            }
            _ => {
                let _ = field.bytes().await;
            }
        }
    }

    let Some(to_user_uuid) = to_user_uuid else {
        return Err(bad_request("toUserUuid обязателен."));
    };
    let Some(bytes) = bytes else {
        return Err(bad_request("Файл голосового сообщения пуст."));
    };
    let _ = user;
    Ok(UploadInput {
        to_user_uuid,
        content_type: None,
        file_content_type,
        duration_ms,
        bytes,
    })
}

async fn parse_video_upload(user: Uuid, mut multipart: Multipart) -> Result<UploadInput, Response> {
    let mut to_user_uuid = None;
    let mut content_type = None;
    let mut file_content_type = None;
    let mut duration_ms = 0;
    let mut bytes = None;

    while let Some(field) = multipart.next_field().await.map_err(multipart_bad)? {
        match field.name().unwrap_or("") {
            "toUserUuid" => {
                to_user_uuid = Some(parse_uuid_field(field, "toUserUuid").await?);
            }
            "contentType" => content_type = Some(field_text(field).await?),
            "durationMs" => {
                let t = field_text(field).await?;
                duration_ms = t.parse().unwrap_or(0);
            }
            "file" => {
                file_content_type = field.content_type().map(|m| m.to_string());
                bytes = Some(field_bytes(field).await?);
            }
            _ => {
                let _ = field.bytes().await;
            }
        }
    }

    let Some(to_user_uuid) = to_user_uuid else {
        return Err(bad_request("toUserUuid обязателен."));
    };
    let Some(bytes) = bytes else {
        return Err(bad_request("Файл видео пуст."));
    };
    let _ = user;
    Ok(UploadInput {
        to_user_uuid,
        content_type,
        file_content_type,
        duration_ms,
        bytes,
    })
}

#[cfg(feature = "fcs2")]
struct MediaV2UploadInput {
    kind: MediaKindV2Dto,
    to_user_uuid: Uuid,
    descriptor: MediaEncryptionDescriptorV2Dto,
    duration_ms: Option<i32>,
    content_type: Option<String>,
    file_content_type: Option<String>,
    bytes: Vec<u8>,
}

#[cfg(feature = "fcs2")]
async fn parse_media_v2_upload(mut multipart: Multipart) -> Result<MediaV2UploadInput, Response> {
    let mut kind = None;
    let mut to_user_uuid = None;
    let mut descriptor = None;
    let mut duration_ms = None;
    let mut content_type = None;
    let mut file_content_type = None;
    let mut bytes = None;

    while let Some(field) = multipart.next_field().await.map_err(multipart_bad)? {
        match field.name().unwrap_or("") {
            "kind" => {
                let raw = field_text(field).await?;
                kind = Some(match raw.trim() {
                    "image" => MediaKindV2Dto::Image,
                    "voice" => MediaKindV2Dto::Voice,
                    "video" => MediaKindV2Dto::Video,
                    _ => return Err(bad_request("Некорректный тип медиа.")),
                });
            }
            "toUserUuid" => {
                to_user_uuid = Some(parse_uuid_field(field, "toUserUuid").await?);
            }
            "encryption" => {
                let raw = field_text(field).await?;
                descriptor = Some(
                    serde_json::from_str::<MediaEncryptionDescriptorV2Dto>(&raw)
                        .map_err(|_| bad_request("Некорректный блок шифрования медиа."))?,
                );
            }
            "durationMs" => {
                let raw = field_text(field).await?;
                duration_ms = Some(raw.trim().parse::<i32>().unwrap_or(0));
            }
            "contentType" => content_type = Some(field_text(field).await?),
            "file" => {
                file_content_type = field.content_type().map(|m| m.to_string());
                bytes = Some(field_bytes(field).await?);
            }
            _ => {
                let _ = field.bytes().await;
            }
        }
    }

    let Some(kind) = kind else {
        return Err(bad_request("Тип медиа обязателен."));
    };
    let Some(to_user_uuid) = to_user_uuid else {
        return Err(bad_request("toUserUuid обязателен."));
    };
    let Some(descriptor) = descriptor else {
        return Err(bad_request("Блок шифрования медиа обязателен."));
    };
    let Some(bytes) = bytes else {
        return Err(bad_request(empty_media_message(kind)));
    };
    Ok(MediaV2UploadInput {
        kind,
        to_user_uuid,
        descriptor,
        duration_ms,
        content_type,
        file_content_type,
        bytes,
    })
}

fn image_video_blob_response(
    bytes: Vec<u8>,
    content_type: &str,
    type_header: &'static str,
) -> Response {
    let mut headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(content_type) {
        headers.insert(type_header, v);
    }
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    harden_private_blob_headers(&mut headers);
    (StatusCode::OK, headers, bytes).into_response()
}

fn voice_blob_response(bytes: Vec<u8>, content_type: &str, duration_ms: i32) -> Response {
    let mut headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(content_type) {
        headers.insert("X-Flora-Voice-Content-Type", v);
    }
    if let Ok(v) = HeaderValue::from_str(&duration_ms.to_string()) {
        headers.insert("X-Flora-Voice-Duration-Ms", v);
    }
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    harden_private_blob_headers(&mut headers);
    (StatusCode::OK, headers, bytes).into_response()
}

fn harden_private_blob_headers(headers: &mut HeaderMap) {
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, max-age=0"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // ADR-10 media hardening: chat assets are ciphertext, never inline content.
    // `attachment` keeps a mistaken navigation from rendering the blob, the
    // sandboxed CSP is inert on a fetch body but holds if it is ever framed, and
    // `no-referrer` keeps the asset URL out of outbound requests.
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; frame-ancestors 'none'"),
    );
}

fn asset_err(err: AssetError) -> Response {
    match err {
        AssetError::BadRequest(msg) => bad_request(&msg).into_response(),
        AssetError::NotFound(msg) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        AssetError::Forbidden => StatusCode::FORBIDDEN.into_response(),
        AssetError::Internal(e) => crate::http::internal(e),
    }
}

fn bad_request(msg: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({ "error": msg })),
    )
        .into_response()
}

fn multipart_bad(e: axum::extract::multipart::MultipartError) -> Response {
    bad_request(&e.to_string())
}

async fn field_text(field: axum::extract::multipart::Field<'_>) -> Result<String, Response> {
    field.text().await.map_err(|e| bad_request(&e.to_string()))
}

async fn field_bytes(field: axum::extract::multipart::Field<'_>) -> Result<Vec<u8>, Response> {
    field
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| bad_request(&e.to_string()))
}

async fn parse_uuid_field(
    field: axum::extract::multipart::Field<'_>,
    name: &str,
) -> Result<Uuid, Response> {
    let text = field_text(field).await?;
    Uuid::parse_str(text.trim()).map_err(|_| bad_request(&format!("Некорректный {name}.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_media_blobs_are_attachments_with_a_sandboxed_policy() {
        let response =
            image_video_blob_response(vec![1, 2, 3], "image/jpeg", "X-Flora-Image-Content-Type");
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(
            headers.get(header::CONTENT_TYPE).expect("content type"),
            "application/octet-stream",
            "the body is ciphertext, never an inline image"
        );
        assert_eq!(
            headers
                .get("x-flora-image-content-type")
                .expect("side header"),
            "image/jpeg"
        );
        assert_eq!(
            headers
                .get(header::CONTENT_DISPOSITION)
                .expect("disposition"),
            "attachment"
        );
        assert_eq!(
            headers.get(header::REFERRER_POLICY).expect("referrer"),
            "no-referrer"
        );
        assert_eq!(
            headers.get(header::CONTENT_SECURITY_POLICY).expect("csp"),
            "sandbox; frame-ancestors 'none'"
        );
        assert_eq!(
            headers
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .expect("nosniff"),
            "nosniff"
        );
        assert_eq!(
            headers.get(header::CACHE_CONTROL).expect("cache"),
            "private, no-store, max-age=0"
        );
    }

    #[test]
    fn voice_blobs_keep_duration_and_container_in_side_headers() {
        let response = voice_blob_response(vec![1], "audio/webm", 1_500);
        let headers = response.headers();
        assert_eq!(
            headers
                .get("x-flora-voice-content-type")
                .expect("side header"),
            "audio/webm"
        );
        assert_eq!(
            headers.get("x-flora-voice-duration-ms").expect("duration"),
            "1500"
        );
        assert_eq!(
            headers
                .get(header::CONTENT_DISPOSITION)
                .expect("disposition"),
            "attachment"
        );
    }

    #[test]
    fn an_invalid_container_header_is_dropped_instead_of_echoed() {
        let response =
            image_video_blob_response(vec![1], "bad\r\ntype", "X-Flora-Video-Content-Type");
        assert!(
            response
                .headers()
                .get("x-flora-video-content-type")
                .is_none()
        );
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .expect("content type"),
            "application/octet-stream"
        );
    }
}
