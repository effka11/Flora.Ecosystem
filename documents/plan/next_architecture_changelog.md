# next-architecture — история ревизий

**Назначение:** журнал изменений [`next_architecture.md`](../../next_architecture.md). Нормативные решения — в ADR; карта и инварианты — в самом документе. Журнал не является источником истины для текущей архитектуры.

## End-state: full web + mobile migration — 2026-12-12 (ADR-29)

Директива пользователя 2026-12-12: end-state включает полный инвентарь web (Tier 1 + Tier 2 + chat, 22 page-файла), Gov (10) и mobile (47 файлов, включая auxiliary); визуальный паритет с TS-версией и data-plane parity — обязательные гейты. Зафиксировано [`ADR-29`](../adr/adr_29_client_end_state.md): Tier 2 входит в `W7b2a1`/`W7c`, Gov `/moderation` — живой data plane в W8, mobile auxiliary — в `W9c3`/`W9d`; новые страницы после freeze — только Rust/native. Геометрия — [`ADR-28`](../adr/adr_28_client_trellis.md). Evidence — [`visual_parity.md`](visual_parity.md), [`client_trellis.md`](../design/client_trellis.md). Синхронизированы `transition.md`, `committed_routes.md`, `stage2b_rust_ui.md`, `status_matrix.md`, `target_summary.md`, `estimates.md`.

## Naming rule — ADR-25 — 2026-11-22 (docs-only)

Введено правило путей; product scope, волны и DoD не меняются, кроме добавленной naming-волны.

- **ADR-25 accepted.** Все файлы и каталоги — `snake_case`, включая `products/` и `apps/`; `Qwer.Qwer` и аббревиатуры — только отображаемые имена продуктов/проектов; исключения — обязательный формат/generated/frozen/замороженные публичные адреса (`tools/path_names.allowlist.json`).
- **Волна нормализации — `W6c` / `P6-0`**, посреди плана: после стабилизации путей P4-1b/P5-3 и до `P6-1`/`W7b2a1`; не гейтится G2; mid-wave rename вне неё запрещён; exit — `check_path_names` с пустым baseline.
- **Не меняются:** HTTP routes, wire/contract IDs, package/crate names, env/DB/i18n/CSS identifiers, `documents/test-vectors/**`, `artifacts/contract-fixtures/**`; корень `Flora.Ecosystem` переименовывает пользователь.
- **Синхронизированы:** `architecture.md` §1.1/§2.1/§2.8/§4.9/§12, `implementation_plan.md` §0/§2/§2.1/§9/§11.1/§12/§15–§17, `transition.md` §11, `execution_record.md` §1/§4, `status_matrix.md`, `agents.md`, `stage2b_rust_ui.md` §2, ADR-01, `documents/adr/readme.md`.

## Choices closure rev 21.3 — 2026-11-15 (docs-only)

Закрывает открытые альтернативы W0a; product scope, волны и DoD не меняются. Canonical — W0a record items 40–43.

- **Native token binding — DPoP (RFC 9449), ES256.** Per-device non-exportable key в OS secure store; proof (`htm`/`htu`/`iat`/`jti`/`ath`) на каждом native public запросе; refresh family bound to `jkt`; plain Bearer rejected; app attestation — optional issuance-time check; Desktop — DPoP only. Canonical — [`token_lifecycle.md`](../security/token_lifecycle.md) §3.
- **Shell → `flora-api` service identity — short-lived service JWT.** EdDSA, KMS-backed `kid` ring, `aud=flora-api-internal`, TTL ≤5 min, refresh at 50%, overlap ≥ TTL + 60 s; revocation — `kid` retirement; mTLS — escalation при service mesh/SPIFFE.
- **i18n SoT — ICU MessageFormat 1 subset.** Catalogs `i18n/<locale>/*.json`; codegen Rust/Android/iOS; `select` — generated per-case keys; numbers/dates — platform formatters; `i18n-parity` en/ru/ar; fallback `ru → en`. Canonical — [`pre_execution_decisions.md`](pre_execution_decisions.md) §11.3.
- **ADR-23 — accepted.** Leptos primary; Dioxus — contingency; activation only by recorded ADR-20 §10 framework-spike decision; one substrate in production. Canonical — [`ADR-23`](../adr/adr_23_framework_contingency.md).

## Execution closure rev 21.3 — 2026-11-15 (docs-only)

Ревизия ревью закрыла шесть исполнимых вопросов и одно противоречие cache policy; product scope не меняется.

- **ReplayStore.** Shell-owned Redis-backed TTL registry для `bridge_ticket`/`form_token`; atomic `SET NX PX`; fail closed; in-memory — dev/single-node only. Canonical — [`origin_bridge.md`](../security/origin_bridge.md), [`web_upstream_trust.md`](../security/web_upstream_trust.md).
- **Form token.** `form_token` TTL 30 min default / 60 min Gov long-form; standalone signed token (`aud=web-form`), TTL independent of `RenderContext`; single-use; replay within 10 min returns cached result; expiry re-renders form; hash — `Idempotency-Key`; `RenderContext` remains ≤60 s.
- **TS fallback.** Rust-first; new sessions/tabs use Rust; security fix that cannot be backported → `fscp_fallback_disabled` + forced reload; `W2c1b` split into `W2c1b-security` (non-chat) and `W2c1b-chat` (after `W7b2a2`).
- **Cache policy.** `ClientCacheSnapshot` — единственный client-side cache (dehydrated SSR snapshot); persisted projections (`fscp.*`, `chat.cache`) — state, не cache; client-side read-through не вводится; read-through only server-side for public/non-user data; W0a fixes default, G2 validates.
- **Dioxus errata.** [`ADR-23`](../adr/adr_23_framework_contingency.md) (`proposed`; accepted same day — см. Choices closure): Leptos primary; Dioxus approved contingency within Rust UI substrate; activation only by recorded ADR-20 §10 framework-spike decision; no superseding ADR.
- **Upstream kill switch.** Per-route `upstream_enabled=false` + global disable; shell serves 503/maintenance for affected residual routes; no Next.js auth edge after W7a production closure / W7c; revoke/rotate upstream keys on incident; rewriter fail closed.
- **Wrap nonce.** `wrap_aead`/`wrap_nonce`: AES-KW without nonce or AES-GCM CSPRNG nonce, unique per KEK, wrap limit + rotation — [`client_state_envelope.md`](../security/client_state_envelope.md) §3.
- **Web/Gov CI.** Explicit `apps/web`/`apps/gov` typecheck/lint/test/audit jobs in W0b; root `npm run ci` не покрывает.

## Review closure rev 21.2 — 2026-11-14 (docs-only)

Независимое ревью по пяти осям (security/simplicity/performance/reliability/extensibility) закрыло остаточные границы; product scope не меняется.

- **Next.js upstream trust.** `UpstreamContext` — read-only (`GET`/`HEAD`/`OPTIONS`); мутации только shell; `RenderContext` — form-scoped single-use token; session CSRF не покидает shell; inbound `X-Flora-*`/`Authorization`/cookies strip; HTML allowlist-rewriter + fuzz. Canonical — [`documents/security/web_upstream_trust.md`](../security/web_upstream_trust.md).
- **Token lifecycle.** Web — `__Host-` cookies + shell refresh; `flora-client` web token-free; native — core + OS secure store; `TokenStore`/`SessionTransport`; один refresh owner на платформу. Canonical — [`documents/security/token_lifecycle.md`](../security/token_lifecycle.md).
- **KEK rotation.** Dedicated Worker; transient extractable DEK только на rewrap; Worker terminate; no zeroize claim; residual risk; при неприемлемом риске — re-encrypt envelope. Обновлены §8.3, §0.5, §0.8, [`client_state_envelope.md`](../security/client_state_envelope.md) §5.2/§7.
- **FFI delivery.** Critical kinds non-droppable + backpressure; droppable — counters; `state.snapshot`/resync; `generation`. Canonical — [`documents/security/ffi_abi.md`](../security/ffi_abi.md).
- **Backup/RPO.** W0a фиксирует cadence/RPO; last-backup UX; stale/offline restore drill; production envelope write gate включает RPO.
- **Media.** `media-signing-contracts` создаётся W2a1s; batch sign для list/feed; expiry refresh-on-403; [`signed_urls.md`](../media/signed_urls.md) — target-normative после ADR-10.
- **CSP/browser parity.** Per-browser CSP/TT/COEP status (`enforced`/`fallback`/`residual`); WebKit/Firefox tests. Canonical — [`documents/security/csp.md`](../security/csp.md).
- **Service identity.** mTLS/short-lived service token rotation/revocation/overlap; non-shell probe 403/404.
- **Messaging origin artifact.** Отдельный route group/`wasm-entry` `chat` + бюджет; first-use approve/key-backup fallback; no shell-origin chat keys. Canonical — [`origin_bridge.md`](../security/origin_bridge.md).
- **Web/Gov CI.** Явные CI-jobs typecheck/lint/test/audit; root `npm run ci` их не покрывает.
- **Doc drift.** FGCE engine/bindings — existing; `products/frc/ts` — W9e; `apps/_shared/server` — canonical; ADR-02 — `superseded by ADR-19 → ADR-22`; ADR-16 — accepted; ADR-01 path note fixed; W2a1s — внутри W2a1 estimate.
- **Синхронизированы:** `next_architecture.md` (§0.8, §1, §2, §5, §7–§15), `status_matrix.md`, `target_summary.md`, `transition.md`, `estimates.md`, `budgets.md`, `pre_execution_decisions.md`, `client_state_envelope.md`, `signed_urls.md`, ADR-01/02/16, canonical specs.

