-- Optional new-device approval (Settings -> Security).
--
-- Off by default: any device that proves the account password may activate and
-- open the account key backup. When on, a new device stays pending until an
-- active device approves it. Toggling the flag requires email confirmation.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's object):
--   ALTER TABLE flora_core.user_accounts
--       DROP COLUMN IF EXISTS require_new_device_approval;

ALTER TABLE flora_core.user_accounts
    ADD COLUMN IF NOT EXISTS require_new_device_approval boolean NOT NULL DEFAULT false;
