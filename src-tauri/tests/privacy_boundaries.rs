//! Privacy promises the code keeps, checked from outside the crate: which
//! commands the companion window may call and what it receives, what the
//! webview may contact, what an export can contain, and what a Granola
//! request carries. Every value here is fictional.

use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    sync::{Arc, Mutex},
};
use talkqte_lib::{
    context::{ContextItem, Provider},
    engine::{CloudTranscription, Engine, Segment, TRANSCRIPT_PEEK_LINES},
    granola::{Connection, Tokens},
};

fn manifest_json(relative: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    serde_json::from_str(&std::fs::read_to_string(path).expect("readable configuration"))
        .expect("valid JSON")
}

fn strings(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry.as_str().expect("a string").to_string())
        .collect()
}

fn keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn line(id: &str, at_ms: u64, text: &str) -> Segment {
    Segment {
        end_ms: None,
        id: id.into(),
        at_ms,
        speaker: "Speaker".into(),
        speaker_id: None,
        text: text.into(),
    }
}

fn imported_note() -> ContextItem {
    ContextItem {
        provider: Provider::File,
        source_id: "compost-1".into(),
        title: "Compost rota handover".into(),
        source_date: "2026-11-02".into(),
        excerpt: "Priya keeps the padlock code for the bins.".into(),
        original_chars: None,
        revision: 1,
    }
}

