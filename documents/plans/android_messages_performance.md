# Android: скорость «Сообщений» — план работ

Статус: rev 3
Дата: 2026-12-29
План-пакет: этот файл; ledger — `## Findings` ниже.

## Goal

Нативное Android-приложение (`apps/mobile/android`) и Rust-ядро `flora-client-ffi` открывают «Сообщения» (список чатов с превью и тред) максимально быстро: убраны повторные provisioning/history-sync на каждый вход, блокировка загрузки треда на FSCP-проверке, повторные FFI-декрипты превью/сообщений, тяжёлая персистенция v2-стора после каждого сообщения и повторное открытие AndroidKeyStore на каждую запись.

Критерии готовности цели (каждый проверяем гейтом или тестом):

1. Повторный вход в список «Сообщений» или в тред (новый экран/новый `FscpController`) не запускает повторно `fscp.resolve`/`deviceList`/`deviceBundle`/`restoreKeyBackup`/`historyBackup.sync`: settled-вердикт берётся из процессного owner-keyed кэша `FscpBootstrapCache` (TTL 60 с, инъектируемые часы, инвалидация на wipe/явные действия/неуспех); первый вход не ждёт `historyBackup.sync` в хвосте provision, а `restoreKeyBackup` на активном устройстве не вызывается повторно, пока owner отмечен в процессном маркере `restoredKeyBackupOwners` (ошибка восстановления допускает повтор).
2. Открытие треда не блокируется FSCP-проверкой: страница истории запрашивается сразу (без ожидания сетевого `loadConversations` до `loadMessages`), строки показываются до завершения расшифровки; расшифровка идёт последовательно (порядок FFI-вызовов FSCP сохранён) вне main-потока, результаты публикуются прогрессивно; cached- и fresh-страницы не расшифровываются дважды; `markConversationRead` не задерживает показ и `loading = false`.
3. Превью списка и повторно открытые wire не вызывают повторный FFI-декрипт: процессный memory-only кэш превью и реально расшифрованных wire (owner-keyed, bounded, очищается на logout/wipe); `resolveMessagesPreviews` пропускает уже разрешённые цели и подхватывает кэш; кэш превью не используется для пропуска реального `receiveDm`.
4. Rust: no-op replay/duplicate исходы `fscp.v2.receiveDm` не перезаписывают v2-стор (как и гарантирует ядро: «mutate nothing»), при `Opened`/ошибках персист сохраняется; `AndroidStateStore` кэширует AES-ключ AndroidKeyStore (fail-closed: ошибка шифра/Keystore сбрасывает кэш и возвращает `null` по контракту).
5. `FscpV2HistoryBackupSession`: `requestSync` — fire-and-forget single-flight без блокировки provision; повторный `sync` с неизменной `historyRevision` не переоткрывает/не мержит запись (при отсутствии pending); тяжёлая крипта (`createHistoryBackupKeyMaterialV2`, `openHistoryBackupRecordWithKeyV2`, `mergeHistoryBackupEntriesWithKeyV2`) выполняется вне main-потока (`Dispatchers.Default`).
6. Все гейты зелёные: Rust-крейт (`fmt`, `clippy -D warnings`, `test --features fcs2 --locked`), Kotlin-модули (`:core:platform`, `:core:ffi`, `:app`), `tools/validate_architecture_rust.ps1`, `npm run doc:lint`.

## Non-goals

- Backend, публичный HTTP-контракт API, схема БД и миграции не меняются (серверное узкое место `peer_rows`/`can_see_online` зафиксировано в §Flagged как отдельное решение для человека).
- ABI-константы (`FFI_ASYNC_INFLIGHT_LIMIT = 8`, `FFI_MAX_PAYLOAD`, C-заголовок `flora_client_ffi.h`), сгенерированные контракты и wire-формат FSCP v1/v2 не меняются.
- iOS/Expo/RN-исходники и `apps/web` не трогаются.
- Вёрстка и дизайн экранов не меняются; меняется порядок/параллельность загрузки и момент появления данных.
- Новые зависимости (Cargo/npm/Gradle) запрещены.
- Кэши расшифрованного контента — только в памяти процесса (без диска и логов), очищаются на logout/wipe.
- `git commit`/`git push` не выполняются.

## Constraints

