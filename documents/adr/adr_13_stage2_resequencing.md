# ADR-13 — Stage 2 sequencing and web Track B simplification

- Статус: `proposed`; частично superseded by [`ADR-14`](adr_14_web_single_substrate.md) (`accepted` 2026-11-22)
- Дата: 2026-11-10
- Владелец: архитектор экосистемы совместно с владельцами Web и безопасности
- Supersedes (частично): [`ADR-08`](adr_08_stage2_scope.md) (порядок W3/W5a-min/W5b1/W6b и скоуп web-островов), [`ADR-11`](adr_11_stage2_pilot.md) (commitment boundary пилота), [`ADR-12`](adr_12_track_b_seam.md) (размещение сессии и скоуп web-острова)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0, §1, §3–§7, §8.3, §9.2, §10–§13

## Контекст

Независимое ревью ревизии 10 по шести осям (простота, чистота, оптимизация, расширяемость, читаемость, безопасность) дало один системный вывод: документ дисциплинированно описывает **что** строить, но коммитит значительную часть Track B и design-инфраструктуры **до** первого измерения выгоды Stage 2.

Факты, на которых основано решение:

1. `estimates.md` фиксирует committed до go/no-go = 1a + 1b-shell + W3 + W5a-min + W5b1 + W6b = 41–64 инж.-нед. Пилот W7b1 по §7.2 идёт **без островов**. Значит, 15–23 недели Track B/design расходуются до первого go/no-go.
2. Committed island set — превью композера, коллажи, визуализация музыки. Превью и коллажи выражаются DOM/CSS; визуализация музыки — неинтерактивный canvas. Полная интерактивная сессия (`IslandSession`, `dom-mirror`, island `canvas-ui`) для этого набора не требуется.
3. Сессия split на два крейта — `apps/_shared/island-session` (min) и `libs/fgui` (full) — создаёт две реализации, два набора тестов и будущий «промоушен».
4. `flora-web` был описан и как общий framework (router, forms, validation), и как слой поверх Leptos/Dioxus (ADR-01). Это дублирование framework поверх framework; ADR-15 удаляет `flora-web` из target.
5. Контрактный codegen допускает «`typify`/`progenitor` или schema-diff»; режим генерации (build.rs vs checked-in) не выбран. Это влияет на воспроизводимость и ревью.
6. `flora-api` переходит в Bearer-only, а публичный HTTP объявлен замороженным. Для внешнего потребителя принятие cookie — часть контракта; нужен versioned deprecation window.
7. Origin bridge выдаёт messaging origin access token ≤ 5 min, но audience/scope не специфицированы. Без ограничения token даёт полный API, а не только messaging.
8. Messaging origin isolation (ADR-10) — **accepted 2026-11-22 (content)**; для E2E plaintext и ключей same-origin XSS — доминирующая угроза.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить порядок и скоуп ревизии 10 | Минимум правок; острова и design готовы к W7b2b | 41–64 недели до первого go/no-go; Track B-инфраструктура без подтверждённого интерактивного потребителя; дублирование framework |
| B. Resequence: pre-go только 1a + 1b-shell + W7a/W7b1; W3/W5a-min/W5b1/W6b — после go; web-острова DOM-first; один `fgui` min/full; framework primitives | Раннее evidence; меньше committed-риска; один session-крейт; меньше кода | W7b2b откладывается; интерактивный остров требует отдельного решения; design-токены для Rust UI появляются позже |
| C. Остановиться на 1a + 1b-shell | Минимальная стоимость; Rust-домен и транспорт закрыты | Цель (a) «0 production TS в Web/Gov» не достигается; Stage 2 остаётся опцией |

## Решение

Принимается **вариант B**.

### 1. Commitment boundary

- **Committed до W7b1 go/no-go:** Stage 1a (W1a, W1b, W2a1, W2b1, W2c1) + 1b-shell (W2a2, W2b2, W2c2) + пилот W7a + W7b1. Это **42–67 инж.-нед.** по `estimates.md`.
- **После W7b1 go/no-go:** W6b (design SoT), W3 (FGCE island для неинтерактивной визуализации), W7b2a, W7b2b, W7c, W8. Это **45–70 инж.-нед.** (Track A 41–64 + W3 4–6).
- **Условно после go:** W5a-min + W5b1 — только под named интерактивный canvas-сценарий (6–9 инж.-нед.); W5a-full (FGUI) — 3–5 инж.-нед.; W4/W5b2/W6 — по прежним триггерам; **W9a–W9d — committed (ADR-19)**.
- **W2d — committed by product decision 2026-11-12:** chat/economy/personhood/frc-i входят в W2d; Web `/messages` — Rust UI W7b2a; Mobile chat — Rust UI W9c2; residual отсутствует.
- **`chat` budget:** если feasibility spike W0a не сходится с ML-KEM + Argon2id + organizer, fallback — lazy crypto worker/module; выбор оформляется отдельным ADR до W2c1b, молчаливое повышение бюджета не допускается. **Leptos — product preference; Dioxus — только hard fail 2+ gates + explicit user decision.**

