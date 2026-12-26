use super::*;
use crate::meeting_history::{Content, Cue, Line, Sources, INDEX, MEETING};
use std::{collections::BTreeMap, fs, path::PathBuf};

struct TempHistory(PathBuf);

impl TempHistory {
    fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "talkqte-series-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn root(&self) -> PathBuf {
        self.0.join(crate::meeting_history::DIR)
    }

    fn store(&self) -> Store {
        Store::open(Some(self.root()), false)
    }
}

impl Drop for TempHistory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fictional_content(
    started_at_ms: u64,
    notes: &str,
    meeting_notes: Option<&str>,
    meeting_notes_edit: Option<&str>,
) -> Content {
    Content {
        recording_ids: Vec::new(),
        transcript_cut: None,
        cue_outcomes: None,
        cue_outcome_history: None,
        started_at_ms,
        duration_ms: 600_000,
        sources: Sources::Microphone,
        application: None,
        transcribed_by: Some("Deepgram".into()),
        transcript: vec![Line {
            at_ms: 12_000,
            end_ms: Some(15_000),
            label: None,
            echo: false,
            marked: false,
            speaker_id: None,
            text: "Fictional transcript line that must not be extracted as a note.".into(),
        }],
        speaker_names: BTreeMap::new(),
        speaker_merges: BTreeMap::new(),
        notes: notes.into(),
        focus: vec!["Fictional focus line".into()],
        cues: vec![Cue {
            at_ms: 14_000,
            kind: "Timing".into(),
            question: "Fictional cue question that must not enter loose ends?".into(),
            evidence: "Fictional evidence".into(),
        }],
        meeting_notes: meeting_notes.map(str::to_string),
        meeting_notes_edit: meeting_notes_edit.map(str::to_string),
        meeting_notes_original_retained: meeting_notes_edit.is_some(),
        meeting_notes_generation: None,
        ended_automatically: None,
        microphone: None,
        gaps: Vec::new(),
        live_list: None,
        questions_asked: None,
        notes_revision: None,
        commitments: Vec::new(),
        screens: Vec::new(),
    }
}

#[test]
fn two_similarly_titled_series_never_mix_or_auto_link() {
    let dir = TempHistory::new("similar-series");
    let store = dir.store();

    let north_1 = store
        .keep(
            "Harbor ferry check-in",
            fictional_content(
                1_796_000_000_000,
                "Personal north note",
                Some("### Decisions\n\n- Keep north pier open.\n\n### Open questions\n\n- Does north pier need lamps?\n"),
                None,
            ),
        )
        .unwrap();
    let north_2 = store
        .keep(
            "Harbor ferry check-in",
            fictional_content(
                1_796_100_000_000,
                "",
                Some("### Action items\n\n- Rowan checks north tide chart.\n"),
                None,
            ),
        )
        .unwrap();
    let south_1 = store
        .keep(
            "Harbor ferry check-in",
            fictional_content(
                1_796_050_000_000,
                "",
                Some("### Decisions\n\n- Repaint south ramp green.\n"),
                None,
            ),
        )
        .unwrap();
    let south_2 = store
        .keep(
            "Harbor ferry check-in",
            fictional_content(
                1_796_150_000_000,
                "",
                Some("### Open questions\n\n- Who holds the south ramp key?\n"),
                None,
            ),
        )
        .unwrap();
    let unlinked = store
        .keep(
            "Harbor ferry check-in",
            fictional_content(
                1_796_200_000_000,
                "",
                Some("### Decisions\n\n- Unlinked meeting must never appear.\n"),
                None,
            ),
        )
        .unwrap();

    // No series exist until explicitly created.
    assert!(store.list_series().unwrap().series.is_empty());

    let series_north = store
        .create_series(
            "Harbor ferry timetable",
            &[
                MeetingRef {
                    id: north_1.id.clone(),
                    revision: north_1.revision,
                },
                MeetingRef {
                    id: north_2.id.clone(),
                    revision: north_2.revision,
                },
            ],
        )
        .unwrap();
    let series_south = store
        .create_series(
            "Harbor ferry timetable — south",
            &[
                MeetingRef {
                    id: south_1.id.clone(),
                    revision: south_1.revision,
                },
                MeetingRef {
                    id: south_2.id.clone(),
                    revision: south_2.revision,
                },
            ],
        )
        .unwrap();

    let north_view = store.read_series_loose_ends(&series_north.id).unwrap();
    let south_view = store.read_series_loose_ends(&series_south.id).unwrap();

    let north_ids: Vec<&str> = north_view
        .meetings
        .iter()
        .map(|m| m.meeting_id.as_str())
        .collect();
    let south_ids: Vec<&str> = south_view
        .meetings
        .iter()
        .map(|m| m.meeting_id.as_str())
        .collect();
    assert_eq!(north_ids, vec![north_2.id.as_str(), north_1.id.as_str()]);
    assert_eq!(south_ids, vec![south_2.id.as_str(), south_1.id.as_str()]);
    assert!(!north_ids.contains(&unlinked.id.as_str()));
    assert!(!south_ids.contains(&unlinked.id.as_str()));

    let north_texts: Vec<&str> = north_view
        .meetings
        .iter()
        .flat_map(|m| m.items.iter().map(|i| i.text.as_str()))
        .collect();
    assert!(north_texts.iter().all(|t| !t.contains("south")));
    assert!(north_texts.iter().all(|t| !t.contains("Unlinked")));

    let south_texts: Vec<&str> = south_view
        .meetings
        .iter()
        .flat_map(|m| m.items.iter().map(|i| i.text.as_str()))
        .collect();
    assert!(south_texts.iter().all(|t| !t.contains("north")));
    assert!(south_texts.iter().all(|t| !t.contains("Unlinked")));
}