#[test]
fn the_companion_window_cannot_export_edit_import_connect_or_start_capture() {
    let cue = manifest_json("capabilities/cue.json");
    let main = manifest_json("capabilities/main.json");
    assert_eq!(strings(&cue["windows"]), set(&["cue"]));
    assert_eq!(strings(&main["windows"]), set(&["main"]));
    let cue = strings(&cue["permissions"]);
    let main = strings(&main["permissions"]);

    // What the notebook alone may do. Each must exist for the notebook, so a
    // renamed command cannot make this check pass by matching nothing.
    let notebook_only = set(&[
        "allow-speaker-name-suggestions",
        "allow-respond-speaker-name",
        "allow-build-info",
        "allow-export-preview",
        "allow-export-markdown",
        "allow-update-notes",
        "allow-set-user-name",
        // Turning "Mentioned you" cues on or off is a notebook setting.
        "allow-set-mention-cues",
        "allow-set-record-audio",
        // A kept meeting's local audio plays in the notebook only.
        "allow-kept-meeting-audio-parts",
        "allow-kept-meeting-audio",
        "allow-set-focus",
        // Preparing a calendar meeting and joining its link are the notebook's.
        "allow-select-prepared-meeting",
        "allow-unselect-prepared-meeting",
        "allow-prepared-meeting-markers",
        "allow-open-meeting-link",
        "allow-set-session-mode",
        // Read-only default audio input device label for Settings display.
        "allow-default-input-device-name",
        "allow-start-microphone",
        "allow-camera-check-snapshot",
        "allow-camera-check-start",
        "allow-camera-check-select-device",
        "allow-camera-check-stop",
        "allow-camera-check-frame",
        "allow-camera-check-heartbeat",
        "allow-open-camera-settings",
        "allow-note-dictation-snapshot",
        "allow-start-note-dictation",
        "allow-stop-note-dictation",
        "allow-start-live-session",
        // Ending a session, or turning cues off, is the notebook's alone.
        "allow-stop-live-session",
        "allow-stop-capture",
        "allow-turn-off-processing",
        "allow-pick-context-file",
        "allow-read-context-file-path",
        "allow-import-context-notes",
        "allow-context-items",
        "allow-remove-context-item",
        "allow-remove-context-from",
        "allow-connect-granola",
        "allow-granola-status",
        "allow-list-granola-notes",
        "allow-suggest-granola-focus",
        "allow-disconnect-granola",
        // Fireflies archive sync setup and metadata listing are main-window only.
        "allow-direct-calendar-status",
        "allow-direct-calendar-connect",
        "allow-direct-calendar-cancel-connect",
        "allow-direct-calendar-select",
        "allow-direct-calendar-sync",
        "allow-direct-calendar-set-auto-sync",
        "allow-direct-calendar-disconnect",
        "allow-fireflies-status",
        "allow-fireflies-connect",
        "allow-fireflies-set-auto-sync",
        "allow-fireflies-sync-now",
        "allow-fireflies-pause-sync",
        "allow-fireflies-disconnect",
        "allow-fireflies-catalog-list",
        "allow-fireflies-body-read",
        "allow-fireflies-delete-local-archive",
        "allow-review-processing-scope",
        "allow-approve-processing-scope",
        "allow-processing-snapshot",
        "allow-question-scope",
        "allow-ask-question",
        "allow-cancel-question",
        "allow-question-history",
        "allow-selected-lines-scope",
        "allow-ask-selected-lines",
        // The call-starting prompt's settings are the notebook's alone.
        "allow-call-prompt-settings",
        "allow-set-call-prompt",
        "allow-clear-call-prompt-apps",
        // Opt-in Calendar settings are the notebook's alone.
        "allow-calendar-agenda",
        "allow-set-calendar-agenda",
        "allow-set-included-calendars",
        "allow-refresh-calendar-agenda",
        "allow-calendar-settings",
        "allow-set-calendar-prompts",
        "allow-open-calendar-settings",
        // The settings file: whether it is saved, panel sizes, and Reset.
        "allow-settings-status",
        "allow-panel-sizes",
        "allow-set-panel-sizes",
        // Whether a prepared meeting's attendee names and email domains
        // suggest speaker sides: read and changed in Settings alone.
        "allow-speaker-sides-from-attendees",
        "allow-set-speaker-sides-from-attendees",
        "allow-reset-settings",
        // Keeping running in the menu bar and Open at login.
        "allow-presence-settings",
        "allow-set-keep-running-in-menu-bar",
        "allow-set-open-at-login",
        "allow-open-login-items",
        // In-app updates are managed by the notebook alone, never the companion.
        "allow-update-status",
        "allow-set-check-for-updates-at-launch",
        "allow-check-for-updates",
        "allow-download-and-install-update",
        // Keeping or removing a line suppressed as an echo or renaming a
        // speaker edits the transcript: the notebook's alone.
        "allow-resolve-echo-line",
        "allow-rename-speaker",
        "allow-merge-speaker",
        "allow-unmerge-speaker",
        // Kept meetings: keeping, listing, opening, renaming and deleting
        // them is the notebook's alone.
        "allow-meeting-history-status",
        "allow-set-after-session-keep",
        "allow-keep-meeting-in-history",
        "allow-update-kept-session-meeting",
        "allow-kept-meetings",
        "allow-open-kept-meeting",
        "allow-rename-kept-meeting",
        "allow-rename-kept-meeting-speaker",
        "allow-merge-kept-meeting-speaker",
        "allow-unmerge-kept-meeting-speaker",
        "allow-edit-kept-meeting-notes",
        "allow-set-kept-line-mark",
        "allow-keep-line-commitment",
        // What is chosen for the next call is kept and read by the notebook.
        "allow-set-next-call-choice",
        "allow-clear-next-call",
        "allow-list-next-call",
        "allow-saved-notes-plan",
        "allow-write-saved-notes",
        "allow-cancel-saved-notes",
        "allow-replace-saved-notes",
        "allow-set-kept-meeting-archived",
        "allow-set-auto-prior-context",
        "allow-delete-kept-meeting",
        "allow-delete-all-kept-meetings",
        "allow-create-meeting-folder",
        "allow-rename-meeting-folder",
        "allow-delete-meeting-folder",
        "allow-set-kept-meeting-folder",
        "allow-position-kept-meeting",
        "allow-kept-meeting-export-preview",
        "allow-export-kept-meeting",
        "allow-list-kept-meetings-for-context",
    ]);
    assert!(
        notebook_only.is_subset(&main),
        "not granted to the notebook: {:?}",
        notebook_only.difference(&main).collect::<Vec<_>>()
    );
    assert!(
        cue.is_disjoint(&notebook_only),
        "the companion gained: {:?}",
        cue.intersection(&notebook_only).collect::<Vec<_>>()
    );

    // Everything the companion may do: read, hold and dismiss the cue,
    // pause, turn off processing, hide, move, and stop. It writes nothing
    // to the notes. A new entry is a privacy decision to make here and in
    // PRIVACY.md, not a default. `companion_anchor` returns only "top" or
    // "bottom", from the window's placement preset and whether it was
    // dragged: no conversation, note or position. `drag_companion` lets the
    // window follow the pointer while the button is down; it takes nothing and
    // returns only whether the drag began. `respond_to_call_prompt`
    // answers a call-starting offer: Start starts listening and cue
    // processing in one click (or opens the notebook if keys are missing).
    // `respond_to_end_prompt` handles only the end-of-call dock card (keep
    // with default date/time title and no application name, delete only the
    // session's just-kept meeting, open notebook to write notes or view the
    // meeting, or dismiss); the companion can never read history, transcripts,
    // notes, titles, or meeting IDs.
    let companion = set(&[
        "core:event:allow-listen",
        "core:event:allow-unlisten",
        "allow-snapshot",
        "allow-companion-anchor",
        "allow-drag-companion",
        "allow-respond-to-cue",
        "allow-inspect-cue",
        "allow-set-overlay",
        "allow-set-live-cues-paused",
        "allow-microphone-snapshot",
        "allow-stop-microphone",
        "allow-respond-to-call-prompt",
        "allow-respond-to-calendar-prompt",
        "allow-respond-to-call-end-prompt",
        "allow-respond-to-end-prompt",
        // Only opens/focuses one of two notebook panels; returns no transcript.
        "allow-open-meeting-panel",
        // Native-validated read-only toggle for locally prepared notes during a
        // live session; projects eligible local preparation only while open,
        // writes nothing, and never grants or widens provider processing.
        "allow-set-companion-notes-peek",
        // Native-validated read-only toggle for the person's own transcript:
        // only while open during a running live session, the companion
        // receives the last TRANSCRIPT_PEEK_LINES lines, inside the app. It
        // writes and sends nothing (PRIVACY.md, companion transcript peek).
        "allow-set-companion-transcript-peek",
        // Clamped window-height placement adjustment for the transcript peek
        // in WindowState; touches no notes, transcripts, or provider data.
        "allow-set-companion-transcript-height",
        // Native-validated read-only toggle for the live list peek: only while
        // open during a running live session, the companion receives the
        // list's open items as the notebook shows them. It writes and sends
        // nothing; opening it only marks the list's changes seen.
        "allow-set-companion-list-peek",
    ]);
    assert!(
        cue.is_subset(&companion),
        "the companion gained: {:?}",
        cue.difference(&companion).collect::<Vec<_>>()
    );
}

