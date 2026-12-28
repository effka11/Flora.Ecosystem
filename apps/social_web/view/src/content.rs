#![forbid(unsafe_code)]
//! Shared route vocabulary and localized content model.
//!
//! `resolve` is the only place that turns a [`PageData`] request into titles,
//! navigation labels and view bodies. The `render-contracts` SSR renderer and
//! the Leptos hydration body both map the same [`PageContent`]; neither
//! re-localizes or re-resolves the pilot data. That is what keeps the hydrated
//! DOM structurally identical to the server-rendered one.

use std::fmt;

use render_contracts::Direction;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::i18n::{self, I18nError, Locale};
use crate::pilot;

/// Error page kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// Unknown route or missing resource.
    NotFound,
    /// Unknown profile username.
    ProfileNotFound,
    /// `?page=` is not a positive integer.
    InvalidPage,
    /// `?q=` is longer than the search input limit or carries control
    /// characters that cannot round-trip through the hydration payload.
    InvalidQuery,
    /// The notification inbox upstream is unavailable or broke its contract.
    /// The page fails closed with a retry link instead of showing an empty inbox.
    NotificationsUnavailable,
    /// The communities upstream is unavailable or broke its contract.
    /// The page fails closed with a retry link instead of showing an empty list.
    CommunitiesUnavailable,
    /// The music upstream is unavailable or broke its contract.
    /// The genre page fails closed with a retry link instead of showing an
    /// empty genre.
    MusicUnavailable,
}

/// Login failure shown on the re-rendered form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginErrorKind {
    /// Identifier/password rejected.
    InvalidCredentials,
    /// The TOTP code was rejected (the challenge form stays open).
    InvalidTwoFactor,
    /// The form token expired or does not match the rendered form.
    FormExpired,
    /// The auth upstream or the form store is unavailable.
    Unavailable,
    /// The anonymous submission limit was exceeded.
    RateLimited,
}

impl LoginErrorKind {
    /// Catalog key of the localized message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::InvalidCredentials => "login.error.invalid",
            Self::InvalidTwoFactor => "login.error.two_factor",
            Self::FormExpired => "login.error.form",
            Self::Unavailable => "login.error.unavailable",
            Self::RateLimited => "login.error.rate_limit",
        }
    }
}

/// Requested route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Route {
    /// `/feed` or `/feed?page=N`.
    Feed {
        /// One-based page number.
        page: usize,
    },
    /// `/profile/{username}`.
    Profile {
        /// URL username.
        username: String,
    },
    /// `/profile` — the signed-in viewer's own profile page.
    ProfileOwn,
    /// `/settings` (authenticated account and security forms).
    Settings,
    /// `/feed/compose` and its `/compose` alias (authenticated no-JS composer;
    /// SSR-only).
    Compose,
    /// `/communities` (authenticated recommended-communities list; SSR-only).
    Communities,
    /// `/communities/{slug}` (authenticated community page; SSR-only).
    Community {
        /// URL slug.
        slug: String,
    },
    /// `/communities/{slug}/settings` (owner-only community settings;
    /// SSR-only).
    CommunitySettings {
        /// URL slug.
        slug: String,
    },
    /// `/communities/own` (empty owned-communities surface; SSR-only).
    CommunitiesOwn,
    /// `/music/genre/{genreId}` (authenticated genre page; SSR-only).
    MusicGenre {
        /// URL genre id.
        genre_id: String,
    },
    /// `/music/genre/{genreId}/{subgenreId}` (the genre page scoped to one
    /// subgenre; SSR-only).
    MusicSubgenre {
        /// URL genre id.
        genre_id: String,
        /// URL subgenre id.
        subgenre_id: String,
    },
    /// `/music/artist/{artistUuid}` (authenticated artist page; SSR-only).
    MusicArtist {
        /// URL artist uuid.
        artist_uuid: String,
    },
    /// `/music/playlist/{playlistId}` (authenticated playlist page;
    /// SSR-only).
    MusicPlaylist {
        /// URL playlist id.
        playlist_id: String,
    },
    /// `/music` (authenticated music hub; SSR-only).
    Music,
    /// `/people` or `/people?q=…`.
    People {
        /// Search text; absent when the list is unfiltered.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        query: Option<String>,
    },
    /// `/notifications` (authenticated Tier 1 shell).
    Notifications,
    /// `/messages` (authenticated read-only conversation list shell;
    /// SSR-only).
    Messages,
    /// `/rules`.
    Rules,
    /// `/download` (public static APK channel page; SSR-only).
    Download,
    /// `/login` (SSR-only no-JS auth form; not part of the hydrated group).
    Login,
    /// Localized error page.
    Error {
        /// Error kind.
        kind: ErrorKind,
    },
}

impl Route {
    /// Stable route key used for hydration ids and snapshot scoping.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Feed { page } => format!("feed:{page}"),
            Self::Profile { username } => format!("profile:{username}"),
            Self::ProfileOwn => "profile-own".to_string(),
            Self::Settings => "settings".to_string(),
            Self::Compose => "compose".to_string(),
            Self::Communities => "communities".to_string(),
            Self::Community { slug } => format!("community:{slug}"),
            Self::CommunitySettings { slug } => format!("community_settings:{slug}"),
            Self::CommunitiesOwn => "communities_own".to_string(),
            Self::MusicGenre { genre_id } => format!("music_genre:{genre_id}"),
            Self::MusicSubgenre {
                genre_id,
                subgenre_id,
            } => format!("music_subgenre:{genre_id}:{subgenre_id}"),
            Self::MusicArtist { artist_uuid } => format!("music_artist:{artist_uuid}"),
            Self::MusicPlaylist { playlist_id } => format!("music_playlist:{playlist_id}"),
            Self::Music => "music".to_string(),
            Self::People { query } => match query {
                Some(query) => format!("people:{query}"),
                None => "people".to_string(),
            },
            Self::Notifications => "notifications".to_string(),
            Self::Messages => "messages".to_string(),
            Self::Rules => "rules".to_string(),
            Self::Download => "download".to_string(),
            Self::Login => "login".to_string(),
            Self::Error { kind } => format!("error:{}", error_key(*kind)),
        }
    }
}

const fn error_key(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NotFound => "not-found",
        ErrorKind::ProfileNotFound => "profile-not-found",
        ErrorKind::InvalidPage => "invalid-page",
        ErrorKind::InvalidQuery => "invalid-query",
        ErrorKind::NotificationsUnavailable => "notifications-unavailable",
        ErrorKind::CommunitiesUnavailable => "communities-unavailable",
        ErrorKind::MusicUnavailable => "music-unavailable",
    }
}

/// Token theme. Only the committed dark token set exists; the attribute is
/// carried through hydration so a future light set does not change the view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Neutral Black backgrounds and Cold Silver content.
    #[default]
    Dark,
}

impl Theme {
    /// `data-flora-theme` value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
        }
    }
}

/// One render request: route plus locale/origin/theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageData {
    /// Requested route.
    pub route: Route,
    /// Negotiated locale.
    pub locale: Locale,
    /// Browser-facing origin, without a trailing slash requirement.
    pub origin: String,
    /// Token theme.
    pub theme: Theme,
    /// Render-only login form state (tokens, action, error).
    ///
    /// Never part of the hydration payload: `/login` is SSR-only and the form
    /// carries single-use tokens that the route vocabulary does not own.
    pub login: Option<LoginRender>,
    /// Render-only signed-in chrome state (logout form CSRF value).
    ///
    /// Never part of the hydration payload: the header is server markup and is
    /// not adopted by the client entry, so a session value never travels in
    /// `data-flora-payload`.
    pub account: Option<AccountRender>,
    /// Render-only settings form state (tokens, action, enrolment).
    ///
    /// Never part of the hydration payload: `/settings` carries single-use
    /// tokens and a one-time TOTP secret, so the route is SSR-only.
    pub settings: Option<SettingsRender>,
    /// Render-only composer state (tokens, action, draft, error).
    ///
    /// Never part of the hydration payload: `/feed/compose` and its `/compose`
    /// alias carry single-use form tokens and are SSR-only, like `/login` and
    /// `/settings`.
    pub compose: Option<ComposeRender>,
    /// Render-only notification inbox rows and unread counter.
    ///
    /// Never part of the hydration payload: `/notifications` is SSR-only and
    /// the rows are per-user data normalized from the inbox upstream, not
    /// route data the client could re-render without a fetch.
    pub notifications: Option<NotificationsRender>,
}

impl PageData {
    /// Request without render-only form state.
    #[must_use]
    pub fn new(route: Route, locale: Locale, origin: String, theme: Theme) -> Self {
        Self {
            route,
            locale,
            origin,
            theme,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        }
    }
}

/// Render-only signed-in chrome state supplied by the shell route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRender {
    /// Session CSRF value for the logout form.
    pub csrf_token: String,
}

/// Render-only login form state supplied by the shell route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginRender {
    /// Same-origin form action.
    pub action: String,
    /// Shell schema form id (`__flora_form_id`).
    pub form_id: String,
    /// Single-use signed form token (`__flora_form_token`).
    pub form_token: String,
    /// Session CSRF value (`__flora_csrf`).
    pub csrf_token: String,
    /// Failure to show above the fields.
    pub error: Option<LoginErrorKind>,
    /// The account needs the TOTP code; render that field.
    pub two_factor: bool,
}

/// Render-only settings state supplied by the shell route.
#[derive(Clone, PartialEq, Eq)]
pub struct SettingsRender {
    /// Same-origin form action.
    pub action: String,
    /// Session CSRF value (`__flora_csrf`).
    pub csrf_token: String,
    /// Failure to show above the forms.
    pub error: Option<SettingsErrorKind>,
    /// Success notice after a redirect.
    pub notice: Option<SettingsNotice>,
    /// Fresh enrolment shown exactly once; `None` on every other render.
    pub enrollment: Option<EnrollmentRender>,
    /// Password form that starts enrolment.
    pub setup: SettingsFormRender,
    /// Code form that confirms enrolment; present together with `enrollment`.
    pub enable: Option<SettingsFormRender>,
    /// Password + code form that disables two-factor authentication.
    pub disable: SettingsFormRender,
}

/// Authored trellis surface of the shared no-JS composer.
///
/// `/feed/compose` and `/compose` render the same form but resolve different
/// layout trees, so the surface travels with the render-only form state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposeSurface {
    /// `/feed/compose` (layout `feed_compose`).
    FeedCompose,
    /// `/compose` alias (layout `compose`).
    Compose,
}

impl ComposeSurface {
    /// Layout surface name used by the generated box classes.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FeedCompose => "feed_compose",
            Self::Compose => "compose",
        }
    }
}

/// Render-only composer state supplied by the shell route.
#[derive(Clone, PartialEq, Eq)]
pub struct ComposeRender {
    /// Authored trellis surface rendered for this request.
    pub surface: ComposeSurface,
    /// Same-origin form action.
    pub action: String,
    /// Shell schema form id (`__flora_form_id`).
    pub form_id: String,
    /// Single-use signed form token (`__flora_form_token`).
    pub form_token: String,
    /// Session CSRF value (`__flora_csrf`).
    pub csrf_token: String,
    /// Failure to show above the field.
    pub error: Option<ComposeErrorKind>,
    /// Draft text returned to the browser after a rejected submit.
    pub value: String,
}

impl fmt::Debug for ComposeRender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ComposeRender")
            .field("action", &self.action)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

/// One inbox row as the shell route normalized it from the upstream DTO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRow {
    /// Notification uuid; the row identity the live refresh matches on.
    pub uuid: String,
    /// Server-rendered sentence shown in the row.
    pub text: String,
    /// Whether the viewer has read the notification.
    pub is_read: bool,
}

/// Render-only notification inbox data supplied by the shell route.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotificationsRender {
    /// Inbox rows, newest first.
    pub items: Vec<NotificationRow>,
    /// Unread notifications of the viewer.
    pub unread: u32,
}

/// Composer failure shown above the textarea.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposeErrorKind {
    /// The submitted text was empty after trimming.
    Empty,
    /// The submitted text exceeded the post bound.
    TooLong,
    /// The upstream rejected the text (validation or conflict).
    Rejected,
    /// The upstream rejected the write (community permission).
    Forbidden,
    /// The single-use form expired or was already used.
    FormExpired,
    /// The form limit was hit.
    RateLimited,
    /// The upstream is unavailable.
    Unavailable,
}

impl ComposeErrorKind {
    /// Catalog key of the localized message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Empty => "compose.error.empty",
            Self::TooLong => "compose.error.too_long",
            Self::Rejected => "compose.error.rejected",
            Self::Forbidden => "compose.error.forbidden",
            Self::FormExpired => "compose.error.expired",
            Self::RateLimited => "compose.error.rate_limit",
            Self::Unavailable => "compose.error.unavailable",
        }
    }
}

impl fmt::Debug for SettingsRender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SettingsRender")
            .field("action", &self.action)
            .field("error", &self.error)
            .field("notice", &self.notice)
            .field("enrollment", &self.enrollment)
            .finish_non_exhaustive()
    }
}

/// One rendered settings form: schema id plus its single-use token.
#[derive(Clone, PartialEq, Eq)]
pub struct SettingsFormRender {
    /// Shell schema form id (`__flora_form_id`).
    pub form_id: String,
    /// Single-use signed form token (`__flora_form_token`).
    pub form_token: String,
}

impl fmt::Debug for SettingsFormRender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SettingsFormRender")
            .field("form_id", &self.form_id)
            .finish_non_exhaustive()
    }
}

/// Fresh TOTP enrolment rendered exactly once after a successful setup.
#[derive(Clone, PartialEq, Eq)]
pub struct EnrollmentRender {
    /// Base32 secret.
    pub secret: String,
    /// `otpauth://` URI for the authenticator application.
    pub otpauth_uri: String,
}

impl fmt::Debug for EnrollmentRender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EnrollmentRender")
            .finish_non_exhaustive()
    }
}

/// Localized settings failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsErrorKind {
    /// Wrong password/code, or the operation conflicts with the account state.
    InvalidConfirmation,
    /// The single-use form expired or was already used.
    FormExpired,
    /// The anonymous/per-account form limit was hit.
    RateLimited,
    /// The upstream is unavailable.
    Unavailable,
}

impl SettingsErrorKind {
    /// Catalog key of the localized message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::InvalidConfirmation => "settings.error.invalid",
            Self::FormExpired => "settings.error.expired",
            Self::RateLimited => "settings.error.rate_limit",
            Self::Unavailable => "settings.error.unavailable",
        }
    }
}

