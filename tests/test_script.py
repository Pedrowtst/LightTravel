# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The small language for an AI's own programs: it does what Python does, and nothing beyond."""

import random
import threading
import unittest

from lightsuit.script import Over, Script, Trouble, briefly


def run(text: str, over=lambda: False, **words) -> list[tuple]:
    notes: list[tuple] = []
    Script(text).run({"note": lambda *values: notes.append(values), **words}, over)
    return notes


class WhatItCanDo(unittest.TestCase):
    def test_a_way_through_a_maze(self):
        """What an AI would write for a game: queues, sets, pairs, functions, nested loops."""
        notes = run("""
from collections import deque
walls = {(1, 1), (2, 1), (3, 1)}
def way(start, goal, size=6):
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
note(way((0, 0), (2, 2)), way((0, 0), goal=(9, 9)))
""")
        self.assertEqual(notes, [([(0, 1), (0, 2), (1, 2), (2, 2)], None)])

    def test_the_usual_words(self):
        notes = run("""
import math, random
from heapq import heappush, heappop
heap = []
for n in (5, 1, 3):
    heappush(heap, (n, str(n)))
count = 0
def more(by=1):
    global count
    count += by
more(); more(by=4)
first, *others = sorted([3, 9, 4], key=lambda v: -v)
try:
    others[7]
except IndexError:
    note("caught")
finally:
    note(heappop(heap), count, f"{math.hypot(3, 4):.1f}", first, others, 1 <= random.randint(1, 3) <= 3)
""")
        self.assertEqual(notes, [("caught",), ((1, "1"), 5, "5.0", 9, [4, 3], True)])

    def test_a_loop_can_have_an_else(self):
        """It comes when no break has ended the loop, as when a search finds nothing."""
        notes = run("""
for wanted in [2, 9]:
    for n in [1, 2, 3]:
        if n == wanted:
            note("found", n)
            break
    else:
        note("not there")
        continue
    note("after it")
n = 0
while n < 3: n += 1
else: note("all", n)
while True: break
else: note("never")
for a in [1, 2]:
    for b in []: pass
    else: break
note(a)
def f(them):
    for n in them:
        if n > 2: return "large"
    else: return "small"
note(f([1, 3]), f([]))
""")
        self.assertEqual(notes, [("found", 2), ("after it",), ("not there",), ("all", 3), (1,), ("large", "small")])

    def test_of_several_excepts_the_one_that_names_the_error(self):
        notes = run("""
def f(what):
    try:
        return [lambda: [][1], lambda: {}["a"], lambda: 1 / 0, lambda: [].x, lambda: 1 + "a", lambda: int("a"), lambda: zz][what]()
    except IndexError: return "index"
    except (KeyError, ZeroDivisionError) as e: return e
    except collections.Unknown: return "never"
    except AttributeError: return "part"
    except TypeError: return "type"
    except ValueError: return "value"
    except: return "any"
note([f(n) for n in range(7)])
""")
        self.assertEqual(notes, [
            (["index", "Line 4: there is no “a” in it.", "Line 4: division by zero.", "part", "type", "value", "any"],),
        ])  # fmt: skip
        for text, says in (  # what none of them names goes to the last one, as a single one gets everything
            ("try: x = 1 / 0\nexcept KeyError: note(1)\nexcept IndexError as e: note(e)", "Line 1: division by zero."),
            ("try: x = 1 / 0\nexcept KeyError: note('one')", "one"),
            ("try: x = [][0]\nexcept ArithmeticError: note(1)\nexcept LookupError: note(2)\nexcept: note(3)", 2),
        ):
            with self.subTest(text):
                self.assertEqual(run(text), [(says,)])
        with self.assertRaisesRegex(Trouble, "^Line 2: division by zero"):  # a mistake in one of them is not for the others
            run("try: x = [][0]\nexcept IndexError: y = 1 / 0\nexcept ZeroDivisionError: note(2)")

    def test_a_search_that_remembers_what_is_left(self):
        """Models take a frozenset for that, because a set cannot be a key."""
        notes = run("""
left = frozenset([(1, 2), (3, 4)])
seen = {((0, 0), left)}
less = left - {(1, 2)}
seen.add(((1, 2), less))
note(len(seen), ((1, 2), frozenset([(3, 4)])) in seen, (3, 4) in less, less.issubset(left), sorted(left | {(0, 1)}))
for place in less:
    note(place, bool(less.difference([place])))
""")
        self.assertEqual(notes, [(2, True, True, True, [(0, 1), (1, 2), (3, 4)]), ((3, 4), False)])
        with self.assertRaisesRegex(Trouble, "nested that deeply"):
            run("x = frozenset()\nfor i in range(9): x = frozenset([x])")

    def test_a_search_that_remembers_with_bits(self):
        """That is how a model kept in mind which fruits were eaten, and the way to the last one was refused."""
        notes = run("""
fruits, seen = [(0, 2), (3, 1), (1, 1)], set()
eaten = 0
for spot in [(3, 1), (0, 2), (3, 1)]:
    eaten |= 1 << fruits.index(spot)
    seen.add((spot, eaten))
note(eaten, bin(eaten).count("1"), eaten == (1 << len(fruits)) - 1, [i for i in range(3) if not eaten >> i & 1], ~eaten)
""")
        self.assertEqual(notes, [(3, 2, False, [2], -4)])

    def test_one_after_the_other(self):
        notes = run("""
import itertools, heapq
rest = iter({3: "a", 5: "b", 7: "c"})
note(next(rest), next(rest), list(rest), next(rest, None))
note(list(itertools.chain([1], [2, 3])), list(itertools.pairwise("abc")), heapq.nsmallest(2, [5, 1, 4]), pow(2, 5))
""")
        self.assertEqual(notes, [(3, 5, [7], None), ([1, 2, 3], [("a", "b"), ("b", "c")], [1, 4], 32)])

    def test_a_module_called_like_its_function(self):
        self.assertEqual(run("a = random()\nnote(0 <= a < 1)"), [(True,)])
        for text, name in (("math(2)", "math"), ("b = [1]\nb(2)", "b")):
            with self.assertRaisesRegex(Trouble, f"^Line {text.count(chr(10)) + 1}: {name} is not a function"):
                run(text)

    def test_an_import_that_nothing_uses(self):
        """Models write such lines out of habit. They get nothing from it."""
        self.assertEqual(run("import json, math\nimport os.path\nfrom typing import List\nnote(math.floor(2.5))"), [(2,)])

    def test_random_programs_do_what_python_does(self):
        """The same programs, carried out by Python itself and by the small language."""
        write = Writer(7)
        failed = 0
        for _ in range(250):
            text = write.program()
            python, ours = said(by_python, text), said(by_script, text)
            self.assertEqual(python, ours, text)
            failed += python[-1:] == ["an error"]
        self.assertGreater(failed, 3)  # so the comparison includes programs with a mistake


