//! Dev-only browser assets owned by the legacy Next tree.
//!
//! The shell serves HTML and owns its CSS, but the hashed font files and the
//! public logo mark still live under `apps/web`. Local dev points
//! `SHELL_DEV_WEB_DIR` at that directory so the browser resolves
//! `/_next/static/media/*.woff2` and `/logo-mark.svg` without a Next server;
//! production leaves the variable unset and nginx keeps owning those paths.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::epoch_check::ShellState;

/// Environment variable naming the `apps/web` directory for dev assets.
pub const DEV_WEB_DIR_ENV: &str = "SHELL_DEV_WEB_DIR";

/// Resolver for dev-only Next static and public files.
#[derive(Debug, Clone)]
pub struct DevWebAssets {
    root: PathBuf,
}

impl DevWebAssets {
    /// Reads [`DEV_WEB_DIR_ENV`]; `None` when unset or blank.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let raw = std::env::var(DEV_WEB_DIR_ENV).ok()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(Self {
            root: PathBuf::from(trimmed),
        })
    }

    /// Builds a resolver over one `apps/web` root.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Serves one `/_next/static/*` file.
    #[must_use]
    pub fn next_static(&self, relative: &str) -> Response {
        serve_file(&self.root.join(".next").join("static"), relative)
    }

    /// Serves one file from the Next `public/` directory.
    #[must_use]
    pub fn public_file(&self, relative: &str) -> Response {
        serve_file(&self.root.join("public"), relative)
    }
}

fn serve_file(base: &Path, relative: &str) -> Response {
    let Some(rel) = safe_relative(relative) else {
        return not_found();
    };
    let path = base.join(rel);
    let Ok(bytes) = std::fs::read(&path) else {
        return not_found();
    };
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(&path)),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "not found").into_response()
}

fn safe_relative(relative: &str) -> Option<PathBuf> {
    if relative.is_empty() || relative.len() > 256 {
        return None;
    }
    let mut out = PathBuf::new();
    for segment in relative.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.len() > 128
            || !segment
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        {
            return None;
        }
        out.push(segment);
    }
    Some(out)
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "woff2" => "font/woff2",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// `GET /_next/static/{*path}`: hashed fonts and scripts from the Next tree.
pub async fn next_static(
    State(state): State<ShellState>,
    AxumPath(path): AxumPath<String>,
) -> Response {
    match state.dev_web.as_deref() {
        Some(dev) => dev.next_static(&path),
        None => not_found(),
    }
}

/// `GET /logo-mark.svg`: the public logo mark from the Next `public/` tree.
pub async fn public_logo_mark(State(state): State<ShellState>) -> Response {
    match state.dev_web.as_deref() {
        Some(dev) => dev.public_file("logo-mark.svg"),
        None => not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traversal_and_unexpected_shapes_are_rejected() {
        assert!(safe_relative("media/font.woff2").is_some());
        assert!(safe_relative("../public/logo-mark.svg").is_none());
        assert!(safe_relative("media/../../Cargo.toml").is_none());
        assert!(safe_relative("media\\font.woff2").is_none());
        assert!(safe_relative("/media/font.woff2").is_none());
        assert!(safe_relative("").is_none());
    }

    #[test]
    fn content_types_cover_the_dev_assets() {
        assert_eq!(content_type(Path::new("a.woff2")), "font/woff2");
        assert_eq!(content_type(Path::new("logo-mark.svg")), "image/svg+xml");
    }
}
