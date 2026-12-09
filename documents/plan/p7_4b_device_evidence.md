# P7-4b / M2 — device evidence (Android, 2026-12-09)

Статус: **частичный прогон, FCS-2 device-часть заблокирована продуктовым gap.** На устройстве
собран structural/a11y/IME evidence, найден и исправлен дефект доступности нижних табов, проверены
вход, лента, список чатов и модалка восстановления ключей на локальном стеке. Отправка FCS-2
отклоняется сервером: mobile UI шлёт legacy-wire, а `createV2TextSendMessage` ещё не подключён к
экрану (residual Wave 93). Подписи M2 сняты решением 2026-11-22/26; evidence-часть здесь не
объявляется закрытой.

## 1. Устройство и сборка

| Параметр | Значение |
| --- | --- |
| Устройство | Samsung SM-S931B, Android 17 |
| Экран | 1080 × 2340, density 480, user 0 |
| Приложение | `social.flora.mobile` 0.15.0-alpha (versionCode 900013) |
| Сборка | debug dev client, установлена 2026-12-06 18:19:22 |
| Dev server | `expo start --dev-client --port 8081`, `adb reverse tcp:8081` и `tcp:5290` |
| API | `127.0.0.1:5290`, `flora-api --features fcs2` (machine-local `local/run_api_fcs2.ps1`), PostgreSQL `:55432` |
| HEAD на начало прогона | `c9fbb650` (`97`) + незакоммиченный фикс табов из §3 |

## 2. Результаты

| Проверка | Результат | Evidence |
| --- | --- | --- |
| Запуск приложения | **pass (dev)** | `am start -W`: `TotalTime 739 ms`, `WaitTime 741 ms` до DevLauncher; JS bootstrap в Metro-логе `[bootstrap] 4709 ms`. Повторный запуск после рестарта API/Metro поднялся на ленту без ошибок. Это dev-сборка, не release-бюджет. |
| Crash-free | **pass** | В `adb logcat` за прогон нет `FATAL EXCEPTION`, `ANR in social.flora.mobile`, `Process: social.flora.mobile` (проверено и после отправки/восстановления). |
| IME / фокус | **pass** | Поле пароля получило фокус, `dumpsys input_method` — `mInputShown=true`, served view `ReactEditText`; ввод `test123` дал 7 masked-символов; Back скрыл клавиатуру. |
| A11y нижних табов | **fail до фикса, pass после** | До: пять `android.view.View` `clickable=true` с пустыми `text`/`content-desc` в полосе `[0,2049][1080,2196]`. После: `content-desc` = `Лента`, `Музыка`, `Сообщения`, `Уведомления`, `Профиль`. |
| TalkBack | **partial** | Google TalkBack включался и биндился (`Bound services: TalkBack`), tutorial пройден и закрыт, уведомления разрешены через `pm grant`; обход треда свайпами (4 позиции фокуса, скриншоты `tb_focus_1..4.png`), все кликабельные узлы треда имеют имя (`content-desc` или `text`). Записать фактическую озвучку (TTS) без внешнего слушателя не удалось; после прогона сервис выключен (`enabled_accessibility_services=null`, `accessibility_enabled=0`, `touch_exploration_enabled=0`). |
| Лента | **pass (empty state)** | После входа на локальном API экран показывает «Лента пуста»; ошибок загрузки нет. |
| Ключи сообщений | **observed, restore не выполнен** | Модалка «Восстановление ключей сообщений» появляется в треде; попытка восстановления на default-профиле API вернула `transient_error`, причина — `GET /api/messaging/e2e/key-backup` 500 (`relation "flora_core.user_e2e_key_backups" does not exist`). После рестарта API с `--features fcs2` и перезапуска приложения тред открывается с активным композером без баннера. Серверных v2-бэкапов у пользователя нет: `user_e2e_key_backups_v2` 0, `user_device_keys_v2` 0, `user_e2e_key_epochs_v2` 0; локально остаётся legacy-материал (`user_e2e_keys` 1). |
| Список чатов | **pass (empty state)** | «Пока нет переписок. Найдите человека во вкладке «Люди».»; переписка создаётся из профиля, но без сообщений в списке не появляется. |
| E2E FCS-2 (send) | **fail (product gap)** | Отправка текста Alice: alert «Отправка» / «The FCS-2 send path accepts only fscp2: wire.», `POST /api/messaging/conversations/<uuid>/messages` → 400 `messaging.e2e.wire.unsupported_suite`. Черновик восстановлен, оптимистичной строки в БД нет (`user_messages` для пользователя 0). Причина — mobile UI шлёт legacy-wire (§6). |
| E2E FCS-2 (receive) | **blocked** | Приёмный путь v2 в UI не подключён (тот же residual); собеседник с v2-клиентом недоступен. |
| Native media sign | **blocked** | Медиа идёт тем же legacy send-путём (`uploadPreparedMessageImage` + `buildBlocksMessageWire`), поэтому блокируется тем же 400. Отдельная попытка не выполнялась. |
| Parity matrix | **pass (structural)** | Сняты экраны: лента, уведомления, список чатов, тред, люди, чужой профиль, настройки (аккаунт/безопасность). Найден nav-нюанс: вкладка «Профиль» восстанавливает последний открытый чужой профиль (Alice), а не свой. |
| Memory | **informational** | `dumpsys meminfo`: TOTAL PSS 826 951 KB, затем 820 026 KB. Debug dev build с Metro/DevTools/ffmpeg-kit; с бюджетом ≤200 MB release не сравнивается. |
| APK size | **informational** | debug APK 208 MB (2026-12-06), release APK 140 MB (2025-11-08); AAB ≤40 MB не измерялся. |

