-- FCS-2 send idempotency/replay store (`fscp_v2.md` §7 step 7/§7.16a; D37/D42;
-- task FCS2-3a-2a). Additive only: v1 tables are not read, mutated or backfilled.
--
-- `(sender_user_uuid, wire_message_uuid)` — exact-replay key из §7.7. `wire_sha256`
-- сравнивается побайтово: совпадение → хранимый результат, расхождение → 409
-- `messaging.e2e.wire.message_uuid_conflict`. Результат хранится рядом, чтобы
-- exact replay возвращал его независимо от retained `bundleRevision` окна,
-- статуса устройства и удаления `user_messages`-строки.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's objects):
--   DROP TABLE IF EXISTS flora_core.user_message_send_replays_v2;

CREATE TABLE flora_core.user_message_send_replays_v2 (
    sender_user_uuid UUID NOT NULL,
    wire_message_uuid UUID NOT NULL,
    persisted_message_uuid UUID NOT NULL,
    receiver_user_uuid UUID NOT NULL,
    wire_sha256 BYTEA NOT NULL,
    encrypted_for_sender TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_user_message_send_replays_v2
        PRIMARY KEY (sender_user_uuid, wire_message_uuid),
    CONSTRAINT ck_user_message_send_replays_v2_wire_sha256
        CHECK (octet_length(wire_sha256) = 32),
    CONSTRAINT ck_user_message_send_replays_v2_wire
        CHECK (octet_length(encrypted_for_sender) BETWEEN 1 AND 300000)
);
