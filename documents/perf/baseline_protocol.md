# Baseline protocol — как снимать строки `baseline_capture.md`

**Статус:** операционный протокол для P0-B1/P0-B2 (**draft**: подтверждает perf/CI owner + architect; пороги и absolute — только [`budgets.md`](budgets.md)).

**Связка:** профили — [`budgets.md`](budgets.md) §Reference profiles; протокол измерений — §Measurement protocol; строки и статусы — [`baseline_capture.md`](baseline_capture.md); инструмент — [`tools/baseline`](../../tools/baseline/README.md).

## 1. Что автоматизировано, что нет

| Строка | Метрика | Инструмент | Автоматизация |
| --- | --- | --- | --- |
| 12 | SSR HTML bytes | `run_baseline.mjs` | да (raw + brotli) |
| 14 | shell→`flora-api` hop p95 | `run_baseline.mjs --profile server-ref --url <shell route>` | да (p50/p95/p99) |
| 18 | JS glue / third-party transfer | `run_baseline.mjs` (байты) + ручной подсчёт строк | частично |
| 20 | SSR TTFB p95 / 5xx / SSE reconnect | `run_baseline.mjs`; 5xx — load-окно | частично |
| 21 | SSE concurrent / reconnect / ring buffer | load runner (`server-ref`) | нет (1k соединений) |
| 1–3 | TTFB/LCP/INP/TBT | Lighthouse 12 + Playwright → `--vitals` | внешний прогон, слияние автоматическое |
| 19, 28 | crypto ops / ratchet / group fan-out | app + TS-сценарии | нет |
| 29 | DOM-to-image share export | browser + share flow | нет |
| 4–11, 13, 16, 22–27 | новые артефакты | — | `N/A (new artifact)` до своей волны |

Правило: если инструмент не может измерить строку честно, строка остаётся пустой и **не** закрывается подстановкой локального числа.

## 2. Предусловия прогона

1. Зафиксирован **baseline commit** (P0-B1): `git rev-parse HEAD` → в `--commit`.
2. Сервисы подняты: shell + `flora-api` + PostgreSQL (`flora_core`) + Redis; данные засеяны под сценарии `feed`/`messages`/`profile`.
3. Браузер-раннер доступен (Chromium stable + Lighthouse 12 для `web-ci`); для `web-mobile-low-end` — реальное устройство.
4. Cold cache: отдельный профиль/запуск, без прогрева CDN; warm cache — отдельный прогон.
5. CPU throttling: `4×` только для `web-mobile-low-end` (DevTools); для `web-ci` — нет.

## 3. Порядок прогона

1. `node tools/baseline/run_baseline.mjs --self-test` — контрольная проверка инструмента (loopback, без сети).
2. web-строки: `--profile web-ci --url <page>` → `artifacts/baseline/` (cold), затем warm-прогон в отдельный `--out`.
3. `server-ref`: `--profile server-ref --url <shell route> --sse-url <sse route> --runs 10000`.
4. Vitals: внешний Lighthouse/Playwright → JSON → `--vitals <file>` (формат — [`README`](../../tools/baseline/README.md)).
5. Каждый прогон даёт `manifest.json` с sha256; хеш переносится в колонку `Report hash` файла `baseline_capture.md`.

Параметры протокола: warmup 5, measurement 30 (кроме `server-ref`: p95 по 10k запросов), отчёт p50/p95/p99.

## 4. Внешний vitals-runner (контракт)

Инструмент принимает JSON:

```json
{ "profile": "web-ci", "scenario": "feed", "ttfb_ms": 210, "lcp_ms": 1900,
  "inp_ms": 120, "tbt_ms": 180, "cls": 0.02, "runner": "lighthouse 12 / playwright", "commit": "<sha>" }
```

Требования: `profile` и `scenario` обязательны; минимум одна метрика из `ttfb_ms`/`lcp_ms`/`inp_ms`/`tbt_ms`/`cls`. Дополнительные ключи сохраняются.

