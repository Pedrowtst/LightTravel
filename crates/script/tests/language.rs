// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the language can do, what it refuses, and how it ends. recorded.rs has many more programs, and attacks.rs tries to
//! break it.

use std::rc::Rc;

use lighttravel_script::{Args, End, Fault, Run, STEPS, Script, Steps, Thing, Value, World, briefly, in_words};

struct Desk {
    notes: Vec<String>,
    asked: usize,
    stops: usize, // how often it lets itself be asked before it says that it is over
    looks: usize,
}

struct Spot(f64, f64);

impl Thing for Spot {
    fn kind(&self) -> &'static str {
        "Spot"
    }
    fn part(&self, name: &str) -> Option<Value> {
        Some(match name {
            "x" => Value::from(self.0),
            "y" => Value::from(self.1),
            "color" => Value::from("#ff0000"),
            _ => return None,
        })
    }
    fn shown(&self) -> String {
        format!("<#ff0000 at {},{}>", self.0, self.1)
    }
    fn place(&self) -> (f64, f64) {
        (self.0, self.1)
    }
}

impl World for Desk {
    fn over(&mut self) -> Result<bool, Fault> {
        self.asked += 1;
        Ok(self.asked > self.stops)
    }

    fn call(&mut self, word: usize, args: Args, steps: &mut Steps) -> Result<Value, Fault> {
        match word {
            0 => {
                self.notes.push(args.given.iter().map(in_words).collect::<Vec<_>>().join(" "));
                Ok(Value::from(false))
            }
            1 => {
                steps.rest();
                self.looks += 1;
                Ok(Value::from(self.looks < 5))
            }
            2 => {
                args.check("spot", "x, y", 1, 2)?;
                let part = |at, name| args.get(at, name).and_then(Value::as_f64).unwrap_or(0.0);
                Ok(Value::thing(Spot(part(0, "x"), part(1, "y"))))
            }
            _ => Err(Fault::over("the person said stop")),
        }
    }
}

fn run_until(source: &str, stops: usize) -> (Vec<String>, Run, usize) {
    let script = Script::new(source).unwrap_or_else(|no| panic!("{no}\n{source}"));
    let words = ["note", "look", "spot", "stop"]
        .iter()
        .enumerate()
        .map(|(at, name)| (Rc::from(*name), Value::word(name, at)))
        .collect();
    let mut desk = Desk { notes: Vec::new(), asked: 0, stops, looks: 0 };
    let run = script.run(words, &mut desk);
    (desk.notes, run, desk.asked)
}

#[track_caller]
fn notes(source: &str, wanted: &[&str]) {
    let (notes, run, _) = run_until(source, usize::MAX);
    assert_eq!((notes.iter().map(|note| &**note).collect::<Vec<_>>(), run.end), (wanted.to_vec(), End::Done));
}

#[track_caller]
fn fails(source: &str, wanted: &str) {
    assert_eq!(run_until(source, usize::MAX).1.end, End::Trouble(wanted.into()), "{source}");
}

#[track_caller]
fn refuses(source: &str, wanted: &str) {
    assert_eq!(Script::new(source).err().as_deref(), Some(wanted), "{source}");
}

// --- what it can do ---------------------------------------------------------------------------------------------

#[test]
fn a_way_through_a_maze() {
    notes(
        r#"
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
"#,
        &["[(0, 1), (0, 2), (1, 2), (2, 2)] None"],
    );
}

#[test]
fn the_usual_words() {
    notes(
        r#"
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
"#,
        &["caught", "(1, '1') 5 5.0 9 [4, 3] True"],
    );
}

