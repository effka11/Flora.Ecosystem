# FCS2-4b — Groups v2 deferred + 4c-franking disable-only evidence

**Статус:** evidence substep. v2 group/sender-key implementation и franking v2
(receipt/server keys/disclosure) не реализуются. Этим substep production source, routes, flags,
contracts, migrations, `fscp_*`, `flora_client*` и `apps/**` не менялись.
**Дата:** 2026-11-29.
**Задачи плана:** [`FCS2-4b`](implementation_plan.md) (groups v2 — deferred, post-G2) и
`4c-franking` disable-only half; гейты `FCS2-G1`/`FCS2-G2`.
**Решения:** [`D16`](fcs2_decision_record.md) (franking off/optional на G2),
[`D17`](fcs2_decision_record.md) (groups v2 deferred), [`D68`](fcs2_decision_record.md)
(franking v2 post-G2), [`D19`](fcs2_decision_record.md) (`FCS2-7a` release branch merged at G2).

## 0. Итог

| Проверка | Результат |
| --- | --- |
| v2 group sender-key symbols/crates/vectors | **0**; v1 `fscpg1:` surface не изменена |
| v2 franking receipt/server-key symbols/vectors | **0**; v2 envelope несёт только optional `frankTagBase64Url: null` и `frank:-` AAD по §6 |
| v1 group send/read routes | не изменены; 12 route-путей в `http/mod.rs` |
| G2 group feature-disable switch | **отсутствует**; записан как G2 prerequisite с точной формой (ниже) |
| `emitFrankTag` | off в production-вызовах; untagged send принимается в обоих профилях |
| `fscp_v2.md` §12/§15 | нормативны только для post-G2/v2.1 |
| Production source changed | **этим substep — нет**; в общем рабочем дереве параллельно появились изменения другого workstream (`fscp_client/v2`, `Cargo.lock`, AGENTS/skills), они не входят в этот evidence set; см. §7 |

## 1. Нормативная база и границы

- [`fscp_v2.md`](../security/fscp_v2.md) §12 — Groups v2 sender keys; §15 — Franking v2;
  §17 — vectors/gates.
- §17 прямо помечает `fscp_v2_group` как **v2.1/post-G2, в G1/G2 не входит**; `fscp_v2_franking`,
  `fscp_v2_franking_receipt`, `fscp_v2_receipt_fields`, `fscp_v2_receipt_server_key_mismatch` —
  **post-G2 (D68)**.
- [`fcs2_decision_record.md`](fcs2_decision_record.md) **D17**: sender-key implementation и vectors
  deferred до v2.1/post-G2; на G2 групповая поверхность feature-disabled; v1 group wire удаляется;
  per-recipient ML-KEM запрещён; group recovery нет (D13); §12 остаётся нормативным для v2.1.
- **D68**: полная franking v2 wire/receipt/server keys deferred post-G2; на G2 `emitFrankTag`
  остаётся off, untagged send принимается; G1/G2 — только disable-only evidence; §15 нормативен
  для post-G2; receipt/server-key vectors в G1 не входят.
- [`ADR-26`](../adr/adr_26_fcs2_only_cutover.md) §2/§5: cutover — `FCS2-G2`; `FCS2-7a` — release
  branch `fcs2-cutover`, merge и активация одним release (D19).

Границы этого substep: новые evidence-тесты в
[`tests/fcs2_4b_evidence.rs`](../../products/flora_social/crates/modules/flora_messaging/tests/fcs2_4b_evidence.rs)
и этот документ. Никакой production-код не редактировался.

## 2. Scans и результаты

Все команды выполняются из корня репозитория (`C:\Users\Egor\Desktop\Flora.Ecosystem`).
`0 строк` означает `grep` exit code 1 (совпадений нет), а не пропущенную проверку.

### 2.1. Нет v2 group sender-key implementation/vectors/crates

