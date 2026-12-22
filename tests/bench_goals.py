# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Goals in everyday words, about things that no AI has seen before: does it find its own way?

    python tests/bench_goals.py gemini-helium[@low] [fox] [rain:3] [paint] [office] [booking:11-13]
    python tests/bench_goals.py qwen3.5:4b@http://127.0.0.1:11434/v1

The AI gets one sentence, as a person would say it, with the instructions and the tools that
Lightsuit gives to every AI app. Nobody tells it the rules of a game, or that the short way does
not work. Each goal is a page of tests/goals.html, which knows by itself whether it was reached.
The number after a goal is how often it is tried, each time with another arrangement; 11-13 are just
those three. Number 1 is for practice: Lightsuit was improved while watching it. The word after
the model is how much it thinks before each step. Behind an address other than Google's, the key is
LIGHTSUIT_QUICK_KEY. The time in which the service is too busy to answer does not count.

Nobody sees any of it: the pages are in a browser of their own beyond the edge of the screen, and
use neither the mouse nor the keyboard of the person at the computer. All that the AI can see is
that browser. Any app it wants to open is "not found", and any web address leads to the page of
the goal, so it touches nothing else and nothing on the internet.
"""

import asyncio
import base64
import json
import os
import re
import sys
import tempfile
import time
from pathlib import Path
from unittest.mock import MagicMock

import bench_clicks as B  # it also chooses a pipe of its own
import httpx
from google import genai
from google.genai import errors, types

from lightsuit import desk as D
from lightsuit import host as H
from lightsuit.audit import AuditLog
from lightsuit.config import Settings
from lightsuit.fast_input import ensure_dpi_aware
from lightsuit.judge import make_judge
from lightsuit.win_control import list_top_windows, open_windows, program_of
from lightsuit.window_screen import Unseen

PAGE = (Path(__file__).parent / "goals.html").read_bytes()
GOALS = {
    "fox": "Play my fox game for me and win it. It is open in one of my tabs.",
    "rain": "Play my rain game for me. I want at least 15 points.",
    "paint": "Open Paintbrush and draw me a house with a red roof, a tree beside it and a yellow sun.",
    "office": "Which Spanish customer has the largest invoice that is not paid yet? Send them a reminder. "
    "And tell me the sum of everything that Spanish customers still have to pay.",
    "booking": "Get us a table for two at Casa Lume tonight, around 8, for Ana.",
}
LIMIT_S = 600.0
ANSWER_S = 240.0  # a busy service can take a question and never answer it
PICTURES = 4  # the older ones cost a lot and say little
OUT = Path(tempfile.gettempdir()) / "lightsuit-goals"


class NoScreen(Unseen):
    """In place of a picture of the whole screen, which would show the person's own windows."""

    def __init__(self, text: str, hint: str = " Use focus with that name to work in it.") -> None:
        super().__init__(text)
        self.hint = hint


class OnlyTheGoal:
    """The browser of the test is all there is on this computer."""

    def __init__(self) -> None:
        self.pages: list[B.Page] = []
        D.list_top_windows = lambda: [w for w in list_top_windows() if self.has(w["hwnd"])]
        D.open_windows = lambda: [w for w in open_windows() if self.has(w)]
        D.showing = lambda: []
        D.open_app_or_url = self.open

    def has(self, window: int) -> bool:
        return program_of(window) in {page.process.pid for page in self.pages}

    def grab(self):
        titles = ", ".join(f"“{w['title']}”" for w in D.list_top_windows())
        if not titles:
            raise NoScreen("The screen is empty. No window is open.", "")
        raise NoScreen(f"Of the whole screen there are only the names here. This is open: {titles}.")

    def begin(self, goal: str, seed: int) -> None:
        self.query = f"goal={goal}&seed={seed}"
        if goal == "paint":  # nothing is open, and there is no Paintbrush on this computer
            return
        tabs = ("goal=mail", "goal=news") if goal == "fox" else ()
        self.pages.append(self.page(tabs))

    def page(self, tabs: tuple[str, ...] = ()) -> B.Page:
        return B.Page(0, True, page=PAGE, query=self.query, tabs=tabs, size=(840, 900))

    def open(self, target: str, _=False) -> dict:
        if not re.search(r"^https?:|^www\.|\.(com|org|net|app|io|dev)\b", target):
            return {"ok": False, "error": f"“{target}” was not found on this computer."}
        if not self.pages:
            self.pages.append(self.page())
        return {"ok": True}

    def reports(self) -> list[dict]:
        return [page.reports.get() for page in self.pages for _ in range(page.reports.qsize())]

    def end(self) -> None:
        for page in self.pages:
            page.close()
        self.pages.clear()


