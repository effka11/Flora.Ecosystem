//! Real-data `/profile/{username}` and `/profile` content resolvers.
//!
//! The shell reads the closed public profile/me DTO and the profile wall page
//! from `flora-api`, maps them into [`ProfileIdentity`] and [`ProfilePost`]
//! cards, and calls these resolvers instead of `resolve`'s pilot fixture arms.
//! Titles, descriptions, robots/canonical and the localized action labels keep
//! the vocabulary of the existing content model.

use super::{
    Active, Body, ContentError, PROFILE_SETUP_ACTION, PageContent, PageData, PostVideo,
    ProfileContent, ProfileOwnContent, ProfilePost, ProfileSetupForm, ProfileSetupRender, Robots,
    account_chrome, avatar_image_url, chrome, flora_document_title, followers_label,
    following_label, messages_open_chat_href, profile_action_labels, profile_display_name,
    profile_handle, profile_href, t, title_page_name,
};
use crate::i18n;

/// Empty-wall hint of the public profile (source literal).
const PUBLIC_EMPTY_HINT: &str = "Пока нет постов на стене. Загляните позже.";
/// Empty-wall hint of the own profile (source literal).
const OWN_EMPTY_HINT: &str = "Пока нет постов на стене. Создайте первый во вкладке «Создать пост».";

/// Closed identity fields of one profile read from `flora-api`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileIdentity {
    /// Account id (UUID).
    pub user_uuid: String,
    /// Canonical username without `@`.
    pub username: String,
    /// Display name; empty falls back to the username.
    pub display_name: String,
    /// Profile status line; empty when unset.
    pub status: String,
    /// Avatar media id; null when absent or blocked.
    pub avatar_uuid: Option<String>,
    /// Follower counter.
    pub followers_count: u64,
    /// Following counter (people plus communities).
    pub following_count: u64,
    /// Whether the viewer follows this profile.
    pub is_following: bool,
    /// Whether the viewer may message this profile.
    pub can_message: bool,
    /// Presence snapshot for the viewer.
    pub is_online: bool,
    /// Whether the account carries an active sanction.
    pub account_blocked: bool,
}

/// Resolves `/profile/{username}` with the real public profile and wall page.
///
/// The page stays indexable with the canonical `/profile/{username}` URL; the
/// signed-in viewer's actions are visual controls (follow/unfollow, message)
/// because the shell exposes no mutation route yet.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_profile_public(
    data: &PageData,
    profile: ProfileIdentity,
    posts: Vec<ProfilePost>,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let account = account_chrome(data);
    let name = profile_display_name(&profile.display_name, &profile.username, locale);
    let handle = profile_handle(&profile.username);
    let title = flora_document_title(&chrome.site_name, &name);
    let description = i18n::message(locale, "profile.description", &[("name", &name)])?;
    let canonical = format!(
        "{}{}",
        data.origin.trim_end_matches('/'),
        profile_href(&profile.username)
    );
    let empty = posts.is_empty().then(|| PUBLIC_EMPTY_HINT.to_string());
    let actions = profile_action_labels(locale);
    let avatar_url = if profile.account_blocked {
        None
    } else {
        profile_avatar_url(profile.avatar_uuid.as_deref())
    };
    // The source shows "Написать" for every public profile link, regardless of
    // the viewer's `canMessageByMe` flag, so only a blocked account drops it.
    let message_href = (!profile.account_blocked)
        .then(|| messages_open_chat_href(&profile.user_uuid, &profile.username, &name))
        .flatten();
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::Profile,
        chrome,
        title,
        description,
        canonical: Some(canonical),
        robots: Robots::IndexFollow,
        theme: data.theme,
        account,
        body: Body::Profile(ProfileContent {
            name,
            handle,
            bio: profile.status.trim().to_string(),
            avatar_url,
            is_online: profile.is_online && !profile.account_blocked,
            followers_label: followers_label(locale, profile.followers_count),
            following_label: following_label(locale, profile.following_count),
            is_following: profile.is_following,
            can_message: profile.can_message && !profile.account_blocked,
            follow_label: actions.follow,
            unfollow_label: actions.unfollow,
            message_label: actions.message,
            message_href,
            posts_label: t(locale, "profile.posts")?,
            empty,
            posts,
            back_label: t(locale, "profile.back")?,
        }),
    })
}

