//! Epoch-check contract coverage: green/red fixtures against the checked-in generated copy in
//! `flora-client-api-contracts` (`W2a1s`; ADR-16 rev 20.2 — owner `flora-messaging-contracts`,
//! generated copy `flora-client-api-contracts`).
//!
//! The generated module is included by path from the client crate, so a stale or hand-edited copy
//! cannot pass.

use flora_contracts_schema::generated::epoch_check::{
    FscpEpochCheckRequest, FscpEpochCheckResponse,
};
use flora_contracts_schema::schema;
use serde_json::json;

fn round_trip<T>(fixture: &str)
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let expected = schema::read_json(fixture).expect("fixture is JSON");
    let typed: T = serde_json::from_value(expected.clone())
        .unwrap_or_else(|error| panic!("{fixture}: fixture rejected: {error}"));
    let actual = serde_json::to_value(&typed).expect("fixture serializes");
    assert_eq!(actual, expected, "{fixture} does not round-trip");
}

#[test]
fn epoch_check_green_fixtures_round_trip() {
    round_trip::<FscpEpochCheckRequest>(schema::EPOCH_CHECK_REQUEST_GREEN);
    round_trip::<FscpEpochCheckResponse>(schema::EPOCH_CHECK_RESPONSE_GREEN);
}

#[test]
fn epoch_check_red_fixtures_are_rejected_by_the_generated_copy() {
    let request =
        schema::read_json(schema::EPOCH_CHECK_REQUEST_UNKNOWN_FIELD).expect("fixture is JSON");
    assert!(
        serde_json::from_value::<FscpEpochCheckRequest>(request).is_err(),
        "an undeclared field is not part of the epoch check request"
    );

    let negative =
        schema::read_json(schema::EPOCH_CHECK_REQUEST_NEGATIVE_EPOCH).expect("fixture is JSON");
    assert!(
        serde_json::from_value::<FscpEpochCheckRequest>(negative).is_err(),
        "counters are unsigned"
    );

    let response =
        schema::read_json(schema::EPOCH_CHECK_RESPONSE_MISSING_RE_UNLOCK).expect("fixture is JSON");
    assert!(
        serde_json::from_value::<FscpEpochCheckResponse>(response).is_err(),
        "reUnlockRequired is required"
    );

    let fractional =
        schema::read_json(schema::EPOCH_CHECK_RESPONSE_NON_INTEGER).expect("fixture is JSON");
    assert!(
        serde_json::from_value::<FscpEpochCheckResponse>(fractional).is_err(),
        "counters are integers"
    );
}

#[test]
fn counters_are_js_safe_integers_in_the_schema() {
    // typify 0.10 emits `u64` and cannot express a range narrower than the Rust type it picks, so
    // the schema — not the generated copy — enforces `Number.MAX_SAFE_INTEGER`.
    let schema_document = schema::read_json(schema::EPOCH_CHECK_SCHEMA).expect("schema is JSON");
    let definition = &schema_document["$defs"]["FscpEpochCheckRequest"];
    let unsafe_integer =
        schema::read_json(schema::EPOCH_CHECK_REQUEST_UNSAFE_INTEGER).expect("fixture is JSON");

    assert!(
        flora_contracts_schema::instance::validate_instance(
            schema::EPOCH_CHECK_SCHEMA,
            &schema_document,
            definition,
            &unsafe_integer,
        )
        .is_err(),
        "the schema must reject counters above the JS safe-integer range"
    );

    // The generated copy is deliberately wider; this pins the current typify behaviour so a
    // typify upgrade that starts enforcing the bound is noticed.
    assert!(
        serde_json::from_value::<FscpEpochCheckRequest>(unsafe_integer).is_ok(),
        "u64 accepts values above Number.MAX_SAFE_INTEGER"
    );
}

#[test]
fn epoch_check_wire_names_are_camel_case() {
    let request: FscpEpochCheckRequest = serde_json::from_value(
        schema::read_json(schema::EPOCH_CHECK_REQUEST_GREEN).expect("fixture"),
    )
    .expect("green request parses");

    let value = serde_json::to_value(&request).expect("request serializes");
    assert_eq!(value, json!({ "lastEpoch": 7, "lastSequence": 42 }));
    assert_eq!(request.last_epoch, 7);
    assert_eq!(request.last_sequence, 42);

    let response: FscpEpochCheckResponse = serde_json::from_value(
        schema::read_json(schema::EPOCH_CHECK_RESPONSE_GREEN).expect("fixture"),
    )
    .expect("green response parses");
    assert!(response.re_unlock_required);
    assert_eq!(response.current_epoch, 8);
    assert_eq!(response.current_sequence, 3);
}
