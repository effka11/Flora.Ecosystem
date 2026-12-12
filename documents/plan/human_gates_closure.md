# Human gates closure register — 2026-11-26

**Директива пользователя 2026-11-26.** Строим всю архитектуру и приложения сейчас; календарных
рамок нет; production release выполняет product owner после неформальных тестов; правки плана в
части способа реализации разрешены; новых архитектурных решений не вводится (кроме записанных
ADR-28/ADR-29 от 2026-12-12 — user directive). Production-only
гейты — release-чеклист оператора, не блокеры реализации.

**Правила.**

1. **Signature-компонент** снят решением 2026-11-22 («signatures not required»); имена/даты не
   выдумываются.
2. **Evidence-компонент не снимается:** dossiers/тесты остаются доказательствами; waiver закрывает
   только формальную подпись.
3. **Production cutover агентом не объявляется.** Включение production write, canary и release —
   оператор (product owner) после неформальных тестов.
4. **ADR-10 не waive-ится:** принятый content (изоляция messaging/media origin) — hard gate для
   production chat; release без изоляции не выполняется.
5. **Новых архитектурных решений реестр не вводит:** только снимает календарные/подписные гейты и
   фиксирует, что реализация продолжается.

## 1. Реестр

| # | Гейт | Что блокировал | Статус 2026-11-26 |
| --- | --- | --- | --- |
| 1 | P0-D9 / W0a item 4 | Tier 1 rollout, P6-5 | **closed (waiver)**; evidence — P6-1 agent closure |
| 2 | P0-D10 Next.js form trust | P4-2a/P4-2b | **closed (named sign-off waived)**; content `mitigate`, тест compromised-upstream |
| 3 | P0-D11 form-token | P4-2b/P6-1 | **closed (named sign-off waived)**; `403`/`409`/`no-store` + tests |
| 4 | ADR-10/11/14 named sign-off | P4 exit, P6-2 | **waived**; ADR-10 content — hard gate, не ослаблен |
| 5 | Security sign-off P3/P4/P6 | exit gates | **signature waived**; evidence dossiers стоят; формальный review — на release/W7c у оператора |
| 6 | i18n signed review | P4-1b, P7 | **waived** |
| 7 | Web Tier 1 route-list sign-off | P6-1 | **waived**; P6-1 closure stands |
| 8 | G1 | P5-3 | **closed 2026-11-22 (waiver-based)** |
| 9 | **G2** | production cut, P6-6 | **closed 2026-11-26 (waiver-based)**; product-value study — post-release активность, W7c re-measure |
| 10 | **P0-D13** | P6-3a | **waived-date**: календарного окна/forced date нет; fallback закрывается стартом P6-3a |
| 11 | **P0-E3** | P7-1/P7-3 | **closed (spike-note)**: Leptos подтверждён; native spike — P7-3; CSS/TT — P5-2/P5-4 |
| 12 | **ADR-04** | W6b (formally) | **accepted (content)**: design SoT реализован |
| 13 | **P6-3b wipe data-loss** | P6-3b | **pre-accepted**: wipe только для покрытого key-backup restore; непокрытое — residual-запись до wipe |
| 14 | **P6-5 residual topology** | P6-5 | **accepted**: текущий список без P1/P2 принимается на closure |
| 15 | P3-G | production import/write | **operator release gate**; не блокер реализации |
| 16 | P0-B6 RPO/cadence | P3-G/heal | **operator release**; запись RPO + drill выполняются при выпуске |
| 17 | Messaging-origin provisioning | P6-2 cut | **operator release**; код-срезы идут |
| 18 | Media-origin provisioning | P4-4 plaintext media | **operator release** |
| 19 | Redis HA | P4-2b HA | **operator release** |
| 20 | KMS / service-JWT ring | P4-2a/P4-2b | **operator release** |
| 21 | P6-2 canary consumer | P6-3b | operator release (после cut) |
| 22 | P6-3b 30-day canary | W7c | operator release wait-state |
| 23 | W7c time-to-change/defect-rate | P6-5 | operator release measurement |
| 24 | Mobile M1/M2, DPoP, device a11y, store | P7 | operator/device lab; **signature components waived 2026-12-09** (rows 27–29); technical evidence + operator actions stay hard |
| 25 | W9e supported residual consumer | P7-6 | record обязателен; signature waived |
| 26 | **FCS2-G0** | P-FCS2 code start (`FCS2-2`) | **closed 2026-11-28** (revision 21): final independent panel — FCS-2 reviewer + security reviewer + architect (all approve; 0 blockers / 0 majors); reviewed state — revision 21 (M54–M56 security-panel errata, M57–M58 `e2e_security.md` sync; no new D, no new wire); evidence — `execution_record.md`; closure owner — FCS-2 program owner (product owner role, D47/D53); historical — closed 2026-11-27 at revision 13 (role-owner, D47), re-opened 2026-11-27 (D53) because revision 14 changed normative bytes without independent review, re-closed at revision 21; code starts at `FCS2-2`; `FCS2-G1/G2` open (G2 human-only: D50–D52, D12); signature waiver не заменяет review; имена/даты не выдумываются |
| 27 | Mobile route-list sign-off (W9a) | W9d/W9e start | **waived (user decision 2026-12-09)**; route-list content in `committed_routes.md` §Mobile stays as evidence |
| 28 | DPoP gate record (signature) | production auth (`W9c1` production, `W9c2`) | **signature waived (user decision 2026-12-09)**; hard gate stays technical: `dpop_gate`/`dpop_boundary`/`refresh_binding` tests green, replay-cache topology record, operator flips `Api:Dpop:Enforced` |
| 29 | M1/M2 sign-offs (`P7-3b`/`P7-4b`) | W9d/W9e | **waived (user decision 2026-12-09)**; evidence (device shell, a11y/IME, cold start, crash-free, parity matrix, E2E FSCP, native media sign, budgets) stays hard |

