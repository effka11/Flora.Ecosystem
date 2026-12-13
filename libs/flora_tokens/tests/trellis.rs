//! Loader, ledger and CLI tests for the client trellis placement SoT.
//!
//! Fixtures are written into a unique `std::env::temp_dir()` subdirectory
//! (no `tempfile` dependency) and removed when the fixture is dropped.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flora_tokens::{
    PlatformName, TrellisError, generate_trellis_css, generate_trellis_kotlin,
    generate_trellis_swift, grid_step_fine, load_trellis,
};
use flora_trellis::Platform;

const GRID_JSON: &str = r#"{
  "version": 1,
  "quantum": { "finePx": 5, "primaryPx": 15 },
  "web": { "cols": 128, "rows": 63, "scales": [0.6, 1.0] },
  "mobile": { "templates": [ { "id": "mobile-1", "scale": 1.0, "minShortSide": 0 } ] },
  "spxLadder": [2, 3]
}"#;

const COMMITTED_ROUTES_JSON: &str = r#"{
  "version": 1,
  "entries": [
    { "platform": "web", "path": "apps/web/app/page.tsx", "route": "/" }
  ]
}"#;

const SURFACES_JSON: &str = r#"{
  "version": 1,
  "surfaces": [
    { "platform": "web", "surface": "home", "layout": "design/layout/web/home.json" }
  ],
  "mapping": [
    { "platform": "web", "path": "apps/web/app/page.tsx", "surface": "home" }
  ]
}"#;

const NUDGES_JSON: &str = r#"{
  "version": 1,
  "nudges": [
    { "platform": "web", "surface": "home", "box": "card",
      "left": 0, "top": 0, "right": 1, "bottom": 0,
      "reason": "optical inset", "owner": "design" }
  ]
}"#;

const HOME_LAYOUT_JSON: &str = r#"{
  "surface": "home",
  "platform": "web",
  "frame": { "cols": 20, "rows": 10 },
  "boxes": [
    { "id": "root", "parent": null, "kind": "container",
      "anchor": { "left": 0, "top": 0, "right": 0, "bottom": 0 } },
    { "id": "card", "parent": "root", "kind": "content",
      "anchor": { "left": 1, "top": 1, "right": 1, "bottom": 1 },
      "nudge": { "right": 1, "reason": "optical inset", "owner": "design" } }
  ]
}"#;

/// Temporary repository fixture with a valid placement SoT.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn valid(tag: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "flora_tokens_trellis_{tag}_{}_{}_{}",
            std::process::id(),
            nanos,
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create fixture root");
        let fixture = Self { root };
        fixture.write("design/grid.json", GRID_JSON);
        fixture.write("design/layout/committed_routes.json", COMMITTED_ROUTES_JSON);
        fixture.write("design/layout/surfaces.json", SURFACES_JSON);
        fixture.write("design/layout/nudges.json", NUDGES_JSON);
        fixture.write("design/layout/web/home.json", HOME_LAYOUT_JSON);
        fixture
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn root_string(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture directory");
        }
        fs::write(path, contents).expect("write fixture file");
    }

    fn remove(&self, relative: &str) {
        fs::remove_file(self.root.join(relative)).expect("remove fixture file");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_flora-tokens-trellis"))
        .args(args)
        .output()
        .expect("flora-tokens-trellis runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_measurements(fixture: &Fixture, surface: &str, k: i32, boxes: &str) -> String {
    let json = format!(
        r#"{{
  "surface": "{surface}",
  "platform": "web",
  "k": {k},
  "boxes": [{boxes}]
}}"#
    );
    fixture.write("measurements.json", &json);
    fixture
        .root()
        .join("measurements.json")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn loads_valid_sources_and_reports_no_violations() {
    let fixture = Fixture::valid("happy");
    let sources = load_trellis(fixture.root()).expect("valid trellis SoT loads");
    assert_eq!(sources.layouts.len(), 1);
    assert_eq!(sources.committed_routes.entries.len(), 1);
    assert_eq!(sources.surfaces.surfaces.len(), 1);
    assert_eq!(sources.nudges.nudges.len(), 1);
    assert_eq!(sources.k_min.web, 3);
    assert_eq!(sources.k_min.gov, 3);
    assert_eq!(sources.k_min.mobile, 5);
    let layout = sources
        .layout(Platform::Web, "home")
        .expect("authored layout is indexed");
    assert_eq!(layout.boxes.len(), 2);

    let output = run_cli(&["validate", "--root", &fixture.root_string()]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    assert!(stdout(&output).contains("trellis validate: 1 layout(s), 0 violation(s)"));
}

#[test]
fn ledger_must_match_the_layout_exactly() {
    let fixture = Fixture::valid("ledger_mismatch");
    fixture.write(
        "design/layout/nudges.json",
        r#"{
  "version": 1,
  "nudges": [
    { "platform": "web", "surface": "home", "box": "card",
      "left": 0, "top": 0, "right": 0, "bottom": 0,
      "reason": "optical inset", "owner": "design" }
  ]
}"#,
    );
    let error = load_trellis(fixture.root()).expect_err("mismatched ledger is rejected");
    let message = error.to_string();
    assert!(
        matches!(error, TrellisError::Schema(_)),
        "unexpected error: {message}"
    );
    assert!(message.contains("nudges.json"), "{message}");
    assert!(message.contains("does not match"), "{message}");
    assert!(message.contains("card"), "{message}");
}

