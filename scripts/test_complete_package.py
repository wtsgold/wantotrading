"""Security and portability regressions for the complete distribution builder."""
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest
import zipfile

spec = importlib.util.spec_from_file_location("complete_package", Path(__file__).with_name("package-complete-windows.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class CompletePackageTests(unittest.TestCase):
    def test_editable_python_paths_are_relative_and_cannot_escape_the_bundle(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            site = root / "stage/runtime/python/Lib/site-packages"
            site.mkdir(parents=True)
            source = root / "source"
            (source / "packages/sample/src").mkdir(parents=True)
            target = root / "stage/modules/tick-stock-panel/packages/sample/src"
            target.mkdir(parents=True)
            pointer = site / "editable.pth"
            pointer.write_text(str(source / "packages/sample/src") + "\n", encoding="utf-8")
            module.relocate_python_paths(root / "stage", {"tick-stock-panel": {"root": str(source)}})
            value = pointer.read_text(encoding="utf-8").strip()
            self.assertFalse(Path(value).is_absolute())
            self.assertEqual((site / value).resolve(), target.resolve())
            pointer.write_text(str(root / "unbundled-source"), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "outside the public bundle"):
                module.relocate_python_paths(root / "stage", {"tick-stock-panel": {"root": str(source)}})

    def test_production_closure_keeps_nested_versions_and_licenses(self):
        import json
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, target = root / "source", root / "target"
            packages = {"a": {"dependencies": {"b": "1"}, "optionalDependencies": {"missing": "1"}}, "b": {}, "a/node_modules/b": {}, "development-only": {}}
            for name, metadata in packages.items():
                package = source / "node_modules" / name
                package.mkdir(parents=True)
                (package / "package.json").write_text(json.dumps(metadata))
                for file in ["index.js", "LICENSE", "index.js.map"]:
                    (package / file).write_text(name)
            module.copy_node_runtime(source, target, ["a"])
            self.assertEqual((target / "node_modules/a/node_modules/b/index.js").read_text(), "a/node_modules/b")
            self.assertTrue((target / "node_modules/a/LICENSE").is_file())
            self.assertFalse((target / "node_modules/development-only").exists())
            self.assertFalse((target / "node_modules/a/index.js.map").exists())
            (source / "node_modules/a/node_modules/b/package.json").unlink()
            (source / "node_modules/b/package.json").unlink()
            with self.assertRaisesRegex(ValueError, "Missing production dependency"):
                module.copy_node_runtime(source, root / "missing", ["a"])

    @unittest.skipUnless(os.environ.get("WANTO_PACKAGE_TEST_BASE"), "requires a verified native base archive")
    def test_identical_complete_inputs_produce_identical_verified_archives(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for name in ["node.exe", "python/python.exe", "mongo/mongod.exe"]:
                file = root / name
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(b"synthetic runtime")
            archive = root / "source.zip"
            with zipfile.ZipFile(archive, "w") as source:
                source.writestr("LICENSE", "synthetic public source")
            config = {"node": str(root / "node.exe"), "python_base": str(root / "python"), "python_site": str(root / "python"), "mongo_dir": str(root / "mongo"), "modules": {}}
            if os.environ.get("WANTO_PACKAGE_TEST_7ZIP"):
                config["zip_tool"] = os.environ["WANTO_PACKAGE_TEST_7ZIP"]
            for folder, (_, marker) in module.MODULES.items():
                public = root / "projects" / folder
                (public / marker).parent.mkdir(parents=True, exist_ok=True)
                (public / marker).write_text("synthetic public build")
                config["modules"][folder] = {"root": str(public), "archive": str(archive)}
            base = Path(os.environ["WANTO_PACKAGE_TEST_BASE"])
            hashes = []
            for count in range(2):
                output = root / (str(count) + ".zip")
                module.pack(base, config, output, root / ("stage" + str(count)))
                hashes.append(module.sha(output))
            self.assertEqual(hashes[0], hashes[1])

    def test_public_dependencies_survive_but_private_state_does_not(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, target = root / "source", root / "target"
            for name in ["node_modules/mongodb/lib/index.js", ".next/server/app/page.js", ".next/cache/private", ".env", "local-secrets.json", "opentern.db", "normal.txt"]:
                file = source / name
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("synthetic")
            module.copy_public(source, target)
            self.assertTrue((target / "node_modules/mongodb/lib/index.js").is_file())
            self.assertTrue((target / ".next/server/app/page.js").is_file())
            self.assertFalse((target / ".next/cache/private").exists())
            for name in [".env", "local-secrets.json", "opentern.db"]:
                self.assertFalse((target / name).exists())

    def test_public_sources_filter_private_files_and_reject_traversal(self):
        with tempfile.TemporaryDirectory() as temp:
            source, target = Path(temp) / "in.zip", Path(temp) / "out.zip"
            with zipfile.ZipFile(source, "w") as archive:
                for name in ["LICENSE", "src/main.ts", ".env.example", ".env.production", "local-secrets.json"]:
                    archive.writestr(name, "synthetic")
            module.source_archive(source, target)
            with zipfile.ZipFile(target) as archive:
                self.assertEqual(set(archive.namelist()), {"LICENSE", "src/main.ts", ".env.example"})
            with zipfile.ZipFile(source, "w") as archive:
                archive.writestr("../escape", "synthetic")
            with self.assertRaises(ValueError):
                module.source_archive(source, target)


if __name__ == "__main__":
    unittest.main()
