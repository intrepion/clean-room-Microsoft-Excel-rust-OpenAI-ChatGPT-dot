#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$(pwd)"
arch="$(uname -m)"
case "$arch" in arm64) label=arm64 ;; x86_64) label=x64 ;; *) exit 1 ;; esac
work="$(mktemp -d "$root/target/macos-package.XXXXXXXX")"
out="$root/target/packages"
app="$work/Cellweave.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$out"
export MACOSX_DEPLOYMENT_TARGET=12.0
cargo build --locked --release -p cellweave-desktop --features native
cp target/release/cellweave "$app/Contents/MacOS/"
cp packaging/macos/Info.plist "$app/Contents/"
cp LICENSE "$app/Contents/Resources/"
python3 scripts/third-party.py "$app/Contents/Resources/third-party"
plutil -lint "$app/Contents/Info.plist"
# Ad-hoc signature is for verification only, never a notarized public release.
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
file "$app/Contents/MacOS/cellweave" | tee "$out/macos-$label-architecture.txt"
test "$(lipo -archs "$app/Contents/MacOS/cellweave")" = "$arch"
ln -s /Applications "$work/Applications"
image="$out/Cellweave-macos-$label-candidate.dmg"
hdiutil create -volname Cellweave -srcfolder "$work" -format UDZO -ov "$image"
mount="$(mktemp -d "$root/target/mount.XXXXXXXX")"
hdiutil attach "$image" -nobrowse -readonly -mountpoint "$mount"
trap 'hdiutil detach "$mount" || true; rmdir "$mount" || true' EXIT
codesign --verify --deep --strict "$mount/Cellweave.app"
"$mount/Cellweave.app/Contents/MacOS/cellweave" --smoke-test
(cd "$out"; shasum -a 256 "$(basename "$image")" > "$(basename "$image").sha256")
