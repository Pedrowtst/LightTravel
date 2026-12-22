# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Quick decisions, so that every click can be a thought.

The AI in charge is clever but needs seconds for each answer. It states a rule once, and a
quick model applies that rule to whatever the screen shows next: to the words in it, or to the
picture itself. Gemini Decision 2 is the default, because it weighs the options instead of
writing text. The open models that do the same run on a person's own graphics card, where no
way to anywhere costs time. Any chat model behind an OpenAI-style address works too.
"""

from __future__ import annotations

import base64
import io
import re
import time
from collections.abc import Set
from dataclasses import dataclass, field
from functools import cached_property
from typing import Any, Protocol

import httpx
import numpy as np
from PIL import Image, ImageDraw, ImageFont

from .app_launcher import _norm

TIMEOUT_S = 8.0
MAP_FIELDS, MAP_PIXELS = 16, 256  # along the longer side of a picture
PLAIN_PIXELS = 512  # the same for a model that can point at a place by itself


class Busy(Exception):
    """The model's provider asks for a pause."""

    def __init__(self, seconds: float) -> None:
        super().__init__(f"try again in {seconds:.0f} s")
        self.seconds = seconds


@dataclass
class Choice:
    """What to click, in order: single things, or the two halves of a match. Often nothing."""

    clicks: list[tuple[str, ...]] = field(default_factory=list)
    sure: float = 1.0  # from 0 to 1, also about clicking nothing
    rival: str = ""  # what else it could have been
    box: tuple[float, float, float, float] | None = None  # where, from a model that can point


class Map:
    """A picture with a ruler around it, so that a model can name a place in it, such as C7."""

    def __init__(self, pixels: np.ndarray) -> None:
        self._pixels = pixels
        self.height, self.width = pixels.shape[:2]
        longer = max(self.width, self.height)
        across, down = (
            max(1, round(MAP_FIELDS * side / longer)) for side in (self.width, self.height)
        )
        self.columns = [chr(ord("A") + i) for i in range(across)]
        self.rows = [str(i + 1) for i in range(down)]

    def box(self, field: str) -> tuple[float, float, float, float]:
        """Left, top, width and height of a field, in pixels of the picture."""
        width, height = self.width / len(self.columns), self.height / len(self.rows)
        column, row = self.columns.index(field[0]), self.rows.index(field[1:])
        return column * width, row * height, width, height

    def small(self, longest: int) -> Image.Image:
        """The picture itself, made small."""
        scale = min(1.0, longest / max(self.width, self.height))
        size = (self.width, self.height)
        whole = Image.frombuffer("RGB", size, self._pixels.tobytes(), "raw", "BGRX", 0, 1)
        w, h = (max(1, round(side * scale)) for side in size)
        return whole.resize((w, h), Image.Resampling.BOX, reducing_gap=2.0)

    @cached_property
    def sheet(self) -> Image.Image:
        """The picture made small, with letters above and below and numbers on both sides."""
        small = self.small(MAP_PIXELS)
        w, h = small.size
        edge = 18
        sheet = Image.new("RGB", (w + 2 * edge, h + 2 * edge), "white")
        sheet.paste(small, (edge, edge))
        draw, font = ImageDraw.Draw(sheet), ImageFont.load_default(11)
        for names, side, across in ((self.columns, w, True), (self.rows, h, False)):
            far = edge + (h if across else w) + edge / 2
            for i, name in enumerate(names):
                along = edge + (i + 0.5) * side / len(names)
                for off in (edge / 2, far):
                    spot = (along, off) if across else (off, along)
                    draw.text(spot, name, fill="black", font=font, anchor="mm")
        return sheet

    def packed(self, kind: str) -> str:
        """The sheet as a file of that kind, in base64. The smaller, the sooner the answer."""
        return _packed(self.sheet, kind, quality=70, method=1)


class Photo(Map):
    """A picture for a question about all of it, so it gets no ruler and stays larger."""

    @cached_property
    def sheet(self) -> Image.Image:
        return self.small(PLAIN_PIXELS)


def _packed(picture: Image.Image, kind: str, **how) -> str:
    out = io.BytesIO()
    picture.save(out, kind, **how)
    return base64.b64encode(out.getvalue()).decode()


