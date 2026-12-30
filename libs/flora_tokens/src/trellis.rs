//! Placement source-of-truth loader and cross-checks.
//!
//! Reads the machine-readable trellis SoT — `design/grid.json`,
//! `design/layout/committed_routes.json`, `design/layout/surfaces.json`, the
//! nudge ledger `design/layout/nudges.json` and every authored
//! `design/layout/<platform>/<surface>.json` — and validates each layout with
//! [`flora_trellis::validate`]. The law is `documents/design/client_trellis.md`.
//!
//! Cross-checks enforced here:
//!
//! - committed routes are unique by `platform + path`;
//! - every mapping key matches a committed route exactly once, and every
//!   committed route is mapped;
//! - surfaces are unique by `platform + surface`, declared layout paths are
//!   `design/layout/<platform>/<surface>.json`, and every surface is used;
//! - an authored layout file matches its directory and file name, references a
//!   declared surface and passes the edge-law validator;
//! - the nudge ledger is the authority: a layout nudge has an exact ledger copy
//!   and every ledger entry has an authored nudge; duplicates are errors.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::io::ErrorKind;
use std::path::Path;

use flora_trellis::{
    Anchor, BoxKind, BoxNode, BoxSpan, Frame, MeasuredBox, Nudge, Platform, Repeat, RepeatAxis,
    SurfaceLayout, ViolationCode, validate,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use thiserror::Error;

use crate::design::{DesignError, GridDoc, grid_step_fine};

/// Error produced while loading or cross-checking the placement SoT.
#[derive(Debug, Error)]
pub enum TrellisError {
    /// A source file or directory could not be read.
    #[error("{path}: {source}")]
    Read {
        /// Repository-relative path of the failing source.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// A source file is not valid JSON for its schema.
    #[error("{path}: {source}")]
    Json {
        /// Repository-relative path of the failing source.
        path: String,
        /// Underlying serde error.
        #[source]
        source: serde_json::Error,
    },
    /// `design/grid.json` violates the grid contract.
    #[error("design/grid.json: {0}")]
    Grid(#[from] DesignError),
    /// The documents decoded but violate a SoT cross-check.
    #[error("{0}")]
    Schema(String),
    /// Authored layouts violate the edge law; the CLI reports them as findings.
    #[error("{layouts} layout(s), {} edge-law violation(s)", .violations.len())]
    Violations {
        /// Number of authored layouts inspected.
        layouts: usize,
        /// Edge-law violations in deterministic order.
        violations: Vec<LayoutViolation>,
    },
}

/// Platform directory name as written in the JSON SoT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlatformName {
    /// `apps/social_web` / `apps/web`.
    Web,
    /// `apps/gov_web` / `apps/gov`.
    Gov,
    /// `apps/mobile`.
    Mobile,
}

impl PlatformName {
    /// Directory and JSON name (`web`, `gov`, `mobile`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Gov => "gov",
            Self::Mobile => "mobile",
        }
    }

    /// Rendering target from `flora_trellis`.
    #[must_use]
    pub fn platform(self) -> Platform {
        match self {
            Self::Web => Platform::Web,
            Self::Gov => Platform::Gov,
            Self::Mobile => Platform::Mobile,
        }
    }
}

impl fmt::Display for PlatformName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// `design/layout/committed_routes.json`: checked-in file inventory.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommittedRoutesDoc {
    /// Schema version; only `1` is accepted.
    pub version: u32,
    /// Inventory records; the key is `platform + path`.
    pub entries: Vec<CommittedRouteEntry>,
}

/// One committed route record.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommittedRouteEntry {
    /// Platform directory name.
    pub platform: PlatformName,
    /// App file path relative to the repository root.
    pub path: String,
    /// Route rendered by the file; absent for `_layout`/`+html` and repeated by
    /// legacy redirects.
    pub route: Option<String>,
}

/// `design/layout/surfaces.json`: surface coverage.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfacesDoc {
    /// Schema version; only `1` is accepted.
    pub version: u32,
    /// Surface inventory records.
    pub surfaces: Vec<SurfaceEntry>,
    /// Inventory-to-surface mapping; one record per committed route.
    pub mapping: Vec<MappingEntry>,
}

