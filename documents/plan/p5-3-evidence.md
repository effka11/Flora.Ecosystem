# P5-3 — W7b1-hydrated: vertical slices (agent evidence)

**Статус:** partial evidence, 2026-11-22. **G2 не объявлен; P5-3 не закрыт; P4 exit не объявлен.**

- Первый срез: route-group entry, общий content model, hydration-контракт и клиентский snapshot reader.
- Второй срез (этот документ, §8): shell-owned доставка артефакта (loader + wasm-bindgen glue + `.wasm`), браузерный hydration E2E в Chromium/Firefox/WebKit, mismatch prod/dev, CSP/TT, startup/INP/TBT. Authenticated snapshot, SW и telemetry sink остаются residual (`P6-1`).

## 1. Что вошло

| Срез | Результат |
| --- | --- |
| Route group | `apps/social-web/wasm-entry` — один `cdylib` на shell route group; путь согласован с `tools/architecture.toml` (`social-web-wasm-entry`, platform `wasm`) и `stage2b-rust-ui.md` §3.1–3.2; второй app root не создавался. |
| Entry facade | `entry_abi_version`, `start`, `hydrate`, `on_sw_message`, `on_browser_event`; domain exports не реэкспортируются. `flora-client-web` и `social-web-view` линкуются как библиотеки. |
| Shared view model | `apps/social-web/view` (`social-web-view`): `PageData`/`Route`, localized `PageContent`, i18n и pilot fixture; SSR-рендерер и Leptos hydration body читают одну модель. |
| Hydration | SSR эмитит `data-flora-id` на hydration roots/links/items, `data-flora-payload` (closed route payload) и `data-flora-view` (contract signature). `hydrate_body` adopt-ит DOM; mismatch — fail в dev/CI, telemetry + full render в prod. CI-контракт сравнивает SSR body и Leptos body по токенам. |
| ClientCacheSnapshot | Закрытый reader в `wasm-entry` (`deny_unknown_fields`, version gate); сверен с shell schema на green/v2/hostile fixtures. Public/SEO routes snapshot не несут; `accept` отказывает неаутентифицированному маршруту; второго кэша и клиентского read-through нет. |
| CSP/TT | `script-src` получил `'wasm-unsafe-eval'` (только wasm); `style-src-attr 'none'`, `require-trusted-types-for 'script'`, nonce-стили, без inline style/script и без `innerHTML`. |
| flora-ui | `Text`/`List` получили optional extra class для паритета SSR/hydration; изменений второго UI-пути нет. |

## 2. Hydration contract

- Payload — только route request: `route`, `locale`, `origin`, `theme`; это не `ClientCacheSnapshot` и не кэш. Public/SEO routes (текущие `/feed`, `/profile/{username}`, `/rules`) снапшот не получают.
- Signature = FNV-1a 64 over `v{VIEW_CONTRACT_VERSION}|{payload_json}`; версия — `1`.
- Ids: `NodeId::from_domain_key` с разделением контекста (`route`, `link/{context}/{href}`, `list/{kind}/{route}`, `{kind}/{domain key}`); reorder не меняет item id.
- Канонизация в CI: атрибуты сортируются, HTML-энтити декодируются, Leptos `<!>` fragment placeholders игнорируются; сравниваются tag/attr/text tokens.
- `list → detail → back` проверен на уровне SSR/SSR-ссылок и стабильности signature; locale/RTL/theme проверены на SSR и hydration body.

## 3. Размеры wasm

Сборка: `wasm32-unknown-unknown`, `--release`, отдельные `--target-dir` (`D:/flora-p5-3-wasm`, `D:/flora-p5-3-wasm-ui`; временные, вне репозитория), ровно один `.wasm` на сборку.

| Конфигурация | Артефакт | Raw | gzip -9 |
| --- | --- | --- | --- |
| Route group (`hydrate,core`) | `<target-dir>/wasm32-unknown-unknown/release/social_web_wasm_entry.wasm` | 2 056 922 B | 479 694 B |
| UI (`hydrate`) | `<target-dir>/wasm32-unknown-unknown/release/social_web_wasm_entry.wasm` | 1 997 250 B | 470 129 B |
| Core delta | route group − UI | 59 672 B | 9 565 B |

