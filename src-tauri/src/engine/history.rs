//! What an ended session offers to keep in the meeting history: the same
//! content as an export that keeps the meeting, as data. Never the name
//! setting, focus lines, imported notes, note reminders, the Still open list,
//! a speaker label from the transcription provider, or audio.

use super::{Engine, Segment, Status, StoredText, THEM, YOU};
use crate::meeting_history::{Content, Cue, Label, Line, Sources};
use serde::{Deserialize, Serialize};

/// What the floating companion's end-of-call card is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndPromptState {
    /// "ask" mode: waiting for Keep meeting, Write notes, or Dismiss.
    Ask,
    /// "auto" mode: already saved automatically on session end.
    Saved,
    /// "ask" mode after Keep meeting. Stays open if audio failed to attach.
    Kept,
}

/// Metadata shown in the floating companion when a non-empty live session
/// ends. Contains counts and state only; never transcript text, notes,
/// meeting titles, IDs, or application names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndPrompt {
    pub session: u64,
    pub state: EndPromptState,
    pub transcript_lines: usize,
    pub has_notes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// An action from the floating companion's end-of-call card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndPromptAction {
    Keep,
    WriteNotes,
    Open,
    Delete,
    Dismiss,
}

/// Milliseconds since 1970 (UTC), by this Mac's clock.
pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The earlier part of a meeting that a new session continues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resumed {
    /// The meeting so far, as kept or as it would be kept.
    pub earlier: Content,
    /// The kept meeting the continuation updates, if the earlier part was kept.
    pub kept_id: Option<String>,
    /// Whether `earlier` holds anything the kept meeting does not: it was
    /// never kept, or its update failed.
    pub unsaved: bool,
    pub include_application: bool,
    /// Why the earlier session ended, as a fixed sentence.
    pub reason: Option<String>,
    pub title: Option<String>,
    /// What is stored of the ended session's notes and focus, and where.
    pub(crate) stored: Option<StoredText>,
    /// Which of the two the person had emptied by then.
    notes_emptied: bool,
    focus_emptied: bool,
    samples: super::screens::Samples,
}

/// Where a part started at `later_started_at_ms` sits in `earlier`'s
/// meeting: the time since it started, never before the earlier part ends.
fn part_offset(earlier: &Content, later_started_at_ms: u64) -> u64 {
    later_started_at_ms
        .saturating_sub(earlier.started_at_ms)
        .max(earlier.duration_ms)
}

