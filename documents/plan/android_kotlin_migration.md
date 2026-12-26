# План: полный переход Android-клиента Flora на Kotlin/Compose

**Статус:** план к исполнению (draft v1), 2026-12-23.
**Область:** `apps/mobile/android` — Android-приложение `social.flora.mobile`.
**Вне scope:** iOS/SwiftUI, web (`apps/web`, `apps/social_web`, `apps/gov`), backend и API, новые продуктовые фичи.
**Нормативная база:** [ADR-22 (правила native Mobile)](../../apps/mobile/agents.md), [client_trellis.md](../design/client_trellis.md), [flora_grid.md](../design/flora_grid.md), [ffi_abi.md](../security/ffi_abi.md), [token_lifecycle.md](../security/token_lifecycle.md), [budgets.md](../perf/budgets.md), [release.md](../ecosystem/release.md).

---

## 1. Цель и Definition of Done

Заменить Expo/React Native Android-клиент на нативный Kotlin/Compose клиент с паритетом функциональности и дизайна; весь секретный контур (auth, session, FSCP, state, secrets) остаётся в Rust-ядре `flora-client-ffi`, UI получает только типизированные DTO без токенов и ключей.

Переход считается завершённым, когда:

1. **Приложение на Kotlin/Compose и ноль TS на Android.** Release APK `social.flora.mobile` собирается из `apps/mobile/android` без Expo/React Native/JS runtime на Android. `apps/mobile/android` — tracked source of truth; `expo prebuild` для Android не запускается. Android-сборка и runtime не требуют Node/npm/Metro/Hermes; в Android-модуле нет TS/JS-исходников.
2. **Route parity.** Весь mobile inventory — 47/47 записей `design/layout/committed_routes.json` (36 экранных маршрутов + 11 N/A: 9 shell, 1 html, 1 entry) — реализован в Compose; 30/30 surface из `design/layout/surfaces.json` (23 базовых, `settings` разбит на 8 подсurfaces — D3) имеют экран, layout-дерево и parity-гейт. Ни один маршрут не потерян; дубли route-групп (root/tabs) сведены к одному назначению.
3. **Design parity, зафиксированный гейтами:**
   - для всех 30 surface заполнены полные деревья боксов `design/layout/mobile/<surface>.json`; `trellis:validate`, `trellis:coverage`, `trellis:drift` — 0 нарушений;
   - `trellis:conformance` — 0 edge mismatches на эталонных устройствах (SM-S931B 360×780 dp, 320-wide, tablet 800-wide);
   - `visual_parity` — 0 необъяснённых отличий на матрице surface × state × theme × locale × font scale;
   - **анимации и переходы:** текущее Expo/RN-приложение — единственный референс; длительности, easing, delay, последовательности, interruption/cancel, жесты и reduce-motion воспроизводятся 1:1 (D8, §4.8); animation parity gate зелёный;
   - «поправка на сетку» (snap к fine-линии + nudge только через ledger) применена и записана в layout SoT; необъявленные сдвиги запрещены.
4. **Функциональный паритет с Expo/RN** по всем областям: auth, feed, communities, messages/E2E, music, profile, notifications, people, contribute, settings, APK update, push, темы.
5. **Безопасность.** Нет WebView, нет токенов/ключей/raw state в UI, ViewModel, логах и bridge DTO; OS Keystore/StrongBox; wipe on logout/account switch; валидация deep link/intent; sanitizer markdown; FFI payload validation.
6. **Бюджеты:** cold start ≤ 2.5 s, first interactive ≤ 3.0 s, INP p75 ≤ 200 ms, memory ≤ 200 MB, AAB ≤ 40 MB, FFI call ≤ 0.1 ms p95, event latency ≤ 16 ms; host glue ≤ 500 строк / ≤ 30 KB (граница — только FFI-обвязка, см. D2).
7. **Native modules.** 10 `flora_*` модулей переведены из Expo-модулей в Android-библиотеки/платформенные модули; RN-специфичные обходы (например, `flora_scroll_fling`) либо адаптированы к Compose, либо осознанно выведены из состава с записью.
8. **Cutover.** Один `:app` модуль (D6): `versionCode` монотонен, signing key не меняется, sideload-канал обновлений работает; Expo/RN/TS удалены из Android-сборки и APK; `committed_routes.json`/`surfaces.json` отражают Kotlin-источники.

---

## 2. Исходное состояние (факты на HEAD)

### 2.1 Expo/RN Android

- `apps/mobile` — Expo 56 / React Native 0.85.3, TypeScript; ~90 000 строк TS/TSX (без тестов), 117 `.tsx`-компонентов, 171 тестовый файл.
- 47 записей inventory → 23 surface сейчас (`design/layout/surfaces.json`); 23 layout-файла в `design/layout/mobile/`; по D3 `settings` делится на 8 подсurfaces → 30 surface.
- Текущие layout-файлы **черновые**: 3–8 боксов на surface (верхний бар, контент, пара секций), не описывают компоненты, списки и вложенные области.
- 10 нативных Expo-модулей: `flora_apk_updater`, `flora_audio`, `flora_camera`, `flora_client_ffi`, `flora_dpop`, `flora_files`, `flora_frc_i`, `flora_scroll_fling`, `flora_secure_push`, `flora_theme_crossfade`.
- Токены/сессия сейчас живут в TS: `@flora/client-core` (`authFetch`, refresh) + `expo-secure-store` (`apps/mobile/lib/session.ts`) — это transitional-контур, не target.

### 2.2 Rust core / FFI / bridge

- `products/flora_client/crates/flora_client_ffi` — ABI 1, JNI-шим и упаковка `.so` уже есть в `apps/mobile/modules/flora_client_ffi/android`; сборка — `apps/mobile/scripts/build_flora_client_ffi_android.ps1`.
- Bridge schema v14 (`artifacts/contracts/bridge/bridge.schema.json`): 29 команд, 24 события; FCS-2 покрыт (material/session/send/receive/backup/device/approval/D2D), host transport seam — 7 операций.
- `flora-client-native`: `MemoryTokenStore`, `HostTransport`, `NativeFscpFacade`, state seal/unseal через host callbacks (Android — Keystore AES-256-GCM).
- **Разрыв:** в FFI нет команд входа/refresh/регистрации и нет общего аутентифицированного API-прокси для UI-запросов (feed, profile, music, …). Сейчас их делает TS `@flora/client-core`, держа токены в TS. По [token_lifecycle.md](../security/token_lifecycle.md) токенами владеет core; UI и bridge DTO токенов не видят. Это блокирующий контракт для полноценной Kotlin-проводки (см. P0-1).
- **Разрыв:** Kotlin-DTO генерация из `bridge.schema.json` отсутствует (генерятся только Rust и hand-written TS).

### 2.3 Дизайн-SoT и инструменты

- `design/grid.json`: квант 5/15; mobile-шаблоны `mobile-1` (s=1.0, ≥0), `mobile-1-2` (s=1.2, ≥768), `mobile-1-4` (s=1.4, ≥1024); `spxLadder`.
- `design/colors.json` — brand/service/silver; полные палитры тем `dark`/`light`/`flora` лежат в TS (`packages/flora_client_core/src/display/flora_theme_tokens.ts`, `apps/mobile/lib/flora_theme.ts`) и в Kotlin не генерируются.
- `libs/flora_tokens/generated/` уже содержит `design_tokens.kt`, `trellis.kt` (все боксы, включая mobile), `i18n_keys.kt`; drift проверяется `cargo test -p flora-tokens`.
- `tools/trellis/cli.mjs` — jobs `coverage|validate|drift|conformance`; `tools/trellis/measure_android.mjs` — UIAutomator-dump, `testTagsAsResourceId`, `shell_root`, перевод device px → dp, `k` в dp.
- `design/layout/nudges.json` пуст.
- `documents/design/visual_parity.md` упомянут в `client_trellis.md` §7, но в репозитории отсутствует.
- `i18n/` содержит ключи web-шеллов (en/ru/ar); строки mobile живут в TSX/TS, отдельного mobile-каталога нет.

### 2.4 Удалённый Compose-шелл как референс

Коммит `1d1c92d7` (2026-12-23) удалил debug-only Compose-шелл (145 Kotlin-файлов: `FloraShellActivity`, `FloraShellGrid`, `FloraShellTheme`, `chrome/*`, экраны, `*GridTest`/`*StringsTest`, debug-resources). Это **не** продуктовая основа (статичные фикстуры, auth-gateway всегда `Unavailable`, debug-only), но полезный образец:

- `FloraShellGrid` — целочисленная арифметика клеток (edge/span/cells) поверх `FloraDesignTokens.GRID_FINE_PX`;
- per-surface `*GridTest` и `*StringsTest` — как пинить layout и тексты;
- `FloraShellActivity` + intent extra `flora_shell_screen` — детерминированный запуск surface для замеров;
- `testTag` + `testTagsAsResourceId` + `shell_root` — контракт с `measure_android.mjs`.

Доступ: `git show 1d1c92d7^:apps/mobile/android/app/src/debug/...`. Использовать как справочник паттернов, не как код для слепого восстановления.

---

## 3. Целевая архитектура

### 3.1 Gradle-модули (внутри `apps/mobile/android`)

```
apps/mobile/android/
  app/                  # entry point, launcher, navigation host, composition root
  core/
    design/             # flora-tokens, grid runtime, theme, typography, Trellis primitives, icons
    ui/                 # общие примитивы и chrome: top bar, tab bar, drawer, cards, inputs, sheets
    ffi/                # JNI bindings, bridge DTOs (generated), event Flow, host transport, state seal
    platform/           # Keystore, DPoP, TokenStore, deep links/intents, connectivity, storage
  feature/
    auth/ feed/ communities/ messages/ music/ profile/ notifications/ people/ contribute/ settings/
  platform/
    audio/ camera/ files/ frc/ push/ apk_update/ theme/
```

Правила зависимостей:

- `feature/*` → `core/*` и собственные `feature/*` контракты; **между feature-модулями прямых зависимостей нет** (общее — только через `core/*`).
- `core/design` не знает о `core/ffi` и фичах; `core/ffi` не знает о Compose.
- UI-модули не содержат бизнес-логики и не обращаются к сети напрямую; сеть — только через `core/ffi`/host transport (P0-1).
- `app` — единственное место сборки графа зависимостей (DI/композиционный корень).

### 3.2 Состояние и поток данных

- Compose + ViewModel + `StateFlow<UiState>` (immutable), события UI → ViewModel → use case/repository → `core/ffi`.
- `flora-client-ffi` — единственный владелец auth/session/FSCP/state/secrets; события core (handshake, session.state, snapshot, command.completed, transport.request, fscp.*) конвертируются Kotlin-клиентом в hot Flow с корреляцией `requestId` и replay/backpressure.
- Snapshot/resync: приложение запрашивает `state.snapshot` при старте/после gap поколения; UI не парсит сырое состояние.
- Токены/ключи/raw state не проходят в UI/ViewModel/логи; DTO — закрытые, сгенерированные из bridge schema.
- Корутины: `Dispatchers.Default` для FFI poll/parse, `Main.immediate` для UI-состояния; `SupervisorJob` на процесс; lifecycle-осознанный запуск в `Application`, а не в Activity.

### 3.3 FFI / bridge / session — решение D1

**Принято:** ядро (`flora-client-ffi`) владеет токенами и refresh single-flight; UI и ViewModel никогда не видят токены/ключи; хост-обвязка исполняет только HTTP/Keystore/DPoP/state-seal и не ведёт вторую сессию. Контракт additive (ABI v2, bridge schema v15): v1 команды/события и payload не меняются.

- **Session surface (bridge, token-free):** additive-команды/события для всего auth-контура, который сейчас зашит в TS: вход, 2FA-вызов, регистрация/верификация/отмена, password reset (start/verify/complete), complete-profile, refresh, выход/wipe, `session.state` (`SessionStateDto`, только токен-free поля: статус, `expiresAtMs`, 2FA-флаг, profile completion, account-blocked/upgrade state). Пароль/код — только пользовательский ввод в command payload, никогда не echo/log. Каждый auth-HTTP-вызов делает core через host HTTP executor.
- **`api.request` / `api.response` (единый аутентифицированный прокси):** UI шлёт `requestId`, `method`, `pathAndQuery`, тело JSON/bytes в пределах `FFI_MAX_PAYLOAD`; core валидирует контракт, прикрепляет Bearer + DPoP proof (сам, через TokenStore/DPoP-адаптер) и исполняет запрос через host HTTP executor. UI получает `api.response`: статус 100–599, allowlist заголовков, тело; `Authorization`/cookie/DPoP-ключи в bridge DTO/события не попадают. Запрещены произвольные origins и секрет-поля.
- **Streaming media:** для загрузок/скачиваний крупных файлов (фото, видео, голос) — `api.upload`/`api.download` с handle на sandbox-файл, которым владеет host; core авторизует запрос, host стримит байты. Тело > `FFI_MAX_PAYLOAD` через bridge не идёт.
- **Host-call boundary (JNI callbacks, не bridge events):** HTTP executor, TokenStore-адаптер, DPoP signer, state seal/unseal. Токен/ключи допустимы только на этой доверенной границе core↔host glue, не в bridge JSON, не в UI/логах; host HTTP executor не хранит токены и не принимает решений о refresh.
- **TokenStore:** Android Keystore/StrongBox через host callbacks; `state.seal/unseal` — AES-256-GCM, AAD=owner, `noBackupFilesDir`; fail-closed на повреждённый/чужой блоб; wipe при logout/account switch.
- **DPoP:** `flora_dpop` (alias `social.flora.dpop.v1`, P-256, StrongBox→fallback, non-exportable) как Android-библиотека; core строит proof `typ=dpop+jwt`, `alg=ES256`, `htm/htu/iat/jti/ath`, host-адаптер только подписывает Keystore-ключом; нормализация `htu` совпадает с `flora_auth::dpop`.
- **Kotlin DTO codegen:** расширить `flora-contracts-schema generate` (Rust-инструмент, без Node) на Kotlin (`kotlinx.serialization`, закрытые DTO, nullability, enum-ы, `@SerialName` camelCase), checked-in + drift-тест; green/red fixtures валидируются в Kotlin-тестах.
- **FFI constants:** kind-номера, коды ошибок, лимиты (`FFI_MAX_PAYLOAD`, `FFI_ASYNC_INFLIGHT_LIMIT`) и layout envelope проверяются тестом против C header.
- **Отклонённая альтернатива:** держать сессию/токены в Kotlin host-слое и звать API напрямую — даёт второй token lifecycle и нарушает [token_lifecycle.md](../security/token_lifecycle.md) и ADR-22; не используется.

### 3.4 Навигация и маршруты

- Navigation Compose (type-safe routes); один экран на логический маршрут; route id = surface id из `design/layout/surfaces.json`.
- Дубли RN-маршрутов (`(tabs)/…` vs корневые `app/…`) схлопываются в одно назначение; deep links (`flora://`, `flora-dev://`, https app links) сохраняют все текущие пути и параметры (`conversationUuid`, `username`, `slug`, `genreId`, `subgenreId`, `artistUuid`, `playlistId`).
- Tabs: Feed / Music / Messages / Notifications / Profile; drawer; вложенные стеки (communities, profile, settings, music). Back stack и восстановление состояния процесса — `SavedStateHandle`/rememberSaveable.
- Служебные destination: entry/redirect (`/`), `+not-found`, `upgrade-required`, `account blocked`. `app/+html.tsx` — N/A (web-only).
- Для замеров: debug intent extra (как `flora_shell_screen`) или deep link на фиксированный surface/state; release-манифест не содержит тестовых extra/activity.

### 3.5 Платформенные модули: RN → Android

| RN-модуль | Android target | Примечание |
| --- | --- | --- |
| `flora_client_ffi` | `core/ffi` (JNI + CMake + `.so`) | ABI 1→2, state seal, TokenStore, poller→Flow |
| `flora_dpop` | `core/platform` (DPoP) | Keystore P-256, StrongBox→fallback, alias сохраняется |
| `flora_secure_push` | `platform/push` | FCM data-only, token store/rotation, allowlist payload, каналы, decrypt preview |
| `flora_apk_updater` | `platform/apk_update` | channel allowlist, SHA-256 binding, DownloadManager, PackageInstaller, silent-install ≥3 с, permission sheet |
| `flora_camera` | `platform/camera` | `PickVisualMedia` (multi), system camera + FileProvider; лимиты 512 MiB, allowlist MIME; без CAMERA permission |
| `flora_audio` | `platform/audio` | MediaRecorder AAC-LC 44.1 kHz mono 64 kbps, 30 min/14 MiB clamp, metering dBFS, MediaPlayer `file://` |
| `flora_files` | `platform/files` | SAF OpenDocument(s), cache-only guard, 64 MiB/файл, 256 MiB/выборка, sanitizer имён |
| `flora_frc_i` | `platform/frc` | нативный FRC-I кодек (JNI/FFI), encode/decode/decodeScaled/info |
| `flora_theme_crossfade` | `platform/theme` | PixelCopy окна + непрозрачный overlay, 240 ms симметричная кривая, watchdog 1500 ms; адаптировать к Compose-окну |
| `flora_scroll_fling` | не портируется как есть | RN-обход Fabic/ScrollView; в Compose проверить нативный fling, отдельный «костыль» не тащить |

Дополнительно портируются текущие RN-зависимости: `ffmpeg-kit`/`react-native-compressor` (транскод видео/сжатие) → Media3 Transformer/MediaCodec или локальный AAR с parity-тестами; image loading/caching → Coil; хранение кешей — в рамках существующих правил (без расширения plaintext-хранения секретов).

### 3.6 Сборка, build types и cutover — решение D6

- Один `:app` модуль, без отдельного flavor/второго app-модуля: одни manifest, один route inventory, один APK-канал.
- Build types:
  - **debug** — `applicationId social.flora.mobile.dev` (вернуть `applicationIdSuffix ".dev"`; его ожидает `scripts/mobile_android_env.ps1`), dev-хосты; до P7 Compose-шелл живёт в `src/debug` (`FloraShellActivity`, deep link `flora://native-shell`, intent extra для фиксированной surface/state), Expo `MainActivity` остаётся launcher'ом.
  - **release** — `social.flora.mobile`; до P7 Expo `MainActivity` — launcher; P7 переключает launcher/manifest на Compose activity (в `main`), удаляет Expo activity и зависимости.
- P7: `versionCode` монотонно +1, тот же signing key и package (sideload auto-update). Downgrade через PackageInstaller невозможен — rollback делается публикацией сборки с прежним UI и более высоким `versionCode`; предыдущий APK остаётся на канале.
- `apps/mobile/android` — tracked Gradle-проект; `android_gen` не SoT; JDK 21 (JDK 25 ломает RN-сборку), Kotlin/Compose версии — через version catalog; `expo prebuild` для Android не запускается.
- Dev/prod хосты и `EXPO_PUBLIC_*`-аналоги фиксируются как Android BuildConfig/ресурсы; секреты — только VPS/env, не в коде.

### 3.7 Удаление TS/JS из Android — цель «ноль TS»

Решение: Android-клиент не просто «переписан на Kotlin», а полностью выводит TS/JS из своего контура; TS не остаётся SoT для Android ни в каком виде.

- **Build:** Android собирается Gradle + Cargo/Rust. Генераторы `flora-tokens` и `flora-contracts-schema` — Rust-бинарники (вызываются Cargo/Gradle task), Node/npm/Metro/Hermes/Expo в Android-сборке не участвуют. `apps/mobile/android` содержит только Kotlin/Java/C/XML.
- **Контракты и DTO:** источник — Rust/schema (`artifacts/contracts/*`), Kotlin-кодогенерация checked-in + drift; TS-зеркала для Android не нужны.
- **Runtime:** APK не содержит JS-бандла, Hermes/`index.android.bundle`, WebView и `@flora/*` JS-пакетов; `@flora/client-core`/`@flora/design`/`@flora/frc-i` в Android-графе зависимостей отсутствуют.
- **Гейты:** CI-скан release-APK/merged assets/manifest/Gradle dependency graph на `expo`, `react-native`, `hermes`, `.jsbundle`; скан исходников `apps/mobile/android` на `.ts/.tsx/.js/.jsx`; запрет новых TS-файлов для mobile; `ts_allowlist`-базлайны для mobile могут только уменьшаться.
- **Что остаётся в репо:** общий `apps/mobile/*.ts(x)` остаётся только для iOS Expo до отдельного Swift-трека (и не используется Android-сборкой); web/Leptos — отдельный трек. После Swift-перехода iOS соответствующий TS удаляется; новые мобильные контракты — Rust/schema, не TS.
- **P7 cleanup:** удалить Expo/RN-зависимости, `app.config.ts`/`eas.json`-Android-путь, RN-плагины; `mobile_release_android.ps1`/install-скрипты переводятся на нативный Gradle-build; `google-services.json` остаётся для FCM; генерация иконок/ресурсов пишет Android-ресурсы без Expo.

---

## 4. Дизайн-паритет и «ровно по сетке»

### 4.1 Единые источники истины

