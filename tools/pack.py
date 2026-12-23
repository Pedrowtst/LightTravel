# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Builds and packs what people download: two programs, and nothing that has to be fetched later.

    python tools/pack.py [--programs FOLDER]    writes dist/Lightsuit-Windows.zip and dist/latest.json

An installed Lightsuit reads latest.json from the newest release to see whether it is up to date. The versions in Python do
so, too, and their updater cannot be changed any more. So the download still looks like one of theirs from outside.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import time
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PAGE = "https://github.com/Pedrowtst/lightsuit"
CREDIT = (ROOT / "tools" / "pack.py").read_text(encoding="utf-8").split("\n", 1)[0]
TARGET = "x86_64-pc-windows-msvc"
PROGRAMS = ("lightsuit.exe", "lightsuit-mcp.exe")
WANTED = re.compile(r"(Install Lightsuit\.cmd|README\.md|LICENSE|NOTICE|THIRD-PARTY\.md|assets/lightsuit\.ico)$")


def build() -> Path:
    """What Microsoft's compiler needs is put into the programs, so nothing has to be installed before them. And a program
    of an AI that fails for a reason of our own ends alone, and not together with Lightsuit."""
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--target", TARGET, "-p", "lightsuit", "-p", "lightsuit-connector",
         "--bins", "--config", 'profile.release.panic="unwind"'],
        cwd=ROOT, env=os.environ | {"RUSTFLAGS": "-C target-feature=+crt-static"}, check=True,
    )  # fmt: skip
    return Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target") / TARGET / "release"


def git(*words: str) -> str:
    return subprocess.run(["git", *words], cwd=ROOT, capture_output=True, check=True, encoding="utf-8").stdout


def contents(version: str, programs: Path) -> dict[str, bytes]:
    files = {name: (programs / name).read_bytes() for name in PROGRAMS}
    files |= {name: (ROOT / name).read_bytes() for name in git("ls-files", "-z").split("\0") if WANTED.match(name)}
    # The updater in Python knows a download by the first of these, and finds the version in the second.
    files["pyproject.toml"] = f'{CREDIT}\n[project]\nname = "lightsuit"\nversion = "{version}"\n'.encode()
    about = f'{CREDIT}\n"""Every updater finds the version here, also the one in Python."""\n\n__version__ = "{version}"\n'
    files["src/lightsuit/__init__.py"] = about.encode()
    files["src/lightsuit/update.py"] = (ROOT / "tools" / "bridge.py").read_bytes()
    return files


def main() -> None:
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("--programs", type=Path, help="take the finished programs from this folder")
    args = ask.parse_args()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    files = contents(version, args.programs or build())
    out = ROOT / "dist"
    out.mkdir(exist_ok=True)
    package = out / "Lightsuit-Windows.zip"
    made = time.gmtime(int(git("log", "-1", "--format=%ct")))[:6]  # so the same files always make the same download
    with zipfile.ZipFile(package, "w") as packed:
        for name, data in sorted(files.items()):
            packed.writestr(zipfile.ZipInfo(f"Lightsuit/{name}", made), data, zipfile.ZIP_DEFLATED, 9)
    latest = {
        "version": version,
        "url": f"{PAGE}/releases/download/v{version}/{package.name}",
        "sha256": hashlib.sha256(package.read_bytes()).hexdigest(),
        "page": f"{PAGE}/releases/tag/v{version}",
    }
    (out / "latest.json").write_text(json.dumps(latest, indent=2) + "\n", encoding="utf-8")
    whole = sum(map(len, files.values())) / 1e6
    print(f"{package.name}: Lightsuit {version}, {len(files)} files, {package.stat().st_size / 1e6:.1f} MB, unpacked {whole:.1f} MB")


if __name__ == "__main__":
    main()
