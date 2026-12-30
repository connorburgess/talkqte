//! Pictures of shared screens, kept with a meeting: what one is, the limits,
//! and the one way in.
//!
//! **Nothing takes a picture yet.** `keep` is the entrance for a later change
//! that does. Until then only tests call it. The text reader (`screen_reader`)
//! hands over text and never comes here.
//!
//! - **One picture:** a JPEG of the shared content, at most 1,920 pixels on
//!   its longest side and 500 KB. `Jpeg` can hold nothing else.
//! - **One meeting:** 200 pictures or 60 MB, all of its parts together. Then
//!   the text goes on and pictures stop. No earlier picture makes room.
//! - **Under Don't save** no picture is written. The text stays in memory, as
//!   it does without one.
//!
//! The files are in `meeting_history/screen_pictures.rs`. A picture goes
//! nowhere else: not into a request, an export, a log, a state or the
//! companion.
use crate::{
    meeting_history::Store,
    screen_text::{reader::Reading, settle::Sample, NotKept, Screen},
    settings::AfterSessionKeep,
    AppState,
};
use serde::{Deserialize, Deserializer, Serialize};

pub(crate) const MAX_SIDE: u32 = 1_920;
pub(crate) const MAX_PICTURE_BYTES: usize = 500_000;
pub(crate) const MAX_PICTURES: usize = 200;
pub(crate) const MAX_MEETING_PICTURE_BYTES: u64 = 60_000_000;

/// What the meeting's file says of a screen's picture. Its file is named after
/// the screen's ID, and no path is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bytes: u32,
}

impl Picture {
    /// The size that the headers of the file at `path` give.
    pub(crate) fn of_file(path: &std::path::Path) -> Option<Self> {
        use std::io::Read;
        const HEADERS: u64 = 64 * 1024;
        let file = std::fs::File::open(path).ok()?;
        let bytes = u32::try_from(file.metadata().ok()?.len()).ok()?;
        let mut start = Vec::new();
        file.take(HEADERS).read_to_end(&mut start).ok()?;
        let (width, height) = size_of(&start)?;
        let picture = Self {
            width,
            height,
            bytes,
        };
        picture.valid().then_some(picture)
    }

    fn valid(self) -> bool {
        let side = 1..=MAX_SIDE;
        side.contains(&self.width)
            && side.contains(&self.height)
            && (1..=MAX_PICTURE_BYTES).contains(&(self.bytes as usize))
    }
}

/// Damaged numbers never cost the screen its text. The file says them again
/// (`Content::find_pictures`).
pub(crate) fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Picture>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    let picture: Option<Picture> = serde_json::from_value(value).ok();
    Ok(picture.filter(|picture| picture.valid()))
}

/// A picture within the limits of one.
#[derive(Clone)]
pub(crate) struct Jpeg {
    bytes: Vec<u8>,
    picture: Picture,
}

impl Jpeg {
    /// `None` for anything but a whole JPEG within the limits.
    pub(crate) fn check(bytes: Vec<u8>) -> Option<Self> {
        if !bytes.ends_with(&[0xff, 0xd9]) {
            return None;
        }
        let (width, height) = size_of(&bytes)?;
        let picture = Picture {
            width,
            height,
            bytes: u32::try_from(bytes.len()).ok()?,
        };
        picture.valid().then_some(Self { bytes, picture })
    }

