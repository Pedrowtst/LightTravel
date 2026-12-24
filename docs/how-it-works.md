# How LightTravel works

An AI model has no eyes, no hands and no place on a computer. LightTravel is how it gets there: it shows the
AI a window, gives it a mouse and a keyboard of its own, and shows you what it does. This page explains how,
without any code. The table at the end says where to find each part in the source.

```mermaid
flowchart LR
    A["Claude"] --> C
    B["ChatGPT, Cursor<br>and others"] --> C
    C["Connector<br>(speaks MCP)"] -->|"private line on<br>this computer"| L
    Y(["You"]) -->|"Allow, Stop"| L
    L["LightTravel<br>one for the whole desktop"] --> W["The window<br>the AI works in"]
    L --> G["The glass bar<br>and the light"]
    L <-->|"only for reflexes"| Q["Quick model"]
```

**There is one LightTravel for the whole desktop, however many AI apps you use.** Each AI app starts a small
connector, which does nothing but pass messages on. The rules live in LightTravel itself, so no app can get
around them. The line between the two is protected by a key that only your Windows user can read.

If you only use it through an AI app, you never have to open LightTravel. It starts when the app needs it, and
leaves again some minutes after the last one is gone.

## Five abilities

An AI gets five tools and not forty. Each one does a lot in a single call, because every extra call to a
big model costs seconds.

| | |
|---|---|
| `look` | A picture of the window, with a numbered list of everything in it that has a name. Or one part of it in full detail, with its exact colours |
| `act` | Up to 40 steps in a row: open, focus, click, type, press or hold a key, scroll, draw, wait. It stops at the first one that fails, and returns the new picture |
| `react` | Something that LightTravel goes on doing by itself until time is up: a rule for the quick model, a colour to click, or a small program that the AI has written |
| `show` | Circles, arrows and notes on your screen, without clicking anything |
| `listen` | Shows you in the bar what the AI has to say, and waits there for what you say or write next |

To draw, an AI describes shapes the way web pages do, in SVG, because models know that from millions of pictures. The
pointer follows each outline as one stroke, fast where it is nearly straight and slowly where it bends.

Targets have names: *click "Save"*. LightTravel finds the place, waits up to four seconds for it to appear, and
looks at it once more right before the click. If the place has changed since the AI saw it, there is no click.

## How it sees

- **The window it works in**, through Windows' own way to record a single window. That also works while other
  windows cover it, and it can never show anything but this window.
- **Dialogs and menus**, such as "Save as". Many versions of Windows do not let other programs record them. There
  LightTravel asks the window to print itself, which takes some milliseconds more and is just as private.
- **The whole screen**, only when the AI starts or asks for it, straight from the graphics card.
- **Once the program is done.** After a step, LightTravel waits until the window stops moving. But a program that is busy
  with saving, for example, stands still as well. So LightTravel also asks Windows whether it takes messages again. If that
  takes longer than five seconds, the AI is told that the picture may be old, and does not do the same thing twice.
- **Names and places** of buttons and fields come from the interface that Windows has for screen readers. Where
  a program tells nothing, Windows' own text recognition reads the picture. Both happen on your computer.

## How it clicks without taking your mouse

Windows has one mouse pointer and one keyboard for everybody. So LightTravel does not use them. Windows
programs learn about clicks through messages, and LightTravel sends these messages directly to the window
the AI works in. Your pointer stays where it is, and so does the window in front.

Programs are built in different ways, so there are three ways to do it:

| How the program is built | How LightTravel works in it | Takes |
|---|---|---:|
| Chrome, Edge, Firefox, everything made like Chrome (such as Discord and VS Code), Qt, classic Windows programs | It sends the click or the key as a message | under 1 ms |
| WPF and the apps of Windows 10 and 11 | It uses the button itself, through the interface for screen readers | 35 to 80 ms |
| Programs that draw everything themselves, dragging, some shortcuts | It borrows the real mouse or keyboard for an instant while you pause, and puts everything back | an instant |

