# `artifacts/contracts/bridge` — bridge schema SoT

Bridge schema between the Mobile UI host and `flora-client-ffi`.

## Contents

| File | Provenance | Notes |
| --- | --- | --- |
| `bridge_abi_version.schema.json` | hand-authored (JSON Schema 2020-12) | ABI **envelope only** |
| `fixtures/bridge_abi_version.green.json` | hand-authored | valid envelope |
| `fixtures/bridge_abi_version.red.json` | hand-authored | invalid envelope |

## Scope in W0b

`bridge_abi_version` is an envelope marker: the ABI version plus the `ui_build_id` of the
shell that opened the bridge. Command/event DTOs are **not** part of this artifact, and the
`flora-client-bridge-contracts` crate that consumes them is P7-1a
(`documents/plan/w0b-scaffold-plan.md` §1.5).

Field contract: `bridge_abi_version` (integer, `uint32`, `minimum: 1`) and `ui_build_id`
(string, `minLength: 1`) are both required; `additionalProperties: false`.

## Fixtures

- **green** — `{"bridge_abi_version": 1, "ui_build_id": "ui-2026.11.16+build.1"}` must be
  accepted by the generated Rust type and by the ABI invariants.
- **red** — `{"bridge_abi_version": 0, "ui_build_id": ""}` must be rejected: the version is
  below the schema minimum and `ui_build_id` violates `minLength`.

`cargo run -p flora-contracts-schema -- check` enforces both; the test suite additionally
covers the missing-required-field, unknown-field and zero-version cases.

## Codegen

`backend/crates/flora-contracts-schema/generated/bridge_abi_version.rs` is produced from
this schema with `typify` and checked in. Regenerate:

```sh
cargo run -p flora-contracts-schema -- generate
cargo run -p flora-contracts-schema -- generate --check
```
