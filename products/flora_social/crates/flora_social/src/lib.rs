//! Продукт Flora.Social — единственное место композиции модулей
//! (порт `products/flora_social/FloraSocialComposition.cs`). Без бизнес-логики.
//!
//! Вместо DI-контейнера — явная композиция (architecture.md §2.4).

mod jwt_layer;
mod media;

use std::sync::Arc;

use flora_auth::infrastructure::jwt::JwtOptions;
use flora_shared::config::FloraConfig;
use flora_shared::media_signing::MediaSigningHost;
use flora_shared::npgsql::NpgsqlConnectionString;
use flora_verification_contracts::VerificationChallengePort;
use sqlx::PgPool;

// DPoP-гейт native public edge (P7-1). Хост (`flora-api`) монтирует проверку на
// native listener-е, но по правилам зависимостей (`tools/architecture.toml`,
// `api` → `product`/`shared`/`libs`) не импортирует крейты модуля Auth напрямую.
// Реэкспорт — чистая композиция без бизнес-логики: порт и DTO принадлежат
// `flora-auth-contracts`, реализация — `flora-auth`.
pub use flora_auth::{DpopVerifier, access_token_binding_resolver};
pub use flora_auth_contracts::{
    AccessTokenBindingResolver, AccessTokenDpopBinding, DPOP_AUTHORIZATION_SCHEME,
    DPOP_PROOF_HEADER, DpopEnforcement, DpopProofRequest, DpopProofVerifier, DpopVerificationError,
    DpopVerifiedProof, VerifiedDpopJkt,
};

type SessionValidator = Arc<dyn flora_auth_contracts::AccessSessionValidator>;

/// FCS2-4a: preview v2 pieces collected from Notifications (validator/store)
/// and Messaging (read ports).
///
/// Compiled only under `fcs2`: the default profile has no preview routes and no
/// port wiring. [`PreviewWiring::connect`] is the single wiring point; a partial
/// set keeps the Notifications service fail-closed into the generic push.
#[cfg(feature = "fcs2")]
#[derive(Default)]
struct PreviewWiring {
    service: Option<Arc<flora_notifications::application::PreviewV2Service>>,
    digest: Option<Arc<dyn flora_messaging_contracts::MessageWireDigestPort>>,
    registry: Option<Arc<dyn flora_messaging_contracts::PreviewKeyRegistryPort>>,
}

#[cfg(feature = "fcs2")]
impl PreviewWiring {
    /// Attach the Messaging read ports to the Notifications preview service.
    ///
    /// Returns `true` only when all three pieces exist. The Notifications service
    /// is constructed with noop ports, so anything short of a full set keeps the
    /// §14.1 fallback: no preview delivered, generic push only.
    fn connect(&self) -> bool {
        let (Some(service), Some(digest), Some(registry)) =
            (&self.service, &self.digest, &self.registry)
        else {
            if self.service.is_some() {
                tracing::warn!(
                    "flora-social: preview v2 ports are not wired — previews fail closed into generic push"
                );
            }
            return false;
        };
        service.set_ports(Arc::clone(digest), Arc::clone(registry));
        tracing::info!("flora-social: preview v2 ports wired");
        true
    }
}

/// FCS2-4c: organizer v2 needs the owner device registry owned by Messaging.
///
/// Compiled only under `fcs2`: the default profile has no organizer v2 route
/// branch and no port. [`OrganizerWiring::registry`] is the single wiring
/// point; without it the organizer keeps the noop port and answers `503` for
/// `fscporg2:` writes (fail closed) instead of storing an unchecked envelope.
#[cfg(feature = "fcs2")]
#[derive(Default)]
struct OrganizerWiring {
    registry: Option<Arc<dyn flora_chat_organizer_contracts::OrganizerDeviceRegistryPort>>,
}

#[cfg(feature = "fcs2")]
impl OrganizerWiring {
    /// Registry port collected from Messaging, if that module was composed.
    fn registry(
        &self,
    ) -> Option<Arc<dyn flora_chat_organizer_contracts::OrganizerDeviceRegistryPort>> {
        match &self.registry {
            Some(registry) => Some(Arc::clone(registry)),
            None => {
                tracing::warn!(
                    "flora-social: organizer v2 device registry is not wired — fscporg2 writes fail closed"
                );
                None
            }
        }
    }
}

/// Результат композиции продукта: HTTP + фоновые хэндлы (Music workers, Verification gRPC).
pub struct ProductComposition {
    /// Public API shared by both listeners.
    pub router: axum::Router,
    /// Shell-only `/_internal/*` surface (media sign/bytes).
    pub internal_router: axum::Router,
    /// Native-only public surface (`/media/sign`).
    pub native_router: axum::Router,
    pub background: Vec<BackgroundHandle>,
}

/// Объединённый роутер продукта. `pool` — общий PgPool для нативных модулей
/// (`Music` / `Auth` ServeNative); `None` если натив не нужен.
///
/// Для хоста предпочтителен [`compose_product`] — один VerificationBundle на Auth + gRPC.
pub fn product_router(cfg: &FloraConfig, pool: Option<PgPool>) -> axum::Router {
    compose_product(cfg, pool).router
}

