//! Every test uses its own temporary folder; none touches the real
//! Application Support directory. All content is fictional.

use super::*;

pub(super) struct Folder(PathBuf);

impl Folder {
    pub(super) fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "talkqte-history-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    pub(super) fn root(&self) -> PathBuf {
        self.0.join(DIR)
    }

    pub(super) fn store(&self) -> Store {
        Store::open(Some(self.root()), false)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn content(started_at_ms: u64, line: &str) -> Content {
    Content {
        recording_ids: Vec::new(),
        transcript_cut: None,
        cue_outcomes: None,
        cue_outcome_history: None,
        started_at_ms,
        duration_ms: 1_800_000,
        sources: Sources::Microphone,
        application: None,
        transcribed_by: Some("Deepgram".into()),
        transcript: vec![Line {
            at_ms: 4_000,
            end_ms: None,
            label: None,
            echo: false,
            marked: false,
            speaker_id: None,
            text: line.into(),
        }],
        speaker_names: BTreeMap::new(),
        speaker_merges: BTreeMap::new(),
        notes: "Bring the fictional ladder.".into(),
        focus: Vec::new(),
        cues: vec![Cue {
            at_ms: 5_000,
            kind: "Timing".into(),
            question: "What date should we aim for?".into(),
            evidence: line.into(),
        }],
        meeting_notes: Some("## Decisions\n\n- Review takes two days.".into()),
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
    }
}

#[test]
fn a_kept_meeting_is_listed_opened_renamed_and_deleted_for_good() {
    let folder = Folder::new("round-trip");
    let store = folder.store();
    assert_eq!(store.list(None).meetings, vec![]);
    let kept = store
        .keep(
            "Orchard  planning\n",
            content(1_000, "Legal said review takes two days."),
        )
        .unwrap();
    assert!(valid_id(&kept.id));
    assert_eq!(kept.title, "Orchard planning", "spaces are tidied");
    assert!(kept.has_meeting_notes);

    let opened = store.open_meeting(&kept.id).unwrap();
    assert_eq!(
        opened.content,
        content(1_000, "Legal said review takes two days.")
    );

    let renamed = store.rename(&kept.id, "Orchard review").unwrap();
    assert_eq!(renamed.revision, 2);
    assert_eq!(store.list(None).meetings[0].title, "Orchard review");
    assert_eq!(
        store.open_meeting(&kept.id).unwrap().title,
        "Orchard review"
    );

    store.delete(&kept.id).unwrap();
    assert!(store.list(None).meetings.is_empty());
    assert!(!folder.root().join(&kept.id).exists(), "its folder is gone");
    assert_eq!(store.open_meeting(&kept.id), Err(Error::Missing));
}

#[test]
fn the_ask_question_count_survives_reopening_and_older_meetings_have_none() {
    let folder = Folder::new("questions-asked");
    let mut asked = content(1_000, "The fictional shed key is under the mat.");
    asked.questions_asked = Some(3);
    let kept = folder.store().keep("Shed handover", asked).unwrap();
    let older = folder
        .store()
        .keep("Gate sign", content(2_000, "The sign costs less."))
        .unwrap();

    // A fresh store over the same folder, as after a restart.
    let reopened = folder.store();
    assert_eq!(
        reopened
            .open_meeting(&kept.id)
            .unwrap()
            .content
            .questions_asked,
        Some(3)
    );
    let old = reopened.open_meeting(&older.id).unwrap();
    assert_eq!(old.content.questions_asked, None, "unknown, not zero");

    // A file written before the count existed has no such key and reads as
    // unknown; writing it back adds none.
    let json = serde_json::to_value(&old).unwrap();
    assert!(json.get("questionsAsked").is_none());
    let read: Meeting = serde_json::from_value(json).unwrap();
    assert_eq!(read.content.questions_asked, None);
}

#[test]
fn the_list_is_newest_first_and_search_matches_every_word_in_title_or_text() {
    let folder = Folder::new("search");
    let store = folder.store();
    let older = store
        .keep("Gate sign", content(1_000, "The sign costs less."))
        .unwrap();
    let newer = store
        .keep(
            "Compost rota",
            content(2_000, "Legal said review takes two days."),
        )
        .unwrap();
    let ids = |listing: Listing| {
        listing
            .meetings
            .into_iter()
            .map(|m| m.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(store.list(None)),
        vec![newer.id.clone(), older.id.clone()]
    );
    assert_eq!(
        ids(store.list(Some("REVIEW legal"))),
        vec![newer.id.clone()]
    );
    assert_eq!(ids(store.list(Some("gate"))), vec![older.id.clone()]);
    // Notes, cues and meeting notes are searched too.
    assert_eq!(ids(store.list(Some("ladder"))).len(), 2);
    assert!(ids(store.list(Some("orchard"))).is_empty());
    assert_eq!(
        ids(store.list(Some("   "))).len(),
        2,
        "a blank query lists all"
    );
}

#[cfg(unix)]
#[test]
fn files_and_folders_are_owner_only_and_no_temporary_file_is_left() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("modes");
    let store = folder.store();
    let kept = store.keep("Fictional sync", content(1, "Hello.")).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&folder.root()), 0o700);
    assert_eq!(mode(&folder.root().join(&kept.id)), 0o700);
    assert_eq!(mode(&folder.root().join(INDEX)), 0o600);
    assert_eq!(mode(&folder.root().join(&kept.id).join(MEETING)), 0o600);
    let names: Vec<_> = fs::read_dir(folder.root().join(&kept.id))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from(MEETING)]);
}

#[test]
fn a_stored_meeting_holds_no_audio_key_or_name_and_no_focus_field_when_none_was_set() {
    let folder = Folder::new("fields");
    let store = folder.store();
    let kept = store.keep("Fictional sync", content(1, "Hello.")).unwrap();
    let value: Value =
        serde_json::from_slice(&fs::read(folder.root().join(&kept.id).join(MEETING)).unwrap())
            .unwrap();
    let keys: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "cues",
            "durationMs",
            "id",
            "meetingNotes",
            "notes",
            "revision",
            "sources",
            "startedAtMs",
            "title",
            "transcribedBy",
            "transcript",
            "version",
        ]
        .into_iter()
        .collect()
    );
}

#[test]
fn focus_lines_are_kept_shown_and_exported_beside_the_notes_and_older_meetings_read_as_before() {
    let folder = Folder::new("focus");
    let store = folder.store();
    let mut with_focus = content(1, "Hello.");
    with_focus.focus = vec!["Agree the fictional rota".into(), "Seed order owner".into()];
    let kept = store.keep("Fictional rota", with_focus).unwrap();
    let opened = store.open_meeting(&kept.id).unwrap();
    assert_eq!(
        opened.content.focus,
        vec![
            "Agree the fictional rota".to_string(),
            "Seed order owner".to_string()
        ]
    );
    let md = opened.markdown();
    let notes_at = md.find("## Notes").unwrap();
    let focus_at = md
        .find("## Focus\n\n- Agree the fictional rota\n- Seed order owner\n")
        .unwrap();
    assert!(focus_at > notes_at, "focus follows the notes");
    // Never part of prior context.
    let item = opened.context_item().unwrap();
    assert!(!item.excerpt.contains("Seed order owner"));

    // A meeting saved before the field, or without focus, is unchanged.
    let plain = store.keep("Fictional plain", content(2, "Hi.")).unwrap();
    let opened = store.open_meeting(&plain.id).unwrap();
    assert!(opened.content.focus.is_empty());
    assert!(!opened.markdown().contains("## Focus"));

    // Out-of-bounds focus is refused like other out-of-bounds content.
    let mut too_many = content(3, "Hey.");
    too_many.focus = (0..=crate::engine::MAX_FOCUS_LINES)
        .map(|i| format!("Fictional line {i}"))
        .collect();
    assert!(store.keep("Fictional too many", too_many).is_err());
    let mut control = content(4, "Hey.");
    control.focus = vec!["Fictional\u{7}bell".into()];
    assert!(store.keep("Fictional control", control).is_err());
}

#[test]
fn a_newer_history_is_read_only_and_never_overwritten_until_delete_all() {
    let folder = Folder::new("newer");
    let store = folder.store();
    let kept = store.keep("Fictional sync", content(1, "Hello.")).unwrap();
    let index = folder.root().join(INDEX);
    let newer = br#"{"version": 2, "meetings": [], "somethingNew": true}"#;
    fs::write(&index, newer).unwrap();

    let listing = store.list(None);
    assert_eq!(listing.availability, Availability::Newer);
    assert!(listing.meetings.is_empty());
    assert_eq!(store.keep("Another", content(2, "Hi.")), Err(Error::Newer));
    assert_eq!(store.rename(&kept.id, "Renamed"), Err(Error::Newer));
    assert_eq!(store.delete(&kept.id), Err(Error::Newer));
    assert_eq!(fs::read(&index).unwrap(), newer, "left exactly as it was");

    store.delete_all().unwrap();
    assert!(!folder.root().exists());
    assert_eq!(store.list(None).availability, Availability::On);
    assert!(store.keep("Fresh", content(3, "Hi.")).is_ok());
}

#[test]
fn a_newer_meeting_file_is_not_shown_or_changed() {
    let folder = Folder::new("newer-meeting");
    let store = folder.store();
    let kept = store.keep("Fictional sync", content(1, "Hello.")).unwrap();
    let path = folder.root().join(&kept.id).join(MEETING);
    let newer = format!(r#"{{"version": 9, "id": "{}"}}"#, kept.id);
    fs::write(&path, &newer).unwrap();
    let listing = store.list(None);
    assert!(listing.meetings.is_empty());
    assert_eq!(listing.unreadable, 1);
    assert_eq!(store.open_meeting(&kept.id), Err(Error::Newer));
    assert_eq!(store.rename(&kept.id, "Renamed"), Err(Error::Newer));
    assert_eq!(fs::read_to_string(&path).unwrap(), newer);
}

#[test]
fn damaged_oversized_or_out_of_bounds_files_are_not_shown_and_never_replaced() {
    let folder = Folder::new("damaged");
    let store = folder.store();
    let good = store.keep("Good", content(2, "Fine.")).unwrap();
    let bad = store.keep("Bad", content(1, "Fine.")).unwrap();
    let bad_path = folder.root().join(&bad.id).join(MEETING);
    let cases: Vec<Vec<u8>> = vec![
        b"not json".to_vec(),
        br#"{"id": "x"}"#.to_vec(),
        // Version-less: its fields may mean something else.
        serde_json::to_vec(&serde_json::json!({"id": bad.id, "title": "Bad"})).unwrap(),
        // A line beyond the bound.
        {
            let mut long = content(1, &"a".repeat(MAX_LINE_CHARS + 1));
            long.cues.clear();
            render(&MeetingFileOut {
                version: VERSION,
                meeting: &Meeting {
                    recovery_receipts: Vec::new(),
                    line_commitments: Vec::new(),
                    id: bad.id.clone(),
                    title: "Bad".into(),
                    revision: 1,
                    folder: None,
                    archived: false,
                    shared_with_ai_apps: false,
                    content: long,
                },
            })
        },
        // Another meeting's file under this id.
        render(&MeetingFileOut {
            version: VERSION,
            meeting: &store.open_meeting(&good.id).unwrap(),
        }),
        // A control character in the title.
        render(&MeetingFileOut {
            version: VERSION,
            meeting: &Meeting {
                recovery_receipts: Vec::new(),
                line_commitments: Vec::new(),
                id: bad.id.clone(),
                title: "Bad\u{7}".into(),
                revision: 1,
                folder: None,
                archived: false,
                shared_with_ai_apps: false,
                content: content(1, "Fine."),
            },
        }),
    ];
    for bytes in cases {
        fs::write(&bad_path, &bytes).unwrap();
        let listing = store.list(None);
        assert_eq!(
            listing
                .meetings
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec![good.id.as_str()]
        );
        assert_eq!(listing.unreadable, 1);
        assert_eq!(store.open_meeting(&bad.id), Err(Error::Unreadable));
        assert_eq!(store.rename(&bad.id, "Renamed"), Err(Error::Unreadable));
        assert_eq!(fs::read(&bad_path).unwrap(), bytes, "never rewritten");
    }
    // Oversized: not read at all.
    let file = fs::File::create(&bad_path).unwrap();
    file.set_len(MAX_MEETING_BYTES + 1).unwrap();
    drop(file); // Windows blocks a directory move while the fixture is open.
    assert_eq!(store.list(None).unreadable, 1);
    // A deleted meeting can still be removed by itself.
    store.delete(&bad.id).unwrap();
    assert_eq!(store.list(None).unreadable, 0);

    // A damaged index is not replaced by a keep.
    let index = folder.root().join(INDEX);
    fs::write(&index, b"{broken").unwrap();
    assert_eq!(store.keep("New", content(3, "Hi.")), Err(Error::Unreadable));
    assert_eq!(fs::read(&index).unwrap(), b"{broken");
    assert_eq!(store.list(None).unreadable, 1);
    assert_eq!(store.delete_all(), Ok(0));
    assert!(!folder.root().exists());
}

#[test]
fn ids_and_titles_are_checked_before_any_path_or_write() {
    let folder = Folder::new("ids");
    let store = folder.store();
    for id in [
        "",
        "../index",
        "ABCDEF0123456789abcdef0123456789",
        "a/b",
        &"a".repeat(33),
    ] {
        assert!(!valid_id(id));
        assert_eq!(store.open_meeting(id), Err(Error::Missing));
        assert_eq!(store.delete(id), Err(Error::Missing));
    }
    assert_eq!(store.keep("   ", content(1, "Hi.")), Err(Error::Title));
    assert_eq!(
        store.keep(&"t".repeat(MAX_TITLE_CHARS + 1), content(1, "Hi.")),
        Err(Error::Title)
    );
    assert!(!folder.root().exists(), "nothing was written");
}

#[test]
fn out_of_bounds_content_and_a_full_history_are_refused() {
    let folder = Folder::new("bounds");
    let store = folder.store();
    let mut long_notes = content(1, "Hi.");
    long_notes.notes = "n".repeat(MAX_NOTES_CHARS + 1);
    assert_eq!(store.keep("Long", long_notes), Err(Error::Invalid));
    let mut labelled = content(1, "Hi.");
    labelled.transcript[0].label = Some(Label::Them);
    assert_eq!(
        store.keep("Labels without both sources", labelled),
        Err(Error::Invalid)
    );
    let mut named = content(1, "Hi.");
    named.application = Some("Fictional Call".into());
    assert_eq!(
        store.keep("A name for a microphone meeting", named),
        Err(Error::Invalid)
    );

    // A full index refuses another meeting rather than dropping one.
    let entries: Vec<Summary> = (0..MAX_MEETINGS)
        .map(|n| Summary {
            recording_ids: Vec::new(),
            id: format!("{n:032x}"),
            title: "Fictional".into(),
            revision: 1,
            started_at_ms: n as u64,
            duration_ms: 0,
            sources: Sources::Microphone,
            has_meeting_notes: false,
            has_notes: false,
            folder: None,
            archived: false,
            shared_with_ai_apps: false,
        })
        .collect();
    Store::write_index_data(
        &folder.root(),
        &IndexData {
            meetings: entries,
            ..IndexData::default()
        },
    )
    .unwrap();
    assert_eq!(store.keep("One more", content(1, "Hi.")), Err(Error::Full));
}

#[test]
fn an_update_replaces_content_and_keeps_the_title() {
    let folder = Folder::new("update");
    let store = folder.store();
    let kept = store.keep("Fictional sync", content(1, "Hello.")).unwrap();
    let mut later = content(1, "Hello.");
    later.notes = "Added after the meeting.".into();
    let updated = store.update(&kept.id, later.clone()).unwrap();
    assert_eq!(updated.title, "Fictional sync");
    assert_eq!(updated.revision, 2);
    assert_eq!(store.open_meeting(&kept.id).unwrap().content, later);
}

#[test]
fn a_lab_run_or_a_launch_without_a_folder_reads_and_writes_nothing() {
    let folder = Folder::new("lab");
    let person = folder.store();
    person
        .keep("The person's meeting", content(1, "Hello."))
        .unwrap();
    let before = fs::read(folder.root().join(INDEX)).unwrap();

    let lab = Store::open(Some(folder.root()), true);
    assert_eq!(lab.availability(), Availability::LabRun);
    let listing = lab.list(None);
    assert_eq!(listing.availability, Availability::LabRun);
    assert!(listing.meetings.is_empty(), "the lab never sees them");
    assert_eq!(lab.keep("Lab take", content(2, "Hi.")), Err(Error::Off));
    assert_eq!(lab.delete_all(), Err(Error::Off));
    assert_eq!(fs::read(folder.root().join(INDEX)).unwrap(), before);

    let nowhere = Store::open(None, false);
    assert_eq!(nowhere.availability(), Availability::Unavailable);
    assert_eq!(nowhere.keep("Anything", content(1, "Hi.")), Err(Error::Off));
}

#[test]
fn every_lab_launch_setting_turns_the_history_off() {
    for name in crate::settings::LAB_SETTINGS {
        assert!(
            crate::settings::lab_run_in(|present| present == *name),
            "{name}"
        );
    }
    assert!(!crate::settings::lab_run_in(|_| false));
}

/// A fixed version-1 file, so a later format has to read or migrate it.
#[test]
fn a_version_one_meeting_file_is_read() {
    let folder = Folder::new("fixture");
    let store = folder.store();
    let id = "0123456789abcdef0123456789abcdef";
    owner_only_dir(&folder.root().join(id)).unwrap();
    fs::write(
        folder.root().join(INDEX),
        format!(
            r#"{{"version":1,"meetings":[{{"id":"{id}","title":"Fictional planning","revision":1,"startedAtMs":1795000000000,"durationMs":60000,"sources":"both"}}]}}"#
        ),
    )
    .unwrap();
    fs::write(
        folder.root().join(id).join(MEETING),
        format!(
            r#"{{"version":1,"id":"{id}","title":"Fictional planning","revision":1,"startedAtMs":1795000000000,"durationMs":60000,"sources":"both","transcript":[{{"atMs":1000,"label":"you","text":"I can bring the ladder."}},{{"atMs":2000,"label":"you","echo":true,"text":"Thanks."}},{{"atMs":2100,"label":"them","text":"Thanks."}}],"notes":"","cues":[]}}"#
        ),
    )
    .unwrap();
    let listing = store.list(None);
    assert_eq!(listing.meetings.len(), 1);
    assert!(!listing.meetings[0].has_meeting_notes);
    assert!(listing.folders.is_empty());
    assert!(listing.meetings[0].folder.is_none());
    // The old files remain writable; creating/assigning/deleting a new folder
    // neither refuses nor drops the legacy meeting.
    store.create_folder("Fictional project").unwrap();
    store.set_folder(id, Some("Fictional project")).unwrap();
    store.delete_folder("Fictional project").unwrap();
    let meeting = store.open_meeting(id).unwrap();
    assert!(meeting.folder.is_none());
    assert_eq!(meeting.content.sources, Sources::Both);
    assert!(meeting.content.transcript[1].echo);
    assert_eq!(meeting.content.transcript[2].label, Some(Label::Them));
}

#[test]
fn a_kept_meeting_exports_notes_cues_and_transcript_without_unkept_fields() {
    let folder = Folder::new("export");
    let store = folder.store();
    let mut both = content(1_795_000_000_000, "Legal said review takes two days.");
    both.sources = Sources::Both;
    both.transcript = vec![
        Line {
            at_ms: 4_000,
            end_ms: None,
            label: Some(Label::You),
            echo: false,
            marked: false,
            speaker_id: None,
            text: "Can we ship Friday?".into(),
        },
        Line {
            at_ms: 5_000,
            end_ms: None,
            label: Some(Label::You),
            echo: true,
            marked: false,
            speaker_id: None,
            text: "Legal said review takes two days.".into(),
        },
        Line {
            at_ms: 5_100,
            end_ms: None,
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: None,
            text: "Legal said review takes two days.".into(),
        },
    ];
    let kept = store.keep("Orchard review", both).unwrap();
    let markdown = store.open_meeting(&kept.id).unwrap().markdown();
    assert!(markdown.starts_with("# Orchard review\n\n"));
    assert!(markdown.contains("Length 30:00 · Microphone and system audio"));
    assert!(!markdown.contains("Fictional Call"));
    assert!(markdown.contains("Bring the fictional ladder."));
    assert!(markdown.contains("## Decisions\n\n- Review takes two days."));
    assert!(markdown.contains("- 00:05 · Timing: What date should we aim for?"));
    assert!(markdown.contains("Transcribed by Deepgram. Speakers are not identified."));
    assert!(markdown.contains("the application's audio"));
    assert!(markdown.contains("- 00:04 You: Can we ship Friday?"));
    assert!(markdown
        .contains("- 00:05 You (likely an echo of Them): Legal said review takes two days."));
    assert!(markdown.contains("- 00:05 Them: Legal said review takes two days."));

    let mut named = content(1_795_000_000_000, "Hello.");
    named.sources = Sources::Both;
    named.application = Some("Fictional Call".into());
    named.transcript[0].label = Some(Label::Them);
    let named_summary = store.keep("Named call", named).unwrap();
    let named_md = store.open_meeting(&named_summary.id).unwrap().markdown();
    assert!(named_md.contains("Microphone and Fictional Call"));
    assert!(named_md.contains("Fictional Call's audio"));
}

#[test]
fn a_kept_meeting_context_item_sends_notes_and_meeting_notes_only_never_transcript() {
    use crate::context::{NoteSource, Provider, MAX_EXCERPT_CHARS};
    let folder = Folder::new("context");
    let store = folder.store();

    let with_notes = store
        .keep(
            "Orchard planning",
            content(1_795_000_000_000, "Secret transcript sentence."),
        )
        .unwrap();
    let mut empty_notes = content(1_795_000_100_000, "Another transcript line.");
    empty_notes.notes = "   ".into();
    empty_notes.meeting_notes = None;
    let _without_notes = store.keep("Empty notes", empty_notes).unwrap();

    let mut long_notes = content(1_795_000_200_000, "Transcript omitted.");
    long_notes.notes = "a".repeat(MAX_EXCERPT_CHARS + 500);
    long_notes.meeting_notes = None;
    let bounded = store.keep("Long notes", long_notes).unwrap();

    let mut source = HistorySource::read(&store).unwrap();
    assert_eq!(source.provider(), Provider::History);
    assert_eq!(source.skipped, 1, "meeting without notes is skipped");
    let summaries = source.summaries();
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].source_id, bounded.id);
    assert_eq!(summaries[0].original_chars, Some(MAX_EXCERPT_CHARS + 500));
    assert_eq!(summaries[1].source_id, with_notes.id);
    assert_eq!(summaries[1].original_chars, None);

    let fetched = source.fetch(std::slice::from_ref(&with_notes.id)).unwrap();
    assert_eq!(fetched.len(), 1);
    let item = &fetched[0];
    assert_eq!(item.provider, Provider::History);
    assert_eq!(item.revision, 1);
    assert_eq!(item.original_chars, None);
    assert!(item.excerpt.contains("Meeting notes:"));
    assert!(item.excerpt.contains("Review takes two days."));
    assert!(item.excerpt.contains("Your notes:"));
    assert!(item.excerpt.contains("Bring the fictional ladder."));
    assert!(!item.excerpt.contains("Secret transcript sentence."));
    assert!(!item.excerpt.contains("What date should we aim for?"));

    let bounded_item = source.fetch(&[bounded.id]).unwrap();
    assert_eq!(bounded_item[0].excerpt.chars().count(), MAX_EXCERPT_CHARS);
    assert_eq!(
        bounded_item[0].original_chars,
        Some(MAX_EXCERPT_CHARS + 500)
    );

    let lab = Store::open(Some(folder.root()), true);
    assert!(matches!(HistorySource::read(&lab), Err(Error::Off)));
}

