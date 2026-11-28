-- FCS-2 (FSCP v2) approve record (documents/security/fscp_v2.md §3.4; D30; task
-- FCS2-3a-2b). Additive only: одна новая таблица, v1-строки не читаются и не
-- мутируются.
--
-- Approve v2 связывает `newDeviceKeyId` + обе signing key с approving-устройством
-- той же epoch. `POST .../approve` пишет эту строку; `PUT .../bundle` с active
-- bundle для pending-устройства принимает только совпадающую запись (§3.2: "Approve
-- без active bundle оставляет устройство pending"; active bundle после approve
-- сохраняет revision 1).
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's objects):
--   DROP TABLE IF EXISTS flora_core.user_device_approvals_v2;

CREATE TABLE flora_core.user_device_approvals_v2 (
    user_uuid UUID NOT NULL,
    key_epoch_id UUID NOT NULL,
    device_uuid UUID NOT NULL,
    device_key_id UUID NOT NULL,
    approving_device_uuid UUID NOT NULL,
    new_device_signing_ed25519_public_key_base64_url TEXT NOT NULL,
    new_device_signing_ml_dsa65_public_key_base64_url TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_device_approvals_v2
        PRIMARY KEY (user_uuid, key_epoch_id, device_uuid),
    CONSTRAINT ck_user_device_approvals_v2_keys CHECK (
        new_device_signing_ed25519_public_key_base64_url <> ''
        AND new_device_signing_ml_dsa65_public_key_base64_url <> ''
    ),
    CONSTRAINT ck_user_device_approvals_v2_self CHECK (
        device_uuid <> approving_device_uuid
    )
);