/// Resolves the signed-in `/profile` page with the viewer read from `/me`.
///
/// A per-account page is never indexed and carries no canonical URL; the
/// viewer's profile action links point at the composer and settings routes.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_profile_own(
    data: &PageData,
    profile: ProfileIdentity,
    posts: Vec<ProfilePost>,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let site_name = chrome.site_name.clone();
    let account = account_chrome(data);
    let name = profile_display_name(&profile.display_name, &profile.username, locale);
    let handle = profile_handle(&profile.username);
    let actions = profile_action_labels(locale);
    let empty = posts.is_empty().then(|| OWN_EMPTY_HINT.to_string());
    let avatar_url = if profile.account_blocked {
        None
    } else {
        profile_avatar_url(profile.avatar_uuid.as_deref())
    };
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::ProfileOwn,
        chrome,
        title: flora_document_title(&site_name, &title_page_name(locale, "Профиль", "Profile")),
        description: t(locale, "profile.own_description")?,
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account,
        body: Body::ProfileOwn(ProfileOwnContent {
            name,
            handle: handle.clone(),
            bio: profile.status.trim().to_string(),
            avatar_url,
            is_online: profile.is_online && !profile.account_blocked,
            followers_label: followers_label(locale, profile.followers_count),
            following_label: following_label(locale, profile.following_count),
            compose_label: actions.compose,
            settings_label: actions.settings,
            posts_label: t(locale, "profile.own_posts")?,
            empty,
            posts,
            public_label: t(locale, "profile.own_public")?,
            public_href: profile_href(&profile.username),
            people_label: t(locale, "nav.people")?,
            back_label: t(locale, "profile.back")?,
            setup: None,
        }),
    })
}

/// Resolves the `/profile` profile completion form shown until the account has
/// a display name.
///
/// The form is SSR-only (single-use token, CSRF value) and stays on the private
/// `noindex,nofollow` own-profile route; it replaces the wall until the update
/// lands.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_profile_setup(
    data: &PageData,
    profile: ProfileIdentity,
    render: ProfileSetupRender,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let site_name = chrome.site_name.clone();
    let account = account_chrome(data);
    let name = profile_display_name(&profile.display_name, &profile.username, locale);
    let handle = profile_handle(&profile.username);
    let actions = profile_action_labels(locale);
    let heading = t(locale, "profile.setup.heading")?;
    let setup = ProfileSetupForm {
        heading: heading.clone(),
        intro: t(locale, "profile.setup.intro")?,
        error: render
            .error
            .map(|kind| t(locale, kind.message_key()))
            .transpose()?,
        action: PROFILE_SETUP_ACTION.to_string(),
        csrf_token: render.csrf_token,
        form_id: render.form_id,
        form_token: render.form_token,
        name_label: t(locale, "profile.setup.name")?,
        name_value: render.display_name,
        username_label: t(locale, "profile.setup.username")?,
        username_value: render.username,
        submit_label: t(locale, "profile.setup.submit")?,
    };
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::ProfileOwn,
        chrome,
        title: flora_document_title(&site_name, &heading),
        description: t(locale, "profile.own_description")?,
        canonical: None,
        robots: Robots::NoIndexNoFollow,
        theme: data.theme,
        account,
        body: Body::ProfileOwn(ProfileOwnContent {
            name,
            handle,
            bio: profile.status.trim().to_string(),
            avatar_url: None,
            is_online: false,
            followers_label: String::new(),
            following_label: String::new(),
            compose_label: actions.compose,
            settings_label: actions.settings,
            posts_label: t(locale, "profile.own_posts")?,
            empty: None,
            posts: Vec::new(),
            public_label: t(locale, "profile.own_public")?,
            public_href: profile_href(&profile.username),
            people_label: t(locale, "nav.people")?,
            back_label: t(locale, "profile.back")?,
            setup: Some(setup),
        }),
    })
}

/// Closed fields of one profile wall item read from `flora-api`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilePostSource {
    /// Post uuid.
    pub post_uuid: String,
    /// Stored post body.
    pub content: String,
    /// ISO 8601 UTC creation timestamp.
    pub created_at: String,
    /// Short relative time label formatted by the shell.
    pub time_label: String,
    /// Owned image uuids in display order.
    pub image_uuids: Vec<String>,
    /// Attached video.
    pub video: Option<PostVideo>,
    /// Likes counter.
    pub likes_count: u64,
    /// Comments counter.
    pub comments_count: u64,
    /// Reposts counter.
    pub reposts_count: u64,
    /// Views counter.
    pub views_count: u64,
    /// Viewer liked the post.
    pub liked: bool,
    /// Viewer reposted the post.
    pub reposted: bool,
}

/// Maps one profile wall item into the view card.
#[must_use]
pub fn profile_post_card(source: ProfilePostSource) -> ProfilePost {
    ProfilePost {
        title: String::new(),
        excerpt: source.content,
        post_uuid: source.post_uuid,
        created_at: source.created_at,
        time_label: source.time_label,
        image_uuids: source.image_uuids,
        video: source.video,
        likes_count: source.likes_count,
        comments_count: source.comments_count,
        reposts_count: source.reposts_count,
        views_count: source.views_count,
        liked: source.liked,
        reposted: source.reposted,
    }
}

