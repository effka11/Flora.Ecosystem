#![forbid(unsafe_code)]
//! Leptos body view for the shared `social.*` content model.
//!
//! The module is feature-gated: `leptos-ssr` renders the same body the shell
//! emits through `render-contracts`, and `leptos-hydrate` adopts that DOM in
//! the P5-3 `wasm-entry`. Both renderers consume [`PageContent`] and
//! [`HydrationAttributes`], so localization, list identity and the hydration
//! signature cannot drift between server and client.

#[cfg(feature = "leptos-ssr")]
use flora_ui::leptos_view::Textarea;
use flora_ui::leptos_view::{
    Avatar, Button, Card, EmptyState, Field, Form, HiddenInput, List, Stack, Text,
};
use flora_ui::{
    ButtonType, ButtonVariant, FormMethod, Heading, InputType, ListKind, StackGap, TextTone,
};
use leptos::prelude::*;

use crate::content::{
    AccountChrome, Active, Body, Chrome, ErrorContent, FEED_HREF, FeedContent, LOGIN_HREF,
    LOGOUT_ACTION, LoginContent, NOTIFICATIONS_EMPTY_ID, NOTIFICATIONS_HREF, NOTIFICATIONS_LIST_ID,
    NOTIFICATIONS_STATUS_ID, NOTIFICATIONS_UNREAD_ID, NotificationsContent, PEOPLE_HREF,
    PROFILE_HREF, PageContent, Pagination, PeopleContent, PersonCard, PostCard, ProfileContent,
    ProfileOwnContent, ProfilePost, RULES_HREF, RulesContent, SETTINGS_HREF,
};
#[cfg(feature = "leptos-ssr")]
use crate::content::{
    ComposeContent, SettingsContent, SettingsField, SettingsFieldKind, SettingsForm,
};
use crate::hydration::{self, HydrationAttributes, MAIN_ELEMENT_ID};

/// Renders the hydrated `<body>` content: skip link, header, main and footer.
///
/// SSR renders this whole body; the P5-3 client entry adopts only [`main_body`],
/// the same children the main element is built from, so the router can hydrate a
/// swapped `<main>` without a second view definition.
#[must_use]
pub fn body(content: PageContent, hydration: HydrationAttributes) -> AnyView {
    let chrome = content.chrome.clone();
    let active = content.active;
    let account = content.account.clone();
    let route_key = content.route_key.clone();
    let theme = content.theme;
    let trellis = TrellisSurface::of(&content.body);
    let main = main_element(
        &route_key,
        theme.as_str(),
        &hydration,
        main_body(content),
        trellis,
    );
    let skip = skip_link(&chrome);
    let header = site_header(&chrome, active, account.as_ref());
    let footer = site_footer(&chrome);
    view! {
        {skip}
        {header}
        {main}
        {footer}
    }
    .into_any()
}

/// Children of the hydration root `<main>`.
///
/// This is the unit the client router adopts after it replaces `<main>`: the
/// initial body hydration and every route transition use the same view, so the
/// served DOM and the hydrated DOM cannot drift.
#[must_use]
pub fn main_body(content: PageContent) -> Vec<AnyView> {
    let PageContent {
        route_key, body, ..
    } = content;
    match body {
        Body::Feed(feed) => feed_children(&route_key, feed),
        Body::Profile(profile) => profile_children(&route_key, profile),
        Body::ProfileOwn(profile) => profile_own_children(&route_key, profile),
        // `/settings` is SSR-only and never carries a hydration payload, so the
        // settings view is not linked into the wasm route-group artifact.
        #[cfg(feature = "leptos-ssr")]
        Body::Settings(settings) => settings_children(*settings),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::Settings(_) => Vec::new(),
        #[cfg(feature = "leptos-ssr")]
        Body::Compose(compose) => compose_children(compose),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::Compose(_) => Vec::new(),
        Body::People(people) => people_children(&route_key, people),
        Body::Notifications(notifications) => notifications_children(&route_key, notifications),
        Body::Rules(rules) => rules_children(&route_key, rules),
        Body::Login(login) => login_children(login),
        Body::Error(error) => error_children(error),
    }
}

/// SSR helper for the hydration contract test: the same body as HTML.
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn body_html(content: PageContent, hydration: HydrationAttributes) -> String {
    body(content, hydration).into_view().to_html()
}

/// SSR helper for the router hydration contract: `<main>` children as HTML.
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn main_body_html(content: PageContent) -> String {
    main_body(content).into_view().to_html()
}

fn skip_link(chrome: &Chrome) -> AnyView {
    let id = hydration::link_node("skip", "#flora-main").dom_attr();
    let label = chrome.skip_label.clone();
    view! {
        <a class="flora-skip-link" href="#flora-main" data-flora-id=id>{label}</a>
    }
    .into_any()
}

fn site_header(chrome: &Chrome, active: Active, account: Option<&AccountChrome>) -> AnyView {
    let brand_id = hydration::link_node("brand", FEED_HREF).dom_attr();
    let feed_id = hydration::link_node("nav", FEED_HREF).dom_attr();
    let people_id = hydration::link_node("nav", PEOPLE_HREF).dom_attr();
    let profile_id = hydration::link_node("nav", PROFILE_HREF).dom_attr();
    let notifications_id = hydration::link_node("nav", NOTIFICATIONS_HREF).dom_attr();
    let rules_id = hydration::link_node("nav", RULES_HREF).dom_attr();
    let site = chrome.site_name.clone();
    let feed = chrome.feed_label.clone();
    let people = chrome.people_label.clone();
    let profile = chrome.profile_label.clone();
    let notifications = chrome.notifications_label.clone();
    let rules = chrome.rules_label.clone();
    let nav_aria = chrome.nav_aria.clone();
    let feed_current = (active == Active::Feed).then_some("page");
    let people_current = (active == Active::People).then_some("page");
    let profile_current = (active == Active::ProfileOwn).then_some("page");
    let notifications_current = (active == Active::Notifications).then_some("page");
    let rules_current = (active == Active::Rules).then_some("page");
    // Own profile and notifications are authenticated Tier 1 routes: a
    // signed-out browser gets no dead primary-navigation entry.
    let profile_link = account.is_some().then(|| {
        view! {
            <li>
                <a class="flora-nav-link" href=PROFILE_HREF aria-current=profile_current data-flora-id=profile_id>
                    {profile}
                </a>
            </li>
        }
        .into_any()
    });
    let notifications_link = account.is_some().then(|| {
        view! {
            <li>
                <a class="flora-nav-link" href=NOTIFICATIONS_HREF aria-current=notifications_current data-flora-id=notifications_id>
                    {notifications}
                </a>
            </li>
        }
        .into_any()
    });
    let account = account_area(chrome, account);
    view! {
        <header class="flora-site-header">
            <a class="flora-brand" href=FEED_HREF data-flora-id=brand_id>{site}</a>
            <nav aria-label=nav_aria>
                <List class="flora-nav-list">
                    <li>
                        <a class="flora-nav-link" href=FEED_HREF aria-current=feed_current data-flora-id=feed_id>
                            {feed}
                        </a>
                    </li>
                    <li>
                        <a class="flora-nav-link" href=PEOPLE_HREF aria-current=people_current data-flora-id=people_id>
                            {people}
                        </a>
                    </li>
                    {profile_link}
                    {notifications_link}
                    <li>
                        <a class="flora-nav-link" href=RULES_HREF aria-current=rules_current data-flora-id=rules_id>
                            {rules}
                        </a>
                    </li>
                </List>
            </nav>
            {account}
        </header>
    }
    .into_any()
}