```text
grep -rEn "fscpg2:|flora\.fscp\.v2\.sender-key|group-sender-key|GroupSenderKey|FSCP_V2_MAX_GROUP_SKIP|senderKeyId|senderKeyGeneration|sender_key_id_v2" \
  --include=*.rs --include=*.ts --include=*.tsx \
  --exclude=*_tests.rs --exclude=tests.rs --exclude=fcs2_4b_evidence.rs \
  products apps packages backend
→ 0 строк

grep -rEn "^name = \".*(group|frank)" --include=Cargo.toml products backend packages infrastructure
→ 0 строк

find documents/test-vectors -maxdepth 1 -type f -name "fscp_v2_*"
→ 0 файлов

find tools/fscp_harness/goldens -maxdepth 1 -type f \( -iname "*group*" -o -iname "*frank*" \)
→ 0 файлов
```

Совпадения `senderKeyId` вне production-скана — `fscp_client/src/v2/backup_tests.rs:1999`,
где группа перечислена в негативном списке «group sender keys не входят в backup» (D13), и сам
файл этого evidence-теста (константа со списком запрещённых символов). Оба исключены из
production-скана так же, как `tests.rs`.

Что это доказывает:

- В коде нет ни `fscpg2:` wire, ни sender-key distribution (`group-sender-key`), ни
  `FSCP_V2_MAX_GROUP_SKIP`, ни `senderKeyGeneration`/`sender_key_id_v2`/`GroupSenderKey`.
  `sender_key_epoch_id` в `fscp_client::v2::pqxdh` — это epoch-поле 1:1 сессии, не group
  sender key; под запрещённые токены оно не попадает.
- Нет отдельного group/franking crate; группы живут только в v1 `flora-messaging`
  (`application/groups.rs`, `infrastructure/groups.rs`) и v1 `fscp_core/src/group.rs`.
- Нет v2 group vector-файлов и harness-модуля; harness golden-набор — `backup`, `canonical`,
  `d2d`, `device_bundle`, `envelope`, `ids`, `media`, `pqxdh`, `preview`, `ratchet`,
  `safety_number`; group/franking golden отсутствует.
- Единственные упоминания `fscp_v2_group` — нормативный §17 (пометка «post-G2») и plan/decision
  record. Это не implementation.

### 2.2. Нет v2 franking receipt/server-key/disclosure implementation

```text
grep -rEn "franking-receipt\.v2|FscpFrankingTupleV2|FrankReceiptContextV2|frank_receipt_payload_v2|frank_tag_v2|fscp_v2_franking|fscp_v2_receipt|serverKeyId|receiptPayloadBase64Url|receiptId" \
  --include=*.rs --exclude=*_tests.rs --exclude=tests.rs --exclude=fcs2_4b_evidence.rs \
  products apps packages backend
→ 0 строк

grep -rn "serverKeyId" --include=*.rs --exclude=*_tests.rs --exclude=tests.rs --exclude=fcs2_4b_evidence.rs \
  products apps packages backend
→ 0 строк
```

Границы, которые важно не смешать:

- `frankTagBase64Url` (envelope) и `frankingKeyBase64Url` (plaintext) — обязательные поля
  §6.1/§6.2 v2 wire; допускают `null`, а AAD использует литерал `frank:-`
  (`fscp_core::v2::aad::FRANK_FIELD_ABSENT_V2`). Это **wire-форма untagged-сообщения**, не
  franking v2 receipt/server key.
- Существующие franking-файлы — **v1/v1.1**, не FCS-2:
  - `documents/test-vectors/franking-v1.json`;
  - `documents/test-vectors/fscp-franking-wire-v1_1.json`;
  - `documents/test-vectors/fscp-franking-disclosure-bundle-v2.json` — `fscpProtocolVersion: 1.1`,
    disclosure bundle format v2, не FCS-2 `FscpFrankingTupleV2`;
  - `products/fscp/crates/fscp_core/src/franking.rs`, `fscp_crypto/src/franking.rs`,
    `fscp_client/src/franking*.rs` — v1 primitives/receipt/disclosure.
