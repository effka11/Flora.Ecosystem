//! Design-SoT parity: JSON -> Rust constants -> CSS, checked-in drift, grid
//! snapshot and i18n key/plural parity.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use flora_tokens::{
    ColorsDoc, DESIGN_COLORS_JSON, DESIGN_GRID_JSON, GRID_FINE_PX, GRID_MOBILE_TEMPLATES,
    GRID_PRIMARY_PX, GRID_WEB_COLS, GRID_WEB_ROWS, GRID_WEB_SCALES, GridDoc, I18N_AR_COMMON,
    I18N_EN_COMMON, I18N_RU_COMMON, LOCALES, SILVER_LEVELS, SPX_LADDER, TOKENS_CSS,
    generate_design_kotlin, generate_design_rust, generate_design_swift, generate_i18n_kotlin,
    generate_i18n_rust, generate_i18n_swift, generate_tokens_css, generate_trellis_css,
    generate_trellis_kotlin, generate_trellis_swift, grid_step, grid_step_fine, load_trellis,
    parse_catalog, parse_message, validate_catalogs, web_canvas_size,
};

#[test]
fn design_json_matches_generated_constants() {
    let grid = GridDoc::parse(DESIGN_GRID_JSON).expect("grid.json");
    assert_eq!(grid.quantum.fine_px, GRID_FINE_PX);
    assert_eq!(grid.quantum.primary_px, GRID_PRIMARY_PX);
    assert_eq!(grid.web.cols, GRID_WEB_COLS);
    assert_eq!(grid.web.rows, GRID_WEB_ROWS);
    assert_eq!(grid.web.scales, GRID_WEB_SCALES);
    assert_eq!(grid.spx_ladder, SPX_LADDER);
    assert_eq!(grid.mobile.templates.len(), GRID_MOBILE_TEMPLATES.len());
    for (doc, generated) in grid.mobile.templates.iter().zip(GRID_MOBILE_TEMPLATES) {
        assert_eq!(doc.id, generated.id);
        assert_eq!(doc.scale, generated.scale);
        assert_eq!(Some(doc.min_short_side), generated.min_short_side);
    }

    let colors = ColorsDoc::parse(DESIGN_COLORS_JSON).expect("colors.json");
    let doc_tokens: Vec<(&str, &str, &str)> = colors
        .brand
        .iter()
        .chain(colors.service.iter())
        .map(|token| {
            (
                token.name.as_str(),
                token.hex.as_str(),
                token.css_var.as_str(),
            )
        })
        .collect();
    let generated_tokens: Vec<(&str, &str, &str)> = flora_tokens::COLOR_TOKENS
        .iter()
        .map(|token| (token.name, token.hex, token.css_var))
        .collect();
    assert_eq!(doc_tokens, generated_tokens);
    assert_eq!(colors.silver_levels.len(), SILVER_LEVELS.len());
}

#[test]
fn css_is_parity_with_rust_constants() {
    let vars = parse_css_vars(TOKENS_CSS);
    assert_eq!(
        vars.get("--flora-grid-step").map(String::as_str),
        Some("15px")
    );
    assert_eq!(
        vars.get("--flora-grid-step-fine").map(String::as_str),
        Some("5px")
    );
    assert_eq!(vars.get("--flora-grid-s").map(String::as_str), Some("1"));
    assert_eq!(
        vars.get("--flora-grid-step").map(String::as_str),
        Some(format!("{GRID_PRIMARY_PX}px").as_str())
    );
    assert_eq!(
        vars.get("--flora-grid-step-fine").map(String::as_str),
        Some(format!("{GRID_FINE_PX}px").as_str())
    );
    for value in SPX_LADDER {
        let name = format!("--flora-sPx-{value}");
        assert_eq!(
            vars.get(&name).map(String::as_str),
            Some(format!("{value}px").as_str())
        );
    }
    assert_eq!(
        vars.get("--flora-frame-width").map(String::as_str),
        Some("calc(128 * var(--flora-grid-step))")
    );
    assert_eq!(
        vars.get("--flora-frame-height").map(String::as_str),
        Some("calc(63 * var(--flora-grid-step))")
    );
    for token in flora_tokens::COLOR_TOKENS {
        assert_eq!(
            vars.get(token.css_var).map(String::as_str),
            Some(token.hex),
            "{}",
            token.name
        );
    }
}

