// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The AI app that the person works with through the bar, and not in its own window.
//!
//! Its AI calls listen. Then the bar shows what it has to say, and waits for what the person says or writes next. The AI does
//! that with its other tools, and listens again. So the model of that session thinks for LightTravel, and nothing has to be
//! paid besides the plan that the person has there.
//!
//! These words come from the bar, where LightTravel lets no AI write. So they count as the person's yes, as with LightTravel's own
//! assistant.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use lighttravel_bar::talk::{Command, Event, State};
use lighttravel_policy::STOP_WORDS;
use serde_json::{Value, json};

use crate::asked::{Done, No, halt, text};
use crate::desk::{CLOSED, Desk, Session, Ticket};
use crate::locked;
use crate::seeing::say;

/// How long an app surely waits for a tool, in seconds. ChatGPT does what we have written into its settings (see
/// crates/app/src/connect.rs). Claude Code goes on without the answer after two minutes. The others do not say.
const PATIENCE: [(&str, f64); 3] = [("ChatGPT", 570.0), ("Claude", 110.0), ("Claude Code", 110.0)];
const USUAL: f64 = 50.0;

const NOTHING_YET: &str = "The person has said nothing yet. Call listen again, without say, to go on waiting for them.";
const QUIET: &str = "The person has said nothing for a while. End your turn now, and call nothing else. When they need you \
                     again, they write to you in this chat.";
const AWAY: &str = "The person has closed LightTravel's bar. End your turn now, and call nothing else. When they need you \
                    again, they write to you in this chat.";
const ANOTHER: &str = "The person works with another AI app now. End your turn, and call nothing else.";
/// After they have stopped it, this is how it learns what they want.
pub const LISTEN: &str = "Call listen to hear what they want instead.";

type Says = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Default)]
pub struct Partner {
    now: Mutex<Option<Talk>>,
    changed: Condvar,
    /// LightTravel's own assistant, if it can say aloud what the AI has to say. Then nobody has to write it.
    says: Mutex<Option<Says>>,
}

struct Talk {
    session: Session,
    /// For what the person says next, right now.
    waits: bool,
    /// They have closed the bar.
    away: bool,
    /// It has done something since it listened last.
    worked: bool,
    /// What they have said, and it does not know yet.
    words: Vec<Words>,
    /// Since when neither of them has said anything.
    quiet: Instant,
    /// When it called last, or got its answer.
    seen: Instant,
}

struct Words {
    /// What is to be done, and what they have said themselves. That is the same, unless a model has listened to them.
    request: String,
    said: String,
}

enum Heard {
    Words(Words),
    Nothing,
    Quiet,
    Away,
    Another,
    /// The app does not wait any more. Whether it leaves something behind that they have said.
    Over(bool),
}

impl Partner {
    fn now(&self) -> MutexGuard<'_, Option<Talk>> {
        locked(&self.now)
    }

    pub fn is(&self, session: &Session) -> bool {
        self.now().as_ref().is_some_and(|talk| talk.session.is(session))
    }

    fn begins_to_wait(&self, session: &Session, speaks: bool) {
        let (mut now, at) = (self.now(), Instant::now());
        match &mut *now {
            Some(talk) if talk.session.is(session) => {
                (talk.waits, talk.away, talk.seen) = (true, false, at);
                if std::mem::take(&mut talk.worked) || speaks {
                    talk.quiet = at;
                }
            }
            other => {
                let (session, words) = (session.clone(), vec![]);
                let new = Talk { session, waits: true, away: false, worked: false, words, quiet: at, seen: at };
                if let Some(old) = other.replace(new) {
                    old.session.starts_over();
                }
            }
        }
        self.changed.notify_all(); // another one may have waited until now
    }

    fn wait(&self, session: &Session, patience: f64, silence: f64, is_over: impl Fn() -> bool) -> Heard {
        let end = Instant::now() + Duration::from_secs_f64(patience);
        let mut now = self.now();
        loop {
            let Some(talk) = now.as_mut().filter(|talk| talk.session.is(session)) else { return Heard::Another };
            let left = end.saturating_duration_since(Instant::now());
            let heard = if is_over() {
                Heard::Over(!talk.words.is_empty())
            } else if !talk.words.is_empty() {
                Heard::Words(together(&mut talk.words))
            } else if talk.away {
                Heard::Away
            } else if talk.quiet.elapsed().as_secs_f64() >= silence {
                Heard::Quiet
            } else if left.is_zero() {
                Heard::Nothing
            } else {
                // Nothing here says so when the bar goes away without a word, so look now and then.
                let left = left.min(Duration::from_millis(100));
                now = self.changed.wait_timeout(now, left).unwrap_or_else(|broken| broken.into_inner()).0;
                continue;
            };
            (talk.waits, talk.seen) = (false, Instant::now());
            if matches!(heard, Heard::Away | Heard::Quiet | Heard::Over(_)) {
                *now = None;
            }
            return heard;
        }
    }

    /// The app has gone. Something if the person was in a talk with it.
    fn leaves(&self, session: &Session) -> Option<Talk> {
        let left = self.now().take_if(|talk| talk.session.is(session));
        self.changed.notify_all();
        left
    }
}