/// A follow-up drafted from marks sends transcript lines to a provider. Its
/// two commands exist before their screens do, so no window may call them.
/// A window gets a command from a capability, and a capability can be a
/// file in `capabilities/`, a list inside any `tauri*.conf.json`, a
/// permission set under `permissions/`, or one added while the app runs
/// (`add_capability`), so every such place is read. A permission name put
/// together from pieces at run time would not be seen by this.
#[test]
fn no_window_can_call_the_draft_from_marks_commands_yet() {
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("a readable folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                // The generated folder holds one file per command, each
                // naming its own permission. They define and grant nothing.
                if path.file_name().is_some_and(|name| name != "autogenerated") {
                    walk(&path, out);
                }
            } else {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut places = Vec::new();
    for folder in ["capabilities", "permissions", "src"] {
        walk(&root.join(folder), &mut places);
    }
    for entry in std::fs::read_dir(root)
        .expect("the manifest folder")
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let configuration = name.starts_with("tauri") && name.ends_with(".json");
        if configuration || name == "native_acceptance_manifest.rs" {
            places.push(entry.path());
        }
    }
    // The places known today are among them, so the search reads something.
    for known in [
        "capabilities/cue.json",
        "capabilities/main.json",
        "tauri.conf.json",
        "tauri.acceptance.conf.json",
        "src/application_audio_host.rs",
    ] {
        assert!(places.contains(&root.join(known)), "{known} was not read");
    }
    let build = std::fs::read_to_string(root.join("build.rs")).expect("build.rs");
    // No permission is given to every window by default.
    assert!(!build.contains("default_permission"));
    for command in ["marks_draft_scope", "draft_from_marks"] {
        // The command is one the app builds a permission for, so a renamed
        // command cannot make this check pass by matching nothing.
        assert!(build.contains(&format!("\"{command}\",")), "{command}");
        let permission = format!("allow-{}", command.replace('_', "-"));
        for place in &places {
            let Ok(text) = std::fs::read_to_string(place) else {
                continue;
            };
            assert!(
                !text.contains(&permission),
                "{} grants {permission}",
                place.display()
            );
        }
    }
}

#[test]
fn the_webview_may_connect_only_to_the_apps_own_ipc() {
    let config = manifest_json("tauri.conf.json");
    let sources = |policy: &str, directive: &str| -> Vec<String> {
        config["app"]["security"][policy]
            .as_str()
            .expect("a content security policy")
            .split(';')
            .map(|part| part.split_whitespace().collect::<Vec<_>>())
            .find(|part| part.first() == Some(&directive))
            .map(|part| part[1..].iter().map(|source| source.to_string()).collect())
            .unwrap_or_default()
    };
    // The interface cannot send notes, transcript, or a name anywhere but
    // the app's own process, and cannot load script from elsewhere.
    assert_eq!(
        sources("csp", "connect-src"),
        ["ipc:", "http://ipc.localhost"]
    );
    for directive in ["default-src", "script-src", "font-src"] {
        assert_eq!(sources("csp", directive), ["'self'"], "{directive}");
    }
    assert_eq!(sources("csp", "media-src"), ["'self'", "blob:"]);
    assert_eq!(sources("csp", "form-action"), ["'none'"]);
    assert_eq!(sources("csp", "frame-src"), ["'none'"]);
    // Development adds the loopback dev server and nothing else.
    assert_eq!(
        sources("devCsp", "connect-src"),
        [
            "ipc:",
            "http://ipc.localhost",
            "http://127.0.0.1:1420",
            "ws://127.0.0.1:1420"
        ]
    );
    assert_eq!(sources("devCsp", "script-src"), ["'self'"]);
    assert_eq!(sources("devCsp", "media-src"), ["'self'", "blob:"]);
}

