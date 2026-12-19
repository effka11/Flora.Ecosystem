-- One-time nonces of per-request FCS-2 device proofs (`fscp_v2.md` §3.4).
--
-- A signed proof binds `(userUuid, method, pathAndQuery, timestamp, nonce)` to the
-- device signing keys. Each nonce is recorded once per (user, device); replaying a
-- proof inside the timestamp skew window is refused. Expired rows are deleted when
-- a new nonce is recorded; the lifetime covers the whole validity window of a proof
-- accepted near the future bound of the skew.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's object):
--   DROP TABLE IF EXISTS flora_core.user_device_request_nonces_v2;

CREATE TABLE flora_core.user_device_request_nonces_v2 (
    user_uuid UUID NOT NULL,
    device_uuid UUID NOT NULL,
    nonce_base64_url TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_device_request_nonces_v2
        PRIMARY KEY (user_uuid, device_uuid, nonce_base64_url),
    CONSTRAINT ck_user_device_request_nonces_v2_length
        CHECK (char_length(nonce_base64_url) BETWEEN 16 AND 64)
);

CREATE INDEX idx_user_device_request_nonces_v2_expires_at
    ON flora_core.user_device_request_nonces_v2 (expires_at);
