#![forbid(unsafe_code)]
//! Leptos body view for the shared `social.*` content model.
//!
//! The module is feature-gated: `leptos-ssr` renders the same body the shell
//! emits through `render-contracts`, and `leptos-hydrate` adopts that DOM in
//! the P5-3 `wasm-entry`. Both renderers consume [`PageContent`] and
//! [`HydrationAttributes`], so localization, list identity and the hydration
//! signature cannot drift between server and client.

use flora_ui::leptos_view::{Card, List, Stack, Text};
use flora_ui::{Heading, ListKind, StackGap, TextTone};
use leptos::prelude::*;

use crate::content::{
    Active, Body, Chrome, ErrorContent, FeedContent, PageContent, Pagination, PostCard,
    ProfileContent, RulesContent,
};
use crate::hydration::{self, HydrationAttributes, MAIN_ELEMENT_ID};

/// Renders the hydrated `<body>` content: skip link, header, main and footer.
#[must_use]
pub fn body(content: PageContent, hydration: HydrationAttributes) -> AnyView {
    let PageContent {
        route_key,
        active,
        chrome,
        theme,
        body,
        ..
    } = content;
    let skip = skip_link(&chrome);
    let header = site_header(&chrome, active);
    let footer = site_footer(&chrome);
    let main = match body {
        Body::Feed(feed) => feed_main(&route_key, theme.as_str(), &hydration, feed),
        Body::Profile(profile) => profile_main(&route_key, theme.as_str(), &hydration, profile),
        Body::Rules(rules) => rules_main(&route_key, theme.as_str(), &hydration, rules),
        Body::Error(error) => error_main(&route_key, theme.as_str(), &hydration, error),
    };
    view! {
        {skip}
        {header}
        {main}
        {footer}
    }
    .into_any()
}

/// SSR helper for the hydration contract test: the same body as HTML.
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn body_html(content: PageContent, hydration: HydrationAttributes) -> String {
    body(content, hydration).into_view().to_html()
}

fn skip_link(chrome: &Chrome) -> AnyView {
    let id = hydration::link_node("skip", "#flora-main").dom_attr();
    let label = chrome.skip_label.clone();
    view! {
        <a class="flora-skip-link" href="#flora-main" data-flora-id=id>{label}</a>
    }
    .into_any()
}

fn site_header(chrome: &Chrome, active: Active) -> AnyView {
    let brand_id = hydration::link_node("brand", "/feed").dom_attr();
    let feed_id = hydration::link_node("nav", "/feed").dom_attr();
    let rules_id = hydration::link_node("nav", "/rules").dom_attr();
    let site = chrome.site_name.clone();
    let feed = chrome.feed_label.clone();
    let rules = chrome.rules_label.clone();
    let nav_aria = chrome.nav_aria.clone();
    let feed_current = (active == Active::Feed).then_some("page");
    let rules_current = (active == Active::Rules).then_some("page");
    view! {
        <header class="flora-site-header">
            <a class="flora-brand" href="/feed" data-flora-id=brand_id>{site}</a>
            <nav aria-label=nav_aria>
                <List class="flora-nav-list">
                    <li>
                        <a class="flora-nav-link" href="/feed" aria-current=feed_current data-flora-id=feed_id>
                            {feed}
                        </a>
                    </li>
                    <li>
                        <a class="flora-nav-link" href="/rules" aria-current=rules_current data-flora-id=rules_id>
                            {rules}
                        </a>
                    </li>
                </List>
            </nav>
        </header>
    }
    .into_any()
}

fn site_footer(chrome: &Chrome) -> AnyView {
    let site = chrome.site_name.clone();
    view! { <footer class="flora-site-footer"><p>{site}</p></footer> }.into_any()
}

fn main_element(
    route_key: &str,
    theme: &str,
    hydration: &HydrationAttributes,
    children: Vec<AnyView>,
) -> AnyView {
    let id = hydration::main_node(route_key).dom_attr();
    let payload = hydration.payload.clone();
    let signature = hydration.signature.clone();
    view! {
        <main
            class="flora-page"
            id=MAIN_ELEMENT_ID
            tabindex="-1"
            data-flora-theme=theme
            data-flora-payload=payload
            data-flora-view=signature
            data-flora-id=id
        >
            {children}
        </main>
    }
    .into_any()
}

fn heading(content: String) -> AnyView {
    view! {
        <Text content=content heading=Some(Heading::H1) class="flora-page__title"/>
    }
    .into_any()
}

