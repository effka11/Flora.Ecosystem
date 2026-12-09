# FCS2-G1 readiness — host-side audit (2026-12-06)

Status: **host-side gates green** on the current working tree (HEAD `5051dc96` plus the
uncommitted waves 61a/61b/62a/62b and this audit's fixes). `FCS2-G1` is **not closed**: its
remaining evidence is environment-gated (Android/iOS FFI cross-build, PostgreSQL suites, browser
E2E) and `5b-mobile` waits for the `P7-4b` device gate. This document records exactly what was run,
what failed before the audit and why, and what is deliberately not claimed.

## 1. Gate matrix

| Gate | Command | Result |
| --- | --- | --- |
| fmt | `cargo fmt --all --check` | pass |
| workspace tests, default profile | `cargo test --workspace` | 3076 passed / 0 failed / 7 ignored (272 binaries) |
| workspace tests, `fcs2` profile | `cargo test --workspace --features fcs2` | 3770 passed / 0 failed / 7 ignored (272 binaries) |
| clippy, default profile | `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| clippy, `fcs2` profile | `cargo clippy --workspace --all-targets --features fcs2 -- -D warnings` | pass |
| advisories/bans/licenses/sources | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| architecture | `pwsh ./tools/validate_architecture_rust.ps1` | `Rust architecture validation passed (79 crates).` |
| FSCP purity | `node tools/check_fscp_purity.mjs` | 3 crates, 132 files, 0 violations |
| feature map | `node tools/check_client_web_features.mjs` | exact 5 features, 4 host + 4 wasm profiles; `core` links no FSCP crate and no `[native-session]`; `fcs2` wasm build ok (101 crates) |
| feature-map self-test | `node tools/check_client_web_features.mjs --self-test` | 12 cases passed |
| harness self-test | `python tools/fscp_harness/self_test.py` | `{"status": "ok", "checks": 292}` |
| node checks | `node tools/check_path_names.mjs`, `node tools/doc_lint.mjs`, `node tools/check_chat_fscp_absence.mjs` (+ self-test), `node tools/ts_allowlist.mjs --check` | paths 3412/0; doc-lint 149/0; chat-fscp 0 violations + 17/17; ts-allowlist 5/5 |
| JS/TS workspace | `npm run typecheck`, `npm run lint`, `npm run test`, `npm run ci` | all green; full `npm run ci` green |

Ignored tests are the env-gated PostgreSQL suites (`FLORA_FCS2_PG`/`FLORA_DEVICE_PG`/
`FLORA_FRANKING_PG`) and their row is a local skip, not a pass; CI runs the messaging and organizer
suites with `FLORA_FCS2_PG=1`.

## 2. Pre-existing reds found and fixed by the audit

1. **`fcs2_4b_evidence` read a deleted file.** `emit_frank_tag_stays_off_in_production_callers`
   opened `apps/web/lib/fscp/envelope.ts`, removed by the P6-3a TS-crypto removal waves; the test
   failed at HEAD in the **default** profile (the earlier per-crate gates never ran this test).
   Fixed by scanning the remaining TypeScript builder `products/fscp/ts/src/envelope.ts` with the
   same assertions (explicit flag, emission only on the flag, no hard-enable). No assertion was
   weakened.
2. **`cargo deny` red on a yanked crate.** `pin-project-lite 0.2.17` (via
   `reactive_graph` → `leptos`) is yanked; `cargo deny` reported
   `error[yanked]`. Fixed with `cargo update -p pin-project-lite` → `0.2.19` (patch bump, one lock
   entry). Deny is green after the bump; both workspace test profiles were re-run on the new lock.
3. **Three `apps/mobile` vitest files were red at HEAD** — stale `vi.mock` paths left by the ADR-25
   snake_case rename: `@/lib/frcImageCacheExpo` → `@/lib/frc_image_cache_expo`,
   `@/stores/fscpStore` → `@/stores/fscp_store`, `@/stores/sessionStore` → `@/stores/session_store`.
   The stale paths let the real React Native modules load under node, producing Flow parse errors.
   After the fix: `apps/mobile` 113 files / 1199 tests green; root `npm run test` and `npm run ci`
   green.

## 3. Budgets

The served `fscp` artifact (`apps/web/public/flora-client/fscp/flora_client_web_bg.wasm`) is
unchanged by this audit; `fcs2_5a_evidence.md` §1 records the current served shape
2 889 525 B raw / 891 249 B gzip / 642 835 B brotli, under the `fscp` budget of ≤ 1.1 MB
compressed. A fresh local gzip/brotli measurement of the checked-in wasm reproduces the same raw
size and a compressed size within the recorded numbers (zlib level 9 vs the recorded command).

## 4. What this audit does not claim

- **No FFI cross-build.** Android (`cargo ndk`) and iOS (`lipo`/`-create-xcframework`) builds need
  NDK/Xcode, absent in this environment; the two scripts fail with instructions. This is a required
  end-of-plan human/device step.
- **No PostgreSQL execution.** There is no local PostgreSQL listener and the Docker daemon is not
  running; the env-gated suites skip locally. CI remains the execution point.
- **No browser E2E.** The web stack needs PostgreSQL + the API + the Next dev server; without them
  the `/messages` gate and the account-recovery wizard are covered only by unit and static-render
  tests. The single interactive evidence for the v2 handle remains the 2026-12-05 Chromium run.
- **No device evidence.** Mobile UI (`5b-mobile`) and `P7-4b` need devices; `FCS2-G1` closes only
  after those and the FFI cross-build are green.

## 5. Path to G1

1. Run the FFI cross-build scripts on a machine with Android NDK and Xcode; record the artifacts.
2. Run the PostgreSQL suites (`FLORA_FCS2_PG=1`, organizer suite, device-registry and franking
   suites) against a real database.
3. Drive the browser cutover journey (gate → step-up or recovery → bootstrap → reload) on a local
   stack; this closes the `FCS2-5a` E2E residual.
4. `5b-mobile` after `P7-4b`, then `FCS2-6` consolidated vectors and `FCS2-7a`.

## 6. Android FFI cross-build — 2026-12-09

- **Команда:** `ANDROID_NDK_HOME=<NDK 27.1.12297006> pwsh -NoProfile -File scripts/build_fscp_mobile_android.ps1`.
- **Инструменты:** `cargo-ndk 4.1.2`, Android NDK `27.1.12297006`.
- **Результат:** pass; `fscp-mobile-ffi` release собран для `arm64-v8a` (815 KB), `armeabi-v7a` (614 KB), `x86_64` (875 KB) под `apps/mobile/modules/flora_secure_push/android/src/main/jniLibs/`.
- **Осталось:** iOS half (`scripts/build_fscp_mobile_ios.sh` — macOS/Xcode), PostgreSQL-наборы, browser journey, `5b-mobile` после `P7-4b`. `FCS2-G1` не закрыт.

## 7. Device run — 2026-12-09 (Samsung SM-S931B)

- **Стенд:** PostgreSQL `:55432`, `flora-api` `:5290` с `--features fcs2`, Metro `:8081`, adb reverse для 8081/5290; вход пользователя выполнен на устройстве.
- **Подтверждено:** лента и список чатов грузятся пустыми состояниями; модалка восстановления ключей открывается; нижние табы и все кликабельные узлы треда имеют accessible name; TalkBack биндится, tutorial закрыт, обход треда свайпами выполнен; crash-free (нет FATAL/ANR).
- **Найден blocker `5b-mobile`:** UI треда отправляет legacy-wire (`buildBlocksMessageWire`), а сервер с `fcs2` принимает только `fscp2:`: `POST /messages` → 400 `messaging.e2e.wire.unsupported_suite`. `createV2TextSendMessage` есть, но не подключён к экрану/стору. Receive-путь v2 также не подключён.
- **Найден дефект default-профиля:** `GET /api/messaging/e2e/key-backup` → 500, потому что v1-
  таблица `flora_core.user_e2e_key_backups` отсутствует в текущих миграциях. Local run должен
  использовать `--features fcs2` (`local/run_api_fcs2.ps1`).
- **PostgreSQL suites (2026-12-09, local PG 17.9):** `flora-messaging --features fcs2 --test fscp_v2_pg` — 6/8 pass; два red — pre-existing и не связаны с волнами: (1) сравнение `expiresAt` падает на Windows из-за 100-ns точности `OffsetDateTime` против micro-секунд PG; (2) `normal_rotation_cas_miss...` ожидает 0 idempotency-записей, хотя `create_epoch` genesis пишет одну. `flora-chat-organizer --features fcs2 --test organizer_v2_routes_pg` — 2/2 pass. Legacy-наборы `device_registry_pg` (0/4) и `franking_reports_pg` (2/7) падают на отсутствии v1-таблицы `flora_core.user_device_keys` в v2-only БД — эти наборы не входят в CI.
- **CI:** у `c9fbb650` нет запуска; последние CI-run'ы на других коммитах — `failure`. CI-зелёность не подтверждена.
- **Wiring 5b-mobile (waves 99–106, 2026-12-09):** mobile получил v2 runtime host, DM-send adapter, v2-wire guard, dispatch в экране треда с legacy-fallback, v2 text-send до v1-гейтов (v2-only composer), receive seam в хуке и фоновом прогреве, thread-receive адаптер с registry-backed sender facts, safety-state store и канонический текст ошибки. Mobile 1565/1565 (137 файлов); targeted v2 58/58 + 12/12. На устройстве (wave 100) dispatch исполнился, но вернул `unsupported` (active v2 bundle нет) и ушёл в legacy → тот же 400. Device send/receive остаётся blocked by ADR-27 (web bootstrap + approve + active bundle); web-тред теперь читает `fscp2:` с pin из wire (105b), browser E2E не выполнен.
- **Вывод:** Android FFI half G1 закрыт сборкой; organizer PG — зелёный; messaging PG — два
  pre-existing red. Device evidence для FCS-2 send/receive ждёт web-bootstrap и решения по
  ADR-27 (active bundle на mobile). Детали — [`p7_4b_device_evidence.md`](p7_4b_device_evidence.md) §6.
