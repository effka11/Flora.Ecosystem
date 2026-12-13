# `artifacts/contracts/communities` — community wire DTO SoT

**Owner:** 165a/168a (community read contracts). **Wire SoT:**
[`CommunityRecommendationService::get_recommended`](../../../products/flora_social/crates/modules/flora_content/src/application/community_recommendation.rs)
and
[`CommunitiesService::by_slug`](../../../products/flora_social/crates/modules/flora_content/src/application/communities.rs)
behind the [HTTP route](../../../products/flora_social/crates/modules/flora_content/src/http/mod.rs)
(`GET /api/auth/communities/recommended`, `GET /api/auth/communities/slug/{slug}`).

`communities.schema.json` is hand-authored JSON Schema 2020-12 for the reads served by
`flora-content`. It declares `$defs` only: there is no route definition.

## `$defs` inventory (version `x-communities-version: 2`)

| `$defs` entry | Fields |
| --- | --- |
| `CommunityCardDto` | `communityId`, `name`, `slug`, `memberCount`, `avatarUuid` (nullable) |
| `CommunityProfileDto` | `communityId`, `name`, `slug`, `memberCount`, `role` (nullable), `avatarUuid` (nullable), `isPrivate` (nullable) |
| `RecommendedCommunitiesDto` | `items` (`CommunityCardDto[]`), `generatedAt`, `expiresAt` |

Response objects are `additionalProperties: false` and every field is required
([`architecture.md`](../../../architecture.md) §4.3); every nullable response field carries an
explicit `null`: a community without an avatar sends `"avatarUuid": null`, a viewer without a role
sends `"role": null`, and a non-owner sends `"isPrivate": null` — never an absent key.
`memberCount` is `type: integer`, `format: uint64`, `minimum: 0` — `format: uint64` is what makes
`typify` emit `u64`; without it the generated client copy would accept a negative counter.
`generatedAt` and `expiresAt` are ISO 8601 UTC (`CommunityRecommendationService` formats them with
`format_utc`, RFC 3339 with milliseconds and `Z`); `expiresAt` is `generatedAt` plus the
recommendation cache TTL, so the client may refresh once `now` is past it.

## Endpoints

| DTO | Route |
| --- | --- |
| `RecommendedCommunitiesDto` | `GET /api/auth/communities/recommended?take=N` (Bearer) |
| `CommunityProfileDto` | `GET /api/auth/communities/slug/{slug}` (Bearer) |

`take` is clamped by `flora-content` to `1..=100`; the recommendation request has no DTO here, only
the response. The profile route answers `404` when the community is absent **or** private and the
viewer is not a member; the shell maps both to the same miss.

## Fixtures

| Fixture | Expectation |
| --- | --- |
| `fixtures/recommended.green.json` | accepted, round-trips (two cards; the second has `avatarUuid: null` and `memberCount: 0`) |
| `fixtures/recommended.empty.green.json` | accepted, round-trips (empty `items`) |
| `fixtures/recommended.red.unknown_field.json` | **rejected** — `total` |
| `fixtures/community_card.red.missing_slug.json` | **rejected** — `slug` is required |
| `fixtures/community_card.red.negative_member_count.json` | **rejected** — `memberCount: -1` |
| `fixtures/community_profile.green.json` | accepted, round-trips (public community, viewer is not a member: `role`, `avatarUuid` and `isPrivate` are `null`) |
| `fixtures/community_profile.owner.green.json` | accepted, round-trips (private community, owner: `role: "Owner"`, `isPrivate: true`) |
| `fixtures/community_profile.red.unknown_field.json` | **rejected** — `description` |
| `fixtures/community_profile.red.missing_slug.json` | **rejected** — `slug` is required |
| `fixtures/community_profile.red.negative_member_count.json` | **rejected** — `memberCount: -1` |

## Generated artifacts

| Path | Language | Source |
| --- | --- | --- |
| `products/flora_client/crates/flora_client_api_contracts/src/generated/communities.rs` | Rust (`typify`), checked-in client copy | `communities.schema.json` |
| [`packages/flora_client_core/src/contracts/generated/communities.ts`](../../../packages/flora_client_core/src/contracts/generated/communities.ts) | TypeScript | `communities.schema.json` |

The generated TypeScript is exported as the `communitiesWire` namespace from
[`packages/flora_client_core/src/contracts/index.ts`](../../../packages/flora_client_core/src/contracts/index.ts):
a flat re-export would collide with the normalized `contracts/communities.ts` types
(`CommunityListItemDto` and friends), which are a different, tolerant layer.

Regenerate only through the generator; the checked-in bytes are what `generate --check` compares:

```sh
cargo run -p flora-contracts-schema -- generate
```

## Checking

```sh
cargo run -p flora-contracts-schema -- check                    # schema + green/red fixtures
cargo run -p flora-contracts-schema -- generate --check        # checked-in codegen drift
cargo test -p flora-contracts-schema --test communities_contract # fixtures against generated Rust
cargo test -p flora-client-api-contracts                       # generated client copy
```

## Non-goals

No route table, ranking formula or cache policy here — those live in `flora-content`
(`CommunityRecommendationService`, `CommunitiesService`) and `flora-api`. No normalized client
view: the parser in `packages/flora_client_core/src/api/social_ext.ts` stays a tolerant layer and
is not generated from this schema. Consumer wiring (upstream/SSR) is a separate item.
