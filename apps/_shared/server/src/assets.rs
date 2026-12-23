#![forbid(unsafe_code)]
//! Shell-owned delivery of the Stage 2B route-group wasm artifact (P5-3).
//!
//! The shell serves exactly the files named by the `manifest.json` produced by
//! `tools/wasm_assets.mjs`: the first-party loader, the wasm-bindgen glue and
//! the single `.wasm` of the route group. File names are fixed inside a
//! per-build hashed directory, so their URLs are immutable; every file is
//! verified against its SHA-256 at startup, and the loader carries the
//! `sha384-…` SRI metadata the document repeats in `<script integrity>`.
//!
//! This is the dev/opt-in delivery path. Without `SHELL_WASM_ASSETS_DIR` the
//! router mounts no `/flora-assets/*` route and pages carry no script tag. The
//! production asset service/CDN and rollback remain P6-1.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use data_encoding::{BASE64, HEXLOWER};
use flate2::Compression;
use flate2::write::GzEncoder;
use render_contracts::HeadTag;
use serde::Deserialize;
use sha2::{Digest, Sha256, Sha384};
use thiserror::Error;

use crate::epoch_check::ShellState;

/// URL prefix owned by the shell asset route.
pub const ASSET_PREFIX: &str = "/flora-assets/";

/// Manifest file served at `/flora-assets/manifest.json`.
pub const MANIFEST_FILE: &str = "manifest.json";

/// Supported manifest schema.
pub const MANIFEST_SCHEMA: u32 = 1;

/// Shell (non-chat) route group served by `social-web-server`.
pub const SOCIAL_ROUTE_GROUP: &str = "social";

/// Messaging-origin route group served by `social-messaging-server`.
pub const MESSAGING_ROUTE_GROUP: &str = "messaging";

/// Loader file name inside the hashed build directory; the loader imports the
/// glue and pins the wasm relative to its own URL, so all three names are fixed.
pub const LOADER_FILE: &str = "flora_entry.js";

/// wasm-bindgen glue file name.
pub const GLUE_FILE: &str = "social_web_wasm_entry.js";

/// Route-group wasm file name (exactly one per build).
pub const WASM_FILE: &str = "social_web_wasm_entry_bg.wasm";

/// Upper bound for the route-group wasm; rejects a malformed manifest early.
pub const MAX_WASM_BYTES: u64 = 8 * 1024 * 1024;

/// Upper bound for loader/glue JS files.
pub const MAX_JS_BYTES: u64 = 1024 * 1024;

/// One asset role in the closed manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// First-party loader.
    Loader,
    /// wasm-bindgen glue.
    Glue,
    /// Route-group wasm artifact.
    Wasm,
}

