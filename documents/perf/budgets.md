# Flora — performance budgets and reference profiles

**Статус:** active for W0a. **Владелец:** архитектор экосистемы совместно с владельцем perf/CI. **Единственный источник чисел** — этот файл; `next_architecture.md` §12 ссылается сюда и не дублирует таблицу.

Без профиля число не является гейтом. Все значения подтверждаются baseline в W0a и проверяются в CI. **New-artifact метрики:** baseline фиксируется при первом появлении артефакта (волна — в [`baseline_capture.md`](baseline_capture.md)); до этого действует absolute, не `baseline × 1.10`. **Stage 2B — committed (ADR-18):** UI-wasm и route-group бюджеты — плановые гейты committed path, не conditional.

## Reference profiles

| Профиль | Hardware / среда | Сеть | Сборка |
| --- | --- | --- | --- |
| `web-ci` | CI runner класса 4 vCPU / 16 GB (класс фиксируется в CI); Chromium stable; Lighthouse 12 | cold cache; 4G: 1.6 Mbps down, 750 kbps up, 150 ms RTT | `next build` / `wasm-opt -O3`; production |
| `web-mobile` | тот же runner; Chromium mobile emulation (Pixel 7 class) | 4G | production |
| `web-mobile-low-end` | реальное устройство Pixel 4a/6a class, Android 13, 4× CPU throttling (DevTools) | 4G | production; cold cache |
| `web-webkit` | WebKit/Safari runner (desktop + iOS simulator/device class); той же CI-класс | 4G | production; cold cache |
| `desktop-ref` | 4C / 16 GB; integrated GPU; 1440×900; 60 Hz; Windows 11 или Linux | local | `cargo build --release`; `wgpu` backend |
| `mobile-ref` | Android mid-tier (Pixel 6a/7a class, Android 14); iPhone 12/13 class (iOS 17) | 4G | release AAB/IPA; cold start после reboot |
| `mobile-low-end` | Android low-end (Pixel 4a/6a class, Android 13) | 4G | release AAB; cold start после reboot; реальное устройство |
| `server-ref` | 2 vCPU / 4 GB; PostgreSQL 16 локально | loopback | `cargo build --release`; SSE 1k соединений |

## Measurement protocol

- Warmup: 5 прогонов; measurement: 30 прогонов; отчёт p50/p95/p99.
- Для web — cold cache и warm cache отдельно; TTFB/LCP — Lighthouse + WebPageTest; INP/TBT — Chrome UX/Performance panel на трёх сценариях (feed, messages, profile); wasm size — compressed (brotli), startup — до первого кадра/интерактива.
- Для desktop — 1440×900, 60 Hz, сценарии feed/messages/profile; frame CPU — p95; input-to-photon — p95; RSS — peak.
- Для mobile — release build; cold start — после reboot; FFI call/event latency — p95; AAB size — compressed.
- Для server — p95 по 10k запросов; SSE reconnect — p95; 5xx rate — за окно; ring buffer — events/bytes per user.
- Для crypto — 1000 операций на том же устройстве/браузере; ratchet step — p95; сравнение с TS baseline.
- Для `InteractionMap` — entries/bytes и rebuild p95 на Desktop-сценариях; full rebuild отдельно от dirty-subtree; отчёт фиксирует route и число узлов. Web-target `InteractionMap` не использует.
- Каждый отчёт фиксирует commit hash, build flags, версию браузера/OS, профиль, был ли включён CPU throttling.

## Budgets

