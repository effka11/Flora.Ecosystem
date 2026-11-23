//! The signals-stream request shape.
//!
//! `flora-client-request` is the single source of request form (`next_architecture.md` §8.1):
//! URL, headers, body and errors are built there, never in an adapter and never here. Today the
//! request builder exposes the HTTP method vocabulary ([`ClientRequestMethod`]); the full
//! `ClientRequest` (path/header/body builder) is its own P3-1 remainder and is not in this
//! crate's zone, so this module only names the endpoint shape and takes the method from there.
//!
//! The path and `Accept` value are what `apps/web/lib/realtime_api.ts` sends today
//! (`authFetch("/api/auth/signals/stream", { headers: { Accept: "text/event-stream" } })`), so
//! the web cutover (P3-1b) reuses one definition instead of copying a literal.

use flora_client_request::ClientRequestMethod;

/// Path of the realtime signals SSE endpoint.
pub const SIGNALS_STREAM_PATH: &str = "/api/auth/signals/stream";

/// `Accept` value that opens an event stream.
pub const SSE_ACCEPT: &str = "text/event-stream";

/// Description of the signals-stream request handed to a
/// [`Transport`](crate::Transport).
///
/// Immutable and `'static`: the endpoint does not vary per call, so building it is free and no
/// allocation is involved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalsRequest {
    method: ClientRequestMethod,
    path: &'static str,
    accept: &'static str,
}

impl SignalsRequest {
    /// The request that opens the signals stream.
    #[must_use]
    pub const fn signals_stream() -> Self {
        Self {
            method: ClientRequestMethod::Get,
            path: SIGNALS_STREAM_PATH,
            accept: SSE_ACCEPT,
        }
    }

    /// HTTP method, from the `flora-client-request` vocabulary.
    #[must_use]
    pub const fn method(&self) -> ClientRequestMethod {
        self.method
    }

    /// Request path.
    #[must_use]
    pub const fn path(&self) -> &'static str {
        self.path
    }

    /// `Accept` header value.
    #[must_use]
    pub const fn accept(&self) -> &'static str {
        self.accept
    }
}

impl Default for SignalsRequest {
    fn default() -> Self {
        Self::signals_stream()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_stream_is_a_safe_get() {
        let request = SignalsRequest::signals_stream();
        assert_eq!(request.method(), ClientRequestMethod::Get);
        assert!(request.method().is_safe());
    }

    #[test]
    fn path_and_accept_match_the_web_transport() {
        let request = SignalsRequest::signals_stream();
        assert_eq!(request.path(), "/api/auth/signals/stream");
        assert_eq!(request.accept(), "text/event-stream");
        assert_eq!(request.path(), SIGNALS_STREAM_PATH);
        assert_eq!(request.accept(), SSE_ACCEPT);
    }

    #[test]
    fn default_is_the_signals_stream_request() {
        assert_eq!(SignalsRequest::default(), SignalsRequest::signals_stream());
    }
}