## Ревизия 21 (platform UI substrates) — 2026-11-14

Зафиксирована языковая цель: **Web/Gov — Leptos (Rust); Mobile — native Kotlin/Compose + Swift/SwiftUI + Rust core; Desktop — не разрабатывается, зарезервирован; core везде Rust.**

- **ADR-22 accepted.** Web Leptos committed (ADR-18 сохраняется); Mobile native committed; Desktop reserved; один FFI/bridge contract для Mobile.
- **ADR-19 superseded.** Rust UI в system WebView, Tauri 2 Mobile, `flora-client-host`, `apps/mobile/view`, `apps/mobile/wasm-entry`, WebView threat model — удалены из target. `flora-client-ffi` становится UI path; bridge DTO — `flora-client-bridge-contracts`; generated Kotlin/Swift/Rust.
- **ADR-17 deferred/reserved.** Desktop не разрабатывается; `apps/social_desktop`/`apps/gov_desktop` (README-only), Desktop-крейты и волны `W3/W4/W5a/W5b/W6` не создаются; `desktop_track.md` — future reference; запуск — new ADR after `W7c`/`W9e`.
- **0 TS.** Web — Leptos; Mobile — native Kotlin/Swift; TS/Expo удаляются до `W9d`/`W9e`; Kotlin/Swift UI — target, не residual. `products/fscp/ts` — W2c1b; `@flora/client-core`/`packages/flora_design` — W9e.
- **W9 re-scope.** W9a core/FFI + bridge + native shell; W9b native modules; W9c1 native auth/tabs (M1); W9c2 native messages; W9c3 native feed/profile/settings (M2); W9d cutover/Expo removal; W9e TS removal.
- **Оценки.** Mobile native ×2 — rebaseline в W0a; числа — только `estimates.md`; Stage 1 + Stage 2A — первая ценность.
- **Синхронизированы:** `next_architecture.md` (rev 21), `ADR-22`, `ADR-19`, `ADR-17`, `documents/adr/readme.md`, `status_matrix.md`, `target_summary.md`, `transition.md`, `estimates.md`, `implementation_plan.md`.
- **Review revision (2026-11-14):** key lifecycle clarified (plaintext/raw keys never leave origin; encrypted device-recovery envelope allowed per §9.2.2); native token binding gate clarified (W9c1 non-production until closed); FFI event delivery fixed as callback wake-only + `ffi_poll_events`; lazy crypto worker — ADR/exception only; §5 Stage 2A/2B seam split; §8.1 feature composition rename; §8.2 W2c1a/W2c1b gate split; doc-drift fixes (duplicate rev 21 labels, budgets §12, Desktop ADR-22, target-summary paths/numbers, architecture duplicate row).

## Review closure rev 21.1 — 2026-11-14 (docs-only)

Независимое ревью по пяти осям (security/simplicity/performance/reliability/extensibility) закрыло остаточные противоречия без смены product scope:

- **ADR-10 — no waiver.** Top status и §13: ADR-10 accepted before `W7b2a2`/`W7a3`; waiver не допускается; замена — только superseding ADR с эквивалентной изоляцией. Синхронизировано со `status-matrix`/`committed-routes`/ADR-10 rev 20.4.
- **DEK rotation (web).** §8.3 + `client_state_envelope.md` §5.2: `wrapped_dek` — ciphertext; transient extractable unwrap только на время KEK rewrap в Worker, затем zeroize; активный DEK остаётся non-extractable; окно фиксируется в threat model. Убирает противоречие с WebCrypto `wrapKey`.
- **Service auth.** §9.2/§12/§13: internal routes shell → `flora-api` требуют mTLS или short-lived service token; ingress allow-list — второй слой; probe non-shell → 403/404.
- **Failure modes.** §12/§13: KMS/Redis/IndexedDB failure-mode matrix обязательна до `W7a`/`W7b2a2`; выбирается режим подписи (KMS-per-request vs shell-held key) и p95.
- **State durability.** §8.3/§12: cross-kind ordering `fscp.*` → `chat.cache` + crash-between-kinds test; production envelope-write gate на verified restore drill + read-only export/downgrade decision.
- **Wasm budget.** §0.4/§7.1/§13/`budgets.md`: «lazy module split inside one artifact» не применяется; route-list cut или route-group split via ADR.
- **Performance.** §7.1/§9.2/§12/§13: G2 navigation/cache policy + budget; SSE reconnect overhead p95; mid-stream renewal или SSE-scoped token.
- **Topology/paths.** §9.1/§9.2/INV-18/§0.5/§7.5/§11: shared `apps/_shared/server` + `ShellPolicy` + thin `apps/social_web/server`/`apps/gov_web/server` binaries; one auth edge per app origin; current/target paths annotated; W9a использует `apps/mobile/host`.
- **Normative discipline.** Нормативная карта: §0.3–§0.7 — summary tables; decision registry `tools/architecture.toml` + `status-matrix`; `doc-lint` проверяет normative duplication.
- **Extensibility.** §7.2/§7.4/§12/§13: i18n SoT — W0a decision; push token/payload/deep-link contract — W9b/M2; `fscp-client-wasm` — not created (no named consumer); `fscp-mobile-ffi` — preview-only with named consumer (notification preview) and retirement W9e; background ABI schema explicit (`bridge-background`).

Обновлены: `next_architecture.md`, `documents/security/client_state_envelope.md` §5.2, `documents/perf/budgets.md`.

## Review closure rev 20.6 — 2026-11-12 (docs-only)

Независимое ревью закрыло остаточные исполнимые дыры без смены product scope:

- **ADR-10 — hard gate для chat.** ADR-10 accepted (не waive) до `W7b2a2`/`W7a3`; W0a item 31.
- **`W2c1a` — code SoT + shadow import.** Shadow — `<origin>.shadow.v1` + отдельный `StateStore`; production envelope write/legacy wipe — только `W2c2` после keyring/meta MAC + `FscpEpochCheck`.
- **`profile_id` — per origin.** `social.web.v1` для Stage 2A/2B same-origin; `social.shell.v1` — только отдельный shell origin; same-origin cutover без migration.
- **Key meta.** `ClientStateKeyMeta` MAC включает `account_id`/`profile_id`; cross-account meta swap — fail closed.
- **StateKind registry.** `tools/architecture.toml` `state_kinds` + CI uniqueness/owner; state crate — format/namespace only.
- **Native media sign.** `flora-api` native public `POST /media/sign` (Bearer/rate-limit/access); media origin cookie-free; media-byte route internal.
- **Residual topology.** После `W7c` Rust shell — единственная browser auth edge; Next.js — upstream renderer за shell; Tier 2 non-chat/Tier 3 вне 0-TS DoD; `W7b2a1` — Tier 1 only; `@flora/client-core` removal only without supported residual consumer.
- **Upstream trust.** Next.js trusted for content markup, untrusted for executable content; Next.js security maintenance owner/SLA.
- **Access token logout residual.** Refresh family + bridge lock + `Clear-Site-Data`; access token до `exp` (≤15 min) — accepted residual.
- **FFI/bridge.** `flora-client-ffi` uses `flora-client-bridge-contracts` only for shared `ClientError`/ID.
- **Budgets hop.** Callback selected; shell-prefetch not selected; no re-selection.
- **W0b gate.** Blocked until baseline rows 1–29, named architect/security signatures, `legacy_state_migration.md` sign-off, ADR-10 acceptance; ADR-04 before `W6b`.