| Метрика | Профиль | Где | Цель |
| --- | --- | --- | --- |
| Web TTFB p95 / LCP p75 / INP p75 / TBT | `web-ci`, `web-mobile`, `web-mobile-low-end`, `web-webkit` | W7a/W8 | ≤ 300 ms / ≤ 2.5 s / ≤ 200 ms / ≤ 300 ms; не хуже baseline + 10% |
| Web wasm сборки: `core` / `fscp` / `chat` compressed | `web-ci`, `web-mobile` | Stage 2A `fscp`; W7b1-hydrated/W7b2a | **Stage 1 wasm не использует.** Stage 2A — route family (feed/messages), один client-domain артефакт на route family; `core` ≤ 0.9 MB; `fscp` ≤ 1.1 MB; `chat` ≤ 1.3 MB (W7b2a2 production); **UI sub-budget ≤ 0.7 MB compressed; UI и client domain — один route-group артефакт; UI-wasm входит в сумму модулей route group ≤ 2.0 MB; отдельного UI-wasm нет**; Stage 2B — shell (non-chat) и messaging (`chat`) — отдельные артефакты; island runtime в web-target отсутствует; CI собирает каждый `wasm-entry` и проверяет ровно один `.wasm` на route group |
| Web wasm startup / memory | `web-ci`, `web-mobile-low-end` | Stage 2A `fscp`; W7b1-hydrated/W7b2a | **Stage 2A `fscp`:** ≤ 300 ms до интерактивности; UI + client wasm + JS heap ≤ 80 MB. Stage 2B — те же цели для route-group артефакта |
| ClientCacheSnapshot bytes | `web-ci`, `web-mobile` | W7b1/W7b2a | ≤ 64 KB uncompressed / ≤ 16 KB brotli на маршрут; metadata only |
| G1 dev-velocity (`time-to-change`) | `web-ci` + process log | W7b1-ssr | median + p95; ≤ 2× React baseline (spike); W7c — ≤ baseline × 1.10; **sample — waived for G1 2026-11-22** (0 задач, production flag-on отсутствует; residual `G1-R2`, [`p5_g1_human_checklist.md`](../plan/p5_g1_human_checklist.md) §1.3); window — 2026-11-22 G1 spike; W7c measurement — open; определение — [`baseline_protocol.md`](baseline_protocol.md) §5 |
| G2 product-value | `web-ci` + moderated test | W7b1-hydrated | task success ≥ 90% (n ≥ 8; journeys: feed→profile→back, feed pagination/refresh, settings submit), 0 critical errors; error-free session ≥ 99%; defect/regression rate ≤ baseline × 1.10. **2026-11-22 user decision — architecture-first:** the study is deferred until after the architecture migration and TS removal. **2026-11-26 user directive:** G2 is closed (waiver-based, no calendar deadlines); the thresholds above remain the measurement definition and an operator post-release activity, not an implementation blocker; production release — product owner after informal tests.
| G2 cache/navigation | `web-ci`, `web-mobile` | W7b1-hydrated | `ClientCacheSnapshot` default authenticated; snapshot freshness window 30 s (поле `ttl_seconds`, не `UpstreamContext`); mutation invalidation; warm back-nav feed→profile→back ≤ 200 ms p75, no full reload, snapshot reuse; warm cache hit ≥ 90%; cross-route transfer ≤ baseline × 1.10; no second cache; prefetch — только public/non-user data. **2026-11-26:** re-measured at W7c and on operator release; not an implementation blocker. |
| SSR HTML bytes / `data-flora-id` count | `web-ci`, `web-mobile` | W7b1-ssr/W7b2a | W0a фиксирует absolute; до этого baseline × 1.10; id — только hydration roots/интерактивные узлы; полный per-node id — только по измеренной необходимости |
| Shell→flora-api hop | `server-ref` | W7a/W8 | ≤ 10 ms p95 (co-located); иначе входит в TTFB. **Callback Next.js → shell selected 2026-11-12; shell-prefetch not selected; no re-selection.** W0a records comparison evidence/TTFB; прямой `Next.js → flora-api` запрещён. |
| Upstream HTML rewriter | `server-ref` | W7a2 | W0a fixes absolute; interim baseline × 1.10; CPU included in shell SSR ≤ 50 ms p95; streaming backpressure; fail closed (503/maintenance), no raw pass-through. |
| Shell ReplayStore (Redis) | `server-ref` | W7a | W0a fixes absolute p95/availability; atomic `SET NX PX`; Redis unavailable — fail closed (form 503, bridge 401); HA/SLO required; in-memory dev only. |
| KMS sign p95 (`UpstreamContext`/`RenderContext`/media) | `server-ref` | W7a | W0a fixes absolute; baseline × 1.10; includes KMS + network |
| Server DB p95 (feed/messages/profile) | `server-ref` | W7a/W8 | ≤ baseline + 10%; query count на запрос фиксируется; pool wait ≤ 5 ms p95 |
| Shell SSR CPU / RSS | `server-ref` | W7a/W8 | SSR render ≤ 50 ms p95; shell RSS ≤ 256 MB; 5xx ≤ 0.1% |
| `flora-client-ffi` binary/startup | `mobile-ref` | W9a | AAB ≤ 40 MB; cold start ≤ 2.5 s; FFI init ≤ 50 ms |
| Media origin | `server-ref`, `web-ci` | W7a | signed URL issuance (browser shell-mediated + **native `POST /media/sign`**); **batch sign p95 для list/feed**; native sign rate-limit per user/device; Range/206; TTFB media ≤ baseline + 10%; egress ≤ baseline × 1.10; concurrent streams — числа в W7a DoD; expiry refresh-on-403 не считается silent retry |
| JS glue: first-party lines/bytes; third-party transfer | `web-ci` | W0a | ≤ 500 строк / ≤ 30 KB; third-party ≤ 150 KB compressed на route group (без media/user content); ffmpeg — lazy media-чанк вне initial-бюджета; CI |
| FGCE Desktop frame CPU p95 / input-to-photon / RSS | `desktop-ref` | W3/W5a | ≤ 2 ms p95 для поверхности ≤ 300×200 / ≤ 50 ms / ≤ 150 MB |
| FGCE full-window 1440×900 frame CPU | `desktop-ref` | W3 (при промоушене) | Бюджет не задаётся без partial invalidation или GPU-прохода: FGCE не поддерживает частичную перерисовку; 6 ms@1440×900 снято как недостижимое |
| FGCE atlas upload | `desktop-ref` | W3/W4 | ≤ 16 MB/кадр |
| FGT shaping p95 / cache hit / atlas growth | `desktop-ref` | W4 | ≤ 2 ms на 1k глифов / ≥ 95% / ≤ 16 MB |
| Client crypto ops / ratchet step | `web-mobile-low-end`, `mobile-ref` | Stage 2 atomic FSCP (`W1a+W1b+W2c1`) | без регрессии > 10% vs TS baseline; ratchet ≤ 2 ms p95 mid-tier |
| SSR: TTFB p95 / 5xx / SSE reconnect | `server-ref` | W7a/W8 | ≤ 300 ms / ≤ 0.1% / ≤ 5 s |
| SSE concurrent / reconnect / ring buffer | `server-ref` | W7a | ≥ 1k concurrent; reconnect p95 ≤ 5 s; reconnect overhead p95 — W0a baseline; ring buffer ≤ 256 events / ≤ 256 KB на пользователя; per-user ≤ 4 connections, per-IP ≤ 32; broker trigger — >1 shell instance; Redis-backed replay window or explicit resync budget |
| Mobile: binary size / cold start / FFI call / event latency | `mobile-ref` | W9a | AAB ≤ 40 MB / ≤ 2.5 s / ≤ 0.1 ms p95 / ≤ 16 ms |
| Mobile bridge command round-trip | `mobile-ref` | W9a | W9a baseline; interim baseline × 1.10; p95; один FFI/bridge contract (ADR-22); Tauri/WebView не используются |
| Mobile native UI: cold start / first interactive / INP / memory / host glue | `mobile-ref`, `mobile-low-end` | W9c1/M1, W9c2–W9d/M2 | Cold start ≤ 2.5 s; first interactive ≤ 3.0 s; INP p75 ≤ 200 ms; memory ≤ 200 MB; Kotlin/Swift host glue ≤ 500 строк / ≤ 30 KB; no wasm UI; W9a baseline фиксирует absolute |
| Desktop islands: count / memory per island / runtime modules | `desktop-ref` | W3/W5a | ≤ 8 / ≤ 16 MB max, average ≤ 8 MB; суммарно ≤ 64 MB (sum cap binds); один island-runtime модуль на процесс/окно |
| Web page total: main wasm + DOM memory | `web-ci`, `web-mobile` | W7b1-hydrated/W7b2b | ≤ 96 MB = client 80 + DOM/other 16; islands 0 в web-target; Desktop islands — отдельный `desktop-ref` бюджет; CI проверяет сумму компонентных cap'ов |
| Route group total | `web-ci`, `web-mobile` | W7b1-hydrated/W7b2a | **UI + client artifact** по матрице ≤ 2.0 MB compressed; единственный `cdylib` **на route group**: shell (non-chat) и messaging (`chat`) — отдельные артефакты; island runtime в web-target отсутствует. Route groups — separately instantiated wasm; код между артефактами не разделяется; app-wide sum cap применяется. Stage 2B Tier 1 — shell route group + messaging route group; duplication within Tier 1 = 0. |
| Cross-route navigation transfer (cold/warm) | `web-ci`, `web-mobile`, `web-mobile-low-end` | W7b1-hydrated/W7b2a | W0a fixes absolute; interim baseline × 1.10; feed→messages→profile cold transfer + warm cache hit ratio; shared chunk reuse; per-route artifacts must not exceed app-wide cap |
| InteractionMap: entries / bytes / rebuild p95 | `desktop-ref` | W5a | W0a фиксирует absolute; interim — baseline × 1.10; full rebuild — только при смене route/tree root, semantic-only — dirty subtree; web-target не применяется |
| FSCP group fan-out 128 / key backup/restore / device recovery / organizer | `web-mobile-low-end`, `mobile-ref`, `server-ref` | W1a/W1b/W2c1 | p95 ≤ TS baseline × 1.10; load fixture + vectors |
| DOM-to-image share export | `web-ci` | W7b2b | p95 ≤ 300 ms для 1080×1350; без серверного рендера |

