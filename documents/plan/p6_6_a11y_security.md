# P6-6 — Gov a11y / IME / SEO / no-JS evidence and security-review record

**Статус:** agent scope, 2026-11-30. В матрице — все 10 записанных Gov-маршрутов
([`committed_routes.md`](committed_routes.md) §Gov): 9 документов (`/login` + 8 civic)
проходят per-route a11y/SEO/no-JS контракт, `/` — redirect без документа; no-JS auth и
IME-поверхность зафиксированы Rust HTTP-conformance тестами.

**Границы этого среза:** только `apps/gov_web/server/**` (SSR-views и тесты). `apps/web`,
`packages/**`, `products/**`, `documents/design/*.json` и `flora-ui` не менялись; общий
design-SoT не затронут.

**Не закрыто и не объявляется этим документом:**

- Lighthouse (performance/a11y/SEO-аудит) — не запускался;
- production cutover Gov (`gov.*` остаётся за rollback-флагами `SHELL_ROUTE_*`, Next.js
  front door сохраняется) — оператор;
- named security sign-off по P6-6 — не записывается: подписанта назначает security
  reviewer / product owner.

## 1. Матрица маршрутов (10/10, ни один не выброшен)

`COMMITTED_ROUTES` — машинно-проверяемое зеркало списка; тест
`the_committed_route_floor_keeps_all_ten_paths` фиксирует 10 путей, route group и статус,
а `every_committed_route_is_mounted_exactly_when_the_table_says_so` — что статус
`Mounted` совпадает с фактическим ответом роутера.

| Route | Тип документа | a11y/SEO контракт | no-JS |
| --- | --- | --- | --- |
| `/` | redirect `303 /login`, документа нет | `the_entry_route_is_a_redirect_and_not_a_document` | редирект работает без JS |
| `/login` | shell-owned форма | `every_html_route_has_one_h1_landmarks_and_a_skip_target`, `login_errors_describe_themselves_and_mark_the_named_field` | форма без script, поля нативные; civic chrome отсутствует (Next.js source parity: только `main`/`footer`) |
| `/overview` | civic SSR | тот же per-route контракт + `overview_renders_the_civic_content_without_javascript` | весь текст в SSR |
| `/constitution` | civic SSR | per-route контракт + `constitution_renders_the_structured_civic_content` | весь текст в SSR |
| `/circles` | civic SSR | per-route контракт | весь текст в SSR |
| `/journal` | civic SSR | per-route контракт | весь текст в SSR |
| `/moderation` | civic SSR | per-route контракт + `the_active_header_tab_follows_the_source_nav` | весь текст в SSR |
| `/proposals` | civic SSR | per-route контракт | весь текст в SSR |
| `/sortition` | civic SSR | per-route контракт | весь текст в SSR |
| `/treasury` | civic SSR | per-route контракт | весь текст в SSR |

Civic-страницы и `/login` проверяются как документы (9 документов); `/` проверяется как
redirect без тела. Плюс civic `404` (`paths_outside_the_floor_answer_a_civic_404`) идёт в
SEO/a11y-проверки как неиндексируемая страница.

## 2. Per-route a11y (Rust HTTP-conformance)

Тест `every_html_route_has_one_h1_landmarks_and_a_skip_target` прогоняется по
`html_routes()` (8 civic + `/login`) и для каждого документа проверяет:

- `<html lang="ru" dir="ltr">`;
- ровно один `<title>`, он же `Flora Gov<NBSP><NBSP>–<NBSP><NBSP><label>` (разделитель
  `content::TITLE_SEPARATOR`, не длинное тире);
- ровно один `<h1>` с непустым текстом, равным label маршрута;
- landmarks civic-страниц: ровно один `<header>`, один `<nav>`, один `<main>`, один `<footer>`;
- у civic `<nav>` есть доступное имя (`aria-label="Разделы"`);
- `/login` civic chrome не несёт (нет `<header>`/`<nav>`, как в Next.js source); ровно
  один `<main>` и один `<footer>`;
- `<main id="flora-main" tabindex="-1">` — цель skip-link;
- skip-link `href="#flora-main"` с текстом «К содержанию» стоит до `<main>` (на civic —
  до `<header>`);
- `<main>` идёт до `<footer>` (порядок чтения);
- `tabindex` встречается только на `<main>` (нет положительного tabindex), нет `autofocus`;
- на civic-странице ровно один `aria-current="page"` и только на текущей вкладке, на
  `/login` — ни одного (`aria-current="page">` не встречается; CSS-правило
  `.flora-nav-link[aria-current="page"]` в `<style>` не считается).

`every_document_has_named_links_and_buttons` разбирает все `<a>` и `<button>` и требует
непустой текст; civic-страницы сохраняют brand/skip/nav (≥4 ссылки), `/login` — skip-link.

