# ADR-09 — Stage 1/2A scope: Rust FSCP + contracts first, Rust client SDK gated

- Статус: `proposed`
- Дата: 2026-11-10
- Владелец: архитектор экосистемы совместно с владельцами Web и Mobile
- Supersedes (частично): [`ADR-00`](ADR-00-program-premise.md) (Stage 1 scope), [`ADR-08`](ADR-08-stage2-scope.md) (оценки)
- Связанные разделы: [`next-architecture.md`](../../next-architecture.md) §0, §7.2, §8, §11; [`ADR-00`](ADR-00-program-premise.md), [`ADR-05`](ADR-05-fscp-sot.md), [`ADR-08`](ADR-08-stage2-scope.md)

## Контекст

ADR-00 принял Stage 1 как W0a–W2d: Rust-домен и клиент при текущем TS-UI, с `flora-client-web` как production-потребителем. Независимое ревью ревизии 6 показало три проблемы:

1. **Скоуп Stage 1 шире названных болей.** ADR-00 перечисляет дубль FSCP (`apps/Web/lib/fscp`), дрейф контрактов и токены в `localStorage`. Их закрывают Rust-крипто/FSM FSCP, сгенерированные контракты и BFF-lite; физическое удаление дубля — W7c, потому что это UI-потребитель. Переписывание транспорта, auth, session, storage и доменных зеркал (`flora-client` + 6 крейтов + 3 адаптера хранилища) не даёт пользовательской выгоды, пока UI остаётся TS.
2. **Открытый A/D-гейт противоречил accepted ADR.** W0a содержит решение «wasm-мост vs TS-консолидация», а ADR-00 и DoD W2a ревизии 6 уже требуют wasm-мост как безусловный. Один документ должен уступить.
3. **Оценка W1 была нереалистичной.** 11 модулей FSCP + new assurance для `unlockFlow`, `recoveryPhrase`, `keys`, `kdf` + fuzz + differential + независимый review в 8–12 недель не сходились с объёмом (14 222 строк TS, 25 тестовых файлов).

## Варианты

Историческая развилка rev 17; rev 19 ([`ADR-18`](ADR-18-rust-web-ui-committed.md)) переводит Stage 2B в committed; rev 20.4 (product decision 2026-11-12) — Stage 2A full и W2d/chat committed.

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить Stage 1 = W0a–W2d (ADR-00) | Один переход, клиентский SDK на Rust сразу | 31–48 инж.-нед. до первой выгоды; миграция клиентского состояния без Rust-UI; A/D-двусмысленность |
| B. Stage 1 = contracts+BFF; Stage 2A = Rust FSCP + transport/auth/storage behind TS/React UI (**full committed 2026-11-12**); Stage 2B = Rust web UI (committed); W2d — committed | 26–41 инж.-нед. до Rust SoT крипто/FSM, контрактов, транспорта и BFF; UI остаётся TS; Rust-UI — committed | Два трека внутри Stage 2A; TS-транспорт живёт до Stage 2A; Stage 2B финансируется как committed |
| C. Только TS-консолидация (вариант D ревизии 6) | Минимальная стоимость | Не выполняет ADR-05 (крипто SoT Rust), оставляет дубль FSCP |

## Решение

Принимается **вариант B**; rev 19 ([`ADR-18`](ADR-18-rust-web-ui-committed.md)) переводит Stage 2B из conditional в committed; rev 20.4 — Stage 2A в full committed, W2d/chat в committed.

**Stage 1 (committed после ADR-16 rev 20, W0a):** W0a, W0b, W2a1s, W2a1, W2b1. `W2a1s` — Social-owned server prerequisite: auth/epoch DTO, `media-signing-contracts`, internal/native routes; оценка входит в `W2a1` ([`estimates.md`](../plan/estimates.md)). Схема/кодогенерация контрактов (`flora-contracts-schema` → `artifacts/contracts/*.schema.json` → `flora-client-api-contracts` + `flora-client-request` + `flora-client-state`) и BFF-lite в текущем Next.js-прокси: `__Host-` cookie, CSRF, очистка legacy-токенов, refresh rotation + network-retry grace. UI остаётся TS/React; FSCP остаётся TS и заморожен (только security-фиксы). Wasm нет.

**Stage 2A (full committed, product decision 2026-11-12):** `W1a` — Rust `fscp-crypto` + примитивы `fscp-core`; `W1b` — `fscp-client` FSM parity (TS SoT до cutover); `W2c1a` — атомарный cutover крипто + FSM, Rust-генераторы векторов; `W2c1b` — Stage 2B after `W7b2a2` (canary + TS removal); `W2a2` — транспорт; `W2b2` — auth/session; `W2c2` — storage/`ClientStateEnvelope` + key meta auth. Всё потребляется **текущим TS/React UI** через `flora-client-web` (`core`/`fscp` профили); `flora-client-http` — Stage 2B (Rust shell/BFF/SSR), в Stage 2A не входит. 1b-shell не привязан к W7a/W7b1; Rust shell и Rust UI — Stage 2B. W2d — domain-only (no production chat surface); production FSCP surface — `W7b2a2` on messaging origin through `fscp`-профиль; W2c1b закрывается в Stage 2B после canary с production chat surface `W7b2a2`.

**Stage 2B (committed, ADR-18):** Rust web UI (`W6b` — critical path → `W7a`–`W8`, `wasm-entry`, Rust DOM/SSR/hydration); Leptos primary, Dioxus fallback; G1/G2 — quality gates с remediation, не commit-гейты. Goal (a) — committed для committed route list; Stage 2A сохраняет transitional TS-presentation до per-route cutover.

