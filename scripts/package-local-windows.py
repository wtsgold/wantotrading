"""Native chart installer: no server prompt, no bundled optional applications."""
import argparse
import importlib.util
import json
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("windows_package", ROOT / "scripts/windows_package.py")
native = importlib.util.module_from_spec(spec)
spec.loader.exec_module(native)


def build(base, compiler, output):
    manifest, files = native.verify(base)
    files["manifest.json"] = (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode("utf-8")
    if manifest["source_dirty"]:
        raise ValueError("Commit the reviewed source before creating a shareable installer")
    current = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT).decode("utf-8").strip()
    if manifest["source_commit"] != current or subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT):
        raise ValueError("The base archive must match the current clean source")
    checks = manifest.get("native_verification") or {}
    if manifest["architecture"] != "x64" or not checks.get("titlebar_icon") or not checks.get("taskbar_icon"):
        raise ValueError("A native-verified Windows x64 archive is required")
    output.mkdir(parents=True, exist_ok=True)
    stage = output / "local-payload"
    stage.mkdir(exist_ok=True)
    files["使用说明.txt"] = (
        "wantotrading 本地图表版\n\n安装后直接进入 PC 图表首页，无需填写服务器地址，无需登录。\n"
        "K 线、划线及内置指标在本机运行，行情数据需要联网。\n"
        "四个扩展模块及其大型运行环境不包含在首页安装包中。\n"
        "账号同步和云端警报需要另外部署服务；本机警报需要保持程序运行。\n"
        "个人数据保存在当前用户的数据目录，升级和卸载均保留。\n"
    ).encode("utf-8")
    edition = {"schema": 1, "edition": "local-chart-core", "requires_server_for_home": False,
               "bundled_optional_modules": [], "source_commit": current,
               "sha256": {name: native.sha(value) for name, value in files.items()}}
    files["local-edition.json"] = (json.dumps(edition, indent=2) + "\n").encode("utf-8")
    # Old output cannot silently add private/runtime files to this allowlisted payload.
    for name, data in files.items():
        (stage / name).write_bytes(data)
    suffix = manifest["sha256"]["opentern.exe"][:16]
    version = checks["version"]
    subprocess.run([str(compiler), "/Qp", "/DVersion=" + version, "/DPayload=" + str(stage.resolve()),
                    "/DOutDir=" + str(output.resolve()), "/DLaunchExe=wantotrading-" + suffix + ".exe",
                    "/DLaunchIcon=wantotrading-" + manifest["sha256"]["opentern.ico"][:16] + ".ico",
                    str(ROOT / "packaging/windows/local.iss")], check=True)
    installer = output / "wantotrading-local-windows-x64-setup.exe"
    if installer.stat().st_size > 50_000_000:
        raise ValueError("Local homepage installer exceeded the 50 MB budget")
    digest = native.sha(installer.read_bytes())
    installer.with_suffix(".exe.sha256").write_text(digest + "  " + installer.name + "\n", encoding="utf-8")
    report = {"installer": str(installer.resolve()), "bytes": installer.stat().st_size, "sha256": digest,
              "source_commit": current, "launch_exe": "wantotrading-" + suffix + ".exe",
              "requires_server_for_home": False, "bundled_optional_modules": [], "source_dirty": False}
    (output / "local-build-report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["base", "compiler", "output"]:
        parser.add_argument("--" + name, required=True, type=pathlib.Path)
    args = parser.parse_args()
    print(json.dumps(build(args.base, args.compiler, args.output)))
