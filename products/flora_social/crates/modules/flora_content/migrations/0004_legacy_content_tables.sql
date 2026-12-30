-- Legacy content tables created by the pre-Rust EF model in production.
-- Minimal local baselines omit them; IF NOT EXISTS keeps existing databases
-- untouched while completing fresh ones.

CREATE TABLE IF NOT EXISTS flora_core.community_avatars (
    uuid         uuid                       NOT NULL PRIMARY KEY,
    community_id uuid                       NOT NULL,
    content_type character varying(100)     NOT NULL,
    data         bytea                      NOT NULL,
    created_at   timestamptz                NOT NULL,
    CONSTRAINT fk_community_avatars_community
        FOREIGN KEY (community_id) REFERENCES flora_core.communities (community_id)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_community_avatars_community_id
    ON flora_core.community_avatars (community_id);

CREATE TABLE IF NOT EXISTS flora_core.post_comments (
    comment_uuid        uuid        NOT NULL PRIMARY KEY,
    post_uuid           uuid        NOT NULL,
    author_user_uuid    uuid        NOT NULL,
    content             text        NOT NULL,
    created_at          timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    is_deleted          boolean     NOT NULL DEFAULT false,
    deleted_at          timestamptz NULL,
    parent_comment_uuid uuid        NULL,
    CONSTRAINT fk_post_comments_post
        FOREIGN KEY (post_uuid) REFERENCES flora_core.user_posts (post_uuid)
        ON DELETE CASCADE,
    CONSTRAINT fk_post_comments_parent
        FOREIGN KEY (parent_comment_uuid) REFERENCES flora_core.post_comments (comment_uuid)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_post_comments_author_user_uuid
    ON flora_core.post_comments (author_user_uuid);

CREATE INDEX IF NOT EXISTS ix_post_comments_post_uuid
    ON flora_core.post_comments (post_uuid);

CREATE INDEX IF NOT EXISTS ix_post_comments_parent_comment_uuid
    ON flora_core.post_comments (parent_comment_uuid);

CREATE INDEX IF NOT EXISTS ix_post_comments_post_parent_created
    ON flora_core.post_comments (post_uuid, parent_comment_uuid, created_at);

CREATE TABLE IF NOT EXISTS flora_core.post_likes (
    post_uuid  uuid        NOT NULL,
    user_uuid  uuid        NOT NULL,
    created_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (post_uuid, user_uuid),
    CONSTRAINT fk_post_likes_post
        FOREIGN KEY (post_uuid) REFERENCES flora_core.user_posts (post_uuid)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_post_likes_post_uuid
    ON flora_core.post_likes (post_uuid);

CREATE TABLE IF NOT EXISTS flora_core.post_reposts (
    post_uuid  uuid        NOT NULL,
    user_uuid  uuid        NOT NULL,
    created_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (post_uuid, user_uuid),
    CONSTRAINT fk_post_reposts_post
        FOREIGN KEY (post_uuid) REFERENCES flora_core.user_posts (post_uuid)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_post_reposts_post_uuid
    ON flora_core.post_reposts (post_uuid);

CREATE TABLE IF NOT EXISTS flora_core.post_views (
    post_uuid uuid        NOT NULL,
    user_uuid uuid        NOT NULL,
    viewed_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (post_uuid, user_uuid),
    CONSTRAINT fk_post_views_post
        FOREIGN KEY (post_uuid) REFERENCES flora_core.user_posts (post_uuid)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_post_views_post_uuid
    ON flora_core.post_views (post_uuid);

CREATE TABLE IF NOT EXISTS flora_core.post_drafts (
    draft_uuid       uuid                    NOT NULL PRIMARY KEY,
    author_user_uuid uuid                    NOT NULL,
    community_id     uuid                    NULL,
    label            character varying(50)   NOT NULL,
    content          text                    NOT NULL,
    created_at       timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at       timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS ix_post_drafts_author_community
    ON flora_core.post_drafts (author_user_uuid, community_id);

CREATE INDEX IF NOT EXISTS ix_post_drafts_author_user_uuid
    ON flora_core.post_drafts (author_user_uuid);

ALTER TABLE flora_core.post_videos
    ADD COLUMN IF NOT EXISTS compatibility_content_type character varying(100) NULL;

ALTER TABLE flora_core.post_videos
    ADD COLUMN IF NOT EXISTS compatibility_data bytea NULL;
