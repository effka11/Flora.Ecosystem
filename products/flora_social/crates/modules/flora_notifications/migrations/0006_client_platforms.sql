-- Legacy client platform table created by the pre-Rust EF model in production.
-- Minimal local baselines omit it; IF NOT EXISTS keeps existing databases
-- untouched while completing fresh ones.

CREATE TABLE IF NOT EXISTS flora_core.user_client_platforms (
    user_uuid  uuid                    NOT NULL,
    platform   character varying(16)   NOT NULL,
    updated_at timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (user_uuid, platform)
);

CREATE INDEX IF NOT EXISTS ix_user_client_platforms_platform_user
    ON flora_core.user_client_platforms (platform, user_uuid);