/// The shell renders a plain `<img>`, so request the browser-decodable PNG
/// avatar variant instead of the FRC wire format the Next client decodes itself.
fn profile_avatar_url(avatar_uuid: Option<&str>) -> Option<String> {
    avatar_image_url(avatar_uuid).map(|url| url.replacen("fmt=fri", "fmt=png", 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{Route, Theme};
    use crate::i18n::Locale;

    fn data(route: Route, locale: Locale) -> PageData {
        PageData {
            route,
            locale,
            origin: "https://social.flora-s.net/".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        }
    }

    fn identity() -> ProfileIdentity {
        ProfileIdentity {
            user_uuid: "0191a000-0000-7000-8000-0000000000a1".to_string(),
            username: "anna_moroz".to_string(),
            display_name: "Anna Moroz".to_string(),
            status: "Writing about grids".to_string(),
            avatar_uuid: Some("0191a000-0000-7000-8000-0000000000b1".to_string()),
            followers_count: 42,
            following_count: 7,
            is_following: true,
            can_message: true,
            is_online: true,
            account_blocked: false,
        }
    }

    fn post() -> ProfilePost {
        profile_post_card(ProfilePostSource {
            post_uuid: "0191a000-0000-7000-8000-000000000001".to_string(),
            content: "First wall post".to_string(),
            created_at: "2026-11-17T09:00:00Z".to_string(),
            time_label: "2 ч".to_string(),
            image_uuids: Vec::new(),
            video: None,
            likes_count: 5,
            comments_count: 2,
            reposts_count: 1,
            views_count: 40,
            liked: true,
            reposted: false,
        })
    }

    #[test]
    fn public_profile_carries_real_fields_canonical_and_indexing() {
        let page = resolve_profile_public(
            &data(
                Route::Profile {
                    username: "anna_moroz".to_string(),
                },
                Locale::Ru,
            ),
            identity(),
            vec![post()],
        )
        .expect("profile");
        assert_eq!(
            page.title,
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Anna Moroz"
        );
        assert_eq!(
            page.canonical.as_deref(),
            Some("https://social.flora-s.net/profile/anna_moroz")
        );
        assert_eq!(page.robots, Robots::IndexFollow);
        assert_eq!(page.active, Active::Profile);
        let Body::Profile(body) = &page.body else {
            panic!("profile body");
        };
        assert_eq!(body.name, "Anna Moroz");
        assert_eq!(body.handle, "@anna_moroz");
        assert_eq!(body.bio, "Writing about grids");
        assert_eq!(
            body.avatar_url.as_deref(),
            Some("/api/auth/avatar/0191a000-0000-7000-8000-0000000000b1?fmt=png")
        );
        assert!(body.is_online);
        assert_eq!(body.followers_label, "42 подписчиков");
        assert_eq!(body.following_label, "7 подписок");
        assert!(body.is_following);
        assert!(body.can_message);
        assert_eq!(
            body.message_href.as_deref(),
            Some("/messages?with=0191a000-0000-7000-8000-0000000000a1&u=anna_moroz&n=Anna%20Moroz")
        );
        assert_eq!(body.follow_label, "Подписаться");
        assert_eq!(body.unfollow_label, "Отписаться");
        assert_eq!(body.message_label, "Написать");
        assert_eq!(body.posts.len(), 1);
        assert_eq!(
            body.posts[0].post_uuid,
            "0191a000-0000-7000-8000-000000000001"
        );
        assert_eq!(body.posts[0].likes_count, 5);
        assert_eq!(body.posts[0].time_label, "2 ч");
        assert!(body.empty.is_none());
    }

    #[test]
    fn public_profile_falls_back_when_display_name_avatar_and_posts_are_absent() {
        let mut profile = identity();
        profile.display_name = "  ".to_string();
        profile.status = String::new();
        profile.avatar_uuid = Some("bad uuid/../x".to_string());
        profile.account_blocked = true;
        profile.is_online = true;
        profile.can_message = true;
        let page = resolve_profile_public(
            &data(
                Route::Profile {
                    username: "anna_moroz".to_string(),
                },
                Locale::En,
            ),
            profile,
            Vec::new(),
        )
        .expect("profile");
        assert_eq!(
            page.title,
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}anna_moroz"
        );
        let Body::Profile(body) = &page.body else {
            panic!("profile body");
        };
        assert_eq!(body.name, "anna_moroz");
        assert_eq!(body.bio, "");
        assert!(body.avatar_url.is_none());
        assert!(!body.is_online);
        assert!(!body.can_message);
        assert_eq!(
            body.empty.as_deref(),
            Some("Пока нет постов на стене. Загляните позже.")
        );
        assert_eq!(body.followers_label, "42 followers");
    }

    #[test]
    fn own_profile_is_private_and_carries_viewer_actions() {
        let page = resolve_profile_own(
            &data(Route::ProfileOwn, Locale::En),
            identity(),
            vec![post()],
        )
        .expect("own profile");
        assert_eq!(
            page.title,
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Profile"
        );
        assert_eq!(page.canonical, None);
        assert_eq!(page.robots, Robots::NoIndexNoFollow);
        assert_eq!(page.active, Active::ProfileOwn);
        let Body::ProfileOwn(body) = &page.body else {
            panic!("own profile body");
        };
        assert_eq!(body.name, "Anna Moroz");
        assert_eq!(body.handle, "@anna_moroz");
        assert_eq!(body.public_href, "/profile/anna_moroz");
        assert_eq!(body.compose_label, "Make a post");
        assert_eq!(body.settings_label, "Edit profile");
        assert_eq!(body.followers_label, "42 followers");
        assert_eq!(body.following_label, "7 following");
        assert_eq!(body.posts.len(), 1);
    }

    #[test]
    fn empty_profile_walls_use_the_source_hints() {
        let public = resolve_profile_public(
            &data(
                Route::Profile {
                    username: "anna_moroz".to_string(),
                },
                Locale::Ru,
            ),
            identity(),
            Vec::new(),
        )
        .expect("public profile");
        let Body::Profile(body) = &public.body else {
            panic!("profile body");
        };
        assert_eq!(
            body.empty.as_deref(),
            Some("Пока нет постов на стене. Загляните позже.")
        );

        let own = resolve_profile_own(&data(Route::ProfileOwn, Locale::Ru), identity(), Vec::new())
            .expect("own profile");
        let Body::ProfileOwn(body) = &own.body else {
            panic!("own profile body");
        };
        assert_eq!(
            body.empty.as_deref(),
            Some("Пока нет постов на стене. Создайте первый во вкладке «Создать пост».")
        );
    }

    #[test]
    fn rtl_locale_survives_the_real_resolvers() {
        let page = resolve_profile_public(
            &data(
                Route::Profile {
                    username: "anna_moroz".to_string(),
                },
                Locale::Ar,
            ),
            identity(),
            vec![post()],
        )
        .expect("profile ar");
        assert_eq!(page.dir, render_contracts::Direction::Rtl);
        let Body::Profile(body) = &page.body else {
            panic!("profile ar body");
        };
        assert_eq!(body.followers_label, "42 متابعين");
    }

    #[test]
    fn profile_setup_resolves_in_every_locale_and_error_kind() {
        use crate::content::ProfileSetupErrorKind;
        for locale in [Locale::Ru, Locale::En, Locale::Ar] {
            let render = ProfileSetupRender {
                csrf_token: "csrf".to_string(),
                display_name: String::new(),
                username: "anna_moroz".to_string(),
                error: None,
                form_id: "profile-setup".to_string(),
                form_token: "token".to_string(),
            };
            let page = resolve_profile_setup(&data(Route::ProfileOwn, locale), identity(), render)
                .expect("setup page");
            let Body::ProfileOwn(body) = &page.body else {
                panic!("setup body");
            };
            let setup = body.setup.as_ref().expect("setup form");
            assert_eq!(setup.action, "/profile");
            assert_eq!(setup.form_id, "profile-setup");
            assert_eq!(setup.form_token, "token");
            assert_eq!(setup.csrf_token, "csrf");
            assert_eq!(setup.username_value, "anna_moroz");
            assert!(!setup.heading.is_empty());
            assert!(!setup.intro.is_empty());
            assert_eq!(setup.error, None);
        }
        for kind in [
            ProfileSetupErrorKind::NameRequired,
            ProfileSetupErrorKind::NameTooLong,
            ProfileSetupErrorKind::UsernameInvalid,
            ProfileSetupErrorKind::UsernameTaken,
            ProfileSetupErrorKind::FormExpired,
            ProfileSetupErrorKind::RateLimited,
            ProfileSetupErrorKind::Unavailable,
        ] {
            for locale in [Locale::Ru, Locale::En, Locale::Ar] {
                let render = ProfileSetupRender {
                    csrf_token: "csrf".to_string(),
                    display_name: "A".to_string(),
                    username: "anna_moroz".to_string(),
                    error: Some(kind),
                    form_id: "profile-setup".to_string(),
                    form_token: "token".to_string(),
                };
                let page =
                    resolve_profile_setup(&data(Route::ProfileOwn, locale), identity(), render)
                        .expect("setup error page");
                let Body::ProfileOwn(body) = &page.body else {
                    panic!("setup body");
                };
                let setup = body.setup.as_ref().expect("setup form");
                assert!(
                    setup.error.as_deref().is_some_and(|text| !text.is_empty()),
                    "{kind:?} {locale:?}"
                );
            }
        }
    }
}
