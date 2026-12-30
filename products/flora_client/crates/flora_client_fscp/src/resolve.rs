//! Device-side material resolve — `resolveFscpMaterialOnDevice` from
//! `products/fscp/ts/src/bootstrap.ts`.
//!
//! The orchestrator the login path calls once per account: it decides whether this device already
//! holds usable E2E material, must restore it from the account's password backup, or may create a
//! fresh identity. Every side effect is pulled through a port, so the module stays inside the
//! crate's I/O-free contract (`architecture.md` §8.1):
//!
//! - reads and writes go to [`E2eApi`] / [`KeyStorage`];
//! - the whole critical section runs inside [`OwnerSerializer::run`], which the *host* backs with
//!   real mutual exclusion (the TS used a module-level `Map` — a global this crate may not own);
//! - the default deadline is built inside that gate, from the injected [`Clock`], so queue time is
//!   never charged against the resolve budget;
//! - the identity branch draws from the injected [`Rng`] — the single platform entropy source
//!   (`architecture.md` §8.1) — fed to the kernel's `SecureRandom` façade rather than a second
//!   generator.
//!
//! # Control flow (parity with the TS critical section)
//!
//! 1. Load local material; a load failure is an `Err` (the TS throws and `syncFscpOnLogin` catches).
//! 2. `forceRestoreFromBackupOnLogin` + password: read the backup — `404` falls through, any other
//!    failure becomes a soft `restore_failure_result`; then restore, then reconcile with the server.
//! 3. `preferBackupOverLocal` + password + local material: read the backup, restore it, read the
//!    server, and adopt the restored material only when `should_prefer_backup_over_local` says so.
//!    A backup that fails AEAD is *not* fatal here — the local profile is validated instead.
//! 4. Local material: read the server (unless step 3 already did) and reconcile, or report an
//!    orphan profile when the account publishes no key.
//! 5. No local material: one retried decision read gathers the e2e state, the server bundle and the
//!    backup; from those, either a new identity is created and published, or the backup is restored
//!    (with a password), or the caller is asked for a password (`needs_restore` /
//!    `backup_not_found`).
//!
//! Soft outcomes (`restore_failure_result`, `orphan_local_profile`, `registration_pending`,
//! `needs_restore`, `backup_not_found`) stay `Ok`; the throw channel of the TS is
//! [`FscpBootstrapError`].
//!
//! The TS `readSnapshot` out-parameter is returned instead of mutated: [`FscpResolveOutcome`]
//! carries both the kernel result and what the resolve actually read, which the login-sync caller
//! passes on and which is never persisted.

use flora_client::{Clock, Rng, TransportError};
use fscp_client::{
    AccountRequiresKeyRestoreParams, E2E_STATE_NOT_INITIALIZED, FscpBackupErrorKind,
    FscpBackupState, FscpBootstrapResult, FscpBootstrapStatus, FscpLocalMaterial,
    FscpPendingOperation, FscpTransportFailureClass, account_requires_key_restore,
    create_initial_fscp_identity, should_prefer_backup_over_local,
};
use fscp_crypto::CryptoError;
use serde_json::Value;

use crate::bootstrap::{
    FscpBootstrapError, FscpPublishOutcome, FscpServerBundle, finalize_restored_material,
    finalize_with_server_pubkey, non_empty, orphan_local_profile_result,
    publish_agreement_public_key, read_bundle_public_key, ready_result,
    registration_pending_result, restore_failure_result, restore_from_password_backup,
};
use crate::keys::{load_fscp_local_material, normalize_owner, persist_fscp_local_material};
use crate::port::{E2eApi, KeyStorage, OwnerSerializer, Sleeper};
use crate::resilience::{
    FscpDeadline, FscpOperationError, FscpRetryContext, FscpRetryOptions, RetryAttemptObserver,
    create_fscp_deadline, with_fscp_retry,
};

/// Typed view of `GET /api/messaging/e2e/state` — parity with `apiGetE2EState`.
///
/// `state` stays a [`String`] because the kernel's `account_requires_key_restore` compares it
/// against [`E2E_STATE_NOT_INITIALIZED`] as `&str`; a closed enum would have to grow a variant for
/// every future server state. `freeze` is kept because the server answers it and a caller may need
/// to surface it; the resolve itself does not branch on it, exactly as the TS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpE2eState {
    /// The messaging E2E state; [`E2E_STATE_NOT_INITIALIZED`] when the server omitted or blanked it.
    pub state: String,
    /// Whether the account is frozen server-side.
    pub freeze: bool,
}

