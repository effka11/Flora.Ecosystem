# Mobile shell visual parity — audit matrix (182p)

**Статус:** рабочий документ волн паритета 182. Read-only аудит: код, layout и строки не изменены; записан только этот файл.
**Цель:** для каждого из 23 mobile surface зафиксировать эталон `apps/mobile` (TS/Expo), его геометрию в клетках, компоненты, движения, fixture-состав и текущий разрыв native debug-shell, чтобы волна паритета шла по фактам, а не по памяти.

Источники правды этого документа:

- эталон — `apps/mobile` (TS/Expo), метрики — `apps/mobile/lib/theme.ts`, `components/tab_screen_search_header.tsx`, `components/tab_screen_header.tsx`, `components/chrome/*`, `components/tabbar/tab_bar_nav_icons.tsx`, `components/flora_tab_bar_background.tsx`, `components/tab_route_transition.tsx`, `lib/energetic_settle.ts`, `lib/chat_push_transition.ts`, `apps/mobile/lib/flora_theme.ts`, `packages/flora_client_core/src/display/flora_theme_tokens.ts`;
- поверхности — `design/layout/surfaces.json` (`platform: mobile`), геометрия — `design/layout/mobile/*.json`;
- текущий shell — `apps/mobile/android/app/src/debug/java/social/flora/mobile/shell/*.kt` и строки `apps/mobile/android/app/src/debug/res/values-ru/strings.xml`;
- решение о паритете и состав 182a — `documents/plan/implementation_plan.md`, Directive 2026-12-14 и Wave 182.

## 0. Как читать матрицу

### 0.1. Клетки

- Fine cell `k = 5 dp` (`FloraShellGrid.FINE_DP`, `FLORA_GRID_FINE_PX`).
- Primary grid `15 dp = 3 fine cells`; frame mobile — `72 × 156` cells (`design/layout/mobile/*.json`), то есть `360 × 780 dp` при `s = 1`.
- Trellis-координата `top`/`h` в клетках переводится в dp умножением на 5; ниже везде формат `клетки (dp)`.
- `top_bar` любого surface — `0..17` клеток = `0..85 dp` (`FloraShellGrid.TOP_BAR_*`).

### 0.2. Колонки строки surface

| Поле | Что фиксирует |
| --- | --- |
| Source | экран + ключевые компоненты + theme/constants, репо-относительные пути |
| Header | тип (search header, back header, custom thread header, form, none) и точные строки источника |
| Structure | строки в клетках и dp: header/top row, search/chips/tabs, list/cards, composer/buttons, bottom tab bar; рядом — фактические метрики источника |
| Components | аватары, карточки, границы/радиусы, цвета/токены, типографика, бейджи |
| Motion | какие анимации источника применимы и с какими константами (легенда §0.4) |
| Fixture | 3–6 репрезентативных строк/элементов; точные строки источника, где они есть |
| Shell gap | что реально рисует текущий `FloraShell*Screen.kt` |
| Wave notes | какой chrome 182a использовать и какие боксы layout менять |

`Layout change` в сводной таблице: `yes` — `design/layout/mobile/<surface>.json` придётся переобъявить в волне (высоты/позиции не описывают структуру источника); `no` — источник рендерится внутри объявленных боксов.

### 0.3. Палитра (тема `dark`, канон)

| Токен | Значение | Алиас в UI |
| --- | --- | --- |
| `bg` | `#0a0a0a` | `floraColors.bg` |
| `whiteTemplate` | `#dde2e8` | `floraColors.whiteTemplate`, `text`, `grayLight`, `accent`, `greenLight` |
| `textSecondary` | `#b3b7bc` | `floraColors.textSecondary` |
| `gray` | `#979a9e` | `floraColors.gray`, `textMuted` |
| `greenDark` | `#303132` | `floraColors.greenDark`, `accentDark`; рамка поиска и compose-pill |
| `reserveHoverSurface` | `#1b1b1c` | `floraColors.surface` |
| `grayDivider` | `#1e1e1f` | `floraColors.border` |
| `signal` | `#ff9688` | `floraColors.signal`, ошибки |
| `signalSolid` | `#e8382c` | диагональ blocked-аккаунта |
| hairline | `whiteTemplate` 8 % | `floraColors.hairline` |
| overlay(a) | `whiteTemplate` с alpha `a` | `floraColors.overlay(a)`; ряды — `0.04`, непрочитанное — `0.06`, hover — `0.08` |

Тема shell `FloraShellTheme.kt` уже содержит `#0A0A0A`, `#DDE2E8`, `#B3B7BC`, `#FF9688`; отсутствуют `gray`, `greenDark`, `surface`, `border`, `hairline`, `overlay()`.

### 0.4. Легенда движений

| Код | Движение источника | Константы |
| --- | --- | --- |
| `TAB` | cover → reveal при смене таба | overlay 1 → delay `20 ms` → fade `450 ms` (`ENERGETIC_OPEN_MS = 150 × 3`), `cubic-bezier(0.33, 1, 0.2, 1)` |
| `SRCH` | search overlay поверх title-row, chips ↔ tags | `SEARCH_CHROME_MS = round(150 × 4 / 3) = 200 ms`, тот же bezier |
| `CHIP` | underline/иконка следуют pager `scrollX`; полоса чипов с pan + decay | индикатор `2 dp`, `r999`, base width `120` через `scaleX`; strip — `ENERGETIC_OPEN` settle `150…450 ms` |
| `STRIP` | краевые fade полосы вкладок (settings, people) | `FloraTabStripEdgeFades`, прячутся вместе с `cover` search |
| `PRESS` | нажатие | alpha `0.72`; строки списков — fill `overlay(0.04)` |
| `ROUTE` | push/pop secondary | fade `180 ms`, `gestureEnabled` |
| `CHAT` | push чата | `450 ms`, parallax `0.3`, dim `0.32`, tab bar hidden; exit — зеркально |
| `COMPOSE` | push compose | та же хореография, что `CHAT` (`armComposePushEnter`, `composePushProgress`) |
| `DRAWER` | гамбургер-меню | слот слева, ширина `min(20 × grid, 0.78 × window)` (300 dp при `s = 1`), scrim, `settleEnergetic` |
| `AUTH` | панель auth-режимов | exit `150 ms` `cubic-bezier(0.4, 0, 1, 1)`, enter `850 ms` `cubic-bezier(0.22, 1, 0.36, 1)`, сдвиг `26 / 22 dp`; underline поля `180 ms`; busy-спиннер `700 ms linear` |
| `SPIN` | загрузка | `ActivityIndicator` цвета акцента + текст `Загрузка …` |
| `NONE` | только `PRESS` | — |

Skeleton-компонента в источнике нет: загрузка списков — `ActivityIndicator` + текстовый hint. Пункт «skeleton» в 182a — новый primitive для shell, а не перенос источника.

### 0.5. Общий chrome (действует на все строки)

