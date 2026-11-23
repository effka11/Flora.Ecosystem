//! `contract-schema` gate coverage: schema well-formedness, green/red fixtures against the
//! generated DTOs, and schema ↔ codegen parity.
//!
//! The `bridge_abi_version` and `fscp-contracts` cases use the checked-in `typify` output from
//! `generated/`, so a stale or hand-edited generated file cannot pass these tests.

use flora_contracts_schema::generated::bridge_abi_version::BridgeAbiVersion;
use flora_contracts_schema::generated::fscp_contracts_manifest::FscpContractsManifest as GeneratedManifest;
use flora_contracts_schema::schema;
use serde_json::{Value, json};

const DRAFT_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";

#[test]
fn contract_schema_job_passes() {
    schema::check().expect("contract-schema job must pass");
}

#[test]
fn green_fixture_is_accepted_by_the_generated_type() {
    let green =
        schema::read_json(schema::BRIDGE_ABI_VERSION_GREEN_FIXTURE).expect("green fixture is JSON");
    let envelope: BridgeAbiVersion =
        schema::bridge_abi_version(&green).expect("green fixture is a valid ABI envelope");

    assert_eq!(envelope.bridge_abi_version.get(), 1);
    assert_eq!(envelope.ui_build_id.as_str(), "ui-2026.11.16+build.1");
}

#[test]
fn red_fixture_is_rejected() {
    let red =
        schema::read_json(schema::BRIDGE_ABI_VERSION_RED_FIXTURE).expect("red fixture is JSON");

    assert!(
        schema::bridge_abi_version(&red).is_err(),
        "a below-minimum bridge_abi_version and a blank ui_build_id must be rejected"
    );
}

#[test]
fn envelope_rejects_each_broken_invariant() {
    let cases = [
        ("missing ui_build_id", json!({ "bridge_abi_version": 1 })),
        (
            "unknown field",
            json!({ "bridge_abi_version": 1, "ui_build_id": "ui-1", "extra": true }),
        ),
        (
            "zero version",
            json!({ "bridge_abi_version": 0, "ui_build_id": "ui-1" }),
        ),
        (
            "negative version",
            json!({ "bridge_abi_version": -1, "ui_build_id": "ui-1" }),
        ),
        (
            "blank ui_build_id",
            json!({ "bridge_abi_version": 1, "ui_build_id": "" }),
        ),
        (
            "non-string ui_build_id",
            json!({ "bridge_abi_version": 1, "ui_build_id": 7 }),
        ),
        ("array instead of object", json!([1, "ui-1"])),
    ];

    for (case, value) in cases {
        assert!(
            schema::bridge_abi_version(&value).is_err(),
            "case {case} must be rejected"
        );
    }
}

#[test]
fn fscp_manifest_publishes_the_current_constants() {
    let manifest = fscp_contracts::FscpContractsManifest::current();

    assert_eq!(manifest.schema_version, 1);
    assert_eq!(manifest.wire_prefix, fscp_contracts::WIRE_PREFIX);
    assert_eq!(
        manifest.group_wire_prefix,
        fscp_contracts::GROUP_WIRE_PREFIX
    );
    assert_eq!(
        manifest.organizer_wire_prefix,
        fscp_contracts::ORGANIZER_WIRE_PREFIX
    );
    assert_eq!(
        u64::from(manifest.group_max_members),
        fscp_contracts::GROUP_MAX_MEMBERS as u64
    );
}

#[test]
fn fscp_manifest_round_trips() {
    let manifest = fscp_contracts::FscpContractsManifest::current();
    let value = serde_json::to_value(&manifest).expect("manifest serializes");
    let parsed: fscp_contracts::FscpContractsManifest =
        serde_json::from_value(value).expect("manifest parses back");

    assert_eq!(parsed, manifest);
}

#[test]
fn generated_fscp_type_parses_the_manifest() {
    let manifest = fscp_contracts::FscpContractsManifest::current();
    let value = serde_json::to_value(&manifest).expect("manifest serializes");
    let generated: GeneratedManifest =
        serde_json::from_value(value).expect("generated type parses the manifest");

    assert_eq!(generated.schema_version, manifest.schema_version);
    assert_eq!(generated.wire_prefix, manifest.wire_prefix);
    assert_eq!(generated.group_wire_prefix, manifest.group_wire_prefix);
    assert_eq!(
        generated.organizer_wire_prefix,
        manifest.organizer_wire_prefix
    );
    assert_eq!(generated.group_max_members, manifest.group_max_members);
}

#[test]
fn generated_fscp_type_rejects_unknown_fields() {
    let value = json!({
        "schema_version": 1,
        "wire_prefix": "fscp1:",
        "group_wire_prefix": "fscpg1:",
        "organizer_wire_prefix": "fscporg1:",
        "group_max_members": 128,
        "extra": 1,
    });

    assert!(serde_json::from_value::<GeneratedManifest>(value).is_err());
}

#[test]
fn fscp_schema_matches_the_manifest() {
    let schema_document = schema::read_json(schema::FSCP_CONTRACTS_SCHEMA).expect("schema is JSON");
    assert_eq!(schema_document["$schema"], json!(DRAFT_2020_12));
    assert_eq!(schema_document["additionalProperties"], json!(false));

    let required = sorted_strings(&schema_document["required"], "required");
    let manifest = serde_json::to_value(fscp_contracts::FscpContractsManifest::current())
        .expect("manifest serializes");
    let fields = sorted_strings(
        &Value::Array(
            manifest
                .as_object()
                .expect("manifest is an object")
                .keys()
                .cloned()
                .map(Value::String)
                .collect(),
        ),
        "manifest fields",
    );

    assert_eq!(required, fields);
    for field in &fields {
        assert!(
            schema_document["properties"].get(field).is_some(),
            "schema is missing the property {field}"
        );
    }
}

#[test]
fn schema_gate_rejects_malformed_documents() {
    let cases = [
        ("missing $schema", json!({ "type": "object" })),
        (
            "foreign dialect",
            json!({ "$schema": "http://json-schema.org/draft-07/schema#", "type": "object" }),
        ),
        (
            "unknown instance type",
            json!({ "$schema": DRAFT_2020_12, "type": "unicorn" }),
        ),
        (
            "required field not in properties",
            json!({
                "$schema": DRAFT_2020_12,
                "type": "object",
                "properties": { "a": { "type": "string" } },
                "required": ["b"],
            }),
        ),
        (
            "additionalProperties is neither boolean nor schema",
            json!({ "$schema": DRAFT_2020_12, "type": "object", "additionalProperties": "no" }),
        ),
        (
            "negative minLength",
            json!({ "$schema": DRAFT_2020_12, "type": "string", "minLength": -1 }),
        ),
        (
            "properties is not an object",
            json!({ "$schema": DRAFT_2020_12, "type": "object", "properties": [] }),
        ),
        (
            "non-numeric minimum",
            json!({ "$schema": DRAFT_2020_12, "type": "integer", "minimum": "1" }),
        ),
    ];

    for (case, value) in cases {
        assert!(
            schema::validate_schema_document(case, &value).is_err(),
            "case {case} must be rejected"
        );
    }
}

fn sorted_strings(value: &Value, what: &str) -> Vec<String> {
    let mut entries = value
        .as_array()
        .unwrap_or_else(|| panic!("{what} must be an array"))
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| panic!("{what} entries must be strings"))
                .to_owned()
        })
        .collect::<Vec<_>>();
    entries.sort();
    entries
}
