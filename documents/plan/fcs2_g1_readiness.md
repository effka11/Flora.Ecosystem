# FCS2-G1 readiness: host-side audit (2026-12-11)

Status: **host-side gates green** on the current working tree. The tree is HEAD
`e3b3f3cc` (wave 137) plus the uncommitted wave 138 lane (mobile safety-number service,
`fcs2_5b_evidence.md` sync) and the wave 139 gate/documentation edits (including the
`Cargo.lock` deny bump). This audit covers waves 119–139; waves 119–137 are in HEAD,
wave 138 and the wave 139 edits are uncommitted. `FCS2-G1` is **not closed**: its
remaining evidence is environment-gated (iOS FFI cross-build, PostgreSQL suites, browser
cutover journey, CI) and `5b-mobile` waits for the `P7-4b` device gate. This document
records exactly what was run on 2026-12-11, what failed before the earlier audits and why,
and what is deliberately not claimed.

## 1. Gate matrix

All cargo commands ran from the repository root with `CARGO_INCREMENTAL=0`.

| Gate | Command | Result |
| --- | --- | --- |
| fmt | `cargo fmt --all --check` | pass |
| workspace tests, default profile | `cargo test --workspace` | 3201 passed / 0 failed / 7 ignored (284 test binaries; log `target/wave139_readiness_default.log`) |
| workspace tests, `fcs2` profile | `cargo test --workspace --features fcs2` | 4020 passed / 0 failed / 7 ignored (284 test binaries; log `target/wave139_readiness_fcs2.log`) |
| clippy, default profile | `cargo clippy --workspace --all-targets -- -D warnings` | pass, 0 warnings |
| clippy, `fcs2` profile | `cargo clippy --workspace --all-targets --features fcs2 -- -D warnings` | pass, 0 warnings |
| advisories/bans/licenses/sources | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| architecture | `pwsh ./tools/validate_architecture_rust.ps1` | `Rust architecture validation passed (79 crates).` |
| FSCP purity | `node tools/check_fscp_purity.mjs` | 3 crates, 133 files, 0 violations |
| feature map | `node tools/check_client_web_features.mjs` | exact 5 features (`default`, `bindings`, `core`, `fscp`, `fcs2`), 4 host + 4 wasm32 profiles; `core` links no FSCP crate and no `[native-session]`; `fcs2` wasm links 102 crates |
| feature-map self-test (aux) | `node --test tools/check_client_web_features.test.mjs` | 48/48 after the wave 139 fixture fix (the inline `VALID.fcs2`/`EXPECTED_FEATURES.fcs2` expectations were stale since the `fcs2` feature grew `flora-client-fscp/fcs2`, `dep:serde`, `dep:zeroize`); checker gate green |
| harness self-test | `python tools/fscp_harness/self_test.py` | `{"status": "ok", "checks": 637}` |
| chat-fscp absence | `node tools/check_chat_fscp_absence.mjs` (+ self-test) | 71 chat + 274 non-chat files, 0 violations; self-test 24/24 |
| paths | `node tools/check_path_names.mjs` | 3554 paths, baseline 0 |
| doc-lint | `node tools/doc_lint.mjs` | 157 markdown files, 0 broken links, 32 legacy FIRA links allowlisted, 0 numeric TTL violations, 0 cross-doc violations |
| ts-allowlist | `node tools/ts_allowlist.mjs --check` | 479 hand-written / 4 generated / 483 on disk; 73 boundary findings; loc 479/479 |
| apps/web | `npm run typecheck`, `npm run test`, `npm run lint` (in `apps/web`) | typecheck pass; 497/497 (437 subtests, 6 suites); lint 0 errors / 154 pre-existing warnings |
| apps/mobile | `npm run typecheck`, `npm run test` (in `apps/mobile`) | typecheck pass; 142 files / 1636 tests |
| per-crate spot checks | `cargo test -p <crate> [--features ...]` | `flora-client-fscp` 160/0 default and 296/0 `fcs2`; `flora-client-web` `fscp,fcs2` 200/0; `flora-client-native` `fcs2` 95/0; `flora-client-ffi` `fcs2` 67/0; `flora-messaging` `fcs2` 274/0; `flora-chat-organizer` `fcs2` 29/0 |
| wire-validator freeze (D71) | canonical blob measurement | 3 847 014 B, SHA-256 `580fc245a19f70af40da6ce159d34f4f865ea4043ae1631e62d74bfef1fecb25`; checkout `w/crlf` is 3 848 860 B / `63284c50…`; see §3 |