## 2. Применённые записи

```text
Directive 2026-11-26 (product owner): build the whole architecture and applications now; no
calendar deadlines; production release is run by the owner after informal tests; plan edits about
the implementation method are allowed; no new architectural decisions are introduced.

Signatures: waived by user decision 2026-11-22 (signatures not required); re-affirmed 2026-11-26
for P0-D9, P0-D10, P0-D11, ADR-10/11/14 named sign-off, security sign-off signatures (P3/P4/P6),
i18n signed review and the Web Tier 1 route-list sign-off. No signer names or dates are invented.

G2 (P5-4): closed waiver-based 2026-11-26. Technical evidence stands; the product-value study is
a post-release operator activity; cache/navigation/IME are re-measured at W7c; production release
still requires the operator checklist below.

P0-D13: waived-date 2026-11-26. No calendar window and no forced date; the TS fallback closes when
W2c1b-security starts (P6-3a).

P0-E3: closed 2026-11-26 with a spike note. Leptos / one substrate is confirmed by ADR-23 and
P4-1b/P5-3/P6-1 evidence; the native Compose/SwiftUI + FFI spike runs on the P7-3 device lab;
CSS/TT proof is P5-2/P5-4.

ADR-04: accepted (content) 2026-11-26. `design/*.json` is the design SoT; tokens/grid parity is
green; W6b is implemented in P4-1a/P4-1b.

P6-3b wipe: data-loss pre-accepted 2026-11-26 for state covered by key-backup restore; uncovered
state, if discovered, is accepted with a residual record before the wipe.

P6-5: residual-topology acceptance recorded 2026-11-26 for the current residual list with no open
P1/P2; production release stays with the operator.

Mobile sign-offs: waived by user decision 2026-12-09 ("signatures not required; just record it"). The
Mobile route-list sign-off (W9a), the DPoP gate record signature and the M1/M2 sign-offs
(`P7-3b`/`P7-4b`) are recorded as waived; evidence components stay hard. Production auth still
requires the technical evidence (DPoP enforcement tests + operator config `Api:Dpop:Enforced`,
replay-cache topology) and the operator release checklist; store review, device a11y/IME evidence
and staged rollout execution remain operator/device-lab items. No signer names or dates invented.

FCS2-G0: historical closure 2026-11-27 (role-owner, D47) after revision 13 and final FCSp/security/architect
re-review; **re-opened 2026-11-27 (D53)** because revision 14 changed normative bytes after closure without
independent review. **Closed 2026-11-28 (revision 21)** after the final independent panel (FCS-2 reviewer +
security reviewer + architect; all approve; 0 blockers / 0 majors; M1–M8, M39–M58 verified; M54–M56
security-panel errata and M57–M58 `e2e_security.md` sync; no new D, no new wire). The signature component is
waived; the evidence component is not. Closure owner is the FCS-2 program owner (product owner role); closure
date is recorded in `execution_record.md`. No named individual is invented here. Code starts at `FCS2-2`;
`FCS2-G1/G2` remain open (G2 human-only: D50–D52, D12).
```

**Что это меняет:** реализация P6-2/P6-3a/P6-3b/P6-5/P6-6 продолжается без ожидания production-
гейтов; агент не объявляет production cutover.

## 3. Решения

Архитектурных решений не требуется: все направления уже зафиксированы (ADR-10/11/14/18/22/23/25,
`origin_bridge.md`, `signed_urls.md`, `ffi_abi.md`). Открытых продуктовых решений, блокирующих
реализацию, нет.

## 4. Release-чеклист оператора (при выпуске, не сейчас)

### 4.1. Messaging origin (`messaging.<domain>`)

Код ожидает: `MESSAGING_PUBLIC_ORIGIN` (default `https://messaging.flora-s.net`),
`SHELL_PUBLIC_ORIGIN`, `MESSAGING_MEDIA_ORIGIN`, `MESSAGING_LISTEN`, `MESSAGING_WASM_ASSETS_DIR`,
`MESSAGING_ROUTE_MESSAGES`, `MESSAGING_CSP_REPORT_TO`; на shell — `SHELL_MESSAGING_ORIGIN`,
`SHELL_BRIDGE_RATE_LIMIT`, `FLORA_REPLAY_REDIS_URL`.

- [ ] DNS A/AAAA, TLS SAN, HSTS; reverse proxy → `social-messaging-server`.
- [ ] `chat` route-group артефакт в `MESSAGING_WASM_ASSETS_DIR`.
- [ ] `SHELL_MESSAGING_ORIGIN`; cookie на messaging origin отсутствуют.
- [ ] Smoke: CSP/COOP/CORP, `bridge_e2e` ticket→token→proxy на живых origin.

### 4.2. Media origin (`media.<domain>`)

- [ ] DNS/TLS, CORS allowlist, CORP `cross-origin`.
- [ ] `GET /internal/media/keys` loopback/mTLS; KMS `kid` ring.
- [ ] `MediaSigningConfig::new(keys, "https://media.<domain>")`; `MESSAGING_MEDIA_ORIGIN`.
- [ ] Smoke: foreign `media_id` → `403`; expiry/tamper; batch p95; `ETag`/`If-None-Match`.

### 4.3. Redis HA

- [ ] Managed Redis 7, TLS/auth, `noeviction`, >=1 replica + failover.
- [ ] `FLORA_REPLAY_REDIS_URL`, `FLORA_SSE_REDIS_URL`, `FLORA_SSE_REDIS_PREFIX`,
  `FLORA_SSE_REPLAY_TTL_SECONDS=900`.
- [ ] Smoke: single-use на failover; SSE relay между инстансами; `resync`; fail-closed.

### 4.4. KMS / service identity

- [ ] Ed25519 ring active/retiring `kid`; `aud=flora-api-internal`; rotation overlap >= TTL + 60 s.
- [ ] `UpstreamContext` key distribution; non-shell probe `403/404`.

### 4.5. P3-G / P0-B6 / canaries / W7c

- [ ] Production/staging с non-chat данными; cohort salt; staged canary 1% → 10% → 50% → 100%.
- [ ] RPO/cadence в `w0a_decision_record.md` (P0-B6) + `client_state_envelope.md` §6.
- [ ] Verified end-to-end restore drill (fresh key-backup + session/chat cache recovery).
- [ ] Read-only export/downgrade или data-loss acceptance (только data-loss).
- [ ] Rollback N−1, one-writer/Web Locks, old-TS forced reload evidence.
- [ ] 30-day canary после cut; W7c time-to-change/defect-rate; security review re-entry.

### 4.6. FCS-2 cutover (`FCS2-G2`)

- [ ] Release artifact built with `--features fcs2`; v1 absence probes on the artifact (`fscp1:`, v1 validators/readers/flags, `allowUnsignedLegacy`); server v1 send → `400 messaging.e2e.wire.unsupported_suite`.
- [ ] Canary per D50 (`fcs2_decision_record.md`): `hash(accountUuid + canarySalt) % 100 < stage`; stages `1 → 10 → 50 → 100`; intermediate stage ≥24 h and ≥1,000 sessions or ≥10,000 messages; final ≥30 days and ≥10,000 sessions or ≥100,000 messages.
- [ ] Exit: zero P1/P2 attributable to FCS-2; decrypt failure ≤0.01% overall, absolute cap 0.05%, 95% upper bound <0.05%; key-backup restore failure ≤0.01%, cap 0.05%; unlock failure ≤baseline +0.2 pp; exact error contract 100%; v1 send reject 100%.
- [ ] Abort: wire-format divergence; decrypt failure cluster >0.10% for 5 min; any P1/P2; restore failure >0.10%; rollback/build-profile failure. Abort = stop widening, stay v2-only, fix forward (D12); no v1 fallback.
- [ ] External audit per D51: independent auditor, scope list per D51 (franking receipt/server keys are post-G2, D68); no open Critical/High; Medium with owner/date + accepted residual; signed report.
- [ ] Min supported client version + forced update policy applied to FCS-2 cutover; legacy client behavior recorded.
- [ ] Group-data query: `SELECT (SELECT count(*) FROM flora_core.group_conversations) AS group_conversations, (SELECT count(*) FROM flora_core.group_messages) AS group_messages, (SELECT count(DISTINCT conversation_uuid) FROM flora_core.group_messages) AS groups_with_messages;` — expected `0/0/0`; if >0, record residual and make an explicit operator/communication decision, no silent deletion.
- [ ] Initial-cutover no-wire-rollback policy D12 recorded with owner/date; production release/canary not declared by agent.

## 5. Что остаётся у оператора (wait-states)

| Wait-state | Триггер |
| --- | --- |
| P6-2 chat cut | release-чеклист §4.1 + deploy; после cut — organizer cache cleanup и canary consumer |
| P6-3b 30-day canary | один релиз после cut; exit/abort — `transition.md` §13 |
| W7c time-to-change/defect-rate | production-история после cut; P0-B2 metric |
| P4-4 media plaintext signed URL | release-чеклист §4.2 |
| Mobile M1/M2, DPoP, device a11y, store review | P7, device lab; signatures waived 2026-12-09 — technical evidence + operator execution остаются |
| W9e supported residual consumer | P7-6; named record (signature waived) |

## 6. Как это записано в плане

| Место | Запись |
| --- | --- |
| `implementation_plan.md` §0 | правило 14: implementation-first, без календарных дедлайнов |
| `implementation_plan.md` §3.1 | P0-D9 closed; P0-D10/D11 signatures waived; P0-D13 waived-date; P0-E3 closed |
| `implementation_plan.md` §8 | G2 closed waiver-based; exit gate P5 обновлён |
| `implementation_plan.md` §9 | директива: production-гейты — release-чеклист оператора; P6-3a/3b/5/6 notes |
| `implementation_plan.md` §13/§17 | release у оператора; signature-компоненты waived |
| `w0a_decision_record.md` §10/§11 | закрытия и директива append-only |
| `budgets.md` | G2 rows: measurement definition остаётся, gate снят |
| `adr_04_design_sot.md`, `adr/readme.md`, `architecture.toml`, `status_matrix.md` | ADR-04 accepted (content); generated registry перегенерирован |
| `transition.md`, `stage2b_rust_ui.md`, `committed_routes.md`, `target_summary.md`, `execution_record.md` | директива implementation-first; G2/P0-D13/P0-E3 закрыты; production — оператор |

## 7. Остаточные риски (не гейты)

- Production-путь (DNS/TLS, Redis HA, KMS, canary) не проверен: это зона release-чеклиста
  оператора, а не доказанное состояние.
- `P6-3a` требует P7-1a FSCP-facade parity (agent-работа) или записанного ADR exception — это не
  human-гейт.
- Security review evidence re-entry остаётся обязательным до W7c; waiver подписи его не отменяет.
- ADR-10 изоляция messaging/media origin остаётся обязательной для production chat.
