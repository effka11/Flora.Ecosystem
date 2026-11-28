# Committed route list — Tier 1/2/3

**Статус:** W0a baseline rev 20.6. **Web Tier 1 approved by product owner 2026-11-12** (9 экранов + root; architect/security named sign-off waived 2026-11-22, item 4 closed 2026-11-26); Tier 2 non-chat — post-G2 expansion, не часть W7c 0-TS DoD до отдельного commitment; Tier 3 Web — deferred; **Gov Tier 1 — W8 start gate, не W0a**. **W2d/chat committed 2026-11-12; W2d — domain-only, production chat — W7b2a2.** Источник путей — `apps/web/app/**/page.tsx` и `apps/gov/app/**/page.tsx` (срез 2026-11-11).

## Правила

- **Tier 1** — committed route list Stage 2B для 0-TS/Next.js-removal DoD; каждая страница проходит G1/G2 (SSR/hydration, a11y/IME/SEO, no-JS где применимо). Tier 1 — shell route group (non-chat) + messaging route group (`chat`); страница грузит один артефакт на route group; Tier 2 route groups добавляются отдельным ADR.
- **Tier 2** — после G2, по одной route group; non-chat Tier 2 **не входит** в W7c 0-TS DoD до отдельного commitment; **chat — committed exception: production UI + messaging origin W7b2a2**. **W7b2a1 — Tier 1 non-chat only;** Tier 2 non-chat — отдельный ADR/commitment.
- **Tier 3** — Web-маршруты вне committed scope; остаются Next.js/TS до отдельного решения. **Gov — не Tier 3:** это отдельное committed-приложение W8 со своим route list, который фиксируется и подписывается на старте W8; до этого Gov — announced, не committed-closed.
- Новая страница без tier-строки не коммитится.
- Gov — отдельное приложение; W8 идёт после Social G2; Gov-страницы не входят в Tier 1.
- Root `/` — redirect/entry, не экран; входит в smoke, не в a11y/SEO-матрицу как страница.

## Tier 1 — Stage 2B pilot (Web)

| Route | Тип | Зачем в Tier 1 | Гейт |
| --- | --- | --- | --- |
| `/login` | auth-форма | cookie/CSRF/redirect, форма с ошибками | G1/G2 |
| `/feed` | список | SSR-список, пагинация/refresh, SEO | G1 |
| `/feed/compose` | форма | валидация, autofill, optimistic/error states | G2 |
| `/profile` | собственный профиль | форма/состояние, приватность | G2 |
| `/profile/[username]` | динамический маршрут | SSR + SEO + back/forward + focus | G1/G2 |
| `/settings` | формы | privacy/settings, validation, RTL/длинные строки | G2 |
| `/people` | поиск/список | list + filter + keyboard/focus | G1/G2 |
| `/notifications` | список/SSE | SSR inbox + live refresh (SSE lifetime/refresh), empty/unavailable | G2 |
| `/rules` | статический контент | no-JS/SEO/canonical | G1 |
| `/` | redirect/entry | smoke, auth redirect | smoke |

**Tier 1 = 9 экранов + root redirect.** Этого достаточно, чтобы проверить все швы Stage 2B: SSR, hydration, формы, динамические маршруты, список, SSE, a11y/IME/SEO/no-JS.

## P5-1 pilot slice (2026-11-22)

Read-only routes без wasm для G1; зафиксированы web lead 2026-11-22 (content; **named sign-off waived by user decision 2026-11-22 — signatures not required**):

| Route | Роль в G1 |
| --- | --- |
| `/feed` | SSR list, pagination/refresh |
| `/profile/[username]` | dynamic route, SEO, back/forward |
| `/rules` | static/no-JS, canonical |

`/login` не входит: это форма, не read-only. Slice не расширяет Tier 1 и не меняет W7c DoD.

**Реализация 2026-11-22 (agent, signatures waived by user):** три маршрута смонтированы в `apps/social_web/server` (`/profile/{username}`) поверх `flora-shell::render`; данные — фиксированный G1 fixture, production data loading — P4-1b/P6-1.