- Модель: только текущая DeepSeek (`opencode/go/deepseek-v4.1-flash`) для оркестратора и каждого сабагента — явное ограничение пользователя, перекрывает выбор моделей роутера.
- Рабочее дерево содержит чужие незакоммиченные изменения (apps/web/*, apps/gov/*, app/build.gradle, app.json, `feature/messages/FscpController.kt`, `FscpLogic.kt`, `MessagesThreadScreen.kt` и их тесты, `documents/security/fscp_v2.md`, `packages/flora_client_core/**`, `products/flora_client/.../fscp_v2*`, `products/fscp/**`, migrations), а также результат прошлого плана (`documents/plans/android_network_performance.md`). Чужие изменения в `FscpController.kt`/`FscpLogic.kt`/`MessagesThreadScreen.kt` сохранять и не откатывать; правки этого плана — минимальным diff поверх текущего дерева.
- Границы: `flora-client-ffi` остаётся единственным владельцем транспорта/сессии/FSCP-ядра; UI не получает ключи/секреты; FFI ABI не меняется.
- Инварианты прошлого плана сохраняются: пул `api.*` из 4 потоков, single FIFO `flora-ffi-worker` для `session.*`/`fscp.*`/`fscp.v2.*`, единый диспетчер событий `FfiClient`, `getAuthMe` TTL-кэш, `AuthMediaLoader` singleton, `FloraDpop` кэш ключа.
- Никаких `TODO`/`unimplemented!`/закомментированных тестов/ослабления существующих проверок; тесты только аддитивно.

## Normative sources

- `agents.md`, `architecture.md`
- `apps/mobile/agents.md` (native Android target; FFI — единственный транспорт)
- `/flora-fscp-e2e` (обязательный скилл перед S1 и S3; проектный: `.agents/skills/flora-fscp-e2e/SKILL.md` — инварианты receive replay «mutate nothing», key backup restore, history backup v2)
- `documents/security/ffi_abi.md` (модель воркеров/очередей, `fscp.v2.*`)
- `documents/security/fscp_v2.md` (receive replay mutates nothing, history backup v2)
- `documents/preload/android.md` (D1 preload-контракт)
- `documents/plans/android_network_performance.md` (сделанные инварианты и гейты)

## Baseline (до волн, 2026-12-29, HEAD `478bf620` + грязное дерево + прошлый план)

- Прошлый план исполнен: Rust `flora-client-ffi` 148 тестов зелёные, `:core:ffi` 111, `:core:platform` 330, `:app` 641; release-сборка установлена на устройство (устройство сейчас не в adb; device checks — вне DoD).
- Диагностика «Сообщений» (текущее дерево):
  - `MessagesFscpHost.kt:22` создаёт новый `FscpController` на каждый экран; `FscpController.kt:344-399` на каждый вход зовёт `resolve` + `provisioner.provision`.
  - `FscpV2Provisioner.kt:93-119,129-220`: каждый проход — `deviceBundles` (FFI), `deviceList` (HTTP), `deviceBundle` (HTTP), `restoreKeyBackup` (FFI, сеть+Argon2id на единственном `flora-ffi-worker`), затем awaited `historyBackup.sync()` (HTTP GET + Argon2id/открытие записи до 4096 entries).
  - `MessagesScreen.kt:340-354`: превью ждут `!fscpChecking`; `MessagesLogic.kt:521-534` — последовательный цикл по всем чатам без кэша; `FscpController.kt:1038-1072` — `_state.update` на каждое превью.
  - `MessagesThreadScreen.kt:394-398`: загрузка треда полностью заблокирована `if (fscpChecking) return`; `:411-427` — сетевой `loadConversations` awaited до `loadMessages`; `:334-345` — 20 последовательных `receiveWire` в main-контексте; `:436-468` — cached- и fresh-страницы расшифровываются дважды; `:470-474` — `markConversationRead` awaited до `loading=false`.
  - Rust: `async_engine.rs:505-510` + `fscp_v2_jobs.rs:1061-1073` — после каждого `V2ReceiveDm` (даже replay/duplicate) полный `persist_if_loaded` → `export_persisted_json` + `state_store::save`; `AndroidStateStore.kt:53-63` → `androidKeystoreAesKey` (`AndroidKeystoreKeys.kt:13-29`) загружает `AndroidKeyStore` на каждый seal/unseal.
  - `FscpV2HistoryBackupSession.kt:187-280,405-419`: `sync` без пропуска неизменённой записи; `openHistoryBackupRecordWithKeyV2`/`createHistoryBackupKeyMaterialV2` — синхронная крипта в контексте вызывающего (для provision — main).
- Гейты baseline: см. прошлый план; Rust test 148 passed; doc:lint 57 files clean; Gradle `:core:ffi`/`:core:platform`/`:app` green.

## Steps

**Волны и зависимости:**

- **Волна 1 (параллельно):** S1 (Rust `flora-client-ffi`, Cargo) и S2 (Android `:core:platform`, Gradle) — зоны не пересекаются (Rust vs Android Gradle).
- **Волны 2–4 (Android-лейн, строго последовательно, один Gradle-проект):** S3 (волна 2) → S4 (волна 3) → S5 (волна 4). Общие файлы `FscpController.kt` (S3, S4) и `MessagesLogic.kt` (S4, при необходимости S5) — поэтому только последовательно; следующий шаг стартует после зелёного гейта предыдущего.
- **Явные зависимости:** S3 зависит от S2 (общий `:core:platform` в цепочке сборки `:app`); S4 зависит от S3 (кэш контроллера/состояния); S5 зависит от S4 (кэш расшифрованных wire) и S3 (bootstrап-кэш).

### S1. Rust FFI: no-op `receiveDm` не перезаписывает v2-стор (пункт 4 Rust)

Предмет: `async_engine.rs:505-510` оборачивает `V2ReceiveDm` в `persist_after`, который после каждого вызова (включая replay/duplicate, которые по контракту ядра `flora_client_fscp/src/v2.rs:1358-1367,1511-1530` ничего не мутируют) делает полный `persist_if_loaded` (`export_persisted_json` + seal + запись файла).

Решение:
- Для `V2ReceiveDm` не вызывать `persist_if_loaded`, если исход — `JobOutcome::V2Received(dto)` с no-op исходом (`Stored`/`Duplicate`; проверить маппинг DTO `FscpV2ReceiveOutcome` и считать no-op только варианты, для которых ядро документирует «mutate nothing»). Для `Opened` и для ошибок/остальных исходов персист сохраняется как раньше (первый контакт может успеть записать handshake-сессию до ошибки).
- Остальные `persist_after`-джобы не меняются. Реализовать через отдельную обёртку/предикат в `fscp_v2_jobs.rs`/`async_engine.rs` с комментарием-ссылкой на инвариант ядра (`v2.rs` replay gate).
- `documents/security/ffi_abi.md` не меняется (поведение не входит в ABI; при необходимости — только комментарий в коде).

DoD:
- тест, доказывающий, что повторный/replay `fscp.v2.receiveDm` (исход `Stored`) не вызывает host-сохранение состояния (через существующий тестовый seam/счётчик `state_store`/host callback; если такого seam нет — добавить тестовый хук/чистый предикат плюс модульный тест обёртки), а `Opened` и ошибочный путь персист вызывают;
- существующие 148 тестов крейта зелёные (`--features fcs2 --locked`).

Зона файлов: `products/flora_client/crates/flora_client_ffi/src/async_engine.rs`, `src/fscp_v2_jobs.rs`, тесты в этих файлах или `src/session_api_tests.rs`/`src/lib.rs` (только тесты; чужие fscp_v2-хунки в `lib.rs` сохранить).
Гейт: `cargo fmt --all --check`; `cargo clippy -p flora-client-ffi --all-targets --features fcs2 --locked -- -D warnings`; `cargo test -p flora-client-ffi --features fcs2 --locked`; `pwsh ./tools/validate_architecture_rust.ps1`; `npm run doc:lint` (корень).
Волна: 1 (Rust-лейн).
Зависит от: —.

### S2. AndroidStateStore: кэш AES-ключа AndroidKeyStore (пункт 4 Android)

Предмет: `AndroidStateStore.seal/unseal` на каждый вызов вызывают `androidKeystoreAesKey(KEY_ALIAS)` (`AndroidKeystoreKeys.kt:13-29`), который открывает `AndroidKeyStore` и делает `getKey` — на каждое сохранение v2-стора (до 20+ раз на открытие треда).

Решение:
- Кэшировать `SecretKey` в памяти процесса под отдельным локом (`@Volatile`/synchronized) с fail-closed инвалидацией: любая ошибка `Cipher.init/doFinal`/получения ключа сбрасывает кэш и возвращает `null` (контракт `seal/unseal` не меняется); следующий вызов перезагружает/создаёт ключ.
- Тестируемость на JVM: внутренний seam доступа к ключу/шифру (по образцу `DpopKeyStoreAccess` из `FloraDpop.kt`) или инъектируемый key-provider; production-путь без изменений поведения.
- `AndroidKeystoreKeys.kt` не меняет контракт `androidKeystoreAesKey` (или кэш живёт в `AndroidStateStore`).

DoD:
- тест: повторные `seal`/`unseal` не вызывают повторную загрузку ключа (счётчик на seam); ошибка шифра/провайдера сбрасывает кэш, следующий вызов снова загружает ключ и контракт `null`/fail-closed сохранён; существующие `AndroidStateStoreTest` и тесты `:core:ffi` (baseline 111) зелёные.

Зона файлов: `apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidStateStore.kt`, `AndroidKeystoreKeys.kt` (только при необходимости seam), `apps/mobile/android/core/platform/src/test/kotlin/social/flora/platform/AndroidStateStoreTest.kt` (новые тесты можно в отдельном файле в этом каталоге).
Гейт: `./gradlew :core:platform:testDebugUnitTest :core:ffi:testDebugUnitTest` (cwd `apps/mobile/android`).
Волна: 1 (Android-лейн, шаг 1/4).
Зависит от: —.

### S3. FSCP: кэш settled-вердикта + разгрузка provisioning/history-sync (пункт 1)

Предмет: каждый вход в список/тред создаёт новый `FscpController` (`MessagesFscpHost.kt:22`) и запускает `refreshBootstrapState()` → `loadBootstrapVerdict()` (`FscpController.kt:344-399`) → `client.resolve` + `provisioner.provision(owner)`; `provision` (`FscpV2Provisioner.kt:93-119`) каждый раз делает `deviceBundles`/`deviceList`/`deviceBundle`/`restoreKeyBackup` и awaited `historyBackup.sync()`. Из-за `if (fscpChecking)` (`MessagesScreen.kt:344`, `MessagesThreadScreen.kt:398`) это блокирует превью и загрузку треда.

Решение:
- Процессный `FscpBootstrapCache` (новый internal-класс в `feature/messages/`, владелец — `FloraRuntime`, передаётся в `FscpController.real` через `rememberFscpController`; `FscpController.forTest` по умолчанию получает свежий/локальный кэш, чтобы тесты не делили состояние): owner-keyed кэш settled-вердикта (`status: FscpBootstrapStatus`, `provisioning: FscpProvisioningState`, `backup: FscpBackupUiState?`, `atMs`), TTL `FSCP_BOOTSTRAP_CACHE_TTL_MS = 60_000L`, инъектируемые часы. `refreshBootstrapState()` при свежем попадании сразу выставляет state (`initialCheck = SETTLED`, значения из кэша) и возвращает статус без `client.resolve`/`provisioner.provision`; при промахе — текущий путь, результат кэшируется только если check settled (транзиентные `FAILED`/`NO_USER` не кэшируются). Инвалидация/обновление: `FloraRuntime.wipeSessionStateAsync` (рядом с вызовом `FscpController.clearSharedSessionState()`) очищает кэш; явные действия (`retryProvisioning`, `publishOrRetryBootstrap`, `rotateKeyBackupPassphrase`, `restoreKeyBackup`, unlock/restore-password, ручной retry provisioning) обходят кэш, сбрасывают/обновляют его результатом; истечение TTL или другой owner — промах.
- `FscpV2Provisioner.provision`: убрать awaited `historyBackup?.sync(...)` из хвоста; вместо этого `historyBackup?.requestSync(owner, fallbackPassword = ...)` — неблокирующий запрос фоновой синхронизации (см. S3 п.3). В ветке `"active"` не вызывать `restoreKeyBackup` повторно, если owner уже есть в маркере `restoredKeyBackupOwners: MutableSet<String>` (owner-keyed, под локом) процессного экземпляра `FscpV2Provisioner`, которым владеет `FloraRuntime.v2Provisioner` (новый `FscpController` и вход после истечения TTL используют тот же экземпляр и маркер): маркер ставится только после успешного `restoreKeyBackup`, ошибка маркер не ставит и оставляет повтор на следующем проходе; первый проход (owner не в маркере) вызывает `restoreKeyBackup` как раньше. `restorePassword` читается только в `activateWithoutApproval` и на active-ветку не влияет (успешное восстановление там также отмечает owner в маркере). Поведение и внешние исходы `FscpProvisioningState` не меняются.
- `FscpV2HistoryBackupSession`: добавить `fun requestSync(owner, primaryKeyEpochId: String? = null, fallbackPassword: String? = null)` — запускает `syncInternal` в собственном `scope` с single-flight (не создаёт второй параллельный sync; ошибки глотаются как в `sync`); в `syncLocked` после `fetchHistoryBackupRecordV2`: если запись не изменилась с последнего успешного открытия (`record.historyRevision == state.openedRevision`, хранить `openedRevision: Long?` и сбрасывать в `reset()`), не переоткрывать и не мержить её (pending-flush при этом по-прежнему выполняется); при успешном открытии обновлять `openedRevision`; тяжёлые синхронные вызовы (`createHistoryBackupKeyMaterialV2`, `openHistoryBackupRecordWithKeyV2`, `mergeHistoryBackupEntriesWithKeyV2`) выполнять внутри `withContext(Dispatchers.Default)` (диспетчер инъектируем для тестов или константа; контекст вызывающего не блокируется).
- `FloraRuntime`: `internal val fscpBootstrapCache` + очистка в `wipeSessionStateAsync` рядом с `FscpController.clearSharedSessionState()`/`v2HistoryBackup.reset()`/`v2Provisioner.resetRestoredKeyBackupOwners()`; `MessagesFscpHost.rememberFscpController` передаёт кэш в `FscpController.real`.
- `documents/security/ffi_abi.md`/`fscp_v2.md` не меняются (семантика wire не меняется; при необходимости — doc-комментарий в Kotlin).

DoD:
- `FscpBootstrapCache`/`FscpController` тесты: второй `refreshBootstrapState()` нового контроллера с тем же owner в пределах TTL не вызывает `gateway.resolve` и `provisioner.provision`, сразу даёт `SETTLED`/тот же provisioning/status/backup; истечение TTL → полный проход; `clear`/wipe → промах; неуспешный/транзиентный verdict не кэшируется; явные действия (`retryProvisioning`, `rotateKeyBackupPassphrase`, `restoreKeyBackup`) обходят/сбрасывают кэш.
- `FscpV2Provisioner`/`FscpController` тесты: `provision` не ждёт `historyBackup.sync` (sync запрошен асинхронно/через `requestSync`, возврат не зависит от его завершения); на active-устройстве с уже восстановленным ключом (owner в маркере `restoredKeyBackupOwners`) `restoreKeyBackup` не вызывается, первый проход вызывает; новый `FscpController` и вход после истечения TTL используют тот же процессный `FloraRuntime.v2Provisioner` и не зовут `restoreKeyBackup`, пока owner в маркере; `resetRestoredKeyBackupOwners()` (wipe) сбрасывает маркер → следующий проход вызывает `restoreKeyBackup`; ошибка restore маркер не ставит и допускает повтор.
- `FscpV2HistoryBackupSession` тесты: `requestSync` single-flight (два вызова → один sync); повторный `sync` с неизменной `historyRevision` не вызывает открытие/мерж (счётчик seam/инъектируемой open-функции); `reset()` сбрасывает `openedRevision`; существующие тесты сессии/провижинера/контроллера зелёные.
- все `:app` тесты зелёные (baseline 641).

Зона файлов: `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/FscpController.kt`, `FscpV2Provisioner.kt` (включая `resetRestoredKeyBackupOwners()`), `FscpV2HistoryBackupSession.kt`, `MessagesFscpHost.kt`, новый файл `FscpBootstrapCache.kt` (в том же пакете), `apps/mobile/android/app/src/main/java/social/flora/mobile/app/FloraRuntime.kt`; тесты в `apps/mobile/android/app/src/testDebug/java/social/flora/mobile/feature/messages/` (`FscpControllerTest.kt`, `FscpV2ProvisionerTest.kt`, `FscpV2HistoryBackupSessionTest.kt`, новый `FscpBootstrapCacheTest.kt`).
Гейт: `./gradlew :app:compileDebugKotlin :app:testDebugUnitTest --console=plain` (cwd `apps/mobile/android`).
Волна: 2 (Android-лейн, шаг 2/4).
Зависит от: S2 (очередь Android-лейна), семантически — S1 не требуется.

### S4. Кэши превью/расшифрованных wire + пайплайн превью списка (пункт 3)

Предмет: `MessagesScreen.kt:340-354` перезапускает `resolveMessagesPreviews` на каждое изменение `conversations`/readiness и на каждый вход (новый `previewByConversation` через `remember(fixture)`), `MessagesLogic.kt:521-534` идёт по всем целям последовательно и всегда вызывает `controller.loadPreview` (FFI `receivePreview` с `preview_clone` всего стора), а `FscpController.receiveWire` при каждом открытии/повторе заново вызывает `receiveDm` (FFI + персист).

Решение:
- Процессный memory-only кэш `FscpMessageCache` (новый internal-класс в `feature/messages/`, владелец — `FloraRuntime` по модели `FscpBootstrapCache` S3: `internal val fscpMessageCache`, передаётся в `FscpController.real` через `rememberFscpController`, `FscpController.forTest` по умолчанию получает свежий/локальный кэш; очистка в `FloraRuntime.wipeSessionStateAsync` рядом с `FscpController.clearSharedSessionState()`; owner-keyed, synchronized, bounded — например, ≤512 wire-записей и ≤256 превью на owner, вытеснение старых):
  - `previewCache`: `owner + wireHash(wire)` → терминальный `FscpPreviewUiState` (`Ready/Media/Voice/Passthrough/Unavailable/OwnOtherDevice`; `Decrypting`/`Failed` не кэшируются, чтобы ошибки могли повториться);
  - `receivedCache`: `owner + wireHash(wire)` → `FscpReceiveUiOutcome.Opened`-совместимый контент (text/images/voices + sender facts), заполняется **только** после успешного реального `gateway.receiveDm` (`Opened`/`Stored` с контентом) в этом процессе; используется для повторного `receiveWire` без FFI; `previewCache` не является источником для `receiveWire` (preview-клон не продвигает ratchet/replay).
  - Хэш wire: `MediaLogic.sha256Hex(wire)` или existing helper `historyWireHashV2(wire)` (использовать существующий, не изобретать новый; ключ — owner + hash).
- `FscpController.loadPreview`: при попадании в `previewCache` вернуть значение без `gateway.receiveDmPreview` и без тяжёлой работы; после успешного терминального результата (из own-plaintext, `receiveDmPreview`, history-fallback) записать в `previewCache`; `_state.preview` обновлять только при изменении `flowStatus` (сохранив существующую семантику для тестов/banner). `receiveWire`: после own-plaintext проверки проверить `receivedCache`; на успешном реальном `receiveDm` (Opened/Stored) заполнить `receivedCache` и (если есть рендеримый контент) `previewCache`; ошибки/rebind не кэшировать.
- `MessagesLogic.resolveMessagesPreviews`: не вызывать `loadPreview` для целей, у которых `initial[conversationUuid]` уже в терминальном состоянии (`Ready/Media/Voice/Passthrough/Unavailable/OwnOtherDevice`), повторять только отсутствующие/`Decrypting`/`Failed`; порядок целей сохраняется; `onPreview` вызывается для реально обновлённых. Добавить чистую функцию для подмешивания кэшированных превью (`messagesPreviewsWithCache`/аналог) и использовать её в `MessagesScreen`: при входе/изменении `conversations` заполнить `previewByConversation` кэшем до `resolveMessagesPreviews`, чтобы повторный вход/refresh не мигал и не вызывал FFI.
- `MessagesScreen`: мемоизировать `listRows`/`rowsFor` через `remember(conversations, groups, overlay, sortBy, folderId, ...)` (без изменения результата), чтобы обновления превью не пересчитывали сортировку/фильтры строк; эффект превью продолжает зависеть от `fscpReadiness`/`fscpChecking` (гейт на bootstrap остаётся, но bootstrap-кэш S3 делает его мгновенным на повторном входе), при этом при `fscpChecking` не очищать уже показанные кэшированные превью.

DoD:
- тесты `FscpMessageCache`: owner-scoping, bounded eviction, clear; `previewCache` не влияет на `receiveWire`;
- тесты `FscpController` (новый тестовый файл в пакете `feature/messages` или `FscpControllerTest.kt` с сохранением чужих хунков): повторный `loadPreview` того же wire не вызывает `gateway.receiveDmPreview`; после успешного `receiveWire` повторный `receiveWire` того же wire не вызывает `gateway.receiveDm`; ошибка/failed не кэшируется (повторный вызов идёт в gateway); `FloraRuntime.wipeSessionStateAsync` (рядом с `clearSharedSessionState`) очищает кэш; `forTest` по умолчанию получает свежий кэш и не делит состояние между тестами;
- тесты `MessagesLogicTest`: `resolveMessagesPreviews` пропускает терминальные цели и вызывает `loadPreview` только для новых/`Decrypting`/`Failed`; кэш-подмешивание заполняет карту терминальными значениями; существующие тесты превью зелёные;
- `:app` тесты зелёные (baseline 641).

Зона файлов: новый файл `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/FscpMessageCache.kt` (или аналогичное имя в этом пакете), `FscpController.kt`, `MessagesLogic.kt`, `MessagesScreen.kt`, `apps/mobile/android/app/src/main/java/social/flora/mobile/app/FloraRuntime.kt`, `MessagesFscpHost.kt` (проводка `fscpMessageCache`), `apps/mobile/android/app/src/testDebug/java/social/flora/mobile/feature/messages/MessagesLogicTest.kt`, новый тест `FscpMessageCacheTest.kt`/`FscpControllerMessageCacheTest.kt` (в тестовом пакете `feature/messages`), при необходимости `FscpControllerTest.kt` (только добавления).
Гейт: `./gradlew :app:compileDebugKotlin :app:testDebugUnitTest --console=plain`.
Волна: 3 (Android-лейн, шаг 3/4).
Зависит от: S3 (очередь Android-лейна; кэш контроллера/проводка кэша bootstrap).

### S5. Тред: загрузка без ожидания FSCP, прогрессивная расшифровка вне main, дедуп кэш+сеть (пункт 2)

Предмет: `MessagesThreadScreen.kt:394-398` не грузит тред пока `fscpChecking`; `:411-427` ждёт сетевой `loadConversations` до `loadMessages`; `:332-381` последовательно мапит/расшифровывает все сообщения синхронно в main-контексте и применяет `messages = mapped` одним списком в конце; `:436-468` расшифровывает cached-страницу и затем fresh-страницу заново; `:470-474` ждёт `markConversationRead` до `loading = false`.

Решение:
- Разделить загрузку страницы и расшифровку:
  - эффект загрузки (`LaunchedEffect(conversationUuid, fixtureMode)`) не зависит от `fscpChecking`: сразу показывает `dataCache.peek(threadKey)` (если есть), параллельно/без последовательного ожидания сетевого `loadConversations` запрашивает `api.loadMessages`; peer для `otherUserUuid` берётся из `seededPeer`/`dataCache.peek(MESSAGES_CONVERSATIONS)` (сетевой refresh conversations — отдельно/параллельно, не на критическом пути); при отсутствии peer допускается запрос без `otherUserUuid` (как для deep link); результат страницы сохраняется в состоянии сырых сообщений (raw page) + `loading` снимается по мере готовности (кэш → сразу, сеть → по приходу).
  - эффект расшифровки (ключи: raw page + `fscpReadiness`/`fscpChecking`) выполняется только когда `!fscpChecking` (bootstrap-кэш S3 делает повторный вход мгновенным); при неготовности FSCP строки уже отображаются в существующем состоянии расшифровки/плейсхолдере (не блокируя fetch/render; если UI-модель `ThreadDecryptState` не имеет pending-состояния — использовать существующее поведение placeholder до первой расшифровки, но не держать `loading`/сетевой fetch).
  - расшифровка: маппинг DTO, парсинг wire/plaintext, `controller.receiveWire` (строгий последовательный порядок вызовов для сохранения ratchet/replay-порядка) выполнять вне main (`withContext(Dispatchers.Default)`), публиковать обновление `messages` на main прогрессивно (по сообщению или небольшими батчами), сохраняя итоговый порядок `buildThreadRowsNewestFirst`; никакой синхронной тяжёлой работы (JSON/крипта/Keystore) на main.
- Дедуп cached+fresh: объединять страницы по `messageUuid` (fresh приоритетнее, порядок сохраняется), расшифровывать только новые/не расшифрованные сообщения; повторно использовать `receivedCache` S4 для уже открытых в процессе wire; добавить чистые helpers (`mergeThreadPages`/`threadDecryptTargets`/прогрессивное применение) в `ThreadLogic.kt` с тестами.
- `loadFloraViewerUuid` получать один раз на загрузку (кэш auth/me/dataCache), не внутри цикла/на каждый элемент; `markConversationRead` запускать после показа сообщений (не await до `loading=false`), инвалидацию `MESSAGES_CONVERSATIONS` делать по завершении markRead.
- Сохранить существующий контракт экрана: отправка/ответы/медиа/голос/ошибки загрузки, `loadError`, `hadRawMessages`, `latestPeerWire`, `refreshIdentityWarnings` после расшифровки; fixture-режим без изменений.

DoD:
- тесты чистых helpers в `MessagesThreadLogicTest.kt`: merge cached+fresh без дублей и с сохранением порядка; список целей расшифровки исключает уже расшифрованные `messageUuid`/wire; прогрессивное применение содержит первое расшифрованное сообщение до готовности второго (fake gateway с гейтом/`CompletableDeferred`) — обязательный тест;
- тест/проверка (через выделенный suspend-хелпер загрузки или fake API/controller), что fetch страницы стартует и отдаёт строки до готовности FSCP-проверки, а расшифровка запускается после неё; `markConversationRead` не задерживает снятие `loading` (вызов уходит после публикации сообщений); ошибка fetch/расшифровки сохраняет прежнюю семантику (есть `loadError`/`hadRawMessages`, cached-страница остаётся видна);
- existing `:app` тесты зелёные (baseline 641) + новые.

Зона файлов: `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/MessagesThreadScreen.kt`, `.../feature/messages/ThreadLogic.kt`, `.../feature/messages/MessagesLogic.kt` (только если нужен общий helper; не менять контракты S4), `apps/mobile/android/app/src/testDebug/java/social/flora/mobile/feature/messages/MessagesThreadLogicTest.kt` (+ новый тестовый файл в этом пакете при необходимости).
Гейт: `./gradlew :app:compileDebugKotlin :app:testDebugUnitTest --console=plain`.
Волна: 4 (Android-лейн, шаг 4/4).
Зависит от: S4 (кэш расшифрованных wire) и S3 (очередь Android-лейна).

## Flagged (out of scope, needs a human decision)

- **Backend: `peer_rows` читает все сообщения пользователя на каждый запрос.** `products/flora_social/crates/modules/flora_messaging/src/infrastructure/repo.rs:92-157` выбирает `message_uuid, sender_user_uuid, receiver_user_uuid, content, encrypted_for_receiver, encrypted_for_sender, created_at, is_read` из `flora_core.user_messages WHERE sender_user_uuid = $1 OR receiver_user_uuid = $1 ORDER BY created_at DESC` без LIMIT и агрегирует в памяти; вызывается из `application/conversations.rs:192` (`conversations_page`), `:291` (`messages_page`), `:607,633,666,684` (действия над диалогом). При большой истории это многократно перекачивает все сообщения с шифртекстами на каждый запрос списка/треда. Плюс `conversations.rs:237-240` — последовательный `can_see_online` на каждого peer. Рекомендация: SQL-агрегация последнего сообщения/непрочитанных по peer + не вызывать `peer_rows` в `messages_page`, когда `other_user_uuid` передан и сходится с `conversation_uuid`; без изменения HTTP-контракта и схемы БД; требует прогона PG-интеграционных тестов (`FLORA_DEVICE_PG` и др.) и деплоя бэкенда. В этот план не входит (Non-goals).

## Human / device checks (не DoD сабагентов)

- После пересборки нативного ядра (S1) и установки release/debug на устройство: время открытия списка «Сообщений» (первый и повторный вход), время открытия треда (кэш/сеть), появление превью и сообщений прогрессивно, отсутствие повторных запросов/провайдинга на повторный вход (logcat/сетевой профиль), плавность прокрутки; измерить `FFI_API_WORKER_THREADS = 4` и долю времени в FFI/сети.

## Required build steps before device check

- `apps/mobile/scripts/build_flora_client_ffi_android.ps1` (cargo-ndk, `fcs2`) — после S1 (Rust).
- `npm run mobile:android:install` (debug) или release-сборка (`:app:assembleRelease`) + `adb install -r`.

## Findings

| id | severity | hole_id | plan item | status | evidence |
|----|----------|---------|-----------|--------|----------|
| G1 | major | goal_uncovered | S2 | verified | delta review rev 2: Verified closed; `documents/plans/android_messages_performance.md` §S2 Гейт/DoD: добавлен `:core:ffi:testDebugUnitTest` |
| M1 | major | ownership_unclear | S3, Goal п.1 | verified | delta review rev 2: Verified closed; `documents/plans/android_messages_performance.md` §Goal п.1, §S3 `FscpV2Provisioner.provision`/`FloraRuntime`/DoD: владелец маркера `FloraRuntime.v2Provisioner`, сброс на wipe, убраны `restorePassword`/history key material из active, тесты нового контроллера и TTL |
| M2 | major | flora_skill_gap | Normative sources | verified | delta review rev 2: Verified closed; `documents/plans/android_messages_performance.md` §Normative sources: `/flora-fscp-e2e` обязателен перед S1/S3 |
| M3 | minor | contradiction | S4 | verified | delta review rev 2: Verified closed; `documents/plans/android_messages_performance.md` §S4 `FscpMessageCache`/DoD/Зона файлов: runtime-owned кэш через `FloraRuntime`, `forTest` — свежий |
| M4 | minor | contradiction | S3 | verified | delta review rev 2: Verified closed; `documents/plans/android_messages_performance.md` §S3 инвалидация/DoD: добавлены `rotateKeyBackupPassphrase`, `restoreKeyBackup` |
| M5 | minor | contradiction | S3 | applied | `documents/plans/android_messages_performance.md` §S3 `FscpV2Provisioner.provision`: удалена устаревшая фраза про `hasUsableKeyMaterial` (символа нет в репозитории) |

## Model routing

Дата: 2026-12-29. Окружение: нативные сабагенты Zed Agent (`spawn_agent`, список моделей — `list_agents_and_models`). Ограничение пользователя: все строки, включая оркестратора, — единственная текущая модель DeepSeek `opencode/go/deepseek-v4.1-flash` (явно перекрывает матрицу роутера; thinking level фиксирован slug-ом).

| # | Part | Scope | Depends on | Wave | Model (slug) | Thinking | Rationale |
|---|------|-------|------------|------|--------------|----------|-----------|
| 0 | Orchestrator | весь план: волны 1–4, приёмка, циклы ревью/ревайз (новый сабагент на цикл) | — | — | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Ограничение пользователя: только текущая модель DeepSeek; оркестратор ведёт волны, гейты и ревью-циклы |
| 1 | S1. Rust FFI: no-op `receiveDm` не перезаписывает v2-стор | `flora_client_ffi` (`async_engine.rs`, `fscp_v2_jobs.rs`, тесты) | — | 1 (Rust-лейн) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Tier A по риску (FSCP replay/persist инвариант, крипто-ядро), но по ограничению пользователя — DeepSeek |
| 2 | S2. `AndroidStateStore`: кэш AES-ключа AndroidKeyStore | `:core:platform` (`AndroidStateStore.kt`, `AndroidKeystoreKeys.kt`, тесты) | — | 1 (Android-лейн, шаг 1/4) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Крипто/fail-closed кэш ключа (Tier A по риску), ограничение пользователя — DeepSeek |
| 3 | S3. FSCP bootstrap-кэш + разгрузка provisioning/history | `:app` (`FscpController.kt`, `FscpV2Provisioner.kt`, `FscpV2HistoryBackupSession.kt`, `FscpBootstrapCache.kt`, `FloraRuntime.kt`, `MessagesFscpHost.kt`, тесты) | S2 | 2 (шаг 2/4) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | Concurrency/кэш/FSM provisioning + FSCP E2E (Tier A), ограничение пользователя — DeepSeek |
| 4 | S4. Кэши превью/расшифрованных wire + пайплайн превью | `:app` (`FscpMessageCache.kt`, `FscpController.kt`, `MessagesLogic.kt`, `MessagesScreen.kt`, `FloraRuntime.kt`, `MessagesFscpHost.kt`, тесты) | S3 | 3 (шаг 3/4) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | FSCP превью-кэш и UI-конвейер (Tier A по крипто/безопасности), ограничение пользователя — DeepSeek |
| 5 | S5. Тред: загрузка без ожидания FSCP, прогрессивная расшифровка, дедуп | `:app` (`MessagesThreadScreen.kt`, `ThreadLogic.kt`, тесты) | S4, S3 | 4 (шаг 4/4) | `opencode/go/deepseek-v4.1-flash` | fixed (slug) | UI-поток/прогрессивность + FSCP-порядок расшифровки, ограничение пользователя — DeepSeek |

Итого 5 частей (+ оркестратор), все — `opencode/go/deepseek-v4.1-flash` по явному ограничению пользователя; дефолтная матрица роутера не применяется. Критический путь: S2 → S3 → S4 → S5; S1 идёт параллельно S2 (Rust-лейн).

## Execution log

Формат: `wave | part # | model slug | subagent id | status | gate | what`.

- Baseline (2026-12-29, перед планом): Rust `flora-client-ffi` 148 passed; `:core:ffi` 111; `:core:platform` 330; `:app` 641; `npm run doc:lint` 58 files clean (после добавления плана).
- Wave 1 | S1 | `opencode/go/deepseek-v4.1-flash` (substitution per user constraint) | impl `a9d84417`; review `a59039d9` | done | `cargo fmt --all --check` ok; clippy 0 warnings; `cargo test -p flora-client-ffi --features fcs2 --locked` 152 passed / 0 failed; `validate_architecture_rust.ps1` 70 crates; `doc:lint` 58 files clean | Rust FFI: `V2ReceiveDm` no-op replay (`Stored`/`Dropped`) skips post-job `persist_if_loaded` via `persist_after_receive_dm`/`persist_outcome_after`; `Opened`/`Rejected`/errors still flush; `#[cfg(test)] PERSIST_OUTCOME_CALLS` hook + 4 tests. Review: accept, no findings.
- Wave 1 | S2 | `opencode/go/deepseek-v4.1-flash` (substitution per user constraint) | impl `a5e8ef59`; review `48a57f85` | done | `:core:platform` 336 passed (6 new `AndroidStateSealerTest`); `:core:ffi` 111 passed | `AndroidStateStore` caches AndroidKeyStore AES `SecretKey` under `keyLock`; any key/cipher error clears cache and returns `null` (fail-closed); `internal interface StateSealerAccess` + `AndroidStateSealer` seam; `AndroidKeystoreKeys.kt` unchanged. Review: accept, no findings.
- Invariants after Wave 1: Rust `V2ReceiveDm` skips flush only for `JobOutcome::V2Received` with `Stored`/`Dropped`; `persist_after` unchanged for all other v2 jobs; `AndroidStateStore` contract/format/AAD (`IV_BYTES`/`TAG_BITS`/owner AAD) unchanged; `AndroidStateStore` production path always uses `AndroidKeyStoreSealerAccess`.
- Wave 2 | S3 | `opencode/go/deepseek-v4.1-flash` (substitution per user constraint) | impl `7561265b`; review `efb0555f` | done | `./gradlew :app:compileDebugKotlin :app:testDebugUnitTest --console=plain` BUILD SUCCESSFUL; `:app` 663 passed / 0 failed / 0 skipped (baseline 641 + 22 new) | Bootstrap cache `FscpBootstrapCache.kt` (owner-keyed, TTL `60_000L`, injectable clock, `put` stores only `fscpBootstrapVerdictCacheable`); `Floraruntime.fscpBootstrapCache` + wipe clear; `MessagesFscpHost` passes `bootstrapCache`; controller cache hit on fresh controller (`initialCheck = SETTLED`, skips resolve/provision), explicit actions bypass/refresh; provisioner `requestSync` non-blocking + `restoredKeyBackupOwners` marker/reset (successful `Restored` only); session `requestSync` single-flight, `openedRevision` skip open/merge, `cryptoDispatcher` for heavy crypto. Review: accept, no findings.
- Invariants after Wave 2: bootstrap cache stores only closed-state DTOs (`status`/`provisioning`/`backup`), never plaintext/keys/passwords, only settled successes; provisioner marker is process-wide (`FloraRuntime.v2Provisioner`) and reset on wipe; `FscpV2HistoryBackupSession.requestSync` shares `syncInFlight` single-flight with `lookupOrSync`; `openedRevision` updated only after successful open; FSCP wire semantics unchanged.
- Wave 3 | S4 | `opencode/go/deepseek-v4.1-flash` (substitution per user constraint) | impl `0be6c591`; review `72dcad5e` (revise C1); reviser `2ddf6f96`; re-review `7d1ba6b6` (accept) | done | `./gradlew :app:compileDebugKotlin :app:testDebugUnitTest --console=plain` BUILD SUCCESSFUL; `:app` 684 passed / 0 failed / 0 skipped (baseline 663 + 21 new) | `FscpMessageCache.kt` (owner-keyed, bounded 512 wires/256 previews, separate terminal-only preview store and real-receive `received` store, `historyWireHashV2`); `FscpController.messageCache` in constructor/`real`/`forTest`, `loadPreview`/`receiveWire` cache hits/writes (`_state.preview` only on status change); `FloraRuntime.fscpMessageCache` + wipe clear; `MessagesFscpHost` passes cache; `MessagesLogic` `messagesPreviewsWithCache`/`messagesPreviewsMatchingWires`/`messagesPreviewWires`, `resolveMessagesPreviews` skips terminal targets; `MessagesScreen` cache prefill with wire binding (`previewWireByConversation`), `previewForRow` wire gate (fixture untouched), memoized `rowsFor`/`rowsByFolder`/`listRows`. Review C1 (stale preview on wire change) fixed by reviser and verified closed in re-review.
- Invariants after Wave 3: `FscpMessageCache.previewCache` holds only terminal `FscpPreviewUiState` and is never a source for `receiveWire`; `received` store filled only by real `Opened`/`Stored` with content; wire hash via `historyWireHashV2`; decrypted text never enters `FscpUiState`; previews are bound to the target wire (`previewWireByConversation`), mismatches dropped before seed/resolve; `resolveMessagesPreviews` retries only missing/`Decrypting`/`Failed`; fixture mode ungated by wire.
- Wave 4 | S5 | `opencode/go/deepseek-v4.1-flash` (substitution per user constraint) | impl `d0d2b40b`; review `10ce176b` | done | `./gradlew :app:compileDebugKotlin :app:testDebugUnitTest --console=plain` BUILD SUCCESSFUL; `:app` 694 passed / 0 failed / 0 skipped (baseline 684 + 10 new) | Thread: fetch effect decoupled from `fscpChecking`/network conversations (cache peek first, fresh page with peer from seeded/cached conversations, deep-link no-peer path), decrypt effect gated on `!fscpChecking`; `ThreadLogic.kt` helpers `mergeThreadPages` (fresh wins by `messageUuid`), `threadDecryptTargets` (skips decrypted ids/wires/plaintext), `threadPagePeerUuid`, `threadMessageFromOutcome`, `applyThreadMessage`/`mergeThreadMessages`, suspend pipeline `loadThreadPage`/`decryptThreadPage`/`decryptThreadTargetsProgressively` with sequential `controller.receiveWire` in `Dispatchers.Default` and progressive publication; `markConversationRead` launched after publication, not awaited before `loading=false`, conversations invalidated after completion; `loadFloraViewerUuid` once; fixture mode unchanged. Review: accept, no findings.
- Invariants after Wave 4: thread `receiveWire` calls stay strictly sequential in page order (ratchet/replay); heavy mapping/crypto off main (`Dispatchers.Default`), only state publication on main; `messages` publication preserves `buildThreadRowsNewestFirst` order; cached+fresh merged by `messageUuid` with fresh priority; `markConversationRead` never blocks `loading=false`; S4 helpers/contracts untouched; fixture mode unchanged.
- Final verification (2026-12-29, orchestrator): `cargo fmt --all --check` ok; clippy 0 warnings; `cargo test -p flora-client-ffi --features fcs2 --locked` 152 passed / 0 failed; `validate_architecture_rust.ps1` 70 crates; `npm run doc:lint` 58 markdown files, 0 violations; `./gradlew :core:ffi:testDebugUnitTest :core:platform:testDebugUnitTest :app:compileDebugKotlin :app:testDebugUnitTest --console=plain` BUILD SUCCESSFUL — `:core/ffi` 111, `:core/platform` 336, `:app` 694, all 0 failures/errors/skipped.
- Build (2026-12-29): `apps/mobile/scripts/build_flora_client_ffi_android.ps1` rebuilt `flora-client-ffi` (fcs2, release) for arm64-v8a/armeabi-v7a/x86_64; `./gradlew :app:assembleRelease --console=plain` BUILD SUCCESSFUL in 58s; APK `apps/mobile/android/app/build/outputs/apk/release/app-release.apk` (56 952 040 bytes). `adb devices -l` is empty (device offline after `adb reconnect`/kill-server+start-server) — `adb -s RFCY11L8FDL install -r apps/mobile/android/app/build/outputs/apk/release/app-release.apk` still pending on device availability; device checks are outside subagent DoD.
