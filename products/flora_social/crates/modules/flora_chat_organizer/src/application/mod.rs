//! Application: put/get the opaque FSCP-ORG blob with optimistic concurrency.
//!
//! The v1 `fscporg1:` path is unchanged. Under the `fcs2` feature a
//! `fscporg2:` wire is validated by [`organizer_v2::OrganizerV2Service`]
//! (`fscp_v2.md` §13) before it reaches the same `stored + 1` CAS; the payload
//! is never decrypted and never logged.

#[cfg(feature = "fcs2")]
pub mod organizer_v2;

use std::sync::Arc;

use flora_chat_organizer_contracts::ChatOrganizerBlobDto;
use flora_shared::time_fmt::format_utc_millis;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::infrastructure::OrganizerRepo;

#[derive(Debug)]
pub enum PutOrganizerError {
    BadRequest(String),
    Conflict(String),
    Internal(String),
    /// The v2 device registry is not wired or the owner has no v2 primary
    /// epoch; the server cannot validate the envelope, so the write is refused
    /// instead of stored unchecked (`503`).
    #[cfg(feature = "fcs2")]
    Unavailable(String),
}

#[derive(Clone)]
pub struct OrganizerService {
    repo: Arc<OrganizerRepo>,
    #[cfg(feature = "fcs2")]
    organizer_v2: organizer_v2::OrganizerV2Service,
}

impl OrganizerService {
    pub fn new(repo: Arc<OrganizerRepo>) -> Self {
        Self {
            repo,
            #[cfg(feature = "fcs2")]
            organizer_v2: organizer_v2::OrganizerV2Service::new(Arc::new(
                flora_chat_organizer_contracts::NoopOrganizerDeviceRegistryPort,
            )),
        }
    }

    /// Attach the owner device-registry port (`fcs2` only).
    #[cfg(feature = "fcs2")]
    #[must_use]
    pub fn with_device_registry(
        mut self,
        registry: Arc<dyn flora_chat_organizer_contracts::OrganizerDeviceRegistryPort>,
    ) -> Self {
        self.organizer_v2 = organizer_v2::OrganizerV2Service::new(registry);
        self
    }

    pub async fn get(&self, owner: Uuid) -> Result<Option<ChatOrganizerBlobDto>, String> {
        let Some(stored) = self.repo.get(owner).await.map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        Ok(Some(ChatOrganizerBlobDto {
            revision: stored.revision,
            wire: stored.wire,
            updated_at: format_utc_millis(stored.updated_at).map_err(|e| e.to_string())?,
        }))
    }

    pub async fn put(&self, owner: Uuid, wire: &str) -> Result<(), PutOrganizerError> {
        #[cfg(feature = "fcs2")]
        if fscp_core::v2::is_organizer_v2_wire(wire) {
            return self.put_v2(owner, wire).await;
        }

        let summary = fscp_core::try_validate_organizer_wire(wire, owner)
            .map_err(PutOrganizerError::BadRequest)?;
        fscp_core::verify_organizer_signature(wire).map_err(PutOrganizerError::BadRequest)?;

        self.persist(owner, summary.revision, wire).await
    }

    /// §13 validation followed by the same `stored + 1` CAS as v1.
    #[cfg(feature = "fcs2")]
    async fn put_v2(&self, owner: Uuid, wire: &str) -> Result<(), PutOrganizerError> {
        let envelope = match self.organizer_v2.validate(owner, wire).await {
            Ok(envelope) => envelope,
            Err(organizer_v2::OrganizerV2Reject::Malformed(rule)) => {
                return Err(PutOrganizerError::BadRequest(format!(
                    "fscporg2 wire rejected: {rule}"
                )));
            }
            Err(organizer_v2::OrganizerV2Reject::OwnerMismatch) => {
                return Err(PutOrganizerError::BadRequest(
                    "fscporg2 wire: ownerUserUuid does not match the authenticated user".into(),
                ));
            }
            Err(organizer_v2::OrganizerV2Reject::EpochMismatch) => {
                return Err(PutOrganizerError::BadRequest(
                    "fscporg2 wire: keyEpochId is not the current primary epoch".into(),
                ));
            }
            Err(organizer_v2::OrganizerV2Reject::RecipientsMismatch) => {
                return Err(PutOrganizerError::BadRequest(
                    "fscporg2 wire: recipients are not the active owner devices".into(),
                ));
            }
            Err(organizer_v2::OrganizerV2Reject::SenderKeyMismatch) => {
                return Err(PutOrganizerError::BadRequest(
                    "fscporg2 wire: senderSigningPublicKey is not an active device key".into(),
                ));
            }
            Err(organizer_v2::OrganizerV2Reject::SignatureInvalid) => {
                return Err(PutOrganizerError::BadRequest(
                    "fscporg2 wire: signature verification failed".into(),
                ));
            }
            Err(organizer_v2::OrganizerV2Reject::RegistryUnavailable) => {
                return Err(PutOrganizerError::Unavailable(
                    "organizer v2 device registry is unavailable".into(),
                ));
            }
        };
        let revision = i64::try_from(envelope.revision).map_err(|_| {
            PutOrganizerError::BadRequest("fscporg2 wire: revision is out of range".into())
        })?;
        self.persist(owner, revision, wire).await
    }

    async fn persist(
        &self,
        owner: Uuid,
        revision: i64,
        wire: &str,
    ) -> Result<(), PutOrganizerError> {
        let written = self
            .repo
            .put_if_next_revision(owner, revision, wire, OffsetDateTime::now_utc())
            .await
            .map_err(|e| PutOrganizerError::Internal(e.to_string()))?;

        if !written {
            let current = self
                .repo
                .get(owner)
                .await
                .map_err(|e| PutOrganizerError::Internal(e.to_string()))?;
            let current_rev = current.map(|b| b.revision).unwrap_or(0);
            return Err(PutOrganizerError::Conflict(format!(
                "Chat organizer revision conflict: expected {}, have {}.",
                current_rev + 1,
                revision
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    #[test]
    fn bad_wire_rejected_by_fscp_core_before_persist() {
        let owner = Uuid::nil();
        let err = fscp_core::try_validate_organizer_wire("fscp1:not-org", owner).unwrap_err();
        assert!(
            err.contains("fscporg1") || err.contains("префикс"),
            "unexpected: {err}"
        );
    }

    #[test]
    fn verify_signature_rejects_garbage_org_prefix_payload() {
        // Structurally invalid — signature verify fails after prefix check or parse.
        let err = fscp_core::verify_organizer_signature("fscporg1:AAAA").unwrap_err();
        assert!(!err.is_empty());
    }

    /// The dispatch predicate is the only thing the v1 path relies on: a v2
    /// wire is never fed to the v1 validator, and a v1 wire never reaches the
    /// v2 validator.
    #[cfg(feature = "fcs2")]
    #[test]
    fn v2_dispatch_predicate_is_prefix_exact() {
        assert!(fscp_core::v2::is_organizer_v2_wire("fscporg2:AAAA"));
        assert!(!fscp_core::v2::is_organizer_v2_wire("fscporg1:AAAA"));
        assert!(!fscp_core::v2::is_organizer_v2_wire("fscp2:AAAA"));
    }
}
