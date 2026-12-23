# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The small language in Rust does what the one in Python does: the same programs through both, everything compared.

    cargo build --release -p lightsuit-script --example said
    python tests/compare_script.py [programs of each kind] [seed] [programs, words, values, random or damaged]

Compared are the notes, the messages with their lines, how many steps were left, what the names stand for in the end,
and what is known about a script before it runs. The programs are those of the tests and the documentation, every word
with every mix of values, values that change while they are used, random programs, and programs that were damaged at
random.

Sets keep the order in which things came in Rust, and have none in Python. So they get the same order here. When both
stop at the same mistake in the same line after the same steps, but name it in other words, that is counted by itself.
"""

from __future__ import annotations

import collections
import functools
import itertools
import operator
import os
import random
import re
import subprocess
import sys
import textwrap
import unittest
import warnings
from pathlib import Path

from locked_in import built, lock_in

ROOT = Path(__file__).resolve().parents[1]
WORDS = ["note", "print", "small", "look", "thing", "fail", "end", "spots", "echo"]

lock_in()  # as nothing in the Python version stops some of these programs from filling the memory
sys.path[:0] = [str(ROOT / "src"), str(ROOT / "tests")]
warnings.simplefilter("ignore")

from lightsuit import script as language  # noqa: E402
from lightsuit.script import Module, Over, Record, Script, Trouble, briefly, in_words  # noqa: E402

# --- sets that keep their order ----------------------------------------------------------------------------


class Ordered:
    def __init__(self, values=()) -> None:
        self.order = dict.fromkeys(values)
        if isinstance(self, set):
            set.__init__(self, self.order)

    def __iter__(self):
        return iter(self.order)

    def _with(self, other, keep) -> Ordered:
        return type(self)(keep(self.order, other)) if isinstance(other, set | frozenset) else NotImplemented

    def __or__(self, other):
        return self._with(other, lambda a, b: [*a, *b])

    def __and__(self, other):
        return self._with(other, lambda a, b: [x for x in a if x in b])

    def __sub__(self, other):
        return self._with(other, lambda a, b: [x for x in a if x not in b])

    def __xor__(self, other):
        return self._with(other, lambda a, b: [*(x for x in a if x not in b), *(x for x in b if x not in a)])

    def union(self, *others):
        return functools.reduce(operator.or_, others, self.copy())

    def intersection(self, *others):
        return functools.reduce(operator.and_, others, self.copy())

    def difference(self, *others):
        return functools.reduce(operator.sub, others, self.copy())

    def symmetric_difference(self, other):
        return self ^ other

    def copy(self):
        return type(self)(self.order)

    def add(self, value) -> None:
        set.add(self, value)
        self.order.setdefault(value)

    def discard(self, value) -> None:
        set.discard(self, value)
        self.order.pop(value, None)

    def remove(self, value) -> None:
        set.remove(self, value)
        del self.order[value]

    def pop(self):
        if not self.order:
            raise KeyError("pop from an empty set")
        self.remove(last := next(reversed(self.order)))
        return last

    def clear(self) -> None:
        set.clear(self)
        self.order.clear()

    def update(self, *others) -> None:
        for value in itertools.chain(*others):
            self.add(value)


# With the names of Python's own ones, as they come up in messages.
_Set = type("set", (Ordered, set), {"__module__": "builtins", "__hash__": None})
_Frozen = type("frozenset", (Ordered, frozenset), {"__module__": "builtins"})
language._set = language.WORDS["set"] = lambda values=(): _Set(map(language._key, language._values(values)))
language._frozen = language.WORDS["frozenset"] = lambda values=(): _Frozen(language._set(values))
for own, usual in ((_Set, set), (_Frozen, frozenset)):
    language._METHODS[own] = {
        name: language._by_keys(getattr(own, name)) if name in f"{language._ALGEBRA} update".split()
        else language._by_key(getattr(own, name)) if name in ("add", "discard", "remove") else getattr(own, name)
        for name in language._METHODS[usual]
    }  # fmt: skip

# These are shown shorter in Rust: a Counter as a dict, and whatever can be called by its name.
for kind in ("Counter", "defaultdict"):
    setattr(language._Short, f"repr_{kind}", language._Short.repr_dict)
for kind in (type(compile), type(lambda: 0), type(type)):
    setattr(language._Short, f"repr_{kind.__name__}", lambda self, what, level: "<a word>")

# --- one program through both ----------------------------------------------------------------------------


class Spot(Record):
    parts = frozenset(("x", "y", "width", "color"))

    def __init__(self, x: float, y: float, color="#ff0000") -> None:
        self.x, self.y, self.width, self.color = float(x), float(y), 20, color

    def __repr__(self) -> str:
        return f"<{self.color} at {self.x:g},{self.y:g}>"


def shown(value) -> str:
    return f"{in_words(value)} ~ {briefly(value)}"


def shown_texts(texts: list[str]) -> list[str]:
    """Without those that can be the form of a number: in Python, the g of f"{x:g}" counts as a text."""
    return sorted(text.replace("\n", " ") for text in texts if not text or not language._FORMAT.fullmatch(text))


def by_python(source: str) -> str:
    try:
        script = Script(source)
    except Trouble as no:
        return f"!! {no}"
    except RecursionError:
        return "!! The script is nested too deeply."
    texts = shown_texts(script.texts)
    names = sorted(script.names & set(WORDS))
    out = [
        f"title: {script.title}", f"texts: {'|'.join(texts)}", f"names: {','.join(names)}; functions: {','.join(sorted(script.functions))}",
        f"unused: {','.join(script.unused)}; begun: {script.begun}",
    ]  # fmt: skip
    try:
        script.check([*WORDS, "width", "memory"])
        out.append("check: fine")
    except Trouble as no:
        out.append(f"check: {no}")
    looks = itertools.count(1)

    class World:
        def note(self, *values):
            out.append("note: " + " | ".join(map(shown, values)))

        print = note

        def small(self, value):
            return value % 1000 if abs(value) > 1000 else value

        def look(self, *most):
            script.rest()
            if (many := next(looks)) > 40:
                raise Over("the time is up")
            return many <= 5

        def thing(self, x, y, color="#ff0000"):
            return Spot(x, y, color)

        def spots(self, *which, **how):
            return [Spot(n * 37 % 100, n * 53 % 70, "#00ff00") for n in range(12)]

        def fail(self, text="no reason"):
            raise ValueError(text)

        def end(self, why=""):
            raise Over(in_words(why))

        def echo(self, value=None):
            return value

    world = World()
    words = {name: getattr(world, name) for name in WORDS} | {"width": 300, "memory": {}}
    try:
        script.run(words | {"time": Module(time=world.look, sleep=world.echo)})
        out.append("end: done")
    except Trouble as no:
        out.append(f"end: {no}")
    except Over as why:
        out.append(f"over: {why}")
    out.append(f"broke: {script.broke}; left: {script._left}")
    out.append("values: " + "; ".join(f"{name} = {shown(value)}" for name, value in script.values().items()))
    return "\n".join(out)


def by_rust(sources: list[str]) -> list[str]:
    program = built("lightsuit-script", "examples/said.exe")
    done = subprocess.run([program], input="\0".join(sources).encode("utf-8", "replace"), capture_output=True)
    if done.returncode:
        raise SystemExit(f"It ended with {done.returncode}: {done.stderr.decode(errors='replace')[-2000:]}")
    return done.stdout.decode("utf-8").split("\0")[:-1]


SHOWN_OTHERWISE = [(re.compile(pattern), other) for pattern, other in (
    (r"<\w+ \w+>", "<a word>"),
    (r"<list_iterator object at 0x\w+>", "<iterator>"),
    (r"(too many times\.\nbroke: \d+; left: )\d+", r"\1"),  # Rust lets it go deeper
)]  # fmt: skip
MISTAKE = re.compile(r"(Line \d+): .*?[.?](?=$| ~ |['\"])", re.M)


def plain(said: str) -> str:
    said = re.sub("^texts: (.*)$", lambda m: f"texts: {'|'.join(shown_texts(m[1].split('|')))}", said, count=1, flags=re.M)
    said = "\n".join(line[:50_000] for line in said.split("\n"))  # Rust stops at 100,000 letters
    for pattern, other in SHOWN_OTHERWISE:
        said = pattern.sub(other, said)
    return said


def compare(name: str, sources: list[str], show: int = 6) -> int:
    sources = [s.replace("\0", "") for s in sources]
    kinds: dict[tuple, list] = collections.defaultdict(list)
    fine = refused = other_line = other_words = 0
    for source, rust in zip(sources, by_rust(sources), strict=True):
        python, rust = plain(by_python(source)), plain(rust)
        fine += "end: done" in python
        if python.startswith("!! ") and rust.startswith("!! "):  # both refuse it, and each says why in its own words
            refused += 1
            other_line += python.split(":")[0] != rust.split(":")[0]
        elif MISTAKE.sub(r"\1", python) == MISTAKE.sub(r"\1", rust):
            other_words += python != rust
        else:
            first = next((str(p), str(r)) for p, r in itertools.zip_longest(python.split("\n"), rust.split("\n")) if p != r)
            there = max(len(os.path.commonprefix(first)) - 40, 0)  # just before they part
            kinds[tuple(re.sub(r"\d+", "N", line[there : there + 90]) for line in first)].append((source, *(line[there:] for line in first)))
    different = sum(map(len, kinds.values()))
    print(f"{name}: {len(sources)} programs, {fine} without a mistake, {different} different.", end=" ")
    print(f"{other_words} name a mistake in other words. Both refuse {refused}, {other_line} of them for another line.", flush=True)
    for them in sorted(kinds.values(), key=len, reverse=True)[:show]:
        source, python, rust = min(them, key=lambda one: len(one[0]))
        print(f"\n  {len(them)} like this:\n    Python  {python[:250]}\n    Rust    {rust[:250]}")
        print("    " + source[-700:].replace("\n", "\n    "), flush=True)
    return different


# --- the programs ----------------------------------------------------------------------------------------------


def of_the_tests() -> list[str]:
    """Every program that the tests and the documentation hold, by listening while the tests run."""
    seen: dict[str, None] = {}
    usual = Script.__init__

    def listen(self, source: str) -> None:
        seen.setdefault(source)
        usual(self, source)

    import test_program
    import test_script

    Script.__init__ = listen
    try:
        with open(os.devnull, "w") as nowhere:
            for module in (test_script, test_program):
                unittest.TextTestRunner(nowhere, verbosity=0).run(unittest.defaultTestLoader.loadTestsFromModule(module))
    finally:
        Script.__init__ = usual
    for file in ROOT.glob("docs/*.md"):
        for source in re.findall(r"```python\n(.*?)```", file.read_text(encoding="utf-8"), re.S):
            seen.setdefault(source)
    # Without a screen, looking for things would have to be left out. Here it is only a name that is not known.
    return [source for source in seen if not re.search(r"\brandom|\bshuffle|\bchoice|\brandint", source)]


SAMPLES = ["None", "True", "3", "-1", "2.5", "'ab'", "''", "[1, 2]", "[]", "(1, 2)", "{1: 2}", "{1, 2}", "range(3)", "f",
           "deque([1])", "[[1], [2]]", "['a', 'b']", "thing(1, 2)", "float('nan')", "10 ** 18", "-0.0", "'1,200 é'", "(1, 'a', 2.5)"]  # fmt: skip
HEAD = "from collections import deque, Counter, defaultdict\nimport heapq, itertools, collections, math\ndef f(v): return v\n"
HOLDERS = {"str": ["'banana'", "' Ab é1\\n'"], "list": ["[3, 1, 2, 1]"], "tuple": ["(3, 1)"], "dict": ["{1: 2, 'a': 3}"],
           "set": ["{1, 2}"], "frozenset": ["frozenset([1, 2])"], "deque": ["deque([1, 2])"], "Counter": ["Counter('aab')"],
           "defaultdict": ["defaultdict(int, {5: 6})"]}  # fmt: skip
SIGNS = "+ - * / // % ** & | ^ << >> == != < <= > >= in is and or".split() + ["not in", "is not"]


def of_words(pick: random.Random, count: int) -> list[str]:
    """Every word and everything that a value can do, with one, two and three values."""
    words = [name for name, value in language.WORDS.items() if callable(value) and name != "random"]
    words += [f"{m}.{n}" for m in ("math", "heapq", "itertools", "collections") for n in language.WORDS[m]
              if callable(language.WORDS[m][n])]  # fmt: skip
    for kind, methods in language._METHODS.items():
        words += [f"x.{name}|{holder}" for name in methods for holder in HOLDERS[kind.__name__]]
    words.remove("numbers")  # which would find some in the address of a def

    def call(word: str, *given: str) -> str:
        word, _, holder = word.partition("|")
        return (f"x = {holder}\n" if holder else "") + f"y = {given[0] if given else 0}\nnote({word}({', '.join(('y', *given[1:]) if given else ())}))\nnote(y)"

    all_ = [call(word) for word in words] + [call(word, one) for word in words for one in SAMPLES]
    all_ += [call(word, *pick.choices(SAMPLES, k=many)) for word in words for many in (2, 2, 2, 2, 3, 3)]
    for a, b in itertools.product(SAMPLES, repeat=2):
        all_ += [f"note({a} {sign} {b})" for sign in SIGNS if a != b or "is" not in sign]  # two equal numbers may be the same one
        all_ += [f"x = {a}\nnote(x[{b}])", f"x = {a}\nx[{b}] = 5\nnote(x)", f"x = {a}\ndel x[{b}]\nnote(x)", f"x = {a}\nx[1] = {b}\nnote(x)"]
        all_ += [f"x = {a}\nx += {b}\nnote(x)", f"a, *b = {a}\nnote(a, b)", f"for i in {a}: note(i, {b})"]
    for a in SAMPLES:
        all_ += [f"note({sign}{a})" for sign in ("-", "+", "~", "not ")]
        all_ += [f"note({a}.x)", f"note({a}.pop())", f"{a}(1)", f"note({{{a}: 1}}, {{{a}}})", f"a, b = {a}\nnote(a, b)", f"note([*{a}], (*{a}, 1))"]
        all_ += [f"x = {a}\nnote(x[{cut}])" for cut in ("1:", ":1", "::-1", "::2", "-1:", "5:2", ":-1:", "None:None", "'a':", "::0", "1.5:", "1, 2")]
        all_ += [f"x = {a}\nx[{cut}] = [7, 8]\nnote(x)" for cut in ("1:", ":1", "::-1", "::2", "5:", "0:0")]
        all_ += [f"x = {a}\ndel x[{cut}]\nnote(x)" for cut in ("1:", ":1", "::-1", "::2", "5:")]
    numbers = ["0", "7", "-7", "1234567", "2.5", "-2.5", "0.1 + 0.2", "1e20", "1e-7", "123456.789", "float('inf')", "float('nan')", "'ab'", "'é' * 3",
               "True", "None", "[1]", "-0.0", "10 ** 18", "99.995", "0.5", "1.5", "1e15", "1e16", "100.0", "1000000.0"]  # fmt: skip
    signs = ("", "<", "^", ">"), ("", "+"), ("", "0"), ("", "1", "9", "12"), ("", ","), ("", ".0", ".2", ".6"), ("", *"dfgsx%")
    for _ in range(len(all_) // 4):
        a, form = pick.choice(numbers), "".join(map(pick.choice, signs))
        all_.append(f'note(f"{{{a}:{form}}}|{{{a}}}")')
    return [HEAD + text for text in (all_ if len(all_) <= count else pick.sample(all_, count))]


ERRORS = "IndexError KeyError ZeroDivisionError OverflowError NameError AttributeError RecursionError TypeError ValueError Exception".split()


def of_mistakes(pick: random.Random, count: int) -> list[str]:
    """What each mistake is called, for a script that has several "except"."""
    excepts = "".join(f"\nexcept {kind}: note('{kind}')" for kind in ERRORS)
    return [f"{HEAD}try:\n{textwrap.indent(text.removeprefix(HEAD), '    ')}{excepts}" for text in of_words(pick, count)]


CHANGES = ["q.pop()", "q.append(8)", "q.sort()", "q.clear()", "d.pop('a')", "d.update({'c': 9})", "d['b'].append(1)", "s.add(9)", "s.clear()", "t.popleft()",
           "up()", "(n := 40)", "(q := [0, 9])", "small(1.0)", "1 / 0", "q[77]"]  # fmt: skip
SEEN = ["q", "d", "s", "t", "n", "d['b']", "q[0]", "len(q)", "q[:2]", "g(q)", "str(q)"]
SHAPES = """
f'{%s} {%s} {%s}' | [%s, %s, %s] | (%s, %s, %s) | {'x': %s, 'y': %s, 'z': %s} | g(%s, %s, %s) | g(%s, %s, c=%s) | g(%s, c=%s, b=%s) | {1: %s, 1: %s, 2: %s}
[str(%s) + str(%s), %s] | [%s == %s, %s] | [%s, *[%s], %s] | g(*[%s, %s], %s) | [%s if %s else 0, %s] | [%s and %s, %s] | [%s or %s, %s] | [%s, %s][::-1] + [%s]
""".strip().replace("\n", " | ").split(" | ")
LOOPS = """
for x in q: AND | for x in list(d): AND | for x in t: AND | for x in d: AND | for x in s: AND | for i, x in enumerate(q): AND | for x in reversed(q): AND | for x, y in zip(q, t): AND
for x, y in d.items(): AND | out = [[x, %s] for x in q] | out = {x: str(%s) for x in t} | out = list(map(lambda z: [z, str(%s)], q)) | q += [%s, 1] | n += len(str(%s)) | q[1:2] = [%s, 5]
q[small(%s and 0)] = 7 | q[len(d) - 2] += len(str(%s)) | q.insert(len(q), %s) | q.extend([%s, 1]) | d.setdefault('z', %s) | del q[len(str(%s)) - 1] | s |= {str(%s)}
""".strip().replace("AND", "out.append(str(x)); %s; look()").replace("\n", " | ").split(" | ")


def of_values(pick: random.Random, count: int) -> list[str]:
    """Something changes a value while the expression or the loop around it still uses it."""
    head = "q = [3, 1, 2]\nd = {'a': 1, 'b': [5, 6]}\ns = {4, 5}\nt = deque([7, 8, 9])\nn = 5\nout = []\ndef g(a, b=2, c=3): return f'{a}|{b}|{c}'\n"
    head += "def up():\n    global n\n    n += 1\n    return n\n"
    all_ = [loop % change for loop in LOOPS for change in CHANGES]
    for shape, change, seen in itertools.product(SHAPES, CHANGES, SEEN):
        all_ += [f"out = {shape % some}" for some in ((change, seen, change), (seen, change, seen), (change, change, seen))]
    return [HEAD + head + text + "\nnote(out, q, d, s, t, n)" for text in (all_ if len(all_) <= count else pick.sample(all_, count))]


class Writer:
    """Writes random programs that use everything the language has, mostly in a way that works."""

    def __init__(self, pick: random.Random) -> None:
        self.random, self.depth = pick, 0

    def pick(self, *ways):
        return self.random.choice(ways)()

    def one_of(self, *texts: str) -> str:
        return self.random.choice(texts)

    def program(self) -> str:
        self.functions = []
        head = (
            "import math, heapq, itertools\nfrom collections import deque, Counter, defaultdict\n"
            "a, b, c = 3, 5, -2\np, q = [4, 1, 7], [2, 2]\ns, t = 'banana', 'Ab, c é'\nd = {1: 2, 5: 9, 'k': [1]}\n"
            "u, v = {3, 1, 2}, frozenset([(1, 2), (0, 5)])\nw = deque([1, 2, 3])\nn = defaultdict(list)\nm = [[0] * 3 for _ in range(3)]\n"
        )
        lines = [head] + [self.function(i) for i in range(self.random.randint(0, 3))]
        lines.append(self.block(3, 0))
        if self.random.random() < 0.8:
            lines.append("note(a, b, c, p, q, s, t, d, u, v, w, n, m)")
        return "\n".join(lines)

    def function(self, i: int) -> str:
        name = f"f{i}"
        params = self.one_of("x", "x, y=1", "x, y=b, *, z=2", "x=3", "x, y=[]")
        body = self.block(2, 1, in_def=True)
        inner = "    def g(k): return k + x if k else x\n    g(1)\n" if self.random.random() < 0.3 else ""
        shared = "    global a, c\n" if self.random.random() < 0.3 else ""
        self.functions.append(name)
        return f"def {name}({params}):\n{shared}{inner}{body}\n    return {self.value(2)}"

    # numbers, texts, lists and other values

    def number(self, deep: int) -> str:
        if deep <= 0 or self.random.random() < 0.25:
            return self.one_of("a", "b", "c", str(self.random.randint(-4, 9)), "2.5", "len(p)", "0", "True", "len(s)")
        n, some, text = (lambda: self.number(deep - 1)), (lambda: self.list(deep - 1)), (lambda: self.text(deep - 1))
        call = self.random.choice(self.functions) if self.functions and self.depth < 1 else "abs"
        return "small({})".format(self.pick(
            lambda: f"{n()} {self.one_of(*'+-*')} {n()}", lambda: f"{n()} % {n()}", lambda: f"{n()} // {n()}", lambda: f"{n()} / {n()}",
            lambda: f"-{n()}", lambda: f"abs({n()})", lambda: f"max({some()} + [0])", lambda: f"min({n()}, {n()}, key=lambda z: -z)",
            lambda: f"len({some()})", lambda: f"sum({some()})", lambda: f"{n()} if {self.test(deep - 1)} else {n()}", lambda: f"int({n()})",
            lambda: f"p[{self.random.randint(-4, 4)}]", lambda: f"{call}({n()})", lambda: f"round({n()}, {self.random.randint(-1, 3)})",
            lambda: f"d.get({n()}, {n()})", lambda: f"next((v for v in {some()} if v > {n()}), {n()})", lambda: f"(lambda z, y=2: z * y)({n()})",
            lambda: f"{text()}.count({self.one_of(repr('a'), repr(''), 't[0]')})", lambda: f"(int({n()}) {self.one_of('&', '|', '^', '>>')} {self.random.randint(0, 9)})",
            lambda: f"(int({n()}) << {self.random.randint(0, 5)})", lambda: f"~int({n()})", lambda: f"math.{self.one_of('sqrt', 'floor', 'ceil', 'sin')}({n()})",
            lambda: f"math.hypot({n()}, {n()})", lambda: f"distance(({n()}, {n()}), (a, b))", lambda: f"{text()}.find('a')", lambda: f"m[{n()}][{n()}]",
            lambda: f"int({text()})", lambda: f"ord({text()}[0])", lambda: f"sum(1 for z in {some()} if z)", lambda: f"w[{self.random.randint(-3, 3)}]",
            lambda: f"Counter({some()}).most_common(1)[0][1]", lambda: f"{n()} ** {self.random.randint(0, 3)}", lambda: f"divmod({n()}, {n()})[1]",
            lambda: f"spots()[{self.random.randint(0, 12)}].{self.one_of('x', 'y', 'width', 'color', 'size')}",
        ))  # fmt: skip

    def text(self, deep: int) -> str:
        if deep <= 0 or self.random.random() < 0.3:
            return self.one_of("s", "t", "'x1'", "''", '"it\'s"')
        n, some, text = (lambda: self.number(deep - 1)), (lambda: self.list(deep - 1)), (lambda: self.text(deep - 1))
        return self.pick(
            lambda: f"str({n()})", lambda: f"({text()} + {text()})[:20]", lambda: f"{text()}.{self.one_of('upper', 'lower', 'strip', 'title')}()",
            lambda: f"{text()}[{self.cut()}]", lambda: f"' '.join(str(z) for z in {some()})[:40]", lambda: f"str({self.value(deep - 1)})[:60]",
            lambda: f"f'{{{n()}:{self.one_of('.2f', '05d', '>6', '+.1f', 'g', '')}}}{{{text()}}}'", lambda: f"{text()}.replace('a', {text()})[:30]",
            lambda: f"max({text()}, {text()})", lambda: f"{text()} * {self.random.randint(-1, 3)}",
        )  # fmt: skip

    def cut(self) -> str:
        end = lambda: self.one_of("", "", str(self.random.randint(-3, 5)), "a")  # noqa: E731
        return f"{end()}:{end()}" + self.one_of("", "", ":2", ":-1", ":")

    def test(self, deep: int) -> str:
        if deep <= 0:
            return self.one_of("True", "a > b", "not c", "p", "s")
        n, t = (lambda: self.number(deep - 1)), (lambda: self.test(deep - 1))
        return self.pick(
            lambda: f"({n()} {self.one_of('<', '>', '==', '!=', '<=')} {n()})", lambda: f"({n()} {self.one_of('is', 'is not')} {self.one_of('None', 'True', 'a')})", lambda: f"({t()} {self.one_of('and', 'or')} {t()})",
            lambda: f"(not {t()})", lambda: f"({n()} {self.one_of('in', 'not in')} {self.list(deep - 1)})", lambda: f"(0 < {n()} < {n()})",
            lambda: f"({self.text(deep - 1)} in {self.text(deep - 1)})", lambda: f"({self.place(deep - 1)} in {self.one_of('u', 'v', 'd', 'w')})",
            lambda: f"any(z > {n()} for z in {self.list(deep - 1)})", lambda: f"all({self.list(deep - 1)})", lambda: f"({self.value(deep - 1)} == {self.value(deep - 1)})",
        )  # fmt: skip

    def list(self, deep: int) -> str:
        if deep <= 0 or self.random.random() < 0.2:
            return self.one_of("p", "q", "[1, 2, 3]", "[]", "list(u)", "list(w)")
        n, some = (lambda: self.number(deep - 1)), (lambda: self.list(deep - 1))
        return self.pick(
            lambda: f"[{n()}, {n()}]", lambda: f"[z * 2 for z in {some()} if z % 2 != 1]", lambda: f"({some()} + {some()})[:20]",
            lambda: f"sorted({some()}, key=lambda z: {self.one_of('-z', 'z % 3', '(z % 2, z)', 'str(z)')})", lambda: f"sorted({some()}, reverse=True)",
            lambda: f"list(range({self.random.randint(-3, 9)}, {self.random.randint(-3, 9)}, {self.random.choice([1, 2, -1, 3])}))",
            lambda: f"{some()}[{self.cut()}]", lambda: f"[i * z for i, z in enumerate({some()})]", lambda: f"[*{some()}, {n()}][:20]",
            lambda: f"[z + k for z, k in zip({some()}, {some()})]", lambda: f"sorted(set({some()}))", lambda: f"list({self.set(deep - 1)})[:9]",
            lambda: f"[z for r in m for z in r if z < {n()}]", lambda: f"list(map(lambda z: z - 1, {some()}))", lambda: f"filter(None, {some()})",
            lambda: f"heapq.nsmallest(2, {some()})", lambda: f"list(d.{self.one_of('keys', 'values')}())[:2]", lambda: f"numbers({self.text(deep - 1)})",
            lambda: f"reversed({some()})", lambda: f"[k := {n()}, k]", lambda: f"list(itertools.chain({some()}, {some()}))[:9]",
        )  # fmt: skip

    def place(self, deep: int) -> str:
        return f"({self.number(deep)}, {self.number(deep)})"

    def error(self) -> str:
        return self.one_of(*ERRORS, "(IndexError, KeyError)", "LookupError", "ArithmeticError", "errors.Nothing", "(TypeError, zz)")

    def set(self, deep: int) -> str:
        if deep <= 0:
            return self.one_of("u", "v", "{1, 2}", "set()", "{(1, 2), (0, 1)}", "{'a', 'b', 'c'}")
        some = lambda: self.set(deep - 1)  # noqa: E731
        return self.pick(
            lambda: f"({some()} {self.one_of('|', '&', '-', '^')} {some()})", lambda: f"set({self.list(deep - 1)})", lambda: f"{{z % 4 for z in {self.list(deep - 1)}}}",
            lambda: f"{some()}.union({self.list(deep - 1)})", lambda: f"frozenset({some()})", lambda: f"{{(x, y) for x in range({self.random.randint(0, 6)}) for y in range(3)}}",
            lambda: f"{some()}.difference({self.list(deep - 1)}, {some()})", lambda: f"set({self.text(deep - 1)})",
        )  # fmt: skip

    def value(self, deep: int) -> str:
        return self.pick(
            lambda: self.number(deep), lambda: self.text(deep), lambda: self.list(deep), lambda: self.set(deep), lambda: self.place(deep),
            lambda: self.one_of("d", "m", "w", "n", "None", "spots()[1]", "Counter(s)", "(a,)", "d.get('zz')", "range(4)"), lambda: self.test(deep),
            lambda: f"{{z: z * 2 for z in {self.list(deep - 1)}}}", lambda: f"tuple({self.list(deep - 1)})", lambda: f"[{self.value(deep - 1) if deep > 0 else 1}, a]",
        )  # fmt: skip

    # statements

    def block(self, deep: int, level: int, loop: bool = False, in_def: bool = False) -> str:
        space, lines = "    " * level, []
        inner = lambda loop=loop: self.block(deep - 1, level + 1, loop, in_def)  # noqa: E731
        name = lambda: self.one_of(*"abc")  # noqa: E731
        for _ in range(self.random.randint(1, 4)):
            ways = [
                lambda: f"{name()} = {self.number(3)}", lambda: f"{name()} {self.one_of('+=', '-=', '*=', '//=', '%=')} {self.number(2)}",
                lambda: f"{self.one_of('p', 'q')} = {self.list(3)}", lambda: f"p.{self.one_of('append', 'remove', 'extend')}({self.number(2)})",
                lambda: f"q.{self.one_of('sort()', 'reverse()', 'pop()', 'insert(1, a)', 'pop(0)', 'clear()')}", lambda: f"d[{self.value(1)}] = {self.value(2)}",
                lambda: f"a, *q, b = [*{self.list(2)}, 1]", lambda: f"a, b = {self.number(2)}, {self.number(2)}", lambda: f"s = {self.text(3)}",
                lambda: f"note({self.value(3)}, {self.value(2)})", lambda: f"note(f'{{{self.number(2)}:.2f}}|{{{self.value(2)}}}')",
                lambda: f"n[{self.number(1)}].append({self.number(1)})", lambda: f"m[{self.random.randint(-1, 3)}][{self.random.randint(0, 2)}] = {self.number(2)}",
                lambda: f"u.{self.one_of('add', 'discard', 'remove')}({self.one_of('a', '(a, b)', '2', 's')})", lambda: f"w.{self.one_of('append(a)', 'popleft()', 'pop()', 'appendleft(s)', 'extend(q)')}",
                lambda: f"heapq.heappush(q, {self.number(1)})", lambda: f"u {self.one_of('|=', '-=', '&=')} {self.set(2)}", lambda: f"del {self.one_of('d', 'p', 'w', 'm')}[{self.number(1)}]",
                lambda: f"d.{self.one_of('setdefault', 'pop')}({self.value(1)}{self.one_of('', ', 1')})", lambda: f"d.update({self.value(1)})", lambda: f"v = v {self.one_of('|', '-')} {self.set(1)}",
                lambda: f"{self.one_of('fail(s)', 'a = zz', 'note(d.nothing)', 'look()', 'x, y = spots()[0]; note(x, y)', 'k = lambda z: z + a; note(k(1))')}",
            ]  # fmt: skip
            if deep:
                ways += [
                    lambda: f"if {self.test(2)}:\n{inner()}\n{space}elif {self.test(1)}:\n{inner()}\n{space}else:\n{inner()}",
                    lambda: f"if {self.test(2)}:\n{inner()}", lambda: f"for {name()} in {self.list(2)}[:5]:\n{inner(True)}",
                    lambda: f"for i, (x, y) in enumerate([{self.place(1)}, {self.place(1)}]):\n{inner(True)}", lambda: f"for z in {self.value(2)}:\n{inner(True)}",
                    lambda: f"n{level} = 0\n{space}while n{level} < 4:\n{space}    n{level} += 1\n{inner(True)}", lambda: f"while look():\n{inner(True)}",
                    lambda: f"for {name()} in {self.list(2)}[:5]:\n{inner(True)}\n{space}else:\n{inner()}", lambda: f"while look():\n{inner(True)}\n{space}else:\n{inner()}",
                    lambda: f"try:\n{inner()}\n{space}except {self.error()}:\n{inner()}\n{space}except {self.error()} as e:\n{inner()}\n{space}{self.one_of('', 'finally:', 'except:')}",
                    lambda: f"try:\n{inner()}\n{space}except Exception{self.one_of('', ' as e')}:\n{inner()}\n{space}{self.one_of('', 'finally:', 'else:')}",
                    lambda: f"try:\n{inner()}\n{space}finally:\n{inner()}", lambda: f"try:\n{inner()}\n{space}except: note('no')\n{space}else:\n{inner()}\n{space}finally:\n{inner()}",
                ]  # fmt: skip
            if loop:
                ways += [lambda: f"if {self.test(1)}: {self.one_of('break', 'continue')}"] * 2
            if in_def:
                ways.append(lambda: f"if {self.test(1)}: return {self.value(1)}")
            line = self.pick(*ways)
            if line.endswith(("finally:", "else:", "except:")):
                line += f"\n{inner()}"
            lines.append(space + line)
        return "\n".join(lines)


PIECES = [part.strip("\n") + "\n" for part in '''
# plays a game
def catch(x, y=1, *, near=30) -> int:
    """Doc."""
    global score, best
    if not (0 <= x < width) or y is None: return
    score += 1
---
for i, (a, *b) in enumerate(spots("#ff0000", inside=[0, 0, 9, 9])):
    if a.x > 3 and b: break
    elif a == "x": continue
    else: pass
note(f"none {i:>3} {a!r} {b=}")
---
while look():
    try:
        hold("left" if to < x else "right")
    except (ValueError, KeyError) as why:
        print(why)
    finally: release()
---
m = {(x, y): v for x, row in enumerate(grid) for y, v in enumerate(row) if v != 0}
s = {1, 2, *other}; t = {}; u = {"a": 1, **more}
z = [i ** 2 // 3 % 4 for i in range(10) if i & 1 | 2 ^ 3 << 1 >> 2]
---
from collections import deque, Counter as C
from a import (b, c as d,)
import math, heapq as h
import os.path
---
f = lambda a, b=2, *c, d, **e: a if b else -c[1:2, ::3]
g = lambda: (yield)
x = y = z[0] = w.a = (1, 2.5e3, 0x1F, 1_000, None, True, ...)
---
(n := len(a)); del a[0], b[1:2]; assert x, "no"
x: int = 5
a, *b = b, *a
print(*args, sep="", **kw)
---
class A(B, metaclass=C):
    x = 1
    def f(self): return self.x
---
with open("x") as f, g as (h, i): pass
raise ValueError("x") from None
---
async def f():
    async for x in y: await z
    async with a: pass
    return [x async for x in y]
---
@decorated(1)
def f(a, /, b, *c): nonlocal d
---
a = f'{x + 1:{width}.2f} {{}} {f"{y}"}' "b" r'\\d' """long
text"""
b = x[1:, ...] @ y
c = not a in b is not c
---
if a:
    if b:
        c
    d
elif e:
    pass
'''.split("\n---\n")]
SCRAPS = "( ) [ ] { } : , ; . = == != := + - * ** / // % @ | & ^ ~ < > <= >= -> += ... ! ? $ \\ ' \" ''' # if else elif for in while def lambda " \
    "return not and or is None True import from as try except finally with class yield await async global del pass break print match case type x y f 1 2.5 " \
    "0 07 1a f\" }} {{ f'{x}' é “ € \x01".split() + ["\n", "\n    ", "\n  ", "    ", " ", "\t", "\n\t"]  # fmt: skip


def damaged(pick: random.Random, count: int, whole: list[str]) -> list[str]:
    """Programs from which something was taken away, or into which something came that does not belong there."""

    def damage(text: str) -> str:
        for _ in range(pick.choice((1, 1, 1, 2, 3))):
            spots = [m.span() for m in re.finditer(r"\w+|\s+|[^\w\s]", text)] or [(0, 0)]
            (a, b), (c, d), kind = pick.choice(spots), pick.choice(spots), pick.random()
            text = (
                text[:a] + text[b:] if kind < 0.3
                else text[:a] + pick.choice(SCRAPS) + text[a if kind < 0.55 else b :] if kind < 0.7
                else text[:b] + text[a:] if kind < 0.8
                else text[:a] + text[c:d] + text[b:] if kind < 0.9
                else text[: pick.randrange(len(text) + 1)]
            )  # fmt: skip
        return text

    short = [text for text in whole if len(text) < 900]
    from_pieces = lambda: "".join(pick.sample(PIECES, pick.choice((1, 1, 2))))  # noqa: E731
    return [damage(pick.choice(short) if pick.random() < 0.4 else from_pieces()) for _ in range(count)]


def main() -> None:
    count, seed = int([*sys.argv, 20_000][1]), int([*sys.argv, 0, 0][2])
    pick, whole, different = random.Random(seed), of_the_tests(), 0
    write = Writer(pick)
    for name, make in {
        "Programs of the tests and the documentation": lambda: whole,
        "Words with all kinds of values": lambda: of_words(pick, count),
        "Mistakes by their names": lambda: of_mistakes(pick, count),
        "Values that change meanwhile": lambda: of_values(pick, count),
        "Random programs": lambda: [write.program() for _ in range(count)],
        "Damaged programs": lambda: damaged(pick, count, whole),
    }.items():
        if len(sys.argv) < 4 or name.lower().startswith(sys.argv[3]):
            different += compare(name, make())
    print("\nBoth do the same." if not different else f"\n{different} differences.")
    sys.exit(bool(different))


if __name__ == "__main__":
    main()
