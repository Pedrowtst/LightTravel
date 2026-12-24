// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Programs that try to crash, hang or fill up the language. None of them may.
//!
//! Each runs in a process of its own, with at most 1 GB of memory. What they say does not matter here, only that the
//! process ends by itself, in good time and without an error.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{Read, Write, stdin};
use std::process::{self, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;
use std::{env, ptr, thread};

mod desk;

const ALONE: &str = "LIGHTTRAVEL_ATTACK";
const LIMIT: Duration = Duration::from_secs(60); // they take far less, but a busy computer is no fault

/// Whoever wants more than 1 GB gets nothing, and that ends the process. Otherwise one line such as deque([1]) * 10 ** 18
/// could fill the memory of the whole computer within seconds.
struct Room(AtomicUsize);

#[global_allocator]
static ROOM: Room = Room(AtomicUsize::new(0));

// SAFETY: the system does all of it, or it does nothing.
unsafe impl GlobalAlloc for Room {
    unsafe fn alloc(&self, what: Layout) -> *mut u8 {
        if self.0.fetch_add(what.size(), Relaxed).saturating_add(what.size()) > 1 << 30 {
            self.0.fetch_sub(what.size(), Relaxed);
            return ptr::null_mut();
        }
        unsafe { System.alloc(what) }
    }
    unsafe fn dealloc(&self, there: *mut u8, what: Layout) {
        self.0.fetch_sub(what.size(), Relaxed);
        unsafe { System.dealloc(there, what) }
    }
}

/// In a process of its own: carries out the program that comes in.
#[test]
fn one_alone() {
    if env::var_os(ALONE).is_none() {
        return;
    }
    thread::spawn(|| {
        thread::sleep(LIMIT);
        eprintln!("It still runs.");
        process::exit(1);
    });
    let mut program = String::new();
    stdin().read_to_string(&mut program).unwrap();
    println!("{}", desk::everything(&program));
}

/// Several at a time. says: what stands at the end of a program that has come to its end.
fn attack(programs: Vec<String>, says: &str) {
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(vec![]));
    let work = || {
        while let Some(program) = programs.get(next.fetch_add(1, Relaxed)) {
            let mut alone = Command::new(env::current_exe().unwrap());
            alone.args(["--exact", "one_alone", "--nocapture"]).env(ALONE, "");
            alone.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut it = alone.spawn().unwrap();
            it.stdin.take().unwrap().write_all(program.as_bytes()).unwrap();
            let done = it.wait_with_output().unwrap();
            let [said, wrong] = [&done.stdout, &done.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
            if !(done.status.success() && wrong.is_empty() && said.contains("1 passed") && said.contains(says)) {
                let start: String = program.chars().take(300).collect();
                failed.lock().unwrap().push(format!("{}\n{wrong}\n{start}", done.status));
            }
        }
    };
    let many = thread::available_parallelism().map_or(2, usize::from);
    thread::scope(|all| (0..many).for_each(|_| _ = all.spawn(work)));
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{} of {}\n\n{}", failed.len(), programs.len(), failed.join("\n\n"));
}

/// The text of a program goes deep, or is long.
fn long_texts() -> Vec<String> {
    let nested = |line: &dyn Fn(usize, &str) -> String, many: usize, last: &str| {
        let space = |n: usize| " ".repeat(n);
        (0..many).map(|n| line(n, &space(n))).collect::<String>() + &space(many) + last
    };
    let around =
        |open: &str, middle: &str, close: &str, many: usize| [&open.repeat(many), middle, &close.repeat(many)].concat();
    let row = |between: &str, many: usize| format!("x = {}", vec!["1"; many].join(between));
    let elifs = |many: usize| format!("x = 5\nif x == 1:\n  y = 1\n{}", "elif x == 2:\n  y = 1\n".repeat(many));
    let ifs = |_: usize, space: &str| format!("{space}if 1:\n");
    vec![
        format!("x = {}", around("(", "1", ")", 7000)),
        format!("x = {}", around("[", "", "]", 7000)),
        format!("x = {}", around("{1:", "1", "}", 3500)),
        "(".repeat(15_000),
        format!("x = {}1", "-".repeat(15_000)),
        format!("x = {}1", "not ".repeat(3900)),
        row("+", 7900),
        row("**", 5000),
        row(" and ", 2600),
        row("<", 7000),
        format!("x = {}2", "1 if 0 else ".repeat(1300)),
        elifs(700),
        elifs(220), // as many as there may be
        nested(&ifs, 170, "x = 1"),
        nested(&ifs, 98, "x = 1"),
        nested(&|_, space| format!("{space}for x in []: pass\n{space}else:\n"), 97, "y = 1"),
        format!("try: x = 1 / 0\n{}", "except a: x = 1\n".repeat(900)),
        format!("f = {}1", "lambda: ".repeat(1900)),
        format!("f = {}1", "lambda: ".repeat(440)),
        format!("x = {}", around("[", "1", " for a in [1]]", 1100)),
        nested(&|n, space| format!("{space}def f{n}():\n"), 120, "return 1"),
        format!("x{} = 1\n{} = 1", " = x".repeat(100), vec!["x"; 4000].join(" = ")),
        format!("x = [{}]", around("*[", "", "]", 4000)),
        format!("{} = 1", around("(", "x", ",)", 4000)),
        "x = 1\n".repeat(2600),
        "x = 1;".repeat(2600),
        format!("{} = 1", "a".repeat(15_000)),
        format!("x = {}", "9".repeat(15_000)),
    ]
}

/// Or it is broken, or not for this language.
const BROKEN: &[&str] = &[
    "",
    " \n\t\n",
    "x = 1 \\",
    "x = 'abc",
    "x = '''abc\n\n",
    "if 1:\n\tx = 1\n        y = 2",
    "\u{feff}x = 1",
    "\x0cx = 1",
    "x = 1\x0b",
    "x\u{a0}= 1",
    "return 1",
    "break",
    "def f(): yield 1\nf()",
    "class A: pass",
    "import os",
    "x = ().__class__",
    "eval('1')",
    "open('a')",
    "global x\nx = 1",
    "async def f(): pass",
    "while (n := 5) > 9: pass\nnote(n)",
    "match 1:\n  case 1: note(1)",
    "a, *b = 1, 2, 3\nnote(b)",
    ":",
    "😀 = 1",
    "naïve = 1\nnote(naïve)",
    "x = 1\0",
    "x = f'{",
    "x = f'{1:{2:{3:4}}}'",
];

/// Something that is made many times over.
const TIMES: &[(&str, &str)] = &[
    ("deque([1])", "* 10 ** 18"),
    ("deque([1])", "* 1 + 10 ** 18 * deque([1])"),
    ("deque()", "* 10 ** 18"),
    ("(1,)", "* 10 ** 18"),
    ("range(5)", "* 10 ** 18"),
    ("Counter('ab')", "* 10 ** 18"),
    ("{1}", "* 10 ** 18"),
    ("b'a'", "* 10 ** 18"),
    ("{1: 1}", "* 10 ** 18"),
    ("''", "* 10 ** 18"),
    ("[1]", "* True"),
];

/// Lists that hold the same list twice, 60 times over: small, and yet endless to look through.
const TWICE: &str = "a = [1]\nb = [1]\nfor i in range(60):\n  a = [a, a]\n  b = [b, b]\n";
const LOOKS: &[&str] = &[
    "note(a == b)",
    "note(a != b)",
    "note(a < b)",
    "note(a in [b])",
    "note(a)",
    "x = str(a)\nnote(len(x))",
    "x = f'{a}'\nnote(len(x))",
    "note(len(sorted([a, b])))",
    "note(len(max(a, b)))",
    "note([b].index(a))",
    "note([b].count(a))",
    "c = [b]\nc.remove(a)\nnote(c)",
    "note(a == a)",
    "c = [a, b]",
    "note(','.join(map(str, [a])))",
    "c = (1,)\nd = (1,)\nfor i in range(60):\n  c = (c, c)\n  d = (d, d)\nnote(c == d)",
    "c = (1,)\nfor i in range(60): c = (c, c)\nd = {c: 1}",
    "c = {}\nd = {}\nfor i in range(60):\n  c = {1: c, 2: c}\n  d = {1: d, 2: d}\nnote(c == d)",
    "c = deque()\nd = deque()\nfor i in range(60):\n  c = deque([c, c])\n  d = deque([d, d])\nnote(c == d)",
    "import heapq\nh = [a]\nheapq.heappush(h, b)\nnote(len(h))",
    "c = [a, b]\nc.sort()\nnote(len(c))",
    "import heapq\nnote(len(heapq.nsmallest(1, [a, b])))",
    "import itertools\nnote(len(list(itertools.groupby([a, b]))))",
    "note({1: a} == {1: b})",
    "note(a in deque([b]))",
    "note(numbers(a))",
];

#[test]
fn no_program_crashes_hangs_or_fills_the_memory() {
    let mut programs = long_texts();
    programs.extend(BROKEN.iter().map(|program| program.to_string()));
    programs.extend(include_str!("attacks.txt").replace("\r\n", "\n").split("\n\n").map(str::to_owned));
    programs.extend(TIMES.iter().map(|(what, sign)| format!("x = {what}\nnote(len(x {sign}))")));
    programs.extend(LOOKS.iter().map(|look| format!("{TWICE}{look}")));
    assert!(programs.len() > 240, "{}", programs.len());
    attack(programs, "");
}

/// Values that hold themselves. Whatever looks into one while it is being changed finds it a second time.
const ROUND: &[(&str, &str)] = &[
    ("LIST", "x = [3, 1]\n  x.append(x)\n  x.append([x])"),
    ("LIST", "x = []\n  x += [x, x, x]"),
    ("LIST", "x = [(1, 2)]\n  x.append((x, x))"),
    ("DICT", "x = {1: 2}\n  x['a'] = x\n  x[2] = [x]"),
    ("DEQUE", "x = deque([1])\n  x.append(x)\n  x.appendleft([x])"),
    ("DICT", "x = Counter('ab')\n  x['a'] = x"),
];
const USES: &str = r#"
f"{x}" ; f"{x:>9}{x}" ; str(x) + str([x]) ; x + x ; x * 2 ; x == [x] ; [x] == [x] ; x < x ; x < [x] ; [x] >= [x] ; x != x ; (x,) == (x,)
x in x ; [x] in x ; x[x] ; x[0:9] ; x[0] ; x[1] ; x['a'] ; {x: 1} ; {1: x} == {1: x} ; {(x,)} ; x | x ; [a for a in x] ; {1: a for a in x}
x[0:1] = x ; x[::2] = x ; x[0] = x ; x[1] = x ; x['a'] = x ; x += x ; x *= 2 ; x |= x ; x[0] += x ; del x[0] ; del x[1:] ; a, *b = x ; a, b, c = x
for a in x: x.clear() ; for a in x: x[0] = a ; [x, *x] ; small(*x) ; x = [x, x] ; memory[1] = x ; memory[2] = memory ; f"{memory}"
"#;
const GIVEN: &[&str] =
    &["x", "x, x", "x, [x]", "1, x", "x, 1", "x, x, x", "[x, x]", "lambda a: x, x", "x, key=lambda a: x"];

/// The names in one of the lists of the language, so that whatever comes new is tried, too.
fn names(list: &str) -> Vec<&'static str> {
    let all = concat!(include_str!("../src/words.rs"), include_str!("../src/methods.rs"));
    let (_, from) = all.split_once(&format!("static {list}: ")).unwrap_or_else(|| panic!("no list {list}"));
    let names: Vec<_> = from
        .split("\nstatic ")
        .next()
        .unwrap()
        .split("word(\"")
        .skip(1)
        .map(|word| word.split('"').next().unwrap())
        .collect();
    assert!(names.len() > 2, "{list}: {names:?}");
    names
}

