# P4-1b — W6b full: agent-side evidence (first slices)

**Статус:** partial evidence, 2026-11-22. P4-1b **не закрыт**: Leptos hydration/forms/router, full component set, mobile Kotlin/Swift codegen и i18n signed review остаются. P5-3/G2 не начаты; P4 exit не объявлен.

## 1. Scope

| Срез | Что сделано | Статус |
| --- | --- | --- |
| Runtime i18n | `flora-ui::i18n`: `Locale`/`negotiate`, MF1 `plural`/`selectordinal`/`offset`/`#`, fallback `ru -> en`, CLDR-категории en/ru/ar | done (agent) |
| AST | `MessagePart::Pound` вместо текстового `#`; парсер/parity-тесты обновлены | done (agent) |
| Server adapter | `social-web-server::i18n` использует runtime `flora-ui`, кэширует каталоги | done (agent) |
| Leptos view layer | `flora-ui::leptos_view` за feature-gate `leptos-ssr`/`leptos-hydrate`; Button/Text/Card/Stack/Link/List/ListItem, `data-flora-id` | done (agent, scaffold) |
| Forms foundation | `Field`/`Form`/`HiddenInput` + `ButtonType` в spec и Leptos; label/for, `aria-describedby`, `aria-invalid`, `role=alert` | done (agent, component-only; route/endpoint — P6-1) |
| Hydration markers | P5-3 first slice: `data-flora-id`/payload/signature contract, entry facade, snapshot reader; browser E2E — P5-4 | partial (P5-3) |
| Full component set | остальные компоненты Tier 1 | partial (forms primitives; textarea/select/checkbox pending) |
| Mobile codegen | Kotlin/Swift artifacts | not started |
| i18n signed review | human-only | waived 2026-11-22 (signatures not required) |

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

Остальные гейты: `flora-contracts-schema check` / `generate --check` — 8 / 14; `validate_architecture_rust.ps1` — 73 crates, self-test 14; `architecture_docs.py --check` — 73+0/29; `doc_lint.mjs` — 128 files, 0 broken, 0 TTL/cross-doc; `check_fscp_purity.mjs` — 3/59/0; `cargo deny check` — advisories/bans/licenses/sources ok; `check-client-web-features` — 33/33.

## 5. Residual / next

- **P0-E3 framework spike** не закрыт: этот срез доказывает только SSR-компоненты и wasm-compile hydrate-feature; формы, router, hydration mismatch, a11y/IME, CSP/TT и perf gates spike — отдельно.
- **Hydration contract** (`data-flora-id`, adopt DOM, mismatch fail/telemetry, entry facade) — started in the P5-3 first slice ([`p5_3_evidence.md`](p5_3_evidence.md)); browser adoption E2E and G2 remain P5-4.
- **Full component set** — остальные Tier 1 компоненты и их a11y matrix; form controls Textarea/Select/Checkbox добавлены 2026-12-07 (§9), Badge/Avatar/Skeleton — §10.
- **Mobile artifacts** — Kotlin/Swift codegen добавлен для i18n keys (`generated/i18n_keys.kt`/`.swift`) и design tokens (`generated/design_tokens.kt`/`.swift`, P4-1b/P7-1 follow-up 2026-12-07); W9a/W9d consumer (Gradle/Xcode) остаётся.
- **i18n signed review** — human-only; **waived by user decision 2026-11-22 (signatures not required)**; runtime MF1 parity evidence (§2) стоит; human-подпись не выдумывается.
- **P5-3/G2** не начаты; P4 exit не объявлен.

## 6. Files

| Файл | Зачем |
| --- | --- |
| `libs/flora_tokens/src/i18n.rs` | `MessagePart::Pound`, parser tests |
| `apps/_shared/ui/src/i18n.rs` | runtime MF1 formatter + tests |
| `apps/_shared/ui/src/leptos_view.rs` | Leptos view layer + SSR tests |
| `apps/_shared/ui/src/components.rs` | spec Link/List/ListItem + CSS |
| `apps/_shared/ui/src/lib.rs` | public modules/exports |
| `apps/social_web/view/src/i18n.rs` | server adapter on `flora-ui`; moved into `social-web-view` by P5-3 |
| `i18n/readme.md` | runtime contract |
| `Cargo.toml` / `apps/_shared/ui/Cargo.toml` / `Cargo.lock` | Leptos dependency/features |
| `documents/plan/implementation_plan.md` | P4-1b wave record |

## 7. Forms foundation (2026-11-22)

Scope: **component primitives only.** No new routes, no form endpoint, no router — route/endpoint wiring is P6-1; the router needs a multi-root hydration design (the entry currently hydrates the whole body once, `HYDRATION_STARTED` is one-shot).

| Слой | Что добавлено |
| --- | --- |
| Spec (`flora_ui::components`) | `FieldProps`/`field` — label `for`, input `id`/`name`/`type`, `value`, `required`, `autocomplete`, `aria-describedby` (hint/error ids), `aria-invalid`, `role="alert"`, signal-border class; `id`/`name` валидируются как HTML-идентификаторы (`ComponentError::InvalidFieldIdentifier`) |
| Spec | `FormProps`/`form` — `action`, `method` (get/post), `aria-label`, children; `HiddenInputProps`/`hidden_input` — CSRF/form token; `ButtonType` (`button`/`submit`/`reset`) |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Field`, `Form`, `HiddenInput`; `Button` получил `button_type` |
| CSS | `.flora-ui-form`, `.flora-ui-field*`, `.flora-ui-input*` — только generated tokens (существующий token-тест это проверяет) |

Проверки:

```sh
cargo test -p flora-ui                                  # 22 passed (было 17)
cargo test -p flora-ui --features leptos-ssr            # 29 passed (было 22)
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings  # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown  # ok
cargo test -p social-web-view --features leptos-ssr     # 17 passed
cargo test -p social-web-server                         # 3+6+1+6+8+4 — ok
cargo test --workspace --target-dir D:/flora-p5-3-target --config build.incremental=false
# 227 suites, 2458 passed, 0 failed, 7 ignored
```

Artifact после изменений (wasm-bindgen output): release build `36c757963cbad8a1` — 774 291 B (+36 B к §8.4), UI `d39ec2438f308036` — 774 309 B, strict `3954de002b46e787` — 3 587 743 B (без изменений); ровно один `.wasm` на build, export allowlist прежний. Формы почти полностью DCE-вырезаны, потому что ни одна страница их пока не использует.

Chromium smoke на пересобранном артефакте (`--chromium-only`, два прогона): все сценарии — pass; `web-ci` 71/71 ms cold, 22/33 ms warm; `web-mobile-low-end` cold 1 739/1 774 ms (информационная transfer-метрика по `budgets.md`), warm **266 ms и 308 ms** — тонкая маржа вокруг 300 ms. Это не регрессия форм, но аргумент для P5-5 (`wasm-opt`/brotli) до G2; бюджет не менялся.

Ограничение: ни одна страница ещё не использует форму, поэтому SSR↔Leptos identity для формы будет пройдена первым form-route в P6-1 через существующий hydration contract. Textarea/select/checkbox добавлены отдельным срезом — §9; i18n parity tooling остаётся; P0-E3 остаётся open.

## 8. Router slice — A2 named TT policy, transport green (2026-11-22)

**Статус: green (agent part).** Решение A2 (именованная TT-политика `flora-router` + `trusted-types flora-router` в CSP) принято пользователем 2026-11-22; отдельная подпись security owner не запрашивалась. G2 не объявлен, P5-3 не закрыт, P4 exit не объявлен, production cutover заблокирован. Коммитов нет.

### 8.1. Entry + view seam

Цель «гидратировать конкретный `#flora-main` per navigation» реализована без второго view и без новых зависимостей:

| Слой | Изменение |
| --- | --- |
| `social_web_view::leptos_view` | `main_body(content) -> Vec<AnyView>` — единственный источник детей `<main>`; `body()` строит `<main>` только через него; `main_body_html` для контракта. SSR identity «served `<main>` ≡ router hydration root» закреплена тестами `body_wraps_the_router_hydration_root` и `served_main_is_the_router_hydration_root` (feed/profile/rules/error, en/ru/ar). |
| `social_web_view::content` | `FEED_HREF`/`RULES_HREF` и `Active::nav_href()` — единый маппинг «активный раздел → ссылка `aria-current`». |
| `social-web-wasm-entry::web` | `HYDRATION_STARTED: AtomicBool` заменён per-root состоянием: `thread_local` root element + `UnmountHandle<RootState>`; `start`/`hydrate` вызывают `leptos::mount::hydrate_from(#flora-main, main_body)`; предыдущий handle берётся из слота и **dropped** (его узлы — дети уже заменённого root, chrome не затрагивается); повторный вызов на том же узле — no-op (bfcache); `data-flora-hydrated` (`adopted`/`rendered`/`error`), `data-flora-route` и сброс stale `data-flora-hydration` обновляются на каждый root; `data-flora-theme` нормализуется; production mismatch fallback перерисовывает только `<main>` и пересчитывает `payload`/`view`/`id` из validated payload; `aria-current` в non-hydrated header синхронизируется из `Active`. |
| `social-web-wasm-entry::lib` | module-doc обновлён: `hydrate_from` на корне, а не `hydrate_body`. |

Проверка re-hydration (browser capability probe, клоны корня + `pageshow`; Playwright 1.65.1, Chromium 1255 / Firefox 1572 / WebKit 2388, headless):

| Прогон | Chromium | Firefox | WebKit |
| --- | --- | --- | --- |
| release: два последовательных swap → оба `adopted`, root = новый узел, старый detached, mismatch нет | pass | pass | pass |
| release: третий swap с tampered `data-flora-view` → `rendered` + `mismatch`, view пересчитан из payload, root id восстановлен, узлы те же | pass | pass | pass |
| strict (debug): tampered signature на swapped root → `error`, console «hydration contract mismatch; refusing to adopt the DOM», DOM untouched (tampered view сохранён) | pass | pass | pass |

