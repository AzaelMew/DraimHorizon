"""Protect launcher identity and route data access through the migration."""
from pathlib import Path
import re
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]
BUNDLE = ROOT / "mixins/draimhorizon"


class BundleIdentityTests(unittest.TestCase):
    def test_archive_runtime_and_new_storage_use_the_same_identity(self):
        manifest = tomllib.loads((BUNDLE / "horizon-mixin.toml").read_text(encoding="utf-8"))
        runtime = (BUNDLE / "runtime.rs").read_text(encoding="utf-8")
        identity = re.search(r'pub const ID: &str = "([^"]+)";', runtime).group(1)
        self.assertEqual(identity, manifest["mod"]["id"])
        self.assertEqual(identity, BUNDLE.name)
        self.assertIn("pub const SETTINGS_ID: &str = ID;", runtime)

    def test_all_native_settings_and_user_data_calls_use_migrated_storage(self):
        calls = 0
        data_calls = 0
        pattern = r"\.native_(?:setting|set_setting)\s*\(\s*([^,)]+)"
        for source in BUNDLE.rglob("*.rs"):
            text = source.read_text(encoding="utf-8")
            self.assertNotRegex(text, r"\.native_data_dir\s*\(", msg=str(source.relative_to(ROOT)))
            data_calls += text.count(".draim_data_dir()")
            for call in re.finditer(pattern, text):
                calls += 1
                with self.subTest(source=str(source.relative_to(ROOT)), call=call.group(0)):
                    self.assertIn(call.group(1).strip(), (
                        "claims::SETTINGS_ID", "crate::game::claim_borders::SETTINGS_ID"))
        self.assertGreater(calls, 0)
        self.assertGreater(data_calls, 0)


if __name__ == "__main__":
    unittest.main()
