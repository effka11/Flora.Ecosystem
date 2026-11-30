# FCS2-4c-wiring — Organizer v2 route tests и surface-readiness matrix

**Статус:** wiring substep `FCS2-4c-wiring`. Wire, серверные правила §13 и client verify не
менялись: добавлены HTTP route-тесты v2-ветки, env-gated PG suite для CAS и эта матрица.
**Дата:** 2026-11-30.
**Задачи плана:** [`FCS2-4c`](implementation_plan.md) — `4c-organizer` закрыт, `4c-wiring` —
этот substep, `4c-franking` — post-G2.
**Решения:** D15 (активация только на G2), D16 (franking off/optional на G2), D19 (`FCS2-7a` —
release branch, merge на G2), D68 (franking v2 post-G2); [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md)
§2/§5. Норматив: [`fscp_v2.md`](../security/fscp_v2.md) §13 (organizer v2), §16 (ошибки), §17
(векторы).

## 0. Итог

| Проверка | Результат |
| --- | --- |
| Organizer v2 HTTP route-тесты | 8 кейсов `400`/`503` + v1-dispatch, без БД (`PgPool::connect_lazy`) |
| Organizer v2 CAS route-тесты | `204`/`409` (4 формы конфликта) на реальном `OrganizerRepo`, env-gated PG |
| Default-профиль | v1-путь не изменён; `fscporg2:` отклоняется v1-валидатором (`400`), в хранилище не попадает; lib-тестов 9 |
| `fcs2`-профиль | lib-тестов 27; PG suite 2 (skip без `FLORA_FCS2_PG=1`) |
| Маршруты удалены/ослаблены | нет; route table organizer не менялась |
| Organizer surfaces, требующие feature-disable на cutover | нет — organizer v2 готов (G1/G2); v1-запись удаляется кодом `FCS2-7a` |
| Franking v2 | post-G2 (D68); G1/G2 — disable-only evidence из [`fcs2_4b_evidence.md`](fcs2_4b_evidence.md) |
| Sign-off | не заявляется: audit/canary/operator/G1-G2 — human wait-state (§4) |

## 1. Поверхности и монтирование

Модуль organizer (`products/flora_social/crates/modules/flora_chat_organizer/src/http/mod.rs`)
монтируется продуктом `flora_social` при `ChatOrganizer:ServeNative=true` и наличии `PgPool`
(`flora_social/src/lib.rs` `chat_organizer_router`). Путь и методы одинаковы в обоих профилях;
`fcs2` меняет только то, какой валидатор обрабатывает `fscporg2:`.

### 1.1. Organizer

| Поверхность | Wire | `default` | `fcs2` | Состояние на G2 | Чем доказано |
| --- | --- | --- | --- | --- | --- |
| `GET /api/chat-organizer` | opaque, любой | смонтирован | смонтирован | смонтирован; сервер wire не расшифровывает | `cas_accepts_stored_plus_one_and_conflicts_otherwise` (GET `200` после `204`, `revision`/`wire` byte-exact), `rejected_write_leaves_the_store_empty` (GET `404`) |
| `PUT/POST /api/chat-organizer`, `fscporg1:` | v1 `fscporg1:` | v1-валидатор + v1-подпись | тот же v1-путь | v1-запись удаляется кодом `FCS2-7a` (merge на G2, D19) | `v1_wire_keeps_the_v1_path` (v2-валидатор не вызывается), `rejected_write_leaves_the_store_empty` |
| `PUT/POST /api/chat-organizer`, `fscporg2:` | §13 organizer v2 | отклоняется v1-валидатором (`400`), в хранилище не попадает | §13-валидатор + `stored + 1` CAS | активна | `v2_wire_is_refused_by_the_v1_validator` (default), `v2_route_tests::*` и PG suite (fcs2) |
| `fscporg2:` без registry (Messaging не скомпонован / нет primary epoch) | §13 | — | `503`, fail-closed | `503` до появления registry | `missing_registry_fails_closed_with_503` (noop-порт и `None`) |
| Body limit | — | 256 KiB | 512 KiB | без изменений | `ORGANIZER_BODY_LIMIT` (константа модуля) |

`fscporg2:` поддержан только в сборке с `feature = "fcs2"`. В default-профиле v1-валидатор
сначала требует префикс `fscporg1:` и отвечает `400`; v2-wire не сохраняется ни как v2, ни как v1.

### 1.2. Franking — owner `flora-messaging`, post-G2