impl FscpE2eState {
    /// Read the state from a raw server payload, applying the TS defaults.
    ///
    /// `state` is the first `state` / `State` string and falls back to
    /// [`E2E_STATE_NOT_INITIALIZED`] when the field is missing, of another type, or empty (the TS
    /// `readStr(...) || "not_initialized"`); `freeze` is the first `freeze` / `Freeze` boolean,
    /// defaulting to `false` (`readBool`).
    #[must_use]
    pub fn from_value(value: &Value) -> Self {
        let state = ["state", "State"]
            .iter()
            .find_map(|key| value.get(*key).and_then(Value::as_str))
            .filter(|text| !text.is_empty())
            .map_or_else(|| E2E_STATE_NOT_INITIALIZED.to_owned(), str::to_owned);
        let freeze = ["freeze", "Freeze"]
            .iter()
            .find_map(|key| value.get(*key).and_then(Value::as_bool))
            .unwrap_or(false);
        Self { state, freeze }
    }
}

/// What the resolve knows about the account's key backup at a point in time.
///
/// The TS models this as a loose `{ raw?: unknown; state?: FscpBackupState }` and then asks
/// `"raw" in knownBackup`; the three cases are made explicit here so no caller can confuse "no
/// backup exists" with "a payload we have not opened yet":
///
/// - [`FscpKnownBackup::Missing`] — the `GET` answered `404` (the state is assigned by the reader,
///   never by the kernel classifier);
/// - [`FscpKnownBackup::Raw`] — a payload was read but not yet opened: the TS `{ raw }`, which
///   counts as *not* missing when `has_key_backup` is derived;
/// - [`FscpKnownBackup::Classified`] — a payload plus the state the restore attempt proved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpKnownBackup {
    /// No backup on the server.
    Missing,
    /// A payload read from the server and not yet opened.
    Raw(Value),
    /// A payload together with the state a restore attempt established.
    Classified {
        /// The payload that was opened.
        raw: Value,
        /// The readability the attempt proved.
        state: FscpBackupState,
    },
}

impl FscpKnownBackup {
    /// The payload, when one was read: the TS `"raw" in knownBackup` test.
    #[must_use]
    pub fn raw(&self) -> Option<&Value> {
        match self {
            Self::Missing => None,
            Self::Raw(raw) | Self::Classified { raw, .. } => Some(raw),
        }
    }

    /// The readability, when it is known: the TS `knownBackup.state`.
    #[must_use]
    pub fn state(&self) -> Option<FscpBackupState> {
        match self {
            Self::Missing => Some(FscpBackupState::Missing),
            Self::Raw(_) => None,
            Self::Classified { state, .. } => Some(*state),
        }
    }

    /// Whether the backup is known to be absent — the TS `state !== "missing"` test, inverted.
    #[must_use]
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Missing)
            || matches!(
                self,
                Self::Classified {
                    state: FscpBackupState::Missing,
                    ..
                }
            )
    }
}

/// What the resolve read, handed to the login-sync caller — the TS `ResolveReadSnapshot`.
///
/// Output-only and never persisted: it lets `syncFscpOnLogin` reuse a read the resolve already paid
/// for instead of issuing the same `GET` twice.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FscpReadSnapshot {
    /// The messaging e2e state, once read.
    pub e2e_state: Option<FscpE2eState>,
    /// The backup state, once read.
    pub backup: Option<FscpKnownBackup>,
}

/// Result of one resolve: the kernel outcome plus what the resolve read on the way.
#[derive(Debug)]
pub struct FscpResolveOutcome {
    /// Status, material and failure class of the attempt.
    pub bootstrap: FscpBootstrapResult,
    /// State the resolve read; the TS `readSnapshot` out-parameter.
    pub reads: FscpReadSnapshot,
}

