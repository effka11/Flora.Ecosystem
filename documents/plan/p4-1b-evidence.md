# P4-1b — W6b full: agent-side evidence (first slices)

**Статус:** partial evidence, 2026-11-22. P4-1b **не закрыт**: Leptos hydration/forms/router, full component set, mobile Kotlin/Swift codegen и i18n signed review остаются. P5-3/G2 не начаты; P4 exit не объявлен.

## 1. Scope

| Срез | Что сделано | Статус |
| --- | --- | --- |
| Runtime i18n | `flora-ui::i18n`: `Locale`/`negotiate`, MF1 `plural`/`selectordinal`/`offset`/`#`, fallback `ru -> en`, CLDR-категории en/ru/ar | done (agent) |
| AST | `MessagePart::Pound` вместо текстового `#`; парсер/parity-тесты обновлены | done (agent) |
| Server adapter | `social-web-server::i18n` использует runtime `flora-ui`, кэширует каталоги | done (agent) |
| Leptos view layer | `flora-ui::leptos_view` за feature-gate `leptos-ssr`/`leptos-hydrate`; Button/Text/Card/Stack/Link/List/ListItem, `data-flora-id` | done (agent, scaffold) |
| Hydration markers | P5-3 first slice: `data-flora-id`/payload/signature contract, entry facade, snapshot reader; browser E2E — P5-4 | partial (P5-3) |
| Full component set | остальные компоненты Tier 1 | not started |
| Mobile codegen | Kotlin/Swift artifacts | not started |
| i18n signed review | human-only | open |

## 2. Runtime i18n

- `flora-tokens` parser: `#` внутри `plural`/`selectordinal` — `MessagePart::Pound`; вне plural — ошибка парсинга (как раньше).
- `flora-ui::i18n`:
  - `Locale::negotiate` (q-сортировка, fallback en), `lang`/`dir`/`og_locale`;
  - `render`/`render_with_fallback`; `ru -> en` рендерится с английскими plural-правилами;
  - `plural_category` для en/ru/ar, включая ru `one/few/many/other` и ar `zero/one/two/few/many/other`;
  - `selectordinal` en (`1st/2nd/3rd/4th/11th/21st`), ru/ar — `other`;
  - `format_number` для `#`, exact `=N` cases, `offset`.
- `social-web-server::i18n::message` — тонкий адаптер; `chat.items.count` теперь рендерится во всех трёх локалях.

## 3. Leptos view layer

```toml
# apps/_shared/ui/Cargo.toml
leptos-ssr = ["dep:leptos", "leptos/ssr"]
leptos-hydrate = ["dep:leptos", "leptos/hydrate"]
```

- Leptos `0.8.23` (workspace dep, `default-features = false`); `Cargo.lock` обновлён.
- Компоненты: `Button`, `Text`, `Card`, `Stack`, `Link`, `List`, `ListItem`.
- `node_id` → `data-flora-id` для hydration roots; `Link` — `aria-current="page"`; `List` — `<ul>/<ol>`, `aria-label`, `plain`.
- Framework-agnostic spec-компоненты (`button`, `text`, `card`, `stack`, `link`, `list`, `list_item`) остаются для P5-1 shell renderer; P5-3 migration — отдельный срез.
- SSR использует `IntoView::into_view().to_html()` (Leptos 0.8 API).

## 4. Команды и результаты

```sh
cargo test -p flora-ui
# 17 passed; 0 failed (spec + i18n; Leptos module не компилируется без feature)

cargo test -p flora-ui --features leptos-ssr
# 22 passed; 0 failed

cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown
# Finished `dev` profile

cargo test --workspace
# 2403 passed; 0 failed; 7 ignored (220 suites)

cargo fmt --all --check                  # ok
cargo clippy --workspace --all-targets -- -D warnings   # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings  # ok
```

Остальные гейты: `flora-contracts-schema check` / `generate --check` — 8 / 14; `validate-architecture-rust.ps1` — 73 crates, self-test 14; `architecture_docs.py --check` — 73+0/29; `doc-lint.mjs` — 128 files, 0 broken, 0 TTL/cross-doc; `check-fscp-purity.mjs` — 3/59/0; `cargo deny check` — advisories/bans/licenses/sources ok; `check-client-web-features` — 33/33.

## 5. Residual / next

- **P0-E3 framework spike** не закрыт: этот срез доказывает только SSR-компоненты и wasm-compile hydrate-feature; формы, router, hydration mismatch, a11y/IME, CSP/TT и perf gates spike — отдельно.
- **Hydration contract** (`data-flora-id`, adopt DOM, mismatch fail/telemetry, entry facade) — started in the P5-3 first slice ([`p5-3-evidence.md`](p5-3-evidence.md)); browser adoption E2E and G2 remain P5-4.
- **Full component set** — остальные Tier 1 компоненты и их a11y matrix.
- **Mobile artifacts** — Kotlin/Swift codegen из `design/*.json`/i18n; W9a consumer.
- **i18n signed review** — human-only; не подписывался.
- **P5-3/G2** не начаты; P4 exit не объявлен.

## 6. Files

| Файл | Зачем |
| --- | --- |
| `libs/flora-tokens/src/i18n.rs` | `MessagePart::Pound`, parser tests |
| `apps/_shared/ui/src/i18n.rs` | runtime MF1 formatter + tests |
| `apps/_shared/ui/src/leptos_view.rs` | Leptos view layer + SSR tests |
| `apps/_shared/ui/src/components.rs` | spec Link/List/ListItem + CSS |
| `apps/_shared/ui/src/lib.rs` | public modules/exports |
| `apps/social-web/view/src/i18n.rs` | server adapter on `flora-ui`; moved into `social-web-view` by P5-3 |
| `i18n/README.md` | runtime contract |
| `Cargo.toml` / `apps/_shared/ui/Cargo.toml` / `Cargo.lock` | Leptos dependency/features |
| `documents/plan/implementation-plan.md` | P4-1b wave record |
