//! Commitments the person made from a marked transcript line.
//!
//! They live in the meeting's `meeting.json` as `lineCommitments`, apart from
//! the commitments confirmed from notes: an entry there without a note line
//! makes the whole meeting unreadable, here and in older builds.
//!
//! An entry holds the line's time, its place when made (a hint) and a
//! fingerprint of its words, never the words. Every read finds the line again
//! and shows its words as they are now, or none. What the person typed (who,
//! due, their own wording) is stored as typed.
//!
//! The list belongs to the saved meeting and not to its `Content`, so the
//! running session, a resumed part and the recovery copy cannot hold it, and
//! an update of the content leaves it in place. Writing it changes neither
//! the meeting's revision nor the list of meetings, as for a mark.

use super::commitments::{
    now_ms, sanitize_correction, CommitmentCorrection, CommitmentId, CommitmentRecord,
    CommitmentSourceRef, CommitmentStatus, UpdateCommitmentInput, MAX_COMMITMENTS_PER_MEETING,
};
use super::removed_commitment::RemovedRecord;
use super::series_changes::fingerprint;
use super::{new_id, valid_id, Error, Line, Meeting, Store};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashSet;

/// One entry as `meeting.json` stores it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LineCommitment {
    /// Random and assigned by Rust, as for a commitment from notes.
    id: String,
    /// The line's time.
    at_ms: u64,
    /// 0-based place of the line when the commitment was made. A hint: lines
    /// have no ID, and an echo answer moves every later line.
    line: usize,
    /// Fingerprint of the line's words.
    words: String,
    /// What the person typed. `owner` is always there.
    correction: CommitmentCorrection,
    status: CommitmentStatus,
    made_at_ms: u64,
    updated_at_ms: u64,
}

/// What the page sends to keep a marked line: the line as it showed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepLineCommitmentInput {
    pub meeting_id: String,
    pub line_index: usize,
    pub at_ms: u64,
    pub text: String,
    #[serde(default)]
    pub correction: CommitmentCorrection,
}

/// A damaged value is no entries, and a damaged entry is only itself: neither
/// may make the meeting unreadable.
pub(super) fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<LineCommitment>, D::Error> {
    let Value::Array(values) = Value::deserialize(d)? else {
        return Ok(Vec::new());
    };
    let mut seen = HashSet::new();
    Ok(values
        .into_iter()
        .filter_map(|value| serde_json::from_value::<LineCommitment>(value).ok())
        .filter(|item| item.well_formed() && seen.insert(item.id.clone()))
        .take(MAX_COMMITMENTS_PER_MEETING)
        .collect())
}

impl LineCommitment {
    fn well_formed(&self) -> bool {
        valid_id(&self.id)
            && valid_id(&self.words)
            && self.correction.owner.is_some()
            && self.correction.valid()
            && self.updated_at_ms >= self.made_at_ms
    }

    /// Where the line is now: at the stored place, or else the only line with
    /// its time and words. A likely echo is never it, and neither is a guess
    /// at a nearby line.
    fn find(&self, transcript: &[Line]) -> Option<usize> {
        let same = |line: &Line| {
            !line.echo && line.at_ms == self.at_ms && fingerprint(&line.text) == self.words
        };
        if transcript.get(self.line).is_some_and(same) {
            return Some(self.line);
        }
        let mut found = transcript
            .iter()
            .enumerate()
            .filter(|(_, line)| same(line))
            .map(|(index, _)| index);
        match (found.next(), found.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }

    /// As the ordinary record every reader of commitments knows, with the
    /// line as its only source. A line that is not found gives no source and
    /// no words, and asks for nothing to be confirmed again: it can only be
    /// removed.
    fn record(&self, meeting: &Meeting) -> CommitmentRecord {
        let found = self
            .find(&meeting.content.transcript)
            .map(|index| (index, &meeting.content.transcript[index]));
        CommitmentRecord {
            id: CommitmentId {
                meeting_id: meeting.id.clone(),
                notes_revision: 0,
                action_id: self.id.clone(),
            },
            meeting_title: meeting.title.clone(),
            meeting_revision: meeting.revision,
            meeting_started_at_ms: meeting.content.started_at_ms,
            meeting_archived: meeting.archived,
            sources: found
                .map(|(line_index, line)| CommitmentSourceRef::Transcript {
                    line_index,
                    at_ms: line.at_ms,
                    text: line.text.clone(),
                })
                .into_iter()
                .collect(),
            quoted_text: found.map_or_else(String::new, |(_, line)| line.text.clone()),
            correction: self.correction.clone(),
            status: self.status,
            confirmed_at_ms: self.made_at_ms,
            updated_at_ms: self.updated_at_ms,
            // No time of its own is stored: it was closed at its last change.
            closed_at_ms: (self.status == CommitmentStatus::Closed).then_some(self.updated_at_ms),
            needs_reconfirmation: found.is_none(),
        }
    }
}

impl Meeting {
    /// The commitments from marked lines, as records.
    pub(super) fn line_commitment_records(&self) -> impl Iterator<Item = CommitmentRecord> + '_ {
        self.line_commitments.iter().map(|item| item.record(self))
    }

