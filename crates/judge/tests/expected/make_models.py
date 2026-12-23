# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what tests/bench_models.py of the Python version asks, and what it says about the replies.

    uv run python crates/judge/tests/expected/make_models.py        on any system, with "src" and "tests" on PYTHONPATH

No model is asked. The replies are made up here, and ../models.rs gives the same ones to the tool in Rust.
"""

import contextlib
import ctypes
import inspect
import io
import json
import re
import sys
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock

import httpx
import numpy as np

if sys.platform != "win32":  # nothing in here asks Windows, but the files want to find it
    for name in ("WinDLL", "OleDLL", "WINFUNCTYPE", "windll"):
        setattr(ctypes, name, MagicMock())
    ctypes.HRESULT, sys.modules["winreg"] = ctypes.c_long, MagicMock()

import bench_models as B  # noqa: E402
from lightsuit import pairs  # noqa: E402

HERE = "http://127.0.0.1:1"  # the address of the service, which is another one in each test
NOBODY = "http://127.0.0.1:9"


class Drawn(dict):
    """A set that keeps its order. Without it, the cards of a seed lie differently each time Python starts."""

    def __init__(self, all):
        super().__init__((one, None) for one in all)

    def add(self, one):
        self[one] = None

    def __and__(self, other):
        return [one for one in self if one in other]


def in_order(draw):
    source = inspect.getsource(draw)
    for old, new in {"{str(v) for v": "Drawn(str(v) for v", ", 6)}": ", 6))", "set(rng.sample(same": "Drawn(rng.sample(same"}.items():
        assert source.count(old) == 1, old
        source = source.replace(old, new)
    space = dict(vars(pairs), Drawn=Drawn)
    exec(source, space)
    return space[draw.__name__]


asked = SimpleNamespace(kind="", right=[], wrong=[])  # the question that is open now


def remember(name: str, draw, answers) -> None:
    def drawn(rng):
        got = draw(rng)
        asked.kind, (asked.right, asked.wrong) = name, answers(got)
        return got

    setattr(B, name, drawn)


def of_a_board(got):
    couples = list(got[0].items())[:12]
    return couples, [(a, couples[i - 1][1]) for i, (a, _) in enumerate(couples)]


remember("deal_one", in_order(pairs.deal_one), lambda got: ([got[1]], [got[0]]))
remember("deal_board", pairs.deal_board, of_a_board)
remember("lit_square", B.lit_square, lambda got: ([got[1]], ["B2" if got[1] != "B2" else "C3"]))


def in_words(answers: list) -> str:
    return "\n".join(one if isinstance(one, str) else " = ".join(one) for one in answers)


def by_weight(answers: list, points: bool) -> dict:
    """What a model says that weighs the options, or can point."""
    if asked.kind == "":
        return dict(ready=dict(noul=1.0))
    fits = dict(noul=0.9)
    if asked.kind == "deal_one":
        return dict(fits=fits, pick=dict(probabilities={answers[0]: 0.8, asked.wrong[0]: 0.1}))
    if asked.kind == "deal_board":
        partner = dict(answers) | {b: a for a, b in answers}
        names = [partner.get(card, asked.dealt[0]) for card in asked.dealt]
        return dict(fits=fits) | {f"q{i}": dict(probabilities={name: 1.0}) for i, name in enumerate(names)}
    column, row = ord(answers[0][0]) - ord("A"), int(answers[0][1:]) - 1
    if points:
        box = dict(left=column / 16, right=(column + 1) / 16, top=row / 16, bottom=(row + 1) / 16)
        return dict(where=dict(found=0.9, box=box))
    return dict(fits=fits, column=dict(probabilities={answers[0][0]: 1.0}), row=dict(probabilities={answers[0][1:]: 1.0}))


def reply(what: str, body: dict) -> tuple[int, str]:
    kind, _, number = what.partition(":")
    if kind == "busy":
        return 429, json.dumps(dict(error=f"Please retry in {number}s."))
    if kind == "status":
        return int(number), "{}"
    if kind in ("garbage", "missing"):
        return 200, "<html>" if kind == "garbage" else "{}"
    half = len(asked.right) // 2
    answers = dict(right=asked.right, wrong=asked.wrong, half=asked.right[:half] + asked.wrong[half:], nothing=["none"], ready=["ready"])[kind]
    if "questions" in body:
        return 200, json.dumps(dict(answers=by_weight(answers, "where" in body["questions"])))
    return 200, json.dumps(dict(choices=[dict(message=dict(content=in_words(answers)), finish_reason="stop")]))


def play(words: str, plan: str, **settings) -> dict:
    """Starts the tool with these words. The plan says how each of its requests is answered."""
    plan, sent, replies, waited = plan.split(), [], [], []
    settings = dict(quick_url="", quick_model="gemini-decision-2", quick_key="", gemini_api_key="") | settings

    def answer(request: httpx.Request) -> httpx.Response:
        if str(request.url).startswith(NOBODY):
            raise httpx.ConnectError("nobody")
        body = re.sub(r"(?<=;base64,)[\w+/=]+", "", request.content.decode())
        known = {name: request.headers[name] for name in ("authorization", "content-type") if name in request.headers}
        sent.append(dict(method=request.method, path=request.url.raw_path.decode(), headers=known, body=body))
        status, text = reply(plan.pop(0), json.loads(body))
        replies.append((status, text))
        return httpx.Response(status, content=text.encode())

    def judge_for(name, settings, original=B.judge_for):
        judge = original(name, settings)
        web, asked.kind = judge._web, ""
        judge._web = httpx.Client(base_url=web.base_url, headers=web.headers, transport=httpx.MockTransport(answer))
        return judge

    before = B.judge_for, B.Settings, B.time.sleep, sys.argv
    B.judge_for, B.Settings = judge_for, SimpleNamespace(load=lambda: SimpleNamespace(**settings))
    B.time.sleep, sys.argv = waited.append, ["bench_models.py", *words.split()]
    said = io.StringIO()
    try:
        with contextlib.redirect_stdout(said):
            B.main()
    finally:
        B.judge_for, B.Settings, B.time.sleep, sys.argv = before
    assert not plan, f"it asked less often than there are replies: {plan}"
    said = re.sub(r"\d+ ms", "# ms", said.getvalue())
    return dict(words=words.split(), settings=settings, replies=replies, sent=sent, waited=waited, said=said)


def runs() -> list[dict]:
    small, chat, local = "--cards 6 --boards 3 --squares 4", f"m@{HERE}/v1", f"d@{HERE}/v1/systemone"
    return [
        play(f"--seed 22 {small} {chat}", "ready right wrong right nothing right right right half wrong right right wrong nothing"),
        play(f"--seed=7 {small} {local}", "ready right right wrong right right right half right right right wrong right right"),
        # A model that cannot point after all gets a ruler, and a pause gives the same question again.
        play(f"{local} --boards=0 --cards 3 --squares 2 --seed 123456", "ready right busy:7 right busy:0.25 busy:1 wrong status:400 right wrong"),
        play(f"--seed 5 --boards 0 --squares 0 {chat}", "busy:2 ready right right " + "busy:1.5 " * 13),
        play(f"--seed 5 {chat} {local}", "busy:1 busy:2 busy:3 status:401"),
        play(f"--seed 5 {chat} {chat}", "garbage missing"),
        play(f"--seed 5 --cards 2 --boards 1 --squares 1 {chat}", "ready right status:500 garbage missing"),
        play(f"--seed 5 x@{NOBODY}/v1", ""),
        play("--seed 1 --cards 1 --boards 0 --squares 0", "ready right", quick_model="mine", quick_url=f"{HERE}/v1", quick_key="secret"),
        play(f"--seed -3 --cards 1 --boards 0 --squares 0 other@{HERE}/v1", "ready right", quick_model="mine", quick_url=f"{NOBODY}/v1"),
    ]  # fmt: skip


def pictures() -> list[dict]:
    """Which square is lit, and a sum over all bytes of the picture, each times its place."""
    B.Map = lambda pixels: pixels
    all = []
    for seed in (0, 1, 22, 2**32 + 5):
        pixels, field = B.lit_square(B.random.Random(seed))
        flat = pixels.reshape(-1).astype(np.uint64)
        all.append(dict(seed=seed, field=field, sum=int((flat * np.arange(1, flat.size + 1, dtype=np.uint64)).sum())))
    return all


if __name__ == "__main__":
    board = B.deal_board

    def with_all_cards(rng):
        got = board(rng)
        asked.dealt = got[1]
        return got

    B.deal_board = with_all_cards
    text = json.dumps(dict(runs=runs(), pictures=pictures()), ensure_ascii=False, indent=1)
    Path(__file__).with_name("models.json").write_text(text + "\n", encoding="utf-8", newline="\n")
