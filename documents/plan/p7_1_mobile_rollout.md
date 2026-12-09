# P7-1 — W9a Mobile: min version, forced update, kill switch, staged rollout, DPoP gate

**Статус:** policy record + client header helper (agent, 2026-12-01). Серверные маршруты и контракты не менялись; созданы этот файл, Mobile-раздел [`committed_routes.md`](committed_routes.md), helper [`client_version_header.ts`](../../apps/mobile/lib/client_version_header.ts), его тест и две точки, которые ранее хардкодили version/platform (`api.ts`, `session_store.ts`). Остальные потребители (`avatar_upload.ts`, `community_avatar_upload.ts`, `multipart_upload.ts`) берут identity из `getApiClientConfig()`. Ни один human gate не объявляется закрытым.
**Норматив:** [`implementation_plan.md`](implementation_plan.md) §10 `P7-1`; [`committed_routes.md`](committed_routes.md) §Mobile; [`transition.md`](transition.md) W9a/W9c1–W9c3; [`human_gates_closure.md`](human_gates_closure.md); [`../security/token_lifecycle.md`](../security/token_lifecycle.md) §3; [`../media/signed_urls.md`](../media/signed_urls.md) §4.1; [`../perf/budgets.md`](../perf/budgets.md) (Mobile); [`../../apps/mobile/AGENTS.md`](../../apps/mobile/AGENTS.md) (ADR-22).
**Границы волны:** без новых endpoint'ов, без правок `backend/**`, `products/**`, `packages/**`; mobile runtime — только helper и две точки, ранее хардкодившие заголовок; подписи и имена не выдумываются; production auth/release агентом не объявляется.

## 0. Итог

1. **Min supported version уже реализован** серверным middleware (`FloraMobile:MinClientVersion`, `426 {error,minClientVersion}`) и клиентской обработкой в `@flora/client-core` → `/upgrade-required`; тесты существуют и перечислены ниже. Значение floor — операторское.
2. **Expo-сборка теперь отправляет парсируемую версию и реальную платформу:** helper [`client_version_header.ts`](../../apps/mobile/lib/client_version_header.ts) снимает `-alpha`/`+build` суффиксы (`0.15.0-alpha` → `0.15.0`) и берёт `process.env.EXPO_OS` (Expo инлайнит его без cast); `api.ts` и `session_store.ts` используют helper. Тесты — `client_version_header.test.ts` (6 кейсов, включая 4-компонентную версию). W9d native shell отправляет числовую `MAJOR.MINOR.PATCH` напрямую.
3. **Forced-update политика** записана: оператор поднимает floor, все API-вызовы через транспорт получают `426`, приложение уходит на экран обновления; экран ведёт Play-сборку Android в Google Play, iOS — в App Store по `FLORA_APP_STORE_URL` (fallback `https://flora.social` до фиксации листинга).
4. **Kill switch — записанная политика, не реализация:** ни одного mobile kill-switch ключа код сегодня не читает; политика target до появления server-backed config.
5. **Staged rollout/crash-free план** записан (internal → TestFlight/closed → 1% → 10% → 50% → 100%); числовые пороги помечены как target, их принимает оператор.
6. **DPoP verifier реализован в `P7-1-1`** (ES256, `iat` ±60 s, `ath`, `jkt`, replay cache per `jkt`, `cnf.jkt` issuance, refresh family binding, native-only `flora-api` gate). Gate record — human (security + Mobile lead), owner/date пусты; production auth заблокирован до записи.
7. **`fscp-mobile-ffi`** — четыре preview-символа (2 `extern "C"`, 2 JNI); единственный потребитель — secure-push preview в `apps/mobile` native-модулях; retirement target — W9e.
8. **i18n ICU MF1:** SoT, Rust/CSS codegen и parity существуют (P4-1a/P4-1b); Kotlin/Swift codegen добавлен (`generated/i18n_keys.kt`/`.swift`, 2026-12-07); mobile consumer отсутствует — M1/W9d i18n-гейты текущей Expo-сборкой не выполнены.

## 1. Минимальная поддерживаемая версия

### 1.1. Механизм (как реализовано)