/// One surface declaration; unique by `(platform, surface)`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceEntry {
    /// Platform directory name.
    pub platform: PlatformName,
    /// Surface name (`snake_case`, file stem).
    pub surface: String,
    /// Layout path, `design/layout/<platform>/<surface>.json`.
    pub layout: String,
}

/// One committed route mapped to a surface or marked `N/A`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappingEntry {
    /// Platform directory name.
    pub platform: PlatformName,
    /// App file path relative to the repository root.
    pub path: String,
    /// Target surface; mutually exclusive with [`Self::na`].
    pub surface: Option<String>,
    /// `N/A` class; mutually exclusive with [`Self::surface`].
    pub na: Option<NaKind>,
    /// Why the record has no rendered surface; required for `N/A`.
    pub reason: Option<String>,
}

/// Closed set of `N/A` reasons from the surface inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NaKind {
    /// Route-group/screen shell (`_layout`).
    Shell,
    /// Legacy redirect.
    Redirect,
    /// Root entry that only redirects.
    Entry,
    /// Expo Router web HTML wrapper.
    Html,
    /// Not-found screen mapped through an auxiliary surface.
    NotFound,
    /// Upgrade-required gate.
    Upgrade,
    /// Auxiliary screen.
    Auxiliary,
}

/// `design/layout/nudges.json`: the authoritative nudge ledger.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NudgesDoc {
    /// Schema version; only `1` is accepted.
    pub version: u32,
    /// Ledger records; unique by `(platform, surface, box)`.
    pub nudges: Vec<NudgeEntry>,
}

/// One ledger nudge; edges default to `0` when omitted.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NudgeEntry {
    /// Platform directory name.
    pub platform: PlatformName,
    /// Surface name.
    pub surface: String,
    /// Box id inside the surface layout.
    #[serde(rename = "box")]
    pub r#box: String,
    /// Left pixel-edge shift, sPx.
    #[serde(default)]
    pub left: i32,
    /// Top pixel-edge shift, sPx.
    #[serde(default)]
    pub top: i32,
    /// Right (far) pixel-edge shift, sPx.
    #[serde(default)]
    pub right: i32,
    /// Bottom (far) pixel-edge shift, sPx.
    #[serde(default)]
    pub bottom: i32,
    /// Why the shift exists; must be non-empty.
    pub reason: String,
    /// Who owns the shift; must be non-empty.
    pub owner: String,
}

/// One authored `design/layout/<platform>/<surface>.json` file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutDoc {
    /// Surface name; must equal the file stem.
    pub surface: String,
    /// Platform; must equal the directory name.
    pub platform: PlatformName,
    /// Available frame in fine cells.
    pub frame: FrameDoc,
    /// Box tree; array order is sibling and z-order.
    pub boxes: Vec<BoxDoc>,
}

/// Frame declaration in fine cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameDoc {
    /// Frame width, fine cells.
    pub cols: i32,
    /// Frame height, fine cells.
    pub rows: i32,
}

/// One box declaration of a layout file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxDoc {
    /// Unique id inside the surface.
    pub id: String,
    /// Parent id or `null`; the key is required.
    pub parent: ParentRef,
    /// Box role.
    pub kind: BoxKindName,
    /// Insets from the parent edges.
    pub anchor: AnchorDoc,
    /// Fixed span; mutually exclusive per axis with the far anchors.
    pub size: Option<SizeDoc>,
    /// Gap between children, fine cells; defaults to `0`.
    #[serde(default)]
    pub gap: i32,
    /// List declaration of this container.
    pub repeat: Option<RepeatDoc>,
    /// Explicit per-edge pixel shift.
    pub nudge: Option<NudgeDoc>,
}

/// Required `parent` field of [`BoxDoc`]: `null` or a parent box id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParentRef(pub Option<String>);

impl<'de> Deserialize<'de> for ParentRef {
    fn deserialize<Deserializer>(deserializer: Deserializer) -> Result<Self, Deserializer::Error>
    where
        Deserializer: serde::Deserializer<'de>,
    {
        Option::<String>::deserialize(deserializer).map(Self)
    }
}

/// Anchor insets in fine cells; missing edges are open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorDoc {
    /// Near horizontal inset.
    pub left: Option<i32>,
    /// Near vertical inset.
    pub top: Option<i32>,
    /// Far horizontal inset.
    pub right: Option<i32>,
    /// Far vertical inset.
    pub bottom: Option<i32>,
}