class WhatItCannotDo(unittest.TestCase):
    def test_there_is_no_way_out_of_it(self):
        def outside():
            """A word of the desk. Its inside is not for the script."""

        for text in (
            "open('x')", "import os\nos", "from os import path\npath()", "import os.path\nos.path", "__import__('os')", "exec('1')", "eval('1')",
            "().__class__", "word.__globals__", "f'{().__class__}'", "'{0.__class__}'.format(1)",
            "str.format('{0.__class__}', 1)", "getattr(1, 'real')", "(1).real", "class A: pass",
            "import math\nmath.__dict__", "def f(): pass\nf.__code__", "[].append.__self__", "globals()",
            "lambda: (yield)", "async def f(): pass", "with word: pass", "@word\ndef f(): pass",
        ):  # fmt: skip
            with self.subTest(text), self.assertRaises(Trouble):
                run(text, word=outside)

    def test_it_cannot_run_or_grow_without_end(self):
        for text in (
            "while True: pass", "while True:\n    try:\n        x = 1 / 0\n    except: pass",
            "def f(): return f()\nf()", "x = [0] * 10**9", "2 ** 9999999", "10 ** 30", "x = 1 << 99", "x = 1 << 10**9",
            "s = 'ab'\nwhile True: s += s", "[i for i in range(20000) for j in range(20000)]",
            "note(f'{1:>999999999}')", "a = []\nwhile True: a.append(a)", "a = [[0] * 3] * 3",
        ):  # fmt: skip
            with self.subTest(text), self.assertRaises(Trouble):
                run(text)

    def test_nothing_in_a_single_step_can_grow_without_end(self):
        """Between two steps it can be stopped. In the middle of one, nobody can."""
        for text in ("deque([1]) * 10 ** 18", "10 ** 18 * deque([1])", "[1] * 10 ** 18", "'a' * 10 ** 18"):
            with self.subTest(text), self.assertRaisesRegex(Trouble, "longer than 20000"):
                run(f"note({text})")
        for change in ("q *= 10 ** 18", "q += q\n" * 20):
            with self.subTest(change), self.assertRaisesRegex(Trouble, "longer than 20000"):
                run(f"q = deque([1])\n{change}")
        far = "note(round(15, -10 ** 18), round(1.5, 10 ** 18), round(2.345, 2), round(1234, ndigits=-2), round(2.5))"
        self.assertEqual(run(far), [(0, 1.5, round(2.345, 2), 1200, 2)])
        self.assertEqual(run("q = deque([0]) * 3\nnote(len(q))"), [(3,)])
        endless = "a = [7]\nfor i in range(60): a = [a, a]\n"  # 60 lists, and a text of them would fill the world
        self.assertEqual(run(endless + "note(len(numbers(a)))"), [(0,)])

    def test_one_that_is_too_deep_is_refused_in_words(self):
        with self.assertRaisesRegex(Trouble, "nested too deeply"):
            Script("x = " + "+".join(["1"] * 7000))

    def test_a_loop_that_waits_for_the_next_picture_may_last(self):
        """look() takes time by itself, so the steps are counted between two looks."""
        looks = 0

        def look() -> bool:
            nonlocal looks
            looks += 1
            script.rest()
            return looks < 60

        script = Script("while look():\n    for i in range(9000): x = i * 2")
        script.run({"look": look}, lambda: False)
        self.assertEqual(looks, 60)

    def test_it_ends_when_the_person_stops_it(self):
        stop = threading.Event()
        threading.Timer(0.05, stop.set).start()
        with self.assertRaises((Over, Trouble)):
            run("while True:\n    for i in range(100): pass", stop.is_set)


