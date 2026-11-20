# P2 exit dossier — что осталось до закрытия P2

**Назначение:** один лист, по которому закрывается exit gate P2 ([`implementation-plan.md`](implementation-plan.md) §2, §5). Слева — критерий, справа — факт, evidence и точное действие.

**Дата сборки:** 2026-11-17. **Commit:** `0072269` (`arch`), рабочее дерево чистое. **Статус документа:** рабочий чек-лист (не нормативный, не подпись).

## 0. Технический baseline (снят агентом)

| Гейт | Результат |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass — полный прогон после ADR-24 (чистая сборка); ранее падал на заполненном диске |
| `cargo deny check` | **PASS** — chrono удалён (ADR-24), `lettre 0.11.24` (RUSTSEC-2026-0560/0561); advisories/bans/licenses/sources ok |
| `npm audit --omit=dev` (Web/Gov) | **0 / 0** — после `next@16.4.6`; `security-audit` job (`--omit=dev`) зелёный |
| `npm run ci` (doc-lint + typecheck + lint + test) | pass |
| `npm --prefix apps/Web typecheck / test / lint` | pass / 154 passed / 0 errors, 148 pre-existing warnings |
| `npm --prefix apps/Gov typecheck / test / lint` | pass / 68 passed / 0 errors |
| `pwsh ./tools/validate-architecture-rust.ps1` | pass, 61 crate |
| `node tools/check-fscp-purity.mjs` | 3 crates / 59 files / 0 violations |
| `node tools/doc-lint.mjs` | 119 files, 0 broken links, 0 numeric TTL, 0 cross-doc |
| `python3 tools/architecture_docs.py --check` | 61 existing + 2 planned / 29 decisions in sync |
| `cargo run -p flora-contracts-schema -- check` | 8 schemas, green/red fixtures |
| `cargo run -p flora-contracts-schema -- generate --check` | 14 artifacts match |
| `node tools/ts-allowlist.mjs --check` | 436 hand-written / 2 generated / 23 accepted boundary |
| `node tools/check-client-web-features.mjs` | 3 profiles (`default`/`core`/`fscp`), no `wasm-entry` |

## 1. Stage 1 product — evidence

| Пункт | Evidence |
| --- | --- |
| P2-S1 contracts + server prerequisites | `flora-auth-contracts` (8 wire DTO), `flora-messaging-contracts` (`FscpEpochCheck*`), `media-signing-contracts`, `fscp-core::epoch_check`, `flora-messaging` persisted watermark + миграция, `/_internal/fscp/epoch-check` + `/fscp/epoch-check`, `flora-api` rate-limit, listener partition spec |
| P2-S2 `/feed` generated consumer | `artifacts/contracts/feed/feed.schema.json`, generated Rust/TS, `apps/Web/lib/socialApi.ts` на `feedWire`, `socialApi.test.ts` (5 кейсов), `contract-parity` += client crate tests |
| P2-S3 BFF + session security | CSRF double-submit `__Host-flora_csrf` (+ bootstrap для pre-existing сессий), `/login` на `generatedAuth`, BFF `POST /api/fscp/epoch-check`, adversarial suite, CSP baseline asserts; refresh rotation/reuse/jti — серверные, не менялись |
| TS остаётся SoT | `W2c1a` code-SoT cutover не выполнялся (P3) |

## 2. Exit criteria P2 — verdict

| Критерий | Статус |
| --- | --- |
| Stage 1 работает на `/feed` и `/login` | **pass** (S1+S2+S3, тесты и typecheck зелёные) |
| FSCP parity-target полон | **pass (transport)** — 24/25: 22 kernel + `bootstrap`/`syncOnLogin` в `flora-client-fscp` (2026-11-19); 1 FCS-2 (`hybridKem`); см. [`p2-f2-parity-review.md`](p2-f2-parity-review.md) |
| crypto/FSCP perf budgets | **не измерено** — `budgets.md` строки 53 и 64 |
| `cargo fmt` / `clippy` / `test` | pass |
| `npm run typecheck` + workspace lint/test | pass |
| validator | pass (61) |
| `cargo deny check` | **pass** — chrono удалён; `lettre 0.11.24`; advisories ok |
| security-audit (production graph) | **pass** — Web/Gov 0 vulns (`next@16.4.6`); dev-only audit residual вне job |
| Security sign-off P2-S1 / P2-S3 / P2-F | **pending** (human-only) |
| `W2c1a` разрешён | **нет** — exit не закрыт |