It decides from the way the program is built, never by trying: a button that is pressed twice can do harm.

Two things that sound like details, and are not:

- **A key stays down for 40 milliseconds.** Many small games look at the keyboard only once for each picture. Of
  20 keys that went up again at once, such a game saw none, and from 10 milliseconds on it saw all 20.
- **A line must not carry anything away.** Where something can be dragged, the same movement would pick it up and
  drop it where *your* mouse is. LightTravel notices that, puts the thing back and tells the AI.

**When both of you want the same window**, you go first. LightTravel waits until you have finished, up to 20
seconds, and then tells the AI. Text never goes to a window that you have used since the AI last saw it.

**When your windows cover the one it works in**, it works on. Browsers put a page to sleep once nobody can
see any of it, so such a window moves to the corner of the screen, where a tiny bit still shows,
and goes back to its place afterwards.

## Working with an AI app through the bar

An AI app starts its tools, and never the other way round: LightTravel cannot write anything into a chat. So it works with
a tool that waits. You say "work with me through LightTravel" in a session of Claude, ChatGPT or another app, once. Its AI
calls `listen`, and the bar asks what it shall do. What you say or write there is the answer of that tool, together with a
picture of how it looks right now. The AI does it, calls `listen` again with what it has to tell you, and so on.

- **The model is the one of that session**, with all that you have talked about there. You pay nothing besides the plan that
  you have for that app.
- **What you say while it works** is told to it at the end of its next step.
- **Your words are your yes.** They come from the bar, where LightTravel lets no AI write. After "send it to Ana", it presses
  *Send* without asking again. That holds until it listens the next time.
- **Stop and Esc** end what it does, and then it has to listen to you before it can do anything else.
- **Your AI app asks, too**, the first time that it uses each of the five tools. *Always allow* is fine there, because
  LightTravel itself asks you about everything that matters.
- **It does not wait for ever**, because each time that it goes on waiting costs a little of your plan. Claude Code goes on
  without a tool that takes longer than two minutes, so the AI calls it anew before that. After ten minutes without a word,
  it is told to end. Close the bar, and it is told so at once.

You can write without any key. To speak, open LightTravel itself and give it a key from Google, because a model there
writes down what you say. When you work with no app like this, LightTravel's own assistant is there, with a key from
Anthropic or Google.

## Talking to LightTravel itself

Its own assistant uses the same desk as the AI apps. One model writes down what you say, and another one thinks. What makes
the difference is *when*:

- **It lets you finish.** People pause in the middle of a sentence. So the words decide how long it waits: about a second
  after a whole sentence, and more than two after half of one. The microphone's line stays open over all pauses. When it is
  cut there, words get lost.
- **It thinks ahead.** A model needs most of a second to answer. So it begins in the pause, before anybody knows whether that
  was all. Nothing of it happens or shows until then, and when you go on, it is forgotten.
- **One mind does it all.** Claude Sonnet 5.6 decides for itself whether it has to think first. "Open Paint" begins after about a
  second, "find the cheapest flight to Lisbon" after two, and a drawing grows in parts, so that you see something soon. It keeps
  the whole conversation: "make the legs longer" is easy for whoever knows where it has drawn them. What it had in mind before
  you went on speaking is taken back, as if it had never been. A smaller model, such as Claude Haiku 5.5, is quick and costs a
  twentieth, but needs help: it hands what is hard to one that takes its time. [How we chose](models.md).
- **It hears of a failure at once.** When a step does not work, nobody waits until the model has written the rest of its plan. It is
  cut off, sees what went wrong, and takes another way.
