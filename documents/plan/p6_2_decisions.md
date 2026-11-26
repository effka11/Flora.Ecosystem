# P6-2 decisions — product / wire

Решения, которые план требовал до продолжения P6-2. Формат: контекст → варианты → решение →
последствия → триггер пересмотра. Владелец — product owner; записи от 2026-11-26 сделаны
agent-ом по прямому указанию пользователя («зафиксируй решение, найди лучшее»).

## D-P6-2-1 — Stickers: нет нового wire-kind (2026-11-26)

**Статус:** accepted.

**Контекст.** `sticker` не входит в frozen v1 plaintext: hardening SoT сводит неизвестный
`kind` к `{ kind: "unknown", originalKind }` (`products/fscp/ts/src/envelope_hardening.test.ts`),
поэтому «стикер как новый блок» невозможен без изменения wire. Панели стикеров в legacy web и
mobile сейчас — emoji/text-вставка; каталога стикеров и лицензированных ассетов нет.

**Варианты.**

| Вариант | Что | Вердикт |
| --- | --- | --- |
| A. Новый `sticker` block kind | Правильная семантика, но новый plaintext kind | **Отклонён:** frozen v1; hardening даст `unknown`, старые клиенты потеряют блок |
| B. Зарезервированный MIME (`image/x-flora-sticker`) на image-блоке | Формально только `contentType`-строка, wire не меняется | **Отклонён:** wire-level конвенция без каталога и рендерера; пришлось бы расширять серверный allow-list ради семантики, которую никто не читает |
| C. Image-блок со стандартным прозрачным контейнером + клиентская подача | `image` kind уже есть; `contentType` — `image/webp` (alpha) с fallback `image/png`; клиент рисует стикер без пузыря и с продуктовым размером | **Принят** |

**Решение.** До появления каталога стикеры остаются emoji/text в композере. Когда продукт
определит каталог, стикер отправляется как обычный `image`-блок с прозрачным `image/webp`
(альтернатива `image/png`), а «стикерность» — клиентская конвенция подачи (без chrome пузыря,
bounded size). Клиенты, не знающие конвенции (legacy/native), показывают фото — деградация
безопасная. Wire, серверный MIME allow-list, контракты, БД и векторы **не меняются**.

**Последствия.**

- Residual «stickers (нет wire-kind; нужен product/wire-решение)» переклассифицирован: решение
  записано, блокер — отсутствие каталога/ассетов, а не wire. Работа переходит в P6-4/P7-4 (UI и
  каталог), а не в FSCP.
- Сервер не получает новых MIME: `image/webp`/`image/png` уже в allow-list P6-2s.
- Никакого нового `sticker`-пейлоада, `stickerId` и т.п. в v1 не появляется.

**Триггер пересмотра.** Появился продуктовый каталог стикеров/лицензирование; либо в v2
plaintext вводится отдельный kind (тогда — отдельным ADR/эрратой, не в P6-2).

## D-P6-2-2 — Bootstrap/approve: scope первого среза (2026-11-26)

**Статус:** accepted (scope decision).

**Контекст (проверено в коде).**

- Серверная часть есть и покрыта тестами: `POST .../devices/pending`, `GET .../devices`,
  `POST .../devices/{id}/approve`, `recover-key` (D2D-конверт), `unlock-complete`; DTO —
  `flora-messaging-contracts`; Rust-крипто D2D/approve — `fscp_client::device_recovery`.
- Клиентской оркестрации нет нигде: `@flora/client-core/api/messaging` содержит только
  typed-обёртки, UI approve/pending отсутствует и в legacy web, и в shell.
- Легаси-DM wire использует пользовательский device-ключ (`rootKey` = agreement, epoch identity =
  signing в bootstrap-backup), поэтому D2D-конверт может восстановить и легаси-материал; но
  устройство shell не зарегистрировано в `user_device_keys` (легаси-путь пишет только
  `/api/auth/me/e2e-public-key`), а `add_pending_device` требует существующую
  `key_epoch_public_identities`-строку. Значит approve невозможен, пока устройство-approver не
  зарегистрировано, а строка эпохи создаётся `POST epochs` или `PUT key-backup` с
  `epochIdentityPublicKeys`.
- `NoBackup`-ветка структурно не даёт epoch id (нет backup → нет `primaryKeyEpochId`), поэтому
  pending-registration в ней пока невозможна.

**Решение.** Bootstrap/approve раскладывается на срезы:

1. **P6-2t (этот срез):** I/O-free kernel `flora_client_fscp::devices` — порт
   pending/list/approve, строгий разбор `devices`, Ed25519-подпись approve по canonical
   `flora.messaging.device-approve.v1`, плюс bridge-реализация порта и URL-билдеры. Без UI и без
   изменения поведения shell.
2. **P6-2u (следующий):** регистрация устройства shell + approve-UI на уже
   зарегистрированном устройстве; prerequisite — создать `KeyEpochPublicIdentity` (heal/`PUT
   key-backup` с companion keys или `POST epochs`) и провести миграцию легаси-устройства в
   `user_device_keys`. Это отдельное решение, а не «доделка UI».
3. **P6-2v:** target-сторона — `GET recover-key`, открытие D2D-конверта, восстановление
   primary-epoch материала, unlock-complete (где FSM `recovering`) и wipe старых ключей.

**Почему не «сразу всё».** Автопубликация нового device-ключа до approve ломает расшифровку у
старого устройства; approve без зарегистрированного approver-устройства сервер отклоняет;
`NoBackup` не даёт epoch id. Любой «полный» UI без этих предусловий был бы нерабочим или
небезопасным, поэтому первый срез — проверяемое ядро, а не кнопка, которая молча не работает.

**Последствия.** Residual P6-2 сокращается до «P6-2u/P6-2v предусловия». Shell-origin wipe и
heal-upload не входят в этот срез: heal требует proven-password seam (`ensure_key_backup_on_server`
пишет только `missing`/`unreadable` при `authoritative_overwrite`, а healthy-backup — `unchanged`).

**Триггер пересмотра.** Появилось зарегистрированное устройство/эпоха у легаси-аккаунта или
решение о password-proof seam для heal.