#[test]
fn the_companion_receives_the_cue_and_display_state_but_no_notebook_content() {
    let mut engine = Engine::live();
    engine.set_user_name(Some("Marisol".into())).unwrap();
    engine
        .set_focus(vec!["Agree the seating chart for the potluck".into()])
        .unwrap();
    engine
        .update_notes("A notebook line about the seed budget.".into())
        .unwrap();
    engine.set_notes(vec![imported_note()]);
    engine.start().unwrap();
    engine.advance(2_000);
    let session = engine.session();
    engine
        .ingest(
            session,
            line("l1", 1_000, "The greenhouse keys are in the blue tin."),
        )
        .unwrap();
    engine
        .ingest(
            session,
            line("l2", 2_000, "Someone should send the checklist."),
        )
        .unwrap();
    assert_eq!(engine.state.transcript.len(), 2);

    // `start` sets the transcription status only when this machine has a
    // transcription key stored, so both cases are set here instead.
    let transcribing = CloudTranscription {
        provider: "Deepgram".into(),
        stopped: None,
        dropped_audio: false,
        reconnects: 0,
        lost_ms: 0,
        minutes_left: None,
        audio_approved: true,
    };
    for transcription in [None, Some(transcribing)] {
        engine.state.transcription = transcription.clone();
        let payload = serde_json::to_value(engine.cue_snapshot()).unwrap();
        let mut expected = set(&[
            "revision",
            "status",
            "live",
            "cuesPaused",
            "cue",
            "overlayEnabled",
            "companionPosition",
            "questionSize",
            "sensitivity",
            "hasPreparedNotes",
            "transcriptCount",
        ]);
        if transcription.is_some() {
            expected.insert("transcription".into());
            // Which provider transcribes and how that is going; never a key.
            assert_eq!(
                payload["transcription"],
                json!({"provider": "Deepgram", "lostMs": 0, "audioApproved": true})
            );
        }
        assert_eq!(keys(&payload), expected);
        assert_eq!(payload["hasPreparedNotes"], json!(true));
        // A count, so the bar can show transcription is working; no line text.
        assert_eq!(payload["transcriptCount"], json!(2));
        let cue = &payload["cue"];
        assert_eq!(cue["question"], "Who will take the first draft?");
        assert_eq!(cue["sourceId"], "l2");
        assert_eq!(cue["evidence"], "Someone should send the checklist.");
        assert!(keys(cue).is_subset(&set(&[
            "id",
            "kind",
            "question",
            "evidence",
            "sources",
            "sourceId",
            "remainingMs",
            "totalMs",
            "held",
            "resolvedBy",
            "note",
            "aboutFocus",
        ])));
        // Only the line the question came from: not the rest of the transcript,
        // the notebook, the name, the focus lines, or an unrelated imported note.
        let sent = payload.to_string();
        for private in [
            "blue tin",
            "seed budget",
            "Marisol",
            "seating chart",
            "Compost rota",
            "padlock code",
            "compost-1",
        ] {
            assert!(!sent.contains(private), "the companion received {private}");
        }
    }
    // The notebook window does hold them, so the check above is not vacuous.
    let notebook = serde_json::to_string(&engine.state).unwrap();
    for held in ["blue tin", "seed budget", "Marisol", "seating chart"] {
        assert!(notebook.contains(held), "the notebook lost {held}");
    }
}

#[test]
fn the_companion_transcript_peek_projects_only_the_last_lines_while_open() {
    let mut engine = Engine::live();
    engine.set_user_name(Some("Marisol".into())).unwrap();
    engine
        .update_notes("A notebook line about the seed budget.".into())
        .unwrap();
    engine.start().unwrap();
    let total = TRANSCRIPT_PEEK_LINES + 6;
    engine.advance((total as u64 + 1) * 1_000);
    let session = engine.session();
    for i in 0..total {
        engine
            .ingest(
                session,
                line(
                    &format!("l{i}"),
                    (i as u64 + 1) * 1_000,
                    &format!("Fictional garden line number {i}."),
                ),
            )
            .unwrap();
    }
    // Closed: no line text, only the count.
    let closed = serde_json::to_value(engine.cue_snapshot()).unwrap();
    assert!(closed.get("transcriptPeek").is_none());
    assert!(closed.get("transcriptPeekOpen").is_none());
    assert!(!closed.to_string().contains("garden line number"));
    assert_eq!(closed["transcriptCount"], json!(total));

    engine.set_companion_transcript_peek(true).unwrap();
    let open = serde_json::to_value(engine.cue_snapshot()).unwrap();
    assert_eq!(open["transcriptPeekOpen"], json!(true));
    let lines = open["transcriptPeek"].as_array().expect("lines while open");
    assert_eq!(lines.len(), TRANSCRIPT_PEEK_LINES);
    assert_eq!(
        lines[0]["id"],
        json!(format!("l{}", total - TRANSCRIPT_PEEK_LINES))
    );
    assert_eq!(
        lines[TRANSCRIPT_PEEK_LINES - 1]["id"],
        json!(format!("l{}", total - 1))
    );
    for entry in lines {
        assert!(keys(entry).is_subset(&set(&["id", "atMs", "speaker", "speakerId", "text"])));
    }
    // Still nothing else from the notebook.
    let sent = open.to_string();
    for private in ["seed budget", "Marisol"] {
        assert!(!sent.contains(private), "the companion received {private}");
    }

    engine.set_companion_transcript_peek(false).unwrap();
    let reclosed = serde_json::to_value(engine.cue_snapshot()).unwrap();
    assert!(reclosed.get("transcriptPeek").is_none());
}