| Поверхность | Состояние в G1/G2 | Чем доказано |
| --- | --- | --- |
| v1 `GET /api/messaging/franking/server-key`, `POST /reports`, `GET /reports/{uuid}`, `POST /reports/{uuid}/wraps`, `GET /queue`, `POST /reports/{uuid}/claim`, `POST /release`, `GET /disclosure` | не изменены, остаются до `FCS2-7a` | `cargo test -p flora-messaging --test fcs2_4b_evidence`; `http::account_block` franking-исключение |
| v2 registry server keys (`serverKeyId`, hybrid Ed25519+ML-DSA-65, transparency log, rotation overlap) | не реализовано; `GET .../server-key` — v1 endpoint | `cargo test -p flora-messaging --test fcs2_4b_evidence` (`no_franking_v2_receipt_or_server_key_symbols_in_v2_sources`) |
| v2 receipt/disclosure vectors | отсутствуют в G1/G2 | тот же прогон; `documents/test-vectors` без `fscp_v2_franking*` |
| `emitFrankTag` | off в production-вызовах; untagged send принимается | `emit_frank_tag_stays_off_in_production_callers`, `untagged_v2_golden_is_accepted_with_emit_frank_tag_off` |

Активация franking (floor/три ступени) — post-G2, отдельное решение владельца; этот документ её
не закрывает.

### 1.3. Границы этого substep

- Groups v2 (D17) — [`fcs2_4b_evidence.md`](fcs2_4b_evidence.md); media/preview (`4a`) и
  messaging send validator (`3a-2`/`5a`) в этот change set не входят.
- Client-side organizer verify (`fscp_client::v2::organizer`) уже реализован в `4c-organizer`;
  его прогон — `cargo test -p fscp-client --features fcs2 organizer`. Web/mobile проводка —
  `FCS2-5a`/`FCS2-5b`.

## 2. Route case matrix — `POST /api/chat-organizer`

Все кейсы идут через настоящий `http::router` (JWT-пользователь — `Extension<CurrentUser>`,
`tower::ServiceExt::oneshot`). Кейсы без записи используют lazy-pool; кейсы с записью — реальный
`OrganizerRepo` в PG suite.

| # | Кейс | Ожидание | Тест |
| --- | --- | --- | --- |
| 1 | golden `fscporg2:` + совпадающий registry snapshot + `stored = 2`, envelope `revision = 3` | `204`, GET отдаёт `revision 3` и тот же wire | PG `cas_accepts_stored_plus_one_and_conflicts_otherwise` |
| 2 | повтор того же wire после `204` (`stored = 3`) | `409` `expected 4, have 3` | PG, там же |
| 3 | строки нет (`stored = 0`) | `409` `expected 1, have 3` | PG, там же |
| 4 | `stored = 1` (пропуск значения) | `409` `expected 2, have 3` | PG, там же |
| 5 | `stored = 3` (равно хранимой) | `409` | PG, там же |
| 6 | `ownerUserUuid` другого пользователя | `400` `ownerUserUuid does not match` | `http::v2_route_tests::foreign_owner_is_rejected_before_the_registry` |
| 7 | `keyEpochId` не текущая primary | `400` `keyEpochId is not the current primary epoch` | `epoch_must_be_the_current_primary` |
| 8 | `recipients[]` не равен активному набору | `400` `recipients are not the active owner devices` | `recipient_set_must_equal_the_active_device_set` |
| 9 | `senderSigningPublicKey` не ключ registry | `400` `senderSigningPublicKey is not an active device key` | `signer_must_be_an_active_registry_key` |
| 10 | подмена подписи (golden negative) | `400` `signature verification failed` | `tampered_signature_is_rejected` |
| 11 | структурный negative §13 (`ephemeralPublicKey 31 B`) | `400` `fscporg2 wire rejected: key_length` | `structural_negative_is_a_bad_request` |
| 12 | registry не скомпонован / нет primary epoch | `503` | `missing_registry_fails_closed_with_503` |
| 13 | `fscporg1:` wire | v1-путь: `400` от v1-валидатора, v2-registry не вызывается | `v1_wire_keeps_the_v1_path` |
| 14 | `fscporg2:` wire в default-профиле | `400` от v1-валидатора (prefix), записи нет | `v2_wire_default_profile_tests::v2_wire_is_refused_by_the_v1_validator` |
| 15 | невалидная v1-запись на реальном сторе | `400`, GET → `404` (записи нет) | PG `rejected_write_leaves_the_store_empty` |

Структурные негативы §13 целиком (15 harness-кейсов) проверяются на уровне сервиса:
`application::organizer_v2::tests::structural_rules_are_reported_with_their_label`; HTTP-маппинг
`Malformed → 400` закреплён кейсом 11.

## 3. Что отключено на cutover

