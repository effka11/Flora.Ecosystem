# FSCP performance report — P2 exit measurements

**Статус:** измерено (локальная эталонная запись). Owner: perf/CI + FSCP.
**Протокол:** [`fscp_perf_protocol.md`](fscp_perf_protocol.md). **Бюджеты:** [`budgets.md`](../perf/budgets.md) (строки 53, 64).

> ⚠️ **Это локальные reference-числа.** Профили `web-mobile-low-end` и `mobile-ref` **не измерялись** — они остаются human/CI-only на device-lab (протокол §5). `server-ref` для серверных частей также не измерялся. Ни одна цифра ниже не является гейтом этих профилей.
>
> Все числа получены командами, приведёнными дословно; сырой вывод вставлен без правок.

## 1. Окружение

| Параметр | Значение |
| --- | --- |
| Commit | `da77bc25c16277ffdb155d37a5cf5600d9459239` |
| OS / arch | windows / x86_64 |
| CPU | Intel64 Family 6 Model 183 Stepping 1, GenuineIntel (Raptor Lake laptop) |
| Rust | rustc 1.97.0 (2d8144b78 2026-07-07), cargo 1.97.0 |
| Rust profile | `bench` (optimized; `[profile.release]` `lto = "thin"`, `codegen-units = 1`) |
| Node | v20.19.4 |
| libsodium (TS) | `libsodium-wrappers-sumo` 0.8.4 |
| vitest | 3.2.6 |
| `@noble/hashes` | 2.2.0 |
| Throttling | нет программного throttle (в отличие от профилей §3) |

Профиль замера: **`desktop-local`** (машина разработчика). В терминах протокола §3 это не `web-mobile-low-end`, не `mobile-ref` и не `server-ref`.

## 2. Что измерялось

Сценарии — ровно перечень протокола §2. Все измерения идут через публичный API ядра `fscp-client` / `fscp-crypto` (Rust) и `@flora/fscp` (TS); wire, векторы и крипто не менялись.

| Сценарий | Фикстура | Источник числа |
| --- | --- | --- |
| `crypto.x25519_scalarmult` | 1000 `scalarmult` на итерацию, фиксированные ключи | §4 (gate) / §5 |
| `crypto.ed25519_sign` | 1000 `sign_detached`, фиксированный ключ и сообщение | §4 / §5 |
| `crypto.ed25519_verify` | 1000 `verify_detached` | §4 / §5 |
| `crypto.xchacha20poly1305_seal` | 1000 seal (256 B plaintext, фиксированные key/nonce/aad) | §4 / §5 |
| `crypto.xchacha20poly1305_open` | 1000 open | §4 / §5 |
| `crypto.hkdf_derive` | 1000 HKDF-SHA-256 expand (`rke::derive_wrap_key`), фиксированный shared secret | §4 / §5 |
| `ratchet.step` | N=1000 шагов, фиксированный transcript, без I/O | §4 / §5 |
| `group.fan_out_128` | 128 участников (sender + 127), build+encrypt+decrypt self-copy | §4 / §5 |
| `key_backup.create` | `keyBackup` фикстура, Argon2id из SoT (64 MiB, 3 прохода) | §4 / §5 |
| `key_backup.restore` | тот же payload, decrypt | §4 / §5 |
| `key_backup.kdf_argon2id` | `crypto_pwhash` отдельно (Argon2id13, 64 MiB, 3 прохода) | §4 / §5 |
| `device_recovery.build` | D2D envelope, 64 epoch (потолок ядра) | §4 / §5 |
| `device_recovery.open` | verify + unwrap + validate 64-epoch payload | §4 / §5 |
| `organizer.build` | state на потолке сущностей ядра (см. §3.2) | §4 / §5 |
| `organizer.decrypt` | тот же state, decrypt + normalize | §4 / §5 |

### 2.1. Детерминизм

Фикстуры детерминированы: RNG — простой байтовый счётчик (`sequence_random`), ключи/сообщения/соли фиксированы, размеры между прогонами не меняются. В измеряемом Rust-коде нет логики, зависящей от wall-clock. TS-бейзлайн использует SoT as-is; `buildFscpGroupWireEnvelope`/`buildFscpOrganizerWireEnvelope` берут `createdAt`/`updatedAt` из `new Date()` — эта остановка входит в измеряемый путь TS (SoT заморожен, править нельзя), но не влияет на стоимость (один `toISOString`, ≪ µs).

