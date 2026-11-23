# P2 security review record — evidence-verified agent review

**Статус:** агентская ревизия доказательств (2026-11-21). **Не подпись.** Формальные подписи — только human (§5).
**Scope:** P2-S1 (contracts/epoch), P2-S3 (BFF/session/CSRF/CSP), P2-F (crypto/FSM parity).
**Режим:** read-only. Код, планы и векторы не менялись; создан только этот файл. Все команды ниже — только чтение (сборка пишет исключительно в `target/`).
**Проверяемый документ:** [`p2_security_signoff.md`](p2_security_signoff.md). Парный отчёт F2 — [`p2_f2_parity_review.md`](p2_f2_parity_review.md). Нормативные источники — [`../security/e2e_security.md`](../security/e2e_security.md), [`../security/token_lifecycle.md`](../security/token_lifecycle.md), [`../security/csp.md`](../security/csp.md), [`../security/client_state_envelope.md`](../security/client_state_envelope.md).

**Правило вердикта:** CONFIRMED — утверждение досье подтверждается кодом и прогоном; PARTIAL — подтверждается частично, есть записанное расхождение; REFUTED — код утверждение не поддерживает.

## 1. Вердикт по 7 строкам §1

| # | Пункт §1 | Вердикт | Evidence (файл:строка) | Команда / вывод |
| --- | --- | --- | --- | --- |
| 1 | P2-S1 auth DTO → contracts | **CONFIRMED** | DTO объявлены в `products/flora_social/crates/modules/flora_auth_contracts/src/lib.rs:19-97`; реэкспорт в `flora_auth::http` — `flora_auth/src/http/mod.rs:35-42`; 8 wire-форм (`LoginRequest`, `LoginResponse`, `RefreshRequest`, `TwoFactorChallengeResponse`, `TwoFactorPasswordRequest`, `TwoFactorCodeRequest`, `DisableTwoFactorRequest`, `TwoFactorSetupResponse`) | `cargo test -p flora-auth` → `96 passed` + `8 passed` + `19 passed` + `7 passed`, 0 failed |
| 2 | P2-S1 epoch DTO/store/route | **CONFIRMED** | `FscpEpochCheckRequest/Response` — `flora_messaging_contracts/src/lib.rs:361-378`; миграция `flora_messaging/migrations/20261117000000_user_fscp_epoch_watermarks.sql:8-24`; SQL-guard `... WHERE (EXCLUDED.last_epoch, EXCLUDED.last_sequence) > (…)` — `infrastructure/fscp_epoch_watermarks.rs:61-97`; решение `fscp_core/src/epoch_check.rs:36-55` + 6 тестов (:72-126); оба маршрута — `flora_messaging/src/http/mod.rs:197-204`; listener-partition — 5 тестов | `cargo test -p flora-messaging` → `68 passed` + `7` + `2`; `cargo test -p flora-api --test listener_partition` → `5 passed` |
| 3 | P2-S1 media-signing-contracts | **CONFIRMED** | DTO + value-констрейнты — `media_signing_contracts/src/lib.rs:36-102`; green/red фикстуры — `media_signing_contracts/tests/wire_contract.rs:56-70`; 8 схем — `auth`, `bff`, `bridge_abi_version`, `feed`, `fscp-contracts`, `media-signing`, `epoch_check`, `shell` | `cargo test -p flora-contracts-schema` → `8`/`8`/`2`/`10`/`4`/`2`/`10`/`5` passed, 0 failed; форма — `../media/signed_urls.md` |
| 4 | P2-S3 CSRF/session | **CONFIRMED** | double-submit — `apps/web/lib/flora_api_proxy.ts:219-224`, гейт — `:335-349`, bootstrap для pre-existing сессий — `:499-510`, cookie политика — `:51,82-118`; адверсариал — `apps/web/lib/auth_adversarial.test.ts` (8 кейсов); заголовок из cookie — `apps/web/lib/api_client.ts:25-54` + `api_client.test.ts` (3) | `npm --prefix apps/web run test` → `# tests 154 / # pass 154 / # fail 0` |
| 5 | P2-S3 epoch-check proxy | **CONFIRMED** | `apps/web/app/api/fscp/epoch-check/route.ts:1-8`; обработчик `apps/web/lib/flora_api_proxy.ts:565-624` (405/403 same-origin/403 CSRF/401/429/502/503 + `no-store`); тесты — `apps/web/lib/fscp_epoch_check.test.ts` (1 + 7 подтестов: auth, CSRF-отсутствие, CSRF-несовпадение, cross-origin, forward+DTO, upstream 401/503, 429 после 60) | входит в прогон 154 (см. строку 4); логи прокси не печатают токены — `flora_api_proxy.ts:353,410` |
| 6 | P2-S3 CSP baseline | **PARTIAL** | Директивы из строки присутствуют — `apps/web/next.config.ts:62-92` (`frame-ancestors 'none'`, `object-src 'none'`, `base-uri 'self'`, `form-action 'self'`, `nosniff`, HSTS под `isProd`); но `script-src`/`style-src` содержат `'unsafe-inline'`/`'unsafe-eval'` (`:64-65`), `base-uri 'self'` вместо `'none'`, `frame-src 'self'` вместо `'none'`, нет `require-trusted-types-for` и `report-to`; тест закрепляет слабую базу — `apps/web/lib/csp.test.ts:42-43` | `node --test` (часть прогона 154) — зелёный; расхождение с [`../security/csp.md`](../security/csp.md) §2 («`'unsafe-inline'` запрещён; `'unsafe-eval'` запрещён») записано в реестре (см. §4) |
| 7 | P2-F crypto/FSM | **CONFIRMED** | `cargo test -p fscp-client` → `345 passed`; `cargo test -p fscp-crypto -p fscp-core` → `48` / `48` (+2), 0 failed; purity — `0 violations`; заморозка векторов — все 9 SHA-256 совпали с §3 [`p2_f2_parity_review.md`](p2_f2_parity_review.md); production-пути `fscp-client` без `unwrap()`/`expect()` (совпадения только в `*_tests.rs`, `*_vector*.rs`, `mod tests`); transport-порт `flora-client-fscp` — `110` тестов | `node tools/check_fscp_purity.mjs` → `3 crates, 59 files scanned, 0 violations.`; `sha256sum documents/test-vectors/*.json` — 9/9 совпали |