Обновлены: `next_architecture.md` (§0/§0.7/§1.1/§5/§7.5/§8.1/§8.2/§8.3/§9/§9.2/§12–§14), `transition.md`, `status_matrix.md`, `w0a_decision_record.md`, `budgets.md`, `baseline_capture.md`, `client_state_envelope.md`, `legacy_state_migration.md`, `signed_urls.md`, `committed_routes.md`, `stage2b_rust_ui.md`, `estimates.md`, `target_summary.md`, `pre_execution_decisions.md`.

## Spec closure 2026-11-12 (executable spec)

Независимое ревью по шести осям закрыло остаточные противоречия и превратило их в явные гейты:

- **W2d — domain-only.** Убрано противоречие «production chat до messaging origin»: W2d поставляет domain mirrors (`flora-client-chat`, economy/personhood/frc-i); production `/messages` + messaging origin — `W7b2a2`; E2E-ключи не живут на shell origin; isolation hard gate не ослаблен. Product scope не меняется.
- **`W2c1a` production write gate.** Production envelope write/legacy wipe — только после `W2c2` keyring/meta MAC + `FscpEpochCheck`; до этого — shadow/parity. Убирает окно «запись без keyring/MAC/epoch anchor».
- **`client_state_envelope.md`** — target-normative вместо `proposed`; удалён вариант «перенести импорт в `W2c1b`».
- **W0a record:** product owner signed; architect/security named confirmation pending; добавлен item 30 — ADR-09/10/11/12/13/14/15 accept/waive до зависимой волны; W0b блокирован до named sign-off. Baseline item 11 остаётся open.
- **Crate/feature/ABI budget:** 12 Flora.Client crates, 3 wasm-профиля, bridge/FFI ABI + entry contract; новый крейт/ABI — только с consumer + retirement plan.
- **UI sub-budget:** ≤0.7 MB compressed внутри route group 2.0 MB; full `chat+UI` spike — W0a item 28; fallback — lazy module/route-group split/ADR.
- **Canary:** exit — zero P1/P2, decrypt failure ≤0.01% (absolute cap 0.05%), key-backup restore ≤0.01%; abort — >0.10% за 5 min.
- **Route list:** W7c 0-TS DoD = Tier 1 + committed chat; Tier 2 non-chat/Tier 3 — вне DoD до отдельного commitment.
- **Security/readability:** CSRF cookie `SameSite=Strict`; clock skew ±60 s для signed contexts; `profile_id` определён; `fscp-mobile-ffi` retirement at W9e; `target_summary.md` wave order согласован с `transition.md`.
- **Не закрыто текстом:** baseline item 11, именные подписи architect/security, принятие ADR-09–15 — human/measurement gates; W0b остаётся blocked.

## Execution errata rev 20.5 — 2026-11-12 (variant B)

Независимое ревью rev 20.4 нашло цикл планирования: `W2c1b` (30-day canary + удаление legacy TS crypto/FSM) требует messaging origin и chat production consumer, то есть `W7b2a2` (Stage 2B), а `W7c` требует `W2c1b`; при этом текст держал `W2c1b` в Stage 2A и одновременно выводил Stage 2B из `W2c1`. Выбран вариант B — меняются только границы волн; product scope остаётся прежним.

- **`W2c1a` — Stage 2A.** SoT cutover на Rust, TS fallback-флаг, минимальный `StateStore`, legacy import (`fscp.profile`/`fscp.session`/`fscp.keyBackup`). Без удаления TS.
- **`W2c1b` — Stage 2B, сразу после `W7b2a2`.** 30-day canary, затем удаление legacy TS crypto/FSM; требует messaging origin и chat production consumer. `W2c1b` — обязательное условие `W7c`.
- **`W7c` depends on `W2c1b`.** Gate «hand-written production TS = 0» не открывается до закрытия `W2c1b`.
- **Product scope не меняется:** Stage 1, Stage 2A full, Stage 2B (ADR-18), Mobile (ADR-19), W2d/chat — committed; ни один маршрут не выведен из committed route list; новых волн нет.
- **Оценки:** конверт `W2c1` 3–4 не меняется; разбивка `W2c1a`/`W2c1b` и пересчёт Stage 2A/2B — residual, rebaseline в W0a (record item 29). Числа не выдумываются.

Обновлены: `next_architecture.md` (§0/§0.1/§0.5/§0.6/§8.2/§8.3/§10.1), `target_summary.md`, `transition.md` (§11 graph/таблица/canary gate), `status_matrix.md`, `w0a_decision_record.md` (item 29), `estimates.md`, ADR-16/20 errata-секции, ADR-00/08/09/13 ссылки.

## Product decision rev 20.4 — 2026-11-12

Продуктовые решения закрывают W0a-развилки; scope фиксирован, residual отсутствует:

- **W2d/chat — committed.** FSCP cutover имеет production consumer; Web `/messages` — Rust UI W7b2a; Mobile chat — Rust UI W9c2; `products/fscp/ts` removed at W2c1b; `@flora/client-core`/`packages/flora_design` removed at W9e. Обновлены §0.1/§0.3/§0.5/§0.6/§1/§5/§7.2/§7.3/§7.5/§8.1/§8.2/§8.3/§9.2/§11/§12/§13/§14.
- **Stage 2A — full, committed.** `W1a+W1b+W2c1` + `W2a2+W2b2+W2c2`; retention review и сворачивание в per-route Stage 2B не применяются; W0a ратифицирует ADR-16 rev 20 + errata как запись решения. Обновлены §0.1/§0.3/§8.1/§8.2, `status_matrix.md`, `transition.md`, `estimates.md`, `target_summary.md`, `pre_execution_decisions.md`.
- **Media signing — per media-owning module.** `flora-content` — general media; `flora-messaging` — chat attachments; каждый владеет KMS key/`kid` ring/access check; shared `media-signing-contracts`; media origin — combined public ring by `kid`. Обновлены §0.4/§0.6/§5/§9.2/§10.1, `documents/media/signed_urls.md`, `status_matrix.md`.
- **Hop topology — callback Next.js → shell selected.** Shell-prefetch не выбран; прямой `Next.js → flora-api` запрещён; TTFB/LCP включают hop. Обновлены §0.5/§0.6/§9.2, `status_matrix.md`, `transition.md`.
- **Framework — Leptos product preference.** Dioxus — только hard fail 2+ gates + explicit user decision; автоматический переход запрещён. Обновлены §0.1/§0.6/§7.2, `pre_execution_decisions.md` §2.
- **Mobile host — Tauri 2 Mobile primary, custom host fallback.** Один host-neutral bridge contract (`artifacts/contracts/bridge` + `flora-client-host` + shared host-side dispatch); Tauri/custom — transport adapters; W0a spike — secure origin, wasm delivery, IPC budget, push/camera/audio/background, packaging; loser removed; dual host in production forbidden. Обновлены §0.3/§0.6/§7.3/§8.1/§10.1, `pre_execution_decisions.md` §2.
- **Legacy migration — `documents/security/legacy_state_migration.md`.** `fscp.profile`/`fscp.session`/`fscp.keyBackup` mapping/fixtures; hard gate `W2c1a`; `fscp.profile` добавлен в `client_state_envelope.md` §2/§7. Обновлены §0.3/§0.4/§5/§8.1/§8.3, `pre_execution_decisions.md` §4.
- **Baseline и Tier 1 — `documents/perf/baseline_capture.md`.** Web Tier 1 approved product owner 2026-11-12; architect/security sign-off — W0a item; Gov Tier 1 — W8 start gate. Обновлены §0.4/§0.6/§12, `w0a_decision_record.md`.

Удалены: «chat residual», «W2d deferred», «Stage 2A retention review», «W0a may collapse Stage 2A», «W9e non-chat only». Открытые W0a-развилки: architect/security sign-off Web Tier 1, framework/host spike exit, budget baseline numbers.

