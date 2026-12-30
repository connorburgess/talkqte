//! Text read from a shared screen, kept with the meeting so that Ask can use
//! it: the bounds, and what a kept screen is.
//!
//! `screen_reader` reads the meeting's window and hands over text with
//! positions (`reader`); `settle` says when, `pieces` makes lines of it, and
//! `Engine::keep_screen` is the only function that adds one. It never has a
//! picture. A screen can hold one (`screen_pictures`), but nothing in the app
//! takes any yet.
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
//!   room (`meeting_qa/screens.rs`). A screen with a picture stays: once no
//!   other is left to go, the oldest of these lose their text only.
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

/// Stands for the text of a picture in which none was read. An entry without
/// text would not be valid to builds from before pictures: they would show
/// nothing of it, and drop it at the next change of the meeting.
pub(crate) const NO_TEXT: &str = "No text was read from this picture.";
/// The same for text that went to make room for later screens.
pub(crate) const TEXT_LEFT_OUT: &str = "The text of this picture was left out to make room.";

/// One kept screen: its text, and when it was shown on the meeting's clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    /// Random, so it names this screen in every copy of the meeting.
    pub id: String,
    pub at_ms: u64,
    pub text: String,
    /// The size of its picture, if it has one. Absent without, so such a
    /// screen is written as before there were any.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::screen_pictures::lenient"
    )]
    pub picture: Option<crate::screen_pictures::Picture>,
}

impl Screen {
    /// Whether its text is what a screen said, and not one of the two notes
    /// above. Ask sends no other.
    pub(crate) fn has_words(&self) -> bool {
        self.text != NO_TEXT && self.text != TEXT_LEFT_OUT
    }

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

/// Makes room until the rest are within a meeting's bounds: the oldest screens
/// without a picture go first, then the text of the oldest pictures. Returns
/// how many screens or texts went.
pub(crate) fn fit(screens: &mut Vec<Screen>) -> usize {
    screens.sort_by_key(|screen| screen.at_ms);
    let mut count = screens.len();
    let mut bytes: usize = screens.iter().map(Screen::bytes).sum();
    let mut gone = 0;
    screens.retain(|screen| {
        let goes = screen.picture.is_none() && (count > MAX_SCREENS || bytes > MAX_BYTES);
        if goes {
            count -= 1;
            bytes -= screen.bytes();
            gone += 1;
        }
        !goes
    });
    for screen in screens.iter_mut() {
        if bytes <= MAX_BYTES {
            break;
        }
        let freed = leave_out_text(screen);
        bytes -= freed;
        gone += usize::from(freed > 0);
    }
    // Far more pictures than a meeting takes: a file changed by hand.
    screens.drain(..screens.len().saturating_sub(MAX_SCREENS));
    gone
}

/// Leaves out the text of a screen with a picture. Returns the bytes freed.
fn leave_out_text(screen: &mut Screen) -> usize {
    let before = screen.bytes();
    if screen.has_words() && screen.text.len() > TEXT_LEFT_OUT.len() {
        screen.text = TEXT_LEFT_OUT.into();
    }
    before - screen.bytes()
}

/// As `fit`, until at least `excess` bytes went. In the end the pictures'
/// entries go too: no screen costs a meeting its save.
pub(crate) fn shed(screens: &mut Vec<Screen>, excess: usize) {
    let mut freed = 0;
    screens.retain(|screen| {
        let goes = screen.picture.is_none() && freed < excess;
        freed += if goes { screen.bytes() } else { 0 };
        !goes
    });
    for screen in screens.iter_mut() {
        if freed < excess {
            freed += leave_out_text(screen);
        }
    }
    screens.retain(|screen| {
        let goes = freed < excess;
        freed += if goes { screen.bytes() } else { 0 };
        !goes
    });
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
    /// The last kept screen says, or shows, the same.
    Same,
    /// The person removed most of this text, or this picture, in this session.
    Removed,
}

/// What the person removed in the running session, so that the same slide,
/// still shown, is not kept again. Holds a number for each line and not the
/// line, and of a picture its coarse sample. In memory only.
#[derive(Default)]
pub(crate) struct Removed {
    keys: std::hash::RandomState,
    lines: std::collections::HashSet<u64>,
    samples: Vec<settle::Sample>,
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

    /// For a chart or a photo, which has no words to know it by.
    pub(crate) fn add_picture(&mut self, sample: settle::Sample) {
        self.samples.push(sample);
    }

    pub(crate) fn covers_picture(&self, sample: &settle::Sample) -> bool {
        self.samples.iter().any(|gone| gone.agrees(sample))
    }

    pub(crate) fn clear(&mut self) {
        self.lines.clear();
        self.samples.clear();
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
    admit_at(kept, at_ms)?;
    if kept.last().is_some_and(|last| last.text == text) {
        return Err(NotKept::Same);
    }
    Ok(())
}

/// Whether the limits on how often leave room for a screen at `at_ms`.
pub(crate) fn admit_at(kept: &[Screen], at_ms: u64) -> Result<(), NotKept> {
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
    Ok(())
}

#[cfg(test)]
#[path = "screen_text/tests.rs"]
mod tests;
