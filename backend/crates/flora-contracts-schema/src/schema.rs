//! Contract-schema producer: schema well-formedness, deterministic codegen, fixture gates.
//!
//! Two entry points, one per CI job (`documents/plan/w0b-scaffold-plan.md` §1.4):
//!
//! - [`check`] — `contract-schema`: every `artifacts/contracts/**/*.schema.json` is a
//!   well-formed JSON Schema 2020-12 document, the `bridge_abi_version` fixtures hold, and the
//!   shell/bff contracts publish their declared `$defs`, provisional markers and closed field
//!   allowlists with green fixtures accepted and red fixtures rejected.
//! - [`generate`] — `generate` rewrites the checked-in artifacts; `generate --check` is
//!   `schema-diff` and fails when the checked-in bytes differ from generator output.
//!
//! Nothing here runs at build time: there is no `build.rs`, no network access, and the
//! generated Rust is committed (`next-architecture.md` §5).

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::generated::bff_policy::BffPolicy;
use crate::generated::bridge_abi_version::BridgeAbiVersion;
use crate::generated::shell_contract::{
    BridgeTicket, ClientCacheSnapshot, FormToken, RenderContext, SseEnvelope, UpstreamContext,
};

/// Contract artifacts, relative to the repository root.
pub const CONTRACTS_DIR: &str = "artifacts/contracts";

/// Hand-authored bridge ABI envelope schema (source for the generated Rust DTO).
pub const BRIDGE_ABI_VERSION_SCHEMA: &str =
    "artifacts/contracts/bridge/bridge_abi_version.schema.json";
/// Valid `bridge_abi_version` envelope.
pub const BRIDGE_ABI_VERSION_GREEN_FIXTURE: &str =
    "artifacts/contracts/bridge/fixtures/bridge_abi_version.green.json";
/// Invalid `bridge_abi_version` envelope (version below minimum, blank `ui_build_id`).
pub const BRIDGE_ABI_VERSION_RED_FIXTURE: &str =
    "artifacts/contracts/bridge/fixtures/bridge_abi_version.red.json";
/// Generated `FscpContractsManifest` schema.
pub const FSCP_CONTRACTS_SCHEMA: &str = "artifacts/contracts/fscp-contracts.schema.json";

/// Hand-authored shell control-plane schema (`$defs` only).
pub const SHELL_SCHEMA: &str = "artifacts/contracts/shell/shell.schema.json";
/// Hand-authored BFF behavior/policy schema.
pub const BFF_SCHEMA: &str = "artifacts/contracts/bff/bff.schema.json";

/// Valid `UpstreamContext`.
pub const SHELL_UPSTREAM_CONTEXT_GREEN: &str =
    "artifacts/contracts/shell/fixtures/upstream_context.green.json";
/// Valid `RenderContext` carrying a `form_token`.
pub const SHELL_RENDER_CONTEXT_GREEN: &str =
    "artifacts/contracts/shell/fixtures/render_context.green.json";
/// Valid standalone `FormToken`.
pub const SHELL_FORM_TOKEN_GREEN: &str = "artifacts/contracts/shell/fixtures/form_token.green.json";
/// Valid `BridgeTicket`.
pub const SHELL_BRIDGE_TICKET_GREEN: &str =
    "artifacts/contracts/shell/fixtures/bridge_ticket.green.json";
/// Valid `SseEnvelope`.
pub const SHELL_SSE_ENVELOPE_GREEN: &str =
    "artifacts/contracts/shell/fixtures/sse_envelope.green.json";
/// Valid `ClientCacheSnapshot` (`snapshot_version` 1).
pub const SHELL_CACHE_SNAPSHOT_GREEN: &str =
    "artifacts/contracts/shell/fixtures/client_cache_snapshot.v1.green.json";
/// Snapshot with an unknown `snapshot_version`; must be rejected.
pub const SHELL_CACHE_SNAPSHOT_UNKNOWN_VERSION: &str =
    "artifacts/contracts/shell/fixtures/client_cache_snapshot.v2.unknown.json";
/// Valid `BffPolicy`.
pub const BFF_POLICY_GREEN: &str = "artifacts/contracts/bff/fixtures/bff_policy.green.json";
/// `BffPolicy` with an upstream write mode; must be rejected.
pub const BFF_POLICY_RED: &str = "artifacts/contracts/bff/fixtures/bff_policy.red.json";

