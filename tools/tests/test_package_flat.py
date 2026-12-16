"""The flat packages the current Horizon and Sunrise launchers install (the old layout is refused)."""
import argparse
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import tempfile
import tomllib
import unittest
import zipfile

TOOLS = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("package_flat", TOOLS / "package_flat.py")
package_flat = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package_flat)

ROOT = package_flat.ROOT
ENTRY = {"horizon": "horizon_mod", "sunrise": "sunrise_mod"}
EXTENSION = {"horizon": "hmod", "sunrise": "smod"}
# Horizon keeps networking game-side; Sunrise has an independently checked public registry route.
NETWORK_DEPENDENCIES = ("ring", "rustls", "ureq")

def load_sunrise(platform):
    """tools/sunrise.py selects its product when it is imported, so load a copy per platform."""
    saved = os.environ.get("DRAIM_TARGET")
    os.environ["DRAIM_TARGET"] = platform
    try:
        spec = importlib.util.spec_from_file_location(f"sunrise_{platform}", TOOLS / "sunrise.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    finally:
        if saved is None:
            os.environ.pop("DRAIM_TARGET")
        else:
            os.environ["DRAIM_TARGET"] = saved
    return module

class FlatPackageTests(unittest.TestCase):
    """Generate each platform's project into a scratch tree: the real target/ may be in use by a launcher build."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.packages = {}
        for platform in ("horizon", "sunrise"):
            sunrise = load_sunrise(platform)
            root = Path(cls.tmp.name) / platform
            (root / "target").mkdir(parents=True)
            shutil.copyfile(ROOT / "LICENSE", root / "LICENSE")
            shutil.copyfile(ROOT / "Cargo.toml", root / "Cargo.toml")

            def run_smod(command, _sunrise=sunrise, **kwargs):
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                    _sunrise.command_smod(argparse.Namespace(sunrise=None))

            saved = package_flat.ROOT, package_flat.subprocess.run, sunrise.OUT
            package_flat.ROOT, package_flat.subprocess.run, sunrise.OUT = root, run_smod, root / "target" / platform
            try:
                project = package_flat.generated_project(platform)
                artifact = package_flat.pack(platform, project)
            finally:
                package_flat.ROOT, package_flat.subprocess.run, sunrise.OUT = saved
            manifest = tomllib.loads((project / package_flat.PLATFORMS[platform]["manifest"]).read_text(encoding="utf-8"))
            cls.packages[platform] = dict(root=root, project=project, artifact=artifact, manifest=manifest)
        cls.compat = json.loads((ROOT / "compatibility.json").read_text(encoding="utf-8"))
        cls.bundle = tomllib.loads((package_flat.BUNDLE / "horizon-mixin.toml").read_text(encoding="utf-8"))

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def each(self):
        for platform, package in self.packages.items():
            with self.subTest(platform=platform):
                yield platform, package

    def test_the_old_layout_is_not_produced(self):
        for platform, package in self.each():
            names = {p.name for p in package["project"].rglob("*")}
            self.assertNotIn("horizon-mixin.toml", names)
            self.assertNotIn("horizon-native.json", names)
            self.assertFalse((package["project"] / "native").exists() or (package["project"] / "rust").exists())

    def test_every_hook_and_module_is_in_the_package_with_its_source(self):
        for _, package in self.each():
            native = package["manifest"]["native"]
            self.assertTrue(native["mixin"])
            for row in native["mixin"]:
                self.assertTrue((package["project"] / row["helper"]).is_file(), row["id"])
                self.assertTrue(row["helper"].startswith("src/mixins/"))
            for row in native["module"]:
                self.assertTrue((package["project"] / row["source"]).is_file(), row["id"])
                self.assertTrue(row["source"].startswith("src/modules/"))

    def test_no_shared_hook_is_lost_without_a_reason(self):
        """A platform may drop a hook, but only through platforms/<platform> with a stated reason."""
        for platform, package in self.each():
            sunrise = load_sunrise(platform)
            rules = sunrise.load_platform().get("injection", {})
            dropped = {i for i, rule in rules.items() if rule.get("drop")}
            for injection in dropped:
                self.assertTrue(rules[injection].get("reason"), f"{platform}: {injection} is dropped without a reason")
            skipped = set(sunrise.load_platform().get("smod", {}).get("skip", {}))
            carried = {row["id"] for row in package["manifest"]["native"]["mixin"]}
            shared = {row["id"] for row in self.bundle["injection"]}
            self.assertEqual(shared - carried - dropped - skipped, set())
            self.assertFalse(dropped - shared)

    def test_identity_and_pins_come_from_the_repository(self):
        horizon = self.packages["horizon"]["manifest"]
        sunrise = self.packages["sunrise"]["manifest"]
        for manifest in (horizon, sunrise):
            self.assertEqual(manifest["id"], "draimhorizon")
            self.assertEqual(manifest["version"], package_flat.project_version())
            self.assertEqual(manifest["capabilities"], ["registries"])
        self.assertEqual(horizon["native"]["horizon"], self.compat["horizon_revision"])
        self.assertEqual(horizon["native"]["mixins"], self.compat["horizon_mixins_revision"])
        self.assertNotIn("sunrise", horizon["native"])
        self.assertEqual(sunrise["native"]["sunrise"], self.compat["sunrise"]["revision"])
        self.assertEqual(sunrise["native"]["mixins"], self.compat["sunrise"]["mixins_revision"])
        self.assertNotIn("horizon", sunrise["native"])

    def test_the_mod_crate_is_the_launcher_built_project(self):
        for platform, package in self.each():
            lib = (package["project"] / "src" / "lib.rs").read_text(encoding="utf-8")
            self.assertIn(f"#[mod_api::{ENTRY[platform]}]", lib)
            cargo = tomllib.loads((package["project"] / "Cargo.toml").read_text(encoding="utf-8"))
            self.assertEqual(cargo["package"]["name"], "mod-draimhorizon")
            self.assertIn(f"{platform}-mod-api", cargo["dependencies"])
            if platform == "horizon":
                for name in NETWORK_DEPENDENCIES:
                    self.assertNotIn(name, cargo["dependencies"])
            else:
                self.assertEqual(cargo["dependencies"]["ring"], "=0.17.14")
                self.assertEqual(cargo["dependencies"]["rustls"]["version"], "=0.23.46")
                self.assertEqual(cargo["dependencies"]["ureq"]["version"], "=2.12.1")
                self.assertFalse(cargo["dependencies"]["rustls"]["default-features"])
                self.assertFalse(cargo["dependencies"]["ureq"]["default-features"])
                self.assertIn("pub mod relay_transport;", lib)
                transport = (package["project"] / "src" / "relay_transport.rs").read_text(encoding="utf-8")
                self.assertNotIn("crate::game::", transport)
                self.assertNotIn("mod_draimhorizon::", transport)

    def test_licence_texts_travel_as_root_files_and_the_package_fits_the_limits(self):
        for _, package in self.each():
            for name in package_flat.LICENSES.values():
                self.assertTrue((package["project"] / name).is_file(), name)
                self.assertTrue(name.startswith(("LICENSE", "COPYING", "NOTICE")))
            self.assertLessEqual(len(package_flat.package_files(package["project"])), package_flat.MAX_FILES)

    def test_packages_keep_qol_and_manual_schematics_without_bot_entry_points(self):
        for platform, package in self.each():
            native = package["manifest"]["native"]
            hooks = {row["id"] for row in native.get("mixin", [])}
            modules = {row["id"] for row in native.get("module", [])}
            self.assertIn("qol-input", modules)
            self.assertIn("schematic-library", modules)
            self.assertIn("schematic-view", modules)
            self.assertEqual("qol-input-before" in hooks, platform == "horizon")
            self.assertEqual("qol-input-after" in hooks, platform == "horizon")
            self.assertIn("chat-nickname-suggestions", hooks)
            self.assertFalse(any(id.startswith(("bar-", "baritone-")) for id in hooks | modules))
            self.assertNotIn("mining-ack", hooks)
            self.assertNotIn("navigation-input", hooks)
            project = package["project"]
            self.assertFalse(any("baritone" in str(p.relative_to(project)).lower()
                                 for p in project.rglob("*") if p.is_file()))

    def test_nickname_completion_targets_each_clients_render_crate(self):
        for platform, package in self.each():
            hook = next(row for row in package["manifest"]["native"]["mixin"]
                        if row["id"] == "chat-nickname-suggestions")
            self.assertEqual(hook["target"],
                             f"{platform}_client_render::chat::ChatScreen::update_command_info")
            self.assertEqual(hook["kind"], "HEAD")
            self.assertTrue(hook["cancellable"])
            self.assertEqual([(b["name"], b["value"]) for b in hook["bindings"]],
                             [("screen", "&mut *self"), ("m", "m")])

    def test_inventory_search_keeps_the_native_acceptance_row_until_full_item_coverage(self):
        for platform, package in self.each():
            native = package["manifest"]["native"]
            hooks = {row["id"] for row in native["mixin"]}
            modules = {row["id"] for row in native["module"]}
            if platform == "horizon":
                self.assertIn("inventory-search-highlight", hooks)
                self.assertIn("inventory-search", modules)
                continue
            for hook in ("inventory-search-highlight", "inventory-tools-below-items", "inventory-open", "inventory-entity", "inventory-block"):
                self.assertNotIn(hook, hooks)
            self.assertIn("inventory-search", modules)
            self.assertIn("inventory-sort-view", modules)
            for row in native["mixin"]:
                if "helper" in row:
                    source = (package["project"] / row["helper"]).read_text(encoding="utf-8")
                    self.assertNotIn("claim_borders_inventory_search_view::", source, row["id"])
                    self.assertNotIn("claim_borders_inventory_sort_view::", source, row["id"])

    def test_public_chat_drawing_keeps_capture_and_input_native_until_they_are_ported(self):
        for platform, package in self.each():
            hooks = {row["id"] for row in package["manifest"]["native"]["mixin"]}
            self.assertEqual("chat-cards" in hooks, platform == "horizon")
            self.assertEqual("chat-nickname-completion" in hooks, platform == "horizon")
            self.assertEqual("chat-input-layout" in hooks, platform == "horizon")
            self.assertEqual("chat-capture" in hooks, platform == "horizon")

    def test_invisible_entity_removal_is_sunrise_only_and_does_not_touch_saved_preferences(self):
        for platform, package in self.each():
            native = package["manifest"]["native"]
            hooks = {row["id"] for row in native["mixin"]}
            modules = {row["id"]: row for row in native["module"]}
            self.assertEqual("visibility-models" in hooks, platform == "horizon")
            for name in ("visibility", "visibility-view", "visibility-model"):
                self.assertEqual(name in modules, platform == "horizon")
            menu = (package["project"] / modules["menu"]["source"]).read_text(encoding="utf-8")
            client = (package["project"] / modules["client"]["source"]).read_text(encoding="utf-8")
            if platform == "horizon":
                self.assertIn("Show invisible entities (ban risk)", menu)
                self.assertIn('"show_invisible_entities"', client)
            else:
                self.assertNotIn("Show invisible entities (ban risk)", menu)
                self.assertNotIn('"show_invisible_entities"', client)
                self.assertIn("show_invisible_entities: false", client)
                self.assertIn("This feature is disabled on Sunrise.", client)

    def test_public_inventory_helpers_do_not_run_twice_or_remove_input_gates(self):
        for platform, package in self.each():
            native = package["manifest"]["native"]
            modules = {row["id"]: row for row in native["module"]}
            hooks = {row["id"] for row in native["mixin"]}
            helper = (package["project"] / modules["helpers"]["source"]).read_text(encoding="utf-8")
            for hook in ("qol-input-before", "qol-input-after"):
                self.assertEqual(hook in hooks, platform == "horizon")
            if platform == "horizon":
                self.assertIn("static WATCH", helper)
                self.assertIn("Helper::Totem", helper)
                self.assertIn("Helper::Fill", helper)
            else:
                self.assertNotIn("static WATCH", helper)
                self.assertNotIn("Helper::Totem", helper)
                self.assertNotIn("Helper::Fill", helper)
                self.assertIn("Helper::Tools", helper)
                self.assertIn("fn on(", helper)
                self.assertIn("fn autoclick(", helper)
                entry = (package["project"] / "src/lib.rs").read_text(encoding="utf-8")
                self.assertEqual(entry.count("public_inventory_helpers::tick(host)"), 1)
                self.assertEqual(entry.count("public_player_helpers::tick(host)"), 1)
                self.assertIn("public_player_helpers::pick(host, event)", entry)
                qol = (package["project"] / modules["qol-input"]["source"]).read_text(encoding="utf-8")
                begin = qol.split("pub(super) fn input_begin", 1)[1].split("pub(super) fn input_end", 1)[0]
                self.assertNotIn("helpers::tick(game)", begin)
                self.assertNotIn("!auto_eat(game)", begin)
                self.assertIn("public_player_helpers::busy()", begin)
                self.assertIn("schematic_view::keys(game)", begin)
                self.assertIn("public_schematic_keys::tick(host)", entry)
                self.assertIn("public_click::tick(host)", entry)
                self.assertIn("public_inventory_helpers::reset()", entry)
                screen_init = entry.split("fn screen_init_post(", 1)[1].split("fn screen_closing(", 1)[0]
                self.assertIn("public_inventory_helpers::reset()", screen_init)

    def test_public_vine_protection_preserves_horizon_and_retains_clickthrough_gates(self):
        for platform, package in self.each():
            native = package["manifest"]["native"]
            modules = {row["id"]: row for row in native["module"]}
            hooks = {row["id"]: row for row in native["mixin"]}
            for name in ("clickthrough-remote", "clickthrough-local"):
                self.assertEqual(name in hooks, platform == "horizon")
            view = (package["project"] / modules["clickthrough-view"]["source"]).read_text(encoding="utf-8")
            if platform == "horizon":
                hook = (package["project"] / hooks["clickthrough-remote"]["helper"]).read_text(encoding="utf-8")
                self.assertIn("fn protect_vines(", view)
                self.assertIn("clickthrough-model", modules)
                self.assertIn("::protect_vines(", hook)
            else:
                self.assertNotIn("fn protect_vines(", view)
                self.assertNotIn("claim_borders_block_protection::cancel", view)
                self.assertNotIn("clickthrough-model", modules)
                self.assertTrue((package["project"] / "src/block_protection.rs").is_file())
                self.assertIn("fn remote(", view)
                self.assertIn("fn local(", view)
                entry = (package["project"] / "src/lib.rs").read_text(encoding="utf-8")
                self.assertEqual(entry.count("public_block_protection::interaction(&*host, event)"), 1)

    def test_the_packed_file_is_named_and_laid_out_for_its_launcher(self):
        for platform, package in self.each():
            manifest_name = package_flat.PLATFORMS[platform]["manifest"]
            version = package["manifest"]["version"]
            self.assertEqual(package["artifact"], package["root"] / "target" / f"draimhorizons-{version}.{EXTENSION[platform]}")
            with zipfile.ZipFile(package["artifact"]) as archive:
                names = archive.namelist()
                self.assertEqual(names[0], manifest_name)
                other = "sunrise-mod.toml" if platform == "horizon" else "horizon-mod.toml"
                self.assertNotIn(other, names)
                self.assertEqual(tomllib.loads(archive.read(manifest_name).decode("utf-8")), package["manifest"])
            self.assertTrue(package["artifact"].with_suffix(f".{EXTENSION[platform]}.sha256").is_file())

    def test_the_horizon_mod_crate_carries_the_relay_crypto(self):
        horizon = self.packages["horizon"]
        cargo = tomllib.loads((horizon["project"] / "Cargo.toml").read_text(encoding="utf-8"))
        for name in ("curve25519-dalek", "chacha20poly1305", "hkdf", "sha2"):
            self.assertIn(name, cargo["dependencies"])
        lib = (horizon["project"] / "src" / "lib.rs").read_text(encoding="utf-8")
        for name in ("chacha20poly1305", "curve25519_dalek", "hkdf", "sha2"):
            self.assertIn(f"pub use {name};", lib)
        relay = (horizon["project"] / "src" / "modules" / "claim_borders_relay_client.rs").read_text(encoding="utf-8")
        self.assertIn("mod_draimhorizon::chacha20poly1305::", relay)
        self.assertNotRegex(relay, r"(?<![\w:])chacha20poly1305::")
        lock = (horizon["project"] / "Cargo.lock").read_text(encoding="utf-8")
        self.assertIn('name = "mod-draimhorizon"', lock)

    def test_horizon_mod_does_not_redeclare_game_modules_provided_by_the_sdk(self):
        game_modules = {"api_values", "minecarts", "execution_role", "entity_culling"}
        modules = self.packages["horizon"]["manifest"]["native"]["module"]
        for row in modules:
            if row["file"] == "crates/horizon-client/src/game.rs":
                self.assertNotIn(row["name"], game_modules)

    def test_horizon_ghost_frame_preserves_the_render_environment(self):
        horizon = self.packages["horizon"]
        hook = next(row for row in horizon["manifest"]["native"]["mixin"] if row["id"] == "ghost-world-drawn")
        source = (horizon["project"] / hook["helper"]).read_text(encoding="utf-8")
        self.assertIn("look: world.look,", source)
        self.assertNotIn("WorldLook::default", source)

    def test_horizon_map_images_use_the_mod_atlas_and_reupload_after_a_reset(self):
        horizon = self.packages["horizon"]
        native = horizon["manifest"]["native"]
        modules = {row["id"]: row for row in native["module"]}
        mixins = {row["id"]: row for row in native["mixin"]}
        project = horizon["project"]
        adapter = (project / modules["map-images"]["source"]).read_text(encoding="utf-8")
        self.assertIn("MOD_IMAGE_SPRITE", adapter)
        self.assertIn("invalidate_seed_image()", adapter)
        self.assertIn("::forget_atlas_slots", mixins["map-images-forget"]["target"])
        update = (project / mixins["claim-map-image"]["helper"]).read_text(encoding="utf-8")
        self.assertIn("claim_borders_map_images::register(game)", update)
        seed_view = (project / modules["seed-view"]["source"]).read_text(encoding="utf-8")
        self.assertIn("batch.patches.push(crate::game::claim_borders_map_images::seed_patch(", seed_view)
        self.assertNotIn("terrain::seed_patch(", seed_view)

    def test_only_horizon_source_stage_exposes_minimap_and_map_palette(self):
        with tempfile.TemporaryDirectory() as temp:
            source = Path(temp)
            horizon_lib = source / "crates/horizon-client/src/lib.rs"
            sunrise_lib = source / "crates/sunrise-client/src/lib.rs"
            minimap = source / "crates/horizon-client-render/src/minimap.rs"
            maps = source / "crates/horizon-client/src/game/blocks/maps/mod.rs"
            maps.parent.mkdir(parents=True)
            palette = "fn packed_rgba(packed: u8) -> [u8; 4] { [packed; 4] }\n"
            maps.write_text(palette, encoding="utf-8")
            for lib in (horizon_lib, sunrise_lib):
                lib.parent.mkdir(parents=True, exist_ok=True)
                lib.write_text("#![forbid(unsafe_code)]\n", encoding="utf-8")
            load_sunrise("sunrise").relax_for_launcher_access(source)
            self.assertFalse(minimap.exists())
            self.assertEqual(maps.read_text(encoding="utf-8"), palette)
            minimap.parent.mkdir(parents=True)
            minimap.write_text(
                "struct Tile {\n    color: u8,\n}\n"
                "struct Minimap {\n    tiles: FxHashMap<(i32, i32), Tile>,\n}\n",
                encoding="utf-8",
            )
            load_sunrise("horizon").relax_for_launcher_access(source)
            text = minimap.read_text(encoding="utf-8")
            self.assertIn("pub struct Tile", text)
            self.assertIn("pub color:", text)
            self.assertIn("pub tiles:", text)
            self.assertIn("pub(crate) fn packed_rgba(", maps.read_text(encoding="utf-8"))

if __name__ == "__main__":
    unittest.main()