class WhatItSays(unittest.TestCase):
    def test_a_mistake_names_its_line(self):
        for text, line, says in (
            ("a = 1\nb = whle", 2, "whle"), ("x = (", 1, ""), ("x = [1, 2]\n\nx[7]", 3, ""),
            ("x = None\nx.y", 2, "nothing was found"), ("a, b = 1, 2, 3", 1, "3 values for 2"), ("a, b, *c = [1]", 1, ""), ("for i in 5: pass", 1, ""),
            ("count = 0\ndef f():\n    count += 1\nf()", 3, "global count"),
        ):  # fmt: skip
            with self.subTest(text), self.assertRaises(Trouble) as trouble:
                run(text)
            self.assertRegex(str(trouble.exception), f"^Line {line}: .*{says}")

    def test_a_mistake_inside_a_word_names_the_line_that_used_it(self):
        def press(key):
            raise ValueError(f"there is no key {key}")

        with self.assertRaisesRegex(Trouble, "^Line 3: there is no key qq"):
            run("a = 1\nfor i in range(3):\n    press('qq')", press=press)

    def test_its_first_comment_is_its_title(self):
        self.assertEqual(Script("# Plays the  fox game\nx = 1").title, "Plays the fox game")
        self.assertEqual(Script("x = 1  # one").title, "")


