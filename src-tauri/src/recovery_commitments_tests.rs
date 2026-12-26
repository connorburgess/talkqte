//! A resumed call and the confirmed commitments of the saved meeting it
//! continues. The saved meeting is their only holder: the session's working
//! copy, and so `meetings/recovery.json`, has none of them, an update or a
//! Keep of the recovery copy leaves the saved list as it is, and a recovery
//! copy kept as a separate meeting brings none along. A recovery file from a
//! build that did copy them is still read, and answered the same way.
//!
//! Every test runs a fictional call through the code the app runs: the start
//! of a resumed session, the checkpoint that writes the recovery file, Stop,
//! the offer at the next launch and its answer.
use super::*;
use crate::{
    engine::{Engine, LineOrigin, Segment, SessionSources},
    meeting_history::{
        CommitmentCorrection, CommitmentSourceRef, CommitmentStatus, ConfirmedCommitment,
    },
    recording_lifecycle, Runtime,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

const NOTES: &str = "### Action items\n\n- Send the deposit back.\n- Book the final inspection.\n";
const OWNER: &str = "Fictional Marisol Okafor";
const DUE: &str = "before the fictional harvest fair";
const WORDING: &str = "Return the Larch Lane deposit in full";

/// A fictional data folder, shaped like the app's own: `meetings/` beside
/// the deletion record.
struct DataFolder(PathBuf);

impl DataFolder {
    fn new(name: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "talkqte-fictional-recovery-commitments-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn meetings(&self) -> PathBuf {
        self.0.join("meetings")
    }

    fn recovery_file(&self) -> PathBuf {
        self.meetings().join("recovery.json")
    }

    /// Every file under the data folder, with its text.
    fn files(&self) -> Vec<(PathBuf, String)> {
        let mut found = Vec::new();
        let mut folders = vec![self.0.clone()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
                    found.push((path, text));
                }
            }
        }
        found
    }
}

impl Drop for DataFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn say(engine: &mut Engine, id: &str, text: &str) {
    let session = engine.session();
    engine.advance(2_000);
    engine
        .ingest_from(
            session,
            LineOrigin::Microphone,
            Segment {
                end_ms: None,
                id: id.into(),
                at_ms: 1_000,
                speaker: "You".into(),
                speaker_id: None,
                text: text.into(),
            },
        )
        .unwrap();
}

fn action(line_number: usize, text: &str) -> (Vec<CommitmentSourceRef>, String) {
    let source = CommitmentSourceRef::Note {
        line_number,
        section_heading: "Action items".into(),
        line_text: format!("- {text}"),
    };
    (vec![source], text.into())
}

/// A saved fictional meeting with one confirmed commitment, resumed in a
/// session that is running and has heard one more line.
struct ResumedCall {
    data: DataFolder,
    store: Store,
    state: AppState,
    keeping: Keeping,
    id: String,
    confirmed: CommitmentRecord,
}

impl ResumedCall {
    fn new(name: &str) -> Self {
        let data = DataFolder::new(name);
        let store = Store::open(Some(data.meetings()), false);
        let mut first = Engine::live();
        first.start().unwrap();
        first.set_sources(SessionSources::system_audio());
        first.set_meeting_title(Some("Larch Lane move-out call".into()));
        say(&mut first, "fictional-first", "We spoke about the deposit.");
        first.end();
        let mut content = first.keepable_meeting(false).unwrap();
        content.meeting_notes = Some(NOTES.into());
        let id = store.keep("Larch Lane move-out call", content).unwrap().id;
        let (sources, quoted_text) = action(3, "Send the deposit back.");
        let confirmed = store
            .confirm_commitment(ConfirmCommitmentInput {
                meeting_id: id.clone(),
                meeting_revision: store.open_meeting(&id).unwrap().revision,
                notes_revision: 1,
                sources,
                quoted_text,
                correction: CommitmentCorrection {
                    owner: Some(OWNER.into()),
                    due: Some(DUE.into()),
                    text: Some(WORDING.into()),
                },
            })
            .unwrap();
        // Resume this meeting, as a start does: from the meeting as saved.
        let saved = store.open_meeting(&id).unwrap().content;
        let point = first
            .resume_point(Some((id.clone(), saved)), false)
            .unwrap();
        let mut next = crate::carry_over(&first, Engine::live());
        next.start().unwrap();
        next.continue_meeting(point);
        next.set_sources(SessionSources::system_audio());
        say(&mut next, "fictional-second", "The keys go back on Friday.");
        store.begin_capture(&next);
        Self {
            data,
            store,
            state: AppState(Mutex::new(Runtime {
                engine: next,
                ..Runtime::default()
            })),
            keeping: Keeping::default(),
            id,
            confirmed,
        }
    }

