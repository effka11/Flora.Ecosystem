# ADR-02 — Mobile UI: native shells + Rust core

- Статус: `superseded by ADR-19 → ADR-22` (UI substrate; FFI event/command model retained)
- Дата: 2026-11-10
- Владелец: владелец Mobile
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §7.3, §8.1, §12.2; [`ADR-09`](adr_09_stage1_scope.md)

## Контекст

`apps/mobile` — 92 928 строк TS/TSX (77 899 без тестов, 694 JS; срез 2026-11-10). Expo/RN выводится последним. Mobile требует a11y, IME, платформенных жестов, камеры, пушей, аудио, файлов и обновления APK. `fscp-mobile-ffi` уже существует как JNI-мост для расшифровки notification preview; session/chat-события должен отдавать `flora-client-ffi`.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Native ×2 (Kotlin + Swift) | Максимальный контроль a11y/IME/платформы | Двойная стоимость экранов |
| B. KMP / Compose Multiplatform | Один UI-код на Android/iOS, TS не нужен | Зрелость iOS a11y/IME и нативных модулей |
| C. Rust UI (FGCE/FGT) | Один язык | a11y/IME/жесты/камера — заново; FGT ещё не committed |

## Решение

Принимается **вариант A**.

- UI — нативные экраны Kotlin/Swift; Rust — домен, транспорт, FSCP, состояние, FFI.
- `flora-client-ffi` — единственный session/chat C ABI + event/observer + command ABI; `fscp-mobile-ffi` — preview-only, без session/ratchet-ключей.
- FGCE/`fgui`/`fgm`/`fgfx`/canvas `a11y` не входят в Mobile target; custom canvas — отдельный ADR с named продуктом (ADR-15).
- События, а не polling: `ffi_subscribe`/`ffi_unsubscribe` + `ffi_poll_events` (pull-fallback); callback на выделенном Rust-потоке, нативный шелл маршалит в UI-поток.
- W9a–W9d требуют Stage 1b; без 1b Mobile остаётся conditional.
- W9e (удаление TS) — только после W9d; иначе allowlist сохраняет `apps/mobile`.

## Последствия

- Двойная стоимость экранов; зато a11y/IME/камера/пуши — нативные.
- Kotlin/Swift-ядро `apps/mobile/modules/*` сохраняется; Expo-обёртки заменяются нативными интерфейсами.
- Двух session-ABI на устройстве нет; preview-only мост не расширяется.
- `@flora/client-core` и `@flora/design` остаются в Mobile до W9d.

## Пересмотр

Триггеры: W9c1; продуктовый commitment Mobile; изменение оценки > 30%; появление зрелого KMP-стека с iOS a11y/IME. Пересмотр — до W9c1.

## Примечание ADR-19 / ADR-22

[`ADR-19`](adr_19_rust_mobile_ui.md) отменяет native-UI часть этого ADR: Mobile UI — **Rust** (Leptos/Dioxus в system WebView), Kotlin/Swift — только тонкий host-glue. [`ADR-22`](adr_22_platform_ui_substrates.md) затем superseded ADR-19 и возвращает **native Mobile UI** (Kotlin/Compose + Swift/SwiftUI) + Rust core. FFI event/command ABI из §Решение сохраняется как native core/background ABI; `fscp-mobile-ffi` остаётся preview-only. W9a–W9e — committed; M1/M2 — quality gates.
