# P6-3a (`W2c1b-security`), substep 1 — инвентаризация и готовность к удалению

**Статус:** substep 1 (инвентаризация). Код, тесты и манифесты не менялись; создан только этот файл.
**Дата:** 2026-11-28. **Вход:** HEAD `b058134` (`fcs2-g0`); дерево содержит незакоммиченные изменения прошлых волн (не трогались).
**Секреты:** `.env`, `local/`, `backend/secrets` не читались.
**Норматив:** [`implementation_plan.md`](implementation_plan.md) §9 `P6-3a`; [`transition.md`](transition.md) (W2c1b split); [`next_architecture.md`](../../next_architecture.md) §7.5/§8.2; [`committed_routes.md`](committed_routes.md) §Post-W7c; [`../security/legacy_state_migration.md`](../security/legacy_state_migration.md); [`../adr/adr_26_fcs2_only_cutover.md`](../adr/adr_26_fcs2_only_cutover.md).

## 0. Итог

1. **Ручной TS-крипто/FSM существует в двух слоях:** SoT `products/fscp/ts` (33 файла + 25 тестов + 1 bench + 3 генератора векторов) и веб-форк `apps/web/lib/fscp` (25 файлов + 4 теста, 4 646 строк). Плюс потребители SoT: `apps/gov/lib/fscp` (5 + 1 тест), `apps/mobile/lib/fscp` (2), `packages/flora_client_core` (реэкспорт + 5 прод-файлов).
2. **`@flora/client-core` FSCP subpath сегодня не wasm-backed.** `packages/flora_client_core/src/fscp/index.ts` — это `export * from "@flora/fscp"`, то есть TS-крипто/FSM. Wasm-профиль `flora-client-web --features fscp` собирается и линкует FSCP-крейты, но **не экспортирует FSCP в JS**: `#[wasm_bindgen]` есть только у `SignalsCore`, state-проверок, `planShadowImport`/`applyShadowImport`/`dryRunProductionImport`.
3. **Rust-замена чата уже написана, но не является production-путём.** `apps/social_web/wasm_entry` с фичей `chat` + `apps/social_web/messaging_server` покрывают текст/голос/фото/видео/коллаж, устройства, recovery, share. P6-2 не закрыт, production chat cut не объявлен; `/messages` в `apps/web` остаётся TS-путём.
4. **Production `/messages` сегодня исполняет TS-крипто:** 18 non-test файлов в `apps/web/app/(dashboard)/messages/**` и 7 общих `apps/web/lib/*` импортируют `@/lib/fscp` и/или `@flora/client-core/fscp`.
5. **P7-1a не закрыт, вход P6-3a не объявлен.** Нативный путь даёт 9 parity-фикстур и FFI ABI, но Kotlin/Swift glue, cross-build, TS-паритет на Expo/RN и on-disk state store — residual. Без P7-1a (или recorded ADR exception по §15) P6-3a не стартует.
6. **Удаление сегодня ломает typecheck четырёх приложений/пакетов** (`apps/web`, `apps/gov`, `apps/mobile`, `packages/flora_client_core`) и CI-гейты `fscp-legacy-import`, `web`, `ts-allowlist`, `ts-import-boundary`. Нужна последовательная перепайка и новые absence-гейты.

Легенда классов: `wire` — канонизация/кодирование/wire-константы; `crypto` — примитивы, RKE, AEAD, подписи; `FSM` — клиентская машина состояний/политика; `key` — жизненный цикл ключевого материала; `store` — адаптер хранения/at-rest; `legacy` — импорт/wipe устаревшего состояния; `orch` — оркестрация bootstrap/sync/retry; `ui` — форматирование/preview; `barrel` — реэкспорт; `test` — тесты/векторы.

## 1. Non-chat TS crypto/FSM inventory

### 1.1 `products/fscp/ts` — SoT, пакет `@flora/fscp` (`products/fscp`)

Все приложения импортируют SoT **только** через `packages/flora_client_core/src/fscp/index.ts` (`@flora/client-core/fscp`); прямых импортов `@flora/fscp` в `apps/*` нет.

