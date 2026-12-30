# Android: скорость загрузки данных — план работ

Статус: rev 3 (ревью cycle 1–2: применены M1–M7)
Дата: 2026-12-29
План-пакет: этот файл; ledger — `## Findings` ниже.

## Goal

Нативное Android-приложение (`apps/mobile/android`) и Rust-ядро `flora-client-ffi` загружают данные с сервера максимально быстро: закрыты все пять причин медленной загрузки из разбора (один FFI-воркер; сломанный keep-alive; write-only дисковый медиа-кэш; потери при `FFI_BACKPRESSURE` и последовательные превью чатов; дубли `/api/auth/me`), поверх — сняты очередные и вычислительные узкие места (параллельные независимые загрузки, однократное декодирование FFI-событий, кэш ключа DPoP).

Критерии готовности цели (каждый проверяем гейтом или тестом):

1. `api.request`/`api.upload`/`api.download` исполняются выделенным пулом из 4 потоков и не блокируют единый FIFO-воркер `session.*`/`fscp.*`/`fscp.v2.*`; refresh single-flight корректен при параллельных API-вызовах; поведение зафиксировано в `documents/security/ffi_abi.md`; тесты крейта доказывают параллелизм и ровно один `/api/auth/refresh`.
2. Keep-alive подтверждён тестами для ответов 200, 204/304 и `httpTransfer` download (одно соединение на серию запросов); `disconnect()` вызывается только на пути ошибки/недочитанного ответа.
3. Медиа-кэш читается с диска на холодном старте и при `contentType == null` (индекс по `sha256`), одинаковые одновременные загрузки одного пути coalesce-ятся в один `api.download`.
4. При `FFI_BACKPRESSURE` API-команды, включая upload/download, ждут слот и повторяются (базовый ретрай уже в дереве, покрыт тестами); превью диалогов в `MessagesScreen` появляются по мере расшифровки, а не после цикла по всем чатам.
5. `GET /api/auth/me` уходит в сеть не чаще одного раза на окно TTL (15 с) в рамках процесса: общий single-flight + TTL-кэш в `FloraApiClient`, инвалидация на смену сессии и мутации профиля; все прямые вызовы переведены на общий метод.
6. Независимые загрузки внутри preload-стадий и на экранах (Messages/Settings/Communities/People/Profile) идут параллельно; `FfiClient` декодирует каждый типизированный кадр один раз единым диспетчером; ключевая пара DPoP кэшируется в памяти процесса.
7. Все гейты зелёные: Rust-крейт (`fmt`, `clippy -D warnings`, `test --features fcs2`), Kotlin-модули (`:core:ffi`, `:core:platform`, `:app`), `npm run doc:lint`, `tools/validate_architecture_rust.ps1`.

## Non-goals

- Backend, публичный HTTP-контракт API, схема БД и миграции не меняются.
- ABI-константы (`FFI_ASYNC_INFLIGHT_LIMIT = 8`, `FFI_MAX_PAYLOAD`, C-заголовок `flora_client_ffi.h`) и сгенерированные контракты не меняются.
- iOS/Expo/RN-исходники и `apps/web` не трогаются.
- Вёрстка и дизайн экранов не меняются; меняется только порядок/параллельность загрузок и момент появления данных.
- Новые зависимости (Cargo/npm/Gradle) запрещены.
- `git commit`/`git push` не выполняются.

## Constraints