/// All that they have said in the meantime.
fn together(words: &mut Vec<Words>) -> Words {
    let all = std::mem::take(words);
    let join = |part: fn(&Words) -> &str| all.iter().map(part).collect::<Vec<_>>().join("\n");
    Words { request: join(|words| &words.request), said: join(|words| &words.said) }
}

fn patience(who: &str) -> f64 {
    PATIENCE.iter().find(|(name, _)| *name == who).map_or(USUAL, |(_, seconds)| *seconds)
}

impl Desk {
    /// Shows the person what the AI has to say, and comes back with what they say or write next, and with how it looks then.
    pub(crate) fn listen(&self, session: &Session, args: &Value, ticket: &Ticket) -> Done<Vec<Value>> {
        let is_new = !session.may_work();
        if is_new {
            self.with_turn(session, ticket, |_| Ok(()))?; // asks them
        }
        self.finish_own(session, false);
        session.starts_over();
        let words = text(args, "say");
        self.partner.begins_to_wait(session, !words.is_empty());
        self.parts.bar.send(Command::Listens { who: session.who.clone() });
        self.show_person(&words); // below the bar, so that has to be there first
        if is_new {
            self.parts.bar.send(Command::Focus); // their hand is at the bar already
        }
        let is_over = || ticket.is_cancelled() || session.is_gone() || !self.parts.bar.is_there();
        let patience = patience(&session.who).min(self.limits.listens);
        let answer = match self.partner.wait(session, patience, self.limits.silence, is_over) {
            Heard::Words(words) => Ok(self.hand_over(session, &words, ticket)),
            Heard::Nothing => {
                // It is back in a moment, and the person may be writing just now. So the bar stays as it is.
                self.begin_quiet(session);
                return Ok(vec![say(NOTHING_YET)]);
            }
            Heard::Quiet => Ok(vec![say(QUIET)]),
            Heard::Away => Ok(vec![say(AWAY)]),
            Heard::Another => return Ok(vec![say(ANOTHER)]), // its name is on the bar now
            Heard::Over(is_unheard) => {
                self.unheard(session, is_unheard);
                halt(format!("{CLOSED} End your turn now, and call nothing else."))
            }
        };
        self.nobody_listens();
        answer
    }

    fn nobody_listens(&self) {
        self.parts.bar.send(Command::Listens { who: String::new() });
    }

    /// The app has gone, and does not have to be waited for.
    pub(crate) fn partner_leaves(&self, session: &Session) {
        if let Some(talk) = self.partner.leaves(session) {
            self.nobody_listens();
            self.unheard(session, !talk.words.is_empty());
        }
    }

    /// Nothing that they have said may vanish without a word.
    fn unheard(&self, session: &Session, is_unheard: bool) {
        if is_unheard {
            self.show_person(&format!("{} has not come back for that. Write to it in its own window.", session.who));
        }
    }

