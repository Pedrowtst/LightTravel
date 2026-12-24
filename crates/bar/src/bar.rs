// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! LightTravel's one control: a bar of glass that changes shape instead of opening windows.
//!
//! It never narrates. The symbol, a drop of glass that a ray of light travels through, sits on its upper edge. What the AI
//! does is visible in that light, which leaves the glass, touches things on the screen and comes home. The label under it
//! says in a few words what it is about, and the plan shows to whoever points at it.
//!
//! This file knows no windows and no graphics card. It gets what the person and the rest of
//! LightTravel do, decides what to show and where, and leaves behind what it wants to happen.

use std::rc::Rc;

use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::area::Rect;
use crate::field::{Field, Go, LETTERS};
use crate::stage::{Look, Stage};
use crate::symbol;
use crate::talk::{Answer, App, Drive, Event, News, State};
use crate::text::{Font, Fonts, Wrap};

pub const STAGE_WIDTH: i32 = 620;
pub const TOP: i32 = 7; // space above the symbol
pub const SYMBOL: i32 = 40; // how high that is
pub const EDGE: i32 = TOP + SYMBOL - 5; // where the glass begins. The symbol sits a little into it
pub const BAR: i32 = 44; // how high the glass is with a field to write into,
pub const PILL: i32 = 32; // and as a label with only a few words
pub const LABEL: Font = Font::Text(14);
const SAID: usize = 42; // letters of what somebody says, as many as fit into it
const GROWS: i32 = 80; // so much wider a label gets at once while they speak. With every letter, it would tremble
pub const CARD: i32 = 400; // a card: its width, and where its words start
pub const WORDS: i32 = 26;
pub const ROW: i32 = 38; // one app in the list
pub const FIELD_EDGE: f64 = 2.0; // the space inside of the field on its left and right
const SHOW: i32 = 50; // the button that brings the window of an AI into sight
const OURS: &str = "LightTravel"; // who it is when no app has sent it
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
    /// Whether it writes or talks.
    Mode,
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

/// Something in the bar that can be pressed or written into: where it is, what is written on it, what it
/// is called for people who do not see it, and what it does. All of that is made in one go, painted
/// from here and carried out from here, so a button can never say one thing and do another.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub control: Control,
    pub area: Rect,
    pub says: String,
    pub name: String,
    pub does: Deed,
}

/// What pressing a button does.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Nothing,
    /// Tells it to the rest of LightTravel, which does the rest.
    Say(Event),
    /// Answers an AI that asks, or that wants to do something.
    Answer {
        id: String,
        answer: Answer,
    },
    /// Answers LightTravel itself, when it works for the person.
    Approve {
        id: String,
        approved: bool,
    },
    /// Opens another card, or closes the one that is open.
    Open(Option<View>),
    /// Asks an app in this row to connect or to disconnect.
    Ask(usize, Event),
    Update,
    WriteKey,
    SaveKey,
    Stop,
    Resume,
    Close,
}

