// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! One desktop shared by every AI: it looks, acts in steps, reacts, and works beside the person.
//!
//! An AI sends a plan. LightTravel runs it here, where a step costs milliseconds instead of a round trip: it finds each
//! target by name, waits for it to appear, checks it once more before touching it, and returns the picture after it has
//! settled. The AI works in one window at a time and sees only that one. The person keeps their mouse, their keyboard and
//! all their other windows.
//!
//! Here is who may do something at all: one AI at a time, only after the person has allowed it, and only until they pause
//! or stop it, its app leaves, or the bar goes away. What it does is in seeing.rs, acting.rs and reacting.rs.

use std::collections::{HashSet, VecDeque};
use std::ops::Deref;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_bar::talk::{Answer, Command, Drive, Event, State};
use lighttravel_eyes::{Shot, Unseen};
use lighttravel_hands::Hands;
use lighttravel_windows::Window;
use serde_json::Value;

use crate::asked::{Done, No, halt};
use crate::partner::{LISTEN, Partner};
use crate::parts::{Computer, Eye, Parts};
use crate::reacting::Programs;
use crate::seeing::{View, say};
use crate::{Audit, Halt, locked};

const HARDLY: f64 = 0.3; // with less than this of the AI's window in sight, the person can ask to see it
pub const CLOSED: &str = "The person closed LightTravel.";

/// How long things may take, in seconds.
#[derive(Clone, Copy)]
pub struct Limits {
    pub turn: f64,
    /// Apps give up on a tool after a minute.
    pub plan: f64,
    pub answer: f64,
    /// An AI that says nothing for this long has finished.
    pub quiet: f64,
    /// For an app to show its window.
    pub open: f64,
    /// A window that opens this soon after a step was opened by it.
    pub soon: f64,
    /// A browser that has just started may need seconds until another tab shows.
    pub tab: f64,
    /// The longest that a single call waits for what the person says next.
    pub listens: f64,
    /// When neither of them has said anything for this long, an AI shall not wait any more. Each time that it asks again
    /// costs the person a little of their plan.
    pub silence: f64,
    /// An AI that the person works with may think for this long before it is taken for gone.
    pub thinks: f64,
}

pub const LIMITS: Limits = Limits {
    turn: 3.0,
    plan: 48.0,
    answer: 40.0,
    quiet: 25.0,
    open: 6.0,
    soon: 5.0,
    tab: 5.0,
    listens: 570.0,
    silence: 600.0,
    thinks: 90.0,
};

/// One connected AI app.
#[derive(Clone)]
pub struct Session(Arc<App>);

pub struct App {
    pub who: String,
    /// The processes of the app that the AI lives in.
    pub home: HashSet<u32>,
    allowed: AtomicBool,
    paused: AtomicBool,
    /// The person has stopped it, and it has to listen to them before it does anything else.
    stopped: AtomicBool,
    gone: AtomicBool,
    window: AtomicIsize,
    /// The one before the person wanted something new.
    last: AtomicIsize,
    eye: Mutex<Option<(Window, Arc<dyn Eye>)>>,
    own: Mutex<Own>,
    /// What the person wants, in their own words. Only what they talk to through the bar knows that.
    wish: Mutex<Option<String>>,
    /// What that is about, in a few words for the bar.
    title: Mutex<String>,
}

/// What only its own calls look at.
#[derive(Default)]
pub struct Own {
    /// What the person has allowed for as long as this lasts.
    pub granted: HashSet<String>,
    /// The picture that the AI has.
    pub view: Option<Arc<View>>,
    /// The window that its own one was opened from, and the process that one belongs to.
    pub root: Window,
    pub program: u32,
    /// When it last knew where its keys go: its last picture or click.
    pub sure: f64,
    /// Its AI counts places from 0 to 1000, and gets pictures for which that is right.
    pub square: bool,
    /// The last program it wrote for itself, and where its programs run.
    pub script: Option<String>,
    pub programs: Option<Programs>,
}

