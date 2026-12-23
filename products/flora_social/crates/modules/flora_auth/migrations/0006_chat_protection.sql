-- "Chat protection from untrusted devices" (Settings -> Security).
--
-- Higher-level opt-in: while on, untrusted devices cannot read or send
-- messages, and the history protection setting is effectively on and locked
-- in the UI. History protection stays stored in
-- `require_new_device_approval`; its effective value is
-- `require_new_device_approval OR require_chat_protection_from_untrusted_devices`,
-- so turning chat protection off restores the stored history state.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's object):
--   ALTER TABLE flora_core.user_accounts
--       DROP COLUMN IF EXISTS require_chat_protection_from_untrusted_devices;

ALTER TABLE flora_core.user_accounts
    ADD COLUMN IF NOT EXISTS require_chat_protection_from_untrusted_devices boolean NOT NULL DEFAULT false;