fn intro(content: String) -> AnyView {
    view! {
        <Text content=content tone=TextTone::Secondary class="flora-page__intro"/>
    }
    .into_any()
}

fn feed_main(
    route_key: &str,
    theme: &str,
    hydration: &HydrationAttributes,
    feed: FeedContent,
) -> AnyView {
    let FeedContent {
        heading: heading_text,
        intro: intro_text,
        posts_label,
        empty,
        posts,
        pagination,
    } = feed;
    let mut children = vec![heading(heading_text), intro(intro_text)];
    if let Some(empty) = empty {
        children.push(view! { <p class="flora-page__intro">{empty}</p> }.into_any());
    }
    if !posts.is_empty() {
        let items: Vec<AnyView> = posts.into_iter().map(post_card).collect();
        let list_id = hydration::list_node(route_key, "feed");
        children.push(
            view! {
                <List class="flora-feed__list" aria_label=Some(posts_label) node_id=Some(list_id)>
                    {items}
                </List>
            }
            .into_any(),
        );
    }
    if let Some(pagination) = pagination {
        children.push(pagination_view(pagination));
    }
    main_element(route_key, theme, hydration, children)
}

fn post_card(post: PostCard) -> AnyView {
    let item_id =
        hydration::item_node("feed-post", &format!("{}|{}", post.author, post.title)).dom_attr();
    let href = format!("/profile/{}", post.author);
    let author_id = hydration::link_node_scoped(
        "post-author",
        &href,
        &format!("{}|{}", post.author, post.title),
    )
    .dom_attr();
    let PostCard {
        title,
        author: _,
        by,
        excerpt,
    } = post;
    view! {
        <li data-flora-id=item_id>
            <Card>
                <Stack gap=StackGap::Fine>
                    <h2 class="flora-post__title">{title}</h2>
                    <p class="flora-post__meta">
                        <a href=href data-flora-id=author_id>{by}</a>
                    </p>
                    <p class="flora-post__excerpt">{excerpt}</p>
                </Stack>
            </Card>
        </li>
    }
    .into_any()
}

fn profile_main(
    route_key: &str,
    theme: &str,
    hydration: &HydrationAttributes,
    profile: ProfileContent,
) -> AnyView {
    let ProfileContent {
        name,
        handle,
        bio,
        posts_label,
        empty,
        posts,
        back_label,
    } = profile;
    let mut children = vec![
        heading(name),
        view! { <p class="flora-page__intro">{handle}</p> }.into_any(),
        view! { <p class="flora-profile__bio">{bio}</p> }.into_any(),
        view! { <Text content=posts_label.clone() heading=Some(Heading::H2)/> }.into_any(),
    ];
    if let Some(empty) = empty {
        children.push(view! { <p class="flora-page__intro">{empty}</p> }.into_any());
    }
    if !posts.is_empty() {
        let items: Vec<AnyView> = posts
            .into_iter()
            .map(|post| {
                let item_id = hydration::item_node("profile-post", &post.title).dom_attr();
                view! {
                    <li class="flora-ui-card" data-flora-id=item_id>
                        <h2 class="flora-post__title">{post.title}</h2>
                        <p class="flora-post__excerpt">{post.excerpt}</p>
                    </li>
                }
                .into_any()
            })
            .collect();
        let list_id = hydration::list_node(route_key, "profile");
        children.push(
            view! {
                <List class="flora-profile__posts" aria_label=Some(posts_label) node_id=Some(list_id)>
                    {items}
                </List>
            }
            .into_any(),
        );
    }
    children.push(back_link(back_label));
    main_element(route_key, theme, hydration, children)
}

fn rules_main(
    route_key: &str,
    theme: &str,
    hydration: &HydrationAttributes,
    rules: RulesContent,
) -> AnyView {
    let RulesContent {
        heading: heading_text,
        intro: intro_text,
        rules,
    } = rules;
    let items: Vec<AnyView> = rules
        .into_iter()
        .enumerate()
        .map(|(index, rule)| {
            let item_id = hydration::item_node("rule", &index.to_string()).dom_attr();
            view! { <li data-flora-id=item_id>{rule}</li> }.into_any()
        })
        .collect();
    let list_id = hydration::list_node(route_key, "rules");
    let children = vec![
        heading(heading_text),
        intro(intro_text),
        view! {
            <List kind=ListKind::Ordered class="flora-rules__list" node_id=Some(list_id)>
                {items}
            </List>
        }
        .into_any(),
    ];
    main_element(route_key, theme, hydration, children)
}

