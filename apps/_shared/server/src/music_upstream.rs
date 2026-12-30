#![forbid(unsafe_code)]
//! Shell → `flora-api` music read ports (`170a`, `174a`).
//!
//! The `/music` hub and the genre/subgenre pages read the catalog and one genre
//! page; the artist and playlist reads (`174a`) serve the later artist and
//! playlist pages. All reads use the server-side access token. Request/response
//! types are the generated `flora-client-api-contracts` copies — the shell
//! cannot import `flora-music-contracts`, and a hand-written mirror is
//! forbidden (`next_architecture.md` §5).
//!
//! The reads are fail-closed: an unconfigured upstream keeps the pages
//! unmounted, a dead token drops the shell session, an unknown genre, artist or
//! playlist is a miss (404), and a transport, status or contract fault is a
//! retry page, never an empty surface. Bodies are capped and never logged.

use std::fmt;
use std::time::Duration;

use flora_client_api_contracts::generated::music::{
    MusicArtistDto, MusicGenreCatalogDto, MusicGenrePageDto, MusicPlaylistDetailDto,
    PagedMusicTracksDto,
};

use crate::epoch_check::BoxFuture;

/// Genre catalog path on `flora-api` (Bearer access token).
pub const MUSIC_CATALOG_PATH: &str = "/api/music/genres";

/// Genre page path prefix on `flora-api` (Bearer access token); the validated
/// genre id is appended verbatim.
pub const MUSIC_GENRE_PATH_PREFIX: &str = "/api/music/genres/";

/// Artist read path prefix on `flora-api` (Bearer access token); the validated
/// artist uuid is appended verbatim.
pub const MUSIC_ARTIST_PATH_PREFIX: &str = "/api/music/artists/";

/// Playlist read path prefix on `flora-api` (Bearer access token); the
/// validated playlist id is appended verbatim.
pub const MUSIC_PLAYLIST_PATH_PREFIX: &str = "/api/music/playlists/";

/// Upstream request timeout.
pub const MUSIC_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;

/// Maximum accepted music response body (a paged track list is the largest
/// read; 256 KiB matches the other shell read ports).
pub const MUSIC_UPSTREAM_MAX_BODY_BYTES: usize = 256 * 1024;

/// Lowest `pageSize` the upstream honours; smaller values are a miss.
const PAGE_SIZE_MIN: u32 = 1;
/// Highest `pageSize` the upstream honours; larger values are a miss.
const PAGE_SIZE_MAX: u32 = 100;

/// Outcome of one music read.
///
/// `T` is the closed payload of the read: [`MusicGenreCatalogDto`] for the hub,
/// [`MusicGenrePageDto`] for one genre page, [`MusicArtistDto`] for one artist,
/// [`PagedMusicTracksDto`] for one artist track page and
/// [`MusicPlaylistDetailDto`] for one playlist.
pub enum MusicOutcome<T = MusicGenreCatalogDto> {
    /// The read was parsed into its closed DTO.
    Loaded(T),
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The genre, artist or playlist is unknown.
    NotFound,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Safe `Debug` projection of one parsed payload; never includes names or ids.
trait OutcomeSummary {
    fn summary(&self) -> String;
}

impl OutcomeSummary for MusicGenreCatalogDto {
    fn summary(&self) -> String {
        format!("genres: {}", self.genres.len())
    }
}

impl OutcomeSummary for MusicGenrePageDto {
    fn summary(&self) -> String {
        format!("collections: {}", self.collections.len())
    }
}

impl OutcomeSummary for MusicArtistDto {
    fn summary(&self) -> String {
        format!("tracks: {}", self.tracks_count)
    }
}

impl OutcomeSummary for PagedMusicTracksDto {
    fn summary(&self) -> String {
        format!("tracks: {}, total: {}", self.tracks.len(), self.total_count)
    }
}

impl OutcomeSummary for MusicPlaylistDetailDto {
    fn summary(&self) -> String {
        format!("tracks: {}", self.track_count)
    }
}

impl<T: OutcomeSummary> fmt::Debug for MusicOutcome<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded(payload) => write!(formatter, "Loaded {{ {} }}", payload.summary()),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::NotFound => formatter.write_str("NotFound"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Music transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MusicUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("music upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("music upstream is unavailable")]
    Client,
}

/// Shell → `flora-api` music read port.
pub trait MusicUpstream: Send + Sync {
    /// Reads the genre catalog with the server-side token.
    fn catalog<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenreCatalogDto>, MusicUpstreamError>>;

    /// Reads one genre page (optionally scoped to a subgenre) with the
    /// server-side token.
    fn genre_page<'a>(
        &'a self,
        access_token: &'a str,
        genre_id: &'a str,
        subgenre_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenrePageDto>, MusicUpstreamError>>;

    /// Reads one artist by uuid with the server-side token.
    ///
    /// Surfaces without an artist page inherit the fail-closed
    /// [`MusicOutcome::Unavailable`]: a port that does not implement the read
    /// must never look like a miss.
    fn artist<'a>(
        &'a self,
        _access_token: &'a str,
        _artist_uuid: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicArtistDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }

    /// Reads one page of an artist's tracks with the server-side token.
    ///
    /// The default is [`MusicOutcome::Unavailable`] for the same reason as
    /// [`Self::artist`].
    fn artist_tracks<'a>(
        &'a self,
        _access_token: &'a str,
        _artist_uuid: &'a str,
        _page: u32,
        _page_size: u32,
    ) -> BoxFuture<'a, Result<MusicOutcome<PagedMusicTracksDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }

    /// Reads one playlist by id with the server-side token.
    ///
    /// The default is [`MusicOutcome::Unavailable`] for the same reason as
    /// [`Self::artist`].
    fn playlist<'a>(
        &'a self,
        _access_token: &'a str,
        _playlist_id: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicPlaylistDetailDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }
}

/// `reqwest` music read transport.
#[derive(Debug, Clone)]
pub struct ReqwestMusicUpstream {
    client: reqwest::Client,
    catalog_url: String,
    genre_url_prefix: String,
    artist_url_prefix: String,
    playlist_url_prefix: String,
    max_body_bytes: usize,
}

impl ReqwestMusicUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`MusicUpstreamError::InvalidUrl`] for a base/path the request
    /// builder rejects and [`MusicUpstreamError::Client`] when the HTTP client
    /// cannot be created.
    pub fn new(base: &str) -> Result<Self, MusicUpstreamError> {
        let catalog_url = flora_client_http::join_url(base, MUSIC_CATALOG_PATH)
            .map_err(|_| MusicUpstreamError::InvalidUrl)?;
        let genre_url_prefix = flora_client_http::join_url(base, MUSIC_GENRE_PATH_PREFIX)
            .map_err(|_| MusicUpstreamError::InvalidUrl)?;
        let artist_url_prefix = flora_client_http::join_url(base, MUSIC_ARTIST_PATH_PREFIX)
            .map_err(|_| MusicUpstreamError::InvalidUrl)?;
        let playlist_url_prefix = flora_client_http::join_url(base, MUSIC_PLAYLIST_PATH_PREFIX)
            .map_err(|_| MusicUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(MUSIC_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| MusicUpstreamError::Client)?;
        Ok(Self {
            client,
            catalog_url,
            genre_url_prefix,
            artist_url_prefix,
            playlist_url_prefix,
            max_body_bytes: MUSIC_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
    }
}

impl MusicUpstream for ReqwestMusicUpstream {
    fn catalog<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenreCatalogDto>, MusicUpstreamError>> {
        Box::pin(async move {
            let Some((status, body)) = read_json(
                &self.client,
                &self.catalog_url,
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return Ok(MusicOutcome::Unavailable);
            };
            Ok(classify_catalog(status, &body))
        })
    }

    fn genre_page<'a>(
        &'a self,
        access_token: &'a str,
        genre_id: &'a str,
        subgenre_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenrePageDto>, MusicUpstreamError>> {
        Box::pin(async move {
            // No percent-encoder exists in this crate: only the taxonomy
            // alphabet reaches the path, and anything else is a miss without a
            // request.
            if !is_music_id(genre_id) || subgenre_id.is_some_and(|id| !is_music_id(id)) {
                return Ok(MusicOutcome::NotFound);
            }
            let Ok(mut url) = reqwest::Url::parse(&format!("{}{genre_id}", self.genre_url_prefix))
            else {
                return Err(MusicUpstreamError::InvalidUrl);
            };
            if let Some(subgenre_id) = subgenre_id {
                url.query_pairs_mut().append_pair("subgenreId", subgenre_id);
            }
            let Some((status, body)) = read_json(
                &self.client,
                url.as_str(),
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return Ok(MusicOutcome::Unavailable);
            };
            Ok(classify_genre_page(status, &body))
        })
    }

    fn artist<'a>(
        &'a self,
        access_token: &'a str,
        artist_uuid: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicArtistDto>, MusicUpstreamError>> {
        Box::pin(async move {
            if !is_music_id(artist_uuid) {
                return Ok(MusicOutcome::NotFound);
            }
            let url = format!("{}{artist_uuid}", self.artist_url_prefix);
            let Some((status, body)) =
                read_json(&self.client, &url, access_token, self.max_body_bytes).await
            else {
                return Ok(MusicOutcome::Unavailable);
            };
            Ok(classify_artist(status, &body))
        })
    }

    fn artist_tracks<'a>(
        &'a self,
        access_token: &'a str,
        artist_uuid: &'a str,
        page: u32,
        page_size: u32,
    ) -> BoxFuture<'a, Result<MusicOutcome<PagedMusicTracksDto>, MusicUpstreamError>> {
        Box::pin(async move {
            // The request is a miss before it is built: an out-of-band page or
            // size would be silently clamped upstream, hiding a caller bug.
            if !is_music_id(artist_uuid)
                || page < 1
                || !(PAGE_SIZE_MIN..=PAGE_SIZE_MAX).contains(&page_size)
            {
                return Ok(MusicOutcome::NotFound);
            }
            let Ok(mut url) =
                reqwest::Url::parse(&format!("{}{artist_uuid}/tracks", self.artist_url_prefix))
            else {
                return Err(MusicUpstreamError::InvalidUrl);
            };
            url.query_pairs_mut()
                .append_pair("page", &page.to_string())
                .append_pair("pageSize", &page_size.to_string());
            let Some((status, body)) = read_json(
                &self.client,
                url.as_str(),
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return Ok(MusicOutcome::Unavailable);
            };
            Ok(classify_paged_tracks(status, &body))
        })
    }

    fn playlist<'a>(
        &'a self,
        access_token: &'a str,
        playlist_id: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicPlaylistDetailDto>, MusicUpstreamError>> {
        Box::pin(async move {
            if !is_music_id(playlist_id) {
                return Ok(MusicOutcome::NotFound);
            }
            let url = format!("{}{playlist_id}", self.playlist_url_prefix);
            let Some((status, body)) =
                read_json(&self.client, &url, access_token, self.max_body_bytes).await
            else {
                return Ok(MusicOutcome::Unavailable);
            };
            Ok(classify_playlist(status, &body))
        })
    }
}

