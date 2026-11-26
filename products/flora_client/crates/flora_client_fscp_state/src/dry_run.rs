//! Dry-run of the production import (`W2c2` rehearsal, `P3-4b`).
//!
//! The production import is gated behind the keyring/meta MAC and `FscpEpochCheck`
//! (`client_state_envelope.md` §6/§7); until that gate opens, only a rehearsal is allowed. The
//! rehearsal reads the production namespace and reports what the import *would* write:
//!
//! - [`dry_run_production_import`] takes the store by shared reference, so no write is reachable
//!   from here — the read-only property is structural, not a flag;
//! - the caller opens the production namespace, so shadow envelopes are invisible: `profile_id` is
//!   part of every IndexedDB key (`p3_3c5_idb_state.md` §2);
//! - legacy sources, the shadow namespace and the import marker are not touched — the driver that
//!   collects them is read-only by construction (`legacy_state_migration.md` §2.3).
//!
//! An existing production envelope is reported as already present: deciding whether it belongs to
//! the same `migration_id` would need the production DEK, which does not exist before the gate.

use flora_client_state::{EnvelopeError, StateKind, StateStore};

use crate::import::ShadowImportPlan;

/// What a production import would do, per kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductionDryRun {
    /// Normalized account the plan belongs to.
    pub account_id: String,
    /// Production namespace the rehearsal read (`social.web.v1` for Social web).
    pub profile_id: String,
    /// Kinds whose slot is empty and that the import would write.
    pub would_write: Vec<StateKind>,
    /// Kinds that already hold an envelope and would be left alone.
    pub already_present: Vec<StateKind>,
}

impl ProductionDryRun {
    /// Render the result for the wasm facade: `{accountId, profileId, wouldWrite, alreadyPresent}`.
    ///
    /// Kind names are the frozen wire strings, so the driver never maps variants.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        let names = |kinds: &[StateKind]| {
            kinds
                .iter()
                .map(|kind| serde_json::Value::from(kind.as_str()))
                .collect::<Vec<_>>()
        };
        serde_json::json!({
            "accountId": self.account_id,
            "profileId": self.profile_id,
            "wouldWrite": names(&self.would_write),
            "alreadyPresent": names(&self.already_present),
        })
    }
}

/// Why the rehearsal stopped.
#[derive(Debug, thiserror::Error)]
pub enum DryRunError<StoreError: std::error::Error + 'static> {
    /// The storage engine failed while reading.
    #[error("state store failed")]
    Store(#[source] StoreError),
    /// A stored envelope has an unknown newer format: fail closed, never overwrite
    /// (`client_state_envelope.md` §6).
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
}

