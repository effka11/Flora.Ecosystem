# ADR-15 — Target v13: committed web closure and open-seam fixes

- Статус: `proposed`
- Дата: 2026-11-10
- Владелец: архитектор экосистемы совместно с владельцами Web, Mobile и безопасности
- Amends (частично): [`ADR-00`](adr_00_program_premise.md) (Stage 2 composition: `flora-web` не вводится), [`ADR-05`](adr_05_fscp_sot.md) (сужение dual maintenance: TS-крипто удаляется на W2c1), [`ADR-09`](adr_09_stage1_scope.md) (crypto cutover), [`ADR-10`](adr_10_web_isolation.md) (topology/COOP), [`ADR-14`](adr_14_web_single_substrate.md) (web-target), [`ADR-02`](adr_02_mobile_ui.md) (Mobile без canvas)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §0, §1, §3–§7, §8.1–8.3, §9.2, §10–§13

## Контекст

Независимое ревью ревизии 12 по шести осям (простота, чистота, оптимизация, расширяемость, читаемость, безопасность) подтвердило направление ADR-14 (DOM-only web, G1 до клиентского runtime, Track B Desktop-only), но выявило шесть незакрытых мест:

1. **Документ описывает больше, чем коммитит.** В ревизии 12 ~440 строк из 1 201 — Track B/Desktop, который `conditional`; committed web-путь теряется. `flora-web` не имеет потребителя и дублирует композицию app view.
2. **FSCP-состояние не имеет владельца.** `fscp-client` объявлен I/O-free, `ClientStateEnvelope` принадлежит `flora-client-contracts`, `StateStore` — `flora-client`; обратное ребро `fscp-client → flora-client` запрещено. Persistence ratchet/key backup не определена.
3. **Окно двойной крипто-реализации привязано к UI-гейту.** `crypto_backend=ts|wasm` удаляется после W7b2a, то есть TS-крипто живёт до post-G2.
4. **COOP и origin bridge противоречат друг другу.** `COOP: same-origin` на shell и `event.source === opener` в bridge несовместимы для popup/separate-window; iframe назван fallback, хотя он COOP-совместим.
5. **У web-shell нет собственного контракта.** Bridge ticket/token, CSP-report, health и SSE-envelope живут в прозе; hydration-контракт (adopt DOM vs re-render) не определён.
6. **Метрики и статусы не воспроизводятся единообразно.** `apps/gov` сравнивается с `apps/web` на разной базе; число «56 файлов с `@flora/fscp`» не подтверждается; proposed ADR накапливают «Примечания ревизии» вместо правки body.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить ревизию 12 | Минимум правок | Шесть мест остаются неопределёнными; документ продолжает расти |
| B. Закрыть швы в target-документе и вынести Track B в отдельный план | Committed web-путь читается; границы и security-контракты явные | Нужны правки ADR/документа; Track B откладывается |
| C. Заморозить target и не трогать до W0a | Нет churn | W0a принимает ADR с известными дырами |

Принимается **вариант B**.

## Решение

### 1. `flora-web` удаляется из target

- Композиция страницы живёт в `apps/web/view` / `apps/gov/view`; design system — `flora-ui`; HTTP/SSR-пайплайн — `apps/_shared/server`; бинарник — `apps/web/server` / `apps/gov/server`.
- Отдельный `flora-web` не вводится. Если позже появится второй потребитель общей композиции, вводится `apps/_shared/web` с named consumer и ADR.
- `router`/`forms`/`validation` остаются у выбранного framework (ADR-01); `flora-ui` не знает про router и forms.
- `flora-ui`/app view не импортируют `flora-ui-contracts`; Track A не компилирует contracts.

### 2. Один browser auth edge

- В production в любой момент ровно одна auth-поверхность для браузера: Next.js до W7a либо Rust shell после W7a.
- Вторая поверхность работает shadow-only (сравнение HTML/статусов/заголовков) или как render upstream без cookies/CSP/CSRF. Production dual-run auth запрещён.
- `ShellPolicy` — единственный источник cookie/CSRF/CSP/SSE-контракта для активного shell. Next.js fallback не выпускает `__Host-` cookies и не ставит security-заголовки.
- Per-route dual-run допускается только для render parity; cutover маршрута — атомарный.

### 3. Mobile без canvas

- UI Mobile — Rust UI в system WebView + native Rust core ([`ADR-19`](adr_19_rust_mobile_ui.md)); Kotlin/Swift — thin host-glue. Rust — домен, транспорт, FSCP, состояние, FFI.
- `FGCE`, `fgui`, `fgm`/`fgfx`, `a11y` canvas и `ui-driver` не входят в Mobile target. Кастомная canvas-поверхность — отдельный ADR с named продуктом и бюджетом.
- `flora-client-ffi` — единственный session/chat ABI; `fscp-mobile-ffi` — preview-only.