/// One meeting from an earlier part and the session that continued it. The
/// later part's times move by the time since the meeting started, and a gap
/// marker covers the stretch that was not transcribed. Remote speaker IDs of
/// the later part are numbered after the earlier part's, because a new
/// transcription stream numbers its speakers afresh.
pub(crate) fn merge(
    earlier: &Content,
    later: Content,
    later_started_at_ms: u64,
    reason: Option<String>,
) -> Content {
    let offset = part_offset(earlier, later_started_at_ms);
    let duration = offset.saturating_add(later.duration_ms);
    let mut previous = earlier.cue_outcome_history.clone().unwrap_or_else(|| {
        crate::cue_outcome_history::History::legacy(
            earlier.duration_ms,
            earlier.cue_outcomes.as_ref(),
        )
    });
    previous.normalize(earlier.duration_ms);
    // A later session cannot repair an unavailable earlier span. Retain its
    // boundary and fixed reason without inventing an identity or counters.
    if previous.parts.is_empty()
        && previous.legacy_prefix.is_none()
        && previous.unavailable.is_some()
    {
        previous.legacy_prefix = Some(crate::cue_outcome_history::Legacy {
            through_offset_ms: earlier.duration_ms,
            snapshot: None,
        });
    }
    let current = later.cue_outcome_history.clone().unwrap_or_else(|| {
        crate::cue_outcome_history::History::unavailable(
            crate::cue_outcome_history::Issue::IdentityUnavailable,
        )
    });
    let evidence = previous.overlay(&current.shifted(offset), duration);

    let sources = if earlier.sources == later.sources {
        earlier.sources
    } else {
        Sources::Both
    };
    let relabel = |part: Sources, mut line: Line| {
        if sources == Sources::Both && part != Sources::Both {
            if part == Sources::Application {
                line.label = Some(Label::Them);
            } else {
                line.label = Some(Label::You);
                line.speaker_id = None;
            }
            line.echo = false;
        }
        line
    };
    let base = earlier
        .transcript
        .iter()
        .filter_map(|line| line.speaker_id)
        .chain(earlier.speaker_names.keys().copied())
        .chain(earlier.speaker_merges.keys().copied())
        .max()
        .map_or(0, |id| id.saturating_add(1));
    let mut transcript: Vec<Line> = earlier
        .transcript
        .iter()
        .cloned()
        .map(|line| relabel(earlier.sources, line))
        .collect();
    transcript.extend(later.transcript.into_iter().map(|mut line| {
        line.end_ms =
            crate::meeting_history::local_line_end(line.at_ms, line.end_ms, later.duration_ms)
                .and_then(|end| end.checked_add(offset));
        line.at_ms = line.at_ms.saturating_add(offset);
        line.end_ms = crate::meeting_history::local_line_end(
            line.at_ms,
            line.end_ms,
            offset.saturating_add(later.duration_ms),
        );
        line.speaker_id = line.speaker_id.map(|id| id.saturating_add(base));
        relabel(later.sources, line)
    }));
    let mut speaker_names = earlier.speaker_names.clone();
    speaker_names.extend(
        later
            .speaker_names
            .into_iter()
            .map(|(id, name)| (id.saturating_add(base), name)),
    );
    let mut speaker_merges = earlier.speaker_merges.clone();
    speaker_merges.extend(
        later
            .speaker_merges
            .into_iter()
            .map(|(from, into)| (from.saturating_add(base), into.saturating_add(base))),
    );
    let mut cues = earlier.cues.clone();
    cues.extend(later.cues.into_iter().map(|mut cue| {
        cue.at_ms = cue.at_ms.saturating_add(offset);
        cue
    }));
    let mut gaps = earlier.gaps.clone();
    gaps.push(crate::meeting_history::Gap {
        at_ms: earlier.duration_ms,
        until_ms: offset,
        reason,
    });
    gaps.extend(later.gaps.into_iter().map(|mut gap| {
        gap.at_ms = gap.at_ms.saturating_add(offset);
        gap.until_ms = gap.until_ms.saturating_add(offset);
        gap
    }));
    Content {
        recording_ids: earlier
            .recording_ids
            .iter()
            .cloned()
            .chain(later.recording_ids)
            .collect(),
        transcript_cut: Some(
            earlier.transcript_cut.unwrap_or(false) || later.transcript_cut.unwrap_or(false),
        ),
        // Counts belong to one session; a meeting made of two has none.
        cue_outcomes: None,
        cue_outcome_history: Some(evidence),
        started_at_ms: earlier.started_at_ms,
        duration_ms: offset.saturating_add(later.duration_ms),
        sources,
        application: later
            .application
            .or_else(|| earlier.application.clone())
            .filter(|_| sources != Sources::Microphone),
        transcribed_by: later
            .transcribed_by
            .or_else(|| earlier.transcribed_by.clone()),
        transcript,
        speaker_names,
        speaker_merges,
        notes: later.notes,
        // A resumed meeting keeps the focus it was resumed with, or else
        // the earlier part's.
        focus: if later.focus.is_empty() {
            earlier.focus.clone()
        } else {
            later.focus
        },
        cues,
        meeting_notes: later
            .meeting_notes
            .or_else(|| earlier.meeting_notes.clone()),
        meeting_notes_edit: None,
        meeting_notes_original_retained: false,
        meeting_notes_generation: None,
        ended_automatically: later.ended_automatically,
        microphone: later.microphone.or(earlier.microphone),
        gaps,
        // Both parts' lists, the later one's times moved after the earlier.
        live_list: {
            let items: Vec<crate::meeting_history::ListItem> = earlier
                .live_list
                .iter()
                .flatten()
                .cloned()
                .chain(later.live_list.into_iter().flatten().map(|mut item| {
                    item.at_ms = item.at_ms.saturating_add(offset);
                    for at in &mut item.sources_at_ms {
                        *at = at.saturating_add(offset);
                    }
                    item
                }))
                .take(crate::live_list::MAX_ITEMS)
                .collect();
            (!items.is_empty()).then_some(items)
        },
        // Both parts' questions; unknown if either part predates the count.
        questions_asked: earlier
            .questions_asked
            .zip(later.questions_asked)
            .map(|(a, b)| a.saturating_add(b)),
        notes_revision: earlier.notes_revision,
        screens: {
            let mut screens = earlier.screens.clone();
            screens.extend(later.screens.into_iter().map(|mut screen| {
                screen.at_ms = screen.at_ms.saturating_add(offset);
                screen
            }));
            crate::screen_text::fit(&mut screens);
            screens
        },
        // The saved meeting is the only holder of its confirmed commitments.
        // Nothing reads them from a session, an update keeps the saved list
        // whatever arrives, and a copy of them here would reach the recovery
        // file and any separate meeting kept from it.
        commitments: Vec::new(),
    }
}

impl Engine {
    /// The live session that just ended, ready to keep; `None` while it
    /// runs, outside live sessions and when nothing was transcribed and no
    /// manual notes were written. The application's name only with
    /// `include_application`.
    pub fn keepable_meeting(&self, include_application: bool) -> Option<Content> {
        if self.state.status != Status::Ended {
            return None;
        }
        self.meeting_so_far(include_application)
    }

    /// The meeting so far, running or ended: what the recovery file holds
    /// while the session runs. A resumed session includes the earlier part
    /// and the gap between them. `None` outside live sessions and while
    /// nothing was transcribed and no manual notes were written.
    pub fn meeting_so_far(&self, include_application: bool) -> Option<Content> {
        if !self.state.live || matches!(self.state.status, Status::Ready) {
            return None;
        }
        if self.deleted_continuation {
            return None;
        }
        let part = self.own_part(include_application);
        match &self.resumed {
            Some(resumed) => {
                let mut content = merge(
                    &resumed.earlier,
                    part,
                    self.started_at_ms,
                    resumed.reason.clone(),
                );
                // An untouched empty part inherits Focus. A listener who
                // cleared those topics, before or during the continuation,
                // chose none.
                let chose = self.focus_edits > 0 || self.focus_emptied;
                if chose && self.state.focus.is_empty() {
                    content.focus.clear();
                }
                Some(content)
            }
            None => (!part.transcript.is_empty() || !part.notes.trim().is_empty()).then_some(part),
        }
    }