impl Role {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Loader => "loader",
            Self::Glue => "glue",
            Self::Wasm => "wasm",
        }
    }

    const fn file_name(self) -> &'static str {
        match self {
            Self::Loader => LOADER_FILE,
            Self::Glue => GLUE_FILE,
            Self::Wasm => WASM_FILE,
        }
    }

    const fn content_type(self) -> &'static str {
        match self {
            Self::Loader | Self::Glue => "text/javascript; charset=utf-8",
            Self::Wasm => "application/wasm",
        }
    }

    const fn max_bytes(self) -> u64 {
        match self {
            Self::Loader | Self::Glue => MAX_JS_BYTES,
            Self::Wasm => MAX_WASM_BYTES,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    schema: u32,
    route_group: String,
    entry_abi: u32,
    build: String,
    files: Vec<RawFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    path: String,
    role: Role,
    content_type: String,
    sha256: String,
    bytes: u64,
}

#[derive(Debug)]
struct AssetFile {
    bytes: Bytes,
    gzip: Bytes,
    content_type: &'static str,
    sha256: String,
}

/// Asset registry failure.
#[derive(Debug, Error)]
pub enum AssetError {
    /// The manifest or one of its files could not be read.
    #[error("asset files could not be read: {0}")]
    Io(#[from] std::io::Error),
    /// The manifest is not the closed JSON shape.
    #[error("invalid asset manifest")]
    Manifest,
    /// The manifest was written for another schema version.
    #[error("unsupported asset manifest schema {0}")]
    Schema(u32),
    /// A route-group identity or build directory is malformed.
    #[error("invalid asset {field} {value:?}")]
    InvalidField {
        /// Manifest field name.
        field: &'static str,
        /// Observed value.
        value: String,
    },
    /// A manifest path is outside the build directory or malformed.
    #[error("asset path {path:?} is not {role} inside the build directory")]
    Path {
        /// Manifest path.
        path: String,
        /// Expected role.
        role: &'static str,
    },
    /// The asset set does not contain exactly one file per role.
    #[error("asset set must contain exactly one {0:?} file")]
    Role(&'static str),
    /// A file's content type is outside the closed set.
    #[error("asset {0:?} has an unexpected content type")]
    ContentType(String),
    /// A file size does not match the manifest.
    #[error("asset {path:?} has {observed} bytes; manifest declares {expected}")]
    Size {
        /// Manifest path.
        path: String,
        /// Observed size.
        observed: u64,
        /// Declared size.
        expected: u64,
    },
    /// A file's SHA-256 does not match the manifest.
    #[error("asset {0:?} does not match its manifest hash")]
    Hash(String),
}

/// Verified, in-memory route-group assets.
#[derive(Debug)]
pub struct WasmAssets {
    build: String,
    route_group: String,
    entry_abi: u32,
    manifest_bytes: Bytes,
    loader_url: String,
    loader_integrity: String,
    head_tag: HeadTag,
    files: BTreeMap<String, AssetFile>,
}

impl WasmAssets {
    /// Loads and verifies the manifest and every file it names.
    ///
    /// # Errors
    ///
    /// Returns [`AssetError`] for unreadable files, a malformed/unknown
    /// manifest shape, a path outside the build directory, a content type
    /// outside the closed set, a size mismatch or a hash mismatch.
    pub fn from_dir(dir: &Path) -> Result<Self, AssetError> {
        Self::from_dir_with_route_group(dir, SOCIAL_ROUTE_GROUP)
    }

    /// Same verification for a named route group.
    ///
    /// One artifact per route group: the shell binary accepts only `social`,
    /// the messaging-origin binary only `messaging`, so a misconfigured asset
    /// directory fails the deployment preflight instead of serving the wrong
    /// entry.
    ///
    /// # Errors
    ///
    /// Returns [`AssetError`] for an invalid route-group name or any condition
    /// listed on [`WasmAssets::from_dir`].
    pub fn from_dir_with_route_group(dir: &Path, route_group: &str) -> Result<Self, AssetError> {
        if !valid_route_group(route_group) {
            return Err(AssetError::InvalidField {
                field: "route_group",
                value: route_group.to_string(),
            });
        }
        let manifest_bytes = std::fs::read(dir.join(MANIFEST_FILE))?;
        let raw: RawManifest =
            serde_json::from_slice(&manifest_bytes).map_err(|_| AssetError::Manifest)?;
        if raw.schema != MANIFEST_SCHEMA {
            return Err(AssetError::Schema(raw.schema));
        }
        if !valid_build(&raw.build) {
            return Err(AssetError::InvalidField {
                field: "build",
                value: raw.build,
            });
        }
        if raw.route_group != route_group {
            return Err(AssetError::InvalidField {
                field: "route_group",
                value: raw.route_group,
            });
        }
        if raw.entry_abi == 0 {
            return Err(AssetError::InvalidField {
                field: "entry_abi",
                value: raw.entry_abi.to_string(),
            });
        }

        let mut files = BTreeMap::new();
        let mut loader_integrity = None;
        for file in raw.files {
            if file.content_type != file.role.content_type() {
                return Err(AssetError::ContentType(file.path));
            }
            let expected_path = format!("{}/{}", raw.build, file.role.file_name());
            if file.path != expected_path {
                return Err(AssetError::Path {
                    path: file.path,
                    role: file.role.as_str(),
                });
            }
            if file.bytes > file.role.max_bytes() {
                return Err(AssetError::Size {
                    path: file.path,
                    observed: file.bytes,
                    expected: file.role.max_bytes(),
                });
            }
            if files.contains_key(&file.path) {
                return Err(AssetError::Role(file.role.as_str()));
            }
            let bytes = std::fs::read(dir.join(&file.path))?;
            let observed = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            if observed != file.bytes {
                return Err(AssetError::Size {
                    path: file.path,
                    observed,
                    expected: file.bytes,
                });
            }
            let sha256 = HEXLOWER.encode(&Sha256::digest(&bytes));
            if sha256 != file.sha256 {
                return Err(AssetError::Hash(file.path));
            }
            if file.role == Role::Loader {
                loader_integrity =
                    Some(format!("sha384-{}", BASE64.encode(&Sha384::digest(&bytes))));
            }
            files.insert(
                file.path,
                AssetFile {
                    gzip: gzip_encode(&bytes),
                    bytes: Bytes::from(bytes),
                    content_type: file.role.content_type(),
                    sha256,
                },
            );
        }

        for role in [Role::Loader, Role::Glue, Role::Wasm] {
            let path = format!("{}/{}", raw.build, role.file_name());
            if !files.contains_key(&path) {
                return Err(AssetError::Role(role.as_str()));
            }
        }

        let loader_url = format!("{ASSET_PREFIX}{}/{LOADER_FILE}", raw.build);
        let loader_integrity = loader_integrity.ok_or(AssetError::Role(Role::Loader.as_str()))?;
        let wasm_sha256 = files
            .get(&format!("{}/{WASM_FILE}", raw.build))
            .map(|file| file.sha256.clone())
            .ok_or(AssetError::Role(Role::Wasm.as_str()))?;
        let head_tag = HeadTag::script(loader_url.clone(), loader_integrity.clone())
            .and_then(|tag| tag.with_data("data-flora-entry-abi", raw.entry_abi.to_string()))
            .and_then(|tag| tag.with_data("data-flora-wasm-sha256", wasm_sha256))
            .map_err(|_| AssetError::InvalidField {
                field: "loader",
                value: loader_url.clone(),
            })?;

        Ok(Self {
            build: raw.build,
            route_group: raw.route_group,
            entry_abi: raw.entry_abi,
            manifest_bytes: Bytes::from(manifest_bytes),
            loader_url,
            loader_integrity,
            head_tag,
            files,
        })
    }

    /// Hashed build directory name.
    #[must_use]
    pub fn build(&self) -> &str {
        &self.build
    }

    /// Route group the artifact belongs to.
    #[must_use]
    pub fn route_group(&self) -> &str {
        &self.route_group
    }

    /// Entry ABI the artifact exports.
    #[must_use]
    pub const fn entry_abi(&self) -> u32 {
        self.entry_abi
    }

    /// Loader URL.
    #[must_use]
    pub fn loader_url(&self) -> &str {
        &self.loader_url
    }

    /// Loader SRI metadata.
    #[must_use]
    pub fn loader_integrity(&self) -> &str {
        &self.loader_integrity
    }

    /// Head tag the SSR page repeats for this build.
    #[must_use]
    pub fn head_tag(&self) -> &HeadTag {
        &self.head_tag
    }

    /// Raw manifest JSON, as served on `/flora-assets/manifest.json`.
    #[must_use]
    pub fn manifest_bytes(&self) -> &[u8] {
        &self.manifest_bytes
    }
}

/// Serves one manifest-listed asset. Unlisted paths are `404`.
pub async fn serve(
    State(state): State<ShellState>,
    axum::extract::Path(path): axum::extract::Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(assets) = &state.assets else {
        return not_found();
    };
    serve_from(assets, &path, &headers)
}

/// Serves one asset from an already verified registry (shell and messaging
/// origin share the hash/gzip/ETag logic).
#[must_use]
pub fn serve_from(assets: &WasmAssets, path: &str, headers: &HeaderMap) -> Response {
    if path == MANIFEST_FILE {
        return response(
            Body::from(assets.manifest_bytes.clone()),
            "application/json",
            "no-cache",
            None,
            false,
        );
    }
    let Some(file) = assets.files.get(path) else {
        return not_found();
    };
    let gzip = accepts_gzip(headers);
    let body = if gzip {
        Body::from(file.gzip.clone())
    } else {
        Body::from(file.bytes.clone())
    };
    response(
        body,
        file.content_type,
        "public, max-age=31536000, immutable",
        Some(&file.sha256),
        gzip,
    )
}

fn response(
    body: Body,
    content_type: &str,
    cache_control: &str,
    sha256: Option<&str>,
    gzip: bool,
) -> Response {
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    insert(headers, CONTENT_TYPE, content_type);
    insert(headers, CACHE_CONTROL, cache_control);
    insert(headers, X_CONTENT_TYPE_OPTIONS, "nosniff");
    insert(headers, CROSS_ORIGIN_RESOURCE_POLICY, "same-origin");
    insert(headers, VARY, "Accept-Encoding");
    if gzip {
        insert(headers, CONTENT_ENCODING, "gzip");
    }
    if let Some(sha256) = sha256 {
        insert(headers, ETAG, &format!("\"{sha256}\""));
    }
    response
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    insert(response.headers_mut(), CACHE_CONTROL, "no-store");
    insert(response.headers_mut(), X_CONTENT_TYPE_OPTIONS, "nosniff");
    response
}

fn insert(headers: &mut axum::http::HeaderMap, name: HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

const CONTENT_TYPE: HeaderName = header::CONTENT_TYPE;
const CACHE_CONTROL: HeaderName = header::CACHE_CONTROL;
const X_CONTENT_TYPE_OPTIONS: HeaderName = header::X_CONTENT_TYPE_OPTIONS;
const VARY: HeaderName = header::VARY;
const CONTENT_ENCODING: HeaderName = header::CONTENT_ENCODING;
const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");
const ETAG: HeaderName = header::ETAG;

/// Small `Accept-Encoding` parse: `gzip` is served when it is listed with a
/// non-zero quality. Brotli stays P6-1 (the asset service owns it).
fn accepts_gzip(headers: &HeaderMap) -> bool {
    let Some(value) = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    value.split(',').any(|part| {
        let mut fields = part.trim().split(';');
        let token = fields.next().unwrap_or_default().trim();
        if !token.eq_ignore_ascii_case("gzip") && token != "*" {
            return false;
        }
        fields.all(|field| {
            let Some((name, value)) = field.trim().split_once('=') else {
                return true;
            };
            !name.trim().eq_ignore_ascii_case("q")
                || value.trim().parse::<f32>().map_or(true, |q| q > 0.0)
        })
    })
}

/// Precomputes the gzip body once at startup so requests stay a memory copy.
fn gzip_encode(bytes: &[u8]) -> Bytes {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    if encoder.write_all(bytes).is_err() {
        return Bytes::new();
    }
    encoder.finish().map_or_else(|_| Bytes::new(), Bytes::from)
}

/// Build directory names are a short hash-shaped token: safe as one URL segment.
fn valid_build(build: &str) -> bool {
    (8..=32).contains(&build.len())
        && build
            .chars()
            .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch) || matches!(ch, '-' | '_'))
}

fn valid_route_group(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_lowercase())
        && value
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn accepts(header: &str) -> bool {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_str(header).expect("value"),
        );
        accepts_gzip(&headers)
    }

    #[test]
    fn role_contract_pins_names_and_content_types() {
        assert_eq!(Role::Loader.file_name(), LOADER_FILE);
        assert_eq!(Role::Wasm.content_type(), "application/wasm");
        assert_eq!(Role::Glue.content_type(), "text/javascript; charset=utf-8");
        assert!(Role::Wasm.max_bytes() > Role::Glue.max_bytes());
    }

    #[test]
    fn build_names_are_one_safe_segment() {
        assert!(valid_build("0123456789abcdef"));
        assert!(valid_build("abcdef12"));
        assert!(!valid_build("short"));
        assert!(!valid_build("../0123456789"));
        assert!(!valid_build("0123456789abcde/"));
        assert!(!valid_build("0123456789ABCDEF"));
    }

    #[test]
    fn gzip_is_negotiated_only_when_the_client_accepts_it() {
        assert!(accepts("gzip"));
        assert!(accepts("br, gzip;q=0.8"));
        assert!(accepts("*"));
        assert!(!accepts("br"));
        assert!(!accepts("gzip;q=0"));
        assert!(!accepts("identity"));
    }

    #[test]
    fn gzip_body_round_trips() {
        let source = b"social-web-wasm-entry loader fixture";
        let gzip = gzip_encode(source);
        assert!(!gzip.is_empty());
        let mut decoder = flate2::read::GzDecoder::new(gzip.as_ref());
        let mut decoded = Vec::new();
        decoder.read_to_end(&mut decoded).expect("decode");
        assert_eq!(decoded, source);
    }

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "flora-assets-{label}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("0123456789abcdef")).expect("dir");
        dir
    }

    fn write_asset_set(label: &str, sha_override: Option<&str>) -> std::path::PathBuf {
        write_asset_set_for(label, sha_override, SOCIAL_ROUTE_GROUP)
    }

    fn write_asset_set_for(
        label: &str,
        sha_override: Option<&str>,
        route_group: &str,
    ) -> std::path::PathBuf {
        let dir = temp_dir(label);
        let build = "0123456789abcdef";
        let files = [
            (
                Role::Loader,
                b"/* flora loader */".as_slice(),
                "text/javascript; charset=utf-8",
            ),
            (
                Role::Glue,
                b"export default 1;".as_slice(),
                "text/javascript; charset=utf-8",
            ),
            (Role::Wasm, b"\0asm".as_slice(), "application/wasm"),
        ];
        let mut manifest = Vec::new();
        manifest.push(format!(
            r#"{{"schema":1,"route_group":"{route_group}","entry_abi":1,"build":"{build}","files":["#
        ));
        for (index, (role, bytes, content_type)) in files.iter().enumerate() {
            let path = format!("{build}/{}", role.file_name());
            std::fs::write(dir.join(&path), bytes).expect("asset");
            let sha = sha_override
                .filter(|_| *role == Role::Wasm)
                .map_or_else(|| HEXLOWER.encode(&Sha256::digest(bytes)), str::to_string);
            if index > 0 {
                manifest.push(",".to_string());
            }
            manifest.push(format!(
                r#"{{"path":"{path}","role":"{}","content_type":"{content_type}","sha256":"{sha}","bytes":{}}}"#,
                role.as_str(),
                bytes.len()
            ));
        }
        manifest.push("]}".to_string());
        std::fs::write(dir.join(MANIFEST_FILE), manifest.concat()).expect("manifest");
        dir
    }

    #[test]
    fn valid_asset_set_loads_and_pins_the_loader() {
        let dir = write_asset_set("ok", None);
        let assets = WasmAssets::from_dir(&dir).expect("assets");
        assert_eq!(assets.build(), "0123456789abcdef");
        assert_eq!(assets.route_group(), "social");
        assert_eq!(assets.entry_abi(), 1);
        assert_eq!(
            assets.loader_url(),
            "/flora-assets/0123456789abcdef/flora_entry.js"
        );
        assert!(assets.loader_integrity().starts_with("sha384-"));
        let tag = assets.head_tag().tag();
        assert!(matches!(
            tag,
            render_contracts::HeadTagRef::Script {
                src: "/flora-assets/0123456789abcdef/flora_entry.js",
                integrity: _,
                data,
            } if data.len() == 2
        ));
        assert!(!assets.manifest_bytes().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_route_group_contract_is_exact() {
        let dir = write_asset_set_for("messaging", None, MESSAGING_ROUTE_GROUP);
        let assets = WasmAssets::from_dir_with_route_group(&dir, MESSAGING_ROUTE_GROUP)
            .expect("messaging assets");
        assert_eq!(assets.route_group(), MESSAGING_ROUTE_GROUP);
        assert!(matches!(
            WasmAssets::from_dir(&dir),
            Err(AssetError::InvalidField {
                field: "route_group",
                ..
            })
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let dir = write_asset_set("social-contract", None);
        assert!(matches!(
            WasmAssets::from_dir_with_route_group(&dir, MESSAGING_ROUTE_GROUP),
            Err(AssetError::InvalidField {
                field: "route_group",
                ..
            })
        ));
        assert!(matches!(
            WasmAssets::from_dir_with_route_group(&dir, "Messaging"),
            Err(AssetError::InvalidField {
                field: "route_group",
                ..
            })
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tampered_or_incomplete_asset_set_is_rejected() {
        let dir = write_asset_set("hash", Some("0000"));
        assert!(matches!(
            WasmAssets::from_dir(&dir),
            Err(AssetError::Hash(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let dir = write_asset_set("missing", None);
        std::fs::remove_file(dir.join("0123456789abcdef/social_web_wasm_entry_bg.wasm"))
            .expect("remove");
        assert!(WasmAssets::from_dir(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
