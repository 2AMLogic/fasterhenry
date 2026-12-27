"""Exercise the project's /repo:release version source with Cargo offline."""

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class ReleaseVersionTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        (self.root / "tools").mkdir()
        shutil.copy(ROOT / "tools/release_version.py", self.root / "tools")
        policy = (ROOT / ".repo/release-policy.md").read_text()
        self.commands = dict(re.findall(r"^- (read|bump): `([^`]+)`$", policy, re.M))
        (self.root / "Cargo.toml").write_text(
            '[workspace]\nresolver = "2"\nmembers = ["fasterhenry", "fasterhenry-cli", "fasterhenry-wasm"]\n'
            '[workspace.package]\nversion = "0.2.1"\n'
            '[workspace.metadata]\nexample = "0.2.1"  # keep\n'
            '[workspace.dependencies]\nfasterhenry = { path = "fasterhenry", version = "0.2.1" }\n'
        )
        for name, dependencies in [
            ("fasterhenry", ""),
            ("fasterhenry-cli", "fasterhenry.workspace = true\n"),
            ("fasterhenry-wasm", 'fasterhenry.workspace = true\nfasterhenry-cli = { version = "0.2.1", path = "../fasterhenry-cli" }\n'),
        ]:
            member = self.root / name
            (member / "src").mkdir(parents=True)
            (member / "src/lib.rs").touch()
            (member / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion.workspace = true\n[dependencies]\n{dependencies}'
            )
        self.run_command("cargo", "generate-lockfile")

    def run_command(self, *args, check=True):
        return subprocess.run(
            args, cwd=self.root, check=check, capture_output=True, text=True,
            env={**os.environ, "CARGO_NET_OFFLINE": "true"},
        )

    def test_minor_release_updates_both_requirements_and_the_lock(self):
        self.assertEqual(self.run_command("sh", "-c", self.commands["read"]).stdout.strip(), "0.2.1")
        self.run_command("sh", "-c", self.commands["bump"], "_", "0.3.0")
        graph = self.run_command("cargo", "metadata", "--format-version", "1", "--locked")
        packages = json.loads(graph.stdout)["packages"]
        self.assertEqual([p["version"] for p in packages], ["0.3.0"] * 3)
        self.assertEqual([d["req"] for p in packages for d in p["dependencies"]], ["^0.3.0"] * 3)
        self.assertIn('example = "0.2.1"  # keep', (self.root / "Cargo.toml").read_text())
        self.assertEqual(self.run_command("sh", "-c", self.commands["read"]).stdout.strip(), "0.3.0")

    def test_cargo_rejection_restores_release_files(self):
        files = list(self.root.rglob("Cargo.toml")) + [self.root / "Cargo.lock"]
        before = {p: p.read_bytes() for p in files}
        result = self.run_command("sh", "-c", self.commands["bump"], "_", "invalid", check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(before, {p: p.read_bytes() for p in files})


if __name__ == "__main__":
    unittest.main()