**P6-1 срез 2026-11-23 (agent):** `/login` — shell-owned SSR-only no-JS форма (generated auth DTO copy, form-token/CSRF/honeypot/rate-limit, `__Host-` session+CSRF cookies, 2FA challenge, RTL); rollback — `SHELL_ROUTE_LOGIN=off` (route уходит в front door). **P6-1b срез 2026-11-23:** session lifecycle — refresh/rotation (CAS по refresh-токену), `/logout` (same-origin + CSRF, best-effort revoke, стирание cookies), `expiresAt` из login; `/login` не несёт hydration payload. **P6-1c срез 2026-11-23:** `/people` — SSR-список + GET-поиск (`?q=`, пилотные профили; `noindex` на поисковых вариантах, `SHELL_ROUTE_PEOPLE` rollback); header — logout-форма с hidden CSRF для живой сессии или ссылка «Войти»; signed-in страницы отдаются `private, no-store` с `Vary: Cookie`. **P6-1d срез 2026-11-23:** `/notifications` — authenticated Tier 1 route: live-session gate (аноним — `303 /login`, `no-store`), SSR-список на pilot-фикстуре, `private, no-store`, `noindex` без canonical, signed-in-only nav entry, `SHELL_ROUTE_NOTIFICATIONS` rollback; real data/SSE — residual. **P6-1e срез 2026-11-23:** `/profile` — authenticated Tier 1 own-profile route: session gate, viewer-фикстура (name/handle/bio/свои посты), ссылки на публичный профиль и `/people`, `private, no-store`, `noindex` без canonical, signed-in-only nav entry и `Active::ProfileOwn`, `SHELL_ROUTE_PROFILE` rollback; `requiresProfileCompletion=true` уводит после входа на `/profile` (idempotency digest сохраняет landing). **P6-1f срез 2026-11-23:** `/settings` — authenticated SSR-only 2FA-формы (`setup`/`enable`/`disable`) на закрытых auth-DTO, session-bound single-use tokens, CSRF/origin/rate-limit/min-fill/idempotency; setup secret/otpauth URI — только render-состояние (не в payload, `private, no-store`, не повторяется при replay); `SHELL_ROUTE_SETTINGS` rollback; settings view/resolver исключены из hydrate-артефакта. **P6-1g срез 2026-11-23:** `/` — entry redirect (`303 /login`, `no-store` + `Vary: Cookie`; signed-in браузер доходит до `/feed` через форму); rollback-матрица Tier 1 полная — `SHELL_ROUTE_ROOT`/`_FEED`/`_PROFILE_PUBLIC`/`_RULES` к существующим флагам, `/logout` смонтирован всегда. **P6-1h срез 2026-11-23:** per-route a11y-гейт — `ax_smoke --spawn-shell --session --axe` покрывает `/login` и authenticated `/profile`/`/notifications`/`/settings` в 3 locale × 3 engine (24/24 AX structure, axe 0 critical/serious); login form accessible name локализован. **P6-1i срез 2026-11-23:** G2 pre-flight на всех 8 Tier 1 routes (включая auth/SSR-only): рефлоу 640/320 без overflow, reduced-motion 0/0, axe 0 critical/serious × 8 routes × 3 engine; G2 не объявлен. **P6-1j срез 2026-11-23:** `/feed/compose` — authenticated SSR-only no-JS форма поверх `POST /api/auth/posts` (feed contract v2 + generated DTO, `ContentUpstream`, P0-D11 order, черновик при ошибке, `303 /feed`, `SHELL_ROUTE_COMPOSE`); a11y/G2 matrix — 9 routes. **P6-1 закрыт в agent scope 2026-11-23**: все Tier 1 non-chat routes смонтированы с rollback-флагом и per-route evidence; production rollout остаётся за G2/P0-D9 и контрактами real data. Evidence — [`p6_1_evidence.md`](p6_1_evidence.md).

**P6-2c срез 2026-11-24 (agent):** `/messages` существует на messaging origin как SSR-скелет (`apps/social_web/messaging_server`) + отдельный `chat`-артефакт с origin-bridge handshake (ticket→token→`/api/messaging/*` proxy); hydration, FSCP/unlock, real data и production chat cut остаются на `W7b2a2`. Evidence — [`p6_2_evidence.md`](p6_2_evidence.md).

