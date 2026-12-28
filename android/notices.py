#!/usr/bin/env python3
"""Bundle original license and exact locked Rust dependency notices."""
import json
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
OUT = Path(sys.argv[1]).resolve()
OUT.mkdir(parents=True, exist_ok=True)
shutil.copyfile(ROOT / "LICENSE", OUT / "LICENSE")
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", "aarch64-linux-android"], cwd=ROOT
))
packages = {item["id"]: item for item in meta["packages"]}
nodes = {item["id"]: item for item in meta["resolve"]["nodes"]}
stack = [item["id"] for item in packages.values() if item["name"] == "cellweave-mobile" and item["source"] is None]
seen = set()
while stack:
    package = stack.pop()
    if package not in seen:
        seen.add(package)
        stack.extend(nodes[package]["dependencies"])
parts = [
    "Cellweave third-party notices\n",
    "Original source: MIT (see LICENSE).\n",
    "Rust crate licenses below are copied from the exact Cargo.lock sources reachable from cellweave-mobile."
    " Build-time crates are listed conservatively as well.\n",
    "Rust standard library/compiler-runtime notices: rust/COPYRIGHT-library.html and rust/licenses/.\n",
    "Kotlin standard library is Apache License 2.0; Android's built-in Kotlin plugin supplies it."
    " Copyright JetBrains and contributors. https://kotlinlang.org/ and https://github.com/JetBrains/kotlin.\n",
]
for item in sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: (p["name"], p["version"])):
    directory = Path(item["manifest_path"]).parent
    notices = sorted(
        path for path in directory.iterdir() if path.is_file()
        and path.name.upper().startswith(("LICENSE", "NOTICE", "COPYRIGHT", "UNLICENSE"))
    )
    if not notices:
        raise SystemExit("Missing license text: " + item["name"])
    parts.append(f"\n=== {item['name']} {item['version']} ({item['license']}) ===\n")
    for path in notices:
        parts.extend((f"\n--- {path.name} ---\n", path.read_text(encoding="utf-8")))
kotlin = ROOT / 'android' / 'licenses' / 'kotlin-2.2.10'
parts.append('\n=== Kotlin standard library 2.2.10 (Apache-2.0) ===\nOfficial tag: https://github.com/JetBrains/kotlin/tree/v2.2.10/license\n')
for path in sorted(kotlin.iterdir()):
    parts.extend((f'\n--- {path.name} ---\n', path.read_text(encoding='utf-8')))
(OUT / "THIRD-PARTY-NOTICES.txt").write_text("\n".join(parts), encoding="utf-8")
sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], cwd=ROOT, text=True).strip())
docs = sysroot / "share" / "doc" / "rust"
target = OUT / "rust"
target.mkdir(exist_ok=True)
shutil.copyfile(docs / "COPYRIGHT-library.html", target / "COPYRIGHT-library.html")
shutil.copytree(docs / "licenses", target / "licenses", dirs_exist_ok=True)
