//! The engine's side of the quiet live list (`crate::live_list`): which
//! lines it may send, when, who owns an action on this Mac, and what the
//! notebook and the dock show. A list failure never touches capture, cues
//! or the cue status; it changes only the list's own status line.

use super::*;
use crate::live_list::{
    self as list, net::ListWorker, LineSpeaker, LiveList, Owner, Prepared, Section,
};

/// The list's run in one engine: its worker, its state for the current
/// session, and the request in flight.
pub(crate) struct Run {
    worker: ListWorker,
    list: LiveList,
    /// The request in flight and the session it belongs to.
    pending: Option<(Prepared, u64)>,
    /// Lines from before this session time are never sent: the list was
    /// off (cues paused or turned off) when they were said.
    floor_ms: u64,
    /// Final lines already present at the reactivation tick. Later arrivals
    /// can share that timestamp, and echo removal can shift their indices.
    floor_ids: std::collections::HashSet<String>,
    /// Whether the list may currently run.
    permitted: bool,
    /// Whether this session has already approved the list, even if paused.
    ever: bool,
    /// The person turned the list off for this session (beside the cue
    /// controls). Cues and transcription carry on.
    off: bool,
    /// Tests only: keep the shipped section switches across `reset_live_list`.
    #[cfg(test)]
    shipped_sections: bool,
}

/// A session's empty list. The engine's own tests keep every section, so
/// owner resolution and the dock's ordering are checked whatever ships.
fn fresh_list() -> LiveList {
    #[cfg(test)]
    return LiveList::new(0).all_sections();
    #[cfg(not(test))]
    LiveList::new(0)
}

/// How the list stands, for the notebook's status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ListPhase {
    /// Nothing updated yet: waiting for the conversation.
    Waiting,
    Updated,
    /// The last minute was skipped; earlier items stay.
    Skipped,
    /// Cues are paused or off, so the list is too.
    Paused,
    /// The person turned the list off for this session.
    Off,
    Stopped,
    /// The session ended; the list stays as it ended.
    Ended,
}

/// How the list stands for the dock's control, which has no room for the
/// notebook's status line: running, or why it is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DockListState {
    On,
    /// The person turned the list off for this session.
    Off,
    /// Cues are paused or off, so the list is too.
    Paused,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListCitation {
    pub id: String,
    pub at_ms: u64,
    /// The first 80 characters of the line, for the tooltip. Local only.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListItemView {
    pub id: String,
    pub section: Section,
    pub text: String,
    /// The owner as this Mac resolves it: "You", a name, or "Them".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub you: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    pub state: list::ItemState,
    pub added_at_ms: u64,
    pub changed_at_ms: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    /// Newest first.
    pub citations: Vec<ListCitation>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub source_removed: bool,
}

/// The notebook's Live list section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveListView {
    pub phase: ListPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<&'static str>,
    /// The sections this build shows, in order.
    pub sections: Vec<Section>,
    pub items: Vec<ListItemView>,
}

/// One line of the dock peek: no times, one line each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListPeekItem {
    pub id: String,
    pub section: Section,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub you: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    pub changed_at_ms: u64,
    /// The topic talked about now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
    /// The newest cited line, to open the notebook at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

/// The dock's read-only peek, only while the person has it open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListPeek {
    pub phase: ListPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at_ms: Option<u64>,
    /// Why the list stopped, as the notebook's status line says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<&'static str>,
    pub elapsed_ms: u64,
    /// Open actions, decisions and open questions (those switched on),
    /// newest first within each, then earlier topics, newest first, then
    /// the topic talked about now.
    pub items: Vec<ListPeekItem>,
    pub sections: Vec<Section>,
}

/// A line's id in list requests: the cue requests' own `transcript:` form.
fn wire_id(segment: &str) -> String {
    format!("transcript:{segment}")
}

fn segment_id(wire: &str) -> Option<&str> {
    wire.strip_prefix("transcript:")
}

impl Engine {
    /// Attach the live list's worker. The list runs only in sessions whose
    /// approved review names it (`ProcessorConfiguration::with_live_list`).
    pub fn with_live_list(mut self, worker: ListWorker) -> Self {
        self.live_list = Some(Run {
            worker,
            list: fresh_list(),
            pending: None,
            floor_ms: 0,
            floor_ids: Default::default(),
            permitted: false,
            ever: false,
            off: false,
            #[cfg(test)]
            shipped_sections: false,
        });
        self.refresh_live_list_view();
        self
    }

    /// Tests only: attach the live list's worker using the shipped section
    /// switches (`LiveList::new(0)`, topics only) instead of `all_sections()`.
    #[cfg(test)]
    pub(crate) fn with_shipped_live_list(mut self, worker: ListWorker) -> Self {
        self.live_list = Some(Run {
            worker,
            list: LiveList::new(0),
            pending: None,
            floor_ms: 0,
            floor_ids: Default::default(),
            permitted: false,
            ever: false,
            off: false,
            shipped_sections: true,
        });
        self.refresh_live_list_view();
        self
    }

    /// Whether this engine keeps a live list in its sessions.
    pub(crate) fn has_live_list(&self) -> bool {
        self.live_list.is_some() && self.live_list_configured()
    }

    /// A new session: a fresh, empty list. Work for the last one stops.
    pub(super) fn reset_live_list(&mut self) {
        self.list_peek_open = false;
        self.list_peek_tall = false;
        if let Some(run) = &mut self.live_list {
            run.worker.cancel();
            run.pending = None;
            #[cfg(test)]
            {
                run.list = if run.shipped_sections {
                    LiveList::new(0)
                } else {
                    fresh_list()
                };
            }
            #[cfg(not(test))]
            {
                run.list = fresh_list();
            }
            run.floor_ms = 0;
            run.floor_ids.clear();
            run.permitted = false;
            run.ever = false;
            run.off = false;
        }
        self.refresh_live_list_view();
    }

    /// The lines the list may send: this session's final lines that are not
    /// echoes, past the echo hold, and said while the list was on.
    fn list_lines(&self, boundary: Option<&Run>) -> Vec<list::Line> {
        let both = self.sources().is_some_and(SessionSources::both_sources);
        self.meeting
            .iter()
            .filter(|line| {
                boundary.is_none_or(|run| {
                    line.at_ms > run.floor_ms
                        || (line.at_ms == run.floor_ms && !run.floor_ids.contains(&line.id))
                }) && !self.is_unconfirmed(&line.id)
            })
            .map(|line| list::Line {
                id: wire_id(&line.id),
                at_ms: line.at_ms,
                text: line.text.clone(),
                speaker: if line.speaker_id.is_some() {
                    LineSpeaker::Remote(line.speaker_id)
                } else if both && line.speaker == YOU {
                    LineSpeaker::You
                } else if line.speaker == THEM {
                    LineSpeaker::Remote(None)
                } else {
                    LineSpeaker::Unknown
                },
            })
            .collect()
    }

    fn list_permitted(&self) -> bool {
        self.live_running()
            && !self.state.cues_paused
            && self.live_list_approved()
            && !self.live_list.as_ref().is_some_and(|run| run.off)
    }

    /// Turns the list off or back on for this session only, beside Pause
    /// cues and Turn off cues. Off cancels a request in flight and sends
    /// nothing more; back on, only speech from then on is sent. Cues and
    /// transcription are untouched.
    pub fn set_live_list_off(&mut self, off: bool) -> Result<(), String> {
        if !self.live_running() || !self.has_live_list() {
            return Err(
                "The live list is available only during a live session that keeps one.".into(),
            );
        }
        let run = self.live_list.as_mut().expect("has_live_list");
        if run.off == off {
            return Ok(());
        }
        run.off = off;
        if off {
            // Cancel any request in flight immediately so a reply already queued
            // on the worker channel cannot be applied after turning the list off.
            run.worker.cancel();
            run.pending = None;
        }
        self.poll_live_list();
        self.changed();
        Ok(())
    }

