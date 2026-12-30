# FFI ABI — `flora-client-ffi` (Mobile)

**Статус:** target-normative. Карта — `architecture.md`; bridge DTO SoT — `artifacts/contracts/bridge`; владелец — `flora-client-ffi`.

**Назначение:** зафиксировать event/command ABI, backpressure, доставку и resync для native UI. ABI версионируется независимо от версии крейта; breaking — новый номер; host держит N/N−1.

## 1. Event ABI

```c
uint32_t ffi_abi_version(void);

SubscriptionId ffi_subscribe(uint32_t kind_mask, FfiCallback callback, void *user_data);
int32_t ffi_unsubscribe(SubscriptionId id);

int32_t ffi_poll_events(uint8_t *buffer, size_t capacity, size_t *out_written);
```

- Callback — wake-only: не дренирует очередь и не несёт payload. Payload доставляется только через `ffi_poll_events`.
- `ffi_poll_events` — единственный reader; FIFO per kind; `BufferTooSmall` возвращает required length и не теряет события.
- Completion/reject — обычные события, коррелируются по `request_id`.
- Envelope: `#[repr(C)] { version: u32, kind: u32, generation: u64, payload_version: u32, payload_len: u32 }` + UTF-8 JSON.
- Layout-тест `size_of`/`align_of` в Rust и C header; per-kind `payload_version`; unknown `kind` игнорируется.
- Лимит payload — `FFI_MAX_PAYLOAD` = 256 KiB (`FLORA_FFI_MAX_PAYLOAD (256u * 1024u)` в `include/flora_client_ffi.h`).
  Значение поднято с 64 KiB, когда появились команды FCS-2: один `fscp2:`-wire вместе с набором
  получателей перестал укладываться в 64 KiB. Изменение additive: хост, оставшийся на буфере
  64 KiB, продолжает работать на меньших payload, а превышение лимита даёт `FFI_PAYLOAD_TOO_LARGE`
  (−6) до разбора тела, поэтому `FFI_ABI_VERSION` остаётся 1.
- Предел одного `fscp2:`-wire в ядре — 300 000 символов; inbound-команда дополнительно ограничена
  `FFI_MAX_PAYLOAD`, поэтому хост сверяет оба предела до вызова `ffi_command`.
- `user_data` принадлежит вызывающему и валиден до `ffi_unsubscribe`.
- Callback — на выделенном Rust-потоке, без внутреннего lock, без реентерабельности.
- `catch_unwind` на каждой `extern "C"` границе или `panic=abort`; unwind через FFI запрещён.
- `ffi_poll_events` проверяет null/overflow/alignment; возвращает `BufferTooSmall` + required length.
- Rust 2024: `#[unsafe(no_mangle)]`, `unsafe extern "C"`, `unsafe_op_in_unsafe_fn = "deny"`.

### 1.1. Event kinds

Номер — часть ABI: значение не переиспользуется и не перенумеровывается; breaking — новый номер и
новый `FFI_ABI_VERSION`. Бит подписки — `kind − 1`, `COUNT = 26`, `all_events_mask = 0x3ffffff`.
Payload каждого kind — UTF-8 JSON закрытого bridge-DTO (`artifacts/contracts/bridge`, §2.4).

| kind | событие | payload (bridge DTO) | семантика |
|---|---|---|---|
| 1 | `bridge.ready` | `BridgeHandshake` | handshake принят; несёт согласованные версии ABI/schema |
| 2 | `session.state` | `SessionStateDto` | token-free состояние сессии изменилось |
| 3 | `state.snapshot` | `StateSnapshotDto` | полный state на `generation`; завершает `state.snapshot` |
| 4 | `command.completed` | `CommandResultDto` | команда завершена; коррелят — `requestId` |
| 5 | `metrics.dropped` | `DropCountersDto` | счётчики droppable-доставки (latest-wins) |
| 6 | `transport.request` | `BridgeTransportRequestDto` | ядро просит хост выполнить один серверный вызов |
| 7 | `fscp.bootstrap` | `FscpBootstrapEventDto` | исход `fscp.resolve` / `fscp.syncOnLogin` |
| 8 | `fscp.epoch` | `FscpEpochEventDto` | вердикт `fscp.checkEpoch` |
| 9 | `fscp.material` | `FscpMaterialEventDto` | token-free статус локального профиля |
| 10 | `fscp.v2.material` | `FscpV2MaterialStateDto` | состояние v2-материала устройства (`fcs2`) |
| 11 | `fscp.v2.session` | `FscpV2SessionDto` | сохранённая направленная сессия (`fcs2`) |
| 12 | `fscp.v2.sent` | `FscpV2SentDto` | собранный и сохранённый `fscp2:` wire (`fcs2`) |
| 13 | `fscp.v2.received` | `FscpV2ReceivedDto` | вердикт `fscp.v2.receiveDm` (`fcs2`) |
| 14 | `fscp.v2.bundles` | `FscpV2DeviceBundlesDto` | публичные §3.2 бандлы устройства: `pendingBundle` (enrollment) и `activeBundle` (approved) (`fcs2`) |
| 15 | `fscp.v2.safetyNumber` | `FscpV2SafetyNumberDto` | §9 safety number: 128 lowercase hex SHA-512 (`fcs2`) |
| 16 | `fscp.v2.sendRetry` | `FscpV2SendRetryDto` | решение retry/ack для сохранённого wire; точный wire — только у `retryPersistedWire` (`fcs2`) |
| 17 | `fscp.v2.deviceApproval` | `FscpV2DeviceApprovalDto` | обе половины подписи approving device для нового enrollment (`fcs2`) |
| 18 | `fscp.v2.receivedPreview` | `FscpV2ReceivedDto` | тот же вердикт приёма, что у `fscp.v2.receiveDm`, вычисленный без записи в стор (`fcs2`) |
| 19 | `fscp.v2.d2dApplied` | `FscpV2D2dAppliedDto` | redacted итог `fscp.v2.applyD2dEnvelope`: `recoveryRequestId` и `epochsApplied` (`fcs2`) |
| 20 | `fscp.v2.bootstrapOutcome` | `FscpV2BootstrapOutcomeDto` | closed outcome `fscp.v2.bootstrapEpoch`: `bootstrapped` с новым epoch или `rejected` с closed-кодом; passphrase не пересекает bridge (`fcs2`) |
| 21 | `fscp.v2.d2dTargetPrepared` | `FscpV2D2dTargetPreparedDto` | проверенные ids цели и 64-символьный lowercase hex fingerprint для подтверждения перед сборкой recovery envelope (`fcs2`) |
| 22 | `fscp.v2.d2dEnvelopeBuilt` | `FscpV2D2dEnvelopeBuiltDto` | публичный `DeviceToDeviceRecoveryEnvelopeV2` для `POST .../recover-key`; приватные ключи, ratchet state и approval token не пересекают bridge (`fcs2`) |
| 23 | `fscp.v2.backupOutcome` | `FscpV2BackupOutcomeDto` | redacted итог `fscp.v2.restoreKeyBackup` / `fscp.v2.rotateKeyBackupPassphrase`: `restored` с `epochsApplied`, `rotated` с `backupRevision`, `missing` без счётчиков, `rejected` с closed-кодом; пароли не возвращаются (`fcs2`) |
| 24 | `fscp.v2.deviceProof` | `FscpV2DeviceProofDto` | per-request device proof §3.4: `requestId`, `deviceUuid`, `timestampUnixSeconds`, `nonceBase64Url` (16 B), обе гибридные подписи над exact method/pathAndQuery; приватные ключи не пересекают bridge (`fcs2`) |
| 25 | `session.auth` | `SessionAuthResultDto` | token-free результат `session.*` (кроме `sign_out`): `requestId`, `status`, `errorCode`; emitted перед `command.completed` (§2.5) |
| 26 | `api.response` | `BridgeApiResponseDto` | ответ `api.request`, а также typed-completion `api.upload`/`api.download` (`body = null`); emitted перед `command.completed` (§2.5) |

- Типизированный результат асинхронной команды (`fscp.bootstrap`/`fscp.epoch`/…/`fscp.v2.DeviceProof`,
  `session.auth`, `api.response`) приходит отдельным событием непосредственно перед
  `command.completed`; оба replay-ятся при идемпотентном повторе `requestId`. Для `session.*`/`api.*`
  изменённый `session.state` идёт перед typed-событием: `session.state` → `session.auth`/
  `api.response` → `command.completed`.
- events 10–24 выдаёт только `fcs2`-сборка; сборка без `fcs2` биты маски принимает (номер в ABI
  закреплён), но такие события не эмитит никогда. События 25–26 доступны всегда.

## 2. Command ABI

```c
int32_t ffi_command(uint32_t kind, uint64_t request_id, const uint8_t *payload, size_t len);
int32_t ffi_cancel(uint64_t request_id);
```

