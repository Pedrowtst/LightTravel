# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Which quick model decides best, and how soon? Every model gets the same questions.

    python tests/bench_models.py                                  the model from your settings
    python tests/bench_models.py gemini-decision-2 gemini-decision-1
    python tests/bench_models.py qwen3.5:4b@http://127.0.0.1:11434/v1

cards    find the one card out of 24 that belongs with another one, such as France and Paris
boards   match 24 cards at once
squares  look at a picture and say which of 256 squares is lit

The questions are drawn here, so nothing of your screen is sent. Behind an address other than
Google's, the key is LIGHTSUIT_QUICK_KEY. A model that asks for a pause gets it, and the pause
does not count. Please share what you measure: https://github.com/Pedrowtst/lightsuit/issues
"""

import argparse
import math
import random
import statistics
import sys
import time

import httpx
import numpy as np

from lightsuit.config import Settings
from lightsuit.judge import Busy, ChatJudge, GeminiJudge, LocalJudge, Map
from lightsuit.pairs import COLUMNS, deal_board, deal_one

ONE = "The first line is a card. Click the other card that belongs with it."
BOARD = "Every card belongs with exactly one other card. Click the two that belong together."
SQUARE = "Click the lit square."


def table(cards: list[str]) -> str:
    rows = [cards[i : i + COLUMNS] for i in range(0, len(cards), COLUMNS)]
    return "\n".join(" | ".join(row) for row in rows)


def lit_square(rng: random.Random, side: int = 640) -> tuple[Map, str]:
    column, row, field = rng.randrange(16), rng.randrange(16), side // 16
    pixels = np.empty((side, side, 4), np.uint8)
    pixels[:] = 0x5E, 0x3D, 0x2C, 255
    for x in range(16):
        for y in range(16):
            color = (0xF5, 0xD5, 0x00) if (x, y) == (column, row) else (0x33, 0x1C, 0x12)
            pixels[y * field + 1 : (y + 1) * field, x * field + 1 : (x + 1) * field, :3] = color
    return Map(pixels), f"{chr(ord('A') + column)}{row + 1}"


def cards(judge, rng) -> float:
    question, answer, dealt = deal_one(rng)
    choice = judge.pick(ONE, f"{question}\n{table(dealt)}", dealt + [question])
    return float(choice.clicks == [(answer,)])


def boards(judge, rng) -> float:
    partner, dealt = deal_board(rng)
    choice = judge.match(BOARD, table(dealt), dealt, frozenset())
    return sum(partner[a] == b for a, b in choice.clicks) / (len(dealt) / 2)


def squares(judge, rng) -> float:
    view, field = lit_square(rng)
    if not (choice := judge.find(SQUARE, view)).clicks:
        return 0.0
    left, top, width, height = choice.box or view.box(choice.clicks[0][0])
    x, y, w, h = view.box(field)
    return float(x < left + width / 2 < x + w and y < top + height / 2 < y + h)


def ready(judge) -> str:
    """Why the model cannot be used, if it cannot. A pause it asks for is granted twice."""
    for _ in range(3):
        try:
            judge.warm()
            return ""
        except Busy as pause:
            time.sleep(pause.seconds + 0.5)
        except (httpx.HTTPError, KeyError, ValueError) as exc:
            reply = getattr(exc, "response", None)
            return f"cannot be reached ({type(exc).__name__ if reply is None else reply.status_code})"
    return "is busy"


def measure(judge, test, count: int, seed: int) -> str:
    rng, right, spent, pauses = random.Random(seed), [], [], 0
    for _ in range(count):
        state = rng.getstate()
        while True:
            began = time.perf_counter()
            try:
                right.append(test(judge, rng))
            except Busy as pause:
                if (pauses := pauses + 1) > 12:
                    return f"asks for too many pauses, after {len(right)} answers"
                time.sleep(pause.seconds + 0.5)
                rng.setstate(state)  # the same question again
                continue
            except (httpx.HTTPError, KeyError, ValueError) as exc:
                reply = getattr(exc, "response", None)
                return f"does not work ({type(exc).__name__ if reply is None else reply.status_code})"
            spent.append((time.perf_counter() - began) * 1000)
            break
    middle = statistics.median(spent)
    late = sorted(spent)[math.ceil(0.95 * len(spent)) - 1]
    return f"{100 * statistics.mean(right):.1f} % right, {middle:.0f} ms, p95 {late:.0f} ms"


def judge_for(name: str, settings: Settings):
    model, _, url = name.partition("@")
    if not url and settings.quick_url and name == settings.quick_model:
        url = settings.quick_url
    if not url:
        return GeminiJudge(settings.gemini_api_key, model)
    if url.endswith("/systemone"):
        return LocalJudge(url, model, settings.quick_key)
    google = "googleapis.com" in url
    return ChatJudge(url, model, settings.gemini_api_key if google else settings.quick_key)


def main() -> None:
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("models", nargs="*", help="a name, or name@address")
    ask.add_argument("--cards", type=int, default=40)
    ask.add_argument("--boards", type=int, default=5)
    ask.add_argument("--squares", type=int, default=20)
    ask.add_argument("--seed", type=int, default=random.SystemRandom().randrange(10**6))
    args = ask.parse_args()
    settings = Settings.load()
    print(f"Questions number {args.seed}. Use --seed {args.seed} to ask the same ones again.")
    for name in args.models or [settings.quick_model]:
        judge = judge_for(name, settings)
        print(f"\n{name}")
        if why := ready(judge):
            print(f"  {why}")
            continue
        for test in (cards, boards, squares):
            if count := getattr(args, test.__name__):
                print(f"  {test.__name__:<8} {measure(judge, test, count, args.seed)}", flush=True)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