**Сводка:** 6 CONFIRMED, 1 PARTIAL, 0 REFUTED. Единственная строка, которую нельзя подписывать как «CSP baseline pass» без оговорки, — строка 6.

## 2. Оценка 8 открытых вопросов §2

| # | Предлагаемая позиция | Вердикт | Обоснование (одна строка) + evidence |
| --- | --- | --- | --- |
| 1 | CSRF-cookie не HttpOnly — принять | **agree** | Токен — 128-битный nonce (`flora_api_proxy.ts:102-106`), `SameSite=Strict`, стабилен на сессию и сравнивается с заголовком (`:219-224`); HttpOnly без отдельного эндпоинта выигрыша не даёт. Оговорка: аргумент «XSS уже читает DOM» усиливается открытым `web-auth-tokens-localstorage` (§4) — досье должно на него ссылаться. |
| 2 | BFF rate-limit per-instance (in-memory) — принять для Stage 1 | **agree** | Лимитер ограничен по памяти и fail-closed при переполнении (`flora_api_proxy.ts:537-553`), native-путь лимитируется per-IP на доверенной границе (`flora_api/src/rate_limit.rs:100-118` + `client_ip.rs:53-63`). Оговорка: ключ BFF берётся из клиентских заголовков — новое наблюдение N2. |
| 3 | Epoch watermark принимает максимум от любого аутентифицированного устройства; store — scaffold, production write выключен до P3-G | **needs-change** | Позиция по сути верна (это не production-контроль), но формулировка не совпадает с кодом: `evaluate` повышает watermark до клиентского значения, если оно впереди (`fscp_core/src/epoch_check.rs:36-55`), сервис это пишет (`application/fscp_epoch_check.rs:48-58`), маршрут проведён (`flora_messaging/src/http/mod.rs:197-204`) и монтируется хостом (`flora_api/src/lib.rs:48` через `flora_social/src/lib.rs:449`, ключ `Messaging:ServeNative`). Флага P3-G в коде нет, верхней границы нет. См. N1. |
| 4 | Epoch-check исключён из account-block write-gate — принять | **agree** | Исключение точечное и по точному пути: `account_block.rs:31-35,46-48,57-67`; тесты `blocked_caller_reaches_both_epoch_check_routes` и `epoch_check_paths_match_exactly` (префикс `/fscp/epoch-check/extra` не проходит); меняется только watermark, пользовательский контент не мутирует. |
| 5 | `fscp-crypto` строже TS — принять fail-closed | **agree** | `verify_strict` — `fscp_crypto/src/ed25519.rs:217`; строгий канонический base64url (no padding/whitespace/canonical trailing bits) — `fscp_crypto/src/base64url.rs:1-29`; байты векторов совпадают (§1 строка 7). |
| 6 | `bootstrap`/`syncOnLogin` — residual, закрытие в P3-1 | **needs-change** | Позиция устарела: residual **закрыт** в `flora-client-fscp` (P3-2) — `resilience.rs`, `bootstrap.rs`, `resolve.rs`, `sync.rs`; `cargo test -p flora-client-fscp` → `31+7+8+9+18+21+16 = 110 passed`. Досье всё ещё указывает на [`p3_transport_plan.md`](p3_transport_plan.md); §2 [`p2_f2_parity_review.md`](p2_f2_parity_review.md) уже помечен closed 2026-11-19. |
| 7 | Next.js critical CVEs — отдельная remediation до 16.4.6 | **agree (закрыто)** | `apps/web/package.json` `^16.4.6`, `apps/gov/package.json` `16.4.6`; установлено `16.4.6 / 16.4.6`; `npm audit --omit=dev` → `0` vulns в обоих. Остаток: dev-only advisories вне production-графа и не выполненный `next build` smoke ([`nextjs_remediation.md`](nextjs_remediation.md) §5). |
| 8 | `chrono` unmaintained — ADR-24, до завершения `cargo deny` красный | **needs-change** | Позиция снята фактом: `cargo tree -i chrono` → пакета нет в графе; `cargo deny check` → `advisories ok, bans ok, licenses ok, sources ok`; `deny.toml` игнорирует только `RUSTSEC-2023-0071` и `RUSTSEC-2026-0387`, не chrono-advisory; реализация ADR-24 выполнена ([`../adr/adr_24_chrono_to_time_migration.md`](../adr/adr_24_chrono_to_time_migration.md) §3). |

