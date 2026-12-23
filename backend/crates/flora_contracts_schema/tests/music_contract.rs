//! Music catalog/genre contract coverage: green/red fixtures against the checked-in generated copy
//! in `flora-client-api-contracts` (170a; the wire SoT is
//! `flora-music::application::genres::GenreService`).
//!
//! The generated module is included by path from the client crate, so a stale or hand-edited copy
//! cannot pass.

use flora_contracts_schema::generated::music::{
    MusicArtistDto, MusicGenreCatalogDto, MusicGenrePageDto, MusicPlaylistDetailDto,
    PagedMusicTracksDto,
};
use flora_contracts_schema::schema;

fn round_trip<T>(fixture: &str)
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let expected = schema::read_json(fixture).expect("fixture is JSON");
    let typed: T = serde_json::from_value(expected.clone())
        .unwrap_or_else(|error| panic!("{fixture}: fixture rejected: {error}"));
    let actual = serde_json::to_value(&typed).expect("fixture serializes");
    assert_eq!(actual, expected, "{fixture} does not round-trip");
}

#[test]
fn music_green_fixtures_round_trip() {
    round_trip::<MusicGenreCatalogDto>(schema::MUSIC_GENRE_CATALOG_GREEN);
    round_trip::<MusicGenrePageDto>(schema::MUSIC_GENRE_PAGE_GREEN);
    round_trip::<MusicGenrePageDto>(schema::MUSIC_GENRE_PAGE_REQUIRED_GREEN);
    round_trip::<MusicArtistDto>(schema::MUSIC_ARTIST_GREEN);
    round_trip::<MusicArtistDto>(schema::MUSIC_ARTIST_REQUIRED_GREEN);
    round_trip::<PagedMusicTracksDto>(schema::MUSIC_PAGED_TRACKS_GREEN);
    round_trip::<MusicPlaylistDetailDto>(schema::MUSIC_PLAYLIST_GREEN);
    round_trip::<MusicPlaylistDetailDto>(schema::MUSIC_PLAYLIST_REQUIRED_GREEN);
}

#[test]
fn music_artist_and_playlist_optional_fields_are_absent_when_none() {
    let artist: MusicArtistDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_ARTIST_GREEN).expect("fixture is JSON"),
    )
    .expect("green artist parses");
    assert_eq!(
        artist.linked_user_uuid.as_deref(),
        Some("0190b1a1-0f60-7c8d-9e2a-1b2c3d4e5f60")
    );

    let required_artist: MusicArtistDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_ARTIST_REQUIRED_GREEN).expect("fixture is JSON"),
    )
    .expect("required-only artist parses");
    assert!(required_artist.linked_user_uuid.is_none());
    let serialized = serde_json::to_value(&required_artist).expect("artist serializes");
    assert!(serialized.get("linkedUserUuid").is_none());

    let playlist: MusicPlaylistDetailDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_PLAYLIST_GREEN).expect("fixture is JSON"),
    )
    .expect("green playlist parses");
    assert_eq!(playlist.cover_color_id.as_deref(), Some("aurora"));

    let required_playlist: MusicPlaylistDetailDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_PLAYLIST_REQUIRED_GREEN).expect("fixture is JSON"),
    )
    .expect("required-only playlist parses");
    assert!(required_playlist.cover_color_id.is_none());
    let serialized = serde_json::to_value(&required_playlist).expect("playlist serializes");
    assert!(serialized.get("coverColorId").is_none());
}

#[test]
fn music_artist_and_paged_counters_are_unsigned() {
    let artist: MusicArtistDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_ARTIST_GREEN).expect("fixture is JSON"),
    )
    .expect("green artist parses");
    assert_eq!(artist.tracks_count, 3u32);

    let page: PagedMusicTracksDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_PAGED_TRACKS_GREEN).expect("fixture is JSON"),
    )
    .expect("green page parses");
    assert_eq!(page.total_count, 2u32);
    assert_eq!(page.page.get(), 1u32);
    assert_eq!(page.page_size, 20u32);
    assert_eq!(page.tracks.len(), 2);
    assert_eq!(page.tracks[0].duration_ms, 214000u32);

    let playlist: MusicPlaylistDetailDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_PLAYLIST_GREEN).expect("fixture is JSON"),
    )
    .expect("green playlist parses");
    assert_eq!(playlist.track_count, 1u32);
}

