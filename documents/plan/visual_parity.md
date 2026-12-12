# Visual parity — web / Gov / mobile (ADR-29, 2026-12-12)

**Статус:** `open`. Матрица заполняется на каждом cutover-срезе; подписи не требуются (user decision 2026-12-09), evidence — обязателен. Нормативная привязка — [`ADR-29`](../adr/adr_29_client_end_state.md), [`implementation_plan.md`](implementation_plan.md) §18.

**Два разных гейта.** `visual_parity` — скриншоты и поведение экрана (blocker/major/minor, см. рубрику). `trellis:conformance` — геометрия рёбер по [`client_trellis.md`](../design/client_trellis.md) (0 mismatches). Гейты не подменяют друг друга: экран может быть визуально похож и нарушать сетку, и наоборот.

## 1. Reference и baseline

| Surface | Reference (TS) | Baseline commit | Recorded by |
| --- | --- | --- | --- |
| Web (`apps/web`, 22 page-файла) | Next.js TS-сборка | `pending: git rev-parse HEAD` на freeze первого cutover-среза | perf/CI + web lead |
| Gov (`apps/gov`, 10 page-файлов) | Next.js TS-сборка | `pending: git rev-parse HEAD` на freeze W8-среза | perf/CI + web lead |
| Mobile (`apps/mobile`, 47 файлов) | Expo/RN TS-сборка | `pending: git rev-parse HEAD` на freeze W9c-среза | perf/CI + mobile lead |

Baseline commit записывается хешем и датой в evidence до cutover соответствующего среза; после cutover reference-сборка не меняется. Хеш не выдумывается: до freeze в ячейке стоит `pending`, после — фактический `rev-parse HEAD`.

## 2. Harness

| Surface | Инструмент | Артефакты |
| --- | --- | --- |
| Web / Gov | Playwright: screenshot + DOM snapshot; фиксированные viewport/DPR/locale/theme; reduced motion и zoom — через emulation | `artifacts/visual-parity/<slice>/<route>/<state>-<viewport>-<theme>-<locale>.png` + JSON-отчёт |
| Mobile | Android: `adb`/emulator screenshot; iOS: XCUITest/simulator screenshot (smoke, вне screenshot-gate до device lab) | `artifacts/visual-parity/<slice>/<screen>/<state>-<scale>.png` |
| Сборка reference | TS-сборка на baseline commit; сборка target — на cutover-срезе | команды и хеши — в строке матрицы |

Owner: web lead (web/Gov), mobile lead (mobile), perf/CI (reference-сборка и baseline). Проверка — независимый reviewer по скриншотам и матрице; evidence прикладывается к строке.

## 3. Состояния и применимость

`R` — обязательно; `N/A` — явно не применимо к маршруту (пишется в матрице, не пропуском).

| Состояние | Web/Gov | Mobile | Примечание |
| --- | --- | --- | --- |
| default | R | R | базовый рендер |
| loading/skeleton | R | R | если у маршрута есть асинхронная загрузка |
| empty | R | R | списки/поиск/уведомления |
| error (page-level) | R | R | недоступность/500 |
| form validation | R для форм | R для форм | field errors + summary |
| server error (form submit) | R для форм | R для форм | ошибка ответа, сохранение ввода |
| disabled/pending | R для форм | R для форм | кнопки/поля в отправке |
| focus-visible | R | R | keyboard/switch access |
| overflow / long text | R | R | длинные имена, bio, сообщения |
| 200% zoom / font scale | R | R | web — zoom; mobile — font scale 200% |
| reduced motion | R | R | нет анимаций, влияющих на layout |
| offline / network failure | R | R | баннер/retry, без потери ввода |
| RTL | R | R | ar; layout не ломается |
| no-JS | R где применимо | N/A | Gov/public/SSR routes; authenticated — по политике маршрута |

**Темы:** `light`, `dark`, `flora` — для маршрутов, где тема существует в TS-версии; если темы нет — `N/A`. Список тем фиксируется по `apps/web/lib/flora_theme.ts` и design-токенам; новые темы не вводятся.

**Локали:** reference-скриншоты — `ru` (единственная локаль TS-сборки). `en` и `ar` проверяются против layout/токенов/типографики и a11y, а не против TS-скриншота; для них фиксируется отсутствие обрезки, переполнения и RTL-поломок.

**Вьюпорты:** web — 360×780, 768, 1280; mobile screenshot parity — SM-S931B (Android); mobile conformance — SM-S931B 360×780, 320-wide, tablet 800-wide, font scale 100%/200%. iOS — smoke на симуляторе перед `W9d` (owner mobile lead), в screenshot-gate не входит до появления device lab.

## 4. Рубрика

| Severity | Определение | Допуск |
| --- | --- | --- |
| blocker | Маршрут/экран отсутствует, основной flow сломан, состояние не отображается, данные не загружаются | 0 |
| major | Видимое расхождение геометрии/типографики/токенов, сломанный RTL или overflow, неверный компонент, потерянное состояние формы | 0 |
| minor | Оптический сдвиг ≤2 px, не влияющий на чтение/клик; косметический отступ текста | owner/date в матрице |

## 5. Матрица

Колонки: маршрут/экран, surface, применимые состояния (из §3), data-plane (fixture/live/SSE/media), результат, evidence, отклонения (severity, owner/date).

| Route / screen | Surface | Состояния | Data-plane | Результат | Evidence | Отклонения |
| --- | --- | --- | --- | --- | --- | --- |
| — (заполняется на cutover-срезе) | — | — | — | — | — | — |

## 6. Gate

- `visual_parity`: 0 blockers/majors; minors записаны с owner/date. `trellis:conformance`: 0 edge mismatches — отдельный гейт.
- Data-plane parity: маршрут не закрывается, если его источник данных (SSR/SSE/media/upload/draft) не проверен; «экран отрисован на фикстуре» — недостаточно для live-маршрута.
- Входит в `W7b2a1`, `W7b2a2`, `W8`, `P7-3b` (M1), `P7-4b` (M2), `W9d`; `W7c`/`W9e` не закрываются без закрытой матрицы.
- Проверка на каждом cutover-срезе; регрессия паритета — gate, не residual.
