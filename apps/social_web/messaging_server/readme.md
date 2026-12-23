# messaging_server — messaging origin (chat route group)

Тонкий binary мессенджинг-origin для Stage 2B `P6-2`: `apps/social_web/messaging_server`, крейт `social-messaging-server`.

Этот origin **не является auth edge**: он отдаёт SSR-страницу `/messages`, route-group assets и `/health`. Cookie-сессии, CSRF-эндпоинтов, `/api/bridge/*` issuance и `/api/messaging/*` proxy здесь нет — всё это живёт на shell origin. Страница получает one-time ticket от shell через `postMessage`, меняет его на bridge token на shell (`POST /api/bridge/exchange`, CORS) и ходит в `flora-api` только через shell-прокси.

Изоляция принадлежит этому origin: CSP `connect-src` называет shell (и опциональный media origin), `frame-ancestors` — shell (iframe-топология), `Referrer-Policy: no-referrer`, `COOP: unsafe-none` (separate-window: собственный COOP попапа рвёт `window.opener`), `CORP: same-origin`.

## Запуск

```sh
cargo run -p social-messaging-server -- --check   # summary, без listener
MESSAGING_LISTEN=127.0.0.1:8083 \
  SHELL_PUBLIC_ORIGIN=http://127.0.0.1:8081 \
  MESSAGING_PUBLIC_ORIGIN=http://127.0.0.1:8083 \
  MESSAGING_WASM_ASSETS_DIR=artifacts/p6_2/chat-assets \
  cargo run -p social-messaging-server
```

Env: `MESSAGING_LISTEN` (default `127.0.0.1:8083`), `MESSAGING_PUBLIC_ORIGIN`, `SHELL_PUBLIC_ORIGIN` (обязателен для CSP/CORS-топологии), `MESSAGING_MEDIA_ORIGIN` (optional), `MESSAGING_WASM_ASSETS_DIR` (manifest с `route_group: messaging`; без него страница отдаётся без wasm и остаётся в состоянии `waiting`), `MESSAGING_ROUTE_MESSAGES` (`0`/`off` — rollback: `/messages` не монтируется), `MESSAGING_CSP_REPORT_TO`.

## Артефакт route group

`tools/wasm_assets.mjs --profile release --features chat --route-group messaging --out artifacts/p6_2/chat-assets` собирает `chat`-артефакт из `apps/social_web/wasm_entry` (feature `chat`): тот же entry facade, но без Leptos — SSR-страница плюс origin-bridge handshake в wasm. Shell route group (`hydrate`) и chat (`chat`) взаимоисключающие.

Browser evidence: `node tools/p6_2/bridge_e2e.mjs` (Chromium/Firefox/WebKit; iframe и separate-window топологии, ticket→token→proxy, renewal, lock, wrong-source, ticket-in-URL absence, blocked popup).