#[test]
fn music_optional_fields_are_absent_when_none_and_kept_when_present() {
    let page: MusicGenrePageDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_GENRE_PAGE_GREEN).expect("fixture is JSON"),
    )
    .expect("green page parses");
    assert_eq!(page.genre.description.as_deref(), Some("Гитарная музыка."));
    assert_eq!(
        page.active_subgenre
            .as_ref()
            .and_then(|subgenre| subgenre.description.as_deref()),
        Some("Независимая сцена.")
    );
    let popular = &page.collections[0].tracks[0];
    assert_eq!(popular.tags.as_deref(), Some("shoegaze,dreamy"));
    assert_eq!(popular.genre_id.as_deref(), Some("rock"));
    assert_eq!(popular.license_id.as_deref(), Some("cc-by-4.0"));
    assert_eq!(popular.cover_color_id.as_deref(), Some("aurora"));
    assert_eq!(popular.track_kind_id.as_deref(), Some("original"));
    assert_eq!(
        popular.published_at.as_deref(),
        Some("2026-12-02T10:00:00.000Z")
    );
    let without_metadata = &page.collections[0].tracks[1];
    assert!(without_metadata.tags.is_none());
    assert!(without_metadata.published_at.is_none());

    let serialized = serde_json::to_value(&page).expect("page serializes");
    assert!(
        serialized["collections"][0]["tracks"][1]
            .get("tags")
            .is_none()
    );
    assert!(
        serialized["collections"][0]["tracks"][1]
            .get("publishedAt")
            .is_none()
    );

    let required_only: MusicGenrePageDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_GENRE_PAGE_REQUIRED_GREEN).expect("fixture is JSON"),
    )
    .expect("required-only page parses");
    assert!(required_only.active_subgenre.is_none());
    assert!(required_only.genre.description.is_none());
    let serialized = serde_json::to_value(&required_only).expect("page serializes");
    assert!(serialized.get("activeSubgenre").is_none());
    assert!(serialized["genre"].get("description").is_none());
}

#[test]
fn music_counters_are_unsigned() {
    let catalog: MusicGenreCatalogDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_GENRE_CATALOG_GREEN).expect("fixture is JSON"),
    )
    .expect("green catalog parses");
    assert_eq!(catalog.genres[0].track_count, 3);
    assert_eq!(catalog.genres[1].track_count, 0);

    let page: MusicGenrePageDto = serde_json::from_value(
        schema::read_json(schema::MUSIC_GENRE_PAGE_GREEN).expect("fixture is JSON"),
    )
    .expect("green page parses");
    assert_eq!(page.collections[0].tracks[0].duration_ms, 214000);
}

#[test]
fn music_red_fixtures_are_rejected_by_the_generated_copy() {
    for (fixture, why) in [
        (
            schema::MUSIC_GENRE_PAGE_UNKNOWN_FIELD,
            "the genre page is closed",
        ),
        (
            schema::MUSIC_GENRE_PAGE_MISSING_REQUIRED,
            "genre is required",
        ),
        (
            schema::MUSIC_GENRE_NEGATIVE_TRACK_COUNT,
            "trackCount is unsigned",
        ),
    ] {
        assert!(
            serde_json::from_value::<MusicGenrePageDto>(
                schema::read_json(fixture).expect("fixture is JSON")
            )
            .is_err(),
            "{fixture}: {why}"
        );
    }

    assert!(
        serde_json::from_value::<MusicArtistDto>(
            schema::read_json(schema::MUSIC_ARTIST_UNKNOWN_FIELD).expect("fixture is JSON")
        )
        .is_err(),
        "the artist is closed"
    );
    assert!(
        serde_json::from_value::<MusicArtistDto>(
            schema::read_json(schema::MUSIC_ARTIST_NEGATIVE_TRACKS_COUNT).expect("fixture is JSON")
        )
        .is_err(),
        "tracksCount is unsigned"
    );
    assert!(
        serde_json::from_value::<PagedMusicTracksDto>(
            schema::read_json(schema::MUSIC_PAGED_TRACKS_MISSING_REQUIRED)
                .expect("fixture is JSON")
        )
        .is_err(),
        "page is required"
    );
    assert!(
        serde_json::from_value::<MusicPlaylistDetailDto>(
            schema::read_json(schema::MUSIC_PLAYLIST_UNKNOWN_FIELD).expect("fixture is JSON")
        )
        .is_err(),
        "the playlist is closed"
    );
}