#[test]
fn folders_can_be_created_assigned_renamed_searched_and_deleted_without_losing_meetings() {
    let folder = Folder::new("folders");
    let store = folder.store();

    let first = store
        .keep("Orchard sync", content(1_000, "Gate bolts need checking."))
        .unwrap();
    let second = store
        .keep(
            "Compost planning",
            content(2_000, "Legal said review takes two days."),
        )
        .unwrap();
    assert_eq!(first.folder, None);
    assert_eq!(second.folder, None);

    // Validation and duplicate checks.
    assert_eq!(store.create_folder("   "), Err(Error::Folder));
    assert_eq!(
        store.create_folder(&"f".repeat(MAX_FOLDER_CHARS + 1)),
        Err(Error::Folder)
    );
    assert_eq!(store.create_folder("Client\u{7}"), Err(Error::Folder));
    assert_eq!(store.create_folder("Client\u{202E}A"), Err(Error::Folder));

    assert_eq!(
        store.create_folder("  Client   A \n").unwrap(),
        vec!["Client A"]
    );
    assert_eq!(store.create_folder("client a"), Err(Error::FolderExists));
    assert_eq!(
        store.create_folder("Project B").unwrap(),
        vec!["Client A", "Project B"]
    );

    // Assigning to a missing folder is refused.
    assert_eq!(
        store.set_folder(&first.id, Some("Missing")),
        Err(Error::FolderMissing)
    );

    // Assign first meeting to Client A (case-insensitive match stores canonical name).
    let moved = store.set_folder(&first.id, Some("client a")).unwrap();
    assert_eq!(moved.folder.as_deref(), Some("Client A"));
    assert_eq!(moved.revision, 2);
    assert_eq!(
        store.open_meeting(&first.id).unwrap().folder.as_deref(),
        Some("Client A")
    );

    // Updating content preserves the folder assignment.
    let mut updated_content = content(1_000, "Gate bolts need checking.");
    updated_content.notes = "Updated notes inside folder.".into();
    let updated = store.update(&first.id, updated_content).unwrap();
    assert_eq!(updated.folder.as_deref(), Some("Client A"));

    // Search filters across unfiled and foldered meetings, and matches folder name.
    let listing = store.list(None);
    assert_eq!(listing.folders, vec!["Client A", "Project B"]);
    assert_eq!(listing.meetings.len(), 2);
    assert_eq!(store.list(Some("Client A")).meetings.len(), 1);
    assert_eq!(store.list(Some("Client A")).meetings[0].id, first.id);
    let ladder_matches = store.list(Some("ladder")).meetings;
    assert_eq!(ladder_matches.len(), 1);
    assert_eq!(ladder_matches[0].id, second.id);
    assert_eq!(store.list(Some("Updated notes")).meetings[0].id, first.id);

    // Renaming a folder updates all meetings inside it and prevents collisions.
    assert_eq!(
        store.rename_folder("Client A", "project b"),
        Err(Error::FolderExists)
    );
    assert_eq!(
        store.rename_folder("Missing", "Other"),
        Err(Error::FolderMissing)
    );
    assert_eq!(
        store.rename_folder("Client A", "Client Alpha").unwrap(),
        vec!["Client Alpha", "Project B"]
    );
    assert_eq!(
        store.open_meeting(&first.id).unwrap().folder.as_deref(),
        Some("Client Alpha")
    );
    assert_eq!(store.open_meeting(&second.id).unwrap().folder, None);

    // Deleting a folder moves its meetings back to unfiled (None) and never deletes them.
    assert_eq!(
        store.delete_folder("Client Alpha").unwrap(),
        vec!["Project B"]
    );
    assert_eq!(store.open_meeting(&first.id).unwrap().folder, None);
    let after_delete = store.list(None);
    assert_eq!(after_delete.folders, vec!["Project B"]);
    assert_eq!(after_delete.meetings.len(), 2);

    // Assigning and explicitly unfiling back to None works.
    store.set_folder(&second.id, Some("Project B")).unwrap();
    let unfiled = store.set_folder(&second.id, None).unwrap();
    assert_eq!(unfiled.folder, None);

    // Lab runs neither read nor modify folders.
    let lab = Store::open(Some(folder.root()), true);
    assert!(lab.list(None).folders.is_empty());
    assert_eq!(lab.create_folder("Lab folder"), Err(Error::Off));
    assert_eq!(lab.rename_folder("Project B", "Lab"), Err(Error::Off));
    assert_eq!(lab.delete_folder("Project B"), Err(Error::Off));
    assert_eq!(
        lab.set_folder(&first.id, Some("Project B")),
        Err(Error::Off)
    );
    assert_eq!(store.list(None).folders, vec!["Project B"]);
}

#[test]
fn newer_history_and_invalid_folder_fields_are_handled_safely() {
    let folder = Folder::new("folder-safety");
    let store = folder.store();
    store.create_folder("Client A").unwrap();
    let kept = store.keep("Fictional sync", content(1, "Hello.")).unwrap();
    store.set_folder(&kept.id, Some("Client A")).unwrap();

    // A meeting file with an out-of-bounds folder name is marked unreadable and untouched.
    let meeting_path = folder.root().join(&kept.id).join(MEETING);
    let mut bad_meeting = store.open_meeting(&kept.id).unwrap();
    bad_meeting.folder = Some("x".repeat(MAX_FOLDER_CHARS + 1));
    let bad_bytes = render(&MeetingFileOut {
        version: VERSION,
        meeting: &bad_meeting,
    });
    fs::write(&meeting_path, &bad_bytes).unwrap();
    let listing = store.list(None);
    assert_eq!(listing.unreadable, 1);
    assert!(listing.meetings.is_empty());
    assert_eq!(fs::read(&meeting_path).unwrap(), bad_bytes);

    // Newer index version blocks folder mutations without overwriting index.json.
    let index_path = folder.root().join(INDEX);
    let newer = br#"{"version": 2, "meetings": [], "folders": ["Future"]}"#;
    fs::write(&index_path, newer).unwrap();
    assert_eq!(store.create_folder("Client B"), Err(Error::Newer));
    assert_eq!(store.rename_folder("Future", "Renamed"), Err(Error::Newer));
    assert_eq!(store.delete_folder("Future"), Err(Error::Newer));
    assert_eq!(fs::read(&index_path).unwrap(), newer);
}

#[test]
fn archived_flag_persists_and_stays_backwards_compatible_with_v1_files() {
    let folder = Folder::new("archived-compat");
    let store = folder.store();
    let id = "abcdef0123456789abcdef0123456789";
    owner_only_dir(&folder.root().join(id)).unwrap();
    fs::write(
        folder.root().join(INDEX),
        format!(
            r#"{{"version":1,"meetings":[{{"id":"{id}","title":"Version one","revision":1,"startedAtMs":1795000000000,"durationMs":60000,"sources":"microphone"}}]}}"#
        ),
    )
    .unwrap();
    fs::write(
        folder.root().join(id).join(MEETING),
        format!(
            r#"{{"version":1,"id":"{id}","title":"Version one","revision":1,"startedAtMs":1795000000000,"durationMs":60000,"sources":"microphone","transcript":[],"notes":"Legacy note.","cues":[]}}"#
        ),
    )
    .unwrap();

    let listing = store.list(None);
    assert_eq!(listing.meetings.len(), 1);
    assert!(!listing.meetings[0].archived);
    assert!(!store.open_meeting(id).unwrap().archived);

    let archived = store.set_archived(id, true).unwrap();
    assert!(archived.archived);
    assert_eq!(archived.revision, 2);
    assert!(store.list(None).meetings[0].archived);
    assert!(store.open_meeting(id).unwrap().archived);

    let unarchived = store.set_archived(id, false).unwrap();
    assert!(!unarchived.archived);
    assert_eq!(unarchived.revision, 3);
    assert!(!store.open_meeting(id).unwrap().archived);

    assert_eq!(store.set_archived("bad-id", true), Err(Error::Missing));
}

#[test]
fn suggest_prior_context_ranks_keyword_overlap_falls_back_to_recency_and_excludes_archived_or_empty(
) {
    use crate::context::{Provider, MAX_EXCERPT_CHARS};
    let folder = Folder::new("suggest");
    let store = folder.store();

    let mut only_transcript = content(1_795_000_050_000, "Orchard secret transcript line.");
    only_transcript.notes = "General logistics.".into();
    only_transcript.meeting_notes = None;
    let transcript_id = store.keep("General sync", only_transcript).unwrap().id;

    let mut archived_match = content(1_795_000_060_000, "Hello.");
    archived_match.notes = "Orchard gate latch checklist.".into();
    let archived_id = store
        .keep("Archived orchard meeting", archived_match)
        .unwrap()
        .id;
    store.set_archived(&archived_id, true).unwrap();

    let mut empty_match = content(1_795_000_070_000, "Orchard transcript.");
    empty_match.notes = "   ".into();
    empty_match.meeting_notes = None;
    let empty_id = store.keep("Orchard empty", empty_match).unwrap().id;

    let mut old_match = content(1_795_000_010_000, "Secret transcript line.");
    old_match.notes = "Inspect south latch.".into();
    old_match.meeting_notes = Some("## Decisions\n\n- Confirm supplier delivery.".into());
    let old_match_id = store.keep("Orchard gate supplier", old_match).unwrap().id;

    let mut recent_other = content(1_795_000_080_000, "Recent transcript.");
    recent_other.notes = "Review seed invoices.".into();
    recent_other.meeting_notes = None;
    let recent_other_id = store.keep("Budget check", recent_other).unwrap().id;

    let mut newest_long = content(1_795_000_090_000, "Latest transcript.");
    newest_long.notes = "x".repeat(MAX_EXCERPT_CHARS + 200);
    newest_long.meeting_notes = None;
    let newest_long_id = store.keep("Weekly notes", newest_long).unwrap().id;

    // With Focus matching "orchard" and "latch", old_match ranks #1 despite being oldest,
    // and recency fills the remaining slots up to max_items = 3.
    let suggested = store
        .suggest_prior_context(&["Check orchard latch".into()], Some("Live session"), 3)
        .unwrap();
    let ids: Vec<&str> = suggested.iter().map(|i| i.source_id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            old_match_id.as_str(),
            newest_long_id.as_str(),
            recent_other_id.as_str()
        ]
    );
    assert!(!ids.contains(&archived_id.as_str()));
    assert!(!ids.contains(&empty_id.as_str()));
    assert!(!ids.contains(&transcript_id.as_str()));
    assert_eq!(suggested[0].provider, Provider::History);
    assert!(!suggested[0].excerpt.contains("Secret transcript line."));
    assert_eq!(suggested[1].excerpt.chars().count(), MAX_EXCERPT_CHARS);

    // Without Focus, session title keywords ("budget") rank budget meeting first.
    let by_title = store
        .suggest_prior_context(&[], Some("Budget planning"), 2)
        .unwrap();
    assert_eq!(by_title[0].source_id, recent_other_id);

    // Without Focus or meaningful session title ("Live session"), falls back to newest non-archived.
    let fallback = store
        .suggest_prior_context(&[], Some("Live session"), 2)
        .unwrap();
    assert_eq!(
        fallback
            .iter()
            .map(|i| i.source_id.as_str())
            .collect::<Vec<_>>(),
        vec![newest_long_id.as_str(), recent_other_id.as_str()]
    );

    // Lab runs never read kept meetings.
    let lab = Store::open(Some(folder.root()), true);
    assert_eq!(lab.suggest_prior_context(&[], None, 3), Err(Error::Off));
}

#[test]
fn v1_meetings_without_speaker_fields_still_load_and_speaker_renames_persist() {
    let folder = Folder::new("speaker-names");
    let store = folder.store();

    // Create a meeting without speaker names or speaker IDs: verify skip_serializing_if omits them.
    let plain_summary = store
        .keep("Plain v1 meeting", content(1_000, "No diarized speakers."))
        .unwrap();
    let plain_path = folder.root().join(&plain_summary.id).join(MEETING);
    let plain_raw = fs::read_to_string(&plain_path).unwrap();
    assert!(!plain_raw.contains("speakerNames"));
    assert!(!plain_raw.contains("speakerId"));

    // Write a pure v1 JSON file without speakerNames or speakerId and verify it loads cleanly.
    let v1_json = serde_json::json!({
        "version": 1,
        "id": plain_summary.id,
        "title": "Plain v1 meeting",
        "revision": 1,
        "startedAtMs": 1_000,
        "durationMs": 600_000,
        "sources": "both",
        "transcript": [
            { "atMs": 2_000, "label": "them", "text": "Hello from v1." }
        ],
        "notes": "",
        "cues": []
    });
    fs::write(&plain_path, serde_json::to_vec_pretty(&v1_json).unwrap()).unwrap();
    let loaded_v1 = store.open_meeting(&plain_summary.id).unwrap();
    assert!(loaded_v1.content.speaker_names.is_empty());
    assert_eq!(loaded_v1.content.transcript[0].speaker_id, None);

    // Diarized meeting with speaker IDs: rename speaker 0 and verify persistence, search, and export.
    let mut diarized = content(2_000, "Unused");
    diarized.sources = Sources::Both;
    diarized.transcript = vec![
        Line {
            at_ms: 1_000,
            end_ms: None,
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: Some(0),
            text: "Let us finalize the rota.".into(),
        },
        Line {
            at_ms: 2_000,
            end_ms: None,
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: Some(1),
            text: "Agreed on Friday.".into(),
        },
        Line {
            at_ms: 3_000,
            end_ms: None,
            label: Some(Label::You),
            echo: false,
            marked: false,
            speaker_id: None,
            text: "I will bring the keys.".into(),
        },
    ];
    let kept = store.keep("Diarized sync", diarized).unwrap();
    let renamed = store
        .rename_speaker(&kept.id, 0, "  Priya   Patel ")
        .unwrap();
    assert_eq!(renamed.revision, 2);
    assert_eq!(
        renamed.content.speaker_names.get(&0).map(String::as_str),
        Some("Priya Patel")
    );

    // Search matches renamed speaker names.
    let hits = store.list(Some("Priya")).meetings;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, kept.id);

    // Export uses resolved speaker names.
    let md = store.open_meeting(&kept.id).unwrap().markdown();
    assert!(md.contains("- 00:01 Priya Patel: Let us finalize the rota."));
    assert!(md.contains("- 00:02 Speaker 2: Agreed on Friday."));
    assert!(md.contains("- 00:03 You: I will bring the keys."));

    // Validation rejects overlong/control speaker names.
    assert_eq!(
        store.rename_speaker(&kept.id, 0, &"x".repeat(81)),
        Err(Error::SpeakerName)
    );
    assert_eq!(
        store.rename_speaker(&kept.id, 0, "Priya\n"),
        Err(Error::SpeakerName)
    );

    assert_eq!(
        store.rename_speaker(&kept.id, 99, "Invented"),
        Err(Error::SpeakerName)
    );
    assert_eq!(
        store
            .open_meeting(&kept.id)
            .unwrap()
            .content
            .speaker_names
            .len(),
        1
    );

    // Blank name resets back to default and omits speakerNames from disk JSON.
    let reset = store.rename_speaker(&kept.id, 0, "   ").unwrap();
    assert!(reset.content.speaker_names.is_empty());
    let raw_after = fs::read_to_string(folder.root().join(&kept.id).join(MEETING)).unwrap();
    assert!(!raw_after.contains("speakerNames"));
}

