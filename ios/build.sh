#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mode="${1:-simulator}"
target="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p "$target"
target="$(cd "$target" && pwd)"
case "$mode" in
  simulator|test)
    arch="$(uname -m)"
    case "$arch" in
      arm64) rust_target=aarch64-apple-ios-sim ;;
      x86_64) rust_target=x86_64-apple-ios ;;
      *) echo "Unsupported simulator host architecture: $arch" >&2; exit 2 ;;
    esac
    sdk=iphonesimulator
    destination="generic/platform=iOS Simulator"
    config=Debug
    ;;
  archive)
    arch=arm64
    rust_target=aarch64-apple-ios
    sdk=iphoneos
    destination="generic/platform=iOS"
    config=Release
    ;;
  *) echo "Usage: ios/build.sh [simulator|test SIMULATOR_UDID|archive]" >&2; exit 2 ;;
esac
if [[ "$mode" == test ]]; then
  : "${2:?Pass an existing available iOS simulator UDID}"
  destination="platform=iOS Simulator,id=$2"
fi
xcodebuild -version
export SDKROOT="$(xcrun --sdk "$sdk" --show-sdk-path)"
export IPHONEOS_DEPLOYMENT_TARGET=17.0
CARGO_TARGET_DIR="$target" cargo build --locked --release -p cellweave-mobile --target "$rust_target"
lib="$target/$rust_target/release/libcellweave_mobile.a"
args=(-project ios/Cellweave.xcodeproj -scheme Cellweave -sdk "$sdk" -destination "$destination" -configuration "$config" -derivedDataPath "$target/cellweave-ios-$sdk" "CELLWEAVE_RUST_LIBRARY=$lib" "ARCHS=$arch" CODE_SIGNING_ALLOWED=NO)
case "$mode" in
  simulator) xcodebuild "${args[@]}" build ;;
  test) xcodebuild "${args[@]}" -parallel-testing-enabled NO test ;;
  archive) xcodebuild "${args[@]}" -archivePath "$target/Cellweave.xcarchive" archive ;;
esac
