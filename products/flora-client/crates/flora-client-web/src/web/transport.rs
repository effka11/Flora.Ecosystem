//! [`Transport`]/[`TransportStream`] over `fetch` and a `ReadableStream` body reader.

use std::cell::RefCell;
use std::rc::Rc;

use flora_client::{SignalsRequest, Transport, TransportError, TransportStream};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Headers, ReadableStreamDefaultReader, ReadableStreamReadResult, Request, RequestInit, Response,
};

/// Per-attempt request options the shell supplies.
///
/// The core is token-free: it never acquires or refreshes credentials. `authorization` is the
/// complete header value (`Bearer <token>`) the shell already holds, and `base_url` is the
/// `NEXT_PUBLIC_REALTIME_API_BASE_URL`-style override that `resolveRealtimeStreamApiRoot` applies
/// in the TS client.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct FetchConfig {
    base_url: Option<String>,
    authorization: Option<String>,
}

/// `fetch`-based transport for the signals endpoint.
///
/// The request shape — method, path and `Accept` — comes from [`SignalsRequest`]
/// (`flora-client-request` owns it, `next-architecture.md` §8.1 «Request-building»); this adapter
/// only performs the call and adds the two pieces only the host knows: the base URL and the
/// authorization header. `credentials` stays at the `fetch` default (`same-origin`), which is also
/// what `authFetch` does, so no cookie is sent that the TS client would not send.
///
/// Every platform failure is folded into a [`TransportError`] so the core
/// classifies without inspecting a `JsValue`:
///
/// | Platform failure | [`TransportError`] |
/// | --- | --- |
/// | no `Window`, rejected `fetch` promise, rejected body read | [`TransportError::Network`] |
/// | response not usable as an event stream (non-`ok` status) | [`TransportError::Status`] |
/// | header/request construction, wrong response type, missing body | [`TransportError::Protocol`] |
///
/// The config lives behind a shared handle because [`flora_client::SignalsStream`] owns the
/// transport: the facade keeps a clone alongside the stream and reconfigures the next attempt
/// without rebuilding the attempt/backoff state.
#[derive(Debug, Clone, Default)]
pub struct FetchTransport {
    config: Rc<RefCell<FetchConfig>>,
}

impl FetchTransport {
    /// Set (or clear) the base URL prepended to the contract path.
    pub fn set_base_url(&self, base_url: Option<String>) {
        self.config.borrow_mut().base_url = base_url;
    }

    /// Set (or clear) the complete `Authorization` header value of the next attempt.
    pub fn set_authorization(&self, authorization: Option<String>) {
        self.config.borrow_mut().authorization = authorization;
    }
}

impl Transport for FetchTransport {
    type Stream = FetchStream;

    async fn open(&mut self, request: &SignalsRequest) -> Result<Self::Stream, TransportError> {
        let window = web_sys::window().ok_or(TransportError::Network)?;
        let (url, authorization) = {
            let config = self.config.borrow();
            (
                request_url(config.base_url.as_deref(), request.path()),
                config.authorization.clone(),
            )
        };

        let headers = Headers::new().map_err(|_| TransportError::Protocol)?;
        headers
            .set("accept", request.accept())
            .map_err(|_| TransportError::Protocol)?;
        if let Some(authorization) = authorization {
            headers
                .set("authorization", &authorization)
                .map_err(|_| TransportError::Protocol)?;
        }

        let init = RequestInit::new();
        init.set_method(request.method().as_str());
        init.set_headers_headers(&headers);

        let request =
            Request::new_with_str_and_init(&url, &init).map_err(|_| TransportError::Protocol)?;

        let response = JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(|_| TransportError::Network)?
            .dyn_into::<Response>()
            .map_err(|_| TransportError::Protocol)?;

        if !response.ok() {
            return Err(TransportError::status(response.status()));
        }

        let body = response.body().ok_or(TransportError::Protocol)?;
        // `get_reader()` is typed as `js_sys::Object`; the default reader is the only shape
        // `fetch` can hand back, so the cast is the spec-guaranteed one rather than a guess.
        let reader = body
            .get_reader()
            .unchecked_into::<ReadableStreamDefaultReader>();

        Ok(FetchStream { reader })
    }
}

/// Body reader of one opened signals response.
///
/// Holds the `ReadableStreamDefaultReader` and pulls one `Uint8Array` at a time; `None` means the
/// server closed the body. The reader handle is cheaply cloneable, so [`TransportStream`] can
/// borrow `&mut self` and still move a handle into the awaiting read.
#[derive(Debug, Clone)]
pub struct FetchStream {
    reader: ReadableStreamDefaultReader,
}

impl TransportStream for FetchStream {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let value = JsFuture::from(self.reader.read())
            .await
            .map_err(|_| TransportError::Network)?;

        if value.is_undefined() || value.is_null() {
            return Ok(None);
        }

        let result = value.unchecked_into::<ReadableStreamReadResult>();
        if result.get_done().unwrap_or(true) {
            return Ok(None);
        }

        let chunk: JsValue = result.get_value();
        if chunk.is_undefined() || chunk.is_null() {
            return Ok(None);
        }

        Ok(Some(js_sys::Uint8Array::new(&chunk).to_vec()))
    }
}

/// Resolve the request URL exactly as `resolveUrl` in `apps/Web/lib` does: trim the base, drop its
/// trailing slashes, and join it with a path that starts with `/`.
fn request_url(base_url: Option<&str>, path: &str) -> String {
    let Some(base_url) = base_url else {
        return path.to_owned();
    };
    let base_url = base_url.trim().trim_end_matches('/');
    if base_url.is_empty() {
        return path.to_owned();
    }
    if path.starts_with('/') {
        format!("{base_url}{path}")
    } else {
        format!("{base_url}/{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_base_keeps_the_contract_path() {
        assert_eq!(
            request_url(None, "/api/auth/signals/stream"),
            "/api/auth/signals/stream"
        );
        assert_eq!(
            request_url(Some("   "), "/api/auth/signals/stream"),
            "/api/auth/signals/stream"
        );
        assert_eq!(
            request_url(Some("/"), "/api/auth/signals/stream"),
            "/api/auth/signals/stream"
        );
    }

    #[test]
    fn a_base_is_trimmed_and_joined_once() {
        assert_eq!(
            request_url(Some("https://rt.example.test/"), "/api/auth/signals/stream"),
            "https://rt.example.test/api/auth/signals/stream"
        );
        assert_eq!(
            request_url(
                Some(" https://rt.example.test/// "),
                "api/auth/signals/stream"
            ),
            "https://rt.example.test/api/auth/signals/stream"
        );
    }

    #[test]
    fn the_config_handle_is_shared_with_the_stream_owner() {
        let transport = FetchTransport::default();
        let clone = transport.clone();
        clone.set_base_url(Some("https://rt.example.test/".to_owned()));
        clone.set_authorization(Some("Bearer t".to_owned()));
        let config = transport.config.borrow();
        assert_eq!(config.base_url.as_deref(), Some("https://rt.example.test/"));
        assert_eq!(config.authorization.as_deref(), Some("Bearer t"));
    }
}
