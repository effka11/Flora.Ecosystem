# libs/service-auth — service identity (host-neutral)

Крейт `service-auth`: проверка shell service identity (`aud=flora-api-internal`) без axum, БД и I/O.
Единственная реализация правил для обоих концов: shell выпускает токен (`flora-shell::service_jwt`),
`flora-api` проверяет его на `/_internal/*` тем же кодом.

Разрешённые рёбра: `libs → libs`, `functional-contracts`; `api → libs` — осознанное исключение в
[`tools/architecture.toml`](../../tools/architecture.toml) (`[allowed_edges].api`), иначе `flora-api`
дублировал бы крипто. `functional-client` (`flora-client-http`) на `libs` не опирается: он держит
собственный литерал заголовка как producer-side константу.

## Контракт

| Что | Значение |
| --- | --- |
| `SERVICE_JWT_AUDIENCE` | `flora-api-internal` |
| `SERVICE_JWT_TTL_SECONDS` | 300 (cap; сверх — `LifetimeTooLong`) |
| `SERVICE_JWT_REFRESH_AFTER_SECONDS` | 150 (50%, маркер `ServiceClaims::refresh_at`) |
| `SERVICE_TOKEN_HEADER` | `x-flora-service-token` |
| Токен | compact JWS, три base64url-сегмента без padding, `alg=EdDSA`, `typ=JWT` |
| `iss` | равен ожидаемому issuer-у (allowlist решает host) |
| Время | `exp > now`, `iat <= exp`; skew не добавляется — правила те же, что у shell |
| Probe | `UnknownKid` → `404`, любой другой отказ → `403` (`ServiceTokenError::probe_status`) |

`ServicePublicRing` строится строго: пустой ring, пустой/дублирующийся `kid`, битый ключ
(не 32 байта base64url) или неизвестный `status` (`active`/`retiring`) — ошибка конфигурации.
Хост обязан отказаться стартовать, а не «проверять ничего».

## API

- `verify_service_token(&ServicePublicRing, token, now, expected_issuer)` — публичный путь для
  `flora-api` (ring из конфига).
- `verify_service_token_with(lookup, token, now, expected_issuer)` — для хостов, у которых уже есть
  карта ключей (shell `KeyRing` с ротацией/отзывом), без пересборки ring на каждый запрос.
- `ServicePublicKeyEntry { kid, public_key, status }` — форма `PublicKeyEntry` shell-а; парсится
  `serde_json` из `Api:ServiceToken:Keys`.

## Потребители

| Кто | Как |
| --- | --- |
| `flora-shell` (`apps/_shared/server`) | реэкспорт констант/`ServiceClaims`/`ServiceTokenError`; `verify_service_jwt` делегирует сюда, issuer/refresh/rotation остаются в shell |
| `flora-api` (`backend/crates/flora-api`) | `service_guard`: guard на `/_internal/*`, `403`/`404`, `iss` allowlist из конфига |

Токены, ключи и подписи не попадают в `Debug` и логи: `ServicePublicRing` печатает только `kid`.

## Проверка

```sh
cargo test -p service-auth
cargo test -p flora-shell -p flora-api
pwsh ./tools/validate-architecture-rust.ps1
python tools/architecture_docs.py --check
```
