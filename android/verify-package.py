#!/usr/bin/env python3
"""Check the exact two JNI ABIs, ELF 16 KiB page compatibility, and notice files."""
import argparse
import struct
import zipfile
from pathlib import Path

ABIS = {"arm64-v8a": 183, "x86_64": 62}
parser = argparse.ArgumentParser()
parser.add_argument("path", type=Path)
parser.add_argument("--unsigned", action="store_true")
args = parser.parse_args()
prefix = "base/" if args.path.suffix == ".aab" else ""

def elf(data, machine):
    assert data[:6] == b"\x7fELF\x02\x01", "not little-endian ELF64"
    assert struct.unpack_from("<H", data, 18)[0] == machine, "wrong ELF machine"
    phoff = struct.unpack_from("<Q", data, 32)[0]
    entsize, count = struct.unpack_from("<HH", data, 54)
    assert entsize >= 56 and count > 0
    assert phoff + count * entsize <= len(data), "invalid program headers"
    loads = 0
    for index in range(count):
        entry = phoff + index * entsize
        if struct.unpack_from("<I", data, entry)[0] != 1:  # PT_LOAD
            continue
        loads += 1
        offset, vaddr = struct.unpack_from("<QQ", data, entry + 8)
        alignment = struct.unpack_from("<Q", data, entry + 48)[0]
        assert alignment >= 16384 and alignment & (alignment - 1) == 0, "ELF segment alignment below 16 KiB"
        assert offset % 16384 == vaddr % 16384, "incompatible page offset"
    assert loads, "missing loadable segments"

with zipfile.ZipFile(args.path) as archive:
    names = archive.namelist()
    expected = {prefix + f"lib/{abi}/libcellweave_jni.so" for abi in ABIS}
    actual = {name for name in names if name.startswith(prefix + "lib/") and name.endswith(".so")}
    assert actual == expected, (actual, expected)
    for abi, machine in ABIS.items():
        name = prefix + f"lib/{abi}/libcellweave_jni.so"
        elf(archive.read(name), machine)
        if not prefix:
            assert archive.getinfo(name).compress_type == zipfile.ZIP_STORED, "APK JNI libraries must be uncompressed"
    for name in ["LICENSE", "THIRD-PARTY-NOTICES.txt", "rust/COPYRIGHT-library.html"]:
        assert archive.read(prefix + "assets/" + name)
    notices = archive.read(prefix + "assets/THIRD-PARTY-NOTICES.txt")
    assert b"serde" in notices and b"Kotlin standard library 2.2.10" in notices
    assert (prefix + ("manifest/AndroidManifest.xml" if prefix else "AndroidManifest.xml")) in names
    if args.unsigned:
        assert not any(n.upper().startswith("META-INF/") and n.upper().endswith((".RSA", ".DSA", ".EC", ".SF")) for n in names), "unexpected signing files"
    assert archive.testzip() is None
print(f"{args.path.name}: both JNI ABIs, 16 KiB ELF page alignment, package CRC and license assets verified")