impl Deref for Session {
    type Target = App;
    fn deref(&self) -> &App {
        &self.0
    }
}

impl Session {
    pub fn new(who: &str, home: HashSet<u32>) -> Session {
        Session(Arc::new(App {
            who: who.into(),
            home,
            allowed: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            window: AtomicIsize::new(0),
            last: AtomicIsize::new(0),
            eye: Mutex::new(None),
            own: Mutex::default(),
            wish: Mutex::default(),
            title: Mutex::default(),
        }))
    }

    /// For LightTravel's own assistant, and for nothing else. The person has asked LightTravel itself, so it needs no other yes
    /// to begin, and it does everything where they can watch. No app can get here, because this never leaves the program.
    pub fn of_the_person() -> Session {
        let session = Session::new("LightTravel", HashSet::new());
        session.wants("");
        session
    }

    /// From now on it works on this. words: what the person has said or written, and nothing that stood on the screen,
    /// because these words are their yes to what cannot be taken back.
    pub fn wants(&self, words: &str) {
        *locked(&self.wish) = Some(words.to_owned());
        locked(&self.title).clear();
        self.allowed.store(true, SeqCst);
        self.paused.store(false, SeqCst);
        self.last.store(self.last_window().0, SeqCst);
        self.set_window(Window::NONE);
        let mut own = locked(&self.own);
        own.granted.clear();
    }

    /// An AI app knows from the bar what they want now. It goes on where it was, and with what it may always do.
    pub(crate) fn hears(&self, words: &str) {
        *locked(&self.wish) = Some(words.to_owned());
    }

    /// Nothing that they have said before counts any more.
    pub(crate) fn starts_over(&self) {
        *locked(&self.wish) = None;
        self.stopped.store(false, SeqCst);
    }

    /// Whether the person has nothing to say to that.
    pub(crate) fn may_work(&self) -> bool {
        self.allowed.load(SeqCst) && !self.paused.load(SeqCst)
    }

    pub(crate) fn is_gone(&self) -> bool {
        self.gone.load(SeqCst)
    }

    /// They have said more, and that counts as well.
    pub fn wants_more(&self, words: &str) {
        let mut wish = locked(&self.wish);
        *wish = Some(wish.take().map_or(words.to_owned(), |wish| format!("{wish}\n{words}")));
    }

    pub fn set_title(&self, title: &str) {
        *locked(&self.title) = title.to_owned();
    }

    pub(crate) fn wish(&self) -> Option<String> {
        locked(&self.wish).clone()
    }

    pub(crate) fn is(&self, other: &Session) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// The window it works in, or none while it looks at the whole screen.
    pub(crate) fn window(&self) -> Window {
        Window(self.window.load(SeqCst))
    }

    /// The window that it works in, or the one that it has worked in before.
    pub(crate) fn last_window(&self) -> Window {
        let now = self.window();
        if now.is_some() { now } else { Window(self.last.load(SeqCst)) }
    }

    pub(crate) fn set_window(&self, window: Window) {
        self.window.store(window.0, SeqCst);
    }

    /// What looks at that window.
    pub(crate) fn eye(&self, open: impl FnOnce() -> Result<Arc<dyn Eye>, Unseen>) -> Result<Arc<dyn Eye>, Unseen> {
        let (window, mut eye) = (self.window(), locked(&self.eye));
        if let Some((of, eye)) = &*eye
            && *of == window
        {
            return Ok(eye.clone());
        }
        if let Some((_, old)) = eye.take() {
            old.close();
        }
        let new = open()?;
        *eye = Some((window, new.clone()));
        Ok(new)
    }

    /// Stops filming the window. It starts again by itself.
    fn rest(&self) {
        if let Some((_, eye)) = locked(&self.eye).take() {
            eye.close();
        }
    }
}

/// One call of an app, which it can take back.
#[derive(Default)]
pub struct Ticket(AtomicBool);

