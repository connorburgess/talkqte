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

/// A saved meeting as the page opens it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Opened {
    #[serde(flatten)]
    pub(crate) meeting: Meeting,
    /// Its file also holds text from a shared screen that is damaged or over
    /// the bounds. That is never shown; removing all of it clears it. Absent
    /// without any. A write of the meeting leaves such text out, so what a
    /// change returns never has it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) screens_skipped: bool,
}

pub(super) fn ids(screens: &[Screen]) -> Vec<String> {
    screens.iter().map(|screen| screen.id.clone()).collect()
}

/// Takes the screens `ids` out of `content`, a file's JSON, and with `skipped`
/// also what the reader skips there, which nothing shows. All else stays as it
/// was. False if there is nothing to take.
fn take_out(content: &mut Value, ids: &[String], skipped: bool) -> bool {
    let Some(content) = content.as_object_mut() else {
        return false;
    };
    let Some(held) = content.get_mut("screens").filter(|held| !held.is_null()) else {
        return false;
    };
    if !skipped {
        let Some(screens) = held.as_array_mut() else {
            return false;
        };
        let before = screens.len();
        screens.retain(|screen| {
            let id = screen.get("id").and_then(Value::as_str);
            !id.is_some_and(|id| ids.iter().any(|gone| gone == id))
        });
        return screens.len() < before;
    }
    let mut left = screen_text::readable(held.clone());
    left.retain(|screen| !ids.contains(&screen.id));
    let left = serde_json::json!(left);
    if *held == left {
        return false;
    }
    *held = left;
    true
}

/// Whose recovery copies also lose what the reader skips in them.
struct Whose<'a> {
    meeting: Option<&'a str>,
    recordings: &'a [String],
}

impl Whose<'_> {
    fn copy(&self, copy: &Value) -> bool {
        let text = |value: &Value, id: &str| value.as_str() == Some(id);
        self.meeting
            .is_some_and(|id| copy.get("keptId").is_some_and(|kept| text(kept, id)))
            || copy
                .pointer("/content/recordingIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .any(|held| self.recordings.iter().any(|id| text(held, id)))
    }
}

/// A recovery copy without the screens `ids`. `None` if that changes nothing.
/// What this build skips in a copy of another version may be sound there, so
/// such a copy loses `ids` alone.
fn without(bytes: &[u8], ids: &[String], all_of: Option<&Whose>) -> Option<Vec<u8>> {
    let mut copy: Value = serde_json::from_slice(bytes).ok()?;
    let ours = version_of(&copy) == Some(VERSION);
    let skipped = ours && all_of.is_some_and(|whose| whose.copy(&copy));
    take_out(copy.get_mut("content")?, ids, skipped).then(|| render(&copy))
}

impl Store {
    /// Opens a saved meeting for the page. Writes nothing.
    pub(crate) fn open_for_page(&self, id: &str) -> Result<Opened, Error> {
        const KEY: &[u8] = b"\"screens\"";
        if !valid_id(id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock();
        let meeting = self.open_meeting_locked(id)?;
        let root = self.root.as_deref().ok_or(Error::Off)?;
        // Most files have no such list, and are not read as JSON twice.
        let screens_skipped = read_bounded(&Self::meeting_path(root, id), MAX_MEETING_BYTES)
            .filter(|bytes| bytes.windows(KEY.len()).any(|part| part == KEY))
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|file| screen_text::skips(&file["screens"]));
        Ok(Opened {
            meeting,
            screens_skipped,
        })
    }