| Слой | Файл | Роль |
| --- | --- | --- |
| Квант/шаблоны | `design/grid.json` | 5/15, mobile templates, spxLadder |
| Цвета/темы | `design/colors.json` (+ `themes`, решение D4) | brand/service/silver + палитры dark/light/flora — единый SoT |
| Размещение | `design/layout/mobile/<surface>.json` + `nudges.json` | деревья боксов, per-edge nudge ledger |
| Coverage | `design/layout/surfaces.json` + `committed_routes.json` | surface ↔ route ↔ layout |
| Генерация | `libs/flora_tokens/generated/{design_tokens,trellis,i18n_keys}.kt` | Kotlin-константы клеток/цветов/ключей |
| Закон | [client_trellis.md](../design/client_trellis.md), [flora_grid.md](../design/flora_grid.md) | правила рёбер, nudge, скролла, масштаба |

Никаких ручных дублей чисел: Kotlin-код использует только сгенерированные константы/`sPx`-хелперы; `cargo test -p flora-tokens` ловит drift.

### 4.2 Сетка и арифметика (Compose)

- `k = 5 * s` dp — fine-шаг; `s` выбирается mobile-шаблоном по `min(width, height)` окна: 360×780 → `mobile-1` (s=1, k=5 dp); 320-wide → s=1, k=5; 800-wide → `mobile-1-2` (s=1.2, k=6 dp).
- Frame живой: `cols = ceil(spanX / k)`, `rows = ceil(spanY / k)`; authored layout использует референсный frame 72×156 (360×780 при k=5), но anchoring — left/right/top/bottom и `repeat`, чтобы адаптироваться к реальному окну.
- `near_edge = near * k + nudge_near`, `far_edge = (far + 1) * k + nudge_far`; инклюзивность: `span = far - near + 1`; целочисленная арифметика.
- `repeat` для списков: `rows = max(0, floor((available + gap) / (item_h + gap)))`; строки фиксированной высоты в клетках; виртуализация не меняет ожидаемые рёбра.
- `nudge` — только per-edge, явный (`reason` + `owner`), в ledger `design/layout/nudges.json`; `|nudge| ≤ k_min − 1`; недекларированный nudge — ошибка валидатора.
- Hairline — ровно 1 device px внутри ребра; скролл offset — не nudge; conformance измеряется в покое/на snap-позициях.
- Внутри `content`-бокса текст/иконки/кегль — контентные: `sPx(n) = round(n*s)`, `kegl(n) = max(1, sPx(n))`, `tracking(n) = n*s`, line-height = ratio × kegl; hairline не масштабируется. Icon size — `sPx`/живой токен.
- Смена `s`/размера окна пересчитывает только шаг/клетки через `CompositionLocal` (без пересоздания стилей и без per-frame bridge/JS-вызовов).

### 4.3 Compose-примитивы Trellis

- `FloraGrid` (состояние `s`, `k`, frame) и `TrellisBox(id)` — бокс берёт `cellsLeft/Top/Right/Bottom`, `size`, `gap`, `repeat`, `nudge` из сгенерированного `FloraTrellis`; на каждый бокс ставится `testTag(id)` (и `semantics { testTagsAsResourceId = true }` на корне), корень — `testTag("shell_root")`.
- `TrellisFrame` — корневой контейнер surface; `TrellisRepeat` — списки по шаблону `repeat.item`; `TrellisOverlay` — `decor`/`overlay` (перекрытие только с объявленным kind).
- Запрещены: `Modifier.offset/padding` в dp «на глаз» вне примитивов, `LocalDensity`-хаки, per-screen ручные cell-числа (только generated), `transform: scale` раскладки. Скан на raw-placement px идёт в gate с allowlist (hairline/content/nudge-ledger).
- Анимации (переходы табов, theme crossfade) не меняют layout-boxes; conformance меряет покой/snap. `imePadding`, `statusBarsPadding`, safe area — поверх сетки, согласованно с RN (`edge-to-edge`).

### 4.4 «Поправка на сетку» (правило разрешения расхождений)

Приоритет источников:

1. **Сетка и law** (`design/layout/mobile/*.json` после snap + generated) — истина для геометрии.
2. **Текущее Expo/RN-приложение** — единственный референс **визуального дизайна и анимаций**: состав элементов, цвета, типографика, иконки, состояния, тексты, переходы, длительности, easing, delay, жесты, reduce-motion. Его поведение воспроизводится 1:1, без «улучшений» и редизайна.
3. Если RN-элемент лежит вне fine-линии — в layout SoT он ставится на ближайшую цельную клетку; ширина/высота задаётся целым span.
4. Если оптически нужно отклонение — только записанный per-edge nudge (`reason`, `owner`) в `nudges.json` и layout JSON; проверяется `trellis:validate` (`|nudge| ≤ k_min − 1`).
5. Любое отличие Kotlin от RN, не объяснённое snap'ом к сетке или nudge-записью, — красный gate (и по статике, и по анимациям).

Порядок работы по каждой surface: (a) снять RN-состояния (скриншоты/иерархию) до удаления Expo; (b) описать полное дерево боксов в `design/layout/mobile/<surface>.json`; (c) прогнать validate/coverage/drift; (d) собрать Compose-экран из `TrellisBox`; (e) conformance на устройствах; (f) visual parity.

### 4.5 Полные layout-деревья 30 surface (решение D3)

Текущие файлы расширяются до структурно полного описания: `top_bar`, `content`, поля/кнопки/карточки, `repeat` для списков, `composer`, tab bar, sheet/modal, `decor`/`overlay`, bottom-anchored элементы. `settings` делится на 8 отдельных surface: `settings` (hub), `settings_account`, `settings_customization`, `settings_feed`, `settings_notifications`, `settings_privacy`, `settings_security`, `settings_updates` — со своим layout-файлом и маппингом в `design/layout/surfaces.json` (каждый из 8 маршрутов `(tabs)/settings/*.tsx` → свой surface). Итого 23 базовых surface → 30; inventory `committed_routes.json` остаётся 47/47.

Требования к id боксов: стабильные `snake_case`, совпадают с Compose `testTag`; для `repeat.item` измерения эмитят `<item>[0..n-1]` (контракт `measure_android.mjs`).

### 4.6 Темы, типографика, иконки, локализация

- **Темы (D4):** палитры `dark`/`light`/`flora` переезжают в `design/colors.json` как `themes` (единый machine SoT); `flora-tokens` генерирует Kotlin `FloraThemePalette` для всех трёх тем (и CSS-переменные для web, если нужно); TS-зеркала (`flora_theme_tokens.ts`, `flora_theme.ts`) остаются переходными до TS-вывода и проверяются drift-тестом от JSON, а не пишутся вручную. Kotlin-тема — `CompositionLocal`, переключение синхронное, кроссфейд — через `platform/theme` (240 ms, симметричная кривая). Никаких цветовых литералов в экранах.
- **Типографика:** системный Roboto (как RN на Android), `SpaceMono-Regular.ttf` сохраняется для соответствующих мест; кегли/интерлиньяж/tracking — через `kegl`/`sPx`/`tracking` из grid SoT.
- **Иконки:** перенести используемые наборы (Ionicons и кастомные Flora-иконки) в vector drawables/Compose ImageVector с тем же контуром и размерами `sPx`; проверить parity по маске/размеру.
- **i18n (D5):** все три локали обязательны — `en`, `ru`, `ar`; в P0-2 строки mobile извлекаются из TSX/TS в `i18n/<locale>/mobile.json` (host-neutral каталог, namespace `mobile.*`), текущая русская копия сохраняется в `ru` exact-string; Kotlin runtime-форматтер ICU MF1 subset (plain, `{name}`, plural, selectordinal, offset, `#`, fallback ru→en, missing key — ошибка) с parity-тестами против Rust `flora-ui::i18n`; parity ключей/плейсхолдеров/CLDR-категорий — build failure; длинные строки, RTL/bidi и 200% font scale — в visual parity.
- **A11y:** content descriptions, semantics, focus order, touch targets ≥ минимального, TalkBack, font scale 100%/200%, IME/selection/focus/RTL/zoom — гейты M1/M2.

### 4.7 Visual parity gate — решение D7

Создать `documents/design/visual_parity.md` (в P0-2) и harness:

- **Матрица:** 30 surfaces × состояния (default/loading/empty/error/disabled/focused/keyboard/offline/lightbox/sheet) × темы (dark/light/flora) × локали (en/ru/ar, RTL) × font scale (100%/200%) × устройства (SM-S931B 360×780, 320-wide, tablet 800-wide).
- **Базлайны:** снимаются с Expo/RN в P0-2 **до** удаления Expo, на детерминированных фикстурах, фиксированных device/orientation/font scale; системный статус-бар/часы маскируются. Хранятся в `artifacts/visual_parity/baselines/mobile/<surface>/<state>/<theme>/<locale>/<font_scale>/<device>.png` + `manifest.json` (SHA-256, метаданные, маски) — PNG сжатые, в репо.
- **Маски:** только объявленные динамические регионы (аватары/обложки/имена/время/счётчики — по box id или rect в манифесте) плюс системные бары/клавиатура.
- **Критерии:**
  1. `trellis:conformance` — 0 edge mismatches в frame-relative dp через `measure_android.mjs` (независимый обязательный гейт).
  2. Pixel diff: **0 отличий вне масок**. Для растровой антиалиасинговой границы текста допускается только зафиксированный в `visual_parity.md` порог внутри bounding box текста (per-channel/ΔE); переносы строк, ellipsis, line-height, baseline и размеры боксов совпадают точно. Всё, что не попало в маску/allowlist, — fail.
  3. Осознанный grid snap/nudge допустим только вместе с изменением `design/layout/mobile/*.json` + `nudges.json` (reason/owner) и обновлением baseline в том же изменении; иначе fail.
- **Инструменты:** Roborazzi/Paparazzi (JVM) — быстрые детерминированные state-тесты; device-run screenshot harness — авторитетный прогон реального окна, шрифтов, IME, safe area.
- **Анимации** в базлайн-матрицу не входят как статика — для них отдельный motion-референс и gate (§4.8).

### 4.8 Анимации и переходы — референс текущее приложение (D8)

Текущее Expo/RN-приложение — эталон не только покоя, но и движения. Kotlin/Compose повторяет его поведение 1:1; новые кривые/тайминги и «улучшения» запрещены.

**Каталог motion (снять в P0-2 до удаления Expo):** для каждой анимации/перехода фиксируем: surface, trigger, свойства (translate/opacity/scale/dim), from/to, duration ms, easing cubic-bezier, delay, последовательность/параллельность, interruption/cancel-семантику, gesture/velocity-политику, reduce-motion поведение. Источники-референсы в коде (примеры, не исчерпывающий список):

| Область | Референс в RN | Что фиксируем |
| --- | --- | --- |
| Базовые тайминги | `apps/mobile/lib/theme.ts` (`floraMotion`) | `baseMs = 150`; tab transition `450 ms`, delay `20 ms` |
| Открытие/закрытие слоёв | `apps/mobile/lib/energetic_settle.ts` | open `450 ms` `cubic-bezier(0.33,1,0.2,1)`, close `300 ms` `cubic-bezier(0.36,0,0.64,1)`; settle по velocity/distance (`180 px/s`, clamp `150…450 ms`) |
| Sheet/dim | `apps/mobile/lib/energetic_sheet_motion.ts` | dim `0.32`, first paint, interrupted close + reopen |
| Табы и route reveal | `apps/mobile/components/tab_route_transition.tsx` | cover → 20 ms → 450 ms reveal fade, busy-lock, safety reset, пропуск по reduce-motion |
| Auth-панели | `apps/mobile/components/auth/auth_panel_transition.tsx`, `auth_error_toast.tsx`, `auth_screen_layout.tsx` | exit `150 ms` bezier(0.4,0,1,1), enter `850 ms` bezier(0.22,1,0.36,1), slide `26/22 sPx`; toast `260/180 ms` + `4500 ms`; layout `700 ms linear` |
| Чат | `apps/mobile/lib/chat_push_transition.ts`, `chat_message_birth_host.tsx`, `message_birth_registry.ts` | push/exit (`ENERGETIC_OPEN_*`, same duration), claim timeout `1200 ms`, lift/insert, меню, голосовая волна |
| Тема | `apps/mobile/lib/flora_theme_crossfade.ts` + `flora_theme_crossfade` | `240 ms`, симметричный `PathInterpolator(0.36,0,0.64,1)`, watchdog `1500 ms`, `freeze/reveal` |
| Lightbox/оверлеи | `apps/mobile/components/feed/feed_lightbox_host.tsx` | fade `300 ms` (`baseMs × 2`), прерывания, возврат фокуса |
| Жесты/снап | `energetic_pager_snap`, drawer/sidebar settle, fling | velocity/distance policy, snap-точки, cancel/ручное вмешательство |
| Reduce motion | `apps/mobile/lib/use_reduced_motion.ts`, `use_flora_reduce_motion.ts` | единый источник; при включённом — мгновенный skip; до ответа настройки — без анимации |

**Запись эталонов:** экранные записи 60/120 fps (adb `screenrecord`/device capture) по surface × trigger × state × theme × locale × font scale — в `artifacts/visual_parity/motion/` + `manifest.json` (метаданные, SHA-256, ключевые кадры). Снятие — до удаления Expo/RN в P0-2.

**Animation parity gate:**

1. **Тайминги/кривые:** Compose использует те же duration/easing/delay; тесты через `mainClock` (Compose test) проверяют значения свойств в ключевых точках (0 / 25% / 50% / 75% / 100%): позиция ±1 dp (с учётом grid snap), opacity ±0.02, завершение ±1 кадр (≈16 ms при 60 fps).
2. **Жесты/settle:** формулы `ENERGETIC_*`, `settleEnergetic`, pager snap переносятся как есть; замеры velocity/расстояния/итоговой позиции сравниваются с RN-референсом; стандартные Compose decay/spring допускаются только если дают эквивалент по тестам.
3. **Прерывания:** одинаковые cancel/reopen/исключения (sheet, tab busy, chat push claim timeout, theme crossfade, lightbox).
4. **Reduce motion:** при включённой системной настройке — те же skip/instant-переходы; до её получения — без анимации.
5. **Запись-сравнение:** запись Kotlin-прогона сравнивается с RN-записью по маскам D7 на ключевых кадрах; необъяснённые отличия — fail; layout-боксы в покое/snap — 0 edge mismatch.
6. **Видео-эталон не заменяет conformance:** геометрия по-прежнему проверяется `trellis:conformance`.

---

## 5. Матрица поверхностей (30 после D3)

| Surface | RN-источник(и) | Kotlin feature | Фаза |
| --- | --- | --- | --- |
| `login` | `(auth)/login.tsx` | `feature/auth` | P2 |
| `register` | `(auth)/register.tsx` | `feature/auth` | P2 |
| `complete_profile` | `(auth)/complete-profile.tsx` | `feature/auth` | P2 |
| `feed` | `(tabs)/feed/index.tsx` | `feature/feed` | P3 |
| `feed_compose` | `(tabs)/feed/compose.tsx`, `app/compose.tsx` | `feature/feed` | P3 |
| `communities` | `(tabs)/communities/index.tsx`, `app/communities/index.tsx` | `feature/communities` | P3 |
| `community` | `(tabs)/communities/[slug].tsx`, `app/communities/[slug].tsx` | `feature/communities` | P3 |
| `community_settings` | `app/community-settings/[slug].tsx` | `feature/communities` | P3 |
| `messages` | `(tabs)/messages/index.tsx` | `feature/messages` | P4 |
| `messages_thread` | `(tabs)/messages/[conversationUuid].tsx` | `feature/messages` | P4 |
| `music` | `(tabs)/music/index.tsx`, `app/music/index.tsx` | `feature/music` | P3 |
| `music_genre` | `(tabs)/music/genre/[genreId].tsx` | `feature/music` | P3 |
| `music_subgenre` | `(tabs)/music/genre/[genreId]/[subgenreId].tsx` | `feature/music` | P3 |
| `music_artist` | `(tabs)/music/artist/[artistUuid].tsx` | `feature/music` | P3 |
| `music_playlist` | `(tabs)/music/playlist/[playlistId].tsx` | `feature/music` | P3 |
| `notifications` | `(tabs)/notifications/index.tsx` | `feature/notifications` | P3 |
| `people` | `(tabs)/people.tsx`, `app/people.tsx` | `feature/people` | P3 |
| `profile` | `(tabs)/profile/index.tsx` | `feature/profile` | P3 |
| `profile_username` | `(tabs)/profile/[username].tsx`, `app/profile/[username].tsx` | `feature/profile` | P3 |
| `contribute` | `(tabs)/contribute.tsx` | `feature/contribute` | P3 |
| `settings` | `(tabs)/settings/index.tsx` | `feature/settings` | P3 |
| `settings_account` | `(tabs)/settings/account.tsx` | `feature/settings` | P3 |
| `settings_customization` | `(tabs)/settings/customization.tsx` | `feature/settings` | P3 |
| `settings_feed` | `(tabs)/settings/feed.tsx` | `feature/settings` | P3 |
| `settings_notifications` | `(tabs)/settings/notifications.tsx` | `feature/settings` | P3 |
| `settings_privacy` | `(tabs)/settings/privacy.tsx` | `feature/settings` | P3 |
| `settings_security` | `(tabs)/settings/security.tsx` | `feature/settings` | P3 |
| `settings_updates` | `(tabs)/settings/updates.tsx` | `feature/settings` | P3 |
| `not_found` | `app/+not-found.tsx` | `app`/`core/ui` | P1 |
| `upgrade_required` | `app/upgrade-required.tsx` | `feature/auth`/`core/ui` | P2 |

N/A (11): `(auth)/_layout`, `(tabs)/_layout`, `communities/_layout`, `feed/_layout`, `messages/_layout`, `music/_layout`, `profile/_layout`, `settings/_layout`, `app/_layout` (shell); `app/+html.tsx` (html); `app/index.tsx` (entry/redirect). Все сохраняют семантику shell/redirect.

---

## 6. Этапы и работы (WBS)

### P0 — Решения, контракты и базовая раскладка (блокирующий)

- **P0-1. Session/auth/API на FFI по D1 (ADR + schema v15).** Владельцы: Flora.Client + security.
  - Реализовать additive ABI v2/schema v15: `session.*` (вход/2FA/регистрация/reset/complete-profile/refresh/выход/state), `api.request`/`api.response`, `api.upload`/`api.download`; host-call boundary (HTTP executor, TokenStore, DPoP signer, state seal) без токенов в bridge/UI.
  - Обновить `documents/security/ffi_abi.md`, `artifacts/contracts/bridge/bridge.schema.json` (+ фикстуры), Rust-генерацию; добавить Kotlin-генератор DTO (Rust-бинарник, не Node) + drift-тест; проверить layout/константы ABI (`ffi_abi_version`, kind-номера, коды, лимиты).
  - DoD: schema/fixtures/generators зелёные; `cargo test -p flora-client-ffi -p flora-client-bridge-contracts`; Kotlin DTO-тесты green/red; security review контракта; токены/ключи отсутствуют в bridge DTO/events.
- **P0-2. Design lock по D3/D4/D5/D7.**
  - Заполнить полные деревья боксов для 30 surface (23 базовых, где `settings` разбит на 8: `settings` + 7 `settings_*`); провести grid snap и занести допустимые nudge в `nudges.json` (reason/owner).
  - Добавить `themes` в `design/colors.json` и генерацию всех палитр в `design_tokens.kt` (D4); добавить typed per-surface cell accessors в `trellis.kt`; drift-тесты `cargo test -p flora-tokens`.
  - Извлечь строки mobile в `i18n/<locale>/mobile.json` (en/ru/ar, exact ru из RN) с parity-тестами против Rust-форматтера (D5).
  - Создать `documents/design/visual_parity.md` (D7) и снять RN-базлайны в `artifacts/visual_parity/baselines/` (все states/темы/локали/масштабы) до удаления Expo.
  - Снять motion-референс (D8): каталог анимаций/переходов + записи в `artifacts/visual_parity/motion/` до удаления Expo (тайминги/кривые/прерывания/reduce-motion/жесты).
  - DoD: `node tools/trellis/cli.mjs --job validate`, `--job coverage --strict`, `--job drift` — green; `cargo test -p flora-tokens`; i18n parity; базлайны + motion-референс + manifest сохранены.
- **P0-3. Native project skeleton и CI по D2/D6/§3.7.**
  - Восстановить Compose toolchain в `apps/mobile/android` (version catalog; JDK 21); один `:app` + модули из §3.1; debug `applicationIdSuffix ".dev"`; `expo prebuild` не источник Android.
  - Сборка Android — Gradle + Cargo без Node/npm; `flora-tokens`/`flora-contracts-schema` — Rust-генераторы; вынести `:core:ffi` (JNI/CMake/`.so`) и `:core:platform` (DPoP/Keystore/TokenStore/state seal); cross-build `apps/mobile/scripts/build_flora_client_ffi_android.ps1`.
  - CI: `:app:testDebugUnitTest`, `:app:lintDebug`, `:app:assembleDebug`, `:app:compileReleaseKotlin`; cargo-тесты моста/токенов; trellis validate/coverage/drift; скан на отсутствие TS/JS/Expo в Android-модуле и Gradle-графе.
  - DoD: debug-сборка стартует Compose activity, handshake с FFI зелёный, Expo `MainActivity` остаётся launcher; отчёт по host glue (D2) в CI.
