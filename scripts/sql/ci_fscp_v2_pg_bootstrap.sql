-- CI-only bootstrap for the FCS-2 v2 messaging PostgreSQL suite.
-- This is not a production migration: the two v1 tables below predate the
-- repository migrations (they exist in the production baseline), while the v2
-- store reads them for the account FSM and idempotency. Without them the
-- `fscp_v2_pg` suite fails on a fresh CI database.
--
-- Keep the shape in lockstep with the queries in
-- `products/flora_social/crates/modules/flora_messaging/src/infrastructure/fscp_v2.rs`
-- (`account_state`, `apply_state_transition`, `idempotency_outcome`,
-- `record_idempotency_in_tx`).

CREATE SCHEMA IF NOT EXISTS flora_core AUTHORIZATION flora;
GRANT ALL ON SCHEMA flora_core TO flora;
SET search_path TO flora_core, public;

CREATE TABLE IF NOT EXISTS flora_core.user_e2e_account_states (
    user_uuid  uuid        NOT NULL PRIMARY KEY,
    state      text        NOT NULL,
    "freeze"   boolean     NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE TABLE IF NOT EXISTS flora_core.user_e2e_idempotency_records (
    idempotency_key   uuid        NOT NULL PRIMARY KEY,
    user_uuid         uuid        NOT NULL,
    operation         text        NOT NULL,
    request_body_hash text        NOT NULL,
    created_at        timestamptz NOT NULL,
    expires_at        timestamptz NOT NULL
);