/// Success notice shown after a redirect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsNotice {
    /// Two-factor authentication was enabled.
    Enabled,
    /// Two-factor authentication was disabled.
    Disabled,
}

impl SettingsNotice {
    /// Catalog key of the localized notice.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Enabled => "settings.notice.enabled",
            Self::Disabled => "settings.notice.disabled",
        }
    }

    /// Notice selected by a `?status=` value.
    #[must_use]
    pub fn from_status(status: &str) -> Option<Self> {
        match status {
            "enabled" => Some(Self::Enabled),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

/// Primary navigation href for `/feed`.
pub const FEED_HREF: &str = "/feed";

/// Document title separator: two non-breaking spaces, an en dash and two more
/// non-breaking spaces, the same shape as the app `FLORA_TITLE_SEPARATOR`.
/// Ordinary spaces are collapsed by HTML; the long dash is not the separator.
pub const FLORA_TITLE_SEPARATOR: &str = "\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}";

/// Primary navigation href for `/people`.
pub const PEOPLE_HREF: &str = "/people";

/// Primary navigation href for the signed-in `/profile` page.
pub const PROFILE_HREF: &str = "/profile";

/// Primary navigation href for `/notifications` (signed-in entry).
pub const NOTIFICATIONS_HREF: &str = "/notifications";

/// Primary navigation href for `/rules`.
pub const RULES_HREF: &str = "/rules";

/// Signed-in account settings page.
pub const SETTINGS_HREF: &str = "/settings";

/// Signed-in no-JS composer page.
pub const COMPOSE_HREF: &str = "/feed/compose";

/// Maximum post text accepted by the composer and by the create-post contract.
pub const COMPOSE_MAX_CHARS: usize = 5000;

/// Latest Flora APK channel release rendered by `/download`.
///
/// The Next.js source reads `releases.json` at request time. The shell route is
/// SSR-only without a channel upstream, so the first Tier 2 slice renders this
/// recorded catalog; data-plane parity with the live channel remains a W7b2a1
/// residual. Tuple fields: version, published label (`ru-RU`), size label, APK URL.
const DOWNLOAD_LATEST: (&str, &str, &str, &str) = (
    "0.16.0-alpha",
    "28 декабря 2026 г.",
    "~118 МБ",
    "https://social.flora-s.net/apk/flora-v0.16.0-alpha.apk",
);

/// Older Flora APK channel releases, newest first (same snapshot as
/// [`DOWNLOAD_LATEST`]).
const DOWNLOAD_OLDER: [(&str, &str, &str, &str); 18] = [
    (
        "0.15.0-alpha",
        "8 ноября 2026 г.",
        "~140 МБ",
        "https://social.flora-s.net/apk/flora-v0.15.0-alpha.apk",
    ),
    (
        "0.14.0-alpha",
        "9 октября 2026 г.",
        "~140 МБ",
        "https://social.flora-s.net/apk/flora-v0.14.0-alpha.apk",
    ),
    (
        "0.13.3-alpha",
        "28 августа 2026 г.",
        "~139 МБ",
        "https://social.flora-s.net/apk/flora-v0.13.3-alpha.apk",
    ),
    (
        "0.13.2-alpha",
        "27 августа 2026 г.",
        "~139 МБ",
        "https://social.flora-s.net/apk/flora-v0.13.2-alpha.apk",
    ),
    (
        "0.13.1-alpha",
        "27 августа 2026 г.",
        "~139 МБ",
        "https://social.flora-s.net/apk/flora-v0.13.1-alpha.apk",
    ),
    (
        "0.13.0-alpha",
        "26 августа 2026 г.",
        "~139 МБ",
        "https://social.flora-s.net/apk/flora-v0.13.0-alpha.apk",
    ),
    (
        "0.12.0-alpha",
        "16 августа 2026 г.",
        "~139 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.12.0-alpha-android-b0de0e53.apk",
    ),
    (
        "0.11.0-alpha",
        "8 августа 2026 г.",
        "~139 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.11.0-alpha-android.apk",
    ),
    (
        "0.10.0-alpha",
        "3 августа 2026 г.",
        "~139 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.10.0-alpha-android.apk",
    ),
    (
        "0.9.0-alpha",
        "27 июля 2026 г.",
        "~138 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.9.0-alpha-android.apk",
    ),
    (
        "0.8.0-alpha",
        "21 июля 2026 г.",
        "~137 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.8.0-alpha-android.apk",
    ),
    (
        "0.7.0-alpha",
        "19 июля 2026 г.",
        "~137 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.7.0-alpha-android.apk",
    ),
    (
        "0.6.0-alpha",
        "17 июля 2026 г.",
        "~137 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.6.0-alpha-android.apk",
    ),
    (
        "0.5.0-alpha",
        "11 июля 2026 г.",
        "~131 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.5.0-alpha-android.apk",
    ),
    (
        "0.4.0-alpha",
        "4 июля 2026 г.",
        "~131 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.4.0-alpha-android.apk",
    ),
    (
        "0.3.0-alpha",
        "30 июня 2026 г.",
        "~250 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.3.0-alpha-android.apk",
    ),
    (
        "0.2.0-alpha",
        "25 июня 2026 г.",
        "~250 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.2.0-alpha-android.apk",
    ),
    (
        "0.1.0-alpha",
        "20 июня 2026 г.",
        "~250 МБ",
        "https://social.flora-s.net/apk/flora.social-v0.1.0-alpha-android.apk",
    ),
];

/// Sign-in entry used by the signed-out header.
pub const LOGIN_HREF: &str = "/login";

/// Same-origin logout action rendered as a POST form in the header.
pub const LOGOUT_ACTION: &str = "/logout";

/// Primary-navigation hrefs in render order.
pub const NAV_HREFS: [&str; 5] = [
    FEED_HREF,
    PEOPLE_HREF,
    PROFILE_HREF,
    NOTIFICATIONS_HREF,
    RULES_HREF,
];

/// Active primary navigation entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Active {
    /// `/feed`
    Feed,
    /// `/profile/{username}`
    Profile,
    /// `/profile` (own profile, signed-in entry)
    ProfileOwn,
    /// `/settings` (no primary-navigation entry)
    Settings,
    /// `/people`
    People,
    /// `/notifications`
    Notifications,
    /// `/rules`
    Rules,
    /// No primary navigation entry (login and errors).
    None,
}

impl Active {
    /// Href of the primary-navigation link this entry marks with `aria-current`.
    ///
    /// A public profile page is not in the primary navigation; the signed-in own
    /// profile is. The client router uses the same mapping when it patches the
    /// non-hydrated header after a `<main>` swap.
    #[must_use]
    pub const fn nav_href(self) -> Option<&'static str> {
        match self {
            Self::Feed => Some(FEED_HREF),
            Self::People => Some(PEOPLE_HREF),
            Self::ProfileOwn => Some(PROFILE_HREF),
            Self::Notifications => Some(NOTIFICATIONS_HREF),
            Self::Profile | Self::None | Self::Settings => None,
            Self::Rules => Some(RULES_HREF),
        }
    }
}

/// Localized chrome labels shared by every page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chrome {
    /// Site name.
    pub site_name: String,
    /// Skip-link label.
    pub skip_label: String,
    /// Primary navigation accessible name.
    pub nav_aria: String,
    /// Feed navigation label.
    pub feed_label: String,
    /// People navigation label.
    pub people_label: String,
    /// Own-profile navigation label (signed-in header only).
    pub profile_label: String,
    /// Notifications navigation label (signed-in header only).
    pub notifications_label: String,
    /// Rules navigation label.
    pub rules_label: String,
    /// Signed-out header link label.
    pub sign_in_label: String,
    /// Signed-in header logout button label.
    pub logout_label: String,
}

/// Signed-in header state of one render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountChrome {
    /// Session CSRF value posted by the logout form.
    pub csrf_token: String,
}

/// Robots directive for the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Robots {
    /// Indexable first page.
    IndexFollow,
    /// Crawlable but not indexed (pagination).
    NoIndexFollow,
    /// Error pages.
    NoIndexNoFollow,
}

impl Robots {
    /// `meta robots` value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IndexFollow => "index,follow",
            Self::NoIndexFollow => "noindex,follow",
            Self::NoIndexNoFollow => "noindex,nofollow",
        }
    }
}

/// One feed card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostCard {
    /// Post title.
    pub title: String,
    /// Author username (URL segment).
    pub author: String,
    /// Localized "by {name}" line.
    pub by: String,
    /// Short excerpt.
    pub excerpt: String,
}

/// One profile post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilePost {
    /// Post title.
    pub title: String,
    /// Short excerpt.
    pub excerpt: String,
}

/// Pagination links for the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pagination {
    /// Accessible name.
    pub aria_label: String,
    /// Previous-page link, if any.
    pub previous: Option<NavLink>,
    /// Next-page link, if any.
    pub next: Option<NavLink>,
    /// "Page N of M" status text.
    pub status: String,
}

/// One pagination link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavLink {
    /// Target href.
    pub href: String,
    /// Visible label.
    pub label: String,
}

/// Feed page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedContent {
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Accessible name of the posts list.
    pub posts_label: String,
    /// Empty-state text when the page has no posts.
    pub empty: Option<String>,
    /// Page posts.
    pub posts: Vec<PostCard>,
    /// Pagination, omitted for a single page.
    pub pagination: Option<Pagination>,
    /// Signed-in composer link; absent for an anonymous browser.
    pub compose: Option<NavLink>,
}

/// Profile page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileContent {
    /// Display name (H1).
    pub name: String,
    /// `@username` line.
    pub handle: String,
    /// Bio paragraph.
    pub bio: String,
    /// Posts section heading.
    pub posts_label: String,
    /// Empty-state text.
    pub empty: Option<String>,
    /// Profile posts.
    pub posts: Vec<ProfilePost>,
    /// Back-to-feed label.
    pub back_label: String,
}

/// Own-profile page body (signed-in `/profile`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileOwnContent {
    /// Display name (H1).
    pub name: String,
    /// `@username` line.
    pub handle: String,
    /// Bio paragraph.
    pub bio: String,
    /// Own posts section heading.
    pub posts_label: String,
    /// Empty-state text.
    pub empty: Option<String>,
    /// Own posts.
    pub posts: Vec<ProfilePost>,
    /// Link to the public profile page.
    pub public_label: String,
    /// Href of the public profile page.
    pub public_href: String,
    /// Link to the people directory.
    pub people_label: String,
    /// Back-to-feed label.
    pub back_label: String,
}

/// Input kind of one settings field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsFieldKind {
    /// `input[type=password]`.
    Password,
    /// `input[type=text]`.
    Text,
}

/// One rendered settings form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsField {
    /// Submitted name.
    pub name: String,
    /// Field label.
    pub label: String,
    /// Input kind.
    pub kind: SettingsFieldKind,
    /// Optional hint text.
    pub hint: Option<String>,
    /// Optional `autocomplete` token.
    pub autocomplete: Option<String>,
}

/// One rendered settings form.
#[derive(Clone, PartialEq, Eq)]
pub struct SettingsForm {
    /// Form legend.
    pub legend: String,
    /// Shell schema form id.
    pub form_id: String,
    /// Single-use form token.
    pub form_token: String,
    /// Fields in render order.
    pub fields: Vec<SettingsField>,
    /// Submit button label.
    pub submit_label: String,
}

impl fmt::Debug for SettingsForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SettingsForm")
            .field("legend", &self.legend)
            .field("form_id", &self.form_id)
            .field("fields", &self.fields)
            .finish_non_exhaustive()
    }
}

/// Fresh enrolment section shown exactly once.
#[derive(Clone, PartialEq, Eq)]
pub struct EnrollmentContent {
    /// Instructions (scan or enter the key).
    pub intro: String,
    /// Secret label.
    pub secret_label: String,
    /// Base32 secret.
    pub secret: String,
    /// Setup-link label.
    pub uri_label: String,
    /// `otpauth://` URI.
    pub uri: String,
    /// Code form that confirms enrolment.
    pub enable: SettingsForm,
}

impl fmt::Debug for EnrollmentContent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EnrollmentContent")
            .field("intro", &self.intro)
            .field("enable", &self.enable)
            .finish_non_exhaustive()
    }
}

/// `/settings` body: authenticated account and security forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsContent {
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Security section heading.
    pub security_heading: String,
    /// Security section intro.
    pub security_intro: String,
    /// Localized failure alert.
    pub error: Option<String>,
    /// Localized success notice.
    pub notice: Option<String>,
    /// Same-origin form action.
    pub action: String,
    /// Session CSRF value.
    pub csrf_token: String,
    /// Form that starts enrolment.
    pub setup: SettingsForm,
    /// Fresh enrolment plus its confirmation form.
    pub enrollment: Option<EnrollmentContent>,
    /// Form that disables two-factor authentication.
    pub disable: SettingsForm,
    /// Back-to-profile label.
    pub back_label: String,
}

/// One person card on `/people`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonCard {
    /// Display name.
    pub name: String,
    /// `@username` line.
    pub handle: String,
    /// Profile bio.
    pub bio: String,
    /// `/profile/{username}`.
    pub href: String,
    /// Accessible link label.
    pub open_label: String,
}

/// One notification row on `/notifications`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationCard {
    /// Stable row identity (`notificationUuid`).
    pub uuid: String,
    /// Server-rendered sentence shown in the row.
    pub text: String,
    /// Unread marker the live refresh also paints.
    pub unread: bool,
}

/// Element id of the notification list the live refresh replaces in place.
pub const NOTIFICATIONS_LIST_ID: &str = "flora-notifications-list";
/// Element id of the unread counter (hidden when zero).
pub const NOTIFICATIONS_UNREAD_ID: &str = "flora-notifications-unread";
/// Element id of the empty-inbox sentence.
pub const NOTIFICATIONS_EMPTY_ID: &str = "flora-notifications-empty";
/// Element id of the live-refresh status line (`role="status"`).
pub const NOTIFICATIONS_STATUS_ID: &str = "flora-notifications-status";

/// Notifications page body: authenticated list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationsContent {
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Accessible name of the list.
    pub list_label: String,
    /// Empty-inbox sentence.
    pub empty_label: String,
    /// Unread notifications of the viewer.
    pub unread_count: u32,
    /// Formatted unread counter (hidden when zero).
    pub unread_label: String,
    /// `{count}` template the live refresh re-renders with.
    pub unread_template: String,
    /// Live-refresh failure status.
    pub refresh_error: String,
    /// Notification rows.
    pub items: Vec<NotificationCard>,
}

