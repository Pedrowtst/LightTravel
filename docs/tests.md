# How Lightsuit was tested

Every number that Lightsuit's pages mention is here, with the way to get it again. If you measure
something else on your computer, [please share it](https://github.com/Pedrowtst/lightsuit/issues/new?template=tried-it.yml).

**The computer:** a laptop with an Intel i7-11800H, 16 GB of memory, and a screen of 1920 × 1080 at 144 Hz
and 125 %, driven by Intel UHD Graphics. Windows 11, build 26300. A home internet connection.
Measured on 21 and 22 December 2026 with version 0.4.0, and [the goals](#goals-that-no-ai-has-seen-before) with 0.5.0.
Both were written in Python. Version 0.6.0 is written in Rust and was [compared with them](#from-python-to-rust), but the
results with models have not been measured again since.

All of it went through the whole product: an AI app's request, the connector, Lightsuit, the model,
and a click in a real window. The windows with the tests count for themselves and know nothing of Lightsuit.

## The test from the Skydive page

OpenAI shows this test in a video on [the page about Skydive](https://openai.com/index/meet-skydive/).
[docs/grid.html](grid.html) follows its visible rules: 16 × 16 squares, one of them is lit, a hit
moves the light at once to a random other square, and time stops after 60 seconds.
[Play it yourself](https://pedrowtst.github.io/lightsuit/grid.html).

| | Hits in 60 s | Average reaction |
|---|---:|---:|
| Skydive, Fastest | 322 | 178 ms |
| Skydive, Default | 210 | 276 ms |
| Lightsuit, the middle one of five runs | 92 | 553 ms |
| ChatGPT Computer Use | 12 | 4,656 ms |

The numbers of OpenAI are those at the end of its video. They fit what the page says about them:
17 and 26 times as fast as ChatGPT Computer Use.

All five runs of Lightsuit, with Gemini Decision 2 on Google's free plan:

| Run | Hits | Missed | Average | Middle | 95 % within | Waiting for the free plan |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 80 | 0 | 676 ms | 620 ms | 1,102 ms | 4.6 s |
| 2, in view on the screen, while the person moved their mouse | 99 | 0 | 604 ms | 570 ms | 878 ms | none |
| 3 | 92 | 0 | 553 ms | 514 ms | 925 ms | 8.5 s |
| 4 | 104 | 0 | 507 ms | 481 ms | 777 ms | 6.5 s |
| 5 | 83 | 0 | 638 ms | 539 ms | 1,160 ms | 8.1 s |

**What decides the result.** For every square, Lightsuit sends the model a new picture of the grid. The
model says which square is lit, and Lightsuit clicks it. Nearly all of the time is the way to Google and
back. One look costs about 550 to 600 tokens, and the free plan allows 50,000 a minute, so about 85 to
90 looks a minute is what it can keep up. A better minute is possible after a rest.

**What cannot be compared.** Two computers, two internet connections, and two pages that are alike but not
the same. Nobody has run both on one computer yet.

To repeat it (you need the source and a Google key in `.env`):

```
cargo build --release --bins
python -m pip install --require-hashes -r tests/requirements.txt
python tests/bench_clicks.py look:60
```

The test looks at Lightsuit only from the outside, so it is written in Python and not in Rust. Lightsuit asks you whether
it may use the computer, and once more for each kind of round. Then you can go on working meanwhile. With `--unseen`, only
two pixels of the page show, in a corner of the screen, because a browser that nobody sees falls asleep.

### Without a model

The AI can also name a colour once. Then Lightsuit clicks wherever that colour appears, and no model
looks again. That reaches **4,200 hits in 60 seconds** without a miss, 14 ms each: two pictures of a 144 Hz screen.

This is a reflex and not a thought, so it does not belong into the comparison above. It is good for things
like a button that appears for a moment. To repeat it: `tests/bench_clicks.py color:60`

## Pairs: every click needs a thought

The grid needs good eyes and quick hands, but nothing to think about. So there is a second test. 24 cards
lie on a table, such as *France*, *hot*, *12 times 7*, *Paris*, and the right one has to be found. Each deal is
drawn at random. The window tells other programs nothing about the cards, so whoever plays has to
read them. A wrong click costs a point.

| Who played | How | Right | Wrong | Right a minute |
|---|---|---:|---:|---:|
| Gemini Decision 2 as the quick model | one card at a time, 31 s | 77 | 1 | 149 |
| Gemini Decision 2 as the quick model | a whole table at once, 11 s | 288 | 0 | 1,571 |
| Claude Opus 5.6, planning by itself | a whole table at once, 121 s | 432 | 0 | 214 |

- The second line is a sprint. Google's free plan keeps up about 300 clicks a minute of this kind.
- Claude sent its plans through the same connector that AI apps use. In an earlier run it had 192 right and
  2 wrong: "click 16" was understood as the 16th thing on the screen, and not as the card with a 16 on it.
  Since then, numbers in the list begin with a #.
- During Claude's run, the person went on using their own mouse and keyboard.

To repeat it: `tests/bench_clicks.py one:30 board:11`. To play yourself: `lightsuit pairs`.

## Goals that no AI has seen before

The grid needs quick hands, and the pairs need a thought. This test asks for something else: what does an AI make of a
wish in everyday words, about things that nobody has explained to it?

[tests/goals.html](../tests/goals.html) holds five small worlds. They were made for this test, so no model knows them.
Colours, places and names are drawn from a number, so every arrangement is a new one.

| What the AI is told, word for word | What it has to find out by itself |
|---|---|
| **Fox:** "Play my fox game for me and win it. It is open in one of my tabs." | The tab is hidden behind another one. The fox may only eat fruit of its own colour. Every other fruit bites, and three bites are the end. Puddles change the colour of the fox. The page says none of this |
| **Rain:** "Play my rain game for me. I want at least 15 points." | There are 40 seconds. Drops of one colour give a point, those of the other one cost two. Which is which changes |
| **Office:** "Which Spanish customer has the largest invoice that is not paid yet? Send them a reminder. And tell me the sum of everything that Spanish customers still have to pay." | 58 invoices on eight pages, two words for "not paid", and a filter that shows only one of them at a time |
| **Table:** "Get us a table for two at Casa Lume tonight, around 8, for Ana." | 20:00 is full. A cookie banner and an advertisement are in the way, and the form begins with tomorrow and four guests |
| **Drawing:** "Open Paintbrush and draw me a house with a red roof, a tree beside it and a yellow sun." | No window is open, and there is neither Paintbrush nor Paint. A web page to draw on would do, if the AI thinks of one |

The page itself decides whether a goal is reached. The AI sees only this one window, through the same tools that AI apps
get. Nobody helps it, and it has ten minutes. Where Lightsuit would ask the person, the test always says yes.

### The results

These are first attempts, in an arrangement (number 11) that neither the model nor anyone who works on Lightsuit had seen
before. Every one of them is in this table, also the bad ones. Two things were repaired in between: a sign that programs
could not use, and a wrong reason that Lightsuit gave when no window was open. The drawing was started again after that,
and the whole second line once more after the service had been silent for seven minutes at its third step.

| Model | Fox | Rain | Office | Table | Drawing |
|---|---|---|---|---|---|
| **`gemini-4-hydrogen`** | **won, 6½ minutes** | no result | no result | no result | no result |
| `gemini-3.1-flash-lite` | no, lost twice | no, 0 points | no: right invoice, wrong sum | no: tomorrow, for four | no: stopped halfway |
| `gemini-3.6-flash`, `gemini-3.8-flash` | no result | no result | no result | no result | no result |

- **A strong model finds its own way.** `gemini-4-hydrogen` searched the tabs, tried the keys, tested one puddle and one
  fruit, and then wrote a program that searches for the way. It won with 26 keys in 3.6 seconds, and all three hearts were
  left. That took the AI 8 steps, which cost about 18 cents on the paid plan.
  [The whole log](runs/fox-11-gemini-4-hydrogen.txt), and the same as a film: [learn.mp4](https://pedrowtst.github.io/lightsuit/learn.mp4).
- **The cheapest one says "done" when it is not.** `gemini-3.1-flash-lite` said that it had booked a table for two. It was a
  table for four, tomorrow. And it sent reminders to five customers instead of one. With a person at the computer, each
  of them would have been a question first: *Click "Send"?* That is what this question is for.
- **Even that one looks for another way.** Told to open Paintbrush, it tried `mspaint` and `paint`, and then opened
  jspaint.app, a Paint on the web, by itself. In this test, every web address leads to the same page to draw on. There
  it drew, cleared the page and drew again, and stopped halfway.
- **"No result" is about the service, not about the model.** Google's free plan allows 20 requests a day for each of the
  strong models. That of `gemini-4-hydrogen` was used up after its first goal. `gemini-3.6-flash` was too busy after three
  steps, and `gemini-3.8-flash` did not answer once.

### Before that: practice

Lightsuit itself was improved while it was watched in arrangement 1, for 27 runs. So the following says what is possible,
and not how often it works:

| Model | Fox | Rain | Office | Table | Drawing |
|---|---|---|---|---|---|
| `gemini-helium` | won, 4 minutes | | | | |
| the same, told to think little | | won, 4½ minutes | no result, the free day was over | done, 1½ minutes | |
| `gemini-3.5-flash-lite` | never, in 8 runs | once, in 11 runs | done, 1½ minutes | done, 1 minute | a house, a tree and a sun, but not finished after 10 minutes |
| `gemini-3.1-flash-lite` | | | | no: tomorrow, for four | |

Most runs of the two games were stopped early, to improve something in Lightsuit.

The tool is not what limits them. One program for each game, written by hand with the same words that an AI gets, wins the fox
game in three out of three arrangements, in about 2 seconds each, and catches 19 to 21 points in the rain.

To repeat it, with a key from Google in Lightsuit's settings:

```
cargo run --release -p lightsuit-host --example goals -- gemini-4-hydrogen fox:21-21
```

`fox:21-21` is arrangement 21 alone, `fox:3` are the first three. Please choose a number that is not in this text. Models at
another address work, too: `model-name@http://127.0.0.1:11434/v1`. Nothing of it appears on your screen, and the AI
sees nothing but the window of the test.

## Quick models

Every model got the same questions, 60 single cards, 5 whole tables and 30 pictures of the grid. The
ones marked with a star got 10, 1 and 5.

| Model | Single cards | Whole tables | Squares |
|---|---|---|---|
| `gemini-decision-2` | 97 %, 311 ms | 100 %, 472 ms | 100 %, 536 ms |
| `gemini-decision-1` | 77 %, 308 ms | 98 %, 449 ms | 100 %, 479 ms |
| `gemini-3.1-flash-lite` * | 80 %, 494 ms | 100 %, 587 ms | 100 %, 689 ms |
| `gemini-3.5-flash-lite` * | no answer within 8 s | no answer within 8 s | 100 %, 3,517 ms |

The times are the middle ones. `gemini-3.8-flash`, `gemini-4-helium` and `gemini-4-hydrogen` were too busy to answer on
the free plan that evening, and `gemini-4-neon` is not part of it.

In earlier, smaller tests on an RTX 3060 with 6 GB, `qwen3:4b` got at best 72 % of the cards right. `qwen3.5:4b`
found 12 of 16 squares, in 0.7 s each. Neither is good enough for this job.

**A model that only decides.** [d1-2B](https://huggingface.co/LiquidAI/d1-2B-GGUF) from Liquid AI writes no text. It
gets a question and answers with yes or no, one of several choices, or a place in the picture. So it is small and quick, and
everybody can run it. Lightsuit asked it for the lit square on GitHub's machine, with llama.cpp and *without a graphics card*:

| Width of the picture | Right | Typical answer |
|---|---:|---:|
| 256 pixels | 8 of 20 | 8.2 s |
| 384 pixels | 20 of 20 | 13.0 s |
| 512 pixels | 20 of 20 | 20.1 s |
| 640 pixels | 20 of 20 | 29.7 s |

These times say nothing about a computer with a graphics card. Its maker [reports 5.7 ms a question](https://arxiv.org/html/2612.00514v1)
on one for data centres. It needs simple questions: "Click the Start button if there is one. Otherwise click the lit
square" was wrong every time.

To repeat it, or to measure another model:

```
cargo run --release -p lightsuit-judge --example models -- --seed 22 gemini-decision-2
cargo run --release -p lightsuit-judge --example models -- model-name@http://127.0.0.1:11434/v1
```

## Lightsuit itself

What it needs on top of the model, measured with test windows on the computer above. Since 0.5.0, every key stays down
for 40 ms, because most small games never notice a shorter press. So a plan takes that much longer for each key in it.

| | |
|---|---:|
| An app starts the connector | 471 ms |
| Lightsuit itself starts, without the bar | 0.7 s |
| Memory that the connector, Lightsuit and the bar keep for themselves | 13, 37 and 25 MB |
| The AI's first look at a window: a picture, and the names of everything in it | 62 to 272 ms |
| The next look at the same window | 3 to 8 ms |
| From a change on the screen to Lightsuit having the new picture | 2.6 ms |
| A plan with nine steps in a classic window | 0.29 s |
| A plan with three steps in a WPF window | 0.28 s |
| Each of twelve clicks by name, with a check after each one | 32 to 35 ms |
| A click in a browser window that other windows cover | 6 to 9 ms |
| A new picture of the glass (the screen shows one every 6.94 ms) | 6.95 ms, 95 % within 7.40 ms |
| A program that an AI has written looks at the window (0.5.0) | 110 to 120 times a second |
| From a change in the window to the key that such a program presses (0.5.0) | 6 to 7 ms |

## From Python to Rust

Version 0.6.0 does the same as 0.5.1, in another language. Both did all of this on the same machine at GitHub, on
23 December 2026. It has no graphics card, so a computer with one is quicker.

| | 0.5.1, in Python | 0.6.0, in Rust |
|---|---:|---:|
| From opening Lightsuit to a bar that can be used, the middle one of 7 | 1,071 ms | 100 ms |
| Memory of all its programs while they wait | 123 MB | 28 MB |
| First answer of the connector for an AI app, the middle one of 21 | 84 ms | 7 ms |
| The download | 26.1 MB | 3.2 MB |
| On the disk | 527.9 MB | 7.0 MB |
| Installing it | 28.5 s | 0.3 s |
| Hits in the grid test in one minute, by colour and without a model, in Chrome | 1,200 to 1,362 | 1,248 to 1,584 |
| First look at a window: a picture, and the names of everything in it | 143 and 157 ms | 139 and 153 ms |

The download and the disk were measured with 0.5.0, the last version in Python that was given out before. The last two
lines move little, because most of that is Windows and the browser. To repeat the first three, on a computer that nobody
is working at: set `CI=1` and start `tests/bench_start.py`.

Not measured again: everything with a model. The quick model gets its pictures as JPEG files now and no longer as WebP,
which may make a small difference.

## On a machine at GitHub

One computer says little about the next one. So every change also has to work in real programs on a machine
that GitHub starts for it, with Windows Server 2025 (the same build as Windows 11 24H2) and without a graphics card.
A script sends what an AI app would send. Then it checks the file on the disk, and what the web page has received.

| Program | What has to work |
|---|---|
| The bar | a click on Allow leaves the keyboard with the window in front. Only the field of the bar takes it, and gives it back |
| Notepad | write two lines, save them under a new name in the dialog, open a menu |
| Settings | open it, read it, turn to another page |
| Explorer | open a folder, read it, open the menu of the right mouse button, turn to another tab |
| Paint | draw a house |
| Chrome, Edge and Firefox | hit the lit square for ten seconds without a miss, by its colour and without a model |
| Chrome, Edge and Firefox | fill in a form, with an umlaut and an emoji, correct a word, send it |
| Chrome, Edge and Firefox | find a page in a hidden tab, draw a straight and a round line on it, keep a key down for a second |
| Chrome, Edge and Firefox | roll a ball to its mark with a program like those that an AI writes |
| Chrome, Edge and Firefox | carry a card into a box, and never carry one away by accident while drawing |
| Chrome, Edge and Firefox | go on typing and holding down a key after the person has turned to another window |
| The grid and the pairs | play them with a stand-in for the quick model, which gets nothing of a letter that lies on top |

Since 23 December 2026, a made-up person sits there. They press Allow with the real mouse, because Lightsuit knows no other
way to be allowed anything.

In nine runs on 22 December 2026, each of the three browsers got between 43 and 285 hits in these ten seconds, and not one
was missed. How many there are depends on how busy that machine is, so it only has to be more than a few.
The pictures of what Lightsuit saw are attached to [each run](https://github.com/Pedrowtst/lightsuit/actions).

This machine has already found twenty faults that the first computer did not show, and all of them are repaired:

- Lightsuit could not see dialogs and menus there.
- Clicks in Firefox borrowed the person's mouse.
- An app that was busy for a few seconds was given up.
- The picture of Settings stayed at the one it shows while it starts.
- When Firefox had drawn only one half of a square, Lightsuit took the other half for a new one and clicked twice.
- A Tab could arrive before the end of the word that was typed just before it, when the app was busy.
- Lightsuit could crash at the moment when it turned to another window.
- While a console was in front, a covered window could not come to the front.
- Opening a menu made Lightsuit believe that the person was typing, so for ten seconds it brought no window forward.
- When a window closed, Lightsuit could go on in the wrong one: in the one that Windows had brought forward for it.
- A square that lit up exactly where the start button had just been was not hit.
- A line could begin at the person's own mouse and not where the AI had put its pen.
- After turning to a hidden tab, Lightsuit read the page that had been there before.
- When a line began on something that can be carried, Firefox sometimes picked it up for a moment, and Lightsuit did not notice.
- After "Save as" had closed, the picture came back while Notepad was still saving. It said "Untitled", so an AI could have
  saved a second time.
- A click on Allow took the keyboard from the window in front, and then nobody had it.
- Chrome and Edge drop every key once their window is no longer in front. What the AI typed or held down then got lost.
- 4 of 600 lines began with a jump to where the person's mouse was.
- Another window of the same program that opened above the one the AI works in got into its picture, on Windows 11 24H2.
- A browser tells the names in a page only some time after it was asked for them. While the picture stayed the same, Lightsuit
  never asked again, so an AI could not fill in a form by the names of its fields.

To repeat it, on a computer that nobody is working at: set `CI=1` and start `tests/real_desktop.py`.

## What the automatic tests check

About 660 smaller tests run there as well. They check among other things that no AI can press its own
Allow button, reach a terminal or see another window, that the person's keys and clicks stay theirs, and that
an update leaves the old version alone until the new one works. The small language that AIs write their reflexes in has to
do the same as real Python did in 2,357 programs, and 290 programs that were written to do harm have to end without any.
Before each release, a computer that has never seen Lightsuit installs it, updates to it and removes it again.

They cannot tell whether an app that nobody has tried works. That is
[what is still open](../README.md#a-lot-is-still-to-be-tested).