| Файл (`products/fscp/ts/src/…`) | Класс | Роль | Потребитель сегодня | Rust-цель |
| --- | --- | --- | --- | --- |
| `constants.ts` | wire | `fscp1:`, bootstrap epoch/device sentinel, UUID namespace | web/mobile, Rust parity | `fscp-core` (`WIRE_PREFIX`, `BOOTSTRAP_*`) |
| `base64url.ts` | wire | base64url/UTF-8 | все крипто-модули | `fscp-crypto::base64url` |
| `derive_ids.ts` | wire | UUID v5 `dmConversationUuid`, `agreementPublicKeyId` | web `/messages`, safety modal, mobile | `fscp-core` |
| `sodium.ts` | crypto | инъекция libsodium (`libsodium-wrappers` web, `react-native-libsodium` mobile), Argon2id | web/mobile | `fscp-crypto` (RustCrypto/libsodium-совместимо) |
| `canonical_json.ts` | wire | canonical JSON подписи | envelope/backup/unlock | `fscp-core::canonical_json` |
| `aad.ts` | wire | AAD-строки RKE | envelope/key backup | `fscp-crypto::aad` |
| `safety_number.ts` | crypto | fingerprint v1 (SHA-256, 64 hex) | web safety modal, mobile | `fscp-client::compute_safety_number_v1` |
| `franking.ts` | crypto | franking-примитивы (`frankTag`, commit, receipt) | `flora_client_core/src/api/franking*` | `fscp-client`/`fscp-crypto::franking` (emit off, D68) |
| `franking_disclosure.ts` | crypto | разбор/проверка disclosure у ревьюера | `flora_client_core/src/api/franking*` | `fscp-client::franking_disclosure` (post-G2) |
| `conversation_session.ts` | **FSM** | 1:1 session FSM `uninitialized/ready/compromised_local`, порог decrypt-fail, device policy | **нет потребителя в приложениях** (только собственный тест) | `fscp-client::conversation_session` |
| `rke.ts` | crypto | X25519→HKDF→XChaCha20 RKE | envelope/group | `fscp-crypto::rke` |
| `envelope.ts` | crypto | сборка/открытие `fscp1:`, паддинг, категории decrypt-сбоев | web `/messages`, mobile, Rust chat | `fscp-client::{build,decrypt}_fscp_wire_envelope` |
| `group.ts` | crypto | групповой конверт `fscpg1:` | web `/messages`, mobile group | `fscp-client::group` (v2 groups deferred, D17) |
| `chat_organizer.ts` | crypto | `fscporg1:` blob (папки/архив/mute) | `chat_list_overlay_store` web+mobile | `fscp-client::organizer` |
| `unlock_flow.ts` | crypto | canonical builders + Ed25519 для unlock-complete/device key | экспорт через subpath; вызовов в `apps/*` нет (web держит свою копию) | `flora-client-fscp` devices/recovery |
| `device_recovery.ts` | crypto | D2D recovery envelope | **нет потребителя в приложениях**; Rust web chat использует Rust | `flora-client-fscp::recovery` |
| `recovery_phrase.ts` | key | 12 слов BIP39 English | mobile settings (web settings — wasm facade) | `fscp-client::recovery_phrase` |
| `recovery_wordlist_en_v1.ts` | key | словарь (generated-like, 3 строки) | `recovery_phrase` | `fscp-client::recovery_wordlist_en_v1` |
| `key_storage.ts` | store | интерфейс `FscpKeyStorageAdapter` | web/gov/mobile адаптеры | `flora-client-fscp::KeyStorage` (порт) |
| `keys.ts` | key | create/load/persist/clear локального материала, self-check | web/gov/mobile | `flora-client-fscp::keys` |
| `resilience.ts` | orch | retry/deadline, `FscpTransportFailureClass`, `FscpBackupError` | bootstrap/sync | `flora-client-fscp::resilience` |
| `login_handoff.ts` | key | одноразовая передача proven-пароля логин→restore | web/gov login + dashboard | **нет Rust-эквивалента** (см. §5.3) |
| `bootstrap.ts` | orch | resolve/publish/restore/approve orchestration, статусы | web/gov dashboard | `flora-client-fscp::bootstrap`/`resolve` |
| `sync_on_login.ts` | orch | sync device key/backup после логина | web/gov login + dashboard | `flora-client-fscp::sync` |
| `kdf.ts` | key | тип Argon2id derive | key backup | `fscp-crypto::pwhash` |
| `key_backup.ts` | crypto | создание/расшифровка password- и recovery-backup | web/mobile settings, unlock | `fscp-client::key_backup` |
| `preview.ts` | ui | текст preview блоков («Фото», «N фото») | mobile `messageBlocksToPreview` | `flora-client-chat`/UI (не крипто) |
| `notification_preview.ts` | crypto | `fscpnp1:` preview bundle | `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx` | `fscp-client::notification_preview` (web preview не поставляется, D28; web sender builder removed 2026-12-01) |
| `messaging.ts` | orch | HTTP-хелперы: peer key, build/decrypt/send текста | mobile thread/compose | `flora-client-fscp` порты + host HTTP |
| `group_messaging.ts` | orch | HTTP-хелперы группового wire | web/mobile group | v2 groups deferred (D17) |
| `flora_uuid.ts` | wire | UUID v7 + тест-очередь | envelope | `uuid` v7 (Rust) |
| `x25519_compat.ts` | crypto | noble-fallback X25519 без libsodium | mobile (RN) | не нужен |
| `index.ts` | barrel | публичная поверхность SoT | всё | — |

Тесты/векторы SoT: 25 `*.test.ts` + `fscp_perf.bench.ts`; 3 генератора в `products/fscp/ts/scripts/`. Векторы лежат в `documents/test-vectors/**` (regenerate-only) и уже читаются Rust-крейтами.

### 1.2 `apps/web/lib/fscp` — веб-форк (25 файлов + 4 теста, 29 файлов, 4 646 строк)

> Срез таблицы ниже — 2026-11-28. После P6-3a chat/non-chat rewire часть потребителей перешла на `@flora/client-core/fscp` и `@/lib/fscp/facade`; актуальные строки импортёров — §3.2, а счётчики файлов/строк подлежат пересчёту в deletion-slice.

| Файл | Класс | Роль | Потребитель (кто импортирует) |
| --- | --- | --- | --- |
| `aad.ts` | wire | копия AAD | внутренние + `products/fscp/ts/src/web_parity.test.ts` |
| `base64url.ts` | wire | копия base64url + `fromBase64Flexible` | `/messages` page, safety modal, `voice_crypto` |
| `canonical_json.ts` | wire | копия canonical JSON | внутренние + parity-тест |
| `constants.ts` | wire | копия констант | `/messages` page, safety modal |
| `derive_ids.ts` | wire | копия UUID v5 | `envelope` (форк); core-потребители (`page.tsx`, safety modal, `closed_thread_refresh`, `messaging_api`) импортируют из `@flora/client-core/fscp` |
| `rke.ts` | crypto | копия RKE | `envelope` |
| `envelope.ts` | crypto | копия build/decrypt `fscp1:` | `use_thread_decrypt`, `lib/messages_list_preview_queue`, `lib/preload_conversation_thread_media`, `lib/thread_plaintext_warm` |
| `sodium.ts` | crypto | `libsodium-wrappers` loader для форка | `keys`, `unlock_flow`, `key_backup`, `rke`, `envelope` |
| `unlock_flow.ts` | crypto | копия unlock/device signing | `index` (реэкспорт); вызовов в `apps/*` нет |
| `key_backup.ts` | crypto | копия backup + recovery backup | `index` (settings recovery modal) |
| `recovery_phrase.ts` | key | копия генератора фразы | нет потребителя (orphan; удаляется вместе с форком) |
| `recovery_wordlist_en_v1.ts` | key | копия словаря | `recovery_phrase` |
| `keys.ts` | key | legacy flat keys + `clearFscpMaterialForUser`/`clearFscpLegacyFlatKeys` | `lib/auth.ts` (logout), settings security tab, `index` |
| `storage.ts` | **store** | `FscpKeyStorageAdapter` поверх sealed vault + legacy LS | `bootstrap`, `sync_on_login` |
| `sealed_vault.ts` | **store** | AES-GCM non-extractable wrap key + IndexedDB `flora-fscp-vault` | `storage`, 2 теста |
| `legacy_sources.ts` | **legacy** | read-only разбор legacy LS/flat/profile | `storage`, `shadow_import`, `production_import` |
| `shadow_import.ts` | **legacy** | shadow-import драйвер (wasm planner/applier) | **только тесты** |
| `production_import.ts` | **legacy** | production dry-run (wasm) | **только тесты** |
| `bootstrap.ts` | orch | `webResolveFscpMaterial` → core | `app/_dashboard/current_user_context.tsx` |
| `sync_on_login.ts` | orch | `webSyncFscpOnLogin` → core | `current_user_context.tsx`, `app/login/page.tsx` |
| `ensure_backup.ts` | orch | `webEnsureKeyBackupOnServer` → core | `settings_fscp_keys_modal.tsx` |
| `client_core.ts` | orch | внедрение sodium loader + Argon2id worker в core | `bootstrap`, `sync_on_login`, `ensure_backup`, `_dashboard/use_dashboard_realtime.ts` |
| `kdf_client.ts` | orch | RPC к `kdf_worker` | `client_core` |
| `kdf_worker.ts` | key | Argon2id в Web Worker | `kdf_client` (через `new Worker`) |
| `index.ts` | barrel | публичная поверхность форка | settings fscp/recovery modals, `lib/dev_local_demo_data.ts` |

