"""Build a single full offline installer from a verified, public bundle stage.

Use the stage produced by package-complete-windows.py (config slim=true).
All payload files are explicitly listed and hashed before invoking Inno Setup.
No download or machine-specific dependency discovery occurs at install time.
"""
import argparse
import importlib.util
import json
import re
from pathlib import Path
import subprocess
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("complete", Path(__file__).with_name("package-complete-windows.py"))
complete = importlib.util.module_from_spec(spec)
spec.loader.exec_module(complete)


def build(stage, compiler, output):
    stage, output = stage.resolve(), output.resolve()
    native = json.loads((stage / "manifest.json").read_text(encoding="utf-8"))
    for name, expected in native["sha256"].items():
        if complete.sha(stage / name) != expected:
            raise ValueError("Native payload changed: " + name)
    index = json.loads((stage / "bundle-index.json").read_text(encoding="utf-8"))
    assert set(index["modules"]) == set(complete.MODULES)
    for module in index["modules"].values():
        assert (stage / module["root"] / module["entry_marker"]).is_file()
        assert complete.sha(stage / module["archive"]) == module["archive_sha256"]
    for name in ["node", "python", "mongo", "webview"]:
        assert (stage / index[name]).exists()
    (stage / ".complete-stage.json").unlink(missing_ok=True)
    (stage / "complete-manifest.json").unlink(missing_ok=True)
    (stage / "使用说明.txt").write_text("wantotrading 完整安装版\n\n已自动安装四个板块及运行环境。桌面快捷方式可直接启动。\n行情和资讯需要联网，部分数据源需要使用者自己的密钥。\n个人数据保存在用户目录，升级及卸载均保留。\n源码和第三方许可位于 sources 及各组件目录。\n", encoding="utf-8")
    members = sorted(p for p in stage.rglob("*") if p.is_file())
    for member in members:
        rel = member.relative_to(stage)
        if not complete.allowed(rel) or '"' in str(rel) or "\n" in str(rel) or not member.resolve().is_relative_to(stage):
            raise ValueError("Unsafe installer payload: " + str(rel))
    def public_member(value):
        path = Path(value)
        if path.is_absolute() or ".." in path.parts or ":" in value or not (stage / path).resolve().is_relative_to(stage):
            raise ValueError("Unsafe installer index pointer")
        if not (stage / path).exists():
            raise ValueError("Missing installer index pointer")
    for name in ["node", "python", "mongo", "webview"]:
        public_member(index[name])
    for module in index["modules"].values():
        for name in ["root", "server", "archive"]:
            public_member(module[name])
        public_member(module["root"] + "/" + module["entry_marker"])
    print("Hashing verified installer payload: " + str(len(members)) + " files", flush=True)
    with ThreadPoolExecutor(max_workers=16) as pool:
        hashes = {}
        for offset in range(0, len(members), 1024):
            batch = members[offset:offset + 1024]
            hashes.update((p.relative_to(stage).as_posix(), h) for p, h in zip(batch, pool.map(complete.sha, batch)))
    metadata = {"schema": 1, "source_commit": native["source_commit"], "native_manifest_sha256": complete.sha(stage / "manifest.json"), "sha256": hashes}
    (stage / "complete-manifest.json").write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    members.append(stage / "complete-manifest.json")
    output.mkdir(parents=True, exist_ok=True)
    listing = output / "complete-payload.iss"
    lines = []
    for path in members:
        rel = path.relative_to(stage)
        dest = "{app}" + ("\\" + str(rel.parent) if str(rel.parent) != "." else "")
        lines.append(f'Source: "{path}"; DestDir: "{dest}"; Flags: ignoreversion')
    listing.write_text("\n".join(lines) + "\n", encoding="utf-8-sig")
    suffix = hashes["opentern.exe"][:16]
    version = native.get("native_verification", {}).get("version", "")
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Native verified version is required")
    subprocess.run([str(compiler), "/Qp", "/DVersion=" + version, "/DPayload=" + str(stage), "/DPayloadFiles=" + str(listing), "/DOutDir=" + str(output), "/DLaunchExe=wantotrading-" + suffix + ".exe", "/DLaunchIcon=wantotrading-" + hashes["opentern.ico"][:16] + ".ico", str(ROOT / "packaging/windows/complete.iss")], check=True)
    installer = output / "wantotrading-complete-windows-x64-setup.exe"
    digest = complete.sha(installer)
    installer.with_suffix(".exe.sha256").write_text(digest + "  " + installer.name + "\n", encoding="utf-8")
    report = {"installer": str(installer), "bytes": installer.stat().st_size, "installed_bytes": sum(p.stat().st_size for p in members) + (stage / "opentern.exe").stat().st_size, "payload_files": len(members), "sha256": digest, "compiler_sha256": complete.sha(compiler), "source_commit": native["source_commit"]}
    (output / "installer-build-report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage", required=True, type=Path)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    print(json.dumps(build(args.stage, args.compiler, args.output)))
