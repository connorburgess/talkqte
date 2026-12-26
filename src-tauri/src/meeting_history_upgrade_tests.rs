//! Upgrade fixtures: kept meetings in the shapes earlier releases wrote,
//! read by this build. Each fixture is fictional and written by hand from
//! the serializer at the named commit; none comes from a real data folder.
//!
//! Format version 1 has only grown optional fields, so every earlier shape
//! must still list, open, export and survive a later write of a different
//! meeting byte for byte. Change a fixture only with a migration.

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "talkqte-upgrade-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn root(&self) -> PathBuf {
        self.0.join(DIR)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root().join(relative);
        owner_only_dir(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn bytes(&self, relative: &str) -> Vec<u8> {
        fs::read(self.root().join(relative)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 24 November (c9916474): the first kept meeting. Microphone only, no
/// speaker ids, no line ends, no folder, archive, focus or notes flags.
const NOV_24: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1";
const NOV_24_MEETING: &str = r###"{
  "version": 1,
  "id": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1",
  "title": "Allotment rota",
  "revision": 1,
  "startedAtMs": 1795000000000,
  "durationMs": 600000,
  "sources": "microphone",
  "transcribedBy": "Deepgram",
  "transcript": [
    { "atMs": 4000, "text": "The shed key moves to plot nine." },
    { "atMs": 9000, "text": "Who waters on Thursday?" }
  ],
  "notes": "Ask about the hose.",
  "cues": [
    { "atMs": 9500, "kind": "Owner", "question": "Who takes Thursday?", "evidence": "Who waters on Thursday?" }
  ],
  "meetingNotes": "## Actions\n\n- Move the shed key to plot nine."
}
"###;

/// 29 November (627ece1d, e5b051a6, edb19658, 80e02e9d): an application
/// session with named remote speakers, cue outcome counts whose last issue
/// is the since-retired spend limit, and edited, regenerated meeting notes.
const NOV_29: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb2";
const NOV_29_MEETING: &str = r###"{
  "version": 1,
  "id": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb2",
  "title": "Boathouse repairs",
  "revision": 3,
  "folder": "Boathouse",
  "cueOutcomes": {
    "registered": true,
    "dispatched": 4,
    "pending": 0,
    "quiet": 2,
    "shown": 1,
    "resolved": 0,
    "withdrawn": 0,
    "suppressed": 0,
    "stale": 0,
    "cancelled": 0,
    "errors": 1,
    "blocked": 0,
    "lastIssue": "spendLimit"
  },
  "startedAtMs": 1795100000000,
  "durationMs": 1200000,
  "sources": "application",
  "application": "Fictional Call",
  "transcribedBy": "Deepgram",
  "transcript": [
    { "atMs": 2000, "speakerId": 1, "text": "The slipway needs new boards." },
    { "atMs": 6000, "speakerId": 2, "text": "I can order them by Friday." }
  ],
  "speakerNames": { "1": "Rowan", "2": "Ines" },
  "notes": "",
  "cues": [],
  "meetingNotes": "## Actions\n\n- Ines orders boards.",
  "meetingNotesEdit": "## Actions\n\n- Ines orders boards by Friday.",
  "meetingNotesOriginalRetained": true,
  "meetingNotesGeneration": {
    "provider": "Anthropic",
    "model": "claude-sonnet-5-5",
    "sourceRevision": 2,
    "checkedMarkdown": "## Actions\n\n- Ines orders boards.",
    "personEdited": true
  }
}
"###;

/// 1 December (79566994, 7674bae6, 3d403d3f): both sources, a resumed
/// meeting with a gap, ended automatically, focus lines and line ends.
const DEC_1: &str = "ccccccccccccccccccccccccccccccc3";
const DEC_1_MEETING: &str = r###"{
  "version": 1,
  "id": "ccccccccccccccccccccccccccccccc3",
  "title": "Orchard planning",
  "revision": 2,
  "archived": true,
  "startedAtMs": 1795200000000,
  "durationMs": 900000,
  "sources": "both",
  "application": "Fictional Call",
  "transcribedBy": "Deepgram",
  "transcript": [
    { "atMs": 1000, "endMs": 2500, "label": "you", "text": "Can we plant in March?" },
    { "atMs": 3000, "endMs": 4200, "label": "them", "speakerId": 0, "text": "March works if it stays dry." },
    { "atMs": 3100, "label": "you", "echo": true, "text": "March works if it stays dry." }
  ],
  "notes": "Pears first.",
  "focus": ["Agree the planting month"],
  "cues": [
    { "atMs": 5000, "kind": "Timing", "question": "Which week in March?" }
  ],
  "endedAutomatically": "The call ended.",
  "microphone": { "backend": "voiceProcessingIO" },
  "gaps": [ { "atMs": 600000, "untilMs": 660000, "reason": "The app was restarted." } ]
}
"###;