#[test]
fn the_companion_notes_peek_projects_only_eligible_prepared_content_while_open() {
    let mut engine = Engine::live();
    engine.set_user_name(Some("Marisol".into())).unwrap();
    engine
        .set_focus(vec!["Agree the seating chart for the potluck".into()])
        .unwrap();
    engine
        .update_notes("A notebook line about the seed budget.".into())
        .unwrap();
    let eligible = imported_note();
    let withheld = ContextItem {
        provider: Provider::Granola,
        source_id: "withheld-1".into(),
        title: "Withheld seed vault".into(),
        source_date: "2026-11-01".into(),
        excerpt: "Withheld combination must never reach the companion.".into(),
        original_chars: None,
        revision: 1,
    };
    engine.set_prior_notes(vec![(eligible.clone(), None)], vec![withheld.clone()]);
    engine.start().unwrap();
    engine.advance(2_000);
    let session = engine.session();
    engine
        .ingest(
            session,
            line("l1", 1_000, "The greenhouse keys are in the blue tin."),
        )
        .unwrap();

    // Closed by default: zero prepared content in the companion payload.
    let closed = serde_json::to_string(&engine.cue_snapshot()).unwrap();
    for private in [
        "blue tin",
        "seed budget",
        "Marisol",
        "seating chart",
        "Compost rota",
        "padlock code",
        "Withheld seed vault",
    ] {
        assert!(!closed.contains(private), "closed peek leaked {private}");
    }

    // Explicit native-validated peek opens only eligible local preparation.
    engine.set_companion_notes_peek(true).unwrap();
    assert!(!engine.has_processing_permission());
    let open = serde_json::to_value(engine.cue_snapshot()).unwrap();
    assert_eq!(open["notesPeekOpen"], json!(true));
    assert_eq!(
        keys(&open["preparedNotes"]),
        set(&["notes", "focus", "priorNotes"])
    );
    let open_json = open.to_string();
    assert!(open_json.contains("seed budget"));
    assert!(open_json.contains("seating chart"));
    assert!(open_json.contains("Compost rota handover"));
    for forbidden in [
        "blue tin",
        "Marisol",
        "withheld-1",
        "Withheld seed vault",
        "Withheld combination",
    ] {
        assert!(
            !open_json.contains(forbidden),
            "open peek leaked {forbidden}"
        );
    }

    // Withdrawing the eligible note removes it immediately from the open peek.
    engine.set_prior_notes(vec![], vec![eligible, withheld]);
    let after_withdraw = serde_json::to_string(&engine.cue_snapshot()).unwrap();
    assert!(!after_withdraw.contains("Compost rota"));
    assert!(!after_withdraw.contains("padlock code"));

    // Closing peek immediately drops all prepared text from the companion payload.
    engine.set_companion_notes_peek(false).unwrap();
    let closed_again = serde_json::to_string(&engine.cue_snapshot()).unwrap();
    for private in ["seed budget", "seating chart", "Compost rota", "blue tin"] {
        assert!(
            !closed_again.contains(private),
            "re-closed peek leaked {private}"
        );
    }
}

#[test]
fn the_companion_end_prompt_carries_counts_only_never_transcript_notes_titles_or_app_names() {
    use talkqte_lib::engine::{Declared, EndPrompt, EndPromptState, SessionSources};
    let mut engine = Engine::live();
    engine.set_user_name(Some("Marisol".into())).unwrap();
    engine
        .set_focus(vec!["Agree the seating chart for the potluck".into()])
        .unwrap();
    engine
        .update_notes("Fictional private manual notes about the orchard keys.".into())
        .unwrap();
    engine.start().unwrap();
    engine.set_sources(SessionSources::both(Declared {
        name: "Fictional Call App",
        selection: "fictional-call",
        bundle_id: Some("us.zoom.xos"),
    }));
    engine.advance(2_000);
    let session = engine.session();
    engine
        .ingest(
            session,
            line("l1", 1_000, "The greenhouse keys are in the blue tin."),
        )
        .unwrap();
    engine.end();

    let mut snapshot = engine.cue_snapshot();
    snapshot.end_prompt = Some(EndPrompt {
        session: engine.history_session(),
        state: EndPromptState::Saved,
        transcript_lines: 1,
        has_notes: true,
        error: None,
    });
    let sent = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(
        keys(&sent["endPrompt"]),
        set(&["session", "state", "transcriptLines", "hasNotes"])
    );
    let serialized = sent.to_string();
    for private in [
        "blue tin",
        "orchard keys",
        "Marisol",
        "seating chart",
        "Fictional Call App",
        "us.zoom.xos",
    ] {
        assert!(
            !serialized.contains(private),
            "the companion end_prompt received {private}"
        );
    }
}

#[test]
fn the_companion_call_end_prompt_carries_id_reason_minutes_and_a_flag_only_never_transcript_notes_titles_or_app_names(
) {
    use talkqte_lib::call_prompt::{CallEndPrompt, CallEndReason};
    let mut engine = Engine::live();
    engine.set_user_name(Some("Marisol".into())).unwrap();
    engine
        .set_focus(vec!["Agree the seating chart for the potluck".into()])
        .unwrap();
    engine
        .update_notes("Fictional private manual notes about the orchard keys.".into())
        .unwrap();
    engine.start().unwrap();
    engine.advance(2_000);
    let session = engine.session();
    engine
        .ingest(
            session,
            line("l1", 1_000, "The greenhouse keys are in the blue tin."),
        )
        .unwrap();

    let mut snapshot = engine.cue_snapshot();
    snapshot.call_end_prompt = Some(CallEndPrompt {
        id: 42,
        reason: CallEndReason::NoSpeech,
        auto_save_minutes: 5,
        cannot_save: false,
    });
    let sent = serde_json::to_value(&snapshot).unwrap();
    // A fixed reason and a minute count: never what was said or by whom.
    assert_eq!(
        keys(&sent["callEndPrompt"]),
        set(&["id", "reason", "autoSaveMinutes"])
    );
    // Where meetings cannot be saved: one fixed flag more, not why or where.
    let mut unsaveable = snapshot.clone();
    unsaveable.call_end_prompt.as_mut().unwrap().cannot_save = true;
    let unsaveable = serde_json::to_value(&unsaveable).unwrap();
    assert_eq!(
        keys(&unsaveable["callEndPrompt"]),
        set(&["id", "reason", "autoSaveMinutes", "cannotSave"])
    );
    assert_eq!(unsaveable["callEndPrompt"]["cannotSave"], true);
    assert_eq!(sent["callEndPrompt"]["reason"], "noSpeech");
    let serialized = sent.to_string();
    for private in ["blue tin", "orchard keys", "Marisol", "seating chart"] {
        assert!(
            !serialized.contains(private),
            "the companion call_end_prompt received {private}"
        );
    }
}

