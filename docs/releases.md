# Native releases

Cellweave is offline-first. The native desktop and mobile clients use the
same Rust calculation engine and portable v1 workbook as the browser.
The routine native candidates workflow builds on five architecture-specific
desktop runners and Android. Apple silicon macOS and iOS candidates are
deferred unless the manual `apple_arm64` workflow input is enabled; the
artifact manifest explicitly lists these deferred outputs. It exposes short-lived
GitHub Actions artifacts for review of the exact PR revision; it does not
publish a release on a PR.

| Platform | Candidate output | Public distribution plan |
|---|---|---|
| Windows x64 | Native x64 per-user EXE installer | Authenticode-signed installer |
| Windows ARM64 | Native ARM64 payload per-user EXE installer | Authenticode-signed installer |
| macOS Intel | x64 ad-hoc-signed DMG | Developer ID signed/notarized/stapled DMG |
| macOS Apple silicon | ARM64 ad-hoc-signed DMG | Developer ID signed/notarized/stapled DMG |
| Linux x64 | x86_64 portable tar.gz; AppImage smoke only | AppImage pending runtime license review, otherwise portable tar.gz |
| Linux ARM64 | aarch64 portable tar.gz; AppImage smoke only | AppImage pending runtime license review, otherwise portable tar.gz |
| iOS/iPadOS ARM64 | Unsigned Xcode archive | Provisioned signed archive, then TestFlight/App Store |
| Android ARM64/x64 | Debug candidate APK; unsigned release APK/AAB | Release-signed APK and Play-signed AAB |
| Browser | WASM + service worker on Pages | Installable PWA |

The pinned [AppImage runtime license](https://github.com/AppImage/type2-runtime/blob/dd6cebedcbddde9c82f89b011e8e1d40b6e43868/LICENSE) identifies statically linked LGPL libfuse.
Candidate jobs build and exercise the AppImage, but do not upload it publicly
until redistribution requirements are reviewed. The runtime-free portable
archive is also extracted and smoke-tested and can be a fallback.

Linux images target the Ubuntu 24.04-era glibc baseline and rely on the
system's compatible Wayland/X11 and GPU drivers; they are not claimed to
support every distro. macOS desktop deployment target is macOS 12,
subject to platform driver support and verified SDK compatibility.
Android/iOS deployment minimums are documented with their projects.
iOS archives are deliberately not represented as downloadable/installable
IPAs. The public release signing credentials must never be available to
pull-request jobs.

## Verification

- One exact revision, locked dependencies, architecture-specific builds.
- Windows CI installs silently in an isolated runner directory, executes
  the installed program's deterministic spreadsheet smoke, and uninstalls.
- Linux CI executes the exact AppImage in extract-and-run mode (no FUSE
  assumption); this tests packaging + the deterministic workbook smoke.
- macOS CI verifies the ad-hoc app signature, mounts the DMG and executes
  the bundled smoke. Ad-hoc signing is not notarization.
- iOS build and simulator UI test use the Apple SDK; Android validates
  the native ABI build and package plus an Android 16 emulator UI smoke
  (backward compatibility; the build and target SDK remain Android 17).
  A physical phone or real GPU must be
  identified separately before claiming physical-device or full rendering
  coverage.
- The existing Rust tests, per-component coverage, mutation, audit, web
  browser and offline tests are required independently. Package jobs do not
  substitute for these.
- Candidate checksums establish file integrity, not code-signing trust.

Before release, record checksums and exact Git revision, inspect licensing
inventory, verify real installable builds and required signatures, and
publish only the reviewed artifacts. Authenticode, Apple notarization,
Android signing and store submissions require the relevant identities and
approval; no signing credentials are created or committed in this project.

### Android signing and upgrades

The development APK is signed with a disposable QA identity and uses the
production package name; it is for isolated CI testing only, not public
distribution. Installing it on a real device can prevent an in-place update
to a production-signed version. If a separate QA build is distributed, use a
distinct package ID and app label, and transfer workbooks via export/import.

For the first public Android release, prefer a single stable app-signing
identity across direct APK and Google Play distribution (with a separate Play
upload identity). See [Google's app signing guide](https://developer.android.com/studio/publish/app-signing).
Before publication, verify an in-place version upgrade preserves an offline
workbook, raw formulas and recalculation; check the app ID, signing certificate
and monotonically increasing version code on both channels. Do not put signing
keys in the source repository, PR artifacts or development workflows.

## v0.2.0 preview scope

Public distribution for the second milestone is Linux ARM64/x64 portable
archives and the browser PWA. The new web and desktop apps open v1 and save
multi-sheet v2 JSON. Mobile candidates still have single-sheet UI and reject v2.
No unsigned Windows, macOS, iOS or Android packages are published.
