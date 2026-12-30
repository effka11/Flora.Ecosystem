-- FCS-2 (FSCP v2) contracts server state (documents/security/fscp_v2.md revision 21;
-- task FCS2-3a-1). Additive only: new tables, no v1 rows are read, mutated or
-- backfilled; v1 C#-era tables (`user_device_keys`, `user_e2e_key_backups`,
-- `user_e2e_recovery_backups`, `user_e2e_keys`) are untouched.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's objects):
--   DROP TABLE IF EXISTS flora_core.user_device_pre_key_leases_v2;
--   DROP TABLE IF EXISTS flora_core.user_device_key_bundle_revisions_v2;
--   DROP TABLE IF EXISTS flora_core.user_device_keys_v2;
--   DROP TABLE IF EXISTS flora_core.user_e2e_recovery_backups_v2;
--   DROP TABLE IF EXISTS flora_core.user_e2e_key_backups_v2;
--   DROP TABLE IF EXISTS flora_core.user_e2e_key_epochs_v2;

-- KeyEpochPublicIdentity v2 + per-v2-primary-epoch watermark (fscp_v2.md §3.2/§10.1/§10.3;
-- D26/D35/D45/D48): обе половины account identity пишутся атомарно; watermark стартует
-- с 0, первая v2 revision — 1. v1 identity-строки не апгрейдятся.
CREATE TABLE flora_core.user_e2e_key_epochs_v2 (
    user_uuid UUID NOT NULL,
    key_epoch_id UUID NOT NULL,
    status TEXT NOT NULL,
    is_primary BOOLEAN NOT NULL DEFAULT FALSE,
    epoch_account_identity_public_key_base64_url TEXT NOT NULL,
    epoch_account_identity_ml_dsa65_public_key_base64_url TEXT NOT NULL,
    last_backup_revision BIGINT NOT NULL DEFAULT 0,
    last_recovery_revision BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_e2e_key_epochs_v2 PRIMARY KEY (user_uuid, key_epoch_id),
    CONSTRAINT ck_user_e2e_key_epochs_v2_status
        CHECK (status IN ('active', 'locked', 'recovered', 'retired')),
    CONSTRAINT ck_user_e2e_key_epochs_v2_identity CHECK (
        epoch_account_identity_public_key_base64_url <> ''
        AND epoch_account_identity_ml_dsa65_public_key_base64_url <> ''
    ),
    CONSTRAINT ck_user_e2e_key_epochs_v2_watermarks CHECK (
        last_backup_revision >= 0
        AND last_recovery_revision >= 0
    )
);

-- Один current primary epoch на пользователя (D45: primary меняется только через
-- `POST epochs`/§3.7); partial unique index допускает старые locked/retired epochs.
CREATE UNIQUE INDEX ux_user_e2e_key_epochs_v2_primary
    ON flora_core.user_e2e_key_epochs_v2 (user_uuid)
    WHERE is_primary;

-- Published `UserDeviceKey` v2: pending/active bundle, `bundleRevision` и server-side
-- lifecycle/`status` (fscp_v2.md §3.2–§3.4; D30/D42/D54).
-- `account_identity_*` — security-поля подписанного bundle, продублированы для
-- атомарного сравнения с `KeyEpochPublicIdentity` (D54); у `pending`/`revoked`-до-approve
-- их может не быть.
CREATE TABLE flora_core.user_device_keys_v2 (
    user_uuid UUID NOT NULL,
    key_epoch_id UUID NOT NULL,
    device_uuid UUID NOT NULL,
    device_key_id UUID NOT NULL,
    status TEXT NOT NULL,
    bundle_revision BIGINT NOT NULL,
    bundle_canonical_json TEXT NOT NULL,
    account_identity_ed25519_public_key_base64_url TEXT,
    account_identity_ml_dsa65_public_key_base64_url TEXT,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ,
    CONSTRAINT pk_user_device_keys_v2 PRIMARY KEY (user_uuid, key_epoch_id, device_uuid),
    CONSTRAINT ux_user_device_keys_v2_device_key_id
        UNIQUE (user_uuid, key_epoch_id, device_key_id),
    CONSTRAINT ck_user_device_keys_v2_status
        CHECK (status IN ('pending', 'active', 'revoked')),
    CONSTRAINT ck_user_device_keys_v2_bundle_revision CHECK (bundle_revision >= 1),
    CONSTRAINT ck_user_device_keys_v2_bundle_bytes
        CHECK (octet_length(bundle_canonical_json) BETWEEN 1 AND 131072),
    CONSTRAINT ck_user_device_keys_v2_identity_halves CHECK (
        (account_identity_ed25519_public_key_base64_url IS NULL)
        = (account_identity_ml_dsa65_public_key_base64_url IS NULL)
    ),
    CONSTRAINT ck_user_device_keys_v2_active_identity CHECK (
        status <> 'active'
        OR account_identity_ed25519_public_key_base64_url IS NOT NULL
    ),
    CONSTRAINT ck_user_device_keys_v2_revoked_at CHECK (
        status <> 'revoked' OR revoked_at IS NOT NULL
    )
);

CREATE INDEX ix_user_device_keys_v2_status
    ON flora_core.user_device_keys_v2 (user_uuid, key_epoch_id, status);