class Judge(Protocol):
    name: str  # how the person knows it

    def warm(self) -> None:
        """Get ready, so that the first decision is not the slowest."""

    def pick(self, rule: str, screen: str, options: list[str]) -> Choice:
        """The one thing that the rule says to click now."""

    def match(
        self, rule: str, screen: str, options: list[str], apart: Set[frozenset[str]]
    ) -> Choice:
        """Everything that belongs together, except what turned out not to."""

    def find(self, rule: str, view: Map) -> Choice:
        """The field of the picture with the thing that the rule says to click now."""

    def answer(self, question: str, options: list[str], view: Map) -> Choice:
        """The option that is true for the picture. For a question it has the whole of it."""


def _checked(reply: httpx.Response) -> dict[str, Any]:
    if reply.status_code == 429:
        said = re.search(r"retry in ([\d.]+) ?s", reply.text)
        raise Busy(min(float(said[1]) if said else 2.0, 30.0))
    reply.raise_for_status()
    return reply.json()


class _Decider:
    """A model that weighs the options of a question in one go, instead of writing an answer."""

    def _ask(self, rule: str, screen: str | Map, questions: dict) -> dict[str, Any]:
        raise NotImplementedError

    @staticmethod
    def _choice(question: str, options: list[str]) -> dict[str, Any]:
        criteria = {o: "" for o in options}
        return {"type": "choice", "instructions": question, "criteria": criteria}

    # A choice always names something, even when nothing fits, and can be very sure of it.
    # So whether anything fits is a question of its own, answered in the same moment.

    def pick(self, rule, screen, options):
        fits = "Is there something on the screen now that the rule says to click?"
        questions = {
            "fits": {"type": "noul", "instructions": fits},
            "pick": self._choice("Which words does the rule say to click now?", options),
        }
        answers = self._ask(rule, screen, questions)
        if (fits := answers["fits"]["noul"]) < 0.5:
            return Choice(sure=1 - fits)
        likely = answers["pick"]["probabilities"]
        first, *others = sorted(likely, key=likely.get, reverse=True)
        return Choice([(first,)], likely[first], others[0] if others else "")

    def match(self, rule, screen, options, apart=frozenset()):
        fits = "Do some of the words on the screen now belong together, as the rule says?"
        questions = {"fits": {"type": "noul", "instructions": fits}}
        likely: dict[str, dict[str, float]] = {}
        for i, o in enumerate(options):
            rest = [x for x in options if x != o and frozenset((o, x)) not in apart]
            if len(rest) > 1:
                questions[f"q{i}"] = self._choice(f'Which words belong with "{o}"?', rest)
            elif rest:  # nothing to choose from, and Google accepts no question about it
                likely[o] = {rest[0]: 1.0}
        answers = self._ask(rule, screen, questions)
        if (fits := answers["fits"]["noul"]) < 0.5:
            return Choice(sure=1 - fits)
        for i, o in enumerate(options):
            if f"q{i}" in answers:
                likely[o] = answers[f"q{i}"]["probabilities"]
        wants = {o: max(p, key=p.get) for o, p in likely.items()}
        both = [(o, w) for o, w in wants.items() if wants.get(w) == o]
        if both:  # each names the other, which is a check in itself
            return Choice([pair for i, pair in enumerate(both) if pair[::-1] not in both[:i]])
        mutual = {(o, w): p * likely[w].get(o, 0) for o in likely for w, p in likely[o].items()}
        best = max(mutual, key=mutual.get, default=None)
        return Choice([best], mutual[best]) if best else Choice(sure=0)

    def find(self, rule, view):
        fits = "Does the picture show something now that the rule says to click?"
        questions = {"fits": {"type": "noul", "instructions": fits}}
        asks = {"column": ("letter", view.columns), "row": ("number", view.rows)}
        for line, (mark, names) in asks.items():
            if len(names) > 1:
                question = f"Which {mark} marks the {line} of the thing that the rule says to click?"
                questions[line] = self._choice(question, names)
        answers = self._ask(rule, view, questions)
        if (fits := answers["fits"]["noul"]) < 0.5:
            return Choice(sure=1 - fits)
        field, sure = "", 1.0
        for line, (_, names) in asks.items():
            likely = answers[line]["probabilities"] if line in answers else {names[0]: 1.0}
            best = names.index(max(likely, key=likely.get))
            # Something large lies in several fields, so its neighbours speak for it too.
            near = sum(likely.get(name, 0) for name in names[max(best - 1, 0) : best + 2])
            field, sure = field + names[best], min(sure, near)
        return Choice([(field,)], min(sure, 1.0))

    def answer(self, question, options, view):
        asked = {"pick": self._choice(question, options)}
        likely = self._ask("Answer from what the picture shows.", view, asked)["pick"]["probabilities"]
        first, *others = sorted(likely, key=likely.get, reverse=True)
        return Choice([(first,)], likely[first], others[0] if others else "")


