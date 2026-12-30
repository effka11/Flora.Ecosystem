//! Отдача bytea-медиа (images / avatars / videos) — паритет `GetPostImage`, `GetAvatar`, `GetPostVideo`.

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

const CACHE_IMMUTABLE: &str = "public, max-age=31536000";
const CACHE_REVALIDATE: &str = "public, max-age=0, must-revalidate";
const CACHE_PRIVATE: &str = "private, no-store, max-age=0";

#[derive(Clone, Copy)]
pub enum MediaCache {
    PublicImmutable,
    PublicRevalidate,
    PrivateNoStore,
}

impl MediaCache {
    fn header_value(self) -> &'static str {
        match self {
            Self::PublicImmutable => CACHE_IMMUTABLE,
            Self::PublicRevalidate => CACHE_REVALIDATE,
            Self::PrivateNoStore => CACHE_PRIVATE,
        }
    }
}

pub fn cached_media_response(
    data: impl Into<axum::body::Bytes>,
    content_type: &str,
    cache: MediaCache,
) -> Response {
    let mut res = Response::new(Body::from(data.into()));
    *res.status_mut() = StatusCode::OK;
    if let Ok(v) = HeaderValue::from_str(content_type) {
        res.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    if let Ok(v) = HeaderValue::from_str(cache.header_value()) {
        res.headers_mut().insert(header::CACHE_CONTROL, v);
    }
    res.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    res
}

/// Builds a `206 Partial Content` response for one already-sliced byte window.
pub fn partial_media_response(
    slice: Vec<u8>,
    range: crate::http::byte_range::ByteRange,
    total: u64,
    content_type: &str,
    cache: MediaCache,
) -> Response {
    let mut res = Response::new(Body::from(slice));
    *res.status_mut() = StatusCode::PARTIAL_CONTENT;
    if let Ok(v) = HeaderValue::from_str(content_type) {
        res.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    if let Ok(v) = HeaderValue::from_str(cache.header_value()) {
        res.headers_mut().insert(header::CACHE_CONTROL, v);
    }
    res.headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    res.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let content_range = format!("bytes {}-{}/{}", range.start, range.end, total);
    if let Ok(v) = HeaderValue::from_str(&content_range) {
        res.headers_mut().insert(header::CONTENT_RANGE, v);
    }
    res
}

/// Builds a `416 Range Not Satisfiable` response with `Content-Range: bytes */total`.
pub fn range_not_satisfiable_response(total: u64) -> Response {
    let mut res = Response::new(Body::empty());
    *res.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
    res.headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let content_range = format!("bytes */{total}");
    if let Ok(v) = HeaderValue::from_str(&content_range) {
        res.headers_mut().insert(header::CONTENT_RANGE, v);
    }
    res
}