#[test]
fn numbers_and_signs_as_python_has_them() {
    notes(
        "note(7 // 2, -7 // 2, -7 % 3, 7 % -3, 7.5 // 2, -7.5 % 2, 2 ** 10, 2 ** -1, 7 / 2)",
        &["3 -4 2 -2 3 0.5 1024 0.5 3.5"],
    );
    notes(
        "note(1 < 2 < 3, 1 < 3 < 2, 1 == 1.0 == True, not [], None or 5, 0 and 1, 5 if [] else 6)",
        &["True False True True 5 0 6"],
    );
    notes("note(6 & 3, 6 | 3, 6 ^ 3, ~6, 1 << 4, -9 >> 1, True & False, +True)", &["2 7 5 -7 16 -5 False 1"]);
    notes(
        "note(round(2.5), round(3.5), round(2.675, 2), round(1250, -2), round(-1.5), int(-2.9), int('  -12 '), float('1_0.5'))",
        &["2 4 2.67 1200 -2 -2 -12 10.5"],
    );
    notes(
        "note(0.1 + 0.2, sum([0.1] * 10), 1e20, 1.0, 1234567.0, -0.0, 10 ** 18, float('nan'), 1e-7)",
        &["0.3 1 1e+20 1 1.23457e+06 -0 1000000000000000000 nan 1e-07"],
    );
    notes(
        "note(numbers('Score: 1,200 of 3.5, -4 and 12 000'), numbers(1234567.5), divmod(-7, 2), abs(-3), max(3, 1, 2), min([4, 2], [4, 1]))",
        &["[1200, 3.5, -4, 12000] [1.23457e+06] (-4, 1) 3 3 [4, 1]"],
    );
}

#[test]
fn texts_and_their_forms() {
    notes(
        r#"note("a,b,,c".split(","), " a  b ".split(), "a b c".split(maxsplit=1), "x".join(["1", "2"]), "éa"[0], "abc"[::-1])"#,
        &["['a', 'b', '', 'c'] ['a', 'b'] ['a', 'b c'] 1x2 é cba"],
    );
    notes(
        r#"note(f"{3.14159:.2f}|{42:>6}|{42:<6}|{42:^6}|{7:03d}|{1234567:,}|{0.256:.1%}|{255:x}|{-3:+}|{2.0}|{'ab':>4}|{1e10:g}")"#,
        &["3.14|    42|42    |  42  |007|1,234,567|25.6%|ff|-3|2|  ab|1e+10"],
    );
    notes(
        r#"note(f"{1 + 1=} {'a' + "b"} {{}} {[1, 'x']}", "%", 'it\'s', "\x41\u00e9\n".strip())"#,
        &["1 + 1=2 ab {} [1, 'x'] % it's Aé"],
    );
    notes(
        r#"q = [1, 2]
note(f"{q} {q.pop()} {q}")"#,
        &["[1, 2] 2 [1]"],
    ); // the pop comes after the first one was written down
    notes(
        r#"note("Hello World".title().swapcase() if False else "hello world".title(), "abc".find("c"), "abcabc".rfind("b"), "a-b-c".partition("-"), "aXbX".replace("X", "."))"#,
        &["Hello World 2 4 ('a', '-', 'b-c') a.b."],
    );
}

#[test]
fn lists_dicts_and_sets() {
    notes(
        "a = [3, 1, 2]\na.sort(reverse=True)\na[1:2] = [7, 8]\ndel a[0]\na += [5]\nnote(a, a[-1], a[1:], a.index(8), 7 in a)",
        &["[7, 8, 1, 5] 5 [8, 1, 5] 1 True"],
    );
    notes(
        "d = {'a': 1}\nd['b'] = 2\nd.setdefault('c', []).append(3)\nnote(d, d.get('z', 9), d.pop('a'), list(d), [k for k, v in d.items() if v])",
        &["{'b': 2, 'c': [3]} 9 1 ['b', 'c'] ['b', 'c']"],
    );
    notes(
        "s = {3, 1, 2}\ns |= {5}\nnote(s, s & {1, 5}, s - {1}, s ^ {9, 1}, {1} < s, sorted(s), len(s), 9 not in s)",
        &["{1, 2, 3, 5} {1, 5} {2, 3, 5} {2, 3, 5, 9} True [1, 2, 3, 5] 4 True"],
    );
    notes(
        "from collections import defaultdict, Counter\nd = defaultdict(list)\nd['x'].append(1)\nc = Counter('banana')\nnote(dict(d), c.most_common(2), c['z'])",
        &["{'x': [1]} [('a', 3), ('n', 2)] 0"],
    );
    notes(
        "m = [[0] * 3 for _ in range(2)]\nm[1][2] = 5\nnote(m, {x: x * x for x in range(3)}, {x % 2 for x in range(5)}, list(zip([1, 2], 'ab')), list(enumerate('ab', 1)))",
        &["[[0, 0, 0], [0, 0, 5]] {0: 0, 1: 1, 2: 4} {0, 1} [(1, 'a'), (2, 'b')] [(1, 'a'), (2, 'b')]"],
    );
}