- **TabScreenSearchHeader** (`components/tab_screen_search_header.tsx`): `chromeRow` `minHeight 45 dp`; leading `menu-outline 24` в слоте `45 × 45`; title `22 / 28`, weight `300`, tracking `0.88`, цвет `whiteTemplate`; trailing — `create` (`add 24`, accent), `save` (`checkmark 26`, accent), `discard` (`close-outline 28`, gray); search layer — absolute fill, `opacity p`, `searchBox` `minHeight 45 dp`, `border 1 greenDark`, `r12`, padding `0 14`, icon `search-outline 20`, input `15 / 300 / 0.45`, clear — `add 24` accent, повёрнутый на `45°`, в слоте `28 × 28`.
- **TabScreenHeader** (`components/tab_screen_header.tsx`): shell `paddingTop insets.top + 15`, `paddingBottom 0` при swap, gap `5`, `borderBottom 1` = `overlay(0.08)`; ряд под шапкой — `TabScreenSearchSwap`, `minHeight 35 dp` (`floraTabFilter.triggerHeight = 2 × 15 + 5`).
- **Chip strip** (`components/chrome/flora_tab_label.tsx`): `tabButton` `height 35`, `r999`, padding `0 24`; label `15 / 300 / 0.45`, lineHeight `15`; активный — accent, неактивный — gray; подчёркивание `2 dp`, accent.
- **Bottom tab bar** (`components/tabbar/tab_bar_nav_icons.tsx`, `components/flora_tab_bar_background.tsx`, `lib/theme.ts`): absolute, `height 49 + 2 × 5 = 59 dp` + bottom inset; фон `bg` + hairline `1 dp`; 5 вкладок `Лента`, `Музыка`, `Сообщения`, `Уведомления`, `Профиль`; иконки path из TS, размер `24` (музыка `0.9 × 24`), accent/gray; бейдж `14 dp`, `r7`, `signal`, текст `9 / 700`, offset `top -3`, `right -8`; контент списков получает `paddingBottom = 59 + inset + 15`.
- **Drawer** (`components/feed_hamburger_menu.tsx`): слот слева, логотип `FLORA`, пункты `Люди`, `Сообщества`, `Настройки`, `Помощь проекту`; scrim.
- **Avatar** (`components/flora_avatar.tsx`): дефолт `3 × 15 = 45 dp`, инициалы `size × 0.36`, кольцо blocked — диагональ `signalSolid`.

## 1. Сводная таблица

Порядок: приоритет → surface. `§` — номер раздела ниже (порядок `design/layout/surfaces.json`).

| § | Surface | Приоритет | Layout change | Motion set |
| --- | --- | --- | --- | --- |
| 6 | `feed` | P1 core tab | yes | SRCH, CHIP, TAB, COMPOSE, PRESS, DRAWER |
| 9 | `messages` | P1 core tab | yes | SRCH, CHIP, CHAT, PRESS, DRAWER |
| 11 | `music` | P1 core tab | yes | SRCH, CHIP, TAB, PRESS, DRAWER |
| 17 | `notifications` | P1 core tab | yes | SRCH, TAB, PRESS, DRAWER |
| 19 | `profile` | P1 core tab | yes | TAB, ROUTE, PRESS, DRAWER |
| 1 | `communities` | P2 hub | yes | SRCH, CHIP, TAB, ROUTE, PRESS, DRAWER |
| 2 | `community` | P2 hub | yes | ROUTE, PRESS |
| 5 | `contribute` | P2 hub | yes | CHIP, TAB, PRESS, ROUTE |
| 18 | `people` | P2 hub | yes | SRCH, CHIP, TAB, STRIP, ROUTE, PRESS |
| 22 | `settings` | P2 hub | yes | CHIP, TAB, STRIP, PRESS |
| 3 | `community_settings` | P3 detail/auth | no | ROUTE, PRESS, SPIN |
| 4 | `complete_profile` | P3 detail/auth | yes | AUTH, PRESS, SPIN |
| 7 | `feed_compose` | P3 detail/auth | yes | COMPOSE, PRESS |
| 8 | `login` | P3 detail/auth | yes | AUTH, PRESS, SPIN |
| 10 | `messages_thread` | P3 detail/auth | yes | CHAT, PRESS, SPIN |
| 12 | `music_artist` | P3 detail/auth | yes | ROUTE, PRESS, SPIN |
| 13 | `music_genre` | P3 detail/auth | yes | ROUTE, PRESS, SPIN |
| 14 | `music_playlist` | P3 detail/auth | yes | ROUTE, PRESS, SPIN |
| 15 | `music_subgenre` | P3 detail/auth | yes | ROUTE, PRESS, SPIN |
| 16 | `not_found` | P3 detail/auth | no | ROUTE, PRESS |
| 20 | `profile_username` | P3 detail/auth | yes | ROUTE, PRESS |
| 21 | `register` | P3 detail/auth | yes | AUTH, PRESS, SPIN |
| 23 | `upgrade_required` | P3 detail/auth | no | ROUTE, PRESS |

Итого 23 строки surface; P1 — 5, P2 — 5, P3 — 13.

## 2. P1 — core tabs

### §6. `feed`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/feed/index.tsx`; `apps/mobile/components/feed/feed_post_list.tsx`; `apps/mobile/components/post_card.tsx`; `apps/mobile/components/tab_screen_header.tsx`; `apps/mobile/components/tab_screen_search_header.tsx`; `apps/mobile/components/chrome/flora_tab_label.tsx`; `apps/mobile/lib/theme.ts` |
| Header | Search header. Title `Лента`; placeholder `Поиск в ленте`; create `Создать пост`; чипы поиска `Общий поиск`, `Точный поиск`; подвкладки `Рекомендации`, `Подписки` |
| Structure | `top_bar` 0..17 (0..85 dp); `search` 22..37 (110..185 dp); `tabs` 40..52 (200..260 dp); `empty` 55..79 (275..395 dp) — по layout. Источник: title-row `45`, gap `5`, чипы `35`, hairline `1` → шапка `101 dp + insets.top`; search — overlay внутри title-row (`45 dp`), а не отдельная строка; список начинается сразу под шапкой (`contentPaddingTop = headerHeightPx`) |
| Components | Карточка: avatar `45`, padding `15 / 30 / 30+2`, колонка gap `15 + 5`, ник `15/300/0.45` line `15` (paint `20`), текст `15 / 1.7`, right inset `+10`, иконки действий `18`, слот счётчика `40`, ряд действий `marginTop 20`; hairline `overlay(0.06)`; new-posts banner `r999`, border `overlay(0.28)`, fill `overlay(0.12)`, текст `13/300/0.39` |
| Motion | `SRCH` (200 ms), `CHIP` (underline от `scrollX`, полоса `floraTabChrome`), `TAB` (cover/reveal 20/450), `COMPOSE` (push в compose), `PRESS`, `DRAWER` |
| Fixture | 3–4 поста: avatar, `displayName`, `@username`, `N мин`/`N ч`/`N д` (`сейчас`, `мин`, `ч`, `д` — точные метки `formatRelativeTime`), текст, `0` в слотах; состояния пустоты `Лента пуста`, `Пока нет постов в подписках.`, `Ничего не найдено`; баннер `Новые посты — нажмите, чтобы обновить` |
| Shell gap | `FloraShellFeedScreen.kt` рисует `OutlinedTextField` высотой `75 dp`, две равные Material-подписи и один empty-текст. Нет карточек, аватаров, меню, «+», подчёркивания вкладок, баннера и нижнего tab bar |
| Wave notes | `FloraSurfaceHeader` (menu, title, search overlay, create) + `FloraTabBar`; боксы: `top_bar` остаётся 17, `search` переобъявить под полосу чипов `7` клеток, `tabs` — под ряд подвкладок `7` клеток (или объединить оба в 14), `empty` — viewport списка до `156` |

