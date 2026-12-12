# ADR-25 — Именование путей: snake_case

- Статус: `accepted` (директива пользователя 2026-11-22; отдельная named-подпись не запрашивалась)
- Дата: 2026-11-22
- Поправки: 2026-12-12 — имена документации понижены до lowercase (`readme.md`, `agents.md`, `claude.md`, `notice.md`, `license`); дерево нормализовано вне frozen-деревьев
- Владелец: архитектор экосистемы + владелец Web
- Вводит: правило путей (действует с 2026-11-22) и волну нормализации `W6c` / execution `P6-0`
- Связанные разделы: [`architecture.md`](../../architecture.md) §2.8/§4.9; [`implementation_plan.md`](../plan/implementation_plan.md) §0/§9/§11.1; [`transition.md`](../plan/transition.md) §11; [`agents.md`](../../agents.md)
- Не меняет: HTTP-маршруты, wire/contract IDs, package/crate identifiers, env/DB/i18n/CSS identifiers, отображаемые имена продуктов в тексте

## Контекст

Дерево репозитория смешивает стили: `apps/social_web` (kebab), `libs/render_contracts` (kebab), `products/flora_social` (Pascal/dot), `apps/web` (Pascal), `documents/zed.md` (uppercase), `auth_adversarial.test.ts` (camel). Это затрудняет навигацию, автодополнение импортов и переносимые ссылки; на case-insensitive filesystems (Windows/macOS) case-only переименования дополнительно рискованны.

Прежнее решение откладывало rename-волну до `W9e`/после program exit. Директива пользователя 2026-11-22 меняет приоритет: правило вводится **сейчас** для новых путей, а существующее дерево нормализуется **посреди плана** — волной `W6c` / `P6-0`, до создания новых Tier 1 маршрутов (`P6-1`). Корневую папку репозитория (`Flora.Ecosystem`) пользователь переименовывает сам; правило и gate применяются к путям **внутри** репозитория, git-relative пути от имени корня не зависят.

Ограничения, которые правило не отменяет:

- публичный HTTP-контракт заморожен (пути, формы, статусы, заголовки);
- wire/contract IDs, package/crate names, env/DB/i18n/CSS identifiers — это идентификаторы, а не пути;
- `documents/test-vectors/**` и `artifacts/contract-fixtures/**` — regenerate-only, руками не переименовываются;
- generated/vendor trees (`target/`, `node_modules/`, `artifacts/`, `.next/`, `dist/`, `build/`) не являются исходниками;
- tool/framework/platform-имена (`Cargo.toml`, `package.json`, Next.js reserved files, Android/iOS manifests) обязательны и не подчиняются стилю.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить смешанные стили | Ноль работы | Постоянная неоднородность; case-insensitive коллизии; медленная навигация |
| B. Все пути — `snake_case`, включая `products/` и `apps/`; волна `W6c`/`P6-0` (выбрано) | Единое правило; предсказуемые импорты/ссылки; безопасно на case-insensitive FS | Большой механический diff; временно смешанное дерево до волны |
| C. Только новые пути, без волны | Дешёво сейчас | Смешанное дерево навсегда; правило не проверяемо |
| D. Переименовать только Rust-крейты | Малый diff | Docs/tools/TS/Mobile остаются смешанными; правило не выполняется |

## Решение

**Вариант B.** Приняты следующие правила.

