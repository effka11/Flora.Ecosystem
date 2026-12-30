//! HTTP `/api/music/*` — Фаза 1. Auth: `Extension<CurrentUser>` от flora-social.

mod account_block;
mod byte_range;
pub mod rate_limit;
mod uploads;

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Extension, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use crate::application::artists::{ArtistError, ArtistService};
use crate::application::flow::FlowService;
use crate::application::genres::GenreService;
use crate::application::playlists::{CreatePlaylistError, DeletePlaylistError, PlaylistService};
use crate::application::tracks::TrackService;
use crate::application::upload::UploadService;
use crate::application::upload_validation::{
    canonical_audio_content_type, canonical_cover_content_type,
};
use crate::http::byte_range::{ByteRange, parse_single_bytes_range};
use crate::http::rate_limit::{FixedWindowLimiter, client_ip_key};
use flora_music_contracts::CreateMusicPlaylistBody;
use flora_users_contracts::AccountSanctionStatus;

/// ~77 MiB — паритет с C# RequestSizeLimit (70 audio + 5 cover + buffer).
const MUSIC_BODY_LIMIT: usize = 77 * 1024 * 1024;

#[derive(Clone)]
pub struct MusicState {
    pub tracks: Arc<TrackService>,
    pub playlists: Arc<PlaylistService>,
    pub genres: Arc<GenreService>,
    pub artists: Arc<ArtistService>,
    pub flow: Arc<FlowService>,
    pub uploads: Arc<UploadService>,
    pub upload_limiter: Arc<FixedWindowLimiter>,
    /// Bounds authenticated music mutations per client IP+user.
    pub write_limiter: Arc<FixedWindowLimiter>,
}

/// Пользователь из JWT (внедряет flora-social middleware).
#[derive(Clone, Copy, Debug)]
pub struct CurrentUser(pub Uuid);

pub fn router(state: MusicState, account_status: Arc<dyn AccountSanctionStatus>) -> Router {
    let router = Router::new()
        .route("/api/music/genres", get(get_genres))
        .route("/api/music/genres/{genre_id}", get(get_genre_page))
        .route("/api/music/tracks/library", get(get_library))
        .route("/api/music/tracks/search", get(search_tracks))
        .route(
            "/api/music/tracks/platform",
            get(get_platform).post(uploads::upload_platform),
        )
        .route("/api/music/tracks/self", post(uploads::upload_personal))
        .route("/api/music/flow", get(get_flow))
        .route(
            "/api/music/playlists",
            get(get_playlists).post(create_playlist),
        )
        .route(
            "/api/music/playlists/{playlist_id}",
            get(get_playlist).delete(delete_playlist),
        )
        .route(
            "/api/music/artists",
            get(get_artists).post(uploads::create_artist),
        )
        .route("/api/music/artists/search", get(search_artists))
        .route("/api/music/artists/{artist_uuid}", get(get_artist))
        .route(
            "/api/music/artists/{artist_uuid}/cover",
            get(get_artist_cover),
        )
        .route(
            "/api/music/artists/{artist_uuid}/tracks",
            get(get_artist_tracks),
        )
        .route("/api/music/tracks/{track_uuid}/audio", get(get_track_audio))
        .route("/api/music/tracks/{track_uuid}/cover", get(get_track_cover))
        .route("/api/music/tracks/{track_uuid}", delete(delete_track))
        .route(
            "/api/music/tracks/{track_uuid}/favorite",
            post(add_favorite).delete(remove_favorite),
        )
        .route(
            "/api/music/tracks/{track_uuid}/not-interested",
            post(dismiss_track).delete(undismiss_track),
        )
        .layer(DefaultBodyLimit::max(MUSIC_BODY_LIMIT))
        .with_state(state);
    account_block::write_gate(router, account_status)
}

/// per-IP+user потолок для аутентифицированных мутаций (`write_limiter`).
fn mutation_limited(state: &MusicState, headers: &HeaderMap, user: Uuid) -> bool {
    let ip = client_ip_key(headers);
    !state
        .write_limiter
        .check_and_increment(&format!("write:{ip}:{user}"))
}