#[test]
fn generated_files_are_current() {
    let grid = GridDoc::parse(DESIGN_GRID_JSON).expect("grid.json");
    let colors = ColorsDoc::parse(DESIGN_COLORS_JSON).expect("colors.json");
    assert_eq!(
        normalize(&generate_design_rust(&grid, &colors)),
        normalize(include_str!("../generated/design_tokens.rs")),
        "design_tokens.rs is stale; run `cargo run -p flora-tokens --bin flora-tokens-generate`"
    );
    assert_eq!(
        normalize(&generate_tokens_css(&grid, &colors)),
        normalize(include_str!("../generated/tokens.css")),
        "tokens.css is stale; run the generator"
    );
    assert_eq!(
        normalize(&generate_design_kotlin(&grid, &colors)),
        normalize(include_str!("../generated/design_tokens.kt")),
        "design_tokens.kt is stale; run the generator"
    );
    assert_eq!(
        normalize(&generate_design_swift(&grid, &colors)),
        normalize(include_str!("../generated/design_tokens.swift")),
        "design_tokens.swift is stale; run the generator"
    );
    let en = parse_catalog(I18N_EN_COMMON).expect("en");
    let ru = parse_catalog(I18N_RU_COMMON).expect("ru");
    let ar = parse_catalog(I18N_AR_COMMON).expect("ar");
    let catalogs = [("en", &en), ("ru", &ru), ("ar", &ar)];
    assert_eq!(
        normalize(&generate_i18n_rust(&catalogs).expect("i18n keys")),
        normalize(include_str!("../generated/i18n_keys.rs")),
        "i18n_keys.rs is stale; run the generator"
    );
    assert_eq!(
        normalize(&generate_i18n_kotlin(&catalogs).expect("kotlin i18n keys")),
        normalize(include_str!("../generated/i18n_keys.kt")),
        "i18n_keys.kt is stale; run the generator"
    );
    assert_eq!(
        normalize(&generate_i18n_swift(&catalogs).expect("swift i18n keys")),
        normalize(include_str!("../generated/i18n_keys.swift")),
        "i18n_keys.swift is stale; run the generator"
    );

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let trellis = load_trellis(&repo_root).expect("placement SoT loads");
    assert_eq!(
        normalize(&generate_trellis_css(&trellis)),
        normalize(include_str!("../generated/trellis.css")),
        "trellis.css is stale; run the generator"
    );
    assert_eq!(
        normalize(&generate_trellis_kotlin(&trellis)),
        normalize(include_str!("../generated/trellis.kt")),
        "trellis.kt is stale; run the generator"
    );
    assert_eq!(
        normalize(&generate_trellis_swift(&trellis)),
        normalize(include_str!("../generated/trellis.swift")),
        "trellis.swift is stale; run the generator"
    );
}

#[test]
fn grid_snapshot_matches() {
    let snapshot = normalize(include_str!("snapshots/grid.css"))
        .trim_end()
        .to_string();
    let actual = TOKENS_CSS
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.starts_with("--flora-grid-")
                || line.starts_with("--flora-sPx-")
                || line.starts_with("--flora-frame-")
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(actual, snapshot, "grid snapshot drifted");
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
}

#[test]
fn grid_helpers_match_frozen_formula() {
    assert_eq!(grid_step(1.0), 15);
    assert_eq!(grid_step_fine(1.0), 5);
    assert_eq!(grid_step(1.2), 18);
    assert_eq!(grid_step_fine(1.2), 6);
    assert_eq!(web_canvas_size(0.6), (1152, 567));
    assert_eq!(web_canvas_size(2.0), (3840, 1890));
}