class Later(Exception):
    """The service asks for a pause of so many seconds."""


class Enough(Exception):
    """Its limit for today is reached."""


class Driver:
    """The part of an AI app: it gives the model the tools, and passes on what goes back and forth."""

    def play(self, wish: str, app: B.App, end: float) -> dict:
        self.start(wish, f"You help a person at their Windows computer. {app.instructions}", app.ask("tools/list")["tools"])
        used = {"calls": 0, "read": 0, "again": 0, "written": 0, "waited": 0.0}
        while time.monotonic() < end + used["waited"]:
            said, calls = self.patient(used)
            if not calls:
                return used | {"said": said}
            done = []
            for call in calls:
                used["calls"] += 1
                log(f"  > {call[1]} {json.dumps(call[2], ensure_ascii=False)}")
                text, pictures = app.do(*call[1:])
                log("  < " + text.split("In the picture (as a target")[0].strip())
                done.append((call, text, pictures))
            self.tell(done)
        return used | {"said": "(no time left)"}

    def patient(self, used: dict) -> tuple[str, list]:
        for _ in range(12):
            asked = time.monotonic()
            try:
                return self.think(used)
            except Later as pause:
                time.sleep(pause.args[0])
                used["waited"] += time.monotonic() - asked
        raise Enough("It asks for one pause after the other.")

    @staticmethod
    def pause(code: int, text: str) -> Exception | None:
        """What an error means for this test, or None when it is one of its own."""
        if code == 429 and re.search(r"per ?day", text, re.I):
            return Enough("The limit for today is reached.")
        if code in (429, 500, 502, 503, 504, 529):
            wait = re.search(r"retry in ([\d.]+)s", text)
            return Later(min(float(wait[1]) + 1 if wait else 5.0, 65.0))
        return None

    def start(self, wish: str, instructions: str, tools: list[dict]) -> None:
        raise NotImplementedError

    def think(self, used: dict) -> tuple[str, list[tuple]]:
        """What it says, and the calls it wants: the call's own number, the tool and what goes in."""
        raise NotImplementedError

    def tell(self, done: list[tuple]) -> None:
        """What came back from each call, as text and as pictures."""
        raise NotImplementedError


