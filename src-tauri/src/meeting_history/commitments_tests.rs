use super::*;
use crate::meeting_history::{Content, Cue, Line, Sources};
use std::{collections::BTreeMap, fs, path::PathBuf};

struct TempHistory(PathBuf);

impl TempHistory {
    fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "talkqte-commitments-{name}-{}-{}",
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
    transcript_lines: &[&str],
    meeting_notes: Option<&str>,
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
        transcript: transcript_lines
            .iter()
            .enumerate()
            .map(|(idx, text)| Line {
                at_ms: ((idx as u64) + 1) * 5_000,
                end_ms: Some(((idx as u64) + 1) * 5_000 + 3_000),
                label: None,
                echo: false,
                marked: false,
                speaker_id: None,
                text: (*text).into(),
            })
            .collect(),
        speaker_names: BTreeMap::new(),
        speaker_merges: BTreeMap::new(),
        notes: "Fictional scratchpad note.".into(),
        focus: vec!["Fictional focus line".into()],
        cues: vec![Cue {
            at_ms: 14_000,
            kind: "Timing".into(),
            question: "Fictional cue question?".into(),
            evidence: "Fictional evidence".into(),
        }],
        meeting_notes: meeting_notes.map(str::to_string),
        meeting_notes_edit: None,
        meeting_notes_original_retained: false,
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

fn action_note_source(meeting: &Meeting, action_index: usize) -> (CommitmentSourceRef, String) {
    let extracted = series::extract_meeting_loose_ends(meeting);
    let item = extracted
        .items
        .into_iter()
        .filter(|i| i.section == series::LooseEndSection::ActionItems)
        .nth(action_index)
        .expect("expected action item at index");
    let source = CommitmentSourceRef::Note {
        line_number: item.citation.line_number,
        section_heading: item.citation.section_heading,
        line_text: item.citation.line_text,
    };
    (source, item.text)
}

#[test]
fn three_fictional_calls_confirm_four_of_six_correct_one_close_one_and_reload() {
    let dir = TempHistory::new("three-calls");
    let store = dir.store();

    // Three fictional calls, each with 2 action items (6 total suggestions).
    let call_1 = store
        .keep(
            "Pier timber supplier call",
            fictional_content(
                1_796_000_000_000,
                &[
                    "We need oak planks priced before the tide window.",
                    "I will email the revised timber quote.",
                ],
                Some("### Action items\n\n- Send revised timber quote.\n- Confirm warehouse loading hours.\n"),
            ),
        )
        .unwrap();
    let call_2 = store
        .keep(
            "Ferry timetable planning",
            fictional_content(
                1_796_100_000_000,
                &[
                    "Check winter crossing notices.",
                    "Draft the weekend deck crew rota.",
                ],
                Some("### Action items\n\n- Publish winter crossing notice.\n- Draft weekend deck crew rota.\n"),
            ),
        )
        .unwrap();
    let call_3 = store
        .keep(
            "Harbor lamp maintenance",
            fictional_content(
                1_796_200_000_000,
                &[
                    "Inspect north beacon lens.",
                    "Order spare marine gaskets.",
                ],
                Some("### Action items\n\n- Inspect north beacon lens.\n- Order spare marine gaskets.\n"),
            ),
        )
        .unwrap();

    // Confirm 4 of 6 actions (leave call_1 action #1 and call_3 action #1 unconfirmed).
    let m1 = store.open_meeting(&call_1.id).unwrap();
    let (m1_src0, m1_quote0) = action_note_source(&m1, 0);
    let m1_tx_src = CommitmentSourceRef::Transcript {
        line_index: 1,
        at_ms: m1.content.transcript[1].at_ms,
        text: m1.content.transcript[1].text.clone(),
    };
    let c1 = store
        .confirm_commitment_at(
            ConfirmCommitmentInput {
                meeting_id: m1.id.clone(),
                meeting_revision: m1.revision,
                notes_revision: m1.content.effective_notes_revision(),
                sources: vec![m1_src0.clone(), m1_tx_src.clone()],
                quoted_text: m1_quote0.clone(),
                correction: CommitmentCorrection {
                    owner: Some("Alex Chen".into()),
                    due: None, // missing date stays blank
                    text: None,
                },
            },
            1_796_000_100_000,
        )
        .unwrap();
    assert!(valid_id(&c1.id.action_id));
    assert_eq!(c1.id.notes_revision, 1);
    assert_eq!(c1.quoted_text, "Send revised timber quote.");
    assert_eq!(c1.correction.owner.as_deref(), Some("Alex Chen"));
    assert_eq!(c1.correction.due, None, "missing date must stay blank");
    assert_eq!(c1.correction.text, None);

    let m2 = store.open_meeting(&call_2.id).unwrap();
    let (m2_src0, m2_quote0) = action_note_source(&m2, 0);
    let c2 = store
        .confirm_commitment_at(
            ConfirmCommitmentInput {
                meeting_id: m2.id.clone(),
                meeting_revision: m2.revision,
                notes_revision: m2.content.effective_notes_revision(),
                sources: vec![m2_src0],
                quoted_text: m2_quote0,
                correction: CommitmentCorrection {
                    owner: Some("Alex Cheng".into()), // similar name, never merged with Alex Chen
                    due: Some("Friday".into()),
                    text: None,
                },
            },
            1_796_100_100_000,
        )
        .unwrap();

    let m2_updated = store.open_meeting(&call_2.id).unwrap();
    let (m2_src1, m2_quote1) = action_note_source(&m2_updated, 1);
    let c3 = store
        .confirm_commitment_at(
            ConfirmCommitmentInput {
                meeting_id: m2_updated.id.clone(),
                meeting_revision: m2_updated.revision,
                notes_revision: m2_updated.content.effective_notes_revision(),
                sources: vec![m2_src1],
                quoted_text: m2_quote1,
                correction: CommitmentCorrection {
                    owner: None, // missing owner stays blank
                    due: None,   // missing date stays blank
                    text: None,
                },
            },
            1_796_100_200_000,
        )
        .unwrap();
    assert_eq!(c3.correction.owner, None);
    assert_eq!(c3.correction.due, None);

    let m3 = store.open_meeting(&call_3.id).unwrap();
    let (m3_src0, m3_quote0) = action_note_source(&m3, 0);
    let c4 = store
        .confirm_commitment_at(
            ConfirmCommitmentInput {
                meeting_id: m3.id.clone(),
                meeting_revision: m3.revision,
                notes_revision: m3.content.effective_notes_revision(),
                sources: vec![m3_src0],
                quoted_text: m3_quote0,
                correction: CommitmentCorrection {
                    owner: Some("alex chen".into()), // different casing, never merged
                    due: None,
                    text: None,
                },
            },
            1_796_200_100_000,
        )
        .unwrap();

    // Correct 1 commitment (c1): original quote stays immutable, correction stored separately.
    let c1_corrected = store
        .update_commitment_at(
            UpdateCommitmentInput {
                id: c1.id.clone(),
                meeting_revision: c1.meeting_revision,
                correction: Some(CommitmentCorrection {
                    owner: Some("Alex Chen".into()),
                    due: Some("   ".into()), // whitespace-only stays blank (None)
                    text: Some("Email revised oak plank quote before Wednesday.".into()),
                }),
                status: None,
            },
            1_796_000_200_000,
        )
        .unwrap();
    assert_eq!(
        c1_corrected.quoted_text, "Send revised timber quote.",
        "correction must never rewrite original quote"
    );
    assert_eq!(c1_corrected.sources, vec![m1_src0, m1_tx_src]);
    assert_eq!(
        c1_corrected.correction.text.as_deref(),
        Some("Email revised oak plank quote before Wednesday.")
    );
    assert_eq!(c1_corrected.correction.due, None);
    assert_eq!(c1_corrected.id.action_id, c1.id.action_id);

    // Close 1 commitment (c2), then verify reopen + close round trip.
    let m2_rev_for_close = store.open_meeting(&call_2.id).unwrap().revision;
    let c2_closed = store
        .update_commitment_at(
            UpdateCommitmentInput {
                id: c2.id.clone(),
                meeting_revision: m2_rev_for_close,
                correction: None,
                status: Some(CommitmentStatus::Closed),
            },
            1_796_100_300_000,
        )
        .unwrap();
    assert_eq!(c2_closed.status, CommitmentStatus::Closed);
    assert_eq!(c2_closed.closed_at_ms, Some(1_796_100_300_000));

    let c2_reopened = store
        .update_commitment_at(
            UpdateCommitmentInput {
                id: c2.id.clone(),
                meeting_revision: c2_closed.meeting_revision,
                correction: None,
                status: Some(CommitmentStatus::Open),
            },
            1_796_100_350_000,
        )
        .unwrap();
    assert_eq!(c2_reopened.status, CommitmentStatus::Open);
    assert_eq!(c2_reopened.closed_at_ms, None);

    let c2_closed_again = store
        .update_commitment_at(
            UpdateCommitmentInput {
                id: c2.id.clone(),
                meeting_revision: c2_reopened.meeting_revision,
                correction: None,
                status: Some(CommitmentStatus::Closed),
            },
            1_796_100_400_000,
        )
        .unwrap();
    assert_eq!(c2_closed_again.status, CommitmentStatus::Closed);
    assert_eq!(c2_closed_again.closed_at_ms, Some(1_796_100_400_000));

    // Reload / reopen store from disk and verify exact state.
    drop(store);
    let reopened = dir.store();

    let all = reopened.list_commitments(None).unwrap();
    assert_eq!(all.availability, Availability::On);
    assert_eq!(
        all.commitments.len(),
        4,
        "unconfirmed suggestions must never appear"
    );
    // Newest meeting first: call_3, call_2 (c3 newer confirmation than c2), call_1.
    let ids: Vec<&str> = all
        .commitments
        .iter()
        .map(|r| r.id.action_id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            c4.id.action_id.as_str(),
            c3.id.action_id.as_str(),
            c2.id.action_id.as_str(),
            c1.id.action_id.as_str(),
        ]
    );
    // Distinct exact owner names, never merged.
    assert_eq!(
        all.owners,
        vec![
            "Alex Chen".to_string(),
            "Alex Cheng".to_string(),
            "alex chen".to_string(),
        ]
    );