    /// Polls the request in flight and sends the next one when it is due.
    /// Called on every clock tick, also after the session ended, so the
    /// close request's reply still lands.
    pub fn poll_live_list(&mut self) {
        let Some(run) = self.live_list.as_mut() else {
            return;
        };
        let mut changed = false;
        if let Some(result) = run.worker.poll() {
            let (prepared, session) = run.pending.take().expect("a request was in flight");
            if session == self.generation {
                match result {
                    Ok(reply) => {
                        let lines = self.list_lines(None);
                        let now = self.state.elapsed_ms;
                        let run = self.live_list.as_mut().expect("run");
                        let _ = run.list.apply(&prepared, &reply, now, &lines);
                    }
                    Err(failure) => {
                        let run = self.live_list.as_mut().expect("run");
                        run.list.fail(list::Failure::of(failure));
                    }
                }
                changed = true;
            }
        }
        changed |= self.sync_list_permission();
        let now = self.state.elapsed_ms;
        let run = self.live_list.as_ref().expect("run");
        if run.permitted && run.pending.is_none() && run.list.due(now) {
            self.send_live_list(false);
            changed = true;
        }
        if changed {
            self.refresh_live_list_view();
            self.changed();
        }
    }

    fn sync_list_permission(&mut self) -> bool {
        let permitted = self.list_permitted();
        let now = self.state.elapsed_ms;
        // The list can be switched off or paused before its first tick.
        let interrupted = !permitted && self.live_running() && self.live_list_approved();
        let run = self.live_list.as_mut().expect("run");
        run.ever |= interrupted;
        if permitted == run.permitted {
            return false;
        }
        run.permitted = permitted;
        if permitted {
            // Keep the first minute on initial approval. Only a restart
            // excludes speech already in the meeting at this instant.
            if run.ever {
                run.floor_ms = now;
                run.floor_ids = self
                    .meeting
                    .iter()
                    .filter(|line| line.at_ms == now)
                    .map(|line| line.id.clone())
                    .collect();
                run.list.restart(now);
            }
            run.ever = true;
        } else if !run
            .pending
            .as_ref()
            .is_some_and(|(request, session)| request.closing && *session == self.generation)
        {
            // Stop already replaced any ordinary request with a final one
            // under the active grant. Let it settle across shutdown ticks.
            run.worker.cancel();
            run.pending = None;
        }
        true
    }

    /// Prepares and sends one request; with `closing`, the last one, at Stop.
    fn send_live_list(&mut self, closing: bool) {
        let Some(run) = self.live_list.as_ref() else {
            return;
        };
        let lines = self.list_lines(Some(run));
        let now = self.state.elapsed_ms;
        let user_name = self.state.user_name.clone();
        let session = self.generation;
        let run = self.live_list.as_mut().expect("run");
        let Some(prepared) = run.list.prepare(&lines, now, user_name.as_deref(), closing) else {
            run.list.quiet(now);
            return;
        };
        if run.worker.submit(prepared.input.clone()).is_ok() {
            run.list.sent(now);
            run.pending = Some((prepared, session));
        } else {
            run.list.fail(list::Failure::Skip);
        }
    }

    /// Stop was pressed: one last request covers the lines since the
    /// previous one, while the session's approval still holds. It is part
    /// of ending the session, never a prompt.
    pub(super) fn close_live_list(&mut self) {
        if !self.list_permitted() {
            return;
        }
        if let Some(run) = self.live_list.as_mut() {
            if run.list.stopped() {
                return;
            }
            // Requests never overlap: the one in flight gives way, and its
            // lines go in the closing request instead.
            run.worker.cancel();
            run.pending = None;
        }
        self.send_live_list(true);
        self.refresh_live_list_view();
    }

    /// The owner of an action as this Mac knows it: "You", the custom name
    /// the person gave that voice, or "Them". Never sent anywhere.
    fn list_owner(&self, owner: &Owner) -> Option<(String, bool)> {
        let is_user = |name: &str| {
            self.state.user_name.as_deref().is_some_and(|user| {
                let user = user.trim().to_lowercase();
                let name = name.trim().to_lowercase();
                name == user || user.split_whitespace().next() == Some(name.as_str())
            })
        };
        match owner {
            Owner::Named(name) if is_user(name) => Some((YOU.into(), true)),
            Owner::Named(name) => Some((name.clone(), false)),
            Owner::SpeakerOf { speaker, .. } => match speaker {
                LineSpeaker::You => Some((YOU.into(), true)),
                LineSpeaker::Remote(Some(id)) => {
                    let shown =
                        crate::meeting_history::shown_speaker(&self.state.speaker_merges, *id);
                    Some((
                        self.state
                            .speaker_names
                            .get(&shown)
                            .cloned()
                            .unwrap_or_else(|| THEM.into()),
                        false,
                    ))
                }
                LineSpeaker::Remote(None) => Some((THEM.into(), false)),
                LineSpeaker::Unknown => None,
            },
        }
    }

    /// Rebuilds the notebook's view of the list.
    pub(super) fn refresh_live_list_view(&mut self) {
        if self.live_list.is_none()
            || !self.live_list_configured()
            || !self.state.live
            || self.state.status == Status::Ready
        {
            self.state.live_list = None;
            return;
        }
        // Pause and resume publish a state change between ticks. Record the
        // boundary before another final line or an immediate Stop can arrive.
        if self.live_running() {
            self.sync_list_permission();
        }
        let run = self.live_list.as_ref().expect("run");
        let list = &run.list;
        let phase = if self.state.status == Status::Ended || self.live_stopping {
            ListPhase::Ended
        } else if run.off {
            // The notebook needs Off to offer Turn on, even if the provider
            // stopped the list before the person switched it off.
            ListPhase::Off
        } else if list.stopped() {
            ListPhase::Stopped
        } else if !run.permitted {
            ListPhase::Paused
        } else {
            match list.status() {
                list::Status::Waiting => ListPhase::Waiting,
                list::Status::Updated => ListPhase::Updated,
                list::Status::Skipped => ListPhase::Skipped,
                list::Status::Stopped => ListPhase::Stopped,
            }
        };
        let wanted: std::collections::HashSet<&str> = list
            .items()
            .iter()
            .flat_map(|item| item.sources.iter().filter_map(|id| segment_id(id)))
            .collect();
        let lines: std::collections::HashMap<&str, &Segment> = self
            .meeting
            .iter()
            .filter(|line| wanted.contains(line.id.as_str()))
            .map(|line| (line.id.as_str(), line))
            .collect();
        let sections = list.sections();
        let items = list
            .items()
            .iter()
            .filter(|item| sections.contains(&item.section))
            .map(|item| {
                let owner = item.owner.as_ref().and_then(|owner| self.list_owner(owner));
                let citations: Vec<ListCitation> = item
                    .sources
                    .iter()
                    .rev()
                    .filter_map(|id| segment_id(id).and_then(|id| lines.get(id)))
                    .map(|line| ListCitation {
                        id: line.id.clone(),
                        at_ms: line.at_ms,
                        text: line.text.chars().take(80).collect(),
                    })
                    .collect();
                ListItemView {
                    id: item.id.clone(),
                    section: item.section,
                    text: item.text.clone(),
                    you: owner.as_ref().is_some_and(|(_, you)| *you),
                    owner: owner.map(|(name, _)| name),
                    due: item.due.clone(),
                    state: item.state,
                    added_at_ms: item.added_ms,
                    changed_at_ms: item.changed_ms,
                    current: list.current_topic() == Some(item.id.as_str()),
                    replaces: item.replaces.clone(),
                    source_removed: citations.is_empty(),
                    citations,
                }
            })
            .collect();
        self.state.live_list = Some(LiveListView {
            phase,
            updated_at_ms: list.updated_ms(),
            stop_reason: list
                .stop_reason()
                .filter(|_| phase == ListPhase::Stopped)
                .map(list::StopReason::sentence),
            sections,
            items,
        });
    }

    /// Items added or changed since the dock peek was last open.
    pub(super) fn list_unseen(&self) -> usize {
        if !self.live_running() {
            return 0;
        }
        self.live_list.as_ref().map_or(0, |run| run.list.unseen())
    }

    /// Whether the dock offers the Live list control.
    pub(super) fn dock_has_live_list(&self) -> bool {
        self.live_running() && self.has_live_list()
    }

