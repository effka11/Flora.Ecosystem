-- FCS-2 (FSCP v2) approve record (documents/security/fscp_v2.md §3.4; D30; task
-- FCS2-3a-2b / wave-5 G1). Additive only: one new table; v1 rows are never read,
-- mutated or backfilled. The migration has not been applied yet, so the table
-- shape is extended in place.
--
-- Approve v2 binds `newDeviceKeyId` + both signing keys to an approving device of
-- the same epoch. `POST .../approve` writes this row together with both halves of
-- the approve signature and `approved_at`; `GET .../devices/{deviceId}/approve`
-- returns them to the client for the pending-target D2D wrap (§10.4). `PUT
-- .../bundle` accepts an active bundle for a pending device only when it matches
-- this record (§3.2: "Approve without an active bundle leaves the device pending";
-- an active bundle after approve keeps revision 1).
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
    approval_signature_base64_url TEXT NOT NULL,
    approval_ml_dsa65_signature_base64_url TEXT NOT NULL,
    approved_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_device_approvals_v2
        PRIMARY KEY (user_uuid, key_epoch_id, device_uuid),
    CONSTRAINT ck_user_device_approvals_v2_keys CHECK (
        new_device_signing_ed25519_public_key_base64_url <> ''
        AND new_device_signing_ml_dsa65_public_key_base64_url <> ''
    ),
    CONSTRAINT ck_user_device_approvals_v2_signatures CHECK (
        approval_signature_base64_url <> ''
        AND approval_ml_dsa65_signature_base64_url <> ''
    ),
    CONSTRAINT ck_user_device_approvals_v2_self CHECK (
        device_uuid <> approving_device_uuid
    )
);

-- `GET .../devices/{deviceId}/approve` looks the record up by device without an
-- epoch in the path; the index covers the owner-scoped read and the
-- "primary epoch, latest" order.
CREATE INDEX ix_user_device_approvals_v2_device
    ON flora_core.user_device_approvals_v2 (user_uuid, device_uuid, approved_at DESC);
