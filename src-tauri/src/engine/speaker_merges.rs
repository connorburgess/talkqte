use super::*;

const STALE: &str = "This meeting has changed. Open its transcript and try again.";
const UNAVAILABLE: &str = "Those speakers can no longer be joined or split.";

impl Engine {
    /// Marks diarized speaker `from` as the same person as `into` in this
    /// session. Segments keep their own `speaker_id` and label, so undo is
    /// exact; the notebook, the transcript export and the meeting-notes
    /// request show the joined label (cue requests carry no speaker names).
    pub fn merge_session_speaker(
        &mut self,
        session: &str,
        from: u32,
        into: u32,
    ) -> Result<(), String> {
        if session != self.state.session {
            return Err(STALE.into());
        }
        if !self.heard_speaker(from) || !self.heard_speaker(into) {
            return Err("That speaker is no longer in this meeting.".into());
        }
        self.state.speaker_merges =
            crate::meeting_history::merge_speakers(&self.state.speaker_merges, from, into)
                .ok_or(UNAVAILABLE)?;
        self.record_speaker_edit();
        self.changed();
        Ok(())
    }

    /// Undoes `merge_session_speaker` for `from`.
    pub fn unmerge_session_speaker(&mut self, session: &str, from: u32) -> Result<(), String> {
        if session != self.state.session {
            return Err(STALE.into());
        }
        self.state.speaker_merges.remove(&from).ok_or(UNAVAILABLE)?;
        self.record_speaker_edit();
        self.changed();
        Ok(())
    }

    /// Keeps an ended notebook in step with merges changed on its kept
    /// meeting, so its next notes update cannot restore the old split.
    pub(crate) fn set_ended_speaker_merges(&mut self, merges: BTreeMap<u32, u32>) {
        if self.state.speaker_merges != merges {
            self.state.speaker_merges = merges;
            self.changed();
        }
    }

    fn heard_speaker(&self, speaker_id: u32) -> bool {
        self.meeting
            .iter()
            .any(|line| line.speaker_id == Some(speaker_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(e: &mut Engine, id: &str, speaker: u32, text: &str) {
        e.ingest_from(
            e.session(),
            LineOrigin::Application,
            Segment {
                end_ms: None,
                id: id.into(),
                at_ms: 1_000,
                speaker: "Speaker".into(),
                speaker_id: Some(speaker),
                text: text.into(),
            },
        )
        .unwrap();
    }

    fn live_with_three_speakers() -> Engine {
        let mut e = Engine::live();
        e.start().unwrap();
        e.set_sources(SessionSources::system_audio());
        e.advance(5_000);
        remote(&mut e, "a", 0, "Fictional opening about the orchard.");
        remote(&mut e, "b", 2, "Fictional follow-up from the same person.");
        remote(&mut e, "c", 1, "A different fictional voice.");
        e
    }

    #[test]
    fn a_merge_joins_labels_without_touching_lines_and_undo_restores_the_split() {
        let mut e = live_with_three_speakers();
        let session = e.state.session.clone();
        let before = serde_json::to_value(&e.state.transcript).unwrap();
        e.merge_session_speaker(&session, 2, 0).unwrap();
        assert_eq!(e.state.speaker_merges, BTreeMap::from([(2, 0)]));
        // Stored lines and their labels are unchanged.
        assert_eq!(serde_json::to_value(&e.state.transcript).unwrap(), before);
        e.end();
        let kept = e.keepable_meeting(false).unwrap();
        assert_eq!(kept.speaker_merges, BTreeMap::from([(2, 0)]));
        assert!(kept.transcript.iter().any(|l| l.speaker_id == Some(2)));

        e.unmerge_session_speaker(&session, 2).unwrap();
        assert!(e.state.speaker_merges.is_empty());
        assert!(e.unmerge_session_speaker(&session, 2).is_err());
    }

    #[test]
    fn merges_stay_flat_and_refuse_stale_or_unheard_speakers() {
        let mut e = live_with_three_speakers();
        let session = e.state.session.clone();
        e.merge_session_speaker(&session, 2, 0).unwrap();
        // Joining 0 into 1 carries 2 along, so every label resolves in one step.
        e.merge_session_speaker(&session, 0, 1).unwrap();
        assert_eq!(e.state.speaker_merges, BTreeMap::from([(0, 1), (2, 1)]));
        // Already one person.
        assert!(e.merge_session_speaker(&session, 1, 2).is_err());
        assert!(e.merge_session_speaker(&session, 1, 1).is_err());
        assert!(e.merge_session_speaker(&session, 1, 7).is_err());
        assert!(e.merge_session_speaker("previous", 1, 0).is_err());
        assert_eq!(e.state.speaker_merges, BTreeMap::from([(0, 1), (2, 1)]));
    }

    #[test]
    fn a_new_session_starts_without_merges() {
        let mut e = live_with_three_speakers();
        let session = e.state.session.clone();
        e.merge_session_speaker(&session, 2, 0).unwrap();
        e.end();
        e.start().unwrap();
        assert!(e.state.speaker_merges.is_empty());
    }

    /// The meeting-notes request text, built exactly as a send would build it.
    fn notes_request(e: &mut Engine) -> String {
        e.meeting_notes_input(false).unwrap().body()["messages"][0]["content"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn the_export_and_notes_request_follow_a_merge_a_rename_and_a_split() {
        let mut e = live_with_three_speakers();
        let session = e.state.session.clone();
        e.set_keep_meeting(true);
        e.end();
        let plain_export = e.markdown();
        let plain_request = notes_request(&mut e);
        assert!(plain_export.contains("Speaker 3: Fictional follow-up from the same person."));
        assert!(plain_request.contains("Speaker 3: Fictional follow-up from the same person."));

        // Merged: Speaker 3's line uses Speaker 1's label, as the notebook shows it.
        e.merge_session_speaker(&session, 2, 0).unwrap();
        for text in [e.markdown(), notes_request(&mut e)] {
            assert!(text.contains("Speaker 1: Fictional opening about the orchard."));
            assert!(text.contains("Speaker 1: Fictional follow-up from the same person."));
            assert!(text.contains("Speaker 2: A different fictional voice."));
            assert!(!text.contains("Speaker 3"));
        }

        // Renaming the merged speaker names both of its lines.
        e.rename_speaker(0, "Fictional Ines").unwrap();
        for text in [e.markdown(), notes_request(&mut e)] {
            assert!(text.contains("Fictional Ines: Fictional opening about the orchard."));
            assert!(text.contains("Fictional Ines: Fictional follow-up from the same person."));
            assert!(text.contains("Speaker 2: A different fictional voice."));
        }
        e.rename_speaker(0, "").unwrap();

        // Split restores the original labels exactly.
        e.unmerge_session_speaker(&session, 2).unwrap();
        assert_eq!(e.markdown(), plain_export);
        assert_eq!(notes_request(&mut e), plain_request);
        // Stored line-level speaker numbers never changed.
        let ids: Vec<_> = e.meeting.iter().map(|line| line.speaker_id).collect();
        assert_eq!(ids, vec![Some(0), Some(2), Some(1)]);
    }
}
