//! Модуль Messaging. Перенос — Фаза 4, вместе с Notifications (architecture.md §6).
//! Перед правками E2E-поверхности обязателен skill `/flora-fscp-e2e`; владелец — таблица §6.0.
//!
//! FSCP wire validation — functional product `products/fscp` (`fscp_core`).
//! HTTP: unread-count + conversations + messages + assets + E2E + legacy `/api/auth/conversations*`/`messages*` + e2e-public-key при `Messaging:ServeNative=true`.

pub mod application;
pub mod http;
pub mod infrastructure;
pub mod password_reset_hook;

use std::sync::Arc;

use flora_auth_contracts::AccountDirectory;
use flora_messaging_contracts::{
    MessageReadNotifier, MessageSentNotifier, MessageTypingNotifier, PushPreviewTargetProvider,
};
use flora_users_contracts::{
    AccountSanctionStatus, AccountSanctions, FeedAuthorProfiles, MessagesAccess,
    OnlineStatusAccess, UserPresence,
};
use sqlx::PgPool;
use time::OffsetDateTime;

use crate::application::{
    AssetService, ChatListService, ConversationService, E2eEpochService, E2eKeyBackupService,
    FrankingService, FrankingSigner, FscpEpochCheckService, GroupService, MessagingMediaSigning,
    parse_franking_seed, parse_reviewer_uuids,
};
use crate::http::MessagingState;
use crate::infrastructure::{
    ChatListRepo, E2eProofTokens, FrankingRepo, GroupRepo, MessagingAssetRepo, MessagingRepo,
};

pub use crate::application::MessagingMediaSigning as MessagingMediaSigner;

/// Auth port: whether `device_uuid` is an active device of the user's primary v2 epoch.
#[cfg(feature = "fcs2")]
#[must_use]
pub fn trusted_device_verifier(
    pool: PgPool,
) -> Arc<dyn flora_auth_contracts::TrustedDeviceVerifier> {
    Arc::new(infrastructure::FscpV2TrustedDeviceVerifier::new(pool))
}

/// Re-export FSCP validator for callers that historically used `flora_messaging::fscp`.
pub use fscp_core as fscp;
pub use password_reset_hook::password_reset_hook;

/// Wiring-only: seed и allowlist ревьюеров из конфига хоста. Людей в коде нет.
#[derive(Clone, Default)]
pub struct FrankingHostConfig {
    pub signing_seed: Option<String>,
    pub reviewer_user_uuids: Vec<String>,
}

impl std::fmt::Debug for FrankingHostConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrankingHostConfig")
            .field(
                "signing_seed",
                &self.signing_seed.as_ref().map(|_| "<redacted>"),
            )
            .field("reviewer_user_uuids", &self.reviewer_user_uuids)
            .finish()
    }
}

/// Rust-миграции модуля Messaging (первые после cutover; применяются flora-migrate
/// в таблицу истории `__flora_migrations_messaging`, architecture.md §11.1).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

/// Собранный модуль: защищённый роутер (JWT навешивает flora-social).
pub struct MessagingModule {
    pub router: axum::Router,
    pub asset_cleanup: tokio::task::JoinHandle<()>,
    /// Per-module media signer (`signed_urls.md` §3); `None` when not configured.
    pub media_signing: Option<Arc<MessagingMediaSigning>>,
    /// §14 preview read port: digest/participants/signing keys of a stored wire
    /// (no wire bytes). The host passes it to `flora-notifications`; default
    /// `NoopMessageWireDigestPort` keeps previews fail-closed into generic push.
    #[cfg(feature = "fcs2")]
    pub message_wire_digest: Arc<dyn flora_messaging_contracts::MessageWireDigestPort>,
    /// §14 device-registry read port: active `UserDeviceKey.previewKey` of a
    /// recipient installation (`previewKey: null` → `Absent`, D39).
    #[cfg(feature = "fcs2")]
    pub preview_key_registry: Arc<dyn flora_messaging_contracts::PreviewKeyRegistryPort>,
    /// §13 owner device-registry read port for organizer v2 validation. The
    /// organizer module never reads these tables; the host composes
    /// `flora-chat-organizer` with this port.
    #[cfg(feature = "fcs2")]
    pub organizer_device_registry:
        Arc<dyn flora_chat_organizer_contracts::OrganizerDeviceRegistryPort>,
}

/// Пустой роутер (ServeNative=false / нет пула) — gateway-fallback отдаёт в .NET.
pub fn router() -> axum::Router {
    axum::Router::new()
}

