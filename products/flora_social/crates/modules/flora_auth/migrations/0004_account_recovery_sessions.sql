-- Fresh account-recovery sessions (fscp_v2.md §3.7, D41).
--
-- The v1 account-recovery flow (email OTP -> password-reset complete) reuses the
-- existing `password_reset_grants` row as the Auth-owned recovery session: on a
-- successful completion the row's purpose moves to `account_recovery` and its
-- expiry is extended, so the same token verifies `POST .../epochs` from `locked`
-- and can no longer complete another password change. Additive: existing rows
-- default to the one-shot password grant.
--
-- Rollback (flora-migrate is up-only; operator drops only this migration's objects):
--   DROP INDEX IF EXISTS flora_core.ix_password_reset_grants_purpose_expires_at;
--   ALTER TABLE flora_core.password_reset_grants DROP COLUMN IF EXISTS purpose;

ALTER TABLE flora_core.password_reset_grants
    ADD COLUMN IF NOT EXISTS purpose text NOT NULL DEFAULT 'password_reset';

CREATE INDEX IF NOT EXISTS ix_password_reset_grants_purpose_expires_at
    ON flora_core.password_reset_grants (purpose, expires_at);