gzip — верхняя граница; бюджеты `budgets.md` считаются по compressed (brotli обычно меньше). UI 470 KB < 0.7 MB, route group 480 KB < 2.0 MB, core delta 9 KB < 0.9 MB. `wasm-opt` не применялся. Startup ≤ 300 ms не измерялся (нет browser-harness в этом срезе).

**Export section (route-group artifact):** user-facing exports — ровно `entry_abi_version`, `start`, `hydrate`, `on_sw_message`, `on_browser_event`; domain names (`runAttempt`, `dryRunProductionImport`, `stateStoreSelfCheck`, `planShadowImport`, ...) отсутствуют. Остальное — wasm-bindgen runtime (`__wbg_*`, `__wbindgen_*`) и Web Streams externref helpers, необходимые JS-клею.

## 4. Команды и результаты

```sh
cargo fmt --all --check                                   # ok
cargo clippy --workspace --all-targets -- -D warnings     # ok
cargo clippy -p flora-ui --features leptos-ssr --all-targets -- -D warnings  # ok
cargo test -p render-contracts -p flora-ui -p flora-tokens -p flora-shell -p social-web-server -p gov-web-server
# 6 / 22 / 5+6 / 162 / 3+1+5+8+4 / 1 — all ok
cargo test -p flora-ui --features leptos-ssr              # 22 passed
cargo test -p social-web-view --features leptos-ssr       # 17 passed
cargo test -p social-web-wasm-entry                       # 7 passed
cargo test --workspace                                    # 226 suites, 2435 passed, 0 failed, 7 ignored
cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown   # ok
cargo check -p social-web-wasm-entry --features hydrate --target wasm32-unknown-unknown  # ok
cargo check -p social-web-wasm-entry --features hydrate,core --target wasm32-unknown-unknown  # ok
cargo run -p flora-contracts-schema -- check              # 8 schemas, fixtures ok
cargo run -p flora-contracts-schema -- generate --check   # 14 artifacts match
pwsh ./tools/validate-architecture-rust.ps1               # 75 crates
pwsh ./tools/validate-architecture-rust.ps1 -SelfTest     # 14 checks
python tools/architecture_docs.py --check                 # 75 existing + 0 planned, 29 decisions
node tools/doc-lint.mjs                                   # 0 broken (после добавления этого файла)
node tools/check-fscp-purity.mjs                          # 3 crates, 59 files, 0 violations
cargo deny check                                          # advisories/bans/licenses/sources ok
node tools/check-client-web-features.mjs                  # entry set exact; 3 host + 3 wasm builds ok
node --test tools/check-client-web-features.test.mjs      # 43 tests passed
```

`cargo test --workspace` запускался с `--target-dir D:/flora-p5-3-target --config build.incremental=false`: C: был заполнен релизными wasm-сборками, временные measurement target-dir'ы удалены после замера.

## 5. Supply-chain записи

- `deny.toml`: allow `BSL-1.0` (`xxhash-rust` via `leptos→server_fn`; OSI/FSF, AGPL-compatible) и ignore `RUSTSEC-2024-0436` (`paste` via `leptos→either_of`; compile-time macro only, no runtime path). Оба пути появились из-за committed Leptos (ADR-18/23) и видны в аудите, а не исключены из него.

## 6. Residual / open

- **G2 не начат:** browser hydration E2E, INP/TBT, startup ≤300 ms, focus/route transitions, IME/RTL matrix, CSP/TT/COEP per-browser — P5-4.
- **Доставка wasm:** JS loader, asset serving, SRI, hash-manifest и rollback — P4-3/P6-1; в этом срезе entry собирается и проверяется, но не подключён к страницам.
- **Authenticated snapshot path:** reader/allowlist готовы и контрактно сверены; реальный authenticated route и встраивание `__flora_snapshot` — P6-1.
- **Telemetry mismatch:** prod-путь пишет console error + `data-flora-hydration="mismatch"`; endpoint/observability sink — P6-1.
- **SW/browser events:** валидируются по closed set; Service Worker и loader integration — P6-1.
- **P4-1b остаётся open:** forms/router, full component set, mobile Kotlin/Swift codegen, i18n signed review. P0-E3 framework spike — open; этот срез не является его closure.
- **Core/UI split:** бюджет core измерен как delta route-group − UI; отдельный production core-артефакт не выпускается (запрещён одним route group).
- Theme token set — только `dark`; light/system theme не вводились.