### 4. FSCP state: чистая FSM, persistence в Flora.Client

- `fscp-client` — чистая FSM: `FscpState` (opaque, сериализуемый, версионируемый) + `FscpInput` → `(FscpState, effects)`.
- `fscp-client` не делает I/O, не зависит от `flora-client`/`flora-client-contracts` и не владеет storage.
- Persistence — `flora-client-chat` через `ClientStateEnvelope { kind: "fscp.session", revision }`; `flora-client` core не знает FSCP.
- Ratchet/key backup state не покидает `FscpState`/envelope; plaintext-секреты в storage запрещены.
- Тест: нет ребра `fscp-client → flora-client`; state round-trip; ratchet restore; N/N−1 envelope.

### 5. Крипто-cutover на W2c1, независимо от UI

- После W2c1 + vector freeze + 30-дневного canary + одного релиза `crypto_backend=ts` удаляется. W7b2a не является условием удаления.
- После удаления TS-крипто не остаётся: TS-FSCP — только FSM над непрозрачными байтами; крипто — Rust wasm.
- CI падает, если `crypto_backend` присутствует в production-конфиге. Продление — только с подписью security owner и записью в этом ADR.
- Differential/vectors и emergency-путь ADR-05 сохраняются; dual maintenance сужается до FSM.

### 6. Shell control-plane contracts

- `apps/_shared/server/schema/*.schema.json` — SoT для auth/bridge/CSP-report/health/SSE-envelope; Rust/TS-типы генерируются, checked-in; CI job `shell-contract` перегенерирует и падает на diff.
- Bridge ticket/token, `aud=messaging`, route allow-list, TTL и ошибки — часть схемы, не проза.
- `flora-api` остаётся единственной точкой входа доменного API; shell имеет узкий control-plane API.
- Auth-rate-limit остаётся у `flora-auth`; shell rate-limit добавляет bridge token endpoint и CSP-report.

### 7. Hydration contract

- SSR эмитит `data-flora-id` из стабильного `NodeId`; client runtime adopt-ит SSR DOM и навешивает listeners без первого re-render.
- Re-render на первом кадре запрещён; hydration mismatch — fail в dev/CI, telemetry в prod.
- `ClientCacheSnapshot` остаётся optional и только для маршрутов с измеренной стоимостью повторного fetch.
- Тесты: `list → detail → back`, locale/theme, RTL, длинные строки.

### 8. Messaging topology и COOP

- Primary topology — `credentialless` iframe, где браузер поддерживает: shell `frame-src https://messaging.<domain>`, messaging `frame-ancestors https://shell.<domain>`, `event.source === parent`.
- Fallback — separate origin/window: shell ставит `COOP: same-origin-allow-popups`, сохраняет window reference; messaging проверяет `event.source === opener`; renewal идёт через сохранённую ссылку или re-auth.
- Одна топология на браузер; выбор фиксируется в CSP-матрице и browser matrix. `COOP: same-origin` на shell совместим с iframe и несовместим с popup/opener-путём.
- Ключи не пересекают origin; messaging origin делает независимый unlock.

### 9. `ClientStateEnvelope` — AEAD-контракт

- `ClientStateEnvelope { version, kind, revision, nonce, ciphertext }`.
- AEAD — AES-GCM (WebCrypto) или XChaCha20-Poly1305 (native adapter); выбор фиксируется per-platform; AAD = length-prefixed `version || kind || revision || profile_id`; ключ — per-profile non-extractable `CryptoKey`. Nonce — 96-bit CSPRNG per write, лимит encryptions/ротация, `revision` монотонен per kind — уточнено [`ADR-16`](adr_16_target_v14_stage1_product.md).
- `kind` — allow-list (`session.meta`, `fscp.session`, `fscp.keyBackup`, `chat.cache`); ratchet/key backup — только encrypted; auth-токены в envelope не хранятся (только `__Host-` cookie); plaintext-секреты в IDB/файле запрещены.
- Unknown newer version — fail closed/recovery-prompt; rollback N−1; redaction-test на отсутствие секретов.

### 10. Frame transaction и FFI command ABI

- `ui-driver` собирает `InteractionMap` и `Snapshot` в одной транзакции и публикует кадр только при совпадении поколений. Расхождение — ошибка кадра, не runtime-state: dev/CI — fail, prod — кадр не публикуется + telemetry. Fallback на «last valid map» удалён.
- `flora-client-ffi` получает command ABI: `ffi_command(kind, request_id, payload, len) -> status`, completion/reject events, bounded queue, `ffi_cancel`, идемпотентность; nullable/overflow/alignment — как у event ABI.