    /// Removes one screen of a saved meeting, or with `None` all of them, if
    /// the meeting is still at `revision`. Returns the meeting, and the IDs of
    /// what went. All of them includes what the reader skips as damaged or
    /// over the bounds, here and in the meeting's recovery copies.
    ///
    /// The pictures go first, then the recovery copies, and the meeting's file
    /// last: until that is written the meeting still shows the screen, so an
    /// error or a crash never leaves a picture or text on the disk that nothing
    /// shows. An error means that the meeting still has the entry.
    /// `PictureGone` and `PicturesGone` say that pictures are deleted all the
    /// same.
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
        let meeting = self.open_meeting_locked(id)?;
        if meeting.revision != revision {
            return Err(Error::Revision);
        }
        let mut gone = ids(&meeting.content.screens);
        gone.retain(|id| screen.is_none_or(|screen| screen == id));
        let all = screen.is_none();
        let changes = !gone.is_empty() || (all && Self::skips_screens(&root, id)?);
        if !changes && !all {
            return Ok((meeting, gone));
        }
        if changes {
            self.withdraw_question(Some(id));
        }
        let mut files = gone.clone();
        if all {
            files.extend(Self::skipped_ids(&root, id));
        }
        let pictures = self.delete_pictures(&root, Some(id), &files, all)?;
        self.finish_removal(&root, meeting, gone, changes, all)
            .map_err(|error| {
                if pictures {
                    Error::pictures_gone(all)
                } else {
                    error
                }
            })
    }

    /// The rest of `remove_screens`, once the pictures are deleted.
    fn finish_removal(
        &self,
        root: &Path,
        mut meeting: Meeting,
        gone: Vec<String>,
        changes: bool,
        all: bool,
    ) -> Result<(Meeting, Vec<String>), Error> {
        let id = meeting.id.clone();
        let whose = Whose {
            meeting: Some(&id),
            recordings: &meeting.content.recording_ids,
        };
        self.scrub_copies(root, &gone, all.then_some(&whose))?;
        if !changes {
            return Ok((meeting, gone));
        }
        #[cfg(test)]
        recovery_guard::interrupt("after the copies lost a screen");
        meeting.content.screens.retain(|s| !gone.contains(&s.id));
        // Finishing an interrupted Keep above can have changed the list.
        let mut index_data = self.writable()?.1;
        let position = index_data.meetings.iter().position(|e| e.id == id);
        self.write_meeting_change(
            root,
            &mut index_data,
            position.ok_or(Error::Missing)?,
            &mut meeting,
            // Removed is removed, even if the list keeps the old revision.
            Unlisted::Saved,
        )?;
        first_save::drop_unplaced(&root.join(&id), MEETING);
        Ok((meeting, gone))
    }

    /// The IDs in the file of meeting `id` of the screens the reader skips.
    fn skipped_ids(root: &Path, id: &str) -> Vec<String> {
        let bytes = read_bounded(&Self::meeting_path(root, id), MAX_MEETING_BYTES);
        let file = bytes.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        let screens = file.as_ref().and_then(|file| file["screens"].as_array());
        let id = |screen: &Value| screen["id"].as_str().map(str::to_owned);
        screens.into_iter().flatten().filter_map(id).collect()
    }

    /// Whether the file of meeting `id` holds screens that the reader skips.
    fn skips_screens(root: &Path, id: &str) -> Result<bool, Error> {
        let bytes = read_bounded(&Self::meeting_path(root, id), MAX_MEETING_BYTES);
        let file = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let mut file: Value = file.ok_or(Error::Unreadable)?;
        Ok(take_out(&mut file, &[], true))
    }

    /// Removes the screens `ids` of the session recorded as `recordings`,
    /// which is not saved, from every file that may hold them. With `all`, its
    /// copies also lose what the reader skips in them.
    pub(crate) fn remove_unsaved_screens(
        &self,
        recordings: &[String],
        ids: &[String],
        all: bool,
    ) -> Result<(), Error> {
        // With nowhere to write, nothing was written.
        let Some(root) = self.root.clone() else {
            return Ok(());
        };
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        self.ensure_current_deletion_epoch(&root)?;
        let gone = || Error::pictures_gone(all);
        let pictures =
            self.delete_pictures(&root, None, ids, false)
                .map_err(|error| match error {
                    Error::PictureGone => gone(),
                    error => error,
                })?;
        let rest = || {
            if !ids.is_empty() {
                self.clear_refused_saves(&root, recordings)?;
            }
            let whose = Whose {
                meeting: None,
                recordings,
            };
            self.scrub_copies(&root, ids, all.then_some(&whose))
        };
        rest().map_err(|error| if pictures { gone() } else { error })
    }

    /// Rewrites every recovery copy that holds one of the screens `ids`, and
    /// those of `all_of` that hold what the reader skips. Call under the
    /// store's lock. One that cannot be read is left, as when its
    /// meeting is deleted: nothing shows or saves it.
    fn scrub_copies(
        &self,
        root: &Path,
        ids: &[String],
        all_of: Option<&Whose>,
    ) -> Result<(), Error> {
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
            let Some(bytes) = without(&bytes, ids, all_of) else {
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
        if !ids.is_empty() {
            first_save::drop_own_checkpoint(root);
        }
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