| Слой | Файл | Факт |
| --- | --- | --- |
| Заголовок клиента | [`../../backend/crates/flora_api/src/client_version.rs`](../../backend/crates/flora_api/src/client_version.rs) | `CLIENT_HEADER = "X-Flora-Client"`; формат `{platform}/{version}`; версия берётся после первого `/`, build-метка после `+` отбрасывается |
| Конфиг (operator-owned) | тот же файл | `MinClientVersion::from_config` читает `FloraMobile:MinClientVersion`; пустое/отсутствующее значение выключает гейт |
| Сравнение версий | тот же файл | `DotnetVersion` — 2–4 числовых компонента, отсутствующий компонент = `-1` (`1.0 < 1.0.0`); нечисловая версия не парсится и **пропускается без блокировки** |
| Ответ | тот же файл | `426 Upgrade Required`, тело `{ "error": "Требуется обновление приложения.", "minClientVersion": <raw> }` (`UPGRADE_MESSAGE`) |
| Монтирование | [`../../backend/crates/flora_api/src/listeners.rs`](../../backend/crates/flora_api/src/listeners.rs) `SurfaceInputs::build` | middleware применён к обоим listener'ам; сравниваются запросы с `X-Flora-Client`. Web тоже шлёт заголовок (`apps/web/lib/api_client.ts` → `web/{NEXT_PUBLIC_APP_VERSION}`, proxy форвардит `x-flora-client`), поэтому глобальный floor при числовой web-версии затронет и web (у `apps/web` нет обработки `426`); сегодня `0.15.0-alpha` непарсируема и пропускается. Per-platform floor контрактом не предусмотрен |
| Чтение конфига | [`../../backend/crates/flora_api/src/lib.rs`](../../backend/crates/flora_api/src/lib.rs) `build_host` | значение читается при сборке роутера — изменение применяется рестартом процесса |
| Клиентский заголовок | [`../../packages/flora_client_core/src/api/client.ts`](../../packages/flora_client_core/src/api/client.ts) | `buildHeaders` и `multipartHeaders` ставят `X-Flora-Client: {platform}/{appVersion}` |
| Клиентская реакция на 426 | тот же файл | `authFetch` и `authPostForm` (включая путь после refresh) вызывают `onUpgradeRequired` и затем бросают `ApiRequestError(426)`; [`errors.ts`](../../packages/flora_client_core/src/api/errors.ts) — `isUpgradeRequired` |
| Mobile wiring | [`../../apps/mobile/lib/api.ts`](../../apps/mobile/lib/api.ts) | `clientIdentity: floraClientIdentity(process.env.EXPO_OS, Constants.expoConfig?.version)` — Expo инлайнит `EXPO_OS`, парсируемая версия через [`client_version_header.ts`](../../apps/mobile/lib/client_version_header.ts); `onUpgradeRequired: () => router.replace("/upgrade-required")` |
| Session controller header | [`../../apps/mobile/stores/session_store.ts`](../../apps/mobile/stores/session_store.ts) | `clientHeader: floraClientHeader(process.env.EXPO_OS, Constants.expoConfig?.version)` — тот же парсируемый заголовок на пути `/api/auth/me`; ранее был жёстко `android/0.15.0-alpha` |
| Экран | [`../../apps/mobile/app/upgrade-required.tsx`](../../apps/mobile/app/upgrade-required.tsx) | Текст «Требуется обновление» + ссылка `https://flora.social`; retry/dismiss нет |

**Тесты (существующие + новый helper-тест):**

| Файл | Тест |
| --- | --- |
| `backend/crates/flora_api/src/client_version.rs` | `outdated_client_gets_426_with_contract_body` |
| | `passthrough_cases_match_reference` |
| | `version_parse_matches_system_version_semantics` |
| [`backend/crates/flora_api/tests/host_parity.rs`](../../backend/crates/flora_api/tests/host_parity.rs) | `outdated_client_gets_426_on_native_route` |
| [`apps/mobile/lib/client_version_header.test.ts`](../../apps/mobile/lib/client_version_header.test.ts) | `strips prerelease and build suffixes`; `keeps numeric versions with two to four components`; `fails closed for missing or malformed versions`; `uses the real platform and a parseable version`; `maps non-mobile platforms to the web identity`; `builds the header with a parseable version` |

**Значение конфига — операторское.** В репозитории ключ присутствует только с пустым значением — [`backend/appsettings.json`](../../backend/appsettings.json) (`"MinClientVersion": ""`; пустое = гейт выключен; слои конфига — [`architecture.md`](../../architecture.md) §4.8). Floor выставляет оператор развёртывания, а не код. Один глобальный floor; отдельного per-platform значения контракт не имеет.

