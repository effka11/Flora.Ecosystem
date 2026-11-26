# `artifacts/contracts/bridge` — bridge schema SoT

Bridge schema between the Mobile UI host and `flora-client-ffi` (`ADR-22`,
`next_architecture.md` §8.1, [`ffi_abi.md`](../../../documents/security/ffi_abi.md)).

## Contents

| File | Provenance | Notes |
| --- | --- | --- |
| `bridge_abi_version.schema.json` | hand-authored (JSON Schema 2020-12) | ABI **envelope only** (W0b) |
| `bridge.schema.json` | hand-authored | command/event DTOs, `$defs` only (P7-1a) |
| `fixtures/bridge_abi_version.green.json` | hand-authored | valid envelope |
| `fixtures/bridge_abi_version.red.json` | hand-authored | invalid envelope |
| `fixtures/bridge_handshake.*.json` | hand-authored | green handshake; red: blank build id, zero version, unknown field |
| `fixtures/session_state.*.json` | hand-authored | green authenticated state; red: missing field, unknown status |
| `fixtures/state_snapshot.*.json` | hand-authored | green snapshot; red: missing generation |
| `fixtures/state_snapshot_request.*.json` | hand-authored | green request; red: empty list, unknown kind |
| `fixtures/command_result.*.json` | hand-authored | green result; red: unknown status, negative request id |
| `fixtures/drop_counters.*.json` | hand-authored | green counters; red: negative counter |

## Scope

- `bridge_abi_version` (W0b) is the handshake envelope: `bridge_abi_version` (uint32, `minimum: 1`)
  and `ui_build_id` (string, `minLength: 1`, `maxLength: 128`), both required, closed.
- `bridge.schema.json` (P7-1a) declares `$defs` only: no route, no transport. The `#[repr(C)]`
  frame header, the numeric event/command kinds and the delivery policy are ABI of
  `flora-client-ffi` (`include/flora_client_ffi.h`), not domain contracts.
- `BridgeHandshake` is field-for-field the published envelope (snake_case, frozen by the W0b
  fixtures); every other definition is camelCase and closed, with explicit nulls for absent
  values.
- `SessionStateDto` is token-free: `expiresAtMs`, `requiresProfileCompletion` and
  `twoFactorEnabled` are non-null only for `authenticated`; `challengeError` is non-null only for
  `twoFactorPending`.
- `StateSnapshotRequest.kinds` names at least one `BridgeStateKind`, no duplicates; the FFI
  ignores kinds it does not know.
- `StateSnapshotDto.generation` is the critical-state generation; a gap tells the UI to resync.
  `requestId` is null for producer-initiated snapshots.
- Counters (`DropCountersDto`, `StateSnapshotRequest`/`StateSnapshotDto` numbers) are `uint64`
  inside the JS safe-integer range.

## Codegen

```sh
cargo run -p flora-contracts-schema -- generate
cargo run -p flora-contracts-schema -- generate --check
```

Rust: `products/flora_client/crates/flora_client_bridge_contracts/src/generated/bridge.rs`
(checked in). `cargo run -p flora-contracts-schema -- check` validates the schema, the closed
inventory and every green/red fixture against both the schema and the generated types.