/// Checked-in `typify` output for the bridge ABI envelope.
const BRIDGE_ABI_VERSION_RUST: &str =
    "backend/crates/flora-contracts-schema/generated/bridge_abi_version.rs";
/// Checked-in `typify` output for the FSCP contract manifest.
const FSCP_CONTRACTS_MANIFEST_RUST: &str =
    "backend/crates/flora-contracts-schema/generated/fscp_contracts_manifest.rs";
/// Checked-in `typify` output for the shell `$defs`; consumed by `apps/_shared/server` in P4-2a.
const SHELL_CONTRACT_RUST: &str = "apps/_shared/server/schema/shell_contract.rs";
/// Checked-in `typify` output for `BffPolicy`.
const BFF_POLICY_RUST: &str = "apps/_shared/server/schema/bff_policy.rs";
/// Generated module file that exposes the shared-shell schema modules.
const SHARED_SERVER_SCHEMA_MOD: &str = "apps/_shared/server/schema/mod.rs";

/// The `$defs` the shell contract must publish (`implementation-plan.md` §4 P1-6).
const SHELL_DEFS: [&str; 7] = [
    "BridgeTicket",
    "CacheEntry",
    "ClientCacheSnapshot",
    "FormToken",
    "RenderContext",
    "SseEnvelope",
    "UpstreamContext",
];
/// `$defs` that are provisional until their superseding item; the value is that item.
const SHELL_PROVISIONAL_DEFS: [(&str, &str); 3] = [
    ("FormToken", "P4-2a"),
    ("RenderContext", "P4-2a"),
    ("SseEnvelope", "P4-4"),
];
/// `ClientCacheSnapshot` field allowlist (`next-architecture.md` §8.3), sorted.
const SHELL_CACHE_SNAPSHOT_FIELDS: [&str; 5] = [
    "entries",
    "generated_at",
    "route",
    "snapshot_version",
    "ttl_seconds",
];
/// `CacheEntry` field allowlist (`next-architecture.md` §8.3), sorted.
const SHELL_CACHE_ENTRY_FIELDS: [&str; 5] = ["count", "display_name", "id", "kind", "updated_at"];
/// `BffPolicy` field set (`next-architecture.md` §9.2, INV-24), sorted.
const BFF_POLICY_FIELDS: [&str; 6] = [
    "auth_edge",
    "bff_version",
    "mutation_owner",
    "session_csrf_owner",
    "upstream_cache",
    "upstream_mode",
];
/// Single-valued `BffPolicy` fields and the only value they may hold.
const BFF_POLICY_CONSTANTS: [(&str, &str); 4] = [
    ("mutation_owner", "shell"),
    ("session_csrf_owner", "shell"),
    ("upstream_cache", "private,no-store"),
    ("upstream_mode", "read-only"),
];

/// The only dialect the contract artifacts are written in.
const DRAFT_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";

/// Instance types of JSON Schema 2020-12 §4.2.1.
const INSTANCE_TYPES: [&str; 7] = [
    "null", "boolean", "object", "array", "number", "string", "integer",
];

/// One file owned by the generator.
pub struct GeneratedFile {
    /// Path relative to the repository root.
    pub path: &'static str,
    /// Exact contents written to `path`.
    pub contents: String,
}

/// Repository root, derived from this crate's location (`backend/crates/<crate>`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Read a repository-relative JSON document.
pub fn read_json(relative_path: &str) -> Result<Value> {
    let text = fs::read_to_string(repo_root().join(relative_path))
        .with_context(|| format!("{relative_path}: cannot be read"))?;
    serde_json::from_str(&text).with_context(|| format!("{relative_path}: not valid JSON"))
}

/// Parse and validate a `bridge_abi_version` envelope.
///
/// The generated type enforces the schema: both fields are required, unknown fields are
/// rejected, `bridge_abi_version` cannot be `0` (`NonZeroU32`) and `ui_build_id` cannot be
/// empty (newtype carrying `minLength`). The check here covers what a generated `serde` impl
/// cannot state on its own: the envelope round-trips without losing a field.
pub fn bridge_abi_version(value: &Value) -> Result<BridgeAbiVersion> {
    let envelope: BridgeAbiVersion = serde_json::from_value(value.clone())
        .context("bridge_abi_version: envelope rejected by the generated type")?;
    let round_trip = serde_json::to_value(&envelope)
        .context("bridge_abi_version: envelope is not serializable")?;
    if round_trip != *value {
        bail!("bridge_abi_version: envelope does not round-trip through the generated type");
    }
    Ok(envelope)
}

