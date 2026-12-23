# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""A small language for the reflexes that an AI writes itself. It reads like Python, which they all know.

It is not run as Python. Every word is carried out by a function below, and there is no word for a
file, the internet, another window or anything inside Lightsuit. What does not exist cannot be
reached, whatever the text says. A script cannot run away either: it has only so many steps until
it has to look at the screen again, and nothing in it grows without end.
"""

from __future__ import annotations

import ast
import builtins
import contextlib
import difflib
import heapq
import itertools
import math
import operator
import random
import re
import reprlib
import sys
from collections import Counter, defaultdict, deque
from collections.abc import Callable, Iterable
from typing import Any, ClassVar

LONGEST = 16_000  # characters in a script
STEPS = 400_000  # between two looks at the screen
MOST = 20_000  # things in a list, or letters in a text
LARGEST = 10**18
DEEPEST = 12_000  # calls inside each other, of which one in a script takes several

Frame = dict[Any, Any]  # names and their values
Run = Callable[[Frame], Any]
_AROUND = 0  # under this, which no name can be, a frame keeps the one around it
_BREAK, _CONTINUE = object(), object()


class Trouble(Exception):
    """What is wrong with a script, and where, in words for the AI that wrote it."""

    def __init__(self, line: int, text: str, kind: type = Exception) -> None:
        super().__init__(f"Line {line}: {text}" if line else text)
        self.kind = kind  # of error, as an "except" can name it


class Endless(Trouble):
    """It would never end, so it gets no chance to deal with that itself."""


class Over(Exception):
    """The script has to end, although nothing is wrong with it."""


class _Return:
    def __init__(self, value: Any) -> None:
        self.value = value


class Module(dict):
    """A few functions behind a name, such as math.sqrt."""


class Record:
    """A thing that a script can ask for its parts, such as spot.x, but only for these."""

    __slots__ = ()
    parts: ClassVar[frozenset[str]] = frozenset()


def in_words(value: Any) -> str:
    """Any value as a short text."""
    if isinstance(value, str):
        return value
    if isinstance(value, float):
        return f"{value:.6g}"
    if value is None or isinstance(value, int):
        return str(value)
    return _SHORT.repr(value)


class _Short(reprlib.Repr):
    """A list with numbers as short as they would be alone."""

    def repr_float(self, value: float, _level: int) -> str:
        return in_words(value)


_SHORT = _Short(
    maxlevel=4, maxstring=300, maxother=300, maxlist=60, maxtuple=60, maxdict=60, maxset=60, maxdeque=60
)
_BRIEF = _Short(maxlevel=3, maxstring=60, maxother=90, maxlist=4, maxtuple=6, maxdict=8, maxset=4, maxdeque=4)


def briefly(value: Any) -> str:
    """Enough of a value to see what is wrong with it."""
    many = isinstance(value, (list, tuple, set, frozenset, deque, dict)) and len(value) > 8
    return f"{len(value)} of them, {_BRIEF.repr(value)}" if many else _BRIEF.repr(value)


# --- values that stay small ------------------------------------------------------------------


def _fit(value: Any) -> Any:
    if isinstance(value, int):
        if abs(value) > LARGEST:
            raise ValueError("that number is too large")
    elif isinstance(value, (str, list, tuple, dict, set, frozenset, deque)) and len(value) > MOST:
        raise ValueError(f"that has become longer than {MOST}")
    return value


def _times(a: Any, b: Any) -> Any:
    for long, often in ((a, b), (b, a)):
        if isinstance(long, (str, list, tuple, deque)) and isinstance(often, int):
            if len(long) * often > MOST:
                raise ValueError(f"that would be longer than {MOST}")
            if any(isinstance(one, (list, dict, set, deque)) for one in itertools.islice(long, 1)):
                raise ValueError("that would be one list many times. Write [[0] * 8 for _ in range(8)]")
    return _fit(a * b)


def _power(a: Any, b: Any) -> Any:
    if abs(b) > 100:
        raise ValueError("that power is too large")
    return _fit(a**b)


def _shift(a: Any, b: Any) -> Any:
    if b > 100:
        raise ValueError("that number is too large")
    return _fit(a << b)


def _round(number: Any, ndigits: int | None = None) -> Any:
    """With millions of digits, Python would be busy for years. No number has more than 400."""
    return round(number) if ndigits is None else round(number, max(-400, min(ndigits, 400)))


def _rest(a: Any, b: Any) -> Any:
    if isinstance(a, str):
        raise TypeError('% does not fill in texts here. Write f"{x}"')
    return a % b


def _key(value: Any, deep: int = 4) -> Any:
    """What a dict or a set can hold on to. Python itself would crash on endless nesting."""
    if isinstance(value, (tuple, frozenset)):
        if not deep:
            raise TypeError("a key cannot be nested that deeply")
        for part in value:
            if isinstance(part, (tuple, frozenset)):
                _key(part, deep - 1)
    return value


def _set(values: Iterable = ()) -> set:
    return {_key(value) for value in _values(values)}


def _frozen(values: Iterable = ()) -> frozenset:
    """A set that can be a key itself. Whoever searches for a way through a game asks for it."""
    return frozenset(_set(values))


def _dict(*pairs: Any, **more: Any) -> dict:
    them = pairs[0].items() if pairs and isinstance(pairs[0], dict) else pairs[0] if pairs else ()
    return {_key(key): value for key, value in them} | more


def _sum(values: Iterable, start: float = 0) -> Any:
    return sum(values, start + 0)  # which no list survives, so nothing grows here


def _replace(text: str, old: str, new: str) -> str:
    if len(text) + text.count(old) * len(new) > MOST:
        raise ValueError(f"that would be longer than {MOST}")
    return text.replace(old, new)


def _all_of(them: Callable) -> Callable:
    """What itertools gives one by one, as a list, or an error when there is too much of it."""

    def run(*values: Any, **how: Any) -> list:
        found, room = [], 10 * MOST
        for one in them(*values, **how):
            found.append(one)
            if (room := room - (len(one) if isinstance(one, tuple) else 1)) < 0 or len(found) > MOST:
                raise ValueError("those would be too many")
        return found

    return run


def numbers(text: str) -> list[float]:
    """The numbers in a text, such as 1200 in "Score: 1,200"."""
    text = in_words(text) if isinstance(text, (list, tuple, dict, set, frozenset, deque)) else str(text)
    found = re.findall(r"-?\d+(?:\.\d+)?", re.sub(r"(?<=\d)[, ](?=\d{3}(?!\d))", "", text))
    return [float(n) if "." in n else int(n) for n in found]


def _range(*numbers: int) -> range:
    if len(them := range(*numbers)) > MOST:
        raise ValueError(f"a range can have {MOST} numbers here")
    return them


def _next(values: Iterable, *otherwise: Any) -> Any:
    for value in values:
        return value
    if otherwise:
        return otherwise[0]
    raise ValueError("there is nothing in it. Give next() a second value for that case")


def _join(between: str, parts: Iterable[str]) -> str:
    parts = list(parts)
    if sum(map(len, parts)) + len(between) * len(parts) > MOST:
        raise ValueError(f"that would be longer than {MOST}")
    return between.join(parts)


def place(thing: Any) -> tuple[float, float]:
    """The x and y of a thing, or of a pair of numbers."""
    return (thing.x, thing.y) if isinstance(thing, Record) else (thing[0], thing[1])


def distance(a: Any, b: Any) -> float:
    return math.dist(place(a), place(b))


MATH = {
    name: getattr(math, name)
    for name in "sqrt hypot atan2 atan sin cos tan degrees radians floor ceil dist pi inf log exp".split()
}
CHANCE = {name: getattr(random, name) for name in "random choice randint randrange sample uniform shuffle".split()}
QUEUES = {name: getattr(heapq, name) for name in "heappush heappop heapify nsmallest nlargest".split()}
CHOICES = {
    name: _all_of(getattr(itertools, name)) for name in "product permutations combinations chain pairwise".split()
}
BOXES = {"deque": deque, "Counter": lambda values=(): Counter(map(_key, values)), "defaultdict": defaultdict}

WORDS: dict[str, Any] = {
    "abs": abs, "all": all, "any": any, "bin": bin, "bool": bool, "chr": chr, "dict": _dict, "divmod": divmod,
    "enumerate": lambda values, start=0: list(enumerate(values, start)), "float": float,
    "int": int, "iter": lambda values: iter(list(values)), "len": len, "list": list,
    "map": lambda what, *values: list(map(what, *values)), "pow": _power,
    "filter": lambda what, values: [v for v in values if (what(v) if what else v)],
    "max": max, "min": min, "next": _next, "ord": ord, "range": _range,
    "reversed": lambda v: list(v)[::-1], "round": _round, "set": _set, "frozenset": _frozen, "sorted": sorted,
    "str": in_words, "sum": _sum, "tuple": tuple, "zip": lambda *values: list(zip(*values)),
    "deque": deque, "distance": distance, "numbers": numbers,
    **{name: value for name, value in MATH.items() if name not in {"log", "exp", "dist"}},
    "math": Module(MATH), "random": Module(CHANCE), "heapq": Module(QUEUES),
    "itertools": Module(CHOICES), "collections": Module(BOXES), "time": Module(), "__name__": "__main__",
}  # fmt: skip


def _named(kind: type, names: str, **own: Callable) -> dict[str, Callable]:
    return {name: getattr(kind, name) for name in names.split()} | own


def _by_key(action: Callable) -> Callable:
    return lambda holder, key, *more: action(holder, _key(key), *more)


def _by_keys(action: Callable) -> Callable:
    return lambda holder, *others: action(holder, *map(_set, others))


_OF_DICTS = _named(
    dict, "clear copy", get=_by_key(dict.get), pop=_by_key(dict.pop), setdefault=_by_key(dict.setdefault),
    update=lambda d, *more, **named: d.update(_dict(*more, **named)),
    items=lambda d: list(d.items()), keys=lambda d: list(d), values=lambda d: list(d.values()),
)  # fmt: skip
_ALGEBRA = "difference intersection isdisjoint issubset issuperset symmetric_difference union"
_METHODS: dict[type, dict[str, Callable]] = {
    str: _named(
        str, "count endswith find index isalnum isalpha isdigit isspace lower lstrip partition rfind rstrip "
        "split splitlines startswith strip title upper", join=_join, replace=_replace,
    ),
    list: _named(list, "append clear copy count extend index insert pop remove reverse sort"),
    tuple: _named(tuple, "count index"),
    dict: _OF_DICTS,
    defaultdict: _OF_DICTS,
    Counter: _OF_DICTS | {"most_common": Counter.most_common},
    set: _named(set, "clear copy pop")
    | {name: _by_key(getattr(set, name)) for name in "add discard remove".split()}
    | {name: _by_keys(getattr(set, name)) for name in f"{_ALGEBRA} update".split()},
    frozenset: _named(frozenset, "copy")
    | {name: _by_keys(getattr(frozenset, name)) for name in _ALGEBRA.split()},
    deque: _named(deque, "append appendleft clear extend pop popleft"),
}  # fmt: skip

_TWO = {
    ast.Add: lambda a, b: _fit(a + b), ast.Sub: operator.sub, ast.Mult: _times,
    ast.Div: operator.truediv, ast.FloorDiv: operator.floordiv, ast.Mod: _rest, ast.Pow: _power,
    ast.BitAnd: operator.and_, ast.BitOr: operator.or_, ast.BitXor: operator.xor,
    ast.LShift: _shift, ast.RShift: operator.rshift,
}  # fmt: skip


def _in(value: Any, them: Any) -> bool:
    return (_key(value) if isinstance(them, (dict, set, frozenset)) else value) in them


_COMPARE = {
    ast.Eq: operator.eq, ast.NotEq: operator.ne, ast.Lt: operator.lt, ast.LtE: operator.le,
    ast.Gt: operator.gt, ast.GtE: operator.ge, ast.Is: operator.is_, ast.IsNot: operator.is_not,
    ast.In: _in, ast.NotIn: lambda a, b: not _in(a, b),
}  # fmt: skip
_ONE = {ast.Not: operator.not_, ast.USub: operator.neg, ast.UAdd: operator.pos, ast.Invert: operator.invert}
_FORMAT = re.compile(r"[<>^]?\+?0?\d{0,2},?(\.\d)?[dfgsx%]?")


_APART = set("split replace strip lstrip rstrip startswith endswith".split())


def _mere_words(everything: list[ast.AST]) -> set[int]:
    """The texts that can only be there to put others together, to take them apart or to be read, such as ": "."""
    found: list[ast.AST] = []
    joined: list[ast.AST] = []
    shown: list[ast.AST] = []
    for n in everything:
        if isinstance(n, ast.JoinedStr):
            joined += n.values
        elif isinstance(n, ast.BinOp) and isinstance(n.op, ast.Add):
            joined += [n.left, n.right]
        elif isinstance(n, ast.Call) and isinstance(n.func, ast.Name) and n.func.id in {"note", "print", "stop"}:
            shown += n.args
        elif isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute):
            joined.append(n.func.value)
            found += n.args if n.func.attr in _APART else []
    while shown:  # but a call inside it can press something: note(press("up"))
        found.append(part := shown.pop())
        shown += () if isinstance(part, ast.Call) else ast.iter_child_nodes(part)
    # A letter that is joined to others may well be a key: path + "w" remembers a way.
    found += [n for n in joined if isinstance(n, ast.Constant) and not str(n.value).isalnum()]
    return {id(n) for n in found}


def _beginning(tree: ast.Module, names: list[ast.Name]) -> tuple[list[str], str]:
    """The functions that nothing calls, and the one that it has to begin with.

    Many models put everything into def run() and leave it at that, as if somebody else would call
    it. When a script does nothing but define, that is what it means, so the call is added here.
    """
    own = {part.name: part for part in tree.body if isinstance(part, ast.FunctionDef)}
    unused = []
    for name, part in own.items():
        inside = {id(n) for n in ast.walk(part)}  # one that calls only itself is not called
        if not any(n.id == name and isinstance(n.ctx, ast.Load) and id(n) not in inside for n in names):
            unused.append(name)
    defines = ast.FunctionDef, ast.Import, ast.ImportFrom, ast.Assign, ast.AnnAssign, ast.Pass
    if not unused or not all(
        isinstance(part, defines) or isinstance(part, ast.Expr) and isinstance(part.value, ast.Constant)
        for part in tree.body
    ):  # fmt: skip
        return unused, ""
    ready = [
        name for name in unused
        if len((takes := own[name].args).args) == len(takes.defaults) and None not in takes.kw_defaults
    ]  # fmt: skip
    if len(ready) != 1:
        calls = " or ".join(f"{name}()" for name in ready or unused)
        raise Trouble(own[unused[-1]].lineno, f"nothing calls {calls}, so nothing would happen. Do it in the last line.")
    call = ast.Expr(ast.Call(ast.Name(ready[0], ast.Load()), [], []))
    tree.body.append(ast.fix_missing_locations(ast.copy_location(call, own[ready[0]])))
    return [], ready[0]


class Script:
    """A script that has been read and understood. What it can see and do comes with run()."""

    def __init__(self, source: str) -> None:
        if len(source) > LONGEST:
            raise Trouble(0, f"The script is longer than {LONGEST} characters.")
        try:
            tree = ast.parse(source)
        except (SyntaxError, ValueError) as no:
            text = getattr(no, "msg", "") or str(no)
            raise Trouble(getattr(no, "lineno", 0) or 0, text.rstrip(".") + ".")
        except (RecursionError, MemoryError):
            raise Trouble(0, "The script is nested too deeply.")
        first = source.lstrip().partition("\n")[0]
        self.title = " ".join(first.strip("# ").split()) if first.startswith("#") else ""
        everything = list(ast.walk(tree))
        mere = _mere_words(everything)
        texts = (n.value for n in everything if isinstance(n, ast.Constant) and id(n) not in mere)
        self.texts = [t for t in texts if isinstance(t, str)]  # those that can stand for something, such as a key
        names = [n for n in everything if isinstance(n, ast.Name)]
        self.names = {n.id for n in names}
        kinds = [n.type for n in everything if isinstance(n, ast.ExceptHandler) and n.type]  # of errors: all are caught
        unread = {id(n) for kind in kinds for n in ast.walk(kind)}
        self._read = sorted((n.lineno, n.id) for n in names if isinstance(n.ctx, ast.Load) and id(n) not in unread)
        self._own = {n.id for n in names if not isinstance(n.ctx, ast.Load)}
        for n in everything:
            if isinstance(n, (ast.FunctionDef, ast.ExceptHandler)):
                self._own.add(n.name)
            elif isinstance(n, ast.arg):
                self._own.add(n.arg)
            elif isinstance(n, ast.alias):
                self._own.add(n.asname or n.name)
        made = Counter(n.id for n in names if not isinstance(n.ctx, ast.Load))
        self._given: dict[str, Any] = {}  # what the script itself says and never changes
        for part in tree.body:
            if isinstance(part, ast.Assign) and isinstance(name := part.targets[0], ast.Name) and made[name.id] == 1:
                with contextlib.suppress(ValueError, TypeError, SyntaxError, MemoryError, RecursionError):
                    self._given[name.id] = ast.literal_eval(part.value)
        self.functions = {n.name for n in everything if isinstance(n, ast.FunctionDef)}
        self.unused, self.begun = _beginning(tree, names)
        self.broke = self._at_break = 0  # the line of the break that ended its last loop, if one did
        self._shared: list[set[str]] = []  # what the functions being read have declared as global
        self._left, self._over = STEPS, lambda: False
        self._all: Frame = {}
        try:
            self._body = self._block(tree.body)
        except RecursionError:
            raise Trouble(0, "The script is nested too deeply.") from None

    def check(self, words: Iterable[str]) -> None:
        """Find a name that nothing makes now, and not only when its line is reached."""
        for line, name in self._read:
            if name not in WORDS and name not in words and name not in self._own:
                raise Trouble(line, f"“{name}” is not known here. To see and to act there are: {' '.join(words)}.")

    def run(self, words: dict[str, Any], over: Callable[[], bool] = lambda: False) -> None:
        """Carry it out once, from top to bottom. over() says that it has to end."""
        self._over = over
        self._all = {_AROUND: {**WORDS, **words}}
        self.rest()
        usual = sys.getrecursionlimit()
        sys.setrecursionlimit(max(usual, DEEPEST))
        try:
            self._body(self._all)
        finally:
            sys.setrecursionlimit(usual)

    def values(self) -> dict[str, Any]:
        """What its names stand for now, except for what anyone can read in the script."""
        return {
            name: value for name, value in self._all.items()
            if isinstance(name, str) and not callable(value) and not isinstance(value, Module)
            and not (name in self._given and self._given[name] == value)
        }  # fmt: skip

    def rest(self) -> None:
        """It has looked at the screen or done something, so its steps count from zero again."""
        self._left = STEPS

    def _step(self, line: int) -> None:
        self._left -= 1
        if self._left & 1023 == 0 and self._over():
            raise Over
        if self._left < 0:
            raise Endless(line, "it goes on and on without a look at the screen. Use look() in that loop.")

    # --- statements -------------------------------------------------------------------------

    def _made(self, node: ast.AST) -> Run:
        """What carries out this part of the script."""
        make = getattr(self, "_" + type(node).__name__, None)
        if make is None:
            word = re.sub(r"(?<!^)(?=[A-Z])", " ", type(node).__name__).lower()
            raise Trouble(getattr(node, "lineno", 0), f"there is no “{word}” in this language.")
        return make(node)

    def _block(self, statements: list[ast.stmt]) -> Run:
        parts, step = [(s.lineno, self._made(s)) for s in statements], self._step

        def run(frame: Frame) -> Any:
            line = 0
            try:
                for line, part in parts:
                    step(line)
                    if (signal := part(frame)) is not None:
                        return signal
            except (Trouble, Over):
                raise
            except RecursionError:
                raise Trouble(line, "a function calls itself too many times.", RecursionError)
            except Exception as no:
                raise Trouble(line, _reason(no), type(no)) from None

        return run

    def _Expr(self, node: ast.Expr) -> Run:
        value = self._made(node.value)

        def run(frame: Frame) -> None:
            value(frame)

        return run

    def _Pass(self, node: ast.Pass) -> Run:
        return lambda frame: None

    def _Break(self, node: ast.Break) -> Run:
        def run(frame: Frame) -> Any:
            self._at_break = node.lineno
            return _BREAK

        return run

    def _Continue(self, node: ast.Continue) -> Run:
        return lambda frame: _CONTINUE

    def _Return(self, node: ast.Return) -> Run:
        value = self._made(node.value) if node.value else lambda frame: None
        return lambda frame: _Return(value(frame))

    def _Import(self, node: ast.Import) -> Run:
        names = [(n.asname or n.name, n.name) for n in node.names if self._known(node, n.name, n)]
        return lambda frame: frame.update((a, self._all[_AROUND][n]) for a, n in names)

    def _ImportFrom(self, node: ast.ImportFrom) -> Run:
        names = [(n.asname or n.name, n.name) for n in node.names if self._known(node, node.module or "", n)]

        def run(frame: Frame) -> None:
            module = self._all[_AROUND].get(node.module)
            for a, name in names:
                if name not in module:
                    raise AttributeError(_no_part(module, name))
                frame[a] = module[name]

        return run

    def _known(self, node: ast.AST, module: str, name: ast.alias) -> bool:
        """Whether there is such a module. One that is not there does no harm as long as nothing uses it."""
        there = [name for name, value in WORDS.items() if isinstance(value, Module)]
        if module not in there and (name.asname or name.name).partition(".")[0] in self.names:
            raise Trouble(node.lineno, f"only {', '.join(there)} can be imported here.")
        return module in there

    def _Try(self, node: ast.Try) -> Run:
        body, last = self._block(node.body), self._block(node.finalbody)
        good = self._block(node.orelse)
        # Of several handlers, the first one that names the error gets it, or else the last one. So a single one gets
        # them all, whichever it names: an AI cannot know how Lightsuit calls a mistake.
        rescues = [(_kinds(handler.type), handler.name, self._block(handler.body)) for handler in node.handlers]

        def run(frame: Frame) -> Any:
            try:
                signal = body(frame)
                return good(frame) if signal is None else signal
            except Endless:
                raise
            except Trouble as no:
                if not rescues:
                    raise
                _, name, rescue = next((r for r in rescues if issubclass(no.kind, r[0])), rescues[-1])
                if name:
                    frame[name] = str(no)
                return rescue(frame)
            finally:
                with contextlib.suppress(Over):
                    last(frame)

        return run

    def _Global(self, node: ast.Global) -> Run:
        if self._shared:
            self._shared[-1].update(node.names)
        return lambda frame: None

    def _If(self, node: ast.If) -> Run:
        test, yes, no = self._made(node.test), self._block(node.body), self._block(node.orelse)
        return lambda frame: yes(frame) if test(frame) else no(frame)

    def _While(self, node: ast.While) -> Run:
        test, body, step, line = self._made(node.test), self._block(node.body), self._step, node.lineno
        other = self._block(node.orelse)

        def run(frame: Frame) -> Any:
            while test(frame):
                step(line)
                if (signal := body(frame)) is not None and signal is not _CONTINUE:
                    return self._ended(signal)
            self.broke = 0
            return other(frame)

        return run

    def _ended(self, signal: Any) -> Any:
        """A loop was left early. Only a return goes on to what is around it."""
        self.broke = self._at_break if signal is _BREAK else 0
        return None if signal is _BREAK else signal

    def _For(self, node: ast.For) -> Run:
        store, values, body = self._store(node.target), self._made(node.iter), self._block(node.body)
        other, step, line = self._block(node.orelse), self._step, node.lineno

        def run(frame: Frame) -> Any:
            for value in _values(values(frame)):
                step(line)
                store(frame, value)
                if (signal := body(frame)) is not None and signal is not _CONTINUE:
                    return self._ended(signal)
            self.broke = 0
            return other(frame)

        return run

    def _Assign(self, node: ast.Assign) -> Run:
        value, stores = self._made(node.value), [self._store(t) for t in node.targets]

        def run(frame: Frame) -> None:
            result = value(frame)
            for store in stores:
                store(frame, result)

        return run

    def _AnnAssign(self, node: ast.AnnAssign) -> Run:
        if node.value is None:
            return lambda frame: None
        value, store = self._made(node.value), self._store(node.target)
        return lambda frame: store(frame, value(frame))

    def _AugAssign(self, node: ast.AugAssign) -> Run:
        if type(node.op) not in _TWO:
            raise Trouble(node.lineno, "that sign does not exist here.")
        both, value = _TWO[type(node.op)], self._made(node.value)
        store, old, target = self._store(node.target), self._made(node.target), node.target
        if isinstance(target, ast.Name) and self._shared and target.id not in self._shared[-1]:
            name = target.id

            def run(frame: Frame) -> None:
                if name not in frame:
                    raise ValueError(f"write “global {name}” in the function to change the one outside")
                store(frame, both(frame[name], value(frame)))

            return run
        return lambda frame: store(frame, both(old(frame), value(frame)))

    def _Delete(self, node: ast.Delete) -> Run:
        if not all(isinstance(t, ast.Subscript) for t in node.targets):
            raise Trouble(node.lineno, "del works only on a part of a list or a dict here.")
        parts = [(self._made(t.value), self._made(t.slice)) for t in node.targets]

        def run(frame: Frame) -> None:
            for whole, key in parts:
                del whole(frame)[key(frame)]

        return run

    def _FunctionDef(self, node: ast.FunctionDef) -> Run:
        if node.decorator_list:
            raise Trouble(node.lineno, "there are no decorators in this language.")
        function = self._function(node.name, node.args, node)

        def run(frame: Frame) -> None:
            frame[node.name] = function(frame)

        return run

    def _function(self, name: str, takes: ast.arguments, node: ast.FunctionDef | ast.Lambda) -> Run:
        if takes.vararg or takes.kwarg or takes.posonlyargs:
            raise Trouble(node.lineno, "a function cannot take * or ** here.")
        names = [a.arg for a in takes.args + takes.kwonlyargs]
        last = takes.args[len(takes.args) - len(takes.defaults) :]
        preset = [(a.arg, self._made(d)) for a, d in zip(last, takes.defaults)]
        preset += [(a.arg, self._made(d)) for a, d in zip(takes.kwonlyargs, takes.kw_defaults) if d]
        self._shared.append(set())
        try:
            plain = isinstance(node, ast.Lambda)
            body = self._made(node.body) if plain else self._block(node.body)
        finally:
            self._shared.pop()
        step, line = self._step, node.lineno

        def define(frame: Frame) -> Callable:
            usual = {n: value(frame) for n, value in preset}

            def call(*given: Any, **by_name: Any) -> Any:
                step(line)
                if len(given) > len(names) or by_name.keys() - set(names):
                    raise TypeError(f"{name}() takes {', '.join(names) or 'nothing'}")
                inner = {_AROUND: frame, **usual, **dict(zip(names, given)), **by_name}
                if missing := [n for n in names if n not in inner]:
                    raise TypeError(f"{name}() needs {' and '.join(missing)}")
                result = body(inner)
                if plain:
                    return result
                return result.value if isinstance(result, _Return) else None

            return call

        return define

    def _store(self, target: ast.expr) -> Callable[[Frame, Any], None]:
        """How a value gets into a name, into several, or into a part of a list or dict."""
        if isinstance(target, ast.Name):
            name = target.id
            if self._shared and name in self._shared[-1]:
                return lambda frame, value: self._all.__setitem__(name, value)
            return lambda frame, value: frame.__setitem__(name, value)
        if isinstance(target, (ast.Tuple, ast.List)):
            stars = [i for i, t in enumerate(target.elts) if isinstance(t, ast.Starred)]
            if len(stars) > 1:
                raise Trouble(target.lineno, "only one name can have a star here.")
            stores = [self._store(t.value if isinstance(t, ast.Starred) else t) for t in target.elts]

            def several(frame: Frame, value: Any) -> None:
                values = list(_values(value))
                for i in stars:  # it takes in all that the others leave
                    if (many := len(values) - len(stores) + 1) >= 0:
                        values[i : i + many] = [values[i : i + many]]
                if len(values) != len(stores):
                    raise ValueError(f"there are {len(values)} values for {len(stores)} names")
                for store, one in zip(stores, values):
                    store(frame, one)

            return several
        if isinstance(target, ast.Subscript):
            whole, key = self._made(target.value), self._made(target.slice)

            def part(frame: Frame, value: Any) -> None:
                holder = whole(frame)
                if not isinstance(holder, (list, dict, deque)):
                    raise TypeError("only a list or a dict can be changed like that")
                holder[_key(key(frame))] = value
                _fit(holder)

            return part
        raise Trouble(target.lineno, "a value cannot be put there.")

    # --- expressions ------------------------------------------------------------------------

    def _Constant(self, node: ast.Constant) -> Run:
        value = node.value
        if value is not None and not isinstance(value, (int, float, str)):
            raise Trouble(node.lineno, "that kind of value does not exist here.")
        try:
            _fit(value)
        except ValueError as no:
            raise Trouble(node.lineno, f"{no}.")
        return lambda frame: value

    def _Name(self, node: ast.Name) -> Run:
        name = node.id

        def run(frame: Frame) -> Any:
            here: Frame | None = frame
            while here is not None:
                if name in here:
                    return here[name]
                here = here.get(_AROUND)
            known = [w for w in (*self._all, *self._all[_AROUND]) if isinstance(w, str)]
            near = difflib.get_close_matches(name, known, 1)
            raise NameError(f"“{name}” is not known here" + (f". Did you mean “{near[0]}”?" if near else ""))

        return run

    def _NamedExpr(self, node: ast.NamedExpr) -> Run:
        store, value = self._store(node.target), self._made(node.value)

        def run(frame: Frame) -> Any:
            store(frame, result := value(frame))
            return result

        return run

    def _BinOp(self, node: ast.BinOp) -> Run:
        if type(node.op) not in _TWO:
            raise Trouble(node.lineno, "that sign does not exist here.")
        both, left, right = _TWO[type(node.op)], self._made(node.left), self._made(node.right)
        return lambda frame: both(left(frame), right(frame))

    def _UnaryOp(self, node: ast.UnaryOp) -> Run:
        if type(node.op) not in _ONE:
            raise Trouble(node.lineno, "that sign does not exist here.")
        change, value = _ONE[type(node.op)], self._made(node.operand)
        return lambda frame: change(value(frame))

    def _BoolOp(self, node: ast.BoolOp) -> Run:
        parts, ends = [self._made(v) for v in node.values], isinstance(node.op, ast.Or)

        def run(frame: Frame) -> Any:
            value = None
            for part in parts:
                value = part(frame)
                if bool(value) is ends:
                    break
            return value

        return run

    def _Compare(self, node: ast.Compare) -> Run:
        first = self._made(node.left)
        rest = [(_COMPARE[type(op)], self._made(v)) for op, v in zip(node.ops, node.comparators)]

        def run(frame: Frame) -> bool:
            left = first(frame)
            for holds, value in rest:
                right = value(frame)
                if not holds(left, right):
                    return False
                left = right
            return True

        return run

    def _IfExp(self, node: ast.IfExp) -> Run:
        test, yes, no = self._made(node.test), self._made(node.body), self._made(node.orelse)
        return lambda frame: yes(frame) if test(frame) else no(frame)

    def _Lambda(self, node: ast.Lambda) -> Run:
        return self._function("lambda", node.args, node)

    def _Attribute(self, node: ast.Attribute) -> Run:
        holder, name = self._made(node.value), node.attr

        def run(frame: Frame) -> Any:
            value = holder(frame)
            if isinstance(value, Module) and name in value:
                return value[name]
            if isinstance(value, Record) and name in value.parts:
                return getattr(value, name)
            raise AttributeError(_no_part(value, name))

        return run

    def _Call(self, node: ast.Call) -> Run:
        if any(k.arg is None for k in node.keywords):
            raise Trouble(node.lineno, "** is not possible here.")
        given, named = self._list(node.args), [(k.arg, self._made(k.value)) for k in node.keywords]
        if isinstance(node.func, ast.Attribute):
            holder, name = self._made(node.func.value), node.func.attr

            def method(frame: Frame) -> Any:
                value = holder(frame)
                extra = {n: v(frame) for n, v in named}
                if isinstance(value, Module) and name in value:
                    return _fit(value[name](*given(frame), **extra))
                action = _METHODS.get(type(value), {}).get(name)
                if action is None:
                    raise AttributeError(_no_part(value, name))
                result = action(value, *given(frame), **extra)
                _fit(value)
                return _fit(result)

            return method
        what, called = self._made(node.func), getattr(node.func, "id", "")

        def run(frame: Frame) -> Any:
            action = what(frame)
            if isinstance(action, Module):  # time() for time.time()
                action = action.get(called)
            if not callable(action):
                raise TypeError(f"{called or in_words(action)[:40]} is not a function")
            return _fit(action(*given(frame), **{n: v(frame) for n, v in named}))

        return run

    def _Subscript(self, node: ast.Subscript) -> Run:
        whole, key = self._made(node.value), self._made(node.slice)

        def run(frame: Frame) -> Any:
            holder = whole(frame)
            if not isinstance(holder, (str, list, tuple, dict, deque, range)):
                raise TypeError(f"{in_words(holder)[:40]} has no parts")
            return holder[_key(key(frame))]

        return run

    def _Slice(self, node: ast.Slice) -> Run:
        ends = [self._made(e) if e else lambda frame: None for e in (node.lower, node.upper, node.step)]
        return lambda frame: slice(*(end(frame) for end in ends))

    def _list(self, nodes: list[ast.expr]) -> Callable[[Frame], list[Any]]:
        """Several values, of which some may be lists to be taken apart, as in f(*spot)."""
        parts = [(isinstance(n, ast.Starred), self._made(n.value if isinstance(n, ast.Starred) else n))
                 for n in nodes]  # fmt: skip
        if not any(star for star, _ in parts):
            plain = [part for _, part in parts]
            return lambda frame: [part(frame) for part in plain]
        return lambda frame: _fit(
            [v for star, part in parts for v in (_values(part(frame)) if star else (part(frame),))]
        )

    def _List(self, node: ast.List) -> Run:
        return self._list(node.elts)

    def _Tuple(self, node: ast.Tuple) -> Run:
        them = self._list(node.elts)
        return lambda frame: tuple(them(frame))

    def _Set(self, node: ast.Set) -> Run:
        them = self._list(node.elts)
        return lambda frame: _set(them(frame))

    def _Dict(self, node: ast.Dict) -> Run:
        if None in node.keys:
            raise Trouble(node.lineno, "** is not possible here.")
        pairs = [(self._made(k), self._made(v)) for k, v in zip(node.keys, node.values)]
        return lambda frame: {_key(key(frame)): value(frame) for key, value in pairs}

    def _each(self, node: ast.AST, make: Run) -> Callable[[Frame], list[Any]]:
        """All values of a comprehension."""
        loops = [
            (self._store(p.target), self._made(p.iter), [self._made(i) for i in p.ifs])
            for p in node.generators
        ]
        step, line = self._step, node.lineno

        def run(frame: Frame) -> list[Any]:
            found: list[Any] = []
            inner = {_AROUND: frame}

            def go(depth: int) -> None:
                if depth == len(loops):
                    found.append(make(inner))
                    return
                store, values, tests = loops[depth]
                for value in _values(values(inner)):
                    step(line)
                    store(inner, value)
                    if all(test(inner) for test in tests):
                        go(depth + 1)

            go(0)
            return _fit(found)

        return run

    def _ListComp(self, node: ast.ListComp | ast.GeneratorExp) -> Run:
        return self._each(node, self._made(node.elt))

    _GeneratorExp = _ListComp

    def _SetComp(self, node: ast.SetComp) -> Run:
        each = self._each(node, self._made(node.elt))
        return lambda frame: _set(each(frame))

    def _DictComp(self, node: ast.DictComp) -> Run:
        key, value = self._made(node.key), self._made(node.value)
        each = self._each(node, lambda frame: (key(frame), value(frame)))
        return lambda frame: _dict(each(frame))

    def _JoinedStr(self, node: ast.JoinedStr) -> Run:
        parts = [self._made(v) for v in node.values]
        return lambda frame: _fit("".join(part(frame) for part in parts))

    def _FormattedValue(self, node: ast.FormattedValue) -> Run:
        value, form = self._made(node.value), ""
        if node.format_spec:
            parts = node.format_spec.values
            form = "".join(v.value for v in parts if isinstance(v, ast.Constant))
            if len(parts) > 1 or not _FORMAT.fullmatch(form):
                raise Trouble(node.lineno, "a number cannot be written that way here.")

        def run(frame: Frame) -> str:
            result = value(frame)
            plain = isinstance(result, (int, float, str))
            return format(result, form) if form and plain else in_words(result)

        return run


def _kinds(named: ast.expr | None) -> tuple[type, ...]:
    """The errors that a handler names, as far as Python has them. Without a name, it is for all of them."""
    if named is None:
        return (Exception,)
    found = (getattr(builtins, n.id, None) for n in ast.walk(named) if isinstance(n, ast.Name))
    return tuple(kind for kind in found if isinstance(kind, type) and issubclass(kind, BaseException))


def _values(them: Any) -> Iterable:
    """What a loop goes through: what is in a list now, because the loop may change it."""
    if isinstance(them, (list, set, dict, deque)):
        return list(them)
    if isinstance(them, (tuple, frozenset, str, range)):
        return them
    if isinstance(them, Record):
        return place(them)
    raise TypeError(f"{in_words(them)[:40]} is not a list")


def _no_part(value: Any, name: str) -> str:
    if value is None:
        return f"nothing was found there, so it has no “{name}”"
    kind = "module" if isinstance(value, Module) else type(value).__name__.lower()
    return f"{'an' if kind[0] in 'aeiou' else 'a'} {kind} has no “{name}” here"


def _reason(no: Exception) -> str:
    if isinstance(no, (MemoryError, SystemError)):  # some parts of Python forget to say which error it was
        return "there is not enough memory for that."
    text = in_words(no.args[0]) if no.args else type(no).__name__
    text = f"there is no “{text}” in it" if isinstance(no, KeyError) else text
    return text if text.endswith("?") else text.rstrip(".") + "."
