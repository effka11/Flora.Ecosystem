# P5-2 — G1 agent-side evidence (SSR pilot)

**Статус:** evidence record, agent part, 2026-11-22. **G1 закрыт 2026-11-22 как `closed (waiver-based)`.** Agent evidence — §1–§7; подпись G1 waived (user decision 2026-11-22, signatures not required); screen-reader smoke и dev-velocity sample waived, WebKit keyboard residual accepted — точные записи и residual registry в [`p5_g1_human_checklist.md`](p5_g1_human_checklist.md) §1.1/§1.3. Это закрытие не утверждает, что waived-прогоны были выполнены. P5-3 first vertical slice started 2026-11-22 ([`p5_3_evidence.md`](p5_3_evidence.md)); G2 не объявлен; P4 exit не объявлен.

**Commit:** `9e43ca5` (`P5-1`) поверх `2ae48f3` (`p4-4`). P4 exit не объявлен; production deployment и flag-on отсутствуют.

**Scope:** только три read-only маршрута P5-1 — `/feed`, `/profile/{username}`, `/rules`. Данные — фиксированный fixture [`pilot.rs`](../../apps/social_web/view/src/pilot.rs) (в P5-3 перенесён в общий view-крейт); production data loading — P4-1b/P6-1 и в этой волне не начинался. P4-1b на момент G1 не начинался; P5-3 first slice начат 2026-11-22 и не закрывает G2.

## 1. Матрица route × check

| Проверка | `/feed` | `/profile/alice` | `/rules` | Статус evidence |
| --- | --- | --- | --- | --- |
| axe, en/ru/ar (3 браузера) | 0 critical/serious | 0 critical/serious | 0 critical/serious | **green (agent)** |
| keyboard-only | skip-link, Tab, Enter, back/forward | то же (отдельный прогон) | то же | **green в Chromium/Firefox; residual в WebKit** (§4.2) |
| no-JS | контент + SEO + пагинация | контент + SEO | контент + SEO | **green** |
| 404 / 400 | `?page=0`, `?page=abc` → 400; `?page=99` → 404 | `/profile/nobody` → 404 | — | **green** |
| SEO | title/description/canonical/robots/OG | title/description/canonical/robots/OG | title/description/canonical/robots/OG | **green** |
| SSR output encoding/XSS | нет отражения payload | нет отражения payload | статический контент | **green** |
| raw HTML / `innerHTML` | отсутствует | отсутствует | отсутствует | **green** |
| CSP / Trusted Types | nonce, TT enforced | то же | то же | **green для Chromium/Firefox/WebKit** |
| COEP | не выдаётся | не выдаётся | не выдаётся | **n/a для pilot-topology** (§4.3) |
| dev velocity | — | — | — | **waived 2026-11-22** (sample 0; numeric claim не делается) §5, checklist §3 |
| screen-reader smoke | — | — | — | **waived 2026-11-22** (прогон не выполнялся) checklist §2 |
| G1 sign-off | — | — | — | **waived** (signature-only, 2026-11-22); G1 closed (waiver-based) |
| G1 status | — | — | — | **closed (waiver-based) 2026-11-22**; residual `G1-R1…R3` |

Итог: agent-side проверки §1 зелёные; G1 закрыт 2026-11-22 по agent evidence + явным waiver-ам (`closed (waiver-based)`), с residuals `G1-R1…R3` ([`p5_g1_human_checklist.md`](p5_g1_human_checklist.md) §1.3). G2/P5-3 не начаты.

## 2. Окружение и воспроизведение

| Параметр | Значение |
| --- | --- |
| OS / Node | Windows, `win32-x64`; Node `v20.19.4` |
| Rust | `cargo build -p social-web-server` (debug, `rust-toolchain.toml`) |
| Base URL | `http://127.0.0.1:8081` (default `SHELL_LISTEN`) |
| Playwright | `1.65.1` (dev-tooling, вне workspace lockfile) |
| axe-core | `4.14.1` (dev-tooling, вне workspace lockfile) |
| Chromium | `159.0.8154.6` |
| Firefox | `159.0` |
| WebKit | `27.2` |
| Evidence JSON | `artifacts/p5-g1/g1-evidence.json` (gitignored), generated `2026-11-22T14:30:15.313Z`; sha256 `e9f266fc7d56eb218ffcf80be087d669621cb2c924abfd93e4ac3b780ef7699f` |