**P6-2d срез 2026-11-24 (agent):** продуктовая точка входа — shell-origin `/messages` opener (`social_web_server::opener`, rollback `SHELL_ROUTE_MESSAGES`): SSR-only, живая сессия, CSRF-тикет через `/api/bridge/ticket`, iframe messaging origin с CSP `frame-src` ровно на него и SRI-pinned opener script; chat/keys остаются на messaging origin. Renewal переведён на `exp` bridge token, добавлены hard lock по истечении и `bridge:connected`/`bridge:error` ack. Separate-window, FSCP/unlock, real chat UI и production cut — остаются на `W7b2a2`. Evidence — [`p6_2_evidence.md`](p6_2_evidence.md).

**P6-2f срез 2026-11-24 (agent):** реальный data plane на messaging origin — список 1:1 диалогов и тред читаются через bridge proxy (`/api/messaging/conversations*`), `POST …/read`, retry и revision-guard; composer остаётся заперт до FSCP unlock. DTO — generated `chat.schema.json` → `flora-client-api-contracts`; messaging-страница получает полный design-token stylesheet. SSE, cross-tab/logout ack и provisioning — residual. Evidence — [`p6_2_evidence.md`](p6_2_evidence.md).

## Tier 2 — после G2 (Web)

| Route | Тип | Условие |
| --- | --- | --- |
| `/communities` | список сообществ | после G2, отдельная route group |
| `/communities/[communityId]` | детальная | после G2 |
| `/communities/own` | свои сообщества | после G2 |
| `/communities/[communityId]/settings` | формы | после G2 |
| `/compose` | глобальный композер | после G2; DOM/CSS, без canvas |
| `/messages` | чат | **committed: W2d — domain-only; production UI + messaging origin — W7b2a2**; `chat`-профиль; Leptos UI; no TS residual. |
| `/music` | музыкальный хаб | после G2; DOM/SVG, без canvas |
| `/music/artist/[artistId]` | артист | после G2 |
| `/music/genre/[genreId]` | жанр | после G2 |
| `/music/genre/[genreId]/[subgenreId]` | поджанр | после G2 |
| `/music/playlist/[playlistId]` | плейлист | после G2 |
| `/download` | статика | после G2; no-JS |

**Tier 2 = 12 экранов.** Chat — committed exception (W2d domain-only; production UI W7b2a2). Non-chat Tier 2 — post-G2 expansion; их TS/Next.js не считается residual и не входит в W7c DoD до отдельного commitment.

## Tier 3 — deferred

| Surface | Почему deferred |
| --- | --- |
| Music player/visualization (если выделяется в отдельный экран) | DOM/SVG; canvas-островов нет; после Tier 2 |
| Economy / personhood / FRC routes | W2d; отдельные доменные зеркала |
| `apps/www` static | отдаётся nginx; UI не содержит |
| Desktop | reserved, not developed (ADR-22); не web-target |

## Gov — отдельное committed-приложение (W8)

Gov не входит в Tier 1/2 Web. Это отдельное приложение `apps/gov` с собственным route list, который фиксируется и подписывается на старте W8 после Social G2 (ADR-18/20). До этого Gov — announced, не committed-closed; **без signed route list W8 не планируется и не оценивается**; W8 DoD — `hand-written production TS в Gov = 0` для этого route list; public-sector a11y/no-JS/store-grade — отдельный риск W8, не Tier 3 Web.

**2026-11-26 — W8 старт: route list записан, подпись waived.** Список зафиксирован по inventory floor `apps/gov/app/**/page.tsx` (10 маршрутов, срез 2026-11-26); ни один маршрут не выброшен. Signature component waived (user decision 2026-11-26): подписанты не изобретаются и не записываются. **Статус списка: `recorded; signature waived 2026-11-26`.** Machine-checked mirror — `apps/gov_web/server/src/routes.rs` (`COMMITTED_ROUTES`); тест фиксирует 10 путей, route group и mounted/remaining статусы.

