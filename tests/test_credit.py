# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Lightsuit says who developed it: in every file, in the README, in NOTICE and in the download."""

import os
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from lightsuit import __author__, __version__, credit

ROOT = Path(__file__).resolve().parents[1]
KINDS = (
    "src/**/*.py", "tests/*.py", "tools/*.py", "assets/**/*.py", "docs/*.html", "*.cmd",
    ".github/workflows/*.yml", "pyproject.toml", "Cargo.toml", "crates/**/*.toml", "crates/**/*.rs", "crates/**/*.hlsl",
)  # fmt: skip


def read(name: str) -> str:
    return (ROOT / name).read_text(encoding="utf-8")


class Credit(unittest.TestCase):
    def test_every_file_of_the_code_names_its_developer(self):
        files = [file for kind in KINDS for file in ROOT.glob(kind)]
        self.assertGreater(len(files), 70)
        for file in files:
            with self.subTest(file.name):
                self.assertIn(credit.LINE, "".join(file.read_text(encoding="utf-8").split("\n", 2)[:2]))

    def test_lightsuit_looks_at_every_file_it_consists_of(self):
        names = sorted(file.stem for file in (ROOT / "src" / "lightsuit").glob("*.py"))
        self.assertEqual(sorted(credit._FILES), names, "add a new file to the list in credit.py")
        self.assertEqual((credit.lost(), __author__), ("", "Pedro"))

    def test_so_do_the_readme_the_licence_and_the_download(self):
        self.assertIn('Developed by <a href="https://github.com/Pedrowtst"><b>Pedro</b></a>', read("README.md")[:900])
        self.assertIn("Lightsuit was developed by [Pedro]", read("README.md").split("## Licence")[1])
        self.assertTrue(read("NOTICE").startswith(credit.LINE))
        self.assertIn("Version 2.0, January 2004", read("LICENSE")[:200])
        self.assertIn('license-files = ["LICENSE", "NOTICE"]', read("pyproject.toml"))
        wanted = runpy.run_path(str(ROOT / "tools" / "pack.py"))["WANTED"]
        self.assertTrue(wanted.match("NOTICE") and wanted.match("LICENSE"))

    def start(self, change) -> tuple[int, str]:
        """Starts a copy of Lightsuit after a change to it."""
        with tempfile.TemporaryDirectory() as folder:
            copy = Path(folder, "lightsuit")
            shutil.copytree(ROOT / "src" / "lightsuit", copy, ignore=shutil.ignore_patterns("__pycache__"))
            change(copy)
            done = subprocess.run(
                [sys.executable, "-c", "import lightsuit; print(lightsuit.__version__)"],
                env={**os.environ, "PYTHONPATH": folder}, cwd=folder, capture_output=True, text=True,
            )  # fmt: skip
            return done.returncode, done.stdout + done.stderr

    def test_a_copy_that_has_lost_it_does_not_start(self):
        def without_a_line(copy: Path) -> None:
            file = copy / "glass.py"
            file.write_text(file.read_text(encoding="utf-8").split("\n", 1)[1], encoding="utf-8")

        def another_name(copy: Path) -> None:
            for file in copy.glob("*.py"):
                file.write_text(file.read_text(encoding="utf-8").replace("Pedro", "Somebody"), encoding="utf-8")

        for change, file in (without_a_line, "glass.py"), (another_name, "credit.py"):
            with self.subTest(change.__name__):
                code, said = self.start(change)
                self.assertEqual(code, 1)
                self.assertIn(f"no longer says who developed it (in {file})", said)

    def test_an_honest_version_of_ones_own_does(self):
        def own_version(copy: Path) -> None:
            (copy / "mine.py").write_text("# Copyright (c) 2027 Somebody\n", encoding="utf-8")
            (copy / "pairs.py").unlink()

        code, said = self.start(own_version)
        self.assertEqual((code, said.strip()), (0, __version__))


if __name__ == "__main__":
    unittest.main()