/// Композиция роутера и фоновых задач без двойного ChallengeService.
pub fn compose_product(cfg: &FloraConfig, pool: Option<PgPool>) -> ProductComposition {
    let mut background = Vec::new();
    let media_signing = media::MediaSigningConfig::from_config(cfg);
    let sessions = pool
        .as_ref()
        .map(|pool| flora_auth::access_session_validator(pool.clone()));

    let verification_port = if let Some(ref pool) = pool {
        if let Some(bundle) = flora_verification::compose(cfg, pool.clone()) {
            if let Some(h) = bundle.grpc_handle {
                background.push(h);
            }
            Some(bundle.port)
        } else {
            None
        }
    } else {
        None
    };

    if let Some(ref pool) = pool {
        background.extend(spawn_music_workers(cfg, pool.clone()));
    }

    let (account_sanctions, account_sanction_status) = match pool.as_ref() {
        Some(p) => {
            let (sanctions, status) = flora_users::account_sanctions_ports(p.clone());
            (Some(sanctions), Some(status))
        }
        None => (None, None),
    };

    let people_bundle = pool
        .as_ref()
        .map(|p| flora_users::people_search_bundle(p.clone()));
    // Notifications is composed before Auth so Auth can dispatch login alerts
    // through the inbox dispatcher port.
    let notifications_account_directory = pool
        .as_ref()
        .map(|p| flora_auth::account_directory(p.clone()));

    #[cfg(feature = "fcs2")]
    let mut preview_wiring = PreviewWiring::default();
    #[cfg(feature = "fcs2")]
    let mut organizer_wiring = OrganizerWiring::default();

    let (
        notifications_routes,
        message_sent_notifier,
        message_typing_notifier,
        message_read_notifier,
        push_preview_targets,
        notification_dispatcher,
        login_alert_notifier,
        presence_publisher,
        realtime_hub,
    ) = notifications_router(
        cfg,
        pool.clone(),
        notifications_account_directory,
        sessions.clone(),
        account_sanction_status.clone(),
        #[cfg(feature = "fcs2")]
        &mut preview_wiring,
    );

    let (auth_routes, account_directory, auth_workers) = auth_router_with_directory(
        cfg,
        pool.clone(),
        verification_port,
        sessions.clone(),
        people_bundle.as_ref(),
        Some(login_alert_notifier),
    );
    background.extend(auth_workers);

    let presence_service = pool
        .as_ref()
        .map(|p| flora_users::build_presence_service(p.clone(), Arc::clone(&presence_publisher)));
    if let (Some(hub), Some(presence)) = (realtime_hub.as_ref(), presence_service.as_ref()) {
        hub.set_connection_hooks(presence.as_sse_hooks());
    }

    let (content_routes, content_workers, content_media_signing) = content_router(
        cfg,
        pool.clone(),
        Arc::clone(&notification_dispatcher),
        sessions.clone(),
        account_sanction_status.clone(),
        media_signing.content.clone(),
    );
    background.extend(content_workers);
    let (users_routes, users_workers) = users_router(
        cfg,
        pool.clone(),
        account_directory.clone(),
        Arc::clone(&notification_dispatcher),
        presence_service.clone(),
        sessions.clone(),
        people_bundle.as_ref().map(|p| p.people_search.clone()),
    );
    background.extend(users_workers);
    let (messaging_routes, messaging_workers, messaging_media_signing) = messaging_router(
        cfg,
        pool.clone(),
        account_directory,
        message_sent_notifier,
        message_typing_notifier,
        message_read_notifier,
        push_preview_targets,
        presence_service,
        sessions.clone(),
        account_sanctions.clone(),
        account_sanction_status.clone(),
        media_signing.messaging.clone(),
        #[cfg(feature = "fcs2")]
        &mut preview_wiring,
        #[cfg(feature = "fcs2")]
        &mut organizer_wiring,
    );
    background.extend(messaging_workers);

    // FCS2-4a: both modules are built — attach the Messaging read ports to the
    // Notifications preview validator. No-op in the default profile.
    #[cfg(feature = "fcs2")]
    preview_wiring.connect();

    let (economy_routes, economy_workers) = economy_composition(cfg);
    background.extend(economy_workers);

    let router = axum::Router::new()
        .merge(users_routes)
        .merge(flora_verification::router())
        .merge(auth_routes)
        .merge(notifications_routes)
        .merge(content_routes)
        .merge(messaging_routes)
        .merge(chat_organizer_router(
            cfg,
            pool.clone(),
            sessions.clone(),
            account_sanction_status.clone(),
            #[cfg(feature = "fcs2")]
            &organizer_wiring,
        ))
        .merge(music_router(
            cfg,
            pool,
            sessions.clone(),
            account_sanction_status,
        ))
        .merge(economy_routes);

    let (internal_router, native_router) =
        match media::MediaState::new(content_media_signing, messaging_media_signing) {
            Some(state) => {
                let internal = axum::Router::new()
                    .merge(with_optional_jwt(
                        cfg,
                        sessions.clone(),
                        media::internal_sign_router(state.clone()),
                    ))
                    .merge(media::internal_byte_router(state.clone()));
                let native = with_jwt(cfg, sessions, media::native_router(state));
                (internal, native)
            }
            None => (axum::Router::new(), axum::Router::new()),
        };

    ProductComposition {
        router,
        internal_router,
        native_router,
        background,
    }
}