- Completion/reject приходят событием `{ request_id, status, payload_version, payload }`.
- `request_id` уникален на процесс; команда не блокирует UI-поток; duplicate `request_id` идемпотентен.
- Null/overflow/alignment и переполнение очереди — явные коды.
- Команды и события используют один `FFI_ABI` на крейт.
- Синхронные команды (`bridge.handshake`, `state.snapshot`, `bridge.ping`, `session.sign_out` без
  payload, `transport.response`) исполняются в вызывающем потоке и не блокируют его.
- Асинхронные команды (`fscp.resolve`, `fscp.syncOnLogin`, `fscp.checkEpoch`,
  `fscp.materialStatus`, `fscp.clearMaterial`, `fscp.wipeMaterial`, все `session.*` кроме
  `session.sign_out`, `api.request`/`api.upload`/`api.download`) валидируют payload,
  фиксируются как in-flight и исполняются worker-потоками: `ffi_command` возвращает `FFI_OK` до
  результата. `fscp.*`, `fscp.v2.*` и `session.*` идут строго последовательно на одном
  FIFO-потоке `flora-ffi-worker`; `api.request`/`api.upload`/`api.download` — на выделенном пуле
  из `FFI_API_WORKER_THREADS = 4` потоков `flora-ffi-api-0..3` с общей FIFO-очередью. Общий
  лимит — не более `FFI_ASYNC_INFLIGHT_LIMIT` (8) одновременно; следующая — `FFI_BACKPRESSURE`.
  Все команды используют общий `ffi_cancel`, идемпотентный replay, `finish`/bounded backpressure
  и порядок событий `session.state` → typed → `command.completed` (§2.5); потоки пула не читают
  и не пишут transport-seam `CURRENT_REQUEST` и не трогают FSCP-фасад.
- `session.sign_out` очищает сессию и host TokenStore (ошибка очистки — `rejected` +
  `FFI_HOST_ERROR`), с payload `SessionSignOutRequest` исполняет стирание материала на worker-е
  и завершается только после него (§2.2); без payload команда синхронна и материал не трогает.
  Повторный `sign_out` идемпотентен: за сессией не остаётся скрытого состояния, а незавершённое
  стирание возобновляется тем же `request_id`; `FFI_BACKPRESSURE` не меняет ни сессию, ни
  материал.
- `ffi_cancel` завершает in-flight асинхронную команду статусом `cancelled` (без result-события);
  ожидание транспорта прерывается; результат, который успел появиться, отбрасывается.
  Завершённый `request_id` — no-op, неизвестный — `FFI_UNKNOWN_REQUEST`.
- Типизированный результат асинхронной команды приходит отдельным событием
  (`fscp.bootstrap`/`fscp.epoch`/…/`fscp.v2.deviceProof`, `session.auth`, `api.response`)
  непосредственно перед `command.completed`; оба replay-ятся при идемпотентном повторе
  `request_id`. Для `session.*`/`api.*` изменённый `session.state` идёт перед typed-событием.
  Полная таблица команд — §2.3, граница хоста — §2.5.

### 2.1. Host transport seam

Ядро не ходит в сеть: транспорт — порт, который реализует host glue.

- Event `transport.request` (`BridgeTransportRequestDto`): `transportId`, `operation` из закрытой
  таблицы (`e2eState`, `keyBackup.get`, `keyBackup.put`, `agreementKey.put`, `userAgreementKey`,
  `epochCheck`, `postEpochs`), `subject` (owner uuid только для `userAgreementKey`), `body` —
  JSON-текст и, начиная с bridge v14, nullable `method`, `pathAndQuery`, `deviceProof`.
- Command `transport.response` (`BridgeTransportResponseDto`): `transportId`, `outcome`
  (`ok`/`network`/`timeout`/`protocol`), `status` (nullable, 100..=599) и `body` (nullable).
  `ok` требует `status`; `network`/`timeout`/`protocol` не несут `status`/`body`.
- Host владеет origin, путями (`/api/messaging/e2e/*`, `/api/messaging/e2e/epochs` (POST),
  `/api/auth/me/e2e-public-key`, `/api/auth/users/{uuid}/e2e-public-key`, `/api/fscp/epoch-check`),
  авторизацией и HTTP-таймаутом. Когда ядро само оркестрирует защищённый вызов (`postEpochs`,
  `keyBackup.get`, `keyBackup.put`), оно подписывает proof (§3.4) над точными uppercase
  `method` и `pathAndQuery` (с query `deviceUuid`) и передаёт их плюс `deviceProof` в DTO; хост
  отправляет эти method/path/query дословно и кладёт `deviceProof` в заголовок
  `X-Flora-Device-Proof`. В остальных случаях три поля явно `null`; хост строит прежний путь сам.
- Ядро ждёт ответ не дольше `FFI_TRANSPORT_TIMEOUT_MS` (30 s); отсутствие ответа — transient
  transport failure, а не потеря состояния.

### 2.2. Local material lifecycle

Профиль FSCP живёт за фасадом (`flora-client-native`); bridge видит только token-free статус.
Приватного материала (ключей, backup-тела) и сгенерированных passphrase в payload нет ни в одну
сторону; пользовательский пароль аккаунта передаётся только в явных v12-командах
(`fscp.v2.bootstrapEpochWithPassword`, `fscp.v2.restoreKeyBackup`,
`fscp.v2.rotateKeyBackupPassphrase`), не возвращается в событиях/outcome и не логируется.

- `fscp.materialStatus` (payload — bridge `FscpMaterialRequest`): ответ — событие
  `fscp.material` (`FscpMaterialEventDto`) непосредственно перед `command.completed`:
  `requestId`, `ownerNorm`, `hasLocalMaterial`, `deviceUuidFromServer` (nullable),
  `hasDevicePair`. Декодирование профиля важно: битый record — `rejected` + `FFI_FSCP_ERROR`, а не
  `hasLocalMaterial: false`.
- `fscp.clearMaterial` (`FscpMaterialRequest`): стирает профиль одного owner-а; идемпотентна;
  результата кроме `command.completed` нет.
- `fscp.wipeMaterial` (без payload): стирает все профили; также завершается только `command.completed`.
- Все три — асинхронные: очередь и in-flight limit общие с `fscp.resolve`/`syncOnLogin`/`checkEpoch`;
  `ffi_cancel` до начала исполнения даёт `cancelled` без стирания, отмена во время стирания —
  `cancelled` после его завершения.
- `session.sign_out` очищает host TokenStore и локальную сессию (токены, pending login,
  незавершённые registration/reset-токены), эмитит `session.state` (`anonymous`) и принимает
  **опциональный** `SessionSignOutRequest`: `wipeLocalMaterial` стирает профиль `ownerUserUuid`
  или все профили при `null`; completion приходит только после стирания (аналог web lock/logout
  wipe в P6-2h). Пустой payload — сессия и токены очищаются, локальный FSCP-материал остаётся.
- Добавление additive: номера событий/команд v1–v2 не менялись, `FFI_ABI_VERSION` остаётся 1,
  revision контракта — `BRIDGE_SCHEMA_VERSION`. Версия 3 добавила material lifecycle
  (status/clear/wipe и опциональный sign-out wipe), версия 4 — FCS-2 directed-session surface
  (§2.4); версии 5–11 — device-bundle read surface, safety number v2/exact-wire send retry,
  device-approval, D54-вердикт на `fscp.v2.received`, D2D recovery apply, mobile-first bootstrap
  первой v2 epoch и D2D-источник восстановления с активного устройства (там же).

### 2.3. Command kinds

Номер — часть ABI; значения 1–43 закреплены. Payload — закрытый bridge-DTO (§2.4); превышение
`FFI_MAX_PAYLOAD` даёт `FFI_PAYLOAD_TOO_LARGE` до разбора.

