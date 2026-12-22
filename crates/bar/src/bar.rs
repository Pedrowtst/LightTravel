// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Lightsuit's one control: a bar of glass that changes shape instead of opening windows.
//!
//! It never narrates. A helmet sits in the bar, and what the AI does is visible in its light, which
//! leaves the visor, touches things on the screen and comes home.
//! Words appear only when a person has to answer, or asks to see the plan by pointing at it.
//!
//! This file knows no windows and no graphics card. It gets what the person and the rest of
//! Lightsuit do, decides what to show and where, and leaves behind what it wants to happen.

use std::rc::Rc;

use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::area::Rect;
use crate::field::{Field, Go, LETTERS};
use crate::motion::Of::*;
use crate::stage::Stage;
use crate::talk::{Answer, App, Drive, Event, News, State};
use crate::text::{Font, Fonts, Wrap};

pub const STAGE_WIDTH: i32 = 620;
pub const TOP: i32 = 12; // space above the bar
pub const BAR: i32 = 48; // heights
pub const PILL: i32 = 42;
pub const CARD: i32 = 420; // a card: its width, and where its words start
pub const WORDS: i32 = 62;
pub const ROW: i32 = 38; // one app in the list
pub const FIELD_EDGE: f64 = 2.0; // the space inside of the field on its left and right
const SHOW: i32 = 54; // the button that brings the window of an AI into sight
const TOO_SOON: f64 = 0.35; // a card has only just appeared under a hand that meant something else
const FADE: f64 = 0.23;
const TIP_AFTER: f64 = 0.7;

/// What the bar shows. Each has its own size, words and buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Hidden,
    Ready,
    Voice,
    Busy,
    Plan,
    Review,
    Ask,
    Apps,
    Key,
    Paused,
    Trouble,
    News,
    Done,
}

impl View {
    pub fn is_card(self) -> bool {
        matches!(self, View::Review | View::Ask | View::Apps | View::Key | View::News)
    }
}

/// What can be pressed or written into, in the order in which Tab goes through it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Control {
    Field,
    Mic,
    Close,
    Stop,
    Allow,
    Always,
    Deny,
    Resume,
    Reveal,
    App(usize),
}

/// What the person does. Places are in the units of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// The bar has got the keyboard, or lost it.
    Active(bool),
    Move((f64, f64)),
    Leave,
    /// again: 1 for a click, 2 for a double click and 3 for one more.
    Press {
        at: (f64, f64),
        again: u32,
        shift: bool,
    },
    Release((f64, f64)),
    Menu((f64, f64)),
    Key {
        key: VIRTUAL_KEY,
        shift: bool,
        ctrl: bool,
    },
    KeyUp(VIRTUAL_KEY),
    Text(String),
    /// What an input method is writing, and where its caret is. Nothing when it has finished.
    Draft(Option<(Vec<u16>, usize)>),
    Paste(String),
    Close,
}

/// What has to happen outside of the bar.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Say(Event),
    /// Take the keyboard.
    Activate,
    /// Give it back to the window that had it.
    GiveBack,
    Copy(String),
    /// The person wants to paste.
    Paste,
    /// The menu of the text field, at this place.
    Menu((f64, f64)),
}

/// What the mouse pointer looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pointer {
    #[default]
    Arrow,
    Hand,
    Text,
}

/// The words of a card about updates, and which of its buttons fit.
struct NewsWords {
    title: &'static str,
    detail: &'static str,
    allow: &'static str,
    always: &'static str,
    deny: &'static str,
}

fn news_words(news: News) -> NewsWords {
    let words = |title, detail, allow, always, deny| NewsWords { title, detail, allow, always, deny };
    match news {
        News::New => words(
            "Lightsuit {} is out",
            "Updating takes a moment. Your settings stay, and your AI apps stay connected.",
            "Update",
            "What is new",
            "Not now",
        ),
        News::Source => words(
            "Lightsuit {} is out",
            "This one runs from its source code, so bring it up to date with git pull and uv sync.",
            "Done",
            "What is new",
            "",
        ),
        News::Busy => words("Updating Lightsuit", "", "", "", "Hide"),
        News::Wait => words("Lightsuit {} is ready", "It starts as soon as the AI has finished.", "", "", "Hide"),
        News::Done => words("Lightsuit is up to date again", "This is version {}.", "Done", "What is new", ""),
        News::Same => words("Lightsuit is up to date", "Version {} is the newest one.", "Done", "", ""),
        News::Trouble => words("Lightsuit has not changed", "", "Done", "", ""),
    }
}

const ABOUT_APPS: &str = "They can then use this computer while you watch. Lightsuit asks you each time one starts.";
const ABOUT_NO_APPS: &str = "No AI app was found on this computer yet. Any app that speaks MCP can use Lightsuit.";
const ABOUT_THE_KEY: &str = "This needs a key from Google AI Studio. A free one costs nothing. While you use it, Google \
    receives your screen and your voice, and may use them to improve its products on the free plan.";

pub struct Bar {
    pub fonts: Rc<Fonts>,
    pub stage: Stage,
    pub now: f64, // seconds, on whatever clock the owner of the bar has
    pub wishes: Vec<Wish>,