impl Ticket {
    pub(crate) fn is_cancelled(&self) -> bool {
        self.0.load(SeqCst)
    }
}

/// The right to use the computer, until it is dropped.
pub struct Turn(Arc<Desk>);

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.state().taken = false;
        self.0.changed.notify_all();
    }
}

/// What several threads look at: that of the call, the bar's, and the one that hears Escape.
#[derive(Default)]
struct Shared {
    taken: bool,
    holder: String,
    /// Those that wait for their turn, in their order.
    waiting: VecDeque<u64>,
    tickets: u64,
    driver: Option<Session>,
    /// From an AI's first call until it has been quiet for a while.
    active: bool,
    /// When it has been quiet for long enough, and whether somebody waits for that.
    quiet: Option<Instant>,
    minded: bool,
    reason: String,
    question: Option<(String, Option<Answer>)>,
    resumed: bool,
    shown: State,
    plan: Vec<String>,
    at: usize,
}

/// What a call finds as the one before it has left it. Only whoever has the turn looks at it.
#[derive(Default)]
pub struct Work {
    pub view: Option<Arc<View>>,
    /// How it looked right before the last thing that the hands did.
    pub before: Option<Shot>,
    /// The windows, and the front one, before this step, and when it began.
    pub were_open: HashSet<Window>,
    pub front: Window,
    pub began: f64,
}

/// One desktop shared by every AI.
pub struct Desk {
    me: Weak<Desk>,
    pub(crate) parts: Parts,
    pub(crate) audit: Arc<Audit>,
    pub(crate) record: String,
    pub(crate) limits: Limits,
    /// Set the moment the person steps in.
    pub(crate) stop: Arc<AtomicBool>,
    shared: Mutex<Shared>,
    changed: Condvar,
    /// Held while something is told to the bar, so that nothing old overtakes something new. Comes before shared.
    telling: Mutex<()>,
    work: Mutex<Work>,
    on_escape: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    pub(crate) partner: Partner,
    computer: Option<Arc<Computer>>,
}

/// One call that has its turn.
pub struct Job<'a> {
    pub desk: &'a Desk,
    pub session: &'a Session,
    pub own: MutexGuard<'a, Own>,
    pub work: MutexGuard<'a, Work>,
}

/// Leaves everything tidy when a call is over, however it ends.
struct Ending<'a>(&'a Desk, &'a Session);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        let Ending(desk, session) = self;
        if desk.is_stopped() && !session.paused.load(SeqCst) {
            desk.finish(false);
        }
        desk.begin_quiet(session);
    }
}

impl Desk {
    /// computer: what the parts are, if they are real.
    pub(crate) fn new(
        parts: Parts,
        stop: Arc<AtomicBool>,
        audit: Arc<Audit>,
        computer: Option<Arc<Computer>>,
        limits: Limits,
    ) -> Arc<Desk> {
        parts.bar.stops(stop.clone());
        let record = audit.session("shared-desktop", "local");
        Arc::new_cyclic(|me| Desk {
            me: me.clone(),
            parts,
            audit,
            record,
            limits,
            stop,
            shared: Mutex::default(),
            changed: Condvar::new(),
            telling: Mutex::default(),
            work: Mutex::default(),
            on_escape: Mutex::default(),
            partner: Partner::default(),
            computer,
        })
    }

    pub(crate) fn me(&self) -> Arc<Desk> {
        self.me.upgrade().expect("whoever calls it holds it")
    }

