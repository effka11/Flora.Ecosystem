# Flora — ассеты знака

Канон рисунка — `packages/flora_design/assets/flora-logo-v1.svg`: кадр 1024×1024, пластина `#0a0a0a`, растение `#a1cd87`. Рядом лежит растр того же кадра, `flora-logo-v1.png`.

Производные копии пишет `node scripts/render_flora_mobile_assets.mjs`. Исходник правки — svg в `@flora/design`; оболочки получают уже собранные файлы.

Зафиксировано: **2026-10-20**.

---

## Канон

| Файл | Роль |
|------|------|
| `packages/flora_design/assets/flora-logo-v1.svg` | Исходный знак |
| `packages/flora_design/assets/flora-logo-v1.png` | Растр того же кадра |

---

## Публичные адреса (apps/web)

Хост Social: `https://social.flora-s.net`.

| Адрес | Файл | Роль |
|-------|------|------|
| `https://social.flora-s.net/logo-mark.svg` | `apps/web/public/logo-mark.svg` | Знак без пластины, угол оболочки (`FloraLogoMark`) |
| `https://social.flora-s.net/icon.svg` | `apps/web/public/icon.svg` | Вкладка: тот же знак, более плотный кадр |
| `https://social.flora-s.net/favicon-32.png` | `apps/web/public/favicon-32.png` | PNG 32×32 |
| `https://social.flora-s.net/apple-icon.png` | `apps/web/public/apple-icon.png` | Apple touch icon 180×180 |

Файлы соглашения Next лежат в `apps/web/app/` и перекрывают вкладку поверх `public/`:

| Файл | Роль |
|------|------|
| `apps/web/app/icon.png` | Вкладка, 32×32 |
| `apps/web/app/apple-icon.png` | Apple touch icon, 180×180 |

Метаданные вкладки: `apps/web/app/layout.tsx`.

---

## Mobile

Каталог `apps/mobile/assets/images/`. Сборка читает их из `apps/mobile/app.json` и `app.config.ts`.

Иконки приложения следуют полярностям тем: Dev — тёмная (серебро на чёрном), релиз — светлая (чёрное на холсте `#f3f5f8`).

| Файл | Роль |
|------|------|
| `icon.png` | Иконка релиза: чёрное растение на холсте светлой темы `#f3f5f8` |
| `icon-dev.png` | Иконка Dev: серебряное растение на чёрном `#0a0a0a` |
| `android-icon-foreground.png`, `android-icon-foreground-dev.png` | Передний слой adaptive icon: релиз / Dev |
| `android-icon-monochrome.png` | Монохромный слой, белые чернила (система тонирует) |
| `android-icon-background.png`, `android-icon-background-dev.png` | Заливка поля: `#f3f5f8` (релиз) / `#0a0a0a` (Dev) |
| `splash-icon.png` | Splash |
| `notification-icon.png` | Иконка уведомления |
| `favicon.png` | Favicon веб-сборки Expo |

Угол меню на устройстве рисует тот же контур без пластины, строкой `FLORA_LOGO_MARK_D` в `apps/mobile/components/feed_hamburger_menu.tsx`.

Гражданский портал рисует знак прямо в `apps/gov/app/_shell/gov_shell.tsx` и эти файлы не подключает.