Ignored tests are the env-gated PostgreSQL suites (`FLORA_FCS2_PG`/`FLORA_DEVICE_PG`/
`FLORA_FRANKING_PG`) and their row is a local skip, not a pass; CI runs the messaging and
organizer suites with `FLORA_FCS2_PG=1`.

The feature-map self-test had drifted from the checker since the `fcs2` feature grew
`flora-client-fscp/fcs2`, `dep:serde`, `dep:zeroize`: four inline expectations were stale.
Wave 139 updated the test fixture only (the checker script and its gate were already green)
and the self-test is now 48/48.

## 2. Pre-existing reds found and fixed by the audits

1. **`fcs2_4b_evidence` read a deleted file (2026-12-06).** `emit_frank_tag_stays_off_in_production_callers`
   opened `apps/web/lib/fscp/envelope.ts`, removed by the P6-3a TS-crypto removal waves; the test
   failed at HEAD in the **default** profile (the earlier per-crate gates never ran this test).
   Fixed by scanning the remaining TypeScript builder `products/fscp/ts/src/envelope.ts` with the
   same assertions (explicit flag, emission only on the flag, no hard-enable). No assertion was
   weakened.
2. **`cargo deny` red on a yanked crate (2026-12-06).** `pin-project-lite 0.2.17` (via
   `reactive_graph` → `leptos`) is yanked; `cargo deny` reported
   `error[yanked]`. Fixed with `cargo update -p pin-project-lite` → `0.2.19` (patch bump, one lock
   entry). Deny is green after the bump; both workspace test profiles were re-run on the new lock.
3. **Three `apps/mobile` vitest files were red at HEAD (2026-12-06)** because of stale `vi.mock`
   paths left by the ADR-25 snake_case rename: `@/lib/frcImageCacheExpo` → `@/lib/frc_image_cache_expo`,
   `@/stores/fscpStore` → `@/stores/fscp_store`, `@/stores/sessionStore` → `@/stores/session_store`.
   The stale paths let the real React Native modules load under node, producing Flow parse errors.
   After the fix: `apps/mobile` 113 files / 1199 tests green; root `npm run test` and `npm run ci`
   green.
4. **`cargo deny` red on RUSTSEC-2026-0665…0669 and a yanked `ecdsa` (2026-12-11).** The gate
   sweep found `lettre 0.11.24` covered by RUSTSEC-2026-0665…0669 and `ecdsa 0.17.0` yanked.
   Fixed with a `Cargo.lock` bump to `lettre 0.11.26` and `ecdsa 0.17.1`; `ecdsa 0.16.9` is a
   separate transitive line and was left untouched. `cargo deny check` is green after the bump
   (`advisories ok, bans ok, licenses ok, sources ok`); both workspace test profiles and both
   clippy profiles were re-run on the new lock: 3201/0/7 default and 4020/0/7 `fcs2`.

## 3. Budgets

The served `fscp,fcs2` artifact (`apps/web/public/flora-client/fscp/flora_client_web_bg.wasm`)
was rebuilt for wave 137 on 2026-12-11: **3 006 427 B raw / 933 798 B gzip / 665 884 B brotli**,
under the `fscp` budget of ≤ 1.1 MB compressed. A local re-measurement on 2026-12-11 (node
`zlib` gzip level 9 and `brotliCompressSync` defaults) reproduced all three numbers exactly.
`fcs2_5a_evidence.md` §1 records the same row and the wave-over-wave deltas.

The frozen wire-validator artifact `documents/test-vectors/fscp_v2_wire_validator_v1.json`
(D71) is **3 847 014 B** with SHA-256
`580fc245a19f70af40da6ce159d34f4f865ea4043ae1631e62d74bfef1fecb25` in its canonical
(LF) form. The working tree is checked out `w/crlf`: the file on disk is 3 848 860 B with
SHA-256 `63284c50c6a8983b29a85e3cfb158200b85bf00d27f3e938c6bcd05742a6e8ec`, so `sha256sum`
of the checkout does not equal the frozen hash. The freeze pins the canonical blob, not the
checkout form.

