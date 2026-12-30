//! Auth contract coverage: green/red fixtures against the checked-in codegen of
//! `artifacts/contracts/auth/auth.schema.json` (`W2a1s`; `architecture.md` §4.3).
//!
//! The types come from `backend/crates/flora_contracts_schema/generated/auth_contract.rs`, which
//! holds exactly the bytes `cargo run -p flora-contracts-schema -- generate` writes.

use flora_contracts_schema::generated::auth_contract::{
    DisableTwoFactorRequest, LoginRequest, LoginResponse, MeResponse, RefreshRequest,
    TwoFactorChallengeResponse, TwoFactorCodeRequest, TwoFactorPasswordRequest,
    TwoFactorSetupResponse,
};
use flora_contracts_schema::schema;
use serde_json::{Value, json};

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

fn rejected<T>(fixture: &str, why: &str)
where
    T: serde::de::DeserializeOwned,
{
    let value = schema::read_json(fixture).expect("fixture is JSON");
    assert!(
        serde_json::from_value::<T>(value).is_err(),
        "{fixture}: red fixture was accepted — {why}"
    );
}

#[test]
fn auth_green_fixtures_round_trip() {
    round_trip::<LoginRequest>(schema::AUTH_LOGIN_REQUEST_GREEN);
    round_trip::<LoginResponse>(schema::AUTH_LOGIN_RESPONSE_GREEN);
    round_trip::<MeResponse>(schema::AUTH_ME_RESPONSE_GREEN);
    round_trip::<RefreshRequest>(schema::AUTH_REFRESH_REQUEST_GREEN);
    round_trip::<TwoFactorChallengeResponse>(schema::AUTH_TWO_FACTOR_CHALLENGE_GREEN);
    round_trip::<TwoFactorPasswordRequest>(schema::AUTH_TWO_FACTOR_PASSWORD_REQUEST_GREEN);
    round_trip::<TwoFactorCodeRequest>(schema::AUTH_TWO_FACTOR_CODE_REQUEST_GREEN);
    round_trip::<DisableTwoFactorRequest>(schema::AUTH_DISABLE_TWO_FACTOR_REQUEST_GREEN);
    round_trip::<TwoFactorSetupResponse>(schema::AUTH_TWO_FACTOR_SETUP_RESPONSE_GREEN);
}

#[test]
fn auth_red_fixtures_are_rejected() {
    rejected::<LoginRequest>(
        schema::AUTH_LOGIN_REQUEST_UNKNOWN_FIELD,
        "the login request is closed",
    );
    rejected::<LoginRequest>(
        schema::AUTH_LOGIN_REQUEST_NON_STRING_PASSWORD,
        "password is a nullable string",
    );
    rejected::<LoginResponse>(
        schema::AUTH_LOGIN_RESPONSE_MISSING_TOKEN_TYPE,
        "tokenType is required",
    );
    rejected::<MeResponse>(
        schema::AUTH_ME_RESPONSE_UNKNOWN_FIELD,
        "the me response is closed",
    );
    rejected::<MeResponse>(
        schema::AUTH_ME_RESPONSE_MISSING_USER_UUID,
        "userUuid is required",
    );
    rejected::<TwoFactorChallengeResponse>(
        schema::AUTH_TWO_FACTOR_CHALLENGE_NON_BOOLEAN,
        "requiresTwoFactor is a boolean",
    );
    rejected::<TwoFactorSetupResponse>(
        schema::AUTH_TWO_FACTOR_SETUP_MISSING_URI,
        "otpAuthUri is required",
    );
}

#[test]
fn nullable_fields_accept_explicit_null() {
    let explicit: LoginRequest = serde_json::from_value(json!({
        "email": null,
        "phone": null,
        "password": null,
        "twoFactorCode": null,
    }))
    .expect("explicit nulls are valid login fields");
    assert!(explicit.email.is_none(), "null email is an absent email");

    let challenge: TwoFactorChallengeResponse =
        serde_json::from_value(json!({ "requiresTwoFactor": true, "error": null }))
            .expect("error is explicitly nullable");
    assert!(challenge.error.is_none());
}

#[test]
fn wire_names_are_camel_case() {
    let response: LoginResponse = serde_json::from_value(
        schema::read_json(schema::AUTH_LOGIN_RESPONSE_GREEN).expect("fixture"),
    )
    .expect("green login response parses");
    let value = serde_json::to_value(&response).expect("login response serializes");

    let mut keys = value
        .as_object()
        .expect("login response is an object")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "accessToken",
            "expiresAt",
            "refreshToken",
            "requiresProfileCompletion",
            "tokenType",
        ]
    );
    assert_eq!(response.token_type, "Bearer");
}

#[test]
fn optional_fields_may_be_absent() {
    let mut value = schema::read_json(schema::AUTH_DISABLE_TWO_FACTOR_REQUEST_GREEN)
        .expect("disable 2FA fixture is JSON");
    value
        .as_object_mut()
        .expect("fixture is an object")
        .remove("code");

    let parsed: DisableTwoFactorRequest =
        serde_json::from_value(value.clone()).expect("code is optional");
    assert!(parsed.code.is_none());
    assert_eq!(
        serde_json::to_value(&parsed).expect("request serializes"),
        value
    );
}

#[test]
fn closed_objects_reject_unknown_fields() {
    let mut login = schema::read_json(schema::AUTH_LOGIN_REQUEST_GREEN).expect("fixture is JSON");
    login["rememberMe"] = json!(true);
    assert!(serde_json::from_value::<LoginRequest>(login).is_err());

    let mut response =
        schema::read_json(schema::AUTH_TWO_FACTOR_SETUP_RESPONSE_GREEN).expect("fixture is JSON");
    response["issuer"] = json!("FLORA");
    assert!(serde_json::from_value::<TwoFactorSetupResponse>(response).is_err());
}

#[test]
fn two_factor_setup_response_keeps_both_fields() {
    let green: TwoFactorSetupResponse = serde_json::from_value(
        schema::read_json(schema::AUTH_TWO_FACTOR_SETUP_RESPONSE_GREEN).expect("fixture is JSON"),
    )
    .expect("green setup response parses");

    assert_eq!(green.secret, "JBSWY3DPEHPK3PXP");
    assert!(green.otp_auth_uri.starts_with("otpauth://totp/FLORA:"));
}

#[test]
fn empty_objects_are_valid_requests() {
    // Every login field is optional: a wrong password is a server-side 401, not a wire error.
    let empty: Value = json!({});
    assert!(serde_json::from_value::<LoginRequest>(empty.clone()).is_ok());
    assert!(serde_json::from_value::<RefreshRequest>(empty).is_ok());
}
