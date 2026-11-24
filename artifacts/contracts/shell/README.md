# `artifacts/contracts/shell` — shell-contract SoT

**Owner:** P1-6 (shape only). **Wire and crypto:** none — this artifact never carries message
bytes, epochs, franking or key material.

`shell.schema.json` is hand-authored JSON Schema 2020-12 and is the single source of truth for
the shell control plane. It declares `$defs` only: there is no root DTO, no command DTO and no
event catalog here. Generated Rust is checked in at
[`apps/_shared/server/schema`](../../../apps/_shared/server/schema/README.md); both
implementations and tests consume that codegen, never a hand-written mirror.

## `$defs` inventory (version `x-shell-version: 2`)

| `$defs` entry | Status | Shape |
| --- | --- | --- |
| `UpstreamContext` | final for P1-6 | `aud` const `web-upstream`, `iss`, `sub`, `session_id`, `roles`, `route_scope`, `mode` const `read`, `kid`, `exp` |
| `RenderContext` | **provisional** (P4-2a) | `aud` const `web-render`, `route_scope`, `request_id`, `exp`; optional `form_token` |
| `FormToken` | **provisional** (P4-2a) | `value`, `form_id`, `route_scope`, `exp`, `single_use` const `true`; optional `session_id`, `account_id`, `origin` |
| `BridgeTicket` | final for P1-6 | `ticket` (`^[0-9a-f]{32}$`), `user_id`, `session_id`, `origin`, `exp` |
| `BridgeExchangeRequest` | final for P6-2a | `ticket` (`^[0-9a-f]{32}$`), POST body only |
| `BridgeTicketGrant` | final for P6-2a | `ticket`, `origin`, `exp`; no session/user id |
| `BridgeToken` | final for P6-2a | `aud` const `messaging`, `token` (`^[0-9a-f]{64}$`), `exp` |
| `SseEnvelope` | **provisional** (P4-4) | `event_id` (u64 cursor), `event`, `data`; optional `retry_ms` |
| `ClientCacheSnapshot` | final for P1-6 | `snapshot_version` const `1`, `route`, `generated_at`, `ttl_seconds`, `entries` |
| `CacheEntry` | final for P1-6 | `id`, `kind`; optional `display_name`, `count`, `updated_at` |

Every entry is `additionalProperties: false`. Provisional entries carry an `x-provisional`
marker with `superseded-by`, and `contract-schema` fails if a marker is missing or misplaced.

Semantic sources, not replaced by this schema: [`web-upstream-trust.md`](../../../documents/security/web-upstream-trust.md)
§1–§2 (`UpstreamContext` / `RenderContext` / form token), [`origin_bridge.md`](../../../documents/security/origin_bridge.md)
§2 (`bridge_ticket`, exchange, bridge token), [`next-architecture.md`](../../../next-architecture.md) §5 (ownership),
§8.3 (snapshot field allowlist), §9.2 (snapshot and cache policy).

## `const` plus `enum`

Single-valued fields declare both `const` and a one-element `enum`. `const` states the
normative value for readers and external validators; `enum` gives the `typify` codegen a closed
value set to enforce, because `typify` ignores `const`. Both keywords constrain the same value,
so the document stays a single contract.

## `ClientCacheSnapshot` field allowlist

Ids, kinds, display names, counts, timestamps and route metadata only. Message bodies,
attachments, contact graph, tokens, keys and E2E plaintext are structurally impossible because
the object is closed. `contract-schema` additionally pins the exact property-name sets of
`ClientCacheSnapshot` and `CacheEntry`, so widening the allowlist requires touching the gate.

`snapshot_version` is `const: 1` with a one-element `enum`; the generated Rust type rejects any
other version. Version mismatch is not silently accepted: the client discards the snapshot and
fetches (fixture `client_cache_snapshot.v2.unknown.json` is the red case).

## Provenance

