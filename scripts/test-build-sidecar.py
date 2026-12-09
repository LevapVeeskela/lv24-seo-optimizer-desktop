import hashlib
import json
import subprocess
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

spec = importlib.util.spec_from_file_location("build_sidecar", Path(__file__).with_name("build-sidecar.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class WheelValidation(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.wheel = Path(self.tmp.name) / "lv24_seo-0.18.0-py3-none-any.whl"

    def create(self, name="lv24-seo", version="0.18.0", duplicate=False):
        with zipfile.ZipFile(self.wheel, "w") as z:
            z.writestr("lv24_seo-0.18.0.dist-info/METADATA", f"Name: {name}\nVersion: {version}\n")
            if duplicate:
                z.writestr("other.dist-info/METADATA", "Name: other\nVersion: 0.18.0\n")
        return hashlib.sha256(self.wheel.read_bytes()).hexdigest()

    def test_valid(self):
        module._validate_wheel(self.wheel, self.create(), "0.18.0")

    def test_tampered(self):
        digest = self.create()
        with self.wheel.open("ab") as f:
            f.write(b"tamper")
        with self.assertRaisesRegex(SystemExit, "mismatch"):
            module._validate_wheel(self.wheel, digest, "0.18.0")

    def test_wrong_name(self):
        with self.assertRaisesRegex(SystemExit, "name/version"):
            module._validate_wheel(self.wheel, self.create(name="other"), "0.18.0")

    def test_wrong_version(self):
        with self.assertRaisesRegex(SystemExit, "name/version"):
            module._validate_wheel(self.wheel, self.create(version="0.17.0"), "0.18.0")

    def test_duplicate_metadata(self):
        with self.assertRaisesRegex(SystemExit, "inventory"):
            module._validate_wheel(self.wheel, self.create(duplicate=True), "0.18.0")

    def test_missing_digest(self):
        with self.assertRaisesRegex(SystemExit, "64 hex"):
            module._validate_wheel(self.wheel, "", "0.18.0")

    def test_bad_zip(self):
        self.wheel.write_bytes(b"not a wheel")
        with self.assertRaisesRegex(SystemExit, "invalid engine wheel"):
            module._validate_wheel(self.wheel, hashlib.sha256(self.wheel.read_bytes()).hexdigest(), "0.18.0")


class OutputSafety(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name).resolve()
        self.out = self.root / "output"
        self.marker = self.root / "keep.txt"
        self.marker.write_text("untouched", encoding="utf-8")
        self.addCleanup(lambda: self.assertEqual(self.marker.read_text(), "untouched"))

    def test_refuses_nonstandard_names_before_cleanup(self):
        with patch.object(module.shutil, "which", return_value="uv"):
            for name in ("..", ".", "../other", "other", r"..\other", "NUL"):
                with self.subTest(name=name), self.assertRaises(SystemExit):
                    module.main(["--name", name, "--out", str(self.out), "--dry-run"])
        self.assertFalse(self.out.exists())

    def test_dry_run_does_not_create_output(self):
        with patch.object(module.shutil, "which", return_value="uv"):
            self.assertEqual(module.main(["--out", str(self.out), "--dry-run"]), 0)
        self.assertFalse(self.out.exists())

    def test_refuses_to_delete_unrecognized_nonempty_directory(self):
        app = self.out / module.DEFAULT_NAME
        app.mkdir(parents=True)
        marker = app / "unrelated.txt"
        marker.write_text("preserve", encoding="utf-8")
        with patch.object(module.shutil, "which", return_value="uv"), patch.object(
            module, "_probe_skills", side_effect=AssertionError("unexpected build")
        ):
            with self.assertRaisesRegex(SystemExit, "not a recognized sidecar"):
                module.main(["--out", str(self.out)])
        self.assertEqual(marker.read_text(), "preserve")

    def test_refuses_redirected_sidecar_directory(self):
        app = self.out / module.DEFAULT_NAME
        self.out.mkdir()
        original = Path.is_symlink
        def is_symlink(path):
            return path == app or original(path)
        with patch.object(Path, "is_symlink", is_symlink), patch.object(
            module.shutil, "which", return_value="uv"
        ):
            with self.assertRaisesRegex(SystemExit, "redirected"):
                module.main(["--out", str(self.out)])

    def test_version_smoke_rejects_malformed_or_other_engine(self):
        for payload in ([], {"ok": True, "data": []},
                        {"ok": True, "data": {"name": "other", "version": "0.18.0"}}):
            with self.subTest(payload=payload):
                result = subprocess.CompletedProcess([], 0, stdout=json.dumps(payload))
                with patch.object(module, "_run", return_value=result):
                    with self.assertRaisesRegex(SystemExit, "version smoke test failed"):
                        module._smoke(self.out / "fake", "0.18.0", {}, False)


if __name__ == "__main__":
    unittest.main()