    let open = reopened
        .list_commitments(Some(CommitmentFilter {
            status: Some(CommitmentStatus::Open),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(open.commitments.len(), 3);
    // The tab's count comes with the listing, whatever the search.
    assert_eq!(reopened.list(None).open_commitments, 3);
    assert_eq!(reopened.list(Some("zeppelin")).open_commitments, 3);

    let closed = reopened
        .list_commitments(Some(CommitmentFilter {
            status: Some(CommitmentStatus::Closed),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(closed.commitments.len(), 1);
    assert_eq!(closed.commitments[0].id, c2.id);
    assert_eq!(
        closed.commitments[0].meeting_title,
        "Ferry timetable planning"
    );

    // Exact-match person filter never combines similar names or different casing.
    let alex_chen = reopened
        .list_commitments(Some(CommitmentFilter {
            owner: Some("Alex Chen".into()),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(alex_chen.commitments.len(), 1);
    assert_eq!(alex_chen.commitments[0].id, c1.id);
    assert_eq!(
        alex_chen.commitments[0].quoted_text,
        "Send revised timber quote."
    );
    assert_eq!(
        alex_chen.commitments[0].correction.text.as_deref(),
        Some("Email revised oak plank quote before Wednesday.")
    );
}

#[test]
fn underlying_notes_change_requires_fresh_confirmation_while_metadata_changes_do_not() {
    let dir = TempHistory::new("fresh-confirmation");
    let store = dir.store();

    let kept = store
        .keep(
            "Dockyard schedule",
            fictional_content(
                1_796_300_000_000,
                &["Book the crane for Tuesday morning."],
                Some("### Action items\n\n- Book the crane for Tuesday morning.\n"),
            ),
        )
        .unwrap();
    let meeting = store.open_meeting(&kept.id).unwrap();
    let (src, quote) = action_note_source(&meeting, 0);

    let confirmed = store
        .confirm_commitment_at(
            ConfirmCommitmentInput {
                meeting_id: meeting.id.clone(),
                meeting_revision: meeting.revision,
                notes_revision: 1,
                sources: vec![src.clone()],
                quoted_text: quote.clone(),
                correction: CommitmentCorrection {
                    owner: Some("Rowan".into()),
                    due: Some("Tuesday".into()),
                    text: None,
                },
            },
            1_796_300_100_000,
        )
        .unwrap();

    // Unrelated metadata changes (rename, archive) advance meeting.revision but NOT notes_revision.
    store.rename(&kept.id, "Dockyard crane schedule").unwrap();
    store.set_archived(&kept.id, true).unwrap();
    let active_after_rename = store.list_commitments(None).unwrap();
    assert_eq!(active_after_rename.commitments.len(), 1);
    assert!(!active_after_rename.commitments[0].needs_reconfirmation);
    assert_eq!(store.list(None).open_commitments, 1);
    assert_eq!(
        active_after_rename.commitments[0].meeting_title,
        "Dockyard crane schedule"
    );

    // Edit underlying kept meeting notes -> notes_revision advances to 2.
    let current = store.open_meeting(&kept.id).unwrap();
    let edited = store
        .edit_meeting_notes(
            &kept.id,
            current.revision,
            Some("### Action items\n\n- Book the crane for Thursday afternoon.\n".into()),
        )
        .unwrap();
    assert_eq!(edited.content.effective_notes_revision(), 2);

    // Default active list excludes stale commitment (requires fresh confirmation).
    let active = store.list_commitments(None).unwrap();
    assert!(active.commitments.is_empty());
    assert_eq!(store.list(None).open_commitments, 0);

    // Explicit include_stale shows it flagged as needs_reconfirmation with original quote intact.
    let with_stale = store
        .list_commitments(Some(CommitmentFilter {
            include_stale: true,
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(with_stale.commitments.len(), 1);
    assert!(with_stale.commitments[0].needs_reconfirmation);
    assert_eq!(
        with_stale.commitments[0].quoted_text,
        "Book the crane for Tuesday morning."
    );

    // Updating or closing the stale commitment is rejected.
    let update_err = store
        .update_commitment(UpdateCommitmentInput {
            id: confirmed.id.clone(),
            meeting_revision: edited.revision,
            correction: None,
            status: Some(CommitmentStatus::Closed),
        })
        .unwrap_err();
    assert_eq!(update_err, Error::CommitmentStale);

    // Confirming with old notes_revision is rejected.
    let stale_confirm_err = store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: edited.id.clone(),
            meeting_revision: edited.revision,
            notes_revision: 1,
            sources: vec![src.clone()],
            quoted_text: quote.clone(),
            correction: CommitmentCorrection::default(),
        })
        .unwrap_err();
    assert_eq!(stale_confirm_err, Error::CommitmentStale);

    // Confirming with new notes_revision but old quote text is rejected (no stale quote attachment).
    let mismatched_quote_err = store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: edited.id.clone(),
            meeting_revision: edited.revision,
            notes_revision: 2,
            sources: vec![src],
            quoted_text: quote,
            correction: CommitmentCorrection::default(),
        })
        .unwrap_err();
    assert_eq!(mismatched_quote_err, Error::CommitmentSource);

    // Dismissing/removing the stale confirmation is allowed.
    store
        .remove_commitment(&confirmed.id, edited.revision)
        .unwrap();

    // Fresh confirmation against notes_revision 2 succeeds with a new stable action_id.
    let refreshed_meeting = store.open_meeting(&kept.id).unwrap();
    let (new_src, new_quote) = action_note_source(&refreshed_meeting, 0);
    let fresh = store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: refreshed_meeting.id.clone(),
            meeting_revision: refreshed_meeting.revision,
            notes_revision: 2,
            sources: vec![new_src],
            quoted_text: new_quote,
            correction: CommitmentCorrection {
                owner: Some("Rowan".into()),
                due: Some("Thursday".into()),
                text: None,
            },
        })
        .unwrap();
    assert_ne!(fresh.id.action_id, confirmed.id.action_id);
    assert_eq!(fresh.id.notes_revision, 2);
    assert!(!fresh.needs_reconfirmation);
}

#[test]
fn single_delete_and_delete_all_remove_commitments_atomically_across_restart() {
    let dir = TempHistory::new("deletion");
    let store = dir.store();

    let call_a = store
        .keep(
            "Signal tower briefing",
            fictional_content(
                1_796_400_000_000,
                &["Test backup battery bank."],
                Some("### Action items\n\n- Test backup battery bank.\n- Log voltage reading.\n"),
            ),
        )
        .unwrap();
    let call_b = store
        .keep(
            "Slipway inspection",
            fictional_content(
                1_796_500_000_000,
                &["Order replacement cleats."],
                Some("### Action items\n\n- Order replacement cleats.\n"),
            ),
        )
        .unwrap();

    let ma = store.open_meeting(&call_a.id).unwrap();
    let (a_src0, a_q0) = action_note_source(&ma, 0);
    let a1 = store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: ma.id.clone(),
            meeting_revision: ma.revision,
            notes_revision: 1,
            sources: vec![a_src0],
            quoted_text: a_q0,
            correction: CommitmentCorrection {
                owner: Some("Maren".into()),
                due: Some("Monday".into()),
                text: Some("Run full load test on backup battery bank.".into()),
            },
        })
        .unwrap();
    let ma2 = store.open_meeting(&call_a.id).unwrap();
    let (a_src1, a_q1) = action_note_source(&ma2, 1);
    let a2 = store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: ma2.id.clone(),
            meeting_revision: ma2.revision,
            notes_revision: 1,
            sources: vec![a_src1],
            quoted_text: a_q1,
            correction: CommitmentCorrection {
                owner: Some("Maren".into()),
                due: None,
                text: None,
            },
        })
        .unwrap();
    // Close a2 so call_a has both open and closed commitment history.
    store
        .update_commitment(UpdateCommitmentInput {
            id: a2.id.clone(),
            meeting_revision: a2.meeting_revision,
            correction: None,
            status: Some(CommitmentStatus::Closed),
        })
        .unwrap();

    let mb = store.open_meeting(&call_b.id).unwrap();
    let (b_src0, b_q0) = action_note_source(&mb, 0);
    let b1 = store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: mb.id.clone(),
            meeting_revision: mb.revision,
            notes_revision: 1,
            sources: vec![b_src0],
            quoted_text: b_q0,
            correction: CommitmentCorrection {
                owner: Some("Ines".into()),
                due: Some("Wednesday".into()),
                text: None,
            },
        })
        .unwrap();

