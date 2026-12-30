#![forbid(unsafe_code)]
//! `/music`, `/music/genre/{genreId}`,
//! `/music/genre/{genreId}/{subgenreId}`, `/music/artist/{artistUuid}` and
//! `/music/playlist/{playlistId}`: the read-only music pages (`173a`, `171a`,
//! `172a`, `175a`, `176a`).
//!
//! The hub renders the source header (heading, search, browse tabs) and the
//! genres carousel read from the catalog; each genre card links to its genre
//! page. The genre pages read one genre page with their server-side access
//! token and render the source header and collections: the kicker, the genre
//! title, the inert subgenre chips, and the popular/new track collections. The
//! subgenre route is the same page scoped to one subgenre: the matching chip is
//! marked active. The artist page renders the artist header and the first page
//! of the artist's tracks; the playlist page renders the playlist header
//! (cover tile, kicker, title, track counter and the inert listen button)
//! above the playlist tracks. The flow player, playlists, library, upload,
//! search and player actions stay with the front-door owner. The pages are
//! SSR-only and carry no hydration payload.
//!
//! Fail closed: an unconfigured upstream unmounts the pages, an anonymous or
//! dead session is a `303` to the form, an unknown genre, subgenre, artist or
//! playlist is the shell "not found" page, and an unavailable upstream renders
//! a localized retry page backed by [`ErrorKind::MusicUnavailable`].

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::generated::music::{
    MusicArtistDto, MusicGenreCatalogDto, MusicGenrePageDto, MusicPlaylistDetailDto, MusicTrackDto,
};
use flora_shell::epoch_check::ShellState;
use flora_shell::music_upstream::{MusicOutcome, MusicUpstream};
use flora_shell::render::ERROR_CACHE_CONTROL;
use flora_shell::session_guard::{self, AccessTokenOutcome};
use social_web_view::content::{
    self, ErrorKind, MusicArtistCard, MusicCollectionCard, MusicGenreCard, MusicGenreLinkSource,
    MusicHubCard, MusicPlaylistCard, MusicSubgenreSourceCard, MusicTrackSourceCard, Route,
};
use social_web_view::i18n::Locale;

use crate::routes::{
    page_data, page_session, redirect_to_login, respond, respond_content, session_cookie,
};

/// First-page track count of the artist page (the source page size).
const ARTIST_TRACKS_PAGE_SIZE: u32 = 30;

