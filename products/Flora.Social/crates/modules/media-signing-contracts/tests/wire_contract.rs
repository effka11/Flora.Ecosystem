//! Wire contract of `media-signing-contracts`: green fixtures are accepted and round-trip,
//! red fixtures are rejected.
//!
//! Fixtures are shared with `artifacts/contracts/media-signing`, so the hand-authored schema and
//! the Rust DTOs are checked against the same documents. Rejection here mirrors the schema
//! constraints: closed objects (`additionalProperties: false`), closed enums, `minLength: 1`
//! for ids/url/kid and `minimum: 1` / `maximum: 3600` for `ttlSeconds`.

use std::fs;
use std::path::{Path, PathBuf};

use media_signing_contracts::{
    MediaSignBatchRequest, MediaSignBatchResponse, MediaSignRequest, MediaSignResponse,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|dir| dir.join("artifacts/contracts/media-signing/fixtures"))
        .find(|dir| dir.is_dir())
        .expect("repository fixtures at artifacts/contracts/media-signing/fixtures")
}

fn fixture(name: &str) -> Value {
    let path = fixtures_dir().join(name);
    let text =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn assert_green<T>(name: &str)
where
    T: DeserializeOwned + Serialize,
{
    let document = fixture(name);
    let parsed: T = serde_json::from_value(document.clone())
        .unwrap_or_else(|error| panic!("{name}: green fixture must be accepted: {error}"));
    let rendered = serde_json::to_value(&parsed).expect("DTO serializes");
    assert_eq!(rendered, document, "{name}: fixture must round-trip");
}

fn assert_red<T>(name: &str)
where
    T: DeserializeOwned,
{
    let document = fixture(name);
    assert!(
        serde_json::from_value::<T>(document).is_err(),
        "{name}: red fixture must be rejected"
    );
}

#[test]
fn green_fixtures_round_trip() {
    assert_green::<MediaSignRequest>("media_sign_request.green.json");
    assert_green::<MediaSignResponse>("media_sign_response.green.json");
    assert_green::<MediaSignBatchRequest>("media_sign_batch_request.green.json");
    assert_green::<MediaSignBatchResponse>("media_sign_batch_response.green.json");
}

#[test]
fn red_fixtures_are_rejected() {
    assert_red::<MediaSignRequest>("media_sign_request.red.zero_ttl.json");
    assert_red::<MediaSignRequest>("media_sign_request.red.extra_field.json");
    assert_red::<MediaSignResponse>("media_sign_response.red.empty_kid.json");
    assert_red::<MediaSignResponse>("media_sign_response.red.unknown_owner.json");
}