## 7. Files

| Файл | Зачем |
| --- | --- |
| `apps/social-web/view/src/content.rs` | route vocabulary + localized `PageContent`, единый источник для SSR и hydration |
| `apps/social-web/view/src/hydration.rs` | payload/signature, stable NodeId, mismatch decision |
| `apps/social-web/view/src/leptos_view.rs` | Leptos body + `body_html` для CI-контракта |
| `apps/social-web/view/src/i18n.rs`, `pilot.rs` | перенесённые runtime i18n и pilot fixture |
| `apps/social-web/wasm-entry/src/{lib,entry,web,snapshot}.rs` | entry facade, wasm hydration, SW/browser events, snapshot reader |
| `apps/social-web/server/src/{routes,view,lib}.rs` | SSR на общем content model + hydration attributes |
| `apps/social-web/server/tests/hydration_contract.rs` | SSR ↔ Leptos DOM contract и navigation/locale/RTL |
| `apps/social-web/server/tests/snapshot_contract.rs` | snapshot allowlist parity shell ↔ wasm-entry |
| `apps/_shared/ui/src/leptos_view.rs` | extra class для Text/List (паритет SSR/hydration) |
| `apps/_shared/server/src/csp.rs` | `'wasm-unsafe-eval'` для route-group wasm |
| `tools/architecture.toml`, `next-architecture.md` | регистрация `social-web-view`/`social-web-wasm-entry` |
| `tools/check-client-web-features.mjs` (+ test) | gate: ровно один entry, cdylib/features/deps contract |
| `deny.toml` | документированные license/advisory записи Leptos-графа |
| `Cargo.toml`, `Cargo.lock` | новые workspace-крейты |

## 8. Second slice — delivery, browser E2E, metrics (2026-11-22)

### 8.1. Delivery (shell-owned, no apps/Web / nginx / route-table changes)

| Срез | Результат |
| --- | --- |
| Asset contract | `flora-shell::assets` serves exactly the files named by `manifest.json`: loader, wasm-bindgen glue and one `.wasm`, all inside a per-build hashed directory (`/flora-assets/<build>/…`). Fixed names (`flora-entry.js`, `social_web_wasm_entry.js`, `social_web_wasm_entry_bg.wasm`) are pinned by the registry, so the loader resolves its siblings by URL and the manifest cannot drift from the client. |
| Integrity | Every file is SHA-256 verified at process start (size + hash + content-type + role uniqueness); the served wasm also carries the hash the page emits, and the loader re-verifies the fetched bytes with WebCrypto before instantiation (hash-pin, fail closed). The loader script is SRI-pinned (`sha384-…`, `integrity` attribute). SRI on module graphs was not used: `integrity` on a module script requires SRI metadata on every import, which is not expressible for a JS import graph; the hash-pin covers the wasm and the manifest covers every file. |
| Headers | `Content-Type` from the closed role set (`application/wasm`, `text/javascript; charset=utf-8`), `X-Content-Type-Options: nosniff`, `Cross-Origin-Resource-Policy: same-origin`, `Vary: Accept-Encoding`, precomputed gzip when the client accepts it, `ETag` = SHA-256, immutable cache for hashed paths (`public, max-age=31536000, immutable`), `no-cache` for `manifest.json`. |
| Opt-in | `SHELL_WASM_ASSETS_DIR` loads the registry before `--check`; a bad manifest/hash fails the deployment preflight. Without it the router has no `/flora-assets/*` route and pages carry no script tag. |
| Loader | `apps/social-web/wasm-entry/loader/flora-entry.js` — first-party classic script, 135 lines / 4 845 B (budget ≤500 lines / ≤30 KB, gate in `tools/check-client-web-features.mjs`). Exactly one external, deferred, SRI-pinned `<script>` in `<head>`; no inline script, no `innerHTML`, no third-party requests (measured: `thirdParty` scenario, 0 cross-origin requests). Calls `entry_abi_version` → `start`; `hydrate` on `pageshow`; forwards `pageshow`/`popstate`/`online`/`offline` to `on_browser_event`. |
| Build tool | `tools/wasm-assets.mjs` builds the wasm (`hydrate,core` or `hydrate`), runs `wasm-bindgen --target web`, verifies the export allowlist (five facade names + documented runtime patterns; domain exports fail the build), hashes and writes the manifest/summary. Output is `artifacts/*` (gitignored); no source tree writes. |