/// The ports one resolve pulls its side effects through.
///
/// Bundled into a struct — rather than passed as nine arguments — for the same reason as
/// [`FscpRetryContext`]: the retry surface travels as one value and a single [`FscpDeadline`] can
/// cover every idempotent read of the resolve. `rng` is held mutably and directly (not inside a
/// [`FscpRetryContext`]) because the context borrows it mutably and therefore cannot be reused
/// across the several retried reads of one resolve; `resolve_fscp_material_on_device` reborrows it
/// into a fresh context for each `with_fscp_retry` call and for every delegated finalize.
pub struct FscpResolvePorts<'a, A, S, Ser, C, Sl, R, O> {
    /// Server calls.
    pub api: &'a A,
    /// Profile persistence.
    pub storage: &'a mut S,
    /// Owner-scoped mutex the host implements; the deadline starts inside it.
    pub serializer: &'a Ser,
    /// Wall clock the default deadline reads exactly once, inside the gate.
    pub clock: &'a C,
    /// Timer for retry backoff.
    pub sleeper: &'a Sl,
    /// Entropy for a newly created identity (and for retry jitter).
    pub rng: &'a mut R,
    /// Retry tuning (attempts, backoff, jitter).
    pub retry_options: &'a FscpRetryOptions,
    /// Retry-attempt observer (`()` is a no-op).
    pub observer: &'a O,
}

/// The inputs of one resolve that are not ports.
#[derive(Clone, Copy)]
pub struct FscpResolveOptions<'a> {
    /// Owner account id, normalised inside the resolve (`trim().to_lowercase()`, the TS rule).
    pub owner_user_uuid: &'a str,
    /// Account password, when the caller has one; `None` means "cannot restore yet".
    pub account_password: Option<&'a str>,
    /// Mobile: adopt the backup when the local keys are stale (web passes `false`).
    pub prefer_backup_over_local: bool,
    /// Mobile login: always restore from the password backup, ignoring local storage.
    pub force_restore_from_backup_on_login: bool,
    /// Shared wall-clock budget; `None` builds the default *inside* the owner gate.
    pub deadline: Option<FscpDeadline<'a>>,
}

impl core::fmt::Debug for FscpResolveOptions<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpResolveOptions")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field(
                "account_password",
                &self.account_password.map(|_| "<redacted>"),
            )
            .field("prefer_backup_over_local", &self.prefer_backup_over_local)
            .field(
                "force_restore_from_backup_on_login",
                &self.force_restore_from_backup_on_login,
            )
            .field("deadline", &self.deadline)
            .finish()
    }
}

/// `resolveFscpMaterialOnDevice`: decide what this device should do about the account's E2E keys.
///
/// The whole critical section runs inside [`OwnerSerializer::run`], so two resolves for one owner
/// never interleave observations of storage. An owner that is empty after normalisation returns
/// `needs_restore` immediately without touching storage, the server or the serializer, exactly as
/// the TS.
///
/// # Errors
///
/// [`FscpBootstrapError`] only for the faults the TS *throws*: a failed load/persist, a failed
/// retried read, a malformed server key, a refused entropy source. Everything the TS returns as a
/// soft result — wrong password, missing backup, orphan profile, pending registration, unknown
/// server state — is `Ok` with the corresponding [`FscpBootstrapStatus`].
pub async fn resolve_fscp_material_on_device<'a, A, S, Ser, C, Sl, R, O>(
    ports: FscpResolvePorts<'a, A, S, Ser, C, Sl, R, O>,
    options: FscpResolveOptions<'a>,
) -> Result<FscpResolveOutcome, FscpBootstrapError<S::Error>>
where
    A: E2eApi,
    S: KeyStorage,
    Ser: OwnerSerializer,
    C: Clock,
    Sl: Sleeper,
    R: Rng,
    O: RetryAttemptObserver,
{
    let owner_norm = normalize_owner(options.owner_user_uuid);
    if owner_norm.is_empty() {
        return Ok(FscpResolveOutcome {
            bootstrap: needs_restore_result(None),
            reads: FscpReadSnapshot::default(),
        });
    }

    let FscpResolvePorts {
        api,
        storage,
        serializer,
        clock,
        sleeper,
        rng,
        retry_options,
        observer,
    } = ports;
    let owner: &str = &owner_norm;

    serializer
        .run(owner, || async move {
            // The default budget starts here, once this call owns the gate: time spent waiting in
            // the queue must not be charged against the resolve.
            let deadline = options
                .deadline
                .unwrap_or_else(|| create_fscp_deadline(clock));
            CriticalSection {
                api,
                storage,
                sleeper,
                rng,
                retry: retry_options,
                observer,
                owner_norm: owner,
                password: options.account_password,
                prefer_backup_over_local: options.prefer_backup_over_local,
                force_restore_from_backup_on_login: options.force_restore_from_backup_on_login,
                deadline,
            }
            .run()
            .await
        })
        .await
}