impl Deed {
    /// Whether it gives an AI, or LightTravel itself, more than it had before.
    pub fn takes_a_hand(&self) -> bool {
        match self {
            Deed::Say(event) => matches!(event, Event::ToggleMic | Event::ToggleTalk),
            Deed::Answer { answer, .. } => *answer != Answer::Deny,
            Deed::Approve { approved, .. } => *approved,
            Deed::Ask(..) | Deed::Update | Deed::SaveKey | Deed::Resume => true,
            Deed::Nothing | Deed::Open(_) | Deed::WriteKey | Deed::Stop | Deed::Close => false,
        }
    }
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

/// The title of a card about updates, and what it explains.
fn news_words(news: News) -> (&'static str, &'static str) {
    match news {
        News::New => {
            ("LightTravel {} is out", "Updating takes a moment. Your settings stay, and your AI apps stay connected.")
        }
        News::Source => (
            "LightTravel {} is out",
            "This one runs from its source code, so bring it up to date with git pull and cargo build.",
        ),
        News::Busy => ("Updating LightTravel", ""),
        News::Wait => ("LightTravel {} is ready", "It starts as soon as the AI has finished."),
        News::Done => ("LightTravel is up to date again", "This is version {}."),
        News::Same => ("LightTravel is up to date", "Version {} is the newest one."),
        News::Trouble => ("LightTravel has not changed", ""),
    }
}

const ABOUT_APPS: &str = "They can then use this computer while you watch. LightTravel asks you each time one starts.";
const ABOUT_NO_APPS: &str = "No AI app was found on this computer yet. Any app that speaks MCP can use LightTravel.";
const ABOUT_THE_KEY: &str = "Paste one from Google AI Studio, which is free, or one from Anthropic for Claude. With both, Google \
    hears you and Claude thinks, which is the fastest. They receive what you say and pictures of your screen. On the free \
    plan, Google may use that to improve its products.";

pub struct Bar {
    pub fonts: Rc<Fonts>,
    pub stage: Stage,
    pub now: f64, // seconds, on whatever clock the owner of the bar has
    pub wishes: Vec<Wish>,

    pub assistant: bool, // the person can talk to it. Else it appears only while an AI works
    pub away: bool,      // they have closed it. It lives on the taskbar until they call it
    listens: String,     // the AI app that waits for what they say next
    pub busy: bool,
    speaks: bool,
    pub talks: bool, // it answers aloud, and otherwise it writes
    pub drive: Drive,
    pub trouble: String,
    pub apps: Vec<App>,
    pub quiet: bool, // the person plays or watches something in full screen
    pub closed: bool,
    pub light: bool, // dark words on light glass
    pub level: f64,
    mic_on: bool,
    mic_was_set: bool,
    approval: Option<(String, String, String)>, // its number, the question, and what else there is to know
    card: Option<View>,                         // what the person opened: apps, key, or news about updates
    news: (News, String, String),               // which, about which version, and what else there is to say
    apps_note: String,
    asked: Vec<bool>, // for each app, whether its button waits for an answer

    /// What LightTravel's own assistant does or thinks about right now, in a few words, or what it hears.
    about: String,
    is_said: bool, // by the person, right now
    pub view: View,
    pub place: (i32, i32), // of its stage, a part of the screen that is wider than any bar
    pub bar: Rect,         // and where the bar is in there
    pub shown: Vec<Button>,
    pub field: Field,
    screen: Rect,
    home: Option<(i32, i32)>, // where to return after stepping aside
    changed_at: f64,
    fade_from: f64,

    pub active: bool, // it has the keyboard
    pub focus: Option<Control>,
    pub under: Option<Control>, // the mouse
    pub down: Option<Control>,
    pressed: Deed, // what the button did when it was pressed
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
            away: false,
            listens: String::new(),
            busy: false,
            speaks: false,
            talks: false,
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
            about: String::new(),
            is_said: false,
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
            pressed: Deed::Nothing,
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
        if !self.is_open() {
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
        self.view != View::Hidden || self.drive.state != State::Nobody || self.card.is_some() || self.is_open()
    }

    /// Whether somebody is there for what the person says.
    fn is_open(&self) -> bool {
        (self.assistant || !self.listens.is_empty()) && !self.away && !self.closed
    }

    fn sync(&mut self) {
        let view = self.pick_view();
        if view != self.view {
            (self.view, self.changed_at, self.fade_from) = (view, self.now, self.now);
            self.dress();
        }
        if view == View::Hidden {
            (self.hovered, self.under, self.left_at) = (false, None, None); // the mouse is over something else now
        }
        let before = self.button(Control::Allow).map(|button| button.does.clone());
        self.lay_out();
        let asks = matches!(view, View::Review | View::Ask);
        if asks && self.button(Control::Allow).map(|button| &button.does) != before.as_ref() {
            self.changed_at = self.now; // another question in the same place is as new to a hand as another card
        }
    }