- v2 send path использует **v1-политику** `tagged_ingest_action` и при наличии тега — v1
  `build_insert_receipt` (`FrankReceiptContextV1`); это pre-existing v1 behavior, не v2
  `receiptId`/`serverKeyId`/hybrid receipt/disclosure. При `emitFrankTag` off штатный путь —
  untagged, receipt не создаётся.
- Регистрация/транспарентность/ротация серверных franking-ключей v2 (owner `flora-messaging`,
  `GET /api/messaging/franking/server-key`, hybrid Ed25519+ML-DSA-65) не реализованы и остаются
  post-G2 (D68); текущий `/api/messaging/franking/server-key` — v1 endpoint.

### 2.3. v1 group send/read routes не изменены

Route table — `products/flora_social/crates/modules/flora_messaging/src/http/mod.rs`:

| Метод(ы) | Route | Handler | Строка |
| --- | --- | --- | --- |
| GET/POST | `/api/messaging/groups` | `list_groups` / `create_group` | 80 |
| GET | `/api/messaging/group-archive-flags` | `list_group_archive_flags` | 82 |
| GET/PATCH | `/api/messaging/groups/{conversation_uuid}` | `get_group` / `patch_group` | 86 |
| GET/POST | `/api/messaging/groups/{conversation_uuid}/members` | `list_group_members` / `add_group_member` | 90 |
| DELETE | `/api/messaging/groups/{conversation_uuid}/members/{user_uuid}` | `remove_group_member` | 94 |
| POST | `/api/messaging/groups/{conversation_uuid}/leave` | `leave_group` | 98 |
| POST | `/api/messaging/groups/{conversation_uuid}/archive` | `archive_group` | 102 |
| POST | `/api/messaging/groups/{conversation_uuid}/unarchive` | `unarchive_group` | 106 |
| GET/POST | `/api/messaging/groups/{conversation_uuid}/messages` | `get_group_messages` / `post_group_message` | 110 |
| POST | `/api/messaging/groups/{conversation_uuid}/voice-assets` | `assets::upload_group_voice` | 114 |
| POST | `/api/messaging/groups/{conversation_uuid}/image-assets` | `assets::upload_group_image` | 118 |
| POST | `/api/messaging/groups/{conversation_uuid}/read` | `mark_group_read` | 122 |

- Send/read смонтированы одной route-строкой:
  `get(get_group_messages).post(post_group_message)` (`http/mod.rs` L110-113).
- v1 group wire prefix не изменён: `fscp_contracts/src/lib.rs` L12 —
  `pub const GROUP_WIRE_PREFIX: &str = "fscpg1:";`; `fscp_core/src/group.rs` L66/L295/L411
  по-прежнему требует `fscpg1:`.
- `fscpg2:` в коде отсутствует (scan 2.1), поэтому v1 group wire и v2 group wire не смешаны.

**Feature-disable status:** отдельного group-surface switch **нет**.

- `http::protected_router` монтирует group routes безусловно; они не находятся под
  `#[cfg(feature = "fcs2")]`.
- Хостовый `Messaging:ServeNative` (`flora_social/src/lib.rs` L502) включает/выключает **весь**
  messaging router, не только группы.
- `SHELL_ROUTE_*`-флаги относятся к web-shell маршрутам (`apps/social_web/server`), не к
  messaging HTTP surface.
- Поэтому в G1 (до `FCS2-7a`) нет способа вернуть `404` только для group send/read, сохранив
  DM/чат. Записанный cutover-механизм — `FCS2-7a`: удаление v1 group wire/handlers в release
  branch `fcs2-cutover`, merge на `FCS2-G2` (D17/D19). После merge probe — отсутствие маршрута
  (`404`), а не отдельный флаг.

### 2.4. Franking off / untagged send принят в обоих профилях

- `fscp_core` политика (`application/franking.rs` L88-94): `(false, _) → Untagged`,
  `(true, false) → FailClosed`, `(true, true) → Sign`. Untagged принимается независимо от
  наличия серверного signer.