### 1.3 `apps/gov/lib/fscp` — Gov (4 файла + 3 теста)

| Файл | Класс | Роль | Потребитель |
| --- | --- | --- | --- |
| `wasm_facade.ts` | orch | wasm-фасад ABI 6: resolve/sync/review без ключей в JS | `gov_fscp_provider.tsx`, `login/page.tsx`, `moderation_panel.tsx`, `gov_api_client.ts` |
| `transport.ts` | net | шесть операций фасада через Gov `authFetch` | `wasm_facade` |
| `sealed_vault.ts` | store | civic-origin vault — источник одноразовой миграции | `storage`, `wasm_facade` |
| `storage.ts` | store | префикс `flora.gov.fscp.profile.v1.` + legacy-запись для миграции/очистки | `wasm_facade` |
| `storage.test.ts` | test | миграция LS→vault | CI `npm --prefix apps/gov test` |
| `wasm_facade.test.ts` | test | миграция, проекция, frozen-флаги, review-параметры | vitest-гейт |
| `transport.test.ts` | test | закрытая таблица операций и конверт | vitest-гейт |

Gov — non-chat (P6-6), но использует тот же TS SoT и тот же FSCP subpath. Удаление `products/fscp/ts` ломает Gov так же, как Social.

### 1.4 `apps/mobile/lib/fscp` и мобильные потребители SoT

| Файл | Класс | Роль |
| --- | --- | --- |
| `sodium.ts` | crypto | `react-native-libsodium` → `configureSodiumLoader` |
| `storage.ts` | store | `expo-secure-store`, `flora.fscp.profile.v1.<owner>` |

**31 файл** `apps/mobile/**` импортирует `@flora/client-core/fscp` (thread/compose/preview/group/store/settings). Это прямой потребитель TS-крипто: mobile сейчас **не** на FFI, хотя `apps/mobile/agents.md` объявляет `flora-client-ffi` единственным владельцем auth/session/fscp. В репозитории нет ни Kotlin/Swift glue, ни JS-обёртки FFI.

### 1.5 `packages/flora_client_core` — реэкспорт и прямые потребители SoT

| Файл | Класс | Роль |
| --- | --- | --- |
| `src/fscp/index.ts` | barrel | `export * from "@flora/fscp"` — публичный `@flora/client-core/fscp` |
| `src/api/franking.ts` | crypto | проверка disclosure/`getSodium`/RKE-unwrap для жалоб |
| `src/api/franking_submit.ts` | crypto | сборка жалобы (`frankingReportBlockedByMissingReceipt`) |
| `src/crypto/aes_gcm.ts` | wire | берёт только `fromBase64Url`/`toBase64Url` |
| `src/display/franking_report.ts` | ui | `peekFscpWireFrankTagBase64Url` |
| `src/messaging/chat_organizer_session.ts` | orch | `dmConversationUuid` |
| `src/api/franking_review.test.ts`, `src/display/franking_report.test.ts` | test | векторы/моки |

Франкинг: `emitFrankTag` выключен, полная v2-реализация отложена post-G2 (D68), v1 franking-примитивы остаются историческими.

## 2. Chat-only inventory

### 2.1 Исполняется в production `/messages` (TS)

`apps/web/app/(dashboard)/messages/**`, 18 non-test файлов с FSCP-импортами:

| Файл | Что делает | Импорт |
| --- | --- | --- |
| `page.tsx` | список+тред, отправка, group wire | `@/lib/fscp/facade`, `@flora/client-core/fscp` |
| `use_thread_decrypt.ts` | decrypt `fscp1:`/`fscpg1:` | `@/lib/fscp` + core |
| `messages_safety_number_modal.tsx` | safety number v1 | core + `lib/fscp/{base64url,constants,derive_ids}` |
| `message_blocks.ts` | нормализация блоков/превью | `@/lib/fscp` (типы) |
| `message_reply.ts`, `message_bubble_reply_quote.tsx` | reply-блоки | типы |
| `optimistic_decrypt.ts`, `thread_open_snapshot.ts` | optimistic/snapshot plaintext | типы |
| `chat_list_insert_lift.ts` | вставка строки списка | типы |
| `image_message_card.tsx`, `video_message_card.tsx`, `voice_message_card.tsx`, `message_image_collage.tsx` | рендер блоков | типы |
| `voice_crypto.ts` | base64url голосового ассета | `lib/fscp/base64url` |
| `use_messages_list_preview_decrypt.ts` | preview-decrypt списка | `@/lib/fscp` |
| `use_preload_conversation_threads.ts`, `use_preload_thread_message_media.ts` | прогрев тредов | типы |
| `use_message_image_source.ts` | object URL медиа | типы |

Тесты чата: `instant_thread_open.test.ts`, `optimistic_decrypt.test.ts`, `chat_list_insert_lift.test.ts` (импортируют `@/lib/fscp`).

Общие chat-хелперы `apps/web/lib/*`:

| Файл | Роль | FSCP-импорт |
| --- | --- | --- |
| `messages_list_preview_queue.ts` | очередь preview-decrypt | `decryptFscpWireEnvelope` |
| `preload_conversation_thread_media.ts` | прогрев медиа | `decryptFscpWireEnvelope`, `isFscpWirePayload` |
| `thread_plaintext_warm.ts` | батчи decrypt | core + `@/lib/fscp` |
| `message_plaintext_session_cache.ts` | in-memory/LS plaintext cache | типы |
| `message_media_cache.ts` | object URL кэш | типы |
| `closed_thread_refresh.ts` | refresh закрытого треда | `dmConversationUuid` |
| `chat_list_overlay_store.ts` | organizer overlay | core `createChatOrganizerSession` + organizer crypto |