#[test]
fn long_meetings_over_400_lines_keep_and_export_intact() {
    let folder = Folder::new("long-meeting");
    let store = folder.store();
    let mut long = content(1_795_000_000_000, "First fictional line.");
    long.sources = Sources::Both;
    long.transcript = (0..1_500u64)
        .map(|i| Line {
            at_ms: i * 4_000,
            end_ms: None,
            label: Some(if i % 2 == 0 { Label::You } else { Label::Them }),
            echo: false,
            marked: false,
            speaker_id: None,
            text: format!("Fictional planning line {i}."),
        })
        .collect();
    long.duration_ms = 6_000_000;
    let kept = store.keep("Long planning call", long).unwrap();
    let opened = store.open_meeting(&kept.id).unwrap();
    assert_eq!(opened.content.transcript.len(), 1_500);
    assert_eq!(
        opened.content.transcript[0].text,
        "Fictional planning line 0."
    );
    assert_eq!(
        opened.content.transcript[1_499].text,
        "Fictional planning line 1499."
    );
    let md = opened.markdown();
    assert!(md.contains("Fictional planning line 0."));
    assert!(md.contains("Fictional planning line 1499."));
}

#[test]
fn folder_changes_preserve_archives_and_recover_from_an_uncommitted_file_copy() {
    let folder = Folder::new("folder-commit-point");
    let store = folder.store();
    store.create_folder("Client A").unwrap();
    let kept = store
        .keep("Fictional orchard", content(1, "Gate review."))
        .unwrap();
    store.set_folder(&kept.id, Some("Client A")).unwrap();
    store.set_archived(&kept.id, true).unwrap();

    // Simulate a file written before an interrupted folder rename commits its index.
    let mut pending = store.open_meeting(&kept.id).unwrap();
    pending.folder = Some("Uncommitted rename".into());
    Store::write_meeting(&folder.root(), &mut pending).unwrap();
    let reopened = folder.store();
    assert_eq!(
        reopened.open_meeting(&kept.id).unwrap().folder.as_deref(),
        Some("Client A")
    );
    assert_eq!(reopened.list(Some("Client A")).meetings.len(), 1);
    assert!(reopened.list(Some("Uncommitted")).meetings.is_empty());
    let updated = reopened
        .update(&kept.id, content(1, "Gate reviewed."))
        .unwrap();
    assert_eq!(updated.folder.as_deref(), Some("Client A"));
    assert!(updated.archived);

    reopened.rename_folder("Client A", "Project B").unwrap();
    reopened.delete_folder("Project B").unwrap();
    let unfiled = reopened.open_meeting(&kept.id).unwrap();
    assert!(unfiled.folder.is_none());
    assert!(unfiled.archived);
    assert!(reopened
        .suggest_prior_context(&[], None, 3)
        .unwrap()
        .is_empty());
    reopened.set_archived(&kept.id, false).unwrap();
    assert_eq!(
        reopened.suggest_prior_context(&[], None, 3).unwrap().len(),
        1
    );
}

#[test]
fn organization_survives_reopen_filters_and_unrelated_updates_without_losing_hidden_order() {
    let dir = Folder::new("organization");
    let store = dir.store();
    store.create_folder("Orchard").unwrap();
    let mut ids = Vec::new();
    for n in 1..=5 {
        let saved = store
            .keep(
                &format!("Fictional {n}"),
                content(n * 1_000, "Shared fictional content"),
            )
            .unwrap();
        store.set_folder(&saved.id, Some("Orchard")).unwrap();
        ids.push(saved.id);
    }
    store.set_archived(&ids[1], true).unwrap();
    // Move 5 before visible 3; archived 2 and hidden 4 keep their order.
    store
        .position(&ids[4], Some("orchard"), Some(&ids[2]), Placement::Before)
        .unwrap();
    drop(store);
    let store = dir.store();
    let expected = vec![
        ids[0].clone(),
        ids[1].clone(),
        ids[4].clone(),
        ids[2].clone(),
        ids[3].clone(),
    ];
    let listed_ids = |store: &Store| {
        store
            .list(None)
            .meetings
            .into_iter()
            .map(|meeting| meeting.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(listed_ids(&store), expected);
    store
        .position(&ids[0], Some("Orchard"), Some(&ids[3]), Placement::After)
        .unwrap();
    assert_eq!(
        listed_ids(&store),
        vec![
            ids[1].clone(),
            ids[4].clone(),
            ids[2].clone(),
            ids[3].clone(),
            ids[0].clone()
        ]
    );
    store
        .position(&ids[0], Some("Orchard"), Some(&ids[1]), Placement::Before)
        .unwrap();
    store.rename(&ids[2], "Fictional renamed").unwrap();
    store
        .update(&ids[0], content(9_000, "Updated fictional words"))
        .unwrap();
    assert_eq!(listed_ids(&store), expected);
    assert!(store.open_meeting(&ids[1]).unwrap().archived);
    store
        .position(&ids[2], None, None, Placement::After)
        .unwrap();
    assert!(store.open_meeting(&ids[2]).unwrap().folder.is_none());
    assert_eq!(store.list(None).meetings.len(), 5);
    // Notes/transcript remain intact, and automatic context ranking stays by date.
    assert_eq!(
        store.open_meeting(&ids[3]).unwrap().content,
        content(4_000, "Shared fictional content")
    );
}

#[test]
fn organization_rejects_foreign_anchor_missing_folder_invalid_ids_and_lab_writes() {
    let dir = Folder::new("organization-guards");
    let store = dir.store();
    store.create_folder("Orchard").unwrap();
    let a = store.keep("Fictional A", content(1_000, "A")).unwrap();
    let b = store.keep("Fictional B", content(2_000, "B")).unwrap();
    store.set_folder(&b.id, Some("Orchard")).unwrap();
    let before = fs::read(Store::index_path(&dir.root())).unwrap();
    for result in [
        store.position(&a.id, None, Some(&b.id), Placement::Before),
        store.position(&a.id, Some("Missing"), None, Placement::Before),
        store.position("../invalid", None, None, Placement::After),
        store.position(&a.id, None, Some(&a.id), Placement::After),
        store.position(&a.id, None, Some(&"f".repeat(32)), Placement::After),
    ] {
        assert!(result.is_err());
    }
    assert_eq!(fs::read(Store::index_path(&dir.root())).unwrap(), before);
    let lab = Store::open(Some(dir.root()), true);
    assert_eq!(
        lab.position(&a.id, None, None, Placement::Before),
        Err(Error::Off)
    );
    assert_eq!(fs::read(Store::index_path(&dir.root())).unwrap(), before);
}

#[test]
fn legacy_index_order_and_has_notes_derive_from_actual_contents() {
    let dir = Folder::new("organization-legacy");
    let store = dir.store();
    let mut user = content(1_000, "Fictional speech");
    user.meeting_notes = None;
    let a = store.keep("User notes", user).unwrap();
    let mut model = content(2_000, "Fictional speech");
    model.notes.clear();
    let b = store.keep("Model notes", model).unwrap();
    let mut blank = content(3_000, "Transcript is not notes");
    blank.notes = " \n ".into();
    blank.meeting_notes = Some(" \t ".into());
    let c = store.keep("No notes", blank).unwrap();
    let path = Store::index_path(&dir.root());
    let mut legacy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    legacy.as_object_mut().unwrap().remove("order");
    legacy["meetings"].as_array_mut().unwrap().reverse();
    for summary in legacy["meetings"].as_array_mut().unwrap() {
        summary.as_object_mut().unwrap().remove("hasNotes");
    }
    fs::write(&path, render(&legacy)).unwrap();
    let listing = dir.store().list(None);
    assert_eq!(
        listing
            .meetings
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        [c.id.as_str(), b.id.as_str(), a.id.as_str()]
    );
    assert_eq!(
        listing
            .meetings
            .iter()
            .map(|m| m.has_notes)
            .collect::<Vec<_>>(),
        [false, true, true]
    );
    for summary in listing.meetings {
        assert_eq!(
            summary.has_notes,
            store
                .open_meeting(&summary.id)
                .unwrap()
                .context_item()
                .is_some()
        );
    }
    store
        .position(&a.id, None, Some(&c.id), Placement::Before)
        .unwrap();
    assert_eq!(dir.store().list(None).meetings[0].id, a.id);
}

#[test]
fn delete_preserves_saved_content_when_the_replacement_index_cannot_be_written() {
    let folder = Folder::new("delete-index-write-failure");
    let store = folder.store();
    let kept = store
        .keep("Fictional seed planning", content(1, "Keep the seed list."))
        .unwrap();
    let original = store.open_meeting(&kept.id).unwrap();
    let index_before = fs::read(folder.root().join(INDEX)).unwrap();
    // Deterministically refuse the atomic writer's temporary file. This
    // simulates the write failing without filling the host disk or relying
    // on permissions (which behave differently under elevated test users).
    let blocked = folder
        .root()
        .join(format!(".{INDEX}.{}.tmp", std::process::id()));
    fs::create_dir(&blocked).unwrap();

    assert_eq!(store.delete(&kept.id), Err(Error::Write));
    assert_eq!(fs::read(folder.root().join(INDEX)).unwrap(), index_before);
    let reopened = folder.store();
    assert_eq!(reopened.open_meeting(&kept.id).unwrap(), original);
    assert_eq!(reopened.list(None).meetings, vec![kept.clone()]);
    assert_eq!(reopened.list(None).unreadable, 0);

    fs::remove_dir(blocked).unwrap();
    reopened.delete(&kept.id).unwrap();
    assert!(folder.store().list(None).meetings.is_empty());
    assert!(!folder.root().join(kept.id).exists());
}

#[test]
fn interrupted_or_partial_atomic_replacements_preserve_the_saved_meeting() {
    let folder = Folder::new("partial-write-recovery");
    let store = folder.store();
    let kept = store
        .keep(
            "Fictional garden",
            content(1, "Keep the old planting plan."),
        )
        .unwrap();
    let original = store.open_meeting(&kept.id).unwrap();
    let path = Store::meeting_path(&folder.root(), &kept.id);
    let original_bytes = fs::read(&path).unwrap();
    let mut changed = original.clone();
    changed.content.notes = "A revised fictional planting plan.".into();
    let bytes = render(&MeetingFileOut {
        version: VERSION,
        meeting: &changed,
    });

    let failed = PreparedWrite::with_writer(&path, |file| {
        file.write_all(&bytes[..bytes.len() / 2])?;
        Err(std::io::Error::from(std::io::ErrorKind::StorageFull))
    });
    assert!(failed.is_err());
    assert_eq!(fs::read(&path).unwrap(), original_bytes);
    assert_eq!(folder.store().open_meeting(&kept.id).unwrap(), original);
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);

    // A completed temporary file must not become visible before commit,
    // including when a later step fails and the prepared write is dropped.
    let pending = PreparedWrite::new(&path, &bytes).unwrap();
    assert_eq!(folder.store().open_meeting(&kept.id).unwrap(), original);
    drop(pending);
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    store.update(&kept.id, changed.content.clone()).unwrap();
    assert_eq!(
        folder.store().open_meeting(&kept.id).unwrap().content,
        changed.content
    );
}

#[test]
fn a_failed_directory_removal_discards_the_prepared_delete_index() {
    let folder = Folder::new("delete-directory-failure");
    let store = folder.store();
    let kept = store
        .keep("Fictional garden", content(1, "Gate review."))
        .unwrap();
    // A regular file at the directory path deterministically refuses
    // remove_dir_all on supported hosts; no permission changes are needed.
    let directory = folder.root().join(&kept.id);
    fs::remove_dir_all(&directory).unwrap();
    fs::write(&directory, b"fictional damaged directory").unwrap();
    let before = fs::read(folder.root().join(INDEX)).unwrap();
    assert_eq!(store.delete(&kept.id), Err(Error::Write));
    assert_eq!(fs::read(folder.root().join(INDEX)).unwrap(), before);
    assert_eq!(fs::read_dir(folder.root()).unwrap().count(), 2);
    assert_eq!(fs::read(directory).unwrap(), b"fictional damaged directory");
}

#[test]
fn deleting_after_a_failed_index_write_preserves_manual_order_and_hidden_meetings() {
    let folder = Folder::new("ordered-delete-retry");
    let store = folder.store();
    store.create_folder("Orchard").unwrap();
    store.create_folder("Empty garden").unwrap();
    let mut ids = Vec::new();
    for n in 1..=5 {
        let title = if n == 2 || n == 4 {
            format!("Hidden fictional {n}")
        } else {
            format!("Visible fictional {n}")
        };
        let saved = store
            .keep(&title, content(n * 1_000, "Fictional seed plan."))
            .unwrap();
        store.set_folder(&saved.id, Some("Orchard")).unwrap();
        ids.push(saved.id);
    }
    store.set_archived(&ids[1], true).unwrap();
    store
        .position(&ids[4], Some("Orchard"), Some(&ids[2]), Placement::Before)
        .unwrap();
    let original = folder.store().list(None);
    let listed_ids = |listing: Listing| {
        listing
            .meetings
            .into_iter()
            .map(|entry| entry.id)
            .collect::<Vec<_>>()
    };
    let expected = vec![
        ids[0].clone(),
        ids[1].clone(),
        ids[4].clone(),
        ids[2].clone(),
        ids[3].clone(),
    ];
    assert_eq!(listed_ids(original.clone()), expected);
    assert_eq!(
        listed_ids(store.list(Some("Visible"))),
        vec![ids[0].clone(), ids[4].clone(), ids[2].clone()]
    );
    let meetings_before = expected
        .iter()
        .map(|id| store.open_meeting(id).unwrap())
        .collect::<Vec<_>>();
    let committed_index = fs::read(folder.root().join(INDEX)).unwrap();
    let blocked = folder
        .root()
        .join(format!(".{INDEX}.{}.tmp", std::process::id()));
    fs::create_dir(&blocked).unwrap();

    assert_eq!(store.delete(&ids[2]), Err(Error::Write));
    assert_eq!(
        fs::read(folder.root().join(INDEX)).unwrap(),
        committed_index
    );
    let reopened = folder.store();
    assert_eq!(reopened.list(None), original);
    for meeting in &meetings_before {
        assert_eq!(reopened.open_meeting(&meeting.id).unwrap(), *meeting);
    }

    fs::remove_dir(blocked).unwrap();
    reopened.delete(&ids[2]).unwrap();
    let final_store = folder.store();
    let survivors = vec![
        ids[0].clone(),
        ids[1].clone(),
        ids[4].clone(),
        ids[3].clone(),
    ];
    assert_eq!(listed_ids(final_store.list(None)), survivors);
    assert_eq!(final_store.list(None).folders, original.folders);
    assert_eq!(final_store.list(None).unreadable, 0);
    assert_eq!(
        listed_ids(final_store.list(Some("Visible"))),
        vec![ids[0].clone(), ids[4].clone()]
    );
    let index: Value =
        serde_json::from_slice(&fs::read(folder.root().join(INDEX)).unwrap()).unwrap();
    assert_eq!(index["order"], serde_json::json!(survivors));
    for meeting in meetings_before
        .iter()
        .filter(|meeting| meeting.id != ids[2])
    {
        assert_eq!(final_store.open_meeting(&meeting.id).unwrap(), *meeting);
    }
    assert!(!folder.root().join(&ids[2]).exists());
    assert_eq!(final_store.open_meeting(&ids[2]), Err(Error::Missing));
}

#[test]
fn ask_snapshot_rejects_edited_deleted_and_unavailable_saved_revisions() {
    let folder = Folder::new("ask-revision");
    let store = folder.store();
    let saved = store
        .keep(
            "Fictional seed review",
            content(1000, "Keep the seed trays indoors."),
        )
        .unwrap();
    assert!(store
        .with_question_snapshot(&saved.id, saved.revision, |meeting| meeting
            .content
            .transcript
            .len())
        .is_ok());
    let changed = store
        .rename(&saved.id, "Fictional revised seed review")
        .unwrap();
    assert!(store
        .with_question_snapshot(&saved.id, saved.revision, |_| panic!(
            "stale scope must not accept or mark auth"
        ))
        .is_err());
    store.delete(&saved.id).unwrap();
    assert!(store
        .with_question_snapshot(&saved.id, changed.revision, |_| panic!(
            "deleted scope must not accept or mark auth"
        ))
        .is_err());
    let off = Store::open(None, false);
    assert!(off
        .with_question_snapshot(&saved.id, saved.revision, |_| ())
        .is_err());
}

#[test]
fn saved_mutations_withdraw_pending_ask_before_its_next_transport_check() {
    for change in [
        "rename",
        "update",
        "move",
        "archive",
        "delete",
        "delete-all",
        "folder-rename",
        "folder-delete",
    ] {
        let folder = Folder::new("ask-withdraw");
        let store = folder.store();
        store.create_folder("Fictional folder").unwrap();
        let saved = store
            .keep(
                "Fictional seed review",
                content(1000, "Keep seed trays indoors."),
            )
            .unwrap();
        let moved = store
            .set_folder(&saved.id, Some("Fictional folder"))
            .unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        store
            .with_question_snapshot(&saved.id, moved.revision, |_| {
                store.track_question(&saved.id, flag.clone()).unwrap()
            })
            .unwrap();
        match change {
            "rename" => {
                store.rename(&saved.id, "Fictional renamed review").unwrap();
            }
            "update" => {
                store
                    .update(&saved.id, content(1000, "Move seed trays outdoors."))
                    .unwrap();
            }
            "move" => {
                store.set_folder(&saved.id, None).unwrap();
            }
            "archive" => {
                store.set_archived(&saved.id, true).unwrap();
            }
            "delete" => {
                store.delete(&saved.id).unwrap();
            }
            "delete-all" => {
                store.delete_all().unwrap();
            }
            "folder-rename" => {
                store
                    .rename_folder("Fictional folder", "Fictional renamed folder")
                    .unwrap();
            }
            _ => {
                store.delete_folder("Fictional folder").unwrap();
            }
        }
        assert!(
            flag.load(Ordering::Acquire),
            "{change} must suppress a pending send/result"
        );
    }
}

#[test]
fn local_summary_edit_and_revert_preserve_original_and_transcript_across_reopen() {
    let folder = Folder::new("summary-edit");
    let store = folder.store();
    let saved = store
        .keep(
            "Fictional seed review",
            content(1_700_000_000_000, "The seed order is agreed."),
        )
        .unwrap();
    let original = store.open_meeting(&saved.id).unwrap();
    let edited = store
        .edit_meeting_notes(
            &saved.id,
            saved.revision,
            Some("Local correction: review takes three days.".into()),
        )
        .unwrap();
    assert_eq!(edited.revision, original.revision + 1);
    let mut expected = original.clone();
    expected.revision += 1;
    expected.content.meeting_notes_edit = edited.content.meeting_notes_edit.clone();
    expected.content.meeting_notes_original_retained = true;
    expected.content.notes_revision = Some(2);
    assert_eq!(edited, expected); // All transcript, original notes and metadata preserved.
    assert_eq!(folder.store().open_meeting(&saved.id).unwrap(), edited);
    assert!(edited
        .markdown()
        .contains("Local correction: review takes three days."));
    assert!(!edited.markdown().contains("Review takes two days."));
    assert!(edited
        .context_item()
        .unwrap()
        .excerpt
        .contains("three days"));
    assert_eq!(store.list(Some("three days")).meetings.len(), 1);
    let reverted = store
        .edit_meeting_notes(&saved.id, edited.revision, None)
        .unwrap();
    expected.revision += 1;
    expected.content.meeting_notes_edit = None;
    expected.content.notes_revision = Some(3);
    assert_eq!(reverted, expected);
    assert_eq!(
        reverted.content.effective_meeting_notes(),
        original.content.meeting_notes.as_deref()
    );
}

#[test]
fn stale_deleted_and_invalid_summary_edits_do_not_mutate_saved_content() {
    let folder = Folder::new("summary-stale");
    let store = folder.store();
    let saved = store
        .keep("Fictional seeds", content(1, "Keep indoors."))
        .unwrap();
    let renamed = store.rename(&saved.id, "Fictional garden seeds").unwrap();
    let before = store.open_meeting(&saved.id).unwrap();
    assert_eq!(
        store.edit_meeting_notes(&saved.id, saved.revision, Some("Stale draft".into())),
        Err(Error::Revision)
    );
    for invalid in [
        "".to_string(),
        "  \n".into(),
        "control\0".into(),
        "🌱".repeat(crate::meeting_notes::MAX_KEPT_CHARS + 1),
    ] {
        assert_eq!(
            store.edit_meeting_notes(&saved.id, renamed.revision, Some(invalid)),
            Err(Error::SummaryEdit)
        );
        assert_eq!(store.open_meeting(&saved.id).unwrap(), before);
    }
    store.delete(&saved.id).unwrap();
    assert_eq!(
        store.edit_meeting_notes(&saved.id, renamed.revision, Some("Deleted draft".into())),
        Err(Error::Missing)
    );
}

#[test]
fn summary_edit_prepares_index_before_commit_and_preserves_draft_on_disk_failure() {
    let folder = Folder::new("summary-failure");
    let store = folder.store();
    let saved = store
        .keep("Fictional garden", content(1, "Bring seeds."))
        .unwrap();
    let before = store.open_meeting(&saved.id).unwrap();
    let blocked = folder
        .root()
        .join(format!(".{INDEX}.{}.tmp", std::process::id()));
    fs::create_dir(&blocked).unwrap();
    assert_eq!(
        store.edit_meeting_notes(&saved.id, saved.revision, Some("Local correction".into())),
        Err(Error::Write)
    );
    assert_eq!(folder.store().open_meeting(&saved.id).unwrap(), before);
}

#[test]
fn summary_edit_bounds_use_unicode_scalars_and_allow_only_normal_whitespace_controls() {
    let folder = Folder::new("summary-unicode");
    let store = folder.store();
    let saved = store
        .keep("Fictional garden", content(1, "Bring seeds."))
        .unwrap();
    let text = format!(
        "\t\r\n{}",
        "🌱".repeat(crate::meeting_notes::MAX_KEPT_CHARS - 3)
    );
    let edited = store
        .edit_meeting_notes(&saved.id, saved.revision, Some(text.clone()))
        .unwrap();
    assert_eq!(
        edited.content.effective_meeting_notes(),
        Some(text.as_str())
    );
    assert_eq!(
        store.edit_meeting_notes(&saved.id, edited.revision, Some(format!("{text}a"))),
        Err(Error::SummaryEdit)
    );
}

#[test]
fn later_linked_notebook_update_cannot_erase_local_edit_or_its_original() {
    let folder = Folder::new("summary-linked-update");
    let store = folder.store();
    let saved = store
        .keep("Fictional garden", content(1, "Bring seeds."))
        .unwrap();
    let edited = store
        .edit_meeting_notes(&saved.id, saved.revision, Some("Local correction".into()))
        .unwrap();
    let mut later = content(1, "Bring seeds and labels.");
    later.notes = "New notebook note".into();
    later.meeting_notes = Some("Different notebook summary".into());
    store.update(&saved.id, later).unwrap();
    let reopened = store.open_meeting(&saved.id).unwrap();
    assert_eq!(reopened.content.meeting_notes, edited.content.meeting_notes);
    assert_eq!(
        reopened.content.meeting_notes_edit,
        edited.content.meeting_notes_edit
    );
    assert_eq!(reopened.content.notes, "New notebook note");
}

#[test]
fn summary_edit_withdraws_ask_and_rejects_old_citations_revision() {
    let folder = Folder::new("summary-question-revision");
    let store = folder.store();
    let saved = store
        .keep("Fictional garden", content(1, "Bring seeds."))
        .unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    store
        .with_question_snapshot(&saved.id, saved.revision, |_| {
            store.track_question(&saved.id, cancelled.clone()).unwrap()
        })
        .unwrap();
    store
        .edit_meeting_notes(&saved.id, saved.revision, Some("Local correction".into()))
        .unwrap();
    assert!(cancelled.load(Ordering::SeqCst));
    assert!(store
        .with_question_snapshot(&saved.id, saved.revision, |_| ())
        .is_err());
}

#[test]
fn reverting_does_not_allow_a_linked_update_to_replace_original_kept_notes() {
    let folder = Folder::new("summary-reverted-update");
    let store = folder.store();
    let saved = store
        .keep("Fictional garden", content(1, "Bring seeds."))
        .unwrap();
    let original = store.open_meeting(&saved.id).unwrap();
    let edited = store
        .edit_meeting_notes(&saved.id, saved.revision, Some("Correction".into()))
        .unwrap();
    store
        .edit_meeting_notes(&saved.id, edited.revision, None)
        .unwrap();
    let mut later = content(1, "Bring seeds and labels.");
    later.meeting_notes = Some("Different notebook summary".into());
    store.update(&saved.id, later).unwrap();
    let reopened = store.open_meeting(&saved.id).unwrap();
    assert_eq!(
        reopened.content.meeting_notes,
        original.content.meeting_notes
    );
    assert!(reopened.content.meeting_notes_edit.is_none());
    assert!(reopened.content.meeting_notes_original_retained);
}

#[test]
fn older_saved_notes_without_edit_fields_remain_readable_and_unchanged() {
    let original = content(1, "Fictional seed order.");
    let value = serde_json::to_value(&original).unwrap();
    assert!(value.get("meetingNotesEdit").is_none());
    assert!(value.get("meetingNotesOriginalRetained").is_none());
    let restored: Content = serde_json::from_value(value).unwrap();
    assert_eq!(restored, original);
    assert!(restored.valid());
}

#[test]
fn editing_blank_legacy_summary_updates_notes_availability_and_revert_restores_it() {
    let folder = Folder::new("summary-availability");
    let store = folder.store();
    let mut legacy = content(1_700_000_000_000, "Fictional seed review.");
    legacy.notes.clear();
    legacy.meeting_notes = Some(String::new());
    let saved = store.keep("Fictional legacy summary", legacy).unwrap();
    assert!(!saved.has_notes);
    let edited = store
        .edit_meeting_notes(
            &saved.id,
            saved.revision,
            Some("Check the seed labels.".into()),
        )
        .unwrap();
    assert!(edited.summary().has_notes);
    assert!(store.list(None).meetings[0].has_notes);
    assert!(edited
        .context_item()
        .unwrap()
        .excerpt
        .contains("seed labels"));
    let reverted = store
        .edit_meeting_notes(&saved.id, edited.revision, None)
        .unwrap();
    assert!(!reverted.summary().has_notes);
    assert!(reverted.context_item().is_none());
}

#[test]
fn keep_publication_shares_inflight_allowance_before_any_saved_reader_can_begin() {
    use crate::{notes_allowance::Allowance, saved_meeting_notes::SavedNotes};
    use std::sync::{mpsc, Arc};
    let dir = Folder::new("notes-publication");
    let store = Arc::new(dir.store());
    let notes = Arc::new(SavedNotes::default());
    let allowance = Allowance::default();
    let current = allowance.reserve(Some(300_000)).unwrap();
    let (published, observed) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let writer_store = store.clone();
    let writer_notes = notes.clone();
    let shared = allowance.clone();
    let writer = std::thread::spawn(move || {
        struct Held<P> {
            inner: P,
            published: mpsc::Sender<String>,
            release: mpsc::Receiver<()>,
            id: String,
        }
        impl<P: KeepPublication> KeepPublication for Held<P> {
            fn committed(&mut self) {
                // The index is on disk, but Store and alias guards still own publication.
                self.published.send(self.id.clone()).unwrap();
                self.release.recv().unwrap();
                self.inner.committed();
            }
            fn proven_unpublished(&mut self) {
                self.inner.proven_unpublished();
            }
        }
        writer_store.keep_with_publication(
            "Fictional seed review",
            content(1, "Verify labels."),
            |id| {
                Ok(Held {
                    inner: writer_notes.publication(id, shared)?,
                    published,
                    release: released,
                    id: id.into(),
                })
            },
        )
    });
    let id = observed.recv().unwrap();
    let reader_store = store.clone();
    let reader_notes = notes.clone();
    let (started, starting) = mpsc::channel();
    let (result, received) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        started.send(()).unwrap();
        let value = reader_notes.with_snapshot(&reader_store, &id, 1, |_, _, saved| {
            assert!(saved.same(&allowance));
            assert_eq!(
                saved.check(Some(1)),
                Err(crate::meeting_notes::Refusal::Writing)
            );
            Ok(())
        });
        result.send(value).unwrap();
    });
    starting.recv().unwrap();
    assert!(received
        .recv_timeout(std::time::Duration::from_millis(20))
        .is_err());
    release.send(()).unwrap();
    writer.join().unwrap().unwrap();
    received.recv().unwrap().unwrap();
    reader.join().unwrap();
    current.settle(true);
}

