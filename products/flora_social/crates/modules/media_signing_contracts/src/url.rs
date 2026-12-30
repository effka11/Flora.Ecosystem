//! Signed media URL contract (`documents/media/signed_urls.md` §2, §3, §7).
//!
//! Pure URL/claim layer: the canonical string a media-owning module signs, the
//! exact URL shape the media origin parses, and the expiry/scope/owner rules
//! both sides enforce. No key material, no signature algorithm, no I/O: `sig` is
//! an opaque base64url slot that the verifier checks with its own ring.
//!
//! The canonical string is `media_id \n scope \n exp \n user_id`; every claim is
//! validated before it can enter that string, so `\n`/`%`/path characters cannot
//! create a second reading of the same URL.

use std::collections::HashMap;

use crate::{
    MEDIA_SIGN_MAX_TTL_SECONDS, MediaOwnerModule, MediaSignBatchRequest, MediaSignBatchResponse,
    MediaSignResponse, MediaSignScope,
};

/// Maximum lifetime of a `scope=user` signed URL, seconds (`signed_urls.md` §2).
pub const MEDIA_USER_URL_MAX_TTL_SECONDS: i64 = 300;

/// Maximum lifetime of a `scope=public` signed URL, seconds (`signed_urls.md` §2).
pub const MEDIA_PUBLIC_URL_MAX_TTL_SECONDS: i64 = MEDIA_SIGN_MAX_TTL_SECONDS as i64;

/// Accepted clock skew when a verifier checks `exp`, seconds (`signed_urls.md` §3).
pub const MEDIA_URL_CLOCK_SKEW_SECONDS: i64 = 60;

/// Path prefix every media URL carries on the media origin.
pub const MEDIA_URL_PATH_PREFIX: &str = "/m/";

impl MediaSignScope {
    /// Wire value used in the canonical string and the `scope` query parameter.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::User => "user",
        }
    }

    /// Maximum URL lifetime for this scope, seconds.
    #[must_use]
    pub const fn max_ttl_seconds(self) -> i64 {
        match self {
            Self::Public => MEDIA_PUBLIC_URL_MAX_TTL_SECONDS,
            Self::User => MEDIA_USER_URL_MAX_TTL_SECONDS,
        }
    }

    /// Parses the wire value.
    ///
    /// # Errors
    ///
    /// Returns [`MediaUrlError::InvalidScope`] for anything else.
    pub fn parse(value: &str) -> Result<Self, MediaUrlError> {
        match value {
            "public" => Ok(Self::Public),
            "user" => Ok(Self::User),
            other => Err(MediaUrlError::InvalidScope(other.to_string())),
        }
    }
}

impl MediaOwnerModule {
    /// Wire value of `owner_module`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Content => "content",
            Self::Messaging => "messaging",
        }
    }

    /// `media_id` prefix that selects this module (`signed_urls.md` §1, §3).
    #[must_use]
    pub const fn media_id_prefix(self) -> &'static str {
        match self {
            Self::Content => "cnt_",
            Self::Messaging => "msg_",
        }
    }

    /// `kid` namespace that must match this module (`signed_urls.md` §3).
    #[must_use]
    pub const fn kid_namespace(self) -> &'static str {
        match self {
            Self::Content => "content:",
            Self::Messaging => "messaging:",
        }
    }

    /// Owner selected by a `media_id`; unknown prefixes are rejected, never
    /// defaulted (`signed_urls.md` §1: no «content by default»).
    ///
    /// # Errors
    ///
    /// Returns [`MediaUrlError::UnknownOwner`] for an unnamespaced id.
    pub fn from_media_id(media_id: &str) -> Result<Self, MediaUrlError> {
        if media_id.starts_with(Self::Content.media_id_prefix()) {
            Ok(Self::Content)
        } else if media_id.starts_with(Self::Messaging.media_id_prefix()) {
            Ok(Self::Messaging)
        } else {
            Err(MediaUrlError::UnknownOwner(media_id.to_string()))
        }
    }

    /// Owner selected by a namespaced `kid`.
    ///
    /// # Errors
    ///
    /// Returns [`MediaUrlError::InvalidKid`] for an unnamespaced or empty `kid`.
    pub fn from_kid(kid: &str) -> Result<Self, MediaUrlError> {
        for owner in [Self::Content, Self::Messaging] {
            if owner.owns_kid(kid) {
                return Ok(owner);
            }
        }
        Err(MediaUrlError::InvalidKid)
    }

    /// Whether `kid` belongs to this module's namespace.
    #[must_use]
    pub fn owns_kid(self, kid: &str) -> bool {
        kid.strip_prefix(self.kid_namespace()).is_some_and(is_token)
    }
}