    /// The same field serves for a request and for a key, and one never shows up in the other.
    fn dress(&mut self) {
        let secret = self.view == View::Key;
        if self.field.secret != secret {
            self.field = Field::new(if secret { "Paste your key here" } else { "" }, secret);
        }
        if !secret {
            self.field.placeholder = match (self.listens.as_str(), self.mic_on) {
                _ if !self.about.is_empty() => self.about.clone(), // they can still write something else over it
                ("", true) => "Talk or type".to_owned(),
                ("", false) => "Ask anything".to_owned(),
                (who, _) => format!("Tell {who} what to do"),
            };
        }
    }

    /// How visible the words are. They appear while the glass is still on its way.
    pub fn veil(&self) -> f64 {
        let left = 1.0 - ((self.now - self.fade_from) / FADE).clamp(0.0, 1.0);
        if self.view == View::Hidden { 0.0 } else { (1.0 - left * left * left).min(self.stage.unfolded()) }
    }

    fn lay_out(&mut self) {
        let view = self.view;
        let (w, h) = self.size();
        let x = (STAGE_WIDTH - w) / 2;
        self.bar = if view == View::Hidden { Rect::default() } else { Rect::new(x, EDGE, w, h) };
        let (right, middle) = (x + w, EDGE + h / 2);
        self.shown.clear();
        match view {
            View::Ready => {
                let mut edge = right - 10; // the round end leaves room for the drop at its corner
                let hears = self.assistant; // without a key there is nobody to hear them, but they can write
                for (control, there) in [(Control::Stop, self.busy), (Control::Mic, hears), (Control::Mode, hears)] {
                    if there {
                        self.show(control, Rect::new(edge - 30, middle - 15, 30, 30));
                        edge -= 32;
                    }
                }
                self.show(Control::Field, Rect::new(x + 16, EDGE + 4, edge - x - 18, h - 8));
            }
            View::Busy | View::Voice | View::Plan => {
                // In a plan they stay where they are in the label, or they would run away from the hand that points there.
                let right = self.label().right() + 1;
                self.show(Control::Stop, Rect::new(right - 26, EDGE + PILL / 2 - 10, 20, 20));
                if view == View::Voice {
                    self.show(Control::Mode, Rect::new(right - 51, EDGE + PILL / 2 - 12, 24, 24));
                } else if self.drive.hidden {
                    self.show(Control::Reveal, Rect::new(right - 31 - SHOW, EDGE + PILL / 2 - 11, SHOW, 22));
                }
            }
            View::Trouble => self.show(Control::Close, Rect::new(right - 38, middle - 16, 32, 32)),
            View::Paused => {
                self.show(Control::Close, Rect::new(right - 37, middle - 15, 30, 30));
                self.show(Control::Resume, Rect::new(right - 37 - 92, middle - 15, 88, 30));
            }
            View::Hidden | View::Done => {}
            _ => {
                let (y, mut edge, words) = (EDGE + h - 48, right - 14, self.words());
                if view == View::Apps {
                    for i in 0..self.apps.len() {
                        let top = EDGE + words + i as i32 * ROW;
                        self.show(Control::App(i), Rect::new(edge - 104, top + (ROW - 30) / 2, 104, 30));
                    }
                }
                if view == View::Key {
                    self.show(Control::Field, Rect::new(x + WORDS + 6, EDGE + words + 2, CARD - 2 * WORDS - 12, 34));
                }
                let always = match view {
                    View::Review => 148,
                    View::News => 112,
                    _ => 96,
                };
                for (control, width) in [(Control::Allow, 84), (Control::Always, always), (Control::Deny, 88)] {
                    let before = self.shown.len();
                    self.show(control, Rect::new(edge - width, y, width, 34));
                    if self.shown.len() > before {
                        edge -= width + 8;
                    }
                }
            }
        }
        let bare = matches!(view, View::Ready | View::Voice) && !self.busy && self.field.is_empty();
        if self.hovered && bare {
            self.show(Control::Close, Rect::new(right - 9, EDGE - 17, 22, 22)); // a drop at its corner
        }
        self.shown.sort_by_key(|button| button.control);
        self.keep_focus();
        self.mold();
    }

