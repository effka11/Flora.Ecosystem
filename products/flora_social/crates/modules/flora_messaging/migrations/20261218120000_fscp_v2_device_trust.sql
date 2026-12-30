-- Trusted v2 devices (history protection / chat protection from untrusted devices).
--
-- A new device activated while history protection is on (and chat protection is
-- off) may use chats but stays untrusted: it gets no history until a trusted
-- device approves it. Chat protection requires approval before activation, so
-- untrusted devices neither read nor send messages. An active device of the
-- current primary epoch is trusted only when listed here; existing active
-- devices are seeded so enabling a setting never locks out current devices.
-- The email password reset marker (`user_trusted_reset_devices_v2`) still
-- grants trust until the next primary epoch.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's objects):
--   DROP TABLE IF EXISTS flora_core.user_trusted_devices_v2;

CREATE TABLE flora_core.user_trusted_devices_v2 (
    user_uuid UUID NOT NULL,
    device_uuid UUID NOT NULL,
    trusted_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_trusted_devices_v2 PRIMARY KEY (user_uuid, device_uuid)
);

INSERT INTO flora_core.user_trusted_devices_v2 (user_uuid, device_uuid, trusted_at)
SELECT DISTINCT d.user_uuid, d.device_uuid, NOW()
FROM flora_core.user_device_keys_v2 d
JOIN flora_core.user_e2e_key_epochs_v2 e
  ON e.user_uuid = d.user_uuid
 AND e.key_epoch_id = d.key_epoch_id
 AND e.is_primary
WHERE d.status = 'active'
ON CONFLICT DO NOTHING;
