# CI scope record (P0-E4)

**Статус:** P0-E4 record (`documents/plan/implementation_plan.md` §3.3); draft для подтверждения architect + CI owner; **unsigned**.

**Область:** что уже есть в CI, что входит в P0-E4 (feature-matrix CI, auth adversarial suite, Next.js maintenance owner/SLA, `doc-lint` numeric/cross-doc) и каким item-ом это закрывается. Значения SLA и пороги здесь не выдумываются: они остаются за P0-D6/item 39.

**Нормативная база:** [`implementation_plan.md`](implementation_plan.md) §3.3 (P0-E4), §4 (P1-5/P1-7/P1-8/P1-10), §5.1 (P2-S3); [`w0a_decision_record.md`](w0a_decision_record.md) items 13 и 39; [`agents.md`](../../agents.md) «Команды».

## 1. Существующий CI (факт на 2026-12-12)

Единственный workflow — [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml).

| Job | Что запускает |
| --- | --- |
| `architecture` | `./tools/validate_architecture_rust.ps1` + `-SelfTest` |
| `architecture-docs` | `python3 tools/architecture_docs.py --check` + `--self-test` |
| `doc-lint` | `node tools/doc_lint.mjs` + `--self-test` + `node --test tools/doc_lint.test.mjs` |
| `ts-allowlist` | `node tools/ts_allowlist.mjs --job ts-allowlist` |
| `js-allowlist` | `node tools/ts_allowlist.mjs --job js-allowlist` |
| `native-bridge-allowlist` | `node tools/ts_allowlist.mjs --job native-bridge-allowlist` |
| `ts-import-boundary` | `node tools/ts_allowlist.mjs --job ts-import-boundary` + `--job loc-ratchet` |
| `contract-schema` | `cargo run -p flora-contracts-schema --locked -- check` |
| `shell-contract` | `cargo run -p flora-contracts-schema --locked -- generate --check` |
| `contract-parity` | `cargo test -p flora-contracts-schema -p fscp-contracts --locked` (consumer parity — P2-S2) |
| `client-state` | `cargo test -p flora-client-api-contracts -p flora-client-state -p flora-client --locked` |
| `fscp-legacy-import` | `cargo test -p flora-client-fscp-state --locked`; driver fixtures `node --import tsx --test` в `apps/web` |
| `feature-matrix` | `rustup target add wasm32-unknown-unknown`; `node tools/check_client_web_features.mjs` (3 profile builds); `node --test tools/check_client_web_features.test.mjs` |
| `fscp-purity` | `node tools/check_fscp_purity.mjs` + `--self-test` |
| `ts` | `npm ci`; `npm run ci` (= `doc:lint` + `check:paths` + `check:chat-fscp` + `typecheck` + `lint` + `test` по workspaces); `npm run test --workspace=@flora/mobile` |
| `supply-chain` | `npm run test:slopsquat` |
| `web` | `npm ci`; `npm run typecheck`; `npm --prefix apps/web test`; `npm --prefix apps/web run lint` |
| `gov` | `npm ci`; `npm run typecheck`; `npm run lint`; `npm --prefix apps/gov test` |
| `rust` | `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; сборки/тесты workspace; `cargo test --workspace --locked` |
| `fgce` | wasm build `fgce-wasm`; `npm run typecheck && npm test`; `./scripts/check_standalone.ps1`; `./tools/validate_architecture_rust.ps1` |
| `fep-wasm` | `cargo check -p flora-economy-crypto -p flora-economy-wasm --target wasm32-unknown-unknown` |
| `fgp-wasm` | `cargo check -p flora-governance-crypto --target wasm32-unknown-unknown` |
| `codecs-frc` | `cargo check` FRC-крейтов под wasm; `cargo test -p frc-i-integration` |
| `trellis` | `cargo test -p flora-trellis --locked`; `node tools/trellis/cli.mjs --job coverage` + `--job validate` + `--job drift` + `--job coverage --self-test`; `node --test tools/trellis/cli.test.mjs` |

Отдельный workflow [`security_audit.yml`](../../.github/workflows/security_audit.yml) — weekly + `workflow_dispatch`, jobs `web-audit`/`gov-audit` (`npm audit --audit-level=high --omit=dev`). Он **не merge gate** и в required contexts не входит: сейчас красный из-за pre-existing critical Next.js CVE; разблокировка — патч Next.js (owner web + security).

Локальные команды — `agents.md` «Команды»: `npm run typecheck`, `npm run lint`, `npm run test`, `npm run ci`, `npm run test:slopsquat`, `cargo fmt/clippy/test`, `cargo deny check`, `pwsh ./tools/validate_architecture_rust.ps1`.

## 2. P0-E4 scope items

| Область | Состояние сегодня | Где | Закрывающий item | Gate / evidence | Примечание |
| --- | --- | --- | --- | --- | --- |
| feature-matrix CI (`core`/`fscp`/`chat`; с P5-3 — ровно один route-group `wasm-entry`) | **есть job `feature-matrix`** | `tools/check_client_web_features.mjs` | P1-5 + P1-10 + P5-3 | 3 profile builds; exact feature map; exact entry set (`apps/social_web/wasm_entry`), cdylib/features/deps contract | `chat` — W7b2a2 |
| auth adversarial suite | **нет** | — | P2-S3 (gate W2b1) | cookies/CSRF; refresh rotation + reuse detection; `jti` idempotency; logout revoke + `Clear-Site-Data`; stolen-refresh → 401; lock на 401/renew failure | повторный прогон перед Stage 2B (status-matrix) |
| Next.js maintenance owner/SLA | **owner назначен, значение SLA — нет** | [`next_architecture.md`](../../next_architecture.md) §9.2; item 39 | P0-D6 ратифицирует значение; P0-E4 фиксирует scope | запись owner/date + значение SLA | **значение SLA остаётся pending P0-D6**; `security-audit` показывает critical CVE до патча |
| `doc-lint` numeric/cross-doc | **есть job `doc-lint`** | `tools/doc_lint.mjs`; fixtures/tests | P1-7 + P1-10 | `node tools/doc_lint.mjs`; `--self-test`; `node --test tools/doc_lint.test.mjs` | numeric TTL + `W2c1b`/path rules green на корпусе |
| `contract-schema` / `contract-parity` | **есть jobs `contract-schema`, `contract-parity`** | `tools/flora-contracts-schema`; `artifacts/contracts` | P1-1 + P1-10 | `check`; `generate --check`; contract tests | consumer parity — P2-S2 |
| `shell-contract` schema-diff + stub | **есть job `shell-contract`** | `artifacts/contracts/shell`; generated `apps/_shared/server/schema` | P1-6 + P1-10 | `generate --check`; green/red fixtures | final schema — P4-2a после P0-D10/P0-D11 |
| `budget` job (absolute + baseline × 1.10) | **нет; заблокирован** | — | P1-10 (wiring) | red fixture | baseline rows 1–29 не измерены (P0-B2); фейковый гейт не создавался |
| `apps/web`/`apps/gov` typecheck/lint/test/audit | **typecheck/lint/test есть; audit — отдельный scheduled workflow** | `ci.yml`; `security_audit.yml` | P1-10 подтверждает red/green | `web`: typecheck + lint + test; `gov`: typecheck + lint + test; audit — weekly | audit красный из-за Next.js CVE; `apps/web` lint включён 2026-12-09 (0 errors / 154 предсуществующих warning) |
| `ts-allowlist` / `js-allowlist` / `native-bridge-allowlist` / `ts-import-boundary` + LOC ratchet | **есть 4 jobs + 5 jobs в `tools/ts_allowlist.mjs`** | `tools/ts_allowlist.mjs` + 4 baseline | P1-8 + P1-10 | `--job ...`; self-test; 48 node:test | baseline: 431 hand-written, 2 vendor, 1 bridge-exempt, 23 accepted imports |
| `architecture-docs` drift job | **есть job `architecture-docs`** | `tools/architecture_docs.py` | P1-7 + P1-10 | `--check`; `--self-test` | generated §10.1.1 + decision registry |
| `client-state` / `fscp-legacy-import` | **нет** | — | wiring в P1-10; green — P3-4/P3-6 | CI job green на P3 exit | не создавались в P1 |
| architecture validator | **есть job `architecture`** | `tools/validate_architecture_rust.ps1` | P1-8 | 60 крейтов; `-SelfTest` 11/11 | правила читаются из `tools/architecture.toml` |
| supply-chain (slopsquat) | **есть** | job `supply-chain` | — | `npm run test:slopsquat` | |
| `fcs2` profile (clippy + tests) | **шаг расширен:** базовые `fscp-core`/`fscp-crypto`/`fscp-client` + client/server крейты `flora-client-fscp`, `flora-messaging`, `flora-notifications`, `flora-chat-organizer`, `flora-client-native`, `flora-client-web`, `flora-client-ffi` + host-крейты `flora-api`, `flora-social` — 12 пакетов в clippy и test | [`ci.yml`](../../.github/workflows/ci.yml), job `rust`, step `Clippy and test FCS-2 profile` | FCS2-G1 (parts 120a, 123b) | clippy с `--features fcs2 --locked -- -D warnings` + tests с `--features fcs2 --locked` | локальный прогон зелёный (part 123b); CI этим item-ом не прогонялся. Вне шага остаются env-gated и не меняются: FFI cross-build (Android NDK/iOS), wasm budgets, PostgreSQL-сьюты, browser E2E |
| Client trellis gates (`trellis:validate`/`coverage`/`drift`/`conformance`) | **есть job `trellis`** (G-1, waves 149c/150a) | `libs/flora_trellis`, `libs/flora_tokens`, `tools/trellis/*` | G-1 | `cargo test -p flora-trellis --locked`; `node tools/trellis/cli.mjs --job coverage`; `--job validate`; `--job drift`; `--job coverage --self-test`; `node --test tools/trellis/cli.test.mjs`; count-тест `committed_routes.json` (22/10/47) против `committed_routes.md` | coverage non-strict до G-2/G-3 (layout-файлы pending, exit 0); `--strict` — в G-4; drift сравнивает `generated/trellis.*` с SoT (EOL-нормализация, `.gitattributes` eol=lf); conformance fixtures (web Playwright, mobile Compose/XCUITest) — отдельный gate; owner design + CI; **CI-прогон не подтверждён — локальные гейты wave 149/150 acceptance** |
| `visual_parity` harness | **нет** | `tools/visual_parity/*`, `documents/plan/visual_parity.md` | G-2/G-3 | Playwright screenshots (web/Gov), device screenshots (mobile), baseline commit + hash; matrix rows | screenshots — отдельный gate; edges — `trellis:conformance`, не смешивать |

## 3. Где что гоняется

| Гейт | Локально | В CI |
| --- | --- | --- |
| Rust формат/линт/тесты | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` | job `rust` |
| Rust границы | `pwsh ./tools/validate_architecture_rust.ps1` | job `architecture` |
| TS workspaces | `npm run typecheck` / `lint` / `test` | job `ts` (`npm run ci`) |
| Документация | `node tools/doc_lint.mjs` + `--self-test` + `node --test tools/doc_lint.test.mjs` | job `doc-lint` |
| App-шеллы | `npm --prefix apps/web run lint`; `npm --prefix apps/web test`; `npm --prefix apps/gov run lint`; `npm --prefix apps/gov test` | jobs `web`, `gov` |
| wasm-таргеты продуктов | `cargo check -p <crate> --target wasm32-unknown-unknown` | jobs `fep-wasm`, `fgp-wasm`, `codecs-frc`, `fgce` |
| Contracts / SoT | `cargo run -p flora-contracts-schema -- check`; `generate --check` | jobs `contract-schema`, `shell-contract`, `contract-parity` |
| Generated docs / allowlists / purity | `python tools/architecture_docs.py --check`; `node tools/ts_allowlist.mjs --check`; `node tools/check_fscp_purity.mjs` | jobs `architecture-docs`, allowlist jobs, `fscp-purity` |
| Security audit (non-blocking) | `npm --prefix apps/web audit --audit-level=high --omit=dev` | `security_audit.yml` (schedule/dispatch) |

## 4. Открытые решения

| Решение | Владелец | Item |
| --- | --- | --- |
| Значение Next.js maintenance SLA | web + security | P0-D6 / item 39 |
| Точный scope auth adversarial suite (набор кейсов и фикстур) | security | P2-S3 |
| Точный список crates/profiles для feature-matrix | Flora.Client owner + CI owner | P1-5 |
| `budget` job wiring (absolute + baseline × 1.10) | perf/CI + architect | P1-10, после P0-B2 |
| Патч Next.js CVE (audit red) + SLA | web + security | P0-D6 / отдельная security-задача |

2026-12-09 (wave 124a): lint для `apps/web` включён в CI (шаг `Lint` в job `web`); локальный прогон — 0 errors / 154 предсуществующих warning. Остальные решения таблицы открыты.

2026-12-10 (wave 126a): расширение root workspaces на `apps/web`/`apps/gov`/`products/fgce` отклонено — у каждого собственный `package-lock.json` и `node_modules`, корневой `npm ci` их зависимости не ставит; покрытие приложений в CI остаётся через jobs `web`/`gov`, fgce — через job `fgce`, локальный `npm run ci` остаётся workspaces-only by design. В test-список `apps/web` добавлен `app/(dashboard)/messages/group_api_map.test.ts` (существовал, но не запускался).

## 5. Non-goals

- Никакие workflow-файлы этим item-ом не меняются: P0-E4 фиксирует scope, реализация — P1-5/P1-7/P1-8/P1-10 и P2-S3.
- Пороговые значения бюджетов не назначаются здесь: единственный источник — [`budgets.md`](../perf/budgets.md) и [`baseline_capture.md`](../perf/baseline_capture.md).