### §9. `messages`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/messages/index.tsx`; `apps/mobile/components/messages/conversation_list_row.tsx`; `group_conversation_list_row.tsx`; `messages_chat_folders.tsx`; `conversation_more_menu.tsx`; `apps/mobile/components/tab_screen_header.tsx`; `apps/mobile/lib/messages_tab_bar.ts`; `apps/mobile/lib/theme.ts` |
| Header | Search header + selection chrome. Title `Сообщения`; placeholder `Поиск чатов и сообщений`; create `Создать папку или группу`; чипы `Общий поиск`, `Точный поиск`; режим выделения — `Отменить выбор`, счётчик, `Действия с выбранными` |
| Structure | `top_bar` 0..17; `search` 22..37 (110..185); `sort` 40..52 (200..260); `empty` 55..79 (275..395). Источник: шапка `101 dp + inset` (≈ `20` клеток + inset); строка `idle`: dropdown `Последние` + иконки папок `18`, высота `35` (`7` клеток); строка чата ≈ `102` (`высота 45 + padding 29 + 28`); список под шапкой; папки — `all` + до 3 пользовательских + `Архив` (`archive-outline`) |
| Components | Строка чата: avatar `45` + online-dot, ник `15/300/0.45` line `20`, превью `15` gray (префикс `Вы: `), hairline `overlay(0.06)`, unread badge `min 20`, `r11`, `signal`, текст `9/700`; выбранная строка — `overlay(0.12)`; icon-btn слота `45`; бейдж непрочитанных в tab bar |
| Motion | `SRCH`, `CHIP` (папки/иконки от `scrollX`), `CHAT` (row → thread), `PRESS`, `DRAWER`; в треде tab bar скрыт (`floraTabBarHiddenStyle`, `pointerEvents: none`) |
| Fixture | 3–4 строки: avatar, имя, `Вы: …` или текст превью, время, `99+` в бейдже; папки `Все`, `Архив`; пустота `Пока нет переписок. Найдите человека во вкладке «Люди».`, `Пока нет переписок в архиве.`, `В этой папке пока нет чатов. Добавьте их при создании папки.`, `Ничего не найдено. Измените запрос в поиске.`; загрузка `Загрузка чатов…` |
| Shell gap | `FloraShellMessagesScreen.kt` рисует inert-«поиск» (иконка + текст в рамке), строку `Последние` с шевроном и empty-текст. Нет строк списка, бейджей, папок, режима выделения и настоящего поля ввода |
| Wave notes | `FloraSurfaceHeader` + `FloraTabBar`; боксы: `search` → полоса папок/чипов `7`, `sort` → `7` под сортировку и create, `empty` → список; `top_bar` принимает header с selection-режимом |

### §11. `music`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/music/index.tsx`; `apps/mobile/components/music/music_sections.tsx`; `music_track_row.tsx`; `music_tab_bar.tsx`; `apps/mobile/components/music_mini_player.tsx`; `apps/mobile/lib/theme.ts` |
| Header | Search header. Title `Музыка`; placeholder `Поиск по музыке`; create `Добавить трек`; чипы `Общий поиск`, `Точный поиск`; подвкладки `Рекомендации`, `Моя музыка` |
| Structure | `top_bar` 0..17; `search` 22..37; `tabs` 40..52; `empty` 55..79. Источник: шапка `101 dp + inset`, чипы `35`; вкладка `Рекомендации` = `MusicFlowCard` (`padding 15`, `r18`) + `Жанры`; вкладка `Моя музыка` = `Плейлисты` + `Моя музыка`; строки треков `min 64` |
| Components | Flow-карточка: art `54`, `r18`, accent fill, `sparkles 26`; title `19/300/0.57`; subtitle `13/300/0.39`; round play `44`, accent; genre card `132 × 86`, `r18`, surface, border `overlay(0.08)`; playlist card `132 × 150`, cover `78`, `r16`; track row: cover `42`, `r12`, title `15`, artist `12/0.36`, duration `12`; section title `18/300/0.54` |
| Motion | `SRCH`, `CHIP`, `TAB`, `PRESS`, `DRAWER` |
| Fixture | `Рекомендации`: flow `Мой поток` / `Бесконечная волна рекомендаций`, 2 жанра (`Жанры`); `Моя музыка`: 2 плейлиста (`Создать`, `N тр.`) + 3 строки трека (title, artist, `M:SS`) под заголовком `Моя музыка`; пустота `Треков пока нет.`, поиск `Ничего не найдено.`, загрузка `Загрузка музыки…`, поиск-загрузка `Поиск треков…`, ошибка поиска `Не удалось выполнить поиск.` |
| Shell gap | `FloraShellMusicScreen.kt` — поле ввода, две Material-подписи и empty-текст. Нет карточек, каруселей, строк треков и mini-player |
| Wave notes | `FloraSurfaceHeader` + `FloraTabBar`; боксы: `search`/`tabs` → полосы чипов по `7`, `empty` → скроллящийся контент; mini-player — отдельный overlay над tab bar (вне box-геометрии) |

### §17. `notifications`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/notifications/index.tsx`; `apps/mobile/components/notifications/notification_row.tsx`; `notification_category_picker.tsx`; `notifications_clear_modal.tsx`; `apps/mobile/lib/format_notification_time_ago_ru.ts` |
| Header | Search header + custom idle. Title `Уведомления`; placeholder `Поиск по уведомлениям`; чипы `Общий поиск`, `Точный поиск`; фильтр-дропдаун `Все` / `Социальные` / `От разработчика`; действие `Очистить` |
| Structure | `top_bar` 0..17; `search` 22..37 (110..185); `tabs` 40..52 (200..260); `empty` 55..79 (275..395). Источник: шапка `101 dp + inset` (≈ `20` клеток + inset); ряд фильтра `35` (`7` клеток; trigger + `chevron-down 16` + `Очистить` с `close 16`); список |
| Components | Строка: icon-wrap `45`, `r22.5`, фон по типу (`rgba(249, 24, 128, 0.15)` + `#f91880` для like; `accentGreenOverlay20` + accent для reply/follow/app_update; `rgba(29, 155, 240, 0.15)` + `#1d9bf0` для developer); текст `15/300/0.45` line `20`, unread — weight `500` + fill `overlay(0.06)`, время `15` gray (`сейчас`, `N мин назад`, `N ч назад`, `вчера`, `N д назад`, дата); hairline `overlay(0.06)` |
| Motion | `SRCH`, `TAB`, `PRESS`, `DRAWER`; меню фильтра — dropdown overlay |
| Fixture | 3–4 строки с текстами-событиями и временем; пустота `Пока нет уведомлений. Здесь появятся лайки, комментарии и другие события.`, `Пока нет социальных уведомлений. Подпишитесь на людей во вкладке «Люди».`, `Пока нет уведомлений от разработчика. Здесь будут новости и обновления Flora.`, `Ничего не найдено. Измените запрос в поиске.`; загрузка `Загрузка уведомлений…` |
| Shell gap | `FloraShellNotificationsScreen.kt` превращает фильтр в три равные Material-вкладки и не рисует ни `Очистить`, ни строк. Источник — дропдаун, не табы |
| Wave notes | `FloraSurfaceHeader` + `FloraTabBar`; боксы: `search` → чипы `7`, `tabs` → строка фильтра `7`, `empty` → список; dropdown — тот же overlay-примитив, что меню гамбургера |