```sh
cargo build -p social-web-server
./target/debug/social-web-server.exe --check
# social ok: origin=https://social.flora-s.net upstream=http://127.0.0.1:5290 form_token_ttl=1800s epoch_limit=60/min form_rate=10/min,100/day form_min_fill=3s service_aud=flora-api-internal

# сервер (detached), затем браузерный evidence
node tools/a11y/g1_evidence.mjs --base-url http://127.0.0.1:8081 --out artifacts/p5-g1
```

`tools/a11y/g1_evidence.mjs` — dev-tooling без добавления зависимостей в `package.json`/lockfile:

```sh
npm --prefix tools/baseline/vitals install --no-save --no-package-lock playwright axe-core
./tools/baseline/vitals/node_modules/.bin/playwright install chromium firefox webkit
```

Скриншоты (full page, 1280×900): `artifacts/p5-g1/screens/{browser}-{locale}-{route}.png` — 27 файлов (3 браузера × en/ru/ar × 3 маршрута). JSON, HTML-снимки и headers — в `artifacts/p5-g1/` (gitignored `artifacts/*`; durable-запись — этот документ и воспроизводимая команда).

## 3. HTTP-конформанс (curl)

| Запрос | Status | Title | robots | canonical | Content-Language / Vary |
| --- | --- | --- | --- | --- | --- |
| `GET /feed` | 200 | `Feed – Flora` | `index,follow` | `https://social.flora-s.net/feed` | `en` / `Accept-Language` |
| `GET /feed` (`Accept-Language: ru`) | 200 | `Лента – Flora` | `index,follow` | `https://social.flora-s.net/feed` | `ru` / `Accept-Language` |
| `GET /feed` (`Accept-Language: ar`) | 200 | `الخلاصة – Flora` | `index,follow` | `https://social.flora-s.net/feed` | `ar` / `Accept-Language` |
| `GET /feed?page=2` | 200 | `Feed – page 2 – Flora` | `noindex,follow` | `https://social.flora-s.net/feed?page=2` | `en` / `Accept-Language` |
| `GET /profile/alice` | 200 | `Alice – Flora` | `index,follow` | `https://social.flora-s.net/profile/alice` | `en` / `Accept-Language` |
| `GET /rules` | 200 | `Rules – Flora` | `index,follow` | `https://social.flora-s.net/rules` | `en` / `Accept-Language` |
| `GET /profile/nobody` | 404 | `Profile not found – Flora` | `noindex,nofollow` | отсутствует | `en` / `Accept-Language` |
| `GET /feed?page=0` | 400 | `Invalid page – Flora` | `noindex,nofollow` | отсутствует | `en` / `Accept-Language` |
| `GET /feed?page=abc` | 400 | `Invalid page – Flora` | `noindex,nofollow` | отсутствует | `en` / `Accept-Language` |

Дополнительно проверено:

- `<html lang="ar" dir="rtl">` для `ar`, `<html lang="en" dir="ltr">` / `ru` — для остальных.
- error-страницы: `Cache-Control: no-store`; успешные pilot-страницы: `public, max-age=60`.
- `X-Content-Type-Options: nosniff`, `Cross-Origin-Opener-Policy: same-origin`, `Referrer-Policy`/`Permissions-Policy` присутствуют.
- `favicon.ico` 404 — известный residual asset pipeline (P4-1b), дефектом P5-2 не считается.

## 4. Браузерный evidence

### 4.1. axe

- 27 прогонов: Chromium/Firefox/WebKit × 3 маршрута × en/ru/ar; axe `runOnly` — `wcag2a`, `wcag2aa`, `wcag21a`, `wcag21aa`.
- **0 critical, 0 serious, 0 moderate, 0 minor** во всех прогонах.
- JS включён только для инъекции axe (`page.evaluate(axeSource)`); каждая страница содержит `scripts = 0`, `style="` = 0, `on*=` = 0.
- Все 27 страниц: status 200, правильные `lang`/`dir`, title, robots, canonical; ссылок — 10 (`/feed`), 5 (`/profile/alice`), 4 (`/rules`).

### 4.2. Keyboard-only (без мыши)

Chromium и Firefox — keyboard-прогон отдельно на каждом из трёх маршрутов:

| Проверка | Chromium 159 | Firefox 159 |
| --- | --- | --- |
| Первый Tab — skip-link на `/feed`, `/profile/alice`, `/rules` | да (3/3, `a.flora-skip-link`, «Skip to content») | да (3/3) |
| Видимый focus | `:focus-visible`, outline `2px solid rgb(221, 226, 232)` | то же |
| Enter по skip-link | переход на `/feed#flora-main`, focus на `<main id="flora-main">` | то же |
| Enter по ссылке «Rules» | `/rules`, `<h1>Community rules</h1>` | то же |
| Enter по ссылке автора | `/profile/alice`, `<h1>Alice</h1>` | то же |
| Back → Forward | `/feed` → `/rules` и `/profile/alice` → `/feed` | то же |
| Focus-trap | нет: 8 Tab + 20 Tab на каждом маршруте; уникальных целей 9/6/5; max repeat 1 | нет: 9/6/5; max repeat 2/1/1 |

WebKit 27.2 — **residual, не зелёный и не подмена Chromium**: headless WebKit следует Safari-дефолту, где Tab обходит только form controls, а переход по ссылкам требует preference «Tab highlights each item», недоступной через Playwright. На всех трёх маршрутах первый Tab остаётся на `<body>`; keyboard-only обход ссылок в этом движке не измеряется (20 Tab — одна и та же цель, поэтому статус `inconclusive`, не `trapped`). Axe/no-JS/CSP в WebKit при этом прогнаны (см. §4.1, §4.4). Residual требует human/security acceptance; дефектом страницы не является.

### 4.3. Per-browser CSP / Trusted Types / COEP

| Движок | `require-trusted-types-for 'script'` | inline `style` attribute | CSSOM `setProperty` | COEP | COOP |
| --- | --- | --- | --- | --- | --- |
| Chromium 159 | enforced (`innerHTML` string → TypeError) | заблокирован (`style-src-attr 'none'`) | работает (документированный CSSOM caveat) | не выдан | `same-origin` |
| Firefox 159 | enforced | заблокирован | работает | не выдан | `same-origin` |
| WebKit 27.2 | enforced | заблокирован | работает | не выдан | `same-origin` |

CSP всех pilot-страниц: `default-src 'self'; script-src 'self' 'nonce-…'; style-src 'self' 'nonce-…'; style-src-attr 'none'; img-src 'self' blob:; media-src 'self'; font-src 'self'; connect-src 'self'; worker-src 'self'; manifest-src 'self'; frame-src 'none'; frame-ancestors 'none'; form-action 'self'; base-uri 'none'; object-src 'none'; require-trusted-types-for 'script'; report-to flora-csp`. **Обновление 2026-11-22 (P4-1b router, A2):** добавлена `trusted-types flora-router` — одна именованная политика для инертного парсинга навигационного HTML; allowlist enforced в Chromium/Firefox/WebKit; см. [`csp.md`](../security/csp.md) §2/§4 и [`p4_1b_evidence.md`](p4_1b_evidence.md) §8.2.

COEP **не выдаётся намеренно**: pilot-страницы — топология «Shell same-origin» ([`csp.md`](../security/csp.md) §1), где COEP не требуется; `COEP: credentialless` относится к shell + sandboxed messaging iframe и остаётся P5-3/P6-2. `crossOriginIsolated = false` зафиксирован.

### 4.4. No-JS

Контекст Playwright `javaScriptEnabled: false`; 27 страниц (3 браузера × en/ru/ar × 3 маршрута):

- status 200, H1 и контент присутствуют во всех локалях (включая RTL `ar`);
- `title`, `meta[name=description]`, `meta[name=robots]`, `link[rel=canonical]` — по одному на страницу;
- crawlable `<a href>` — 10/5/4 соответственно; `script` — 0;
- `html[lang]`/`dir` совпадают с локалью.

Ошибки без JS (все три браузера): `/profile/nobody` → 404 с «Profile not found»; `/feed?page=0` и `/feed?page=abc` → 400 с «Invalid page»; `robots=noindex,nofollow`, canonical отсутствует.

## 5. Dev-velocity — протокол и доступные timestamps

Протокол P5-0 ([`baseline_protocol.md`](../perf/baseline_protocol.md) §5, [`budgets.md`](../perf/budgets.md) G1 row):

- метрика: `time-to-change = (flag-on в production) − (первый commit по задаче)`;
- sample: ≥ 20 задач Tier 1, ≥ 5 разных route, каждая — с датой первого commit и датой production flag-on;
- отчёт: median + p95; порог `≤ 2× React baseline` (spike), W7c — `≤ baseline × 1.10`;
- окно: период G1-спайка; sample/window в `budgets.md` пока `<fill>` — human perf/CI.

