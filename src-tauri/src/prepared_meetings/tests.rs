//! Fictional meetings only; a temporary folder, never Application Support.
use super::*;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "talkqte-prepared-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }
    fn file(&self) -> PathBuf {
        self.0.join("prepared-meetings.json")
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const NOW: i64 = 1_796_000_000;

fn entry(notes: &str, focus: &[&str]) -> Entry {
    Entry {
        notes: notes.into(),
        focus: focus.iter().map(|s| s.to_string()).collect(),
        session_mode: None,
        end_epoch_s: NOW + 3_600,
        description: None,
    }
}

#[test]
fn keys_hide_ids_and_separate_occurrences() {
    let a = key("direct:[\"google\",\"acct\",\"cal\",\"evt\"]", 1_000);
    let b = key("direct:[\"google\",\"acct\",\"cal\",\"evt\"]", 2_000);
    assert_ne!(a, b, "each occurrence keeps its own notes");
    assert_eq!(a.len(), 64);
    assert!(!a.contains("evt") && !a.contains("acct"));
}

#[test]
fn notes_and_focus_round_trip_through_an_owner_only_file_without_ids_or_titles() {
    let folder = Folder::new();
    let k = key(
        "direct:[\"google\",\"acct-fictional\",\"primary\",\"evt-1\"]",
        NOW,
    );
    let store = Store::open(Some(folder.file()));
    store
        .put(
            &k,
            entry("Fictional: bring the rota.", &["Seed order"]),
            NOW,
        )
        .unwrap();
    let again = Store::open(Some(folder.file()));
    assert_eq!(
        again.get(&k, NOW).unwrap(),
        Some(entry("Fictional: bring the rota.", &["Seed order"]))
    );
    let text = fs::read_to_string(folder.file()).unwrap();
    assert!(!text.contains("acct-fictional") && !text.contains("evt-1"));
    assert!(!text.contains("description"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(folder.file()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert_eq!(
        again.markers(&[k.clone(), "other".into()], NOW).unwrap(),
        vec![
            Marker {
                notes: true,
                focus: true,
                session_mode: false,
            },
            Marker::default()
        ]
    );
    // Emptying a preparation removes it.
    again.put(&k, entry("  ", &[]), NOW).unwrap();
    assert_eq!(again.get(&k, NOW).unwrap(), None);
}

#[test]
fn entries_expire_thirty_days_after_the_meeting_and_are_capped() {
    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));
    store
        .put("old", entry("Fictional old note.", &[]), NOW)
        .unwrap();
    assert!(store.get("old", NOW + KEEP_AFTER_END_S).unwrap().is_some());
    assert!(store
        .get("old", NOW + 3_600 + KEEP_AFTER_END_S)
        .unwrap()
        .is_none());

    for i in 0..(MAX_ENTRIES + 5) {
        let mut e = entry("Fictional note.", &[]);
        e.end_epoch_s = NOW + i as i64;
        store.put(&format!("k{i}"), e, NOW).unwrap();
    }
    assert!(store.get("k0", NOW).unwrap().is_none(), "oldest goes first");
    assert!(store
        .get(&format!("k{}", MAX_ENTRIES + 4), NOW)
        .unwrap()
        .is_some());
}

#[test]
fn a_saved_session_drops_only_its_own_notes_and_keeps_focus_the_saved_meeting_lacks() {
    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));
    store
        .put("mine", entry("Fictional: the agenda.", &["Budget"]), NOW)
        .unwrap();
    store
        .put("other", entry("Fictional: another meeting.", &[]), NOW)
        .unwrap();
    store.started(7, "mine".into());
    // A different session being saved changes nothing.
    store
        .session_kept(8, "Fictional: the agenda.", &[], NOW)
        .unwrap();
    assert_eq!(
        store.get("mine", NOW).unwrap().unwrap().notes,
        "Fictional: the agenda."
    );
    store
        .session_kept(
            7,
            "Fictional: the agenda.\nMore from the meeting.",
            &[],
            NOW,
        )
        .unwrap();
    assert_eq!(
        store.get("mine", NOW).unwrap(),
        Some(entry("", &["Budget"]))
    );
    assert!(store.get("other", NOW).unwrap().is_some());

    // Without focus the whole entry goes.
    store
        .put("bare", entry("Fictional only notes.", &[]), NOW)
        .unwrap();
    store.started(9, "bare".into());
    store
        .session_kept(9, "Fictional only notes.", &[], NOW)
        .unwrap();
    assert_eq!(store.get("bare", NOW).unwrap(), None);
}