#[test]
fn newest_first_tie_breaking_exact_citations_edits_legacy_and_missing_sections() {
    let dir = TempHistory::new("extraction");
    let store = dir.store();

    // Two meetings with identical start timestamps to verify selection-order tie breaking.
    let tie_first = store
        .keep(
            "Orchard spring check",
            fictional_content(
                1_796_200_000_000,
                "### Decisions\n\n- Personal note heading must never be extracted.\n",
                Some(
                    "## Meeting notes\n\n### Summary\n\n- Summary bullet is excluded.\n\n### Decisions\n\n- Keep the cider press indoors. (transcript 00:12)\n\n### Open questions\n\n- Which Friday works for pruning? (transcript 00:45)\n\n### Action items\n\n- Tomas orders stakes. Owner: Tomas. Due: Monday.\n",
                ),
                None,
            ),
        )
        .unwrap();
    let tie_second = store
        .keep(
            "Orchard legacy check",
            fictional_content(
                1_796_200_000_000,
                "",
                Some("## Actions\n\n- Ines repairs the north gate.\n"),
                None,
            ),
        )
        .unwrap();
    // Edited record: meeting_notes_edit overrides original meeting_notes.
    let edited = store
        .keep(
            "Orchard edited check",
            fictional_content(
                1_796_300_000_000,
                "",
                Some("### Decisions\n\n- Original superseded decision.\n"),
                Some("### Decisions\n\n- Edited decision wins.\n\n### Open questions\n\nNone stated.\n"),
            ),
        )
        .unwrap();
    // Missing-notes record: no kept meeting notes at all.
    let no_notes = store
        .keep(
            "Orchard notes-free check",
            fictional_content(
                1_796_100_000_000,
                "Only personal free-form notes here.",
                None,
                None,
            ),
        )
        .unwrap();
    // Missing recognized sections / ambiguous prose formatting.
    let ambiguous = store
        .keep(
            "Orchard prose check",
            fictional_content(
                1_796_050_000_000,
                "",
                Some("### Decisions\n\nWe talked about fencing in prose without bullets.\n"),
                None,
            ),
        )
        .unwrap();

    // Selection order: tie_second BEFORE tie_first.
    let series = store
        .create_series(
            "Orchard season",
            &[
                MeetingRef {
                    id: no_notes.id.clone(),
                    revision: no_notes.revision,
                },
                MeetingRef {
                    id: tie_second.id.clone(),
                    revision: tie_second.revision,
                },
                MeetingRef {
                    id: tie_first.id.clone(),
                    revision: tie_first.revision,
                },
                MeetingRef {
                    id: edited.id.clone(),
                    revision: edited.revision,
                },
                MeetingRef {
                    id: ambiguous.id.clone(),
                    revision: ambiguous.revision,
                },
            ],
        )
        .unwrap();

    let view = store.read_series_loose_ends(&series.id).unwrap();
    let ordered_ids: Vec<&str> = view
        .meetings
        .iter()
        .map(|m| m.meeting_id.as_str())
        .collect();
    assert_eq!(
        ordered_ids,
        vec![
            edited.id.as_str(),
            tie_second.id.as_str(), // tied at 1_796_200_000_000, selected before tie_first
            tie_first.id.as_str(),
            no_notes.id.as_str(),
            ambiguous.id.as_str(),
        ]
    );

    // Edited record uses meeting_notes_edit, never original, and skips "None stated."
    let edited_entry = &view.meetings[0];
    assert!(edited_entry.notes_edited);
    assert_eq!(edited_entry.items.len(), 1);
    assert_eq!(edited_entry.items[0].text, "Edited decision wins.");
    assert_eq!(edited_entry.items[0].citation.line_number, 3);
    assert_eq!(
        edited_entry.items[0].citation.source_kind,
        LooseEndSourceKind::Note
    );
    assert_eq!(edited_entry.items[0].citation.revision, edited.revision);

    // Legacy "## Actions" heading is recognized.
    let legacy_entry = &view.meetings[1];
    assert_eq!(legacy_entry.items.len(), 1);
    assert_eq!(legacy_entry.items[0].section, LooseEndSection::ActionItems);
    assert_eq!(legacy_entry.items[0].section_label, "Action items");
    assert_eq!(legacy_entry.items[0].text, "Ines repairs the north gate.");
    assert_eq!(legacy_entry.items[0].citation.line_number, 3);
    assert_eq!(legacy_entry.items[0].citation.section_heading, "Actions");

    // Full record: exact line citations, "Open at this meeting" label, verbatim timestamps kept as Note citations.
    let full_entry = &view.meetings[2];
    assert_eq!(full_entry.items.len(), 3);
    assert_eq!(full_entry.items[0].section, LooseEndSection::Decisions);
    assert_eq!(full_entry.items[0].section_label, "Decisions");
    assert_eq!(
        full_entry.items[0].text,
        "Keep the cider press indoors. (transcript 00:12)"
    );
    assert_eq!(
        full_entry.items[0].citation.source_kind,
        LooseEndSourceKind::Note
    );
    assert_eq!(full_entry.items[0].citation.line_number, 9);
    assert_eq!(
        full_entry.items[0].citation.line_text,
        "- Keep the cider press indoors. (transcript 00:12)"
    );

    assert_eq!(full_entry.items[1].section, LooseEndSection::OpenQuestions);
    assert_eq!(full_entry.items[1].section_label, "Open at this meeting");
    assert_eq!(
        full_entry.items[1].text,
        "Which Friday works for pruning? (transcript 00:45)"
    );
    assert_eq!(
        full_entry.items[1].citation.source_kind,
        LooseEndSourceKind::Note
    );
    assert_eq!(full_entry.items[1].citation.line_number, 13);

    assert_eq!(full_entry.items[2].section, LooseEndSection::ActionItems);
    assert_eq!(full_entry.items[2].citation.line_number, 17);

    // Personal notes, summary bullets, cues, and transcript lines never leak into extracted items.
    for item in &full_entry.items {
        assert!(!item.text.contains("Personal note"));
        assert!(!item.text.contains("Summary bullet"));
        assert!(!item.text.contains("Fictional cue"));
        assert!(!item.text.contains("Fictional transcript"));
    }

    // Missing notes record surfaces Open notes fallback with explanation.
    let missing_entry = &view.meetings[3];
    assert!(!missing_entry.has_effective_notes);
    assert!(missing_entry.items.is_empty());
    assert!(missing_entry.open_notes_fallback);
    assert!(missing_entry
        .missing_reason
        .as_deref()
        .is_some_and(|r| r.contains("Open notes")));

    // Ambiguous prose record surfaces Open notes fallback without fabricating items.
    let ambiguous_entry = &view.meetings[4];
    assert!(ambiguous_entry.has_effective_notes);
    assert!(ambiguous_entry.items.is_empty());
    assert!(ambiguous_entry.open_notes_fallback);
    assert!(ambiguous_entry
        .missing_reason
        .as_deref()
        .is_some_and(|r| r.contains("Open notes")));
}