**Вердикт:** P2 exit **не закрыт**. Stage 1 — зелёный; kernel-FSCP — 22/25 + transport (P3-2) → 24/25; security-audit (production) — зелёный; ADR-24 (chrono) выполнен, `cargo deny` — зелёный. Остаются human-пункты: perf-замеры и security sign-off.

## 3. Блокеры и порядок действий (нужен человек)

| # | Блокер | Кто | Что сделать | Evidence закрытия |
| --- | --- | --- | --- | --- |
| 1 | ~~`cargo deny`: `RUSTSEC-2026-0543` chrono unmaintained~~ | security + architect | **Закрыто 2026-11-17:** ADR-24 выполнен — `chrono` удалён из workspace и `sqlx`-feature; `flora-shared::time_fmt` (chrono-совместимый RFC3339 + serde); wire/БД не менялись | `cargo tree -i chrono` пуст; `cargo deny check` advisories ok |
| 2 | FSCP transport parity: `bootstrap.test.ts` (8 orchestration/resilience) и `syncOnLogin.test.ts` | client lead | **Закрыто 2026-11-19:** портировано в `flora-client-fscp` (P3-2a…2d-2) — `resilience.rs`, `keys.rs`, `key_backup_bootstrap.rs`, `bootstrap.rs`, `resolve.rs`, `sync.rs`; 110 тестов крейта | `cargo test -p flora-client-fscp` — 110 pass; residual registry в [`p2-f2-parity-review.md`](p2-f2-parity-review.md) §2 закрыт |
| 3 | Perf budgets FSCP: crypto ops/ratchet p95 ≤ TS×1.10, ratchet ≤2 ms p95, group fan-out 128, key backup/restore, device recovery, organizer p95 | perf/CI + FSCP | **Проработано:** [`fscp-perf-protocol.md`](fscp-perf-protocol.md) — сценарии, фикстуры, профили, протокол p50/p95/p99, TS baseline | отчёт с commit/profile + вердикт в `p2-f2-parity-review.md` |
| 4 | Security sign-off P2-S1 (contracts/epoch), P2-S3 (BFF/session/CSRF/CSP), P2-F (crypto/FSM parity) | security reviewer + FSCP + web | **Проработано:** [`p2-security-signoff.md`](p2-security-signoff.md) — evidence matrix, 8 открытых вопросов с предлагаемой позицией, таблица подписей | подписи с owner/date |
| 5 | Pre-existing `security-audit` red: Web 5 vulns (1 critical Next.js), Gov 1 critical; fix `next@16.4.6` вне текущего диапазона | web + security (P0-D6 SLA) | **Закрыто 2026-11-17:** `next@16.4.6` в Web/Gov; `npm audit --omit=dev` → 0/0; typecheck/test 154/68, lint 0 errors | [`nextjs-remediation.md`](nextjs-remediation.md) §5; production-граф чист |

## 4. Что делать после закрытия блокеров

1. Перепрогнать `cargo deny check`, полный §0-гейт и `p2-f2-parity-review.md` §5.
2. Записать в `## Execution log` строку `P2 exit — <date> — green` с commit hash.
3. Разрешить `W2c1a` (code SoT cutover) и перейти к P3: `P3-1` (transport) и `P3-3` (code SoT + shadow) стартуют параллельно; `P3-2` после `P3-1`; `P3-4` после `P3-3`/`P3-1`/`P3-2`/`P3-7`.
4. Transport-тесты (blocker 2) закрыты в P3-2 (`flora-client-fscp`, 2026-11-19); perf — до `P3-G`/`W2c1a` exit.

## 5. Ограничения

- P2 не объявляется закрытым «по большинству гейтов»: `cargo deny` и security sign-off — жёсткие критерии.
- `documents/test-vectors/**` и `artifacts/contract-fixtures/**` не редактируются вручную; заморозка — [`p2-f2-parity-review.md`](p2-f2-parity-review.md) §3.
- Advisories обновляются из сети: зелёный `cargo deny` на P1-baseline был снят на более старом advisory DB; текущий прогон видит `RUSTSEC-2026-0543`.