**P5-0 record (2026-11-22, content).** Строки G1/G2 выше — принятый контент; **named sign-off waived by user decision 2026-11-22 — signatures not required**. Профиль — `web-ci` + process log (строка G1); sample — `baseline_protocol.md` §5; окно — период G1-спайка (фиксируется в отчёте P5-2). Числа живут только здесь; другие документы ссылаются на эту таблицу.

**P6-4 measurement (2026-11-26, agent, early slice `P6-4a`).** DOM-to-image share export: canvas-карточка 1080×1350, замер в `bridge_e2e` внутри chat route group; 7 экспортов на движок на `web-ci`-классе хоста: p95 **17 ms** Chromium, **7 ms** Firefox, **25 ms** WebKit при бюджете ≤ 300 ms. Evidence — [`p6_2_evidence.md`](../plan/p6_2_evidence.md), Slice P6-4a.

**FCS-2 re-baseline (2026-11-26, `P-FCS2`).** ML-KEM-768/ML-DSA-65 и PQXDH увеличивают `fscp`/`chat` артефакты и crypto startup; текущие absolute остаются до `FCS2-5`, где размер и startup пере-замеряются на `web-ci`/`web-mobile-low-end` вместе с FFI cross-build. `FCS2-G1` не закрывается без записанных измерений; изменение absolute — только отдельным ADR по правилу выше, молчаливое повышение запрещено.