#[test]
fn clearing_removes_the_file_and_damage_reads_as_empty() {
    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));
    store.put("k", entry("Fictional.", &[]), NOW).unwrap();
    store.clear().unwrap();
    assert!(!folder.file().exists());
    assert_eq!(store.get("k", NOW).unwrap(), None);

    fs::create_dir_all(&folder.0).unwrap();
    fs::write(folder.file(), b"{not json").unwrap();
    assert_eq!(
        Store::open(Some(folder.file())).get("k", NOW).unwrap(),
        None
    );
    fs::write(folder.file(), br#"{"version": 2, "entries": {}}"#).unwrap();
    assert_eq!(
        Store::open(Some(folder.file())).get("k", NOW).unwrap(),
        None
    );
}

#[test]
fn notes_are_dropped_only_once_the_saved_meeting_holds_them() {
    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));
    store
        .put("k", entry("Fictional: ask about the rota.", &[]), NOW)
        .unwrap();
    store.started(3, "k".into());
    // The saved meeting does not hold them (they were deleted mid-meeting,
    // or nothing was saved yet): the preparation stays until it expires.
    store.session_kept(3, "", &[], NOW).unwrap();
    assert_eq!(
        store.get("k", NOW).unwrap().unwrap().notes,
        "Fictional: ask about the rota."
    );
    // The same session cannot drop them later by another route.
    store
        .session_kept(3, "Fictional: ask about the rota.", &[], NOW)
        .unwrap();
    assert!(store.get("k", NOW).unwrap().is_some());

    store.started(4, "k".into());
    store
        .session_kept(4, "Fictional: ask about the rota.\nAgreed.", &[], NOW)
        .unwrap();
    assert_eq!(store.get("k", NOW).unwrap(), None);
}

#[test]
fn focus_goes_once_the_saved_meeting_holds_every_line() {
    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));
    store.put("k", entry("", &["Budget", "Rota"]), NOW).unwrap();
    store.started(5, "k".into());
    // One line was removed during the meeting: the preparation keeps it.
    store.session_kept(5, "", &["Budget".into()], NOW).unwrap();
    assert_eq!(
        store.get("k", NOW).unwrap(),
        Some(entry("", &["Budget", "Rota"]))
    );
    store.started(6, "k".into());
    store
        .session_kept(6, "", &["Budget".into(), "Rota".into()], NOW)
        .unwrap();
    assert_eq!(store.get("k", NOW).unwrap(), None);
}

#[test]
fn session_mode_round_trips_omits_meeting_default_and_updates_markers() {
    use crate::cue_evaluator::SessionMode;

    let folder = Folder::new();
    let k = key(
        "direct:[\"google\",\"acct-fictional\",\"primary\",\"evt-interview\"]",
        NOW,
    );
    let store = Store::open(Some(folder.file()));

    let mut only_interview = entry("  ", &[]);
    only_interview.session_mode = Some(SessionMode::Interview);
    assert!(!only_interview.is_empty());
    store.put(&k, only_interview.clone(), NOW).unwrap();

    let reopened = Store::open(Some(folder.file()));
    assert_eq!(reopened.get(&k, NOW).unwrap(), Some(only_interview));
    assert_eq!(
        reopened
            .get(&k, NOW)
            .unwrap()
            .unwrap()
            .effective_session_mode(),
        SessionMode::Interview
    );
    let text = fs::read_to_string(folder.file()).unwrap();
    assert!(text.contains("\"sessionMode\":\"interview\""));
    assert_eq!(
        reopened.markers(&[k.clone(), "other".into()], NOW).unwrap(),
        vec![
            Marker {
                notes: false,
                focus: false,
                session_mode: true,
            },
            Marker::default(),
        ]
    );

    // Explicitly storing Meeting normalizes to None without creating an empty entry.
    let mut back_to_meeting = entry("", &[]);
    back_to_meeting.session_mode = Some(SessionMode::Meeting);
    assert!(back_to_meeting.is_empty());
    reopened.put(&k, back_to_meeting, NOW).unwrap();
    assert_eq!(reopened.get(&k, NOW).unwrap(), None);

    // Notes with Some(Meeting) drops the redundant default field.
    let mut notes_with_meeting = entry("Fictional agenda notes.", &[]);
    notes_with_meeting.session_mode = Some(SessionMode::Meeting);
    reopened.put(&k, notes_with_meeting, NOW).unwrap();
    let stored = reopened.get(&k, NOW).unwrap().unwrap();
    assert_eq!(stored.session_mode, None);
    let text = fs::read_to_string(folder.file()).unwrap();
    assert!(!text.contains("sessionMode"));
}

