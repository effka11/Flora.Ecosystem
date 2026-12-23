-- FSCP epoch store (client_state_envelope.md §6; ADR-16 rev 20.2 errata):
-- монотонный server watermark на пользователя. Epoch-check принимает primitives
-- только вперёд; отставание клиента возвращает re-unlock, молчаливый reset запрещён.
-- Rollback (flora-migrate is up-only; operator):
--   DROP TABLE IF EXISTS flora_core.user_fscp_epoch_watermarks;

CREATE TABLE flora_core.user_fscp_epoch_watermarks (
    user_uuid UUID NOT NULL,
    last_epoch BIGINT NOT NULL,
    last_sequence BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_fscp_epoch_watermarks PRIMARY KEY (user_uuid),
    CONSTRAINT ck_user_fscp_epoch_watermarks_epoch CHECK (last_epoch >= 0),
    CONSTRAINT ck_user_fscp_epoch_watermarks_sequence CHECK (last_sequence >= 0)
);