    /// Where this ended session stands, to continue it in a new session:
    /// the meeting so far (or `kept`, the kept meeting as saved, which holds
    /// any renames and edits made since; if the update of it failed, the
    /// meeting so far with the saved speaker labels and marks), the kept meeting it
    /// updates, and a fixed sentence saying why it ended. `None` unless an ended live
    /// session has something to continue.
    pub fn resume_point(
        &self,
        mut kept: Option<(String, Content)>,
        include_application: bool,
    ) -> Option<Resumed> {
        // It was read before the start took the session lock.
        if let Some((_, saved)) = &mut kept {
            self.drop_removed_screens(saved);
        }
        // The saved copy says so itself, unless this session never reached it:
        // then its last update failed and the recovery copy may hold more.
        let stored = match &kept {
            Some((id, saved)) if saved.recording_ids.contains(&self.recording_id) => {
                Some(StoredText {
                    meeting: Some(id.clone()),
                    notes: saved.notes.clone(),
                    focus: saved.focus.clone(),
                })
            }
            _ => self.stored_text.clone(),
        };
        // Without a saved copy to read, an update that failed still belongs to
        // its kept meeting.
        let updates = self.resumed_kept();
        let include_application = updates
            .filter(|_| kept.is_none())
            .map_or(include_application, |(_, include)| include);
        let mut so_far = self.keepable_meeting(include_application)?;
        let failed_update = updates.map(|(id, _)| id.to_owned()).filter(|id| {
            kept.as_ref().is_none_or(|(saved_id, saved)| {
                saved_id == id && saved.recording_ids != so_far.recording_ids
            })
        });
        let kept = match (&failed_update, kept) {
            (Some(_), Some((_, saved))) => {
                so_far.take_saved_speakers(&saved);
                so_far.take_saved_marks(&saved);
                so_far.take_saved_screens(&saved);
                None
            }
            (_, kept) => kept,
        };
        let unsaved = kept.is_none();
        let (kept_id, earlier) = match kept {
            Some((id, mut content)) => {
                // User edits remain authoritative; overlay only newer diagnostic
                // snapshots from the current engine, never its notes/transcript.
                if content.started_at_ms == so_far.started_at_ms {
                    content.duration_ms = content.duration_ms.max(so_far.duration_ms);
                    content.reconcile_cue_history(&so_far);
                }
                (Some(id), content)
            }
            None => (failed_update, so_far),
        };
        Some(Resumed {
            earlier,
            kept_id,
            unsaved,
            include_application,
            reason: self.end_reason(),
            title: self.meeting_title().map(str::to_string),
            stored,
            notes_emptied: self.notes_emptied,
            focus_emptied: self.focus_emptied,
            samples: self.screen_samples.clone(),
        })
    }

    /// Continues `resumed` in this session, which has just started.
    pub fn continue_meeting(&mut self, resumed: Resumed) {
        if let Some(title) = &resumed.title {
            self.set_meeting_title(Some(title.clone()));
        }
        self.stored_text = resumed.stored.clone();
        self.notes_emptied = resumed.notes_emptied;
        self.focus_emptied = resumed.focus_emptied;
        self.screen_samples = resumed.samples.clone();
        self.resumed = Some(resumed);
        self.count_screens();
        self.changed();
    }

    /// Whether this session continues an earlier part, kept or not.
    pub(crate) fn continues_meeting(&self) -> bool {
        self.resumed.is_some()
    }

    /// Where this session starts in its meeting, in milliseconds: zero, or
    /// for a resumed session the same offset its lines are moved by.
    pub fn meeting_offset_ms(&self) -> u64 {
        self.resumed.as_ref().map_or(0, |resumed| {
            part_offset(&resumed.earlier, self.started_at_ms)
        })
    }

    pub(crate) fn capture_ids(&self) -> Option<Vec<String>> {
        if self.deleted_continuation || self.recording_id.is_empty() {
            return None;
        }
        let mut ids = self
            .resumed
            .as_ref()
            .map(|r| r.earlier.recording_ids.clone())
            .unwrap_or_default();
        ids.push(self.recording_id.clone());
        Some(ids)
    }

    pub(crate) fn recording_id(&self) -> &str {
        &self.recording_id
    }

    pub(crate) fn unsaved_continuation(&self) -> bool {
        self.deleted_continuation && !self.detached_saved && !self.state.transcript.is_empty()
    }

    pub(crate) fn mark_detached_saved(&mut self) {
        self.detached_saved = true;
    }

    pub(crate) fn deleted_continuation(&self) -> bool {
        self.deleted_continuation
    }

    pub(crate) fn retire_continuation(&mut self, id: Option<&str>) {
        if self
            .resumed_kept()
            .is_some_and(|(source, _)| id.is_none_or(|id| id == source))
        {
            self.resumed = None;
            self.state.notes.clear();
            let _ = self.set_focus(Vec::new());
            self.set_meeting_title(None);
            self.meeting_notes.cancel();
            self.meeting_notes = Default::default();
            self.state.meeting_notes = crate::meeting_notes::Phase::None;
            self.meeting_qa = Default::default();
            self.deleted_continuation = true;
            self.count_screens();
            self.changed();
        }
    }

    /// Available only by explicit choice. own_part uses the new capture's
    /// local clock and lines. Notes, title and Focus can span both parts.
    pub(crate) fn new_transcript_only(&self) -> Option<Content> {
        if !self.deleted_continuation || self.state.status != Status::Ended {
            return None;
        }
        let mut part = self.own_part(false);
        part.notes.clear();
        part.focus.clear();
        part.cues.clear();
        part.speaker_names.clear();
        part.speaker_merges.clear();
        part.meeting_notes = None;
        part.live_list = None;
        part.questions_asked = None;
        part.screens.clear();
        part.cue_outcomes = None;
        part.cue_outcome_history = None;
        (!part.transcript.is_empty()).then_some(part)
    }

    /// The kept meeting this resumed session updates, and whether it keeps
    /// the application's name.
    pub fn resumed_kept(&self) -> Option<(&str, bool)> {
        self.resumed.as_ref().and_then(|resumed| {
            resumed
                .kept_id
                .as_deref()
                .map(|id| (id, resumed.include_application))
        })
    }

