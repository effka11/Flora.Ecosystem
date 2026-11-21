//! Authenticated data-plane cache policy and `ClientCacheSnapshot` handling
//! (`web-upstream-trust.md` §2, `form-token-contract-draft.md` §4,
//! `stage2b-rust-ui.md` §3.13).
//!
//! Data-plane responses are per-user: `Cache-Control: private, no-store` plus
//! `Vary: Cookie`, so neither a shared cache nor a CDN can serve one user's
//! payload to another. The dehydrated snapshot is the *generated* contract type
//! used as is — the field allowlist is closed by the schema, not widened here.
//! An unknown snapshot version is discarded and the client fetches instead.
//!
//! Public/SEO routes stream without a snapshot; authenticated routes are
//! buffered and carry a snapshot after the data (invariant 13). Assembling the
//! page and the asset pipeline stay in P4-1b.

use http::{HeaderMap, HeaderValue};
use serde::Deserialize;
use thiserror::Error;

use crate::csp::content_security_policy;
use crate::shell_contract::ClientCacheSnapshot;

/// `Cache-Control` for upstream data-plane responses.
pub const DATA_PLANE_CACHE_CONTROL: &str = "private, no-store";

/// `Vary` for upstream data-plane responses.
pub const DATA_PLANE_VARY: &str = "Cookie";

/// Snapshot contract version; must match `snapshot_version.const` in
/// `artifacts/contracts/shell/shell.schema.json` (asserted by a test).
pub const CLIENT_SNAPSHOT_VERSION: i64 = 1;

/// Element id of the embedded snapshot block.
pub const SNAPSHOT_ELEMENT_ID: &str = "__flora_snapshot";

/// Applies the data-plane cache policy.
pub fn apply_data_plane_headers(headers: &mut HeaderMap) {
    headers.insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static(DATA_PLANE_CACHE_CONTROL),
    );
    headers.insert(
        http::header::VARY,
        HeaderValue::from_static(DATA_PLANE_VARY),
    );
}

/// Snapshot decoding failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SnapshotError {
    /// The snapshot declares a version this shell does not understand.
    #[error("client snapshot version {observed} is not supported")]
    UnsupportedVersion {
        /// Version found in the payload.
        observed: i64,
    },
    /// The payload is not a valid snapshot (including unknown fields).
    #[error("client snapshot is not valid")]
    Invalid,
    /// The nonce is not usable for the CSP.
    #[error("snapshot nonce: {0}")]
    Nonce(String),
}

/// Parses a snapshot, discarding an unsupported version before decoding.
///
/// # Errors
///
/// Returns [`SnapshotError::UnsupportedVersion`] for a version other than
/// [`CLIENT_SNAPSHOT_VERSION`] and [`SnapshotError::Invalid`] for anything the
/// closed schema rejects (unknown fields included).
pub fn parse_client_snapshot(bytes: &[u8]) -> Result<ClientCacheSnapshot, SnapshotError> {
    #[derive(Deserialize)]
    struct VersionProbe {
        snapshot_version: i64,
    }
    let probe: VersionProbe = serde_json::from_slice(bytes).map_err(|_| SnapshotError::Invalid)?;
    if probe.snapshot_version != CLIENT_SNAPSHOT_VERSION {
        return Err(SnapshotError::UnsupportedVersion {
            observed: probe.snapshot_version,
        });
    }
    serde_json::from_slice(bytes).map_err(|_| SnapshotError::Invalid)
}

/// Why the client must fetch instead of using a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchReason {
    /// Public/SEO routes stream and never carry a snapshot.
    PublicRoute,
    /// Authenticated route rendered without a snapshot.
    Absent,
    /// Snapshot was rendered for another route.
    RouteMismatch,
    /// Freshness window has passed (or the snapshot has no usable timestamp).
    Expired,
    /// `generated_at` is in the future beyond any acceptable skew.
    ClockSkew,
}

/// What the renderer does with the snapshot for one response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotDisposition {
    /// Embed the snapshot in the page.
    Embed,
    /// Render without a snapshot; the client fetches.
    Fetch(FetchReason),
}

/// Decides whether a snapshot may be embedded.
///
/// Authenticated routes default to a snapshot; public routes never carry one.
#[must_use]
pub fn snapshot_disposition(
    authenticated: bool,
    route: &str,
    snapshot: Option<&ClientCacheSnapshot>,
    now: i64,
) -> SnapshotDisposition {
    if !authenticated {
        return SnapshotDisposition::Fetch(FetchReason::PublicRoute);
    }
    let Some(snapshot) = snapshot else {
        return SnapshotDisposition::Fetch(FetchReason::Absent);
    };
    if snapshot.route.as_str() != route {
        return SnapshotDisposition::Fetch(FetchReason::RouteMismatch);
    }
    if snapshot.generated_at <= 0 {
        return SnapshotDisposition::Fetch(FetchReason::Expired);
    }
    if now < snapshot.generated_at {
        return SnapshotDisposition::Fetch(FetchReason::ClockSkew);
    }
    let ttl = i64::try_from(snapshot.ttl_seconds).unwrap_or(i64::MAX);
    let fresh_until = snapshot.generated_at.saturating_add(ttl);
    if now > fresh_until {
        return SnapshotDisposition::Fetch(FetchReason::Expired);
    }
    SnapshotDisposition::Embed
}