#[test]
fn an_export_holds_notes_and_no_transcript_name_focus_or_imported_note() {
    let mut engine = Engine::live();
    engine.set_user_name(Some("Marisol".into())).unwrap();
    engine
        .set_focus(vec!["Agree the seating chart for the potluck".into()])
        .unwrap();
    engine
        .update_notes("A notebook line about the seed budget.".into())
        .unwrap();
    engine.set_notes(vec![imported_note()]);
    engine.start().unwrap();
    engine.advance(1_000);
    engine
        .ingest(
            engine.session(),
            Segment {
                end_ms: None,
                id: "l1".into(),
                at_ms: 1_000,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: "The greenhouse keys are in the blue tin.".into(),
            },
        )
        .unwrap();
    assert!(!engine.state.transcript.is_empty());

    // The app refuses to export while a live session runs; at any time the
    // export text itself is the notes and nothing else.
    let export = engine.markdown();
    assert_eq!(
        export,
        "# TalkQTE notes\n\nA notebook line about the seed budget.\n"
    );
    for private in [
        "blue tin",
        "Marisol",
        "seating chart",
        "Compost rota",
        "padlock code",
        "compost-1",
    ] {
        assert!(!export.contains(private), "the export contains {private}");
    }
}

#[test]
fn file_errors_name_no_path_and_quote_no_file_content() {
    use talkqte_lib::notes_file::FileSource;
    let folder = std::env::temp_dir().join(format!("talkqte-allotment-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let notes = folder.join("committee-notes.json");
    let mut messages = vec![FileSource::read(&notes).unwrap_err()];
    for content in [
        "Priya keeps the padlock code for the bins.",
        r#"{"notes": [{"id": "n1", "text": "Priya keeps the padlock code for the bins."}]}"#,
        r#"{"notes": []}"#,
    ] {
        std::fs::write(&notes, content).unwrap();
        messages.push(FileSource::read(&notes).unwrap_err());
    }
    let _ = std::fs::remove_dir_all(&folder);

    assert_eq!(messages.len(), 4);
    for message in &messages {
        assert!(message.ends_with('.') && message.chars().count() <= 120);
        for private in [
            "allotment",
            "committee",
            "Priya",
            "padlock",
            "n1",
            "/",
            "\\",
        ] {
            assert!(!message.contains(private), "{message}");
        }
    }
}

#[test]
fn context_file_and_local_path_refusals_never_leak_path_or_content() {
    use talkqte_lib::notes_file::{explicit_path, FileSource, MAX_FILE_BYTES};
    let folder = std::env::temp_dir().join(format!(
        "talkqte-private-orchard-dir-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();

    let mut messages = vec![
        explicit_path("/private-orchard-dir/../secret-note.md").unwrap_err(),
        explicit_path("file:///private-orchard-dir/secret-note.md").unwrap_err(),
    ];
    let cases: [(&str, Vec<u8>); 6] = [
        ("secret-note.pdf", b"Priya brass key".to_vec()),
        ("secret-note.txt", vec![b'P'; (MAX_FILE_BYTES + 1) as usize]),
        ("secret-bin.md", b"Priya\0brass key".to_vec()),
        ("secret-latin1.txt", b"Priya caf\xe9 key".to_vec()),
        ("secret-empty.md", b"---\ntitle: Priya\n---\n\n".to_vec()),
        (
            "secret-transcript.txt",
            b"Priya  00:00\nBrass key.\nSam  00:05\nShed.\nPriya  00:10\nLocked.\n".to_vec(),
        ),
    ];
    for (name, bytes) in cases {
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        messages.push(FileSource::read(&path).unwrap_err());
    }
    let dir_path = folder.join("secret-subdir.md");
    std::fs::create_dir(&dir_path).unwrap();
    messages.push(FileSource::read(&dir_path).unwrap_err());
    let _ = std::fs::remove_dir_all(&folder);

    for message in &messages {
        for private in [
            "private-orchard-dir",
            "secret-note",
            "secret-bin",
            "secret-latin1",
            "secret-empty",
            "secret-transcript",
            "secret-subdir",
            "Priya",
            "brass key",
            "/",
            "\\",
        ] {
            assert!(!message.contains(private), "leaked {private}: {message}");
        }
    }
}

/// The requests a fictional server saw: each one's head and body.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// A fictional MCP server on a loopback port that answers the handshake and
/// records each request.
fn fictional_mcp_server() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/mcp", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut received = Vec::new();
            let mut buffer = [0u8; 8192];
            let (head, body) = loop {
                let read = stream.read(&mut buffer).unwrap_or(0);
                received.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&received).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_string(), body.to_string());
                    }
                }
                if read == 0 {
                    break (text, String::new());
                }
            };
            let request: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            log.lock().unwrap().push((head, body));
            let result = match request["method"].as_str() {
                Some("initialize") => json!({"protocolVersion": "2025-06-18", "capabilities": {}}),
                Some("tools/list") => json!({"tools": []}),
                _ => Value::Null,
            };
            let (status, reply) = if result.is_null() {
                ("202 Accepted", String::new())
            } else {
                (
                    "200 OK",
                    json!({"jsonrpc": "2.0", "id": request["id"], "result": result}).to_string(),
                )
            };
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .as_bytes(),
            );
        }
    });
    (endpoint, seen)
}

