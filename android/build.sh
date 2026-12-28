#!/usr/bin/env bash
# Explicit candidate builds; never performs store/release signing or installs an SDK.
set -euo pipefail
cd "$(dirname "$0")"
case "${1:-debug}" in
  debug|release) kind="${1:-debug}";;
  *) echo "usage: bash android/build.sh [debug|release]" >&2; exit 2;;
esac
SDK="${ANDROID_SDK_ROOT:-${ANDROID_HOME:?Set ANDROID_HOME to installed Android SDK}}"
export ANDROID_HOME="$SDK" ANDROID_SDK_ROOT="$SDK"
TOOLS="$SDK/build-tools/37.0.0"
test -f "$SDK/platforms/android-37.0/android.jar"
test -x "$TOOLS/apksigner" && test -x "$TOOLS/zipalign"
test -f "$SDK/ndk/30.0.16248370/source.properties"
python3 - <<'PY'
import hashlib
from pathlib import Path
assert hashlib.sha256(Path("gradle/wrapper/gradle-wrapper.jar").read_bytes()).hexdigest() == "621008afc4f5d59357fcf06ffa644dd5aade5e091bdc363742710445f73cdaf8"
PY
if [[ "$kind" == debug ]]; then
  mkdir -p .local/qa-signing
  if [[ ! -f .local/qa-signing/debug.keystore ]]; then
    (umask 077
    "${JAVA_HOME:?Set JAVA_HOME}/bin/keytool" -genkeypair -storetype JKS -keystore .local/qa-signing/debug.keystore \
      -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 \
      -validity 3650 -dname "CN=Cellweave development only")
  fi
  ./gradlew --no-daemon :app:assembleDebug
  apk=app/build/outputs/apk/debug/app-debug.apk
  python3 verify-package.py "$apk"
  "$TOOLS/zipalign" -c -P 16 4 "$apk"
  "$TOOLS/apksigner" verify --verbose "$apk"
  printf 'Installable QA APK: %s\n' "$PWD/$apk"
else
  ./gradlew --no-daemon :app:assembleRelease :app:bundleRelease
  apk=app/build/outputs/apk/release/app-release-unsigned.apk
  bundle=app/build/outputs/bundle/release/app-release.aab
  python3 verify-package.py --unsigned "$apk"
  python3 verify-package.py --unsigned "$bundle"
  "$TOOLS/zipalign" -c -P 16 4 "$apk"
  if "$TOOLS/apksigner" verify "$apk"; then echo "Unexpected signature; release must remain unsigned" >&2; exit 1; fi
  printf 'Unsigned release APK: %s\nUnsigned release AAB: %s\n' "$PWD/$apk" "$PWD/$bundle"
fi