class GeminiJudge(_Decider):
    name = "Gemini"

    def __init__(self, key: str, model: str = "gemini-decision-2") -> None:
        self.model = model
        self._used = -1e9
        self._web = httpx.Client(
            base_url="https://generativelanguage.googleapis.com/v1beta",
            headers={"x-goog-api-key": key},
            timeout=TIMEOUT_S,
            limits=httpx.Limits(keepalive_expiry=120),
        )

    def warm(self) -> None:
        if time.monotonic() - self._used > 60:  # the line to Google is open for a while
            self._web.get(f"/models/{self.model}")

    def _ask(self, rule: str, screen: str | Map, questions: dict) -> dict[str, Any]:
        if isinstance(screen, Map):
            picture = {"type": "image", "mime_type": "image/webp", "resolution": "low"}
            picture["data"] = screen.packed("webp")
            shared = [{"type": "text", "text": f"Rule: {rule}\n"}, picture]
        else:
            shared = f"Rule: {rule}\nWords on the screen now, row by row:\n{screen}"
        body = {"model": self.model, "input": shared, "questions": questions}
        reply = self._web.post("/decisions", json=body)
        self._used = time.monotonic()
        return _checked(reply)["answers"]


class LocalJudge(_Decider):
    """An open decision model behind /v1/systemone: llama.cpp, vLLM and the servers of its makers.

    The smallest fit on a person's own graphics card. Then nothing that is on the screen leaves
    the computer, and nobody counts the questions.
    """

    def __init__(self, url: str, model: str = "", key: str = "") -> None:
        self.model = model
        self.name = model or "The quick model on this computer"
        self._points = True  # whether it can say by itself where something is
        self._web = httpx.Client(
            headers={"Authorization": f"Bearer {key}"} if key else {}, timeout=60
        )
        self._url = url

    def warm(self) -> None:
        self._ask("Say yes.", "ready", {"ready": {"type": "noul", "instructions": "Is this ready?"}})

    def _ask(self, rule: str, screen: str | Map, questions: dict) -> dict[str, Any]:
        body: dict[str, Any] = {"state": f"Rule: {rule}", "questions": questions}
        if self.model:
            body["model"] = self.model
        if isinstance(screen, Map):
            points = any(q["type"] == "box" for q in questions.values())
            picture = screen.small(PLAIN_PIXELS) if points else screen.sheet
            body["images"] = ["data:image/jpeg;base64," + _packed(picture, "jpeg", quality=90)]
        else:
            body["state"] += f"\nWords on the screen now, row by row:\n{screen}"
        return _checked(self._web.post(self._url, json=body))["answers"]

    def find(self, rule, view):
        if self._points:
            where = {"type": "box", "instructions": f"Where is the thing to click? Rule: {rule}"}
            try:
                answer = self._ask(rule, view, {"where": where})["where"]
            except httpx.HTTPStatusError as no:
                if no.response.status_code != 400:
                    raise
                self._points = False  # so it gets a ruler from now on
            else:
                found, box = answer["found"], answer["box"]
                if not box:
                    return Choice(sure=1 - found)
                left, right = (box[side] * view.width for side in ("left", "right"))
                top, bottom = (box[side] * view.height for side in ("top", "bottom"))
                return Choice([("",)], found, box=(left, top, right - left, bottom - top))
        return super().find(rule, view)


