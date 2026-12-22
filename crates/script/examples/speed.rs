// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Runs each program of a file several times, and says how long it took. For tests/bench_script.py.

use std::time::Instant;

use lightsuit_script::{Args, End, Fault, STEPS, Script, Steps, Value, World};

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

fn main() {
    let times: usize = std::env::args().nth(2).and_then(|times| times.parse().ok()).unwrap_or(15);
    let file = std::env::args().nth(1).expect("a file with programs, and a zero byte between them");
    let programs = std::fs::read_to_string(file).expect("a file that can be read");
    for source in programs.split('\0') {
        let (mut read, mut ran, mut steps) = (Vec::new(), Vec::new(), 0);
        for _ in 0..times {
            let began = Instant::now();
            let script = Script::new(source).unwrap_or_else(|no| panic!("{no}"));
            read.push(began.elapsed().as_secs_f64());
            let mut desk = Desk { steps: 0 };
            let began = Instant::now();
            let run = script.run(vec![("rest".into(), Value::word("rest", 0))], &mut desk);
            ran.push(began.elapsed().as_secs_f64());
            assert_eq!(run.end, End::Done);
            steps = desk.steps + STEPS - run.left;
        }
        read.sort_by(f64::total_cmp);
        ran.sort_by(f64::total_cmp);
        println!("{} {} {}", read[times / 2], ran[times / 2], steps);
    }
}