/// `contract-schema` job.
pub fn check() -> Result<()> {
    let root = repo_root();
    let mut schema_files = Vec::new();
    collect_schemas(&root.join(CONTRACTS_DIR), &mut schema_files)?;
    let mut bridge_schema = None;
    let mut shell_schema = None;
    let mut bff_schema = None;

    let checked_in = [
        BRIDGE_ABI_VERSION_SCHEMA,
        FSCP_CONTRACTS_SCHEMA,
        SHELL_SCHEMA,
        BFF_SCHEMA,
    ];
    let relative = schema_files
        .iter()
        .map(|path| {
            path.strip_prefix(&root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect::<Vec<_>>();
    for expected in checked_in {
        if !relative.iter().any(|found| found == expected) {
            bail!("{expected}: contract artifact is missing");
        }
    }
    for (path, name) in schema_files.iter().zip(&relative) {
        let text = fs::read_to_string(path).with_context(|| format!("{name}: cannot be read"))?;
        let schema: Value =
            serde_json::from_str(&text).with_context(|| format!("{name}: not valid JSON"))?;
        validate_schema_document(name, &schema)?;
        if name == BRIDGE_ABI_VERSION_SCHEMA {
            bridge_schema = Some(schema);
        } else if name == SHELL_SCHEMA {
            shell_schema = Some(schema);
        } else if name == BFF_SCHEMA {
            bff_schema = Some(schema);
        }
    }
    let bridge_schema =
        bridge_schema.with_context(|| format!("{BRIDGE_ABI_VERSION_SCHEMA}: not validated"))?;
    assert_bridge_envelope_invariants(&bridge_schema)?;
    let shell_schema = shell_schema.with_context(|| format!("{SHELL_SCHEMA}: not validated"))?;
    assert_shell_contract(&shell_schema)?;
    let bff_schema = bff_schema.with_context(|| format!("{BFF_SCHEMA}: not validated"))?;
    assert_bff_policy(&bff_schema)?;
    println!(
        "contract-schema: {} schema document(s) are well-formed 2020-12",
        schema_files.len()
    );

    let green = read_json(BRIDGE_ABI_VERSION_GREEN_FIXTURE)?;
    bridge_abi_version(&green).with_context(|| {
        format!("{BRIDGE_ABI_VERSION_GREEN_FIXTURE}: green fixture must be accepted")
    })?;
    if field_names(&green)? != required_fields(&bridge_schema)? {
        bail!(
            "{BRIDGE_ABI_VERSION_GREEN_FIXTURE}: envelope fields do not match the schema's required fields"
        );
    }

    let red = read_json(BRIDGE_ABI_VERSION_RED_FIXTURE)?;
    if bridge_abi_version(&red).is_ok() {
        bail!(
            "{BRIDGE_ABI_VERSION_RED_FIXTURE}: red fixture was accepted — a below-minimum version or a blank ui_build_id must be rejected"
        );
    }
    println!("contract-schema: bridge_abi_version green fixture accepted, red fixture rejected");

    check_shell_fixtures()?;
    check_bff_fixtures()?;
    Ok(())
}

/// The ABI invariants the generated DTO relies on must stay declared by the schema itself:
/// dropping one of them here would leave the codegen enforcing a contract nobody published.
fn assert_bridge_envelope_invariants(schema: &Value) -> Result<()> {
    let object = schema
        .as_object()
        .with_context(|| format!("{BRIDGE_ABI_VERSION_SCHEMA}: root must be an object"))?;
    if object.get("additionalProperties") != Some(&Value::Bool(false)) {
        bail!("{BRIDGE_ABI_VERSION_SCHEMA}: additionalProperties must be false");
    }
    let properties = object
        .get("properties")
        .and_then(Value::as_object)
        .with_context(|| format!("{BRIDGE_ABI_VERSION_SCHEMA}: properties must be an object"))?;
    let version = properties.get("bridge_abi_version").with_context(|| {
        format!("{BRIDGE_ABI_VERSION_SCHEMA}: bridge_abi_version is not declared")
    })?;
    if version.get("format").and_then(Value::as_str) != Some("uint32") {
        bail!("{BRIDGE_ABI_VERSION_SCHEMA}: bridge_abi_version must declare format uint32");
    }
    if version.get("minimum").and_then(Value::as_u64) != Some(1) {
        bail!("{BRIDGE_ABI_VERSION_SCHEMA}: bridge_abi_version must declare minimum 1");
    }
    let ui_build_id = properties
        .get("ui_build_id")
        .with_context(|| format!("{BRIDGE_ABI_VERSION_SCHEMA}: ui_build_id is not declared"))?;
    if ui_build_id.get("minLength").and_then(Value::as_u64) != Some(1) {
        bail!("{BRIDGE_ABI_VERSION_SCHEMA}: ui_build_id must declare minLength 1");
    }
    Ok(())
}

fn field_names(value: &Value) -> Result<Vec<String>> {
    let mut names = value
        .as_object()
        .context("envelope must be an object")?
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    names.sort();
    Ok(names)
}

fn required_fields(schema: &Value) -> Result<Vec<String>> {
    let mut names = schema
        .get("required")
        .and_then(Value::as_array)
        .context("schema must declare required fields")?
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_owned)
                .context("required entries must be strings")
        })
        .collect::<Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

/// One `$defs` entry of a contract schema.
fn schema_def<'a>(
    source: &str,
    defs: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<&'a Value> {
    defs.get(name)
        .with_context(|| format!("{source}: $defs.{name} is missing"))
}