#[test]
fn granola_requests_name_the_app_and_carry_the_token_only_as_a_bearer_header() {
    let (endpoint, seen) = fictional_mcp_server();
    let tokens = Tokens {
        access_token: "fictional-access-token".into(),
    };
    let connection = Connection::open_at(&endpoint, &tokens, false).unwrap();
    let seen = seen.lock().unwrap().clone();
    // initialize, the initialized notification, tools/list.
    assert_eq!(seen.len(), 3);
    for (head, body) in &seen {
        let header = |name: &str| -> Vec<String> {
            head.lines()
                .skip(1)
                .filter_map(|line| line.split_once(':'))
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.trim().to_string())
                .collect()
        };
        assert_eq!(header("user-agent"), ["TalkQTE"]);
        assert_eq!(header("authorization"), ["Bearer fictional-access-token"]);
        assert!(header("cookie").is_empty());
        // Never in the address or the body, where a server or proxy log keeps it.
        assert!(!head
            .lines()
            .next()
            .unwrap()
            .contains("fictional-access-token"));
        assert!(!body.contains("fictional-access-token"));
    }
    // Debug output is what a panic message or a stray log line would print.
    let debug = format!("{tokens:?} {connection:?}");
    assert!(!debug.contains("fictional-access-token"), "{debug}");
}

#[test]
fn the_companion_calendar_prompt_is_narrow_and_never_exposes_raw_events_or_titles_after_start() {
    use talkqte_lib::calendar::{event_has_meeting_link, CalendarEvent, Watcher};

    let mut watcher = Watcher::default();
    watcher.set_enabled(true);
    let now = 1_700_000_000;
    let has_link = event_has_meeting_link(
        Some("https://meet.google.com/fictional-secret-room"),
        Some("Private Conference Room 9"),
        Some("Attendees: alex@example.com; agenda: secret budget"),
    );
    assert!(has_link);
    let events = [
        CalendarEvent {
            id: "ek-secret-event-id-42".into(),
            title: "Fictional Quarterly Planning".into(),
            start_epoch_s: now + 120,
            end_epoch_s: now + 1920,
            has_meeting_link: has_link,
            is_all_day: false,
        },
        CalendarEvent {
            id: "ek-unrelated-99".into(),
            title: "Dentist Appointment".into(),
            start_epoch_s: now + 3600,
            end_epoch_s: now + 5400,
            has_meeting_link: false,
            is_all_day: false,
        },
    ];
    assert!(watcher.observe(&events, false, now));

    let mut engine = Engine::live();
    engine.set_meeting_title(Some("Fictional Quarterly Planning".into()));

    let mut snapshot = engine.cue_snapshot();
    snapshot.calendar_prompt = watcher.prompt().cloned();
    let payload = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(
        keys(&payload["calendarPrompt"]),
        set(&["id", "title", "minutesUntilStart"])
    );
    let serialized = payload.to_string();
    for secret in [
        "meet.google.com",
        "fictional-secret-room",
        "Conference Room 9",
        "alex@example.com",
        "secret budget",
        "ek-secret-event-id-42",
        "ek-unrelated-99",
        "Dentist Appointment",
        "meetingTitle",
    ] {
        assert!(
            !serialized.contains(secret),
            "companion received raw calendar data: {secret}"
        );
    }

    // Once the prompt is gone and the live session runs, the companion never
    // receives meetingTitle either.
    snapshot.calendar_prompt = None;
    let live_payload = serde_json::to_value(&snapshot).unwrap().to_string();
    assert!(!live_payload.contains("Fictional Quarterly Planning"));
    assert!(!live_payload.contains("meetingTitle"));
}