class Writer:
    """Writes small random programs."""

    def __init__(self, seed: int) -> None:
        self.random = random.Random(seed)

    def program(self) -> str:
        head = (
            "a, b, c = 3, 5, -2\np, q = [4, 1, 7], [2, 2]\ns = 'banana'\nd = {1: 2, 5: 9}\n"
            "def f(x, y=1):\n    total = 0\n    for i in range(3):\n        if x > 3:\n"
            "            return x - y\n        total += x + i * y\n    return total\n"
        )
        return head + self.block(2, 0) + "\nnote(a, b, c, p, q, s, sorted(d.items()))"

    def pick(self, *ways):
        return self.random.choice(ways)()

    def number(self, deep: int) -> str:
        if deep <= 0 or self.random.random() < 0.25:
            return self.random.choice(["a", "b", "c", str(self.random.randint(-4, 9)), "2.5"])
        n, some = (lambda: self.number(deep - 1)), (lambda: self.list(deep - 1))
        return "small({})".format(self.pick(
            lambda: f"{n()} {self.random.choice('+-*')} {n()}", lambda: f"{n()} % {self.random.randint(1, 7)}",
            lambda: f"{n()} // {self.random.randint(1, 5)}", lambda: f"-{n()}", lambda: f"abs({n()})",
            lambda: f"max({some()} + [0])", lambda: f"len({some()})", lambda: f"sum({some()})",
            lambda: f"{n()} if {self.test(deep - 1)} else {n()}", lambda: f"int({n()})",
            lambda: f"p[{self.random.randint(-3, 3)}]", lambda: f"f({n()})", lambda: f"f({n()}, y={n()})",
            lambda: f"d.get({n()}, {n()})", lambda: f"next((v for v in {some()} if v > {n()}), {n()})",
            lambda: f"(lambda z, y=2: z * y)({n()})", lambda: f"s.count('a') + {n()}",
            lambda: f"(int({n()}) {self.random.choice(['&', '|', '^', '>>'])} {self.random.randint(0, 9)})",
            lambda: f"(int({n()}) << {self.random.randint(0, 5)})", lambda: f"~int({n()})",
        ))  # fmt: skip

    def test(self, deep: int) -> str:
        if deep <= 0:
            return self.random.choice(["True", "a > b", "not c"])
        n, t = (lambda: self.number(deep - 1)), (lambda: self.test(deep - 1))
        return self.pick(
            lambda: f"({n()} {self.random.choice(['<', '>', '==', '!=', '<='])} {n()})",
            lambda: f"({t()} {self.random.choice(['and', 'or'])} {t()})", lambda: f"(not {t()})",
            lambda: f"({n()} in {self.list(deep - 1)})", lambda: f"(0 < {n()} < {n()})",
        )  # fmt: skip

    def list(self, deep: int) -> str:
        if deep <= 0 or self.random.random() < 0.2:
            return self.random.choice(["p", "q", "[1, 2, 3]", "[]"])
        n, some = (lambda: self.number(deep - 1)), (lambda: self.list(deep - 1))
        return self.pick(
            lambda: f"[{n()}, {n()}]", lambda: f"[v * 2 for v in {some()} if v % 2 != 1]",
            lambda: f"({some()} + {some()})[:20]", lambda: f"sorted({some()}, key=lambda v: -v)",
            lambda: f"list(range({self.random.randint(0, 6)}))", lambda: f"{some()}[::-1]",
            lambda: f"[i * v for i, v in enumerate({some()})]", lambda: f"[*{some()}, {n()}][:20]",
            lambda: f"[v + w for v, w in zip({some()}, {some()})]", lambda: f"sorted(set({some()}))",
            lambda: f"sorted(frozenset({some()}) - set({some()}))",
        )  # fmt: skip

    def block(self, deep: int, level: int, loop: bool = False) -> str:
        space, lines = "    " * level, []
        inner = lambda loop=loop: self.block(deep - 1, level + 1, loop)  # noqa: E731
        name = lambda: self.random.choice("abc")  # noqa: E731
        for _ in range(self.random.randint(1, 4)):
            ways = [
                lambda: f"{name()} = {self.number(3)}", lambda: f"{name()} += {self.number(2)}",
                lambda: f"{self.random.choice('pq')} = {self.list(3)}", lambda: f"p.append({self.number(2)})",
                lambda: f"d[{self.number(2)}] = {self.number(2)}", lambda: f"a, *q, b = [*{self.list(2)}, 1]",
                lambda: f"a, b = {self.number(2)}, {self.number(2)}",
                lambda: f"s = (s + 'xa')[:{self.random.randint(0, 9)}].upper()",
                lambda: f"note({self.number(3)}, {self.list(2)}, f'{{{self.number(2)}:.2f}}|{{s}}')",
            ]  # fmt: skip
            if deep:
                ways += [
                    lambda: f"if {self.test(2)}:\n{inner()}\n{space}else:\n{inner()}",
                    lambda: f"for {name()} in {self.list(2)}[:5]:\n{inner(True)}",
                    lambda: f"n{level} = 0\n{space}while n{level} < 4:\n{space}    n{level} += 1\n{inner(True)}",
                    lambda: f"try:\n{inner()}\n{space}except Exception:\n{inner()}",
                    lambda: f"for {name()} in {self.list(2)}[:5]:\n{inner(True)}\n{space}else:\n{inner()}",
                    lambda: f"try:\n{inner()}\n{space}except IndexError:\n{inner()}\n{space}except (KeyError, ZeroDivisionError):\n{inner()}"
                    f"\n{space}except Exception:\n{inner()}",
                ]
            if loop:
                ways.append(lambda: f"if {self.test(1)}: {self.random.choice(['break', 'continue'])}")
            lines.append(space + self.pick(*ways))
        return "\n".join(lines)


def small(value):
    """Random numbers that are multiplied in a loop would soon fill the memory of Python."""
    return value % 1000 if abs(value) > 1000 else value


def by_python(text: str, note) -> None:
    exec(compile(text, "random", "exec"), {"note": note, "small": small})


