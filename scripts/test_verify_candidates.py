"""Strict artifact checks for the routine and opt-in Apple build sets."""
import hashlib
import json
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("verify-candidates.py")
ROUTINE = {
    "Cellweave-windows-x64-setup.exe", "Cellweave-windows-arm64-setup.exe",
    "Cellweave-macos-x64-candidate.dmg", "Cellweave-linux-x64.tar.gz",
    "Cellweave-linux-arm64.tar.gz", "Cellweave-android-debug.apk",
    "Cellweave-android-release-unsigned.apk", "Cellweave-android-release-unsigned.aab",
}
APPLE = {"Cellweave-macos-arm64-candidate.dmg", "Cellweave-ios-unsigned.xcarchive.tar.gz"}


class CandidateTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def fixture(self, names):
        for name in names:
            data = name.encode()
            (self.root / name).write_bytes(data)
            (self.root / (name + ".sha256")).write_text(
                hashlib.sha256(data).hexdigest() + "  " + name + "\n")

    def verify(self, defer=False):
        return subprocess.run([sys.executable, str(SCRIPT), str(self.root),
                               "--commit", "a" * 40] + (["--defer-apple-arm64"] if defer else []),
                              capture_output=True, text=True)

    def test_routine(self):
        self.fixture(ROUTINE)
        result = self.verify(True)
        self.assertEqual(result.returncode, 0, result.stderr)
        manifest = json.loads(result.stdout)
        self.assertEqual(set(manifest["deferred"]), APPLE)
        self.assertEqual({row["file"] for row in manifest["verified"]}, ROUTINE)
        self.assertNotEqual(self.verify().returncode, 0)

    def test_full(self):
        self.fixture(ROUTINE | APPLE)
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["deferred"], [])
        self.assertNotEqual(self.verify(True).returncode, 0)

    def test_non_apple_missing_and_corrupt_never_pass(self):
        self.fixture(ROUTINE - {"Cellweave-linux-x64.tar.gz"})
        self.assertNotEqual(self.verify(True).returncode, 0)
        self.fixture({"Cellweave-linux-x64.tar.gz"})
        (self.root / "Cellweave-linux-x64.tar.gz").write_bytes(b"wrong")
        self.assertNotEqual(self.verify(True).returncode, 0)

    def test_workflow_matrix_matches_artifact_policy(self):
        workflow = SCRIPT.parent.parent / ".github/workflows/native-candidates.yml"
        source = workflow.read_text()
        self.assertIn("default: false", source)
        match = re.search(
            r"include: \$\{\{ fromJSON\(inputs\.apple_arm64 && '([^']+)' \|\| '([^']+)'\) \}\}", source)
        self.assertIsNotNone(match)
        full, routine = (json.loads(value) for value in match.groups())
        self.assertEqual({row["platform"] for row in routine},
                         {"windows-x64", "windows-arm64", "macos-x64", "linux-x64", "linux-arm64"})
        self.assertEqual([row for row in full if row not in routine],
                         [{"platform": "macos-arm64", "runner": "macos-latest"}])
        self.assertIn("APPLE_ARM64" + ": ${{ inputs.apple_arm64 && 'true' || 'false' }}", source)
