"""Collect the resolved dependency manifest and distributed license texts."""
import argparse
import json
import pathlib
import re
import shutil
import subprocess

root = pathlib.Path(__file__).resolve().parent.parent
parser = argparse.ArgumentParser()
parser.add_argument("output", type=pathlib.Path)
parser.add_argument("--package", choices=["cellweave-desktop", "cellweave-mobile"], default="cellweave-desktop")
parser.add_argument("--target")
args = parser.parse_args()
out = args.output.resolve()
out.mkdir(parents=True, exist_ok=True)
host = next(line.split(": ", 1)[1] for line in subprocess.check_output(
    ["rustc", "-vV"], text=True, cwd=root).splitlines() if line.startswith("host: "))
command = ["cargo", "metadata", "--locked", "--format-version=1",
           "--filter-platform", args.target or host]
if args.package == "cellweave-desktop":
    command.extend(["--features", "cellweave-desktop/native"])
metadata = json.loads(subprocess.check_output(command, cwd=root, text=True))
packages = {p["id"]: p for p in metadata["packages"]}
nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
entry = next(p["id"] for p in packages.values() if p["name"] == args.package and p["source"] is None)
pending, visited, report = [entry], set(), []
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
    if package["name"].startswith("accesskit") and (package["repository"] or "").lower().rstrip("/") == "https://github.com/accesskit/accesskit":
        for notice in (root / "packaging" / "notices" / "accesskit").iterdir():
            if notice.is_file():
                shutil.copyfile(notice, dest / notice.name)
    record = {k: package[k] for k in ("name", "version", "license", "license_file", "repository")}
    record["copied_files"] = sorted(p.name for p in dest.iterdir())
    report.append(record)
(out / "manifest.json").write_text(json.dumps(sorted(report, key=lambda p: (p["name"], p["version"])),
                                               indent=2) + "\n", encoding="utf-8")
rust_docs = pathlib.Path(subprocess.check_output(["rustc", "--print", "sysroot"], cwd=root, text=True).strip()) / "share" / "doc" / "rust"
rust_dest = out / "rust"
rust_dest.mkdir(exist_ok=True)
shutil.copyfile(rust_docs / "COPYRIGHT-library.html", rust_dest / "COPYRIGHT-library.html")
shutil.copytree(rust_docs / "licenses", rust_dest / "licenses", dirs_exist_ok=True)
if args.package == "cellweave-desktop":
    font_notice = root / "crates/cellweave-desktop/assets/Liberation-Sans-OFL.txt"
    shutil.copyfile(font_notice, out / font_notice.name)
print(f"Inventoried {len(report)} dependencies; release license review remains required.")