- Оба send-пути используют одну функцию:
  - v1: `application/conversations.rs` L397-401;
  - v2 (`fcs2`): `application/fscp_v2/send.rs` L390-394.
- Production-вызовы держат `emitFrankTag` off:
  - Rust wasm chat: `apps/social_web/wasm_entry/src/chat_crypto.rs` L464 —
    `emit_frank_tag: false`;
  - TS SoT `@flora/fscp`: `products/fscp/ts/src/envelope.ts` L390 (`emitFrankTag?: boolean;`) и
    L415 (`params.emitFrankTag ? … : null`); веб-форк `apps/web/lib/fscp/envelope.ts` удалён
    P6-3a-волнами, и тест `fcs2_4b_evidence` сканирует текущий файл (audit 2026-12-06);
  - `grep -rEn "emitFrankTag: true|emit_frank_tag: true" --include=*.ts --include=*.tsx --include=*.rs apps packages products/flora_client`
    → **0 строк**.
- v2 harness golden [`envelope_v2.json`](../../tools/fscp_harness/goldens/envelope_v2.json) —
  untagged: `message.envelope.frankTagBase64Url = null`, plaintext
  `frankingKeyBase64Url = null`, body AAD заканчивается `| frank:-`. Он парсится
  `parse_fscp2_wire_v2` и проходит `validate_message_plaintext_v2`; существующий unit-test
  `accepted_send_persists_and_consumes_the_single_opk` отправляет этот golden через
  `FscpV2SendService` с franking-сервисом **без signer** и получает успешную запись.
- Вывод: при `emitFrankTag = off` untagged v2 send принимается; tagged send без signer
  остаётся fail-closed (`SigningUnavailable`), tagged + signer — `Sign`.

### 2.5. §12/§15 нормативны только для post-G2

- D17: §12 остаётся нормативным для **v2.1**, group implementation в G1/G2 отсутствует.
- D68: §15 остаётся нормативным для **post-G2**; в G1/G2 только disable-only evidence;
  franking receipt/server-key vectors в G1 не входят.
- §17: `fscp_v2_group` помечен «v2.1/post-G2, в G1/G2 не входит»;
  `fscp_v2_franking`, `fscp_v2_franking_receipt`, `fscp_v2_receipt_fields`,
  `fscp_v2_receipt_server_key_mismatch` — «post-G2 (D68)».
- Никакой текущий артефакт/тест не заявляет §12/§15 как G1/G2 scope. Этот документ не меняет
  нормативный статус секций.

## 3. Новые evidence-тесты

Файл: [`tests/fcs2_4b_evidence.rs`](../../products/flora_social/crates/modules/flora_messaging/tests/fcs2_4b_evidence.rs).

| Test | Профиль | Что доказывает |
| --- | --- | --- |
| `group_v1_routes_and_wire_prefix_are_unchanged` | default + `fcs2` | 12 group route-путей, send/read на одной route, read-marker, `fscpg1:` prefix |
| `no_group_sender_key_symbols_in_v2_sources` | default + `fcs2` | non-test v2 source set (assert `>= 50`) не содержит group-v2 symbols; positive control — v1 `fscpg1:` |
| `no_franking_v2_receipt_or_server_key_symbols_in_v2_sources` | default + `fcs2` | нет receipt/server-key/disclosure symbols; positive control — §6 `frankTagBase64Url`/`FRANK_FIELD_ABSENT_V2` разрешены |
| `v2_module_and_routes_stay_behind_the_fcs2_feature` | default + `fcs2` | `fscp_v2`/`e2e_v2` и v2 store/send wiring только под `fcs2`; v1 `e2e`/`groups` и default conversation service не под feature |
| `untagged_send_policy_is_shared_by_both_profiles` | default + `fcs2` | v1 `conversations.rs` и v2 `send.rs` используют `tagged_ingest_action` + fail-closed branch |
| `emit_frank_tag_stays_off_in_production_callers` | default + `fcs2` | Rust wasm chat `false`; legacy TS генерирует franking material только по явному флагу |
| `untagged_v2_golden_is_accepted_with_emit_frank_tag_off` | `fcs2` | golden untagged parse/plaintext valid; `tagged_ingest_action(false, _) = Untagged`; только tagged без signer = `FailClosed` |