    /// Why this session ended, as a fixed sentence for a gap marker.
    fn end_reason(&self) -> Option<String> {
        if let Some(why) = &self.ended_automatically {
            return Some(why.clone());
        }
        let code = self.state.transcription.as_ref()?.stopped.as_deref()?;
        let reason = match code {
            "auth" => "the transcription service refused the key.",
            "key_unavailable" => concat!(
                "the transcription key could not be read from ",
                crate::platform::key_store!(),
                "."
            ),
            "quota" => "the transcription account could not pay for more audio.",
            "rate_limited" => "the transcription service was limiting requests.",
            "cap_reached" => "the session reached its transcription minute limit.",
            "network" | "unavailable" | "closed" | "stalled" | "protocol" => {
                "the connection to the transcription service failed."
            }
            _ => return None,
        };
        Some(reason.into())
    }

    fn own_part(&self, include_application: bool) -> Content {
        let declared = self.sources();
        let application = declared
            .and_then(|sources| sources.application.clone())
            .filter(|name| name != super::sources::SYSTEM_AUDIO);
        let both = declared.is_some_and(|sources| sources.both_sources());
        // System audio heard without the microphone is the application's
        // part alone, even though the saved meeting names no application.
        let heard_application = declared.is_some_and(|sources| sources.application.is_some());
        let sources = match (both, heard_application) {
            (true, _) => Sources::Both,
            (false, true) => Sources::Application,
            (false, false) => Sources::Microphone,
        };
        let echoes = self
            .state
            .sources
            .as_ref()
            .map_or(&[][..], |status| status.echoes.as_slice());
        let mut lines: Vec<(&Segment, Option<bool>)> = self
            .state
            .transcript
            .iter()
            .map(|line| (line, None))
            .chain(echoes.iter().map(|echo| (&echo.line, Some(echo.kept))))
            .collect();
        lines.sort_by_key(|(line, _)| line.at_ms);
        let transcript = lines
            .into_iter()
            .map(|(line, echo)| {
                let (label, echo, speaker_id) = match (both, echo) {
                    (true, Some(false)) => (Some(Label::You), true, None),
                    (true, _) if line.speaker_id.is_some() => {
                        (Some(Label::Them), false, line.speaker_id)
                    }
                    (true, _) if line.speaker == YOU => (Some(Label::You), false, None),
                    (true, _) if line.speaker == THEM => (Some(Label::Them), false, None),
                    (false, _) if line.speaker_id.is_some() => (None, false, line.speaker_id),
                    _ => (None, false, None),
                };
                Line {
                    at_ms: line.at_ms,
                    end_ms: crate::meeting_history::local_line_end(
                        line.at_ms,
                        line.end_ms,
                        self.state.elapsed_ms,
                    ),
                    label,
                    echo,
                    marked: !echo && self.is_marked(&line.id),
                    speaker_id,
                    text: line.text.clone(),
                }
            })
            .collect();
        Content {
            recording_ids: vec![self.recording_id.clone()],
            transcript_cut: Some(self.meeting_cut),
            cue_outcomes: Some(self.cue_outcomes().for_saving()),
            cue_outcome_history: Some(self.cue_evidence_snapshot()),
            started_at_ms: self.started_at_ms,
            duration_ms: self.state.elapsed_ms,
            sources,
            application: application.filter(|_| include_application),
            transcribed_by: self
                .state
                .transcription
                .as_ref()
                .map(|transcription| transcription.provider.clone()),
            transcript,
            speaker_names: self.state.speaker_names.clone(),
            speaker_merges: self.state.speaker_merges.clone(),
            notes: self.state.notes.clone(),
            focus: self.state.focus.clone(),
            cues: self
                .shown_cues
                .iter()
                .map(|cue| Cue {
                    at_ms: cue.at_ms,
                    kind: cue.kind.clone(),
                    question: cue.question.clone(),
                    evidence: cue.evidence.clone(),
                })
                .collect(),
            meeting_notes: self.meeting_notes.kept().map(str::to_string),
            meeting_notes_edit: None,
            meeting_notes_original_retained: false,
            meeting_notes_generation: None,
            ended_automatically: self.ended_automatically.clone(),
            microphone: self.microphone_backend,
            gaps: Vec::new(),
            live_list: self.kept_live_list(),
            questions_asked: Some(self.questions_asked()),
            notes_revision: None,
            screens: self.own_screens(),
            commitments: Vec::new(),
        }
    }

    /// Capture source and its shared account from the same immutable runtime
    /// snapshot. Every Keep host carries this pair through its disk worker.
    pub(crate) fn keepable_with_allowance(
        &self,
        include_application: bool,
    ) -> Option<(Content, crate::notes_allowance::Allowance)> {
        self.keepable_meeting(include_application)
            .map(|content| (content, self.meeting_notes.allowance()))
    }

    /// Identifies this session for the history, so a kept meeting is only
    /// ever updated from the session it was kept from.
    pub fn history_session(&self) -> u64 {
        self.generation
    }

    /// The transcript line count and whether manual notes exist for an ended
    /// live session with content to keep; `None` when empty or not ended.
    pub fn end_prompt_counts(&self) -> Option<(usize, bool)> {
        if !self.state.live || self.state.status != Status::Ended {
            return None;
        }
        let earlier = self
            .resumed
            .as_ref()
            .map_or(0, |resumed| resumed.earlier.transcript.len());
        let transcript_lines = self.state.transcript.len() + earlier;
        let has_notes = !self.state.notes.trim().is_empty();
        (transcript_lines > 0 || has_notes).then_some((transcript_lines, has_notes))
    }
}

#[cfg(test)]
mod tests {
    use super::super::sources::{Declared, EchoLine};
    use super::super::*;
    use super::merge;
    use crate::meeting_history::{Label, Sources};