    /// How many of them the Commitments view lists as open.
    pub(super) fn open_line_commitments(&self) -> usize {
        self.line_commitments
            .iter()
            .filter(|item| {
                item.status == CommitmentStatus::Open
                    && item.find(&self.content.transcript).is_some()
            })
            .count()
    }

    /// Puts a removed one back in its place. The mark is not asked for, and
    /// neither is the line: taking a mark off leaves its commitment, and one
    /// whose line changed stays in its meeting without the words. Refused
    /// when it is there, when a line with this time and these words has
    /// another one by now, and at the limit.
    pub(super) fn put_line_commitment_back(
        &mut self,
        at: usize,
        item: &LineCommitment,
    ) -> Result<(), Error> {
        let list = &mut self.line_commitments;
        if list.iter().any(|other| other.id == item.id) {
            return Err(Error::UndoThere);
        }
        let twin = |other: &LineCommitment| other.at_ms == item.at_ms && other.words == item.words;
        if list.iter().any(twin) {
            return Err(Error::UndoTaken);
        }
        if self.commitments_full() {
            return Err(Error::UndoFull);
        }
        let list = &mut self.line_commitments;
        list.insert(at.min(list.len()), item.clone());
        Ok(())
    }

    /// Both kinds count towards the one limit.
    pub(super) fn commitments_full(&self) -> bool {
        self.content.commitments.len() + self.line_commitments.len() >= MAX_COMMITMENTS_PER_MEETING
    }

    /// A file that holds more than the limit across both kinds keeps the ones
    /// from notes, which older builds also read.
    pub(super) fn bound_line_commitments(&mut self) {
        let room = MAX_COMMITMENTS_PER_MEETING.saturating_sub(self.content.commitments.len());
        self.line_commitments.truncate(room);
    }
}

/// A commitment from a line needs a person: the line alone says nothing
/// about who it is for.
fn with_owner(correction: CommitmentCorrection) -> Result<CommitmentCorrection, Error> {
    let correction = sanitize_correction(correction)?;
    if correction.owner.is_none() {
        return Err(Error::LineCommitmentOwner);
    }
    Ok(correction)
}

impl Store {
    /// Keeps a marked line of a saved meeting as a commitment for the person
    /// named in `correction.owner`. The line must be at that place with that
    /// time and those words, marked and not a likely echo. Nothing else makes
    /// one: a mark alone never does. A line has at most one, and so do all
    /// lines of the meeting that share a time and words.
    ///
    /// No revision is asked for, unlike a change or a removal: what could
    /// have changed is the line, and its place, time, words and mark are
    /// checked here under the lock.
    pub fn keep_line_commitment(
        &self,
        input: KeepLineCommitmentInput,
    ) -> Result<CommitmentRecord, Error> {
        self.keep_line_commitment_at(input, now_ms())
    }

