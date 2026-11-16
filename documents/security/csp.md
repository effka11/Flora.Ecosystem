# CSP и origin-матрица (web)

**Статус:** target-normative (rev 21.2). Зависит от accepted [`ADR-18`](../adr/ADR-18-rust-web-ui-committed.md); isolation — [`ADR-10`](../adr/ADR-10-web-isolation.md); upstream trust — [`web-upstream-trust.md`](web-upstream-trust.md).

**Назначение:** единая CSP/COOP/COEP/Trusted Types матрица для shell, messaging и media origin, включая browser-parity.

## 1. Матрица

| Топология | `script-src` | `connect-src` | `img-src` | `media-src` | `frame-src` | `frame-ancestors` | Примечание |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Shell same-origin | `'self' 'wasm-unsafe-eval'` | `'self'` | `'self' blob:` | `'self'` | `'none'` | `'none'` | базовая; `data:` для user content запрещён |
| Shell + sandboxed messaging iframe | `'self' 'wasm-unsafe-eval'` | `'self'` | `'self' blob: https://media.<domain>` | `'self' https://media.<domain>` | `https://messaging.<domain>` | `'none'` | iframe `credentialless`; shell COEP `credentialless` |
| Messaging origin | `'self' 'wasm-unsafe-eval'` | `'self' https://shell.<domain>` | `'self' blob: https://media.<domain>` | `'self' https://media.<domain>` | `'none'` | `https://shell.<domain>` | без refresh-cookie; собственный `wasm-entry` |
| Media origin | `'none'` | `'none'` | `'none'` | `'none'` | `'none'` | `'none'` | signed URL, inline allowlist, `nosniff`, `CORP`, `Referrer-Policy: no-referrer`; без cookies |

Базовая строка «Shell same-origin» — только для страниц без user content; для страниц с user content — строка с `https://media.<domain>`.

## 2. Базовые директивы shell

- `default-src 'self'`; `style-src 'self'` + per-response nonce/hash; `style-src-attr 'none'`.
- `style-src` nonce vs hash: auth pages — per-response nonce; public/SEO cacheable pages — hash-based `style-src`; смешивать в одном ответе запрещено.
- Inline `style` attributes, direct property assignment (`style.color = …`) и `setAttribute('style')` запрещены; dynamic values — только `flora-ui::style_props` (`style.setProperty('--flora-*', …)`).
- `'unsafe-inline'` запрещён; `'unsafe-eval'` запрещён; `'wasm-unsafe-eval'` — только для wasm.
- `img-src 'self' blob:`; `media-src 'self'`; `worker-src 'self'`; `form-action 'self'`; `base-uri 'none'`; `object-src 'none'`; `manifest-src 'self'`; `frame-src 'none'`.
- `require-trusted-types-for 'script'`; `report-to flora-csp`; CSP-report endpoint rate-limited/no-store.
- `data:` в `img-src` для user content запрещён; MIME allow-list — SSR/renderer.
- CSSOM caveat: `style-src-attr 'none'` не блокирует `element.style.setProperty`; запрет direct property assignment — code convention + DOM-sink lint в CI; CSP не гарантирует защиту от CSSOM; G1/G2 — CSSOM/XSS-тест.

## 3. COOP/COEP/CORP

- `COOP: same-origin` — shell top-level.
- Messaging iframe `credentialless` требует `COEP: credentialless` (или `require-corp` + `CORP`).
- Separate-window bridge — `COOP: same-origin-allow-popups`.
- Media origin: `CORP: cross-origin` или CORS allow-list shell origin; `Access-Control-Allow-Origin` — только shell origin, без credentials.
- `Referrer-Policy: strict-origin-when-cross-origin` для shell; origin bridge/media — `no-referrer`.
- `Permissions-Policy` — явный allow-list; `X-Content-Type-Options: nosniff`.

## 4. Browser parity

CSP-директивы и COEP имеют разную поддержку в браузерах. Матрица проверяется в Chromium/Firefox/WebKit (desktop + mobile) и Safari smoke.

Для каждого браузера фиксируется:

- какие директивы реально применяются (`require-trusted-types-for`, `style-src-attr`, `COEP: credentialless`);
- какой fallback действует, если директива игнорируется (`require-corp` + `CORP`, DOM-sink lint, sanitizer);
- статус: `enforced` / `fallback` / `residual`.

Если браузер игнорирует директиву, гейт не считается пройденным; residual acceptance подписывается security owner. Бюджеты и тесты — [`budgets.md`](../perf/budgets.md), [`stage2b-rust-ui.md`](../plan/stage2b-rust-ui.md) §1.1.

## 5. Тесты

- CSP lint: `unsafe-inline`/`unsafe-eval` вне `'wasm-unsafe-eval'` → fail.
- Inline style attribute/direct CSSOM assignment → fail (G1/G2); DOM-sink lint обязателен в CI.
- Trusted Types: JSON block, hydration, user content; DOM sink lint.
- COEP/CORP/CORS на каждой топологии; media inline allowlist; SVG/HTML denied.
- CSP report endpoint rate-limited/no-store.
- Compromised-upstream HTML: shell rewriter + CSP удаляют executable content.
- Browser matrix: Chromium/Firefox/WebKit; Safari smoke; per-browser status.

## 6. Non-goals

- Не заменяет HTML sanitizer upstream; CSP — defense in depth.
- Не разрешает `data:`/inline script для user content.