    /// The list's state for the dock's control, with the stop sentence
    /// when it stopped. None when the dock offers no list control.
    pub(super) fn dock_list_state(&self) -> (Option<DockListState>, Option<&'static str>) {
        if !self.dock_has_live_list() {
            return (None, None);
        }
        let Some(view) = self.state.live_list.as_ref() else {
            return (None, None);
        };
        let state = match view.phase {
            ListPhase::Off => DockListState::Off,
            ListPhase::Paused => DockListState::Paused,
            ListPhase::Stopped => DockListState::Stopped,
            ListPhase::Waiting | ListPhase::Updated | ListPhase::Skipped => DockListState::On,
            // The dock offers no list control once the session ends.
            ListPhase::Ended => return (None, None),
        };
        let reason = (state == DockListState::Stopped)
            .then_some(view.stop_reason)
            .flatten();
        (Some(state), reason)
    }

    /// Validated native open/close control for the dock's Live list peek.
    /// Opening it is the person's action; it never sends anything.
    pub fn set_companion_list_peek(&mut self, open: bool, tall: bool) -> Result<(), String> {
        if !open {
            if self.list_peek_open {
                self.list_peek_open = false;
                self.list_peek_tall = false;
                self.changed();
            }
            return Ok(());
        }
        if !self.state.overlay_enabled {
            return Err("Show the companion in Settings before opening the live list.".into());
        }
        if !self.dock_has_live_list() {
            return Err("The live list is available only during a live session.".into());
        }
        self.notes_peek_open = false;
        self.notes_peek_cue_id = None;
        self.transcript_peek_open = false;
        self.transcript_peek_cue_id = None;
        self.list_peek_open = true;
        self.list_peek_tall = tall;
        if let Some(run) = &mut self.live_list {
            run.list.mark_seen();
        }
        self.changed();
        Ok(())
    }

    /// The peek's read-only projection, only while open.
    pub(super) fn list_peek_projection(&self) -> Option<ListPeek> {
        if !self.list_peek_open || !self.dock_has_live_list() {
            return None;
        }
        let view = self.state.live_list.as_ref()?;
        let open = |section: Section| {
            let mut items: Vec<&ListItemView> = view
                .items
                .iter()
                .filter(|item| item.section == section && item.state == list::ItemState::Open)
                .collect();
            items.sort_by_key(|item| std::cmp::Reverse(item.changed_at_ms));
            items
        };
        let mut items: Vec<&ListItemView> = Vec::new();
        for section in [Section::Action, Section::Decision, Section::Question] {
            if view.sections.contains(&section) {
                items.extend(open(section));
            }
        }
        // Earlier topics, newest first, then the one talked about now,
        // which the peek pins below the rest.
        let mut topics: Vec<&ListItemView> = view
            .items
            .iter()
            .filter(|item| item.section == Section::Topic && !item.current)
            .collect();
        topics.sort_by_key(|item| std::cmp::Reverse(item.added_at_ms));
        items.extend(topics);
        items.extend(view.items.iter().filter(|item| item.current));
        Some(ListPeek {
            phase: view.phase,
            updated_at_ms: view.updated_at_ms,
            stop_reason: view.stop_reason,
            elapsed_ms: self.state.elapsed_ms,
            sections: view.sections.clone(),
            items: items
                .into_iter()
                .map(|item| ListPeekItem {
                    id: item.id.clone(),
                    section: item.section,
                    text: item.text.clone(),
                    owner: item.owner.clone(),
                    you: item.you,
                    due: item.due.clone(),
                    changed_at_ms: item.changed_at_ms,
                    current: item.current,
                    line: item.citations.first().map(|citation| citation.id.clone()),
                })
                .collect(),
        })
    }

    /// The list as it ended, for a meeting the person keeps: each item with
    /// the times of the lines it cites, and its owner as shown.
    pub(super) fn kept_live_list(&self) -> Option<Vec<crate::meeting_history::ListItem>> {
        let view = self.state.live_list.as_ref()?;
        if view.items.is_empty() {
            return None;
        }
        Some(
            view.items
                .iter()
                .map(|item| crate::meeting_history::ListItem {
                    section: item.section,
                    text: item.text.clone(),
                    owner: item.owner.clone(),
                    due: item.due.clone(),
                    state: item.state,
                    at_ms: item.added_at_ms,
                    sources_at_ms: item
                        .citations
                        .iter()
                        .rev()
                        .map(|citation| citation.at_ms)
                        .collect(),
                })
                .collect(),
        )
    }

    /// Tests only: the request in flight, as sent.
    #[cfg(test)]
    pub(crate) fn live_list_pending_input(&self) -> Option<String> {
        self.live_list
            .as_ref()?
            .pending
            .as_ref()
            .map(|(prepared, _)| prepared.input.clone())
    }
}

#[cfg(test)]
mod tests {
    //! The engine's live list on fictional lines: what leaves the Mac, who
    //! owns an action, and that a list failure never touches capture or cues.
    use super::*;
    use crate::cue_evaluator::{Cancellation, Evaluator, Failure, Request, Worker};
    use crate::live_list::net::ListEvaluator;
    use std::{
        sync::{atomic::AtomicBool, mpsc},
        time::{Duration, Instant},
    };

    /// A cue model that always stays quiet, so cues keep running.
    struct Quiet;
    impl Evaluator for Quiet {
        fn evaluate(&mut self, request: &Request, _: &Cancellation) -> Result<String, Failure> {
            let id = request
                .sources()
                .last()
                .map(|s| s.id.clone())
                .unwrap_or_default();
            Ok(serde_json::json!({"action": "quiet", "cue": null, "sourceIds": [id]}).to_string())
        }
    }

    /// A list model the test answers by hand.
    struct Scripted {
        inputs: mpsc::Sender<String>,
        replies: mpsc::Receiver<Result<String, Failure>>,
    }
    impl ListEvaluator for Scripted {
        fn evaluate(&mut self, input: &str, _: Instant, _: &AtomicBool) -> Result<String, Failure> {
            self.inputs.send(input.into()).unwrap();
            self.replies
                .recv_timeout(Duration::from_secs(5))
                .unwrap_or(Err(Failure::Unreachable))
        }
    }

    struct Harness {
        engine: Engine,
        inputs: mpsc::Receiver<String>,
        replies: mpsc::Sender<Result<String, Failure>>,
        next: usize,
    }

    fn processor() -> ProcessorConfiguration {
        ProcessorConfiguration::new(
            "fictional".into(),
            1,
            "fixture-v1".into(),
            ProcessingLocation::OnDevice,
            "fictional-policy-v1".into(),
            ProcessorDisclosure::new(
                "Fictional worker".into(),
                "Fictional in-memory test only.".into(),
            )
            .unwrap(),
        )
        .unwrap()
        .with_live_list()
        .unwrap()
    }

    impl Harness {
        fn new() -> Self {
            let (inputs_tx, inputs) = mpsc::channel();
            let (replies, replies_rx) = mpsc::channel();
            let worker = Worker::start(Quiet, Duration::from_secs(5)).unwrap();
            let list = ListWorker::start(
                Scripted {
                    inputs: inputs_tx,
                    replies: replies_rx,
                },
                Duration::from_secs(5),
            )
            .unwrap();
            let mut engine = Engine::live_with_evaluator(worker, processor()).with_live_list(list);
            engine.set_user_name(Some("Mara".into())).unwrap();
            engine.start().unwrap();
            engine.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
            let review = engine
                .review_processing(ConversationScope::NewSpeechOnly, &[])
                .unwrap();
            engine.approve_processing(review).unwrap();
            Self {
                engine,
                inputs,
                replies,
                next: 0,
            }
        }

        fn say(&mut self, origin: LineOrigin, speaker_id: Option<u32>, text: &str) -> String {
            self.engine.advance(2_000);
            self.say_now(origin, speaker_id, text)
        }

        fn say_now(&mut self, origin: LineOrigin, speaker_id: Option<u32>, text: &str) -> String {
            self.next += 1;
            let id = format!("line-{}", self.next);
            self.engine
                .ingest_from(
                    self.engine.session(),
                    origin,
                    Segment {
                        end_ms: None,
                        id: id.clone(),
                        at_ms: self.engine.state.elapsed_ms,
                        speaker: "Speaker".into(),
                        speaker_id,
                        text: text.into(),
                    },
                )
                .unwrap();
            format!("transcript:{id}")
        }

