//! The three commands for what is chosen for the next call, called as Tauri
//! would call them if the companion's permissions ever listed them by
//! mistake. All content is fictional; the store is a temporary folder.

use super::*;
use crate::meeting_history::{CommitmentSourceRef, NextCallRow};
use tauri::async_runtime::block_on;
use tauri::test::MockRuntime;

const TENTS: &str = "Mira books the harbour tents.";

struct Temp(std::path::PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A store with one kept meeting whose only commitment is ticked.
fn ticked() -> (Temp, Store, NextCallChoice) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let folder = Temp(std::env::temp_dir().join(format!(
        "talkqte-fictional-next-call-commands-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )));
    let _ = std::fs::remove_dir_all(&folder.0);
    let store = Store::open(Some(folder.0.join("meetings")), false);
    let content = Content {
        recording_ids: Vec::new(),
        transcript_cut: None,
        cue_outcomes: None,
        cue_outcome_history: None,
        started_at_ms: 1_796_000_000_000,
        duration_ms: 60_000,
        sources: crate::meeting_history::Sources::Microphone,
        application: None,
        transcribed_by: None,
        transcript: vec![],
        speaker_names: Default::default(),
        speaker_merges: Default::default(),
        notes: String::new(),
        focus: vec![],
        cues: vec![],
        meeting_notes: Some(format!("## Action items\n- {TENTS}\n")),
        meeting_notes_edit: None,
        meeting_notes_original_retained: false,
        meeting_notes_generation: None,
        ended_automatically: None,
        microphone: None,
        gaps: vec![],
        live_list: None,
        questions_asked: None,
        notes_revision: None,
        commitments: Vec::new(),
        screens: Vec::new(),
    };
    let kept = store.keep("Harbour Fair planning", content).unwrap();
    let record = store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: kept.id,
            meeting_revision: kept.revision,
            notes_revision: 1,
            sources: vec![CommitmentSourceRef::Note {
                line_number: 2,
                section_heading: "Action items".into(),
                line_text: format!("- {TENTS}"),
            }],
            quoted_text: TENTS.into(),
            correction: Default::default(),
        })
        .unwrap();
    let choice = NextCallChoice::Commitment {
        id: record.id,
        series_id: None,
    };
    assert_eq!(store.set_next_call_choice(&choice, true), Ok(true));
    (folder, store, choice)
}

#[test]
fn each_next_call_command_refuses_a_window_that_is_not_the_notebook() {
    let (_folder, store, choice) = ticked();
    let mut context = crate::application_context();
    context.config_mut().app.windows.clear();
    let app = tauri::test::mock_builder()
        .manage(store)
        .build(context)
        .unwrap();
    let window = |label: &str| -> tauri::WebviewWindow<MockRuntime> {
        tauri::WebviewWindowBuilder::new(&app, label, Default::default())
            .build()
            .unwrap()
    };
    let (main, cue) = (window("main"), window("cue"));
    let handle = || app.handle().clone();
    const ONLY_NOTEBOOK: &str = "Only the notebook can use saved meetings.";

    let listed = block_on(list_next_call(cue.clone(), handle()));
    assert_eq!(listed.unwrap_err(), ONLY_NOTEBOOK);
    let unticked = block_on(set_next_call_choice(
        cue.clone(),
        handle(),
        choice.clone(),
        false,
    ));
    assert_eq!(unticked.unwrap_err(), ONLY_NOTEBOOK);
    for gone_only in [true, false] {
        let cleared = block_on(clear_next_call(cue.clone(), handle(), gone_only));
        assert_eq!(cleared.unwrap_err(), ONLY_NOTEBOOK);
    }

    // Nothing the companion asked for happened, and the notebook is answered.
    let listing = block_on(list_next_call(main.clone(), handle())).unwrap();
    let [NextCallRow::Commitment { record, .. }] = listing.rows.as_slice() else {
        panic!("the tick is still there: {:?}", listing.rows);
    };
    assert_eq!(record.quoted_text, TENTS);
    block_on(set_next_call_choice(main.clone(), handle(), choice, false)).unwrap();
    let cleared = block_on(clear_next_call(main.clone(), handle(), false)).unwrap();
    assert_eq!(cleared.removed, 0);
    assert!(block_on(list_next_call(main, handle()))
        .unwrap()
        .rows
        .is_empty());
}