#[test]
fn global_system_audio_tap_keeps_no_app_name_or_private_data_in_companion_or_kept_meetings() {
    use talkqte_lib::engine::SessionSources;
    let mut engine = Engine::live();
    engine.set_user_name(Some("Marisol".into())).unwrap();
    engine
        .update_notes("Fictional notes for the orchard call.".into())
        .unwrap();
    engine.start().unwrap();
    engine.set_sources(SessionSources::system_audio());
    engine.advance(2_000);
    let session = engine.session();
    engine
        .ingest_from(
            session,
            talkqte_lib::engine::LineOrigin::Application,
            line("sys-1", 1_000, "Let's check the seed delivery."),
        )
        .unwrap();
    engine
        .ingest_from(
            session,
            talkqte_lib::engine::LineOrigin::Microphone,
            line("mic-1", 1_500, "Sounds good, Friday works."),
        )
        .unwrap();

    // Companion never receives transcript text, notes, or source details.
    let cue_json = serde_json::to_string(&engine.cue_snapshot()).unwrap();
    for secret in ["seed delivery", "orchard call", "Marisol", "System audio"] {
        assert!(!cue_json.contains(secret), "companion leaked {secret}");
    }

    // Export holds manual notes only while ended/kept never stores an app name for system audio.
    let export = engine.markdown();
    assert!(!export.contains("seed delivery"));
    assert!(!export.contains("System audio"));
    engine.end();
    let kept = engine.keepable_meeting(true).unwrap();
    assert_eq!(kept.application, None);
    assert_eq!(kept.sources, talkqte_lib::meeting_history::Sources::Both);
    assert_eq!(
        kept.transcript.iter().map(|l| l.label).collect::<Vec<_>>(),
        vec![
            Some(talkqte_lib::meeting_history::Label::Them),
            Some(talkqte_lib::meeting_history::Label::You),
        ]
    );
}

#[test]
fn the_companion_learns_only_that_audio_is_recorded_never_where_or_what() {
    use talkqte_lib::engine::RecordingState;
    let mut engine = Engine::live();
    engine.start().unwrap();
    engine.set_record_audio(true);
    engine.set_recording(Some(RecordingState {
        on: true,
        captured: true,
        stopped: None,
    }));
    let sent = serde_json::to_value(engine.cue_snapshot()).unwrap();
    assert_eq!(sent["recordingAudio"], true);
    assert!(sent.get("recording").is_none());
    assert!(sent.get("recordAudio").is_none());
    // A stop reason is the notebook's; the dock only stops showing the dot.
    engine.set_recording(Some(RecordingState {
        on: false,
        captured: true,
        stopped: Some("the recording could not be written to this Mac's disk.".into()),
    }));
    let sent = serde_json::to_value(engine.cue_snapshot()).unwrap();
    assert!(sent.get("recordingAudio").is_none());
    assert!(!sent.to_string().contains("disk"));
    // The notebook hears whether it records and why it stopped: no path.
    let notebook = serde_json::to_value(&engine.state).unwrap();
    assert_eq!(notebook["recording"]["on"], false);
    assert!(!notebook.to_string().contains(".recording"));
    assert!(!notebook.to_string().contains(".aac"));
}

/// `talkqte mcp` lets AI apps read shared meetings. Its own code names no
/// network client, key store, capture, other program or Tauri, and nothing
/// that writes a file: what it reaches, it reaches through the readers of
/// the settings file and the kept meetings. This reads the source as text,
/// so it says nothing of code those readers call; the tests of the mode
/// compare the data folder before and after for that.
#[test]
fn the_mode_for_ai_apps_names_no_network_key_capture_or_file_write() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let own = [
        "meetings_for_ai_apps.rs",
        "meetings_for_ai_apps/protocol.rs",
        "meetings_for_ai_apps/tools.rs",
    ];
    let never = [
        // The network.
        "ureq",
        "tungstenite",
        "rustls",
        "std::net",
        "TcpStream",
        "TcpListener",
        "UdpSocket",
        // Keys, capture, other programs and the app itself.
        "provider_keys",
        "security_framework",
        "microphone",
        "screen_reader",
        "Command::new",
        "open::that",
        "tauri::",
        "updater",
        // Writing.
        "fs::write",
        "File::create",
        "OpenOptions",
        "create_dir",
        "remove_file",
        "remove_dir",
        "fs::rename",
        "eprintln!",
        "println!",
    ];
    for file in own {
        let text = std::fs::read_to_string(root.join(file)).expect(file);
        // Comments describe what the mode does not do, in those words.
        let code: String = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(code.len() > 500, "{file} was not read");
        for name in never {
            assert!(!code.contains(name), "{file} names {name}");
        }
    }
    // The reader of the meetings folder exposes reads only.
    let reader = std::fs::read_to_string(root.join("meeting_history/shared.rs")).unwrap();
    let (reading, setting) = reader
        .split_once("impl Store {")
        .expect("the app's setter follows the reader");
    for name in ["change(", "write", "keep(", "delete", "rename", "fs::"] {
        let code: String = reading
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect();
        assert!(!code.contains(name), "the reader names {name}");
    }
    assert!(setting.contains("set_shared_with_ai_apps"));
    // The app's start asks for the mode before it builds anything.
    let lib = std::fs::read_to_string(root.join("lib.rs")).unwrap();
    let run = lib.split_once("pub fn run() {").expect("run").1;
    let asked = run.find("meetings_for_ai_apps::asked").expect("it asks");
    let app = run.find("run_application()").expect("then the app");
    assert!(asked < app);
    assert!(!run[..asked].contains("tauri"));
}