fn sorted_object_keys(object: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut names = object.keys().cloned().collect::<Vec<_>>();
    names.sort();
    names
}

fn defs_of<'a>(source: &str, schema: &'a Value) -> Result<&'a serde_json::Map<String, Value>> {
    schema
        .get("$defs")
        .and_then(Value::as_object)
        .with_context(|| format!("{source}: $defs must be an object"))
}

/// The shell contract publishes the exact `$defs` inventory, keeps provisional parts marked
/// and owns a closed snapshot field allowlist (`implementation-plan.md` §4 P1-6).
fn assert_shell_contract(schema: &Value) -> Result<()> {
    if schema.get("x-shell-version").and_then(Value::as_u64) != Some(1) {
        bail!("{SHELL_SCHEMA}: x-shell-version must be 1");
    }
    let defs = defs_of(SHELL_SCHEMA, schema)?;
    for name in SHELL_DEFS {
        let definition = schema_def(SHELL_SCHEMA, defs, name)?;
        if definition.get("additionalProperties") != Some(&Value::Bool(false)) {
            bail!("{SHELL_SCHEMA}: $defs.{name} must be closed (additionalProperties: false)");
        }
    }
    for (name, superseded_by) in SHELL_PROVISIONAL_DEFS {
        let definition = schema_def(SHELL_SCHEMA, defs, name)?;
        let marker = definition.get("x-provisional").with_context(|| {
            format!("{SHELL_SCHEMA}: $defs.{name} must carry x-provisional until {superseded_by}")
        })?;
        if marker.get("superseded-by").and_then(Value::as_str) != Some(superseded_by) {
            bail!(
                "{SHELL_SCHEMA}: $defs.{name} x-provisional.superseded-by must be {superseded_by}"
            );
        }
    }
    for name in SHELL_DEFS {
        let definition = schema_def(SHELL_SCHEMA, defs, name)?;
        let is_provisional = SHELL_PROVISIONAL_DEFS
            .iter()
            .any(|(provisional, _)| *provisional == name);
        if !is_provisional && definition.get("x-provisional").is_some() {
            bail!("{SHELL_SCHEMA}: $defs.{name} is final for P1-6 and must not be provisional");
        }
    }
    assert_closed_properties(
        SHELL_SCHEMA,
        defs,
        "ClientCacheSnapshot",
        &SHELL_CACHE_SNAPSHOT_FIELDS,
    )?;
    assert_closed_properties(SHELL_SCHEMA, defs, "CacheEntry", &SHELL_CACHE_ENTRY_FIELDS)?;
    if defs.len() != SHELL_DEFS.len() {
        bail!(
            "{SHELL_SCHEMA}: $defs publishes {} entries, expected {} — shell-contract is a closed inventory",
            defs.len(),
            SHELL_DEFS.len()
        );
    }
    Ok(())
}

fn assert_closed_properties(
    source: &str,
    defs: &serde_json::Map<String, Value>,
    name: &str,
    allowlist: &[&str],
) -> Result<()> {
    let definition = schema_def(source, defs, name)?;
    let properties = definition
        .get("properties")
        .and_then(Value::as_object)
        .with_context(|| format!("{source}: $defs.{name}.properties must be an object"))?;
    let declared = sorted_object_keys(properties);
    let expected = allowlist
        .iter()
        .map(|field| (*field).to_owned())
        .collect::<Vec<_>>();
    if declared != expected {
        bail!(
            "{source}: $defs.{name} allowlist drifted: expected {expected:?}, found {declared:?}"
        );
    }
    Ok(())
}