/// Signed-URL contract failure. Expiry/tamper/scope diagnostics keep their own
/// variants so the media origin and the signer can log them distinctly.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MediaUrlError {
    /// `media_id` is empty.
    #[error("media id must not be empty")]
    EmptyMediaId,
    /// `media_id`/`user_id` are not plain tokens (control characters, `%`, `/`).
    #[error("media id is not a plain token")]
    InvalidMediaId,
    /// The `media_id` prefix does not select a media-owning module.
    #[error("media id {0:?} has no owner namespace")]
    UnknownOwner(String),
    /// `scope` is neither `public` nor `user`.
    #[error("invalid media scope {0:?}")]
    InvalidScope(String),
    /// `kid` is empty, malformed or not namespaced.
    #[error("invalid media signing kid")]
    InvalidKid,
    /// The `kid` namespace does not match the `media_id` owner.
    #[error("kid belongs to {kid_owner:?}, media belongs to {media_id_owner:?}")]
    KidOwnerMismatch {
        /// Owner selected by the `media_id` prefix.
        media_id_owner: MediaOwnerModule,
        /// Owner selected by the `kid` namespace.
        kid_owner: MediaOwnerModule,
    },
    /// `sig` is not base64url without padding.
    #[error("invalid media signature slot")]
    InvalidSignature,
    /// `scope=user` requires a `uid`.
    #[error("scope=user requires a uid claim")]
    MissingUid,
    /// `scope=public` carries an empty `uid`.
    #[error("scope=public must carry an empty uid claim")]
    UnexpectedUid,
    /// `exp` plus the accepted skew is in the past.
    #[error("media url expired")]
    Expired,
    /// `exp` is further ahead than the scope allows.
    #[error("media url lifetime exceeds the scope cap")]
    TtlTooLong,
    /// The URL is structurally invalid.
    #[error("invalid media url: {0}")]
    InvalidUrl(&'static str),
    /// A required query parameter is missing.
    #[error("media url is missing {0}")]
    MissingParam(&'static str),
    /// A query parameter appears twice.
    #[error("media url repeats {0}")]
    DuplicateParam(String),
    /// A query parameter is not part of the contract.
    #[error("media url carries unknown parameter {0}")]
    UnknownParam(String),
    /// Batch response length disagrees with the request.
    #[error("batch response has {returned} items for {requested} requests")]
    BatchLengthMismatch {
        /// Requested items.
        requested: usize,
        /// Returned items.
        returned: usize,
    },
    /// A batch item does not match its positional request.
    #[error("batch item {0} does not match its request")]
    BatchItemMismatch(usize),
}

/// Claims covered by the media signature (`signed_urls.md` §2).
///
/// Private fields: construction validates the owner namespace, the token
/// charset and the `scope`/`uid` rule, so an invalid claim set never reaches the
/// canonical string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaUrlClaims {
    media_id: String,
    scope: MediaSignScope,
    exp: i64,
    user_id: String,
    owner: MediaOwnerModule,
}

impl MediaUrlClaims {
    /// Builds validated claims.
    ///
    /// # Errors
    ///
    /// Returns [`MediaUrlError`] for an empty/malformed `media_id`, an unknown
    /// owner namespace, a non-positive `exp` or a `scope`/`uid` mismatch.
    pub fn new(
        media_id: impl Into<String>,
        scope: MediaSignScope,
        exp: i64,
        user_id: impl Into<String>,
    ) -> Result<Self, MediaUrlError> {
        let media_id = media_id.into();
        let user_id = user_id.into();
        if media_id.is_empty() {
            return Err(MediaUrlError::EmptyMediaId);
        }
        if !is_token(&media_id) || !(user_id.is_empty() || is_token(&user_id)) {
            return Err(MediaUrlError::InvalidMediaId);
        }
        if exp <= 0 {
            return Err(MediaUrlError::InvalidUrl("exp must be positive"));
        }
        let owner = MediaOwnerModule::from_media_id(&media_id)?;
        let claims = Self {
            media_id,
            scope,
            exp,
            user_id,
            owner,
        };
        claims.check_uid()?;
        Ok(claims)
    }