/// GET `/music`: the read-only music hub for a signed-in browser.
pub async fn show_hub(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    // An unconfigured upstream would render a fake empty hub; the page is not
    // mounted at all instead (fail closed, like the genre pages).
    let Some(music) = state.music.clone() else {
        return not_found();
    };
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    // The source page is Russian-only, like the genre pages.
    let page_locale = Locale::Ru;
    match read_catalog(&state, &music, &session_id).await {
        HubRead::Loaded(card) => {
            let data = page_data(&session, &state, Route::Music, page_locale);
            let Ok(content) = content::resolve_music_hub(&data, card) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        HubRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session and borrows the shell
        // retry surface instead of showing an empty carousel.
        HubRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::MusicUnavailable,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// GET `/music/genre/{genre_id}`: one genre page for a signed-in browser.
pub async fn show_genre(
    State(state): State<ShellState>,
    Path(genre_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let route = Route::MusicGenre {
        genre_id: genre_id.clone(),
    };
    show_page(state, headers, route, genre_id, None).await
}

/// GET `/music/genre/{genre_id}/{subgenre_id}`: the same genre page scoped to
/// one subgenre, with that subgenre's chip marked active.
pub async fn show_subgenre(
    State(state): State<ShellState>,
    Path((genre_id, subgenre_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let route = Route::MusicSubgenre {
        genre_id: genre_id.clone(),
        subgenre_id: subgenre_id.clone(),
    };
    show_page(state, headers, route, genre_id, Some(subgenre_id)).await
}

/// GET `/music/artist/{artist_uuid}`: one artist page for a signed-in
/// browser.
pub async fn show_artist(
    State(state): State<ShellState>,
    Path(artist_uuid): Path<String>,
    headers: HeaderMap,
) -> Response {
    // An unconfigured upstream would render a fake empty artist; the page is
    // not mounted at all instead (fail closed, like the genre pages).
    let Some(music) = state.music.clone() else {
        return not_found();
    };
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    // The source page is Russian-only, like the genre pages.
    let page_locale = Locale::Ru;
    match read_artist(&state, &music, &session_id, &artist_uuid).await {
        ArtistRead::Loaded {
            artist,
            tracks,
            total_count,
        } => {
            let data = page_data(
                &session,
                &state,
                Route::MusicArtist { artist_uuid },
                page_locale,
            );
            let Ok(content) = content::resolve_music_artist(&data, artist, tracks, total_count)
            else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        // The source renders its "not found" state for an unknown artist; the
        // shell reuses the existing error page.
        ArtistRead::NotFound => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::NotFound,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::NOT_FOUND)
        }
        ArtistRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session and borrows the shell
        // retry surface instead of showing an empty artist.
        ArtistRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::MusicUnavailable,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// GET `/music/playlist/{playlist_id}`: one playlist page for a signed-in
/// browser.
pub async fn show_playlist(
    State(state): State<ShellState>,
    Path(playlist_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    // An unconfigured upstream would render a fake empty playlist; the page is
    // not mounted at all instead (fail closed, like the artist page).
    let Some(music) = state.music.clone() else {
        return not_found();
    };
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    // The source page is Russian-only, like the genre pages.
    let page_locale = Locale::Ru;
    match read_playlist(&state, &music, &session_id, &playlist_id).await {
        PlaylistRead::Loaded(card) => {
            let data = page_data(
                &session,
                &state,
                Route::MusicPlaylist { playlist_id },
                page_locale,
            );
            let Ok(content) = content::resolve_music_playlist(&data, card) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        // The source renders its "not found" state for an unknown playlist;
        // the shell reuses the existing error page.
        PlaylistRead::NotFound => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::NotFound,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::NOT_FOUND)
        }
        PlaylistRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session and borrows the shell
        // retry surface instead of showing an empty playlist.
        PlaylistRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::MusicUnavailable,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// Reads the upstream page and renders it, or fails closed before the view.
async fn show_page(
    state: ShellState,
    headers: HeaderMap,
    route: Route,
    genre_id: String,
    subgenre_id: Option<String>,
) -> Response {
    // An unconfigured upstream would render a fake empty genre; the pages are
    // not mounted at all instead (fail closed, like the community pages).
    let Some(music) = state.music.clone() else {
        return not_found();
    };
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    // The source page is Russian-only, like `/communities` and `/download`.
    let page_locale = Locale::Ru;
    match read_genre(
        &state,
        &music,
        &session_id,
        &genre_id,
        subgenre_id.as_deref(),
    )
    .await
    {
        GenreRead::Loaded(card) => {
            let data = page_data(&session, &state, route, page_locale);
            let Ok(content) = content::resolve_music_genre(&data, card, subgenre_id.as_deref())
            else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        // The source renders its "not found" state for an unknown genre or
        // subgenre; the shell reuses the existing error page.
        GenreRead::NotFound => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::NotFound,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::NOT_FOUND)
        }
        GenreRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session and borrows the shell
        // retry surface instead of showing an empty genre.
        GenreRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::MusicUnavailable,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// One catalog read for the hub: the access-token guard and the upstream share
/// one verdict, exactly like the genre pages.
enum HubRead {
    /// The closed upstream catalog, mapped for the view.
    Loaded(MusicHubCard),
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_catalog(
    state: &ShellState,
    music: &Arc<dyn MusicUpstream>,
    session_id: &str,
) -> HubRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match music.catalog(&token).await {
            Ok(MusicOutcome::Loaded(catalog)) => HubRead::Loaded(hub_card(catalog)),
            Ok(MusicOutcome::Unauthenticated) => HubRead::Unauthenticated,
            // The catalog has no miss case; an unexpected `404` is a contract
            // fault and keeps the retry page.
            Ok(MusicOutcome::NotFound | MusicOutcome::Unavailable) | Err(_) => HubRead::Unavailable,
        },
        AccessTokenOutcome::Unauthenticated => HubRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => HubRead::Unavailable,
    }
}

/// Maps the closed upstream catalog to the view card; genre order and titles
/// stay exactly as the wire sends them.
fn hub_card(catalog: MusicGenreCatalogDto) -> MusicHubCard {
    MusicHubCard {
        genres: catalog
            .genres
            .into_iter()
            .map(|genre| MusicGenreLinkSource {
                id: genre.id,
                title: genre.title,
            })
            .collect(),
    }
}

/// One genre-page read: the access-token guard and the upstream share one
/// verdict, exactly like the community profile.
enum GenreRead {
    /// The closed upstream page, mapped for the view.
    Loaded(MusicGenreCard),
    /// The genre or subgenre is unknown (or its id is outside the taxonomy
    /// alphabet).
    NotFound,
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_genre(
    state: &ShellState,
    music: &Arc<dyn MusicUpstream>,
    session_id: &str,
    genre_id: &str,
    subgenre_id: Option<&str>,
) -> GenreRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => {
            match music.genre_page(&token, genre_id, subgenre_id).await {
                Ok(MusicOutcome::Loaded(page)) => GenreRead::Loaded(genre_card(page)),
                Ok(MusicOutcome::NotFound) => GenreRead::NotFound,
                Ok(MusicOutcome::Unauthenticated) => GenreRead::Unauthenticated,
                Ok(MusicOutcome::Unavailable) | Err(_) => GenreRead::Unavailable,
            }
        }
        AccessTokenOutcome::Unauthenticated => GenreRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => GenreRead::Unavailable,
    }
}

/// One artist-page read: the access-token guard and the two upstream reads
/// share one verdict.
enum ArtistRead {
    /// The closed upstream artist and its first track page, mapped for the view.
    Loaded {
        /// Artist header data.
        artist: MusicArtistCard,
        /// Tracks of the first page in wire order.
        tracks: Vec<MusicTrackSourceCard>,
        /// Total tracks across all pages (`totalCount` of the first page).
        total_count: u32,
    },
    /// The artist (or its track page) is unknown.
    NotFound,
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_artist(
    state: &ShellState,
    music: &Arc<dyn MusicUpstream>,
    session_id: &str,
    artist_uuid: &str,
) -> ArtistRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => {
            let artist = match music.artist(&token, artist_uuid).await {
                Ok(MusicOutcome::Loaded(artist)) => artist,
                Ok(MusicOutcome::NotFound) => return ArtistRead::NotFound,
                Ok(MusicOutcome::Unauthenticated) => return ArtistRead::Unauthenticated,
                Ok(MusicOutcome::Unavailable) | Err(_) => return ArtistRead::Unavailable,
            };
            match music
                .artist_tracks(&token, artist_uuid, 1, ARTIST_TRACKS_PAGE_SIZE)
                .await
            {
                Ok(MusicOutcome::Loaded(page)) => ArtistRead::Loaded {
                    artist: artist_card(artist),
                    tracks: page.tracks.into_iter().map(track_source_card).collect(),
                    total_count: page.total_count,
                },
                Ok(MusicOutcome::NotFound) => ArtistRead::NotFound,
                Ok(MusicOutcome::Unauthenticated) => ArtistRead::Unauthenticated,
                Ok(MusicOutcome::Unavailable) | Err(_) => ArtistRead::Unavailable,
            }
        }
        AccessTokenOutcome::Unauthenticated => ArtistRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => ArtistRead::Unavailable,
    }
}

/// Maps the closed upstream artist to the view card; the display name and the
/// optional linked user stay exactly as the wire sends them.
fn artist_card(artist: MusicArtistDto) -> MusicArtistCard {
    MusicArtistCard {
        display_name: artist.display_name,
        tracks_count: artist.tracks_count,
        linked_user_uuid: artist.linked_user_uuid,
    }
}

/// One playlist-page read: the access-token guard and the upstream share one
/// verdict, exactly like the artist page.
enum PlaylistRead {
    /// The closed upstream playlist, mapped for the view.
    Loaded(MusicPlaylistCard),
    /// The playlist is unknown (or its id is outside the id alphabet).
    NotFound,
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_playlist(
    state: &ShellState,
    music: &Arc<dyn MusicUpstream>,
    session_id: &str,
    playlist_id: &str,
) -> PlaylistRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match music.playlist(&token, playlist_id).await {
            Ok(MusicOutcome::Loaded(playlist)) => PlaylistRead::Loaded(playlist_card(playlist)),
            Ok(MusicOutcome::NotFound) => PlaylistRead::NotFound,
            Ok(MusicOutcome::Unauthenticated) => PlaylistRead::Unauthenticated,
            Ok(MusicOutcome::Unavailable) | Err(_) => PlaylistRead::Unavailable,
        },
        AccessTokenOutcome::Unauthenticated => PlaylistRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => PlaylistRead::Unavailable,
    }
}

/// Maps the closed upstream playlist to the view card; the title, the wire
/// track counter and the tracks stay exactly as the wire sends them.
fn playlist_card(playlist: MusicPlaylistDetailDto) -> MusicPlaylistCard {
    let variant = content::music_playlist_variant(&playlist.variant);
    let cover = if variant == "user" && playlist.cover_color_id.is_some() {
        content::music_cover_color_id(playlist.cover_color_id.as_deref()).to_string()
    } else {
        String::new()
    };
    MusicPlaylistCard {
        title: playlist.title,
        track_count: playlist.track_count,
        tracks: playlist.tracks.into_iter().map(track_source_card).collect(),
        variant: variant.to_string(),
        cover,
        can_delete: playlist.can_delete,
    }
}

/// Maps one upstream track line to the view card.
fn track_source_card(track: MusicTrackDto) -> MusicTrackSourceCard {
    MusicTrackSourceCard {
        title: track.title,
        artist: track.artist_display,
        duration_ms: track.duration_ms,
        cover_color_id: track.cover_color_id,
        track_kind_id: track.track_kind_id,
        own_platform: track.scope == "platform",
    }
}

/// Maps the closed upstream page to the view card; collection, genre and
/// subgenre titles stay exactly as the wire sends them.
fn genre_card(page: MusicGenrePageDto) -> MusicGenreCard {
    MusicGenreCard {
        title: page.genre.title,
        subgenres: page
            .genre
            .subgenres
            .into_iter()
            .map(|subgenre| MusicSubgenreSourceCard {
                id: subgenre.id,
                title: subgenre.title,
            })
            .collect(),
        collections: page
            .collections
            .into_iter()
            .map(|collection| MusicCollectionCard {
                title: collection.title,
                tracks: collection
                    .tracks
                    .into_iter()
                    .map(track_source_card)
                    .collect(),
            })
            .collect(),
    }
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(ERROR_CACHE_CONTROL) {
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    response
}