/// `BffPolicy` is policy only: a closed field set, no upstream writes, one auth edge.
fn assert_bff_policy(schema: &Value) -> Result<()> {
    if schema.get("x-bff-version").and_then(Value::as_u64) != Some(1) {
        bail!("{BFF_SCHEMA}: x-bff-version must be 1");
    }
    let defs = defs_of(BFF_SCHEMA, schema)?;
    let policy = schema_def(BFF_SCHEMA, defs, "BffPolicy")?;
    if policy.get("additionalProperties") != Some(&Value::Bool(false)) {
        bail!("{BFF_SCHEMA}: $defs.BffPolicy must be closed (additionalProperties: false)");
    }
    assert_closed_properties(BFF_SCHEMA, defs, "BffPolicy", &BFF_POLICY_FIELDS)?;
    let required = required_fields(policy).with_context(|| format!("{BFF_SCHEMA}: BffPolicy"))?;
    let expected = BFF_POLICY_FIELDS.map(str::to_owned).to_vec();
    if required != expected {
        bail!("{BFF_SCHEMA}: BffPolicy required fields must be {expected:?}, found {required:?}");
    }
    let properties = policy
        .get("properties")
        .and_then(Value::as_object)
        .with_context(|| format!("{BFF_SCHEMA}: $defs.BffPolicy.properties must be an object"))?;
    let auth_edge = properties
        .get("auth_edge")
        .with_context(|| format!("{BFF_SCHEMA}: auth_edge is not declared"))?;
    let edges = auth_edge
        .get("enum")
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    if edges != ["nextjs", "rust-shell"] {
        bail!("{BFF_SCHEMA}: auth_edge must enumerate nextjs and rust-shell");
    }
    for (field, value) in BFF_POLICY_CONSTANTS {
        let property = properties
            .get(field)
            .with_context(|| format!("{BFF_SCHEMA}: {field} is not declared"))?;
        if property.get("const").and_then(Value::as_str) != Some(value) {
            bail!("{BFF_SCHEMA}: {field} must be const {value}");
        }
    }
    Ok(())
}

/// Deserialize a fixture through the generated type and require a lossless round-trip.
fn accept_fixture<T>(fixture: &str) -> Result<()>
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let value = read_json(fixture)?;
    let typed: T = serde_json::from_value(value.clone()).with_context(|| {
        format!("{fixture}: green fixture must be accepted by the generated type")
    })?;
    let round_trip = serde_json::to_value(&typed)
        .with_context(|| format!("{fixture}: fixture is not serializable"))?;
    if round_trip != value {
        bail!("{fixture}: fixture does not round-trip through the generated type");
    }
    Ok(())
}

/// A red fixture must fail to deserialize into the generated type.
fn reject_fixture<T>(fixture: &str, why: &str) -> Result<()>
where
    T: serde::de::DeserializeOwned,
{
    let value = read_json(fixture)?;
    if serde_json::from_value::<T>(value).is_ok() {
        bail!("{fixture}: red fixture was accepted — {why}");
    }
    Ok(())
}

fn check_shell_fixtures() -> Result<()> {
    accept_fixture::<UpstreamContext>(SHELL_UPSTREAM_CONTEXT_GREEN)?;
    accept_fixture::<RenderContext>(SHELL_RENDER_CONTEXT_GREEN)?;
    accept_fixture::<FormToken>(SHELL_FORM_TOKEN_GREEN)?;
    accept_fixture::<BridgeTicket>(SHELL_BRIDGE_TICKET_GREEN)?;
    accept_fixture::<SseEnvelope>(SHELL_SSE_ENVELOPE_GREEN)?;
    accept_fixture::<ClientCacheSnapshot>(SHELL_CACHE_SNAPSHOT_GREEN)?;
    reject_fixture::<ClientCacheSnapshot>(
        SHELL_CACHE_SNAPSHOT_UNKNOWN_VERSION,
        "an unknown snapshot_version must be discarded, not parsed",
    )?;
    println!("contract-schema: shell green fixtures accepted, snapshot v2 rejected");
    Ok(())
}