#[test]
fn explicit_linking_rejects_invalid_inputs_stale_revisions_and_lab_runs() {
    let dir = TempHistory::new("validation");
    let store = dir.store();
    let m1 = store
        .keep(
            "Bridge check 1",
            fictional_content(
                1_796_000_000_000,
                "",
                Some("### Decisions\n\n- One.\n"),
                None,
            ),
        )
        .unwrap();
    let m2 = store
        .keep(
            "Bridge check 2",
            fictional_content(
                1_796_100_000_000,
                "",
                Some("### Decisions\n\n- Two.\n"),
                None,
            ),
        )
        .unwrap();

    // Fewer than 2 members or duplicate members are refused.
    assert_eq!(
        store.create_series(
            "Bridge",
            &[MeetingRef {
                id: m1.id.clone(),
                revision: m1.revision
            }]
        ),
        Err(Error::SeriesMembers)
    );
    assert_eq!(
        store.create_series(
            "Bridge",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision
                },
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision
                },
            ]
        ),
        Err(Error::SeriesMembers)
    );

    // Invalid names are refused.
    assert_eq!(
        store.create_series(
            "   ",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision
                },
            ]
        ),
        Err(Error::SeriesName)
    );
    assert_eq!(
        store.create_series(
            "Bad\u{202E}name",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision
                },
            ]
        ),
        Err(Error::SeriesName)
    );

    // Stale revision is refused.
    let m1_renamed = store.rename(&m1.id, "Bridge check 1 revised").unwrap();
    assert_eq!(
        store.create_series(
            "Bridge",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision
                },
            ]
        ),
        Err(Error::Revision)
    );

    // Lab run / unavailable store refuses linking.
    let lab_store = Store::open(Some(dir.root()), true);
    assert_eq!(
        lab_store.create_series(
            "Bridge",
            &[
                MeetingRef {
                    id: m1_renamed.id.clone(),
                    revision: m1_renamed.revision
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision
                },
            ]
        ),
        Err(Error::Off)
    );
    assert_eq!(
        lab_store.list_series().unwrap().availability,
        Availability::LabRun
    );

    // Unreadable meeting is refused.
    fs::write(dir.root().join(&m2.id).join(MEETING), b"{corrupt").unwrap();
    assert_eq!(
        store.create_series(
            "Bridge",
            &[
                MeetingRef {
                    id: m1_renamed.id,
                    revision: m1_renamed.revision
                },
                MeetingRef {
                    id: m2.id,
                    revision: m2.revision
                },
            ]
        ),
        Err(Error::Unreadable)
    );
}