## 3. Два отклонения от текста протокола (сообщены, не замаскированы)

### 3.1. Ratchet step — в FSCP v1 нет ratchet

FSCP v1 не содержит Double Ratchet (открытая известная проблема [`fscp-no-ratchet`](../known/security.md); ADR-05, ADR-21). Поэтому «шаг ratchet» в этом отчёте — это **шаг вывода ключа на сообщение, который v1 реально выполняет**: один X25519 `scalarmult` + один HKDF-SHA-256 expand (`rke::derive_wrap_key`), сцепленный по фиксированному transcript в N=1000 шагов, только через публичный API ядра. Это не машина состояний ratchet — её в v1 нет.

### 3.2. Organizer — 64 сущности, не 256

`FSCP_ORGANIZER_MAX_ENTITIES = 64` (совпадает в Rust и TS). Билдер **отклоняет** больше 64 (`TooManyEntities`), нормализатор **усекает** до 64. «256 entities» из протокола §2 в v1 не представимы, поэтому organizer-фикстура = **потолок ядра 64** (максимальный допустимый размер). Замеры на 256 были бы замерами несуществующего состояния.

## 4. Команды

```sh
# Rust — гейт (все сценарии в одном процессе; вывод §4)
cargo bench -p flora-client-fscp --bench fscp_perf

# Rust — измерение по протоколу §3 (один процесс на сценарий; вывод §5)
cargo bench -p flora-client-fscp --bench fscp_perf -- crypto.x25519_scalarmult
cargo bench -p flora-client-fscp --bench fscp_perf -- crypto.ed25519_sign
cargo bench -p flora-client-fscp --bench fscp_perf -- crypto.ed25519_verify
cargo bench -p flora-client-fscp --bench fscp_perf -- crypto.xchacha20poly1305_seal
cargo bench -p flora-client-fscp --bench fscp_perf -- crypto.xchacha20poly1305_open
cargo bench -p flora-client-fscp --bench fscp_perf -- crypto.hkdf_derive
cargo bench -p flora-client-fscp --bench fscp_perf -- ratchet.step
cargo bench -p flora-client-fscp --bench fscp_perf -- group.fan_out_128
cargo bench -p flora-client-fscp --bench fscp_perf -- key_backup.create
cargo bench -p flora-client-fscp --bench fscp_perf -- key_backup.restore
cargo bench -p flora-client-fscp --bench fscp_perf -- key_backup.kdf_argon2id
cargo bench -p flora-client-fscp --bench fscp_perf -- device_recovery.build
cargo bench -p flora-client-fscp --bench fscp_perf -- device_recovery.open
cargo bench -p flora-client-fscp --bench fscp_perf -- organizer.build
cargo bench -p flora-client-fscp --bench fscp_perf -- organizer.decrypt

# TS baseline
npx vitest bench --config products/fscp/ts/vitest.config.ts
```

Харнесс: [`products/flora_client/crates/flora_client_fscp/benches/fscp_perf.rs`](../../products/flora_client/crates/flora_client_fscp/benches/fscp_perf.rs) (`harness = false`, `std::time::Instant`).
TS-бейзлайн: [`products/fscp/ts/src/fscp_perf.bench.ts`](../../products/fscp/ts/src/fscp_perf.bench.ts).

## 5. Гейт-прогон (один процесс) — сырой вывод

`cargo bench -p flora-client-fscp --bench fscp_perf`:

```text
    Finished `bench` profile [optimized] target(s) in 0.13s
     Running benches\fscp_perf.rs (target\release\deps\fscp_perf-70f640ce09ed40e2.exe)
fscp_perf — FSCP P2 exit performance harness
os=windows arch=x86_64 cpu=Intel64 Family 6 Model 183 Stepping 1, GenuineIntel
warmup=5 iterations, measure=30 iterations, unit=ms

scenario                               p50_ms     p95_ms     p99_ms    count
crypto.x25519_scalarmult              28.2846    28.7845    30.2137       30
  ↳ per-op (1000)                      0.0279     0.0296     0.0384    30000
crypto.ed25519_sign                   11.4423    11.6892    11.8470       30
  ↳ per-op (1000)                      0.0113     0.0115     0.0152    30000
crypto.ed25519_verify                 32.0235    32.4499    32.7732       30
  ↳ per-op (1000)                      0.0315     0.0333     0.0429    30000
crypto.xchacha20poly1305_seal          1.1800     1.2101     1.2644       30
  ↳ per-op (1000)                      0.0011     0.0012     0.0012    30000
crypto.xchacha20poly1305_open          1.3229     1.5687     1.7907       30
  ↳ per-op (1000)                      0.0012     0.0013     0.0015    30000
crypto.hkdf_derive                     0.3464     0.3485     0.3497       30
  ↳ per-op (1000)                      0.0003     0.0004     0.0004    30000
ratchet.step                          28.6190    29.2370    29.2670       30
  ↳ per-op (1000)                      0.0281     0.0292     0.0389    30000
group.fan_out_128                      9.9900    10.1713    10.1955       30
key_backup.create                     75.2835    77.2342    77.2448       30
key_backup.restore                   152.5848   157.9807   158.2767       30
key_backup.kdf_argon2id              154.2097   156.2728   157.6585       30
device_recovery.build                  0.7342     0.7935     0.8446       30
device_recovery.open                   0.7040     0.7946     0.8091       30
organizer.build                        0.7415     0.7686     0.7886       30
organizer.decrypt                      0.6223     0.6623     0.6645       30
```

Сырой JSON этого же прогона (полностью):