## 4. What this audit does not claim

- **No iOS FFI cross-build.** Android (`cargo ndk`) passed on 2026-12-09 (§6); iOS
  (`lipo`/`-create-xcframework`) needs macOS/Xcode, absent in this environment.
- **No PostgreSQL execution in this audit.** There is no local PostgreSQL listener and the
  Docker daemon is not running in this session; the env-gated suites skip locally. The
  2026-12-09 local results stand: `flora-messaging --features fcs2 --test fscp_v2_pg` 6/8 with
  two pre-existing reds; organizer 2/2. CI remains the execution point.
- **No full browser cutover journey.** Waves 136 and 137 drove live Chromium scenarios on the
  local stack (first-contact banner, safety number on both sides, preview receive, dedupe and
  reload), but an account rebind is not reproducible in the browser (no UI/API lever), and the
  gate → step-up → bootstrap → reload journey is not recorded as one run.
- **No device evidence for FCS-2 send/receive.** Mobile UI (`5b-mobile`) and `P7-4b` need
  devices; the device path stays blocked by ADR-27 (web bootstrap + approve + active bundle),
  and wave 137 notes that live delivery into an already open thread needs a reload. Wave 143
  mounted the identity-warning and safety-number UI in the DM screen (§10); the open item is
  device evidence, not UI code.
- **No CI confirmation.** No CI run was observed for the current tree; the last observed runs
  on other commits were `failure`. Local gates are the only green evidence recorded here.
  `FCS2-G1` closes only after the environment-gated items and the FFI cross-build are green.

## 5. Path to G1

1. Run the iOS FFI cross-build on a machine with Xcode; the Android half is recorded in §6.
2. Run the PostgreSQL suites (`FLORA_FCS2_PG=1`, organizer suite, device-registry and franking
   suites) against a real database.
3. Drive the browser cutover journey (gate → step-up or recovery → bootstrap → reload) on a local
   stack; this closes the `FCS2-5a` E2E residual.
4. Wire-validator freeze is executed per D71 (canonical blob in §1/§3); the consolidated
   `FCS2-6` remains open until `5a`/`5b` complete.
5. `5b-mobile` after `P7-4b`, then `FCS2-6` consolidated vectors and `FCS2-7a`.

## 6. Android FFI cross-build: 2026-12-09

- **Команда:** `ANDROID_NDK_HOME=<NDK 27.1.12297006> pwsh -NoProfile -File scripts/build_fscp_mobile_android.ps1`.
- **Инструменты:** `cargo-ndk 4.1.2`, Android NDK `27.1.12297006`.
- **Результат:** pass; `fscp-mobile-ffi` release собран для `arm64-v8a` (815 KB), `armeabi-v7a` (614 KB), `x86_64` (875 KB) под `apps/mobile/modules/flora_secure_push/android/src/main/jniLibs/`.
- **Re-run (wave 139c, 2026-12-11):** pass; `fscp-mobile-ffi` release rebuilt for `arm64-v8a` (834 168 B), `armeabi-v7a` (628 244 B), `x86_64` (894 968 B); ELF architectures verified; script copied the libraries to `jniLibs` (working tree). The 2026-12-09 record above is not rewritten.
- **Осталось:** iOS half (`scripts/build_fscp_mobile_ios.sh`, macOS/Xcode), PostgreSQL-наборы, browser journey, `5b-mobile` после `P7-4b`. `FCS2-G1` не закрыт.

## 7. Device run: 2026-12-09 (Samsung SM-S931B)