#[test]
fn sets_keep_the_order_in_which_things_came() {
    notes("seen = {frozenset([1, 2])}\nnote({2, 1} in seen, {3} in seen)", &["True False"]);
    notes(
        "s = {'pear', 'fig', 'date'}\ns.add('kiwi')\ns.discard('fig')\ns.add('fig')\nnote([x for x in s], s.pop())",
        &["['pear', 'date', 'kiwi', 'fig'] fig"],
    );
}

#[test]
fn a_search_that_remembers_what_is_left() {
    // AIs take a frozenset for that, because a set cannot be a key.
    notes(
        r#"
left = frozenset([(1, 2), (3, 4)])
seen = {((0, 0), left)}
less = left - {(1, 2)}
seen.add(((1, 2), less))
note(len(seen), ((1, 2), frozenset([(3, 4)])) in seen, (3, 4) in less, less.issubset(left), sorted(left | {(0, 1)}))
for place in less:
    note(place, bool(less.difference([place])))
"#,
        &["2 True True True [(0, 1), (1, 2), (3, 4)]", "(3, 4) False"],
    );
    fails("x = frozenset()\nfor i in range(9): x = frozenset([x])", "Line 2: a key cannot be nested that deeply.");
}

#[test]
fn a_search_that_remembers_with_bits() {
    notes(
        r#"
fruits, seen = [(0, 2), (3, 1), (1, 1)], set()
eaten = 0
for spot in [(3, 1), (0, 2), (3, 1)]:
    eaten |= 1 << fruits.index(spot)
    seen.add((spot, eaten))
note(eaten, bin(eaten).count("1"), eaten == (1 << len(fruits)) - 1, [i for i in range(3) if not eaten >> i & 1], ~eaten)
"#,
        &["3 2 False [2] -4"],
    );
}

#[test]
fn one_after_the_other() {
    notes(
        "rest = iter({3: 'a', 5: 'b', 7: 'c'})\nnote(next(rest), next(rest), list(rest), next(rest, None))",
        &["3 5 [7] None"],
    );
    notes(
        "import itertools, heapq\nnote(list(itertools.chain([1], [2, 3])), list(itertools.pairwise('abc')), heapq.nsmallest(2, [5, 1, 4]), pow(2, 5))",
        &["[1, 2, 3] [('a', 'b'), ('b', 'c')] [1, 4] 32"],
    );
}

#[test]
fn a_module_called_like_its_function() {
    notes("a = random()\nnote(0 <= a < 1)", &["True"]);
    fails("math(2)", "Line 1: math is not a function.");
    fails("b = [1]\nb(2)", "Line 2: b is not a function.");
}

#[test]
fn names_are_looked_for_from_inside_to_outside() {
    notes(
        "x = 1\ndef f():\n    y = 2\n    def g(z): return x + y + z\n    return g\nnote(f()(3), [x for x in (7, 8)], x)",
        &["6 [7, 8] 1"],
    );
    notes("fs = [lambda n, i=i: n * i for i in range(3)]\nnote([f(10) for f in fs])", &["[0, 10, 20]"]);
    fails("n = 1\ndef f(): n += 1\nf()", "Line 2: write “global n” in the function to change the one outside.");
    fails("score = 1\nnote(scor)", "Line 2: “scor” is not known here. Did you mean “score”?");
}

#[test]
fn what_is_done_in_the_end_is_always_done() {
    notes(
        "def f():\n    for i in range(3):\n        try:\n            if i == 1: return i\n        finally:\n            note('end', i)\nnote(f())",
        &["end 0", "end 1", "1"],
    );
    notes(
        "try:\n    try: 1 / 0\n    finally: note('a')\nexcept Exception as e: note(e)\nelse: note('no')",
        &["a", "Line 2: division by zero."],
    );
    notes(
        "for i in range(4):\n    try:\n        if i == 2: break\n        continue\n    finally: note(i)",
        &["0", "1", "2"],
    );
}