| kind | команда | payload | исполнение | результат |
|---|---|---|---|---|
| 1 | `bridge.handshake` | `BridgeHandshake` | синхронно | `bridge.ready` (+ `session.state`) + `command.completed` |
| 2 | `state.snapshot` | `StateSnapshotRequest` | синхронно | `state.snapshot` — он же completion (`requestId` внутри события) |
| 3 | `session.sign_out` | опциональный `SessionSignOutRequest` | синхронно; wipe — на worker-е | `command.completed` после стирания (§2.2) |
| 4 | `bridge.ping` | нет | синхронно | `command.completed` (latency probe) |
| 5 | `fscp.resolve` | `FscpResolveRequest` | асинхронно | `fscp.bootstrap` → `command.completed` |
| 6 | `fscp.syncOnLogin` | `FscpSyncOnLoginRequest` | асинхронно | `fscp.bootstrap` → `command.completed` |
| 7 | `fscp.checkEpoch` | `FscpCheckEpochRequest` | асинхронно | `fscp.epoch` → `command.completed` |
| 8 | `transport.response` | `BridgeTransportResponseDto` | синхронно | `command.completed` |
| 9 | `fscp.materialStatus` | `FscpMaterialRequest` | асинхронно | `fscp.material` → `command.completed` |
| 10 | `fscp.clearMaterial` | `FscpMaterialRequest` | асинхронно | `command.completed` |
| 11 | `fscp.wipeMaterial` | нет | асинхронно | `command.completed` |
| 12 | `fscp.v2.materialEnsure` | `FscpV2MaterialEnsureRequest` | асинхронно, `fcs2` | `fscp.v2.material` → `command.completed` |
| 13 | `fscp.v2.establishOutbound` | `FscpV2EstablishOutboundRequest` | асинхронно, `fcs2` | `fscp.v2.session` → `command.completed` |
| 14 | `fscp.v2.establishInbound` | `FscpV2EstablishInboundRequest` | асинхронно, `fcs2` | `fscp.v2.session` → `command.completed` |
| 15 | `fscp.v2.sendDm` | `FscpV2SendDmRequest` | асинхронно, `fcs2` | `fscp.v2.sent` → `command.completed` |
| 16 | `fscp.v2.receiveDm` | `FscpV2ReceiveDmRequest` | асинхронно, `fcs2` | `fscp.v2.received` → `command.completed` |
| 17 | `fscp.v2.deviceBundles` | `FscpV2DeviceBundlesRequest` | асинхронно, `fcs2` | `fscp.v2.bundles` → `command.completed` |
| 18 | `fscp.v2.safetyNumber` | `FscpV2SafetyNumberRequest` | асинхронно, `fcs2` | `fscp.v2.safetyNumber` → `command.completed` |
| 19 | `fscp.v2.sendRetry` | `FscpV2SendRetryRequest` | асинхронно, `fcs2` | `fscp.v2.sendRetry` → `command.completed` |
| 20 | `fscp.v2.signDeviceApproval` | `FscpV2SignDeviceApprovalRequest` | асинхронно, `fcs2` | `fscp.v2.deviceApproval` → `command.completed` |
| 21 | `fscp.v2.receivePreview` | `FscpV2ReceiveDmRequest` | асинхронно, `fcs2` | `fscp.v2.receivedPreview` → `command.completed` |
| 22 | `fscp.v2.applyD2dEnvelope` | `FscpV2ApplyD2dEnvelopeRequest` | асинхронно, `fcs2` | `fscp.v2.d2dApplied` → `command.completed` |
| 23 | `fscp.v2.bootstrapEpoch` | `FscpV2BootstrapEpochRequest` | асинхронно, `fcs2` | `fscp.v2.bootstrapOutcome` → `command.completed` |
| 24 | `fscp.v2.prepareD2dTarget` | `FscpV2PrepareD2dTargetRequest` | асинхронно, `fcs2` | `fscp.v2.d2dTargetPrepared` → `command.completed` |
| 25 | `fscp.v2.sendD2dRecovery` | `FscpV2SendD2dRecoveryRequest` | асинхронно, `fcs2` | `fscp.v2.d2dEnvelopeBuilt` → `command.completed` |
| 26 | `fscp.v2.bootstrapEpochWithPassword` | `FscpV2BootstrapEpochWithPasswordRequest` | асинхронно, `fcs2` | `fscp.v2.bootstrapOutcome` → `command.completed` |
| 27 | `fscp.v2.restoreKeyBackup` | `FscpV2RestoreKeyBackupRequest` | асинхронно, `fcs2` | `fscp.v2.backupOutcome` → `command.completed` |
| 28 | `fscp.v2.rotateKeyBackupPassphrase` | `FscpV2RotateKeyBackupPassphraseRequest` | асинхронно, `fcs2` | `fscp.v2.backupOutcome` → `command.completed` |
| 29 | `fscp.v2.signDeviceProof` | `FscpV2SignDeviceProofRequest` | асинхронно, `fcs2` | `fscp.v2.deviceProof` → `command.completed` |
| 30 | `session.sign_in` | `SessionSignInRequest` | асинхронно | `session.auth` (+ `session.state` при смене) → `command.completed` (§2.5) |
| 31 | `session.two_factor_password` | `SessionTwoFactorPasswordRequest` | асинхронно | `session.auth` → `command.completed` |
| 32 | `session.two_factor_code` | `SessionTwoFactorCodeRequest` | асинхронно | `session.auth` → `command.completed` |
| 33 | `session.register` | `SessionRegisterRequest` | асинхронно | `session.auth` → `command.completed` |
| 34 | `session.register_verify` | `SessionRegisterVerifyRequest` | асинхронно | `session.auth` (+ `session.state`) → `command.completed` |
| 35 | `session.register_cancel` | `SessionRegisterCancelRequest` | асинхронно | `session.auth` → `command.completed` |
| 36 | `session.password_reset_start` | `SessionPasswordResetStartRequest` | асинхронно | `session.auth` → `command.completed` |
| 37 | `session.password_reset_verify` | `SessionPasswordResetVerifyRequest` | асинхронно | `session.auth` → `command.completed` |
| 38 | `session.password_reset_complete` | `SessionPasswordResetCompleteRequest` | асинхронно | `session.auth` → `command.completed` |
| 39 | `session.complete_profile` | `SessionCompleteProfileRequest` | асинхронно | `session.auth` (+ `session.state`) → `command.completed` |
| 40 | `session.refresh` | пустой payload | асинхронно | `session.auth` (+ `session.state`) → `command.completed` |
| 41 | `api.request` | `BridgeApiRequestDto` | асинхронно | `api.response` (+ `session.state` при auto-refresh) → `command.completed` |
| 42 | `api.upload` | `BridgeApiUploadRequestDto` | асинхронно | `api.response` (`body = null`) → `command.completed` |
| 43 | `api.download` | `BridgeApiDownloadRequestDto` | асинхронно | `api.response` (`body = null`) → `command.completed` |

#### FCS-2 (`fcs2`) behavior

- **Feature gate.** Номера 12–29 закреплены в ABI-таблице, но исполняются только в `fcs2`-сборке;
  без неё тот же номер даёт `FFI_UNSUPPORTED_KIND` (−3), номер не переиспользуется и не
  смягчается до no-op (`an_unknown_command_kind_is_refused` в `flora_client_ffi/src/lib.rs`).
- **Execution.** Команды идут на единый `flora-ffi-worker` (не на пул `api.*`, порядок команд
  сохраняется), подчиняются общему in-flight limit (`FFI_ASYNC_INFLIGHT_LIMIT` = 8, далее
  `FFI_BACKPRESSURE`) и `ffi_cancel`; payload валидируется против bridge-DTO до запуска,
  битый payload — `rejected`/`FFI_INVALID_ARGUMENT` без записи в стор
  (`malformed_v2_payloads_are_rejected_before_any_write`).
- **Results.** `materialEnsure` идемпотентна: материал генерируется один раз, повторный вызов
  возвращает уже сохранённые ids (`hasMaterial: true`) — первый spec wins, поэтому хост сам сверяет
  `deviceUuid`/`keyEpochId` ответа с запрошенными. `establishOutbound`/`establishInbound` возвращают
  `sessionId`; `handshake` не `null` только у исходящей сессии — блок, который обязан объявить
  первый `fscp2:`-wire. `sendDm` возвращает точный wire, который хост загружает без изменений.
  `receiveDm` — `opened`/`stored`/`dropped`/`rejected`; `plaintextJson` есть только у
  `opened`/`stored`, `rejection` — только у `rejected`. `identityVerdict`/`senderIdentity` не-null
  ровно у `opened`, чей проверенный конверт нёс `senderDeviceKeyBundle`: вердикт `bound`
  (anchor совпал) или `firstContact` (anchor отсутствовал) и публичные половины проверенной
  account identity; у bundle-less/replay/stored/duplicate/dropped/rejected — оба `null`.
  Rebind — ошибка приёма, не значение вердикта: `command.completed` `rejected` с
  `FFI_FSCP_IDENTITY_REBIND` (−12) без result-события. `receivePreview` принимает тот же
  `FscpV2ReceiveDmRequest` и отвечает тем же `FscpV2ReceivedDto`, что `receiveDm`: на момент среза
  142a новых DTO не было (`BRIDGE_SCHEMA_VERSION` оставался 8, `BRIDGE_ABI_VERSION` — 1; v9
  добавляет отдельную D2D-поверхность, §2.4). Ядро считает вердикт против копии
  receive-состояния и не пишет в базовый стор — ни replay-строки, ни сессии, ни D54-anchor;
  последующий `receiveDm` того же wire по-прежнему `opened`/`firstContact`/`bound`, а не `stored`;
  ошибки те же, включая rebind −12. `deviceBundles` отдаёт оба публичных §3.2
  бандла сохранённого материала (`pendingBundle` без `accountIdentity`, `activeBundle` с ним);
  отсутствие материала — `rejected` + `FFI_FSCP_ERROR` без result-события. `safetyNumber` считает
  §9 number ядром от двух публичных identity-пар и возвращает ровно 128 lowercase hex; порядок
  `first`/`second` не важен, битая identity — `rejected` + `FFI_FSCP_ERROR`. `sendRetry` применяет
  kernel-политику §7.16a/D37/D42 к сохранённому wire: `transportFailure` → `retryPersistedWire` с
  точным сохранённым `fscp2:` текстом, `acked` → `clearStored`, `recipientsIncomplete` → `rebuild`
  с `newMessageUuid`, `rejected`/`messageUuidConflict` → `fail` с `code`; `newMessageUuid`/`wire`/
  `code` — явный `null`, когда действие их не несёт. Исход `rejected` — защитный: он ставится
  только на неизвестный вердикт ядра; отказ самого ядра приходит как `command.completed`
  `rejected` + `FFI_FSCP_ERROR` без result-события. `signDeviceApproval` подписывает точный
  preimage §3.4 ключами approving device из stored material и возвращает обе половины подписи;
  статус approval device вне `active|pending|revoked` — `rejected` без result-события.