#[test]
fn ledger_orphans_and_duplicates_are_rejected() {
    let fixture = Fixture::valid("ledger_orphan");
    fixture.write(
        "design/layout/nudges.json",
        r#"{
  "version": 1,
  "nudges": [
    { "platform": "web", "surface": "home", "box": "card",
      "left": 0, "top": 0, "right": 1, "bottom": 0,
      "reason": "optical inset", "owner": "design" },
    { "platform": "web", "surface": "home", "box": "ghost",
      "left": 0, "top": 0, "right": 1, "bottom": 0,
      "reason": "stale", "owner": "design" }
  ]
}"#,
    );
    let error = load_trellis(fixture.root()).expect_err("orphan ledger entry is rejected");
    assert!(error.to_string().contains("ghost"), "{error}");

    let duplicate = Fixture::valid("ledger_duplicate");
    duplicate.write(
        "design/layout/nudges.json",
        r#"{
  "version": 1,
  "nudges": [
    { "platform": "web", "surface": "home", "box": "card",
      "left": 0, "top": 0, "right": 1, "bottom": 0,
      "reason": "optical inset", "owner": "design" },
    { "platform": "web", "surface": "home", "box": "card",
      "left": 0, "top": 0, "right": 1, "bottom": 0,
      "reason": "optical inset", "owner": "design" }
  ]
}"#,
    );
    let error = load_trellis(duplicate.root()).expect_err("duplicate ledger entry is rejected");
    assert!(error.to_string().contains("duplicate nudge"), "{error}");
}

#[test]
fn layout_for_an_undeclared_surface_is_rejected() {
    let fixture = Fixture::valid("undeclared_surface");
    fixture.write(
        "design/layout/web/ghost.json",
        r#"{
  "surface": "ghost",
  "platform": "web",
  "frame": { "cols": 20, "rows": 10 },
  "boxes": [
    { "id": "root", "parent": null, "kind": "container",
      "anchor": { "left": 0, "top": 0, "right": 0, "bottom": 0 } }
  ]
}"#,
    );
    let error = load_trellis(fixture.root()).expect_err("undeclared surface is rejected");
    assert!(error.to_string().contains("ghost"), "{error}");
    assert!(error.to_string().contains("surfaces.json"), "{error}");
}

#[test]
fn layout_platform_must_match_the_directory() {
    let fixture = Fixture::valid("platform_mismatch");
    fixture.write(
        "design/layout/web/home.json",
        &HOME_LAYOUT_JSON.replace("\"platform\": \"web\"", "\"platform\": \"gov\""),
    );
    let error = load_trellis(fixture.root()).expect_err("platform mismatch is rejected");
    assert!(
        error.to_string().contains("does not match the directory"),
        "{error}"
    );
}

