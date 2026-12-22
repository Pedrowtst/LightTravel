# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The connector in Rust answers like the one in Python, letter by letter, and gets on with the same host.

    cargo build --release -p lightsuit-connector
"""

import asyncio
import json
import os
import queue
import runpy
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path

from lightsuit import host, link

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
ANSWER_S = 30  # for a busy computer

LINES = (
    b'{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-ai"}}}',
    b'{"id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}', b'{"id":"t","method":"tools/list"}',
    b'{"id":"a\\u00e9\\u0007\\/","method":"ping"}', b'{"id":1.5,"method":"x"}', b"nonsense", b'{"id":1', b"[]", b"5", b"null",
    b'[{"id":1,"method":"ping"},7,{"id":2,"method":"tools/list"}]', b'{"id":3}', b'{"id":null,"method":"ping"}',
    b'\xef\xbb\xbf{"id":5,"method":"ping"}', b'{"id":6,"method":"\xc3\xa9"}', b'{"id":6,"method":"\xc3"}', b"  \t ", b"",
    b'{"id":1,"id":2,"method":"ping","params":[1]}', b'{"id":[1, "a" ,{"b" : 2}],"method":"ping"}', b'{"id":8,"method":"a\tb"}',
    b'{"method":"notifications/cancelled","params":{"requestId":99}}', b'{"id":10,"method":"quote \\" and \\\\ and \\n"}   \r',
)  # fmt: skip
UNKIND = (  # these end the connector in Python
    b'{"id":4,"method":"initialize","params":[1]}', b'{"id":7,"method":"\\ud83d"}', b"[" * 100_000,
    b'{"method":"notifications/cancelled","params":"x"}',
)  # fmt: skip


def built() -> Path:
    """The connector, if somebody has built it."""
    try:
        said = quietly("cargo", "metadata", "--no-deps", "--offline", "--format-version", "1", cwd=ROOT)
        program = Path(json.loads(said)["target_directory"]) / "release" / "lightsuit-mcp.exe"
        program.stat()
    except FileNotFoundError:
        raise unittest.SkipTest("the connector in Rust is not built: cargo build --release -p lightsuit-connector") from None
    return program


def quietly(*command, **how) -> bytes:
    """Without a black window on the screen of whoever runs the tests."""
    return subprocess.run(
        command, check=True, capture_output=True, timeout=60, creationflags=subprocess.CREATE_NO_WINDOW, **how
    ).stdout  # fmt: skip


class Texts(unittest.TestCase):
    def test_the_texts_are_those_of_the_python_connector(self):
        script = runpy.run_path(str(ROOT / "tools" / "connector_texts.py"))
        now = script["FILE"].read_text(encoding="utf-8")
        self.assertEqual(now, script["texts"](), "run tools/connector_texts.py, and build the connector again")


class App:
    """An AI app that has started the connector."""

    def __init__(self, program: Path, **settings: str) -> None:
        self.process = subprocess.Popen(
            [program], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=os.environ | settings, cwd=program.parent
        )
        self.lines: queue.Queue[dict] = queue.Queue()
        self.kept: dict = {}
        self.count = 0
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def _read(self) -> None:
        for line in self.process.stdout:
            self.lines.put(json.loads(line))

    def say(self, *messages: dict) -> None:
        said = messages[0] if len(messages) == 1 else list(messages)
        self.process.stdin.write(json.dumps(said).encode() + b"\n")
        self.process.stdin.flush()

    def call(self, **args) -> dict:
        self.count += 1
        return {"jsonrpc": "2.0", "id": self.count, "method": "tools/call", "params": {"name": "look", "arguments": args}}

    def send(self, **args) -> int:
        self.say(call := self.call(**args))
        return call["id"]

    def answer(self, key: int, wait: float = ANSWER_S) -> str:
        """What the AI reads. Other answers may come first."""
        end = time.monotonic() + wait
        while key not in self.kept:
            try:
                reply = self.lines.get(timeout=max(end - time.monotonic(), 0.01))
            except queue.Empty:
                return "nothing"
            self.kept[reply["id"]] = reply["result"]["content"][0]["text"]
        return self.kept.pop(key)

    def end(self) -> int:
        """The app closes. Its connector has to go, too, and its output has to end."""
        self.process.stdin.close()
        code = self.process.wait(ANSWER_S)
        self.reader.join(ANSWER_S)
        if self.reader.is_alive():
            raise AssertionError("somebody else still holds the output of the connector")
        self.process.stdout.close()
        return code


class EchoDesk:
    """Answers with what it has got. A real desk would use the computer."""

    def __init__(self) -> None:
        self.cancelled = 0

    async def call(self, session, tool, args) -> list[dict]:
        await asyncio.sleep(args.get("seconds", 0))
        return [{"type": "text", "text": f"{session.who}|{tool}|{args.get('say', '')}|{self.cancelled}"}]

    def cancel(self, session) -> None:
        self.cancelled += 1

    def leave(self, session) -> None: ...

    class turn:  # what a host does before it leaves
        def __init__(self, _name) -> None: ...
        async def __aenter__(self): ...
        async def __aexit__(self, *_): ...


def _end_when_told() -> None:
    """As suddenly as if somebody had killed it. Killing it by its number could hit a stranger."""
    while not (told := link.DATA / "end").exists():
        time.sleep(0.02)
    told.unlink()
    os._exit(1)


def serve() -> None:
    """A host in a process of its own. It is what LIGHTSUIT_HOST names in these tests."""
    link.DATA = Path(os.environ["LIGHTSUIT_TEST_DATA"])
    with (link.DATA / "started.txt").open("a") as file:
        file.write(f"{os.getpid()}\n")
    code = int(os.environ.get("LIGHTSUIT_TEST_CODE") or -1)
    if code >= 0 and (code or len((link.DATA / "started.txt").read_text().split()) == 1):
        raise SystemExit(code)  # it fails each time, or it has met another host the first time
    threading.Thread(target=_end_when_told, daemon=True).start()

    async def run() -> None:
        small = host.Host(EchoDesk(), asyncio.get_running_loop(), stay=False)
        small.open()
        await small.done.wait()

    asyncio.run(run())


class Connector(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.built = built()

    def setUp(self) -> None:
        # Like an installed Lightsuit, where "current" is a link to the folder of a version.
        self.home = Path(tempfile.mkdtemp(prefix="lightsuit connector "))
        self.addCleanup(self.clear)
        scripts = self.home / "versions" / "0.6.0" / ".venv" / "Scripts"
        scripts.mkdir(parents=True)
        (self.home / "data").mkdir()
        shutil.copy(self.built, scripts)
        quietly("cmd", "/c", "mklink", "/J", self.home / "current", scripts.parents[1])
        self.program = self.home / "current" / ".venv" / "Scripts" / self.built.name
        self.pipe = rf"\\.\pipe\lightsuit-test-{os.getpid()}-{self.home.name[-8:]}"
        self.settings = {
            "LIGHTSUIT_PIPE": self.pipe, "LIGHTSUIT_TEST_DATA": str(self.home / "data"),
            "LIGHTSUIT_HOST": f'"{Path(sys.executable).with_name("pythonw.exe")}" -c "import test_connector; test_connector.serve()"',
            "PYTHONPATH": os.pathsep.join([str(HERE), str(ROOT / "src")]),
        }  # fmt: skip

    def end_host(self) -> bool:
        (told := self.home / "data" / "end").touch()
        end = time.monotonic() + 1
        while told.exists() and time.monotonic() < end:
            time.sleep(0.02)
        return not told.exists()

    def clear(self) -> None:
        while self.started() and self.end_host():
            pass
        os.rmdir(self.home / "current")  # the link, and not what it leads to
        shutil.rmtree(self.home, ignore_errors=True)

    def started(self) -> int:
        """How many hosts there have been."""
        file = self.home / "data" / "started.txt"
        return len(file.read_text().split()) if file.exists() else 0

    def app(self, **settings: str) -> App:
        app = App(self.program, **self.settings | settings)
        self.addCleanup(lambda: app.process.poll() is None and app.end())
        return app

    def ask_to_leave(self) -> None:
        key = (self.home / "data" / ".noca-creds" / "host-key").read_bytes()
        with host.Client(self.pipe, "AF_PIPE", authkey=key) as pipe:
            pipe.send_bytes(b'{"leave": true}')

    def test_both_say_the_same(self):
        lines = b"\n".join(LINES)
        python = quietly(sys.executable, "-c", "from lightsuit.mcp_server import main; main()", input=lines)
        self.assertGreater(len(python), 20_000)
        self.assertEqual(quietly(self.program, input=lines), python)

    def test_nothing_that_it_reads_ends_it(self):
        lines = b"\n".join([*UNKIND, b'{"id":5,"method":"ping"}', b'{"id":6'])  # the last one is cut off
        said = quietly(self.program, input=lines)
        self.assertIn(b'\n{"jsonrpc": "2.0", "id": 5, "result": {}}\n', said)

    def test_it_starts_the_host_and_passes_everything_on(self):
        app = self.app()
        app.say({"id": "hello", "method": "initialize", "params": {"clientInfo": {"name": "codex-mcp-client"}}})
        self.assertEqual(app.lines.get(timeout=ANSWER_S)["id"], "hello")
        self.assertEqual(self.started(), 0, "nothing runs before it is needed")
        words = 'ação “quoted” 😀 \\ " \n' + "x" * 200_000
        self.assertEqual(app.answer(app.send(say=words)), f"ChatGPT|look|{words}|0")
        self.assertEqual(self.started(), 1)
        self.assertEqual(app.end(), 0)

    def test_a_batch_a_cancelled_call_and_answers_in_another_order(self):
        app = self.app()
        app.answer(app.send())
        slow, gone, quick = app.call(seconds=1.0), app.call(seconds=2.0), app.call(say="quick")
        app.say(slow, gone, quick)
        self.assertEqual(app.answer(quick["id"]), "An AI app|look|quick|0")
        self.assertNotIn(slow["id"], app.kept)
        app.say({"method": "notifications/cancelled", "params": {"requestId": gone["id"]}})
        self.assertEqual(app.answer(slow["id"]), "An AI app|look||1", "the host knows that one was cancelled")
        self.assertEqual(app.answer(gone["id"], 1.5), "nothing")

    def test_a_host_that_leaves(self):
        app = self.app()
        app.answer(app.send())
        app.send(seconds=60)
        time.sleep(0.3)
        self.assertTrue(self.end_host())
        self.assertEqual(app.answer(app.count), "Lightsuit closed. Try again to start it.")
        self.assertEqual(app.answer(app.send(say="again")), "An AI app|look|again|0")
        self.assertEqual(self.started(), 2)
        self.ask_to_leave()
        time.sleep(0.5)
        self.assertEqual(app.answer(app.send(say="and again")), "An AI app|look|and again|0")
        self.assertEqual(self.started(), 3)

    def test_a_wrong_key(self):
        app = self.app()
        app.answer(app.send())
        (self.home / "data" / ".noca-creds" / "host-key").write_bytes(b"not the one that the host has")
        other = self.app()
        self.assertEqual(
            other.answer(other.send()),
            "Lightsuit is not available: another copy of it is open. Quit that one, or connect this app from its list.",
        )
        self.assertEqual(app.answer(app.send(say="still")), "An AI app|look|still|0")

    def test_a_stranger_who_does_not_know_the_key(self):
        """He took the place of the host, and nothing is told to him."""
        heard: list[bytes] = []

        def pretend() -> None:
            with host.Listener(self.pipe, "AF_PIPE") as listener, listener.accept() as pipe:
                pipe.send_bytes(b"#CHALLENGE#{sha256}" + b"x" * 40)
                heard.append(pipe.recv_bytes())
                pipe.send_bytes(b"#WELCOME#")
                heard.append(pipe.recv_bytes())
                pipe.send_bytes(b"{sha256}" + b"y" * 32)
                heard.append(pipe.recv_bytes())

        stranger = threading.Thread(target=pretend, daemon=True)
        stranger.start()
        time.sleep(0.2)
        app = self.app()
        self.assertIn("another copy of it is open", app.answer(app.send(say="a secret")))
        stranger.join(ANSWER_S)
        self.assertEqual(heard[2], b"#FAILURE#")

    def test_a_host_that_does_not_start(self):
        app, start = self.app(LIGHTSUIT_TEST_CODE="1"), time.monotonic()
        self.assertEqual(app.answer(app.send()), "Lightsuit is not available: it did not start. See logs/host.log.")
        self.assertLess(time.monotonic() - start, 20, "it does not wait for one that has failed")
        nowhere = self.app(LIGHTSUIT_HOST="there-is-no-such-program.exe")
        self.assertRegex(nowhere.answer(nowhere.send()), r"^Lightsuit is not available: \[WinError 2\] \w.*\w$")

    def test_a_host_that_has_met_another_one_is_started_again(self):
        app = self.app(LIGHTSUIT_TEST_CODE="0")
        self.assertEqual(app.answer(app.send(say="here")), "An AI app|look|here|0")
        self.assertEqual(self.started(), 2)

    def test_the_app_can_close_while_the_host_goes_on(self):
        """If the host had got the app's pipes, too, the app would wait for the end of the output until the host ends."""
        for _ in range(2):
            app = self.app()
            app.answer(app.send())
            self.assertEqual(app.end(), 0)
        self.assertEqual(self.started(), 1)

    def test_it_opens_no_black_window(self):
        data = self.built.read_bytes()
        self.assertEqual(data[int.from_bytes(data[0x3C:0x40], "little") + 92], 2)


if __name__ == "__main__":
    unittest.main()