```json
{
  "meta": {
    "os": "windows",
    "arch": "x86_64",
    "cpu": "Intel64 Family 6 Model 183 Stepping 1, GenuineIntel",
    "warmup_iterations": 5,
    "measure_iterations": 30,
    "unit": "ms",
    "crypto_ops_per_iteration": 1000,
    "ratchet_steps_per_iteration": 1000,
    "group_members": 128,
    "device_recovery_epochs": 64,
    "organizer_entities": 64
  },
  "scenarios": [
    {
      "scenario": "crypto.x25519_scalarmult",
      "iteration": { "count": 30, "min_ms": 27.7003, "p50_ms": 28.2846, "p95_ms": 28.7845, "p99_ms": 30.2137, "max_ms": 30.2137, "mean_ms": 28.3766 },
      "per_op": { "count": 30000, "min_ms": 0.0271, "p50_ms": 0.0279, "p95_ms": 0.0296, "p99_ms": 0.0384, "max_ms": 0.4926, "mean_ms": 0.0283 },
      "ops_per_iteration": 1000
    },
    {
      "scenario": "crypto.ed25519_sign",
      "iteration": { "count": 30, "min_ms": 11.2818, "p50_ms": 11.4423, "p95_ms": 11.6892, "p99_ms": 11.847, "max_ms": 11.847, "mean_ms": 11.4568 },
      "per_op": { "count": 30000, "min_ms": 0.011, "p50_ms": 0.0113, "p95_ms": 0.0115, "p99_ms": 0.0152, "max_ms": 0.3056, "mean_ms": 0.0114 },
      "ops_per_iteration": 1000
    },
    {
      "scenario": "crypto.ed25519_verify",
      "iteration": { "count": 30, "min_ms": 31.6527, "p50_ms": 32.0235, "p95_ms": 32.4499, "p99_ms": 32.7732, "max_ms": 32.7732, "mean_ms": 32.0537 },
      "per_op": { "count": 30000, "min_ms": 0.0312, "p50_ms": 0.0315, "p95_ms": 0.0333, "p99_ms": 0.0429, "max_ms": 0.4756, "mean_ms": 0.032 },
      "ops_per_iteration": 1000
    },
    {
      "scenario": "crypto.xchacha20poly1305_seal",
      "iteration": { "count": 30, "min_ms": 1.1771, "p50_ms": 1.18, "p95_ms": 1.2101, "p99_ms": 1.2644, "max_ms": 1.2644, "mean_ms": 1.1869 },
      "per_op": { "count": 30000, "min_ms": 0.0011, "p50_ms": 0.0011, "p95_ms": 0.0012, "p99_ms": 0.0012, "max_ms": 0.0222, "mean_ms": 0.0012 },
      "ops_per_iteration": 1000
    },
    {
      "scenario": "crypto.xchacha20poly1305_open",
      "iteration": { "count": 30, "min_ms": 1.3198, "p50_ms": 1.3229, "p95_ms": 1.5687, "p99_ms": 1.7907, "max_ms": 1.7907, "mean_ms": 1.3547 },
      "per_op": { "count": 30000, "min_ms": 0.0011, "p50_ms": 0.0012, "p95_ms": 0.0013, "p99_ms": 0.0015, "max_ms": 0.4428, "mean_ms": 0.0012 },
      "ops_per_iteration": 1000
    },
    {
      "scenario": "crypto.hkdf_derive",
      "iteration": { "count": 30, "min_ms": 0.3454, "p50_ms": 0.3464, "p95_ms": 0.3485, "p99_ms": 0.3497, "max_ms": 0.3497, "mean_ms": 0.3468 },
      "per_op": { "count": 30000, "min_ms": 0.0003, "p50_ms": 0.0003, "p95_ms": 0.0004, "p99_ms": 0.0004, "max_ms": 0.0031, "mean_ms": 0.0003 },
      "ops_per_iteration": 1000
    },
    {
      "scenario": "ratchet.step",
      "iteration": { "count": 30, "min_ms": 28.076, "p50_ms": 28.619, "p95_ms": 29.237, "p99_ms": 29.267, "max_ms": 29.267, "mean_ms": 28.6727 },
      "per_op": { "count": 30000, "min_ms": 0.0274, "p50_ms": 0.0281, "p95_ms": 0.0292, "p99_ms": 0.0389, "max_ms": 0.6505, "mean_ms": 0.0286 },
      "ops_per_iteration": 1000
    },
    {
      "scenario": "group.fan_out_128",
      "iteration": { "count": 30, "min_ms": 9.6352, "p50_ms": 9.99, "p95_ms": 10.1713, "p99_ms": 10.1955, "max_ms": 10.1955, "mean_ms": 9.9481 }
    },
    {
      "scenario": "key_backup.create",
      "iteration": { "count": 30, "min_ms": 73.6175, "p50_ms": 75.2835, "p95_ms": 77.2342, "p99_ms": 77.2448, "max_ms": 77.2448, "mean_ms": 75.3632 }
    },
    {
      "scenario": "key_backup.restore",
      "iteration": { "count": 30, "min_ms": 73.8564, "p50_ms": 152.5848, "p95_ms": 157.9807, "p99_ms": 158.2767, "max_ms": 158.2767, "mean_ms": 121.6989 }
    },
    {
      "scenario": "key_backup.kdf_argon2id",
      "iteration": { "count": 30, "min_ms": 152.8617, "p50_ms": 154.2097, "p95_ms": 156.2728, "p99_ms": 157.6585, "max_ms": 157.6585, "mean_ms": 154.4824 }
    },
    {
      "scenario": "device_recovery.build",
      "iteration": { "count": 30, "min_ms": 0.7079, "p50_ms": 0.7342, "p95_ms": 0.7935, "p99_ms": 0.8446, "max_ms": 0.8446, "mean_ms": 0.7423 }
    },
    {
      "scenario": "device_recovery.open",
      "iteration": { "count": 30, "min_ms": 0.6289, "p50_ms": 0.704, "p95_ms": 0.7946, "p99_ms": 0.8091, "max_ms": 0.8091, "mean_ms": 0.7067 }
    },
    {
      "scenario": "organizer.build",
      "iteration": { "count": 30, "min_ms": 0.6691, "p50_ms": 0.7415, "p95_ms": 0.7686, "p99_ms": 0.7886, "max_ms": 0.7886, "mean_ms": 0.7398 }
    },
    {
      "scenario": "organizer.decrypt",
      "iteration": { "count": 30, "min_ms": 0.5601, "p50_ms": 0.6223, "p95_ms": 0.6623, "p99_ms": 0.6645, "max_ms": 0.6645, "mean_ms": 0.617 }
    }
  ]
}
```

**Термический артефакт в одном процессе.** В гейт-прогоне `key_backup.restore` и `key_backup.kdf_argon2id` показывают ~154–158 ms против ~75 ms у `key_backup.create`: Argon2id на 64 MiB упирается в память, и ~10 с непрерывной работы троттлят ноутбук. Поэтому числа в §6–§8 взяты из прогонов **по одному процессу на сценарий** (протокол §3), где каждый сценарий стартует на непрогретом CPU: там create≈restore≈kdf≈75–79 ms. Вердикты (§9–§10) от этого не зависят — TS-бейзлайн для тех же сценариев ~208–234 ms.

## 6. Прогоны по одному процессу на сценарий (протокол §3) — сырые таблицы