## 4. G2 prerequisites (не закрыты)

### 4.1. Group-surface disable — prerequisite, механизм отсутствует

Текущий код не содержит feature-disable switch для групп (см. 2.3). Предлагаемая точная форма
( **не применена** в этом substep):

- appsettings key `Messaging:GroupsEnabled` (bool), default `true` в pre-cutover сборке;
- `flora_social::messaging_router` читает ключ и передаёт `GroupsSurface::Enabled|Disabled` в
  `flora_messaging::http::protected_router`;
- при `Disabled` блок group routes (`http/mod.rs` L80-122) не merge-ится; DM/franking/e2e/asset
  routes остаются; ответ на group-путь — `404` (feature-disabled surface);
- на `FCS2-G2` release config/artifact фиксирует `Messaging:GroupsEnabled=false`;
- rollback-путь — `true` (surface снова смонтирована); runtime-флаг «вернуть v1 wire» не вводится
  (D15).

G2 probe matrix (после `FCS2-7a` merge или при применённом switch):

| Probe | Ожидание |
| --- | --- |
| `GET /api/messaging/groups` | `404` (surface disabled) |
| `POST /api/messaging/groups` | `404` |
| `GET /api/messaging/groups/{uuid}/messages` | `404` |
| `POST /api/messaging/groups/{uuid}/messages` | `404` |
| `GET /api/messaging/conversations` | `200` (DM control) |
| `POST /api/messaging/groups/{uuid}/read` | `404` |

Если `FCS2-G1` требует фактический disable-evidence **до** `FCS2-7a`, без этого switch
требование невыполнимо; если достаточно cutover-механизма `FCS2-7a`, probe переносится на G2
(после merge release branch) и switch не обязателен. Решение фиксируется владельцем плана; этот
документ не объявляет disable закрытым.

### 4.2. Group data — operator evidence (D52), не выполнено

Exact query (D52, выполняется оператором на G2; в этом substep не запускалась):

```sql
SELECT
  (SELECT count(*) FROM flora_core.group_conversations) AS group_conversations,
  (SELECT count(*) FROM flora_core.group_messages) AS group_messages,
  (SELECT count(DISTINCT conversation_uuid) FROM flora_core.group_messages) AS groups_with_messages;
```

Expected `0/0/0`. Если `>0` — записать residual и явное решение operator/communication; silent
deletion запрещён. Без этого G2 не может утверждать, что group surface пуста.

### 4.3. Franking activation — post-G2, не выполнено

- На G2 `emitFrankTag` остаётся off; untagged send принимается (2.4).
- Активация эмиссии — отдельное post-G2 решение после floor/трёх ступеней
  [`franking.md`](../security/franking.md) §Активация; не является G1/G2 закрытием.
- v2 receipt/server keys/registry/transparency log/rotation — post-G2 (D68); G2 audit scope их
  не включает (D51).
- G2 release check: production-вызовы `emitFrankTag`/`emit_frank_tag` остаются `false`; нет
  `fscp_v2_franking*` vectors; tagged send без signer по-прежнему `SigningUnavailable`.

## 5. Definition of done — прогнанные проверки

| Команда | Результат |
| --- | --- |
| `cargo test -p flora-messaging` | green: lib 87, `device_registry_pg` 4, `fcs2_4b_evidence` 6, `franking_reports_pg` 7, `fscp_v2_pg` 0 (skip), `messaging_smoke` 2, doctests 0 |
| `cargo test -p flora-messaging --features fcs2` | green: lib 189, `device_registry_pg` 4, `fcs2_4b_evidence` 7, `franking_reports_pg` 7, `fscp_v2_pg` 6, `messaging_smoke` 2, doctests 0 |
| `cargo fmt -p flora-messaging -- --check` | green |
| `cargo clippy -p flora-messaging --all-targets -- -D warnings` | green |
| `cargo clippy -p flora-messaging --all-targets --features fcs2 -- -D warnings` | green |
| `node tools/doc_lint.mjs` | green |
| `node tools/check_path_names.mjs` | green |
| `pwsh ./tools/validate_architecture_rust.ps1` | green |
| `git status --porcelain` | в рабочем дереве есть чужие параллельные изменения (`fscp_client/v2`, AGENTS/skills); scoped на пути этого substep — только `documents/plan/fcs2_4b_evidence.md` и `tests/fcs2_4b_evidence.rs`; см. §7 |

