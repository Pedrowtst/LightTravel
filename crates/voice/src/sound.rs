// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What is heard and what is said, without the devices for it.
//!
//! The microphone of a laptop hears its speaker. So while something is said, only a voice that is clearly louder than
//! that gets through.

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::lock;

pub const HEARS_HZ: u32 = 16_000;
pub const SPEAKS_HZ: u32 = 24_000;
/// 40 ms each: short enough to stop at once when the person speaks.
pub const HEARD: usize = HEARS_HZ as usize / 25;
pub const SPOKEN: usize = SPEAKS_HZ as usize / 25;

const MOST_WAITING: usize = 320; // parts of what is still to be said
const SHOWN: f64 = 5.2; // a voice as it usually is fills about half of the way from 0 to 1

/// The microphone and the speaker.
pub trait Sound: Send {
    fn mute(&self, muted: bool);
    /// Says this after everything that is still to be said. One channel, 24,000 numbers of 16 bits a second.
    fn play(&self, sound: Vec<u8>);
    /// Falls silent at once.
    fn clear(&self);
    fn is_playing(&self) -> bool;
    /// How loud that is right now, from 0 to 1.
    fn loudness(&self) -> f64;
}

/// What the microphone has to tell.
pub enum Ear {
    /// 40 ms, and how loud they are, from 0 to 1.
    Sound(Vec<u8>, f64),
    /// Windows had it off, or turned down to so many percent. Now it is on and at so many.
    TurnedUp { was_off: bool, before: u32, now: u32 },
}

pub type Hears = Box<dyn Fn(Ear) + Send>;
/// Opens both. The first one says whether the echo has to be kept out.
pub type OpensSound = Box<dyn Fn(bool, Hears) -> Result<Box<dyn Sound>, String> + Send>;

/// Cuts sound that comes in pieces of any size into blocks of 40 ms.
#[derive(Default)]
pub struct Blocks(Vec<i16>);

impl Blocks {
    pub fn add(&mut self, sound: &[i16], each: impl FnMut(&[i16])) {
        self.0.extend(sound);
        let whole = self.0.len() / HEARD * HEARD;
        self.0[..whole].chunks_exact(HEARD).for_each(each);
        self.0.drain(..whole);
    }
}

const SILENT_S: f64 = 5.0;
const SOMETHING: f64 = 0.001; // every room is louder than this

/// Notices when nothing at all comes from a microphone, because it is off or the wrong one.
#[derive(Default)]
pub struct Silence(Option<f64>);

impl Silence {
    /// Now the person begins to talk.
    pub fn begins(&mut self, now: f64) {
        self.0 = Some(now);
    }

    /// True only once, when there has been nothing since then for some seconds.
    pub fn is_noticed(&mut self, level: f64, now: f64) -> bool {
        if level >= SOMETHING {
            self.0 = None;
        }
        self.0.take_if(|since| now - *since >= SILENT_S).is_some()
    }
}

struct State {
    muted: bool,
    to_say: VecDeque<Vec<u8>>,
    saying: VecDeque<u8>, // the part of it that has begun
    speaks_at: f64,
    speaks_loud: f64,
    louder: u32,
}

/// What both devices have to know of each other. All times are seconds of one clock.
pub struct Mixer {
    keeps_echo_out: bool,
    state: Mutex<State>,
}

/// How loud it is, from 0 to 1.
fn loudness(sound: &[i16]) -> f64 {
    let sum: f64 = sound.iter().map(|n| (f64::from(*n) / 32768.0).powi(2)).sum();
    (sum / sound.len().max(1) as f64).sqrt()
}

impl Mixer {
    pub fn new(keeps_echo_out: bool) -> Mixer {
        let ((to_say, saying), speaks_at) = (Default::default(), f64::NEG_INFINITY);
        let state = State { muted: false, to_say, saying, speaks_at, speaks_loud: 0.0, louder: 0 };
        Mixer { keeps_echo_out, state: Mutex::new(state) }
    }

    pub fn mute(&self, muted: bool) {
        lock(&self.state).muted = muted;
    }

    pub fn is_muted(&self) -> bool {
        lock(&self.state).muted
    }