def by_script(text: str, note) -> None:
    Script(text).run({"note": note, "small": small}, lambda: False)


def said(carry_out, text: str) -> list:
    """Its notes, as far as it came."""
    notes: list = []
    try:
        carry_out(text, lambda *values: notes.append(plain(values)))
    except (Trouble, Exception):
        notes.append("an error")
    return notes


def plain(value):
    if isinstance(value, (list, tuple)):
        return [plain(part) for part in value]
    return f"{value:.9g}" if isinstance(value, float) else value


class Afterwards(unittest.TestCase):
    """What an AI is told about a script that has ended."""

    def end(self, text: str) -> Script:
        (script := Script(text)).run({"look": lambda: True})
        return script

    def test_the_line_that_ended_it(self):
        for text, line in (
            ("while look():\n    break", 2), ("while look():\n    for i in [1, 2]: break\n    if i: break", 3),
            ("n = 0\nwhile n < 3:\n    n += 1\n    for i in [1, 2]: break", 0), ("for i in [1]: pass", 0),
            ("def f():\n    while True:\n        return 1\nf()", 0),
        ):  # fmt: skip
            with self.subTest(text):
                self.assertEqual(self.end(text).broke, line)

    def test_what_its_names_stand_for(self):
        script = self.end("""
import math
MAP, SPEED, seen, both = [[1, 0], [0, 1]], -2, [], 1
WALL = "#7048e8"
way = []
far = {"left": 3}
def f(): return 1
both = 2
way.append((1, 2.50))
""")
        self.assertEqual(script.values(), {"MAP": [[1, 0], [0, 1]], "SPEED": -2, "seen": [], "both": 2, "way": [(1, 2.5)]})
        self.assertEqual(briefly(list(range(50))), "50 of them, [0, 1, 2, 3, ...]")
        self.assertEqual(briefly([1.50, "a" * 90])[:12], "[1.5, 'aaaaa")
        self.assertLess(len(briefly(["a" * 90] * 90)), 300)


class ItsBeginning(unittest.TestCase):
    def test_one_that_only_defines_begins_with_what_nothing_calls(self):
        text = '"""Notes."""\nimport math\nMOST = 2\ndef helper(x): note(x)\ndef go(times=MOST):\n    helper(times)'
        self.assertEqual(run(text), [(2,)])
        self.assertEqual((Script(text).begun, Script(text).unused), ("go", []))
        self.assertEqual(run(text + "\ngo(3)"), [(3,)])
        self.assertEqual(run("def go(n=2):\n    note(n)\n    if n: go(n - 1)"), [(2,), (1,), (0,)], "it calls itself")

    def test_the_line_that_python_files_end_with(self):
        self.assertEqual(run('def main():\n    note(1)\nif __name__ == "__main__":\n    main()'), [(1,)])

    def test_where_it_should_begin_is_not_guessed(self):
        for text, says in (
            ("def a(): pass\ndef b(): pass", r"Line 2: nothing calls a\(\) or b\(\), so nothing would happen"),
            ("def a(x): pass", r"nothing calls a\(\)"), ("def a(*, x): pass", r"nothing calls a\(\)"),
        ):  # fmt: skip
            with self.subTest(text), self.assertRaisesRegex(Trouble, says):
                Script(text)

    def test_one_that_does_something_is_left_alone(self):
        text = "note(1)\ndef more():\n    note(2)"
        self.assertEqual((run(text), Script(text).unused, Script(text).begun), ([(1,)], ["more"], ""))


class Names(unittest.TestCase):
    def test_a_name_that_nothing_makes_is_found_before_it_runs(self):
        for text, line in (("x = 1\nif x > 5:\n    x = foo", 3), ("def f(a): return a + b\nf(1)", 1), ("[y for y in z]", 1)):
            with self.subTest(text), self.assertRaisesRegex(Trouble, f"Line {line}: “\\w+” is not known here.*: look press"):
                Script(text).check(["look", "press"])

    def test_every_way_to_make_a_name_counts(self):
        Script("""
import math as m, heapq
from collections import deque as d
def f(a, *, b=2): return a + b + m.pi
for i, (j, *k) in []: print(i, j, k)
if (n := len(d([1]))) and look(): total = n
try: heapq.heappush([], total)
except ValueError as why: print(why)
key = lambda v, w=1: v * w + sum(q for q in [1])
f(key(1), b=max([1]))
""").check(["look", "print"])


if __name__ == "__main__":
    unittest.main()