        fn until(&mut self, at_ms: u64) {
            while self.engine.state.elapsed_ms < at_ms {
                let step = (at_ms - self.engine.state.elapsed_ms).min(1_000);
                self.engine.advance(step);
            }
        }

        fn sent(&self) -> serde_json::Value {
            serde_json::from_str(
                &self
                    .inputs
                    .recv_timeout(Duration::from_secs(2))
                    .expect("a list request"),
            )
            .unwrap()
        }

        fn answer(&mut self, reply: Result<String, Failure>) {
            self.replies.send(reply).unwrap();
            let until = Instant::now() + Duration::from_secs(2);
            while self.engine.live_list_pending_input().is_some() {
                assert!(Instant::now() < until, "the list reply did not settle");
                std::thread::sleep(Duration::from_millis(1));
                self.engine.poll_live_list();
            }
        }

        fn view(&self) -> &LiveListView {
            self.engine.state.live_list.as_ref().unwrap()
        }
    }

    fn action(
        text: &str,
        sources: &[&str],
        owner_name: Option<&str>,
        speaker_of: Option<&str>,
    ) -> serde_json::Value {
        serde_json::json!({
            "op": "add", "id": null, "into": null, "section": "action", "text": text,
            "ownerName": owner_name, "ownerSpeakerOf": speaker_of, "due": null,
            "reason": null, "sourceIds": sources
        })
    }