- **Стенд:** PostgreSQL `:55432`, `flora-api` `:5290` с `--features fcs2`, Metro `:8081`, adb reverse для 8081/5290; вход пользователя выполнен на устройстве.
- **Подтверждено:** лента и список чатов грузятся пустыми состояниями; модалка восстановления ключей открывается; нижние табы и все кликабельные узлы треда имеют accessible name; TalkBack биндится, tutorial закрыт, обход треда свайпами выполнен; crash-free (нет FATAL/ANR).
- **Найден blocker `5b-mobile`:** UI треда отправляет legacy-wire (`buildBlocksMessageWire`), а сервер с `fcs2` принимает только `fscp2:`: `POST /messages` → 400 `messaging.e2e.wire.unsupported_suite`. `createV2TextSendMessage` есть, но не подключён к экрану/стору. Receive-путь v2 также не подключён.
- **Найден дефект default-профиля:** `GET /api/messaging/e2e/key-backup` → 500, потому что v1-таблица `flora_core.user_e2e_key_backups` отсутствует в текущих миграциях. Local run должен использовать `--features fcs2` (`local/run_api_fcs2.ps1`).
- **PostgreSQL suites (2026-12-09, local PG 17.9):** `flora-messaging --features fcs2 --test fscp_v2_pg` 6/8 pass; два red pre-existing и не связаны с волнами: (1) сравнение `expiresAt` падает на Windows из-за 100-ns точности `OffsetDateTime` против micro-секунд PG; (2) `normal_rotation_cas_miss...` ожидает 0 idempotency-записей, хотя `create_epoch` genesis пишет одну. `flora-chat-organizer --features fcs2 --test organizer_v2_routes_pg` 2/2 pass. Legacy-наборы `device_registry_pg` (0/4) и `franking_reports_pg` (2/7) падают на отсутствии v1-таблицы `flora_core.user_device_keys` в v2-only БД; эти наборы не входят в CI.
- **CI:** у `c9fbb650` нет запуска; последние CI-run'ы на других коммитах `failure`. CI-зелёность не подтверждена.
- **Wiring 5b-mobile (waves 99–106, 2026-12-09):** mobile получил v2 runtime host, DM-send adapter, v2-wire guard, dispatch в экране треда с legacy-fallback, v2 text-send до v1-гейтов (v2-only composer), receive seam в хуке и фоновом прогреве, thread-receive адаптер с registry-backed sender facts, safety-state store и канонический текст ошибки. Mobile 1565/1565 (137 файлов); targeted v2 58/58 + 12/12. На устройстве (wave 100) dispatch исполнился, но вернул `unsupported` (active v2 bundle нет) и ушёл в legacy → тот же 400. Device send/receive остаётся blocked by ADR-27 (web bootstrap + approve + active bundle); web-тред теперь читает `fscp2:` с pin из wire (105b), browser E2E не выполнен.
- **Вывод:** Android FFI half G1 закрыт сборкой; organizer PG зелёный; messaging PG два pre-existing red. Device evidence для FCS-2 send/receive ждёт web-bootstrap и решения по ADR-27 (active bundle на mobile). Детали: [`p7_4b_device_evidence.md`](p7_4b_device_evidence.md) §6.
- **Статус на 2026-12-11:** факты 2026-12-09 сохранены без изменений; device E2E остаётся blocked by ADR-27; browser rebind не воспроизводим; CI не подтверждён.

## 8. Wave 140 re-run of the environment-gated items: 2026-12-11

- **PostgreSQL (executed).** `flora-messaging --features fcs2 --test fscp_v2_pg` 6 passed / 2
  failed with the same two pre-existing reds (Windows 100-ns `expiresAt`; idempotency count 1 vs 0),
  and `flora-chat-organizer --features fcs2 --test organizer_v2_routes_pg` 2/2. The legacy
  `device_registry_pg` (0/4) and `franking_reports_pg` (2/5) fail on the missing v1 table
  `flora_core.user_device_keys` in the v2-only database and are not part of CI. Path-to-G1 step 2
  is therefore executed for the messaging and organizer suites.
- **Browser (executed).** Two fresh accounts on the live stack passed the v2 bootstrap, first
  contact, preview, a matching safety number on both sides, live SSE delivery into an open thread
  without a reload, and a reload with durable anchors and no repeated banner. The live-delivery
  caveat from wave 137 no longer applies. Account rebinding remains not reproducible in the
  browser (no UI/API lever); the group path remains v1-only (D17).