- **Граница секретов.** Через bridge в обе стороны не проходят приватные ключи, ratchet state и
  plaintext исходящего сообщения; plaintext входящего приходит только как исход `receiveDm`. Это
  правило то же, что для v1 material lifecycle (§2.2), и закреплено схемой (§2.4).
- **Store lifecycle.** Runtime держит v2-сторы по owner
  (`BTreeMap<owner, Arc<V2StoreSlot>>`); `session.sign_out` с `wipeLocalMaterial` снимает стор до
  `command.completed`, пустой payload сохраняет материал (`signing_out_with_wipe_clears_the_v2_store`).
  При настроенном host-хранилище (`flora_ffi_set_state_host` — `seal`/`unseal`/`free_bytes`;
  `flora_ffi_set_state_dir` — приватный каталог) слот гидратируется из sealed-документа перед
  первой v2-командой owner-а и пересохраняется после каждой мутирующей v2-команды. Документ —
  версионированный JSON всего `NativeV2Stores` (material, sessions, replay, outbox, applied epochs,
  pending bootstrap/rotation), пишется атомарным temp+rename в
  `<dir>/flora_v2_state/<hex(owner)>.sealed` (`0o600`; Android — `noBackupFilesDir`) и шифруется
  хостом (Android: AES-256-GCM ключ `AndroidKeyStore`, AAD — owner). Plaintext, ключи и sealing-
  ключ не пересекают JS-мост: вызовы идут напрямую Rust ↔ host callbacks. Отсутствие файла —
  первый старт; битый, изменённый или чужой блоб — fail-closed (`rejected`, без сброса в пустое
  состояние); wipe удаляет файл и помечает слот, чтобы завершение in-flight job не записало
  стёртое состояние. Без host callbacks/каталога поведение прежнее — in-memory.
- **Failures.** Сбой до типизированного исхода (fault стора, отказ энтропии, отказ бандла) —
  `command.completed` со статусом `rejected` и `FFI_FSCP_ERROR` (−11); диагностическая строка — только
  для логов, typed-статус приходит result-событием, когда операция до него дошла. Исключение —
  D54 identity rebind на `fscp.v2.receiveDm`: проверенный sender bundle несёт другую account
  identity, чем anchor того же `(senderUserUuid, keyEpochId)`, поэтому команда завершается
  `command.completed` `rejected` с `FFI_FSCP_IDENTITY_REBIND` (−12) и без result-события; wire не
  расшифровывается, plaintext не возникает, ничего не записывается. Код −12 зарезервирован только
  за этой командой, generic-отказ остаётся −11.
- **Bootstrap.** `fscp.v2.bootstrapEpoch` (23) — mobile-first создание первой v2 primary epoch:
  ядро само генерирует genesis material и backup passphrase (внутри Rust, passphrase не пересекает
  bridge), отправляет точный `POST .../epochs` через `transport.request` с `operation:
  "postEpochs"` и применяет epoch к owner-стору; ответ — событие `fscp.v2.bootstrapOutcome` (20) с
  closed `status`/`code` и инвариантом §2.4. Транспортный сбой — `command.completed` `rejected` +
  `FFI_FSCP_ERROR` без result-события (pending сохраняется для повтора).
- **D2D recovery source.** `fscp.v2.prepareD2dTarget` (24) — локальный resolve/fingerprint цели
  §10.4 по публичной registry-вью (target bundle/status, опциональные approve record и
  approver bundle/status); стор не требуется, наружу уходят `deviceUuid`, `deviceKeyId` и
  `fingerprintHex` (64 lowercase hex). `fscp.v2.sendD2dRecovery` (25) — сборка публичного
  `DeviceToDeviceRecoveryEnvelopeV2` из material/epoch-стора owner-а по подтверждённому
  `confirmationHex`; неверный fingerprint или revoked target отклоняются ядром без
  result-события (`FFI_FSCP_ERROR`). `trustedDeviceApprovalToken` намеренно не входит в
  bridge-запрос: хост хранит его у себя и отправляет рядом с envelope в `POST .../recover-key`.
  Нарушение пары `approverBundle` ↔ `approverStatus` и malformed payload отклоняются на границе
  `FFI_INVALID_ARGUMENT` до помещения в worker.
- **Replay.** Завершённый `requestId` повторно отдаёт то же result-событие и `command.completed`
  (`a_completed_v2_request_id_replays_its_event`).
- **Password-backed backup (v12).** `fscp.v2.bootstrapEpochWithPassword` (26) — вариант bootstrap
  (23) с `accountPassword` пользователя и `accountState`/`accountRecoverySessionId`: первая
  epoch/backup шифруется паролем аккаунта; при `locked`/`activeNewEpoch` обязателен свежий
  recovery session (native проверяет `check_proof_presence`), пустой пароль —
  `FFI_INVALID_ARGUMENT`. `fscp.v2.restoreKeyBackup` (27) открывает серверный backup паролем
  аккаунта через `keyBackup.get` и применяет восстановленные epochs к owner-стору (нужен
  локальный material той же epoch); `fscp.v2.rotateKeyBackupPassphrase` (28) перешифровывает
  серверный backup со старого пароля на новый через `keyBackup.put`. Обе отвечают событием
  `fscp.v2.backupOutcome` (23): `restored` (`epochsApplied != null`), `rotated`
  (`backupRevision != null`), `missing` (оба null) или `rejected` (`code != null`). Пароли —
  пользовательский ввод, пересекают bridge только в payload команд, не возвращаются в
  событиях/ошибках и не логируются. Настройка `requireNewDeviceApproval` принадлежит Auth: по
  умолчанию выключена — устройство после ввода пароля получает доступ и восстанавливает backup;
  включённая требует подтверждения с доверенного устройства (active-устройство текущей primary
  v2 epoch), переключается только с доверенного устройства + email-код, а при сбросе пароля с
  недоверенного устройства действует reset-маркер: устройство сброса trusted до следующей
  primary epoch, остальные устройства отозваны, сессии завершены, настройка не меняется.

### 2.4. Bridge schema v14–v15

Schema — `artifacts/contracts/bridge/bridge.schema.json` (`x-bridge-version: 15`), Rust-константа
`BRIDGE_SCHEMA_VERSION = 15` в `flora-client-bridge-contracts`; `BRIDGE_ABI_VERSION = 2` (C-конверт
остаётся `FFI_ABI_VERSION` = 1). DTO генерируются из схемы
(`cargo run -p flora-contracts-schema -- generate`), ручные зеркала запрещены. Handshake
принимает bridge ABI N и N−1 (2 и 1), любое другое значение — `FFI_UNSUPPORTED_ABI_VERSION`
без downgrade; `bridge.ready` эхом возвращает принятый handshake.

- Аддитивная цепь: v2 — асинхронные результаты FSCP и transport seam, v3 — material lifecycle и
  опциональный sign-out wipe, v4 — FCS-2 directed-session surface (`fscp.v2.*` с событиями
  material/session/sent/received), v5 — read surface device-бандлов (`fscp.v2.deviceBundles` с
  событием `fscp.v2.bundles`), v6 — safety number v2 и exact-wire send retry, v7 — подпись
  device-approval, v8 — проверенная sender identity и D54-вердикт на `fscp.v2.received`, v9 —
  применение D2D recovery envelope (`fscp.v2.applyD2dEnvelope`/`fscp.v2.d2dApplied`), v10 —
  mobile-first bootstrap первой v2 primary epoch (`fscp.v2.bootstrapEpoch`/`fscp.v2.bootstrapOutcome`)
  и операция транспорта `postEpochs`, v11 — D2D-источник восстановления с активного устройства
  (`fscp.v2.prepareD2dTarget`/`fscp.v2.d2dTargetPrepared` и
  `fscp.v2.sendD2dRecovery`/`fscp.v2.d2dEnvelopeBuilt`), v12 — password-backed backup и
  опциональное подтверждение новых устройств (`fscp.v2.bootstrapEpochWithPassword`,
  `fscp.v2.restoreKeyBackup`/`fscp.v2.rotateKeyBackupPassphrase` с событием
  `fscp.v2.backupOutcome`), v13 — per-request device proof (`fscp.v2.signDeviceProof`/команда 29
  и `fscp.v2.deviceProof`/событие 24 с DTO `FscpV2SignDeviceProofRequest`/`FscpV2DeviceProofDto`),
  v14 — nullable `method`/`pathAndQuery`/`deviceProof` на `BridgeTransportRequestDto` (закрытые
  7 полей, явные `null` для старых операций) для core-оркестрированных защищённых запросов.
  Ранние DTO, kind-номера и layouts не менялись.