Конкретные хвосты `git status` и результаты гейтов — в §6/§7.

## 6. Deviations / residuals

- **Group disable switch отсутствует** — это не deviation реализации, а зафиксированный
  prerequisite (§4.1). Routes/flags не редактировались.
- v2 send path содержит pre-existing v1-franking интеграцию (v1 receipt signer при наличии
  frank tag). Это не v2 implementation; при `emitFrankTag` off штатный путь untagged и receipt
  не создаётся. Полная v2 franking — post-G2 (D68).
- **Параллельный workstream:** во время выполнения в рабочем дереве появились tracked-изменения
  `products/fscp/crates/fscp_client/{Cargo.toml,src/v2/{bundle,error,mod}.rs}`, `Cargo.lock`,
  `agents.md`/skills и новые `fscp_client/src/v2/{approve,d2d,d2d_tests}.rs`. Это не изменения этого
  substep; они не редактировались, не откатывались и не входят в evidence set. Scoped status
  этого substep — только два новых файла (§7).
- v1 franking routes и v1 receipt остаются в `flora-messaging` до `FCS2-7a`; их удаление — G2
  cutover, не эта задача.
- `documents/test-vectors/fscp-franking-disclosure-bundle-v2.json` — v1.1 disclosure bundle,
  не FCS-2 `FscpFrankingTupleV2`; не считается v2 vector.
- `FCS2-4b` не закрывает G1: implementation группы отсутствует намеренно (D17), но disable
  evidence требует §4.1.

## 7. Evidence log

- `git status --porcelain -- documents/plan/fcs2_4b_evidence.md products/flora_social/crates/modules/flora_messaging/tests/fcs2_4b_evidence.rs`:

```text
?? documents/plan/fcs2_4b_evidence.md
?? products/flora_social/crates/modules/flora_messaging/tests/fcs2_4b_evidence.rs
```

- Полный `git status --porcelain` в общем рабочем дереве нестабилен из-за параллельного
  workstream. На момент проверки он дополнительно содержал `M` для `.agents/skills/*`,
  `agents.md`, `Cargo.lock`, `products/fscp/crates/fscp_client/{Cargo.toml,src/v2/{bundle,error,mod}.rs}`
  и `??` для `products/fscp/crates/fscp_client/src/v2/{approve,d2d,d2d_tests}.rs`. Ни один из этих путей не
  входит в change set этого substep и не редактировался здесь.

  Эти `fscp_client`/`Cargo.lock`/skills/AGENTS изменения созданы параллельным процессом; в этом
  substep production source не редактировался. `cargo test -p flora-messaging` и `--features fcs2`
  зелёные на текущем snapshot (включая прочитанные v2 source-файлы этого snapshot).

## Связь

- [`fscp_v2.md`](../security/fscp_v2.md) §6/§12/§15/§17.
- [`fcs2_decision_record.md`](fcs2_decision_record.md) D16/D17/D19/D52/D68.
- [`implementation_plan.md`](implementation_plan.md) §10A (`FCS2-4b`, `FCS2-4c`, `FCS2-7a`, G1/G2).
- [`groups_and_organizer.md`](../security/groups_and_organizer.md) — v1 group surface.
- [`franking.md`](../security/franking.md) — v1.1 policy/activation.
- [`committed_routes.md`](committed_routes.md) — G2 prerequisites recorded here (no claim of closure).
