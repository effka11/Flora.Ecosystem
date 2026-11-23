# FSCP performance protocol — crypto/ratchet, group fan-out, backup/restore, organizer

**Статус:** рабочий протокол замеров (не отчёт). Owner: perf/CI + FSCP. Источник чисел — [`budgets.md`](../perf/budgets.md) строки 53 и 64.
**Зачем:** P2 exit требует crypto/FSCP perf budgets; текущие числа не измерены. Протокол фиксирует сценарии, фикстуры, профили и приёмку до запуска.

## 1. Бюджеты (из `budgets.md`)

| Метрика | Профиль | Цель |
| --- | --- | --- |
| Client crypto ops / ratchet step | `web-mobile-low-end`, `mobile-ref` | без регрессии > 10% vs TS baseline; ratchet ≤ 2 ms p95 mid-tier |
| FSCP group fan-out 128 / key backup/restore / device recovery / organizer | `web-mobile-low-end`, `mobile-ref`, `server-ref` | p95 ≤ TS baseline × 1.10; load fixture + vectors |

Правило: число без профиля — не гейт; baseline фиксируется первым измерением на том же профиле/устройстве.

## 2. Сценарии и фикстуры

| Сценарий | Фикстура | Что измеряется |
| --- | --- | --- |
| Crypto ops | 1000 операций: X25519 scalarmult, Ed25519 sign/verify, XChaCha20-Poly1305 seal/open, HKDF derive | total/p50/p95/p99; сравнение с TS на том же устройстве |
| Ratchet step | фиксированный transcript: N=1000 шагов ratchet (без I/O) | p95 шага; absolute ≤ 2 ms (mid-tier) |
| Group fan-out 128 | группа 128 участников, один payload, 128 RKE | build+encrypt+decrypt self-copy; p95 |
| Key backup/restore | `keyBackup` фикстура: create+decrypt с Argon2id параметрами из SoT | p95 create / p95 restore; KDF отдельно |
| Device recovery | D2D envelope с 64 epochs | build/open p95 |
| Organizer | state с 256 entities, flags | build/decrypt/normalize p95 |

Фикстуры — детерминированные входы (ключи/ids из test vectors или fixed seed); никаких случайных размеров между прогонами.

## 3. Профили и протокол

- Профили: `web-mobile-low-end` (Pixel 4a/6a, 4× CPU throttle), `mobile-ref` (Pixel 6a/7a, iPhone 12/13), `server-ref` (2 vCPU/4 GB).
- Warmup 5 прогонов; measurement 30; отчёт p50/p95/p99.
- Один и тот же commit/build flags/OS/браузер/устройство для TS и Rust прогонов.
- TS baseline: `products/fscp/ts` на том же профиле, тот же сценарий/фикстура; фиксировать версию Node/libsodium.
- Rust harness: `fscp-client` benches (критерий — `criterion` или собственный `Instant`-харнесс без I/O); сборка release; один процесс на сценарий; прогрев отдельно.
- Отчёт: JSON + Markdown с hash, профилем, throttling, p50/p95/p99, baseline-значением, вердиктом `≤ baseline × 1.10`.

## 4. Приёмка

- Ratchet step p95 ≤ 2 ms (mid-tier) и ≤ TS baseline × 1.10.
- Crypto ops и все fan-out/backup/restore/device-recovery/organizer сценарии: p95 ≤ TS baseline × 1.10.
- Провал → capped remediation (≤2 цикла) по ADR-20; молчаливое повышение бюджета запрещено.
- Отчёт приложен к `p2_f2_parity_review.md` (residual registry) и `implementation_plan.md` Execution log.

## 5. Ограничения

- Замеры на device-lab/CI-профилях — human/CI-only; локальный loopback не заменяет `web-mobile-low-end`/`mobile-ref`.
- `server-ref` для group fan-out/organizer допустим только для серверных частей; клиентские шаги — на mobile-профилях.
- Числа не выдумываются: до измерения в документах стоит `not measured`.