1. **Пути — `snake_case`.** Каждый сегмент пути (файл и каталог) — lowercase ASCII letters/digits/underscore; допускается ведущий `_` (`_shared`); запрещены `-`, uppercase, camel/Pascal, пробелы. Расширения — lowercase; многокомпонентные расширения — только для обязательных форматов (`*.d.ts`) или allowlist.
2. **Продукты и проект — тоже пути.** `products/flora_social` → `products/flora_social`; `products/{FSCP,FIRA,FSA,FRC,FEP,FGP,FPP}` → lowercase (`products/fscp`, …); `products/flora_client` → `products/flora_client`; `apps/{Web,Gov,Mobile,Www}` → `apps/web`, `apps/gov`, `apps/mobile`, `apps/www`; `apps/social_web`/`apps/gov_web` → `apps/social_web`/`apps/gov_web`; README-only `apps/social_desktop`/`apps/gov_desktop` → `apps/social_desktop`/`apps/gov_desktop`; `infrastructure/flora_grpc` → `infrastructure/flora_grpc`. `products/fgce` уже соответствует.
3. **Отображаемые имена не меняются.** В тексте, карточках продуктов, ADR и UI остаются `Flora.Social`, `FSCP`, `FIRA`, `Flora.Client` и т. п. Правило регулирует пути, не prose-имена.
4. **Идентификаторы — не пути.** HTTP-маршруты/URL, wire/contract IDs, имена npm-пакетов (`@flora/client-core`), имена Cargo-пакетов (`flora-social`), env/DB/i18n/CSS/`data-*`, wasm-экспорты и имена артефактов, закреплённые manifest/SRI/loader (например `social_web_wasm_entry_bg.wasm`), не переименовываются этим ADR. Каталог пакета может стать snake (`packages/flora_client_core`), имя пакета остаётся прежним.
5. **Обязательные форматы — исключения.** Точный allowlist ведёт `tools/path_names.allowlist.json` (создаётся в `W6c`): Cargo/Node/TS/Next.js reserved files, Android/iOS manifests и resource-файлы, Kotlin/Java public type files, Docker/nginx/GitHub/ASP.NET configs, dotfiles/tool configs, Zed-манифест скилла `SKILL.md`, `.agents/skills/<id>` (id — tool identifier). Документация исключением не является: имена — lowercase (`readme.md`, `agents.md`, `claude.md`, `notice.md`, `license`); uppercase-написания `README.md`/`AGENTS.md`/`CLAUDE.md`/`NOTICE`/`LICENSE` для новых файлов запрещены; нормализация существующих выполнена 2026-12-12 вне frozen-деревьев.
6. **Generated/frozen — исключения.** `target/`, `node_modules/`, `artifacts/`, `.next/`, `dist/`, `build/`, `local/`, `documents/test-vectors/**`, `artifacts/contract-fixtures/**`, generated bindings. Их имена либо генерируются, либо являются contract IDs; менять — только регенерацией/отдельным решением.
7. **Замороженный публичный адрес важнее стиля.** Если путь сам является опубликованным URL/static asset или wire-ID, он не переименовывается в этой волне; исключение фиксируется с owner/date и либо получает redirect/contract update, либо ретируется. Для transitional Next.js (`apps/web`, `apps/gov` до `W7c`) публичные route-сегменты и `public/**` сохраняются до удаления; если путь переживёт `W7c`, он входит в следующую naming-волну.
8. **Действие правила.** Для **новых** файлов/каталогов — с 2026-11-22, немедленно (review + agents.md). Для существующего дерева — волна `W6c` / `P6-0`.
9. **Корневая папка.** `Flora.Ecosystem` переименовывается пользователем вручную; в git/gate не входит. Абсолютные пути в `local/` и машинных конфигах обновляются пользователем; нормативные документы используют repo-relative пути.
10. **Enforcement.** `W6c` добавляет `tools/check_path_names.mjs` + `tools/path_names.allowlist.json` + `tools/path_names.baseline.json`. Новые нарушения — fail; baseline только уменьшается; exit волны — пустой baseline. Review — architect + web lead; security review не требуется, пока путь не является security-поверхностью.

### Волна `W6c` / `P6-0` (исполнение)

- **Entry:** `P4-1b` закоммичен; пути `P5-3` стабильны; `P6-1` не начат; рабочее дерево чистое; mapping old→new сгенерирован и отревьюен; запись заморожена (один поток, без параллельных правок).
- **Шаги:** inventory (`git ls-files` + directories) → классификация (rule/allowlist) → mapping с проверкой коллизий (case-insensitive) → `git mv` (case-only — двухшаговый через temp-имя) → обновление manifests (`Cargo.toml` members/paths, `package.json` workspaces, tsconfig/Next, `tools/architecture.toml`, CI/workflows/scripts/Docker), Rust/TS imports, markdown-ссылок, `.cursor/rules`, skills/agents.md → полный прогон гейтов → пустой baseline.
- **DoD:** `node tools/check_path_names.mjs` зелёный с пустым baseline; `cargo metadata`; `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npm ci` + `npm run ci`; `validate_architecture_rust.ps1`; `architecture_docs.py --check`; `doc-lint`; `check-client-web-features`; hydration E2E; diff — только пути/manifests/links, без изменения поведения; коллизий нет; rollback — тег/ветка.
- **Не входит:** переименование HTTP-маршрутов, wire/contract IDs, package/crate names, отображаемых имён; переименование корневой папки.

## Последствия

- Единая навигация и предсказуемые импорты/ссылки; безопасные case-only операции на Windows/macOS.
- Большой механический diff в одной волне; до неё дерево смешанное, новые пути уже обязаны быть snake.
- Код/импорты Rust и TS не меняют package/crate identifiers, меняются только пути и manifest `path`/`workspace` ссылки.
- Публичные URL и wire-форматы не меняются; конфликт «путь = публичный адрес» решается в пользу замороженного контракта.
- Корневая папка переименовывается пользователем независимо от волны.

## Пересмотр

Триггеры: tool/framework добавляет обязательное имя (дополнить allowlist); продукт требует переименования package/crate identifier (отдельный ADR); публичный URL должен измениться (contract decision + redirect); появляется второй потребитель, для которого имя пути является внешним контрактом. Пересмотр — новым ADR, не молчаливым изменением allowlist.
