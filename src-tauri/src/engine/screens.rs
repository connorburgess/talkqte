//! The screens kept with the running or ended session. See `screen_text` for
//! what one is, `screen_reader` for where they come from, and
//! `screen_pictures` for the pictures that one can have.
use super::Engine;
use crate::{
    meeting_history::Content,
    screen_pictures::Shown,
    screen_text::{admit_at, fit, pieces, settle::Sample, NotKept, Screen, NO_TEXT},
};
use serde::Serialize;

/// For the notebook: how many screens this meeting has, and a number that
/// changes whenever they do. Main window only, and never their text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenCount {
    pub kept: usize,
    /// How many of this session's went to make room for later ones.
    pub dropped: usize,
    pub changes: u64,
}

/// The screens of the meeting on screen, for the person to read and remove.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionScreens {
    /// This session's, on its own clock, as its transcript lines are. Ask
    /// about the live meeting sends these.
    pub screens: Vec<Screen>,
    /// Those of the parts it continues, on the whole meeting's clock.
    pub earlier: Vec<Screen>,
}

/// The coarse sample of each kept picture, by the screen's ID.
pub(super) type Samples = Vec<(String, Sample)>;

/// What a picture's screen holds as text.
fn words_or_note(text: String) -> String {
    if text.trim().is_empty() {
        NO_TEXT.into()
    } else {
        text
    }
}

impl Engine {
    /// The one way into the store, for the app's tick alone
    /// (`Runtime::tend_screen_reader`), which takes readings from
    /// `screen_text::reader::Handover`. Refuses one from any session but the
    /// running one, so nothing read late is kept after Stop.
    pub(crate) fn keep_screen(
        &mut self,
        reading: &crate::screen_text::reader::Reading,
        names: &[String],
        lab_run: bool,
    ) -> Result<(), NotKept> {
        use crate::screen_text::admit;
        let running = self.state.live
            && !self.live_stopping
            && self.state.status == super::Status::Running
            && self.state.session == reading.session;
        if lab_run || !running {
            return Err(NotKept::NoSession);
        }
        if !pieces::worth_keeping(&reading.pieces, names) {
            return Err(NotKept::TooFewWords);
        }
        let text = pieces::arrange(&reading.pieces);
        if self.screens_removed_text.covers(&text) {
            return Err(NotKept::Removed);
        }
        admit(&self.screens, reading.at_ms, &text)?;
        let screen = Screen {
            id: crate::meeting_history::new_id().map_err(|_| NotKept::NoSession)?,
            at_ms: reading.at_ms,
            text,
            picture: None,
        };
        self.screens.push(screen);
        self.screens_dropped += fit(&mut self.screens);
        self.screens_changed();
        Ok(())
    }

    /// Whether a screen with a picture may be kept now, and if so, whether the
    /// meeting has room for the picture. For `screen_pictures::keep` alone.
    pub(crate) fn admit_shown(&self, shown: &Shown, lab_run: bool) -> Result<bool, NotKept> {
        let reading = &shown.reading;
        let running = self.state.live
            && !self.live_stopping
            && self.state.status == super::Status::Running
            && self.state.session == reading.session;
        if lab_run || !running {
            return Err(NotKept::NoSession);
        }
        let text = pieces::arrange(&reading.pieces);
        let removed = &self.screens_removed_text;
        if removed.covers(&text) || removed.covers_picture(&shown.sample) {
            return Err(NotKept::Removed);
        }
        admit_at(&self.screens, reading.at_ms)?;
        // Two charts can have the same words, or none. If the last one has no
        // sample, its words decide.
        let same = self.screens.last().is_some_and(|last| {
            let sample = self.screen_samples.iter().find(|(id, _)| *id == last.id);
            sample.map_or(last.text == text, |(_, sample)| {
                sample.agrees(&shown.sample) && last.text == words_or_note(text.clone())
            })
        });
        if same {
            return Err(NotKept::Same);
        }
        let earlier = self.resumed.iter().flat_map(|r| &r.earlier.screens);
        Ok(crate::screen_pictures::room(earlier.chain(&self.screens)))
    }

    /// Adds the screen whose picture was written as `id`, if it still may be
    /// kept. For `screen_pictures::keep` alone.
    pub(crate) fn keep_shown(
        &mut self,
        id: &str,
        shown: &Shown,
        lab_run: bool,
    ) -> Result<(), NotKept> {
        if !self.admit_shown(shown, lab_run)? {
            // Only another screen, kept meanwhile, can have taken the room.
            return Err(NotKept::TooSoon);
        }
        self.screens.push(Screen {
            id: id.to_owned(),
            at_ms: shown.reading.at_ms,
            text: words_or_note(pieces::arrange(&shown.reading.pieces)),
            picture: Some(shown.jpeg.picture()),
        });
        self.screen_samples
            .push((id.to_owned(), shown.sample.clone()));
        self.screens_dropped += fit(&mut self.screens);
        self.screens_changed();
        Ok(())
    }