    #[test]
    fn a_screen_is_not_part_of_a_live_list_or_meeting_notes_request() {
        let mut h = Harness::new();
        h.say(
            LineOrigin::Application,
            Some(0),
            "Shall we pilot the compost rota with two plots?",
        );
        let notes = |engine: &Engine| engine.meeting_notes_plan_view(true).unwrap();
        h.engine.show_screen_for_test("Quillhaven");
        assert_eq!(h.engine.session_screens().screens.len(), 1);
        h.say(
            LineOrigin::Microphone,
            None,
            "Yes, I'll draft the rota by Friday.",
        );
        h.until(60_000);
        let sent = h.sent();
        assert_eq!(sent["events"].as_array().unwrap().len(), 2);
        assert!(!sent.to_string().contains("Quillhaven"));
        assert!(!sent.to_string().contains("fourteenth"));
        h.answer(Ok(r#"{"ops":[]}"#.into()));
        h.engine.end();
        // The same meeting without its screen would send the same notes request.
        let with_screen = notes(&h.engine).fingerprint;
        let ids: Vec<String> = h
            .engine
            .session_screens()
            .screens
            .into_iter()
            .map(|s| s.id)
            .collect();
        h.engine.forget_screens(&ids);
        assert!(h.engine.session_screens().screens.is_empty());
        assert_eq!(notes(&h.engine).fingerprint, with_screen);
    }

    #[test]
    fn the_list_sends_speaker_labelled_lines_and_nothing_else_of_the_meeting() {
        let mut h = Harness::new();
        h.engine
            .update_notes("Fictional private note about the budget.".into())
            .unwrap();
        h.engine
            .set_focus(vec!["Fictional focus on the harvest fair".into()])
            .unwrap();
        h.engine
            .set_meeting_title(Some("Fictional calendar title with attendees".into()));
        h.say(
            LineOrigin::Application,
            Some(0),
            "Shall we pilot the compost rota with two plots?",
        );
        h.engine.rename_speaker(0, "Fictional Dana").unwrap();
        h.say(
            LineOrigin::Microphone,
            None,
            "Yes, I'll draft the rota by Friday.",
        );
        h.until(60_000);
        let sent = h.sent();
        let text = sent.to_string();
        for absent in [
            "Fictional private note",
            "Fictional focus",
            "Fictional calendar title",
            "Fictional Dana",
            "Fictional Call",
            "\"You\"",
            "Them",
            "speakerId",
            "atMs",
        ] {
            assert!(!text.contains(absent), "{absent} left the Mac");
        }
        let events = sent["events"].as_array().unwrap();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| event["speaker"] == "Speaker"));
        assert_eq!(sent["userName"], "Mara");
        assert_eq!(sent["closing"], false);
        h.answer(Ok(r#"{"ops":[]}"#.into()));
        assert_eq!(h.view().phase, ListPhase::Updated);
    }

    #[test]
    fn owners_resolve_on_this_mac_as_you_a_given_name_or_them() {
        let mut h = Harness::new();
        let dana = h.say(
            LineOrigin::Application,
            Some(0),
            "I can book the venue for the fair.",
        );
        let other = h.say(
            LineOrigin::Application,
            Some(1),
            "And I'll bring the seed catalogue.",
        );
        let asked = h.say(
            LineOrigin::Application,
            Some(1),
            "Mara, can you send the planting plan?",
        );
        h.engine.rename_speaker(0, "Fictional Dana").unwrap();
        let mine = h.say(LineOrigin::Microphone, None, "I'll order the compost bins.");
        h.until(60_000);
        let _ = h.sent();
        let ops = serde_json::json!({"ops": [
            action("Book the fair venue", &[&dana], None, Some(&dana)),
            action("Bring the seed catalogue", &[&other], None, Some(&other)),
            action("Send the planting plan", &[&asked], Some("Mara"), None),
            action("Order the compost bins", &[&mine], None, Some(&mine)),
        ]});
        h.answer(Ok(ops.to_string()));
        let owners: Vec<(Option<&str>, bool)> = h
            .view()
            .items
            .iter()
            .map(|item| (item.owner.as_deref(), item.you))
            .collect();
        assert_eq!(
            owners,
            [
                (Some("Fictional Dana"), false),
                (Some("Them"), false),
                (Some("You"), true),
                (Some("You"), true),
            ]
        );
        // Each item cites its line, newest first, for the Transcript tab.
        assert_eq!(h.view().items[0].citations[0].id, "line-1");
        // The dock counts the changes until its peek is opened.
        assert_eq!(h.engine.cue_snapshot().list_count, 4);
        h.engine.set_companion_list_peek(true, false).unwrap();
        let dock = h.engine.cue_snapshot();
        assert_eq!(dock.list_count, 0);
        let peek = dock.list_peek.unwrap();
        assert!(peek
            .items
            .iter()
            .all(|item| item.section == Section::Action));
        // The model is told only that someone earlier owns it.
        h.say(
            LineOrigin::Application,
            Some(0),
            "The venue is booked for Saturday.",
        );
        h.until(125_000);
        let sent = h.sent();
        assert_eq!(
            sent["list"][0]["owner"],
            crate::live_list::SPEAKER_OF_EARLIER_LINE
        );
        assert_eq!(sent["list"][2]["owner"], "Mara");
    }

    #[test]
    fn three_failed_minutes_stop_the_list_but_never_cues_or_capture() {
        let mut h = Harness::new();
        for minute in 1..=3u64 {
            h.say(
                LineOrigin::Application,
                Some(0),
                "The compost rota needs another volunteer.",
            );
            h.until(minute * 60_000 + 1_000);
            let _ = h.sent();
            h.answer(Err(Failure::Unreachable));
            let phase = h.view().phase;
            assert_eq!(
                phase,
                if minute < 3 {
                    ListPhase::Skipped
                } else {
                    ListPhase::Stopped
                }
            );
        }
        assert!(h.engine.has_processing_permission());
        assert!(!matches!(
            h.engine.evaluation_status(),
            Some(EvaluationStatus::Unavailable(_))
        ));
        assert_eq!(h.engine.state.status, Status::Running);
        assert_eq!(
            h.view().stop_reason,
            Some("the provider did not answer three times.")
        );
        h.say(
            LineOrigin::Application,
            Some(0),
            "Still talking after the list stopped.",
        );
        h.until(300_000);
        assert!(h.inputs.try_recv().is_err());

        // Without an explicit list switch, resuming cues restarts updates.
        h.engine.set_live_cues_paused(true).unwrap();
        h.engine.set_live_cues_paused(false).unwrap();
        assert_eq!(h.view().phase, ListPhase::Waiting);
        assert_eq!(h.view().stop_reason, None);
    }

    fn check_same_tick_reactivation(pause: bool, closing: bool) {
        let mut h = Harness::new();
        // Cover an immediate interruption before the first tick as well as a running list.
        if !closing {
            h.until(10_000);
        }
        let toggle = if pause {
            Engine::set_live_cues_paused
        } else {
            Engine::set_live_list_off
        };
        toggle(&mut h.engine, true).unwrap();
        h.say_now(LineOrigin::Application, Some(0), "Private seed order.");
        h.say_now(
            LineOrigin::Application,
            Some(0),
            "Private delivery address.",
        );
        toggle(&mut h.engine, false).unwrap();
        let fresh = h.say_now(LineOrigin::Application, Some(0), "Plan the garden fair.");
        if closing {
            h.engine.begin_live_stop();
        } else {
            h.until(70_000);
        }
        let sent = h.sent();
        assert_eq!(sent["closing"], closing);
        assert_eq!(
            sent["events"],
            serde_json::json!([{
                "id": fresh, "speaker": "Speaker", "text": "Plan the garden fair."
            }])
        );
    }

    #[test]
    fn same_tick_reactivation_after_off_filters_closing_request() {
        check_same_tick_reactivation(false, true);
    }

    #[test]
    fn same_tick_reactivation_after_off_filters_periodic_request() {
        check_same_tick_reactivation(false, false);
    }

    #[test]
    fn same_tick_reactivation_after_pause_filters_closing_request() {
        check_same_tick_reactivation(true, true);
    }

    #[test]
    fn same_tick_reactivation_after_pause_filters_periodic_request() {
        check_same_tick_reactivation(true, false);
    }

    #[test]
    fn same_tick_first_approval_keeps_the_opening_line_and_original_cadence() {
        let mut h = Harness::new();
        let first = h.say_now(
            LineOrigin::Application,
            Some(0),
            "Welcome to the garden fair.",
        );
        h.until(60_000);
        assert_eq!(h.sent()["events"][0]["id"], first);
    }

    #[test]
    fn pausing_cues_pauses_the_list_and_speech_from_the_pause_is_never_sent() {
        let mut h = Harness::new();
        h.say(
            LineOrigin::Application,
            Some(0),
            "Before the pause we agreed on two plots.",
        );
        h.engine.set_live_cues_paused(true).unwrap();
        h.say(
            LineOrigin::Application,
            Some(0),
            "Said while cues were paused.",
        );
        h.until(70_000);
        assert!(h.inputs.try_recv().is_err());
        assert_eq!(h.view().phase, ListPhase::Paused);
        h.engine.set_live_cues_paused(false).unwrap();
        h.say_now(
            LineOrigin::Application,
            Some(0),
            "Resume the fair planning.",
        );
        h.say(
            LineOrigin::Application,
            Some(0),
            "After the pause we pick a date.",
        );
        h.until(140_000);
        let text = h.sent().to_string();
        assert!(text.contains("Resume the fair planning."));
        assert!(text.contains("After the pause"));
        assert!(!text.contains("Said while cues were paused"));
        assert!(!text.contains("Before the pause"));
    }

    #[test]
    fn turning_the_list_off_for_the_session_leaves_cues_on_and_sends_nothing_said_meanwhile() {
        let mut h = Harness::new();
        h.say(
            LineOrigin::Application,
            Some(0),
            "Before the switch we sort seeds.",
        );
        h.engine.set_live_list_off(true).unwrap();
        h.say(
            LineOrigin::Application,
            Some(0),
            "Said while the list was off.",
        );
        h.until(70_000);
        assert!(h.inputs.try_recv().is_err());
        assert_eq!(h.view().phase, ListPhase::Off);
        assert!(!h.engine.state.cues_paused);
        assert!(h.engine.has_processing_permission());
        h.engine.set_live_list_off(false).unwrap();
        h.say(
            LineOrigin::Application,
            Some(0),
            "Back on, we pick the stall.",
        );
        h.until(140_000);
        let text = h.sent().to_string();
        assert!(text.contains("Back on"));
        assert!(!text.contains("Said while the list was off"));
        assert!(!text.contains("Before the switch"));
    }

    /// The dock's list fields as the companion window receives them.
    fn dock(h: &Harness) -> serde_json::Value {
        let snapshot = serde_json::to_value(h.engine.cue_snapshot()).unwrap();
        serde_json::json!({
            "listOn": snapshot.get("listOn"),
            "listState": snapshot.get("listState"),
            "listStopReason": snapshot.get("listStopReason"),
            "listCount": snapshot.get("listCount"),
        })
    }

    #[test]
    fn the_dock_is_told_whether_the_list_is_on_off_paused_or_stopped_and_never_what_was_said() {
        let mut h = Harness::new();
        let said = "Fictional: the dock never carries this line.";
        let line = h.say(LineOrigin::Application, Some(0), said);
        assert_eq!(
            dock(&h),
            serde_json::json!({"listOn": true, "listState": "on",
                "listStopReason": null, "listCount": null})
        );
        h.until(60_000);
        let _ = h.sent();
        h.answer(Ok(serde_json::json!({"ops": [
            action("Fictional: water the seedlings", &[&line], None, None)
        ]})
        .to_string()));
        assert_eq!(dock(&h)["listCount"], 1);

        // Off for this session: a state, no count.
        h.engine.set_live_list_off(true).unwrap();
        assert_eq!(
            dock(&h),
            serde_json::json!({"listOn": true, "listState": "off",
                "listStopReason": null, "listCount": null})
        );
        h.engine.set_live_list_off(false).unwrap();
        assert_eq!(dock(&h)["listState"], "on");

        // Paused with cues.
        h.engine.set_live_cues_paused(true).unwrap();
        assert_eq!(dock(&h)["listState"], "paused");
        assert_eq!(dock(&h)["listCount"], serde_json::Value::Null);
        h.engine.set_live_cues_paused(false).unwrap();
        assert_eq!(dock(&h)["listState"], "on");

        // Stopped, with the notebook's fixed sentence.
        h.say(LineOrigin::Application, Some(0), said);
        h.until(h.engine.state.elapsed_ms + 61_000);
        let _ = h.sent();
        h.answer(Err(Failure::SignIn));
        assert_eq!(
            dock(&h),
            serde_json::json!({"listOn": true, "listState": "stopped",
                "listStopReason": "the provider refused the API key.", "listCount": null})
        );
        // The peek says the same status line.
        h.engine.set_companion_list_peek(true, false).unwrap();
        let snapshot = h.engine.cue_snapshot();
        assert_eq!(
            snapshot.list_peek.as_ref().unwrap().stop_reason,
            Some("the provider refused the API key.")
        );
        h.engine.set_companion_list_peek(false, false).unwrap();
        let closed = serde_json::to_string(&h.engine.cue_snapshot()).unwrap();
        for absent in [said, "water the seedlings"] {
            assert!(!closed.contains(absent), "{absent} reached the dock");
        }

        // Ended: the dock offers no list control at all.
        h.engine.begin_live_stop();
        assert_eq!(
            dock(&h),
            serde_json::json!({"listOn": null, "listState": null,
                "listStopReason": null, "listCount": null})
        );
    }

    #[test]
    fn switching_off_a_stopped_list_offers_restart_and_excludes_off_speech() {
        let mut h = Harness::new();
        h.say(LineOrigin::Application, Some(0), "Choose a garden plot.");
        h.until(60_000);
        let _ = h.sent();
        h.answer(Err(Failure::SignIn));
        assert_eq!(h.view().phase, ListPhase::Stopped);
        assert!(h.view().stop_reason.is_some());

        // The notebook offers Turn on only when the published phase is Off.
        h.engine.set_live_list_off(true).unwrap();
        assert_eq!(h.view().phase, ListPhase::Off);
        assert_eq!(h.view().stop_reason, None);
        assert_eq!(dock(&h)["listState"], "off");
        h.engine.set_companion_list_peek(true, false).unwrap();
        let peek = h.engine.cue_snapshot().list_peek.unwrap();
        assert_eq!(peek.phase, ListPhase::Off);
        assert_eq!(peek.stop_reason, None);
        h.say(LineOrigin::Application, Some(0), "Private gate code.");
        h.engine.set_live_cues_paused(true).unwrap();
        h.engine.set_live_cues_paused(false).unwrap();
        assert_eq!(h.view().phase, ListPhase::Off);
        h.until(125_000);
        assert!(h.inputs.try_recv().is_err());
        assert!(h.engine.has_processing_permission());

        h.engine.set_live_list_off(false).unwrap();
        assert_eq!(h.view().phase, ListPhase::Waiting);
        assert_eq!(dock(&h)["listState"], "on");
        let fresh = h.say_now(LineOrigin::Application, Some(0), "Order seedlings.");
        h.until(184_000);
        assert!(h.inputs.try_recv().is_err());
        h.until(185_000);
        let sent = h.sent();
        assert_eq!(
            sent["events"],
            serde_json::json!([{
                "id": fresh, "speaker": "Speaker", "text": "Order seedlings."
            }])
        );
        h.answer(Ok(r#"{"ops":[]}"#.into()));
        assert_eq!(h.view().phase, ListPhase::Updated);
    }

    #[test]
    fn immediate_stop_after_reapproval_never_sends_speech_from_while_processing_was_off() {
        let mut h = Harness::new();
        h.until(10_000);
        h.engine.revoke_processing();
        h.say(LineOrigin::Application, Some(0), "Private garden order.");
        let review = h
            .engine
            .review_processing(ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        h.engine.approve_processing(review).unwrap();
        // No tick or other engine change between granting permission and Stop.
        h.engine.begin_live_stop();
        assert_eq!(h.engine.live_list_pending_input(), None);
    }

    #[test]
    fn reapproval_keeps_only_new_same_tick_speech_in_the_next_update() {
        let mut h = Harness::new();
        h.until(10_000);
        h.engine.revoke_processing();
        h.say_now(LineOrigin::Application, Some(0), "Private garden order.");
        let review = h
            .engine
            .review_processing(ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        h.engine.approve_processing(review).unwrap();
        let fresh = h.say_now(LineOrigin::Application, Some(0), "Plan the garden fair.");
        h.until(70_000);
        assert_eq!(
            h.sent()["events"],
            serde_json::json!([{
                "id": fresh, "speaker": "Speaker", "text": "Plan the garden fair."
            }])
        );
    }

    #[test]
    fn stop_sends_one_closing_request_and_the_kept_meeting_holds_the_list() {
        let mut h = Harness::new();
        let line = h.say(
            LineOrigin::Application,
            Some(0),
            "I will confirm the fair for the ninth.",
        );
        h.until(20_000);
        h.engine.begin_live_stop();
        let sent = h.sent();
        assert_eq!(sent["closing"], true);
        assert!(!h.engine.has_processing_permission());
        let session = h.engine.session();
        // The worker is still waiting while capture drains and the session ends.
        h.engine.poll_live_list();
        assert!(h.engine.finish_live_stop(session));
        h.engine.poll_live_list();
        assert!(h.engine.live_list_pending_input().is_some());
        let ops = serde_json::json!({"ops": [{
            "op": "add", "id": null, "into": null, "section": "action",
            "text": "Confirm the fair for the ninth", "ownerName": null, "ownerSpeakerOf": null,
            "due": null, "reason": null, "sourceIds": [line]
        }]});
        h.answer(Ok(ops.to_string()));
        assert_eq!(h.view().phase, ListPhase::Ended);
        let kept = h.engine.keepable_meeting(false).unwrap();
        let list = kept.live_list.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].text, "Confirm the fair for the ninth");
        assert_eq!(list[0].sources_at_ms, [kept.transcript[0].at_ms]);
        // A new session starts with an empty list.
        h.engine.start().unwrap();
        assert!(h
            .engine
            .state
            .live_list
            .as_ref()
            .is_none_or(|view| view.items.is_empty()));
    }

    /// A fictional history folder of its own, removed afterwards.
    struct History(std::path::PathBuf);
    impl History {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "talkqte-list-history-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
        fn store(&self) -> crate::meeting_history::Store {
            crate::meeting_history::Store::open(Some(self.0.clone()), false)
        }
        fn recovery_text(&self) -> String {
            std::fs::read_to_string(self.0.join("recovery.json")).unwrap()
        }
    }
    impl Drop for History {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn recovery_of(engine: &Engine) -> crate::meeting_history::Recovery {
        crate::meeting_history::Recovery {
            title: None,
            kept_id: None,
            content: engine.meeting_so_far(false).unwrap(),
            recording: None,
        }
    }

    #[test]
    fn the_list_reaches_the_recovery_file_and_kept_meeting_and_goes_with_them() {
        let history = History::new("on");
        let store = history.store();
        let mut h = Harness::new();
        let line = h.say(
            LineOrigin::Application,
            Some(0),
            "I will book the fictional village hall.",
        );
        h.until(60_000);
        h.sent();
        h.answer(Ok(serde_json::json!({"ops": [action(
            "Book the fictional village hall", &[&line], None, None
        )]})
        .to_string()));
        // While the session runs, the recovery file holds the list so far.
        store.write_recovery(&recovery_of(&h.engine)).unwrap();
        assert!(history
            .recovery_text()
            .contains("Book the fictional village hall"));
        h.say(LineOrigin::Application, Some(0), "Thanks, that is all.");
        h.engine.begin_live_stop();
        assert_eq!(h.sent()["closing"], true);
        let session = h.engine.session();
        assert!(h.engine.finish_live_stop(session));
        h.answer(Ok(r#"{"ops":[]}"#.into()));
        let kept = store
            .keep(
                "Fictional hall booking",
                h.engine.keepable_meeting(false).unwrap(),
            )
            .unwrap();
        store.clear_recovery();
        assert!(store.read_recovery().is_none());
        let meeting = store.open_meeting(&kept.id).unwrap();
        assert_eq!(
            meeting.content.live_list.as_ref().unwrap()[0].text,
            "Book the fictional village hall"
        );
        // Never in the Markdown export.
        assert!(!meeting.markdown().contains("Book the fictional"));
        store.delete(&kept.id).unwrap();
        assert!(!history.0.join(&kept.id).exists());
    }

    #[test]
    fn with_the_list_off_nothing_of_it_is_sent_recovered_or_kept() {
        let history = History::new("off");
        let store = history.store();
        // Turned off for the session before anything was said.
        let mut h = Harness::new();
        h.engine.set_live_list_off(true).unwrap();
        h.say(
            LineOrigin::Application,
            Some(0),
            "I will book the fictional village hall.",
        );
        h.until(70_000);
        store.write_recovery(&recovery_of(&h.engine)).unwrap();
        assert!(!history.recovery_text().contains("liveList"));
        h.engine.begin_live_stop();
        let session = h.engine.session();
        assert!(h.engine.finish_live_stop(session));
        assert!(h.inputs.try_recv().is_err());
        let kept = h.engine.keepable_meeting(false).unwrap();
        assert_eq!(kept.live_list, None);
        assert!(!serde_json::to_string(&kept).unwrap().contains("liveList"));

        // Off in Settings: the session has no list at all.
        let mut engine = Engine::live();
        engine.start().unwrap();
        engine.advance(2_000);
        engine
            .ingest(
                engine.session(),
                Segment {
                    end_ms: None,
                    id: "plain".into(),
                    at_ms: 1_000,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: "I will book the fictional village hall.".into(),
                },
            )
            .unwrap();
        assert!(!engine.has_live_list());
        store.write_recovery(&recovery_of(&engine)).unwrap();
        assert!(!history.recovery_text().contains("liveList"));
        engine.end();
        assert_eq!(engine.keepable_meeting(false).unwrap().live_list, None);
    }

    /// A cue evaluator that shows one cue on demand while staying quiet otherwise.
    struct CueTrigger {
        armed: std::sync::Arc<AtomicBool>,
    }
    impl Evaluator for CueTrigger {
        fn evaluate(&mut self, request: &Request, _: &Cancellation) -> Result<String, Failure> {
            let id = request
                .sources()
                .last()
                .map(|s| s.id.clone())
                .unwrap_or_default();
            if self.armed.swap(false, std::sync::atomic::Ordering::AcqRel) {
                Ok(serde_json::json!({
                    "action": "show",
                    "cue": "Who owns the fictional checklist?",
                    "sourceIds": [id],
                })
                .to_string())
            } else {
                Ok(serde_json::json!({
                    "action": "quiet",
                    "cue": null,
                    "sourceIds": [id],
                })
                .to_string())
            }
        }
    }

    fn wait_for_cue(engine: &mut Engine) {
        let until = Instant::now() + Duration::from_secs(2);
        while engine.state.cue.is_none() {
            assert!(Instant::now() < until, "expected cue evaluator to emit cue");
            std::thread::sleep(Duration::from_millis(5));
            engine.advance(100);
        }
    }

    fn topic_op(text: &str, sources: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "op": "add", "id": null, "into": null, "section": "topic", "text": text,
            "ownerName": null, "ownerSpeakerOf": null, "due": null,
            "reason": null, "sourceIds": sources
        })
    }

    fn section_op(section: &str, text: &str, sources: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "op": "add", "id": null, "into": null, "section": section, "text": text,
            "ownerName": null, "ownerSpeakerOf": null, "due": null,
            "reason": null, "sourceIds": sources
        })
    }

    #[test]
    fn shipped_default_on_live_list_emits_only_topics_across_view_peek_recovery_kept_export_and_ask(
    ) {
        let (inputs_tx, inputs) = mpsc::channel();
        let (replies, replies_rx) = mpsc::channel();
        let worker = Worker::start(Quiet, Duration::from_secs(5)).unwrap();
        let list = ListWorker::start(
            Scripted {
                inputs: inputs_tx,
                replies: replies_rx,
            },
            Duration::from_secs(5),
        )
        .unwrap();
        let mut engine =
            Engine::live_with_evaluator(worker, processor()).with_shipped_live_list(list);
        engine.set_user_name(Some("Mara".into())).unwrap();
        engine.start().unwrap();
        engine.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
        let review = engine
            .review_processing(ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        engine.approve_processing(review).unwrap();
        let mut h = Harness {
            engine,
            inputs,
            replies,
            next: 0,
        };

        let line = h.say(
            LineOrigin::Application,
            Some(0),
            "We are planning the fictional autumn schedule.",
        );
        h.until(60_000);
        let _ = h.sent();
        // Model returns all four sections; shipped defaults must keep only topics.
        h.answer(Ok(serde_json::json!({"ops": [
            section_op("decision", "Fictional held decision marker", &[&line]),
            section_op("action", "Fictional held action marker", &[&line]),
            section_op("question", "Fictional held question marker?", &[&line]),
            topic_op("Fictional unique topic marker", &[&line]),
        ]})
        .to_string()));

        assert_eq!(h.view().sections, vec![Section::Topic]);
        assert_eq!(h.view().items.len(), 1);
        assert_eq!(h.view().items[0].section, Section::Topic);
        assert_eq!(h.view().items[0].text, "Fictional unique topic marker");

        // Dock peek exposes only the shipped topic.
        h.engine.set_companion_list_peek(true, false).unwrap();
        let peek = h.engine.cue_snapshot().list_peek.unwrap();
        assert_eq!(peek.sections, vec![Section::Topic]);
        assert_eq!(peek.items.len(), 1);
        assert_eq!(peek.items[0].section, Section::Topic);
        assert_eq!(peek.items[0].text, "Fictional unique topic marker");

        // Current-session Ask request body must exclude the live-list topic text.
        let scope = h.engine.question_scope().unwrap();
        let target = crate::llm_provider::resolved_cue_model();
        let prepared = h
            .engine
            .meeting_qa
            .begin(&scope.ticket, "What topics were discussed?", &target)
            .unwrap();
        let ask_body = prepared.body().to_string();
        assert!(ask_body.contains("fictional autumn schedule"));
        assert!(!ask_body.contains("Fictional unique topic marker"));
        assert!(!ask_body.contains("Fictional held"));
        assert!(!ask_body.contains("liveList"));

        // Recovery file and kept meeting preserve only the topic, never held sections.
        let history = History::new("shipped-topics-only");
        let store = history.store();
        store.write_recovery(&recovery_of(&h.engine)).unwrap();
        let recovery_text = history.recovery_text();
        assert!(recovery_text.contains("Fictional unique topic marker"));
        assert!(!recovery_text.contains("Fictional held"));

        h.engine.begin_live_stop();
        let session = h.engine.session();
        assert!(h.engine.finish_live_stop(session));
        // Ended-session Markdown export excludes live-list items too.
        let ended_md = h.engine.markdown();
        assert!(!ended_md.contains("Fictional unique topic marker"));
        assert!(!ended_md.contains("Fictional held"));

        let kept = store
            .keep(
                "Fictional autumn planning",
                h.engine.keepable_meeting(false).unwrap(),
            )
            .unwrap();
        let opened = store.open_meeting(&kept.id).unwrap();
        let saved_list = opened.content.live_list.as_ref().unwrap();
        assert_eq!(saved_list.len(), 1);
        assert_eq!(saved_list[0].section, Section::Topic);
        assert_eq!(saved_list[0].text, "Fictional unique topic marker");
        assert!(!opened.markdown().contains("Fictional unique topic marker"));
    }

    #[test]
    fn turning_live_list_off_mid_session_cancels_inflight_request_keeps_cues_and_transcription_running_and_resumes_cleanly(
    ) {
        let armed = std::sync::Arc::new(AtomicBool::new(false));
        let (inputs_tx, inputs) = mpsc::channel();
        let (replies, replies_rx) = mpsc::channel();
        let worker = Worker::start(
            CueTrigger {
                armed: armed.clone(),
            },
            Duration::from_secs(5),
        )
        .unwrap();
        let list = ListWorker::start(
            Scripted {
                inputs: inputs_tx,
                replies: replies_rx,
            },
            Duration::from_secs(5),
        )
        .unwrap();
        let mut engine =
            Engine::live_with_evaluator(worker, processor()).with_shipped_live_list(list);
        engine.set_user_name(Some("Mara".into())).unwrap();
        engine.start().unwrap();
        engine.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
        let review = engine
            .review_processing(ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        engine.approve_processing(review).unwrap();
        let mut h = Harness {
            engine,
            inputs,
            replies,
            next: 0,
        };

        // Minute 1: live list produces an initial topic.
        let line1 = h.say(
            LineOrigin::Application,
            Some(0),
            "Let us check the fictional orchard irrigation plan.",
        );
        h.until(60_000);
        let _ = h.sent();
        h.answer(Ok(serde_json::json!({"ops": [
            topic_op("Orchard irrigation plan", &[&line1]),
        ]})
        .to_string()));
        assert_eq!(h.view().phase, ListPhase::Updated);
        assert_eq!(h.view().items.len(), 1);

        // Minute 2: start a live-list request and queue a reply on the worker channel,
        // then turn the live list off before polling so the in-flight reply must be cancelled.
        let line2 = h.say(
            LineOrigin::Application,
            Some(0),
            "Next we have fictional greenhouse shelving.",
        );
        h.until(125_000);
        let _ = h.sent();
        assert!(h.engine.live_list_pending_input().is_some());
        h.replies
            .send(Ok(serde_json::json!({"ops": [
                topic_op("Late topic after off", &[&line2]),
            ]})
            .to_string()))
            .unwrap();
        // Give the worker thread a moment to push the reply into the channel.
        std::thread::sleep(Duration::from_millis(20));

        h.engine.set_live_list_off(true).unwrap();
        assert_eq!(h.view().phase, ListPhase::Off);
        assert_eq!(dock(&h)["listState"], "off");
        assert!(h.engine.live_list_pending_input().is_none());
        // The cancelled in-flight reply was not applied; the earlier topic stays.
        assert_eq!(h.view().items.len(), 1);
        assert_eq!(h.view().items[0].text, "Orchard irrigation plan");

        // While live list is off, transcription and cues continue uninterrupted.
        let transcript_before = h.engine.state.transcript.len();
        armed.store(true, std::sync::atomic::Ordering::Release);
        h.say(
            LineOrigin::Application,
            Some(0),
            "Said while live list is off: who handles the checklist?",
        );
        assert_eq!(h.engine.state.transcript.len(), transcript_before + 1);
        wait_for_cue(&mut h.engine);
        assert_eq!(
            h.engine.state.cue.as_ref().unwrap().question,
            "Who owns the fictional checklist?"
        );
        // No live-list requests are sent even after another minute elapses.
        h.until(200_000);
        assert!(h.inputs.try_recv().is_err());

        // Turning live list back on resumes cleanly without sending speech from while off.
        h.engine.set_live_list_off(false).unwrap();
        assert_eq!(h.view().phase, ListPhase::Updated);
        assert_eq!(dock(&h)["listState"], "on");
        let line4 = h.say(
            LineOrigin::Application,
            Some(0),
            "Back on: let us review fictional autumn seed packets.",
        );
        h.until(270_000);
        let resumed_req = h.sent().to_string();
        assert!(resumed_req.contains("fictional autumn seed packets"));
        assert!(!resumed_req.contains("Said while live list is off"));
        h.answer(Ok(serde_json::json!({"ops": [
            topic_op("Autumn seed packets", &[&line4]),
        ]})
        .to_string()));
        assert_eq!(h.view().items.len(), 2);
        assert_eq!(h.view().items[1].text, "Autumn seed packets");
    }

    #[test]
    fn live_list_timeout_malformed_json_and_failure_never_stop_transcription_or_cues() {
        /// A list evaluator that simulates a timeout on call 1, malformed JSON on
        /// call 2, and a provider error on call 3.
        struct FaultyList {
            inputs: mpsc::Sender<String>,
            calls: usize,
        }
        impl ListEvaluator for FaultyList {
            fn evaluate(
                &mut self,
                input: &str,
                deadline: Instant,
                cancelled: &AtomicBool,
            ) -> Result<String, Failure> {
                self.calls += 1;
                let _ = self.inputs.send(input.into());
                match self.calls {
                    1 => {
                        // Block until the worker deadline expires so ListWorker::poll
                        // triggers Failure::Expired.
                        while Instant::now() < deadline + Duration::from_millis(25)
                            && !cancelled.load(std::sync::atomic::Ordering::Acquire)
                        {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(Failure::Expired)
                    }
                    2 => Ok("{malformed json without closing brace".into()),
                    _ => Err(Failure::Unreachable),
                }
            }
        }

        let armed = std::sync::Arc::new(AtomicBool::new(false));
        let (inputs_tx, inputs) = mpsc::channel();
        let worker = Worker::start(
            CueTrigger {
                armed: armed.clone(),
            },
            Duration::from_secs(5),
        )
        .unwrap();
        let list = ListWorker::start(
            FaultyList {
                inputs: inputs_tx,
                calls: 0,
            },
            Duration::from_millis(40),
        )
        .unwrap();
        let mut engine =
            Engine::live_with_evaluator(worker, processor()).with_shipped_live_list(list);
        engine.set_user_name(Some("Mara".into())).unwrap();
        engine.start().unwrap();
        engine.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
        let review = engine
            .review_processing(ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        engine.approve_processing(review).unwrap();
        let (dummy_tx, _) = mpsc::channel();
        let mut h = Harness {
            engine,
            inputs,
            replies: dummy_tx,
            next: 0,
        };

        let settle = |h: &mut Harness| {
            let until = Instant::now() + Duration::from_secs(2);
            while h.engine.live_list_pending_input().is_some() {
                assert!(Instant::now() < until, "live list request did not settle");
                std::thread::sleep(Duration::from_millis(5));
                h.engine.poll_live_list();
            }
        };

        // Failure 1: worker timeout -> Skipped.
        h.say(
            LineOrigin::Application,
            Some(0),
            "First fictional line before timeout.",
        );
        h.until(60_000);
        let _ = h.sent();
        settle(&mut h);
        assert_eq!(h.view().phase, ListPhase::Skipped);
        assert_eq!(h.engine.state.status, Status::Running);

        // Failure 2: malformed JSON reply -> Skipped.
        h.say(
            LineOrigin::Application,
            Some(0),
            "Second fictional line before malformed reply.",
        );
        h.until(125_000);
        let _ = h.sent();
        settle(&mut h);
        assert_eq!(h.view().phase, ListPhase::Skipped);
        assert_eq!(h.engine.state.status, Status::Running);

        // Failure 3: provider error -> Stopped after 3 consecutive skips.
        h.say(
            LineOrigin::Application,
            Some(0),
            "Third fictional line before provider failure.",
        );
        h.until(190_000);
        let _ = h.sent();
        settle(&mut h);
        assert_eq!(h.view().phase, ListPhase::Stopped);
        assert_eq!(
            h.view().stop_reason,
            Some("the provider did not answer three times.")
        );

        // Transcription and cues must continue running uninterrupted.
        assert_eq!(h.engine.state.status, Status::Running);
        assert!(h.engine.has_processing_permission());
        assert!(!matches!(
            h.engine.evaluation_status(),
            Some(EvaluationStatus::Unavailable(_))
        ));
        let transcript_before = h.engine.state.transcript.len();
        armed.store(true, std::sync::atomic::Ordering::Release);
        h.say(
            LineOrigin::Application,
            Some(0),
            "Transcript continues after live list stopped: who owns the checklist?",
        );
        assert_eq!(h.engine.state.transcript.len(), transcript_before + 1);
        wait_for_cue(&mut h.engine);
        assert_eq!(
            h.engine.state.cue.as_ref().unwrap().question,
            "Who owns the fictional checklist?"
        );
    }

    /// A quiet cue model that hands the test each request's prompt input.
    struct Recording(mpsc::Sender<String>);
    impl Evaluator for Recording {
        fn evaluate(&mut self, request: &Request, c: &Cancellation) -> Result<String, Failure> {
            let _ = self.0.send(request.prompt_input()?);
            Quiet.evaluate(request, c)
        }
    }

    #[test]
    fn a_google_calendar_title_and_its_attendees_reach_neither_the_cue_nor_the_list_request() {
        use crate::speaker_name_suggestions::attendees::{
            clean_name, email_domain, Attendee, Roster,
        };
        let (cue_tx, cue_inputs) = mpsc::channel();
        let (inputs_tx, inputs) = mpsc::channel();
        let (replies, replies_rx) = mpsc::channel();
        let worker = Worker::start(Recording(cue_tx), Duration::from_secs(5)).unwrap();
        let list = ListWorker::start(
            Scripted {
                inputs: inputs_tx,
                replies: replies_rx,
            },
            Duration::from_secs(5),
        )
        .unwrap();
        let mut engine = Engine::live_with_evaluator(worker, processor()).with_live_list(list);
        engine.set_user_name(Some("Mara".into())).unwrap();
        // A session prepared from a fictional Google Calendar event.
        engine.set_meeting_title(Some("Fictional Quarterly Orchard Review".into()));
        engine.start().unwrap();
        engine.set_speaker_attendees(Some(Roster::classify(
            Some("northwind.example"),
            vec![Attendee {
                name: clean_name("Cleo Ruiz"),
                domain: email_domain("cleo.ruiz@contoso.example"),
                is_self: false,
            }],
        )));
        engine.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
        let review = engine
            .review_processing(ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        engine.approve_processing(review).unwrap();
        let mut h = Harness {
            engine,
            inputs,
            replies,
            next: 0,
        };
        h.say(
            LineOrigin::Application,
            Some(0),
            "Could we move the cider tasting to the second week?",
        );
        h.until(60_000);

        let cue = cue_inputs
            .recv_timeout(Duration::from_secs(2))
            .expect("a cue request");
        assert!(
            cue.contains("cider tasting"),
            "the cue request carries the line"
        );
        let list = h.sent().to_string();
        for sent in [&cue, &list] {
            for absent in [
                "Quarterly Orchard Review",
                "Cleo Ruiz",
                "Cleo",
                "contoso.example",
                "northwind.example",
            ] {
                assert!(!sent.contains(absent), "`{absent}` left the Mac");
            }
        }
    }
}