## Post-review closure — 2026-11-12 (rev 20.3 errata 2)

**Историческая запись.** Формулировки «chat residual», «W2d deferred», «Stage 2A proposed» ниже отменены product decision rev 20.4 (выше); запись сохранена для трассируемости.

Независимое ревью по шести осям (простота, чистота/LOC, оптимизация, расширяемость/долговечность, читаемость, безопасность) закрыло швы; product scope позже изменён product decision 2026-11-12 (rev 20.4).

- **Chat residual:** W9e remove list сделан условным по W2d; `products/fscp/ts`, chat-часть `@flora/client-core`, `packages/flora_design` остаются до W2d closure. Обновлены §0.5/§7.5/§14, `transition.md` W9e, `committed_routes.md`.
- **Chat residual ADR:** W0a обязан подписать residual ADR: Web `/messages` на messaging origin или signed risk acceptance; Mobile container/key ownership; E2E keys не на shell origin. Обновлены §0.5/§8.3, `status_matrix.md`, `w0a_decision_record.md`, `committed_routes.md`.
- **FSCP cutover/rollback:** зафиксировано, что flag-rollback после legacy import небезопасен; W0a выбирает import в `W2c1b` или rollback = re-unlock + key-backup restore; post-`W2c1b` emergency — Rust-only hotfix + feature-disable. Обновлены §8.3, `client_state_envelope.md`, `transition.md` canary.
- **Media sign:** sign-запрос несёт requester identity; media-owning module проверяет requester→media_id; media-byte route — internal/media-origin-only; foreign `media_id` → 403. Обновлены §9.2, `signed_urls.md` §1/§4/§7, `status_matrix.md`, `w0a_decision_record.md`.
- **Auth/upstream:** logout revokes refresh family server-side; shell strips/rejects scripts из upstream HTML или использует hashed CSP; proxy path allowlist для internal routes. Обновлены §8.3/§9.2/§9.2.1, `stage2b_rust_ui.md`, `transition.md` W7a.
- **Legacy migration:** добавлен обязательный `documents/security/legacy_state_migration.md` (exact mapping/fixtures) до `W2c1a`; W0a record rows 20/23. Обновлены §8.3, `client_state_envelope.md`, `pre_execution_decisions.md`, `w0a_decision_record.md`.
- **CSP/LOC:** CSSOM caveat (`style-src-attr 'none'` не блокирует `style.setProperty`), CSP matrix media-origin footnote, crate/feature/ABI budget W0a, post-review checks §12. Обновлены `next_architecture.md`, `status_matrix.md`, `pre_execution_decisions.md`.

Product scope на момент rev 20.3 не менялся; текущий scope — product decision rev 20.4 (выше). Проверка: `pwsh -File tools/validate_architecture_rust.ps1`.

## Review closure — 2026-11-12 (rev 20.3)

Независимое ревью закрыло остаточные дыры без смены product scope:

- **W2d/end-state:** W2d остаётся deferred; goal (a) — non-chat; Web `/messages` — TS/Next.js behind Rust auth edge; Mobile chat — TS/Expo behind Rust auth edge; owner — Mobile lead + messaging owner; review — W7c/W9e closure; W9e zero-TS — только non-chat; полное удаление Expo/RN и chat-consumer — W2d closure. Обновлены §0.1/§0.5/§7.3/§7.5/§8.2.
- **Auth edge:** cookie-fallback `optional_bearer_jwt` снимается в W7a (не W2b1); W7a rollback/stop-go — previous Next.js front-door с теми же `__Host-` именами + cookie/CSRF fixture. Обновлены §0/§7.2/§9.2.
- **Mobile IPC:** один host-neutral bridge contract; Tauri — primary transport, custom host — adapter to the same contract; второй UI↔core contract запрещён. Обновлены §5/§7.3/§8.1/§10.1, ADR-20 §3.
- **`flora-api` boundary:** listener/route partition — internal routes (media sign, bridge control-plane, epoch-check) только на shell-facing listener; native public listener — public API + auth, no internal routes; deployment probe. Обновлены §0.4/§0.5/§9/§9.2.
- **CSRF:** `RenderContext { csrf_token, route_scope, request_id }` (`X-Flora-Render-Context`, TTL ≤ 60 s); `UpstreamContext.csrf_token` удалён; CSRF rotates on login/session establishment, stable across access refresh. Обновлены §0.5/§1.1/§5/§9.2.
- **Upstream keyring:** Next.js public-key source `/_internal/keys/upstream` (loopback/mTLS) или KMS; cache ≤ 60 s; unknown `kid` → refetch; revoked → reject. Обновлены §0.5/§7.2/§9.2.
- **Hydration:** `data-flora-view-generation`; mismatch/missing → abort hydration, full client render, telemetry. Обновлены §1.1/§7.2/§12.
- **W6b:** web-track wave, не Desktop W6; §7.1 non-blocking list — только Desktop W6. Обновлены §7.1/§7.4.
- **FSCP edge:** `fscp-client → fscp-crypto`; FSM I/O-free, crypto pure с RNG input; `fscp`-профиль получает crypto транзитивно. Обновлены §5/§8.1/§10.1, validator.
- **W2a1s:** Social-owned prerequisite (auth DTO, `FscpEpochCheck`, epoch store/route); client waves consume. Обновлены §0.5/§5/§8.2/§8.3, transition.
- **W0a:** signed `documents/plan/w0a_decision_record.md`; Web Tier 1 signed; Gov Tier 1 — W8 start gate; W0b entry checklist. Обновлены §0.3/§11, pre-execution-decisions.
- **Gates:** TS/JS/Kotlin/Swift allowlist + import-level + LOC ratchet; canary exit/abort thresholds — `transition.md` §13; W7a rollback; hydration mismatch; listener probe. Обновлены §7.5/§12, transition.

Product scope, числа и статусы ADR не меняются. Проверка: `pwsh -File tools/validate_architecture_rust.ps1`.

## Review closure — 2026-11-12 (rev 20.2 errata)

Независимое ревью закрыло контрактные и security-швы без смены product scope:

- **Hop topology:** прямой `Next.js → flora-api` удалён; две proxy-only топологии — callback Next.js → shell / shell-prefetch; `flora-api` не получает вторую auth-схему. Обновлены §0.5/§7.2/§9.2/§11–12, ADR-16 rev 20.2, ADR-20, `stage2b_rust_ui.md`, `transition.md`.
- **FSCP cutover:** `W2c1a` включает минимальный `StateStore` + legacy import; canary требует messaging origin + production consumer; без них `W2c1b` открыт; fallback-флаг — signed release/config, downgrade fail closed. Обновлены §0.3/§8.2, ADR-16/20, `transition.md`.
- **FSCP epoch:** server DTO — `flora-messaging-contracts` (owner); generated copy — `flora-client-api-contracts`; `/api/fscp/epoch-check` — bff/shell route table. Обновлены §0.5/§5/§8.3, ADR-16/20, `client_state_envelope.md`.
- **Bridge schema:** Rust-типы — generated-крейт `flora-client-bridge-contracts`; host/ffi — consumers; hand-written DTO запрещены. Обновлены §0.5/§5/§8.1/§10.1, ADR-16/20, `architecture.md` §2.3, validator.
- **Security gates:** SSR output encoding/XSS — G1/G2; Mobile WebView sanitizer/`innerHTML` ban — M1/M2; media origin `Referrer-Policy: no-referrer`; Web Locks fallback — fail closed; accepted→target deltas для ADR-06/07 вынесены в `status_matrix.md`.
- **Readiness:** Stage 1 consumer route — `/feed`; Stage 2B asset/image/font/sitemap pipeline — W7a/W7c/W8; Stage 2A retention review — W0a; validator Flora.Client обновлён (`flora-client-native` kernels, `flora-client-bridge-contracts`).

Product scope, числа и статусы ADR не меняются. Проверка: `pwsh -File tools/validate_architecture_rust.ps1`.

## Spec hygiene — 2026-11-12 (без смены rev и scope)

Пятая независимая проверка спеки на согласованность документа с кодом закрыла расхождения, которые не являются решениями W0a:

- **Валидатор:** `flora-client → flora-client-state` добавлено в `$floraClientAdjacency`; добавлен ключ `flora-client-host = @("flora-client-api-contracts")`, чтобы Mobile UI bridge не мог получить fscp/state по широкому правилу `functional-client` (`tools/validate_architecture_rust.ps1`).
- **`FscpEpochCheck`:** маршрут доопределён — клиент → shell `/api/fscp/epoch-check` (auth/CSRF/rate-limit) → `flora-api` internal route; устранено противоречие «writer = client» против «internal, не публичный HTTP».
- **Писатели DTO:** `ClientStateEnvelope` описан per-`kind` (один писатель на kind), что согласует §5 с INV-09.
- **W0a-регистр:** в acceptance-условия ADR-20 добавлены budget baseline capture, gRPC/dual-run sunset, feature-matrix CI + auth suite; hop-топология расширена до трёх вариантов (callback / shell-prefetch / прямой `Next.js → flora-api`) в спеке, `pre_execution_decisions.md`, `budgets.md` и W0a DoD.
- **Auth precision:** `flora-api` обозначен как Bearer-only **для browser-facing пути**; снятие cookie-fallback остаётся в W7a (ADR-06/13), до этого поверхность закрывает browser-path isolation — убрана ложная импликация «Bearer-only уже фактически».
- **Desktop capacity:** записано, что W3/W5a/W5b1/W6 не планируются до `W7c`/`W9e`.
- **Security-константы:** TTL/лимиты `UpstreamContext`/bridge получили SoT-путь (`artifacts/contracts/shell|bff`, до W0b — §9.2).

Product scope, числа и статусы ADR не меняются. Проверка: `pwsh -File tools/validate_architecture_rust.ps1` — 53 крейта, passed (Windows PowerShell 5.1 читает файл как ANSI и падает на кириллице — это ограничение окружения, не регрессия).

## Review closure rev 20.1 — 2026-11-11

Независимое ревью rev 20 закрыло остаточные швы без смены product scope. **End-state closure:** W7c удаляет Next.js только для committed non-chat routes; chat residual без W2d; Gov — отдельное committed W8; `@flora/client-core` removal tracks last TS consumer. **Auth edge:** Rust shell — front-door с W7a; Next.js — upstream renderer с signed `UpstreamContext` (`aud=web-upstream`, TTL ≤ 30 s) и `/_internal/upstream/*`; no cookies/CSP/CSRF from Next.js. **DEK keyring:** DEK per `kind`, `ClientStateKeyMeta` per kind, `writes`/limit/state per kind, KEK shared; mixed-kind rotation тест. **Entry contract:** production `wasm-entry` экспортирует только `start`/`hydrate`/`on_sw_message`/`on_browser_event` + `entry_abi_version`; Mobile `flora-client-host` — отдельный entry contract. **Ownership:** `bff-contract` — behavior/policy; `shell-contract` — wire + SSE envelope + `UpstreamContext`. **No-JS auth:** proactive refresh перед любым запросом incl. POST; no replay после upstream 401; CSRF stable per session. **CSP/TT:** spike/G1/G2 gates `style-src-attr 'none'` + TT. **FCS split:** W1a — FCS-1 only; ML-KEM/ML-DSA — feature `fcs2`. **UI budget:** route-group 2.0 MB cap + UI sub-budget W0a + full-route-group spike. **Logout/isolation/epoch:** `bridge:lock/logout`; `flora-api` separate endpoint mandatory; FSCP restore epoch check. Обновлены `next_architecture.md` §0.5/§1/§5/§7.2/§8/§9.2/§10.1/§12–13, ADR-16/18/19/20, `documents/adr/readme.md`, `stage2b_rust_ui.md`, `committed_routes.md`, `pre_execution_decisions.md`, `status_matrix.md`, `transition.md`, `budgets.md`, `signed_urls.md`, `client_state_envelope.md`, `target_summary.md`, `reading_order.md`.

## Spec revision rev 20.2 — 2026-11-12

Независимое ревью rev 20.1 закрыло остаточные нормативные дыры без смены product scope. **Граница цели:** chat входит в цель только при committed W2d; иначе W0a фиксирует permanent dual-stack residual (owner/review date); молчаливое исключение запрещено. **Media signing:** signing key и policy перенесены в media-owning module (`flora-content`/`flora-messaging`) + KMS; `flora-api` — internal route only; публичные routes/DTO не меняются. **CSRF:** стабильный `__Host-flora_csrf` отделён от 30-секундного `UpstreamContext`; anonymous Gov/public flow описан. **Native edge:** ingress allow-list — только shell; native — публичный Bearer endpoint + rate-limit; mTLS/app attestation обязательны, если нужен allow-list. **UpstreamContext:** KMS-backed key ring, `kid`, multi-instance, rotation/revoke. **Client state:** `ClientStateKeyMeta.mac_key_id`, KEK rotation re-MAC всех kind. **FSCP epoch:** DTO — `flora-client-api-contracts`, server validation — `fscp-core`, epoch store — `flora-messaging`, route — shell internal → `flora-api`, auth/rate-limit. **Bridge schema:** SoT — `artifacts/contracts/bridge`; generated Rust/TS/Kotlin/Swift. **Gov Tier 1:** W8 start gate. **Hop budget:** shell→Next.js→shell→api. **FCS-2:** вне target stack. Обновлены `next_architecture.md` §0.1/§0.3/§0.4/§0.5/§1.1/§1.2/§2/§5/§8.3/§9/§9.2/§11–13/§15, `client_state_envelope.md`, `signed_urls.md`, `transition.md`, `status_matrix.md`. Чисел и новых оценок нет.

## Ревизия 21 (FCS-2) — 2026-11-11

[`ADR-21`](../adr/adr_21_crypto_suite_pq_migration.md) (`accepted`) фиксирует crypto suite **FCS-2** без изменения v1 wire: `FCS-1` остаётся замороженным, `FCS-2` входит major bump v2. Решения: `X25519 + ML-KEM-768` (PQXDH-направление), `Ed25519 + ML-DSA-65` (hybrid signatures), `XChaCha20-Poly1305` на wire/RKE, `Argon2id` для password/recovery, **24 слова / 256 бит** для новых recovery backup, `XChaCha20-Poly1305` STREAM для media, `SHA-512`/`BLAKE3-512` для safety number, `BLAKE3` внутри, sender keys/MLS для групп (per-recipient ML-KEM не масштабируется). `AES-256-GCM` — только web at-rest; Кузнечик и экзотические блочные шифры без стандартного AEAD на wire не вводятся. `FCS-2C` (`X25519+FrodoKEM-976`/`HQC-128`, `Ed25519+SLH-DSA-128s`) — опциональный консервативный suite после аудита. Добавлен `INV-29`. Обновлены `next_architecture.md` §0/§1/§1.1/§2/§8.4, `fscp.md`, `e2e_security.md`, `client_state_envelope.md`, `groups_and_organizer.md`, `status_matrix.md`, `target_summary.md`, `architecture.md`, ADR README.

## Spec closure — 2026-11-11

Независимое ревью target rev 20 по шести осям (простота, чистота, оптимизация, расширяемость, читаемость, безопасность) закрыло развилки, блокировавшие планирование: **status model** (`committed-now` vs `proposed-scope`), **route group** (deployment entry; Tier 1 — один на приложение; код между wasm-артефактами не разделяется), **auth edge** (`flora-api` browser-path isolated + Bearer-only), **no-JS forms** (`POST`/`303`/hidden CSRF), **CSP styles** (`style-src-attr 'none'`, no inline `style` attributes), **state rollback anchor** (native counter / web residual / server epoch check), **FFI chat feature** (W9a without chat, W9c2 with W2d), **FCS-2 program boundary** (separate program; MLS/key transparency — v2.1), **media signing** (Ed25519 primary, HMAC fallback; TTL 5 min/1 h), **SSE broker** (Redis for >1 shell), **crate activation** (core → state; no unused crates), **Tier 1 route list** (one route group). Обновлены `next_architecture.md` §0/§1/§8/§9/§10/§12–13, `architecture.md` §2.3, `status_matrix.md`, `target_summary.md`, `stage2b_rust_ui.md`, `transition.md`, `committed_routes.md`, `budgets.md`, `client_state_envelope.md`, `signed_urls.md`, ADR-16. Чисел и новых оценок нет.

## Pre-execution closure — 2026-11-11