**1b-state/domain (committed):** W2d — доменные зеркала (`messaging`/chat, `economy`, `personhood`, `frc-i`). W2d committed by product decision 2026-11-12; chat-профиль `flora-client-web` и `flora-client-chat` входят в committed scope; Web `/messages` — Rust UI W7b2a, Mobile chat — Rust UI W9c2.

**A/D-гейт удаляется.** Stage 2A — это Rust-часть варианта D; Stage 2B — его UI-часть для одного языка; 1b-state/domain — остаток, гейтится потребителем. Повторное сравнение A/D в W0a не проводится.

**Оценки.** Единственный источник — [`documents/plan/estimates.md`](../plan/estimates.md); в ADR числа не дублируются. Rev 20.4: Stage 1 **4–6**; Stage 2A **22–35** (full); Stage 2B **57–90** (committed); Mobile **50–80** (committed); W2d **10–16** (committed); Desktop **10–15**. Оценки ADR-00/08/12 — исторические; гейт — только `estimates.md`.

## Последствия

- ADR-00 в части Stage 1 считается изменённым этим ADR; ADR-08 — в части оценок.
- Stage 1/2A/2B заменяют 1a/1b-shell/1b-state: Stage 1 — contracts+BFF; Stage 2A — FSCP+transport/auth/storage за переходным TS UI (full committed); Stage 2B — Rust web UI committed (ADR-18); W2d/chat — committed. В ADR-05 `W1` читается как W1a+W1b, `W2c` — как W2c1a (крипто/FSM, Stage 2A) + W2c1b (Stage 2B cleanup) + W2c2 (storage).
- `flora-client` core зависит только от `flora-client-api-contracts`; FSCP — у `flora-client-chat`, `fscp`-сборки web и FFI. `flora-client-http` — transport-only; имя `flora-client-server` в ADR-06 читается как `flora-client-http`.
- Mobile W9 требует Stage 2A; Mobile committed (ADR-19), W9c2 chat committed.
- Клиентское состояние мигрирует в Stage 2A W2c2; `ClientStateEnvelope`/Web Locks используются Stage 2A и Stage 2B.
- Если Stage 2A не закрывает боли (метрики W2c1a), это — remediation в Stage 2B, а не отмена Rust UI; Stage 2B остаётся committed.
- Физический дубль `apps/Web/lib/fscp` удаляется после Stage 2A; до этого он — TS-UI-потребитель Rust-крипто, а не второй SoT.

## Пересмотр

Триггеры: старт Stage 2B/W9; измеренная выгода Stage 2A/2B > затрат; security-инцидент, требующий Rust-транспорта; изменение оценки > 30%. Пересмотр — после W2c1a и после W0a-spike.

## Примечание ревизии 14

[`ADR-16`](ADR-16-target-v14-stage1-product.md) (`proposed`) фиксирует Stage 1 product = 1a + W2a2 и сужает цель (a): она применяется только к committed route list Stage 2; chat входит только при committed W2d. W2d остаётся deferred. **(Историческое примечание ревизии 14; product decision 2026-11-12: W2d committed — см. ревизию 20.4.)**

## Примечание ревизии 15

Rev 15 сокращает Stage 1 product до `W1a+W2c1+W2a1+W2b1` (11–16 инж.-нед.); `W1b` FSM parity и `W2a2` транспорт — Stage 2 (W2a2 pre-G1, W1b перед W7b2a); `flora-client-http` создаётся в W7a. Оценки этого ADR (17–26 и далее) читаются как исторические; источник — [`estimates.md`](../plan/estimates.md).

## Примечание ревизии 17

Rev 17: Stage 1 = `W2a1+W2b1`; **Stage 2A** = `W1a+W1b+W2c1+W2a2+W2b2+W2c2` за текущим TS/React UI — committed target; **Stage 2B** = Rust web UI — committed (ADR-18, rev 19); W2d — committed (rev 20.4). `flora-client-web` — wasm-bindgen-библиотека; `wasm-entry` — только Stage 2B. Оценки — [`estimates.md`](../plan/estimates.md); в ADR не дублируются. Детали — [`next-architecture.md`](../../next-architecture.md), [`stage2b-rust-ui.md`](../plan/stage2b-rust-ui.md).

## Примечание ревизии 19

[`ADR-18`](ADR-18-rust-web-ui-committed.md) переводит **Stage 2B в committed**: Web/Gov UI — Rust (Leptos primary, Dioxus fallback); TS/React UI — transitional до `W7c`/`W8`; G1/G2 — quality gates. Оценки не изменились — [`estimates.md`](../plan/estimates.md).

## Примечание ревизии 20

[`ADR-19`](ADR-19-rust-mobile-ui.md) переводит **Mobile UI в Rust**: Rust UI в system WebView + native Rust core; Kotlin/Swift — thin host glue; W9a–W9e committed; M1/M2 — quality gates. ADR-02 в части UI substrate — superseded; FFI event/command model сохранён. Оценки не изменились — [`estimates.md`](../plan/estimates.md).

## Примечание ревизии 20.4

**Product decision 2026-11-12:** Stage 2A — **full committed** (`W1a+W1b+W2c1a` + `W2a2+W2b2+W2c2`; `W2c1b` — Stage 2B after `W7b2a2`), W2d/chat — **committed**, Stage 2B — committed (ADR-18), Mobile — committed (ADR-19). Формулировки «W2d deferred», «Stage 2A retention review», «Stage 2A proposed-scope» в тексте выше — исторические; действующая норма — [`next-architecture.md`](../../next-architecture.md) §0.6. Оценки — [`estimates.md`](../plan/estimates.md).