- **P0-4. Матрица измерений и harness.** Развернуть `measure_android.mjs`-прогон на debug-шелл (фиксированные surface extra), закрепить `shell_root`, `testTagsAsResourceId`, `k` в dp; smoke conformance на одном экране.

**Gate P0:** ADR/schema/кодогенерация приняты; layout SoT полон и валиден; темы/строки зафиксированы; RN-базлайны сняты; native skeleton + FFI handshake + CI зелёные.

### P1 — Ядро UI, навигация, дизайн-система

- **P1-1. `core/design` + `core/ui`.** `FloraGrid` runtime (s/k/frame), `TrellisFrame/Box/Repeat/Overlay`, тема (3 палитры), типографика (`sPx/kegl/tracking`), иконки, примитивы и chrome (top bar, tab bar, drawer, card, button, field, sheet, dialog, toast, avatar, chip, skeleton).
- **P1-2. Навигация.** Route graph 30 surface + 47 inventory; tabs/drawer/stacks; deep links и валидация; `not_found`; entry redirect; state restoration.
- **P1-3. `core/ffi` Kotlin client по D1.** Handshake, poller→Flow, snapshot/resync, correlation/replay, backpressure, error mapping; fake core для unit/UI-тестов; `session.*`, `api.request/response`, `api.upload/download`; host callbacks (HTTP executor, TokenStore/Keystore, DPoP signer, state seal).
- **P1-4. i18n/a11y/RTL по D5.** Каталоги en/ru/ar и exact-string тесты; Kotlin ICU MF1 formatter; `RTL`/bidi; TalkBack semantics/focus; IME/`imePadding`; font scale 100%/200%.
- **P1-5. Gates.** Unit/Compose UI tests; raw-placement scanner; conformance harness; visual parity harness (Roborazzi/Paparazzi + device-run) по D7; animation parity harness (mainClock + device-записи) по D8; trellis/cargo drift в CI; TS-free скан Android-зоны.

**Gate P1:** sample-surface (например, `login`/`not_found`) проходит conformance 0 mismatches и visual parity; unit/UI/CI зелёные.

### P2 — M1: auth + оболочка

- **P2-1. Auth.** Login/register/verify/2FA/reset/complete-profile; состояния сессии, ошибки/rate-limit, account blocked, logout/wipe, upgrade-required; DPoP token binding.
- **P2-2. Tabs shell.** Tab bar, drawer, переходы, темы + crossfade, базовые состояния offline/loading/error.
- **P2-3. A11y/IME/RTL.** Полный набор M1; TalkBack, focus order, IME action, 200% font scale, long strings, RTL.
- **P2-4. Gate M1 evidence.** Conformance/visual parity всех auth/shell поверхностей; animation parity (auth-панели, toast, tabs/drawer, theme crossfade, reduce-motion); cold start/first interactive; crash-free; security review auth/secret boundary.

**Gate P2 (M1):** native shell + auth/tabs parity; 0 edge mismatches, 0 необъяснённых visual diff и animation parity green; a11y/IME/RTL evidence; DPoP gate evidence.

### P3 — Контентные поверхности (M2a)

Порядок волн (каждая волна закрывает свои surface полностью: layout → Compose → data/FFI → тесты → conformance → visual parity):

- **P3-1. Feed + Compose.** Лента, пагинация, post card, медиа/галерея/lightbox, комментарии, лайки/репосты, edit/delete, меню, drafts, режимы compose, обработка ошибок/пусто.
- **P3-2. Communities.** Hub/own, community, settings, create sheet, аватар/участники/приватность.
- **P3-3. Music.** Hub, genre, subgenre, artist, playlist, карточки/секции, mini-player, очередь/состояния плеера.
- **P3-4. People / Profile / Notifications / Contribute.** Поиск/результаты, свой и чужой профиль, подписки, уведомления (типы/фильтры/refresh), contribute-страница.
- **P3-5. Settings (8 surface).** Hub + account, customization (темы), feed, notifications, privacy, security, updates (APK updater UI, permissions, background update), avatar upload, drafts.

**Gate P3:** все 23 контентные surface (без auth/shell/messages) — conformance/visual parity green, animation parity (pager/sheet/lightbox/меню/тема/жесты) green; feature-тесты и a11y evidence.

### P4 — Сообщения и E2E (M2b, максимальный риск)

- **P4-1. Список чатов.** Папки, строки, превью (v1/v2), непрочитанные, поиск/фильтры, selection, меню, пустые/ошибочные состояния.
- **P4-2. Тред.** Пузыри, группы, reply-quote, реакции/меню, read receipts, вложения/коллажи, фото/видео, voice (запись/волна/плеер), emoji-панель, composer (текст/фото/видео/голос), edit/delete/report, share, клавиатура/insets.
- **P4-3. FSCP v2 контур.** Unlock, key backup/recovery, safety number modal, identity warning banner, device approval/enrollment, bootstrap/restore/rotate, preview decrypt в списке, exact-wire retry; всё — командами/событиями FFI (1–29 + новые session/API), без токенов/ключей/plaintext в UI/логах.
- **P4-4. Push и deep links.** FCM data-only, secure push decrypt до показа, каналы/группировка, foreground/background, переход в тред, allowlist payload, token rotation.

**Gate P4:** E2E на устройстве (send/receive/media/voice/recovery/approval); exact-string тесты; conformance/visual parity `messages`/`messages_thread`; animation parity (chat push/exit, insert lift, bubbles, sheets, voice wave, reduce-motion); security review границы секретов.

### P5 — Платформенные модули и медиа (параллельно P3/P4 после P1)

- **P5-1.** Camera/gallery, files, audio recorder/player, permissions/background.
- **P5-2.** FRC-I encode/decode/scaled/info; image compression/loading; video transcode pipeline (Media3/ffmpeg-kit AAR) — parity с RN.
- **P5-3.** APK updater (DownloadManager, SHA-256, PackageInstaller, silent-install, permission sheet, settings toggles).
- **P5-4.** Secure push/FCM, уведомления, фоновые окна, token store.
- **P5-5.** Системная интеграция: share intents, clipboard, deep link validation, connectivity, кеши/диск, темы/crossfade.
- **P5-6.** RN-specific: `flora_scroll_fling` — оценить и вывести/заменить на Compose; `flora_theme_crossfade` — адаптировать.

**Gate P5:** module-тесты и device-проверки permissions/background; отсутствие Expo-обёрток в Android-сборке.

### P6 — Паритет, производительность, приёмка (M2 gate)

- **P6-1. Feature parity matrix.** 47/47 inventory / 30/30 surfaces против RN-поведения (все сценарии/ошибки/пустые/edge).
- **P6-2. Design parity.** Полная матрица conformance + visual parity по D7 + animation parity по D8 (устройства/темы/локали/масштабы/состояния/переходы/жесты/reduce-motion); исправить все расхождения в layout SoT/коде.
- **P6-3. Performance.** Cold start ≤2.5 s, first interactive ≤3.0 s, INP p75 ≤200 ms, memory ≤200 MB, AAB ≤40 MB, FFI call/event; Baseline Profile/startup tuning; замеры по [baseline_protocol.md](../perf/baseline_protocol.md)/budgets.
- **P6-4. Security.** Нет токенов/ключей в UI/логах; Keystore/StrongBox; wipe; deep link/intent validation; FFI validation/fuzz; push allowlist; markdown sanitizer; отсутствие WebView.
- **P6-5. A11y/IME/RTL device evidence.** TalkBack, focus, 200% font, RTL, long text, crash-free, cold start; при необходимости store review (Play).

**Gate P6 (M2):** все DoD §1 закрыты (включая animation parity D8), evidence приложены, residual-список пуст или принят отдельным решением.

### P7 — Cutover и удаление Expo из Android

- Переключить launcher/manifest на Compose activity по D6 (один `:app`); убрать debug-only ограничения; `versionCode` +1, тот же signing key и package.
- Удалить Expo/RN/JS-зависимости и Android-модули из Android-сборки; `apps/mobile/android` — единственный источник Android-экранов; `android_gen` не используется; Android-сборка/тесты — Gradle+Cargo без Node.
- Удалить Expo-конфиг Android-пути (`app.config.ts`/`eas.json` для Android, RN-плагины); `mobile_release_android.ps1`/install-скрипты перевести на нативный Gradle-build; `google-services.json` остаётся для FCM; генерация иконок/ресурсов — без Expo.
- Обновить `design/layout/committed_routes.json` / `surfaces.json`: mobile inventory ведёт на Kotlin-экраны (47/47, 30/30), без потери маршрутов; обновить `apps/mobile/agents.md` (правила Expo заменяются native Mobile), `readme.md`, [release.md](../ecosystem/release.md) (гейт Kotlin Android при необходимости).
- Сохранить rollback: предыдущий APK остаётся на канале; новый `versionCode` не ниже; rollback — публикация прежнего UI с более высоким `versionCode`.
- iOS остаётся на Expo до отдельного Swift-трека; JS-дерево для iOS не является частью Android-артефакта; общие контракты — Rust/schema (Kotlin/Swift), не TS.

**Gate P7:** release APK без Expo/RN/JS/TS; Android-граф зависимостей и merged assets чисты (0 expo/react-native/hermes/.jsbundle); visual + animation parity evidence P6 приложено (RN-референс снят и использован); обновления/подпись/канал проверены на устройстве; документация синхронизирована.

---

## 7. Тесты, гейты и команды

| Гейт | Команда/инструмент | Критерий |
| --- | --- | --- |
| Tokens/trellis drift | `cargo test -p flora-tokens` | generated Kotlin/Rust/CSS/Swift совпадают с SoT |
| Trellis validate/coverage/drift | `node tools/trellis/cli.mjs --job validate` / `--job coverage --strict` / `--job drift` | 0 нарушений, 47/47 inventory, 30/30 surface |
| Conformance | `node tools/trellis/measure_android.mjs --serial <serial> --activity <pkg>/<activity> --surface <id> --k <dp> --out <file>` → `node tools/trellis/cli.mjs --job conformance --measurements <file>` | 0 edge mismatches (frame-relative dp) |
| Kotlin build/tests | `./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug` (+ release compile) | pass, 0 lint errors |
| Compose UI tests | JVM/device UI tests; fixed-state extras; semantics/testTags | все состояния surface покрыты |
| Visual parity | `visual_parity.md` harness, RN-базлайны (`artifacts/visual_parity/baselines/`) + Kotlin | 0 diff вне объявленных масок; текст-AA — только зафиксированный порог D7 |
| Animation parity | Compose `mainClock` keyframe-тесты + device-записи (`artifacts/visual_parity/motion/`) | duration/easing/delay/жесты/прерывания/reduce-motion — как в RN-референсе D8; необъяснённые отличия — fail |
| TS-free Android | CI-скан: исходники `apps/mobile/android`; Gradle dependency graph; merged assets/APK | 0 `.ts/.tsx/.js`, 0 expo/react-native/hermes/.jsbundle, 0 Node в Android-сборке |
| FFI/bridge | `cargo test -p flora-client-ffi -p flora-client-bridge-contracts`; Kotlin DTO fixture tests | green/red fixtures, layout/limits |
| Rust cross-build | `pwsh ./apps/mobile/scripts/build_flora_client_ffi_android.ps1` | `.so` для arm64-v8a/armeabi-v7a/x86_64 |
| Perf | Baseline Profile/Macrobenchmark + device; `budgets.md` | cold ≤2.5 s, first interactive ≤3.0 s, INP ≤200 ms, memory ≤200 MB, AAB ≤40 MB |
| Security | review + tests (secrets/logs/bridge/deep links/FFI) | 0 утечек токенов/ключей/plaintext |

Устройства conformance: SM-S931B 360×780 dp (k=5), 320-wide (k=5), tablet 800-wide (k=6); font scale 100%/200%; локали en/ru/ar (RTL); темы dark/light/flora.

---

## 8. Риски и решения

| Риск | Последствие | Митигация |
| --- | --- | --- |
| FFI не имеет session/auth/API-контракта | Kotlin-экраны нельзя подключить к реальным данным без токенов в UI | D1 + P0-1 (bridge v15 + Kotlin codegen + host-callback TokenStore/DPoP/HTTP); блокирует P2+ |
| Текущие layout-деревья неполны | Нельзя доказать «ровно по сетке» и отсутствие расхождений | P0-2: полные деревья 30 surface + nudge ledger + generated accessors |
| RN-элементы вне fine-сетки | Конфликт «паритет vs сетка» | Правило §4.4: snap к клетке; nudge только через ledger; необъяснённый diff = fail |
| Анимации переписаны «по памяти»/заменены дефолтами Compose | Потеря визуального характера, расхождение с текущим приложением | D8 + §4.8: каталог motion, записи эталонов в P0-2, keyframe-тесты `mainClock`, device-сравнение, порт формул `settleEnergetic`/pager snap |
| RN-базлайны потеряны после удаления Expo | Нечем доказать visual parity | P0-2/D7: снять базлайны в `artifacts/visual_parity/baselines/` до любых удалений |
| Compose cold start/INP хуже RN | Провал M1/M2 бюджетов | Baseline Profiles, ленивые модули/инициализация, R8, замеры на `mobile-ref`/`mobile-low-end` |
| Токены/ключи в Kotlin-слое | Нарушение security-модели | Только FFI/host glue; DTO/логи без секретов; security review и тесты |
| JNI/FFI `.so` и ABI drift | Сбои на устройстве/разных ABI | CMake+JNI layout-тест, C header parity, cross-build артефактов в CI |
| Push/APK updater на устройстве | Сломанные уведомления/обновления | Device-тесты permission/background/package-installer; сохранить allowlist/SHA binding/signing |
| Cache/plaintext (chat/decrypt) | Утечки/расхождение с безопасностью | Повторить текущие правила хранения, не расширять plaintext; wipe/clear по session end |
| iOS остаётся Expo; TS остаётся в общем дереве для iOS/web | Нельзя удалить весь TS из репо сразу | Android = 0 TS уже на P7; iOS/web — отдельные треки; контракты Rust/schema → Kotlin/Swift, TS не SoT; iOS-TS удаляется после Swift-перехода |
| Дрейф TS/JS обратно в Android | Возврат второго runtime | D1/§3.7: CI-скан Android-графа/APK и исходников; запрет новых TS для mobile; `ts_allowlist` только вниз |
| «Host glue ≤500 строк/30KB» трактуется как весь UI | Нереалистичный бюджет | D2: граница — только FFI host glue (JNI + callbacks), Compose UI не входит; CI измеряет и фиксирует |
| Экранные дубли route-групп | Потеря/дублирование маршрутов | Единый route id = surface id; inventory 47/47 и coverage-гейт |

---

## 9. Принятые решения (D1–D7)

| ID | Решение | Почему так лучше | Проверка |
| --- | --- | --- | --- |
| **D1** | Core владеет токенами/refresh; additive ABI v2 + bridge schema v15: `session.*`, `api.request/response`, `api.upload/download`. Host callbacks (JNI, не bridge events): HTTP executor, TokenStore (Keystore), DPoP signer, state seal. Токены/ключи не в bridge DTO/UI/логах. | Убирает TS-клиент и второй token lifecycle; соответствует ADR-22/[token_lifecycle.md](../security/token_lifecycle.md); один transport-контур для Kotlin. | P0-1 schema/fixtures/Kotlin codegen/drift; `cargo test -p flora-client-ffi -p flora-client-bridge-contracts`; security review token-free DTO. |
| **D2** | Бюджет «host glue ≤500 строк / ≤30 KB» — только на ручную FFI-обвязку: JNI-шим, host callbacks (HTTP/TokenStore/DPoP/state seal) и тонкие Kotlin-адаптеры. Сгенерированные DTO и Compose UI не входят. | Бюджет из [budgets.md](../perf/budgets.md) осмыслен как защита тонкой прослойки, а не запрет на UI-код; иначе цель недостижима. | CI-отчёт по строкам/байтам host glue; превышение — только ADR-исключение. |
| **D3** | `settings` делится на 8 surface (`settings`, `settings_account`, `settings_customization`, `settings_feed`, `settings_notifications`, `settings_privacy`, `settings_security`, `settings_updates`), каждая со своим layout и записью в `surfaces.json`. Inventory 47/47 не меняется; всего 30 surface. | Разные экраны требуют разных деревьев боксов; один общий layout не доказывает паритет. | `trellis:coverage --strict`; 47/47 inventory; 30/30 surface. |
| **D4** | Палитры `dark`/`light`/`flora` → `design/colors.json` (`themes`); генератор `flora-tokens` эмитит все три палитры в `design_tokens.kt` (и CSS-переменные). TS-зеркала — переходные, drift-тест от JSON. | Один machine SoT, нет ручных цветов в Kotlin/TS; TS не остаётся владельцем темы. | `cargo test -p flora-tokens`; drift; запрет цветовых литералов. |
| **D5** | Обязательны `en`/`ru`/`ar`; строки mobile → `i18n/<locale>/mobile.json` (namespace `mobile.*`), текущая `ru`-копия exact-string; Kotlin MF1 formatter с parity к Rust; missing key/plural/placeholder mismatch — build failure. | Убираем строки из TSX и даём RTL/локали-паритет с первого дня. | i18n parity-тесты; exact-string; visual parity RTL/200% font. |
| **D6** | Один `:app` модуль, без второго flavor: debug — `social.flora.mobile.dev` с `applicationIdSuffix ".dev"`, Compose-шелл в `src/debug` + Expo launcher до P7; P7 — launcher на Compose, удаление Expo/RN/TS, `versionCode` +1, тот же signing key; rollback — сборка прежнего UI с большим `versionCode`. | Один manifest/route inventory/APK-канал; проверенная схема сосуществования; обновления не ломаются. | Release manifest/APK scan; device-тест updater/канала; versionCode monotonic. |
| **D7** | RN-базлайны снимаются в P0-2 в `artifacts/visual_parity/baselines/mobile/...` + `manifest.json` (SHA-256, маски). Маски — объявленные динамические регионы + системные бары. Критерий: 0 edge mismatch; 0 pixel diff вне масок; для текстовой AA — только зафиксированный в `visual_parity.md` порог в bounding box (переносы/ellipsis/line-height/baseline/боксы — точно). Осознанный snap/nudge — только с layout+nudges+baseline в одном изменении. | Позволяет требовать «0 расхождений» проверяемо, не на глаз; не маскирует реальные сдвиги. | `trellis:conformance`; visual parity harness (Roborazzi/Paparazzi + device-run). |
| **D8** | Текущее Expo/RN-приложение — единственный референс визуального дизайна **и анимаций**. В P0-2 снимаются motion-каталог и записи эталонов (`artifacts/visual_parity/motion/`): тайминги, easing, delay, последовательности, interruption/cancel, жесты/velocity, reduce-motion. Compose воспроизводит 1:1; сеточный snap меняет только геометрию, не движение. | Пользовательскую идентичность задаёт живое приложение, а не абстрактная спека; дефолтные Compose-анимации её ломают. | Animation parity gate §4.8: keyframe-тесты `mainClock`, порт формул settle/pager, device-записи, reduce-motion; fail на необъяснённых отличиях. |

Совокупный эффект для TS: D1 убирает TS API/сессию, D4/D5 — TS как владельца токенов/строк, D6 — Expo/RN/JS из Android-артефакта и сборки, D8 — TS-приложение остаётся только как снятый референс (скриншоты, motion-записи, каталоги), не как runtime. Android = 0 TS; оставшийся TS в общем дереве — только iOS Expo до Swift-трека и web до Leptos-перехода, и он не является SoT для mobile (контракты — Rust/schema → Kotlin/Swift).

---

## 10. Non-goals

- iOS/SwiftUI-миграция, изменения Swift-модулей (до неё iOS остаётся Expo/TS; Android-артефакт его не использует).
- Web/gov Leptos и любые изменения web-клиентов (TS web остаётся до отдельного Leptos-перехода).
- Изменение backend/API, FSCP wire или серверных контрактов (кроме additive bridge/FFI-поверхности для native).
- Новый дизайн, новые анимации или продуктовые фичи; единственная разрешённая визуальная правка — сеточный snap с записью в nudge ledger; поведение движения — 1:1 как в текущем Expo/RN-приложении (D8).
- WebView/Tauri/wasm-UI на Android.

---

## Model routing

Дата маршрутизации: 2026-12-24. Источник слэгов: `list_agents_and_models` (нативный Zed Agent).
Директива пользователя: все сабагенты работают на модели оркестратора `opencode/go/deepseek-v4.1-flash`; тиры роутера не применяются. Маршрутизация фазы P0; фазы P1–P7 маршрутизируются после закрытия gate P0.