    fn ended(sources: Option<SessionSources>, lines: &[(&str, &str)]) -> Engine {
        let mut e = Engine::live();
        e.start().unwrap();
        if let Some(sources) = sources {
            e.state.sources = Some(SourcesStatus::new(sources));
        }
        for (index, (speaker, text)) in lines.iter().enumerate() {
            e.state.transcript.push(Segment {
                end_ms: None,
                id: format!("t-{index}"),
                at_ms: 1_000 * (index as u64 + 1),
                speaker: (*speaker).into(),
                speaker_id: None,
                text: (*text).into(),
            });
        }
        e.state.elapsed_ms = 90_000;
        e.state.notes = "Ask about the fictional greenhouse rota.".into();
        e.end();
        e
    }

    #[test]
    fn nothing_is_offered_before_the_session_ends_or_when_completely_empty() {
        let mut e = Engine::live();
        e.start().unwrap();
        e.state.transcript.push(Segment {
            end_ms: None,
            id: "t".into(),
            at_ms: 1,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: "The blue tin.".into(),
        });
        assert!(e.keepable_meeting(false).is_none(), "still running");
        assert!(e.end_prompt_counts().is_none(), "still running");
        let mut empty = ended(None, &[]);
        // Manual notes alone can still be kept.
        assert!(empty.keepable_meeting(false).is_some());
        assert_eq!(empty.end_prompt_counts(), Some((0, true)));
        empty.state.notes = "   ".into();
        assert!(empty.keepable_meeting(false).is_none());
        assert_eq!(empty.end_prompt_counts(), None);
    }

    #[test]
    fn a_microphone_meeting_keeps_text_notes_and_no_provider_speaker_labels() {
        let e = ended(None, &[("Speaker 2", "The keys are in the blue tin.")]);
        let kept = e.keepable_meeting(true).unwrap();
        assert_eq!(kept.sources, Sources::Microphone);
        assert_eq!(kept.application, None);
        assert_eq!(kept.duration_ms, 90_000);
        assert!(kept.started_at_ms > 0);
        assert_eq!(kept.transcript.len(), 1);
        assert_eq!(
            kept.transcript[0].label, None,
            "provider labels are dropped"
        );
        assert_eq!(kept.transcript[0].text, "The keys are in the blue tin.");
        assert_eq!(kept.notes, "Ask about the fictional greenhouse rota.");
        assert!(kept.cues.is_empty());
        assert_eq!(kept.meeting_notes, None);
    }

    #[test]
    fn the_microphone_backend_the_session_opened_with_is_kept_and_survives_a_resume() {
        use crate::microphone::{FallbackStage, MicrophoneBackend};
        let mut e = ended(None, &[(YOU, "I can bring the ladder.")]);
        assert_eq!(e.keepable_meeting(false).unwrap().microphone, None);
        let session = e.session();
        let fell_back = MicrophoneBackend::Cpal {
            fallback_stage: Some(FallbackStage::VoiceProcessingProperty),
            fallback_os_status: Some(-10879),
        };
        // An earlier session's capture is not this one's.
        e.microphone_opened(
            session.wrapping_sub(1),
            Some(MicrophoneBackend::VoiceProcessingIo),
        );
        e.microphone_opened(session, None);
        assert_eq!(e.keepable_meeting(false).unwrap().microphone, None);
        e.microphone_opened(session, Some(fell_back));
        let kept = e.keepable_meeting(false).unwrap();
        assert_eq!(kept.microphone, Some(fell_back));
        let saved = serde_json::to_value(&kept).unwrap();
        assert_eq!(
            saved["microphone"],
            serde_json::json!({
                "backend": "cpal",
                "fallbackStage": "voiceProcessingProperty",
                "fallbackOsStatus": -10879
            })
        );
        // A resumed part without a capture keeps the earlier part's.
        let mut later = kept.clone();
        later.microphone = None;
        let at = kept.started_at_ms + kept.duration_ms;
        assert_eq!(
            merge(&kept, later.clone(), at, None).microphone,
            Some(fell_back)
        );
        later.microphone = Some(MicrophoneBackend::VoiceProcessingIo);
        assert_eq!(
            merge(&kept, later, at, None).microphone,
            Some(MicrophoneBackend::VoiceProcessingIo)
        );
    }

    #[test]
    fn both_sources_keep_you_and_them_and_echo_marks_and_the_name_only_when_chosen() {
        let declared = Declared {
            name: "Fictional Call",
            selection: "selection-1",
            bundle_id: None,
        };
        let mut e = ended(
            Some(SessionSources::both(declared)),
            &[
                (YOU, "I can bring the ladder."),
                (THEM, "Thanks, Friday works."),
            ],
        );
        e.state.sources.as_mut().unwrap().echoes.push(EchoLine {
            line: Segment {
                end_ms: None,
                id: "echo".into(),
                at_ms: 1_500,
                speaker: YOU.into(),
                speaker_id: None,
                text: "Thanks, Friday works.".into(),
            },
            kept: false,
        });
        let kept = e.keepable_meeting(false).unwrap();
        assert_eq!(kept.sources, Sources::Both);
        assert_eq!(kept.application, None, "the name is left out by default");
        let labels: Vec<_> = kept
            .transcript
            .iter()
            .map(|line| (line.label, line.echo))
            .collect();
        assert_eq!(
            labels,
            vec![
                (Some(Label::You), false),
                (Some(Label::You), true),
                (Some(Label::Them), false)
            ]
        );
        assert_eq!(
            e.keepable_meeting(true).unwrap().application.as_deref(),
            Some("Fictional Call")
        );
    }

    #[test]
    fn a_new_session_resets_what_can_be_kept() {
        let mut e = ended(None, &[("Speaker", "Keys in the tin.")]);
        let before = e.history_session();
        e.start().unwrap();
        assert!(e.keepable_meeting(false).is_none());
        assert_ne!(e.history_session(), before);
    }

