# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Packs what people download: the program, and uv, which gets Python and the libraries.

    python tools/pack.py [--uv uv.exe]    writes dist/Lightsuit-Windows.zip and dist/latest.json

An installed Lightsuit reads latest.json from the newest release to see whether it is up to date.
"""

import argparse
import hashlib
import io
import json
import re
import subprocess
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PAGE = "https://github.com/Pedrowtst/lightsuit"
UV = "https://github.com/astral-sh/uv/releases/download/0.11.13/uv-x86_64-pc-windows-msvc.zip"
UV_SUM = "0953ac2ef4fbe47ad469bfa80b658a577a02c4d73a2fb9c4c7c70dda432efded"
WANTED = re.compile(
    r"src/lightsuit/|assets/[^/]+$|(Install Lightsuit\.cmd|pyproject\.toml|uv\.lock|README\.md|LICENSE|NOTICE|"
    r"THIRD-PARTY\.md|\.python-version|\.env\.example)$"
)


def uv() -> bytes:
    with urllib.request.urlopen(UV, timeout=120) as answer:
        data = answer.read()
    if hashlib.sha256(data).hexdigest() != UV_SUM:
        raise SystemExit("uv arrived damaged.")
    with zipfile.ZipFile(io.BytesIO(data)) as packed:
        return packed.read("uv.exe")


def main() -> None:
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("--uv", type=Path, help="use this uv.exe instead of downloading it")
    args = ask.parse_args()
    text = (ROOT / "src" / "lightsuit" / "__init__.py").read_text(encoding="utf-8")
    version = re.search(r'__version__ = "([\d.]+)"', text)[1]
    listed = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True)
    files = [f for f in listed.stdout.decode().split("\0") if WANTED.match(f)]
    out = ROOT / "dist"
    out.mkdir(exist_ok=True)
    package = out / "Lightsuit-Windows.zip"
    with zipfile.ZipFile(package, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as packed:
        for name in sorted(files):
            packed.write(ROOT / name, f"Lightsuit/{name}")
        packed.writestr(
            zipfile.ZipInfo("Lightsuit/uv.exe", (2026, 1, 1, 0, 0, 0)),
            args.uv.read_bytes() if args.uv else uv(), zipfile.ZIP_DEFLATED,
        )  # fmt: skip
    latest = {
        "version": version,
        "url": f"{PAGE}/releases/download/v{version}/{package.name}",
        "sha256": hashlib.sha256(package.read_bytes()).hexdigest(),
        "page": f"{PAGE}/releases/tag/v{version}",
    }
    (out / "latest.json").write_text(json.dumps(latest, indent=2) + "\n", encoding="utf-8")
    print(f"{package.name}: Lightsuit {version}, {len(files)} files, {package.stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