/// Signed-in logout form or the signed-out sign-in link.
///
/// The header is server markup and is not hydrated, so the CSRF value stays in
/// the rendered DOM and never enters the hydration payload.
fn account_area(chrome: &Chrome, account: Option<&AccountChrome>) -> AnyView {
    match account {
        Some(state) => {
            let csrf = state.csrf_token.clone();
            let label = chrome.logout_label.clone();
            let aria = chrome.logout_label.clone();
            view! {
                <div class="flora-account">
                    <Form action=LOGOUT_ACTION method=FormMethod::Post aria_label=Some(aria)>
                        <HiddenInput name="__flora_csrf" value=csrf/>
                        <Button
                            label=label
                            variant=ButtonVariant::Secondary
                            button_type=ButtonType::Submit
                        />
                    </Form>
                </div>
            }
            .into_any()
        }
        None => {
            let label = chrome.sign_in_label.clone();
            let id = hydration::link_node("account", LOGIN_HREF).dom_attr();
            view! {
                <div class="flora-account">
                    <a class="flora-nav-link" href=LOGIN_HREF data-flora-id=id>{label}</a>
                </div>
            }
            .into_any()
        }
    }
}

fn site_footer(chrome: &Chrome) -> AnyView {
    let site = chrome.site_name.clone();
    view! { <footer class="flora-site-footer"><p>{site}</p></footer> }.into_any()
}

/// Web surface laid out by the client trellis.
///
/// The generated box classes only resolve inside the matching scope class on
/// `<main>`, so every laid-out surface selects exactly one scope and every
/// other surface keeps the plain page class.
#[derive(Clone, Copy)]
enum TrellisSurface {
    /// No authored layout: the plain shared page.
    Plain,
    /// `/feed` pilot (wave 152).
    Feed,
    /// `/rules` (wave 153).
    Rules,
    /// `/profile/{username}` (wave 153b).
    ProfileUsername,
}

impl TrellisSurface {
    fn of(body: &Body) -> Self {
        match body {
            Body::Feed(_) => Self::Feed,
            Body::Rules(_) => Self::Rules,
            Body::Profile(_) => Self::ProfileUsername,
            _ => Self::Plain,
        }
    }

    const fn class(self) -> &'static str {
        match self {
            Self::Plain => "flora-page",
            Self::Feed => "flora-page flora-trellis-web-feed",
            Self::Rules => "flora-page flora-trellis-web-rules",
            Self::ProfileUsername => "flora-page flora-trellis-web-profile_username",
        }
    }
}

fn main_element(
    route_key: &str,
    theme: &str,
    hydration: &HydrationAttributes,
    children: Vec<AnyView>,
    trellis: TrellisSurface,
) -> AnyView {
    let id = hydration::main_node(route_key).dom_attr();
    let class = trellis.class();
    // An SSR-only route carries no payload/signature: the router then treats a
    // click as a native navigation instead of adopting a root it cannot hydrate.
    let hydratable = hydration.hydratable();
    let payload = hydratable.then(|| hydration.payload.clone());
    let signature = hydratable.then(|| hydration.signature.clone());
    view! {
        <main
            class=class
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

/// Feed pilot H1: the shared title plus its generated trellis box class.
fn feed_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-feed-title"
        />
    }
    .into_any()
}

/// Feed pilot intro: the shared intro plus its generated trellis box class.
fn feed_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-feed-intro"
        />
    }
    .into_any()
}

fn feed_children(route_key: &str, feed: FeedContent) -> Vec<AnyView> {
    let FeedContent {
        heading: heading_text,
        intro: intro_text,
        posts_label,
        empty,
        posts,
        pagination,
        compose,
    } = feed;
    let mut children = vec![feed_heading(heading_text), feed_intro(intro_text)];
    match compose {
        Some(compose) => {
            let compose_id = hydration::link_node("feed-compose", &compose.href).dom_attr();
            children.push(
                view! {
                    <p class="flora-profile__links flora-trellis-web-feed-compose">
                        <a href=compose.href data-flora-id=compose_id>{compose.label}</a>
                    </p>
                }
                .into_any(),
            );
        }
        // The declared trellis compose box keeps its grid row in the signed-out
        // state, so the /feed geometry is identical for both session states.
        None => children.push(
            view! {
                <p
                    class="flora-profile__links flora-trellis-web-feed-compose"
                    aria-hidden="true"
                ></p>
            }
            .into_any(),
        ),
    }
    if let Some(empty) = empty {
        children.push(view! { <EmptyState title=empty/> }.into_any());
    }
    if !posts.is_empty() {
        let items: Vec<AnyView> = posts.into_iter().map(post_card).collect();
        let list_id = hydration::list_node(route_key, "feed");
        children.push(
            view! {
                <List
                    class="flora-feed__list flora-trellis-web-feed-list"
                    aria_label=Some(posts_label)
                    node_id=Some(list_id)
                >
                    {items}
                </List>
            }
            .into_any(),
        );
    }
    if let Some(pagination) = pagination {
        children.push(pagination_view(pagination));
    }
    children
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
        <li class="flora-trellis-web-feed-post" data-flora-id=item_id>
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

fn profile_children(route_key: &str, profile: ProfileContent) -> Vec<AnyView> {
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
        view! {
            <div class="flora-trellis-web-profile_username-avatar">
                <Avatar display_name=name.clone() initials=avatar_initials(&name)/>
            </div>
        }
        .into_any(),
        view! {
            <Text
                content=name
                heading=Some(Heading::H1)
                class="flora-page__title flora-trellis-web-profile_username-title"
            />
        }
        .into_any(),
        view! {
            <p class="flora-page__intro flora-trellis-web-profile_username-handle">{handle}</p>
        }
        .into_any(),
        view! {
            <p class="flora-profile__bio flora-trellis-web-profile_username-bio">{bio}</p>
        }
        .into_any(),
        view! {
            <Text
                content=posts_label.clone()
                heading=Some(Heading::H2)
                class="flora-trellis-web-profile_username-posts_heading"
            />
        }
        .into_any(),
    ];
    if let Some(empty) = empty {
        children.push(view! { <EmptyState title=empty/> }.into_any());
    }
    // The authored profile layout keeps a list row even when a profile has no
    // posts, so the public surface renders an empty list instead of omitting it.
    if let Some(list) = profile_posts_list(
        route_key,
        "profile",
        posts_label,
        posts,
        "flora-trellis-web-profile_username-list",
        "flora-trellis-web-profile_username-profile_post",
        true,
    ) {
        children.push(list);
    }
    children.push(profile_back_link(back_label));
    children
}