/// Messages page body: the read-only conversation list shell (SSR-only).
///
/// The source page is the FSCP chat; this slice renders only the list
/// surface, so the body is a marker. The inert search, sort, sender filter and
/// archive controls and the empty sentence live in the view. The thread,
/// folders, create menu and composer stay with the front-door owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagesContent;

/// People page body: search form plus the filtered list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeopleContent {
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Search field label.
    pub search_label: String,
    /// Search field hint.
    pub search_hint: String,
    /// Submit button label.
    pub submit_label: String,
    /// Clear-search link label (rendered only when a query is active).
    pub clear_label: String,
    /// Active search text echoed into the field.
    pub query: Option<String>,
    /// Localized result count.
    pub found: String,
    /// Accessible name of the result list.
    pub results_label: String,
    /// Empty-state text when the filter matches nobody.
    pub empty: Option<String>,
    /// Matching people.
    pub people: Vec<PersonCard>,
}

/// Rules page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesContent {
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Ordered rule texts.
    pub rules: Vec<String>,
}

/// One APK channel release rendered by `/download`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRelease {
    /// Channel version.
    pub version: String,
    /// Meta sentence: the primary release carries the `Версия …` prefix, a row
    /// carries only the date and size, exactly as the source page renders it.
    pub meta: String,
    /// Immutable channel APK URL.
    pub apk_url: String,
}

/// Download page body (`/download`, SSR-only).
///
/// The page is Russian-only in the source; the shell route pins that locale
/// instead of translating the channel UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadContent {
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Accessible name of the primary section and the CTA label.
    pub primary_label: String,
    /// Latest channel release.
    pub latest: DownloadRelease,
    /// Heading of the older-releases section.
    pub older_heading: String,
    /// Label of every row link.
    pub download_label: String,
    /// Older releases, newest first.
    pub older: Vec<DownloadRelease>,
}

/// Error page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorContent {
    /// H1.
    pub heading: String,
    /// Optional explanation (invalid page).
    pub body: Option<String>,
    /// Back-to-feed label.
    pub back_label: String,
}

/// Login page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginContent {
    /// H1.
    pub heading: String,
    /// Accessible name of the credential form (same as the H1).
    pub form_label: String,
    /// Intro paragraph.
    pub intro: String,
    /// Identifier field label.
    pub identifier_label: String,
    /// Identifier field hint.
    pub identifier_hint: String,
    /// Password field label.
    pub password_label: String,
    /// TOTP field label (only when [`Self::two_factor`]).
    pub two_factor_label: String,
    /// TOTP field hint (only when [`Self::two_factor`]).
    pub two_factor_hint: String,
    /// Submit button label.
    pub submit_label: String,
    /// Localized failure message above the fields.
    pub error: Option<String>,
    /// Same-origin form action.
    pub action: String,
    /// Shell schema form id.
    pub form_id: String,
    /// Single-use form token.
    pub form_token: String,
    /// Session CSRF value.
    pub csrf_token: String,
    /// Render the TOTP field.
    pub two_factor: bool,
}

/// Composer page body (`/feed/compose` and `/compose`, SSR-only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeContent {
    /// Authored trellis surface of this composer URL.
    pub surface: ComposeSurface,
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Textarea label.
    pub label: String,
    /// Textarea hint (character bound).
    pub hint: String,
    /// Submit button label.
    pub submit_label: String,
    /// Cancel link label.
    pub cancel_label: String,
    /// Character bound shown in the hint and enforced by `maxlength`.
    pub max_length: usize,
    /// Draft text after a rejected submit; empty on the first render.
    pub value: String,
    /// Localized failure message above the field.
    pub error: Option<String>,
    /// Same-origin form action.
    pub action: String,
    /// Shell schema form id.
    pub form_id: String,
    /// Single-use form token.
    pub form_token: String,
    /// Session CSRF value.
    pub csrf_token: String,
}

/// One recommended community card on `/communities`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityCard {
    /// Community display name.
    pub name: String,
    /// Localized member counter (`N участников`).
    pub members: String,
}

/// One community profile read from the upstream for `/communities/{slug}`.
///
/// The shell maps the closed upstream DTO into this card before the view
/// formats it; the raw counter stays numeric so the view owns the Russian
/// grouping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityProfileCard {
    /// Community display name.
    pub name: String,
    /// Member counter.
    pub member_count: u64,
    /// Whether the viewer sees the private flag.
    pub is_private: bool,
}

/// One community read from the upstream for `/communities/{slug}/settings`.
///
/// The settings page is the owner's read-only adaptation of the source tabs;
/// the toggle state is derived from the private flag (`checked = !is_private`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunitySettingsCard {
    /// Community display name.
    pub name: String,
    /// Community slug; the page renders it as the «Ссылка» value and the
    /// address hint.
    pub slug: String,
    /// Whether the community is private.
    pub is_private: bool,
}

/// Community settings body (`/communities/{slug}/settings`, SSR-only).
///
/// The community is read from the upstream per session, so the page renders
/// once on the server and carries no hydration payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunitySettingsContent {
    /// The owner's community.
    pub community: CommunitySettingsCard,
}

/// Community page body (`/communities/{slug}`, SSR-only).
///
/// The profile is read from the upstream per session, so the page renders once
/// on the server and carries no hydration payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityContent {
    /// H1: the community name.
    pub heading: String,
    /// Localized member counter (`N участников`).
    pub members: String,
    /// Owner-only privacy note; absent for a public community.
    pub private_note: Option<String>,
    /// Link label back to the communities list.
    pub back_label: String,
    /// Link target (`/communities`).
    pub back_href: String,
}

/// Recommended-communities page body (`/communities`, SSR-only).
///
/// The cards are read from the recommendation upstream per session, so the page
/// renders once on the server and carries no hydration payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunitiesContent {
    /// H1.
    pub heading: String,
    /// Accessible name of the recommendation list.
    pub list_label: String,
    /// Empty-state sentence from the source page.
    pub empty: String,
    /// Link label to the viewer's own communities.
    pub own_label: String,
    /// Link target (`/communities/own`).
    pub own_href: String,
    /// Recommended community cards in rank order.
    pub items: Vec<CommunityCard>,
}

/// Empty owned-communities surface (`/communities/own`, SSR-only).
///
/// The source page lists owned communities and redirects to the first one;
/// this slice has no communities data plane, so the SSR page renders the
/// source "not found" sentence with a link back to the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunitiesOwnContent {
    /// H1.
    pub heading: String,
    /// Empty-state sentence.
    pub empty: String,
    /// Link label back to the communities list.
    pub link_label: String,
    /// Link target.
    pub link_href: String,
}

/// One track read from the upstream for a genre collection.
///
/// The raw duration stays in milliseconds so the view owns the source `m:ss`
/// formatting, like the community member counter keeps its numeric value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicTrackSourceCard {
    /// Track title.
    pub title: String,
    /// Flattened artist line (`artistDisplay`).
    pub artist: String,
    /// Track duration in milliseconds.
    pub duration_ms: u32,
}

/// One collection read from the upstream for a genre page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicCollectionCard {
    /// Collection display title from the wire.
    pub title: String,
    /// Tracks of the collection in display order.
    pub tracks: Vec<MusicTrackSourceCard>,
}

/// One subgenre of a genre page read from the upstream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicSubgenreSourceCard {
    /// Stable subgenre id from the wire.
    pub id: String,
    /// Subgenre display title.
    pub title: String,
}

/// One genre page read from the upstream for the genre routes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicGenreCard {
    /// Genre display title.
    pub title: String,
    /// Subgenres in taxonomy order.
    pub subgenres: Vec<MusicSubgenreSourceCard>,
    /// Track collections in wire order (`popular`, `new`).
    pub collections: Vec<MusicCollectionCard>,
}

/// One genre of the catalog read from the upstream for the `/music` hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicGenreLinkSource {
    /// Stable genre id from the wire.
    pub id: String,
    /// Genre display title.
    pub title: String,
}

/// Genre catalog read from the upstream for the `/music` hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicHubCard {
    /// Genres in taxonomy order.
    pub genres: Vec<MusicGenreLinkSource>,
}

/// One rendered subgenre chip: the label and whether it marks the active scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicChip {
    /// Chip label from the wire (`Всё` for the unscoped chip).
    pub title: String,
    /// Whether the chip marks the page's active scope.
    pub active: bool,
}

/// Authored layout the shared genre page body renders under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicGenreSurface {
    /// `/music/genre/{genreId}`.
    Genre,
    /// `/music/genre/{genreId}/{subgenreId}`.
    Subgenre,
}

impl MusicGenreSurface {
    /// Surface segment of the generated web box classes.
    #[must_use]
    pub const fn box_prefix(self) -> &'static str {
        match self {
            Self::Genre => "music_genre",
            Self::Subgenre => "music_subgenre",
        }
    }

    /// Full box class (`flora-trellis-web-<surface>-<box>`).
    #[must_use]
    pub fn box_class(self, box_id: &str) -> String {
        format!("flora-trellis-web-{}-{box_id}", self.box_prefix())
    }
}

/// One track card of a genre collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicTrackCard {
    /// Track title.
    pub title: String,
    /// Flattened artist line (`artistDisplay`).
    pub artist: String,
    /// Duration formatted like the source (`m:ss`).
    pub duration: String,
    /// First uppercase character of the title (the source cover fallback).
    pub initial: String,
}

/// One collection section of a genre page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicCollectionContent {
    /// Collection display title from the wire.
    pub title: String,
    /// Formatted track cards in display order.
    pub tracks: Vec<MusicTrackCard>,
}

/// Genre page body (`/music/genre/{genreId}` and its subgenre scope,
/// SSR-only).
///
/// The genre page is read from the upstream per session, so the page renders
/// once on the server and carries no hydration payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicGenreContent {
    /// Authored layout this body renders under.
    pub surface: MusicGenreSurface,
    /// Source kicker above the genre title («Жанр»).
    pub kicker: String,
    /// H1: the genre title.
    pub heading: String,
    /// Inert subgenre chips: «Всё» followed by the subgenre titles in wire
    /// order; the chip of the active scope is marked active.
    pub chips: Vec<MusicChip>,
    /// Track collections in wire order; titles come from the wire.
    pub collections: Vec<MusicCollectionContent>,
    /// Empty-state sentence of a collection without tracks.
    pub empty: String,
}

/// One tab of the music hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicTab {
    /// Tab label from the source.
    pub label: String,
    /// Whether the tab marks the page's active scope.
    pub active: bool,
}

/// One genre card of the music hub, linked to its genre page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicGenreLink {
    /// Stable genre id from the wire.
    pub id: String,
    /// Genre display title.
    pub title: String,
    /// Genre page href (`/music/genre/{id}`).
    pub href: String,
}

/// Music hub body (`/music`, SSR-only).
///
/// The genre catalog is read from the upstream per session, so the page
/// renders once on the server and carries no hydration payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicHubContent {
    /// H1: the source page title («Музыка»).
    pub heading: String,
    /// Search field placeholder («Поиск по музыке»).
    pub search_placeholder: String,
    /// Browse tabs; «Рекомендации» is active on the source page.
    pub tabs: Vec<MusicTab>,
    /// Section title of the genres carousel («Жанры»).
    pub genres_heading: String,
    /// Genre cards in catalog order, linked to `/music/genre/{id}`.
    pub genres: Vec<MusicGenreLink>,
}

/// One artist read from the upstream for `/music/artist/{artistUuid}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicArtistCard {
    /// Artist display name.
    pub display_name: String,
    /// Published tracks of the artist across all pages.
    pub tracks_count: u32,
    /// Linked user account uuid; absent when the artist is not linked.
    pub linked_user_uuid: Option<String>,
}

/// Artist page body (`/music/artist/{artistUuid}`, SSR-only).
///
/// The artist and the first track page are read from the upstream per
/// session, so the page renders once on the server and carries no hydration
/// payload. Track durations stay in milliseconds; the view owns the source
/// `m:ss` formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicArtistContent {
    /// Artist header data.
    pub artist: MusicArtistCard,
    /// Tracks of the first page in wire order.
    pub tracks: Vec<MusicTrackSourceCard>,
}

/// One playlist read from the upstream for `/music/playlist/{playlistId}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicPlaylistCard {
    /// Playlist display title.
    pub title: String,
    /// Playlist track counter from the wire (`trackCount`).
    pub track_count: u32,
    /// Playlist tracks in display order.
    pub tracks: Vec<MusicTrackSourceCard>,
}

/// Playlist page body (`/music/playlist/{playlistId}`, SSR-only).
///
/// The playlist is read from the upstream per session, so the page renders
/// once on the server and carries no hydration payload. Track durations stay
/// in milliseconds; the view owns the source `m:ss` formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicPlaylistContent {
    /// Playlist header data and its tracks.
    pub playlist: MusicPlaylistCard,
}

/// Route body variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// `/feed`
    Feed(FeedContent),
    /// `/profile/{username}`
    Profile(ProfileContent),
    /// `/profile`
    ProfileOwn(ProfileOwnContent),
    /// `/settings`
    Settings(Box<SettingsContent>),
    /// `/feed/compose` and `/compose` (SSR-only)
    Compose(ComposeContent),
    /// `/communities` (SSR-only)
    Communities(CommunitiesContent),
    /// `/communities/{slug}` (SSR-only)
    Community(CommunityContent),
    /// `/communities/{slug}/settings` (SSR-only)
    CommunitySettings(CommunitySettingsContent),
    /// `/communities/own` (SSR-only)
    CommunitiesOwn(CommunitiesOwnContent),
    /// `/music/genre/{genreId}` (SSR-only)
    MusicGenre(MusicGenreContent),
    /// `/music/artist/{artistUuid}` (SSR-only)
    MusicArtist(MusicArtistContent),
    /// `/music/playlist/{playlistId}` (SSR-only)
    MusicPlaylist(MusicPlaylistContent),
    /// `/music` (SSR-only)
    Music(MusicHubContent),
    /// `/people`
    People(PeopleContent),
    /// `/notifications`
    Notifications(NotificationsContent),
    /// `/messages` (SSR-only)
    Messages(MessagesContent),
    /// `/rules`
    Rules(RulesContent),
    /// `/download` (SSR-only)
    Download(DownloadContent),
    /// `/login`
    Login(LoginContent),
    /// Localized error page.
    Error(ErrorContent),
}

