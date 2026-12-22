# From Python to Rust

Lightsuit is moving from Python to Rust, one part after the other. Until a part is finished, the Python one stays in use.
At the end there is one program file, and no Python, no Qt and no uv.

## What that brings, and what it does not

Measured on 22 December 2026 on the computer Lightsuit is made on: an i7-11800H with 16 GB.

| | Python | Goal in Rust |
|---|---:|---:|
| From opening Lightsuit to its bar | 2.9 s | under 0.5 s |
| The bar alone, with a sixth of one processor core | 8.7 s | under 2 s |
| First answer of the connector for an AI app | 276 ms | under 30 ms |
| Space on the disk | 459 MB | under 20 MB |

It does not make the model faster. In [the grid test](tests.md#the-test-from-the-skydive-page) a hit takes 553 ms with a
model and 14 ms without one, so Rust can save a part of those 14 ms and nothing of the rest.

What is left of a start is mostly the driver of the graphics card, and no language changes that: 110 ms here. But it
matters how it is asked. A second card that sleeps takes up to 1,800 ms to wake, so the one that shows the screen has to be
named. And Intel's driver goes by the name of the program file, we do not know why: until the bar can be seen, the very same
file takes 244 ms as `lightsuit.exe` and 761 ms as `hello.exe`. So measure only under the final name.

## Where it stands

Step 1 is written. All of it does the same as the Python version, and tests compare the two. Measured on 22 December 2026
on the same computer, each number the middle one of several runs:

| | Python | Rust |
|---|---:|---:|
| The bar can be seen, when an AI calls at once | 2,030 ms | 290 ms |
| The same for the whole app, with the host still in Python | 2,290 ms | 870 ms |
| First answer of the connector for an AI app | 326 ms | 11 ms |
| Memory of the connector | 14 MB | 1 MB |
| Memory of the bar | 175 MB | 65 MB |
| Programs that an AI writes: steps in a second | 0.2 to 0.7 million | 5 to 31 million |
| Finding a small picture in a full screen | 290 ms | 5 ms |
| Finding the patches of a colour | 5.0 ms | 1.1 ms |

Not tried yet: the bar over a real film in full screen, with Narrator, with an input method such as for Japanese, on a
second or a turned screen, and on any other computer. Steps 2 to 4 have not begun.

What step 2 has to know:
- Windows gives each program only one recording of a screen. In the single program, the host and the bar have to share it.
- Python's host opens a graphics card without naming it, which takes half a second here and may wake the wrong one.
- A panic in a program of an AI would end all of Lightsuit now, because the release is built with `panic = "abort"`. With
  `unwind` and `catch_unwind` around `Script::run`, it ends only that program.
- `else:` after a loop is ignored without a word in both languages, and of several `except` only the first one counts. AIs
  write both. They have to work, or to be refused.
- `menus_hold_up_nothing` in the bar's tests can fail when the computer is busy to the last bit.

## The order

Each step leaves a Lightsuit that works.

1. **What people see** (`crates/bar`): the bar, the glass, the notes and the light. It takes the same lines of JSON as
   `lightsuit.overlay`, so the Python host can already use it.
   **What AI apps start** (`crates/connector`), **the language for programs** (`crates/script`) and **finding things in
   pictures** (`crates/sight`).
2. **Windows** (`crates/windows-hands`): seeing windows, reading them, clicking, typing, noticing the person. Then
   **the host** with all rules (`crates/host`).
3. **Talking to Lightsuit yourself**, installing, updating, connecting apps, the command line and the matching game.
4. The same trial in real programs as before, on GitHub's machine, for both versions side by side. Then Python goes.

## The update that brings Rust

Whoever has the Python version gets the Rust one through the updater of the version they have, and that one cannot be
changed any more. So the first Rust package has to look like a Python one from outside:

- one folder with a `pyproject.toml`, and `src/lightsuit/__init__.py` with the version in it. The old updater looks for both.
- `src/lightsuit/update.py`, which the old version runs with its own Python as `--put FOLDER --home FOLDER`. It only has to
  lay out the new version, try it once, and let `current` lead to it.
- `current/.venv/Scripts/lightsuit-gui.exe` and `lightsuit-mcp.exe`. Shortcuts and the settings of all AI apps point there.

The connectors that AI apps have open go on running from the old folder, often for days, and talk to the new host. So the
line between the two stays as it is. Python, its libraries and uv can only be deleted once the last of them has ended.

## Rules

- **The Python version is right.** Same words, same limits, same order of things. Its texts for AIs were found by
  measuring, so they are taken over letter by letter. Whoever thinks something is wrong there writes it down and does not
  quietly change it.
- **Both are asked the same.** For everything that can be compared, a test gives the same input to both and compares what
  comes out: numbers, texts, pictures.
- **A number before and after** for everything that is meant to be faster.
- **Few libraries.** `windows` from Microsoft, `serde` and `serde_json`. For anything else there has to be a reason in the
  commit. Windows itself brings internet, encryption, pictures, text and sound.
- **`unsafe` stays small**, in the modules that talk to Windows, behind functions that are safe to call.
- **A slow computer is no fault.** Nothing gives up because of time while the other side is still alive.
- **Windows holds the outermost limit.** A job object gives Lightsuit no more than 4 GB. In Rust, a program that gets no
  memory ends at once, so the language for AIs also counts what each step makes.
- **What was made by chance runs in a box.** Every test that runs generated programs gives each process at most 1 GB. On
  22 December 2026 a single generated line, `deque([1]) * 10 ** 18`, filled the memory of the computer that Lightsuit is
  made on, and most likely made it crash.
- **Whatever opens a graphics card names it**, and tests on somebody's computer open as few as they can.
- The first line of every file names its developer, as everywhere in Lightsuit.