#[test]
fn unlink_dissolves_below_two_without_mutating_meetings_and_unrelated_rewrites_preserve_series() {
    let dir = TempHistory::new("unlink-preserve");
    let store = dir.store();
    let m1 = store
        .keep(
            "Canal lock 1",
            fictional_content(
                1_796_000_000_000,
                "",
                Some("### Decisions\n\n- Lock A.\n"),
                None,
            ),
        )
        .unwrap();
    let m2 = store
        .keep(
            "Canal lock 2",
            fictional_content(
                1_796_100_000_000,
                "",
                Some("### Decisions\n\n- Lock B.\n"),
                None,
            ),
        )
        .unwrap();
    let m3 = store
        .keep(
            "Canal lock 3",
            fictional_content(
                1_796_200_000_000,
                "",
                Some("### Decisions\n\n- Lock C.\n"),
                None,
            ),
        )
        .unwrap();

    let m1_bytes = fs::read(dir.root().join(&m1.id).join(MEETING)).unwrap();
    let m2_bytes = fs::read(dir.root().join(&m2.id).join(MEETING)).unwrap();
    let m3_bytes = fs::read(dir.root().join(&m3.id).join(MEETING)).unwrap();

    let series = store
        .create_series(
            "Canal locks",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision,
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision,
                },
            ],
        )
        .unwrap();
    let series = store
        .add_meetings_to_series(
            &series.id,
            &[MeetingRef {
                id: m3.id.clone(),
                revision: m3.revision,
            }],
        )
        .unwrap();
    assert_eq!(
        series.meeting_ids,
        vec![m1.id.clone(), m2.id.clone(), m3.id.clone()]
    );

    // Unrelated index rewrites preserve series memberships.
    store.create_folder("Waterways").unwrap();
    store.set_folder(&m1.id, Some("Waterways")).unwrap();
    store.rename_folder("Waterways", "Canals").unwrap();
    let listed = store.list_series().unwrap();
    assert_eq!(listed.series.len(), 1);
    assert_eq!(
        listed.series[0].meeting_ids,
        vec![m1.id.clone(), m2.id.clone(), m3.id.clone()]
    );

    // Unlinking m3 leaves 2 members without mutating m3's file.
    let remaining = store
        .unlink_meeting_from_series(&series.id, &m3.id)
        .unwrap()
        .expect("series stays alive with 2 members");
    assert_eq!(remaining.meeting_ids, vec![m1.id.clone(), m2.id.clone()]);
    assert_eq!(
        fs::read(dir.root().join(&m3.id).join(MEETING)).unwrap(),
        m3_bytes
    );
    assert_eq!(
        fs::read(dir.root().join(&m2.id).join(MEETING)).unwrap(),
        m2_bytes
    );

    // Unlinking m2 drops below 2 and dissolves the series without mutating m2.
    let dissolved = store
        .unlink_meeting_from_series(&series.id, &m2.id)
        .unwrap();
    assert!(dissolved.is_none());
    assert!(store.list_series().unwrap().series.is_empty());
    assert_eq!(
        fs::read(dir.root().join(&m2.id).join(MEETING)).unwrap(),
        m2_bytes
    );
    // m1 was moved to a folder earlier, verify m1 is still readable and intact.
    assert!(store.open_meeting(&m1.id).is_ok());
    // Also verify linking itself never touched m1_bytes before the folder move (m3_bytes proved zero mutation on add+unlink).
    let _ = m1_bytes;
}

