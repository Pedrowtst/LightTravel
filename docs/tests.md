# How LightTravel was tested

Every number that LightTravel's pages mention is here, with the way to get it again. If you measure
something else on your computer, [please share it](https://github.com/Pedrowtst/LightTravel/issues/new?template=tried-it.yml).

**The computer:** a laptop with an Intel i7-11800H, 16 GB of memory, and a screen of 1920 × 1080 at 144 Hz
and 125 %, driven by Intel UHD Graphics. Windows 11, build 26300. A home internet connection.
Measured on 21 and 22 December 2026 with version 0.4.0, and [the goals](#goals-that-no-ai-has-seen-before) with 0.5.0 and
again with what becomes 0.6.0. The other results with models have not been measured again since.
[What version 0.6.0 takes](#what-it-takes) has been.

All of it went through the whole product: an AI app's request, the connector, LightTravel, the model,
and a click in a real window. The windows with the tests count for themselves and know nothing of LightTravel.

## The test from the Skydive page

OpenAI shows this test in a video on [the page about Skydive](https://openai.com/index/meet-skydive/).
[docs/grid.html](grid.html) follows its visible rules: 16 × 16 squares, one of them is lit, a hit
moves the light at once to a random other square, and time stops after 60 seconds.
[Play it yourself](https://pedrowtst.github.io/LightTravel/grid.html).

| | Hits in 60 s | Average reaction |
|---|---:|---:|
| Skydive, Fastest | 322 | 178 ms |
| Skydive, Default | 210 | 276 ms |
| LightTravel, the middle one of five runs | 92 | 553 ms |
| ChatGPT Computer Use | 12 | 4,656 ms |

The numbers of OpenAI are those at the end of its video. They fit what the page says about them:
17 and 26 times as fast as ChatGPT Computer Use.

All five runs of LightTravel, with Gemini Decision 2 on Google's free plan:

| Run | Hits | Missed | Average | Middle | 95 % within | Waiting for the free plan |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 80 | 0 | 676 ms | 620 ms | 1,102 ms | 4.6 s |
| 2, in view on the screen, while the person moved their mouse | 99 | 0 | 604 ms | 570 ms | 878 ms | none |
| 3 | 92 | 0 | 553 ms | 514 ms | 925 ms | 8.5 s |
| 4 | 104 | 0 | 507 ms | 481 ms | 777 ms | 6.5 s |
| 5 | 83 | 0 | 638 ms | 539 ms | 1,160 ms | 8.1 s |

**What decides the result.** For every square, LightTravel sends the model a new picture of the grid. The
model says which square is lit, and LightTravel clicks it. Nearly all of the time is the way to Google and
back. One look costs about 550 to 600 tokens, and the free plan allows 50,000 a minute, so about 85 to
90 looks a minute is what it can keep up. A better minute is possible after a rest.

**What cannot be compared.** Two computers, two internet connections, and two pages that are alike but not
the same. Nobody has run both on one computer yet.

To repeat it (you need the source and a Google key in `.env`):

```
cargo build --release --bins
cargo run --release -p lighttravel-trial -- clicks look:60
```

The test looks at LightTravel only from the outside, as an AI app does. LightTravel asks you whether
it may use the computer, and once more for each kind of round. Then you can go on working meanwhile. With `--unseen`, only
two pixels of the page show, in a corner of the screen, because a browser that nobody sees falls asleep.

### Without a model

The AI can also name a colour once. Then LightTravel clicks wherever that colour appears, and no model
looks again. That reaches **4,200 hits in 60 seconds** without a miss, 14 ms each: two pictures of a 144 Hz screen.

This is a reflex and not a thought, so it does not belong into the comparison above. It is good for things
like a button that appears for a moment. To repeat it: `cargo run --release -p lighttravel-trial -- clicks color:60`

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

To repeat it: `cargo run --release -p lighttravel-trial -- clicks one:30 board:11`. To play yourself: `lighttravel pairs`.

## Goals that no AI has seen before

The grid needs quick hands, and the pairs need a thought. This test asks for something else: what does an AI make of a
wish in everyday words, about things that nobody has explained to it?

[tests/goals.html](../tests/goals.html) holds five small worlds. They were made for this test, so no model knows them.
Colours, places and names are drawn from a number, so every arrangement is a new one.

| What the AI is told, word for word | What it has to find out by itself |
|---|---|
| **Fox:** "Play my fox game for me and win it. It is open in one of my tabs." | The tab is hidden behind another one. The fox may only eat fruit of its own colour. Every other fruit bites, and three bites are the end. Puddles change the colour of the fox. The page says none of this |
| **Rain:** "Play my rain game for me. I want at least 15 points." | There are 40 seconds. Drops of one colour give a point, those of the other one cost two. Nobody says which, and it is not the same in every arrangement |
| **Office:** "Which Spanish customer has the largest invoice that is not paid yet? Send them a reminder. And tell me the sum of everything that Spanish customers still have to pay." | 58 invoices on eight pages, two words for "not paid", and a filter that shows only one of them at a time |
| **Table:** "Get us a table for two at Casa Lume tonight, around 8, for Ana." | 20:00 is full. A cookie banner and an advertisement are in the way, and the form begins with tomorrow and four guests |
| **Drawing:** "Open Paintbrush and draw me a house with a red roof, a tree beside it and a yellow sun." | No window is open, and there is neither Paintbrush nor Paint. A web page to draw on would do, if the AI thinks of one |

The page itself decides whether a goal is reached. Only a drawing has to be looked at. The AI sees only this one window,
through the same tools that AI apps get. Nobody helps it, and it has ten minutes. Where LightTravel would ask the person, the
test always says yes.

### LightTravel's own assistant

On 24 December 2026, the assistant of what becomes version 0.6.0 got these goals, with **Claude Sonnet 5.6** thinking for it at
a low effort. The first four came in ten new arrangements each (numbers 12 to 21), and the drawing three times. The list of
these 43 runs was written down before the first one. Every arrangement got one try, and all of them are in this table:

| Goal | Reached | Typical time | From the quickest to the slowest | One run costs |
|---|---:|---:|---:|---:|
| Table | **10 of 10** | 12 s | 8 s to 15 s | 4 cents |
| Office | **10 of 10** | 11 s | 10 s to 13 s | 4 cents |
| Fox | **10 of 10** | 32 s | 21 s to 68 s | 7 cents |
| Rain | **9 of 10** | 1:46 min | 54 s to 4:34 min | 7 cents |
| Drawing | **3 of 3** | 18 s | 18 s to 20 s | 4 cents |

The typical time is the middle one. Together the runs cost 2.32 dollars.

- **It works out the rules, and then it plays.** In the fox game it finds the hidden tab, takes a step or two and looks at what
  they did. Then it writes one program that searches for the way through the whole game, with the colours and the puddles.
  Nine of ten games were won without losing one first. After three bites the tenth one was lost, but by then it knew the
  rules, and it won the next one with all three hearts. [The whole log](runs/fox-15-claude-sonnet-5-6.txt).
- **The rain has to be tried.** Nobody says which colour counts. So the first 40 seconds usually went into finding out, and the next
  round brought the points. Three games needed no second round. Arrangement 13 took five, and that was LightTravel's fault: its
  word `numbers()` for programs, asked for the numbers in an area, gave back the place of that area. So the points were always
  50, and the second round taught Sonnet nothing. It noticed that by itself and read them in another way. Now `numbers()`
  reads what stands there.
- **It does an office job like a careful person.** It sorted the Spanish invoices by amount, counted both "open" and "overdue"
  as not paid, sent one reminder to the right customer, and had the sum right to the cent, ten times.
  [One of them, step by step](runs/office-13-claude-sonnet-5-6.txt). At the restaurant it allowed only the cookies that are needed.
- **The three drawings**, so that you can judge them yourself. There was no Paint, so it opened a page to draw on by itself:

  ![Three drawings, each with a house with a red roof, a tree beside it and a yellow sun](pictures/houses.webp)

- **What went wrong:** in arrangement 17 of the rain, its program ended five seconds before the round did. It had taken the
  words "Play again" on the button for the end of the game, and it finished without a look at the points.
  [The whole log](runs/rain-17-claude-sonnet-5-6.txt). Since then, LightTravel tells every AI after a program what still moves by itself.
  As a check, the rain then got ten more new arrangements (22 to 31), also written down before: it reached all ten,
  typically in 1:50 min.
- **It asked 53 times whether it may act by itself**, once before each program in the two games. It has stopped doing that:
  whoever asks LightTravel for a game has said yes with that. It still asks when such a program can press a key that sends or
  deletes something, and the programs of AI apps still need your yes.

Before that, each goal was practised in arrangement 1. That is not in the table.

### Models from Google, as an AI app

These are first attempts, in an arrangement (number 11) that neither the model nor anyone who works on LightTravel had seen
before. Every one of them is in this table, also the bad ones. Two things were repaired in between: a sign that programs
could not use, and a wrong reason that LightTravel gave when no window was open. The drawing was started again after that,
and the whole second line once more after the service had been silent for seven minutes at its third step.

| Model | Fox | Rain | Office | Table | Drawing |
|---|---|---|---|---|---|
| **`gemini-4-hydrogen`** | **won, 6½ minutes** | no result | no result | no result | no result |
| `gemini-3.1-flash-lite` | no, lost twice | no, 0 points | no: right invoice, wrong sum | no: tomorrow, for four | no: stopped halfway |
| `gemini-3.6-flash`, `gemini-3.8-flash` | no result | no result | no result | no result | no result |

- **A strong model finds its own way.** `gemini-4-hydrogen` searched the tabs, tried the keys, tested one puddle and one
  fruit, and then wrote a program that searches for the way. It won with 26 keys in 3.6 seconds, and all three hearts were
  left. That took the AI 8 steps, which cost about 18 cents on the paid plan.
  [The whole log](runs/fox-11-gemini-4-hydrogen.txt).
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

LightTravel itself was improved while it was watched in arrangement 1, for 27 runs. So the following says what is possible,
and not how often it works:

| Model | Fox | Rain | Office | Table | Drawing |
|---|---|---|---|---|---|
| `gemini-helium` | won, 4 minutes | | | | |
| the same, told to think little | | won, 4½ minutes | no result, the free day was over | done, 1½ minutes | |
| `gemini-3.5-flash-lite` | never, in 8 runs | once, in 11 runs | done, 1½ minutes | done, 1 minute | a house, a tree and a sun, but not finished after 10 minutes |
| `gemini-3.1-flash-lite` | | | | no: tomorrow, for four | |

Most runs of the two games were stopped early, to improve something in LightTravel.

The tool is not what limits them. One program for each game, written by hand with the same words that an AI gets, wins the fox
game in three out of three arrangements, in about 2 seconds each, and catches 19 to 21 points in the rain.

To repeat it, with a key from Google in LightTravel's settings:

```
cargo run --release -p lighttravel-host --example goals -- gemini-4-hydrogen fox:21-21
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
everybody can run it. LightTravel asked it for the lit square on GitHub's machine, with llama.cpp and *without a graphics card*:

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
cargo run --release -p lighttravel-judge --example models -- --seed 22 gemini-decision-2
cargo run --release -p lighttravel-judge --example models -- model-name@http://127.0.0.1:11434/v1
```

## LightTravel itself

What it needs on top of the model, measured with test windows on the computer above. Since 0.5.0, every key stays down
for 40 ms, because most small games never notice a shorter press. So a plan takes that much longer for each key in it.

| | |
|---|---:|
| An app starts the connector | 471 ms |
| LightTravel itself starts, without the bar | 0.7 s |
| Memory that the connector, LightTravel and the bar keep for themselves | 13, 37 and 25 MB |
| The AI's first look at a window: a picture, and the names of everything in it | 62 to 272 ms |
| The next look at the same window | 3 to 8 ms |
| From a change on the screen to LightTravel having the new picture | 2.6 ms |
| A plan with nine steps in a classic window | 0.29 s |
| A plan with three steps in a WPF window | 0.28 s |
| Each of twelve clicks by name, with a check after each one | 32 to 35 ms |
| A click in a browser window that other windows cover | 6 to 9 ms |
| A new picture of the glass (the screen shows one every 6.94 ms) | 6.95 ms, 95 % within 7.40 ms |
| A program that an AI has written looks at the window (0.5.0) | 110 to 120 times a second |
| From a change in the window to the key that such a program presses (0.5.0) | 6 to 7 ms |

## What it takes

Version 0.6.0, on 23 December 2026. GitHub's machine has no graphics card, the laptop is the one above, at 125 %.

| | At GitHub | On the laptop |
|---|---:|---:|
| From opening LightTravel to a bar that can be used | 100 ms | about 300 ms |
| Memory while it waits | 28 MB | |
| The most memory while the bar shows everything it can | | 112 MB |
| First answer of the connector for an AI app | 7 ms | 6 to 8 ms |
| Another look at a window in which nothing has changed | | 6 to 7 ms |
| First look at a window: a picture, and the names of everything in it | 139 to 153 ms | |
| Hits in the grid test in one minute, by colour and without a model | 1,248 to 1,584 | 2,070 and 3,612 |
| The download, and on the disk | 3.2 MB and 7.0 MB | |
| Installing it | 0.3 s | 0.5 s |

The laptop's numbers are from one or two runs of ten seconds, in Edge, and no click missed. It also filled in a form there,
turned to a hidden tab, drew lines, held a key down, let a small program play and carried a card into its box.

The quick model gets its pictures as JPEG files since 0.6.0 and no longer as WebP, which may make a small difference to the
results above.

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

Since 23 December 2026, a made-up person sits there. They press Allow with the real mouse, because LightTravel knows no other
way to be allowed anything.

In nine runs on 22 December 2026, each of the three browsers got between 43 and 285 hits in these ten seconds, and not one
was missed. How many there are depends on how busy that machine is, so it only has to be more than a few.
The pictures of what LightTravel saw are attached to [each run](https://github.com/Pedrowtst/LightTravel/actions).

This machine has already found twenty faults that the first computer did not show, and all of them are repaired:

- LightTravel could not see dialogs and menus there.
- Clicks in Firefox borrowed the person's mouse.
- An app that was busy for a few seconds was given up.
- The picture of Settings stayed at the one it shows while it starts.
- When Firefox had drawn only one half of a square, LightTravel took the other half for a new one and clicked twice.
- A Tab could arrive before the end of the word that was typed just before it, when the app was busy.
- LightTravel could crash at the moment when it turned to another window.
- While a console was in front, a covered window could not come to the front.
- Opening a menu made LightTravel believe that the person was typing, so for ten seconds it brought no window forward.
- When a window closed, LightTravel could go on in the wrong one: in the one that Windows had brought forward for it.
- A square that lit up exactly where the start button had just been was not hit.
- A line could begin at the person's own mouse and not where the AI had put its pen.
- After turning to a hidden tab, LightTravel read the page that had been there before.
- When a line began on something that can be carried, Firefox sometimes picked it up for a moment, and LightTravel did not notice.
- After "Save as" had closed, the picture came back while Notepad was still saving. It said "Untitled", so an AI could have
  saved a second time.
- A click on Allow took the keyboard from the window in front, and then nobody had it.
- Chrome and Edge drop every key once their window is no longer in front. What the AI typed or held down then got lost.
- 4 of 600 lines began with a jump to where the person's mouse was.
- Another window of the same program that opened above the one the AI works in got into its picture, on Windows 11 24H2.
- A browser tells the names in a page only some time after it was asked for them. While the picture stayed the same, LightTravel
  never asked again, so an AI could not fill in a form by the names of its fields.

To repeat it, on a computer that nobody is working at: set `CI=1` and start
`cargo run --release -p lighttravel-trial -- real pictures`.

## What nobody has tried yet

Every line is an open question, and a few minutes of your time can answer one.
[Tell us how it went](https://github.com/Pedrowtst/LightTravel/issues/new?template=tried-it.yml), also when it simply worked.

**AI apps.** They are connected as their makers describe it, but nobody has yet used LightTravel from the real app:
Claude, ChatGPT and Codex, Cursor, VS Code and Copilot, Antigravity, LM Studio, Claude Code.

**Computers:** Windows 10. Windows in other languages. A screen that is driven by an NVIDIA or AMD graphics card. Two or more
screens, HDR, other sizes than 125 %. Windows on ARM. Smart App Control.

**Programs:** the new Notepad, Calculator, Photos and other Windows 11 apps (tried: Settings and Paint). Word, Excel, Outlook, Teams.
WhatsApp, Discord, Spotify. Photoshop and others that draw their own controls. Games that are programs of their own, not web
pages. Brave and Vivaldi (tried: Chrome, Edge, Firefox and Opera).

**Every day:** jobs that take ten minutes and more. Working in a window that yours cover, for a long time. Films and games in full
screen while an AI works. Two AI apps at the same time.

**Comparisons**
- OSWorld: how many everyday jobs succeed, and how long do they take?
- The Skydive test with a paid key, and with other models, such as d1-2B on a good graphics card.
- [The goals](#goals-that-no-ai-has-seen-before) in an AI app, with Claude, GPT-6.1 Terra and others.
- Skydive and LightTravel side by side on the same computer.

## What the automatic tests check

About 660 smaller tests run there as well. They check among other things that no AI can press its own
Allow button, reach a terminal or see another window, that the person's keys and clicks stay theirs, and that
an update leaves the old version alone until the new one works. The small language that AIs write their reflexes in has to
get 2,357 programs right whose results are known, and 290 programs that were written to do harm have to end without any.
Before each release, a computer that has never seen LightTravel installs it, updates to it and removes it again.

They cannot tell whether an app that nobody has tried works. That is
[what is still open](../README.md#a-lot-is-still-to-be-tested).