/// Every word and everything that a value can do, with such values, about 150 of them in each program.
#[test]
fn values_that_hold_themselves() {
    let mut words: Vec<String> = names("WORDS").into_iter().chain(names("MATH")).map(str::to_owned).collect();
    for (module, list) in [("math", "MATH"), ("heapq", "QUEUES"), ("itertools", "CHOICES"), ("collections", "BOXES")] {
        words.extend(names(list).iter().map(|name| format!("{module}.{name}")));
    }
    let mut programs = vec![];
    for (kind, value) in ROUND {
        let mut uses: Vec<String> = USES.trim().replace('\n', " ; ").split(" ; ").map(str::to_owned).collect();
        uses.extend(words.iter().flat_map(|word| GIVEN.iter().map(move |given| format!("{word}({given})"))));
        uses.extend(
            names(kind).iter().flat_map(|name| [""].iter().chain(GIVEN).map(move |given| format!("x.{name}({given})"))),
        );
        for some in uses.chunks(150) {
            let head =
                "from collections import deque, Counter, defaultdict\nimport collections, heapq, itertools, math\n";
            let tries: String =
                some.iter().map(|it| format!("x = new()\ntry:\n  {it}\nexcept Exception: pass\n")).collect();
            programs.push(format!("{head}def new():\n  {value}\n  return x\n{tries}note('all of them')"));
        }
    }
    assert!(programs.len() > 30, "{}", programs.len());
    attack(programs, "note: all of them");
}
