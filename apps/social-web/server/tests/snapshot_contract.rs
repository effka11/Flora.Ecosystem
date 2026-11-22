//! Cross-artifact contract for `ClientCacheSnapshot`: the shell schema parser
//! and the `wasm-entry` reader accept and reject exactly the same payloads.
//!
//! The shell parser is generated from `artifacts/contracts/shell`; the entry
//! cannot depend on the host shell crate, so it decodes the same closed shape
//! with `deny_unknown_fields`. This test is the drift gate between them.

use flora_shell::data_plane::parse_client_snapshot;
use social_web_wasm_entry::snapshot::{SnapshotOutcome, classify};

const GREEN: &str = include_str!(
    "../../../../artifacts/contracts/shell/fixtures/client_cache_snapshot.v1.green.json"
);
const UNKNOWN_VERSION: &str = include_str!(
    "../../../../artifacts/contracts/shell/fixtures/client_cache_snapshot.v2.unknown.json"
);

fn both_reject(payload: &str, label: &str) {
    assert!(
        parse_client_snapshot(payload.as_bytes()).is_err(),
        "shell accepted hostile snapshot: {label}"
    );
    assert_eq!(
        classify(Some(payload)),
        SnapshotOutcome::Invalid,
        "entry accepted hostile snapshot: {label}"
    );
}

#[test]
fn green_snapshot_is_accepted_by_both_parsers() {
    assert!(parse_client_snapshot(GREEN.as_bytes()).is_ok());
    assert!(matches!(classify(Some(GREEN)), SnapshotOutcome::Usable(_)));
}

#[test]
fn unknown_version_is_discarded_by_both_parsers() {
    assert!(parse_client_snapshot(UNKNOWN_VERSION.as_bytes()).is_err());
    assert_eq!(
        classify(Some(UNKNOWN_VERSION)),
        SnapshotOutcome::UnsupportedVersion { observed: 2 }
    );
}

#[test]
fn extra_and_secret_fields_are_rejected_by_both_parsers() {
    let base: serde_json::Value = serde_json::from_str(GREEN).expect("green json");

    let mut extra_top = base.clone();
    extra_top["tokens"] = serde_json::json!(["secret"]);
    both_reject(&extra_top.to_string(), "top-level tokens");

    let mut body = base.clone();
    body["entries"][0]["body"] = serde_json::json!("plaintext");
    both_reject(&body.to_string(), "message body");

    let mut attachments = base.clone();
    attachments["entries"][0]["attachments"] = serde_json::json!([{"name":"secret.png"}]);
    both_reject(&attachments.to_string(), "attachment name");

    let mut empty_id = base;
    empty_id["entries"][0]["id"] = serde_json::json!("");
    assert!(parse_client_snapshot(empty_id.to_string().as_bytes()).is_err());
    assert_eq!(
        classify(Some(&empty_id.to_string())),
        SnapshotOutcome::Invalid
    );
}

#[test]
fn public_routes_never_use_a_snapshot() {
    let outcome = classify(Some(GREEN));
    assert!(social_web_wasm_entry::snapshot::accept(&outcome, false).is_none());
    assert!(social_web_wasm_entry::snapshot::accept(&outcome, true).is_some());
}
