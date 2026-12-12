# next-architecture — оценки (единственный источник)

**Назначение:** единственный источник чисел оценок `next_architecture.md` §0/§11. Оценки — порядка величины, ±2×, для планирования, не обещание; уточняются в W0a.

**Rev 21 (product decision 2026-11-14):** Web — Leptos (ADR-18); Mobile — native Kotlin/Compose + Swift/SwiftUI + Rust core (ADR-22; ADR-19 superseded); Desktop — not developed/reserved (ADR-17 deferred). Числа Mobile — конверт; native ×2 UI требует rebaseline в W0a. Новых чисел нет.

**2026-12-12 (user decision):** Tier 2 non-chat — 11 экранов (web; `W7b2a1`/`W7c`); полный инвентарь `apps/web/app` — 22 page-файла (Tier 1 + Tier 2 + chat); Mobile auxiliary — 12 файлов инвентаря (47 всего) — `W9c3`/`W9d`; отдельной строки оценок для них нет; web — числа конверта не менялись; mobile auxiliary — recorded risk, rebaseline owner architect + perf/CI на entry `W9c3`.

**Rev 20.5 (execution errata, variant B):** `W2c1` split: `W2c1a` — Stage 2A code SoT cutover + TS fallback; `W2c1b` — Stage 2B after `W7b2a2` (30-day canary + TS crypto/FSM removal); `W7c` depends on `W2c1b`. Конверт `W2c1` 3–4 не меняется; разбивка `a`/`b` и пересчёт Stage 2A/2B — residual, rebaseline в W0a (record item 29). Новых чисел нет.

**Rev 20.6 (review closure):** W0a/W0b estimates remain TBD; Stage 2A/2B rebaseline after `W2c1` split; no new numbers. W0b blocked until W0a/W0b estimates and baseline rows 1–29 are recorded (items 29/33).

**Execution premise (ADR-20 §1).** Числа таблицы — **FTE-недели** как единицы сложности и проверки, не календарные обещания. Реализация — **ИИ-агентами**; **скорость не приоритет**; главный дефицит — независимое review, интеграция и verification. W0a фиксирует execution plan: agent waves, владельца review, verification/context budget и committed route list (Tier 1) или его cut; W0b без этой записи не стартует. Первая ценность — Stage 1 + Stage 2A (26–41), не Stage 2B/Mobile. Числа при route-list cut пере-базируются в W0a; в этом файле нет «оптимистичной» ветки без baseline.

| Волна | Инж.-нед. | Волна | Инж.-нед. |
| --- | --- | --- | --- |
| W0a | TBD (W0a) | W7a *(Stage 2B)* | 6–10 |
| W0b | TBD (W0a) | W7b1-ssr *(Stage 2B, G1)* | 5–8 |
| W1a *(Stage 2A; FSCP atomic)* | 4–6 | W7b1-hydrated *(Stage 2B, G2)* | 5–8 |
| W1b *(Stage 2A; FSM parity)* | 6–10 | W7b2a *(Stage 2B)* | 12–18 |
| **P-FCS2** *(FCS-2 only; separate)* | **TBD (FCS2-1)** | | |
| W2a1 *(Stage 1)* | 2–3 | W7b2b *(Stage 2B)* | 8–12 |
| W2a2 *(Stage 2A; транспорт)* | 3–5 | W7c *(Stage 2B)* | 10–16 |
| W2b1 *(Stage 1)* | 2–3 | W8 *(Stage 2B)* | 6–10 |
| W2b2 *(Stage 2A; auth/session)* | 3–5 | W9a | 6–10 |
| W2c1a+W2c1b *(split: 2A cutover / 2B cleanup)* | 3–4 | W9b | 8–12 |
| W2c2 *(Stage 2A; storage)* | 3–5 | W9c1 | 6–10 |
| W2d *(committed)* | 10–16 | W9c2 | 12–20 |
| W3 *(Desktop product)* | 4–6 | W9c3 | 10–16 |
| W4 | TBD (ADR-03) | W9d | 4–6 |
| W5a-min *(Desktop product)* | 3–5 | W9e | 4–6 |
| W5a-full *(Desktop product)* | 3–5 | | |
| W5b1 *(Desktop product)* | 3–4 | | |
| W5b2 | TBD (ADR-03) | | |
| W6 | TBD (ADR-03) | | |
| W6b *(Stage 2B, critical path)* | 5–8 | | |

