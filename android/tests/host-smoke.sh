#!/usr/bin/env bash
# Exercises the same JNI wrapper and Kotlin classes on a Linux/macOS JVM.
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$PWD"
out="$root/android/.local/host-smoke"
mkdir -p "$out"
JAVA="${JAVA_HOME:?Set JAVA_HOME to an installed JDK}"
case "$(uname -s)" in
  Linux) host=linux; lib=so; shared=(-shared -ldl -lpthread -lm);;
  Darwin) host=darwin; lib=dylib; shared=(-dynamiclib);;
  *) echo "Unsupported JNI smoke host" >&2; exit 1;;
esac
CARGO_TARGET_DIR="$root/target/android-host" cargo build --locked --release -p cellweave-mobile
clang -std=c11 -Wall -Wextra -Werror -fPIC -I"$JAVA/include" -I"$JAVA/include/$host" \
  -Icrates/cellweave-mobile/include android/app/src/main/cpp/cellweave_jni.c \
  "$root/target/android-host/release/libcellweave_mobile.a" "${shared[@]}" \
  -o "$out/libcellweave_jni.$lib"
sources=android/app/src/main/java/com/intrepion/cellweave
kotlinc -jvm-target 17 -include-runtime "$sources/NativeBridge.kt" "$sources/CellAddress.kt" android/tests/HostSmoke.kt -d "$out/host.jar"
"$JAVA/bin/java" -Djava.library.path="$out" -jar "$out/host.jar"
