# P5-2 — G1 human closure checklist

**Статус:** closure record для human-пунктов G1, 2026-11-22. **G1 закрыт 2026-11-22 на agent evidence + явных waiver-ах; это не утверждение, что waived-прогоны были выполнены.** G2/P5-3 не начаты.

Связанные документы: [`p5-g1-evidence.md`](p5-g1-evidence.md) (agent evidence), [`implementation-plan.md`](implementation-plan.md) §8 (P5-2), [`execution-record.md`](execution-record.md) §2, [`budgets.md`](../perf/budgets.md) (G1 row), [`baseline-protocol.md`](../perf/baseline-protocol.md) §5.

## 1. Статус human-пунктов

| Пункт | Тип | Статус | Что нужно |
| --- | --- | --- | --- |
| G1 sign-off (product owner + architect) | подпись | **waived 2026-11-22** (signatures not required) | ничего; имена/даты не выдумываются |
| Screen-reader smoke | evidence | **waived 2026-11-22** | прогон не выполнялся; процедура сохранена для G2/P5-4 (§2) |
| Dev-velocity sample (`time-to-change`) | evidence | **waived 2026-11-22** | production flag-on отсутствует; измерение — W7c (§3) |
| WebKit keyboard-only residual | residual acceptance | **accepted for G1 2026-11-22** | реальный Safari tab-to-links — G2/P5-4 (§4) |
| COEP для pilot-topology | residual | **n/a** | не применяется к «Shell same-origin» ([`csp.md`](../security/csp.md) §1); messaging/media — P5-3/P6-2 |

Правило: waiver фиксируется без имён и выдуманных дат; дата — только `2026-11-22` (user decision).

### 1.1. Waiver records 2026-11-22

```text
G1 sign-off: waived by user decision 2026-11-22 (signatures not required).

Screen-reader smoke G1: waived by user decision 2026-11-22. Assistive-technology run not performed;
axe (27 runs, 0 critical/serious), keyboard-only (Chromium/Firefox) and no-JS evidence stand.
Residual G1-R1: screen-reader verification deferred to G2/P5-4.

G1 dev-velocity sample: waived by user decision 2026-11-22. Production flag-on absent (P5-1 not
deployed; P4 exit not declared), sample size 0, median/p95 not computed, no numeric claim.
Residual G1-R2: time-to-change measurement deferred to W7c; G1 closure does not assert the
≤2× React baseline.

WebKit keyboard-only residual: accepted for G1 by user decision 2026-11-22. Pilot routes are
read-only/no-JS; keyboard traversal verified in Chromium/Firefox. Residual G1-R3: real Safari
tab-to-links run deferred to G2/P5-4.
```

### 1.2. Как это закрыто

1. **G1 signature** — waived (user decision 2026-11-22); ничего заполнять не нужно.
2. **Screen-reader smoke** — waived для G1; процедура §2 остаётся для G2/P5-4, residual `G1-R1`.
3. **Dev-velocity sample** — waived для G1; числовое утверждение не делается, residual `G1-R2`; измерение — W7c.
4. **WebKit keyboard residual** — accepted для G1, residual `G1-R3`.
5. G1 переведён в `closed (waiver-based)` в [`implementation-plan.md`](implementation-plan.md) и [`p5-g1-evidence.md`](p5-g1-evidence.md). G2/P5-3 не начаты.

## 1.3. Residual registry (G1)

| ID | Residual | Owner | Trigger / closure | Статус |
| --- | --- | --- | --- | --- |
| G1-R1 | Screen-reader smoke не выполнялся | web + product | G2/P5-4 screen-reader smoke | open, waived for G1 2026-11-22 |
| G1-R2 | `time-to-change` sample отсутствует; production flag-on нет | perf/CI + product | W7c time-to-change gate | open, waived for G1 2026-11-22 |
| G1-R3 | WebKit Tab-to-links не измерен | web + security | G2/P5-4 real Safari run | open, accepted for G1 2026-11-22 |