#[test]
fn failed_keep_rolls_back_only_provably_unpublished_alias_and_retains_ambiguous_tombstone() {
    use crate::{notes_allowance::Allowance, saved_meeting_notes::SavedNotes};
    let dir = Folder::new("notes-publication-failure");
    let store = dir.store();
    store
        .keep("Existing fictional meeting", content(1, "Seed order."))
        .unwrap();
    let notes = SavedNotes::default();
    let blocked = dir
        .root()
        .join(format!(".index.json.{}.tmp", std::process::id()));
    fs::create_dir(&blocked).unwrap();
    let mut unpublished = String::new();
    assert_eq!(
        store
            .keep_with_publication("Unpublished", content(2, "Labels."), |id| {
                unpublished = id.into();
                notes.publication(id, Allowance::default())
            })
            .unwrap_err(),
        Error::Write
    );
    fs::remove_dir(&blocked).unwrap();
    // A different account is permitted because preparation never published any record.
    let replacement = notes
        .publication(&unpublished, Allowance::default())
        .unwrap();
    drop(replacement);
    let old_index = dir.root().join("held-index.json");
    let allowance = Allowance::default();
    let mut uncertain = String::new();
    assert_eq!(
        store
            .keep_with_publication("Commit refused", content(3, "No transcript loss."), |id| {
                uncertain = id.into();
                let permit = notes.publication(id, allowance.clone())?;
                fs::rename(Store::index_path(&dir.root()), &old_index).unwrap();
                fs::create_dir(Store::index_path(&dir.root())).unwrap();
                Ok(permit)
            })
            .unwrap_err(),
        Error::Write
    );
    fs::remove_dir(Store::index_path(&dir.root())).unwrap();
    fs::rename(old_index, Store::index_path(&dir.root())).unwrap();
    assert!(notes.publication(&uncertain, Allowance::default()).is_err());
    assert!(notes.publication(&uncertain, allowance).is_ok());
}

#[test]
fn panic_after_index_publication_keeps_account_and_poison_fails_closed() {
    use crate::{notes_allowance::Allowance, saved_meeting_notes::SavedNotes};
    let dir = Folder::new("notes-published-panic");
    let store = dir.store();
    let notes = SavedNotes::default();
    let mut id = String::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        struct PanicAfter<P>(P);
        impl<P: KeepPublication> KeepPublication for PanicAfter<P> {
            fn committed(&mut self) {
                panic!("fictional post-publication failure");
            }
            fn proven_unpublished(&mut self) {
                self.0.proven_unpublished();
            }
        }
        store.keep_with_publication(
            "Published before panic",
            content(1, "Keep the original."),
            |new_id| {
                id = new_id.into();
                Ok(PanicAfter(notes.publication(new_id, Allowance::default())?))
            },
        )
    }));
    assert!(result.is_err());
    // A newly opened store sees the committed record, but the poisoned registry
    // refuses processing rather than allocating a fresh historical allowance.
    let reopened = dir.store();
    assert_eq!(
        reopened.open_meeting(&id).unwrap().title,
        "Published before panic"
    );
    assert!(notes
        .with_snapshot(&reopened, &id, 1, |_, _, _| Ok(()))
        .is_err());
}

#[test]
fn reviewed_regeneration_replaces_only_override_preserves_original_and_records_edits() {
    let folder = Folder::new("reviewed-regeneration");
    let store = folder.store();
    let original = content(
        1_700_000_000_000,
        "The amber fixture needs its seed checked.",
    );
    let saved = store
        .keep("Fictional seed review", original.clone())
        .unwrap();
    let checked = "## Summary\n\n- Check the amber seed.";
    let edited = "## Summary\n\n- Check the amber seed before review.";
    let committed = std::cell::Cell::new(false);
    let replaced = store
        .edit_meeting_notes_reviewed(
            &saved.id,
            1,
            Some(edited.into()),
            |meeting| {
                assert_eq!(meeting.content, original);
                Ok((
                    Some(SummaryGeneration {
                        provider: "Anthropic".into(),
                        model: "fictional-model".into(),
                        source_revision: 1,
                        checked_markdown: checked.into(),
                        person_edited: true,
                    }),
                    (),
                ))
            },
            |_| committed.set(true),
        )
        .unwrap();
    assert!(committed.get());
    assert_eq!(replaced.content.meeting_notes, original.meeting_notes);
    assert_eq!(replaced.content.transcript, original.transcript);
    assert_eq!(replaced.content.effective_meeting_notes(), Some(edited));
    let provenance = replaced.content.meeting_notes_generation.as_ref().unwrap();
    assert_eq!(provenance.checked_markdown, checked);
    assert!(provenance.person_edited);
    assert_eq!(folder.store().open_meeting(&saved.id).unwrap(), replaced);
    assert!(matches!(
        store.edit_meeting_notes_reviewed(
            &saved.id,
            1,
            Some("stale overwrite".into()),
            |_| panic!("stale CAS cannot authorize"),
            |_: &mut ()| {}
        ),
        Err(Error::Revision)
    ));
    let mut linked = original.clone();
    linked.meeting_notes = Some("Later notebook summary cannot erase reviewed replacement.".into());
    store.update(&saved.id, linked).unwrap();
    let linked = store.open_meeting(&saved.id).unwrap();
    assert_eq!(
        linked.content.meeting_notes_generation,
        replaced.content.meeting_notes_generation
    );
    assert_eq!(linked.content.effective_meeting_notes(), Some(edited));
    let reverted = store
        .edit_meeting_notes(&saved.id, linked.revision, None)
        .unwrap();
    assert_eq!(
        reverted.content.effective_meeting_notes(),
        original.meeting_notes.as_deref()
    );
    assert!(reverted.content.meeting_notes_generation.is_none());
}

#[test]
fn generation_without_prior_summary_and_failed_authorization_never_fabricate_original() {
    let folder = Folder::new("reviewed-regeneration-no-original");
    let store = folder.store();
    let mut original = content(1_700_000_000_000, "The amber seed needs review.");
    original.meeting_notes = None;
    let saved = store
        .keep("Fictional first summary", original.clone())
        .unwrap();
    let denied = store.edit_meeting_notes_reviewed(
        &saved.id,
        1,
        Some("Must not save".into()),
        |_| Err::<(Option<SummaryGeneration>, ()), _>(Error::Revision),
        |_| panic!("failed approval cannot commit"),
    );
    assert!(matches!(denied, Err(Error::Revision)));
    assert_eq!(store.open_meeting(&saved.id).unwrap().content, original);
    let replaced = store
        .edit_meeting_notes_reviewed(
            &saved.id,
            1,
            Some("Check the amber seed.".into()),
            |_| {
                Ok((
                    Some(SummaryGeneration {
                        provider: "OpenAI".into(),
                        model: "fictional-model".into(),
                        source_revision: 1,
                        checked_markdown: "Check the amber seed.".into(),
                        person_edited: false,
                    }),
                    (),
                ))
            },
            |_| {},
        )
        .unwrap();
    assert!(replaced.content.meeting_notes.is_none());
    assert!(replaced.summary().has_meeting_notes);
    assert!(store
        .list(None)
        .meetings
        .iter()
        .any(|meeting| meeting.id == saved.id && meeting.has_meeting_notes));
    assert_eq!(
        replaced.content.effective_meeting_notes(),
        Some("Check the amber seed.")
    );
    let local = store
        .edit_meeting_notes(&saved.id, 2, Some("Person changed this wording.".into()))
        .unwrap();
    assert!(
        local
            .content
            .meeting_notes_generation
            .as_ref()
            .unwrap()
            .person_edited
    );
    let reverted = store.edit_meeting_notes(&saved.id, 3, None).unwrap();
    assert!(reverted.content.effective_meeting_notes().is_none());
    assert!(reverted.content.meeting_notes_generation.is_none());
}