-- Retained previous active bundle revisions for the first acceptance of an in-flight
-- non-stored wire (fscp_v2.md §3.2; D42/S9; FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS
-- = 1800). `PUT .../bundle` still requires `stored + 1`; stored exact replay never
-- consults this table.
CREATE TABLE flora_core.user_device_key_bundle_revisions_v2 (
    user_uuid UUID NOT NULL,
    key_epoch_id UUID NOT NULL,
    device_uuid UUID NOT NULL,
    bundle_revision BIGINT NOT NULL,
    bundle_canonical_json TEXT NOT NULL,
    accepted_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_device_key_bundle_revisions_v2
        PRIMARY KEY (user_uuid, key_epoch_id, device_uuid, bundle_revision),
    CONSTRAINT ck_user_device_key_bundle_revisions_v2_revision
        CHECK (bundle_revision >= 1),
    CONSTRAINT ck_user_device_key_bundle_revisions_v2_bundle_bytes
        CHECK (octet_length(bundle_canonical_json) BETWEEN 1 AND 131072)
);

CREATE INDEX ix_user_device_key_bundle_revisions_v2_accepted_at
    ON flora_core.user_device_key_bundle_revisions_v2 (accepted_at);

-- Single-OPK lease state: available → reserved → consumed | discarded (fscp_v2.md §3.3/§7;
-- D27/D43/D63). Public halves stay in the published bundle; this table is server state
-- only. `consumed` re-use requires the same sender device and session id.
CREATE TABLE flora_core.user_device_pre_key_leases_v2 (
    user_uuid UUID NOT NULL,
    key_epoch_id UUID NOT NULL,
    device_uuid UUID NOT NULL,
    pre_key_id UUID NOT NULL,
    recipient_device_key_id UUID NOT NULL,
    state TEXT NOT NULL,
    lease_id UUID,
    reserved_by_device_uuid UUID,
    expires_at TIMESTAMPTZ,
    consumed_sender_device_uuid UUID,
    consumed_session_id TEXT,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_device_pre_key_leases_v2
        PRIMARY KEY (user_uuid, key_epoch_id, device_uuid, pre_key_id),
    CONSTRAINT ux_user_device_pre_key_leases_v2_lease_id UNIQUE (lease_id),
    CONSTRAINT ck_user_device_pre_key_leases_v2_state
        CHECK (state IN ('available', 'reserved', 'consumed', 'discarded')),
    CONSTRAINT ck_user_device_pre_key_leases_v2_available CHECK (
        state <> 'available'
        OR (
            lease_id IS NULL
            AND reserved_by_device_uuid IS NULL
            AND expires_at IS NULL
            AND consumed_sender_device_uuid IS NULL
            AND consumed_session_id IS NULL
        )
    ),
    CONSTRAINT ck_user_device_pre_key_leases_v2_reserved CHECK (
        state NOT IN ('reserved', 'consumed')
        OR (
            lease_id IS NOT NULL
            AND reserved_by_device_uuid IS NOT NULL
            AND expires_at IS NOT NULL
        )
    ),
    CONSTRAINT ck_user_device_pre_key_leases_v2_consumed CHECK (
        state <> 'consumed'
        OR (
            consumed_sender_device_uuid IS NOT NULL
            AND consumed_session_id IS NOT NULL
        )
    ),
    CONSTRAINT ck_user_device_pre_key_leases_v2_consumed_pair CHECK (
        (consumed_sender_device_uuid IS NULL) = (consumed_session_id IS NULL)
    )
);

CREATE INDEX ix_user_device_pre_key_leases_v2_expiry
    ON flora_core.user_device_pre_key_leases_v2 (state, expires_at);

-- `UserE2EKeyBackup` v2 outer record per v2 primary epoch (fscp_v2.md §10.1/§10.3;
-- D26/D35/D44/D45). Ciphertext is opaque; metadata mirrors the signed outer fields.
CREATE TABLE flora_core.user_e2e_key_backups_v2 (
    user_uuid UUID NOT NULL,
    primary_key_epoch_id UUID NOT NULL,
    backup_key_id UUID NOT NULL,
    backup_revision BIGINT NOT NULL,
    epoch_set_revision BIGINT NOT NULL,
    epoch_set_hash_base64_url TEXT NOT NULL,
    record_canonical_json TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_e2e_key_backups_v2 PRIMARY KEY (user_uuid, primary_key_epoch_id),
    CONSTRAINT ck_user_e2e_key_backups_v2_revision CHECK (backup_revision >= 1),
    CONSTRAINT ck_user_e2e_key_backups_v2_epoch_set_revision
        CHECK (epoch_set_revision >= 1),
    CONSTRAINT ck_user_e2e_key_backups_v2_epoch_set_hash
        CHECK (epoch_set_hash_base64_url ~ '^[A-Za-z0-9_-]{43}$')
);

-- `UserE2ERecoveryBackup` v2: один current record на пользователя (D33); rotation
-- заменяет строку и требует `recoveryRevision == stored + 1`; watermark — на
-- primary-epoch строке `user_e2e_key_epochs_v2`. Legacy v1 records не читаются.
CREATE TABLE flora_core.user_e2e_recovery_backups_v2 (
    user_uuid UUID NOT NULL,
    recovery_key_id UUID NOT NULL,
    recovery_revision BIGINT NOT NULL,
    primary_key_epoch_id UUID NOT NULL,
    epoch_set_revision BIGINT NOT NULL,
    epoch_set_hash_base64_url TEXT NOT NULL,
    record_canonical_json TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ,
    CONSTRAINT pk_user_e2e_recovery_backups_v2 PRIMARY KEY (user_uuid),
    CONSTRAINT ux_user_e2e_recovery_backups_v2_key_id UNIQUE (recovery_key_id),
    CONSTRAINT ck_user_e2e_recovery_backups_v2_revision CHECK (recovery_revision >= 1),
    CONSTRAINT ck_user_e2e_recovery_backups_v2_epoch_set_revision
        CHECK (epoch_set_revision >= 1),
    CONSTRAINT ck_user_e2e_recovery_backups_v2_epoch_set_hash
        CHECK (epoch_set_hash_base64_url ~ '^[A-Za-z0-9_-]{43}$')
);
