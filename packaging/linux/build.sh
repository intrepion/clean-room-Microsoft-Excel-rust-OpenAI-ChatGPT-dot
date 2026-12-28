#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
arch="$(uname -m)"
case "$arch" in
  aarch64) label=arm64; tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158; runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  x86_64) label=x64; tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0; runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  *) echo "Unsupported architecture: $arch" >&2; exit 1 ;;
esac
root="$(pwd)"
work="$(mktemp -d "$root/target/appimage.XXXXXXXX")"
out="$root/target/packages"
mkdir -p "$out" "$work/Cellweave.AppDir/usr/bin" "$work/Cellweave.AppDir/usr/share/doc/cellweave"
app="$work/Cellweave.AppDir"
cargo build --locked --release -p cellweave-desktop --features native
install -m 755 target/release/cellweave "$app/usr/bin/cellweave"
install -m 755 packaging/linux/AppRun "$app/AppRun"
cp packaging/linux/Cellweave.desktop packaging/linux/cellweave.svg "$app/"
cp LICENSE "$app/usr/share/doc/cellweave/"
python3 scripts/third-party.py "$app/usr/share/doc/cellweave/third-party"
# A runtime-free portable alternative for distributions without FUSE.
tar -czf "$out/Cellweave-linux-$label.tar.gz" -C "$work" Cellweave.AppDir
mkdir -p "$work/portable-check"
tar -xzf "$out/Cellweave-linux-$label.tar.gz" -C "$work/portable-check"
"$work/portable-check/Cellweave.AppDir/AppRun" --smoke-test
if [ "${CELLWEAVE_RENDER_SMOKE:-0}" = 1 ]; then
  mkdir -m 700 "$work/xdg-runtime"
  XDG_RUNTIME_DIR="$work/xdg-runtime" WGPU_BACKEND=vulkan "$work/portable-check/Cellweave.AppDir/AppRun" --render-smoke-test
fi
(cd "$out"; sha256sum "Cellweave-linux-$label.tar.gz" > "Cellweave-linux-$label.tar.gz.sha256")
# AppImage runtime includes statically linked LGPL libfuse. Build and test
# only in disposable/local workspaces until the redistribution review.
curl --fail --location --retry 3 "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage" -o "$work/appimagetool"
curl --fail --location --retry 3 "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch" -o "$work/runtime"
echo "$tool_sha  $work/appimagetool" | sha256sum --check
echo "$runtime_sha  $work/runtime" | sha256sum --check
chmod +x "$work/appimagetool"
(cd "$work"; ./appimagetool --appimage-extract >/dev/null)
ARCH="$arch" "$work/squashfs-root/AppRun" --runtime-file "$work/runtime" "$app" "$work/Cellweave-linux-$label.AppImage"
# FUSE is unavailable on hosted CI. Execute the exact package using extract-and-run.
APPIMAGE_EXTRACT_AND_RUN=1 "$work/Cellweave-linux-$label.AppImage" --smoke-test
file "$app/usr/bin/cellweave" | tee "$out/linux-$label-architecture.txt"
case "$arch" in
  aarch64) grep -E 'ARM aarch64' "$out/linux-$label-architecture.txt" ;;
  x86_64) grep -E 'x86-64' "$out/linux-$label-architecture.txt" ;;
esac
(cd "$work"; sha256sum "Cellweave-linux-$label.AppImage")
echo "AppImage smoke verified; binary retained only in $work pending runtime licensing review."