#[test]
fn i18n_keys_and_plural_categories_are_parity() {
    let en = parse_catalog(I18N_EN_COMMON).expect("en");
    let ru = parse_catalog(I18N_RU_COMMON).expect("ru");
    let ar = parse_catalog(I18N_AR_COMMON).expect("ar");
    let catalogs = [("en", &en), ("ru", &ru), ("ar", &ar)];
    validate_catalogs(&catalogs).expect("parity");

    let expected_locales = BTreeSet::from(["ar", "en", "ru"]);
    assert_eq!(
        LOCALES.into_iter().collect::<BTreeSet<_>>(),
        expected_locales
    );
    assert_eq!(
        flora_tokens::ALL_KEYS,
        [
            "a11y.skip",
            "account.sign_in",
            "account.sign_out",
            "chat.folders.title",
            "chat.items.count",
            "common.cancel",
            "common.save",
            "compose.cancel",
            "compose.description",
            "compose.error.empty",
            "compose.error.expired",
            "compose.error.forbidden",
            "compose.error.rate_limit",
            "compose.error.rejected",
            "compose.error.too_long",
            "compose.error.unavailable",
            "compose.heading",
            "compose.hint",
            "compose.intro",
            "compose.label",
            "compose.submit",
            "compose.title",
            "error.back",
            "error.communities_unavailable",
            "error.communities_unavailable_text",
            "error.heading",
            "error.invalid_page",
            "error.invalid_page_text",
            "error.invalid_query",
            "error.invalid_query_text",
            "error.music_unavailable",
            "error.music_unavailable_text",
            "error.notifications_unavailable",
            "error.notifications_unavailable_text",
            "error.title",
            "feed.by",
            "feed.compose",
            "feed.description",
            "feed.empty",
            "feed.next",
            "feed.page",
            "feed.page_title",
            "feed.pagination",
            "feed.posts",
            "feed.previous",
            "feed.title",
            "login.description",
            "login.error.form",
            "login.error.invalid",
            "login.error.rate_limit",
            "login.error.two_factor",
            "login.error.unavailable",
            "login.heading",
            "login.identifier",
            "login.identifier_hint",
            "login.intro",
            "login.password",
            "login.submit",
            "login.two_factor",
            "login.two_factor_hint",
            "messaging.chat.attachment",
            "messaging.chat.composer.empty",
            "messaging.chat.composer.error",
            "messaging.chat.composer.label",
            "messaging.chat.composer.send",
            "messaging.chat.devices.approve",
            "messaging.chat.devices.approved",
            "messaging.chat.devices.approving",
            "messaging.chat.devices.cancel",
            "messaging.chat.devices.confirm_approve",
            "messaging.chat.devices.convert",
            "messaging.chat.devices.convert_hint",
            "messaging.chat.devices.converted",
            "messaging.chat.devices.converting",
            "messaging.chat.devices.current",
            "messaging.chat.devices.empty",
            "messaging.chat.devices.error",
            "messaging.chat.devices.fingerprint",
            "messaging.chat.devices.intro",
            "messaging.chat.devices.pending_self",
            "messaging.chat.devices.recovery",
            "messaging.chat.devices.recovery_confirm",
            "messaging.chat.devices.recovery_error",
            "messaging.chat.devices.recovery_sending",
            "messaging.chat.devices.recovery_sent",
            "messaging.chat.devices.refresh",
            "messaging.chat.devices.status.active",
            "messaging.chat.devices.status.pending",
            "messaging.chat.devices.status.revoked",
            "messaging.chat.devices.title",
            "messaging.chat.devices.unavailable",
            "messaging.chat.list_empty",
            "messaging.chat.list_title",
            "messaging.chat.load_error",
            "messaging.chat.locked_body",
            "messaging.chat.locked_preview",
            "messaging.chat.locked_title",
            "messaging.chat.more_conversations",
            "messaging.chat.more_messages",
            "messaging.chat.noscript",
            "messaging.chat.photo.clear",
            "messaging.chat.photo.limit",
            "messaging.chat.photo.load",
            "messaging.chat.photo.load_item",
            "messaging.chat.photo.pick",
            "messaging.chat.photo.preview",
            "messaging.chat.photo.preview_item",
            "messaging.chat.photo.remove",
            "messaging.chat.photo.send",
            "messaging.chat.photo.send_many",
            "messaging.chat.photo.stage",
            "messaging.chat.photo.too_large",
            "messaging.chat.photo.unavailable",
            "messaging.chat.photo.unsupported",
            "messaging.chat.recovery.action",
            "messaging.chat.recovery.approved",
            "messaging.chat.recovery.check",
            "messaging.chat.recovery.complete_error",
            "messaging.chat.recovery.device_name",
            "messaging.chat.recovery.error",
            "messaging.chat.recovery.finish",
            "messaging.chat.recovery.finishing",
            "messaging.chat.recovery.hint",
            "messaging.chat.recovery.key_missing",
            "messaging.chat.recovery.key_rejected",
            "messaging.chat.recovery.no_backup",
            "messaging.chat.recovery.no_password",
            "messaging.chat.recovery.recovering",
            "messaging.chat.recovery.rejected",
            "messaging.chat.recovery.starting",
            "messaging.chat.recovery.waiting",
            "messaging.chat.retry",
            "messaging.chat.select",
            "messaging.chat.sender_me",
            "messaging.chat.sender_them",
            "messaging.chat.share",
            "messaging.chat.share_error",
            "messaging.chat.share_saved",
            "messaging.chat.share_title",
            "messaging.chat.share_working",
            "messaging.chat.thread_title",
            "messaging.chat.unlock.body",
            "messaging.chat.unlock.degraded",
            "messaging.chat.unlock.error",
            "messaging.chat.unlock.idle",
            "messaging.chat.unlock.needs_password",
            "messaging.chat.unlock.no_backup",
            "messaging.chat.unlock.password",
            "messaging.chat.unlock.ready",
            "messaging.chat.unlock.submit",
            "messaging.chat.unlock.title",
            "messaging.chat.unlock.unavailable",
            "messaging.chat.unlock.unlocking",
            "messaging.chat.unlock.waiting",
            "messaging.chat.unlock.wrong_password",
            "messaging.chat.video.load",
            "messaging.chat.video.pick",
            "messaging.chat.video.preview",
            "messaging.chat.video.too_large",
            "messaging.chat.video.too_long",
            "messaging.chat.video.unavailable",
            "messaging.chat.video.unsupported",
            "messaging.chat.voice.cancel",
            "messaging.chat.voice.denied",
            "messaging.chat.voice.pause",
            "messaging.chat.voice.play",
            "messaging.chat.voice.preview",
            "messaging.chat.voice.record",
            "messaging.chat.voice.recording",
            "messaging.chat.voice.sending",
            "messaging.chat.voice.stop",
            "messaging.chat.voice.too_long",
            "messaging.chat.voice.unavailable",
            "messaging.chat.voice.unsupported",
            "messaging.description",
            "messaging.empty.body",
            "messaging.empty.title",
            "messaging.opener.description",
            "messaging.opener.frame_title",
            "messaging.opener.noscript",
            "messaging.opener.popup.blocked",
            "messaging.opener.popup.note",
            "messaging.opener.popup.open",
            "messaging.opener.skip",
            "messaging.opener.status.connected",
            "messaging.opener.status.error",
            "messaging.opener.status.waiting",
            "messaging.opener.title",
            "messaging.skip",
            "messaging.status.connected",
            "messaging.status.error",
            "messaging.status.locked",
            "messaging.status.waiting",
            "messaging.title",
            "messaging.unread.label",
            "nav.feed",
            "nav.notifications",
            "nav.people",
            "nav.primary",
            "nav.profile",
            "nav.rules",
            "notifications.description",
            "notifications.empty",
            "notifications.follow",
            "notifications.heading",
            "notifications.intro",
            "notifications.like",
            "notifications.list",
            "notifications.mention",
            "notifications.open",
            "notifications.refresh_error",
            "notifications.unread",
            "people.clear",
            "people.description",
            "people.empty",
            "people.found",
            "people.heading",
            "people.intro",
            "people.results",
            "people.search",
            "people.search_hint",
            "people.submit",
            "people.title",
            "people.view_profile",
            "profile.back",
            "profile.description",
            "profile.empty",
            "profile.not_found",
            "profile.own_description",
            "profile.own_posts",
            "profile.own_public",
            "profile.own_settings",
            "profile.own_title",
            "profile.posts",
            "profile.title",
            "rules.description",
            "rules.heading",
            "rules.intro",
            "rules.rule.1",
            "rules.rule.2",
            "rules.rule.3",
            "rules.rule.4",
            "rules.rule.5",
            "rules.title",
            "settings.back",
            "settings.code",
            "settings.code_hint",
            "settings.description",
            "settings.disable_intro",
            "settings.disable_legend",
            "settings.disable_password",
            "settings.disable_submit",
            "settings.enable_legend",
            "settings.enable_submit",
            "settings.enrollment_intro",
            "settings.error.expired",
            "settings.error.invalid",
            "settings.error.rate_limit",
            "settings.error.unavailable",
            "settings.intro",
            "settings.notice.disabled",
            "settings.notice.enabled",
            "settings.secret",
            "settings.security",
            "settings.security_intro",
            "settings.setup_legend",
            "settings.setup_password",
            "settings.setup_submit",
            "settings.title",
            "settings.uri",
            "site.name"
        ]
    );

    let (_, en_facts) =
        parse_message("chat.items.count", &en["chat.items.count"]).expect("en plural");
    let (_, ru_facts) =
        parse_message("chat.items.count", &ru["chat.items.count"]).expect("ru plural");
    let (_, ar_facts) =
        parse_message("chat.items.count", &ar["chat.items.count"]).expect("ar plural");
    assert_eq!(en_facts.placeholders, ru_facts.placeholders);
    assert_eq!(en_facts.placeholders, ar_facts.placeholders);
    let ru_categories = &ru_facts.plural_categories["count"];
    for category in ["one", "few", "many", "other"] {
        assert!(ru_categories.contains(category), "ru {category}");
    }
    let ar_categories = &ar_facts.plural_categories["count"];
    for category in ["zero", "one", "two", "few", "many", "other"] {
        assert!(ar_categories.contains(category), "ar {category}");
    }
}

fn parse_css_vars(css: &str) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    for line in css.lines() {
        let Some(rest) = line.trim().strip_prefix("--flora-") else {
            continue;
        };
        let Some((name, value)) = rest.split_once(':') else {
            continue;
        };
        let name = format!("--flora-{name}");
        let value = value.trim().trim_end_matches(';').to_string();
        vars.insert(name, value);
    }
    vars
}