    /// Puts a button there, if there is anything for it to do in this view.
    fn show(&mut self, control: Control, area: Rect) {
        if let Some((says, name, does)) = self.make(control) {
            self.shown.push(Button { control, area, says: says.to_owned(), name, does });
        }
    }

    /// What a button says, what it is called, and what it does. This is the only place that knows.
    fn make(&self, control: Control) -> Option<(&'static str, String, Deed)> {
        use Control::*;
        let made = |says: &'static str, name: &str, does: Deed| Some((says, name.to_owned(), does));
        let plain = |says: &'static str, does: Deed| made(says, says, does);
        let answer = |says, name, answer| match &self.approval {
            Some((id, ..)) => made(says, name, Deed::Approve { id: id.clone(), approved: answer != Answer::Deny }),
            None => made(says, name, Deed::Answer { id: self.drive.id.clone(), answer }),
        };
        let news = self.news.0;
        match (self.view, control) {
            (_, Field) if !self.listens.is_empty() => made("", &self.field.placeholder, Deed::Nothing),
            (_, Field) => made("", "Ask LightTravel or type an instruction", Deed::Nothing),
            (_, Mode) if self.talks => made("\u{e767}", "It talks. Let it write", Deed::Say(Event::ToggleTalk)),
            (_, Mode) => made("\u{e70f}", "It writes. Let it talk", Deed::Say(Event::ToggleTalk)),
            (_, Mic) if self.mic_on => made("\u{e720}", "Mute microphone", Deed::Say(Event::ToggleMic)),
            (_, Mic) => made("\u{e720}", "Turn on microphone", Deed::Say(Event::ToggleMic)),
            (_, Close) => made("\u{e711}", "Close", Deed::Close),
            (_, Stop) => made("", "Stop", Deed::Stop),
            (_, Resume) => made("Continue", "Let the AI continue", Deed::Resume),
            (_, Reveal) => made("Show", "Show the window the AI works in", Deed::Say(Event::DriveShow)),
            (_, App(row)) => {
                let app = &self.apps[row];
                let key = app.key.clone();
                let (says, does) = match (app.key.as_str(), app.on) {
                    _ if self.asked[row] => ("…", Deed::Nothing),
                    ("voice", true) => ("Change key", Deed::WriteKey),
                    ("voice", false) => ("Add a key", Deed::WriteKey),
                    (_, true) => ("Disconnect", Deed::Ask(row, Event::AppDisconnect { key })),
                    (_, false) => ("Connect", Deed::Ask(row, Event::AppConnect { key })),
                };
                made(says, &format!("{says}: {}", app.name), does)
            }

            (View::Review | View::Ask, Allow) => answer("Allow", "Allow", Answer::Allow),
            (View::Review | View::Ask, Deny) => answer("Not now", "Do not allow", Answer::Deny),
            (View::Review, Always) if self.approval.is_none() => {
                answer("Allow all like this", "Allow for this task", Answer::Always)
            }
            (View::Apps, Allow) => plain("Done", Deed::Open(None)),
            (View::Key, Allow) => plain("Save", Deed::SaveKey),
            (View::Key, Always) => plain("Get a key", Deed::Say(Event::KeyPage)),
            (View::Key, Deny) => plain("Not now", Deed::Open((!self.apps.is_empty()).then_some(View::Apps))),
            (View::News, Allow) => match news {
                News::New => plain("Update", Deed::Update),
                News::Busy | News::Wait => None,
                _ => plain("Done", Deed::Open(None)),
            },
            (View::News, Always) if matches!(news, News::New | News::Source | News::Done) => {
                plain("What is new", Deed::Say(Event::UpdatePage))
            }
            (View::News, Deny) => match news {
                News::New => plain("Not now", Deed::Open(None)),
                News::Busy | News::Wait => plain("Hide", Deed::Open(None)),
                _ => None,
            },
            (_, Allow | Always | Deny) => None,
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
        let label = self.label().w;
        match self.view {
            View::Ready => {
                let typed = self.fonts.advance(&self.field.shown().0, LETTERS);
                ((typed + 124).clamp(340, 580), BAR)
            }
            View::Busy | View::Voice => (label, PILL),
            View::Done => (64, PILL),
            View::Plan => {
                let widest = self.drive.steps.iter().map(|s| advance(&step_text(s))).max().unwrap_or(0);
                let wide = (widest + 62).max(label + 24).max(230);
                (wide.min(440), PILL + 6 + 28 * self.drive.steps.len() as i32 + 10)
            }
            View::Paused => (advance(&self.title()) + 164, BAR),
            View::Trouble => ((advance(&self.trouble) + 70).min(580), BAR),
            View::Hidden => (40, 40),
            View::Apps => (CARD, self.words() + self.apps.len() as i32 * ROW + 10 + 56),
            View::Key => (CARD, self.words() + 40 + 56),
            View::Review | View::Ask | View::News => (CARD, self.words() + 56),
        }
    }

    /// How far down a card its title and explanation reach.
    pub fn words(&self) -> i32 {
        let detail = self.measure(&self.detail(), Font::Text(14));
        22 + self.measure(&self.title(), Font::Title) + if detail > 0 { detail + 5 } else { 0 } + 12
    }

    pub fn measure(&self, text: &str, font: Font) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let words = self.fonts.lay_out(text, font, Wrap::Words, (CARD - 2 * WORDS) as f64);
        words.map_or(0, |w| w.height.ceil() as i32).min(132)
    }