#[test]
fn a_loop_can_have_an_else() {
    // It comes when no break has ended the loop, as when a search finds nothing.
    notes(
        r#"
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
"#,
        &["found 2", "after it", "not there", "all 3", "1", "large small"],
    );
    let broke = |source| run_until(source, usize::MAX).1.broke;
    assert_eq!(broke("for i in [1]: pass\nelse:\n    for i in [1]: break"), 3);
    assert_eq!(broke("for i in [1]: break\nelse: pass\nfor i in []: pass\nelse: x = 1"), 0);
    fails("while False: pass\nelse:\n    x = 1 / 0", "Line 3: division by zero.");
    refuses("for i in [1]: pass\nelse:\nx = 1", "Line 3: expected an indented block after 'else' statement on line 2.");
}

#[test]
fn of_several_excepts_the_one_that_names_the_error() {
    notes(
        r#"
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
    finally: note(what)
note([f(n) for n in range(7)])
"#,
        &[
            "0",
            "1",
            "2",
            "3",
            "4",
            "5",
            "6",
            "['index', 'Line 4: there is no “a” in it.', 'Line 4: division by zero.', 'part', 'type', 'value', 'any']",
        ],
    );
    // What none of them names goes to the last one, as a single one gets everything.
    notes("try: x = 1 / 0\nexcept KeyError: note(1)\nexcept IndexError as e: note(e)", &["Line 1: division by zero."]);
    notes("try: x = 1 / 0\nexcept KeyError: note('one')", &["one"]);
    notes("try: x = [][0]\nexcept ArithmeticError: note(1)\nexcept LookupError: note(2)\nexcept: note(3)", &["2"]);
    // A mistake in one of them is not for the others.
    fails(
        "try: x = [][0]\nexcept IndexError: y = 1 / 0\nexcept ZeroDivisionError: note(2)",
        "Line 2: division by zero.",
    );
    notes(
        "def f(): return f()\ntry: f()\nexcept ValueError: note(1)\nexcept RuntimeError: note(2)\nexcept: note(3)",
        &["2"],
    );
    let script =
        Script::new("try: a = 1\nexcept Nowhere as e: press('b')\nexcept Elsewhere as f: press('c')\nnote(e, f)")
            .unwrap();
    assert_eq!((script.texts.clone(), script.check(&["press", "note"])), (vec!["b".into(), "c".into()], Ok(())));
}

#[test]
fn things_of_the_host() {
    notes(
        "s = spot(3, y=4)\nx, y = s\nnote(s.x, y, s, distance(s, (0, 0)), [t.color for t in [s]])",
        &["3 4 <#ff0000 at 3,4> 5 ['#ff0000']"],
    );
    fails("spot(1).size", "Line 1: a spot has no “size” here.");
    fails("s = None\ns.x", "Line 2: nothing was found there, so it has no “x”.");
    fails("spot()", "Line 1: spot() needs x.");
    fails("spot(1, 2, 3)", "Line 1: spot() takes x, y.");
    fails("spot(1, z=2)", "Line 1: spot() takes x, y.");
}

// --- mistakes ------------------------------------------------------------------------------------------------------

#[test]
fn a_mistake_names_its_line_and_says_what_is_wrong() {
    fails("x = [1]\n\nx[3]", "Line 3: list index out of range.");
    fails("def f(a, b): return a\nf(1)", "Line 2: f() needs b.");
    fails("def f(a, b):\n    return a / b\nf(1, 0)", "Line 2: division by zero.");
    fails("sorted([1, 'a'])", "Line 1: '<' not supported between instances of 'str' and 'int'.");
    fails("{}['a']", "Line 1: there is no “a” in it.");
    fails("int('x')", "Line 1: invalid literal for int() with base 10: 'x'.");
    fails("a, b = [1, 2, 3]", "Line 1: there are 3 values for 2 names.");
    fails("{[1]: 2}", "Line 1: cannot use 'list' as a key (unhashable type: 'list').");
    fails("'a' + 1", "Line 1: can only concatenate str (not \"int\") to str.");
    fails("[[]] * 3", "Line 1: that would be one list many times. Write [[0] * 8 for _ in range(8)].");
    fails("x = 5\nx()", "Line 2: x is not a function.");
    fails("a = 1\nb = whle", "Line 2: “whle” is not known here.");
    fails("a, b, *c = [1]", "Line 1: there are 1 values for 3 names.");
    fails("for i in 5: pass", "Line 1: 5 is not a list.");
    fails("a = 1\nfor i in range(3):\n    spot()", "Line 3: spot() needs x."); // the one that used the word
}