#[test]
fn saved_notes_withdraw_independently_of_ask_on_mutation_and_delete() {
    let folder = Folder::new("saved-notes-withdrawal");
    let store = folder.store();
    let saved = store
        .keep(
            "Fictional seed",
            content(1_700_000_000_000, "Check the amber seed."),
        )
        .unwrap();
    let notes = Arc::new(AtomicBool::new(false));
    let ask = Arc::new(AtomicBool::new(false));
    store
        .with_question_snapshot(&saved.id, 1, |_| {
            store.track_notes(&saved.id, notes.clone()).unwrap();
            store.track_question(&saved.id, ask.clone()).unwrap();
        })
        .unwrap();
    assert!(
        !notes.load(Ordering::Acquire) && !ask.load(Ordering::Acquire),
        "registering either independent operation must not withdraw the other"
    );
    notes.store(true, Ordering::Release);
    assert!(
        !ask.load(Ordering::Acquire),
        "notes-only cancellation must not affect Ask"
    );
    notes.store(false, Ordering::Release);
    store.rename(&saved.id, "Fictional renamed seed").unwrap();
    assert!(notes.load(Ordering::Acquire) && ask.load(Ordering::Acquire));
    let next = Arc::new(AtomicBool::new(false));
    store
        .with_question_snapshot(&saved.id, 2, |_| {
            store.track_notes(&saved.id, next.clone()).unwrap()
        })
        .unwrap();
    store.delete(&saved.id).unwrap();
    assert!(next.load(Ordering::Acquire));
}

#[test]
fn the_recovery_file_round_trips_owner_only_and_is_removed() {
    let folder = Folder::new("recovery");
    let store = folder.store();
    assert_eq!(store.read_recovery(), None);
    let mut recovery = Recovery {
        title: Some("Fictional orchard planning".into()),
        kept_id: None,
        content: content(5_000, "The fictional gate needs a latch."),
        recording: None,
    };
    recovery.content.recording_ids = vec![new_id().unwrap()];
    store.own_for_test(&recovery);
    store.write_recovery(&recovery).unwrap();
    let path = folder.root().join(RECOVERY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(store.read_recovery(), Some(recovery.clone()));
    // Not a kept meeting: the list is untouched.
    assert!(store.list(None).meetings.is_empty());
    // A later write of the same session replaces it.
    let mut later = recovery;
    later.content.transcript = content(5_000, "Someone can order it by Friday.").transcript;
    store.write_recovery(&later).unwrap();
    assert_eq!(store.read_recovery(), Some(later));
    store.clear_recovery();
    assert!(!path.exists());
    assert_eq!(store.read_recovery(), None);
}

#[test]
fn a_damaged_foreign_or_invalid_recovery_file_is_not_offered_and_a_lab_run_writes_none() {
    let folder = Folder::new("recovery-bad");
    let store = folder.store();
    fs::create_dir_all(folder.root()).unwrap();
    let path = folder.root().join(RECOVERY);
    fs::write(&path, b"not json").unwrap();
    assert_eq!(store.read_recovery(), None);
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"version": VERSION + 1, "content": {}})).unwrap(),
    )
    .unwrap();
    assert_eq!(store.read_recovery(), None);
    let mut bad = content(1, "fine");
    bad.transcript[0].text = "\u{7}".into();
    assert!(matches!(
        store.write_recovery(&Recovery {
            title: None,
            kept_id: None,
            content: bad,
            recording: None,
        }),
        Err(Error::Invalid)
    ));
    let lab = Store::open(Some(folder.root()), true);
    assert!(matches!(
        lab.write_recovery(&Recovery {
            title: None,
            kept_id: None,
            content: content(1, "fine"),
            recording: None,
        }),
        Err(Error::Off)
    ));
    assert_eq!(lab.read_recovery(), None);
}

#[test]
fn gap_markers_are_kept_exported_between_the_lines_and_bounded() {
    let folder = Folder::new("gaps");
    let store = folder.store();
    let mut kept = content(1_000, "Before the break.");
    kept.transcript.push(Line {
        at_ms: 900_000,
        end_ms: None,
        label: None,
        echo: false,
        marked: false,
        speaker_id: None,
        text: "After the meeting was resumed.".into(),
    });
    kept.gaps = vec![Gap {
        at_ms: 600_000,
        until_ms: 730_000,
        reason: Some("the connection to the transcription service failed.".into()),
    }];
    let summary = store
        .keep("Fictional allotment sync", kept.clone())
        .unwrap();
    let meeting = store.open_meeting(&summary.id).unwrap();
    assert_eq!(meeting.content.gaps, kept.gaps);
    let markdown = meeting.markdown();
    let before = markdown.find("Before the break.").unwrap();
    let gap = markdown
        .find("- 10:00 — Not transcribed for 02:10: the connection to the transcription service failed. The meeting was resumed.")
        .unwrap();
    let after = markdown.find("After the meeting was resumed.").unwrap();
    assert!(before < gap && gap < after);
    // A gap that ends before it starts, or a reason with control
    // characters, is refused.
    let mut backwards = kept.clone();
    backwards.gaps[0].until_ms = 1;
    assert!(matches!(
        store.keep("Backwards", backwards),
        Err(Error::Invalid)
    ));
    let mut controls = kept;
    controls.gaps[0].reason = Some("bad\u{7}".into());
    assert!(matches!(
        store.keep("Controls", controls),
        Err(Error::Invalid)
    ));
}

fn fictional_recording(store: &Store) -> PathBuf {
    use crate::audio_recording::{Manifest, Track, TrackInfo};
    let dir = store.new_recording_dir().unwrap();
    fs::write(dir.join(Track::Microphone.file()), b"synthetic").unwrap();
    let mut tracks = std::collections::BTreeMap::new();
    tracks.insert(
        Track::Microphone,
        TrackInfo {
            file: Track::Microphone.file().into(),
            duration_ms: 1_000,
        },
    );
    Manifest {
        version: 1,
        format: "aac-adts".into(),
        sample_rate: 16_000,
        channels: 1,
        offset_ms: 0,
        tracks,
    }
    .write(&dir)
    .unwrap();
    dir
}

#[test]
fn a_recording_joins_its_kept_meeting_as_parts_and_goes_with_it() {
    let folder = Folder::new("audio-attach");
    let store = folder.store();
    let kept = store
        .keep("Fictional allotment sync", content(1_000, "Gate bolts."))
        .unwrap();
    let first = fictional_recording(&store);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&first).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    store.attach_audio(&kept.id, &first, 0).unwrap();
    assert!(!first.exists());
    // A resumed part follows, noting where it starts in the meeting.
    let second = fictional_recording(&store);
    store.attach_audio(&kept.id, &second, 720_000).unwrap();
    let parts = store.audio_parts(&kept.id);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].1.offset_ms, 0);
    assert_eq!(parts[1].1.offset_ms, 720_000);
    assert!(parts[1].0.ends_with("audio/1"));
    // Not part of the meeting file, its listing or its export.
    let meeting = store.open_meeting(&kept.id).unwrap();
    assert!(!meeting.markdown().contains("aac"));
    assert!(!serde_json::to_string(&meeting).unwrap().contains("audio"));
    // Deleting the meeting deletes its recording.
    store.delete(&kept.id).unwrap();
    assert!(!folder.root().join(&kept.id).exists());
    assert!(store.audio_parts(&kept.id).is_empty());
}

#[test]
fn unkept_recordings_are_deleted_and_delete_all_takes_every_one() {
    let folder = Folder::new("audio-clean");
    let store = folder.store();
    let left = fictional_recording(&store);
    let recovered = fictional_recording(&store);
    let name = recovered.file_name().unwrap().to_str().unwrap().to_string();
    // At launch, only the one the recovery file names stays.
    store.clean_recordings(Some(&name));
    assert!(!left.exists());
    assert!(recovered.exists());
    assert_eq!(store.recording_dir(&name), Some(recovered.clone()));
    // A path outside the recordings folder is never removed or attached.
    let outside = folder.root().join("not-a-recording");
    fs::create_dir_all(&outside).unwrap();
    store.discard_recording(&outside);
    assert!(outside.exists());
    assert!(matches!(
        store.attach_audio("0123456789abcdef0123456789abcdef", &outside, 0),
        Err(Error::Missing)
    ));
    // No kept meeting to join: refused, and the caller deletes it.
    assert!(matches!(
        store.attach_audio("0123456789abcdef0123456789abcdef", &recovered, 0),
        Err(Error::Missing)
    ));
    let kept = store
        .keep("Fictional sync", content(1_000, "Latch."))
        .unwrap();
    store.attach_audio(&kept.id, &recovered, 0).unwrap();
    let live = fictional_recording(&store);
    store.delete_all().unwrap();
    assert!(!live.exists());
    assert!(!folder.root().exists());
    // A lab run never records.
    let lab = Store::open(Some(folder.root()), true);
    assert!(matches!(lab.new_recording_dir(), Err(Error::Off)));
}

pub(super) fn cue_history(id: u8, offset: u64) -> crate::cue_outcome_history::History {
    use crate::cue_outcome_history::{Finality, History, Part, Processor};
    History::single(Part {
        part_id: format!("{id:032x}"),
        snapshot_revision: 0,
        offset_ms: offset,
        observed_for_ms: 10,
        state: Finality::InProgress,
        processor_kind: Processor::OpenaiApi,
        outcomes: crate::engine::CueOutcomes {
            registered: true,
            dispatched: 1,
            pending: 1,
            ..Default::default()
        },
    })
}

#[test]
fn cue_evidence_roundtrips_repeated_save_recovery_and_kept_edits_without_summing() {
    use crate::cue_outcome_history::Finality;
    let folder = Folder::new("cue-evidence-roundtrip");
    let store = folder.store();
    let mut copy = content(1_000, "The fictional orchard review.");
    copy.cue_outcome_history = Some(cue_history(1, 0));
    let kept = store.keep("Orchard review", copy.clone()).unwrap();
    for (id, offset) in [(2, 20), (3, 40)] {
        copy.cue_outcome_history = Some(
            copy.cue_outcome_history
                .as_ref()
                .unwrap()
                .overlay(&cue_history(id, offset), copy.duration_ms),
        );
        store.update(&kept.id, copy.clone()).unwrap();
        store.update(&kept.id, copy.clone()).unwrap();
    }
    let expected = copy.cue_outcome_history.clone().unwrap();
    assert_eq!(expected.parts.len(), 3);
    let opened = store.open_meeting(&kept.id).unwrap();
    store
        .edit_meeting_notes(
            &kept.id,
            opened.revision,
            Some("Fictional kept edit.".into()),
        )
        .unwrap();
    store.rename(&kept.id, "Orchard follow-up").unwrap();
    store.set_archived(&kept.id, true).unwrap();
    assert_eq!(
        store
            .open_meeting(&kept.id)
            .unwrap()
            .content
            .cue_outcome_history,
        Some(expected.clone())
    );
    let recovery = Recovery {
        title: Some("Orchard follow-up".into()),
        kept_id: Some(kept.id.clone()),
        content: copy.clone(),
        recording: None,
    };
    store.write_recovery(&recovery).unwrap();
    let recovered = store.read_recovery().unwrap();
    let rows = recovered
        .content
        .cue_outcome_history
        .as_ref()
        .unwrap()
        .parts
        .clone();
    assert!(rows
        .iter()
        .all(|p| p.state == Finality::Incomplete && p.outcomes.pending == 1));
    assert_eq!(
        rows.iter().map(|p| &p.outcomes).collect::<Vec<_>>(),
        expected
            .parts
            .iter()
            .map(|p| &p.outcomes)
            .collect::<Vec<_>>()
    );
    store.write_recovery(&recovered).unwrap();
    assert_eq!(store.read_recovery(), Some(recovered.clone()));
    store.update(&kept.id, recovered.content).unwrap();
    assert_eq!(
        store
            .open_meeting(&kept.id)
            .unwrap()
            .content
            .meeting_notes_edit
            .as_deref(),
        Some("Fictional kept edit.")
    );
    assert_eq!(
        store
            .open_meeting(&kept.id)
            .unwrap()
            .content
            .cue_outcome_history
            .unwrap()
            .parts,
        rows
    );
    assert!(
        !serde_json::to_string(&store.list(None))
            .unwrap()
            .contains("cueOutcome"),
        "index/list summaries unchanged"
    );
    assert!(!store
        .open_meeting(&kept.id)
        .unwrap()
        .markdown()
        .contains("cueOutcome"));
}

