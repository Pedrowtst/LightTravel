# How Lightsuit works

An AI model has no eyes, no hands and no place on a computer. Lightsuit is the suit it puts on: it shows the
AI a window, gives it a mouse and a keyboard of its own, and shows you what it does. This page explains how,
without any code. The table at the end says where to find each part in the source.

```mermaid
flowchart LR
    A["Claude"] --> C
    B["ChatGPT, Cursor<br>and others"] --> C
    C["Connector<br>(speaks MCP)"] -->|"private line on<br>this computer"| L
    Y(["You"]) -->|"Allow, Stop"| L
    L["Lightsuit<br>one for the whole desktop"] --> W["The window<br>the AI works in"]
    L --> G["The glass bar<br>and the light"]
    L <-->|"only for reflexes"| Q["Quick model"]
```

**There is one Lightsuit for the whole desktop, however many AI apps you use.** Each AI app starts a small
connector, which does nothing but pass messages on. The rules live in Lightsuit itself, so no app can get
around them. The line between the two is protected by a key that only your Windows user can read.

If you only use it through an AI app, you never have to open Lightsuit. It starts when the app needs it, and
leaves again some minutes after the last one is gone.

## Four abilities

An AI gets four tools and not forty. Each one does a lot in a single call, because every extra call to a
big model costs seconds.

| | |
|---|---|
| `look` | A picture of the window, with a numbered list of everything in it that has a name |
| `act` | Up to 40 steps in a row: open, focus, click, type, press, scroll, drag, wait. It stops at the first one that fails, and returns the new picture |
| `react` | A rule that Lightsuit applies by itself, again and again, until time is up |
| `show` | Circles, arrows and notes on your screen, without clicking anything |

Targets have names: *click "Save"*. Lightsuit finds the place, waits up to four seconds for it to appear, and
looks at it once more right before the click. If the place has changed since the AI saw it, there is no click.

## How it sees

- **The window it works in**, through Windows' own way to record a single window. That also works while other
  windows cover it, and it can never show anything but this window.
- **Dialogs and menus**, such as "Save as". Many versions of Windows do not let other programs record them. There
  Lightsuit asks the window to print itself, which takes some milliseconds more and is just as private.
- **The whole screen**, only when the AI starts or asks for it, straight from the graphics card.
- **Names and places** of buttons and fields come from the interface that Windows has for screen readers. Where
  a program tells nothing, Windows' own text recognition reads the picture. Both happen on your computer.

## How it clicks without taking your mouse

Windows has one mouse pointer and one keyboard for everybody. So Lightsuit does not use them. Windows
programs learn about clicks through messages, and Lightsuit sends these messages directly to the window
the AI works in. Your pointer stays where it is, and so does the window in front.

Programs are built in different ways, so there are three ways to do it:

| How the program is built | How Lightsuit works in it | Takes |
|---|---|---:|
| Chrome, Edge, Firefox, everything made like Chrome (such as Discord and VS Code), Qt, classic Windows programs | It sends the click or the key as a message | under 1 ms |
| WPF and the apps of Windows 10 and 11 | It uses the button itself, through the interface for screen readers | 35 to 80 ms |
| Programs that draw everything themselves, dragging, some shortcuts | It borrows the real mouse or keyboard for an instant while you pause, and puts everything back | an instant |

It decides from the way the program is built, never by trying: a button that is pressed twice can do harm.

**When both of you want the same window**, you go first. Lightsuit waits until you have finished, up to 20
seconds, and then tells the AI. Text never goes to a window that you have used since the AI last saw it.

**When your windows cover the one it works in**, it works on. Browsers put a page to sleep once nobody can
see any of it, so such a window moves to the corner of the screen, where a tiny bit still shows,
and goes back to its place afterwards.

## Reflexes

A big model is clever and slow: one answer takes seconds. For a game, a quiz or a queue, that is too late. So
the work is shared. The big model says **what** to do, once: "The first line is a question. Click the right
answer." From then on, a small and quick model decides for every new screen, and Lightsuit clicks.

- It reads the words in one area, or looks at a picture of it, only when something has changed there.
- The quick model has to choose from what is really there. It cannot invent a place.
- When it hesitates, nothing is clicked and the big model gets the question. An AI may allow guessing, for
  places where a wrong click does no harm.
- Words like *send*, *buy* or *delete* end the reflex. Those are for you to decide.

## The glass

The bar, the cards and the notes bend and blur what is really behind them, at the full speed of your screen.
The helmet is home for the AI's light: when it works, the light leaves the helmet and flies to the place
where it clicks, and when it is done, it comes home. An empty helmet means that somebody is out working.

Lightsuit is left out of every screenshot and recording, or the AI would see its own notes. That is
why the [film and the pictures](../README.md) had to be drawn, with the same code that draws the real thing.

During films, games and presentations in full screen, nothing of it shows, and questions wait until you are done.

## Rules that no AI can change

- Nothing happens before you press **Allow**. Lightsuit knows real clicks from its own, so an AI cannot press it.
- Holding **Esc**, or pressing it four times quickly, stops the AI. So does **Stop** in the bar.
- If the bar goes away for any reason, the AI loses its hands: what nobody can see must not happen.
- Terminals, the Run box, scripts and program files are out of reach.
- After a "no", the AI is told not to try it another way.

## Updates

Every version lives in a folder of its own. A new one is downloaded, checked against the fingerprint of the
release, made ready and started once for a trial, all beside the version you are using. Only then does the
name *current* lead to it. That is why an update cannot break what you have, and why going back takes a second.

## Why Python?

Because the language is not what decides the speed. In [the grid test](tests.md#the-test-from-the-skydive-page),
a hit takes 553 ms with a model and 14 ms without one, so nearly all of the time goes to the model and to the way
there and back. The heavy work does not happen in Python either: the graphics card draws the glass, and
Windows and compiled libraries do the rest.

A language such as Rust would start faster (now 0.7 seconds for Lightsuit and 0.2 for a connector), need less
room on the disk, and give one single program file. That is worth having one day, and the connector would be the
place to begin.

## Where to find it in the source

Everything is in [src/lightsuit](../src/lightsuit). Each file begins with what it is for. The tests are in
[tests](../tests), and `real_desktop.py` there is the one that works in real programs.

| Part | Files |
|---|---|
| The connector for AI apps | `mcp_server.py`, `link.py`, `connect.py` |
| The one Lightsuit, with all rules | `host.py`, `desk.py`, `interaction.py` |
| Seeing | `window_screen.py`, `printer.py`, `screen.py`, `uia.py`, `vision.py` |
| Clicking and typing | `hands.py`, `fast_input.py`, `win_control.py`, `awake.py` |
| Noticing you | `takeover.py` |
| Reflexes and the quick model | `reflex.py`, `finders.py`, `judge.py` |
| The bar, the glass and the notes | `overlay.py`, `hud.py`, `glass.py`, `glass_window.py`, `motion.py`, `ink.py` |
| Installing and updating | `update.py`, `place.py`, `about.py` |
| Talking to Lightsuit yourself | `live_agent.py`, `tools.py`, `dialogue.py`, `media.py`, `grounder.py` |
| The matching game | `pairs.py` |
| Who developed it | `credit.py`: each copy of Lightsuit looks whether its files still say so |

`controllers.py` and `creds.py` are for people who also have NVIDIA's NOCA controllers for Windows. Those
programs are not part of Lightsuit, and nothing here needs them.
