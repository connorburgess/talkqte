//! What the person chose to bring to their next call.
//!
//! One optional list, `nextCall`, at the top of `index.json`. An entry is IDs
//! and numbers and nothing else: no words, title, name or fingerprint. An open
//! question is its series, its meeting, the revision of that meeting's kept
//! notes and the line number. A commitment is the identity Rust already gave
//! it, with the series whose page it was ticked on, if any.
//!
//! A stored choice never makes a row. Every read builds the rows from what the
//! meetings hold now and only then asks which of them are chosen, so a choice
//! whose source changed matches nothing: there are no old words to show, and a
//! row of another series cannot be reached.
//!
//! Ticking writes `index.json` only. No meeting file and no meeting revision
//! changes.

use super::commitments::{project_record, CommitmentId, CommitmentRecord, CommitmentStatus};
use super::series::extract_meeting_loose_ends;
use super::series_changes::{copy_stale, StoredSeries};
use super::{
    read_meeting, valid_id, Availability, Error, Found, LooseEndItem, LooseEndSection, Meeting,
    SeriesMeetingEntry, Store,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// Most choices the list holds, over every series and meeting.
pub const MAX_NEXT_CALL: usize = 50;

/// One choice as `index.json` stores it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum StoredChoice {
    #[serde(rename_all = "camelCase")]
    Question {
        series_id: String,
        meeting_id: String,
        /// Of the meeting's kept notes when it was ticked. It rises on every
        /// change of those notes, so with the line number it names one line.
        notes_revision: u64,
        /// 1-based line in those notes.
        line_number: usize,
    },
    #[serde(rename_all = "camelCase")]
    Commitment {
        meeting_id: String,
        /// 0 for a commitment made from a marked line.
        notes_revision: u64,
        action_id: String,
        /// The series whose page it was ticked on. Absent when it was ticked
        /// outside any series: unlinking its meeting then leaves it chosen.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        series_id: Option<String>,
    },
}

impl StoredChoice {
    fn well_formed(&self) -> bool {
        match self {
            Self::Question {
                series_id,
                meeting_id,
                notes_revision,
                line_number,
            } => {
                valid_id(series_id)
                    && valid_id(meeting_id)
                    && *notes_revision >= 1
                    && *line_number >= 1
            }
            Self::Commitment {
                meeting_id,
                action_id,
                series_id,
                ..
            } => {
                valid_id(meeting_id)
                    && valid_id(action_id)
                    && series_id.as_deref().is_none_or(valid_id)
            }
        }
    }

    fn meeting_id(&self) -> &str {
        match self {
            Self::Question { meeting_id, .. } | Self::Commitment { meeting_id, .. } => meeting_id,
        }
    }

    /// The series it was ticked under, if any.
    fn series_id(&self) -> Option<&str> {
        match self {
            Self::Question { series_id, .. } => Some(series_id),
            Self::Commitment { series_id, .. } => series_id.as_deref(),
        }
    }

    /// Whether both are the same choice. A commitment is one commitment
    /// whichever page it was ticked on.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Question { .. }, Self::Question { .. }) => self == other,
            (
                Self::Commitment {
                    meeting_id,
                    notes_revision,
                    action_id,
                    ..
                },
                Self::Commitment {
                    meeting_id: other_meeting,
                    notes_revision: other_revision,
                    action_id: other_action,
                    ..
                },
            ) => {
                meeting_id == other_meeting
                    && notes_revision == other_revision
                    && action_id == other_action
            }
            _ => false,
        }
    }
}

/// A value that is not a list is no choices, and an entry this build cannot
/// read drops itself alone. `deletions.rs` parses the whole file strictly at
/// launch, so this field must never be able to fail a parse: a damaged list
/// may not make Meetings unreadable or stop that cleanup.
pub(super) fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<StoredChoice>, D::Error> {
    let Value::Array(values) = Value::deserialize(d)? else {
        return Ok(Vec::new());
    };
    let mut kept: Vec<StoredChoice> = Vec::new();
    for value in values {
        let Ok(choice) = serde_json::from_value::<StoredChoice>(value) else {
            continue;
        };
        if kept.len() < MAX_NEXT_CALL
            && choice.well_formed()
            && !kept.iter().any(|other| other.same(&choice))
        {
            kept.push(choice);
        }
    }
    Ok(kept)
}