class ChatJudge:
    """Any chat model: Ollama, LM Studio, vLLM, Groq, OpenAI and so on."""

    _TASK = "You control a mouse. You get a rule and the words now on the screen, row by row. "

    def __init__(self, url: str, model: str, key: str = "") -> None:
        self.model = model
        here = re.search(r"//(127\.0\.0\.1|localhost|\[::1\])[:/]", url + "/")
        self.name = f"{model} on this computer" if here else model
        self._web = httpx.Client(
            base_url=url.rstrip("/"),
            headers={"Authorization": f"Bearer {key}"} if key else {},
            timeout=60 if here else TIMEOUT_S,  # a local model may have to load first
        )
        # Services disagree on the options. The first set that is not refused stays in use.
        quick = {"reasoning_effort": "none"}
        self._options: list[tuple[str, dict]] = [
            ("max_tokens", {"temperature": 0} | quick), ("max_completion_tokens", quick),
            ("max_tokens", {"temperature": 0}), ("max_completion_tokens", {}),
        ]  # fmt: skip
        self._room = 0  # tokens for a model that thinks before it answers

    def warm(self) -> None:
        self._say("Reply with the word ready.", "Are you ready?", 4)

    def _say(self, task: str, text: str | list, tokens: int) -> str:
        messages = [{"role": "system", "content": task}, {"role": "user", "content": text}]
        while True:
            limit, more = self._options[0]
            body = {"model": self.model, "messages": messages, limit: tokens + self._room} | more
            reply = self._web.post("/chat/completions", json=body)
            if reply.status_code == 400 and len(self._options) > 1:
                del self._options[0]
                continue
            answer = _checked(reply)["choices"][0]
            said = answer["message"].get("content") or ""
            if said or self._room or answer.get("finish_reason") != "length":
                return said
            self._room = 2000

    def pick(self, rule, screen, options):
        task = self._TASK + "Reply with only the exact words to click, or none."
        said = _norm(self._say(task, f"Rule: {rule}\nScreen:\n{screen}", 40))
        found = next((o for o in options if _norm(o) == said), "")
        if found:
            return Choice([(found,)])
        return Choice(sure=1.0 if said == "none" else 0.0)

    def match(self, rule, screen, options, apart=frozenset()):
        task = self._TASK + (
            "Reply with every pair on its own line, as: first = second. Or reply none."
        )
        said = self._say(task, f"Rule: {rule}\nScreen:\n{screen}", 16 * len(options))
        known, left, found = {_norm(o): o for o in options}, set(options), []
        for line in said.splitlines():
            a, _, b = (known.get(_norm(x), "") for x in line.partition("="))
            if a != b and {a, b} <= left and frozenset((a, b)) not in apart:
                found.append((a, b))
                left -= {a, b}
        return Choice(found, sure=1.0 if found or _norm(said) == "none" else 0.0)

    def find(self, rule, view):
        task = (
            "You control a mouse. You get a rule and a picture with letters above it and numbers "
            "beside it. Reply with only the letter and the number of the field to click, such as "
            "C7, or none."
        )
        picture = {"url": f"data:image/jpeg;base64,{view.packed('jpeg')}"}
        text = [{"type": "text", "text": f"Rule: {rule}"}, {"type": "image_url", "image_url": picture}]
        said = self._say(task, text, 10).strip(" .\n").upper()
        if len(said) > 1 and said[0] in view.columns and said[1:].strip() in view.rows:
            return Choice([(said[0] + said[1:].strip(),)])
        return Choice(sure=1.0 if said == "NONE" else 0.0)

    def answer(self, question, options, view):
        task = "You get a picture and a question. Reply with only the exact words of the right option."
        picture = {"url": f"data:image/jpeg;base64,{view.packed('jpeg')}"}
        listed = "\n".join(options)
        text = [{"type": "text", "text": f"{question}\nOptions:\n{listed}"}, {"type": "image_url", "image_url": picture}]
        said = _norm(self._say(task, text, 40))
        found = next((o for o in options if _norm(o) == said), "")
        return Choice([(found,)]) if found else Choice(sure=0.0)


def make_judge(settings) -> Judge | None:
    """The quick model from the settings, or None when there is not one yet."""
    if settings.quick_url:
        kind = LocalJudge if settings.quick_url.endswith("/systemone") else ChatJudge
        return kind(settings.quick_url, settings.quick_model, settings.quick_key)
    if settings.gemini_api_key:
        return GeminiJudge(settings.gemini_api_key, settings.quick_model)
    return None
