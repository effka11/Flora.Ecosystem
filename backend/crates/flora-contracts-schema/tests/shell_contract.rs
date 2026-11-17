//! Shell and BFF contract fixtures executed against the checked-in codegen.
//!
//! The generated modules are included from `apps/_shared/server/schema/`, which holds exactly
//! the bytes `cargo run -p flora-contracts-schema -- generate` writes, so a stale or hand-edited
//! generated file cannot pass (`documents/plan/w0b-scaffold-plan.md` §1.2, §1.4). `include!` is
//! used instead of `#[path]` modules because rustfmt follows `#[path]` modules and would rewrite
//! the generated files.

#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
mod bff_policy {
    include!("../../../../apps/_shared/server/schema/bff_policy.rs");
}

#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
mod shell_contract {
    include!("../../../../apps/_shared/server/schema/shell_contract.rs");
}

use bff_policy::BffPolicy;
use flora_contracts_schema::schema;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use shell_contract::{
    BridgeTicket, ClientCacheSnapshot, FormToken, RenderContext, SseEnvelope, UpstreamContext,
};

fn round_trip<T>(fixture: &str)
where
    T: DeserializeOwned + Serialize,
{
    let expected = schema::read_json(fixture).expect("fixture is JSON");
    let typed: T = serde_json::from_value(expected.clone())
        .unwrap_or_else(|error| panic!("{fixture}: fixture rejected: {error}"));
    let actual = serde_json::to_value(&typed).expect("fixture serializes");
    assert_eq!(actual, expected, "{fixture} does not round-trip");
}

fn with_extra_field(fixture: &str) -> Value {
    let mut value = schema::read_json(fixture).expect("fixture is JSON");
    value["extra"] = json!("not part of the contract");
    value
}

#[test]
fn shell_green_fixtures_round_trip() {
    round_trip::<UpstreamContext>(schema::SHELL_UPSTREAM_CONTEXT_GREEN);
    round_trip::<RenderContext>(schema::SHELL_RENDER_CONTEXT_GREEN);
    round_trip::<FormToken>(schema::SHELL_FORM_TOKEN_GREEN);
    round_trip::<BridgeTicket>(schema::SHELL_BRIDGE_TICKET_GREEN);
    round_trip::<SseEnvelope>(schema::SHELL_SSE_ENVELOPE_GREEN);
    round_trip::<ClientCacheSnapshot>(schema::SHELL_CACHE_SNAPSHOT_GREEN);
}

#[test]
fn bff_policy_green_fixture_round_trips() {
    round_trip::<BffPolicy>(schema::BFF_POLICY_GREEN);
}

#[test]
fn snapshot_version_mismatch_is_rejected() {
    let unknown =
        schema::read_json(schema::SHELL_CACHE_SNAPSHOT_UNKNOWN_VERSION).expect("fixture is JSON");

    assert!(
        serde_json::from_value::<ClientCacheSnapshot>(unknown).is_err(),
        "snapshot_version 2 must be rejected so the client discards the snapshot and fetches"
    );
}

#[test]
fn bff_policy_write_mode_is_rejected() {
    let red = schema::read_json(schema::BFF_POLICY_RED).expect("fixture is JSON");

    assert!(
        serde_json::from_value::<BffPolicy>(red).is_err(),
        "upstream_mode read-write must not be representable"
    );
}

#[test]
fn closed_contracts_reject_unknown_fields() {
    assert!(
        serde_json::from_value::<UpstreamContext>(with_extra_field(
            schema::SHELL_UPSTREAM_CONTEXT_GREEN
        ))
        .is_err()
    );
    assert!(
        serde_json::from_value::<RenderContext>(with_extra_field(
            schema::SHELL_RENDER_CONTEXT_GREEN
        ))
        .is_err()
    );
    assert!(
        serde_json::from_value::<FormToken>(with_extra_field(schema::SHELL_FORM_TOKEN_GREEN))
            .is_err()
    );
    assert!(
        serde_json::from_value::<BridgeTicket>(with_extra_field(schema::SHELL_BRIDGE_TICKET_GREEN))
            .is_err()
    );
    assert!(
        serde_json::from_value::<SseEnvelope>(with_extra_field(schema::SHELL_SSE_ENVELOPE_GREEN))
            .is_err()
    );
    assert!(
        serde_json::from_value::<ClientCacheSnapshot>(with_extra_field(
            schema::SHELL_CACHE_SNAPSHOT_GREEN
        ))
        .is_err()
    );
    assert!(
        serde_json::from_value::<BffPolicy>(with_extra_field(schema::BFF_POLICY_GREEN)).is_err()
    );
}

