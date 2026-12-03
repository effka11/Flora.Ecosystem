#!/usr/bin/env bash
set -euo pipefail

# Cross-builds the fscp-mobile-ffi static library for iOS device and simulator, then packages it
# as the xcframework the podspec vendors:
#
#   modules/flora_secure_push/ios/FSCPMobileFFI.xcframework   (consumed by flora_secure_push.podspec)
#   modules/flora_secure_push/ios/include/FloraSecurePushBridge.h  (copied C ABI header)
#
# Requires macOS with Xcode (xcodebuild, lipo) and a Rust toolchain.

repo="$(cd "$(dirname "$0")/.." && pwd)"
crate="fscp-mobile-ffi"
out="$repo/apps/mobile/modules/flora_secure_push/ios/FSCPMobileFFI.xcframework"
headers="$repo/apps/mobile/modules/flora_secure_push/ios/include"
header="$repo/apps/mobile/modules/flora_secure_push/ios/FloraSecurePushBridge.h"
target_dir="${CARGO_TARGET_DIR:-$repo/target}"

if ! command -v xcodebuild >/dev/null 2>&1 || ! command -v lipo >/dev/null 2>&1; then
  echo "error: xcodebuild and lipo are required; run this script on macOS with Xcode installed." >&2
  exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  source "$HOME/.cargo/env"
fi

if [ ! -f "$header" ]; then
  echo "error: $header is missing; run this script from a full checkout of the repository." >&2
  exit 1
fi

rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios

pushd "$repo" >/dev/null
cargo build -p "$crate" --target aarch64-apple-ios --release
cargo build -p "$crate" --target aarch64-apple-ios-sim --release
cargo build -p "$crate" --target x86_64-apple-ios --release
popd >/dev/null

mkdir -p "$headers" "$target_dir/ios-simulator-universal/release"
cp "$header" "$headers/"

lipo -create \
  "$target_dir/aarch64-apple-ios-sim/release/libfscp_mobile_ffi.a" \
  "$target_dir/x86_64-apple-ios/release/libfscp_mobile_ffi.a" \
  -output "$target_dir/ios-simulator-universal/release/libfscp_mobile_ffi.a"

rm -rf "$out"
xcodebuild -create-xcframework \
  -library "$target_dir/aarch64-apple-ios/release/libfscp_mobile_ffi.a" -headers "$headers" \
  -library "$target_dir/ios-simulator-universal/release/libfscp_mobile_ffi.a" -headers "$headers" \
  -output "$out"

echo "FSCPMobileFFI.xcframework ready at $out"