fn check_bff_fixtures() -> Result<()> {
    accept_fixture::<BffPolicy>(BFF_POLICY_GREEN)?;
    reject_fixture::<BffPolicy>(
        BFF_POLICY_RED,
        "upstream_mode read-write is not a representable policy",
    )?;
    println!("contract-schema: bff policy green fixture accepted, red fixture rejected");
    Ok(())
}

/// `generate` job; `check_only` is `schema-diff` (`generate --check`).
pub fn generate(check_only: bool) -> Result<()> {
    let root = repo_root();
    let outputs = render_outputs()?;

    if !check_only {
        for file in &outputs {
            let path = root.join(file.path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("{}: cannot create directory", file.path))?;
            }
            fs::write(&path, &file.contents)
                .with_context(|| format!("{}: cannot be written", file.path))?;
            println!("wrote {}", file.path);
        }
        return Ok(());
    }

    let mut drift = Vec::new();
    for file in &outputs {
        let path = root.join(file.path);
        match fs::read_to_string(&path) {
            // Line endings are checkout-local (`core.autocrlf`); content drift is not.
            Ok(actual) if normalize_newlines(&actual) == normalize_newlines(&file.contents) => {}
            Ok(_) => drift.push(format!("{}: differs from generator output", file.path)),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                drift.push(format!("{}: missing", file.path));
            }
            Err(error) => {
                return Err(error).with_context(|| format!("{}: cannot be read", file.path));
            }
        }
    }
    if !drift.is_empty() {
        for entry in &drift {
            eprintln!("drift: {entry}");
        }
        bail!(
            "schema-diff: {} checked-in contract artifact(s) drifted; run `cargo run -p flora-contracts-schema -- generate`",
            drift.len()
        );
    }
    println!(
        "schema-diff: {} checked-in contract artifact(s) match the generator",
        outputs.len()
    );
    Ok(())
}

/// Everything `generate` writes, in a stable order.
pub fn render_outputs() -> Result<Vec<GeneratedFile>> {
    let fscp_schema = fscp_contracts_schema()?;
    validate_schema_document(FSCP_CONTRACTS_SCHEMA, &fscp_schema)?;
    let bridge_schema = read_json(BRIDGE_ABI_VERSION_SCHEMA)?;
    validate_schema_document(BRIDGE_ABI_VERSION_SCHEMA, &bridge_schema)?;
    let shell_schema = read_json(SHELL_SCHEMA)?;
    validate_schema_document(SHELL_SCHEMA, &shell_schema)?;
    assert_shell_contract(&shell_schema)?;
    let bff_schema = read_json(BFF_SCHEMA)?;
    validate_schema_document(BFF_SCHEMA, &bff_schema)?;
    assert_bff_policy(&bff_schema)?;

    Ok(vec![
        GeneratedFile {
            path: FSCP_CONTRACTS_SCHEMA,
            contents: to_pretty_json(&fscp_schema)?,
        },
        GeneratedFile {
            path: BRIDGE_ABI_VERSION_RUST,
            contents: rust_from_schema(BRIDGE_ABI_VERSION_SCHEMA, &bridge_schema)?,
        },
        GeneratedFile {
            path: FSCP_CONTRACTS_MANIFEST_RUST,
            contents: rust_from_schema(FSCP_CONTRACTS_SCHEMA, &fscp_schema)?,
        },
        GeneratedFile {
            path: SHELL_CONTRACT_RUST,
            contents: rust_from_defs(SHELL_SCHEMA, &shell_schema)?,
        },
        GeneratedFile {
            path: BFF_POLICY_RUST,
            contents: rust_from_defs(BFF_SCHEMA, &bff_schema)?,
        },
        GeneratedFile {
            path: SHARED_SERVER_SCHEMA_MOD,
            contents: shared_schema_mod(),
        },
    ])
}

/// Schema of [`fscp_contracts::FscpContractsManifest`], derived from the Rust type.
pub fn fscp_contracts_schema() -> Result<Value> {
    let root =
        draft_2020_12_generator().into_root_schema_for::<fscp_contracts::FscpContractsManifest>();
    serde_json::to_value(&root).context("fscp-contracts.schema.json: schema is not serializable")
}

/// `schemars` 0.8 only ships draft-07/2019-09/OpenAPI presets, and its output shape for the
/// keywords the contract manifests use is valid 2020-12; the dialect is fixed explicitly so
/// `contract-schema` and consumers read one version.
fn draft_2020_12_generator() -> schemars::r#gen::SchemaGenerator {
    schemars::r#gen::SchemaSettings::draft07()
        .with(|settings| settings.meta_schema = Some(DRAFT_2020_12.to_owned()))
        .into_generator()
}