/// Fixed span declaration, fine cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeDoc {
    /// Fixed width (`w` in the law example).
    pub w: Option<i32>,
    /// Fixed height (`h` in the law example).
    pub h: Option<i32>,
}

/// Role of a box in a layout file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoxKindName {
    /// Lays out children.
    Container,
    /// Grid frame with free content.
    Content,
    /// Decorative layer.
    Decor,
    /// Overlay layer.
    Overlay,
}

impl From<BoxKindName> for BoxKind {
    fn from(kind: BoxKindName) -> Self {
        match kind {
            BoxKindName::Container => Self::Container,
            BoxKindName::Content => Self::Content,
            BoxKindName::Decor => Self::Decor,
            BoxKindName::Overlay => Self::Overlay,
        }
    }
}

/// Repeat/list declaration of a container.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepeatDoc {
    /// Growth axis.
    pub axis: RepeatAxisName,
    /// Template child id.
    pub item: String,
    /// Row height along the axis, fine cells.
    pub item_h: i32,
    /// Gap between rows, fine cells; defaults to `0`.
    #[serde(default)]
    pub gap: i32,
    /// Declarative fill flag; defaults to `false`.
    #[serde(default)]
    pub fill: bool,
}

/// Axis along which a repeat list grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatAxisName {
    /// Rows grow horizontally.
    X,
    /// Rows grow vertically.
    Y,
}

impl From<RepeatAxisName> for RepeatAxis {
    fn from(axis: RepeatAxisName) -> Self {
        match axis {
            RepeatAxisName::X => Self::X,
            RepeatAxisName::Y => Self::Y,
        }
    }
}

/// Explicit per-edge nudge inside a layout; edges default to `0`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NudgeDoc {
    /// Left pixel-edge shift, sPx.
    #[serde(default)]
    pub left: i32,
    /// Top pixel-edge shift, sPx.
    #[serde(default)]
    pub top: i32,
    /// Right (far) pixel-edge shift, sPx.
    #[serde(default)]
    pub right: i32,
    /// Bottom (far) pixel-edge shift, sPx.
    #[serde(default)]
    pub bottom: i32,
    /// Why the shift exists; must be non-empty.
    pub reason: String,
    /// Who owns the shift; must be non-empty.
    pub owner: String,
}

/// Conformance measurements file fed to `flora-tokens-trellis conformance`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementsDoc {
    /// Surface the measurements belong to.
    pub surface: String,
    /// Platform directory name.
    pub platform: PlatformName,
    /// Fine-cell step the geometry was measured at.
    pub k: i32,
    /// Measured frame-relative boxes.
    pub boxes: Vec<MeasuredBoxDoc>,
}

/// One measured box; all edges are frame-relative sPx.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredBoxDoc {
    /// Expected box id.
    pub id: String,
    /// Measured near horizontal edge.
    pub left: i32,
    /// Measured near vertical edge.
    pub top: i32,
    /// Measured far (exclusive) horizontal edge.
    pub right: i32,
    /// Measured far (exclusive) vertical edge.
    pub bottom: i32,
}

impl MeasurementsDoc {
    /// Rendering target of the measured surface.
    #[must_use]
    pub fn platform(&self) -> Platform {
        self.platform.platform()
    }

    /// Converts the file records into comparator input.
    #[must_use]
    pub fn measured_boxes(&self) -> Vec<MeasuredBox> {
        self.boxes
            .iter()
            .map(|box_doc| MeasuredBox {
                id: box_doc.id.clone(),
                left: box_doc.left,
                top: box_doc.top,
                right: box_doc.right,
                bottom: box_doc.bottom,
            })
            .collect()
    }
}

/// Smallest fine-cell step per platform (`k_min` of the edge law).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformMinimum {
    /// Web minimum step, sPx.
    pub web: i32,
    /// Gov minimum step, sPx.
    pub gov: i32,
    /// Mobile minimum step, sPx.
    pub mobile: i32,
}

impl PlatformMinimum {
    /// Minimum step for one rendering target.
    #[must_use]
    pub fn for_platform(&self, platform: Platform) -> i32 {
        match platform {
            Platform::Web => self.web,
            Platform::Gov => self.gov,
            Platform::Mobile => self.mobile,
        }
    }
}

