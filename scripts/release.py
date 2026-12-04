#!/usr/bin/env python3
"""Validate versions and package native release builds using only Python's stdlib."""
import argparse
import hashlib
import json
import re
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGETS = {
    "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin", "aarch64-apple-darwin", "x86_64-pc-windows-msvc",
}


def version():
    return tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]


def check(tag=None):
    ver = version()
    assert re.fullmatch(r"\d+\.\d+\.\d+", ver), "release version must be X.Y.Z"
    if tag is not None:
        assert tag == f"v{ver}", f"tag {tag!r} does not match v{ver}"
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    assert next(p["version"] for p in lock["package"] if p["name"] == "luogu") == ver, "Cargo.lock version mismatch"
    assert f"## [{ver}]" in (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), "missing changelog entry"
    json.loads((ROOT / "examples/luogu_config.json").read_text(encoding="utf-8"))
    print(f"Release metadata OK: v{ver}")


def package(target, out):
    check()
    assert target in TARGETS, f"unsupported target: {target}"
    binary = ROOT / "target" / target / "release" / ("luogu.exe" if "windows" in target else "luogu")
    # Each target is built on a native runner; smoke-test the actual packaged executable.
    result = subprocess.check_output([str(binary), "--version"], text=True, encoding="utf-8").strip()
    assert result == f"luogu {version()}", f"unexpected binary version: {result}"
    subprocess.run([str(binary), "--help"], check=True, stdout=subprocess.DEVNULL)
    out.mkdir(parents=True, exist_ok=True)
    name = f"luogu-v{version()}-{target}"
    files = [(binary, binary.name), (ROOT / "README.md", "README.md"),
             (ROOT / "CHANGELOG.md", "CHANGELOG.md"),
             (ROOT / "examples/luogu_config.json", "examples/luogu_config.json")]
    # Generate completions from the exact packaged executable, not a stale checked-in copy.
    with tempfile.TemporaryDirectory(prefix="luogu_completions_") as temp:
        for shell, filename in [("bash", "luogu.bash"), ("zsh", "_luogu"),
                                ("fish", "luogu.fish"), ("powershell", "luogu.ps1")]:
            path = Path(temp) / filename
            path.write_text(subprocess.check_output([str(binary), "completions", shell], text=True, encoding="utf-8"), encoding="utf-8", newline="\n")
            files.append((path, f"completions/{filename}"))
        if "windows" in target:
            archive = out / f"{name}.zip"
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as handle:
                for path, relative in files:
                    handle.write(path, f"{name}/{relative}")
        else:
            archive = out / f"{name}.tar.gz"
            with tarfile.open(archive, "w:gz") as handle:
                for path, relative in files:
                    handle.add(path, arcname=f"{name}/{relative}")
    print(archive)


def checksums(out):
    check()
    files = sorted([*out.glob("*.tar.gz"), *out.glob("*.zip")])
    expected = {f"luogu-v{version()}-{t}.{'zip' if 'windows' in t else 'tar.gz'}" for t in TARGETS}
    assert {p.name for p in files} == expected, "release artifacts missing or unexpected"
    with (out / "SHA256SUMS").open("w", newline="\n", encoding="utf-8") as handle:
        for path in files:
            with path.open("rb") as source:
                digest = hashlib.file_digest(source, "sha256").hexdigest()
            handle.write(f"{digest}  {path.name}\n")
    changelog = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    entry = changelog.split(f"## [{version()}]", 1)[1].split("\n## [", 1)[0].strip()
    (out / "RELEASE_NOTES.md").write_text(
        f"# Luogu v{version()}\n\n{entry}\n\n"
        "下载对应平台的压缩包，解压后将 `luogu` / `luogu.exe` 放入 PATH。\n"
        "下载 SHA256SUMS 后用 `sha256sum --ignore-missing -c SHA256SUMS` 校验。\n\n"
        "首次设置：`luogu config init --global --workspace <刷题目录>`。\n"
        "本地评测需要自行安装 g++ / clang++；Windows 题单目录链接需要开发者模式。\n"
        "Linux 二进制基于 Ubuntu 22.04（glibc 2.35）；macOS 二进制未签名／公证。\n",
        encoding="utf-8",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subs = parser.add_subparsers(dest="command", required=True)
    verify = subs.add_parser("check")
    verify.add_argument("--tag")
    pack = subs.add_parser("package")
    pack.add_argument("--target", required=True, choices=sorted(TARGETS))
    pack.add_argument("--out", type=Path, default=ROOT / "dist")
    sums = subs.add_parser("checksums")
    sums.add_argument("--out", type=Path, default=ROOT / "dist")
    args = parser.parse_args()
    if args.command == "check": check(args.tag)
    elif args.command == "package": package(args.target, args.out)
    else: checksums(args.out)


if __name__ == "__main__":
    main()