/// Render one schema into a formatted Rust module with `typify`.
fn rust_from_schema(source: &str, schema: &Value) -> Result<String> {
    let mut type_space = typify::TypeSpace::new(&typify::TypeSpaceSettings::default());
    // `add_root_schema` fixes the schema type: typify speaks `schemars` 0.8 `RootSchema`.
    type_space
        .add_root_schema(
            serde_json::from_value(schema.clone())
                .with_context(|| format!("{source}: unsupported schema shape"))?,
        )
        .with_context(|| format!("{source}: typify rejected the schema"))?;

    render_types(type_space, source)
}

/// Render a `$defs`-only schema into a formatted Rust module: every definition becomes a named
/// type, which is what a contract without a root DTO needs.
fn rust_from_defs(source: &str, schema: &Value) -> Result<String> {
    let defs = defs_of(source, schema)?;
    let definitions = defs
        .iter()
        .map(|(name, definition)| {
            let definition = serde_json::from_value::<schemars::schema::Schema>(definition.clone())
                .with_context(|| {
                    format!("{source}: $defs.{name} is not a supported schema shape")
                })?;
            Ok((name.clone(), definition))
        })
        .collect::<Result<Vec<_>>>()?;

    let mut type_space = typify::TypeSpace::new(&typify::TypeSpaceSettings::default());
    type_space
        .add_ref_types(definitions)
        .with_context(|| format!("{source}: typify rejected the schema"))?;

    render_types(type_space, source)
}

fn render_types(type_space: typify::TypeSpace, source: &str) -> Result<String> {
    let tokens = type_space
        .to_stream()
        .with_context(|| format!("{source}: generated types cannot be rendered"))?;
    let file: syn::File = syn::parse2(tokens)
        .with_context(|| format!("{source}: generated types are not valid Rust"))?;

    let mut contents = format!(
        "// @generated by `cargo run -p flora-contracts-schema -- generate` from {source}.\n\
         // Do not edit: `cargo run -p flora-contracts-schema -- generate --check` fails on drift.\n\n"
    );
    contents.push_str(&prettyplease::unparse(&file));
    if !contents.ends_with('\n') {
        contents.push('\n');
    }
    Ok(contents)
}

/// Module file for `apps/_shared/server/schema`: the P4-2a crate declares these modules, while
/// `flora-contracts-schema` includes the two files directly.
fn shared_schema_mod() -> String {
    let allow = "#[allow(\n    dead_code,\n    unused_qualifications,\n    non_camel_case_types,\n    rustdoc::broken_intra_doc_links,\n    clippy::all\n)]";
    format!(
        "// @generated by `cargo run -p flora-contracts-schema -- generate` from {SHELL_SCHEMA} and {BFF_SCHEMA}.\n\
         // Do not edit: `cargo run -p flora-contracts-schema -- generate --check` fails on drift.\n\n\
         //! Generated contract types for the shared shell (consumed by `apps/_shared/server` in P4-2a).\n\
         //!\n\
         //! Sources:\n\
         //! - `{SHELL_SCHEMA}`\n\
         //! - `{BFF_SCHEMA}`\n\
         //!\n\
         //! Hand-written DTOs that mirror these types are forbidden (`next-architecture.md` §5).\n\n\
         {allow}\npub mod bff_policy;\n\n\
         {allow}\npub mod shell_contract;\n"
    )
}

fn to_pretty_json(value: &Value) -> Result<String> {
    let mut contents = serde_json::to_string_pretty(value)
        .context("contract schema is not serializable as JSON")?;
    contents.push('\n');
    Ok(contents)
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn collect_schemas(directory: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut entries = fs::read_dir(directory)
        .with_context(|| format!("{}: cannot be read", directory.display()))?
        .map(|entry| entry.map(|entry| entry.path()).map_err(anyhow::Error::from))
        .collect::<Result<Vec<_>>>()?;
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            collect_schemas(&entry, out)?;
        } else if entry
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".schema.json"))
        {
            out.push(entry);
        }
    }
    Ok(())
}