    let before_counter = store.deletion_counter();
    store.delete(&call_a.id).unwrap();
    assert!(store.deletion_counter() > before_counter);

    // Reopen store to simulate full restart.
    drop(store);
    let reopened = dir.store();

    let listing = reopened.list_commitments(None).unwrap();
    assert_eq!(listing.commitments.len(), 1);
    assert_eq!(listing.commitments[0].id, b1.id);
    assert_eq!(listing.owners, vec!["Ines".to_string()]);

    // Filter by deleted owner returns nothing.
    let maren = reopened
        .list_commitments(Some(CommitmentFilter {
            owner: Some("Maren".into()),
            ..Default::default()
        }))
        .unwrap();
    assert!(maren.commitments.is_empty());

    // Closed history from deleted meeting is gone.
    let closed = reopened
        .list_commitments(Some(CommitmentFilter {
            status: Some(CommitmentStatus::Closed),
            include_stale: true,
            ..Default::default()
        }))
        .unwrap();
    assert!(closed.commitments.is_empty());

    // Mutating deleted commitment fails cleanly.
    assert_eq!(reopened.remove_commitment(&a1.id, 1), Err(Error::Missing));

    // Delete all clears surviving commitments as well.
    reopened.delete_all().unwrap();
    drop(reopened);
    let after_delete_all = dir.store();
    let empty = after_delete_all.list_commitments(None).unwrap();
    assert!(empty.commitments.is_empty());
    assert!(empty.owners.is_empty());
}

