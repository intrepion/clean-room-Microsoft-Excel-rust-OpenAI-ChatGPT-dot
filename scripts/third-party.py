"""Collect the resolved dependency manifest and distributed license texts."""
import json
import pathlib
import re
import shutil
import subprocess
import sys

root = pathlib.Path(__file__).resolve().parent.parent
out = pathlib.Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)
host = next(line.split(": ", 1)[1] for line in subprocess.check_output(
    ["rustc", "-vV"], text=True, cwd=root).splitlines() if line.startswith("host: "))
command = ["cargo", "metadata", "--locked", "--format-version=1",
           "--filter-platform", host, "--features", "cellweave-desktop/native"]
metadata = json.loads(subprocess.check_output(command, cwd=root, text=True))
packages = {p["id"]: p for p in metadata["packages"]}
nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
desktop = next(p["id"] for p in packages.values() if p["name"] == "cellweave-desktop" and p["source"] is None)
pending, visited, report = [desktop], set(), []
while pending:
    ident = pending.pop()
    if ident in visited:
        continue
    visited.add(ident)
    package = packages[ident]
    # Ignore dev-only dependencies; include runtime and build dependencies conservatively.
    pending.extend(dep["pkg"] for dep in nodes[ident]["deps"]
                   if any(k["kind"] != "dev" for k in dep["dep_kinds"]))
    if package["source"] is None:
        continue
    dest = out / f'{package["name"]}-{package["version"]}'
    dest.mkdir(exist_ok=True)
    source = pathlib.Path(package["manifest_path"]).parent
    candidates = set()
    if package["license_file"]:
        candidates.add(source / package["license_file"])
    candidates.update(p for p in source.iterdir() if p.is_file() and
                      re.match(r'(?i)^(licen[cs]e|copying|copyright|notice|ofl|unlicense)', p.name))
    for p in sorted(candidates):
        if p.is_file():
            shutil.copyfile(p, dest / p.name)
    record = {k: package[k] for k in ("name", "version", "license", "license_file", "repository")}
    record["copied_files"] = sorted(p.name for p in dest.iterdir())
    report.append(record)
(out / "manifest.json").write_text(json.dumps(sorted(report, key=lambda p: (p["name"], p["version"])),
                                               indent=2) + "\n", encoding="utf-8")
print(f"Inventoried {len(report)} dependencies; release license review remains required.")