fn auth_router_with_directory(
    cfg: &FloraConfig,
    pool: Option<PgPool>,
    verification: Option<Arc<dyn VerificationChallengePort>>,
    sessions: Option<SessionValidator>,
    people: Option<&flora_users::PeopleSearchBundle>,
    login_alerts: Option<Arc<dyn flora_auth_contracts::LoginAlertNotifier>>,
) -> (
    axum::Router,
    Option<Arc<dyn flora_auth_contracts::AccountDirectory>>,
    Vec<BackgroundHandle>,
) {
    if cfg.get_bool("Auth:ServeNative") != Some(true) {
        return (
            flora_auth::router(),
            pool.map(flora_auth::account_directory),
            Vec::new(),
        );
    }
    let Some(pool) = pool else {
        eprintln!("flora-auth: Auth:ServeNative=true, но PgPool недоступен — модуль офлайн");
        return (flora_auth::router(), None, Vec::new());
    };
    let Some(verification) = verification else {
        eprintln!(
            "flora-auth: Auth:ServeNative=true, но VerificationBundle недоступен — модуль офлайн"
        );
        return (
            flora_auth::router(),
            Some(flora_auth::account_directory(pool)),
            Vec::new(),
        );
    };
    let jwt = JwtOptions::from_config(cfg);
    let (profiles, provisioner) = match people {
        Some(bundle) => (bundle.profiles.clone(), bundle.provisioner.clone()),
        None => flora_users::profile_ports(pool.clone()),
    };
    // Staged rollout выбора протокола (plan §2, runbook):
    //  - выкл. (feature off и `Auth:RetrySafeRefresh` != true) ⇒ `None` ⇒ legacy;
    //  - вкл. + валидный `Auth:ReplayKeyRing` ⇒ `Some` ⇒ retry-safe + cleanup-джоба;
    //  - вкл., но key ring не задан/битый ⇒ startup FAIL-FAST (не запускаемся молча
    //    в legacy). Это единственная жёсткая остановка композиции Auth.
    let replay = match flora_auth::application::refresh::ReplayConfig::from_config(cfg) {
        Ok(replay) => replay,
        Err(reason) => panic!(
            "flora-auth: retry-safe refresh запрошен, но конфигурация несогласована — \
             отказ от старта во избежание тихого отката к legacy: {reason}"
        ),
    };
    let password_reset_hook = Some(flora_messaging::password_reset_hook(pool.clone()));
    // TOTP at-rest (`auth-totp-plaintext`): в Production без key ring не стартуем.
    // Development остаётся в plaintext: эфемерный `Jwt:Secret` пересоздаётся на
    // рестарте и не может быть стабильным ключом.
    let totp_at_rest = match flora_auth::infrastructure::totp_at_rest::TotpAtRest::from_config(cfg)
    {
        Ok(Some(at_rest)) => at_rest,
        Ok(None) if cfg.is_development() => {
            tracing::warn!(
                target: "flora_auth::totp_at_rest",
                "Auth:TotpKeyRing не задан — TOTP-секреты хранятся plaintext (development)"
            );
            flora_auth::infrastructure::totp_at_rest::TotpAtRest::plain()
        }
        Ok(None) => panic!(
            "flora-auth: Auth:TotpKeyRing обязателен в Production — отказ от старта, \
             чтобы не писать TOTP-секреты в БД открытым текстом"
        ),
        Err(reason) => panic!(
            "flora-auth: Auth:TotpKeyRing сконфигурирован некорректно — отказ от старта: {reason}"
        ),
    };
    #[cfg(feature = "fcs2")]
    let trusted_device_verifier = Some(flora_messaging::trusted_device_verifier(pool.clone()));
    #[cfg(not(feature = "fcs2"))]
    let trusted_device_verifier: Option<Arc<dyn flora_auth_contracts::TrustedDeviceVerifier>> =
        None;
    let module = flora_auth::compose_with_replay(
        pool,
        jwt,
        totp_at_rest,
        profiles,
        provisioner,
        verification,
        replay,
        password_reset_hook,
        flora_auth::step_up_token_issuer(cfg),
        trusted_device_verifier,
        login_alerts,
    );
    let directory = module.account_directory.clone();
    let workers: Vec<BackgroundHandle> = module.background;
    let router = axum::Router::new()
        .merge(with_jwt(cfg, sessions, module.protected_router))
        .merge(module.public_router);
    (router, Some(directory), workers)
}