/// One authored layout file resolved against the SoT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthoredLayout {
    /// Repository-relative file path.
    pub path: String,
    /// Platform derived from the directory.
    pub platform: PlatformName,
    /// Decoded surface layout.
    pub layout: SurfaceLayout,
}

/// Fully loaded and cross-checked placement SoT.
#[derive(Debug)]
pub struct TrellisSources {
    /// Committed route inventory.
    pub committed_routes: CommittedRoutesDoc,
    /// Surface coverage document.
    pub surfaces: SurfacesDoc,
    /// Nudge ledger.
    pub nudges: NudgesDoc,
    /// Authored layouts in `(platform, surface)` order.
    pub layouts: Vec<AuthoredLayout>,
    /// Minimum fine-cell step per platform.
    pub k_min: PlatformMinimum,
}

impl TrellisSources {
    /// Finds an authored layout by platform and surface.
    #[must_use]
    pub fn layout(&self, platform: Platform, surface: &str) -> Option<&SurfaceLayout> {
        self.layouts
            .iter()
            .find(|authored| {
                authored.platform.platform() == platform && authored.layout.surface == surface
            })
            .map(|authored| &authored.layout)
    }
}

/// One edge-law violation attributed to a surface and box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutViolation {
    /// Surface of the failing layout.
    pub surface: String,
    /// Platform of the failing layout.
    pub platform: Platform,
    /// Box id from the validator, when known.
    pub box_id: Option<String>,
    /// Machine-readable violation kind.
    pub code: ViolationCode,
    /// Human-readable explanation.
    pub message: String,
}

impl fmt::Display for LayoutViolation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let box_id = self.box_id.as_deref().unwrap_or("-");
        write!(
            formatter,
            "{}: {box_id}: {:?}: {}",
            self.surface, self.code, self.message
        )
    }
}

/// Loads and cross-checks the placement source of truth.
///
/// # Errors
///
/// Returns [`TrellisError`] when a source cannot be read, violates its schema,
/// fails a cross-check, or (as [`TrellisError::Violations`]) when authored
/// layouts violate the edge law.
pub fn load_trellis(repo_root: &Path) -> Result<TrellisSources, TrellisError> {
    let grid = GridDoc::parse(&read_text(repo_root, "design/grid.json")?)?;
    let k_min = platform_minimum(&grid)?;

    let committed_routes: CommittedRoutesDoc =
        read_json(repo_root, "design/layout/committed_routes.json")?;
    check_version(
        "design/layout/committed_routes.json",
        committed_routes.version,
    )?;
    let route_keys = committed_route_keys(&committed_routes)?;

    let surfaces: SurfacesDoc = read_json(repo_root, "design/layout/surfaces.json")?;
    check_version("design/layout/surfaces.json", surfaces.version)?;
    let surface_keys = surface_keys(&surfaces)?;
    check_mapping(&surfaces, &route_keys, &surface_keys)?;

    let nudges: NudgesDoc = read_json(repo_root, "design/layout/nudges.json")?;
    check_version("design/layout/nudges.json", nudges.version)?;

    let (layouts, violations) = load_layouts(repo_root, &surfaces, &surface_keys, k_min)?;
    check_ledger(&nudges, &layouts)?;

    if !violations.is_empty() {
        return Err(TrellisError::Violations {
            layouts: layouts.len(),
            violations,
        });
    }

    Ok(TrellisSources {
        committed_routes,
        surfaces,
        nudges,
        layouts,
        k_min,
    })
}

/// Minimum fine-cell step among web scales (web and Gov) and mobile templates.
fn platform_minimum(grid: &GridDoc) -> Result<PlatformMinimum, TrellisError> {
    let web = min_step(grid.web.scales.iter().copied())
        .filter(|step| *step >= 1)
        .ok_or_else(|| schema("design/grid.json: web.scales yields no fine-cell step"))?;
    let mobile = min_step(grid.mobile.templates.iter().map(|template| template.scale))
        .filter(|step| *step >= 1)
        .ok_or_else(|| schema("design/grid.json: mobile.templates yields no fine-cell step"))?;
    Ok(PlatformMinimum {
        web,
        gov: web,
        mobile,
    })
}

