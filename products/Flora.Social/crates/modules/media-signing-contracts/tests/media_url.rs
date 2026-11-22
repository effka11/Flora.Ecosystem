//! Signed media URL contract: canonical string, URL shape and the
//! expiry/scope/owner rules from `documents/media/signed-urls.md` §2, §3, §7.

use media_signing_contracts::{
    MEDIA_PUBLIC_URL_MAX_TTL_SECONDS, MEDIA_URL_CLOCK_SKEW_SECONDS, MEDIA_USER_URL_MAX_TTL_SECONDS,
    MediaOwnerModule, MediaSignBatchRequest, MediaSignBatchResponse, MediaSignRequest,
    MediaSignResponse, MediaSignScope, MediaUrl, MediaUrlClaims, MediaUrlError,
    validate_media_sign_batch, validate_media_sign_response,
};

const ORIGIN: &str = "https://media.flora-s.net";
const NOW: i64 = 1_893_456_000;
const SIGNATURE: &str = "ZmFrZS1zaWduYXR1cmU";
const CONTENT_ID: &str = "cnt_01900000-0000-7000-8000-0000000000a1";
const MESSAGING_ID: &str = "msg_01900000-0000-7000-8000-0000000000b2";
const USER_ID: &str = "01900000-0000-7000-8000-0000000000c3";

fn user_claims(exp: i64) -> MediaUrlClaims {
    MediaUrlClaims::new(MESSAGING_ID, MediaSignScope::User, exp, USER_ID).expect("user claims")
}

fn public_claims(exp: i64) -> MediaUrlClaims {
    MediaUrlClaims::new(CONTENT_ID, MediaSignScope::Public, exp, "").expect("public claims")
}

fn user_url(exp: i64) -> String {
    MediaUrl::format(user_claims(exp), "messaging:k1", SIGNATURE, ORIGIN).expect("user url")
}

fn public_url(exp: i64) -> String {
    MediaUrl::format(public_claims(exp), "content:k7", SIGNATURE, ORIGIN).expect("public url")
}

fn response(url: String, kid: &str, owner: MediaOwnerModule, exp: i64) -> MediaSignResponse {
    MediaSignResponse {
        url,
        kid: kid.to_string(),
        owner_module: owner,
        exp,
    }
}

#[test]
fn canonical_string_is_frozen() {
    assert_eq!(
        user_claims(NOW + 60).canonical_string(),
        format!("{MESSAGING_ID}\nuser\n{}\n{USER_ID}", NOW + 60)
    );
    assert_eq!(
        public_claims(NOW + 600).canonical_string(),
        format!("{CONTENT_ID}\npublic\n{}\n", NOW + 600)
    );
}

#[test]
fn any_claim_change_changes_the_canonical_string() {
    let base = user_claims(NOW + 60).canonical_string();
    let variants = [
        MediaUrlClaims::new(CONTENT_ID, MediaSignScope::User, NOW + 60, USER_ID)
            .expect("media")
            .canonical_string(),
        MediaUrlClaims::new(MESSAGING_ID, MediaSignScope::Public, NOW + 60, "")
            .expect("scope")
            .canonical_string(),
        user_claims(NOW + 61).canonical_string(),
        MediaUrlClaims::new(
            MESSAGING_ID,
            MediaSignScope::User,
            NOW + 60,
            "01900000-0000-7000-8000-0000000000c4",
        )
        .expect("uid")
        .canonical_string(),
    ];
    for variant in variants {
        assert_ne!(base, variant);
    }
}

#[test]
fn formats_and_parses_the_contract_url() {
    let url = user_url(NOW + 60);
    assert_eq!(
        url,
        format!(
            "{ORIGIN}/m/{MESSAGING_ID}?exp={}&kid=messaging:k1&scope=user&uid={USER_ID}&sig={SIGNATURE}",
            NOW + 60
        )
    );
    let parsed = MediaUrl::parse(&url).expect("parse");
    assert_eq!(parsed.origin(), Some(ORIGIN));
    assert_eq!(parsed.kid(), "messaging:k1");
    assert_eq!(parsed.signature(), SIGNATURE);
    assert_eq!(parsed.exp(), NOW + 60);
    assert_eq!(parsed.claims().media_id(), MESSAGING_ID);
    assert_eq!(parsed.claims().scope(), MediaSignScope::User);
    assert_eq!(parsed.claims().user_id(), USER_ID);
    assert_eq!(parsed.claims().owner_module(), MediaOwnerModule::Messaging);

    let public = public_url(NOW + 600);
    assert!(public.contains("&uid=&sig="));
    let parsed = MediaUrl::parse(&public).expect("public parse");
    assert_eq!(parsed.claims().user_id(), "");
    assert_eq!(parsed.claims().owner_module(), MediaOwnerModule::Content);
}

