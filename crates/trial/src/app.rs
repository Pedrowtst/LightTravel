// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Stands in for Claude, ChatGPT and so on. It knows nothing but the connector, and speaks with it as they do: each message
//! is a line of JSON.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

use crate::patience::{Done, PATIENCE, lost};
use crate::programs::ends;

pub struct App {
    connector: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    count: u64,
    /// Which version the connector says it is.
    pub version: String,
    /// What came back last: its text, its picture, and whether it was a refusal.
    pub said: String,
    pub picture: String,
    pub refused: bool,
}

impl App {
    /// Opens it with its connector, under the name by which the person knows it.
    pub fn open(mut connector: Command, name: &str) -> Done<App> {
        let mut connector = connector.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let (Some(input), Some(output)) = (connector.stdin.take(), connector.stdout.take()) else {
            return lost("The connector cannot be spoken to.");
        };
        let (said, picture, version) = Default::default();
        let output = BufReader::new(output);
        let mut app = App { connector, input: Some(input), output, count: 0, version, said, picture, refused: false };
        let hello =
            json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": name, "version": "1"}});
        let answer = app.ask("initialize", hello)?;
        app.version = answer["serverInfo"]["version"].as_str().unwrap_or_default().into();
        Ok(app)
    }

    /// Waits for the answer for as long as the connector is there. The person may take their time to allow something.
    pub fn ask(&mut self, method: &str, params: Value) -> Done<Value> {
        self.count += 1;
        let message = json!({"jsonrpc": "2.0", "id": self.count, "method": method, "params": params});
        let Some(input) = &mut self.input else { return lost("The app is closed.") };
        writeln!(input, "{message}")?;
        input.flush()?;
        let mut line = String::new();
        while self.output.read_line(&mut line)? > 0 {
            let mut answer: Value = serde_json::from_str(&line)?;
            if answer["id"] == self.count {
                return match answer["result"].take() {
                    Value::Null => lost(format!("The connector says: {line}")),
                    result => Ok(result),
                };
            }
            line.clear();
        }
        lost("The connector has ended.")
    }

    /// Uses one of LightTravel's tools. What it says is also kept.
    pub fn call(&mut self, tool: &str, arguments: Value) -> Done<String> {
        let result = self.ask("tools/call", json!({"name": tool, "arguments": arguments}))?;
        let parts = result["content"].as_array().map_or(&[][..], Vec::as_slice);
        let of = |kind: &str, what: &str| {
            let part = parts.iter().find(|part| part["type"] == kind);
            part.and_then(|part| part[what].as_str()).unwrap_or_default().to_owned()
        };
        (self.said, self.picture) = (of("text", "text"), of("image", "data"));
        self.refused = result["isError"] == true;
        Ok(self.said.clone())
    }

    /// Whether its connector is still there.
    pub fn is_connected(&mut self) -> bool {
        matches!(self.connector.try_wait(), Ok(None))
    }

    /// Closes the app. Its connector has to notice that and end by itself.
    pub fn close(mut self) -> Done {
        self.input = None;
        if ends(&mut self.connector, PATIENCE) { Ok(()) } else { lost("The connector did not end with its app.") }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.connector.kill();
        let _ = self.connector.wait();
    }
}