/// `account_sanctions` — право записи санкции; его получает только Messaging,
/// потому что закрытие franking-заявки и есть акт модерации.
/// `account_status` — read-only статус для write-gate роутера.
///
/// `step_up` не передаётся: порт Auth должен вставить хост через
/// [`compose_with_step_up`]; `compose` остаётся fail-closed для bootstrap step-up
/// (D29): любой `POST epochs` из `active` получит `epochs.step_up_required`.
#[allow(clippy::too_many_arguments)]
pub fn compose(
    pool: PgPool,
    accounts: Arc<dyn AccountDirectory>,
    profiles: Arc<dyn FeedAuthorProfiles>,
    presence: Arc<dyn UserPresence>,
    online_access: Arc<dyn OnlineStatusAccess>,
    messages_access: Arc<dyn MessagesAccess>,
    account_sanctions: Arc<dyn AccountSanctions>,
    account_status: Arc<dyn AccountSanctionStatus>,
    sent_notifier: Arc<dyn MessageSentNotifier>,
    typing_notifier: Arc<dyn MessageTypingNotifier>,
    read_notifier: Arc<dyn MessageReadNotifier>,
    preview_targets: Arc<dyn PushPreviewTargetProvider>,
    e2e_token_secret: Option<Vec<u8>>,
    franking_host: FrankingHostConfig,
    media_signing: Option<flora_shared::media_signing::MediaSigningHost>,
) -> MessagingModule {
    compose_with_step_up(
        pool,
        accounts,
        profiles,
        presence,
        online_access,
        messages_access,
        account_sanctions,
        account_status,
        sent_notifier,
        typing_notifier,
        read_notifier,
        preview_targets,
        e2e_token_secret,
        franking_host,
        media_signing,
        None,
        None,
        None,
    )
}