/// Structural check of a JSON Schema 2020-12 document.
///
/// This is a well-formedness gate, not a validator of instances: it rejects malformed
/// keyword shapes, unknown instance types, `required` entries that no `properties` object
/// declares, and a missing or foreign `$schema` dialect. Unknown keywords are allowed —
/// JSON Schema explicitly permits them.
pub fn validate_schema_document(name: &str, schema: &Value) -> Result<()> {
    let object = schema
        .as_object()
        .with_context(|| format!("{name}: schema root must be a JSON object"))?;
    match object.get("$schema").and_then(Value::as_str) {
        Some(DRAFT_2020_12) => {}
        Some(other) => bail!("{name}: unsupported $schema {other}; expected {DRAFT_2020_12}"),
        None => bail!("{name}: missing $schema; expected {DRAFT_2020_12}"),
    }
    validate_subschema(name, schema)
}

fn validate_subschema(name: &str, schema: &Value) -> Result<()> {
    let object = schema
        .as_object()
        .with_context(|| format!("{name}: subschema must be a JSON object"))?;

    for keyword in ["$id", "title", "description", "format", "pattern"] {
        if let Some(value) = object.get(keyword) {
            require_string(name, keyword, value)?;
        }
    }

    if let Some(instance_type) = object.get("type") {
        validate_instance_type(name, instance_type)?;
    }

    for keyword in ["properties", "$defs"] {
        if let Some(definitions) = object.get(keyword) {
            let definitions = definitions
                .as_object()
                .with_context(|| format!("{name}: {keyword} must be an object"))?;
            for (field, subschema) in definitions {
                validate_subschema(&format!("{name}.{keyword}.{field}"), subschema)?;
            }
        }
    }

    if let Some(required) = object.get("required") {
        let required = required
            .as_array()
            .with_context(|| format!("{name}: required must be an array"))?;
        if required.is_empty() {
            bail!("{name}: required must not be empty");
        }
        let properties = object.get("properties").and_then(Value::as_object);
        for entry in required {
            let entry = entry
                .as_str()
                .with_context(|| format!("{name}: required entries must be strings"))?;
            if let Some(properties) = properties
                && !properties.contains_key(entry)
            {
                bail!("{name}: required field {entry} is not declared in properties");
            }
        }
    }

    if let Some(additional) = object.get("additionalProperties") {
        if additional.is_object() {
            validate_subschema(&format!("{name}.additionalProperties"), additional)?;
        } else if !additional.is_boolean() {
            bail!("{name}: additionalProperties must be a boolean or a schema");
        }
    }

    if let Some(items) = object.get("items") {
        if !items.is_object() {
            bail!("{name}: items must be a single schema object");
        }
        validate_subschema(&format!("{name}.items"), items)?;
    }

    for keyword in ["oneOf", "anyOf", "allOf"] {
        if let Some(branches) = object.get(keyword) {
            let branches = branches
                .as_array()
                .with_context(|| format!("{name}: {keyword} must be an array"))?;
            if branches.is_empty() {
                bail!("{name}: {keyword} must not be empty");
            }
            for (index, branch) in branches.iter().enumerate() {
                validate_subschema(&format!("{name}.{keyword}[{index}]"), branch)?;
            }
        }
    }

    for keyword in ["minimum", "maximum"] {
        if let Some(bound) = object.get(keyword)
            && !bound.is_number()
        {
            bail!("{name}: {keyword} must be a number");
        }
    }
    for keyword in ["minLength", "maxLength"] {
        if let Some(bound) = object.get(keyword)
            && bound.as_u64().is_none()
        {
            bail!("{name}: {keyword} must be a non-negative integer");
        }
    }

    if let Some(values) = object.get("enum")
        && values.as_array().is_none_or(|values| values.is_empty())
    {
        bail!("{name}: enum must be a non-empty array");
    }
    Ok(())
}

fn validate_instance_type(name: &str, instance_type: &Value) -> Result<()> {
    let is_type = |value: &Value| -> bool {
        value
            .as_str()
            .is_some_and(|value| INSTANCE_TYPES.contains(&value))
    };
    let valid = match instance_type {
        Value::Array(types) => !types.is_empty() && types.iter().all(is_type),
        other => is_type(other),
    };
    if !valid {
        bail!("{name}: type must be one of {INSTANCE_TYPES:?}, or a non-empty array of them");
    }
    Ok(())
}

fn require_string(name: &str, keyword: &str, value: &Value) -> Result<()> {
    if value.as_str().is_none() {
        bail!("{name}: {keyword} must be a string");
    }
    Ok(())
}