| Route | Route group | Источник (`apps/gov/app/**/page.tsx`) | Shell slice (2026-11-28) |
| --- | --- | --- | --- |
| `/` | root (entry) | `apps/gov/app/page.tsx` | **mounted** — entry redirect `303 /login` (как source `redirect("/login")`), `no-store` + `Vary: Cookie`; rollback `SHELL_ROUTE_ROOT=off` |
| `/login` | login | `apps/gov/app/login/page.tsx` | **mounted** — shell-owned SSR no-JS auth-форма (form-token, same-origin, session CSRF, honeypot, min-fill, rate-limit, single-use/idempotency), `__Host-` cookies, 2FA challenge, `303 /overview`; rollback `SHELL_ROUTE_LOGIN=off` |
| `/circles` | `(civic)` | `apps/gov/app/(civic)/circles/page.tsx` | **mounted** — SSR no-JS civic page; rollback `SHELL_ROUTE_CIRCLES=off` |
| `/constitution` | `(civic)` | `apps/gov/app/(civic)/constitution/page.tsx` | **mounted** — SSR no-JS civic page; rollback `SHELL_ROUTE_CONSTITUTION=off` |
| `/journal` | `(civic)` | `apps/gov/app/(civic)/journal/page.tsx` | **mounted** — SSR no-JS civic page; rollback `SHELL_ROUTE_JOURNAL=off` |
| `/moderation` | `(civic)` | `apps/gov/app/(civic)/moderation/page.tsx` | **mounted** — SSR no-JS civic page: очереди/категории/статусы/раскрытие/блокировка; живая очередь и действия остаются в Next.js; rollback `SHELL_ROUTE_MODERATION=off` |
| `/overview` | `(civic)` | `apps/gov/app/(civic)/overview/page.tsx` | **mounted** — SSR no-JS civic page; rollback `SHELL_ROUTE_OVERVIEW=off` |
| `/proposals` | `(civic)` | `apps/gov/app/(civic)/proposals/page.tsx` | **mounted** — SSR no-JS civic page; rollback `SHELL_ROUTE_PROPOSALS=off` |
| `/sortition` | `(civic)` | `apps/gov/app/(civic)/sortition/page.tsx` | **mounted** — SSR no-JS civic page; rollback `SHELL_ROUTE_SORTITION=off` |
| `/treasury` | `(civic)` | `apps/gov/app/(civic)/treasury/page.tsx` | **mounted** — SSR no-JS civic page; rollback `SHELL_ROUTE_TREASURY=off` |

**Shell slice P6-6 substep 1 (2026-11-26, agent):** `/`, `/overview`, `/constitution` смонтированы в `apps/gov_web/server` на общем shell (`flora-shell::render` + `ShellPolicy::gov()`): SSR-only civic-страницы без wasm-артефакта и без script-тега, текст портирован из `apps/gov/app/(civic)/**` (ru); 200 — `public, max-age=60` + `Vary: Accept-Language`, civic 404 — `no-store` + `noindex,nofollow` без canonical; CSP/COOP/Referrer-Policy/nosniff/Permissions-Policy — из общего render-пути. Не смонтированные Gov-пути отдают civic 404; при включённом front door router fallback заменяется Next.js upstream. Остаются: `/login` (no-JS auth: proactive refresh до POST, no replay после 401), шесть civic-маршрутов, Gov a11y/IME/SEO/Lighthouse parity. Gates: `cargo fmt -p gov-web-server -- --check`, `cargo clippy -p gov-web-server --all-targets -- -D warnings`, `cargo test -p gov-web-server` (6 unit + 1 binary smoke + 8 HTTP-conformance).

**Shell slice P6-6 substep 2 (2026-11-28, agent):** весь floor (10/10) смонтирован в `apps/gov_web/server`. `/login` — shell-owned SSR no-JS форма на общих примитивах `flora-shell` (form-token TTL 60 min, same-origin, session CSRF, honeypot, min-fill, single-use/idempotency, anonymous per-IP limit), `__Host-` session+CSRF cookies, 2FA challenge, `303 /overview`, typed-ошибки на re-render, без script/hydration. `/circles`, `/journal`, `/moderation`, `/proposals`, `/sortition`, `/treasury` — SSR no-JS civic-страницы, текст портирован из `apps/gov/app/(civic)/**`; `/moderation` отдаёт статический словарь очередей/категорий/статусов/решения, живая очередь и действия остаются в Next.js. `/` ведёт на `/login` (как `apps/gov/app/page.tsx`), форма уводит живую сессию на `/overview`. Gates: `cargo fmt -p gov-web-server -- --check`, `cargo clippy -p gov-web-server --all-targets -- -D warnings`, `cargo test -p gov-web-server` (10 unit + 1 binary smoke + 8 login HTTP + 10 civic/route HTTP). **P6-6 не закрыт:** Gov a11y/IME/SEO/Lighthouse parity, живой data plane `/moderation`, session email gate, security review (no-JS auth/cookies/CSRF/refresh-replay) и production cutover остаются.