    fn state(&self) -> MutexGuard<'_, Shared> {
        locked(&self.shared)
    }

    // --- calls from an AI -----------------------------------------------------------

    /// look, act, react, show or listen. It comes back when it is done. The answer is the content for MCP.
    pub fn call(&self, session: &Session, tool: &str, args: &Value) -> Result<Vec<Value>, Halt> {
        self.call_with(session, tool, args, &Ticket::default())
    }

    /// The steps of an act while they still come, for LightTravel's own assistant. Also whether all of them worked.
    pub fn act_along(
        &self,
        session: &Session,
        steps: &mut dyn Iterator<Item = Value>,
    ) -> Result<(Vec<Value>, bool), Halt> {
        self.guarded(|| self.with_turn(session, &Ticket::default(), |job| job.act_along(steps)))
    }

    /// The same for a call that can be taken back meanwhile.
    pub(crate) fn call_with(
        &self,
        session: &Session,
        tool: &str,
        args: &Value,
        ticket: &Ticket,
    ) -> Result<Vec<Value>, Halt> {
        if tool == "listen" {
            return self.guarded(|| self.listen(session, args, ticket));
        }
        self.partner_works(session);
        let done = self.guarded(|| self.run(session, tool, args, ticket));
        match (self.meanwhile(session), done) {
            (None, done) => done,
            (Some(words), Ok(content)) => Ok(content.into_iter().chain([say(words)]).collect()),
            (Some(words), Err(Halt(why))) => Err(Halt(format!("{why}\n{words}"))),
        }
    }

    fn guarded<T>(&self, act: impl FnOnce() -> Done<T>) -> Result<T, Halt> {
        let done = catch_unwind(AssertUnwindSafe(act));
        done.unwrap_or(Err(No::Broken("Panic"))).map_err(|no| {
            Halt(match no {
                No::Halt(text) => text,
                No::Unseen(no) => no.text + &no.hint,
                No::Late => problem("Late"),
                No::Broken(what) => problem(what),
            })
        })
    }

    fn run(&self, session: &Session, tool: &str, args: &Value, ticket: &Ticket) -> Done<Vec<Value>> {
        if !["look", "act", "react", "show"].contains(&tool) {
            return halt(format!("LightTravel has no tool called {tool}."));
        }
        self.with_turn(session, ticket, |job| match tool {
            "look" => job.look(args),
            "act" => job.act(args),
            "react" => job.react(args),
            _ => job.show(args),
        })
    }

    pub(crate) fn with_turn<T>(
        &self,
        session: &Session,
        ticket: &Ticket,
        action: impl FnOnce(&mut Job) -> Done<T>,
    ) -> Done<T> {
        let _turn = self.take_turn(&session.who, Some((session, ticket))).map_err(|Halt(text)| No::Halt(text))?;
        let _ending = Ending(self, session);
        self.parts.body.set_home(&session.home);
        self.parts.body.is_wanted(session.wish().is_some());
        let mut job = Job { desk: self, session, own: locked(&session.own), work: locked(&self.work) };
        job.permission()?;
        action(&mut job)
    }

    /// One AI at a time, so that the person can follow what happens.
    pub fn turn(&self, who: &str) -> Result<Turn, Halt> {
        self.take_turn(who, None)
    }

    fn take_turn(&self, who: &str, call: Option<(&Session, &Ticket)>) -> Result<Turn, Halt> {
        let end = Instant::now() + Duration::from_secs_f64(self.limits.turn);
        let mut state = self.state();
        state.tickets += 1;
        let mine = state.tickets;
        state.waiting.push_back(mine);
        loop {
            if !state.taken && state.waiting.front() == Some(&mine) {
                state.waiting.pop_front();
                (state.taken, state.holder) = (true, who.into());
                self.begin(&mut state, call);
                return Ok(Turn(self.me()));
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || call.is_some_and(|(_, ticket)| ticket.is_cancelled()) {
                state.waiting.retain(|ticket| *ticket != mine);
                self.changed.notify_all(); // the next one may be the first now
                return Err(Halt(format!("{} is using the computer. Try again when it is done.", state.holder)));
            }
            state = self.changed.wait_timeout(state, left).unwrap_or_else(|broken| broken.into_inner()).0;
        }
    }

    /// In the same moment as the turn, so that nothing that ends this call gets lost in between.
    fn begin(&self, state: &mut Shared, call: Option<(&Session, &Ticket)>) {
        state.reason.clear();
        self.stop.store(false, SeqCst); // that was for the one before
        if let Some((session, ticket)) = call {
            (state.driver, state.active, state.quiet) = (Some(session.clone()), true, None);
            if session.gone.load(SeqCst) {
                self.interrupt(state, "The app disconnected.");
            } else if ticket.is_cancelled() {
                self.interrupt(state, "The app cancelled this.");
            }
        }
        if !self.parts.bar.is_there() {
            self.interrupt(state, CLOSED);
        }
    }

    /// The person has stopped their own assistant.
    pub fn halt(&self, session: &Session) {
        let mut state = self.state();
        if state.driver.as_ref().is_some_and(|driver| driver.is(session)) {
            self.interrupt(&mut state, "The person stopped you.");
        }
    }

    /// The AI is done or gone: fold the bar away.
    pub fn finish(&self, done: bool) {
        self.finish_if(done, |_| true);
    }

    /// The same for one of them, which must not fold away what another one does.
    pub fn finish_own(&self, session: &Session, done: bool) {
        self.finish_if(done, |state| state.driver.as_ref().is_some_and(|driver| driver.is(session)));
    }

    fn finish_if(&self, done: bool, still: impl FnOnce(&Shared) -> bool) {
        let alone = locked(&self.telling);
        let (driver, plan, at) = {
            let mut state = self.state();
            if !still(&state) {
                return;
            }
            state.active = false;
            state.shown = if done { State::Done } else { State::Nobody };
            (state.driver.clone(), std::mem::take(&mut state.plan), std::mem::take(&mut state.at))
        };
        let last = driver.as_ref().filter(|_| done).map(|driver| self.drive_of(driver, State::Done, plan, at));
        self.parts.bar.send(Command::Drive(last.unwrap_or_default()));
        drop(alone);
        if let Some(driver) = driver {
            driver.rest();
        }
        self.parts.body.back(Window::NONE, false);
    }

    /// After a while without another call, the AI has finished.
    pub(crate) fn begin_quiet(&self, session: &Session) {
        // Whoever takes their time for the person says nothing for a while, and LightTravel knows itself when that is over.
        let is_slow = self.partner.is(session) || session.wish().is_some();
        let after = if is_slow { self.limits.thinks } else { self.limits.quiet };
        let mut state = self.state();
        state.quiet = Some(Instant::now() + Duration::from_secs_f64(after));
        if std::mem::replace(&mut state.minded, true) {
            return;
        }
        let me = self.me.clone();
        thread::spawn(move || {
            while let Some(desk) = me.upgrade() {
                let left = {
                    let mut state = desk.state();
                    let left = state.quiet.map(|end| end.saturating_duration_since(Instant::now()));
                    state.minded = left.is_some_and(|left| !left.is_zero());
                    left
                };
                match left {
                    None => return,
                    Some(Duration::ZERO) => {
                        let over = |state: &Shared| state.quiet.is_some_and(|end| end <= Instant::now());
                        desk.finish_if(false, over);
                        desk.partner_is_there();
                        return;
                    }
                    Some(left) => {
                        drop(desk);
                        thread::sleep(left.min(Duration::from_secs(1)));
                    }
                }
            }
        });
    }

    pub fn is_at_work(&self) -> bool {
        self.state().active
    }

    /// The app disconnected.
    pub(crate) fn leave(&self, session: &Session) {
        session.gone.store(true, SeqCst);
        self.partner_leaves(session);
        {
            let mut state = self.state();
            if state.driver.as_ref().is_some_and(|driver| driver.is(session)) {
                self.interrupt(&mut state, "The app disconnected.");
            }
        }
        self.finish_if(false, |state| state.driver.as_ref().is_some_and(|driver| driver.is(session)));
        self.state().driver.take_if(|driver| driver.is(session));
        session.rest();
    }

    /// The hands themselves, for LightTravel's own assistant.
    pub fn hands(&self) -> &Hands {
        &self.computer.as_ref().expect("only a desk with made-up parts has none").hands
    }

    // --- the person -----------------------------------------------------------------

    /// Escape was held: for LightTravel's own assistant.
    pub fn on_escape(&self, hears: Box<dyn Fn() + Send + Sync>) {
        *locked(&self.on_escape) = Some(hears.into());
    }

    /// Escape was held. This comes on a thread of its own, before anything else can happen.
    pub(crate) fn escaped(&self) {
        let paused = {
            let mut state = self.state();
            match state.driver.clone().filter(|_| state.active) {
                // What they talk to does not wait to go on: it does that with their next words.
                Some(driver) if driver.wish().is_some() => {
                    driver.stopped.store(self.partner.is(&driver), SeqCst);
                    self.interrupt(&mut state, "The person stopped you.");
                    false
                }
                Some(driver) => {
                    driver.paused.store(true, SeqCst);
                    state.resumed = false;
                    self.interrupt(&mut state, "The person paused you.");
                    true
                }
                None => false,
            }
        };
        if paused {
            self.parts.bar.send(Command::Rest);
            self.tell(State::Paused);
            return;
        }
        let hears = locked(&self.on_escape).clone();
        if let Some(hears) = hears {
            hears();
        }
    }

    /// The app no longer wants what it asked for.
    pub(crate) fn cancel(&self, session: &Session, ticket: &Ticket) {
        ticket.0.store(true, SeqCst);
        let mut state = self.state();
        if state.driver.as_ref().is_some_and(|driver| driver.is(session)) {
            self.interrupt(&mut state, "The app cancelled this.");
        }
        self.changed.notify_all();
    }

    pub(crate) fn close(&self) {
        self.interrupt(&mut self.state(), CLOSED);
    }

    /// Nothing more is clicked or typed from this moment on.
    fn interrupt(&self, state: &mut Shared, reason: &str) {
        state.reason = reason.into();
        self.stop.store(true, SeqCst);
        self.changed.notify_all();
    }

    /// What the person pressed on the bar.
    pub(crate) fn on_event(&self, event: &Event) {
        match event {
            Event::Away => return self.partner_goes(),
            Event::UserText { text } if !self.parts.bar.is_assistant() => {
                if !self.pass_on(text, text) {
                    self.show_person("Nobody listens here any more. Write to your AI app in its own window.");
                }
                return;
            }
            _ => {}
        }
        let mut state = self.state();
        match event {
            Event::DriveAnswer { id, answer } => {
                if let Some((asked, said @ None)) = &mut state.question
                    && asked == id
                {
                    *said = Some(*answer);
                }
            }
            Event::DriveShow => {
                let Some(window) = state.driver.as_ref().map(|driver| driver.window()) else { return };
                let desk = self.me();
                thread::spawn(move || desk.bring_up(window));
            }
            Event::DriveResume => {
                if let Some(driver) = &state.driver {
                    driver.paused.store(false, SeqCst);
                    state.resumed = true;
                }
            }
            Event::DriveStop => {
                if let Some(driver) = &state.driver {
                    // One that they talk to only has to listen again.
                    let listens = self.partner.is(driver);
                    driver.allowed.store(listens, SeqCst);
                    driver.stopped.store(listens, SeqCst);
                    driver.paused.store(false, SeqCst);
                    state.resumed = true;
                    self.interrupt(&mut state, "The person stopped you.");
                }
            }
            _ => return,
        }
        self.changed.notify_all();
    }

    /// Whether the person has ended what was going on.
    pub fn is_stopped(&self) -> bool {
        self.stop.load(SeqCst) || !self.parts.bar.is_there()
    }

    pub(crate) fn why(&self) -> String {
        let (reason, driver) = {
            let state = self.state();
            (state.reason.clone(), state.driver.clone())
        };
        let reason = if reason.is_empty() { CLOSED } else { &reason };
        match driver {
            Some(driver) if self.partner.is(&driver) => format!("{reason} {LISTEN}"),
            _ => format!("{reason} Stop, and ask them before you do anything else."),
        }
    }

    pub(crate) fn check(&self) -> Done<()> {
        if self.is_stopped() {
            return halt(self.why());
        }
        if self.parts.windows.is_locked() {
            return halt("The computer is locked, so nothing on it reacts. Wait for the person.");
        }
        Ok(())
    }

    /// Waits until ready() knows something, or until the time is up. Whatever changes here wakes it at once.
    fn wait<T>(&self, seconds: f64, mut ready: impl FnMut(&Shared) -> Option<T>) -> Option<T> {
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        let mut state = self.state();
        loop {
            if let Some(known) = ready(&state) {
                return Some(known);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            // Nothing here says so when the bar goes away without a word, so look now and then.
            let left = left.min(Duration::from_millis(100));
            state = self.changed.wait_timeout(state, left).unwrap_or_else(|broken| broken.into_inner()).0;
        }
    }

    /// Lets some time pass, unless something ends this call before.
    pub(crate) fn pause(&self, seconds: f64) -> Done<()> {
        let end = self.parts.eyes.now() + seconds;
        loop {
            self.check()?;
            let left = end - self.parts.eyes.now();
            if left <= 0.0 {
                return Ok(());
            }
            self.wait(left.min(0.03), |_| self.is_stopped().then_some(()));
        }
    }

    // --- what the bar shows ---------------------------------------------------------

    pub(crate) fn set_plan(&self, plan: Vec<String>, at: usize) {
        let mut state = self.state();
        (state.plan, state.at) = (plan, at);
    }

    pub(crate) fn set_at(&self, at: usize) {
        self.state().at = at;
    }

    pub(crate) fn at(&self) -> usize {
        self.state().at
    }

    fn drive_of(&self, driver: &Session, shown: State, steps: Vec<String>, at: usize) -> Drive {
        let (windows, window) = (&self.parts.windows, driver.window());
        Drive {
            who: driver.who.clone(),
            title: locked(&driver.title).clone(),
            state: shown,
            steps,
            at,
            hidden: windows.is_open(window) && windows.visible_share(window) < HARDLY,
            programs: driver.home.iter().copied().chain([windows.program_of(window)]).collect(),
            ..Drive::default()
        }
    }

    /// Shows what the AI is doing.
    pub(crate) fn tell(&self, shown: State) {
        self.tell_more(shown, |drive| drive);
    }

    fn tell_more(&self, shown: State, more: impl FnOnce(Drive) -> Drive) {
        let _alone = locked(&self.telling);
        if shown == State::Working && self.is_stopped() {
            return; // or the button to go on would be gone from under the hand of who has just paused it
        }
        let (driver, plan, at) = {
            let mut state = self.state();
            state.shown = shown;
            (state.driver.clone(), state.plan.clone(), state.at)
        };
        let driver = driver.unwrap_or_else(|| Session::new("", HashSet::new()));
        self.parts.bar.send(Command::Drive(more(self.drive_of(&driver, shown, plan, at))));
    }

    fn fold(&self) {
        let _alone = locked(&self.telling);
        self.parts.bar.send(Command::Drive(Drive::default()));
    }

    /// The window the AI works in has come into sight, or gone out of it.
    pub(crate) fn refresh(&self) {
        let works = {
            let state = self.state();
            state.active && state.shown == State::Working
        };
        if works {
            self.tell(State::Working);
        }
    }

    /// The person wants to see what the AI is doing.
    fn bring_up(&self, window: Window) {
        if self.parts.windows.is_open(window) {
            self.parts.body.back(window, true);
            self.parts.windows.raise_window(window);
            self.refresh();
        }
    }

    // --- its questions --------------------------------------------------------------

    /// Comes back when the person allows it. Anything else ends the call.
    fn ask(&self, session: &Session, own: &mut Own, kind: &str, question: &str, detail: &str, card: State) -> Done<()> {
        static COUNT: AtomicU64 = AtomicU64::new(1);
        if own.granted.contains(kind) {
            return Ok(());
        }
        let id = COUNT.fetch_add(1, SeqCst).to_string();
        self.state().question = Some((id.clone(), None));
        self.tell_more(card, |drive| Drive { question: question.into(), detail: detail.into(), id, ..drive });
        // Nothing but an answer on the card itself is a yes.
        let answered = self.wait(self.limits.answer, |state| match &state.question {
            _ if self.is_stopped() => Some(Answer::Deny),
            Some((_, answer)) => *answer,
            None => Some(Answer::Deny),
        });
        self.state().question = None;
        let is_theirs = session.wish().is_some();
        let Some(answer) = answered else {
            if is_theirs {
                self.interrupt(&mut self.state(), "The person has not answered.");
            }
            self.fold();
            return if self.parts.windows.in_full_screen(&session.home) {
                // Where the bar does not disturb them.
                halt(
                    "The person uses something in full screen, such as a game or a film, so LightTravel keeps its question \
                     until they are done. Call this again later.",
                )
            } else {
                halt(
                    "The person has not answered the question at the top of their screen. Ask them to look there, then \
                     call this again.",
                )
            };
        };
        self.check()?; // it was paused or stopped, or the app left
        match answer {
            Answer::Deny => {
                if is_theirs {
                    self.interrupt(&mut self.state(), "The person said no."); // that ends all of it
                }
                self.finish(false);
                let next = if self.partner.is(session) { LISTEN } else { "Do not try it another way." };
                return halt(format!("The person said no. {next}"));
            }
            Answer::Always if !kind.is_empty() => _ = own.granted.insert(kind.into()),
            Answer::Always | Answer::Allow => {}
        }
        self.tell(State::Working);
        Ok(())
    }
}

impl Job<'_> {
    fn permission(&mut self) -> Done<()> {
        let (desk, session) = (self.desk, self.session);
        desk.check()?;
        if session.stopped.load(SeqCst) {
            return halt(format!("The person stopped you. {LISTEN}"));
        }
        if session.paused.load(SeqCst) {
            desk.tell(State::Paused);
            let go_on = desk.wait(desk.limits.answer, |state| (state.resumed || desk.is_stopped()).then_some(()));
            if go_on.is_none() {
                return halt("The person has paused you. Ask them before going on.");
            }
            desk.check()?; // they may have stopped it instead
        }
        if !session.allowed.load(SeqCst) {
            let question = format!("Let {} use this computer?", session.who);
            let detail = "It can see your screen, click and type. Keep using your mouse and your other windows. Hold Esc to \
                          pause it.";
            desk.ask(session, &mut self.own, "", &question, detail, State::Ask)?;
            session.allowed.store(true, SeqCst);
        }
        Ok(())
    }

    /// What needs the person's OK, although they have allowed this AI to work.
    pub fn review(&mut self, kind: &str, question: &str, detail: &str) -> Done<()> {
        self.desk.ask(self.session, &mut self.own, kind, question, detail, State::Review)
    }
}

/// What an AI reads when something went wrong inside of LightTravel.
fn problem(what: &str) -> String {
    lighttravel_settings::log::note(&format!("A tool failed: {what}"));
    format!("LightTravel hit a problem ({what}). Look at the screen again before going on.")
}

#[cfg(test)]
impl Desk {
    pub fn waiting(&self) -> usize {
        self.state().waiting.len()
    }
}

#[cfg(test)]
impl Session {
    pub fn allow(&self) {
        self.allowed.store(true, SeqCst);
    }
    pub fn is_allowed(&self) -> bool {
        self.allowed.load(SeqCst)
    }
    pub fn set_paused(&self) {
        self.paused.store(true, SeqCst);
    }
    pub fn is_paused(&self) -> bool {
        self.paused.load(SeqCst)
    }
    pub fn own(&self) -> MutexGuard<'_, Own> {
        locked(&self.own)
    }
}
