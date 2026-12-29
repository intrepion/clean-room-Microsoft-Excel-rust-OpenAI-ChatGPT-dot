#!/usr/bin/env python3
"""UI test for a fresh disposable emulator (never uses a physical device)."""
import argparse
import json
from pathlib import Path
import re
import shlex
import subprocess
import time
import xml.etree.ElementTree as ET

parser = argparse.ArgumentParser()
parser.add_argument("--serial", required=True)
parser.add_argument("--apk", type=Path, required=True)
args = parser.parse_args()
PACKAGE = "com.intrepion.cellweave"
assert re.fullmatch(r"emulator-\d+", args.serial), "Explicit emulator serial required"
ADB = ["adb", "-s", args.serial]

def adb(*parts):
    result = subprocess.run([*ADB, *parts], capture_output=True, text=True, timeout=45)
    if result.returncode:
        print(f"ADB command {parts[0]} failed: {result.stdout.strip()} {result.stderr.strip()}", flush=True)
        raise subprocess.CalledProcessError(result.returncode, parts, output=result.stdout, stderr=result.stderr)
    return result.stdout

def shell(*parts):
    return adb("shell", shlex.join(parts))

assert shell("getprop", "ro.kernel.qemu").strip() == "1", "Refusing a non-emulator"
assert f"package:{PACKAGE}" not in shell("pm", "list", "packages", PACKAGE).splitlines(), "Requires a fresh emulator without this package"
installed = adb("install", "--no-streaming", str(args.apk.resolve()))
print(installed, flush=True)
assert installed.strip().splitlines()[-1] == "Success", "APK installation did not report success"
print(shell("am", "start", "-W", "-n", PACKAGE + "/.MainActivity"), flush=True)
dump_path = "/data/local/tmp/cellweave-ui-smoke.xml"

def find(*, text=None, desc=None, timeout=60):
    deadline = time.monotonic() + timeout
    last = []
    while time.monotonic() < deadline:
        try:
            shell("rm", "-f", dump_path)
            shell("uiautomator", "dump", dump_path)
            root = ET.fromstring(adb("exec-out", "cat", dump_path))
            last = [(node.attrib.get("text", ""), node.attrib.get("content-desc", "")) for node in root.iter("node")
                    if node.attrib.get("package") == PACKAGE]
            for node in root.iter("node"):
                if node.attrib.get("package") != PACKAGE:
                    continue
                # Android may trim trailing layout whitespace in empty-cell labels.
                actual_text = node.attrib.get("text", "")
                if (text is None or actual_text.rstrip() == text.rstrip()) and (desc is None or node.attrib.get("content-desc") == desc):
                    return node
        except (ET.ParseError, subprocess.CalledProcessError, subprocess.TimeoutExpired):
            pass
        time.sleep(0.5)
    raise AssertionError(f"Missing UI element: text={text!r}, description={desc!r}; app labels={last[:40]!r}")

def tap(*, text=None, desc=None):
    node = find(text=text, desc=desc)
    coords = [int(n) for n in re.findall(r"-?\d+", node.attrib["bounds"])]
    assert len(coords) == 4
    x1, y1, x2, y2 = coords
    assert x2 > x1 and y2 > y1
    shell("input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))

def type_formula(value, *, replace_one=False):
    tap(desc="Selected cell formula or value")
    if replace_one:
        shell("input", "keyevent", "KEYCODE_MOVE_END")
        shell("input", "keyevent", "KEYCODE_DEL")
    shell("input", "text", value)
    tap(desc="Apply cell edit")

find(text="A1: ")
type_formula("4")
find(text="A1: 4")
tap(desc="Select cell to the right")
find(text="B1: ")
type_formula("=A1*3")
find(text="B1: 12")
tap(desc="Select cell to the left")
find(text="A1: 4")
type_formula("7", replace_one=True)
find(text="A1: 7")
tap(desc="Select cell to the right")
find(text="B1: 21")
shell("am", "force-stop", PACKAGE)
shell("am", "start", "-W", "-n", PACKAGE + "/.MainActivity")
find(text="A1: 7")
tap(desc="Select cell to the right")
find(text="B1: 21")
find(text="=A1*3", desc="Selected cell formula or value")
saved = json.loads(shell("run-as", PACKAGE, "cat", "files/workbook.json"))
assert saved["version"] == 2 and dict(saved["sheets"][0]["cells"]) == {"A1": "7", "B1": "=A1*3"}, "Persisted workbook inputs changed"
tap(desc="Add worksheet")
tap(desc="Worksheet name")
shell("input", "text", "Forecast")
tap(text="SAVE")
find(text="A1: ")
type_formula("=Sheet1!A1*2")
find(text="A1: 14")
tap(desc="Cell formatting")
tap(text="Currency")
find(text="A1: $14.00")
tap(desc="Undo")
find(text="A1: 14")
tap(desc="Redo")
find(text="A1: $14.00")
tap(desc="Worksheet Sheet1")
find(text="A1: 7")
type_formula("8", replace_one=True)
find(text="A1: 8")
tap(desc="Worksheet Forecast")
find(text="A1: $16.00")
shell("am", "force-stop", PACKAGE)
shell("am", "start", "-W", "-n", PACKAGE + "/.MainActivity")
find(text="A1: 8")
tap(desc="Worksheet Forecast")
find(text="A1: $16.00")
find(text="=Sheet1!A1*2", desc="Selected cell formula or value")
saved = json.loads(shell("run-as", PACKAGE, "cat", "files/workbook.json"))
assert len(saved["sheets"]) == 2
assert [s["name"] for s in saved["sheets"]] == ["Sheet1", "Forecast"]
assert dict(saved["sheets"][1]["cells"]) == {"A1": "=Sheet1!A1*2"}

print("Android emulator native UI smoke: cross-sheet edits, formatted values, undo/redo, recalculation and relaunch persistence passed.")
