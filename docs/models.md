# The best models for LightTravel

LightTravel works with any model that can see pictures. But the choice decides how quick and how clever it is, so we
compared them on 24 December 2026. "Measured" means that we have tried it with LightTravel's own instructions, tools and
pictures. Everything else comes from the makers or from others, and says so.

## In short

| Job | Our pick | Why |
|---|---|---|
| **Think and act** | **Claude Sonnet 5.6** (`claude-sonnet-5-6`, low effort) | Measured: its first step comes after 1.2 seconds, and it does easy and hard things by itself |
| Write down what you say | `gemini-transcribe-live-1` | It hears while you speak. A free key is enough |
| Hear whom you talk to | Claude Haiku 5.5 (`claude-haiku-5-5`) | Measured: it recognises 99 of 100 sentences that are meant for LightTravel, in half a second |
| Reflexes, such as in games | `gemini-decision-2` | Measured: 0.3 to 0.5 seconds for each decision |
| **With ChatGPT** | **GPT-6.1 Terra**, chosen in ChatGPT Work or Codex | OpenAI made it for precise computer use, and it comes with your plan from Plus on |

With a key from Anthropic and one from Google, LightTravel makes these choices by itself.

## Why Sonnet 5.6 thinks for LightTravel

We gave the same requests, instructions, tools and pictures of a screen to each of them.

| | Haiku 5.5 with a slower helper | **Sonnet 5.6 alone** |
|---|---:|---:|
| Easy requests, such as "open Paint": first step after | **1.0 s** | 1.2 s |
| Hard requests, such as "find the cheapest flight to Lisbon": first step after | 4 to 23 s | **2.2 s** |
| Four drawings, judged by another model that did not know who had drawn them | 5.8 of 10 | **7.0 of 10** |
| A whole drawing takes | 30 s | **20 s** |
| A simple request costs about | **0.04 cents** | 0.9 cents |
| A whole drawing costs about | **0.5 cents** | 6 cents |

Then Sonnet got [five jobs that no AI had seen before](tests.md#lighttravels-own-assistant), such as a game with unknown rules or a
hunt through 58 invoices. It reached 42 of 43 goals, for 5 cents each.

The first row is the middle of 23 requests, the second of 25. Haiku's times with a helper are from its real use on one
computer. Haiku stays the choice for whoever wants to pay next to nothing: write `LIGHTTRAVEL_BRAIN_MODEL=claude-haiku-5-5`
into [the settings](../.env.example).

## Is GPT-6.1 Terra better?

Not for LightTravel's own assistant, as far as anybody can tell today.

- **Skill:** in [one table that has both makers](https://www.orcarouter.ai/blog/gpt-6-1-terra-benchmark), Claude Sonnet 5.5
  reaches 80.1 of 100 in OSWorld 2.1, a test with everyday jobs on a computer, and GPT-6.1 Terra 74.2. Sonnet 5.6 came
  later and did better than 5.5 in Anthropic's own test. These are figures of the makers, and nobody independent has
  compared the two side by side yet.
- **Speed:** [Artificial Analysis](https://artificialanalysis.ai/models/comparisons/claude-sonnet-5-6-vs-gpt-6-1-terra)
  measures about 155 tokens a second for Sonnet 5.6 and about 60 for Terra. A token is a short word or a piece of one.
- **Price:** Terra costs half as much, and nothing extra inside ChatGPT.

Skydive is so quick with it because OpenAI [sends it a live video of the screen and your voice as sound](https://openai.com/index/meet-skydive/).
That line is not open to others: [through its API](https://developers.openai.com/api/docs/models/gpt-6.1-terra), Terra takes
text and pictures only.

So choose Terra where you already have it: in ChatGPT. Connect LightTravel there, pick GPT-6.1 Terra, and say *"Work with
me through LightTravel"*. We have not measured that yet. [Tell us how it went](https://github.com/Pedrowtst/LightTravel/issues/new?template=tried-it.yml).

## Can one model do it all?

Nearly. Sonnet 5.6 sees, thinks and acts alone. It cannot hear, so another model writes down what you say. And whether a
sentence was meant for LightTravel at all has to be known at once, so the smallest one decides that at the same moment.
Reflexes are not its job either: it was made to think and to act, and a model that only decides is quicker.

## In your AI app

LightTravel uses the model that you choose there. It decides whether something that nobody has explained to it works out,
so this is the wrong place to save.

| Model | |
|---|---|
| **Claude Opus 5.6** | **Measured.** 432 right and 0 wrong in the matching game, through the same connector that AI apps use |
| **`gemini-4-hydrogen`** | **Measured.** Won a [game with unknown rules](tests.md#goals-that-no-ai-has-seen-before) at the first try, for about 18 cents |
| Claude Sonnet 5.6 | Thinks for LightTravel's own assistant, and reached [42 of 43 goals](tests.md#lighttravels-own-assistant) there. Not tried in an AI app yet, but a good first choice |
| GPT-6.1 Terra | The one to choose in ChatGPT. Not measured yet |
| `gemini-helium` | Looks just as good as hydrogen at the same price, but was only seen in practice so far |
| `gemini-3.5-flash-lite` | Costs 1 or 2 cents a job. Fine for clear ones such as a form or a table, too weak for unknown games |
| `gemini-3.1-flash-lite` | **Measured, and too weak.** It reached none of five goals, but claimed to have reached two of them |
| The other models in ChatGPT, Codex, Cursor, VS Code and Antigravity | Not tried yet. Please tell us |

*Tip:* choose a low thinking effort for simple jobs. Then most of the waiting is gone. Google's free plan allows only
about 20 requests a day for its strong models. That is enough for one or two jobs.

## For reflexes

Here speed decides, and small differences matter. All got the same questions.

| Model | Finds the matching card | Matches a whole board | Finds a square in a picture | Typical answer |
|---|---:|---:|---:|---:|
| **`gemini-decision-2`**, the default | **97 %** | **100 %** | **100 %** | **0.3 to 0.5 s** |
| `gemini-3.1-flash-lite` | 80 % | 100 % | 100 % | 0.5 to 0.7 s |
| `gemini-decision-1` | 77 % | 98 % | 100 % | 0.3 to 0.5 s |
| `gemini-3.5-flash-lite` | no answer in time | no answer in time | 100 % | 3.5 s |

A model on your own computer keeps everything private. Small chat models are not good enough for this: on a laptop
with 6 GB of graphics memory, `qwen3:4b` got 72 % of the words right and `qwen3.5:4b` 12 of 16 squares. But there is a
new kind that only decides and does not write, and LightTravel speaks its language, too.
[d1-2B](https://huggingface.co/LiquidAI/d1-2B-GGUF) is one of them. It found the lit square 20 out of 20 times on
GitHub's machine. That has no graphics card, so each answer took 13 seconds. How fast it is with one has not been
measured with LightTravel yet.

## With only a key from Google

`gemini-3.5-flash-lite` thinks then, and takes its time for what is hard. A free key allows 15 requests a minute, which a
longer talk uses up quickly.

## Measure another one

Get the source and run one of these. The first is for the quick ones, the second for those that plan:

```
cargo run --release -p lighttravel-judge --example models -- model-name@http://127.0.0.1:11434/v1
cargo run --release -p lighttravel-host --example goals -- model-name@http://127.0.0.1:11434/v1
```
