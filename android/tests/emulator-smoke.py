#!/usr/bin/env python3
"""UI test for a fresh disposable emulator (never uses a physical device)."""
import argparse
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

def adb(*parts, check=True):
    return subprocess.run([*ADB, *parts], check=check, capture_output=True, text=True).stdout

def shell(*parts):
    return adb("shell", shlex.join(parts))

assert shell("getprop", "ro.kernel.qemu").strip() == "1", "Refusing a non-emulator"
assert not shell("pm", "path", PACKAGE).startswith("package:"), "Requires a fresh emulator without this package"
adb("install", str(args.apk.resolve()))
shell("am", "start", "-W", "-n", PACKAGE + "/.MainActivity")
dump_path = "/data/local/tmp/cellweave-ui-smoke.xml"

def find(*, text=None, desc=None, timeout=25):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            shell("uiautomator", "dump", dump_path)
            root = ET.fromstring(adb("exec-out", "cat", dump_path))
            for node in root.iter("node"):
                if (text is None or node.attrib.get("text") == text) and (desc is None or node.attrib.get("content-desc") == desc):
                    return node
        except (ET.ParseError, subprocess.CalledProcessError):
            pass
        time.sleep(0.5)
    raise AssertionError(f"Missing UI element: text={text!r}, description={desc!r}")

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
print("Android emulator native UI smoke: formula edits, recalculation, and process-relaunch persistence passed.")