### §19. `profile`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/profile/index.tsx`; `apps/mobile/components/profile/profile_card_header.tsx`; `profile_card_actions.tsx`; `profile_card_status.tsx`; `apps/mobile/components/post_card.tsx`; `apps/mobile/lib/theme.ts` |
| Header | Нет bar-шапки: экран начинается с `paddingTop insets.top` и карточки профиля в `ListHeaderComponent`. Строки: имя/`@username`, `<N> подписчиков · <M> подписок`, `Редактировать профиль` |
| Structure | `top_bar` 0..17; `header` 22..50 (110..250 dp); `heading` 53..65 (265..325); `empty` 68..92 (340..460). Источник: карточка ≈ `15 + 60 + (98 + 5 + 33 + 27 + 55 + 15) + 15 ≈ 323 dp`: cover `105` (`7 × grid`, `r12`, `accentDark`, absolute), avatar `98` (`6 × grid + 2 × 4`), border `4` цвет `bg`, ring-nudge `-4 dp` сверху, name `20/300/0.6`, username `15/300/0.45`, stats `14/0.42`; блок «Посты» — список карточек поста |
| Components | Online-dot на аватаре; details-кнопка `40 × 40` (`8 × fine`), border `rgba(250,250,250,0.12)`, `chatbox-outline`; own-action — `Редактировать профиль` (`40 dp`, border `overlay(0.4)`, `r10`, accent); статус на карточке отключён (`SHOW_PROFILE_STATUS = false`) |
| Motion | `TAB` (возврат на вкладку), `ROUTE` (в настройки), `PRESS`, `DRAWER`; обновление — pull-to-refresh |
| Fixture | Fallback-имя `Профиль`, `@username` (`username` — точный fallback источника), `0 подписчиков · 0 подписок`, 3 поста; пустота `Пока нет постов.`, ошибка `Не удалось загрузить посты.` |
| Shell gap | `FloraShellProfileScreen.kt` — рамка `140 dp` с Material-персоной, `0 подписчиков · 0 подписок`, disabled `Редактировать профиль`, `Посты`, empty-текст; bar `Профиль`. Нет cover, 98 dp аватара с кольцом, `@username`, online-dot, details-кнопки и постов; заголовка `Посты` в источнике нет |
| Wave notes | `FloraSurfaceHeader` не нужен как bar: волна либо убирает `top_bar` и переобъявляет layout без него, либо оставляет невидимый `top_bar`-хост для conformance (решение §25.2); `header` растянуть до `~60` клеток, `heading` + `empty` — список |

## 3. P2 — hubs

### §1. `communities`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/communities/index.tsx`; `apps/mobile/components/flora_avatar.tsx`; `apps/mobile/components/communities/create_community_sheet.tsx`; `apps/mobile/components/tab_screen_header.tsx`; `apps/mobile/components/chrome/flora_tab_label.tsx`; `apps/mobile/lib/theme.ts` |
| Header | Search header. Title `Сообщества`; placeholder `Поиск по названию или ссылке`; create `Создать сообщество`; чипы `Общий поиск`, `Точный поиск`; подвкладки `Рекомендации`, `Подписки` |
| Structure | `top_bar` 0..17; `search` 22..37; `tabs` 40..52; `empty` 55..79. Источник: шапка `101 dp + inset`, чипы `35` (`7` клеток), список |
| Components | Строка: avatar `45`, name `15/300/0.45` line `20`, `<N> участников` `15` gray (toLocaleString `ru-RU`), hairline `overlay(0.06)`, action icon-btn `34`, `r17`, fill `overlay(0.08)`, `person-add-outline`/`person-remove-outline 18` accent; loading `Загрузка сообществ…`; create sheet |
| Motion | `SRCH`, `CHIP`, `TAB`, `ROUTE`, `PRESS`, `DRAWER` |
| Fixture | 3 строки (название + `N участников` + join/leave), owner-строка без действия; пустота `Пока нет рекомендаций. Загляните позже или создайте своё через кнопку «+».`, `Пока нет подписок на сообщества. Найдите интересные во вкладке «Рекомендации».`, `Ничего не найдено. Измените запрос в поиске.` |
| Shell gap | `FloraShellCommunitiesScreen.kt` — `OutlinedTextField` на `75 dp`, две равные Material-подписи и empty-текст; нет строк, аватаров, join/leave и create |
| Wave notes | `FloraSurfaceHeader` + `FloraTabBar`; `search`/`tabs` → полосы `7`, `empty` → список; create sheet — отдельный overlay |

### §2. `community`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/communities/[slug].tsx`; `apps/mobile/components/communities/community_card_header.tsx`; `community_card_actions.tsx`; `apps/mobile/components/post_card.tsx`; `apps/mobile/lib/theme.ts` |
| Header | Нет bar: `paddingTop insets.top` + карточка сообщества в заголовке списка. Строки: имя, private-badge `Закрытое`, `<N> участников`, действия `Сделать пост` / `Настройки` (Owner), `Отписаться` (Member), `Подписаться` (гость) |
| Structure | `top_bar` 0..17; `header` 22..50 (110..250); `heading` 53..65; `empty` 68..92. Источник: cover `105`, avatar `98`, info `marginTop 60`, name `20/300/0.6`, stats `14`, action-btn `40` (`2 × 15 + 2 × 5`), hairline `statusStripe = overlay(0.08)`; список постов |
| Components | Private-badge: border `overlay(0.35)`, `r5`, padding `10 / 2`, текст `12/300` accent; avatar-ring как профильный; modal `Участники` с телом `Список участников появится позже.`; post-card как в ленте |
| Motion | `ROUTE`, `PRESS`; owner/guest переключение — без анимации |
| Fixture | fallback имя `Сообщество`, `0 участников`, `Подписаться`; 2–3 поста; пустота `Пока нет постов.` и `Пока нет постов. Сделайте первый пост.`; ошибки `Сообщество не найдено.`, `Посты недоступны.`, `Не удалось загрузить посты.` |
| Shell gap | `FloraShellCommunityScreen.kt` — рамка `140 dp`: Material-персона, `Сообщество`, `0 участников`, disabled `Подписаться`, `Посты`, empty. Нет cover, аватара, badge, действий и постов; заголовка `Посты` в источнике нет — список начинается сразу после карточки |
| Wave notes | bar нет; `header` → карточка `~60` клеток, `heading` + `empty` → список; вопрос conformance-хоста `top_bar` — §25.2 |

### §5. `contribute`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/contribute.tsx`; `apps/mobile/components/tab_screen_header.tsx`; `apps/mobile/components/chrome/flora_tab_label.tsx`; `apps/mobile/lib/theme.ts` |
| Header | Tab header без поиска. Title `Помощь проекту`; подвкладки `Разработка`, `Пожертвования` |
| Structure | `top_bar` 0..17; `tabs` 22..34 (110..170); `lead` 40..60 (200..300); `note` 63..87 (315..435); `action` 93..105 (465..525). Источник: шапка `101 dp + inset` (search выключен, но чипы входят в шапку; ≈ `20` клеток + inset), контент padding `15`, `paddingTop 30`, gap `30`; текст `15/300/0.45` line `22` gray; action `min 45` (`9` клеток), `r12`, accent fill, icon `20` цвет `bg`, label `15/400` |
| Components | Иконки `logo-github` / `heart` `20`; два текстовых блока; кнопка; ссылки открываются `Linking.openURL` |
| Motion | `CHIP`, `TAB`, `PRESS`, `ROUTE` |
| Fixture | Обе подвкладки: lead/note/action — точные строки (разработка: `Код Flora открытый. Можно просто посмотреть, как всё устроено.`, `Можно написать про ошибку или помочь с разработкой, если захочется.`, `Открыть на GitHub`; донаты: `Рекламы у нас нет и не будет. Ваши данные мы не продаём.`, `Можно поддержать, если захочется, а можно просто пользоваться дальше. Flora открыта для всех.`, `Пожертвовать на Boosty`) |
| Shell gap | `FloraShellContributeScreen.kt` — Material-табы, lead/note в блоках, Material `Button`; нет иконок, accent-заливки и pager-анимации; строки разнесены на `110..525 dp` вместо `≈ 130..350 dp` |
| Wave notes | `FloraSurfaceHeader` (`searchEnabled=false`) + chip strip; `tabs` → `7`, `lead`/`note`/`action` сжать к источнику; box `action` — accent-пилюля 45 dp |

