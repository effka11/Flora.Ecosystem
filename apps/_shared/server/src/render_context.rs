//! Signed form-scoped `RenderContext` for the Next.js render plane.
//!
//! P4-2a scaffold issues contexts **without** a form token: the final
//! `RenderContext`/`FormToken` schema waits for P0-D10/P0-D11. A token carrying
//! `form_token` is rejected explicitly instead of being partially honoured.

use data_encoding::BASE64URL_NOPAD;

use crate::shell_contract::{
    RenderContext, RenderContextAud, RenderContextRequestId, RenderContextRouteScope,
};
use crate::upstream_context::{ContextError, UpstreamKeyRing};

/// Maximum render-context lifetime, seconds.
pub const RENDER_CONTEXT_TTL_SECONDS: i64 = 60;

/// Render request fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderRequest {
    /// Correlation id echoed in the response trace.
    pub request_id: String,
    /// Route scope the context is valid for.
    pub route_scope: String,
}

/// Issues a render context without a form token.
///
/// # Errors
///
/// Returns [`ContextError`] when the request fields or serialization fail.
pub fn issue_render_context(
    ring: &UpstreamKeyRing,
    request: &RenderRequest,
    now: i64,
) -> Result<String, ContextError> {
    let context = RenderContext {
        aud: newtype::<RenderContextAud>("web-render")?,
        exp: now + RENDER_CONTEXT_TTL_SECONDS,
        form_token: None,
        request_id: newtype::<RenderContextRequestId>(&request.request_id)?,
        route_scope: newtype::<RenderContextRouteScope>(&request.route_scope)?,
    };
    let payload =
        serde_json::to_vec(&context).map_err(|error| ContextError::Payload(error.to_string()))?;
    let (kid, signature) = ring.sign_payload(&payload);
    Ok(format!(
        "r1.{kid}.{}.{}",
        BASE64URL_NOPAD.encode(&payload),
        BASE64URL_NOPAD.encode(&signature)
    ))
}

/// Verifies a render context and enforces the form-token deferral.
///
/// # Errors
///
/// Returns [`ContextError`] for malformed/expired tokens, scope mismatch, or a
/// payload that carries a form token before P0-D10/P0-D11.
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
    if context.form_token.is_some() {
        return Err(ContextError::FormTokenNotConfigured);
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
    use crate::shell_contract::{
        FormToken, FormTokenFormId, FormTokenRouteScope, FormTokenSingleUse, FormTokenValue,
    };
    use ed25519_dalek::SigningKey;

    fn ring() -> UpstreamKeyRing {
        UpstreamKeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring")
    }

    fn request(scope: &str) -> RenderRequest {
        RenderRequest {
            request_id: "req-1".to_string(),
            route_scope: scope.to_string(),
        }
    }

    #[test]
    fn issues_and_verifies_without_form_token() {
        let ring = ring();
        let token = issue_render_context(&ring, &request("feed"), 1_000).expect("issue");
        let context = verify_render_context(&ring, &token, 1_010, "feed").expect("verify");
        assert_eq!(context.exp, 1_000 + RENDER_CONTEXT_TTL_SECONDS);
        assert!(context.form_token.is_none());
        assert_eq!(context.request_id.as_str(), "req-1");
    }

    #[test]
    fn rejects_scope_expiry_and_form_token() {
        let ring = ring();
        let token = issue_render_context(&ring, &request("feed"), 1_000).expect("issue");
        assert!(matches!(
            verify_render_context(&ring, &token, 1_010, "profile"),
            Err(ContextError::ScopeMismatch)
        ));
        assert!(matches!(
            verify_render_context(&ring, &token, 2_000, "feed"),
            Err(ContextError::Expired)
        ));

        let context = RenderContext {
            aud: newtype::<RenderContextAud>("web-render").expect("aud"),
            exp: 2_000,
            form_token: Some(FormToken {
                account_id: None,
                exp: 2_000,
                form_id: newtype::<FormTokenFormId>("form-1").expect("form"),
                origin: None,
                route_scope: newtype::<FormTokenRouteScope>("feed").expect("scope"),
                session_id: None,
                single_use: FormTokenSingleUse::try_from(true).expect("single use"),
                value: newtype::<FormTokenValue>("value").expect("value"),
            }),
            request_id: newtype::<RenderContextRequestId>("req-1").expect("request"),
            route_scope: newtype::<RenderContextRouteScope>("feed").expect("scope"),
        };
        let payload = serde_json::to_vec(&context).expect("payload");
        let (kid, signature) = ring.sign_payload(&payload);
        let token = format!(
            "r1.{kid}.{}.{}",
            BASE64URL_NOPAD.encode(&payload),
            BASE64URL_NOPAD.encode(&signature)
        );
        assert!(matches!(
            verify_render_context(&ring, &token, 1_010, "feed"),
            Err(ContextError::FormTokenNotConfigured)
        ));
    }
}