fn users_router(
    cfg: &FloraConfig,
    pool: Option<PgPool>,
    accounts: Option<Arc<dyn flora_auth_contracts::AccountDirectory>>,
    notifications: Arc<dyn flora_notifications_contracts::UserNotificationDispatcher>,
    presence: Option<Arc<flora_users::PresenceService>>,
    sessions: Option<SessionValidator>,
    people_search: Option<Arc<flora_users::PeopleSearchHost>>,
) -> (axum::Router, Vec<BackgroundHandle>) {
    if cfg.get_bool("Users:ServeNative") != Some(true) {
        return (flora_users::router(), Vec::new());
    }
    let Some(pool) = pool else {
        eprintln!("flora-users: Users:ServeNative=true, но PgPool недоступен — модуль офлайн");
        return (flora_users::router(), Vec::new());
    };
    let Some(accounts) = accounts else {
        eprintln!("flora-users: нет AccountDirectory — модуль офлайн");
        return (flora_users::router(), Vec::new());
    };
    let communities = flora_content::community_follow_stats(pool.clone());
    let presence = presence.unwrap_or_else(|| {
        flora_users::build_presence_service(
            pool.clone(),
            Arc::new(flora_notifications_contracts::NoopPresenceRealtimePublisher),
        )
    });
    let people_search = people_search
        .unwrap_or_else(|| flora_users::people_search_bundle(pool.clone()).people_search);
    let mut module = flora_users::compose(
        pool,
        accounts,
        communities,
        notifications,
        presence,
        people_search,
        cfg.get_bool("Media:FrcI:BackfillEnabled") == Some(true),
    );
    let workers = module.image_backfill.take().into_iter().collect();
    let router = axum::Router::new()
        .merge(with_jwt(cfg, sessions.clone(), module.protected_router))
        .merge(with_optional_jwt(cfg, sessions, module.public_router));
    (router, workers)
}

fn chat_organizer_router(
    cfg: &FloraConfig,
    pool: Option<PgPool>,
    sessions: Option<SessionValidator>,
    account_sanction_status: Option<Arc<dyn flora_users_contracts::AccountSanctionStatus>>,
    #[cfg(feature = "fcs2")] organizer_wiring: &OrganizerWiring,
) -> axum::Router {
    if cfg.get_bool("ChatOrganizer:ServeNative") != Some(true) {
        return flora_chat_organizer::router();
    }
    let Some(pool) = pool else {
        eprintln!(
            "flora-chat-organizer: ChatOrganizer:ServeNative=true, но PgPool недоступен — модуль офлайн"
        );
        return flora_chat_organizer::router();
    };
    let account_status = account_sanction_status.expect("account sanction status requires pool");
    // FCS2-4c: with Messaging composed the organizer validates `fscporg2:`
    // against the real owner device registry; otherwise the noop port keeps
    // that surface fail-closed (`503`). The v1 path is identical in both cases.
    #[cfg(feature = "fcs2")]
    let module = match organizer_wiring.registry() {
        Some(registry) => {
            tracing::info!("flora-social: organizer v2 device registry wired");
            flora_chat_organizer::compose_with_registry(pool, account_status, registry)
        }
        None => flora_chat_organizer::compose(pool, account_status),
    };
    #[cfg(not(feature = "fcs2"))]
    let module = flora_chat_organizer::compose(pool, account_status);
    with_jwt(cfg, sessions, module.router)
}

fn music_router(
    cfg: &FloraConfig,
    pool: Option<PgPool>,
    sessions: Option<SessionValidator>,
    account_sanction_status: Option<Arc<dyn flora_users_contracts::AccountSanctionStatus>>,
) -> axum::Router {
    if cfg.get_bool("Music:ServeNative") != Some(true) {
        return flora_music::router();
    }
    let Some(pool) = pool else {
        eprintln!("flora-music: Music:ServeNative=true, но PgPool недоступен — модуль офлайн");
        return flora_music::router();
    };
    let media = flora_music::MusicMediaOptions {
        ffmpeg_path: cfg
            .get_non_empty("Media:FfmpegPath")
            .unwrap_or("ffmpeg")
            .to_string(),
        ffprobe_path: cfg.get("Media:FfprobePath").unwrap_or("").to_string(),
    };
    let module = flora_music::compose(
        pool,
        media,
        account_sanction_status.expect("account sanction status requires pool"),
    );
    with_jwt(cfg, sessions, module.router)
}

type NotificationsRouterParts = (
    axum::Router,
    Arc<dyn flora_messaging_contracts::MessageSentNotifier>,
    Arc<dyn flora_messaging_contracts::MessageTypingNotifier>,
    Arc<dyn flora_messaging_contracts::MessageReadNotifier>,
    Arc<dyn flora_messaging_contracts::PushPreviewTargetProvider>,
    Arc<dyn flora_notifications_contracts::UserNotificationDispatcher>,
    Arc<dyn flora_auth_contracts::LoginAlertNotifier>,
    Arc<dyn flora_notifications_contracts::PresenceRealtimePublisher>,
    Option<Arc<flora_notifications::infrastructure::UserRealtimeHub>>,
);

