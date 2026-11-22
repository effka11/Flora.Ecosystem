# CI scope record (P0-E4)

**Статус:** P0-E4 record (`documents/plan/implementation-plan.md` §3.3); draft для подтверждения architect + CI owner; **unsigned**.

**Область:** что уже есть в CI, что входит в P0-E4 (feature-matrix CI, auth adversarial suite, Next.js maintenance owner/SLA, `doc-lint` numeric/cross-doc) и каким item-ом это закрывается. Значения SLA и пороги здесь не выдумываются: они остаются за P0-D6/item 39.

**Нормативная база:** [`implementation-plan.md`](implementation-plan.md) §3.3 (P0-E4), §4 (P1-5/P1-7/P1-8/P1-10), §5.1 (P2-S3); [`w0a-decision-record.md`](w0a-decision-record.md) items 13 и 39; [`AGENTS.md`](../../AGENTS.md) «Команды».

## 1. Существующий CI (факт на 2026-11-16)

Единственный workflow — [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml).

| Job | Что запускает |
| --- | --- |
| `architecture` | `./tools/validate-architecture-rust.ps1` + `-SelfTest` |
| `architecture-docs` | `python3 tools/architecture_docs.py --check` + `--self-test` |
| `doc-lint` | `node tools/doc-lint.mjs` + `--self-test` + `node --test tools/doc-lint.test.mjs` |
| `ts-allowlist` | `node tools/ts-allowlist.mjs --job ts-allowlist` |
| `js-allowlist` | `node tools/ts-allowlist.mjs --job js-allowlist` |
| `native-bridge-allowlist` | `node tools/ts-allowlist.mjs --job native-bridge-allowlist` |
| `ts-import-boundary` | `node tools/ts-allowlist.mjs --job ts-import-boundary` + `--job loc-ratchet` |
| `contract-schema` | `cargo run -p flora-contracts-schema --locked -- check` |
| `shell-contract` | `cargo run -p flora-contracts-schema --locked -- generate --check` |
| `contract-parity` | `cargo test -p flora-contracts-schema -p fscp-contracts --locked` (consumer parity — P2-S2) |
| `feature-matrix` | `node tools/check-client-web-features.mjs` (3 profile builds) |
| `fscp-purity` | `node tools/check-fscp-purity.mjs` + `--self-test` |
| `ts` | `npm ci`; `npm run ci` (= `doc:lint` + `typecheck` + `lint` + `test` по workspaces); `npm run test --workspace=@flora/mobile` |
| `supply-chain` | `npm run test:slopsquat` |
| `web` | `npm ci`; `npm run typecheck`; `npm --prefix apps/Web test` (**`npm run lint` для `apps/Web` закомментирован**) |
| `gov` | `npm ci`; `npm run typecheck`; `npm run lint`; `npm --prefix apps/Gov test` |
| `rust` | `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; сборки/тесты workspace; `cargo test --workspace --locked` |
| `fgce` | wasm build `fgce-wasm`; `npm run typecheck && npm test`; `./scripts/check-standalone.ps1`; `./tools/validate-architecture-rust.ps1` |
| `fep-wasm` | `cargo check -p flora-economy-crypto -p flora-economy-wasm --target wasm32-unknown-unknown` |
| `fgp-wasm` | `cargo check -p flora-governance-crypto --target wasm32-unknown-unknown` |
| `codecs-frc` | `cargo check` FRC-крейтов под wasm; `cargo test -p frc-i-integration` |

Отдельный workflow [`security-audit.yml`](../../.github/workflows/security-audit.yml) — weekly + `workflow_dispatch`, jobs `web-audit`/`gov-audit` (`npm audit --audit-level=high --omit=dev`). Он **не merge gate** и в required contexts не входит: сейчас красный из-за pre-existing critical Next.js CVE; разблокировка — патч Next.js (owner web + security).

Локальные команды — `AGENTS.md` «Команды»: `npm run typecheck`, `npm run lint`, `npm run test`, `npm run ci`, `npm run test:slopsquat`, `cargo fmt/clippy/test`, `cargo deny check`, `pwsh ./tools/validate-architecture-rust.ps1`.

## 2. P0-E4 scope items

| Область | Состояние сегодня | Где | Закрывающий item | Gate / evidence | Примечание |
| --- | --- | --- | --- | --- | --- |
| feature-matrix CI (`core`/`fscp`/`chat`; с P5-3 — ровно один route-group `wasm-entry`) | **есть job `feature-matrix`** | `tools/check-client-web-features.mjs` | P1-5 + P1-10 + P5-3 | 3 profile builds; exact feature map; exact entry set (`apps/social-web/wasm-entry`), cdylib/features/deps contract | `chat` — W7b2a2 |
| auth adversarial suite | **нет** | — | P2-S3 (gate W2b1) | cookies/CSRF; refresh rotation + reuse detection; `jti` idempotency; logout revoke + `Clear-Site-Data`; stolen-refresh → 401; lock на 401/renew failure | повторный прогон перед Stage 2B (status-matrix) |
| Next.js maintenance owner/SLA | **owner назначен, значение SLA — нет** | [`next-architecture.md`](../../next-architecture.md) §9.2; item 39 | P0-D6 ратифицирует значение; P0-E4 фиксирует scope | запись owner/date + значение SLA | **значение SLA остаётся pending P0-D6**; `security-audit` показывает critical CVE до патча |
| `doc-lint` numeric/cross-doc | **есть job `doc-lint`** | `tools/doc-lint.mjs`; fixtures/tests | P1-7 + P1-10 | `node tools/doc-lint.mjs`; `--self-test`; `node --test tools/doc-lint.test.mjs` | numeric TTL + `W2c1b`/path rules green на корпусе |
| `contract-schema` / `contract-parity` | **есть jobs `contract-schema`, `contract-parity`** | `tools/flora-contracts-schema`; `artifacts/contracts` | P1-1 + P1-10 | `check`; `generate --check`; contract tests | consumer parity — P2-S2 |
| `shell-contract` schema-diff + stub | **есть job `shell-contract`** | `artifacts/contracts/shell`; generated `apps/_shared/server/schema` | P1-6 + P1-10 | `generate --check`; green/red fixtures | final schema — P4-2a после P0-D10/P0-D11 |
| `budget` job (absolute + baseline × 1.10) | **нет; заблокирован** | — | P1-10 (wiring) | red fixture | baseline rows 1–29 не измерены (P0-B2); фейковый гейт не создавался |
| `apps/Web`/`apps/Gov` typecheck/lint/test/audit | **typecheck/test есть; audit — отдельный scheduled workflow** | `ci.yml`; `security-audit.yml` | P1-10 подтверждает red/green | `web`: typecheck + test; `gov`: typecheck + lint + test; audit — weekly | **gap:** `apps/Web` lint закомментирован; audit красный из-за Next.js CVE |
| `ts-allowlist` / `js-allowlist` / `native-bridge-allowlist` / `ts-import-boundary` + LOC ratchet | **есть 4 jobs + 5 jobs в `tools/ts-allowlist.mjs`** | `tools/ts-allowlist.mjs` + 4 baseline | P1-8 + P1-10 | `--job ...`; self-test; 48 node:test | baseline: 431 hand-written, 2 vendor, 1 bridge-exempt, 23 accepted imports |
| `architecture-docs` drift job | **есть job `architecture-docs`** | `tools/architecture_docs.py` | P1-7 + P1-10 | `--check`; `--self-test` | generated §10.1.1 + decision registry |
| `client-state` / `fscp-legacy-import` | **нет** | — | wiring в P1-10; green — P3-4/P3-6 | CI job green на P3 exit | не создавались в P1 |
| architecture validator | **есть job `architecture`** | `tools/validate-architecture-rust.ps1` | P1-8 | 60 крейтов; `-SelfTest` 11/11 | правила читаются из `tools/architecture.toml` |
| supply-chain (slopsquat) | **есть** | job `supply-chain` | — | `npm run test:slopsquat` | |

## 3. Где что гоняется

| Гейт | Локально | В CI |
| --- | --- | --- |
| Rust формат/линт/тесты | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` | job `rust` |
| Rust границы | `pwsh ./tools/validate-architecture-rust.ps1` | job `architecture` |
| TS workspaces | `npm run typecheck` / `lint` / `test` | job `ts` (`npm run ci`) |
| Документация | `node tools/doc-lint.mjs` + `--self-test` + `node --test tools/doc-lint.test.mjs` | job `doc-lint` |
| App-шеллы | `npm --prefix apps/Web test`; `npm --prefix apps/Gov test` | jobs `web`, `gov` |
| wasm-таргеты продуктов | `cargo check -p <crate> --target wasm32-unknown-unknown` | jobs `fep-wasm`, `fgp-wasm`, `codecs-frc`, `fgce` |
| Contracts / SoT | `cargo run -p flora-contracts-schema -- check`; `generate --check` | jobs `contract-schema`, `shell-contract`, `contract-parity` |
| Generated docs / allowlists / purity | `python tools/architecture_docs.py --check`; `node tools/ts-allowlist.mjs --check`; `node tools/check-fscp-purity.mjs` | jobs `architecture-docs`, allowlist jobs, `fscp-purity` |
| Security audit (non-blocking) | `npm --prefix apps/Web audit --audit-level=high --omit=dev` | `security-audit.yml` (schedule/dispatch) |

## 4. Открытые решения

| Решение | Владелец | Item |
| --- | --- | --- |
| Значение Next.js maintenance SLA | web + security | P0-D6 / item 39 |
| Точный scope auth adversarial suite (набор кейсов и фикстур) | security | P2-S3 |
| Точный список crates/profiles для feature-matrix | Flora.Client owner + CI owner | P1-5 |
| Включение lint для `apps/Web` (сейчас закомментирован) | web + CI owner | P1-10 |
| `budget` job wiring (absolute + baseline × 1.10) | perf/CI + architect | P1-10, после P0-B2 |
| Патч Next.js CVE (audit red) + SLA | web + security | P0-D6 / отдельная security-задача |

## 5. Non-goals

- Никакие workflow-файлы этим item-ом не меняются: P0-E4 фиксирует scope, реализация — P1-5/P1-7/P1-8/P1-10 и P2-S3.
- Пороговые значения бюджетов не назначаются здесь: единственный источник — [`budgets.md`](../perf/budgets.md) и [`baseline-capture.md`](../perf/baseline-capture.md).
