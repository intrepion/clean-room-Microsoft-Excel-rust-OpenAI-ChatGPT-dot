#!/usr/bin/env bash
# Link the exact shared Rust engine into both supported Android ABI libraries.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
OUT="${1:?usage: build-native.sh output-directory}"
SDK="${ANDROID_SDK_ROOT:-${ANDROID_HOME:?Set ANDROID_HOME to the installed Android SDK}}"
NDK="$SDK/ndk/30.0.16248370"
grep -Eq '^Pkg.Revision[[:space:]]*=[[:space:]]*30\.0\.16248370[[:space:]]*$' "$NDK/source.properties" || { echo "Install official NDK 30.0.16248370 first" >&2; exit 1; }
case "$(uname -s)/$(uname -m)" in
  Linux/x86_64) host=linux-x86_64;;
  Darwin/x86_64|Darwin/arm64) host=darwin-x86_64;;
  *) echo "Use a supported official NDK host (Linux x86_64 or macOS)" >&2; exit 1;;
esac
bin="$NDK/toolchains/llvm/prebuilt/$host/bin"
export CARGO_TARGET_DIR="$ROOT/target/android-rust"
for pair in 'aarch64-linux-android arm64-v8a' 'x86_64-linux-android x86_64'; do
  read -r target abi <<<"$pair"
  compiler="$bin/${target}28-clang"
  test -x "$compiler"
  rustup target list --installed | grep -Fxq "$target" || { echo "Run rustup target add $target" >&2; exit 1; }
  key="CARGO_TARGET_$(printf '%s' "$target" | tr '[:lower:]-' '[:upper:]_')_LINKER"
  env "$key=$compiler" cargo build --locked --release -p cellweave-mobile --target "$target"
  mkdir -p "$OUT/$abi"
  "$compiler" -std=c11 -O2 -fPIC -shared -fvisibility=hidden -Wall -Wextra -Werror \
    -I"$ROOT/crates/cellweave-mobile/include" \
    "$ROOT/android/app/src/main/cpp/cellweave_jni.c" \
    "$CARGO_TARGET_DIR/$target/release/libcellweave_mobile.a" \
    -Wl,--gc-sections,--exclude-libs,ALL,-z,relro,-z,now,-z,max-page-size=16384 \
    -ldl -lm -llog -landroid -o "$OUT/$abi/libcellweave_jni.so"
done
