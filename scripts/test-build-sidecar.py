import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest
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


if __name__ == "__main__":
    unittest.main()
