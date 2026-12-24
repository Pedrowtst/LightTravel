// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A page in a browser of its own, which tells what has happened in it.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::browser::Browser;
use crate::patience::{Done, PATIENCE, locked, lost};
use crate::server::{Answer, Server};

const GRID: &str = include_str!("../../../docs/grid.html");

/// The browser goes first, and then the server for it.
pub struct Page {
    browser: Browser,
    _server: Server,
    reports: Receiver<Value>,
    report: Option<Value>,
}

impl Page {
    /// The grid test, which reports when so many seconds are over.
    pub fn grid(program: &str, seconds: f64, unseen: bool) -> Done<Page> {
        Page::open(program, GRID, &[], |here| format!("seconds={seconds}&report={here}/"), unseen)
    }

    /// Another page. Its tabs are questions behind its own address, and so is what it is itself asked for.
    pub fn other(program: &str, page: &'static str, tabs: &[&str], itself: &str) -> Done<Page> {
        Page::open(program, page, tabs, |_| itself.into(), false)
    }

    fn open(
        program: &str,
        page: &'static str,
        tabs: &[&str],
        question: impl Fn(&str) -> String,
        unseen: bool,
    ) -> Done<Page> {
        let (tell, reports) = channel();
        let tell = Mutex::new(tell);
        let server = Server::open(move |asked| {
            if !asked.is_post {
                return Answer(200, "text/html; charset=utf-8", page.into());
            }
            if let Ok(report) = serde_json::from_slice(&asked.body) {
                let _ = locked(&tell).send(report);
            }
            Answer(204, "", vec![])
        })?;
        let address = |question: &str| format!("{}/?{question}", server.address);
        let tabs: Vec<String> = tabs.iter().map(|tab| address(tab)).collect();
        let browser = Browser::open(program, &tabs, &address(&question(&server.address)), unseen)?;
        Ok(Page { browser, _server: server, reports, report: None })
    }

    pub fn has_reported(&mut self) -> bool {
        self.report = self.report.take().or_else(|| self.reports.try_recv().ok());
        self.report.is_some()
    }

    /// Waits for it, as long as there is a browser that it can come from.
    pub fn report(&mut self) -> Done<Value> {
        let end = Instant::now() + PATIENCE;
        loop {
            let may_come = self.browser.is_there() && Instant::now() < end;
            if let Some(report) = self.report.take().or_else(|| self.reports.try_recv().ok()) {
                return Ok(report);
            }
            if !may_come {
                return lost("The page has not reported anything.");
            }
            self.report = self.reports.recv_timeout(Duration::from_millis(200)).ok();
        }
    }
}