| # | Part | Scope | Depends on | Wave | Model (slug) | Thinking | Rationale |
|---|------|-------|------------|------|--------------|----------|-----------|
| 0 | Orchestrator (P0) | весь план | — | — | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя: оркестратор и сабагенты на одной модели |
| 1 | P0-2 D4: themes в `design/colors.json` + генерация палитр в `design_tokens.kt` | `design/colors.json`, `design/readme.md`, `libs/flora_tokens/**` | — | 1 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; самодостаточный SoT→генератор→drift |
| 2 | P0-1: bridge schema v15 + ABI v2 (контракт, DTO, фикстуры, handshake N/N−1) | `artifacts/contracts/bridge/**`, `flora_client_bridge_contracts/**`, `flora_contracts_schema/**`, `flora_client_ffi` (ABI/handshake), `documents/security/ffi_abi.md` | — | 1 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; Tier A по риску (контракт + auth-поверхность) |
| 3 | P0-3: native Gradle skeleton + `core/design` + `core/ui` + debug Compose shell | `apps/mobile/android/**` (кроме `modules/**`) | — | 1 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; фундамент сборки/тестов Kotlin |
| 4 | P0-1: Kotlin DTO codegen из bridge schema + drift/fixture tests | `flora_contracts_schema/**`, `apps/mobile/android/core/ffi/src/generated/**`, `apps/mobile/android/core/ffi/build.gradle`, `core/ffi/src/test/**` | 2, 3 | 2 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; зависит от v15 и модуля `:core:ffi` |
| 5 | P0-2 D3: полные layout-деревья 30 surface + typed cell accessors | `design/layout/mobile/**`, `design/layout/surfaces.json`, `design/layout/nudges.json`, `libs/flora_tokens/src/trellis*.rs`, `libs/flora_tokens/generated/trellis.*`, `libs/flora_tokens/tests/trellis*.rs` | — | 2 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; зона развязана с другими частями волны 2 |
| 6 | P0-1: core `session.*` / `api.*` FFI + host callbacks | `products/flora_client/crates/flora_client_native/**`, `products/flora_client/crates/flora_client_ffi/**`, `products/flora_client/crates/flora_client_http/**` | 2 | 2 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; Tier A по риску (auth/секреты) |
| 7 | P0-2 D5: mobile i18n каталоги en/ru/ar + parity | `i18n/**`, `libs/flora_tokens/src/i18n.rs`, `libs/flora_tokens/generated/i18n_keys.*`, `libs/flora_tokens/tests/parity.rs` | — | 3 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; после части 5, чтобы не было гонки генератора |
| 8 | P0-3: `core/ffi` Kotlin client + `core/platform` + handshake в debug shell | `apps/mobile/android/core/ffi/src/main/**`, `core/platform/**`, `apps/mobile/android/app/src/debug/**` | 3, 4 | 3 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; зависит от DTO codegen и skeleton |
| 9 | P0-3: CI Android gates + TS-free scanner + host glue report | `.github/workflows/**`, `tools/**`, `apps/mobile/scripts/**` | 3 | 3 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; механическая обвязка вокруг готового skeleton |
| 10 | P0-4: measurement harness smoke (устройство) | `tools/trellis/**`, debug shell extras | 3, 8 + устройство | 4 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; требует устройства (пользователь подключит позже) |
| 11 | P0-2 D7/D8: `visual_parity.md` + RN-базлайны и motion-референс | `documents/design/visual_parity.md`, `artifacts/visual_parity/**` | Expo-сборка на устройстве | 4 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; требует устройства/эмулятора с Expo |

Итого 11 частей P0. Все на `opencode/go/deepseek-v4.1-flash` (директива пользователя), экономия на тирах не рассчитывается. Критический путь: 2 → 6 (FFI core) и 3 → 4 → 8 (Kotlin FFI); части 5 и 7 параллельны. Части 10–11 требуют устройства/эмулятора.

### P3 delta — 2026-12-25 (после закрытия P0)

Маршрутизация дельты P3: директива пользователя сохранена — все сабагенты `opencode/go/deepseek-v4.1-flash`, thinking default; тиры не применяются. Сабагенты запускаются последовательно (один в волне), пока сохраняется риск отмены параллельных запусков.

| # | Part | Scope | Depends on | Wave | Model (slug) | Thinking | Rationale |
|---|------|-------|------------|------|--------------|----------|-----------|
| 12 | P3-1a `feed` main: `FeedScreen` + `PostCard` + `FeedApi` + fixture (header/tabs/list/card; без overlay/compose) | `apps/mobile/android/app/src/debug/.../feature/feed/**`, wiring `FloraRuntime`/`FloraShellFixture`, tests, i18n | P2, P3 primitives | 8 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; вертикальный срез поверхности с валидными RN-базлайнами (`after_scroll`, `default/flora|light`) |
| 13 | P3-1b `feed` overlays: `menu_sheet`, `lightbox`, post more menu, edit sheet, comments | `feature/feed/**` | 12 | 9 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; продолжает зону `feature/feed`, зависит от `PostCard` |
| 14 | P3-1c `feed_compose`: compose + drafts + attach/emoji | `feature/feed/**` | 12 | 10 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; переиспользует модель/фикстуру постов |
| 15 | P3-4a `profile`: свой/чужой профиль + `bio_modal` (переиспользует `PostCard` из 12) | `feature/profile/**` | 12 | 11 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; валидные базлайны `profile/default`, `profile/bio_modal`, `profile_username/default` |
| 16 | P3-2 `communities`: хаб/own, `community`, `community_settings` (создание, аватар/участники/приватность) | `feature/communities/**` | 12 | 12 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; зона `feature/communities`, переиспользует `PostCard`/`FeedLightboxOverlay` из 12–13; базлайны `communities`, `community`, `community_settings` |
| 17 | P3-3 `music`: хаб, `music_genre`, `music_subgenre`, `music_artist`, `music_playlist` + mini-player/очередь | `feature/music/**` | 12 | 13 | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; зона `feature/music`; валидные базлайны хаба/жанров, `music_artist`/`music_playlist` — пересъёмка/отметка |
| 18 | P3-5 `settings` ×8: хаб, `settings_account`, `settings_customization`, `settings_feed`, `settings_notifications`, `settings_privacy`, `settings_security`, `settings_updates` | `feature/settings/**` | 12 | 14+ | `opencode/go/deepseek-v4.1-flash` | default | Директива пользователя; зона `feature/settings`; `settings_customization/*` — дефект bulk-съёмки (хаб), пересъёмка/отметка |

---

## Execution log

### Базовая линия (2026-12-24, HEAD 48b2bcf9, ветка `arch`)

Предсуществующие изменения дерева (не наши, не трогать): `M apps/_shared/readme.md`, `M documents/ecosystem/release.md`, `M products/flora_client/crates/flora_client_native/src/fscp_v2_backup.rs`, `M scripts/deploy_flora_social.ps1`, `M tools/slopsquat/lib/names.mjs`, `M tools/ts_loc_baseline.json`, `?? documents/plan/`.

| Гейт | Результат |
|------|-----------|
| `node tools/trellis/cli.mjs --job validate` | ok: 53 layouts, 0 violations |
| `node tools/trellis/cli.mjs --job coverage --strict` | ok: 53/53 (mobile 47 inventory / 23 surfaces) |
| `node tools/trellis/cli.mjs --job drift` | ok |
| `cargo test -p flora-tokens` | ok: 9 unit + 6 parity + 14 trellis + 5 trellis_generate |
| `cargo test -p flora-client-bridge-contracts` | ok: 34 passed |
| `cargo test -p flora-contracts-schema` | ok: 9 unit + 81 integration tests |
| `cargo test -p flora-client-ffi` | ok: 42 passed |
| `cargo fmt --all --check` | ok (exit 0) |
| `pwsh ./tools/validate_architecture_rust.ps1` | ok: 70 crates |
| `./gradlew :app:compileDebugKotlin --offline` (JDK 21 JBR, ANDROID_HOME) | BUILD SUCCESSFUL (1m26s); предсуществующие warnings — только `node_modules/expo/**` |

### Волна 1 — 2026-12-24 (приёмка оркестратора)

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 1 | 1 D4 themes | `opencode/go/deepseek-v4.1-flash` | `16499429-…` canceled (0 записей) → `6dd74b7c-1786-40c0-a479-22fb446f5941` retry | done | `cargo test -p flora-tokens` (9+6+5+14+5), clippy, fmt, trellis drift — pass | `themes` dark/light/flora (32 токена) в `design/colors.json`; `FloraThemePalette`/`FLORA_THEME_PALETTES` в `design_tokens.kt`; `tests/themes.rs` |
| 1 | 2 P0-1 bridge schema v15 + ABI v2 | `opencode/go/deepseek-v4.1-flash` | `2016d4eb-a693-4ba7-8fff-f3e08b643a6f` | done | generate --check / check / cargo test schema+bridge+ffi (36/43 + 9+81) / clippy / fmt / arch — pass | schema v15 (+20 defs, 25 enums, 46 фикстур), `BRIDGE_ABI_VERSION=2`, handshake N/N−1, `ffi_abi.md` §2.4 v15 |
| 1 | 3 P0-3 Gradle skeleton | `opencode/go/deepseek-v4.1-flash` | `95b24f35-406c-4cdc-b740-d93d47cbc90c` | done | `gradlew :core:design:testDebugUnitTest :app:testDebugUnitTest :app:compileDebugKotlin :app:compileReleaseKotlin :app:assembleDebug` (47s) — pass; merged debug manifest `.dev` + `MainActivity` LAUNCHER + `FloraShellActivity`; release без shell — pass; doc-lint / check_path_names — pass | version catalog; `:core:design` (FloraGrid/BoxRect/TrellisBox/FloraColors + 12 тестов); `:core:ui` (FloraTheme/FloraScreenRoot); `:core:ffi`/`:core:platform` скелеты; debug `FloraShellActivity` (`not_found`, extra `flora_shell_screen`, `flora://native-shell`), `applicationIdSuffix ".dev"` |

Решения и расхождения:
- Сабагент 1 отменён при спавне (tree чистый, 0 записей) → перезапущен новым брифом; дублей нет.
- `SessionStateDto` не расширяется (v1 payload неизменен): `accountBlocked`/`upgradeRequired` — закрытые `SessionAuthErrorCode` в результатах `session.*` + тело `api.response`. Принято оркестратором.
- Allowlist заголовков `api.response`: `contentType`, `cacheControl`, `etag`, `requestId`, `retryAfter` (без `location`/`contentDisposition`). Принято.
- `api.request`/`upload`/`download` body — nullable JSON-текст; результат — `BridgeApiResponseDto` (kind-ы закрепит часть 6).
- Генератор `flora_contracts_schema` переформатировал `generated/bridge.rs` целиком (стабильный prettyplease; `generate --check` зелёный).
- `FloraTrellis.Box` пока без `parent`; parent-relative резолв в Compose требует части 5b (после D3-раскладок).
- Workaround `react.newArchEnabled` на `:core`/`:core:*` в корневом `build.gradle` — открытый вопрос для P7-чистки.
- Вне зоны: `apps/mobile/android/libs/ffmpeg-kit-full-gpl.aar` — предсуществующий untracked артефакт (Oct 4), не наш.

