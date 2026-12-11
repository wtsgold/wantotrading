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