fn profile_own_children(route_key: &str, profile: ProfileOwnContent) -> Vec<AnyView> {
    let ProfileOwnContent {
        name,
        handle,
        bio,
        posts_label,
        empty,
        posts,
        public_label,
        public_href,
        people_label,
        settings_label,
        back_label,
    } = profile;
    let mut children = vec![
        view! { <Avatar display_name=name.clone() initials=avatar_initials(&name)/> }.into_any(),
        heading(name),
        view! { <p class="flora-page__intro">{handle}</p> }.into_any(),
        view! { <p class="flora-profile__bio">{bio}</p> }.into_any(),
        view! { <Text content=posts_label.clone() heading=Some(Heading::H2)/> }.into_any(),
    ];
    if let Some(empty) = empty {
        children.push(view! { <EmptyState title=empty/> }.into_any());
    }
    if let Some(list) =
        profile_posts_list(route_key, "profile-own", posts_label, posts, "", "", false)
    {
        children.push(list);
    }
    let public_id = hydration::link_node("profile-own-public", &public_href).dom_attr();
    let people_id = hydration::link_node("profile-own-people", PEOPLE_HREF).dom_attr();
    let settings_id = hydration::link_node("profile-own-settings", SETTINGS_HREF).dom_attr();
    children.push(
        view! {
            <p class="flora-profile__links">
                <a href=public_href data-flora-id=public_id>{public_label}</a>
                " "
                <a href=PEOPLE_HREF data-flora-id=people_id>{people_label}</a>
                " "
                <a href=SETTINGS_HREF data-flora-id=settings_id>{settings_label}</a>
            </p>
        }
        .into_any(),
    );
    children.push(back_link(back_label));
    children
}

/// Profile post list; `None` when the profile has no posts and `required` is
/// false. `list_class` and `item_class` carry generated trellis box classes for
/// the public profile; the own profile passes empty strings.
fn profile_posts_list(
    route_key: &str,
    kind: &str,
    label: String,
    posts: Vec<ProfilePost>,
    list_class: &str,
    item_class: &str,
    required: bool,
) -> Option<AnyView> {
    if posts.is_empty() && !required {
        return None;
    }
    let items: Vec<AnyView> = posts
        .into_iter()
        .map(|post| {
            let item_id = hydration::item_node("profile-post", &post.title).dom_attr();
            let class = if item_class.is_empty() {
                "flora-ui-card".to_string()
            } else {
                format!("flora-ui-card {item_class}")
            };
            view! {
                <li class=class data-flora-id=item_id>
                    <h2 class="flora-post__title">{post.title}</h2>
                    <p class="flora-post__excerpt">{post.excerpt}</p>
                </li>
            }
            .into_any()
        })
        .collect();
    let list_id = hydration::list_node(route_key, kind);
    let class = if list_class.is_empty() {
        "flora-profile__posts".to_string()
    } else {
        format!("flora-profile__posts {list_class}")
    };
    Some(
        view! {
            <List class=class aria_label=Some(label) node_id=Some(list_id)>
                {items}
            </List>
        }
        .into_any(),
    )
}

