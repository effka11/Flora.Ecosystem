# ADR-14 — Web target: single DOM substrate and evidence-first pilot

- Статус: `accepted` (content approved 2026-11-22; named sign-off: архитектор + владельцы Web/безопасности — `<fill>`); amended by [`ADR-15`](adr_15_target_v13_closure.md)/[`ADR-16`](adr_16_target_v14_stage1_product.md)
- Дата: 2026-11-10; принято: 2026-11-22
- Владелец: архитектор экосистемы совместно с владельцами Web и безопасности
- Supersedes (частично): [`ADR-08`](adr_08_stage2_scope.md) (web islands, W5a/W5b1), [`ADR-13`](adr_13_stage2_resequencing.md) (sequencing, web island scope)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0, §1, §3–§7, §8.3, §9.2, §10–§13

## Контекст

Ревью ревизии 11 по шести осям дало три системных вывода:

1. **Детализация перевёрнута.** Условный Track B (движок, сессия, швы, кадр) занимает ~370 строк, committed Track A — ~34. Единственный committed web-потребитель FGCE — неинтерактивная визуализация музыки, которая выражается DOM/SVG; при этом web-target несёт `flora-ui-contracts`, `ui-driver`, `fgce-adapter`, `canvas-ui`, `dom-mirror` и отдельный wasm-модуль.
2. **Пилот гейтится клиентским runtime.** `W7a` требует `1b-shell`, хотя из 1b-shell ему нужен только `W2a2` (`flora-client-http`); `W2b2` (браузерный auth/session) и `W2c2` (браузерный storage) для SSR-шелла не нужны. Первое доказательство UI-тезы откладывается на 6–10 недель.
3. **Изоляция не достроена.** SEC-1 хранит ключи в IDB конкретного origin; bridge передаёт только access token; messaging origin с E2E-plaintext остаётся без модели ключей и без описанного пути в API (прямой `flora-api` потребовал бы CORS и обошёл бы shell).

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить ревизию 11 | Минимум правок; web islands формально committed | Web-target платит за несуществующий интерактивный canvas; пилот поздно; изоляция нереализуема |
| B. Один субстрат + два гейта | Web проще, evidence раньше, Desktop сохраняет canvas; изоляция с независимым unlock | Потеря общего view-layer web↔Desktop; Desktop откладывается |
| C. Полный отказ от Rust-UI | Минимальная стоимость | Цель (a) не достигается; Rust-домен остаётся без UI-потребителя |

## Решение

Принимается **вариант B**.

**Голосование.** §1–§2 — основное решение (web substrate + gates); §3–§6 — errata к ADR-10/12 и документу, могут приниматься отдельными голосами в W0a. Это снижает all-or-nothing риск одного ADR.

### 1. Web-target — только DOM

- Web/Gov не содержат canvas-островов: превью композера и коллажи — DOM/CSS; музыкальная визуализация — DOM/SVG.
- `fgce-wasm`, `ui-driver`, `fgce-adapter`, `canvas-ui`, `dom-mirror` в web-target не входят; `dom-mirror` удаляется из target map.
- Track B — `apps/Desktop` conditional; `fgui` min/full, FGT, `text-adapter`, `a11y` — Desktop-only ветки.
- Web-страница грузит ровно один client runtime (`core`/`chat`); island runtime отсутствует.
- Общими для web и Desktop остаются домен (`flora-client*`, `fscp-*`) и contracts; общий view-layer не обещается.

### 2. Evidence-first pilot: G1 до клиентского runtime

- `W7a` зависит от `W2a2` + `W2b1`, не от полного `1b-shell`.
- **G1:** `W7b1-ssr` — Rust-шелл + view-layer + 2–3 read-only маршрута без wasm. Метрики: TTFB/LCP, dev velocity, паритет HTML/статусов/заголовков.
- **После G1:** `W2b2` (auth/session client) + `W2c2` (storage/state), затем `W7b1-hydrated` (профиль `core`).
- **G2:** `W7b1` go/no-go по goal-метрике, INP/TBT, wasm size/startup, defect rate.
- Если G1 не пройден — stop на 1a + TS-UI; W2b2/W2c2 не стартуют. Если G2 не пройден — stop на `W7a`/`W7b1-ssr`; W7b2a/W7b2b–W8 не коммитятся.