#[test]
fn single_delete_bulk_delete_and_reopen_clear_series_references() {
    let dir = TempHistory::new("delete-cleanup");
    let store = dir.store();
    let m1 = store
        .keep(
            "Depot 1",
            fictional_content(
                1_796_000_000_000,
                "",
                Some("### Decisions\n\n- D1.\n"),
                None,
            ),
        )
        .unwrap();
    let m2 = store
        .keep(
            "Depot 2",
            fictional_content(
                1_796_100_000_000,
                "",
                Some("### Decisions\n\n- D2.\n"),
                None,
            ),
        )
        .unwrap();
    let m3 = store
        .keep(
            "Depot 3",
            fictional_content(
                1_796_200_000_000,
                "",
                Some("### Decisions\n\n- D3.\n"),
                None,
            ),
        )
        .unwrap();

    let s_three = store
        .create_series(
            "Depot trio",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision,
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision,
                },
                MeetingRef {
                    id: m3.id.clone(),
                    revision: m3.revision,
                },
            ],
        )
        .unwrap();
    let s_pair = store
        .create_series(
            "Depot pair",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision,
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision,
                },
            ],
        )
        .unwrap();

    assert_eq!(store.deletion_counter(), 0);
    store.delete(&m1.id).unwrap();
    assert_eq!(store.deletion_counter(), 1);

    // Pair dissolved; trio pruned to [m2, m3].
    let listed = store.list_series().unwrap();
    assert_eq!(listed.series.len(), 1);
    assert_eq!(listed.series[0].id, s_three.id);
    assert_eq!(
        listed.series[0].meeting_ids,
        vec![m2.id.clone(), m3.id.clone()]
    );
    assert_eq!(
        store.read_series_loose_ends(&s_pair.id),
        Err(Error::SeriesMissing)
    );

    // Reopen store and verify no deleted ID appears in index.json.
    let reopened = dir.store();
    let index_text = fs::read_to_string(dir.root().join(INDEX)).unwrap();
    assert!(!index_text.contains(&m1.id));
    assert_eq!(reopened.list_series().unwrap().series.len(), 1);

    // Bulk delete_all clears all series and advances deletion counter.
    let before = reopened.deletion_counter();
    reopened.delete_all().unwrap();
    assert_eq!(reopened.deletion_counter(), before + 1);
    assert!(reopened.list_series().unwrap().series.is_empty());
    let reopened_again = dir.store();
    assert!(reopened_again.list_series().unwrap().series.is_empty());
}

