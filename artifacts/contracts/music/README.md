# `artifacts/contracts/music` — music catalog/genre/artist/playlist wire DTO SoT

**Owner:** 170a (music genre contract + shell read port), extended by 174a (artist, paged
tracks and playlist reads). **Wire SoT:**
[`flora-music-contracts`](../../../products/flora_social/crates/modules/flora_music_contracts/src/lib.rs)
and the handlers behind it —
[`GenreService::catalog`/`page`](../../../products/flora_social/crates/modules/flora_music/src/application/genres.rs),
[`ArtistService`](../../../products/flora_social/crates/modules/flora_music/src/application/artists.rs)
and
[`PlaylistService`](../../../products/flora_social/crates/modules/flora_music/src/application/playlists.rs)
behind the [HTTP routes](../../../products/flora_social/crates/modules/flora_music/src/http/mod.rs)
(`GET /api/music/genres`, `GET /api/music/genres/{genre_id}`,
`GET /api/music/artists/{artist_uuid}`, `GET /api/music/artists/{artist_uuid}/tracks`,
`GET /api/music/playlists/{playlist_id}`).

`music.schema.json` is hand-authored JSON Schema 2020-12 for the reads served by `flora-music`.
It declares `$defs` only: there is no route definition.

## `$defs` inventory (version `x-music-version: 2`)

| `$defs` entry | Fields |
| --- | --- |
| `TrackArtistCreditDto` | `artistUuid`, `displayName`, `joinerBefore` |
| `MusicTrackDto` | `coverColorId`*, `createdAt`, `durationMs`, `genreId`*, `hasCoverImage`, `licenseId`*, `publishedAt`*, `scope`, `tags`*, `title`, `trackKindId`*, `trackUuid`, `artistCredits`, `artistDisplay` |
| `MusicSubgenreDto` | `description`*, `id`, `title`, `trackCount` |
| `MusicGenreDto` | `description`*, `id`, `subgenres`, `title`, `trackCount` |
| `MusicGenreCollectionDto` | `id`, `title`, `tracks` |
| `MusicGenreCatalogDto` | `genres` |
| `MusicGenrePageDto` | `activeSubgenre`*, `collections`, `genre` |
| `MusicArtistDto` | `artistUuid`, `createdByUserUuid`, `displayName`, `hasCoverImage`, `linkedUserUuid`*, `tracksCount` |
| `PagedMusicTracksDto` | `page`, `pageSize`, `totalCount`, `tracks` |
| `MusicPlaylistDetailDto` | `canDelete`, `coverColorId`*, `id`, `kind`, `title`, `trackCount`, `tracks`, `variant` |

`*` — optional: the property is simply absent from `required`. It is **not** nullable and never
appears as an explicit `null`: `flora-music-contracts` serializes these `Option` fields with
`#[serde(skip_serializing_if = "Option::is_none")]`. This is the one deliberate exception to the
explicit-null rule of [`architecture.md`](../../../architecture.md) §4.3, because the producer
already emits absence and the client contract mirrors the producer byte for byte.

Every object is `additionalProperties: false`; every non-optional field is required.
`trackCount`, `tracksCount`, `totalCount`, `pageSize` and `durationMs` are `type: integer`,
`format: uint32`, `minimum: 0`; `page` is `format: uint32`, `minimum: 1`. The producer stores the
counters as `i32`, but they cannot be negative and `format: uint32` keeps the generated client
copy from accepting one.

## Endpoints

| DTO | Route |
| --- | --- |
| `MusicGenreCatalogDto` | `GET /api/music/genres` (Bearer) |
| `MusicGenrePageDto` | `GET /api/music/genres/{genreId}?subgenreId=` (Bearer) |
| `MusicArtistDto` | `GET /api/music/artists/{artistUuid}` (Bearer) |
| `PagedMusicTracksDto` | `GET /api/music/artists/{artistUuid}/tracks?page=&pageSize=` (Bearer) |
| `MusicPlaylistDetailDto` | `GET /api/music/playlists/{playlistId}` (Bearer) |