/// Drops every choice whose meeting is not listed, and every choice ticked
/// under a series that is gone or no longer holds its meeting. The one rule
/// for every path that removes a meeting, unlinks one or dissolves a series.
/// Returns whether any went. It never asks for a write by itself.
pub(super) fn prune(
    choices: &mut Vec<StoredChoice>,
    series: &[StoredSeries],
    is_listed: impl Fn(&str) -> bool,
) -> bool {
    let before = choices.len();
    choices.retain(|choice| {
        is_listed(choice.meeting_id())
            && choice
                .series_id()
                .is_none_or(|id| name_if_linked(series, id, choice.meeting_id()).is_some())
    });
    choices.len() != before
}

/// The series' name, if it is there and holds the meeting.
fn name_if_linked<'a>(
    series: &'a [StoredSeries],
    series_id: &str,
    meeting_id: &str,
) -> Option<&'a str> {
    series
        .iter()
        .find(|item| item.links.id == series_id)
        .filter(|item| item.links.meeting_ids.iter().any(|id| id == meeting_id))
        .map(|item| item.links.name.as_str())
}

/// What the page sends to tick or untick a row. It carries no words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NextCallChoice {
    /// An open question on a series page: the meeting's revision as the page
    /// read it, and the line in its kept notes.
    #[serde(rename_all = "camelCase")]
    Question {
        series_id: String,
        meeting_id: String,
        meeting_revision: u64,
        line_number: usize,
    },
    /// A commitment, with the series whose page it is ticked on, if any.
    #[serde(rename_all = "camelCase")]
    Commitment {
        id: CommitmentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        series_id: Option<String>,
    },
}

/// A chosen row as its source reads now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NextCallRow {
    #[serde(rename_all = "camelCase")]
    Question {
        series_id: String,
        series_name: String,
        meeting_title: String,
        meeting_started_at_ms: u64,
        item: LooseEndItem,
    },
    #[serde(rename_all = "camelCase")]
    Commitment {
        record: CommitmentRecord,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        series_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        series_name: Option<String>,
    },
}

/// Why a stored choice leads to no row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gone {
    NotesChanged,
    LineChanged,
    Closed,
    Removed,
    Unavailable,
}

/// How many stored choices lead to no row, by reason. Counts only: nothing
/// here says which, or what they said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextCallGone {
    /// The kept notes behind an open question or a commitment changed.
    pub notes_changed: usize,
    /// The line a commitment was made from changed, became an echo or went.
    pub line_changed: usize,
    /// The commitment was closed.
    pub closed: usize,
    /// The commitment was removed from its meeting.
    pub removed: usize,
    /// The meeting could not be read. While its file is there, `goneOnly`
    /// leaves such a choice stored, so it is counted again.
    pub unavailable: usize,
}

impl NextCallGone {
    fn count(&mut self, reason: Gone) {
        *match reason {
            Gone::NotesChanged => &mut self.notes_changed,
            Gone::LineChanged => &mut self.line_changed,
            Gone::Closed => &mut self.closed,
            Gone::Removed => &mut self.removed,
            Gone::Unavailable => &mut self.unavailable,
        } += 1;
    }
}

/// Every stored choice: its row, or a count under the reason it has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextCallListing {
    pub availability: Availability,
    /// In the order they were ticked.
    pub rows: Vec<NextCallRow>,
    /// Still stored, until `clear_next_call` with `goneOnly`.
    pub gone: NextCallGone,
}

/// What `clear_next_call` took away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextCallCleared {
    /// How many stored choices went.
    pub removed: usize,
    /// Of those, the ones that led to no row, by reason.
    pub gone: NextCallGone,
}

/// An open question of a series page that is chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChosenQuestion {
    pub meeting_id: String,
    pub line_number: usize,
}

/// Which rows of one series read are chosen. Each names a row the same read
/// returned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesChosen {
    pub questions: Vec<ChosenQuestion>,
    pub commitments: Vec<CommitmentId>,
}

/// The open question at that line of the meeting's kept notes, as they are.
fn open_question(meeting: &Meeting, line_number: usize) -> Option<LooseEndItem> {
    extract_meeting_loose_ends(meeting)
        .items
        .into_iter()
        .find(|item| {
            item.section == LooseEndSection::OpenQuestions
                && item.citation.line_number == line_number
        })
}

