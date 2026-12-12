# P0 decision drafts — подготовка human-гейтов

**Статус:** **draft, unsigned.** Агент подготовил evidence и поля для заполнения; решения принимают и подписывают владельцы (architect / security / web / FSCP / mobile). Этот файл не является нормативной записью и не заменяет [`w0a_decision_record.md`](w0a_decision_record.md).

**Зачем:** plan §14 (первые 10 действий) требует *подготовить* записи решений и sign-off таблицы. Здесь собран минимум, при котором human-гейтам остаётся «решить + подписать», а не «писать с нуля».

**Источники:** [`implementation_plan.md`](implementation_plan.md) §3.1/§3.4/§14; [`w0a_decision_record.md`](w0a_decision_record.md) items 30–39; [`status_matrix.md`](status_matrix.md).

## 1. ADR accept/waive brief — P0-D1, P0-D2, P0-D3

Ниже — только факты: что ADR регулирует, какие волны от него зависят и что меняется при accept/waive. **ADR-10/11/14 приняты 2026-11-22 (content; named sign-off pending); остальные — без выбора.**

| ADR | О чём | Статус | Зависимая волна / гейт | Если accept | Если waive | Владелец | Решение |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [ADR-10](../adr/adr_10_web_isolation.md) | Web isolation: messaging/media origin, cookie `Lax`, media isolation | **accepted 2026-11-22 (content)** | `W7b2a2` / `W7a3`; `W7c ← W2c1b-chat ← W7b2a2` | изоляция становится `current`; production chat разблокирован после остальных гейтов | **запрещён**: production chat не стартует; допускается только superseding ADR с эквивалентной изоляцией (item 30/31) | security + web | ☑ accept |
| [ADR-04](../adr/adr_04_design_sot.md) | Design-SoT | proposed | `W6b` (P4-1a) | design-SoT становится `current`, `W6b` исполним | `W6b` не стартует; design-SoT re-plan (item 32) | design + web | ☐ accept ☐ waive |
| [ADR-09](../adr/adr_09_stage1_scope.md) | Stage 1 scope | proposed | Stage 1 (`W2a1s/W2a1/W2b1`) | scope фиксируется как `current` | остаётся target-input; Stage 1 не становится `current` | architect | ☐ accept ☐ waive |
| [ADR-11](../adr/adr_11_stage2_pilot.md) | Stage 2 pilot | **accepted 2026-11-22 (content)** | G1/G2 (`P5`) | pilot-гейты становятся `current` | G1/G2 опираются только на ADR-08/18 | architect | ☑ accept |
| [ADR-12](../adr/adr_12_track_b_seam.md) | Track B seam | proposed | Desktop (reserved; future ADR) | шов зафиксирован для future Desktop | остаётся target-input; Desktop не разрабатывается | architect | ☐ accept ☐ waive |
| [ADR-13](../adr/adr_13_stage2_resequencing.md) | Stage 2 resequencing | proposed | legacy cookie window; Stage 2 порядок | порядок волн фиксируется | порядок берётся из ADR-16/18/20 | architect | ☐ accept ☐ waive |
| [ADR-14](../adr/adr_14_web_single_substrate.md) | Web single substrate | **accepted 2026-11-22 (content)** | G1/G2; один UI-субстрат | один substrate — `current` | правило остаётся в ADR-18/22/23 | architect | ☑ accept |
| [ADR-15](../adr/adr_15_target_v13_closure.md) | Target v13 closure | proposed | target-input | историческая карта закрытия — `current` | остаётся target-input | architect | ☐ accept ☐ waive |

**Правило записи:** каждое решение фиксируется в W0a record через record-owner (architect) с owner/date; `status_matrix.md` правится только после этого (§0 rule 7).

## 2. P0-D6 — ratify items 35–43 + Next.js SLA (item 39)

