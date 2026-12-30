//! Real-data `/people` content resolver.
//!
//! The shell reads `/api/auth/users/search` or `/api/auth/users/recommended`,
//! maps the closed user items into [`PersonIdentity`] and calls
//! [`resolve_people`] instead of the pilot search fixture.

use super::{
    Active, Body, ContentError, PageContent, PageData, PeopleContent, PersonCard, Robots,
    account_chrome, avatar_image_url, chrome, flora_document_title, followers_label,
    messages_open_chat_href, profile_action_labels, profile_display_name, profile_handle,
    profile_href, t, title_page_name,
};
use crate::i18n;

/// Active `/people` tab (SSR links; no client state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PeopleTabSource {
    /// Recommended accounts (default `/people`).
    #[default]
    Recommended,
    /// Viewer's followers (`/people?tab=followers`).
    Followers,
    /// Accounts the viewer follows (`/people?tab=following`).
    Following,
}

/// Closed identity fields of one person row read from `flora-api`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonIdentity {
    /// Account id (UUID).
    pub user_uuid: String,
    /// Canonical username without `@`.
    pub username: String,
    /// Display name; empty falls back to the username.
    pub display_name: String,
    /// Avatar media id; null when absent or blocked.
    pub avatar_uuid: Option<String>,
    /// Follower counter.
    pub follower_count: u64,
    /// Whether the viewer follows this account.
    pub is_following: bool,
    /// Presence snapshot for the viewer.
    pub is_online: bool,
    /// Last-seen timestamp; null when hidden or never seen.
    pub last_seen_at: Option<String>,
    /// Whether the account carries an active sanction.
    pub account_blocked: bool,
}

/// Resolves `/people` with the real search or recommendation rows.
///
/// Search variants (`?q=`) are canonicalized to `/people` and excluded from
/// the index; the unfiltered recommendation page stays indexable.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_people(
    data: &PageData,
    items: Vec<PersonIdentity>,
) -> Result<PageContent, ContentError> {
    resolve_people_tab(data, items, PeopleTabSource::Recommended)
}

/// Resolves `/people` for one active tab (recommendations, followers, following).
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing.
pub fn resolve_people_tab(
    data: &PageData,
    items: Vec<PersonIdentity>,
    tab: PeopleTabSource,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let site_name = chrome.site_name.clone();
    let account = account_chrome(data);
    let query = match &data.route {
        super::Route::People { query } => query.clone(),
        _ => None,
    };
    let dismissible = query.is_none() && tab == PeopleTabSource::Recommended;
    let actions = profile_action_labels(locale);
    let people: Vec<PersonCard> = items
        .into_iter()
        .map(|item| {
            let name = profile_display_name(&item.display_name, &item.username, locale);
            let open_label = i18n::message(locale, "people.view_profile", &[("name", &name)])?;
            let avatar_url = if item.account_blocked {
                None
            } else {
                people_avatar_url(item.avatar_uuid.as_deref())
            };
            let message_href = if item.account_blocked {
                None
            } else {
                messages_open_chat_href(&item.user_uuid, &item.username, &name)
            };
            Ok(PersonCard {
                user_uuid: item.user_uuid,
                dismissible,
                name,
                handle: profile_handle(&item.username),
                bio: String::new(),
                avatar_url,
                is_online: item.is_online && !item.account_blocked,
                followers_label: followers_label(locale, item.follower_count),
                is_following: item.is_following,
                account_blocked: item.account_blocked,
                href: profile_href(&item.username),
                open_label,
                follow_label: actions.follow.clone(),
                unfollow_label: actions.unfollow.clone(),
                message_label: actions.message.clone(),
                message_href,
            })
        })
        .collect::<Result<_, i18n::I18nError>>()?;
    let heading = t(locale, "people.heading")?;
    let empty = if people.is_empty() {
        Some(t(locale, "people.empty")?)
    } else {
        None
    };
    let base = data.origin.trim_end_matches('/');
    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::People,
        chrome,
        title: flora_document_title(&site_name, &title_page_name(locale, "Люди", "People")),
        description: t(locale, "people.description")?,
        canonical: Some(format!("{base}/people")),
        robots: if query.is_some() || tab != PeopleTabSource::Recommended {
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
            query,
            found: i18n::message(
                locale,
                "people.found",
                &[("count", &people.len().to_string())],
            )?,
            results_label: t(locale, "people.results")?,
            empty,
            people,
            active_tab: tab,
            recommended_href: "/people".to_string(),
            followers_href: "/people?tab=followers".to_string(),
            following_href: "/people?tab=following".to_string(),
        }),
    })
}