Формы (`the_no_js_document_carries_every_civic_text_and_labelled_field`):

- каждый видимый `<input id=…>` имеет `<label for=…>`, и каждый `label for` указывает на
  существующий input; hidden-поля исключены из пары;
- свободный текст и пароль — нативные `type="text"` / `type="password"`.

Ошибки входа (`login_errors_describe_themselves_and_mark_the_named_field` в
`apps/gov_web/server/src/view.rs` и HTTP-тест
`a_wrong_password_re_renders_with_a_fresh_token_and_is_not_replayed`):

- сводка ошибки — `<p class="flora-form__error" id="login-error" role="alert">`;
- identifier: `aria-describedby="login-identifier-hint login-error"`;
- password: `aria-describedby="login-error"`;
- `InvalidCredentials` помечает оба credential-поля `aria-invalid="true"`,
  `InvalidTwoFactor` — только поле кода; form-level ошибки (`FormExpired`, `RateLimited`,
  `Unavailable`) не помечают поля invalid;
- 2FA-поле: `inputmode="numeric"`, `autocomplete="one-time-code"`,
  `aria-describedby="login-two-factor-hint"` (без ошибки) / `… login-error` (с ошибкой).

Landmarks на `/login`: civic chrome отсутствует — экран входа не является civic-секцией
(так же, как Next.js source, у которого login layout не монтирует shell). Документ
сохраняет `main`/`contentinfo`, один `<h1>` и именованный skip-link; общая civic-планка
(`banner`/`navigation`) к нему не применяется.

## 3. SEO

В `assert_document_contract` для каждого документа:

- `meta name="viewport" content="width=device-width, initial-scale=1"` (рендерер
  `apps/_shared/server/src/render.rs` вставляет его в скелет документа);
- `meta name="description"` равен описанию маршрута из `content.rs`;
- `meta name="robots"`: civic — `index,follow`; `/login` и civic `404` — `noindex,nofollow`;
- `link rel="canonical"` и `og:url` — только там, где маршрут это определяет: civic-страницы
  получают абсолютный URL `https://gov.flora-s.net<path>` из `ShellPolicy::gov()`;
  `/login` и `404` canonical не отдают;
- `og:title`, `og:description`, `og:locale=ru_RU`;
- `document_titles_are_unique_across_the_floor`: 10 заголовков (9 документов + `404`)
  уникальны, разделитель — en dash в NBSP-обвязке.

No-JS содержимое: `the_no_js_document_carries_every_civic_text_and_labelled_field`
требует присутствия каждого текстового блока `content`-модели в SSR HTML и обеих
навигационных вкладок; `overview_renders_the_civic_content_without_javascript` и
`the_remaining_civic_routes_render_ported_no_js_pages` дополнительно фиксируют
литеральные sentinels из исходных Next.js страниц.

## 4. No-JS auth (`/login`)

Форма — обычный same-origin `POST` (`method="post"`, `action="/login"`,
`enctype="application/x-www-form-urlencoded"`), без script и без hydration payload.

**Отправка без JS.** `the_no_js_form_submits_once_without_script_or_a_session_refresh`
проходит полный путь GET → POST на HTTP-уровне: сервер отвечает `303 /overview`, upstream
вызывается один раз. `a_live_session_post_is_bounced_without_refresh_or_upstream`
фиксирует, что POST с живой shell-сессией уходит на `/overview` до валидации формы: ни
upstream, ни refresh не вызываются.

**Proactive refresh перед POST.** Gov `/login` — анонимный POST: до отправки формы
access-token не существует, обновлять нечего. Тест фиксирует это явно:
`auth.refresh_calls() == 0`. Серверная половина proactive-refresh для аутентифицированных
POST живёт в `flora_shell::session_guard::TokenResolver::access_token`
(`apps/_shared/server/src/session_guard.rs`): живой access-token используется без
обращения к upstream, истёкший — CAS-ротация по refresh-токену, явный отказ — удаление
сессии, недоступность — `Unavailable` с сохранением сессии. Покрытие:
`cargo test -p flora-shell session_guard` — 11 tests, ok. Социальный compose POST
(`apps/social_web/server/src/compose.rs`) вызывает этот резолвер до upstream-записи.
Gov authenticated mutation-маршрутов в этом срезе нет (живая очередь модерации остаётся в
Next.js); при их переносе в shell обязателен тот же `session_guard` до POST — residual gate.