**Позиции, с которыми я не согласен по существу:** только **#3**. Позиции **#6** и **#8** не ошибочны по намерению — они устарели и занижают достигнутый результат; их нужно переписать, иначе подписант подпишет неверную картину.

## 3. Новые находки

Формат: `severity — file:line — что — почему это важно`. Проверено, что этих пунктов нет в [`../known/security.md`](../known/security.md).

- **medium — `products/flora_social/crates/modules/flora_messaging/src/application/fscp_epoch_check.rs:48-58` (решение — `products/fscp/crates/fscp_core/src/epoch_check.rs:36-55`)** — общий на пользователя epoch-watermark продвигается до клиентского `{lastEpoch,lastSequence}`, если тот впереди, без верхней границы, без сверки с серверной эпохой и без пути сброса. — Любое аутентифицированное устройство аккаунта (или клиент с задранными значениями) необратимо двигает baseline вперёд, после чего все остальные устройства получают `reUnlockRequired`; это griefing/DoS-в-доступности плюс просадка доверия к сигналу «нужен re-unlock». Дополнительно: утверждение «production write выключен до P3-G» в коде не выражено — запись жива при `Messaging:ServeNative=true`, гейт держится на конфиге развёртывания, а не на флаге. До P3-7/P3-G нужен server-authoritative epoch/sequence источник либо per-device watermark и явная верхняя граница.

- **low — `apps/web/lib/flora_api_proxy.ts:530-534`** — ключ BFF-лимитера epoch-check берётся из клиентского `x-real-ip`, иначе из **первого** элемента `x-forwarded-for`, тогда как в flora-api пересылается **последний** хоп (`:249-256`). — При прямом доступе к Next.js (без nginx, перезаписывающего заголовки) лимит обходится подстановкой уникального значения на запрос; рассогласование «первый/последний хоп» делает поведение лимита непредсказуемым. Лимитер flora-api не затронут — там trusted-proxy резолвер.