[`ADR-20`](../adr/adr_20_pre_execution_closure.md) (`proposed`, W0a) закрывает разрывы перед исполнением без смены committed scope: **execution premise** (AI-исполнение, speed not priority; 133–211 FTE-недель как единицы сложности/проверки; W0a фиксирует agent waves/review/verification и Tier 1 route list), **artifact per route group** (не per app), **Mobile IPC** (Tauri command/event — единственный UI↔core путь; rev 20.3: host-neutral bridge contract, Tauri — primary transport, custom host — adapter; `flora-client-host` — фасад; `flora-client-ffi` — background/native; `bridge_abi_version`/`ui_build_id`), **a11y/IME/SEO gates** G1/G2/M1/M2, **legacy state migration** (TS ratchet/session/key-backup → `ClientStateEnvelope`; иначе re-unlock + key-backup restore; молчаливый reset запрещён), **WebView threat model**, **no-JS SSR + SSR data-loading mode**, **capped remediation** (≤2 цикла на гейт), **complexity budget**, **doc integrity** (generated tables, drift CI). 8 решений W0a — [`pre_execution_decisions.md`](pre_execution_decisions.md); route list — [`committed_routes.md`](committed_routes.md). Обновлены `next_architecture.md` §0.3/§5/§7.2–7.3/§8.1–8.3/§9.2/§10.1/§12–13, `stage2b_rust_ui.md` §1.1, `transition.md` §11/§13, `budgets.md`, `estimates.md`, `status_matrix.md`, `target_summary.md`, ADR-16/19, ADR README, `architecture.md`.

## Ревизия 20 — 2026-11-11

Требование «целиком Rust» распространено на Mobile: **ADR-19 accepted**, Mobile UI — Rust. Rust UI (Leptos primary, Dioxus fallback) компилируется в wasm и рендерится в system WebView; Kotlin/Swift — только тонкий host-glue без UI-экранов. Native Rust core `flora-client-ffi` остаётся единственным владельцем auth/session/fscp/state/secure storage; `flora-client-host` — versioned bridge UI → core без токенов/ключей. W9a–W9e committed; M1/M2 — quality gates; `W9c2` требует committed W2d. ADR-02 в части UI substrate — `superseded by ADR-19`; FFI event/command model сохранён; ADR-18 Mobile boundary — amended. Обновлены `next_architecture.md`, `architecture.md`, ADR-02/16/18/19, `target_summary.md`, `status_matrix.md`, `transition.md`, `estimates.md`, `budgets.md`, `stage2b_rust_ui.md`, `reading_order.md`. Full web + Mobile — 133–211 инж.-нед. без W2d — [`estimates.md`](estimates.md).

## Ревизия 19 — 2026-11-11

Принято продуктовое решение: **Web/Gov UI — Rust; Stage 2B committed** ([ADR-18](../adr/adr_18_rust_web_ui_committed.md), accepted). TS/React UI становится transitional и удаляется per-route до `W7c`/`W8`; JavaScript остаётся только тонким клеем (wasm loader, Service Worker, браузерные адаптеры, generated bindings, tests, tooling). **Framework:** Leptos primary, Dioxus fallback; возврат к TS/React UI запрещён без superseding ADR. **G1/G2 — quality gates**, провал ведёт к remediation, не к возврату TS UI. **`W6b` (`flora-tokens` + `flora-ui`) — critical path** до `W7b1-ssr`. Mobile остаётся native + Rust core; Rust UI на Mobile — отдельный ADR-19. Обновлены `next_architecture.md`, `architecture.md`, ADR-01/11/16, ADR-18, `target_summary.md`, `status_matrix.md`, `transition.md`, `estimates.md`, `stage2b_rust_ui.md`, `budgets.md`, `reading_order.md`. Оценки не изменились: full web 83–131 без W2d — [`estimates.md`](estimates.md).

## Ревизия 18 — 2026-11-11

Применено независимое ревью rev 17. Стратегия сохранена; закрыты исполнимые швы. **Stage 1:** contracts получают один production-потребитель в TS UI. **Stage 2A:** SSR — generated TS + thin fetch, `flora-client-http` перенесён в Stage 2B; `flora-client-fscp-state` — persistence `FscpState`; `flora-client-request` — единый request-builder; один client-domain wasm-артефакт на приложение (`core`/`fscp`); envelope — `Aead`/`Mac` traits, WebCrypto non-extractable на web, RustCrypto на native, `account_id` в AAD, KEK→DEK; media signed URL — bearer-capability, signing key в `flora-api`; refresh idempotency — `jti` + server `retry_nonce`; `W2c1` — две фазы (`W2c1a` cutover + TS fallback, `W2c1b` удаление TS); бюджет `fscp` ≤ 1.1 MB + startup ≤ 300 ms. **Stage 2B:** `flora-client-http` + Rust UI. **Desktop:** W6 messages требует W2d. **Валидатор:** per-crate adjacency Flora.Client. Обновлены `next_architecture.md`, ADR-16, target-summary, status-matrix, transition, estimates, budgets, client-state-envelope, signed-urls, desktop-track, architecture.md. Документы — [`next_architecture.md`](../../next_architecture.md), [`target_summary.md`](target_summary.md), [`transition.md`](transition.md).

## Ревизия 17 — 2026-11-11

Применено независимое ревью rev 16 по шести осям. **Главное решение: Rust-домен первым, Rust-UI — опцией.** Stage 1 остаётся `W2a1+W2b1` (contracts + BFF); **Stage 2A** (`W1a+W1b+W2c1` atomic FSCP + `W2a2+W2b2+W2c2`) — committed target **за текущим TS/React UI**; **Stage 2B** (Rust DOM/SSR/hydration, `wasm-entry`, `W7a`–`W8`, `W6b`) — conditional, только по named requirement + framework/a11y/i18n/design-system spike + G1/G2. `flora-client-web` — wasm-bindgen-библиотека; web-страница грузит один client-domain wasm-модуль; `wasm-entry` UI+domain — только Stage 2B. Desktop — отдельный продукт; Mobile — conditional; W2d — deferred.

**Security/robustness fixes:** `ClientStateKeyMeta` аутентифицирована MAC/AEAD; `StateKind` — namespaced, доменные крейты владеют kind; media signed URL подписывает `user_id`; refresh rotation получает network-retry grace/idempotency; `view_generation` растёт на layout-affecting изменениях; per-route/client wasm duplication — pre-G1 decision. **Документы:** новый [`stage2b_rust_ui.md`](stage2b_rust_ui.md); `next_architecture.md`, `target_summary.md`, `status_matrix.md`, `estimates.md`, `transition.md`, `reading_order.md`, ADR-16 rev 17, ADR-09 rev 17, `client_state_envelope.md`, `signed_urls.md`, `architecture.md` target note. Цель (a) — только Stage 2B; Stage 2A сохраняет TS-presentation. Оценки — [`estimates.md`](estimates.md).

## Ревизия 16 — 2026-11-11

Применены решения по ревью ревизии 15. **Stage 1 product = `W2a1+W2b1`** (contracts + BFF) при текущем TS/React UI; wasm нет, FSCP остаётся TS и заморожен. **FSCP-cutover = `W1a+W1b+W2c1` одним атомарным срезом Stage 2**; crypto-only Stage 1 удалён. **Stage 2 — один vertical slice (feed/profile)**; остальные route groups — post-G2. **Desktop — официально анонсированный продукт, разработка начата ([ADR-17](../adr/adr_17_desktop_product_start.md));** web-target Track B не содержит, детали — `desktop_track.md`. Добавлены: `bff-contract` (schema/state machine + parity); `FscpInput { now, rng }` + purity CI; `ClientStateEnvelope` `aead`/`nonce_len` (AES-GCM 12, XChaCha20 24) + `profile_id` namespace; CSP `data:`/COEP fixes; split `flora-client-api-contracts` + `flora-client-state`; split `libs/fgui`/`fgm`/`fgfx`/`a11y`; W1b параллельно G1/G2; `metrics.md` generated. Оценки — [`estimates.md`](estimates.md); в changelog числа не дублируются. Решение — [ADR-16](../adr/adr_16_target_v14_stage1_product.md) rev 16 + [ADR-17](../adr/adr_17_desktop_product_start.md).

## Ревизия 15 — 2026-11-10