### 3. Контракты — Track B-only

- `flora-ui-contracts` features: `canvas` (`ViewLayer`/`ViewNode`, `InteractionSource`, `FrameStamp`, `SessionSnapshot`, `InteractionMap`, `UiDecision`) и `text` (только W4).
- `ViewLayer` не возвращает `InteractionMap`; карта — отдельный `InteractionSource`. Track A не компилирует contracts вообще.
- `dom-mirror` из target удалён; Desktop a11y использует AccessKit/нативный адаптер.

### 4. Идентичность и устаревание

- `NodeId` list items строится из доменного ID (message/profile id), не из порядка sibling; reorder не меняет id.
- Frame transaction: `ui-driver` публикует `InteractionMap` и `Snapshot` одной транзакцией; mismatch поколений — fail/telemetry, stale-map fallback отсутствует; retry bound — ADR-16.

### 5. Изоляция messaging

- Messaging origin делает **независимый unlock** (свой Argon2id + key backup через bridge-token); E2E-ключи не пересекают origin и не передаются через `postMessage`.
- Bridge-token (`aud=messaging` + route allow-list) даёт доступ только к shell-прокси messaging, не к `flora-api` напрямую; `flora-api` остаётся browser-free.
- Refresh — rotation с reuse detection (token family) и security event; cross-tab координируется Web Locks.

### 6. Статусы

- Статусная матрица — две колонки: `current` (accepted ADR) и `target` (proposed). Один статус на решение.
- До `accepted` ADR-14 действует accepted ADR-08; расхождение помечено явно, а не выдаётся за committed.

## Последствия

- Pre-G1: 1a + W2a2 + W7a + W7b1-ssr = **31–49** инж.-нед. (вместо 42–67); post-G1 hydrated — 11–18.
- Web-target теряет 6 крейтов и один wasm-модуль; a11y/input модель одна — DOM.
- Track B/Desktop становится явно условным; W3/W5a/W5b1/W6 запускаются только под named Desktop-продукт после G2.
- ADR-08 в части web islands и W5a/W5b1 считается изменённым после `accepted` ADR-14; ADR-13 — в части sequencing и web island scope.
- Остаточный риск — потеря общего view-layer web↔Desktop; принят как цена одного субстрата. Если общий view-layer станет обязательным — новый ADR и пересмотр web-target.

## Пересмотр

Триггеры: G1/G2; named интерактивный web-сценарий; Desktop commitment; изменение pre-G1 оценки > 30%; отказ от one-language UI. Пересмотр — после W7b1.

## Примечание ревизии 14

[`ADR-16`](adr_16_target_v14_stage1_product.md) (`proposed`) уточняет hydration: `data-flora-id` эмитится из `libs/view_id::NodeId`, а не из Track B-only `flora-ui-contracts`; id ставится только на hydration roots/интерактивные узлы. Track B остаётся Desktop-only.

## Примечание ревизии 15

Rev 15: `apps/<App>/wasm-entry` — единственный `cdylib`; `flora-client-web` — библиотека; media — отдельный origin + signed URL; cross-route transfer — отдельный бюджет; pre-G1 = 25–39, path to G2 = 36–57.

## Примечание ревизии 13

[`ADR-15`](adr_15_target_v13_closure.md) (`proposed`) дополняет это решение: `flora-web` не вводится (композиция — app view), один browser auth edge, Mobile без FGCE/fgui, `fscp-client` — чистая FSM с persistence в `flora-client-chat`, `crypto_backend=ts` удаляется на W2c1, shell control-plane schema + hydration contract, messaging iframe primary/COOP fallback, `ClientStateEnvelope` AEAD/AAD, frame transaction, FFI command ABI. Web-target остаётся DOM-only; Track B — Desktop-only.
