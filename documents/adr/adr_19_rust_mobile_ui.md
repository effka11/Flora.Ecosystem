# ADR-19 — Rust Mobile UI committed: Rust UI в system WebView + native Rust core

- Статус: `superseded by ADR-22` (Mobile UI substrate; FFI model retained)
- Дата: 2026-11-11
- Владелец: архитектор экосистемы совместно с владельцем Mobile
- Amends (частично): [`ADR-00`](adr_00_program_premise.md) (Mobile commitment), [`ADR-02`](adr_02_mobile_ui.md) (UI substrate), [`ADR-08`](adr_08_stage2_scope.md) (Mobile-conditional boundary), [`ADR-18`](adr_18_rust_web_ui_committed.md) (Mobile boundary), [`ADR-16`](adr_16_target_v14_stage1_product.md) (target rev 20)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0, §2, §3, §5, §7.3, §8.1, §10; [`transition.md`](../plan/transition.md) §11–§13; [`budgets.md`](../perf/budgets.md); [`estimates.md`](../plan/estimates.md)

## Контекст

Продуктовое требование: **UI на Mobile тоже пишется на Rust**. Hand-written Kotlin/Swift UI-экраны не допускаются; Kotlin/Swift остаются только тонким host-слоем для платформенных API, жизненного цикла, разрешений, сторов и фоновых задач.

Mobile обязан сохранить: a11y, IME, text editing, жесты, камеру, пуши, аудио, файлы, secure storage, фоновые задачи, обновление APK/IPA и store review. Текущий target ([`ADR-02`](adr_02_mobile_ui.md), [`ADR-18`](adr_18_rust_web_ui_committed.md)) выбирал native Kotlin/Swift UI + Rust core; это требование его отменяет.

Ограничения:

- Браузерный WebView даёт IME, a11y, text editing, zoom и find-in-page; Rust UI в WebView может их переиспользовать.
- Native Rust core (`flora-client-ffi`) остаётся единственным владельцем auth/session/fscp/state/secure storage; UI не получает токены и ключи.
- WebView-hosted UI требует типизированного bridge к native core; это новый шов, а не «просто wasm».
- WebView имеет цену: startup, memory, INP, app size и native feel. Это quality gates, не сноска.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Native ×2 (Kotlin + Swift UI) | Максимальный контроль a11y/IME/платформы | Нарушает требование «UI на Rust»; двойная стоимость экранов |
| B. Rust UI с native-рендером (Slint/Dioxus Native/egui/FGCE) | Один язык без WebView; прямой доступ к core | a11y/IME/text editing/жесты/design system — заново; новый UI-стек; высокий риск для чата и форм |
| C. Rust UI в system WebView + thin native host | UI-код на Rust; browser-grade a11y/IME; переиспользование `flora-ui`/`flora-tokens`; native core и secure storage сохраняются | WebView startup/memory/INP; bridge к core; native feel; app size |
| D. Rust view-model + native widgets | Логика UI на Rust, рендеринг нативный | Виджеты всё равно Kotlin/Swift; требование «UI на Rust» не выполнено |

Принимается **вариант C**.

## Решение