Ревизия 15 применяет независимое ревью ревизии 14. **Stage 1 product сокращён до `W1a + W2c1 + W2a1 + W2b1`:** Rust-крипто/векторы, crypto SoT (SoT-only, не security boundary), contracts/codegen, BFF-lite. **`W1b` (FSM parity) и `W2a2` (транспорт) перенесены в Stage 2**; `W1b` — перед `W7b2a`, `W2a2` — pre-G1; `flora-client-http` создаётся в `W7a`; `fscp-client`/`flora-client-chat`/`W2d` — Stage 2. **`apps/<App>/wasm-entry`** — единственный `cdylib` route group; `flora-client-web` остаётся библиотекой. **`render-contracts`** — `libs/render_contracts` (host-neutral); **contract placement**: `libs/*`, `products/*/crates/*-contracts`, `artifacts/contracts`, `apps/_shared` без контрактов. **Functional peer policy** + `Flora.Client` product card: allowlist functional→functional, без циклов. **Media:** отдельный media origin + short-lived signed URL, media-cookie не выпускается; inline allow-list MIME. **`ClientStateEnvelope`:** `key_id` + `ClientStateKeyMeta`, key rotation state machine — [`documents/security/client_state_envelope.md`](../security/client_state_envelope.md). **Cross-route transfer** — отдельный бюджет; **proactive refresh** — shell обновляет access до TTL. Оценки: Stage 1 **11–16**, pre-G1 **25–39**, path to G2 **36–57**, post-G2 Track A **47–74**, full web **83–131** без W2d, Stage 2 **129–205**. Решение — [`ADR-16`](../adr/adr_16_target_v14_stage1_product.md) (`proposed`, W0a, rev 15).

## Ревизия 14 — 2026-11-10

Ревизия 14 применяет независимое ревью ревизии 13. **Target-продукт — Stage 1:** Rust-домен (FSCP crypto/FSM, contracts, транспорт, BFF-lite) + текущий TS/React UI; Stage 2 — gated R&D (G1/G2), не автоматическое продолжение. **Track B вынесен** в [`documents/plan/desktop_track.md`](../plan/desktop_track.md): target держит инварианты и одну conditional-ссылку; FGT/fgui/ui-driver/adapters/canvas-ui/a11y-детали убраны из target. **Цель (a)** — только committed route list; chat входит только при committed W2d, иначе W7c DoD явно исключает chat. **UI + client wasm** — один route-group артефакт; `flora-client-web` — библиотека; UI-wasm входит в бюджет. **`NodeId`** — `libs/view_id`; **`ViewRenderer`** — `apps/_shared/render-contracts`; **`flora-ui` scaffold** — W0b, W6b дополняет design-SoT. **Envelope:** nonce 96-bit CSPRNG + rotation, AAD `version|kind|revision|profile_id`, монотонный revision. **CSP:** `style-src` nonce/hash, `'unsafe-inline'` запрещён. **Frame transaction:** retry bound — две повторные сборки, затем skip + telemetry. **Числа оценок** убраны из §11; Stage 1 product **20–31** (с W7a **26–41**), W2d **10–16** — только при chat; источник — [`estimates.md`](estimates.md). Решение — [`ADR-16`](../adr/adr_16_target_v14_stage1_product.md) (`proposed`, W0a). One-page target — [`target_summary.md`](target_summary.md); Track B — [`desktop_track.md`](desktop_track.md); execution plan — [`transition.md`](transition.md).

## Ревизия 13 — 2026-11-10

Ревизия 13 применяет независимое ревью ревизии 12 и закрывает шесть незакрытых швов. **`flora-web` удалён из target:** композиция страницы — `apps/web/view`/`apps/gov/view`, design system — `flora-ui`, HTTP/SSR — `apps/_shared/server`; отдельный слой не вводится. **Один browser auth edge:** Next.js до W7a, Rust shell после; вторая поверхность — shadow-only/render upstream без cookies/CSP/CSRF; production dual-run auth запрещён. **Mobile без canvas:** native UI + Rust core, без FGCE/fgui; `ADR-02` остаётся native ×2. **FSCP state:** `fscp-client` — чистая FSM с `FscpState`; persistence — `flora-client-chat` через `ClientStateEnvelope`; ребро `fscp-client → flora-client` запрещено. **Крипто-cutover:** `crypto_backend=ts` удаляется на W2c1 + canary + один релиз, независимо от W7b2a; dual maintenance сужается до FSM. **Shell contracts:** schema для auth/bridge/CSP-report/health/SSE, hydration contract adopt-DOM, messaging iframe primary/COOP fallback. **Envelope:** `{version, kind, revision, nonce, ciphertext}`, AEAD/AAD/kind allow-list. **Track B:** frame transaction вместо stale-map policy; FFI command ABI. **Документ:** `INV-01…19`; исправлены `view`/`session` → `canvas`/`text`, рёбра §3, метрика `apps/gov` (4 947 без тестов / 6 109 всего) и `@flora/fscp` (3 в `apps` / 20 по репозиторию); proposed ADR редактируются в body до accepted. Решение — [`ADR-15`](../adr/adr_15_target_v13_closure.md) (`proposed`, W0a). Оценки не меняются в пределах ±2×; пересчёт — W0a.

## Ревизия 12 — 2026-11-10

Применено ревью ревизии 11 по шести осям к дистилляции, порядку доказательств и статусам. **Web-target сведён к одному субстрату — DOM:** FGCE/Track B уходит в `apps/Desktop` как conditional, музыкальная визуализация — DOM/SVG; `fgce-wasm`/`ui-driver`/`fgce-adapter`/`canvas-ui`/`dom-mirror` из web-target удалены. **Пилот разделён:** `W7b1-ssr` (без wasm, gate G1) до клиентского runtime, `W7b1-hydrated` (G2) — после; `W7a` зависит от `W2a2`+`W2b1`, W2b2/W2c2 — после G1. **Контракты:** `flora-ui-contracts` — Track B-only, features `canvas`/`text`; `ViewLayer` и `InteractionSource` разделены; Track A не компилирует contracts; `dom-mirror` удалён из target. **Идентичность:** `NodeId` list items — доменные ключи, reorder не теряет focus; stale map — last valid ≤ 2 кадров, затем кадр без сессии + telemetry. **Безопасность:** messaging origin — независимый unlock, bridge-token только для shell-прокси, refresh rotation/reuse detection; codegen round-trip fidelity. **Документ:** `INV-01…17`, §1.2 non-goals, §0.1 current/target, статусная матрица в две колонки, риски 41–43. Решение — [`ADR-14`](../adr/adr_14_web_single_substrate.md) (`proposed`, W0a); ADR-10/12/13 получили примечания ревизии 12. Оценки: pre-G1 31–49, post-G1 11–18, post-G2 Track A 41–64.

## Ревизия 11 — 2026-11-10

Применено независимое ревью ревизии 10 по шести осям к порядку и границам программы. Pre-go committed scope сокращён до Stage 1a + 1b-shell + W7a/W7b1 pilot (**42–67** инж.-нед.); W3/W5a-min/W5b1/W6b перенесены за W7b1 go/no-go. Web-острова переведены в DOM-first: превью композера и коллажи — DOM/CSS, `fgce-wasm` — только неинтерактивная визуализация музыки; `IslandSession`/`dom-mirror`/island `canvas-ui` — conditional до named интерактивного сценария. Сессия сведена в один крейт `libs/fgui` с features `min`/`full`; `apps/_shared/island-session` удалён из target map. `flora-web` больше не дублирует router/forms/validation — они у framework (ADR-01), `flora-web` остаётся композицией. Контракты — checked-in codegen (`typify`) + schema-diff; `build.rs` не генерирует контракты. Auth: versioned deprecation window для legacy cookie. Security: bridge token `aud=messaging` + route allow-list, isolation hard gate, auth adversarial suite, `dom-mirror` closed set, storage cleanup assertion, single snapshot serializer, preview FFI export test, CSP lint. Инварианты 2/4/5 переписаны как проверяемая DAG-таблица. Dual-run Next.js ↔ Rust shell получил per-route sunset. Решение оформлено [ADR-13](../adr/adr_13_stage2_resequencing.md) (`proposed`, W0a).

## Ревизия 10 — 2026-11-10