/// 6 December (717dc0d3, 0fb0feac, 9791c0d8): per-session cue outcome
/// evidence before quiet reasons existed, a speaker merge and a saved live
/// list.
const DEC_6: &str = "ddddddddddddddddddddddddddddddd4";
const DEC_6_MEETING: &str = r###"{
  "version": 1,
  "id": "ddddddddddddddddddddddddddddddd4",
  "title": "Gate sign",
  "revision": 1,
  "cueOutcomeHistory": {
    "version": 1,
    "parts": [
      {
        "partId": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeee5",
        "snapshotRevision": 3,
        "offsetMs": 0,
        "observedForMs": 300000,
        "state": "finalized",
        "processorKind": "anthropicApi",
        "outcomes": {
          "registered": true,
          "dispatched": 2,
          "pending": 0,
          "quiet": 1,
          "shown": 1,
          "resolved": 0,
          "withdrawn": 0,
          "suppressed": 0,
          "stale": 0,
          "cancelled": 0,
          "errors": 0,
          "blocked": 0,
          "lastIssue": null
        }
      }
    ]
  },
  "startedAtMs": 1795300000000,
  "durationMs": 300000,
  "sources": "both",
  "transcribedBy": "Deepgram",
  "transcript": [
    { "atMs": 1000, "label": "you", "text": "The sign should face the lane." },
    { "atMs": 2000, "label": "them", "speakerId": 1, "text": "Agreed, facing the lane." },
    { "atMs": 3000, "label": "them", "speakerId": 2, "text": "I will paint it on Saturday." }
  ],
  "speakerNames": { "1": "Tomas" },
  "speakerMerges": { "2": 1 },
  "notes": "",
  "cues": [],
  "liveList": [
    { "section": "decision", "text": "The sign faces the lane", "state": "open", "atMs": 2000, "sourcesAtMs": [2000] },
    { "section": "action", "text": "Paint the sign", "owner": "Tomas", "due": "Saturday", "state": "open", "atMs": 3000 }
  ]
}
"###;