| Item | Что фиксируется | Состояние |
| --- | --- | --- |
| 35 | Native media sign `POST /media/sign`; media origin cookie-free; media-byte internal | текст в [`signed_urls.md`](../media/signed_urls.md) §4.1; нужен owner/date |
| 36 | Residual topology после `W7c` | текст в [`committed_routes.md`](committed_routes.md) §Post-W7c; нужен owner/date |
| 37 | `state_kinds` registry | реестр создан: [`tools/architecture.toml`](../../tools/architecture.toml) `[[state_kind]]`; нужен owner/date |
| 38 | `profile_id` / key meta | [`client_state_envelope.md`](../security/client_state_envelope.md) §3/§4; нужен owner/date |
| 39 | Next.js transitional security: owner + SLA | **owner: web + security — назначить; значение SLA — решение P0-D6** (SLA field: `____`); Next.js поддерживается до `W7c` |
| 40–43 | DPoP / service JWT / i18n ICU MF1 / ADR-23 | **записаны 2026-11-15** (`w0a_decision_record.md` §7) — ратификация не требуется |

## 3. P0-D8 — items 12 и 22

### 3.1 item 12 — gRPC/protos archive + dual-run sunset plan

**Факты.** `infrastructure/flora_grpc/` содержит только `.proto` (`protos/auth.proto`, `protos/verification.proto`) и `readme.md`; C# gRPC host удалён (Phase 5), `.csproj`/сгенерированных C#-стабов нет. Protos остаются wire-контрактами для Rust-модулей (например `flora-verification` `build.rs`) и будущих сервисов.

**Draft плана (решение — architect):**

1. **Archive:** `.proto` не архивируются и не переносятся — они остаются wire-SoT; архивируется только исторический C#-хост (уже удалён). Правило «не добавлять `.csproj`/C#-стабы» сохраняется.
2. **Consumers:** каждый `.proto` имеет named consumer; новый consumer добавляет запись в README, а не новый host-проект.
3. **Dual-run sunset (Next.js ↔ Rust shell):** per-route окно dual-run фиксируется при `P6-1`; sunset — `P6-5` по [`committed_routes.md`](committed_routes.md): per-route evidence, no route dropped, Next.js entry/dependency удалён для списка. Tier 3 остаётся upstream за Rust shell (вне 0-TS DoD); Tier 2 non-chat — в DoD ([`ADR-29`](../adr/adr_29_client_end_state.md)).
4. **Связь с `W2c1b-chat`:** chat sunset не может опережать 30-day canary (`P6-3b`); `W7c` зависит от обеих фаз.

**Заполнить:** decision `accept/modify`; owner architect; date.

### 3.2 item 22 — OTA Mobile policy

**Факт:** [`pre_execution_decisions.md`](pre_execution_decisions.md) §3 — **bundled-only v1** (OTA-обновлений кода нет; каждый релиз проходит store review).

**Заполнить:** подтверждение policy владельцем mobile lead; owner/date. OTA-исключения (если появятся) требуют отдельного решения и не входят в v1.

## 4. P0-D13 — TS fallback window + forced date

| Поле | Значение |
| --- | --- |
| Максимальное окно TS-fallback после `W2c2` | `____` |
| Дата принудительного `W2c1b-security` | `____` |
| Последствие превышения | feature-disable / release block (plan P0-D13) |
| Владелец | FSCP + security |
| Ссылки | `P3-G`, `P6-3a` |

## 5. P0-D5 — normative sign-off tables (skeleton)

| Документ | Кто подписывает | Что должно быть записано до подписи | Подпись / дата |
| --- | --- | --- | --- |
| [`legacy_state_migration.md`](../security/legacy_state_migration.md) | FSCP owner + Flora.Client lead + security | errata §5 (включая native-adapter fixtures — residual `P7-1a`) | `____` |
| [`client_state_envelope.md`](../security/client_state_envelope.md) | architect + security | item 20/23 | `____` |
| [`signed_urls.md`](../media/signed_urls.md) | media owner + security | после accept ADR-10; Bearer→DPoP transition (W9a) | `____` |
| [`budgets.md`](../perf/budgets.md) + [`baseline_capture.md`](../perf/baseline_capture.md) | perf/CI + architect + security | строки 1–29 (P0-B2/B3/B4) | `____` |

## 6. Что остаётся human-only

- Именные подписи W0a §4 (architect + security) — `W0b` заблокирован.
- Accept/waive по §1 (кроме ADR-10: только accept).
- Ratify items 35–43 и SLA (§2).
- Fallback window/date (§4).
- Все подписи §5.
- P0-B2 измерения baseline (нужны профили `web-ci`/`web-mobile` на CI-раннере) и P0-B5 подпись.
- P0-E3 spike: iOS-часть требует macOS/Xcode и устройства.