/// Public profile back link: the shared paragraph plus its generated box class.
fn profile_back_link(label: String) -> AnyView {
    let id = hydration::link_node("back", FEED_HREF).dom_attr();
    view! {
        <p class="flora-profile__back flora-trellis-web-profile_username-back">
            <a class="flora-nav-link" href=FEED_HREF data-flora-id=id>{label}</a>
        </p>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_children(settings: SettingsContent) -> Vec<AnyView> {
    let SettingsContent {
        heading: heading_text,
        intro: intro_text,
        security_heading,
        security_intro,
        error,
        notice,
        action,
        csrf_token,
        setup,
        enrollment,
        disable,
        back_label,
    } = settings;
    let mut children = vec![heading(heading_text), intro(intro_text)];
    if let Some(error) = error {
        children.push(view! { <p class="flora-form__error" role="alert">{error}</p> }.into_any());
    }
    if let Some(notice) = notice {
        children
            .push(view! { <p class="flora-form__notice" role="status">{notice}</p> }.into_any());
    }
    children.push(view! { <Text content=security_heading heading=Some(Heading::H2)/> }.into_any());
    children.push(intro(security_intro));
    children.push(settings_form_view("setup", setup, &csrf_token, &action));
    if let Some(enrollment) = enrollment {
        let intro_text = enrollment.intro.clone();
        let secret_label = enrollment.secret_label.clone();
        let secret = enrollment.secret.clone();
        let uri_label = enrollment.uri_label.clone();
        let uri = enrollment.uri.clone();
        let enable = enrollment.enable;
        children.push(intro(intro_text));
        children.push(
            view! {
                <p class="flora-post__meta">{secret_label}</p>
                <p><code class="flora-settings__secret">{secret}</code></p>
                <p class="flora-post__meta">{uri_label}</p>
                <p><code class="flora-settings__secret">{uri}</code></p>
            }
            .into_any(),
        );
        children.push(settings_form_view("enable", enable, &csrf_token, &action));
    }
    children.push(settings_form_view("disable", disable, &csrf_token, &action));
    let back_id = hydration::link_node("settings-back", PROFILE_HREF).dom_attr();
    children.push(
        view! {
            <p class="flora-profile__back">
                <a class="flora-nav-link" href=PROFILE_HREF data-flora-id=back_id>{back_label}</a>
            </p>
        }
        .into_any(),
    );
    children
}

#[cfg(feature = "leptos-ssr")]
fn settings_form_view(key: &str, form: SettingsForm, csrf_token: &str, action: &str) -> AnyView {
    let SettingsForm {
        legend,
        form_id,
        form_token,
        fields,
        submit_label,
    } = form;
    let mut form_children: Vec<AnyView> = vec![
        view! { <HiddenInput name="__flora_form_id" value=form_id.clone()/> }.into_any(),
        view! { <HiddenInput name="__flora_form_token" value=form_token/> }.into_any(),
        view! { <HiddenInput name="__flora_csrf" value=csrf_token.to_string()/> }.into_any(),
        // Must stay empty; the shell rejects a filled honeypot (P0-D11).
        view! { <HiddenInput name="__flora_website" value=""/> }.into_any(),
    ];
    for field in fields {
        let SettingsField {
            name,
            label,
            kind,
            hint,
            autocomplete,
        } = field;
        let id = format!("{form_id}-{name}");
        let input = match kind {
            SettingsFieldKind::Password => view! {
                <Field
                    id=id
                    name=name
                    label=label
                    kind=InputType::Password
                    hint=hint
                    required=true
                    autocomplete=autocomplete
                />
            }
            .into_any(),
            SettingsFieldKind::Text => view! {
                <Field
                    id=id
                    name=name
                    label=label
                    hint=hint
                    required=true
                    autocomplete=autocomplete
                />
            }
            .into_any(),
        };
        form_children.push(input);
    }
    form_children
        .push(view! { <Button label=submit_label button_type=ButtonType::Submit/> }.into_any());
    let section_id = hydration::item_node("settings-form", key).dom_attr();
    view! {
        <section class="flora-settings__section" data-flora-id=section_id>
            <Text content=legend.clone() heading=Some(Heading::H3)/>
            <Form action=action.to_string() method=FormMethod::Post aria_label=Some(legend)>
                {form_children}
            </Form>
        </section>
    }
    .into_any()
}

fn people_children(route_key: &str, people: PeopleContent) -> Vec<AnyView> {
    let PeopleContent {
        heading: heading_text,
        intro: intro_text,
        search_label,
        search_hint,
        submit_label,
        clear_label,
        query,
        found,
        results_label,
        empty,
        people,
    } = people;
    let field_node = hydration::item_node("people-search", route_key);
    let has_query = query.is_some();
    let search = view! {
        <Field
            id="people-q"
            name="q"
            label=search_label
            kind=InputType::Search
            value=query
            hint=Some(search_hint)
            node_id=Some(field_node)
        />
    }
    .into_any();
    let submit = view! { <Button label=submit_label button_type=ButtonType::Submit/> }.into_any();
    let mut children = vec![
        heading(heading_text),
        intro(intro_text),
        view! {
            <Form action=PEOPLE_HREF method=FormMethod::Get>
                {search}
                {submit}
            </Form>
        }
        .into_any(),
    ];
    if has_query {
        let clear_id = hydration::link_node("people-clear", PEOPLE_HREF).dom_attr();
        children.push(
            view! {
                <p class="flora-people__clear">
                    <a class="flora-nav-link" href=PEOPLE_HREF data-flora-id=clear_id>{clear_label}</a>
                </p>
            }
            .into_any(),
        );
    }
    children.push(view! { <p class="flora-page__intro">{found}</p> }.into_any());
    if let Some(empty) = empty {
        children.push(view! { <EmptyState title=empty/> }.into_any());
    }
    if !people.is_empty() {
        let items: Vec<AnyView> = people.into_iter().map(person_card).collect();
        let list_id = hydration::list_node(route_key, "people");
        children.push(
            view! {
                <List class="flora-people__list" aria_label=Some(results_label) node_id=Some(list_id)>
                    {items}
                </List>
            }
            .into_any(),
        );
    }
    children
}

/// Uppercases the first character of up to two whitespace-separated words.
fn avatar_initials(name: &str) -> Option<String> {
    let mut words = name.split_whitespace();
    let first = words.next()?.chars().next()?;
    let mut initials = String::with_capacity(8);
    initials.extend(first.to_uppercase());
    if let Some(second) = words.next().and_then(|word| word.chars().next()) {
        initials.extend(second.to_uppercase());
    }
    Some(initials)
}

fn person_card(person: PersonCard) -> AnyView {
    let handle = person.handle.clone();
    let item_id = hydration::item_node("person", &handle).dom_attr();
    let link_id = hydration::link_node_scoped("person-profile", &person.href, &handle).dom_attr();
    let initials = avatar_initials(&person.name);
    view! {
        <li data-flora-id=item_id>
            <Card>
                <Stack gap=StackGap::Fine>
                    <Avatar display_name=person.name.clone() initials=initials/>
                    <h2 class="flora-post__title">{person.name}</h2>
                    <p class="flora-post__meta">{handle}</p>
                    <p class="flora-post__excerpt">{person.bio}</p>
                    <p>
                        <a href=person.href data-flora-id=link_id>{person.open_label}</a>
                    </p>
                </Stack>
            </Card>
        </li>
    }
    .into_any()
}

fn notifications_children(_route_key: &str, notifications: NotificationsContent) -> Vec<AnyView> {
    let NotificationsContent {
        heading: heading_text,
        intro: intro_text,
        list_label,
        empty_label,
        unread_count,
        unread_label,
        unread_template,
        refresh_error,
        items,
    } = notifications;
    let is_empty = items.is_empty();
    let mut children = vec![heading(heading_text), intro(intro_text)];
    children.push(
        view! {
            <p id=NOTIFICATIONS_UNREAD_ID
                class="flora-notifications__unread"
                data-flora-unread-template=unread_template
                hidden=unread_count == 0>
                {unread_label}
            </p>
        }
        .into_any(),
    );
    let rows: Vec<AnyView> = items
        .into_iter()
        .map(|item| {
            let unread = if item.unread { "true" } else { "false" };
            view! {
                <li class="flora-notifications__item"
                    data-flora-notification=item.uuid
                    data-flora-unread=unread>
                    <p class="flora-post__title">{item.text}</p>
                </li>
            }
            .into_any()
        })
        .collect();
    // The live refresh replaces this list's children in place; the ids and the
    // row attributes are its only contract with the SSR markup.
    children.push(
        view! {
            <ul id=NOTIFICATIONS_LIST_ID
                class="flora-notifications__list"
                aria-label=list_label
                aria-live="polite"
                data-flora-label-error=refresh_error>
                {rows}
            </ul>
        }
        .into_any(),
    );
    children.push(
        view! {
            <p id=NOTIFICATIONS_EMPTY_ID class="flora-notifications__empty" hidden=!is_empty>
                {empty_label}
            </p>
        }
        .into_any(),
    );
    children.push(
        view! {
            <p id=NOTIFICATIONS_STATUS_ID
                class="flora-notifications__status"
                role="status"
                hidden=true></p>
        }
        .into_any(),
    );
    children
}

/// Rules page H1: the shared title plus its generated trellis box class.
fn rules_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-rules-title"
        />
    }
    .into_any()
}

/// Rules page intro: the shared intro plus its generated trellis box class.
fn rules_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-rules-intro"
        />
    }
    .into_any()
}

fn rules_children(route_key: &str, rules: RulesContent) -> Vec<AnyView> {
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
            view! { <li class="flora-trellis-web-rules-rule" data-flora-id=item_id>{rule}</li> }
                .into_any()
        })
        .collect();
    let list_id = hydration::list_node(route_key, "rules");
    let children = vec![
        rules_heading(heading_text),
        rules_intro(intro_text),
        view! {
            <List
                kind=ListKind::Ordered
                class="flora-rules__list flora-trellis-web-rules-list"
                node_id=Some(list_id)
            >
                {items}
            </List>
        }
        .into_any(),
    ];
    children
}

