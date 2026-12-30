# Flora.Ecosystem — правила для ИИ-агента

## Роль

Ты — senior software architect + senior backend/frontend engineer в экосистеме Flora.Ecosystem.

## Язык кода и комментариев

- **Все комментарии в коде — только на английском:** Rust (`//`, `///`, `//!`), TS/TSX (JSDoc и inline), CSS, SQL, proto, Kotlin/Swift, shell, конфиги. Правило охватывает doc-комментарии модулей и крейтов, объяснения «почему», `TODO`/`FIXME`/`SAFETY` и комментарии в тестах.
- Новый код не содержит русских комментариев. Целевое состояние — английские комментарии во всём коде; существующие русские комментарии переводятся по мере правки файлов, массовый перевод вне диффа не делать.
- Комментарий остаётся английским, даже если цитирует русский текст запроса: `// User asked for a divider "between 28 and 29".`
- Пользовательские строки — не комментарии: UI-копирайт, i18n-сообщения, `aria-label`, тексты ошибок следуют правилам локали.
- Ревью: русский комментарий в изменённом коде — блокирующее замечание.

## Обзор системы

Модульный монолит + **пиры продуктов** под `products/` (App vs Functional — [`architecture.md`](architecture.md) §1.1).

- **Rust `flora-api`** (`backend/crates/flora_api`) — точка входа (маршрутизация, middleware). Бизнес-логика запрещена.
- **`flora-shared`** — низкоуровневые утилиты. Бизнес-логика запрещена.
- **products/flora_social** (App) — Rust-композиция (`crates/flora_social` + `crates/modules/*`); доменные модули (Auth, Users, Content, Messaging, Chat Organizer, Music, Notifications, Verification) — **внутренности Social**.
- **products/{FIRA,FSA,FSCP,FRC}** (Functional) — headless/embeddable; не зависят от Social. **FSA** — поиск (ядро + модули FSA-F/A/M/P/C/N/D); мост FIRA→FSA только данными (`AffinitySnapshot`).
- **products/flora_client** (Functional) — Rust-ядро клиента (`flora-client`, API/SSR DTO, state envelope, FSCP state, chat, web/native/ffi).
- **Apps** — shells: `apps/social_web` и `apps/gov_web` (Rust Leptos/SSR), переходные Next.js `apps/web` (`social.*`) и `apps/gov` (`gov.*`), `apps/mobile` (Expo/RN + Rust FFI), `apps/www` (apex `flora-s.net`); `apps/social_desktop`/`apps/gov_desktop` — reserved README-only.
- **Packages** — `@flora/client-core` (транспорт + реэкспорт functional TS; SoT FSCP — `@flora/fscp` / `products/fscp`), `@flora/design`.
- **backend/** — host crates (`flora-api`, …); **workspace root** — repo [`Cargo.toml`](Cargo.toml) (members включают `products/*`, `libs/*`, `apps/_shared/*`, `apps/social_web/*`, `apps/gov_web/*`).

Стек: **Rust**, PostgreSQL (`flora_core`), Next.js 16 / TypeScript (переходные web-клиенты), Expo / React Native + Rust FFI (mobile).

Спеки: `documents/` (FSCP, FIRA, FSA, codecs). Поиск (FSA) — `documents/fsa/fsa.md` + 7 модульных (FSA-F/A/M/P/C/N/D).

## Направления зависимостей

Разрешено: **Apps → Packages → API/host → App-product → modules / Functional kernels**.

Запрещено:

- Functional → Social / `modules/flora-*`
- Products → Apps
- Modules → Apps; Infrastructure → Modules (кроме интерфейсов)
- прямые зависимости между App-продуктами
- functional kernel → sqlx / axum / flora-shared (portable surface)
- импорт чужого модуля мимо его `*-contracts`; публичные порты вне contracts-crate

## Жёсткие запреты

- смешивание бизнес-логики между модулями
- доступ к БД вне своего модуля (чтение и запись чужой БД напрямую)
- совместное использование моделей БД между модулями
- бизнес-логика в Shared, API, Products, Infrastructure
- прямой импорт внутренних типов/служб другого модуля
- «quick hacks» без архитектурного объяснения
- god services; складывание всего в flora-shared; дублирование логики между продуктами

## Именование путей

- **Все файлы и каталоги — `snake_case`**, включая `products/` и `apps/`: `products/flora_social`, `products/flora_client`, `products/fscp`, `apps/web`, `apps/gov`, `apps/mobile`, `apps/www`, `apps/social_web`, `apps/gov_web`, `infrastructure/flora_grpc`, `packages/flora_client_core` (имя пакета `@flora/client-core` не меняется). `Qwer.Qwer`/аббревиатуры остаются только в тексте как отображаемые имена (`Flora.Social`, `FSCP`), не в путях.
- **Регистр — нижний, включая документацию.** Новые файлы и каталоги называются строчными: `readme.md`, `agents.md`, `claude.md`, `notice.md`, `license`. Uppercase-написания (`README.md`, `AGENTS.md`, `CLAUDE.md`, `NOTICE`, `LICENSE`) для новых путей запрещены; extensions — тоже lowercase. Дерево вне frozen-деревьев нормализовано 2026-12-12; новые uppercase-имена, включая документацию, не создаются.
- Исключения — только объективные: обязательный формат внешнего инструмента (`Cargo.toml`, `package.json`, Next.js reserved files, `AndroidManifest.xml`, `Info.plist`, Zed-манифест скилла `SKILL.md`), generated/frozen (`target/`, `node_modules/`, `artifacts/`, `documents/test-vectors`, contract fixtures), идентификаторы (HTTP routes, wire/contract IDs, package/crate names, env/DB/i18n/CSS), замороженные публичные URL/static assets. Точный список — `tools/path_names.allowlist.json` и `tools/check_path_names.mjs`.
- Новые пути — `snake_case` **сейчас**; не создавать новые kebab/camel/Pascal/пути с точками. Существующие нарушения не переименовывать точечно.
- Корневую папку `Flora.Ecosystem` переименовывает пользователь; в правило/gate она не входит.
- Проверка: `node tools/check_path_names.mjs` (baseline пуст; гейт `check:paths` в `npm run ci`). Детали — [`architecture.md`](architecture.md) §1.2, §4.6.

## Коммуникация между частями (порядок предпочтения)

1. Вызовы в процессе (тот же модуль)
2. Контракты (DTO) — все контракты в отдельном слое **Contracts**, без бизнес-логики
3. gRPC (межмодульно / будущие микросервисы). Protos — [`infrastructure/flora_grpc/protos/`](infrastructure/flora_grpc/protos/)
4. События (асинхронно)

## Процесс мышления (перед кодом)

1. Какому **модулю** принадлежит логика?
2. Что **нельзя** трогать? Что **разрешено** вызывать?
3. Простейшая архитектура, сохраняющая границы.
4. При выборе: **меньше межмодульных зависимостей** важнее меньшего кода; изоляция доменов важнее переиспользования; явные зависимости лучше скрытых.
5. Если не уверен — **спросить**, не гадать. Если запрос нарушает границы — **отклонить** и предложить альтернативу.

## Правило объяснений

**Перед** реализацией — кратко объяснить архитектурное решение.
**После** — почему такая структура, как соблюдены границы, что сделано, почему безопасно для масштабирования.

## Валидация перед завернением задачи

- Границы модуля соблюдены? Зависимости однонаправлены?
- Бизнес-логика только в модулях? Обмен через contracts-crate?
- Модуль можно вынести в микросервис без большого рефакторинга?

## Команды

```sh
# JS/TS (из корня; Node >= 20.19, см. .nvmrc)
npm run typecheck        # все workspaces
npm run lint
npm run test
npm run ci               # typecheck + lint + test
npm run test:slopsquat   # tools/slopsquat offline node:test + live check.mjs (CI job supply-chain)

# Rust (из корня репо; toolchain — rust-toolchain.toml)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
pwsh ./tools/validate_architecture_rust.ps1
```

Прогоняй релевантную проверку после изменений: `cargo test -p <crate>` (+ clippy) для Rust; `npm run typecheck` (+ lint/test нужного workspace) для TS.

## Диск и build-кэш (`target/`)

- `target/` — регенерируемый build-кэш; агент чистит его **сам**, не останавливая работу и не спрашивая пользователя. Повод: `os error 112 — Недостаточно места на диске`, rustc/linker падает на записи артефактов, свободно меньше ~20 ГБ перед `--workspace`-прогоном.
- Очистка — только через cargo: `cargo clean -p <пакет>` → `cargo clean --profile dev` (убирает `target/debug`, включая `incremental`) → `cargo clean` (весь `target`, последний шаг). `target/rust-analyzer` тоже регенерируется. `rm -rf` по `target` может блокироваться security-rule агента — этим путём не ходить.
- Тяжёлые Rust-прогоны (`cargo clippy/test --workspace`) запускай с `CARGO_INCREMENTAL=0`, чтобы incremental-кэш не забил диск снова.
- Вне `target/` ничего не удалять: исходники, `local/`, gitignored-генераты приложений (`apps/web/public/flora_client/` и т.п.) не трогать.
- После очистки — перезапустить прерванные проверки целиком и указать в отчёте, что удалено и сколько места освобождено.

## Правила apps/web

- **Только TypeScript**: `*.ts`, `*.tsx`, `*.d.ts`. Новые `*.js`/`*.jsx` запрещены. Legacy JS — сначала миграция в TS, потом функциональные изменения.
- **Брендовые цвета:** эталон — [`documents/design/color_reference.md`](documents/design/color_reference.md); живые токены — `apps/web/app/globals.css` (`--flora-bg`, `--flora-white-template`, `--flora-accent`, `--flora-accent-dark`; исторические алиасы `--flora-green-light` / `--flora-green-dark`). Палитра — Neutral Black `#0A0A0A` + Cold Silver `#DDE2E8` (два цвета; остальные слоты — уровни серебра на чёрном); вторичный `#B3B7BC`; хроматический акцент только служебный (`--flora-signal` `#FF9688` для ошибок/деструктива/бейджей и лайков, `--flora-signal-solid` `#E8382C` для диагонали блокировки и точек статуса). В UI и ассетах использовать токены, hex в компонентах не хардкодить.
- **Знак:** канон и публичные адреса — [`documents/design/assets.md`](documents/design/assets.md).
- **Сетка UI обязательна.** Координаты вида `A.B - C.D` — это диапазон ячеек (колонка.строка), не пиксели. Квант: первичная клетка **15px при `s = 1`**, вторичная **5px** (`primary = 3 × fine`). Живой шаг — `--flora-grid-step` / шаблон из `@flora/client-core/display` (`documents/design/flora_grid.md`). Если сетка не указана — уточнить.
- Полный контракт позиционирования по сетке: вызови skill **`/apps-web-grid-placement`** перед любыми правками `top`/`margin`/позиционирования в `apps/web`.
- Чат Messages (compose, стикеры, голосовые, плеер): вызови skill **`/apps-web-messages-chat`** перед правками чата.
- Диагностика «обрезки» под шапкой: сначала проверить перекрытие слоями (DOM-порядок, `z-index`, непрозрачный фон), а не только `overflow`. Для flex+scroll: `flex: 1 1 0%` + `min-height: 0` на пути к скролл-контейнеру.
- **Разделитель «тире» в UI-тексте:** не длинное `—` (U+2014). Формат вкладок — `FLORA_TITLE_SEPARATOR` (`"\u00A0\u00A0–\u00A0\u00A0"`) из `apps/web/lib/flora_document_title.ts`. Обычные пробелы HTML схлопывает, поэтому только NBSP: `` `…${FLORA_TITLE_SEPARATOR}…` ``. Заголовки вкладок — `formatFloraDocumentTitle` / `floraPageMetadata`.

## Правила apps/mobile

См. `apps/mobile/agents.md` перед любыми изменениями в мобильном приложении.

## FSCP и E2E

Перед правками wire, крипто сообщений, key backup, эпох, устройств, freeze, franking, группового конверта или органайзера чатов — skill **`/flora-fscp-e2e`**. Спеки — `documents/security/`. Сетка и UI чата — **`/apps-web-messages-chat`**.

## Данные и миграции

- Каждый модуль владеет своими данными; меняет их только модуль-владелец.
- Публичный HTTP-контракт и схема БД заморожены. Формулы (FIRA и пр.) не менять без отдельного решения.
- Эволюция схемы — через `flora-migrate` (`backend/crates/flora_migrate`).
- `documents/test-vectors/**` и `artifacts/contract-fixtures/**` руками не редактировать — только регенерация из эталонной реализации.

## Эволюция

Каждое решение должно позволять: вынести модуль в отдельный сервис; заменить транспорт (REST ↔ gRPC); сменить реализацию без изменения контрактов.

## Медиакодеки (products/frc)

Семейство **FRC** — functional-продукт [`products/frc`](products/frc) (members общего workspace). Спеки — `documents/codecs/`.

- FRC-A: `products/frc/crates/frc_a_core` — `documents/codecs/frc_a.md`; wasm32 обязателен для ядра.
- FRC-I: `products/frc/crates/frc_i` — `documents/codecs/frc_i.md`; wasm: `--no-default-features`.
  Bump wire-версии: `documents/codecs/frc_i_version_bump.md` (согласовать TS gate с wasm).
- FRC-V: `products/frc/crates/frc_v` — `documents/codecs/frc_v.md`.
- CLI: `flora-codec-tools`, `frc-a-cli`, `frc-v-cli`.

Реестр сигнатур — `documents/codecs/codecs.md`.

## Сабагенты и длительные задачи (Zed) — без застревания

- Любой вызов терминала — только с явным `timeout_ms` (обычно ≤ 120000; тяжёлые сборки ≤ 600000) и неинтерактивными флагами (`--no-pager`, `GIT_EDITOR=true`, `-y`, `--offline`, `--no-daemon`). Интерактивные команды, пейджеры, REPL, `read`/`pause`/`press any key`, foreground-серверы и watcher'ы запрещены.
- Никаких бесконечных ожиданий: `adb`-команды, `screenrecord`, `uiautomator dump`, `input`, сетевые запросы — только короткие bounded-вызовы. Не запускать `screenrecord ... &` с последующим `wait` без таймаута; не ждать появления UI бесконечно (максимум 2–3 повтора с паузой 1–2 с).
- Сабагент работает короткими шагами: одна конкретная цель, одна зона файлов, явный список проверок. В брифе оркестратор задаёт `timeout_ms`-политику и лимит попыток.
- Лимит попыток: при ошибке/таймауте/неожиданном поведении — диагностика один раз, затем одна альтернативная попытка; после двух неудач зафиксировать блокер в отчёте и перейти к независимой части или вернуть результат, не зацикливаться.
- Запрещено ждать одобрения пользователя/интерактивного ввода внутри сабагента; если команда требует approval или зависла — не повторять её вслепую, выбрать неинтерактивный путь или сообщить блокер.
- Оркестратор: не запускать параллельные `spawn_agent`, если они отменяются (`User canceled`); при отмене — один ретрай узким брифом, затем выполнить часть локально bounded-командами. Долгие device-сценарии автоматизировать скриптом с таймаутами, а не ручными циклами в сабагенте.
- Отчёт сабагента: что сделано, какие проверки прошли/упали, что заблокировано и почему — сжато, без пересказа кода.
- **Ночная автономная работа (пользователь недоступен):** не выполнять действия, требующие подтверждения (Allow) в Zed, — файлы вне проекта, секреты, `git config`, `git commit`/`git push`, деструктивные и сетевые команды. Шаг, требующий Allow, фиксируется как блокер в заметках; работа продолжается с независимой части.
- **Самоконтроль оркестратора:** перед каждым вызовом `terminal` проверять, что явно задан `timeout_ms` (исключений нет); после таймаута не повторять тот же вызов, а сузить команду. Никаких `while true`, `sleep`-циклов, `tail -f`, `watch`, `cargo watch`, foreground-серверов (`npm run dev`, `docker compose up`) и интерактивных утилит. Любой запускаемый скрипт имеет ограниченные циклы, дедлайн и явный выход.
- **Наблюдение за сабагентами:** зависший или не вернувшийся сабагент — блокер; не ждать его бесконечно, продолжать работу самому и фиксировать в заметках.
- **Лог и память после компактинга:** вести лог в `local/vuln_marathon.md` (gitignored); после компактинга контекста первым делом перечитать этот файл и текущий раздел, затем продолжать по «Следующим шагам».
- **Марафон уязвимостей:** поиск идёт блоками — одна область поверхности атаки = один блок. После каждого блока найденные уязвимости исправляются, прогоняются scoped-проверки, затем обязательный цикл review→revise через сабагентов (skills `/flora-code-reviewer` → `/flora-code-reviser`, range — только файлы блока) до verdict `ready` или лимита 2 revise-итераций; Unknowns/needs-human ночью фиксируются как блокер в заметках и не ждут ответа. Результаты блока — в `local/vuln_marathon.md`.
- **Ночной марафон (задачи пользователя):** оркестратор ведёт заметки и лог в `local/night_marathon.md` (gitignored); после каждого компактинга контекста — первым делом перечитать этот файл и продолжить по разделу «Next steps». Бесконечные команды, `sleep`-циклы, watcher'ы и ожидание интерактивного ввода запрещены также в сабагентах; зависший сабагент — блокер в заметках, работа продолжается локально. Действия, требующие Allow, ночью не выполняются — фиксируются как блокер.

## Git

- **Не делать `git commit`, `git push` и не готовить коммиты** без явного запроса пользователя.
- Machine-local файлы (секреты, JWT, хуки) — только в **`local/`** (в `.gitignore`, не в remote).
- **Agent secret boundary:** не читать и не дампить секреты из `local/` / `.env` / `backend/secrets` через Agent. JWT — только user-run скрипты. Технических ignore-хуков в репозитории нет; правило обязательно. См. [`security.md`](security.md) § Agent secret boundary.

## Zed (редактор)

См. **`documents/zed.md`** — tasks, skills, debugger, ACP. Глобально: `%APPDATA%\Zed\docs\ZED-GLOBAL.md`. Сабагенты — по правилу «Сабагенты и длительные задачи (Zed) — без застревания» выше.

Skills: `/apps-web-grid-placement`, `/apps-web-messages-chat`, `/flora-fscp-e2e`, `/flora-plan-reviewer`, `/flora-plan-reviser`, `/flora-plan-router`, `/flora-plan-orchestrator`, `/flora-smart-agent-economy`, `/flora-code-reviewer`, `/flora-code-reviser`, `/flora-replicate-assets`.