```text
scenario                               p50_ms     p95_ms     p99_ms    count
crypto.x25519_scalarmult              28.2528    28.8999    29.0713       30
  ↳ per-op (1000)                      0.0277     0.0288     0.0385    30000

scenario                               p50_ms     p95_ms     p99_ms    count
crypto.ed25519_sign                   11.5202    11.7726    11.8484       30
  ↳ per-op (1000)                      0.0113     0.0115     0.0146    30000

scenario                               p50_ms     p95_ms     p99_ms    count
crypto.ed25519_verify                 30.6417    31.2246    31.6152       30
  ↳ per-op (1000)                      0.0299     0.0321     0.0430    30000

scenario                               p50_ms     p95_ms     p99_ms    count
crypto.xchacha20poly1305_seal          1.1795     1.3076     1.6386       30
  ↳ per-op (1000)                      0.0011     0.0012     0.0013    30000

scenario                               p50_ms     p95_ms     p99_ms    count
crypto.xchacha20poly1305_open          1.3206     1.3756     1.4378       30
  ↳ per-op (1000)                      0.0012     0.0012     0.0013    30000

scenario                               p50_ms     p95_ms     p99_ms    count
crypto.hkdf_derive                     0.3470     0.4064     0.4361       30
  ↳ per-op (1000)                      0.0003     0.0004     0.0004    30000

scenario                               p50_ms     p95_ms     p99_ms    count
ratchet.step                          28.9621    29.4730    30.1480       30
  ↳ per-op (1000)                      0.0283     0.0293     0.0418    30000

scenario                               p50_ms     p95_ms     p99_ms    count
group.fan_out_128                     10.0175    10.4608    11.3917       30

scenario                               p50_ms     p95_ms     p99_ms    count
key_backup.create                     76.1102    77.4105    77.9146       30

scenario                               p50_ms     p95_ms     p99_ms    count
key_backup.restore                    75.8267    77.2690    77.5072       30

scenario                               p50_ms     p95_ms     p99_ms    count
key_backup.kdf_argon2id               76.8413    79.1070    79.2019       30

scenario                               p50_ms     p95_ms     p99_ms    count
device_recovery.build                  0.3108     0.3762     0.4040       30

scenario                               p50_ms     p95_ms     p99_ms    count
device_recovery.open                   0.3368     0.4789     0.6458       30

scenario                               p50_ms     p95_ms     p99_ms    count
organizer.build                        0.3206     0.3563     0.3572       30

scenario                               p50_ms     p95_ms     p99_ms    count
organizer.decrypt                      0.3592     0.5267     0.7649       30
```

## 7. Rust — числа (мс)

Крипто-операции и ratchet: `per-op` за одну операцию (агрегация 30 000 замеров); остальные — на итерацию (30 замеров). Столбец «iteration p95» — стоимость полного сценария (1000 ops, 1000 ratchet-шагов, 128-участник fan-out, create/restore, 64-epoch D2D, 64-entity organizer).

| Сценарий | per-op p50 | per-op p95 | per-op p99 | iteration p50 | iteration p95 | iteration p99 |
| --- | --- | --- | --- | --- | --- | --- |
| `crypto.x25519_scalarmult` | 0.0277 | 0.0288 | 0.0385 | 28.2528 | 28.8999 | 29.0713 |
| `crypto.ed25519_sign` | 0.0113 | 0.0115 | 0.0146 | 11.5202 | 11.7726 | 11.8484 |
| `crypto.ed25519_verify` | 0.0299 | 0.0321 | 0.0430 | 30.6417 | 31.2246 | 31.6152 |
| `crypto.xchacha20poly1305_seal` | 0.0011 | 0.0012 | 0.0013 | 1.1795 | 1.3076 | 1.6386 |
| `crypto.xchacha20poly1305_open` | 0.0012 | 0.0012 | 0.0013 | 1.3206 | 1.3756 | 1.4378 |
| `crypto.hkdf_derive` | 0.0003 | 0.0004 | 0.0004 | 0.3470 | 0.4064 | 0.4361 |
| `ratchet.step` | 0.0283 | 0.0293 | 0.0418 | 28.9621 | 29.4730 | 30.1480 |
| `group.fan_out_128` | — | — | — | 10.0175 | 10.4608 | 11.3917 |
| `key_backup.create` | — | — | — | 76.1102 | 77.4105 | 77.9146 |
| `key_backup.restore` | — | — | — | 75.8267 | 77.2690 | 77.5072 |
| `key_backup.kdf_argon2id` | — | — | — | 76.8413 | 79.1070 | 79.2019 |
| `device_recovery.build` | — | — | — | 0.3108 | 0.3762 | 0.4040 |
| `device_recovery.open` | — | — | — | 0.3368 | 0.4789 | 0.6458 |
| `organizer.build` | — | — | — | 0.3206 | 0.3563 | 0.3572 |
| `organizer.decrypt` | — | — | — | 0.3592 | 0.5267 | 0.7649 |

