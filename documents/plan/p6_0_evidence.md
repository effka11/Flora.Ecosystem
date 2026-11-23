# P6-0 / W6c — path naming evidence

- **Статус:** реализовано 2026-11-23, закоммичено пользователем как `a14daf2` (`snake_case`). `P6-0` closure — за независимым review (owner architect + web lead); agent-часть и post-rename verification закрыты.
- **Правило:** [`ADR-25`](../adr/adr_25_naming_snake_case.md); `architecture.md` §2.8/§4.9; план — `implementation_plan.md` §9/§11.1; волна — `transition.md` §11.
- **Guard:** `tools/check_path_names.mjs` + `tools/path_names.allowlist.json` + `tools/path_names.baseline.json` (пустой). Гейт подключён к `npm run ci` (`check:paths`).

## Что переименовано

`snake_case` для `apps/*`, `products/*`, `backend/crates/*`, `backend/tests`, `libs/*`, `packages/*`, `infrastructure/flora_grpc`, `tools/*`, `scripts/*`, `documents/**` (включая ADR-файлы `adr_NN_slug.md`), корневых документов и `.cursor`/`.github`-файлов.

Не переименовывались (frozen/идентификаторы): публичные URL/route-сегменты Next.js (`app/**`, `public/**`), Expo Router (`apps/mobile/app/**`), Android/iOS resources/public types, fixtures, `documents/test-vectors/**`, `artifacts/**`, generated/vendor trees, package/crate names, HTTP routes, wire/contract IDs, env/DB/i18n/CSS-идентификаторы. Корень `Flora.Ecosystem` — вне правила.

## Проверки (2026-11-23)

| Команда | Результат |
| --- | --- |
| `cargo metadata --no-deps` | ok, 75 packages |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets` | ok (`-D warnings`) |
| `cargo test --workspace` | ok |
| `cargo check -p flora-ui --features leptos-hydrate --target wasm32-unknown-unknown` | ok |
| `cargo check -p social-web-wasm-entry --features hydrate,core --target wasm32-unknown-unknown` | ok |
| `npm ci --ignore-scripts` + `npm run postinstall` | ok |
| `npm run typecheck` (root workspaces) | ok |
| `npm run typecheck --prefix apps/web` / `apps/gov` | ok |
| `npm run lint` | ok (только pre-existing warnings) |
| `npm test --prefix apps/web` | ok (189 tests) |
| `npm test --prefix apps/gov` | ok (68 tests) |
| `node tools/check_path_names.mjs` | ok, 2808 paths, baseline 0 |
| `node --test tools/*.test.mjs` (path/client/doc/allowlist/purity) | ok |
| `node tools/check_client_web_features.mjs` | ok (3 host + 3 wasm profiles) |
| `npm run test:slopsquat` | ok (1662 checked) |
| `node tools/doc_lint.mjs` | ok |
| `python tools/architecture_docs.py --check` | ok (75 crates / 29 decisions) |
| `pwsh ./tools/validate_architecture_rust.ps1` | ok (75 crates) |

Contract artifacts перегенерированы штатным генератором (`cargo run -p flora-contracts-schema -- generate`) — 13 файлов; schema-diff зелёный.

Post-rename verification (2026-11-23, HEAD `a14daf2`): wasm-артефакты пересобраны из renamed tree (`tools/wasm_assets.mjs`, release `09e9371c097343df` / strict `4a885110833b73b0`); `tools/p5_3/hydration_e2e.mjs` — Chromium/Firefox/WebKit pass (adopt, navigation, locales, no-JS, CSP/TT, mismatch fallback), cold low-end — известный residual; `cargo build -p social-web-server` ok.

## Residual

- `@flora/mobile` Vitest: 3 файла (`frc_image`, `flora_client_init`, `use_messages_list_preview_decrypt`) падают на Flow-синтаксисе `node_modules/react-native/index.js` после чистого `npm ci`; к переименованию путей не относится (RN 0.85.3 entry без Metro; среда/свежая установка). Остальные 1083 теста mobile зелёные.
- `artifacts/contracts/**/README.md` содержит старые path-ссылки: artifacts — frozen/regenerate-only, руками не правились.
- Комментарии в `apps/mobile/modules/*/android/**` (native, frozen) могут упоминать старые пути.
- Hydration E2E и пересборка wasm-артефактов — выполнены post-rename 2026-11-23 (см. выше); cold low-end под эмуляцией остаётся residual `P5-3`.
- Коммит: `a14daf2`; tree на момент записи чистый.
