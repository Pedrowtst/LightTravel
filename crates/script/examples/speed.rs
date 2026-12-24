// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How many steps the language makes in a second, in a few typical programs, and how long it takes to read them.
//!
//!     cargo run --release -p lighttravel-script --example speed [how often]

use std::time::Instant;

use lighttravel_script::{Args, End, Fault, STEPS, Script, Steps, Value, World};

struct Desk {
    steps: i64,
}

impl World for Desk {
    fn over(&mut self) -> Result<bool, Fault> {
        Ok(false)
    }

    /// rest(), which counts the steps so far, and begins anew.
    fn call(&mut self, _: usize, _: Args, steps: &mut Steps) -> Result<Value, Fault> {
        self.steps += STEPS - steps.left();
        steps.rest();
        Ok(Value::from(true))
    }
}

/// The middle one of so many times, in seconds.
fn middle(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn main() {
    let often: usize = std::env::args().nth(1).and_then(|often| often.parse().ok()).unwrap_or(15);
    println!("{:28}{:>8}{:>28}{:>14}", "", "steps", "million steps in a second", "to read it");
    for (name, source) in PROGRAMS {
        let (mut read, mut ran, mut steps) = (vec![], vec![], 0);
        for _ in 0..often {
            let began = Instant::now();
            let script = Script::new(source).unwrap_or_else(|no| panic!("{no}"));
            read.push(began.elapsed().as_secs_f64());
            let (mut desk, began) = (Desk { steps: 0 }, Instant::now());
            let run = script.run(vec![("rest".into(), Value::word("rest", 0))], &mut desk);
            ran.push(began.elapsed().as_secs_f64());
            assert_eq!(run.end, End::Done);
            steps = desk.steps + STEPS - run.left;
        }
        println!("{name:28}{steps:8}{:28.1}{:11.3} ms", steps as f64 / middle(ran) / 1e6, middle(read) * 1e3);
    }
}

const PROGRAMS: &[(&str, &str)] = &[
    (
        "a loop that counts",
        r#"
total = 0
for i in range(100):
    n = 0
    while n < 300:
        n += 1
        if n % 3 == 0:
            total += n * 2
    rest()
"#,
    ),
    (
        "a way through a grid",
        r#"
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
"#,
    ),
    (
        "a board of a game",
        r#"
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
"#,
    ),
    (
        "lists of things",
        r#"
things = [{"x": i * 37 % 500, "y": i * 91 % 300, "color": "red" if i % 3 else "blue"} for i in range(200)]
me = (250, 150)
for turn in range(30):
    red = [t for t in things if t["color"] == "red"]
    near = sorted(red, key=lambda t: distance((t["x"], t["y"]), me))[:5]
    texts = [f"{t['x']:.0f},{t['y']}" for t in near]
    middle = sum(t["x"] for t in things) / len(things)
    rest()
"#,
    ),
    (
        "calls that call themselves",
        r#"
def fib(n): return n if n < 2 else fib(n - 1) + fib(n - 2)
for i in range(3):
    x = fib(17)
    rest()
"#,
    ),
];