    /// Makes the picture of a shared screen of `width` by `height` pixels fit:
    /// first a lower quality, then a smaller size. `write` gives the JPEG for a
    /// width, a height and a quality from 0 to 1.
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing takes a picture yet"))]
    pub(crate) fn fit(
        width: u32,
        height: u32,
        mut write: impl FnMut(u32, u32, f32) -> Option<Vec<u8>>,
    ) -> Option<Self> {
        const STEPS: [(u32, f32); 6] = [
            (MAX_SIDE, 0.8),
            (MAX_SIDE, 0.65),
            (MAX_SIDE, 0.5),
            (1_600, 0.5),
            (1_280, 0.5),
            (960, 0.5),
        ];
        let longest = width.max(height);
        if width == 0 || height == 0 {
            return None;
        }
        let scaled = |side: u32, limit: u32| {
            let limit = u64::from(limit.min(longest));
            let scaled = (u64::from(side) * limit + u64::from(longest) / 2) / u64::from(longest);
            u32::try_from(scaled).unwrap_or(limit as u32).max(1)
        };
        STEPS.iter().find_map(|(limit, quality)| {
            Self::check(write(
                scaled(width, *limit),
                scaled(height, *limit),
                *quality,
            )?)
        })
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub(crate) fn picture(&self) -> Picture {
        self.picture
    }
}

/// Width and height, from the headers of a JPEG.
fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let number = |at: usize| Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        // Any number of these may stand before a marker.
        while *bytes.get(at + 1)? == 0xff {
            at += 1;
        }
        match *bytes.get(at + 1)? {
            // The size of the frame, in the forms every web view shows.
            0xc0..=0xc2 => {
                return Some((u32::from(number(at + 7)?), u32::from(number(at + 5)?)));
            }
            // The image itself without a size before it, or no header at all.
            0x00 | 0x01 | 0xd0..=0xda => return None,
            _ => at += 2 + usize::from(number(at + 2)?).max(2),
        }
    }
}

/// Whether a meeting with these screens can take one more picture, of any size
/// that one may have. The page says when it cannot.
pub(crate) fn room<'a>(screens: impl Iterator<Item = &'a Screen>) -> bool {
    let (mut count, mut bytes) = (0, 0);
    for picture in screens.filter_map(|screen| screen.picture) {
        count += 1;
        bytes += u64::from(picture.bytes);
    }
    count < MAX_PICTURES && bytes + MAX_PICTURE_BYTES as u64 <= MAX_MEETING_PICTURE_BYTES
}

/// A shared screen that has settled: its text, its picture, and the coarse
/// sample it settled with. The picture is of the shared content alone, so
/// unlike text from a whole window it needs no words to be kept.
pub(crate) struct Shown {
    pub reading: Reading,
    pub jpeg: Jpeg,
    pub sample: Sample,
}

/// The one way in for a picture. Must run on a worker thread, never in an
/// audio callback: it writes the file. The session's lock is let go meanwhile.
///
/// Without room for a picture, with the disk refusing it, or under Don't save,
/// the text is kept as it would be without one.
#[cfg_attr(not(test), expect(dead_code, reason = "nothing takes a picture yet"))]
pub(crate) fn keep(
    state: &AppState,
    store: &Store,
    shown: &Shown,
    mode: AfterSessionKeep,
    lab_run: bool,
) -> Result<(), NotKept> {
    let session = {
        let runtime = state.0.lock().map_err(|_| NotKept::NoSession)?;
        let room = runtime.engine.admit_shown(shown, lab_run)?;
        (room && mode != AfterSessionKeep::Off).then(|| runtime.engine.session())
    };
    let staged = session.and_then(|session| {
        let id = crate::meeting_history::new_id().ok()?;
        store.stage_picture(session, &id, &shown.jpeg).ok()?;
        Some(id)
    });
    #[cfg(test)]
    crate::meeting_history::interrupt("after a picture is written");
    let kept = match state.0.lock() {
        Ok(mut runtime) => match &staged {
            Some(id) => runtime.engine.keep_shown(id, shown, lab_run),
            None => {
                let names = runtime.engine.names_on_screen();
                runtime.engine.keep_screen(&shown.reading, &names, lab_run)
            }
        },
        Err(_) => Err(NotKept::NoSession),
    };
    if let Some(id) = staged.filter(|_| kept.is_err()) {
        // The session ended, or kept another screen, meanwhile.
        store.unstage_picture(&id);
    }
    kept
}

#[cfg(test)]
#[path = "screen_pictures_tests.rs"]
pub(crate) mod tests;