    /// Opaque media id.
    #[must_use]
    pub fn media_id(&self) -> &str {
        &self.media_id
    }

    /// URL scope.
    #[must_use]
    pub const fn scope(&self) -> MediaSignScope {
        self.scope
    }

    /// Expiry, unix seconds.
    #[must_use]
    pub const fn exp(&self) -> i64 {
        self.exp
    }

    /// Owner claim; empty for `scope=public`.
    #[must_use]
    pub fn user_id(&self) -> &str {
        &self.user_id
    }

    /// Module that must sign these claims.
    #[must_use]
    pub const fn owner_module(&self) -> MediaOwnerModule {
        self.owner
    }

    /// Exact string that is signed (`signed_urls.md` §2):
    /// `media_id \n scope \n exp \n user_id`.
    #[must_use]
    pub fn canonical_string(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}",
            self.media_id,
            self.scope.as_str(),
            self.exp,
            self.user_id
        )
    }

    /// Checks `exp` (with [`MEDIA_URL_CLOCK_SKEW_SECONDS`]) and the scope cap.
    ///
    /// # Errors
    ///
    /// Returns [`MediaUrlError::Expired`] or [`MediaUrlError::TtlTooLong`].
    pub fn validate(&self, now: i64) -> Result<(), MediaUrlError> {
        self.check_uid()?;
        if self.exp.saturating_add(MEDIA_URL_CLOCK_SKEW_SECONDS) <= now {
            return Err(MediaUrlError::Expired);
        }
        if self.exp.saturating_sub(now)
            > self
                .scope
                .max_ttl_seconds()
                .saturating_add(MEDIA_URL_CLOCK_SKEW_SECONDS)
        {
            return Err(MediaUrlError::TtlTooLong);
        }
        Ok(())
    }

    fn check_uid(&self) -> Result<(), MediaUrlError> {
        match self.scope {
            MediaSignScope::User if self.user_id.is_empty() => Err(MediaUrlError::MissingUid),
            MediaSignScope::Public if !self.user_id.is_empty() => Err(MediaUrlError::UnexpectedUid),
            _ => Ok(()),
        }
    }
}

/// Parsed or to-be-formatted media URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaUrl {
    origin: Option<String>,
    claims: MediaUrlClaims,
    kid: String,
    signature: String,
}

impl MediaUrl {
    /// Formats `<origin>/m/<media_id>?exp=…&kid=…&scope=…&uid=…&sig=…`.
    ///
    /// `origin` is the deployment media origin (`https://media.<domain>`); the
    /// contract does not fix the host.
    ///
    /// # Errors
    ///
    /// Returns [`MediaUrlError`] for a malformed origin, a `kid` namespace that
    /// does not match the `media_id` owner, or a malformed signature slot.
    pub fn format(
        claims: MediaUrlClaims,
        kid: &str,
        signature: &str,
        origin: &str,
    ) -> Result<String, MediaUrlError> {
        let origin = normalize_media_origin(origin)?;
        validate_kid_owner(&claims, kid)?;
        if !is_base64url(signature) {
            return Err(MediaUrlError::InvalidSignature);
        }
        Ok(format!(
            "{origin}{MEDIA_URL_PATH_PREFIX}{}?exp={}&kid={kid}&scope={}&uid={}&sig={signature}",
            claims.media_id(),
            claims.exp(),
            claims.scope().as_str(),
            claims.user_id()
        ))
    }

