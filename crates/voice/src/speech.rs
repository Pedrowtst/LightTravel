// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Notices when somebody begins to speak, and for how long they have been quiet, from how loud it is. Whether they have
//! finished is another question, and only their words can tell: see turn.rs.

use std::collections::VecDeque;

const BEFORE: usize = 10; // blocks of 40 ms that go along from before it was noticed, or the first letters would be missing
const LOUD: usize = 3; // so many of the last
const LAST: usize = 4; // have to be loud. A click of a key is shorter
const AGAIN: usize = 2; // loud ones in a row, and they go on after a pause
/// So many quiet ones in a row are the end for the model that writes down what it hears. When a line is cut at a pause, words
/// get lost: of "uma lista de compras com leite, pão e ovos", half was missing.
pub const LISTENS: usize = 62;
/// And for the one that talks, which begins to answer then. Google asks for 500 ms at least, or it understands less.
pub const TALKS: usize = 20;
const PENDING: usize = 45; // or so many when the sentence cannot be over yet
const LONGEST: usize = 4500; // three minutes. Whoever speaks longer than that is a film
pub const BLOCK_S: f64 = 0.04;
const ROOM: usize = 100; // so long it takes until a new noise is only the room. In between, everybody takes a breath
const LEAST: f64 = 0.02; // whatever is not as loud as this is silence
const USUAL: f64 = 0.005; // how loud a room is, as long as nobody knows it
const ABOVE: f64 = 3.0; // times as loud as the quietest moment of the room
const FADED: f64 = 0.14; // of the loudest moment: that much quieter, a voice has ended

#[derive(Debug, PartialEq)]
pub enum Heard {
    Nothing,
    /// Somebody speaks, and this is what they have said up to now.
    Begins(Vec<Vec<u8>>),
    Goes(Vec<u8>),
    Ends,
}

pub struct Speech {
    /// How loud the last blocks were.
    room: VecDeque<f64>,
    before: VecDeque<Vec<u8>>,
    recent: VecDeque<bool>,
    speaks: bool,
    peak: f64,
    quiet: usize,
    loud: usize,
    long: usize,
    pending: bool,
    /// So many quiet blocks in a row are the end.
    limit: usize,
}

impl Speech {
    /// Some people speak in the very moment when the microphone goes on, and that is not the noise of the room.
    pub fn new(limit: usize) -> Speech {
        let (room, (before, recent)) = ([USUAL].into(), Default::default());
        Speech { room, before, recent, speaks: false, peak: 0.0, quiet: 0, loud: 0, long: 0, pending: false, limit }
    }

    /// The next 40 ms, and how loud they are, from 0 to 1.
    pub fn hear(&mut self, sound: Vec<u8>, level: f64) -> Heard {
        let quietest = self.room.iter().copied().fold(f64::INFINITY, f64::min);
        let loud = (quietest * ABOVE).max(LEAST);
        if level > 0.0 {
            // Nothing at all only means that LightTravel speaks itself.
            keep(&mut self.room, level, ROOM);
        }
        if self.speaks {
            self.peak = level.max(self.peak * 0.995);
            self.long += 1;
            self.loud = if level < (0.7 * loud).max(FADED * self.peak) { 0 } else { self.loud + 1 };
            self.quiet = if self.loud >= AGAIN { 0 } else { self.quiet + 1 };
            if self.quiet >= if self.pending { self.limit.max(PENDING) } else { self.limit } || self.long >= LONGEST {
                self.ends();
                return Heard::Ends;
            }
            return Heard::Goes(sound);
        }
        keep(&mut self.before, sound, BEFORE);
        keep(&mut self.recent, level >= loud, LAST);
        if self.recent.iter().filter(|loud| **loud).count() < LOUD {
            return Heard::Nothing;
        }
        (self.speaks, self.peak) = (true, level);
        Heard::Begins(self.before.drain(..).collect())
    }

    /// Whether their last words need others after them, such as "open Paint and".
    pub fn is_pending(&mut self, pending: bool) {
        self.pending = pending && self.speaks;
    }

    pub fn speaks(&self) -> bool {
        self.speaks
    }

    /// For how many seconds they have been quiet. Nothing when nobody speaks at all.
    pub fn quiet(&self) -> Option<f64> {
        // The first quiet block can still be a breath between two letters.
        self.speaks.then(|| self.quiet.saturating_sub(1) as f64 * BLOCK_S)
    }

    /// Whatever comes now is something new.
    pub fn ends(&mut self) {
        *self = Speech { room: std::mem::take(&mut self.room), ..Speech::new(self.limit) };
    }
}

fn keep<T>(all: &mut VecDeque<T>, new: T, most: usize) {
    if all.len() >= most {
        all.pop_front();
    }
    all.push_back(new);
}

#[rustfmt::skip]
const GO_ON: [&str; 81] = [
    "and", "or", "then", "but", "to", "the", "a", "an", "my", "your", "with", "in", "on", "at", "of", "for", "from", "that",
    "this", "is", "it's", "so", "because", "if", "when", "where", "which", "between", "about", "than", "like", "want", "need",
    "could", "would", "should", "can", "maybe", "i", "we", "e", "ou", "o", "os", "as", "um", "uma", "de", "do", "da", "dos",
    "das", "no", "na", "nos", "nas", "em", "com", "para", "pra", "pro", "por", "que", "meu", "minha", "se", "mas", "então",
    "porque", "quando", "onde", "sobre", "entre", "quero", "você", "eu", "tipo", "y", "el", "la", "con",
];

/// Whether a sentence cannot end like that.
pub fn is_unfinished(words: &str) -> bool {
    let words = words.trim_end();
    let last = words.rsplit(char::is_whitespace).next().unwrap_or_default().to_lowercase();
    words.ends_with([',', '-', ':', '…']) || words.ends_with("...") || GO_ON.contains(&last.as_str())
}

