# Baseline capture — W0a deliverable

**Статус:** template, unsigned. New-artifact строки заполнены по §1.8 (`N/A (new artifact; first: <wave>)`); измерения текущего стека (P0-B2), W0a absolutes (P0-B4) и подпись (P0-B5) открыты. W0a item 11 remains open; без этого файла absolute-гейты не переводятся в релизный гейт (interim `baseline × 1.10`). **W0b gate:** строки 1–29 (web/Mobile) заполнены и подписаны; Desktop-строки 30–32 — W3/W5a, не W0b blocker.

**Владелец:** perf/CI owner. **Со-подписанты:** архитектор экосистемы + security owner (для media/SSE/crypto строк).

**Нормативная база:** [`budgets.md`](budgets.md) — единственный источник целей и профилей; [`pre_execution_decisions.md`](../plan/pre_execution_decisions.md) §8 вход 8; [`next_architecture.md`](../../next_architecture.md) §0.6, §12.

## 1. Правила

1. Baseline и absolute фиксируются только отчётом этого файла; число без строки отчёта и хеша артефакта — не гейт.
2. Профили — ровно из `budgets.md` §Reference profiles; произвольный runner не создаёт профиль.
3. Протокол измерения — `budgets.md` §Measurement protocol (warmup 5, measurement 30, p50/p95/p99; web cold/warm отдельно).
4. Каждый отчёт фиксирует: commit hash, build flags, версию браузера/OS, профиль, CPU throttling, дату, автора, hash отчёта (sha256 артефакта CI).
5. `Baseline` — измеренное текущее значение на момент W0a. `Absolute` — гейт из `budgets.md`; если baseline хуже absolute — блокер с планом (не waiver).
6. До фиксации absolute действует предохранитель `baseline × 1.10`.
7. Формат даты — ISO `YYYY-MM-DD`. Пустая ячейка = не измерено; незаполненная строка блокирует W0a item 11.
8. **New-artifact строки.** Для метрик артефактов, которых на момент W0a ещё нет (wasm `core`/`fscp`/`chat`, route-group UI, `ClientCacheSnapshot`, `data-flora-id`, Rust shell, `flora-client-ffi`, Mobile native UI), `Baseline` = `N/A (new artifact)` до первой волны. Строка не блокирует item 11, если указаны owner, absolute и first-measurement wave; первая измеренная величина становится baseline и подписывается, absolute не пересматривается.

## 2. Capture matrix

Строки соответствуют бюджетным группам `budgets.md` §Budgets. Одна строка — один отчёт по одному профилю; несколько профилей — несколько строк.

