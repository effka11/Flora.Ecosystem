//! Short-lived in-process consents for automatic approval of pending devices
//! (FCS-2, feature `fcs2`).
//!
//! `POST .../devices/{deviceUuid}/auto-approve-consent` records a consent bound
//! to `(userUuid, keyEpochId, deviceUuid)` after a fresh Auth step-up. The
//! consent lets `GET .../pending-devices` advertise the device in
//! `autoApproveDeviceUuids`. Entries are additive and in-process: no DB
//! migration, and the TTL is evaluated against the caller's server clock on
//! every read.

use std::collections::HashMap;
use std::sync::Mutex;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Consent lifetime from the successful step-up confirmation, in seconds.
pub const AUTO_APPROVE_CONSENT_TTL_SECONDS: i64 = 300;

type ConsentKey = (Uuid, Uuid, Uuid);

/// In-process `(userUuid, keyEpochId, deviceUuid) -> expiresAt` store.
#[derive(Debug, Default)]
pub struct AutoApproveConsents {
    entries: Mutex<HashMap<ConsentKey, OffsetDateTime>>,
}

impl AutoApproveConsents {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records or refreshes the consent; expiry is `now + 300 s`. Expired
    /// entries are pruned on write so the map stays bounded.
    pub fn register(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        device_uuid: Uuid,
        now: OffsetDateTime,
    ) {
        let expires_at = now + Duration::seconds(AUTO_APPROVE_CONSENT_TTL_SECONDS);
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.retain(|_, expires_at| *expires_at > now);
        entries.insert((user_uuid, key_epoch_id, device_uuid), expires_at);
    }

    /// `true` while a consent exists and has not expired (`now < expiresAt`).
    #[must_use]
    pub fn is_active(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        device_uuid: Uuid,
        now: OffsetDateTime,
    ) -> bool {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries
            .get(&(user_uuid, key_epoch_id, device_uuid))
            .is_some_and(|expires_at| *expires_at > now)
    }

    /// Drops expired entries and returns how many were removed.
    pub fn prune_expired(&self, now: OffsetDateTime) -> usize {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = entries.len();
        entries.retain(|_, expires_at| *expires_at > now);
        before - entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn now() -> OffsetDateTime {
        datetime!(2026-12-17 12:00:00 UTC)
    }

    #[test]
    fn consent_lives_until_the_ttl_boundary() {
        let consents = AutoApproveConsents::new();
        let (user, epoch, device) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        consents.register(user, epoch, device, now());

        assert!(consents.is_active(user, epoch, device, now()));
        assert!(consents.is_active(
            user,
            epoch,
            device,
            now() + Duration::seconds(AUTO_APPROVE_CONSENT_TTL_SECONDS - 1)
        ));
        assert!(!consents.is_active(
            user,
            epoch,
            device,
            now() + Duration::seconds(AUTO_APPROVE_CONSENT_TTL_SECONDS)
        ));
    }

    #[test]
    fn consent_is_scoped_to_user_epoch_and_device() {
        let consents = AutoApproveConsents::new();
        let (user, epoch, device) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        consents.register(user, epoch, device, now());

        assert!(!consents.is_active(Uuid::from_u128(9), epoch, device, now()));
        assert!(!consents.is_active(user, Uuid::from_u128(9), device, now()));
        assert!(!consents.is_active(user, epoch, Uuid::from_u128(9), now()));
    }

    #[test]
    fn prune_expired_drops_only_stale_consents() {
        let consents = AutoApproveConsents::new();
        let (user, epoch) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let stale = Uuid::from_u128(3);
        let live = Uuid::from_u128(4);
        consents.register(user, epoch, stale, now());
        consents.register(user, epoch, live, now() + Duration::seconds(100));

        assert_eq!(consents.prune_expired(now() + Duration::seconds(300)), 1);
        assert!(!consents.is_active(user, epoch, stale, now() + Duration::seconds(300)));
        assert!(consents.is_active(user, epoch, live, now() + Duration::seconds(300)));
    }
}