## 3. Найденный и исправленный дефект

`apps/mobile/app/(tabs)/_layout.tsx`: при `tabBarShowLabel: false` пяти видимым вкладкам не был
задан `tabBarAccessibilityLabel`, поэтому нижняя навигация попадала в дерево доступности как пять
безымянных кнопок.

Исправление: добавлен `tabBarAccessibilityLabel` для `feed`, `music`, `messages`,
`notifications/index` и `profile` («Лента», «Музыка», «Сообщения», «Уведомления», «Профиль»).
После hot reload `uiautomator dump` показывает эти `content-desc` на пяти кликабельных узлах.

Проверки после изменения: `npm run typecheck --workspace=@flora/mobile` — pass; `npm run lint
--workspace=@flora/mobile` — 0 errors (30 предсуществующих warning); `npm test
--workspace=@flora/mobile` — 1463/1463 (128 файлов); `check_path_names` и `doc_lint` — pass.
Изменение не закоммичено на момент записи.

## 4. Что нужно, чтобы закрыть P7-4b / M2

1. **Подключить FCS-2 в mobile UI** (5b-mobile): вызвать `createV2TextSendMessage` в
   `onSend`, `createV2Receive` на приёме; сейчас UI шлёт legacy-wire и сервер с `--features fcs2`
   отвечает 400 (§6). Но одной проводки недостаточно: по ADR-27 (вариант C) v2-эпоху создаёт
   только web, mobile остаётся `pending`, а публикация active bundle на mobile — post-G2/отдельный
   ADR. Нужно решение по ADR-27 (web bootstrap + approve с активного устройства) до device-теста
   send/receive.
2. Повторить на устройстве после проводки: DM send/receive, media sign, safety number.
3. Пройти TalkBack announcement-прогон (человек) по экранам: лента, чаты, модалка восстановления,
   нижние табы; зафиксировать порядок и качество озвучки. Структурная часть (bind, обход,
   именованные узлы) уже снята.
4. Снять release-метрики (cold start, INP, memory, AAB) на release-сборке; текущие числа — dev.

## 5. Артефакты

- `artifacts/device/wave98_screen.png` — экран ленты до фикса.
- `artifacts/device/ui_feed.xml` — дерево доступности ленты до фикса (пять безымянных табов).
- `artifacts/device/ui_messages2.xml` — модалка восстановления ключей.
- `artifacts/device/ui_ime.xml` — поле пароля с открытой клавиатурой.
- `artifacts/device/ui_tabs_a11y3.xml` — дерево после фикса (имена табов).
- `artifacts/device/recovery.xml`, `after_recovery.xml` — модалка и ошибка `transient_error`.
- `artifacts/device/sent3.xml` — alert «The FCS-2 send path accepts only fscp2: wire.»
- `artifacts/device/tb9.xml`, `tb_focus_1..4.png` — TalkBack-обход треда.
- `artifacts/device/{notif2,me2,settings,sec2}.xml` — экраны parity matrix.