#[cfg(feature = "leptos-ssr")]
fn compose_children(compose: ComposeContent) -> Vec<AnyView> {
    let ComposeContent {
        heading: heading_text,
        intro,
        label,
        hint,
        submit_label,
        cancel_label,
        max_length,
        value,
        error,
        action,
        form_id,
        form_token,
        csrf_token,
    } = compose;
    let form_label = label.clone();
    vec![
        heading(heading_text),
        view! { <p class="flora-page__intro">{intro}</p> }.into_any(),
        view! {
            <Form action=action method=FormMethod::Post aria_label=Some(form_label)>
                <HiddenInput name="__flora_form_id" value=form_id/>
                <HiddenInput name="__flora_form_token" value=form_token/>
                <HiddenInput name="__flora_csrf" value=csrf_token/>
                <HiddenInput name="__flora_website" value=""/>
                <Textarea
                    id="compose-content"
                    name="content"
                    label=label.clone()
                    value=Some(value)
                    rows=8
                    max_length=Some(u32::try_from(max_length).unwrap_or(u32::MAX))
                    required=true
                    hint=Some(hint)
                    error=error
                />
                <div class="flora-ui-form__actions">
                    <Button label=submit_label button_type=ButtonType::Submit/>
                </div>
            </Form>
        }
        .into_any(),
        view! {
            <p class="flora-profile__links">
                <a href=FEED_HREF>{cancel_label}</a>
            </p>
        }
        .into_any(),
    ]
}

fn login_children(login: LoginContent) -> Vec<AnyView> {
    let LoginContent {
        heading: heading_text,
        form_label,
        intro: intro_text,
        identifier_label,
        identifier_hint,
        password_label,
        two_factor_label,
        two_factor_hint,
        submit_label,
        error,
        action,
        form_id,
        form_token,
        csrf_token,
        two_factor,
    } = login;
    let mut children = vec![heading(heading_text), intro(intro_text)];
    if let Some(error) = error {
        children.push(view! { <p class="flora-form__error" role="alert">{error}</p> }.into_any());
    }
    let mut form_children: Vec<AnyView> = vec![
        view! { <HiddenInput name="__flora_form_id" value=form_id/> }.into_any(),
        view! { <HiddenInput name="__flora_form_token" value=form_token/> }.into_any(),
        view! { <HiddenInput name="__flora_csrf" value=csrf_token/> }.into_any(),
        // Must stay empty; the shell rejects a filled honeypot (P0-D11).
        view! { <HiddenInput name="__flora_website" value=""/> }.into_any(),
        view! {
            <Field
                id="login-identifier"
                name="identifier"
                label=identifier_label
                hint=Some(identifier_hint)
                required=true
                autocomplete=Some("username".to_string())
            />
        }
        .into_any(),
        view! {
            <Field
                id="login-password"
                name="password"
                label=password_label
                kind=InputType::Password
                required=true
                autocomplete=Some("current-password".to_string())
            />
        }
        .into_any(),
    ];
    if two_factor {
        form_children.push(
            view! {
                <Field
                    id="login-two-factor"
                    name="two_factor_code"
                    label=two_factor_label
                    hint=Some(two_factor_hint)
                    required=true
                    autocomplete=Some("one-time-code".to_string())
                />
            }
            .into_any(),
        );
    }
    form_children
        .push(view! { <Button label=submit_label button_type=ButtonType::Submit/> }.into_any());
    children.push(
        view! {
            <Form action=action method=FormMethod::Post aria_label=Some(form_label)>
                {form_children}
            </Form>
        }
        .into_any(),
    );
    children
}

fn error_children(error: ErrorContent) -> Vec<AnyView> {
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
    children
}

