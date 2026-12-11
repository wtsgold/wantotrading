"""Build and verify the relocatable Windows distribution, without private state.

The input JSON is machine-local (never shipped): node, python_base, python_site,
mongo_dir, optional webview, vc_runtime and main_source, plus modules
{folder: {root, archive, frontend_runtime}}. Sources and prepared
production builds must already exist; no download, key, or user's database is used.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile
from concurrent.futures import ThreadPoolExecutor, wait, FIRST_COMPLETED

_native_spec = importlib.util.spec_from_file_location("windows_package", Path(__file__).with_name("windows_package.py"))
_native = importlib.util.module_from_spec(_native_spec)
_native_spec.loader.exec_module(_native)
verify_native = _native.verify

ROOT = Path(__file__).resolve().parents[1]
MODULES = {
    "world-monitor": ("world-monitor/server.mjs", "dist/dashboard.html"),
    "osiris": ("osiris/server.mjs", ".next/BUILD_ID"),
    "tick-stock-panel": ("stock-panels/server.mjs", "frontend/dist/index.html"),
    "openstock": ("stock-panels/server.mjs", ".next/BUILD_ID"),
}
BLOCKED = {".git", ".venv", "__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache", ".cache", "coverage", "test-results", "playwright-report", "market-cache", ".codex", ".claude"}
PRIVATE = {"local-secrets.json", "runtime-private.json", "runtime.json", "run-control.json", "stop-request.json", "native-secrets.enc", ".account.json", ".account-current", ".sync-base.json", ".sync-conflict.json", "session-secret", "verification.json"}


def sha(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def allowed(path):
    return not any(p in BLOCKED for p in path.parts) and not (".next" in path.parts and "cache" in path.parts) and path.name not in PRIVATE and not path.name.startswith(".env") and not path.name.endswith((".db", ".db-wal", ".db-shm", ".sqlite", ".sqlite3", ".log", ".pyc", ".pdb"))


def copy_public(source, target, extra_filter=lambda path: True):
    """Copy allowlisted public trees, dereferencing only links inside that tree."""
    source = source.resolve()
    if source.is_file():
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        return
    def copy_file(src, dest):
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dest)
    pending = set()
    with ThreadPoolExecutor(max_workers=16) as pool:
        for folder, dirs, files in os.walk(source, followlinks=False):
            current = Path(folder)
            if not current.resolve().is_relative_to(source):
                raise ValueError("Public dependency directory escapes its root")
            dirs[:] = sorted(d for d in dirs if allowed((current / d).relative_to(source)) and extra_filter((current / d).relative_to(source)) and not (current / d).is_symlink())
            for name in sorted(files):
                src = current / name
                rel = src.relative_to(source)
                if not allowed(rel) or not extra_filter(rel):
                    continue
                if src.is_symlink() and not src.resolve().is_relative_to(source):
                    raise ValueError("Public dependency points outside its root: " + str(rel))
                pending.add(pool.submit(copy_file, src, target / rel))
                if len(pending) >= 512:
                    done, pending = wait(pending, return_when=FIRST_COMPLETED)
                    for task in done:
                        task.result()
        for task in pending:
            task.result()


def production_files(path):
    return not any(p in {"test", "tests", "__tests__", "__mocks__", "docs", "coverage"} for p in path.parts) and not path.name.endswith((".map", ".d.ts", ".d.mts", ".d.cts"))


def copy_node_runtime(source, dest, seeds, skip=()):
    """Keep exact installed dependency versions, including nested dependencies.

    Never npm-install during packaging. Peer/optional packages are copied when
    installed; required dependencies must resolve or packaging fails closed.
    Package licenses and runtime assets are retained. Browser bundles are already
    in dist/.next; lint, tests and alternate deployment toolchains are not runtime.
    """
    modules = (source / "node_modules").resolve()
    visited = set()

    def locate(name, parent):
        current = parent
        while current.is_relative_to(modules.parent):
            candidate = current / "node_modules" / name
            if (candidate / "package.json").is_file():
                return candidate.resolve()
            if current == modules.parent:
                break
            current = current.parent
        candidate = modules / name
        return candidate.resolve() if (candidate / "package.json").is_file() else None

    def visit(name, parent, required):
        if name in skip or name.startswith("@types/"):
            return
        package = locate(name, parent)
        if package is None:
            if required:
                raise ValueError("Missing production dependency: " + name)
            return
        if not package.is_relative_to(modules):
            raise ValueError("Dependency escapes prepared node_modules: " + name)
        if package in visited:
            return
        visited.add(package)
        metadata = json.loads((package / "package.json").read_text(encoding="utf-8"))
        copy_public(package, dest / "node_modules" / package.relative_to(modules), production_files)
        optional = metadata.get("optionalDependencies", {})
        for dependency in metadata.get("dependencies", {}):
            visit(dependency, package, dependency not in optional)
        for dependency in set(optional) | set(metadata.get("peerDependencies", {})):
            visit(dependency, package, False)

    for seed in seeds:
        visit(seed, modules.parent, True)


def relocate_python_paths(stage, modules):
    """Editable wheel pointers must never fall back to the build machine."""
    site = stage / "runtime/python/Lib/site-packages"
    for pointer in site.glob("*.pth"):
        lines = []
        for line in pointer.read_text(encoding="utf-8-sig").splitlines():
            value = line.strip()
            if not value or value.startswith(("#", "import ", "import\t")) or not Path(value).is_absolute():
                lines.append(line)
                continue
            original = Path(value).resolve()
            for folder, spec in modules.items():
                root = Path(spec["root"]).resolve()
                if original.is_relative_to(root):
                    target = stage / "modules" / folder / original.relative_to(root)
                    if not target.is_dir():
                        raise ValueError("Missing editable Python package in bundle")
                    lines.append(os.path.relpath(target, site).replace("\\", "/"))
                    break
            else:
                raise ValueError("Python dependency points outside the public bundle")
        pointer.write_text("\n".join(lines) + "\n", encoding="utf-8")


def copy_module(folder, source, dest, frontend_runtime=None, slim=False):
    # Deliberate public roots; never a wholesale copy of an application's state.
    roots = {
        "world-monitor": ["dist", "src-tauri/sidecar", "shared", "api", "server", "data", "proto", "public", "node_modules"],
        "osiris": [".next", "node_modules", "public", "src", "intel", "engine"],
        "openstock": [".next", "node_modules", "public", "messages", "i18n", "app", "lib", "components", "hooks", "types"],
        "tick-stock-panel": ["backend/app", "backend/pyproject.toml", "backend/uv.lock", "frontend/dist", "frontend/src", "frontend/public", "assets", "brand", "examples", "packages", "scripts", "docs"],
    }[folder]
    for entry in roots:
        if slim and entry == "node_modules":
            metadata = json.loads((source / "package.json").read_text(encoding="utf-8"))
            # World Monitor serves prebuilt JS handlers and browser assets. The
            # only external handler packages are Upstash; our AIS host uses ws.
            seeds = ["ws", "@upstash/redis", "@upstash/ratelimit"] if folder == "world-monitor" else metadata.get("dependencies", {})
            # Native SWC is only a build dependency: Next uses its serialized
            # production config. Vinext/Cloudflare is an alternate build target.
            skip = {"vinext", "@vinext/cloudflare", "@next/swc-win32-x64-msvc"}
            copy_node_runtime(source, dest, seeds, skip)
            continue
        path = source / entry
        if path.exists():
            copy_public(path, dest / entry)
    for path in source.iterdir():
        if path.is_file() and allowed(Path(path.name)) and (path.suffix in {".json", ".js", ".mjs", ".ts", ".yaml", ".yml"} or path.name == "VERSION" or path.name.startswith(("LICENSE", "NOTICE", "COPYING"))):
            copy_public(path, dest / path.name)
    if folder == "tick-stock-panel" and frontend_runtime:
        # Prepared npm layout avoids pnpm junctions/long encoded paths that fail
        # when a recipient extracts the ZIP with ordinary Windows tooling.
        copy_public(Path(frontend_runtime), dest / "frontend")
    if folder == "tick-stock-panel":
        for path in (source / "frontend").iterdir():
            if path.is_file() and allowed(Path(path.name)) and path.suffix in {".json", ".js", ".mjs", ".ts", ".html", ".css", ".yaml"}:
                # The prepared npm lock and exact package versions take priority.
                if frontend_runtime and path.name in {"package.json", "package-lock.json"}:
                    continue
                copy_public(path, dest / "frontend" / path.name)
    # Next's incremental cache is neither needed nor shareable user data.
    cache = dest / ".next/cache"
    if cache.is_dir():
        assert cache.resolve().is_relative_to(dest.resolve())
        shutil.rmtree(cache)


def source_archive(source, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(source) as archive, zipfile.ZipFile(dest, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as output:
        for member in archive.infolist():
            path = Path(member.filename.replace("\\", "/"))
            if path.is_absolute() or ".." in path.parts or ":" in member.filename:
                raise ValueError("Unsafe source archive member: " + member.filename)
            if member.is_dir() or "node_modules" in path.parts or not (allowed(path) or path.name in {".env.example", ".env.template", ".env.sample"}):
                continue
            entry = zipfile.ZipInfo(path.as_posix(), date_time=(1980, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            output.writestr(entry, archive.read(member))


def verify(path):
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        assert len(names) == len(set(names)), "Duplicate distribution entry"
        metadata = json.loads(archive.read("complete-manifest.json"))
        assert metadata["schema"] == 1
        assert set(names) == set(metadata["sha256"]) | {"complete-manifest.json"}
        for name, expected in metadata["sha256"].items():
            assert not Path(name).is_absolute() and ".." not in Path(name).parts and ":" not in name
            digest = hashlib.sha256()
            with archive.open(name) as source:
                for chunk in iter(lambda: source.read(1024 * 1024), b""):
                    digest.update(chunk)
            assert digest.hexdigest() == expected, "Corrupted bundle member: " + name
        index = json.loads(archive.read("bundle-index.json"))
        assert set(index["modules"]) == set(MODULES)
        for key in ["node", "python", "mongo"]:
            assert index[key] in metadata["sha256"]
        for module in index["modules"].values():
            for key in ["server", "archive"]:
                assert module[key] in metadata["sha256"]
            assert module["root"] + "/" + module["entry_marker"] in metadata["sha256"]
    return metadata


def prepare(base, config, stage, resume=False):
    manifest, files = verify_native(base)
    stamp = hashlib.sha256(json.dumps(config, sort_keys=True).encode()).hexdigest()
    marker = stage / ".complete-stage.json"
    if stage.exists() and any(stage.iterdir()) and not (resume and marker.is_file() and json.loads(marker.read_text())["config"] == stamp):
        raise ValueError("Use an empty bundle staging directory")
    stage.mkdir(parents=True, exist_ok=True)
    marker.write_text(json.dumps({"config": stamp}), encoding="utf-8")
    for name, content in {**files, "manifest.json": (json.dumps(manifest, indent=2) + "\n").encode()}.items():
        (stage / name).write_bytes(content)
    index = {"schema": 1, "node": "runtime/node/node.exe", "python": "runtime/python/python.exe", "mongo": "runtime/mongo/mongod.exe", "modules": {}}
    copy_public(Path(config["node"]), stage / index["node"])
    # Node and Mongo licensing belongs beside their unmodified runtime binaries.
    node_license = Path(config["node"]).parent / "LICENSE"
    if node_license.is_file():
        copy_public(node_license, stage / "runtime/node/LICENSE")
    python_base = Path(config["python_base"])
    slim = config.get("slim", False)
    python_filter = (lambda p: production_files(p) and p.parts[0] not in {"include", "libs", "Scripts"}) if slim else lambda p: True
    copy_public(python_base, stage / "runtime/python", python_filter)
    copy_public(Path(config["python_site"]), stage / "runtime/python/Lib/site-packages", production_files if slim else lambda p: True)
    (stage / "runtime/python/pyvenv.cfg").unlink(missing_ok=True)
    if slim:
        copy_public(Path(config["mongo_dir"]) / "mongod.exe", stage / index["mongo"])
    else:
        copy_public(Path(config["mongo_dir"]), stage / "runtime/mongo")
    if config.get("webview"):
        copy_public(Path(config["webview"]), stage / "runtime/webview2")
        assert (stage / "runtime/webview2/msedgewebview2.exe").is_file()
        index["webview"] = "runtime/webview2"
    if config.get("vc_runtime"):
        for dll in Path(config["vc_runtime"]).glob("*.dll"):
            for directory in ["runtime/python", "runtime/mongo", "runtime/node"]:
                copy_public(dll, stage / directory / dll.name)
    for license_file in Path(config["mongo_dir"]).parent.glob("*"):
        if license_file.is_file() and license_file.name.startswith(("LICENSE", "NOTICE", "THIRD-PARTY")):
            copy_public(license_file, stage / "runtime/mongo" / license_file.name)
    copy_public(ROOT / "integrations", stage / "integrations")
    if config.get("main_source"):
        source_archive(Path(config["main_source"]), stage / "sources/wantotrading.zip")
    for folder, (server, marker) in MODULES.items():
        print("Preparing public module: " + folder, flush=True)
        spec = config["modules"][folder]
        root = stage / "modules" / folder
        copy_module(folder, Path(spec["root"]), root, spec.get("frontend_runtime"), slim)
        assert (root / marker).is_file(), "Prepared module build missing: " + folder
        archive = stage / "sources" / (folder + ".zip")
        source_archive(Path(spec["archive"]), archive)
        index["modules"][folder] = {"root": "modules/" + folder, "server": "integrations/" + server, "entry_marker": marker, "archive": "sources/" + archive.name, "archive_sha256": sha(archive)}
    relocate_python_paths(stage, config["modules"])
    (stage / "bundle-index.json").write_text(json.dumps(index, indent=2), encoding="utf-8")
    webview_note = "已包含微软 WebView2 和 C++ 运行组件，无需另行下载项目或运行环境。" if config.get("webview") and config.get("vc_runtime") else "Windows 需要 Microsoft Edge WebView2 和 C++ 运行组件；缺少时请安装微软官方运行时。"
    (stage / "使用说明.txt").write_text("wantotrading 完整版（Windows x64）\n\n请解压整个压缩包到一个可写的文件夹，再打开 opentern.exe；不要只发送 EXE。\n已包含全球动态、情报中心、股票研究、市场热力图，以及 Node、Python、MongoDB 运行文件。\n各板块第一次点击自动启动，切换保留；数据和登录信息在使用者自己的目录中创建。\n看图和画线无需网站账号。PC 云端同步需要填写你部署的网站地址并登录同一账号。\n首次使用需要联网读取公开行情和资讯；受限制的数据源仍需使用者自行配置。\n" + webview_note + "\n本包不包含作者账号、API 密钥、指标、警报、浏览历史或本地数据库。\n源码及第三方许可在 sources、LICENSE.txt 和各组件目录中。\n", encoding="utf-8")
    return manifest


def archive_stage(base, stage, output, zip_tool=None):
    manifest, files = verify_native(base)
    for name, content in {**files, "manifest.json": (json.dumps(manifest, indent=2) + "\n").encode()}.items():
        (stage / name).write_bytes(content)
    (stage / ".complete-stage.json").unlink(missing_ok=True)
    (stage / "complete-manifest.json").unlink(missing_ok=True)
    members = sorted(p for p in stage.rglob("*") if p.is_file())
    checksums = {}
    with ThreadPoolExecutor(max_workers=16) as pool:
        for offset in range(0, len(members), 1024):
            batch = members[offset:offset + 1024]
            checksums.update((p.relative_to(stage).as_posix(), digest) for p, digest in zip(batch, pool.map(sha, batch)))
    metadata = {"schema": 1, "source_commit": manifest["source_commit"], "native_manifest_sha256": sha(stage / "manifest.json"), "sha256": checksums}
    if zip_tool:
        metadata["archive_tool_sha256"] = sha(Path(zip_tool))
    (stage / "complete-manifest.json").write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    output.parent.mkdir(parents=True, exist_ok=True)
    pending = output.with_suffix(".partial.zip")
    if zip_tool:
        names = [p.relative_to(stage).as_posix() for p in members] + ["complete-manifest.json"]
        if any("\n" in name or "\r" in name for name in names):
            raise ValueError("Control characters in a bundle filename")
        with tempfile.TemporaryDirectory(prefix="wanto-zip-list-", dir=output.parent) as temp:
            listing = Path(temp) / "files.txt"
            listing.write_text("\n".join(names) + "\n", encoding="utf-8")
            pending.unlink(missing_ok=True)
            subprocess.run([str(zip_tool), "a", "-tzip", "-mx=5", "-mmt=8", "-mtc=off", "-mta=off", "-mtm=off", "-scsUTF-8", "-spd", "-y", str(pending.resolve()), "@" + str(listing.resolve())], cwd=stage, stdout=subprocess.DEVNULL, check=True)
    else:
        with zipfile.ZipFile(pending, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6, allowZip64=True) as archive:
            for path in members + [stage / "complete-manifest.json"]:
                entry = zipfile.ZipInfo(path.relative_to(stage).as_posix(), date_time=(1980, 1, 1, 0, 0, 0))
                entry.compress_type = zipfile.ZIP_DEFLATED
                entry.create_system = 0
                entry.external_attr = 0x20
                with path.open("rb") as source, archive.open(entry, "w", force_zip64=True) as target:
                    shutil.copyfileobj(source, target, 1024 * 1024)
    verify(pending)
    pending.replace(output)
    output.with_suffix(output.suffix + ".sha256").write_text(sha(output) + "  " + output.name + "\n", encoding="utf-8")
    return {"files": len(metadata["sha256"]), "bytes": output.stat().st_size, "sha256": sha(output)}


def pack(base, config, output, stage):
    prepare(base, config, stage)
    return archive_stage(base, stage, output, config.get("zip_tool"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--base", type=Path)
    parser.add_argument("--config", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--stage", type=Path)
    parser.add_argument("--prepare-only", action="store_true", help="Prepare the slim public payload for the offline EXE installer")
    args = parser.parse_args()
    if args.verify:
        result = verify(args.verify)
        print(json.dumps({"verified": True, "files": len(result["sha256"])}))
    else:
        if not all([args.base, args.config, args.stage]) or not (args.output or args.prepare_only):
            parser.error("pack requires --base, --config, --output and an empty --stage")
        config = json.loads(args.config.read_text(encoding="utf-8-sig"))
        if args.prepare_only:
            config["slim"] = True
            prepare(args.base, config, args.stage)
            print(json.dumps({"prepared": str(args.stage)}))
        else:
            print(json.dumps(pack(args.base, config, args.output, args.stage)))
