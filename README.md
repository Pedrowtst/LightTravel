<p align="center">
  <img src="assets/lighttravel.png" width="120" alt="LightTravel's symbol: a drop of blue glass with a ray of light going through it">
</p>
<h1 align="center">LightTravel</h1>
<p align="center">
  <b>Say it, and watch it happen on your Windows desktop.</b><br>
  LightTravel sees your screen and uses it as you would. Talk to it, or connect the AI app that you already have.<br>
  Developed by <a href="https://github.com/Pedrowtst"><b>Pedro</b></a>
</p>
<p align="center">
  <a href="https://github.com/Pedrowtst/LightTravel/releases/latest"><b>Download for Windows</b></a>
  &nbsp;|&nbsp;
  <a href="CHANGELOG.md">What is new</a>
  &nbsp;|&nbsp;
  <a href="docs/models.md">The best models</a>
  &nbsp;|&nbsp;
  <a href="https://pedrowtst.github.io/LightTravel/grid.html">Play the Skydive test yourself</a>
</p>

![LightTravel hears "Draw a lighthouse at sunset" and draws it in a paint program, line by line, with colours](docs/film.webp)

<sub>"Draw a lighthouse at sunset." Then: "Now add a sailing boat and some gulls." A real run with Claude Sonnet 5.6, its first try,
replayed from its log at double speed. The first line came after 1.1 seconds, the lighthouse took 18 and the boat 8. The bar, the
glass and the light are LightTravel's own. The paint program is made up, because LightTravel keeps itself out of every screen
recording.</sub>