    /// With a look at the screen, because the AI needs one next. These words must not get lost, whatever happens there.
    fn hand_over(&self, session: &Session, words: &Words, ticket: &Ticket) -> Vec<Value> {
        session.hears(&words.said);
        self.parts.bar.send(Command::ClearAnswer);
        let seen = self.with_turn(session, ticket, |job| {
            job.desk.tell(State::Working); // they see at once that it has begun
            job.look(&json!({}))
        });
        let mut content = vec![say(format!("The person says: {}", words.request))];
        match seen {
            Ok(seen) => content.extend(seen),
            Err(No::Halt(why)) => content.push(say(why)),
            Err(_) => content.push(say("LightTravel could not look at the screen yet. Call look.")),
        }
        content
    }

    /// A call of it can take a minute, and until that is over it is there.
    pub(crate) fn partner_works(&self, session: &Session) {
        if let Some(talk) = self.partner.now().as_mut().filter(|talk| talk.session.is(session)) {
            (talk.seen, talk.worked) = (Instant::now(), true);
        }
    }

    /// What they have said while it was at work, for the end of its next result.
    pub(crate) fn meanwhile(&self, session: &Session) -> Option<String> {
        let words = {
            let mut now = self.partner.now();
            let talk = now.as_mut().filter(|talk| talk.session.is(session))?;
            talk.seen = Instant::now();
            if talk.words.is_empty() {
                return None;
            }
            together(&mut talk.words)
        };
        session.wants_more(&words.said);
        Some(format!("Meanwhile the person says: {}", words.request))
    }

    /// What the person has said or written on the bar. True when the AI app that they work with gets it.
    ///
    /// request: what is to be done. said: their own words, which are their yes.
    pub fn pass_on(&self, request: &str, said: &str) -> bool {
        self.partner_is_there();
        let waits = match &*self.partner.now() {
            Some(talk) => talk.waits,
            None => return false,
        };
        if !waits && STOP_WORDS.contains(&self.parts.eyes.norm(said).as_str()) {
            self.on_event(&Event::DriveStop);
            return true;
        }
        let mut now = self.partner.now();
        let Some(talk) = &mut *now else { return false };
        talk.words.push(Words { request: request.into(), said: said.into() });
        talk.quiet = Instant::now();
        self.partner.changed.notify_all();
        true
    }

    /// Whether an AI app gets what the person says next.
    pub fn has_partner(&self) -> bool {
        self.partner_is_there()
    }

    /// An AI that has ended its turn without a word never calls again, and nobody tells. So after a while it does not count
    /// any more.
    pub(crate) fn partner_is_there(&self) -> bool {
        let lost = {
            let mut now = self.partner.now();
            let limit = Duration::from_secs_f64(self.limits.thinks);
            let Some(talk) = now.take_if(|talk| !talk.waits && talk.seen.elapsed() >= limit) else {
                return now.is_some();
            };
            talk
        };
        lost.session.starts_over();
        self.nobody_listens();
        self.unheard(&lost.session, !lost.words.is_empty());
        false
    }

    /// The person has closed the bar.
    pub(crate) fn partner_goes(&self) {
        if let Some(talk) = &mut *self.partner.now() {
            talk.away = true;
        }
        self.partner.changed.notify_all();
    }

    /// For LightTravel's own assistant: says aloud what the AI has to say, if it can. It is also told when that is nothing.
    pub fn on_say(&self, says: Box<dyn Fn(&str) -> bool + Send + Sync>) {
        *locked(&self.partner.says) = Some(says.into());
    }

    pub(crate) fn show_person(&self, words: &str) {
        let says = locked(&self.partner.says).clone();
        if says.is_some_and(|says| says(words)) || words.is_empty() {
            return;
        }
        self.tell_room_now();
        self.parts.bar.send(Command::ClearAnswer);
        self.parts.bar.send(Command::AssistantChunk { text: words.to_owned() });
        self.parts.bar.send(Command::AssistantDone);
    }
}