/// The commitment as its meeting holds it now, if it is open and its source
/// still matches: the rule the Commitments view lists by.
fn open_commitment(
    meeting: &Meeting,
    notes_revision: u64,
    action_id: &str,
) -> Result<CommitmentRecord, Gone> {
    let record = if notes_revision == 0 {
        meeting
            .line_commitment_records()
            .find(|record| record.id.action_id == action_id)
    } else {
        meeting
            .content
            .commitments
            .iter()
            .find(|item| item.action_id == action_id && item.notes_revision == notes_revision)
            .map(|item| project_record(meeting, item))
    }
    .ok_or(Gone::Removed)?;
    if record.status != CommitmentStatus::Open {
        return Err(Gone::Closed);
    }
    if record.needs_reconfirmation {
        return Err(if notes_revision == 0 {
            Gone::LineChanged
        } else {
            Gone::NotesChanged
        });
    }
    Ok(record)
}

/// The row a stored choice leads to, built from the meeting as it is now.
fn resolve(
    choice: &StoredChoice,
    series: &[StoredSeries],
    meeting: Option<&Meeting>,
) -> Result<NextCallRow, Gone> {
    let meeting = meeting.ok_or(Gone::Unavailable)?;
    let series_name = |id: &str| {
        name_if_linked(series, id, &meeting.id)
            .map(str::to_owned)
            .ok_or(Gone::Unavailable)
    };
    match choice {
        StoredChoice::Question {
            series_id,
            notes_revision,
            line_number,
            ..
        } => {
            let series_name = series_name(series_id)?;
            if meeting.content.effective_notes_revision() != *notes_revision {
                return Err(Gone::NotesChanged);
            }
            let item = open_question(meeting, *line_number).ok_or(Gone::NotesChanged)?;
            Ok(NextCallRow::Question {
                series_id: series_id.clone(),
                series_name,
                meeting_title: meeting.title.clone(),
                meeting_started_at_ms: meeting.content.started_at_ms,
                item,
            })
        }
        StoredChoice::Commitment {
            notes_revision,
            action_id,
            series_id,
            ..
        } => {
            let series_name = series_id.as_deref().map(series_name).transpose()?;
            let record = open_commitment(meeting, *notes_revision, action_id)?;
            Ok(NextCallRow::Commitment {
                record,
                series_id: series_id.clone(),
                series_name,
            })
        }
    }
}

/// Each stored choice with its row or the reason it has none. A meeting is
/// read once however many choices name it.
fn resolve_all(
    root: &Path,
    choices: &[StoredChoice],
    series: &[StoredSeries],
) -> Vec<Result<NextCallRow, Gone>> {
    let mut meetings: HashMap<&str, Option<Meeting>> = HashMap::new();
    choices
        .iter()
        .map(|choice| {
            let id = choice.meeting_id();
            let meeting = meetings.entry(id).or_insert_with(|| {
                match read_meeting(&Store::meeting_path(root, id), id) {
                    Found::Meeting(meeting) => Some(*meeting),
                    Found::Newer | Found::Unreadable => None,
                }
            });
            resolve(choice, series, meeting.as_ref())
        })
        .collect()
}

/// Which rows of a series read are chosen. `meetings` and `commitments` are
/// the rows that read built, and `notes_revisions` the revision of each
/// meeting's kept notes in the same read. A question counts only when it was
/// ticked on this series' page; a commitment whichever page stored it.
pub(super) fn chosen(
    choices: &[StoredChoice],
    series_id: &str,
    meetings: &[SeriesMeetingEntry],
    notes_revisions: &HashMap<String, u64>,
    commitments: &[CommitmentRecord],
) -> SeriesChosen {
    let mut found = SeriesChosen::default();
    for choice in choices {
        match choice {
            StoredChoice::Question {
                series_id: under,
                meeting_id,
                notes_revision,
                line_number,
            } => {
                let is_row = under == series_id
                    && notes_revisions.get(meeting_id) == Some(notes_revision)
                    && meetings
                        .iter()
                        .filter(|meeting| &meeting.meeting_id == meeting_id)
                        .flat_map(|meeting| &meeting.items)
                        .any(|item| {
                            item.section == LooseEndSection::OpenQuestions
                                && item.citation.line_number == *line_number
                        });
                if is_row {
                    found.questions.push(ChosenQuestion {
                        meeting_id: meeting_id.clone(),
                        line_number: *line_number,
                    });
                }
            }
            StoredChoice::Commitment {
                meeting_id,
                notes_revision,
                action_id,
                ..
            } => {
                let row = commitments.iter().find(|record| {
                    &record.id.meeting_id == meeting_id
                        && record.id.notes_revision == *notes_revision
                        && &record.id.action_id == action_id
                });
                if let Some(record) = row {
                    found.commitments.push(record.id.clone());
                }
            }
        }
    }
    found
}