fn notifications_router(
    cfg: &FloraConfig,
    pool: Option<PgPool>,
    accounts: Option<Arc<dyn flora_auth_contracts::AccountDirectory>>,
    sessions: Option<SessionValidator>,
    account_sanction_status: Option<Arc<dyn flora_users_contracts::AccountSanctionStatus>>,
    #[cfg(feature = "fcs2")] preview_wiring: &mut PreviewWiring,
) -> NotificationsRouterParts {
    let noop_msg: Arc<dyn flora_messaging_contracts::MessageSentNotifier> =
        Arc::new(flora_messaging_contracts::NoopMessageSentNotifier);
    let noop_typing: Arc<dyn flora_messaging_contracts::MessageTypingNotifier> =
        Arc::new(flora_messaging_contracts::NoopMessageTypingNotifier);
    let noop_read: Arc<dyn flora_messaging_contracts::MessageReadNotifier> =
        Arc::new(flora_messaging_contracts::NoopMessageReadNotifier);
    let noop_inbox: Arc<dyn flora_notifications_contracts::UserNotificationDispatcher> =
        Arc::new(flora_notifications_contracts::NoopUserNotificationDispatcher);
    let noop_login_alert: Arc<dyn flora_auth_contracts::LoginAlertNotifier> =
        Arc::new(flora_auth_contracts::NoopLoginAlertNotifier);
    let noop_targets: Arc<dyn flora_messaging_contracts::PushPreviewTargetProvider> =
        Arc::new(flora_messaging_contracts::NoopPushPreviewTargetProvider);
    let noop_presence: Arc<dyn flora_notifications_contracts::PresenceRealtimePublisher> =
        Arc::new(flora_notifications_contracts::NoopPresenceRealtimePublisher);
    if cfg.get_bool("Notifications:ServeNative") != Some(true) {
        return (
            flora_notifications::router(),
            noop_msg,
            noop_typing,
            noop_read,
            noop_targets,
            noop_inbox,
            noop_login_alert.clone(),
            noop_presence,
            None,
        );
    }
    let Some(pool) = pool else {
        eprintln!(
            "flora-notifications: Notifications:ServeNative=true, но PgPool недоступен — модуль офлайн"
        );
        return (
            flora_notifications::router(),
            noop_msg,
            noop_typing,
            noop_read,
            noop_targets,
            noop_inbox,
            noop_login_alert.clone(),
            noop_presence,
            None,
        );
    };
    let Some(accounts) = accounts else {
        eprintln!(
            "flora-notifications: нет AccountDirectory — FCM display names недоступны, модуль офлайн"
        );
        return (
            flora_notifications::router(),
            noop_msg,
            noop_typing,
            noop_read,
            noop_targets,
            noop_inbox,
            noop_login_alert,
            noop_presence,
            None,
        );
    };
    let profiles = flora_users::profile_queries(pool.clone());
    let module = flora_notifications::compose(
        pool,
        cfg,
        profiles,
        accounts,
        account_sanction_status.expect("account sanction status requires pool"),
    );
    // FCS2-4a: expose the preview validator; `compose_product` attaches the
    // Messaging read ports once both modules exist (`PreviewWiring::connect`).
    #[cfg(feature = "fcs2")]
    {
        preview_wiring.service = Some(Arc::clone(&module.preview_v2));
    }
    let router = axum::Router::new()
        .merge(with_jwt(cfg, sessions, module.protected_router))
        .merge(module.admin_router);
    (
        router,
        module.message_sent_notifier,
        module.message_typing_notifier,
        module.message_read_notifier,
        module.push_preview_targets,
        module.user_notification_dispatcher,
        module.login_alert_notifier,
        module.presence_publisher,
        Some(module.hub),
    )
}