Окно G1-спайка этой волны: **2026-11-22**, от `2ae48f3` (`P4-4`, 16:11:53+03:00) до evidence run (17:30:15+03:00); реализация P5-1 — внутри окна. Это окно фиксирует период работ, а не заменяет production flag-on для `time-to-change`.

Доступные timestamps (git, без домыслов):

- `p4-4`: `2ae48f3`, `2026-11-22T16:11:53+03:00`;
- `P5-1`: `9e43ca5`, `2026-11-22T17:04:27+03:00`;
- evidence run: `2026-11-22T17:30:15+03:00`.

Production flag-on отсутствует: P5-1 не задеплоен, P4 exit не объявлен. Sample size = 0, time-to-change не вычислялся; 52 минуты между коммитами P4-4 и P5-1 метрикой не являются. **Статус: waived 2026-11-22** (numeric claim не делается; измерение — W7c); residual `G1-R2` — checklist §1.3.

## 6. SEO / output encoding / XSS

SSR output encoding (unit/integration, существующие + точечное усиление):

- `html::tests::escapes_all_five_html_characters` — `& < > " '`;
- `render::tests::document_escapes_text_and_embeds_head_and_style` — payload в `<title>`, meta-атрибуте и тексте: `<script>`, `</style>`, кавычки, `&`; проверяется отсутствие `</style><script` и `<script>`;
- `render::tests::renderer_rejects_unsafe_stylesheets_and_nonces` — stylesheet с `</style>`/`<!--` отклоняется;
- `render_pages::pilot_pages_carry_no_inline_executable_content` — все pilot-маршруты без `<script`, `style="`, `onclick=`.

Live-пробы (HTTP):

| Payload | Результат |
| --- | --- |
| `/profile/%3Cscript%3Ealert(1)%3C/script%3E` | 404, тело пустое (route fallback), отражения нет |
| `/profile/%22%3E%3Csvg%20onload=alert(1)%3E` | 404, отрендеренная error-страница без `alert(1)` и без `<script` |
| `/feed?page=%3Cscript%3Ealert(1)%3C/script%3E` | 400, отражения нет |

Raw HTML/`innerHTML` отсутствует: `grep -rn "innerHTML|dangerouslySetInnerHTML|RawHtml|insertAdjacentHTML"` по `apps/_shared/server/src`, `apps/social_web/server/src`, `apps/_shared/ui/src` — совпадений нет. Views строят только `render-contracts`-деревья; renderer экранирует каждый текст/атрибут.

## 7. Гейты