#[test]
fn parses_rooted_paths_and_tolerates_parameter_order() {
    let rooted = format!(
        "/m/{MESSAGING_ID}?sig={SIGNATURE}&uid={USER_ID}&scope=user&kid=messaging:k1&exp={}",
        NOW + 60
    );
    let parsed = MediaUrl::parse(&rooted).expect("rooted");
    assert_eq!(parsed.origin(), None);
    assert_eq!(parsed.claims().media_id(), MESSAGING_ID);
}

#[test]
fn expiry_uses_the_clock_skew_and_scope_caps() {
    assert!(user_claims(NOW).validate(NOW).is_ok());
    assert!(user_claims(NOW - 59).validate(NOW).is_ok());
    assert_eq!(
        user_claims(NOW - MEDIA_URL_CLOCK_SKEW_SECONDS).validate(NOW),
        Err(MediaUrlError::Expired)
    );
    assert_eq!(
        user_claims(NOW + MEDIA_USER_URL_MAX_TTL_SECONDS + MEDIA_URL_CLOCK_SKEW_SECONDS + 1)
            .validate(NOW),
        Err(MediaUrlError::TtlTooLong)
    );
    assert!(
        public_claims(NOW + MEDIA_PUBLIC_URL_MAX_TTL_SECONDS + MEDIA_URL_CLOCK_SKEW_SECONDS)
            .validate(NOW)
            .is_ok()
    );
    assert_eq!(
        public_claims(NOW + MEDIA_PUBLIC_URL_MAX_TTL_SECONDS + MEDIA_URL_CLOCK_SKEW_SECONDS + 1)
            .validate(NOW),
        Err(MediaUrlError::TtlTooLong)
    );
}

#[test]
fn scope_uid_rules_are_enforced() {
    assert_eq!(
        MediaUrlClaims::new(MESSAGING_ID, MediaSignScope::User, NOW + 60, "").err(),
        Some(MediaUrlError::MissingUid)
    );
    assert_eq!(
        MediaUrlClaims::new(CONTENT_ID, MediaSignScope::Public, NOW + 60, USER_ID).err(),
        Some(MediaUrlError::UnexpectedUid)
    );
    assert_eq!(
        MediaUrlClaims::new("plain-uuid", MediaSignScope::Public, NOW + 60, "").err(),
        Some(MediaUrlError::UnknownOwner("plain-uuid".to_string()))
    );
    assert_eq!(
        MediaUrlClaims::new("cnt_a\nb", MediaSignScope::Public, NOW + 60, "").err(),
        Some(MediaUrlError::InvalidMediaId)
    );
    assert_eq!(
        MediaUrlClaims::new("", MediaSignScope::Public, NOW + 60, "").err(),
        Some(MediaUrlError::EmptyMediaId)
    );
    assert!(MediaUrlClaims::new(CONTENT_ID, MediaSignScope::Public, 0, "").is_err());
}

#[test]
fn owner_namespace_selects_the_signing_module() {
    assert_eq!(
        MediaOwnerModule::from_media_id(CONTENT_ID),
        Ok(MediaOwnerModule::Content)
    );
    assert_eq!(
        MediaOwnerModule::from_media_id(MESSAGING_ID),
        Ok(MediaOwnerModule::Messaging)
    );
    assert_eq!(
        MediaOwnerModule::from_media_id("img_0190"),
        Err(MediaUrlError::UnknownOwner("img_0190".to_string()))
    );
    assert_eq!(
        MediaOwnerModule::from_kid("content:k7"),
        Ok(MediaOwnerModule::Content)
    );
    assert_eq!(
        MediaOwnerModule::from_kid("messaging:k1"),
        Ok(MediaOwnerModule::Messaging)
    );
    assert_eq!(
        MediaOwnerModule::from_kid("content:"),
        Err(MediaUrlError::InvalidKid)
    );
    assert_eq!(
        MediaOwnerModule::from_kid("k1"),
        Err(MediaUrlError::InvalidKid)
    );
    assert!(MediaOwnerModule::Content.owns_kid("content:k7"));
    assert!(!MediaOwnerModule::Content.owns_kid("messaging:k1"));
    assert_eq!(MediaOwnerModule::Content.media_id_prefix(), "cnt_");
    assert_eq!(MediaOwnerModule::Messaging.kid_namespace(), "messaging:");
}