1. **Mobile UI — Rust.** UI пишется на Rust (Leptos primary; Dioxus — только hard fail + explicit user decision, та же семья, что web) и компилируется в wasm; рендеринг — system WebView (WKWebView / Android WebView). Hand-written Kotlin/Swift UI-экранов нет.
2. **Native shell — glue.** `apps/mobile/host` — тонкий Kotlin/Swift + Rust host (Tauri Mobile primary; custom host fallback). Shell владеет жизненным циклом, разрешениями, камерой, пушами, аудио, файлами, secure storage, фоновыми задачами и упаковкой. UI-экранов в shell нет.
3. **Native core — единственный владелец секретов.** Native Rust core (`flora-client` + `flora-client-native`/`flora-client-fscp-state`) остаётся единственным владельцем auth/session/fscp/state/secure storage; `flora-client-ffi` — C ABI для Kotlin/Swift host-glue и background/preview. UI wasm не получает токены, ключи и raw state.
4. **Host bridge.** UI wasm общается с native core через типизированный command/event bridge (`flora-client-host`): versioned envelope, bounded queue, backpressure, `request_id`, completion/reject events, отмена; payload — DTO, не секреты. Bridge — единственный путь UI → core; прямой HTTP с токенами из WebView запрещён. `flora-client-ffi` остаётся ABI для Kotlin/Swift/background, не для UI-секретов.
5. **Артефакты.** `apps/mobile/view` — Rust UI; `apps/mobile/wasm-entry` — один `cdylib` (UI + `flora-client-host`); `apps/mobile/host` — Kotlin/Swift + Rust host; `flora-client-host` — wasm-bindgen-адаптер bridge, без FSCP и без state-ключей.
6. **UI-переиспользование.** `flora-ui` + `flora-tokens` + Rust view-layer общие с web; mobile-специфичные layout/жесты/навигация — в `apps/mobile/view`. CSS/DOM — WebView; canvas — не вводится.
7. **a11y/IME.** WebView даёт браузерный a11y/IME; parity-matrix (screen × behavior) обязательна на реальных устройствах: screen reader, клавиатура/IME, selection, focus, RTL, zoom. Провал — remediation (layout/компонент/host), не возврат к native UI.
8. **W9 — committed.** `W9a` core/FFI + host bridge + shell skeleton → `W9b` native modules как host plugins → `W9c1` auth/tabs → `W9c2` messages → `W9c3` feed/profile/settings → `W9d` cutover и вывод Expo/RN → `W9e` удаление TS-остатка.
9. **Quality gates M1/M2.** **M1:** shell + 2–3 Rust-экрана на устройстве, a11y/IME/selection/focus, cold start, crash-free. **M2:** полный committed route list, chat при committed W2d, INP/startup/memory/wasm size, store review. Провал — remediation (framework/host/bridge/layout), не возврат к native UI; stop — только по superseding ADR.
10. **Оценка.** Mobile — 50–80 инж.-нед. (W9a–W9e) как порядок величины; re-baseline после ADR-19 spike. Full web + Mobile — 133–211 без W2d; с chat/W2d — 143–227. Числа — только [`estimates.md`](../plan/estimates.md).
11. **Chat.** `W9c2` messages требует committed W2d (`flora-client-chat`); без W2d chat исключается из committed route list Mobile, как и на web.

## Последствия

- Mobile UI-код — Rust; Kotlin/Swift — только host-glue, аналогично JS-клею на web.
- `flora-client-ffi` сохраняется как native core и background/preview ABI; `fscp-mobile-ffi` остаётся preview-only.
- Появляется `flora-client-host` и bridge-контракт; это новый слой в Flora.Client, без FSCP и без секретов.
- `apps/mobile` больше не содержит hand-written TS/React UI после `W9d`; `W9e` удаляет TS-остаток.
- WebView-цена фиксируется бюджетами `mobile-ref`; молчаливое повышение запрещено.
- Mobile становится committed-веткой target; общая оценка программы растёт; это осознанная цена требования «целиком Rust».

## Риски и митигация

1. **WebView performance (startup/INP/memory).** M1/M2, `mobile-ref`, budgets; lazy-модули только отдельным ADR.
2. **Native feel/жесты.** Mobile-specific layout и host-жесты; parity-matrix; отказ от canvas.
3. **Bridge complexity.** Один versioned ABI, generated DTO, backpressure, no secrets; тесты cancel/overflow/reconnect.
4. **a11y/IME regressions.** WebView baseline + device lab; screen reader/IME human checks; M1 gate.
5. **Secure storage.** Ключи и токены только в native core; WebView storage — только non-secret cache.
6. **Store review.** Нативный shell и WebView-контент соответствуют policy; M2 gate.
7. **Два Rust runtime (UI wasm + native core).** Чёткая граница: UI — view/controller, core — domain/secrets; bridge — единственный шов.

## Примечание rev 20.1 (review closure)

`flora-client-host` — entry contract Mobile (wasm-bindgen facade над Tauri command/event), не web-entry; правило «production web-entry экспортирует только entry facade» на него не распространяется. `flora-client-ffi` остаётся background/native ABI, не UI-путём. Logout/account switch: shell отправляет `bridge:lock/logout`; messaging origin очищает/блокирует keys и state. Детали — [`next_architecture.md`](../../next_architecture.md) §0.5, [`ADR-20`](adr_20_pre_execution_closure.md) addendum.

## Пересмотр

Триггеры: ADR-19 spike; M1/M2; изменение оценки > 30%; WebView не проходит startup/INP; store policy; появление зрелого Rust-native UI с a11y/IME. Пересмотр — W9a и после M1.

## Rev 20.4 errata (product decision 2026-11-12)

- **W9c2 (messages) — committed:** chat — Rust UI в W9c2; `flora-client-chat` feature `chat` включён; TS/Expo residual отсутствует; W9e — zero-TS для всех committed routes.
- **Host:** Tauri 2 Mobile primary; custom host — fallback adapter к тому же bridge contract; shared host-side dispatch; loser removed; dual host в production запрещён.
- **W9a prerequisite:** `flora-client` core + native adapters; Stage 2A full committed.
- Детали — [`next_architecture.md`](../../next_architecture.md) §0.6, §7.3.