#[test]
fn what_cannot_be_read_names_its_line_and_a_reason() {
    refuses("x = 1\nif x\n    note(x)", "Line 2: expected ':'.");
    refuses("if x = 1: pass", "Line 1: invalid syntax. Maybe you meant '==' or ':=' instead of '='?");
    refuses("x = (1,\ny = 2", "Line 1: '(' was never closed.");
    refuses("x = 'abc\ny = 2", "Line 1: unterminated string literal (detected at line 1).");
    refuses("x = [1, 2)", "Line 1: closing parenthesis ')' does not match opening parenthesis '['.");
    refuses("if 1:\nx = 1", "Line 2: expected an indented block after 'if' statement on line 1.");
    refuses("if 1:\n    x = 1\n  y = 2", "Line 3: unindent does not match any outer indentation level.");
    refuses("  x = 1", "Line 1: unexpected indent.");
    refuses("for = 3", "Line 1: “for” cannot be a name, because it is a word of Python.");
    refuses("x = 1\nclass = 2", "Line 2: “class” cannot be a name, because it is a word of Python.");
    refuses("x = if", "Line 1: invalid syntax.");
    refuses("def f(lambda): pass", "Line 1: “lambda” cannot be a name, because it is a word of Python.");
    refuses("note(1 2)", "Line 1: invalid syntax. Perhaps you forgot a comma?");
    refuses("x = 1 +", "Line 1: invalid syntax.");
}

#[test]
fn what_the_language_does_not_have_is_named() {
    refuses("class A: pass", "Line 1: there is no “class def” in this language.");
    refuses("with open('x') as f: pass", "Line 1: there is no “with” in this language.");
    refuses("def f():\n    yield 1", "Line 2: there is no “yield” in this language.");
    refuses("def f(*a): pass", "Line 1: a function cannot take * or ** here.");
    refuses("@x\ndef f(): pass", "Line 1: there are no decorators in this language.");
    refuses(
        "import os\nos.remove('x')",
        "Line 1: only math, random, heapq, itertools, collections, time can be imported here.",
    );
    refuses("x = 1\ndel x", "Line 2: del works only on a part of a list or a dict here.");
    // AIs write such lines out of habit. They get nothing from it.
    notes("import json, math\nimport os.path\nfrom typing import List\nnote(math.floor(2.5))", &["2"]);
}

#[test]
fn there_is_no_way_out() {
    for source in [
        "().__class__",
        "note.__globals__",
        "''.format",
        "x = 'a'\nx.__class__.__mro__",
        "note.__self__",
        "f'{().__class__}'",
        "'{0.__class__}'.format(1)",
        "str.format('{0.__class__}', 1)",
        "(1).real",
        "import math\nmath.__dict__",
        "def f(): pass\nf.__code__",
        "[].append.__self__",
    ] {
        let end = run_until(source, usize::MAX).1.end;
        assert!(matches!(&end, End::Trouble(text) if text.contains("has no “")), "{source}: {end:?}");
    }
    for name in [
        "open",
        "eval",
        "exec",
        "getattr",
        "globals",
        "__import__",
        "type",
        "input",
        "vars",
        "dir",
        "compile",
        "object",
    ] {
        let end = run_until(&format!("{name}('x')"), usize::MAX).1.end;
        assert!(
            matches!(&end, End::Trouble(text) if text.starts_with(&format!("Line 1: “{name}” is not known here"))),
            "{name}: {end:?}"
        );
    }
    for source in [
        "import os\nos",
        "from os import path\npath()",
        "import os.path\nos.path",
        "lambda: (yield)",
        "async def f(): pass",
        "with note: pass",
        "@note\ndef f(): pass",
    ] {
        assert!(Script::new(source).is_err(), "{source}");
    }
}

