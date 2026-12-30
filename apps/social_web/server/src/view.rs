#![forbid(unsafe_code)]
//! SSR `<head>` and hydrated `<body>` for the shared `social.*` content model.
//!
//! The document skeleton, head and escaping stay in `flora-shell::render`; the
//! SEO tags are built here as `render-contracts`. The body is produced by
//! `social_web_view::leptos_view` — the exact view the P5-3 wasm entry hydrates.
//!
//! One renderer for the body is a hydration requirement, not a shortcut: the
//! Leptos hydration cursor walks the served DOM and needs the `<!>` anchors
//! Leptos SSR emits for dynamic regions. A second, hand-written body renderer
//! cannot reproduce them without duplicating view internals, and a structural
//! mismatch traps in release instead of reaching the mismatch fallback
//! (P5-3 browser evidence, 2026-11-22).

use render_contracts::{HeadTag, Page, RenderError};
use social_web_view::content::PageContent;
use social_web_view::hydration::HydrationAttributes;
use thiserror::Error;

/// View construction failure.
#[derive(Debug, Error)]
pub enum ViewError {
    /// The render contract rejected a head tag.
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// Builds the document `<head>` for the given content.
///
/// # Errors
///
/// Returns [`ViewError`] when a head tag value is invalid.
pub fn page(content: &PageContent) -> Result<Page, ViewError> {
    let mut page = Page::new(&content.title, content.locale.lang(), content.dir)?;
    page.push_head(HeadTag::meta_name("description", &content.description)?);
    page.push_head(HeadTag::meta_name("robots", content.robots.as_str())?);
    if let Some(canonical) = &content.canonical {
        page.push_head(HeadTag::link("canonical", canonical)?);
        page.push_head(HeadTag::meta_property("og:url", canonical)?);
    }
    page.push_head(HeadTag::meta_property("og:title", &content.title)?);
    page.push_head(HeadTag::meta_property("og:type", "website")?);
    page.push_head(HeadTag::meta_property(
        "og:description",
        &content.description,
    )?);
    page.push_head(HeadTag::meta_property(
        "og:locale",
        content.locale.og_locale(),
    )?);
    Ok(page)
}

/// Renders the hydrated body with the same Leptos view the client adopts.
#[must_use]
pub fn body(content: &PageContent, hydration: &HydrationAttributes) -> String {
    social_web_view::leptos_view::body_html(content.clone(), hydration.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use social_web_view::content::{
        AccountRender, ComposeErrorKind, ComposeRender, ComposeSurface, EnrollmentRender,
        ErrorKind, LoginErrorKind, LoginMode, LoginRender, PageData, Route, SettingsErrorKind,
        SettingsFormRender, SettingsNotice, SettingsRender, Theme, resolve,
    };
    use social_web_view::hydration;
    use social_web_view::i18n::Locale;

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

    fn build(route: Route) -> (Page, String) {
        let data = data(route);
        let content = resolve(&data).expect("content");
        let hydration = hydration::attributes(&data).expect("hydration");
        (page(&content).expect("page"), body(&content, &hydration))
    }

    #[test]
    fn feed_page_has_spine_head_and_hydration_body() {
        let (page, body) = build(Route::Feed { page: 2 });
        assert_eq!(
            page.title(),
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Feed"
        );
        assert_eq!(page.head().len(), 8);
        assert!(
            page.body().is_empty(),
            "the body comes from the Leptos view"
        );
        assert!(body.contains("id=\"flora-main\""));
        assert!(body.contains("class=\"flora-page flora-trellis-web-feed\""));
        assert!(body.contains("flora-trellis-web-feed-title"));
        assert!(body.contains("flora-trellis-web-feed-intro"));
        assert!(body.contains("flora-feed__list flora-trellis-web-feed-list"));
        assert!(body.contains("class=\"flora-trellis-web-feed-post\""));
        assert!(body.contains("flora-pagination flora-trellis-web-feed-pagination"));
        assert!(body.contains("data-flora-payload=\""));
        assert!(body.contains("data-flora-view=\""));
        assert!(body.contains("href=\"/feed?page=1\""));
        assert!(!body.contains("<script"));
        assert!(!body.contains(" style=\""));
    }

    #[test]
    fn profile_and_rules_build_in_every_locale() {
        let (profile, profile_body) = build(Route::Profile {
            username: "alice".to_string(),
        });
        assert!(profile.title().contains("Alice"));
        assert!(profile_body.contains("href=\"/feed\""));
        assert!(profile_body.contains("class=\"flora-page flora-trellis-web-profile_username\""));
        for class in [
            "flora-trellis-web-profile_username-avatar",
            "flora-page__title flora-trellis-web-profile_username-title",
            "flora-page__intro flora-trellis-web-profile_username-handle",
            "flora-profile__bio flora-trellis-web-profile_username-bio",
            "flora-trellis-web-profile_username-posts_heading",
            "flora-profile__posts flora-trellis-web-profile_username-list",
            "flora-trellis-web-profile_username-back",
        ] {
            assert!(
                profile_body.contains(class),
                "missing profile class {class}"
            );
        }
        assert!(!profile_body.contains("flora-trellis-web-feed"));
        assert!(!profile_body.contains("flora-trellis-web-rules"));

        let mut rtl = data(Route::Rules);
        rtl.locale = Locale::Ar;
        let content = resolve(&rtl).expect("rules");
        let hydration = hydration::attributes(&rtl).expect("hydration");
        let rules = page(&content).expect("page");
        assert_eq!(rules.dir().as_str(), "rtl");
        let body = body(&content, &hydration);
        assert!(body.contains("<ol"));
        assert!(body.contains("class=\"flora-page flora-trellis-web-rules\""));
        assert!(body.contains("flora-trellis-web-rules-title"));
        assert!(body.contains("flora-trellis-web-rules-intro"));
        assert!(body.contains("flora-rules__list flora-trellis-web-rules-list"));
        assert!(body.contains("class=\"flora-trellis-web-rules-rule\""));
        assert!(!body.contains("flora-trellis-web-feed"));
        assert_eq!(
            body.matches("<li").count(),
            17,
            "seventeen rules; the Next public header has no nav list"
        );
    }

    #[test]
    fn download_page_is_indexable_and_ssr_only() {
        let data = data(Route::Download);
        let content = resolve(&data).expect("download");
        let page = page(&content).expect("page");
        assert_eq!(
            page.title(),
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Download"
        );
        assert_eq!(page.head().len(), 8);
        assert!(
            page.body().is_empty(),
            "the body comes from the Leptos view"
        );

        let body = body(
            &content,
            &social_web_view::hydration::HydrationAttributes::ssr_only(),
        );
        assert!(body.contains("class=\"flora-page flora-trellis-web-download\""));
        for class in [
            "flora-trellis-web-download-title",
            "flora-trellis-web-download-intro",
            "flora-trellis-web-download-cta",
            "flora-trellis-web-download-meta",
            "flora-trellis-web-download-versions_heading",
            "flora-trellis-web-download-versions_list",
        ] {
            assert!(body.contains(class), "missing download class {class}");
        }
        assert_eq!(
            body.matches("class=\"flora-download__row flora-trellis-web-download-version\"")
                .count(),
            18,
            "one generated box class per older release"
        );
        assert!(body.contains("Скачать Flora Social"));
        assert!(body.contains("aria-label=\"Скачать для Android\""));
        assert!(body.contains("Другие версии"));
        assert!(!body.contains("data-flora-payload"));
        assert!(!body.contains("data-flora-view"));
        assert!(!body.contains("<script"));
        assert!(!body.contains(" style=\""));
    }

    #[test]
    fn communities_own_page_is_an_empty_noindex_surface() {
        let data = data(Route::CommunitiesOwn);
        let content = resolve(&data).expect("communities own");
        assert_eq!(content.title, "My communities");
        assert!(content.canonical.is_none());
        let page = page(&content).expect("page");
        // No canonical/og:url pair: the protected source page is not indexable.
        assert_eq!(page.head().len(), 6);
        assert!(
            page.body().is_empty(),
            "the body comes from the Leptos view"
        );

        let body = body(
            &content,
            &social_web_view::hydration::HydrationAttributes::ssr_only(),
        );
        assert!(body.contains("class=\"flora-page flora-trellis-web-communities_own\""));
        assert!(!body.contains("flora-trellis-web-communities_own-title"));
        assert!(
            body.contains("class=\"flora-page__empty flora-trellis-web-communities_own-empty\"")
        );
        assert!(!body.contains("Ваши сообщества"));
        assert!(body.contains("Сообщество не найдено."));
        assert!(body.contains("href=\"/communities\""));
        assert!(body.contains(">К списку</a>"));
        assert!(!body.contains("data-flora-payload"));
        assert!(!body.contains("data-flora-view"));
        assert!(!body.contains(" style=\""));
    }

    #[test]
    fn people_page_has_spine_head_and_people_trellis_body() {
        let (page, body) = build(Route::People { query: None });
        assert_eq!(
            page.title(),
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}People"
        );
        assert!(
            page.body().is_empty(),
            "the body comes from the Leptos view"
        );
        assert!(body.contains("id=\"flora-main\""));
        assert!(body.contains("class=\"flora-page flora-trellis-web-people\""));
        assert!(body.contains("class=\"flora-trellis-web-people-search\""));
        assert!(body.contains("flora-people__list flora-trellis-web-people-list"));
        assert!(body.contains("class=\"flora-trellis-web-people-person\""));
        assert!(!body.contains("flora-trellis-web-people-title"));
        assert!(!body.contains("flora-trellis-web-people-intro"));
        assert!(!body.contains("flora-trellis-web-people-summary"));
        assert!(!body.contains("flora-trellis-web-feed"));
        assert!(!body.contains(" style=\""));
    }

    #[test]
    fn login_page_has_spine_head_and_login_trellis_body() {
        let mut data = data(Route::Login);
        data.login = Some(LoginRender {
            action: "/login".to_string(),
            form_id: "login".to_string(),
            form_token: "f1.token".to_string(),
            csrf_token: "csrf-1".to_string(),
            error: Some(LoginErrorKind::InvalidCredentials),
            two_factor: false,
            mode: LoginMode::Login,
            flow_token: None,
            dev_code: None,
            notice: None,
        });
        let content = resolve(&data).expect("content");
        let hydration = hydration::attributes(&data).expect("hydration");
        let page = page(&content).expect("page");
        let body = body(&content, &hydration);
        assert_eq!(
            page.title(),
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Log in"
        );
        assert!(
            page.body().is_empty(),
            "the body comes from the Leptos view"
        );
        assert!(body.contains("id=\"flora-main\""));
        assert!(body.contains("class=\"flora-page flora-trellis-web-login\""));
        assert!(body.contains("aria-label=\"Log in\""));
        assert!(!body.contains("flora-login__sr-only"));
        assert!(body.contains("class=\"flora-login__logo-row\""));
        assert!(body.contains("class=\"flora-trellis-web-login-form\""));
        assert!(
            body.contains("flora-form__error") && body.contains("role=\"alert\""),
            "the failure message keeps its class and role inside the form box"
        );
        assert!(body.contains("action=\"/login\""));
        assert!(!body.contains("flora-trellis-web-feed"));
        assert!(!body.contains(" style=\""));
    }

    #[test]
    fn compose_error_state_adds_no_grid_child() {
        let mut data = data(Route::Compose);
        data.compose = Some(ComposeRender {
            surface: ComposeSurface::FeedCompose,
            action: "/feed/compose".to_string(),
            form_id: "feed-compose".to_string(),
            form_token: "f1.token".to_string(),
            csrf_token: "csrf-1".to_string(),
            error: None,
            value: String::new(),
            mode: String::new(),
        });
        let quiet = resolve(&data).expect("compose");
        let quiet_body = body(
            &quiet,
            &social_web_view::hydration::HydrationAttributes::ssr_only(),
        );
        data.compose.as_mut().expect("compose").error = Some(ComposeErrorKind::Empty);
        let failing = resolve(&data).expect("compose error");
        let failing_body = body(
            &failing,
            &social_web_view::hydration::HydrationAttributes::ssr_only(),
        );

        assert!(failing_body.contains("class=\"composePublishError\""));
        assert_eq!(
            main_direct_children(&quiet_body),
            main_direct_children(&failing_body),
            "the conditional field error must not become a grid child of main"
        );
        assert_eq!(
            main_direct_children(&quiet_body),
            ["div"],
            "the form box is the single direct child of main"
        );

        let box_start = failing_body
            .find("flora-trellis-web-feed_compose-form")
            .expect("form box");
        let form_start = box_start + failing_body[box_start..].find("<form").expect("form tag");
        let error_at = box_start
            + failing_body[box_start..]
                .find("composePublishError")
                .expect("field error");
        let form_end = box_start
            + failing_body[box_start..]
                .find("</form>")
                .expect("form close");
        assert!(
            form_start < error_at && error_at < form_end,
            "the field error stays inside the form box"
        );
    }

    /// Tag names of the direct element children of `<main>`, in document order.
    fn main_direct_children(body: &str) -> Vec<String> {
        let start = body.find("<main").expect("main tag");
        let open_end = start + body[start..].find('>').expect("main open") + 1;
        let close = body.rfind("</main>").expect("main close");
        let inner = &body[open_end..close];
        let mut index = 0_usize;
        let mut depth = 0_usize;
        let mut children = Vec::new();
        while index < inner.len() {
            if inner.as_bytes()[index] != b'<' {
                index += 1;
                continue;
            }
            let rest = &inner[index..];
            if rest.starts_with("<!--") || rest.starts_with("<!") {
                // Hydration anchors are comments and carry no elements.
                index += rest.find('>').map_or(rest.len(), |at| at + 1);
                continue;
            }
            let closing = rest.starts_with("</");
            let name_start = if closing { 2 } else { 1 };
            let mut name_end = name_start;
            while name_end < rest.len()
                && !rest.as_bytes()[name_end].is_ascii_whitespace()
                && rest.as_bytes()[name_end] != b'>'
                && rest.as_bytes()[name_end] != b'/'
            {
                name_end += 1;
            }
            let name = rest[name_start..name_end].to_ascii_lowercase();
            let mut cursor = name_end;
            let mut quote = None;
            while cursor < rest.len() {
                let byte = rest.as_bytes()[cursor];
                match quote {
                    Some(expected) if byte == expected => quote = None,
                    Some(_) => {}
                    None if byte == b'"' || byte == b'\'' => quote = Some(byte),
                    None if byte == b'>' => break,
                    None => {}
                }
                cursor += 1;
            }
            let self_closing = rest[..cursor].ends_with('/');
            let void = matches!(
                name.as_str(),
                "input" | "br" | "img" | "meta" | "link" | "hr"
            );
            index += cursor + 1;
            if closing {
                depth = depth.saturating_sub(1);
            } else if !void && !self_closing {
                if depth == 0 {
                    children.push(name);
                }
                depth += 1;
            }
        }
        children
    }

    #[test]
    fn errors_are_noindex_without_canonical() {
        let (page, _) = build(Route::Error {
            kind: ErrorKind::InvalidPage,
        });
        assert_eq!(page.head().len(), 6);
    }

    /// A complete settings render; the three stateful parts stay optional so
    /// each state is one variant of the same request.
    fn settings_render() -> SettingsRender {
        SettingsRender {
            action: "/settings".to_string(),
            csrf_token: "csrf-1".to_string(),
            error: None,
            notice: None,
            enrollment: None,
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
            password: SettingsFormRender {
                form_id: "settings-password".to_string(),
                form_token: "password.token".to_string(),
            },
            email: SettingsFormRender {
                form_id: "settings-email".to_string(),
                form_token: "email.token".to_string(),
            },
            email_change: None,
            phone: SettingsFormRender {
                form_id: "settings-phone".to_string(),
                form_token: "phone.token".to_string(),
            },
            delete: SettingsFormRender {
                form_id: "settings-delete".to_string(),
                form_token: "delete.token".to_string(),
            },
            profile_form: SettingsFormRender {
                form_id: "settings-profile".to_string(),
                form_token: "profile.token".to_string(),
            },
            security: None,
        }
    }

    /// SSR body of `/settings` in one state; the route is SSR-only.
    fn settings_body(render: SettingsRender) -> String {
        let mut data = data(Route::Settings);
        data.account = Some(AccountRender {
            csrf_token: "csrf-1".to_string(),
            ..AccountRender::default()
        });
        data.settings = Some(render);
        let content = resolve(&data).expect("settings");
        body(
            &content,
            &social_web_view::hydration::HydrationAttributes::ssr_only(),
        )
    }

    #[test]
    fn settings_status_messages_stay_inside_the_alerts_box() {
        let clean = settings_body(settings_render());
        assert!(clean.contains("class=\"flora-page flora-trellis-web-settings\""));
        for class in [
            "class=\"flora-trellis-web-settings-alerts\"",
            "flora-settings__section flora-trellis-web-settings-setup",
            "flora-settings__section flora-trellis-web-settings-disable",
        ] {
            assert!(clean.contains(class), "missing settings class {class}");
        }
        for removed in [
            "flora-trellis-web-settings-title",
            "flora-trellis-web-settings-intro",
            "flora-trellis-web-settings-security_heading",
            "flora-trellis-web-settings-security_intro",
            "flora-trellis-web-settings-back",
        ] {
            assert!(
                !clean.contains(removed),
                "removed settings markup {removed}"
            );
        }
        // The alerts box and the two sections are the only direct children of `<main>`.
        let boxes = ["div", "section", "section"];
        assert_eq!(main_direct_children(&clean), boxes);
        assert!(
            !alerts_div(&clean).contains("role="),
            "the clean state renders the alerts box empty"
        );

        let mut rendered = settings_render();
        rendered.error = Some(SettingsErrorKind::InvalidConfirmation);
        rendered.notice = Some(SettingsNotice::Disabled);
        let messages = settings_body(rendered);
        assert_eq!(
            main_direct_children(&messages),
            boxes,
            "the error and the notice add no grid child of main"
        );
        let alerts = alerts_div(&messages);
        for role in ["role=\"alert\"", "role=\"status\""] {
            assert!(alerts.contains(role), "the alerts box holds {role}");
        }
    }

    /// Markup of the alerts container, which holds nothing but the two messages.
    fn alerts_div(html: &str) -> &str {
        let open = html
            .find("flora-trellis-web-settings-alerts")
            .expect("alerts box");
        let close = open + html[open..].find("</div>").expect("alerts close");
        &html[open..close]
    }

    #[test]
    fn settings_enrolment_stays_inside_the_setup_section() {
        let mut rendered = settings_render();
        rendered.enrollment = Some(EnrollmentRender {
            secret: "JBSWY3DPEHPK3PXP".to_string(),
            otpauth_uri: "otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP".to_string(),
        });
        let html = settings_body(rendered);
        assert_eq!(
            main_direct_children(&html),
            ["div", "section", "section"],
            "the enrolment adds no grid child of main"
        );
        assert_eq!(
            html.matches("</section>").count(),
            3,
            "setup + enable + disable"
        );
        let setup_at = html
            .find("flora-settings__section flora-trellis-web-settings-setup")
            .expect("setup box");
        let disable_at = html
            .find("flora-settings__section flora-trellis-web-settings-disable")
            .expect("disable box");
        for marker in [
            "JBSWY3DPEHPK3PXP",
            "otpauth://totp/Flora:alice",
            "settings-2fa-enable",
        ] {
            let at = html.find(marker).expect(marker);
            assert!(
                setup_at < at && at < disable_at,
                "{marker} renders between the setup and disable sections"
            );
            assert!(
                !html[setup_at..at].contains("</section>"),
                "{marker} stays inside the setup section"
            );
        }
        // Both surfaces keep their hydration ids.
        for class in [
            "flora-settings__section flora-trellis-web-settings-setup",
            "flora-settings__section flora-trellis-web-settings-disable",
        ] {
            let at = html.find(class).expect(class);
            let open = html[..at].rfind("<section").expect("section tag");
            let tag_end = open + html[open..].find('>').expect("section tag end");
            assert!(
                html[open..tag_end].contains("data-flora-id=\""),
                "section {class} keeps its hydration id"
            );
        }
    }

    #[test]
    fn settings_setup_section_scrolls_its_enrolment() {
        // The declared setup box is 36 fine cells tall while a one-time
        // enrolment (secret, otpauth URI, confirmation form) is taller: the
        // section scrolls vertically instead of clipping the tail.
        let selector = ".flora-trellis-web-settings .flora-settings__section {";
        let css = flora_shell::render::PAGE_CSS;
        let start = css.find(selector).expect("the scoped settings rule");
        let end = start + css[start..].find('}').expect("rule close");
        let rule = &css[start..end];
        assert!(
            rule.contains("overflow-y: auto"),
            "the setup section scrolls: {rule}"
        );
        assert!(
            rule.contains("overflow-x: hidden"),
            "the setup section has no horizontal scroll: {rule}"
        );
        assert!(
            !rule.contains("overflow: hidden"),
            "the clipped rule is gone: {rule}"
        );
    }
}