    pub assistant: bool, // the person can talk to it. Else it appears only while an AI works
    pub busy: bool,
    pub sharing: bool,
    pub drive: Drive,
    pub trouble: String,
    pub apps: Vec<App>,
    pub quiet: bool, // the person plays or watches something in full screen
    pub closed: bool,
    pub light: bool, // dark words on light glass
    pub level: f64,
    mic_on: bool,
    mic_was_set: bool,
    approval: Option<(String, String)>, // its number, and the question
    card: Option<View>,                 // what the person opened: apps, key, or news about updates
    news: (News, String, String),       // which, about which version, and what else there is to say
    apps_note: String,
    asked: Vec<bool>, // for each app, whether its button waits for an answer

    pub view: View,
    pub place: (i32, i32), // of its stage, a part of the screen that is wider than any bar
    pub bar: Rect,         // and where the bar is in there
    pub shown: Vec<(Control, Rect)>,
    pub field: Field,
    screen: Rect,
    home: Option<(i32, i32)>, // where to return after stepping aside
    changed_at: f64,
    fade_from: f64,

    pub active: bool, // it has the keyboard
    pub focus: Option<Control>,
    pub under: Option<Control>, // the mouse
    pub down: Option<Control>,
    under_since: f64,
    hovered: bool,
    field_waits: bool,   // a card took the field away while the person was writing
    pub selecting: bool, // with the mouse
    drag: Option<((f64, f64), (i32, i32))>,
    pub caret_from: f64, // when the caret last did something, because it blinks from then on

    done_at: Option<f64>,
    left_at: Option<f64>,
}

impl Bar {
    pub fn new(fonts: Rc<Fonts>, screen: Rect, scale: f64, assistant: bool) -> Bar {
        let mut bar = Bar {
            fonts,
            stage: Stage::new(scale),
            now: 0.0,
            wishes: vec![],
            assistant,
            busy: false,
            sharing: false,
            drive: Drive::default(),
            trouble: String::new(),
            apps: vec![],
            quiet: false,
            closed: false,
            light: false,
            level: 0.0,
            mic_on: false,
            mic_was_set: false,
            approval: None,
            card: None,
            news: Default::default(),
            apps_note: String::new(),
            asked: vec![],
            view: View::Hidden,
            place: (screen.center().0 - STAGE_WIDTH / 2, screen.y),
            bar: Rect::default(),
            shown: vec![],
            field: Field::new("Ask anything", false),
            screen,
            home: None,
            changed_at: 0.0,
            fade_from: 0.0,
            active: false,
            focus: None,
            under: None,
            down: None,
            under_since: 0.0,
            hovered: false,
            field_waits: false,
            selecting: false,
            drag: None,
            caret_from: 0.0,
            done_at: None,
            left_at: None,
        };
        bar.sync();
        bar
    }

    fn say(&mut self, event: Event) {
        self.wishes.push(Wish::Say(event));
    }

    // --- what to show ---------------------------------------------------------------

    fn pick_view(&self) -> View {
        if self.approval.is_some() {
            return View::Review;
        }
        if self.quiet && matches!(self.card, None | Some(View::News)) {
            return View::Hidden; // what nobody asked for can wait
        }
        match self.drive.state {
            State::Ask => return View::Ask,
            State::Review => return View::Review,
            State::Paused => return View::Paused,
            State::Done => return View::Done,
            State::Working if self.hovered && !self.drive.steps.is_empty() => return View::Plan,
            State::Working => return View::Busy,
            State::Nobody => {}
        }
        if let Some(card) = self.card {
            return card;
        }
        if !self.assistant || self.closed {
            return View::Hidden;
        }
        if !self.trouble.is_empty() {
            return View::Trouble;
        }
        let writing = !self.field.is_empty() || (self.active && self.focus == Some(Control::Field));
        match (writing, self.mic_on, self.busy) {
            (false, true, true) => View::Busy,
            (false, true, false) => View::Voice,
            _ => View::Ready, // also while working, so a task can be redirected by typing
        }
    }

    /// Whether there is anything to show, or would be if the person did not play or watch something.
    pub fn has_something(&self) -> bool {
        self.view != View::Hidden || self.drive.state != State::Nobody || self.card.is_some() || self.assistant
    }

    fn sync(&mut self) {
        let view = self.pick_view();
        let changed = view != self.view;
        self.view = view;
        if changed {
            (self.changed_at, self.fade_from) = (self.now, self.now);
            self.dress();
        }
        self.lay_out();
    }

    /// The same field serves for a request and for a key, and one never shows up in the other.
    fn dress(&mut self) {
        let secret = self.view == View::Key;
        if self.field.secret != secret {
            self.field = Field::new(if secret { "Paste your key here" } else { "Ask anything" }, secret);
        }
    }

    /// How visible the words are. They appear while the glass is still on its way.
    pub fn veil(&self) -> f64 {
        let left = 1.0 - ((self.now - self.fade_from) / FADE).clamp(0.0, 1.0);
        if self.view == View::Hidden { 0.0 } else { 1.0 - left * left * left }
    }

