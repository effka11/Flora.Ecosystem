# Key-backup cadence / RPO — draft для P0-B6

**Статус:** **draft, unsigned.** Готовится FSCP + Flora.Client lead + security; после подписи записывается через record-owner в [`w0a-decision-record.md`](../plan/w0a-decision-record.md) (append-only) и в [`client-state-envelope.md`](client-state-envelope.md) §6. Нормативным не является.

**Почему это гейт:** production envelope write не включается без зафиксированного RPO и restore-drill плана (`client-state-envelope.md` §7, `implementation-plan.md` P0-B6 / `P3-G`).

**Источники:** [`client-state-envelope.md`](client-state-envelope.md) §6/§7; [`legacy-state-migration.md`](legacy-state-migration.md) §1.3/§2.4/§4; [`implementation-plan.md`](../plan/implementation-plan.md) P0-B6, P3-G; [`status-matrix.md`](../plan/status-matrix.md) (Backup/RPO).

## 1. Что защищает key-backup

| Объект | Источник | Потеря без backup |
| --- | --- | --- |
| `fscp.profile` (root/signing keys, device id) | sealed vault → LS | полная потеря профиля, re-enroll |
| `fscp.keyBackup` (key epochs metadata) | server `KeyBackupPayloadOut` | невозможность расшифровать старые epoch |
| `fscp.session` (conversation keys, ratchet) | `KeyBackupPlaintext.conversations` | потеря истории переписки |
| `chat.cache` | rebuild из FSCP-ORG wire | потеря только кэша (не критично) |

## 2. Cadence — варианты (решение: FSCP + security)

| Вариант | Триггер | Плюсы | Минусы |
| --- | --- | --- | --- |
| A | на изменение key epoch (add/remove device, rotation) | строго соответствует изменению материала | окно между изменениями conversation keys |
| B | A + периодическая (сутки) при «dirty» ratchet | закрывает дрейф conversation state | нагрузка на backup endpoint |
| C | A + перед деструктивными операциями (logout-all, re-enroll, wipe) | минимальный риск при деструктивных шагах | не закрывает обычный дрейф |

**Заполнить:** выбранный вариант (или комбинация); owner/date.

## 3. RPO — варианты (решение: FSCP + security)

RPO измеряется от последнего успешного backup до момента потери устройства.

| Сценарий | Требование к RPO (заполнить числом) |
| --- | --- |
| потеря устройства сразу после добавления нового устройства | `____` |
| потеря устройства при активной переписке | `____` |
| потеря после ротации epoch | `____` |

Ограничение: RPO не может быть больше интервала cadence; при варианте A RPO для нового устройства — 0 (backup до подтверждения).

**Заполнить:** три значения + rationale; owner/date.

## 4. Last-backup UX

- Индикатор «последний backup: <время>» в настройках/profile.
- Stale-состояние: если `now - last_backup > RPO` — предупреждение, не блокировка.
- Offline: явный статус «backup отложен», повтор при сети; молчаливый пропуск запрещён.
- Перед деструктивной операцией — обязательное подтверждение с датой последнего backup.

**Заполнить:** порог stale (= RPO); текст/место индикатора; owner client.

## 5. Restore-drill план (исполнение — P3-G, human-only)

1. **Fresh restore:** новый device → key-backup restore → unlock → чтение истории.
2. **Stale backup:** restore из backup старше RPO → ожидаемое поведение (что недоступно, что требует re-unlock).
3. **Offline restore:** restore без сети после получения ciphertext → корректный fail closed.
4. **No active device:** `messaging-no-active-device` fixture — re-unlock + restore, затем import `fscp.keyBackup`/`fscp.session` ([`legacy-state-migration.md`](legacy-state-migration.md) §2.4).
5. **Abort path:** неуспешный restore не пишет production envelope; откат к sealed vault до соответствующей фазы (`W2c1b-security` — non-chat, `W2c1b-chat` — chat).

**Evidence:** прогон + вывод + hash отчёта; drill — human-only (не DoD агента).

## 6. Связь с гейтами

- `W2c2` production import: RPO записан, drill-план записан (этот документ → норматив).
- `P3-G`: verified end-to-end restore drill обязателен; read-only export/downgrade либо signed data-loss acceptance — только для невосстановимого состояния.
- `P6-3b`: sealed vault wipe допускается только для состояния, покрытого key-backup restore, иначе — signed data-loss acceptance.

## 7. Открытые решения

| Решение | Владелец |
| --- | --- |
| Cadence (A/B/C или комбинация) | FSCP + security |
| Три значения RPO | FSCP + security |
| Порог stale + размещение индикатора | client lead |
| Дата restore drill | FSCP + security (P3-G) |
