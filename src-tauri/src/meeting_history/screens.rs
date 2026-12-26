//! The text of shared screens kept with a meeting (`screen_text`): which copy
//! of it wins, and removing it from every file that holds it.
//!
//! A screen can only be removed, never edited or put back. So the meeting's
//! file says which screens its parts have, and a copy made earlier brings none
//! of the others back. No file lists what was removed.
use super::*;
use crate::screen_text::{self, Screen};

impl Content {
    /// Once this content updates `saved`, the screens of the parts `saved`
    /// holds are those it still has. Later parts start where it ends.
    pub(crate) fn take_saved_screens(&mut self, saved: &Content) {
        self.screens
            .retain(|screen| screen.at_ms >= saved.duration_ms);
        let later = std::mem::replace(&mut self.screens, saved.screens.clone());
        let held: std::collections::HashSet<&str> =
            saved.screens.iter().map(|s| s.id.as_str()).collect();
        let new = later.into_iter().filter(|s| !held.contains(s.id.as_str()));
        self.screens.extend(new);
        screen_text::fit(&mut self.screens);
    }

    /// The screens never cost a meeting its save: if its file of `bytes` is
    /// over `limit`, the oldest go. True if that can help.
    pub(super) fn shed_screens(&mut self, bytes: usize, limit: u64) -> bool {
        let excess = bytes.saturating_sub(usize::try_from(limit).unwrap_or(usize::MAX));
        if excess == 0 || self.screens.is_empty() {
            return false;
        }
        screen_text::shed(&mut self.screens, excess);
        true
    }
}

fn ids(screens: &[Screen]) -> Vec<String> {
    screens.iter().map(|screen| screen.id.clone()).collect()
}

/// Takes the screens `ids` out of a recovery copy's JSON, and leaves all else
/// in it as it was. `None` if it has none of them.
fn without(bytes: &[u8], ids: &[String]) -> Option<Vec<u8>> {
    let mut copy: Value = serde_json::from_slice(bytes).ok()?;
    let screens = copy
        .get_mut("content")?
        .get_mut("screens")?
        .as_array_mut()?;
    let before = screens.len();
    screens.retain(|screen| {
        let id = screen.get("id").and_then(Value::as_str);
        !id.is_some_and(|id| ids.iter().any(|gone| gone == id))
    });
    (screens.len() < before).then(|| render(&copy))
}

impl Store {
    /// Removes one screen of a saved meeting, or with `None` all of them, if
    /// the meeting is still at `revision`. Returns the meeting, and the IDs of
    /// what went.
    ///
    /// The recovery copies go first, and the meeting's file last: until that
    /// is written the meeting still shows the screen, so an error or a crash
    /// never leaves text on the disk that nothing shows. An error means that
    /// the meeting still has it.
    pub(crate) fn remove_screens(
        &self,
        id: &str,
        revision: u64,
        screen: Option<&str>,
    ) -> Result<(Meeting, Vec<String>), Error> {
        if !valid_id(id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, _) = self.writable()?;
        let mut meeting = self.open_meeting_locked(id)?;
        if meeting.revision != revision {
            return Err(Error::Revision);
        }
        let mut gone = ids(&meeting.content.screens);
        gone.retain(|id| screen.is_none_or(|screen| screen == id));
        if gone.is_empty() {
            return Ok((meeting, gone));
        }
        self.withdraw_question(Some(id));
        self.scrub_copies(&root, &gone)?;
        #[cfg(test)]
        recovery_guard::interrupt("after the copies lost a screen");
        meeting.content.screens.retain(|s| !gone.contains(&s.id));
        // Finishing an interrupted Keep above can have changed the list.
        let mut index_data = self.writable()?.1;
        let position = index_data.meetings.iter().position(|e| e.id == id);
        self.write_meeting_change(
            &root,
            &mut index_data,
            position.ok_or(Error::Missing)?,
            &mut meeting,
            // Removed is removed, even if the list keeps the old revision.
            Unlisted::Saved,
        )?;
        first_save::drop_unplaced(&root.join(id), MEETING);
        Ok((meeting, gone))
    }

    /// Removes the screens `ids` of the session recorded as `recordings`,
    /// which is not saved, from every file that may hold them.
    pub(crate) fn remove_unsaved_screens(
        &self,
        recordings: &[String],
        ids: &[String],
    ) -> Result<(), Error> {
        // With nowhere to write, nothing was written.
        let Some(root) = self.root.clone() else {
            return Ok(());
        };
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        self.ensure_current_deletion_epoch(&root)?;
        self.clear_refused_saves(&root, recordings)?;
        self.scrub_copies(&root, ids)
    }

    /// Rewrites every recovery copy that holds one of the screens `ids`. Call
    /// under the store's lock. One that cannot be read is left, as when its
    /// meeting is deleted: nothing shows or saves it.
    fn scrub_copies(&self, root: &Path, ids: &[String]) -> Result<(), Error> {
        if !root.try_exists().map_err(|_| Error::Unreadable)? {
            return Ok(());
        }
        // Finishes the answers a crash interrupted.
        drop(self.pending_copies());
        for path in Self::copies(root).ok_or(Error::Unreadable)? {
            let bytes = match try_read_bounded(&path, MAX_RECOVERY_BYTES) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return Err(Error::Unreadable),
            };
            let Some(bytes) = without(&bytes, ids) else {
                continue;
            };
            let queued = path.file_name().and_then(|name| name.to_str());
            // A Keep that could not be finished is proven by this very file.
            if path != root.join(RECOVERY)
                && queued.is_none_or(|id| Self::partial_standalone(root, id))
            {
                return Err(Error::Write);
            }
            let written = PreparedWrite::new(&path, &bytes).and_then(|file| {
                #[cfg(test)]
                recovery_guard::interrupt("before a copy lost a screen");
                file.commit()
            });
            if written.is_err() {
                self.drop_unplaced_copies(root);
                return Err(Error::Write);
            }
        }
        // A checkpoint this run could not put in place has the text too. The
        // next one is written from the session.
        first_save::drop_own_checkpoint(root);
        Ok(())
    }

    /// Queued copies are rewritten only to remove a screen. A replacement that
    /// a crash or a refusal kept from its place repeats a copy that is there.
    pub(super) fn drop_unplaced_copies(&self, root: &Path) {
        let queue = root.join(recovery_guard::PENDING);
        for entry in fs::read_dir(queue).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some((id, _)) = name.to_str().and_then(|name| {
                name.strip_prefix('.')?
                    .strip_suffix(".tmp")?
                    .split_once('.')
            }) else {
                continue;
            };
            if valid_id(id) {
                first_save::drop_unplaced(&root.join(recovery_guard::PENDING), id);
            }
        }
    }
}
