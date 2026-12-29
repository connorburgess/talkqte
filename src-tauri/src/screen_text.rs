//! Text read from a shared screen, kept with the meeting so that Ask can use
//! it: the bounds, and what a kept screen is.
//!
//! `screen_reader` reads the meeting's window and hands over text with
//! positions (`reader`); `settle` says when, `pieces` makes lines of it, and
//! `Engine::keep_screen` is the only function that adds a screen. A picture
//! never comes this far.
//!
//! What happens at each limit:
//!
//! - **2,000 characters a screen.** The text ends at the last whole line that
//!   fits and says that the rest was left out.
//! - **One every 15 seconds.** A screen that comes sooner is not kept, and is
//!   read again once the 15 seconds have passed.
//! - **120 an hour.** Further screens are not kept until the oldest of those
//!   120 is an hour old.
//! - **480 screens or 256 KiB a meeting.** The oldest go first. The text is
//!   counted as JSON writes it, which is how both the file and a request hold
//!   it. That is a sixty-fourth of the meeting's file and half of the largest
//!   Ask request; Ask leaves out more of them when the transcript needs the
//!   room (`meeting_qa/screens.rs`).
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) mod pieces;
pub(crate) mod reader;
pub(crate) mod settle;

pub const MAX_CHARS: usize = 2_000;
pub const SPACING_MS: u64 = 15_000;
pub const MAX_PER_HOUR: usize = 120;
pub const MAX_SCREENS: usize = 480;
pub const MAX_BYTES: usize = 256 * 1024;

/// One kept screen: its text, and when it was shown on the meeting's clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    /// Random, so it names this screen in every copy of the meeting.
    pub id: String,
    pub at_ms: u64,
    pub text: String,
}

impl Screen {
    pub(crate) fn valid(&self) -> bool {
        crate::meeting_history::valid_id(&self.id)
            && !self.text.trim().is_empty()
            && self.text.chars().count() <= MAX_CHARS
            && !self.text.chars().any(|c| c.is_control() && c != '\n')
    }

    /// Its size as JSON writes it, with the comma after it.
    pub(crate) fn bytes(&self) -> usize {
        serde_json::to_vec(self).map_or(MAX_BYTES, |bytes| bytes.len() + 1)
    }
}

/// Whether `screens` are well formed, each once, and within the bounds.
pub(crate) fn valid(screens: &[Screen]) -> bool {
    let mut seen = std::collections::HashSet::new();
    screens.len() <= MAX_SCREENS
        && screens
            .iter()
            .all(|screen| screen.valid() && seen.insert(screen.id.as_str()))
        && screens.iter().map(Screen::bytes).sum::<usize>() <= MAX_BYTES
}

/// Drops the oldest screens until the rest are within a meeting's bounds.
/// Returns how many went.
pub(crate) fn fit(screens: &mut Vec<Screen>) -> usize {
    screens.sort_by_key(|screen| screen.at_ms);
    let mut bytes: usize = screens.iter().map(Screen::bytes).sum();
    let mut gone = 0;
    while screens.len() - gone > MAX_SCREENS || bytes > MAX_BYTES {
        bytes -= screens[gone].bytes();
        gone += 1;
    }
    screens.drain(..gone);
    gone
}

/// Drops the oldest screens until at least `excess` bytes went with them.
pub(crate) fn shed(screens: &mut Vec<Screen>, excess: usize) {
    let mut freed = 0;
    let gone = screens
        .iter()
        .take_while(|screen| {
            let more = freed < excess;
            freed += screen.bytes();
            more
        })
        .count();
    screens.drain(..gone);
}

/// Screens are an extra: whatever is wrong with them, the meeting is read.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Screen>, D::Error> {
    Value::deserialize(d).map(readable)
}

/// The screens in a file's `screens` that are read. It can hold more: ones
/// that are damaged, repeated or over the bounds. Nothing shows those.
pub(crate) fn readable(value: Value) -> Vec<Screen> {
    let Value::Array(values) = value else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut screens: Vec<Screen> = values
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .filter(|screen: &Screen| screen.valid() && seen.insert(screen.id.clone()))
        .collect();
    fit(&mut screens);
    screens
}

/// Whether a file's `screens` holds more than `readable` gives, so that the
/// page can offer to clear what it cannot show.
pub(crate) fn skips(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Array(held) => readable(value.clone()).len() < held.len(),
        _ => true,
    }
}

/// Why a screen that was read is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotKept {
    /// Not the running session, or a lab run.
    NoSession,
    TooSoon,
    HourFull,
    TooFewWords,
    /// The last kept screen says the same.
    Same,
    /// The person removed most of this text in this session.
    Removed,
}

/// The text the person removed in the running session, so that the same
/// slide, still shown, is not kept again. Holds a number for each line and
/// not the line. In memory only.
#[derive(Default)]
pub(crate) struct Removed {
    keys: std::hash::RandomState,
    lines: std::collections::HashSet<u64>,
}

impl Removed {
    pub(crate) fn add(&mut self, text: &str) {
        for (key, _) in self.keyed(text) {
            self.lines.insert(key);
        }
    }

    /// Whether most of `text` was removed, counted in letters and digits, so
    /// that a clock or a changed name does not make it another text.
    pub(crate) fn covers(&self, text: &str) -> bool {
        let (mut all, mut gone) = (0, 0);
        for (key, length) in self.keyed(text) {
            all += length;
            gone += if self.lines.contains(&key) { length } else { 0 };
        }
        gone * 2 > all
    }

    pub(crate) fn clear(&mut self) {
        self.lines.clear();
    }

    /// Each piece of each line, without case, spaces and signs, which
    /// recognition does not always give alike.
    fn keyed(&self, text: &str) -> Vec<(u64, usize)> {
        use std::hash::BuildHasher;
        text.split(['\n', '|'])
            .map(|piece| {
                let letters = piece.chars().filter(|c| c.is_alphanumeric());
                letters.flat_map(char::to_lowercase).collect::<String>()
            })
            .filter(|piece| !piece.is_empty())
            .map(|piece| (self.keys.hash_one(&piece), piece.chars().count()))
            .collect()
    }
}

/// Whether a screen with `text`, shown at `at_ms`, may join `kept`.
pub(crate) fn admit(kept: &[Screen], at_ms: u64, text: &str) -> Result<(), NotKept> {
    const HOUR_MS: u64 = 3_600_000;
    let Some(last) = kept.last() else {
        return Ok(());
    };
    if at_ms < last.at_ms.saturating_add(SPACING_MS) {
        return Err(NotKept::TooSoon);
    }
    let recent = kept
        .iter()
        .filter(|screen| screen.at_ms.saturating_add(HOUR_MS) > at_ms);
    if recent.count() >= MAX_PER_HOUR {
        return Err(NotKept::HourFull);
    }
    if last.text == text {
        return Err(NotKept::Same);
    }
    Ok(())
}

#[cfg(test)]
#[path = "screen_text/tests.rs"]
mod tests;