    /// The periodic write of the recovery file, and the file it wrote.
    fn checkpoint(&self) -> String {
        let mut checkpoints = RecoveryCheckpoints::default();
        checkpoint_live_session(
            &self.store,
            &self.state,
            &self.keeping,
            AfterSessionKeep::Auto,
            &mut checkpoints,
        );
        fs::read_to_string(self.data.recovery_file()).expect("the recovery file")
    }

    /// Stop, which updates the saved meeting.
    fn stop(&self) -> StopOutcome {
        let session = {
            let mut runtime = self.state.0.lock().unwrap();
            runtime.engine.end();
            runtime.engine.history_session()
        };
        handle_live_session_ended(
            &self.store,
            AfterSessionKeep::Auto,
            &self.state,
            &self.keeping,
            &crate::saved_meeting_notes::SavedNotes::default(),
            &Mutex::new(recording_lifecycle::State::default()),
            session,
            false,
        )
    }

    /// The app is gone without a Stop. The next launch offers the copy.
    fn crash(self) -> Launched {
        let Self { data, id, .. } = self;
        Launched::new(data, id)
    }

    /// As `crash`, and the saved meeting's file is damaged by the next
    /// launch: the copy outlasts its meeting, and Keep makes a separate one.
    fn crash_with_a_damaged_saved_file(self) -> Launched {
        let Self { data, id, .. } = self;
        fs::write(data.meetings().join(&id).join("meeting.json"), b"{").unwrap();
        Launched::new(data, id)
    }
}

/// The next launch, with its recovery offer on screen.
struct Launched {
    data: DataFolder,
    store: Store,
    state: AppState,
    keeping: Keeping,
    id: String,
}

impl Launched {
    fn new(data: DataFolder, id: String) -> Self {
        let store = Store::open(Some(data.meetings()), false);
        let keeping = keeping_at_launch(&store, AfterSessionKeep::Auto);
        Self {
            data,
            store,
            state: AppState(Mutex::new(Runtime::default())),
            keeping,
            id,
        }
    }

    /// The deletion record cannot be read, so the app cannot tell whether
    /// the copy's meeting was deleted: after its warning, Keep makes a
    /// separate meeting.
    fn with_unreadable_deletion_record(self) -> Self {
        let record = self.data.0.join("meetings.deletions");
        fs::create_dir_all(&record).unwrap();
        fs::write(record.join("ids.json"), b"{").unwrap();
        self
    }

    /// Keep, answered as the notebook's command answers it.
    fn keep(&self) -> Summary {
        let offer = self.keeping.0.lock().unwrap().take_offer(0).unwrap();
        let warned = self.store.uncertain_recovery(&offer);
        decide_recovery_in(
            &self.store,
            &self.state,
            &self.keeping,
            0,
            &offer,
            true,
            warned,
        )
        .unwrap()
        .expect("a kept meeting")
    }
}

/// The saved meeting's list of commitments, as its file holds it.
fn saved_list(store: &Store, id: &str) -> String {
    serde_json::to_string(&store.open_meeting(id).unwrap().content.commitments).unwrap()
}

fn listed(store: &Store) -> Vec<CommitmentRecord> {
    store.list_commitments(None).unwrap().commitments
}

/// What a commitment would leave in a copy of its meeting. Its quote is
/// also a line of the meeting notes, which a recovery copy does hold, so
/// the quote is looked for under the name a commitment stores it by.
fn commitment_text(confirmed: &CommitmentRecord) -> [String; 6] {
    [
        "\"commitments\"".into(),
        "\"quotedText\"".into(),
        confirmed.id.action_id.clone(),
        OWNER.into(),
        DUE.into(),
        WORDING.into(),
    ]
}

fn assert_holds_no_commitment(what: &str, text: &str, confirmed: &CommitmentRecord) {
    for part in commitment_text(confirmed) {
        assert!(!text.contains(&part), "{what} holds {part}");
    }
}

/// The recovery file as a build that copied the saved commitments into it
/// wrote it: the file written now, with the saved list under `content`.
fn write_as_an_earlier_build(path: &Path, commitments: &[ConfirmedCommitment]) {
    let mut file: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    file["content"]["commitments"] = serde_json::to_value(commitments).unwrap();
    fs::write(path, serde_json::to_vec(&file).unwrap()).unwrap();
}

#[test]
fn a_resumed_calls_recovery_file_holds_nothing_of_a_confirmed_commitment() {
    let call = ResumedCall::new("file");
    let file = call.checkpoint();
    assert!(file.contains("The keys go back on Friday."), "the new part");
    assert!(file.contains("We spoke about the deposit."), "the earlier");
    assert_holds_no_commitment("the recovery file", &file, &call.confirmed);
    let runtime = call.state.0.lock().unwrap();
    let working = runtime.engine.meeting_so_far(false).unwrap();
    assert!(working.commitments.is_empty(), "the working copy");
}