> [!IMPORTANT]
> **This page describes version 0.6, which is being tried out right now.** Its source is on the branch
> [`rust-hear`](https://github.com/Pedrowtst/LightTravel/tree/rust-hear). The download is still 0.5, from when LightTravel was called
> Lightsuit. It looks different, and it does not have the assistant from the film yet.
> **It is a beta:** it works on the computer it was made on and on a test machine at GitHub.
> [You can help find out](#a-lot-is-still-to-be-tested) whether it works on yours.

## What it does

<table>
<tr valign="top">
<td width="50%"><img src="docs/pictures/voice.webp" alt="At the top of the screen, a drop of glass lights up over a small label that says: Listening"><br>
<b>It listens.</b> Say what you want, in your language. It lets you finish, does it, and answers in writing or aloud. "Good night"
gets an answer, and what you say to somebody else does not.</td>
<td width="50%"><img src="docs/pictures/beside.webp" alt="An AI writes a mail in one window while the person goes on writing a letter in another"><br>
<b>Your mouse stays yours.</b> It clicks and types straight into its window, even behind yours, so you both work at the same
time.</td>
</tr>
<tr valign="top">
<td><img src="docs/pictures/plan.webp" alt="A list of steps, some of them done, beside a mail that is being written"><br>
<b>You see every step.</b> The light in the window is its own cursor. Hold Esc and it stops.</td>
<td><img src="docs/pictures/question.webp" alt="A glass card asks: Click Send?"><br>
<b>It asks before it sends, buys or deletes,</b> unless you have asked for just that.</td>
</tr>
<tr valign="top">
<td><img src="docs/pictures/notes.webp" alt="Two notes point at the subject and the attach button of a mail"><br>
<b>It can show you instead.</b> Ask "where do I…?" and it points things out on your own screen.</td>
<td><img src="docs/pictures/apps.webp" alt="A list of AI apps with Connect buttons"><br>
<b>It works with the AI apps you have,</b> such as ChatGPT, Claude and Cursor. One click connects them.</td>
</tr>
</table>

**It draws, too.** Four requests, and each picture is the first try. The pointer drew them stroke by stroke, in 18 to 35 seconds.

![Four drawings: a lighthouse at sunset, a cat on a windowsill in front of the moon, a cow, and a man with glasses and a beard](docs/pictures/drawings.webp)

**It has reflexes.** For anything too fast for a big model, the AI states a rule once, such as "the first line is a question, click the
right answer". A small, quick model then applies it to every new screen. Or the AI writes a small program for it, and
LightTravel runs that about a hundred times a second without any model.

**It finds out what nobody has told it.** Say "play my fox game for me and win it", and nothing more. It tries the keys, sees what
each of them moves, works out the rules, and plays. In ten arrangements that no AI had seen before, it won all ten,
typically in 32 seconds. [All 43 runs with five such jobs, also the one that failed](docs/tests.md#lighttravels-own-assistant).

## Get it

1. Open the [newest release](https://github.com/Pedrowtst/LightTravel/releases/latest) and download the file that ends in
   **-Windows.zip**.
2. Right-click it, choose **Extract All**, and open the file that begins with **Install**. It needs no administrator and keeps
   everything in one folder.
3. Then choose one of these, or both:
   - **Connect your AI app.** Press **Connect** beside it, close that app completely and open it again. Say *"Use LightTravel to
     open Notepad and write a shopping list."* Or say *"Work with me through LightTravel"*, and go on in the bar at the top of
     your screen. That costs nothing besides your plan there.
   - **Talk to LightTravel itself.** For that it needs a key from [Google](https://aistudio.google.com/apikey), which can be free,
     and one from [Anthropic](https://platform.claude.com). A simple request costs about a cent, a drawing about six.

Windows will warn you in step 2, because the download is not signed yet. Choose **Run**, or **More info** and then **Run
anyway**. If Smart App Control is switched on in Windows 11, it will probably refuse.
[How to check that a download really comes from here](SECURITY.md#is-this-download-real)

You need Windows 11, or Windows 10 from May 2020 or later, on a computer with an Intel or AMD processor. Version 0.6 takes 7 MB
and is installed in a second, because it is [written anew in Rust](docs/how-it-works.md#why-rust). Once a day, LightTravel looks for a
newer version and offers it once.

## The best models for it

| Job | Our pick |
|---|---|
| **Think and act** | **Claude Sonnet 5.6.** Its first step comes after 1.2 seconds, and it does easy and hard things by itself |
| Write down what you say | `gemini-transcribe-live-1`, while you speak |
| Hear whom you talk to | Claude Haiku 5.5, in half a second |
| Reflexes, such as in games | `gemini-decision-2`, in 0.3 to 0.5 seconds |
| **With ChatGPT** | **GPT-6.1 Terra**, chosen in ChatGPT Work or Codex. OpenAI made it for precise computer use, and it comes with your plan from Plus on |

With both keys, LightTravel makes these choices by itself. Any other model that can see pictures works as well.
[How we compared them, and why Terra is not our first pick for everything](docs/models.md).

## Beside Skydive

As of 24 December 2026. What Skydive does is taken from [OpenAI's page](https://openai.com/index/meet-skydive/).

| | Skydive | LightTravel |
|---|---|---|
| How it sees and hears | **a live video of the whole desktop, and your voice as sound** | a picture after each act, and your words in writing |
| When it begins | **often while you are still speaking** | about two seconds after your last word |
| Which AI | OpenAI's | the one you choose, or the AI app you have |
| What it costs | part of ChatGPT Pro and Business Premium, with a number of hours a week | free and open source. You pay for the model, or use the plan of your AI app |
| You move your mouse | it gives way to you | **it works on beside you** |
| The test below | **210 hits a minute, or 322 on the largest plan** | 92 |
| Everyday jobs (OSWorld 2.1) | **about 2 minutes each** | not measured yet |
| How well it is tested | **by a large company** | by one person, and by a test machine |

**Skydive is clearly faster.** OpenAI's live line to the model is not open to others, so LightTravel makes up for it with plans of many
steps at once: nine steps take 0.3 seconds.

<a href="docs/tests.md">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/grid-dark.svg">
  <img src="docs/pictures/grid-light.svg" alt="Squares hit in 60 seconds: Skydive Fastest 322, Skydive Default 210, LightTravel 92, ChatGPT Computer Use 12">
</picture>
</a>

<sub>OpenAI's own test, rebuilt after its rules: in a grid of 256 squares one is lit, and a click on it lights another one.
LightTravel played it with Gemini Decision 2 on Google's free plan, in a real Chrome window, and missed no click. OpenAI's numbers
are from its own video, on another computer. [All results, and how to repeat them](docs/tests.md).
[How far do you get?](https://pedrowtst.github.io/LightTravel/grid.html)</sub>

## A lot is still to be tested

So far, **one person** has used LightTravel, on one computer: Windows 11 in English, one screen at 125 %, Intel graphics. Besides,
every change has to prove itself [on a machine at GitHub](docs/tests.md#on-a-machine-at-github), in Notepad, Paint, Settings, Explorer and
three browsers. These are the open questions that matter most:

- [ ] ChatGPT, Codex, Claude, Cursor, VS Code, Antigravity and LM Studio, from the real app
- [ ] Windows 10, Windows in other languages, two or more screens, NVIDIA and AMD graphics
- [ ] Word, Excel, Outlook, Teams, WhatsApp, Spotify and Photoshop
- [ ] Jobs that take ten minutes and more

**[Tell us how it went](https://github.com/Pedrowtst/LightTravel/issues/new?template=tried-it.yml)**, also when it simply worked. Or
right-click its symbol beside the clock and choose **Give feedback**: that fills in the facts about your computer for you, and
nothing about you. [The whole list](docs/tests.md#what-nobody-has-tried-yet)

## What leaves your computer

LightTravel has no account, no statistics and no server of its own.

| When | What | To whom |
|---|---|---|
| You talk or write to LightTravel | Your voice, while the microphone in the bar is on and you speak | Google |
| | What you have said or written, and pictures of your screen while it works on that | The maker of the model that thinks: Anthropic if you have given it a key from there, or else Google |
| An AI app uses LightTravel | First one picture of the whole screen with the names of your windows, then only the window it works in | The maker of that AI app, like everything else you give it |
| It uses a reflex | The words in the area it watches, or a picture of that area | The maker of the quick model, which is Google unless you change it |
| LightTravel looks for a newer version | Nothing about you. It gets one small file | GitHub |

> [!WARNING]
> **With a free Google key, Google may use what is sent to improve its products, and people may read it.** That is what
> [its terms](https://ai.google.dev/gemini-api/terms) say. So keep private things away from the voice and from reflexes, or use a
> key with billing.

On your computer, a small log notes which AI did what kind of step and when. It never holds what was said or typed.

## Safety

An AI at your computer can make mistakes. LightTravel makes them smaller, but it cannot prevent all of them.

- It asks before sending, buying, deleting and the like. It recognises these by the words on the button, in English and
  Portuguese. **It can miss one.** What you have asked for yourself, such as "send it", is your yes.
- Terminals and the Run box are closed to every AI. So are scripts and program files, as far as their names tell.
- An AI app works in one window at a time and gets pictures only of that one.
- Hold **Esc**, or press **Stop** in the bar, and everything stops at once.
- A website or a mail can contain text that tries to give the AI orders. LightTravel tells it not to follow them, but no AI is safe
  from this. Stay near when it works there, and keep it away from your bank.

Found a hole? [Please report it in private](SECURITY.md).

## For developers

You need [Rust](https://rustup.rs), with the C++ build tools that its installer offers you. The program is in `target\release` then.

```
git clone https://github.com/Pedrowtst/LightTravel
cd LightTravel
cargo build --release
cargo test --workspace
```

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

[How it works](docs/how-it-works.md) | [All settings](.env.example) | [How to help](CONTRIBUTING.md) | [What is new](CHANGELOG.md)

## Licence

LightTravel was developed by [Pedro](https://github.com/Pedrowtst). Copyright © 2026.

[Apache 2.0](LICENSE): use it, change it and share it, also in products that you sell. In return, **the credit to Pedro stays.** It is in
the first line of every file and in [NOTICE](NOTICE), and section 4 of the licence says that both have to stay, also in a changed
version. Say which files you have changed, too. A copy that has lost the credit breaks the licence, and it can neither be built nor
started.

The name LightTravel does not come with the licence, so a version of your own needs its own name. What LightTravel is built on is in
[THIRD-PARTY.md](THIRD-PARTY.md).

LightTravel is an independent project. It has nothing to do with OpenAI, Anthropic, Google or Microsoft, and contains nothing from
their programs. Skydive, ChatGPT, Claude, Gemini and Windows are names of their owners.