/// Fully localized page ready for a renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageContent {
    /// Stable route key (`feed:1`, `profile:alice`, `rules`, ...).
    pub route_key: String,
    /// Locale used for `lang`/`Content-Language`.
    pub locale: Locale,
    /// Document direction.
    pub dir: Direction,
    /// Active navigation entry.
    pub active: Active,
    /// Shared chrome labels.
    pub chrome: Chrome,
    /// Document title.
    pub title: String,
    /// Meta description.
    pub description: String,
    /// Canonical URL; absent on error pages.
    pub canonical: Option<String>,
    /// Robots directive.
    pub robots: Robots,
    /// Token theme carried through hydration.
    pub theme: Theme,
    /// Signed-in chrome state; `None` renders the sign-in link.
    pub account: Option<AccountChrome>,
    /// Page body.
    pub body: Body,
}

/// Content resolution failure.
#[derive(Debug, Error)]
pub enum ContentError {
    /// Catalog lookup/rendering failed.
    #[error(transparent)]
    I18n(#[from] I18nError),
    /// A profile route names a username outside the pilot fixture.
    #[error("unknown profile {0:?}")]
    UnknownProfile(String),
    /// A login request reached the view without render-only form state.
    #[error("login route requires form state")]
    MissingLoginForm,
    /// A settings request reached the view without render-only form state.
    #[error("settings route requires form state")]
    MissingSettingsForm,
    /// A composer request reached the view without render-only form state.
    #[error("compose route requires form state")]
    MissingComposeForm,
    /// A community request reached the view without the upstream profile.
    #[error("community route requires profile state")]
    MissingCommunityProfile,
    /// A community settings request reached the view without the upstream
    /// profile.
    #[error("community settings route requires profile state")]
    MissingCommunitySettings,
    /// A music genre request reached the view without the upstream page.
    #[error("music genre route requires page state")]
    MissingMusicGenre,
    /// A music hub request reached the view without the upstream catalog.
    #[error("music hub route requires catalog state")]
    MissingMusicHub,
    /// An artist request reached the view without the upstream artist page.
    #[error("music artist route requires artist state")]
    MissingMusicArtist,
    /// A playlist request reached the view without the upstream playlist.
    #[error("music playlist route requires playlist state")]
    MissingMusicPlaylist,
}

/// Resolves a request into localized content.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing or a profile route
/// names an unknown username.
pub fn resolve(data: &PageData) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let site_name = chrome.site_name.clone();
    let account = account_chrome(data);

    match &data.route {
        Route::Feed { page } => {
            let page = (*page).max(1);
            let total = pilot::total_pages();
            let heading = t(locale, "feed.title")?;
            let title = if page == 1 {
                format!("{heading} – {site_name}")
            } else {
                format!(
                    "{} – {site_name}",
                    i18n::message(locale, "feed.page_title", &[("page", &page.to_string())])?
                )
            };
            let description = t(locale, "feed.description")?;
            let base = data.origin.trim_end_matches('/');
            let canonical = if page == 1 {
                format!("{base}/feed")
            } else {
                format!("{base}/feed?page={page}")
            };
            let robots = if page == 1 {
                Robots::IndexFollow
            } else {
                Robots::NoIndexFollow
            };
            let posts: Vec<PostCard> = pilot::page(page)
                .iter()
                .map(|post| {
                    Ok(PostCard {
                        title: post.title.to_string(),
                        author: post.author.to_string(),
                        by: i18n::message(locale, "feed.by", &[("name", post.author_name)])?,
                        excerpt: post.excerpt.to_string(),
                    })
                })
                .collect::<Result<_, I18nError>>()?;
            let empty = if posts.is_empty() {
                Some(t(locale, "feed.empty")?)
            } else {
                None
            };
            let pagination = if total <= 1 {
                None
            } else {
                let previous = if page > 1 {
                    Some(NavLink {
                        href: format!("/feed?page={}", page - 1),
                        label: t(locale, "feed.previous")?,
                    })
                } else {
                    None
                };
                let next = if page < total {
                    Some(NavLink {
                        href: format!("/feed?page={}", page + 1),
                        label: t(locale, "feed.next")?,
                    })
                } else {
                    None
                };
                Some(Pagination {
                    aria_label: t(locale, "feed.pagination")?,
                    previous,
                    next,
                    status: i18n::message(
                        locale,
                        "feed.page",
                        &[("page", &page.to_string()), ("total", &total.to_string())],
                    )?,
                })
            };

            let compose = if account.is_some() {
                Some(NavLink {
                    href: COMPOSE_HREF.to_string(),
                    label: t(locale, "feed.compose")?,
                })
            } else {
                None
            };

            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Feed,
                chrome,
                title,
                description: description.clone(),
                canonical: Some(canonical),
                robots,
                theme: data.theme,
                account,
                body: Body::Feed(FeedContent {
                    heading,
                    intro: description,
                    posts_label: t(locale, "feed.posts")?,
                    empty,
                    posts,
                    pagination,
                    compose,
                }),
            })
        }
        Route::Profile { username } => {
            let profile = pilot::profile(username)
                .ok_or_else(|| ContentError::UnknownProfile(username.clone()))?;
            let posts = profile_posts(username);
            let empty = if posts.is_empty() {
                Some(t(locale, "profile.empty")?)
            } else {
                None
            };
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Profile,
                chrome,
                title: i18n::message(locale, "profile.title", &[("name", profile.name)])?,
                description: i18n::message(
                    locale,
                    "profile.description",
                    &[("name", profile.name)],
                )?,
                canonical: Some(format!(
                    "{}/profile/{}",
                    data.origin.trim_end_matches('/'),
                    profile.username
                )),
                robots: Robots::IndexFollow,
                theme: data.theme,
                account,
                body: Body::Profile(ProfileContent {
                    name: profile.name.to_string(),
                    handle: format!("@{}", profile.username),
                    bio: profile.bio.to_string(),
                    posts_label: t(locale, "profile.posts")?,
                    empty,
                    posts,
                    back_label: t(locale, "profile.back")?,
                }),
            })
        }
        Route::ProfileOwn => {
            // The viewer/profile contract (`/api/auth/me`) is not closed yet, so
            // the signed-in page renders the recorded pilot viewer fixture.
            let viewer = pilot::viewer();
            let posts = profile_posts(viewer.username);
            let empty = if posts.is_empty() {
                Some(t(locale, "profile.empty")?)
            } else {
                None
            };
            let own_heading = t(locale, "profile.own_title")?;
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::ProfileOwn,
                chrome,
                title: format!("{own_heading} – {site_name}"),
                description: t(locale, "profile.own_description")?,
                // A per-account page is not indexable and carries no canonical
                // URL that could leak into shared metadata.
                canonical: None,
                robots: Robots::NoIndexNoFollow,
                theme: data.theme,
                account,
                body: Body::ProfileOwn(ProfileOwnContent {
                    name: viewer.name.to_string(),
                    handle: format!("@{}", viewer.username),
                    bio: viewer.bio.to_string(),
                    posts_label: t(locale, "profile.own_posts")?,
                    empty,
                    posts,
                    public_label: t(locale, "profile.own_public")?,
                    public_href: format!("/profile/{}", viewer.username),
                    people_label: t(locale, "nav.people")?,
                    back_label: t(locale, "profile.back")?,
                }),
            })
        }
        #[cfg(feature = "leptos-ssr")]
        Route::Settings => {
            let render = data
                .settings
                .clone()
                .ok_or(ContentError::MissingSettingsForm)?;
            let heading = t(locale, "settings.title")?;
            let error = render
                .error
                .map(|kind| t(locale, kind.message_key()))
                .transpose()?;
            let notice = render
                .notice
                .map(|kind| t(locale, kind.message_key()))
                .transpose()?;
            let setup = SettingsForm {
                legend: t(locale, "settings.setup_legend")?,
                form_id: render.setup.form_id.clone(),
                form_token: render.setup.form_token.clone(),
                fields: vec![password_field(locale, "settings.setup_password")?],
                submit_label: t(locale, "settings.setup_submit")?,
            };
            let disable = SettingsForm {
                legend: t(locale, "settings.disable_legend")?,
                form_id: render.disable.form_id.clone(),
                form_token: render.disable.form_token.clone(),
                fields: vec![
                    password_field(locale, "settings.disable_password")?,
                    code_field(locale, "settings.code")?,
                ],
                submit_label: t(locale, "settings.disable_submit")?,
            };
            let enrollment = match &render.enrollment {
                Some(enrollment) => {
                    let enable = render
                        .enable
                        .clone()
                        .ok_or(ContentError::MissingSettingsForm)?;
                    Some(EnrollmentContent {
                        intro: t(locale, "settings.enrollment_intro")?,
                        secret_label: t(locale, "settings.secret")?,
                        secret: enrollment.secret.clone(),
                        uri_label: t(locale, "settings.uri")?,
                        uri: enrollment.otpauth_uri.clone(),
                        enable: SettingsForm {
                            legend: t(locale, "settings.enable_legend")?,
                            form_id: enable.form_id.clone(),
                            form_token: enable.form_token.clone(),
                            fields: vec![code_field(locale, "settings.code")?],
                            submit_label: t(locale, "settings.enable_submit")?,
                        },
                    })
                }
                None => None,
            };
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Settings,
                chrome,
                title: format!("{heading} – {site_name}"),
                description: t(locale, "settings.description")?,
                // Per-account page: never indexed and no canonical URL.
                canonical: None,
                robots: Robots::NoIndexNoFollow,
                theme: data.theme,
                account,
                body: Body::Settings(Box::new(SettingsContent {
                    heading,
                    intro: t(locale, "settings.intro")?,
                    security_heading: t(locale, "settings.security")?,
                    security_intro: t(locale, "settings.security_intro")?,
                    error,
                    notice,
                    action: render.action.clone(),
                    csrf_token: render.csrf_token.clone(),
                    setup,
                    enrollment,
                    disable,
                    back_label: t(locale, "settings.back")?,
                })),
            })
        }
        // `/settings` is SSR-only and never appears in a hydration payload; the
        // hydrate build refuses it instead of linking the settings resolver.
        #[cfg(not(feature = "leptos-ssr"))]
        Route::Settings => Err(ContentError::MissingSettingsForm),
        #[cfg(feature = "leptos-ssr")]
        Route::Compose => {
            let render = data
                .compose
                .clone()
                .ok_or(ContentError::MissingComposeForm)?;
            let heading = t(locale, "compose.heading")?;
            let error = render
                .error
                .map(|kind| t(locale, kind.message_key()))
                .transpose()?;
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Feed,
                chrome,
                title: format!("{heading} – {site_name}"),
                description: t(locale, "compose.description")?,
                // Per-account SSR-only page: never indexed, no canonical URL.
                canonical: None,
                robots: Robots::NoIndexNoFollow,
                theme: data.theme,
                account,
                body: Body::Compose(ComposeContent {
                    surface: render.surface,
                    heading,
                    intro: t(locale, "compose.intro")?,
                    label: t(locale, "compose.label")?,
                    hint: i18n::message(
                        locale,
                        "compose.hint",
                        &[("max", &COMPOSE_MAX_CHARS.to_string())],
                    )?,
                    submit_label: t(locale, "compose.submit")?,
                    cancel_label: t(locale, "compose.cancel")?,
                    max_length: COMPOSE_MAX_CHARS,
                    value: render.value.clone(),
                    error,
                    action: render.action.clone(),
                    form_id: render.form_id.clone(),
                    form_token: render.form_token.clone(),
                    csrf_token: render.csrf_token.clone(),
                }),
            })
        }
        #[cfg(not(feature = "leptos-ssr"))]
        Route::Compose => Err(ContentError::MissingComposeForm),
        Route::People { query } => {
            let base = data.origin.trim_end_matches('/');
            let people: Vec<PersonCard> = pilot::search_profiles(query.as_deref())
                .into_iter()
                .map(|person| {
                    Ok(PersonCard {
                        name: person.name.to_string(),
                        handle: format!("@{}", person.username),
                        bio: person.bio.to_string(),
                        href: format!("/profile/{}", person.username),
                        open_label: i18n::message(
                            locale,
                            "people.view_profile",
                            &[("name", person.name)],
                        )?,
                    })
                })
                .collect::<Result<_, I18nError>>()?;
            let heading = t(locale, "people.heading")?;
            let empty = if people.is_empty() {
                Some(t(locale, "people.empty")?)
            } else {
                None
            };
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::People,
                chrome,
                title: format!("{} – {site_name}", t(locale, "people.title")?),
                description: t(locale, "people.description")?,
                // Search variants are not indexed; they canonicalize to the
                // unfiltered list instead of exposing the query in a URL that
                // crawlers would otherwise treat as a separate page.
                canonical: Some(format!("{base}/people")),
                robots: if query.is_some() {
                    Robots::NoIndexFollow
                } else {
                    Robots::IndexFollow
                },
                theme: data.theme,
                account,
                body: Body::People(PeopleContent {
                    heading,
                    intro: t(locale, "people.intro")?,
                    search_label: t(locale, "people.search")?,
                    search_hint: t(locale, "people.search_hint")?,
                    submit_label: t(locale, "people.submit")?,
                    clear_label: t(locale, "people.clear")?,
                    query: query.clone(),
                    found: i18n::message(
                        locale,
                        "people.found",
                        &[("count", &people.len().to_string())],
                    )?,
                    results_label: t(locale, "people.results")?,
                    empty,
                    people,
                }),
            })
        }
        Route::Notifications => {
            let inbox = data.notifications.clone().unwrap_or_default();
            let items = inbox
                .items
                .iter()
                .map(|row| NotificationCard {
                    uuid: row.uuid.clone(),
                    text: row.text.clone(),
                    unread: !row.is_read,
                })
                .collect::<Vec<_>>();
            let heading = t(locale, "notifications.heading")?;
            let unread_template = i18n::template(locale, "notifications.unread")?;
            let unread_label = i18n::message(
                locale,
                "notifications.unread",
                &[("count", &inbox.unread.to_string())],
            )?;
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Notifications,
                chrome,
                title: format!("{heading} – {site_name}"),
                description: t(locale, "notifications.description")?,
                // A per-account page is not indexable and carries no canonical
                // URL that could leak into shared metadata.
                canonical: None,
                robots: Robots::NoIndexNoFollow,
                theme: data.theme,
                account,
                body: Body::Notifications(NotificationsContent {
                    heading,
                    intro: t(locale, "notifications.intro")?,
                    list_label: t(locale, "notifications.list")?,
                    empty_label: t(locale, "notifications.empty")?,
                    unread_count: inbox.unread,
                    unread_label,
                    unread_template,
                    refresh_error: t(locale, "notifications.refresh_error")?,
                    items,
                }),
            })
        }
        Route::Messages => Ok(messages_page(data, chrome, account)),
        Route::Download => {
            let latest = DownloadRelease {
                version: DOWNLOAD_LATEST.0.to_string(),
                meta: format!(
                    "Версия {} · {} · {}",
                    DOWNLOAD_LATEST.0, DOWNLOAD_LATEST.1, DOWNLOAD_LATEST.2
                ),
                apk_url: DOWNLOAD_LATEST.3.to_string(),
            };
            let older = DOWNLOAD_OLDER
                .iter()
                .map(|(version, published, size, apk_url)| DownloadRelease {
                    version: (*version).to_string(),
                    meta: format!("{published} · {size}"),
                    apk_url: (*apk_url).to_string(),
                })
                .collect();
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::None,
                chrome,
                title: format!("{} – {site_name}", "Скачать"),
                description: "Скачать Flora Social для Android – официальный APK с канала Flora."
                    .to_string(),
                canonical: Some(format!("{}/download", data.origin.trim_end_matches('/'))),
                robots: Robots::IndexFollow,
                theme: data.theme,
                account,
                body: Body::Download(DownloadContent {
                    heading: "Скачать Flora Social".to_string(),
                    intro: "Официальный релиз от Flora.".to_string(),
                    primary_label: "Скачать для Android".to_string(),
                    latest,
                    older_heading: "Другие версии".to_string(),
                    download_label: "Скачать".to_string(),
                    older,
                }),
            })
        }
        Route::Communities => communities_page(data, chrome, account, Vec::new()),
        // The community page is read from the upstream per session; the shell
        // route builds it through [`resolve_community`] instead.
        Route::Community { .. } => Err(ContentError::MissingCommunityProfile),
        // The community settings page is read from the upstream per session;
        // the shell route builds it through [`resolve_community_settings`].
        Route::CommunitySettings { .. } => Err(ContentError::MissingCommunitySettings),
        // The genre page is read from the upstream per session; the shell
        // routes build it through [`resolve_music_genre`] instead.
        Route::MusicGenre { .. } | Route::MusicSubgenre { .. } => {
            Err(ContentError::MissingMusicGenre)
        }
        // The artist page is read from the upstream per session; the shell
        // route builds it through [`resolve_music_artist`] instead.
        Route::MusicArtist { .. } => Err(ContentError::MissingMusicArtist),
        // The playlist is read from the upstream per session; the shell route
        // builds it through [`resolve_music_playlist`] instead.
        Route::MusicPlaylist { .. } => Err(ContentError::MissingMusicPlaylist),
        // The hub catalog is read from the upstream per session; the shell
        // route builds it through [`resolve_music_hub`] instead.
        Route::Music => Err(ContentError::MissingMusicHub),
        Route::CommunitiesOwn => {
            let heading = "Ваши сообщества".to_string();
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::None,
                chrome,
                title: format!("{heading} – {site_name}"),
                description: "Ваши сообщества во Flora.".to_string(),
                // The source page is a protected redirect/empty state; this
                // surface renders no user data and is not indexable.
                canonical: None,
                robots: Robots::NoIndexNoFollow,
                theme: data.theme,
                account,
                body: Body::CommunitiesOwn(CommunitiesOwnContent {
                    heading,
                    empty: "Сообщество не найдено.".to_string(),
                    link_label: "К списку".to_string(),
                    link_href: "/communities".to_string(),
                }),
            })
        }
        Route::Rules => {
            let rules = (1..=5)
                .map(|index| t(locale, &format!("rules.rule.{index}")))
                .collect::<Result<Vec<_>, I18nError>>()?;
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Rules,
                chrome,
                title: format!("{} – {site_name}", t(locale, "rules.title")?),
                description: t(locale, "rules.description")?,
                canonical: Some(format!("{}/rules", data.origin.trim_end_matches('/'))),
                robots: Robots::IndexFollow,
                theme: data.theme,
                account,
                body: Body::Rules(RulesContent {
                    heading: t(locale, "rules.heading")?,
                    intro: t(locale, "rules.intro")?,
                    rules,
                }),
            })
        }
        Route::Login => {
            let form = data.login.clone().ok_or(ContentError::MissingLoginForm)?;
            let heading = t(locale, "login.heading")?;
            let error = form
                .error
                .map(|kind| t(locale, kind.message_key()))
                .transpose()?;
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::None,
                chrome,
                title: format!("{heading} – {site_name}"),
                description: t(locale, "login.description")?,
                canonical: None,
                robots: Robots::NoIndexNoFollow,
                theme: data.theme,
                account,
                body: Body::Login(LoginContent {
                    form_label: heading.clone(),
                    heading,
                    intro: t(locale, "login.intro")?,
                    identifier_label: t(locale, "login.identifier")?,
                    identifier_hint: t(locale, "login.identifier_hint")?,
                    password_label: t(locale, "login.password")?,
                    two_factor_label: t(locale, "login.two_factor")?,
                    two_factor_hint: t(locale, "login.two_factor_hint")?,
                    submit_label: t(locale, "login.submit")?,
                    error,
                    action: form.action,
                    form_id: form.form_id,
                    form_token: form.form_token,
                    csrf_token: form.csrf_token,
                    two_factor: form.two_factor,
                }),
            })
        }
        Route::Error { kind } => {
            let heading = t(locale, error_heading(*kind))?;
            let body = match kind {
                ErrorKind::InvalidPage => Some(t(locale, "error.invalid_page_text")?),
                ErrorKind::InvalidQuery => Some(t(locale, "error.invalid_query_text")?),
                ErrorKind::NotificationsUnavailable => {
                    Some(t(locale, "error.notifications_unavailable_text")?)
                }
                ErrorKind::CommunitiesUnavailable => {
                    Some(t(locale, "error.communities_unavailable_text")?)
                }
                ErrorKind::MusicUnavailable => Some(t(locale, "error.music_unavailable_text")?),
                ErrorKind::NotFound | ErrorKind::ProfileNotFound => None,
            };
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: match kind {
                    ErrorKind::InvalidQuery => Active::People,
                    ErrorKind::NotificationsUnavailable => Active::Notifications,
                    ErrorKind::CommunitiesUnavailable | ErrorKind::MusicUnavailable => Active::None,
                    ErrorKind::NotFound | ErrorKind::ProfileNotFound | ErrorKind::InvalidPage => {
                        Active::Feed
                    }
                },
                chrome,
                title: format!("{heading} – {site_name}"),
                description: heading.clone(),
                canonical: None,
                robots: Robots::NoIndexNoFollow,
                theme: data.theme,
                account,
                body: Body::Error(ErrorContent {
                    heading,
                    body,
                    back_label: t(locale, "error.back")?,
                }),
            })
        }
    }
}