/// The shell renders a plain `<img>`, so request the browser-decodable PNG
/// variant instead of the FRC wire format the Next client decodes itself.
fn people_avatar_url(avatar_uuid: Option<&str>) -> Option<String> {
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

    fn person() -> PersonIdentity {
        PersonIdentity {
            user_uuid: "0191a000-0000-7000-8000-0000000000a1".to_string(),
            username: "anna_moroz".to_string(),
            display_name: "Anna Moroz".to_string(),
            avatar_uuid: Some("0191a000-0000-7000-8000-0000000000b1".to_string()),
            follower_count: 42,
            is_following: true,
            is_online: true,
            last_seen_at: Some("2026-11-17T09:00:00Z".to_string()),
            account_blocked: false,
        }
    }

    #[test]
    fn recommendations_keep_the_public_canonical_and_indexing() {
        let page = resolve_people(
            &data(Route::People { query: None }, Locale::En),
            vec![person()],
        )
        .expect("people");
        assert_eq!(
            page.title,
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}People"
        );
        assert_eq!(
            page.canonical.as_deref(),
            Some("https://social.flora-s.net/people")
        );
        assert_eq!(page.robots, Robots::IndexFollow);
        assert_eq!(page.active, Active::People);
        let Body::People(body) = &page.body else {
            panic!("people body");
        };
        assert_eq!(body.found, "Found: 1");
        assert!(body.empty.is_none());
        assert_eq!(body.people.len(), 1);
        let card = &body.people[0];
        assert_eq!(card.name, "Anna Moroz");
        assert_eq!(card.handle, "@anna_moroz");
        assert_eq!(
            card.avatar_url.as_deref(),
            Some("/api/auth/avatar/0191a000-0000-7000-8000-0000000000b1?fmt=png")
        );
        assert!(card.is_online);
        assert_eq!(card.followers_label, "42 followers");
        assert!(card.is_following);
        assert_eq!(card.href, "/profile/anna_moroz");
        assert_eq!(card.open_label, "Open profile of Anna Moroz");
        assert_eq!(
            card.message_href.as_deref(),
            Some("/messages?with=0191a000-0000-7000-8000-0000000000a1&u=anna_moroz&n=Anna%20Moroz")
        );
    }

    #[test]
    fn search_keeps_the_query_and_is_not_indexed() {
        let page = resolve_people(
            &data(
                Route::People {
                    query: Some("anna".to_string()),
                },
                Locale::Ru,
            ),
            vec![person()],
        )
        .expect("people search");
        assert_eq!(page.robots, Robots::NoIndexFollow);
        assert_eq!(
            page.canonical.as_deref(),
            Some("https://social.flora-s.net/people")
        );
        let Body::People(body) = &page.body else {
            panic!("people body");
        };
        assert_eq!(body.query.as_deref(), Some("anna"));
        assert_eq!(body.found, "Найдено: 1");
        let card = &body.people[0];
        assert_eq!(card.followers_label, "42 подписчиков");
        assert_eq!(card.open_label, "Открыть профиль Anna Moroz");
    }

    #[test]
    fn an_empty_result_has_the_localized_empty_state_and_blocked_rows_hide_avatar_and_badge() {
        let empty = resolve_people(
            &data(
                Route::People {
                    query: Some("nobody".to_string()),
                },
                Locale::En,
            ),
            Vec::new(),
        )
        .expect("empty people");
        let Body::People(body) = &empty.body else {
            panic!("people body");
        };
        assert_eq!(body.found, "Found: 0");
        assert_eq!(body.empty.as_deref(), Some("Nobody matches that search"));
        assert!(body.people.is_empty());

        let mut blocked = person();
        blocked.display_name = "  ".to_string();
        blocked.avatar_uuid = Some("bad uuid/../x".to_string());
        blocked.account_blocked = true;
        blocked.is_online = true;
        let page = resolve_people(
            &data(Route::People { query: None }, Locale::Ar),
            vec![blocked],
        )
        .expect("blocked people");
        let Body::People(body) = &page.body else {
            panic!("people body");
        };
        let card = &body.people[0];
        assert_eq!(card.name, "anna_moroz");
        assert!(card.avatar_url.is_none());
        assert!(!card.is_online);
        assert!(card.account_blocked);
        assert!(card.message_href.is_none());
        assert_eq!(card.followers_label, "42 متابعين");
    }
}