/// The index as of 26 November (fa64aeb9, ca45da3f): folders and manual
/// order, but no `hasNotes` (added later and derived from contents).
const INDEX_FILE: &str = r###"{
  "version": 1,
  "meetings": [
    { "id": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1", "title": "Allotment rota", "revision": 1, "startedAtMs": 1795000000000, "durationMs": 600000, "sources": "microphone", "hasMeetingNotes": true },
    { "id": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb2", "title": "Boathouse repairs", "revision": 3, "startedAtMs": 1795100000000, "durationMs": 1200000, "sources": "application", "hasMeetingNotes": true, "folder": "Boathouse" },
    { "id": "ccccccccccccccccccccccccccccccc3", "title": "Orchard planning", "revision": 2, "startedAtMs": 1795200000000, "durationMs": 900000, "sources": "both", "archived": true },
    { "id": "ddddddddddddddddddddddddddddddd4", "title": "Gate sign", "revision": 1, "startedAtMs": 1795300000000, "durationMs": 300000, "sources": "both" }
  ],
  "order": ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1"],
  "folders": ["Boathouse"]
}
"###;

fn meeting_file(id: &str) -> String {
    format!("{id}/{MEETING}")
}

fn mixed_history() -> Folder {
    let folder = Folder::new("mixed");
    folder.write(INDEX, INDEX_FILE);
    for (id, text) in [
        (NOV_24, NOV_24_MEETING),
        (NOV_29, NOV_29_MEETING),
        (DEC_1, DEC_1_MEETING),
        (DEC_6, DEC_6_MEETING),
    ] {
        folder.write(&meeting_file(id), text);
    }
    folder
}

#[test]
fn meetings_kept_by_each_earlier_release_are_all_listed_and_none_is_unreadable() {
    let folder = mixed_history();
    let store = Store::open(Some(folder.root()), false);
    let listing = store.list(None);
    assert_eq!(listing.availability, Availability::On);
    assert_eq!(listing.unreadable, 0);
    assert_eq!(listing.folders, vec!["Boathouse".to_string()]);
    let ids: Vec<&str> = listing.meetings.iter().map(|m| m.id.as_str()).collect();
    // The manually ordered meeting first, then newest first.
    assert_eq!(ids, vec![NOV_24, DEC_6, DEC_1, NOV_29]);
    let by_id = |id: &str| listing.meetings.iter().find(|m| m.id == id).unwrap();
    assert!(
        by_id(NOV_24).has_notes,
        "derived from the notes, not the index"
    );
    assert!(by_id(NOV_29).has_meeting_notes);
    assert_eq!(by_id(NOV_29).folder.as_deref(), Some("Boathouse"));
    assert!(by_id(DEC_1).archived);
    assert!(by_id(DEC_1).has_notes);
    assert!(!by_id(DEC_6).has_notes);
    // Search reaches every era's text.
    for (word, id) in [
        ("hose", NOV_24),
        ("slipway", NOV_29),
        ("pears", DEC_1),
        ("saturday", DEC_6),
    ] {
        let found = store.list(Some(word)).meetings;
        assert_eq!(found.len(), 1, "{word}");
        assert_eq!(found[0].id, id, "{word}");
    }
}

#[test]
fn each_earlier_meeting_opens_with_its_content_and_documented_defaults() {
    let folder = mixed_history();
    let store = Store::open(Some(folder.root()), false);

    let first = store.open_meeting(NOV_24).unwrap();
    assert_eq!(first.revision, 1);
    assert!(first.folder.is_none() && !first.archived);
    assert_eq!(first.content.transcript.len(), 2);
    assert!(first
        .content
        .transcript
        .iter()
        .all(|line| line.end_ms.is_none() && line.label.is_none() && line.speaker_id.is_none()));
    assert_eq!(first.content.cues[0].evidence, "Who waters on Thursday?");
    assert!(first.content.focus.is_empty() && first.content.gaps.is_empty());
    assert!(first.content.live_list.is_none());
    assert_eq!(
        first.content.effective_meeting_notes(),
        Some("## Actions\n\n- Move the shed key to plot nine.")
    );

    let second = store.open_meeting(NOV_29).unwrap();
    let outcomes = second.content.cue_outcomes.as_ref().unwrap();
    assert_eq!(outcomes.dispatched, 4);
    assert!(
        outcomes.quiet_reasons.is_empty(),
        "added later, empty by default"
    );
    assert_eq!(
        serde_json::to_value(outcomes.last_issue).unwrap(),
        Value::from("spendLimit"),
        "a retired issue still reads"
    );
    assert_eq!(
        second.content.speaker_names.get(&2).map(String::as_str),
        Some("Ines")
    );
    assert_eq!(
        second.content.effective_meeting_notes(),
        Some("## Actions\n\n- Ines orders boards by Friday."),
        "the person's edit wins over the generated notes"
    );
    assert!(
        second
            .content
            .meeting_notes_generation
            .as_ref()
            .unwrap()
            .person_edited
    );

    let third = store.open_meeting(DEC_1).unwrap();
    assert!(third.archived);
    assert_eq!(
        third.content.focus,
        vec!["Agree the planting month".to_string()]
    );
    assert_eq!(third.content.transcript[0].end_ms, Some(2_500));
    assert!(third.content.transcript[2].echo);
    assert_eq!(third.content.gaps.len(), 1);
    assert_eq!(
        third.content.ended_automatically.as_deref(),
        Some("The call ended.")
    );
    assert_eq!(
        third.content.cues[0].evidence, "",
        "a cue without evidence reads as empty evidence"
    );

    let fourth = store.open_meeting(DEC_6).unwrap();
    let history = fourth.content.cue_outcome_history.as_ref().unwrap();
    assert!(
        history.unavailable.is_none(),
        "readable, not marked unknown"
    );
    assert_eq!(history.parts.len(), 1);
    assert!(history.parts[0].outcomes.quiet_reasons.is_empty());
    assert_eq!(fourth.content.speaker_merges.get(&2), Some(&1));
    let list = fourth.content.live_list.as_ref().unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0].owner.is_none() && list[1].sources_at_ms.is_empty());
    assert_eq!(list[1].owner.as_deref(), Some("Tomas"));

    // Every era exports without losing what it kept.
    let markdown = [&first, &second, &third, &fourth].map(|meeting| meeting.markdown());
    assert!(markdown[0].contains("The shed key moves to plot nine."));
    assert!(markdown[1].contains("Ines orders boards by Friday."));
    assert!(markdown[1].contains("Rowan"));
    assert!(markdown[2].contains("Agree the planting month"));
    assert!(markdown[3].contains("I will paint it on Saturday."));
}

