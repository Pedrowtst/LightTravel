# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""How many steps per second the small language makes, in Python and in Rust, in a few typical programs.

    cargo build --release -p lightsuit-script --example speed
    python tests/bench_script.py [how often]
"""

import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from locked_in import ROOT, built, lock_in

sys.path.insert(0, str(ROOT / "src"))

from lightsuit.script import STEPS, Script  # noqa: E402

PROGRAMS = {
    "a loop that counts": """
total = 0
for i in range(100):
    n = 0
    while n < 300:
        n += 1
        if n % 3 == 0:
            total += n * 2
    rest()
""",
    "a way through a grid": """
from collections import deque
size = 40
walls = {(x, y) for x in range(size) for y in range(size) if (x * 7 + y * 13) % 5 == 0 and (x, y) != (size - 1, size - 1)}
def way(start, goal):
    queue, came = deque([start]), {start: None}
    while queue:
        x, y = queue.popleft()
        if (x, y) == goal:
            path = []
            while goal != start:
                path.append(goal)
                goal = came[goal]
            return path[::-1]
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            new = (x + dx, y + dy)
            if 0 <= new[0] < size and 0 <= new[1] < size and new not in walls and new not in came:
                came[new] = (x, y)
                queue.append(new)
for i in range(5):
    path = way((0, 1), (size - 1, size - 1))
    rest()
""",
    "a board of a game": """
board = [[(x * y) % 3 for x in range(12)] for y in range(12)]
def neighbours(x, y):
    count = 0
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            if (dx or dy) and 0 <= x + dx < 12 and 0 <= y + dy < 12:
                count += board[y + dy][x + dx] == 1
    return count
for turn in range(20):
    board = [[1 if neighbours(x, y) in (2, 3) else 0 for x in range(12)] for y in range(12)]
    rest()
""",
    "lists of things": """
things = [{"x": i * 37 % 500, "y": i * 91 % 300, "color": "red" if i % 3 else "blue"} for i in range(200)]
me = (250, 150)
for turn in range(30):
    red = [t for t in things if t["color"] == "red"]
    near = sorted(red, key=lambda t: distance((t["x"], t["y"]), me))[:5]
    texts = [f"{t['x']:.0f},{t['y']}" for t in near]
    middle = sum(t["x"] for t in things) / len(things)
    rest()
""",
    "calls that call themselves": """
def fib(n): return n if n < 2 else fib(n - 1) + fib(n - 2)
for i in range(3):
    x = fib(17)
    rest()
""",
}


def by_python(times: int) -> list[tuple[float, float, int]]:
    results = []
    for source in PROGRAMS.values():
        read, ran, steps = [], [], [0]
        for _ in range(times):
            began = time.perf_counter()
            script = Script(source)
            read.append(time.perf_counter() - began)
            steps[0] = 0

            def rest(script=script) -> bool:
                steps[0] += STEPS - script._left
                script.rest()
                return True

            began = time.perf_counter()
            script.run({"rest": rest})
            ran.append(time.perf_counter() - began)
            steps[0] += STEPS - script._left
        results.append((statistics.median(read), statistics.median(ran), steps[0]))
    return results


def by_rust(times: int) -> list[tuple[float, float, int]]:
    with tempfile.TemporaryDirectory() as folder:
        (file := Path(folder) / "programs").write_text("\0".join(PROGRAMS.values()), encoding="utf-8")
        done = subprocess.run([built("lightsuit-script", "examples/speed.exe"), file, str(times)], capture_output=True, text=True, check=True)
    return [(float(read), float(ran), int(steps)) for read, ran, steps in map(str.split, done.stdout.splitlines())]


def main() -> None:
    lock_in()
    times = int([*sys.argv, 15][1])
    print(f"{'':28}{'steps':>8}{'million steps per second':>32}{'to read it':>24}")
    print(f"{'':28}{'':>8}{'Python':>12}{'Rust':>10}{'':>10}{'Python':>12}{'Rust':>12}")
    for name, python, rust in zip(PROGRAMS, by_python(times), by_rust(times), strict=True):
        assert python[2] == rust[2], f"{name}: {python[2]} steps in Python, {rust[2]} in Rust"
        (a, b, steps), (c, d, _) = python, rust
        print(f"{name:28}{steps:8}{steps / b / 1e6:12.2f}{steps / d / 1e6:10.1f}{b / d:9.0f}x{a * 1e3:9.2f} ms{c * 1e3:9.3f} ms")


if __name__ == "__main__":
    main()