#[test]
fn commitments_never_leak_into_exports_prior_context_or_provider_notes_requests() {
    let dir = TempHistory::new("privacy");
    let store = dir.store();

    let kept = store
        .keep(
            "Lighthouse budget review",
            fictional_content(
                1_796_600_000_000,
                &["We should price the new foghorn compressor."],
                Some("### Action items\n\n- Price the new foghorn compressor.\n"),
            ),
        )
        .unwrap();
    let meeting = store.open_meeting(&kept.id).unwrap();
    let (src, quote) = action_note_source(&meeting, 0);

    let secret_owner = "SENTINEL_OWNER_Z9";
    let secret_due = "SENTINEL_DUE_Z9";
    let secret_text = "SENTINEL_CORRECTION_Z9";

    let confirmed = store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: meeting.id.clone(),
            meeting_revision: meeting.revision,
            notes_revision: 1,
            sources: vec![src],
            quoted_text: quote,
            correction: CommitmentCorrection {
                owner: Some(secret_owner.into()),
                due: Some(secret_due.into()),
                text: Some(secret_text.into()),
            },
        })
        .unwrap();

    let updated = store.open_meeting(&kept.id).unwrap();

    // 1. Markdown export must exclude commitments.
    let markdown = updated.markdown();
    for marker in [
        secret_owner,
        secret_due,
        secret_text,
        confirmed.id.action_id.as_str(),
    ] {
        assert!(
            !markdown.contains(marker),
            "Markdown export leaked commitment field: {marker}"
        );
    }

    // 2. Prior context item (cue requests) must exclude commitments.
    let context_item = updated.context_item().expect("meeting has kept notes");
    for marker in [
        secret_owner,
        secret_due,
        secret_text,
        confirmed.id.action_id.as_str(),
    ] {
        assert!(
            !context_item.excerpt.contains(marker),
            "Prior context excerpt leaked commitment field: {marker}"
        );
    }

    // 3. Saved meeting-notes regeneration request must exclude commitments.
    let transcript: Vec<crate::engine::Segment> = updated
        .content
        .transcript
        .iter()
        .enumerate()
        .map(|(idx, line)| crate::engine::Segment {
            id: format!("s{idx}"),
            at_ms: line.at_ms,
            end_ms: line.end_ms,
            speaker: "Unknown speaker".into(),
            speaker_id: line.speaker_id,
            text: line.text.clone(),
        })
        .collect();
    let prepared = crate::meeting_notes::prepare_for_with_speakers(
        crate::meeting_notes::active_target(),
        &transcript,
        Some(updated.content.notes.as_str()),
        &updated.content.speaker_names,
        &updated.content.speaker_merges,
    )
    .unwrap();
    let request_json = serde_json::to_string(&prepared.body()).unwrap();
    for marker in [
        secret_owner,
        secret_due,
        secret_text,
        confirmed.id.action_id.as_str(),
    ] {
        assert!(
            !request_json.contains(marker),
            "Meeting-notes request leaked commitment field: {marker}"
        );
    }
}

