// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What somebody says, from when they begin until they have been quiet for a while, and whether that was all.
//!
//! People pause in the middle of a sentence, and nobody wants to be interrupted there. So how long LightTravel waits is up to
//! their words: a moment after a whole sentence, and long after half of one. It thinks about what they have said even
//! before, but nothing of that can be seen until they have finished. When they go on, it is forgotten.

use lighttravel_eyes::norm;

use crate::speech::{is_unfinished, is_whole};

// Seconds of quiet until
pub const LOOKS: f64 = 0.24; // it looks at the screen, because it may need that soon
const THINKS: f64 = 0.3; // it thinks about a whole sentence. The last word is written down about half a second after it
const THINKS_ANYWAY: f64 = 0.8; // or about whatever is there by now
const SIMPLE: f64 = 0.6; // it does something like "open Paint", which stays right when they go on
const WHOLE: f64 = 0.9; // a whole sentence was all that they wanted to say,
const MAYBE: f64 = 1.5; // or something that can be one,
const PART: f64 = 2.4; // or half of one
pub const WRITES: f64 = 1.4; // it writes an answer. Nobody wants to read while they speak
pub const SLOW: f64 = 2.0; // the bar shows that it works, although nothing has come of it yet
pub const REMARKS: f64 = 3.0; // it says something to a mere remark. Whoever tells what they think has more to tell
pub const ASKS: f64 = 3.5; // it asks for the rest of half a sentence
pub const ANSWERS: f64 = 20.0; // what they say is no answer to a question of LightTravel any more
pub const FADES: f64 = 6.0; // the bar does not show their words any more
pub const PASSES_ON: f64 = 1.5; // an AI app gets it. That one cannot think ahead, and each time costs a little of their plan
/// With so many without a new word, it is only music or a noise.
pub const NO_WORD: f64 = 1.5;

#[derive(Default)]
pub struct Turn {
    /// What the model has written down for good, and what it may still change.
    settled: String,
    draft: String,
    /// What somebody has got already, word for word.
    given: Vec<String>,
    /// What was thought about, and there was nothing to do.
    pub nothing: String,
    /// When the last new word came, in seconds of sound.
    pub changed: f64,
}

fn list(words: &str) -> Vec<String> {
    words.split_whitespace().map(norm).collect()
}

impl Turn {
    /// The newest version of what is not settled yet.
    pub fn drafts(&mut self, words: &str, now: f64) {
        if list(&self.draft) != list(words) {
            self.changed = now;
        }
        self.draft = words.trim().to_owned();
    }

    /// These words stay as they are.
    pub fn settles(&mut self, words: &str, now: f64) {
        self.drafts(words, now);
        self.settled = self.all();
        self.draft.clear();
    }

    pub fn all(&self) -> String {
        format!("{} {}", self.settled, self.draft).trim().to_owned()
    }

    /// Everything up to now, for given().
    pub fn list(&self) -> Vec<String> {
        list(&self.all())
    }

    pub fn is_given(&mut self, words: Vec<String>) {
        self.given = words;
    }

    /// What nobody has got yet.
    pub fn fresh(&self) -> String {
        let all = self.all();
        let words: Vec<&str> = all.split_whitespace().collect();
        let Some(last) = self.given.iter().rposition(|word| !word.is_empty()) else { return all };
        // Meanwhile the model may have corrected a word or two, so the last one can stand a little further on or back.
        let (last, at) = (&self.given[last], last + 1);
        let near = (1..=words.len()).filter(|n| n.abs_diff(at) <= 4 && norm(words[n - 1]) == *last);
        let from = near.min_by_key(|n| (n.abs_diff(at), usize::MAX - n)).unwrap_or(self.given.len().min(words.len()));
        words[from..].join(" ")
    }
}

/// Whether only names are written in another way now, such as Marta and Martha. The model that writes them down changes its mind
/// about that again and again, and nobody has to think anew each time.
pub fn is_the_same(before: &str, now: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        let words = text.split_whitespace().map(|word| word.trim_matches(|sign: char| !sign.is_alphanumeric()));
        words.filter(|word| !word.is_empty()).map(str::to_owned).collect()
    };
    let (before, now) = (words(before), words(now));
    let is_name = |word: &str| word.starts_with(char::is_uppercase);
    let is_same = |(a, b): (&String, &String)| norm(a) == norm(b) || is_name(a) && is_name(b) && sound(a) == sound(b);
    before.len() == now.len() && before.iter().zip(&now).all(is_same)
}