### 8.2. SSR body renderer correction (hydration cursor)

The first slice hand-rendered the `<body>` through `render-contracts` and hydrated it with `hydrate_body`. Browser evidence showed this cannot work: the Leptos hydration cursor requires the `<!>` anchors `tachys` emits for dynamic regions (list tails, `Option` slots), and a structural mismatch **traps** in release (`unreachable`) before the mismatch fallback can run.

The body now has one renderer: `social_web_view::leptos_view::body_html`. `social-web-server::view::page` keeps building the SEO `<head>` (render-contracts), and `flora-shell::render::render_response_with_body` injects the body verbatim between `<body>` and `</body>` (no whitespace before the first node), rejecting `<script`/`<style`/`<!--` in the body. Consequences:

- the hydration contract test now asserts served body == Leptos body (identity) and that the body carries the `<!>` anchors — a regression to a second body renderer fails CI;
- the SSR output loses the whitespace text nodes the old renderer emitted; SEO/a11y output is otherwise unchanged (same `render_pages` assertions);
- `social-web-server` now depends on `social-web-view/leptos-ssr` at runtime (Leptos SSR in the host; compile-time cost recorded here).

### 8.3. Browser E2E (`tools/p5-3/hydration-e2e.mjs`, Playwright 1.65.1)

Chromium 1255, Firefox 1572, WebKit 2388 (installed browsers, no substitution), headless, two shells started by the harness (`release` and `strict` asset dirs).

| Scenario | Chromium | Firefox | WebKit |
| --- | --- | --- | --- |
| `/feed`, `/profile/alice`, `/rules` adopt (17/17 nodes preserved, marker `adopted`, one `<main>`, no mismatch) | pass | pass | pass |
| `list → detail → back` (feed → profile → back, each adopted) | pass | pass | pass |
| Locale/theme/`RTL` (`ar` → `dir=rtl`, `ru`) | pass | pass | pass |
| no-JS fallback (content + ids present, no hydration marker) | pass | pass | pass |
| Third-party requests | pass (0) | pass (0) | pass (0) |
| Prod signature mismatch → `data-flora-hydration="mismatch"`, `data-flora-hydrated="rendered"`, full render once | pass | pass | pass |
| Prod root-id mismatch → same fallback | pass | pass | pass |
| Dev/CI (`strict` debug wasm) signature mismatch → `data-flora-hydrated="error"`, DOM untouched, entry error | pass | pass | pass |
| Dev/CI root-id mismatch → same failure | pass | pass | pass |
| CSP: `'wasm-unsafe-eval'`, `require-trusted-types-for 'script'`, `style-src-attr 'none'`, no inline script/style, 0 violations | pass | pass | pass |
| Trusted Types enforcement (`innerHTML`, `script.src` throw) | enforced | enforced | enforced |

### 8.4. Metrics

Served artifact = wasm-bindgen output (what the browser downloads), not the raw cargo wasm. Build flags: `wasm32-unknown-unknown`, `--release`, features `hydrate,core`, workspace `lto="thin"`, `codegen-units=1`, `strip="debuginfo"`, no `wasm-opt`.

| Конфигурация | Артефакт | Raw | gzip -9 |
| --- | --- | --- | --- |
| Route group (`hydrate,core`) | `artifacts/p5-3-assets/release/<build>/social_web_wasm_entry_bg.wasm` | 774 255 B | 190 977 B |
| UI (`hydrate`) | `artifacts/p5-3-assets/release-ui/<build>/social_web_wasm_entry_bg.wasm` | 774 273 B | 190 979 B |
| Core delta | route group − UI | −18 B | −2 B |

The core delta is negative inside noise: no domain call site exists yet, so LTO/wasm-bindgen DCE drops `flora-client-web` from the served artifact (`hydrate`-only and `hydrate,core` are effectively the same bytes; the UI build is 18 B larger). The single-artifact invariant holds (one `cdylib`, features enabled); the domain sub-budget becomes measurable when P6-1 wires a domain call. The first-slice figures (2 056 922 / 1 997 250 raw, 479 694 / 470 129 gzip) measured the **raw cargo wasm** before wasm-bindgen processing; they are superseded for delivery purposes by the table above.

