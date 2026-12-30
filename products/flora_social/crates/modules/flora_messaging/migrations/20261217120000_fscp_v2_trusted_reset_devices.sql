-- Trusted device of the last completed email password reset.
--
-- The device that completed a reset becomes trusted even though every v2
-- device row is revoked and the account enters `Locked`: it may change the
-- new-device approval setting while the new primary epoch is being created.
-- The marker is removed atomically when `POST epochs` installs the next
-- primary epoch (the genesis device is then active and trusted through the
-- normal registry rule).
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's object):
--   DROP TABLE IF EXISTS flora_core.user_trusted_reset_devices_v2;

CREATE TABLE flora_core.user_trusted_reset_devices_v2 (
    user_uuid UUID NOT NULL,
    device_uuid UUID NOT NULL,
    trusted_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_trusted_reset_devices_v2 PRIMARY KEY (user_uuid)
);
