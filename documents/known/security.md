# security — открытые известные проблемы и допущения

Живой реестр security-слонов. Не техдолг: каждый пункт — либо **осознанное допущение** модели/MVP, либо **открытая известная проблема**, которую нельзя называть закрытой.

Политика disclosure и список уже закрытого — [`security.md`](../../security.md). Источники ниже остаются нормативными; этот файл сводит открытое в одном месте.

Статусы: `открыто` · `допущение` · `остаточный риск` (hardening есть, класс угрозы не снят).

---

## Auth / секреты в БД

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `auth-totp-survives-password-reset` | `PasswordResetService::complete` меняет пароль и отзывает сессии, но не ротирует `two_factor_secret` | Клон TOTP-секрета переживает сброс пароля: второй фактор остаётся у того, кто его скопировал | [`security.md`](../../security.md); `flora_auth/application/password_reset.rs` | открыто |
| `auth-delete-account-module-data-retained` | `AccountService::delete_account` удаляет в одной транзакции только Auth-owned строки (`user_accounts`, `auth_refresh_replays`, `user_sessions`, `user_devices`, `user_security_logs`, `pending_password_resets`, `password_reset_grants`), затем best-effort вызывает `UserProfileProvisioner::forget_user` (Users снимает карточку из people-search индекса; SQL-профиль `user_profiles` не удаляется — `forget_user` в `profile_reads.rs` no-op). Других hook-ов на удаление аккаунта нет: строки остальных модулей с `user_uuid`/`subject_user_uuid` (Messaging/E2E v2 state и сообщения, Content, Notifications, Music, Chat organizer, Verification, а также Users-owned `user_account_blocks`/`user_people_dismissals`) остаются в БД | После удаления аккаунта PII/контент/крипто-метаданные сохраняются в БД; запросы на удаление данных требуют ручного/модульного purge (нужны module-owned hooks). Доступ к аккаунту закрыт: Auth-сессии/refresh/устройства удалены в той же транзакции (`flora_auth/tests/u1_account_cleanup_pg.rs`) | `products/flora_social/crates/modules/flora_auth/src/application/account.rs`; `flora_auth/infrastructure/repo.rs` (`delete_user_account`); `flora_users/src/infrastructure/profile_reads.rs` (`forget_user`); `flora_users_contracts/src/lib.rs` (`UserProfileProvisioner`) | открыто |
| `auth-phone-change-unverified` | `SecurityService::change_phone` меняет телефон по password-подтверждению без SMS/кода и выставляет `phone_verified=false`; отправки/проверки кода для смены телефона нет | Владелец сессии может привязать произвольный неподтверждённый номер; вход по неподтверждённому phone заблокирован (`phone = $1 AND phone_verified`, U1-003), полная верификация телефона появится только с SMS-флоу | `products/flora_social/crates/modules/flora_auth/src/application/security.rs` (`change_phone`); `flora_auth/src/http/mod.rs` (`PATCH /api/auth/me/phone`) | открыто |

