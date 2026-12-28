-- Legacy music tables created by the pre-Rust EF model in production.
-- Minimal local baselines omit them; IF NOT EXISTS keeps existing databases
-- untouched while completing fresh ones.

CREATE TABLE IF NOT EXISTS flora_core.music_tracks (
    track_uuid         uuid                      NOT NULL PRIMARY KEY,
    owner_user_uuid    uuid                      NOT NULL,
    scope              integer                   NOT NULL,
    title              character varying(300)    NOT NULL,
    artist_display     character varying(500)    NOT NULL,
    tags               character varying(1000)   NULL,
    genre_id           character varying(100)    NULL,
    license_id         character varying(50)     NULL,
    cover_color_id     character varying(50)     NULL,
    track_kind_id      character varying(50)     NULL,
    cover_data         bytea                     NULL,
    cover_content_type character varying(100)    NULL,
    content_type       character varying(100)    NOT NULL,
    audio_data         bytea                     NOT NULL,
    duration_ms        integer                   NOT NULL,
    file_size_bytes    bigint                    NOT NULL,
    created_at         timestamptz               NOT NULL DEFAULT CURRENT_TIMESTAMP,
    published_at       timestamptz               NULL
);

CREATE INDEX IF NOT EXISTS ix_music_tracks_owner_created
    ON flora_core.music_tracks (owner_user_uuid, created_at DESC);

CREATE TABLE IF NOT EXISTS flora_core.music_artists (
    artist_uuid             uuid                     NOT NULL PRIMARY KEY,
    display_name            character varying(200)   NOT NULL,
    normalized_display_name character varying(200)   NOT NULL,
    tracks_count            integer                  NOT NULL,
    linked_user_uuid        uuid                     NULL,
    created_by_user_uuid    uuid                     NOT NULL,
    created_at              timestamptz              NOT NULL DEFAULT CURRENT_TIMESTAMP,
    cover_content_type      character varying(100)   NULL,
    cover_data              bytea                    NULL
);

CREATE INDEX IF NOT EXISTS ix_music_artists_linked_user
    ON flora_core.music_artists (linked_user_uuid)
    WHERE linked_user_uuid IS NOT NULL;

CREATE INDEX IF NOT EXISTS ix_music_artists_normalized_display_name
    ON flora_core.music_artists (normalized_display_name);

CREATE TABLE IF NOT EXISTS flora_core.music_track_artists (
    music_track_artist_uuid uuid    NOT NULL PRIMARY KEY,
    track_uuid              uuid    NOT NULL,
    artist_uuid             uuid    NOT NULL,
    role                    integer NOT NULL,
    joiner_before           integer NOT NULL,
    sort_order              integer NOT NULL,
    CONSTRAINT fk_music_track_artists_track
        FOREIGN KEY (track_uuid) REFERENCES flora_core.music_tracks (track_uuid)
        ON DELETE CASCADE,
    CONSTRAINT fk_music_track_artists_artist
        FOREIGN KEY (artist_uuid) REFERENCES flora_core.music_artists (artist_uuid)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_music_track_artists_artist
    ON flora_core.music_track_artists (artist_uuid);

CREATE INDEX IF NOT EXISTS ix_music_track_artists_track
    ON flora_core.music_track_artists (track_uuid);

CREATE INDEX IF NOT EXISTS ix_music_track_artists_track_artist
    ON flora_core.music_track_artists (track_uuid, artist_uuid);

CREATE UNIQUE INDEX IF NOT EXISTS uq_music_track_artists_track_sort
    ON flora_core.music_track_artists (track_uuid, sort_order);

CREATE TABLE IF NOT EXISTS flora_core.music_favorites (
    user_uuid  uuid        NOT NULL,
    track_uuid uuid        NOT NULL,
    created_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (user_uuid, track_uuid),
    CONSTRAINT fk_music_favorites_track
        FOREIGN KEY (track_uuid) REFERENCES flora_core.music_tracks (track_uuid)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_music_favorites_track_uuid
    ON flora_core.music_favorites (track_uuid);

CREATE INDEX IF NOT EXISTS ix_music_favorites_user_created
    ON flora_core.music_favorites (user_uuid, created_at DESC);

CREATE TABLE IF NOT EXISTS flora_core.music_playlists (
    playlist_uuid   uuid                    NOT NULL PRIMARY KEY,
    owner_user_uuid uuid                    NOT NULL,
    title           character varying(200)  NOT NULL,
    cover_color_id  character varying(50)   NOT NULL,
    created_at      timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS ix_music_playlists_owner_created
    ON flora_core.music_playlists (owner_user_uuid, created_at DESC);

CREATE TABLE IF NOT EXISTS flora_core.music_playlist_tracks (
    playlist_uuid uuid        NOT NULL,
    track_uuid    uuid        NOT NULL,
    position      integer     NOT NULL,
    added_at      timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (playlist_uuid, track_uuid),
    CONSTRAINT fk_music_playlist_tracks_playlist
        FOREIGN KEY (playlist_uuid) REFERENCES flora_core.music_playlists (playlist_uuid)
        ON DELETE CASCADE,
    CONSTRAINT fk_music_playlist_tracks_track
        FOREIGN KEY (track_uuid) REFERENCES flora_core.music_tracks (track_uuid)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_music_playlist_tracks_playlist_position
    ON flora_core.music_playlist_tracks (playlist_uuid, position);

CREATE INDEX IF NOT EXISTS ix_music_playlist_tracks_track_uuid
    ON flora_core.music_playlist_tracks (track_uuid);