#[test]
fn upstream_context_stays_read_only_without_tokens() {
    let fixture = schema::read_json(schema::SHELL_UPSTREAM_CONTEXT_GREEN).expect("fixture is JSON");

    let mut write_mode = fixture.clone();
    write_mode["mode"] = json!("read-write");
    assert!(
        serde_json::from_value::<UpstreamContext>(write_mode).is_err(),
        "mode is const read"
    );

    let mut foreign_audience = fixture.clone();
    foreign_audience["aud"] = json!("web-form");
    assert!(
        serde_json::from_value::<UpstreamContext>(foreign_audience).is_err(),
        "aud is const web-upstream"
    );

    let mut token_bearing = fixture;
    token_bearing["access_token"] = json!("tokens never travel in an upstream context");
    assert!(
        serde_json::from_value::<UpstreamContext>(token_bearing).is_err(),
        "an upstream context cannot carry tokens"
    );
}

#[test]
fn form_token_is_single_use_and_anonymous_capable() {
    let green = schema::read_json(schema::SHELL_FORM_TOKEN_GREEN).expect("fixture is JSON");
    let token: FormToken = serde_json::from_value(green.clone()).expect("green token parses");
    assert!(*token.single_use, "single_use is const true");

    // Anonymous Gov/public form: binding is route/form/origin/exp only.
    let anonymous = json!({
        "value": "fwt1.payload.signature",
        "form_id": "statement-request",
        "route_scope": "gov/forms/statement",
        "exp": 1763340240,
        "single_use": true,
    });
    let parsed: FormToken =
        serde_json::from_value(anonymous.clone()).expect("anonymous form token parses");
    assert_eq!(
        serde_json::to_value(&parsed).expect("anonymous token serializes"),
        anonymous
    );

    let mut reusable = green;
    reusable["single_use"] = json!(false);
    assert!(
        serde_json::from_value::<FormToken>(reusable).is_err(),
        "a reusable form token is not representable"
    );
}

#[test]
fn bridge_ticket_is_128_bit_lowercase_hex() {
    let green = schema::read_json(schema::SHELL_BRIDGE_TICKET_GREEN).expect("fixture is JSON");
    serde_json::from_value::<BridgeTicket>(green.clone()).expect("green ticket parses");

    for bad in [
        "0123456789ABCDEF0123456789ABCDEF",
        "0123456789abcdef0123456789abcde",
        "0123456789abcdef0123456789abcdef0",
        "0123456789abcdef0123456789abcdeZ",
    ] {
        let mut value = green.clone();
        value["ticket"] = json!(bad);
        assert!(
            serde_json::from_value::<BridgeTicket>(value).is_err(),
            "ticket {bad} must be rejected"
        );
    }
}

#[test]
fn render_context_form_token_is_optional() {
    let mut value = schema::read_json(schema::SHELL_RENDER_CONTEXT_GREEN).expect("fixture is JSON");
    value
        .as_object_mut()
        .expect("fixture is an object")
        .remove("form_token");

    let parsed: RenderContext =
        serde_json::from_value(value.clone()).expect("render call without a form parses");
    assert!(parsed.form_token.is_none());
    assert_eq!(
        serde_json::to_value(&parsed).expect("render context serializes"),
        value
    );
}

#[test]
fn bff_policy_rejects_unknown_auth_edge() {
    let mut value = schema::read_json(schema::BFF_POLICY_GREEN).expect("fixture is JSON");
    value["auth_edge"] = json!("custom");

    assert!(serde_json::from_value::<BffPolicy>(value).is_err());
}