/// Whether it was a whole sentence. The model that writes it down hears that, too, and puts a full stop there.
pub fn is_whole(words: &str) -> bool {
    words.trim_end().ends_with(['.', '!', '?']) && !is_unfinished(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How loud each block is, and what is noticed at which of them.
    fn notices(levels: impl IntoIterator<Item = f64>) -> Vec<(usize, &'static str)> {
        let (mut speech, mut all) = (Speech::new(TALKS), vec![]);
        for (i, level) in levels.into_iter().enumerate() {
            match speech.hear(vec![i as u8], level) {
                Heard::Begins(_) => all.push((i, "begins")),
                Heard::Ends => all.push((i, "ends")),
                _ => {}
            }
        }
        all
    }

    /// So many blocks, about so loud.
    fn at(level: f64, blocks: usize) -> impl Iterator<Item = f64> + Clone {
        (0..blocks).map(move |i| level * [1.0, 0.8, 1.2, 0.9, 1.1][i % 5])
    }

    #[test]
    fn a_sentence_has_a_beginning_and_an_end() {
        let sentence = at(0.005, 50).chain(at(0.3, 20)).chain(at(0.02, 15)).chain(at(0.25, 20)).chain(at(0.005, 50));
        assert_eq!(notices(sentence), [(52, "begins"), (124, "ends")], "a pause belongs to it");
        let quiet = at(0.003, 50).chain(at(0.05, 20)).chain(at(0.003, 30));
        assert_eq!(notices(quiet), [(52, "begins"), (89, "ends")], "also when somebody whispers");
    }

    #[test]
    fn somebody_may_speak_at_once() {
        assert_eq!(notices(at(0.3, 20).chain(at(0.004, 30))), [(2, "begins"), (39, "ends")]);
        assert_eq!(notices(at(0.05, 200).chain(at(0.05, 100))).len(), 2, "and a loud room is known after a while");
    }

    #[test]
    fn noises_are_no_words() {
        let keys = at(0.005, 50).chain(at(0.4, 1)).chain(at(0.005, 10)).chain(at(0.4, 2)).chain(at(0.005, 20));
        assert_eq!(notices(keys), []);
        assert_eq!(notices(at(0.0, 300)), []);
        let fan = notices(at(0.004, 100).chain(at(0.06, 400)));
        assert_eq!(fan.len(), 2, "a fan that starts is the room soon: {fan:?}");
        let over_the_fan = notices(at(0.06, 200).chain(at(0.6, 30)).chain(at(0.06, 40)));
        assert_eq!(over_the_fan[over_the_fan.len() - 2..], [(202, "begins"), (249, "ends")], "{over_the_fan:?}");
    }

    #[test]
    fn a_pause_is_measured_and_no_key_ends_it() {
        let mut speech = Speech::new(LISTENS);
        assert_eq!(speech.quiet(), None);
        at(0.004, 50).chain(at(0.3, 20)).for_each(|level| _ = speech.hear(vec![], level));
        assert_eq!(speech.quiet(), Some(0.0));
        at(0.004, 11).for_each(|level| _ = speech.hear(vec![], level));
        assert!((speech.quiet().unwrap() - 0.4).abs() < 1e-9);
        speech.hear(vec![], 0.3); // a click
        at(0.004, 9).for_each(|level| _ = speech.hear(vec![], level));
        assert!((speech.quiet().unwrap() - 0.8).abs() < 1e-9);
        at(0.3, 2).for_each(|level| _ = speech.hear(vec![], level));
        assert_eq!(speech.quiet(), Some(0.0), "they go on");
    }

    #[test]
    fn the_first_letters_are_not_lost() {
        let mut speech = Speech::new(TALKS);
        for i in 0..60 {
            assert_eq!(speech.hear(vec![i], 0.004), Heard::Nothing);
        }
        assert_eq!(speech.hear(vec![60], 0.3), Heard::Nothing);
        assert_eq!(speech.hear(vec![61], 0.3), Heard::Nothing);
        assert_eq!(speech.hear(vec![62], 0.3), Heard::Begins((53..=62).map(|i| vec![i]).collect()));
        assert_eq!((speech.hear(vec![63], 0.3), speech.speaks()), (Heard::Goes(vec![63]), true));
    }

    #[test]
    fn whoever_thinks_in_the_middle_of_a_sentence_gets_time() {
        let mut speech = Speech::new(TALKS);
        at(0.004, 50).chain(at(0.3, 20)).for_each(|level| _ = speech.hear(vec![], level));
        speech.is_pending(is_unfinished("Open Paint and"));
        let end = at(0.004, 60).position(|level| speech.hear(vec![], level) == Heard::Ends);
        assert_eq!(end, Some(PENDING - 1));
        for whole in ["Open Paint", "What time is it?", "abre o bloco de notas", "Stand"] {
            assert!(!is_unfinished(whole), "{whole}");
        }
        for part in
            ["open Paint and", "Abre o Paint e", "write to Andrew,", "abre a", "I want", "Quero que você", "Well..."]
        {
            assert!(is_unfinished(part) && !is_whole(part), "{part}");
        }
        assert!(is_whole("Open Paint.") && is_whole("What time is it? ") && !is_whole("Open Paint"));
    }

    #[test]
    fn a_film_is_not_heard_for_ever() {
        let film = at(0.004, 50).chain((0..9000).map(|i| if i % 40 < 34 { 0.3 } else { 0.01 }));
        let all = notices(film);
        assert_eq!(all[..2], [(52, "begins"), (52 + LONGEST, "ends")]);
    }
}