    /// Parses an absolute (`https://…/m/…`) or rooted (`/m/…`) media URL.
    ///
    /// # Errors
    ///
    /// Returns [`MediaUrlError`] for a non-`https` origin, a path outside
    /// `/m/`, an encoded `media_id`, duplicate/unknown/missing query parameters,
    /// a `kid`/owner mismatch or a malformed signature slot.
    pub fn parse(url: &str) -> Result<Self, MediaUrlError> {
        if url.is_empty()
            || url.chars().any(char::is_control)
            || url.chars().any(char::is_whitespace)
            || url.contains(['%', '#', '\\'])
        {
            return Err(MediaUrlError::InvalidUrl("forbidden characters"));
        }
        let (origin, path) = split_origin(url)?;
        let Some((media_id, query)) = path.split_once('?') else {
            return Err(MediaUrlError::InvalidUrl("missing query string"));
        };
        let Some(media_id) = media_id.strip_prefix(MEDIA_URL_PATH_PREFIX) else {
            return Err(MediaUrlError::InvalidUrl("path must start with /m/"));
        };
        if media_id.contains('/') {
            return Err(MediaUrlError::InvalidUrl(
                "media id must be a single segment",
            ));
        }
        let params = parse_query(query)?;
        let exp = parse_exp(
            params
                .get("exp")
                .copied()
                .ok_or(MediaUrlError::MissingParam("exp"))?,
        )?;
        let kid = params
            .get("kid")
            .copied()
            .ok_or(MediaUrlError::MissingParam("kid"))?;
        let scope = MediaSignScope::parse(
            params
                .get("scope")
                .copied()
                .ok_or(MediaUrlError::MissingParam("scope"))?,
        )?;
        let uid = params
            .get("uid")
            .copied()
            .ok_or(MediaUrlError::MissingParam("uid"))?;
        let signature = params
            .get("sig")
            .copied()
            .ok_or(MediaUrlError::MissingParam("sig"))?;
        let claims = MediaUrlClaims::new(media_id, scope, exp, uid)?;
        validate_kid_owner(&claims, kid)?;
        if !is_base64url(signature) {
            return Err(MediaUrlError::InvalidSignature);
        }
        Ok(Self {
            origin,
            claims,
            kid: kid.to_string(),
            signature: signature.to_string(),
        })
    }

    /// Origin when the URL was absolute.
    #[must_use]
    pub fn origin(&self) -> Option<&str> {
        self.origin.as_deref()
    }

    /// Signed claims.
    #[must_use]
    pub fn claims(&self) -> &MediaUrlClaims {
        &self.claims
    }

    /// Signing key id.
    #[must_use]
    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// Signature slot (base64url, no padding).
    #[must_use]
    pub fn signature(&self) -> &str {
        &self.signature
    }

    /// Expiry, unix seconds.
    #[must_use]
    pub const fn exp(&self) -> i64 {
        self.claims.exp
    }

    /// Checks expiry/TTL and the `kid`/owner pair.
    ///
    /// # Errors
    ///
    /// Returns [`MediaUrlError`] from [`MediaUrlClaims::validate`] or
    /// [`MediaUrlError::KidOwnerMismatch`].
    pub fn validate(&self, now: i64) -> Result<(), MediaUrlError> {
        self.claims.validate(now)?;
        validate_kid_owner(&self.claims, &self.kid)
    }
}

/// Validates one sign response end to end: URL structure, claims, expiry and
/// `kid`/`owner_module` consistency.
///
/// # Errors
///
/// Returns [`MediaUrlError`] for any disagreement between the response fields
/// and its URL.
pub fn validate_media_sign_response(
    response: &MediaSignResponse,
    now: i64,
) -> Result<MediaUrl, MediaUrlError> {
    let url = MediaUrl::parse(&response.url)?;
    url.validate(now)?;
    if url.exp() != response.exp {
        return Err(MediaUrlError::InvalidUrl(
            "response exp disagrees with the url",
        ));
    }
    if url.kid() != response.kid {
        return Err(MediaUrlError::InvalidKid);
    }
    if url.claims().owner_module() != response.owner_module {
        return Err(MediaUrlError::KidOwnerMismatch {
            media_id_owner: url.claims().owner_module(),
            kid_owner: response.owner_module,
        });
    }
    Ok(url)
}