#[test]
fn cue_evidence_preserves_known_rows_on_absent_malformed_conflicting_and_wrong_scope_updates() {
    use crate::cue_outcome_history::{History, Issue};
    let folder = Folder::new("cue-evidence-preservation");
    let store = folder.store();
    let mut copy = content(1, "Fictional greenhouse review.");
    let expected = cue_history(1, 0);
    copy.cue_outcome_history = Some(expected.clone());
    let kept = store.keep("Greenhouse review", copy.clone()).unwrap();
    for incoming in [
        None,
        Some(serde_json::from_str::<History>(r#"{"version":1,"parts":"bad"}"#).unwrap()),
    ] {
        copy.cue_outcome_history = incoming;
        store.update(&kept.id, copy.clone()).unwrap();
        assert_eq!(
            store
                .open_meeting(&kept.id)
                .unwrap()
                .content
                .cue_outcome_history
                .unwrap()
                .parts,
            expected.parts
        );
    }
    assert_eq!(store.cue_outcome_history_issue(), Some(Issue::Invalid));
    let mut conflicting = expected.clone();
    conflicting.parts[0].outcomes.pending = 0;
    conflicting.parts[0].outcomes.errors = 1;
    copy.cue_outcome_history = Some(conflicting);
    store.update(&kept.id, copy.clone()).unwrap();
    assert_eq!(store.cue_outcome_history_issue(), Some(Issue::Conflict));
    copy.cue_outcome_history = Some(expected.clone());
    store.update(&kept.id, copy.clone()).unwrap();
    assert_eq!(store.cue_outcome_history_issue(), None);
    copy.started_at_ms += 1;
    store.update(&kept.id, copy.clone()).unwrap();
    assert_eq!(
        store.open_meeting(&kept.id).unwrap().content.started_at_ms,
        copy.started_at_ms
    );
    assert_eq!(store.cue_outcome_history_issue(), Some(Issue::Scope));
    copy.cue_outcome_history = Some(expected);
    store.update(&kept.id, copy).unwrap();
    assert_eq!(store.cue_outcome_history_issue(), None);
}

#[test]
fn cue_issue_is_last_completed_store_write_shared_with_recovery_not_a_selected_meeting() {
    use crate::cue_outcome_history::{History, Issue};
    let folder = Folder::new("cue-issue-write-scope");
    let store = folder.store();
    assert_eq!(store.cue_outcome_history_issue(), None);
    let mut copy = content(1, "Fictional blueprints.");
    copy.cue_outcome_history = Some(History::unavailable(Issue::Limit));
    let kept = store.keep("Blueprint review", copy.clone()).unwrap();
    assert_eq!(store.cue_outcome_history_issue(), Some(Issue::Limit));
    let legacy = store
        .keep("Legacy notebook", content(2, "Fictional legacy page."))
        .unwrap();
    store.open_meeting(&legacy.id).unwrap();
    assert_eq!(
        store.cue_outcome_history_issue(),
        Some(Issue::Limit),
        "absent evidence and reads cannot clear an issue"
    );
    copy.cue_outcome_history = Some(cue_history(1, 0));
    let saved_before = fs::read(Store::meeting_path(&folder.root(), &kept.id)).unwrap();
    store.fail_next_summary_commit_for_test(&kept.id);
    assert_eq!(store.update(&kept.id, copy.clone()), Err(Error::Write));
    assert_eq!(
        fs::read(Store::meeting_path(&folder.root(), &kept.id)).unwrap(),
        saved_before
    );
    assert_eq!(store.cue_outcome_history_issue(), Some(Issue::Limit));
    let mut recovery = Recovery {
        title: None,
        kept_id: None,
        content: copy.clone(),
        recording: None,
    };
    recovery.content.recording_ids = vec![new_id().unwrap()];
    store.own_for_test(&recovery);
    let mut previous = recovery.clone();
    previous.content.cue_outcome_history = Some(History::unavailable(Issue::Limit));
    store.write_recovery(&previous).unwrap();
    let recovery_before = fs::read(folder.root().join(RECOVERY)).unwrap();
    FAIL_COMMIT.with(|slot| *slot.borrow_mut() = Some(folder.root().join(RECOVERY)));
    assert_eq!(store.write_recovery(&recovery), Err(Error::Write));
    assert_eq!(
        fs::read(folder.root().join(RECOVERY)).unwrap(),
        recovery_before
    );
    assert_eq!(store.cue_outcome_history_issue(), Some(Issue::Limit));
    assert_eq!(
        store
            .write_recovery(&recovery)
            .unwrap()
            .diagnostic_unavailable,
        None
    );
    assert_eq!(
        store.cue_outcome_history_issue(),
        None,
        "recovery uses the same Store outcome"
    );
    let fresh = folder.store();
    assert_eq!(
        fresh.cue_outcome_history_issue(),
        None,
        "process-local, not reconstructed from selected files"
    );
}

#[test]
fn oversized_cue_auxiliary_is_omitted_without_changing_primary_limits_or_content() {
    use crate::cue_outcome_history::Issue;
    let folder = Folder::new("cue-size-pressure");
    let store = folder.store();
    let mut copy = content(1, "Fictional agenda.");
    // Build a primary-valid meeting near the existing 16 MiB bound, then
    // use only optional diagnostic bytes to cross it.
    copy.transcript = vec![
        Line {
            at_ms: 1,
            end_ms: None,
            label: None,
            echo: false,
            marked: false,
            speaker_id: None,
            text: "x".repeat(MAX_LINE_CHARS)
        };
        2_050
    ];
    let mut meeting = Meeting {
        recovery_receipts: Vec::new(),
        line_commitments: Vec::new(),
        id: "00000000000000000000000000000001".into(),
        title: "Fictional archive".into(),
        revision: 1,
        folder: None,
        archived: false,
        shared_with_ai_apps: false,
        content: copy,
    };
    let base = render(&MeetingFileOut {
        version: VERSION,
        meeting: &meeting,
    })
    .len();
    let mut current = base;
    while current + 200 < MAX_MEETING_BYTES as usize {
        let text_len = (MAX_MEETING_BYTES as usize - current - 200).min(MAX_LINE_CHARS);
        meeting.content.transcript.push(Line {
            at_ms: 1,
            end_ms: None,
            label: None,
            echo: false,
            marked: false,
            speaker_id: None,
            text: "x".repeat(text_len),
        });
        current = render(&MeetingFileOut {
            version: VERSION,
            meeting: &meeting,
        })
        .len();
    }
    assert!(base < MAX_MEETING_BYTES as usize);
    assert!(meeting.content.valid());
    let primary = meeting.content.clone();
    meeting.content.cue_outcome_history = Some(cue_history(1, 0));
    let (_, outcome) = Store::render_meeting(&mut meeting).unwrap();
    assert_eq!(outcome.diagnostic_unavailable, Some(Issue::Size));
    assert_eq!(meeting.content, primary, "no transcript/notes displaced");
    let kept = store.keep("Fictional archive", meeting.content).unwrap();
    assert_eq!(store.open_meeting(&kept.id).unwrap().content, primary);
}

#[test]
fn malformed_optional_file_data_keeps_primary_readable_and_never_reemits_raw_fields() {
    use crate::cue_outcome_history::Issue;
    let folder = Folder::new("cue-corrupt-auxiliary");
    let store = folder.store();
    let original = content(1, "Fictional copper gate.");
    let kept = store.keep("Gate review", original.clone()).unwrap();
    let path = Store::meeting_path(&folder.root(), &kept.id);
    let mut file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    file["cueOutcomeHistory"] =
        serde_json::json!({"version":1,"parts":[],"rawResponse":"FICTIONAL_PRIVATE_SENTINEL"});
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let opened = store.open_meeting(&kept.id).unwrap();
    assert_eq!(opened.content.transcript, original.transcript);
    assert_eq!(opened.content.notes, original.notes);
    assert_eq!(
        opened
            .content
            .cue_outcome_history
            .as_ref()
            .unwrap()
            .unavailable,
        Some(Issue::Invalid)
    );
    assert!(!serde_json::to_string(&opened).unwrap().contains("SENTINEL"));
    store.rename(&kept.id, "Gate follow-up").unwrap();
    assert!(!String::from_utf8(fs::read(path).unwrap())
        .unwrap()
        .contains("SENTINEL"));
    assert_eq!(store.cue_outcome_history_issue(), Some(Issue::Invalid));
}

#[test]
fn folder_batches_retain_last_diagnostic_bearing_outcome_only_after_publication() {
    use crate::cue_outcome_history::{History, Issue};
    for rename in [true, false] {
        for reports_issue in [true, false] {
            for publication_fails in [true, false] {
                let folder = Folder::new("cue-folder-batch");
                let store = folder.store();
                store.create_folder("Orchard").unwrap();
                // keep inserts at the front: bearing evidence is written first,
                // followed by legacy content that must not replace its outcome.
                let legacy = store
                    .keep("Legacy page", content(1, "Fictional legacy page."))
                    .unwrap();
                let mut bearing = content(2, "Fictional orchard review.");
                bearing.cue_outcome_history = Some(if reports_issue {
                    History::unavailable(Issue::Limit)
                } else {
                    cue_history(1, 0)
                });
                let bearing = store.keep("Orchard review", bearing).unwrap();
                store.set_folder(&bearing.id, Some("Orchard")).unwrap();
                store.set_folder(&legacy.id, Some("Orchard")).unwrap();
                assert_eq!(
                    store
                        .list(None)
                        .meetings
                        .iter()
                        .filter(|m| m.folder.as_deref() == Some("Orchard"))
                        .map(|m| m.id.clone())
                        .collect::<Vec<_>>(),
                    vec![bearing.id.clone(), legacy.id.clone()]
                );
                // Establish the opposite prior outcome with an unrelated write.
                let prior = (!reports_issue).then_some(Issue::Invalid);
                let mut seed = content(3, "Fictional separate notebook.");
                seed.cue_outcome_history =
                    Some(prior.map_or_else(|| cue_history(9, 0), History::unavailable));
                store.keep("Separate notebook", seed).unwrap();
                assert_eq!(store.cue_outcome_history_issue(), prior);
                let index_before = fs::read(folder.root().join(INDEX)).unwrap();
                if publication_fails {
                    store.fail_next_index_commit_for_test();
                }
                let result = if rename {
                    store.rename_folder("Orchard", "Orchard renamed")
                } else {
                    store.delete_folder("Orchard")
                };
                if publication_fails {
                    assert_eq!(result, Err(Error::Write));
                    assert_eq!(
                        store.cue_outcome_history_issue(),
                        prior,
                        "failed publication cannot publish a diagnostic outcome"
                    );
                    assert_eq!(fs::read(folder.root().join(INDEX)).unwrap(), index_before);
                } else {
                    result.unwrap();
                    assert_eq!(
                        store.cue_outcome_history_issue(),
                        reports_issue.then_some(Issue::Limit),
                        "legacy tail cannot hide an issue or prevent clearing it"
                    );
                }
                assert!(store
                    .open_meeting(&legacy.id)
                    .unwrap()
                    .content
                    .cue_outcome_history
                    .is_none());
            }
        }
    }
}

#[test]
fn local_turn_timing_survives_save_update_and_recovery_without_changing_export() {
    let folder = Folder::new("turn-timing");
    let store = folder.store();
    let mut original = content(5_000, "The fictional garden rota is ready.");
    let saved = store.keep("Fictional garden", original.clone()).unwrap();
    let plain_markdown = store.open_meeting(&saved.id).unwrap().markdown();
    original.transcript[0].end_ms = Some(18_000);
    let timed = store
        .keep("Fictional timed garden", original.clone())
        .unwrap();
    assert_eq!(
        store.open_meeting(&timed.id).unwrap().content.transcript[0].end_ms,
        Some(18_000)
    );
    store.update(&saved.id, original.clone()).unwrap();
    let opened = store.open_meeting(&saved.id).unwrap();
    assert_eq!(opened.content.transcript[0].end_ms, Some(18_000));
    assert_eq!(opened.markdown(), plain_markdown);
    let json = serde_json::to_value(&opened).unwrap();
    assert_eq!(json["transcript"][0]["endMs"], 18_000);
    let recovery = Recovery {
        title: Some("Fictional garden".into()),
        kept_id: Some(saved.id),
        content: original,
        recording: None,
    };
    store.write_recovery(&recovery).unwrap();
    assert_eq!(store.read_recovery(), Some(recovery.clone()));
    store.clear_answered_recovery(&recovery, false);
    let mut invalid = recovery;
    invalid.content.transcript[0].end_ms = Some(3_999);
    store.write_recovery(&invalid).unwrap();
    assert_eq!(
        store.read_recovery().unwrap().content.transcript[0].end_ms,
        None
    );
    let recovery_path = folder.root().join(RECOVERY);
    let mut value: Value = serde_json::from_slice(&fs::read(&recovery_path).unwrap()).unwrap();
    value["content"]["transcript"][0]["endMs"] = serde_json::json!({"bad": true});
    assert!(value["content"]["transcript"][0]["endMs"].is_object());
    fs::write(&recovery_path, serde_json::to_vec(&value).unwrap()).unwrap();
    let restored = store.read_recovery().unwrap();
    assert_eq!(restored.content.transcript[0].end_ms, None);
    assert_eq!(
        restored.content.transcript[0].text,
        "The fictional garden rota is ready."
    );
}

#[test]
fn optional_bad_or_legacy_timing_never_hides_a_valid_primary_transcript() {
    let folder = Folder::new("bad-turn-timing");
    let store = folder.store();
    let saved = store
        .keep(
            "Fictional garden",
            content(5_000, "Check the fictional gate."),
        )
        .unwrap();
    let path = Store::meeting_path(&folder.root(), &saved.id);
    let pristine: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut variants = vec![
        serde_json::json!(-1),
        serde_json::json!("bad"),
        serde_json::json!({}),
        serde_json::json!([]),
        serde_json::json!(1.5),
        serde_json::json!(3_999),
        serde_json::json!(1_800_001),
        serde_json::json!(u64::MAX),
        Value::Null,
    ];
    variants.push(serde_json::json!(true));
    for bad in variants {
        let mut value = pristine.clone();
        value["transcript"][0]["endMs"] = bad;
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        let read = store.open_meeting(&saved.id).unwrap();
        assert_eq!(read.content.transcript[0].text, "Check the fictional gate.");
        assert_eq!(read.content.transcript[0].end_ms, None);
    }
    fs::write(&path, serde_json::to_vec(&pristine).unwrap()).unwrap();
    assert_eq!(
        store.open_meeting(&saved.id).unwrap().content.transcript[0].end_ms,
        None
    );
}

#[test]
fn composed_optional_cue_history_and_reported_turn_ends_survive_keep_update_recovery() {
    let folder = Folder::new("composed-cue-history-turn-ends");
    let store = folder.store();
    let mut copy = content(1_000, "The fictional east gate review continues.");
    copy.duration_ms = 32_000;
    copy.sources = Sources::Both;
    copy.transcript[0].at_ms = 10_000;
    copy.transcript[0].end_ms = Some(20_000);
    copy.transcript.push(Line {
        at_ms: 20_000,
        end_ms: Some(28_000),
        label: Some(Label::Them),
        echo: false,
        marked: false,
        speaker_id: Some(0),
        text: "The fictional last segment reaches its reported end.".into(),
    });
    copy.cue_outcome_history = Some(cue_history(1, 0));
    let kept = store
        .keep("Fictional composed timing", copy.clone())
        .unwrap();
    store.update(&kept.id, copy.clone()).unwrap();
    let saved = store.open_meeting(&kept.id).unwrap();
    assert_eq!(saved.content.transcript, copy.transcript);
    assert_eq!(saved.content.cue_outcome_history, copy.cue_outcome_history);
    store
        .write_recovery(&Recovery {
            title: Some("Fictional composed timing".into()),
            kept_id: Some(kept.id),
            content: copy.clone(),
            recording: None,
        })
        .unwrap();
    let recovered = store.read_recovery().unwrap();
    assert_eq!(recovered.content.transcript, copy.transcript);
    let history = recovered.content.cue_outcome_history.unwrap();
    assert_eq!(history.parts.len(), 1);
    assert_eq!(
        history.parts[0].state,
        crate::cue_outcome_history::Finality::Incomplete
    );
    assert_eq!(history.parts[0].outcomes.pending, 1);
}

#[test]
fn a_kept_microphone_backend_round_trips_and_an_unknown_one_reads_as_absent() {
    use crate::microphone::{FallbackStage, MicrophoneBackend};
    let mut kept = content(1, "Fictional line.");
    for backend in [
        MicrophoneBackend::VoiceProcessingIo,
        MicrophoneBackend::Cpal {
            fallback_stage: None,
            fallback_os_status: None,
        },
        MicrophoneBackend::Cpal {
            fallback_stage: Some(FallbackStage::Initialize),
            fallback_os_status: None,
        },
        MicrophoneBackend::Cpal {
            fallback_stage: Some(FallbackStage::InputIo),
            fallback_os_status: Some(-10865),
        },
    ] {
        kept.microphone = Some(backend);
        let text = serde_json::to_string(&kept).unwrap();
        let read: Content = serde_json::from_str(&text).unwrap();
        assert_eq!(read.microphone, Some(backend));
    }
    // Earlier meetings without fallbackOsStatus deserialize cleanly.
    let mut legacy = serde_json::to_value(&kept).unwrap();
    legacy["microphone"] = serde_json::json!({"backend": "cpal", "fallbackStage": "inputIo"});
    let read_legacy: Content = serde_json::from_value(legacy).unwrap();
    assert_eq!(
        read_legacy.microphone,
        Some(MicrophoneBackend::Cpal {
            fallback_stage: Some(FallbackStage::InputIo),
            fallback_os_status: None,
        })
    );
    let mut value = serde_json::to_value(&kept).unwrap();
    // A value from a newer build never stops the meeting from opening.
    value["microphone"] = serde_json::json!({"backend": "futureBackend"});
    let read: Content = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(read.microphone, None);
    value.as_object_mut().unwrap().remove("microphone");
    let read: Content = serde_json::from_value(value).unwrap();
    assert_eq!(read.microphone, None);
}

#[test]
fn a_kept_microphone_backend_stays_out_of_the_markdown_export() {
    use crate::microphone::{FallbackStage, MicrophoneBackend};

    let folder = Folder::new("mic-backend-markdown");
    let store = folder.store();

    let backends = [
        MicrophoneBackend::VoiceProcessingIo,
        MicrophoneBackend::Cpal {
            fallback_stage: None,
            fallback_os_status: None,
        },
        MicrophoneBackend::Cpal {
            fallback_stage: Some(FallbackStage::Initialize),
            fallback_os_status: None,
        },
        MicrophoneBackend::Cpal {
            fallback_stage: Some(FallbackStage::VoiceProcessingProperty),
            fallback_os_status: Some(-10879),
        },
    ];
    let forbidden = [
        "voiceprocessingio",
        "cpal",
        "fallbackstage",
        "fallbackosstatus",
        "-10879",
        "voiceprocessingproperty",
        "initialize",
        "micbackend",
        "\"backend\"",
    ];

    // Kept meeting with transcript and cues, and kept meeting with notes only (no transcript/cues).
    let mut with_transcript_and_cues = content(10_000, "We will ship the fictional crate Friday.");
    with_transcript_and_cues.notes = "Check the fictional crate count.".into();
    with_transcript_and_cues.cues = vec![Cue {
        at_ms: 4_000,
        kind: "Timing".into(),
        question: "Which Friday does the fictional crate ship?".into(),
        evidence: "We will ship the fictional crate Friday.".into(),
    }];

    let mut notes_only = content(10_000, "Unused line.");
    notes_only.transcript.clear();
    notes_only.cues.clear();
    notes_only.notes = "Fictional notes without transcript or cues.".into();

    for (label, base) in [
        ("with-transcript-and-cues", with_transcript_and_cues),
        ("notes-only", notes_only),
    ] {
        let baseline = store
            .keep("Fictional orchard review", base.clone())
            .unwrap();
        let baseline_md = store.open_meeting(&baseline.id).unwrap().markdown();

        for backend in backends {
            let mut with_backend = base.clone();
            with_backend.microphone = Some(backend);
            let kept = store
                .keep("Fictional orchard review", with_backend)
                .unwrap();
            let raw = fs::read_to_string(folder.root().join(&kept.id).join(MEETING)).unwrap();
            assert!(
                raw.contains("\"microphone\""),
                "{label}: kept meeting json should retain microphone backend"
            );

            let markdown = store.open_meeting(&kept.id).unwrap().markdown();
            assert_eq!(
                markdown, baseline_md,
                "{label}: microphone backend {backend:?} must not alter Markdown export"
            );
            let lower = markdown.to_lowercase();
            for token in forbidden {
                assert!(
                    !lower.contains(token),
                    "{label}: Markdown export leaked {token}: {markdown}"
                );
            }
        }
    }

    // Session Markdown export (Engine::markdown) with and without transcript/cues.
    for keep_meeting in [false, true] {
        let mut baseline_engine = crate::engine::Engine::live();
        baseline_engine
            .update_notes("Fictional orchard notes.".into())
            .unwrap();
        baseline_engine.start().unwrap();
        baseline_engine.advance(2_000);
        let base_session = baseline_engine.session();
        baseline_engine
            .ingest_from(
                base_session,
                crate::engine::LineOrigin::Microphone,
                crate::engine::Segment {
                    end_ms: None,
                    id: "fictional-1".into(),
                    at_ms: 1_000,
                    speaker: "You".into(),
                    speaker_id: None,
                    text: "Let's ship the fictional crate on Friday.".into(),
                },
            )
            .unwrap();
        baseline_engine.end();
        baseline_engine.set_keep_meeting(keep_meeting);
        let baseline_md = baseline_engine.markdown();

        for backend in backends {
            let mut engine = crate::engine::Engine::live();
            engine
                .update_notes("Fictional orchard notes.".into())
                .unwrap();
            engine.start().unwrap();
            let session = engine.session();
            engine.microphone_opened(session, Some(backend));
            engine.advance(2_000);
            engine
                .ingest_from(
                    session,
                    crate::engine::LineOrigin::Microphone,
                    crate::engine::Segment {
                        end_ms: None,
                        id: "fictional-1".into(),
                        at_ms: 1_000,
                        speaker: "You".into(),
                        speaker_id: None,
                        text: "Let's ship the fictional crate on Friday.".into(),
                    },
                )
                .unwrap();
            engine.end();
            engine.set_keep_meeting(keep_meeting);

            let markdown = engine.markdown();
            assert_eq!(
                markdown, baseline_md,
                "keep_meeting={keep_meeting}: microphone backend {backend:?} must not alter session Markdown export"
            );
            let lower = markdown.to_lowercase();
            for token in forbidden {
                assert!(
                    !lower.contains(token),
                    "keep_meeting={keep_meeting}: session Markdown export leaked {token}: {markdown}"
                );
            }
        }
    }
}

/// A kept meeting with every field added since the last privacy evidence:
/// the live list, speaker names and merges, and cue request counts.
fn meeting_with_newest_fields() -> Content {
    let mut kept = content(9_000, "I will order the fictional trellis wire.");
    kept.sources = Sources::Application;
    kept.transcript[0].speaker_id = Some(0);
    kept.transcript.push(Line {
        at_ms: 6_000,
        end_ms: None,
        label: None,
        echo: false,
        marked: false,
        speaker_id: Some(2),
        text: "Same fictional person, new diarization label.".into(),
    });
    kept.speaker_names = BTreeMap::from([(0, "Ilse".to_string())]);
    kept.speaker_merges = BTreeMap::from([(2, 0)]);
    kept.cue_outcomes = Some(crate::engine::CueOutcomes {
        registered: true,
        dispatched: 4,
        quiet: 3,
        shown: 1,
        ..Default::default()
    });
    kept.live_list = Some(vec![ListItem {
        section: crate::live_list::Section::Action,
        text: "Order the fictional trellis wire".into(),
        owner: Some("Ilse".into()),
        due: Some("Friday".into()),
        state: crate::live_list::ItemState::Open,
        at_ms: 4_000,
        sources_at_ms: vec![4_000],
    }]);
    kept
}

/// Every file under `root`, read as text where it is text.
fn every_file_text(root: &Path) -> String {
    let mut out = String::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push_str(&String::from_utf8_lossy(&fs::read(&path).unwrap()));
            }
        }
    }
    out
}

#[test]
fn the_live_list_merges_and_cue_counts_are_kept_go_with_delete_and_stay_out_of_the_export() {
    let folder = Folder::new("newest-fields");
    let store = folder.store();
    let full = meeting_with_newest_fields();
    let kept = store.keep("Fictional trellis sync", full.clone()).unwrap();
    // PRIVACY.md: a kept meeting holds the live list as it stood, the
    // speaker names and merges, and counts of cue requests (no content).
    let file = fs::read_to_string(folder.root().join(&kept.id).join(MEETING)).unwrap();
    for field in ["liveList", "speakerMerges", "speakerNames", "cueOutcomes"] {
        assert!(file.contains(field), "the kept meeting lacks {field}");
    }
    // Local audio recording off: nothing of audio is written.
    assert!(!folder.root().join(RECORDINGS).exists());
    assert!(!folder.root().join(&kept.id).join(AUDIO).exists());

    // The export is the same with or without the live list and cue counts,
    // and with a recording attached: none of them reaches it. Merged
    // speakers show under the one name.
    let recording = fictional_recording(&store);
    store.attach_audio(&kept.id, &recording, 0).unwrap();
    let markdown = store.open_meeting(&kept.id).unwrap().markdown();
    let mut bare = full.clone();
    bare.live_list = None;
    bare.cue_outcomes = None;
    bare.cue_outcome_history = None;
    let other = store.keep("Fictional trellis sync", bare).unwrap();
    assert_eq!(markdown, store.open_meeting(&other.id).unwrap().markdown());
    assert!(!markdown.contains("Order the fictional"));
    assert!(markdown.contains("Ilse: Same fictional person, new diarization label."));
    assert!(!markdown.contains("Speaker 3"));

    // Delete meeting takes the list, merges, counts and both audio tracks'
    // folder with it; the other meeting is untouched.
    store.delete(&kept.id).unwrap();
    assert!(!folder.root().join(&kept.id).exists());
    assert!(store.audio_parts(&kept.id).is_empty());
    let left = every_file_text(&folder.root());
    assert!(!left.contains(&kept.id));
    assert!(!left.contains("Order the fictional trellis wire"));
    assert!(!left.contains("synthetic"));

    // Delete all meetings takes the rest, a recovery file and a live
    // recording folder included.
    store
        .write_recovery(&Recovery {
            title: None,
            kept_id: None,
            content: meeting_with_newest_fields(),
            recording: None,
        })
        .unwrap();
    let live = fictional_recording(&store);
    store.delete_all().unwrap();
    assert!(!live.exists());
    assert!(!folder.root().exists());
}