#[test]
fn commitments_disabled_cleanly_in_lab_runs_and_when_history_unavailable() {
    let dir = TempHistory::new("lab-disabled");
    let lab_store = Store::open(Some(dir.root()), true);
    let listing = lab_store.list_commitments(None).unwrap();
    assert_eq!(listing.availability, Availability::LabRun);
    assert!(listing.commitments.is_empty());

    let unavailable_store = Store::open(None, false);
    let unavailable = unavailable_store.list_commitments(None).unwrap();
    assert_eq!(unavailable.availability, Availability::Unavailable);
    assert!(unavailable.commitments.is_empty());

    let dummy_id = CommitmentId {
        meeting_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1".into(),
        notes_revision: 1,
        action_id: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb2".into(),
    };
    assert_eq!(lab_store.remove_commitment(&dummy_id, 1), Err(Error::Off));
    assert_eq!(
        unavailable_store.remove_commitment(&dummy_id, 1),
        Err(Error::Off)
    );
}

#[test]
fn companion_capability_excludes_all_commitment_commands() {
    let cue_cap = include_str!("../../capabilities/cue.json");
    for forbidden in [
        "confirm-meeting-commitment",
        "keep-line-commitment",
        "update-meeting-commitment",
        "remove-meeting-commitment",
        "list-meeting-commitments",
    ] {
        assert!(
            !cue_cap.contains(forbidden),
            "companion capability must exclude {forbidden}"
        );
    }
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Confirm,
    Update,
    Remove,
}