| Path | Provenance | Producer |
| --- | --- | --- |
| `shell.schema.json` | **hand-authored** schema SoT | this commit (P1-6) |
| `fixtures/*.json` | **hand-authored** fixtures | this commit (P1-6) |

Generated Rust (`apps/_shared/server/schema/{shell_contract.rs,bff_policy.rs,mod.rs}`) is
produced from these schemas by `flora-contracts-schema` and must not be edited by hand.
Hand-written DTOs that mirror this schema are forbidden (`next-architecture.md` §5).

## Jobs and schema-diff

```sh
cargo run -p flora-contracts-schema -- check           # contract-schema: schema + fixtures
cargo run -p flora-contracts-schema -- generate --check # schema-diff: no drift in codegen
```

`check` validates every `artifacts/contracts/**/*.schema.json` as 2020-12, asserts the
`$defs` inventory and provisional markers, pins the snapshot allowlist, and runs each fixture
through the generated Rust type: green fixtures must round-trip, red fixtures must be rejected.
`generate --check` compares the checked-in Rust byte-for-byte (CRLF normalized), so a stale or
hand-edited generated file is a red build.

Fixtures:

| Fixture | Expectation |
| --- | --- |
| `upstream_context.green.json` | accepted, round-trips |
| `render_context.green.json` | accepted, round-trips (includes `form_token`) |
| `form_token.green.json` | accepted, round-trips |
| `bridge_ticket.green.json` | accepted, round-trips |
| `bridge_exchange_request.green.json` | accepted, round-trips |
| `bridge_exchange_request.red.unknown_field.json` | **rejected** — undeclared `origin` |
| `bridge_ticket_grant.green.json` | accepted, round-trips |
| `bridge_ticket_grant.red.missing_origin.json` | **rejected** — `origin` is required |
| `bridge_token.green.json` | accepted, round-trips |
| `bridge_token.red.wrong_audience.json` | **rejected** — `aud: "social"` |
| `sse_envelope.green.json` | accepted, round-trips |
| `client_cache_snapshot.v1.green.json` | accepted, round-trips |
| `client_cache_snapshot.v2.unknown.json` | **rejected** (`snapshot_version: 2`) |

## `/flora-fscp-e2e` applicability

Applied and recorded here: P1-6 is **shape only**. No FSCP wire bytes, no envelope version, no
epoch/backup/device/franking/group semantics are touched, and no key material appears in any
schema or fixture. `SseEnvelope` is a transport frame; it carries no plaintext or E2E state.
Anything that would change `documents/security/fscp.md`, `e2e-security.md`, `franking.md` or
`groups-and-organizer.md` is out of scope for this artifact.

## Probe plan (P4-2a executes, P1-6 records)

Deployment probes for the listener/route partition (`next-architecture.md` §9, §9.2). The
`flora-api` partition test itself is a separate P1-6 sub-part; this table is the acceptance
list, not an implementation.

| # | Probe | Expected |
| --- | --- | --- |
| 1 | Browser-facing request carrying cookies (no Bearer) to `flora-api` | 401 |
| 2 | Foreign `Origin` against a shell/`flora-api` endpoint | no CORS headers |
| 3 | Non-shell source calling an internal route (media sign, bridge control plane, epoch-check) | 403 |
| 4 | Internal route addressed on the native listener | 404/403 |
| 5 | Direct Next.js → `flora-api` call | blocked (no route, no credential) |
| 6 | `/_internal/*` addressed from the public internet | not routable (shell-only loopback/private) |

Probes 1–2 cover the cookie/CORS boundary, 3–4 cover listener/route partitioning, 5 covers the
forbidden direct path, 6 covers upstream key distribution and data-plane exposure.

## Non-goals

`apps/_shared/server` crate, `wasm-entry`, `flora-client-http` and final
`form_token`/`RenderContext` semantics are P4-2a (and P4-2b for ReplayStore/idempotency). P4-2a
supersedes the provisional parts; until then the schema is the contract and the generated Rust
is the DTO.