#[test]
fn the_recovery_file_holds_the_kept_meeting_fields_title_and_recording_name_never_audio() {
    let folder = Folder::new("recovery-fields");
    let store = folder.store();
    let recording = fictional_recording(&store);
    let name = recording.file_name().unwrap().to_str().unwrap().to_string();
    let recovery = Recovery {
        title: Some("Fictional trellis sync".into()),
        kept_id: Some(
            store
                .keep("Earlier fictional meeting", meeting_with_newest_fields())
                .unwrap()
                .id,
        ),
        content: meeting_with_newest_fields(),
        recording: Some(RecoveredAudio {
            folder: name.clone(),
            offset_ms: 0,
        }),
    };
    store.write_recovery(&recovery).unwrap();
    let path = folder.root().join(RECOVERY);
    let file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    // PRIVACY.md: the session so far (the fields a kept meeting holds, the
    // live list among them), its title, the kept meeting it continues and
    // the recording folder's name; nothing else.
    let keys = |value: &Value| -> std::collections::BTreeSet<String> {
        value.as_object().unwrap().keys().cloned().collect()
    };
    assert_eq!(
        keys(&file),
        ["version", "title", "keptId", "content", "recording"]
            .map(String::from)
            .into()
    );
    let stored = store
        .keep("Fictional comparison", recovery.content.clone())
        .unwrap();
    let kept_file: Value =
        serde_json::from_slice(&fs::read(folder.root().join(&stored.id).join(MEETING)).unwrap())
            .unwrap();
    let mut kept_fields = keys(&kept_file);
    for meeting_only in ["id", "title", "revision", "version"] {
        kept_fields.remove(meeting_only);
    }
    assert_eq!(keys(&file["content"]), kept_fields);
    assert!(file["content"]["liveList"].is_array());
    store.delete(&stored.id).unwrap();
    assert_eq!(
        file["recording"],
        serde_json::json!({"folder": name, "offsetMs": 0})
    );
    // Never audio itself: the recording stays in its own folder.
    assert!(!fs::read_to_string(&path).unwrap().contains("synthetic"));
    // Removed once the meeting is kept (the app clears it after a keep).
    let kept = store
        .keep("Fictional trellis sync", recovery.content.clone())
        .unwrap();
    store.clear_answered_recovery(&store.read_recovery().unwrap(), false);
    assert!(!path.exists());
    assert!(store.read_recovery().is_none());
    assert!(folder.root().join(&kept.id).exists());

    // With the live list off and no recording, the file holds neither.
    let mut plain = recovery.clone();
    plain.content.live_list = None;
    plain.recording = None;
    store.clean_recordings(None);
    store.write_recovery(&plain).unwrap();
    let file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(file["content"].get("liveList").is_none());
    assert!(file.get("recording").is_none());
    assert!(!folder.root().join(RECORDINGS).join(&name).exists());
}

#[test]
fn kept_meeting_export_selection_filters_cues_and_lines_preserving_merges_and_privacy() {
    let mut meeting_content = content(1_700_000_000_000, "Fictional orchard notes.");
    meeting_content.sources = Sources::Both;
    meeting_content.microphone = Some(crate::microphone::MicrophoneBackend::VoiceProcessingIo);
    meeting_content.speaker_names.insert(0, "Priya".into());
    meeting_content.speaker_merges.insert(1, 0);
    meeting_content.cues = vec![
        Cue {
            at_ms: 4_000,
            kind: "You could ask".into(),
            question: "Who waters the fictional orchard?".into(),
            evidence: "Someone should water the orchard.".into(),
        },
        Cue {
            at_ms: 9_000,
            kind: "You could ask".into(),
            question: "Which Friday is the harvest?".into(),
            evidence: "Harvest is soon.".into(),
        },
    ];
    meeting_content.transcript = vec![
        Line {
            at_ms: 3_000,
            end_ms: Some(5_000),
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: Some(0),
            text: "Someone should water the orchard.".into(),
        },
        Line {
            at_ms: 8_000,
            end_ms: Some(10_000),
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: Some(1),
            text: "Harvest is soon.".into(),
        },
        Line {
            at_ms: 14_000,
            end_ms: Some(16_000),
            label: Some(Label::You),
            echo: false,
            marked: false,
            speaker_id: None,
            text: "I can bring the spare watering cans.".into(),
        },
    ];
    let folder = Folder::new("export-selection");
    let store = folder.store();
    let saved = store
        .keep("Fictional orchard sync", meeting_content)
        .unwrap();
    let meeting = store.open_meeting(&saved.id).unwrap();

    // Default includes all cues and lines, preserves speaker merges, and omits microphone backend.
    let full = meeting.markdown_with_selection(None);
    assert!(full.contains("Who waters the fictional orchard?"));
    assert!(full.contains("Which Friday is the harvest?"));
    assert!(full.contains("- 00:03 Priya: Someone should water the orchard."));
    assert!(full.contains("- 00:08 Priya: Harvest is soon."));
    assert!(full.contains("- 00:14 You: I can bring the spare watering cans."));
    assert!(!full.to_lowercase().contains("voiceprocessing"));
    assert!(!full.to_lowercase().contains("micbackend"));

    // Selecting specific indices omits only unchecked items and preserves speaker merges.
    let filtered = meeting.markdown_with_selection(Some(&crate::engine::ExportSelection {
        include_cues: Some(true),
        cue_indices: Some(vec![0]),
        include_transcript: Some(true),
        transcript_indices: Some(vec![1, 2]),
    }));
    assert!(filtered.contains("Who waters the fictional orchard?"));
    assert!(!filtered.contains("Which Friday is the harvest?"));
    assert!(!filtered.contains("- 00:03 Priya:"));
    assert!(filtered.contains("- 00:08 Priya: Harvest is soon."));
    assert!(filtered.contains("- 00:14 You: I can bring the spare watering cans."));

    // Unchecking sections omits them completely; empty selection renders None.
    let cues_off = meeting.markdown_with_selection(Some(&crate::engine::ExportSelection {
        include_cues: Some(false),
        cue_indices: None,
        include_transcript: Some(true),
        transcript_indices: Some(vec![]),
    }));
    assert!(!cues_off.contains("## Cues shown"));
    assert!(cues_off.contains("## Transcript"));
    assert!(cues_off.contains("None.\n"));
}

#[test]
fn saved_meeting_live_list_is_excluded_from_ask_and_selective_markdown_exports() {
    let folder = Folder::new("saved-live-list-ask-export");
    let store = folder.store();
    let mut meeting_content = content(1_700_000_000_000, "Fictional orchard transcript line.");
    meeting_content.live_list = Some(vec![ListItem {
        section: crate::live_list::Section::Topic,
        text: "Fictional unique live-list topic marker".into(),
        owner: None,
        due: None,
        state: crate::live_list::ItemState::Open,
        at_ms: 4_000,
        sources_at_ms: vec![4_000],
    }]);
    let saved = store
        .keep("Fictional orchard review", meeting_content)
        .unwrap();
    let meeting = store.open_meeting(&saved.id).unwrap();

    // Preserved in the kept meeting, excluded from full and selective Markdown exports.
    assert_eq!(
        meeting.content.live_list.as_ref().unwrap()[0].text,
        "Fictional unique live-list topic marker"
    );
    let full = meeting.markdown();
    let selective = meeting.markdown_with_selection(Some(&crate::engine::ExportSelection {
        include_cues: Some(true),
        cue_indices: None,
        include_transcript: Some(true),
        transcript_indices: Some(vec![0]),
    }));
    for export in [&full, &selective] {
        assert!(!export.contains("Fictional unique live-list topic marker"));
        assert!(!export.contains("liveList"));
    }

    // Saved-meeting Ask builds its request solely from transcript lines, never the live list.
    let mut qa = crate::meeting_qa::Record::default();
    let target = crate::llm_provider::resolved_cue_model();
    let scope = qa
        .prepare_source(
            crate::meeting_qa::saved_lines(&meeting),
            crate::meeting_qa::Source::Saved {
                id: meeting.id.clone(),
                revision: meeting.revision,
            },
            false,
            target.clone(),
        )
        .unwrap();
    let prepared = qa
        .begin(&scope.ticket, "What was discussed?", &target)
        .unwrap();
    let body = prepared.body().to_string();
    assert!(body.contains("Fictional orchard transcript line."));
    assert!(!body.contains("Fictional unique live-list topic marker"));
    assert!(!body.contains("liveList"));
}

#[test]
fn corrupted_truncated_or_invalid_recovery_json_degrades_safely_without_wiping_kept_meetings() {
    let folder = Folder::new("recovery-corrupt-preserves-kept");
    let store = folder.store();

    // Keep an existing fictional meeting with Focus, cues, notes, and attached audio.
    let mut existing = content(1_700_000_000_000, "Fictional existing greenhouse check.");
    existing.focus = vec!["Confirm fictional delivery window".into()];
    let kept = store.keep("Fictional kept meeting", existing).unwrap();
    let rec = fictional_recording(&store);
    store.attach_audio(&kept.id, &rec, 0).unwrap();
    let before = store.open_meeting(&kept.id).unwrap();

    // Write a valid recovery.json first to obtain realistic JSON bytes for truncation.
    let valid_recovery = Recovery {
        title: Some("Fictional in-progress call".into()),
        kept_id: Some(kept.id.clone()),
        content: content(1_700_000_100_000, "Fictional mid-call line."),
        recording: None,
    };
    store.write_recovery(&valid_recovery).unwrap();
    let recovery_path = folder.root().join(RECOVERY);
    let valid_bytes = fs::read(&recovery_path).unwrap();
    assert!(valid_bytes.len() > 20);

    // Prepare corrupted/invalid payloads: truncated JSON, empty file, oversized file,
    // self-merge speakerMerges, and non-flat transitive speakerMerges.
    let truncated = valid_bytes[..valid_bytes.len() / 2].to_vec();
    let empty = Vec::new();
    let oversized = vec![b' '; (MAX_RECOVERY_BYTES as usize) + 1_024];
    let mut self_merge_json: Value = serde_json::from_slice(&valid_bytes).unwrap();
    self_merge_json["content"]["speakerMerges"] = serde_json::json!({"0": 0});
    let mut non_flat_json: Value = serde_json::from_slice(&valid_bytes).unwrap();
    non_flat_json["content"]["speakerMerges"] = serde_json::json!({"2": 1, "1": 0});

    for (label, payload) in [
        ("truncated", truncated),
        ("empty", empty),
        ("oversized", oversized),
        ("self-merge", serde_json::to_vec(&self_merge_json).unwrap()),
        ("non-flat", serde_json::to_vec(&non_flat_json).unwrap()),
    ] {
        fs::write(&recovery_path, &payload).unwrap();
        assert_eq!(
            store.read_recovery(),
            None,
            "{label} recovery.json must degrade to None"
        );
        // Existing kept meeting and its attached audio remain completely intact.
        let listed = store.list(None);
        assert_eq!(listed.meetings.len(), 1, "{label} must not wipe list");
        assert_eq!(listed.meetings[0].id, kept.id);
        assert_eq!(store.open_meeting(&kept.id).unwrap(), before);
        assert_eq!(store.audio_parts(&kept.id).len(), 1);
        store.clean_recordings(None);
        assert_eq!(store.audio_parts(&kept.id).len(), 1);
    }

    // A fresh valid write_recovery cleanly replaces the damaged file and round-trips.
    store.write_recovery(&valid_recovery).unwrap();
    assert_eq!(store.read_recovery(), Some(valid_recovery));
}

#[test]
fn resuming_into_existing_saved_meeting_preserves_prior_content_and_audio_without_duplicates() {
    use crate::engine::{Engine, LineOrigin, Segment, SessionSources};

    let folder = Folder::new("resume-existing-saved");
    let store = folder.store();

    // Part 1: live session with transcript, notes, Focus, a cue, and kept meeting notes.
    let mut first = Engine::live();
    first.start().unwrap();
    first.set_sources(SessionSources::both(("Fictional Call", "sel-1")));
    let s1 = first.session();
    first
        .update_notes("Fictional notes from part one.".into())
        .unwrap();
    first
        .set_focus(vec![
            "Check fictional greenhouse vents".into(),
            "Confirm Friday seed delivery".into(),
        ])
        .unwrap();
    first.advance(10_000);
    first
        .ingest_from(
            s1,
            LineOrigin::Application,
            Segment {
                end_ms: None,
                id: "p1-a".into(),
                at_ms: 2_000,
                speaker: "Speaker".into(),
                speaker_id: Some(0),
                text: "Fictional part one opening.".into(),
            },
        )
        .unwrap();
    first
        .ingest_from(
            s1,
            LineOrigin::Microphone,
            Segment {
                end_ms: None,
                id: "p1-b".into(),
                at_ms: 6_000,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: "Fictional part one reply.".into(),
            },
        )
        .unwrap();
    first.end();

    let mut initial = first.keepable_meeting(true).unwrap();
    initial.cues.push(Cue {
        at_ms: 7_000,
        kind: "Timing".into(),
        question: "Is Friday confirmed for the fictional seed delivery?".into(),
        evidence: "Fictional part one opening.".into(),
    });
    initial.meeting_notes = Some("## Meeting notes\n\n- Original fictional summary.".into());
    let saved = store.keep("Fictional greenhouse sync", initial).unwrap();
    let rec0 = fictional_recording(&store);
    store.attach_audio(&saved.id, &rec0, 0).unwrap();

    // Person also saves a local summary edit before resuming.
    let edited = store
        .edit_meeting_notes(
            &saved.id,
            saved.revision,
            Some("## Meeting notes\n\n- Person-edited fictional summary.".into()),
        )
        .unwrap();
    assert_eq!(edited.content.focus.len(), 2);

    // Part 2: resume into the existing saved meeting, preserving earlier Focus when
    // later Focus is empty, adding new lines and a new cue, and attaching audio/1.
    let resumed = first
        .resume_point(Some((saved.id.clone(), edited.content.clone())), true)
        .unwrap();
    let mut second = Engine::live();
    second
        .update_notes("Fictional notes from part one.\nAdded in part two.".into())
        .unwrap();
    second.start().unwrap();
    second.continue_meeting(resumed);
    second.set_sources(SessionSources::both(("Fictional Call", "sel-1")));
    let s2 = second.session();
    let offset_ms = second.meeting_offset_ms();
    second.advance(8_000);
    second
        .ingest_from(
            s2,
            LineOrigin::Application,
            Segment {
                end_ms: None,
                id: "p2-a".into(),
                at_ms: 1_000,
                speaker: "Speaker".into(),
                speaker_id: Some(0),
                text: "Fictional part two continuation.".into(),
            },
        )
        .unwrap();
    second
        .ingest_from(
            s2,
            LineOrigin::Microphone,
            Segment {
                end_ms: None,
                id: "p2-b".into(),
                at_ms: 4_000,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: "Fictional part two wrap-up.".into(),
            },
        )
        .unwrap();
    second.end();

    let mut merged = second.keepable_meeting(true).unwrap();
    merged.cues.push(Cue {
        at_ms: offset_ms + 3_000,
        kind: "Owner".into(),
        question: "Who owns the fictional follow-up?".into(),
        evidence: "Fictional part two continuation.".into(),
    });
    store.update(&saved.id, merged).unwrap();
    let rec1 = fictional_recording(&store);
    store.attach_audio(&saved.id, &rec1, offset_ms).unwrap();

    // Reopen and verify zero duplicate lines and complete preservation of prior data + audio.
    let reopened = store.open_meeting(&saved.id).unwrap();
    let texts: Vec<&str> = reopened
        .content
        .transcript
        .iter()
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(
        texts,
        vec![
            "Fictional part one opening.",
            "Fictional part one reply.",
            "Fictional part two continuation.",
            "Fictional part two wrap-up.",
        ]
    );
    assert_eq!(reopened.content.gaps.len(), 1);
    assert_eq!(
        reopened.content.notes,
        "Fictional notes from part one.\nAdded in part two."
    );
    assert_eq!(
        reopened.content.focus,
        vec![
            "Check fictional greenhouse vents".to_string(),
            "Confirm Friday seed delivery".to_string(),
        ]
    );
    assert_eq!(reopened.content.cues.len(), 2);
    assert_eq!(reopened.content.cues[0].at_ms, 7_000);
    assert_eq!(reopened.content.cues[1].at_ms, offset_ms + 3_000);
    assert_eq!(
        reopened.content.meeting_notes.as_deref(),
        Some("## Meeting notes\n\n- Original fictional summary.")
    );
    assert_eq!(
        reopened.content.meeting_notes_edit.as_deref(),
        Some("## Meeting notes\n\n- Person-edited fictional summary.")
    );

    let parts = store.audio_parts(&saved.id);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].1.offset_ms, 0);
    assert_eq!(parts[1].1.offset_ms, offset_ms);
    assert!(parts[0].0.ends_with("audio/0"));
    assert!(parts[1].0.ends_with("audio/1"));
}