- Новые `$defs` v12: enum `FscpV2BootstrapFlowState` (`notInitialized|locked|activeNewEpoch`);
  `FscpV2BootstrapEpochWithPasswordRequest` (закрытый: поля `FscpV2BootstrapEpochRequest` плюс
  `accountState`, `accountRecoverySessionId`: string|null и `accountPassword`);
  `FscpV2RestoreKeyBackupRequest` (закрытый: `ownerUserUuid`, `password`, `primaryKeyEpochId`);
  `FscpV2RotateKeyBackupPassphraseRequest` (закрытый: `ownerUserUuid`, `oldPassword`,
  `newPassword`, `updatedAt`); enum `FscpV2BackupOutcomeStatus` (`restored|rotated|missing|rejected`);
  enum `FscpV2BackupOutcomeCode` (`unreadable|revisionBelowWatermark|revisionBelowPin|epochMismatch|
  revisionConflict|malformed|deviceMaterial|unknown`) и `FscpV2BackupOutcomeDto` (закрытый:
  `requestId`, `ownerUserUuid`, `status`, `epochsApplied`: number|null, `backupRevision`: number|null,
  `code`: closed-код|null). Инвариант исхода: `restored` ⇒ `epochsApplied != null`, остальные два
  null; `rotated` ⇒ `backupRevision != null`, остальные null; `missing` ⇒ все три null;
  `rejected` ⇒ `code != null`, оба счётчика null (валидируется мостом и TS). Команды 26
  (`fscp.v2.bootstrapEpochWithPassword`), 27 (`fscp.v2.restoreKeyBackup`), 28
  (`fscp.v2.rotateKeyBackupPassphrase`) и событие 23 (`fscp.v2.backupOutcome`); `COUNT = 23`,
  `all_events_mask = 0x7fffff`, `FFI_ABI_VERSION` — 1.
- Native v12: `NativeV2BootstrapRequest` получил `account_state`/`account_recovery_session_id` и
  приватный `account_password` (ручной redacted `Debug`), `bootstrap_epoch_v2_native` использует
  переданный пароль (пустой — `malformed`, без пароля — прежний random passphrase);
  `restore_key_backup_v2_native` вызывает `restore_key_backup_v2`, применяет recovered epochs к
  owner-стору и требует material той же `primaryKeyEpochId`; `rotate_key_backup_passphrase_v2_native`
  перешифровывает backup через `reseal_key_backup_v2`. Транспортные операции `keyBackup.get`/
  `keyBackup.put` идут через host seam; на mobile хост отправляет их на
  `/api/messaging/e2e/key-backup` (GET/POST).
- Новые `$defs` v11: enum `FscpV2StoredDeviceStatus` (`pending|active|revoked`);
  `FscpV2PrepareD2dTargetRequest` (закрытый: `userUuid`, `keyEpochId`, `targetDeviceUuid`,
  `targetDeviceKeyId`, `targetBundle` — JSON-объект, `targetStatus`, `approveRecord`: object|null,
  `approverBundle`: object|null, `approverStatus`: `FscpV2StoredDeviceStatus|null`);
  `FscpV2D2dTargetPreparedDto` (закрытый: `requestId`, `deviceUuid`/`deviceKeyId` — непустые
  строки, `fingerprintHex` — ровно 64 lowercase hex); `FscpV2SendD2dRecoveryRequest` (закрытый:
  `ownerUserUuid`, `userUuid`, `keyEpochId`, `targetDeviceUuid`, `targetDeviceKeyId`,
  `targetBundle`, `targetStatus`, `approveRecord`, `approverBundle`, `approverStatus`,
  `recoveryRequestId`, `confirmationHex` — 12 полей; поля `trustedDeviceApprovalToken` нет:
  токен остаётся у хоста и уходит в `POST .../recover-key` отдельно) и
  `FscpV2D2dEnvelopeBuiltDto` (закрытый: `requestId`, `recoveryRequestId` — непустая строка,
  `envelope` — точный публичный `DeviceToDeviceRecoveryEnvelopeV2` JSON-объект). Инвариант пары:
  `approverBundle` и `approverStatus` присутствуют или `null` вместе (генерируемый serde его не
  выражает; отклоняется в `runtime.rs` как `FFI_INVALID_ARGUMENT` и повторно ядром). Команды 24
  (`fscp.v2.prepareD2dTarget`) и 25 (`fscp.v2.sendD2dRecovery`), события 21
  (`fscp.v2.d2dTargetPrepared`) и 22 (`fscp.v2.d2dEnvelopeBuilt`); `COUNT = 22`,
  `all_events_mask = 0x3fffff`, `FFI_ABI_VERSION` — 1.
- Native v11: `prepare_d2d_target_v2_native` работает поверх локального адаптера публичных
  полей запроса и не открывает ни material, ни owner-стор; `NativeV2Stores::send_d2d_recovery`
  повторяет web-порт `send_d2d_recovery_with_rng` (material/epoch owner-а, `applied_epochs`,
  DM-метаданные сохранённых сессий, salt 32 B/nonce 24 B из fail-closed OS CSPRNG,
  `D2dUserConfirmationV2::confirmed(confirmationHex)`, `build_d2d_recovery_v2`) и отдаёт только
  публичный envelope; ошибки ядра — `command.completed` `rejected` + `FFI_FSCP_ERROR` без
  result-события.
- Новые `$defs` v10: `FscpV2BootstrapEpochRequest` (закрытый: `ownerUserUuid`, `deviceUuid`,
  `newKeyEpochId`, `idempotencyKey`, `uxConfirmationId`, `signedPreKeyId`, `oneTimePreKeyIds` —
  0..=48 уникальных UUID-строк, `backupKeyId`, `createdAt`, `updatedAt`; ни одного поля
  passphrase/token/secret), `FscpV2BootstrapOutcomeDto` (закрытый: `requestId`, `ownerUserUuid`,
  `status`: `bootstrapped|rejected`, `newKeyEpochId`: string|null, `code`: closed код или null),
  enum `FscpV2BootstrapStatus` (`bootstrapped|rejected`) и enum `FscpV2BootstrapOutcomeCode`
  (`notAllowed|stepUpRequired|revisionConflict|epochMismatch|identityConflict|unsupportedVersion|
  kdfNotAllowed|unknown`); в `BridgeTransportOperation` добавлена операция `postEpochs`. Инвариант
  исхода: `bootstrapped` ⇒ `newKeyEpochId != null` и `code == null`; `rejected` ⇒
  `newKeyEpochId == null` и `code != null` (проверяется валидатором моста и TS-слоем). Команда 23
  (`fscp.v2.bootstrapEpoch`) и событие 20 (`fscp.v2.bootstrapOutcome`); `COUNT = 20`,
  `all_events_mask = 0xfffff`, `FFI_ABI_VERSION` — 1.
- Mobile-first bootstrap (`fcs2`): `flora_client_native::bootstrap_epoch_v2_native` для
  `NativeV2Stores` повторяет web-оркестрацию `bootstrap_epoch_with`: pending bootstrap сначала
  ретраится через API, иначе `check_proof_presence(NotInitialized)`, `clear_device_material` +
  `ensure_device_material` (genesis material из fail-closed OS CSPRNG),
  `BackupAccountIdentityKeysV2`/`RotationDevicePublicKeysV2` (`preview_key: None`),
  `BackupSealParamsV2::backup_defaults` (16 B salt, 24 B nonce), 32-байтовый root key и passphrase
  32 random bytes → unpadded base64url. Passphrase генерируется внутри Rust, живёт в `Zeroizing`
  только для seal-вызова ядра и не возвращается в outcome/event/logs и не пересекает bridge.
  Исход `POST /api/messaging/e2e/epochs` идёт через host transport seam операцией `postEpochs`
  (`transport.request` → `transport.response`): `200/201/204` → accepted; `4xx` с JSON
  `{"code":"messaging.e2e...."}` классифицируется `classify_epoch_rotation_code_v2` (неизвестный
  код → `unknown`); сеть/таймаут/протокол → `TransportError`, pending остаётся для повтора.
  `bootstrapped` применяет epoch/device record в `NativeV2Stores` (active bundle genesis-устройства
  доступен через `deviceBundles`), `rejected` историю не меняет (терминальный `notAllowed` снимает
  и pending, и genesis material отклонённой попытки). Непринятый bootstrap (pending-запись плюс
  genesis material после транспортного или протокольного сбоя) не считается опубликованным
  материалом: `fscp.v2.deviceBundles` отвечает отказом, а `fscp.v2.materialEnsure` для другой
  серверной epoch сбрасывает такую пару и генерирует материал заново. Отказ до типизированного исхода (сеть, malformed spec) — `command.completed` `rejected`
  + `FFI_FSCP_ERROR` (−11) без result-события.