class Gemini(Driver):
    """A model of Google."""

    def __init__(self, model: str, level: str) -> None:
        self.model, self.thinks = model, types.ThinkingConfig(thinking_level=level) if level else None
        patience = types.HttpOptions(timeout=round(ANSWER_S * 1000))
        self.client = genai.Client(api_key=Settings.load().gemini_api_key, http_options=patience)

    def start(self, wish, instructions, tools):
        known = [
            types.FunctionDeclaration(name=t["name"], description=t["description"], parameters_json_schema=t["inputSchema"])
            for t in tools
        ]
        self.config = types.GenerateContentConfig(
            system_instruction=instructions, tools=[types.Tool(function_declarations=known)], thinking_config=self.thinks
        )
        self.talk = [types.Content(role="user", parts=[types.Part(text=wish)])]

    def think(self, used):
        try:
            answer = self.client.models.generate_content(model=self.model, contents=self.talk, config=self.config)
        except errors.APIError as no:
            raise self.pause(no.code, str(no)) or no
        except Exception as no:
            if type(no).__module__.startswith("httpx"):  # the line broke
                raise Later(3.0) from no
            raise
        usage = answer.usage_metadata
        used["read"] += usage.prompt_token_count or 0
        used["again"] += usage.cached_content_token_count or 0
        used["written"] += (usage.candidates_token_count or 0) + (usage.thoughts_token_count or 0)
        said = answer.candidates[0].content if answer.candidates else None
        if not said or not said.parts:
            return f"(nothing: {answer.candidates and answer.candidates[0].finish_reason})", []
        self.talk.append(said)
        calls = [(call.id, call.name, call.args or {}) for call in answer.function_calls or []]
        return ("" if calls else answer.text or ""), calls

    def tell(self, done):
        parts = []
        for (number, name, _), text, pictures in done:
            reply = types.FunctionResponse(id=number, name=name, response={"result": text})
            parts.append(types.Part(function_response=reply))
            parts += [types.Part.from_bytes(data=p, mime_type="image/jpeg") for p in pictures]
        self.talk.append(types.Content(role="user", parts=parts))
        shown = [(content, part) for content in self.talk for part in content.parts if part.inline_data]
        for content, part in shown[:-PICTURES]:
            content.parts.remove(part)


class Chat(Driver):
    """Any other model behind an address like OpenAI's: a service, Ollama, LM Studio, vLLM and so on."""

    def __init__(self, model: str, level: str, url: str) -> None:
        self.model, self.more = model, {"reasoning_effort": level} if level else {}
        key = Settings.load().quick_key
        self.web = httpx.Client(headers={"Authorization": f"Bearer {key}"} if key else {}, timeout=600)
        self.url = url.rstrip("/") + "/chat/completions"

    def start(self, wish, instructions, tools):
        self.tools = [
            {"type": "function", "function": {
                "name": t["name"], "description": t["description"], "parameters": t["inputSchema"],
            }} for t in tools
        ]  # fmt: skip
        self.talk = [{"role": "system", "content": instructions}, {"role": "user", "content": wish}]

    def think(self, used):
        body = {"model": self.model, "messages": self.talk, "tools": self.tools, **self.more}
        try:
            reply = self.web.post(self.url, json=body)
        except httpx.TransportError as no:
            raise Later(3.0) from no
        if reply.is_error:
            raise self.pause(reply.status_code, reply.text) or RuntimeError(reply.text[:500])
        answer = reply.json()
        usage, said = answer.get("usage") or {}, answer["choices"][0]["message"]
        used["read"] += usage.get("prompt_tokens", 0)
        used["again"] += (usage.get("prompt_tokens_details") or {}).get("cached_tokens", 0)
        used["written"] += usage.get("completion_tokens", 0)
        wanted = said.get("tool_calls") or []
        self.talk.append({"role": "assistant", "content": said.get("content") or "", **({"tool_calls": wanted} if wanted else {})})
        calls = []
        for call in wanted:
            args = call["function"].get("arguments") or "{}"
            calls.append((call["id"], call["function"]["name"], json.loads(args) if isinstance(args, str) else args))
        return said.get("content") or "", calls

    def tell(self, done):
        self.talk += [{"role": "tool", "tool_call_id": call[0], "content": text} for call, text, _ in done]
        shown = [{"type": "image_url", "image_url": {"url": "data:image/jpeg;base64," + base64.b64encode(p).decode()}}
                 for _, _, pictures in done for p in pictures]  # fmt: skip
        if shown:
            self.talk.append({"role": "user", "content": [{"type": "text", "text": "The screenshot:"}, *shown]})
        for old in [m for m in self.talk if isinstance(m["content"], list)][:-PICTURES]:
            old["content"] = "(an older screenshot)"


def driver_for(name: str) -> Driver:
    model, _, url = name.partition("@http")
    model, _, level = model.partition("@")
    return Chat(model, level, "http" + url) if url else Gemini(model, level)