**No replay после 401.** `a_wrong_password_re_renders_with_a_fresh_token_and_is_not_replayed`:
первый POST получает `401`, форма перерендеривается с новым form-token (`assert_ne!`),
повтор тела со старым токеном отвечает кэшированным `401` и не доходит до upstream
(`auth.calls() == 1`); новый токен принимается ровно один раз (`auth.calls() == 2`).
`a_consumed_success_token_is_not_replayed_and_issues_no_second_session`: повтор успешного
тела — `303` из кэша, без `Set-Cookie` (второй сессии нет), upstream не вызывается.

**CSRF и `__Host-` cookies.**
`the_get_form_carries_security_fields_and_no_script` и
`a_successful_post_issues_shell_cookies_and_redirects_to_overview` проверяют:

- CSRF: `__Host-flora_csrf`, `Path=/`, `Secure`, `SameSite=Strict`, без `HttpOnly`
  (double-submit читается клиентом), без `Domain`;
- сессия: `__Host-flora_refresh`, `Path=/`, `HttpOnly`, `Secure`, `SameSite=Strict`,
  `Max-Age`, без `Domain`;
- отсутствие/подмена CSRF, counterfeit-поля, заполненный honeypot и cross-origin `Origin`
  отклоняются `403`, upstream не вызывается;
- анонимный rate-limit отвечает `429` + `Retry-After`;
- shell без auth upstream / form runtime fail-closed (`503`).

## 5. IME

SSR-путь Gov не имеет IME-поверхности:

- ни один Gov-документ не содержит `<script>` (проверяется на всех маршрутах и на `404`);
- рендерер `render-contracts` отклоняет `on*`-атрибуты
  (`is_reserved_attr`, `libs/render_contracts/src/lib.rs`) и `<script>`/`<style>` в body
  (`check_body`, `apps/_shared/server/src/render.rs`), поэтому keydown/input/composition
  interception структурно невозможен;
- тесты дополнительно ищут ` onkeydown=`, ` onkeyup=`, ` onkeypress=`, ` oninput=`,
  ` onbeforeinput=`, ` oncompositionstart=`, ` oncompositionend=`, ` oncompositionupdate=`,
  ` onpaste=`, `contenteditable` — ни одного вхождения;
- свободный текст вводится в нативные `<input type="text"|"password">`, IME/composition
  обрабатывает браузер; `inputmode="numeric"` у TOTP-поля — только подсказка
  виртуальной клавиатуры, composition не перехватывается.

## 6. Команды и результат

Все команды запускались из корня репозитория 2026-11-30:

```sh
cargo fmt -p gov-web-server -- --check
# exit 0 (без вывода)

CARGO_INCREMENTAL=0 cargo clippy -p gov-web-server --all-targets -- -D warnings
# Finished `dev` profile [unoptimized + debuginfo] target(s); errors 0

CARGO_INCREMENTAL=0 cargo test -p gov-web-server
# lib 12 passed; binary smoke 1 passed; tests/login.rs 11 passed; tests/pages.rs 15 passed; 0 failed

CARGO_INCREMENTAL=0 cargo test -p flora-shell session_guard
# 11 passed; 0 failed (255 filtered out)

node tools/check_path_names.mjs
# path-names: ok (3151 paths; baseline 0)

node tools/doc_lint.mjs
# doc-lint: 145 markdown files, 0 broken links, 32 legacy FIRA link(s) allowlisted,
# 0 numeric TTL violations, 0 cross-doc violations

pwsh ./tools/validate_architecture_rust.ps1
# Rust architecture validation passed (79 crates).
```

## 7. Остаточные human/operator items

| Item | Почему не в agent scope | Кто закрывает |
| --- | --- | --- |
| Lighthouse (performance/a11y/SEO/best-practices) на Gov | требует production-like сборки и браузера, измерение не эмулируется unit-тестами | оператор + web lead |
| Production cutover `gov.*` | `SHELL_ROUTE_*` rollback-флаги и Next.js front door остаются; домен/DNS/nginx — операторские | оператор |
| Named security sign-off P6-6 | подпись назначается человеком; в отчёте имя не изобретается | security reviewer + product owner |
| Browser a11y gate для Gov (`tools/a11y/ax_smoke.mjs --axe`) | `tools/a11y` вне write zone P6-6; гейт сейчас покрывает Social Tier 1 | web lead (отдельный patch) |
| Живой auth upstream | тесты используют stub `AuthUpstream`; сетевой upstream не поднимался | integration/operator |
| Gov authenticated mutations (живая очередь модерации) | в этом срезе остаются в Next.js; при переносе — `session_guard` до POST | P6-6 follow-up / W8 |

## 8. Что этим срезом не проверено

- Браузерное поведение (фокус, экранные дикторы, axe) — только серверный HTML;
- Lighthouse-метрики и Core Web Vitals для Gov;
- Поведение за nginx/front door (заголовки и 404-подмена upstream) — вне юнит-теста;
- Реальные credentials/2FA против upstream `flora-api`.
