# Zed — Flora.Ecosystem

Onboarding для Zed Agent и внешних агентов (ACP). Общие правила репозитория — [`agents.md`](../agents.md) в корне.

## Правила и skills

- [`agents.md`](../agents.md) — project instructions: читается Zed всегда; личный файл `%APPDATA%\Zed\AGENTS.md` его не перебивает (при конфликте побеждает проект). Внешние агенты (ACP) читают project `agents.md`; Claude дополнительно `%USERPROFILE%\.claude\CLAUDE.md`.
- Skills Zed берёт из `.agents/skills/` (проект) и `%USERPROFILE%\.agents\skills\` (глобально). Проектный skill с тем же именем важнее.
- В репозитории нет ignore-файлов и хуков для AI-агентов. Правило: не открывать и не дампить `local/.flora`, `*.secret`, `.env`, `backend/secrets`. В Zed secret-пути исключены из индекса (`file_scan_exclusions`), но известный путь агент всё ещё может прочитать — граница держится на правилах и дисциплине оператора.

## Agent Panel

| Профиль | Когда |
|---------|--------|
| **Write** (default) | Реализация, рефакторинг |
| **Ask** | Вопросы без правок |
| **Minimal** | Без tools |

`single_file_review` включён: diff перед accept. Панель: `Ctrl+Shift+A`. Tasks: `Ctrl+Shift+T`.

Модель по умолчанию задаётся в user settings (OpenRouter). Профили агента в `.zed/settings.json` не работают — только в user settings.

## Skills

| Skill | Когда |
|-------|--------|
| `/apps-web-grid-placement` | `top` / margin / absolute в `apps/web` |
| `/apps-web-messages-chat` | Чат Messages, голос, стикеры |
| `/flora-fscp-e2e` | FSCP wire, эпохи, backup, franking, группы |
| `/flora-plan-reviewer`, `/flora-plan-reviser` | План работы |
| `/flora-plan-router`, `/flora-plan-orchestrator` | Раздача плана по моделям и волны |
| `/flora-smart-agent-economy` | Сбор контекста отдельным субагентом |
| `/flora-code-reviewer`, `/flora-code-reviser` | Ревью git diff и закрытие дыр |
| `/diagnose`, `/review`, `/tdd`, `/babysit` | Глобальные, `%USERPROFILE%\.agents\skills` |

Перед первым агентским тредом в этом клоне: Command Palette → доверить проект (project trust). Иначе project skills не попадают в каталог.

## Tasks

`Ctrl+Shift+T`.

**Один клик:** `Flora Social Web: Debug` — DB + Rust `flora-api` `:5290` + Web `:3000` (`scripts/zed_dev_api_web.ps1`).

**Gov:** `Flora Gov Web: Debug` — поднимает API при необходимости и запускает Gov Next на `:3001` (`scripts/gov_dev_localhost.ps1`); Social на `:3000` не трогает.

**По шагам:**

1. `Flora DB: start (Docker)`
2. `Flora API: Rust localhost` (`:5290`, тот же скрипт, что `Flora API: dev localhost`)
3. `Flora: dev localhost` (Web, proxy → `:5290`)

Jwt и franking seed скрипт поднимает сам (`scripts/ensure_shared_dev_jwt.ps1`, `ensure_franking_signing_seed.ps1`). Агент эти файлы не читает.

**Проверки:** `cargo fmt --check`, `cargo clippy (workspace, -D warnings)`, `cargo test (workspace)`, `cargo deny check`, `Flora: validate architecture (Rust)`, `npm: typecheck`, `npm: lint`, `npm: ci`.

## Редактор

`.zed/settings.json`:

- Индекс без `target/`, `.next`, `node_modules` и каталогов секретов.
- rust-analyzer: clippy **текущего пакета** (`check.workspace: false`), отдельный `target/rust-analyzer`.
- `rustfmt` при сохранении Rust-файлов.

Полный `cargo clippy --workspace` на каждое сохранение здесь не запускается — он в task.

## Debugger

`F4` → `flora-api: debug` (CodeLLDB, встроенный адаптер Rust). Сборка: `cargo build -p flora-api`.

В `.zed/debug.json` нет `Jwt__Secret` и `Messaging__FrankingSigningSeed`. Перед сессией экспортни их в окружение процесса Zed командами ensure-скриптов у себя в терминале и не вставляй значения в json. Без этих двух переменных процесс не поднимется. Слушатель и `*__ServeNative` в конфиге уже стоят, порт `127.0.0.1:5290`.

## MCP

Глобально (user settings): context7, chunkhound, git, playwright. GitHub — через авторизованный `gh` CLI: старый PAT в MCP вернул 401, entry отключён (инструкция по возврату — комментарий в settings). Postgres/redis в тех же settings — контур Luna, не Flora. База Flora — `docker compose` и task `Flora DB`.

Агентский terminal на Windows работает в host shell без OS-песочницы: WSL-песочница недоступна (в дистрибутиве нет `bwrap`), а host-specific `network_hosts` на Windows не поддерживается. Zed записал `agent.sandbox_permissions.allow_unsandboxed: true`; команды выполняются с правами пользователя, сеть доступна без per-host allowlist.

## ACP (внешние агенты)

Agent Panel → **+** → Install from Registry (`zed: acp registry`):

| Агент | Правила, которые он реально читает |
|-------|--------------------------------------|
| OpenCode | Уже в user `agent_servers` (`type: registry`). Свой auth и модели, project `agents.md`. |
| Claude | `~/.claude/CLAUDE.md` + project `agents.md`. Billing отдельно, `/login`. |
| Codex | Свой конфиг + project `agents.md`, если агент его подхватывает. |

Профили и skills Zed на внешний агент не действуют. MCP из user settings могут пробрасываться.

## Сабагенты без застревания

Обязательное правило — `agents.md` → «Сабагенты и длительные задачи (Zed) — без застревания»: у каждого terminal-вызова есть `timeout_ms` и неинтерактивный режим, device-сценарии идут короткими bounded-командами или скриптом, лимит 2 неудачных попытки на шаг, при отмене `spawn_agent` (`User canceled`) — один ретрай узким брифом и локальное выполнение.

## Проверка после правок

`cargo test -p <crate>` и clippy затронутого крейта; для TS — `npm run typecheck`. `apps/web` и `apps/gov` вне корневых npm workspaces: у них свой `package-lock.json`, поэтому typecheck/lint/test запускаются из их каталогов. В `apps/web` lint зелёный (0 errors) с 149 warnings: 122 — новые React Compiler rules из `eslint-config-next` 16.4, понижены до `warn` до миграции hooks; 27 — старые. Полный прогон — tasks выше.

## Smoke-test

1. Agent Panel → Settings → MCP зелёные (context7, chunkhound, git, playwright; postgres/redis — при запущенном Docker).
2. `/` в треде показывает `apps-web-*` и `flora-*` из `.agents/skills`.
3. `Ctrl+Shift+T` → `cargo fmt --check`.
4. Открытый `.rs` не запускает clippy всего workspace (диагностика пакета).