/// The TS `knownServer: UserE2eKeyBundle | null | undefined` local.
///
/// `undefined` means "not read yet" and triggers the retried read in the local branch; `null` means
/// "read, and the account publishes nothing". A bare `Option` would collapse those two.
enum KnownServer {
    /// No read has happened yet.
    Unread,
    /// A read happened; `None` is the TS `null`.
    Read(Option<Value>),
}

/// What the decision read gathered: the TS `decision` object.
struct FscpServerDecision {
    e2e_state: FscpE2eState,
    server: Option<Value>,
    known_backup: FscpKnownBackup,
}

/// The resolve body, running while the owner gate is held.
struct CriticalSection<'a, A, S, Sl, R, O> {
    api: &'a A,
    storage: &'a mut S,
    sleeper: &'a Sl,
    rng: &'a mut R,
    retry: &'a FscpRetryOptions,
    observer: &'a O,
    owner_norm: &'a str,
    password: Option<&'a str>,
    prefer_backup_over_local: bool,
    force_restore_from_backup_on_login: bool,
    deadline: FscpDeadline<'a>,
}

impl<A, S, Sl, R, O> CriticalSection<'_, A, S, Sl, R, O>
where
    A: E2eApi,
    S: KeyStorage,
    Sl: Sleeper,
    R: Rng,
    O: RetryAttemptObserver,
{
    /// `resolveFscpMaterialInCriticalSection`: the ordered control flow of the module docs.
    async fn run(mut self) -> Result<FscpResolveOutcome, FscpBootstrapError<S::Error>> {
        let mut reads = FscpReadSnapshot::default();

        // 1. Local material. The TS awaits this outside any `try`, so a load failure throws.
        let local = load_fscp_local_material(&*self.storage, self.owner_norm)
            .await
            .map_err(FscpBootstrapError::Storage)?;

        // A pending device identity is not epoch material: the browser enrolled it in the epoch
        // named by the backup metadata and waits for the trusted device. Reconciling it with
        // `user_e2e_keys` would report a permanent key mismatch and drop the identity, so the
        // resolve reports the pending state and leaves the target-side recovery to its caller.
        if let Some(material) = &local
            && material.pending_device_epoch().is_some()
        {
            return Ok(FscpResolveOutcome {
                bootstrap: crate::bootstrap::registration_pending_result(
                    duplicate_material(material),
                    None,
                    FscpPendingOperation::Publish,
                ),
                reads,
            });
        }

        // 2. Mobile login: always restore from the password backup.
        if let (Some(password), true) = (self.password, self.force_restore_from_backup_on_login) {
            let fetched = match self.read_backup().await {
                Ok(raw) => {
                    reads.backup = Some(FscpKnownBackup::Raw(raw.clone()));
                    Some(raw)
                }
                Err(error) if error.failure_class() == FscpTransportFailureClass::NotFound => {
                    // No backup on the server: fall through and validate the local profile.
                    reads.backup = Some(FscpKnownBackup::Missing);
                    None
                }
                Err(error) => {
                    return Ok(FscpResolveOutcome {
                        bootstrap: restore_failure_result(&error, local, None),
                        reads,
                    });
                }
            };

            if let Some(raw) = fetched {
                let restored = match restore_from_password_backup(
                    self.api,
                    self.owner_norm,
                    password,
                    Some(&raw),
                )
                .await
                {
                    Ok(restored) => {
                        reads.backup = Some(FscpKnownBackup::Classified {
                            raw,
                            state: FscpBackupState::Healthy,
                        });
                        restored
                    }
                    Err(error) => {
                        if let Some(state) = backup_state_of(&error) {
                            reads.backup = Some(FscpKnownBackup::Classified { raw, state });
                        }
                        let error: FscpBootstrapError<S::Error> =
                            FscpBootstrapError::Operation(error);
                        return Ok(FscpResolveOutcome {
                            bootstrap: restore_failure_result(&error, local, None),
                            reads,
                        });
                    }
                };

                let soft = duplicate_material(&restored);
                return match self
                    .finalize_restored(restored, FscpServerBundle::Read)
                    .await
                {
                    Ok(bootstrap) => Ok(FscpResolveOutcome { bootstrap, reads }),
                    Err(error) => Ok(FscpResolveOutcome {
                        bootstrap: restore_failure_result(&error, Some(soft), None),
                        reads,
                    }),
                };
            }
        }

        // 3. Mobile: adopt the backup when the local keys are stale.
        let mut known_server = KnownServer::Unread;

        if let (true, Some(password), Some(local_material)) =
            (self.prefer_backup_over_local, self.password, local.as_ref())
        {
            let fetched = match self.read_backup().await {
                Ok(raw) => {
                    reads.backup = Some(FscpKnownBackup::Raw(raw.clone()));
                    Some(raw)
                }
                Err(error) if error.failure_class() == FscpTransportFailureClass::NotFound => {
                    // No server backup: validate and keep local.
                    reads.backup = Some(FscpKnownBackup::Missing);
                    None
                }
                Err(error) => {
                    return Ok(FscpResolveOutcome {
                        bootstrap: restore_failure_result(
                            &error,
                            Some(duplicate_material(local_material)),
                            None,
                        ),
                        reads,
                    });
                }
            };

            if let Some(raw) = fetched {
                match restore_from_password_backup(self.api, self.owner_norm, password, Some(&raw))
                    .await
                {
                    Ok(restored) => {
                        reads.backup = Some(FscpKnownBackup::Classified {
                            raw,
                            state: FscpBackupState::Healthy,
                        });

                        // A failing server read is a throw in the TS, caught into a soft result.
                        let server = match self.read_server_bundle().await {
                            Ok(server) => server,
                            Err(error) => {
                                return Ok(FscpResolveOutcome {
                                    bootstrap: restore_failure_result(
                                        &error,
                                        Some(duplicate_material(local_material)),
                                        None,
                                    ),
                                    reads,
                                });
                            }
                        };
                        known_server = KnownServer::Read(server);
                        let server_ref = match &known_server {
                            KnownServer::Read(server) => server.as_ref(),
                            KnownServer::Unread => None,
                        };
                        let server_pub_key = server_ref
                            .and_then(read_bundle_public_key)
                            .map(str::to_owned);

                        // An undecodable server key is a throw in the TS, and its catch turns it
                        // into a soft result through `restoreFailureResult`.
                        let prefer = match should_prefer_backup_over_local(
                            local_material,
                            &restored,
                            server_pub_key.as_deref(),
                        ) {
                            Ok(prefer) => prefer,
                            Err(error) => {
                                let error: FscpBootstrapError<S::Error> =
                                    FscpBootstrapError::MalformedServerPublicKey(error);
                                return Ok(FscpResolveOutcome {
                                    bootstrap: restore_failure_result(
                                        &error,
                                        Some(duplicate_material(local_material)),
                                        server_pub_key,
                                    ),
                                    reads,
                                });
                            }
                        };

                        if prefer {
                            let soft = duplicate_material(&restored);
                            return match self
                                .finalize_restored(restored, FscpServerBundle::Supplied(server_ref))
                                .await
                            {
                                Ok(bootstrap) => Ok(FscpResolveOutcome { bootstrap, reads }),
                                Err(error) => Ok(FscpResolveOutcome {
                                    bootstrap: restore_failure_result(
                                        &error,
                                        Some(soft),
                                        server_pub_key,
                                    ),
                                    reads,
                                }),
                            };
                        }
                    }
                    Err(error) => {
                        let state = backup_state_of(&error);
                        if state == Some(FscpBackupState::Unreadable) {
                            // A proven-current login password can legitimately fail against an old
                            // backup. Record it and keep validating the local profile; a later
                            // `ensureKeyBackupOnServer` may heal it.
                            reads.backup = Some(FscpKnownBackup::Classified {
                                raw,
                                state: FscpBackupState::Unreadable,
                            });
                        } else {
                            if let Some(state) = state {
                                reads.backup = Some(FscpKnownBackup::Classified { raw, state });
                            }
                            let error: FscpBootstrapError<S::Error> =
                                FscpBootstrapError::Operation(error);
                            return Ok(FscpResolveOutcome {
                                bootstrap: restore_failure_result(
                                    &error,
                                    Some(duplicate_material(local_material)),
                                    None,
                                ),
                                reads,
                            });
                        }
                    }
                }
            }
        }

        // 4. Local material: reconcile it with the server.
        if let Some(local_material) = local {
            let server = match known_server {
                KnownServer::Read(server) => server,
                KnownServer::Unread => match self.read_server_bundle().await {
                    Ok(server) => server,
                    Err(error) => {
                        return Ok(FscpResolveOutcome {
                            bootstrap: restore_failure_result(
                                &error,
                                Some(duplicate_material(&local_material)),
                                None,
                            ),
                            reads,
                        });
                    }
                },
            };

            match server {
                Some(bundle) if non_empty(read_bundle_public_key(&bundle)).is_some() => {
                    let server_pub_key = read_bundle_public_key(&bundle).map(str::to_owned);
                    let soft = duplicate_material(&local_material);
                    return match finalize_with_server_pubkey(
                        self.api,
                        &mut *self.storage,
                        self.owner_norm,
                        local_material,
                        &bundle,
                    )
                    .await
                    {
                        Ok(bootstrap) => Ok(FscpResolveOutcome { bootstrap, reads }),
                        Err(error) => Ok(FscpResolveOutcome {
                            bootstrap: restore_failure_result(&error, Some(soft), server_pub_key),
                            reads,
                        }),
                    };
                }
                _ => {
                    return Ok(FscpResolveOutcome {
                        bootstrap: orphan_local_profile_result(local_material),
                        reads,
                    });
                }
            }
        }

        // 5. No local material: decide from the server in one retried read.
        let decision = match self.decide(reads.backup.clone()).await {
            Ok(decision) => decision,
            Err(error) => {
                // Server state is unknown: never derive `mustRestore = false` and never create a
                // new identity from an unread account.
                return Ok(FscpResolveOutcome {
                    bootstrap: restore_failure_result(&error, None, None),
                    reads,
                });
            }
        };

        reads.e2e_state = Some(decision.e2e_state.clone());
        reads.backup = Some(decision.known_backup.clone());

        let FscpServerDecision {
            e2e_state,
            server,
            known_backup,
        } = decision;
        let server_pub_key = server
            .as_ref()
            .and_then(read_bundle_public_key)
            .map(str::to_owned);
        let must_restore = account_requires_key_restore(AccountRequiresKeyRestoreParams {
            has_server_pub_key: non_empty(server.as_ref().and_then(read_bundle_public_key))
                .is_some(),
            e2e_state: &e2e_state.state,
            has_key_backup: !known_backup.is_missing(),
        });

        if !must_restore {
            // Identity creation and publishing reuse the bootstrap primitives: persist, publish,
            // then persist again with the server-assigned device id. There is deliberately no
            // server read after publishing — this branch does not go through
            // `publish_local_key_confirmed`.
            let identity = self.create_identity()?;
            persist_fscp_local_material(&mut *self.storage, self.owner_norm, &identity)
                .await
                .map_err(FscpBootstrapError::Storage)?;

            let material = match publish_agreement_public_key(self.api, &identity).await {
                FscpPublishOutcome::Failed(_) => {
                    return Ok(FscpResolveOutcome {
                        bootstrap: registration_pending_result(
                            identity,
                            None,
                            FscpPendingOperation::Publish,
                        ),
                        reads,
                    });
                }
                FscpPublishOutcome::Published { device_uuid } => {
                    identity.with_device_uuid_from_server(Some(device_uuid))
                }
            };
            persist_fscp_local_material(&mut *self.storage, self.owner_norm, &material)
                .await
                .map_err(FscpBootstrapError::Storage)?;
            return Ok(FscpResolveOutcome {
                bootstrap: ready_result(material, None),
                reads,
            });
        }

        let Some(password) = self.password else {
            return Ok(FscpResolveOutcome {
                bootstrap: needs_restore_result(server_pub_key),
                reads,
            });
        };

        let Some(raw) = known_backup.raw().cloned() else {
            return Ok(FscpResolveOutcome {
                bootstrap: backup_not_found_result(server_pub_key),
                reads,
            });
        };

        let restored =
            match restore_from_password_backup(self.api, self.owner_norm, password, Some(&raw))
                .await
            {
                Ok(restored) => {
                    reads.backup = Some(FscpKnownBackup::Classified {
                        raw,
                        state: FscpBackupState::Healthy,
                    });
                    restored
                }
                Err(error) => {
                    if let Some(state) = backup_state_of(&error) {
                        reads.backup = Some(FscpKnownBackup::Classified { raw, state });
                    }
                    let error: FscpBootstrapError<S::Error> = FscpBootstrapError::Operation(error);
                    return Ok(FscpResolveOutcome {
                        bootstrap: restore_failure_result(&error, None, server_pub_key),
                        reads,
                    });
                }
            };

        let soft = duplicate_material(&restored);
        match self
            .finalize_restored(restored, FscpServerBundle::Supplied(server.as_ref()))
            .await
        {
            Ok(bootstrap) => Ok(FscpResolveOutcome { bootstrap, reads }),
            Err(error) => Ok(FscpResolveOutcome {
                bootstrap: restore_failure_result(&error, Some(soft), server_pub_key),
                reads,
            }),
        }
    }

    /// Create a new identity and persist it, drawing entropy from the injected [`Rng`].
    ///
    /// The kernel's `SecureRandom` façade is bound to `rng` — the single platform entropy source
    /// (`architecture.md` §8.1) — instead of a second generator; `Rng::next_u64` cannot fail,
    /// but the kernel signature is fallible, so a refusal would surface as
    /// [`FscpBootstrapError::RandomSource`].
    fn create_identity(&mut self) -> Result<FscpLocalMaterial, FscpBootstrapError<S::Error>> {
        let rng = &mut *self.rng;
        let mut fill = |dst: &mut [u8]| -> Result<(), CryptoError> {
            fill_from_rng(rng, dst);
            Ok(())
        };
        let material =
            create_initial_fscp_identity(&mut fill).map_err(FscpBootstrapError::RandomSource)?;
        Ok(material)
    }

    /// `apiGetKeyBackup` under the shared retry budget.
    ///
    /// # Errors
    ///
    /// [`FscpBootstrapError::Operation`] with the last transport failure, or the deadline abort.
    async fn read_backup(&mut self) -> Result<Value, FscpBootstrapError<S::Error>> {
        let api = self.api;
        with_fscp_retry(
            || async {
                api.get_key_backup()
                    .await
                    .map_err(FscpOperationError::Transport)
            },
            self.sleeper,
            &mut *self.rng,
            Some(&self.deadline),
            self.retry,
            self.observer,
        )
        .await
        .map_err(FscpBootstrapError::Operation)
    }

    /// `apiTryGetUserE2ePublicKey` under the shared retry budget.
    ///
    /// # Errors
    ///
    /// [`FscpBootstrapError::Operation`] with the last transport failure, or the deadline abort.
    async fn read_server_bundle(&mut self) -> Result<Option<Value>, FscpBootstrapError<S::Error>> {
        let api = self.api;
        let owner_norm = self.owner_norm;
        with_fscp_retry(
            || async {
                api.try_get_user_e2e_public_key(owner_norm)
                    .await
                    .map_err(FscpOperationError::Transport)
            },
            self.sleeper,
            &mut *self.rng,
            Some(&self.deadline),
            self.retry,
            self.observer,
        )
        .await
        .map_err(FscpBootstrapError::Operation)
    }

    /// The TS decision read: one retried attempt that gathers the e2e state, the server bundle and
    /// the backup (reusing a backup the caller already read, so a `404` is not re-fetched).
    ///
    /// # Errors
    ///
    /// [`FscpBootstrapError::Operation`] with the last transport failure, or the deadline abort.
    async fn decide(
        &mut self,
        known_backup: Option<FscpKnownBackup>,
    ) -> Result<FscpServerDecision, FscpBootstrapError<S::Error>> {
        let api = self.api;
        let owner_norm = self.owner_norm;
        with_fscp_retry(
            || async {
                let e2e_state = api
                    .get_e2e_state()
                    .await
                    .map_err(FscpOperationError::Transport)?;
                let server = api
                    .try_get_user_e2e_public_key(owner_norm)
                    .await
                    .map_err(FscpOperationError::Transport)?;
                let known_backup = match known_backup.clone() {
                    Some(known_backup) => known_backup,
                    None => match api.get_key_backup().await {
                        Ok(raw) => FscpKnownBackup::Raw(raw),
                        Err(error) if is_not_found(&error) => FscpKnownBackup::Missing,
                        Err(error) => return Err(FscpOperationError::Transport(error)),
                    },
                };
                Ok(FscpServerDecision {
                    e2e_state: FscpE2eState::from_value(&e2e_state),
                    server,
                    known_backup,
                })
            },
            self.sleeper,
            &mut *self.rng,
            Some(&self.deadline),
            self.retry,
            self.observer,
        )
        .await
        .map_err(FscpBootstrapError::Operation)
    }

    /// `finalizeRestoredMaterial`: persist the restored material, then reconcile it with the server.
    ///
    /// A fresh [`FscpRetryContext`] is built per call because it borrows `rng` mutably and so
    /// cannot be held across the resolve.
    ///
    /// # Errors
    ///
    /// Whatever [`finalize_restored_material`] reports.
    async fn finalize_restored(
        &mut self,
        material: FscpLocalMaterial,
        server: FscpServerBundle<'_>,
    ) -> Result<FscpBootstrapResult, FscpBootstrapError<S::Error>> {
        let retry = FscpRetryContext {
            sleeper: self.sleeper,
            rng: &mut *self.rng,
            deadline: Some(&self.deadline),
            options: self.retry,
            observer: self.observer,
        };
        finalize_restored_material(
            self.api,
            &mut *self.storage,
            self.owner_norm,
            material,
            server,
            retry,
        )
        .await
    }
}