#[test]
fn duplicate_surface_and_duplicate_route_keys_are_rejected() {
    let duplicate_surface = Fixture::valid("duplicate_surface");
    duplicate_surface.write(
        "design/layout/surfaces.json",
        r#"{
  "version": 1,
  "surfaces": [
    { "platform": "web", "surface": "home", "layout": "design/layout/web/home.json" },
    { "platform": "web", "surface": "home", "layout": "design/layout/web/home.json" }
  ],
  "mapping": [
    { "platform": "web", "path": "apps/web/app/page.tsx", "surface": "home" }
  ]
}"#,
    );
    let error = load_trellis(duplicate_surface.root()).expect_err("duplicate surface is rejected");
    assert!(error.to_string().contains("duplicate surface"), "{error}");

    let duplicate_route = Fixture::valid("duplicate_route");
    duplicate_route.write(
        "design/layout/committed_routes.json",
        r#"{
  "version": 1,
  "entries": [
    { "platform": "web", "path": "apps/web/app/page.tsx", "route": "/" },
    { "platform": "web", "path": "apps/web/app/page.tsx", "route": "/home" }
  ]
}"#,
    );
    let error = load_trellis(duplicate_route.root())
        .expect_err("duplicate committed route key is rejected");
    assert!(error.to_string().contains("duplicate key"), "{error}");
}

#[test]
fn mapping_must_cover_committed_routes_exactly_once() {
    let extra = Fixture::valid("mapping_extra");
    extra.write(
        "design/layout/surfaces.json",
        r#"{
  "version": 1,
  "surfaces": [
    { "platform": "web", "surface": "home", "layout": "design/layout/web/home.json" }
  ],
  "mapping": [
    { "platform": "web", "path": "apps/web/app/page.tsx", "surface": "home" },
    { "platform": "web", "path": "apps/web/app/ghost.tsx", "surface": "home" }
  ]
}"#,
    );
    let error = load_trellis(extra.root()).expect_err("uncommitted mapping key is rejected");
    assert!(
        error.to_string().contains("not in committed_routes.json"),
        "{error}"
    );

    let missing = Fixture::valid("mapping_missing");
    missing.write(
        "design/layout/surfaces.json",
        r#"{
  "version": 1,
  "surfaces": [
    { "platform": "web", "surface": "home", "layout": "design/layout/web/home.json" }
  ],
  "mapping": []
}"#,
    );
    let error = load_trellis(missing.root()).expect_err("unmapped committed route is rejected");
    assert!(
        error.to_string().contains("missing 1 committed route"),
        "{error}"
    );

    let no_reason = Fixture::valid("mapping_na_reason");
    no_reason.write(
        "design/layout/surfaces.json",
        r#"{
  "version": 1,
  "surfaces": [
    { "platform": "web", "surface": "home", "layout": "design/layout/web/home.json" }
  ],
  "mapping": [
    { "platform": "web", "path": "apps/web/app/page.tsx", "na": "entry" }
  ]
}"#,
    );
    let error = load_trellis(no_reason.root()).expect_err("N/A without a reason is rejected");
    assert!(error.to_string().contains("non-empty reason"), "{error}");
}

#[test]
fn unknown_json_keys_are_rejected() {
    let fixture = Fixture::valid("unknown_key");
    fixture.write(
        "design/layout/web/home.json",
        &HOME_LAYOUT_JSON.replace(
            "\"kind\": \"content\",",
            "\"kind\": \"content\", \"colour\": \"red\",",
        ),
    );
    let error = load_trellis(fixture.root()).expect_err("unknown JSON key is rejected");
    assert!(matches!(error, TrellisError::Json { .. }), "{error}");
    assert!(error.to_string().contains("unknown field"), "{error}");
}

#[test]
fn validate_cli_reports_violations_with_exit_code_one() {
    let fixture = Fixture::valid("violations");
    fixture.write(
        "design/layout/web/home.json",
        &HOME_LAYOUT_JSON.replace("\"right\": 1,", "\"right\": 3,"),
    );
    fixture.write(
        "design/layout/nudges.json",
        &NUDGES_JSON.replace("\"right\": 1,", "\"right\": 3,"),
    );

    let output = run_cli(&["validate", "--root", &fixture.root_string()]);
    assert_eq!(output.status.code(), Some(1), "stdout: {}", stdout(&output));
    let text = stdout(&output);
    assert!(
        text.contains("home: card: NudgeExceedsLimit:"),
        "stdout: {text}"
    );
    assert!(
        text.contains("trellis validate: 1 layout(s), 1 violation(s)"),
        "stdout: {text}"
    );
}

