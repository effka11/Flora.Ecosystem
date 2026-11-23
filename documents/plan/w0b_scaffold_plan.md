# W0b scaffold plan — первые коммиты P1

**Статус:** P0-E6 deliverable (`implementation_plan.md` §3.3). План первых коммитов P1, **не код**. Не создаёт каталоги/крейты и не меняет source tree.

**Нормативные источники:**

- порядок работ и ID задач — [`implementation_plan.md`](implementation_plan.md) §0 (rule 12), §1 (W0b scope), §3.4 (P0 exit), §4 (P1-1…P1-10), §7 (P1-6), §5.1 (P2-S1), §12 (parallelism);
- `apps/_shared` split — [`pre_execution_decisions.md`](pre_execution_decisions.md) §7;
- `tools/architecture.toml` SoT — [`pre_execution_decisions.md`](pre_execution_decisions.md) §6;
- W0b entry / item 14 / append-only errata — [`w0a_decision_record.md`](w0a_decision_record.md) §1 (item 14), §2, §6–§7;
- границы и placement (host vs libs vs products) — [`architecture.md`](../../architecture.md) §2.3, [`next_architecture.md`](../../next_architecture.md) §10.1;
- workspace members — [`Cargo.toml`](../../Cargo.toml).

**Граница P0/P1.** P0 закрывает decisions/baseline/signatures; P1 выполняет scaffold-пункты как первые коммиты. P1 не стартует, пока P0 decision-side не закрыт (`implementation_plan.md` §4). Документ описывает, что создаёт первый коммит P1; **ничего из перечисленного ещё не создано**.

---

## 1. `artifacts/contracts` — layout

### 1.1. Канонические пути

```
artifacts/contracts/
  shell/            # shell-contract SoT: wire + SSE envelope + UpstreamContext
  bff/              # bff-contract SoT: behavior/policy
  bridge/           # bridge schema SoT (→ flora-client-bridge-contracts, P7-1a)
```

- `artifacts/contracts/{shell,bff,bridge}` — единственные SoT-пути контрактов (`w0a_decision_record.md` §2). Канон для shell — `artifacts/contracts/shell`, **без** промежуточного `web/`.
- `shell` — wire-контракт: `UpstreamContext` / `RenderContext` / `form_token` / `bridge_ticket` / SSE envelope; `ClientCacheSnapshot` (schema/version, field allowlist, version-mismatch fallback) (`implementation_plan.md` §4 P1-6).
- `bff` — behavior/policy-контракт (bff = behavior/policy; shell = wire + SSE envelope + `UpstreamContext`; one owner per field — `pre_execution_decisions.md` §10).
- `bridge` — bridge schema SoT; generated Rust/TS/Kotlin/Swift (`pre_execution_decisions.md` §10, «Bridge schema»).

### 1.2. Checked-in codegen vs build-time generation

- **Schema SoT** — рукописные файлы, checked-in.
- **Сгенерированные DTO** — **checked-in codegen** (`implementation_plan.md` §4 P1-1: «checked-in codegen»): результат кодогенерации коммитится, сборка **не** регенерирует его.
- Сборка потребляет закоммиченный codegen; регенерация — только вне build, детерминированным генератором.

### 1.3. Fixture layout

- `artifacts/contracts/{shell,bff,bridge}/fixtures/` — round-trip/red-green fixtures.
  - **green** — эталонные round-trip фикстуры (стабильный codegen);
  - **red** — фикстуры, доказывающие, что schema-diff ловит дрейф.
- Точечные фикстуры по задачам: `bridge_abi_version` fixture (P1-1); `shell-contract` stub fixture + snapshot version-mismatch fixture (P1-6); round-trip fixture stub (P1-4).

### 1.4. schema-diff job semantics

- `contract-schema` — валидирует well-formedness SoT против `flora-contracts-schema`.
- `schema-diff` — перезапускает генератор в чистом checkout и сравнивает с закоммиченным codegen; **непустой diff = красный**. Это и есть «checked-in codegen без дрейфа».
- Оба job-а реализуются в P1-1 и подключаются в CI в P1-10.

### 1.5. Явные границы — что **НЕ** создаётся в W0b

| Артефакт | Граница |
| --- | --- |
| `bridge_abi_version` | **только ABI-конверт** (envelope marker). Полный bridge-контракт — не W0b. |
| `flora-client-bridge-contracts` | **P7-1a**; в W0b **не создаётся**. |
| `media-signing-contracts` | owner **P2-S1** (W2a1s); в W0b **не создаётся**. |
| `form_token` / `RenderContext` | **provisional stub** до **P4-2a** (после P0-D10/P0-D11, до P4-2b). |

---

## 2. `apps/_shared` — logical split

### 2.1. Каноническая структура

```
apps/_shared/
  server/          # axum shell, generated schema (канон: без /web/)
  ui/              # flora-ui (DOM/browser; crate приходит в P4-1a)
```