## 8. TS baseline — сырой вывод

`npx vitest bench --config products/fscp/ts/vitest.config.ts` (stdout из `beforeAll`; vitest-сводка по placeholder-bench опущена):

```json
{
  "meta": {
    "runtime": "typescript @flora/fscp (libsodium-wrappers-sumo)",
    "node": "v20.19.4",
    "warmupIterations": 5,
    "measureIterations": 30,
    "unit": "ms",
    "cryptoOpsPerIteration": 1000,
    "ratchetStepsPerIteration": 1000,
    "groupMembers": 128,
    "deviceRecoveryEpochs": 64,
    "organizerEntities": 64,
    "note": "FSCP v1 has no ratchet; 'ratchet step' is the per-message RKE derivation (X25519 + HKDF-SHA-256), as in the Rust harness.",
    "generatedAt": "2026-11-21T08:55:54.838Z"
  },
  "scenarios": [
    { "scenario": "crypto.x25519_scalarmult",
      "iteration": { "count": 30, "minMs": 58.2359, "p50Ms": 59.2926, "p95Ms": 60.2821, "p99Ms": 60.7892, "maxMs": 60.7892, "meanMs": 59.3558 },
      "perOp": { "count": 30000, "minMs": 0.0566, "p50Ms": 0.0579, "p95Ms": 0.0649, "p99Ms": 0.0798, "maxMs": 0.4986, "meanMs": 0.0592 }, "opsPerIteration": 1000 },
    { "scenario": "crypto.ed25519_sign",
      "iteration": { "count": 30, "minMs": 25.7798, "p50Ms": 26.1633, "p95Ms": 26.7248, "p99Ms": 26.9793, "maxMs": 26.9793, "meanMs": 26.271 },
      "perOp": { "count": 30000, "minMs": 0.0249, "p50Ms": 0.0256, "p95Ms": 0.0274, "p99Ms": 0.0351, "maxMs": 0.4698, "meanMs": 0.0262 }, "opsPerIteration": 1000 },
    { "scenario": "crypto.ed25519_verify",
      "iteration": { "count": 30, "minMs": 67.0344, "p50Ms": 68.8524, "p95Ms": 70.25, "p99Ms": 73.0847, "maxMs": 73.0847, "meanMs": 68.7812 },
      "perOp": { "count": 30000, "minMs": 0.0656, "p50Ms": 0.067, "p95Ms": 0.0756, "p99Ms": 0.0967, "maxMs": 0.533, "meanMs": 0.0686 }, "opsPerIteration": 1000 },
    { "scenario": "crypto.xchacha20poly1305_seal",
      "iteration": { "count": 30, "minMs": 1.4299, "p50Ms": 1.5551, "p95Ms": 1.8898, "p99Ms": 1.9085, "maxMs": 1.9085, "meanMs": 1.5829 },
      "perOp": { "count": 30000, "minMs": 0.0012, "p50Ms": 0.0014, "p95Ms": 0.0015, "p99Ms": 0.0028, "maxMs": 0.3205, "meanMs": 0.0015 }, "opsPerIteration": 1000 },
    { "scenario": "crypto.xchacha20poly1305_open",
      "iteration": { "count": 30, "minMs": 1.42, "p50Ms": 1.5187, "p95Ms": 1.8321, "p99Ms": 1.8935, "maxMs": 1.8935, "meanMs": 1.572 },
      "perOp": { "count": 30000, "minMs": 0.0012, "p50Ms": 0.0014, "p95Ms": 0.0015, "p99Ms": 0.0027, "maxMs": 0.3717, "meanMs": 0.0015 }, "opsPerIteration": 1000 },
    { "scenario": "crypto.hkdf_derive",
      "iteration": { "count": 30, "minMs": 7.0455, "p50Ms": 7.2691, "p95Ms": 8.549, "p99Ms": 9.0312, "maxMs": 9.0312, "meanMs": 7.3662 },
      "perOp": { "count": 30000, "minMs": 0.0065, "p50Ms": 0.0068, "p95Ms": 0.0075, "p99Ms": 0.0126, "maxMs": 0.4481, "meanMs": 0.0072 }, "opsPerIteration": 1000 },
    { "scenario": "ratchet.step",
      "iteration": { "count": 30, "minMs": 65.312, "p50Ms": 66.7695, "p95Ms": 128.1577, "p99Ms": 128.9545, "maxMs": 128.9545, "meanMs": 78.3181 },
      "perOp": { "count": 30000, "minMs": 0.0636, "p50Ms": 0.0652, "p95Ms": 0.107, "p99Ms": 0.1532, "maxMs": 2.4754, "meanMs": 0.0782 }, "opsPerIteration": 1000 },
    { "scenario": "group.fan_out_128",
      "iteration": { "count": 30, "minMs": 72.9238, "p50Ms": 86.6161, "p95Ms": 102.0406, "p99Ms": 105.682, "maxMs": 105.682, "meanMs": 86.9803 } },
    { "scenario": "key_backup.create",
      "iteration": { "count": 30, "minMs": 171.7982, "p50Ms": 187.7823, "p95Ms": 210.8795, "p99Ms": 211.5557, "maxMs": 211.5557, "meanMs": 188.8937 } },
    { "scenario": "key_backup.restore",
      "iteration": { "count": 30, "minMs": 180.247, "p50Ms": 198.3385, "p95Ms": 207.9325, "p99Ms": 218.7525, "maxMs": 218.7525, "meanMs": 196.4839 } },
    { "scenario": "key_backup.kdf_argon2id",
      "iteration": { "count": 30, "minMs": 160.9221, "p50Ms": 185.9567, "p95Ms": 233.8962, "p99Ms": 249.3728, "maxMs": 249.3728, "meanMs": 191.9495 } },
    { "scenario": "device_recovery.build",
      "iteration": { "count": 30, "minMs": 1.4765, "p50Ms": 2.3625, "p95Ms": 4.4242, "p99Ms": 6.5681, "maxMs": 6.5681, "meanMs": 2.5835 } },
    { "scenario": "device_recovery.open",
      "iteration": { "count": 30, "minMs": 0.7488, "p50Ms": 0.8541, "p95Ms": 1.7635, "p99Ms": 1.8993, "maxMs": 1.8993, "meanMs": 1.0634 } },
    { "scenario": "organizer.build",
      "iteration": { "count": 30, "minMs": 1.5008, "p50Ms": 2.334, "p95Ms": 3.1685, "p99Ms": 3.4732, "maxMs": 3.4732, "meanMs": 2.2746 } },
    { "scenario": "organizer.decrypt",
      "iteration": { "count": 30, "minMs": 0.7082, "p50Ms": 1.1612, "p95Ms": 1.7778, "p99Ms": 1.8948, "maxMs": 1.8948, "meanMs": 1.1717 } }
  ]
}
```

