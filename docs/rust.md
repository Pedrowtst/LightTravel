# From Python to Rust

Up to version 0.5, Lightsuit was written in Python. Version 0.6 does the same in Rust: one program and a small connector,
and no Python, no Qt and no other libraries that have to be fetched. This page says what that brought, how we know that both
do the same, and what whoever works on Lightsuit has to know because of it.

## What it brought

Both complete versions on the same machine at GitHub, on 23 December 2026. That machine has no graphics card.

| | Python | Rust |
|---|---:|---:|
| From opening Lightsuit to a bar that can be used | 1,071 ms | 100 ms |
| Memory while it waits | 123 MB in four programs | 28 MB in one |
| First answer of the connector for an AI app | 84 ms | 7 ms |
| The download | 26.1 MB | 3.2 MB |
| On the disk | 527.9 MB | 7.0 MB |
| Installing it | 28.5 s | 0.3 s |

And some of its parts on the computer Lightsuit is made on, an i7-11800H with 16 GB and Intel's graphics, the day before:

| | Python | Rust |
|---|---:|---:|
| The bar can be seen, when an AI calls at once | 2,030 ms | 290 ms |
| Memory of the bar alone, which also draws the glass here | 175 MB | 65 MB |
| Programs that an AI writes: steps in a second | 0.2 to 0.7 million | 5 to 31 million |
| Finding a small picture in a full screen | 290 ms | 5 ms |
| Finding the patches of a colour | 5.0 ms | 1.1 ms |

It does not make the model faster. In [the grid test](tests.md#the-test-from-the-skydive-page) a hit takes 553 ms with a
model and 14 ms without one. And a first look at a window takes about as long as before, because that is mostly Windows.

## How we know that they do the same

- **The same input for both.** Rules, texts, places, colours, programs of AIs, whole stories with a made-up person and
  made-up apps: the Python version wrote down what it does, letter by letter and millisecond by millisecond, and tests
  in Rust play it again. These records are still there, as small files beside the tests.
- **Hundreds of programs made by chance**, and 222 written to do harm, went through both languages for AIs.
- **The same trial in real programs**, [as described here](tests.md#on-a-machine-at-github): Notepad, Settings, Explorer,
  Paint, Chrome, Edge and Firefox, with a made-up person who presses Allow with the real mouse. Both passed all 55 checks.
- **The whole way of a package:** a machine that has never seen Lightsuit installs it, gets offered the update by the
  released 0.5.0, presses "Update", goes back, forward again, and removes it. An AI app that stays open meanwhile notices
  nothing.

Not tried in any of this: a real Gemini key, a second or a turned screen, Narrator, an input method such as for Japanese, and
a film in full screen under the new bar.

## What is different on purpose

- **NVIDIA's NOCA controllers are gone.** The assistant that you talk to does the same with windows by itself. Its three
  tools for web pages went with them.
- **The quick model gets JPEG files.** Before, it was WebP, which Windows does not make. How well the model does with them has
  not been measured.
- **What an app may have done is never done again.** If it does not answer in time, the AI is told to look first.
- **The assistant adds to a field** and no longer replaces what stands in it, because that could wipe a document.
- Nine faults in the hands went away while they were written anew. The [list of changes](../CHANGELOG.md) names those that
  somebody could have noticed.

## What must not be thrown away

- **The bridge for old versions**, `tools/bridge.py`. The updater of a version in Python cannot be changed any more. It looks
  for `pyproject.toml` and `src/lightsuit/__init__.py` in a download, and runs `src/lightsuit/update.py` in it with its own
  Python. `tools/pack.py` puts these three small files into every package. Without them, nobody who has 0.5 ever gets
  another version.
- **The folders are called as before.** Shortcuts and the settings of all AI apps point to
  `current\.venv\Scripts\lightsuit-gui.exe` and `lightsuit-mcp.exe`.
- **The line between the connector and the host stays as it is**, with the way in which Python's library proves that both know
  the key. AI apps keep an old connector open for days, and it talks to the newest host.
- **The names of the programs.** Intel's graphics driver goes by the name of the file, we do not know why: until the bar can be
  seen, the very same program took 244 ms as `lightsuit.exe` and 761 ms as `hello.exe`. So measure only under the real name.

## Rules that proved themselves

- **A number before and after** for everything that is meant to be faster.
- **Few libraries:** `windows` from Microsoft, `serde` and `serde_json`. For anything else there has to be a reason in the
  commit. Windows itself brings internet, encryption, pictures, text and sound.
- **`unsafe` stays small**, in the modules that talk to Windows, behind functions that are safe to call.
- **A slow computer is no fault.** Nothing gives up because of time while the other side is still alive.
- **Nothing lets an AI act without the person.** There is no switch for it, not even for tests. The trials have a made-up
  person with a real mouse instead.
- **Windows holds the outermost limit.** Lightsuit gets no more than 4 GB. A program of an AI runs on a thread of its own, and
  one that fails ends alone. If it does not even hear Stop for 40 seconds, Lightsuit lets go of all keys and ends with it.
- **What was made by chance runs in a box.** Every test that runs generated programs gives each process at most 1 GB. On
  22 December 2026 a single generated line, `deque([1]) * 10 ** 18`, filled the memory of the computer that Lightsuit is made
  on, and most likely made it crash.
- **Whatever opens a graphics card names it.** A second card that sleeps takes up to 1,800 ms to wake, so it has to be the one
  that shows the screen. And Windows gives each program only one recording of a screen. The bar needs it for its glass, so
  the host takes its rare pictures of the whole screen in another way.
- **Tests that open windows, click or type run only where `CI` is set**, because on somebody's own computer they would disturb.

## On Linux

Windows code can be checked there, but not run:

```
rustup target add x86_64-pc-windows-msvc
cargo check --target x86_64-pc-windows-msvc --workspace --tests
```

What needs no Windows, such as rules, texts and arithmetic, is in modules without it, so `cargo test` runs that right there.
GitHub tests the rest with every push. With `[package]` in the message of a commit, it also packs that state, installs it on a
clean machine and updates 0.5.0 to it. Nothing is published before there is a tag.