#[test]
fn schema_errors_exit_with_code_two() {
    let fixture = Fixture::valid("schema_exit");
    fixture.write(
        "design/layout/nudges.json",
        r#"{ "version": 1, "nudges": [ { "platform": "web" } ] }"#,
    );
    let output = run_cli(&["validate", "--root", &fixture.root_string()]);
    assert_eq!(output.status.code(), Some(2), "stdout: {}", stdout(&output));
    assert!(
        stderr(&output).contains("trellis validate:"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn conformance_happy_mismatch_and_missing_surface() {
    let fixture = Fixture::valid("conformance");

    let happy = write_measurements(
        &fixture,
        "home",
        3,
        r#"{ "id": "root", "left": 0, "top": 0, "right": 60, "bottom": 30 },
           { "id": "card", "left": 3, "top": 3, "right": 58, "bottom": 27 }"#,
    );
    let output = run_cli(&[
        "conformance",
        "--root",
        &fixture.root_string(),
        "--measurements",
        &happy,
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    assert!(stdout(&output).contains("0 mismatch(es)"));

    let mismatch = write_measurements(
        &fixture,
        "home",
        3,
        r#"{ "id": "root", "left": 0, "top": 0, "right": 60, "bottom": 30 },
           { "id": "card", "left": 3, "top": 3, "right": 57, "bottom": 27 }"#,
    );
    let output = run_cli(&[
        "conformance",
        "--root",
        &fixture.root_string(),
        "--measurements",
        &mismatch,
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stdout(&output).contains("card: EDGE expected=(3,3,58,27) actual=(3,3,57,27)"),
        "stdout: {}",
        stdout(&output)
    );

    let missing = write_measurements(
        &fixture,
        "ghost",
        3,
        r#"{ "id": "root", "left": 0, "top": 0, "right": 60, "bottom": 30 }"#,
    );
    let output = run_cli(&[
        "conformance",
        "--root",
        &fixture.root_string(),
        "--measurements",
        &missing,
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("no layout"), "{}", stderr(&output));
}

fn write_generated_artifacts(fixture: &Fixture) {
    let sources = load_trellis(fixture.root()).expect("fixture SoT loads");
    fixture.write(
        "libs/flora_tokens/generated/trellis.css",
        &generate_trellis_css(&sources),
    );
    fixture.write(
        "libs/flora_tokens/generated/trellis.kt",
        &generate_trellis_kotlin(&sources),
    );
    fixture.write(
        "libs/flora_tokens/generated/trellis.swift",
        &generate_trellis_swift(&sources),
    );
}

#[test]
fn generators_resolve_at_the_smallest_web_scale() {
    let fixture = Fixture::valid("kmin");
    fixture.write(
        "design/layout/web/home.json",
        &HOME_LAYOUT_JSON.replace("\"nudge\": { \"right\": 1,", "\"nudge\": { \"right\": 2,"),
    );
    fixture.write(
        "design/layout/nudges.json",
        &NUDGES_JSON.replace("\"right\": 1,", "\"right\": 2,"),
    );
    assert_eq!(grid_step_fine(0.6), 3);
    let sources = load_trellis(fixture.root()).expect("nudge limit is satisfied at k=3");
    assert_eq!(sources.k_min.web, 3);
    let css = generate_trellis_css(&sources);
    assert!(css.contains("--flora-trellis-nudge-right: 2px;"), "{css}");
    assert!(
        css.contains(".flora-trellis-web-home-card {\n  grid-column: 2 / span 18;"),
        "{css}"
    );
    assert!(
        css.contains(
            ".flora-trellis-web-home-card {\n  grid-column: 2 / span 18;\n  grid-row: 2 / span 8;"
        ),
        "{css}"
    );
}

#[test]
fn drift_cli_reports_current_stale_and_missing_artifacts() {
    let fixture = Fixture::valid("drift");
    write_generated_artifacts(&fixture);

    let output = run_cli(&["drift", "--root", &fixture.root_string()]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    assert!(stdout(&output).contains("trellis drift ok"));

    fixture.write("libs/flora_tokens/generated/trellis.kt", "// stale\n");
    let output = run_cli(&["drift", "--root", &fixture.root_string()]);
    assert_eq!(output.status.code(), Some(1), "stdout: {}", stdout(&output));
    let text = stdout(&output);
    assert!(
        text.contains("libs/flora_tokens/generated/trellis.kt"),
        "{text}"
    );
    assert!(text.contains("stale"), "{text}");

    fixture.remove("libs/flora_tokens/generated/trellis.kt");
    let output = run_cli(&["drift", "--root", &fixture.root_string()]);
    assert_eq!(output.status.code(), Some(2), "stdout: {}", stdout(&output));
    assert!(
        stderr(&output).contains("libs/flora_tokens/generated/trellis.kt"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn real_repository_loads_the_feed_layout() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sources = load_trellis(&repo_root).expect("real trellis SoT loads");
    assert_eq!(
        sources.layouts.len(),
        19,
        "ten web layouts and nine Gov layouts: download plus the nine shell surfaces"
    );
    assert_eq!(sources.layouts[0].layout.surface, "download");
    assert_eq!(sources.layouts[0].path, "design/layout/web/download.json");
    assert_eq!(sources.layouts[1].layout.surface, "feed");
    assert_eq!(sources.layouts[1].path, "design/layout/web/feed.json");
    assert_eq!(sources.layouts[2].layout.surface, "feed_compose");
    assert_eq!(
        sources.layouts[2].path,
        "design/layout/web/feed_compose.json"
    );
    assert_eq!(sources.layouts[3].layout.surface, "login");
    assert_eq!(sources.layouts[3].path, "design/layout/web/login.json");
    assert_eq!(sources.layouts[4].layout.surface, "notifications");
    assert_eq!(
        sources.layouts[4].path,
        "design/layout/web/notifications.json"
    );
    assert_eq!(sources.layouts[5].layout.surface, "people");
    assert_eq!(sources.layouts[5].path, "design/layout/web/people.json");
    assert_eq!(sources.layouts[6].layout.surface, "profile");
    assert_eq!(sources.layouts[6].path, "design/layout/web/profile.json");
    assert_eq!(sources.layouts[7].layout.surface, "profile_username");
    assert_eq!(
        sources.layouts[7].path,
        "design/layout/web/profile_username.json"
    );
    assert_eq!(sources.layouts[8].layout.surface, "rules");
    assert_eq!(sources.layouts[8].path, "design/layout/web/rules.json");
    assert_eq!(sources.layouts[9].layout.surface, "settings");
    assert_eq!(sources.layouts[9].path, "design/layout/web/settings.json");
    assert_eq!(sources.layouts[10].layout.surface, "circles");
    assert_eq!(sources.layouts[10].platform, PlatformName::Gov);
    assert_eq!(sources.layouts[10].path, "design/layout/gov/circles.json");
    assert_eq!(sources.layouts[11].layout.surface, "constitution");
    assert_eq!(sources.layouts[11].platform, PlatformName::Gov);
    assert_eq!(
        sources.layouts[11].path,
        "design/layout/gov/constitution.json"
    );
    for (index, surface) in [
        (10, "circles"),
        (11, "constitution"),
        (12, "journal"),
        (13, "login"),
        (14, "moderation"),
        (15, "overview"),
        (16, "proposals"),
        (17, "sortition"),
        (18, "treasury"),
    ] {
        assert_eq!(sources.layouts[index].platform, PlatformName::Gov);
        assert_eq!(sources.layouts[index].layout.surface, surface);
        assert_eq!(
            sources.layouts[index].path,
            format!("design/layout/gov/{surface}.json")
        );
        assert_eq!(
            sources.layouts[index].layout.boxes[0].id, "content",
            "the article is the top-level content box"
        );
        assert_eq!(sources.layouts[index].layout.boxes[1].id, "title");
    }
    assert_eq!(sources.committed_routes.entries.len(), 79);
    assert_eq!(sources.surfaces.surfaces.len(), 53);
    assert_eq!(sources.k_min.web, 3);
    assert_eq!(sources.k_min.gov, 3);
    assert_eq!(sources.k_min.mobile, 5);
}