#[test]
fn older_entries_without_session_mode_deserialize_as_meeting_default() {
    use crate::cue_evaluator::SessionMode;

    let folder = Folder::new();
    fs::create_dir_all(&folder.0).unwrap();
    fs::write(
        folder.file(),
        format!(
            r#"{{"version":1,"entries":{{"legacy":{{"notes":"Fictional legacy note.","focus":["Topic"],"endEpochS":{}}}}}}}"#,
            NOW + 3_600
        ),
    )
    .unwrap();

    let store = Store::open(Some(folder.file()));
    let loaded = store.get("legacy", NOW).unwrap().unwrap();
    assert_eq!(loaded.notes, "Fictional legacy note.");
    assert_eq!(loaded.focus, vec!["Topic"]);
    assert_eq!(loaded.session_mode, None);
    assert_eq!(loaded.effective_session_mode(), SessionMode::Meeting);
    assert_eq!(
        store.markers(&["legacy".into()], NOW).unwrap(),
        vec![Marker {
            notes: true,
            focus: true,
            session_mode: false,
        }]
    );
}

#[test]
fn one_unreadable_entry_does_not_lose_the_other_meetings_preparation() {
    let folder = Folder::new();
    fs::create_dir_all(&folder.0).unwrap();
    let end = NOW + 3_600;
    // "panel" is a session type this build does not know, as a newer build
    // might write before the person goes back a version.
    fs::write(
        folder.file(),
        format!(
            r#"{{"version":1,"entries":{{
"orchard":{{"notes":"Fictional pruning plan.","focus":["Pears first"],"endEpochS":{end}}},
"panel":{{"notes":"Fictional panel prep.","sessionMode":"panel","endEpochS":{end}}},
"boathouse":{{"notes":"Fictional slipway list.","sessionMode":"interview","endEpochS":{end}}}
}}}}"#
        ),
    )
    .unwrap();

    let store = Store::open(Some(folder.file()));
    let orchard = store.get("orchard", NOW).unwrap().unwrap();
    assert_eq!(orchard.notes, "Fictional pruning plan.");
    assert_eq!(orchard.focus, vec!["Pears first"]);
    let boathouse = store.get("boathouse", NOW).unwrap().unwrap();
    assert_eq!(
        boathouse.session_mode,
        Some(crate::cue_evaluator::SessionMode::Interview)
    );
    assert_eq!(store.get("panel", NOW).unwrap(), None);

    // A later save keeps both readable meetings.
    store
        .put("gate", entry("Fictional sign wording.", &[]), NOW)
        .unwrap();
    let reopened = Store::open(Some(folder.file()));
    for key in ["orchard", "boathouse", "gate"] {
        assert!(reopened.get(key, NOW).unwrap().is_some(), "{key}");
    }
}