    fn lay_out(&mut self) {
        let view = self.view;
        let (w, h) = self.size();
        let x = (STAGE_WIDTH - w) / 2;
        self.bar = if view == View::Hidden { Rect::default() } else { Rect::new(x, TOP, w, h) };
        let (right, middle) = (x + w, TOP + h / 2);
        let mut shown = vec![];
        match view {
            View::Ready => {
                let mut edge = right - 9;
                let bare = self.hovered && !self.busy && self.field.is_empty();
                for (control, there) in [(Control::Stop, self.busy), (Control::Mic, true), (Control::Close, bare)] {
                    if there {
                        shown.push((control, Rect::new(edge - 32, middle - 16, 32, 32)));
                        edge -= 34;
                    }
                }
                shown.push((Control::Field, Rect::new(x + 44, TOP + 5, edge - x - 48, h - 10)));
            }
            View::Busy | View::Voice | View::Plan => {
                shown.push((Control::Stop, Rect::new(right - 37, TOP + PILL / 2 - 14, 28, 28)));
                if self.drive.hidden && view != View::Voice {
                    shown.push((Control::Reveal, Rect::new(right - 43 - SHOW, TOP + PILL / 2 - 13, SHOW, 26)));
                }
            }
            View::Trouble => shown.push((Control::Close, Rect::new(right - 40, middle - 16, 32, 32))),
            View::Paused => {
                shown.push((Control::Close, Rect::new(right - 40, middle - 15, 30, 30)));
                shown.push((Control::Resume, Rect::new(right - 40 - 92, middle - 15, 88, 30)));
            }
            View::Hidden | View::Done => {}
            _ => {
                let (y, mut edge, words) = (TOP + h - 50, right - 16, self.words());
                if view == View::Apps {
                    for i in 0..self.apps.len() {
                        let top = TOP + words + i as i32 * ROW;
                        shown.push((Control::App(i), Rect::new(edge - 104, top + (ROW - 30) / 2, 104, 30)));
                    }
                }
                if view == View::Key {
                    shown.push((Control::Field, Rect::new(x + WORDS + 12, TOP + words + 2, CARD - WORDS - 40, 34)));
                }
                let always = match view {
                    View::Review => 148,
                    View::News => 112,
                    _ => 96,
                };
                for (control, width) in [(Control::Allow, 84), (Control::Always, always), (Control::Deny, 88)] {
                    if self.offers(control) {
                        shown.push((control, Rect::new(edge - width, y, width, 34)));
                        edge -= width + 8;
                    }
                }
            }
        }
        shown.sort_by_key(|(control, _)| *control);
        self.shown = shown;
        self.keep_focus();
        self.mold();
    }

    /// Which answers a card has.
    fn offers(&self, control: Control) -> bool {
        let news = news_words(self.news.0);
        match (self.view, control) {
            (View::News, Control::Allow) => !news.allow.is_empty(),
            (View::News, Control::Always) => !news.always.is_empty(),
            (View::News, Control::Deny) => !news.deny.is_empty(),
            (View::Review, Control::Always) => self.approval.is_none(),
            (View::Ask, Control::Always) | (View::Apps, Control::Always | Control::Deny) => false,
            _ => true,
        }
    }

    /// The keyboard never ends up on a button that has just appeared under it. When a card that took
    /// the field away is gone again, the person can go on writing.
    fn keep_focus(&mut self) {
        let Some(focus) = self.focus else {
            if self.field_waits && self.rect_of(Control::Field).is_some() {
                self.field_waits = false;
                self.focus = Some(Control::Field);
            }
            return;
        };
        if self.rect_of(focus).is_none() {
            self.field_waits |= focus == Control::Field;
            self.focus = None;
            self.field.draft = None;
        }
    }

    fn size(&self) -> (i32, i32) {
        let advance = |text: &str| self.fonts.advance(text, Font::Text(15));
        let more = if self.drive.hidden { SHOW + 8 } else { 0 };
        match self.view {
            View::Ready => {
                let typed = self.fonts.advance(&self.field.shown().0, LETTERS);
                ((typed + 136).clamp(320, 580), BAR)
            }
            View::Busy => (advance(self.name()) + 100 + more, PILL),
            View::Voice => (142, PILL),
            View::Done => (80, PILL),
            View::Plan => {
                let widest = self.drive.steps.iter().map(|s| advance(&step_text(s))).max().unwrap_or(0);
                let wide = (widest + 84).max(advance(self.name()) + 120 + more).max(230);
                (wide.min(440), 50 + 28 * self.drive.steps.len() as i32 + 8)
            }
            View::Paused => (advance(&self.title()) + 202, BAR),
            View::Trouble => ((advance(&self.trouble) + 104).min(580), BAR),
            View::Hidden => (40, 40),
            View::Apps => (CARD, self.words() + self.apps.len() as i32 * ROW + 10 + 58),
            View::Key => (CARD, self.words() + 40 + 58),
            View::Review | View::Ask | View::News => (CARD, self.words() + 58),
        }
    }