| Команда | Результат |
| --- | --- |
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test -p render-contracts -p flora-ui -p flora-tokens -p flora-shell -p social-web-server -p gov-web-server` | `flora-shell` 162; `flora-tokens` 5+6; `flora-ui` 7; `render-contracts` 6; `social-web-server` 8 lib + 8 HTTP + 1 `--check`; `gov-web-server` 1 `--check`; 0 failed |
| `cargo test --workspace` | 2392 passed, 0 failed, 7 ignored (220 suites) |
| `cargo run -p flora-contracts-schema -- check` | 8 schema documents well-formed; green/red fixtures приняты/отклонены |
| `cargo run -p flora-contracts-schema -- generate --check` | 14 checked-in artifacts match the generator |
| `pwsh ./tools/validate_architecture_rust.ps1` | `Rust architecture validation passed (73 crates).` |
| `pwsh ./tools/validate_architecture_rust.ps1 -SelfTest` | `validator self-test: 14 checks passed` |
| `python tools/architecture_docs.py --check` | 73 existing + 0 planned crates and 29 decisions in sync |
| `node tools/doc_lint.mjs` | 128 markdown files, 0 broken links, 0 numeric TTL violations, 0 cross-doc violations |
| `node tools/check_fscp_purity.mjs` | 3 crates, 59 files, 0 violations |
| `cargo deny check` | advisories ok, bans ok, licenses ok, sources ok |
| `node tools/check_client_web_features.mjs && node --test tools/check_client_web_features.test.mjs` | feature map exact; 33 tests passed |

TS/tooling workspaces не менялись; `apps/web`, `apps/gov`, nginx и route table не затрагивались.

## 8. Human-only и residual

Human/waiver-записи (выполнение не симулировалось; точные тексты — [`p5_g1_human_checklist.md`](p5_g1_human_checklist.md) §1.1):

- G1 sign-off — **waived by user decision 2026-11-22** (signatures not required), имена/даты не выдумываются;
- screen-reader smoke — **reduced 2026-11-22:** структурный ARIA/AX tree автоматизирован (§10); human NVDA/VoiceOver — optional product audit;
- dev-velocity sample — **waived 2026-11-22**; sample 0, numeric claim не делается; residual `G1-R2` (W7c);
- WebKit keyboard-only residual — **closed for G1 2026-11-22:** app-side focus+Enter proven в WebKit (§10); Tab-to-links — Safari preference (platform), real Safari optional.

Residual:

- **WebKit Tab policy** — Safari preference, не поведение приложения; app-side keyboard operability подтверждена (§10).
- **Screen-reader announcement quality** — optional product audit (структурная семантика проверена §10).
- **COEP** — не применяется к pilot-topology; messaging/media topology — P5-3/P6-2.
- **`favicon.ico` 404** — asset pipeline P4-1b.
- **Production data loading, TTFB/LCP и Lighthouse** — не входили в P5-2 agent scope; данные — fixture, perf-бюджеты остаются в [`budgets.md`](../perf/budgets.md) и human evidence/decision.
- **Скриншоты/JSON** лежат в gitignored `artifacts/p5-g1/`; долговременная запись — этот документ + `tools/a11y/g1_evidence.mjs`.

## 9. Файлы волны

| Файл | Зачем |
| --- | --- |
| `documents/plan/p5_g1_evidence.md` | этот evidence record |
| `documents/plan/p5_g1_human_checklist.md` | human closure kit: waiver подписи, screen-reader, dev-velocity, WebKit residual |
| `documents/plan/implementation_plan.md` | wave-запись P5-2 |
| `tools/a11y/g1_evidence.mjs` | dev-tooling: axe/keyboard/no-JS/CSP matrix |
| `apps/_shared/server/src/render.rs` | точечное усиление теста эскейпинга `</style>` (поведение не менялось) |

## 10. Residual reduction — AX smoke and WebKit keyboard (2026-11-22)

G1 остаётся `closed (waiver-based)`; этот раздел снимает структурную часть human-остатков, не переподписывая G1.

- Инструмент: `tools/a11y/ax_smoke.mjs` (Playwright 1.65.1, Playwright ARIA snapshot + Chromium CDP `Accessibility.getFullAXTree`).
- Shell: `127.0.0.1:8081`, без `SHELL_WASM_ASSETS_DIR` (чистый SSR, как G1 baseline).
- Прогон: `node tools/a11y/ax_smoke.mjs --base-url http://127.0.0.1:8081 --out artifacts/p5_3/ax-smoke` (commit `8b8a39c`; `generatedAt 2026-11-22`).

| Проверка | Chromium 159.0.8154.6 | Firefox 159.0 | WebKit 27.2 |
| --- | --- | --- | --- |
| ARIA structure 9 combos (3 locales × 3 routes) | 9/9 | 9/9 | 9/9 |
| Landmarks: один `main`/`banner`/`contentinfo`, ≥1 `navigation`, один `heading [level=1]` | да | да | да |
| Unnamed links | 0 | 0 | 0 |
| Skip link с именем | да | да | да |
| Chromium CDP AX tree | ok (`main=1`, `navigation≥1`, `h1=1`) | n/a | n/a |
| Tab-проба | skip link | skip link | `BODY` (Safari Tab preference) |
| Programmatic focus + Enter: skip link → `#flora-main`, focus-visible | да | да | **да** |
| Programmatic focus + Enter: `by Alice` → `/profile/alice` | да | да | **да** |

Следствия:

- `G1-R1` снят до «announcement quality (optional product audit)»: семантика, которую потребляет screen reader, проверена автоматически во всех трёх движках; human NVDA/VoiceOver не выполнялся и гейтом не является (user decision 2026-11-22).
- `G1-R3` закрыт для G1: WebKit не двигает фокус ни на Tab, ни на Alt+Tab (Safari preference), но focus+Enter на skip link и на контентной ссылке работает — приложение keyboard-operable во всех трёх движках. Реальный Safari-прогон остаётся optional.

Отчёт — gitignored `artifacts/p5_3/ax-smoke/ax-smoke.json`; долговременная запись — этот раздел и [`p5_g1_human_checklist.md`](p5_g1_human_checklist.md) §1.1–§2.0.

| Файл | Зачем |
| --- | --- |
| `tools/a11y/ax_smoke.mjs` | ARIA/AX structural smoke + keyboard operability (G1-R1/G1-R3 substitute) |
| `documents/plan/p5_g1_human_checklist.md` | обновлённые residual-статусы и процедура §2.0 |
| `documents/plan/p5_g1_evidence.md` | этот раздел |