- Канонический путь shell — `apps/_shared/server` (**без** `apps/_shared/web/server`) (`implementation_plan.md` §4 P1-9; `pre_execution_decisions.md` §7).
- `apps/_shared/ui` — место `flora-ui` (DOM/browser-specific; crate — P4-1a, не W0b).
- `apps/_shared/*` — host-side библиотеки, не продукты и не shells (`next_architecture.md` §10.1).

### 2.2. Что **НЕ** создаётся

- `apps/_shared/web` — **не создаётся**.
- `apps/_shared/desktop` — **не создаётся** (Desktop reserved; `implementation_plan.md` §0 rule 11).
- Никаких вторых UI-крейтов и Desktop-путей в W0b.

### 2.3. Токены

- `apps/_shared/tokens` **не создаётся**. Единственный token-крейт — `libs/flora_tokens` (P4-1a) (`implementation_plan.md` §4 P1-9, §7 P4-1a). `pre_execution_decisions.md` §7 показывает `tokens/` в исторической картинке split — канон зафиксирован P1-9/P4-1a.

### 2.4. Физический `git mv` — только ADR-исключение

- Физический `git mv` существующих путей выполняется **только** по записанному ADR-исключению с измеренным path-churn (evidence/owner/date), блокирующим W0b (`implementation_plan.md` §4 P1-9).
- Без такого исключения P1-9 — только создание skeleton, без перемещения существующих путей.

---

## 3. Commit order P1-1…P1-10

Один основной поток записи на фазу (`implementation_plan.md` §0 rule 3). Порядок: **P1-9 первым**, затем в порядке зависимостей. Счётчик крейтов — workspace-пакеты после коммита (baseline = 53).

| # | ID | Что появляется | Крейты (Δ / после) | Gate-команды |
| --- | --- | --- | --- | --- |
| 1 | **P1-9** | `apps/_shared/{server,ui}` skeleton (README-only placeholders, без crate-кода и workspace members); не создаются `web`/`desktop`/`tokens`; path-churn evidence только при ADR-исключении | 0 / 53 | `cargo metadata`; `node tools/doc_lint.mjs`; `pwsh ./tools/validate_architecture_rust.ps1` |
| 2 | **P1-1** | `flora-contracts-schema`; `artifacts/contracts/{shell,bff,bridge}` + `fixtures/`; `bridge_abi_version` schema (ABI envelope only); `fscp-contracts` schema export + checked-in codegen (крейт уже существует); `contract-schema` + `schema-diff` (реализация) | +1 / 54 | `cargo metadata`; `cargo build/test -p flora-contracts-schema`; `contract-schema`; `schema-diff`; `node tools/doc_lint.mjs`; validator |
| 3 | **P1-2** | `flora-client-api-contracts`, `flora-client-request`, `flora-client-state` skeletons | +3 / 57 | `cargo build/test -p flora-client-api-contracts -p flora-client-request -p flora-client-state`; `node tools/doc_lint.mjs`; validator |
| 4 | **P1-3** | `fscp-client` skeleton (`fscp-crypto`/`fscp-core` уже существуют — им добавляются skeletons); purity CI (no I/O) | +1 / 58 | `cargo test -p fscp-crypto -p fscp-core -p fscp-client`; purity; `node tools/doc_lint.mjs`; validator |
| 5 | **P1-4** | `flora-client-fscp-state` skeleton; `FscpState` contract; `ClientStateEnvelope` kind mapping | +1 / 59 | `cargo test -p flora-client-fscp-state`; round-trip fixture stub; `node tools/doc_lint.mjs`; validator |
| 6 | **P1-5** | `flora-client-web` profiles `core`/`fscp`; feature matrix; no `wasm-entry` | +1 / 60 | `cargo build -p flora-client-web --features core`; `... --features fscp`; `feature-matrix`; `node tools/doc_lint.mjs`; validator |
| 7 | **P1-6** | `shell-contract` schema/codegen (`artifacts/contracts/shell`) + `bff-contract` SoT (`artifacts/contracts/bff`); `apps/_shared/server` placeholder; `flora-api` listener/route partition test stub; `form_token`/`RenderContext` marked provisional | 0 / 60 | `cargo test -p flora-api`; `shell-contract` schema-diff + stub fixture; snapshot version-mismatch fixture; `node tools/doc_lint.mjs`; validator |
| 8 | **P1-7** | `tools/architecture.toml` baseline registry (P1-1…P1-6 crates + `flora-auth-contracts` + `apps/*/server` thin binaries); generated §10.1/status-matrix; decision registry; `doc-lint` numeric TTL/cross-doc; drift CI | 0 / 60 | `architecture-docs`; `node tools/doc_lint.mjs` (red/green fixture); validator |
| 9 | **P1-8** | Validator + TS allowlist (реализация): per-crate adjacency; hand-written domain TS gate; `ts-allowlist`/`js-allowlist`/`native-bridge-allowlist`/`ts-import-boundary` + LOC ratchet + red/green fixtures; TS-inventory baseline; validator globs покрывают `apps/_shared/{server,ui}`; server adjacency red fixture; `forbidden_crates` (Desktop-reserved paths) | 0 / 60 | validator; allowlist red tests; server adjacency red fixture; desktop-crate red fixture; forbidden-crates red fixture; `node tools/doc_lint.mjs` |
| 10 | **P1-10** | CI wiring: `contract-schema`, `contract-parity`, `feature-matrix`, `shell-contract` schema-diff + stub, `budget` (absolute + baseline × 1.10; red fixture), `doc-lint`; allowlist job-ы (реализация — P1-8); явные `apps/web`/`apps/gov` typecheck/lint/test/audit job-ы; `client-state`/`fscp-legacy-import` wiring (green — P3 exit) | 0 / 60 | все P1 job-ы зелёные на baseline; `apps/web`/`apps/gov` jobs red/green; validator |