**Суммы известных строк** (без W0a/W0b/W4/W5b2/W6):

- **Stage 1 product (rev 19)** — W2a1 2–3 (включает `W2a1s` server prerequisites: auth/epoch DTO, media-signing-contracts, routes) + W2b1 2–3 = **4–6**; UI остаётся TS/React; wasm нет; consumer-срез входит в W2a1 (при выходе за 3 недели — split и rebaseline W0a).
- **Stage 2A — Rust-домен за TS UI (full, committed 2026-11-12)** — FSCP atomic 13–20 + W2a2 3–5 + W2b2 3–5 + W2c2 3–5 = **22–35**; UI остаётся TS; `flora-client-web` — wasm-bindgen-библиотека; `flora-client-fscp-state`/`flora-client-request` — внутри W2c1a/W2c1b/W2c2/W2a2; `flora-client-http` не входит. **Rev 20.5:** 22–35 — pre-split; после выноса `W2c1b` в Stage 2B сумма уменьшается на невыделенную долю `W2c1` 3–4; rebaseline — W0a (item 29), без выдуманных чисел.
- **Stage 2B — Rust web UI (committed, ADR-18)** — W7a 6–10 + W7b1-ssr 5–8 + W7b1-hydrated 5–8 + W7b2a 12–18 + W7b2b 8–12 + W7c 10–16 + W8 6–10 + W6b 5–8 = **57–90**; W7a включает `flora-client-http`; W6b — critical path до W7b1-ssr. Запускается по ADR-18; framework spike — только выбор Leptos/Dioxus; G1/G2 — quality gates. **Rev 20.5:** 57–90 — pre-split; после добавления `W2c1b` растёт на невыделенную долю `W2c1` 3–4; rebaseline — W0a (item 29).
- **Full web (Stage 1 + Stage 2A + Stage 2B + W2d)** — 4–6 + 22–35 + 57–90 + 10–16 = **93–147**; chat committed.
- **Stage 2A + W2d** — 22–35 + 10–16 = **32–51** (chat/economy/personhood/frc mirrors; только при committed W2d).
- **Desktop (future reference, ADR-17 deferred by ADR-22)** — W3 4–6 + W5a-min 3–5 + W5b1 3–4 = **10–15** (historical envelope); W5a-full 3–5; W6/W4/W5b2 — TBD. **Не входит в target rev 21; Desktop not developed.**
- **Full web + Desktop** — 93–147 + 10–15 = **103–162** (historical combination; not a target).
- **Mobile — native UI + Rust core (committed, ADR-22)** — W9a 6–10 + W9b 8–12 + W9c1 6–10 + W9c2 12–20 + W9c3 10–16 + W9d 4–6 + W9e 4–6 = **50–80** (конверт); **W9c3 включает 27 файлов строки W9c3 + 3 экрана auxiliary; cleanup оболочек/redirects/entry (9 файлов auxiliary) — W9c3–W9d; оценка 10–16 не пересчитана — recorded risk, rebaseline owner architect + perf/CI на entry W9c3**; native ×2 UI — rebaseline после spike; `W9c2` требует committed W2d.
- **Full web + Mobile** — 93–147 + 50–80 = **143–227**.
- **Client trellis (ADR-28, 2026-12-12; новая оценка, ±2×)** — G-1 4–6 + G-2 10–16 + G-3 8–12 + G-4 4–6 = **26–40**; часть работ входит в `W7b2a1`/`W7b2a2`/`W8`/`W9c1`–`W9d`; rebaseline вместе с Mobile native ×2.
- **Rebaseline visual parity + trellis + Tier 2 (2026-12-12).** 143–227 — конверт **без** trellis 26–40 и без parity-harness; это записанный риск, а не скрытая оценка. Owner — architect + perf/CI; дата — entry `W7b2a1` (web/Gov) / `W9c3` (mobile); до неё числа не выдаются за точные. Parity harness (Playwright/device screenshots, reference-сборки) оценивается вместе с волной, отдельная строка не выдумывается.
- **Full web + Desktop + Mobile** — 103–162 + 50–80 = **153–242** (historical combination; Desktop not a target).
- **Stage 2A + Desktop** — 22–35 + 10–15 = **32–50** (historical; Desktop not a target).
- **Target rev 21 (committed; rev 21 — product decision 2026-11-14)** — Stage 1 4–6 + Stage 2A 22–35 + Stage 2B 57–90 + Mobile 50–80 (конверт; rebaseline native ×2) + W2d 10–16 = **143–227 конверт**; **+ client trellis 26–40 + visual parity harness (отдельно не оценён)**; Desktop — not developed. **Rev 20.5:** итог сохраняется как конверт; Stage 2A/2B суммы — pre-split до rebaseline W0a. **Rev 21:** Mobile native ×2 — rebaseline W0a; числа не выдаются за точные.