- Новые `$defs` v9: `FscpV2ApplyD2dEnvelopeRequest` (закрытый: `ownerUserUuid`,
  `recoveryRequestId`, `sourceDeviceUuid`, `expiresAtUnixSeconds` — неотрицательные Unix-секунды
  int64, `envelope` и `sourceBundle` — ненулевые JSON-объекты) и `FscpV2D2dAppliedDto`
  (`requestId`, `recoveryRequestId`, `epochsApplied` — JS safe integer ≥ 0). Команда 22
  (`fscp.v2.applyD2dEnvelope`) и событие 19 (`fscp.v2.d2dApplied`) закреплены срезом 192a;
  `COUNT = 19`, `all_events_mask = 0x7ffff`, `FFI_ABI_VERSION` — 1. Native
  `NativeV2Stores::apply_d2d_envelope` открывает конверт ключами сохранённого материала и
  применяет все epoch/сессии одной транзакцией только после проверок TTL/подписи/source bundle;
  наружу уходят только `recoveryRequestId` и `epochsApplied`, ошибка — `FFI_FSCP_ERROR` (−11) без
  нового ABI-кода и без result-события; приватные ключи/ratchet state через bridge не проходят.
- Новые `$defs` v8: `FscpV2IdentityBindingVerdict` (`bound|firstContact` — успешный D54-вердикт;
  rebind событием не бывает, это ошибка приёма). `FscpV2ReceivedDto` получает обязательные
  nullable-поля `identityVerdict` и `senderIdentity` (`FscpV2SafetyIdentityDto | null`); оба не-null
  ровно у `opened`, чей проверенный конверт нёс `senderDeviceKeyBundle` — `userUuid`/`keyEpochId`
  берутся из verified envelope, ключи — обе публичные половины account identity. Native
  `receive_dm_with_identity` возвращает `NativeV2ReceiveDmV2 { outcome, identity, account_identity }`,
  FFI отказывает при несогласованной паре (вердикт без identity, identity без вердикта, identity
  не у `opened`) и при `Rebind` в успешном результате; `receive_dm` остаётся тонкой обёрткой над
  `outcome`. D54 rebind — не значение вердикта, а стабильный код отказа:
  `FFI_FSCP_IDENTITY_REBIND = −12` в `command.completed` `rejected`, без result-события, без
  plaintext и без записи; прочие отказы `receiveDm` остаются `FFI_FSCP_ERROR = −11`.
- Номера preview закреплены в срезе 142a: команда 21 (`fscp.v2.receivePreview`) и событие 18
  (`fscp.v2.receivedPreview`); таблицы §1.1/§2.3 обновлены тогда же, на том срезе `COUNT = 18`,
  `all_events_mask = 0x3ffff`. Payload DTO переиспользованы (`FscpV2ReceiveDmRequest` →
  `FscpV2ReceivedDto`), новых `$defs` не было, `x-bridge-version` оставался 8 (срез 192a добавляет
  v9 и поднимает `COUNT` до 19 / `0x7ffff`).
- Новые `$defs` v7: `FscpV2SignDeviceApprovalRequest` (закрытый: `ownerUserUuid`,
  `approvingDeviceUuid`, `approvingDeviceStatus`, `keyEpochId`, `newDeviceUuid`, `newDeviceKeyId`
  и обе публичные signing-половины нового устройства), `FscpV2DeviceApprovalDto` (`requestId`,
  `approvingDeviceUuid` и обе половины подписи `approvalSignatureBase64Url`/
  `approvalMlDsa65SignatureBase64Url`) и enum `FscpV2DeviceApproverStatus`
  (`active|pending|revoked` — fail-closed зеркало kernel `DeviceApproveApproverStatusV2`; literal
  вне трёх значений отклоняется десериализацией).
- Device approval: approving device подписывает точный preimage §3.4 (`fscp_v2.md`) ключами из
  stored material; `active` — единственный статус, которому разрешено одобрять, `pending`,
  `revoked` и self/epoch-нарушения отклоняет ядро. Хост собирает DTO и POST-ит
  `ApproveDeviceV2RequestDto`; перевод нового устройства в `active` — отдельный PUT bundle (D30).
- Номера v7 закреплены в срезе 77a: команда 20 (`fscp.v2.signDeviceApproval`) и событие 17
  (`fscp.v2.deviceApproval`); таблицы §1.1/§2.3 обновлены тогда же; `COUNT = 17`,
  `all_events_mask = 0x1ffff`, ранние номера не менялись.
- Новые `$defs` v6: `FscpV2SafetyIdentityDto` (публичная identity-пара `userUuid`/`keyEpochId` и обе
  половины account-identity ключа), `FscpV2SafetyNumberRequest` (conversation и две identity;
  порядок аргументов не важен — ядро сортирует identities по публичным ключам),
  `FscpV2SafetyNumberDto` (`requestId` и `safetyNumber`: ровно 128 lowercase hex, SHA-512 §9
  `fscp_v2.md`; 64-символьная v1-форма не принимается), `FscpV2SendAttemptOutcome`,
  `FscpV2SendRetryRequest`, `FscpV2SendRetryAction` и `FscpV2SendRetryDto` (§7.16a/D37/D42).
- Send retry: `outcome` — закрытый словарь `acked|transportFailure|recipientsIncomplete|
  messageUuidConflict|rejected`; `action` — `clearStored|retryPersistedWire|rebuild|fail`.
  `FscpV2SendRetryDto` несёт `wire` (точный сохранённый `fscp2:` текст) только для
  `retryPersistedWire`, `newMessageUuid` — только при `rebuild`, `code` — только при `fail`;
  отсутствующие значения приходят явным `null`. `FscpV2SendRetryRequest.regeneratedMessageUuid` —
  свежий UUID на каждый запрос, даже когда решение не пересобирает сообщение.
- Номера safety-number и send-retry surface закреплены в срезе 76b: команда 18
  (`fscp.v2.safetyNumber`) и событие 15 (`fscp.v2.safetyNumber`); команда 19 (`fscp.v2.sendRetry`)
  и событие 16 (`fscp.v2.sendRetry`). Таблицы §1.1/§2.3 обновлены тогда же; `COUNT = 16`,
  `all_events_mask = 0xffff`, ранние номера не менялись.
- Новые `$defs` v5: `FscpV2DeviceBundlesRequest` (закрытый, `ownerUserUuid`) и
  `FscpV2DeviceBundlesDto` (закрытый, `requestId` и обязательные `pendingBundle`/`activeBundle`).
  Оба бандла — публичные подписанные §3.2 объекты UserDeviceKey для enrollment и approved state;
  приватный ключевой материал через bridge не проходит.
- Номера device-bundle surface закреплены в срезе v5: команда 17 (`fscp.v2.deviceBundles`) и
  событие 14 (`fscp.v2.bundles`); таблицы §1.1 и §2.3 обновлены тогда же, ранние номера не менялись.
- Новые `$defs` v4: `FscpV2MaterialEnsureRequest`, `FscpV2MaterialStateDto`, `FscpV2HandshakeDto`,
  `FscpV2EstablishOutboundRequest`, `FscpV2EstablishInboundRequest`, `FscpV2SessionDto`,
  `FscpV2DeviceRefDto`, `FscpV2SendRecipientDto`, `FscpV2SendDmRequest`, `FscpV2SentDto`,
  `FscpV2ReceiveOutcome`, `FscpV2SenderDeviceStatus`, `FscpV2ReceiveDmRequest`, `FscpV2ReceivedDto`.
- Каждый объект закрытый: `additionalProperties: false`, camelCase, UUID как строки, бинарные
  значения — unpadded base64url. Публичный транскрипт handshake: X25519 ephemeral key 32 B,
  ML-KEM-768 ciphertext 1088 B (оба поля не секретны).
- Пределы схемы: `oneTimePreKeyIds` ≤ 48 (уникальные, не пересекаются с signed pre-key),
  `recipients`/`senderDevices`/`receiverDevices`/`senderOtherEpochDevices` ≤ 256, `wire` — точный
  сохранённый текст (ядро ограничивает 300 000 символов, inbound-команда — `FFI_MAX_PAYLOAD`).
- Fixtures — `artifacts/contracts/bridge/fixtures/fscp_v2_*` (green и red на каждое новое DTO);
  crate-тесты прогоняют их через сгенерированные DTO с `deny_unknown_fields`, поэтому unknown key
  или неверный enum отклоняются десериализацией.
- Секреты не пересекают границу: в DTO v6 только публичные identity-ключи и точный сохранённый
  `fscp2:` wire; приватные ключи, ratchet state и plaintext исходящего сообщения не проходят.
  Это продолжает правило v4/v5: `plaintext` в `FscpV2SendDmRequest` — компактный объект конверта,
  а не результат в событии (`FscpV2SentDto` несёт только `wire`). v7 добавляет только публичные
  signing-половины нового устройства и подписи approval; приватные ключи approving device,
  passphrase и backup plaintext не проходят. v12 передаёт пользовательский пароль аккаунта только
  на входе команд 26–28; события/outcome/ошибки не содержат пароль, ключи или backup plaintext.