- **Device (blocked by the UI gate, not the environment).** The connected SM-S931B runs a debug
  dev-client, logs in, and reaches the thread, but the only recovery sheet is the v1
  `FscpUnlockSheet`; it cannot create a pending v2 device. `5b-mobile` therefore waits for the v2
  restore/enroll UI (`P7-4b`/W9d, ADR-27). The production APK account has no v2 epoch or device in
  the database, so the production build could not exercise v2 either.
- **Unchanged non-claims.** §4 stays in force: no iOS FFI cross-build (macOS/Xcode), no CI
  confirmation, no browser cutover journey as one recorded run.
- **Status.** `FCS2-G1` stays open: the Android half, the messaging/organizer PG suites, and the
  browser E2E are green locally, while iOS, CI and `5b-mobile` are still outstanding.

## 9. 16 KiB re-install check: 2026-12-12

- **Stand.** SM-S931B (`RFCY11L8FDL`), Metro `:8081`, `flora-api --features fcs2` `:5290`,
  PostgreSQL `:55432`; `adb reverse` for 8081 and 5290 restored before the run.
- **APK.** The debug dev-client (`social.flora.mobile.dev`) was built 11:15–11:17 and installed at
  11:18:09. At that moment the on-device `base.apk` was 435 462 140 B, byte-size-identical to
  `app-debug.apk`; `zipalign -c -P 16 -v 4` reported `Verification successful`.
- **ELF alignment.** On arm64-v8a (the device ABI, 47 packaged libraries) all Flora libraries
  (`libfscp_mobile_ffi.so`, `libflora_client_ffi_jni.so`, `libfrc_i_mobile_ffi.so`) and
  `libgesturehandler.so`/`libsentry.so` have `LOAD Align 0x4000`; the nine ffmpeg-kit libraries stay
  at `0x1000`, and the install-time `NativeLibraryHelper` log flags exactly those nine. After the
  run, `libfrc_i_mobile_ffi.so` was rebuilt with the existing `.cargo` flags (the 2026-12-11 build
  predated them), so its armeabi-v7a copy is now `0x4000` as well; the APK was not rebuilt because
  the arm64 copy was already aligned.
- **Compatibility dialog.** The Samsung «Совместимость приложений Android» dialog lists all 47
  libraries (most as «неизвестная ошибка») and reappears on every start. Its list contradicts the
  installer log, so it is treated as a Samsung summary defect, not as evidence about Flora
  libraries. The app runs under the 4 KiB compatibility mode.
- **App.** The dev client bootstrapped from Metro (`[bootstrap] 8328 ms`), the feed renders, and the
  Messages tab shows the v1 `FscpUnlockSheet` («Ключей нет на этом устройстве»); there is still no
  v2 restore/enroll UI, so `5b-mobile` remains blocked by `P7-4b`/W9d/ADR-27. No `FATAL EXCEPTION`
  or `ANR` in logcat.
- **Non-claims.** iOS FFI, CI, the browser cutover journey and a 16 KiB ffmpeg-kit replacement are
  unchanged/outstanding. `FCS2-G1` stays open.

## 10. Wave 143 delta: mobile UI и FFI-артефакт (2026-12-12)

- **Mobile UI смонтирован.** В `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx` подключены
  оба слоя: `onIdentity` пишет предупреждения в process-local очередь, peer-scoped список питает
  `V2IdentityWarningBanner`, пункт меню открывает `V2SafetyNumberModal`, а состояние
  `idle|loading|ready|unavailable|error` собирается через `createV2ChatSafetyController` +
  `createV2SafetyService` + `createV2SafetyStateStorage`; wire собеседника – новейший inbound
  `fscp2:` из загруженных сообщений. Новые контроллеры `v2_chat_warnings.ts` и `v2_chat_safety.ts`
  покрыты 26 тестами; full mobile 1713/1713 (147 файлов), typecheck pass, eslint 0 errors
  (8 pre-existing warnings). Это UI-гейт: device E2E им не закрывается.