// --- how it ends -----------------------------------------------------------------------------------------------------

#[test]
fn it_cannot_go_on_without_a_look() {
    fails("while True: pass", "Line 1: it goes on and on without a look at the screen. Use look() in that loop.");
    fails(
        "while True:\n    try: x = 1\n    except: pass",
        "Line 1: it goes on and on without a look at the screen. Use look() in that loop.",
    );
    let heavy = run_until("a = list(range(20000, 0, -1))\nwhile True: b = sorted(a)", usize::MAX).1;
    assert!(
        matches!(&heavy.end, End::Trouble(text) if text.contains("on and on")) && heavy.left > STEPS / 2,
        "a heavy step counts for more"
    );
    let (_, run, _) = run_until("n = 0\nwhile look():\n    for i in range(1000): n += i", usize::MAX);
    assert_eq!((run.end, run.left), (End::Done, STEPS), "each look begins to count anew");
}

#[test]
fn it_stops_when_the_host_says_so() {
    let (_, run, asked) = run_until("while True: pass", 3);
    assert_eq!((run.end, asked), (End::Over(String::new()), 4));
    let (notes, run, _) = run_until("try: stop()\nexcept: note('no')\nfinally: note('yes')", usize::MAX);
    assert_eq!((notes, run.end), (vec!["yes".to_string()], End::Over("the person said stop".into())));
}

#[test]
fn it_cannot_keep_too_much() {
    fails("x = 'a'\nwhile True: x += x", "Line 2: that has become longer than 20000.");
    fails("x = [0] * 20000\nx.append(1)", "Line 2: that has become longer than 20000.");
    fails("x = 10 ** 18 * 2", "Line 1: that number is too large.");
    fails("a = []\nwhile True: a = [a, [0] * 20000]", "Line 2: it keeps far too much in its lists.");
    fails(
        "a = [0] * 20000\nx = sorted(range(20000), key=lambda i: a[:])",
        "Line 2: it keeps far too much in its lists.",
    );
    fails("def f(n): return f(n + 1)\nf(0)", "Line 1: a function calls itself too many times.");
    fails("2 ** 9999999", "Line 1: that power is too large.");
    for source in ["10 ** 30", "1 << 99", "1 << 10 ** 9"] {
        fails(source, "Line 1: that number is too large.");
    }
    fails(
        "[i for i in range(20000) for j in range(20000)]",
        "Line 1: it goes on and on without a look at the screen. Use look() in that loop.",
    );
    refuses("note(f'{1:>999999999}')", "Line 1: a number cannot be written that way here.");
    notes("def f(n): return n and f(n - 1)\nnote(f(5000))", &["0"]);
}

/// Between two steps it can be stopped. In the middle of one, nobody can.
#[test]
fn nothing_in_a_single_step_can_grow_without_end() {
    for source in ["deque([1]) * 10 ** 18", "10 ** 18 * deque([1])", "[1] * 10 ** 18", "'a' * 10 ** 18"] {
        fails(source, "Line 1: that would be longer than 20000.");
    }
    fails("q = deque([1])\nq *= 10 ** 18", "Line 2: that would be longer than 20000.");
    fails(&format!("q = deque([1])\n{}", "q += q\n".repeat(20)), "Line 16: that has become longer than 20000.");
    notes(
        "note(round(15, -10 ** 18), round(1.5, 10 ** 18), round(2.345, 2), round(1234, ndigits=-2), round(2.5))",
        &["0 1.5 2.35 1200 2"],
    );
    notes("q = deque([0]) * 3\nnote(len(q), len(deque() * 10 ** 18))", &["3 0"]);
    // 60 lists, and a text of them would fill the world.
    notes("a = [7]\nfor i in range(60): a = [a, a]\nnote(len(numbers(a)))", &["0"]);
    // The step of a range can become larger than any number.
    notes("r = range(20000)\nfor i in range(100): r = r[::10 ** 18]\nnote(len(r), r[0])", &["1 0"]);
}

#[test]
fn one_that_is_too_deep_is_refused_in_words() {
    refuses(&format!("x = {}", vec!["1"; 7000].join("+")), "The script is nested too deeply.");
}