Проработано независимое ревью по шести осям: W5a разделён на W5a-min (`IslandSession` в `canvas-ui`: hit-test/hover/pressed/focus/activation/pointer, без selection/caret/IME/scroll) и W5a-full (FGUI, conditional); `ui-driver` разделён на orchestrator + `apps/_shared/fgce-adapter` + `apps/_shared/text-adapter`; `flora-ui-contracts` получил features `view`/`session`/`text`, Track A компилирует только `view`; DOM-зеркало вынесено в `apps/_shared/dom-mirror`, исключение `flora-web → flora-ui-contracts` удалено; W7b2 разделён на W7b2a (route groups + chat) и W7b2b (острова + DOM-зеркало + messaging origin); origin bridge получил транспорт ticket в POST body, `no-store`/`no-referrer`, продление через `postMessage` и rate limit; SSE получил per-user/per-IP cap; kill-switch `crypto_backend=ts|wasm` получил срок удаления; бюджеты памяти согласованы (client 80 + islands 64 + DOM/other 16 = page 160 MB); числа оценок/бюджетов убраны из §0/§11/§12 и оставлены в `budgets.md`/`estimates.md`; LOC — только §0, метрика FSCP — §7.5; оценки: committed до go/no-go 41–64, до конца пилота 57–90. Ссылки accepted ADR на `W7b2` читаются как `W7b2a` (FSM/route groups) или `W7b2b` (islands); `W5a` — как `W5a-min` + `W5a-full`; ADR-05/08 не редактируются, errata — ADR-12 и эта ревизия. Ранний stop в ADR-08/11 читается как **partial outcome** (Rust-домен достигнут, цель (a) не закрыта), а не «успех цели (a)»; ADR-11 обновлён. Решение оформлено [ADR-12](../adr/adr_12_track_b_seam.md) (`proposed`, W0a).

## Ревизия 9 — 2026-11-10

Проработаны blocker'ы и majors независимого ревью: Stage 1b разделён на `1b-shell` (W2a2+W2b2+W2c2, committed с W7a/W7b1) и `1b-state/domain` (W2d, deferred); цель (a) уточнена как production hand-written TS в Web/Gov, добавлены zero-TS гейты W7c/W8 и goal-метрика W7b1; минимальный island view-layer назначен в W7b2 (subset `canvas-ui`); `InteractionMap` получил один источник `view_generation`, typed `Role`/`State`, incremental map, убраны двойной `disabled` и висячий `action`; CSP-матрица расширена `img-src`/`media-src`/`connect-src` для media-origin; origin bridge получил CORS allow-list; `fscp`-сборка ограничена `fscp-crypto`; fixtures переведены в regenerate-only; добавлен Stage 1a seam `TS-FSCP ↔ wasm crypto` с kill-switch; workspace/gates для `apps/_shared/{ui,ui-driver,canvas-ui}`; оценки обновлены (committed до пилота 44–69; пилот incremental 16–26, с 1b-shell 25–41; всего до конца пилота 60–95; путь 146–231; полный 156–247); статусная таблица удалена из §0, единственный источник — `status_matrix.md`.

## Ревизия 8 — 2026-11-10

Проработано независимое ревью по шести осям. Цель разделена на два уровня: (a) Rust-домен + удаление web TS — committed; (b) полное удаление TS, включая Mobile, — conditional on W9d. Статусная матрица приведена к правилу «committed только для accepted ADR»; созданы [ADR-01](../adr/adr_01_web_substrate.md), [ADR-02](../adr/adr_02_mobile_ui.md), [ADR-03](../adr/adr_03_engine_seam.md), [ADR-04](../adr/adr_04_design_sot.md), [ADR-11](../adr/adr_11_stage2_pilot.md); Stage 2 Track A переведён в pilot-then-commit (W7a + 2–3 маршрута, commit W7b2–W8 после W7b1 go/no-go). Определены `ViewLayer`/`ViewNode`, стабильные `NodeId`, `HitPolicy`; runtime-модель уточнена как «один client runtime + один island runtime»; добавлены CSP/origin-матрица, origin bridge, threat model Stage 1a, island trust boundary, supply-chain и FFI buffer validation; числа бюджетов вынесены в `documents/perf/budgets.md`, добавлены server DB/shell CPU/FFI-бюджеты; добавлены чек-листы route group/island/IdP/storage; оценки разделены на committed-до-пилота, пилот и полный Stage 2.

## Ревизия 7 — 2026-11-10

Применено независимое ревью по шести осям. Содержательные изменения перечислены в шапке `next_architecture.md`; решения, меняющие accepted ADR, — [`ADR-09`](../adr/adr_09_stage1_scope.md) и [`ADR-10`](../adr/adr_10_web_isolation.md) (`proposed`, W0a).

## Ревизия 6 — 2026-11-10

Ревизия 6 прорабатывает независимое ревью по шести осям до контрактов: `FrameStamp` получает единое `view_generation` (дерево + семантика), session state (`focused`/`pressed`/`hover`/`selection`) выносится из `InteractionMap` в `SessionSnapshot`/`SessionSource`; вводятся `ClientStateEnvelope` с версией/миграцией/rollback и producer схемы `flora-client-contracts`; shell повторяет только idempotent-запросы на 401; wasm проверяется hash-pin в загрузчике; SSE получает cursor/ring buffer/resync; web unlock описан отдельным state machine и отделён от FSCP `unlockFlow`; `canvas-ui` зависит от `*-contracts`, а не от реализаций; organizer разделён между FSCP и Flora.Client; добавлены Rust-token bridge, media-proxy contract (Range/SSRF/бюджет), артефактная матрица wasm, бюджеты dehydrated state и хопа shell→api; исправлены арифметика оценок и import-count. Новые решения, меняющие accepted ADR, помечены «предложено» и требуют ADR/errata в W0a.

## Ревизия 5 — 2026-11-10

Ревизия 5 закрывает блокеры независимого ревью: Stage 1 получает production-потребителя (`flora-client-web` — wasm-bindgen-вход, `fscp-client-wasm` — standalone), FSCP-модульная матрица расширяет gate W1/W7b2 (groups, key backup, device recovery, login handoff, organizer, franking, notification preview), `flora-api` переводится в Bearer-only, media-cookie исключается из target, добавлены SSE lifetime/topology и forwarded headers. Контракты вынесены явно: `ui-driver-contracts` владеет `ViewLayer`, `TextGeometryRef` стал visitor/trait без зависимости на `fgt`, `FrameStamp` связывает `SnapshotSource` и `InteractionMap`, hit-test определён через семантическую карту. FFI сведён к одному session/chat ABI (`flora-client-ffi`), `fscp-mobile-ffi` остаётся preview-only, envelope получил фиксированную разрядность. Добавлены файловый инвентарь `apps/web/lib/**`, codegen/schema-diff для `flora-client-contracts`, перенос DOM-зеркала в W7b2, числа для оставшихся бюджетов и глоссарий.

## Ревизия 4 — 2026-11-10

Ревизия 4 фиксирует решения независимого ревью по шести осям и ответы на открытые вопросы: двухстадийная программа (ADR-00), BFF-lite и cookie-контракт (ADR-06), gate FSCP FSM и emergency-путь (ADR-05), порядок кадра и hit-test, FFI event ABI, contract-parity DTO, a11y-зеркало, reference hardware. ADR-00/05/06 — `accepted`; ADR-01…04 остаются `proposed`. Нормативные решения — в ADR, документ оставляет карту и инварианты.

## Ревизия 3 — 2026-11-10

Ревизия 3 закрывает дыры независимого ревью по осям «простота / чистота / оптимизация»: canvas-трек урезан до minimum engine set, введено разделение Track A (DOM) / Track B (canvas), добавлен общий `ui-driver`, read-only порты вместо копий `Snapshot`, зафиксирован SEC-1 хранения ключей, добавлен event-ABI для FFI, снят one-frame lag текста, бюджеты переведены в абсолютные цели W0a, добавлены dehydrated cache и cookie-контракт, пересчитан Mobile и добавлена модель трудозатрат. Решения, ещё не закреплённые ADR, помечены **«предложено (ADR-01…06)»**; каталог ADR — [`documents/adr/`](../adr/readme.md).

## Ревизия 2 — 2026-11-10

Ревизия 2 закрывала дыры предыдущего ревью: полный охват `flora-client-core`, семантический контракт FGUI/a11y, момент смены SoT FSCP, typed-швы вместо byte-ABI внутри Rust, design-SoT (сетка vs цветовые токены), декомпозицию волн, бюджеты и security/rollout.