/// The same `compose` with the `stepUpToken` verifier port (D29) and the fresh
/// account-recovery session port (§3.7/D41). The host passes the `flora_auth`
/// implementations; Messaging knows neither Auth's secret nor its store.
#[allow(clippy::too_many_arguments)]
pub fn compose_with_step_up(
    pool: PgPool,
    accounts: Arc<dyn AccountDirectory>,
    profiles: Arc<dyn FeedAuthorProfiles>,
    presence: Arc<dyn UserPresence>,
    online_access: Arc<dyn OnlineStatusAccess>,
    messages_access: Arc<dyn MessagesAccess>,
    account_sanctions: Arc<dyn AccountSanctions>,
    account_status: Arc<dyn AccountSanctionStatus>,
    sent_notifier: Arc<dyn MessageSentNotifier>,
    typing_notifier: Arc<dyn MessageTypingNotifier>,
    read_notifier: Arc<dyn MessageReadNotifier>,
    preview_targets: Arc<dyn PushPreviewTargetProvider>,
    e2e_token_secret: Option<Vec<u8>>,
    franking_host: FrankingHostConfig,
    media_signing: Option<flora_shared::media_signing::MediaSigningHost>,
    step_up: Option<Arc<dyn flora_auth_contracts::StepUpTokenVerifier>>,
    recovery_session: Option<Arc<dyn flora_auth_contracts::AccountRecoverySessionVerifier>>,
    device_approval_policy: Option<Arc<dyn flora_auth_contracts::DeviceApprovalPolicy>>,
) -> MessagingModule {
    let cleanup_pool = pool.clone();
    let repo = Arc::new(MessagingRepo::new(pool.clone()));
    let group_repo = Arc::new(GroupRepo::new(pool.clone()));
    let chat_list = Arc::new(ChatListService::new(Arc::new(ChatListRepo::new(
        pool.clone(),
    ))));
    let signer = match franking_host
        .signing_seed
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(raw) => match parse_franking_seed(raw) {
            Some(seed) => Some(Arc::new(FrankingSigner::from_seed(seed))),
            None => {
                tracing::error!(
                    "flora-messaging: Messaging:FrankingSigningSeed невалиден — tagged send fail-closed"
                );
                None
            }
        },
    };
    if signer.is_none() {
        tracing::warn!(
            "flora-messaging: нет валидного Messaging:FrankingSigningSeed — untagged send работает, tagged — messaging.franking.signing_unavailable"
        );
    }
    let franking = Arc::new(FrankingService::new(
        Arc::new(FrankingRepo::new(pool.clone())),
        signer,
        accounts.clone(),
        account_sanctions,
    ));
    merge_reviewers_at_start(&franking, &franking_host.reviewer_user_uuids.join(","));
    let conversations = ConversationService::new(
        repo.clone(),
        accounts.clone(),
        profiles.clone(),
        presence,
        online_access,
        messages_access.clone(),
        sent_notifier.clone(),
        typing_notifier,
        read_notifier,
        preview_targets,
        franking.clone(),
    );
    // FCS-2 (`fcs2` профиль): v2 send path и pre-key lease поверх тех же данных
    // Messaging; default-профиль не содержит ни одного v2-чтения.
    #[cfg(feature = "fcs2")]
    let fscp_v2_store: Arc<dyn crate::application::fscp_v2::types::FscpV2Store> =
        Arc::new(infrastructure::FscpV2PgStore::new(pool.clone()));
    #[cfg(feature = "fcs2")]
    let trusted_device_verifier: Arc<dyn flora_auth_contracts::TrustedDeviceVerifier> = Arc::new(
        infrastructure::FscpV2TrustedDeviceVerifier::new(pool.clone()),
    );
    #[cfg(feature = "fcs2")]
    let fscp_v2_proof = Arc::new(crate::application::fscp_v2::FscpV2DeviceProofService::new(
        fscp_v2_store.clone(),
        device_approval_policy.clone(),
        Some(trusted_device_verifier.clone()),
    ));
    #[cfg(feature = "fcs2")]
    let fscp_v2_send = Arc::new(
        crate::application::fscp_v2::FscpV2SendService::new(
            fscp_v2_store.clone(),
            messages_access.clone(),
            franking.clone(),
        )
        .with_device_protection(
            device_approval_policy.clone(),
            Some(trusted_device_verifier.clone()),
        ),
    );
    #[cfg(feature = "fcs2")]
    let conversations = Arc::new(conversations.with_fscp_v2(fscp_v2_send));
    #[cfg(not(feature = "fcs2"))]
    let conversations = Arc::new(conversations);
    // Errata-5: HMAC-подписанные proof-токены recovery/approve. None → fail-closed
    // (выдача отключена, unlock-complete отклоняет любые токены).
    let proof_tokens = Arc::new(E2eProofTokens::new(e2e_token_secret));
    if !proof_tokens.is_enabled() {
        tracing::warn!(
            "flora-messaging: E2E proof-токены отключены (нет Messaging:E2eTokenSecret и Jwt:Secret) — unlock-complete будет отклонять запросы"
        );
    }
    let assets = Arc::new(AssetService::new(
        pool.clone(),
        accounts.clone(),
        messages_access.clone(),
    ));
    let media_signing = media_signing.map(|host| {
        Arc::new(MessagingMediaSigning::new(
            Arc::new(MessagingAssetRepo::new(pool.clone())),
            host,
        ))
    });
    let e2e = Arc::new(E2eKeyBackupService::new(pool.clone(), proof_tokens.clone()));
    let epochs = Arc::new(E2eEpochService::new(pool.clone(), proof_tokens.clone()));
    let epoch_check = Arc::new(FscpEpochCheckService::new(pool.clone()));
    let groups = Arc::new(GroupService::new(
        group_repo,
        repo,
        accounts,
        profiles,
        messages_access.clone(),
        e2e.clone(),
        sent_notifier,
    ));
    #[cfg(feature = "fcs2")]
    let step_up_gate = Arc::new(crate::application::fscp_v2::StepUpGate::new(
        step_up.clone(),
    ));
    #[cfg(feature = "fcs2")]
    let recovery_gate = Arc::new(crate::application::fscp_v2::RecoverySessionGate::new(
        recovery_session,
    ));
    #[cfg(not(feature = "fcs2"))]
    let _ = step_up;
    #[cfg(not(feature = "fcs2"))]
    let _ = recovery_session;
    #[cfg(not(feature = "fcs2"))]
    let _ = device_approval_policy;
    #[cfg(feature = "fcs2")]
    let message_wire_digest: Arc<dyn flora_messaging_contracts::MessageWireDigestPort> = Arc::new(
        infrastructure::FscpV2MessageWireDigestPort::new(pool.clone()),
    );
    #[cfg(feature = "fcs2")]
    let preview_key_registry: Arc<dyn flora_messaging_contracts::PreviewKeyRegistryPort> =
        Arc::new(infrastructure::FscpV2PreviewKeyRegistry::new(pool.clone()));
    #[cfg(feature = "fcs2")]
    let organizer_device_registry: Arc<
        dyn flora_chat_organizer_contracts::OrganizerDeviceRegistryPort,
    > = Arc::new(infrastructure::FscpV2OrganizerDeviceRegistry::new(pool));
    MessagingModule {
        router: http::protected_router(
            MessagingState {
                conversations,
                groups,
                chat_list,
                assets,
                e2e,
                epochs,
                epoch_check,
                franking,
                upload_limiter: http::rate_limit::default_upload_limiter(),
                write_limiter: http::rate_limit::default_write_limiter(),
                #[cfg(feature = "fcs2")]
                pre_key_lease: Arc::new(crate::application::fscp_v2::PreKeyLeaseService::new(
                    fscp_v2_store.clone(),
                    messages_access.clone(),
                )),
                #[cfg(feature = "fcs2")]
                fscp_v2_backup: Arc::new(
                    crate::application::fscp_v2::FscpV2BackupService::new(
                        fscp_v2_store.clone(),
                        proof_tokens.clone(),
                    )
                    .with_device_protection(
                        device_approval_policy.clone(),
                        Some(trusted_device_verifier.clone()),
                    ),
                ),
                #[cfg(feature = "fcs2")]
                fscp_v2_epochs: Arc::new(crate::application::fscp_v2::FscpV2EpochService::new(
                    fscp_v2_store.clone(),
                    step_up_gate,
                    recovery_gate,
                )),
                #[cfg(feature = "fcs2")]
                fscp_v2_unlock: Arc::new(crate::application::fscp_v2::FscpV2UnlockService::new(
                    fscp_v2_store.clone(),
                    proof_tokens.clone(),
                )),
                #[cfg(feature = "fcs2")]
                fscp_v2_devices: Arc::new(
                    crate::application::fscp_v2::FscpV2DeviceService::new(
                        fscp_v2_store.clone(),
                        proof_tokens.clone(),
                    )
                    .with_device_approval_policy(device_approval_policy)
                    .with_trusted_device_verifier(Some(trusted_device_verifier.clone())),
                ),
                #[cfg(feature = "fcs2")]
                fscp_v2_proof,
                #[cfg(feature = "fcs2")]
                fscp_v2_d2d: Arc::new(crate::application::fscp_v2::FscpV2D2dService::new(
                    fscp_v2_store,
                    proof_tokens,
                )),
            },
            account_status,
        ),
        asset_cleanup: tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(6 * 60 * 60));
            loop {
                interval.tick().await;
                let threshold = OffsetDateTime::now_utc() - time::Duration::hours(24);
                match infrastructure::delete_stale_unbound_image_assets(&cleanup_pool, threshold)
                    .await
                {
                    Ok(removed) if removed > 0 => {
                        tracing::info!(removed, "removed stale unbound message image assets");
                    }
                    Ok(_) => {}
                    Err(error) => {
                        tracing::warn!(%error, "message image asset cleanup failed");
                    }
                }
            }
        }),
        #[cfg(feature = "fcs2")]
        message_wire_digest,
        #[cfg(feature = "fcs2")]
        preview_key_registry,
        #[cfg(feature = "fcs2")]
        organizer_device_registry,
        media_signing,
    }
}

/// Allowlist из хоста должен быть в `franking_reviewers` до первого JWT-запроса.
/// `compose` синхронный и вызывается из async `flora-api::build_host` — `block_in_place`,
/// иначе `block_on` на worker-треде tokio дедлочит.
fn merge_reviewers_at_start(franking: &FrankingService, raw_allowlist: &str) {
    let reviewers = match parse_reviewer_uuids(raw_allowlist) {
        Ok(uuids) => uuids,
        Err(error) => {
            tracing::error!(
                %error,
                "flora-messaging: allowlist ревьюеров невалиден — очередь не выдаётся как пустой roster"
            );
            franking.mark_reviewer_roster_unready();
            return;
        }
    };
    if reviewers.is_empty() {
        return;
    }
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        tracing::error!(
            "flora-messaging: нет tokio runtime — franking_reviewers из конфига не смержены"
        );
        franking.mark_reviewer_roster_unready();
        return;
    };
    let result =
        tokio::task::block_in_place(|| handle.block_on(franking.merge_reviewers(&reviewers)));
    if let Err(error) = result {
        tracing::error!(
            %error,
            "flora-messaging: merge franking_reviewers не удался — allowlist из конфига не в БД"
        );
        franking.mark_reviewer_roster_unready();
    }
}