### 8.2. Router transport и решение A2

Запланированный транспорт блокировался Trusted Types: все три движка отклоняют `DOMParser.parseFromString(html, "text/html")` под `require-trusted-types-for 'script'` (Chromium: `requires 'TrustedHTML' assignment`; Firefox: `Sink type mismatch violation blocked by CSP`; WebKit: `requires a TrustedHTML`). Без политики loader уходил в full-navigation fallback (5 document requests, sentinel терялся).

**A2 (принято 2026-11-22):** CSP получает ровно одну именованную политику, loader создаёт её и парсит только через неё. Проверено на реальном заголовке `require-trusted-types-for 'script'; trusted-types flora-router` во всех трёх движках:

| Проверка | Chromium | Firefox | WebKit |
| --- | --- | --- | --- |
| `createPolicy("flora-router")` | ok | ok | ok |
| `createPolicy("some-other")` — чужое имя | blocked | blocked | blocked |
| `DOMParser.parseFromString(plain string)` | blocked | blocked | blocked |
| `DOMParser(policy.createHTML(html))` | 1 `<main>` | 1 `<main>` | 1 `<main>` |

Поза усилена: до A2 директива `trusted-types` отсутствовала, и любое имя политики было разрешено; теперь разрешён только `flora-router`. Роутер (loader):

