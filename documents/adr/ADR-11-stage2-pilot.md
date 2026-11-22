# ADR-11 — Stage 2 pilot-then-commit

- Статус: `accepted` (content approved 2026-11-22; named sign-off: архитектор + владельцы Web/Mobile — `<fill>`); sequencing amended by [`ADR-13`](ADR-13-stage2-resequencing.md) (`proposed`); G1/G2 — quality gates per [`ADR-18`](ADR-18-rust-web-ui-committed.md)
- Дата: 2026-11-10; принято: 2026-11-22
- Владелец: архитектор экосистемы совместно с владельцами Web и Mobile
- Вступил в силу 2026-11-22 (content); до этого действовал [ADR-08](ADR-08-stage2-scope.md).
- Supersedes (частично): [`ADR-08`](ADR-08-stage2-scope.md) (commitment boundary Stage 2)
- Связанные разделы: [`next-architecture.md`](../../next-architecture.md) §0, §7.2, §11, §13; [`ADR-00`](ADR-00-program-premise.md), [`ADR-09`](ADR-09-stage1-scope.md)

## Контекст

ADR-08 фиксирует committed Stage 2: Track A + shell (W6b, W7a–W7c, W8) + web-острова (W3 + W5a-min + W5b1; W5a-full — conditional). При этом ADR-00 требует измеримой выгоды сверх «один язык» и gated запуск Stage 2; W7b1 уже содержит go/no-go. Оценка Stage 2 — 120–190 инженер-недель; большая часть стоимости — UI-rewrite 71 221 строк `apps/Web` и 6 109 `apps/Gov`. Коммитить весь Stage 2 до пилота — значит платить за UI-rewrite без доказанной выгоды; откладывать web-острова — терять уже готовый consumer.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить Stage 2 committed (ADR-08) | Один план, нет развилки | 120–190 недель до первой проверки; риск остановки на полпути |
| B. Pilot-then-commit: web-острова committed; Track A — пилот W7a + 2–3 маршрута, commit W7b2a/W7b2b–W8 после go/no-go; 1b-shell входит в пилот | Ранняя проверка TTFB/LCP/INP/TBT, wasm, dev velocity, defect rate; сохраняет опцию | W7b2a/W7b2b–W8 откладываются; нужен явный gate; 1b-shell не deferred |
| C. Остановиться на Stage 1a | Минимальная стоимость | Web/Gov остаются на TS; shell/острова не появляются |

## Решение

Принимается **вариант B**.

- **Stage 1a** (Rust FSCP crypto + contracts + BFF-lite) — committed после ADR-09.
- **1b-shell** (W2a2+W2b2+W2c2: Rust transport/auth/session/storage) — committed вместе с W7a/W7b1, потому что пилот требует `flora-client-http` и сборку `core`; **1b-state/domain** (W2d) — **committed by product decision 2026-11-12** (W2d — domain-only; production chat surface — W7b2a2).
- **Web-острова** (W3 + W5a-min + W5b1) и **W6b** — committed: у них есть web-потребитель и ограниченный скоуп. W5a-full (FGUI) — conditional по ADR-03/ADR-12.
- **Track A** — пилот: W7a + 2–3 маршрута W7b1; 1b-shell — предшественник. Commit W7b2a/W7b2b–W8 — только после go/no-go по goal-метрике (route list на Rust, удалённый production TS, паритет), TTFB p95, LCP p75, INP p75, TBT, wasm size/startup, dev velocity и defect rate (порог — `documents/perf/budgets.md` и `baseline × 1.10`).
- **W4/W5b2/W6** — conditional до named продукта; **W9a–W9d — committed (ADR-19); W9e** — после W9d.
- Если пилот не проходит, remediation (≤2 цикла, ADR-20 §9) и продуктовое решение; возврат к TS UI — только superseding ADR, не «partial outcome».

## Последствия

