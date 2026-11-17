# P2 security sign-off dossier

**Статус:** подготовлен 2026-11-17; подписи — human-only. Owner: security reviewer + FSCP owner + web lead.
**Scope:** P2-S1 (contracts/epoch), P2-S3 (BFF/session), P2-F (crypto/FSM parity). Exit P2 требует эти три sign-off.

## 1. Evidence

| Пункт | Evidence (tests/files) | Gate |
| --- | --- | --- |
| P2-S1 auth DTO → contracts | `flora-auth-contracts` + реэкспорт `flora-auth::http`; `cargo test -p flora-auth` (96+8+19+7) | pass |
| P2-S1 epoch DTO/store/route | `FscpEpochCheck*`, миграция `user_fscp_epoch_watermarks`, SQL-guard, `fscp-core::epoch_check` (6 веток), listener partition 5 тестов | pass |
| P2-S1 media-signing-contracts | `media-signing-contracts` green/red fixtures; `contract-schema` 8 схем | pass |
| P2-S3 CSRF/session | `floraApiProxy` double-submit + bootstrap для pre-existing сессий; `authAdversarial.test.ts`; `apiClient.test.ts`; Web 154 | pass |
| P2-S3 epoch-check proxy | `app/api/fscp/epoch-check/route.ts`; `fscpEpochCheck.test.ts` (auth/CSRF/cross-origin/401/5xx/429) | pass |
| P2-S3 CSP baseline | `csp.test.ts`; `next.config.ts` (frame-ancestors/object-src/base-uri/form-action/nosniff/HSTS) | pass |
| P2-F crypto/FSM | `fscp-client` 345 тестов; `fscp-crypto` 48; `fscp-core` 48; purity 0; vectors frozen (SHA-256 в `p2-f2-parity-review.md`) | pass |

## 2. Открытые security-вопросы и предлагаемая позиция

| # | Вопрос | Предлагаемая позиция | Кто решает |
| --- | --- | --- | --- |
| 1 | CSRF cookie не HttpOnly (double-submit) | Принять: токен не секрет, XSS уже читает DOM/пароль в том же realm; HttpOnly-вариант не даёт выигрыша без отдельного токен-эндпоинта. Пересмотр — Stage 2B `RenderContext`/form token | security |
| 2 | BFF rate-limit per-instance (in-memory) | Принять для Stage 1; на `flora-api` native-пути уже есть per-IP лимит. Многоинстансный shared store — Stage 2B (W7a1 ReplayStore/Redis) | infrastructure + security |
| 3 | Epoch watermark принимает максимум от любого аутентифицированного устройства | Store — scaffold; production write выключен до P3-G. До P3-7/P3-G нужен server-authoritative epoch/sequence источник или per-device watermark; текущая семантика не является production-контролем | security + messaging |
| 4 | Epoch-check исключён из account-block write-gate | Принять: это session restore/anti-rollback, не пользовательская мутация; заблокированный аккаунт сохраняет чтение | security |
| 5 | `fscp-crypto` строже TS (`verify_strict`, strict base64url, typed enums) | Принять fail-closed; расхождения задокументированы в `p2-f2-parity-review.md`; векторные байты совпадают | FSCP + security |
| 6 | `bootstrap`/`syncOnLogin` transport-тесты не в kernel | Принять как residual: I/O-free kernel не может их содержать; закрытие — P3-1 (`p3-transport-plan.md`) | client lead |
| 7 | Next.js critical CVEs (security-audit) | Отдельная remediation: patch до 16.4.6 (`nextjs-remediation.md`), owner web + security (P0-D6 SLA) | web + security |
| 8 | `chrono` unmaintained (RUSTSEC-2026-0543) | ADR-24: миграция на `time`; до завершения `cargo deny` красный | architect + security |

## 3. Подписи

| Пункт | Security reviewer | FSCP owner | Web lead | Дата | Статус |
| --- | --- | --- | --- | --- | --- |
| P2-S1 contracts/epoch | — | — | — | — | pending |
| P2-S3 BFF/session | — | — | — | — | pending |
| P2-F crypto/FSM | — | — | — | — | pending |

## 4. Условия подписи

- Перепрогнать evidence после завершения ADR-24 (chrono) и Next.js remediation; хеши векторов не изменились.
- Открытых P1/P2 в kernel нет; residual registry (`p2-f2-parity-review.md`) с owner/date.
- Вопросы §2 либо приняты в записанной позиции, либо эскалированы; молчаливых residual-ов нет.