**Header nav — slice decision.** Nav показывает исходные `GOV_NAV_ITEMS` (`/overview`, `/moderation`) в исходном порядке: все записанные маршруты смонтированы, вкладка не ведёт в 404. Остальные civic-страницы — shell-страницы вне шапки, как в `apps/gov/app/_shell/gov_navigation.ts`; civic 404 перечисляет все смонтированные разделы, чтобы маршрут без вкладки оставался достижимым. Civic 404 отдаётся только путям вне floor.

## Mobile — committed routes (W9a gate)

Mobile не входит в Web Tier 1/2/3. Это отдельное committed-приложение `apps/social-mobile` (current: `apps/mobile`) с нативным UI (Kotlin/Compose + Swift/SwiftUI) и Rust core `flora-client-ffi`. Список Mobile committed routes фиксируется и подписывается на старте `W9a` в этом разделе (product + Mobile owner); до подписи `W9d`/`W9e` не стартуют. Черновые группы экранов — `W9c1` (auth/tabs), `W9c2` (messages/chat), `W9c3` (feed/profile/settings); они не заменяют signed list. Chat — committed (`W9c2`); no TS/Expo residual после `W9d`/`W9e`.

## Closure over committed scope (rev 20.4)

- **W2d/chat committed (2026-11-12).** W2d — domain mirrors only; production Web `/messages` — Leptos UI in W7b2a2 on the isolated messaging origin; Mobile chat — native UI W9c2; no TS/Expo residual для Web committed route list (Tier 1 + chat); Mobile — signed W9a list (см. выше); `products/fscp/ts` removed at W2c1b-security (non-chat; after fallback window, not gated on W7b2a2); `@flora/client-core`/`packages/flora_design` at W9e; `products/fgce/bindings/ts` — existing generated, W9e conditional when no supported residual consumer.

- **Chat origin.** Production Web `/messages` (W7b2a2) живёт на изолированном messaging origin (`messaging.<domain>`); W2d не выпускает production chat; Mobile chat — native Kotlin/Swift UI + Rust core; E2E-ключи не живут на shell origin; isolation mandatory, waiver not allowed for production chat.
- **Gov.** W8 — отдельное committed-приложение; Tier 3 Web-маршруты остаются deferred и не входят в W8 DoD.
- **Правило.** Любой committed DoD обязан явно сказать, что делает с chat/Gov: включает, исключает или оставляет на отдельном shell. Молчаливое расширение «0 TS» на некоммитнутые маршруты запрещено.

## Post-W7c residual topology (rev 20.6)

- **Один auth edge.** Rust shell остаётся единственной browser auth edge. Next.js, если остаётся для Tier 2 non-chat/Tier 3, — **read-only upstream renderer за Rust shell** (`UpstreamContext` read-only, form-scoped `RenderContext`, no cookies/CSP/CSRF session token), не второй shell; residual — signed acceptance + compromised-upstream test.
- **Scope.** Tier 2 non-chat/Tier 3 — вне 0-TS/Next.js-removal DoD; `W7b2a1` — Tier 1 non-chat only; Tier 2 non-chat — отдельный ADR/commitment.
- **Dependency removal.** `products/fscp/ts` removal at `W2c1b-security` unconditionally; `@flora/client-core`/`packages/flora_design`/`products/fgce/bindings/ts` at W9e — только при отсутствии supported residual consumer; иначе removal split/deferred с owner/date, residual consumer записан.

## Связь

- Route list → Tier → artifact/profile → features → budget: [`transition.md`](transition.md) §12.2.
- A11y/IME/SEO gates: [`stage2b_rust_ui.md`](stage2b_rust_ui.md) §1.1.
- Chat: [`flora-fscp-e2e`](../../.agents/skills/flora-fscp-e2e/SKILL.md), W2d + messaging origin.
- Pre-execution decisions: [`pre_execution_decisions.md`](pre_execution_decisions.md).
