# How Lightsuit was tested

Every number that Lightsuit's pages mention is here, with the way to get it again. If you measure
something else on your computer, [please share it](https://github.com/Pedrowtst/lightsuit/issues/new?template=tried-it.yml).

**The computer:** a laptop with an Intel i7-11800H, 16 GB of memory, and a screen of 1920 × 1080 at 144 Hz
and 125 %, driven by Intel UHD Graphics. Windows 11, build 26300. A home internet connection.
Measured on 21 and 22 December 2026 with version 0.4.0.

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
uv run python tests/bench_clicks.py look:60
```

Lightsuit asks you once. Then you can go on working meanwhile. With `--unseen`, nothing shows on the screen.

### Without a model

The AI can also name a colour once. Then Lightsuit clicks wherever that colour appears, and no model
looks again. That reaches **2,125 hits in 60 seconds** without a miss, 28 ms each.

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

To repeat it: `tests/bench_clicks.py one:30 board:11`. To play yourself: `uv run lightsuit pairs`.

## Quick models

Every model got the same questions, 60 single cards, 5 whole tables and 30 pictures of the grid. The
ones marked with a star got 10, 1 and 5.

| Model | Single cards | Whole tables | Squares |
|---|---|---|---|
| `gemini-decision-2` | 97 %, 311 ms | 100 %, 472 ms | 100 %, 536 ms |
| `gemini-decision-1` | 77 %, 308 ms | 98 %, 449 ms | 100 %, 479 ms |
| `gemini-3.1-flash-lite` * | 80 %, 494 ms | 100 %, 587 ms | 100 %, 689 ms |
| `gemini-3.5-flash-lite` * | no answer within 8 s | no answer within 8 s | 100 %, 3,517 ms |

The times are the middle ones. `gemini-3.8-flash`, `gemini-4-helium`, `gemini-4-hydrogen` and `gemini-4-neon`
were too busy to answer on the free plan that evening.

In earlier, smaller tests on an RTX 3060 with 6 GB, `qwen3:4b` got at best 72 % of the cards right. `qwen3.5:4b`
found 12 of 16 squares, in 0.7 s each. Neither is good enough for this job.

To repeat it, or to measure another model:

```
uv run python tests/bench_models.py --seed 22 gemini-decision-2
uv run python tests/bench_models.py model-name@http://127.0.0.1:11434/v1
```

## Lightsuit itself

What it needs on top of the model, measured with test windows on the computer above:

| | |
|---|---:|
| An app starts the connector | 471 ms |
| The AI's first look at a window: a picture, and the names of everything in it | 62 to 272 ms |
| The next look at the same window | 3 to 8 ms |
| From a change on the screen to Lightsuit having the new picture | 2.6 ms |
| A plan with nine steps in a classic window | 0.29 s |
| A plan with three steps in a WPF window | 0.28 s |
| Each of twelve clicks by name, with a check after each one | 32 to 35 ms |
| A click in a browser window that other windows cover | 6 to 9 ms |
| A new picture of the glass (the screen shows one every 6.94 ms) | 6.95 ms, 95 % within 7.40 ms |

## What the automatic tests check

More than 200 tests run [on GitHub](https://github.com/Pedrowtst/lightsuit/actions) with every change. They
check among other things that no AI can press its own Allow button, reach a terminal or see another window,
that the person's keys and clicks stay theirs, and that an update leaves the old version alone until the new
one works. Before each release, a computer that has never seen Lightsuit installs it, updates to it and
removes it again.

They cannot tell whether an app that nobody has tried works. That is
[what is still open](../README.md#a-lot-is-still-to-be-tested).