/// Shared chrome labels resolved from the catalog.
fn chrome(locale: Locale) -> Result<Chrome, I18nError> {
    Ok(Chrome {
        site_name: t(locale, "site.name")?,
        skip_label: t(locale, "a11y.skip")?,
        nav_aria: t(locale, "nav.primary")?,
        feed_label: t(locale, "nav.feed")?,
        people_label: t(locale, "nav.people")?,
        profile_label: t(locale, "nav.profile")?,
        notifications_label: t(locale, "nav.notifications")?,
        rules_label: t(locale, "nav.rules")?,
        sign_in_label: t(locale, "account.sign_in")?,
        logout_label: t(locale, "account.sign_out")?,
    })
}

fn account_chrome(data: &PageData) -> Option<AccountChrome> {
    data.account.as_ref().map(|state| AccountChrome {
        csrf_token: state.csrf_token.clone(),
    })
}

/// Resolves `/messages`, the read-only conversation list shell.
///
/// The page reads no upstream and has no missing-state precondition: the
/// inert controls and the empty sentence are fixed, so the only failure left
/// is the shared catalog lookup. The source page is Russian-only and the shell
/// route pins that locale, like `/communities`.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_messages(data: &PageData) -> Result<PageContent, ContentError> {
    Ok(messages_page(
        data,
        chrome(data.locale)?,
        account_chrome(data),
    ))
}

fn messages_page(data: &PageData, chrome: Chrome, account: Option<AccountChrome>) -> PageContent {
    let locale = data.locale;
    let heading = "Сообщения".to_string();
    let title = format!("{heading}{FLORA_TITLE_SEPARATOR}{}", chrome.site_name);
    PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::None,
        chrome,
        title,
        description: "Сообщения во Flora.".to_string(),
        // A per-account page is not indexable and carries no canonical URL.
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account,
        body: Body::Messages(MessagesContent),
    }
}

/// Resolves `/communities` with the cards read from the recommendation upstream.
///
/// The cards are per-user upstream data and must not enter the hydration
/// payload; the shell route calls this instead of [`resolve`], whose bare
/// [`Route::Communities`] arm renders the empty state.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_communities(
    data: &PageData,
    items: Vec<CommunityCard>,
) -> Result<PageContent, ContentError> {
    communities_page(data, chrome(data.locale)?, account_chrome(data), items)
}

/// Resolves `/communities/{slug}` with the profile read from the upstream.
///
/// The profile is per-user upstream data and must not enter the hydration
/// payload; the shell route calls this instead of [`resolve`], whose bare
/// [`Route::Community`] arm rejects the route.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_community(
    data: &PageData,
    profile: CommunityProfileCard,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let heading = profile.name;
    let title = format!("{heading} – {}", chrome.site_name);
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::None,
        chrome,
        title,
        description: format!("Сообщество {heading} во Flora."),
        // A per-account page is not indexable and carries no canonical URL.
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account: account_chrome(data),
        body: Body::Community(CommunityContent {
            heading,
            members: member_count_label(profile.member_count),
            private_note: profile
                .is_private
                .then(|| "Приватное сообщество".to_string()),
            back_label: "К списку".to_string(),
            back_href: "/communities".to_string(),
        }),
    })
}

/// Resolves `/communities/{slug}/settings` with the profile read from the
/// upstream.
///
/// The profile is per-user upstream data and must not enter the hydration
/// payload; the shell route calls this instead of [`resolve`], whose bare
/// [`Route::CommunitySettings`] arm rejects the route. The source page is
/// Russian-only, so the document title keeps the shared separator and the
/// labels live in the view.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_community_settings(
    data: &PageData,
    community: CommunitySettingsCard,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let title = format!(
        "{}{FLORA_TITLE_SEPARATOR}{}",
        community.name, chrome.site_name
    );
    let description = format!("Настройки сообщества {} во Flora.", community.name);
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::None,
        chrome,
        title,
        description,
        // An owner-only page is not indexable and carries no canonical URL.
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account: account_chrome(data),
        body: Body::CommunitySettings(CommunitySettingsContent { community }),
    })
}

/// Resolves `/music/genre/{genreId}` and `/music/genre/{genreId}/{subgenreId}`
/// with the genre page read from the upstream.
///
/// The page is per-user upstream data and must not enter the hydration payload;
/// the shell routes call this instead of [`resolve`], whose bare genre arms
/// reject the route. Durations and cover initials are derived here so the shell
/// maps the closed DTO into one card model and the view stays formatting-free.
/// `active_subgenre_id` selects the active chip: `None` marks «Всё», `Some(id)`
/// marks the subgenre with that id.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_music_genre(
    data: &PageData,
    genre: MusicGenreCard,
    active_subgenre_id: Option<&str>,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let surface = match data.route {
        Route::MusicSubgenre { .. } => MusicGenreSurface::Subgenre,
        _ => MusicGenreSurface::Genre,
    };
    let heading = genre.title;
    let title = format!("{heading} – {}", chrome.site_name);
    let description = format!("Жанр {heading} во Flora.");
    let mut chips = Vec::with_capacity(genre.subgenres.len() + 1);
    chips.push(MusicChip {
        title: "Всё".to_string(),
        active: active_subgenre_id.is_none(),
    });
    chips.extend(genre.subgenres.into_iter().map(|subgenre| MusicChip {
        active: active_subgenre_id == Some(subgenre.id.as_str()),
        title: subgenre.title,
    }));
    let collections = genre
        .collections
        .into_iter()
        .map(|collection| MusicCollectionContent {
            title: collection.title,
            tracks: collection
                .tracks
                .into_iter()
                .map(music_track_card)
                .collect(),
        })
        .collect();
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::None,
        chrome,
        title,
        description,
        // A per-account page is not indexable and carries no canonical URL.
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account: account_chrome(data),
        body: Body::MusicGenre(MusicGenreContent {
            surface,
            kicker: "Жанр".to_string(),
            heading,
            chips,
            collections,
            empty: "Здесь появятся треки жанра.".to_string(),
        }),
    })
}

/// Resolves `/music/artist/{artistUuid}` with the artist read from the
/// upstream.
///
/// The artist and the first track page are per-user upstream data and must not
/// enter the hydration payload; the shell route calls this instead of
/// [`resolve`], whose bare artist arm rejects the route. The source page is
/// Russian-only, so the labels are the page's own strings.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_music_artist(
    data: &PageData,
    artist: MusicArtistCard,
    tracks: Vec<MusicTrackSourceCard>,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let heading = artist.display_name.clone();
    let title = format!("{heading}{FLORA_TITLE_SEPARATOR}{}", chrome.site_name);
    let description = format!("Артист {heading} во Flora.");
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::None,
        chrome,
        title,
        description,
        // A per-account page is not indexable and carries no canonical URL.
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account: account_chrome(data),
        body: Body::MusicArtist(MusicArtistContent { artist, tracks }),
    })
}

/// Resolves `/music/playlist/{playlistId}` with the playlist read from the
/// upstream.
///
/// The playlist is per-user upstream data and must not enter the hydration
/// payload; the shell route calls this instead of [`resolve`], whose bare
/// playlist arm rejects the route. The source page is Russian-only, so the
/// labels are the page's own strings.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_music_playlist(
    data: &PageData,
    playlist: MusicPlaylistCard,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let heading = playlist.title.clone();
    let title = format!("{heading}{FLORA_TITLE_SEPARATOR}{}", chrome.site_name);
    let description = format!("Плейлист {heading} во Flora.");
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::None,
        chrome,
        title,
        description,
        // A per-account page is not indexable and carries no canonical URL.
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account: account_chrome(data),
        body: Body::MusicPlaylist(MusicPlaylistContent { playlist }),
    })
}

