//! Signed form-scoped `RenderContext` for the Next.js render plane.
//!
//! P4-2b honours a `form_token` embedded in the context: the inner token is a
//! standalone `aud=web-form` token signed by the same ring, and the render
//! context is only accepted when the signed wrapper and the signed payload
//! agree on form id, route scope, expiry and the session/account/origin
//! binding. Deciding *whether* the upstream may render a given form belongs to
//! P0-D10 and the final contract fields to P0-D11; this module implements the
//! verification side that does not depend on those records.

use data_encoding::BASE64URL_NOPAD;

use crate::form_token::verify_embedded_form_token;
use crate::shell_contract::{
    RenderContext, RenderContextAud, RenderContextRequestId, RenderContextRouteScope,
};
use crate::upstream_context::{ContextError, UpstreamKeyRing};

/// Maximum render-context lifetime, seconds.
pub const RENDER_CONTEXT_TTL_SECONDS: i64 = 60;

/// Render request fields.
#[derive(Debug, Clone)]
pub struct RenderRequest {
    /// Correlation id echoed in the response trace.
    pub request_id: String,
    /// Route scope the context is valid for.
    pub route_scope: String,
    /// Form token issued for a no-JS form; absent for non-form renders.
    pub form_token: Option<crate::shell_contract::FormToken>,
}

impl RenderRequest {
    /// Non-form render request.
    #[must_use]
    pub fn page(request_id: impl Into<String>, route_scope: impl Into<String>) -> Self {
        Self {
            request_id: request_id.into(),
            route_scope: route_scope.into(),
            form_token: None,
        }
    }

    /// Attaches an issued form token.
    #[must_use]
    pub fn with_form_token(mut self, form_token: crate::shell_contract::FormToken) -> Self {
        self.form_token = Some(form_token);
        self
    }
}

/// Issues a render context, optionally carrying a form token.
///
/// # Errors
///
/// Returns [`ContextError`] when the request fields fail validation, the form
/// token belongs to another route scope, or serialization fails.
pub fn issue_render_context(
    ring: &UpstreamKeyRing,
    request: &RenderRequest,
    now: i64,
) -> Result<String, ContextError> {
    if let Some(form_token) = request.form_token.as_ref() {
        if form_token.route_scope.as_str() != request.route_scope {
            return Err(ContextError::FormToken("route scope mismatch".to_string()));
        }
        verify_embedded_form_token(ring, form_token, now)
            .map_err(|error| ContextError::FormToken(error.to_string()))?;
    }
    let context = RenderContext {
        aud: newtype::<RenderContextAud>("web-render")?,
        exp: now + RENDER_CONTEXT_TTL_SECONDS,
        form_token: request.form_token.clone(),
        request_id: newtype::<RenderContextRequestId>(&request.request_id)?,
        route_scope: newtype::<RenderContextRouteScope>(&request.route_scope)?,
    };
    let payload =
        serde_json::to_vec(&context).map_err(|error| ContextError::Payload(error.to_string()))?;
    let (kid, signature) = ring.sign_payload(&payload)?;
    Ok(format!(
        "r1.{kid}.{}.{}",
        BASE64URL_NOPAD.encode(&payload),
        BASE64URL_NOPAD.encode(&signature)
    ))
}

/// Verifies a render context and any embedded form token.
///
/// # Errors
///
/// Returns [`ContextError`] for malformed/expired tokens, a route-scope
/// mismatch, or a `form_token` whose signature, audience, lifetime or wrapper
/// fields are rejected.
pub fn verify_render_context(
    ring: &UpstreamKeyRing,
    token: &str,
    now: i64,
    expected_scope: &str,
) -> Result<RenderContext, ContextError> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 4 || parts[0] != "r1" {
        return Err(ContextError::MalformedToken);
    }
    let payload = BASE64URL_NOPAD
        .decode(parts[2].as_bytes())
        .map_err(|_| ContextError::MalformedToken)?;
    let signature = BASE64URL_NOPAD
        .decode(parts[3].as_bytes())
        .map_err(|_| ContextError::MalformedToken)?;
    ring.verify_payload(parts[1], &payload, &signature)?;
    let context: RenderContext =
        serde_json::from_slice(&payload).map_err(|_| ContextError::InvalidPayload)?;
    if context.exp <= now {
        return Err(ContextError::Expired);
    }
    if context.route_scope.as_str() != expected_scope {
        return Err(ContextError::ScopeMismatch);
    }
    if let Some(form_token) = context.form_token.as_ref() {
        verify_embedded_form_token(ring, form_token, now)
            .map_err(|error| ContextError::FormToken(error.to_string()))?;
    }
    Ok(context)
}