### Волна 2 — 2026-12-24 (последовательный запуск из-за стопоров параллельных сабагентов)

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 2 | 4 P0-1 Kotlin DTO codegen | `opencode/go/deepseek-v4.1-flash` | `ae8554db-…` canceled (0 записей) → `5269bc8f-4ce6-4e9a-8f3b-d97d59e60bdb` retry | done | generate --check (24 артефакта), cargo test schema+bridge (9+67, 36), clippy, fmt, gradle `:core:ffi:testDebugUnitTest` (5 тестов) + app compile debug/release — pass | `kotlin.rs` рендерер, `BridgeContracts.kt` (95 DTO/enum, checked-in), `kotlin_codegen.rs` (8), `BridgeContractsTest.kt` (63 фикстуры), serialization plugin + `core/ffi` source sets/зависимости |
| 2 | 5a-A D3 layouts group A (10) | `opencode/go/deepseek-v4.1-flash` | `71b94d8e-2c8f-4d46-8b0c-c779527a5e47` | done | trellis validate (0 нарушений) | 9 файлов переписаны (not_found оставлен под контракт `BoxRectTest`); 17–69 боксов на surface, repeats, overlay/decor, parent-вложенность |
| 2 | 5a-B D3 layouts group B (12) | `opencode/go/deepseek-v4.1-flash` | `c5c23502-1ac0-4df8-ab43-3fd3d5ef15ac` | done | trellis validate (0 нарушений) | 12 файлов переписаны; music/messages/notifications/people/profile/contribute с repeats и overlay |
| 2 | 5a-C D3 settings (8) + surfaces.json | `opencode/go/deepseek-v4.1-flash` | `58a7616a-…` canceled (0 записей) → `9f7208a9-8521-48a9-b52f-e1f66e48d23c` retry | done | validate (60 layouts, 0), coverage --strict (60/60; mobile 30/30; 47/47) — pass; `node --test cli.test.mjs` — 1 устаревшее frozen-ожидание (исправлено оркестратором) | 8 layout settings/*, 7 новых surface в surfaces.json, переназначены 8 mapping-строк |

Интеграция (оркестратор):
- Перегенерированы `libs/flora_tokens/generated/*` (trellis.kt 60 layouts); `trellis/validate` 60/60, `coverage --strict` 60/60, `drift` ok.
- Обновлены frozen-ожидания под D3: `tools/trellis/cli.test.mjs` (mobile 23→30, total 53→60; 15/15 pass) и `libs/flora_tokens/tests/trellis.rs` (53→60 layouts, mobile 30 индексов, surfaces 60; `cargo test -p flora-tokens` green).
- **Найденная проблема (красный Gradle):** сгенерированный `FloraTrellis.<clinit>` превысил лимит метода JVM 64KB (`MethodTooLargeException`) после расширения раскладок → `:core:design:compileDebugKotlin` FAILED. Решение — часть 5b (чанкинг списков боксов, `parent` в `Box`, typed per-surface accessors + parent-relative резолв в `core:design`).
- Параллельные запуски сабагентов на одной модели периодически стопорятся (волна 1: 1 из 3; волна 2: 2 из 4); одиночные/повторные запуски доходят. Дальше — по одному сабагенту.
| 2 | 5b trellis.kt чанкинг + parent + typed accessors | `opencode/go/deepseek-v4.1-flash` | `7470709b-abed-44ef-abed-c4192a676ad3` | done | `cargo test -p flora-tokens` (9+6+5+14+7), clippy, fmt, trellis validate/coverage/drift, Gradle `:core:design/ui/ffi:testDebugUnitTest :app:testDebugUnitTest :app:compileDebugKotlin :app:compileReleaseKotlin :app:assembleDebug` (3m49s) — pass | `trellis.kt` 23 чанка × ≤64 бокса, `parent: String?` в Box, typed accessors `FloraTrellis.<Platform>.<Surface>.<box>` с dedup/keyword-экранированием; `core/design` резолвит parent-цепочку и repeat-шаблон; 17 тестов в `core/design` |

### Волна 3 (последовательные одиночные запуски)

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 3 | 8a `core/ffi` Kotlin-клиент | `opencode/go/deepseek-v4.1-flash` | `ac72ff71-6c04-4222-99ed-2446c72fb8ac` | done | Gradle `:core:ffi:testDebugUnitTest` (34), `:core:ffi:assembleDebug` (JNI-шим + `.so` × 3 ABI), `:app:compileDebugKotlin/Release` — pass; `cargo fmt` ok | JNI/CMake (`social/flora/ffi/FloraClientFfiNative`), `FfiAbi` + parity-тест против C header/Rust-констант, `FfiFrames`/`FfiPoller`/`FfiClient`, handshake (strict DTO v15) с корреляцией requestId и `HandshakeOutcome`; 0 Compose-зависимостей |
| 3 | 8b `core/platform` + debug handshake | `opencode/go/deepseek-v4.1-flash` | `f902cd81-1f9d-44bd-a08f-32d4b07be2d1` | done | Gradle `:core:platform:testDebugUnitTest` (6), `:core:ffi` (34), `:core:design` (17), `:app:testDebugUnitTest` (7), debug/release compile, `:app:assembleDebug` — pass | `AndroidStateStore` (Keystore AES-256-GCM, alias `flora_v2_state_aes_v1`), `FloraDpop` (alias `social.flora.dpop.v1`, StrongBox→fallback), debug shell `FloraShellFfi` + `LaunchedEffect`/`DisposableEffect` (subscribe→handshake→статус в `link`), строки статусов |
| 3 | 8c JNI-шим rename | `opencode/go/deepseek-v4.1-flash` | `eb589708-5095-4c1c-b934-5bd933cd9af0` | done | Gradle gate — pass; APK: `libflora_client_ffi.so` + `libflora_client_ffi_jni.so` (Expo) + `libflora_ffi_jni.so` (`core:ffi`) на ABI; AAR `core:ffi`: `libflora_ffi_jni.so` + `libflora_client_ffi.so` × 3 ABI | Шим `core:ffi` → `flora_ffi_jni`; из `pickFirsts` убран `libflora_client_ffi_jni.so` (коллизия ломала бы JNI-регистрацию одного из классов в debug) |

Итоговое состояние после волн 1–3 (всё проверено оркестратором):
- Rust: `cargo test -p flora-tokens` (9+6+5+14+7) green; `cargo test -p flora-contracts-schema -p flora-client-bridge-contracts -p flora-client-ffi` (9+67, 36, 43) green; `generate --check` 24 артефакта; fmt/clippy/architecture validator green.
- Trellis: validate 60/60 layouts 0 violations; coverage 60/60 (mobile 30/30); drift ok.
- Gradle: `:core:design:testDebugUnitTest` 17, `:core:ffi:testDebugUnitTest` 34, `:core:platform:testDebugUnitTest` 6, `:app:testDebugUnitTest` 7; `:app:compileDebugKotlin`, `:app:compileReleaseKotlin`, `:app:assembleDebug` green; debug manifest `.dev` + MainActivity LAUNCHER + FloraShellActivity; release без shell/Compose.
- Открытые части P0: 6a/6b — runtime `session.*`/`api.*` + host-call boundary в `flora-client-ffi`/`flora-client-native`; 7 — извлечение mobile-строк в `i18n/<locale>/mobile.json` (D5); 9 — CI Android/TS-free/отчёт host glue (D2); 10–11 — device-гейты (P0-4 smoke, D7/D8 базлайны/motion) — требуют устройства/эмулятора с Expo.

### Волна 4 — 2026-12-24 (закрытие P0: части 6a, 6b, 7, 9, 10, 11)

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 4 | 6a P0-1 Rust runtime `session.*`/`api.*` + host services | `opencode/go/deepseek-v4.1-flash` | `e46309a0-5b2c-4b22-a2b6-744c1c123105` | done | `cargo test -p flora-client-ffi` 69; `--features fcs2` 110; schema+bridge 36+9+6+3+10+6; clippy; fmt; arch validator 70 crates — pass | kind-ы: команды 30–43, события 25/26, `FFI_HOST_ERROR=-13`; `host_services.rs` (C callbacks: http_execute/http_transfer/dpop_sign/token_load/store/clear), `session.rs` (все auth-шаги, atomic verification/reset/completion-токены в ядре, refresh single-flight, closed error mapping), `api_proxy.rs` (Bearer+DPoP, proactive refresh за 120 s, 401-retry, allowlist headers, upload/download через host transfer); `ffi_abi.md` §2.5 |
| 4 | 6b P0-1 JNI host-call boundary + Kotlin client/platform | `opencode/go/deepseek-v4.1-flash` | `6a484918-a1fd-45f5-9f9d-a035b508a09e` | done | Gradle `:core:ffi:testDebugUnitTest` 55, `:core:platform:testDebugUnitTest` 22, `:app:compileDebugKotlin/ReleaseKotlin`, `:core:ffi:assembleDebug` (JNI shim × 3 ABI) — pass | JNI-трамплины `flora_client_ffi_jni.c`; `FfiHostServices`/`FloraClientFfiNative.configureHostServices`; `FfiClient` typed `session.*`/`api.*` + события 25/26 + timeout/cancel; `AndroidHostServices` (HttpURLConnection, sandbox transfer, DPoP sign, `registerSandboxFile`), `DpopProof` (RFC 9449 ES256 + normalizeHtu), `AndroidTokenStore` (Keystore AES-GCM alias `flora_v2_session_tokens_v1`, fail-closed) |
| 4 | 7 P0-2 D5 i18n mobile + Kotlin MF1 | `opencode/go/deepseek-v4.1-flash` | `d2c7a796-405c-4475-8937-dba9b71cfb03` | done | `cargo test -p flora-tokens -p flora-ui` (9+6+5+14+7; gate 4; mf1 13; parity fixture 1); `:core:ui:testDebugUnitTest` 7; app compile — pass | `i18n/{en,ru,ar}/mobile.json` 412 ключей × 3; `parity_samples.json` 68 кейсов (Rust→fixture→Kotlin); генератор читает все `i18n/<locale>/*.json`, `i18n_keys.*` 683 ключа; `FloraI18n` в `core/ui` (MF1, ru→en, RTL, CLDR plural/ordinal, ошибки на missing key/placeholder) |
| 4 | 9 P0-3 CI Android gates + TS-free + host glue | `opencode/go/deepseek-v4.1-flash` | `3235e79a-62a0-4c33-a610-9d0e54314ef1` | done | `node --test tools/{check_android_ts_free,android_host_glue_report}.test.mjs` 26; `check_android_ts_free` ok; `native-bridge-allowlist` ok (33+1); `doc_lint`; `check_path_names`; Gradle `:core:*:test`, `:app:test`, `:app:lintDebug`, compile debug/release, assembleDebug — pass | `.github/workflows/ci.yml` jobs `android` + `android-ts-free` (added to required contexts script); `tools/check_android_ts_free.mjs` + baseline 113 записей (strict ожидает 0 в P7); `tools/android_host_glue_report.mjs` (факт 13 файлов / 3499 строк / 3200 non-empty / 130588 B) + `tools/android_host_glue_exception.json` (ratchet-ceiling, превышение бюджета 500/30 KB требует ADR-подтверждения); `.c` в `native-bridge-allowlist` (+21 путей); lint-fix manifest/styles |
| 4 | 10 P0-4 device conformance smoke | оркестратор | — | done | `measure_android.mjs` (RFCY11L8FDL, `not_found`, k=5) → `trellis conformance: mobile / not_found k=5: 0 mismatch(es)` | debug Compose shell с реальным FFI handshake; 3 бокса в frame |
| 4 | 11 P0-2 D7/D8 RN baselines + motion | оркестратор (сабагент `3dad2ba4` canceled после частичного снятия; локальный bounded-скрипт) | — | done | `capture_rn_motion.mjs` 3 записи; `build_baseline_manifest.mjs` 47 PNG+XML, 23/30 surface; `doc_lint`; `check_path_names` | `documents/design/visual_parity.md`; `artifacts/visual_parity/{baselines,motion}/manifest.json`; сняты 3 темы, 100/200% шрифт, 16 состояний; motion: `tab_switch`, `settings_pager`, `chat_open` + ключевые кадры; не снято 7 surface (auth без logout, upgrade_required/not_found/music_artist/music_playlist — причины в манифесте) |

Решения и отклонения волны 4:
- **Правило против застревания сабагентов** добавлено в `agents.md` (раздел «Сабагенты и длительные задачи (Zed) — без застревания») и `documents/zed.md`: обязательный `timeout_ms` + неинтерактивные флаги, ограниченные adb/screenrecord-вызовы, лимит 2 попытки на шаг, запрет ожидания approval, один ретрай после `User canceled`, затем локальное выполнение. D7/D8 device-сценарий выполнен bounded-скриптами с таймаутами вместо ручного цикла сабагента.
- P0-1: `session.*`/`api.*` — асинхронные worker-команды; `session.auth`/`api.response` эмитятся перед `command.completed`; принятый статус и типизированный `rejected` — completion `ok`, ошибки host boundary — `rejected`/`FFI_HOST_ERROR`; пароли/коды/токены не покидают Rust/доверенную JNI-границу. Решение по DPoP: `Bearer` + заголовок `dpop` (как TS/контракт; серверный `enforce_dpop` сейчас выключен — открытый вопрос при включении gate).
- `FFI_HOST_ERROR = -13`; `FFI_ABI_VERSION` остаётся 1, bridge ABI 2, schema v15.
- Для реального `session.*`/`api.*` на устройстве нужна пересборка `.so` (`build_flora_client_ffi_android.ps1`) — переходный путь `modules/flora_client_ffi/android/src/main/jniLibs` до P7.
- D5: ru-строки извлечены скриптом; побайтовая сверка типографики (тире/неразрывные пробелы) по TSX не выполнялась — сверять при переносе экранов.
- D2: host glue фактически 3499 строк / 130588 B (JNI + host callbacks + platform providers), бюджет 500/30 KB превышен в 6.4×/4.25×; зафиксирован ratchet-ceiling и `android_host_glue_exception.json` — требуется ADR-подтверждение (или сокращение при P7-перестройке границы).
- CI: `android` job пока выполняет `npm ci` для transitional Expo Gradle-плагинов; после P7 шаг и baseline-записи удаляются, включается `--strict`. `android`/`android-ts-free` добавлены в `scripts/setup_github_protection.ps1`; удалённый CI-прогон не выполнялся.
- D7/D8: RN-приложение на устройстве оставалось залогиненным; auth-экраны не снимались, чтобы не терять сессию; motion-записи записаны (3), ключевые кадры извлечены ffmpeg.

### Волна 5 — 2026-12-24 (P1–P2 auth visual parity + P3 старт: RN chrome и `contribute`)

| part | status | gate | результат |
|------|--------|------|-----------|
| P2 auth visual parity (`login`, `register`, `complete_profile`, `upgrade_required`, `not_found`) | done | device pixel diff + `trellis conformance` + Gradle tests | 5 экранов: `login/register/complete_profile` — 12 px AA логотипа (`Δ≤129`), `upgrade_required`/`not_found` — 75–77 px AA (`Δ≤11`); conformance 0 mismatch на всех 5 |
| P2 auth RN replica + i18n | done | `cargo test -p flora-tokens -p flora-ui`; Gradle `:app:testDebugUnitTest :core:ui:testDebugUnitTest :core:design:testDebugUnitTest`; `lintDebug` | `AuthComponents`/`AuthScreenLayout`/`AuthScreenScaffold` (RN-flex слой + `TrellisAnchors`), `RnStackHeader` (тень 5 px, сдвиг глифов −1 px), `Ionicons` из RN-шрифта; `mobile.auth.action.forgot_password_label`, `mobile.auth.footer.to_login` (+3 contribute-ключа), 705 ключей × 3 локали |
| P3 старт: RN chrome primitives + `contribute` | done | device pixel diff + conformance 0 mismatch; Gradle tests/lint; `check_android_ts_free`; `check_path_names` | `core/ui`: `RnText.kt` (`rnTextStyle`/`RnSubpixelHintedMotion`), `RnTabIcons` (SVG-пути из RN), `FloraTabBar` (RN геометрия: hairline, 10 dp, 49 dp, icon 25 dp, wrapper 31×28, 5 dp padding, nav inset), `RnTabScreenHeader`, `RnChipTabs` (двухслойный active-лейбл, клип 15 dp, индикатор-капсула), `FloraSurfaceScaffold`, `TrellisAnchors`; `feature/contribute/ContributeScreen`; `contribute`: 711 px AA (`Δ≤40`: иконки tab bar 689, индикатор 22), остальное 0 |

Решения волны 5:
- **RN-слой поверх TrellisFrame**: auth/contribute рисуют RN-flex композицию в full-frame Box, declared боксы остаются пустыми `TrellisAnchors`, выставляемыми ПОСЛЕ RN-слоя — иначе scroll-контейнер скрывает их из UIAutomator, и conformance теряет box id; `AuthScreenScaffold` делегирует в `FloraSurfaceScaffold`.
- **RN subpixel/line-height**: `TextMotion(linearity=FontHinting=2, subpixel=true)` через рефлексию; `Normal` без subpixel, если RN-стиль не задавал font-атрибуты (как `upgrade_required` body), с `subpixel=true` для явно заданного `fontWeight:"400"` (кнопка `contribute`). Trailing-letterSpacing Compose даёт +1 px к ширине — компенсируется `trimTrailingTrackingPx`; мелкий lineHeight (< font metrics) клипуется обёрткой `height(lineHeight)+clipToBounds` + `wrapContentHeight(unbounded)` (RN центрует font metrics в lineHeight); RN рисует активный chip-лейбл двумя слоями (gray под greenLight) — воспроизведено для совпадения AA.
- **RN stack header**: `RnStackHeader` — `surface` фон, 56 dp toolbar, 20 sp Medium, тень 5 px `black alpha 0.1` (RGB 9 на фоне 10), title −1 px по вертикали; back icon 24 dp совпадает.
- **Conformance**: 5 auth + `contribute` — 0 mismatch после reorder anchors. `measure_android` и `conformance` на устройстве занимают ~8 с на surface.
- **Базлайны**: manifest пересобран — 52 входа, 28/30 surface, missing `music_artist`/`music_playlist`; зафиксирован дефект bulk-снятия (часть signed-in состояний подписана не тем экраном, напр. `feed/default/dark/ru/100` = настройки, `settings_customization/*` = хаб); валидны auth-5, `contribute`, `feed/default/flora|light`, `feed/after_scroll*`, `feed/menu_sheet`, `feed/lightbox`; пересъёмка — до соответствующих P3 parity-гейтов.
- **Устройство**: после `adb install` первый запуск `FloraShellActivity` иногда дольше 4.5 с (спиннер session gate): для замеров ставить APK отдельно, затем перезапускать activity без переустановки; всегда `force-stop` перед `am start`.
- **Открытые остатки**: AA иконок `RnTabIcons` в `contribute` 689 px (`Δ≤37`) — разница растеризации `react-native-svg` и Compose ImageVector; AA индикатора 22 px (`Δ≤40`). Текст/типографика/блоки — 0. На P3–P6 — переснять битые signed-in базлайны и продолжить экраны (feed/communities/music/people/profile/notifications/settings-8) на новых примитивах; переключение табов пока без pager-анимации RN.

### Волна 6 — 2026-12-25 (P3 `notifications` + repeat-якоря)

| part | status | gate | результат |
|------|--------|------|-----------|
| P3 `notifications` | done | device pixel diff (`default` + `filter_sheet`) + `trellis conformance` | default: 740 px (`Δ≤56`: tab bar AA 728 + cloud-глиф 12), header/строки/разделители/`Обновлено` — 0; filter_sheet: 8585 px (`Δ≤56`: тень `Δ=1` 6368, рамка/углы `Δ=2–3` ~1900, tab bar AA); conformance 0 mismatch (52 бокса: `notification_row[0..3]` + `notif_icon/body/text/time/action[0..3]`) |
| Repeat-шаблоны с детьми в conformance | done | `node --test tools/trellis/{cli,measure_android}.test.mjs`; device measure | `TrellisAnchors` рендерит `rowCount` по repeat-закону для шаблона и всех потомков со сдвигом строки; `measure_android.mjs` планирует потомков шаблона как `repeat_child` и выдаёт `<id>[row]`; `measure_android.test.mjs` +2 теста (41 pass) |
| `notifications` данные/действия | done | Gradle unit tests (`NotificationsLogicTest` 5) + lint + assemble + release compile | `NotificationsApi` (список/`markRead`/`markAllRead`/`deleteAll` через `api.request`, парсинг array/`items`/PascalCase); `formatNotificationTime` ru-пороги и `SimpleDateFormat("d MMM")`; `isUpdateInstalled` портирован из RN `app_links` (`Android - <version>`, semver + prerelease); debug-фикстура `flora_shell_fixture=notifications` (6 строк, фильтр по категории/поиску, всё read) + `LocalFloraShellFixture`; `FloraShellFixture.fromExtra` тест |
| i18n | done | `cargo test -q -p flora-tokens -p flora-ui` | `mobile.common.close_menu` (ru/en/ar), 720 ключей, parity.rs обновлён, токены перегенерированы |
| Гейты | done | Gradle все модули/lint/release; trellis validate/coverage/drift; TS-free; path names; doc_lint; node tests | все зелёные (cargo tokens: 9+6+5+14+7+67+2+4+13+1+3; Gradle `:app:testDebugUnitTest :app:lintDebug :app:assembleDebug :app:compileReleaseKotlin` + `core:*` tests) |

Решения волны 6:
- **Debug-фикстура как отдельный extra**: `flora_shell_fixture=notifications` включает детерминированные строки RN-базлайна только в debug-сборке и только по явному extra; без extra экран ходит в реальный `/api/auth/notifications` и показывает loading/error/empty. Фикстура не содержит секретов и будет удалена при P7-переносе скринов в `main`.
- **Line box 20 dp**: Compose с `lineHeight=20sp` и `includeFontPadding=true` даёт высоту 121 px на 2 строки и глифы +2 px; для точного RN-паритета `RnRowText` фиксирует высоту `lineCount × 20 dp` через `onTextLayout` и сдвигает глифы на `-2 px` (`Обновлено` — `-1 px`). `includeFontPadding=false` не подходит (срезает 7 px и поднимает глифы на 4 px).
- **Меню фильтра**: Popup-окно с `fillMaxWidth` давало ширину во весь экран и клиппинг позиции; заменено на overlay в корневом `Box` экрана (backdrop transparent `Закрыть меню`, меню `IntrinsicSize.Max + min 220 dp`, offset по `boundsInRoot` триггера + 8 dp). Тень 16 dp совпадает с RN elevation (кроме отсутствующего верхнего ambient-ореола `Δ=1`); рамка рисуется тремя вложенными round-rect (outer 1/3 над тенью, inner 2/3 над surface, внутренний surface) — совпадает с RN по внутренним пикселям, расхождение `Δ≤3` только на 1 px внешнего контура/углах.
- **Кнопка `Обновить`**: `isUpdateInstalled` для всех app_update строк фикстуры true (0.16.0-alpha ≥ 0.15.0-alpha), поэтому видим `Обновлено`; обработчик нажатия `Обновить` пока no-op — APK updater подключается в P5.
- **Открытые остатки**: AA tab bar 728 px (`Δ≤56`, общий для всех экранов с `FloraTabBar`); cloud-глиф 12 px (`Δ≤35`); в `filter_sheet` — квантование тени/рамки (визуально ≤3/255). P3 продолжается: `people`, `profile`, `feed`, `communities`, `music`, `settings` (8), затем P4 messages/FSCP, P5–P7.

### Волна 7 — 2026-12-25 (P3 `people`)

| part | status | gate | результат |
|------|--------|------|-----------|
| P3 `people` | done | device pixel diff + `trellis conformance` | `people/default`: 513 px вне аватаров (`Δ≤56`: AA tab bar 489, кончики индикатора 24), header/табы/строки/текст/разделители/кнопки/фон — 0; conformance 0 mismatch (76 боксов: `person_row[0..4]` + потомки, `search_person_row[0..4]` + потомки). Аватары (`dynamic_content` D7): инициалы строк 2–6 — 0, AA края круга `Δ≤11`; строка 1 — фото из RN-базлайна (в фикстуре «АЛ») |
| `people` данные/действия | done | Gradle unit tests (`PeopleLogicTest` 4) + lint + assemble + release compile | `PeopleApi` (`recommended`/`search`/`followers`/`following`/`follow`/`unfollow` + `myUsername` через `/api/auth/me`), парсер array/`items`/PascalCase/`fallbackFollowing`; `profileInitials`, `formatFollowers` (ru-RU группировка); debug-фикстура `flora_shell_fixture=people` (6 строк RN-базлайна); табы/поиск/follow toggle/empty состояния проверены на устройстве |
| RN chip strip | done | `contribute` pixel diff без регрессии (711 px) | `RnChipTabs` → RN `FloraTabChipStrip`: горизонтальный скролл, 15 dp боковые отступы, 15 dp edge fades при переполнении, индикатор-капсула 2 dp в выбранном табе |
| i18n | done | `cargo test -q -p flora-tokens -p flora-ui` | `mobile.people.{followers,loading,follow_error,empty_followers}` (ru/en/ar), 724 ключа, parity.rs обновлён, токены перегенерированы |
| Гейты | done | Gradle все модули/lint/assemble/release; trellis validate/coverage/drift; TS-free; path names; doc_lint; node tests | все зелёные (cargo tokens/ui; Gradle `:app:testDebugUnitTest :app:lintDebug :app:assembleDebug :app:compileReleaseKotlin` + `core:*` tests; trellis 60/60; node tests 41) |

Решения волны 7:
- **Аватары — динамический контент (D7)**: фото профиля в RN-базлайне не воспроизводится в фикстуре; круг/кольцо/инициалы воспроизведены попиксельно (ровно `#303132`, кольцо 1 dp `overlay(0.08)` с 0.5 px inset как в RN-растеризации; центрирование по integer-pixel правилу Yoga `floor((box − textWidth)/2)` с шириной из `getLineRight`, без trailing tracking).
- **Строки 102 dp + 1 dp разделитель**: geometry RN (`paddingTop 29`, `paddingBottom 28`, avatar 45, gap 15, body gap 5, nameLine gap 10); строки `RnRowText` 15/20 Light с точным line box и сдвигом −2 px; trailing-кнопка 34 dp с `fillMaxHeight + padding 29/28` (а не center без паддингов — даёт точные 34.5 dp от верха строки).
- **Chip strip**: индикатор внутри таба через `matchParentSize` (в horizontalScroll `fillMaxWidth` в wrap-content Box схлопывается в 0); edge fades рисуются поверх скролла градиентом `bg` ↔ `bg alpha 0`. AA кончиков капсулы 24 px (`Δ≤56`) — RN `scaleX` трансформ 120 dp капсулы, принято как AA-класс (как 22 px в `contribute`).
- **Строки людей**: ru-строка «N подписчиков» (жёстко ru в RN) вынесена в i18n с ru-exact и переводами en/ar; «Загрузка людей…» и ошибка подписки — новые ключи; для en/ar это осознанное исправление RN-хардкода без изменения ru-пикселей.
- **Открытые остатки**: загрузка фото аватаров (FRI/сеть) и presence-точка — в P4; переход на профиль ведёт на placeholder `PROFILE_USERNAME` (профиль ещё не портирован); pull-to-refresh списка не реализован. P3 продолжается: `profile`, `feed`, `communities`, `music`, `settings` (8), затем P4 messages/FSCP, P5–P7.

**Gate P0:** закрыт (2026-12-24): schema/codegen/DTO зелёные; layout SoT 60/60 (mobile 30/30, inventory 47/47); темы/строки зафиксированы; RN-базлайны и motion-референс сняты; native skeleton + FFI handshake (реальный на устройстве) + CI-гейты и TS-free сканер зелёные. Открытые вопросы, перенесённые в P1–P7: пересборка `.so` в CI/локально после Rust-изменений; D2-исключение; P7-очистка Expo/npm/baseline; сверка типографики ru-строк при портировании экранов.

### Волна 8 — 2026-12-25 (P3-1a `feed` main: FeedScreen + PostCard)

Базовая линия перед волной (после волны 7 + debug-extra `flora_shell_theme`): `:app:testDebugUnitTest` 52/52, `:app:assembleDebug` green; `people` conformance 0, diff 513 px вне аватаров; `contribute` 711 px; trellis validate 60/60 / coverage 60/60 / drift ok; cargo tokens+ui green.
Маршрутизация: part 12 → `opencode/go/deepseek-v4.1-flash` (директива пользователя), волна 8.
Оркестраторская проводка перед волной: debug-extra `flora_shell_theme=dark|light|flora` в `FloraShellActivity`/`FloraShellRouting` (+тест) для съёмки в темах flora/light; helper-скрипты `tmp_build.py`/`tmp_adb.py`/`tmp_diff.py` для сабагента (удаляются после волны).

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 8 | 12 (P3-1a `feed` main) | `opencode/go/deepseek-v4.1-flash` | `a2ef8c96-1837-4d49-a54a-0b31316089a9` | done | Gradle all green (app 62, core:ui 42, lintDebug/assembleDebug/compileReleaseKotlin); cargo tokens+ui green (727 keys); trellis validate 60/60, coverage 60/60, drift ok; conformance `feed` 0 mismatch (58 боксов); node tests 41; ts-free, path-names, doc_lint ok | `feature/feed`: `FeedScreen.kt` (header/табы/список/empty), `PostCard.kt` (текст 15/25.5 dp, line box 77 px), `FeedIcons.kt` (RN SVG heart/comment/repost), `FeedApi.kt` (`/api/auth/feed` + search, парсер, compact count/relative time/truncate), `FeedModels.kt`, `FeedFixture.kt` (`feed`/`feed_scrolled`, калиброванный scroll offset); fixture `Feed`/`FeedScrolled`; i18n +3 ключа (`collapse_a11y`, `expand_a11y`, `post_more.menu`); `FeedLogicTest` 10 |

Приёмка оркестратора (повторный прогон гейтов и замеров): pixel diff вне dynamic-зон (аватары+media, D7): `default/flora` **1345 px** (AA action-иконок 736 `Δ≤61`, AA tab bar 505 `Δ≤33`, точки ⋮ 92 `Δ≤29`, кончики индикатора 12 `Δ≤49`), `default/light` **5176 px** (те же классы + квантование hairline 1 dp 3240 `Δ=1`, AA action-иконок 1034 `Δ≤58`, tab bar 794 `Δ≤29`), `after_scroll/dark` **1974 px** (action-иконки 1067 `Δ≤61`, tab bar 715 `Δ≤37`, точки 192 `Δ≤33`); header/табы/текст/даты/разделители/фон — 0. Dynamic-зоны исключены: 44804 / 44832 / 52642 px (фото/медиа не воспроизводятся в фикстуре).

Решения волны 8:
- **Fixture-состояния feed**: `feed` — header раскрыт (как `feed/default/flora|light`), `feed_scrolled` — header скрыт, контент сдвинут на 347 px вверх (как `feed/after_scroll/dark`); начальный offset LazyColumn (192 dp / 307.67 dp) откалиброван под координаты базлайнов. Реальный путь без фикстуры тянет `/api/auth/feed` через `FeedApi`; header схлопывается от scroll-offset (translationY).
- **Тёмная тема с базлайном**: валидного несхлопнутого dark-базлайна feed нет (`feed/default/dark/ru/100` — дефект подписи, экран настроек), поэтому dark-паритет проверяется на `after_scroll` через `feed_scrolled`, а раскрытый header — на `default/flora|light`; для этого добавлен debug-extra `flora_shell_theme=dark|light|flora` (оркестраторская проводка, +тест), всегда передавать явно (runtime-состояние живёт в процессе).
- **AA-классы**: action-иконки поста — RN custom SVG vs Compose ImageVector (тот же класс `icon_svg_aa`, `Δ≤61`, что и tab bar `Δ≤37`); точки ⋮ и кончики индикатора — AA; в light-теме hairline `FloraTabBar` даёт квантование `Δ=1` на 3240 px (core `FloraTabBar` palette rounding, не лечится в `feature/feed`; зафиксировано как quantization-остаток).
- **D7 dynamic**: аватары и media — placeholders/инициалы в фикстуре (media 260×260 dp), реальный FRC-декод и фото — P5-2/P4; post-карточка: community-посты без @handle (как RN `feedPostAuthor`), личные — с @handle и `profileInitials` (покрыто тестами).
- **Отложено в part 13/14/15**: overlays (`menu_sheet`, `lightbox`, post more menu, edit sheet, comments), handlers поиска/создания/лайка/репоста/комментария + пагинация/pull-to-refresh → part 13; `feed_compose` → part 14; `profile` → part 15.

### Волна 9 — 2026-12-25 (P3-1b `feed` overlays: drawer/menu_sheet, lightbox, after_scroll_media, меню поста, edit sheet, комментарии, взаимодействия, поиск)

Базовая линия перед волной (после волны 8): app 62/62, core:ui 42/42; conformance `feed` 0 (58 боксов); pixel diff вне D7: flora 1345, light 5176, after_scroll 1974; trellis validate 60/60, coverage 60/60, drift ok; 727 ключей i18n.
Маршрутизация: part 13 → `opencode/go/deepseek-v4.1-flash` (директива пользователя), волна 9 разбита на 4 последовательных узких шага (сабагенты запускаются по одному; только `opencode/go/deepseek-v4.1-flash`).
Оркестраторская проводка: helper-скрипты `tmp_build.py`/`tmp_adb.py`/`tmp_diff.py`/`tmp_inspect.py` (удаляются после волны); в брифе — фиксированные координаты/стили из RN-исходников и поведенческие эталоны.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 9a-1 | 13 (drawer + `feed_menu_sheet`) | `opencode/go/deepseek-v4.1-flash` | `beb6fc5d-8ae5-4e3d-bd93-4329ea92a972` | done | Gradle all green (app 65, core:ui 42, core:design 34); trellis validate/coverage/drift ok; ts-free/path-names ok; 41 node tests | `FloraDrawer` переписан на RN-геометрию (`FloraChrome.kt`), `FloraDrawerIcons.kt` (RN SVG: people/communities/settings/logo-mark 1024), `FloraShellMenuOverlay` (ширина 281 dp, scrim rgba(6,10,12,.55), account/fixture), `FloraShellFixture.FeedMenuSheet("feed_menu_sheet")`, `FloraRootApp` авто-открытие меню, датасет A с offset 1046/3 dp в `FeedFixture.kt`, `FeedScreen` dataset/collapse; pixel diff `feed/menu_sheet`: **1305 px** (`Δ≤45`, 11 px >16), D7-зоны 14481 px (аватары+media); conformance 0 |
| 9a-2 | 13 (lightbox + `feed_after_scroll_media`) | `opencode/go/deepseek-v4.1-flash` | `201b2bee-476b-4834-8a9e-163885d424a2` | done | Gradle all green (app 70, core:ui 42, core:design 34); cargo tokens+ui green (728 keys); trellis ok; conformance `feed`/`feed_after_scroll_media`/`feed_lightbox` 0 (58 боксов) | датасет B (Эфа media ratio 0.75, Hellizart «Nya» коллаж 2×) в `FeedFixture.kt`, RN-геометрия media в `FeedApi.kt`, `FeedModels.kt` (lightbox target), `PostCard.kt` (`FeedPostMedia`: single ratio/коллаж 127×210 gap 5, клик role=Button), `FeedScreen.kt` (лайтбокс-оверлей над tab bar: scrim .85, padding 16/inset+16, radius 5 dp, «Закрыть фото»), `FeedLightboxOverlay`; pixel diff `after_scroll_media` **1143 px** (`Δ≤37`: AA actions/tabbar/точка ⋮), `lightbox` **0 px** вне D7; i18n +1 (`mobile.feed.lightbox_close`) → 728 |
| 9b-1 | 13 (меню поста, удаление, edit sheet, like/repost) | `opencode/go/deepseek-v4.1-flash` | `0f3fca0e-df22-4aa3-a625-74babad661db` | done | Gradle all green (app 102, core:ui 42, core:design 34); cargo tokens+ui green (734 keys); trellis ok; conformance 0; смоук на устройстве (меню/шит/удаление/лайк) | `FeedApi.kt` (`like/unlike/repost/unrepost/deletePost/updatePost/myUsername` + парсеры), `FeedModels.kt` (мутации), `FeedInteraction.kt` (mergeEngagementCount, clamp 5000, `FeedEngagementState` optimistic/pending/rollback, `postMoreMenuItems`, anchor), `PostMoreMenu.kt`, `EditPostSheet.kt`, `PostCard.kt` (engagement/колбэки/close-outline), `FeedScreen.kt` (оркестрация, мутации кэша), `FeedFixture.viewerUsernameFor` (own=hellizart в датасете B), i18n +6 → 734; `FeedInteractionTest` 17; 5 фикстурных состояний — 0 px изменений к 9a-2 |
| 9b-2 | 13 (комментарии, пагинация, pull-to-refresh, баннер has-new, поиск) | `opencode/go/deepseek-v4.1-flash` | `99e84b0c-80d5-49ee-9f51-ee9283a03a57` | done | Gradle all green (app 102, core:ui 42, core:design 34); cargo tokens+ui green (738 keys); trellis ok; conformance `feed` 0; смоук комментария и поиска на устройстве | `FeedApi.kt` (`comments/addComment/hasNew`, парсеры, `formatCommentRelativeTime`), `FeedModels.kt` (`FeedComment` рекурсивный), `FeedInteraction.kt` (`clampCommentContent` 1000), `FeedFeedState.kt` (пагинация/refresh/поиск/баннер), `FeedComments.kt` (панель/композер), `PostCard.kt` (commentsOpen greenLight, слот comments), `FeedScreen.kt` (cursor-пагинация, PullToRefreshBox real path, баннер + опрос 30 с, поиск в шапке с debounce 250 мс, Back-приоритеты, fixture-фильтр); i18n +4 → 738 (комментарии/поиск); `FeedStateTest` 15; 5 фикстурных состояний — 0 px изменений |

Приёмка оркестратора (повторный прогон гейтов и замеров): pixel diff вне D7 — `feed/menu_sheet` **1305 px** (`Δ≤45`, `>16` 11 px), `feed/after_scroll_media` **1143 px** (`Δ≤37`), `feed/lightbox` **0 px**; регрессия волны 8 без изменений: `default/flora` 1345, `after_scroll` 1974; conformance `feed`/`feed_menu_sheet`/`feed_after_scroll_media`/`feed_lightbox` — 0 mismatch (58 боксов); trellis validate 60/0, drift ok; path-names ok (3771), ts-free ok; 41 node tests; app 102, cargo tokens+ui green (738 ключей). Смоук: меню поста (own 4 пункта / non-own 5), edit sheet (Nya → правка → Сохранить → текст обновлён), удаление с диалогом, лайк 0→1 в фикстуре, комментарии (пусто → «Nice» → счётчик 1), поиск «Nya» → Hellizart.

Решения волны 9:
- **Drawer — shell-оверлей, а не отдельный экран**: базлайн `feed/menu_sheet` содержит shell-drawer (`feed_hamburger_menu.tsx`) поверх ленты; `FloraDrawer` в core:ui переписан на RN-геометрию (панель 281 dp, логотип-марка 30 dp + FLORA, пункты 45 dp с RN SVG-иконками, аккаунт 45 dp), `FloraShellMenuOverlay` использует `min(300dp, round(w·0.78))` и scrim `rgba(6,10,12,0.55)`; анимация — `FloraMotion.OPEN_MS` без swipe-жестов (жесты — вне статического паритета); в fixture-режиме `feed_menu_sheet` меню открыто с первого кадра и account-семантика фикстурная («Эфа»/«@effka»); в реальном пути без `me` — fallback `mobile.settings.section.account`.
- **Два датасета фикстур**: волна 8/9a-1 — `feed`/`feed_scrolled`/`feed_menu_sheet` (Flora/Flora Studio/Aesthetics и Эфа/Void из `menu_sheet`), 9a-2 — `feed_after_scroll_media`/`feed_lightbox` (Эфа с фото 3:4 + Hellizart «Nya» с коллажем 2×); лайтбокс в Compose расположен **выше** tab bar (в RN `zIndex: 2000`; эталон показывает затемнённый tab bar — при порядке «до таббара» diff 63906 px, после переноса 0). Переносы строк в датасете A запинены `\n` (Compose жадный перенос vs RN high-quality), `truncatePostText` даёт превью как в XML.
- **Media geometry**: одиночное фото — RN `computeSingleImageSize` (shape по ratio; ratio 0.75 → 260×346.67 dp), коллаж 2 — ячейки `floor((260−5)/2)=127`×210 dp, gap 5 dp, radius 10 dp; при неизвестном ratio — дефолт 260×260 dp (волна 8); коллажи 3–4/5+ и реальный FRC-декод — вне части 13 (P4/P5-2).
- **Интерактив поста**: optimistic like/repost с pending-guard и откатом при ошибке (`FeedEngagementState`, порт `mergeEngagementCount`), меню ⋮ по флагам own/canDelete (в RN «Сохранить/Поделиться/Не интересно/Скрыть автора/Пожаловаться» только закрывают меню; реальные действия — Редактировать/Удалить), удаление `DELETE` с Alert-подтверждением, edit sheet — текст + clamp 5000 + PATCH (медиа/эмодзи/upload в шите отложены в часть 14 `feed_compose`), комментарии инлайн (GET/POST `/comments`, вложенные replies, лимит 1000, +1 счётчик), cursor-пагинация (`take 20` следующие, `30` первая), pull-to-refresh (real path, `PullToRefreshBox`), баннер has-new (`/api/auth/feed/has-new` раз в 30 с, `mobile.shell.new_posts`), поиск в шапке (debounce 250 мс, `search_empty`, в фикстуре — офлайн-фильтр), теги-подсказки не рисуются (слот 35 dp сохранён).
- **В фикстурах сеть не вызывается**: лайк/репост/комментарий/редактирование/удаление применяются локально (детерминизм смоука и скриншотов); реальные сетевые сценарии покрыты юнит-тестами чистых переходов/парсеров.
- **Ключи i18n (ru/en/ar, 738)**: + `mobile.feed.lightbox_close` (728), + `post_more.edit/menu_close/report`, `delete.error_title/body`, `edit.save_error` (734), + `comments.load_error/submit_error`, `search_placeholder/search_clear` (738); изначально существовали `post_more.delete/hide_author/not_interested/share/menu`, `collapse/expand*`, `delete.confirm_*`, `edit.title/post_text`, `comments.empty/placeholder`, `search_empty`, `shell.new_posts`.
- **Отложено**: `feed_compose` (part 14: compose + drafts + attach/emoji + медиа в edit sheet), `profile` (part 15), затем `communities`/`music`/`settings` (8), P4–P7; реальный FRC-декод и фото — P4/P5-2; swipe-жесты drawer/pager — motion-гейт P6; теги поиска и вложенные переносы меты комментария — компромисс.

### Волна 10 — 2026-12-25 (P3-1c `feed_compose`: compose-экран, черновики, attach, эмодзи)

Базовая линия перед волной (после волны 9): app 102, core:ui 42, core:design 34; conformance `feed` 0 (58 боксов); pixel diff вне D7: feed flora 1345, after_scroll 1974, menu_sheet 1305, after_scroll_media 1143, lightbox 0; 738 ключей i18n.
Маршрутизация: part 14 → `opencode/go/deepseek-v4.1-flash` (директива пользователя), волна разделена на 2 последовательных шага (10a — экран/паритет, 10b — черновики/attach/эмодзи).

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 10a | 14 (`feed_compose` screen parity) | `opencode/go/deepseek-v4.1-flash` | `afcef137-da2c-4d80-aade-252d01ad3b90` | done | Gradle all green (app 116, core:ui 42, core:design 34); cargo tokens+ui green (739 keys); trellis validate/coverage/drift ok; conformance `feed_compose` 0 (80 боксов ×2), `feed` 0; 41 node tests | `ComposeModels.kt` (mode id `primary`/`community:`, tabs, author, clamp 5000, canPublish, 19 плейсхолдеров, пункты меню, anchor alignEnd+gap 8 dp, state), `ComposeFixture.kt` (`feed_compose` — Профиль/Эфа/@effka; `feed_compose_menu` — сообщество Flora Studio + меню открыто), `ComposeScreen.kt` (topBlock, mode tabs с индикатором, карточка автора, `BasicTextField` 15/25.5 dp min 102 dp, счётчик, тулбар с publish pill/per-primitive opacity, меню шапки 180 dp), `FeedApi` (`ownedCommunities/myProfile/createPost` + парсеры), `FeedScreen` кнопка «Создать пост» → `FEED_COMPOSE`, `registerFeedScreens` → `FEED_COMPOSE`, `FloraRootApp` сид forced-route в навигатор; i18n +1 (`mobile.compose.clear`) → 739; `ComposeLogicTest` 14; pixel diff `default` **0 px** вне D7-аватара, `menu_sheet` **205 px** (AA углов панели, Δ≤7) |
| 10b | 14 (черновики, attach, эмодзи) | `opencode/go/deepseek-v4.1-flash` | `4804ef62-07e7-4908-9ea2-5733f7b180d7` | done | Gradle all green; cargo tokens+ui green (757 keys); trellis ok; conformance `feed_compose` 0 (80), `feed` 0; смоук черновиков/attach/эмодзи на устройстве | `FeedModels`/`FeedApi` (`PostDraft`, list/create/update/delete drafts `/api/auth/post-drafts` + парсеры/билдеры), `ComposeModels`/`ComposeDraftsLogic` (заголовок, фильтр, rename-валидация, in-memory `ComposeDraftStore`), `ComposeMediaLogic` (лимиты 10 фото/5 MiB/200 MiB, MIME, ошибки, вставка эмодзи по selection), `ComposeEmojiData.kt` (9 категорий, 1906 эмодзи из web-каталога), `ComposeDraftsSheet.kt` (шторка, поиск, табы scope, список, confirm delete, long-press, rename), `ComposeMediaPreview.kt`, `ComposeEmojiPanel.kt` (rail, табы Эмодзи/Стикеры, сетка 8 колонок), `ComposeScreen.kt` (save/select/create/rename/delete черновиков, attach-меню над якорем, системный Photo Picker/PickVisualMedia, превью, insert эмодзи, BackHandler); i18n +18 → 757; `ComposeDraftsTest` 15; регрессия compose/feed — 0 px |

Приёмка оркестратора: pixel diff `feed_compose/default` **0 px** вне D7-аватара, `feed_compose/menu_sheet` **205 px** (`Δ≤7`, AA углов панели), регрессия 5 feed-состояний — 0 px; conformance `feed_compose` 0 mismatch (80 боксов), `feed` 0; path-names ok (3797), ts-free ok; смоук: ввод `Hello` → счётчик 5/5000, publish активируется; «Сохранить черновик» → title «Черновик», шторка черновиков (создание/выбор/удаление/rename/поиск/пустые состояния), attach-меню Фото/Видео + системный пикер + превью-тайл + удаление, эмодзи-панель (rail/табы/сетка 1906, вставка в текст, backdrop/Back).

Решения волны 10:
- **Два фикстура compose**: `feed_compose` — режим «Профиль» (Эфа, `@effka`), активен таб «Профиль»; `feed_compose_menu` — режим сообщества «Flora Studio» (без @handle, аватар-сообщество D7) + открытое меню шапки (Черновики/Сохранить/Очистить, панель 180 dp, `right 15 dp`, `top = anchorBottom + 8 dp`). Плейсхолдер поля зафиксирован индексом 2 («С точки зрения автора книги…»), в реальном пути — случайный из 19 RN-строк.
- **Черновики**: API `/api/auth/post-drafts` (list по scope, create/update PATCH/delete); title = label активного черновика или «Без названия»; save = update активного или create; выбор черновика переключает scope; при удалении активного — сброс; после публикации активный черновик удаляется (ошибка игнорируется); в фикстуре — in-memory `ComposeDraftStore`. Шторка — pageSheet по RN-стилям (шапка/поиск/табы/строки 12 dp radius/surface, rename-диалог 360 dp max, confirm delete).
- **Медиа**: системные `PickMultipleVisualMedia` (фото) / `PickVisualMedia` (видео); валидация MIME/размера через `ContentResolver`; лимиты 10×5 MiB / 200 MiB; превью — 75 dp тайлы (фото placeholder, видео-иконка + «Видео»); **загрузка медиа-байтов на сервер не реализована** — FFI `api.upload` стримит сырые байты одного файла, а RN шлёт multipart (`files`/`file`); multipart-обвязка относится к медиа-пайплайну P4/P5-2 (осознанный компромисс: `createPost` создаёт пост с текстом, медиа остаётся в UI-состоянии; в фикстуре публикация с медиа работает).
- **Эмодзи**: каталог 1906 эмодзи / 9 категорий сгенерирован из `apps/web/app/(dashboard)/messages/message_emoji_categories.ts` в `ComposeEmojiData.kt`; панель — backdrop 35%, лист снизу, карточка 320 dp radius 12 dp bg surface, rail категорий, табы Эмодзи/Стикеры (Стикеры — placeholder + ссылка GitHub), сетка 8 колонок; вставка по сохранённой selection с clamp 5000.
- **Ключи i18n (ru/en/ar, 757)**: + `mobile.compose.clear` (739), + 18 ключей черновиков/медиа/эмодзи (`untitled/photo/video` переиспользованы из `mobile.common`).
- **Отложено**: `profile` (part 15), затем `communities`/`music`/`settings` (8), P4–P7; загрузка медиа (P4/P5-2), реальный декод/превью фото (P5-2), стикеры-контент, медиа в `EditPostSheet` (часть 14/15); реальные owned/me/черновики проверены юнит-тестами (без сессии на устройстве).

### Волна 11 — 2026-12-25 (P3-4a `profile`: свой/чужой профиль, bio-диалог, аватар-редактор, посты)

Базовая линия перед волной (после волны 10): app 142, core:ui 42, core:design 34; conformance `feed`/`feed_compose` 0; pixel diff вне D7: feed 1345/1974/1305/1143/0, compose 0/205; 757 ключей i18n.
Маршрутизация: part 15 → `opencode/go/deepseek-v4.1-flash` (директива пользователя), один последовательный запуск.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 11 | 15 (P3-4a `profile`) | `opencode/go/deepseek-v4.1-flash` | `4c1d9120-eff0-46b6-81da-1b988ed1b51a` | done | Gradle all green (app 142, core:ui 42, core:design 34, lint); cargo tokens+ui green (772 keys); trellis validate/coverage/drift ok; conformance `profile` 0 (60), `profile_bio_modal` 0 (60), `profile_username` 0 (44); 41 node tests; ts-free/path-names ok | `feature/profile/`: `ProfileModels.kt`, `ProfileApi.kt` (`/api/auth/profile/{enc}`/`/posts`/`/follow`, `/me`, `DELETE /avatar` + парсеры, `profilePostToFeedPost`), `ProfileLogic.kt`, `ProfileFixture.kt` (Эфа/@effka 6/5 online + статус, пост датасета B; Алексей/@enalskiy 0/0 text-only «6 д»), `ProfileHeader.kt`, `ProfileDetailsModal.kt` (`profileDialogFrame`), `ProfileAvatarEditorModal.kt`, `ProfileScreen.kt` (PROFILE/PROFILE_USERNAME, посты через `FeedPostCard`, follow, `registerProfileScreens`); правки `feature/feed/FeedFixture.kt` (`profilePost()`), `PostCard.kt` (`textCollapsedLines`), `FeedScreen.kt` (оверлеи стали `internal`), `FloraShellFixture.kt` (+`Profile`, `ProfileBioModal`, `ProfileUsername`), `FloraRuntime.kt`; i18n +15 (`mobile.profile.*`) → 772; `ProfileLogicTest` 10 |

Приёмка оркестратора: pixel diff вне D7 — `profile/default` **484 px** (`Δ≤33`: AA action-иконок 188 `Δ≤23`, точки ⋮ 96 `Δ≤33`, tab bar 200 `Δ=1`), `profile/bio_modal` **3704 px** (`Δ≤29`: AA скруглений/рамки/backdrop 3655, tab bar 49), `profile_username/default` **1784 px** (`Δ≤37`: AA углов кнопки 824 `Δ≤23`, ⋮ 96, follow-круг 172 `Δ≤36`, tab bar 692); conformance — 0 mismatch; validate 60/0, drift ok; path-names ok, ts-free ok; Gradle (`app:testDebugUnitTest`, `app:lintDebug`, `core:design/core:ui` tests) — pass (exit 0).

Решения волны 11:
- **Общий `ProfileScreen` для PROFILE и PROFILE_USERNAME**: `isOwn = surface == PROFILE`, собственник — «Редактировать профиль» + чат-кнопка, чужой — «Написать» + follow-круг (`/follow` optimistic с фикстурным переключением); посты рендерятся `FeedPostCard` (комментарии/меню/edit/delete/lightbox переиспользованы из волн 9–10); `textCollapsedLines` добавлен в `PostCard` для 2-строчного превью с «Показать полностью».
- **Bio-диалог и аватар-редактор** — overlay в корневом Box с `profileDialogFrame` (ширина 330 dp, тёмная панель, AA-остаток в допустимом классе); `ProfileDetailsModal` — Имя/Юзернейм/Статус + кнопка; `ProfileAvatarEditorModal` — выбор/удаление аватара (локальное превью).
- **D7**: аватары/cover/media — placeholder/инициалы (`ЭФ`/`АЛ`), presence-точка статична. **Компромиссы**: multipart-загрузка аватара не подключена (локальное превью); «Написать» ведёт в `MESSAGES` (placeholder до P4); «Редактировать профиль» → `settings_account` (placeholder до P3-5); сетевые пути покрыты юнит-тестами (без сессии на устройстве).
- **Отложено**: `communities` (часть 16), `music` (часть 17), `settings` ×8 (часть 18), P4–P7.

### Волна 12 — 2026-12-25 (P3-2 `communities`: хаб, сообщество, настройки)

Базовая линия перед волной (после волны 11): app 142, core:ui 42, core:design 34; conformance `profile*` 3×0, `feed*` 0, `feed_compose` 0; pixel diff вне D7: profile 484/3704/1784, feed 1345/1974/1305/1143/0, compose 0/205; 772 ключа i18n (ALL_KEYS).
Маршрутизация: part 16 → `opencode/go/deepseek-v4.1-flash` (директива пользователя), один последовательный запуск.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 12 | 16 (P3-2 `communities`) | `opencode/go/deepseek-v4.1-flash` | `2f81e1fc-8b6b-4336-bb1b-7c537afd6ab1` | done | Gradle all green (app 161, core:ui 42, core:design 34, lintDebug, assembleDebug); cargo tokens+ui green (811 keys); trellis validate/coverage/drift ok; conformance 8 состояний 0 mismatch (`communities`, `community`, `community_settings`); path-names/ts-free/node 41 ok | `feature/communities/`: `CommunitiesScreen.kt` (хаб: шапка/табы/поиск/пустые/список/шторка), `CommunitiesChrome.kt` (`RnSwitch`, заголовок/поиск/чипсы, `CreateCommunitySheet`), `CommunityHeader.kt`, `CommunityScreen.kt` (переиспользует `FeedPostCard`/лайтбокс/меню/`EditPostSheet`), `CommunitySettingsScreen.kt` (default/no-access/loading), `CommunitiesApi.kt`, `CommunitiesModels.kt`, `CommunitiesLogic.kt`, `CommunitiesReservedSlugs.kt`, `CommunitiesFixture.kt` (8 фикстур); регистрация `FloraRuntime.registerCommunitiesScreens`, `FloraShellFixture`/`FloraShellRouting`, тесты `CommunitiesLogicTest` 19; i18n +39 → 811 (`mobile.communities.*`, `mobile.community_settings.*`) |

Приёмка оркестратора: pixel diff вне объявленных масок D7/system — `communities/default` **713 px** (`Δ≤56`: кончики индикатора 24, tab bar 689 `Δ≤37`), `subscribed` **709 px** (`Δ≤37`), `search_results` **481 px** (`Δ≤125`: рамки поля 94+94 `Δ≤10`, AA крестика 269, индикатор 24; маски IME `[0,1314,1080,2340]`, D7-аватар, каретка); `community_settings/default` **8075 px** (`Δ≤102`; >16=114, >56=24: switch 1773 px, disabled-label 5403 `Δ=1`, рамки 766 `Δ≤7`, back-arrow 75 `Δ≤11`, тень 2); `community` — conformance 0 (30 боксов), базлайн `community/default` — дефект bulk-съёмки (снят хаб, проверено по XML), pixel diff не считается; conformance — 0 mismatch по 8 состояниям (повторный прогон); Gradle (`app:testDebugUnitTest`, `lintDebug`, `assembleDebug`, `core:ui`, `core:design`) — pass (exit 0); validate 60/0, coverage 60/60, drift ok; path-names ok (3929); ts-free ok; node tests 41 pass; cargo tokens+ui green (811).

Решения волны 12:
- **Единая тройка поверхностей**: `communities` (хаб + Rекомендации/Подписки + поиск + `CreateCommunitySheet`), `community` (страница сообщества с лентой через `FeedPostCard`), `community_settings` (форма редактирования: draft/валидация/`Сохранить изменения` только при изменениях, опасная зона с подтверждением названием, no-access/loading).
- **Фикстуры (8)**: `communities`, `communities_subscribed`, `communities_search_results` (поиск «flora» → Flora Studio, без IME), `communities_create_sheet`, `community`, `community_settings`, `community_settings_no_access`, `community_settings_loading`; сеть не вызывается, реальные API/парсеры — в `CommunitiesApi.kt` и покрыты `CommunitiesLogicTest` 19.
- **Дефект базлайна `community/default`**: снят хаб «Сообщества» (bulk-съёмка) — для `community` приёмка по conformance 0 + сверке с RN-исходниками/layout; отмечено в `visual_parity.md`.
- **Компромиссы**: загрузка аватара/логотипа — системный picker + локальный preview (multipart — P4/P5-2); список участников — локальная шторка/фикстура; AA-остатки рамок/switch/иконок — зафиксированные классы (см. `visual_parity.md`).
- **Отложено**: `music` (часть 17), `settings` ×8 (часть 18), P4–P7.

### Волна 13 — 2026-12-25 (P3-3 `music`: хаб, жанр/поджанр, артист, плейлист, mini-player)

Базовая линия перед волной (после волны 12): app 161, core:ui 42, core:design 34; conformance 8×0 сообществ; pixel diff: communities 713/709/481, settings 8075; 811 ключей i18n (ALL_KEYS), mobile 540.
Маршрутизация: part 17 → `opencode/go/deepseek-v4.1-flash` (директива пользователя), один последовательный запуск. Фикстуры: `music`, `music_my_music`, `music_my_music_library`, `music_genre[_error]`, `music_subgenre[_error]`, `music_artist[_error]`, `music_playlist[_error]` (11).

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 13 | 17 (P3-3 `music`) | `opencode/go/deepseek-v4.1-flash` | `c1ee6c23-f10e-4430-a47f-22cfd1511a25` | done | Gradle all green (app 175, core:ui 42, core:design 34, lintDebug, assembleDebug); cargo tokens+ui green (826 keys); trellis validate/coverage/drift ok; conformance 6 замеров 0 mismatch (`music`×2 96 боксов, `music_genre` 51, `music_subgenre` 49, `music_artist` 51, `music_playlist` 52); path-names/ts-free/node 41 ok | `feature/music/`: `MusicCatalog.kt` (жанры/обложки/track kinds из RN), `MusicModels.kt`, `MusicLogic.kt` (парсеры, форматирование, очередь play/toggle/next/prev/stop/seek/progress), `MusicPlayer.kt` (process-scoped `MusicPlayback`), `MusicApi.kt` (GET/DELETE по RN-путям), `MusicFixture.kt` (11 состояний), `MusicChrome.kt`, `MusicHubScreen.kt` (табы/Рекомендации/Моя музыка/поиск/плейлисты/удаление), `MusicDetailScreens.kt` (жанр/поджанр/артист/плейлист + `registerMusicScreens`); регистрация `FloraRuntime`, фикстуры/роуты, `MusicLogicTest`; i18n +15 → 826 |

Приёмка оркестратора: pixel diff вне D7 (обложки — hex/иконки, масок не потребовалось) — `music/default` **8702 px** (`Δ≤176`: AA рамок карточек flow 4159 `Δ≤17` + genre 3785 `Δ≤17`, глифы play 730/sparkles 675, кончики индикатора 24, tab bar 734 `Δ≤37`), `my_music` **4252 px** (`Δ≤204`: карточка «Создать» 3498 — рамки/add-иконка/субпиксель текста, индикатор 20, tab bar 734), `music_subgenre` **4897 px** (`Δ≤176`: flow-карточка 4163, tab bar 734); `music_genre` — базлайн дефектный (хаб «Рекомендации»), `music_artist`/`music_playlist` — базлайнов нет; conformance 6 замеров — 0 mismatch (повторный прогон); Gradle all green (exit 0); trellis validate 60/0, coverage 60/60, drift ok; path-names ok (4028); ts-free ok; node 41; cargo tokens+ui green (826).

Решения волны 13:
- **Каталог и игрок в фикстурах**: `MusicCatalog.kt` — жанры/поджанры/дефолтные обложки/виды треков из RN; `MusicPlayer.kt` — Compose-state очереди (без реального аудио, mini-player play/pause/next/prev/seek/close); реальные GET/DELETE-пути — в `MusicApi.kt`, парсеры/форматтеры — в `MusicLogic.kt` и `MusicLogicTest` (14+).
- **Дефекты/отсутствие базлайнов**: `music_genre/default` — дефект bulk-съёмки (снят хаб «Рекомендации»); `music_artist`/`music_playlist` отсутствуют в manifest — приёмка по conformance 0 + сверке с RN-исходниками/layout; отмечено в `visual_parity.md`.
- **Компромиссы**: загрузка трека (multipart upload) не реализована (кнопка `+` — anchor/no-op, multipart — P4/P5-2); подписка на артиста отсутствует в RN-экране; удаление трека на плейлисте добавлено (в RN `onDelete` не передаётся) с тем же confirm-диалогом; поиск в фикстурах локальный.
- **Отложено**: `settings` ×8 (часть 18), P4–P7.

### Волна 14a — 2026-12-25 (P3-5 `settings`: хаб/аккаунт, кастомизация)

Базовая линия перед волной (после волны 13): app 175, core:ui 42, core:design 34; conformance music×6 0; pixel diff music 8702/4252/4897; 826 ключей i18n (ALL_KEYS), mobile 555.
Маршрутизация: part 18 разбит на 2 шага (14a — settings/settings_account/settings_customization; 14b — feed/notifications/privacy/security/updates), модель `opencode/go/deepseek-v4.1-flash`.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 14a | 18 (settings: hub/account/customization) | `opencode/go/deepseek-v4.1-flash` | `e86f31d3-5fa3-474a-a6d2-42a99a8ae214` | done | Gradle all green (lint/assemble/tests); cargo tokens+ui green (844 keys); trellis validate/coverage/drift ok; conformance 4 замера 0 mismatch (`settings`, `settings_account`, `settings_customization`×2); path-names/ts-free/node 41 ok | `feature/settings/`: `SettingsModels.kt` (`SettingsSectionId` 7 разделов, DTO/драфты), `SettingsLogic.kt` (парсинг секции/валидация/dirty/confirm/тема/маска даты/парсер me), `SettingsApi.kt` (`GET /api/auth/me`, `PATCH /api/auth/profile`, `DELETE /api/auth/profile/avatar`), `SettingsFixture.kt`, `SettingsChrome.kt` (шапка/чипы/confirm/alert), `SettingsAccountTab.kt`, `SettingsCustomizationTab.kt`, `SettingsScreen.kt` (+`registerSettingsScreens`); `RnTabHeader.kt` (опц. `showHairline`/`bottomPadding`); регистрация `FloraRuntime`/`FloraShellFixture`/`FloraShellRouting`; `SettingsLogicTest` 9; i18n +18 → 844 (`ALL_KEYS`, mobile 573) |

Приёмка оркестратора: pixel diff — `settings`/`settings_account` dark: 61 px `>16` вне D7 (`Δ≤37`, tab bar 689 px `Δ≤37`, `Δ=1` кромки; всего 1331 px), D7-аватар `[45,721,360,1036]` (78 370 px); `settings_customization` dark >16=201 `Δ≤57`, flora 198 `Δ≤56`, light 335 `Δ≤59`, `save_confirm_modal` light 232 `Δ≤72` (`>56`=8/0/16/88; AA дуг превью/скруглений карточки/tab bar/`Δ=1`); conformance 4×0 (повторный прогон); Gradle all green (exit 0); trellis 60/0, coverage 60/60, drift ok; path-names ok (4109); ts-free ok; node 41; cargo tokens+ui green (844).

Решения волны 14a:
- **Один экран-пейджер**: `settings` = хаб-пейджер (стартует на «Аккаунте», байт-в-байт = `settings_account/default`), `settings_account` и `settings_customization` — тот же экран с активным разделом; `SettingsSectionId` на 7 разделов, чипы/индикатор/свайп-пейджер.
- **Тема-драфт**: выбор темы — превью, commit по save с confirm-модалкой «Сохранить изменения?» (`save_confirm_modal/light`); discard с confirm «Сбросить изменения?»; light-фикстуры customization стартуют dirty (saved dark, preview light) как RN-базлайн.
- **Компромиссы**: multipart-upload аватара — локальное превью (как в profile); 200% font scale не воспроизведён (rnTextStyle масштабирует lineHeight, RN — нелинейно) — глобальная политика типографики, отложено; `alert` — реплика AlertDialog.
- **Отложено**: 14b — `settings_feed`, `settings_notifications`, `settings_privacy`, `settings_security`, `settings_updates` (тела разделов), затем P4–P7.

### Волна 14b — 2026-12-25 (P3-5 `settings`: 5 разделов, закрытие P3)

Базовая линия после 14a: `settings*` 4 замера 0; ALL_KEYS 844 (mobile 573); app/пакет тесты/линт зелёные.
Маршрутизация: part 18 шаг 14b → `opencode/go/deepseek-v4.1-flash`.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 14b | 18 (settings: feed/notifications/privacy/security/updates) | `opencode/go/deepseek-v4.1-flash` | `12240954-88af-4155-98e7-88417232a2e9` | done | Gradle all green (lint 0 errors); cargo tokens+ui green (943 keys); trellis ok; conformance 5×0 (`settings_feed` 105, `settings_notifications` 67, `settings_privacy` 98, `settings_security` 57, `settings_updates` 74 боксов); path-names/ts-free/node 41 ok | `feature/settings/`: `SettingsControls.kt` (карточки/`SettingsToggleCard`/`SettingsSelectField`/`SettingsModal`/`SettingsConfirmCheck`), `SettingsFeedTab.kt`, `SettingsNotificationsTab.kt` (тишина/матрица 6×3), `SettingsPrivacyTab.kt` (видимость/блок-лист), `SettingsSecurityTab.kt` (email-код/телефон/пароль/удаление), `SettingsUpdatesTab.kt` (версия/канал/проверка/установка); расширены `SettingsModels/Logic/Api/Fixture/Screen`; `CommunitiesChrome.kt` — OFF-центр `RnSwitch` 13.33→13.5 dp; 5 фикстур; i18n +99 → 943 (`ALL_KEYS`, mobile 672) |

Приёмка оркестратора: pixel diff — `settings_feed` 1468 px (`Δ≤39`: AA чипа 137 `Δ=39`, tab bar 689, `Δ=1`), `settings_notifications` 14721 px (`Δ≤37`: AA 1-px рамок карточек 3×4k `Δ≤25`, quiet 5), `settings_privacy` 1333 px (`Δ≤37`: индикатор 2 `Δ=34`, tab bar 689), `settings_security` 2809 px (`Δ≤37`: delete-карточка `Δ≤5`, tab bar 689), `settings_updates` 9029 px (`Δ≤37`: OFF-тумблер 1964 `Δ≤26`, карточки `Δ≤5/7`, tab bar 689); conformance 5×0 (повторный прогон); регрессия `community_settings` после `RnSwitch`: **8075 px** (`Δ≤102`, >16=114, >56=24) — без изменений к волне 12; Gradle all green; trellis 60/0, coverage 60/60, drift ok; path-names ok (4210); ts-free ok; node 41; cargo green (943).

Решения волны 14b и закрытие P3:
- **Все 8 `settings` закрыты** (хаб/аккаунт/кастомизация + feed/notifications/privacy/security/updates); 23/23 контентных surface (без auth/shell/messages) имеют Kotlin-экраны с conformance 0; валидные базлайны — 44 состояния (дефекты bulk-съёмки: `community/default`, `music_genre/default`; отсутствуют: `music_artist`, `music_playlist`).
- **Фикстуры 14b**: `settings_feed`, `settings_notifications`, `settings_privacy`, `settings_security`, `settings_updates`; данные из базлайнов (email/телефон/версия), сеть не вызывается; реальные пути — в `SettingsApi.kt` (privacy/feed/hidden/security/email/phone/password/delete/blocks).
- **Компромиссы**: нативный `flora-apk-updater` не портирован (прогресс в фикстуре, реальный путь — ошибка/мета «Разрешение не выдано.»); перешифровка FSCP-бэкапа при смене пароля — P4-3; подсказки `FieldLabel.statusHint` не портированы; multipart-аватара — локальное превью; 200% font scale — общая политика типографики (P6).
- **Далее**: P4 (messages/E2E/FSCP/push, волны 15+), P5 (платформенные модули и медиа), P6 (паритет/перф/безопасность/a11y), P7 (cutover и вывод Expo/RN/TS из Android-сборки).

### Волна 15 — 2026-12-25 (P4-1 `messages` список чатов)

Базовая линия перед волной (после 14b): app ~175+, core:ui 42, core:design 34; conformance 14a/14b 9×0; pixel diff settings 1468/14721/1333/2809/9029; 943 ключа i18n (ALL_KEYS), mobile 672.
Маршрутизация: часть 15 → `opencode/go/deepseek-v4.1-flash`.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 15 | 15 (P4-1 `messages` list) | `opencode/go/deepseek-v4.1-flash` | `94d9f782-fda0-4f31-aa7c-7da18570030f` | done | Gradle all green (app 210, `MessagesLogicTest` 23, lintDebug, assembleDebug); cargo tokens+ui green (1000 keys); trellis validate/coverage/drift ok; conformance 12×0 (`messages`); path-names/ts-free/node 41 ok | `feature/messages/`: `MessagesModels.kt`, `MessagesLogic.kt` (превью/фильтры/сортировка/поиск/selection/папки/лимиты/кандидаты/FSCP-исходы), `MessagesFixture.kt` (12 фикстур), `MessagesApi.kt` (`/api/messaging/*`, парсеры, leaveGroup 403/404 = успех), `MessagesChrome.kt` (top bar/sort picker/папки/строки/receipts/меню/пустые), `MessagesSheets.kt` (create folder/group, FSCP unlock, notice), `MessagesScreen.kt` (+`registerMessagesScreens`); 12 фикстур в `FloraShellFixture.kt`; i18n +57 → 1000 (`ALL_KEYS`, mobile 729) |

Приёмка оркестратора: pixel diff вне D7 — `messages/default/100` **4487 px** (`Δ≤46`: 3×1240 px AA ободков круглых инициалов `Δ≤11`, 81 px `Δ=1` галочка, 686 px AA tab bar `Δ≤46`; >16=68, >56=0); D7-аватары test123/Дины (2 маски, 28 981 px) — инициалы; conformance 12×0 (повторный прогон); Gradle all green (exit 0); trellis 60/0, 60/60, drift ok; path-names ok (4271); ts-free ok; node 41; cargo green (1000).

Решения волны 15: 12 фикстур (`messages`, `messages_search`, `messages_selection`, `messages_more_menu`, `messages_create_menu`, `messages_create_folder`, `messages_create_group`, `messages_fscp_unlock`, `messages_folders`, `messages_empty`, `messages_loading`, `messages_error`); данные строк — из RN-базлайна (Константин/test123/Mentos/Дашуля/Дина Озерских + превью/времена/бейджи). Компромиссы: FSCP v2 runtime — P4-3; открытие треда — P4-2; свайп-пагинация папок → мгновенное переключение; 200% font scale — глобальная политика (P6); сеть в фикстурах не вызывается.

- **Отложено**: `messages_thread` (P4-2), FSCP v2 runtime (P4-3), push/deep links (P4-4), P5–P7.

### Волна 16a — 2026-12-25 (P4-2 `messages_thread`: ядро треда)

Базовая линия после волны 15: app 210, conformance 12×0 (`messages`); diff списка 4487 px; 1000 ключей.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 16a | 16 (P4-2 thread core) | `opencode/go/deepseek-v4.1-flash` | `a3104024-af17-41bf-8714-28e2d8937936` | done | Gradle all green (app + `MessagesThreadLogicTest` 22, lint, assemble); cargo tokens+ui green (1018 keys); trellis ok; conformance 2×0 (`messages_thread`/`messages_thread_keyboard`, 121 бокс); path-names/ts-free/node 41 ok | `feature/messages/`: `ThreadModels.kt`, `ThreadLogic.kt` (формат времени/статуса, группировка, composer 5000), `ThreadFixture.kt` (2 фикстуры), `ThreadChrome.kt` (шапка back/аватар КО/имя/статус/⋮), `ThreadBubbles.kt` (text/photo+text/emoji, caption, ✓✓, D7-плейсхолдер), `ThreadComposer.kt`, `MessagesThreadScreen.kt`; `MessagesApi.kt` (+чтение/отправка/отметка прочитанным); `MESSAGES_THREAD` в `registerMessagesScreens`, переход из списка, `adjustResize` в debug-манифесте; i18n +18 → 1018 |

Приёмка 16a: pixel diff вне D7/IME/системных баров — `default` >16=3676 `>32`=442 `>56`=50 max=110 (только AA глифов, centroid dx=+0.17 px), `keyboard` >16=129 `>56`=0 max=50 (курсор/разделитель composer совпали); D7 `[225,328][1035,858]` (фото-плейсхолдер), IME `[0,1314][1080,2340]`; conformance 2×0 (повторный прогон); Gradle exit 0; trellis 60/0, 60/60, drift ok; path-names ok (4383); ts-free ok; node 41; cargo green (1018).

### Волна 16b — 2026-12-25 (P4-2 `messages_thread`: оверлеи/медиа/меню)

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 16b | 16 (P4-2 overlays) | `opencode/go/deepseek-v4.1-flash` | `adebf330-6157-450c-95b6-d3611a134622` | done | Gradle all green (app 246, core:ui 42, core:design 34, lint, assemble); cargo tokens+ui green (1056 keys); trellis ok; conformance 13×0 (`messages_thread` ×13 состояний), регрессия default/keyboard 0 px; path-names/ts-free/node 41 ok | `feature/messages/`: `ThreadInteractions.kt` (меню/репорт/группа/safety/voice/emoji/фото-коллаж/состояния), `ThreadMenus.kt` (chat_more_menu/подменю, bubble_menu, report, group members, safety number), `ThreadMedia.kt` (reply-quote, compose reply/edit bar, фото-стрип 56 dp, коллаж), `ThreadVoice.kt` (волна 48 столбиков, voice bar, голосовая карточка), расширены `ThreadModels/Logic/Fixture/Bubbles/Composer/MessagesThreadScreen` (11 фикстур, BackHandler по слоям, удаление/редактирование/report/голос/эмодзи/фото); i18n +38 → 1056 |

Приёмка 16b: conformance 13×0 (повторный прогон 13 файлов); регрессия `messages_thread`/`keyboard` против 16a — **0 px** (маски D7/IME); Gradle all green (exit 0); trellis 60/0, 60/60, drift ok; path-names ok (4421); ts-free ok; node 41; cargo green (1056). Визуально проверена эмодзи-панель (сетка/рейл/табы) и тред.

Решения 16a/16b: тред — отдельный экран с `MESSAGES_THREAD`, из списка тап ведёт в тред; keyboard-фикстура — фокус/курсор/скролл без вызова IME (IME-полоса маскируется); 11 overlay-фикстур без RN-базлайнов — приёмка conformance 0 + сверка по RN-исходникам; голос/фото — фикстурные; редактирование — локальное; FSCP v2 runtime — P4-3, push — P4-4.

- **Отложено**: FSCP v2 runtime (P4-3), push/deep links (P4-4), P5–P7.

### Волна 17 — 2026-12-25 (P4-3 FSCP v2 контур)

Базовая линия после 16b: app 246, conformance 15×0 (`messages`+`messages_thread`); 1056 ключей i18n.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 17 | 17 (P4-3 FSCP v2) | `opencode/go/deepseek-v4.1-flash` | `0fd5a2e4-e5fa-406d-8e40-77a68b6cece1` | done | Gradle all green (вкл. `:core:ffi:testDebugUnitTest`); cargo tokens+ui+flora-client-ffi green (1079 keys); trellis ok; conformance 3 новых ×0 (`messages_fscp_banner`, `messages_thread_identity_warning`, `messages_thread_safety_verified`), регрессия 7 фикстур побайтово; path-names/ts-free/node 41 ok | `core/ffi`: `FfiClient.kt` (typed-команды FSCP 5–29 + событие `FfiEvent.Fscp`), `FscpFfi.kt` (18 видов событий, `FscpOutcome`, `decodeFscpEvent`), `FscpCommandsTest.kt`; `feature/messages`: `FscpModels.kt` (closed-статусы/`FscpUiState` без паролей/ключей/plaintext), `FscpLogic.kt` (баннеры/unlock/safety/warnings/preview/retry/approval), `FscpController.kt` (`StateFlow`, transient-пароли, refresh/receive/preview/safety/send/retry/approval, fixture-режим), `FscpBanners.kt`; интеграция `MessagesScreen`/`MessagesThreadScreen`/`MessagesSheets`/`MessagesApi`; фикстуры 3; тесты `FscpLogicTest` 20 + `FscpControllerTest` 19; i18n +3 → 1079 |

Приёмка оркестратора: conformance `messages`/`messages_thread` новых фикстур — 0 mismatch (3 файла); trellis 60/0, 60/60, drift ok; path-names ok (4471); ts-free ok; node 41; cargo tokens+ui+ffi green (17 suites ok); Gradle all green (exit 0).

Решения волны 17: FSCP v2 от FFI-команд до UI-состояний без токенов/ключей/plaintext в UI/логах/state (`FscpUiState` — status-only preview); баннеры/FSCP unlock/safety number/identity warning/preview/retry/approval в контроллере; `fscp.v2.sendDm` — seam `FscpSendRequestPlanner` (полная протокольная сборка с pre-key lease — P5/P6, без утечек); персистентность verify safety — локально; провижининг/одобрение устройств — `refreshBootstrapState`/`retryProvisioning`; смоук: баннер→unlock (неверный/верный пароль), warning→safety→«Отметить проверенным», retry bar.

- **Отложено**: push/deep links (P4-4), P5–P7.

### Волна 18 — 2026-12-25 (P4-4 push и deep links; закрытие P4)

Базовая линия после волны 17: app ~280+ (`FscpLogicTest` 20, `FscpControllerTest` 19), core:ffi tests, core:platform 22; 1079 ключей i18n.

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 18 | 18 (P4-4 push + deep links) | `opencode/go/deepseek-v4.1-flash` | `a10471d5-2249-4652-aa34-ff620dd96ec3` | done | Gradle all green (вкл. `:core:platform:testDebugUnitTest` 88 и deep-link тесты 5, lint, assemble); cargo tokens+ui green (1080 keys); trellis ok; conformance `messages`/`messages_thread` 0; path-names/ts-free/node 41 ok | `core/platform`: `DeepLinkValidator.kt`, `DeepLinkRouter.kt`, `AppLinks.kt`, `PushPayload.kt`, `PushTokenSource.kt`, `PushTokenStore.kt`, `PushCoalesce.kt`, `PushNotifications.kt`, `SecurePushKeyStore.kt` (+66 JVM-тестов); `app/src/debug/.../push/`: `FloraPushRuntime.kt`, `FloraPushNotifications.kt`, `FloraPushMessagingService.kt`; манифест (FCM-сервис `MESSAGING_EVENT`, `POST_NOTIFICATIONS`, откл. Expo-сервиса); `FloraShellActivity`/`FloraShellRouting` (deep link из intent/extra, валидация); `MessagesThreadScreen` (active conversation/preview в runtime); `app/build.gradle` (`compileOnly` firebase-messaging 25.0.1 + cached транзитивы); i18n +1 → 1080 |

Приёмка оркестратора: Gradle all green (exit 0); конformance `messages_thread`×3 0 mismatch; trellis 60/0, 60/60, drift ok; path-names ok (4516); ts-free ok; node 41; cargo tokens+ui green (17 suites); смоук deep link на устройстве (отчёт): `flora://messages/<uuid>` → тред, `flora-dev://notifications` → уведомления, невалидные host/uuid/query отклонены; merged manifest: `FloraPushMessagingService` с `MESSAGING_EVENT`, `POST_NOTIFICATIONS`, `libfscp_mobile_ffi.so` в APK.

Решения волны 18 и закрытие P4: deep links — allowlist/нормализация/роутер в `core/platform`, обработка в `FloraShellActivity` (без произвольной навигации); push — FCM data-only сервис, allowlist payload, planner/каналы/группировка/коалесцинг, token store/rotation, content intent → deep link; secure preview — `SecurePushKeyStore` (AndroidKeyStore AES-256-GCM) + reflective-мост к `FscpPreviewNative` с fallback «Зашифрованное сообщение». Компромиссы: FCM-доставка оффлайн не проверяема (проверены сборка/манифест/тесты/pending-intent); реальная регистрация токена/отправка на backend и отказ от Expo-модуля secure push — P5/P7; реальный JNI-вызов `openPreview` вне Expo-окружения не проверялся.

- **Итог P4**: `messages` (12 состояний) и `messages_thread` (13+3 состояния) conformance 0; FSCP v2 FFI-команды 5–29 + контроллер/логика/UI; push/deep links в Kotlin. Открыто: P5 (платформенные модули/медиа), P6 (паритет/перф/безопасность/a11y), P7 (cutover/вывод Expo/RN/TS).

### Волны 19a–21 — 2026-12-25 (P5: платформенные модули и медиа)

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 19a | P5-1 audio/camera/files/permissions | `opencode/go/deepseek-v4.1-flash` | `15059433-eff3-485c-88f3-0c5891032aa2` | done | Gradle all green (`core:platform` 124), cargo, trellis ok; conformance 4×0; снимки 0 px | `core/platform`: `audio/{AudioLogic,AudioRecorder,AudioPlayer}.kt`, `camera/{CameraLogic,PlatformCamera,PlatformCameraAssets}.kt` (+FileProvider/манифест), `files/{FilesLogic,PlatformFilesStore,PlatformFilesPicker}.kt`, `permissions/Permissions.kt`; 36 JVM-тестов; проводка voice-записи в non-fixture тред, пикер аватара через `PlatformCameraAssets`; permissions/FileProvider в манифесте |
| 19b | P5-2 FRC-I и медиа | `opencode/go/deepseek-v4.1-flash` | `406e08b7-e986-41f9-adad-c4e3283a9e48` | done | Gradle all green (`core:platform` 182, +58 media-тестов); .so в APK (`frc_i_mobile_ffi`, `fscp_mobile_ffi`); conformance 4×0; снимки 0 px | `core/platform/media`: `FrcI.kt` (JNI `frc_i_mobile_ffi`), `MediaLogic.kt`, `PlatformImageCodec.kt` (FRC/Bitmap), `VoiceTranscodeLogic.kt`/`VoiceTranscoder.kt`/`FfmpegKitRunner.kt` (compileOnly AAR, runtime-probe), `VideoTranscodeLogic.kt`/`VideoTranscoder.kt`, `AuthMediaLoader.kt` (`api.download/upload`), `MediaLruCache.kt`; `build.gradle` — jniLibs из `flora_frc_i`/`flora_secure_push`; проводка: non-fixture voice-транскод в треде, аватар через `PlatformImageCodec.prepareAvatar` |
| 20 | P5-3 APK updater + P5-4 push remainder | `opencode/go/deepseek-v4.1-flash` | `460839f1-6bd3-4a06-a0ab-88d325222ae2` | done | Gradle all green (`core:platform` 238, +56 тестов; app 290); APK: `libflora_fscp_jni.so`, `libfscp_mobile_ffi.so`, наш provider/receiver/permissions, Expo init-provider/ресиверы отключены; conformance 3×0; снимки 0 px; реальный check-flow обновлений — «актуальная версия» | `core/platform/apk/`: `UpdateUrlAllowlist`, `ApkManifestSecurity`, `ApkChannelParser/Client`, `UpdateStateStore`, `ApkUpdateLogic`, `UpdateCoordinator`, `ApkUpdater`, `ApkInstallBridge`, `FloraApkInstallReceiver`, `FloraDownloadCompleteReceiver`, `FloraPackageReplacedReceiver`, `FloraApkInstallWorker`, `FloraApkUpdaterInitProvider`, `ApkUpdateFileProvider`, `DownloadManagerAdopt`, `UpdateTrayNotifier` + манифест/res; `core/platform`: `PushApi.kt` (`/api/auth/push-token`), `PushTokenRegistrar.kt`, `FscpPreviewNative.kt` + `src/main/cpp/fscp_preview_jni.c` (шим к `libfscp_mobile_ffi.so` через `dlopen`), `SecurePushKeyStore` без reflection; debug: `SettingsUpdateFlow.kt` (real path), `FloraPushTokenSync`/`FloraApkUpdateSync`, `FloraPushMessagingService.onNewToken`; `build.gradle` — work-runtime/lifecycle/coroutines, NDK/CMake |
| 21 | P5-5 система + P5-6 RN-специфика | `opencode/go/deepseek-v4.1-flash` | `25a746d2-ad84-43a8-96fd-9aac13dae55c` | done | Gradle all green (`core:platform` 297, +59 system-тестов; app 290); conformance 4×0; снимки 0 px; смоук темы-кроссфейда (`reveal fade 240ms`, без крашей) | `core/platform/system`: `share/{ShareLogic,PlatformShare}.kt` (+FileProvider), `clipboard/{ClipboardPolicy,SystemClipboard}.kt`, `connectivity/{ConnectivityLogic,SystemConnectivity}.kt`, `cache/{DiskCachePolicy,ChatDiskCachePolicy,PlatformDiskCache}.kt`, `theme/{ThemeCrossfadeLogic,ThemeCrossfadeNative}.kt`, `scroll/ScrollFlingPolicy.kt` (решение по `flora_scroll_fling`); debug: `FloraThemeCrossfade.kt` (Compose 240 ms `cubic-bezier(0.36,0,0.64,1)`, watchdog 1500 ms, settle, coalescing, reduce-motion), `FloraOfflineBanner.kt`, проводка в `SettingsScreen`/`FeedScreen`/`ProfileScreen`/`MessagesThreadScreen`/`FloraRootApp`/`FloraRuntime`; `FloraTheme.kt` (`animatePalette`) |

Итог P5: платформенные модули (audio/camera/files/permissions, FRC-I/медиа/транскод, APK updater, push/JNI-превью, share/clipboard/connectivity/disk-cache/theme-crossfade/scroll-политика) реализованы в `:core:platform` + debug-шелле; нативные .so упаковываются с core-модулями; Expo-модули пока остаются в сборке до P7. Компромиссы: реальная запись голоса/камера/транскод/updater-установка/токен push не прогонялись end-to-end без сессии/железа/нового APK; `flora_scroll_fling` заменён нативным Compose fling; 200% font scale — отложено; UI-точки share профиля — по RN их нет. Далее: P6 (паритет/перф/безопасность/a11y), P7 (cutover).

### Волны 22–24 — 2026-12-26 (P6 приёмка, P7 cutover, скрипты)

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 22 | P6 паритет/безопасность/a11y/перф | `opencode/go/deepseek-v4.1-flash` | `51367c3d-b6d1-445d-8b39-ee1d095458ed` | done | 30/30 surface conformance 0 mismatch (92 замера); security/a11y/IME/RTL/perf evidence (`tmp_p6_report.md`); все гейты зелёные | подтверждено 30/30 surface (0 mismatch, 84 старых + 8 новых замеров + 8 регрессий); закрыт wipe-on-logout (FSCP session/warnings/sandbox/push/навигатор); добавлены `contentDescription` (feed/media/chips) + 4 i18n-ключа → 1084; IME `adjustResize` проверен; RTL `ar` смоук (feed/thread зеркальны); perf debug: cold 880 ms, PSS 222.8 MB (выше 200 — debug+Expo), debug APK 217 MiB; animation evidence/residual собраны |
| 23 | P7 cutover: Kotlin-only Android, вывод Expo/RN/TS | `opencode/go/deepseek-v4.1-flash` | `6787e381-c8b9-4273-b278-afbc8f49e61e` | done | Gradle offline: debug+release+aab + все тесты/линт — зелёные; release APK 73.3 MB / AAB 47.1 MB; нет libhermes/libreact/libjsc/libexpo/index.android.bundle/JS; наши .so и `FloraShellActivity` в dex; launcher `.shell.FloraShellActivity`; `check_android_ts_free --strict` ok (baseline `[]`); conformance 4×0, снимки 0 px; trellis/path-names/node/cargo ok | Compose в `main` (120 .kt перенесены из debug), `MainActivity/MainApplication` удалены; `settings.gradle` чистый (без Node/Expo/RN), `app/build.gradle` — Compose/core/`implementation`, FCM runtime из оффлайн-кэша, ffmpeg AAR; нативный манифест (launcher/deep links/FCM/наши провайдеры, без cleartext в release, backup rules исключают секреты); `versionCode 900015`; CI Android-джоба без `npm ci` + release-сборка/TS-free strict; readme/agents обновлены |
| 24 | P7 скрипты Android → Gradle | `opencode/go/deepseek-v4.1-flash` | `305533f6-979d-49cd-8bb3-581af3e6905a` | done | ParseFile PowerShell 9/9 ок; грепы без expo/prebuild/android_gen/npx/npm в Android-ветках; валидация APK (существующий release принят, zip с JS отклонён); smoke debug-установки на RFCY11L8FDL; release-пакет не тронут; path-names/ts-free/trellis ok | `scripts/mobile_release_android.ps1` (нативный Gradle + валидация APK без Expo/RN/JS, сохранены каналы/подпись/версии), `mobile_install_debug_android.ps1` (Gradle+adb+reverse), `mobile_install_release_android.ps1`, `mobile_debug_usb.ps1`, `mobile_debug_android.ps1`, `mobile_android.ps1`, `mobile_adb_reverse.ps1`, `mobile_android_env.ps1`, `patch_release_gradle_props.ps1`; `apps/mobile/readme.md` |

**Итог миграции (P0–P7)**: Android-клиент — самостоятельный Kotlin/Compose проект в `apps/mobile/android` (Gradle без Node/Expo/RN, release APK/AAB без Expo/RN/Hermes/JS; launcher `FloraShellActivity`); 47/47 inventory, 30/30 surface — conformance 0 mismatch; визуальный паритет к RN-базлайнам с задокументированными AA/D7-классами; FSCP v2 FFI-команды 5–29 и UI-контур, secure push/deep links, платформенные модули и медиа-пайплайн в `:core:platform`; i18n ru/en/ar 1084 ключа. **Residual/компромиссы**: 200% font scale (глобальная типографика), дефектные/отсутствующие RN-базлайны (`community/default`, `music_genre/default`, `music_artist`, `music_playlist` и состояния §2.2 — visual-only), анимационные residual'ы D8 (pager/sheet/lightbox/chat push), perf-бюджеты на release (PSS/INP/Baseline Profile не измерялись после cutover; AAB 47.1 MB > 40 MB из-за ffmpeg AAR), ручной TalkBack-сеанс, end-to-end FCM/сессионные пути (покрыты юнит-тестами/фикстурами).

### Волна 25 — 2026-12-26 (runtime: ключ при входе, history backup v2)

| wave | part | model | session | status | gate | результат |
|------|------|-------|---------|--------|------|-----------|
| 25 | runtime login→v2 provisioning, history backup v2 | `opencode/go/deepseek-v4.1-flash` | — | done | Gradle all green (`:app:assembleDebug`, `:app:testDebugUnitTest`, `:core:ffi|platform|ui|design:testDebugUnitTest`, offline); `node tools/check_android_ts_free.mjs --root . --strict` ok; эмулятор API 36: 3 чистых входа → `active` + `flora_fscp_v2_history_backup.xml`, неверный пароль → устройство не создаётся, холодный старт без пароля → `active`, Messages без баннера | FSCP v2 history backup: `FscpV2HistoryBackupApi/KeyStore/Session`, `FscpV2OwnPlaintext`, `FscpV2HistoryBackupCrypto` (Argon2id/XChaCha20-Poly1305 на BouncyCastle), интеграция в `FscpController`/`FscpV2Provisioner`/`FloraRuntime`; фикс «ключа при входе»: `FloraRuntime.rememberV2AccountPassword` стал не-`suspend` (pending-пароль с TTL 5 мин и process-scope retry-цикл), `LoginScreen`/`RegisterScreen` передают пароль синхронно до auth-запроса и чистят pending при отказе, так как `LaunchedEffect(sessionState)` уводит с экрана логина и отменяет composition-scope до продолжения запроса; `PasswordRequired`-баннер получил действие `ENTER_PASSWORD` |

Решения волны 25: пароль аккаунта не покидает память процесса (TTL 5 мин, без логов/стора/UI-state); ключ истории шифруется Argon2id+XChaCha20-Poly1305, key material хранится в AndroidKeyStore-sealed prefs; `historyBackup.sync` best-effort и не блокирует сообщения. Смоук на телефоне `RFCY11L8FDL`: новый APK установлен, приложение остаётся в аккаунте; pending-устройство `c14af3a1-…` активируется после однократного ввода пароля/повторного входа (пароль аккаунта агенту неизвестен).