**P-FCS2:** FCS-2 only — отдельный этап ([`implementation_plan.md`](implementation_plan.md) §10A); оценка `TBD` до реализации/аудита (спека — [`fscp_v2.md`](../security/fscp_v2.md)). В суммы target rev 21 не входит; числа не выдумываются. `FCS-1` retired by [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md). Revision 10 adds D40–D48 scope (backup passphrase, normal v2 epoch rotation, bundle revision/update, backup merge/limits); estimate remains `TBD` — numbers not invented.

`1b-shell` читается как Stage 2A (`W2a2+W2b2+W2c2`), не как отдельная волна. `1b-state/domain` (W2d) — committed 2026-11-12. W5a = W5a-min + W5a-full; Desktop — not developed (ADR-22). Stage 2B — committed продолжение Stage 2A (ADR-18); Mobile — native UI + Rust core (ADR-22); W2d — committed 2026-11-12. **W2a1s — внутри W2a1 2–3; отдельная строка не выделяется; W0a rebaseline, если server prerequisites выходят за конверт.**

`±2×` остаётся. Расхождение с accepted ADR-00/08 и proposed ADR-09/13/16 — errata ADR-16 rev 20 в W0a.

**Исторические примечания.** Ревизии 13–16 меняли группировку и оценки; актуальные числа — только этот файл. Ревизия 14: Stage 1 product 20–31 (с W7a 26–41); Stage 2 — gated R&D. Ревизия 15: Stage 1 11–16; pre-G1 25–39; path to G2 36–57; post-G2 Track A 47–74. Ревизия 16: Stage 1 4–6; FSCP atomic 13–20; pre-G1 18–29; path to G2 29–47; post-G2 Track A 41–64. **Ревизия 18:** Stage 2A 22–35; Stage 2B 57–90; full web 83–131 (без W2d); committed target 26–41 (без Desktop/Stage 2B). Числа получены из существующих строк, не новые оценки; `flora-client-request`/`flora-client-fscp-state` не добавляют строк. **Ревизия 19:** Stage 2B — committed (ADR-18); committed target — 83–131 без W2d; числа не изменились, `W6b` переставлен на critical path до `W7b1-ssr`. **Ревизия 20.4 (product decision 2026-11-12):** W2d/chat committed; Stage 2A full; target 143–227 (без Desktop); full web 93–147; full web + Mobile 143–227; media signing per-owner; callback hop; Leptos preference; Tauri 2 primary/custom fallback; legacy migration; baseline/Tier 1. **Ревизия 20.5 (execution errata, variant B):** `W2c1a` — Stage 2A, `W2c1b` — Stage 2B after `W7b2a2`; `W7c` depends on `W2c1b`; product scope unchanged; Stage 2A/2B split pending W0a rebaseline. **Ревизия 20:** Mobile — committed (ADR-19); committed target — 133–211 без W2d; числа Mobile 50–80 не изменились, re-baseline после ADR-19 spike; `flora-client-host` входит в W9a без новой строки. **Ревизия 21 (2026-11-14):** Web — Leptos (ADR-18); Mobile — native Kotlin/Compose + Swift/SwiftUI + Rust core (ADR-22; ADR-19 superseded); Desktop — not developed/reserved (ADR-17 deferred); Mobile 50–80 — конверт; native ×2 — rebaseline W0a.
