# `artifacts/contracts/bff` — bff-contract SoT

**Owner:** P1-6. Behavior/policy only — this artifact is not wire and never carries payloads,
URLs, cookie values or secrets.

`bff.schema.json` is hand-authored JSON Schema 2020-12 with a single `$defs` entry,
`BffPolicy`, versioned by `x-bff-version: 1` and `bff_version` const `1`. Generated Rust is
checked in at [`apps/_shared/server/schema`](../../../apps/_shared/server/schema/README.md).

## One owner per field

| Field | Owner |
| --- | --- |
| Wire, SSE envelope, `UpstreamContext` / `RenderContext` | `artifacts/contracts/shell` |
| Cookie/CSRF/refresh/SSE-lifetime/upstream-cache **behavior** | `artifacts/contracts/bff` (this file) |

`BffPolicy` states behavior the active shell must exhibit; it does not restate shell DTO shapes.
`ShellPolicy` (P4-2a) is a parameterization of this policy for Web/Gov, not a second contract
(`next-architecture.md` §9.2, INV-24).

## Fields

| Field | Value | Meaning |
| --- | --- | --- |
| `bff_version` | `1` | Policy contract version; N/N−1 matrix owned by `contract-schema` |
| `auth_edge` | `nextjs` \| `rust-shell` | Which implementation owns the browser auth edge |
| `upstream_mode` | `read-only` | Upstream render calls never mutate |
| `mutation_owner` | `shell` | Mutations go through the shell only |
| `session_csrf_owner` | `shell` | Session CSRF is shell-owned and not passed upstream |
| `upstream_cache` | `private,no-store` | Data-plane cache policy (`next-architecture.md` §9.2) |

`additionalProperties: false`; every value is a closed set, so a policy that enables upstream
writes or hands CSRF to the upstream cannot be represented.

## Parity intent — Stage 1/2A ↔ Stage 2B

One policy, two implementations: Next.js BFF-lite in Stage 1/2A and the Rust shell in Stage 2B
(`next-architecture.md` §5, §9.2). `contract-parity` runs the same fixtures against both; a
divergence is a contract bug, not an implementation detail. Stage 2B's Next.js upstream is not a
BFF implementation and does not appear as an `auth_edge` value.

## Fixtures

| Fixture | Expectation |
| --- | --- |
| `bff_policy.green.json` | accepted by the generated `BffPolicy`, round-trips |
| `bff_policy.red.json` | **rejected** — `upstream_mode: "read-write"` cannot be represented |

## Regenerating and checking

```sh
cargo run -p flora-contracts-schema -- check            # contract-schema
cargo run -p flora-contracts-schema -- generate --check # schema-diff
```

The schema and the fixtures are hand-authored; `generate` only rewrites the checked-in Rust from
them, and `generate --check` fails on byte drift (CRLF normalized).

## Non-goals

No cookie names/flags/TTL duplication (owned by `shell` and P4-2a), no route tables, no secret
material, no runtime behavior implementation. P1-6 publishes policy shape only.