/// The TS `isApiRequestError(e) && e.status === 404` test for a direct backup read.
fn is_not_found(error: &TransportError) -> bool {
    matches!(error, TransportError::Status { status: 404 })
}

/// The [`FscpBackupState`] a failed backup restore proves — the TS `isFscpBackupError(e)` branch.
///
/// `None` for a failure that is not a backup failure at all (a transport fault), which the TS
/// leaves unclassified in the snapshot.
fn backup_state_of(error: &FscpOperationError) -> Option<FscpBackupState> {
    let FscpOperationError::Backup(backup) = error else {
        return None;
    };
    Some(match backup.kind() {
        FscpBackupErrorKind::AeadAuthFailed => FscpBackupState::Unreadable,
        FscpBackupErrorKind::KdfFailed => FscpBackupState::KdfFailed,
        _ => FscpBackupState::Malformed,
    })
}

/// A byte-for-byte copy of `material`.
///
/// [`FscpLocalMaterial`] is deliberately not `Clone`, but the TS catch branches hand the *same*
/// material object to `restoreFailureResult`, so a soft-failure result has to carry it. The copy is
/// rebuilt from the private halves through the kernel constructor (which zeroizes on drop),
/// mirroring what `sync_fscp_device_uuid` and `finalize_with_server_pubkey` already do internally.
fn duplicate_material(material: &FscpLocalMaterial) -> FscpLocalMaterial {
    material.with_device_uuid_from_server(material.device_uuid_from_server().map(str::to_owned))
}