### 2.2 Уже заменено Rust messaging origin

| Rust-путь | Что покрывает | Статус |
| --- | --- | --- |
| `apps/social_web/wasm_entry/src/chat_crypto.rs` | build/open `fscp1:` для текста/голоса/фото/видео/коллажа через `flora-client-web::fscp_profile` | написан, 7 host-тестов зелёные; production cut не объявлен |
| `…/chat.rs`, `…/chat_api.rs`, `…/chat_media.rs` | список/тред/отправка, медиа-ассеты | то же |
| `…/chat_devices.rs` | реестр устройств, approve, миграция legacy binding | то же |
| `…/chat_recovery.rs` | pending-устройство + D2D recovery + unlock-complete | то же |
| `…/web_chat.rs` | DOM-состояние, unlock, key-backup heal, wipe | то же |
| `…/chat_share.rs`, `…/web_share.rs` | share-карточка 1080×1350 | P6-4 |
| `apps/social_web/messaging_server` | SSR `/messages` + `/flora-assets/*` + `/health`, без cookie/CSRF/прокси | написан, provisioning residual |
| `apps/social_web/view/src/messaging.rs` | SSR-разметка, i18n, a11y-атрибуты | написан |
| `apps/_shared/server/{epoch_check,messaging_proxy,bridge_gate,bridge_token}.rs` | shell-edge: epoch-check, прокси, bridge-токен; **крипто нет** | написан |
| `products/flora_client/crates/flora_client_web` (`fscp` profile) | Rust FSCP-поверхность внутри wasm | собирается; **JS-экспортов FSCP нет** |

Вывод: Rust-замена существует на уровне кода и host-тестов, но **production `/messages` остаётся TS** — P6-2 не закрыт, messaging-origin provisioning не выполнен.

### 2.3 Rust origin не покрывает

| Область | Где сегодня TS | Примечание |
| --- | --- | --- |
| Safety number UI + расчёт | `messages_safety_number_modal.tsx` | Rust-функция есть (`safety_number.rs`), UI нет |
| Organizer blob | `products/fscp/ts/src/chat_organizer.ts` через инъекцию в `chat_list_overlay_store` (web+mobile) | Rust `fscp_client::organizer` есть, но Rust chat route group его не вызывает |
| Notification preview | ~~`apps/web/app/(dashboard)/messages/page.tsx` (`buildNotificationPreviewBundle`)~~ | **removed 2026-12-01 (P6-3a slice 1):** web senders no longer build `fscpnp1:` previews; native recipients get generic push until `FCS2-7a` (D28 is recorded for the receiving web device; the sender consequence is accepted here). Mobile preview consumer remains. |
| Group chat v1 | `group.ts` + `group_messaging.ts` + web/mobile group UI | v2 groups deferred (D17); v1 wire удаляется |
| Franking | `franking*.ts` | emit off (D16/D68) |
| Login handoff | `login_handoff.ts` | Rust-эквивалента нет |

## 3. Consumers/imports

### 3.1 Граф импортов `products/fscp/ts`

| Импортёр | Вид | Примечание |
| --- | --- | --- |
| `packages/flora_client_core/src/fscp/index.ts` | `export *` | публичный FSCP subpath |
| `packages/flora_client_core/src/api/franking.ts` | named | `getSodium`, `reviewFrankingComplaintDisclosureV1`, `scalarmultBase`, `unwrapReportContentKeyV1` |
| `packages/flora_client_core/src/api/franking_submit.ts` | named | `isFscpWirePayload`, `frankingReportBlockedByMissingReceipt`, типы |
| `packages/flora_client_core/src/crypto/aes_gcm.ts` | named | только base64url |
| `packages/flora_client_core/src/display/franking_report.ts` | named | `peekFscpFrankTagBase64Url` |
| `packages/flora_client_core/src/messaging/chat_organizer_session.ts` | named | `dmConversationUuid` |
| `packages/flora_client_core/src/api/franking_review.test.ts` | test | векторы |
| `packages/flora_client_core/src/display/franking_report.test.ts` | test | `FSCP_WIRE_PREFIX`, `toBase64Url`, `utf8Bytes` |
| `products/fscp/ts/src/web_parity.test.ts` | reverse edge | импортирует 5 файлов `apps/web/lib/fscp` |
| `apps/web/package.json` | dependency | `"@flora/fscp": "file:../../products/fscp"` (прямого импорта нет) |
| `packages/flora_client_core/package.json` | dependency | там же |
| `package.json` (root) | workspace | `products/fscp` входит в `workspaces` → `npm run ci` гоняет его typecheck/test |
| `apps/gov/next.config.ts` | build | `transpilePackages: [..., "@flora/fscp"]` |
| `tools/ts_allowlist.mjs` | CI | запрещает `@flora/fscp`/`@flora/client-core/fscp`/`products/fscp/ts` в allowlisted UI, baseline — 26 accepted |

Обратная зависимость (цикл уровня пакета): `sync_on_login.ts`, `key_backup.ts`, `messaging.ts` импортируют `@flora/client-core/*`, а `@flora/client-core/fscp` реэкспортирует `@flora/fscp`.

### 3.2 Граф импортов `apps/web/lib/fscp`