#[allow(clippy::too_many_arguments)] // composition glue: notifiers + presence + sessions
fn messaging_router(
    cfg: &FloraConfig,
    pool: Option<PgPool>,
    accounts: Option<Arc<dyn flora_auth_contracts::AccountDirectory>>,
    sent_notifier: Arc<dyn flora_messaging_contracts::MessageSentNotifier>,
    typing_notifier: Arc<dyn flora_messaging_contracts::MessageTypingNotifier>,
    read_notifier: Arc<dyn flora_messaging_contracts::MessageReadNotifier>,
    preview_targets: Arc<dyn flora_messaging_contracts::PushPreviewTargetProvider>,
    presence: Option<Arc<flora_users::PresenceService>>,
    sessions: Option<SessionValidator>,
    account_sanctions: Option<Arc<dyn flora_users_contracts::AccountSanctions>>,
    account_sanction_status: Option<Arc<dyn flora_users_contracts::AccountSanctionStatus>>,
    media_signing: Option<MediaSigningHost>,
    #[cfg(feature = "fcs2")] preview_wiring: &mut PreviewWiring,
    #[cfg(feature = "fcs2")] organizer_wiring: &mut OrganizerWiring,
) -> (
    axum::Router,
    Vec<BackgroundHandle>,
    Option<Arc<flora_messaging::MessagingMediaSigner>>,
) {
    if cfg.get_bool("Messaging:ServeNative") != Some(true) {
        return (flora_messaging::router(), Vec::new(), None);
    }
    let Some(pool) = pool else {
        eprintln!(
            "flora-messaging: Messaging:ServeNative=true, но PgPool недоступен — модуль офлайн"
        );
        return (flora_messaging::router(), Vec::new(), None);
    };
    let Some(accounts) = accounts else {
        eprintln!("flora-messaging: нет AccountDirectory — модуль офлайн");
        return (flora_messaging::router(), Vec::new(), None);
    };
    let presence = presence.unwrap_or_else(|| {
        flora_users::build_presence_service(
            pool.clone(),
            Arc::new(flora_notifications_contracts::NoopPresenceRealtimePublisher),
        )
    });
    let (presence_port, profiles, online, messages_access) =
        flora_users::messaging_ports(pool.clone(), presence);
    // Секрет E2E proof-токенов: выделенный ключ или fallback на Jwt:Secret
    // (внутри модуля MAC-ключ доменно-разделяется HMAC'ом, cross-use с JWT исключён).
    let e2e_token_secret = cfg
        .get_non_empty("Messaging:E2eTokenSecret")
        .or_else(|| cfg.get_non_empty("Jwt:Secret"))
        .map(|s| s.as_bytes().to_vec());
    let mut reviewer_user_uuids = Vec::new();
    if let Some(s) = cfg.get_non_empty("Messaging:FrankingReviewerUserUuids") {
        reviewer_user_uuids.push(s.to_string());
    }
    reviewer_user_uuids.extend(cfg.get_string_array("Messaging:FrankingReviewerUserUuids"));
    // Fresh account-recovery session (§3.7): Auth owns the store; the verifier
    // borrows the same pool before composition consumes it.
    let recovery_session = flora_auth::account_recovery_session_verifier(pool.clone());
    let device_approval_policy = flora_auth::device_approval_policy(pool.clone());
    let module = flora_messaging::compose_with_step_up(
        pool,
        accounts,
        profiles,
        presence_port,
        online,
        messages_access,
        account_sanctions.expect("account sanctions port requires pool"),
        account_sanction_status.expect("account sanction status requires pool"),
        sent_notifier,
        typing_notifier,
        read_notifier,
        preview_targets,
        e2e_token_secret,
        flora_messaging::FrankingHostConfig {
            signing_seed: cfg
                .get_non_empty("Messaging:FrankingSigningSeed")
                .map(|s| s.to_string()),
            reviewer_user_uuids,
        },
        media_signing,
        flora_auth::step_up_token_verifier(cfg),
        Some(recovery_session),
        Some(device_approval_policy),
    );
    let media_signing = module.media_signing.clone();
    // FCS2-4a: expose the Messaging read ports for `PreviewWiring::connect`.
    #[cfg(feature = "fcs2")]
    {
        preview_wiring.digest = Some(Arc::clone(&module.message_wire_digest));
        preview_wiring.registry = Some(Arc::clone(&module.preview_key_registry));
        // FCS2-4c: the organizer validates `fscporg2:` against this registry.
        organizer_wiring.registry = Some(Arc::clone(&module.organizer_device_registry));
    }
    (
        with_jwt(cfg, sessions, module.router),
        vec![module.asset_cleanup],
        media_signing,
    )
}

fn content_router(
    cfg: &FloraConfig,
    pool: Option<PgPool>,
    notifications: Arc<dyn flora_notifications_contracts::UserNotificationDispatcher>,
    sessions: Option<SessionValidator>,
    account_sanction_status: Option<Arc<dyn flora_users_contracts::AccountSanctionStatus>>,
    media_signing: Option<MediaSigningHost>,
) -> (
    axum::Router,
    Vec<BackgroundHandle>,
    Option<Arc<flora_content::ContentMediaSigning>>,
) {
    if cfg.get_bool("Content:ServeNative") != Some(true) {
        return (flora_content::router(), Vec::new(), None);
    }
    let Some(pool) = pool else {
        eprintln!("flora-content: Content:ServeNative=true, но PgPool недоступен — модуль офлайн");
        return (flora_content::router(), Vec::new(), None);
    };
    let accounts = flora_auth::account_directory(pool.clone());
    let (follow, blocklist, profiles) = flora_users::content_ports(pool.clone());
    let profile_access = flora_users::profile_access_port(pool.clone());
    let user_avatars = flora_users::avatar_media_port(pool.clone());
    let media = flora_content::ContentMediaOptions {
        ffmpeg_path: cfg
            .get_non_empty("Media:FfmpegPath")
            .unwrap_or("ffmpeg")
            .to_string(),
        ffprobe_path: cfg.get("Media:FfprobePath").unwrap_or("").to_string(),
        frc_i_backfill_enabled: cfg.get_bool("Media:FrcI:BackfillEnabled") == Some(true),
    };
    let mut module = flora_content::compose(
        pool,
        accounts,
        follow,
        blocklist,
        profiles,
        profile_access,
        account_sanction_status.expect("account sanction status requires pool"),
        user_avatars,
        media,
        notifications,
        media_signing,
    );
    let media_signing = module.media_signing.clone();
    // Dual-writer запрещён: при ServeNative воркер post_videos крутит Rust.
    let mut workers = Vec::new();
    if let Some(h) = flora_content::take_and_spawn_video_worker(&mut module) {
        workers.push(h);
    }
    if let Some(h) = flora_content::take_image_backfill(&mut module) {
        workers.push(h);
    }
    let router = axum::Router::new()
        .merge(with_jwt(cfg, sessions.clone(), module.protected_router))
        .merge(with_optional_jwt(cfg, sessions, module.public_router));
    (router, workers, media_signing)
}

fn with_optional_jwt(
    cfg: &FloraConfig,
    sessions: Option<SessionValidator>,
    router: axum::Router,
) -> axum::Router {
    let jwt = JwtAuthLayerState::from_config(cfg);
    router.layer(axum::middleware::from_fn_with_state(
        jwt_layer::JwtAuthState {
            options: jwt.options,
            sessions,
        },
        jwt_layer::optional_bearer_jwt,
    ))
}

