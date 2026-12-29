#!/usr/bin/env bash
# Linux host smoke of the exact Kotlin, JNI C and Rust bridge (not Android UI).
set -euo pipefail
cd "$(dirname "$0")/.."
test "$(uname -s)" = Linux
target="${CARGO_TARGET_DIR:-$PWD/target}"
java_home="${JAVA_HOME:-$(dirname "$(dirname "$(readlink -f "$(command -v javac)")")")}"
CARGO_TARGET_DIR="$target" cargo build --locked --release -p cellweave-mobile
dir="$target/cellweave-jni-host"
mkdir -p "$dir"
cc -shared -fPIC -Wall -Wextra -Werror -I"$java_home/include" -I"$java_home/include/linux" \
  -Icrates/cellweave-mobile/include android/app/src/main/cpp/cellweave_jni.c \
  "$target/release/libcellweave_mobile.a" -ldl -lpthread -lm -o "$dir/libcellweave_jni.so"
kotlinc android/app/src/main/java/com/intrepion/cellweave/NativeBridge.kt \
  android/tests/BridgeSmoke.kt -include-runtime -d "$dir/bridge-smoke.jar"
"$java_home/bin/java" -Djava.library.path="$dir" -jar "$dir/bridge-smoke.jar"