/// Renders the hydration block that carries the snapshot.
///
/// The JSON is escaped so it cannot close the script element; the nonce is the
/// shell's per-response CSP nonce (never an upstream value).
///
/// # Errors
///
/// Returns [`SnapshotError::Nonce`] for an invalid nonce and
/// [`SnapshotError::Invalid`] when the snapshot cannot be serialized.
pub fn render_snapshot_block(
    snapshot: &ClientCacheSnapshot,
    nonce: &str,
) -> Result<String, SnapshotError> {
    content_security_policy(nonce, None)
        .map_err(|error| SnapshotError::Nonce(error.to_string()))?;
    let json = serde_json::to_string(snapshot).map_err(|_| SnapshotError::Invalid)?;
    let json = json
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(format!(
        "<script type=\"application/json\" id=\"{SNAPSHOT_ELEMENT_ID}\" nonce=\"{nonce}\">{json}</script>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_contract::{
        CacheEntry, CacheEntryId, CacheEntryKind, ClientCacheSnapshotRoute,
        ClientCacheSnapshotSnapshotVersion,
    };

    fn entry(id: &str, display_name: Option<&str>) -> CacheEntry {
        CacheEntry {
            count: Some(3),
            display_name: display_name.map(str::to_string),
            id: CacheEntryId::try_from(id).expect("id"),
            kind: CacheEntryKind::try_from("conversation").expect("kind"),
            updated_at: Some(1_000),
        }
    }

    fn snapshot(route: &str) -> ClientCacheSnapshot {
        ClientCacheSnapshot {
            entries: vec![entry("c-1", Some("Ann"))],
            generated_at: 1_000,
            route: ClientCacheSnapshotRoute::try_from(route).expect("route"),
            snapshot_version: ClientCacheSnapshotSnapshotVersion::try_from(CLIENT_SNAPSHOT_VERSION)
                .expect("version"),
            ttl_seconds: 30,
        }
    }

    #[test]
    fn data_plane_headers_are_private_and_cookie_bound() {
        let mut headers = HeaderMap::new();
        apply_data_plane_headers(&mut headers);
        assert_eq!(
            headers
                .get(http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("private, no-store")
        );
        assert_eq!(
            headers
                .get(http::header::VARY)
                .and_then(|value| value.to_str().ok()),
            Some("Cookie")
        );

        // Two users' responses never become shareable: neither is `public`, and
        // both are keyed on the session cookie.
        let mut first = HeaderMap::new();
        let mut second = HeaderMap::new();
        apply_data_plane_headers(&mut first);
        apply_data_plane_headers(&mut second);
        for headers in [&first, &second] {
            let cache_control = headers
                .get(http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok())
                .expect("cache control");
            assert!(cache_control.contains("private"));
            assert!(cache_control.contains("no-store"));
            assert!(!cache_control.contains("public"));
            assert!(!cache_control.contains("max-age"));
            assert_ne!(
                headers
                    .get(http::header::VARY)
                    .and_then(|value| value.to_str().ok()),
                Some("*"),
                "Vary: * would disable caching instead of isolating users"
            );
        }
    }

    #[test]
    fn authenticated_routes_default_to_the_snapshot() {
        let position = snapshot("feed");
        assert_eq!(
            snapshot_disposition(true, "feed", Some(&position), 1_010),
            SnapshotDisposition::Embed
        );
        assert_eq!(
            snapshot_disposition(true, "feed", Some(&position), 1_000),
            SnapshotDisposition::Embed
        );
        assert_eq!(
            snapshot_disposition(true, "feed", Some(&position), 1_030),
            SnapshotDisposition::Embed
        );
    }

    #[test]
    fn public_routes_stream_without_a_snapshot() {
        let position = snapshot("feed");
        assert_eq!(
            snapshot_disposition(false, "feed", Some(&position), 1_010),
            SnapshotDisposition::Fetch(FetchReason::PublicRoute)
        );
    }

    #[test]
    fn every_fallback_renders_without_a_snapshot() {
        let position = snapshot("feed");
        assert_eq!(
            snapshot_disposition(true, "feed", None, 1_010),
            SnapshotDisposition::Fetch(FetchReason::Absent)
        );
        assert_eq!(
            snapshot_disposition(true, "profile", Some(&position), 1_010),
            SnapshotDisposition::Fetch(FetchReason::RouteMismatch)
        );
        assert_eq!(
            snapshot_disposition(true, "feed", Some(&position), 1_100),
            SnapshotDisposition::Fetch(FetchReason::Expired)
        );
        assert_eq!(
            snapshot_disposition(true, "feed", Some(&position), 900),
            SnapshotDisposition::Fetch(FetchReason::ClockSkew)
        );

        let mut zero_ttl = snapshot("feed");
        zero_ttl.ttl_seconds = 0;
        assert_eq!(
            snapshot_disposition(true, "feed", Some(&zero_ttl), 1_001),
            SnapshotDisposition::Fetch(FetchReason::Expired)
        );

        let mut unset = snapshot("feed");
        unset.generated_at = 0;
        assert_eq!(
            snapshot_disposition(true, "feed", Some(&unset), 1_010),
            SnapshotDisposition::Fetch(FetchReason::Expired)
        );
    }

    #[test]
    fn snapshot_version_is_the_schema_version() {
        assert!(
            ClientCacheSnapshotSnapshotVersion::try_from(CLIENT_SNAPSHOT_VERSION).is_ok(),
            "CLIENT_SNAPSHOT_VERSION drifted from the schema const"
        );
        assert!(
            ClientCacheSnapshotSnapshotVersion::try_from(CLIENT_SNAPSHOT_VERSION + 1).is_err(),
            "the generated type accepts more than the contract version"
        );
    }

    #[test]
    fn unsupported_version_is_discarded_before_decoding() {
        let bytes = serde_json::to_vec(&snapshot("feed")).expect("json");
        assert!(parse_client_snapshot(&bytes).is_ok());

        let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("value");
        value["snapshot_version"] = serde_json::json!(2);
        let bumped = serde_json::to_vec(&value).expect("json");
        assert_eq!(
            parse_client_snapshot(&bumped).err(),
            Some(SnapshotError::UnsupportedVersion { observed: 2 })
        );

        assert_eq!(
            parse_client_snapshot(b"not json").err(),
            Some(SnapshotError::Invalid)
        );
        assert_eq!(
            parse_client_snapshot(b"{}").err(),
            Some(SnapshotError::Invalid)
        );
    }

    #[test]
    fn schema_allowlist_rejects_extra_fields() {
        let mut value: serde_json::Value =
            serde_json::from_slice(&serde_json::to_vec(&snapshot("feed")).expect("json"))
                .expect("value");
        value["entries"][0]["body"] = serde_json::json!("secret plaintext");
        let bytes = serde_json::to_vec(&value).expect("json");
        assert_eq!(
            parse_client_snapshot(&bytes).err(),
            Some(SnapshotError::Invalid)
        );

        value["entries"][0]
            .as_object_mut()
            .expect("entry")
            .remove("body");
        value["tokens"] = serde_json::json!(["secret"]);
        let bytes = serde_json::to_vec(&value).expect("json");
        assert_eq!(
            parse_client_snapshot(&bytes).err(),
            Some(SnapshotError::Invalid)
        );
    }

    #[test]
    fn snapshot_block_escapes_markup_and_carries_the_nonce() {
        let position = snapshot("feed");
        let block = render_snapshot_block(&position, "0123456789abcdef").expect("block");
        assert!(block.starts_with("<script type=\"application/json\" id=\"__flora_snapshot\""));
        assert!(block.contains("nonce=\"0123456789abcdef\""));
        assert!(block.ends_with("</script>"));

        let mut hostile = snapshot("feed");
        hostile.entries[0].display_name =
            Some("</script><!-- & <img src=x onerror=alert(1)> \u{2028}".to_string());
        let block = render_snapshot_block(&hostile, "0123456789abcdef").expect("block");
        assert!(!block[..block.len() - "</script>".len()].contains("</script>"));
        assert!(!block.contains("<!--"));
        assert!(!block.contains('\u{2028}'));
        assert!(block.contains("\\u003c/script\\u003e"));

        let json = block
            .split_once('>')
            .expect("open tag")
            .1
            .strip_suffix("</script>")
            .expect("close tag");
        let parsed: serde_json::Value = serde_json::from_str(json).expect("round trip");
        assert_eq!(
            parsed["entries"][0]["display_name"],
            serde_json::json!("</script><!-- & <img src=x onerror=alert(1)> \u{2028}")
        );

        assert!(matches!(
            render_snapshot_block(&position, "short"),
            Err(SnapshotError::Nonce(_))
        ));
    }

    #[test]
    fn serialized_snapshot_carries_only_allowlisted_fields() {
        let json = serde_json::to_value(snapshot("feed")).expect("json");
        let top: Vec<&str> = json
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            top,
            vec![
                "entries",
                "generated_at",
                "route",
                "snapshot_version",
                "ttl_seconds"
            ]
        );
        let entry: Vec<&str> = json["entries"][0]
            .as_object()
            .expect("entry")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            entry,
            vec!["count", "display_name", "id", "kind", "updated_at"]
        );
    }
}
