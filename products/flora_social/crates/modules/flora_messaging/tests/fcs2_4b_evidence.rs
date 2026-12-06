//! FCS2-4b evidence — groups v2 deferred (D17), franking v2 deferred (D68).
//!
//! Scans and wire-level assertions only: no production source, route, flag,
//! contract or migration is touched. Evidence document —
//! `documents/plan/fcs2_4b_evidence.md`.
//!
//! ```powershell
//! cargo test -p flora-messaging --test fcs2_4b_evidence
//! cargo test -p flora-messaging --features fcs2 --test fcs2_4b_evidence
//! ```

use std::path::{Path, PathBuf};

#[cfg(feature = "fcs2")]
use flora_messaging::application::{TaggedIngest, tagged_ingest_action};

/// v1 group HTTP surface owned by Messaging (`http/mod.rs`). The list is the
/// pre-cutover route table; `FCS2-7a` removes it at `FCS2-G2` (D17).
const GROUP_V1_ROUTES: &[&str] = &[
    "/api/messaging/groups",
    "/api/messaging/group-archive-flags",
    "/api/messaging/groups/{conversation_uuid}",
    "/api/messaging/groups/{conversation_uuid}/members",
    "/api/messaging/groups/{conversation_uuid}/members/{user_uuid}",
    "/api/messaging/groups/{conversation_uuid}/leave",
    "/api/messaging/groups/{conversation_uuid}/archive",
    "/api/messaging/groups/{conversation_uuid}/unarchive",
    "/api/messaging/groups/{conversation_uuid}/messages",
    "/api/messaging/groups/{conversation_uuid}/voice-assets",
    "/api/messaging/groups/{conversation_uuid}/image-assets",
    "/api/messaging/groups/{conversation_uuid}/read",
];

/// Every FCS-2 v2 Rust surface in the repository (files and directories).
const V2_SOURCE_PATHS: &[&str] = &[
    "products/fscp/crates/fscp_core/src/v2",
    "products/fscp/crates/fscp_crypto/src/v2",
    "products/fscp/crates/fscp_client/src/v2",
    "products/flora_client/crates/flora_client_fscp/src/v2.rs",
    "products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2",
];

/// Group v2 sender-key construction, distribution and receive symbols. `§12`
/// names them for v2.1/post-G2 only; none may exist in a v2 surface at G1/G2.
const GROUP_V2_SYMBOLS: &[&str] = &[
    "fscpg2:",
    "flora.fscp.v2.sender-key",
    "group-sender-key",
    "GroupSenderKey",
    "FSCP_V2_MAX_GROUP_SKIP",
    "senderKeyId",
    "senderKeyGeneration",
    "sender_key_id_v2",
];

/// Franking v2 receipt/server-key/disclosure symbols (`§15`). The untagged wire
/// fields `frankTagBase64Url`/`frankingKeyBase64Url` and `frank:-` AAD are part of
/// `§6` and stay allowed; these symbols are the deferred implementation.
const FRANKING_V2_SYMBOLS: &[&str] = &[
    "franking-receipt.v2",
    "FscpFrankingTupleV2",
    "FrankReceiptContextV2",
    "frank_receipt_payload_v2",
    "frank_tag_v2",
    "fscp_v2_franking",
    "fscp_v2_receipt",
    "serverKeyId",
    "receiptPayloadBase64Url",
    "receiptId",
];

fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR = <root>/products/flora_social/crates/modules/flora_messaging.
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for _ in 0..5 {
        assert!(path.pop(), "repo root above {path:?}");
    }
    path
}

fn read_repo_file(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .replace("\r\n", "\n")
}

fn is_test_source(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    name == "tests.rs" || name.ends_with("_tests.rs")
}

fn collect_rust_sources(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if path.extension().and_then(|ext| ext.to_str()) == Some("rs") && !is_test_source(path) {
            out.push(path.to_path_buf());
        }
        return;
    }
    let entries = std::fs::read_dir(path)
        .unwrap_or_else(|error| panic!("read_dir {}: {error}", path.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| panic!("dir entry {}: {error}", path.display()));
        collect_rust_sources(&entry.path(), out);
    }
}