/// Fill `dst` from the injected [`Rng`], eight bytes per draw.
///
/// This is the crate's only entropy path. [`Rng`] is the single platform RNG source
/// (`architecture.md` §8.1), so the kernel's `SecureRandom` façade is fed from it rather than
/// from a second generator; `Rng::next_u64` cannot fail, while the kernel signature stays fallible
/// because a platform host may. Shared with [`crate::sync`], whose UUID v4 and backup build draw
/// from the same source.
pub(crate) fn fill_from_rng<R: Rng>(rng: &mut R, dst: &mut [u8]) {
    for chunk in dst.chunks_mut(size_of::<u64>()) {
        let word = rng.next_u64().to_le_bytes();
        chunk.copy_from_slice(&word[..chunk.len()]);
    }
}

/// `needs_restore`: the account has E2E state but this device cannot proceed without a password.
///
/// Used both for the empty-owner early return (`server_pub_key` absent) and for the decision branch
/// that knows the server key.
fn needs_restore_result(server_pub_key: Option<String>) -> FscpBootstrapResult {
    FscpBootstrapResult {
        status: FscpBootstrapStatus::NeedsRestore,
        material: None,
        local_pub_key: None,
        server_pub_key,
        pending_operation: None,
        failure: None,
    }
}

/// `backup_not_found`: restore is required but no backup payload exists on the server.
fn backup_not_found_result(server_pub_key: Option<String>) -> FscpBootstrapResult {
    FscpBootstrapResult {
        status: FscpBootstrapStatus::BackupNotFound,
        material: None,
        local_pub_key: None,
        server_pub_key,
        pending_operation: None,
        failure: Some(FscpTransportFailureClass::NotFound),
    }
}