- v13 добавляет только command 29 (`fscp.v2.signDeviceProof`) и event 24 (`fscp.v2.deviceProof`):
  вход — `{ ownerUserUuid, method, pathAndQuery }`, выход — `deviceUuid`, timestamp, nonce и
  обе половины гибридной подписи над canonical preimage §3.4; приватные ключи не пересекают
  bridge. v14 расширяет `BridgeTransportRequestDto` nullable-полями `method`, `pathAndQuery`,
  `deviceProof` (без новых kind-номеров), чтобы core-оркестрированные `postEpochs` и
  `keyBackup.get|put` несли тот же proof; FFI_ABI_VERSION остаётся 1, `BRIDGE_SCHEMA_VERSION` на
  срезе v14 — 14.
- **v15 (контракт; `BRIDGE_ABI_VERSION = 2`)** добавляет token-free session/auth и
  аутентифицированный API-proxy контуры (D1, §3.3/§9):
  - Session: `SessionSignInRequest` (`identifier` + `password`),
    `SessionTwoFactorPasswordRequest`/`SessionTwoFactorCodeRequest` (зеркала `flora-auth`
    вариантов 2FA), `SessionRegisterRequest`/`SessionRegisterVerifyRequest`/
    `SessionRegisterCancelRequest`, `SessionPasswordResetStartRequest`/`Verify`/`Complete`,
    `SessionCompleteProfileRequest` и результат `SessionAuthResultDto` с закрытыми
    `SessionAuthStatus`/`SessionAuthErrorCode` (инвариант: `rejected` несёт код, любой
    принятый статус — `null`). `session.refresh` payload не несёт и входных полей не
    требует: refresh single-flight ведёт ядро. Пароль и код — только пользовательский
    ввод в request; они не возвращаются в событиях/логах, а серверные
    verification/reset/completion-токены остаются в ядре и bridge не пересекают.
  - API proxy: `BridgeApiRequestDto` (`requestId`, `method` из закрытого `BridgeHttpMethod`
    `GET`/`POST`/`PUT`/`PATCH`/`DELETE`, относительный `pathAndQuery` без origin по
    pattern, nullable JSON-текст `body`) и `BridgeApiResponseDto` (`requestId`, `status`
    100..=599, `headers` — закрытый `BridgeApiResponseHeadersDto` с allowlist и явными
    `null`, `body` — nullable JSON-текст). `BridgeApiUploadRequestDto`/
    `BridgeApiDownloadRequestDto` несут `requestId`, `method`, `pathAndQuery`, непрозрачный
    `fileHandle` host-owned sandbox-файла и несекретный
    `BridgeApiTransferMetadataDto`; байты файла и тело > `FFI_MAX_PAYLOAD` через bridge
    не идут. Origin, токены, `Authorization`/`Set-Cookie`/DPoP-ключи и прочие секрет-поля
    в DTO запрещены: генератор отклоняет credential-образные имена полей
    (`token`/`secret`/`privateKey`/`authorization`/`cookie`), а `additionalProperties: false` +
    `deny_unknown_fields` закрывают объекты.
  - `SessionStateDto` остаётся token-free и в v15 не расширяется: `accountBlocked` и
    `upgradeRequired` приходят закрытыми кодами `SessionAuthErrorCode` в результате
    операции. Runtime-реализация `session.*`/`api.*` и host-call boundary (HTTP
    executor/transfer, DPoP signer, TokenStore) закреплены следующей частью P0-1: команды
    30–43, события 25 `session.auth`/26 `api.response`, `FFI_HOST_ERROR = −13`,
    `flora_ffi_set_host_services` (§2.5); существующие kind-таблицы 1–29/1–24 и
    `FFI_ABI_VERSION = 1` не менялись. Фикстуры — `artifacts/contracts/bridge/fixtures/`:
    green и red на каждый новый DTO.

### 2.5. Host-call boundary и runtime `session.*`/`api.*`

Ядро не ходит в сеть и не читает платформенный keystore само: host glue устанавливает C
callbacks один раз на процесс (`include/flora_client_ffi.h`, `ffi_abi.md` §2.5):

```c
int32_t flora_ffi_set_host_services(const flora_ffi_host_services *services);
```

`flora_ffi_host_services` — `#[repr(C)]` из семи указателей (`http_execute`, `http_transfer`,
`dpop_sign`, `token_load`, `token_store`, `token_clear`, `free_bytes`). Нулевой указатель на
структуру — `FFI_INVALID_ARGUMENT`; структура со всеми `NULL` снимает установленные сервисы
(возвращается in-process fallback TokenStore для тестов); частично заполненная структура
принимается, отсутствующий callback fail-closed в точке использования. Любой callback,
возвращающий выделенный буфер, требует `free_bytes`; буферы освобождаются только им. Все
строки — UTF-8 JSON с camelCase-полями; это доверенная граница core ↔ host, а не bridge-event.

Коды возврата callbacks: `0` — успех; `1` — сетевой сбой (а для `token_load` — пара
отсутствует); `2` — таймаут хоста; `3` — нарушение протокола; любой другой — внутренний сбой
хоста. `unavailable` (нет сервисов/нужного callback) и внутренний сбой дают
`command.completed` `rejected` + `FFI_HOST_ERROR` (−13) без typed-события; сетевой сбой,
таймаут и отказ token store на `session.*` мапятся в закрытый `SessionAuthErrorCode::unavailable`
(валидный `session.auth` `rejected`, completion `ok`).

- **`http_execute`** — один относительный HTTP-вызов. Request:
  `{"method":"POST","pathAndQuery":"/api/auth/login","headers":{...},"body":"{...}"|null}`.
  Хост сам добавляет origin к `pathAndQuery` и выполняет HTTP; переданные ядром заголовки
  (`authorization: Bearer <access>`, `dpop: <proof>`, `content-type: application/json` при
  непустом body) обязательны и отправляются дословно. Response:
  `{"status":200,"headers":{...},"body":"..."|null}`; `status` — 100..=599, тело — текст
  (JSON/plain), не base64. Response-заголовки читаются case-insensitively; в
  `BridgeApiResponseDto.headers` попадает только allowlist `content-type`, `cache-control`,
  `etag`, `retry-after` и `x-request-id` (→ `requestId`), остальные отбрасываются.
- **`http_transfer`** — потоковая передача файла через непрозрачный sandbox-handle. Request:
  `{"direction":"upload"|"download","method":"...","pathAndQuery":"...","headers":{...},
  "fileHandle":"...","metadata":{"contentType":...,"contentLength":...,"fileName":...}}`;
  response — как у `http_execute` (`body = null`). Байты файла не проходят ни через Rust, ни через
  bridge; ядро добавляет те же auth/DPoP-заголовки и возвращает `api.response` с `body = null`.
- **`dpop_sign`** — proof над точными `method`/`pathAndQuery`: request
  `{"method":"...","pathAndQuery":"...","accessToken":"..."|null}` → компактный JWT
  (UTF-8). Если callback не установлен или вернул пустой proof, заголовок `dpop` не добавляется
  (тесты/устройства без DPoP).
- **`token_load`/`token_store`/`token_clear`** — пара токенов как JSON
  `{"access":"...","refresh":"...","expiresAtMs":123}`. `token_load`: `0` + буфер, `1` —
  отсутствует, иное — ошибка. Без установленных сервисов действует in-process memory-store
  (только тесты); при установленных сервисах используется только host store (fail-closed:
  ошибка store — transient error, токены не логируются). Handshake восстанавливает сессию из
  `token_load` (битый/недоступный store оставляет сессию `anonymous`).

**Session runtime.** Ядро владеет сессией и парой токенов; wire-эндпоинты и тела взяты из
`flora-auth`/TS: `POST /api/auth/login` (`email`, `password`, опциональный `twoFactorCode`),
`/api/auth/verify-registration` (`verificationToken` из ядра + `code`),
`/api/auth/cancel-registration`, `/api/auth/password-reset/start|verify|complete` (reset и
completion-токены живут только в ядре между шагами, ключ — нормализованный email),
`POST /api/auth/refresh` (`refreshToken`), `PATCH /api/auth/profile` (`displayName`,
`username`), `POST /api/auth/me/2fa/setup|enable` (ветка уже аутентифицированной сессии).
Пароль/код — только вход команды; pending-login и серверные токены хранятся в памяти в
`Zeroizing`, bridge их не видит и не возвращает. Закрытый маппинг ошибок: 400 → `malformed`
(401/код `invalid_code` → `invalidCode`, истёкший код → `expiredCode`), 401 →
`invalidCredentials`/`invalidCode`, 403 → `accountBlocked`, 409 → `conflict`, 426 →
`upgradeRequired`, 429 → `rateLimited`, 5xx/сеть/таймаут → `unavailable`, прочее → `unknown`.
Принятый статус (`authenticated`/`twoFactorRequired`/`verificationPending`/`completed`) и
типизированный отказ (`rejected` + `SessionAuthErrorCode`) — оба валидный результат команды:
`session.auth` → `command.completed` `ok`. Только ошибка до типизированного исхода
(отсутствующие host services, protocol/internal) — `command.completed` `rejected` +
`FFI_HOST_ERROR` без `session.auth`. `session.state` эмитится при каждом изменении
`SessionStateDto` и bump-ает `generation`.