impl Store {
    /// The Keep of a queued recovery copy as its own meeting is finished at
    /// launch only if the index still has the bytes it had when the Keep
    /// began. A write of the list of choices changes those bytes, so what an
    /// interrupted Keep left is finished first, under the same lock, as the
    /// reads that offer recoveries do. One that cannot be finished stays as
    /// it was and does not stop the tick or the clear.
    fn finish_pending_keeps(&self) {
        drop(self.pending_copies());
    }

    /// Ticks or unticks one row for the next call. Returns whether the stored
    /// list changed.
    ///
    /// A tick is checked under the lock against what the meeting holds now. A
    /// question: its meeting is linked in that series, at the revision the
    /// page read, and the line is an open question. A commitment: it is open
    /// and its source still matches, and a named series holds its meeting.
    /// Ticking what is ticked stores nothing more. Unticking is never refused
    /// because something changed, and unticking what is not there is no error.
    pub fn set_next_call_choice(&self, choice: &NextCallChoice, on: bool) -> Result<bool, Error> {
        let ids_ok = match choice {
            NextCallChoice::Question {
                series_id,
                meeting_id,
                line_number,
                ..
            } => valid_id(series_id) && valid_id(meeting_id) && *line_number >= 1,
            NextCallChoice::Commitment { id, series_id } => {
                valid_id(&id.meeting_id)
                    && valid_id(&id.action_id)
                    && series_id.as_deref().is_none_or(valid_id)
            }
        };
        if !ids_ok {
            return Err(Error::NextCallStale);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        self.finish_pending_keeps();
        let (root, mut index) = self.writable().map_err(copy_stale)?;
        let before = index.next_call.clone();

        if !on {
            index.next_call.retain(|stored| match (stored, choice) {
                (
                    StoredChoice::Question {
                        series_id,
                        meeting_id,
                        line_number,
                        ..
                    },
                    NextCallChoice::Question {
                        series_id: wanted_series,
                        meeting_id: wanted_meeting,
                        line_number: wanted_line,
                        ..
                    },
                ) => {
                    (series_id, meeting_id, line_number)
                        != (wanted_series, wanted_meeting, wanted_line)
                }
                (
                    StoredChoice::Commitment {
                        meeting_id,
                        notes_revision,
                        action_id,
                        ..
                    },
                    NextCallChoice::Commitment { id, .. },
                ) => {
                    (meeting_id, notes_revision, action_id)
                        != (&id.meeting_id, &id.notes_revision, &id.action_id)
                }
                _ => true,
            });
        } else {
            let meeting_id = match choice {
                NextCallChoice::Question { meeting_id, .. } => meeting_id,
                NextCallChoice::Commitment { id, .. } => &id.meeting_id,
            };
            let series_id = match choice {
                NextCallChoice::Question { series_id, .. } => Some(series_id.as_str()),
                NextCallChoice::Commitment { series_id, .. } => series_id.as_deref(),
            };
            let listed = index.meetings.iter().any(|entry| &entry.id == meeting_id);
            let linked =
                series_id.is_none_or(|id| name_if_linked(&index.series, id, meeting_id).is_some());
            if !listed || !linked {
                return Err(Error::NextCallStale);
            }
            let meeting = match read_meeting(&Self::meeting_path(&root, meeting_id), meeting_id) {
                Found::Meeting(meeting) => *meeting,
                Found::Newer => return Err(Error::Newer),
                Found::Unreadable => return Err(Error::Unreadable),
            };
            let stored = match choice {
                NextCallChoice::Question {
                    series_id,
                    meeting_revision,
                    line_number,
                    ..
                } => {
                    if meeting.revision != *meeting_revision
                        || open_question(&meeting, *line_number).is_none()
                    {
                        return Err(Error::NextCallStale);
                    }
                    // The same line ticked under earlier notes leads nowhere
                    // now, and this tick takes its place.
                    let current = meeting.content.effective_notes_revision();
                    index.next_call.retain(|stored| match stored {
                        StoredChoice::Question {
                            series_id: under,
                            meeting_id: of,
                            notes_revision,
                            line_number: line,
                        } => {
                            (under, of, line) != (series_id, meeting_id, line_number)
                                || *notes_revision == current
                        }
                        StoredChoice::Commitment { .. } => true,
                    });
                    StoredChoice::Question {
                        series_id: series_id.clone(),
                        meeting_id: meeting_id.clone(),
                        notes_revision: current,
                        line_number: *line_number,
                    }
                }
                NextCallChoice::Commitment { id, series_id } => {
                    open_commitment(&meeting, id.notes_revision, &id.action_id)
                        .map_err(|_| Error::NextCallStale)?;
                    StoredChoice::Commitment {
                        meeting_id: meeting_id.clone(),
                        notes_revision: id.notes_revision,
                        action_id: id.action_id.clone(),
                        series_id: series_id.clone(),
                    }
                }
            };
            if !index.next_call.iter().any(|other| other.same(&stored)) {
                if index.next_call.len() >= MAX_NEXT_CALL {
                    return Err(Error::NextCallFull);
                }
                index.next_call.push(stored);
            }
        }

        if index.next_call == before {
            return Ok(false);
        }
        Self::write_index_data(&root, &index).map_err(|_| Error::NextCallWrite)?;
        Ok(true)
    }

    /// Empties the stored list, or with `gone_only` removes only the choices
    /// that lead to no row and says how many went for each reason. With
    /// `gone_only` a choice whose meeting file is there but cannot be read
    /// stays. A launch without a history has nothing to clear.
    pub fn clear_next_call(&self, gone_only: bool) -> Result<NextCallCleared, Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        if self.root.is_none() {
            return Ok(NextCallCleared::default());
        }
        self.finish_pending_keeps();
        let (root, mut index) = self.writable().map_err(copy_stale)?;
        let before = index.next_call.len();
        let mut gone = NextCallGone::default();
        if gone_only {
            let mut resolved = resolve_all(&root, &index.next_call, &index.series).into_iter();
            index.next_call.retain(|choice| match resolved.next() {
                // A meeting that cannot be read now may read again, after
                // an update of TalkQTE or a passing error: while its file is
                // there the tick stays, and only the full clear ends it.
                Some(Err(Gone::Unavailable))
                    if Self::meeting_path(&root, choice.meeting_id()).exists() =>
                {
                    true
                }
                Some(Err(reason)) => {
                    gone.count(reason);
                    false
                }
                _ => true,
            });
        } else {
            index.next_call.clear();
        }
        let removed = before - index.next_call.len();
        if removed > 0 {
            Self::write_index_data(&root, &index).map_err(|_| Error::NextCallWrite)?;
        }
        Ok(NextCallCleared { removed, gone })
    }

    /// Every stored choice as its source reads now: its row, or a count under
    /// the reason it has none. Read in one hold of the lock; writes nothing.
    pub fn list_next_call(&self) -> Result<NextCallListing, Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let Some(root) = self.root.clone() else {
            return Ok(NextCallListing {
                availability: self.availability(),
                rows: Vec::new(),
                gone: NextCallGone::default(),
            });
        };
        let index = match self.read_index_data(&root) {
            Ok(data) => {
                self.set_availability(Availability::On);
                data
            }
            Err(Availability::Newer) => {
                self.set_availability(Availability::Newer);
                return Err(Error::Newer);
            }
            Err(_) => return Err(Error::Unreadable),
        };
        let mut rows = Vec::new();
        let mut gone = NextCallGone::default();
        for resolved in resolve_all(&root, &index.next_call, &index.series) {
            match resolved {
                Ok(row) => rows.push(row),
                Err(reason) => gone.count(reason),
            }
        }
        Ok(NextCallListing {
            availability: Availability::On,
            rows,
            gone,
        })
    }
}

#[cfg(test)]
#[path = "next_call_tests.rs"]
mod tests;
