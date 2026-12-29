# Cellweave for Android

Original, offline Kotlin application using Android platform widgets and a small C/JNI bridge to the shared Rust core and portable workbook codec. It does not embed a website or reimplement formulas.

- Tap cells or navigate with the four arrow buttons; enter an address from A1 through XFD1048576 in the address bar and tap Go.
- Enter text or an =formula and Apply. Selecting another cell commits pending valid input first. The grid shows calculated values; the formula field preserves raw input.
- Accepted edits and imports save atomically to private local storage. Rejected or unsupported inputs do not replace the current workbook. New/Open asks before replacing the local workbook.
- Save copy and Open use Android's document picker and portable v1–v7 JSON or XLSX; import/export CSV follows the shared core (values-only export and active-sheet import). No storage or network permission is requested.
- At most 24 rows × 12 columns of cell widgets are instantiated at a time; any sparse address is reachable. The landscape layout separates tools from the grid. The Licenses button displays bundled build notices.
- Opening files and serializing edits are synchronous and bounded to 8 MiB. Undo history is session-local. No cloud service or macros.

## Reproducible build

Use a supported official Android SDK/NDK host (Linux x86_64 or macOS), JDK
17 or later, Python 3, and Rust from the repository toolchain file. The
stable pin used here is [AGP 9.5.3](https://developer.android.com/build/releases/gradle-plugin)
(its built-in Kotlin compiler/runtime dependency is 2.2.10), with
[Gradle 9.9.4](https://docs.gradle.org/9.9.4/release-notes.html). The
official wrapper JAR and distribution SHA-256 are pinned, verified against
[Gradle's published checksums](https://gradle.org/release-checksums/).
SDK platform 37.0 (Android 17), Build Tools 37.0.0 and
[NDK r30 LTS](https://developer.android.com/ndk/downloads)
(30.0.16248370) are installed through the official Android SDK manager.
The minimum API level is 28, with arm64-v8a and x86_64 native libraries.
SDK/NDK installation and license acceptance belong to the developer or CI provisioning, not the build script.

From the repository root, after setting ANDROID_HOME and JAVA_HOME:

```sh
sdkmanager "platforms;android-37.0" "build-tools;37.0.0" "ndk;30.0.16248370"
rustup target add aarch64-linux-android x86_64-linux-android
bash android/build.sh debug
bash android/build.sh release
```

Debug produces an installable QA APK at
`android/app/build/outputs/apk/debug/app-debug.apk`, signed with an
isolated development-only key generated under ignored `android/.local`.
It is not a production app signing identity; updates from a different
development key may require removing an old QA installation.

Release produces:
- `android/app/build/outputs/apk/release/app-release-unsigned.apk`
- `android/app/build/outputs/bundle/release/app-release.aab`

Neither release candidate is signed or store-published. The build validates
the exact two architectures, ELF 16 KiB loading alignment (PT_LOAD), ZIP
integrity, required licenses, uncompressed APK native libraries and ZIP page
alignment. It verifies the debug APK signature and refuses a signed release
candidate. All dependencies are pinned by Gradle plugin version or Cargo.lock;
the official SDK is supplied by the SDK manager. Fresh builds with different
debug keys, host tools and timestamps are not claimed byte-identical.

## Verification

```sh
# On Linux/macOS with installed JDK, Kotlin CLI, clang and Rust:
bash android/tests/host-smoke.sh

# Optional on an explicitly identified, fresh disposable Android emulator:
python3 android/tests/emulator-smoke.py --serial emulator-5554 \
  --apk android/app/build/outputs/apk/debug/app-debug.apk
```

The JVM host fixture executes the exact C JNI wrapper, Kotlin bridge and
shared Rust static library. It covers address boundaries, formula recalculation,
UTF-8 including supplementary Unicode/NUL, sparse cells, transactional
invalid JSON/CSV, roundtrip preservation and CSV values. It does not
substitute for an Android run. The emulator script refuses physical devices
and an existing package; it uses native UI controls to edit formulas,
recalculate dependent cells and verify persistence after a process restart.
A platform build, emulator execution and physical device interaction are
reported separately. No production signing or publishing is performed.

Original LICENSE, pinned Rust crate license text, conservative build dependency
notices, Rust standard library copyright and licenses from the pinned Rust
toolchain, and Kotlin's tagged official license files are included in
APK/AAB assets. License text is also displayed in-app. Kotlin notices are
copied from the official [v2.2.10 license directory](https://github.com/JetBrains/kotlin/tree/v2.2.10/license).

## v0.12 editing

Worksheet tabs support add, select, rename, delete and reorder; undo/redo
operate on the shared workbook during the current editing session. The format
controls change bold, fills and number formats without changing formulas.
Charts expose calculated series in a bounded native data preview and support
adding basic chart types; imported advanced chart definitions remain intact.
JSON v1–v7 and XLSX use the same Rust codecs as web and desktop. XLSX advanced
chart and pivot snapshot boundaries are documented in docs/xlsx.md.

The Linux host test `bash android/host-test.sh` links the actual JNI C adapter
against the Rust static library and exercises the Kotlin API on a JVM. It
requires existing JDK and Kotlin compilers and does not substitute for the
Android emulator UI smoke.
