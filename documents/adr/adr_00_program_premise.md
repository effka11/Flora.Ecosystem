# ADR-00 — Rust domain first, Rust UI gated

- Статус: accepted
- Дата: 2026-11-10
- Ревизия: 2026-11-10 (revision 5 — Stage 1 consumer: `flora-client-web` wasm-bindgen; SSR — TS до W7a)
- Владелец: архитектор экосистемы (совместно с владельцами Web и Mobile)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0, §7, §8.1, §11

> **Rev 21 note (2026-11-14):** Rust-домен first сохраняется. UI: Web — Leptos; Mobile — native Kotlin/Compose + Swift/SwiftUI + Rust core ([`ADR-22`](adr_22_platform_ui_substrates.md)); Desktop — not developed/reserved. ADR-19 superseded; ADR-17 deferred. Stage 1/2A boundaries не меняются.

## Контекст

Цель программы — уйти от TypeScript в Flora.Ecosystem. Основная стоимость — UI: `apps/web` ≈64,6k строк TS/TSX, `apps/mobile` ≈92,9k (77,9k без тестов), `apps/gov` ≈6,1k. Оценка полного перехода — 161–255 инженер-недель (±2×), из них W0a–W2d (домен и клиент) — 41–65.

Боли, названные в [`architecture.md`](../../architecture.md) §9, закрываются миграцией домена: дубль FSCP (`apps/web/lib/fscp` ≈2,9k строк), рассинхрон клиентских контрактов, хранение auth-токенов в `localStorage`. Переписывание UI эти боли не требует.

Документ `next_architecture.md` не сравнивал полный UI-rewrite с более дешёвой альтернативой. Это решение уровня программы, а не деталь реализации.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Полный UI-rewrite сразу | Один язык во всех слоях; единый view-layer для Web/Desktop/Mobile | 120–190 инженер-недель на UI-rewrite; риск остановки на полпути; Rust-тулинг UI дороже React |
| B. Stage 1 — Rust-домен + текущий TS-UI; Stage 2 — Rust-UI по гейту | Быстрые security/consistency wins; измеримый go/no-go; TS-UI остаётся fallback | «Один язык» откладывается; нужен явный Stage 2 gate |
| C. Оставить TS-домен и TS-UI | Нулевая стоимость миграции | Дубль FSCP, дрейф контрактов, токены в `localStorage`, отсутствие общего Rust-ядра |

## Решение

Принимается **вариант B**.

**Stage 1 (committed):** W0a–W2d. Rust-домен и клиент — `flora-client-contracts`, `flora-client`, `fscp-client`, транспорт, auth/session, storage, крипто SoT W2c; `contract-parity`; BFF-lite-контракт (ADR-06; сначала в Next.js-прокси, затем в Rust shell W7a). UI остаётся на Next.js/TS. **Потребитель Stage 1:** браузерный транспорт/auth/session идёт через `flora-client-web` — единственный wasm-bindgen-вход для Web/Gov; Next.js UI вызывает его через тонкий TS-адаптер. SSR остаётся TS/Next.js до W7a; `flora-client-server` потребляется Rust-shell с W7a. W2a/W2b выполняют per-file cutover `apps/web/lib/{apiClient,authorizedFetch,realtimeApi,sessionStore,floraApiProxy}.ts`; `localStorage` для access/refresh очищается в W2b. `fscp-client-wasm` — standalone-адаптер, не второй runtime на странице. Удаление дубля `apps/web/lib/fscp` — W7c (Stage 2) после первого production-потребителя Rust.

**Stage 2 (gated):** W3–W9. Rust-UI (`flora-ui`/`flora-web`, Rust SSR shell, W7a–W7c), FGCE-острова, Desktop и Mobile UI. Запуск только после W0a-spike: один маршрут на Leptos/Dioxus SSR+wasm против текущего Next.js с метриками TTFB p95, LCP p75, wasm size/startup, dev velocity.

**Критерий Stage 2:** измеримая выгода сверх «один язык» — паритет TTFB/LCP при меньшем JS, переиспользование view-layer с Desktop/Mobile, снижение стоимости изменений. Если выгоды нет, программа останавливается на Stage 1, TS-UI сохраняется, allowlist не обнуляется, W9e переносится.

ADR-01 (web substrate) и ADR-02 (mobile UI) остаются `proposed` и уточняют Stage 2; они не отменяют это решение.

## Последствия

- Stage 1 финансируется и выполняется независимо от Stage 2.
- Stage 1 имеет production-потребителя: `flora-client-web` (wasm-bindgen) в браузере; SSR — TS до W7a. Без этого моста Stage 1 не закрывается.
- Stage 2 не является автоматическим продолжением: W7b1 go/no-go и W7c stop/go сохраняются.
- Mobile W9 не запускается без отдельного продуктового commitment.
- `next_architecture.md` §11 помечает Stage 1/Stage 2; W0b создаёт каркасы Stage 1, крейты Track B — на старте своих волн.
- Если Stage 2 не принят, `next_architecture.md` остаётся картой будущего, а production — Stage 1 + TS-UI.

## Пересмотр

Триггеры: результаты W0a-spike; W7b1 go/no-go; продуктовый commitment на Desktop/Mobile; изменение оценки > 30%. Дата пересмотра — после W0a-spike, не позднее W7b1.

## Примечание ADR-18/19

[`ADR-18`](adr_18_rust_web_ui_committed.md) коммитит Rust web UI (Stage 2B); [`ADR-19`](adr_19_rust_mobile_ui.md) коммитит Rust Mobile UI (W9a–W9e). «Отдельный продуктовый commitment» для Mobile выполнен ADR-19; Stage 1/2A остаются переходными.

## Rev 20.4 errata (product decision 2026-11-12)

- **Stage 2A — full committed:** `W1a+W1b+W2c1a` + `W2a2+W2b2+W2c2`; `W2c1b` — Stage 2B cleanup after `W7b2a2`; retention review и возврат к per-route Stage 2B не применяются.
- **W2d/chat — committed:** FSCP cutover имеет production consumer; residual отсутствует.
- Goal — full committed route list, включая chat; отказ от Stage 2A/W2d/Rust UI — только superseding ADR.
- Детали — [`next_architecture.md`](../../next_architecture.md) §0.6, [`w0a_decision_record.md`](../plan/w0a_decision_record.md).

## Rev 20.5 errata (execution closure 2026-11-12)

- **W2d — domain-only:** production chat surface + messaging origin — `W7b2a2`; «production consumer» в Rev 20.4 читается как domain consumer; product scope не меняется.
- **«Full committed route list»** читается как Tier 1 + committed chat; Tier 2 non-chat/Tier 3 — вне 0-TS DoD до отдельного commitment.

## Rev 21.4 errata (user decision 2026-12-12)

- **Tier 2 non-chat — committed.** Действующий end-state — полный инвентарь `apps/web/app` на cutover (Tier 1 + Tier 2 non-chat + chat), `apps/gov/app` (10 page-файлов) и все 47 файлов `apps/mobile/app`; Tier 3 остаётся вне 0-TS/Next.js-removal DoD. Решение — [`ADR-29`](adr_29_client_end_state.md); Rev 20.5 остаётся историческим baseline 2026-11-12 и не переписывается.
- **Геометрия клиентского UI.** Размещение web/Gov/mobile — по [`ADR-28`](adr_28_client_trellis.md): рёбра на fine-клетках, добавленные пиксели — только явный nudge из ledger.
- **Visual parity.** Визуальный паритет с TS-сборкой — обязательный гейт cutover-срезов; артефакт — [`visual_parity.md`](../plan/visual_parity.md).