- Модель: только текущая DeepSeek (`opencode/go/deepseek-v4.1-flash`) для оркестратора и каждого сабагента — явное ограничение пользователя, перекрывает выбор моделей роутера.
- Рабочее дерево содержит чужие незакоммиченные изменения (apps/web/*, apps/gov/*, app/build.gradle, app.json, FscpController.kt, FscpLogic.kt, MessagesThreadScreen.kt и их тесты, documents/security/fscp_v2.md, packages/flora_client_core/**, products/flora_client/.../fscp_v2*, products/fscp/**, migrations). Их нельзя откатывать, переформатировать или править вне своей зоны.
- `documents/security/ffi_abi.md` — нормативная спека; правка допускается только в объёме W1 (модель исполнения, refresh single-flight, API proxy) без изменения ABI-значений.
- Границы: `flora-client-ffi` остаётся единственным владельцем транспорта/сессии; токены и ключи не пересекают FFI; UI не получает секреты.
- Никаких `TODO`/`unimplemented!`/закомментированных тестов/ослабления существующих проверок.

## Normative sources

- `agents.md`, `architecture.md`
- `apps/mobile/agents.md` (native Android target; FFI — единственный транспорт)
- `documents/security/ffi_abi.md` (§1 события/очереди, §2 команды/воркер, §2.5 host boundary, refresh single-flight, API proxy runtime, §3 backpressure)
- `documents/preload/android.md` (D1 preload-контракт)

## Baseline (до волн, 2026-12-29, HEAD `478bf620` + грязное дерево)

- Уже в дереве (прошлый проход, входит в цель): keep-alive без `disconnect()` на успехе (`AndroidHostServices.kt`), тест reuse 200 (`AndroidHostServicesHttpTest.kt`), чтение дискового кэша для известного `contentType` + атомарная публикация (`AuthMediaLoader.kt`, тест), ретрай `FFI_BACKPRESSURE` для `api.*` (`FfiClient.kt`, тест), `storedSessionOwner()` вместо части `/me` (`FloraRuntime.kt`).
- Rust: `cargo test -p flora-client-ffi --features fcs2 --locked` → 131 passed, 0 failed.
- Rust: `cargo fmt --all --check` → чисто; `cargo clippy -p flora-client-ffi --all-targets --features fcs2 --locked -- -D warnings` → чисто, 0 warnings.
- Docs: `npm run doc:lint` → 56 files, 0 broken links, 0 violations.
- Kotlin (прогон 2026-12-29): `:core:ffi:testDebugUnitTest` + `:core:platform:testDebugUnitTest` + `:app:testDebugUnitTest` + `:app:compileDebugKotlin` → green.

## Steps

**Волны и зависимости (M1):**

- **Волна 1 — Rust-лейн:** W1 (Cargo + `documents/security/ffi_abi.md`, без Gradle; Android build-каталоги не трогает) — параллельно с Android-лейном волны 1 (W2), общих файлов нет.
- **Волна 1 — Android-лейн, шаг 1/7:** W2.
- **Волны 2–7 — Android-лейн, шаги 2–7/7:** W3 (волна 2) → W8 (волна 3) → W5 (волна 4) → W7 (волна 5) → W4 (волна 6) → W6 (волна 7), строго последовательно: все Android-шаги делят `apps/mobile/android` (build-каталоги, `.gradle`-локи, Gradle-демон), поэтому параллельные сабагенты внутри Android-лейна запрещены; следующий шаг стартует только после зелёного гейта предыдущего.
- **Явные зависимости:** W3 зависит от W2, W8 от W3 (общий `:core:platform`); W5 — после W8; W7 зависит от W5 (W7 DoD требует зелёный `FloraApiClientTest`, который меняет W5; общий `:core:ffi`); W4 — после W7 и W5 (общий `:app`, `*Api`/`FloraRuntime` из W5); W6 зависит от W4 (общий `:app`).

### W1. Rust: пул API-воркеров + single-flight refresh под параллелью + спека (пункт 1)

Предмет: все асинхронные команды (`session.*`, `api.*`, `fscp.*`, `fscp.v2.*`) исполняет один поток `flora-ffi-worker` (`async_engine.rs`), поэтому экранные GET-запросы стоят в одной FIFO-очереди со скачиванием картинок.

Решение (принято оркестратором, не делегируется):

- `AsyncJob::Api` (`api.request`/`api.upload`/`api.download`) направлять в выделенный пул из `FFI_API_WORKER_THREADS = 4` потоков (`flora-ffi-api-0..3`) с общей FIFO-очередью `Mutex<VecDeque<_>> + Condvar` внутри `async_engine.rs`; единый worker остаётся единственным для `session.*`/`fscp.*`/`fscp.v2.*` (их порядок не меняется). Почему 4: типичный экранный набор — до 4 независимых запросов (conversations/me/feed/медиа) — покрывается без лишней парковки потоков и конкуренции за единственный host-мост; значение константы подтверждается замером на устройстве (Human/device checks).
- Глобальный лимит `FFI_ASYNC_INFLIGHT_LIMIT = 8`, учёт `async_in_flight`, `ffi_cancel`, идемпотентный replay, `finish()`/`emit_blocking()` не меняются. Отменённая до старта API-задача завершается `Completion::Cancelled` без вызова хоста; `pending.forget(request_id)` — после `finish()`.
- `CURRENT_REQUEST` остаётся у single worker (FSCP transport seam); API-путь (`api_proxy::run_api_job`) не обращается к thread-local — подтвердить тестом.
- Контракт доступа потоков пула к `facade`/сессии (M7): потоки `flora-ffi-api-*` не читают и не пишут `CURRENT_REQUEST`; `Engine.facade` (`Arc<Mutex<Option<Facade>>>`) и сессия берутся короткими критическими секциями — под мьютексом только получить/склонировать хэндл, мьютекс и `runtime`/`session`-локи отпускаются до host-вызова (`httpExecute`/`httpTransfer` и т.п.); host-callback и сетевой I/O никогда не выполняются под `runtime`/`session`/`facade`-локом, поэтому 4 API-потока не сериализуются на мьютексе и не блокируют single worker. `finish()`/`emit_blocking()` потокобезопасны под существующим runtime-локом: для каждого `request_id` порядок событий `session.state` (если публикуется) → typed → `command.completed` сохраняется и при одновременном завершении двух API-запросов; события не теряются и не перемешивают `request_id`.
- Refresh single-flight для параллельных API: `refresh_for_api` при активном слоте ждёт завершения refresh (Condvar, ограниченное ожидание не меньше худшего host-таймаута; не под `runtime`/`session`-локом), затем переиспользует результат лидера; если `refresh_epoch` вырос — возвращает `Refreshed` без второго HTTP-запроса (401-retry берёт новый access-токен). Ожидающие делят исход лидера: успех → `Refreshed` с новым токеном; отказ (401 с существующим сбросом сессии или сетевая/transient ошибка) → тот же отказ без собственного `/api/auth/refresh` и без повторного запуска refresh (веер запросов исключён; новый refresh возможен только у нового независимого вызова после освобождения слота). Если ограниченное ожидание Condvar истекло раньше завершения лидера, ожидающий завершает вызов ошибкой таймаута (существующий маппинг таймаута host-вызова) без запуска второго refresh; слот и сброс `SessionInner::refreshing` остаются у лидера. Любое место, сбрасывающее `SessionInner::refreshing`, уведомляет Condvar. Явная команда `session.refresh` при активном слоте по-прежнему отдаёт `rejected` `conflict`.
- `documents/security/ffi_abi.md`: обновить §2 (~строки 92–98 и ~222), раздел «Refresh single-flight» (~611–617) и «API proxy runtime» (~619–630) под новую модель; doc-комментарии в `lib.rs`/`async_engine.rs` — в тон.

DoD:

- тест параллелизма: два `api.request` (и отдельно `api.upload`, `api.download`) исполняются одновременно (host-callback первого блокируется до входа второго) на потоках пула `flora-ffi-api-*`, не на single worker; `api_proxy::run_api_job` не обращается к `CURRENT_REQUEST` thread-local;
- тест refresh (успех): два параллельных API-вызова у границы `expiresAtMs` и после 401 дают ровно один HTTP `/api/auth/refresh`, оба завершаются с новым токеном;
- тест refresh (отказ лидера): при отказе refresh лидера (401 с очисткой сессии и сетевая/transient ошибка) все ожидающие получают тот же отказ, `/api/auth/refresh` ровно один, повторного refresh нет; тест истечения ограниченного ожидания (граница ожидания инъектируема, в тесте — миллисекунды): лидер удерживает слот дольше границы → ожидающий завершается ошибкой таймаута без второго `/api/auth/refresh`;
- тест порядка событий при двух конкурентных API-завершениях (barrier в host-callback): для каждого `request_id` `session.state` (если публикуется) → typed → `command.completed`, события не теряются;
- тест отмены queued API-задачи (`cancelled`, без host-вызова) и отмены во время исполнения;
- все существующие 131 тест крейта зелёные (с `--features fcs2`).

Зона файлов: `products/flora_client/crates/flora_client_ffi/src/async_engine.rs`, `src/session.rs`, `src/runtime.rs`, `src/lib.rs`, `src/api_proxy.rs` (только комментарии при необходимости), `src/session_api_tests.rs`, модульные тесты в этих файлах, `documents/security/ffi_abi.md`.

Гейт: `cargo fmt --all --check`; `cargo clippy -p flora-client-ffi --all-targets --features fcs2 --locked -- -D warnings`; `cargo test -p flora-client-ffi --features fcs2 --locked`; `pwsh ./tools/validate_architecture_rust.ps1`; `npm run doc:lint` (cwd — корень репозитория; W1 правит `documents/security/ffi_abi.md`).
Волна: 1 — Rust-лейн (параллельно с Android-лейном, шаг 1 Android-лейна — W2).
Зависит от: —.

### W2. Keep-alive: регрессионные тесты для 204/304 и transfer (пункт 2)

Предмет: keep-alive уже починен в дереве; закрепить тестами ветки без тела ответа и потоковые запросы.

DoD: в `AndroidHostServicesHttpTest.kt` добавлены тесты: (а) `httpExecute` 204 и 304 на keep-alive-сервере переиспользуют одно соединение; (б) `httpTransfer` download на keep-alive-сервере переиспользует соединение; тестовый сервер считает принятые соединения; если тест вскрыл дефект — починить в `AndroidHostServices.kt` в той же зоне.

Зона файлов: `apps/mobile/android/core/platform/src/test/kotlin/social/flora/platform/AndroidHostServicesHttpTest.kt`, при необходимости `apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidHostServices.kt`.
Гейт: `./gradlew :core:platform:testDebugUnitTest` (cwd `apps/mobile/android`).
Волна: 1 — Android-лейн, шаг 1/7 (Gradle-модуль `:core:platform`).
Зависит от: —.

### W3. Медиа-кэш: индекс диска без contentType + coalescing одинаковых загрузок (пункт 3 + скорость)

Предмет: `AuthMediaLoader.diskCached` работает только при переданном `contentType`; одинаковые параллельные `load(path)` до публикации качают файл дважды.

Решение: ленивый индекс файлов `cacheDir` вида `<64 hex>.<ext>` (строится один раз при первом disk lookup, обновляется при publish, потокобезопасно); lookup по `MediaLogic.sha256Hex(pathAndQuery)`; учитывать `isFile` и `maxDownloadBytes`; single-flight по `pathAndQuery` (второй корутин ждёт результат первого; ошибка не кэшируется) в единственном на процесс экземпляре `AuthMediaLoader` — ленивый singleton `FloraRuntime.mediaLoader` (экраны и загрузчики не создают собственный экземпляр, поэтому coalescing общий для процесса).

DoD: тесты: холодный loader с `contentType = null` отдаёт файл с диска без `api.download`; два параллельных `load` одного пути дают 1 скачивание и оба `Success`; файлы больше `maxDownloadBytes` и несовпадающие имена игнорируются; существующие тесты зелёные.

Зона файлов: `apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/media/AuthMediaLoader.kt`, `apps/mobile/android/core/platform/src/test/kotlin/social/flora/platform/media/AuthMediaLoaderTest.kt`, `apps/mobile/android/app/src/main/java/social/flora/mobile/app/FloraRuntime.kt` (только singleton-точка `mediaLoader`, если её ещё нет).
Гейт: `./gradlew :core:platform:testDebugUnitTest :app:compileDebugKotlin`.
Волна: 2 — Android-лейн, шаг 2/7 (Gradle-модуль `:core:platform`).
Зависит от: W2 (очередь Android-лейна, общий `:core:platform`).

### W4. Экраны: параллельные независимые загрузки + прогрессивные превью чатов (пункт 4 + скорость)

Предмет: `MessagesScreen.fetchAll` (conversations/groups/overlay), `SettingsScreen` (security/feed/privacy), `CommunitiesScreen` (recommended/owned/subscriptions), `PeopleScreen` (независимые пары followers/following и т.п.), `ProfileScreen` (profile/posts) грузят независимые ключи последовательно; `MessagesScreen` применяет расшифрованные превью диалогов только после цикла по всем чатам.

DoD:

- независимые `fetchOrLoad`/`cache.fetch` в перечисленных местах выполняются конкурентно (`coroutineScope` + `async` + `awaitAll`) с сохранением применения результатов (порядок присваивания состояний, семантика ошибок/флагов как раньше);
- конкурентность экранных загрузок проверяется обязательным barrier-тестом общего loader-хелпера (helper выносится в `MessagesLogic.kt` или `.../feature/common/`): два независимых `fetchOrLoad`/`cache.fetch` стартуют до завершения первого (барьер/счётчик стартов), результаты применяются как раньше; тест обязан падать при возврате к последовательному циклу и входит в гейт `:app:testDebugUnitTest`;
- `MessagesScreen`: результаты `controller.loadPreview` применяются в `previewByConversation` по мере готовности (не сбрасывая уже показанные); последовательный порядок FFI-вызовов к общему `controller` сохраняется; логика применения вынесена в чистый helper и покрыта обязательным тестом в `MessagesLogicTest.kt`: после готовности первого превью (второй чат ещё не завершён) его значение уже в состоянии, ранее показанные превью не сбрасываются;
- сигнатуры API не меняются; существующие тесты `:app` зелёные.

Зона файлов: `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/MessagesScreen.kt`, `.../feature/settings/SettingsScreen.kt`, `.../feature/communities/CommunitiesScreen.kt`, `.../feature/people/PeopleScreen.kt`, `.../feature/profile/ProfileScreen.kt`, `.../feature/messages/MessagesLogic.kt`, `.../feature/common/` (общий helper конкурентных загрузок, если выносится), `apps/mobile/android/app/src/testDebug/java/social/flora/mobile/feature/messages/MessagesLogicTest.kt` (обязательно), `apps/mobile/android/app/src/testDebug/java/social/flora/mobile/feature/common/` (тест конкурентного helper-а; новые тестовые файлы в этой зоне).
Гейт: `./gradlew :app:compileDebugKotlin :app:testDebugUnitTest`.
Волна: 6 — Android-лейн, шаг 6/7 (Gradle-модуль `:app`).
Зависит от: W7 (очередь Android-лейна); семантически — W5 (`*Api`/`FloraRuntime` в `:app`).

### W5. `/api/auth/me`: общий single-flight + TTL-кэш (пункт 5)

Предмет: прямые `GET /api/auth/me` в `ProfileApi.getMe`, `SettingsApi.getMe`, `MessagesApi.viewerUserUuid`, `FeedApi.myProfile`, `FloraRuntime.currentOwnerUserUuid` дублируют один запрос (preload PROFILE и SETTINGS, меню, экраны).

Решение: в `FloraApiClient` добавить `suspend fun getAuthMe(force: Boolean = false): ApiResult` (single-flight на in-flight `CompletableDeferred`, TTL `AUTH_ME_TTL_MS = 15_000`, часы инъектируемы в конструктор; почему 15 с: один цикл preload PROFILE/SETTINGS и открытие меню/экранов укладываются в окно и переиспользуют один ответ, а устаревание профиля ограничено 15 с и снимается инвалидацией на смену сессии/мутации) и `fun invalidateAuthMe()`; кэшируется только успешный 2xx-ответ, ошибки не кэшируются; `invalidateAuthMe` сбрасывает кэш и отцепляет in-flight (поздний ответ не пишет в кэш). Перечисленные вызовы переводятся на `getAuthMe()`. `FloraRuntime.wipeSessionStateAsync` и переходы сессии в `observeSessionForPush` (выход из Authenticated и свежий вход) вызывают `apiClient.invalidateAuthMe()`; мутации профиля `SettingsApi.updateProfile`/`deleteAvatar` инвалидируют кэш до повторного `getMe()`; `FloraRuntime.currentOwnerUserUuid` после `storedSessionOwner()` берёт ответ из `getAuthMe()`.

DoD: тесты `FloraApiClientTest`: конкурентные вызовы → 1 `api.request`; истечение TTL → повторный запрос; `invalidateAuthMe` → следующий запрос идёт в сеть; не-2xx не кэшируется; `force = true` обходит кэш; тесты инвалидации: смена/выход сессии (`FloraRuntime.wipeSessionStateAsync` и переходы в `observeSessionForPush` — JVM-тестируемая точка инвалидации/helper) → следующий `getAuthMe()` идёт в сеть; после `SettingsApi.updateProfile`/`deleteAvatar` следующий `getMe()` идёт в сеть, а не отдаёт кэш; grep-проверка полноты перевода: в `apps/mobile/android/app/src/main` и `apps/mobile/android/core/ffi/src/main` вне `FloraApiClient.kt` нет вызова `get("/api/auth/me")` — grep по точному литералу `"/api/auth/me"` (закрывающая кавычка в шаблоне отсекает подпути `/api/auth/me/…`: privacy, security, feed-settings, blocks и т.п.; упоминания в комментариях/KDoc не в счёт; в `ProfileApi`, `SettingsApi`, `MessagesApi`, `FeedApi`, `FloraRuntime` прямых `GET /api/auth/me` нет; результат grep — в отчёте шага); app-тесты зелёные.

Зона файлов: `apps/mobile/android/core/ffi/src/main/kotlin/social/flora/ffi/FloraApiClient.kt`, `apps/mobile/android/core/ffi/src/test/kotlin/social/flora/ffi/FloraApiClientTest.kt`, `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/profile/ProfileApi.kt`, `.../feature/settings/SettingsApi.kt`, `.../feature/messages/MessagesApi.kt`, `.../feature/feed/FeedApi.kt`, `apps/mobile/android/app/src/main/java/social/flora/mobile/app/FloraRuntime.kt`, `apps/mobile/android/app/src/testDebug/java/social/flora/mobile/feature/settings/` (тест инвалидации `SettingsApi`), `apps/mobile/android/app/src/testDebug/java/social/flora/mobile/app/` (тест инвалидации `FloraRuntime`).
Гейт: `./gradlew :core:ffi:testDebugUnitTest :app:compileDebugKotlin :app:testDebugUnitTest`.
Волна: 4 — Android-лейн, шаг 4/7 (Gradle-модули `:core:ffi`, `:app`).
Зависит от: W8 (очередь Android-лейна).

### W6. Preload-стадии: параллельные запросы внутри стадии (скорость)

Предмет: `FloraPreloadRuntime.preload()` выполняет независимые `cache.fetch` последовательно (MESSAGES — 3, SETTINGS — 4, COMMUNITIES — 3, PROFILE/PEOPLE/MUSIC — 2–3).

DoD: внутри стадии независимые `cache.fetch` запускаются конкурентно (`coroutineScope` + `async`), итог стадии — прежнее `all { it != null }`; гейты quiet/serial gap/serializer/route не меняются; тесты `FloraPreloadRuntimeTest` зелёные + тест, что два loader-а одной стадии стартуют до завершения первого.

Зона файлов: `apps/mobile/android/app/src/main/java/social/flora/mobile/preload/FloraPreloadRuntime.kt`, `apps/mobile/android/app/src/testDebug/java/social/flora/mobile/preload/FloraPreloadRuntimeTest.kt`.
Гейт: `./gradlew :app:testDebugUnitTest`.
Волна: 7 — Android-лейн, шаг 7/7 (Gradle-модуль `:app`).
Зависит от: W4 (очередь Android-лейна, общий `:app`).

### W7. FfiClient: единый диспетчер типизированных событий + покрытие backpressure upload/download (скорость + пункт 4)

Предмет: каждая команда запускает свой коллектор `events().collect` и декодирует каждый `api.response` (десятки КБ JSON) ради сравнения `requestId` — при N параллельных запросах O(N) декодирований на событие.

Решение: один диспетчер-коллектор на `FfiClient`, декодирующий каждый кадр один раз и раздающий ожидающим по `requestId` (`CompletableDeferred` типа и завершения); `awaitTyped`/`awaitFscpVoid` ждут свои deferred; сохранить: таймауты/`ffi_cancel`, маппинг `Unavailable`/`TimedOut`/`Cancelled`, порядок «типизированное событие до `command.completed`» в одном poll-батче, игнор чужих/неизвестных `requestId`; ретрай `FFI_BACKPRESSURE` для `api.*` сохраняется.

DoD: новые тесты `FfiClientTest`: interleaved ответы двух параллельных `apiRequest` разводятся по `requestId`; typed+completed в одном батче; `apiDownload` и `apiUpload` при `BACKPRESSURE` ретраятся и завершаются `Completed`; таймаут отменяет команду; существующие `FfiClientCommandsTest`, `FscpCommandsTest`, `FloraApiClientTest` зелёные без ослабления.

Зона файлов: `apps/mobile/android/core/ffi/src/main/kotlin/social/flora/ffi/FfiClient.kt`, `apps/mobile/android/core/ffi/src/test/kotlin/social/flora/ffi/FfiClientTest.kt` (+ `FfiClientCommandsTest.kt`/`FscpCommandsTest.kt` только при адаптации к внутренностям без изменения контрактов).
Гейт: `./gradlew :core:ffi:testDebugUnitTest`.
Волна: 5 — Android-лейн, шаг 5/7 (Gradle-модуль `:core:ffi`).
Зависит от: W5 (W7 DoD требует зелёный `FloraApiClientTest` из W5; общий `:core:ffi`, очередь Android-лейна).

### W8. DPoP: кэш ключевой пары в памяти (скорость)

Предмет: `FloraDpop.ensureKey()`/`sign()` на каждый HTTP-запрос открывают `AndroidKeyStore` и достают запись (`loadKeyStore` + `getEntry`) дважды.

Решение: кэшировать `PrivateKey` и публичные координаты в памяти процесса под существующим `KEY_LOCK`; инвалидировать в `deleteKey()` и при ошибке подписи/`KeyStore` (fail-closed → перезагрузка/генерация на следующем вызове); контракт исключений `DpopException` не меняется.

DoD: повторные `ensureKey()`/`sign()` не вызывают `loadKeyStore`/`getEntry` (проверяемо тестом через seam/счётчик или выделенный helper); `deleteKey()` сбрасывает кэш; fail-closed: ошибка подписи/`KeyStore` сбрасывает кэш, следующий `ensureKey()`/`sign()` снова вызывает `loadKeyStore`/`getEntry` (перезагрузка или генерация), контракт `DpopException` не меняется (тот же тип/маппинг); существующие `FloraDpopTest`/`DpopProofTest` зелёные.

Зона файлов: `apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/FloraDpop.kt`, `apps/mobile/android/core/platform/src/test/kotlin/social/flora/platform/FloraDpopTest.kt`.
Гейт: `./gradlew :core:platform:testDebugUnitTest`.
Волна: 3 — Android-лейн, шаг 3/7 (Gradle-модуль `:core:platform`).
Зависит от: W3 (очередь Android-лейна, общий `:core:platform`).

## Human / device checks (не DoD сабагентов)

- После сборки нативного ядра и установки сборки на устройство `RFCY11L8FDL`: холодный старт с очищенным кэшем vs повторный старт (время до ленты/сообщений/настроек, число запросов); keep-alive на реальном Android `HttpURLConnection`; плавность прокрутки ленты/чатов при параллельной загрузке.

## Required build steps before device check

- `apps/mobile/scripts/build_flora_client_ffi_android.ps1` (пересобрать `libflora_client_ffi.so`, cargo-ndk, `fcs2`) — после W1.
- `npm run mobile:android:install` (debug) или release-сборка.

## Findings

| id | severity | hole_id | plan item | status | evidence |
|----|----------|---------|-----------|--------|----------|
| M1 | major | dep_hidden | Steps W1–W8 — волны и зависимости | applied | `documents/plans/android_network_performance.md` §Steps «Волны и зависимости (M1)» + поля `Волна`/`Зависит от` W1–W8 |
| M2 | major | dod_missing | W1 — refresh single-flight, отказ/таймаут лидера | applied | `documents/plans/android_network_performance.md` §Steps W1 «Решение» (refresh single-flight) и DoD (тесты отказа лидера и таймаута ожидания) |
| M3 | major | dod_missing | W4 — тесты конкурентности и прогрессивных превью | applied | `documents/plans/android_network_performance.md` §Steps W4 — DoD и «Зона файлов» |
| M4 | major | dod_missing | W5 — инвалидация и полнота перевода `/api/auth/me` | applied | `documents/plans/android_network_performance.md` §Steps W5 — DoD (grep сужен до точного литерала `"/api/auth/me"` — вызов `get("/api/auth/me")` вне `FloraApiClient.kt`, без подпутей `/api/auth/me/…` и комментариев/KDoc; тесты инвалидации, grep) и «Зона файлов» |
| M5 | major | dod_missing | W8 — fail-closed тест DPoP | applied | `documents/plans/android_network_performance.md` §Steps W8 — DoD |
| M6 | major | flora_gate_missing | W1 — гейт `npm run doc:lint` | applied | `documents/plans/android_network_performance.md` §Steps W1 — «Гейт» |
| M7 | major | risk_unaddressed | W1 — контракт доступа пула к `facade`/сессии + тест порядка событий | applied | `documents/plans/android_network_performance.md` §Steps W1 — «Решение» (контракт доступа потоков пула) и DoD (тест порядка событий) |

## Model routing

Дата: 2026-12-29. Окружение: нативные сабагенты Zed Agent (`spawn_agent`, список моделей — `list_agents_and_models`). Ограничение пользователя: все строки, включая оркестратора, — единственная текущая модель DeepSeek `opencode/go/deepseek-v4.1-flash` (явно перекрывает матрицу роутера; thinking level фиксирован slug-ом).

| # | Part | Scope | Depends on | Wave | Model (slug) | Thinking | Rationale |
|---|------|-------|------------|------|--------------|----------|-----------|
| 0 | Orchestrator | весь план: 7 волн, приёмка, циклы ревью/ревайз (новый сабагент на цикл) | — | — | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Ограничение пользователя: только текущая модель DeepSeek; оркестратор ведёт волны, гейты и ревью-циклы |
| 1 | W1. Rust: пул API-воркеров + single-flight refresh + спека | `flora_client_ffi` (`async_engine.rs`, `session.rs`, `runtime.rs`, `lib.rs`, `api_proxy.rs`, `session_api_tests.rs`), `documents/security/ffi_abi.md` | — | 1 (Rust-лейн) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Tier A по риску (concurrency/auth single-flight), но по ограничению пользователя — DeepSeek |
| 2 | W2. Keep-alive: регрессионные тесты 204/304 и transfer | `AndroidHostServicesHttpTest.kt`, при необходимости `AndroidHostServices.kt` | — | 1 (Android-лейн, шаг 1/7) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Механические регрессионные тесты по образцу существующих; ограничение пользователя — DeepSeek |
| 3 | W3. Медиа-кэш: индекс диска без contentType + coalescing | `AuthMediaLoader.kt`, `AuthMediaLoaderTest.kt`, `FloraRuntime.kt` (singleton `mediaLoader`) | W2 | 2 (шаг 2/7) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Потокобезопасность кэша и single-flight; ограничение пользователя — DeepSeek |
| 4 | W8. DPoP: кэш ключевой пары в памяти | `FloraDpop.kt`, `FloraDpopTest.kt` | W3 | 3 (шаг 3/7) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Auth/crypto fail-closed инварианты (Tier A), ограничение пользователя — DeepSeek |
| 5 | W5. `/api/auth/me`: общий single-flight + TTL-кэш | `FloraApiClient.kt`, `FloraApiClientTest.kt`, `ProfileApi.kt`, `SettingsApi.kt`, `MessagesApi.kt`, `FeedApi.kt`, `FloraRuntime.kt`, app-тесты | W8 | 4 (шаг 4/7) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Кросс-модульный контракт кэша/инвалидации; ограничение пользователя — DeepSeek |
| 6 | W7. FfiClient: единый диспетчер типизированных событий | `FfiClient.kt`, `FfiClientTest.kt` (+ `FfiClientCommandsTest.kt`/`FscpCommandsTest.kt` только при адаптации) | W5 | 5 (шаг 5/7) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Concurrency/event routing (Tier A по риску), ограничение пользователя — DeepSeek |
| 7 | W4. Экраны: параллельные загрузки + прогрессивные превью | `MessagesScreen.kt`, `SettingsScreen.kt`, `CommunitiesScreen.kt`, `PeopleScreen.kt`, `ProfileScreen.kt`, `MessagesLogic.kt`, `feature/common/`, `MessagesLogicTest.kt`, тесты `feature/common/` | W7, W5 | 6 (шаг 6/7) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | UI-поток и обязательные barrier-тесты; ограничение пользователя — DeepSeek |
| 8 | W6. Preload-стадии: параллельные запросы внутри стадии | `FloraPreloadRuntime.kt`, `FloraPreloadRuntimeTest.kt` | W4 | 7 (шаг 7/7) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Локальная конкурентность по контракту D1; ограничение пользователя — DeepSeek |

Итого 8 частей (+ оркестратор), все — `opencode/go/deepseek-v4.1-flash` по явному ограничению пользователя; дефолтная матрица роутера (Opus/sonnet/terra) не применяется, топ-модели не используются. Критический путь: W1 (Rust) параллельно W2, далее Android-лейн последовательно W3 → W8 → W5 → W7 → W4 → W6 (один Gradle-проект).

## Execution log

Формат: `wave | part # | model slug | subagent id | status | gate | what`.

- Wave 1 | baseline (2026-12-29, HEAD `478bf620` + грязное дерево): Rust test 131 passed, fmt/clippy clean, doc:lint 57 files clean, Gradle `:core:*`/`:app` green (из §Baseline).
- Wave 1 | W1 | `opencode/go/deepseek-v4.1-flash` | impl `b9dfc714`; review c1 `13d3bf06`+`a773d1f6`; revise c1 `70fa0a38`; review c2 `ff1a4341`; revise c2 `b33e5523`; review c3 `dfb523d3` | done | `cargo fmt --all --check` pass; clippy `-D warnings` 0; `cargo test -p flora-client-ffi --features fcs2 --locked` → 148 passed, 0 failed; `pwsh ./tools/validate_architecture_rust.ps1` pass (70 crates); `npm run doc:lint` 57 files clean | Пул `flora-ffi-api-0..3` (`FFI_API_WORKER_THREADS = 4`) для `api.*`; single worker для `session.*`/`fscp.*`/`fscp.v2.*`; refresh single-flight (Condvar, отказ/таймаут лидера, reuse завершённого refresh); `AUTH_MUTATION` guard + bump `session.epoch` на login; 17 новых тестов; `ffi_abi.md` §2/refresh/API proxy обновлены. Review c3 verdict `ready`.
- Инварианты после Wave 1: (1) `api.request/upload/download` — только пул `flora-ffi-api-0..3` (общая FIFO `Mutex<VecDeque> + Condvar`), `session.*`/`fscp.*`/`fscp.v2.*` — single `flora-ffi-worker`; `CURRENT_REQUEST` трогает только single worker. (2) `FFI_ASYNC_INFLIGHT_LIMIT = 8` и ABI-константы/заголовок неизменны. (3) `AUTH_MUTATION` — единственный guard мутаций host TokenStore + commit: порядок локов `auth → session → host`; `session.epoch` бампают `complete_login`/`apply_pending_login`/401-reset/sign_out, успешный refresh 200 бампает только `refresh_epoch`; в `complete_login` epoch pre-check под `AUTH_MUTATION` до `tokens_store`. (4) Refresh single-flight: ожидание на `refresh_ready` Condvar с `REFRESH_WAIT_TIMEOUT_MS = 2×FFI_TRANSPORT_TIMEOUT_MS` (инъекция в тестах), `notify_refresh_waiters()` при каждом сбросе `refreshing`; таймаут ожидания → `FFI_HOST_ERROR` detail `host timeout`.
- Wave 2 | W3 | `opencode/go/deepseek-v4.1-flash` | impl `0f02b7fd`; review c1 `06d072a1`; revise c1 `75b4d82a`; review c2 `c45bee89` | done | `./gradlew :core:platform:testDebugUnitTest :app:compileDebugKotlin --console=plain` → BUILD SUCCESSFUL; `AuthMediaLoaderTest` 18 tests, 0 failures; `:core:platform` 320 tests, 0 failures | Ленивый потокобезопасный индекс `cacheDir` (`<64 hex>.<ext>`, lookup `MediaLogic.sha256Hex`) + disk-hit при `contentType = null` (0 `api.download`); single-flight `inFlightLoads` по `pathAndQuery` с очисткой на ошибке/отмене; `contentTypeForExtension` + тесты round-trip алиасов; 7 новых тестов. Review c2 verdict `ready`. Инвариант: единственный процессный `AuthMediaLoader` — `FloraRuntime.mediaLoader` (lazy, `fromFfiClient`), создаётся один раз и передаётся в `FloraImageStore`/`FloraMediaV2Uploader`/`FloraVoiceStore`; экраны своих экземпляров не создают.
- Wave 3 | W8 | `opencode/go/deepseek-v4.1-flash` | impl `70dd40c1`; review c1 `997f3e7c` | done | `./gradlew :core:platform:testDebugUnitTest --console=plain` → BUILD SUCCESSFUL; `FloraDpopTest` 12 tests, 0 failures; `:core:platform` 330 tests, 0 failures | В `FloraDpop.kt` выделен `DpopKeyStoreCache` + `DpopKeyStoreAccess` seam: кэш `PrivateKey`/координат под `KEY_LOCK`, инвалидация в `deleteKey()` и на ошибках подписи/KeyStore (fail-closed), `DpopException`/wire не менялись; 10 новых тестов. Review c1 verdict `ready` (2 minor без цикла). Инвариант: кэш пары — только под `KEY_LOCK`, `sign()` держит лок только при загрузке ключа; `deleteKey()`/ошибка сбрасывают кэш и следующий вызов перезагружает/генерирует.
- Wave 4 | W5 | `opencode/go/deepseek-v4.1-flash` | impl `42bb0d1e`; review c1 `aab53660`; revise c1 `9bba8cb6`; review c2 `6e8a57a5` | done | `./gradlew :core:ffi:testDebugUnitTest :app:compileDebugKotlin :app:testDebugUnitTest --console=plain` → BUILD SUCCESSFUL; `:core:ffi` 107 tests, `:app` 635 tests, 0 failures | `FloraApiClient.getAuthMe(force)` с single-flight `CompletableDeferred` + TTL 15 с (`AUTH_ME_TTL_MS`) + инъектируемые часы; `invalidateAuthMe()` сбрасывает кэш и отцепляет in-flight (identity-guard, поздний ответ не пишется); кэшируется только успех, ошибки нет; все 5 прямых `get("/api/auth/me")` переведены (`ProfileApi`/`SettingsApi`/`MessagesApi`/`FeedApi`/`FloraRuntime`); инвалидация в `FloraSessionAuthMeCache.onSessionTransition`/`onSessionWipe`, `SettingsApi.updateProfile`/`deleteAvatar`, `ProfileApi.deleteAvatar`; 6+4+3+1 новых теста. Review c2 verdict `ready`.
- Инварианты после Wave 4: (1) `/api/auth/me` — единственный метод `FloraApiClient.getAuthMe(force)`, точный литерал `"/api/auth/me"` в `app/src/main` и `core/ffi/src/main` встречается только в `FloraApiClient.kt` (grep-инвариант). (2) `FloraApiClient.invalidateAuthMe()` — обязательная точка на смене статуса Authenticated (вход/выход/wipe) и после мутаций профиля до повторного `getMe()`. (3) `MessagesTransport.getAuthMe()` дефолт возвращает `ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))`, продовый транспорт делегирует в `api.getAuthMe()`.
- Wave 5 | W7 | `opencode/go/deepseek-v4.1-flash` | impl `c9340f7b`; review c1 `2987b82e` | done | `./gradlew :core:ffi:testDebugUnitTest :app:compileDebugKotlin --console=plain` → BUILD SUCCESSFUL; `:core:ffi` 111 tests, 0 failures | Единый диспетчер-коллектор в `FfiClient.kt` (один `events().collect`, старт с первым waiter / стоп с последним, токен против гонки); `decodeEvent` один раз на кадр + раздача по `requestId` через `CompletableDeferred` (typed + completion); `CommandWaiter`, `awaitHandshake`/`awaitSignOut`/`awaitTyped`/`awaitFscpVoid` на deferred; сохранены таймауты/`ffi_cancel`, маппинг исходов, порядок typed→completed в батче, игнор чужих id, ретрай `FFI_BACKPRESSURE` для api.*; 4 новых теста. Review c1 verdict `ready`. Инвариант: единственный `events().collect` на `FfiClient` — диспетчер; новые команды идут через `CommandWaiter`/`awaitTyped`, а не через собственный коллектор; публичный API `FfiClient` не изменён.
- Wave 6 | W4 | `opencode/go/deepseek-v4.1-flash` | impl `4ceec791`; review c1 `ba7b8d91` | done | `./gradlew :app:compileDebugKotlin :app:testDebugUnitTest --console=plain` → BUILD SUCCESSFUL; `:app` 639 tests, 0 failures | Общий helper `feature/common/ConcurrentLoads.kt` (`loadConcurrently` pair/triple, `coroutineScope` + `async`, порядок результатов как раньше); конкурентные загрузки в `MessagesScreen`/`SettingsScreen`/`CommunitiesScreen`/`PeopleScreen`/`ProfileScreen`; прогрессивные превью сообщений через чистые helpers `messagesPreviewWire`/`messagesPreviewTargets`/`applyMessagesPreview`/`resolveMessagesPreviews` в `MessagesLogic.kt`; barrier-тесты `ConcurrentLoadsTest` (падают при возврате к последовательному циклу) + тест в `MessagesLogicTest`. Review c1 verdict `ready`. Инвариант: независимые экранные загрузки — через `loadConcurrently`; `controller.loadPreview` остаётся последовательным по вызовам, результаты применяются по мере готовности; существующие `MessagesApi`/`*Api` сигнатуры и вёрстка не менялись.
- Wave 7 | W6 | `opencode/go/deepseek-v4.1-flash` | impl `65bd4aa6`; review c1 `17437646` | done | `./gradlew :app:testDebugUnitTest --console=plain` → BUILD SUCCESSFUL; `:app` 641 tests, 0 failures (`FloraPreloadRuntimeTest` 3) | `FloraPreloadRuntime.kt`: `preloadStageLoaders` (`coroutineScope` + `async` + `awaitAll().all { it != null }`) для MESSAGES/SETTINGS/MUSIC/PROFILE; PEOPLE/COMMUNITIES — параллельные `recommended`/`owned`/`me()` с handle-запросами после username; гейты quiet/serial gap/serializer/route не менялись; 2 новых теста (barrier + семантика `all { it != null }`). Review c1 verdict `ready`. Инвариант: итог стадии — `all { it != null }`; гейты D1 и порядок стадий не менялись; при неуспехе `recommended`/`owned` handle-запросы могут стартовать параллельно (решение оркестратора: приемлемо, D1 short-circuit не требует, результат стадии тот же).
- Final verification (2026-12-29): `cargo fmt --all --check` → pass; `cargo clippy -p flora-client-ffi --all-targets --features fcs2 --locked -- -D warnings` → 0 warnings; `cargo test -p flora-client-ffi --features fcs2 --locked` → 148 passed, 0 failed; `pwsh ./tools/validate_architecture_rust.ps1` → pass (70 crates); `npm run doc:lint` → 57 files, 0 broken links, 0 violations; `./gradlew :core:ffi:testDebugUnitTest :core:platform:testDebugUnitTest :app:compileDebugKotlin :app:testDebugUnitTest --console=plain` → BUILD SUCCESSFUL (`:core:ffi` 111 tests, `:core:platform` 330 tests, `:app` 641 tests, 0 failures).
- Итоги циклов ревью: план — review c1 `revise` (M1–M7) → revise → delta review c2 `revise` (M4) → revise → delta review c3 `ready`; код — W1 review×3 + revise×2 (`ready`), W2 review×1 (`ready`), W3 review×2 + revise×1 (`ready`), W8 review×1 (`ready`, 2 minor без цикла), W5 review×2 + revise×1 (`ready`; C3/C4 skipped обоснованно), W7 review×1 (`ready`), W4 review×1 (`ready`), W6 review×1 (`ready`). Все сабагенты и оркестратор — `opencode/go/deepseek-v4.1-flash` (ограничение пользователя). Пропущенные minor-наблюдения: W8 — неиспользуемые error-хуки в тест-фейке и нет потокового теста `KEY_LOCK`; W5 — `force=true` стирает валидный кэш до сети (сохранён join-in-flight), `storedSessionOwner()` не мемоизирован в `pushOwnerUserUuid`.
- Human/device checks (не DoD сабагентов): требуют пересборки нативного ядра `apps/mobile/scripts/build_flora_client_ffi_android.ps1` (cargo-ndk, `fcs2`) после W1 и установки `npm run mobile:android:install` / release-сборки на `RFCY11L8FDL`; затем холодный/повторный старт, число запросов, keep-alive на реальном `HttpURLConnection`, плавность ленты/чатов. UI-проверка в браузере к нативному Android неприменима; поведение превью/загрузок покрыто JVM-тестами (`ConcurrentLoadsTest`, `MessagesLogicTest`), визуальная приёмка — на устройстве.