- ADR-08 в части commitment boundary Stage 2 считается изменённым этим ADR; web-острова остаются committed.
- Оценки (уточнены ADR-12): committed до go/no-go (1a + 1b-shell + W3 + W5a-min + W5b1 + W6b) — 41–64 инж.-нед.; пилот (incremental) — 16–26, с 1b-shell — 25–41; всего до конца пилота — 57–90; путь 1a + 1b-shell + Stage 2 (если пилот пройден) — 146–231; полный с 1b-state/domain — 156–247. W5a-full (FGUI) — conditional; Stage 2 120–190 включает полный W5a.
- W7b1 получает статус пилота, а не «ещё одной волны»; W7b2a/W7b2b–W8 не коммитятся до метрик.
- W9e — committed (ADR-19) после W9d; allowlist не сохраняет Mobile residual.
- Если пилот пройден, W7b2a/W7b2b–W8 коммитятся обычным порядком; ADR-11 не отменяет W7c stop/go.

## Пересмотр

Триггеры: W0a accept; W7b1 go/no-go; W7c stop/go; изменение оценки > 30%; отказ от Mobile cutover. Пересмотр — после W7b1.

## Примечание ревизии 11

[`ADR-13`](ADR-13-stage2-resequencing.md) (`proposed`) переносит W3/W5a-min/W5b1/W6b за W7b1 go/no-go и сужает web-острова до DOM-first. Этот ADR сохраняется как решение о pilot-then-commit для Track A; committed pre-go после принятия ADR-13 читается как 1a + 1b-shell + W7a/W7b1.

## Примечание ревизии 14

[`ADR-16`](ADR-16-target-v14-stage1-product.md) (`proposed`) делает Stage 1 product target-продуктом, а Stage 2 — gated R&D; goal (a) — только committed route list, chat — только при committed W2d. Pilot-then-commit сохраняется, но не является автоматическим продолжением Stage 1.

## Примечание ревизии 15

Rev 15: `W1b`/`W2a2` входят в Stage 2; pre-G1 = Stage 1 product (`W1a+W2c1+W2a1+W2b1`) + `W2a2` + `W7a` + `W7b1-ssr` = 25–39; path to G2 = 36–57. Pilot-then-commit сохраняется.

## Примечание ревизии 16

Rev 16: Stage 1 product = `W2a1+W2b1`; pre-G1 = Stage 1 + W2a2 + W7a + W7b1-ssr; FSCP-cutover `W1a+W1b+W2c1` — один атомарный срез Stage 2, W1b параллельно G1/G2; один vertical slice. Оценки — [`estimates.md`](../plan/estimates.md).

## Примечание ревизии 17

Rev 17: pilot-then-commit применяется только к **Stage 2B** (Rust web UI): G1 (`W7b1-ssr`) и G2 (`W7b1-hydrated`); Stage 2A (Rust-домен за TS UI) — committed target и G1/G2 не гейтится. `W2b2/W2c2` — Stage 2A, не после G1. Цель (a) — только Stage 2B. Детали — [`next-architecture.md`](../../next-architecture.md), [`stage2b-rust-ui.md`](../plan/stage2b-rust-ui.md).

## Примечание ревизии 19

[`ADR-18`](ADR-18-rust-web-ui-committed.md) делает Rust UI **committed**. Pilot-then-commit сохраняется как порядок расширения route groups, но **G1/G2 больше не являются commit gates**: провал ведёт к remediation (framework/design system/hydration/budgets), а не к возврату TS UI. Stop возможен только по ADR, меняющему продукт. Next.js/React UI — transitional до `W7c`/`W8`. Числа — [`estimates.md`](../plan/estimates.md).

## Примечание ревизии 20.4

**Product decision 2026-11-12:** Stage 2A — full committed; W2d/chat — committed (**W2d — domain-only; production chat surface — W7b2a2**); goal (a) — committed route list (Tier 1 + committed chat); residual отсутствует для committed route list. Формулировки «W2d deferred»/«Stage 2A proposed» выше — исторические; действующая норма — [`next-architecture.md`](../../next-architecture.md) §0.6.
