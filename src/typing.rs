//! What was typed into a terminal and its program doesn't have yet. Core counts what the
//! program got. When the connection goes, the rest is kept, with what is typed until it is back. The same
//! program gets all of that once, in order, or nothing: the end of a line alone would run as half
//! a command.

use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const MOST: usize = 64 << 10;
pub const LONGEST: Duration = Duration::from_secs(10);
/// Somebody who goes on typing without a pause like this is still in the same line.
const PAUSE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Typing {
    /// The process it is typed for.
    program: Option<u64>,
    /// How many bytes it got in all. None: an older core, on another machine, doesn't count, and
    /// nothing is kept.
    received: Option<u64>,
    rest: VecDeque<Piece>,
    away: bool,
    /// More was typed than is kept.
    too_much: bool,
    /// The start of this line was dropped: when its last key came.
    dropping: Option<Instant>,
}

struct Piece {
    bytes: Vec<u8>,
    at: Instant,
    /// Else it is what the pointer did, which is over when the connection is back.
    typed: bool,
}

pub fn ends_line(bytes: &[u8]) -> bool {
    matches!(bytes.last(), Some(b'\r' | b'\n')) || bytes == b"\x1b[13u" || clears_line(bytes)
}

/// Ctrl+C, also as programs with the kitty keyboard get it.
fn clears_line(bytes: &[u8]) -> bool {
    matches!(bytes, b"\x03" | b"\x1b[99;5u")
}

impl Typing {
    /// Whether this goes to core now, and not later or never.
    pub fn passes(&mut self, bytes: &[u8], typed: bool, now: Instant) -> bool {
        if self.away && !typed { return false; }
        if typed && !self.away {
            let same_line = self.dropping.take().is_some_and(|last| now.duration_since(last) < PAUSE);
            if same_line && !clears_line(bytes) {
                self.dropping = (!ends_line(bytes)).then_some(now);
                return false;
            }
        }
        if self.received.is_some() {
            self.rest.push_back(Piece { bytes: bytes.to_vec(), at: now, typed });
            if self.away { self.limit(); }
        }
        !self.away
    }

    /// The program got so many more bytes.
    pub fn confirmed(&mut self, bytes: u64) {
        self.received = self.received.map(|received| received + bytes);
        let mut bytes = usize::try_from(bytes).unwrap_or(usize::MAX);
        while let Some(piece) = self.rest.front_mut() {
            if piece.bytes.len() > bytes {
                piece.bytes.drain(..bytes);
                return;
            }
            bytes -= piece.bytes.len();
            self.rest.pop_front();
        }
    }

    pub fn lost(&mut self) { self.away = true; }

    pub fn is_away(&self) -> bool { self.away }

    /// Whether the terminal was attached with this process.
    pub fn is_for(&self, program: u64) -> bool { self.program == Some(program) }

    /// When the last key of a line came whose rest is dropped. None: it is over.
    pub fn dropping(&self) -> Option<Instant> { self.dropping }

    /// What was typed up to now never gets there: the rest of its line doesn't either, unless it is over.
    pub fn drop_line(&mut self, last: Instant, is_over: bool) { self.dropping = (!is_over).then_some(last); }

    /// Whether what is typed now can still go to the program later.
    pub fn keeps(&self, now: Instant) -> bool {
        self.away && self.received.is_some() && !self.too_much && !self.too_long(now)
    }

    fn too_long(&self, now: Instant) -> bool {
        self.rest.front().is_some_and(|first| now.duration_since(first.at) > LONGEST)
    }

    fn limit(&mut self) {
        self.too_much |= self.rest.iter().map(|piece| piece.bytes.len()).sum::<usize>() > MOST;
        // The last piece says whether a line goes on.
        if self.too_much { self.rest.drain(..self.rest.len().saturating_sub(1)); }
    }