/// Resolves `/music` with the genre catalog read from the upstream.
///
/// The catalog is per-user upstream data and must not enter the hydration
/// payload; the shell route calls this instead of [`resolve`], whose bare
/// [`Route::Music`] arm rejects the route. The source page is Russian-only, so
/// the labels are the page's own strings, like the genre pages.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_music_hub(data: &PageData, hub: MusicHubCard) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let heading = "Музыка".to_string();
    let tab = |label: &str, active: bool| MusicTab {
        label: label.to_string(),
        active,
    };
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::None,
        title: format!("{heading} – {}", chrome.site_name),
        description: "Музыка во Flora.".to_string(),
        // A per-account page is not indexable and carries no canonical URL.
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account: account_chrome(data),
        chrome,
        body: Body::Music(MusicHubContent {
            heading,
            search_placeholder: "Поиск по музыке".to_string(),
            tabs: vec![tab("Рекомендации", true), tab("Моя музыка", false)],
            genres_heading: "Жанры".to_string(),
            genres: hub
                .genres
                .into_iter()
                .map(|genre| MusicGenreLink {
                    href: format!("/music/genre/{}", genre.id),
                    id: genre.id,
                    title: genre.title,
                })
                .collect(),
        }),
    })
}

/// Maps one upstream track to its formatted card.
fn music_track_card(track: MusicTrackSourceCard) -> MusicTrackCard {
    let initial = track_initial(&track.title);
    MusicTrackCard {
        title: track.title,
        artist: track.artist,
        duration: track_duration_label(track.duration_ms),
        initial,
    }
}

/// Artist track counter as the source `formatArtistTrackCount` renders it:
/// `1 трек`, `2–4 трека`, `5+ треков` (with the 11–14 exception).
#[must_use]
pub fn music_track_count_label(count: u32) -> String {
    let mod10 = count % 10;
    let mod100 = count % 100;
    let suffix = if mod10 == 1 && mod100 != 11 {
        "трек"
    } else if (2..=4).contains(&mod10) && !(10..20).contains(&mod100) {
        "трека"
    } else {
        "треков"
    };
    format!("{count} {suffix}")
}

/// Track duration as the source `formatTrackDuration` renders it (`m:ss`).
///
/// The source rounds milliseconds to whole seconds before splitting them, so a
/// 225 000 ms track renders as `3:45`.
#[must_use]
pub fn track_duration_label(duration_ms: u32) -> String {
    let seconds = (u64::from(duration_ms) + 500) / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// First character of a track title, uppercased; empty when the title is empty.
#[must_use]
pub fn track_initial(title: &str) -> String {
    title
        .chars()
        .next()
        .map(|first| first.to_uppercase().collect())
        .unwrap_or_default()
}

fn communities_page(
    data: &PageData,
    chrome: Chrome,
    account: Option<AccountChrome>,
    items: Vec<CommunityCard>,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let heading = "Сообщества".to_string();
    let title = format!("{heading} – {}", chrome.site_name);
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::None,
        chrome,
        title,
        description: "Рекомендованные сообщества Flora.".to_string(),
        // A per-account page is not indexable and carries no canonical URL.
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account,
        body: Body::Communities(CommunitiesContent {
            heading,
            list_label: "Рекомендации".to_string(),
            empty: "Пока нет рекомендаций. Загляните позже или создайте своё во вкладке «Ваши сообщества»."
                .to_string(),
            own_label: "Ваши сообщества".to_string(),
            own_href: "/communities/own".to_string(),
            items,
        }),
    })
}

/// Russian member counter with the source `toLocaleString("ru-RU")` grouping.
#[must_use]
pub fn member_count_label(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('\u{a0}');
        }
        grouped.push(digit);
    }
    format!("{grouped} участников")
}

/// Profile posts of one author as view cards (empty when the author has none).
fn profile_posts(username: &str) -> Vec<ProfilePost> {
    pilot::posts_by(username)
        .iter()
        .map(|post| ProfilePost {
            title: post.title.to_string(),
            excerpt: post.excerpt.to_string(),
        })
        .collect()
}

#[cfg(feature = "leptos-ssr")]
fn password_field(locale: Locale, label_key: &str) -> Result<SettingsField, I18nError> {
    Ok(SettingsField {
        name: "password".to_string(),
        label: t(locale, label_key)?,
        kind: SettingsFieldKind::Password,
        hint: None,
        autocomplete: Some("current-password".to_string()),
    })
}

#[cfg(feature = "leptos-ssr")]
fn code_field(locale: Locale, label_key: &str) -> Result<SettingsField, I18nError> {
    Ok(SettingsField {
        name: "code".to_string(),
        label: t(locale, label_key)?,
        kind: SettingsFieldKind::Text,
        hint: Some(t(locale, "settings.code_hint")?),
        autocomplete: Some("one-time-code".to_string()),
    })
}

fn error_heading(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NotFound => "error.heading",
        ErrorKind::ProfileNotFound => "profile.not_found",
        ErrorKind::InvalidPage => "error.invalid_page",
        ErrorKind::InvalidQuery => "error.invalid_query",
        ErrorKind::NotificationsUnavailable => "error.notifications_unavailable",
        ErrorKind::CommunitiesUnavailable => "error.communities_unavailable",
        ErrorKind::MusicUnavailable => "error.music_unavailable",
    }
}