    pub(crate) fn keep_line_commitment_at(
        &self,
        input: KeepLineCommitmentInput,
        timestamp_ms: u64,
    ) -> Result<CommitmentRecord, Error> {
        if !valid_id(&input.meeting_id) {
            return Err(Error::Missing);
        }
        let correction = with_owner(input.correction)?;

        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, _) = self.writable()?;
        let mut meeting = self.open_meeting_locked(&input.meeting_id)?;
        let transcript = &meeting.content.transcript;
        let line = transcript
            .get(input.line_index)
            .filter(|line| {
                line.marked
                    && !line.echo
                    && line.at_ms == input.at_ms
                    && line.text == input.text
                    && !line.text.trim().is_empty()
            })
            .ok_or(Error::LineCommitmentLine)?;
        let kept = |item: &LineCommitment| item.find(transcript) == Some(input.line_index);
        if meeting.line_commitments.iter().any(kept) {
            return Err(Error::CommitmentExists);
        }
        // One with this time and these words would find this line too once
        // its own is gone, whether it is found now or not.
        let words = fingerprint(&line.text);
        let twin = |item: &LineCommitment| item.at_ms == line.at_ms && item.words == words;
        if meeting.line_commitments.iter().any(twin) {
            return Err(Error::LineCommitmentTwin);
        }
        if meeting.commitments_full() {
            return Err(Error::CommitmentsFull);
        }
        let item = LineCommitment {
            id: new_id()?,
            at_ms: line.at_ms,
            line: input.line_index,
            words,
            correction,
            status: CommitmentStatus::Open,
            made_at_ms: timestamp_ms,
            updated_at_ms: timestamp_ms,
        };
        meeting.line_commitments.push(item.clone());
        Self::write_meeting(&root, &mut meeting)?;
        Ok(item.record(&meeting))
    }

    /// Changes what the person typed or whether it is open. Refused once the
    /// line is no longer found, and when it would leave no person.
    pub(super) fn update_line_commitment_at(
        &self,
        input: UpdateCommitmentInput,
        timestamp_ms: u64,
    ) -> Result<CommitmentRecord, Error> {
        if !valid_id(&input.id.action_id) {
            return Err(Error::CommitmentMissing);
        }
        let correction = input.correction.map(with_owner).transpose()?;

        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, _) = self.writable()?;
        let mut meeting = self.open_meeting_locked(&input.id.meeting_id)?;
        if meeting.revision != input.meeting_revision {
            return Err(Error::Revision);
        }
        let at = meeting
            .line_commitments
            .iter()
            .position(|item| item.id == input.id.action_id)
            .ok_or(Error::CommitmentMissing)?;
        if meeting.line_commitments[at]
            .find(&meeting.content.transcript)
            .is_none()
        {
            return Err(Error::LineCommitmentGone);
        }
        let item = &mut meeting.line_commitments[at];
        if let Some(correction) = correction {
            item.correction = correction;
        }
        if let Some(status) = input.status {
            item.status = status;
        }
        item.updated_at_ms = timestamp_ms.max(item.made_at_ms);
        let item = item.clone();
        Self::write_meeting(&root, &mut meeting)?;
        Ok(item.record(&meeting))
    }

    /// Removes it, also when its line is no longer found.
    pub(super) fn remove_line_commitment(
        &self,
        id: &CommitmentId,
        meeting_revision: u64,
    ) -> Result<(), Error> {
        if !valid_id(&id.action_id) {
            return Err(Error::CommitmentMissing);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, _) = self.writable()?;
        let mut meeting = self.open_meeting_locked(&id.meeting_id)?;
        if meeting.revision != meeting_revision {
            return Err(Error::Revision);
        }
        let at = meeting
            .line_commitments
            .iter()
            .position(|item| item.id == id.action_id)
            .ok_or(Error::CommitmentMissing)?;
        let removed = meeting.line_commitments.remove(at);
        Self::write_meeting(&root, &mut meeting)?;
        self.hold_removed(id, at, RemovedRecord::FromLine(removed));
        Ok(())
    }
}

#[cfg(test)]
#[path = "line_commitments_tests.rs"]
mod tests;
