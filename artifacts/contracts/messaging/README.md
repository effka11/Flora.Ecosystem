# `artifacts/contracts/messaging` — FSCP epoch check wire DTO SoT

**Owner:** P2-S1a (DTO). **Schema export / codegen:** P2-S1c. **Server wiring:** P2-S1b.

`epoch_check.schema.json` is hand-authored JSON Schema 2020-12 and the single source of truth for
`POST /fscp/epoch-check`. The Rust DTOs live in
[`flora-messaging-contracts`](../../../products/Flora.Social/crates/modules/flora-messaging-contracts/src/lib.rs);
the generated client copy lives in
[`flora-client-api-contracts`](../../../products/flora-client/crates/flora-client-api-contracts/src/generated/epoch_check.rs)
(ADR-16 rev 20.2: owner `flora-messaging-contracts`, generated copy `flora-client-api-contracts`).

## `$defs` inventory (version `x-epoch-check-version: 1`)

| `$defs` entry | Fields |
| --- | --- |
| `FscpEpochCheckRequest` | `lastEpoch`, `lastSequence` |
| `FscpEpochCheckResponse` | `currentEpoch`, `currentSequence`, `reUnlockRequired` |

Both objects are `additionalProperties: false` and fully required. Counters are
`type: integer`, `format: uint64`, `minimum: 0`, `maximum: 9007199254740991`
(`Number.MAX_SAFE_INTEGER`): the same fields are read by the TypeScript client, so a value above
the safe-integer range is a wire error, not a silent precision loss. `format: uint64` is also
what makes `typify` emit `u64` instead of `i64` for the generated client copy.

`reUnlockRequired = true` means the client fell behind or diverged: a silent reset is forbidden and
the client goes through re-unlock + key-backup restore
([`documents/security/client-state-envelope.md`](../../../documents/security/client-state-envelope.md) §6).

## Fixtures

| Fixture | Expectation |
| --- | --- |
| `fixtures/fscp_epoch_check_request.green.json` | accepted, round-trips |
| `fixtures/fscp_epoch_check_response.green.json` | accepted, round-trips (`reUnlockRequired: true`) |
| `fixtures/fscp_epoch_check_request.red.unknown_field.json` | **rejected** — `deviceId` |
| `fixtures/fscp_epoch_check_request.red.negative_epoch.json` | **rejected** — `lastEpoch: -1` |
| `fixtures/fscp_epoch_check_request.red.unsafe_integer.json` | **rejected by the schema** — `lastEpoch: 9007199254740992` |
| `fixtures/fscp_epoch_check_response.red.missing_re_unlock_required.json` | **rejected** — `reUnlockRequired` is required |
| `fixtures/fscp_epoch_check_response.red.non_integer_sequence.json` | **rejected** — `currentSequence: 3.5` |

`typify` 0.10 picks `u64` for a `format: uint64` counter and cannot express a range narrower than
the Rust type it chooses, so the generated client copy accepts values above
`Number.MAX_SAFE_INTEGER`. The schema (and therefore `contract-schema`) rejects them; the Rust
side is wider on purpose and the client never produces such a value.

## Generated artifacts

| Path | Language | Source |
| --- | --- | --- |
| `products/flora-client/crates/flora-client-api-contracts/src/generated/epoch_check.rs` | Rust (`typify`), checked-in client copy | `epoch_check.schema.json` |
| [`packages/flora-client-core/src/contracts/generated/epoch_check.ts`](../../../packages/flora-client-core/src/contracts/generated/epoch_check.ts) | TypeScript | `epoch_check.schema.json` |

## Checking

```sh
cargo run -p flora-contracts-schema -- check                          # schemas + green/red fixtures
cargo run -p flora-contracts-schema -- generate --check               # checked-in codegen drift
cargo test -p flora-contracts-schema --test epoch_check_contract      # fixtures against generated Rust
cargo test -p flora-client-api-contracts                              # generated client copy
```

## Non-goals