#[test]
fn values_that_hold_themselves() {
    notes(
        "from collections import deque\nt = deque([1])\nt.append(t)\nnote(t)",
        &["deque([1, deque([1, deque([1, deque([1, deque([...])])])])])"],
    );
    notes("import heapq\nh = [[]]\nheapq.heappush(h, h)\nheapq.heappush(h, h)\nheapq.heapify(h)\nnote(len(h))", &["3"]);
}

#[test]
fn circles_go_when_nobody_holds_them() {
    // Each run would keep 20 MB, if circles stayed. 60 of them take less than what a script may keep only when they go.
    notes(
        "for i in range(3000):\n    a = [0] * 19000\n    a.append(a)\n    def f(): return a, f\nnote('fine')",
        &["fine"],
    );
}

/// The host has a thread for this, and such a thread has 2 MB by itself.
#[test]
fn the_deepest_programs_need_little_stack() {
    let deepest = [
        format!("x = {}1{}", "(".repeat(199), ")".repeat(199)),
        format!("x = {}1", "-".repeat(440)),
        format!("x = {}1", "not ".repeat(440)),
        format!("f = {}1", "lambda: ".repeat(440)),
        format!("x = {}", vec!["1"; 440].join(" + ")),
        format!("x = {}2", "1 if 0 else ".repeat(400)),
        format!("x = {}1{}", "[".repeat(199), "]".repeat(199)),
        format!("x = 5\nif x == 1: y = 1\n{}", "elif x == 2: y = 1\n".repeat(220)),
        (0..99).map(|i| format!("{}if 1:\n", " ".repeat(i))).collect::<String>() + &" ".repeat(99) + "x = 1",
        "x = []\ny = []\nfor i in range(290): x, y = [x], [y]\nnote(x == y)\nnote(sorted([x, y]) == [x, y], {(1, (2, (3, (4,)))): 1})".into(),
        "x = []\nfor i in range(20000): x = [x]\nx = 0".into(),
        "def f(x): return sorted([1], key=f)\nf(1)".into(),
        "def f(x): return max(map(f, [x]))\nf(1)".into(),
    ];
    for source in deepest {
        let run = move || drop(run_until(&source, usize::MAX));
        std::thread::Builder::new().stack_size(1 << 20).spawn(run).expect("a thread").join().expect("it to end");
    }
}

// --- what is known about a script -----------------------------------------------------------------------------------------

#[test]
fn what_is_known_before_it_runs() {
    let script = Script::new("# Play  the game\nkeys = ['up', 'w']\ndef play(k): press(k + 'x')\nfor k in keys: play(k)\nnote('Score: ' + ': ')").unwrap_or_else(|no| panic!("{no}"));
    assert_eq!(
        (&*script.title, &script.texts, &script.unused, &*script.begun),
        ("Play the game", &vec!["up".into(), "w".into(), "x".into()], &vec![], "")
    );
    assert!(script.names.contains("press") && script.functions.contains("play"));
    assert_eq!(script.check(&["note", "press"]), Ok(()));
    assert_eq!(
        script.check(&["note"]),
        Err("Line 3: “press” is not known here. To see and to act there are: note.".into())
    );
    assert_eq!(Script::new("x = 1  # one").unwrap().title, "", "that is no title");
    for (source, line) in
        [("x = 1\nif x > 5:\n    x = foo", 3), ("def f(a): return a + b\nf(1)", 1), ("[y for y in z]", 1)]
    {
        let no = Script::new(source).unwrap().check(&["look", "press"]).unwrap_err();
        assert!(no.starts_with(&format!("Line {line}: “")) && no.ends_with(": look press."), "{no}");
    }
}

#[test]
fn every_way_to_make_a_name_counts() {
    let source = r#"
import math as m, heapq
from collections import deque as d
def f(a, *, b=2): return a + b + m.pi
for i, (j, *k) in []: print(i, j, k)
if (n := len(d([1]))) and look(): total = n
try: heapq.heappush([], total)
except ValueError as why: print(why)
key = lambda v, w=1: v * w + sum(q for q in [1])
f(key(1), b=max([1]))
"#;
    assert_eq!(Script::new(source).unwrap().check(&["look", "print"]), Ok(()));
}