**Refresh single-flight.** `session.refresh` не несёт payload. Ядро ведёт один refresh-слот на
процесс: ротация сохраняет новую пару в TokenStore и обновляет `session.state` (`expiresAtMs`).
Команда `session.refresh`, отправленная пока предыдущая ротация в полёте на worker-е, после её
завершения видит newer `refresh_epoch` и coalesce-ится в `authenticated` без второго
HTTP-запроса; явный `session.refresh` при активном слоте (в том числе удерживаемом API-вызовом)
получает `rejected` `conflict`. Параллельные `api.*`-вызовы (пул `flora-ffi-api-*`), которым
нужен refresh, при занятом слоте ждут на `Condvar` с ограниченным ожиданием не меньше худшего
host-таймаута (без удержания runtime/session-локов), затем переиспользуют исход лидера: успех →
`Refreshed` с новой парой; если `refresh_epoch` вырос — `Refreshed` без второго HTTP-запроса
(401-retry берёт новый access-токен); отказ лидера (401 с очисткой сессии либо
сетевая/transient ошибка) → тот же отказ всем ожидающим, `/api/auth/refresh` ровно один и без
повторного запуска refresh (новый refresh возможен только у нового независимого вызова после
освобождения слота). Если ограниченное ожидание истекло раньше завершения лидера, ожидающий
завершает вызов ошибкой таймаута host-вызова (`FFI_HOST_ERROR`, detail `host timeout`) без
второго `/api/auth/refresh`; слот и сброс `SessionInner::refreshing` остаются у лидера. Любое
место, сбрасывающее `SessionInner::refreshing`, уведомляет `Condvar`. `401` на refresh очищает
токены и сессию (`session.state` `anonymous`, `rejected` `invalidCredentials`). Прочие ошибки —
transient (`rejected` `unavailable`/closed-код) с сохранением сессии.

**API proxy runtime.** `api.request` валидирует `BridgeApiRequestDto` (`requestId == command
request_id`, иначе `FFI_INVALID_ARGUMENT` до пула), добавляет `authorization: Bearer` при
аутентифицированной сессии и `dpop` при наличии signer-а, `content-type: application/json` при
непрозрачном JSON-body. `api.request`/`api.upload`/`api.download` исполняются пулом
`flora-ffi-api-0..3` (`FFI_API_WORKER_THREADS = 4`): хэндлы сессии и фасада берутся короткими
критическими секциями, host-callback (`http_execute`/`http_transfer`) и сетевой I/O идут без
runtime/session/facade-локов, потоки пула не читают и не пишут `CURRENT_REQUEST`. Проактивный
refresh выполняется за 120 s до `expiresAtMs`; `401` запускает `refresh` single-flight (см.
выше) и один retry с новым access-токеном. Любой HTTP-статус 100..=599 (включая 4xx/5xx)
возвращается как `api.response` + `command.completed` `ok`; тело `api.request` — текст (если >
`FFI_MAX_PAYLOAD` или превышает лимит DTO — `command.completed` `rejected` +
`FFI_PAYLOAD_TOO_LARGE` без `api.response`). `api.upload`/`api.download` требуют непустой
`fileHandle` и metadata, вызывают `http_transfer` и отвечают `api.response` с `body = null`.
Ошибки хоста (сеть/таймаут/protocol/невалидный статус или заголовок) — `command.completed`
`rejected` + `FFI_HOST_ERROR` без `api.response`; таймаут ожидания refresh-лидера мапится в тот
же `FFI_HOST_ERROR` с detail `host timeout`. Тела ответов и секреты не логируются. Завершения
потокобезопасны под runtime-локом: для каждого `request_id` порядок `session.state` (если
публикуется) → `api.response` → `command.completed` сохраняется и при одновременном завершении
нескольких API-команд; события не теряются и не перемешивают `request_id`.

## 3. Доставка и backpressure

Каждый kind классифицируется:

- **Critical** — session/auth/state/chat state/key lifecycle: state не теряется; event может быть coalesced в `state.snapshot`; при заполнении очереди producer применяет bounded backpressure, не вечный block. `transport.request` и типизированные результаты `fscp.*`/`session.auth`/`api.response` — critical и не coalesce-ятся: у каждого свой коррелят (`transportId`/`requestId`). Bounded backpressure (2 s), затем исход остаётся replayable по `request_id`; silent loss запрещён.
- **Droppable** — progress/telemetry/non-critical UI hints: drop-политика `latest`/`oldest` per kind, drop counters.

Требования:

- Bounded queue; max subscriptions, размер очереди на kind и порядок доставки фиксируются.
- Drop counters доступны через event/metric.
- Critical kinds not droppable means not lost: critical state фиксируется в core state/durable queue; event может быть coalesced в `state.snapshot` с `generation`. Producer не блокирует UI-поток бесконечно: bounded wait/backpressure timeout; on timeout/overflow UI requests snapshot after resume. Silent loss запрещён; blocking UI thread запрещён.

## 4. Snapshot/resync

При overflow, рестарте UI или расхождении `generation` UI обязан запросить snapshot:

- Команда `state.snapshot` (kind mask) с `request_id`.
- Completion event `state.snapshot` содержит `generation` и полный state для запрошенных kind.
- UI заменяет локальное состояние snapshot'ом и продолжает с текущего `generation`.
- Snapshot не заменяет FSCP state; `FscpState` восстанавливается через `flora-client-fscp-state` и server epoch check.
- Kotlin/Swift не опрашивают состояние напрямую; snapshot — command/event.

## 5. Тесты

- `FFI_ABI`/bridge schema + smoke/layout; size/align C header.
- Null/overflow/alignment; `BufferTooSmall` capacity boundaries.
- command/cancel/backpressure/duplicate `request_id`; non-blocking UI.
- async commands: resolve/syncOnLogin/checkEpoch через реальный `transport.request`/`transport.response`; transport failure → typed outcome; cancel in-flight → `cancelled` без result; in-flight limit → `FFI_BACKPRESSURE`; unknown `transportId` → `FFI_UNKNOWN_REQUEST`.
- material lifecycle: status после реального resolve (созданный профиль) и на пустом store; clear одного
  owner-а идемпотентен; wipe удаляет остальные; `sign_out` с `wipeLocalMaterial` — ack после стирания,
  пустой payload материал сохраняет; битый payload и пустой owner — `rejected`/`FFI_INVALID_ARGUMENT`;
  в статус-событии нет ключевых полей.
- overflow critical → backpressure, no loss; overflow droppable → drop counters.
- background/terminate/resume: critical state recoverable via snapshot; producer timeout; no UI-thread block.
- snapshot after overflow/restart; generation mismatch → resync.
- FCS-2 (`fcs2`): `materialEnsure` → `establish` → `sendDm` → `receiveDm` на одном owner-сторе;
  повтор `requestId` → то же событие; payload > `FFI_MAX_PAYLOAD` → `FFI_PAYLOAD_TOO_LARGE`;
  v2-kind без `fcs2` → `FFI_UNSUPPORTED_KIND`; битый payload → `rejected` без записи;
  `sign_out` с `wipeLocalMaterial` снимает v2-стор, пустой payload — нет.
- durable v2 state (`fcs2`): `NativeV2Stores` JSON roundtrip детерминирован и сохраняет весь стор;
  sealed-файл читается/пишется/удаляется, tamper последнего байта и чужой owner — fail-closed,
  невалидный owner/пустой аргумент — `FFI_INVALID_ARGUMENT`; layout `flora_ffi_state_host`
  совпадает с C-структурой заголовка; без настроенного host — no-op.
- session/api runtime (`session_api_tests.rs`): фейковый `HostServices` (in-memory очередь
  HTTP-ответов, запись запросов/заголовков/body, gate для single-flight); sign_in →
  `session.state` + `session.auth` + токены в host store, отсутствие access/refresh/password в
  JSON событий; 2FA-ветки; закрытые коды отказов; register/verify/cancel и password-reset
  start/verify/complete с серверными токенами только в ядре; complete_profile; refresh
  ротация/401-очистка/coalescing; api.request с Bearer+DPoP, allowlist заголовков,
  proactive refresh и 401-retry; upload/download через `http_transfer` без байтов файла;
  cancel/backpressure/replay typed+completion; invalid payload → `FFI_INVALID_ARGUMENT`;
  sign_out очищает host TokenStore; layout `flora_ffi_host_services` совпадает с C-структурой.
- `catch_unwind`/`panic=abort`; unwind not across FFI.
- FFI call/event latency budget — [`budgets.md`](../perf/budgets.md).

## 6. Non-goals

- Не второй UI↔core contract; background — `bridge-background` schema под тем же transport.
- Не wasm UI.
- Не передаёт токены/ключи/raw state в UI; transport-порт не несёт ни URL, ни credentials.
- Не сетевой клиент: HTTP выполняет host glue (`transport.response` для FSCP и host-call
  boundary §2.5 для `session.*`/`api.*`), ядро не знает origin и не читает keystore напрямую.
