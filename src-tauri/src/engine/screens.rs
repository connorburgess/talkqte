//! The screens kept with the running or ended session. See `screen_text` for
//! what one is, and `screen_reader` for where they come from.
use super::Engine;
use crate::{meeting_history::Content, screen_text::Screen};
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
    ) -> Result<(), crate::screen_text::NotKept> {
        use crate::screen_text::{admit, fit, pieces, NotKept};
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
        };
        self.screens.push(screen);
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
                self.screens_removed_text.add(&screen.text);
            }
        }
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

    /// For a new session, or one that turned out empty.
    pub(super) fn clear_screens(&mut self) {
        self.screens.clear();
        self.screens_removed.clear();
        self.screens_removed_text.clear();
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
