<p align="center">
  <img src="assets/lighttravel.png" width="120" alt="LightTravel's symbol: a drop of blue glass with a ray of light going through it">
</p>
<h1 align="center">LightTravel</h1>
<p align="center">
  <b>Computer use for every AI app.</b><br>
  The AI you already have works on your Windows desktop, while you watch or do something else.<br>
  Developed by <a href="https://github.com/Pedrowtst"><b>Pedro</b></a>
</p>
<p align="center">
  <a href="https://github.com/Pedrowtst/lightsuit/releases/latest/download/LightTravel-Windows.zip"><b>Download for Windows</b></a>
  &nbsp;|&nbsp;
  <a href="https://github.com/Pedrowtst/lightsuit/releases/latest">What is new</a>
  &nbsp;|&nbsp;
  <a href="https://pedrowtst.github.io/lightsuit/grid.html">Play the Skydive test yourself</a>
</p>

![An AI writes and sends a mail in one window while the person goes on writing in another](docs/film.webp)

<sub>Drawn with LightTravel's real interface, because it keeps itself out of screen recordings. The apps
are made up, and it is slowed down so that you can follow. <a href="https://pedrowtst.github.io/lightsuit/">Watch it in full quality</a>.</sub>

> [!IMPORTANT]
> **This is a beta, and a lot is still to be tested.** LightTravel works on the computer it was made on and on
> a test machine at GitHub. Whether it works on yours is something you can help find out:
> [see what is still open](#a-lot-is-still-to-be-tested).

## Get it

1. **[Download LightTravel-Windows.zip](https://github.com/Pedrowtst/lightsuit/releases/latest/download/LightTravel-Windows.zip)**.
   This link always gives you the newest version.
2. Right-click the file, choose **Extract All**, and open **Install LightTravel** in the new folder.
   It gets what it needs by itself, needs no administrator and keeps everything in one folder.
3. LightTravel lists the AI apps it finds on your computer. Press **Connect** beside yours, then close
   that app completely and open it again.
4. Ask your AI: *"Use LightTravel to open Notepad and write a shopping list."* Or say *"Work with me through
   LightTravel"*, and go on in the bar at the top of your screen.

Windows will warn you in step 2, because the download is not signed yet. Choose **Run**, or **More info**
and then **Run anyway**. If Smart App Control is switched on in Windows 11, it will probably refuse.
[How to check that a download really comes from here](SECURITY.md#is-this-download-real)

You need Windows 11, or Windows 10 from May 2020 or later, on a computer with an Intel or AMD processor, and
about 550 MB of space. On GitHub's test machine the installation took half a minute.

**The next version, 0.6, takes 7 MB and is installed in a second.** It is [written anew in Rust](docs/how-it-works.md#why-rust),
and that is the source you find here. It is being tried out.

### Always the newest version

- Once a day, LightTravel looks for a newer version and offers it once. Press **Update** and go on
  working. It gets ready beside the old one and takes over when the AI has a pause. Your settings and
  your connected apps stay.
- You can also right-click its symbol beside the clock and choose **Check for updates**.
- If a new version does not start on your computer, the old one simply stays.

## What it does

<table>
<tr>
<td width="50%"><img src="docs/pictures/permission.webp" alt="A glass card asks: Let Claude use this computer?"><br>
<b>It asks before it starts.</b> Nothing happens until you press Allow, and LightTravel never lets an AI press that button.</td>
<td width="50%"><img src="docs/pictures/plan.webp" alt="A list of steps, some of them done, beside a mail that is being written"><br>
<b>You see every step.</b> The light in the window is the AI's own cursor. Hold Esc and it stops.</td>
</tr>
<tr>
<td><img src="docs/pictures/question.webp" alt="A glass card asks: Click Send?"><br>
<b>It asks before it sends, buys or deletes.</b> The card names the button and the window.</td>
<td><img src="docs/pictures/notes.webp" alt="Two notes point at the subject and the attach button of a mail"><br>
<b>It can show you instead.</b> Ask "where do I…?" and it points things out on your own screen.</td>
</tr>
<tr>
<td><img src="docs/pictures/apps.webp" alt="A list of AI apps with Connect buttons"><br>
<b>It works with the AI apps you have.</b> One click connects them, another one disconnects them.</td>
<td><img src="docs/pictures/update.webp" alt="A glass card says that a new version is out"><br>
<b>It stays up to date.</b> One click, and you can go on working meanwhile.</td>
</tr>
</table>

**Your mouse stays yours.** The AI has its own. It clicks and types straight into its window, even when
your windows cover it, so both of you can work at the same time. A few kinds of programs only take a
real mouse. For those it borrows yours for an instant while you pause, and puts it back.

**You can stay out of the chat.** Say "work with me through LightTravel" once, or choose that from the menu of your AI app.
From then on you write or say what you want in the bar at the top of your screen. The AI of that very session does it, with
the model that you have chosen there, and answers in the bar. That costs nothing besides the plan you have for that app.

**It does not ask the AI after every click.** The AI looks once, sends a plan of many steps, and
LightTravel carries it out. In the tests, a plan of nine steps took 0.3 seconds.

**It has reflexes.** For anything too fast for a big model, the AI states a rule once, such as "the
first line is a question, click the right answer". A small, quick model then applies it to every new screen.
Or the AI writes a small program for it, and LightTravel runs that about a hundred times a second without any model.

**It draws.** In Paint or on a web page, straight and round lines. If the program you ask for is not there, a good
model looks for another way.

### It finds out what nobody has told it

![An AI plays a game that nobody has explained to it: it tries the keys, tests its ideas, writes a program and wins](docs/learn.webp)

<sub>A real run, replayed from its log, in a game that was made for the test. The six minutes in which the AI was thinking are
cut out. <a href="https://pedrowtst.github.io/lightsuit/">Watch it in full quality</a>.</sub>

Say "play my fox game for me and win it", and nothing more. The AI tries the keys, and LightTravel tells it what each
of them has moved. It works out the rules, writes a small program, and LightTravel plays it. In practice runs, other models
also got through a booking full of traps and a list of 58 invoices. How far it goes depends on the model:
[five goals to try, and who has reached them](docs/tests.md#goals-that-no-ai-has-seen-before).

## The test from the Skydive page

OpenAI shows [how fast Skydive is](https://openai.com/index/meet-skydive/) with a simple game. In a grid of
256 squares, one is lit. Hit it, and the light jumps to another one. How many can you hit in a minute?

This is the same test, rebuilt after its rules. LightTravel plays it the way an AI app would use it: a
model looks at a picture for every single square, and LightTravel clicks in a real Chrome window.

<a href="docs/tests.md">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/grid-dark.svg">
  <img src="docs/pictures/grid-light.svg" alt="Squares hit in 60 seconds: Skydive Fastest 322, Skydive Default 210, LightTravel 92, ChatGPT Computer Use 12">
</picture>
</a>

| | Hits in 60 seconds | Average reaction |
|---|---:|---:|
| Skydive, Fastest | 322 | 178 ms |
| Skydive, Default | 210 | 276 ms |
| **LightTravel** with Gemini Decision 2, free plan | **92** | **553 ms** |
| ChatGPT Computer Use, before Skydive | 12 | 4,656 ms |

**Skydive is clearly faster in this test.** LightTravel is more than seven times as fast as the computer use
that ChatGPT had before. What lies behind the numbers:

- LightTravel asks a model over the internet for every square, and the answer takes about half a second.
- Google's free plan allows roughly 90 such looks a minute, so 92 is close to its limit. A paid key
  should be faster. Nobody has measured that yet.
- 92 is the middle one of five runs, from 80 to 104. In all of them, not one click missed.
- OpenAI's numbers are from its own video, on another computer. So take the comparison as a rough one.

Where words are enough and no picture is needed, LightTravel gets further. In a matching game in which every
click needs a thought (which card belongs with *France*?), it found **149** partners a minute one at a
time. Claude, planning whole boards by itself, reached **214** a minute without a mistake.

[All results, and how to repeat them](docs/tests.md). [Play it yourself](https://pedrowtst.github.io/lightsuit/grid.html):
how far do *you* get in a minute?

### Beside Skydive

As of 22 December 2026. What Skydive does is taken from [OpenAI's page](https://openai.com/index/meet-skydive/).

| | Skydive | LightTravel |
|---|---|---|
| Which AI | OpenAI's | the AI app of your choice |
| What it costs | part of ChatGPT Pro and Business Premium, with a number of hours a week | free and open source. You pay for your AI app, and for the quick model if you want more than its free plan |
| The test above | **210, or 322 on the largest plan** | 92 |
| You move your mouse | it gives way to you | **it works on beside you** |
| It draws and explains on your screen | yes | yes |
| It asks before sending or deleting | yes | yes |
| Everyday jobs (OSWorld 2.1) | **about 2 minutes each** | not measured yet |
| Pictures of your screen | OpenAI says that it does not keep them | they go to the maker of your AI app, whose terms count |
| How well it is tested | **by a large company** | by one person, and by a test machine |

## Which models work best

LightTravel works with any model. It can use up to three, each for another job. "Measured" means that
there is a result in [docs/tests.md](docs/tests.md). Everything else is a tip, not a promise.

**1. The one that plans.** This is the model you choose in your AI app. It has to be able to see pictures. It decides
whether something that nobody has explained to it works out, so this is the wrong place to save.

| Model | |
|---|---|
| **Claude Opus 5.6** | **Measured.** 432 right and 0 wrong in the matching game, through the same connector that AI apps use |
| **`gemini-4-hydrogen`** | **Measured.** Won a [game with unknown rules](docs/tests.md#goals-that-no-ai-has-seen-before) at the first try, for about 18 cents |
| `gemini-helium` | Looks just as good at the same price, but was only seen in practice so far |
| `gemini-3.5-flash-lite` | Costs 1 or 2 cents a job. Fine for clear ones such as a form or a table, too weak for unknown games. Only seen in practice so far |
| `gemini-3.1-flash-lite` | **Measured, and too weak.** It reached none of five goals, but claimed to have reached two of them |
| Claude Haiku 5.5 | Thinks for LightTravel's own assistant (see 3), because it is quick and by far the cheapest Claude. For what takes skill, such as a drawing, it thinks for longer. Not tried in an AI app yet |
| Claude Sonnet 5.6 | Not tried yet. A good first choice for every day |
| Claude Fable 5.2 | Not tried yet. For long and difficult jobs |
| The models in ChatGPT, Codex, Cursor, VS Code and Antigravity | Not tried yet. Please tell us |

*Tip:* choose a low thinking effort for simple jobs. Then most of the waiting is gone. Google's free plan allows only
about 20 requests a day for its strong models. That is enough for one or two jobs.

**2. The quick one, for reflexes.** Here speed decides, and small differences matter. All got the same questions.

| Model | Finds the matching card | Matches a whole board | Finds a square in a picture | Typical answer |
|---|---:|---:|---:|---:|
| **`gemini-decision-2`**, the default | **97 %** | **100 %** | **100 %** | **0.3 to 0.5 s** |
| `gemini-3.1-flash-lite` | 80 % | 100 % | 100 % | 0.5 to 0.7 s |
| `gemini-decision-1` | 77 % | 98 % | 100 % | 0.3 to 0.5 s |
| `gemini-3.5-flash-lite` | no answer in time | no answer in time | 100 % | 3.5 s |

*Tip:* start with `gemini-decision-2` and a [key from Google](https://aistudio.google.com/apikey).

A model on your own computer keeps everything private. Small chat models are not good enough for this: on a laptop
with 6 GB of graphics memory, `qwen3:4b` got 72 % of the words right and `qwen3.5:4b` 12 of 16 squares. But there is a
new kind that only decides and does not write, and LightTravel speaks its language, too.
[d1-2B](https://huggingface.co/LiquidAI/d1-2B-GGUF) is one of them. It found the lit square 20 out of 20 times on
GitHub's machine. That has no graphics card, so each answer took 13 seconds. How fast it is with one has not been
measured with LightTravel yet, and it is one of the most interesting open questions.

**3. Its own assistant**, if you want to talk or write to LightTravel yourself, without any AI app. With a key from
[Anthropic](https://platform.claude.com), `claude-haiku-5-5` thinks. Without one, `gemini-3.5-flash-lite` does. What a few
clicks settle is done at once, and for all else it takes its time. A larger model can do that part, such as
`claude-sonnet-5-6`: its drawings are better, for about 3 cents each instead of half a cent
([how to choose it](.env.example)). What you say is written down by `gemini-transcribe-live-1`, and `gemini-live-1` talks with you, but only if you switch that on.

To measure another model, get the source ([see below](#for-developers)) and run one of these. The first is for the quick
ones, the second for those that plan:

```
cargo run --release -p lighttravel-judge --example models -- model-name@http://127.0.0.1:11434/v1
cargo run --release -p lighttravel-host --example goals -- model-name@http://127.0.0.1:11434/v1
```

## A lot is still to be tested

So far, **one person** has used LightTravel, on one computer: Windows 11 in English, one screen at 125 %, Intel
graphics. Besides, every change has to prove itself [on a machine at GitHub](docs/tests.md#on-a-machine-at-github).
There, LightTravel writes and saves a list in Notepad, finds its way through Settings and Explorer, draws a house in
Paint, and fills in forms, plays and finds hidden tabs in three browsers. Every line here is still an open question,
and a few minutes of your time can answer one.

**[Tell us how it went](https://github.com/Pedrowtst/lightsuit/issues/new?template=tried-it.yml)**, also when it
simply worked. Or right-click its symbol beside the clock and choose **Give feedback**: that fills in the
facts about your computer for you, and nothing about you.

**AI apps.** They are connected as their makers describe it, but nobody has yet used LightTravel from the real app:
- [ ] Claude
- [ ] ChatGPT and Codex
- [ ] Cursor
- [ ] VS Code and Copilot
- [ ] Antigravity
- [ ] LM Studio
- [ ] Claude Code

**Computers**
- [ ] Windows 10
- [ ] A screen that is driven by an NVIDIA or AMD graphics card
- [ ] Two or more screens, HDR, other sizes than 125 %
- [ ] Windows in other languages
- [ ] Windows on ARM
- [ ] Smart App Control

**Programs**
- [ ] The new Notepad and Paint, Calculator, Photos and other Windows 11 apps (tried: Settings, and the older Paint)
- [ ] Word, Excel, Outlook, Teams
- [ ] WhatsApp, Discord, Spotify
- [ ] Photoshop and others that draw their own controls
- [ ] Games that are programs of their own, not web pages
- [ ] Opera, Brave, Vivaldi (tried: Chrome, Edge and Firefox)

**Every day**
- [ ] Jobs that take ten minutes and more
- [ ] Working in a window that yours cover, for a long time
- [ ] Films and games in full screen while an AI works
- [ ] Two AI apps at the same time
- [ ] Talking to LightTravel with your voice, since its new look

**Comparisons**
- [ ] OSWorld: how many everyday jobs succeed, and how long do they take?
- [ ] The Skydive test with a paid key, and with other models
- [ ] The Skydive test with a model that only decides, such as d1-2B, on a good graphics card
- [ ] [The goals](docs/tests.md#goals-that-no-ai-has-seen-before) with Claude, the models of ChatGPT and others
- [ ] Skydive and LightTravel side by side on the same computer

## What leaves your computer

LightTravel has no account, no statistics and no server of its own.

| When | What | To whom |
|---|---|---|
| An AI app uses LightTravel | First one picture of the whole screen with the names of your windows, then only the window it works in | The maker of that AI app, like everything else you give it |
| It uses a reflex | The words in the area it watches, or a picture of that area. A program that the AI has written sends nothing, unless it asks the quick model, and then the card says so | The maker of the quick model, which is Google unless you change it |
| You talk or write to LightTravel yourself | Your voice, while the microphone in the bar is on and you speak | Google |
| | What you have said or written, and pictures of your screen while it works on that | The maker of the model that thinks: Anthropic if you have given it a key from there, or else Google |
| LightTravel looks for a newer version | Nothing about you. It gets one small file | GitHub |

> [!WARNING]
> **With a free Google key, Google may use what is sent to improve its products, and people may read it.**
> That is what [its terms](https://ai.google.dev/gemini-api/terms) say. So keep private things away from reflexes
> and the voice, or use a key with billing. Without any key, LightTravel works with your AI apps and sends Google nothing.

On your computer, a small log notes which AI did what kind of step and when. It never holds what was typed.
After an error, it can name the window.

## Safety

An AI at your computer can make mistakes. LightTravel makes them smaller, but it cannot prevent all of them.

- It asks before sending, buying, deleting and the like. It recognises these by the words on the
  button, in English and Portuguese. **It can miss one.** What you have asked for in the bar yourself, such as "send it",
  is your yes, and it does not ask again.
- Terminals and the Run box are closed to every AI. So are scripts and program files, as far as their names tell.
- An AI works in one window at a time and gets pictures only of that one.
- Hold **Esc**, or press **Stop** in the bar, and everything stops at once.
- A website or a mail can contain text that tries to give the AI orders. LightTravel tells it not to follow
  them, but no AI is safe from this. Stay near when it works there, and keep it away from your bank.

Found a hole? [Please report it in private](SECURITY.md).

## For developers

You need [Rust](https://rustup.rs), with the C++ build tools that its installer offers you.

```
git clone https://github.com/Pedrowtst/lightsuit
cd lightsuit
cargo build --release
target\release\lighttravel
```

`target\release\lighttravel connect` shows the AI apps, `target\release\lighttravel pairs` starts the matching game, and
`cargo test --workspace` runs the tests, without a model or a key.

Any other app that speaks [MCP](https://modelcontextprotocol.io) can use LightTravel, too. Give it this program:

```json
{
  "mcpServers": {
    "lighttravel": {
      "command": "C:\\Users\\YOUR NAME\\AppData\\Local\\Programs\\LightTravel\\current\\lighttravel-mcp.exe"
    }
  }
}
```

Google's Gemini app only takes [connections that have a web address](https://support.google.com/gemini/answer/17209137)
and no programs on your computer, so it cannot use LightTravel yet. Antigravity, also from Google, can.

[How it works](docs/how-it-works.md) | [All settings](.env.example) | [How to help](CONTRIBUTING.md) | [What is new](CHANGELOG.md)

## Licence

LightTravel was developed by [Pedro](https://github.com/Pedrowtst). Copyright © 2026.

[Apache 2.0](LICENSE): use it, change it and share it, also in products that you sell. In return, **the credit
to Pedro stays.** It is in the first line of every file and in [NOTICE](NOTICE), and section 4 of the licence says
that both have to stay, also in a changed version. Say which files you have changed, too. A copy that has lost
the credit breaks the licence, and it can neither be built nor started.

The name LightTravel does not come with the licence, so a version of your own needs its own name. What
LightTravel is built on is in [THIRD-PARTY.md](THIRD-PARTY.md).

LightTravel is an independent project. It has nothing to do with OpenAI, Anthropic, Google or Microsoft, and
contains nothing from their programs. Skydive, ChatGPT, Claude, Gemini and Windows are names of their owners.