| Импортёр | Импортируемое | Зона |
| --- | --- | --- |
| `app/(dashboard)/messages/page.tsx` | `@/lib/fscp/facade`, `@flora/client-core/fscp` | chat |
| `app/(dashboard)/messages/use_thread_decrypt.ts` | `@/lib/fscp` | chat |
| `app/(dashboard)/messages/messages_safety_number_modal.tsx` | `@flora/client-core/fscp` + `@/lib/fscp/facade` | chat |
| `app/(dashboard)/messages/{message_blocks,message_reply,message_bubble_reply_quote,optimistic_decrypt,thread_open_snapshot,chat_list_insert_lift,image_message_card,video_message_card,voice_message_card,message_image_collage,use_messages_list_preview_decrypt,use_preload_conversation_threads,use_preload_thread_message_media,use_message_image_source}.{ts,tsx}` | `@/lib/fscp` (типы) | chat |
| `app/(dashboard)/messages/voice_crypto.ts` | `base64url` | chat |
| `app/(dashboard)/settings/settings_fscp_keys_modal.tsx` | `@/lib/fscp` + `ensure_backup` | non-chat |
| `app/(dashboard)/settings/settings_recovery_phrase_modal.tsx` | `@/lib/fscp` (key backup) + `@/lib/fscp/facade` | non-chat |
| `app/(dashboard)/settings/settings_security_tab.tsx` | `keys` | non-chat |
| `app/_dashboard/current_user_context.tsx` | `bootstrap`, `sync_on_login` | non-chat |
| `app/_dashboard/use_dashboard_realtime.ts` | `client_core` | non-chat |
| `app/login/page.tsx` | `sync_on_login` (dynamic) | non-chat |
| `lib/auth.ts` | `keys` (`clearFscpLegacyFlatKeys`) | non-chat |
| `lib/messaging_api.ts` | `derive_ids` | non-chat (settings/dashboard); импорт из `@flora/client-core/fscp` |
| `lib/closed_thread_refresh.ts` | `@flora/client-core/fscp` | chat |
| `lib/dev_local_demo_data.ts` | `@/lib/fscp` (тип) | non-chat + chat demo |
| `lib/messages_list_preview_queue.ts`, `lib/preload_conversation_thread_media.ts`, `lib/thread_plaintext_warm.ts`, `lib/message_plaintext_session_cache.ts`, `lib/message_media_cache.ts` | `@/lib/fscp` | chat |
| `lib/fscp/{bootstrap,sync_on_login,ensure_backup,client_core,kdf_client,storage,sealed_vault,legacy_sources,key_backup,unlock_flow,recovery_phrase,recovery_wordlist_en_v1,index,rke,aad,canonical_json,sodium}` | внутренние | — |
| `lib/fscp/{shadow_import,production_import}` | только `*.test.ts` | **dead в production** |
| `products/fscp/ts/src/web_parity.test.ts` | `aad`, `canonical_json`, `constants`, `derive_ids`, `envelope` | test |

`apps/web` — не root-workspace: `npm run ci` его не видит; CI-job `web` отдельно гоняет `npm run typecheck` и `npm --prefix apps/web test`.

### 3.3 Манифесты, сборка, CI

| Место | Что завязано |
| --- | --- |
| `package.json` (root) | workspace `products/fscp` |
| `apps/web/package.json` | dependency `@flora/fscp`, отдельный `package-lock.json`, script `test` перечисляет `lib/fscp/*.test.ts` |
| `apps/gov/package.json`, `apps/gov/next.config.ts` | зависимость только `@flora/client-core`; transpile `@flora/fscp` |
| `packages/flora_client_core/{package.json,tsconfig.json,vitest.config.ts}` | dependency + path-alias/vitest alias `@flora/fscp` → `products/fscp/ts/src/index.ts` |
| `products/fscp/package.json` | `main`/`exports` → `./ts/src/index.ts`; generators векторов; peerDependency `@flora/client-core` |
| `apps/web/scripts/build_flora_client_wasm.ts` | собирает `flora-client-web` профиль `core` или `fscp` (+`bindings`) |
| `apps/web/scripts/gen_recovery_wordlist.ts` | пишет `apps/web/lib/fscp/recovery_wordlist_en_v1.ts`, но читает отсутствующий `recoveryWordlistEnV1.txt` — **устарел/сломан** |
| `.github/workflows/ci.yml` `fscp-legacy-import` | `node --import tsx --test lib/fscp/{shadow_import,production_import,storage,sealed_vault}.test.ts` |
| `.github/workflows/ci.yml` `web` | `npm run typecheck`, `npm --prefix apps/web test` |
| `.github/workflows/ci.yml` `feature-matrix` | `node tools/check_client_web_features.mjs` |
| `tools/ts_allowlist.mjs` | `ts-allowlist` (30 записей `files` + 11 accepted import-boundary для `apps/web/lib/fscp`), `ts-import-boundary` (26 accepted), `loc-ratchet` |
| `tools/wasm_assets.mjs --features chat --route-group messaging` | сборка Rust chat-артефакта (E2E/прод) |

### 3.4 Тесты

| Набор | Где | Команда | Сегодня |
| --- | --- | --- | --- |
| SoT (25 файлов, 250 тестов) | `products/fscp/ts/src` | `npm run test --workspace=@flora/fscp` | 250 passed |
| SoT typecheck | `products/fscp/ts/tsconfig.json` | `npm run typecheck --workspace=@flora/fscp` | ok |
| Веб-форк драйверов (4 файла, 38 тестов) | `apps/web/lib/fscp` | `node --import tsx --test …` | 38 passed |
| Rust parity (векторы TS) | `fscp-crypto`, `fscp-client` | `cargo test -p fscp-crypto --lib`, `-p fscp-client --lib` | 48 / 351 passed |
| Rust chat crypto | `apps/social_web/wasm_entry` | `cargo test -p social-web-wasm-entry --features chat chat_crypto` | 7 passed |
| Native facade parity (9 фикстур) | `flora-client-native/tests/fscp_facade.rs` | `cargo test -p flora-client-native --test fscp_facade` | 9 passed |
| `/messages` E2E на wasm facade | — | — | **не существует** (нет wasm FSCP JS-фасада) |
| Bridge/chat E2E | `tools/p6_2/bridge_e2e.mjs` | требует Playwright + 3 процесса | не запускался (не bounded в этой сессии) |

## 4. Wasm-backed facade status

### 4.1 Что есть

| Элемент | Состояние |
| --- | --- |
| `flora-client-web` feature `fscp` | `Cargo.toml` включает `core` + `fscp-client` + `fscp-crypto` + `flora-client-fscp` + `flora-client-fscp-state`; wasm-сборка линкует 89 крейтов |
| `fscp_profile` (Rust) | `src/lib.rs` реэкспортирует Rust-типы и функции (`build_fscp_wire_envelope`, `decrypt_fscp_wire_envelope`, `resolve_fscp_material_on_device`, key-backup, safety number и т. д.) |
| `web/fscp.rs` | платформенные адаптеры `WebFscpKeyStorage` (IndexedDB + non-extractable DEK), `WebLocksExecutor`, `WebSleeper`, `WebSecureRandom`; **`#[wasm_bindgen]` нет** |
| Rust chat route group | `social-web-wasm-entry` `chat` линкует `flora-client-web/fscp` и вызывает FSCP **из Rust** (`chat_crypto.rs`) — JS-фасада не требует |
| `apps/web/public/flora-client/*` | checked-in артефакт профиля `core`: экспортирует только `SignalsCore` |

