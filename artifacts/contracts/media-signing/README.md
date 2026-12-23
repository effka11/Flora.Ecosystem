# `artifacts/contracts/media-signing` — media sign DTO SoT

**Owner:** P2-S1a (shape only). **Server wiring:** P2-S1b. **Schema export / codegen:** P2-S1c.

`media_signing.schema.json` is hand-authored JSON Schema 2020-12 and the single source of truth
for the shared media sign DTO in [`documents/media/signed-urls.md`](../../../documents/media/signed-urls.md)
§3, §4 and §4.1. It declares `$defs` only: there is no root DTO and no route definition here.
The Rust DTOs live in [`products/Flora.Social/crates/modules/media-signing-contracts`](../../../products/Flora.Social/crates/modules/media-signing-contracts/src/lib.rs);
the consumers are `flora-content` (general media) and `flora-messaging` (chat attachments).

This artifact carries **no key material**: no private key, no public key, no KMS id and no
signature field. `kid` is an opaque key identifier; the signature is embedded in `url` by the
media-owning module. `flora-api` only routes the sign request to the owner and never signs.

## `$defs` inventory (version `x-media-signing-version: 1`)

| `$defs` entry | Shape |
| --- | --- |
| `MediaSignRequest` | `mediaId` (non-empty opaque id), `scope`, `ttlSeconds` (1..3600) |
| `MediaSignResponse` | `url` (non-empty signed URL), `kid` (non-empty), `ownerModule`, `exp` (unix seconds) |
| `MediaSignBatchRequest` | `items`: array of `MediaSignRequest` |
| `MediaSignBatchResponse` | `items`: array of `MediaSignResponse`, positional (request order) |
| `MediaSignScope` | enum `public` \| `user` |
| `MediaOwnerModule` | enum `content` \| `messaging` |

Every object is `additionalProperties: false` and every enum is closed, so a foreign field, an
unknown module or an unknown scope cannot be represented.

## Wire naming

Field names are camelCase per [`architecture.md`](../../../architecture.md) §4.3;
`documents/media/signed-urls.md` names the same values in snake_case prose:

| Schema | signed-urls prose |
| --- | --- |
| `mediaId` | `media_id` |
| `ttlSeconds` | `ttl` |
| `ownerModule` | `owner_module` |
| enum values `public` / `user` | `scope=public` / `scope=user` |
| enum values `content` / `messaging` | `flora-content` / `flora-messaging` |

`ttlSeconds` caps the contract at 3600 s. `scope=user` issuance is additionally tightened to
300 s by the owning module (`signed-urls.md` §2); that policy is not part of the DTO.

## Fixtures

| Fixture | Expectation |
| --- | --- |
| `fixtures/media_sign_request.green.json` | accepted, round-trips (`scope=user`) |
| `fixtures/media_sign_response.green.json` | accepted, round-trips (`messaging` key) |
| `fixtures/media_sign_batch_request.green.json` | accepted, round-trips (`public` + `user`) |
| `fixtures/media_sign_batch_response.green.json` | accepted, round-trips (`content` + `messaging`) |
| `fixtures/media_sign_request.red.zero_ttl.json` | **rejected** — `ttlSeconds: 0` |
| `fixtures/media_sign_request.red.extra_field.json` | **rejected** — unknown field `requesterId` |
| `fixtures/media_sign_response.red.empty_kid.json` | **rejected** — empty `kid` |
| `fixtures/media_sign_response.red.unknown_owner.json` | **rejected** — `ownerModule: "music"` |

The green fixtures are reference documents; the red ones prove that the schema constraints are
enforced by the Rust DTOs, not only documented.

## Generated artifacts

| Path | Language | Source |
| --- | --- | --- |
| [`packages/flora-client-core/src/contracts/generated/media_signing.ts`](../../../packages/flora-client-core/src/contracts/generated/media_signing.ts) | TypeScript | `media_signing.schema.json` |

No generated Rust: `media-signing-contracts` owns hand-authored DTOs with the value constraints
(`minLength`, `1..=3600`) enforced in serde, and duplicating them as a second generated type
would create a mirror nothing consumes. The fixtures are executed against the schema by
`contract-schema` and against the DTOs by `cargo test -p media-signing-contracts`.

## Checking

```sh
cargo run -p flora-contracts-schema -- check   # schema, generator invariants and green/red fixtures
cargo test -p media-signing-contracts          # green fixtures round-trip, red ones are rejected
```

`contract-schema` asserts the `$defs` inventory, the closed objects, the enum values, the
`1..=3600` TTL bound and the non-empty `mediaId`/`url`/`kid`, and validates every fixture against
the schema (green accepted, red rejected).

## Non-goals

No route table, no rate limit, no requester→media access check and no signing implementation —
those belong to `flora-api`, `flora-content` and `flora-messaging` (P2-S1b, P4-4). No key ring,
algorithm or KMS location: `signed-urls.md` §3 stays the normative source for those.