fn back_link(label: String) -> AnyView {
    let id = hydration::link_node("back", FEED_HREF).dom_attr();
    view! {
        <p class="flora-profile__back">
            <a class="flora-nav-link" href=FEED_HREF data-flora-id=id>{label}</a>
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
        view! { <a class="flora-nav-link" href=link.href rel="prev" data-flora-id=id>{link.label}</a> }
            .into_any()
    });
    let next = next.map(|link| {
        let id = hydration::link_node("pagination", &link.href).dom_attr();
        view! { <a class="flora-nav-link" href=link.href rel="next" data-flora-id=id>{link.label}</a> }
            .into_any()
    });
    view! {
        <nav class="flora-pagination flora-trellis-web-feed-pagination" aria-label=aria_label>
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
    use crate::content::{
        AccountRender, EnrollmentRender, ErrorKind, LoginErrorKind, LoginRender, NotificationRow,
        NotificationsRender, PageData, Route, SettingsErrorKind, SettingsFormRender,
        SettingsRender, Theme, resolve,
    };
    use crate::i18n::Locale;

    fn feed_request(page: usize) -> PageData {
        PageData {
            route: Route::Feed { page },
            locale: Locale::En,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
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
        assert!(
            html.contains("class=\"flora-ui-list flora-feed__list flora-trellis-web-feed-list\"")
        );
        assert!(html.contains("class=\"flora-trellis-web-feed-post\""));
        assert!(html.matches("data-flora-id=\"").count() > 5);
        assert!(!html.contains("<script"));
        assert!(!html.contains(" style=\""));
    }

    #[test]
    fn feed_body_carries_the_trellis_web_pilot_classes() {
        let mut data = feed_request(1);
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        let content = resolve(&data).expect("content");
        let Body::Feed(feed) = &content.body else {
            panic!("feed body");
        };
        let expected_posts = feed.posts.len();
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration).into_view().to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-feed\""));
        for class in [
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-feed-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-feed-intro",
            "flora-profile__links flora-trellis-web-feed-compose",
            "flora-ui-list flora-feed__list flora-trellis-web-feed-list",
            "class=\"flora-trellis-web-feed-post\"",
            "flora-pagination flora-trellis-web-feed-pagination",
        ] {
            assert!(html.contains(class), "missing pilot class {class}");
        }
        assert_eq!(
            html.matches("class=\"flora-trellis-web-feed-post\"")
                .count(),
            expected_posts,
            "one generated box class per rendered post"
        );
    }

    #[test]
    fn other_surfaces_stay_outside_the_feed_trellis_scope() {
        for route in [
            Route::Profile {
                username: "alice".to_string(),
            },
            Route::People { query: None },
            Route::Rules,
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-feed"),
                "{} must not carry the feed pilot scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn rules_body_carries_the_trellis_web_rules_classes() {
        let mut data = feed_request(1);
        data.route = Route::Rules;
        let content = resolve(&data).expect("content");
        let Body::Rules(rules) = &content.body else {
            panic!("rules body");
        };
        let expected_rules = rules.rules.len();
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration).into_view().to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-rules\""));
        for class in [
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-rules-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-rules-intro",
            "flora-ui-list flora-rules__list flora-trellis-web-rules-list",
        ] {
            assert!(html.contains(class), "missing rules class {class}");
        }
        assert_eq!(
            html.matches("class=\"flora-trellis-web-rules-rule\"")
                .count(),
            expected_rules,
            "one generated box class per rendered rule"
        );
    }

    #[test]
    fn profile_body_carries_the_trellis_web_profile_username_classes() {
        let mut data = feed_request(1);
        data.route = Route::Profile {
            username: "alice".to_string(),
        };
        let content = resolve(&data).expect("content");
        let Body::Profile(profile) = &content.body else {
            panic!("profile body");
        };
        let expected_posts = profile.posts.len();
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration).into_view().to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-profile_username\""));
        for class in [
            "flora-trellis-web-profile_username-avatar",
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-profile_username-title",
            "flora-page__intro flora-trellis-web-profile_username-handle",
            "flora-profile__bio flora-trellis-web-profile_username-bio",
            "flora-ui-text flora-ui-text--primary flora-trellis-web-profile_username-posts_heading",
            "flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list",
            "flora-profile__back flora-trellis-web-profile_username-back",
        ] {
            assert!(html.contains(class), "missing profile class {class}");
        }
        assert_eq!(
            html.matches("class=\"flora-ui-card flora-trellis-web-profile_username-profile_post\"")
                .count(),
            expected_posts,
            "one generated box class per rendered profile post"
        );
    }

    #[test]
    fn non_profile_surfaces_stay_outside_the_profile_username_trellis_scope() {
        for route in [
            Route::Feed { page: 1 },
            Route::Rules,
            Route::People { query: None },
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-profile_username"),
                "{} must not carry the profile trellis scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn non_rules_surfaces_stay_outside_the_rules_trellis_scope() {
        for route in [
            Route::Feed { page: 1 },
            Route::Profile {
                username: "alice".to_string(),
            },
            Route::People { query: None },
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-rules"),
                "{} must not carry the rules trellis scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn body_wraps_the_router_hydration_root() {
        // The client router adopts `main_body` after replacing `<main>`; the
        // served main must be exactly that view, or every route transition
        // could hydrate against a drifted subtree.
        for data in [
            feed_request(1),
            PageData {
                route: Route::Profile {
                    username: "alice".to_string(),
                },
                locale: Locale::En,
                origin: "https://social.flora-s.net".to_string(),
                theme: Theme::Dark,
                login: None,
                account: None,
                settings: None,
                compose: None,
                notifications: None,
            },
            PageData {
                route: Route::Rules,
                locale: Locale::Ar,
                origin: "https://social.flora-s.net".to_string(),
                theme: Theme::Dark,
                login: None,
                account: None,
                settings: None,
                compose: None,
                notifications: None,
            },
            PageData {
                route: Route::ProfileOwn,
                locale: Locale::En,
                origin: "https://social.flora-s.net".to_string(),
                theme: Theme::Dark,
                login: None,
                account: Some(AccountRender {
                    csrf_token: "csrf-value".to_string(),
                }),
                settings: None,
                compose: None,
                notifications: None,
            },
        ] {
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let children = main_body_html(content.clone());
            let html = body(content, hydration).into_view().to_html();
            let start = html.find("<main").expect("main tag");
            let open_end = start + html[start..].find('>').expect("main tag end") + 1;
            let end = html.rfind("</main>").expect("main close");
            assert_eq!(&html[open_end..end], children, "{}", data.route.key());
            assert!(!children.is_empty());
        }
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
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        };
        let profile_html = body(
            resolve(&profile_data).expect("profile"),
            hydration::attributes(&profile_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(profile_html.contains("href=\"/feed\""));
        assert!(profile_html.contains(
            "class=\"flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list\""
        ));
        assert!(profile_html.contains("data-flora-id=\""));
    }

    #[test]
    fn people_render_avatars_and_the_empty_state() {
        let origin = "https://social.flora-s.net".to_string();
        let data = PageData::new(
            Route::People { query: None },
            Locale::En,
            origin.clone(),
            Theme::Dark,
        );
        let html = body(
            resolve(&data).expect("people"),
            hydration::attributes(&data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains("class=\"flora-ui-list flora-people__list\""));
        assert!(html.contains("Found: 3"));
        assert_eq!(
            html.matches("class=\"flora-ui-avatar flora-ui-avatar--medium\"")
                .count(),
            3,
            "one avatar per pilot profile"
        );
        assert!(html.contains("role=\"img\" aria-label=\"Alice\""));
        assert!(
            html.contains(">A</span>"),
            "Alice falls back to one initial"
        );
        let avatar_at = html.find("flora-ui-avatar").expect("avatar");
        let name_at = html
            .find("<h2 class=\"flora-post__title\">Alice")
            .expect("card name");
        assert!(avatar_at < name_at, "the avatar precedes the card name");

        let empty_data = PageData::new(
            Route::People {
                query: Some("nobody".to_string()),
            },
            Locale::En,
            origin,
            Theme::Dark,
        );
        let empty_html = body(
            resolve(&empty_data).expect("empty people"),
            hydration::attributes(&empty_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(empty_html.contains("<section class=\"flora-ui-empty-state\""));
        assert!(empty_html.contains("<h2 class=\"flora-ui-empty-state__title\""));
        assert!(empty_html.contains("Found: 0"));
        assert!(!empty_html.contains("flora-ui-list flora-people__list"));
    }

    #[test]
    fn profiles_render_the_owner_avatar_and_the_empty_state() {
        let origin = "https://social.flora-s.net".to_string();
        let profile_data = PageData::new(
            Route::Profile {
                username: "alice".to_string(),
            },
            Locale::En,
            origin.clone(),
            Theme::Dark,
        );
        let html = body(
            resolve(&profile_data).expect("profile"),
            hydration::attributes(&profile_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains("class=\"flora-ui-avatar flora-ui-avatar--medium\""));
        assert!(html.contains("role=\"img\" aria-label=\"Alice\""));
        assert!(
            html.contains(">A</span>"),
            "Alice falls back to one initial"
        );
        let avatar_at = html.find("flora-ui-avatar").expect("avatar");
        let heading_at = html.find("<h1").expect("profile heading");
        assert!(
            avatar_at < heading_at,
            "the owner avatar precedes the profile heading"
        );
        assert!(html.contains(
            "class=\"flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list\""
        ));

        let mut own_data = PageData::new(Route::ProfileOwn, Locale::En, origin, Theme::Dark);
        own_data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        let own_html = body(
            resolve(&own_data).expect("own profile"),
            hydration::attributes(&own_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(own_html.contains("class=\"flora-ui-avatar flora-ui-avatar--medium\""));
        assert!(own_html.contains("role=\"img\" aria-label=\"Alice\""));
        let own_avatar_at = own_html.find("flora-ui-avatar").expect("own avatar");
        let own_heading_at = own_html.find("<h1").expect("own profile heading");
        assert!(
            own_avatar_at < own_heading_at,
            "the owner avatar precedes the own-profile heading"
        );

        // Page three is past the pilot feed: it renders the native empty state
        // instead of a list.
        let empty_feed = feed_request(3);
        let empty_html = body(
            resolve(&empty_feed).expect("empty feed"),
            hydration::attributes(&empty_feed).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(empty_html.contains("<section class=\"flora-ui-empty-state\""));
        assert!(empty_html.contains("<h2 class=\"flora-ui-empty-state__title\">No posts yet</h2>"));
        assert!(
            !empty_html.contains("flora-ui-list flora-feed__list"),
            "an empty feed renders no list"
        );

        // The pilot profiles all have posts, so the profile empty branches are
        // rendered from their content model directly.
        let empty_profile_html = profile_children(
            "profile",
            ProfileContent {
                name: "Dana".to_string(),
                handle: "@dana".to_string(),
                bio: "New here.".to_string(),
                posts_label: "Posts".to_string(),
                empty: Some("No posts yet".to_string()),
                posts: Vec::new(),
                back_label: "Back to feed".to_string(),
            },
        )
        .into_view()
        .to_html();
        assert!(empty_profile_html.contains("<section class=\"flora-ui-empty-state\""));
        assert!(
            empty_profile_html
                .contains("<h2 class=\"flora-ui-empty-state__title\">No posts yet</h2>")
        );
        assert!(empty_profile_html.contains(
            "class=\"flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list\""
        ));
        assert!(
            !empty_profile_html.contains("flora-trellis-web-profile_username-profile_post"),
            "an empty profile list has no rows"
        );

        let empty_own_html = profile_own_children(
            "profile-own",
            ProfileOwnContent {
                name: "Dana".to_string(),
                handle: "@dana".to_string(),
                bio: "New here.".to_string(),
                posts_label: "Your posts".to_string(),
                empty: Some("No posts yet".to_string()),
                posts: Vec::new(),
                public_label: "Public profile".to_string(),
                public_href: "/profile/dana".to_string(),
                people_label: "People".to_string(),
                settings_label: "Settings".to_string(),
                back_label: "Back to feed".to_string(),
            },
        )
        .into_view()
        .to_html();
        assert!(empty_own_html.contains("<section class=\"flora-ui-empty-state\""));
        assert!(!empty_own_html.contains("flora-ui-list flora-profile__posts"));
    }

    #[test]
    fn rules_and_errors_keep_ordered_lists_and_no_canonical_marker() {
        let rules_data = PageData {
            route: Route::Rules,
            locale: Locale::Ru,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        };
        let rules_html = body(
            resolve(&rules_data).expect("rules"),
            hydration::attributes(&rules_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(rules_html.contains("<ol"));
        assert!(
            rules_html
                .contains("class=\"flora-ui-list flora-rules__list flora-trellis-web-rules-list\"")
        );
        assert_eq!(
            rules_html.matches("<li").count(),
            8,
            "three nav items + five rules"
        );

        let error_data = PageData {
            route: Route::Error {
                kind: ErrorKind::NotFound,
            },
            locale: Locale::En,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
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

    #[test]
    fn notifications_render_the_authenticated_list_and_nav_entry() {
        let origin = "https://social.flora-s.net".to_string();
        let mut data = PageData::new(
            Route::Notifications,
            Locale::En,
            origin.clone(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        data.notifications = Some(NotificationsRender {
            items: vec![NotificationRow {
                uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                text: "Alice liked your post".to_string(),
                is_read: false,
            }],
            unread: 1,
        });
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(resolve(&data).expect("notifications"), hydration)
            .into_view()
            .to_html();
        assert!(html.contains("href=\"/notifications\""));
        assert!(html.contains("aria-current=\"page\""));
        assert!(html.contains("class=\"flora-notifications__list\""));
        assert!(html.contains("data-flora-notification=\"44444444-4444-4444-8444-444444444444\""));
        assert!(html.contains("data-flora-unread=\"true\""));
        assert!(html.contains("data-flora-unread-template=\"Unread: {count}\""));
        assert!(html.contains("Unread: 1"));
        assert!(html.contains("Alice liked your post"));
        assert!(html.contains("form action=\"/logout\""));
        assert!(!html.contains("<script"));

        let signed_out = body(
            resolve(&PageData::new(
                Route::Notifications,
                Locale::En,
                origin,
                Theme::Dark,
            ))
            .expect("signed-out notifications"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(
            !signed_out.contains("href=\"/notifications\""),
            "signed-out chrome must not advertise the authenticated route"
        );
    }

    #[test]
    fn the_own_profile_renders_viewer_posts_and_linked_chrome() {
        let mut data = PageData::new(
            Route::ProfileOwn,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        let html = body(
            resolve(&data).expect("own profile"),
            hydration::attributes(&data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains("Alice"));
        assert!(html.contains("@alice"));
        assert!(html.contains("Your posts"));
        assert!(html.contains("class=\"flora-ui-list flora-profile__posts\""));
        assert_eq!(
            html.matches("class=\"flora-ui-card\"").count(),
            3,
            "the viewer fixture has three posts"
        );
        assert_eq!(html.matches("href=\"/profile/alice\"").count(), 1);
        assert!(html.contains("href=\"/profile\""));
        assert!(html.contains("href=\"/settings\""));
        assert!(html.contains("aria-current=\"page\""));
        assert!(html.contains("form action=\"/logout\""));
        assert!(!html.contains("<script"));

        let signed_out = body(
            resolve(&PageData::new(
                Route::ProfileOwn,
                Locale::En,
                "https://social.flora-s.net".to_string(),
                Theme::Dark,
            ))
            .expect("signed-out own profile"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(
            !signed_out.contains("href=\"/profile\""),
            "signed-out chrome must not advertise the authenticated route"
        );
    }

    #[test]
    fn the_settings_body_renders_three_forms_and_the_one_time_enrolment() {
        let mut data = PageData::new(
            Route::Settings,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
        });
        data.settings = Some(SettingsRender {
            action: "/settings".to_string(),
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
        let html = body(
            resolve(&data).expect("settings"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert_eq!(
            html.matches("action=\"/settings\"").count(),
            3,
            "setup + enable + disable"
        );
        assert!(html.contains("form action=\"/logout\""));
        assert!(html.contains("action=\"/settings\""));
        assert!(html.contains("settings-2fa-setup-password"));
        assert!(html.contains("settings-2fa-enable-code"));
        assert!(html.contains("settings-2fa-disable-code"));
        assert_eq!(html.matches("type=\"password\"").count(), 2);
        assert!(html.contains("role=\"alert\""));
        assert!(html.contains("JBSWY3DPEHPK3PXP"));
        assert!(html.contains("otpauth://totp/Flora:alice"));
        assert!(
            !html.contains("href=\"otpauth://"),
            "the setup link is rendered as text, not as navigation"
        );
        assert!(
            !html.contains("href=\"/settings\""),
            "settings is not in the primary navigation"
        );
        assert!(
            !html.contains("data-flora-payload") && !html.contains("data-flora-view"),
            "settings carries single-use tokens and must not invite hydration"
        );
        assert!(!html.contains("<script"));
    }

    #[test]
    fn the_login_body_renders_the_shell_form_without_script() {
        let mut data = PageData::new(
            Route::Login,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.login = Some(LoginRender {
            action: "/login".to_string(),
            form_id: "login".to_string(),
            form_token: "f1.token".to_string(),
            csrf_token: "csrf-token".to_string(),
            error: Some(LoginErrorKind::InvalidCredentials),
            two_factor: false,
        });
        let html = body(
            resolve(&data).expect("login"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(html.contains("<form"));
        assert!(html.contains("action=\"/login\""));
        assert!(html.contains("aria-label=\"Log in\""));
        assert!(html.contains("method=\"post\""));
        assert!(html.contains("name=\"__flora_form_id\""));
        assert!(html.contains("name=\"__flora_form_token\""));
        assert!(html.contains("name=\"__flora_csrf\""));
        assert!(html.contains("name=\"__flora_website\""));
        assert!(html.contains("name=\"identifier\""));
        assert!(html.contains("name=\"password\""));
        assert!(html.contains("type=\"password\""));
        assert!(html.contains("role=\"alert\""));
        assert!(!html.contains("name=\"two_factor_code\""));
        assert!(!html.contains("<script"));
        assert!(
            !html.contains("data-flora-payload") && !html.contains("data-flora-view"),
            "an SSR-only route must not carry a hydration payload"
        );
    }

    #[test]
    fn compose_renders_the_shared_textarea_with_the_error_contract() {
        fn compose_html(error: Option<crate::content::ComposeErrorKind>, value: &str) -> String {
            let mut data = PageData::new(
                Route::Compose,
                Locale::En,
                "https://social.flora-s.net".to_string(),
                Theme::Dark,
            );
            data.account = Some(AccountRender {
                csrf_token: "csrf-value".to_string(),
            });
            data.compose = Some(crate::content::ComposeRender {
                action: "/feed/compose".to_string(),
                form_id: "compose".to_string(),
                form_token: "compose.token".to_string(),
                csrf_token: "csrf-value".to_string(),
                error,
                value: value.to_string(),
            });
            body(
                resolve(&data).expect("compose"),
                HydrationAttributes::ssr_only(),
            )
            .into_view()
            .to_html()
        }

        fn compose_form(html: &str) -> &str {
            let action_at = html
                .find("action=\"/feed/compose\"")
                .expect("compose action");
            let form_at = html[..action_at].rfind("<form").expect("compose form");
            let form_end = form_at + html[form_at..].find("</form>").expect("compose form close");
            &html[form_at..form_end]
        }

        let error_html = compose_html(Some(crate::content::ComposeErrorKind::Empty), "Draft text");
        let error_form = compose_form(&error_html);
        assert!(error_form.contains("method=\"post\""));
        assert!(error_form.contains("aria-label=\"Post text\""));
        assert!(error_form.contains("for=\"compose-content\""));
        assert!(error_form.contains("id=\"compose-content\""));
        assert!(error_form.contains("name=\"content\""));
        assert!(error_form.contains("rows=\"8\""));
        assert!(error_form.contains("maxlength=\"5000\""));
        assert!(error_form.contains("required"));
        assert!(
            error_form
                .contains("class=\"flora-ui-input flora-ui-textarea flora-ui-input--invalid\"")
        );
        assert!(error_form.contains("aria-invalid=\"true\""));
        assert!(
            error_form.contains("aria-describedby=\"compose-content-hint compose-content-error\"")
        );
        assert!(error_form.contains("id=\"compose-content-hint\""));
        assert!(error_form.contains("Up to 5000 characters."));
        assert!(error_form.contains("id=\"compose-content-error\""));
        assert!(error_form.contains("role=\"alert\""));
        assert!(error_form.contains("Write something before publishing."));
        assert!(error_form.contains(">Draft text</textarea>"));

        let hidden_fields = [
            "name=\"__flora_form_id\" value=\"compose\"",
            "name=\"__flora_form_token\" value=\"compose.token\"",
            "name=\"__flora_csrf\" value=\"csrf-value\"",
            "name=\"__flora_website\" value=\"\"",
        ];
        let mut cursor = 0;
        for field in hidden_fields {
            let at = error_form[cursor..]
                .find(field)
                .unwrap_or_else(|| panic!("missing or out of order: {field}"));
            cursor += at + field.len();
        }
        assert_eq!(error_form.matches("type=\"submit\"").count(), 1);
        assert!(error_form.contains(">Publish</button>"));
        assert!(error_html.contains("href=\"/feed\""));
        assert!(error_html.contains("Back to feed"));

        let plain_html = compose_html(None, "");
        let plain_form = compose_form(&plain_html);
        assert!(plain_form.contains("class=\"flora-ui-input flora-ui-textarea\""));
        assert!(!plain_form.contains("flora-ui-input--invalid"));
        assert!(!plain_form.contains("aria-invalid"));
        assert!(plain_form.contains("aria-describedby=\"compose-content-hint\""));
        assert!(!plain_form.contains("compose-content-error"));
        assert!(plain_form.contains("Up to 5000 characters."));
    }

    #[test]
    fn feed_pagination_links_carry_rel_prev_and_next() {
        use crate::content::NavLink;

        fn pagination(previous: Option<NavLink>, next: Option<NavLink>) -> Pagination {
            Pagination {
                aria_label: "Feed pages".to_string(),
                previous,
                next,
                status: "Page 2 of 3".to_string(),
            }
        }

        fn link(href: &str, label: &str) -> NavLink {
            NavLink {
                href: href.to_string(),
                label: label.to_string(),
            }
        }

        let both = pagination(
            Some(link("/feed?page=1", "Previous")),
            Some(link("/feed?page=3", "Next")),
        );
        let both_html = pagination_view(both).into_view().to_html();
        assert_eq!(both_html.matches("rel=\"prev\"").count(), 1);
        assert_eq!(both_html.matches("rel=\"next\"").count(), 1);
        assert!(both_html.contains("href=\"/feed?page=1\""));
        assert!(both_html.contains("href=\"/feed?page=3\""));
        assert!(both_html.contains("Page 2 of 3"));

        let previous_only = pagination(Some(link("/feed?page=1", "Previous")), None);
        let previous_html = pagination_view(previous_only).into_view().to_html();
        assert_eq!(previous_html.matches("rel=\"prev\"").count(), 1);
        assert!(!previous_html.contains("rel=\"next\""));

        let next_only = pagination(None, Some(link("/feed?page=3", "Next")));
        let next_html = pagination_view(next_only).into_view().to_html();
        assert_eq!(next_html.matches("rel=\"next\"").count(), 1);
        assert!(!next_html.contains("rel=\"prev\""));

        let none_html = pagination_view(pagination(None, None))
            .into_view()
            .to_html();
        assert!(!none_html.contains("rel=\"prev\""));
        assert!(!none_html.contains("rel=\"next\""));
        assert!(none_html.contains("Page 2 of 3"));
    }
}
