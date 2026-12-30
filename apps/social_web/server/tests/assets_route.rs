//! HTTP conformance for the opt-in `/flora-assets/*` delivery route (P5-3).
//!
//! The registry's own contract (manifest shape, hashes, size limits) is unit
//! tested in `flora-shell::assets`; these tests drive the real public router to
//! pin what a browser actually receives: per-role content types, cache policy,
//! ETag, `Vary`, `nosniff`, CORP, gzip negotiation, HEAD, and the `404` surface
//! for anything the verified manifest does not name.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderName, Request, StatusCode, header};
use axum::response::Response;
use data_encoding::HEXLOWER;
use ed25519_dalek::SigningKey;
use flora_shell::assets::WasmAssets;
use flora_shell::epoch_check::{
    BoxFuture, EpochCheckResponse, EpochCheckUpstream, SessionStore, ShellState, UpstreamError,
    public_router_with,
};
use flora_shell::policy::ShellPolicy;
use flora_shell::upstream_context::UpstreamKeyRing;
use sha2::{Digest, Sha256};
use social_web_server::app;
use tower::util::ServiceExt;

const BUILD: &str = "0123456789abcdef";
const LOADER: &[u8] = b"/* flora loader */";
const GLUE: &[u8] = b"export default 1;";
const WASM: &[u8] = b"\0asm\x01\0\0\0";
const DECOY: &[u8] = b"\0asm second wasm must never be served";

struct NoSessions;

impl SessionStore for NoSessions {
    fn access_token(&self, _session_id: &str) -> Option<String> {
        None
    }
}

struct NoUpstream;

impl EpochCheckUpstream for NoUpstream {
    fn check<'a>(
        &'a self,
        _access_token: &'a str,
        _body: &'a [u8],
    ) -> BoxFuture<'a, Result<EpochCheckResponse, UpstreamError>> {
        Box::pin(async { Err(UpstreamError::Unavailable) })
    }
}