**Fail-closed поведение helper'а.** Отсутствующая или неразборчивая версия отправляется как `0.0.0`, поэтому при выставленном floor такой клиент принудительно обновляется. Prerelease-суффикс отбрасывается: `X.Y.Z-alpha` сравнивается как `X.Y.Z`, то есть floor, равный релизу, не выталкивает prerelease-сборку. На пути `/api/auth/me` ответ `426` превращается в `degraded("http")`; store не отдаёт данные, а экран обновления достигается следующим transport-вызовом (fail-closed, не обход гейта).

### 1.2. Зафиксированные gap'ы

| Gap | Факт | Статус |
| --- | --- | --- |
| Pre-release версия | `apps/mobile/app.json` / `package.json` — `0.15.0-alpha`; `DotnetVersion::parse` требует 2–4 числовых компонента | **fixed для Expo-заголовка 2026-12-01:** `client_version_header.ts` снимает суффиксы; W9d native shell отправляет числовую `MAJOR.MINOR.PATCH` напрямую |
| Платформа в заголовке | ранее `apps/mobile/lib/api.ts` всегда ставил `platform: "android"` | **fixed 2026-12-01:** платформа из `process.env.EXPO_OS` (Expo инлайнит; fallback `web`) → `android`/`ios`/`web`; middleware платформу не читает, per-platform floor остаётся отдельной задачей |
| Нет клиентского теста 426 | `grep` по `*.test.ts` в `packages/flora_client_core` не находит `426`/`onUpgradeRequired` | open — `P7-1-followup-426-client-test` (§9); поведение клиента держится только серверными тестами |

## 2. Политика принудительного обновления

1. **Момент поднятия floor.** Оператор поднимает `FloraMobile:MinClientVersion` до версии нового релиза, когда в сторе уже доступна сборка с этой версией (или одновременно с публикацией), и перезапускает процесс: значение читается при `build_host`.
2. **Что видит старый клиент.** Любой запрос транспорта `@flora/client-core` с распознанной устаревшей версией получает `426` и тело `{error,minClientVersion}`; транспорт вызывает `onUpgradeRequired`, приложение уходит на `/upgrade-required`. Экран не предлагает продолжить работу; повторный запрос снова возвращает `426`, поэтому обойти гейт данными нельзя. Жёсткая блокировка навигации (нельзя вернуться назад) текущей реализацией не гарантируется — это follow-up, не эта волна.
3. **Store links (implemented 2026-12-07).** Экран `/upgrade-required` выбирает ссылку по платформе через [`store_links.ts`](../../apps/mobile/lib/store_links.ts): Play-сборка Android (`extra.playStoreBuild`) открывает Google Play для runtime package (fallback `social.flora.mobile`), iOS — `extra.storeLinks.ios` (оператор задаёт `FLORA_APP_STORE_URL` до фиксации листинга/numeric id), dev/sideload Android и остальные платформы — прежний `https://flora.social`. Production-профиль EAS — `app-bundle` с `FLORA_DISABLE_SIDELOAD_UPDATES=1` ([`../../apps/mobile/eas.json`](../../apps/mobile/eas.json), [`../../apps/mobile/app.config.ts`](../../apps/mobile/app.config.ts)), то есть Play-сборка обновляется через стор, а не APK-каналом. Тесты — `store_links.test.ts` (10 кейсов).
4. **Никакого silent downgrade.** Floor не понижается релизным конвейером молча. Понижение — только явный операторский rollback с записанной причиной; клиенты, уже получившие `426`, продолжают его получать до установки новой версии.
5. **Связь с DPoP.** До закрытия DPoP gate на native listener работает прежний путь: plain Bearer разрешён с rate-limit ([`../media/signed_urls.md`](../media/signed_urls.md) §4.1). Version gate и DPoP gate независимы; после DPoP gate plain Bearer для native public запросов отклоняется (§5).
6. **Наблюдаемость.** Доля `426` на native поверхности и распределение `X-Flora-Client`-версий — операторская метрика релиза; отдельного серверного счётчика эта волна не вводит.

## 3. Feature/route kill switch — записанная политика (target)