### §18. `people`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/people.tsx`; `apps/mobile/components/flora_avatar.tsx`; `apps/mobile/components/messages/online_status_dot.tsx`; `apps/mobile/components/tab_screen_header.tsx`; `apps/mobile/components/chrome/*` |
| Header | Search header. Title `Люди`; placeholder `Поиск по имени или нику`; чипы `Общий поиск`, `Точный поиск`; подвкладки `Рекомендации`, `Друзья`, `Подписчики`, `Подписки` (4) |
| Structure | `top_bar` 0..17; `search` 22..37; `tabs` 40..52; `empty` 55..79. Источник: шапка `101 dp + inset`, полоса 4 чипов `35` (`7` клеток) с `STRIP` и follow-pager, список |
| Components | Строка: avatar `45` + online-dot (`10 dp` at ref), name `15/300/0.45` line `20`, `@username` `15` gray, `<N> подписчиков` `15` gray, icon-btn `34` `r17` `overlay(0.08)` `person-add/remove-outline 18` accent; hairline `overlay(0.06)` |
| Motion | `SRCH`, `CHIP`, `TAB` (4 страницы), `STRIP`, `ROUTE`, `PRESS` |
| Fixture | 3–4 строки (имя, `@username`, `N подписчиков`, follow/ unfollow), 4 вкладки; пустота `Пока нет рекомендаций. Загляните позже или найдите людей через поиск.`, `Пока нет друзей.`, `Пока нет подписчиков.`, `Пока нет подписок.`, `Ничего не найдено. Измените запрос в поиске.`; загрузка `Загрузка людей…` |
| Shell gap | `FloraShellPeopleScreen.kt` — поле, четыре equal-width Material-подписи, empty; нет аватаров, `@handle`, счётчиков, follow-иконок и strip-fade |
| Wave notes | `FloraSurfaceHeader` + chip strip с follow-pager (`PagerChipStripFollow`) + `FloraTabBar`; `search` → chips `7`, `tabs` → 4 sub-tabs `7`, `empty` → список |

### §22. `settings`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/settings/index.tsx`; `apps/mobile/components/settings/*`; `apps/mobile/lib/energetic_settle.ts`; `apps/mobile/lib/theme.ts` |
| Header | Tab header без поиска, с действиями. Title `Настройки`; discard `Сбросить изменения` (`close-outline 28`, disabled без правок); save `Сохранить настройки` (`checkmark 26`, accent, busy-спиннер) |
| Structure | `top_bar` 0..17; `sections` 22..153 (110..765 dp), repeat `section h17 gap2` — 7 секций. Источник: шапка `65 dp + inset` (`13` клеток + inset, `chromeBorder=false`), полоса чипов `35 + 1` (`7` клеток + hairline), pager страниц секций; каждая страница — карточки/поля, padding `15`, gap `15` |
| Components | Чипы `Аккаунт`, `Приватность`, `Безопасность`, `Уведомления`, `Обновления`, `Лента`, `Кастомизация` (`15/300/0.45`, accent/gray, индикатор `2 dp`); внутри секций — `SettingsSelectField`, switch-строки, модалки save/discard |
| Motion | `CHIP` (follow pager), `TAB`, `STRIP`, `PRESS`; settle `ENERGETIC_OPEN`; модалки save/discard — `Modal animationType="fade"` |
| Fixture | 7 чипов; страница `Аккаунт` с 2–3 строками (label + value) и dirty-состоянием save/discard; тексты секций точные (`Имя, никнейм, почта и параметры профиля.`, `Кто видит профиль, статус и переписки.`, `Пароль, сессии и двухфакторная аутентификация.`, `Push и оповещения в приложении.`, `Версия приложения, установка APK и фоновое обновление.`, `Рекомендации, свежесть и скрытые авторы.`, `Тема оформления интерфейса.`); пустота `Ничего не найдено. Измените запрос в поиске.` |
| Shell gap | `FloraShellSettingsScreen.kt` рисует плоский список 7 секций (label + description) в `sections` и не рендерит header-действия, чипы и страницы. Известный residual: контейнер доходит до клетки `153` и уходит под nav-bar |
| Wave notes | `FloraSurfaceHeader` с save/discard + chip strip + pager; `sections` переобъявить под `chips 7 + content 124`; последняя секция должна заканчиваться над tab bar, а не под nav-inset |

## 4. P3 — detail / auth

### §3. `community_settings`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/community-settings/[slug].tsx`; `apps/mobile/app/_layout.tsx` (title `Настройки сообщества`); `apps/mobile/lib/theme.ts` |
| Header | Native back header. Title `Настройки сообщества`; назад — системная стрелка |
| Structure | `top_bar` 0..17; `message` 64..76 (320..380); `back` 80..92 (400..460). Источник: `centered` колонка (`flex 1`, `justifyContent center`, gap `15`), error text, кнопка `Назад` с padding `30 / 15`, border `border` (`#1e1e1f`), `r8` |
| Components | Error text — цвет `signal`; кнопка — текст `Назад` цвет `text`; загрузка — `ActivityIndicator` акцента; форма Owner (секции `Основное`, `Приватность`, `Опасная зона`) — data-plane |
| Motion | `ROUTE`, `PRESS`, `SPIN` |
| Fixture | Только access-denied: `Нет доступа к настройкам этого сообщества.` + `Назад`; loading — спиннер |
| Shell gap | `FloraShellCommunitySettingsScreen.kt` уже рисует именно это состояние: `message` в `colorScheme.error` и `OutlinedButton`; расхождение — Material-стили вместо `signal`/bordered `r8` |
| Wave notes | `FloraSurfaceHeader` back-mode (icon slot `45`); боксы не менять (`no`); заменить Material-кнопку на source-стиль |

### §4. `complete_profile`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(auth)/complete-profile.tsx`; `apps/mobile/components/auth/auth_screen_layout.tsx`; `auth_logo.tsx`; `auth_field.tsx`; `auth_submit_button.tsx`; `auth_footer_links.tsx`; `styles.ts` |
| Header | Нет (auth stack `headerShown: false`). Форма: `FLORA ID`, поля `Имя`, `Никнейм`, submit `Продолжить`, back `Назад к аутентификации` |
| Structure | `top_bar` 0..17; `name_field` 22..37; `username_field` 40..55; `submit` 58..70; `error` 73..85; `back_link` 90..102. Источник: центрированный `ScrollView`, inner `maxWidth 380`, gap `14`; logo `minHeight 66`, margins `24 / 32`; field-row `min 42`; submit `52`, `r20`; back link `14/1.55` |
| Components | Logo — буквы `40/300/3` accent, `ID` с отступом `27`; field icon `18/20` gray; input `15/300/1.8`; underline `1` gray + accent `1`; submit border `gray`, текст `15/300/1.6`; error `12` signal; busy overlay — кольцо `32`, border `2` accent, `700 ms linear` |
| Motion | `AUTH` (underline `180 ms`, busy-спиннер), `PRESS`, `SPIN`; панельного перехода режимов здесь нет |
| Fixture | Точные строки: `Имя`, `Никнейм`, `Продолжить`, `Назад к аутентификации`, ошибки `Введите имя`, `Введите никнейм`, `Никнейм: строчная латиница, цифры и _, от 3 до 50 символов`, `Не удалось сохранить профиль` |
| Shell gap | `FloraShellCompleteProfileScreen.kt` — 6 боксов сверху вниз: два `OutlinedTextField`, filled `Button`, error, подчёркнутая ссылка; bar `Профиль`. Нет logo, центрирования, underline-полей и pill-кнопки |
| Wave notes | bar убрать/скрыть (как в источнике), layout переобъявить под центрированный блок (logo `13` клеток, поля `9`, submit `10`, back `8`); поля — новый `FloraTextField` (underline) или primitive 182a, если он включён в chrome API |