fn min_step(scales: impl Iterator<Item = f64>) -> Option<i32> {
    scales
        .map(|scale| i32::try_from(grid_step_fine(scale)).unwrap_or(i32::MAX))
        .min()
}

/// Route key of the committed route inventory and mapping.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct RouteKey {
    platform: PlatformName,
    path: String,
}

fn committed_route_keys(
    committed: &CommittedRoutesDoc,
) -> Result<BTreeSet<RouteKey>, TrellisError> {
    let mut keys = BTreeSet::new();
    for entry in &committed.entries {
        if entry.path.trim().is_empty() {
            return Err(schema(format!(
                "design/layout/committed_routes.json: {} entry has an empty path",
                entry.platform
            )));
        }
        let key = RouteKey {
            platform: entry.platform,
            path: entry.path.clone(),
        };
        if !keys.insert(key) {
            return Err(schema(format!(
                "design/layout/committed_routes.json: duplicate key {} + {}",
                entry.platform, entry.path
            )));
        }
    }
    Ok(keys)
}

fn surface_keys(surfaces: &SurfacesDoc) -> Result<BTreeSet<(PlatformName, String)>, TrellisError> {
    let mut keys = BTreeSet::new();
    for entry in &surfaces.surfaces {
        if entry.surface.trim().is_empty() {
            return Err(schema(format!(
                "design/layout/surfaces.json: {} surface has an empty name",
                entry.platform
            )));
        }
        let expected = layout_path(entry.platform, &entry.surface);
        if entry.layout != expected {
            return Err(schema(format!(
                "design/layout/surfaces.json: surface {} / {} declares layout {:?}, expected {expected:?}",
                entry.platform, entry.surface, entry.layout
            )));
        }
        let key = (entry.platform, entry.surface.clone());
        if !keys.insert(key) {
            return Err(schema(format!(
                "design/layout/surfaces.json: duplicate surface {} / {}",
                entry.platform, entry.surface
            )));
        }
    }
    if keys.is_empty() {
        return Err(schema("design/layout/surfaces.json: no surfaces declared"));
    }
    Ok(keys)
}

fn check_mapping(
    surfaces: &SurfacesDoc,
    route_keys: &BTreeSet<RouteKey>,
    surface_keys: &BTreeSet<(PlatformName, String)>,
) -> Result<(), TrellisError> {
    let mut mapped = BTreeSet::new();
    let mut used_surfaces = BTreeSet::new();
    for entry in &surfaces.mapping {
        let key = RouteKey {
            platform: entry.platform,
            path: entry.path.clone(),
        };
        if !route_keys.contains(&key) {
            return Err(schema(format!(
                "design/layout/surfaces.json: mapping for {} + {} is not in committed_routes.json",
                entry.platform, entry.path
            )));
        }
        if !mapped.insert(key) {
            return Err(schema(format!(
                "design/layout/surfaces.json: duplicate mapping key {} + {}",
                entry.platform, entry.path
            )));
        }
        match (&entry.surface, entry.na) {
            (Some(surface), None) => {
                if entry.reason.is_some() {
                    return Err(schema(format!(
                        "design/layout/surfaces.json: mapping {} + {} has a reason for a surface mapping",
                        entry.platform, entry.path
                    )));
                }
                if surface.trim().is_empty() {
                    return Err(schema(format!(
                        "design/layout/surfaces.json: mapping {} + {} has an empty surface",
                        entry.platform, entry.path
                    )));
                }
                let surface_key = (entry.platform, surface.clone());
                if !surface_keys.contains(&surface_key) {
                    return Err(schema(format!(
                        "design/layout/surfaces.json: mapping {} + {} references undeclared surface {} / {}",
                        entry.platform, entry.path, entry.platform, surface
                    )));
                }
                used_surfaces.insert(surface_key);
            }
            (None, Some(_)) => {
                if entry
                    .reason
                    .as_deref()
                    .is_none_or(|reason| reason.trim().is_empty())
                {
                    return Err(schema(format!(
                        "design/layout/surfaces.json: N/A mapping {} + {} requires a non-empty reason",
                        entry.platform, entry.path
                    )));
                }
            }
            _ => {
                return Err(schema(format!(
                    "design/layout/surfaces.json: mapping {} + {} must declare exactly one of surface or na",
                    entry.platform, entry.path
                )));
            }
        }
    }

    let missing: Vec<String> = route_keys
        .difference(&mapped)
        .map(|key| format!("{} + {}", key.platform, key.path))
        .collect();
    if !missing.is_empty() {
        return Err(schema(format!(
            "design/layout/surfaces.json: mapping is missing {} committed route(s): {}",
            missing.len(),
            missing.join(", ")
        )));
    }

    let unused: Vec<String> = surface_keys
        .difference(&used_surfaces)
        .map(|(platform, surface)| format!("{platform} / {surface}"))
        .collect();
    if !unused.is_empty() {
        return Err(schema(format!(
            "design/layout/surfaces.json: {} surface(s) are not used by mapping: {}",
            unused.len(),
            unused.join(", ")
        )));
    }
    Ok(())
}

