# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Programs that try to crash, hang or fill up the small language in Rust. None of them may.

    cargo build --release -p lightsuit-script --example said

Each runs in a process of its own, with at most 1 GB of memory. What they say does not matter here, only that the
process ends by itself, in good time and without an error.
"""

import collections
import subprocess
import time
import unittest

from lightsuit.script import _METHODS, WORDS
from locked_in import built, let_go, lock_in

LIMIT_S = 20  # they take far less, but a busy computer is no fault

# The text of a program goes deep, or is long.
TEXTS = {
    "open brackets": "x = " + "(" * 7000 + "1" + ")" * 7000,
    "square brackets": "x = " + "[" * 7000 + "]" * 7000,
    "braces": "x = " + "{1:" * 3500 + "1" + "}" * 3500,
    "only open": "(" * 15000,
    "minus signs": "x = " + "-" * 15000 + "1",
    "nots": "x = " + "not " * 3900 + "1",
    "long sum": "x = " + "+".join(["1"] * 7900),
    "long power": "x = " + "**".join(["1"] * 5000),
    "long and": "x = " + " and ".join(["1"] * 2600),
    "long compare": "x = " + "<".join(["1"] * 7000),
    "many ifs": "x = " + "1 if 0 else " * 1300 + "2",
    "elifs": "x = 5\nif x == 1:\n  y = 1\n" + "elif x == 2:\n  y = 1\n" * 700,
    "elifs up to the limit": "x = 5\nif x == 1:\n  y = 1\n" + "elif x == 2:\n  y = 1\n" * 220,
    "ifs in ifs": "\n".join(" " * i + "if 1:" for i in range(170)) + "\n" + " " * 170 + "x = 1",
    "ifs in ifs up to the limit": "\n".join(" " * i + "if 1:" for i in range(98)) + "\n" + " " * 98 + "x = 1",
    "elses in elses": "\n".join(" " * i + "for x in []: pass\n" + " " * i + "else:" for i in range(97)) + "\n" + " " * 97 + "y = 1",
    "excepts": "try: x = 1 / 0\n" + "except a: x = 1\n" * 900,
    "lambdas": "f = " + "lambda: " * 1900 + "1",
    "lambdas up to the limit": "f = " + "lambda: " * 440 + "1",
    "brackets up to the limit": "x = " + "(" * 198 + "1" + ")" * 198,
    "minus signs up to the limit": "x = " + "-" * 440 + "1",
    "sum up to the limit": "x = " + "+".join(["1"] * 440),
    "calls of calls": "f = lambda: f\nx = f" + "()" * 7900,
    "index chain": "a = []\na.append(a)\nx = a" + "[0]" * 5200,
    "part chain": "x = 1\ny = x" + ".real" * 3000,
    "f-strings in f-strings": "x = " + 'f"{' * 3000 + "1" + '}"' * 3000,
    "comprehensions": "x = " + "[" * 1500 + "1" + " for a in [1]]" * 1100,
    "defs in defs": "\n".join(" " * i + f"def f{i}():" for i in range(120)) + "\n" + " " * 120 + "return 1",
    "assign chain": "x" + " = x" * 100 + " = 1\n" + " = ".join(["x"] * 4000) + " = 1",
    "stars": "x = [" + "*[" * 4000 + "]" * 4000 + "]",
    "brackets as targets": "(" * 4000 + "x" + ",)" * 4000 + " = 1",
    "many lines": "x = 1\n" * 2600,
    "long line": "x = 1;" * 2600,
    "long name": "a" * 15000 + " = 1",
}

# Or it is broken, or not for this language.
BROKEN = {
    "empty": "", "blank": " \n\t\n", "backslash": "x = 1 \\", "open text": "x = 'abc", "open long text": "x = '''abc\n\n",
    "mixed": "if 1:\n\tx = 1\n        y = 2", "bom": "\ufeffx = 1", "form feed": "\x0cx = 1", "vertical": "x = 1\x0b", "nbsp": "x\u00a0= 1",
    "return outside": "return 1", "break outside": "break", "yield": "def f(): yield 1\nf()", "class": "class A: pass", "import os": "import os",
    "dunder": "x = ().__class__", "eval": "eval('1')", "open": "open('a')", "global": "global x\nx = 1", "async": "async def f(): pass",
    "walrus": "while (n := 5) > 9: pass\nnote(n)", "match": "match 1:\n  case 1: note(1)", "star": "a, *b = 1, 2, 3\nnote(b)", "only colon": ":",
    "emoji": "😀 = 1", "words": "naïve = 1\nnote(naïve)", "zero": "x = 1\0", "half an f-string": "x = f'{", "f-string of colons": "x = f'{1:{2:{3:4}}}'",
}  # fmt: skip

# Values inside values, also in circles.
DEEP = {
    "list in list": "x = []\nfor i in range(20000):\n  x = [x]\nfor i in range(20000):\n  x = [x]\nnote(len(x))\nx = 0",
    "print it": "x = []\nfor i in range(20000):\n  x = [x]\nnote(x)",
    "compare deep": "x = []\ny = []\nfor i in range(20000):\n  x = [x]\n  y = [y]\nnote(x == y)",
    "sort deep": "x = []\ny = []\nfor i in range(20000):\n  x = [x]\n  y = [y]\nnote(sorted([x, y]) == 1)",
    "key deep": "x = ()\nfor i in range(20000):\n  x = (x,)\nd = {x: 1}\nnote(d[x])",
    "itself": "a = []\na.append(a)\nb = []\nb.append(b)\nnote(a)\nnote(a == b)\nnote(a < b)\nnote(sorted([a, b]))",
    "dict in itself": "d = {}\nd[1] = d\nnote(d)\nnote(d == {1: d})\nmemory = d",
    "memory holds itself": "memory[1] = memory\nmemory['a'] = [memory, look]\nnote(memory)",
    "circles": "for i in range(20000):\n  a = []\n  a.append(a)\nfor i in range(20000):\n  a = []\n  a.append(a)\nnote('done')",
    "defs that hold themselves": "for i in range(20000):\n  def f():\n    def g(): return f\n    return g\n  f()\nnote('done')",
    "circles of full lists": "for i in range(3000):\n  a = [0] * 20000\n  a.append(a)\nnote('done')",
    "wide keys": "a = (0,) * 20000\nb = (a,) * 20000\nc = (b,) * 20000\nd = {(c,) * 20000: 1}",
    "wide compare": "def wide():\n  a = [0]\n  for i in range(3): a = [a[:] for x in range(200)]\n  return a\nnote(wide() == wide())",
    "the same many times": "a = b = [0]\nfor i in range(4): a, b = [a for x in range(20000)], [b[:] for x in range(20000)]\nnote(a == b)",
}

# Calls inside calls.
CALLS = {
    "calls itself": "def f(): return f()\nf()",
    "calls itself deep": "def f(n): return n and f(n - 1)\nnote(f(3000))\nnote(f(11000))",
    "through sorted": "def f(x): return sorted([1, 2], key=f)\nf(1)",
    "through max": "def f(x): return max([1, 2], key=f)\nf(1)",
    "through map": "def f(x): return list(map(f, [1]))\nf(1)",
    "through defaultdict": "from collections import defaultdict\nd = defaultdict(lambda: d[len(d) + 1.5])\nnote(d[1])",
    "through filter": "def f(x): return list(filter(f, [1]))\nf(1)",
    "through nsmallest": "import heapq\ndef f(x): return heapq.nsmallest(1, [1, 2], key=f)\nf(1)",
    "through a comprehension": "def f(x): return [f(y) for y in [1]]\nf(1)",
    "catches it": "def f():\n  try:\n    f()\n  except:\n    f()\nf()",
    "catches everything": "while True:\n  try:\n    while True: x = 1\n  except: pass",
    "catches in a loop": "n = 0\nwhile True:\n  try:\n    n = n + 1\n    [][5]\n  except: continue",
    "goes on in the end": "def f():\n  try: f()\n  finally: f()\nf()",
}

# What a word works on changes while it does.
MEANWHILE = {
    "sort empties": "a = [3, 1, 2]\na.sort(key=lambda x: a.clear() or 0)\nnote(a)",
    "sort adds": "a = [3, 1, 2]\na.sort(key=lambda x: a.append(1) or 0)\nnote(a)",
    "sorted empties": "a = list(range(100))\nnote(sorted(a, key=lambda x: a.clear() or x))",
    "max empties": "a = list(range(100))\nnote(max(a, key=lambda x: a.clear() or x))",
    "pops while it looks": "a = list(range(100))\nnote([a.pop() for x in a])",
    "adds itself": "a = [1, 2]\na += a\na.extend(a)\na[:] = a\na[1:1] = a\na.extend(x for x in a)\nnote(len(a))",
    "extends while it reads": "a = [1]\nfor x in a: a.append(x)",
    "dict grows": "d = {1: 1}\nfor x in d: d[len(d) + 1] = 1\nnote(len(d))",
    "dict shrinks": "d = {i: i for i in range(100)}\nfor x in d:\n  d.clear()\nnote(d)",
    "dict updates itself": "d = {1: 1}\nd.update(d)\nd |= d\nnote(d)",
    "set with itself": "s = {1, 2}\ns |= s\ns -= s\ns.update(s)\ns ^= s\ns.update({1}, s)\nnote(s, s.union(s))",
    "set grows": "s = {1}\nfor x in s: s.add(len(s) + 1)\nnote(len(s))",
    "deque with itself": "q = deque([1, 2], maxlen=3)\nq.extend(q)\nq.appendleft(q)\nfor x in q: q.append(1)\nnote(len(q))",
    "heap of itself": "import heapq\nh = []\nheapq.heappush(h, 1)\nheapq.heappush(h, h)\nheapq.heappush(h, h)\nnote(h)",
    "default changes the dict": "from collections import defaultdict\nd = defaultdict(lambda: d.clear() or 5)\nd[1] = 2\nnote(d[7])\nnote(d)",
    "get in setdefault": "d = {}\nd.setdefault('a', d)\nd.pop('a')\nnote(d)",
    "deletes what it walks": "a = [1, 2, 3, 4]\nfor x in a: del a[0]\nnote(a)",
    "comprehension empties": "a = [[1, 2], [3]]\nnote([y for x in a for y in x if a.clear() is None])",
    "shuffles itself": "import random\na = [1, 2, 3]\nrandom.shuffle(a, *[])\nnote(len(a))",
    "zip with itself": "a = [1, 2, 3]\nnote([a.clear() for x, y in zip(a, a)])",
    "iterator of itself": "a = iter([1, 2, 3])\nnote(list(zip(a, a, a)))\nnote(next(a, a))",
}

# Numbers, texts and lists of which nobody could hold the result.
LARGE = {
    "sum of a huge range": "note(sum(range(10 ** 18)))",
    "max of a huge range": "note(max(range(10 ** 18)))",
    "list of a huge range": "note(len(list(range(10 ** 18))))",
    "sorted huge range": "note(sorted(range(10 ** 12)))",
    "any of a huge range": "note(any(x < 0 for x in range(10 ** 18)))",
    "all": "note(all(range(1, 10 ** 18)))",
    "in a huge range": "note(0.5 in range(10 ** 18))\nnote('a' in range(10 ** 18))",
    "zip of huge": "note(list(zip(range(10 ** 18), range(10 ** 18))))",
    "zip of many": "a = [0] * 20000\nnote(len(list(zip(*[a for x in a]))))",
    "enumerate": "for i, x in enumerate(range(10 ** 18)): pass",
    "reversed": "note(list(reversed(range(10 ** 18))))",
    "min of map": "note(min(map(abs, range(10 ** 18))))",
    "permutations": "import itertools\nnote(len(list(itertools.permutations(range(12)))))",
    "permutations of many": "import itertools\nnote(len(list(itertools.permutations(range(9), 10 ** 18))))",
    "product": "import itertools\nnote(len(list(itertools.product(range(1000), repeat=6))))",
    "product again and again": "import itertools\nnote(len(itertools.product([1], repeat=10 ** 18)))\nnote(len(itertools.product([], repeat=10 ** 18)))",
    "combinations": "import itertools\nnote(sum(1 for x in itertools.combinations(range(60), 30)))",
    "count": "import itertools\nnote(sum(itertools.count()))",
    "cycle": "import itertools\nnote(list(itertools.cycle([1])))",
    "accumulate": "import itertools\nnote(list(itertools.accumulate(range(10 ** 18))))",
    "sample": "import random\nnote(len(random.sample(range(10 ** 18), 10 ** 9)))",
    "choice": "import random\nnote(random.choice(range(10 ** 18)) >= 0)\nnote(random.randint(-10 ** 18, 10 ** 18) < 10 ** 19)",
    "nsmallest": "import heapq\nnote(heapq.nsmallest(10 ** 18, range(10 ** 18)))",
    "replace": "a = 'a' * 20000\nnote(len(a.replace('a', a)))",
    "replace nothing": "a = 'a' * 20000\nnote(len(a.replace('', a)))",
    "join": "a = 'a' * 20000\nnote(len(a.join([a] * 20000)))",
    "text doubles": "a = 'a'\nwhile True: a = a + a",
    "list doubles": "a = [1]\nwhile True: a = a + a",
    "deque doubles": "a = deque([1])\nwhile True: a = a + a",
    "set doubles": "a = {0}\nwhile True: a = a | {x + len(a) for x in a}",
    "list times": "note(len([0] * 10 ** 12))",
    "text times": "note(len('ab' * 10 ** 12))",
    "deque times": "note(len(deque([1]) * 10 ** 18))",
    "times deque": "x = 10 ** 18\nx *= deque([1])\nnote(len(x))",
    "tuple times": "note(len((1, 2) * 10 ** 18))",
    "bytes in lists": "a = []\nfor i in range(19000): a.append('x' * 19000 + str(i))\nnote(len(a))",
    "power": "note(10 ** 10 ** 10)",
    "float power": "note(10.0 ** 400)",
    "shift": "note(1 << 10 ** 12)",
    "factorial": "import math\nnote(math.factorial(10 ** 9))",
    "comb": "import math\nnote(math.comb(10 ** 9, 5 * 10 ** 8))",
    "digits": "note(int('9' * 15000))",
    "number in the text": "x = " + "9" * 15000,
    "float in the text": "x = 1e999999999\nnote(x)\nnote(int(x))",
    "smallest": "a = -10 ** 18\nnote(a // -1, a % -1, -a, abs(a), a - 10 ** 18)",
    "below the smallest": "a = -10 ** 18\nfor i in range(20): a -= 10 ** 18\nnote(a)",
    "round": "note(round(1.5, 10 ** 18), round(15, -10 ** 18))",
    "wide format": "note(f'{1:>99999999}')",
    "format": "note('{:>99999999}'.format(1))",
    "pad": "note(len('a'.ljust(10 ** 12)))\nnote(len('a'.zfill(10 ** 12)))",
    "slices": "a = [1, 2, 3]\nm = 10 ** 18\nnote(a[m:], a[-m:m:m], a[::-m], a[m::-1], 'abc'[-m:m:m], (1, 2)[::-m])\nnote(a[::0])",
    "slice of a range": "m = 10 ** 18\nnote(range(m)[m - 1], range(m)[::-1][5], len(range(-m, m, 7)))",
    "slices of a range": "r = range(20000)\nfor i in range(100): r = r[::10 ** 18]\nnote(r)",
    "delete slices": "a = list(range(10))\ndel a[::3]\ndel a[5:1]\na[8:2] = [1]\na[::2] = [0] * len(a[::2])\nnote(a)",
    "insert far": "a = []\na.insert(10 ** 18, 1)\na.insert(-10 ** 18, 2)\nnote(a)\na.pop(10 ** 18)",
    "half letters": "note(chr(55296))",
    "no letter": "note(chr(1114112))",
    "letters": "a = 'e\\u0301😀ß'\nnote(a[::-1], a.upper(), a[2], len(a), ord(a[2]), 'ß'.upper() * 3, 'İ'.lower())",
    "not a number": "n = float('nan')\nnote(n == n, sorted([n, 1, n, 0]), {n: 1}, min(n, 1), n in [n], int(float('inf')))",
    "root of less than nothing": "import math\nnote(math.sqrt(-1))",
    "strange signs": "x = '\\x00\\x01\\N{BULLET}'\nnote(x)",
    "split": "note(len(('a ' * 9999).split(' ')))\n'a'.split('')",
    "count nothing": "note(('a' * 20000).count(''), 'a'.find('', 10 ** 18))",
    "sort again and again": "a = list(range(20000, 0, -1))\nwhile True: sorted(a)",
    "look for it again and again": "a = [[x] for x in range(20000)]\nwhile True: [1.5] in a",
}


# Something that is made many times over, or grows without end.
GROWING = {
    f"{name} times": f"x = {what}\nnote(len(x {sign}))"
    for name, what, sign in (
        ("deque", "deque([1])", "* 10 ** 18"),
        ("deque right", "deque([1])", "* 1 + 10 ** 18 * deque([1])"),
        ("deque empty", "deque()", "* 10 ** 18"),
        ("tuple", "(1,)", "* 10 ** 18"),
        ("range", "range(5)", "* 10 ** 18"),
        ("counter", "Counter('ab')", "* 10 ** 18"),
        ("set", "{1}", "* 10 ** 18"),
        ("bytes", "b'a'", "* 10 ** 18"),
        ("dict", "{1: 1}", "* 10 ** 18"),
        ("nothing", "''", "* 10 ** 18"),
        ("bool", "[1]", "* True"),
    )
} | {
    "deque itself": "q = deque([1])\nq *= 10 ** 18\nnote(len(q))",
    "list itself": "q = [1]\nq *= 10 ** 18\nnote(len(q))",
    "text itself": "q = 'a'\nq *= 10 ** 18\nnote(len(q))",
    "deque doubles": "q = deque([1])\nwhile True: q += q",
    "deque doubles itself": "q = deque([1])\nwhile True: q.extend(q)",
    "deque of deques": "q = deque([1])\nwhile True: q = deque([q, q])",
    "deque small steps": "q = deque([1] * 20000)\nq = q * 1000\nnote(len(q))",
    "tuple doubles": "q = (1,)\nwhile True: q = q + q",
    "counter grows": "c = Counter()\nfor i in range(20000):\n  for j in range(20): c[i * 20 + j] = 1\nnote(len(c))",
    "dict grows far": "d = {}\ni = 0\nwhile True:\n  d[i] = 1\n  i += 1",
    "set grows far": "d = set()\ni = 0\nwhile True:\n  d.add(i)\n  i += 1",
    "list grows far": "d = []\nwhile True: d.append(1)",
    "deque grows far": "d = deque()\nwhile True: d.append(1)",
    "default grows": "d = defaultdict(list)\ni = 0\nwhile True:\n  d[i]\n  i += 1",
    "lists of lists": "a = []\nwhile True: a = [a, [0] * 20000]",
    "texts in a dict": "d = {}\nfor i in range(20000): d[i] = ('x' * 19990) + str(i)\nnote(len(d))",
    "slices add up": "a = [0] * 20000\nb = []\nwhile True: b = [b, a[:]]",
    "f-strings add up": "a = 'x' * 9000\nb = []\nwhile True: b = [b, f'{a}{a}']",
    "copies": "a = [0] * 20000\nb = []\nwhile True: b = [b, a.copy(), list(a), sorted(a), set(a), tuple(a)]",
    "repeat": "import itertools\nnote(len(list(itertools.repeat(1))))",
    "chain": "import itertools\nnote(len(list(itertools.chain(*[range(20000)] * 1000))))",
    "deque of a huge range": "note(len(deque(range(10 ** 18), maxlen=5)))",
    "deque long": "note(len(deque([1], maxlen=10 ** 18)))",
    "titles": "a = 'ß' * 20000\nfor i in range(20): a = a.upper()\nnote(len(a))",
    "sum of lists": "note(sum([[1]] * 5, []))",
    "sum of texts": "note(sum(['a'], ''))",
    "sum of deques": "note(sum([deque([1])], deque()))",
    "sum doubles": "a = deque([1])\nnote(sum([a] * 3, a))",
}

# Lists that hold the same list twice, 60 times over: small, and yet endless to look through.
TWO = "a = [1]\nb = [1]\nfor i in range(60):\n  a = [a, a]\n  b = [b, b]\n"
DOUBLING = {
    name: TWO + what
    for name, what in {
        "equal": "note(a == b)",
        "not equal": "note(a != b)",
        "smaller": "note(a < b)",
        "in": "note(a in [b])",
        "note": "note(a)",
        "text": "x = str(a)\nnote(len(x))",
        "f-string": "x = f'{a}'\nnote(len(x))",
        "sorted": "note(len(sorted([a, b])))",
        "max": "note(len(max(a, b)))",
        "index": "note([b].index(a))",
        "count": "note([b].count(a))",
        "remove": "c = [b]\nc.remove(a)\nnote(c)",
        "same": "note(a == a)",
        "left over": "c = [a, b]",
        "join": "note(','.join(map(str, [a])))",
        "tuples": "c = (1,)\nd = (1,)\nfor i in range(60):\n  c = (c, c)\n  d = (d, d)\nnote(c == d)",
        "tuple key": "c = (1,)\nfor i in range(60): c = (c, c)\nd = {c: 1}",
        "dicts": "c = {}\nd = {}\nfor i in range(60):\n  c = {1: c, 2: c}\n  d = {1: d, 2: d}\nnote(c == d)",
        "deques": "c = deque()\nd = deque()\nfor i in range(60):\n  c = deque([c, c])\n  d = deque([d, d])\nnote(c == d)",
        "heap": "import heapq\nh = [a]\nheapq.heappush(h, b)\nnote(len(h))",
        "sort": "c = [a, b]\nc.sort()\nnote(len(c))",
        "smallest": "import heapq\nnote(len(heapq.nsmallest(1, [a, b])))",
        "groups": "import itertools\nnote(len(list(itertools.groupby([a, b]))))",
        "dict values": "note({1: a} == {1: b})",
        "deque index": "note(a in deque([b]))",
        "numbers": "note(numbers(a))",
    }.items()
} | {
    "round far": "note(round(15, -10 ** 18))",
    "round some": "note(round(15, -10 ** 6), round(1.5, 10 ** 6))",
    "round texts": "note(round(15.0, -400), round(2.5), round(1234, -2))",
    "exponential calls": "def f(n): return 1 if n == 0 else f(n - 1) + f(n - 1)\nnote(f(60))",
    "pow": "note(pow(3, 10 ** 18, 7))\nnote(pow(10 ** 18, 10 ** 18))",
    "divmod": "note(divmod(10 ** 18, 7))",
    "hypot": "import math\nnote(math.hypot(1e308, 1e308), math.dist((0, 0), (3, 4)))",
    "digits of a float": "x = f'{1e308:.99f}'\nnote(len(x))",
    "count of texts": "a = 'ab' * 10000\nfor i in range(3000): a.count('b' * 5000 + 'c')",
    "find": "a = 'a' * 20000\nfor i in range(200): a.find('a' * 9999 + 'b')",
}


# Values that hold themselves. Whatever looks into one while it is being changed finds it a second time.
ROUND = {
    "list": "x = [3, 1]\n  x.append(x)\n  x.append([x])", "only itself": "x = []\n  x += [x, x, x]", "tuples": "x = [(1, 2)]\n  x.append((x, x))",
    "dict": "x = {1: 2}\n  x['a'] = x\n  x[2] = [x]", "deque": "x = deque([1])\n  x.append(x)\n  x.appendleft([x])", "Counter": "x = Counter('ab')\n  x['a'] = x",
}  # fmt: skip
USES = """
f"{x}" ; f"{x:>9}{x}" ; str(x) + str([x]) ; x + x ; x * 2 ; x == [x] ; [x] == [x] ; x < x ; x < [x] ; [x] >= [x] ; x != x ; (x,) == (x,)
x in x ; [x] in x ; x[x] ; x[0:9] ; x[0] ; x[1] ; x['a'] ; {x: 1} ; {1: x} == {1: x} ; {(x,)} ; x | x ; [a for a in x] ; {1: a for a in x}
x[0:1] = x ; x[::2] = x ; x[0] = x ; x[1] = x ; x['a'] = x ; x += x ; x *= 2 ; x |= x ; x[0] += x ; del x[0] ; del x[1:] ; a, *b = x ; a, b, c = x
for a in x: x.clear() ; for a in x: x[0] = a ; [x, *x] ; small(*x) ; x = [x, x] ; memory[1] = x ; memory[2] = memory ; f"{memory}"
""".replace("\n", " ; ").strip(" ;").split(" ; ")


def around() -> dict[str, str]:
    """Every word and everything that a value can do, with such values, about 150 of them in each program."""
    words = [name for name, word in WORDS.items() if callable(word)]
    words += [f"{m}.{n}" for m in ("math", "heapq", "itertools", "collections") for n, word in WORDS[m].items() if callable(word)]
    given = ("x", "x, x", "x, [x]", "1, x", "x, 1", "x, x, x", "[x, x]", "lambda a: x, x", "x, key=lambda a: x")
    programs = {}
    for name, value in ROUND.items():
        uses = USES + [f"{word}({some})" for word in words for some in given]
        methods = _METHODS[collections.deque if name == "deque" else dict if name in ("dict", "Counter") else list]
        uses += [f"x.{method}({some})" for method in methods for some in ("", *given)]
        for at in range(0, len(uses), 150):
            head = f"from collections import deque, Counter, defaultdict\nimport collections, heapq, itertools, math\ndef new():\n  {value}\n  return x\n"
            tries = [f"x = new()\ntry:\n  {use}\nexcept Exception: pass\n" for use in uses[at : at + 150]]
            programs[f"{name} that holds itself, {at}"] = head + "".join(tries) + "note('all of them')"
    return programs


class Attacks(unittest.TestCase):
    def test_no_program_crashes_hangs_or_fills_the_memory(self):
        said = built("lightsuit-script", "examples/said.exe")
        for kind in (TEXTS, BROKEN, DEEP, CALLS, MEANWHILE, LARGE, GROWING, DOUBLING):
            for name, program in kind.items():
                with self.subTest(name):
                    self.run_alone(said, program)

    def test_values_that_hold_themselves(self):
        said = built("lightsuit-script", "examples/said.exe")
        for name, program in around().items():
            with self.subTest(name):
                self.assertIn(b"all of them", self.run_alone(said, program), "it did not come to its end")

    def run_alone(self, said, program: str) -> bytes:
        process = subprocess.Popen(
            [said], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW
        )
        job, began = lock_in(process), time.perf_counter()  # before it gets its program
        try:
            out, wrong = process.communicate(program.encode(), timeout=LIMIT_S)
        except subprocess.TimeoutExpired:
            process.kill()
            process.communicate()
            self.fail(f"it still ran after {time.perf_counter() - began:.0f} seconds")
        finally:
            let_go(job)
        self.assertEqual((process.returncode, wrong), (0, b""))
        self.assertTrue(out.endswith(b"\0"), "it has said nothing in the end")
        return out


if __name__ == "__main__":
    unittest.main()