**Статус: target, не реализовано.** Код сегодня не читает ни одного mobile kill-switch значения. Единственные существующие флаги — build-time (`APP_VARIANT`, `FLORA_DISABLE_SIDELOAD_UPDATES` в `app.config.ts`); runtime-конфигурация мобильного приложения — только публичные `EXPO_PUBLIC_API_URL`, `EXPO_PUBLIC_GOV_URL`, `EXPO_PUBLIC_SENTRY_DSN`. Ключи и поля в этом разделе намеренно не вводятся: политика становится обязательной после появления server-backed config и отдельного решения о его владельце.

| Аспект | Политика |
| --- | --- |
| Scope | Route group / feature: `auth`, `messages/chat`, `feed`, `profile`, `settings`, `music`, `communities`, `notifications`, `people`, push-preview. Гранулярность — группа, не отдельный экран |
| Owner | Mobile lead (продуктовая область) + security (security-relevant переключатели); исполнение — оператор |
| Fail-closed (security-relevant) | `auth`/session, `messages/chat` (включая FSCP unlock и отправку), `profile` (приватность), `settings/security` (2FA), push-preview (расшифровка). Неизвестное/недоступное состояние флага → поверхность **выключена** |
| Fail-open (косметика) | Декоративная часть ленты, просмотр music, просмотр communities, бейдж notifications, share-карточки. Неизвестное/недоступное состояние → поверхность **включена**; блокировка не даёт выигрыша в безопасности |
| Telemetry | Каждая оценка флага (surface + state + причина) должна уходить в существующий sink `@flora/client-core/telemetry` (Sentry breadcrumbs, [`../../apps/mobile/lib/sentry.ts`](../../apps/mobile/lib/sentry.ts)); без токенов/ключей/PII. Выделенного события в `TelemetryEvent` сегодня нет — добавляет follow-up |
| Follow-up marker | `P7-1-followup-killswitch`: server-backed config + клиентский reader + тесты fail-closed/fail-open + событие телеметрии + запись владельца конфига. Не назначен этой волной |

Правило ввода: kill switch не должен становиться вторым источником истины для фич и не заменяет version gate. Пока config не существует, выключение фичи выполняется релизом/floor'ом, а не флагом.

## 4. Staged rollout и crash-free gate-план

**Источник crash-free и производительности:** Sentry (`@sentry/react-native`, DSN через `EXPO_PUBLIC_SENTRY_DSN`, `tracesSampleRate: 0.2`, native enabled) — [`../../apps/mobile/lib/sentry.ts`](../../apps/mobile/lib/sentry.ts); существующее событие `cold_start_ms` в `TelemetryEvent` (`packages/flora_client_core/src/telemetry/index.ts`). Метрики — на профилях `mobile-ref` / `mobile-low-end` ([`../perf/budgets.md`](../perf/budgets.md)). План относится к store-дистрибуции W9d; до неё доступны стадии internal/preview (EAS `development`/`preview`).

| Стадия | Аудитория | Crash-free sessions (target) | Условия перехода |
| --- | --- | --- | --- |
| Internal | dev/preview-сборки (`eas.json` `development`/`preview`) | ≥ 99.0% | нет P1; cold start и FFI-инициализация в бюджете; M1 evidence собран |
| TestFlight / closed | приглашённые тестеры | ≥ 99.5% | неделя стабильности; 0 P1; a11y/IME-прогон устройства (human) выполнен |
| 1% | store staged rollout | ≥ 99.7% | стадия ≥ 2 суток; нет кластера крашей |
| 10% | store staged rollout | ≥ 99.8% | стадия ≥ 3 суток; тот же порог |
| 50% | store staged rollout | ≥ 99.9% | стадия ≥ 3 суток |
| 100% | store staged rollout | ≥ 99.9% | ≥ 7 суток, 0 P1/P2, store review пройден |

**Пороги — target-предложение.** Финальные числа, длительности стадий и владельца фиксирует оператор при выпуске (owner/date); агент их не объявляет принятыми. Бюджеты, на которые опираются условия перехода, уже записаны: cold start ≤ 2.5 s, first interactive ≤ 3.0 s, INP p75 ≤ 200 ms, memory ≤ 200 MB, host glue ≤ 500 строк / ≤ 30 KB, AAB ≤ 40 MB, FFI init ≤ 50 ms.

**Abort:** падение crash-free ниже порога стадии; любой P1 (потеря данных, сломанный auth, невозможность отправить сообщение); краш-кластер в одной версии ОС/устройстве; выход mobile-бюджетов. Действие — остановить расширение стадии (не откатывать установленные сборки), исправить и выпустить новую версию.

