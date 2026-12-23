-- Structured payload for actionable notifications (`login_alert`).
--
-- Additive nullable JSONB column; existing rows and non-actionable types keep
-- NULL and clients must ignore unknown payloads. Rollback (flora-migrate is
-- up-only; operator drops only this migration's object):
--   ALTER TABLE flora_core.user_notifications
--       DROP COLUMN IF EXISTS payload_json;

ALTER TABLE flora_core.user_notifications
    ADD COLUMN IF NOT EXISTS payload_json JSONB;
