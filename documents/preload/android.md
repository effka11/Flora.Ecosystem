# Предзагрузка — Android

**Статус:** active (проектная система и реализованная база; 2026-12-27). Реализованное, зазоры и целевое разведены в тексте и сведены в §13; целевые звенья помечены «целевое».
**Общие правила и словарь:** [`readme.md`](./readme.md).
**Бюджеты:** [`documents/perf/budgets.md`](../perf/budgets.md).
**Журнал реализации данных/чатов/ленты:** [`documents/plan/android_motion_preload.md`](../plan/android_motion_preload.md) (Part 2, волны 1–4).

Зона кода: `apps/mobile/android/app/src/main/java/social/flora/mobile/preload/**`, `apps/mobile/android/core/ui/src/main/kotlin/social/flora/ui/FloraActivity.kt`, `apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/system/cache/**`, `apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/media/**`, `apps/mobile/android/app/src/main/java/social/flora/mobile/push/**`, потребители кэша в `feature/**`.

## 1. Цель и границы

Цель: пользователь открывает чаты, ленту, людей, сообщества, поиск или статичную вкладку и видит контент с первого кадра. Предзагрузка работает на четырёх уровнях — память, диск, медиа/FRC, фон — и не создаёт jank, лишних сетевых запросов, расхода памяти и батареи, не задерживает холодный старт и не нарушает границы E2E-безопасности.

В фокусе документа:

- направления: **чаты, лента, люди, сообщества, поиск, статичные вкладки**;
- слои: **L1 память, L2 дисковый кэш, медиа/FRC, фоновая предзагрузка**;
- соседние поверхности (уведомления, профиль, музыка, настройки) используют тот же фундамент и включены в общую цепочку idle-этапов.

Входит в систему:

- in-memory кэш с ключами, TTL, single-flight и инвалидацией;
- дисковые снапшоты для холодного старта: гидратация, write-through, owner-изоляция, шифрование/классификация, LRU/TTL, wipe;
- медиа-пайплайн и FRC: загрузка через FFI, декодирование в бакет экрана, дисковый `(url, bucket)` кэш, полосы видимости, оценка канала, бюджеты прогрева по направлениям;
- фоновая предзагрузка через WorkManager: push-триггер и периодический refresh, constraints, бюджеты, отмена на logout;
- поиск: кэш результатов в памяти, история/подсказки локально, дебаунс, отмена, idle-этап последнего запроса;
- статичные вкладки и статические ресурсы: нулевая сеть/кэш, синхронный первый кадр, опциональный локальный CPU-warm;
- scheduling: idle-цепочка, дебаунс тредов, staged-пагинация;
- activity gate, гейты сети, жизненного цикла и сессии;
- контракт чтения: `peek` → первый кадр → тихое обновление;
- инвалидация при мутациях и сброс при смене сессии/владельца.

Не входит (осознанные non-goals):

- монтирование скрытых Compose-деревьев, прогрев WebView;
- скрытая расшифровка E2E-контента на диск (кроме отдельного зашифрованного контейнера §5.2);
- бесконечный фоновый polling, точные alarm-пробуждения, foreground-service ради прогрева;
- хранение токенов/ключей во входных данных фоновых задач;
- спекулятивные поисковые запросы без участия пользователя (в фоне или на диске);
- предзагрузка на экранах входа/регистрации.

## 2. Контур системы

```mermaid
flowchart TD
    UI["Экраны: peek → первый кадр, fetch → обновление"]
    HOST["FloraPreloadHost: шлюз, владелец, сессия, сеть, activity"]
    IDLE["IdleTabPreload: цепочка, quiet 400 мс, gap 120 мс, serializer"]
    THREADS["ChatThreadsPrefetcher: верхние треды"]
    FEED["Feed staging: порог 2.5 экрана, attach по settled"]
    SEARCH["Search preload (целевое): дебаунс 250 мс, последний запрос"]
    L1["L1 FloraDataCache: TTL, LRU 64, single-flight"]
    L2["L2 PlatformDiskCache: примитивы; снапшоты/owner — целевое"]
    MEDIA["Media/FRC: примитивы; UI-пайплайн и кэш (url,bucket) — целевое"]
    BG["WorkManager (целевое): push-триггер и periodic refresh"]
    UI --> HOST
    HOST --> IDLE
    HOST --> THREADS
    HOST --> SEARCH
    UI --> FEED
    UI --> MEDIA
    IDLE --> L1
    THREADS --> L1
    FEED --> L1
    SEARCH --> L1
    L1 --> L2
    MEDIA --> L2
    BG --> L2
    L2 --> HOST
```

| Слой | Где | Ответственность |
| --- | --- | --- |
| Кэш L1 | `preload/FloraDataCache.kt` | in-memory LRU 64, TTL, single-flight, `peek` / `fetch` / `put` / `invalidate` / `invalidatePrefix` / `clear` / `ageMs`; пространство `search:` с отдельным лимитом ≤ 16 и байтовый бюджет L1 — целевое (§5.1) |
| Ключи и TTL | `preload/FloraPreloadKeys.kt` | единый реестр ключей (`FloraPreloadKeys`) и констант свежести (`FloraPreloadTtl`) |
| Дисковый кэш L2 | `core/platform/.../system/cache/**` (примитивы реализованы), `preload/FloraDiskSnapshots.kt` (целевое) | `PlatformDiskCache`, `DiskCacheIndex`, `DiskCachePolicy`, `ChatDiskCachePolicy` — примитивы; гидратация, write-through, tier-классификация D1/D2/D3, owner-изоляция — целевой слой |
| Idle-цепочка | `preload/IdleTabPreload.kt` | гейт этапа, quiet window, барьер предшественника, skip-latch, сериализатор, метки завершения |
| Политики | `preload/ChatThreadsPrefetchPolicy.kt`, `preload/FeedPrefetchPolicy.kt`, `preload/SearchPreloadPolicy.kt` (целевое), `preload/BackgroundPreloadPolicy.kt` (целевое) | отбор тредов, пороги ленты, поиск, фоновые квоты |
| Медиа/FRC | `core/platform/.../media/**` | `AuthMediaLoader` (FFI download/upload, sandbox, LRU; в UI не инстанцируется; публикация в caller `cacheDir` — не FRC-хранилище), `FrcI` (native encode/decode/scaled), `PlatformImageCodec`, `MediaLogic` (лимиты, бакеты, сигнатуры); загрузчик UI (транспорт + атомарная FRC-публикация `(url, bucket)`), полосы и квоты warm — целевые (§6); квоты чат-медиа — константы в `ChatThreadsPrefetchPolicy.kt` |
| Хост | `preload/FloraPreloadRuntime.kt` | `FloraPreloadHost`, жизненный цикл сессии, сеть, покой UI, маршрут, `LocalFloraDataCache`, `LocalFloraPreloadController`, загрузчики этапов |
| Фон | `push/FloraPushMessagingService.kt` (реализован приём/диспатч уведомлений), `preload/FloraBackgroundPreloadWorker.kt` (целевое) | WorkManager-задачи по push и periodic refresh, constraints, бюджеты, отмена на logout (целевое; зависимость WorkManager уже в проекте) |
| Activity gate | `core/ui/.../FloraActivity.kt` | процессный реестр занятости UI и подписка на settled |
| Read path | `feature/**` | `peek` для первого кадра, `fetch` для обновления, `put` / `invalidate` для мутаций |

Хост не импортирует `core/ui`: источник settled передаётся интерфейсом `PreloadSettledSource` (в `FloraRootApp` — адаптер над `FloraActivity`).

Сплошные связи на диаграмме — общий контур; целевые звенья (`SEARCH`, D1-снапшоты поверх `L2`, медиа-пайплайн, `WorkManager`-предзагрузка) в коде не подключены и описаны в §5–§8, статус — в §13.

## 3. Контракт чтения: почему пользователь не видит загрузку

Для каждого экрана с кэшируемыми данными действует один порядок:

1. **Первый кадр.** В инициализации состояния экран синхронно вызывает `peek(key)`. Если значение есть (даже stale) — контент рисуется сразу; `loading = true` только когда кэш пуст или список пуст. Примеры: `MessagesScreen` (лоадер только если пусты все три ключа списка), `FeedScreen` (`showLoading = cached == null || cached.items.isEmpty()`), `PeopleScreen` (`seededState()` → `loading = false`), `CommunitiesScreen`, `SettingsScreen` (локальные значения по умолчанию плюс `peek`).
2. **Холодный старт с диском (целевое; D1 не подключён).** После перехода сессии в `Authenticated` и получения стабильного owner-id из состояния сессии (`FloraSessionState.Authenticated.ownerUserUuid`, §14) `FloraPreloadHost` запускает критическую гидратацию L2 на `Dispatchers.IO` (см. §5.2) и **не раскрывает авторизованный контент до её завершения или таймаута 200 мс**: иначе синхронный `peek` в первом кадре не увидит гидратированные данные. Гидратация не ждёт quiet window и покой UI; первыми читаются ключи `messages:conversations` → `messages:groups` → `messages:overlay` → `messages:viewer-uuid` и ключи активного маршрута, остальное догидратируется после первого кадра. Экраны ничего не знают о диске: они по-прежнему вызывают `peek`. Ожидание ≤ 200 мс входит в cold-start бюджет; при таймауте первый кадр рисует обычную загрузку. Пока owner-id берётся из сетевого `/me` (после quiet 400 мс), гидратация не может уложиться в первый холодный кадр — это блокер D1 (§9, §13, §14).
3. **Тихое обновление.** `LaunchedEffect` вызывает `fetch(key, ttl)`. Свежее значение возвращается из кэша без сети. Stale запускает загрузчик, при этом экран продолжает показывать засеянные данные. Результат применяется только если состояние не «грязное» (например, настройки не отредактированы) и привязка актуальна (курсор хвоста ленты, активный тред, актуальный поисковый запрос).
4. **Ошибка при наличии данных.** Сетевая ошибка при непустом кэше не очищает контент и не показывает пустой error-экран: остаётся засеянный или последний контент. Офлайн-баннер отображается отдельно.
5. **Мутации.** После записи экран обновляет затронутые ключи через `put` или снимает их через `invalidate`: возврат на экран мгновенен и не показывает данные до мутации. Для персистентных ключей то же событие обновляет или удаляет дисковый снапшот (write-through / delete) — целевое для D1, сейчас не подключено.
6. **Кэш отсутствует (fixture / disabled).** В fixture-режиме экраны сами обнуляют `dataCache` (проверка fixture в `MessagesScreen`, `FeedScreen`, `PeopleScreen`, `CommunitiesScreen`, `SettingsScreen` и др.) и вызывают API напрямую без записи в кэш и на диск. Хост при `enabled = false` (`enabled = !fixtureMode` в `FloraRootApp`) отдаёт `FloraDataCache.noOp()`: сейчас его `peek`/`fetch` возвращают `null` **без вызова загрузчика**, поэтому в non-fixture режиме `enabled` обязан быть `true`, а считать `noOp` «выключенным кэшем» нельзя. Целевой контракт disabled-кэша (обязателен для платформ): либо экран получает `null` и вызывает API напрямую, либо `noOp` — passthrough-кэш: `peek` → `null`, `fetch` вызывает `loader()` без кэширования и single-flight, `put`/`invalidate` — no-op; возврат `null` из `fetch` без вызова загрузчика запрещён (§5.1, §14).
7. **Медиа (целевое; сейчас плейсхолдеры без загрузки изображений).** Если файл/декодированное изображение уже в кэше, ячейка рисует его в первом кадре (плейсхолдер геометрии — только при промахе). Промах запускает загрузку по полосе видимости и не блокирует остальной список.
8. **Поиск (целевое; сейчас в памяти только состояние поиска ленты экрана).** Пустое состояние (chrome, подсказки, история сессии) рисуется синхронно. Повторный запрос отдаёт результат из памяти сразу и тихо обновляет его, если истёк TTL 60 с.
9. **Статичные экраны.** Никакого `fetch`: локальные значения и константы рисуются в первом кадре, состояние загрузки не показывается.

Негативные сценарии:

| Сценарий | Поведение |
| --- | --- |
| нет сети, в кэше есть данные | показываем кэш; refresh падает тихо, контент остаётся |
| нет сети, кэша нет | обычное состояние ошибки или загрузки |
| выход из сессии во время `fetch` | граница auth меняется: сессия preload освобождается, `cache.clear()`, запросы отменены |
| смена владельца | сейчас ловится только пока idle-цепочка не завершена (§4.2/§9): задачи отменены, тред-префетч на паузе, `cache.clear()`, этапы сброшены; диск — целевое (D1 не подключён). Целевое: сравнение `ownerUserUuid` при каждом `Authenticated` и на открытии шлюза, включая состояние после завершения цепочки (§14) |
| `invalidate` во время `fetch` | полёт отсоединён: его результат не записывается, вызывающий получает `null` |
| прокрутка началась во время прогрева | queued-этапы сняты, активные задачи отменены, тред-префетч на паузе |
| дисковый снапшот повреждён или чужой версии | запись удаляется, гидратация пропускает её, краша нет |
| диск переполнен или IO-ошибка | запись пропускается, UI работает на L1/сети, краша нет |
| гидратация не уложилась в 200 мс | ожидание критической гидратации ограничено 200 мс, первый кадр показывает обычную загрузку; остаток гидратируется после него |
| ошибка сети в idle-этапе | сейчас этап помечается complete и не повторяется до сброса; целевое (§4.2/§14) — этап не complete, контроллер разлачивается и повторяет этап после следующего гейта не чаще 1 раза за 15 с |
| фоновая задача пишет устаревший снапшот | запись отклоняется, если в снапшоте уже лежит более свежий `updatedAt` |

Сценарии с дисковым снапшотом, гидратацией, фоновой задачей, write-through и MIME-ошибками относятся к целевому контуру (§5.2, §6, §7); их реализация — §13.

## 4. Планировщик и шлюзы

### 4.1 Шлюз прогрева (foreground)

Прогрев в приложении возможен, только когда выполнены все условия:

- приложение в `RESUMED` (`LocalLifecycleOwner`);
- сеть не офлайн: `ConnectivityLogic.canWarmNetwork(runtime.network.value)` возвращает `true`, когда снимок не `OFFLINE`; `OFFLINE` — только при `isConnected == false` или `transport == NONE`. Неизвестный/стартовый снимок (`OptimisticOnline`, `isConnected == null`) считается ONLINE;
- интерфейс в покое: `FloraActivity.isSettled()`;
- сессия `Authenticated`;
- владелец определён: сейчас — `auth:me` получен и `userUuid` непустой (`identityReady`); целевое — `ownerUserUuid` в `FloraSessionState.Authenticated` (тогда `/me` не нужен для гейта и D1-гидратации, §14); `username` в общий гейт не входит и проверяется в этапах `PROFILE`/`PEOPLE`/`COMMUNITIES` — без него соответствующие списки по handle пропускаются;
- предзагрузка включена (`enabled = !fixtureMode`).

Дополнительно для idle-этапа: quiet window `400 мс` (`IDLE_TAB_PRELOAD_QUIET_MS`), завершён предшественник, с момента его завершения прошло не меньше `120 мс` (`IDLE_TAB_PRELOAD_SERIAL_GAP_MS`), вкладка этапа не активна, этап ещё не выполнялся в текущей эпохе.

Сетевые классы (целевое; сейчас реализован только булев гейт `canWarmNetwork`, `NetworkTransport` в preload/медиа не используется): офлайн — стоп; `CELLULAR` — аватары/списки/текст разрешены, полоса предзагрузки медиа выключается (глубина 0), чаты-медиа-прогрев выключен; `WIFI`/`ETHERNET` — полный набор в пределах квот (§6, §7).

### 4.2 Idle-цепочка