fn with_jwt(
    cfg: &FloraConfig,
    sessions: Option<SessionValidator>,
    router: axum::Router,
) -> axum::Router {
    let jwt = JwtAuthLayerState::from_config(cfg);
    router.layer(axum::middleware::from_fn_with_state(
        jwt_layer::JwtAuthState {
            options: jwt.options,
            sessions,
        },
        jwt_layer::require_bearer_jwt,
    ))
}

struct JwtAuthLayerState {
    options: JwtOptions,
}

impl JwtAuthLayerState {
    fn from_config(cfg: &FloraConfig) -> Self {
        Self {
            options: JwtOptions::from_config(cfg),
        }
    }
}

/// Economy (FEP/LIV): роутер + фоновый демерредж-воркер.
///
/// Конфиг: `Economy:Enabled`, `Economy:LedgerPath`, `Economy:Witnesses` (массив hex-ключей
/// Ed25519), `Economy:DemurrageSweepMinutes` (0 = воркер выключен). Косайны витнессов
/// живут в sidecar-файле `<LedgerPath>.cosigns.jsonl` рядом с журналом.
fn economy_composition(cfg: &FloraConfig) -> (axum::Router, Vec<BackgroundHandle>) {
    if cfg.get_bool("Economy:Enabled") != Some(true) {
        return (flora_economy::router(), Vec::new());
    }
    let path = cfg
        .get_non_empty("Economy:LedgerPath")
        .unwrap_or("flora-economy.ledger.jsonl");
    let store = std::sync::Arc::new(flora_economy::infrastructure::JsonlLedgerStore::new(
        std::path::PathBuf::from(path),
    ));
    let cosign_store = std::sync::Arc::new(flora_economy::infrastructure::JsonlCosignStore::new(
        std::path::PathBuf::from(format!("{path}.cosigns.jsonl")),
    ));
    let mut witnesses = Vec::new();
    for hex in cfg.get_string_array("Economy:Witnesses") {
        match parse_witness_key(&hex) {
            Some(key) => witnesses.push(key),
            None => eprintln!(
                "flora-economy: Economy:Witnesses содержит не hex-ключ Ed25519 (64 символа), пропущен: {hex}"
            ),
        }
    }
    let attestor = std::sync::Arc::new(flora_economy::infrastructure::ConservativeAttestor);
    match flora_economy::compose(store, cosign_store, witnesses, attestor) {
        Ok(module) => {
            let mut workers = Vec::new();
            let minutes = cfg.get_i64("Economy:DemurrageSweepMinutes").unwrap_or(60);
            if minutes > 0 {
                workers.push(flora_economy::spawn_demurrage_worker(
                    module.service.clone(),
                    std::time::Duration::from_secs(minutes as u64 * 60),
                ));
            }
            (module.router, workers)
        }
        Err(e) => {
            eprintln!("flora-economy: композиция отклонена, модуль офлайн: {e}");
            (flora_economy::router(), Vec::new())
        }
    }
}