/// Loads authored layout files, checks file/directory/surface identity and runs
/// the edge-law validator with the platform `k_min`.
fn load_layouts(
    repo_root: &Path,
    surfaces: &SurfacesDoc,
    surface_keys: &BTreeSet<(PlatformName, String)>,
    k_min: PlatformMinimum,
) -> Result<(Vec<AuthoredLayout>, Vec<LayoutViolation>), TrellisError> {
    let mut layouts = Vec::new();
    let mut violations = Vec::new();
    for platform in [PlatformName::Web, PlatformName::Gov, PlatformName::Mobile] {
        let dir = format!("design/layout/{}", platform.as_str());
        for stem in layout_file_stems(repo_root, &dir)? {
            let path = format!("{dir}/{stem}.json");
            let doc: LayoutDoc = read_json(repo_root, &path)?;
            if doc.surface != stem {
                return Err(schema(format!(
                    "{path}: layout surface {:?} does not match the file name {stem:?}",
                    doc.surface
                )));
            }
            if doc.platform != platform {
                return Err(schema(format!(
                    "{path}: layout platform {} does not match the directory {platform}",
                    doc.platform
                )));
            }
            let surface_key = (platform, doc.surface.clone());
            if !surface_keys.contains(&surface_key) {
                return Err(schema(format!(
                    "{path}: layout surface {platform} / {} is not declared in design/layout/surfaces.json",
                    doc.surface
                )));
            }
            let declared = surfaces
                .surfaces
                .iter()
                .find(|entry| entry.platform == platform && entry.surface == doc.surface)
                .ok_or_else(|| {
                    schema(format!(
                        "{path}: layout surface {platform} / {} is not declared in design/layout/surfaces.json",
                        doc.surface
                    ))
                })?;
            if declared.layout != path {
                return Err(schema(format!(
                    "{path}: declared layout path {:?} does not match the file",
                    declared.layout
                )));
            }

            let layout = doc.into_layout();
            for violation in validate(&layout, k_min.for_platform(platform.platform())) {
                violations.push(LayoutViolation {
                    surface: layout.surface.clone(),
                    platform: layout.platform,
                    box_id: violation.box_id,
                    code: violation.code,
                    message: violation.message,
                });
            }
            layouts.push(AuthoredLayout {
                path,
                platform,
                layout,
            });
        }
    }
    Ok((layouts, violations))
}