No epoch store, sequence allocation, migration or route here — those are P2-S1b. No FSCP envelope
or key-backup payload: this is the epoch-check wire shape only. `documents/security/` owns the
cursor/re-unlock semantics; `fscp-core` owns primitive validation (`last_epoch`/`last_sequence`)
and `flora-messaging` maps DTO → primitives.

## Chat data plane (`chat.schema.json`, version `x-messaging-version: 1`)

`chat.schema.json` is the client contract of the modern 1:1 chat API the messaging-origin route
group consumes through the shell bridge (`/api/messaging/*`, `origin_bridge.md` §2). The wire owner
is [`flora_messaging_contracts`](../../../products/flora_social/crates/modules/flora_messaging_contracts/src/lib.rs);
the generated client copy is
[`flora_client_api_contracts`](../../../products/flora_client/crates/flora_client_api_contracts/src/generated/messaging_chat.rs),
because the messaging-origin wasm entry cannot import a module-contracts crate.

| `$defs` entry | Fields |
| --- | --- |
| `ServerFrankReceiptDto` | `signatureBase64Url`, `serverFrankingKeyId`, `serverReceivedAt` |
| `ConversationListItemDto` | `conversationUuid`, `otherUserUuid`, `otherUsername`, `otherDisplayName`, `otherAvatarUuid`*, `lastMessageEncryptedForMe`*, `lastMessageContent`*, `lastMessageAt`, `lastMessageIsFromMe`, `lastMessageIsRead`, `unreadCount`, `otherUserIsOnline`, `otherUserLastSeenAt`* |
| `ConversationsPageDto` | `items`, `nextCursor`*, `hasMore` |
| `MessageItemDto` | `messageUuid`, `senderUserUuid`, `encryptedForMe`*, `content`*, `createdAt`, `isRead`, `isFromMe`, `voiceAssetUuids`, `imageAssetUuids`, `videoAssetUuids`, `serverFrankReceipt`*, `frankTagBase64Url`* |
| `MessagesPageDto` | `items`, `nextCursor`*, `hasMore` |
| `PostConversationMessageRequest` | `encryptedForReceiver`, `encryptedForSender`, `voiceAssetUuids`, `imageAssetUuids`, `videoAssetUuids` |
| `SendMessageResultDto` | `messageUuid`, `createdAt`, `encryptedForMe` |
| `UploadVoiceAssetResultDto` | `voiceAssetUuid`, `contentType`, `durationMs` |
| `UploadImageAssetResultDto` | `imageAssetUuid`, `contentType` |

`*` — nullable, required key with an explicit `null`. All objects are `additionalProperties: false`.
`unreadCount` is `format: uint32`, `minimum: 0`. `PostConversationMessageRequest` is the client
subset of the server request: the web client sends empty media arrays and no push previews;
`encryptedPushPreviews`/`pushPreview` stay server-optional and are not part of this copy.

Thread pages arrive newest-first; the chat view reverses them to chronological order.

| Fixture | Expectation |
| --- | --- |
| `fixtures/conversations_page.green.json` | accepted, round-trips |
| `fixtures/conversations_page.red.unknown_field.json` | **rejected** — page is closed |
| `fixtures/conversations_page.red.negative_unread.json` | **rejected** — `unreadCount: -1` |
| `fixtures/messages_page.green.json` | accepted, round-trips |
| `fixtures/messages_page.red.missing_is_from_me.json` | **rejected** — `isFromMe` is required |
| `fixtures/messages_page.red.unknown_field.json` | **rejected** — message is closed |
| `fixtures/send_message_request.green.json` | accepted, round-trips |
| `fixtures/send_message_request.red.unknown_field.json` | **rejected** — no `pushPreview` in the client copy |
| `fixtures/send_message_response.green.json` | accepted, round-trips |
| `fixtures/voice_upload.green.json` | accepted, round-trips |
| `fixtures/voice_upload.red.unknown_field.json` | **rejected** — `durationSeconds` |
| `fixtures/image_upload.green.json` | accepted, round-trips |
| `fixtures/image_upload.red.unknown_field.json` | **rejected** — `bytes` |

```sh
cargo test -p flora-contracts-schema --test messaging_chat_contract
```
