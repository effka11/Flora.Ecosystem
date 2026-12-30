# `artifacts/contracts/auth` — auth wire DTO SoT

**Owner:** P2-S1a (DTO move). **Schema export / codegen:** P2-S1c. **Consumer rewiring:** P2-S3.

`auth.schema.json` is hand-authored JSON Schema 2020-12 and the single source of truth for the
nine auth wire DTOs moved into
[`flora-auth-contracts`](../../../products/Flora.Social/crates/modules/flora-auth-contracts/src/lib.rs)
in P2-S1a. It declares `$defs` only: there is no route definition and no command/event DTO here.

Version 2 adds `MeResponse` (`GET /api/auth/me`): the endpoint already existed in
`flora-users`, and the shell now consumes its wire shape instead of reading identity from a
fixture. The wire form of the endpoint did not change.

## `$defs` inventory (version `x-auth-version: 2`)

| `$defs` entry | Fields | Required |
| --- | --- | --- |
| `LoginRequest` | `email`, `phone`, `password`, `twoFactorCode` (all nullable strings) | — |
| `LoginResponse` | `accessToken`, `refreshToken`, `expiresAt`, `tokenType`, `requiresProfileCompletion` | all |
| `MeResponse` | `userUuid`, `username`, `displayName`, `status`, `phone`, `email`, `followersCount`, `followingCount`, `accountBlocked`; nullable `gender`, `birthDate`, `avatarUuid`, `accountBlockedUntil` | core fields |
| `RefreshRequest` | `refreshToken` (nullable string) | — |
| `TwoFactorChallengeResponse` | `requiresTwoFactor` (boolean), `error` (nullable string) | `requiresTwoFactor` |
| `TwoFactorPasswordRequest` | `password` (nullable string) | — |
| `TwoFactorCodeRequest` | `code` (nullable string) | — |
| `DisableTwoFactorRequest` | `password`, `code` (nullable strings) | — |
| `TwoFactorSetupResponse` | `secret`, `otpAuthUri` (strings) | all |

Every object is `additionalProperties: false` and every property name is camelCase
([`architecture.md`](../../../architecture.md) §4.3). Nullability is explicit: a field that is not
required declares `type: ["null", "string"]`, a required field never accepts `null`. A missing
field and an explicit `null` are the same request on the wire.

## Endpoints

| DTO | Route |
| --- | --- |
| `LoginRequest` → `LoginResponse` \| `TwoFactorChallengeResponse` | `POST /api/auth/login` |
| — → `MeResponse` | `GET /api/auth/me` (Bearer access token) |
| `RefreshRequest` → `LoginResponse` | `POST /api/auth/refresh` |
| `TwoFactorPasswordRequest` → `TwoFactorSetupResponse` | `POST /api/auth/me/2fa/setup` |
| `TwoFactorCodeRequest` | `POST /api/auth/me/2fa/enable` |
| `DisableTwoFactorRequest` | `DELETE /api/auth/me/2fa` |

The route table itself belongs to `flora-api`/`flora-auth`; this artifact carries only the wire
shape.

## Fixtures

| Fixture | Expectation |
| --- | --- |
| `fixtures/login_request.green.json` | accepted, round-trips |
| `fixtures/login_response.green.json` | accepted, round-trips |
| `fixtures/me_response.green.json` | accepted, round-trips |
| `fixtures/refresh_request.green.json` | accepted, round-trips |
| `fixtures/two_factor_challenge_response.green.json` | accepted, round-trips (with `error`) |
| `fixtures/two_factor_password_request.green.json` | accepted, round-trips |
| `fixtures/two_factor_code_request.green.json` | accepted, round-trips |
| `fixtures/disable_two_factor_request.green.json` | accepted, round-trips (password + code) |
| `fixtures/two_factor_setup_response.green.json` | accepted, round-trips |
| `fixtures/login_request.red.unknown_field.json` | **rejected** — `rememberMe` |
| `fixtures/login_request.red.non_string_password.json` | **rejected** — numeric `password` |
| `fixtures/login_response.red.missing_token_type.json` | **rejected** — `tokenType` is required |
| `fixtures/me_response.red.unknown_field.json` | **rejected** — undeclared `roles` |
| `fixtures/me_response.red.missing_user_uuid.json` | **rejected** — `userUuid` is required |
| `fixtures/two_factor_challenge_response.red.non_boolean_requires.json` | **rejected** — `requiresTwoFactor: "yes"` |
| `fixtures/two_factor_setup_response.red.missing_otp_auth_uri.json` | **rejected** — `otpAuthUri` is required |

## Generated artifacts

| Path | Language | Source |
| --- | --- | --- |
| `backend/crates/flora-contracts-schema/generated/auth_contract.rs` | Rust (`typify`), fixture gate | `auth.schema.json` |
| [`packages/flora-client-core/src/contracts/generated/auth.ts`](../../../packages/flora-client-core/src/contracts/generated/auth.ts) | TypeScript | `auth.schema.json` |

The server DTOs themselves stay hand-authored in `flora-auth-contracts` (they are the owner of
the wire form); the generated Rust exists to execute the fixtures against codegen, and the
generated TS is what the shell consumes. Parity between the hand-authored server DTOs and this
schema is a `contract-parity` item (P2-S2/P2-S3).

## Checking

```sh
cargo run -p flora-contracts-schema -- check                 # schemas + green/red fixtures
cargo run -p flora-contracts-schema -- generate --check      # checked-in codegen drift
cargo test -p flora-contracts-schema --test auth_contract    # fixtures against generated Rust
```

## Non-goals

No route table, rate limit, session/CSRF policy or validation logic here: those live in
`flora-api`/`flora-auth` and are P2-S3. No hand-written TypeScript mirror: consumers import the
generated module (`generatedAuth` namespace until `contracts/auth.ts` is rewired).
