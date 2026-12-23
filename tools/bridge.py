# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The way from Lightsuit in Python to the one in Rust. pack.py puts it into the download as src/lightsuit/update.py.

The updater of the versions in Python looks for a file with that name and runs it with its own Python, as
update.py --put FOLDER --home FOLDER. Nobody can change it any more, so this has to stay for as long as there are such
versions. Lightsuit does the work itself. When something goes wrong, the old one shows the last line that it hears.
"""

import subprocess
import sys
from pathlib import Path

done = subprocess.run(
    [str(Path(__file__).resolve().parents[2] / "lightsuit.exe"), "update", *sys.argv[1:]],
    stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, creationflags=subprocess.CREATE_NO_WINDOW,
)  # fmt: skip
sys.stdout.buffer.write(done.stdout)
sys.exit(done.returncode)