    /// What the label says: who works, or what it is about.
    pub fn name(&self) -> &str {
        match (self.drive.title.as_str(), self.drive.who.as_str()) {
            _ if !self.about.is_empty() => &self.about,
            _ if self.view == View::Voice => "Listening",
            ("", "" | OURS) => {
                if self.speaks {
                    "Talking"
                } else {
                    "Working"
                }
            }
            ("", who) => who,
            (title, _) => title,
        }
    }

    /// The glass around a few words with their buttons. A plan opens below them.
    pub fn label(&self) -> Rect {
        let more = match self.view {
            View::Voice => 25,
            _ if self.drive.hidden => SHOW + 5,
            _ => 0,
        };
        let words = self.fonts.advance(self.name(), LABEL).min(320);
        let words = if self.is_said { (words + GROWS - 1) / GROWS * GROWS } else { words };
        let w = words + 55 + more;
        Rect::new((STAGE_WIDTH - w) / 2, EDGE, w, PILL)
    }

    /// Where the symbol is.
    pub fn symbol(&self) -> Rect {
        if self.view == View::Hidden {
            Rect::default()
        } else {
            Rect::new((STAGE_WIDTH - SYMBOL) / 2, TOP, SYMBOL, SYMBOL)
        }
    }

    /// The button that closes it, when that is a drop at its corner.
    pub fn corner(&self) -> Option<Rect> {
        self.rect_of(Control::Close).filter(|_| matches!(self.view, View::Ready | View::Voice))
    }

    /// All of it, the symbol and the glass.
    pub fn whole(&self) -> Rect {
        let (bar, symbol) = (self.bar, self.symbol());
        let (x, right) = (bar.x.min(symbol.x), bar.right().max(symbol.right()));
        if self.view == View::Hidden { bar } else { Rect::new(x, symbol.y, right - x, bar.bottom() - symbol.y) }
    }

    pub fn title(&self) -> String {
        if let Some((_, question, _)) = &self.approval {
            return question.clone();
        }
        match self.view {
            View::News => news_words(self.news.0).0.replace("{}", &self.news.1),
            View::Paused => "Paused".to_owned(),
            View::Apps => "Connect your AI apps".to_owned(),
            View::Key => "Talk or write to LightTravel yourself".to_owned(),
            _ => self.drive.question.clone(),
        }
    }

