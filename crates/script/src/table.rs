// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The table behind dicts and sets. Both keep the order in which things came in, so a script does the same each time.

use crate::compare::{hash, same_key, work};
use crate::fault::Fault;
use crate::value::Value;

const FREE: u32 = u32::MAX;
const GONE: u32 = u32::MAX - 1;
const FEW: usize = 8; // up to so many, looking at all of them is quicker than an index

#[derive(Clone)]
struct Entry {
    hash: u64,
    key: Value, // Unset when it has been taken out
    value: Value,
}

/// The values of a set are not used.
#[derive(Clone, Default)]
pub struct Map {
    entries: Vec<Entry>,
    index: Vec<u32>, // where in entries a key is, by its hash. Empty for a few
    used: usize,
}

impl Map {
    pub fn len(&self) -> usize {
        self.used
    }

    pub fn is_empty(&self) -> bool {
        self.used == 0
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&Value, &Value)> {
        self.full().map(|entry| (&entry.key, &entry.value))
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &Value> {
        self.full().map(|entry| &entry.key)
    }

    fn full(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter().filter(|entry| !matches!(entry.key, Value::Unset))
    }

    fn find(&self, key: &Value, hash: u64) -> Option<usize> {
        let fits =
            |entry: &Entry| entry.hash == hash && !matches!(entry.key, Value::Unset) && same_key(&entry.key, key);
        if self.index.is_empty() {
            return self.entries.iter().position(fits);
        }
        let mask = self.index.len() - 1;
        let mut at = hash as usize & mask;
        loop {
            match self.index[at] {
                FREE => return None,
                GONE => {}
                entry if fits(&self.entries[entry as usize]) => return Some(entry as usize),
                _ => {}
            }
            at = (at + 1) & mask;
        }
    }

    pub fn get(&self, key: &Value) -> Result<Option<&Value>, Fault> {
        Ok(self.find(key, hash(key)?).map(|at| &self.entries[at].value))
    }

    pub fn has(&self, key: &Value) -> Result<bool, Fault> {
        Ok(self.find(key, hash(key)?).is_some())
    }

    /// Gives back what was there before. Then the key keeps its place.
    pub fn put(&mut self, key: Value, value: Value) -> Result<Option<Value>, Fault> {
        let hash = hash(&key)?;
        Ok(self.enter(Entry { hash, key, value }))
    }

    fn enter(&mut self, entry: Entry) -> Option<Value> {
        if let Some(at) = self.find(&entry.key, entry.hash) {
            return Some(std::mem::replace(&mut self.entries[at].value, entry.value));
        }
        let hash = entry.hash;
        self.entries.push(entry);
        self.used += 1;
        if self.entries.len() > FEW && self.entries.len() * 3 > self.index.len() * 2 {
            self.grow();
        } else if !self.index.is_empty() {
            self.note(hash, self.entries.len() - 1);
        }
        None
    }

    fn note(&mut self, hash: u64, entry: usize) {
        let mask = self.index.len() - 1;
        let mut at = hash as usize & mask;
        while self.index[at] < GONE {
            at = (at + 1) & mask;
        }
        self.index[at] = entry as u32;
    }

    fn grow(&mut self) {
        self.entries.retain(|entry| !matches!(entry.key, Value::Unset));
        let size = (self.entries.len() * 3).next_power_of_two();
        self.index.clear();
        self.index.resize(size, FREE);
        for at in 0..self.entries.len() {
            self.note(self.entries[at].hash, at);
        }
    }

    pub fn take(&mut self, key: &Value) -> Result<Option<Value>, Fault> {
        let hash = hash(key)?;
        Ok(self.find(key, hash).map(|at| self.leave(at).1))
    }

    /// The one that came last.
    pub fn pop(&mut self) -> Option<Value> {
        let at = self.entries.iter().rposition(|entry| !matches!(entry.key, Value::Unset))?;
        let key = self.leave(at).0;
        self.entries.truncate(at);
        Some(key)
    }

    fn leave(&mut self, at: usize) -> (Value, Value) {
        let entry = &mut self.entries[at];
        let (key, value) =
            (std::mem::replace(&mut entry.key, Value::Unset), std::mem::replace(&mut entry.value, Value::None));
        if !self.index.is_empty() {
            let mask = self.index.len() - 1;
            let mut place = entry.hash as usize & mask;
            while self.index[place] != at as u32 {
                place = (place + 1) & mask;
            }
            self.index[place] = GONE;
        }
        self.used -= 1;
        (key, value)
    }

    // --- what sets do with each other -----------------------------------------------------------------

    pub fn add_all(&mut self, other: &Map) {
        for entry in other.full() {
            self.enter(entry.clone());
        }
    }

    pub fn with(&self, other: &Map) -> Map {
        let mut all = self.clone();
        all.add_all(other);
        all
    }

    /// Those that are only in one of the two.
    pub fn either(&self, other: &Map) -> Map {
        self.only(other, false).with(&other.only(self, false))
    }

    /// Those that are in the other one, too, or those that are not.
    pub fn only(&self, other: &Map, there: bool) -> Map {
        let _ = work(self.used);
        let mut found = Map::default();
        for entry in self.full().filter(|entry| other.find(&entry.key, entry.hash).is_some() == there) {
            found.enter(entry.clone());
        }
        found
    }

    pub fn is_inside(&self, other: &Map) -> bool {
        self.used <= other.used && self.full().all(|entry| other.find(&entry.key, entry.hash).is_some())
    }

    /// The same number for the same keys, in whatever order they came.
    pub fn hash(&self) -> u64 {
        self.full().fold(self.used as u64, |all, entry| all.wrapping_add(entry.hash.wrapping_mul(entry.hash | 1)))
    }
}