/// Validates a batch response positionally against its request
/// (`signed_urls.md` §4: the order is the only correlation id).
///
/// # Errors
///
/// Returns [`MediaUrlError`] for a length mismatch, a per-item mismatch, or any
/// per-item failure of [`validate_media_sign_response`].
pub fn validate_media_sign_batch(
    request: &MediaSignBatchRequest,
    response: &MediaSignBatchResponse,
    now: i64,
) -> Result<(), MediaUrlError> {
    if request.items.len() != response.items.len() {
        return Err(MediaUrlError::BatchLengthMismatch {
            requested: request.items.len(),
            returned: response.items.len(),
        });
    }
    for (index, (request, response)) in request.items.iter().zip(&response.items).enumerate() {
        let url = validate_media_sign_response(response, now)?;
        if url.claims().media_id() != request.media_id
            || url.claims().scope() != request.scope
            || url.exp().saturating_sub(now)
                > i64::from(request.ttl_seconds).saturating_add(MEDIA_URL_CLOCK_SKEW_SECONDS)
        {
            return Err(MediaUrlError::BatchItemMismatch(index));
        }
    }
    Ok(())
}

fn split_origin(url: &str) -> Result<(Option<String>, &str), MediaUrlError> {
    if let Some(rest) = url.strip_prefix("https://") {
        let Some((authority, _)) = rest.split_once('/') else {
            return Err(MediaUrlError::InvalidUrl("missing path"));
        };
        if authority.is_empty() || authority.contains('@') {
            return Err(MediaUrlError::InvalidUrl("invalid media origin"));
        }
        return Ok((
            Some(format!("https://{authority}")),
            &rest[authority.len()..],
        ));
    }
    if url.starts_with("http://") {
        return Err(MediaUrlError::InvalidUrl("media origin must use https"));
    }
    if url.starts_with('/') {
        return Ok((None, url));
    }
    Err(MediaUrlError::InvalidUrl("unsupported media url form"))
}

fn normalize_media_origin(origin: &str) -> Result<String, MediaUrlError> {
    let trimmed = origin.trim_end_matches('/');
    let Some(authority) = trimmed.strip_prefix("https://") else {
        return Err(MediaUrlError::InvalidUrl("media origin must use https"));
    };
    if authority.is_empty()
        || authority.contains(['/', '?', '#', '@', '\\'])
        || authority.chars().any(char::is_whitespace)
    {
        return Err(MediaUrlError::InvalidUrl("invalid media origin"));
    }
    Ok(trimmed.to_string())
}

fn parse_query(query: &str) -> Result<HashMap<&str, &str>, MediaUrlError> {
    let mut params = HashMap::new();
    if query.is_empty() {
        return Err(MediaUrlError::MissingParam("exp"));
    }
    for pair in query.split('&') {
        if pair.is_empty() {
            return Err(MediaUrlError::InvalidUrl("empty query segment"));
        }
        let Some((name, value)) = pair.split_once('=') else {
            return Err(MediaUrlError::InvalidUrl("query parameter without a value"));
        };
        if !matches!(name, "exp" | "kid" | "scope" | "uid" | "sig") {
            return Err(MediaUrlError::UnknownParam(name.to_string()));
        }
        if params.insert(name, value).is_some() {
            return Err(MediaUrlError::DuplicateParam(name.to_string()));
        }
    }
    Ok(params)
}

fn parse_exp(raw: &str) -> Result<i64, MediaUrlError> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(MediaUrlError::InvalidUrl("exp must be unix seconds"));
    }
    raw.parse::<i64>()
        .map_err(|_| MediaUrlError::InvalidUrl("exp out of range"))
}

fn validate_kid_owner(claims: &MediaUrlClaims, kid: &str) -> Result<(), MediaUrlError> {
    let kid_owner = MediaOwnerModule::from_kid(kid)?;
    if kid_owner != claims.owner_module() {
        return Err(MediaUrlError::KidOwnerMismatch {
            media_id_owner: claims.owner_module(),
            kid_owner,
        });
    }
    Ok(())
}

fn is_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

fn is_base64url(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}