    pub fn detail(&self) -> String {
        if let Some((_, _, detail)) = &self.approval {
            return detail.clone();
        }
        match self.view {
            View::Apps if !self.apps_note.is_empty() => self.apps_note.clone(),
            View::Apps if self.apps.is_empty() => ABOUT_NO_APPS.to_owned(),
            View::Apps => ABOUT_APPS.to_owned(),
            View::News if !self.news.2.is_empty() => self.news.2.clone(),
            View::News => news_words(self.news.0).1.replace("{}", &self.news.1),
            View::Key => ABOUT_THE_KEY.to_owned(),
            _ => self.drive.detail.clone(),
        }
    }

    /// What appears beside the mouse after a moment, when the bar has the keyboard.
    pub fn tip(&self) -> Option<String> {
        let button = self.button(self.under?)?;
        let says_it_already = button.name == button.says || matches!(button.control, Control::Field | Control::App(_));
        if says_it_already || !self.active || self.now - self.under_since < TIP_AFTER {
            return None;
        }
        let shortcut = if button.control == Control::Mic && self.mic_was_set { "  (Ctrl+D)" } else { "" };
        Some(button.name.clone() + shortcut)
    }

    pub fn button(&self, control: Control) -> Option<&Button> {
        self.shown.iter().find(|button| button.control == control)
    }

    pub fn rect_of(&self, control: Control) -> Option<Rect> {
        self.button(control).map(|button| button.area)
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
        let at = |x: f64, y: f64| ((self.place.0 as f64 + x) * k, (self.place.1 as f64 + y) * k);
        let middle = |r: Rect| at(r.x as f64 + r.w as f64 / 2.0, r.y as f64 + r.h as f64 / 2.0);
        let corner = self.corner().map(|c| (middle(c), c.w as f64 * k));
        // The three lobes of the symbol lean a little to the left of its middle.
        let symbol = at(STAGE_WIDTH as f64 / 2.0 + 2.0, TOP as f64 + SYMBOL as f64 / 2.0);
        let card = view.is_card() || view == View::Plan;
        let look = Look {
            at: middle(r),
            size: (r.w as f64 * k, r.h as f64 * k),
            radius: if card { 24.0 } else { r.h as f64 / 2.0 } * k,
            frost: if card { 11.0 } else { 6.0 },
            depth: if card { 22.0 } else { 15.0 } * k,
            tint: if card { 1.35 } else { 1.0 },
        };
        let stage = &mut self.stage;
        stage.awake = self.active || self.hovered || !matches!(view, View::Ready | View::Voice | View::Hidden);
        if view == View::Hidden {
            (stage.busy, stage.driving, stage.home_in) = (false, false, 0.0);
            stage.cursor.go_home();
            return stage.leave();
        }
        stage.come(symbol, look);
        stage.show_corner(corner);
        (stage.busy, stage.driving) = (busy, driving);
        if !driving && stage.home_in > 1.4 {
            stage.home_in = 0.5;
        }
    }

    /// Steps aside when the AI needs what is under the bar, and comes back after.
    pub fn avoid(&mut self, spot: Rect) {
        let origin = self.home.unwrap_or(self.place);
        if spot.meets(&self.whole().grown(10).moved(origin)) {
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
                    self.let_go(control);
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
        self.shown.iter().find(|button| button.area.holds(at)).map(|button| button.control)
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
            Some(control) => self.hold(control),
            None if self.whole().holds(self.local(at)) => self.drag = Some((at, self.place)),
            None => {}
        }
    }

    fn release(&mut self, at: (f64, f64)) {
        self.selecting = false;
        if let Some(control) = self.down.take() {
            if self.control_at(at) == Some(control) {
                self.let_go(control);
            }
        } else if let Some((start, _)) = self.drag.take()
            && self.assistant
            && matches!(self.view, View::Voice | View::Ready)
            && (at.0 - start.0).abs() + (at.1 - start.1).abs() < 5.0
        {
            self.take_keyboard();
        }
    }