#[test]
fn stop_and_keep_leave_the_saved_list_as_it_was() {
    // Stop updates the saved meeting with the resumed part.
    let call = ResumedCall::new("stop");
    let before = saved_list(&call.store, &call.id);
    assert!(before.contains(OWNER) && before.contains(WORDING));
    call.checkpoint();
    assert_eq!(call.stop(), StopOutcome::Kept);
    let saved = call.store.open_meeting(&call.id).unwrap();
    assert_eq!(saved.content.transcript.len(), 2, "the part was added");
    assert_eq!(saved_list(&call.store, &call.id), before);
    assert!(!call.data.recovery_file().exists());

    // Keep of the copy a crash left adds the part to the same meeting.
    let call = ResumedCall::new("keep");
    let before = saved_list(&call.store, &call.id);
    call.checkpoint();
    let launched = call.crash();
    let kept = launched.keep();
    assert_eq!(kept.id, launched.id);
    let saved = launched.store.open_meeting(&launched.id).unwrap();
    assert_eq!(saved.content.transcript.len(), 2, "the part was added");
    assert_eq!(saved_list(&launched.store, &launched.id), before);
    let all = listed(&launched.store);
    assert_eq!(all.len(), 1);
    assert_eq!(launched.store.list(None).open_commitments, 1);
    assert!(!all[0].needs_reconfirmation);
}

#[test]
fn a_recovery_kept_as_a_separate_meeting_has_no_commitments() {
    let call = ResumedCall::new("separate");
    let before = saved_list(&call.store, &call.id);
    let confirmed = call.confirmed.clone();
    call.checkpoint();
    let launched = call.crash().with_unreadable_deletion_record();
    let kept = launched.keep();
    assert_ne!(kept.id, launched.id, "a separate meeting");
    let separate = launched.store.open_meeting(&kept.id).unwrap();
    assert_eq!(separate.content.transcript.len(), 2);
    assert!(separate.content.commitments.is_empty());
    assert_eq!(saved_list(&launched.store, &launched.id), before);
    // Commitments shows the one commitment once, under the saved meeting.
    let all = listed(&launched.store);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].id, confirmed.id);
    assert_eq!(launched.store.list(None).open_commitments, 1);
    for (path, text) in launched.data.files() {
        if !path.starts_with(launched.data.meetings().join(&launched.id)) {
            assert_holds_no_commitment(&path.display().to_string(), &text, &confirmed);
        }
    }
}

#[test]
fn a_recovery_that_outlasts_a_damaged_saved_meeting_brings_no_commitments() {
    for earlier_build in [false, true] {
        let call = ResumedCall::new("damaged");
        let confirmed = call.confirmed.clone();
        call.checkpoint();
        if earlier_build {
            let held = call.store.open_meeting(&call.id).unwrap().content;
            write_as_an_earlier_build(&call.data.recovery_file(), &held.commitments);
        }
        let launched = call.crash_with_a_damaged_saved_file();
        let offer = launched.keeping.0.lock().unwrap().recovery.clone();
        let offer = offer.expect("the copy is offered");
        assert!(launched.store.outlasts_its_meeting(&offer));
        let kept = launched.keep();
        assert_ne!(kept.id, launched.id, "a separate meeting");
        let separate = launched.store.open_meeting(&kept.id).unwrap();
        assert_eq!(separate.content.transcript.len(), 2);
        assert!(
            separate.content.commitments.is_empty(),
            "earlier build: {earlier_build}"
        );
        // Nothing is listed or counted as open under the new meeting.
        let all = listed(&launched.store);
        assert!(all.is_empty(), "earlier build: {earlier_build}, {all:?}");
        assert_eq!(launched.store.list(None).open_commitments, 0);
        // The damaged file is left as it was.
        let damaged = launched.data.meetings().join(&launched.id);
        assert_eq!(fs::read(damaged.join("meeting.json")).unwrap(), b"{");
        for (path, text) in launched.data.files() {
            assert_holds_no_commitment(&path.display().to_string(), &text, &confirmed);
        }
    }
}