**Registry rule (§0.12):** P1 scaffold crates (P1-1…P1-6) регистрируются в **P1-7 baseline registry**; каждый **post-P1** крейт — своим item: `tools/architecture.toml` (adjacency/owner) + перегенерация §10.1/status-matrix + drift/red fixture; без этого item не закрывается. Для post-P1 крейтов это значит `media-signing-contracts` (P2-S1), `flora-tokens`/`flora-ui`/`libs/view_id`/`libs/render_contracts` (P4-1a), `flora-client-http` + thin binaries (P4-2a) — каждый регистрируется в том же item.

**Frozen schema contract (`tools/architecture.toml`, владелец P0-E5) — справочно, не переопределяется:** top-level keys `[meta]`, `[generator]`, `[[product]]`, `[[crate]]`, `[allowed_edges]`, `[abi]`, `[[state_kind]]`, `[[decision]]`, `[forbidden_crates]`. P1-7 только заполняет registry-строки поверх этих ключей.

---

## 4. Per-commit gates

### 4.1. Общий набор

Каждый коммит закрывается: `cargo metadata` (workspace resolvable), `node tools/doc_lint.mjs` (0 broken links), `pwsh ./tools/validate_architecture_rust.ps1` (зелёный на текущем наборе крейтов). Rust-коммиты дополнительно: `cargo fmt --all --check`, `cargo build/test -p <crate>` затронутого крейта (или workspace — по `implementation_plan.md` §4 P1 exit). Каждый новый крейт оставляет validator зелёным: его категория/adjacency покрыты в том же коммите (Flora.Client adjacency уже перечисляет client-крейты; fscp/backend-tooling слоты дополняются в своём коммите).

### 4.2. Wiring-only vs implemented

- **P1-8 — реализация** validator-логики и allowlist-правил + red/green fixtures.
- **P1-10 — wiring-only** (преимущественно): регистрирует в CI уже реализованные job-ы (`contract-schema`/`schema-diff` — P1-1, `feature-matrix` — P1-5, `shell-contract` schema-diff — P1-6, `doc-lint` numeric/cross-doc — P1-7, allowlist-джобы — P1-8). Исключение — `budget` (absolute + baseline × 1.10 + red fixture) реализуется и подключается в P1-10.

---

## 5. Non-goals (W0b)

- **Нет** `wasm-entry` (P1 exit gate; `implementation_plan.md` §4).
- **Нет** Desktop-крейтов/путей (`apps/_shared/desktop`, `apps/social_desktop`, `apps/gov_desktop`) — reserved.
- **Нет** второго UI framework-крейта (ADR-23: Leptos primary, Dioxus — contingency only; один substrate).
- **Нет** изменений Next.js-маршрутов (`apps/web`, `apps/gov`) — переходный front-door не меняется.
- **Нет** production behaviour change (P1 goal: `production behavior не меняется`).

---

## 6. Readiness checklist — «первый коммит W0b готов»

Закрывается после P0 decision-side exit (`implementation_plan.md` §3.4). На диске до commit 1:

- [ ] `tools/architecture.toml` присутствует — schema + generator owner зафиксированы (P0-E5); frozen top-level keys (§3).
- [ ] Scaffold plan утверждён — этот документ (P0-E6).
- [ ] Signatures/decisions закрыты: W0a items closed/waived/residual с owner/date; ADR-10 accepted; ADR-23 accepted; choices 40–43 записаны; baseline signed; named signatures.
- [ ] `pwsh ./tools/validate_architecture_rust.ps1` — зелёный (53 crates).
- [ ] `node tools/doc_lint.mjs` — зелёный (0 broken links на текущем наборе файлов).
- [ ] Отсутствуют `wasm-entry`, Desktop-крейты/пути, `apps/_shared/{web,desktop,tokens}`.

Только после всех пунктов стартует commit 1 (P1-9).
