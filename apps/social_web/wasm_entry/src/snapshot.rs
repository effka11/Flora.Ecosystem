#![forbid(unsafe_code)]
//! `ClientCacheSnapshot` reader for the hydrated route group.
//!
//! The snapshot is the only client-side cache. Its field allowlist is closed by
//! the shell schema (`artifacts/contracts/shell`); this reader decodes the same
//! shape with `deny_unknown_fields`, so widening the allowlist requires touching
//! the contract, not this crate. Public/SEO routes never carry a snapshot:
//! [`accept`] refuses one unless the route is authenticated, and there is no
//! client-side read-through or second cache.

use serde::Deserialize;

/// Element id of the embedded snapshot JSON block.
pub const SNAPSHOT_ELEMENT_ID: &str = "__flora_snapshot";

/// Contract version this reader accepts; must match the shell schema const.
pub const SNAPSHOT_VERSION: i64 = 1;

/// One allowlisted cache entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotEntry {
    /// Stable entity id.
    pub id: String,
    /// Entity kind.
    pub kind: String,
    /// Display label.
    pub display_name: Option<String>,
    /// Badge/count.
    pub count: Option<u64>,
    /// Last update, unix seconds.
    pub updated_at: Option<i64>,
}

/// Decoded snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Route the snapshot was rendered for.
    pub route: String,
    /// Render time, unix seconds.
    pub generated_at: i64,
    /// Freshness window.
    pub ttl_seconds: u64,
    /// Allowlisted entries.
    pub entries: Vec<SnapshotEntry>,
}

impl Snapshot {
    /// Whether the snapshot is inside its freshness window at `now`.
    #[must_use]
    pub fn is_fresh(&self, now: i64) -> bool {
        self.generated_at > 0
            && now >= self.generated_at
            && now
                <= self
                    .generated_at
                    .saturating_add(i64::try_from(self.ttl_seconds).unwrap_or(i64::MAX))
    }
}

/// Classification of the snapshot block found in the DOM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotOutcome {
    /// No snapshot block; the route fetches or renders without one.
    Absent,
    /// Snapshot accepted by the closed shape.
    Usable(Snapshot),
    /// A newer/older contract version; discard.
    UnsupportedVersion {
        /// Version found in the payload.
        observed: i64,
    },
    /// Invalid payload (unknown field, wrong type, empty id/kind).
    Invalid,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSnapshot {
    entries: Vec<RawEntry>,
    generated_at: i64,
    route: String,
    snapshot_version: i64,
    ttl_seconds: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    count: Option<u64>,
    display_name: Option<String>,
    id: String,
    kind: String,
    updated_at: Option<i64>,
}

/// Classifies the snapshot JSON text.
#[must_use]
pub fn classify(raw: Option<&str>) -> SnapshotOutcome {
    let Some(raw) = raw else {
        return SnapshotOutcome::Absent;
    };
    let probe: serde_json::Value = match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(_) => return SnapshotOutcome::Invalid,
    };
    let Some(version) = probe
        .get("snapshot_version")
        .and_then(serde_json::Value::as_i64)
    else {
        return SnapshotOutcome::Invalid;
    };
    if version != SNAPSHOT_VERSION {
        return SnapshotOutcome::UnsupportedVersion { observed: version };
    }
    let raw: RawSnapshot = match serde_json::from_str(raw) {
        Ok(raw) => raw,
        Err(_) => return SnapshotOutcome::Invalid,
    };
    if raw.snapshot_version != SNAPSHOT_VERSION {
        return SnapshotOutcome::UnsupportedVersion {
            observed: raw.snapshot_version,
        };
    }
    if raw.route.is_empty()
        || raw
            .entries
            .iter()
            .any(|entry| entry.id.is_empty() || entry.kind.is_empty())
    {
        return SnapshotOutcome::Invalid;
    }
    SnapshotOutcome::Usable(Snapshot {
        route: raw.route,
        generated_at: raw.generated_at,
        ttl_seconds: raw.ttl_seconds,
        entries: raw
            .entries
            .into_iter()
            .map(|entry| SnapshotEntry {
                id: entry.id,
                kind: entry.kind,
                display_name: entry.display_name,
                count: entry.count,
                updated_at: entry.updated_at,
            })
            .collect(),
    })
}

/// Returns the snapshot only for an authenticated route with a usable payload.
#[must_use]
pub fn accept(outcome: &SnapshotOutcome, authenticated: bool) -> Option<&Snapshot> {
    if !authenticated {
        return None;
    }
    match outcome {
        SnapshotOutcome::Usable(snapshot) => Some(snapshot),
        SnapshotOutcome::Absent
        | SnapshotOutcome::UnsupportedVersion { .. }
        | SnapshotOutcome::Invalid => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEN: &str = r#"{
        "entries":[{"count":3,"display_name":"Ann","id":"c-1","kind":"conversation","updated_at":1000}],
        "generated_at":1000,
        "route":"feed",
        "snapshot_version":1,
        "ttl_seconds":30
    }"#;

    #[test]
    fn green_snapshot_decodes_within_the_allowlist() {
        let SnapshotOutcome::Usable(snapshot) = classify(Some(GREEN)) else {
            panic!("green snapshot");
        };
        assert_eq!(snapshot.route, "feed");
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].display_name.as_deref(), Some("Ann"));
        assert!(snapshot.is_fresh(1_030));
        assert!(!snapshot.is_fresh(1_031));
        assert!(!snapshot.is_fresh(999));
    }

    #[test]
    fn unknown_version_is_discarded_before_decoding() {
        let bumped = GREEN.replace("\"snapshot_version\":1", "\"snapshot_version\":2");
        assert_eq!(
            classify(Some(&bumped)),
            SnapshotOutcome::UnsupportedVersion { observed: 2 }
        );
    }

    #[test]
    fn unknown_fields_and_missing_ids_are_rejected() {
        let extra_top = GREEN.replace(
            "\"ttl_seconds\":30",
            "\"ttl_seconds\":30,\"tokens\":[\"secret\"]",
        );
        assert_eq!(classify(Some(&extra_top)), SnapshotOutcome::Invalid);

        let extra_entry = GREEN.replace(
            "\"kind\":\"conversation\"",
            "\"kind\":\"conversation\",\"body\":\"plaintext\"",
        );
        assert_eq!(classify(Some(&extra_entry)), SnapshotOutcome::Invalid);

        let empty_id = GREEN.replace("\"id\":\"c-1\"", "\"id\":\"\"");
        assert_eq!(classify(Some(&empty_id)), SnapshotOutcome::Invalid);

        assert_eq!(classify(None), SnapshotOutcome::Absent);
        assert_eq!(classify(Some("not json")), SnapshotOutcome::Invalid);
        assert_eq!(classify(Some("{}")), SnapshotOutcome::Invalid);
    }

    #[test]
    fn public_routes_never_accept_a_snapshot() {
        let outcome = classify(Some(GREEN));
        assert!(accept(&outcome, false).is_none());
        assert!(accept(&outcome, true).is_some());
        assert!(accept(&SnapshotOutcome::Invalid, true).is_none());
        assert!(accept(&SnapshotOutcome::Absent, true).is_none());
        assert!(accept(&SnapshotOutcome::UnsupportedVersion { observed: 2 }, true).is_none());
    }
}
