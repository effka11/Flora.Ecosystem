# `apps/mobile/scripts` — flora-client-ffi cross-builds

The shared native module directory `modules/flora_client_ffi` wraps the `flora-client-ffi` C ABI
(`documents/security/ffi_abi.md`). Rust builds are host-specific, so the binaries are produced by
these scripts and stay out of git; the Kotlin/Swift sources are committed. Android consumes the
built `jniLibs` through the native Gradle project `apps/mobile/android` (`:core:ffi`), iOS through
the Expo module.

## Android

Prerequisites: Rust (`cargo`, `rustup`), the Android NDK (found via `ANDROID_NDK_HOME`/
`ANDROID_NDK_ROOT`, otherwise the highest installed version under `<ANDROID_HOME>\ndk` or
`%LOCALAPPDATA%\Android\Sdk\ndk`) and `cargo-ndk` (`cargo install cargo-ndk`).

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File apps/mobile/scripts/build_flora_client_ffi_android.ps1
```

The script runs the equivalent of

```text
cargo build -p flora-client-ffi --release --features fcs2 --target aarch64-linux-android
cargo build -p flora-client-ffi --release --features fcs2 --target armv7-linux-androideabi
cargo build -p flora-client-ffi --release --features fcs2 --target x86_64-linux-android
```

The `fcs2` feature is required for the v2 command/event ABI; a default-feature build yields a
library without v2 dispatch.

The script copies `libflora_client_ffi.so` into `modules/flora_client_ffi/android/src/main/jniLibs/`
(`arm64-v8a`, `armeabi-v7a`, `x86_64`). It fails with an actionable message when the NDK, a Rust
target or `cargo-ndk` is missing.

## iOS

Prerequisites: macOS with Xcode (`xcodebuild`, `lipo`) and Rust.

```bash
bash apps/mobile/scripts/build_flora_client_ffi_ios.sh
```

The script builds `aarch64-apple-ios`, `aarch64-apple-ios-sim` and `x86_64-apple-ios`, `lipo`s
the simulator slices and writes `modules/flora_client_ffi/ios/FloraClientFfi.xcframework` plus
`modules/flora_client_ffi/ios/include/flora_client_ffi.h` (copied from the Rust crate). The
podspec `flora_client_ffi.podspec` vendors that xcframework and the bridging header includes the
copied ABI header.

## Wiring the module into the app

1. `npm install` in the repository root links the local iPhone/iOS Expo module
   (`"flora-client-ffi": "file:./modules/flora_client_ffi"`).
2. Android: run the cross-build above, then build natively with Gradle —
   `cd apps/mobile/android && ./gradlew.bat :app:assembleDebug` (no Node/Expo/Metro needed).
   iOS: run the cross-build above, then `cd apps/mobile && npx expo prebuild -p ios && npx expo run:ios`.

The JNI shim (`android/src/main/cpp/flora_client_ffi_jni.c`) and the CMake project are compiled by
Gradle for the same ABIs; they resolve the Rust symbols with `dlopen`, so a missing
`libflora_client_ffi.so` shows up as `isAvailable() === false` instead of a link failure.

## JS harness of the wrapper

`src/bridge.ts` has no Expo imports, so the ABI surface is tested with a fake native module:

```bash
cd apps/mobile
npx vitest run --config modules/flora_client_ffi/vitest.config.ts
```

Device/emulator parity (handshake, event pump, transport seam) is a user-run step: it needs a
built APK/framework and a running `flora-api`.

## Notes

- Build output is git-ignored: `android/src/main/jniLibs/`, `ios/FloraClientFfi.xcframework/` and
  the copied `ios/include/flora_client_ffi.h`. The Swift/Kotlin sources are tracked.
- One subscription per process: the native poll loop is the only reader of `ffi_poll_events`;
  `pollEvents()` is a manual drain for tooling and tests.