### 4.2 Что отсутствует (disproof)

| Утверждение | Факт |
| --- | --- |
| `@flora/client-core/fscp` backed by wasm | **Нет.** `packages/flora_client_core/src/fscp/index.ts:2` — `export * from "@flora/fscp"` |
| `flora-client-web` `fscp` экспортирует FSCP в JS | **Нет.** Полный список `js_name`: `setBaseUrl`, `setAuthorization`, `runAttempt`, `stateAeadSelfCheck`, `stateKeyringSelfCheck`, `stateStoreSelfCheck`, `planShadowImport`, `applyShadowImport`, `dryRunProductionImport` |
| `--features fscp,bindings` даёт FSCP JS | **Нет.** `bindings = ["core"]`; FSCP-функции остаются Rust-API |
| Артефакт был бы доступен браузеру | **Нет.** TS-загрузчики просят `/flora_client/flora_client_web.js`, каталог — `apps/web/public/flora-client/` (дефис); `eslint.config.ts` игнорирует `public/flora_client/**` |
| `fscp_fallback_disabled` gate/test | **Отсутствует** в коде (есть только в плановых документах) |

### 4.3 Команды и результаты (verbatim)

| Команда | Результат |
| --- | --- |
| `node tools/check_client_web_features.mjs` | ok: `3 profiles built (host); 3 built for wasm32-unknown-unknown`; `fscp` wasm — 89 crates, `core` — 35 crates и без FSCP-крейтов |
| `node tools/check_client_web_features.mjs --self-test` | `client-web-features self-test: 12 cases passed` |
| `cargo build -p flora-client-web --target wasm32-unknown-unknown --features fscp,bindings` | `Finished dev profile … in 18.23s` |
| `cargo test -p flora-client-web --features fscp --lib` | **FAILED**: 11 passed, 1 failed — `web::fscp::tests::nonce_is_twelve_bytes`, `cannot access imported statics on non-wasm targets` (host-прогон `js-sys`) |
| `cargo test -p social-web-wasm-entry --features chat chat_crypto` | 7 passed |
| `cargo test -p fscp-client --lib` | 351 passed |
| `cargo test -p fscp-crypto --lib` | 48 passed |
| `cargo test -p flora-client-fscp --lib` | 8 passed |
| `cargo test -p flora-client-native --test fscp_facade` | 9 passed |
| `pwsh ./tools/validate_architecture_rust.ps1` | `Rust architecture validation passed (79 crates).` |

**Вердикт §4:** wasm-профиль `fscp` существует и собирается как Rust-поверхность, но публичного JS-фасада FSCP нет; `@flora/client-core` FSCP subpath остаётся TS. Пункт DoD «wasm-backed facade without TS crypto/FSM» **не выполнен**.

## 5. Removal sequence + blockers

### 5.1 Dependency line: P7-1a (native path)

Из [`p7_1a_evidence.md`](p7_1a_evidence.md): FFI ABI v1 + bridge schema v3 + `NativeFscpFacade` + async commands + material lifecycle; **9 native-adapter parity fixtures** (`cargo test -p flora-client-native --test fscp_facade` — green); residual: Kotlin/Swift glue, cross-build, on-disk state store, FFI/bridge latency и **«FSCP facade parity vs TS на Expo/RN»**. Вердикт источника: **«P7-1a не закрыт; P6-3a entry не объявлен»**.

**Зависимость:** `P6-3a entry ← P7-1a (FFI/bridge parity) ИЛИ recorded ADR exception per §15`; §15 допускает exception только при parity-fail (owner/date, re-entry до W7c). Сегодня условие входа не выполнено.

### 5.2 Что сломается сегодня при простом удалении

| Удаляем | Падает |
| --- | --- |
| `products/fscp/ts` | `packages/flora_client_core` typecheck/test (реэкспорт + 5 файлов + 2 теста); `apps/mobile` typecheck (31 файл); `apps/web`/`apps/gov` через subpath; root `npm run ci` (workspace); `web_parity.test.ts`; CI `fscp-legacy-import` |
| `apps/web/lib/fscp` | `apps/web` typecheck (18 файлов `messages/**` + 7 chat-хелперов `lib/*` + 9 non-chat файлов); `npm --prefix apps/web test`; CI `web` |
| `@flora/client-core` FSCP subpath | `apps/gov` (7 файлов), `apps/mobile` (31), `apps/web` (все FSCP-импорты) |
| оба | `ts-allowlist` (30 записей `files` для `apps/web/lib/fscp` отсутствуют → red), `ts-import-boundary` (26 accepted → stale) |

Отдельно: `apps/web/lib/fscp/{shadow_import,production_import}.ts` — production-dead (только тесты); `apps/web/scripts/gen_recovery_wordlist.ts` — сломан (нет `.txt`).

### 5.3 Порядок шагов (P6-3a)

1. **P7-1a entry:** закрыть FFI/bridge parity (Kotlin/Swift glue + Expo native module + on-device parity) **или** записать ADR exception (§15) с owner/date и re-entry до W7c.
2. **Wasm FSCP JS-фасад:** добавить `#[wasm_bindgen]`-экспорты в `flora-client-web` `fscp` (envelope build/decrypt, key backup create/decrypt, resolve/sync/ensure, material load/persist/clear, safety number, organizer, group/Preview по остаточному scope) с фиксированным ABI; собрать артефакт и починить путь `/flora_client` ↔ `public/flora-client`.
3. **`@flora/client-core/fscp` → фасад:** заменить `export * from "@flora/fscp"` на TS-типы + async init wasm; сохранить имена публичного API. `login_handoff` заменить на seam в фасаде (Rust-эквивалента нет).
4. **Перепайка non-chat:** `apps/web` settings/dashboard/login/auth/messaging_api, `apps/gov` provider/storage/bootstrap/sync, `packages/flora_client_core` franking/aes_gcm/organizer-session, затем `apps/mobile` → FFI.
5. **Перепайка chat:** `/messages` (18 + 7 файлов) и `lib/fscp` на фасад; при провале — documented chat feature-disable до P6-2.
6. **Удаление:** `apps/web/lib/fscp`, `apps/gov/lib/fscp`, `apps/mobile/lib/fscp`, `products/fscp/ts`; manifest/alias/workspace/пакеты/скрипты; `web_parity.test.ts`; `--update` для `ts_allowlist.baseline.json`/`ts_loc_baseline.json`.
7. **Нормативные тексты:** `architecture.md` §2.0/§9 (там ещё «SoT — TypeScript»), `fscp_crypto/Cargo.toml` description, 11 provenance-комментариев в 9 Rust-файлах, skill `flora-fscp-e2e`; исторические plan/evidence не переписывать.
8. **Absence-гейты:** `products/fscp/ts` + `apps/web/lib/fscp` отсутствуют; import-scan (нет `@flora/fscp`, нет относительных импортов в `products/fscp/ts`); `fscp_fallback_disabled` test; `/messages` smoke/E2E на wasm facade (иначе feature-disable evidence); mobile FFI parity.