#[test]
fn kid_namespace_must_match_the_media_owner() {
    assert_eq!(
        MediaUrl::format(user_claims(NOW + 60), "content:k7", SIGNATURE, ORIGIN).err(),
        Some(MediaUrlError::KidOwnerMismatch {
            media_id_owner: MediaOwnerModule::Messaging,
            kid_owner: MediaOwnerModule::Content,
        })
    );
    let url = format!(
        "{ORIGIN}/m/{MESSAGING_ID}?exp={}&kid=content:k7&scope=user&uid={USER_ID}&sig={SIGNATURE}",
        NOW + 60
    );
    assert!(matches!(
        MediaUrl::parse(&url),
        Err(MediaUrlError::KidOwnerMismatch { .. })
    ));
}

#[test]
fn rejects_malformed_urls() {
    let exp = NOW + 60;
    for (url, expected) in [
        (
            format!("{ORIGIN}/m/{MESSAGING_ID}"),
            MediaUrlError::InvalidUrl("missing query string"),
        ),
        (
            format!(
                "{ORIGIN}/x/{MESSAGING_ID}?exp={exp}&kid=messaging:k1&scope=user&uid={USER_ID}&sig={SIGNATURE}"
            ),
            MediaUrlError::InvalidUrl("path must start with /m/"),
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}/extra?exp={exp}&kid=messaging:k1&scope=user&uid={USER_ID}&sig={SIGNATURE}"
            ),
            MediaUrlError::InvalidUrl("media id must be a single segment"),
        ),
        (
            format!(
                "http://media.flora-s.net/m/{MESSAGING_ID}?exp={exp}&kid=messaging:k1&scope=user&uid={USER_ID}&sig={SIGNATURE}"
            ),
            MediaUrlError::InvalidUrl("media origin must use https"),
        ),
        (
            format!("https://user@media.flora-s.net/m/{MESSAGING_ID}?exp={exp}"),
            MediaUrlError::InvalidUrl("invalid media origin"),
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}?exp={exp}&kid=messaging:k1&scope=user&uid={USER_ID}"
            ),
            MediaUrlError::MissingParam("sig"),
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}?exp={exp}&exp={exp}&kid=messaging:k1&scope=user&uid={USER_ID}&sig={SIGNATURE}"
            ),
            MediaUrlError::DuplicateParam("exp".to_string()),
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}?exp={exp}&kid=messaging:k1&scope=user&uid={USER_ID}&sig={SIGNATURE}&cache=1"
            ),
            MediaUrlError::UnknownParam("cache".to_string()),
        ),
        (
            format!(
                "{ORIGIN}/m/msg_%32?exp={exp}&kid=messaging:k1&scope=user&uid={USER_ID}&sig={SIGNATURE}"
            ),
            MediaUrlError::InvalidUrl("forbidden characters"),
        ),
        (
            format!("{ORIGIN}/m/{}?exp={exp}#frag", MESSAGING_ID),
            MediaUrlError::InvalidUrl("forbidden characters"),
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}?exp=-1&kid=messaging:k1&scope=user&uid={USER_ID}&sig={SIGNATURE}"
            ),
            MediaUrlError::InvalidUrl("exp must be unix seconds"),
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}?exp={exp}&kid=messaging:k1&scope=admin&uid={USER_ID}&sig={SIGNATURE}"
            ),
            MediaUrlError::InvalidScope("admin".to_string()),
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}?exp={exp}&kid=messaging:k1&scope=user&uid={USER_ID}&sig=ZmFrZSs="
            ),
            MediaUrlError::InvalidSignature,
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}?exp={exp}&kid=messaging:k1&scope=public&uid={USER_ID}&sig={SIGNATURE}"
            ),
            MediaUrlError::UnexpectedUid,
        ),
        (
            format!(
                "{ORIGIN}/m/{MESSAGING_ID}?exp={exp}&kid=messaging:k1&scope=user&uid=&sig={SIGNATURE}"
            ),
            MediaUrlError::MissingUid,
        ),
    ] {
        assert_eq!(MediaUrl::parse(&url), Err(expected), "{url}");
    }
}

