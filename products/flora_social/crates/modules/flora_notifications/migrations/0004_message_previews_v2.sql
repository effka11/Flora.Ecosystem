-- Notification preview v2 store (documents/security/fscp_v2.md §14; task FCS2-4a).
-- Additive only: a new table. Legacy v1 preview capability columns on
-- flora_core.user_push_tokens ("SecurePreviewVersion", "PreviewKeyId",
-- "PreviewPublicKey") are left untouched and are never read by the v2 path;
-- they are decommissioned with the v1 client flow (FCS2-7a).
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's objects):
--   DROP TABLE IF EXISTS flora_core.user_message_previews_v2;
--
-- Rows hold the exact opaque `fscpnp2:` wire; the server never stores preview
-- plaintext or an installation private key. `preview_id` is the envelope id and
-- is not unique across messages: a client may resubmit the same preview for the
-- same message/installation, which the upsert replaces.
--
-- `envelope` bounds the base64url container of the §14 12 KiB JSON payload:
-- 4/3 * 12288 = 16384 chars plus the `fscpnp2:` prefix (8).

CREATE TABLE flora_core.user_message_previews_v2 (
    recipient_user_uuid UUID NOT NULL,
    wire_message_uuid UUID NOT NULL,
    recipient_installation_uuid UUID NOT NULL,
    preview_id UUID NOT NULL,
    sender_user_uuid UUID NOT NULL,
    conversation_uuid UUID NOT NULL,
    recipient_preview_key_id UUID NOT NULL,
    envelope TEXT NOT NULL,
    issued_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_message_previews_v2
        PRIMARY KEY (recipient_user_uuid, wire_message_uuid, recipient_installation_uuid),
    CONSTRAINT ck_user_message_previews_v2_envelope
        CHECK (octet_length(envelope) BETWEEN 1 AND 16392),
    CONSTRAINT ck_user_message_previews_v2_window
        CHECK (expires_at > issued_at)
);

CREATE INDEX ix_user_message_previews_v2_expiry
    ON flora_core.user_message_previews_v2 (expires_at);