    /// The names this Mac knows of people in the call, which video tiles show.
    pub(crate) fn names_on_screen(&self) -> Vec<String> {
        let named = self.state.speaker_names.values();
        named.chain(&self.state.user_name).cloned().collect()
    }

    pub(crate) fn set_screen_reading(
        &mut self,
        reading: Option<crate::screen_reader::ScreenReading>,
    ) {
        if self.state.screen_reading != reading {
            self.state.screen_reading = reading;
            self.changed();
        }
    }

    pub(crate) fn session_screens(&self) -> SessionScreens {
        SessionScreens {
            screens: self.screens.clone(),
            earlier: self
                .resumed
                .as_ref()
                .map(|resumed| resumed.earlier.screens.clone())
                .unwrap_or_default(),
        }
    }

    /// Forgets the screens with these IDs, and withdraws a question that
    /// would send one. The caller has removed them from the disk. True if
    /// such a question was out.
    pub(crate) fn forget_screens(&mut self, ids: &[String]) -> bool {
        self.screens_removed.extend_from_slice(ids);
        // Also for a screen that has made room for later ones since.
        let withdrew = self.meeting_qa.forget_screens(ids);
        let before = self.screen_count();
        // Only a running session can read the same slide again.
        if self.state.live && self.state.status == super::Status::Running {
            let earlier = self.resumed.iter().flat_map(|r| &r.earlier.screens);
            let held = self.screens.iter().chain(earlier);
            for screen in held.filter(|screen| ids.contains(&screen.id)) {
                if screen.has_words() {
                    self.screens_removed_text.add(&screen.text);
                }
                let mut samples = self.screen_samples.iter();
                if let Some((_, sample)) = samples.find(|(id, _)| *id == screen.id) {
                    self.screens_removed_text.add_picture(sample.clone());
                }
            }
        }
        self.screen_samples.retain(|(id, _)| !ids.contains(id));
        let gone = |screen: &Screen| ids.contains(&screen.id);
        self.screens.retain(|screen| !gone(screen));
        if let Some(resumed) = &mut self.resumed {
            resumed.earlier.screens.retain(|screen| !gone(screen));
        }
        if self.screen_count() != before {
            self.screens_changed();
        }
        withdrew
    }

    /// For a copy of this session's meeting made before the session lock was
    /// let go: takes out the screens that the person removed since.
    pub(crate) fn drop_removed_screens(&self, content: &mut Content) {
        let removed = |screen: &Screen| self.screens_removed.contains(&screen.id);
        content.screens.retain(|screen| !removed(screen));
    }

    #[cfg(test)]
    pub(crate) fn push_screen_for_test(&mut self, screen: Screen) {
        self.screens.push(screen);
    }

    /// For a new session, or one that turned out empty.
    pub(super) fn clear_screens(&mut self) {
        self.screens.clear();
        self.screens_removed.clear();
        self.screens_removed_text.clear();
        self.screen_samples.clear();
        self.screens_dropped = 0;
        self.screen_edits = 0;
        self.state.screens = None;
    }

    pub(crate) fn screen_edits(&self) -> u64 {
        self.screen_edits
    }

    fn screen_count(&self) -> usize {
        let earlier = self.resumed.as_ref();
        self.screens.len() + earlier.map_or(0, |resumed| resumed.earlier.screens.len())
    }

    fn screens_changed(&mut self) {
        self.screen_edits = self.screen_edits.wrapping_add(1);
        self.count_screens();
        self.changed();
    }

    /// Brings the notebook's count up to date. Absent while there is nothing
    /// to say, so a meeting without screens is published as before.
    pub(super) fn count_screens(&mut self) {
        let kept = self.screen_count();
        self.state.screens = (kept > 0 || self.screen_edits > 0).then_some(ScreenCount {
            kept,
            dropped: self.screens_dropped,
            changes: self.screen_edits,
        });
    }

    /// This session's screens as its saved part holds them. Their times stay
    /// inside the part, so that a later one always starts after them
    /// (`Content::take_saved_screens`).
    pub(super) fn own_screens(&self) -> Vec<Screen> {
        let last = self.state.elapsed_ms.saturating_sub(1);
        self.screens
            .iter()
            .cloned()
            .map(|mut screen| {
                screen.at_ms = screen.at_ms.min(last);
                screen
            })
            .collect()
    }
}

#[cfg(test)]
impl Engine {
    /// A screen with fictional text that names `word`, kept now.
    pub(crate) fn show_screen_for_test(&mut self, word: &str) {
        let reading = crate::screen_text::reader::Reading {
            session: self.state.session.clone(),
            at_ms: self.state.elapsed_ms,
            pieces: vec![crate::screen_text::pieces::Piece {
                text: format!(
                    "{word} slide: the fictional café reopens on the fourteenth of March at noon"
                ),
                x: 0.1,
                y: 0.1,
                w: 0.5,
                h: 0.04,
            }],
        };
        self.keep_screen(&reading, &[], false).unwrap();
    }
}