**Rollback:**
1. Поднять `FloraMobile:MinClientVersion` — старая сборка блокируется экраном обновления (при условии числовой версии, §1.2).
2. Kill switch для конкретной поверхности — только после `P7-1-followup-killswitch`; сегодня недоступен.
3. Store console: остановить staged rollout / phased release — human-only действие оператора.

**Human-only:** store review (Google Play / App Store), TestFlight review, устройство-a11y (VoiceOver/TalkBack) и IME-прогон. Не DoD агента.

## 5. DPoP gate

### 5.1. Что реализовано (P7-1-1)

| Часть | Файл | Факт |
| --- | --- | --- |
| Verifier | [`../../products/flora_social/crates/modules/flora_auth/src/infrastructure/dpop.rs`](../../products/flora_social/crates/modules/flora_auth/src/infrastructure/dpop.rs) | ES256 / P-256 (`DPOP_PROOF_ALG`, `DPOP_PROOF_CURVE`), `typ=dpop+jwt`, `htm`/`htu`/`iat`/`jti`/`ath`; окно `DPOP_PROOF_WINDOW_SECONDS = 60`; предел `jti` 256 B, proof 4 KiB |
| Replay cache | тот же файл | per-instance in-memory, per `jkt`: TTL `DPOP_REPLAY_TTL_SECONDS = 120` (2× окна), ёмкость 8192 глобально / 32 на ключ, evict-oldest; отравленный/нулевой кэш — fail closed |
| Контракт порта | [`../../products/flora_social/crates/modules/flora_auth_contracts/src/lib.rs`](../../products/flora_social/crates/modules/flora_auth_contracts/src/lib.rs) (package `flora-auth-contracts`) | `DpopProofVerifier`, `DpopProofRequest`, `DpopVerificationError`, `DpopEnforcement`, `VerifiedDpopJkt` |
| Issuance | [`../../products/flora_social/crates/modules/flora_auth/src/infrastructure/jwt.rs`](../../products/flora_social/crates/modules/flora_auth/src/infrastructure/jwt.rs) | `issue_access_token_with_cnf` → `cnf.jkt`; `dpop_token_type` → `token_type: "DPoP"`; `JwtAccessTokenBindingResolver` |
| Login/register/refresh | `flora_auth::application::{login,register,refresh}.rs` | `*_with_dpop` пишут `cnf.jkt` только когда proof уже проверен на token-endpoint |
| Refresh family binding | [`../../products/flora_social/crates/modules/flora_auth/src/application/refresh_binding.rs`](../../products/flora_social/crates/modules/flora_auth/src/application/refresh_binding.rs) | первый proof привязывает family к `jkt`; тот же ключ ротирует; чужой ключ/без proof — отказ; несовпадение → revoke family; TTL следует refresh lifetime |
| `flora-api` gate | [`../../backend/crates/flora_api/src/dpop.rs`](../../backend/crates/flora_api/src/dpop.rs) | `NativeDpopGate`, `enforce_dpop`; конфиг `Api:Dpop:Enforced` (`false`/отсутствие — гейт не монтируется, не-boolean — ошибка старта); коды `auth.dpop.proof_required`, `auth.dpop.bearer_rejected`, `auth.dpop.access_token_unbound`, `auth.dpop.authorization_scheme_unsupported`; недоступный replay cache — `503` |
| Порядок | [`../../backend/crates/flora_api/src/listeners.rs`](../../backend/crates/flora_api/src/listeners.rs) | гейт только на native listener, после gateway-fallback и до маршрута; shell listener не гейтится |

### 5.2. Тесты-доказательства (существующие)

