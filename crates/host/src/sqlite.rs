// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The little that is needed of SQLite, with the one that Windows has. All unsafe code about it is here.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;

const OK: c_int = 0;
const ROW: c_int = 100;
const DONE: c_int = 101;
const READ_WRITE_CREATE_ONE_AT_A_TIME: c_int = 0x2 | 0x4 | 0x1_0000;

#[link(name = "winsqlite3", kind = "raw-dylib")]
unsafe extern "system" {
    fn sqlite3_open_v2(name: *const c_char, db: *mut *mut c_void, flags: c_int, system: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: *mut c_void) -> c_int;
    fn sqlite3_busy_timeout(db: *mut c_void, milliseconds: c_int) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        text: *const c_char,
        size: c_int,
        made: *mut *mut c_void,
        rest: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_bind_int64(made: *mut c_void, which: c_int, value: i64) -> c_int;
    fn sqlite3_bind_double(made: *mut c_void, which: c_int, value: f64) -> c_int;
    fn sqlite3_bind_text(made: *mut c_void, which: c_int, text: *const c_char, size: c_int, free: isize) -> c_int;
    fn sqlite3_step(made: *mut c_void) -> c_int;
    fn sqlite3_finalize(made: *mut c_void) -> c_int;
    fn sqlite3_last_insert_rowid(db: *mut c_void) -> i64;
    #[cfg(test)]
    fn sqlite3_column_text(made: *mut c_void, which: c_int) -> *const c_char;
    #[cfg(test)]
    fn sqlite3_column_count(made: *mut c_void) -> c_int;
}

/// What a question mark stands for.
pub enum Of<'a> {
    Whole(i64),
    Number(f64),
    Text(&'a str),
    Nothing,
}

pub struct Database(*mut c_void);

// SAFETY: it was opened for one thread at a time, and whoever has it is the only one.
unsafe impl Send for Database {}

impl Database {
    pub fn open(path: &str) -> Result<Database, String> {
        let (name, mut db) = (CString::new(path).map_err(|no| no.to_string())?, ptr::null_mut());
        // SAFETY: both live as long as the call. Also after an error, db is what has to be closed.
        let done = unsafe { sqlite3_open_v2(name.as_ptr(), &mut db, READ_WRITE_CREATE_ONE_AT_A_TIME, ptr::null()) };
        let db = Database(db);
        if done != OK {
            return Err(db.trouble());
        }
        // SAFETY: it is open. This long another LightTravel may write.
        unsafe { sqlite3_busy_timeout(db.0, 10_000) };
        Ok(db)
    }

    fn trouble(&self) -> String {
        // SAFETY: SQLite always has a text, also for a database that it could not open, and it lives until the next call.
        unsafe { CStr::from_ptr(sqlite3_errmsg(self.0)) }.to_string_lossy().into_owned()
    }

    /// Carries out one sentence of SQL. Gives back the number of the row that was added last.
    pub fn run(&self, sentence: &str, values: &[Of]) -> Result<i64, String> {
        self.each(sentence, values, |_| ())?;
        // SAFETY: it is open.
        Ok(unsafe { sqlite3_last_insert_rowid(self.0) })
    }

    fn each(&self, sentence: &str, values: &[Of], mut row: impl FnMut(*mut c_void)) -> Result<(), String> {
        let size = c_int::try_from(sentence.len()).map_err(|no| no.to_string())?;
        let mut made = ptr::null_mut();
        // SAFETY: SQLite reads no more than size. What it has made is given back below, whatever happens.
        let mut done =
            unsafe { sqlite3_prepare_v2(self.0, sentence.as_ptr().cast(), size, &mut made, ptr::null_mut()) };
        for (which, value) in (1..).zip(values) {
            if done != OK {
                break;
            }
            // SAFETY: the texts live until the end of this function, so SQLite needs no copies (0) of them.
            done = unsafe {
                match value {
                    Of::Whole(n) => sqlite3_bind_int64(made, which, *n),
                    Of::Number(n) => sqlite3_bind_double(made, which, *n),
                    Of::Text(text) => sqlite3_bind_text(made, which, text.as_ptr().cast(), text.len() as c_int, 0),
                    Of::Nothing => OK, // which is what it is without a value
                }
            };
        }
        if done == OK {
            loop {
                // SAFETY: it was made without an error.
                done = unsafe { sqlite3_step(made) };
                if done != ROW {
                    break;
                }
                row(made);
            }
        }
        let trouble = (done != DONE).then(|| self.trouble());
        // SAFETY: nobody uses it after this. Nothing that was not made is fine, too.
        unsafe { sqlite3_finalize(made) };
        trouble.map_or(Ok(()), Err)
    }

    /// All rows as texts, for tests. Nothing is an empty one.
    #[cfg(test)]
    pub fn rows(&self, question: &str) -> Vec<Vec<String>> {
        let mut rows = vec![];
        let row = |made| {
            // SAFETY: a row is there, and these texts live until the next step.
            rows.push(unsafe {
                let text = |which| match sqlite3_column_text(made, which) {
                    text if text.is_null() => String::new(),
                    text => CStr::from_ptr(text).to_string_lossy().into_owned(),
                };
                (0..sqlite3_column_count(made)).map(text).collect()
            });
        };
        self.each(question, &[], row).unwrap();
        rows
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        // SAFETY: nobody uses it after this.
        unsafe { sqlite3_close_v2(self.0) };
    }
}