/// §User Controls (FIRA-M): «не интересно» — трек больше не попадает в Поток.
async fn dismiss_track(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(track_uuid): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    if mutation_limited(&state, &headers, user.0) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match state.flow.dismiss_track(user.0, track_uuid).await {
        Ok(true) => Json(serde_json::json!({ "notInterested": true })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Трек не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn undismiss_track(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(track_uuid): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    if mutation_limited(&state, &headers, user.0) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match state.flow.undismiss_track(user.0, track_uuid).await {
        Ok(_) => Json(serde_json::json!({ "notInterested": false })).into_response(),
        Err(e) => internal(e),
    }
}

async fn get_library(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    match state.tracks.list_library(user.0).await {
        Ok(tracks) => Json(tracks).into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Debug, Deserialize)]
struct SearchTracksQuery {
    q: Option<String>,
    #[serde(default)]
    skip: i32,
    #[serde(default = "default_search_take")]
    take: i32,
}

fn default_search_take() -> i32 {
    20
}

async fn search_tracks(
    State(state): State<MusicState>,
    Extension(_user): Extension<CurrentUser>,
    Query(q): Query<SearchTracksQuery>,
) -> Response {
    match state
        .tracks
        .search(q.q.as_deref().unwrap_or(""), q.skip, q.take)
        .await
    {
        Ok(tracks) => Json(tracks).into_response(),
        Err(e) => internal(e),
    }
}

async fn get_platform(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    match state.tracks.list_platform(user.0).await {
        Ok(tracks) => Json(tracks).into_response(),
        Err(e) => internal(e),
    }
}

async fn get_genres(
    State(state): State<MusicState>,
    Extension(_user): Extension<CurrentUser>,
) -> Response {
    match state.genres.catalog().await {
        Ok(catalog) => Json(catalog).into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenrePageQuery {
    subgenre_id: Option<String>,
}

async fn get_genre_page(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(genre_id): Path<String>,
    Query(q): Query<GenrePageQuery>,
) -> Response {
    match state
        .genres
        .page(user.0, &genre_id, q.subgenre_id.as_deref())
        .await
    {
        Ok(Some(page)) => Json(page).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Жанр не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn get_playlists(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    match state.playlists.list(user.0).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => internal(e),
    }
}

async fn get_playlist(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(playlist_id): Path<String>,
) -> Response {
    match state.playlists.get(user.0, &playlist_id).await {
        Ok(Some(detail)) => Json(detail).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Плейлист не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Debug, Deserialize)]
struct ArtistsQuery {
    #[serde(default = "default_artists_take")]
    take: i32,
}

fn default_artists_take() -> i32 {
    20
}

async fn get_artists(
    State(state): State<MusicState>,
    Extension(_user): Extension<CurrentUser>,
    Query(q): Query<ArtistsQuery>,
) -> Response {
    match state.artists.list_featured(q.take).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Debug, Deserialize)]
struct SearchArtistsQuery {
    q: Option<String>,
    #[serde(default = "default_search_limit")]
    limit: i32,
}

fn default_search_limit() -> i32 {
    10
}

async fn search_artists(
    State(state): State<MusicState>,
    Extension(_user): Extension<CurrentUser>,
    Query(q): Query<SearchArtistsQuery>,
) -> Response {
    match state
        .artists
        .search(q.q.as_deref().unwrap_or(""), q.limit)
        .await
    {
        Ok(list) => Json(list).into_response(),
        Err(ArtistError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(ArtistError::Db(e)) => internal(e),
    }
}

async fn get_artist(
    State(state): State<MusicState>,
    Extension(_user): Extension<CurrentUser>,
    Path(artist_uuid): Path<Uuid>,
) -> Response {
    match state.artists.get(artist_uuid).await {
        Ok(Some(detail)) => Json(detail).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Исполнитель не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn get_artist_cover(
    State(state): State<MusicState>,
    Extension(_user): Extension<CurrentUser>,
    Path(artist_uuid): Path<Uuid>,
) -> Response {
    match state.artists.get_cover(artist_uuid).await {
        Ok(Some(blob)) => media_response(blob.data, safe_cover_content_type(&blob.content_type)),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Обложка не найдена." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArtistTracksQuery {
    #[serde(default = "default_page")]
    page: i32,
    #[serde(default = "default_page_size")]
    page_size: i32,
}

fn default_page() -> i32 {
    1
}

fn default_page_size() -> i32 {
    50
}

async fn get_artist_tracks(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(artist_uuid): Path<Uuid>,
    Query(q): Query<ArtistTracksQuery>,
) -> Response {
    match state
        .artists
        .list_tracks(artist_uuid, user.0, q.page, q.page_size)
        .await
    {
        Ok(Some(page)) => Json(page).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Исполнитель не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FlowQuery {
    #[serde(default = "default_flow_take")]
    take: i32,
    #[serde(default)]
    exclude: Vec<Uuid>,
    genre_id: Option<String>,
    subgenre_id: Option<String>,
}

fn default_flow_take() -> i32 {
    20
}

async fn get_flow(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Query(q): Query<FlowQuery>,
) -> Response {
    if !valid_flow_scope(q.genre_id.as_deref()) || !valid_flow_scope(q.subgenre_id.as_deref()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Некорректный жанр." })),
        )
            .into_response();
    }
    match state
        .flow
        .get_wave(
            user.0,
            q.take,
            &q.exclude,
            q.genre_id.as_deref(),
            q.subgenre_id.as_deref(),
        )
        .await
    {
        Ok(wave) => Json(wave).into_response(),
        Err(e) => internal(e),
    }
}

/// Genre scope keys are short ASCII slugs; anything else never matches a
/// catalog row and would only create junk cache entries.
fn valid_flow_scope(value: Option<&str>) -> bool {
    match value {
        None => true,
        Some(raw) => {
            let trimmed = raw.trim();
            !trimmed.is_empty()
                && trimmed.len() <= 64
                && trimmed
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        }
    }
}

async fn add_favorite(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(track_uuid): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    if mutation_limited(&state, &headers, user.0) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match state.playlists.add_favorite(user.0, track_uuid).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Трек не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn remove_favorite(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(track_uuid): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    if mutation_limited(&state, &headers, user.0) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match state.playlists.remove_favorite(user.0, track_uuid).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Трек не в избранном." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn create_playlist(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    headers: HeaderMap,
    Json(body): Json<CreateMusicPlaylistBody>,
) -> Response {
    if mutation_limited(&state, &headers, user.0) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match state.playlists.create(user.0, body.title.as_deref()).await {
        Ok(dto) => Json(dto).into_response(),
        Err(CreatePlaylistError::Validation(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(CreatePlaylistError::Db(e)) => internal(e),
    }
}

async fn delete_playlist(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(playlist_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if mutation_limited(&state, &headers, user.0) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match state.playlists.delete(user.0, &playlist_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(DeletePlaylistError::Forbidden) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Системный плейлист нельзя удалить." })),
        )
            .into_response(),
        Err(DeletePlaylistError::NotFound) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Плейлист не найден." })),
        )
            .into_response(),
        Err(DeletePlaylistError::Db(e)) => internal(e),
    }
}

async fn delete_track(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(track_uuid): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    if mutation_limited(&state, &headers, user.0) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match state.tracks.delete(user.0, track_uuid).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Трек не найден." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn get_track_audio(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(track_uuid): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    let meta = match state.tracks.get_audio_meta(user.0, track_uuid).await {
        Ok(Some(meta)) => meta,
        Ok(None) => return track_not_found(),
        Err(e) => return internal(e),
    };
    let content_type = safe_audio_content_type(&meta.content_type);
    let range_hdr = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    match parse_single_bytes_range(range_hdr, meta.total_len) {
        Ok(None) => match state
            .tracks
            .get_audio_slice(user.0, track_uuid, 0, meta.total_len)
            .await
        {
            Ok(Some(data)) => {
                let mut res = media_response(data, content_type);
                res.headers_mut()
                    .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                res
            }
            Ok(None) => track_not_found(),
            Err(e) => internal(e),
        },
        Ok(Some(range)) => {
            let length = range.end - range.start + 1;
            match state
                .tracks
                .get_audio_slice(user.0, track_uuid, range.start, length)
                .await
            {
                Ok(Some(slice)) => {
                    partial_audio_response(slice, range, meta.total_len, content_type)
                }
                Ok(None) => track_not_found(),
                Err(e) => internal(e),
            }
        }
        Err(()) => range_not_satisfiable_audio_response(meta.total_len),
    }
}

fn track_not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "error": "Трек не найден." })),
    )
        .into_response()
}

async fn get_track_cover(
    State(state): State<MusicState>,
    Extension(user): Extension<CurrentUser>,
    Path(track_uuid): Path<Uuid>,
) -> Response {
    match state.tracks.get_cover(user.0, track_uuid).await {
        Ok(Some(blob)) => media_response(blob.data, safe_cover_content_type(&blob.content_type)),
        // C#: NotFound() без тела
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => internal(e),
    }
}

fn media_response(data: Vec<u8>, content_type: &str) -> Response {
    let mut res = Response::new(Body::from(data));
    *res.status_mut() = StatusCode::OK;
    if let Ok(v) = HeaderValue::from_str(content_type) {
        res.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    res.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    res
}

/// Stored covers may predate the raster allow-list; anything not allow-listed
/// is served as an opaque download instead of an inline-renderable type.
fn safe_cover_content_type(raw: &str) -> &'static str {
    canonical_cover_content_type(raw).unwrap_or("application/octet-stream")
}

/// Stored audio rows may carry a non-audio/legacy type; serve those opaque.
fn safe_audio_content_type(raw: &str) -> &'static str {
    canonical_audio_content_type(raw).unwrap_or("application/octet-stream")
}

/// Builds a `206 Partial Content` response for one already-sliced audio window.
fn partial_audio_response(
    slice: Vec<u8>,
    range: ByteRange,
    total: u64,
    content_type: &str,
) -> Response {
    let mut res = Response::new(Body::from(slice));
    *res.status_mut() = StatusCode::PARTIAL_CONTENT;
    if let Ok(v) = HeaderValue::from_str(content_type) {
        res.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    res.headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    res.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let content_range = format!("bytes {}-{}/{}", range.start, range.end, total);
    if let Ok(v) = HeaderValue::from_str(&content_range) {
        res.headers_mut().insert(header::CONTENT_RANGE, v);
    }
    res
}

fn range_not_satisfiable_audio_response(total: u64) -> Response {
    let mut res = Response::new(Body::empty());
    *res.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
    res.headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let content_range = format!("bytes */{total}");
    if let Ok(v) = HeaderValue::from_str(&content_range) {
        res.headers_mut().insert(header::CONTENT_RANGE, v);
    }
    res
}

fn internal(err: impl std::fmt::Display) -> Response {
    tracing::error!(error = %err, "music query failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::audio_search::AudioSearchHost;
    use crate::http::rate_limit::FixedWindowLimiter;
    use crate::infrastructure::MusicRepo;
    use crate::infrastructure::ffmpeg::{FfmpegMusicAudioTranscoder, MusicMediaOptions};
    use flora_users_contracts::BoxFuture;
    use std::time::Duration;
    use tower::ServiceExt;

    struct Unblocked;

    impl AccountSanctionStatus for Unblocked {
        fn is_blocked(&self, _user_uuid: Uuid) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async { Ok(false) })
        }

        fn blocked_among(&self, _user_uuids: &[Uuid]) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    fn test_state(limit: u32) -> MusicState {
        let pool = sqlx::PgPool::connect_lazy("postgres://unused@127.0.0.1:1/unused").unwrap();
        let repo = Arc::new(MusicRepo::new(pool));
        let audio = AudioSearchHost::new();
        let tracks = Arc::new(TrackService::new(repo.clone(), audio.clone()));
        let playlists = Arc::new(PlaylistService::new(repo.clone(), tracks.clone()));
        let genres = Arc::new(GenreService::new(repo.clone(), tracks.clone()));
        let artists = Arc::new(ArtistService::new(repo.clone(), tracks.clone()));
        let flow = Arc::new(FlowService::new(repo.clone(), tracks.clone()));
        let transcoder = Arc::new(FfmpegMusicAudioTranscoder::new(MusicMediaOptions::default()));
        let uploads = Arc::new(UploadService::new(repo, transcoder, audio));
        MusicState {
            tracks,
            playlists,
            genres,
            artists,
            flow,
            uploads,
            upload_limiter: Arc::new(FixedWindowLimiter::new(limit, Duration::from_secs(60))),
            write_limiter: crate::http::rate_limit::default_write_limiter(),
        }
    }

    fn upload_request(uri: &str, user: Uuid, ip: &str) -> axum::http::Request<Body> {
        let mut request = axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "multipart/form-data; boundary=B")
            .header("x-forwarded-for", ip)
            .body(Body::from("--B--\r\n"))
            .expect("request");
        request.extensions_mut().insert(CurrentUser(user));
        request
    }

    #[test]
    fn cover_and_audio_types_are_sanitized() {
        assert_eq!(safe_cover_content_type("image/png"), "image/png");
        assert_eq!(safe_cover_content_type("IMAGE/JPEG"), "image/jpeg");
        assert_eq!(safe_cover_content_type("image/webp; x=y"), "image/webp");
        assert_eq!(
            safe_cover_content_type("image/svg+xml"),
            "application/octet-stream"
        );
        assert_eq!(
            safe_cover_content_type("text/html"),
            "application/octet-stream"
        );

        assert_eq!(safe_audio_content_type("audio/mpeg"), "audio/mpeg");
        assert_eq!(safe_audio_content_type("audio/mp4"), "audio/mp4");
        assert_eq!(
            safe_audio_content_type("application/octet-stream"),
            "application/octet-stream"
        );
        assert_eq!(
            safe_audio_content_type("text/html"),
            "application/octet-stream"
        );
    }

    #[test]
    fn media_responses_forbid_sniffing() {
        let res = media_response(vec![1, 2, 3], "application/octet-stream");
        assert_eq!(
            res.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-1"));
        let range_hdr = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
        let range = parse_single_bytes_range(range_hdr, 3)
            .expect("valid range")
            .expect("partial range");
        let res = partial_audio_response(vec![1, 2], range, 3, "audio/mpeg");
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            res.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 0-1/3"
        );
        assert_eq!(
            res.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
    }

    #[tokio::test]
    async fn music_upload_routes_share_the_upload_rate_limiter() {
        let router = router(test_state(2), Arc::new(Unblocked));
        let user = Uuid::now_v7();
        let routes = [
            "/api/music/tracks/self",
            "/api/music/tracks/platform",
            "/api/music/artists",
        ];

        let first = router
            .clone()
            .oneshot(upload_request(routes[0], user, "192.0.2.1"))
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::BAD_REQUEST);
        let second = router
            .clone()
            .oneshot(upload_request(routes[1], user, "192.0.2.1"))
            .await
            .unwrap();
        assert_eq!(second.status(), StatusCode::BAD_REQUEST);
        let third = router
            .clone()
            .oneshot(upload_request(routes[2], user, "192.0.2.1"))
            .await
            .unwrap();
        assert_eq!(third.status(), StatusCode::TOO_MANY_REQUESTS);

        // Different client IP has its own bucket.
        let other_ip = router
            .clone()
            .oneshot(upload_request(routes[0], user, "192.0.2.2"))
            .await
            .unwrap();
        assert_eq!(other_ip.status(), StatusCode::BAD_REQUEST);
        // Different user has its own bucket.
        let other_user = router
            .clone()
            .oneshot(upload_request(routes[0], Uuid::now_v7(), "192.0.2.1"))
            .await
            .unwrap();
        assert_eq!(other_user.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn flow_scope_accepts_only_short_slug_shapes() {
        assert!(valid_flow_scope(None));
        assert!(valid_flow_scope(Some("pop-indie")));
        assert!(valid_flow_scope(Some("rock_2026")));
        assert!(!valid_flow_scope(Some("")));
        assert!(!valid_flow_scope(Some("  ")));
        assert!(!valid_flow_scope(Some("pop/../../x")));
        assert!(!valid_flow_scope(Some(&"a".repeat(65))));
    }
}
