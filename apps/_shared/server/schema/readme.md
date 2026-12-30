# schema — generated shell/bff contract types

**Generated code. Do not edit.** Every file here is written byte-for-byte by
`flora-contracts-schema` and `cargo run -p flora-contracts-schema -- generate --check` fails on
drift (`documents/plan/w0b_scaffold_plan.md` §1.2).

## Files

| File | Source (SoT) | Contents |
| --- | --- | --- |
| `shell_contract.rs` | [`artifacts/contracts/shell/shell.schema.json`](../../../../artifacts/contracts/shell/shell.schema.json) | `UpstreamContext`, `RenderContext`, `FormToken`, `BridgeTicket`, `SseEnvelope`, `ClientCacheSnapshot`, `CacheEntry` |
| `bff_policy.rs` | [`artifacts/contracts/bff/bff.schema.json`](../../../../artifacts/contracts/bff/bff.schema.json) | `BffPolicy` |
| `mod.rs` | both | declares the two modules with the `allow` set generated code needs |

Rust is produced from the schemas by `typify`; the schemas stay hand-authored. There is no
hand-written mirror of these types anywhere, and there must not be one
(`next_architecture.md` §5).

## Regenerating

```sh
cargo run -p flora-contracts-schema -- generate          # rewrite artifacts + generated Rust
cargo run -p flora-contracts-schema -- generate --check  # schema-diff: fail on any drift
```

The files live outside a crate's `src/`, so `cargo fmt --all` does not reformat them; the
generator is the only writer. `flora-contracts-schema` includes them with `include!` so the
`contract-schema` job and its tests execute the exact checked-in bytes.

## Notes for P4-2a

- This directory is a **placeholder for the schema module**, not the shell crate. `P4-2a` creates
  `apps/_shared/server` as a crate and wires `pub mod schema;` here; until then nothing else
  compiles these files (only `flora-contracts-schema` and its tests do).
- `pattern`-constrained fields (`BridgeTicket.ticket`) make `typify` emit a `regress` regex, so a
  crate compiling this output needs the `regress` dependency.
- `form_token`/`RenderContext` are provisional: `P4-2a` supersedes them after P0-D10/P0-D11, and
  `contract-schema` fails if the provisional markers disappear before that.
- `SseEnvelope` is final since `P4-4`: the provisional marker is gone, the frame shape is unchanged, and the replay-window/cursor/resync semantics live in `flora-shell::sse` (256 events / 256 KB per user).
