# Working on LightTravel

[How to help](../CONTRIBUTING.md) says how to begin, and [How it works](how-it-works.md#where-to-find-it-in-the-source) where to
find what. This page has what must not change, and what proved itself.

## What must not change

- **Where an installed LightTravel has its programs.** Shortcuts lead to `current\lighttravel.exe`, and the settings of all AI apps
  to `current\lighttravel-mcp.exe`.
- **The line between the connector and the host.** AI apps keep an old connector open for days, and it talks to the newest
  host.
- **The names of the programs.** Intel's graphics driver goes by the name of the file, we do not know why: until the bar can be
  seen, the very same program took 244 ms under its name at that time, `lightsuit.exe`, and 761 ms as `hello.exe`. So measure
  only under the real name.

## Rules that proved themselves

- **A number before and after** for everything that is meant to be faster.
- **Few libraries:** `windows` from Microsoft, `serde` and `serde_json`. For anything else there has to be a reason in the
  commit. Windows itself brings internet, encryption, pictures, text and sound.
- **`unsafe` stays small**, in the modules that talk to Windows, behind functions that are safe to call.
- **A slow computer is no fault.** Nothing gives up because of time while the other side is still alive.
- **Nothing lets an AI act without the person.** There is no switch for it, not even for tests. The trials have a made-up
  person with a real mouse instead.
- **Windows holds the outermost limit.** LightTravel gets no more than 4 GB. A program of an AI runs on a thread of its own, and
  one that fails ends alone. If it does not even hear Stop for 40 seconds, LightTravel lets go of all keys and ends with it.
- **What was made by chance runs in a box.** Every test that runs generated programs gives each process at most 1 GB. On
  22 December 2026 a single generated line, `deque([1]) * 10 ** 18`, filled the memory of the computer that LightTravel is made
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
clean machine and updates an older copy to it. Nothing is published before there is a tag.
