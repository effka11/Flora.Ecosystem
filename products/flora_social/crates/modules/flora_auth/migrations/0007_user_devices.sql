-- Account device registry (login identity + block state) and session device columns.
--
-- A device is identified by the stable client-installed UUID (the same id used
-- by the FSCP v2 device registry). `user_devices` stores display metadata and
-- the block marker; trust itself lives in Messaging's trusted-device registry
-- exposed via the `TrustedDeviceVerifier` port, so there is one source of truth.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's objects):
--   DROP INDEX IF EXISTS flora_core.ix_user_sessions_user_device;
--   ALTER TABLE flora_core.user_sessions
--       DROP COLUMN IF EXISTS device_uuid,
--       DROP COLUMN IF EXISTS device_name,
--       DROP COLUMN IF EXISTS platform;
--   DROP TABLE IF EXISTS flora_core.user_devices;

ALTER TABLE flora_core.user_sessions
    ADD COLUMN IF NOT EXISTS device_uuid UUID,
    ADD COLUMN IF NOT EXISTS device_name TEXT,
    ADD COLUMN IF NOT EXISTS platform TEXT;

CREATE INDEX IF NOT EXISTS ix_user_sessions_user_device
    ON flora_core.user_sessions (user_uuid, device_uuid);

CREATE TABLE IF NOT EXISTS flora_core.user_devices (
    user_uuid UUID NOT NULL,
    device_uuid UUID NOT NULL,
    device_name TEXT NOT NULL,
    platform TEXT,
    first_seen_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL,
    last_ip TEXT,
    blocked_at TIMESTAMPTZ,
    CONSTRAINT pk_user_devices PRIMARY KEY (user_uuid, device_uuid),
    CONSTRAINT ck_user_devices_device_name CHECK (char_length(device_name) BETWEEN 1 AND 120)
);

CREATE INDEX IF NOT EXISTS ix_user_devices_user_seen
    ON flora_core.user_devices (user_uuid, last_seen_at DESC);