- **Whoever speaks to it gets an answer, and nobody else.** A small model of its own hears each sentence and decides in half
  a second whom it is for. "Good night" is for LightTravel, "no mum, I am eating later" is not. When it cannot tell,
  LightTravel answers. Half a sentence gets a few seconds more, and then it asks for the rest. Whoever tells what they think
  is not interrupted: a mere remark gets one sentence, and only after three seconds of silence. We have measured that with 182
  sentences, twice each: 99 of 100 that were for LightTravel got an answer, and 83 of 100 that were for somebody else were left
  alone. When in doubt, it is better to answer once too often than not at all.
- **A remark does not stop its hand.** While it works, somebody else listens and decides in half a second whether what you
  say changes something now, can wait until this is done, or was not meant for it.
- **It covers nothing that you read.** Before it writes, LightTravel measures on your computer where on the screen there is
  text, and takes the free place that is nearest to the bar.

## Reflexes

A big model is clever and slow: one answer takes seconds. For a game, a quiz or a queue, that is too late. So
the work is shared. The big model says **what** to do, once: "The first line is a question. Click the right
answer." From then on, a small and quick model decides for every new screen, and LightTravel clicks.

- It reads the words in one area, or looks at a picture of it, only when something has changed there.
- The quick model has to choose from what is really there. It cannot invent a place.
- When it hesitates, nothing is clicked and the big model gets the question. An AI may allow guessing, for
  places where a wrong click does no harm.
- Words like *send*, *buy* or *delete* end the reflex. Those are for you to decide.

## Programs that the AI writes itself

A rule needs somebody who knows it. In a game that the AI has never seen, nobody does. So LightTravel helps it to find
out like a person would. With the one word `explore()` it presses the arrow keys and Space for a moment each, moves
its mouse, and compares what is on the screen. In a game with falling drops, the AI gets this after ten seconds:

```
By itself: #e0a11f 40x40 goes down 212 a second.
left: #16202e 118x22 went left by 96 to 254,843.
right: #16202e 118x22 went right by 100 to 345,843.
It moves as long as the key is down, about 424 a second, and a short press moves it by 18.
Nothing moved with up, down, space, the mouse.
```

If it tries out keys or clicks of its own, it is told in the same way what each of them did. This is from a game
in which a fox eats fruit, and the fruit of a wrong colour bites:

```
left: #8b4fd8 58x64 went left by 88 to 445,295.
down: nothing moved; “Hearts:” looks different.
left: #8b4fd8 58x64 went left by 88 to 358,295.
```

Then the AI writes its own reflex, and LightTravel runs it about a hundred times a second, on your computer, without
any model and without any cost. For the falling drops it can look like this:

```python
# Catch the yellow drops and keep away from the blue ones
click("Play")
while look():
    bowl = things("#16202e", inside=[48, 820, 620, 870])
    good = things("#e0a11f", inside=[48, 180, 620, 820], least=500)
    bad = things("#1f7ae0", inside=[48, 700, 620, 860], least=500)
    if not bowl:
        continue
    x = bowl[0].x
    near = [d for d in bad if abs(d.x - x) < 90]
    to = max(good, key=lambda d: d.y).x if good else x
    if near:
        hold("left" if near[0].x > x else "right")
    elif abs(to - x) > 12:
        hold("left" if to < x else "right")
    else:
        release()
```

Two colours fall, and chance decides which of them costs points. That has to be found out first. Written by
somebody who knew it, this program got 19, 21 and 21 points in three games, and 15 were asked for.

When a program has ended, the AI is told what still moves by itself. A game that is over and one that goes on look the same in
a single picture.

An AI app's program begins only after your yes, and the card says which keys it can press. When you have asked LightTravel
itself, that was your yes. Then it asks only about a program that can press a key which sends or deletes something.

Where colours and words are not enough, a program can ask the quick model: `find("the red car")` or
`ask("Which way is free?", ["left", "right"])`. That takes about half a second, and the picture goes to that model.
The same question about the same picture is asked only once.

**What the AI gets back** is what it needs to do better the next time: what the program never found, and where the
closest thing was. What has moved, and what has never moved, whatever it did. Where the time went. Its own notes, and
four pictures from while it ran.

