-- Legacy v1 E2E tables created by the pre-Rust EF model in production.
-- Routes still mounted in both profiles read them; minimal local baselines omit
-- them. IF NOT EXISTS keeps existing databases untouched.

CREATE TABLE IF NOT EXISTS flora_core.key_epoch_public_identities (
    user_uuid                                         uuid        NOT NULL,
    key_epoch_id                                      uuid        NOT NULL,
    epoch_account_identity_public_key_base64url       text        NOT NULL,
    created_at                                        timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at                                        timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (user_uuid, key_epoch_id)
);

CREATE TABLE IF NOT EXISTS flora_core.user_device_keys (
    device_uuid                                 uuid                    NOT NULL PRIMARY KEY,
    user_uuid                                   uuid                    NOT NULL,
    key_epoch_id                                uuid                    NOT NULL,
    display_name                                character varying(100)  NOT NULL,
    signing_public_key_base64url                text                    NOT NULL,
    agreement_public_key_base64url              text                    NOT NULL,
    signed_by_epoch_account_identity_base64url  text                    NULL,
    status                                      character varying(20)   NOT NULL,
    created_at                                  timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_seen_at                                timestamptz             NULL,
    revoked_at                                  timestamptz             NULL
);

CREATE INDEX IF NOT EXISTS ix_user_device_keys_user_epoch_created
    ON flora_core.user_device_keys (user_uuid, key_epoch_id, created_at);

CREATE INDEX IF NOT EXISTS ix_user_device_keys_user_epoch_status
    ON flora_core.user_device_keys (user_uuid, key_epoch_id, status);

CREATE TABLE IF NOT EXISTS flora_core.user_e2e_key_backups (
    user_uuid                 uuid                    NOT NULL PRIMARY KEY,
    version                   integer                 NOT NULL,
    backup_revision           integer                 NOT NULL,
    backup_key_id             uuid                    NOT NULL,
    primary_key_epoch_id      uuid                    NOT NULL,
    epoch_set_revision        integer                 NOT NULL,
    epoch_set_hash_base64url  text                    NOT NULL,
    kdf_name                  character varying(50)   NOT NULL,
    kdf_memory_kib            integer                 NOT NULL,
    kdf_iterations            integer                 NOT NULL,
    kdf_parallelism           integer                 NOT NULL,
    kdf_salt_base64url        text                    NOT NULL,
    aead_name                 character varying(50)   NOT NULL,
    aead_nonce_base64url      text                    NOT NULL,
    ciphertext_base64url      text                    NOT NULL,
    created_at                timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at                timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS flora_core.user_e2e_recovery_backups (
    recovery_key_id           uuid                    NOT NULL PRIMARY KEY,
    user_uuid                 uuid                    NOT NULL,
    version                   integer                 NOT NULL,
    recovery_revision         integer                 NOT NULL,
    primary_key_epoch_id      uuid                    NOT NULL,
    epoch_set_revision        integer                 NOT NULL,
    epoch_set_hash_base64url  text                    NOT NULL,
    wordlist_id               character varying(100)  NOT NULL,
    words_count               integer                 NOT NULL,
    kdf_name                  character varying(50)   NOT NULL,
    kdf_memory_kib            integer                 NOT NULL,
    kdf_iterations            integer                 NOT NULL,
    kdf_parallelism           integer                 NOT NULL,
    kdf_salt_base64url        text                    NOT NULL,
    aead_name                 character varying(50)   NOT NULL,
    aead_nonce_base64url      text                    NOT NULL,
    ciphertext_base64url      text                    NOT NULL,
    created_at                timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at                timestamptz             NOT NULL DEFAULT CURRENT_TIMESTAMP,
    used_at                   timestamptz             NULL
);

CREATE INDEX IF NOT EXISTS ix_user_e2e_recovery_backups_user_created
    ON flora_core.user_e2e_recovery_backups (user_uuid, created_at DESC);

CREATE INDEX IF NOT EXISTS ix_user_e2e_recovery_backups_user_recovery_key
    ON flora_core.user_e2e_recovery_backups (user_uuid, recovery_key_id);