#[test]
fn session_kept_clears_prepared_session_mode_so_it_does_not_linger() {
    use crate::cue_evaluator::SessionMode;

    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));

    let mut only_interview = entry("", &[]);
    only_interview.session_mode = Some(SessionMode::Interview);
    store.put("interview-only", only_interview, NOW).unwrap();
    store.started(11, "interview-only".into());
    store.session_kept(11, "", &[], NOW).unwrap();
    assert_eq!(store.get("interview-only", NOW).unwrap(), None);

    let mut mixed = entry("Fictional note.", &["Budget"]);
    mixed.session_mode = Some(SessionMode::Interview);
    store.put("mixed", mixed, NOW).unwrap();
    store.started(12, "mixed".into());
    // Even if notes/focus were removed during the call, session_mode does not linger.
    store.session_kept(12, "", &[], NOW).unwrap();
    assert_eq!(
        store.get("mixed", NOW).unwrap(),
        Some(entry("Fictional note.", &["Budget"]))
    );
}

#[test]
fn notes_focus_and_session_mode_round_trip_per_event_and_occurrence() {
    use crate::cue_evaluator::SessionMode;

    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));

    let occ_1 = key(
        "direct:[\"google\",\"acct-fictional\",\"primary\",\"evt-series\"]",
        NOW,
    );
    let occ_2 = key(
        "direct:[\"google\",\"acct-fictional\",\"primary\",\"evt-series\"]",
        NOW + 86_400,
    );
    let interview_key = key(
        "direct:[\"google\",\"acct-fictional\",\"primary\",\"evt-candidate\"]",
        NOW + 7_200,
    );

    let mut e1 = entry("Fictional standup notes.", &["Launch checklist"]);
    e1.session_mode = Some(SessionMode::Meeting);
    let mut e2 = entry("Fictional next-day notes.", &["Q3 staffing", "Risk review"]);
    e2.session_mode = Some(SessionMode::Interview);
    let mut e3 = entry("Fictional candidate screen.", &["System design"]);
    e3.session_mode = Some(SessionMode::Interview);

    store.put(&occ_1, e1, NOW).unwrap();
    store.put(&occ_2, e2.clone(), NOW).unwrap();
    store.put(&interview_key, e3.clone(), NOW).unwrap();

    let reopened = Store::open(Some(folder.file()));
    let got_1 = reopened.get(&occ_1, NOW).unwrap().unwrap();
    assert_eq!(got_1.notes, "Fictional standup notes.");
    assert_eq!(got_1.focus, vec!["Launch checklist"]);
    assert_eq!(got_1.session_mode, None);
    assert_eq!(got_1.effective_session_mode(), SessionMode::Meeting);

    assert_eq!(reopened.get(&occ_2, NOW).unwrap(), Some(e2));
    assert_eq!(reopened.get(&interview_key, NOW).unwrap(), Some(e3));
    assert_eq!(
        reopened
            .markers(&[occ_1, occ_2, interview_key], NOW)
            .unwrap(),
        vec![
            Marker {
                notes: true,
                focus: true,
                session_mode: false,
            },
            Marker {
                notes: true,
                focus: true,
                session_mode: true,
            },
            Marker {
                notes: true,
                focus: true,
                session_mode: true,
            },
        ]
    );
}

#[test]
fn expiry_prunes_only_stale_entries_on_disk_and_ignores_already_expired_writes() {
    use crate::cue_evaluator::SessionMode;

    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));

    let mut stale = entry("Fictional stale note.", &["Old topic"]);
    stale.end_epoch_s = NOW + 100;
    stale.session_mode = Some(SessionMode::Interview);

    let mut active = entry("Fictional active note.", &["Current topic"]);
    active.end_epoch_s = NOW + 10_000;
    active.session_mode = Some(SessionMode::Interview);

    store.put("stale", stale, NOW).unwrap();
    store.put("active", active.clone(), NOW).unwrap();

    // Advance past stale's 30-day expiry while active is still within window.
    let after_stale = NOW + 100 + KEEP_AFTER_END_S;
    assert_eq!(store.get("stale", after_stale).unwrap(), None);
    assert_eq!(
        store.get("active", after_stale).unwrap(),
        Some(active.clone())
    );

    // Pruning must have persisted to disk without wiping the active entry.
    let reopened = Store::open(Some(folder.file()));
    assert_eq!(reopened.get("stale", after_stale).unwrap(), None);
    assert_eq!(reopened.get("active", after_stale).unwrap(), Some(active));
    let raw = fs::read_to_string(folder.file()).unwrap();
    assert!(!raw.contains("Fictional stale note."));
    assert!(raw.contains("Fictional active note."));

    // Writing an already-expired entry does not persist it to disk.
    let mut already_expired = entry("Fictional expired write.", &["Past"]);
    already_expired.end_epoch_s = after_stale - KEEP_AFTER_END_S;
    reopened
        .put("expired-write", already_expired, after_stale)
        .unwrap();
    assert_eq!(reopened.get("expired-write", after_stale).unwrap(), None);
    let raw = fs::read_to_string(folder.file()).unwrap();
    assert!(!raw.contains("Fictional expired write."));
}