/// A saved meeting with one open commitment and one action item without.
struct Rota {
    dir: TempHistory,
    store: Store,
    id: String,
    kept: CommitmentRecord,
}

impl Rota {
    fn new(change: Change) -> Self {
        let dir = TempHistory::new(&format!("half-write-{change:?}"));
        let store = dir.store();
        let notes = "### Action items\n\n- Publish the crossing notice.\n- Draft the crew rota.\n";
        let content = fictional_content(1_796_000_000_000, &["Hello."], Some(notes));
        let id = store.keep("Ferry timetable", content).unwrap().id;
        let kept = confirm(&store, &id, 0).unwrap();
        Self {
            dir,
            store,
            id,
            kept,
        }
    }

    /// Makes the change at the meeting's current revision, as the page does.
    fn make(&self, change: Change) -> Result<(), Error> {
        let meeting_revision = self.store.open_meeting(&self.id).unwrap().revision;
        match change {
            Change::Confirm => confirm(&self.store, &self.id, 1).map(|_| ()),
            Change::Update => {
                let input = UpdateCommitmentInput {
                    id: self.kept.id.clone(),
                    meeting_revision,
                    correction: None,
                    status: Some(CommitmentStatus::Closed),
                };
                self.store.update_commitment(input).map(|record| {
                    assert_eq!(record.meeting_revision, meeting_revision + 1);
                })
            }
            Change::Remove => self
                .store
                .remove_commitment(&self.kept.id, meeting_revision),
        }
    }