### 2. Web islands — DOM-first

- **Committed web islands (post-go):** превью композера и коллажи — DOM/CSS; визуализация музыки — `fgce-wasm` без hit-test, focus, session и DOM-зеркала.
- **Интерактивный canvas-остров** (`ui-driver` + `fgce-adapter` + `fgui` min + `dom-mirror`) вводится только под named сценарий после W7b1 go. Первый сценарий — один vertical slice (превью композера) с фикстурой `InteractionMap` + DOM-зеркало; обобщение — после измерения.
- **`canvas-ui`** остаётся view-layer для интерактивного острова; для DOM-острова и неинтерактивного canvas не используется.
- **`dom-mirror`** обязателен только для интерактивного FGCE-острова; для DOM-острова ARIA уже в DOM, для неинтерактивного canvas зеркало не требуется.

### 3. Один session-крейт

- `libs/fgui` получает features:
  - `min` — `IslandSession`: hit-test, hover, pressed, focus, activation, pointer capture; `SessionSnapshot` — focus/pressed/hover; без selection/caret/IME/scroll;
  - `full` — focus traversal, scroll, drag, selection, caret.
- `apps/_shared/island-session` из target map удаляется; `apps/_shared/canvas-ui` использует `fgui` (`min`/`full`). Промоушен-миграция не требуется.
- `fgui` остаётся host-neutral `libs`-крейтом; `dom-mirror` и `ui-driver` — host-адаптеры.

### 4. Композиция — app view, не framework

- Router, forms, validation и SSR-примитивы — у выбранного framework (Leptos/Dioxus, ADR-01).
- Композиция приложения и брендовые экраны — в `apps/web/view`/`apps/gov/view`; отдельного `flora-web` нет (ADR-15); второй router/forms/validation не создаётся.
- `flora-ui` остаётся design system (токены, компоненты, grid, ARIA-примитивы).

### 5. Контракты — checked-in codegen

- Источник — `artifacts/contracts/*.schema.json`; Rust-типы генерируются `typify`, TS-типы — из той же схемы.
- Generated код **checked-in**; CI job `contract-schema` перегенерирует и падает на diff. `progenitor` не используется, пока источник — JSON Schema.
- `generated` и `hand-authored` типы живут в разных модулях; lint запрещает смешивание в одном файле.
- `build.rs` не ходит в сеть и не генерирует контракты; сборка воспроизводима без codegen-шага.

### 6. Auth deprecation

- `flora-api` становится Bearer-only с versioned deprecation window для legacy cookie: один релиз acceptance, затем 401.
- W7a DoD включает тест: legacy cookie → 401; Bearer → 200; mixed → 401 без cookie-fallback.
- Публичный HTTP считается замороженным с учётом этой deprecation; изменение фиксируется в release notes.

### 7. Безопасность

- **Bridge token:** shell минтит токен с `aud=messaging` и route allow-list; messaging origin не получает полный пользовательский access token. Сервер отклоняет scoped token на не-messaging маршрутах.
- **Isolation hard gate:** маршрут, который держит E2E plaintext или ключи, обязан жить на изолированном origin (ADR-10). Если изоляция отклонена — это принятый риск с подписью владельца безопасности до W7b2b, а не «отдельное решение потом».
- **Auth adversarial suite:** cookie tossing, fixation, CSRF bypass, open redirect, token replay, cross-tab, refresh rotation — отдельный набор тестов до W7a.
- **`dom-mirror` closed set:** зеркало строит только узлы из `InteractionMap`; неизвестный `data-flora-id` отклоняется тестом.
- **Storage cleanup:** после login `localStorage`/`sessionStorage`/IndexedDB не содержат legacy-ключей; runtime/CI assertion.
- **Single snapshot serializer:** escaping `ClientCacheSnapshot` живёт в `apps/_shared/server` и тестируется на Web и Gov.
- **Preview FFI export test:** `fscp-mobile-ffi` экспортирует только `open_notification_preview`; symbol/ABI test.
- **CSP lint:** CI падает на `unsafe-inline`/`unsafe-eval` вне разрешённого `wasm-unsafe-eval`.

