"""Public, independently downloadable module packs. Never package recipient state."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("complete", Path(__file__).with_name("package-complete-windows.py"))
complete = importlib.util.module_from_spec(spec)
spec.loader.exec_module(complete)


def collect(source, prefix):
    values = {}
    for file in sorted(source.rglob("*") if source.is_dir() else [source]):
        if file.is_symlink():
            raise ValueError("A module payload cannot contain symbolic links")
        if not file.is_file():
            continue
        relative = Path(prefix) / file.relative_to(source) if source.is_dir() else Path(prefix)
        if complete.allowed(relative) and file.name not in {".DS_Store", "Thumbs.db"}:
            values[relative.as_posix()] = file
    if not values:
        raise ValueError("Empty public module payload: " + prefix)
    return values


def build(stage, output, catalog_file, bootstrapper, version):
    if not version.startswith("desktop-modules-") or any(c not in "abcdefghijklmnopqrstuvwxyz0123456789-." for c in version):
        raise ValueError("Use a versioned desktop-modules release tag")
    signature_env = {k: v for k, v in os.environ.items() if k.upper() != "PSMODULEPATH"}
    signature_env["WANTO_BOOTSTRAPPER"] = str(bootstrapper.resolve())
    subprocess.run(["powershell.exe", "-NoProfile", "-Command", "$s=Get-AuthenticodeSignature -LiteralPath $env:WANTO_BOOTSTRAPPER;if($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation'){exit 1}"], env=signature_env, check=True)
    index = json.loads((stage / "bundle-index.json").read_text(encoding="utf-8"))
    output.mkdir(parents=True, exist_ok=True)
    notices = output / "notices"
    notices.mkdir(exist_ok=True)
    shutil.copyfile(ROOT / "LICENSE", notices / "LICENSE.txt")
    shutil.copyfile(ROOT / "THIRD-PARTY-LICENSES.txt", notices / "THIRD-PARTY-LICENSES.txt")
    (notices / "README.txt").write_text("wantotrading optional desktop modules\nHost source and notices: https://github.com/wtsgold/wantotrading\nEach module's corresponding source archive and license are included in its pack.\nMicrosoft WebView2 uses its official shared runtime installer and may download additional files.\n", encoding="utf-8")
    components = {
        "runtime-common": {**collect(stage / "runtime/node", "runtime/node"), **collect(ROOT / "integrations", "integrations"), **collect(notices, "licenses/common"), "runtime/webview/MicrosoftEdgeWebview2Setup.exe": bootstrapper},
        "runtime-python": collect(stage / "runtime/python", "runtime/python"),
        "runtime-mongo": collect(stage / "runtime/mongo", "runtime/mongo"),
    }
    mounts = {"runtime-common": ["runtime/node", "runtime/webview", "integrations", "licenses/common"], "runtime-python": ["runtime/python"], "runtime-mongo": ["runtime/mongo"]}
    markers = {"runtime-common": ["runtime/node/node.exe", "runtime/webview/MicrosoftEdgeWebview2Setup.exe", "integrations/world-monitor/server.mjs", "integrations/osiris/server.mjs", "integrations/stock-panels/server.mjs"], "runtime-python": ["runtime/python/python.exe", "runtime/python/python312.dll"], "runtime-mongo": ["runtime/mongo/mongod.exe"]}
    for name, module in index["modules"].items():
        if complete.sha(stage / module["archive"]) != module["archive_sha256"]:
            raise ValueError("Public source archive changed: " + name)
        components[name] = {**collect(stage / module["root"], module["root"]), **collect(stage / module["archive"], module["archive"])}
        mounts[name] = [module["root"], module["archive"]]
        markers[name] = [module["root"] + "/" + module["entry_marker"], module["archive"]]
    # Ensure Python's editable-project hooks resolve within this shared layout.
    for file in (stage / "runtime/python/Lib/site-packages").glob("_editable*.pth"):
        if not file.read_text(encoding="utf-8").strip().startswith("../../../../modules/tick-stock-panel/"):
            raise ValueError("Non-relocatable Python dependency hook")

    def pack(item):
        name, files = item
        if len({n.lower() for n in files}) != len(files) or any("\\" in n or ":" in n or ".." in Path(n).parts for n in files):
            raise ValueError("Ambiguous module payload paths")
        manifest = {"schema": 1, "version": version, "package": name, "files": {}}
        with ThreadPoolExecutor(max_workers=8) as pool:
            for path, digest in zip(files, pool.map(complete.sha, files.values())):
                manifest["files"][path] = {"bytes": files[path].stat().st_size, "sha256": digest}
        filename = name + "-windows-x64.zip"
        target = output / filename
        pending = output / (filename + ".partial")
        with zipfile.ZipFile(pending, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6, allowZip64=True) as archive:
            for path in ["pack-manifest.json", *sorted(files)]:
                entry = zipfile.ZipInfo(path, date_time=(1980, 1, 1, 0, 0, 0))
                entry.compress_type = zipfile.ZIP_DEFLATED
                entry.create_system = 0
                entry.external_attr = 0x20
                with archive.open(entry, "w", force_zip64=True) as dest:
                    if path == "pack-manifest.json":
                        dest.write((json.dumps(manifest, sort_keys=True, ensure_ascii=False) + "\n").encode("utf-8"))
                    else:
                        with files[path].open("rb") as source:
                            shutil.copyfileobj(source, dest, 1024 * 1024)
        pending.replace(target)
        result = {"file": filename, "sha256": complete.sha(target), "bytes": target.stat().st_size, "unpacked": sum(v["bytes"] for v in manifest["files"].values()), "mounts": mounts[name], "markers": markers[name]}
        print(json.dumps({"package": name, "bytes": result["bytes"], "unpacked": result["unpacked"]}), flush=True)
        return name, result

    with ThreadPoolExecutor(max_workers=3) as pool:
        packages = dict(pool.map(pack, components.items()))
    modules = {}
    for name, module in index["modules"].items():
        deps = ["runtime-common"]
        if name == "tick-stock-panel":
            deps.append("runtime-python")
        if name == "openstock":
            deps.append("runtime-mongo")
        modules[name] = {"packages": [*deps, name], **module}
    catalog = {"schema": 1, "version": version, "base_url": "https://github.com/wtsgold/wantotrading/releases/download/" + version, "packages": packages, "modules": modules}
    text = json.dumps(catalog, indent=2, sort_keys=True) + "\n"
    catalog_file.parent.mkdir(parents=True, exist_ok=True)
    catalog_file.write_text(text, encoding="utf-8")
    (output / "module-catalog.json").write_text(text, encoding="utf-8")
    (output / "SHA256SUMS").write_text("".join(p["sha256"] + "  " + p["file"] + "\n" for p in packages.values()), encoding="utf-8")
    return {"version": version, "packages": len(packages), "total_bytes": sum(p["bytes"] for p in packages.values()), "catalog": str(catalog_file)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["stage", "output", "catalog", "bootstrapper"]:
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--version", required=True)
    args = parser.parse_args()
    print(json.dumps(build(args.stage, args.output, args.catalog, args.bootstrapper, args.version)))
