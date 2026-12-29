# Cellweave for iOS and iPadOS

Native SwiftUI multi-sheet editor backed by the same Rust formula engine and
portable version 1–7 workbook codec as the web app. No WebView and no separate
formula implementation.

- Touch or VoiceOver-select a visible cell. Enter a literal or expression in the
  formula field and tap Apply; computed values update, formulas remain editable.
- Page by 24 rows/12 columns or jump to any address through XFD1048576.
  Only a bounded 288-cell viewport is queried at a time.
- The Workbook menu opens/saves portable JSON or imports/exports CSV and XLSX using the
  system Files picker. CSV export is values-only. Inputs over 8 MiB are rejected;
  failed imports leave the current workbook intact. CSV replaces only the active worksheet.
- Applied edits are saved atomically in the app's private Application Support
  directory. Relaunch restores the last successful local save. The UI reports
  persistence errors instead of claiming a save succeeded. Export a portable
  workbook before replacing the current document with a new/imported one.
- Single-window, main-thread bridge; UI test mode uses a separate local save.
  Native SwiftUI controls preserve keyboard/touch accessibility and platform
  integration. A custom Metal grid is not necessary for this bounded editor;
  future charts or dense GPU visualization can use Metal when justified.

## Build on macOS

Use a selected stable Xcode installation with iOS SDK and an available simulator.
The reproducible scripts use that SDK rather than hard-coding an Xcode version.
The app deploys to iOS/iPadOS 17.0 or later. Install Rust *toolchain targets* if
not already present (no new third-party dependencies):

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
# Intel Mac simulator only: rustup target add x86_64-apple-ios
ios/build.sh simulator
ios/build.sh archive
```

The simulator app lands under
`target/cellweave-ios-iphonesimulator/Build/Products/Debug-iphonesimulator/Cellweave.app`.
The archive is `target/Cellweave.xcarchive`. The archive is **unsigned**, not
an installable iPhone IPA: device installation, TestFlight and App Store
distribution require appropriate Apple signing/provisioning and export. The
script does not sign, publish, or manage signing identities.

For an existing simulator, select its UDID from:

```sh
xcrun simctl list devices available
ios/build.sh test <UDID>
```

The UI test launches the native app, applies a number and formula, checks a
computed value and the saved raw formula after relaunch, then jumps to the last
supported address. The test uses a separate app-private workbook file.

## Host bridge smoke test

On Linux or macOS with Swift 6 and the checked-in Rust toolchain:

```sh
ios/host-test.sh
```

This compiles and links the actual release Rust static library into a Swift
executable and checks formula evaluation, exact portable v1 save/reopen, CSV,
malformed workbook rejection, and address bounds. On Linux the SwiftUI target
cannot be built or run; actual SDK compilation, simulator UI checks, device
testing and signing remain separate gates.

## v0.12 editing

Worksheet tabs support add, select, rename, delete and reorder; undo/redo
operate on the shared workbook during the current editing session. The format
controls change bold, fills and number formats without changing formulas.
Charts expose calculated series in a bounded native data preview and support
adding basic chart types; imported advanced chart definitions remain intact.
JSON v1–v7 and XLSX use the same Rust codecs as web and desktop. XLSX advanced
chart and pivot snapshot boundaries are documented in docs/xlsx.md.

Routine CI defers Apple silicon and iOS simulator/archive builds by owner
request; the Swift/Rust host smoke can run on Linux without Xcode and is not
a substitute for iOS UI verification.