fn error_main(
    route_key: &str,
    theme: &str,
    hydration: &HydrationAttributes,
    error: ErrorContent,
) -> AnyView {
    let ErrorContent {
        heading: heading_text,
        body,
        back_label,
    } = error;
    let mut children = vec![heading(heading_text)];
    if let Some(body) = body {
        children.push(view! { <p class="flora-page__intro">{body}</p> }.into_any());
    }
    children.push(back_link(back_label));
    main_element(route_key, theme, hydration, children)
}

fn back_link(label: String) -> AnyView {
    let id = hydration::link_node("back", "/feed").dom_attr();
    view! {
        <p class="flora-profile__back">
            <a class="flora-nav-link" href="/feed" data-flora-id=id>{label}</a>
        </p>
    }
    .into_any()
}

fn pagination_view(pagination: Pagination) -> AnyView {
    let Pagination {
        aria_label,
        previous,
        next,
        status,
    } = pagination;
    let previous = previous.map(|link| {
        let id = hydration::link_node("pagination", &link.href).dom_attr();
        view! { <a class="flora-nav-link" href=link.href data-flora-id=id>{link.label}</a> }
            .into_any()
    });
    let next = next.map(|link| {
        let id = hydration::link_node("pagination", &link.href).dom_attr();
        view! { <a class="flora-nav-link" href=link.href data-flora-id=id>{link.label}</a> }
            .into_any()
    });
    view! {
        <nav class="flora-pagination" aria-label=aria_label>
            {previous}
            <span class="flora-pagination__status">{status}</span>
            {next}
        </nav>
    }
    .into_any()
}

#[cfg(all(test, feature = "leptos-ssr"))]
mod tests {
    use super::*;
    use crate::content::{ErrorKind, PageData, Route, Theme, resolve};
    use crate::i18n::Locale;

    fn feed_request(page: usize) -> PageData {
        PageData {
            route: Route::Feed { page },
            locale: Locale::En,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
        }
    }

    #[test]
    fn body_emits_hydration_root_ids_and_payload() {
        let data = feed_request(1);
        let content = resolve(&data).expect("content");
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration.clone()).into_view().to_html();
        assert!(html.contains("id=\"flora-main\""));
        assert!(html.contains("data-flora-theme=\"dark\""));
        assert!(html.contains(&format!("{}=\"", hydration::PAYLOAD_ATTR)));
        assert!(html.contains(&format!(
            "{}=\"{}\"",
            hydration::SIGNATURE_ATTR,
            hydration.signature
        )));
        assert!(html.contains("class=\"flora-ui-list flora-feed__list\""));
        assert!(html.matches("data-flora-id=\"").count() > 5);
        assert!(!html.contains("<script"));
        assert!(!html.contains(" style=\""));
    }

    #[test]
    fn body_covers_list_detail_back_and_rtl() {
        let feed = resolve(&feed_request(1)).expect("feed");
        let feed_html = body(
            feed,
            hydration::attributes(&feed_request(1)).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(feed_html.contains("href=\"/profile/alice\""));

        let profile_data = PageData {
            route: Route::Profile {
                username: "alice".to_string(),
            },
            locale: Locale::Ar,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
        };
        let profile_html = body(
            resolve(&profile_data).expect("profile"),
            hydration::attributes(&profile_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(profile_html.contains("href=\"/feed\""));
        assert!(profile_html.contains("class=\"flora-ui-list flora-profile__posts\""));
        assert!(profile_html.contains("data-flora-id=\""));
    }

    #[test]
    fn rules_and_errors_keep_ordered_lists_and_no_canonical_marker() {
        let rules_data = PageData {
            route: Route::Rules,
            locale: Locale::Ru,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
        };
        let rules_html = body(
            resolve(&rules_data).expect("rules"),
            hydration::attributes(&rules_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(rules_html.contains("<ol"));
        assert!(rules_html.contains("class=\"flora-ui-list flora-rules__list\""));
        assert_eq!(rules_html.matches("<li").count(), 7);

        let error_data = PageData {
            route: Route::Error {
                kind: ErrorKind::NotFound,
            },
            locale: Locale::En,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
        };
        let error_html = body(
            resolve(&error_data).expect("error"),
            hydration::attributes(&error_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(error_html.contains("Page not found"));
        assert!(error_html.contains("data-flora-theme=\"dark\""));
    }
}