    fn files(&self) -> [Vec<u8>; 2] {
        let root = self.dir.root();
        let body = root.join(&self.id).join(crate::meeting_history::MEETING);
        [body, root.join(crate::meeting_history::INDEX)].map(|path| fs::read(path).unwrap())
    }

    /// How many commitments a new launch lists, and how many it counts open.
    fn shown(&self) -> (usize, usize) {
        let store = self.dir.store();
        let listed = store.list_commitments(None).unwrap().commitments.len();
        (listed, store.list(None).open_commitments)
    }

    /// The meeting's revision in its own file and in the stored list.
    fn revisions(&self) -> (u64, u64) {
        let [_, list] = self.files();
        let list: serde_json::Value = serde_json::from_slice(&list).unwrap();
        let entries = list["meetings"].as_array().unwrap();
        let entry = entries.iter().find(|entry| entry["id"] == *self.id);
        (
            self.store.open_meeting(&self.id).unwrap().revision,
            entry.unwrap()["revision"].as_u64().unwrap(),
        )
    }
}

fn confirm(store: &Store, id: &str, action: usize) -> Result<CommitmentRecord, Error> {
    let meeting = store.open_meeting(id).unwrap();
    let (source, quoted_text) = action_note_source(&meeting, action);
    store.confirm_commitment(ConfirmCommitmentInput {
        meeting_id: id.into(),
        meeting_revision: meeting.revision,
        notes_revision: meeting.content.effective_notes_revision(),
        sources: vec![source],
        quoted_text,
        correction: CommitmentCorrection::default(),
    })
}