fn t(locale: Locale, key: &str) -> Result<String, I18nError> {
    i18n::message(locale, key, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(route: Route) -> PageData {
        PageData {
            route,
            locale: Locale::En,
            origin: "https://social.flora-s.net/".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        }
    }

    #[test]
    fn feed_resolves_titles_canonical_and_pagination() {
        let first = resolve(&data(Route::Feed { page: 1 })).expect("feed 1");
        assert_eq!(first.title, "Feed – Flora");
        assert_eq!(
            first.canonical.as_deref(),
            Some("https://social.flora-s.net/feed")
        );
        assert_eq!(first.route_key, "feed:1");
        let Body::Feed(feed) = &first.body else {
            panic!("feed body");
        };
        assert_eq!(feed.posts.len(), pilot::PAGE_SIZE);
        assert_eq!(
            feed.pagination
                .as_ref()
                .and_then(|p| p.next.as_ref())
                .map(|n| n.href.as_str()),
            Some("/feed?page=2")
        );

        let second = resolve(&data(Route::Feed { page: 2 })).expect("feed 2");
        assert_eq!(second.title, "Feed – page 2 – Flora");
        assert_eq!(second.robots, Robots::NoIndexFollow);
        assert_eq!(
            second.canonical.as_deref(),
            Some("https://social.flora-s.net/feed?page=2")
        );
        assert_eq!(second.route_key, "feed:2");
    }

    #[test]
    fn profile_and_rules_localize_into_rtl() {
        let mut request = data(Route::Profile {
            username: "alice".to_string(),
        });
        request.locale = Locale::Ar;
        let profile = resolve(&request).expect("profile");
        assert_eq!(profile.dir, Direction::Rtl);
        assert_eq!(profile.locale, Locale::Ar);
        assert!(profile.title.contains("Alice"));
        let Body::Profile(body) = &profile.body else {
            panic!("profile body");
        };
        assert_eq!(body.handle, "@alice");
        assert_eq!(body.posts.len(), 3);

        let rules = resolve(&PageData {
            route: Route::Rules,
            locale: Locale::Ru,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        })
        .expect("rules");
        let Body::Rules(body) = &rules.body else {
            panic!("rules body");
        };
        assert_eq!(body.rules.len(), 5);
        assert_eq!(rules.dir, Direction::Ltr);
    }

    #[test]
    fn active_nav_href_marks_only_primary_entries() {
        assert_eq!(Active::Feed.nav_href(), Some(FEED_HREF));
        assert_eq!(Active::People.nav_href(), Some(PEOPLE_HREF));
        assert_eq!(Active::ProfileOwn.nav_href(), Some(PROFILE_HREF));
        assert_eq!(Active::Notifications.nav_href(), Some(NOTIFICATIONS_HREF));
        assert_eq!(Active::Rules.nav_href(), Some(RULES_HREF));
        assert_eq!(Active::Profile.nav_href(), None);
        assert_eq!(
            resolve(&data(Route::Feed { page: 2 }))
                .expect("feed")
                .active
                .nav_href(),
            Some("/feed")
        );
        assert_eq!(
            resolve(&data(Route::Profile {
                username: "alice".to_string()
            }))
            .expect("profile")
            .active
            .nav_href(),
            None
        );
    }

    #[test]
    fn people_lists_filters_and_keeps_search_out_of_the_index() {
        let all = resolve(&data(Route::People { query: None })).expect("people");
        assert_eq!(all.title, "People – Flora");
        assert_eq!(all.active, Active::People);
        assert_eq!(all.robots, Robots::IndexFollow);
        assert_eq!(
            all.canonical.as_deref(),
            Some("https://social.flora-s.net/people")
        );
        let Body::People(body) = &all.body else {
            panic!("people body");
        };
        assert_eq!(body.people.len(), pilot::PROFILES.len());
        assert_eq!(body.query, None);
        assert!(body.empty.is_none());
        assert_eq!(body.found, "Found: 3");
        assert_eq!(body.people[0].href, "/profile/alice");

        let filtered = resolve(&data(Route::People {
            query: Some("typography".to_string()),
        }))
        .expect("people filter");
        assert_eq!(filtered.robots, Robots::NoIndexFollow);
        let Body::People(body) = &filtered.body else {
            panic!("people body");
        };
        assert_eq!(body.people.len(), 1);
        assert_eq!(body.people[0].handle, "@carol");
        assert_eq!(body.query.as_deref(), Some("typography"));

        let empty = resolve(&data(Route::People {
            query: Some("nobody".to_string()),
        }))
        .expect("people empty");
        let Body::People(body) = &empty.body else {
            panic!("people body");
        };
        assert!(body.people.is_empty());
        assert_eq!(body.found, "Found: 0");
        assert!(body.empty.is_some());
    }

    #[test]
    fn people_localizes_and_marks_the_nav_entry() {
        let mut request = data(Route::People { query: None });
        request.locale = Locale::Ar;
        let people = resolve(&request).expect("people ar");
        assert_eq!(people.dir, Direction::Rtl);
        let Body::People(body) = &people.body else {
            panic!("people body");
        };
        assert_eq!(body.heading, "الأشخاص");
        assert!(body.people[0].open_label.contains("Alice"));
        assert_eq!(people.active, Active::People);
    }

    #[test]
    fn the_own_profile_renders_the_viewer_without_indexing() {
        let mut request = data(Route::ProfileOwn);
        request.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        let own = resolve(&request).expect("own profile");
        assert_eq!(own.route_key, "profile-own");
        assert_eq!(own.active, Active::ProfileOwn);
        assert_eq!(own.active.nav_href(), Some(PROFILE_HREF));
        assert_eq!(own.robots, Robots::NoIndexNoFollow);
        assert_eq!(own.canonical, None);
        assert_eq!(own.title, "Your profile – Flora");
        assert!(own.account.is_some());
        let Body::ProfileOwn(body) = &own.body else {
            panic!("own profile body");
        };
        assert_eq!(body.name, "Alice");
        assert_eq!(body.handle, "@alice");
        assert_eq!(body.public_href, "/profile/alice");
        assert_eq!(body.posts_label, "Your posts");
        assert_eq!(body.posts.len(), 3);
        assert!(body.empty.is_none());

        let mut rtl = request;
        rtl.locale = Locale::Ar;
        let rtl = resolve(&rtl).expect("own profile ar");
        assert_eq!(rtl.dir, Direction::Rtl);
        let Body::ProfileOwn(body) = &rtl.body else {
            panic!("own profile ar body");
        };
        assert_eq!(body.handle, "@alice");
        assert!(!body.posts_label.is_empty());
    }

    #[test]
    fn notifications_render_authenticated_rows_without_indexing() {
        let mut request = data(Route::Notifications);
        request.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        request.notifications = Some(NotificationsRender {
            items: vec![
                NotificationRow {
                    uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                    text: "Alice liked your post".to_string(),
                    is_read: false,
                },
                NotificationRow {
                    uuid: "77777777-7777-4777-8777-777777777777".to_string(),
                    text: "Carol started following you".to_string(),
                    is_read: true,
                },
            ],
            unread: 1,
        });
        let notifications = resolve(&request).expect("notifications");
        assert_eq!(notifications.active, Active::Notifications);
        assert_eq!(
            notifications.active.nav_href(),
            Some("/notifications"),
            "the header must mark the notifications entry"
        );
        assert_eq!(notifications.robots, Robots::NoIndexNoFollow);
        assert_eq!(notifications.canonical, None);
        assert_eq!(notifications.route_key, "notifications");
        assert!(notifications.account.is_some());
        assert_eq!(notifications.chrome.notifications_label, "Notifications");
        let Body::Notifications(body) = &notifications.body else {
            panic!("notifications body");
        };
        assert_eq!(body.items.len(), 2);
        assert_eq!(body.items[0].text, "Alice liked your post");
        assert!(body.items[0].unread);
        assert!(!body.items[1].unread);
        assert_eq!(body.empty_label, "No notifications yet.");
        assert_eq!(body.unread_count, 1);
        assert_eq!(body.unread_label, "Unread: 1");
        assert_eq!(body.unread_template, "Unread: {count}");

        let mut rtl = request;
        rtl.locale = Locale::Ar;
        let rtl = resolve(&rtl).expect("notifications ar");
        assert_eq!(rtl.dir, Direction::Rtl);
        let Body::Notifications(body) = &rtl.body else {
            panic!("notifications ar body");
        };
        assert!(body.items[0].text.contains("Alice"));
        assert_eq!(body.list_label, "الإشعارات");
    }

    #[test]
    fn an_empty_inbox_has_no_rows_and_an_empty_sentence() {
        let request = data(Route::Notifications);
        let notifications = resolve(&request).expect("notifications");
        let Body::Notifications(body) = &notifications.body else {
            panic!("notifications body");
        };
        assert!(body.items.is_empty());
        assert_eq!(body.unread_count, 0);
        assert!(!body.empty_label.is_empty());
    }

    #[test]
    fn a_signed_in_request_carries_the_logout_chrome() {
        let mut request = data(Route::Rules);
        request.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        let content = resolve(&request).expect("rules");
        let account = content.account.expect("account chrome");
        assert_eq!(account.csrf_token, "csrf-value");
        assert_eq!(content.chrome.logout_label, "Log out");
        assert_eq!(content.chrome.sign_in_label, "Log in");

        let signed_out = resolve(&data(Route::Rules)).expect("rules");
        assert!(signed_out.account.is_none());
    }

    #[test]
    fn invalid_query_is_a_people_error() {
        let error = resolve(&data(Route::Error {
            kind: ErrorKind::InvalidQuery,
        }))
        .expect("error");
        assert_eq!(error.active, Active::People);
        let Body::Error(body) = &error.body else {
            panic!("error body");
        };
        assert!(body.body.is_some());
        assert_eq!(error.route_key, "error:invalid-query");
    }

    #[test]
    fn unknown_profile_and_error_pages_are_distinct() {
        assert!(matches!(
            resolve(&data(Route::Profile {
                username: "nobody".to_string()
            })),
            Err(ContentError::UnknownProfile(_))
        ));

        let error = resolve(&data(Route::Error {
            kind: ErrorKind::InvalidPage,
        }))
        .expect("error");
        assert_eq!(error.robots, Robots::NoIndexNoFollow);
        assert!(error.canonical.is_none());
        let Body::Error(body) = &error.body else {
            panic!("error body");
        };
        assert!(body.body.is_some());
    }

    fn login_data(locale: Locale, error: Option<LoginErrorKind>, two_factor: bool) -> PageData {
        let mut data = PageData::new(
            Route::Login,
            locale,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.login = Some(LoginRender {
            action: "/login".to_string(),
            form_id: if two_factor {
                "login-two-factor"
            } else {
                "login"
            }
            .to_string(),
            form_token: "f1.token".to_string(),
            csrf_token: "csrf".to_string(),
            error,
            two_factor,
        });
        data
    }

    #[test]
    fn login_resolves_security_fields_and_localized_errors() {
        let login = resolve(&login_data(Locale::En, None, false)).expect("login");
        assert_eq!(login.route_key, "login");
        assert_eq!(login.robots, Robots::NoIndexNoFollow);
        assert!(login.canonical.is_none());
        assert_eq!(login.active, Active::None);
        let Body::Login(body) = &login.body else {
            panic!("login body");
        };
        assert_eq!(body.action, "/login");
        assert_eq!(body.form_id, "login");
        assert_eq!(body.form_token, "f1.token");
        assert_eq!(body.csrf_token, "csrf");
        assert!(!body.two_factor);
        assert!(body.error.is_none());
        assert_eq!(body.form_label, "Log in");

        // The credential form is named by the localized heading, not a fixed
        // English string: ru/ar pages must expose their own accessible name.
        for (locale, label) in [
            (Locale::En, "Log in"),
            (Locale::Ru, "Вход"),
            (Locale::Ar, "تسجيل الدخول"),
        ] {
            let login = resolve(&login_data(locale, None, false)).expect("login");
            let Body::Login(body) = &login.body else {
                panic!("login body");
            };
            assert_eq!(body.form_label, label);
            assert_eq!(body.heading, label);
        }

        for (locale, expected) in [
            (Locale::En, "Wrong email"),
            (Locale::Ru, "Неверная почта"),
            (Locale::Ar, "غير صحيحة"),
        ] {
            let rejected = resolve(&login_data(
                locale,
                Some(LoginErrorKind::InvalidCredentials),
                false,
            ))
            .expect("rejected");
            let Body::Login(body) = &rejected.body else {
                panic!("login body");
            };
            assert!(
                body.error
                    .as_deref()
                    .is_some_and(|text| text.contains(expected))
            );
        }

        let challenge = resolve(&login_data(
            Locale::En,
            Some(LoginErrorKind::InvalidTwoFactor),
            true,
        ))
        .expect("challenge");
        let Body::Login(body) = &challenge.body else {
            panic!("login body");
        };
        assert!(body.two_factor);
        assert!(body.error.is_some());
    }

    #[cfg(feature = "leptos-ssr")]
    #[test]
    fn settings_resolve_security_forms_and_redact_secrets() {
        let mut request = data(Route::Settings);
        request.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        request.settings = Some(SettingsRender {
            action: SETTINGS_HREF.to_string(),
            csrf_token: "csrf-value".to_string(),
            error: Some(SettingsErrorKind::InvalidConfirmation),
            notice: None,
            enrollment: Some(EnrollmentRender {
                secret: "JBSWY3DPEHPK3PXP".to_string(),
                otpauth_uri: "otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP".to_string(),
            }),
            setup: SettingsFormRender {
                form_id: "settings-2fa-setup".to_string(),
                form_token: "setup.token".to_string(),
            },
            enable: Some(SettingsFormRender {
                form_id: "settings-2fa-enable".to_string(),
                form_token: "enable.token".to_string(),
            }),
            disable: SettingsFormRender {
                form_id: "settings-2fa-disable".to_string(),
                form_token: "disable.token".to_string(),
            },
        });
        let settings = resolve(&request).expect("settings");
        assert_eq!(settings.route_key, "settings");
        assert_eq!(settings.active, Active::Settings);
        assert_eq!(settings.active.nav_href(), None);
        assert_eq!(settings.robots, Robots::NoIndexNoFollow);
        assert_eq!(settings.canonical, None);
        assert_eq!(settings.title, "Settings – Flora");
        let Body::Settings(body) = &settings.body else {
            panic!("settings body");
        };
        assert_eq!(body.action, "/settings");
        assert_eq!(body.setup.form_id, "settings-2fa-setup");
        assert_eq!(body.setup.fields.len(), 1);
        assert_eq!(body.setup.fields[0].name, "password");
        assert_eq!(body.setup.fields[0].kind, SettingsFieldKind::Password);
        let enrollment = body.enrollment.as_ref().expect("enrolment");
        assert_eq!(enrollment.secret, "JBSWY3DPEHPK3PXP");
        assert!(enrollment.uri.starts_with("otpauth://"));
        assert_eq!(enrollment.enable.form_id, "settings-2fa-enable");
        assert_eq!(body.disable.fields.len(), 2);
        assert_eq!(body.disable.fields[1].name, "code");
        assert!(
            body.error
                .as_deref()
                .is_some_and(|text| text.contains("rejected"))
        );

        // Render-only state is excluded from Debug so a failing assertion never
        // prints the one-time secret or a single-use token.
        let debug = format!("{:?}", request.settings.as_ref().expect("render"));
        assert!(!debug.contains("JBSWY3DPEHPK3PXP"));
        assert!(!debug.contains("setup.token"));
        let debug = format!("{:?}", settings);
        assert!(!debug.contains("JBSWY3DPEHPK3PXP"));
        assert!(!debug.contains("setup.token"));

        let mut rtl = request;
        rtl.locale = Locale::Ar;
        let rtl = resolve(&rtl).expect("settings ar");
        assert_eq!(rtl.dir, Direction::Rtl);
        let Body::Settings(body) = &rtl.body else {
            panic!("settings ar body");
        };
        assert!(!body.security_heading.is_empty());
        assert_eq!(body.notice, None);
    }

    #[test]
    fn a_settings_view_without_form_state_is_rejected() {
        let error = resolve(&data(Route::Settings)).expect_err("missing render state");
        assert!(matches!(error, ContentError::MissingSettingsForm));
    }

    #[cfg(feature = "leptos-ssr")]
    #[test]
    fn post_redirect_status_selects_a_localized_notice() {
        assert_eq!(
            SettingsNotice::from_status("enabled"),
            Some(SettingsNotice::Enabled)
        );
        assert_eq!(
            SettingsNotice::from_status("disabled"),
            Some(SettingsNotice::Disabled)
        );
        assert_eq!(SettingsNotice::from_status("other"), None);
        let mut request = data(Route::Settings);
        request.settings = Some(SettingsRender {
            action: SETTINGS_HREF.to_string(),
            csrf_token: "csrf-value".to_string(),
            error: None,
            notice: Some(SettingsNotice::Enabled),
            enrollment: None,
            setup: SettingsFormRender {
                form_id: "settings-2fa-setup".to_string(),
                form_token: "setup.token".to_string(),
            },
            enable: None,
            disable: SettingsFormRender {
                form_id: "settings-2fa-disable".to_string(),
                form_token: "disable.token".to_string(),
            },
        });
        let settings = resolve(&request).expect("settings notice");
        let Body::Settings(body) = &settings.body else {
            panic!("settings body");
        };
        assert!(
            body.notice
                .as_deref()
                .is_some_and(|text| text.contains("enabled"))
        );
        assert!(body.enrollment.is_none());
    }

    #[test]
    fn download_renders_the_channel_snapshot_and_canonical() {
        let content = resolve(&data(Route::Download)).expect("download");
        assert_eq!(content.title, "Скачать – Flora");
        assert_eq!(
            content.canonical.as_deref(),
            Some("https://social.flora-s.net/download")
        );
        assert_eq!(content.robots, Robots::IndexFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(content.route_key, "download");
        assert!(!content.title.contains('\u{2014}'));

        let Body::Download(body) = &content.body else {
            panic!("download body");
        };
        assert_eq!(body.heading, "Скачать Flora Social");
        assert_eq!(body.intro, "Официальный релиз от Flora.");
        assert_eq!(body.primary_label, "Скачать для Android");
        assert_eq!(body.older_heading, "Другие версии");
        assert_eq!(body.download_label, "Скачать");
        assert_eq!(body.latest.version, "0.16.0-alpha");
        assert_eq!(
            body.latest.meta,
            "Версия 0.16.0-alpha · 28 декабря 2026 г. · ~118 МБ"
        );
        assert_eq!(body.older.len(), 18);
        assert_eq!(body.older[0].version, "0.15.0-alpha");
        assert_eq!(body.older[17].version, "0.1.0-alpha");
        assert!(
            body.older
                .iter()
                .all(|release| release.meta.contains(" · ~"))
        );
    }

    #[test]
    fn communities_own_resolves_the_source_empty_state() {
        let content = resolve(&data(Route::CommunitiesOwn)).expect("communities own");
        assert_eq!(content.title, "Ваши сообщества – Flora");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(content.route_key, "communities_own");

        let Body::CommunitiesOwn(body) = &content.body else {
            panic!("communities own body");
        };
        assert_eq!(body.heading, "Ваши сообщества");
        assert_eq!(body.empty, "Сообщество не найдено.");
        assert_eq!(body.link_label, "К списку");
        assert_eq!(body.link_href, "/communities");
    }

    #[test]
    fn messages_resolves_the_read_only_list_shell() {
        let content = resolve(&data(Route::Messages)).expect("messages");
        assert_eq!(
            content.title,
            format!("Сообщения{FLORA_TITLE_SEPARATOR}Flora")
        );
        assert_eq!(content.description, "Сообщения во Flora.");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(content.route_key, "messages");
        assert!(matches!(content.body, Body::Messages(MessagesContent)));

        let standalone = resolve_messages(&data(Route::Messages)).expect("messages resolver");
        assert_eq!(standalone, content);
    }

    #[test]
    fn communities_resolve_the_source_empty_state_without_cards() {
        let content = resolve(&data(Route::Communities)).expect("communities empty");
        assert_eq!(content.title, "Сообщества – Flora");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(content.route_key, "communities");

        let Body::Communities(body) = &content.body else {
            panic!("communities body");
        };
        assert_eq!(body.heading, "Сообщества");
        assert_eq!(body.list_label, "Рекомендации");
        assert_eq!(
            body.empty,
            "Пока нет рекомендаций. Загляните позже или создайте своё во вкладке «Ваши сообщества»."
        );
        assert_eq!(body.own_label, "Ваши сообщества");
        assert_eq!(body.own_href, "/communities/own");
        assert!(body.items.is_empty());
    }

    #[test]
    fn communities_render_the_recommended_cards_and_the_ru_member_count() {
        let content = resolve_communities(
            &data(Route::Communities),
            vec![
                CommunityCard {
                    name: "Rustaceans".to_string(),
                    members: member_count_label(48),
                },
                CommunityCard {
                    name: "Quiet Corner".to_string(),
                    members: member_count_label(0),
                },
            ],
        )
        .expect("communities loaded");
        let Body::Communities(body) = &content.body else {
            panic!("communities body");
        };
        assert_eq!(body.items.len(), 2);
        assert_eq!(body.items[0].name, "Rustaceans");
        assert_eq!(body.items[0].members, "48 участников");
        assert_eq!(body.items[1].name, "Quiet Corner");
        assert_eq!(body.items[1].members, "0 участников");
        assert_eq!(member_count_label(1234), "1\u{a0}234 участников");
        assert!(!body.items[0].members.contains('\u{2014}'));
    }

    #[test]
    fn a_community_profile_resolves_the_source_header() {
        let mut request = data(Route::Community {
            slug: "rustaceans".to_string(),
        });
        request.locale = Locale::Ru;
        let content = resolve_community(
            &request,
            CommunityProfileCard {
                name: "Rustaceans".to_string(),
                member_count: 48,
                is_private: true,
            },
        )
        .expect("community loaded");
        assert_eq!(content.title, "Rustaceans – Flora");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(content.route_key, "community:rustaceans");

        let Body::Community(body) = &content.body else {
            panic!("community body");
        };
        assert_eq!(body.heading, "Rustaceans");
        assert_eq!(body.members, "48 участников");
        assert_eq!(body.private_note.as_deref(), Some("Приватное сообщество"));
        assert_eq!(body.back_label, "К списку");
        assert_eq!(body.back_href, "/communities");
    }

    #[test]
    fn a_public_community_has_no_privacy_note_and_the_plain_resolver_rejects_it() {
        let request = data(Route::Community {
            slug: "quiet-corner".to_string(),
        });
        let content = resolve_community(
            &request,
            CommunityProfileCard {
                name: "Quiet Corner".to_string(),
                member_count: 0,
                is_private: false,
            },
        )
        .expect("community loaded");
        let Body::Community(body) = &content.body else {
            panic!("community body");
        };
        assert_eq!(body.members, "0 участников");
        assert!(body.private_note.is_none());
        assert_eq!(
            resolve(&request).expect_err("plain resolver").to_string(),
            "community route requires profile state"
        );
    }

    fn community_settings_card(is_private: bool) -> CommunitySettingsCard {
        CommunitySettingsCard {
            name: "Rustaceans".to_string(),
            slug: "rustaceans".to_string(),
            is_private,
        }
    }

    #[test]
    fn community_settings_resolve_the_source_page() {
        let request = data(Route::CommunitySettings {
            slug: "rustaceans".to_string(),
        });
        let content = resolve_community_settings(&request, community_settings_card(true))
            .expect("community settings");
        assert_eq!(
            content.title,
            format!("Rustaceans{FLORA_TITLE_SEPARATOR}Flora")
        );
        assert_eq!(
            content.description,
            "Настройки сообщества Rustaceans во Flora."
        );
        assert_eq!(content.route_key, "community_settings:rustaceans");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);

        let Body::CommunitySettings(body) = &content.body else {
            panic!("community settings body");
        };
        assert_eq!(body.community.name, "Rustaceans");
        assert_eq!(body.community.slug, "rustaceans");
        assert!(body.community.is_private);
    }

    #[test]
    fn the_plain_resolver_rejects_community_settings_without_the_profile() {
        let request = data(Route::CommunitySettings {
            slug: "rustaceans".to_string(),
        });
        assert_eq!(
            resolve(&request).expect_err("plain resolver").to_string(),
            "community settings route requires profile state"
        );
    }

    fn music_hub_card() -> MusicHubCard {
        MusicHubCard {
            genres: vec![
                MusicGenreLinkSource {
                    id: "pop".to_string(),
                    title: "Поп".to_string(),
                },
                MusicGenreLinkSource {
                    id: "rock".to_string(),
                    title: "Рок".to_string(),
                },
            ],
        }
    }

    fn music_genre_card() -> MusicGenreCard {
        MusicGenreCard {
            title: "Рок".to_string(),
            subgenres: vec![
                MusicSubgenreSourceCard {
                    id: "indie".to_string(),
                    title: "Инди".to_string(),
                },
                MusicSubgenreSourceCard {
                    id: "punk".to_string(),
                    title: "Панк".to_string(),
                },
            ],
            collections: vec![
                MusicCollectionCard {
                    title: "Популярное".to_string(),
                    tracks: vec![
                        MusicTrackSourceCard {
                            title: "Ночной город".to_string(),
                            artist: "Аврора".to_string(),
                            duration_ms: 225_000,
                        },
                        MusicTrackSourceCard {
                            title: "Тихий дождь".to_string(),
                            artist: "Моно".to_string(),
                            duration_ms: 198_000,
                        },
                    ],
                },
                MusicCollectionCard {
                    title: "Новое".to_string(),
                    tracks: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn a_music_genre_resolves_the_source_page() {
        let request = data(Route::MusicGenre {
            genre_id: "rock".to_string(),
        });
        let content =
            resolve_music_genre(&request, music_genre_card(), None).expect("music genre loaded");
        assert_eq!(content.title, "Рок – Flora");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(content.route_key, "music_genre:rock");

        let Body::MusicGenre(body) = &content.body else {
            panic!("music genre body");
        };
        assert_eq!(body.surface, MusicGenreSurface::Genre);
        assert_eq!(body.kicker, "Жанр");
        assert_eq!(body.heading, "Рок");
        assert_eq!(
            body.chips,
            [
                MusicChip {
                    title: "Всё".to_string(),
                    active: true,
                },
                MusicChip {
                    title: "Инди".to_string(),
                    active: false,
                },
                MusicChip {
                    title: "Панк".to_string(),
                    active: false,
                },
            ]
        );
        assert_eq!(body.empty, "Здесь появятся треки жанра.");
        assert_eq!(body.collections.len(), 2);
        assert_eq!(body.collections[0].title, "Популярное");
        assert_eq!(body.collections[0].tracks[0].title, "Ночной город");
        assert_eq!(body.collections[0].tracks[0].artist, "Аврора");
        assert_eq!(body.collections[0].tracks[0].duration, "3:45");
        assert_eq!(body.collections[0].tracks[0].initial, "Н");
        assert_eq!(body.collections[0].tracks[1].duration, "3:18");
        assert_eq!(body.collections[1].title, "Новое");
        assert!(body.collections[1].tracks.is_empty());
        assert!(!body.heading.contains('\u{2014}'));

        assert_eq!(track_duration_label(0), "0:00");
        assert_eq!(track_duration_label(59_400), "0:59");
        assert_eq!(track_duration_label(3_600_000), "60:00");
        assert_eq!(track_initial("ночь"), "Н");
        assert_eq!(track_initial(""), "");
    }

    #[test]
    fn a_music_subgenre_scopes_the_genre_page_to_the_active_chip() {
        let request = data(Route::MusicSubgenre {
            genre_id: "rock".to_string(),
            subgenre_id: "punk".to_string(),
        });
        let content = resolve_music_genre(&request, music_genre_card(), Some("punk"))
            .expect("music subgenre loaded");
        assert_eq!(content.title, "Рок – Flora");
        assert_eq!(content.route_key, "music_subgenre:rock:punk");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);

        let Body::MusicGenre(body) = &content.body else {
            panic!("music subgenre body");
        };
        assert_eq!(body.surface, MusicGenreSurface::Subgenre);
        assert_eq!(body.heading, "Рок");
        assert_eq!(
            body.chips,
            [
                MusicChip {
                    title: "Всё".to_string(),
                    active: false,
                },
                MusicChip {
                    title: "Инди".to_string(),
                    active: false,
                },
                MusicChip {
                    title: "Панк".to_string(),
                    active: true,
                },
            ]
        );
        assert_eq!(body.collections.len(), 2);
        assert_eq!(body.collections[0].tracks[0].title, "Ночной город");
    }

    #[test]
    fn a_music_hub_resolves_the_source_page() {
        let mut request = data(Route::Music);
        request.locale = Locale::Ru;
        let content = resolve_music_hub(&request, music_hub_card()).expect("music hub loaded");
        assert_eq!(content.title, "Музыка – Flora");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(content.route_key, "music");

        let Body::Music(body) = &content.body else {
            panic!("music hub body");
        };
        assert_eq!(body.heading, "Музыка");
        assert_eq!(body.search_placeholder, "Поиск по музыке");
        assert_eq!(
            body.tabs,
            [
                MusicTab {
                    label: "Рекомендации".to_string(),
                    active: true,
                },
                MusicTab {
                    label: "Моя музыка".to_string(),
                    active: false,
                },
            ]
        );
        assert_eq!(body.genres_heading, "Жанры");
        assert_eq!(
            body.genres,
            [
                MusicGenreLink {
                    id: "pop".to_string(),
                    title: "Поп".to_string(),
                    href: "/music/genre/pop".to_string(),
                },
                MusicGenreLink {
                    id: "rock".to_string(),
                    title: "Рок".to_string(),
                    href: "/music/genre/rock".to_string(),
                },
            ]
        );
        assert!(!body.heading.contains('\u{2014}'));
    }

    #[test]
    fn the_plain_resolver_rejects_a_music_hub_route() {
        assert!(matches!(
            resolve(&data(Route::Music)),
            Err(ContentError::MissingMusicHub)
        ));
    }

    #[test]
    fn the_plain_resolver_rejects_a_music_genre_route() {
        let request = data(Route::MusicGenre {
            genre_id: "rock".to_string(),
        });
        assert!(matches!(
            resolve(&request),
            Err(ContentError::MissingMusicGenre)
        ));
        let subgenre = data(Route::MusicSubgenre {
            genre_id: "rock".to_string(),
            subgenre_id: "punk".to_string(),
        });
        assert!(matches!(
            resolve(&subgenre),
            Err(ContentError::MissingMusicGenre)
        ));
    }

    fn music_artist_card() -> MusicArtistCard {
        MusicArtistCard {
            display_name: "Аврора".to_string(),
            tracks_count: 2,
            linked_user_uuid: Some("11111111-1111-4111-8111-111111111111".to_string()),
        }
    }

    fn music_artist_tracks() -> Vec<MusicTrackSourceCard> {
        vec![
            MusicTrackSourceCard {
                title: "Ночной город".to_string(),
                artist: "Аврора".to_string(),
                duration_ms: 225_000,
            },
            MusicTrackSourceCard {
                title: "Первый свет".to_string(),
                artist: "Аврора".to_string(),
                duration_ms: 241_000,
            },
        ]
    }

    #[test]
    fn a_music_artist_resolves_the_source_page() {
        let request = data(Route::MusicArtist {
            artist_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_string(),
        });
        let content = resolve_music_artist(&request, music_artist_card(), music_artist_tracks())
            .expect("music artist loaded");
        assert_eq!(content.title, format!("Аврора{FLORA_TITLE_SEPARATOR}Flora"));
        assert_eq!(content.description, "Артист Аврора во Flora.");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(
            content.route_key,
            "music_artist:bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
        );

        let Body::MusicArtist(body) = &content.body else {
            panic!("music artist body");
        };
        assert_eq!(body.artist.display_name, "Аврора");
        assert_eq!(body.artist.tracks_count, 2);
        assert_eq!(
            body.artist.linked_user_uuid.as_deref(),
            Some("11111111-1111-4111-8111-111111111111")
        );
        assert_eq!(body.tracks.len(), 2);
        assert_eq!(body.tracks[0].title, "Ночной город");
        assert_eq!(body.tracks[0].artist, "Аврора");
        assert_eq!(body.tracks[0].duration_ms, 225_000);
        assert_eq!(track_duration_label(body.tracks[0].duration_ms), "3:45");
        assert_eq!(body.tracks[1].title, "Первый свет");
        assert_eq!(track_duration_label(body.tracks[1].duration_ms), "4:01");
        assert!(!content.title.contains('\u{2014}'));
    }

    #[test]
    fn a_music_artist_without_a_linked_user_keeps_the_link_absent() {
        let mut artist = music_artist_card();
        artist.linked_user_uuid = None;
        let request = data(Route::MusicArtist {
            artist_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_string(),
        });
        let content = resolve_music_artist(&request, artist, Vec::new()).expect("music artist");
        let Body::MusicArtist(body) = &content.body else {
            panic!("music artist body");
        };
        assert!(body.artist.linked_user_uuid.is_none());
        assert!(body.tracks.is_empty());
    }

    #[test]
    fn a_music_artist_track_counter_declines_like_the_source() {
        for (count, label) in [
            (0, "0 треков"),
            (1, "1 трек"),
            (2, "2 трека"),
            (4, "4 трека"),
            (5, "5 треков"),
            (11, "11 треков"),
            (21, "21 трек"),
            (22, "22 трека"),
            (25, "25 треков"),
            (101, "101 трек"),
            (111, "111 треков"),
            (112, "112 треков"),
            (121, "121 трек"),
            (122, "122 трека"),
        ] {
            assert_eq!(music_track_count_label(count), label, "count {count}");
        }
    }

    #[test]
    fn the_plain_resolver_rejects_a_music_artist_route() {
        let request = data(Route::MusicArtist {
            artist_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_string(),
        });
        assert!(matches!(
            resolve(&request),
            Err(ContentError::MissingMusicArtist)
        ));
        assert_eq!(
            resolve(&request).expect_err("plain resolver").to_string(),
            "music artist route requires artist state"
        );
    }

    fn music_playlist_card() -> MusicPlaylistCard {
        MusicPlaylistCard {
            title: "Избранное".to_string(),
            track_count: 1,
            tracks: vec![MusicTrackSourceCard {
                title: "Ночной город".to_string(),
                artist: "Аврора".to_string(),
                duration_ms: 225_000,
            }],
        }
    }

    #[test]
    fn a_music_playlist_resolves_the_source_page() {
        let request = data(Route::MusicPlaylist {
            playlist_id: "playlist-favorites".to_string(),
        });
        let content =
            resolve_music_playlist(&request, music_playlist_card()).expect("music playlist loaded");
        assert_eq!(
            content.title,
            format!("Избранное{FLORA_TITLE_SEPARATOR}Flora")
        );
        assert_eq!(content.description, "Плейлист Избранное во Flora.");
        assert!(content.canonical.is_none());
        assert_eq!(content.robots, Robots::NoIndexNoFollow);
        assert_eq!(content.active, Active::None);
        assert_eq!(content.route_key, "music_playlist:playlist-favorites");

        let Body::MusicPlaylist(body) = &content.body else {
            panic!("music playlist body");
        };
        assert_eq!(body.playlist.title, "Избранное");
        assert_eq!(body.playlist.track_count, 1);
        assert_eq!(music_track_count_label(body.playlist.track_count), "1 трек");
        assert_eq!(body.playlist.tracks.len(), 1);
        assert_eq!(body.playlist.tracks[0].title, "Ночной город");
        assert_eq!(body.playlist.tracks[0].artist, "Аврора");
        assert_eq!(
            track_duration_label(body.playlist.tracks[0].duration_ms),
            "3:45"
        );
        assert!(!content.title.contains('\u{2014}'));
    }

    #[test]
    fn an_empty_music_playlist_keeps_the_wire_track_count() {
        let mut playlist = music_playlist_card();
        playlist.track_count = 0;
        playlist.tracks = Vec::new();
        let request = data(Route::MusicPlaylist {
            playlist_id: "playlist-favorites".to_string(),
        });
        let content = resolve_music_playlist(&request, playlist).expect("empty playlist");
        let Body::MusicPlaylist(body) = &content.body else {
            panic!("music playlist body");
        };
        assert_eq!(body.playlist.track_count, 0);
        assert!(body.playlist.tracks.is_empty());
    }

    #[test]
    fn the_plain_resolver_rejects_a_music_playlist_route() {
        let request = data(Route::MusicPlaylist {
            playlist_id: "playlist-favorites".to_string(),
        });
        assert!(matches!(
            resolve(&request),
            Err(ContentError::MissingMusicPlaylist)
        ));
        assert_eq!(
            resolve(&request).expect_err("plain resolver").to_string(),
            "music playlist route requires playlist state"
        );
    }

    #[test]
    fn the_compose_surface_selects_the_authored_layout() {
        fn compose(surface: ComposeSurface) -> PageData {
            let mut request = data(Route::Compose);
            request.compose = Some(ComposeRender {
                surface,
                action: COMPOSE_HREF.to_string(),
                form_id: "feed-compose".to_string(),
                form_token: "compose.token".to_string(),
                csrf_token: "csrf-value".to_string(),
                error: None,
                value: String::new(),
            });
            request
        }

        let feed = resolve(&compose(ComposeSurface::FeedCompose)).expect("feed compose");
        let Body::Compose(feed) = &feed.body else {
            panic!("feed compose body");
        };
        assert_eq!(feed.surface, ComposeSurface::FeedCompose);
        assert_eq!(feed.action, "/feed/compose");

        let alias = resolve(&compose(ComposeSurface::Compose)).expect("compose alias");
        assert_eq!(alias.route_key, "compose");
        let Body::Compose(alias) = &alias.body else {
            panic!("compose alias body");
        };
        assert_eq!(alias.surface, ComposeSurface::Compose);
        assert_eq!(alias.action, "/feed/compose");
    }

    #[test]
    fn a_login_view_without_form_state_is_rejected() {
        let data = data(Route::Login);
        assert!(matches!(
            resolve(&data),
            Err(ContentError::MissingLoginForm)
        ));
    }
}