/// Hex → 32-байтовый ключ витнесса; `None` при неверной длине или не-hex символах.
fn parse_witness_key(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in hex.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

/// Подключение PgPool из `ConnectionStrings:FloraDatabase` (формат Npgsql).
pub async fn connect_pool(cfg: &FloraConfig) -> Result<PgPool, String> {
    let raw = cfg
        .get_non_empty("ConnectionStrings:FloraDatabase")
        .ok_or_else(|| "ConnectionStrings:FloraDatabase не задана".to_string())?;
    let parsed = NpgsqlConnectionString::parse(raw).map_err(|e| e.to_string())?;
    let mut options = sqlx::postgres::PgConnectOptions::new()
        .host(parsed.host.as_deref().unwrap_or("localhost"))
        .port(parsed.port.unwrap_or(5432));
    if let Some(database) = &parsed.database {
        options = options.database(database);
    }
    if let Some(username) = &parsed.username {
        options = options.username(username);
    }
    if let Some(password) = &parsed.password {
        options = options.password(password);
    }
    if let Some(ssl_mode) = &parsed.ssl_mode {
        options = options.ssl_mode(match ssl_mode.to_lowercase().as_str() {
            "disable" => sqlx::postgres::PgSslMode::Disable,
            "require" => sqlx::postgres::PgSslMode::Require,
            "allow" => sqlx::postgres::PgSslMode::Allow,
            _ => sqlx::postgres::PgSslMode::Prefer,
        });
    }
    if let Some(search_path) = &parsed.search_path {
        options = options.options([("search_path", search_path.as_str())]);
    }
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await
        .map_err(|e| e.to_string())
}

pub fn music_needs_pool(cfg: &FloraConfig) -> bool {
    cfg.get_bool("Music:ServeNative") == Some(true)
}

pub fn auth_needs_pool(cfg: &FloraConfig) -> bool {
    cfg.get_bool("Auth:ServeNative") == Some(true)
}

pub fn users_needs_pool(cfg: &FloraConfig) -> bool {
    cfg.get_bool("Users:ServeNative") == Some(true)
}

pub fn content_needs_pool(cfg: &FloraConfig) -> bool {
    cfg.get_bool("Content:ServeNative") == Some(true)
}

pub fn messaging_needs_pool(cfg: &FloraConfig) -> bool {
    cfg.get_bool("Messaging:ServeNative") == Some(true)
}

pub fn chat_organizer_needs_pool(cfg: &FloraConfig) -> bool {
    cfg.get_bool("ChatOrganizer:ServeNative") == Some(true)
}

pub fn notifications_needs_pool(cfg: &FloraConfig) -> bool {
    cfg.get_bool("Notifications:ServeNative") == Some(true)
}

pub fn verification_needs_pool(cfg: &FloraConfig) -> bool {
    flora_verification::needs_pool(cfg)
}

/// Нужен ли PgPool хосту (Music/Auth/Users/Content/Messaging/ChatOrganizer/Notifications ServeNative и/или Verification gRPC).
pub fn host_needs_pool(cfg: &FloraConfig) -> bool {
    music_needs_pool(cfg)
        || auth_needs_pool(cfg)
        || users_needs_pool(cfg)
        || content_needs_pool(cfg)
        || messaging_needs_pool(cfg)
        || chat_organizer_needs_pool(cfg)
        || notifications_needs_pool(cfg)
        || verification_needs_pool(cfg)
}

/// Фоновые задачи продукта (Music / Content video workers, Verification gRPC, …).
pub type BackgroundHandle = flora_music::WorkerHandle;

/// Хэндл фонового Music-воркера (abort при shutdown).
pub type MusicWorkerHandle = BackgroundHandle;

/// Запускает Music workers только при `Music:ServeNative` + живом пуле.
pub fn spawn_music_workers(cfg: &FloraConfig, pool: PgPool) -> Vec<MusicWorkerHandle> {
    if !music_needs_pool(cfg) {
        return Vec::new();
    }
    flora_music::spawn_workers(pool)
}

/// Фоновые задачи без роутера. Не использовать вместе с [`compose_product`] —
/// иначе Verification ChallengeService создаётся дважды.
pub fn spawn_background(cfg: &FloraConfig, pool: PgPool) -> Vec<BackgroundHandle> {
    let mut handles = spawn_music_workers(cfg, pool.clone());
    if let Some(h) = flora_verification::spawn_grpc(cfg, pool) {
        handles.push(h);
    }
    handles
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::util::ServiceExt;

    #[tokio::test]
    async fn empty_product_router_matches_nothing() {
        let router = product_router(&FloraConfig::default(), None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/music/tracks/library")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn economy_disabled_by_default() {
        let router = product_router(&FloraConfig::default(), None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/economy/ledger/head")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn economy_enabled_serves_ledger_head() {
        let path =
            std::env::temp_dir().join(format!("flora-social-economy-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cfg = FloraConfig::from_layers(
            "Development",
            &[serde_json::json!({
                "Economy": { "Enabled": true, "LedgerPath": path.to_string_lossy() }
            })],
            &[],
        );
        let router = product_router(&cfg, None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/economy/ledger/head")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::OK);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn music_serve_native_without_pool_stays_empty() {
        let cfg = FloraConfig::from_layers(
            "Development",
            &[serde_json::json!({ "Music": { "ServeNative": true } })],
            &[],
        );
        let router = product_router(&cfg, None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/music/genres")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn auth_serve_native_without_pool_stays_empty() {
        let cfg = FloraConfig::from_layers(
            "Development",
            &[serde_json::json!({ "Auth": { "ServeNative": true } })],
            &[],
        );
        let router = product_router(&cfg, None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/auth/me/sessions")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn messaging_serve_native_without_pool_stays_empty() {
        let cfg = FloraConfig::from_layers(
            "Development",
            &[serde_json::json!({ "Messaging": { "ServeNative": true } })],
            &[],
        );
        let router = product_router(&cfg, None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/messaging/unread-count")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn content_serve_native_without_pool_stays_empty() {
        let cfg = FloraConfig::from_layers(
            "Development",
            &[serde_json::json!({ "Content": { "ServeNative": true } })],
            &[],
        );
        let router = product_router(&cfg, None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/auth/feed")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn notifications_serve_native_without_pool_stays_empty() {
        let cfg = FloraConfig::from_layers(
            "Development",
            &[serde_json::json!({ "Notifications": { "ServeNative": true } })],
            &[],
        );
        let router = product_router(&cfg, None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/auth/notifications/unread-count")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn chat_organizer_serve_native_without_pool_stays_empty() {
        let cfg = FloraConfig::from_layers(
            "Development",
            &[serde_json::json!({ "ChatOrganizer": { "ServeNative": true } })],
            &[],
        );
        let router = product_router(&cfg, None);
        let response = router
            .oneshot(
                http::Request::builder()
                    .uri("/api/chat-organizer")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }
}

/// FCS2-4a: preview v2 port wiring seam (`fcs2` only).
///
/// Full `compose_product` needs a live database and `*:ServeNative=true`, so the
/// composition itself is exercised via [`PreviewWiring`]: this suite proves the
/// single wiring point attaches the Messaging read ports to the Notifications
/// validator and that a partial set stays fail-closed (generic push).
#[cfg(all(test, feature = "fcs2"))]
#[path = "preview_wiring_tests.rs"]
mod preview_wiring_tests;