#[test]
fn a_recovery_file_from_an_earlier_build_is_answered_without_its_commitments() {
    for separate in [false, true] {
        let call = ResumedCall::new("earlier-build");
        let before = saved_list(&call.store, &call.id);
        let confirmed = call.confirmed.clone();
        call.checkpoint();
        let held = call.store.open_meeting(&call.id).unwrap().content;
        write_as_an_earlier_build(&call.data.recovery_file(), &held.commitments);
        let file = fs::read_to_string(call.data.recovery_file()).unwrap();
        assert!(file.contains(OWNER) && file.contains(&confirmed.id.action_id));
        // The person changes the commitment after that file was written.
        let launched = call.crash();
        let revision = launched.store.open_meeting(&launched.id).unwrap().revision;
        launched
            .store
            .update_commitment(UpdateCommitmentInput {
                id: confirmed.id.clone(),
                meeting_revision: revision,
                correction: None,
                status: Some(CommitmentStatus::Closed),
            })
            .unwrap();
        let closed = saved_list(&launched.store, &launched.id);
        assert_ne!(closed, before);
        let launched = if separate {
            launched.with_unreadable_deletion_record()
        } else {
            launched
        };
        // It is read: the offer is there, with both parts.
        let offer = launched.keeping.0.lock().unwrap().recovery.clone();
        let offer = offer.expect("the earlier build's copy is offered");
        assert_eq!(offer.content.transcript.len(), 2);
        assert!(offer.content.commitments.is_empty());
        let kept = launched.keep();
        assert_eq!(kept.id != launched.id, separate);
        let other = launched.store.open_meeting(&kept.id).unwrap();
        assert_eq!(other.content.transcript.len(), 2);
        assert_eq!(saved_list(&launched.store, &launched.id), closed);
        let all = listed(&launched.store);
        assert_eq!(all.len(), 1, "separate: {separate}, {all:?}");
        assert_eq!(all[0].id, confirmed.id);
        assert_eq!(all[0].status, CommitmentStatus::Closed);
        // Answered, the earlier build's copy is gone from the disk.
        for (path, text) in launched.data.files() {
            if !path.starts_with(launched.data.meetings().join(&launched.id)) {
                assert_holds_no_commitment(&path.display().to_string(), &text, &confirmed);
            }
        }
    }
}

#[test]
fn commitments_made_during_and_after_a_resumed_call_are_kept_as_before() {
    let call = ResumedCall::new("during");
    call.checkpoint();
    // During the call, in Meetings: a second commitment, and the first closed.
    let revision = call.store.open_meeting(&call.id).unwrap().revision;
    let (sources, quoted_text) = action(4, "Book the final inspection.");
    let second = call
        .store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: call.id.clone(),
            meeting_revision: revision,
            notes_revision: 1,
            sources,
            quoted_text,
            correction: CommitmentCorrection::default(),
        })
        .unwrap();
    let revision = call.store.open_meeting(&call.id).unwrap().revision;
    call.store
        .update_commitment(UpdateCommitmentInput {
            id: call.confirmed.id.clone(),
            meeting_revision: revision,
            correction: None,
            status: Some(CommitmentStatus::Closed),
        })
        .unwrap();
    let during = saved_list(&call.store, &call.id);
    let file = call.checkpoint();
    assert_holds_no_commitment("the recovery file", &file, &second);
    assert_eq!(call.stop(), StopOutcome::Kept);
    assert_eq!(saved_list(&call.store, &call.id), during);
    let all = listed(&call.store);
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|record| !record.needs_reconfirmation));
    assert_eq!(call.store.list(None).open_commitments, 1);

    // After the call: the first is opened again and the second removed.
    let revision = call.store.open_meeting(&call.id).unwrap().revision;
    call.store
        .update_commitment(UpdateCommitmentInput {
            id: call.confirmed.id.clone(),
            meeting_revision: revision,
            correction: None,
            status: Some(CommitmentStatus::Open),
        })
        .unwrap();
    let revision = call.store.open_meeting(&call.id).unwrap().revision;
    call.store.remove_commitment(&second.id, revision).unwrap();
    let all = listed(&call.store);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, call.confirmed.id);
    assert_eq!(all[0].status, CommitmentStatus::Open);
    assert_eq!(call.store.list(None).open_commitments, 1);
}

#[test]
fn undo_during_a_resumed_call_is_kept_by_stop_and_never_in_the_recovery_file() {
    let call = ResumedCall::new("undo-during");
    let before = saved_list(&call.store, &call.id);
    let id = &call.confirmed.id;
    let revision = call.store.open_meeting(&call.id).unwrap().revision;
    call.store.remove_commitment(id, revision).unwrap();
    // Held for Undo now, and in no file.
    let file = call.checkpoint();
    assert_holds_no_commitment("while removed", &file, &call.confirmed);
    call.store.undo_remove_commitment(id).unwrap();
    let file = call.checkpoint();
    assert_holds_no_commitment("after Undo", &file, &call.confirmed);
    assert_eq!(saved_list(&call.store, &call.id), before);
    assert_eq!(call.stop(), StopOutcome::Kept);
    assert_eq!(saved_list(&call.store, &call.id), before);
}
