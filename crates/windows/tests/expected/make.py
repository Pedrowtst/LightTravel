# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the Python version makes of names, so that the Rust one can be compared with it.

    python crates/windows/tests/expected/make.py        on any computer

app_launcher.py cannot be loaded without Windows, so only its pattern is taken out of it.
"""

import json
import re
from pathlib import Path

HERE = Path(__file__).parent
SOURCE = (HERE.parents[3] / "src" / "lightsuit" / "app_launcher.py").read_text(encoding="utf-8")
TERMINAL = eval(re.search(r"^TERMINAL = (re\.compile\(.*?^\))", SOURCE, re.M | re.S)[1])

TEXTS = """
powershell PowerShell.exe pwsh PWSH.EXE cmd cmd.exe wt wt.exe windowsterminal terminal conhost wsl bash git-bash cscript
wscript mshta rundll32 rundll32.exe notepad wtf cmdlet acmd cmd2 cmd_ _cmd my.cmd setup.cmd terminals determinal
openconsole chrome explorer code python powershell_ise commandprompt promptdecomando
""".split() + [
    "Power Shell", "power  \t shell", "Windows PowerShell", "Windows Terminal", "windows\nterminal", "Command Prompt",
    "command  prompt", "Prompt de Comando", "prompt de  comando", "Git Bash", "git  bash", "MINGW64:/c - bash", "Terminal - zsh",
    "Administrator: C:\\Windows\\System32\\cmd.exe", "read about cmd and more", "a cmd", "écmd", "cmdé", "cmd…", "“cmd”", "ＣＭＤ",
    "power\u00a0shell", "power\u2003shell", "power\u200bshell", "power\x1fshell", "poweRſhell", "power\u0301shell", "Termınal", "TERMİNAL",
    "Kcmd", "bash²", "½bash", "", " ", "Untitled - Notepad", "Bloco de notas", "shell power", "wt 3", "3 wt", "w t", "rundll", "conhost\0",
]  # fmt: skip
QUOTED = ["", "Save", "it's", 'say "hi"', "it's \"both\"", "a\\b", "a\nb\tc\rd", "\x00\x1b\x7f", "ação 🙂", "'"]

names = dict(terminals={t: bool(TERMINAL.search(t)) for t in TEXTS}, quoted={t: repr(t) for t in QUOTED})
text = json.dumps(names, ensure_ascii=True, indent=1) + "\n"
(HERE / "names.json").write_text(text, encoding="utf-8", newline="\n")
print(sum(names["terminals"].values()), "of", len(names["terminals"]), "are terminals")