Сводка vitest того же прогона (`✓ src/fscp_perf.bench.ts 32506ms`).

## 9. Относительный гейт: Rust p95 ≤ TS baseline × 1.10 (локально, тот же commit/машина)

Для крипто-операций и ratchet сравнивается `per-op` p95 (одна операция), для остальных — `iteration` p95 (полный сценарий). Обе стороны — p95 при warmup 5 / measure 30.

| Сценарий | Rust p95 | TS p95 | TS × 1.10 | Rust/TS | Вердикт |
| --- | --- | --- | --- | --- | --- |
| `crypto.x25519_scalarmult` | 0.0288 | 0.0649 | 0.0714 | 0.44 | PASS |
| `crypto.ed25519_sign` | 0.0115 | 0.0274 | 0.0301 | 0.42 | PASS |
| `crypto.ed25519_verify` | 0.0321 | 0.0756 | 0.0832 | 0.42 | PASS |
| `crypto.xchacha20poly1305_seal` | 0.0012 | 0.0015 | 0.0017 | 0.80 | PASS |
| `crypto.xchacha20poly1305_open` | 0.0012 | 0.0015 | 0.0017 | 0.80 | PASS |
| `crypto.hkdf_derive` | 0.0004 | 0.0075 | 0.0083 | 0.05 | PASS |
| `ratchet.step` | 0.0293 | 0.1070 | 0.1177 | 0.27 | PASS |
| `group.fan_out_128` | 10.4608 | 102.0406 | 112.2447 | 0.10 | PASS |
| `key_backup.create` | 77.4105 | 210.8795 | 231.9675 | 0.37 | PASS |
| `key_backup.restore` | 77.2690 | 207.9325 | 228.7258 | 0.37 | PASS |
| `key_backup.kdf_argon2id` | 79.1070 | 233.8962 | 257.2858 | 0.34 | PASS |
| `device_recovery.build` | 0.3762 | 4.4242 | 4.8666 | 0.09 | PASS |
| `device_recovery.open` | 0.4789 | 1.7635 | 1.9399 | 0.27 | PASS |
| `organizer.build` | 0.3563 | 3.1685 | 3.4854 | 0.11 | PASS |
| `organizer.decrypt` | 0.5267 | 1.7778 | 1.9556 | 0.30 | PASS |