Порядок этапов и полезная нагрузка (этапы 2–4, 7 — соседние поверхности; 8 и 10 — целевые расширения, 9 — перенесённый `CONTRIBUTE`). Нумерация ниже — целевая: в текущем коде `IdleTabStage` содержит 8 этапов (`MESSAGES, NOTIFICATIONS, PROFILE, MUSIC, PEOPLE, COMMUNITIES, SETTINGS, CONTRIBUTE`; `CONTRIBUTE` — #8). Целевые расширения вставляют `SEARCH` после `SETTINGS` (#8), сдвигают `CONTRIBUTE` на #9 и добавляют `STATIC_WARM` (#10); порядок задаётся `ordinal` enum и `predecessor`, поэтому вставка `SEARCH` меняет барьер предшественника у `CONTRIBUTE`:

| # | Этап | Направление | Что грузится | Ключи | TTL |
| --- | --- | --- | --- | --- | --- |
| 1 | `MESSAGES` | чаты | диалоги, группы, оверлей органайзера, viewer uuid | `messages:conversations`, `messages:groups`, `messages:overlay`, `messages:viewer-uuid` | 15 с |
| 2 | `NOTIFICATIONS` | соседнее | список уведомлений (all, 100) | `notifications:all` | 30 с |
| 3 | `PROFILE` | соседнее | свой профиль и посты | `profile:<handle>`, `profile:posts:<handle>` | 15 с |
| 4 | `MUSIC` | соседнее | библиотека и плейлисты | `music:library`, `music:playlists` | 15 с |
| 5 | `PEOPLE` | люди | recommended, followers / following владельца | `people:recommended`, `people:followers:<handle>`, `people:following:<handle>` | 15 с |
| 6 | `COMMUNITIES` | сообщества | recommended, owned, subscriptions владельца | `communities:recommended`, `communities:owned`, `communities:subscriptions:<handle>` | 15 с |
| 7 | `SETTINGS` | соседнее | me, security, feed, privacy | `settings:me`, `settings:security`, `settings:feed`, `settings:privacy` | 15 с |
| 8 | `SEARCH` (целевое) | поиск | результаты последнего успешного запроса по областям, где он был (≤ 1 запрос на область, ≤ 3 самые свежие области; выбор — §8.5) | `search:<scope>:<normalized-query>` | 60 с |
| 9 | `CONTRIBUTE` (сейчас #8) | статичные вкладки | ничего (пустой загрузчик) | — | — |
| 10 | `STATIC_WARM` (целевое) | статика | локальный CPU-warm статических структур, без сети и диска | — | — |

Механика:

- `IdleTabPreloadController` следит за гейтом, quiet window и барьером предшественника. Если вкладка этапа активна (`route.surface.stackKey` совпадает с именем этапа), ставится skip-latch: этап помечается завершённым **без сети**, чтобы цепочка не вставала.
- `IdleTabPreloadSerializer` пропускает одновременно только один idle-этап (и тред-префетч, который использует тот же сериализатор). После освобождения — пауза `serial gap`, затем следующий; `shouldRun` перепроверяется в момент запуска, отменённые из очереди убираются и разлочивают контроллер (`unlatch`), исключение загрузчика освобождает владельца.
- Метки завершения этапов (`beginIdleTabPreloadEpoch`, `markIdleTabPreloadComplete`, `getIdleTabPreloadCompleteAt`, `subscribeIdleTabPreloadComplete`) задают барьер предшественника; сброс сессии/владельца начинает новую эпоху.
- Закрытие шлюза (фон, офлайн, прокрутка, переход): queued-этапы снимаются, активные задачи отменяются, тред-префетч ставится на паузу. Открытие шлюза заново переоценивает контроллеры; владелец перепроверяется только пока цепочка не завершена (см. ниже).
- Идентичность: при открытии шлюза, пока цепочка не завершена (или владелец ещё неизвестен), хост получает `me` через `auth:me` (`force` при неизвестном владельце, иначе TTL 15 с); owner-id при этом ждётся после quiet 400 мс. Если `userUuid` не совпал с владельцем — задачи отменяются, тред-префетч на паузе, `cache.clear()`, новый `auth:me` кладётся в кэш, этапы сбрасываются (диск — целевое). После завершения всех этапов `updateGate(open)` выставляет `identityReady = owner != null` и **не запускает** повторный `/me`; перепроверка владельца по TTL 15 с работает только пока цепочка не завершена или после смены сессии. **Зазор (блокер §13/§14):** смена аккаунта внутри `Authenticated` после завершения цепочки хостом не ловится, потому что `FloraSessionState.Authenticated` не несёт owner-id. Целевой контракт: `ownerUserUuid` в `SessionStateDto` (FFI) → `FloraSessionState.Authenticated.ownerUserUuid`; хост сравнивает его на каждом эмите `Authenticated` и на каждом открытии шлюза независимо от завершённости цепочки; несовпадение запускает полный reset, как на auth-границе, плюс wipe диска/очередей и `cancelAllWorkByTag`; `FloraRuntime.observeSessionForPush`/`wipeSessionStateAsync` также переходят с булева `signedIn` на сравнение владельца.
- Отмена этапа (закрытие шлюза/смена владельца) разлочивает контроллер; немедленного цикла ретраев нет. Сейчас сетевые ошибки внутри `cache.fetch` не выходят исключением — они превращаются в `null`, поэтому этап с неудачными запросами помечается завершённым (`finish`) и в текущей эпохе не повторяется; экран догружает пустые ключи по требованию. **Целевой контракт (§14):** `preload(stage)` проверяет, что все обязательные ключи этапа получили непустой результат (`fetch != null`; пустой список — успех, `null` — ошибка); при ошибке этап не помечается completed, `finally` разлачивает контроллер (`unlatch`), повтор — только при следующем прохождении гейта/маршрута и не чаще одного раза за `FloraPreloadTtl.DEFAULT_MS` (15 с) на этап; отмена (`CancellationException`) этап не завершает, пропуск по отсутствию `username` считается успехом этапа.
- **Медиа-warm этапы (`avatars`, `chat media`, `feed staged media`) не получают собственных сетевых этапов: они подвешены к завершению соответствующего этапа данных и идут через медиа-очередь с низшим приоритетом (§6.4).**

### 4.3 Activity gate

`FloraActivity` — процессный потокобезопасный реестр причин занятости:

| Причина | Кто публикует |
| --- | --- |
| `DRAG` | списки (`FloraListScrollActivity`, `FloraScrollActivity`), прокрутка страниц настроек (`SettingsPageScrollActivity`) |
| `MOMENTUM` | прокрутка страниц настроек (`SettingsPageScrollActivity`); у списков инерция входит в `isScrollInProgress` (`DRAG`) |
| `TOUCH` | шторки (`FloraBottomSheet`), меню/drawer (`FloraShellMenuOverlay`), pager настроек (`setPagerBusy`) |
| `PAGER`, `STRIP` | pager и chip-strip настроек (`SettingsPagerController` → `setPagerBusy`) |
| `ROUTE` | переходы табов и push-переходы (`FloraTabRouteMotionController`, `FloraPushHostController` в `FloraRouteMotion.kt`) |
| `MOUNT` | зарезервировано в enum; в продовом коде не публикуется (только тест), так как данные не монтируют скрытые деревья |

`settled = true`, когда нет ни одной активной причины. `subscribeSettled` уведомляет подписчиков при смене состояния. На settled опираются: старт idle-этапов (после quiet window), применение staged-страницы ленты; пауза decode/медиа-прогрева — целевое.

### 4.4 Приоритеты и конкурентность

| Класс | Что | Правила |
| --- | --- | --- |
| P0 — видимый экран | `fetch` экрана, декод видимых изображений, поиск по вводу | не ждёт предзагрузку; делит с ней ключ и single-flight; всегда важнее фоновых этапов |
| P1 — предвосхищение | тред-префетч чатов, staged-страница ленты, медиа-полоса ленты, медиа рядом с видимыми строками | только по своим гейтам; тред-префетч делит сериализатор с idle; один staged-запрос на панель; медиа — по полосе |
| P2 — idle-цепочка и медиа-warm | этапы вкладок, аватары/обложки, chat media warm, search idle | один этап одновременно, quiet 400 мс, gap 120 мс, skip активной вкладки, отмена при закрытии шлюза |
| P3 — статика | локальный CPU-warm (`STATIC_WARM`, целевое) | без сети и диска; бюджет на задачу; отмена при занятости |
| Фон (ОС) | WorkManager push/periodic | уступает любому foreground; constraints и бюджеты §7 |

Глобального семафора данных в v1 нет: конкурентность ограничена конструкцией — один idle-этап, общий сериализатор для тредов, один staged-запрос ленты; запросы экрана не блокируются предзагрузкой и дедуплицируются кэшем. Для медиа (целевое) — отдельная ограниченная очередь с фиксированным числом параллельных загрузок/декодов и приоритетами (§6).

### 4.5 Матрица отмены

| Событие | Данные (L1/L2) | Медиа/FRC | Поиск | Фон |
| --- | --- | --- | --- | --- |
| прокрутка/жест/переход | queued снят, active отменён, тред-префетч на паузе | decode/background-полоса на паузе; visible/near продолжаются | — | — |
| уход в фон | шлюз закрыт, всё отменено | отмена прогрева (целевое) | — | WorkManager запускает по расписанию/триггеру (целевое) |
| офлайн | шлюз закрыт | очередь останавливается | in-flight отменяется | задача ждёт constraint |
| смена маршрута/закрытие треда | `ROUTE` на время перехода закрывает шлюз и отменяет задания; `onRoute` переоценивает этапы и перезапускает дебаунс тредов; активный тред исключён | полосы пересчитываются (целевое) | смена области сбрасывает in-flight (целевое) | — |
| смена поискового запроса | — | — | предыдущий запрос отменяется, полёт отсоединяется (целевое) | — |
| смена владельца (в сессии; сейчас ловится, пока цепочка не завершена; целевое — всегда по `ownerUserUuid`, включая состояние после завершения цепочки) | `cache.clear()`, этапы reset; диск wipe — целевое | кэш файлов очищается (целевое) | кэш поиска очищается (целевое) | worker проверяет владельца и выходит (целевое) |
| выход из сессии | `cache.clear()`, `PlatformDiskCache.clearAll` на IO (реализовано) | wipe `flora_media` (реализовано) + D2 (целевое) | очистка (целевое) | все работы с тегом `flora-preload` отменяются (`cancelAllWorkByTag`, целевое) |

## 5. Кэш: L1 и L2

### 5.1 L1 — `FloraDataCache`

`FloraDataCache` — единственный in-memory кэш предзагрузки:

| Метод | Семантика |
| --- | --- |
| `fetch(key, ttl, force, loader)` | свежее значение при `!force` → из кэша; параллельные вызовы одного ключа (включая `force`) присоединяются к одному полёту; `null` не кэшируется; исключения загрузчика (кроме `CancellationException`) дают `null` и не кэшируются; отмена пробрасывается |
| `peek(key)` | последнее значение независимо от TTL — для первого кадра |
| `put(key, value)` | отсоединяет текущий полёт ключа и записывает значение |
| `invalidate(key)` / `invalidatePrefix(prefix)` | снимает значения и отсоединяет полёты: их результаты не запишутся |
| `clear()` | очищает кэш и завершает полёты `null` |
| `ageMs(key)` | возраст значения — для fresh-probe тредов |

Ограничения и свойства: LRU на `64` записи (`MAX_ENTRIES`), синхронизированный доступ, инъектируемые часы, `FloraDataCache.noOp()` для выключенного режима. У текущего `noOp()` `peek`/`fetch` возвращают `null` без вызова загрузчика; экраны в fixture-режиме получают `null` напрямую. Целевой контракт disabled-кэша — passthrough (`fetch` вызывает `loader()` без кэширования/single-flight, `peek` → `null`, `put`/`invalidate` — no-op; §3.6/§14). Целевое ограничение памяти: кроме `64` записей — байтовый бюджет L1 (проектно `16 MiB` на корневые ключи и `4 MiB` на пространство `search:`; запись сверх лимита не кэшируется; требует замера). Кэш живёт только в памяти процесса и привязан к сессии.

Целевое расширение: пространство поиска `search:*` получает отдельный лимит (≤ 16 записей и ≤ 4 MiB), чтобы поисковые запросы не вытесняли корневые ключи направления; вытеснение из поискового пространства не затрагивает остальные ключи.

Реестр ключей:

| Ключ | Значение | Кто пишет | TTL |
| --- | --- | --- | --- |
| `auth:me` | `ProfileMe` | хост и экраны через `fetch`; прямые `/api/auth/me` в обход ключа (`FeedScreen`, `CommunityScreen`, `SettingsApi`, `MessagesApi.viewerUserUuid`) — зазор §13; целевое — единый `auth:me` | 15 с |
| `messages:conversations` | `MessagesConversationsPage` | хост, `MessagesScreen` | 15 с |
| `messages:groups` | `List<MessagesGroup>` | хост, `MessagesScreen` | 15 с |
| `messages:overlay` | `MessagesOverlay` | хост, `MessagesScreen` | 15 с |
| `messages:viewer-uuid` | `String` | хост (из `auth:me`), `MessagesScreen` (сейчас на промахе — `MessagesApi.viewerUserUuid()` → отдельный `/api/auth/me`), `MessagesThreadScreen` (прямой вызов при каждом `applyThreadPage`); целевое — единый загрузчик, §8.1/§13 | 15 с |
| `messages:thread:<uuid>:first` | `ThreadMessagesPage` | хост (тред-префетч), `MessagesThreadScreen` | TTL передаётся вызовом: префетч 15 с, экран 60 с |
| `messages:group:<uuid>:detail` | зарезервирован, не заполняется | — | 30 с (зарезервировано) |
| `feed:recommendations`, `feed:subscriptions` | `FeedListState` | `FeedScreen` | 15 с |
| `notifications:all`, `notifications:<len>:<category>:<search>` | `List<NotificationItem>` | хост, `NotificationsScreen` | 30 с (все ключи уведомлений; `NOTIFICATIONS_MS`) |
| `profile:<handle>`, `profile:posts:<handle>` | профиль, посты | хост, `ProfileScreen` | 15 с |
| `music:library`, `music:playlists` | библиотека, плейлисты | хост, `MusicHubScreen` | 15 с |
| `people:recommended`, `people:followers:<handle>`, `people:following:<handle>` | `List<PeopleUser>` | хост, `PeopleScreen` | 15 с |
| `communities:recommended`, `communities:owned`, `communities:subscriptions:<handle>` | `List<CommunityItem>` | хост, `CommunitiesScreen` | 15 с |
| `settings:me`, `settings:security`, `settings:feed`, `settings:privacy` | настройки | хост, `SettingsScreen` | 15 с |
| `search:<scope>:<normalized-query>` | результат поиска области | экраны, idle-этап `SEARCH` (целевое; ключ — `FloraPreloadKeys.search(scope, query)`) | 60 с (`FloraPreloadTtl.SEARCH_MS`, целевое) |

Правила ключей:

- `<handle>` нормализуется: trim, без ведущего `@`, нижний регистр; `<uuid>` — trim и нижний регистр.
- Уведомления с категорией `all` и пустым поиском сводятся к `notifications:all`; остальные — к составному ключу с длиной категории; `search` в этом ключе только `trim()` (без lower/схлопывания/лимита 80 — целевое: единая нормализация с кэшем поиска).
- Поисковый запрос (для целевого кэша результатов `search:*`) нормализуется: trim, схлопывание пробелов, нижний регистр; длина ограничена 80 символами. `scope` ∈ `feed`, `people`, `communities`, `music`; уведомления используют ключ `notifications(...)` (в памяти), сообщения — локальный фильтр без ключа.
- TTL заданы константами `FloraPreloadTtl`: `DEFAULT_MS = 15_000`, `NOTIFICATIONS_MS = 30_000`, `THREAD_SCREEN_MS = 60_000`, `THREAD_PREFETCH_REFRESH_MS = 15_000`, `GROUP_DETAIL_PREFETCH_REFRESH_MS = 30_000`. Для поиска — `SEARCH_MS = 60_000` (целевая константа).
- Изменение имени ключа или TTL — изменение контракта: обновляются `FloraPreloadKeys` / `FloraPreloadTtl`, документ и тесты.

Инвалидация:

- Мутация обновляет (`put`) или снимает (`invalidate` / `invalidatePrefix`) затронутые ключи — конкретные правила в §8.
- `invalidate` отсоединяет in-flight полёт, поэтому запоздавший префетч не может вернуть данные до мутации.
- Смена auth-границы (вход/выход) и несовпадение владельца очищают весь кэш (L1 и L2) и сбрасывают этапы. Целевое: несовпадение `ownerUserUuid` при сохранённом `Authenticated` после завершения idle-цепочки обрабатывается так же, как смена владельца (сейчас хост видит только смену auth-булева — §4.2/§9/§14).

### 5.2 L2 — дисковый кэш

**Назначение.** Диск даёт контент с первого кадра после холодного старта (процесс убит, кэш L1 пуст): гидратация L2 → L1 → `peek` экрана. Диск не является вторым источником истины: TTL сетевого `fetch` (15–60 с) всё равно обновляет данные при первом использовании. Дисковые TTL — это окно доверия снапшоту при гидратации (может ли он участвовать в первом кадре), а не TTL свежести.

Существующие примитивы (реализованы в `core/platform`):

| Компонент | Что даёт |
| --- | --- |
| `PlatformDiskCache` | каталог `cacheDir/<dir>`, запись через временный `.part` + `renameTo` (при существующем файле target удаляется до rename — не атомарная замена на уровне ФС, без fsync), ключи хешируются SHA-256 (`DiskCachePolicy.storageFileName`), индекс восстанавливается сканом каталога при init, `put/get/remove/prune/clear/stats`, `clearAll(context)` |
| `DiskCacheIndex` | in-memory LRU-индекс файлов: `maxBytes`, `maxEntries`, `maxAgeMs`, вытеснение просроченных по TTL, затем LRU; `pinnedKeys` защищены (в `PlatformDiskCache` pins пока не прокидываются — целевое для D3); потокобезопасно |
| `DiskCachePolicy` | `flora_disk_cache`; 192 MiB / 2000 / 14 дней (дефолты из RN `frc_image_cache.ts`); `WIPE_CACHE_DIRECTORIES = flora_disk_cache, flora_media, flora_files, flora_camera`; chat caps 60/40/64/40 и TTL 14 дней, schema 1 |
| `ChatDiskCachePolicy` | `ThreadIndexEntry`, `isThreadSnapshotFresh`, `pruneThreadIndex`, `touchThreadIndex`, `sanitizeThreadTail/Conversations/Groups` — порт `chat_disk_cache_core.ts` |
| `FloraRuntime.diskCache` | экземпляр `PlatformDiskCache(applicationContext)`; `wipeSessionStateAsync()` вызывает `diskCache.clear()`, `PlatformDiskCache.clearAll(applicationContext)` и `AndroidHostServices.clearSandboxFiles()` на `Dispatchers.IO`. Сейчас wipe запускается при уходе из `Authenticated` (`previousSignedIn && !signedIn`), а не при смене владельца внутри `Authenticated` после завершения idle-цепочки — целевое: сравнение `ownerUserUuid` в `FloraRuntime` (§14) |

Целевой слой `FloraDiskSnapshots` (проект, не реализован): обёртка над `PlatformDiskCache` для данных с тем же реестром логических ключей, что и L1 (файл — SHA-256 от ключа), и конвертом:

```json
{ "schema": 1, "owner": "<normalized-user-uuid>", "updatedAt": 1760000000000, "payload": { } }
```

Хранилище и индексы: у `PlatformDiskCache` один `DiskCacheIndex` на экземпляр, поэтому D1 и D3 не могут делить один индекс с разными лимитами. D1 получает отдельный экземпляр/каталог (например, `cacheDir/flora_data_cache`, лимиты 32 MiB / 256 записей; каталог добавляется в `DiskCachePolicy.WIPE_CACHE_DIRECTORIES`); D3 — свой экземпляр с лимитами 192 MiB / 2000 / 14 дней (`flora_media` / FRC-каталог). Атомарная подмена существующего файла — требование к D1/D3-обёртке: текущий `PlatformDiskCache.put` удаляет target до `renameTo` (неатомарно); целевое — `Files.move(..., ATOMIC_MOVE, REPLACE_EXISTING)`/`Os.rename` или толерантность читателя к временному промаху (`.part`-файлы `restore()` игнорирует). Per-family TTL (12 ч лента, 24 ч люди/сообщества/профиль, 7 дней музыка, 14 дней чаты) проверяется по полю `updatedAt` конверта на чтении/гидратации и при prune; глобальный `maxAgeMs` индекса — верхняя граница (14 дней). Запись сверх лимита на ключ (`> 256 KiB` для D1) пропускается с метрикой `skippedBySize`, не обрезается молча.

Классы хранения (tiers):

| Tier | Что хранится | Шифрование | TTL снапшота | Лимиты (проектные) |
| --- | --- | --- | --- | --- |
| D1 — server-visible | чаты: диалоги (≤ 60), группы (≤ 40), оверлей, viewer uuid (`messages:viewer-uuid`), хвост треда (`messages:thread:<uuid>:first`, ≤ 40 сообщений, ≤ 64 тредов, только wire/шифртекст и метаданные; optimistic-сентинелы и plaintext-превью при наличии wire не персистятся); лента: первая страница панели; люди/сообщества: списки владельца; публичный профиль и посты; музыка: библиотека/плейлисты | нет (приватный `cacheDir`, данные уже видимы серверу и приложению) | чаты 14 дней (`CHAT_DISK_THREAD_TTL_MS`); лента 12 ч; люди/сообщества/профиль 24 ч; музыка 7 дней (проектные значения) | бюджет данных 32 MiB / 256 записей; ≤ 256 KiB на ключ (превышение — skip с метрикой `skippedBySize`); LRU + TTL |
| D2 — зашифрованный warm plaintext (целевое) | расшифрованный хвост чатов (≤ 32 треда × ≤ 40 строк, референс RN `decrypt_warm_disk_core.ts`: `DECRYPT_WARM_MAX_THREADS=32`, `DECRYPT_WARM_MAX_ROWS=40`, `DECRYPT_WARM_SCHEMA_VERSION=1`) | AES-256-GCM с неэкспортируемым ключом AndroidKeyStore; файл в `noBackupFilesDir`; AAD = owner uuid; открывается после подтверждённой разблокировки FSCP-профиля (не просто `Authenticated`); пока FSCP locked — D2 не читается и не пишется; wipe на logout/lock (отдельно от cache-каталогов) | как D1 (14 дней) | ≤ 32 треда; включается только после security-ревью/ADR; по умолчанию выключен |
| D3 — медиа/FRC | файлы `(url, bucket)` изображений, обложки, аватары; FRC-файлы и выходы `PlatformImageCodec` в `flora_media` (`AuthMediaLoader` — транспорт: его текущая публикация в caller `cacheDir` без `.part`/bucket не является D3-хранилищем, §6.1/§6.2); ciphertext медиа E2E — только в sandbox/зашифрованном контейнере | публичные/серверные медиа — plain cache; E2E plaintext — запрещён | 14 дней (`DiskCachePolicy.DEFAULT_MAX_AGE_MS`) | 192 MiB / 2000 записей (дефолт `DiskCachePolicy`); pins для видимых строк — целевое; см. §6 |

Не персистятся на диск (только память): все `settings:*` (`settings:me`, `settings:security`, `settings:feed`, `settings:privacy`; email, телефон и др. PII и личные настройки), уведомления (превью/чужие имена), поисковые запросы и результаты, `auth:me` (профиль целиком; у `messages:viewer-uuid` хранится только owner uuid, он и так лежит в конверте как `owner`; owner для гидратации берётся из стабильного owner-id сессии, а не с диска, §14), токены/ключи (ими владеет FFI в `noBackupFilesDir` через `AndroidStateStore`).

Гидратация (`FloraDiskHydrator`, целевое):

- стартует при переходе сессии в `Authenticated`, как только доступен стабильный `ownerUserUuid` (целевое поле `SessionStateDto`/`FloraSessionState.Authenticated`; сейчас его нет, и owner берётся из `/me` после quiet 400 мс — §9/§14). Гидратация не ждёт quiet window и покой UI; читает только whitelist персистентных ключей, в порядке: `messages:conversations` → `messages:groups` → `messages:overlay` → `messages:viewer-uuid` → ключи активного маршрута → `feed:*` → `people:*`/`communities:*`/`profile:*`/`music:*` → индекс тредов и топ-треды;
- **барьер первого кадра:** критическая часть (сначала `messages:*` и ключи активного маршрута) выполняется на `Dispatchers.IO` до раскрытия авторизованного контента, ожидание ограничено 200 мс (`withTimeoutOrNull`); после завершения или таймаута UI рисует первый кадр, `peek` видит уже гидратированные ключи, остальное догидратируется после кадра. Ожидание ≤ 200 мс входит в cold-start бюджет; при таймауте первый кадр показывает обычную загрузку для не готовых ключей;
- конверт проверяется по `schema` и `owner`; чужие/старые/битые записи удаляются; TTL снапшота проверяется (просроченные не гидратируются); `owner` сверяется с `ownerUserUuid` на каждой записи;
- значения кладутся в L1 с исходным `updatedAt` (как `fetchedAt`), поэтому `ageMs`/TTL работают штатно, а `peek` отдаёт их сразу;
- гидратация может быть отменена сменой владельца/выходом; late results в L1 не пишутся;
- **блокер:** без стабильного `ownerUserUuid` до первого кадра гидратация D1 стартует только после сетевого `/me` (после quiet 400 мс), поэтому выигрыш «первый холодный кадр из D1» недостижим; до закрытия блокера D1 ускоряет только открытия после первой гидратации/прогрева, а не первый холодный кадр.

Write-through и инвалидация:

- после успешного `fetch`/`put` персистентного ключа (и по завершении `prefetch`) запись ставится в последовательную IO-очередь на ключ; одинаковые ключи коалесцируются (последнее значение побеждает);
- снапшот собирается без transient-флагов UI (`loading`, `error`, `refreshing`, `staging`), с сортировкой/дедупликацией, как в `ChatDiskCachePolicy`;
- `invalidate`/`invalidatePrefix` удаляют и дисковые записи (через ту же очередь, чтобы не гоняться с write-through);
- каждая запись захватывает epoch владельца; если пока шла запись владелец сменился, запись отбрасывается;
- ошибки диска (нет места, IO) не пробрасываются в UI: метрика + пропуск;
- запись и удаление — только вне main thread; замена файла — через `.part` + атомарную подмену цели (требование; текущий `PlatformDiskCache.put` удаляет target до `renameTo` — неатомарно, читатель может получить временный miss, `.part` игнорируется `restore()`; без fsync для кэша допустимо); снапшот > 256 KiB на ключ D1 не пишется (`skippedBySize`).

Wipe и владелец:

- конверт (`owner`) хранит нормализованный owner uuid; гидратация и запись сверяют его с текущим владельцем;
- владелец для всего wipe берётся из стабильного `ownerUserUuid` (`SessionStateDto` → `FloraSessionState.Authenticated`); смена `ownerUserUuid` при сохранённом `Authenticated` (в т.ч. после завершения idle-цепочки) обязана проходить тот же wipe/reset, что и выход из сессии; сейчас `wipeSessionStateAsync` вызывается только по булеву `previousSignedIn && !signedIn` — зазор §14;
- `wipeSessionStateAsync` уже чистит `flora_disk_cache`, `flora_media`, `flora_files`, `flora_camera`, sandbox; целевое расширение — добавить D1-каталог в `WIPE_CACHE_DIRECTORIES`, отдельный wipe D2 в `noBackupFilesDir`, отмену всех работ с тегом `flora-preload` (`cancelAllWorkByTag`) и сброс очередей write-through/гидратации;
- `PlatformDiskCache.clearAll` остаётся единственной точкой wipe cache-каталогов; D2 в `noBackupFilesDir` чистится отдельно (`wipeSessionStateAsync`), никто кроме `FloraRuntime` и сервиса фоновых задач не вызывает `clearAll` напрямую.

Вытеснение и версионирование:

- данные: отдельный экземпляр `PlatformDiskCache`/`DiskCacheIndex` для D1 (проектные лимиты 32 MiB / 256 записей; per-family TTL по `updatedAt` конверта) + prune при гидратации, после записей и на старте;
- медиа: отдельный экземпляр 192 MiB / 2000 записей / 14 дней; pins для видимых/ближайших строк (целевое — прокинуть pins в `PlatformDiskCache`);
- schema per family (`CHAT_DISK_SCHEMA_VERSION = 1` и собственные версии для ленты/людей/сообществ/профиля/музыки); при несовпадении запись удаляется, миграций на диске нет — холодный старт просто начнётся без неё.

## 6. Медиа и FRC

### 6.1 Существующие строительные блоки

| Компонент | Что уже есть |
| --- | --- |
| `MediaLogic` | лимиты изображений/аватаров/постов/видео; `FRC_BUCKET_WIDTHS = [128, 256, 384, 512, 768, 1024, 2048]`, `FRC_FULL_BUCKET = 2048`, допуск `1.08`, качества 85/95/85 (`FRC_DEFAULT_QUALITY`, `FRC_FULL_BUCKET_QUALITY`, `FRC_SCALED_BUCKET_QUALITY`), версии `FRC_VERSION_MIN..MAX`, лимиты размеров/пикселей, `sniffImageHeader`, нормализация MIME, `MEDIA_CACHE_DIRECTORY = "flora_media"` |
| `FrcI` | JNI-обёртка `libfrc_i_mobile_ffi.so`: `encodeFile`, `decodeFile`, `decodeFileScaled(input, output, maxDimension, quality)`, `readInfo`; ленивая загрузка; отсутствие библиотеки → `FrcIOutcome.Unavailable`; ошибки кодовые |
| `PlatformImageCodec` | адаптер путей/транскода: `prepareAvatar`, `prepareMessageImage`, `preparePostImage`, `transcode` (FRC-I через `FrcI.decodeFileScaled`, raster — `BitmapFactory`/`Bitmap.compress`), `decodeFrcScaled`, `decodeScaledBitmap`; пути ограничены `allowedRoots`; fallback JPEG/PNG/WebP; выходные файлы по умолчанию создаются в `cacheDir/flora_media` (`newOutputFile`), поэтому E2E-plaintext не должен использовать этот адаптер с default-корнем (§6.5) |
| `AuthMediaLoader` | авторизованная загрузка через FFI `api.download` в sandbox-файл (байты не идут через bridge), лимит 128 MiB, таймаут 60 с, отмена через `cancelCommand`, память LRU 64 записи / 64 MiB (`MediaLruCache` хранит `CachedMedia` — путь/размер/тип файла, не bitmap), публикация в переданный caller `cacheDir` через delete+copy (расширение по Content-Type, в т.ч. `image/x-frc-i`/`fri`; без `.part`, без bucket-ключа и без FRC-индекса), upload с ограничением корней; в UI-путях пока не инстанцируется (только тесты и `fromFfiClient`) |
| `PlatformDiskCache` / `DiskCachePolicy` | дисковый LRU 192 MiB / 2000 / 14 дней, `flora_media` в `WIPE_CACHE_DIRECTORIES`; `DiskCacheIndex` поддерживает `pinnedKeys`, но `PlatformDiskCache` pins пока не прокидывает (целевое) |
| `ChatThreadsPrefetchPolicy` | бюджеты чат-медиа: `CHAT_MEDIA_WARM_IMAGES_PER_THREAD = 6`, `CHAT_MEDIA_WARM_VOICES_PER_THREAD = 3`, `CHAT_MEDIA_WARM_IMAGES_PER_RUN = 24`, `CHAT_MEDIA_WARM_VOICES_PER_RUN = 12` (константы есть, вызовов нет) |
| RN-референсы политик | `frc_image_cache.ts` (content-addressed `(URL, bucket)`, `.part`-протокол, persisted index, leases/pins, LRU 192 MiB/2000; 14 дней — верхний TTL Kotlin `DiskCachePolicy.DEFAULT_MAX_AGE_MS`, в RN FRC-кэше TTL нет), `frc_media_mode.ts` (полосы visible/near/background, `ROWS_BEHIND_GESTURE=1`), `media_bandwidth.ts` (EWMA α=0.25, `LEAD_SECONDS=4`, `MIN/MAX_ROWS_AHEAD=2..10`, дефолты 256 KB/s и 200 KB/изобр., порог 16 KiB, persist каждые 5 валидных сэмплов), `staged_page_prewarm.ts` (первое изображение первых `rowsAhead` постов staged-страницы) |

### 6.2 Пайплайн (целевой)

1. **Ключ и бакет.** Кэш-единица — `(url, bucket)`, где `bucket = bucketForWidth(displayWidthPx)` (наименьшая ступень `FRC_BUCKET_WIDTHS`, покрывающая ширину с допуском 1.08; full 2048 — только лайтбокс). Аватар 45 dp: 3× (135 px) → 128 (`128 × 1.08 = 138.2 ≥ 135`), 4× (180 px) → 256; ячейка коллажа → 512/768; фото на всю ширину (360 dp: 3× → 1024, 4× → 2048). Один источник декодируется в разные бакеты независимо.
2. **Загрузка.** Транспорт — FFI `api.download` через `AuthMediaLoader` в sandbox → проверка размера/MIME/сигнатуры через `MediaLogic.sniffImageHeader`. Байты не пересекают FFI. Таймаут 60 с; отмена при уходе с экрана/шлюза. Предпосылка: `AuthMediaLoader.load()` сейчас после скачивания сам копирует файл в переданный `cacheDir` (delete+copy, без `.part`/bucket), поэтому для FRC-пайплайна нужен режим загрузки только в sandbox или обёртка над `api.download`; финальную публикацию выполняет FRC-хранилище шага 4. Лимит префетча по типу ассета из `MediaLogic`: аватары ≤ `MAX_AVATAR_BYTES` (2 MiB), изображения сообщений/постов ≤ `MAX_MESSAGE_IMAGE_BYTES`/`MAX_POST_IMAGE_BYTES` (5 MiB); объект больше — skip с метрикой `skippedBySize`.
3. **Декодирование.** `FrcI.decodeFileScaled(input, output, maxDimension, quality)` в отдельном бакете off-main; при `Unavailable`/ошибке — `PlatformImageCodec` (legacy). FRC-заголовок проверяется на версию/измерения/пиксели.
4. **Публикация.** Атомарно: `<key>.<nonce>.part` → декод в `<key>.<nonce>.out.part` → сверка сигнатуры с заявленным форматом → rename в финальный `(url, bucket)` файл. Финальный путь никогда не используется как временный.
5. **Индекс и вытеснение.** Целевой персистентный индекс (аналог RN `FrcCacheIndexStore`) поверх `DiskCacheIndex`: LRU 192 MiB / 2000 / 14 дней; `pinnedKeys` — файлы видимых и соседних строк (в `PlatformDiskCache` pins ещё не прокидываются; текущий `restore()` сканирует каталог при init — целевой индекс восстанавливается без скана на первом кадре). При промахе индекса — ленивая сверка с каталогом, drift чинится off-critical-path.
6. **Память.** Существующий `MediaLruCache` в `AuthMediaLoader` (64 записи / 64 MiB) хранит `CachedMedia` (путь/размер/Content-Type файла, вес = размер файла), а не декодированные bitmap. Целевой LRU декодированных bitmap (отдельный бюджет, например ≤ 32 MiB; замер) с очисткой на trim/memory pressure; большие bitmap не держатся дольше видимой полосы.
7. **Fallback.** При отсутствии FRC-библиотеки используется legacy-декод; при ошибке сети/декода ячейка остаётся с плейсхолдером геометрии, без краша и без ретрай-шторма.

### 6.3 Полосы видимости и оценка канала

- Полоса строк: `visible` (реально на экране) и `near` (±1 строка) декодируют все изображения строки; `background` (глубина `rowsAhead` в направлении жеста, `ROWS_BEHIND_GESTURE = 1` в обратную сторону) скачивает только первое изображение строки с низшим приоритетом декода; строки вне полосы не декодируются (попадания в кэш всё равно рисуются).
- `rowsAhead` — порт `media_bandwidth.ts`: EWMA пропускной способности (α = 0.25) по сэмплам ≥ 16 KiB, `rowsAhead = clamp(2..10, round(kilobytesPerSecond × 4 с / avgImageKB))` (скорость и средний размер в KB, не килобитах), дефолты 256 KB/s и 200 KB, сохранение каждые 5 валидных сэмплов (локальное хранилище настроек, не секрет).
- Сеть (целевое; в коде пока только булев `canWarmNetwork`): офлайн → полоса 0; `CELLULAR` → полоса предзагрузки 0 (грузится только видимое/соседнее по требованию), чат-медиа-warm выключен; `WIFI`/`ETHERNET` → полная полоса в пределах квот.
- Занятость UI (целевое): во время `DRAG`/`MOMENTUM`/`PAGER`/`STRIP`/`TOUCH`/`ROUTE` decode глубокой полосы и idle-медиа-warm на паузе; visible/near продолжают декодироваться (идут по кадру), если это укладывается в бюджет — при просадке кадра приоритет у visible.

### 6.4 Медиа-прогрев по направлениям

| Направление | Что прогревается | Триггер и гейты | Квоты (проект/существующие) |
| --- | --- | --- | --- |
| Лента | полоса `visible/near/background`; первое изображение первых `rowsAhead` постов staged-страницы | полоса — по viewability; staged prewarm — при получении staged-страницы, не блокирует attach, только активная панель, не поиск, сеть разрешает, settled/busy-guard | rowsAhead 2..10; первое изображение на пост; дедуп URL; full-бакет только в лайтбоксе по тапу |
| Чаты | ciphertext изображений/голоса верхних тредов после префетча первой страницы; аватары списка диалогов | после этапа `MESSAGES` и тред-префетча; активный тред исключён; только шлюз + покой; `CELLULAR` выключено; аватары — первые ≤ 12 строк списка | `CHAT_MEDIA_WARM_IMAGES_PER_THREAD=6`, `VOICES_PER_THREAD=3`, `IMAGES_PER_RUN=24`, `VOICES_PER_RUN=12`; аватары ≤ 12; запуск на IO, без расшифровки |
| Люди / Сообщества / Профиль / Уведомления | аватары и обложки первых строк | после соответствующего этапа данных; только idle, шлюз, сеть; квота на этап, дедуп по URL | ≤ 12 аватаров/обложек на этап; avatar-бакеты 128/256 |
| Музыка | обложки первых ≤ 12 элементов библиотеки/плейлистов | после этапа `MUSIC`, lowest priority | ≤ 12 обложек; аудио-потоки не прогреваются (только по воспроизведению) |

Общие правила: медиа-warm не имеет собственной сети вне шлюза; отменяется на закрытии шлюза/фоне/офлайне/смене владельца; не конкурирует с P0 visible; при промахе ячейка грузит сама. Байтовый бюджет прогрева на сессию — 16 MiB (лента + чат-медиа + аватары) — **жёсткий cap очереди**: перед постановкой warm-кандидата проверяется `bytesPrefetched + размер ассета ≤ 16 MiB`, при превышении кандидат пропускается с метрикой `skippedByBudget`; числовые квоты (`6/3/24/12/12`, аватары/обложки ≤ 12) — верхние границы, действует `min(квота, остаток бюджета)`. Видимая и соседняя полоса (`visible`/`near`) грузится по требованию в рамках отображения и в 16 MiB warm-cap не входит; cap считает только `background`-полосу, staged prewarm, аватары/обложки и chat-media warm. Проектное значение требует замера и настройки по метрикам.

### 6.5 E2E-медиа

- Медиа чатов — шифртекст (XChaCha20-Poly1305 STREAM, ключ из FSCP-конверта). Предзагрузка скачивает **только шифртекст** в sandbox/ephemeral-хранилище или зашифрованный контейнер; расшифровка и декодирование — только при открытии треда, в памяти/временном файле, который удаляется после использования.
- Расшифрованные E2E-изображения **не пишутся** в общий `(url, bucket)` FRC-кэш и `flora_media`: это plaintext пользовательского контента. Допустимый вариант — отдельный зашифрованный контейнер (AndroidKeyStore AES-GCM, `noBackupFilesDir`, AAD owner + asset uuid), очищаемый на logout и по TTL. Расшифровка/декод E2E пишут только в ephemeral-каталог вне `flora_media`/D3 (или в зашифрованный контейнер) и удаляют файл после показа/закрытия треда; `PlatformImageCodec` с его default-выходом в `flora_media` для E2E запрещён (нужен отдельный `outputRoot` или не использовать его). Тест обязан проверять отсутствие E2E-plaintext в `flora_media` и в D3-индексе.
- Ключи кэша E2E-медиа скоупятся владельцем и assetUuid; после смены владельца/выхода — wipe; повторное использование файлов между аккаунтами запрещено.
- Голос: ciphertext blob скачивается по бюджету `CHAT_MEDIA_WARM_VOICES_PER_*`; расшифровка/плеер — только по тапу.

### 6.6 Производительность и отмена

- Декод и запись файлов — только на IO-диспетчерах; main thread никогда не читает/декодирует/пишет.
- Ограниченная очередь: не более 2 параллельных загрузок и 1 декода на устройство (проектные значения), приоритеты P0 > P1 > P2; single-flight по `(url, bucket)` и по url.
- Отмена: при уходе с экрана/потере фокуса/закрытии шлюза/фоне/офлайне/логауте; `AuthMediaLoader.cancel(requestId)` отменяет FFI-транзакцию; частичные `.part` удаляются.
- Память: контролируемый LRU декодированных изображений; на trim освобождать глухую полосу; не держать полный набор обложек/аватаров в памяти.
- Метрики: cache hit ratio по bucket, decode p95, bytes prefetched per session, skipped by network/size/budget, frames over budget во время декода.

### 6.7 Состояние и зазоры медиа/FRC

- Реализованы примитивы: `MediaLogic`, `FrcI`, `PlatformImageCodec`, `AuthMediaLoader`, дисковый `PlatformDiskCache`/`DiskCacheIndex` (медиа-бюджеты), квоты чат-медиа в `ChatThreadsPrefetchPolicy`. `AuthMediaLoader` не инстанцируется в UI (только тесты/фабрика `fromFfiClient`); `PlatformImageCodec` подключён только в `ProfileAvatarEditorModal` (подготовка аватара), не для загрузки/кэша списков.
- Не реализовано: Kotlin-загрузчик изображений для ленты/аватаров (сейчас инициалы/цветные плейсхолдеры без загрузки изображений), FRC content-addressed кэш `(url, bucket)` с публикацией через `.part` + rename/персистентным индексом/pins, `MediaBandwidthEstimator`, полосы `visible/near/background`, staged-page prewarm (`shouldPrewarmStagedPage` вызывается только тестом), аватары/обложки warm, чат-медиа warm, подключение `FrcI` к UI. Всё перечисленное — целевое.
- Путь публикации: текущая `AuthMediaLoader.load` пишет финальный файл в caller `cacheDir` через delete+copy и ключует память по URL без bucket; `PlatformImageCodec.newOutputFile` создаёт выходы в `cacheDir/flora_media`. Это допустимо для публичных ассетов и редактора аватара, но не для E2E-plaintext и не как FRC-публикация: целевой загрузчик разделяет транспорт (sandbox) и атомарную публикацию FRC-хранилища (§6.2, §6.5); `AuthMediaLoader` нельзя направлять в `flora_media` как D3-хранилище без этой обёртки.

## 7. Фоновая предзагрузка

### 7.1 Модель

Фоновая работа выполняется только планировщиком ОС (WorkManager; `work-runtime-ktx 2.9.1` уже в `core/platform`, используется `FloraApkInstallWorker`/`UpdateCoordinator`) и только по двум поводам:

1. **Push-триггер** — после FCM-сообщения о новом сообщении в чате: одноразовый уникальный warm чата.
2. **Периодический refresh** — ограниченное обновление устаревших дисковых снапшотов по расписанию.

Никаких других фоновых механизмов (непрерывный polling, exact alarm, foreground service ради прогрева) нет. Медиа-прогрев в фоне — отдельная **опциональная** настройка (по умолчанию выключена).

### 7.2 Push-триггер (warm чата)

- `FloraPushMessagingService` при получении data-сообщения для чата (`PushPayloadIntent.Message` после `PushPayload.parse`; типы `message`/`secure_message_v1`, `conversationUuid` уже провалидирован; без открытия приложения) ставит `OneTimeWorkRequest` в уникальную работу на беседу `flora-chat-warm:<первые 16 hex-символов SHA-256(conversationUuid)>` с `ExistingWorkPolicy.KEEP` и тегом `flora-preload` (имя без сырого uuid, чтобы uuid не попадал в логи имён работ). Альтернатива «одна общая очередь `flora-chat-warm` с KEEP» отклонена: push по другой беседе потерялся бы, пока висит первая. Сейчас сервис только диспатчит уведомление, постановка работы — целевое (§7.6).
- Входные данные задачи: только `conversationUuid` (идентификатор, уже присутствующий в push). Никаких токенов, ключей, текстов, превью.
- Constraints: `NetworkType.CONNECTED`, `setRequiresBatteryNotLow(true)`.
- Worker `FloraBackgroundPreloadWorker` (целевое; предпосылка — headless-вход FFI без Activity/Compose): поднимает минимальный FFI-хост (`AndroidStateStore.configure` до FFI-вызовов), восстанавливает сессию из зашифрованного хранилища (`AndroidStateStore`, `noBackupFilesDir`), проверяет `Authenticated` и наличие `ownerUserUuid`; FFI обязан уметь восстановить `SessionStateDto` с владельцем без UI (при необходимости — явный bootstrap/handshake с сохранённым `uiBuildId`; §14). Если сессия не подтверждена — успешный no-op. `conversationUuid` должен принадлежать текущему владельцу (есть в списке диалогов), иначе no-op. Загружает список диалогов и первую страницу треда **в шифртексте** через FFI, пишет D1-снапшоты, сверяя `owner`/`updatedAt` (более старую запись не перезаписывает).
- Бюджет: ≤ 2 запроса, ≤ 1 MiB, `withTimeout(15 s)`; приложение на переднем плане (`ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)`, `lifecycle-process` уже в зависимостях) — worker завершается без работы (UI важнее).
- Результат: success; `Result.retry()` только на транзиентной сетевой ошибке и при `runAttemptCount < 2` (далее успешный skip с метрикой), backoff WorkManager; бесконечных retry-циклов нет.
- Расшифровка и медиа в push-триггере не выполняются.

### 7.3 Периодический refresh

- `PeriodicWorkRequest` (уникальная работа `flora-preload-periodic`, **`ExistingPeriodicWorkPolicy.KEEP`**, не `ExistingWorkPolicy`): интервал 6 ч, flex 30 мин (проектные значения; минимум WorkManager 15 мин). При изменении интервала/constraints в новой версии — `ExistingPeriodicWorkPolicy.UPDATE` или новое имя работы (иначе `KEEP` оставит старую конфигурацию).
- Constraints: `NetworkType.UNMETERED`, `setRequiresBatteryNotLow(true)`; без charging (это текстовые снапшоты, небольшой объём); Doze/battery saver уважаются WorkManager. Уникальное имя `flora-preload-periodic` с тегом `flora-preload`.
- Область: только D1-снапшоты, которые уже существуют (не создаёт новые семейства), в фиксированном порядке приоритета: чаты (диалоги → группы → топ ≤ 12 тредов шифртекста), лента (первые страницы панелей), люди/сообщества (списки владельца), профиль/музыка при наличии. Не обновляет уведомления, настройки, поиск.
- Бюджет: жёсткий cap на запуск — ≤ 8 запросов, ≤ 2 MiB, `withTimeout(15 s)`; проход идёт по списку приоритета и останавливается, когда следующий запрос превысит остаток (частичное обновление — норма; необработанные семейства сохраняют прежний `updatedAt` и обновятся в следующий запуск). Если приложение стало foreground — задача прекращает работу (`isStopped`/флаг foreground); запись только при более новом `updatedAt`.
- Результат: success (в т.ч. при частичном пропуске); retry только на транзиентной ошибке и при `runAttemptCount < 2` с backoff WorkManager. После logout/смены владельца работа отменяется (`cancelAllWorkByTag`); поскольку периодическая работа тоже отменяется, при следующем входе/старте приложения она регистрируется заново (иначе расписание не возобновится).

### 7.4 Опциональный фоновый медиа-прогрев

- Отдельная настройка (по умолчанию **выключена**): «прогревать медиа в фоне».
- Условия: `NetworkType.UNMETERED` + `setRequiresCharging(true)` + `setRequiresBatteryNotLow(true)`; `PowerManager.isPowerSaveMode` → пропуск.
- Область: только публичные/серверные медиа (аватары, обложки, первые изображения ленты) в D3; E2E-медиа чатов в фоновый медиа-прогрев не входит (ни plaintext, ни шифртекст — их предзагрузка идёт только через foreground-idle-путь по бюджету §6.4, видимое/соседнее — по требованию; push-триггер медиа не греет), plaintext E2E запрещён везде.
- Бюджет: ≤ 24 изображения, ≤ 20 MiB за запуск, ≤ 60 с; те же лимиты дискового LRU 192 MiB/2000; отмена при потере constraints/foreground.
- Период: отдельная periodic-работа (например, 12 ч, тег `flora-preload`), только при включённой настройке; выключение настройки отменяет работу.

### 7.5 Безопасность и изоляция фона

- Входные данные WorkManager не содержат секретов, текстов и токенов; сессия восстанавливается FFI из `AndroidStateStore` (AndroidKeyStore, AES-256-GCM, `noBackupFilesDir`). Worker сверяет `ownerUserUuid` восстановленной сессии с владельцем D1-снапшота и с активным владельцем (epoch) до чтения/записи; несовпадение — no-op/отклонение записи.
- Запись фона — только в D1/D3 по правилам tiers; E2E plaintext (D2) фон не пишет; поиск в фоне не выполняется.
- Логи: только имена/теги работ (без сырых uuid), счётчики, длительность, причина пропуска; никаких `handle`/URL/текстов.
- Выход из сессии/смена владельца: отмена всех работ с тегом `flora-preload` (`WorkManager.cancelAllWorkByTag`), `PlatformDiskCache.clearAll` (через `wipeSessionStateAsync`), wipe D2, сброс очередей; поздние записи worker'а отклоняются по owner/epoch.
- Приложение не запускает worker вручную в пределах сессии; foreground-предзагрузка и фон не дублируют друг друга: worker уступает UI, а UI при гидратации сверяет `updatedAt`.

### 7.6 Состояние и зазоры фона

Реализованы: зависимость WorkManager (`work-runtime-ktx 2.9.1` в `core/platform`), `FloraApkInstallWorker`, `UpdateCoordinator` (пример unique work), `FloraPushMessagingService` (приём/диспатч уведомлений), `AndroidStateStore`, wipe диска в `FloraRuntime`. Не реализованы: `FloraBackgroundPreloadWorker`, `BackgroundPreloadPolicy`, постановка задач из push-сервиса, периодический refresh, настройка фонового медиа-прогрева, отмена работ на logout, headless-восстановление FFI-сессии в worker'е (предпосылка §14), owner-проверка и re-enqueue периодической работы после logout — целевое.

## 8. Направления

### 8.1 Чаты

Поверхности: `MESSAGES` (нижний таб), `MESSAGES_THREAD` (из списка, deep link, push).

Что прогревается:

- **Список (idle-этап `MESSAGES`, первый в цепочке):** `MessagesApi.loadConversations`, `listGroups`, `getOverlay`, `viewer uuid` из `auth:me` → ключи `messages:conversations`, `messages:groups`, `messages:overlay`, `messages:viewer-uuid`, TTL 15 с; write-through в D1 (чаты: ≤ 60 диалогов, ≤ 40 групп, оверлей, `messages:viewer-uuid`; wire/метаданные; optimistic-сентинелы и plaintext-превью не персистятся) — целевое, D1 не подключён.
- **Первые страницы тредов (после `MESSAGES`):** `ChatThreadsPrefetcher` в `FloraPreloadRuntime.kt`.

Политика тред-префетча:

- **Триггеры:** завершение этапа `MESSAGES`, смена маршрута, открытие/закрытие активного треда (`LocalFloraPreloadController.setActiveThread`), явный `requestThreadPrefetch`. Перед запуском — дебаунс `400 мс`; запуск идёт через общий `IdleTabPreloadSerializer`.
- **Кандидаты (`selectThreadPrefetchCandidates`):** DM — непустые `conversationUuid` и `otherUserUuid`, активный тред исключён; сортировка: непрочитанные первыми, затем `lastMessageAt` по убыванию; не больше `12` (`CHAT_PREFETCH_MAX_DM`). Группы — непустой `conversationUuid`, активный тред исключён; сортировка: непрочитанные первыми, затем `lastMessageAt` (или `createdAt`), по убыванию; не больше `6` (`CHAT_PREFETCH_MAX_GROUPS`).
- **Свежесть (`threadNeedsMessagesFetch`):** грузить, если страницы нет (инвалидация удаляет ключ, поэтому это же покрывает снятую страницу); не грузить, если `isFetching` или возраст меньше `20 с` (`CHAT_PREFETCH_MIN_REFRESH_AGE_MS`); грузить, если `lastMessageAt` из списка новее последнего элемента кэшированной страницы (`items.lastOrNull().createdAt`; страница oldest-first). В `ChatThreadsPrefetcher.probe` флаги `isFetching`/`isInvalidated` всегда false — in-flight дедуплицируется `cache.fetch` (single-flight), инвалидация = отсутствие ключа.
- **Исполнение:** кандидаты обходятся последовательно; перед каждым запросом проверяются `canRun` (шлюз и завершённый `MESSAGES`) и неизменность активного треда; запись — первая страница до 20 сообщений (`MESSAGES_THREAD_LIMIT`) в `messages:thread:<uuid>:first` с TTL `15 с`; активный тред пропускается и при отборе, и перед запросом; write-through успешной страницы в D1 (≤ 40 сообщений, ≤ 64 тредов, 14 дней, только шифртекст) — целевое.
- **Диск и фон (целевое):** D2 (зашифрованный plaintext-warm) — только целевой опциональный tier (§5.2); push-триггер (§7.2) греет одну беседу + тред в D1 шифртекстом; периодический refresh (§7.3) обновляет D1-снапшоты чатов.
- **Медиа (целевое):** после тред-префетча и только в idle — ciphertext-медиа верхних тредов по квотам `CHAT_MEDIA_WARM_*` и аватары первых ≤ 12 строк списка (§6.4); расшифровка и plaintext на диск не выполняются.

Read path:

- `MessagesScreen` синхронно засевает `conversations`, `groups`, `overlay` из `peek` (после гидратации L2 — с холодного старта, целевое); полный лоадер включается, только если пусты все три ключа; `viewerUuid` тоже засевается из кэша, но на промахе экран сейчас запрашивает `MessagesApi.viewerUserUuid()` (отдельный `/api/auth/me`), тогда как хост заполняет тот же ключ из `auth:me` — целевое: один загрузчик на `messages:viewer-uuid` (§13). Мутации списка (отправка, чтение, архивация, папки, mute, создание группы и т. п.) обновляют `messages:overlay` через `put`/`invalidate`, а `conversations`/`groups`/`overlay` инвалидируются по событиям изменений (L2-инвалидация — целевое).
- `MessagesThreadScreen` синхронно читает `peek` для `threadFirst(uuid)` и применяет страницу до сети треда (`applyThreadPage` после резолва peer из conversations), затем делает `fetch` с TTL `60 с`; помечает активный тред для исключения из префетча; отправка/удаление/чтение инвалидируют `threadFirst(uuid)` и `messages:conversations`, удаление диалога — также `messages:overlay` (в L1; L2 — целевое). **Зазор единого `auth:me`:** `applyThreadPage` при каждом вызове (в т.ч. для кэшированной страницы) напрямую вызывает `MessagesApi.viewerUserUuid()` → отдельный `/api/auth/me` мимо ключа `messages:viewer-uuid` (§10/§13).

Безопасность: страницы тредов в кэше — `ThreadMessagesPage` из `ThreadMessageDto` (шифртекст/wire в `encryptedPayload`); расшифровка в предзагрузчике не выполняется. Медиа-кэш E2E — только шифртекст/ephemeral (§6.5). Кэш очищается при выходе/смене владельца; содержимое сообщений и ключи не логируются.

Бюджет и статус: 3 сетевых запроса списка (`loadConversations`, `listGroups`, `getOverlay`) + `messages:viewer-uuid` из `auth:me` (без отдельного сетевого запроса при уже полученном `/me`; сейчас `MessagesScreen` на промахе делает отдельный `/api/auth/me` — зазор §13); до `18` логических страниц тредов (`12 + 6`). `MessagesApi.loadConversations/loadMessages` используют адаптивную пагинацию (`loadMessagesNewestFirst`): одна логическая страница может стоить нескольких HTTP-запросов (курсоры/повтор с меньшим `take`), поэтому бюджет — по логическим операциям, верхняя граница HTTP-запросов выше. Один прогон одновременно; пауза при не-покое, фоне и офлайне. Зазоры: `groupDetail` не заполняется (нужен slug, которого нет в кандидатах); стабильный id владельца в `Authenticated` отсутствует — владелец перепроверяется через `/me` по TTL только пока idle-цепочка не завершена (после завершения хост её не перепроверяет, §4.2/§9); медиа-warm/D2/фон — целевые.

### 8.2 Лента

Поверхность: `FEED` с панелями `recommendations` и `subscriptions`.

Кэшируемая единица: `FeedListState` (элементы, `nextCursor`, `generatedAt`, флаги загрузки/ошибки/обновления) под ключом `feed:<kind>`.

Механизмы предзагрузки:

1. **Кэш первой страницы (экранный).** `FeedScreen` синхронно читает `peek(feed:<kind>)`: при наличии элементов список рисуется сразу, `loading = false`. Первая страница грузится через `fetch` с TTL `15 с` и сохраняется в кэш (`persistFeedState`); write-through в D1 (первая страница панели, TTL снапшота 12 ч, без transient-флагов) — целевое, D1 не подключён. Обновления вовлечённости (лайк, репост, комментарии) патчат состояние и переписывают кэш загруженных панелей (`updateAllFeedStates`). Явное обновление инвалидирует ключ L1 и делает `fetch(force = true)` (D1-инвалидация — целевая); обновление по баннеру «новые посты» инвалидирует обе панели. **Зазор:** `refreshActive` снимает L1-ключ до сетевого запроса; при ошибке `stateCache` экрана сохраняет элементы (`failRefresh`), но L1 пуст — после ухода с экрана и возврата показывается загрузка. Целевое исправление: не инвалидировать L1 до сети — `fetch(force = true)` сам перезаписывает ключ только при успехе и сохраняет старое значение при ошибке (§13/§14). Дополнительный зазор единого `auth:me`: `FeedScreen` при входе вызывает `FeedApi.myUsername()` (`/api/auth/me`) напрямую, а не `auth:me` (§10/§13).
2. **Staged-страница следующей порции.** `FeedPrefetchPolicy` + `FeedPaginationLogic`:
   - старт — приближение к концу в пределах `2.5` экрана (`PREFETCH_END_THRESHOLD_VIEWPORTS`), только активная панель, не идёт поиск, есть `nextCursor`, нет `loading`/`refreshing`/`loadingMore`, нет запроса в полёте, нет уже готовой staged-страницы для текущего хвоста, сеть разрешает прогрев;
   - запрос идёт по курсору хвоста; ответ удерживается вне списка (`FeedStagingState`), пока список не в покое;
   - attach — только при `settled` (или принудительно у конца списка): `shouldAttachStaged`, затем проверка `canAttachToTail` — курсор текущего хвоста должен совпасть с курсором запроса; несовпадение отбрасывает staged-страницу;
   - ошибка сбрасывает staging (повтор возможен при следующем приближении к концу); смена `kind` или `generatedAt` сбрасывает staging; при добавлении страницы посты дедуплицируются по `postUuid`.
3. **Медиа-полоса и staged prewarm (целевое).** Видимая часть получает `visible/near` (декод всех изображений), глубокая — `background` (первое изображение, низший приоритет), глубина `rowsAhead` 2..10 из `MediaBandwidthEstimator` (§6.3). Для staged-страницы до attach прогреваются первые изображения первых `rowsAhead` постов (дедуп URL, позиционно); prewarm не блокирует attach; на сотовой сети глубокая полоса и prewarm выключены. Полный бакет изображения декодируется только в лайтбоксе по тапу.

Read path и ошибки: при неудачном обновлении элементы остаются в состоянии экрана (`failRefresh`), но L1-ключ к этому моменту уже снят `refreshActive` — после ухода с экрана вернётся загрузка (зазор выше); при неудачной пагинации список не очищается (`failLoadMore`). Поиск идёт своим путём (дебаунс 250 мс, §8.5) и предзагрузкой не прогревается.

Безопасность и границы: предзагрузка ленты — данные списка и публичные/серверные медиа (FRC-кэш D3); E2E-медиа в ленте отсутствуют. Хост не пишет `feed:*`: первая страница ленты зависит от персонального ранжирования и баннера новых постов, поэтому прогрев первой страницы, пагинации и медиа-полосы — экранный (дизайн-решение). Холодный старт с диском (целевое, зависит от owner-id §5.2/§14): D1-снапшот первой страницы даёт контент с первого кадра, если TTL снапшота (12 ч) не истёк.

Инвалидация: явное обновление и обновление по баннеру снимают ключи панелей (L1; D1-инвалидация — целевая); создание/удаление/редактирование поста сейчас патчит загруженные панели (`updateAllFeedStates`/`removePostFromCache`/`updatePostText`), целевое — также снимать `search:feed:*` (аудит мест мутаций — в §13).

### 8.3 Люди

Поверхность: `PEOPLE` (drawer), табы recommended / friends / followers / following и поиск.

Ключи: `auth:me`, `people:recommended`, `people:followers:<handle>`, `people:following:<handle>`.

Idle-этап `PEOPLE` (#5, после `MUSIC`, перед `COMMUNITIES`): хост грузит `recommended`, `followers(me)`, `following(me)` с TTL `15 с`. `username` берётся из `auth:me`; если username ещё неизвестен, recommended загружается, а списки с username пропускаются (экран догрузит их по требованию). Успешные списки уходят write-through в D1 (TTL снапшота 24 ч) — целевое. После этапа — прогрев аватаров первых ≤ 12 строк (avatar-бакеты 128/256, lowest priority, §6.4) — целевое.

Read path: экран засевает табы из `peek` (`readPeopleCacheSeeds`, `peopleSeededList`); таб `friends` выводится как пересечение followers и following; `loading = true` только если засеянных элементов нет. Загрузка таба идёт через `fetch` с TTL `15 с`, принудительное обновление — `force`. Поиск не прогревается спекулятивно; повторный запрос отдаёт кэш поиска (§8.5).

Инвалидация: follow / unfollow инвалидирует префикс `people:` (`invalidatePeopleCache`), инвалидирует `profile:<target>` и патчит `AUTH_ME.followingCount` (`patchCachedMeFollowingCount`); `search:people:*` снимается при появлении кэша поиска (целевое). В D1 `people:*`-снапшоты владельца удаляются/перезаписываются по тем же событиям (целевое, D1 не подключён); `search:people:*` на диск не пишутся. Целевое правило: любое место follow / unfollow (включая `ProfileScreen`) обязано вызывать ту же инвалидацию и патч; сейчас `ProfileScreen` только перечитывает свой профиль и кладёт `profile:<target>` (зазор §13).

Бюджет: `3` запроса за прогрев (`recommended` 40, `followers` 50, `following` 50); аватары ≤ 12; поиск не входит; без прогрева bitmap в фоне.

### 8.4 Сообщества

Поверхности: `COMMUNITIES` (хаб, drawer), `COMMUNITY` (детальная), `COMMUNITY_SETTINGS`.

Ключи: `communities:recommended`, `communities:owned`, `communities:subscriptions:<handle>`, общий `auth:me`.

Idle-этап `COMMUNITIES` (#6, после `PEOPLE`, перед `SETTINGS`): хост грузит `recommended(30)`, `owned()`, `subscriptions(me)` с TTL `15 с`; при отсутствии username recommended и owned загружаются, subscriptions пропускается (экран догрузит по требованию). `subscriptions(username)` внутри делает 2 HTTP-запроса (`/api/auth/profile/<handle>/communities` и `/api/auth/communities`) и мержит их. Успешные списки — write-through в D1 (TTL снапшота 24 ч, целевое); после этапа — прогрев аватаров/обложек первых ≤ 12 строк (§6.4, целевое).

Read path: хаб засевает три списка из `peek` (`readCommunitiesCacheSeeds`) и не показывает лоадер, если элементы есть; загрузка — `fetch` с TTL `15 с`, принудительное обновление — `force`. Поиск — по требованию, повторный запрос из кэша поиска (§8.5). Детальная `COMMUNITY` грузится по slug по требованию; в v1 не прогревается: в кандидатах хаба нет slug, спекулятивный прогрев деталей не подтверждён замером. При открытии детальная `CommunityScreen` сейчас вызывает `api.myViewer()` (`/api/auth/me`) напрямую, минуя `auth:me` — зазор единого `auth:me` (§10/§13).

Инвалидация: создание, join, leave и изменения сообщества должны инвалидировать префикс `communities:` (`invalidateCommunitiesCache`), `search:communities:*` (целевое, с появлением кэша поиска) и соответствующие D1-снапшоты (целевое). В хабе `communities:` уже инвалидируется; целевое правило распространяется на `CommunityScreen` (join/leave) и `CommunitySettingsScreen` — там вызов инвалидации нужно добавить (см. §13).

Бюджет: 3 логических вызова за прогрев (`recommended` 30, `owned`, `subscriptions`), но 4 HTTP-запроса (`recommended`, `owned` и 2 внутри `subscriptions`); аватары/обложки ≤ 12; без поиска и деталей.

### 8.5 Поиск

Поверхности: поиск в `FEED`, `PEOPLE`, `COMMUNITIES`, `NOTIFICATIONS`, `MUSIC` (серверные области) и локальный поиск в `MESSAGES`.

Области и API: `feed` `/api/auth/feed/search`, `people` `/api/auth/users/search`, `communities` `/api/auth/communities/search`, `music` `/api/music/tracks/search` и `/api/music/artists/search`; уведомления — `search`-параметр существующего списка (`FloraPreloadKeys.notifications(category, search)`); сообщения — локальная фильтрация уже загруженных строк списка (`searchMessagesListRows`), без сети.

Что кэшируется:

- **Результаты** — в памяти: `search:<scope>:<normalized-query>` → страница результатов (take 40), TTL `60 с` (`FloraPreloadTtl.SEARCH_MS`), пространство `search:` ограничено ≤ 16 записей и ≤ 4 MiB и не вытесняет корневые ключи. `scope` ∈ `feed`, `people`, `communities`, `music`; уведомления и сообщения в этот namespace не входят. На диск не пишутся. Ключ строит целевая функция `FloraPreloadKeys.search(scope, query)` с единой нормализацией: trim, схлопывание пробелов, lower, ≤ 80 символов.
- **История сессии** — последние ≤ 5 запросов на область в памяти для пустого состояния поиска (мгновенно на открытии); хранится отображаемый `trim`-текст, дедуп — по нормализованному ключу. На диск не пишется; очищается на logout/смене владельца.
- **Подсказки/теги** — статические строки из ресурсов/локали (см. §8.6), сети не требуют.

Политика:

- **Ввод:** дебаунс `250 мс` (в ленте уже есть; целевое правило для всех областей); новый символ/запрос отменяет предыдущий полёт; результат применяется, только если запрос всё ещё актуален; закрытие поиска/сброс запроса отменяет in-flight.
- **Повторный запрос:** `peek` отдаёт результат сразу (например, backspace к предыдущему запросу или повторное открытие после TTL-протухания — stale показывается, тихо обновляется).
- **Idle-этап `SEARCH`** (после `SETTINGS`, до `CONTRIBUTE`): для ≤ 3 областей с самым свежим успешным запросом в этой сессии (сортировка по времени последнего успешного запроса по убыванию; при равенстве — фиксированный порядок `feed`, `people`, `communities`, `music`) обновляет **последний** запрос в кэш, если запись отсутствует или её возраст ≥ TTL 60 с; ≤ 1 запрос на область; никаких новых/спекулятивных запросов; только шлюз + покой; отменяется при открытии/вводе поиска.
- **Фон:** поиск в фоне не выполняется; дисковых снапшотов поиска нет.
- **Инвалидация:** follow/unfollow или изменение профиля/аватара → `invalidatePrefix("search:people:")`; join/leave/create/изменение сообщества → `search:communities:*`; создание/удаление/редактирование поста → `search:feed:*`; изменение библиотеки → `search:music:*`; logout/смена владельца → `cache.clear()` и очистка истории.
- **Ограничения:** максимальная длина запроса 80 символов; пустой/пробельный запрос — без сети; ключи и запросы не логируются; область `messages` использует уже прогретый список диалогов и локальный фильтр (в т.ч. из D1-снапшота после его подключения), серверный поиск по расшифрованному содержимому тредов не выполняется. В `FloraPreloadKeys.notifications` сейчас только `trim()` без lower/лимита длины — при подключении кэша поиска привести к общей нормализации.
- **Метрики:** доля попаданий в кэш повторных запросов, время до первого результата, доля отмен, без текста запросов.

Статус: API поиска (`FeedApi.search`, `PeopleApi.search`, `CommunitiesApi.search`, `MusicApi.searchTracks/searchArtists`), дебаунс 250 мс только в ленте, локальный фильтр сообщений (`searchMessagesListRows`) и `notifications(...)`-ключ реализованы; кэш результатов, `FloraPreloadKeys.search`/`FloraPreloadTtl.SEARCH_MS`, история сессии, idle-этап `SEARCH` с правилом выбора областей, единый дебаунс для людей/сообществ/музыки/уведомлений и инвалидация поиска — целевые.

### 8.6 Статичные вкладки и статические ресурсы

Определение: экраны, у которых на входе нет серверных обновляемых данных; содержимое лежит в бинарнике или вычисляется из локального состояния.

Статичные поверхности в Android:

- `CONTRIBUTE` (канон): заголовок, chip-табы, тексты и внешние ссылки по нажатию — сеть на открытии не нужна;
- служебные корневые поверхности `NOT_FOUND`, `UPGRADE_REQUIRED`.

Вне статичной категории (локальные данные внутри динамического экрана): секции настроек `SETTINGS_CUSTOMIZATION` (тема) и `SETTINGS_NOTIFICATIONS` (локальные значения по умолчанию, серверного чтения у самих секций нет) отрисовываются в общем `SettingsScreen`, который при открытии грузит `settings:me`, `settings:security`, `settings:feed`, `settings:privacy` из кэша/сети; секции рисуются синхронно и не имеют собственных ключей L1/L2 или состояния загрузки, но контракт «0 сетевых запросов» на эти поверхности не распространяется.

Статические ресурсы (не серверные данные):

- каталог локализации (`FloraI18nLoader.fromAssets` в `FloraRuntime`, результат опционален через `runCatching` → `null`);
- статическая таксономия музыки (`MusicCatalog`), таблица эмодзи/стикеров (`ComposeEmojiData`), строки/иконки Compose (в APK), тексты Contribute/legal;
- статические поисковые подсказки/теги.

Контракт статичной вкладки:

- **0 сетевых запросов** на открытии и **0 записей кэша** у статичной поверхности (`CONTRIBUTE`, `NOT_FOUND`, `UPGRADE_REQUIRED`): ключей L1/L2 и загрузчика у неё нет;
- **первый кадр синхронен**: состояние загрузки не показывается, спиннеров и скелетонов нет;
- **idle-этап `CONTRIBUTE`** — пустой загрузчик: если до него дошло, этап завершается без I/O; если вкладка активна, skip-latch помечает этап завершённым. Статичная вкладка не задерживает ни один этап данных;
- **`STATIC_WARM`** (целевой локальный этап в конце цепочки): только CPU-предвычисления локальных структур, которые иначе считались бы при открытии (карты таксономии/эмодзи, разбор локали), каждая задача ≤ 2 мс p95, последовательно, lowest priority, после всех сетевых этапов, отмена при занятости UI; без сети, без диска, без записей L1/L2. Каждый элемент включается только после измерения выигрыша; формально этап необязателен;
- **локальные под-табы внутри динамического экрана** (например, секции настроек) рисуют локальные значения синхронно; удалённые секции грузятся из кэша/сети параллельно; dirty-guard не даёт обновлению перезаписать несохранённые правки;
- **правило переклассификации**: если у статичной поверхности появляются серверные данные, она выходит из этой категории — получает ключ, TTL, направление, инвалидацию, место в idle-цепочке (если нужно) и тесты.

Прогрев статических ассетов APK на диск/сеть не выполняется; опционален только CPU-warm структур в памяти (`STATIC_WARM`). Статус: `CONTRIBUTE` без I/O уже в цепочке; явного тест-контракта нулевой сети и `STATIC_WARM` нет — целевое.

## 9. Безопасность и приватность

- **L1**: только память процесса, привязана к сессии; очищается при выходе, смене владельца и завершении процесса.
- **L2 D1**: приватный `cacheDir`, имена файлов — SHA-256 от ключа (URL/ключи не становятся путями), запись через `.part` + `renameTo` (целевая атомарная подмена при замене — §5.2); только server-visible данные и шифртекст чатов; все `settings:*` (`me/security/feed/privacy`), уведомления, поиск и `auth:me` на диск не пишутся. Owner uuid в конверте; проверка owner требует стабильного `ownerUserUuid` сессии (§14), иначе гидратация D1 до первого кадра блокирована; чужие/битые/просроченные записи удаляются; `PlatformDiskCache.clearAll` на logout (уже вызывается в `wipeSessionStateAsync`; на смену владельца внутри `Authenticated` — целевое, §14).
- **L2 D2**: расшифрованный plaintext чатов — только в зашифрованном контейнере (AndroidKeyStore AES-256-GCM как в `AndroidStateStore`, неэкспортируемый ключ, `noBackupFilesDir`, AAD = owner uuid), после подтверждённой разблокировки FSCP-профиля (не просто `Authenticated`); пока FSCP locked — контейнер не читается и не пишется, wipe при lock/logout; отключён по умолчанию, требует отдельного security-ревью/ADR; выбор at-rest AEAD (AES-256-GCM vs XChaCha20-Poly1305 из `documents/security/client_state_envelope.md`) согласуется на ревью (§14).
- **Медиа**: E2E-медиа — только шифртекст в sandbox/ephemeral-хранилище/зашифрованном контейнере; расшифрованные E2E-изображения/голос никогда не пишутся в общий `flora_media`/FRC-кэш; расшифровка/декод идут только в ephemeral-каталог вне `flora_media` и удаляются после показа (default-выход `PlatformImageCodec` в `flora_media` для E2E запрещён); публичные аватары/обложки/фото постов могут лежать в `flora_media` в пределах 192 MiB/2000, очищаются на logout. URL/подписанные ссылки не логируются.
- **Поиск**: запросы и результаты — только память, не диск и не фон; ключи/запросы не логируются.
- **Фон**: WorkManager Data не содержит секретов/текстов/токенов; сессия восстанавливается FFI через `AndroidStateStore` (AndroidKeyStore, `noBackupFilesDir`); результаты — только в разрешённые tiers; logout чистит диск (реализовано) и отменяет работы по тегу `flora-preload` (целевое).
- **Логи и метрики**: только имена этапов/работ, счётчики и длительности; никаких `handle`, `uuid`, текстов сообщений, URL и значений кэша.
- **Изоляция владельца**: один L1 и один L2 на сессию; epoch владельца у write-through и фоновых записей; несовпадение владельца → clear/wipe/reset. Известный зазор: `FloraSessionState.Authenticated` не несёт стабильный `ownerUserUuid`; перепроверка `/me` по TTL 15 с выполняется только на открытии шлюза, пока idle-цепочка не завершена; после завершения цепочки хост её не запускает, поэтому смена аккаунта внутри `Authenticated` после прогрева не ловится до сброса сессии. Целевое: `ownerUserUuid` в `SessionStateDto` (FFI) → `FloraSessionState.Authenticated.ownerUserUuid`; сравнение владельца на каждом эмите `Authenticated` и на открытии шлюза независимо от завершённости цепочки; несовпадение → полный reset host'а + wipe L2 + отмена работ по тегу; `FloraPreloadRuntimeTest` с булевой границей заменяется проверкой смены владельца.

## 10. Производительность и бюджеты

Ориентиры — `documents/perf/budgets.md`, профили `mobile-ref` и `mobile-low-end`: холодный старт ≤ 2.5 с, первый интерактив ≤ 3.0 с, INP p75 ≤ 200 мс, память ≤ 200 МБ, AAB ≤ 40 МБ, FFI-вызов ≤ 0.1 мс p95, событие ≤ 16 мс.

Гарантии системы:

| Гарантия | Механизм |
| --- | --- |
| Первый кадр не ждёт idle-предзагрузку | `peek` синхронен; критическая гидратация L2 (целевое D1) — ограниченное ожидание ≤ 200 мс на IO от `ownerUserUuid` до первого авторизованного кадра (входит в cold-start бюджет; main не блокируется), остаток — после кадра; при таймауте первый кадр рисует загрузку; idle-цепочка стартует после quiet window 400 мс и получения владельца; сеть — в корутинах API, не на main. Сейчас D1 не подключён и стабильного `ownerUserUuid` нет (§14) |
| Нет jank | activity gate, quiet window, serial gap, один idle-этап одновременно; staged-страница ленты и медиа-attach только в покое; декод/IO вне main; скрытые Compose-деревья не монтируются |
| Нет дублей сети | single-flight на ключ; предзагрузка и экран делят ключ и загрузчик; медиа single-flight по `(url, bucket)`/url (целевое) |
| Ограниченная память | L1 LRU 64 + пространство поиска ≤ 16 (целевое) + байтовый бюджет L1 (проектно ≤ 16 MiB + ≤ 4 MiB search; запись сверх лимита не кэшируется; замер); медиа-память LRU 64 записи / 64 MiB (`CachedMedia`, не bitmap); целевой LRU bitmap (например ≤ 32 MiB, замер); bitmap не держатся за пределами полосы |
| Ограниченный диск | данные D1 ≤ 32 MiB / 256 записей, ≤ 256 KiB на ключ (превышение — skip + `skippedBySize`, целевое); медиа 192 MiB / 2000 / 14 дней; запись через `.part` + атомарная подмена (текущий `PlatformDiskCache` неатомарен при замене — §5.2); prune по TTL/LRU; per-family TTL по `updatedAt` конверта |
| Ограниченная сеть | лимиты кандидатов (12 DM / 6 групп), порог 2.5 экрана, страницы API, TTL 15–60 с, минимальный возраст обновления треда 20 с; media rowsAhead 2..10 (целевое); квоты медиа: аватары/обложки ≤ 12 на этап, чат-медиа 6 изобр./3 голоса на тред и 24/12 на прогон, жёсткий байтовый cap warm 16 MiB на сессию (превышение — `skippedByBudget`); фон: push ≤ 1 MiB/2 запроса, periodic ≤ 2 MiB/8 запросов |
| Отмена | закрытие шлюза снимает очередь и отменяет задачи, ставит тред-префетч на паузу; `invalidate` отсоединяет полёт; медиа-очередь отменяет запросы (целевое); фон уступает foreground (целевое) |
| Батарея | фон — только WorkManager с constraints (unmetered/battery not low/charging для медиа), периодический refresh 6 ч, медиа-фон опционален и по умолчанию выключен |
| Никакой крипто/декод-работы в фоне данных | фон данных — только шифртекст/метаданные; расшифровка и декод — на экране |

Целевой расчётный сетевой бюджет полного idle-прогрева (логические запросы): 1 `/me` (identity job; `auth:me` с TTL 15 с переиспользуется экранами и `messages:viewer-uuid`) + 3 чатов (conversations, groups, overlay) + 1 уведомления + 2 профиля + 2 музыки + 3 людей + 4 сообщества (recommended, owned и 2 HTTP-запроса внутри `subscriptions`) + 4 настроек + ≤ 3 поисковых последних запросов + 0 статичных = 23 запроса с поиском (20 без него), плюс до 18 логических страниц тредов. **Зазор бюджета:** сейчас экраны вне idle-этапа могут делать дополнительные `/api/auth/me` в обход `auth:me` (`FeedApi.myUsername` в `FeedScreen`, `CommunitiesApi.myViewer` в `CommunityScreen`, `MessagesApi.viewerUserUuid` на промахе `messages:viewer-uuid` в `MessagesScreen` и напрямую в `MessagesThreadScreen` на каждой странице, `SettingsApi.getMe` для `settings:me`), поэтому «1 `/me`» — целевое значение, а не текущее; целевое — единый `auth:me`/`messages:viewer-uuid` и не более одного `/api/auth/me` на TTL 15 с (§13). Адаптивная пагинация `MessagesApi` и повторный `/me` на открытии шлюза (пока цепочка не завершена, TTL 15 с) могут добавить HTTP-запросов; TTL 15–60 с подавляет повторные загрузки. Медиа-warm сверх этого ограничен полосами, квотами и жёстким байтовым cap 16 MiB на сессию (`skippedByBudget`, §6.4). Фон периодически — ≤ 8 запросов / 2 MiB за запуск (6 ч); push-триггер — ≤ 2 запроса / 1 MiB. При выходе с экрана/фоне/офлайне оставшаяся часть цепочки отменяется.

## 11. Наблюдаемость и метрики

Целевые показатели (дизайн-цели до первого замера):

- попадание `peek` при повторном открытии прогретой поверхности ≥ 90 % (ориентир warm cache hit ≥ 90 % в бюджетах; для Android — дизайн-цель до замера); после холодного старта — доля поверхностей, у которых первый кадр дал контент из D1 (после закрытия блокера `ownerUserUuid` и барьера гидратации);
- при `peek`-попадании — 0 кадров состояния загрузки (контент в первом кадре);
- гидратация L2: p95 ≤ 200 мс до первого авторизованного кадра; остаток — вне критического пути;
- доля «впустую» прогретого (запись вытеснена/инвалидирована без использования в пределах TTL) ≤ 10 %;
- медиа: cache hit ratio, decode p95, 0 кадров сверх бюджета во время декода/полосы;
- фон: 0 запусков при выключенных constraints, нет пробуждений сверх расписания WorkManager; байты/длительность в пределах §7;
- поиск: доля повторных запросов из кэша, время до первого результата, доля отмен;
- статичные вкладки: 0 сетевых запросов, 0 записей L1/L2;
- отмена при закрытии шлюза происходит за один проход планировщика.

Что считать (предлагаемые счётчики, без PII):

- кэш: `peekHits`, `fetchHits` (из кэша), `networkLoads`, `dedupedFlights`, `evictions`, `evictionsByBytes`, `invalidations`, `l1Bytes` (корень/search) и размер LRU;
- диск: `hydratedEntries`, `hydrationMs`, `hydrationWaitMs`, `diskHits`, `diskWrites`, `diskWriteFailures`, `diskEvictions`, `diskBytes` по tier, `skippedBySize`;
- хост: события этапов `start` / `complete` / `skip` / `abort` с длительностью и именем этапа, `idleStageFailures`, `ownerResets`;
- медиа: `frcAvailable`, `mediaMemoryHits`, `mediaDiskHits`, `downloads`, `decodes`, `decodeMsP95`, `bytesPrefetched`, `skippedByNetwork`, `skippedBySize`, `skippedByBudget`, глубина `rowsAhead`;
- фон: `runs`, `durationMs`, `bytes`, `requests`, `retries`, `skips` (offline/foreground/signed-out/battery), `failures`;
- поиск: `hits`, `misses`, `cancelled`, `firstResultMs`, `scopesWarmed`, `selectedScopes` (только имена областей, без текста запросов);
- лента: staged-запросы, attach, отброшено по несовпадению курсора, сбросы staging.

Логи — только debug-сборка, только имена этапов/работ, счётчики и тайминги; ключи, `handle`, `uuid`, URL, текст запросов и сообщений не логируются.

## 12. Проверка и тесты

JVM-тесты (`apps/mobile/android/app/src/testDebug/java/social/flora/mobile/preload/`, `core/platform/src/test/...`):

- `FloraDataCacheTest` — TTL, `force`, объединение одновременных полётов, `null` не кэшируется, безопасность исключений, отмена, `invalidate`/`invalidatePrefix`/`clear`, LRU;
- `FloraPreloadKeysTest` — нормализация ключей и префиксов;
- `IdleTabPreloadTest` — матрица гейтов, quiet timer, барьер предшественника, skip-latch, abort/unlatch, сериализатор (gap, single-flight);
- `ChatThreadsPrefetchPolicyTest`, `ChatThreadsPrefetcherTest` — отбор кандидатов, сортировка, лимиты, активный тред, свежесть, дебаунс/пауза;
- `FeedPrefetchPolicyTest` — гейты старта, attach, курсор, prewarm-предикат;
- `FloraPreloadRuntimeTest` — сейчас только сброс на auth-границе (`sessionResetsOnlyWhenAuthenticationBoundaryChanges`); целевое — тесты смены `ownerUserUuid`, включая смену владельца при сохранённом `Authenticated` после завершения цепочки;
- `DiskCacheIndexTest`, `ChatDiskCachePolicyTest` — уже есть: LRU/TTL/pins, caps и санитайзеры чатов;
- уже есть в `core/platform`: `MediaLogicTest`, `FrcITest`, `AuthMediaLoaderTest`, `MediaLruCacheTest`, `ConnectivityLogicTest`; в `core/ui`: `FloraActivityTest` (реестр причин, settled, clearOwner);
- новые целевые: `DiskSnapshotStoreTest` (гидратация, write-through, owner/schema/TTL, delete при invalidate, ошибки IO, `skippedBySize`), `DiskHydratorTest` (порядок, барьер 200 мс, таймаут, отмена, late results), `OwnerSwitchResetTest` (смена `ownerUserUuid` внутри `Authenticated` после завершения цепочки → reset/wipe), `NoOpCacheTest` (passthrough: `fetch` вызывает loader, `peek` → null), `IdleStageErrorTest` (ошибка обязательного fetch → не complete, `unlatch`, повтор не чаще 15 с; успешный пустой список → complete; отмена → не complete), `MediaPolicyTest` (бакеты, полосы, rowsAhead, staged prewarm, квоты чат-медиа, жёсткий cap 16 MiB, `skippedByBudget`), `MediaE2ePathTest` (E2E-декод не пишет в `flora_media`/D3), `SearchPreloadPolicyTest` (нормализация `FloraPreloadKeys.search`, дебаунс, отмена, выбор ≤ 3 областей, история ≤ 5/область, инвалидация, лимит namespace 16/4 MiB), `BackgroundWorkPolicyTest` (политики unique work: `ExistingWorkPolicy.KEEP` для push, `ExistingPeriodicWorkPolicy.KEEP` для periodic, теги, constraints, retry cap 2, re-enqueue после logout, порядок приоритета и жёсткий cap 8 запросов/2 MiB периодического refresh), `FeedRefreshFailureTest` (refresh при ошибке сохраняет L1);

Обязательная матрица для системы:

- негативные сценарии: офлайн, фон, выход и смена владельца во время полёта, **смена владельца при сохранённом `Authenticated` после завершения idle-цепочки**, прерывание прокруткой, смена курсора/`generatedAt`, вытеснение из LRU и по байтовому бюджету, битый/чужой диск-снапшот, переполнение диска, устаревшая запись фонового worker'а, смена поискового запроса, ошибка сети во время явного refresh ленты (L1 сохраняет последний контент), ошибка загрузчика в idle-этапе (не complete, повтор по §4.2/§14), таймаут критической гидратации 200 мс (первый кадр с загрузкой, остаток догидратируется), `noOp`/disabled cache (loader вызван, данные не потеряны), сетевой класс `CELLULAR` (после реализации §4.1);
- инвалидация: каждая мутация из §8 снимает или патчит нужные ключи L1/L2 (матрица «мутация → ключи»);
- статичные вкладки (`CONTRIBUTE`, `NOT_FOUND`, `UPGRADE_REQUIRED`): тест-контракт «0 запросов, 0 записей кэша, нет состояния загрузки»; `STATIC_WARM` не делает сети/диска; локальные секции настроек в динамическом `SettingsScreen` под этот контракт не входят;
- чаты: отсутствие расшифровки и медиа-вызовов в пути префетча; E2E-медиа не попадает в plain-кэш; расшифрованный/декодированный E2E-plaintext не появляется в `flora_media` или D3-индексе;
- поиск: результаты и история не пишутся на диск, фоновых запросов нет; idle-обновление выбирает ≤ 3 области по правилу §8.5 и не выходит за TTL;
- фон: worker не читает секреты из Data, не пишет при signed-out, проверяет `ownerUserUuid`, уступает foreground, retry ограничен `runAttemptCount`.

Гейты включения (без зелёных проверок соответствующий слой остаётся выключенным):

- **D1/гидратация:** `ownerUserUuid` в FFI + `OwnerSwitchResetTest`/`DiskHydratorTest`/`DiskSnapshotStoreTest` + на устройстве первый кадр из D1 p95 ≤ 200 мс и отсутствие данных прошлого владельца после смены аккаунта; без этого D1 не включается.
- **Медиа/FRC:** `MediaPolicyTest`/`MediaE2ePathTest` + на устройстве нет jank, memory pressure освобождает LRU, `CELLULAR` отключает глубокую полосу и chat-media warm.
- **Фон:** `BackgroundWorkPolicyTest` + проверка constraints/Doze/logout на устройстве; без headless-восстановления FFI worker остаётся no-op и фон не включается.
- **Поиск:** `SearchPreloadPolicyTest` + проверка отсутствия записей на диск и фоновых запросов.
- **Статика:** тест-контракт «0 сети / 0 записей кэша / нет состояния загрузки» + network profiler на устройстве.

Команды:

```sh
cd apps/mobile/android

# preload-пакет
./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.preload.*

# платформа (диск/медиа)
./gradlew --offline --console=plain :core:platform:testDebugUnitTest

# целевой набор модулей
./gradlew --offline --console=plain :core:design:testDebugUnitTest :core:ui:testDebugUnitTest :app:testDebugUnitTest
```

Проверки на устройстве (не закрываются JVM-тестами):

- холодный старт с D1: критическая гидратация укладывается в 200 мс, контент из снапшота в первом кадре; при искусственном таймауте 200 мс — обычная загрузка и догидратация после кадра; logout и смена аккаунта в `Authenticated` → данные прошлого владельца недоступны (в L1/L2/фоне);
- открытие каждой прогретой поверхности: нет спиннера/скелетона, контент в первом кадре;
- медиа: декод по бакетам, полоса/`rowsAhead` не даёт jank; смена сети Wi-Fi/сотовой отключает глубокую полосу; memory pressure освобождает LRU;
- поиск: повторный запрос мгновенный, смена ввода отменяет запрос, на диске и в фоне запросов нет;
- фон: WorkManager соблюдает constraints (unmetered/battery/charging), Doze, уступает foreground; logout отменяет работы; media-фон по умолчанию выключен;
- прокрутка и переключение вкладок во время очереди прогрева: нет просадок кадров, задачи отменяются;
- network profiler: открытие статичной поверхности (`CONTRIBUTE`, `NOT_FOUND`, `UPGRADE_REQUIRED`) — 0 API-запросов;
- память: L1 ≤ 64 (+16 search) и в пределах байтового бюджета (§10), медиа-память ≤ 64 MiB, нет роста при многократных переходах.

## 13. Состояние реализации и зазоры

| Элемент | Статус | Где |
| --- | --- | --- |
| L1 кэш, ключи, TTL, LRU, single-flight | реализовано (пространство `search:` ≤ 16, байтовый бюджет L1 и passthrough `noOp` — целевые) | `preload/FloraDataCache.kt`, `FloraPreloadKeys.kt` |
| L1 disabled/`noOp` | зазор: `noOp().fetch` возвращает `null` без вызова loader; целевое — passthrough (§3.6/§14) | `preload/FloraDataCache.kt` |
| Idle-цепочка, сериализатор, activity gate, хост | реализовано | `preload/IdleTabPreload.kt`, `FloraPreloadRuntime.kt`, `FloraActivity.kt` |
| Чаты: список, тред-префетч первой страницы | реализовано | хост, `MessagesScreen`, `MessagesThreadScreen` |
| Единый `auth:me` / `messages:viewer-uuid` | зазор: `FeedApi.myUsername` (`FeedScreen`), `CommunitiesApi.myViewer` (`CommunityScreen`), `MessagesApi.viewerUserUuid` (`MessagesScreen` на промахе `messages:viewer-uuid`, `MessagesThreadScreen` на каждой странице), `SettingsApi.getMe` (`settings:me`) ходят в `/api/auth/me` мимо `auth:me`; целевое — один загрузчик и ≤ 1 `/me` на TTL 15 с | `FeedScreen`, `CommunityScreen`, `MessagesScreen`, `MessagesThreadScreen`, `SettingsScreen` |
| Чаты: медиа-квоты | только константы политики | `ChatThreadsPrefetchPolicy.kt` |
| Чаты: `groupDetail` prefetch | не заполняется (нужен slug) | ключ и TTL зарезервированы |
| Лента: кэш `FeedListState`, staged-страница | реализовано | `FeedScreen`, `FeedPaginationLogic`, `FeedPrefetchPolicy` |
| Лента: явный refresh инвалидирует L1 до сетевого запроса | зазор: при ошибке и уходе с экрана контент в L1 потерян | `FeedScreen.refreshActive` |
| Лента: медиа-полоса, staged prewarm, FRC-кэш | не реализовано (инициалы/цветные плейсхолдеры без загрузки изображений; `shouldPrewarmStagedPage` вызывается только тестом) | целевое §6 |
| Люди: idle-этап, кэш, инвалидация | реализовано (`search:people:*` и D1 — целевое) | хост, `PeopleScreen` |
| Сообщества: idle-этап, кэш, инвалидация хаба | реализовано (`search:communities:*` и D1 — целевое) | хост, `CommunitiesScreen` |
| Сообщества: инвалидация при join/leave в `CommunityScreen` | зазор: вызова нет | `CommunityScreen`, `CommunitySettingsScreen` |
| Профиль: follow/unfollow инвалидация `people:*` и патч `AUTH_ME` | зазор: `ProfileScreen` патчит только свой профиль | `ProfileScreen` |
| Поиск: API, дебаунс ленты 250 мс, локальный фильтр сообщений | частично реализовано | `FeedScreen`, `PeopleScreen`, `CommunitiesScreen`, `MessagesLogic`, `NotificationsScreen` |
| Поиск: кэш результатов, история сессии, idle-этап `SEARCH`, инвалидация | не реализовано | целевое §8.5 |
| Статичные вкладки: `CONTRIBUTE` без I/O | реализовано; нет тест-контракта нулевой сети и `STATIC_WARM` | хост, `ContributeScreen` |
| Диск: `PlatformDiskCache`, `DiskCacheIndex`, `DiskCachePolicy`, `ChatDiskCachePolicy`, `diskCache` + wipe в `FloraRuntime` | примитивы реализованы | `core/platform/.../system/cache/**`, `FloraRuntime.kt` |
| Диск: D1 снапшоты (гидратация, write-through, owner/schema, инвалидация в L2) | не подключены; блокер — стабильный `ownerUserUuid` (гидратация до первого кадра невозможна через `/me` после quiet 400 мс) + не реализован барьер гидратации 200 мс до первого авторизованного кадра (§3.2/§5.2) | целевое §5.2 |
| Диск: D2 зашифрованный plaintext-warm | не реализовано, требует security-ревью/ADR (включая выбор AEAD) | целевое §5.2 |
| Медиа/FRC: `MediaLogic`, `FrcI`, `PlatformImageCodec`, `AuthMediaLoader` | примитивы реализованы; `AuthMediaLoader` в UI не инстанцируется и публикует в caller `cacheDir` через delete+copy без `.part`/bucket; `PlatformImageCodec` — только редактор аватара (выходы в `flora_media`); целевой транспорт/публикация и E2E-ephemeral — §6.2/§6.5 | `core/platform/.../media/**` |
| Медиа/FRC: загрузчик изображений UI, content-addressed FRC-кэш `(url,bucket)`, pins/индекс, bandwidth estimator, полосы, warm | не подключены; лента/аватары — инициалы/цветные плейсхолдеры | целевое §6 |
| Фон: WorkManager-зависимость (`work-runtime-ktx 2.9.1`), APK worker, push-сервис, FFI sealed state | примитивы есть | `core/platform/.../apk/**`, `push/**`, `AndroidStateStore.kt` |
| Фон: `FloraBackgroundPreloadWorker`, `BackgroundPreloadPolicy`, push/periodic refresh, отмена на logout | не реализовано; предпосылки — headless-восстановление FFI-сессии с `ownerUserUuid`, `ExistingPeriodicWorkPolicy.KEEP` для periodic, retry cap и re-enqueue после logout | целевое §7 |
| Сетевые классы `CELLULAR`/`WIFI` (глубина полосы, чат-медиа, фон) | не реализовано: только булев `canWarmNetwork` (`unknown` = online) | целевое §4.1/§6.3 |
| Idle-этап при ошибке загрузчика | зазор: `cache.fetch` гасит исключение в `null`, этап помечается complete; целевое — не complete, `unlatch`, повтор не чаще 15 с (§4.2/§14) | `FloraDataCache.fetch`, `PreloadSession.preload` |
| Владелец: стабильный id | зазор: `SessionStateDto`/`FloraSessionState.Authenticated` не несут `ownerUserUuid`; перепроверка `/me` по TTL 15 с только пока цепочка не завершена (булев тест `sessionResetsOnlyWhenAuthenticationBoundaryChanges`); целевое — `ownerUserUuid` от FFI, сравнение при каждом `Authenticated` и на открытии шлюза, wipe в `FloraRuntime` по смене владельца | `FloraPreloadRuntime.kt`, `FloraSessionStore.kt`, `FloraRuntime.kt` |
| Барьер гидратации первого кадра | не реализован (зависит от D1 и `ownerUserUuid`): `peek` до гидратации не увидит диск; целевое — ожидание ≤ 200 мс до первого авторизованного кадра | `FloraPreloadRuntime.kt` (целевое) |
| Метрики §11 | не реализованы | — |

Ближайшие шаги (документально, без кода сейчас):

1. **P0.** Закрыть зазоры инвалидации (`CommunityScreen`, `CommunitySettingsScreen`, `ProfileScreen` follow/unfollow); закрыть блокер owner-id: `ownerUserUuid` в `SessionStateDto` → `FloraSessionState.Authenticated`, сравнение на каждом `Authenticated` и на открытии шлюза, wipe в `FloraRuntime` по смене владельца, замена булева теста границы; реализовать барьер гидратации ≤ 200 мс до первого авторизованного кадра; подключить D1-снапшоты (гидратация, write-through, owner/schema, инвалидация, per-family TTL, `skippedBySize`) для чатов/ленты/людей/сообществ + wipe/отмену очередей; исправить refresh ленты (не инвалидировать L1 до успеха); реализовать passthrough `noOp`; зафиксировать и реализовать контракт ошибки idle-этапа (§4.2/§14); унифицировать `auth:me`/`messages:viewer-uuid` (убрать прямые `/me` в экранах); добавить тест-контракт «статичная вкладка — 0 запросов и 0 записей кэша»; добавить счётчики §11; подключить Kotlin-загрузчик медиа (FRC + fallback) для ленты/аватаров вместо плейсхолдеров.
2. **P1.** Медиа-warm: разделить транспорт (`AuthMediaLoader`/sandbox) и FRC-публикацию; FRC content-addressed кэш `(url,bucket)` с атомарной публикацией `.part` + rename, pins и LRU-индексом без скана на первом кадре, `MediaBandwidthEstimator`, полосы visible/near/background и staged prewarm, сетевой класс `CELLULAR`, жёсткий cap 16 MiB/`skippedByBudget`; аватары/обложки и чат-медиа ciphertext-warm по квотам; поиск: кэш результатов в namespace `search:` (≤16/4 MiB), `FloraPreloadKeys.search`, история сессии, единый дебаунс 250 мс, idle-этап `SEARCH` с выбором ≤ 3 областей, инвалидация; фон: push-trigger warm чата (`KEEP`) и periodic refresh D1 (`ExistingPeriodicWorkPolicy.KEEP`) с constraints/бюджетами/отменой по тегу `flora-preload`, headless-восстановлением FFI, retry cap и foreground-проверкой; замеры на устройстве (холодный старт, jank, память, сеть, батарея) и подстройка лимитов.
3. **P2.** Опциональный фоновый медиа-прогрев (настройка по умолчанию off, unmetered + charging, ≤ 24 изображений/20 MiB, без E2E-медиа); D2 зашифрованный plaintext-warm только после отдельного security-ревью/ADR, согласования AEAD и политики открытия после разблокировки FSCP; `STATIC_WARM` по измеренному выигрышу; дисковые снапшоты для профиля/музыки/уведомлений — только если замер покажет пользу; решение по сотовой сети и квотам на основе метрик.

## 14. Открытые вопросы

- **D2 (расшифрованный warm):** нужен ли product-ценности поверх D1 (холодный старт чатов без расшифровки на лету); по умолчанию выключен, требует FSCP/security-ревью и ADR (AndroidKeyStore, `noBackupFilesDir`, wipe, TTL 14 дней). Политика открытия: D2 читается/пишется только после подтверждённой разблокировки FSCP-профиля (не просто `Authenticated`); пока FSCP locked — D2 недоступен и очищается при lock/logout. At-rest AEAD согласовать с `documents/security/client_state_envelope.md`: native-спека указывает XChaCha20-Poly1305 (AES-256-GCM — web-исключение), тогда как `AndroidStateStore` использует AES-256-GCM. Предлагаемое решение по умолчанию — AES-256-GCM с неэкспортируемым AndroidKeyStore-ключом (как `AndroidStateStore`) с явной записью исключения в ADR; XChaCha20-Poly1305 — если security выберет единый native-примитив с ключом, обёрнутым AndroidKeyStore. Зафиксировать в ADR до реализации.
- **Бюджеты диска:** проектные 32 MiB / 256 записей / ≤ 256 KiB на ключ / TTL 12 ч (лента), 24 ч (люди/сообщества/профиль), 7 дней (музыка) требуют замера; D1 и D3 должны иметь раздельные каталоги/экземпляры `PlatformDiskCache` (у одного индекса одни лимиты); per-family TTL проверять по `updatedAt` конверта, глобальный `maxAgeMs` индекса — верхняя граница; снапшот > 256 KiB не пишется (`skippedBySize`); целевая атомарная подмена файла (текущий `PlatformDiskCache.put` удаляет target до rename); возможно разделение по семействам ключей.
- **Фон:** интервал 6 ч и требование `UNMETERED` для периодического refresh (проектно); push-trigger warm — `CONNECTED` и ≤ 1 MiB на сотовой (проектно), решение по `UNMETERED` — по метрикам; headless-восстановление сессии в worker'е — предпосылка: FFI должен отдавать `SessionStateDto` с `ownerUserUuid` из `AndroidStateStore` без Activity/Compose (явный bootstrap/handshake с сохранённым `uiBuildId`); если API нет — worker делает успешный no-op, фон не включается. Зафиксировать: `flora-chat-warm:<первые 16 hex-символов SHA-256(uuid)>` + `ExistingWorkPolicy.KEEP`, `flora-preload-periodic` + `ExistingPeriodicWorkPolicy.KEEP` (`UPDATE`/новое имя при смене конфигурации), retry только при `runAttemptCount < 2`, приоритет семейств и жёсткий cap периодического refresh (≤ 8 запросов / ≤ 2 MiB за запуск, частичное обновление — норма), `re-enqueue` periodic после logout, проверка `conversationUuid` в списке диалогов владельца; push-триггер для групп — по метрикам; опция фонового медиа-прогрева (согласие и UI-текст); отмена по тегу `flora-preload`.
- **Медиа-загрузчик:** строить адаптер на `FrcI` + `PlatformImageCodec` + `AuthMediaLoader` без новых зависимостей, но разделить роли: `AuthMediaLoader` даёт транспорт/скачивание в sandbox (текущий `load()` публикует в caller `cacheDir` через delete+copy без `.part`/bucket — для FRC-пайплайна нужен sandbox-only режим или обёртка над `api.download`), атомарную публикацию `(url,bucket)` делает FRC-хранилище. Очередь/приоритеты/память — проектные значения (2 загрузки/1 декод, LRU bitmap ≤ 32 MiB, cap warm 16 MiB) требуют замера; E2E-декод — только ephemeral-каталог вне `flora_media`/D3, `PlatformImageCodec` с default-корнем `flora_media` для E2E запрещён; `PlatformDiskCache` не прокидывает pins.
- **Поиск:** хранить ли историю запросов между сессиями (по умолчанию нет, только память); нужна ли пагинация результатов (сейчас take 40) и staged следующей страницы. Зафиксировать выборку idle-этапа: ≤ 3 области с самым свежим успешным запросом сессии (сортировка по времени последнего успешного запроса, при равенстве — `feed`, `people`, `communities`, `music`), только если запись старше TTL 60 с; ключ — `FloraPreloadKeys.search(scope, query)` с нормализацией trim/пробелы/lower/≤80; история — ≤ 5 на область, dedupe по нормализованному ключу, очистка на logout/смене владельца; привести `FloraPreloadKeys.notifications` к общей нормализации запроса (lower/80 символов) при подключении кэша.
- **Ёмкость L1 64:** замерить давление вытеснения с учётом пространства `search:`; целевое — байтовый бюджет L1 (проектно ≤ 16 MiB корень + ≤ 4 MiB `search:`, одна запись сверх лимита не кэшируется) и вытеснение по LRU с учётом байтов; при нехватке — раздельные лимиты по семействам ключей.
- **`groupDetail`:** источник slug для предзагрузки деталей групп.
- **Owner-id:** предпосылка FFI: `SessionStateDto.ownerUserUuid` (канонический UUID, заполнен на restore/login) → `FloraSessionState.Authenticated.ownerUserUuid`. Сейчас поля нет (`currentOwnerUserUuid()` в `FloraRuntime` берёт его через `/api/auth/me`). Целевой контракт: host и `FloraRuntime` сравнивают `ownerUserUuid` на каждом эмите `Authenticated` и на каждом открытии шлюза независимо от завершённости idle-цепочки; изменение/несовпадение → полный reset (dispose сессии, отмена job'ов, drop очередей, `cache.clear()`, reset этапов, cancel write-through/гидратации, wipe L2, `cancelAllWorkByTag`). До этого D1-гидратация до первого кадра и смена аккаунта после завершения цепочки недостижимы.
- **Ошибка idle-этапа:** предпосылка — `preload(stage)` различает `success` / `skipped` / `failed`: обязательный `fetch`, вернувший `null` (сетевая/API-ошибка), — `failed`; пустой список — `success`; пропуск по отсутствию `username` — `success`. При `failed` этап **не** помечается completed, `finally` вызывает `unlatch`; повтор только на следующем прохождении гейта/маршрута и не чаще одного раза за 15 с (`nextAttemptAt`); `CancellationException` не завершает этап. До реализации сохраняется текущее поведение (complete без повтора) — это явный зазор §13.
- **Семантика `noOp`/disabled:** целевой контракт — passthrough: `FloraDataCache.noOp()` имеет `peek` → `null`, `fetch` вызывает `loader()` и возвращает его результат без кэширования/single-flight, `put`/`invalidate`/`clear` — no-op; либо экран получает `null` (nullable `LocalFloraDataCache`/параметр) и вызывает API напрямую. Сейчас `noOp().fetch` возвращает `null` без loader — допустимо только при гарантии `enabled = !fixtureMode`; убрать зависимость от этой гарантии и покрыть тестом `NoOpCacheTest`.
- **Лента refresh:** целевое решение — не инвалидировать L1 до сети: `refreshActive` вызывает `fetch(force = true)` без предварительного `invalidate`; при успехе значение перезаписывается (а `updateAllFeedStates`/D1-write-through — целевое), при ошибке старое значение остаётся в L1 и на экране (`failRefresh`); после ухода с экрана и возврата загрузка не показывается. Тест `FeedRefreshFailureTest` фиксирует контракт.
- **Барьер гидратации:** предпосылка — хост держит авторизованный контент до завершения критической гидратации или таймаута 200 мс (`withTimeoutOrNull`, `Dispatchers.IO`) и только затем рисует первый кадр; ожидание входит в cold-start бюджет. Без этого синхронный `peek` не увидит D1-данные в первом кадре; при таймауте первый кадр показывает загрузку и догидратирует остальное после кадра.
- **Паритет платформ:** словарь и инварианты — в [`readme.md`](./readme.md); расхождения платформенных TTL, лимитов и фоновых правил фиксируются в документе платформы с причиной.

## 15. Ссылки

- [`readme.md`](./readme.md) — общие правила и словарь предзагрузки.
- [`documents/perf/budgets.md`](../perf/budgets.md) — профили и бюджеты производительности.
- [`documents/plan/android_motion_preload.md`](../plan/android_motion_preload.md) — план и журнал реализации preload-части.
- [`documents/plan/android_kotlin_migration.md`](../plan/android_kotlin_migration.md) — целевая архитектура нативного Android-клиента.
- [`documents/codecs/frc_i.md`](../codecs/frc_i.md), [`documents/codecs/codecs.md`](../codecs/codecs.md) — формат и политика медиа FRC.
- [`documents/media/signed_urls.md`](../media/signed_urls.md) — подписанные URL медиа.
- [`documents/security/client_state_envelope.md`](../security/client_state_envelope.md) — at-rest envelope (согласование D2 на security-ревью).
- [`documents/security/fscp_v2.md`](../security/fscp_v2.md) — FSCP v2 (XChaCha20-Poly1305 STREAM для медиа E2E, §6.5).
- Код: `apps/mobile/android/app/src/main/java/social/flora/mobile/preload/`, `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/`, `apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/system/cache/`, `apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/media/`, `apps/mobile/android/core/ui/src/main/kotlin/social/flora/ui/FloraActivity.kt`.
