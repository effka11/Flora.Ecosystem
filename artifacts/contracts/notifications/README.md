# `artifacts/contracts/notifications` — notification inbox DTO SoT

**Owner:** P6-2m. **Server wiring:** P6-2m (`apps/social_web/server/src/notifications.rs`).

`notifications.schema.json` is hand-authored JSON Schema 2020-12 and the single source of truth
for the notification inbox the shell reads from `flora-api` and re-exposes to the browser:

- `GET /api/auth/notifications` returns a bare array of `NotificationItemDto`;
- `GET /api/auth/notifications/unread-count` returns `NotificationsUnreadDto`;
- `GET /api/notifications` (shell, same-origin) returns `NotificationsPageDto` — those rows plus
  the counter.

The generated client copy lives in
[`flora-client-api-contracts`](../../../products/flora_client/crates/flora_client_api_contracts/src/generated/notifications.rs);
the shell cannot import `flora-notifications-contracts` (`module-contracts`).

## `$defs` inventory (version `x-notifications-version: 1`)

| `$defs` entry | Fields |
| --- | --- |
| `NotificationItemDto` | `category`, `commentUuid`*, `createdAt`, `isRead`, `notificationUuid`, `postUuid`*, `text`, `type` |
| `NotificationsPageDto` | `items`, `unreadCount` |
| `NotificationsUnreadDto` | `unreadCount` |

`*` — nullable, required key with an explicit `null`. All objects are `additionalProperties:
false` and fully required; `unreadCount` is `format: uint32`, `minimum: 0`.

| Fixture | Expectation |
| --- | --- |
| `fixtures/notifications_page.green.json` | accepted, round-trips |
| `fixtures/notifications_page.empty.green.json` | accepted — empty inbox |
| `fixtures/notifications_page.red.unknown_field.json` | **rejected** — page is closed |
| `fixtures/notification_item.red.missing_is_read.json` | **rejected** — `isRead` is required |
| `fixtures/notification_item.red.unknown_field.json` | **rejected** — item is closed |
| `fixtures/notifications_unread.red.negative.json` | **rejected** — `unreadCount: -1` |

```sh
cargo run -p flora-contracts-schema -- check
cargo test -p flora-contracts-schema --test notifications_contract
```
