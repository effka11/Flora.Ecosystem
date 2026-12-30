#!/usr/bin/env bash
set -euo pipefail

# Cross-builds the flora-client-ffi static library for iOS device and simulator, then packages it
# as the xcframework the podspec vendors:
#
#   modules/flora_client_ffi/ios/FloraClientFfi.xcframework   (consumed by flora_client_ffi.podspec)
#   modules/flora_client_ffi/ios/include/flora_client_ffi.h   (copied ABI header of the bridging header)
#
# Requires macOS with Xcode (xcodebuild, lipo) and a Rust toolchain.

script_dir="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$script_dir/../../.." && pwd)"
module="$repo/apps/mobile/modules/flora_client_ffi"
out="$module/ios/FloraClientFfi.xcframework"
headers="$module/ios/include"
header="$repo/products/flora_client/crates/flora_client_ffi/include/flora_client_ffi.h"
target_dir="${CARGO_TARGET_DIR:-$repo/Target}"

if ! command -v xcodebuild >/dev/null 2>&1 || ! command -v lipo >/dev/null 2>&1; then
  echo "error: xcodebuild and lipo are required; run this script on macOS with Xcode installed." >&2
  exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo is required: install Rust from https://rustup.rs" >&2
  exit 1
fi

if [ ! -f "$header" ]; then
  echo "error: $header is missing; run this script from a full checkout of the repository." >&2
  exit 1
fi

rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios

pushd "$repo" >/dev/null
# `--features fcs2` is required for the v2 command/event ABI; a default-feature build has no v2 dispatch.
cargo build -p flora-client-ffi --release --features fcs2 --target aarch64-apple-ios
cargo build -p flora-client-ffi --release --features fcs2 --target aarch64-apple-ios-sim
cargo build -p flora-client-ffi --release --features fcs2 --target x86_64-apple-ios
popd >/dev/null

mkdir -p "$headers" "$target_dir/ios-simulator-universal/release"
cp "$header" "$headers/"

lipo -create \
  "$target_dir/aarch64-apple-ios-sim/release/libflora_client_ffi.a" \
  "$target_dir/x86_64-apple-ios/release/libflora_client_ffi.a" \
  -output "$target_dir/ios-simulator-universal/release/libflora_client_ffi.a"

rm -rf "$out"
xcodebuild -create-xcframework \
  -library "$target_dir/aarch64-apple-ios/release/libflora_client_ffi.a" -headers "$headers" \
  -library "$target_dir/ios-simulator-universal/release/libflora_client_ffi.a" -headers "$headers" \
  -output "$out"

echo "FloraClientFfi.xcframework ready at $out"