class App(B.App):
    """As the others, but it keeps the instructions, which an AI app gives to its model."""

    def ask(self, method: str, **params):
        result = super().ask(method, **params)
        self.instructions = result.get("instructions") or getattr(self, "instructions", "")
        return result

    def do(self, tool: str, args: dict) -> tuple[str, list[bytes]]:
        result = self.ask("tools/call", name=tool, arguments=args)
        text = "\n".join(c["text"] for c in result["content"] if c["type"] == "text")
        return text, [base64.b64decode(c["data"]) for c in result["content"] if c["type"] == "image"]


def log(line: str) -> None:
    print(line[:1500], flush=True)


def reached(goal: str, reports: list[dict], said: str) -> bool:
    if goal == "paint":
        return bool(reports)  # look at its picture
    done = any(r["reached"] for r in reports)
    if goal == "office" and done:  # the answer has to be right, too
        numbers = [float(n.replace(",", "")) for n in re.findall(r"\d[\d,]*\.\d\d", said)]
        return any(abs(n - reports[-1]["sum"]) < 0.01 for n in numbers)
    return done


def one(driver, goal: str, seed: int, world: OnlyTheGoal) -> dict:
    world.begin(goal, seed)
    app, began = App(), time.monotonic()
    try:
        while world.pages and not D.list_top_windows():
            time.sleep(0.1)
        time.sleep(1.0)
        began = time.monotonic()
        result = driver.play(GOALS[goal], app, began + LIMIT_S)
        seconds = time.monotonic() - began - result.get("waited", 0.0)
        time.sleep(0.3)
        reports = world.reports()
    finally:
        app.close()
        world.end()
    for i, picture in enumerate(r.pop("picture", "") for r in reports):
        if picture:
            path = OUT / f"{goal}-{seed}-{i}.png"
            path.write_bytes(base64.b64decode(picture.partition(",")[2]))
            log(f"  The drawing: {path}")
    done = reached(goal, reports, result["said"])
    return {"goal": goal, "seed": seed, "reached": done, "seconds": round(seconds), **result, "page": reports[-3:]}


def seeds(times: str) -> range:
    """"3" stands for the arrangements 1 to 3, "11-13" for just these."""
    first, _, last = times.rpartition("-")
    return range(int(first or 1), int(last or 1) + 1)


async def main(driver) -> list[dict]:
    wanted = [a.partition(":") for a in sys.argv[2:] if a.partition(":")[0] in GOALS] or [(g, "", "") for g in GOALS]
    OUT.mkdir(exist_ok=True)
    loop, overlay = asyncio.get_running_loop(), MagicMock()
    overlay.act.return_value = 0.0
    world = OnlyTheGoal()
    desk = D.Desk(overlay, AuditLog(OUT / "goals.sqlite3"), world, make_judge(Settings.load()))
    desk.awake = MagicMock()  # that browser stays awake by itself
    desk.awake.keep.return_value = False

    async def agreed(session, kind, question, detail="", *_, **__):
        """Nobody has to be asked about a page that nobody sees."""
        log(f"  ? {question} {detail}")

    desk._ask = agreed
    H.Host(desk, loop, stay=True).open()
    results = []
    try:
        for goal, _, times in wanted:
            for seed in seeds(times):
                log(f"--- {goal} {seed}: {GOALS[goal]}")
                try:
                    results.append(await asyncio.to_thread(one, driver, goal, seed, world))
                except Enough as why:
                    log(f"=== {why}")
                    return results
                log("=== " + json.dumps(results[-1], ensure_ascii=False))
    finally:
        desk.watch.stop()
    return results


if __name__ == "__main__":
    ensure_dpi_aware()
    results = asyncio.run(main(driver_for(sys.argv[1])))
    print(f"\n{sys.argv[1]}: {sum(r['reached'] for r in results)} of {len(results)} goals reached")
    os._exit(0)  # the browser's last connections would hold it up