| # | Метрика | Профиль | Baseline | Absolute | Owner | Date | Report hash |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Web TTFB p95 / LCP p75 / INP p75 / TBT | `web-ci` | | ≤ 300 ms / ≤ 2.5 s / ≤ 200 ms / ≤ 300 ms | perf/CI | | |
| 2 | Web TTFB p95 / LCP p75 / INP p75 / TBT | `web-mobile` | | то же | perf/CI | | |
| 3 | Web TTFB p95 / LCP p75 / INP p75 / TBT | `web-mobile-low-end` | | то же | perf/CI | | |
| 4 | `core` wasm compressed | `web-ci` | N/A (new artifact; first: W2a2) | ≤ 0.9 MB | Flora.Client | | |
| 5 | `fscp` wasm compressed | `web-ci` | N/A (new artifact; first: W2c1a) | ≤ 1.1 MB | Flora.Client | | |
| 6 | `chat` wasm compressed (W7b2a2 production) | `web-ci` | N/A (new artifact; first: W7b2a2) | ≤ 1.3 MB | Flora.Client | | |
| 7 | Route-group total (UI + client) | `web-ci` | N/A (new artifact; first: W7b1-hydrated) | ≤ 2.0 MB compressed | web lead | | |
| 8 | UI sub-budget (внутри route group) | `web-ci` | N/A (new artifact; first: W7b1-hydrated) | ≤ 0.7 MB compressed (chat route group; W0a item 28) | web lead | | |
| 9 | Wasm startup до интерактивности | `web-mobile-low-end` | N/A (new artifact; first: W2a2) | ≤ 300 ms | Flora.Client | | |
| 10 | UI + client wasm + JS heap | `web-mobile-low-end` | N/A (new artifact; first: W2a2) | ≤ 80 MB | web lead | | |
| 11 | `ClientCacheSnapshot` bytes | `web-ci` | N/A (new artifact; first: W7b1-hydrated) | ≤ 64 KB raw / ≤ 16 KB brotli | Flora.Client | | |
| 12 | SSR HTML bytes | `web-ci` | | W0a absolute | web lead | | |
| 13 | `data-flora-id` count | `web-ci` | N/A (new artifact; first: W7b1-ssr) | W0a absolute | web lead | | |
| 14 | Shell→`flora-api` hop | `server-ref` | | ≤ 10 ms p95 co-located | shell owner | | |
| 15 | DB p95 (feed/messages/profile) + query count + pool wait | `server-ref` | | ≤ baseline + 10%; pool wait ≤ 5 ms p95 | Social lead | | |
| 16 | Shell SSR CPU / RSS / 5xx | `server-ref` | N/A (new artifact; first: W7a) | ≤ 50 ms p95 / ≤ 256 MB / ≤ 0.1% | shell owner | | |
| 17 | Media origin issuance / TTFB / egress | `server-ref` | | ≤ baseline + 10% / ×1.10 | media owner | | |
| 18 | JS glue first-party lines/bytes; third-party transfer | `web-ci` | | ≤ 500 строк / ≤ 30 KB; ≤ 150 KB compressed | web lead | | |
| 19 | Client crypto ops / ratchet step | `web-mobile-low-end` | | no regression > 10% vs TS; ≤ 2 ms p95 | FSCP owner | | |
| 20 | SSR TTFB p95 / 5xx / SSE reconnect | `server-ref` | | ≤ 300 ms / ≤ 0.1% / ≤ 5 s | shell owner | | |
| 21 | SSE concurrent / reconnect / ring buffer | `server-ref` | | ≥ 1k / ≤ 5 s / ≤ 256 events | Social lead | | |
| 22 | `flora-client-ffi` AAB / cold start / FFI init | `mobile-ref` | N/A (new artifact; first: W9a) | ≤ 40 MB / ≤ 2.5 s / ≤ 50 ms | Mobile lead | | |
| 23 | Mobile bridge command round-trip | `mobile-ref` | N/A (new artifact; first: W9a) | W9a baseline; interim ×1.10 | Mobile lead | | |
| 24 | Mobile native UI: cold start / first interactive / INP / memory / host glue | `mobile-ref` | N/A (new artifact; first: W9c1) | ≤ 2.5 s / ≤ 3.0 s / ≤ 200 ms / ≤ 200 MB / ≤ 500 строк | Mobile lead | | |
| 25 | Mobile native UI: те же, low-end | `mobile-low-end` | N/A (new artifact; first: W9c1) | то же | Mobile lead | | |
| 26 | Web page total (main wasm + DOM memory) | `web-ci` | N/A (new artifact; first: W7b1-hydrated) | ≤ 96 MB (80 + 16) | web lead | | |
| 27 | Cross-route navigation transfer (cold/warm) | `web-ci` | N/A (new artifact; first: W7b1-hydrated) | W0a absolute; feed→messages→profile | web lead | | |
| 28 | FSCP group fan-out 128 / key backup / restore / device recovery / organizer | `web-mobile-low-end` | | ≤ TS baseline × 1.10 | FSCP owner | | |
| 29 | DOM-to-image share export | `web-ci` | | ≤ 300 ms для 1080×1350 | web lead | | |
| 30 | FGCE Desktop frame CPU / input-to-photon / RSS | `desktop-ref` | | ≤ 2 ms p95 / ≤ 50 ms / ≤ 150 MB | Desktop lead | | |
| 31 | FGT shaping / cache hit / atlas growth | `desktop-ref` | | ≤ 2 ms/1k глифов / ≥ 95% / ≤ 16 MB | Desktop lead | | |
| 32 | `InteractionMap` entries / bytes / rebuild p95 | `desktop-ref` | | W0a absolute; interim ×1.10 | Desktop lead | | |

Rows 12/13/27 absolute values are pending P0-B4 (owner: web lead); measurements for rows 1–3, 12, 14–15, 17–21, 28–29 are pending P0-B2.

**Desktop-строки (30–32)** входят в этот файл как baseline-источник, но не являются W0a item 11 блокером для web/Mobile; их absolute фиксируется при старте Desktop W3/W5a.

**New-artifact rows:** 4/9/10 — `W2a2`; 5 — `W2c1a`; 6 — `W7b2a2`; 7/8/11/26/27 — `W7b1-hydrated`; 13 — `W7b1-ssr`; 16 — `W7a`; 22/23 — `W9a`; 24/25 — `W9c1`. Baseline для 19/28 — текущий TS; первая Rust-величина — `W2c1a`. Строки 1–3, 12, 14–15, 17–18, 20–21, 29 измеряются на текущем стеке в W0a.

## 3. W0a sequencing

1. Зафиксировать CI runner-класс и версии браузеров (профиль `web-ci`); записать в отчёт.
2. Снять baseline на commit W0a baseline (до любых performance-изменений).
3. Перевести `budgets.md` absolute в гейт только после заполнения строк 1–29 и подписи.
4. При расхождении baseline > absolute — открыть блокер с планом; waiver запрещён (только ADR).
5. Пересборка baseline — при смене runner, браузера, toolchain или профиля; старые строки не удаляются, добавляется новая дата.

**Инструмент и протокол:** `node tools/baseline/run_baseline.mjs --profile <id> --url <url>` — операционный протокол в [`baseline_protocol.md`](baseline_protocol.md), профили в [`tools/baseline/profiles.json`](../../tools/baseline/profiles.json); артефакты (json/md/`manifest.json` с sha256) пишутся в `artifacts/baseline/` и не коммитятся. Ручной прогон в CI — workflow `baseline` (`workflow_dispatch`, не блокирует merge).

## 4. Подпись

| Роль | Имя | Дата | Подпись |
| --- | --- | --- | --- |
| Perf/CI owner | | | |
| Architect | | | |
| Security owner (media/SSE/crypto строки) | | | |