fn base_state() -> ShellState {
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    ShellState::new(
        ShellPolicy::social(),
        Arc::new(NoSessions),
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
}

/// Writes a verified asset set plus a decoy wasm file the manifest never names.
fn write_asset_set(label: &str) -> (PathBuf, Vec<u8>) {
    let dir = std::env::temp_dir().join(format!(
        "flora-assets-route-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(BUILD)).expect("dir");

    let files = [
        (
            "loader",
            "flora_entry.js",
            LOADER,
            "text/javascript; charset=utf-8",
        ),
        (
            "glue",
            "social_web_wasm_entry.js",
            GLUE,
            "text/javascript; charset=utf-8",
        ),
        (
            "wasm",
            "social_web_wasm_entry_bg.wasm",
            WASM,
            "application/wasm",
        ),
    ];
    let mut manifest =
        format!(r#"{{"schema":1,"route_group":"social","entry_abi":1,"build":"{BUILD}","files":["#)
            .into_bytes();
    for (index, (role, name, bytes, content_type)) in files.iter().enumerate() {
        let path = format!("{BUILD}/{name}");
        std::fs::write(dir.join(&path), bytes).expect("asset");
        if index > 0 {
            manifest.push(b',');
        }
        manifest.extend_from_slice(
            format!(
                r#"{{"path":"{path}","role":"{role}","content_type":"{content_type}","sha256":"{}","bytes":{}}}"#,
                HEXLOWER.encode(&Sha256::digest(bytes)),
                bytes.len()
            )
            .as_bytes(),
        );
    }
    manifest.extend_from_slice(b"]}");
    std::fs::write(dir.join("manifest.json"), &manifest).expect("manifest");
    // Not listed by the manifest: the registry must ignore it and the router
    // must answer 404 instead of serving a second `.wasm` from the directory.
    std::fs::write(dir.join(BUILD).join("second_bg.wasm"), DECOY).expect("decoy");
    (dir, manifest)
}

fn assets_router(label: &str) -> (axum::Router, PathBuf, Vec<u8>) {
    let (dir, manifest) = write_asset_set(label);
    let assets = WasmAssets::from_dir(&dir).expect("verified assets");
    let state = base_state().with_assets(Arc::new(assets));
    (public_router_with(state, app()), dir, manifest)
}

async fn request(
    router: &axum::Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    router
        .clone()
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response")
}

async fn body_bytes(response: Response) -> Vec<u8> {
    axum::body::to_bytes(response.into_body(), 2_000_000)
        .await
        .expect("body")
        .to_vec()
}

fn header_value(response: &Response, name: HeaderName) -> &str {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

fn sha256_etag(bytes: &[u8]) -> String {
    format!("\"{}\"", HEXLOWER.encode(&Sha256::digest(bytes)))
}

const CORP: HeaderName = HeaderName::from_static("cross-origin-resource-policy");
const IMMUTABLE: &str = "public, max-age=31536000, immutable";

#[tokio::test]
async fn every_role_is_served_with_pinned_headers_and_its_bytes() {
    let (router, dir, _) = assets_router("headers");
    for (name, bytes, content_type) in [
        ("flora_entry.js", LOADER, "text/javascript; charset=utf-8"),
        (
            "social_web_wasm_entry.js",
            GLUE,
            "text/javascript; charset=utf-8",
        ),
        ("social_web_wasm_entry_bg.wasm", WASM, "application/wasm"),
    ] {
        let response = request(
            &router,
            "GET",
            &format!("/flora-assets/{BUILD}/{name}"),
            &[],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(
            header_value(&response, header::CONTENT_TYPE),
            content_type,
            "{name}"
        );
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            IMMUTABLE,
            "{name}"
        );
        assert_eq!(
            header_value(&response, header::ETAG),
            sha256_etag(bytes),
            "{name}"
        );
        assert_eq!(header_value(&response, header::VARY), "Accept-Encoding");
        assert_eq!(
            header_value(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
        assert_eq!(header_value(&response, CORP), "same-origin");
        assert!(response.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(body_bytes(response).await, bytes, "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn gzip_is_negotiated_and_identity_is_honoured() {
    let (router, dir, _) = assets_router("gzip");
    let uri = format!("/flora-assets/{BUILD}/social_web_wasm_entry_bg.wasm");

    let response = request(
        &router,
        "GET",
        &uri,
        &[("accept-encoding", "br, gzip;q=0.8")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header_value(&response, header::CONTENT_ENCODING), "gzip");
    assert_eq!(header_value(&response, header::ETAG), sha256_etag(WASM));
    let compressed = body_bytes(response).await;
    assert_ne!(compressed, WASM, "gzip body must be encoded");
    let mut decoder = flate2::read::GzDecoder::new(compressed.as_slice());
    let mut decoded = Vec::new();
    std::io::Read::read_to_end(&mut decoder, &mut decoded).expect("decode");
    assert_eq!(decoded, WASM);

    for encoding in ["identity", "gzip;q=0", "br"] {
        let response = request(&router, "GET", &uri, &[("accept-encoding", encoding)]).await;
        assert_eq!(response.status(), StatusCode::OK, "{encoding}");
        assert!(
            response.headers().get(header::CONTENT_ENCODING).is_none(),
            "{encoding}"
        );
        assert_eq!(body_bytes(response).await, WASM, "{encoding}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn head_returns_the_headers_without_a_body() {
    let (router, dir, _) = assets_router("head");
    let response = request(
        &router,
        "HEAD",
        &format!("/flora-assets/{BUILD}/flora_entry.js"),
        &[],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(header_value(&response, header::ETAG), sha256_etag(LOADER));
    assert!(body_bytes(response).await.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_manifest_is_served_verbatim_and_not_cached() {
    let (router, dir, manifest) = assets_router("manifest");
    let response = request(&router, "GET", "/flora-assets/manifest.json", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        "application/json"
    );
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-cache");
    assert!(response.headers().get(header::ETAG).is_none());
    assert_eq!(body_bytes(response).await, manifest);

    let parsed: serde_json::Value = serde_json::from_slice(&manifest).expect("json");
    let wasm: Vec<&str> = parsed["files"]
        .as_array()
        .expect("files")
        .iter()
        .filter(|file| file["role"] == "wasm")
        .map(|file| file["path"].as_str().expect("path"))
        .collect();
    assert_eq!(
        wasm,
        [format!("{BUILD}/social_web_wasm_entry_bg.wasm").as_str()],
        "exactly one wasm, at the pinned name"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn unlisted_or_unregistered_assets_are_404() {
    let (router, dir, _) = assets_router("missing");
    for uri in [
        format!("/flora-assets/{BUILD}/second_bg.wasm"),
        format!("/flora-assets/{BUILD}/other.js"),
        "/flora-assets/ffffffffffffffff/flora_entry.js".to_string(),
        "/flora-assets/manifest.json.bak".to_string(),
    ] {
        let response = request(&router, "GET", &uri, &[]).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            "no-store",
            "{uri}"
        );
        assert_eq!(
            header_value(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
        assert!(body_bytes(response).await.is_empty(), "{uri}");
    }
    let _ = std::fs::remove_dir_all(dir);

    // Without the opt-in registry the router mounts no asset route at all.
    let plain = public_router_with(base_state(), app());
    let response = request(
        &plain,
        "GET",
        &format!("/flora-assets/{BUILD}/flora_entry.js"),
        &[],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_page_from_the_same_router_carries_the_loader_tag() {
    let (router, dir, _) = assets_router("page");
    let response = request(&router, "GET", "/rules", &[("accept-language", "en")]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = String::from_utf8(body_bytes(response).await).expect("utf8");
    assert!(html.contains(&format!(
        "<script src=\"/flora-assets/{BUILD}/flora_entry.js\" integrity=\"sha384-"
    )));
    assert!(html.contains(&format!(
        "data-flora-wasm-sha256=\"{}\"",
        HEXLOWER.encode(&Sha256::digest(WASM))
    )));
    assert_eq!(html.matches("<script").count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}