#[test]
fn a_change_to_one_earlier_meeting_rewrites_only_it_and_keeps_its_content() {
    let folder = mixed_history();
    let store = Store::open(Some(folder.root()), false);
    let before = store.open_meeting(NOV_24).unwrap();
    let moved = store.open_meeting(DEC_6).unwrap();
    let untouched: Vec<(&str, Vec<u8>)> = [NOV_29, DEC_1]
        .into_iter()
        .map(|id| (id, folder.bytes(&meeting_file(id))))
        .collect();

    store.rename(NOV_24, "Allotment rota, spring").unwrap();
    store.set_folder(DEC_6, Some("Boathouse")).unwrap();
    let added = store
        .keep(
            "Compost delivery",
            Content {
                recording_ids: Vec::new(),
                transcript_cut: None,
                cue_outcomes: None,
                cue_outcome_history: None,
                started_at_ms: 1_795_400_000_000,
                duration_ms: 60_000,
                sources: Sources::Microphone,
                application: None,
                transcribed_by: None,
                transcript: vec![Line {
                    at_ms: 1_000,
                    end_ms: None,
                    label: None,
                    echo: false,
                    marked: false,
                    speaker_id: None,
                    text: "The compost arrives on Monday.".into(),
                }],
                speaker_names: BTreeMap::new(),
                speaker_merges: BTreeMap::new(),
                notes: String::new(),
                focus: vec![],
                cues: vec![],
                meeting_notes: None,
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
            },
        )
        .unwrap();

    // Meetings nobody changed are left exactly as their release wrote them.
    for (id, bytes) in &untouched {
        assert!(
            &folder.bytes(&meeting_file(id)) == bytes,
            "{id} was rewritten"
        );
    }
    let after = store.open_meeting(NOV_24).unwrap();
    assert_eq!(after.title, "Allotment rota, spring");
    assert_eq!(after.revision, before.revision + 1);
    assert_eq!(after.content, before.content, "nothing dropped on rewrite");

    let listing = store.list(None);
    assert_eq!(listing.unreadable, 0);
    assert_eq!(listing.meetings.len(), 5);
    assert!(listing.meetings.iter().any(|m| m.id == added.id));
    let refiled = store.open_meeting(DEC_6).unwrap();
    assert_eq!(refiled.folder.as_deref(), Some("Boathouse"));
    assert_eq!(refiled.content, moved.content, "nothing dropped on rewrite");
    // The index now carries what this release writes for every entry.
    let index: Value = serde_json::from_slice(&folder.bytes(INDEX)).unwrap();
    assert!(index["meetings"]
        .as_array()
        .unwrap()
        .iter()
        .all(|entry| entry.get("hasNotes").is_some()));
}

/// 1 December (79566994): crash recovery before local audio recording
/// added `recording`.
#[test]
fn a_crash_recovery_file_from_before_local_recording_is_still_recovered() {
    let folder = Folder::new("recovery");
    folder.write(INDEX, INDEX_FILE);
    folder.write(&meeting_file(NOV_24), NOV_24_MEETING);
    folder.write(
        RECOVERY,
        r###"{
  "version": 1,
  "title": "Allotment rota",
  "keptId": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1",
  "content": {
    "startedAtMs": 1795000000000,
    "durationMs": 720000,
    "sources": "microphone",
    "transcript": [
      { "atMs": 4000, "text": "The shed key moves to plot nine." },
      { "atMs": 650000, "text": "And the hose goes back in the shed." }
    ],
    "notes": "Ask about the hose.",
    "cues": [],
    "gaps": [ { "atMs": 600000, "untilMs": 640000 } ]
  }
}
"###,
    );
    let store = Store::open(Some(folder.root()), false);
    let recovery = store.read_recovery().expect("recovered");
    assert_eq!(recovery.kept_id.as_deref(), Some(NOV_24));
    assert_eq!(recovery.title.as_deref(), Some("Allotment rota"));
    assert!(recovery.recording.is_none());
    assert_eq!(recovery.content.transcript.len(), 2);
    assert_eq!(recovery.content.gaps[0].reason, None);
    // Reading it does not touch the kept meeting it continues.
    assert_eq!(
        folder.bytes(&meeting_file(NOV_24)),
        NOV_24_MEETING.as_bytes()
    );
    assert_eq!(store.list(None).meetings.len(), 1);
}