**Как получить JSON (без изменения lockfile):**

1. `node tools/baseline/vitals/collect_vitals.mjs --print-flags --profile <id>` — печатает `npx lighthouse …` с нужными form factor/throttling.
2. Выполнить эту команду → `lighthouse-<profile>.json`.
3. `node tools/baseline/vitals/collect_vitals.mjs --from-lighthouse <report.json> --profile <id> --scenario <feed|messages|profile> --out vitals-<id>-<scenario>.json`.
4. Передать файл в `run_baseline.mjs --vitals`.

Ограничения: Lighthouse — только Chromium (`web-ci`, `web-mobile`, `web-mobile-low-end`); `web-webkit` и серверные профили адаптер отклоняет. Версия Lighthouse записывается в отчёт (`runner`).

**INP (interaction trace).** Lab-прогон Lighthouse INP обычно не даёт. Альтернатива — `collect_inp.mjs` (Playwright): скриптовое взаимодействие (click → scroll → Tab), сбор `PerformanceEventTiming`/`longtask`/LCP/layout-shift, медиана по `--runs`:

```sh
npm --prefix tools/baseline/vitals install --no-save --no-package-lock playwright
(cd tools/baseline/vitals && npx playwright install --with-deps chromium)
node tools/baseline/vitals/collect_inp.mjs --url <page> --profile <id> --scenario <name> --runs 3 --out vitals-inp.json
```

`--vitals` в `run_baseline.mjs` **повторяемый**: Lighthouse-файл даёт ttfb/lcp/tbt/cls, INP-трейс — `inp_ms`; при слиянии побеждает последнее не-`null` значение, оба источника пишутся в отчёт (`checks.vitals_external.sources`). INP здесь — lab-прокси (p98 худших длительностей по interaction), не field-данные.

Закрепление Lighthouse/Playwright в devDependencies остаётся решением perf/CI, но оно **не блокирует** замер: путь через `npx`/`--no-save` не меняет lockfile. Synthetic-выход (`--dry-run`, `"synthetic": true`) в `baseline_capture.md` не переносится.

## 5. `time-to-change` — определение метрики (draft, P0-B2)

| Параметр | Значение |
| --- | --- |
| Task class | изменение одного committed route (UI + связанный client-domain код), без миграции схемы |
| Sample | ≥ 20 задач Tier 1, ≥ 5 разных route; каждая — с датой первого commit и датой flag-on в production |
| Protocol | time-to-change = (flag-on в production) − (первый commit по задаче); отчёт median + p95 |
| Источник данных | git history + release/flag log; ручной сбор, owner perf/CI |
| Гейт | `W7c`: time-to-change ≤ baseline × 1.10 (`implementation_plan.md` P6-5) |

Defect/regression baseline: число P1/P2 дефектов на релиз для committed route list + регрессии, атрибутированные миграции; окно — последние 3 релиза до снятия baseline.

**Заполнить:** подтверждение определения (perf/CI + architect); фактические значения.

## 6. Заполнение `baseline_capture.md`

- Одна строка файла = один отчёт по одному профилю.
- Обязательны: commit, профиль, версия браузера/OS, CPU throttling, дата, автор, `Report hash` (sha256 из `manifest.json`).
- `Baseline` заполняется **после** прогона; до этого строка остаётся пустой (или `N/A (new artifact)`).
- Подпись (P0-B5) ставится только после заполнения строк 1–29.

## 7. Human-only

- Подпись baseline (perf/CI + architect + security) — P0-B5.
- Absolute-числа строк 12/13/27 — P0-B4 (web lead).
- Прогон на реальном устройстве (`web-mobile-low-end`) и в device lab — perf/CI + web.
- Restore drill и canary — P3-G (см. [`key_backup_rpo_draft.md`](../security/key_backup_rpo_draft.md)).