### 8. Dual-run sunset

- Next.js fallback живёт per-route ограниченное окно (фиксируется в W0a route list, default ≤ 8 недель на маршрут).
- После паритета маршрут удаляется из Next.js, а не остаётся «на всякий случай».
- W7c DoD включает список маршрутов с истёкшим окном и удалённым fallback.

## Последствия

- Pre-gate spend снижается с 57–90 до **42–67** инж.-нед.; W3/W5a-min/W5b1/W6b больше не входят в committed до go/no-go.
- `apps/_shared/island-session` исчезает из target map; `libs/fgui` получает features `min`/`full`; `ui-driver`, `fgce-adapter`, `canvas-ui`, `dom-mirror` остаются host-адаптерами и становятся conditional для web.
- `flora-web` не вводится; композиция — app view; `flora-ui` остаётся design system.
- Контрактный pipeline становится воспроизводимым: checked-in generated код + schema-diff.
- Auth-поверхность получает явную deprecation; bridge-токен ограничен messaging.
- W7b2b DoD упрощается для committed web: DOM-острова + optional non-interactive FGCE; интерактивный остров — отдельный vertical slice.
- ADR-08/11/12 в части, противоречащей этому ADR, считаются изменёнными после `accepted` ADR-13. До принятия действуют ADR-08/11/12 в текущем виде, а `next_architecture.md` помечает изменения как «предложено (ADR-13)».

## Пересмотр

Триггеры: W7b1 go/no-go; named интерактивный canvas-сценарий; Desktop commitment (W5a-full); изменение pre-gate оценки > 30%; отказ от one-language UI (переход к варианту C). Пересмотр — после W7b1.

## Примечание ревизии 12

**Примечание ревизии 13.** [`ADR-14`](adr_14_web_single_substrate.md)/[`ADR-15`](adr_15_target_v13_closure.md) (`proposed`) меняют §1 (commitment boundary), §2 (web islands) и §4: pre-G1 = 1a + W2a2 + W7a + W7b1-ssr; W2b2/W2c2 — после G1; Track B — Desktop-only; web-target без FGCE и `dom-mirror`; `flora-web` не вводится, композиция — app view; один browser auth edge. Остальные пункты — один session-крейт `libs/fgui`, checked-in codegen, auth deprecation, security gates и dual-run sunset — сохраняются.

**Примечание ревизии 14.** [`ADR-16`](adr_16_target_v14_stage1_product.md) (`proposed`) выносит W6b/flora-ui sequencing: `apps/_shared/ui` scaffold создаётся в W0b, W6b дополняет design-SoT post-G2; W7b1-ssr использует scaffold. Target — Stage 1 product, Stage 2 — gated R&D.

**Примечание ревизии 15.** Stage 1 product = `W1a+W2c1+W2a1+W2b1`; `W1b`/`W2a2` — Stage 2; `wasm-entry` — единственный `cdylib`; `render-contracts` — `libs/render_contracts`; media signed URL; envelope `key_id`/rotation; cross-route budget. Pre-G1 25–39; path to G2 36–57.

**Примечание ревизии 16.** Stage 1 product = `W2a1+W2b1`; FSCP-cutover `W1a+W1b+W2c1` — один атомарный срез Stage 2; Stage 2 — один vertical slice; Desktop — announced product (ADR-17). Оценки — [`estimates.md`](../plan/estimates.md).

**Примечание ревизии 17.** Resequencing применяется к **Stage 2B** (Rust web UI, conditional); Stage 2A (Rust-домен за TS UI: `W1a+W1b+W2c1+W2a2+W2b2+W2c2`) — committed target. `W2b2/W2c2` не после G1; G1/G2 — только Stage 2B. `W6b`/`flora-ui` — Stage 2B. Детали — [`next_architecture.md`](../../next_architecture.md), [`stage2b_rust_ui.md`](../plan/stage2b_rust_ui.md).

**Примечание ревизии 19.** Stage 2B — **committed** (ADR-18); resequencing сохраняется: `W6b` (design-SoT/`flora-ui`) стартует до `W7b1-ssr` и завершается до `W7b2a`; G1/G2 — quality gates.

**Примечание ревизии 20.4.** Product decision 2026-11-12: Stage 2A — full committed (`W1a+W1b+W2c1` + `W2a2+W2b2+W2c2`), W2d/chat — committed; resequencing Stage 2B не меняется, G1/G2 остаются quality gates. Действующая норма — [`next_architecture.md`](../../next_architecture.md) §0.6.