Startup/INP/TBT (cold context per profile; `web-ci` = loopback Chromium, `web-mobile-low-end` = Chromium + CDP 4x CPU + 4G 1.6 Mbps/750 kbps/150 ms):

| Profile | Route | Startup | TBT | INP | Cache | Result |
| --- | --- | --- | --- | --- | --- | --- |
| `web-ci` | `/feed` | 69 ms | 0 ms | 24 ms | cold | pass |
| `web-ci` | `/rules` | 30 ms | 0 ms | 16 ms | warm | pass |
| `web-mobile-low-end` | `/feed` | 1 771 ms | 0 ms | 16 ms | cold | **red** |
| `web-mobile-low-end` | `/rules` | 281 ms | 0 ms | ≤16 ms (no entry above the floor) | warm | pass |

Single final run of the harness on this machine; numbers move a few tens of ms between runs (earlier runs: `web-ci` 75/22 ms, warm low-end 294/298 ms). Cold low-end is red because the transfer dominates: 192 732 B compressed at the profile's own 1.6 Mbps is ≈0.96 s before compile; the wasm `responseEnd` was 1 716 ms. The warm run (immutable asset from cache) isolates compile/hydrate and lands inside 300 ms. This is emulation, not a device lab; a real `web-mobile-low-end` device run remains human/infra residual. No number was copied or substituted.

### 8.5. Residual / open (updated)

- **G2 не начат:** a11y/IME/focus-route-transition matrix, product-value metrics and signatures — P5-4.
- **Cold low-end startup red** under emulation (above); real device lab unavailable.
- **Authenticated `ClientCacheSnapshot`:** reader/allowlist unchanged and contract-tested; no authenticated route was added in this slice, so embedding/`accept` wiring stays P6-1 exactly as recorded in §6.
- **SW + telemetry:** `on_sw_message` is still exported and validated but not registered; the loader forwards only browser events. Mismatch telemetry remains console + DOM marker (`data-flora-hydration`, `data-flora-hydrated`), sink P6-1.
- **Compression:** gzip precomputed at startup; brotli/CDN, ranges and the production asset cache policy remain the production asset service (P6-1).
- **`core` is linked but not yet reachable** (see 8.4); the route-group budget gate must be re-read when a domain call lands.
- P4-1b open items (forms/router, full component set, mobile codegen, i18n signed review) unchanged; P0-E3 spike still open.

### 8.6. Files (second slice)

| Файл | Зачем |
| --- | --- |
| `apps/_shared/server/src/assets.rs` | verified in-memory asset registry, `/flora-assets/*` route, gzip negotiation, cache/nosniff/CORP headers |
| `apps/_shared/server/src/render.rs` | `render_response_with_body` / `render_document_with_body`: body injected verbatim as the hydration target, executable markup rejected |
| `apps/_shared/server/src/epoch_check.rs`, `run.rs` | opt-in `SHELL_WASM_ASSETS_DIR` wiring, router mount, preflight failure on a bad manifest |
| `libs/render-contracts/src/lib.rs` | `HeadTag::script` + `data-*` attributes (external, deferred, SRI-pinned loader) |
| `apps/social-web/server/src/{view,routes}.rs` | SEO head via render-contracts; body from the Leptos view; loader head tag when assets are configured |
| `apps/social-web/wasm-entry/loader/flora-entry.js` | first-party loader: hash-pinned wasm, ABI check, `start`/`hydrate`, event forwarding |
| `apps/social-web/wasm-entry/src/web.rs` | hydration outcome markers (`adopted`/`rendered`), panic message to console |
| `apps/social-web/server/tests/{hydration_contract,render_pages}.rs` | served body == Leptos body, `<!>` anchors, mismatch/locale/route assertions |
| `tools/wasm-assets.mjs` | reproducible served artifact + manifest + export allowlist + loader budget |
| `tools/p5-3/hydration-e2e.mjs` | Playwright adoption/mismatch/CSP/no-JS/metrics harness |
| `tools/check-client-web-features.mjs` (+ test) | loader budget gate in CI |
| `Cargo.toml`, `apps/_shared/server/Cargo.toml`, `apps/social-web/server/Cargo.toml` | `flate2` for precomputed gzip; `social-web-view/leptos-ssr` in the host |