#[test]
fn older_index_without_series_reads_empty_and_newer_series_version_is_refused() {
    let folder = mixed_history();
    let nov24_bytes = folder.bytes(&meeting_file(NOV_24));
    let nov29_bytes = folder.bytes(&meeting_file(NOV_29));

    let store = Store::open(Some(folder.root()), false);
    // Older index without `series` or `seriesVersion` reads cleanly as empty.
    let initial = store.list_series().unwrap();
    assert_eq!(initial.availability, Availability::On);
    assert!(initial.series.is_empty());

    // Linking two earlier-release meetings preserves their meeting.json files byte for byte.
    let created = store
        .create_series(
            "Allotment and boathouse",
            &[
                MeetingRef {
                    id: NOV_24.into(),
                    revision: 1,
                },
                MeetingRef {
                    id: NOV_29.into(),
                    revision: 3,
                },
            ],
        )
        .unwrap();
    assert_eq!(folder.bytes(&meeting_file(NOV_24)), nov24_bytes);
    assert_eq!(folder.bytes(&meeting_file(NOV_29)), nov29_bytes);

    let view = store.read_series_loose_ends(&created.id).unwrap();
    assert_eq!(view.meetings.len(), 2);
    // NOV_29 is newer (1795100000000 > 1795000000000) and uses its edited meeting notes.
    assert_eq!(view.meetings[0].meeting_id, NOV_29);
    assert_eq!(
        view.meetings[0].items[0].text,
        "Ines orders boards by Friday."
    );
    assert_eq!(view.meetings[1].meeting_id, NOV_24);
    assert_eq!(
        view.meetings[1].items[0].text,
        "Move the shed key to plot nine."
    );

    // Downgrade protection: a higher seriesVersion is treated as newer and never overwritten.
    let newer_index = r###"{
  "version": 1,
  "seriesVersion": 2,
  "meetings": [
    { "id": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1", "title": "Allotment rota", "revision": 1, "startedAtMs": 1795000000000, "durationMs": 600000, "sources": "microphone", "hasMeetingNotes": true }
  ],
  "series": []
}
"###;
    let downgrade_folder = Folder::new("series-downgrade");
    downgrade_folder.write(INDEX, newer_index);
    downgrade_folder.write(&meeting_file(NOV_24), NOV_24_MEETING);
    let downgrade_store = Store::open(Some(downgrade_folder.root()), false);
    assert_eq!(downgrade_store.list(None).availability, Availability::Newer);
    assert_eq!(downgrade_store.list_series(), Err(Error::Newer));
    assert_eq!(downgrade_folder.bytes(INDEX), newer_index.as_bytes());
}

#[test]
fn earlier_meetings_without_commitments_read_cleanly_with_empty_commitments() {
    let folder = mixed_history();
    let original_bytes: Vec<(&str, Vec<u8>)> = [NOV_24, NOV_29, DEC_1, DEC_6]
        .into_iter()
        .map(|id| (id, folder.bytes(&meeting_file(id))))
        .collect();
    let store = Store::open(Some(folder.root()), false);

    for id in [NOV_24, NOV_29, DEC_1, DEC_6] {
        let meeting = store.open_meeting(id).unwrap();
        assert_eq!(meeting.content.notes_revision, None);
        assert_eq!(meeting.content.effective_notes_revision(), 1);
        assert!(meeting.content.commitments.is_empty());
    }

    let listing = store.list_commitments(None).unwrap();
    assert_eq!(listing.availability, Availability::On);
    assert!(listing.commitments.is_empty());
    assert!(listing.owners.is_empty());

    // Reading commitments does not alter earlier meeting files on disk.
    for (id, bytes) in original_bytes {
        assert_eq!(folder.bytes(&meeting_file(id)), bytes, "{id}");
    }
}