| Файл | Тесты |
| --- | --- |
| [`backend/crates/flora_api/tests/dpop_gate.rs`](../../backend/crates/flora_api/tests/dpop_gate.rs) (15) | `plain_bearer_is_rejected_and_never_reaches_the_route`, `proof_is_checked_with_method_url_and_token`, `token_without_proof_is_rejected_with_the_required_code`, `anonymous_paths_keep_working_after_the_gate`, `refresh_style_proof_without_authorization_is_verified_without_ath`, `verifier_failure_maps_to_a_stable_code`, `pre_gate_native_behavior_is_unchanged`, `dpop_gate_precedes_the_client_version_hint_for_authenticated_requests`, `gateway_fallback_is_gated_before_the_upstream_call`, `bound_token_is_checked_against_its_cnf_jkt`, `bound_token_with_a_foreign_key_is_rejected`, `unbound_token_is_rejected_only_after_the_gate`, `unavailable_replay_cache_is_503`, `shell_listener_is_not_gated`, `gate_does_not_leak_internal_http_semantics` |
| [`backend/crates/flora_api/tests/dpop_boundary.rs`](../../backend/crates/flora_api/tests/dpop_boundary.rs) (5) | `host_never_imports_the_auth_module_crates_directly`, `manifest_does_not_depend_on_the_auth_module_crates`, `dpop_surface_is_imported_from_the_product_composition`, `host_never_touches_the_database`, `host_does_not_import_other_module_internals` |
| `flora_auth::infrastructure::dpop` (28) | ключевые: `iat_window_is_exactly_plus_minus_sixty_seconds`, `ath_is_required_and_must_match_the_token`, `expected_jkt_binding_is_enforced`, `htm_tamper_is_rejected_after_resigning`, `htu_tamper_is_rejected_after_resigning`, `replay_of_the_same_jti_is_rejected`, `same_jti_from_a_different_key_is_not_a_replay`, `replay_cache_expiry_allows_reuse_after_ttl`, `global_full_evicts_the_oldest_entry_and_still_accepts`, `per_jkt_cap_limits_one_key`, `poisoned_replay_cache_still_fails_closed`, `restart_loses_the_replay_cache_so_a_proof_may_be_replayed_once` |
| `flora_auth::application::refresh_binding` (12) | `first_proof_binds_and_the_same_key_keeps_rotating`, `unbound_family_without_proof_keeps_the_web_path`, `bound_family_without_proof_is_rejected`, `another_device_key_is_rejected_without_rebinding`, `families_are_isolated`, `matching_proof_slides_the_expiry`, `full_store_of_live_bindings_fails_closed`, `ttl_follows_the_configured_refresh_lifetime` |
| `flora_auth::infrastructure::jwt` | `cnf_jkt_roundtrips_and_is_the_last_claim`, `token_type_matches_the_issuance_binding`, `unbound_issuance_is_byte_identical_to_the_frozen_wire_set`, `tampered_token_is_not_confirmed_by_the_resolver`, `malformed_confirmation_rejects_the_token` |
| [`backend/tests/parity/tests/jwt_vectors.rs`](../../backend/tests/parity/tests/jwt_vectors.rs) (3) | `csharp_issued_token_validates_in_rust`, `rust_issued_token_reproduces_csharp_wire_payload_exactly`, `committed_cross_vector_is_reproducible_from_rust_implementation` |

**Записанное поведение потери кэша:** `restart_loses_the_replay_cache_so_a_proof_may_be_replayed_once` фиксирует, что per-instance in-memory cache теряется при рестарте и proof может быть принят повторно один раз. Для >1 инстанса ingress обязан быть sticky-by-`jkt` (owner infrastructure; в этой волне не реализуется) — [`../security/token_lifecycle.md`](../security/token_lifecycle.md) §3. Redis на native hot path не вводится.

### 5.3. Gate record — human

| Gate | Owner | Date | Status |
| --- | --- | --- | --- |
| DPoP token binding gate | security + Mobile lead | — | **signature waived (user decision 2026-12-09)**; technical evidence §5.2 stays hard |

- Production auth заблокирован до **технической** evidence: §5.2 тесты зелёные в release-артефакте + оператор включает `Api:Dpop:Enforced`; signature-record снят решением пользователя 2026-12-09 ([`human_gates_closure.md`](human_gates_closure.md) row 28). `W9c1` — internal/TestFlight-only, `W9c2` не стартует до этой же технической evidence ([`implementation_plan.md`](implementation_plan.md) §10 `P7-3`/`P7-4`).
- После включения: plain Bearer для native public запросов отклоняется; до включения: legacy native Bearer с rate-limit.
- Evidence для записи — тесты §5.2 + topology/failure-mode запись; signature-компонент снят, evidence-компонент остаётся обязательным.

## 6. `fscp-mobile-ffi` — инвентаризация preview-символов

Crate `fscp-mobile-ffi` ([`../../products/fscp/crates/fscp_mobile_ffi/Cargo.toml`](../../products/fscp/crates/fscp_mobile_ffi/Cargo.toml)) — member общего workspace (`Cargo.toml` members + workspace dep), `cdylib`/`staticlib`/`rlib`; `jni = "=0.21.1"` только под `target_os = "android"`.