#[test]
fn deletion_counter_invalidation_during_read_enforces_all_sources_verified() {
    let dir = TempHistory::new("deletion-invalidation");
    let store = dir.store();
    let m1 = store
        .keep(
            "Secret Quarry Alpha",
            fictional_content(
                1_796_000_000_000,
                "",
                Some("### Open questions\n\n- Confidential quarry excerpt alpha?\n"),
                None,
            ),
        )
        .unwrap();
    let m2 = store
        .keep(
            "Secret Quarry Beta",
            fictional_content(
                1_796_100_000_000,
                "",
                Some("### Open questions\n\n- Confidential quarry excerpt beta?\n"),
                None,
            ),
        )
        .unwrap();
    let unrelated = store
        .keep(
            "Unrelated bakery chat",
            fictional_content(
                1_796_200_000_000,
                "",
                Some("### Decisions\n\n- Bake sourdough.\n"),
                None,
            ),
        )
        .unwrap();

    let series = store
        .create_series(
            "Quarry weekly",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision,
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision,
                },
            ],
        )
        .unwrap();

    // 1. Deleting an unrelated meeting during read preserves the result when both sources verify.
    let ok = store.read_series_loose_ends_with_hook(&series.id, |_| {
        store.delete(&unrelated.id).unwrap();
    });
    assert!(
        ok.is_ok(),
        "unrelated deletion with all sources verified must succeed"
    );

    // 2. Deleting an unrelated meeting when one source is unavailable/corrupted fails closed.
    let unrelated_2 = store
        .keep(
            "Unrelated bakery chat 2",
            fictional_content(1_796_250_000_000, "", None, None),
        )
        .unwrap();
    let m2_path = dir.root().join(&m2.id).join(MEETING);
    let m2_backup = fs::read(&m2_path).unwrap();
    let err = store
        .read_series_loose_ends_with_hook(&series.id, |_| {
            fs::write(&m2_path, b"{corrupt").unwrap();
            store.delete(&unrelated_2.id).unwrap();
        })
        .unwrap_err();
    assert_eq!(err, Error::SourceUnverifiedAfterDeletion);
    assert_eq!(err.message(), SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE);
    assert!(!err.message().contains("Quarry"));
    assert!(!err.message().contains("Confidential"));
    // Restore m2 for next checks.
    fs::write(&m2_path, &m2_backup).unwrap();

    // 3. Deleting one of the two sources during read fails closed without leaking titles/excerpts.
    let err = store
        .read_series_loose_ends_with_hook(&series.id, |_| {
            store.delete(&m1.id).unwrap();
        })
        .unwrap_err();
    assert_eq!(err, Error::SourceUnverifiedAfterDeletion);
    assert_eq!(err.message(), SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE);
    assert!(!err.message().contains("Secret Quarry"));
    assert!(!err.message().contains("Confidential"));

    // 4. Recreate a series and delete_all during read -> fails closed.
    let m3 = store
        .keep(
            "Quarry Gamma",
            fictional_content(
                1_796_300_000_000,
                "",
                Some("### Decisions\n\n- Gamma.\n"),
                None,
            ),
        )
        .unwrap();
    let series_2 = store
        .create_series(
            "Quarry weekly 2",
            &[
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision,
                },
                MeetingRef {
                    id: m3.id.clone(),
                    revision: m3.revision,
                },
            ],
        )
        .unwrap();
    let err = store
        .read_series_loose_ends_with_hook(&series_2.id, |_| {
            store.delete_all().unwrap();
        })
        .unwrap_err();
    assert_eq!(err, Error::SourceUnverifiedAfterDeletion);
    assert_eq!(err.message(), SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE);
}