### §7. `feed_compose`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/feed/compose.tsx`; `apps/mobile/components/compose/compose_post_card.tsx`; `compose_toolbar.tsx`; `compose_mode_tabs.tsx`; `apps/mobile/lib/compose/compose_modes.ts`; `apps/mobile/lib/chat_push_transition.ts` |
| Header | Custom back header. Back `Назад` (`chevron-back 24`), title `Новый пост` (или метка черновика), menu `Меню` (`ellipsis-vertical 22`); режимы `Профиль` + имена сообществ |
| Structure | `top_bar` 0..17; `mode_tab` 22..34 (110..170); `author` 38..50 (190..250); `body` 54..116 (270..580, `310 dp`); `toolbar` 120..132 (600..660); `error` 136..146. Источник: `topBlock` `paddingTop inset + 15`, chrome `45` (`9` клеток), режимы `35` (`7`), hairline; карточка поста (avatar `45`, name/handle `15`, текст `15/1.7`, min 4 строки); toolbar `54` (`10.8`: padding `5 + 44 + 5`) внизу: attach, emoji слева, save, trash, publish |
| Components | Publish-pill: `min 36`, `r10`, fill `overlay(0.14)`, текст `14/400` accent; icon-btn `44`; attach-menu `r12`, `popoverInset`, border `popoverDivider`; body placeholder — случайная строка `COMPOSE_BODY_PLACEHOLDERS` (первая `За окном пошел дождь...`); лимит `MAX_POST_CONTENT_LENGTH` |
| Motion | `COMPOSE` (450/0.3/0.32), `PRESS`; эмодзи-панель — modal slide; черновики — sheet |
| Fixture | Режим `Профиль`, автор `Вы`, placeholder `За окном пошел дождь...`, toolbar-кнопки `Прикрепить`, `Эмодзи`, `Сохранить черновик`, `Очистить`, `Опубликовать`; ошибка публикации `Не удалось опубликовать`; меню `Черновики`, `Сохранить`, `Очистить` |
| Shell gap | `FloraShellFeedComposeScreen.kt` — режим `Профиль`, author `Вы`, `OutlinedTextField` на `310 dp`, 5 иконок, Material `Button`; нет карточки с аватаром, pill-кнопки, toolbar внизу и push-анимации |
| Wave notes | `FloraSurfaceHeader` back-mode + `ComposeModeTabs`; layout: `mode_tab` `7`, `author` `9` (внутри карточки), `body` — карточка (avatar + input), `toolbar` прибить к низу над inset; `error` — над toolbar |

### §8. `login`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(auth)/login.tsx`; `apps/mobile/components/auth/auth_flow.tsx`; `auth_panel_transition.tsx`; `auth_logo.tsx`; `auth_field.tsx`; `auth_submit_button.tsx`; `auth_footer_links.tsx`; `styles.ts` |
| Header | Нет (auth stack, `headerShown: false`). Форма: `FLORA ID`, `Email`, `Пароль`, `Забыли пароль?`, submit `Войти`, footer `У меня нет аккаунта` → `Создать` |
| Structure | `top_bar` 0..17; `email_field` 22..37; `password_field` 40..55; `submit` 58..70; `login_error` 73..85. Источник: центрированный блок: logo `66` (`13` клеток), поля `42` (`8.4`), pre-submit slot `34` (`6.8`), submit `52` (`10.4`), links; суммарно ≈ `380 dp` (`76` клеток), старт ≈ `200 dp` |
| Components | Logo `40/300/3`; input `15/300/1.8`, placeholder `Email`/`Пароль`; password toggle `34` (`eye-outline`/`eye-off-outline 18`); submit `52`, `r20`, border `gray`, текст `15/300/1.6`; forgot-link `13/0.4` gray; links `15/1.8`; error-toast `r16`, border `rgba(151,154,158,0.45)`, фон `rgba(20,20,20,0.96)`, текст `13` |
| Motion | `AUTH` (панель режимов `150/850`, underline `180 ms`, busy `700 ms`), `PRESS`, `SPIN` |
| Fixture | `Email`, `Пароль`, `Войти`, `Забыли пароль?`, `У меня нет аккаунта`, `Создать`; режимная ошибка `Эти учётные данные отклонены.` / `Вход недоступен в debug-оболочке. Сессия не создана.` |
| Shell gap | `FloraShellSignInScreen.kt` — два `OutlinedTextField` с label `Эл. почта`/`Пароль`, filled `Button`, error-box; bar `Вход`. Нет logo, центрирования, underline, `Забыли пароль?`, footer-ссылок и анимации панелей |
| Wave notes | bar убрать; layout переобъявить под центрированный auth-блок; форма — `FloraTextField` + `AuthSubmit` primitive; `AUTH`-переход реализуется один раз на `login` и переиспользуется `register` |

### §10. `messages_thread`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx`; `apps/mobile/components/messages/chat_thread_header.tsx`; `chat_group_thread_header.tsx`; `chat_message_bubble.tsx`; `chat_compose_field.tsx`; `chat_voice_compose_bar.tsx`; `apps/mobile/lib/chat_push_transition.ts` |
| Header | Custom thread header. Назад `Назад к списку чатов` (`chrome back`), avatar `45` + online-dot, имя (fallback `Пользователь`), статус `В сети` / `Не в сети` / `Печатает...` / `Только что`…`12 месяцев назад`, more `Меню чата` / `Закрыть меню чата`; группа — `N участник(а/ов)` и `Меню группы` |
| Structure | `top_bar` 0..17; `empty` 68..92 (340..460); `composer` 131..146 (655..730). Источник: header root `minHeight 100` (`floraMessages.headerHeight = 8 × 15 = 120`, минус `4 × fine`; ≈ `20` клеток) + `paddingTop insets.top + 15` + `paddingBottom 15`, лента под ним, composer `45 + 15 + inset` (`9 + 3` клеток + inset); tab bar скрыт |
| Components | Header: avatar `45`, имя/статус `15/300/0.45` line `20`, more-слот `45`, divider `reservePopoverDivider` (`#232425`); пузыри: `r18`, tail `6`, max width `78 %`, gap `30`, padding `15`, текст `15 / 25`, время `12`, «мои» — `greenDark`, «их» — `#232324`; peer-avatar `45`; composer: pill `45`, `r12`, border `greenDark`, padding `0 14`, кнопки `28` (`happy-outline`, `add`, `send`); voice — `mic-outline` |
| Motion | `CHAT` (450 ms, parallax `0.3`, dim `0.32`, tab bar hidden), `PRESS`, `SPIN`; `enter cover` — Flora-фейд; jump-to-latest `Новые сообщения` |
| Fixture | Header: имя + `В сети`; 4 сообщения (2 «их» с аватаром, 2 «мои», время `12:04`), reply-quote, jump-кнопка; пустота `Напишите первое сообщение`, blocked `Расшифровка недоступна`, загрузка `Загрузка сообщений…`, placeholder `Сообщение`, blocked-placeholder `Отправка недоступна` |
| Shell gap | `FloraShellMessagesThreadScreen.kt` — empty-текст и inert-пилюля `Сообщение`; bar `Пользователь`. Нет header-аватара/статуса, пузырей, reply-bar, голоса/эмодзи, composer-кнопок и chat-push |
| Wave notes | Собственный thread header внутри `top_bar` (`back` + avatar + name/status + more) — не `FloraSurfaceHeader`; layout: `empty` → лента от header до composer, `composer` оставить `15` клеток с зазором до nav-inset; `FloraTabBar` скрывается на маршруте треда |