**Startup measurement semantics (clarification 2026-11-22, user decision — signatures not required).** The `startup` budget is the runtime path from the moment the route-group artifact is available to the browser (warm immutable cache or after transfer) to hydration/interactivity. Network transfer is already bounded by the compressed-size budget and is reported separately; cold-transfer time is not part of the startup gate. Rationale: 300 ms at the `web-mobile-low-end` profile's 1.6 Mbps is ≈60 KB, below any committed route-group artifact (measured 192 432 B compressed), so a cold-cache startup gate at that profile would be unattainable by construction rather than a quality signal. No budget number changes; see [`p5_3_evidence.md`](../plan/p5_3_evidence.md) §9.4/§11.

**Feasibility note.** `chat` wasm size/startup — W0a-spike: если `1.3 MB`/`300 ms` не сходятся с ML-KEM + Argon2id + organizer, решение — lazy crypto worker (via ADR) или отдельный ADR на бюджет; молчаливое повышение запрещено. **UI sub-budget (rev 20.1):** UI-модуль имеет отдельный бюджет **≤ 0.7 MB compressed** (W0a item 28; chat route group); route-group total 2.0 MB compressed остаётся жёстким. Full-route-group spike — W6b/W7b1 (не vertical slice) обязан показать UI + domain в cap; если не сходится — route-list cut или route-group split через ADR; «lazy module split inside one artifact» не применяется. **Tier 1 feature set** фиксируется в W0a; economy/personhood/FRC не входят в Tier 1 без отдельного commitment; messaging origin — отдельный `chat` artifact, не часть shell artifact. Молчаливое повышение UI/route-group бюджета запрещено. Stage 1 (contracts+BFF) wasm-бюджета не имеет; FSCP-бюджет относится к атомарному Stage 2 cutover. Lazy crypto worker обязан иметь собственный контракт, бюджет и явную запись исключения из «one client runtime»; без этого он не вводится. **G1** (`W7b1-ssr`) проверяет TTFB/LCP/dev velocity без wasm; **G2** (`W7b1-hydrated`) — те же web-метрики + INP/TBT/startup + WebKit/Firefox residual. G1/G2 — quality gates: провал ведёт к capped remediation (≤2 цикла, ADR-20 §9) и повторному прогону, не к возврату TS UI; W7b2a/W7b2b–W8 стартуют после закрытия G2; **2026-11-26 G2 closed waiver-based (implementation-first), production release — оператор.** **M1/M2** — Mobile quality gates: M1 — shell + 2–3 native-экрана, a11y/IME, cold start; M2 — полный route list, INP/startup/memory/store. **Mobile native UI (Kotlin/Compose + Swift/SwiftUI + Rust core):** 2.5 s / 3.0 s / 200 ms / 200 MB / 500 строк — targets W9c1/M1; W9a baseline фиксирует absolute; no wasm UI; если не сходятся — route-group split или отдельный ADR, не молчаливое повышение. **Planning headroom (rev 21.2):** design target chat route group ≤1.8 MB compressed; hard gate 2.0 MB; per-feature budgets (economy/personhood/FRC-I) — W0a; FCS-2 PQ wasm budget — до v2; WebKit/Firefox — `web-webkit` profile + per-browser CSP/TT/COEP status (`csp.md`).