- **info — `apps/web/lib/flora_api_proxy.ts:583-588` вместе с `:269-277`** — гейт «Authentication required» в `proxyFscpEpochCheck` удовлетворяется подъёмом HttpOnly media-access cookie в `Authorization: Bearer`. — Это не дыра (решает flora-api), но гейт проверяет наличие заголовка, а не валидность доступа, и тесты подтверждают 401 только для варианта без `Authorization`, не для cookie-lift пути; название гейта завышает то, что он реально обеспечивает.

## 4. Перенесённое из реестра известных проблем (не новое, но отсутствует в досье)

Оба пункта — открытые строки [`../known/security.md`](../known/security.md); досье §1/§2 их не упоминает, из-за чего строка 6 и вопрос #1 читаются оптимистичнее факта.

- **known (`web-auth-tokens-localstorage`)** — `apps/web/lib/session_store.ts:8-9,205-208,326-341` хранит access-токен в `localStorage` (`refresh` там только маркер `http-only`, реальный refresh — HttpOnly cookie). [`../security/token_lifecycle.md`](../security/token_lifecycle.md) §2 прямо запрещает `localStorage`/`sessionStorage` для access/refresh; клиент шлёт его как Bearer (`packages/flora_client_core/src/api/client.ts:64,288`). Влияет на формулировку вопроса #1.
- **known (`web-csp-unsafe-inline`)** — `apps/web/next.config.ts:64-65` разрешает `'unsafe-inline'`/`'unsafe-eval'` в `script-src` и `'unsafe-inline'` в `style-src`; `apps/web/lib/csp.test.ts:42-43` закрепляет это ассертами, поэтому ужесточение CSP потребует правки теста. Именно это делает строку 6 PARTIAL, а не CONFIRMED.

## 5. Подписи остаются за людьми

Таблица §3 в [`p2_security_signoff.md`](p2_security_signoff.md) **не заполнена и не может быть заполнена агентом**. Этот документ — ревизия доказательств, а не sign-off. Формально требуются:

- **security reviewer** — P2-S1 (contracts/epoch), P2-S3 (BFF/session/CSRF/CSP), P2-F (crypto/FSM parity), включая решения по §2 #1–#8 в записанной или изменённой формулировке и по находке N1;
- **FSCP owner** — P2-S1 epoch-семантика (§2 #3, #4) и P2-F (parity, purity, заморозка векторов, `ReviewV1.tuple`);
- **web lead** — P2-S3 (CSRF/session/CSP, §2 #1, #2, #7) и судьба двух known-строк из §4.

Ни одна человеческая подпись этим документом не подтверждается и не подразумевается.

## 6. Журнал прогонов

| Команда | Результат |
| --- | --- |
| `cargo test -p flora-auth` | 96 + 8 + 19 + 7 passed, 0 failed |
| `cargo test -p flora-messaging` | 68 + 7 + 2 passed, 0 failed |
| `cargo test -p flora-api --test listener_partition` | 5 passed, 0 failed |
| `cargo test -p flora-contracts-schema` | 8 + 8 + 2 + 10 + 4 + 2 + 10 + 5 passed, 0 failed |
| `cargo test -p fscp-client` | 345 passed, 0 failed |
| `cargo test -p fscp-crypto -p fscp-core` | 48 + 48 (+2) passed, 0 failed |
| `cargo test -p flora-client-fscp` | 31 + 7 + 8 + 9 + 18 + 21 + 16 = 110 passed, 0 failed |
| `node tools/check_fscp_purity.mjs` | 3 crates, 59 files scanned, 0 violations |
| `sha256sum documents/test-vectors/*.json` | 9/9 совпали с §3 `p2_f2_parity_review.md` |
| `cargo tree -i chrono --workspace` | пусто (пакет отсутствует в графе) |
| `cargo deny check` | advisories ok, bans ok, licenses ok, sources ok |
| `npm --prefix apps/web run test` | 154 tests, 154 pass, 0 fail |
| `npm audit --omit=dev` (apps/web) | 0 vulnerabilities |
| `npm audit --omit=dev` (apps/gov) | 0 vulnerabilities |
| `node -p require(next/package.json).version` (Web / Gov) | `16.4.6` / `16.4.6` |
| `node tools/check_client_web_features.mjs` | 3 профиля, no `wasm-entry` |
| `node tools/doc_lint.mjs` | после добавления этого файла — чисто |