fn newtype<T>(value: &str) -> Result<T, ContextError>
where
    T: TryFrom<String>,
    T::Error: std::fmt::Display,
{
    T::try_from(value.to_string()).map_err(|error| ContextError::Payload(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form_token::{
        FORM_TOKEN_GOV_TTL_SECONDS, FormTokenBinding, FormTokenRequest, issue_form_token,
    };
    use crate::shell_contract::{
        FormToken, FormTokenSingleUse, FormTokenValue, RenderContextAud, RenderContextRequestId,
        RenderContextRouteScope,
    };
    use ed25519_dalek::SigningKey;

    fn ring() -> UpstreamKeyRing {
        UpstreamKeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring")
    }

    fn binding() -> FormTokenBinding {
        FormTokenBinding {
            form_id: "statement-request".to_string(),
            route_scope: "gov/forms/statement".to_string(),
            origin: "https://gov.flora-s.net".to_string(),
            session_id: Some("sess-1".to_string()),
            account_id: Some("acct-1".to_string()),
        }
    }

    fn form(ring: &UpstreamKeyRing, now: i64) -> FormToken {
        issue_form_token(
            ring,
            &FormTokenRequest {
                binding: binding(),
                ttl_seconds: FORM_TOKEN_GOV_TTL_SECONDS,
            },
            now,
        )
        .expect("form token")
        .1
    }

    #[test]
    fn issues_and_verifies_without_form_token() {
        let ring = ring();
        let token = issue_render_context(&ring, &RenderRequest::page("req-1", "feed"), 1_000)
            .expect("issue");
        let context = verify_render_context(&ring, &token, 1_010, "feed").expect("verify");
        assert_eq!(context.exp, 1_000 + RENDER_CONTEXT_TTL_SECONDS);
        assert!(context.form_token.is_none());
        assert_eq!(context.request_id.as_str(), "req-1");
    }

    #[test]
    fn accepts_a_valid_embedded_form_token() {
        let ring = ring();
        let form_token = form(&ring, 1_000);
        let request =
            RenderRequest::page("req-1", "gov/forms/statement").with_form_token(form_token);
        let token = issue_render_context(&ring, &request, 1_000).expect("issue");
        let context =
            verify_render_context(&ring, &token, 1_010, "gov/forms/statement").expect("verify");
        assert!(context.form_token.is_some());
    }

    #[test]
    fn rejects_scope_expiry_and_broken_form_token() {
        let ring = ring();
        let token = issue_render_context(&ring, &RenderRequest::page("req-1", "feed"), 1_000)
            .expect("issue");
        assert!(matches!(
            verify_render_context(&ring, &token, 1_010, "profile"),
            Err(ContextError::ScopeMismatch)
        ));
        assert!(matches!(
            verify_render_context(&ring, &token, 2_000, "feed"),
            Err(ContextError::Expired)
        ));

        let unsigned = FormToken {
            account_id: None,
            exp: 2_000,
            form_id: newtype("form-1").expect("form"),
            origin: None,
            route_scope: newtype("feed").expect("scope"),
            session_id: None,
            single_use: FormTokenSingleUse::try_from(true).expect("single use"),
            value: newtype::<FormTokenValue>("f1.kid.payload.signature").expect("value"),
        };
        let request = RenderRequest::page("req-1", "feed").with_form_token(unsigned);
        assert!(matches!(
            issue_render_context(&ring, &request, 1_000),
            Err(ContextError::FormToken(_))
        ));
    }

    #[test]
    fn rejects_form_token_from_another_scope() {
        let ring = ring();
        let request = RenderRequest::page("req-1", "feed").with_form_token(form(&ring, 1_000));
        assert!(matches!(
            issue_render_context(&ring, &request, 1_000),
            Err(ContextError::FormToken(_))
        ));
    }

    #[test]
    fn rejects_wrapper_that_disagrees_with_the_signed_payload() {
        let ring = ring();
        let mut form_token = form(&ring, 1_000);
        form_token.form_id = newtype("other-form").expect("form");
        let request =
            RenderRequest::page("req-1", "gov/forms/statement").with_form_token(form_token.clone());
        assert!(matches!(
            issue_render_context(&ring, &request, 1_000),
            Err(ContextError::FormToken(_))
        ));

        // The verification path rejects a signed context whose wrapper disagrees
        // with the signed form-token payload.
        let context = RenderContext {
            aud: newtype::<RenderContextAud>("web-render").expect("aud"),
            exp: 1_060,
            form_token: Some(form_token),
            request_id: newtype::<RenderContextRequestId>("req-1").expect("request"),
            route_scope: newtype::<RenderContextRouteScope>("gov/forms/statement").expect("scope"),
        };
        let payload = serde_json::to_vec(&context).expect("payload");
        let (kid, signature) = ring.sign_payload(&payload).expect("sign");
        let token = format!(
            "r1.{kid}.{}.{}",
            BASE64URL_NOPAD.encode(&payload),
            BASE64URL_NOPAD.encode(&signature)
        );
        assert!(matches!(
            verify_render_context(&ring, &token, 1_010, "gov/forms/statement"),
            Err(ContextError::FormToken(_))
        ));
    }

    #[test]
    fn render_context_with_form_token_is_still_signed() {
        let ring = ring();
        let request =
            RenderRequest::page("req-1", "gov/forms/statement").with_form_token(form(&ring, 1_000));
        let token = issue_render_context(&ring, &request, 1_000).expect("issue");
        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        let mut payload = BASE64URL_NOPAD
            .decode(parts[2].as_bytes())
            .expect("payload");
        payload[0] ^= 1;
        parts[2] = BASE64URL_NOPAD.encode(&payload);
        assert!(matches!(
            verify_render_context(&ring, &parts.join("."), 1_010, "gov/forms/statement"),
            Err(ContextError::InvalidSignature)
        ));

        let context = RenderContext {
            aud: newtype::<RenderContextAud>("web-render").expect("aud"),
            exp: 2_000,
            form_token: None,
            request_id: newtype::<RenderContextRequestId>("req-1").expect("request"),
            route_scope: newtype::<RenderContextRouteScope>("feed").expect("scope"),
        };
        let payload = serde_json::to_vec(&context).expect("payload");
        let (kid, signature) = ring.sign_payload(&payload).expect("sign");
        let token = format!(
            "r1.{kid}.{}.{}",
            BASE64URL_NOPAD.encode(&payload),
            BASE64URL_NOPAD.encode(&signature)
        );
        assert!(verify_render_context(&ring, &token, 1_010, "feed").is_ok());
    }
}