/// The list is refused after the meeting's file was written: what is said to
/// have failed is in neither file, and the same change works when tried again.
fn a_refused_list_changes_nothing(change: Change, after: (usize, usize)) {
    let rota = Rota::new(change);
    let before = rota.files();
    rota.store.fail_next_index_commit_for_test();
    assert_eq!(rota.make(change), Err(Error::Write));
    assert!(rota.files() == before, "{change:?} failed but was saved");
    assert_eq!(rota.shown(), (1, 1));
    assert!(!rota.store.holds_removed());

    rota.make(change).unwrap();
    assert_eq!(rota.shown(), after);
}

/// The file cannot be put back either: the change is saved, so that is what
/// is said. What is shown is read from the meeting's file and is right at
/// once. The stored list has the old revision until the meeting's next change.
fn a_change_that_stays_is_a_success(change: Change, after: (usize, usize)) {
    let rota = Rota::new(change);
    let (revision, _) = rota.revisions();
    rota.store.fail_next_index_commit_for_test();
    rota.store.refuse_undo_for_test();
    assert_eq!(rota.make(change), Ok(()));
    assert_eq!(rota.shown(), after);
    assert_eq!(rota.revisions(), (revision + 1, revision));

    // Another meeting's change writes the list, but not this entry.
    let other = fictional_content(1_796_100_000_000, &["Hello."], None);
    rota.store.keep("Pier lamps", other).unwrap();
    assert_eq!(rota.revisions(), (revision + 1, revision));
    assert_eq!(rota.shown(), after);

    if let Change::Remove = change {
        let undone = rota.store.undo_remove_commitment(&rota.kept.id).unwrap();
        assert!(matches!(
            undone,
            crate::meeting_history::CommitmentUndo::Restored { .. }
        ));
        assert_eq!(rota.shown(), (1, 1));
    } else {
        rota.store.rename(&rota.id, "Ferry crossings").unwrap();
        assert_eq!(rota.shown(), after);
    }
    assert_eq!(rota.revisions(), (revision + 2, revision + 2));
}

#[test]
fn a_confirmation_said_to_have_failed_is_not_saved() {
    a_refused_list_changes_nothing(Change::Confirm, (2, 2));
}

#[test]
fn an_update_said_to_have_failed_is_not_saved() {
    a_refused_list_changes_nothing(Change::Update, (1, 0));
}

#[test]
fn a_removal_said_to_have_failed_is_not_saved() {
    a_refused_list_changes_nothing(Change::Remove, (0, 0));
}

#[test]
fn a_confirmation_that_cannot_be_taken_back_is_said_to_be_saved() {
    a_change_that_stays_is_a_success(Change::Confirm, (2, 2));
}

#[test]
fn an_update_that_cannot_be_taken_back_is_said_to_be_saved() {
    a_change_that_stays_is_a_success(Change::Update, (1, 0));
}

#[test]
fn a_removal_that_cannot_be_taken_back_is_said_to_be_saved_and_has_undo() {
    a_change_that_stays_is_a_success(Change::Remove, (0, 0));
}