## 6. FCS-2 device send — блокер (2026-12-09)

**Симптом.** В треде Alice нажатие «Отправить» показывает alert «Отправка» с текстом
`The FCS-2 send path accepts only fscp2: wire.`; API отвечает
`POST /api/messaging/conversations/f682389b-3a98-5eff-b090-ff9e86ce0171/messages` → **400**
(`messaging.e2e.wire.unsupported_suite`). Черновик возвращается в поле, запись в `user_messages`
не создаётся.

**Причина.** Mobile-экран треда (`apps/mobile/app/(tabs)/messages/[conversationUuid].tsx`, ветка
`onSend`) собирает legacy-wire через `buildBlocksMessageWire` и отправляет его в `sendTextMessage`.
Готовый v2-композитор `createV2TextSendMessage` (`apps/mobile/lib/fscp/v2_send_message.ts`)
существует, но не вызывается UI/store — это residual Wave 93/94/96 ("composition root и экранная
проводка остаются"). Сервер с feature `fcs2` принимает только `fscp2:` wire
(`products/flora_social/crates/modules/flora_messaging/src/application/conversations.rs`), поэтому
legacy-запрос отклоняется.

**Второй дефект, найденный по пути.** Default-профиль API (`cargo run -p flora-api` без `fcs2`)
отдаёт `GET /api/messaging/e2e/key-backup` → 500: код читает `flora_core.user_e2e_key_backups`, а
такой миграции в текущем дереве нет (есть только `user_e2e_key_backups_v2`). Для локального
стенда API нужно запускать с `--features fcs2`; machine-local launcher — `local/run_api_fcs2.ps1`
(в `.gitignore`).

**Состояние ключей.** У `aboba` в БД: `user_e2e_key_backups_v2` 0, `user_device_keys_v2` 0,
`user_e2e_key_epochs_v2` 0, `user_e2e_keys` 1 (legacy). После рестарта API с `fcs2` и
перезапуска приложения тред открывается с активным композером (локальный legacy-материал), но
серверного v2-бэкапа нет, поэтому успешное v2-восстановление не выполнялось.

**Почему одной проводки мало (ADR-27).** По
[`adr_27_fcs2_mobile_bootstrap_secret_boundary.md`](../adr/adr_27_fcs2_mobile_bootstrap_secret_boundary.md)
(вариант C) bootstrap `POST /api/messaging/e2e/epochs` остаётся web-only: passphrase и private
halves не пересекают bridge. Mobile может только пройти `materialEnsure` → pending bundle →
`PUT .../bundle`, после чего активное устройство той же эпохи должно одобрить устройство. Публикация
active bundle на mobile (account-identity import) — post-G2 или отдельный ADR. Поэтому на одном
телефоне без web-bootstrap и второго active-устройства v2-материала быть не может; в БД у `aboba`
все v2-таблицы пусты.

**Что это значит для гейта.** P7-4b/M2 по send/receive/media не закрывается ни волной 5b-mobile
в одиночку, ни на одном устройстве: нужен web-bootstrap v2-эпохи (FCS2-5a/browser journey) и
решение по ADR-27 для active bundle на mobile. Структурные части (запуск, crash-free, IME, a11y
табов, TalkBack, parity) сняты в этом прогоне; FCS-2 на устройстве остаётся blocked by design.

**После проводки 99d (2026-12-09).** В экран врезан v2 text-send dispatch; на устройстве
отправка текста в тред Alice прошла через него: v2 вернул `unsupported` (active v2 bundle нет),
сработал legacy-fallback, сервер с `fcs2` ответил тем же 400 `unsupported_suite`. Это
подтверждает, что путь исполняется и не подменяет ошибку; для настоящего `fscp2:` send нужны
v2-эпоха и active bundle (ADR-27). Receive-путь v2 в тред не подключён.
