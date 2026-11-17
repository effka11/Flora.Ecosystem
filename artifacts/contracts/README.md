# `artifacts/contracts` — contract SoT + checked-in codegen

Canonical SoT paths for contracts (`next-architecture.md` §5; layout and job semantics in
[`documents/plan/w0b-scaffold-plan.md`](../../documents/plan/w0b-scaffold-plan.md) §1).

```
artifacts/contracts/
  shell/     # shell-contract SoT: wire + SSE envelope + UpstreamContext   (owner P1-6)
  bff/       # bff-contract SoT: behavior/policy                           (owner P1-6)
  bridge/    # bridge schema SoT                                           (owner P1-1, consumer P7-1a)
  fscp-contracts.schema.json   # generated from fscp-contracts (FscpContractsManifest)
```

## Provenance

| Path | Provenance | Producer |
| --- | --- | --- |
| `bridge/*.schema.json` | hand-authored schema SoT | P1-1 |
| `shell/shell.schema.json` | hand-authored schema SoT (`$defs` only) | P1-6 |
| `bff/bff.schema.json` | hand-authored schema SoT (`$defs` only) | P1-6 |
| `fscp-contracts.schema.json` | **generated** from `fscp_contracts::FscpContractsManifest` | `flora-contracts-schema` |
| `{shell,bff,bridge}/fixtures/*.json` | hand-authored fixtures | P1-1, P1-6 |

Generated files are never edited by hand: the generator owns them and `generate --check`
fails on drift.

Generated Rust:

| Path | Source |
| --- | --- |
| `backend/crates/flora-contracts-schema/generated/*.rs` | `bridge_abi_version`, `fscp-contracts` |
| [`apps/_shared/server/schema`](../../apps/_shared/server/schema/README.md) | `shell-contract`, `bff-contract` |

## Jobs

- **`contract-schema`** — `cargo run -p flora-contracts-schema -- check`: every
  `artifacts/contracts/**/*.schema.json` is a well-formed JSON Schema 2020-12 document; the
  `bridge_abi_version` green fixture is accepted and the red fixture is rejected; the shell
  contract publishes its `$defs` inventory, provisional markers and closed snapshot allowlist;
  the bff policy stays closed and read-only; every shell/bff green fixture round-trips through
  the generated Rust and the red fixtures (`client_cache_snapshot.v2.unknown.json`,
  `bff_policy.red.json`) are rejected.
- **`schema-diff`** — `cargo run -p flora-contracts-schema -- generate --check`: re-renders
  everything and compares it with the checked-in artifacts; a non-empty diff is red.

Both are implemented here and wired into CI in P1-10 (`w0b-scaffold-plan.md` §1.4, §3).

## Regenerating

```sh
cargo run -p flora-contracts-schema -- generate          # rewrite artifacts + generated Rust
cargo run -p flora-contracts-schema -- generate --check  # verify no drift (schema-diff)
```

The generated Rust DTOs live outside the producer crate's `src/`
(`backend/crates/flora-contracts-schema/generated/`, `apps/_shared/server/schema/`), so
`cargo fmt --all` never reformats them.

## Fixtures

`{shell,bff,bridge}/fixtures/` holds round-trip fixtures (`w0b-scaffold-plan.md` §1.3):
**green** are accepted reference documents, **red** prove that drift is caught.