    /// How far down a card its title and explanation reach.
    pub fn words(&self) -> i32 {
        let detail = self.measure(&self.detail(), Font::Text(14));
        24 + self.measure(&self.title(), Font::Title) + if detail > 0 { detail + 5 } else { 0 } + 12
    }

    pub fn measure(&self, text: &str, font: Font) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let words = self.fonts.lay_out(text, font, Wrap::Words, (CARD - WORDS - 22) as f64);
        words.map_or(0, |w| w.height.ceil() as i32).min(132)
    }

    pub fn name(&self) -> &str {
        if self.drive.who.is_empty() { "Lightsuit" } else { &self.drive.who }
    }

    pub fn title(&self) -> String {
        if let Some((_, question)) = &self.approval {
            return question.clone();
        }
        match self.view {
            View::News => news_words(self.news.0).title.replace("{}", &self.news.1),
            View::Paused => "Paused".to_owned(),
            View::Apps => "Connect your AI apps".to_owned(),
            View::Key => "Talk to Lightsuit with Gemini".to_owned(),
            _ => self.drive.question.clone(),
        }
    }

    pub fn detail(&self) -> String {
        match self.view {
            View::Apps if !self.apps_note.is_empty() => self.apps_note.clone(),
            View::Apps if self.apps.is_empty() => ABOUT_NO_APPS.to_owned(),
            View::Apps => ABOUT_APPS.to_owned(),
            View::News if !self.news.2.is_empty() => self.news.2.clone(),
            View::News => news_words(self.news.0).detail.replace("{}", &self.news.1),
            _ if self.approval.is_some() => String::new(),
            View::Key => ABOUT_THE_KEY.to_owned(),
            _ => self.drive.detail.clone(),
        }
    }

    /// What is written on a button.
    pub fn label(&self, control: Control) -> String {
        let news = news_words(self.news.0);
        let words = match (control, self.view) {
            (Control::Mic, _) => "\u{e720}",
            (Control::Close, _) => "\u{e711}",
            (Control::Allow, View::News) => news.allow,
            (Control::Allow, View::Apps) => "Done",
            (Control::Allow, View::Key) => "Save",
            (Control::Allow, _) => "Allow",
            (Control::Always, View::News) => news.always,
            (Control::Always, View::Key) => "Get a key",
            (Control::Always, _) => "Allow all like this",
            (Control::Deny, View::News) => news.deny,
            (Control::Deny, _) => "Not now",
            (Control::Resume, _) => "Continue",
            (Control::Reveal, _) => "Show",
            (Control::App(i), _) if self.asked[i] => "…",
            (Control::App(i), _) => match (self.apps[i].key.as_str(), self.apps[i].on) {
                ("voice", true) => "Change key",
                ("voice", false) => "Add a key",
                (_, true) => "Disconnect",
                (_, false) => "Connect",
            },
            (Control::Field | Control::Stop, _) => "",
        };
        words.to_owned()
    }

    /// What a control is called for people who do not see it.
    pub fn description(&self, control: Control) -> String {
        let words = match control {
            Control::Field => "Ask Lightsuit or type an instruction",
            Control::Mic if self.mic_on => "Mute microphone",
            Control::Mic => "Turn on microphone",
            Control::Close => "Close Lightsuit",
            Control::Stop => "Stop",
            Control::Allow => "Allow",
            Control::Always => "Allow for this task",
            Control::Deny => "Do not allow",
            Control::Resume => "Let the AI continue",
            Control::Reveal => "Show the window the AI works in",
            Control::App(i) => return format!("{}: {}", self.label(control), self.apps[i].name),
        };
        words.to_owned()
    }

    /// What appears beside the mouse after a moment, when the bar has the keyboard.
    pub fn tip(&self) -> Option<String> {
        let control = self.under?;
        let none = matches!(control, Control::Field | Control::App(_));
        if none || !self.active || self.now - self.under_since < TIP_AFTER {
            return None;
        }
        let shortcut = if control == Control::Mic && self.mic_was_set { "  (Ctrl+D)" } else { "" };
        Some(self.description(control) + shortcut)
    }

    pub fn rect_of(&self, control: Control) -> Option<Rect> {
        self.shown.iter().find(|(c, _)| *c == control).map(|(_, rect)| *rect)
    }

    /// Whether a button can be pressed now.
    pub fn works(&self, control: Control) -> bool {
        !matches!(control, Control::App(i) if self.asked[i])
    }

    // --- glass ----------------------------------------------------------------------

    /// Gives the glass its new shape. It flows there from whatever it was.
    fn mold(&mut self) {
        let (k, view, r) = (self.stage.scale, self.view, self.bar);
        let busy = matches!(view, View::Busy | View::Plan) || self.busy;
        let driving = self.drive.state != State::Nobody;
        let stage = &mut self.stage;
        if view == View::Hidden {
            let x = (self.place.0 as f64 + STAGE_WIDTH as f64 / 2.0) * k;
            (stage.busy, stage.driving, stage.home_in) = (false, false, 0.0);
            stage.cursor.go_home();
            stage.bar.to(0.30, 0.95, &[(W, 34.0 * k), (H, 34.0 * k), (Y, -30.0 * k), (X, x)]);
            stage.bar.to(0.34, 0.95, &[(Opacity, 0.0)]);
            (stage.inset.goal, stage.drop.goal) = (17.0 * k, 17.0 * k);
            return;
        }
        let x = ((self.place.0 + r.center().0) as f64 + 0.5) * k;
        let y = ((self.place.1 + r.center().1) as f64 + 0.5) * k;
        let half = r.h as f64 / 2.0;
        let card = view.is_card() || view == View::Plan;
        let radius = if card { 26.0 } else { half } * k;
        let (frost, depth) = if card { (11.0, 22.0 * k) } else { (6.0, 17.0 * k) };
        let inset = match view {
            View::Plan => PILL as f64 / 2.0,
            _ if card => 36.0,
            _ => half,
        } * k;
        let bar = &mut stage.bar;
        if bar[Opacity] < 0.02 {
            // arrive as a drop falling from the top edge
            bar.jump(&[(X, x), (Y, -22.0 * k), (W, 34.0 * k), (H, 34.0 * k), (Radius, 17.0 * k), (Opacity, 1.0)]);
            (stage.inset.x, stage.drop.x) = (17.0 * k, 17.0 * k);
        }
        bar.to(0.38, 0.80, &[(X, x), (Y, y), (W, r.w as f64 * k), (H, r.h as f64 * k)]);
        bar.to(0.30, 0.95, &[(Radius, radius), (Frost, frost), (Depth, depth), (Opacity, 1.0)]);
        bar.to(0.30, 0.95, &[(Tint, if card { 1.35 } else { 1.0 })]);
        (stage.inset.goal, stage.drop.goal) = (inset, inset);
        (stage.busy, stage.driving) = (busy, driving);
        if !driving && stage.home_in > 1.4 {
            stage.home_in = 0.5;
        }
    }

    /// Steps aside when the AI needs what is under the bar, and comes back after.
    pub fn avoid(&mut self, spot: Rect) {
        let origin = self.home.unwrap_or(self.place);
        if spot.meets(&self.bar.grown(10).moved(origin)) {
            self.home = Some(origin);
            self.place = (origin.0, spot.bottom() + 20 - TOP);
        } else if let Some(home) = self.home.take() {
            self.place = home;
        } else {
            return;
        }
        self.mold();
    }

    /// The display has another size now, or another scale.
    pub fn follow(&mut self, screen: Rect, scale: f64) {
        self.screen = screen;
        (self.home, self.drag) = (None, None);
        self.place = (screen.center().0 - STAGE_WIDTH / 2, screen.y);
        if scale != self.stage.scale {
            self.stage = Stage::new(scale);
            self.stage.bar.light = self.light;
        }
        self.mold();
    }

    // --- the person's input ---------------------------------------------------------

    pub fn input(&mut self, input: Input) {
        match input {
            Input::Active(active) => {
                self.active = active;
                self.caret_from = self.now;
                if !active {
                    (self.down, self.selecting, self.field.draft) = (None, false, None);
                }
                self.sync();
            }
            Input::Move(at) => self.moved(at),
            Input::Leave => (self.left_at, self.under) = (Some(self.now + 0.22), None),
            Input::Press { at, again, shift } => self.press(at, again, shift),
            Input::Release(at) => self.release(at),
            Input::Menu(at) if self.control_at(at) == Some(Control::Field) => self.wishes.push(Wish::Menu(at)),
            Input::Key { key, shift, ctrl } => self.key(key, shift, ctrl),
            Input::KeyUp(VK_SPACE) if self.down.is_some() && self.down == self.focus => {
                if let Some(control) = self.down.take() {
                    self.click(control);
                }
            }
            Input::Text(text) if self.focus == Some(Control::Field) && !text.contains(char::is_control) => {
                self.field.insert(&text);
                self.written();
            }
            Input::Draft(draft) if self.focus == Some(Control::Field) => {
                self.field.draft = draft;
                self.written();
            }
            Input::Paste(text) if self.focus == Some(Control::Field) => {
                self.field.insert(&text);
                self.written();
            }
            Input::Close => self.close(),
            Input::Menu(_) | Input::KeyUp(_) | Input::Text(_) | Input::Draft(_) | Input::Paste(_) => {}
        }
    }

    fn local(&self, at: (f64, f64)) -> (f64, f64) {
        (at.0 - self.place.0 as f64, at.1 - self.place.1 as f64)
    }

    fn control_at(&self, at: (f64, f64)) -> Option<Control> {
        let at = self.local(at);
        self.shown.iter().find(|(_, rect)| rect.holds(at)).map(|(control, _)| *control)
    }

    pub fn pointer(&self) -> Pointer {
        match self.under {
            Some(Control::Field) => Pointer::Text,
            Some(_) => Pointer::Hand,
            None => Pointer::Arrow,
        }
    }

    /// Where a click takes the keyboard. Everywhere else it stays with whoever has it.
    pub fn typing_area(&self) -> Option<Rect> {
        self.rect_of(Control::Field).map(|rect| rect.moved(self.place))
    }

    fn moved(&mut self, at: (f64, f64)) {
        self.left_at = None;
        if !self.hovered {
            self.hovered = true;
            self.sync();
        }
        let under = self.control_at(at);
        if under != self.under {
            (self.under, self.under_since) = (under, self.now);
        }
        if self.selecting {
            self.point(at, true);
        } else if let Some((start, origin)) = self.drag {
            let (x, y) = ((at.0 - start.0).round() as i32, (at.1 - start.1).round() as i32);
            let (s, half) = (self.screen, STAGE_WIDTH / 2);
            self.place = (
                (origin.0 + x).max(s.x - half + 90).min(s.right() - half - 90),
                (origin.1 + y).max(s.y).min(s.bottom() - 90),
            );
            self.mold();
        }
    }

    /// How far a place is from where the text of the field begins.
    fn in_field(&self, at: (f64, f64)) -> f64 {
        self.local(at).0 - self.rect_of(Control::Field).map_or(0, |rect| rect.x) as f64 - FIELD_EDGE
    }

    /// The caret of the field, or the end of its selection, goes where the mouse is.
    fn point(&mut self, at: (f64, f64), select: bool) {
        self.field.point(self.in_field(at), select, &self.fonts);
        self.look_at_caret();
    }

    fn press(&mut self, at: (f64, f64), again: u32, shift: bool) {
        self.moved(at);
        self.under_since = f64::INFINITY; // whoever presses it knows what it is
        match self.under {
            Some(Control::Field) => {
                self.focus = Some(Control::Field);
                match again {
                    1 => self.point(at, shift),
                    2 => self.field.select_word(self.in_field(at), &self.fonts),
                    _ => self.field.select_all(),
                }
                self.selecting = again == 1;
                self.sync();
            }
            Some(control) => self.down = Some(control).filter(|c| self.works(*c)),
            None if self.bar.holds(self.local(at)) => self.drag = Some((at, self.place)),
            None => {}
        }
    }

    fn release(&mut self, at: (f64, f64)) {
        self.selecting = false;
        if let Some(control) = self.down.take() {
            if self.control_at(at) == Some(control) {
                self.click(control);
            }
        } else if let Some((start, _)) = self.drag.take()
            && self.view == View::Voice
            && (at.0 - start.0).abs() + (at.1 - start.1).abs() < 5.0
        {
            self.take_keyboard();
        }
    }

    pub fn click(&mut self, control: Control) {
        match control {
            Control::Field => {}
            Control::Mic => self.say(Event::ToggleMic),
            Control::Close => self.close(),
            Control::Stop => self.stop(),
            Control::Allow => self.answer(Answer::Allow),
            Control::Always => self.answer(Answer::Always),
            Control::Deny => self.answer(Answer::Deny),
            Control::Resume => {
                self.say(Event::DriveResume);
                self.drive.state = State::Working;
                self.sync();
            }
            Control::Reveal => self.say(Event::DriveShow),
            Control::App(row) => self.press_app(row),
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY, shift: bool, ctrl: bool) {
        match (key, self.focus) {
            (VK_ESCAPE, _) => self.escape(),
            (VK_D, _) if ctrl => self.say(Event::ToggleMic),
            (VK_TAB, _) if !ctrl => self.next_focus(if shift { -1 } else { 1 }),
            (_, Some(Control::Field)) => self.field_key(key, shift, ctrl),
            (VK_SPACE, Some(control)) if self.works(control) => self.down = Some(control),
            (VK_LEFT | VK_UP, Some(_)) => self.next_focus(-1),
            (VK_RIGHT | VK_DOWN, Some(_)) => self.next_focus(1),
            _ => {}
        }
    }

    fn next_focus(&mut self, step: i32) {
        let can: Vec<Control> = self.shown.iter().map(|(c, _)| *c).filter(|c| self.works(*c)).collect();
        if can.is_empty() {
            return;
        }
        let next = match self.focus.and_then(|focus| can.iter().position(|c| *c == focus)) {
            Some(i) => (i as i32 + step).rem_euclid(can.len() as i32) as usize,
            None if step > 0 => 0,
            None => can.len() - 1,
        };
        self.focus = Some(can[next]);
        if can[next] == Control::Field {
            self.field.select_all();
        }
        self.sync();
        self.look_at_caret();
    }

    fn field_key(&mut self, key: VIRTUAL_KEY, shift: bool, ctrl: bool) {
        let go = match (key, ctrl) {
            (VK_LEFT, false) => Some(Go::Left),
            (VK_RIGHT, false) => Some(Go::Right),
            (VK_LEFT, true) => Some(Go::WordLeft),
            (VK_RIGHT, true) => Some(Go::WordRight),
            (VK_HOME, _) => Some(Go::Start),
            (VK_END, _) => Some(Go::End),
            _ => None,
        };
        if let Some(go) = go {
            self.field.go(go, shift, &self.fonts);
            return self.look_at_caret();
        }
        match (key, ctrl, shift) {
            (VK_RETURN, _, _) => return self.submit(),
            (VK_BACK, false, _) => self.field.erase(Go::Left, &self.fonts),
            (VK_BACK, true, _) => self.field.erase(Go::WordLeft, &self.fonts),
            (VK_DELETE, false, true) => return self.cut(),
            (VK_DELETE, false, false) => self.field.erase(Go::Right, &self.fonts),
            (VK_DELETE, true, _) => self.field.erase(Go::WordRight, &self.fonts),
            (VK_A, true, _) => self.field.select_all(),
            (VK_C | VK_INSERT, true, _) => return self.copy(),
            (VK_X, true, _) => return self.cut(),
            (VK_V, true, _) | (VK_INSERT, false, true) => return self.wishes.push(Wish::Paste),
            (VK_Z, true, false) => self.field.undo(),
            (VK_Z, true, true) | (VK_Y, true, _) => self.field.redo(),
            _ => return,
        }
        self.written();
    }

    pub fn copy(&mut self) {
        let text = self.field.selected();
        if !text.is_empty() && !self.field.secret {
            self.wishes.push(Wish::Copy(text));
        }
    }

    pub fn cut(&mut self) {
        self.copy();
        if !self.field.secret {
            self.field.insert("");
            self.written();
        }
    }

    /// After every change of the text. The bar grows with it.
    pub fn written(&mut self) {
        self.sync();
        self.look_at_caret();
    }

    fn look_at_caret(&mut self) {
        self.caret_from = self.now;
        if let Some(rect) = self.rect_of(Control::Field) {
            self.field.follow_caret(rect.w as f64 - 2.0 * FIELD_EDGE, &self.fonts);
        }
    }

    /// The person wants to write, or to answer with the keyboard.
    pub fn take_keyboard(&mut self) {
        self.wishes.push(Wish::Activate);
        let wanted = match self.view {
            View::Review | View::Ask => Control::Deny,
            View::Apps | View::News => Control::Allow,
            _ => Control::Field,
        };
        self.active = true;
        self.focus = Some(wanted).filter(|c| *c == Control::Field || self.rect_of(*c).is_some());
        self.sync();
        self.look_at_caret();
    }

    fn return_focus(&mut self) {
        (self.focus, self.field_waits) = (None, false);
        self.wishes.push(Wish::GiveBack);
    }

    fn submit(&mut self) {
        let text = self.field.text().trim().to_owned();
        if self.view == View::Key {
            self.save_key(&text);
        } else if !text.is_empty() && !self.closed {
            self.field.clear();
            self.return_focus();
            self.trouble.clear();
            self.set_status("ACTING", "");
            self.say(Event::UserText { text });
        }
    }

    fn save_key(&mut self, key: &str) {
        let fits = |c: u8| c.is_ascii_alphanumeric() || b"_.-".contains(&c);
        if (20..=200).contains(&key.len()) && key.bytes().all(fits) {
            self.open_card(None);
            self.return_focus();
            self.say(Event::Key { value: key.to_owned() });
        } else {
            self.field.clear();
            self.field.placeholder = "That is not a key. Paste it again".to_owned();
        }
    }

    fn open_card(&mut self, card: Option<View>) {
        self.card = card;
        self.sync();
    }

    fn escape(&mut self) {
        if matches!(self.view, View::Review | View::Ask) {
            self.answer(Answer::Deny);
        } else if self.card.is_some() {
            self.open_card(None);
        } else if !self.field.is_empty() {
            self.field.clear();
            self.written();
        } else if self.busy || self.drive.state == State::Working {
            self.stop();
        } else {
            self.close();
        }
    }

    fn stop(&mut self) {
        if matches!(self.drive.state, State::Working | State::Paused) {
            self.say(Event::DriveStop);
            self.set_drive(Drive::default());
        } else if self.mic_on && !self.busy {
            self.say(Event::ToggleMic);
        } else {
            self.say(Event::StopAction);
            self.set_status("READY", "");
        }
    }

    fn answer(&mut self, answer: Answer) {
        if self.now - self.changed_at < TOO_SOON {
            return;
        }
        if self.view == View::Key {
            return match answer {
                Answer::Allow => self.save_key(self.field.text().trim().to_owned().as_str()),
                Answer::Always => self.say(Event::KeyPage),
                Answer::Deny => self.open_card((!self.apps.is_empty()).then_some(View::Apps)),
            };
        }
        self.return_focus();
        if self.view == View::Apps {
            self.open_card(None);
        } else if self.view == View::News {
            match answer {
                Answer::Always => self.say(Event::UpdatePage),
                Answer::Allow if self.news.0 == News::New => {
                    self.say(Event::UpdateNow);
                    self.show_news(News::Busy, "", "Looking for the download");
                }
                _ => self.open_card(None),
            }
        } else if let Some((id, _)) = self.approval.clone() {
            self.say(Event::ApprovalResponse { id: id.clone(), approved: answer != Answer::Deny });
            self.clear_approval(&id);
        } else if matches!(self.drive.state, State::Ask | State::Review) {
            self.say(Event::DriveAnswer { id: self.drive.id.clone(), answer });
            self.drive.state = if answer == Answer::Deny { State::Nobody } else { State::Working };
            self.sync();
        }
    }

    /// The cross, Alt and F4, and Esc when there is nothing else to end.
    fn close(&mut self) {
        if self.card.is_some() {
            self.open_card(None);
        } else if self.drive.state == State::Paused {
            self.stop();
        } else if !self.trouble.is_empty() {
            self.trouble.clear();
            self.sync();
        } else if self.assistant {
            self.quit();
        }
    }

    pub fn quit(&mut self) {
        if !self.closed {
            (self.closed, self.card) = (true, None);
            self.return_focus();
            self.say(Event::Close);
            self.sync();
        }
    }

    fn press_app(&mut self, row: usize) {
        let App { key, on, .. } = self.apps[row].clone();
        if key == "voice" {
            self.open_card(Some(View::Key));
            self.take_keyboard(); // ready to paste
            return;
        }
        self.asked[row] = true; // until the answer comes back
        self.say(if on { Event::AppDisconnect { key } } else { Event::AppConnect { key } });
    }

    // --- what the rest of Lightsuit tells the bar -----------------------------------

    pub fn set_drive(&mut self, drive: Drive) {
        self.done_at = (drive.state == State::Done).then_some(self.now + 1.1);
        self.drive = drive;
        if self.drive.state != State::Working
            && let Some(home) = self.home.take()
        {
            self.place = home;
        }
        self.sync();
    }

    /// Stays away from a game or a film. A window over it, even an empty one, slows it down.
    pub fn set_quiet(&mut self, quiet: bool) {
        self.quiet = quiet;
        self.sync();
    }

    /// The list of AI apps, opened from the tray or refreshed after a change.
    pub fn show_apps(&mut self, apps: Vec<App>, note: String) {
        self.asked = vec![false; apps.len()];
        (self.apps, self.apps_note) = (apps, note);
        self.open_card(Some(View::Apps));
    }

    /// What there is to say about updates. Once hidden, only the end of it comes back.
    pub fn show_news(&mut self, news: News, version: &str, note: &str) {
        let goes_on = |news| matches!(news, News::Busy | News::Wait);
        let sent_away = goes_on(news) && goes_on(self.news.0) && self.card != Some(View::News);
        if news != self.news.0 && !sent_away {
            self.changed_at = self.now;
        }
        self.news = (news, version.to_owned(), note.to_owned());
        if !sent_away {
            self.open_card(Some(View::News));
        }
    }

    pub fn set_status(&mut self, state: &str, detail: &str) {
        self.busy = matches!(state, "ACTING" | "SPEAKING" | "APPROVAL" | "THINKING");
        if state == "ERROR" {
            self.trouble = if detail.is_empty() { "Lightsuit lost its connection" } else { detail }.to_owned();
        } else if matches!(state, "LISTENING" | "ACTING") {
            self.trouble.clear();
        }
        self.sync();
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.field.placeholder = if paused { "Paused" } else { "Ask anything" }.to_owned();
    }

    pub fn set_mic(&mut self, on: bool) {
        if on && !self.mic_on && self.field.is_empty() {
            self.return_focus();
        }
        (self.mic_on, self.mic_was_set) = (on, true);
        self.set_level(0.0);
        self.sync();
    }

    pub fn set_level(&mut self, level: f64) {
        self.level = level.clamp(0.0, 1.0);
        if self.view == View::Voice {
            self.stage.level.goal = self.level;
        }
    }

    pub fn show_approval(&mut self, id: String, question: String) {
        self.approval = Some((id, question));
        self.sync();
    }

    pub fn clear_approval(&mut self, id: &str) {
        if self.approval.as_ref().is_some_and(|(mine, _)| mine == id) {
            self.approval = None;
            self.sync();
        }
    }

    // --- time -----------------------------------------------------------------------

    /// What happens by itself after a while.
    pub fn tick(&mut self) {
        if self.left_at.is_some_and(|at| self.now >= at) {
            (self.left_at, self.hovered) = (None, false);
            self.sync();
        }
        if self.done_at.is_some_and(|at| self.now >= at) {
            self.set_drive(Drive::default());
        }
    }

    /// When something of that is due next.
    pub fn due(&self) -> f64 {
        let tip = self.under_since + TIP_AFTER;
        let tip = if self.active && self.under.is_some() && tip > self.now { tip } else { f64::INFINITY };
        self.left_at.unwrap_or(f64::INFINITY).min(self.done_at.unwrap_or(f64::INFINITY)).min(tip)
    }

    /// Only now can anybody see it, so only now its words fade in and the time begins in which a card
    /// takes no answer.
    pub fn appears(&mut self) {
        (self.changed_at, self.fade_from) = (self.now, self.now);
    }

    /// The words are still appearing.
    pub fn fading(&self) -> bool {
        self.view != View::Hidden && self.now - self.fade_from <= FADE
    }
}

pub fn step_text(step: &str) -> String {
    if step.chars().count() <= 46 {
        return step.to_owned();
    }
    let start: String = step.chars().take(45).collect();
    start.trim_end().to_owned() + "…"
}