`subgenreId` is optional; when present it selects the active subgenre and scopes both collections.
The genre route answers `404` when the genre is unknown **or** the subgenre does not belong to it;
the shell maps both to the same miss. The artist and playlist routes answer `404` when the entity
is unknown. The artist track page clamps `page` to `>= 1` and `pageSize` to `1..=100` upstream;
the shell sends only an in-band page or treats the call as a miss without a request.

## Fixtures

| Fixture | Expectation |
| --- | --- |
| `fixtures/music_genre_catalog.green.json` | accepted, round-trips (two genres; the second has no `description`) |
| `fixtures/music_genre_page.green.json` | accepted, round-trips (optional `description`/`activeSubgenre` present; one track carries every optional field, the other none) |
| `fixtures/music_genre_page.required.green.json` | accepted, round-trips (required fields only; every optional key absent) |
| `fixtures/music_genre_page.red.unknown_field.json` | **rejected** — `mood` |
| `fixtures/music_genre_page.red.missing_required.json` | **rejected** — `genre` is required |
| `fixtures/music_genre_page.red.negative_track_count.json` | **rejected** — `trackCount: -1` |
| `fixtures/music_artist.green.json` | accepted, round-trips (`linkedUserUuid` present, `tracksCount: 3`) |
| `fixtures/music_artist.required.green.json` | accepted, round-trips (required fields only; `linkedUserUuid` absent) |
| `fixtures/music_artist.red.unknown_field.json` | **rejected** — `bio` |
| `fixtures/music_artist.red.negative_tracks_count.json` | **rejected** — `tracksCount: -1` |
| `fixtures/music_paged_tracks.green.json` | accepted, round-trips (`totalCount: 2`, `page: 1`, `pageSize: 20`, two tracks) |
| `fixtures/music_paged_tracks.red.missing_required.json` | **rejected** — `page` is required |
| `fixtures/music_playlist.green.json` | accepted, round-trips (`coverColorId` present, one track) |
| `fixtures/music_playlist.required.green.json` | accepted, round-trips (required fields only; no cover color, `tracks: []`) |
| `fixtures/music_playlist.red.unknown_field.json` | **rejected** — `description` |

## Generated artifacts

| Path | Language | Source |
| --- | --- | --- |
| `products/flora_client/crates/flora_client_api_contracts/src/generated/music.rs` | Rust (`typify`), checked-in client copy | `music.schema.json` |
| [`packages/flora_client_core/src/contracts/generated/music.ts`](../../../packages/flora_client_core/src/contracts/generated/music.ts) | TypeScript | `music.schema.json` |

The generated TypeScript is exported as the `musicWire` namespace from
[`packages/flora_client_core/src/contracts/index.ts`](../../../packages/flora_client_core/src/contracts/index.ts):
a flat re-export would collide with the hand-written `contracts/music.ts` types.

Regenerate only through the generator; the checked-in bytes are what `generate --check` compares:

```sh
cargo run -p flora-contracts-schema -- generate
```

## Checking

```sh
cargo run -p flora-contracts-schema -- check                   # schema + green/red fixtures
cargo run -p flora-contracts-schema -- generate --check       # checked-in codegen drift
cargo test -p flora-contracts-schema --test music_contract    # fixtures against generated Rust
cargo test -p flora-client-api-contracts                      # generated client copy
```

## Non-goals

No route table, taxonomy or page composition here — those live in `flora-music`
(`GenreService`, `ArtistService`, `PlaylistService`, `domain::genre_catalog`) and `flora-api`. No
normalized client view. Consumer wiring is the shell `MusicUpstream` read port (`170a` catalog and
genre page; `174a` artist, artist tracks and playlist). The artist and playlist SSR pages are
`175a`/`176a`.
