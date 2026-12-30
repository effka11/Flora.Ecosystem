-- Trusted-device approval relay (e2e_security.md §Devices, errata-8):
-- the approving (source) device relays its short-lived `trustedDeviceApprovalToken`
-- with the stored D2D envelope; the server binds the token to the epoch and the
-- target device before storing it, and `GET .../recover-key` returns it to the
-- target for `unlock-complete`. Nullable: envelopes posted without an approval
-- (re-sends, recovery-phrase flow) keep NULL and the target uses its own proof.
ALTER TABLE flora_core.user_device_recovery_envelopes
    ADD COLUMN trusted_device_approval_token TEXT;

ALTER TABLE flora_core.user_device_recovery_envelopes
    ADD CONSTRAINT ck_user_device_recovery_envelopes_approval_token
        CHECK (trusted_device_approval_token IS NULL
               OR length(trusted_device_approval_token) BETWEEN 1 AND 4096);
