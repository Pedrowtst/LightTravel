# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the judges of the Python version send, and what they make of the replies.

    uv run python crates/judge/tests/expected/make.py        on any system, with "src" on PYTHONPATH

No service is asked. The replies are made up here, and src/tests.rs gives the same ones to the judges in Rust.
"""

import ctypes
import json
import random
import re
import sys
from pathlib import Path
from unittest.mock import MagicMock

import httpx
import numpy as np

if sys.platform != "win32":  # nothing in here asks Windows, but the files want to find it
    for name in ("WinDLL", "OleDLL", "WINFUNCTYPE", "windll"):
        setattr(ctypes, name, MagicMock())
    ctypes.HRESULT, sys.modules["winreg"] = ctypes.c_long, MagicMock()

from lightsuit.judge import Busy, ChatJudge, GeminiJudge, LocalJudge, Map, Photo  # noqa: E402

HERE = Path(__file__).parent
KINDS = {
    "gemini": lambda who: GeminiJudge(who["key"], who["model"]),
    "local": lambda who: LocalJudge(who["url"], who["model"], who["key"]),
    "chat": lambda who: ChatJudge(who["url"], who["model"], who["key"]),
}
WORDS = ["hot", "Cold", "France", "Paris", "12 times 7", "84", 'the "big" one', "Straße", "Ação\\n", "a\tb", "🦊 fox", "€ 5,00", "None", "---", "\x01"]


def picture(wide: int, high: int) -> np.ndarray:
    return np.zeros((high, wide, 4), np.uint8)


def said(choice) -> dict:
    return dict(clicks=choice.clicks, sure=choice.sure, rival=choice.rival, area=choice.box)


def play(who: dict, calls: list[dict]) -> dict:
    """Asks one judge several things in a row. Each call says which replies it gets."""
    judge, sent, replies = KINDS[who["kind"]](who), [], []

    def answer(request: httpx.Request) -> httpx.Response:
        body = re.sub(r'(?<="data":")[\w+/=]+|(?<=;base64,)[\w+/=]+', "", request.content.decode())
        known = {name: request.headers[name] for name in ("x-goog-api-key", "authorization", "content-type") if name in request.headers}
        sent.append(dict(method=request.method, path=request.url.raw_path.decode(), headers=known, body=body))
        status, text = replies.pop(0)
        return httpx.Response(status, content=text.encode())

    judge._web = httpx.Client(base_url=judge._web.base_url, headers=judge._web.headers, transport=httpx.MockTransport(answer))
    for call in calls:
        sent.clear()
        replies[:] = call["replies"]
        apart = {frozenset(pair) for pair in call.get("apart", ())}
        size = call.get("view")
        view = size and (Photo if call["do"] == "answer" else Map)(picture(*size))
        try:
            match call["do"]:
                case "warm":
                    call["choice"] = judge.warm()
                case "pick":
                    call["choice"] = said(judge.pick(call["rule"], call["screen"], call["options"]))
                case "pairs":
                    call["choice"] = said(judge.match(call["rule"], call["screen"], call["options"], apart))
                case "find":
                    call["choice"] = said(judge.find(call["rule"], view))
                case "answer":
                    call["choice"] = said(judge.answer(call["rule"], call["options"], view))
        except Busy as busy:
            call["busy"] = busy.seconds
        except (httpx.HTTPError, KeyError, ValueError) as no:
            call["trouble"] = type(no).__name__
        call["sent"] = [dict(one) for one in sent]
        assert not replies, "it asked less often than there are replies"
    return dict(**who, name=judge.name, calls=calls)


def decided(answers: dict) -> tuple[int, str]:
    return 200, json.dumps(dict(answers=answers))


def chatted(text: str | None, reason: str = "stop") -> tuple[int, str]:
    return 200, json.dumps(dict(choices=[dict(message=dict(content=text), finish_reason=reason)]))


def shares(pick: random.Random, names: list[str]) -> dict[str, float]:
    """How likely each is, with many that are equal, in any order."""
    names = pick.sample(names, len(names))
    return {name: pick.choice([0, 0.1, 0.25, 0.25, 0.5, round(pick.random(), 6)]) for name in names}


def table(options: list[str]) -> str:
    return "\n".join(" | ".join(options[i : i + 3]) for i in range(0, len(options), 3))


def pairs_reply(pick: random.Random, options: list[str], apart: list[list[str]]) -> tuple[int, str]:
    away, answers = {frozenset(pair) for pair in apart}, dict(fits=dict(noul=pick.choice([0.2, 0.5, 0.97])))
    for i, option in enumerate(options):
        rest = [x for x in options if x != option and frozenset((option, x)) not in away]
        if len(rest) > 1:
            answers[f"q{i}"] = dict(probabilities=shares(pick, rest))
    return decided(answers)


def decisions(pick: random.Random, count: int) -> list[dict]:
    """What a model that decides is asked, and what it may answer."""
    calls = []
    for _ in range(count):
        options = pick.sample(WORDS, pick.randrange(1, 9))
        asked = dict(rule=pick.choice(["Click the answer.", 'Say "yes"\nand no', "Regra: ação"]), screen=table(options), options=options)
        fits = dict(noul=pick.choice([0.1, 0.49, 0.5, 0.97]))
        apart = [pick.sample(options, 2) for _ in range(pick.choice([0, 1, 9]))] if len(options) > 1 else []
        view = pick.choice([(600, 300), (300, 300), (1920, 1040), (50, 900), (3, 2), (999, 31)])
        there = Map(picture(*view))
        lines = {line: dict(probabilities=shares(pick, names)) for line, names in (("column", there.columns), ("row", there.rows)) if len(names) > 1}
        calls += [
            dict(do="pick", **asked, replies=[decided(dict(fits=fits, pick=dict(choice="hot", probabilities=shares(pick, options))))]),
            dict(do="pairs", **asked, apart=apart, replies=[pairs_reply(pick, options, apart)]),
            dict(do="find", rule=asked["rule"], view=view, replies=[decided(dict(fits=fits, **lines))]),
            dict(do="answer", rule="Which way is free?", options=options, view=view, replies=[decided(dict(pick=dict(probabilities=shares(pick, options))))]),
        ]  # fmt: skip
    return calls


def cards() -> list[dict]:
    """What holds both ways, what does not, and nobody who is wanted back."""
    names = ["hot", "cold", "France", "Paris"]
    asked = dict(do="pairs", rule="r", screen="s", options=names)
    both = [{"cold": 0.9, "France": 0.1}, {"hot": 0.8, "Paris": 0.2}, {"hot": 0.6, "Paris": 0.4}, {"France": 0.9, "cold": 0.1}]
    nobody = [{"France": 0.6, "Paris": 0.4}, {"France": 0.8, "Paris": 0.2}, {"Paris": 0.6, "cold": 0.4}, {"hot": 0.7, "France": 0.3}]
    reply = lambda likely: [decided({f"q{i}": dict(probabilities=p) for i, p in enumerate(likely)} | dict(fits=dict(noul=0.99)))]
    return [
        dict(**asked, replies=reply(both)), dict(**asked, apart=[["hot", "cold"]], replies=reply(both)), dict(**asked, replies=reply(nobody)),
        dict(**{**asked, "options": names[:2]}, replies=reply([])), dict(**{**asked, "options": names[:1]}, replies=reply([])),
    ]  # fmt: skip


def troubles() -> list[dict]:
    asked = dict(do="pick", rule="r", screen="hot", options=["hot"])
    return [dict(**asked, replies=[reply]) for reply in (
        (429, json.dumps(dict(error=dict(message="Rate limit exceeded. Please retry in 7s or upgrade.")))), (429, "Please retry in 41.5 s."),
        (429, "retry in a while"), (429, "retry in 3 minutes, or retry in 2.25s"), (500, "no"), (404, "{}"), (200, "no json"), (200, "{}"), (302, ""),
        decided({}), decided(dict(fits={})), decided(dict(fits=dict(noul=0.9))), decided(dict(fits=dict(noul=0.9), pick=dict(probabilities={}))),
    )]  # fmt: skip


def places() -> list[dict]:
    """A model that can say by itself where something is, until it cannot."""
    box = dict(left=0.25, right=0.5, top=0.5, bottom=0.75)
    ruler = decided(dict(fits=dict(noul=0.97), column=dict(probabilities=dict(C=1.0)), row=dict(probabilities={"2": 1.0})))
    find = dict(do="find", rule="Click the red door.", view=(600, 300))
    replies = [
        [decided(dict(where=dict(found=0.9, box=box)))], [decided(dict(where=dict(found=0.1, box=None)))], [(500, "")], [decided({})],
        [(400, ""), ruler], [ruler],
    ]  # fmt: skip
    return [dict(**find, replies=some) for some in replies]


def chats(pick: random.Random, count: int) -> list[dict]:
    calls = []
    for _ in range(count):
        options = pick.sample(WORDS, pick.randrange(1, 9))
        asked = dict(rule="Click the answer.", screen=table(options), options=options)
        text = pick.choice([options[0], options[-1].upper(), f"“{options[0]}”.", "none", "None.", "I would click the blue one.", "", None])
        lines = [f"{pick.choice(options)} = {pick.choice(options)}" for _ in range(pick.randrange(6))] + ["nonsense", " = "][: pick.randrange(3)]
        apart = [pick.sample(options, 2)] if len(options) > 1 and pick.random() < 0.3 else []
        field = pick.choice(["c7.", "C7", "None", "C9", "The blue", " a 1 .", "P8", "", "NONE.", "7C", "🦊7", "C"])
        calls += [
            dict(do="pick", **asked, replies=[chatted(text)]),
            dict(do="pairs", **asked, apart=apart, replies=[chatted(pick.choice(["\n", "\r\n", "\x0b"]).join(lines) or pick.choice(["none", ""]))]),
            dict(do="find", rule="r", view=(600, 300), replies=[chatted(field)]),
            dict(do="answer", rule="Which?", options=options, view=(600, 300), replies=[chatted(text)]),
        ]  # fmt: skip
    return calls


def refusals() -> list[list[dict]]:
    """Services that do not know every option, and models that think before they answer."""
    pick, no, late = dict(do="pick", rule="r", screen="hot\nCold", options=["hot", "Cold"]), (400, "{}"), chatted(None, "length")
    good = chatted("Cold.")
    return [
        [dict(**pick, replies=replies) for replies in some]
        for some in (
            [[no, good], [good]], [[no, no, good]], [[no, no, no, good], [good]], [[no, no, no, no]], [[late, good], [good]], [[late, late], [good]],
            [[no, late, good], [good]], [[chatted("", "length"), chatted("hot", "length")]], [[(429, "retry in 9s")]], [[(200, "{}")], [(200, "x")]],
        )
    ]  # fmt: skip


def everything() -> list[dict]:
    pick, warm = random.Random(12), dict(do="warm")
    gemini = dict(kind="gemini", url="", model="gemini-decision-2", key="key")
    local = dict(kind="local", url="http://127.0.0.1:8080/v1/systemone", model="d3", key="")
    chat = dict(kind="chat", url="http://127.0.0.1:11434/v1/", model="qwen", key="secret")
    asked = [
        (gemini, [dict(**warm, replies=[(200, "{}")]), *decisions(pick, 10), *cards(), *troubles(), dict(**warm, replies=[])]),
        (local, [dict(**warm, replies=[decided(dict(ready=dict(noul=1)))]), *places(), *decisions(pick, 3), *troubles()]),
        ({**local, "model": "", "key": "k"}, places()[:2]),
        (chat, [dict(**warm, replies=[chatted("ready")]), *chats(pick, 10)]),
        ({**chat, "url": "https://api.example.com/openai/v1", "key": ""}, chats(pick, 1)),
        *((chat, calls) for calls in refusals()),
    ]
    return [play(who, calls) for who, calls in asked]


def rulers() -> list[dict]:
    """Where each letter and number stands beside a white picture, and how large it is."""
    out = []
    for size in ((600, 300), (300, 300), (200, 1000)):
        view = Map(np.full((size[1], size[0], 4), 255, np.uint8))
        ink = 255 - np.asarray(view.sheet.convert("L")).astype(int)
        marks, (high, wide) = [], ink.shape
        for names, side, across in ((view.columns, wide - 36, True), (view.rows, high - 36, False)):
            for i, name in enumerate(names):
                along = 18 + (i + 0.5) * side / len(names)
                for off in (9, (high if across else wide) - 9):
                    x, y = (along, off) if across else (off, along)
                    left, top = max(int(x) - 8, 0), max(int(y) - 8, 0)
                    rows, columns = np.nonzero(ink[top : int(y) + 8, left : int(x) + 8] > 90)
                    box = left + columns.min(), top + rows.min(), left + columns.max() + 1, top + rows.max() + 1
                    marks.append([name, *map(int, box)])
        out.append(dict(size=size, sheet=[wide, high], marks=marks))
    return out


if __name__ == "__main__":
    text = json.dumps(dict(judges=everything(), rulers=rulers()), ensure_ascii=False, separators=(",", ":"))
    text = re.sub(r'(?<=[\[,])(?=\{"(?:do|kind|size)")', "\n", text) + "\n"  # one call in a line, so that changes can be read
    (HERE / "judges.json").write_text(text, encoding="utf-8", newline="\n")
    print("judges.json", len(text.encode()) // 1000, "kB")
