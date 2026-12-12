# ADR-29 — Full client end-state: Tier 2 non-chat, mobile auxiliary, visual parity

- **Статус:** `accepted` (product-owner directive 2026-12-12; evidence — review, не блокер)
- **Дата:** 2026-12-12
- **Владелец:** архитектор экосистемы + владелец Web + владелец Mobile + product owner
- **Связанные разделы:** [`ADR-18`](adr_18_rust_web_ui_committed.md), [`ADR-22`](adr_22_platform_ui_substrates.md), [`ADR-28`](adr_28_client_trellis.md); `implementation_plan.md` §18; `committed_routes.md`; `visual_parity.md`

## Контекст

Committed route list Stage 2B допускал Tier 2 non-chat только после G2 и по одной route group, а P6-1/W7b2a1 прямо требовал «Tier 2 route groups — только отдельным ADR». Mobile-инвентарь 47 файлов включал auxiliary (root entry, legacy redirects, `+not-found`, `upgrade-required`, `contribute`), но волны W9c1–W9c3 называли только auth/tabs, messages и feed/profile/settings. При этом пользователь поставил end-state: к концу плана web (22 page-файла), Gov (10) и mobile (47 файлов) полностью на целевых стеках, с визуальным паритетом TS-версии.

Без отдельного ADR это расширение остаётся директивой в plan-документе и не закрывает P6-1/W7c DoD.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| Оставить Tier 2 за G2/route-group ADR | Минимальный scope | End-state не достигается; 22-файловый инвентарь не закрывается; mobile auxiliary вне DoD |
| Расширить DoD директивой без ADR | Быстро | P6-1 и `committed_routes.md` требуют ADR; нормативный конфликт |
| **ADR-29: зафиксировать полный end-state и parity-гейт** | Один источник scope; P6-1/W7c/W9 закрываются проверяемо | Больше surface в одном DoD; требуется инвентарь по классам файлов и data-plane parity |

## Решение

1. **Web end-state.** Committed inventory — все page-файлы `apps/web/app` на дату cutover (22: Tier 1 + Tier 2 non-chat + chat). Tier 2 non-chat входит в `W7b2a1`/`W7c`; chat — committed exception (`W7b2a2`). Tier 3 — маршруты вне инвентаря на cutover — остаются read-only Next.js upstream за Rust shell, вне DoD.
2. **Gov end-state.** Все 10 page-файлов `apps/gov/app` — W8; живой data plane `/moderation` (franking queue/get/claim/release/resolve/audit/disclosure) портируется в shell, Next.js-зависимость для действий не остаётся. Route list — `recorded; signature waived 2026-11-26`; **amends ADR-20 addendum «Gov Tier 1 … fixed and signed»: подпись не требуется.**
3. **Mobile end-state.** File inventory 47 (`apps/mobile/app/**/*.tsx`) покрыт: все экраны — нативный UI (`W9c1`–`W9c3`); shells/redirects/entry/`+html` удалены или смаплены на родительский surface. `W9c3` включает communities, music, notifications, people, community settings; auxiliary (12) закрывается в `W9c3`/`W9d`. Все RN UI-компоненты удаляются в `W9d`; пакеты/тесты/конфиги — `W9e`.
4. **Визуальный паритет.** Gate — side-by-side с TS-сборкой на baseline commit: default/loading/empty/error, формы — validation/server error, темы light/dark/`flora`, focus/disabled/overflow/200% zoom/reduced motion/offline; web — 360×780/768/1280, mobile — SM-S931B (iOS — smoke перед W9d). 0 blockers/majors; minors — owner/date. Артефакт — `visual_parity.md`.
5. **Data-plane parity.** Для каждого маршрута фиксируется источник данных и поведение: SSR/SSE, media/upload, drafts, фикстуры vs live. «Экран отрисован» без data-plane не закрывает маршрут.
6. **Freeze и новые страницы.** Инвентарь фиксируется на cutover-freeze; после него новые страницы создаются только на Rust (web/Gov) или native (mobile); Next.js/Expo-страницы не добавляются.
7. **Геометрия.** Размещение — по [`ADR-28`](adr_28_client_trellis.md); **amends ADR-28 §Последствия/Гейты:** edge-gate — `trellis:conformance` (0 edge mismatches); `visual_parity` — screenshot-gate (blocker/major/minor). Это разные гейты.
8. **Платформенные layout-файлы.** Один surface может иметь разные деревья на платформах: `design/layout/<platform>/<surface>.json` (`web`/`gov`/`mobile`). `design/layout/committed_routes.json` — checked-in machine-readable **file inventory** (22/10/47, сверяется с `committed_routes.md`; ключ — `platform + path`, `route` необязателен и может повторяться у legacy redirects); `design/layout/surfaces.json` — coverage-инвентарь: запись inventory → surface с layout-файлом или родительский surface/`N/A` с причиной; gate `trellis:coverage`. Один общий `design/layout/<surface>.json` для web/Gov/mobile не допускается.
9. **Списки и скролл.** Контейнер объявляет `repeat` (ось, item, фиксированная высота ряда в fine-клетках, gap, fill); переменная высота ряда в trellis-surface запрещена; scroll offset — не nudge, conformance — в layout-space на rest/snap. Без этого feed/messages/notifications не описываются законом.
10. **Пиксельная арифметика.** Дальняя сторона — `(far + 1) × k`; nudge — per-edge (`left/top/right/bottom`), ledger авторитетен; `|nudge| ≤ k_min − 1` для всех шаблонов surface; conformance — frame-relative, origin кадра вычитается и не является ребром. Поля схемы `anchor`/`size`/`nudge` нормативны; формулировка ADR-28 «pin/align/span» — иллюстративная.
11. **W9c3 и auxiliary.** `W9c3` включает 27 файлов строки `W9c3` и 3 экрана auxiliary; cleanup оболочек/redirects/entry (9 файлов auxiliary) — `W9c3`–`W9d`; оценка 10–16 не пересчитана — recorded risk, rebaseline owner architect + perf/CI на entry `W9c3`. «47 файлов на нативном UI» читается как file inventory: все экраны нативны, shells/redirects/entry/`+html` удалены или смаплены; `+html` на native не исполняется.
12. **Substrate не меняется.** Web — DOM/Leptos, Gov — DOM/Leptos, mobile — Compose/SwiftUI; новых UI-субстратов и runtime layout-движка нет.

## Последствия

- **Проще:** один end-state и один список поверхностей; P6-1 больше не требует отдельного ADR на Tier 2; mobile auxiliary не выпадает из W9.
- **Дороже:** W7b2a1/W7c/W8/W9c3 получают больше surface; parity-harness и data-plane parity становятся обязательными evidence-компонентами.
- **Гейты:** `W7b2a1`, `W7b2a2`, `W8`, `W9c1`–`W9d` — visual parity по применимым состояниям; `W7c`/`W9d` — закрытая матрица и отсутствие Next.js/Expo-поверхностей; `trellis:coverage` — каждый committed route имеет layout или `N/A`; `trellis:conformance` — 0 edge mismatches; `W9e` — program closure G-4.
- **Не делаем:** не расширяем scope на Tier 3, Desktop, второй UI-субстрат; не переносим release-операции (provisioning, store review) в DoD реализации.

## Пересмотр

Триггеры: (1) инвентарь на cutover расходится с 22/10/47 без errata; (2) parity-гейт блокирует cutover более двух циклов remediation; (3) новый маршрут после freeze требует Next.js/Expo. Реакция — errata или новый ADR; молчаливое расширение/сужение запрещено.