    /// The terminal is attached again, with this record, and its program got so many bytes in all:
    /// what goes to it before anything else, or why that is dropped.
    pub fn back(&mut self, terminal: &Value, received: Option<u64>, now: Instant) -> Result<Vec<u8>, &'static str> {
        let program = terminal["pid"].as_u64();
        let same = program.is_some() && program == self.program;
        // Core may not have come to say what the program still got.
        if same && !self.too_much && let (Some(known), Some(received)) = (self.received, received) {
            self.confirmed(received.saturating_sub(known));
        }
        self.rest.retain(|piece| piece.typed);
        self.limit();
        let (too_much, too_long) = (std::mem::take(&mut self.too_much), self.too_long(now));
        (self.program, self.received, self.away) = (program, received, false);
        let rest = std::mem::take(&mut self.rest);
        let Some(last) = rest.back() else { return Ok(Vec::new()) };
        let why = if !same { "its program can be another one now" }
            else if too_much { "it is too much" }
            else if too_long { "that took too long" }
            else { return Ok(rest.into_iter().flat_map(|piece| piece.bytes).collect()) };
        self.drop_line(last.at, ends_line(&last.bytes));
        Err(why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(ms: u64) -> Instant {
        static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
        *START + Duration::from_millis(ms)
    }

    fn record(pid: u64) -> Value { json!({"pid": pid}) }

    fn attached() -> Typing {
        let mut typing = Typing::default();
        assert_eq!(typing.back(&record(7), Some(0), at(0)), Ok(vec![]));
        typing
    }

    /// What of it goes to core, typed a tenth of a second apart.
    fn types(typing: &mut Typing, text: &str, from: u64) -> String {
        text.bytes().enumerate().filter(|(i, b)| typing.passes(&[*b], true, at(from + *i as u64 * 100))).map(|(_, b)| char::from(b)).collect()
    }

    #[test]
    fn what_was_not_confirmed_goes_once_with_what_is_typed_meanwhile() {
        let mut typing = attached();
        assert_eq!(types(&mut typing, "abcd", 0), "abcd");
        typing.confirmed(2);
        typing.passes(b"paste", true, at(400));
        typing.confirmed(3);
        assert!(typing.passes(b"mouse", false, at(400)));
        typing.lost();
        assert!(!typing.passes(b"mouse", false, at(400)));
        assert_eq!(types(&mut typing, "e\r", 500), "");
        // Five were confirmed, and the program got two more.
        assert_eq!(typing.back(&record(7), Some(7), at(900)), Ok(b"tee\r".to_vec()));
        // The view sends that, and it all arrives before the next time.
        assert!(typing.passes(b"tee\r", true, at(900)) && typing.passes(b"mouse", false, at(900)));
        typing.confirmed(1);
        typing.lost();
        assert_eq!(typing.back(&record(7), Some(11), at(1000)), Ok(vec![]));
        // What the pointer did counts too, sent or not.
        assert!(typing.passes(b"mouse", false, at(1000)) && typing.passes(b"xy", true, at(1000)));
        typing.lost();
        assert_eq!(typing.back(&record(7), Some(17), at(1100)), Ok(b"y".to_vec()));
    }

    #[test]
    fn a_program_that_is_another_one_is_counted_anew() {
        let mut typing = attached();
        types(&mut typing, "abc\r", 0);
        typing.lost();
        assert!(typing.back(&record(8), Some(2), at(500)).is_err());
        assert_eq!(types(&mut typing, "de", 500), "de");
        typing.lost();
        assert_eq!(typing.back(&record(8), Some(3), at(800)), Ok(b"e".to_vec()));
        // One that says less than before: what it confirmed is not sent again.
        types(&mut typing, "f", 800);
        typing.lost();
        assert_eq!(typing.back(&record(8), Some(0), at(900)), Ok(b"f".to_vec()));
    }

    #[test]
    fn of_what_is_dropped_no_part_goes() {
        for (why, size, back, program) in [
            ("another program", 1, 500, record(8)), ("nobody knows which", 1, 500, Value::Null),
            ("too long", 1, 10_101, record(7)), ("too much", MOST, 500, record(7)),
        ] {
            let mut typing = attached();
            types(&mut typing, "a", 100);
            typing.lost();
            assert!(!typing.passes(&vec![b'x'; size], true, at(back - 100)));
            assert!(typing.back(&program, Some(0), at(back)).is_err(), "{why}");
            assert_eq!(types(&mut typing, "end\rnext\r", back), "next\r", "{why}");
        }
        let mut typing = attached();
        typing.lost();
        assert!(!typing.passes(&vec![b'x'; MOST], true, at(1)) && typing.keeps(at(10_001)) && !typing.keeps(at(10_002)));
        assert_eq!(typing.back(&record(7), Some(0), at(10_001)).map(|kept| kept.len()), Ok(MOST), "just as much and as long as is kept");
    }

    #[test]
    fn after_a_dropped_line_typing_works_again() {
        let dropped = |typed: &str| {
            let mut typing = attached();
            typing.lost();
            types(&mut typing, typed, 0);
            assert!(typing.back(&record(8), Some(0), at(500)).is_err());
            typing
        };
        assert_eq!(types(&mut dropped("a\r"), "ls\r", 500), "ls\r", "that line was over");
        assert_eq!(types(&mut dropped("a"), "ls\r", 1000), "ls\r", "somebody paused, and saw it");
        assert_eq!(types(&mut dropped("a"), "b\x03ls\r", 500), "\x03ls\r", "Ctrl+C clears the line, also what of it is there");
        let mut nothing = attached();
        nothing.lost();
        assert_eq!(nothing.back(&record(8), Some(0), at(20_000)), Ok(vec![]), "nothing was typed: nothing is dropped");
        assert_eq!(types(&mut nothing, "ls\r", 20_000), "ls\r");
    }

    #[test]
    fn a_core_that_does_not_count_has_nothing_kept() {
        let mut typing = Typing::default();
        assert!(!typing.keeps(at(0)), "never attached");
        assert_eq!(typing.back(&record(7), None, at(0)), Ok(vec![]));
        assert_eq!(types(&mut typing, "ab", 0), "ab");
        typing.lost();
        assert!(!typing.keeps(at(200)));
        assert_eq!(types(&mut typing, "c", 200), "");
        assert_eq!(typing.back(&record(7), None, at(400)), Ok(vec![]));
        assert_eq!(types(&mut typing, "d\r", 400), "d\r");
    }
}