## Quality gates (non-numeric)

A11y/IME/SEO — бинарные гейты, не бюджеты: матрица G1/G2/M1/M2 — [`stage2b_rust_ui.md`](../plan/stage2b_rust_ui.md) §1.1; проверки — [`transition.md`](../plan/transition.md) §12. Perf-число не закрывает a11y/IME/SEO-гейт; провал — capped remediation (≤2 цикла, ADR-20 §9). No-JS public/Gov и SSR data-loading mode проверяются в G1/G2/W8.

## CI mapping

- `web-ci` — Lighthouse CI + Playwright + wasm size check + `contract-parity` на каждый PR, затрагивающий `apps/web`, `apps/_shared/ui`, `flora-client-web`.
- `web-mobile` — Chromium mobile emulation + Lighthouse mobile; перед W7b1-hydrated/W7b2a cutover.
- `web-mobile-low-end` — реальное устройство/device lab; INP/TBT и wasm startup; перед W7b1-hydrated/W7b2a/W7b2b и W8.
- `desktop-ref` — `cargo bench` + frame fixture + FGCE/`InteractionMap` на runner с меткой `desktop-ref`; nightly.
- `mobile-ref` — device lab / эмулятор для cold start и FFI latency; release-ветка.
- `server-ref` — load test SSE/HTTP на runner с меткой `server-ref`; nightly и перед cutover.
- `contract-parity` — отдельный job, не perf; см. `next_architecture.md` §12.

## Change policy

- Новый бюджет добавляется вместе с профилем и протоколом; число без профиля не принимается.
- Изменение бюджета — отдельный PR с baseline и объяснением; молчаливое повышение запрещено.
- Гейт релиза: после W0a — `value ≤ absolute`; `baseline × 1.10` действует как предохранитель до фиксации absolute и не отменяет его. Если baseline хуже absolute, расхождение — блокер с планом; исключение — отдельный ADR, не молчаливое правило. **Absolute и baseline фиксируются в W0a только отчётом [`baseline_capture.md`](baseline_capture.md); число без такого отчёта в гейт не переводится.** Для new-artifact строк baseline = `N/A (new artifact)` до первой волны; absolute действует сразу, первая измеренная величина становится baseline.
- Бюджет FGCE задаётся для Desktop-поверхности, а не для полного окна, пока нет partial invalidation или GPU-прохода. Web-target FGCE не содержит.
