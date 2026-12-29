"""Validate artifact integrity after downloading all native candidate artifacts.

Build jobs verify actual installed/extracted payloads. This script verifies
the exact artifact set and SHA-256 files after crossing the runner boundary.
It never installs anything or extracts an untrusted archive onto disk.
"""
import argparse
import hashlib
import json
import pathlib
import re

parser = argparse.ArgumentParser()
parser.add_argument("directory", type=pathlib.Path)
parser.add_argument("--commit", required=True)
parser.add_argument("--defer-apple-arm64", action="store_true",
                    help="Explicitly defer Apple silicon desktop and iOS only")
args = parser.parse_args()
if not re.fullmatch("[0-9a-f]{40}", args.commit):
    raise SystemExit("Expected a full Git SHA")
expected = {
    "Cellweave-windows-x64-setup.exe",
    "Cellweave-windows-arm64-setup.exe",
    "Cellweave-macos-x64-candidate.dmg",
    "Cellweave-macos-arm64-candidate.dmg",
    "Cellweave-linux-x64.tar.gz",
    "Cellweave-linux-arm64.tar.gz",
    "Cellweave-ios-unsigned.xcarchive.tar.gz",
    "Cellweave-android-debug.apk",
    "Cellweave-android-release-unsigned.apk",
    "Cellweave-android-release-unsigned.aab",
}
deferred = {"Cellweave-macos-arm64-candidate.dmg", "Cellweave-ios-unsigned.xcarchive.tar.gz"} if args.defer_apple_arm64 else set()
expected -= deferred
for name in deferred:
    if any(args.directory.rglob(name)):
        raise SystemExit(f"Unexpected deferred artifact {name}; request full verification instead")
results = []
for name in sorted(expected):
    files = list(args.directory.rglob(name))
    if len(files) != 1:
        raise SystemExit(f"Expected exactly one {name}; found {len(files)}")
    path = files[0]
    checksum = path.with_name(name + ".sha256").read_text(encoding="ascii").split()
    if len(checksum) != 2 or checksum[1].lstrip("*") != name:
        raise SystemExit(f"Malformed checksum record for {name}")
    with path.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    if checksum[0].lower() != digest:
        raise SystemExit(f"Integrity mismatch for {name}")
    if not path.stat().st_size:
        raise SystemExit(f"Empty artifact {name}")
    results.append({"file": name, "sha256": digest, "bytes": path.stat().st_size})
print(json.dumps({"commit": args.commit, "verified": results, "deferred": sorted(deferred)}, indent=2))