| Символ | Вид | Назначение |
| --- | --- | --- |
| `fscp_mobile_generate_preview_keypair` | `#[unsafe(no_mangle)] pub unsafe extern "C" fn` | Генерирует installation preview keypair (X25519) в caller-owned буфер: JSON `{"previewKeyId","publicKeyBase64Url","privateKeyBase64Url"}` |
| `fscp_mobile_open_notification_preview` | `#[unsafe(no_mangle)] pub unsafe extern "C" fn` | Открывает preview wire в caller-owned UTF-8 буфер (NUL-terminated) |
| `Java_expo_modules_florasecurepush_FscpPreviewNative_openPreview` | JNI (`#[unsafe(no_mangle)] pub extern "system" fn`, `mod android`) | JNI-обёртка над `open`; возвращает `jstring` или null |
| `Java_expo_modules_florasecurepush_FscpPreviewNative_generateKeypair` | JNI (`mod android`) | JNI-обёртка над `generate_keypair_json` |

**Коды результата:** `FSCP_PREVIEW_OK = 0`, `FSCP_PREVIEW_INVALID_ARGUMENT = -1`, `FSCP_PREVIEW_OPEN_FAILED = -2`, `FSCP_PREVIEW_OUTPUT_TOO_SMALL = -3`. Приватный ключ затирается после использования (`private_key.fill(0)`); JSON-контракт — только для host glue.

**Потребители сегодня (единственный путь — push preview, не messaging):**

| Платформа | Файл | Как |
| --- | --- | --- |
| Android | [`../../apps/mobile/modules/flora_secure_push/android/src/main/java/expo/modules/florasecurepush/SecurePushKeyStore.kt`](../../apps/mobile/modules/flora_secure_push/android/src/main/java/expo/modules/florasecurepush/SecurePushKeyStore.kt) | `FscpPreviewNative.generateKeypair()` (через `external fun`), ключ шифруется Android Keystore |
| Android | `…/FloraSecurePushMessagingService.kt` | `FscpPreviewNative.openPreview(...)` при показе push |
| iOS | [`../../apps/mobile/targets/flora_secure_push_nse/NotificationService.swift`](../../apps/mobile/targets/flora_secure_push_nse/NotificationService.swift) | Прямой вызов C-символа `fscp_mobile_open_notification_preview` в Notification Service Extension |

**Тестовое покрытие:** в crate нет `tests/` и нет unit-тестов — только `src/lib.rs`. Примитив покрыт в `fscp_crypto` (`notification_preview.rs`::`opens_generated_typescript_vector`). Это записанный факт, не «зелёный» гейт.

**Сборочная обвязка (входит в scope retirement, не только символы):** `scripts/build_fscp_mobile_android.ps1`, `scripts/build_fscp_mobile_android.sh`, `scripts/build_fscp_mobile_ios.sh` собирают `libfscp_mobile_ffi.so`/`.a` и xcframework; `scripts/mobile_android_env.ps1` проверяет наличие `jniLibs/arm64-v8a/libfscp_mobile_ffi.so`; crate зарегистрирован в `tools/architecture.toml` (`functional-kernel`).

**Retirement:** target W9e ([`implementation_plan.md`](implementation_plan.md) `P7-1`/`P7-6`) — удаление crate/артефактов вместе с `@flora/client-core`, `products/frc/ts`, `packages/flora_design`, когда secure-push preview переедет на `flora-client-ffi`/native adapter и не останется supported consumer. Messaging/E2E-потребителя у поверхности нет, поэтому retirement не блокирует chat.

## 7. i18n ICU MF1 — состояние

| Что есть | Факт |
| --- | --- |
| SoT | [`../../i18n/README.md`](../../i18n/README.md) — ICU MF1 subset, закрытый список конструкций (choice 42), локали `en`/`ru`/`ar`, fallback `ru → en`, missing key — build failure |
| Каталоги | `i18n/{en,ru,ar}/common.json` |
| Codegen | [`../../libs/flora_tokens/generated/i18n_keys.rs`](../../libs/flora_tokens/generated/i18n_keys.rs) — typed key constants; [`../../libs/flora_tokens/generated/i18n_keys.kt`](../../libs/flora_tokens/generated/i18n_keys.kt) и [`../../libs/flora_tokens/generated/i18n_keys.swift`](../../libs/flora_tokens/generated/i18n_keys.swift) — те же константы для native (2026-12-07); drift-тест на все три файла; регенерация `cargo run -p flora-tokens --bin flora-tokens-generate` |
| Parity | `cargo test -p flora-tokens` — keys/placeholders/обязательные CLDR-категории plural |
| Runtime (web) | `flora-ui::i18n` (P4-1b): `Locale`/negotiate, `plural`/`selectordinal`/`offset`/`#` |

