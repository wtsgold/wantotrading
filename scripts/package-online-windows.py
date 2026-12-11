"""Package the online-only desktop client; no chart engine or module runtimes."""
import argparse
import importlib.util
import json
import os
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("windows_package", ROOT / "scripts/windows_package.py")
native = importlib.util.module_from_spec(spec)
spec.loader.exec_module(native)


def build(binary, compiler, bootstrapper, output):
    icon = (ROOT / "crates/app/assets/opentern.ico").read_bytes()
    exe = binary.read_bytes()
    architecture = native.pe_icons(exe, icon)
    if architecture != "x64":
        raise ValueError("Online installer currently targets Windows x64")
    # Authenticode validation happens before the bootstrapper enters our installer.
    command = "$s=Get-AuthenticodeSignature -LiteralPath $env:WANTO_BOOTSTRAPPER;if($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation'){exit 1}"
    signature_env = {key: value for key, value in os.environ.items() if key.upper() != "PSMODULEPATH"}
    signature_env["WANTO_BOOTSTRAPPER"] = str(bootstrapper.resolve())
    subprocess.run(["powershell.exe", "-NoProfile", "-Command", command], env=signature_env, check=True)
    output.mkdir(parents=True, exist_ok=True)
    stage = output / "client-payload"
    stage.mkdir(exist_ok=True)
    files = {"wanto-online.exe": exe, "wantotrading.ico": icon, "WebView2Loader.dll": native.loader_bytes(architecture), "LICENSE.txt": (ROOT / "LICENSE").read_bytes(), "THIRD-PARTY-LICENSES.txt": (ROOT / "THIRD-PARTY-LICENSES.txt").read_bytes(), "使用说明.txt": "wantotrading 在线版\n\n安装后填写已部署的网站地址。按 F10 可更换地址。\n首页图表无需登录，扩展模块首次点击后按需加载。\n所有计算和数据服务在服务器运行；本机不安装 Node、Python、MongoDB 或四个项目。\n需要联网。没有服务器时只能连接本机预览，其他电脑不能使用你的 localhost 地址。\n浏览器登录信息保存在当前 Windows 用户的独立目录，卸载保留。\n".encode()}
    manifest = {"schema": 1, "edition": "online", "app_id": "Wantotrading.Online", "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True, encoding="utf-8").strip(), "source_dirty": bool(subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT)), "bootstrapper_sha256": native.sha(bootstrapper.read_bytes()), "sha256": {name: native.sha(value) for name, value in files.items()}}
    for name, value in files.items():
        (stage / name).write_bytes(value)
    (stage / "client-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    launch = "wantotrading-online-" + manifest["sha256"]["wanto-online.exe"][:16] + ".exe"
    version = subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT, text=True, encoding="utf-8")
    version = next(p["version"] for p in json.loads(version)["packages"] if p["name"] == "wanto-online")
    subprocess.run([str(compiler), "/Qp", "/DVersion=" + version, "/DPayload=" + str(stage.resolve()), "/DBootstrapper=" + str(bootstrapper.resolve()), "/DOutDir=" + str(output.resolve()), "/DLaunchExe=" + launch, "/DLaunchIcon=wantotrading-" + manifest["sha256"]["wantotrading.ico"][:16] + ".ico", str(ROOT / "packaging/windows/online.iss")], check=True)
    installer = output / "wantotrading-online-windows-x64-setup.exe"
    if installer.stat().st_size > 50_000_000:
        raise ValueError("Online installer exceeded the 50MB limit")
    digest = native.sha(installer.read_bytes())
    installer.with_suffix(".exe.sha256").write_text(digest + "  " + installer.name + "\n", encoding="utf-8")
    report = {"installer": str(installer.resolve()), "bytes": installer.stat().st_size, "launch_exe": launch, "sha256": digest, "source_commit": manifest["source_commit"], "source_dirty": manifest["source_dirty"], "requires_deployed_server": True}
    (output / "online-build-report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["binary", "compiler", "bootstrapper", "output"]:
        parser.add_argument("--" + name, required=True, type=pathlib.Path)
    args = parser.parse_args()
    print(json.dumps(build(args.binary, args.compiler, args.bootstrapper, args.output)))