- перехват только plain left click по same-origin `http(s)` GET без `target`/`download`/`rel=external`/модификаторов; hash-only и same-path/search — native;
- `fetch` (`credentials: same-origin`, `Accept: text/html`), redirect-origin check, `AbortController` + sequence (новая навигация отменяет старую);
- парсинг только через `flora-router` policy с guard (`<!DOCTYPE html>` + `#flora-main`); при недоступной политике router не устанавливается и ссылки остаются server-навигациями;
- `importNode` + `replaceWith` для `<main>`; title/lang/dir/canonical/description/robots/og:* синхронизируются import/replace (без строковых sink'ов);
- `history.pushState` (со scroll в state), `popstate` → fetch без push; scroll restore для back/forward, scroll top для forward; focus `#flora-main` с `preventScroll`;
- после swap — `glue.hydrate()` (per-root); mismatch в strict не reload'ит страницу, а помечает `error`; fetch/parse-ошибки — `location.assign` (progressive enhancement).

### 8.3. Browser E2E и гейты

Playwright 1.65.1, 14 сценариев × 3 движка — **pass** (включая новые `trustedTypesPolicy` и `clientNavigation`):

| Сценарий | Chromium | Firefox | WebKit |
| --- | --- | --- | --- |
| adopt `/feed`, `/profile/alice`, `/rules` (17/17 узлов, no mismatch) | pass | pass | pass |
| no-JS, third-party (0), 0 CSP violations, `style-src-attr` | pass | pass | pass |
| `navigation` list→detail→back (route-маркер) | pass | pass | pass |
| `trustedTypesPolicy`: foreign policy blocked | pass | pass | pass |
| `clientNavigation`: sentinel, **1 document request**, adopted every swap, focus `#flora-main`, back/forward, scroll restore, title/canonical/og/robots, `aria-current`, 400-swap, strict fail-closed | pass | pass | pass |
| prod signature/id mismatch fallback | pass | pass | pass |
| locales ar/ru, strict mismatch | pass | pass | pass |

Метрики этого прогона: `web-ci` `/feed` 57 ms cold, `/rules` 18 ms warm; `web-mobile-low-end` cold 1 659 ms (red, informational transfer-метрика по `budgets.md`), warm 263 ms pass. INP 16 ms, TBT 0 ms.

```sh
cargo fmt --all --check                                   # ok
cargo clippy --workspace --all-targets -- -D warnings     # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings  # ok
cargo test -p social-web-view --features leptos-ssr       # 19 passed
cargo test -p flora-ui --features leptos-ssr              # 29 passed
cargo test -p social-web-server -p social-web-wasm-entry -p flora-shell -p render-contracts -p flora-ui
# server 3+6+1+7+4, wasm-entry 7, shell 170, render-contracts 7, flora-ui 22 — all ok
cargo test --workspace --target-dir D:/flora-p5-3-target --config build.incremental=false  # exit 0
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown          # ok
cargo check -p social-web-wasm-entry --features hydrate,core --target wasm32-unknown-unknown  # ok
node tools/check_client_web_features.mjs                  # 3 host + 3 wasm; loader budget + router contract ok
node --test tools/check_client_web_features.test.mjs      # 48 passed
node tools/doc_lint.mjs                                   # 130 files, 0 broken
node tools/a11y/ax_smoke.mjs --base-url http://127.0.0.1:8081 --out artifacts/p5_3/ax-smoke
# AX 9/9 × 3 engines, 0 unnamed links; skip/link Enter ok; WebKit Tab residual (G1-R3)
pwsh ./tools/validate_architecture_rust.ps1               # 75 crates
python tools/architecture_docs.py --check                 # 75 + 0 / 29
node tools/p5_3/hydration_e2e.mjs --out artifacts/p5-3    # 14 scenarios × 3 engines pass
```

Артефакты (wasm-bindgen output):

| Конфигурация | Build | Raw | gzip (tool) | Served gzip (resource timing) |
| --- | --- | --- | --- | --- |
| Release `hydrate,core` | `54f5602a798127ba` | 669 473 B | 176 553 B | 176 957 B |
| UI `hydrate` | `2d20d61c82d9f153` | 669 491 B | 176 549 B | — |
| Strict (debug, `hydrate,core`) | `360a199249843f38` | 3 078 221 B | 480 675 B | — |

Raw артефакта уменьшился на ~105 KB относительно §7 (774 291 B): `hydrate_body`-путь больше не линкуется, в wasm остаётся только `main_body`; router живёт в loader'е, не в wasm. Budgets (route-group ≤2.0 MB, UI ≤0.7 MB compressed) не менялись и не приближены. Ровно один `.wasm` на build; loader 410 строк / 14 129 B (≤500 / ≤30 KB); экспорты — те же пять facade-имён.

### 8.4. Residual / осознанно не сделано

- Security owner отдельно не подписывал A2 (user decision 2026-11-22); независимый security review остаётся опциональным residual, не gate этого среза.
- Router — enhancement: при недоступной policy или CSP без `trusted-types` он не устанавливается, ссылки остаются server-навигациями (не тестировалось отдельным сценарием — проверено кодом и fail-safe ветками).
- Нет prefetch/second cache: back/forward делает fetch; cache/navigation budget — P6-1.
- G2/P5-4, P5-3 closure, P4 exit, product-value, design correction — не начинались; G2 route-transition focus реализован технически, но **не объявлен**.
- Warm low-end margin (253–295 ms при 300 ms) и cold transfer остаются как в §9.4/§11.

### 8.5. Files (этот срез)

| Файл | Зачем |
| --- | --- |
| `apps/social_web/view/src/leptos_view.rs` | `main_body` как единственный router hydration unit; `main_body_html`; identity-тест |
| `apps/social_web/view/src/content.rs` | `FEED_HREF`/`RULES_HREF`, `Active::nav_href` + тест |
| `apps/social_web/wasm_entry/src/web.rs` | per-root `hydrate_from`, dispose предыдущего handle, маркеры/route, `aria-current` sync |
| `apps/social_web/wasm_entry/src/lib.rs` | module-doc: `hydrate_from` на `<main>` |
| `apps/social_web/wasm_entry/loader/flora_entry.js` | router: click/fetch/policy-parse/swap/head/history/focus; fail-safe без policy |
| `apps/_shared/server/src/csp.rs` | `trusted-types flora-router` + тест |
| `apps/social_web/server/tests/hydration_contract.rs` | served `<main>` ≡ router hydration root для всех маршрутов/локалей |
| `tools/check_client_web_features.mjs` (+ test) | loader budget + router contract (required primitives, forbidden sinks) |
| `tools/p5_3/hydration_e2e.mjs` | `trustedTypesPolicy`, `clientNavigation`, route-маркер в `navigation` |
| `documents/security/csp.md` | директива `trusted-types`, per-engine allowlist |
| `documents/plan/p4_1b_evidence.md` | этот раздел |
| `documents/plan/implementation_plan.md` | строка P4-1b + wave record |

## 9. Form controls slice — Textarea/Select/Checkbox (2026-12-07)

Scope: **только component primitives** — spec, Leptos view-layer, CSS, тесты. Роуты/endpoint'ы и shell-подключение — P6-1.

| Слой | Что добавлено |
| --- | --- |
| Spec (`flora_ui::components`) | `TextareaProps`/`textarea` (rows, maxlength, placeholder, autocomplete, value как текст), `SelectOption`/`SelectProps`/`select` (нативные `<option>`, selected/disabled), `CheckboxProps`/`checkbox` (checked/value, row + label); общие helper'ы described-by/hint/error/wrapper/label — `field` переведён на них без изменения HTML; invalid id/name → `ComponentError::InvalidFieldIdentifier` |
| Contracts | `render_contracts::Tag::Textarea/Select/Option` + `as_str` + тест |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Textarea`, `Select`, `Checkbox` с тем же aria-контрактом (`aria-describedby`, `aria-invalid`, `role="alert"`) |
| CSS | `.flora-ui-select`, `.flora-ui-checkbox-row`, `.flora-ui-checkbox`, `.flora-ui-checkbox--invalid` — только generated tokens; `.flora-ui-textarea` уже существовал |

Проверки:

```sh
cargo test -p render-contracts                          # 8 passed
cargo test -p flora-ui                                  # 27 passed
cargo test -p flora-ui --features leptos-ssr            # 37 passed
cargo test -p flora-shell                            # 6 passed (form-control serialization test)
cargo test -p social-web-server                         # 16 + 4 integration, 0 failed
cargo clippy -p render-contracts --all-targets -- -D warnings              # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown # ok
cargo fmt --all --check                                 # ok
```

Residual: identity формы на реальном route/redirect — P6-1; a11y/IME-матрица на устройстве — M1/M2; остальные Tier 1 компоненты — следующие срезы; P0-E3/P4 exit не закрываются. SSR-рендерер покрыт тестом `form_control_tags_serialize_with_closing_tags` (`textarea`/`select`/`option` — не void, закрывающие теги). **Изменения не закоммичены.**

## 10. Badge / Avatar / Skeleton slice (2026-12-07)

Scope: **component primitives** по фактическому использованию: unread/status badge в Messages, `FloraAvatar` (image/initials, accessible name), conversation-list skeleton. Клиентские derivation/загрузка изображения остаются на уровне приложения.

| Слой | Что добавлено |
| --- | --- |
| Spec (`flora_ui::components`) | `BadgeTone`/`BadgeProps`/`badge` — текст или dot; dot требует `aria-label`, dot с текстом и пустой текст-бейдж — `InvalidBadge`; `AvatarSize`/`AvatarProps`/`avatar` — root `role="img"` + `aria-label`, image (`alt=""`) или initials fallback (`aria-hidden`), пустые имя/инициалы — `InvalidAvatar`; `SkeletonShape`/`SkeletonProps`/`skeleton` — line/block/circle, `aria-hidden`, extra class (валидируется `Element::class`) |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Badge`, `Avatar`, `Skeleton` с теми же инвариантами (`debug_assert!`) |
| CSS | badge tone/dot на `--flora-accent`/`--flora-signal`/`--flora-text-secondary`; avatar `calc(k * var(--flora-grid-step))` + initials на `--flora-accent-dark`; skeleton на `--flora-accent-dark`; только generated-токены (`--flora-white-template-rgb` не используется) |

Проверки:

```sh
cargo test -p flora-ui                                  # 33 passed
cargo test -p flora-ui --features leptos-ssr            # 46 passed
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo clippy -p flora-ui --all-targets -- -D warnings   # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown # ok
cargo fmt --all --check                                 # ok
```

Residual: подключение к Messages/ленте — P6-1/экранные срезы; client-side инициалы/цвет/`onError` — не в примитиве; screen-reader прогон — M1/M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 11. Divider / Spinner / EmptyState / Chip slice (2026-12-09)

Scope: **только component primitives** — spec, Leptos view-layer, CSS, тесты. Роуты, shell-подключение и экраны — P6-1. Новые HTML-теги/Tag-варианты не вводились.

| Слой | Что добавлено |
| --- | --- |
| Spec (`flora_ui::components`) | `DividerOrientation`/`DividerProps`/`divider` — `<div role="separator" aria-orientation>`, без текста и children, `Horizontal`/`Vertical`; `SpinnerSize`/`SpinnerProps`/`spinner` — `role="status"` + непустой `aria-label` (trim), внутреннее кольцо `aria-hidden`, пустой label — `InvalidSpinner`; `EmptyStateProps`/`empty_state` — `<section>` + `<h2>`, `<p>` только при непустом description, пустой title — `InvalidEmptyState`; `ChipTone`/`ChipProps`/`chip` — `<span>` с tone-классом, пустой label — `InvalidChip`; hydration root — по `node_id` у всех четырёх |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Divider` (branches `horizontal`/`vertical` через `.into_any()`), `Spinner`, `EmptyState`, `Chip` с теми же инвариантами (`debug_assert!`); описание description — `#[prop(into, default = None)] Option<String>` (значение передаётся как `Option<String>`) |
| CSS | `.flora-ui-divider(--horizontal/--vertical)` на `--flora-text-secondary`; `.flora-ui-spinner(--sm/md/lg)` на `--flora-sPx-18`/`--flora-sPx-24` (для `lg` — `calc(2 * var(--flora-sPx-18))`, токена `--flora-sPx-36` нет), кольцо `--flora-text-secondary`/`--flora-accent`, `@keyframes flora-ui-spin` + `prefers-reduced-motion`; `.flora-ui-empty-state` на `--flora-grid-step(-fine)`/`--flora-white-template`/`--flora-text-secondary`; `.flora-ui-chip` на `--flora-accent-dark`/`--flora-accent`/`--flora-on-accent`; только generated-токены |
| Экспорт | Четыре компонента и типы добавлены в `pub use components::{...}` (`lib.rs`): без crate-root re-export `clippy -D warnings` падает на `dead_code`, а новые примитивы недостижимы для экранов |

Проверки:

```sh
cargo test -p flora-ui                                  # 37 passed (33 baseline + 4 spec)
cargo test -p flora-ui --features leptos-ssr            # 54 passed (46 baseline + 4 spec + 4 SSR)
cargo clippy -p flora-ui --all-targets -- -D warnings   # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown # ok
cargo fmt --all --check                                 # ok
```

Residual: подключение к экранам/роутам — P6-1; a11y-прогон на screen-reader (роль `status`, объявление загрузки, separator в списках) — M1/M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 12. Alert / Pagination / Stat slice (2026-12-09)

Scope: **только component primitives** — spec, Leptos view-layer, CSS, тесты. Роуты, shell-подключение и экраны — P6-1; клиентское состояние и action-slot у alert не вводились; новые HTML-теги/Tag-варианты не добавлялись (`<nav>`, `<div>`, `<p>`, `<span>`, `<a>` уже есть в `render_contracts`).

| Слой | Что добавлено |
| --- | --- |
| Spec (`flora_ui::components`) | `AlertTone`/`AlertProps`/`alert` — root `<div>` с tone-классом, `role="alert"` для Warning/Error и `role="status"` для Info/Success, опциональный trimmed `<p class="flora-ui-alert__title">` перед обязательным `<p class="flora-ui-alert__message">`, пустой message — `InvalidAlert`; `PaginationLink`/`PaginationProps`/`pagination` — `<nav aria-label>`, previous/next только при наличии, trimmed href/label, `rel="prev"`/`rel="next"`, пустой label, отсутствие обеих ссылок и пустые поля ссылки — `InvalidPagination`; `StatProps`/`stat` — `<div>` с `<span class="flora-ui-stat__value">` и `<span class="flora-ui-stat__label">`, trimmed поля, пустое значение/подпись — `InvalidStat`; hydration root — по `node_id` у всех трёх |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Alert` (role через `match` + `.into_any()`), `Pagination`, `Stat` с теми же инвариантами (`debug_assert!`); title — `#[prop(into, default = None)] Option<String>` |
| CSS | `.flora-ui-alert(--info/success/warning/error)` на `--flora-text-secondary`/`--flora-accent`/`--flora-signal`/`--flora-signal-solid`, title/message на `--flora-white-template`; `.flora-ui-pagination` на `--flora-grid-step-fine`, link на `--flora-sPx-24`/`--flora-sPx-8`/`--flora-text-secondary` с hover на `--flora-accent`; `.flora-ui-stat` на `--flora-grid-step-fine`, value `--flora-sPx-18`, label `--flora-text-secondary`; только generated-токены |
| Экспорт | `AlertTone`/`AlertProps`/`PaginationLink`/`PaginationProps`/`StatProps` и `alert`/`pagination`/`stat` добавлены в `pub use components::{...}` (`lib.rs`) — без crate-root re-export `clippy -D warnings` падает на `dead_code` |

Проверки:

```sh
cargo test -p flora-ui                                  # 42 passed (37 baseline + 5 spec)
cargo test -p flora-ui --features leptos-ssr            # 62 passed (54 baseline + 5 spec + 3 SSR)
cargo clippy -p flora-ui --all-targets -- -D warnings   # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown # ok
cargo fmt --all --check                                 # ok
pwsh ./tools/validate_architecture_rust.ps1             # Rust architecture validation passed (79 crates)
```

Residual: подключение к экранам/роутам и серверный рендер ссылок пагинации — P6-1; a11y-прогон на screen-reader (live-роль alert/status, nav landmark, порядок ссылок) — M1/M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 13. Table / Breadcrumbs slice (2026-12-09)

Scope: **только component primitives** — spec, Leptos view-layer, CSS, тесты и аддитивное расширение `render_contracts::Tag`. Роуты, shell-подключение, клиентское состояние и экраны — P6-1. `Table` использует новые native table tags, `Breadcrumbs` — существующие `Tag::Nav`/`OrderedList`/`ListItem`/`Anchor`/`Span`.

| Слой | Что добавлено |
| --- | --- |
| Contracts (`libs/render_contracts`) | `Tag::Table`/`Caption`/`TableHead`/`TableBody`/`TableRow`/`TableHeader`/`TableCell` + `as_str` (`table`/`caption`/`thead`/`tbody`/`tr`/`th`/`td`); два additive-теста: имена вариантов и порядок сериализации table-дерева |
| Spec (`flora_ui::components`) | `TableColumn` (`new(label)`), `TableRow` (`new(cells)`), `TableProps` (`new(caption)`), `table` — `<table class="flora-ui-table">`, trimmed `<caption class="flora-ui-table__caption">`, `<thead><tr><th class="flora-ui-table__head" scope="col">`, `<tbody><tr><td class="flora-ui-table__cell">`; пустой caption, пустые columns, пустой column label и несовпадение числа cell/columns — `ComponentError::InvalidTable`; пустые cell разрешены; hydration root — по `node_id`; `BreadcrumbItem` (`link`/`current`), `BreadcrumbsProps` (`new(label)`), `breadcrumbs` — `<nav aria-label>`/`<ol>`/`<li>`, ссылка или current-span с `aria-current="page"`, ошибки `ComponentError::InvalidBreadcrumbs`, last с href остаётся ссылкой |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Table` (`caption`/`columns`/`rows`/`node_id`) с `debug_assert!` на все spec-инварианты, loops `view!` для head/body; `Breadcrumbs` (`label`/`items`/`node_id`) с `match` по `href` на link/current; hydration root — `data-flora-id` |
| CSS | `.flora-ui-table` (`width`/`border-collapse`), caption, head/cell (`padding`/`border-block-end`/`text-align`), head/cell colors; `.flora-ui-breadcrumbs__list` на `--flora-grid-step-fine`, link на `--flora-accent`/`--flora-sPx-3`, current на `--flora-text-secondary`; только generated-токены |
| Экспорт | `TableColumn`/`TableRow`/`TableProps`/`table`, `BreadcrumbItem`/`BreadcrumbsProps`/`breadcrumbs` добавлены в `pub use components::{...}` (`lib.rs`) — без crate-root re-export `clippy -D warnings` падает на `dead_code` |

Проверки:

```sh
cargo test -p render-contracts                         # 10 passed (8 baseline + 2)
cargo test -p flora-ui                                 # 46 passed (42 baseline + 2 Table + 2 Breadcrumbs)
cargo test -p flora-ui --features leptos-ssr           # 68 passed (62 baseline + 4 spec + 2 SSR)
cargo test -p flora-shell                              # 267 passed, 0 failed
cargo clippy -p render-contracts --all-targets -- -D warnings # ok
cargo clippy -p flora-ui --all-targets -- -D warnings  # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown # ok
cargo fmt --all --check                                # ok
pwsh ./tools/validate_architecture_rust.ps1            # Rust architecture validation passed (79 crates)
```

Residual: подключение Table/Breadcrumbs к экранам и роутам — P6-1; a11y-прогон на screen-reader (table semantics, nav landmark, `aria-current`) — M1/M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 14. Progress slice (2026-12-09)

Scope: **только component primitives** — spec, Leptos view-layer, CSS, тесты и аддитивное расширение `render_contracts::Tag`. Роуты, shell-подключение, клиентское состояние и экраны — P6-1. `Progress` использует новый native tag `<progress>`.

| Слой | Что добавлено |
| --- | --- |
| Contracts (`libs/render_contracts`) | `Tag::Progress` + `as_str` (`progress`); additive-тест `progress_tag_is_part_of_the_tag_set` |
| Spec (`flora_ui::components`) | `ProgressProps` (`new(label)` даёт indeterminate по умолчанию), `progress` — `<progress class="flora-ui-progress" aria-label>` с trimmed label; `Some(v)` добавляет `value`/`max="100"` и fallback-текст `{v}%`, `None` — без value/max и без текста; пустой label и value > 100 — `ComponentError::InvalidProgress`; `0` и `100` принимаются; hydration root — по `node_id` |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Progress` (`label`/`value`/`node_id`) с `debug_assert!` на непустой label и value <= 100; determinate/indeterminate branches через `match` + `.into_any()`, `value` передаётся как `Option<String>` |
| CSS | `.flora-ui-progress` на `--flora-sPx-8`/`--flora-accent` (`inline-size: 100%`); только generated-токены |
| Экспорт | `ProgressProps`/`progress` добавлены в `pub use components::{...}` (`lib.rs`); `InvalidProgress` — вариант `ComponentError` |

Проверки:

```sh
cargo test -p render-contracts                         # 11 passed (10 baseline + 1)
cargo test -p flora-ui                                 # 48 passed (46 baseline + 2 spec)
cargo test -p flora-ui --features leptos-ssr           # 71 passed (68 baseline + 2 spec + 1 SSR)
cargo test -p flora-shell                              # 267 passed, 0 failed
cargo clippy -p render-contracts --all-targets -- -D warnings # ok
cargo clippy -p flora-ui --all-targets -- -D warnings  # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown # ok
cargo fmt --all --check                                # ok
pwsh ./tools/validate_architecture_rust.ps1            # Rust architecture validation passed (79 crates)
```

Residual: подключение Progress к экранам/роутам — P6-1; a11y-прогон на screen-reader (объявление процента, indeterminate state) — M1/M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 15. Tabs / Tooltip slice (2026-12-09)

Scope: **только component primitives** – spec, Leptos view-layer, CSS и тесты на существующих тегах `Div`/`Span`/`Button`; `render_contracts` не менялся. Роуты, shell-подключение, клиентское состояние, roving tabindex и переключение панелей – P6-1/behaviour layer.

| Слой | Что добавлено |
| --- | --- |
| Contracts (`libs/render_contracts`) | без изменений – используются существующие `Tag::Div`/`Span`/`Button` и pass-through атрибуты `role`/`aria-*`/`id`/`type` |
| Spec (`flora_ui::components`) | `TabItem` (`new(id, label)`, `with_controls`), `TabsProps` (`new(label, items, active)`), `tabs` – `<div class="flora-ui-tabs">` → `<div class="flora-ui-tabs__list" role="tablist" aria-label>`, кнопки `type="button" role="tab" id aria-selected` с `aria-controls` только при `Some(controls)`; trimmed label/id/controls, без `tabindex`; `TooltipProps` (`new(id, text)`), `tooltip` – `<span class="flora-ui-tooltip" role="tooltip" id>` с trimmed текстом; ошибки `ComponentError::InvalidTabs` (пустой label, нет items, active вне диапазона, невалидный/повторный id, пустой label, пустой/невалидный controls) и `ComponentError::InvalidTooltip` (невалидный id, пустой text); hydration root – по `node_id` |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Tabs` (`label`/`items`/`active`/`node_id`) с `debug_assert!` на все spec-инварианты и `collect_view()` для кнопок; `Tooltip` (`id`/`text`/`node_id`) с `debug_assert!`; hydration root – `data-flora-id` |
| CSS | `.flora-ui-tabs__list` (`flex`/`wrap`/`gap` на `--flora-grid-step-fine`), `.flora-ui-tabs__tab` (`min-height --flora-sPx-24`, padding fine/8, transparent border/background, `--flora-text-secondary`, `font: inherit`, pointer), `.flora-ui-tabs__tab--active` (`--flora-accent`/`--flora-white-template`), `.flora-ui-tooltip` (inline-block, padding fine/8, radius `--flora-sPx-8`, `--flora-accent-dark`/`--flora-white-template`); только generated-токены |
| Экспорт | `TabItem`/`TabsProps`/`tabs`, `TooltipProps`/`tooltip` добавлены в `pub use components::{...}` (`lib.rs`); `InvalidTabs`/`InvalidTooltip` – варианты `ComponentError` |

Проверки:

```sh
cargo test -p render-contracts                         # 11 passed (baseline)
cargo test -p flora-ui                                 # 52 passed (48 baseline + 4 spec)
cargo test -p flora-ui --features leptos-ssr           # 77 passed (71 baseline + 4 spec + 2 SSR)
cargo test -p flora-shell                              # 267 passed, 0 failed
cargo clippy -p flora-ui --all-targets -- -D warnings  # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown # ok
cargo fmt --all --check                                # ok
pwsh ./tools/validate_architecture_rust.ps1            # Rust architecture validation passed (79 crates)
```

Residual: подключение Tabs/Tooltip к экранам/роутам и behaviour layer (roving tabindex, переключение панелей, показ тултипа) – P6-1; a11y-прогон на screen-reader (tablist/tooltip semantics) – M1/M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 16. Dialog / Menu / RadioGroup slice (2026-12-09)

Scope: **только component primitives** – spec, Leptos view-layer, CSS и тесты на существующих тегах `Div`/`Paragraph`/`Button`/`Input`/`Label`; `render_contracts` не менялся. Роуты, shell-подключение, клиентское поведение (focus trap, roving tabindex, keyboard-навигация меню) – behaviour layer/P6-1.

| Слой | Что добавлено |
| --- | --- |
| Contracts (`libs/render_contracts`) | без изменений – используются существующие `Tag::Div`/`Paragraph`/`Button`/`Input`/`Label` и pass-through атрибуты `role`/`aria-*`/`id`/`for`/`type`/`name`/`value`/`checked` |
| Spec (`flora_ui::components`) | `DialogProps` (`new(label, body)` → `title: None`, `modal: true`), `dialog` – `<div class="flora-ui-dialog" role="dialog" aria-label>` с `aria-modal="true"` только при `modal`, optional trimmed title перед trimmed body, hydration root; `MenuItem` (`new`, `danger`), `MenuProps` (`new`), `menu` – `<div class="flora-ui-menu" role="menu" aria-label>` с `<button class="flora-ui-menu__item[--danger]" type="button" role="menuitem">`, без `tabindex`; `RadioOption` (`new` → `checked: false`), `RadioGroupProps` (`new`), `radio_group` – `<div class="flora-ui-radio-group" role="radiogroup" aria-label>` с `<div class="flora-ui-radio-row">` → `<input class="flora-ui-radio" type="radio" id name value [checked]>` + `<label class="flora-ui-radio__label" for>`; ошибки `ComponentError::InvalidDialog`/`InvalidMenu`/`InvalidRadioGroup` на пустые label/body/title, пустой items/item label, невалидный/повторный option id, пустые value/label и более одного checked |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Dialog` (`label`/`body`/`title`/`modal`/`node_id`) с `debug_assert!` на все spec-инварианты и `Option`-вью для title; `Menu` (`label`/`items`/`node_id`) с `debug_assert!` и `collect_view()` для пунктов; `RadioGroup` (`label`/`name`/`options`/`node_id`) с `debug_assert!` и `collect_view()` для строк, `checked` передаётся как boolean-атрибут; hydration root – `data-flora-id` |
| CSS | `.flora-ui-dialog` (`padding --flora-grid-step`, `--flora-accent-dark`, radius `--flora-sPx-8`), title/body; `.flora-ui-menu` (`flex column`, gap/padding fine, `--flora-accent-dark`, radius), `.flora-ui-menu__item` (start, padding fine/8, transparent, `font: inherit`, pointer), `--danger` на `--flora-signal`; `.flora-ui-radio-group`/`.flora-ui-radio-row`, `.flora-ui-radio` (`--flora-sPx-18`, `--flora-accent`), `.flora-ui-radio__label`; только generated-токены |
| Экспорт | `DialogProps`/`dialog`, `MenuItem`/`MenuProps`/`menu`, `RadioOption`/`RadioGroupProps`/`radio_group` добавлены в `pub use components::{...}` (`lib.rs`); `InvalidDialog`/`InvalidMenu`/`InvalidRadioGroup` – варианты `ComponentError` |

Проверки:

```sh
cargo test -p render-contracts                         # 11 passed (baseline)
cargo test -p flora-ui                                 # 58 passed (52 baseline + 6 spec)
cargo test -p flora-ui --features leptos-ssr           # 86 passed (77 baseline + 6 spec + 3 SSR)
cargo test -p flora-shell                              # 267 passed, 0 failed
cargo clippy -p flora-ui --all-targets -- -D warnings  # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown # ok
cargo fmt --all --check                                # ok
pwsh ./tools/validate_architecture_rust.ps1            # Rust architecture validation passed (79 crates)
```

Residual: подключение Dialog/Menu/RadioGroup к экранам/роутам и behaviour layer (focus trap, roving tabindex, keyboard-навигация меню) – P6-1; a11y-прогон на screen-reader (dialog/menu/radiogroup semantics) – M1/M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 17. Switch / Toast slice (2026-12-09)

Scope: **только component primitives** – spec, Leptos view-layer, CSS и тесты на существующих тегах `Label`/`Input`/`Span`/`Div`/`Paragraph`; `render_contracts` не менялся. Роуты, shell-подключение и поведение (auto-dismiss, timers, focus management) – behaviour layer/P6-1.

| Слой | Что добавлено |
| --- | --- |
| Contracts (`libs/render_contracts`) | без изменений – используются существующие `Tag::Label`/`Input`/`Span`/`Div`/`Paragraph` и pass-through атрибуты `type`/`role`/`name`/`checked`/`aria-hidden` |
| Spec (`flora_ui::components`) | `SwitchProps` (`new(label, name)` → `checked: false`), `switch` – `<label class="flora-ui-switch">` → `<input class="flora-ui-switch__input" type="checkbox" role="switch" name [checked]>` + `<span class="flora-ui-switch__track" aria-hidden="true">` + trimmed `<span class="flora-ui-switch__label">`, без `tabindex` и inline style; пустой label и невалидный name – `ComponentError::InvalidSwitch`; `ToastTone` (`Info`/`Success`/`Warning`/`Error`, `modifier`), `ToastProps` (`new(tone, message)` → `title: None`, `with_title`), `toast` – `<div class="flora-ui-toast flora-ui-toast--<tone>" role>` (`alert` для Warning/Error, `status` для Info/Success), optional trimmed `<p class="flora-ui-toast__title">` перед обязательным trimmed `<p class="flora-ui-toast__message">`; пустой message и blank title – `ComponentError::InvalidToast`; hydration root – по `node_id` |
| Leptos (`leptos-ssr`/`leptos-hydrate`) | `Switch` (`label`/`name`/`checked`/`node_id`) с `debug_assert!` на непустой label и безопасный name; `Toast` (`message`/`tone`/`title`/`node_id`) с `debug_assert!` и role через `match` + `.into_any()`; hydration root – `data-flora-id` |
| CSS | `.flora-ui-switch`/`__input`/`__track`/`__track::after`/`__label` на `--flora-grid-step-fine`/`--flora-sPx-2`/`--flora-sPx-18`/`--flora-sPx-10`/`--flora-gray`/`--flora-white-template`/`--flora-accent`, включённое состояние и focus-ring через соседний sibling (`:checked`, `:focus-visible`); `.flora-ui-toast(--info/success/warning/error)` на `--flora-grid-step(-fine)`/`--flora-sPx-8`/`--flora-accent-dark`/`--flora-text-secondary`/`--flora-accent`/`--flora-signal`/`--flora-signal-solid`; только generated-токены |
| Экспорт | `SwitchProps`/`switch`, `ToastProps`/`ToastTone`/`toast` добавлены в `pub use components::{...}` (`lib.rs`); `InvalidSwitch`/`InvalidToast` – варианты `ComponentError` |

Проверки:

```sh
cargo test -p flora-ui                                 # 63 passed (58 baseline + 5 spec)
cargo test -p flora-ui --features leptos-ssr           # 93 passed (86 baseline + 5 spec + 2 SSR)
cargo clippy -p flora-ui --all-targets -- -D warnings  # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo check --target wasm32-unknown-unknown -p flora-ui --features leptos-hydrate # ok
cargo fmt --all --check                                # ok
pwsh ./tools/validate_architecture_rust.ps1            # Rust architecture validation passed (79 crates)
node tools/check_path_names.mjs                        # ok (3517 paths; baseline 0)
node tools/doc_lint.mjs                                # 152 files, 0 broken
```

Residual: подключение Switch/Toast к экранам/роутам и behaviour layer (auto-dismiss, timers, focus management, live-region announcements) – P6-1; a11y-прогон на screen-reader (switch role, live role alert/status) – M1/M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 18. i18n MF1 parity matrix (2026-12-09)

Scope: **только тесты** – новый integration test `apps/_shared/ui/tests/i18n_mf1_parity.rs` поверх публичного API `flora_ui::i18n` (`parse_catalog`, `render`, `render_with_fallback`, `Catalog`, `I18nError`, `Locale`) и `flora_tokens::parse_message`; новых зависимостей нет. Форматтер и существующие unit-тесты `apps/_shared/ui/src/i18n.rs`, `libs/flora_tokens/**`, `render_contracts`, компоненты и README не менялись; закрытый MF1-список (P4-1a, choice 42) не расширялся.

| Линза матрицы | Что покрыто |
| --- | --- |
| Cardinal en | 0/1/2 → `one` только для 1, остальные `other` |
| Cardinal ru | 1 `one`, 2/4 `few`, 5/11/25/111 `many`, 21/101 `one` (последняя цифра 1, кроме 11), 22 `few`, 1.5 `other` |
| Cardinal ar | 0 `zero`, 1 `one`, 2 `two`, 3/10/103 `few`, 11/99 `many`, 100/101 `other` |
| `#` и offset | `#` печатает effective-число после `offset` (`offset:2`, count 3 → `1`, count 4 → `2`); целые без дробной части (`1.0` → `1`), дроби сохраняются (`2.5`) |
| Exact `=N` | `=1`/`=2` перекрывают CLDR-категорию в en и ar (в ar `=2` перекрывает `two`) |
| Ordinal en | 1 `one`, 2 `two`, 3 `few`, 4/11/12/13 `other`, 21 `one`, 22 `two`, 23 `few` |
| Ordinal ru/ar | все проверенные значения (ru 1–23, ar 1–103) → `other` |
| Полные case-наборы | en `one/other`, ru `one/few/many/other`, ar `zero/one/two/few/many/other` – точная строка рендера, включая русские и арабские формы |
| Placeholder / plain text | `{name}` и plain text проходят без изменений во всех локалях; два плейсхолдера и повторное использование имени; плейсхолдер внутри plural-кейса |
| Fallback | ключ только в en → `render_with_fallback(Locale::Ru, ru, Some(en), …)` рендерит en с английскими plural-правилами (21 → `# items`, не ru `one`); присутствующий ru-ключ приоритетнее fallback |
| Fallback ar / missing key | для `ar` fallback не определён → `I18nError::MissingKey` даже при наличии en-каталога; ключ отсутствует в обоих каталогах → `I18nError::MissingKey`; у `en` fallback тоже нет |
| Ошибки рендера | отсутствующее значение plural/placeholder → `I18nError::MissingPlaceholder`; нечисловой plural-аргумент → `I18nError::InvalidNumber` |
| Закрытый парсер | `{n, select, …}`, `{n, number}`, `{d, date}`, `{t, time}`, markup `<b>…</b>`, `#` вне plural, plural без `other` → `parse_catalog` = `I18nError::Catalog`; валидный JSON-каталог с `{name}` парсится и рендерится |

Расхождений реализации с CLDR-категориями en/ru/ar в матрице не обнаружено: все ожидания заданы по CLDR и прошли без правок форматтера. Тесты разбиты по темам (13 `#[test]`), имена английские.

Проверки:

```sh
CARGO_INCREMENTAL=0 cargo test -p flora-ui                                              # 63 + 13 passed
CARGO_INCREMENTAL=0 cargo test -p flora-ui --features leptos-ssr                        # 93 + 13 passed
CARGO_INCREMENTAL=0 cargo clippy -p flora-ui --all-targets -- -D warnings               # ok
CARGO_INCREMENTAL=0 cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo fmt --all && cargo fmt --all --check                                              # ok
node tools/doc_lint.mjs                                                                 # 152 files, 0 broken
node tools/check_path_names.mjs                                                         # ok (baseline 0)
```

Residual: integration матрицы в поведение экранов (роуты, server adapter, negotiated locale) и a11y-прогон – P6-1/M1-M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 19. Token-only CSS gate (2026-12-09)

Scope: **только тесты** – новый integration test `apps/_shared/ui/tests/token_only_css.rs` поверх публичного `flora_ui::COMPONENT_CSS`; новых зависимостей нет. `src/components.rs`, `src/style_props.rs`, `src/leptos_view.rs`, `src/lib.rs`, существующие unit-тесты и README не менялись; CSS не правился – гейт прошёл на текущем `COMPONENT_CSS`.

| Линза гейта | Что проверяется |
| --- | --- |
| Наличие токенов | `COMPONENT_CSS` непустой и содержит `var(--flora-` |
| Raw-цвета | нет `#` + 3/4/6/8 hex-цифр; нет `rgb(`/`rgba(`/`hsl(`/`hsla(` без учёта регистра |
| Внешние ресурсы / CSP | нет `url(`, `@import`, `expression(` без учёта регистра |
| Диагностика | сообщение о падении содержит номер строки CSS и фрагмент вокруг найденного места |

Hex-сканирование идёт по байтам (`#` + run из `is_ascii_hexdigit`), текстовые запреты – по ASCII-lowercase копии (`match_indices`), поэтому регистр не влияет на результат. `expression(` включён как script-in-CSS устаревшего IE: он нарушает тот же CSP-safe контракт, что и внешние ресурсы. Гейт разбит на 3 `#[test]` с английскими именами и дополняет unit-тест `component_css_uses_only_generated_tokens` (тот проверяет, что каждый `var(--…)` определён в `flora-tokens`).

Проверки:

```sh
CARGO_INCREMENTAL=0 cargo test -p flora-ui                                              # 63 + 13 + 3 passed
CARGO_INCREMENTAL=0 cargo test -p flora-ui --features leptos-ssr                        # 93 + 13 + 3 passed
CARGO_INCREMENTAL=0 cargo clippy -p flora-ui --all-targets -- -D warnings               # ok
CARGO_INCREMENTAL=0 cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo fmt --all && cargo fmt --all --check                                              # ok
node tools/doc_lint.mjs                                                                 # 152 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations
node tools/check_path_names.mjs                                                         # path-names: ok (3521 paths; baseline 0)
```

Residual: генерация CSS/паритет токенов с `apps/web` и a11y-прогон – P4-1b/P6-1/M1-M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 20. Shipped i18n catalog structural gate (2026-12-09)

Scope: **только тесты** – новый integration test `apps/_shared/ui/tests/i18n_catalog_gate.rs` поверх публичного `flora_ui::i18n::{parse_catalog, Catalog}` и типа `flora_tokens::MessagePart`; новых зависимостей нет. Каталоги `i18n/{en,ru,ar}/common.json`, форматтер `apps/_shared/ui/src/i18n.rs`, существующие тесты, `Cargo.toml` и README не менялись; закрытый MF1-список (P4-1a, choice 42) не расширялся.

Контракт: каталоги грузятся `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../i18n/<locale>/common.json"))`, то есть ровно shipped-файлы, а не embedded-копии `flora-tokens`. Ошибка парсинга паникует с локалью и сообщением `I18nError::Catalog`.

| Линза гейта | Что проверяется |
| --- | --- |
| Парсинг | каждый из трёх каталогов парсится `flora_ui::i18n::parse_catalog` внутри закрытого MF1-подмножества |
| Непустота | каждый каталог содержит хотя бы один ключ |
| Key parity | наборы ключей `en`/`ru`/`ar` совпадают; при расхождении сообщение перечисляет missing/extra keys для `ru` и `ar` относительно `en` |
| Placeholder parity | по каждому ключу множество `{name}` собирается рекурсивно по `Vec<MessagePart>`, включая placeholder'ы внутри plural-кейсов |
| Plural parity | по каждому ключу множество `Plural { var, ordinal }` собирается рекурсивно, включая вложенные plural |
| Locale-specific | case-наборы и CLDR-категории (`en one/other`, `ru one/few/many/other`, `ar zero/one/two/few/many/other`) не сравниваются |
| Negative self-check | синтетическая пара каталогов: отсутствующий ключ, отсутствующий `{name}`, переименованная plural-переменная – каждый компаратор обязан назвать ключ; идентичные каталоги дают пустой список |

На shipped-каталогах (267 ключей в каждом, единственный plural-ключ – `chat.items.count` с переменной `count`) гейт зелёный: 4 `#[test]` с английскими именами. Известное поведение: placeholder, встречающийся только в locale-exclusive plural-кейсе (например, `ar zero`), гейт посчитает drift'ом; сегодня таких placeholder'ов в каталогах нет.

Проверки:

```sh
CARGO_INCREMENTAL=0 cargo test -p flora-ui                                              # 63 + 4 + 13 + 3 passed
CARGO_INCREMENTAL=0 cargo test -p flora-ui --features leptos-ssr                        # 93 + 4 + 13 + 3 passed
CARGO_INCREMENTAL=0 cargo clippy -p flora-ui --all-targets -- -D warnings               # ok
CARGO_INCREMENTAL=0 cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings # ok
cargo fmt --all --check                                                                 # ok
node tools/doc_lint.mjs                                                                 # 152 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations
node tools/check_path_names.mjs                                                         # path-names: ok (3522 paths; baseline 0)
```

Residual: RTL/long strings и negotiated-locale рендер на экранах – P6-1/M1-M2; parity Kotlin/Swift-каталогов – P7-4b; full Tier 1 остаётся. **Изменения не закоммичены.**

## 21. People view: Avatar / EmptyState adoption + ssr-only test profile repair (2026-12-09)

Scope: **только adoption** уже отгруженных `flora-ui` primitives в существующем SSR-маршруте `/people` и ремонт дефолтного тестового профиля крейта `social-web-view`. Компоненты `apps/_shared/ui/**` заморожены и не менялись; `Avatar` (`apps/_shared/ui/src/leptos_view.rs` L521) и `EmptyState` (L628) подключены как есть. Новых компонентов, пропсов, зависимостей, маршрутов и изменений CSS/спеки нет; разметка notifications/feed/profile не тронута.

| Файл | Изменение |
| --- | --- |
| `apps/social_web/view/src/leptos_view.rs` | `person_card` внутри существующих `Card`/`Stack` теперь первым ребёнком рендерит `<Avatar display_name=person.name.clone() initials=avatar_initials(&person.name)/>` (default Medium). Приватный `avatar_initials(name: &str) -> Option<String>` берёт первый `char` до двух whitespace-слов и uppercas'ит их (Unicode-safe); пустое имя даёт `None`. Имя/хэндл/био/ссылка и hydration-ids не менялись. |
| `apps/social_web/view/src/leptos_view.rs` | `people_children` при `Some(empty)` рендерит `<EmptyState title=empty/>` (нативные `<section><h2 class="flora-ui-empty-state__title">`) вместо прежнего `<p class="flora-page__intro">`. `found`-абзац, clear-ссылка, форма, `list id` и разметка списка не менялись. |
| `apps/social_web/view/src/leptos_view.rs` (tests) | Добавлен SSR-тест `people_render_avatars_and_the_empty_state`: непустая выдача – 3 карточки с `flora-ui-avatar flora-ui-avatar--medium`, `role="img" aria-label="Alice"`, fallback-инициал `A`, аватар стоит перед именем в карточке; `q=nobody` – `<section class="flora-ui-empty-state">` с `<h2 class="flora-ui-empty-state__title">`, `Found: 0`, списка нет. Существующие тесты и их assertions не изменялись. |
| `apps/social_web/view/src/content.rs` (tests) | `settings_resolve_security_forms_and_redact_secrets` и `post_redirect_status_selects_a_localized_notice` помечены `#[cfg(feature = "leptos-ssr")]`: оба вызывают `resolve(Route::Settings)`, который в дефолтном профиле намеренно возвращает `ContentError::MissingSettingsForm` (`#[cfg(not(feature = "leptos-ssr"))]`). Тесты не удалены и не ослаблены; под `--features leptos-ssr` выполняются и проходят. Уникальных helper'ов у них нет – общий `data` не гейтился. |

Проверки (2026-12-09):

```sh
CARGO_INCREMENTAL=0 cargo test -p social-web-view
# running 29 tests ... test result: ok. 29 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
# (baseline: 29 passed / 2 failed – ssr-only тесты; дефолтный профиль теперь зелёный)

CARGO_INCREMENTAL=0 cargo test -p social-web-view --features leptos-ssr
# running 43 tests ... test result: ok. 43 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
# (42 до добавления people-теста; оба ssr-gated content-теста выполняются)

CARGO_INCREMENTAL=0 cargo clippy -p social-web-view --all-targets -- -D warnings
# Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.15s

CARGO_INCREMENTAL=0 cargo clippy -p social-web-view --features leptos-ssr --all-targets -- -D warnings
# Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.01s

CARGO_INCREMENTAL=0 cargo check -p social-web-view --features leptos-hydrate
# Finished `dev` profile [unoptimized + debuginfo] target(s) in 11.28s

cargo fmt --all --check
# ok (exit 0)

node tools/doc_lint.mjs
# doc-lint: 152 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations

node tools/check_path_names.mjs
# path-names: ok (3522 paths; baseline 0)
```

Residual: `PersonCard` не несёт image URL, поэтому Avatar всегда рендерит initials-fallback; реальные аватары ждут контракт данных. Визуальная проверка RTL/long-name на экране – P6-1/M1-M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 22. Profile view: Avatar / EmptyState adoption on `/profile`, own `/profile` and `/feed` (2026-12-09)

Scope: **только adoption** уже отгруженных `flora-ui` primitives в существующих SSR-маршрутах `/profile`, own `/profile` и `/feed` (P4-1b adoption slice 2, follow-up of §21). Компоненты `apps/_shared/ui/**` заморожены и не менялись; `Avatar` (`apps/_shared/ui/src/leptos_view.rs` L521) и `EmptyState` (L628) подключены как есть. Content model (`content.rs`), notifications, compose-форма, people-маркап, манифесты и i18n-каталоги не менялись; новых компонентов, пропсов, зависимостей и маршрутов нет.

| Файл | Изменение |
| --- | --- |
| `apps/social_web/view/src/leptos_view.rs` | `profile_children`: первым ребёнком перед `heading(name)` рендерится `<Avatar display_name=name.clone() initials=avatar_initials(&name)/>` (default Medium); используется существующий приватный helper из §21. `h1`, handle/bio/posts-заголовок, список, back-ссылка и hydration ids не менялись. |
| `apps/social_web/view/src/leptos_view.rs` | `profile_own_children`: тот же `<Avatar .../>` перед `heading(name)`; viewer-заголовок, public/people/settings-ссылки, список и hydration ids не менялись. |
| `apps/social_web/view/src/leptos_view.rs` | `feed_children`, `profile_children`, `profile_own_children`: при `Some(empty)` рендерится `<EmptyState title=empty/>` (нативные `<section class="flora-ui-empty-state">` + `<h2 class="flora-ui-empty-state__title">`) вместо прежнего `<p class="flora-page__intro">{empty}</p>`. Абзацы `intro`/`found`, пагинация, compose-ссылка, `list id` и разметка списков не менялись. |
| `apps/social_web/view/src/leptos_view.rs` (tests) | Добавлен SSR-тест `profiles_render_the_owner_avatar_and_the_empty_state`: (a) `/profile/alice` и own `/profile` рендерят `flora-ui-avatar flora-ui-avatar--medium` с `role="img" aria-label="Alice"` и fallback-инициалом `A`; (b) аватар стоит перед `<h1` в обоих случаях; (c) пустая лента (page 3, end-to-end через `resolve`) рендерит `<section class="flora-ui-empty-state">` с `<h2 ...>No posts yet</h2>` и без `flora-ui-list flora-feed__list`; пустые profile/own-profile ветки (pilot-фикстуры всегда с постами) рендерятся напрямую из content model и дают EmptyState без списка. Существующие тесты и их assertions не изменялись. |

Замечание по post cards: аватары в карточки ленты не добавлены намеренно – `PostCard.author` это URL-сегмент, а не display name; источник display name для ленты – отдельное решение контракта данных.

Проверки (2026-12-09):

```sh
CARGO_INCREMENTAL=0 cargo test -p social-web-view
# running 29 tests ... test result: ok. 29 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
# (leptos_view feature-gated в дефолтном профиле – счётчик не менялся)

CARGO_INCREMENTAL=0 cargo test -p social-web-view --features leptos-ssr
# running 44 tests ... test result: ok. 44 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
# (43 до добавления profile-теста)

CARGO_INCREMENTAL=0 cargo clippy -p social-web-view --all-targets -- -D warnings
# Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.16s

CARGO_INCREMENTAL=0 cargo clippy -p social-web-view --features leptos-ssr --all-targets -- -D warnings
# Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.05s

cargo fmt --all --check
# ok (exit 0)

node tools/doc_lint.mjs
# doc-lint: 153 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations

node tools/check_path_names.mjs
# path-names: ok (3523 paths; baseline 0)
```

Residual: `ProfileContent`/`ProfileOwnContent` не несут image URL, поэтому Avatar всегда рендерит initials-fallback; реальные аватары ждут контракт данных. Визуальная проверка RTL/long-name на экране – P6-1/M1-M2; full Tier 1 остаётся. **Изменения не закоммичены.**

## 23. Compose view: Textarea adoption on `/feed/compose` (2026-12-09)

Scope: **только adoption** уже отгруженного `flora-ui` primitive `Textarea` в существующем SSR-маршруте `/feed/compose` (P4-1b adoption slice, plan part 121a). Компоненты `apps/_shared/ui/**` заморожены и не менялись; `Textarea` (`apps/_shared/ui/src/leptos_view.rs` L216) подключён как есть. `apps/social_web/view/src/content.rs`, `apps/social_web/server/**`, i18n-каталоги, CSS, маршруты и манифесты не менялись; новых компонентов, пропсов, зависимостей и маршрутов нет.

| Файл | Изменение |
| --- | --- |
| `apps/social_web/view/src/leptos_view.rs` | `compose_children` вместо ручных `<label>`/`<textarea>`/`<p hint>`/`<p error>` рендерит `<Textarea id="compose-content" name="content" label=label.clone() value=Some(value) rows=8 max_length=Some(u32::try_from(max_length).unwrap_or(u32::MAX)) required=true hint=Some(hint) error=error/>`. Компонент сам выводит `compose-content-hint`/`compose-content-error`, `role="alert"` на ошибке, `aria-describedby` только из существующих id и `aria-invalid="true"` только при ошибке. `Form` (action, POST, `aria-label`), порядок четырёх hidden-полей (`__flora_form_id`, `__flora_form_token`, `__flora_csrf`, `__flora_website=""`), submit-`Button`, cancel-ссылка, heading/intro и hydration-атрибуты не менялись. Единственный визуальный delta – класс `flora-ui-input--invalid` в error-состоянии (token-only CSS уже отгружен). |
| `apps/social_web/view/src/leptos_view.rs` | Импорт `Textarea` вынесен в `#[cfg(feature = "leptos-ssr")] use flora_ui::leptos_view::Textarea;`: compose SSR-only, без гейта `cargo check --features leptos-hydrate` даёт unused import warning. |
| `apps/social_web/view/src/leptos_view.rs` (tests) | Добавлен SSR-тест `compose_renders_the_shared_textarea_with_the_error_contract`: error-случай – классы `flora-ui-input flora-ui-textarea flora-ui-input--invalid`, `for`/`id`/`name`/`rows="8"`/`maxlength="5000"`, `required`, `aria-invalid="true"`, `aria-describedby="compose-content-hint compose-content-error"`, id hint/error, тексты `Up to 5000 characters.` и `Write something before publishing.`, `role="alert"`, черновик `Draft text` в `<textarea>`, hidden-поля в исходном порядке, `action="/feed/compose"`, `method="post"`, `aria-label="Post text"`, ровно один submit внутри compose-формы с `Publish`, cancel-ссылка `/feed`; no-error случай – классы без invalid, `aria-invalid` отсутствует, `aria-describedby="compose-content-hint"` и нет `compose-content-error`. Существующие тесты не изменялись и не ослаблялись. |

Server-тест `the_page_is_private_ssr_only_and_renders_one_form` (`apps/social_web/server/src/compose.rs`) продолжает проверять `<textarea`, `name="content"` и `maxlength="5000"` на реальном SSR-ответе и проходит.

Проверки (2026-12-09):

```sh
cargo test -p social-web-view --quiet
# running 29 tests ... test result: ok. 29 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
# (baseline 29 – дефолтный профиль без leptos_view tests)

cargo test -p social-web-view --features leptos-ssr --quiet
# running 45 tests ... test result: ok. 45 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
# (44 до нового compose-теста)

cargo clippy -p social-web-view --all-targets -- -D warnings
# Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.19s

cargo clippy -p social-web-view --features leptos-ssr --all-targets -- -D warnings
# Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.89s

cargo check -p social-web-view --features leptos-hydrate
# Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.59s

cargo test -p social-web-server --quiet
# 62 + 6 + 1 + 7 + 16 + 4 passed; 0 failed across all test binaries

cargo fmt --all --check
# ok (exit 0)

node tools/doc_lint.mjs
# doc-lint: 156 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted, 0 numeric TTL violations, 0 cross-doc violations

node tools/check_path_names.mjs
# path-names: ok (3532 paths; baseline 0)
```

Residual: браузерная/a11y-проверка `/feed/compose` (пустой/валидный/превышающий лимит ввод, фокус и hint/error wiring в реальном DOM) **не выполнена** – dev server в этой сессии не поднимался. Визуальный delta ограничен invalid-классом на уже отгруженном token-only CSS; скриншот-проверка остаётся за P6-1/M1-M2. **Изменения не закоммичены.**

## 24. List `aria_live` contract extension (2026-12-09)

Scope: additive-расширение замороженного `List` под Tier 1 `/notifications` («SSR inbox + live refresh», `documents/plan/committed_routes.md:25`). Компонент уже отгружен; менялись только `ListProps`/`List` и их тесты. Потребитель (`/notifications`) в этом срезе **не подключён** — adoption остаётся следующим P6-1/P4-1b срезом.

| Файл | Изменение |
| --- | --- |
| `apps/_shared/ui/src/components.rs` | `ListProps.aria_live: Option<String>` (после `aria_label`; `Default` → `None`); `list()` эмитит `aria-live` только для непустого после `trim` значения, пустое/пробельное молча пропускается (как у `aria_label`). Новый тест `list_emits_aria_live_only_for_a_non_blank_value`: `polite`, `None`, пробелы, `assertive` с trim. |
| `apps/_shared/ui/src/leptos_view.rs` | `List` получает `#[prop(default = None)] aria_live: Option<String>`; та же trim/empty-гейт-логика; `aria-live` на обеих ветках `<ul>`/`<ol>`. Два новых SSR-теста: unordered и ordered — `Some("polite")`, `None`, пустая строка, padded `assertive`. |

`aria_label`, `plain`, `class`, `node_id`, children и классы списка не менялись; CSS/i18n/маршруты/зависимости не тронуты. Spec-путь и Leptos-путь дают одинаковый атрибут для непустого токена; контрол-символы остаются валидацией spec-пути.

Проверки (2026-12-09):

```sh
cargo test -p flora-ui --quiet
# 64 + 4 + 13 + 3 passed; 0 failed (84, +1 spec-тест; baseline 83)

cargo test -p flora-ui --features leptos-ssr --quiet
# 96 + 4 + 13 + 3 passed; 0 failed (116, +3; baseline 113)

cargo clippy -p flora-ui --all-targets -- -D warnings
# pass

cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings
# pass

cargo fmt --all --check
# ok

node tools/doc_lint.mjs
# doc-lint: 156 markdown files, 0 broken links, 0 numeric TTL, 0 cross-doc

node tools/check_path_names.mjs
# path-names: ok (3532 paths; baseline 0)
```

Residual: live-region adoption на `/notifications` (замена hand-rolled `<ul aria-live="polite">`), browser/a11y проверка объявления списка и обновления — P6-1/M1-M2. **Изменения не закоммичены.**

2026-12-10 (decision): adoption `List` на `/notifications` — **won't-do**. Hand-rolled `<ul>` уже несёт `id`, `aria-label`, `aria-live="polite"` и `data-flora-label-error`, на котором держится live-refresh (`apps/social_web/view/src/leptos_view.rs:720-728`); компонент `List` умеет `node_id`/`aria_live`, но не умеет `data-flora-label-error`. Расширять общий контракт ради одного маршрута не оправдано; повторное рассмотрение — только если появится второй потребитель или generic `data_attrs` prop в `List`.

## 25. Pagination `status` / `class` / per-link `node_id` contract (2026-12-09)

Scope: additive-расширение замороженного `Pagination` под Tier 1 `/feed`, где вид рендерит видимый статус «Page N of M» между ссылками и `data-flora-id` на каждой ссылке (`apps/social_web/view/src/leptos_view.rs:938-963`). Компонент менялся только в `Pagination*`; adoption на `/feed` — следующий срез.

| Файл | Изменение |
| --- | --- |
| `apps/_shared/ui/src/components.rs` | `PaginationLink.node_id: Option<NodeId>` (`new` → `None`, builder `with_node_id`); `PaginationProps.status: Option<String>` и `class: String`; `pagination_anchor` пишет `data-flora-id`; `pagination` рендерит `previous → status → next`, status-спан `<span class="flora-ui-pagination__status">` только для непустого после trim, `class` добавляется к `flora-ui-pagination`. 3 новых spec-теста: status/class/per-link id, отсутствие status при `None`/пробелах, link без id. |
| `apps/_shared/ui/src/leptos_view.rs` | `Pagination` получает `#[prop(default = None)] status` и `#[prop(into, default = String::new())] class`; тот же порядок/класс/`data-flora-id`; 3 новых SSR-теста (status + ids + класс, `None`/blank status, link без id). |

`rel="prev"/"next"`, `flora-ui-pagination__link`, trim href/label, `InvalidPagination` и порядок prev/next сохранены. `COMPONENT_CSS`/`PAGE_CSS`, i18n, маршруты и зависимости не менялись; status-спан пока без нового CSS-правила (как и текущий `.flora-pagination__status`).

Проверки (2026-12-09):

```sh
cargo test -p flora-ui --quiet
# 67 + 4 + 13 + 3 passed; 0 failed (87, +3 spec-теста; baseline 84)

cargo test -p flora-ui --features leptos-ssr --quiet
# 102 + 4 + 13 + 3 passed; 0 failed (122, +3 spec + 3 Leptos; baseline 116)

cargo clippy -p flora-ui --all-targets -- -D warnings
# pass

cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings
# pass

cargo fmt --all --check
# ok

node tools/doc_lint.mjs
# 156 markdown files, 0 broken links, 0 numeric TTL, 0 cross-doc

node tools/check_path_names.mjs
# ok (3532 paths; baseline 0)
```

Residual: adoption `Pagination` на `/feed` (class=`flora-pagination`, сохранение статуса и hydration ids), решение по `aria-live` для асинхронного статуса и возможный общий helper деривации link id — следующие срезы P4-1b/P6-1. **Изменения не закоммичены.**

2026-12-10 (decision): `Pagination` на `/feed` — **не adopt'ить chip-скин; оставить hand-rolled и добавить `rel="prev"/"next"`**. Hand-rolled уже даёт `<nav aria-label>`, порядок `previous → status → next` и `data-flora-id`; не хватает только `rel`, который компонент добавляет (`components.rs:1821-1837`). Adopt сменил бы видимый скин на chip с рамкой (`.flora-ui-pagination__link`, border/padding) и потребовал бы `link_class` в контракте — это продуктово-дизайновая дельта, не техническая необходимость. Реализация `rel` в `pagination_view` (`apps/social_web/view/src/leptos_view.rs:938-963`) — следующий шаг, решением не выполняется; если chip-скин будет выбран продуктово — adopt с аддитивным `link_class`.

## 26. W6b component/snapshot + a11y component matrix (2026-12-09)

Scope: закрыть артефакты ADR-04, которых не было после wave 120b — `component/snapshot` эталон и a11y-матрица компонентов. Production-код, CSS, i18n и маршруты не менялись.

| Файл | Изменение |
| --- | --- |
| `apps/_shared/ui/tests/component_artifacts.rs` (new) | 2 integration-теста: `component_html_snapshot_matches_golden` — канонический `Element` каждого из 33 builder'ов сериализуется детерминированно и сравнивается с golden побайтно; `component_a11y_matrix` — статическая матрица (root tag + role/aria + exact-count потомков) проверяется обходом `Element`-дерева. Alternate-состояния: `alert[info]`, `avatar[initials]`, `badge[dot]`, `divider[horizontal]`, `progress[indeterminate]`, `toast[error]`. Golden обновляется только `FLORA_UI_UPDATE_SNAPSHOTS=1`; на чтении нормализуется только `CRLF→LF`. |
| `apps/_shared/ui/tests/snapshots/component_html.txt` (new) | Golden: 33 секции `## <component>` в алфавитном порядке, LF, 7392 B; mini `data-flora-id` закрепляет `NodeId::from_domain_key`. |
| `documents/plan/flora_ui_a11y_matrix.md` (new) | Таблица 33 строк: Component, Root tag, Role/ARIA contract, Evidence `component_a11y_matrix[<component>]`. |

Проверки (2026-12-09):

```sh
cargo test -p flora-ui --quiet
# 67 + 2 + 4 + 13 + 3 = 89 passed; 0 failed

cargo test -p flora-ui --features leptos-ssr --quiet
# 102 + 2 + 4 + 13 + 3 = 124 passed; 0 failed

cargo clippy -p flora-ui --all-targets -- -D warnings
# pass

cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings
# pass

cargo fmt --all --check
# ok

node tools/doc_lint.mjs
# doc-lint: 157 markdown files, 0 broken links, 0 numeric TTL, 0 cross-doc

node tools/check_path_names.mjs
# path-names: ok (3535 paths; baseline 0)
```

Residual: golden чувствителен к любой правке `components.rs` (регенерация с review диффа); void-набор и escaping дублируют host-рендерер в тесте (вынос в `render_contracts` — отдельное решение). **Изменения не закоммичены.**

2026-12-09 (wave 125a): добавлен тест `a11y_matrix_doc_lists_every_component` — таблица `documents/plan/flora_ui_a11y_matrix.md` сверяется с `EXPECTED_COMPONENTS`; flora-ui 90/0 и 125/0 (`leptos-ssr`).

## 27. Shell a11y smoke for adopted textarea/list (2026-12-09)

Scope: закрыть browser/a11y residual wave 121 — `/feed/compose` (adopted `Textarea`) и `/notifications` (live-list) на реальном Rust shell, не только SSR-тестами.

```sh
node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe --chromium-only --out artifacts/wave-124/ax-smoke
# chromium 159.0.8154.6: AX structure 30/30, unnamedLinks=0; tab=A(flora-skip-link), skipFocus=true/true, skipEnter=#flora-main/flora-main, linkEnter=/profile/alice
# axe chromium: 0 violation(s), critical/serious=0
# report: artifacts/wave-124/ax-smoke/ax_smoke.json
```

Результат: `/feed/compose` и `/notifications` входят в auth-набор маршрутов smoke и прошли структурный AX/axe-гейт. Это не screen-reader сессия: человеческая озвучка и IME остаются M1/M2. Артефакт отчёта — generated, вручную не редактируется. **Изменения не закоммичены.**

2026-12-10 (decision): human screen-reader по `/feed/compose` и `/notifications` — **плановый гейт M1/M2, не блокер текущих волн**. Structural AX/axe уже зелёный (30/30, 0 violations); человеческая озвучка проверяется на milestone-гейте, когда UI-срезы стабилизируются.

## 28. Gov FSCP transport/facade tests on node:test (2026-12-10)

Scope: два тест-файла `apps/gov` были написаны под vitest и не запускались — test-скрипт gov использует `node --import tsx --test` с явным списком.

```sh
npm --prefix apps/gov test
# tests 96, suites 6, pass 96, fail 0 (12 files; transport 15, wasm_facade 11)

npm --prefix apps/gov run typecheck
# pass

npm --prefix apps/gov run lint
# 0 errors, 2 pre-existing warnings (generated flora-client d.ts)

node tools/doc_lint.mjs
# 157 markdown files, 0 broken, 0 numeric TTL, 0 cross-doc

node tools/check_path_names.mjs
# ok (3535 paths; baseline 0)
```

Механизм: `apps/gov/lib/fscp/{transport.test.ts,wasm_facade.test.ts}` переведены на `node:test`/`node:assert/strict` 1:1 (все кейсы и точные ожидания сохранены; проверки вызовов — полный массив аргументов). Vitest module mocks заменены двумя test-seam'ами в `wasm_facade.ts` в стиле `setGovFscpFacadeForTests`: `setGovFscpKeyStorageForTests` и `setGovFscpFrankingApiForTests`; production-фолбэк — реальные `govFscpKeyStorage` и franking API, поведение не меняется. Оба файла добавлены в test-список `apps/gov/package.json`.

Residual: CI-запуск на GitHub не выполнялся; `apps/gov` остаётся вне root workspaces by design (per-app lockfile). **Изменения не закоммичены.**

## 29. Feed pagination `rel` (2026-12-10)

Scope: hand-rolled `/feed` pagination per the 2026-12-10 decision — no `Pagination` chip-skin adoption, no `link_class` contract. Only the missing crawl hint is added.

Change: `pagination_view` (`apps/social_web/view/src/leptos_view.rs`) now emits `rel="prev"` on the previous link and `rel="next"` on the next link. Classes (`flora-nav-link`), `data-flora-id`, the `previous → status → next` order, `aria-label`, hrefs and labels are unchanged; `Pagination`/`NavLink` and CSS are untouched.

Test: `feed_pagination_links_carry_rel_prev_and_next` (SSR module) asserts both links (`rel` values, hrefs, status), previous-only (no `rel="next"`), next-only (no `rel="prev"`), and both-absent (neither `rel`, status still rendered).

Gates:

```sh
cargo test -p social-web-view
# 29 passed; 0 failed

cargo test -p social-web-view --features leptos-ssr
# 46 passed; 0 failed (45 before this slice)

cargo clippy -p social-web-view --all-targets -- -D warnings
cargo clippy -p social-web-view --all-targets --features leptos-ssr -- -D warnings
# 0 warnings

cargo fmt --all -- --check
# pass

node tools/doc_lint.mjs
# 157 markdown files, 0 broken, 0 numeric TTL, 0 cross-doc

node tools/check_path_names.mjs
# ok (3535 paths; baseline 0)
```

`rel` is a non-visual crawl attribute; no browser/a11y smoke was run for this slice. Residual: v2 read-wiring (D54 `check_sender_device_bundle_v2` on receive) remains the next technical step; chip-skin adoption remains a product decision. **Изменения не закоммичены.**