fn v2_source_files() -> Vec<PathBuf> {
    let root = repo_root();
    let mut files = Vec::new();
    for relative in V2_SOURCE_PATHS {
        let path = root.join(relative);
        assert!(path.exists(), "missing v2 source path {relative}");
        collect_rust_sources(&path, &mut files);
    }
    // A vacuous scan is not evidence: the FCS-2 surface is a large non-test set.
    assert!(
        files.len() >= 50,
        "expected the full FCS-2 v2 source set, found {}",
        files.len()
    );
    files
}

#[test]
fn group_v1_routes_and_wire_prefix_are_unchanged() {
    let http =
        read_repo_file("products/flora_social/crates/modules/flora_messaging/src/http/mod.rs");
    for route in GROUP_V1_ROUTES {
        assert!(
            http.contains(route),
            "v1 group route {route} is missing from http/mod.rs"
        );
    }
    assert!(
        http.contains("get(get_group_messages).post(post_group_message)"),
        "group send/read are not mounted on one route"
    );
    assert!(
        http.contains("post(mark_group_read)"),
        "group read marker route handler is missing"
    );

    let contracts = read_repo_file("products/fscp/crates/fscp_contracts/src/lib.rs");
    assert!(
        contracts.contains(r#"pub const GROUP_WIRE_PREFIX: &str = "fscpg1:";"#),
        "v1 group wire prefix changed"
    );
    let group_core = read_repo_file("products/fscp/crates/fscp_core/src/group.rs");
    assert!(
        group_core.contains("fscpg1:"),
        "v1 group validator no longer pins the fscpg1 prefix"
    );
}

#[test]
fn no_group_sender_key_symbols_in_v2_sources() {
    for path in v2_source_files() {
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        for symbol in GROUP_V2_SYMBOLS {
            assert!(
                !source.contains(symbol),
                "{} contains forbidden group-v2 symbol {symbol:?}",
                path.display()
            );
        }
    }

    // Positive control: the v1 surface exists and is not what this scan reads.
    let v1_group = read_repo_file("products/fscp/crates/fscp_core/src/group.rs");
    assert!(v1_group.contains("fscpg1:"));
}

#[test]
fn no_franking_v2_receipt_or_server_key_symbols_in_v2_sources() {
    for path in v2_source_files() {
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        for symbol in FRANKING_V2_SYMBOLS {
            assert!(
                !source.contains(symbol),
                "{} contains forbidden franking-v2 symbol {symbol:?}",
                path.display()
            );
        }
    }

    // Positive control: the §6 untagged wire field is present and allowed.
    let aad = read_repo_file("products/fscp/crates/fscp_core/src/v2/aad.rs");
    assert!(aad.contains("FRANK_FIELD_ABSENT_V2"));
    let envelope = read_repo_file("products/fscp/crates/fscp_core/src/v2/envelope.rs");
    assert!(envelope.contains("frankTagBase64Url"));
}

#[test]
fn v2_module_and_routes_stay_behind_the_fcs2_feature() {
    let application = read_repo_file(
        "products/flora_social/crates/modules/flora_messaging/src/application/mod.rs",
    );
    assert!(
        application.contains("#[cfg(feature = \"fcs2\")]\npub mod fscp_v2;"),
        "fscp_v2 must stay compiled only under the fcs2 feature"
    );
    assert!(application.contains("\nmod e2e;\n"));
    assert!(application.contains("\nmod groups;\n"));
    assert!(
        !application.contains("#[cfg(feature = \"fcs2\")]\nmod groups;"),
        "the v1 group surface must not be fcs2-gated"
    );

    let http =
        read_repo_file("products/flora_social/crates/modules/flora_messaging/src/http/mod.rs");
    assert!(http.contains("#[cfg(feature = \"fcs2\")]\nmod e2e_v2;"));
    assert!(http.contains("\nmod e2e;\n"));

    let module = read_repo_file("products/flora_social/crates/modules/flora_messaging/src/lib.rs");
    assert!(
        module.contains("#[cfg(feature = \"fcs2\")]\n    let fscp_v2_store"),
        "the v2 store must only be built for the fcs2 profile"
    );
    assert!(
        module.contains("#[cfg(not(feature = \"fcs2\"))]\n    let conversations"),
        "the default profile must keep the v1 conversation service"
    );
}

#[test]
fn untagged_send_policy_is_shared_by_both_profiles() {
    for path in [
        "products/flora_social/crates/modules/flora_messaging/src/application/conversations.rs",
        "products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/send.rs",
    ] {
        let source = read_repo_file(path);
        assert!(
            source.contains("tagged_ingest_action("),
            "{path} no longer uses the shared franking ingest policy"
        );
        assert!(
            source.contains("SigningUnavailable"),
            "{path} lost the fail-closed branch"
        );
    }
}

#[test]
fn emit_frank_tag_stays_off_in_production_callers() {
    let rust_chat = read_repo_file("apps/social_web/wasm_entry/src/chat_crypto.rs");
    assert!(
        rust_chat.contains("emit_frank_tag: false"),
        "the Rust chat caller must keep emitFrankTag off"
    );

    // The web chat no longer owns a TypeScript builder: the only remaining TS builder is the
    // `@flora/fscp` SoT package, which the transitional non-chat paths still consume.
    let ts_envelope = read_repo_file("products/fscp/ts/src/envelope.ts");
    assert!(
        ts_envelope.contains("emitFrankTag?: boolean;"),
        "legacy TS builder no longer exposes the explicit flag"
    );
    assert!(
        ts_envelope.contains("params.emitFrankTag ?"),
        "legacy TS builder must generate franking material only on the explicit flag"
    );
    assert!(
        !ts_envelope.contains("emitFrankTag: true"),
        "legacy TS builder must not hard-enable tag emission"
    );
}

#[cfg(feature = "fcs2")]
#[test]
fn untagged_v2_golden_is_accepted_with_emit_frank_tag_off() {
    use fscp_core::v2::envelope::parse_fscp2_wire_v2;
    use fscp_core::v2::plaintext::validate_message_plaintext_v2;

    let golden: serde_json::Value = serde_json::from_str(&read_repo_file(
        "tools/fscp_harness/goldens/envelope_v2.json",
    ))
    .expect("envelope_v2.json");
    let message = &golden["message"];

    assert!(
        message["envelope"]["frankTagBase64Url"].is_null(),
        "the harness v2 golden must stay untagged"
    );
    let plaintext: serde_json::Value =
        serde_json::from_str(message["plaintextJson"].as_str().expect("plaintextJson"))
            .expect("plaintext json");
    assert!(
        plaintext["frankingKeyBase64Url"].is_null(),
        "untagged plaintext carries no franking key"
    );
    validate_message_plaintext_v2(&plaintext).expect("untagged plaintext is valid §6.2");

    let wire = message["wire"].as_str().expect("wire");
    let envelope = parse_fscp2_wire_v2(wire).expect("untagged v2 wire parses");
    assert!(envelope.frank_tag_base64_url.is_none());

    // The v2 send path's only franking gate is this policy function.
    let send = read_repo_file(
        "products/flora_social/crates/modules/flora_messaging/src/application/fscp_v2/send.rs",
    );
    assert!(send.contains("tagged_ingest_action("));
    assert!(send.contains("TaggedIngest::FailClosed"));

    // Untagged is accepted with or without a server signer (D16/D68).
    assert_eq!(tagged_ingest_action(false, false), TaggedIngest::Untagged);
    assert_eq!(tagged_ingest_action(false, true), TaggedIngest::Untagged);
    // Only a tagged wire without a signer is rejected.
    assert_eq!(tagged_ingest_action(true, false), TaggedIngest::FailClosed);
    assert_eq!(tagged_ingest_action(true, true), TaggedIngest::Sign);
}
