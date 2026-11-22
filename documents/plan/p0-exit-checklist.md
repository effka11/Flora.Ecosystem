# P0 exit dossier — что осталось до старта P1

**Назначение:** один лист, по которому закрывается `P0 decision-side exit` ([`implementation-plan.md`](implementation-plan.md) §3.4). Слева — пункт гейта, справа — состояние, evidence и точное действие. Агентская часть закрыта; ниже собрано только то, что требует человека, и порядок действий.

**Дата сборки:** 2026-11-16. **Статус документа:** рабочий чек-лист (не нормативный, не подпись).

## 0. Технический baseline (снят агентом)

Единица отсчёта для всех волн P1: любая новая поломка = отличие от этих чисел.

| Гейт | Результат |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo test --workspace --locked` | **153** набора, **1297** passed, 0 failed, 7 ignored |
| `cargo deny check` | advisories ok, bans ok, licenses ok, sources ok |
| `npm run ci` (doc-lint + typecheck + lint + test по workspaces) | pass |
| `npm --prefix apps/Web test` | 130 passed, 0 failed |
| `npm --prefix apps/Gov test` | 68 passed, 0 failed |
| `pwsh ./tools/validate-architecture-rust.ps1` | pass, 53 крейта |
| `node tools/doc-lint.mjs` | 111 файлов, 0 битых ссылок |

**Замечание по первому прогону clippy:** первая попытка упала на `flora-verification` (неразрешённые `infrastructure::repo`, `application::smtp::*`). Повторный прогон этого крейта и затем всего workspace — pass. Причина — устаревший инкрементальный target после коммита `9d8f048` (lowercase root/dirs), не дефект кода. Если ошибка вернётся после смены регистра путей — прогнать `cargo clean -p flora-verification`.

## 1. Пункты P0 exit, закрываемые агентом (готово)

| Пункт | Evidence |
| --- | --- |
| P0-E1 execution plan record (per-task review-owner) | [`execution-record.md`](execution-record.md) — 77 ID, ID-set сверка 77/77 |
| P0-E4 CI scope record | [`ci-scope.md`](ci-scope.md) — 10 jobs, 13 областей, 4 открытых решения |
| P0-E5 `tools/architecture.toml` (schema/owner, decision IDs, `state_kinds`) | [`tools/architecture.toml`](../../tools/architecture.toml) + [`architecture.schema.md`](../../tools/architecture.schema.md) |
| P0-E6 scaffold plan | [`w0b-scaffold-plan.md`](w0b-scaffold-plan.md) |
| P0-B3 baseline new-artifact rows (4–11, 13, 16, 22–27) | [`baseline-capture.md`](../perf/baseline-capture.md) §2 |
| P0-B1/B2 measurement tooling | [`baseline-protocol.md`](../perf/baseline-protocol.md), [`tools/baseline`](../../tools/baseline/README.md) — браузерный путь проверен на loopback (INP 120 ms / TBT 70 ms / CDP 150 ms) |
| P0-D7 source-doc sync (содержание) | split `W2c1b` в `next-architecture.md`/`architecture.md`/`transition.md`/`committed-routes.md`/`pre-execution-decisions.md`/`stage2b-rust-ui.md`/`legacy-state-migration.md`; Bearer→DPoP в `signed-urls.md`; errata W0a item 14 |
| P0-D10/D11 drafts | [`form-token-contract-draft.md`](../security/form-token-contract-draft.md) |
| P0-B6 draft | [`key-backup-rpo-draft.md`](../security/key-backup-rpo-draft.md) |
| P0-D1/D2/D3/D6/D8/D13 drafts | [`p0-decision-drafts.md`](p0-decision-drafts.md) |
| validator | pass, 53 крейта |
| choices 40–43 | `w0a-decision-record.md` §7 (2026-11-15) |

## 2. Пункты P0 exit, требующие человека (блокируют P1)

Порядок — рекомендуемая последовательность: каждый шаг разблокирует следующий.

| # | Шаг | Кто | Что сделать физически | Evidence закрытия |
| --- | --- | --- | --- | --- |
| 1 | Именные подписи W0a §4 | architect + security | вписать имя/дату в `w0a-decision-record.md` §4 | §4 без «pending» |
| 2 | Item 30: ADR-09/10/11–15 | architect + security | по [`p0-decision-drafts.md`](p0-decision-drafts.md) §1: ADR-10/11/14 — accepted 2026-11-22 (content); ADR-09/12/13/15 — accept/waive; запись через record-owner | запись с owner/date + `status-matrix.md` без дрейфа |
| 3 | ADR-04 | design + web | accept/waive до `W6b` | запись с owner/date |
| 4 | P0-D13: fallback window + дата `W2c1b-security` | FSCP + security | заполнить поля в `p0-decision-drafts.md` §4 | запись в W0a record; ссылки из `P3-G`/`P6-3a` |
| 5 | P0-D6: ratify items 35–39 + Next.js SLA | architect + security + web | заполнить таблицу `p0-decision-drafts.md` §2 (SLA-значение — решение) | owner/date по каждому item |
| 6 | P0-D5: три нормативных sign-off | FSCP + client lead + security + media | сначала записать errata §5 в `legacy-state-migration.md`, затем подписи в `p0-decision-drafts.md` §5 | таблица §5 заполнена; `signed-urls.md` — после шага 2 (ADR-10) |
| 7 | P0-B6: cadence/RPO | FSCP + security | выбрать cadence и три значения RPO из `key-backup-rpo-draft.md` §2–§3 | запись в W0a record + `client-state-envelope.md` §6 |
| 8 | P0-B2/B4/B5: baseline строк 1–29 | perf/CI, web lead, architect, security | прогон `baseline`-workflow (reference-профили) → числа; absolute 12/13/27 — web lead; подпись | `baseline-capture.md` заполнен и подписан; `Report hash` есть |
| 9 | P0-E3: spike note | web + mobile lead | Leptos (ADR-23 записан) + CSS/TT proof; Mobile Compose/SwiftUI + FFI — нужен macOS/Xcode и устройство | spike note с owner/date |
| 10 | P0-D7: sign-off документации | web + FSCP + architect | подписать diff синхронизации | подписи в W0a record |
| 11 | P0-D8: items 12/22 | architect + mobile lead | подтвердить draft из `p0-decision-drafts.md` §3 | записи с owner/date |

После шагов 1–11 — `P0 decision-side exit` закрыт, и первый коммит P1 — `P1-9` (`apps/_shared/{server,ui}`), порядок в [`w0b-scaffold-plan.md`](w0b-scaffold-plan.md) §3.

## 3. Что не блокирует P1, но висит на P0

| Пункт | Когда нужно | Состояние |
| --- | --- | --- |
| P0-D9 (W0a item 4 closure/waiver) | до `P6-1` / Tier 1 rollout | residual, owner web + security |
| P0-D10/P0-D11 (form trust, form-token contract) | до `P4-2a`/`P4-2b` | drafts готовы, решения за security + web |
| item 5 (Gov Tier 1) | старт `W8` | owner Gov lead |
| item 14 (`apps/_shared` split) | первый коммит P1 | errata записана (W0a §8) |
| item 28 (chat wasm budget) | измерение — `P4-1b`/`W6b` | измерение отложено |
| Redis HA / messaging-origin / media-origin provisioning | до `P4-2b` / `P6-2` / `P4-4` | infrastructure + security |

## 4. Что агенту делать после закрытия шагов 1–11

1. Перемаршрутизировать P1-1…P1-10 на free-тир (`## Model routing`).
2. Волна 1: `P1-9` (scaffold `apps/_shared/{server,ui}`) → гейт: `cargo metadata`, doc-lint, validator, отсутствие `wasm-entry`.
3. Далее по порядку из [`w0b-scaffold-plan.md`](w0b-scaffold-plan.md) §3: `P1-1` → `P1-2` → `P1-3` → `P1-4` → `P1-5` → `P1-6` → `P1-7` → `P1-8` → `P1-10`.
4. Каждая волна сверяется с baseline §0: число тестов растёт, warning-сет не меняется, новые падения — регресс.

## 5. Ограничение по окружению

`spawn_agent` не принимает free-слаг `deepseek-flash-free` (доступны только `opencode/go/*`), поэтому волны исполняются в основном треде на free-модели. Если нужен параллельный запуск субагентов — потребуется slug free-тира, доступный раннеру.