    /// What goes on of what the microphone has heard, and how loud that is. Nothing while it is muted.
    pub fn hear(&self, sound: &[i16], now: f64) -> Option<(Vec<u8>, f64)> {
        let mut state = lock(&self.state);
        if state.muted {
            state.louder = 0;
            return None;
        }
        let mut loud = loudness(sound);
        // A room answers for a while after the speaker has fallen silent.
        let is_echo = self.keeps_echo_out && now - state.speaks_at < 0.32;
        let is_louder = is_echo && loud >= (state.speaks_loud * 1.85).max(0.11);
        state.louder = if is_louder { state.louder + 1 } else { 0 };
        if is_echo && state.louder < 2 {
            loud = 0.0;
            return Some((vec![0; sound.len() * 2], loud));
        }
        Some((sound.iter().flat_map(|n| n.to_le_bytes()).collect(), (loud * SHOWN).min(1.0)))
    }

    pub fn play(&self, sound: Vec<u8>) {
        let mut state = lock(&self.state);
        if !sound.is_empty() && state.to_say.len() < MOST_WAITING {
            state.to_say.push_back(sound);
        }
    }

    /// Fills this with what is to be said now, and with silence after that.
    pub fn speak(&self, room: &mut [i16], now: f64) {
        let mut state = lock(&self.state);
        while state.saying.len() < room.len() * 2
            && let Some(next) = state.to_say.pop_front()
        {
            state.saying.extend(next);
        }
        let bytes: Vec<u8> = (0..room.len() * 2).map_while(|_| state.saying.pop_front()).collect();
        let numbers = bytes.as_chunks().0.iter().map(|two| i16::from_le_bytes(*two));
        room.iter_mut().zip(numbers.chain(std::iter::repeat(0))).for_each(|(place, number)| *place = number);
        if bytes.is_empty() {
            state.speaks_loud *= 0.8;
            return;
        }
        let loud = loudness(&room[..bytes.len() / 2]);
        if loud > 0.004 {
            (state.speaks_loud, state.speaks_at) = (loud, now);
        }
    }

    pub fn clear(&self) {
        let mut state = lock(&self.state);
        state.to_say.clear();
        state.saying.clear();
        (state.speaks_loud, state.speaks_at) = (0.0, f64::NEG_INFINITY);
    }

    pub fn is_playing(&self, now: f64) -> bool {
        let state = lock(&self.state);
        now - state.speaks_at < 0.30 || !state.to_say.is_empty() || !state.saying.is_empty()
    }

    pub fn loudness(&self) -> f64 {
        (lock(&self.state).speaks_loud * SHOWN).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_from_which_nothing_comes_is_noticed_once() {
        let mut silence = Silence::default();
        assert!(!silence.is_noticed(0.0, 100.0), "nobody talks");
        silence.begins(100.0);
        assert!(!silence.is_noticed(0.0, 104.9));
        assert!(silence.is_noticed(0.0, 105.0));
        assert!(!silence.is_noticed(0.0, 200.0), "the person knows it now");
        silence.begins(200.0);
        assert!(!silence.is_noticed(0.004, 201.0), "that is a quiet room");
        assert!(!silence.is_noticed(0.0, 300.0));
    }

    #[test]
    fn sound_comes_in_pieces_and_goes_on_in_blocks() {
        let (mut blocks, mut all, mut sizes) = (Blocks::default(), vec![], vec![]);
        let sound: Vec<i16> = (0..5000).collect();
        for piece in sound.chunks(441) {
            blocks.add(piece, |block| {
                all.extend_from_slice(block);
                sizes.push(block.len());
            });
        }
        assert_eq!((sizes, &all[..]), (vec![HEARD; 7], &sound[..HEARD * 7]));
    }

    #[test]
    fn parts_of_any_size_are_said_without_a_gap() {
        let (mixer, sound) = (Mixer::new(true), (1..3000i16).flat_map(i16::to_le_bytes).collect::<Vec<u8>>());
        sound.chunks(1001).for_each(|part| mixer.play(part.to_vec())); // also in the middle of a number
        let mut said = vec![];
        while mixer.is_playing(0.0) && said.len() < 10_000 {
            let mut room = [7; SPOKEN];
            mixer.speak(&mut room, -1.0);
            said.extend(room);
        }
        assert_eq!(said[..2999], (1..3000).collect::<Vec<i16>>());
        assert!(said[2999..].iter().all(|number| *number == 0));
    }

    #[test]
    fn it_does_not_remember_for_ever() {
        let mixer = Mixer::new(true);
        (0..1000).for_each(|_| mixer.play(vec![1; 100]));
        assert_eq!(lock(&mixer.state).to_say.len(), MOST_WAITING);
        mixer.clear();
        assert!(!mixer.is_playing(0.0));
    }
}
