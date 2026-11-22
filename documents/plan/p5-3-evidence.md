# P5-3 — W7b1-hydrated: first vertical slice (agent evidence)

**Статус:** partial evidence, 2026-11-22. **G2 не объявлен; P5-3 не закрыт; P4 exit не объявлен.** Это первый вертикальный срез: route-group entry, общий content model, hydration-контракт и клиентский snapshot reader. Браузерный E2E, INP/TBT/startup, per-browser G2-матрица и доставка wasm-loader остаются residual (`P5-4`/`P6-1`).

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