    #[test]
    fn reported_ends_are_local_only_and_shift_once_across_resume() {
        let mut first = ended(None, &[("Speaker", "The fictional garden rota.")]);
        first.state.transcript[0].end_ms = Some(18_000);
        let earlier = first.keepable_meeting(false).unwrap();
        assert_eq!(earlier.transcript[0].end_ms, Some(18_000));
        let live_json = serde_json::to_value(&first.state).unwrap();
        assert!(live_json["transcript"][0].get("endMs").is_none());
        let mut second = ended(None, &[("Speaker", "The fictional gate latch.")]);
        second.state.transcript[0].end_ms = Some(28_000);
        let merged = merge(
            &earlier,
            second.own_part(false),
            earlier.started_at_ms + 120_000,
            None,
        );
        assert_eq!(merged.transcript[0].end_ms, Some(18_000));
        assert_eq!(merged.transcript[1].at_ms, 121_000);
        assert_eq!(merged.transcript[1].end_ms, Some(148_000));
        let again = merge(
            &merged,
            second.own_part(false),
            earlier.started_at_ms + 300_000,
            None,
        );
        assert_eq!(again.transcript[1].end_ms, Some(148_000));
        assert_eq!(again.transcript[2].end_ms, Some(328_000));
        let mut zero_origin = earlier;
        zero_origin.started_at_ms = 0;
        let overflow = merge(&zero_origin, second.own_part(false), u64::MAX, None);
        assert_eq!(overflow.transcript[1].end_ms, None);
        assert_eq!(overflow.transcript[1].text, "The fictional gate latch.");
    }

    // ---- Resume this meeting: one meeting from two sessions ----

    fn both() -> SessionSources {
        SessionSources::both(Declared {
            name: "Fictional Call",
            selection: "selection-1",
            bundle_id: None,
        })
    }

    #[test]
    fn a_resumed_part_moves_by_the_time_since_the_start_behind_a_gap_marker() {
        let earlier = ended(None, &[("Speaker", "The fictional gate needs a latch.")])
            .keepable_meeting(false)
            .unwrap();
        let mut later = ended(Some(both()), &[(YOU, "I can order it.")]);
        later.state.transcript.push(Segment {
            end_ms: None,
            id: "t-them".into(),
            at_ms: 2_000,
            speaker: "Speaker 1".into(),
            speaker_id: Some(0),
            text: "Friday works for me.".into(),
        });
        later.shown_cues.push(super::super::ShownCue {
            at_ms: 3_000,
            kind: "Timing".into(),
            question: "Which Friday?".into(),
            evidence: "Friday works for me.".into(),
        });
        let later = later.own_part(false);
        let merged = merge(
            &earlier,
            later,
            earlier.started_at_ms + 120_000,
            Some("the connection to the transcription service failed.".into()),
        );
        assert_eq!(merged.started_at_ms, earlier.started_at_ms);
        assert_eq!(merged.duration_ms, 120_000 + 90_000);
        assert_eq!(
            merged.gaps,
            vec![crate::meeting_history::Gap {
                at_ms: 90_000,
                until_ms: 120_000,
                reason: Some("the connection to the transcription service failed.".into()),
            }]
        );
        let lines: Vec<_> = merged
            .transcript
            .iter()
            .map(|line| (line.at_ms, line.label, line.speaker_id))
            .collect();
        // Microphone then both sources: the meeting has both, and the earlier
        // lines say they were heard by the microphone.
        assert_eq!(merged.sources, Sources::Both);
        assert_eq!(
            lines,
            vec![
                (1_000, Some(Label::You), None),
                (121_000, Some(Label::You), None),
                (122_000, Some(Label::Them), Some(0)),
            ]
        );
        assert_eq!(merged.cues[0].at_ms, 123_000);
        assert_eq!(merged.cue_outcomes, None, "counts belong to one session");
        assert_eq!(merged.notes, "Ask about the fictional greenhouse rota.");
    }

    #[test]
    fn a_later_part_numbers_its_speakers_after_the_earlier_ones() {
        let mut first = ended(Some(both()), &[]);
        first.state.transcript.push(Segment {
            end_ms: None,
            id: "a".into(),
            at_ms: 1_000,
            speaker: "Speaker 2".into(),
            speaker_id: Some(1),
            text: "The fictional rota is full.".into(),
        });
        first.state.speaker_names.insert(1, "Priya".into());
        let earlier = first.keepable_meeting(false).unwrap();
        let mut second = ended(Some(both()), &[]);
        second.state.transcript.push(Segment {
            end_ms: None,
            id: "b".into(),
            at_ms: 1_000,
            speaker: "Speaker 1".into(),
            speaker_id: Some(0),
            text: "A new voice after the resume.".into(),
        });
        second.state.speaker_names.insert(0, "Sam".into());
        second.state.transcript.push(Segment {
            end_ms: None,
            id: "c".into(),
            at_ms: 2_000,
            speaker: "Speaker 2".into(),
            speaker_id: Some(1),
            text: "The new voice again, numbered twice.".into(),
        });
        second.state.speaker_merges.insert(1, 0);
        let merged = merge(
            &earlier,
            second.own_part(false),
            earlier.started_at_ms,
            None,
        );
        let ids: Vec<_> = merged.transcript.iter().map(|l| l.speaker_id).collect();
        assert_eq!(ids, vec![Some(1), Some(2), Some(3)]);
        assert_eq!(merged.speaker_merges, BTreeMap::from([(3, 2)]));
        assert_eq!(
            merged.speaker_names.get(&1).map(String::as_str),
            Some("Priya")
        );
        assert_eq!(
            merged.speaker_names.get(&2).map(String::as_str),
            Some("Sam")
        );
        // A clock that went backwards never puts the later part first.
        assert_eq!(merged.gaps[0].until_ms, earlier.duration_ms);
    }