### 5.4 Тесты, которые должны существовать до удаления

| Тест | Зачем | Есть? |
| --- | --- | --- |
| wasm FSCP JS-фасад: build/decrypt roundtrip + vectors | заменяет `products/fscp` golden | нет |
| wasm key backup/recovery/safety number | заменяет `key_backup`/`safety_number` | нет |
| `fscp_fallback_disabled` (config → reload/feature-disable) | DoD P6-3a | нет |
| `/messages` smoke/E2E на wasm facade | DoD P6-3a | нет |
| mobile FFI parity vs TS (device) | P7-1a entry | нет (9 host-фикстур — не device) |
| absence-probe `products/fscp/ts`/`apps/web/lib/fscp` | DoD P6-3a | нет |
| Rust vectors (fscp-client/crypto) | уже есть | да (351/48) |

## 6. Evidence

### 6.1 Что запускалось

| # | Команда | Итог |
| --- | --- | --- |
| 1 | `npm run test --workspace=@flora/fscp` | 25 files, **250 passed** |
| 2 | `npm run typecheck --workspace=@flora/fscp` | ok |
| 3 | `npm run typecheck --workspace=@flora/client-core` | ok |
| 4 | `npm run typecheck` (`apps/web`) | ok |
| 5 | `node --import tsx --test lib/fscp/sealed_vault.test.ts lib/fscp/storage.test.ts lib/fscp/shadow_import.test.ts lib/fscp/production_import.test.ts` (cwd `apps/web`) | **38 passed** |
| 6 | `node tools/check_client_web_features.mjs` | ok (3 host + 3 wasm; fscp 89 crates) |
| 7 | `node tools/check_client_web_features.mjs --self-test` | 12 passed |
| 8 | `cargo build -p flora-client-web --target wasm32-unknown-unknown --features fscp,bindings` | ok (18.23 s) |
| 9 | `cargo test -p flora-client-web --features fscp --lib` | **11 passed / 1 failed** (host `js-sys` static) |
| 10 | `cargo test -p social-web-wasm-entry --features chat chat_crypto` | 7 passed |
| 11 | `cargo test -p fscp-client --lib` | 351 passed |
| 12 | `cargo test -p fscp-crypto --lib` | 48 passed |
| 13 | `cargo test -p flora-client-fscp --lib` | 8 passed |
| 14 | `cargo test -p flora-client-native --test fscp_facade` | 9 passed |
| 15 | `pwsh ./tools/validate_architecture_rust.ps1` | passed (79 crates) |
| 16 | `node tools/ts_allowlist.mjs --job ts-import-boundary` | `446 files scanned, 26 accepted finding(s)` / `ok` |
| 17 | `node tools/ts_allowlist.mjs --job ts-allowlist` | `446 hand-written, 2 generated, 448 on disk` / `ok` |
| 18 | `node tools/doc_lint.mjs` (после записи файла) | **143 файла, 0 broken links, 0 numeric/cross-doc violations** |

Не запускалось: `tools/p6_2/bridge_e2e.mjs` (Playwright + 3 процесса, не bounded); `tools/wasm_assets.mjs --features chat` (пишет `artifacts/**`, запрещено границей substep); `/messages` E2E на wasm facade (фасада нет).

### 6.1a grep/find-пробы

| Проба | Результат |
| --- | --- |
| `grep -rn --include=*.ts --include=*.tsx -E "@flora/fscp" apps packages products tools` | `apps/*` — 0 прямых импортов; `packages/flora_client_core` — 5 прод + 2 теста; манифесты/`next.config`/`tools` — ссылки |
| `grep -rn --include=*.ts --include=*.tsx -E "@/lib/fscp" apps/web` | 49 совпадений в 39 файлах; вне `messages/**` — 9 non-chat + 7 chat-хелперов `lib/*` |
| `grep -rl "@flora/client-core/fscp" apps/mobile` | 31 файл |
| `grep -rn "js_name" products/flora_client/crates/flora_client_web/src` | 9 JS-имён, FSCP-функций среди них нет |
| `find products/fscp/ts/src -name "*.ts" ! -name "*.test.ts" ! -name "*.bench.ts"` | 33 файла; тестов — 25, bench — 1 |
| `find apps/web/lib/fscp -type f` | 29 файлов (25 + 4 теста) |
| `find apps/gov/lib/fscp -type f` | 6 файлов (5 + 1 тест) |
| `grep -rn "conversation_session" apps packages products` | вне `products/fscp/ts/src` — 0 совпадений (FSM без потребителя) |
| `grep -rn "DeviceRecoveryEnvelope" apps packages` | 0 вызовов (D2D — только Rust) |
| `grep -rn "fscp_fallback_disabled" .` | только `documents/**`/`next_architecture.md`, в коде — 0 |
| `grep -rn "shadow_import" apps` и `grep -rn "production_import" apps` | только собственные `*.test.ts` |
| `ls apps/web/lib/fscp/*.txt` | нет файла — `gen_recovery_wordlist.ts` сломан |
| `git --no-pager log -1 --pretty=format:"%h %s"` | `b058134 fcs2-g0` |

### 6.2 Verified vs inferred