/// The upstream id alphabet: non-empty ASCII lowercase alphanumerics, `-` and
/// `_`. It covers the genre taxonomy ids, canonical lowercase uuids and the
/// system playlist ids (`uploaded-personal`, `uploaded-platform`).
fn is_music_id(id: &str) -> bool {
    !id.is_empty()
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn classify_catalog(status: u16, body: &[u8]) -> MusicOutcome<MusicGenreCatalogDto> {
    match status {
        200 => serde_json::from_slice::<MusicGenreCatalogDto>(body)
            .map_or(MusicOutcome::Unavailable, MusicOutcome::Loaded),
        401 | 403 => MusicOutcome::Unauthenticated,
        _ => MusicOutcome::Unavailable,
    }
}

fn classify_genre_page(status: u16, body: &[u8]) -> MusicOutcome<MusicGenrePageDto> {
    match status {
        200 => serde_json::from_slice::<MusicGenrePageDto>(body)
            .map_or(MusicOutcome::Unavailable, MusicOutcome::Loaded),
        401 | 403 => MusicOutcome::Unauthenticated,
        404 => MusicOutcome::NotFound,
        _ => MusicOutcome::Unavailable,
    }
}

fn classify_artist(status: u16, body: &[u8]) -> MusicOutcome<MusicArtistDto> {
    match status {
        200 => serde_json::from_slice::<MusicArtistDto>(body)
            .map_or(MusicOutcome::Unavailable, MusicOutcome::Loaded),
        401 | 403 => MusicOutcome::Unauthenticated,
        404 => MusicOutcome::NotFound,
        _ => MusicOutcome::Unavailable,
    }
}

fn classify_paged_tracks(status: u16, body: &[u8]) -> MusicOutcome<PagedMusicTracksDto> {
    match status {
        200 => serde_json::from_slice::<PagedMusicTracksDto>(body)
            .map_or(MusicOutcome::Unavailable, MusicOutcome::Loaded),
        401 | 403 => MusicOutcome::Unauthenticated,
        404 => MusicOutcome::NotFound,
        _ => MusicOutcome::Unavailable,
    }
}

fn classify_playlist(status: u16, body: &[u8]) -> MusicOutcome<MusicPlaylistDetailDto> {
    match status {
        200 => serde_json::from_slice::<MusicPlaylistDetailDto>(body)
            .map_or(MusicOutcome::Unavailable, MusicOutcome::Loaded),
        401 | 403 => MusicOutcome::Unauthenticated,
        404 => MusicOutcome::NotFound,
        _ => MusicOutcome::Unavailable,
    }
}

/// Sends one Bearer GET and reads its capped body; `None` covers transport and
/// cap faults, so callers cannot classify a partial body.
async fn read_json(
    client: &reqwest::Client,
    url: &str,
    access_token: &str,
    max_body_bytes: usize,
) -> Option<(u16, Vec<u8>)> {
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .bearer_auth(access_token)
        .send()
        .await
        .ok()?;
    let status = response.status().as_u16();
    let body = read_capped(response, max_body_bytes).await?;
    Some((status, body))
}

async fn read_capped(mut response: reqwest::Response, max_body_bytes: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len().saturating_add(chunk.len()) > max_body_bytes {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::{HeaderMap, StatusCode, Uri};
    use axum::routing::get;

    use super::*;

    const CATALOG: &[u8] =
        br#"{"genres":[{"id":"rock","title":"Rock","trackCount":3,"subgenres":[]}]}"#;

    const GENRE_PAGE: &[u8] = br#"{
      "genre": {"id": "rock", "title": "Rock", "trackCount": 0, "subgenres": []},
      "collections": []
    }"#;

    const ARTIST: &[u8] = br#"{
      "artistUuid": "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c",
      "displayName": "Aurora Fields",
      "linkedUserUuid": "0190b1a1-0f60-7c8d-9e2a-1b2c3d4e5f60",
      "createdByUserUuid": "0190b1a1-1a71-7d9e-8f3b-2c3d4e5f6071",
      "tracksCount": 3,
      "hasCoverImage": true
    }"#;

    const PAGED: &[u8] = br#"{
      "tracks": [],
      "totalCount": 0,
      "page": 2,
      "pageSize": 50
    }"#;

    const PLAYLIST: &[u8] = br#"{
      "id": "playlist-favorites",
      "title": "Favorites",
      "trackCount": 0,
      "kind": "custom",
      "variant": "grid",
      "canDelete": true,
      "coverColorId": "aurora",
      "tracks": []
    }"#;

    #[derive(Default)]
    struct Seen {
        authorization: Option<String>,
        path: Option<String>,
        query: Option<String>,
        requests: usize,
    }

    async fn spawn_stub(
        route: &'static str,
        status: StatusCode,
        body: impl Into<String>,
    ) -> (String, Arc<Mutex<Seen>>) {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let shared = Arc::clone(&seen);
        let body = body.into();
        let app = Router::new().route(
            route,
            get(move |headers: HeaderMap, uri: Uri| {
                {
                    let mut seen = shared.lock().expect("seen");
                    seen.requests += 1;
                    seen.path = Some(uri.path().to_owned());
                    seen.query = uri.query().map(ToOwned::to_owned);
                    seen.authorization = headers
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        .map(ToOwned::to_owned);
                }
                let body = body.clone();
                async move { (status, body) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
        (format!("http://{address}"), seen)
    }

    #[tokio::test]
    async fn a_loaded_catalog_sends_the_token() {
        let (base, seen) = spawn_stub(
            MUSIC_CATALOG_PATH,
            StatusCode::OK,
            String::from_utf8_lossy(CATALOG),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        let outcome = upstream.catalog("access-1").await.expect("read");
        let MusicOutcome::Loaded(catalog) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(catalog.genres.len(), 1);
        assert_eq!(catalog.genres[0].track_count, 3);
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(seen.path.as_deref(), Some("/api/music/genres"));
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[tokio::test]
    async fn a_loaded_genre_page_sends_the_subgenre_query() {
        let (base, seen) = spawn_stub(
            "/api/music/genres/{genre_id}",
            StatusCode::OK,
            String::from_utf8_lossy(GENRE_PAGE),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        let outcome = upstream
            .genre_page("access-1", "rock", Some("punk"))
            .await
            .expect("read");
        assert!(matches!(outcome, MusicOutcome::Loaded(_)));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(seen.path.as_deref(), Some("/api/music/genres/rock"));
        assert_eq!(seen.query.as_deref(), Some("subgenreId=punk"));
    }

    #[tokio::test]
    async fn an_invalid_genre_id_is_not_found_without_a_request() {
        let (base, seen) = spawn_stub(
            "/api/music/genres/{genre_id}",
            StatusCode::OK,
            String::from_utf8_lossy(GENRE_PAGE),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        for genre_id in ["", "Rock", "rock punk", "rock/punk", "rock?x=1"] {
            assert!(
                matches!(
                    upstream
                        .genre_page("access-1", genre_id, None)
                        .await
                        .expect("read"),
                    MusicOutcome::NotFound
                ),
                "{genre_id:?}"
            );
        }
        assert!(
            matches!(
                upstream
                    .genre_page("access-1", "rock", Some("punk/rock"))
                    .await
                    .expect("read"),
                MusicOutcome::NotFound
            ),
            "a bad subgenre is a miss"
        );
        assert_eq!(seen.lock().expect("seen").requests, 0);
    }

    #[tokio::test]
    async fn a_loaded_artist_keeps_the_optional_link_and_sends_the_path() {
        let (base, seen) = spawn_stub(
            "/api/music/artists/{artist_uuid}",
            StatusCode::OK,
            String::from_utf8_lossy(ARTIST),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        let outcome = upstream
            .artist("access-1", "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c")
            .await
            .expect("read");
        let MusicOutcome::Loaded(artist) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(artist.tracks_count, 3);
        assert!(artist.linked_user_uuid.is_some());
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(
            seen.path.as_deref(),
            Some("/api/music/artists/0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c")
        );
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[tokio::test]
    async fn an_unknown_artist_is_not_found() {
        let (base, _seen) = spawn_stub(
            "/api/music/artists/{artist_uuid}",
            StatusCode::NOT_FOUND,
            r#"{"error":"missing"}"#,
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream
                .artist("access-1", "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c")
                .await
                .expect("read"),
            MusicOutcome::NotFound
        ));
    }

    #[tokio::test]
    async fn an_invalid_artist_uuid_is_not_found_without_a_request() {
        let (base, seen) = spawn_stub(
            "/api/music/artists/{artist_uuid}",
            StatusCode::OK,
            String::from_utf8_lossy(ARTIST),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        for artist_uuid in [
            "",
            " ",
            "0190B1A0-8D3F-7A4B-8C5D-7B6C1F2A3B4C",
            "0190b1a0/8d3f",
            "0190b1a0-8d3f?x=1",
            "0190b1a0%2F8d3f",
        ] {
            assert!(
                matches!(
                    upstream
                        .artist("access-1", artist_uuid)
                        .await
                        .expect("read"),
                    MusicOutcome::NotFound
                ),
                "{artist_uuid:?}"
            );
        }
        assert_eq!(seen.lock().expect("seen").requests, 0);
    }

    #[tokio::test]
    async fn a_loaded_artist_track_page_sends_the_page_query() {
        let (base, seen) = spawn_stub(
            "/api/music/artists/{artist_uuid}/tracks",
            StatusCode::OK,
            String::from_utf8_lossy(PAGED),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        let outcome = upstream
            .artist_tracks("access-1", "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c", 2, 50)
            .await
            .expect("read");
        let MusicOutcome::Loaded(page) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(page.page.get(), 2);
        assert_eq!(page.page_size, 50);
        assert_eq!(page.total_count, 0);
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(
            seen.path.as_deref(),
            Some("/api/music/artists/0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c/tracks")
        );
        assert_eq!(seen.query.as_deref(), Some("page=2&pageSize=50"));
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[tokio::test]
    async fn an_out_of_band_page_is_not_found_without_a_request() {
        let (base, seen) = spawn_stub(
            "/api/music/artists/{artist_uuid}/tracks",
            StatusCode::OK,
            String::from_utf8_lossy(PAGED),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        for (page, page_size) in [(0, 20), (1, 0), (1, 101), (1, u32::MAX)] {
            assert!(
                matches!(
                    upstream
                        .artist_tracks(
                            "access-1",
                            "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c",
                            page,
                            page_size,
                        )
                        .await
                        .expect("read"),
                    MusicOutcome::NotFound
                ),
                "page {page}, size {page_size}"
            );
        }
        assert_eq!(seen.lock().expect("seen").requests, 0);
    }

    #[tokio::test]
    async fn a_loaded_playlist_keeps_the_cover_color_and_empty_tracks() {
        let (base, seen) = spawn_stub(
            "/api/music/playlists/{playlist_id}",
            StatusCode::OK,
            String::from_utf8_lossy(PLAYLIST),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        let outcome = upstream
            .playlist("access-1", "playlist-favorites")
            .await
            .expect("read");
        let MusicOutcome::Loaded(playlist) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(playlist.cover_color_id.as_deref(), Some("aurora"));
        assert!(playlist.tracks.is_empty());
        assert_eq!(playlist.track_count, 0);
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(
            seen.path.as_deref(),
            Some("/api/music/playlists/playlist-favorites")
        );
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[tokio::test]
    async fn an_unknown_playlist_is_not_found() {
        let (base, _seen) = spawn_stub(
            "/api/music/playlists/{playlist_id}",
            StatusCode::NOT_FOUND,
            r#"{"error":"missing"}"#,
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream
                .playlist("access-1", "playlist-favorites")
                .await
                .expect("read"),
            MusicOutcome::NotFound
        ));
    }

    #[tokio::test]
    async fn an_invalid_playlist_id_is_not_found_without_a_request() {
        let (base, seen) = spawn_stub(
            "/api/music/playlists/{playlist_id}",
            StatusCode::OK,
            String::from_utf8_lossy(PLAYLIST),
        )
        .await;
        let upstream = ReqwestMusicUpstream::new(&base).expect("transport");
        for playlist_id in [
            "",
            " ",
            "Uploaded",
            "uploaded personal",
            "uploaded/personal",
            "uploaded?x=1",
        ] {
            assert!(
                matches!(
                    upstream
                        .playlist("access-1", playlist_id)
                        .await
                        .expect("read"),
                    MusicOutcome::NotFound
                ),
                "{playlist_id:?}"
            );
        }
        assert_eq!(seen.lock().expect("seen").requests, 0);
    }

    #[test]
    fn statuses_are_classified_per_read() {
        for status in [401, 403] {
            assert!(matches!(
                classify_artist(status, b""),
                MusicOutcome::Unauthenticated
            ));
            assert!(matches!(
                classify_paged_tracks(status, b""),
                MusicOutcome::Unauthenticated
            ));
            assert!(matches!(
                classify_playlist(status, b""),
                MusicOutcome::Unauthenticated
            ));
        }
        assert!(matches!(classify_artist(404, b""), MusicOutcome::NotFound));
        assert!(matches!(
            classify_paged_tracks(404, b""),
            MusicOutcome::NotFound
        ));
        assert!(matches!(
            classify_playlist(404, b""),
            MusicOutcome::NotFound
        ));
        for status in [302, 429, 500, 503] {
            assert!(matches!(
                classify_artist(status, b""),
                MusicOutcome::Unavailable
            ));
            assert!(matches!(
                classify_paged_tracks(status, b""),
                MusicOutcome::Unavailable
            ));
            assert!(matches!(
                classify_playlist(status, b""),
                MusicOutcome::Unavailable
            ));
        }
        // The catalog has no miss case: a `404` is a contract fault.
        assert!(matches!(
            classify_catalog(404, b""),
            MusicOutcome::Unavailable
        ));
    }

    #[test]
    fn malformed_and_unknown_field_bodies_are_unavailable() {
        for body in [
            b"not json".as_slice(),
            // Missing a required counter.
            br#"{"artistUuid":"a","displayName":"n","createdByUserUuid":"c","hasCoverImage":false}"#,
            // Unknown field: the artist is closed.
            br#"{"artistUuid":"a","displayName":"n","createdByUserUuid":"c","tracksCount":0,"hasCoverImage":false,"bio":"b"}"#,
            // A negative counter is not representable.
            br#"{"artistUuid":"a","displayName":"n","createdByUserUuid":"c","tracksCount":-1,"hasCoverImage":false}"#,
        ] {
            assert!(
                matches!(
                    classify_artist(200, body),
                    MusicOutcome::Unavailable
                ),
                "accepted {body:?}"
            );
        }
        for body in [
            b"not json".as_slice(),
            // Missing `page`.
            br#"{"tracks":[],"totalCount":0,"pageSize":20}"#,
            // `page` starts at 1, so `0` is not representable.
            br#"{"tracks":[],"totalCount":0,"page":0,"pageSize":20}"#,
        ] {
            assert!(
                matches!(classify_paged_tracks(200, body), MusicOutcome::Unavailable),
                "accepted {body:?}"
            );
        }
        for body in [
            b"not json".as_slice(),
            // Missing `tracks`.
            br#"{"id":"p","title":"t","trackCount":0,"kind":"custom","variant":"grid","canDelete":true}"#,
            // Unknown field: the playlist is closed.
            br#"{"id":"p","title":"t","trackCount":0,"kind":"custom","variant":"grid","canDelete":true,"tracks":[],"description":"d"}"#,
        ] {
            assert!(
                matches!(
                    classify_playlist(200, body),
                    MusicOutcome::Unavailable
                ),
                "accepted {body:?}"
            );
        }
    }

    #[test]
    fn debug_never_prints_an_artist_name_a_playlist_title_or_an_id() {
        let artist = classify_artist(200, ARTIST);
        let rendered = format!("{artist:?}");
        assert!(!rendered.contains("Aurora Fields"));
        assert!(!rendered.contains("0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c"));
        assert!(rendered.contains("tracks: 3"));

        let paged = classify_paged_tracks(200, PAGED);
        let rendered = format!("{paged:?}");
        assert!(rendered.contains("tracks: 0, total: 0"));

        let playlist = classify_playlist(200, PLAYLIST);
        let rendered = format!("{playlist:?}");
        assert!(!rendered.contains("Favorites"));
        assert!(!rendered.contains("playlist-favorites"));
        assert!(rendered.contains("tracks: 0"));
    }

    struct CatalogOnly;

    impl MusicUpstream for CatalogOnly {
        fn catalog<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenreCatalogDto>, MusicUpstreamError>> {
            Box::pin(async { Ok(MusicOutcome::Unavailable) })
        }

        fn genre_page<'a>(
            &'a self,
            _access_token: &'a str,
            _genre_id: &'a str,
            _subgenre_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenrePageDto>, MusicUpstreamError>> {
            Box::pin(async { Ok(MusicOutcome::Unavailable) })
        }
    }

    #[tokio::test]
    async fn catalog_only_stubs_fail_the_artist_and_playlist_reads_closed() {
        assert!(matches!(
            CatalogOnly
                .artist("access-1", "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c")
                .await
                .expect("read"),
            MusicOutcome::Unavailable
        ));
        assert!(matches!(
            CatalogOnly
                .artist_tracks("access-1", "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c", 1, 20)
                .await
                .expect("read"),
            MusicOutcome::Unavailable
        ));
        assert!(matches!(
            CatalogOnly
                .playlist("access-1", "uploaded-personal")
                .await
                .expect("read"),
            MusicOutcome::Unavailable
        ));
    }
}