#[test]
fn corrupted_truncated_and_oversized_files_degrade_safely_and_recover_on_next_save() {
    let cases: &[(&str, &[u8])] = &[
        ("empty", b""),
        (
            "truncated-json",
            br#"{"version":1,"entries":{"k":{"notes":"Fic"#,
        ),
        ("wrong-root-array", b"[]"),
        ("wrong-root-null", b"null"),
        (
            "wrong-field-types",
            br#"{"version":1,"entries":{"k":{"notes":42,"focus":"bad","endEpochS":"nope"}}}"#,
        ),
        ("future-version", br#"{"version":99,"entries":{}}"#),
    ];

    for (label, bytes) in cases {
        let folder = Folder::new();
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.file(), bytes).unwrap();
        let store = Store::open(Some(folder.file()));
        assert_eq!(store.get("k", NOW).unwrap(), None, "{label}");
        assert_eq!(
            store.markers(&["k".into()], NOW).unwrap(),
            vec![Marker::default()],
            "{label}"
        );

        // Next save atomically replaces the damaged file and persists cleanly.
        let fresh = entry("Fictional recovered note.", &["Recovered"]);
        store.put("k", fresh.clone(), NOW).unwrap();
        let reopened = Store::open(Some(folder.file()));
        assert_eq!(reopened.get("k", NOW).unwrap(), Some(fresh), "{label}");
    }

    // Oversized file (> MAX_FILE_BYTES) also reads as empty without panicking.
    let folder = Folder::new();
    fs::create_dir_all(&folder.0).unwrap();
    let file = fs::File::create(folder.file()).unwrap();
    file.set_len(MAX_FILE_BYTES + 1).unwrap();
    drop(file);
    let store = Store::open(Some(folder.file()));
    assert_eq!(store.get("k", NOW).unwrap(), None);
    let fresh = entry("Fictional after oversized.", &[]);
    store.put("k", fresh.clone(), NOW).unwrap();
    assert_eq!(
        Store::open(Some(folder.file())).get("k", NOW).unwrap(),
        Some(fresh)
    );
}

#[test]
fn session_kept_removes_fully_consumed_entry_from_disk_without_touching_siblings() {
    use crate::cue_evaluator::SessionMode;

    let folder = Folder::new();
    let store = Store::open(Some(folder.file()));

    let mut consumed = entry("Fictional full agenda.", &["Budget", "Rota"]);
    consumed.session_mode = Some(SessionMode::Interview);
    let mut sibling = entry("Fictional sibling agenda.", &["Timeline"]);
    sibling.session_mode = Some(SessionMode::Interview);

    store.put("consumed", consumed, NOW).unwrap();
    store.put("sibling", sibling.clone(), NOW).unwrap();
    store.started(21, "consumed".into());

    store
        .session_kept(
            21,
            "Fictional full agenda.\nFollow-up notes.",
            &["Budget".into(), "Rota".into(), "Extra".into()],
            NOW,
        )
        .unwrap();

    // Fresh reopen from disk confirms consumed entry is gone and sibling survives.
    let reopened = Store::open(Some(folder.file()));
    assert_eq!(reopened.get("consumed", NOW).unwrap(), None);
    assert_eq!(reopened.get("sibling", NOW).unwrap(), Some(sibling));
    let raw = fs::read_to_string(folder.file()).unwrap();
    assert!(!raw.contains("Fictional full agenda."));
    assert!(raw.contains("Fictional sibling agenda."));
}