### 11. Документ и метрики

- `next_architecture.md` — target-карта committed web + одна conditional-ссылка на Track B; Track B/Mobile detail — отдельные планы.
- Proposed ADR редактируются в body до `accepted`; accepted ADR не редактируются, изменение — новый ADR/errata. «Примечания ревизии» не заменяют правку proposed-документа.
- Числа — только `budgets.md`/`estimates.md`; §0 — сводка. Метрики TS-остатка генерируются `tools/metrics` (W0a); у каждого числа — команда и единая база «без тестов / с тестами».
- `apps/gov` в §0 — 4 947 без тестов (6 109 всего); `@flora/fscp` — 3 файла в `apps` (20 по репозиторию), прямых production-импортов нет.

## Последствия

- Target-документ сокращается; committed web-путь (Stage 1a + 1b-shell + Track A) читается отдельно от Desktop.
- `flora-web` исчезает из target map, workspace и gates; `apps/_shared/ui` содержит `flora-ui`.
- Mobile не тянет FGCE/fgui; `ADR-02` остаётся native ×2 + Rust core.
- FSCP получает явный state-контракт; `fscp-client` не зависит от Flora.Client.
- TS-крипто удаляется на W2c1; dual maintenance сужается до FSM до W7b2a.
- Shell получает schema и hydration-контракт; bridge/CSP/health перестают быть прозой.
- Оценки не меняются в этом ADR: `flora-web`/Mobile canvas исчезают в пределах ±2×; пересчёт — W0a.
- ADR-00/02/05/09/10/14 читаются вместе с этим ADR; при расхождении для target v13 побеждает ADR-15 после `accepted`.

## Пересмотр

Триггеры: W0a accept; G1/G2; named Desktop/Mobile canvas; изменение pre-G1 оценки > 30%; отказ от one-language UI. Пересмотр — W0a и после G2.

## Примечание ревизии 14

[`ADR-16`](adr_16_target_v14_stage1_product.md) (`proposed`) дополняет это решение: target — Stage 1 product, Stage 2 — gated R&D; Track B вынесен в [`desktop_track.md`](../plan/desktop_track.md); цель (a) — только committed route list, chat — только при W2d; UI + client wasm — один route-group артефакт; `NodeId` — `libs/view_id`, `ViewRenderer` — `libs/render_contracts`; envelope nonce/rotation/revision; CSP style nonce/hash; frame retry bound.

## Примечание ревизии 15

Rev 15: `ViewRenderer` — `libs/render_contracts`; `ClientStateEnvelope` — `key_id` + key rotation ([client-state-envelope](../security/client_state_envelope.md)); media — signed URL ([signed-urls](../media/signed_urls.md)); `wasm-entry` — единственный `cdylib`; Stage 1 product = `W1a+W2c1+W2a1+W2b1`.

## Примечание ревизии 16

Rev 16: Stage 1 product = `W2a1+W2b1`; FSCP-cutover `W1a+W1b+W2c1` — один атомарный срез Stage 2; envelope `aead`/`nonce_len` (AES-GCM 12, XChaCha20 24); CSP `data:`/COEP; Desktop — announced product (ADR-17).

## Примечание ревизии 17

Rev 17: `wasm-entry` UI+domain, Rust DOM/SSR/hydration, `ViewRenderer`/`render-contracts` — только **Stage 2B conditional**. Stage 2A — Rust-домен за текущим TS/React UI; web грузит один client-domain wasm-модуль; `flora-client-web` — wasm-bindgen-библиотека. `ClientStateEnvelope` — key-meta MAC/AEAD, namespaced `StateKind`; media signed URL — `user_id` binding. Детали — [`next_architecture.md`](../../next_architecture.md), [`stage2b_rust_ui.md`](../plan/stage2b_rust_ui.md).

**Примечание ревизии 19.** Rust UI — **committed** (ADR-18); `wasm-entry` UI+domain, Rust DOM/SSR/hydration, `render-contracts` входят в committed Stage 2B; G1/G2 — quality gates; media signed URL — bearer-capability (`uid` — claim), не `user_id` binding.

**Примечание ревизии 20.** Mobile UI — **Rust** (ADR-19): Rust UI в system WebView + native Rust core; Kotlin/Swift — thin host-glue; W9a–W9e committed; M1/M2 — quality gates. ADR-02 в части UI substrate — superseded; FFI event/command model сохранён.
