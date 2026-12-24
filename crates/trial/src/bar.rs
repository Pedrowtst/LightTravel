// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The bar without the rest of LightTravel. Both sides say what they have to say in lines of JSON. crates/bar/src/talk.rs
//! has all of them.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Instant;

use serde_json::{Value, json};

use crate::patience::{Done, PATIENCE, lost};
use crate::programs::ends;

pub struct Bar {
    process: Child,
    commands: ChildStdin,
    said: Receiver<Value>,
}

impl Bar {
    pub fn open(mut program: Command) -> Done<Bar> {
        let mut process = program.arg("--calm").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let (Some(commands), Some(events)) = (process.stdin.take(), process.stdout.take()) else {
            return lost("The bar cannot be spoken to.");
        };
        let (tell, said) = channel();
        thread::spawn(move || {
            for line in BufReader::new(events).lines().map_while(|line| line.ok()) {
                if let Ok(event) = serde_json::from_str(&line) {
                    let _ = tell.send(event);
                }
            }
        });
        let mut bar = Bar { process, commands, said };
        bar.says("ready")?;
        Ok(bar)
    }

    pub fn tell(&mut self, command: Value) -> Done {
        writeln!(self.commands, "{command}")?;
        Ok(self.commands.flush()?)
    }

    /// The next thing that it says about this.
    pub fn says(&mut self, event: &str) -> Done<Value> {
        let end = Instant::now() + PATIENCE;
        loop {
            let Ok(said) = self.said.recv_timeout(end.saturating_duration_since(Instant::now())) else {
                return lost(format!("The bar says nothing about {event}."));
            };
            if said["event"] == event {
                return Ok(said);
            }
        }
    }

    pub fn close(mut self) -> Done {
        self.tell(json!({"cmd": "quit"}))?;
        if ends(&mut self.process, PATIENCE) { Ok(()) } else { lost("The bar does not end.") }
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