## 2. Screen-reader smoke (waived for G1; procedure for G2/P5-4)

**Статус G1:** waived 2026-11-22; прогон не выполнялся. Процедура ниже — для G2/P5-4 и для случая, когда продуктовое решение изменится.

Цель: подтвердить, что NVDA/VoiceOver читают пилотные страницы осмысленно и в правильном порядке; это дополнение к axe/keyboard evidence, не замена.

### 2.1. Подготовка

```sh
cargo build -p social-web-server
./target/debug/social-web-server.exe
# public http://127.0.0.1:8081
```

Windows / NVDA:

1. Установить NVDA (nvaccess.org) и запустить.
2. Открыть Firefox или Chrome на `http://127.0.0.1:8081/feed`.
3. Для ru/ar — сменить язык браузера (`intl.accept_languages` в Firefox; `--lang=ru` / `--lang=ar` для Chromium) или использовать профиль с нужным `Accept-Language`.

Fallback, если NVDA недоступен: Windows Narrator (`Win+Ctrl+Enter`); записать фактический reader в таблицу §2.3.

macOS / VoiceOver:

1. `Cmd+F5`, Safari, открыть тот же URL.
2. Язык страницы задаётся `Accept-Language`; для ar использовать Safari с арабским языком в списке предпочтений.

### 2.2. Что проверить (en / ru / ar)

| Проверка | Ожидание |
| --- | --- |
| Title при загрузке | `Feed – Flora` / `Лента – Flora` / `الخلاصة – Flora` |
| Skip-link первым | `Skip to content` / `Перейти к содержимому` / `تخطَّ إلى المحتوى`; Enter переводит к `<main>` |
| Landmark navigation | `Primary` / `Основная навигация` / `التنقل الرئيسي`; ссылки Feed/Rules |
| Заголовки | `H1 Feed` / `H1 Лента` / `H1 الخلاصة`; на профиле `H1 Alice` + `H2 Posts` |
| Список постов | `Posts` / `Посты` / `المنشورات`, 5 элементов на `/feed`, 3 на `/profile/alice` |
| Пагинация | `Pagination` / `Страницы` / `التنقل بين الصفحات`; `Next page` / `Следующая страница` / `الصفحة التالية` |
| `/rules` | `H1 Community rules` / `Правила сообщества` / `قواعد المجتمع`; нумерованный список из 5 пунктов |
| `/profile/nobody` | `Profile not found` / `Профиль не найден` / `الملف الشخصي غير موجود` |
| 400 (`/feed?page=0`) | `Invalid page` / `Неверная страница` / `صفحة غير صالحة` |
| RTL `ar` | арабская речь, порядок чтения RTL, без «перевёрнутых» фраз |
| Фокус/ссылки | нет ссылок без имени; skip-link срабатывает; Enter по ссылке работает |

NVDA-команды: `Insert+Down` (read all), `H` (headings), `K` (links), `D` (landmarks), `NVDA+Space` (browse/focus mode). VoiceOver: `VO+U` (rotor), `VO+Right` (next item), `VO+Space` (activate).

### 2.3. Результат

| Route | Locale | Reader / browser | Verdict (pass/fail) | Notes |
| --- | --- | --- | --- | --- |
| `/feed` | en | NVDA + Firefox | | |
| `/feed` | ru | NVDA + Chrome | | |
| `/feed` | ar | NVDA + Chrome | | |
| `/profile/alice` | en | NVDA + Firefox | | |
| `/rules` | en | NVDA + Firefox | | |
| `/feed` | en | VoiceOver + Safari | | |

Pass: все строки `pass`, либо fail с описанием дефекта и ссылкой на минимальный фикс. Fail — обычный defect flow, не «waived» по умолчанию.

## 3. Dev-velocity sample (waived for G1; measurement at W7c)

**Статус G1:** waived 2026-11-22; production flag-on отсутствует, sample size 0, median/p95 не вычислялись, числовое утверждение не делается. Процедура ниже — для W7c time-to-change gate.