/// Enforces the two-way exact match between layout nudges and the ledger.
fn check_ledger(nudges: &NudgesDoc, layouts: &[AuthoredLayout]) -> Result<(), TrellisError> {
    let mut ledger: BTreeMap<(PlatformName, String, String), &NudgeEntry> = BTreeMap::new();
    for entry in &nudges.nudges {
        if entry.surface.trim().is_empty()
            || entry.r#box.trim().is_empty()
            || entry.reason.trim().is_empty()
            || entry.owner.trim().is_empty()
        {
            return Err(schema(format!(
                "design/layout/nudges.json: nudge {} / {} / {} requires a non-empty surface, box, reason and owner",
                entry.platform, entry.surface, entry.r#box
            )));
        }
        let key = (entry.platform, entry.surface.clone(), entry.r#box.clone());
        if ledger.insert(key, entry).is_some() {
            return Err(schema(format!(
                "design/layout/nudges.json: duplicate nudge for {} / {} / {}",
                entry.platform, entry.surface, entry.r#box
            )));
        }
    }

    let mut claimed = BTreeSet::new();
    for authored in layouts {
        for node in &authored.layout.boxes {
            let Some(nudge) = &node.nudge else {
                continue;
            };
            let key = (
                authored.platform,
                authored.layout.surface.clone(),
                node.id.clone(),
            );
            let Some(entry) = ledger.get(&key) else {
                return Err(schema(format!(
                    "{}: box {} has a nudge without a ledger entry in design/layout/nudges.json",
                    authored.path, node.id
                )));
            };
            if entry.left != nudge.left
                || entry.top != nudge.top
                || entry.right != nudge.right
                || entry.bottom != nudge.bottom
                || entry.reason != nudge.reason
                || entry.owner != nudge.owner
            {
                return Err(schema(format!(
                    "design/layout/nudges.json: nudge {} / {} / {} does not match the layout (ledger and layout must be exact copies)",
                    authored.platform, authored.layout.surface, node.id
                )));
            }
            claimed.insert(key);
        }
    }

    for (platform, surface, box_id) in ledger.keys() {
        if !claimed.contains(&(*platform, surface.clone(), box_id.clone())) {
            return Err(schema(format!(
                "design/layout/nudges.json: nudge {platform} / {surface} / {box_id} has no matching layout nudge"
            )));
        }
    }
    Ok(())
}

fn layout_file_stems(repo_root: &Path, dir: &str) -> Result<Vec<String>, TrellisError> {
    let entries = match std::fs::read_dir(repo_root.join(dir)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(TrellisError::Read {
                path: dir.to_owned(),
                source,
            });
        }
    };
    let mut stems = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| TrellisError::Read {
            path: dir.to_owned(),
            source,
        })?;
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(OsStr::to_str) != Some("json") {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(OsStr::to_str) {
            stems.push(stem.to_owned());
        }
    }
    stems.sort();
    Ok(stems)
}

fn layout_path(platform: PlatformName, surface: &str) -> String {
    format!("design/layout/{}/{surface}.json", platform.as_str())
}

fn check_version(path: &str, version: u32) -> Result<(), TrellisError> {
    if version == 1 {
        Ok(())
    } else {
        Err(schema(format!("{path}: version {version} is not 1")))
    }
}

fn read_text(repo_root: &Path, relative: &str) -> Result<String, TrellisError> {
    std::fs::read_to_string(repo_root.join(relative)).map_err(|source| TrellisError::Read {
        path: relative.to_owned(),
        source,
    })
}

fn read_json<T: DeserializeOwned>(repo_root: &Path, relative: &str) -> Result<T, TrellisError> {
    let text = read_text(repo_root, relative)?;
    serde_json::from_str(&text).map_err(|source| TrellisError::Json {
        path: relative.to_owned(),
        source,
    })
}

fn schema(message: impl Into<String>) -> TrellisError {
    TrellisError::Schema(message.into())
}

impl LayoutDoc {
    fn into_layout(self) -> SurfaceLayout {
        SurfaceLayout {
            surface: self.surface,
            platform: self.platform.platform(),
            frame: Frame {
                cols: self.frame.cols,
                rows: self.frame.rows,
            },
            boxes: self.boxes.into_iter().map(BoxDoc::into_node).collect(),
        }
    }
}

impl BoxDoc {
    fn into_node(self) -> BoxNode {
        BoxNode {
            id: self.id,
            parent: self.parent.0,
            kind: self.kind.into(),
            anchor: Anchor {
                left: self.anchor.left,
                top: self.anchor.top,
                right: self.anchor.right,
                bottom: self.anchor.bottom,
            },
            span: BoxSpan {
                width: self.size.as_ref().and_then(|size| size.w),
                height: self.size.as_ref().and_then(|size| size.h),
            },
            gap: self.gap,
            repeat: self.repeat.map(|repeat| Repeat {
                axis: repeat.axis.into(),
                item: repeat.item,
                item_h: repeat.item_h,
                gap: repeat.gap,
                fill: repeat.fill,
            }),
            nudge: self.nudge.map(|nudge| Nudge {
                left: nudge.left,
                top: nudge.top,
                right: nudge.right,
                bottom: nudge.bottom,
                reason: nudge.reason,
                owner: nudge.owner,
            }),
        }
    }
}