/// Report what `plan` would write into the namespace `store` is bound to.
///
/// # Errors
///
/// [`DryRunError::Store`] when the read fails, [`DryRunError::Envelope`] when a stored envelope has
/// an unknown newer version.
pub async fn dry_run_production_import<S: StateStore>(
    store: &S,
    plan: &ShadowImportPlan,
) -> Result<ProductionDryRun, DryRunError<S::Error>> {
    let mut would_write = Vec::new();
    let mut already_present = Vec::new();

    for step in &plan.steps {
        match store.read(step.kind).await.map_err(DryRunError::Store)? {
            None => would_write.push(step.kind),
            Some(envelope) => {
                envelope.check_version()?;
                already_present.push(step.kind);
            }
        }
    }

    Ok(ProductionDryRun {
        account_id: plan.account_id.clone(),
        profile_id: plan.profile_id.clone(),
        would_write,
        already_present,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

    use flora_client_state::{Aead, ClientStateEnvelope};
    use fscp_client::FscpProfileRecord;

    use super::*;
    use crate::import::{ShadowImportInput, plan_shadow_import};

    struct ThreadWaker(Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut context = Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => thread::park(),
            }
        }
    }

    #[derive(Debug)]
    enum MemoryError {
        Envelope(EnvelopeError),
    }

    impl std::fmt::Display for MemoryError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Envelope(error) => error.fmt(formatter),
            }
        }
    }

    impl std::error::Error for MemoryError {}

    impl From<EnvelopeError> for MemoryError {
        fn from(error: EnvelopeError) -> Self {
            Self::Envelope(error)
        }
    }

    /// In-memory production namespace; the rehearsal must leave it exactly as found.
    #[derive(Default)]
    struct MemoryStore {
        slots: RefCell<HashMap<StateKind, ClientStateEnvelope>>,
    }

    impl StateStore for MemoryStore {
        type Error = MemoryError;

        async fn read(&self, kind: StateKind) -> Result<Option<ClientStateEnvelope>, Self::Error> {
            Ok(self.slots.borrow().get(&kind).cloned())
        }

        async fn write(&mut self, envelope: ClientStateEnvelope) -> Result<(), Self::Error> {
            self.slots.borrow_mut().insert(envelope.kind, envelope);
            Ok(())
        }

        async fn remove(&mut self, kind: StateKind) -> Result<(), Self::Error> {
            self.slots.borrow_mut().remove(&kind);
            Ok(())
        }
    }

    fn profile() -> FscpProfileRecord {
        FscpProfileRecord {
            agreement_private_b64: "agreement-private".to_owned(),
            signing_private_b64: "signing-private".to_owned(),
            device_uuid_from_server: Some("device-1".to_owned()),
            device_agreement_private_b64: None,
            device_signing_private_b64: None,
            pending_device_epoch: None,
        }
    }

    fn plan(profile: &FscpProfileRecord) -> ShadowImportPlan {
        plan_shadow_import(&ShadowImportInput {
            account_id: " Alice ",
            profile_id: "social.web.v1",
            legacy_owner: None,
            profile: Some(profile),
            key_backup: None,
        })
        .expect("the planner accepts this input")
    }

    fn envelope(kind: StateKind, version: u16) -> ClientStateEnvelope {
        ClientStateEnvelope::sealed(
            version,
            kind,
            1,
            "dek-1".to_owned(),
            Aead::Aes256Gcm,
            vec![0x42; 12],
            vec![0x01],
        )
        .expect("12-byte nonce matches AES-256-GCM")
    }

    #[test]
    fn an_empty_namespace_reports_every_kind_as_pending_and_writes_nothing() {
        let store = MemoryStore::default();
        let plan = plan(&profile());

        let report = block_on(dry_run_production_import(&store, &plan)).expect("dry run");

        assert_eq!(report.account_id, "alice");
        assert_eq!(report.profile_id, "social.web.v1");
        assert_eq!(report.would_write, vec![StateKind::FscpProfile]);
        assert!(report.already_present.is_empty());
        assert!(
            store.slots.borrow().is_empty(),
            "the rehearsal must not write the production namespace"
        );
    }

    #[test]
    fn an_existing_envelope_is_already_present() {
        let mut store = MemoryStore::default();
        let plan = plan(&profile());
        block_on(store.write(envelope(StateKind::FscpProfile, 1))).expect("seed");

        let report = block_on(dry_run_production_import(&store, &plan)).expect("dry run");

        assert!(report.would_write.is_empty());
        assert_eq!(report.already_present, vec![StateKind::FscpProfile]);
        assert_eq!(
            store.slots.borrow().len(),
            1,
            "nothing added, nothing removed"
        );
    }

    #[test]
    fn an_unknown_newer_envelope_fails_closed() {
        let mut store = MemoryStore::default();
        let plan = plan(&profile());
        block_on(store.write(envelope(StateKind::FscpProfile, 2))).expect("seed a newer format");

        let error = block_on(dry_run_production_import(&store, &plan))
            .expect_err("a newer format must not be reported as importable");

        assert!(matches!(
            error,
            DryRunError::Envelope(EnvelopeError::UnsupportedVersion { found: 2 })
        ));
        assert_eq!(
            store.slots.borrow().len(),
            1,
            "the stored record is untouched"
        );
    }

    #[test]
    fn the_report_is_the_driver_shape() {
        let store = MemoryStore::default();
        let plan = plan(&profile());
        let report = block_on(dry_run_production_import(&store, &plan)).expect("dry run");

        let json = report.to_json();
        assert_eq!(json["accountId"], "alice");
        assert_eq!(json["profileId"], "social.web.v1");
        assert_eq!(json["wouldWrite"], serde_json::json!(["fscp.profile"]));
        assert_eq!(json["alreadyPresent"], serde_json::json!([]));
    }
}