### §12. `music_artist`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/music/artist/[artistUuid].tsx`; `apps/mobile/components/music/music_detail_layout.tsx`; `music_sections.tsx`; `music_track_row.tsx` |
| Header | Back header (MusicDetailLayout). Назад `Назад` (`chevron-back 24` accent) в круге `38`, border `greenDark`; title `Исполнитель` (fallback), subtitle `<N> треков` |
| Structure | `top_bar` 0..17; `hero` 22..50 (110..250); `heading` 53..65; `empty` 68..92. Источник: header `minHeight 72 + inset` (≈ `14.4` клетки + inset), hairline; контент `paddingVertical 15`; hero `padding 15`, `r18`, surface, border `overlay(0.08)`, cover `92 r46` accent fill (`15 + 15 + 92 = 122 dp ≈ 24.4` клетки), title `20/300`, subtitle `13`; play `Слушать` `36` (`7.2`), `r999`, accent; tracks list |
| Components | `person 34` в cover; track row `min 64`, cover `42 r12`, title `15`, artist `12/0.36`, duration `12`; section title `18/300` |
| Motion | `ROUTE`, `PRESS`, `SPIN` |
| Fixture | 3 строки трека (`title`, `artist`, `M:SS`), `Слушать`, `Треки исполнителя`; ошибка `Не удалось загрузить исполнителя.`; пустота `Треков пока нет.` |
| Shell gap | `FloraShellMusicArtistScreen.kt` — hero `140 dp` с Material-персоной и disabled `Слушать`, heading, empty. Нет круглого 92 dp cover, subtitle, play-пилюли и строк треков |
| Wave notes | `FloraSurfaceHeader` back-mode; `hero` → `24` клетки, `heading` `7`, `empty` → список с 3+ строками до tab bar |

### §13. `music_genre`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/music/genre/[genreId].tsx`; `music_detail_layout.tsx`; `music_sections.tsx` |
| Header | Back header. Title `Жанр` (fallback), subtitle `<N> треков` |
| Structure | `top_bar` 0..17; `flow` 22..46 (110..230); `subgenres` 49..61 (245..305); `empty` 64..88 (320..440). Источник: header `72 + inset`; flow-card `padding 15`, `r18`, art `54 r18`, title `19`, subtitle `13`, play `44`; секция `Поджанры`; чипы `min 34`, `r999`, border `greenDark`, текст `13` accent; коллекции треков |
| Components | Flow-карточка как §11; чипы поджанров; track rows `64`; section title `18/300` |
| Motion | `ROUTE`, `PRESS`, `SPIN` |
| Fixture | Flow `Жанр: поток` + `Рекомендации по жанру`; 3 чипа поджанров; 3 трека; ошибка `Не удалось загрузить жанр.`; пустота `Треков пока нет.` |
| Shell gap | `FloraShellMusicGenreScreen.kt` — flow-бокс с текстами `Жанр: поток` / `Рекомендации по жанру`, заголовок `Поджанры` без чипов, empty. Нет art 54, play-кнопки, чипов и коллекций |
| Wave notes | `FloraSurfaceHeader` back-mode; `flow` 24 клетки с source-карточкой, `subgenres` → горизонтальная полоса `7`, `empty` → коллекции |

### §14. `music_playlist`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/music/playlist/[playlistId].tsx`; `music_detail_layout.tsx`; `music_sections.tsx` |
| Header | Back header + action. Title `Плейлист` (fallback), subtitle `<N> треков`, delete `trash-outline 18` при `canDelete` |
| Structure | `top_bar` 0..17; `hero` 22..50; `heading` 53..65; `empty` 68..92. Источник: как `music_artist`, но cover — квадрат `92 r20` с цветом `playlist.coverColor`; hero title `20`, subtitle `13`; play `Слушать`; tracks `Треки` |
| Components | Hero-card surface `r18`, border `overlay(0.08)`; delete-кнопка `38`; track rows `64`; duration `12` |
| Motion | `ROUTE`, `PRESS`, `SPIN` |
| Fixture | Cover-цвет, title, `<N> треков`, `Слушать`, `Треки`, 3 строки; ошибка `Не удалось загрузить плейлист.`; пустота `Треков пока нет.`; Alert `Удалить плейлист` |
| Shell gap | `FloraShellMusicPlaylistScreen.kt` — hero с нейтральным квадратом `90 dp`, disabled `Слушать`, heading `Треки`, empty; нет цвета обложки, subtitle, delete и строк |
| Wave notes | `FloraSurfaceHeader` back-mode + action-slot; `hero` 24, `heading` 7, `empty` → список |

### §15. `music_subgenre`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/music/genre/[genreId]/[subgenreId].tsx`; `music_detail_layout.tsx`; `music_sections.tsx` |
| Header | Back header. Title = `activeSubgenre.title` (fallback `Поджанр`), subtitle = `genre.title` |
| Structure | `top_bar` 0..17; `flow` 22..46 (110..230); `empty` 49..73 (245..365). Источник: header `72 + inset`; flow-card как §13 (`Поджанр: поток`, `Рекомендации по поджанру`); коллекции |
| Components | Flow-card `54 / 44`; track rows `64`; section title `18` |
| Motion | `ROUTE`, `PRESS`, `SPIN` |
| Fixture | Flow-карточка, 2 коллекции по 2–3 трека; ошибка `Не удалось загрузить поджанр.`; пустота `Треков пока нет.` |
| Shell gap | `FloraShellMusicSubgenreScreen.kt` — flow-бокс и empty; нет art, play, коллекций |
| Wave notes | `FloraSurfaceHeader` back-mode; `flow` 24, `empty` → коллекции |

### §16. `not_found`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/+not-found.tsx`; `apps/mobile/components/themed.tsx`; `apps/mobile/lib/theme.ts` |
| Header | Native header. Title `Oops!` (из `Stack.Screen options`) |
| Structure | `top_bar` 0..17; `title` 68..74 (340..370); `link` 78..88 (390..440). Источник: контейнер `flex 1`, `center`, padding `20`; title `20/bold`; ссылка `marginTop 15`, `paddingVertical 15`, текст `14`, цвет `#2e78b7` |
| Components | Текст `This screen doesn't exist.`; ссылка `Go to home screen!`; цвет ссылки — литерал `#2e78b7`, не токен палитры |
| Motion | `ROUTE`, `PRESS` |
| Fixture | Обе строки точные; состояния нет |
| Shell gap | `FloraShellNotFoundScreen.kt` — `title` и `link` по центру, `titleLarge` + bold, ссылка `colorScheme.primary` с underline; нет `#2e78b7`, `14`, центрирования блока целиком (боксы близки) |
| Wave notes | Оставить `top_bar` с `Oops!`; боксы не менять (`no`); ссылку покрасить в source-цвет и снять underline (в источнике его нет) |

### §20. `profile_username`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(tabs)/profile/[username].tsx`; `apps/mobile/components/profile/profile_card_header.tsx`; `profile_card_actions.tsx`; `apps/mobile/components/post_card.tsx` |
| Header | Нет bar: `paddingTop insets.top` + карточка чужого профиля. Строки: displayName, `@username`, `<N> подписчиков · <M> подписок`; действия `Написать`, `Подписаться` / `Отписаться` |
| Structure | `top_bar` 0..17; `header` 22..50; `heading` 53..65; `empty` 68..92. Источник: карточка как §19 (`≈ 323 dp`), other-actions: `Написать` + follow-кнопка `40`; при `canMessageByMe` write, иначе follow текстом/иконкой |
| Components | Аватар `98` с кольцом `4 bg`, online-dot, details-кнопка `40`, follow-иконка `18` accent в круге `40`, `overlay(0.08)`, border `overlay(0.4)` |
| Motion | `ROUTE`, `PRESS` |
| Fixture | `Профиль` (fallback), `@username`, `0 подписчиков · 0 подписок`, `Написать`, `Подписаться`, 3 поста; пустота `Пока нет постов.`, ошибки `Не удалось загрузить профиль.`, `Не удалось загрузить посты.` |
| Shell gap | `FloraShellProfileUsernameScreen.kt` — та же рамка `140 dp` с Material-персоной, stats, disabled `Подписаться`, `Посты`, empty. Нет cover, 98 dp аватара, `Написать` и постов |
| Wave notes | bar нет; `header` → карточка `~60`, `heading` + `empty` → список; conformance-хост `top_bar` — §25.2 |