- **FFI-артефакт и дефект build-скриптов.** `apps/mobile/scripts/build_flora_client_ffi_android.ps1`
  и `..._ios.sh` собирали `flora-client-ffi` без `--features fcs2`, поэтому собранная скриптом
  библиотека не содержала v2 dispatch (event 18 / command 21 и все более ранние v2-команды).
  В `android/src/main/jniLibs` файла `libflora_client_ffi.so` не было вовсе (gitignored output),
  и dev-APK от 2026-12-12 11:17 его не содержал, то есть `floraV2Runtime.available()` на
  устройстве был бы false. Wave 143 пересобрала три ABI с `--features fcs2` (`cargo ndk`):
  `arm64-v8a` 3 427 696 B, `armeabi-v7a` 2 400 180 B, `x86_64` 3 556 080 B, `LOAD Align 0x4000`;
  wave 143d добавила `--features fcs2` в оба скрипта, README обновлён.
- **Device-проверка остаётся blocked.** `adb devices` пуст; упаковка `libflora_client_ffi.so` в APK
  теперь доказана (wave 145b, 6/6 библиотек), а install guard не даёт переустановить APK со старой
  библиотекой (wave 145a); при этом APK не установлен и не запущен, device E2E по-прежнему blocked.
- **Workspace-гейты (wave 144a, 2026-12-12).** Полный прогон на текущем дереве: `cargo fmt --all --check` pass; clippy workspace `--all-targets` default и `--features fcs2` — 0 warnings; workspace tests default **3201 passed / 0 failed / 7 ignored**, fcs2 **4025 / 0 / 7**; `cargo deny check` — advisories/bans/licenses/sources ok; архитектура 79 crates; purity 3 crates / 133 файла / 0 нарушений; feature map exact, self-test 48/48; `npm run ci` — 5 workspaces, **2708 passed / 0 failed / 5 skipped**; paths 3566/0; doc-lint 157/0. Числа mobile выше – из acceptance wave 143.
- **APK и install guard (wave 145).** `scripts/mobile_android_env.ps1` получил
  `Test-FloraClientFfiAndroidNativePresent` (существование
  `apps/mobile/modules/flora_client_ffi/android/src/main/jniLibs/arm64-v8a/libflora_client_ffi.so`
  + freshness к `Cargo.lock`, `products/flora_client/crates/flora_client_native`,
  `products/flora_client/crates/flora_client_ffi`) и `Ensure-FloraClientFfiAndroidNative`
  (пересборка через `apps/mobile/scripts/build_flora_client_ffi_android.ps1`, post-build проверка),
  а `scripts/mobile_install_debug_android.ps1` вызывает guard до Gradle и учитывает
  `$clientFfiJustBuilt` в skip- и uninstall-условиях. Обе функции резолвятся, `present=True` на
  текущем дереве, PowerShell parse 0 ошибок у обоих файлов, `git diff --check` clean; сам
  install-скрипт не запускался (нет adb-устройства, скрипт делает destructive prebuild). Упаковка
  проверена сборкой: development debug APK собран из этого дерева без устройства machine-local
  wrapper `local/build_dev_apk_wave145.ps1` (env init, `APP_VARIANT=development`, NDK
  27.1.12297006, prebuild, `gradlew :app:assembleDebug`) – `BUILD SUCCESSFUL in 4m 51s`
  (894 tasks, exit 0), APK `apps/mobile/android/app/build/outputs/apk/debug/app-debug.apk`
  443 014 146 B, mtime 2026-12-12 13:27:55. `zipinfo` – 6/6 ожидаемых библиотек:
  `lib/{arm64-v8a,armeabi-v7a,x86_64}/libflora_client_ffi.so` и `libfscp_mobile_ffi.so`. После
  сборки `apps/mobile/android` возвращён к HEAD (untracked `java/social/flora/mobile/dev/` и
  `libs/ffmpeg-kit-full-gpl.aar` удалены), `git status --porcelain -- apps/mobile/android` пуст;
  сгенерированного dev-flavor в дереве нет, поэтому `assembleDebug` повторяется тем же
  wrapper-скриптом, готовый APK остаётся на диске и не коммитится.
- **Статус.** `FCS2-5b` остаётся `partial`, `FCS2-5a` открыт по mobile device evidence,
  `FCS2-G1`/`FCS2-G2` не закрыты.