    #[test]
    fn resuming_continues_the_ended_meeting_and_only_an_ended_one_with_content() {
        let mut running = Engine::live();
        running.start().unwrap();
        assert!(running.resume_point(None, false).is_none(), "still running");
        let empty = {
            let mut e = Engine::live();
            e.start().unwrap();
            e.end();
            e
        };
        assert!(
            empty.resume_point(None, false).is_none(),
            "nothing to continue"
        );

        let mut previous = ended(None, &[("Speaker", "The fictional gate needs a latch.")]);
        previous.set_meeting_title(Some("Fictional orchard planning".into()));
        previous.state.transcription = Some(super::super::CloudTranscription {
            provider: "Deepgram".into(),
            stopped: Some("auth".into()),
            dropped_audio: false,
            reconnects: 0,
            lost_ms: 0,
            minutes_left: None,
            audio_approved: false,
        });
        let resumed = previous.resume_point(None, false).unwrap();
        assert_eq!(resumed.title.as_deref(), Some("Fictional orchard planning"));
        assert_eq!(
            resumed.reason.as_deref(),
            Some("the transcription service refused the key.")
        );
        assert_eq!(resumed.kept_id, None);

        let mut next = Engine::live();
        next.start().unwrap();
        next.continue_meeting(resumed);
        assert_eq!(next.meeting_title(), Some("Fictional orchard planning"));
        // The earlier lines are kept for the meeting, never put back in the
        // transcript a cue model reads.
        assert!(next.state.transcript.is_empty());
        let so_far = next.meeting_so_far(false).unwrap();
        assert_eq!(so_far.transcript.len(), 1);
        assert_eq!(so_far.gaps.len(), 1);
        assert!(next.keepable_meeting(false).is_none(), "still running");
        next.state.transcript.push(Segment {
            end_ms: None,
            id: "after".into(),
            at_ms: 1_000,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: "After the resume.".into(),
        });
        next.end();
        let kept = next.keepable_meeting(false).unwrap();
        let texts: Vec<_> = kept.transcript.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts,
            vec!["The fictional gate needs a latch.", "After the resume."]
        );
        assert_eq!(next.end_prompt_counts(), Some((2, false)));
        // A new session starts clean.
        next.start().unwrap();
        assert!(next.meeting_so_far(false).is_none());
    }

    #[test]
    fn a_resumed_kept_meeting_continues_from_the_kept_copy_and_updates_it() {
        let previous = ended(None, &[("Speaker", "The engine's copy.")]);
        let mut saved = previous.keepable_meeting(false).unwrap();
        saved.speaker_names.insert(3, "Renamed after saving".into());
        let resumed = previous
            .resume_point(
                Some(("0123456789abcdef0123456789abcdef".into(), saved.clone())),
                false,
            )
            .unwrap();
        assert_eq!(resumed.earlier, saved);
        let mut next = Engine::live();
        next.start().unwrap();
        next.continue_meeting(resumed);
        assert_eq!(
            next.resumed_kept(),
            Some(("0123456789abcdef0123456789abcdef", false))
        );
    }
    #[test]
    fn a_resumed_meeting_adds_both_parts_questions_unless_one_predates_the_count() {
        let mut earlier = ended(None, &[("Speaker", "Before the drop.")])
            .keepable_meeting(false)
            .unwrap();
        let mut later = ended(None, &[("Speaker", "After the drop.")])
            .keepable_meeting(false)
            .unwrap();
        earlier.questions_asked = Some(2);
        later.questions_asked = Some(1);
        let at = earlier.started_at_ms + 100_000;
        assert_eq!(
            merge(&earlier, later.clone(), at, None).questions_asked,
            Some(3)
        );
        earlier.questions_asked = None;
        assert_eq!(merge(&earlier, later, at, None).questions_asked, None);
    }

    #[test]
    fn resumed_history_keeps_three_distinct_sessions_at_their_offsets() {
        let a = ended(None, &[("Speaker", "Fictional orchard A.")]).own_part(false);
        let b = ended(None, &[("Speaker", "Fictional orchard B.")]).own_part(false);
        let c = ended(None, &[("Speaker", "Fictional orchard C.")]).own_part(false);
        let ab = merge(&a, b, a.started_at_ms + 100_000, None);
        let abc = merge(&ab, c, a.started_at_ms + 200_000, None);
        let history = abc.cue_outcome_history.as_ref().unwrap();
        assert!(history.valid(abc.duration_ms));
        assert_eq!(
            history
                .parts
                .iter()
                .map(|p| p.offset_ms)
                .collect::<Vec<_>>(),
            vec![0, 100_000, 200_000]
        );
        assert_eq!(
            history
                .parts
                .iter()
                .map(|p| &p.part_id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            3
        );
        assert!(abc.cue_outcomes.is_none(), "no invented combined count");
        let mut legacy = a.clone();
        legacy.cue_outcome_history = None;
        legacy.cue_outcomes = None;
        let continued = merge(
            &legacy,
            ended(None, &[("Speaker", "Fictional continuation.")]).own_part(false),
            a.started_at_ms + 100_000,
            None,
        );
        let prefix = continued
            .cue_outcome_history
            .unwrap()
            .legacy_prefix
            .unwrap();
        assert_eq!(prefix.through_offset_ms, a.duration_ms);
        assert!(prefix.snapshot.is_none(), "legacy absence is unknown");
    }

    #[test]
    fn kept_copy_resume_preserves_edits_and_overlays_newer_settled_evidence() {
        let mut engine = Engine::live();
        engine.start().unwrap();
        engine.state.elapsed_ms = 1_000;
        engine.state.notes = "Fictional engine note.".into();
        let mut saved = engine.own_part(false);
        saved.notes = "Fictional saved edit.".into();
        engine.end();
        let resumed = engine
            .resume_point(
                Some(("00000000000000000000000000000001".into(), saved)),
                false,
            )
            .unwrap();
        assert_eq!(resumed.earlier.notes, "Fictional saved edit.");
        let row = &resumed.earlier.cue_outcome_history.as_ref().unwrap().parts[0];
        assert_eq!(row.state, crate::cue_outcome_history::Finality::Finalized);
        assert_eq!(row.snapshot_revision, 1);
    }
    #[test]
    fn resumed_unavailable_prefix_survives_valid_parts_and_repeated_store_roundtrips() {
        use crate::{
            cue_outcome_history::{History, Issue},
            meeting_history::Store,
        };
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for issue in [Issue::Invalid, Issue::IdentityUnavailable, Issue::Limit] {
            let folder = Cleanup(std::env::temp_dir().join(format!(
                "talkqte-cue-prefix-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            )));
            let store = Store::open(Some(folder.0.join("meetings")), false);
            let mut a = ended(None, &[("Speaker", "Fictional orchard A.")]).own_part(false);
            a.cue_outcome_history = Some(History::unavailable(issue));
            let kept = store.keep("Orchard review", a.clone()).unwrap();
            let b = ended(None, &[("Speaker", "Fictional orchard B.")]).own_part(false);
            let b_id = b.cue_outcome_history.as_ref().unwrap().parts[0]
                .part_id
                .clone();
            let ab = merge(&a, b, a.started_at_ms + 100_000, None);
            for _ in 0..2 {
                store.update(&kept.id, ab.clone()).unwrap();
                let opened = store.open_meeting(&kept.id).unwrap();
                let evidence = opened.content.cue_outcome_history.as_ref().unwrap();
                assert_eq!(evidence.unavailable, Some(issue));
                assert_eq!(evidence.parts.len(), 1);
                assert_eq!(evidence.parts[0].part_id, b_id);
                let prefix = evidence.legacy_prefix.as_ref().unwrap();
                assert_eq!(prefix.through_offset_ms, a.duration_ms);
                assert!(prefix.snapshot.is_none());
                assert_eq!(store.cue_outcome_history_issue(), Some(issue));
            }
            let c = ended(None, &[("Speaker", "Fictional orchard C.")]).own_part(false);
            let abc = merge(&ab, c, a.started_at_ms + 200_000, None);
            store.update(&kept.id, abc.clone()).unwrap();
            assert_eq!(
                store
                    .open_meeting(&kept.id)
                    .unwrap()
                    .content
                    .cue_outcome_history,
                abc.cue_outcome_history
            );
            assert_eq!(store.cue_outcome_history_issue(), Some(issue));
        }
    }

    /// A commitment made from a marked line belongs to the saved meeting
    /// alone: the resumed call's recovery copy never holds it, and saving the
    /// resumed part leaves it where it was.
    #[test]
    fn a_resumed_calls_recovery_copy_holds_no_commitment_made_from_a_line() {
        use crate::meeting_history::{
            CommitmentCorrection, CommitmentFilter, KeepLineCommitmentInput, Recovery, Store,
        };
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let folder = Cleanup(std::env::temp_dir().join(format!(
            "talkqte-line-commitment-recovery-{}",
            std::process::id()
        )));
        let _ = std::fs::remove_dir_all(&folder.0);
        let root = folder.0.join("meetings");
        let store = Store::open(Some(root.clone()), false);
        let words = "I will send the Larch Lane deposit back by the 14th.";
        let previous = ended(None, &[("Speaker", words)]);
        let mut first = previous.keepable_meeting(false).unwrap();
        first.transcript[0].marked = true;
        let id = store.keep("Larch Lane move-out call", first).unwrap().id;
        let made = store
            .keep_line_commitment(KeepLineCommitmentInput {
                meeting_id: id.clone(),
                line_index: 0,
                at_ms: 1_000,
                text: words.into(),
                correction: CommitmentCorrection {
                    owner: Some("SENTINEL_OWNER_R7".into()),
                    due: Some("SENTINEL_DUE_R7".into()),
                    text: Some("SENTINEL_WORDING_R7".into()),
                },
            })
            .unwrap();

        // The call is resumed from the saved meeting, as it is now.
        let saved = store.open_meeting(&id).unwrap().content;
        let resumed = previous.resume_point(Some((id.clone(), saved)), false);
        let mut next = Engine::live();
        next.start().unwrap();
        next.continue_meeting(resumed.unwrap());
        next.state.transcript.push(Segment {
            end_ms: None,
            id: "t-next".into(),
            at_ms: 2_000,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: "The keys go to the letting office.".into(),
        });
        next.state.elapsed_ms = 30_000;
        let copy = Recovery {
            title: None,
            kept_id: Some(id.clone()),
            content: next.meeting_so_far(false).unwrap(),
            recording: None,
        };
        store.write_recovery(&copy).unwrap();
        let file = std::fs::read_to_string(root.join("recovery.json")).unwrap();
        // It is the copy of this call: the line is in it.
        assert!(file.contains(words) && file.contains("letting office"));
        for stored in ["SENTINEL", "ommitment", made.id.action_id.as_str()] {
            assert!(!file.contains(stored), "{stored}");
        }

        // The resumed part is saved: the commitment is still there.
        next.end();
        let whole = next.keepable_meeting(false).unwrap();
        store.update_resumed(&id, whole, true).unwrap();
        let filter = CommitmentFilter {
            include_stale: true,
            ..Default::default()
        };
        let all = Store::open(Some(root), false)
            .list_commitments(Some(filter))
            .unwrap();
        assert_eq!(all.commitments.len(), 1);
        assert_eq!(all.commitments[0].id, made.id);
        assert_eq!(all.commitments[0].quoted_text, words);
        assert_eq!(all.owners, ["SENTINEL_OWNER_R7"]);
    }
}
