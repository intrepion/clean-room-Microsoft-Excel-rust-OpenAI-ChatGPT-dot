#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-$PWD/target}"
# Linux/macOS host exercise the exact Swift bridge linked to the real Rust library.
CARGO_TARGET_DIR="$target" cargo build --locked --release -p cellweave-mobile
mkdir -p "$target/cellweave-ios-host"
swiftc -swift-version 6 -I "$PWD/ios/Bridge" \
    ios/Cellweave/Workbook.swift ios/Tests/BridgeSmoke.swift \
    "$target/release/libcellweave_mobile.a" -o "$target/cellweave-ios-host/bridge-smoke"
"$target/cellweave-ios-host/bridge-smoke"