Метрика ([`baseline-protocol.md`](../perf/baseline-protocol.md) §5):

```text
time_to_change_hours = (production_flag_on_at - first_commit_at) / 3600
```

Требования: ≥20 задач Tier 1, ≥5 разных routes; каждая задача — с датой первого commit и датой production flag-on. Отчёт: median + p95.

Расчёт (детерминированный):

- отсортировать `time_to_change_hours` по возрастанию;
- median — среднее двух центральных значений при чётном n, иначе центральное;
- p95 — nearest-rank: индекс `ceil(0.95 * n)` (1-based);
- gate: median и p95 ≤ `2× React baseline` (G1 spike); W7c — ≤ `baseline × 1.10`.

Источники: `git --no-pager log --format="%h %cI %s" -- <path>` + release/flag log. Если production flag-on отсутствует — строка не заполняется; число не подставляется.

### 3.1. Sample table (заполнять фактическими данными)

| # | Task | Route(s) | First commit (ISO, +03) | Production flag-on (ISO, +03) | time-to-change (h) | Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | | | | | | |
| 2 | | | | | | |
| 3 | | | | | | |
| 4 | | | | | | |
| 5 | | | | | | |
| 6 | | | | | | |
| 7 | | | | | | |
| 8 | | | | | | |
| 9 | | | | | | |
| 10 | | | | | | |
| 11 | | | | | | |
| 12 | | | | | | |
| 13 | | | | | | |
| 14 | | | | | | |
| 15 | | | | | | |
| 16 | | | | | | |
| 17 | | | | | | |
| 18 | | | | | | |
| 19 | | | | | | |
| 20 | | | | | | |

Доступные timestamps на 2026-11-22: `p4-4` `2ae48f3` 16:11:53+03:00; `P5-1` `9e43ca5` 17:04:27+03:00; evidence run 17:30:15+03:00. Production flag-on = 0: P5-1 не задеплоен, P4 exit не объявлен. Поэтому sample size сейчас 0, median/p95 не вычисляются.

### 3.2. Результат

| Параметр | Значение |
| --- | --- |
| Sample size / routes | `0 / 0` на 2026-11-22 (production flag-on отсутствует) |
| median, h | N/A — waived for G1 |
| p95, h | N/A — waived for G1 |
| React baseline × 2, h | `<fill>` — не сравнивалось |
| Verdict | **waived by user decision 2026-11-22; измерение — W7c** |

## 4. WebKit keyboard-only residual acceptance

Факт: WebKit 27.2 в Playwright следует Safari-дефолту — Tab обходит только form controls, переход по ссылкам требует preference «Tab highlights each item», недоступной через Playwright. Keyboard-only обход ссылок в WebKit не измерен; axe/no-JS/CSP в WebKit — green.

| Вариант | Запись |
| --- | --- |
| Accept residual для G1 | **выбрано 2026-11-22:** «WebKit keyboard-only residual принят для G1: pilot read-only, без JS; keyboard traversal подтверждён Chromium/Firefox; реальный Safari-прогон — P5-4/G2» |
| Block G1 | не выбрано |

Решение: **accepted for G1 by user decision 2026-11-22**; residual `G1-R3`.

## 5. G1 closure record

| Условие | Статус |
| --- | --- |
| Agent evidence (axe/no-JS/SEO/XSS/CSP/TT) | green — [`p5-g1-evidence.md`](p5-g1-evidence.md) |
| G1 sign-off signature | waived 2026-11-22 (signatures not required) |
| Screen-reader smoke | **waived 2026-11-22**; residual `G1-R1`, процедура §2 для G2/P5-4 |
| Dev-velocity sample | **waived 2026-11-22**; residual `G1-R2`, измерение W7c |
| WebKit keyboard residual | **accepted for G1 2026-11-22**; residual `G1-R3` |
| **G1 declared** | **да, `closed (waiver-based)` 2026-11-22**; G2/P5-3 не начаты |