TOTP at-rest закрыт: см. `auth-totp-sealed` в разделе
[«Закрыто и не тащить обратно как дыру»](#закрыто-и-не-тащить-обратно-как-дыру).

---

## FSCP / E2E (FCS-2)

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `fscp-web-fork` | Две клиентские поверхности: `apps/web/lib/fscp/*` и Rust/TS SoT (`products/fscp`, `products/flora_client`, `@flora/fscp` / `@flora/client-core`) | Дрейф байт-критичных путей; parity покрывает часть модулей, не всю консолидацию | [`fscp_v2.md`](../security/fscp_v2.md); [`architecture.md`](../../architecture.md) | открыто |
| `fscp-vault-xss` | SEC-1: ключи at-rest в sealed IndexedDB, не plaintext `localStorage`; живой XSS всё ещё может вызвать decrypt, пока вкладка открыта | Hardening at-rest ≠ XSS-proof; вытеснение IDB → restore из backup | [`security.md`](../../security.md) posture SEC-1 | остаточный риск |
| `fscp-web-clear-exports` | Деструктивные wasm-экспорты `fscp_v2_store_clear(profileId)` и `fscp_profile_clear_all({profileId})` удаляют `fscp.v2`-слот / sealed-профиль своего origin без owner-аргумента | Same-origin JS уже владеет IndexedDB (`flora-client-state`, включая CryptoKey-хэндлы) и localStorage и может стереть их напрямую, поэтому owner-проверка в экспорте границы не создаёт (owner передаёт сам вызов). Это потеря локального состояния/DoS, не раскрытие ключей. Хост вызывает clear только после foreign/unreadable ошибки открытия (v1 `ForeignSealedState`=17, v2 `Store`=1; v2 `StoreUnavailable`=15 не чистит) или явного sign-out/full reset; XSS-вектор — `web-csp-unsafe-inline` | `products/flora_client/crates/flora_client_web/src/web/fscp_v2_facade.rs`, `fscp_facade.rs`; `apps/web/lib/fscp/facade.ts`, `v2_facade.ts` | остаточный риск |
| `fscp-multitab-mutex` | Мьютекс resolve key backup и logout wipe — один JS-realm в legacy TS-пути `apps/web`; Rust messaging origin использует `WebLocksExecutor` (`navigator.locks.request`) | Гонка между вкладками остаётся только на переходном TS-клиенте | [`origin_bridge.md`](../security/origin_bridge.md) §3; [`e2e_security.md`](../security/e2e_security.md) | остаточный риск (legacy TS) |
| `fscp-backup-not-found-ux` | При `backup_not_found` UI может запросить пароль, хотя пароль не поможет (нужны recovery / trusted device) | Ложный UX-путь восстановления | [`e2e_security.md`](../security/e2e_security.md) | открыто |
| `fscp-verified-contact` | Safety number в UI 1:1 есть; локальный «verified contact» — future work | TOFU без явной пометки «проверено вручную» | [`fscp_v2.md`](../security/fscp_v2.md) §3.4, §14; [`e2e_security.md`](../security/e2e_security.md) | открыто |
| `fscp-device-recovery-ui-removed` | UI/API управления устройствами и восстановления (`me/devices*`, recovery phrase, `recovery-backup*`) временно убраны; auto-approve устройств отключён (`403 auto_approve_disabled`) | Восстановление на новом устройстве и подтверждение доверия доступны только через оставшийся контур (email-код / ручная fingerprint-подтверждённая передача) | [`fscp_v2.md`](../security/fscp_v2.md) §3.4, D74 | открыто (временное закрытие) |
| `fscp-d2d-source-bundle-unanchored` | D2D target `open_d2d_recovery_for_device_v2` / `apply_d2d_recovery_v2` верит `source_bundle`, поданному хостом: ядро проверяет самосогласованность self-signed active bundle и его связь с конвертом, но не статус `Active` в реестре и не account-identity anchor. Web/mobile provisioning cores берут bundle из registry и проверяют `status == "active"`; для свежего pending-устройства независимого anchor нет (D2D — источник account identity). Спецификация `e2e_security.md` возлагает проверку source на сервер (stored signing key) | Неверный/подменённый `source_bundle` от хоста (inner boundary) может пройти ядерную проверку для target-устройства до появления anchor; закрытие требует изменения протокола/threat-model (account-identity anchor для D2D), отдельное решение | `products/flora_client/crates/flora_client_fscp/src/v2_d2d.rs`; `documents/security/e2e_security.md`; U6f-R1 | остаточный риск (needs threat-model) |

---

## Клиенты / цепочка поставки

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `mobile-apk-official-no-sha` | Метка «Официальная» сверяет только `version` + `versionCode` с `releases.json`, не SHA установленного APK | Подмена бинарника с тем же version/versionCode проходит как «официальная» | `apps/mobile/lib/apk_update/channel_officiality.ts` | открыто |
| `web-csp-unsafe-inline` | CSP Next.js-клиентов всё ещё содержит `script-src 'unsafe-inline'` (Next inline bootstrap) / `style-src 'unsafe-inline'`; `'unsafe-eval'` только в dev (prod — `'wasm-unsafe-eval'`); Rust shell CSP строже | Расширяет окно XSS при дыре в разметке/скриптах переходного web-клиента | [`security.md`](../../security.md) posture SEC-1; `apps/web/next.config.ts` | открыто |
| `web-cors-credentials-omitted` | BFF-прокси (`apps/web/lib/flora_api_proxy.ts`, `withProxyCors`) не выставляет `Access-Control-Allow-Credentials`; `FLORA_AUTH_PROXY_CORS_ORIGINS` allowlist получает только non-credentialed CORS, inherited/upstream `Access-Control-*` снимаются | Credentialed cross-origin BFF-flow (cookies через CORS) не поддерживается; при потребности — отдельный review/ADR (ACAC + точный allowlist) | [`origin_bridge.md`](../security/origin_bridge.md); `apps/web/lib/flora_api_proxy.ts` | допущение |
| `web-auth-tokens-localstorage` | Переходный `apps/web/lib/session_store.ts` хранит access/refresh в `localStorage` (Rust shell использует `__Host-` cookies); перевода legacy-клиента на cookie-сессию нет | XSS в legacy-клиенте получает токены и сессию | `apps/web/lib/session_store.ts`; [`token_lifecycle.md`](../security/token_lifecycle.md) | открыто |
| `mobile-legacy-expo-apk-updater` | Retired Expo-модуль `apps/mobile/modules/flora_apk_updater` (старая копия `UpdateCoordinator`: `getExternalFilesDir(null)/flora-update/pending.apk`, только SHA-256 манифеста, без signature pin) остаётся в репо и `apps/mobile/package.json` (`flora-apk-updater`), импортируется legacy RN/TS-слоем (`apps/mobile/lib/apk_update/*`, `components/*`, EAS autolinking `scripts/configure_mobile_play_autolinking.mjs`); текущая Android-сборка (`settings.gradle`: `:app`, `:core:*`) Expo-модули не подключает (гейт `check_android_ts_free --strict`), Kotlin-порт — `social.flora.platform.apk.ApkUpdater` | Если legacy Expo/RN-путь когда-либо соберут (EAS/autolinking), обновление APK пойдёт без пиннинга подписи и с внешним staging | `apps/mobile/modules/flora_apk_updater/**`; `apps/mobile/android/settings.gradle`; `apps/mobile/package.json` | остаточный риск (legacy; удалить при выпиливании RN) |
| `mobile-prewire-failed-send-ephemeral` | Сообщение, упавшее до создания wire (pre-wire: не собран бандл/ключ/план отправки), хранится только в памяти процесса: Android — `FscpController.sendAttemptByMessage` / `pendingWireByMessage` и строка `ThreadSendStatus.FAILED` в состоянии экрана, без локальной БД сообщений; legacy RN при `rejected` (кроме `messaging.e2e.wire.unsupported_suite`) удаляет оптимистичную строку и возвращает текст в поле ввода (`restoreClearedText` + Alert). Wire-стадия (`pending`) персистится ядром в outbox (`FscpV2OutboxStore`, `PersistedOutboundSendV2`) до ack и может быть повторена тем же wire | После перезапуска процесса failed-строка и кнопка retry для pre-wire сообщения исчезают, текст нужно вводить заново; утечки нет — pre-wire plaintext не пишется на диск, `retryPendingSend` без `SendAttempt`/wire отвечает `no_wire`, свежий `FscpController` (`send = Idle`) и строки с сервера не показывают устаревший retry | `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/FscpController.kt`, `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/MessagesThreadScreen.kt`; `apps/mobile/lib/fscp/v2_send_flow.ts`, `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx`; `products/flora_client/crates/flora_client_fscp/src/v2.rs`, `products/flora_client/crates/flora_client_native/src/fscp_v2/persist.rs` | допущение (E2E: pre-wire plaintext не персистится) |
| `mobile-release-debug-keystore` | Release-сборка `apps/mobile/android/app` подписывается закоммиченным `debug.keystore` (`signingConfig signingConfigs.debug`, пароли `android` в репо) | Ключ подписи скомпрометирован: любой с этой копией ключа может собрать валидное обновление APK; подпись установленного приложения пиннится, но сам ключ нужно перевыпустить | `apps/mobile/android/app/build.gradle`, `apps/mobile/android/app/debug.keystore` | открыто |
| `gov-email-verified-client-only` | Email-verified гейт `apps/gov/lib/gov_auth_gate.ts` только клиентский: JWT не несёт `emailVerified`, сервер его не проверяет | Неверифицированный email-пользователь может обойти UI-стену gov-клиента; закрытие требует claim в JWT или серверного Auth-порта | `apps/gov/lib/gov_auth_gate.ts` | остаточный риск |
| `npm-workspaces-root-audit-red` | Корневой `npm audit --audit-level=high --omit=dev` (root workspaces mobile/Expo) остаётся красным: 30 уязвимостей (8 moderate, 20 high, 2 critical; цепочки cross-spawn/shell-quote/postcss/ws/zod/xmldom и др.) на неизменённом root `package-lock.json`; `npm audit fix --force` предлагает только breaking-обновления `expo@52.0.49`, `react-native-svg@10.0.0`, `expo-router@58.1.2`. После U9-R2 prod-аудит `apps/web` и `apps/gov` зелёный (0 vulnerabilities), но job `workspaces-audit` в `security_audit.yml` остаётся красным | Уязвимые dev/mobile-зависимости в цепочке сборки/CLI; эксплуатация ограничена сборочным контуром, требует отдельного обновления Expo/mobile-стека и не входит в U9-R2 | `package.json`, `package-lock.json`, `.github/workflows/security_audit.yml` | открыто |

---

## gRPC / межсервисные контракты

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `grpc-verification-auth-contracts` | `infrastructure/flora_grpc/protos/auth.proto` — legacy wire-контракт (C#-host удалён в Phase 5): не компилируется `build.rs` и не обслуживается ни одним сервером в репо, но содержит неаутентифицированные `ValidateToken`/`GetUserProfile` (phone/email), клиентские `ip_address`/`user_agent` и `pending_registration`. `verification.proto` компилируется `flora_verification` (`tonic_build`) и при `Verification:ServeNative` обслуживается tonic без transport-аутентификации: `dev_code` заполняется только при `development` (в prod пустая строка), `status` — `int32`; production-валидация (`host_config.rs`) и `compose()` отвергают не-loopback `Verification:GrpcListen` | Случайное подключение `auth.proto` к серверу или запуск verification gRPC вне loopback откроет неаутентифицированные вызовы (раскрытие профиля/токенов, выдача/валидация кодов); в текущей конфигурации prod — loopback-only, `dev_code` только dev. Решение по gRPC-authz/mTLS и разведению контрактов — отдельно | `infrastructure/flora_grpc/protos/auth.proto`, `verification.proto`; `flora_verification/src/lib.rs` (`compose`, `serve`); `flora_verification/src/application/grpc.rs`; `flora_verification/src/application/service.rs`; `backend/crates/flora_api/src/host_config.rs` | остаточный риск |

---

## Agent / операционные границы

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `agent-secret-boundary` | В репозитории нет ignore-правил/хуков для AI-агентов; секреты лежат в gitignored `local/`, `.env`, `backend/secrets/`. Агент на host shell с правами пользователя технически может их прочитать по прямой инструкции | Agent loop не равен vault: безопасность держится на правилах `agents.md` и дисциплине оператора, а не на техническом барьере | [`security.md`](../../security.md) § Agent secret boundary; [`documents/zed.md`](../zed.md) | остаточный риск |

---

## Закрыто и не тащить обратно как дыру

Краткий якорь, чтобы онбординг и growth не цитировали устаревшее:

| ID | Что закрыто | Где зафиксировано |
| --- | --- | --- |
| `auth-totp-sealed` | TOTP-секреты в БД не plaintext: `v1:<keyId>:<nonce_b64>:<ct_b64>` (XChaCha20-Poly1305, AAD привязан к `user_uuid`), отдельное кольцо `Auth:TotpKeyRing` | [`security.md`](../../security.md) §TOTP at-rest |
| `SEC-1` | Device private keys на web не в plaintext `localStorage` | [`security.md`](../../security.md) posture |
| `SEC-2` | Серверная криптографическая проверка подписи envelope без расшифровки | [`security.md`](../../security.md); [`fscp_v2.md`](../security/fscp_v2.md) |
| `epochSetHash` | Клиент отклоняет key backup при несовпадении commitment | [`security.md`](../../security.md); [`e2e_security.md`](../security/e2e_security.md) |
| `auth-refresh-hashed` | Refresh в БД как `sha256:` | `flora-auth` |
| `fscp-fcs2` | FCS-2 — единственный crypto suite: PQ-гибрид, Double Ratchet, гибридные подписи, 24-словный recovery | [`fscp_v2.md`](../security/fscp_v2.md); [`security.md`](../../security.md) |

> `auth-totp-sealed` — остаточный риск: компрометация БД **вместе** с конфиг-ключом (secret store) снова даёт
> рабочий второй фактор; потеря ключа → ручной сброс 2FA. Это hardening at-rest, не снятие класса угрозы
> «утечка БД + утечка секретов».

---

При эксплуатации с чувствительными данными учитывать открытые и `допущение` строки выше. Disclosure уязвимостей — только по [`security.md`](../../security.md) (не публичные issue).