#[test]
fn one_that_only_defines_begins_with_what_nothing_calls() {
    let source = "def help(): note('helped')\ndef run():\n    help()";
    assert_eq!(Script::new(source).map(|script| script.begun), Ok("run".into()));
    notes(source, &["helped"]);
    let source =
        "\"\"\"Notes.\"\"\"\nimport math\nMOST = 2\ndef helper(x): note(x)\ndef go(times=MOST):\n    helper(times)";
    notes(source, &["2"]);
    notes(&format!("{source}\ngo(3)"), &["3"]);
    notes("def go(n=2):\n    note(n)\n    if n: go(n - 1)", &["2", "1", "0"]); // it calls itself
    notes("def main():\n    note(1)\nif __name__ == \"__main__\":\n    main()", &["1"]);
    // Where it should begin is not guessed.
    refuses(
        "def a(): pass\ndef b(): pass",
        "Line 2: nothing calls a() or b(), so nothing would happen. Do it in the last line.",
    );
    for source in ["def a(x): pass", "def a(*, x): pass"] {
        refuses(source, "Line 1: nothing calls a(), so nothing would happen. Do it in the last line.");
    }
    let script = Script::new("def a(): pass\nnote(1)").unwrap_or_else(|no| panic!("{no}"));
    assert_eq!((script.unused, script.begun), (vec!["a".to_string()], String::new()));
}

#[test]
fn what_is_left_of_it() {
    let run = run_until("same = [1, 2]\nscore = 0\nfor i in range(9):\n    score += i\n    if score > 9: break\ndef f(): pass\nimport math\nf()", usize::MAX).1;
    let values: Vec<String> = run.values.iter().map(|(name, value)| format!("{name} = {}", briefly(value))).collect();
    assert_eq!((run.broke, values), (5, vec!["score = 10".to_string(), "i = 4".to_string()]));
    for (source, line) in [
        ("while look():\n    break", 2),
        ("while look():\n    for i in [1, 2]: break\n    if i: break", 3),
        ("n = 0\nwhile n < 3:\n    n += 1\n    for i in [1, 2]: break", 0),
        ("for i in [1]: pass", 0),
        ("def f():\n    while True:\n        return 1\nf()", 0),
    ] {
        assert_eq!(run_until(source, usize::MAX).1.broke, line, "{source}");
    }
    let source = "MAP, SPEED, seen, both = [[1, 0], [0, 1]], -2, [], 1\nWALL = '#7048e8'\nway = []\nfar = {'left': 3}\nboth = 2\nway.append((1, 2.50))\n";
    let run = run_until(source, usize::MAX).1;
    let names: Vec<_> = run.values.iter().map(|(name, _)| &**name).collect();
    assert_eq!(names, ["MAP", "SPEED", "seen", "both", "way"], "and nothing that it has written itself");
    let source = "a = list(range(50))\nb = [1.50, 'a' * 90]\nc = ['a' * 90] * 90\nb += []\nc += []\na += []";
    let said: Vec<_> = run_until(source, usize::MAX).1.values.iter().map(|(_, value)| briefly(value)).collect();
    assert_eq!(said[0], "50 of them, [0, 1, 2, 3, ...]");
    assert!(said[1].starts_with("[1.5, 'aaaaa") && said[2].len() < 300, "{said:?}");
}

/// What a script puts into the memory of the host is there for the next one.
#[test]
fn memory_goes_on_to_the_next_one() {
    let memory = Value::dict(Default::default());
    for (source, wanted) in
        [("memory['seen'] = [1]", None), ("memory['seen'].append(2)\nnote(memory)", Some("{'seen': [1, 2]}"))]
    {
        let script = Script::new(source).unwrap_or_else(|no| panic!("{no}"));
        let mut desk = Desk { notes: Vec::new(), asked: 0, stops: usize::MAX, looks: 0 };
        let run =
            script.run(vec![("note".into(), Value::word("note", 0)), ("memory".into(), memory.clone())], &mut desk);
        assert_eq!((run.end, desk.notes.first().map(|note| &**note)), (End::Done, wanted));
    }
}