    fn hold(&mut self, control: Control) {
        if let (true, Some(button)) = (self.works(control), self.button(control)) {
            (self.down, self.pressed) = (Some(control), button.does.clone());
        }
    }

    /// A press counts only for what the button did when it began.
    fn let_go(&mut self, control: Control) {
        if self.button(control).is_some_and(|button| button.does == self.pressed) {
            self.click(control);
        }
    }

    pub fn click(&mut self, control: Control) {
        let Some(does) = self.button(control).map(|button| button.does.clone()) else { return };
        if matches!(control, Control::Allow | Control::Always | Control::Deny) {
            if self.now - self.changed_at < TOO_SOON {
                return;
            }
            if self.view != View::Key {
                self.return_focus();
            }
        }
        match does {
            Deed::Nothing => {}
            Deed::Say(event) => self.say(event),
            Deed::Answer { id, answer } => {
                self.say(Event::DriveAnswer { id, answer });
                self.drive.state = if answer == Answer::Deny { State::Nobody } else { State::Working };
                self.sync();
            }
            Deed::Approve { id, approved } => {
                self.say(Event::ApprovalResponse { id: id.clone(), approved });
                self.clear_approval(&id);
            }
            Deed::Open(card) => self.open_card(card),
            Deed::Ask(row, event) => {
                self.asked[row] = true; // until the answer comes back
                self.say(event);
                self.sync();
            }
            Deed::Update => {
                self.say(Event::UpdateNow);
                self.show_news(News::Busy, "", "Looking for the download");
            }
            Deed::WriteKey => {
                self.open_card(Some(View::Key));
                self.take_keyboard(); // ready to paste
            }
            Deed::SaveKey => self.save_key(self.field.text().trim().to_owned().as_str()),
            Deed::Stop => self.stop(),
            Deed::Resume => {
                self.say(Event::DriveResume);
                self.drive.state = State::Working;
                self.sync();
            }
            Deed::Close => self.close(),
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY, shift: bool, ctrl: bool) {
        match (key, self.focus) {
            (VK_ESCAPE, _) => self.escape(),
            (VK_D, _) if ctrl => self.say(Event::ToggleMic),
            (VK_TAB, _) if !ctrl => self.next_focus(if shift { -1 } else { 1 }),
            (_, Some(Control::Field)) => self.field_key(key, shift, ctrl),
            (VK_SPACE, Some(control)) => self.hold(control),
            (VK_LEFT | VK_UP, Some(_)) => self.next_focus(-1),
            (VK_RIGHT | VK_DOWN, Some(_)) => self.next_focus(1),
            _ => {}
        }
    }

    fn next_focus(&mut self, step: i32) {
        let can: Vec<Control> = self.shown.iter().map(|b| b.control).filter(|c| self.works(*c)).collect();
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
        self.away = false;
        self.sync();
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

    /// A program presses a button for the person, such as a screen reader. An AI can do that too, and
    /// must never be able to press Allow. So there it only gets the person to the card, and pressing it
    /// takes a key or the mouse.
    pub fn press_for_them(&mut self, control: Control) {
        match self.button(control) {
            Some(button) if button.does.takes_a_hand() => self.take_keyboard(),
            Some(_) => self.click(control),
            None => {}
        }
    }

    /// A program wants the keyboard on one control. Not on Allow: whoever is typing somewhere else would
    /// press it with the next space.
    pub fn point_at(&mut self, control: Control) {
        let Some(risky) = self.button(control).map(|button| button.does.takes_a_hand()) else { return };
        self.take_keyboard();
        if !risky {
            self.focus = Some(control);
            self.sync();
        }
    }

    /// Another text for the field.
    pub fn write(&mut self, text: &str) {
        if self.button(Control::Field).is_some() {
            self.field.select_all();
            self.field.insert(text);
            self.written();
        }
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
            if self.listens.is_empty() {
                self.set_status("ACTING", "");
            }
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
            self.click(Control::Deny);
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

    /// The cross, Alt and F4, and Esc when there is nothing else to end. Then it goes back to the taskbar, where it still
    /// serves the AI apps.
    fn close(&mut self) {
        if self.card.is_some() {
            self.open_card(None);
        } else if self.drive.state == State::Paused {
            self.stop();
        } else if !self.trouble.is_empty() {
            self.trouble.clear();
            self.sync();
        } else if self.is_open() {
            if self.mic_on {
                self.say(Event::ToggleMic);
            }
            if !self.listens.is_empty() {
                self.say(Event::Away);
            }
            self.away = true;
            self.return_focus();
            self.sync();
        }
    }

    /// LightTravel ends, whoever has said so.
    pub fn leave(&mut self) {
        (self.closed, self.assistant, self.card, self.approval) = (true, false, None, None);
        self.set_drive(Drive::default());
    }

    pub fn quit(&mut self) {
        if !self.closed {
            (self.closed, self.card) = (true, None);
            self.return_focus();
            self.say(Event::Close);
            self.sync();
        }
    }

    // --- what the rest of LightTravel tells the bar -----------------------------------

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
        self.speaks = state == "SPEAKING";
        self.about = if matches!(state, "ACTING" | "LISTENING") { end_of(detail) } else { String::new() };
        self.is_said = state == "LISTENING" && !self.about.is_empty();
        self.dress();
        if state == "ERROR" {
            self.trouble = if detail.is_empty() { "LightTravel lost its connection" } else { detail }.to_owned();
        } else if matches!(state, "LISTENING" | "ACTING") {
            self.trouble.clear();
        }
        self.sync();
    }

    pub fn set_mic(&mut self, on: bool) {
        if on && !self.mic_on && self.field.is_empty() {
            self.return_focus();
        }
        (self.mic_on, self.mic_was_set, self.away) = (on, true, self.away && !on);
        self.set_level(0.0);
        self.dress();
        self.sync();
    }

    /// How loud somebody speaks, the person or LightTravel itself.
    pub fn set_level(&mut self, level: f64) {
        self.level = level.clamp(0.0, 1.0);
        self.stage.level = symbol::lively(self.level);
    }

    pub fn hears(&self) -> bool {
        self.mic_on
    }

    pub fn set_talks(&mut self, talks: bool) {
        self.talks = talks;
        self.sync();
    }

    /// An AI app waits for the person, or not any more. That brings the bar back if they had closed it.
    pub fn set_listens(&mut self, who: String) {
        self.away &= who.is_empty();
        self.listens = who;
        self.dress();
        self.sync();
    }

    pub fn show_approval(&mut self, id: String, question: String) {
        self.show_question(id, question, String::new());
    }

    pub fn show_question(&mut self, id: String, question: String, detail: String) {
        self.approval = Some((id, question, detail));
        self.sync();
    }

    pub fn clear_approval(&mut self, id: &str) {
        if self.approval.as_ref().is_some_and(|(mine, ..)| mine == id) {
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

/// The last words of what somebody says, because those are the newest ones. A title is shorter, so all of it stays.
fn end_of(words: &str) -> String {
    let words = words.trim();
    let Some(cut) = words.chars().count().checked_sub(SAID + 1) else { return words.to_owned() };
    let end: String = words.chars().skip(cut).collect();
    // Never with half a word, unless there is only one.
    let end = end.split_once(char::is_whitespace).map_or(&*end, |(_, whole)| whole);
    format!("…{}", end.trim_start())
}

pub fn step_text(step: &str) -> String {
    if step.chars().count() <= 46 {
        return step.to_owned();
    }
    let start: String = step.chars().take(45).collect();
    start.trim_end().to_owned() + "…"
}