Все 15 сценариев на этой машине проходят относительный гейт с запасом (Rust/TS от 0.05 до 0.80). Разница ~2× у seal/open — единственные сценарии, где TS-реализация (libsodium WASM) близка к Rust.

## 10. Вердикты по бюджетам ([`budgets.md`](../perf/budgets.md))

| Строка бюджета | Абсолютный | Относительный (локально) | Профиль |
| --- | --- | --- | --- |
| 53 — Client crypto ops / ratchet step (`web-mobile-low-end`, `mobile-ref`): «без регрессии > 10% vs TS; ratchet ≤ 2 ms p95 mid-tier» | **ratchet `per-op` p95 = 0.0293 ms ≤ 2 ms → PASS** | **PASS** — все 6 крипто-операций и `ratchet.step` ≤ TS × 1.10 (max Rust/TS = 0.80) | **NOT MEASURED** — `web-mobile-low-end` / `mobile-ref` human/CI-only (§5) |
| 64 — FSCP group fan-out 128 / key backup-restore / device recovery / organizer (`web-mobile-low-end`, `mobile-ref`, `server-ref`): «p95 ≤ TS baseline × 1.10» | н/п (гейт относительный) | **PASS** — все 8 сценариев ≤ TS × 1.10 (Rust/TS 0.09–0.37) | **NOT MEASURED** — профильные строки human/CI-only (§5); `server-ref` серверных частей не запускался |

Формально по протоколу §4 требование относительного гейта — «p95 ≤ TS baseline × 1.10». TS baseline **существует и прогнан** (§8), поэтому относительный гейт **вычислен** и **пройден** на профиле `desktop-local`. Профильно-помеченные бюджеты (`web-mobile-low-end`, `mobile-ref`, `server-ref`) остаются **не измеренными**: §5 запрещает заменять device-lab/CI-профиль локальным loopback.

Провал по бюджету → capped remediation (≤2 цикла) по ADR-20 — **не требуется**: провалов нет.

## 11. Что не измерено и почему

- **Профили `web-mobile-low-end` / `mobile-ref` / `server-ref`** — human/CI-only (протокол §5). Локальный замер их не заменяет. Строки 53 и 64 в профильном смысле остаются открытыми.
- **Реальный Double Ratchet** — в FSCP v1 отсутствует ([`fscp-no-ratchet`](../known/security.md)). Измерен шаг per-message KDF v1 (§3.1), а не ratchet-машина.
- **Organizer на 256 сущностях** — не представим: потолок ядра 64 (§3.2).
- **Argon2id при длительной нагрузке** — числа create/restore/kdf чувствительны к троттлингу (в §5 видно ~2×). §6 берёт по одному процессу на сценарий; стабильный профильный замер KDF должен идти на device-lab с зафиксированным throttle.
- **Мобильные крипто-бэкенды** (react-native-libsodium, noble-vs-sodium на mobile) не входят в этот прогон.

## 12. Воспроизведение

```sh
cargo bench -p flora-client-fscp --bench fscp_perf                     # гейт, все сценарии
cargo bench -p flora-client-fscp --bench fscp_perf -- ratchet.step     # один сценарий (§3)
npx vitest bench --config products/fscp/ts/vitest.config.ts            # TS baseline
```

Гейты, прогнанные вместе с измерениями: `cargo fmt --all --check` (чисто), `cargo clippy -p flora-client-fscp --all-targets -- -D warnings` (чисто), `cargo test -p flora-client-fscp` (110 passed; bench-таргет тестов не добавляет), `node tools/doc_lint.mjs` (0 broken links / 0 numeric TTL / 0 cross-doc).
