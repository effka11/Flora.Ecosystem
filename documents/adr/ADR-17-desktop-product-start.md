# ADR-17 — Desktop: официальный старт разработки продукта

- Статус: `deferred/reserved by ADR-22` (Desktop product start; Desktop not developed in target rev 21)
- Дата: 2026-11-11
- Владелец: архитектор экосистемы совместно с владельцем Desktop
- Amends (частично): [`ADR-14`](ADR-14-web-single-substrate.md) (Desktop не является web-субстратом), [`ADR-16`](ADR-16-target-v14-stage1-product.md) (Desktop — продукт, не только conditional spike)
- Связанные разделы: [`next-architecture.md`](../../next-architecture.md) §0.1, §2, §7.1, §10; [`desktop-track.md`](../plan/desktop-track.md); [`architecture.md`](../../architecture.md) §1.1, §2.0

## Контекст

Desktop ранее был описан как conditional-ветка: `apps/Desktop` пуст, W6 — time-boxed спайк, продуктовый cutover — отдельное решение. Продукт официально анонсирован; разработка начата. Это меняет статус Desktop, но не делает Track B частью web-target и не отменяет архитектурные гейты.

## Решение

1. **Desktop — app product.** `apps/Desktop` — будущий продукт экосистемы (класс `app`), разработка начата. Web-target Track B не содержит.
2. **Детали — в `desktop-track.md`.** В `next-architecture.md` остаются продуктовая карточка, инварианты Track B и одна ссылка; FGT/`fgui`/`ui-driver`/adapters/canvas-ui/frame-order детали не дублируются в target.
3. **W6 — validation spike, не продуктовый cutover.** Продуктовый cutover Desktop — после named сценария, метрик W6 и отдельного решения; ADR-03/ADR-12 остаются proposed для архитектурного seam.
4. **Product card.** Назначение: нативный desktop-клиент с FGCE-поверхностью и Rust-доменом. Scope: окно/ввод/текст/a11y/FGCE/`canvas-ui`. Non-goals: замена web-UI, Mobile canvas, второй движок. Success metrics: input-to-photon, frame CPU, RSS, a11y parity, dev velocity, defect rate.
5. **Track B crates.** `libs/ui-contracts`, `libs/fgui` (`min`/`full`), `libs/fgm`, `libs/fgfx`, `libs/fgt`, `libs/a11y`; host-адаптеры `apps/_shared/{ui-driver,fgce-adapter,text-adapter,canvas-ui}`. `libs/fgui` — только session; motion/effects/a11y — отдельные крейты.
6. **Web Stage 2 не зависит от Desktop.** Desktop-волны W3/W5a/W5b1/W6 не блокируют G1/G2 web; web не импортирует Track B-крейты.

## Последствия

- Desktop получает продуктовую карточку и право на разработку, но не становится web-target.
- `next-architecture.md` сокращается: Track B-детали живут в `desktop-track.md`.
- Валидатор и workspace получают Desktop-крейты на старте W3/W5a-min; до этого они не обязаны собираться в web-workspace.
- Официальный статус Desktop не отменяет ADR-03/12: архитектурный seam и engine promotion остаются отдельными решениями.

## Пересмотр

Триггеры: изменение продукта Desktop > 30%; W6 не подтверждает сценарий; web-target начинает зависеть от Track B; второй Desktop-продукт/платформа.