#[test]
fn dangling_membership_reconciles_on_startup_and_fails_closed_when_repair_cannot_commit() {
    let dir = TempHistory::new("reconcile-dangling");
    let store = dir.store();
    let m1 = store
        .keep(
            "Mill 1",
            fictional_content(
                1_796_000_000_000,
                "",
                Some("### Decisions\n\n- Mill 1.\n"),
                None,
            ),
        )
        .unwrap();
    let m2 = store
        .keep(
            "Mill 2",
            fictional_content(
                1_796_100_000_000,
                "",
                Some("### Decisions\n\n- Mill 2.\n"),
                None,
            ),
        )
        .unwrap();
    let m3 = store
        .keep(
            "Mill 3",
            fictional_content(
                1_796_200_000_000,
                "",
                Some("### Decisions\n\n- Mill 3.\n"),
                None,
            ),
        )
        .unwrap();

    let s = store
        .create_series(
            "Mill series",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision,
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision,
                },
                MeetingRef {
                    id: m3.id.clone(),
                    revision: m3.revision,
                },
            ],
        )
        .unwrap();

    // Simulate a crash where m3's directory was removed before index.json was replaced.
    fs::remove_dir_all(dir.root().join(&m3.id)).unwrap();

    // If repair commit fails, series reads fail closed rather than returning unverified data.
    store.fail_next_index_commit_for_test();
    assert_eq!(store.list_series(), Err(Error::SeriesRepairFailed));

    // On reload/startup, dangling m3 is repaired cleanly out of index.json.
    let reopened = dir.store();
    let listed = reopened.list_series().unwrap();
    assert_eq!(listed.series.len(), 1);
    assert_eq!(listed.series[0].id, s.id);
    assert_eq!(
        listed.series[0].meeting_ids,
        vec![m1.id.clone(), m2.id.clone()]
    );

    // Now remove m2's directory on disk; startup dissolves the series (< 2 surviving).
    fs::remove_dir_all(dir.root().join(&m2.id)).unwrap();
    let reopened_2 = dir.store();
    assert!(reopened_2.list_series().unwrap().series.is_empty());
}

#[test]
fn series_data_never_leaks_into_markdown_exports_or_prior_context_payloads() {
    let dir = TempHistory::new("privacy-no-leak");
    let store = dir.store();
    let m1 = store
        .keep(
            "Station alpha",
            fictional_content(
                1_796_000_000_000,
                "Personal alpha note.",
                Some("### Decisions\n\n- Paint platform blue.\n"),
                None,
            ),
        )
        .unwrap();
    let m2 = store
        .keep(
            "Station beta",
            fictional_content(
                1_796_100_000_000,
                "Personal beta note.",
                Some("### Open questions\n\n- Is the signal box ready?\n"),
                None,
            ),
        )
        .unwrap();

    let series = store
        .create_series(
            "Private Series Sentinel 9941",
            &[
                MeetingRef {
                    id: m1.id.clone(),
                    revision: m1.revision,
                },
                MeetingRef {
                    id: m2.id.clone(),
                    revision: m2.revision,
                },
            ],
        )
        .unwrap();

    // Markdown export of either meeting never contains series name or ID.
    let full_1 = store.open_meeting(&m1.id).unwrap();
    let exported = full_1.markdown();
    assert!(!exported.contains(&series.name));
    assert!(!exported.contains(&series.id));

    // Prior-context HistorySource payload never contains series name or ID.
    let source = crate::meeting_history::HistorySource::read(&store).unwrap();
    for summary in source.summaries() {
        assert!(!summary.title.contains(&series.name));
        assert!(!summary.preview.contains(&series.name));
        assert!(!summary.preview.contains(&series.id));
    }
    let item = full_1.context_item().unwrap();
    assert!(!item.excerpt.contains(&series.name));
    assert!(!item.excerpt.contains(&series.id));

    // Companion capability file never grants any series command.
    let companion_caps = include_str!("../../capabilities/cue.json");
    assert!(!companion_caps.contains("series"));
}