### §21. `register`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/(auth)/register.tsx` (redirect на login `panel=register`) + `apps/mobile/components/auth/auth_flow.tsx` в режиме `register`; auth-компоненты |
| Header | Нет. Форма: `FLORA ID`, `Email`, `Пароль`, `Подтверждение пароля`, submit `Создать аккаунт`, footer `Уже есть аккаунт` → `Войти` |
| Structure | `top_bar` 0..17; `email_field` 22..37; `password_field` 40..55; `confirm_password_field` 58..73; `submit` 76..88; `error` 91..103; `footer` 108..120. Источник: тот же центрированный auth-блок, что §8, с тремя полями |
| Components | Logo, поля, submit — как §8; footer `15/1.8`; ошибка `12` signal |
| Motion | `AUTH` (панель `150/850`, underline `180`, busy `700`), `PRESS`, `SPIN` |
| Fixture | Точные строки: `Email`, `Пароль`, `Подтверждение пароля`, `Создать аккаунт`, `Уже есть аккаунт`, `Войти`; ошибка `Пароли не совпадают`, `Регистрация недоступна в debug-оболочке. Аккаунт не создан.` |
| Shell gap | `FloraShellRegisterScreen.kt` — три `OutlinedTextField` с label, filled `Button`, error, footer; bar `Регистрация`. Нет logo, центрирования, underline и pill-кнопки |
| Wave notes | Тот же auth-блок, что `login` (общий composable); layout переобъявить под центрированный блок; `register` — режим `login`-экрана, отдельного chrome нет |

### §23. `upgrade_required`

| Поле | Значение |
| --- | --- |
| Source | `apps/mobile/app/upgrade-required.tsx`; `apps/mobile/lib/store_links.ts`; `apps/mobile/lib/theme.ts` |
| Header | Native header. Title `Обновление` (`Stack.Screen options`) |
| Structure | `top_bar` 0..17; `title` 57..63 (285..315); `text` 66..86 (330..430); `link` 89..99 (445..495). Источник: root `center`, padding `24`, gap `12`; title `22/bold`; text `lineHeight 22` `textMuted`; link accent, `marginTop 12` |
| Components | Ссылка `upgradeStoreLink()`: для debug Android (`playStoreBuild !== true`) — `Открыть flora.social` → `https://flora.social`; для Play-сборки — `Открыть Google Play`; iOS — `Открыть App Store` |
| Motion | `ROUTE`, `PRESS` |
| Fixture | Точные строки: `Требуется обновление`, `Ваша версия приложения больше не поддерживается. Установите последнюю версию Flora из магазина приложений.`, `Открыть flora.social` |
| Shell gap | `FloraShellUpgradeRequiredScreen.kt` — title/text/link с `titleLarge` bold и `colorScheme.primary`; нет source-типографики `22/bold` + accent и вертикального центра (боксы уже близки к центру) |
| Wave notes | Боксы не менять (`no`); заголовок `22/bold`, text `lineHeight 22`, link accent без underline |

## 5. P2/P3 — общие хвосты

### §25.1. Повторяемые разрывы

1. **Bar vs source chrome.** Материальный `TopAppBar` (`FloraShellApp.kt`, `h = 17` клеток) с заголовком и стрелкой назад стоит на всех surface. В источнике native header — только у `community_settings`, `not_found`, `upgrade_required`; собственный back/thread header — у `music_*`, `messages_thread`, `feed_compose`; бара нет у auth-экранов, `profile`, `profile_username`, `community`.
2. **Материальные поля.** `OutlinedTextField` (`1 dp` рамка, floating label) заменяет source-поля: underline `1 dp` + фокусный accent `1 dp` у auth; pill `45 r12 border greenDark` у поиска и composer.
3. **Материальные вкладки.** Равные доли `Row` + `labelSmall`/`SemiBold` вместо source `35 dp` чипов, выровненных влево, с `2 dp` accent-underline, следующим за `scrollX`.
4. **Списки отсутствуют.** На 6 list-surface (`feed`, `communities`, `people`, `notifications`, `music`, `messages`) shell рисует один `empty`-бокс; source row: avatar/icon `45`, двухстрочный ритм `15/20`, hairline, badge/actions.
5. **Форма-фактор карточек.** `border 1 outline + RoundedCornerShape(10)` вокруг hero/profile/community — источник использует surface `#1b1b1c`, `r18`, border `overlay(0.08)`, без обводки Material.
6. **Движения.** В shell нет ни одного source-перехода; Material даёт только ripple. Нужны `TAB`, `SRCH`, `CHIP`, `CHAT`, `COMPOSE`, `AUTH`, `DRAWER`, `PRESS`, `ROUTE`.
7. **Токены.** В `FloraShellTheme.kt` нет `gray`, `greenDark`, `surface`, `border`, `hairline`, `overlay()`; из-за этого disabled/вторичные состояния уходят в Material-серый и теряют палитру.
8. **Tab bar.** `FloraShellTabsScreen.kt` показывает Material `NavigationBar` с 3 пунктами (`Чаты`, `Лента`, `Профиль`) только на экране `Tabs`; источник — 5 вкладок, absolute overlay, скрытый в треде и compose.

### §25.2. Открытые решения (для оркестратора 182)

1. **`top_bar` на surface без бара.** Conformance измеряет объявленные боксы; источник на `profile`, `profile_username`, `community`, `login`, `register`, `complete_profile` бара не имеет. Варианты: (a) оставить `top_bar`-хост прозрачным/перекрытым карточкой и сохранить tag, (b) переобъявить layout без `top_bar` и обновить count/coverage-тесты. Решение влияет на 6 surface и на frozen count-тест `flora-tokens`.
2. **`search`-бокс.** На tab-surface источник держит поиск оверлеем внутри title-row, а не отдельной строкой `15` клеток. Нужно либо переобъявить `search` под чипы `7` клеток (и `tabs` под `7`), либо оставить боксы и признать вертикальный сдвиг списка (`275 dp` против `~125–150 dp`).
3. **Состав 182a.** В плане 182a зафиксированы `FloraSurfaceHeader`, `FloraTabBar`, `FloraDrawer`, avatar `45`, icon slot `45`, chip strip `35`, skeleton, empty. Для thread header, auth underline-полей, music detail back-header и composer в этом списке отдельных компонентов нет: волнам нужен либо расширенный API 182a, либо локальные composables (риск дублирования chrome).

### §25.3. Source, который не удалось подтвердить

- Локальные данные фикстур (имена людей, названия сообществ/треков, тексты уведомлений, сообщения чата) в `apps/mobile` приходят из API; в репозитории их литералов нет. В матрице такие значения помечены как fixture-поля, а точные строки приведены только там, где они есть в коде (fallback-и, пустые состояния, кнопки, placeholder-ы).
- Размер `insets.top` зависит от устройства; в dp-числах шапки источника он оставлен как `+ inset`, без подстановки конкретного значения.
- Drawer: план 182a называет ширину `288 dp`; в источнике `PANEL_MAX_WIDTH = 20 × grid` (300 dp при `s = 1`) и `PANEL_WIDTH_RATIO = 0.78` от окна. Волне нужно выбрать одно значение и записать его в evidence.

## 6. Проверка документа

- `node tools/doc_lint.mjs` — документ не содержит внешних ссылок и относительных markdown-ссылок; проверяются только code-span пути.
- `node tools/check_path_names.mjs` — имя файла `mobile_parity_matrix.md` удовлетворяет snake_case (ADR-25).
- Код, layout, строки и план не изменялись; git commit/push не выполнялись.
