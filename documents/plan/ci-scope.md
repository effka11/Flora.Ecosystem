# CI scope record (P0-E4)

**Статус:** P0-E4 record (`documents/plan/implementation-plan.md` §3.3); draft для подтверждения architect + CI owner; **unsigned**.

**Область:** что уже есть в CI, что входит в P0-E4 (feature-matrix CI, auth adversarial suite, Next.js maintenance owner/SLA, `doc-lint` numeric/cross-doc) и каким item-ом это закрывается. Значения SLA и пороги здесь не выдумываются: они остаются за P0-D6/item 39.

**Нормативная база:** [`implementation-plan.md`](implementation-plan.md) §3.3 (P0-E4), §4 (P1-5/P1-7/P1-8/P1-10), §5.1 (P2-S3); [`w0a-decision-record.md`](w0a-decision-record.md) items 13 и 39; [`AGENTS.md`](../../AGENTS.md) «Команды».

## 1. Существующий CI (факт на 2026-11-16)

Единственный workflow — [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml).

| Job | Что запускает |
| --- | --- |
| `architecture` | `./tools/validate-architecture-rust.ps1` |
| `ts` | `npm ci`; `npm run ci` (= `doc:lint` + `typecheck` + `lint` + `test` по workspaces); `npm run test --workspace=@flora/mobile` |
| `supply-chain` | `npm run test:slopsquat` |
| `web` | `npm ci`; `npm run typecheck`; `npm --prefix apps/Web test` (**`npm run lint` для `apps/Web` закомментирован**) |
| `gov` | `npm ci`; `npm run typecheck`; `npm run lint`; `npm --prefix apps/Gov test` |
| `rust` | `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; сборки/тесты workspace; `cargo test --workspace --locked` |
| `fgce` | wasm build `fgce-wasm`; `npm run typecheck && npm test`; `./scripts/check-standalone.ps1`; `./tools/validate-architecture-rust.ps1` |
| `fep-wasm` | `cargo check -p flora-economy-crypto -p flora-economy-wasm --target wasm32-unknown-unknown` |
| `fgp-wasm` | `cargo check -p flora-governance-crypto --target wasm32-unknown-unknown` |
| `codecs-frc` | `cargo check` FRC-крейтов под wasm; `cargo test -p frc-i-integration` |

Локальные команды — `AGENTS.md` «Команды»: `npm run typecheck`, `npm run lint`, `npm run test`, `npm run ci`, `npm run test:slopsquat`, `cargo fmt/clippy/test`, `cargo deny check`, `pwsh ./tools/validate-architecture-rust.ps1`.

## 2. P0-E4 scope items

| Область | Состояние сегодня | Где | Закрывающий item | Gate / evidence | Примечание |
| --- | --- | --- | --- | --- | --- |
| feature-matrix CI (`core`/`fscp`/`chat`, без `wasm-entry` в W0b) | **нет** | — | P1-5 (profiles) + P1-10 (wiring) | `cargo build -p flora-client-web --features core`; `--features fscp`; `chat` — W7b2a2 | `wasm-entry` создаётся только в Stage 2B (P5-3) |
| auth adversarial suite | **нет** | — | P2-S3 (gate W2b1) | cookies/CSRF; refresh rotation + reuse detection; `jti` idempotency; logout revoke + `Clear-Site-Data`; stolen-refresh → 401; lock на 401/renew failure | повторный прогон перед Stage 2B (status-matrix) |
| Next.js maintenance owner/SLA | **owner назначен, значение SLA — нет** | [`next-architecture.md`](../../next-architecture.md) §9.2; item 39 | P0-D6 ратифицирует значение; P0-E4 фиксирует scope | запись owner/date + значение SLA | **значение SLA остаётся pending P0-D6**; дедлайн не выдумывается |
| `doc-lint` numeric/cross-doc | **частично: ссылки** | `tools/doc-lint.mjs`; job `ts` через `npm run ci` | P1-7 (numeric TTL/cross-doc contradictions + red/green fixture) | `node tools/doc-lint.mjs`; red/green fixture | сегодня проверяются битые ссылки (106 файлов) и legacy FIRA allowlist |
| `contract-schema` / `contract-parity` | **нет** | — | P1-1 (реализация) + P1-10 (wiring) | schema-diff + fixtures | нужен `flora-contracts-schema` и `artifacts/contracts` |
| `shell-contract` schema-diff + stub | **нет** | — | P1-6 + P1-10 | stub fixture; `form_token`/`RenderContext` provisional | final schema — P4-2a после P0-D10/P0-D11 |
| `budget` job (absolute + baseline × 1.10) | **нет** | — | P1-10 | red fixture | baseline rows 1–29 ещё не измерены (P0-B2) |
| `apps/Web`/`apps/Gov` typecheck/lint/test/audit | **есть jobs `web` и `gov`** | `ci.yml` | P1-10 подтверждает red/green | `web`: typecheck + test; `gov`: typecheck + lint + test | **gap:** `apps/Web` lint закомментирован — требует решения web + CI owner |
| `ts-allowlist` / `js-allowlist` / `native-bridge-allowlist` / `ts-import-boundary` + LOC ratchet | **нет** | — | P1-8 (реализация) + P1-10 (wiring) | red/green fixtures; TS-inventory baseline | baseline-файл инвентаризации hand-written TS — до включения `ts-allowlist` |
| `architecture-docs` drift job | **нет** | — | P1-7 | drift red fixture | генератор из `tools/architecture.toml` |
| `client-state` / `fscp-legacy-import` | **нет** | — | wiring в P1-10; green — P3-4/P3-6 | CI job green на P3 exit | |
| architecture validator | **есть** | job `architecture`; локально `pwsh ./tools/validate-architecture-rust.ps1` | — | 53 крейта, pass | P1-8 добавляет red/green fixtures |
| supply-chain (slopsquat) | **есть** | job `supply-chain` | — | `npm run test:slopsquat` | |

## 3. Где что гоняется

| Гейт | Локально | В CI |
| --- | --- | --- |
| Rust формат/линт/тесты | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` | job `rust` |
| Rust границы | `pwsh ./tools/validate-architecture-rust.ps1` | job `architecture` |
| TS workspaces | `npm run typecheck` / `lint` / `test` | job `ts` (`npm run ci`) |
| Документация | `node tools/doc-lint.mjs` | job `ts` (через `npm run ci`) |
| App-шеллы | `npm --prefix apps/Web test`; `npm --prefix apps/Gov test` | jobs `web`, `gov` |
| wasm-таргеты продуктов | `cargo check -p <crate> --target wasm32-unknown-unknown` | jobs `fep-wasm`, `fgp-wasm`, `codecs-frc`, `fgce` |
| Planned (P1) | те же команды | jobs `contract-schema`, `contract-parity`, `feature-matrix`, `shell-contract`, `budget`, `architecture-docs`, allowlist-джобы |

## 4. Открытые решения

| Решение | Владелец | Item |
| --- | --- | --- |
| Значение Next.js maintenance SLA | web + security | P0-D6 / item 39 |
| Точный scope auth adversarial suite (набор кейсов и фикстур) | security | P2-S3 |
| Точный список crates/profiles для feature-matrix | Flora.Client owner + CI owner | P1-5 |
| Включение lint для `apps/Web` (сейчас закомментирован) | web + CI owner | P1-10 |

## 5. Non-goals

- Никакие workflow-файлы этим item-ом не меняются: P0-E4 фиксирует scope, реализация — P1-5/P1-7/P1-8/P1-10 и P2-S3.
- Пороговые значения бюджетов не назначаются здесь: единственный источник — [`budgets.md`](../perf/budgets.md) и [`baseline-capture.md`](../perf/baseline-capture.md).