#[test]
fn transitive_speaker_merges_and_rename_flow_across_export_ask_and_notes_preserving_citations() {
    let folder = Folder::new("transitive-speaker-merges");
    let store = folder.store();

    let mut meeting_content = content(1_700_000_000_000, "");
    meeting_content.sources = Sources::Both;
    meeting_content.application = Some("Fictional Call".into());
    meeting_content.transcript = vec![
        Line {
            at_ms: 1_000,
            end_ms: None,
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: Some(0),
            text: "Fictional kickoff from speaker zero.".into(),
        },
        Line {
            at_ms: 1_400,
            end_ms: None,
            label: Some(Label::You),
            echo: true,
            marked: false,
            speaker_id: None,
            text: "Fictional kickoff from speaker zero.".into(),
        },
        Line {
            at_ms: 2_000,
            end_ms: None,
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: Some(1),
            text: "I will check the fictional pump gauge on Monday.".into(),
        },
        Line {
            at_ms: 3_000,
            end_ms: None,
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: Some(2),
            text: "I will send the fictional invoice on Friday.".into(),
        },
        Line {
            at_ms: 4_000,
            end_ms: None,
            label: Some(Label::Them),
            echo: false,
            marked: false,
            speaker_id: Some(3),
            text: "Fictional closing note from speaker three.".into(),
        },
        Line {
            at_ms: 5_000,
            end_ms: None,
            label: Some(Label::You),
            echo: false,
            marked: false,
            speaker_id: None,
            text: "Sounds good for the fictional schedule.".into(),
        },
    ];
    let saved = store
        .keep("Fictional orchard review", meeting_content)
        .unwrap();
    let initial = store.open_meeting(&saved.id).unwrap();

    // Prepare an Ask scope before merges; revision bumps must invalidate it.
    let mut qa = crate::meeting_qa::Record::default();
    let target = crate::llm_provider::resolved_cue_model();
    let _old_scope = qa
        .prepare_source(
            crate::meeting_qa::saved_lines(&initial),
            crate::meeting_qa::Source::Saved {
                id: initial.id.clone(),
                revision: initial.revision,
            },
            false,
            target.clone(),
        )
        .unwrap();

    // Rename speaker 1 first, then perform transitive & repeated merges:
    // 2 -> 1, then 1 -> 0, then 3 -> 1 (into an already-merged speaker), then rename 0 -> Ada Park.
    store.rename_speaker(&saved.id, 1, "Ben Ortiz").unwrap();
    let step1 = store.merge_speaker(&saved.id, 2, 1).unwrap();
    assert_eq!(step1.content.speaker_merges, BTreeMap::from([(2, 1)]));
    let step2 = store.merge_speaker(&saved.id, 1, 0).unwrap();
    assert_eq!(
        step2.content.speaker_merges,
        BTreeMap::from([(1, 0), (2, 0)])
    );
    let step3 = store.merge_speaker(&saved.id, 3, 1).unwrap();
    assert_eq!(
        step3.content.speaker_merges,
        BTreeMap::from([(1, 0), (2, 0), (3, 0)])
    );
    // Duplicate and cyclic merges are rejected without mutating state.
    assert!(matches!(
        store.merge_speaker(&saved.id, 2, 0),
        Err(Error::SpeakerMerge)
    ));
    assert!(matches!(
        store.merge_speaker(&saved.id, 0, 2),
        Err(Error::SpeakerMerge)
    ));
    let merged = store.rename_speaker(&saved.id, 0, "Ada Park").unwrap();

    // Raw speaker IDs on transcript lines never changed.
    let raw_ids: Vec<Option<u32>> = merged
        .content
        .transcript
        .iter()
        .map(|line| line.speaker_id)
        .collect();
    assert_eq!(
        raw_ids,
        vec![Some(0), None, Some(1), Some(2), Some(3), None]
    );

    // Full and selective Markdown exports reflect Ada Park for all merged speakers.
    let full_md = merged.markdown();
    let selective_md = merged.markdown_with_selection(Some(&crate::engine::ExportSelection {
        include_cues: Some(false),
        cue_indices: None,
        include_transcript: Some(true),
        transcript_indices: Some(vec![0, 2, 3, 4, 5]),
    }));
    for md in [&full_md, &selective_md] {
        assert!(md.contains("Ada Park: Fictional kickoff from speaker zero."));
        assert!(md.contains("Ada Park: I will check the fictional pump gauge on Monday."));
        assert!(md.contains("Ada Park: I will send the fictional invoice on Friday."));
        assert!(md.contains("Ada Park: Fictional closing note from speaker three."));
        assert!(md.contains("You: Sounds good for the fictional schedule."));
        assert!(!md.contains("Ben Ortiz"));
        assert!(!md.contains("Speaker 2"));
        assert!(!md.contains("Speaker 3"));
        assert!(!md.contains("Speaker 4"));
    }

    // Ask invalidates the pre-merge revision and keeps exact raw positional citation IDs
    // (skipping the likely echo at raw index 1).
    assert!(!qa.matches_saved(&merged));
    let ask_ids: Vec<String> = crate::meeting_qa::saved_lines(&merged)
        .map(|line| line.id)
        .collect();
    assert_eq!(
        ask_ids,
        vec![
            "saved-line-0",
            "saved-line-2",
            "saved-line-3",
            "saved-line-4",
            "saved-line-5",
        ]
    );

    // Meeting notes request carries Ada Park for every merged line, skips echo index 1,
    // validates Ada Park as action owner on speaker 2's line, and preserves raw source_index.
    let (positions, segments): (Vec<usize>, Vec<crate::engine::Segment>) = merged
        .content
        .transcript
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.echo)
        .map(|(index, line)| {
            (
                index,
                crate::engine::Segment {
                    end_ms: None,
                    id: format!("saved-line-{index}"),
                    at_ms: line.at_ms,
                    speaker: match line.label {
                        Some(Label::You) => crate::engine::YOU,
                        Some(Label::Them) => crate::engine::THEM,
                        None => "Unknown speaker",
                    }
                    .into(),
                    speaker_id: line.speaker_id,
                    text: line.text.clone(),
                },
            )
        })
        .unzip();
    let mut prepared = crate::meeting_notes::prepare_for_with_speakers(
        target,
        &segments,
        None,
        &merged.content.speaker_names,
        &merged.content.speaker_merges,
    )
    .unwrap();
    prepared.bind_saved_positions(positions);
    let request_text = prepared.body()["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        request_text.contains("L3 [00:03] Ada Park: I will send the fictional invoice on Friday.")
    );
    assert!(!request_text.contains("Ben Ortiz"));

    let valid_reply = serde_json::json!({
        "summary": [],
        "decisions": [],
        "actions": [{
            "text": "Send the fictional invoice.",
            "owner": "Ada Park",
            "due": "Friday",
            "lines": ["L3"]
        }],
        "openQuestions": []
    });
    let checked = crate::meeting_notes::check(&valid_reply.to_string(), &prepared).unwrap();
    assert_eq!(checked.items[0].owner.as_deref(), Some("Ada Park"));
    assert_eq!(checked.items[0].sources[0].source_index, Some(3));

    let stale_name_reply = serde_json::json!({
        "summary": [],
        "decisions": [],
        "actions": [{
            "text": "Check the fictional pump gauge.",
            "owner": "Ben Ortiz",
            "due": "Monday",
            "lines": ["L2"]
        }],
        "openQuestions": []
    });
    assert_eq!(
        crate::meeting_notes::check(&stale_name_reply.to_string(), &prepared).unwrap_err(),
        crate::meeting_notes::Invalid::OwnerNotInLines
    );

    // Unmerging speaker 1 restores Ben Ortiz for speaker 1 while keeping 2 and 3 merged into Ada Park.
    let split = store.unmerge_speaker(&saved.id, 1).unwrap();
    assert_eq!(
        split.content.speaker_merges,
        BTreeMap::from([(2, 0), (3, 0)])
    );
    let split_md = split.markdown();
    assert!(split_md.contains("Ben Ortiz: I will check the fictional pump gauge on Monday."));
    assert!(split_md.contains("Ada Park: I will send the fictional invoice on Friday."));
    assert!(split_md.contains("Ada Park: Fictional closing note from speaker three."));
}

#[test]
fn prior_context_excludes_focus_audio_mic_backend_live_list_application_and_transcript() {
    use crate::context::NoteSource;
    let folder = Folder::new("prior-context-strict-exclusions");
    let store = folder.store();

    let mut rich = content(
        1_795_100_000_000,
        "Transcriptonlyword hidden transcript sentence.",
    );
    rich.sources = Sources::Both;
    rich.application = Some("FictionalCallApp".into());
    rich.focus = vec!["Focusonlyword confirm greenhouse glass".into()];
    rich.microphone = Some(crate::microphone::MicrophoneBackend::VoiceProcessingIo);
    rich.transcript[0].label = Some(Label::Them);
    rich.transcript[0].speaker_id = Some(0);
    rich.speaker_names = BTreeMap::from([(0, "Speakeronlyword".into())]);
    rich.live_list = Some(vec![ListItem {
        section: crate::live_list::Section::Action,
        text: "Livelistonlyword repair the irrigation valve".into(),
        owner: Some("Robin".into()),
        due: Some("Tuesday".into()),
        state: crate::live_list::ItemState::Open,
        at_ms: 4_000,
        sources_at_ms: vec![4_000],
    }]);
    rich.meeting_notes = Some("Kept summary about cedar benches.".into());
    rich.notes = "User note about mulch delivery.".into();

    let saved = store.keep("Garden bench sync", rich).unwrap();

    // Attach synthetic local audio files under <id>/audio/0/ to verify prior context ignores audio.
    let audio_dir = folder.root().join(&saved.id).join("audio").join("0");
    std::fs::create_dir_all(&audio_dir).unwrap();
    std::fs::write(audio_dir.join("microphone.aac"), b"AUDIOONLYWORD-FAKE-AAC").unwrap();
    std::fs::write(
        audio_dir.join("audio.json"),
        r#"{"version":1,"format":"aac-adts","sampleRate":16000,"channels":1,"offsetMs":0,"tracks":{"microphone":{"file":"microphone.aac","durationMs":1000}}}"#,
    )
    .unwrap();

    // A second newer meeting with unrelated notes so we can verify non-note fields
    // never match suggest_prior_context keyword ranking.
    let mut newer = content(1_795_200_000_000, "Hello.");
    newer.meeting_notes = None;
    newer.notes = "General schedule check.".into();
    let newer_saved = store.keep("Weekly schedule", newer).unwrap();

    let opened = store.open_meeting(&saved.id).unwrap();
    let item = opened
        .context_item()
        .expect("meeting with notes yields context_item");
    assert!(item.excerpt.contains("Kept summary about cedar benches."));
    assert!(item.excerpt.contains("User note about mulch delivery."));

    let mut source = HistorySource::read(&store).unwrap();
    let fetched = source.fetch(std::slice::from_ref(&saved.id)).unwrap();
    assert_eq!(fetched.len(), 1);
    let suggested = store
        .suggest_prior_context(&["cedar benches".into()], None, 2)
        .unwrap();
    assert_eq!(suggested[0].source_id, saved.id);

    for excerpt in [&item.excerpt, &fetched[0].excerpt, &suggested[0].excerpt] {
        for forbidden in [
            "Transcriptonlyword",
            "Focusonlyword",
            "FictionalCallApp",
            "VoiceProcessingIo",
            "micBackend",
            "Livelistonlyword",
            "Speakeronlyword",
            "AUDIOONLYWORD",
            "microphone.aac",
            "What date should we aim for?",
        ] {
            assert!(
                !excerpt.contains(forbidden),
                "prior context leaked {forbidden}: {excerpt}"
            );
        }
    }

    // Keywords that appear ONLY in focus, live_list, transcript, or application must not
    // boost `saved` above `newer_saved` in Auto prior-context ranking.
    let by_excluded_keywords = store
        .suggest_prior_context(
            &["Focusonlyword Livelistonlyword Transcriptonlyword FictionalCallApp".into()],
            None,
            2,
        )
        .unwrap();
    assert_eq!(
        by_excluded_keywords[0].source_id, newer_saved.id,
        "excluded fields must not influence suggest_prior_context ranking"
    );
}

#[test]
fn prior_context_enforces_2000_char_utf8_safe_bound_with_multibyte_characters() {
    use crate::context::{NoteSource, MAX_EXCERPT_CHARS};
    let folder = Folder::new("prior-context-utf8-bound");
    let store = folder.store();

    // 1. Single-field user notes with 2-, 3-, and 4-byte UTF-8 chars straddling char 2,000.
    let mut single = content(1_795_100_000_000, "Transcript omitted.");
    single.meeting_notes = None;
    let body = format!("{}🌱中—é🌱tail", "é—中🌱".repeat(499)); // 1,996 + 9 = 2,005 chars
    assert_eq!(body.chars().count(), MAX_EXCERPT_CHARS + 5);
    single.notes = body;
    let saved_single = store.keep("Multibyte single field", single).unwrap();

    // 2. Combined meeting_notes + user notes exceeding 2,000 chars with emoji/CJK at the boundary.
    let mut combined = content(1_795_200_000_000, "Transcript omitted.");
    combined.meeting_notes = Some("計画—é🌱".repeat(300)); // 1,200 chars
    combined.notes = "🌱Café—中".repeat(300); // 1,500 chars
    let saved_combined = store.keep("Multibyte combined fields", combined).unwrap();

    // Check HistorySource summaries (including 120-char UTF-8 preview) and fetch.
    let mut source = HistorySource::read(&store).unwrap();
    let summaries = source.summaries();
    assert_eq!(summaries.len(), 2);
    for summary in &summaries {
        assert!(summary.preview.ends_with('…'));
        assert_eq!(summary.preview.chars().count(), 121);
        assert!(summary
            .original_chars
            .is_some_and(|n| n > MAX_EXCERPT_CHARS));
    }

    let fetched = source
        .fetch(&[saved_single.id.clone(), saved_combined.id.clone()])
        .unwrap();
    assert_eq!(fetched.len(), 2);
    for item in &fetched {
        assert_eq!(item.excerpt.chars().count(), MAX_EXCERPT_CHARS);
        assert!(item.original_chars.is_some_and(|n| n > MAX_EXCERPT_CHARS));
    }
    let single_item = fetched
        .iter()
        .find(|i| i.source_id == saved_single.id)
        .unwrap();
    assert_eq!(single_item.original_chars, Some(MAX_EXCERPT_CHARS + 5));
    assert!(single_item.excerpt.ends_with("🌱中—é"));
    assert!(!single_item.excerpt.contains("tail"));

    // Check Auto suggest_prior_context enforces the exact same UTF-8-safe bound.
    let suggested = store.suggest_prior_context(&[], None, 3).unwrap();
    assert_eq!(suggested.len(), 2);
    for item in &suggested {
        assert_eq!(item.excerpt.chars().count(), MAX_EXCERPT_CHARS);
        assert!(item.original_chars.is_some_and(|n| n > MAX_EXCERPT_CHARS));
    }
}

#[test]
fn prior_context_handles_deleted_archived_unarchived_and_empty_kept_meetings_cleanly() {
    use crate::context::NoteSource;
    let folder = Folder::new("prior-context-lifecycle");
    let store = folder.store();

    // Empty notes (even with focus, live_list, and transcript) never qualify for prior context.
    let mut empty = content(1_795_100_000_000, "Transcript only.");
    empty.notes = "  \n\t ".into();
    empty.meeting_notes = None;
    empty.focus = vec!["Confirm orchard schedule".into()];
    empty.live_list = Some(vec![ListItem {
        section: crate::live_list::Section::Decision,
        text: "Use cedar posts.".into(),
        owner: None,
        due: None,
        state: crate::live_list::ItemState::Open,
        at_ms: 1_000,
        sources_at_ms: vec![1_000],
    }]);
    let empty_saved = store.keep("Empty with focus", empty).unwrap();
    assert!(store
        .open_meeting(&empty_saved.id)
        .unwrap()
        .context_item()
        .is_none());

    let mut m1 = content(1_795_200_000_000, "Line 1.");
    m1.notes = "Orchard compost notes.".into();
    m1.meeting_notes = None;
    let saved_1 = store.keep("Orchard compost", m1).unwrap();

    let mut m2 = content(1_795_300_000_000, "Line 2.");
    m2.notes = "Greenhouse roof notes.".into();
    m2.meeting_notes = None;
    let saved_2 = store.keep("Greenhouse roof", m2).unwrap();

    // max_items == 0 returns empty cleanly.
    assert!(store
        .suggest_prior_context(&[], None, 0)
        .unwrap()
        .is_empty());

    // Archiving excludes from Auto (suggest_prior_context), while unarchiving restores it.
    store.set_archived(&saved_2.id, true).unwrap();
    let auto_after_archive = store.suggest_prior_context(&[], None, 3).unwrap();
    assert_eq!(
        auto_after_archive
            .iter()
            .map(|i| i.source_id.as_str())
            .collect::<Vec<_>>(),
        vec![saved_1.id.as_str()]
    );
    store.set_archived(&saved_2.id, false).unwrap();
    let auto_after_unarchive = store.suggest_prior_context(&[], None, 3).unwrap();
    assert_eq!(
        auto_after_unarchive
            .iter()
            .map(|i| i.source_id.as_str())
            .collect::<Vec<_>>(),
        vec![saved_2.id.as_str(), saved_1.id.as_str()]
    );

    // Deleting a kept meeting removes it from both Auto and Choose saved meetings (HistorySource).
    store.delete(&saved_2.id).unwrap();
    let auto_after_delete = store.suggest_prior_context(&[], None, 3).unwrap();
    assert_eq!(
        auto_after_delete
            .iter()
            .map(|i| i.source_id.as_str())
            .collect::<Vec<_>>(),
        vec![saved_1.id.as_str()]
    );
    let mut source = HistorySource::read(&store).unwrap();
    assert_eq!(source.skipped, 1, "only the empty meeting is skipped");
    assert_eq!(
        source
            .summaries()
            .iter()
            .map(|s| s.source_id.as_str())
            .collect::<Vec<_>>(),
        vec![saved_1.id.as_str()]
    );
    // Fetching a deleted ID returns empty cleanly without error.
    assert!(source
        .fetch(std::slice::from_ref(&saved_2.id))
        .unwrap()
        .is_empty());
}

/// Prints how long a search over a full history takes. Run by hand:
/// `cargo test --release --lib search_over_a_full_history -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn search_over_a_full_history_is_measured() {
    let folder = Folder::new("search-measure");
    let store = folder.store();
    for meeting in 0..MAX_MEETINGS as u64 {
        let mut kept = content(1_000 + meeting, "Welcome to the fictional orchard call.");
        kept.sources = Sources::Both;
        kept.transcript = (0..600)
            .map(|line| Line {
                at_ms: line * 3_000,
                end_ms: None,
                label: Some(Label::Them),
                echo: false,
                marked: false,
                speaker_id: Some((line % 3) as u32),
                text: match line {
                    300 if meeting % 100 == 0 => "The brass ladder is behind the shed.".into(),
                    _ => format!(
                        "Fictional line {line}: the north gate opens after the harvest check at noon."
                    ),
                },
            })
            .collect();
        store.keep("Orchard planning", kept).unwrap();
    }
    let time = |name: &str, query: Option<&str>| {
        let mut runs: Vec<_> = (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                let found = store.list(query).meetings.len();
                (start.elapsed(), found)
            })
            .collect();
        runs.sort();
        println!("{name}: median {:?}, {} meetings", runs[2].0, runs[2].1);
    };
    time("no search", None);
    time("rare words", Some("brass ladder"));
    time("words in every meeting", Some("north harvest"));
    time("words in different fields", Some("orchard harvest ladder"));
    time("no match", Some("zeppelin"));
    let counting = std::time::Instant::now();
    store.list_commitments(None).unwrap();
    println!("commitments count alone: {:?}", counting.elapsed());
    std::thread::scope(|threads| {
        threads.spawn(|| store.list_commitments(None).unwrap());
        std::thread::sleep(std::time::Duration::from_millis(20));
        time_once(&store);
    });
    fn time_once(store: &Store) {
        let start = std::time::Instant::now();
        store.list(Some("brass ladder"));
        println!("a search typed during that count: {:?}", start.elapsed());
    }
}
