-- Encrypted chat history backup v2 (variant 3, `fscp_v2.md` §10.5).
--
-- One opaque record per account, encrypted on the client with the account
-- password (Argon2id + XChaCha20-Poly1305). The server stores only canonical
-- outer JSON and its opaque metadata; it never decrypts the ciphertext and
-- never sees the password. Access is gated by history protection: untrusted
-- devices do not receive the record until a trusted device approves them.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's object):
--   DROP TABLE IF EXISTS flora_core.user_e2e_history_backups_v2;

CREATE TABLE flora_core.user_e2e_history_backups_v2 (
    user_uuid UUID NOT NULL,
    history_revision BIGINT NOT NULL,
    history_backup_key_id UUID NOT NULL,
    primary_key_epoch_id UUID NOT NULL,
    record_canonical_json TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_e2e_history_backups_v2 PRIMARY KEY (user_uuid),
    CONSTRAINT ck_user_e2e_history_backups_v2_revision CHECK (history_revision >= 1),
    CONSTRAINT ck_user_e2e_history_backups_v2_bytes
        CHECK (octet_length(record_canonical_json) BETWEEN 1 AND 8388608)
);
