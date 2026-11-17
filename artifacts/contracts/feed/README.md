# `artifacts/contracts/feed` — feed wire DTO SoT

**Owner:** P2-S2 (schema export + generated consumer). **Wire SoT:**
[`FeedSerializer`](../../../products/Flora.Social/crates/modules/flora-content/src/application/serialize.rs)
(`serialize_page` + `serialize_feed_post_dtos`).

`feed.schema.json` is hand-authored JSON Schema 2020-12 for the `GET /api/auth/feed` response and
its cards. It declares `$defs` only: there is no route definition and no command/event DTO here.
The TypeScript consumer is [`apps/Web/lib/socialApi.ts`](../../../apps/Web/lib/socialApi.ts).

## `$defs` inventory (version `x-feed-version: 1`)

| `$defs` entry | Fields |
| --- | --- |
| `FeedPageDto` | `items` (`FeedPostDto[]`), `nextCursor` (nullable string), `hasMore`, `generatedAt`, `expiresAt` |
| `FeedPostDto` | `postUuid`, `content`, `createdAt`, `authorUserUuid`, `authorUsername`, `authorDisplayName`, `authorAvatarUuid` (nullable), `authorAccountBlocked`, `communityId` / `communityName` / `communitySlug` / `communityAvatarUuid` (nullable), `imageUuids` (`string[]`), `video` (`PostVideoDto` \| null), `commentsCount`, `likesCount`, `repostsCount`, `viewsCount`, `liked`, `reposted`, `hasCommented`, `followedReposts` (`FollowedReposterDto[]` \| null) |
| `PostVideoDto` | `videoUuid`, `status` (`PostVideoStatus`), `width`, `height`, `durationMs` |
| `FollowedReposterDto` | `username`, `displayName`, `avatarUuid` (nullable), `userUuid`, `accountBlocked` |

Every object is `additionalProperties: false` and every field is required
([`architecture.md`](../../../architecture.md) §4.3). Nullable fields carry an explicit `null`:
the server serializes them, the client never sees an absent key. `nextCursor` is an opaque cursor
fixed by fixtures. Counters are `type: integer`, `format: uint64`, `minimum: 0` — `format: uint64`
is what makes `typify` emit `u64`; without it the generated client copy would accept a negative
counter. `PostVideoStatus` is a closed enum (`processing` / `ready` / `failed`); flora-content maps
the stored `1` to `ready`, `2` to `failed` and anything else to `processing`.

## Fixtures

| Fixture | Expectation |
| --- | --- |
| `fixtures/feed_page.green.json` | accepted, round-trips (community post with video and followed reposts + personal post with explicit `null`s) |
| `fixtures/feed_page.last_page.green.json` | accepted, round-trips (empty `items`, `nextCursor: null`) |
| `fixtures/feed_page.red.unknown_field.json` | **rejected** — `total` |
| `fixtures/feed_post.red.missing_has_commented.json` | **rejected** — `hasCommented` is required |
| `fixtures/feed_post.red.negative_likes_count.json` | **rejected** — `likesCount: -1` |
| `fixtures/post_video.red.unknown_status.json` | **rejected** — `status: "queued"` |
| `fixtures/followed_reposter.red.missing_user_uuid.json` | **rejected** — `userUuid` is required |

## Generated artifacts

| Path | Language | Source |
| --- | --- | --- |
| `products/flora-client/crates/flora-client-api-contracts/src/generated/feed.rs` | Rust (`typify`), checked-in client copy | `feed.schema.json` |
| [`packages/flora-client-core/src/contracts/generated/feed.ts`](../../../packages/flora-client-core/src/contracts/generated/feed.ts) | TypeScript | `feed.schema.json` |

The generated TypeScript is exported as the `feedWire` namespace from
[`packages/flora-client-core/src/contracts/index.ts`](../../../packages/flora-client-core/src/contracts/index.ts):
a flat re-export would collide with the normalized `contracts/feed.ts` types, which are a different
layer (`parseFeedPage` and the feed settings DTOs) and keep their semantics.

## Checking

```sh
cargo run -p flora-contracts-schema -- check              # schema + green/red fixtures
cargo run -p flora-contracts-schema -- generate --check   # checked-in codegen drift
cargo test -p flora-contracts-schema --test feed_contract # fixtures against generated Rust
cargo test -p flora-client-api-contracts                  # generated client copy
```

Consumer fixtures: `apps/Web/lib/socialApi.test.ts` (`npm --prefix apps/Web run test`) parses the
wire shape through the app parser, including the explicit-`null` and legacy-PascalCase paths.

## Non-goals

No route table, ranking or cache policy here — those live in `flora-content`/`flora-api`. No
normalized client view: `packages/flora-client-core/src/contracts/feed.ts` stays the tolerant,
flattened `FeedPage`/`FeedPostDto` layer and is not generated from this schema.