#[test]
fn rejects_malformed_origins_when_formatting() {
    for origin in [
        "http://media.flora-s.net",
        "media.flora-s.net",
        "https://",
        "https://media.flora-s.net/path",
        "https://user@media.flora-s.net",
    ] {
        assert!(
            MediaUrl::format(user_claims(NOW + 60), "messaging:k1", SIGNATURE, origin).is_err(),
            "{origin}"
        );
    }
    assert!(
        MediaUrl::format(user_claims(NOW + 60), "messaging:k1", "Zm+Z", ORIGIN).is_err(),
        "standard-base64 characters must not enter the signature slot"
    );
}

#[test]
fn validates_sign_responses_and_batches() {
    let url = user_url(NOW + 60);
    let single = response(
        url.clone(),
        "messaging:k1",
        MediaOwnerModule::Messaging,
        NOW + 60,
    );
    let parsed = validate_media_sign_response(&single, NOW).expect("response");
    assert_eq!(parsed.claims().media_id(), MESSAGING_ID);

    assert_eq!(
        validate_media_sign_response(
            &response(
                url.clone(),
                "messaging:k1",
                MediaOwnerModule::Messaging,
                NOW + 61
            ),
            NOW
        )
        .err(),
        Some(MediaUrlError::InvalidUrl(
            "response exp disagrees with the url"
        ))
    );
    assert_eq!(
        validate_media_sign_response(
            &response(
                url.clone(),
                "messaging:k2",
                MediaOwnerModule::Messaging,
                NOW + 60
            ),
            NOW
        )
        .err(),
        Some(MediaUrlError::InvalidKid)
    );
    assert!(matches!(
        validate_media_sign_response(
            &response(url, "messaging:k1", MediaOwnerModule::Content, NOW + 60),
            NOW
        ),
        Err(MediaUrlError::KidOwnerMismatch { .. })
    ));

    let request = MediaSignBatchRequest {
        items: vec![
            MediaSignRequest {
                media_id: CONTENT_ID.to_string(),
                scope: MediaSignScope::Public,
                ttl_seconds: 600,
            },
            MediaSignRequest {
                media_id: MESSAGING_ID.to_string(),
                scope: MediaSignScope::User,
                ttl_seconds: 60,
            },
        ],
    };
    let good = MediaSignBatchResponse {
        items: vec![
            response(
                public_url(NOW + 600),
                "content:k7",
                MediaOwnerModule::Content,
                NOW + 600,
            ),
            single.clone(),
        ],
    };
    assert_eq!(validate_media_sign_batch(&request, &good, NOW), Ok(()));

    let short = MediaSignBatchResponse {
        items: vec![good.items[0].clone()],
    };
    assert_eq!(
        validate_media_sign_batch(&request, &short, NOW),
        Err(MediaUrlError::BatchLengthMismatch {
            requested: 2,
            returned: 1,
        })
    );

    let reordered = MediaSignBatchResponse {
        items: vec![good.items[1].clone(), good.items[0].clone()],
    };
    assert_eq!(
        validate_media_sign_batch(&request, &reordered, NOW),
        Err(MediaUrlError::BatchItemMismatch(0))
    );

    let wrong_scope = MediaSignBatchResponse {
        items: vec![
            response(
                public_url(NOW + 600),
                "content:k7",
                MediaOwnerModule::Content,
                NOW + 600,
            ),
            response(
                public_url(NOW + 60),
                "content:k7",
                MediaOwnerModule::Content,
                NOW + 60,
            ),
        ],
    };
    assert_eq!(
        validate_media_sign_batch(&request, &wrong_scope, NOW),
        Err(MediaUrlError::BatchItemMismatch(1))
    );

    let too_long_for_request = MediaSignBatchResponse {
        items: vec![
            response(
                public_url(NOW + 600),
                "content:k7",
                MediaOwnerModule::Content,
                NOW + 600,
            ),
            response(
                user_url(NOW + 200),
                "messaging:k1",
                MediaOwnerModule::Messaging,
                NOW + 200,
            ),
        ],
    };
    assert_eq!(
        validate_media_sign_batch(&request, &too_long_for_request, NOW),
        Err(MediaUrlError::BatchItemMismatch(1))
    );
}