| Поверхность | Cutover-состояние | Механизм |
| --- | --- | --- |
| Organizer v2 (`fscporg2:` write) | активна | `feature = "fcs2"` + registry-порт; отдельных disable-флагов не добавлено |
| Organizer v1 (`fscporg1:` write) | удаляется | код `FCS2-7a` (release branch `fcs2-cutover`, merge на G2; runtime-флаг возврата v1 не вводится, D15) |
| Organizer read | активна | opaque wire в обоих профилях |
| Franking v2 receipt/server keys/disclosure | отсутствует | D68: реализация post-G2; в G1/G2 только disable-only evidence |
| Franking v1 routes | остаются до `FCS2-7a` | не трогались в этом substep |
| Groups v2 | отсутствует, v1 group surface — до `FCS2-7a` | D17; [`fcs2_4b_evidence.md`](fcs2_4b_evidence.md) §4.1 (disable switch — G2 prerequisite) |

Маршрут organizer не удалён и не переставлен: `GET/PUT/POST /api/chat-organizer` регистрируются
одной строкой route table; `fcs2` добавляет только ветку валидатора внутри `OrganizerService::put`.

## 4. Human wait-states (не закрыто, sign-off не заявляется)

| Пункт | Владелец/условие | Состояние |
| --- | --- | --- |
| Franking activation (floor/три ступени) | post-G2, отдельное решение; дата не назначена | wait-state |
| External audit | D51, `FCS2-7b` | wait-state |
| Canary (числовые пороги/abort) | D50, `FCS2-7b` | wait-state |
| Operator evidence (group data) | D52, `FCS2-7b` | wait-state |
| `FCS2-G1`/`FCS2-G2` sign-off | владелец плана | открыт |
| PG suite прогон на CI | job `fscp_v2_pg`-соседний шаг (добавлен) | локально skip: PostgreSQL на машине недоступен |

Этот документ фиксирует техническое состояние поверхностей; решения о cutover и активации
принимает человек.

## 5. Definition of done — прогнанные проверки

| Команда | Результат |
| --- | --- |
| `cargo fmt -p flora-chat-organizer -- --check` | green |
| `CARGO_INCREMENTAL=0 cargo clippy -p flora-chat-organizer -p flora-chat-organizer-contracts --all-targets --features fcs2 -- -D warnings` | green |
| `CARGO_INCREMENTAL=0 cargo test -p flora-chat-organizer` | 9 passed; PG target 0 tests (`cfg(feature = "fcs2")`); doctests 0 |
| `CARGO_INCREMENTAL=0 cargo test -p flora-chat-organizer --features fcs2` | lib 27 passed; `organizer_v2_routes_pg` 2 passed (skip без `FLORA_FCS2_PG=1`); doctests 0 |
| `cargo test -p flora-chat-organizer --features fcs2 --test organizer_v2_routes_pg -- --nocapture --test-threads=1` | `skip: set FLORA_FCS2_PG=1` для обоих тестов (локально PostgreSQL нет) |
| `node tools/check_path_names.mjs` | green |
| `node tools/doc_lint.mjs` | green |
| `pwsh ./tools/validate_architecture_rust.ps1` | `Rust architecture validation passed (79 crates)` |

## 6. Residuals / что не проверено

- PG suite локально не исполнялась: TCP `localhost:5432` закрыт, Docker daemon не запущен. Шаг CI
  добавлен (`.github/workflows/ci.yml`, после миграций и bootstrap) и запускает весь пакет с
  `--features fcs2`, поэтому вместе с PG suite идут и HTTP route-тесты.
- Адаптер `OrganizerDeviceRegistryPort` в `flora-messaging` (чтение v2 device tables) имеет только
  unit-уровень; его PG-тест остаётся residual (вне write zone этого substep).
- Registry в PG suite — тестовый порт по harness golden; production-порт не рефакторился.
- Client verify organizer в этом substep не перепроверялся (тесты `4c-organizer`); web/mobile
  проводка — `FCS2-5a`/`FCS2-5b`.
- `4c-franking` не начат: post-G2 (D68).

## Связь

- [`fscp_v2.md`](../security/fscp_v2.md) §13/§16/§17.
- [`groups_and_organizer.md`](../security/groups_and_organizer.md) — v1 organizer surface.
- [`fcs2_decision_record.md`](fcs2_decision_record.md) D15/D16/D17/D19/D68.
- [`implementation_plan.md`](implementation_plan.md) §10A (`FCS2-4c`, `FCS2-5a`, `FCS2-7a`, G1/G2).
- [`fcs2_4b_evidence.md`](fcs2_4b_evidence.md) — groups v2 / franking disable-only evidence.
- [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md) — cutover-модель.
