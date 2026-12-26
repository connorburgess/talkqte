//! Undo for the last commitment the person removed.
//!
//! A removal keeps the record it took out, and its place, in memory: one, for
//! this launch only, never on disk. The next removal replaces it. Deleting
//! its meeting, or every meeting, drops it before the deletion answers, so
//! its words never outlive one.
//!
//! The page names the removal by the commitment's ID and nothing else. What
//! goes back is what Rust took out, so no page can change a record this way.
//! No revision is asked for, as for a line kept as a commitment: everything
//! that could be in the way is checked here, under the store's lock.
//!
//! Whether its source still matches is not part of the record. Every read
//! works that out, so one whose notes changed meanwhile comes back as
//! "Needs reconfirmation" and one whose line changed comes back without
//! words, exactly as if they had never been removed.
//!
//! A removal leaves the commitment's tick for the next call stored, leading
//! to no row (`next_call.rs`). The same ID back makes it lead there again,
//! unless the list was emptied meanwhile, and then it stays empty.

use super::commitments::{CommitmentId, CommitmentRecord, ConfirmedCommitment};
use super::{
    read_bounded, read_meeting, Error, Found, LineCommitment, Meeting, PreparedWrite, Store,
    MAX_MEETING_BYTES,
};
use serde::Serialize;

/// The last removed commitment and where it was in its meeting's list.
pub(super) struct Removed {
    id: CommitmentId,
    at: usize,
    record: RemovedRecord,
}

pub(super) enum RemovedRecord {
    FromNotes(ConfirmedCommitment),
    FromLine(LineCommitment),
}

/// What Undo came to, for the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CommitmentUndo {
    /// The same record is back.
    Restored { record: Box<CommitmentRecord> },
    /// Nothing changed, and trying again cannot help.
    Ended { message: &'static str },
}

impl Error {
    /// Whether a refused Undo stays refused. After any other error the
    /// record is still held and Undo can be tried again.
    fn ends_undo(self) -> bool {
        matches!(
            self,
            Error::Missing
                | Error::UndoGone
                | Error::UndoThere
                | Error::UndoTaken
                | Error::UndoFull
        )
    }
}

impl Store {
    /// Call under the store's lock, once the removal is written.
    pub(super) fn hold_removed(&self, id: &CommitmentId, at: usize, record: RemovedRecord) {
        if let Ok(mut held) = self.removed_commitment.lock() {
            *held = Some(Removed {
                id: id.clone(),
                at,
                record,
            });
        }
    }

    /// Drops the held record of one meeting, or whichever is held.
    pub(super) fn drop_removed(&self, meeting_id: Option<&str>) {
        // A deletion must reach the words whatever happened to this lock.
        let mut held = self
            .removed_commitment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        held.take_if(|held| meeting_id.is_none_or(|id| id == held.id.meeting_id));
    }

    #[cfg(test)]
    pub(crate) fn holds_removed(&self) -> bool {
        self.removed_commitment.lock().unwrap().is_some()
    }

    /// Puts the last removed commitment back as it was, if it is that one.
    pub fn undo_remove_commitment(&self, id: &CommitmentId) -> Result<CommitmentUndo, Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let mut held = self
            .removed_commitment
            .lock()
            .map_err(|_| Error::Unreadable)?;
        let answer = match held.as_ref().filter(|held| &held.id == id) {
            Some(removed) => self.put_removed_back(removed),
            // Another removal took its place: that one stays held.
            None => {
                return Ok(CommitmentUndo::Ended {
                    message: Error::UndoGone.message(),
                })
            }
        };
        match answer {
            Ok(record) => {
                *held = None;
                Ok(CommitmentUndo::Restored {
                    record: Box::new(record),
                })
            }
            Err(error) if error.ends_undo() => {
                *held = None;
                Ok(CommitmentUndo::Ended {
                    message: error.message(),
                })
            }
            Err(error) => Err(error),
        }
    }

    fn put_removed_back(&self, removed: &Removed) -> Result<CommitmentRecord, Error> {
        let id = &removed.id.meeting_id;
        let (root, mut index_data) = self.writable()?;
        let position = index_data
            .meetings
            .iter()
            .position(|entry| &entry.id == id)
            .ok_or(Error::Missing)?;
        let path = Self::meeting_path(&root, id);
        let before = read_bounded(&path, MAX_MEETING_BYTES).ok_or(Error::Unreadable)?;
        let mut meeting = match read_meeting(&path, id) {
            Found::Meeting(meeting) => *meeting,
            Found::Newer => return Err(Error::Newer),
            Found::Unreadable => return Err(Error::Unreadable),
        };
        meeting.folder = index_data.meetings[position].folder.clone();
        match &removed.record {
            // As for the removal: the revision and the list stay as they are.
            RemovedRecord::FromLine(item) => {
                meeting.put_line_commitment_back(removed.at, item)?;
                Self::write_meeting(&root, &mut meeting)?;
            }
            RemovedRecord::FromNotes(item) => {
                meeting.put_commitment_back(removed.at, item)?;
                meeting.revision = meeting.revision.checked_add(1).ok_or(Error::Invalid)?;
                if !meeting.content.valid() {
                    return Err(Error::Invalid);
                }
                let (bytes, outcome) = Self::render_meeting(&mut meeting)?;
                let file = PreparedWrite::new(&path, &bytes).map_err(|_| Error::Write)?;
                index_data.meetings[position] = meeting.summary();
                let index = Self::prepare_index_data(&root, &index_data)?;
                file.commit().map_err(|_| Error::Write)?;
                // A disk that refuses to take the file back too leaves the
                // commitment saved, and the list catches up later.
                if index.commit().is_err() && Self::put_back(&path, &before) {
                    return Err(Error::Write);
                }
                self.record_cue_history_outcome(outcome);
            }
        }
        meeting
            .commitment_record(&removed.id)
            .ok_or(Error::Unreadable)
    }
}

impl Meeting {
    fn commitment_record(&self, id: &CommitmentId) -> Option<CommitmentRecord> {
        let from_notes = self.content.commitments.iter();
        from_notes
            .map(|item| super::commitments::project_record(self, item))
            .chain(self.line_commitment_records())
            .find(|record| &record.id == id)
    }
}

#[cfg(test)]
#[path = "removed_commitment_tests.rs"]
mod tests;