/// What is left of a name when everything goes that nobody hears, such as the h of Martha. Marta and Maria stay two people.
fn sound(name: &str) -> String {
    let mut sound: Vec<char> = vec![];
    for letter in norm(name).replace("ph", "f").chars() {
        let letter = match letter {
            'h' => continue,
            'y' => 'i',
            'k' => 'c',
            'z' => 's',
            'w' => 'v',
            other => other,
        };
        if sound.last() != Some(&letter) {
            sound.push(letter);
        }
    }
    sound.into_iter().collect()
}

/// Whether there is enough to think about.
pub fn is_enough(words: &str, quiet: f64) -> bool {
    !is_unfinished(words) && quiet >= if is_whole(words) { THINKS } else { THINKS_ANYWAY }
}

/// How long it takes after these words until nobody expects more of them. simple: it needs no thought.
pub fn patience(words: &str, simple: bool) -> f64 {
    match () {
        _ if is_unfinished(words) => PART,
        _ if simple => SIMPLE,
        _ if is_whole(words) => WHOLE,
        _ => MAYBE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_given_does_not_come_again() {
        let mut turn = Turn::default();
        turn.drafts("Open Paint.", 1.0);
        assert_eq!((turn.fresh().as_str(), turn.changed), ("Open Paint.", 1.0));
        turn.drafts("Open Paint", 2.0);
        assert_eq!(turn.changed, 1.0, "that is no new word");
        turn.is_given(turn.list());
        assert_eq!(turn.fresh(), "");
        turn.drafts("Open Paint and draw a", 3.0);
        assert_eq!((turn.fresh().as_str(), turn.changed), ("and draw a", 3.0));
        turn.settles("Open Paint and draw a red circle.", 4.0);
        turn.drafts("What time is it?", 5.0);
        assert_eq!(turn.fresh(), "and draw a red circle. What time is it?");
    }

    #[test]
    fn a_corrected_word_is_no_new_one() {
        let mut turn = Turn::default();
        turn.drafts("Uma lista com leite, pão, ovos.", 1.0);
        turn.is_given(turn.list());
        turn.settles("Uma lista com leite, pão e ovos.", 2.0);
        assert_eq!(turn.fresh(), "");
        turn.drafts("E queijo.", 3.0);
        assert_eq!(turn.fresh(), "E queijo.");
        let mut turn = Turn::default();
        turn.drafts("a a a", 1.0);
        turn.is_given(turn.list());
        turn.drafts("a a a a", 1.0);
        assert_eq!(turn.fresh(), "a", "the nearest one");
        turn.is_given(vec!["something".into(), "else".into()]);
        assert_eq!(turn.fresh(), "a a", "or else by their number");
    }

    #[test]
    fn a_name_can_be_written_in_two_ways() {
        for (before, now) in [
            ("Show me the mail from Martha.", "Show me the mail from Marta"),
            ("Write to Luis and Thiago.", "Write to Luiz and Tiago."),
            ("abre a pasta do João", "Abre a pasta do Joao."),
        ] {
            assert!(is_the_same(before, now), "{before} {now}");
        }
        for (before, now) in [
            ("Turn night.", "Turn right."),
            ("Write to Marta.", "Write to Maria."),
            ("Write to Marta.", "Write to Marta and Ana."),
            ("Open the file from May.", "Open the file from June."),
            ("Room 12", "Room 122"),
        ] {
            assert!(!is_the_same(before, now), "{before} {now}");
        }
    }

    #[test]
    fn how_long_it_waits_is_up_to_the_words() {
        assert!(patience("Open Paint.", true) < patience("Draw a circle.", false));
        assert!(patience("Draw a circle.", false) < patience("Draw a circle", false));
        assert!(patience("Draw a circle", false) < patience("Draw a circle and", false));
        assert_eq!(patience("Open the", true), PART);
        assert!(
            is_enough("Draw a circle.", 0.3) && !is_enough("Draw a circle", 0.5) && is_enough("Draw a circle", 0.8)
        );
        assert!(!is_enough("I want you to", 2.0), "nobody can know yet what they want");
        assert!(WRITES > WHOLE && WRITES < PART);
    }
}
