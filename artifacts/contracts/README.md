# `artifacts/contracts` — contract SoT + checked-in codegen

Canonical SoT paths for contracts (`next-architecture.md` §5; layout and job semantics in
[`documents/plan/w0b-scaffold-plan.md`](../../documents/plan/w0b-scaffold-plan.md) §1).

```
artifacts/contracts/
  shell/     # shell-contract SoT: wire + SSE envelope + UpstreamContext   (owner P1-6)
  bff/       # bff-contract SoT: behavior/policy                           (owner P1-6)
  bridge/    # bridge schema SoT                                           (owner P1-1, consumer P7-1a)
  auth/      # auth wire DTO SoT: login/refresh/2FA                        (owner P2-S1a, codegen P2-S1c)
  messaging/ # FSCP epoch check + chat data-plane wire DTO SoT             (owner P2-S1a/P6-2f, codegen P2-S1c/P6-2f)
  media-signing/  # media sign DTO SoT: single + batch sign request/response (owner P2-S1a, codegen P2-S1c)
  feed/      # feed wire DTO SoT: /feed page + card                                (owner P2-S2)
  notifications/ # notification inbox DTO SoT: list + unread + shell page        (owner P6-2m)
  fscp-contracts.schema.json   # generated from fscp-contracts (FscpContractsManifest)
```

## Provenance

| Path | Provenance | Producer |
| --- | --- | --- |
| `bridge/*.schema.json` | hand-authored schema SoT | P1-1 |
| `shell/shell.schema.json` | hand-authored schema SoT (`$defs` only) | P1-6 |
| `bff/bff.schema.json` | hand-authored schema SoT (`$defs` only) | P1-6 |
| `auth/auth.schema.json` | hand-authored schema SoT (`$defs` only) | P2-S1a |
| `messaging/epoch_check.schema.json` | hand-authored schema SoT (`$defs` only) | P2-S1a |
| `messaging/chat.schema.json` | hand-authored schema SoT (`$defs` only) | P6-2f |
| `media-signing/media_signing.schema.json` | hand-authored schema SoT (`$defs` only) | P2-S1a |
| `feed/feed.schema.json` | hand-authored schema SoT (`$defs` only) | P2-S2 |
| `notifications/notifications.schema.json` | hand-authored schema SoT (`$defs` only) | P6-2m |
| `fscp-contracts.schema.json` | **generated** from `fscp_contracts::FscpContractsManifest` | `flora-contracts-schema` |
| `{shell,bff,bridge,auth,messaging,media-signing,feed,notifications}/fixtures/*.json` | hand-authored fixtures | P1-1, P1-6, P2-S1a, P2-S1c, P2-S2, P6-2m |

Generated files are never edited by hand: the generator owns them and `generate --check`
fails on drift.

Generated Rust:

| Path | Source |
| --- | --- |
| `backend/crates/flora-contracts-schema/generated/*.rs` | `bridge_abi_version`, `fscp-contracts`, `auth` |
| [`apps/_shared/server/schema`](../../apps/_shared/server/schema/README.md) | `shell-contract`, `bff-contract` |
| [`products/flora-client/crates/flora-client-api-contracts/src/generated`](../../products/flora-client/crates/flora-client-api-contracts/src/generated/epoch_check.rs) | `epoch-check` (generated client copy; owner `flora-messaging-contracts`) |
| [`products/flora-client/crates/flora-client-api-contracts/src/generated/feed.rs`](../../products/flora-client/crates/flora-client-api-contracts/src/generated/feed.rs) | `feed` (generated client copy; owner `flora-content`) |
| [`products/flora-client/crates/flora-client-api-contracts/src/generated/messaging_chat.rs`](../../products/flora-client/crates/flora-client-api-contracts/src/generated/messaging_chat.rs) | `messaging/chat` (generated client copy; owner `flora-messaging-contracts`, consumer messaging-origin wasm entry) |
| [`products/flora-client/crates/flora-client-api-contracts/src/generated/notifications.rs`](../../products/flora-client/crates/flora-client-api-contracts/src/generated/notifications.rs) | `notifications` (generated client copy; owner `flora-notifications-contracts`, consumer Rust shell) |

Generated TypeScript (consumed by `@flora/client-core`):

| Path | Source |
| --- | --- |
| [`packages/flora-client-core/src/contracts/generated/auth.ts`](../../packages/flora-client-core/src/contracts/generated/auth.ts) | `auth/auth.schema.json` |
| [`packages/flora-client-core/src/contracts/generated/epoch_check.ts`](../../packages/flora-client-core/src/contracts/generated/epoch_check.ts) | `messaging/epoch_check.schema.json` |
| [`packages/flora-client-core/src/contracts/generated/media_signing.ts`](../../packages/flora-client-core/src/contracts/generated/media_signing.ts) | `media-signing/media_signing.schema.json` |
| [`packages/flora-client-core/src/contracts/generated/feed.ts`](../../packages/flora-client-core/src/contracts/generated/feed.ts) | `feed/feed.schema.json` (exported as the `feedWire` namespace from `contracts/index.ts`) |
| [`packages/flora-client-core/src/contracts/generated/index.ts`](../../packages/flora-client-core/src/contracts/generated/index.ts) | index of the three flat re-exported modules; `feed` is namespaced to avoid colliding with `contracts/feed.ts` |

The TS renderer covers the JSON Schema subset these artifacts use and fails on anything it
cannot type — it never emits `any` (`backend/crates/flora-contracts-schema/src/typescript.rs`).

## Jobs

- **`contract-schema`** — `cargo run -p flora-contracts-schema -- check`: every
  `artifacts/contracts/**/*.schema.json` is a well-formed JSON Schema 2020-12 document; the
  `bridge_abi_version` green fixture is accepted and the red fixture is rejected; the shell
  contract publishes its `$defs` inventory, provisional markers and closed snapshot allowlist;
  the bff policy stays closed and read-only; every shell/bff green fixture round-trips through
  the generated Rust and the red fixtures (`client_cache_snapshot.v2.unknown.json`,
  `bff_policy.red.json`) are rejected. The auth, epoch-check, media-signing, feed, chat and notifications inventories,
  closed objects, enums and explicit nullability are asserted, and their green fixtures are
  validated against the schema — against the generated Rust as well wherever a generated copy
  exists — while the red fixtures must be rejected.
- **`schema-diff`** — `cargo run -p flora-contracts-schema -- generate --check`: re-renders
  everything (schemas, generated Rust, generated TypeScript) and compares it with the checked-in
  artifacts; a non-empty diff is red.

Both are implemented here and wired into CI in P1-10 (`w0b-scaffold-plan.md` §1.4, §3).

## Regenerating

```sh
cargo run -p flora-contracts-schema -- generate          # rewrite artifacts + generated Rust/TS
cargo run -p flora-contracts-schema -- generate --check  # verify no drift (schema-diff)
```

The generated Rust DTOs live outside the producer crate's `src/`
(`backend/crates/flora-contracts-schema/generated/`, `apps/_shared/server/schema/`) and the client
copy is pulled in with `include!` from `flora-client-api-contracts/src/generated/`, so
`cargo fmt --all` never reformats them. Generated TypeScript is checked in under
`packages/flora-client-core/src/contracts/generated/`; hand-written types stay outside it.

## Fixtures

`{shell,bff,bridge,auth,messaging,media-signing,feed,notifications}/fixtures/` holds round-trip fixtures (including the chat data-plane and notification inbox fixtures)
(`w0b-scaffold-plan.md` §1.3): **green** are accepted reference documents, **red** prove that
drift is caught.