**Verified (grep/find/test):**
- Состав и размеры `products/fscp/ts`, `apps/web/lib/fscp`, `apps/gov/lib/fscp`, `apps/mobile/lib/fscp`.
- `@flora/client-core/fscp` = `export * from "@flora/fscp"`.
- Отсутствие FSCP `#[wasm_bindgen]`-экспортов в `flora_client_web`; профиль `fscp` и 89 крейтов в wasm-сборке.
- Артефакт `apps/web/public/flora-client/*` — только `SignalsCore`; рассинхрон пути `/flora_client/`.
- Rust chat route group вызывает FSCP из Rust; 7 host-тестов.
- 9 native-adapter parity fixtures; P7-1a не закрыт.
- 31 мобильный файл на `@flora/client-core/fscp`; FFI glue отсутствует.
- `shadow_import`/`production_import` — только тесты; `gen_recovery_wordlist.ts` сломан (нет `.txt`).
- `fscp_fallback_disabled` в коде отсутствует.
- CI-гейты и их текущее состояние (26 accepted, 446 файлов, 30 записей `files` + 11 import-boundary для `apps/web/lib/fscp`).

**Inferred (по импортам/плану, не исполнялось):**
- «Удаление сегодня ломает typecheck» — следует из импортного графа; файлы не удалялись.
- «Production `/messages` исполняет TS» — следует из наличия страницы и её импортов; фактический прод-трафик не наблюдался (deployment не часть репозитория).
- «Rust chat route group заменяет TS-функции» — соответствие по модулям, не по байтам; device-E2E не прогонялся.
- Оценка объёма перепайки (число шагов/файлов) — из графа, не из выполненного рефакторинга.

## 7. Closing gates and sign-off (P6-3a closure)

Substep 1 не закрывает P6-3a. Ниже — полный closing-набор по `implementation_plan.md` §9 (`P6-3a`), [`execution_record.md`](execution_record.md) (строка P6-3a) и [`transition.md`](transition.md) (security phase). Колонка «Сейчас»: **verified** — прогонялось в этой сессии; **proposed** — команда/тест ещё не существует или не запускался (inferred, не evidence закрытия).

### 7.1 Гейты закрытия

| Гейт | Точные команды | Требуемое evidence | Сейчас |
| --- | --- | --- | --- |
| Security sign-off (TS crypto/FSM removal) | evidence-пакет + §13 шаг 4 (отдельной команды нет) | diff удаления; absence-probe; import scan; отчёт «нет TS FSCP branch»; тесты §7.1 | **proposed** (review не проводился) |
| Root CI | `npm run ci` | `doc:lint` + `check:paths` + `typecheck` + `lint` + `test` зелёные; `products/fscp` удалён из `workspaces` | **proposed** (полный `npm run ci` не запускался); частично verified: `doc:lint`, `ts-allowlist`, `@flora/fscp` tests |
| Web/Gov CI (не root-workspace) | `npm run typecheck` (cwd `apps/web`); `npm --prefix apps/web test`; `npm --prefix apps/gov test` | 0 импортов `@/lib/fscp`; test зелёный | **proposed** (полные suites не гонялись); verified: `apps/web` typecheck + 38 driver tests |
| Absence `apps/web/lib/fscp` | `ls apps/web/lib/fscp` | ожидается `No such file or directory`; тот же probe в CI | **proposed** |
| Absence `products/fscp/ts` | `ls products/fscp/ts` | ожидается `No such file or directory`; тот же probe в CI | **proposed** |
| Import scan | `grep -rn "@flora/fscp" apps packages`; `grep -rn "@/lib/fscp" apps`; `node tools/ts_allowlist.mjs --job ts-import-boundary` | 0 совпадений; baseline без 26 accepted; `ts-allowlist` без 30 записей `files` | **verified** текущее 26 accepted / 30 записей / 49 совпадений; после — **proposed** |
| `fscp_fallback_disabled` | новый тест, включённый в `npm run ci` (путь фиксируется при реализации) | red→green: флаг off → reload/feature-disable; тихого TS-fallback нет | **proposed** (теста нет — verified) |
| Production `/messages` smoke/E2E на wasm facade | `node tools/p6_2/bridge_e2e.mjs` + новый сценарий wasm FSCP facade (браузеры — 2 команды ниже) | зелёный E2E текста/медиа/устройств **или** recorded chat feature-disable до P6-2 | **proposed** (не запускался; wasm-фасада нет) |
| Expo/RN FFI parity | `cargo test -p flora-client-native --test fscp_facade`; `cargo build -p flora-client-ffi --target aarch64-linux-android`; `cargo build -p flora-client-ffi --target aarch64-apple-ios` | 9+ фикстур; device parity; cross-build; **или** recorded ADR exception §15 (owner/date, re-entry до W7c) | **verified** 9 фикстур; device/cross-build — **proposed** (нет NDK/Xcode) |
| Rust/P6 exit gates | `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `cargo deny check`; `pwsh ./tools/validate_architecture_rust.ps1`; `node tools/check_path_names.mjs`; `node tools/check_client_web_features.mjs` | всё зелёное; 79 crates; path baseline пуст | **verified** validator + feature-matrix; полный набор — **proposed** |
| Docs | `node tools/doc_lint.mjs` | 143+ файлов, 0 broken links; нормативные тексты обновлены (§5.3 шаг 7) | **verified** 143 green |

Установка браузеров для `tools/p6_2/bridge_e2e.mjs` (шапка скрипта, exact):

```sh
npm --prefix tools/baseline/vitals install --no-save --no-package-lock playwright
./tools/baseline/vitals/node_modules/.bin/playwright install chromium firefox webkit
```

CI-гейты `feature-matrix` (`node tools/check_client_web_features.mjs`), `ts-allowlist`/`ts-import-boundary`/`loc-ratchet` (`node tools/ts_allowlist.mjs --job …`) и `fscp-legacy-import` обязаны остаться зелёными после удаления; `--update` для baseline — часть removal-diff, не отдельная волна.

### 7.2 Подпись и waiver

- **Роль:** security reviewer по §13 шаг 4; P6-3a входит в перечень P6-2/P6-3a/P6-3b/P6-4/P6-6; exit gate P6 включает security sign-off.
- **Signature waiver:** пользовательское решение 2026-11-22 («signatures not required»), подтверждено 2026-11-26 для security sign-off signatures (P3/P4/P6) — [`human_gates_closure.md`](human_gates_closure.md) §3. Именные подписи и даты не выдумываются.
- **Evidence не waived:** sign-off закрывается только с evidence из §7.1 — команда, вывод, hash отчёта (§13 шаг 5); waiver касается подписи, не доказательств.
- **Verified vs inferred:** verified — только строки §7.1 с меткой verified; все `proposed` — план, не доказательство закрытия.
- До выполнения §7.1 P6-3a остаётся открытым; `W7c` не стартует (`implementation_plan.md` §15: `W2c1b-security` fail → W7c не стартует).