**AIs count in different ways.** Some name a place in pixels, others from 0 to 1000, whatever the size of the picture.
Telling them does not help: the cheapest model we tried gave the same wrong place four times in a row. So when
LightTravel notices that an AI counts like that, its pictures are exactly 1000 x 1000 from then on, and both ways to
count are the same.

**What such a program can do is little, on purpose:**

- It looks like Python, but LightTravel reads and runs it itself. It knows no files, no internet and no other
  programs, and there is no way from it to any of them.
- It sees only the one window it was started in, and acts only there.
- The card that asks you names the keys it can press. It cannot press any others. If Enter or Delete is among them,
  the card comes for each window.
- Before each click it reads what is written there. Words like *send*, *buy* or *delete* end it.
- It ends after 50 seconds at the latest. Your mouse and your keyboard go first, and Esc stops it.

## The glass

The bar, the cards and the notes bend and blur what is really behind them, at the full speed of your screen.
The drop at the top is home for the AI's light. When the AI works, its light flies to the place where it clicks, and
the ray in the drop points there. When it is done, the light comes home. Close the bar, and the drop flies back to the
taskbar. One click there, and it is here again.

LightTravel is left out of every screenshot and recording, or the AI would see its own notes. That is
why the [film and the pictures](../README.md) had to be drawn, with the same code that draws the real thing.

During films, games and presentations in full screen, nothing of it shows, and questions wait until you are done.

## Rules that no AI can change

- Nothing happens before you press **Allow**. LightTravel knows real clicks from its own, so an AI cannot press it.
- Holding **Esc**, or pressing it four times quickly, stops the AI. So does **Stop** in the bar.
- If the bar goes away for any reason, the AI loses its hands: what nobody can see must not happen.
- Terminals, the Run box and typing into the Start menu are out of reach, and so is every script or program file
  that can be recognised by its name.
- After a "no", the AI is told not to try it another way.

## Updates

Every version lives in a folder of its own. A new one is downloaded, checked against the fingerprint of the
release, made ready and started once for a trial, all beside the version you are using. Only then does the
name *current* lead to it. That is why an update cannot break what you have, and why going back takes a second.

## Why Rust?

Not because of the model. In [the grid test](tests.md#the-test-from-the-skydive-page), a hit takes 553 ms with a model
and 14 ms without one, so nearly all of the time goes to the model and to the way there and back. No language changes that.

But LightTravel should be there the moment you need it, and take next to nothing from your computer while it waits. In Rust it
is one program and a small connector, and nothing has to be fetched while it is installed. On a machine at GitHub, which has
no graphics card:

| | |
|---|---:|
| The download | 3 MB |
| On the disk | 7 MB |
| Installing it | under 1 s |
| From opening it to a bar that you can use | 0.1 s |
| Memory while it waits | 28 MB |
| The first answer to an AI app | 7 ms |

[Working on LightTravel](working-on-it.md) has the rules by which it stays like that.

## Where to find it in the source

Everything is in [crates](../crates). Each file begins with what it is for. The tests are beside the code they are about,
and [crates/trial](../crates/trial) works in real programs.

| Part | Where |
|---|---|
| The one program: opening, installing, updating, connecting AI apps, the command line | `app` |
| The connector for AI apps | `connector` |
| The host with all rules | `host`, `policy`, `settings` |
| Seeing | `eyes` |
| Clicking and typing, and noticing you | `hands`, `windows` |
| Reflexes and the quick model | `reflex`, `sight`, `judge` |
| Programs that the AI writes | `script` is the language, `reflex/src/program` is what they can see and do, `sight/src/explore.rs` finds out what moves when |
| The bar, the glass and the notes | `bar` |
| Talking or writing to LightTravel yourself | `voice`, and `brain` for the models that think |
| The way to the internet | `web` |
| The matching game | `app/src/pairs.rs` |
| Who developed it | `app/src/credit.rs`: a copy whose files no longer say so can neither be built nor started |