| Чего нет | Факт |
| --- | --- |
| Mobile consumer | Kotlin/Swift артефакты в `libs/flora_tokens/generated` есть (`i18n_keys.kt`/`.swift`, 2026-12-07); Gradle/Xcode-подключение и runtime-форматтер отсутствуют; mobile consumer отсутствует |
| Локализация Expo-UI | `apps/mobile` содержит русские литералы и ручные плюрализаторы: `lib/last_seen_ru.ts` (`pluralRu`), `lib/group_chat_types.ts` (`formatGroupMembersLabel`); импортов i18n-каталога в приложении нет |
| M1/W9d parity | i18n parity/plural — гейт `P7-3b`/`P7-5`; текущей Expo-сборкой он не выполнен |

**Контракт target:** Mobile потребляет generated Kotlin/Swift contract, не source `apps/_shared` (P4-1a/P4-1b). W9a проверяет только наличие scaffold'а и parity-теста — код в этой волне не менялся.

## 8. Human wait-states

| Wait-state | Гейт | Owner | Date | Status |
| --- | --- | --- | --- | --- |
| Mobile route-list sign-off (W9a) | `W9d`/`W9e` не стартуют | Mobile owner + Product owner | — | `waived (user decision 2026-12-09)`; route list — evidence |
| DPoP gate record | production auth (`W9c1` production, `W9c2`) | security + Mobile lead | — | **signature waived (user decision 2026-12-09)**; hard gate — техническая evidence §5.2 + `Api:Dpop:Enforced` |
| Store review | W9d store packaging/release | оператор / store console | — | `human wait-state (not started)` |
| Device a11y/IME (M1/M2) | `P7-3b`/`P7-4b` | device lab | — | `partial 2026-12-09` — structural a11y/IME/TalkBack pass, tab-label defect fixed; FCS-2 send/receive blocked on missing v2 UI wiring (`5b-mobile`), see [`p7_4b_device_evidence.md`](p7_4b_device_evidence.md) §6 |
| M1/M2 sign-offs (`P7-3b`/`P7-4b`) | W9d/W9e | architect + product owner | — | `waived (user decision 2026-12-09)`; evidence — §8 a11y/IME строка + parity/E2E/media/budgets |
| Staged rollout/crash-free execution | release после W9d | оператор | — | `human wait-state (not started)` |

Подписи waived решением пользователя 2026-12-09; evidence-компоненты и операторские действия остаются открытыми; имена и даты не подставляются.

## 9. Follow-ups (agent lane, не назначены этой волной)

1. `P7-1-followup-version-format` — W9d native shell отправляет числовую `MAJOR.MINOR.PATCH` напрямую; contract per-platform floor.
2. ~~`P7-1-followup-426-client-test`~~ — **закрыт (2026-12-07):** тесты `authFetch`/`authPostForm` → `onUpgradeRequired` once + throw 426 в [`client.auth.test.ts`](../../packages/flora_client_core/src/api/client.auth.test.ts) L1242–1300; прогон `npm run test` в `packages/flora_client_core` — 625 passed, 5 skipped.
3. `P7-1-followup-killswitch` — server-backed config + reader + fail-closed/fail-open тесты + телеметрия (§3).
4. ~~`P7-1-followup-store-links`~~ — **закрыт (2026-12-07):** [`store_links.ts`](../../apps/mobile/lib/store_links.ts) + `store_links.test.ts`; экран [`upgrade-required.tsx`](../../apps/mobile/app/upgrade-required.tsx) использует `upgradeStoreLink()`; `app.config.ts` пробрасывает `extra.storeLinks.ios` из `FLORA_APP_STORE_URL`.
5. ~~`P7-1-followup-i18n-mobile`~~ — **codegen закрыт (2026-12-07):** `generate_i18n_kotlin`/`generate_i18n_swift` + checked-in `generated/i18n_keys.kt`/`.swift` (267 ключей, 3 локали), drift в `cargo test -p flora-tokens`; **consumer остаётся** — Gradle/Xcode-подключение и runtime-форматтер — P7-4b/W9d.
