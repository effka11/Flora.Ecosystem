# Token lifecycle — web и native

**Статус:** target-normative (rev 21.2). Зависит от accepted [`ADR-06`](../adr/ADR-06-web-shell-session.md), [`ADR-18`](../adr/ADR-18-rust-web-ui-committed.md), [`ADR-22`](../adr/ADR-22-platform-ui-substrates.md). Карта — [`next-architecture.md`](../../next-architecture.md) §8.1, §8.3, §9.2.

**Назначение:** зафиксировать одного владельца refresh/access и запретить второй token lifecycle в `flora-client` на web.

## 1. Правило одного владельца

| Платформа | Владелец токенов | Где хранятся | Кто обновляет | Что видит UI/домен |
| --- | --- | --- | --- | --- |
| Web (Stage 1/2A Next.js BFF-lite) | Next.js BFF-lite (transitional) | `__Host-flora_access` / `__Host-flora_refresh` HttpOnly cookies | BFF-lite | session state, без токенов |
| Web (Stage 2B Rust shell) | Rust shell | те же `__Host-` cookies | Rust shell | session state, без токенов |
| Native Mobile | `flora-client` core через `flora-client-native` | OS secure store | `flora-client` core | session state, без токенов |

- `flora-client` core на web **не** хранит, не обновляет и не логирует access/refresh; `flora-client-web` не получает токены.
- Native `flora-client` core владеет токенами и refresh; UI и bridge DTO токенов не содержат.
- `session.meta` в `ClientStateEnvelope` хранит session metadata, не токены.

## 2. Web

- Auth endpoints (`/auth/*`, login/logout/refresh) — shell-owned.
- Shell proactive refresh перед любым запросом, включая POST/PATCH/DELETE.
- CSRF — stable session-bound `__Host-flora_csrf`; не ротируется с access refresh.
- Refresh rotation/reuse detection — `flora-auth`; token family; network-retry idempotency по `jti` + server `retry_nonce`; grace ≤30 s.
- Cross-tab — Web Locks + jitter.
- Logout: refresh family revoke, bridge lock/logout, `Clear-Site-Data`; access живёт до `exp` (≤15 min) — принятый residual; high-risk actions — re-auth/revocation check.
- `localStorage`/`sessionStorage` для access/refresh запрещены.

## 3. Native

- `flora-client` core получает токены через auth API и хранит их в OS secure store через `TokenStore`.
- `flora-client-ffi` bridge не передаёт токены в UI; команды/события содержат только session state/IDs.
- **Token binding — DPoP (RFC 9449), ES256.** Per-device key в OS secure store (Android Keystore/StrongBox, iOS Secure Enclave; non-exportable, не бэкапится). Каждый native public запрос несёт DPoP proof: `htm`/`htu`/`iat`/`jti`/`ath`, header `typ=dpop+jwt`, `alg=ES256`, `jwk`. `flora-api` native listener отвергает plain Bearer и проверяет подпись, `cnf.jkt`, `ath`, `htm`/`htu`, `iat` ±60 s, `jti` replay cache per `jkt` (TTL ≥ 2× window; sticky-by-`jkt` при >1 instance; Redis на native hot path не вводится). Refresh family привязан к `jkt`; rotation сохраняет binding; reuse → revoke family. App attestation (Play Integrity/DeviceCheck) — optional issuance-time check по продукту; DPoP не заменяет; Desktop — DPoP only. Потеря ключа/reinstall — re-auth + device re-registration, old family revoked.
- W0a gate before `W9c1` production; `W9c1` non-production until closed; `W9c2` blocked until closed.
- Logout/account switch: core wipe + OS keystore clear; push unregister/token revoke.
- Native public listener — Bearer-only; rate-limit/abuse controls.

## 4. Traits и тесты

- `TokenStore`: load/store/clear; native adapter — OS secure store; web adapter отсутствует (токены не покидают shell).
- `SessionTransport`: web — cookie/shell; native — Bearer с secure store.
- `flora-client` core не содержит `cfg(target_arch)`-веток, кроме feature-флагов адаптеров.
- Тесты:
  - web: wasm не видит access/refresh; shell refresh rotation/reuse; cross-tab; logout residual.
  - native: token never in bridge/UI; secure store wipe; DPoP binding (plain Bearer rejected; proof replay, wrong `htm`/`htu`/`ath`, key mismatch, stolen refresh without device key, clock skew); refresh rotation.
  - contract: `session.meta` schema не содержит token fields; `ClientCacheSnapshot` не содержит tokens/keys.

## 5. Non-goals

- Не вводит server-side session store.
- Не разрешает второй refresh в `flora-client-web`.
- Не передаёт refresh-cookie на messaging origin (см. [`origin-bridge.md`](origin-bridge.md)).
