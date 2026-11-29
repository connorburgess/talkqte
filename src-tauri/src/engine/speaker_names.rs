use super::*;
use crate::speaker_name_suggestions::Proposal;

impl Engine {
    pub fn speaker_name_proposals(&self, session: &str) -> Result<Vec<Proposal>, String> {
        if session != self.state.session {
            return Err("This meeting has changed. Open its transcript and try again.".into());
        }
        // Stop may still be draining capture while the main snapshot says
        // Running. Reads become empty; decisions still reject below.
        if !self.state.live || self.state.status != Status::Running || self.live_stopping {
            return Ok(Vec::new());
        }
        Ok(self
            .speaker_suggestions
            .list()
            .into_iter()
            .filter(|p| self.speaker_proposal_sources_current(p))
            .collect())
    }

    fn check_speaker_proposal_session(&self, session: &str) -> Result<(), String> {
        if session != self.state.session
            || !self.state.live
            || self.state.status != Status::Running
            || self.live_stopping
        {
            return Err("This meeting has changed. Open its transcript and try again.".into());
        }
        Ok(())
    }

    fn speaker_proposal_sources_current(&self, proposal: &Proposal) -> bool {
        !self.state.speaker_names.contains_key(&proposal.speaker_id)
            && proposal.sources.iter().all(|source| {
                self.state.transcript.iter().any(|line| {
                    line.id == source.id
                        && line.at_ms == source.at_ms
                        && line.text == source.text
                        && line.speaker_id == Some(proposal.speaker_id)
                })
            })
    }

    pub fn respond_speaker_name(
        &mut self,
        session: &str,
        id: &str,
        accept: bool,
    ) -> Result<(), String> {
        self.check_speaker_proposal_session(session)?;
        if id.is_empty() || id.len() > 20 || !id.bytes().all(|c| c.is_ascii_digit()) {
            return Err("That name suggestion is no longer available.".into());
        }
        let proposal = self
            .speaker_suggestions
            .find(id)
            .ok_or("That name suggestion is no longer available.")?;
        if !self.speaker_proposal_sources_current(&proposal) {
            self.speaker_suggestions.decide(proposal.speaker_id);
            self.changed();
            return Err("That name suggestion is no longer available.".into());
        }
        if accept {
            if proposal.conflicted {
                return Err("Different names appear for this speaker. Rename manually.".into());
            }
            // This path also consumes the proposal and advances its decision
            // epoch. No window between validation and rename under Engine lock.
            self.rename_session_speaker(session, proposal.speaker_id, &proposal.name)?;
        } else {
            self.speaker_suggestions.decide(proposal.speaker_id);
            self.changed();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn live() -> Engine {
        let mut e = Engine::live();
        e.start().unwrap();
        e.set_sources(SessionSources::both((
            "Fictional Call",
            "fictional-selection",
        )));
        e.advance(10_000);
        e
    }
    fn ingest(e: &mut Engine, id: &str, speaker: Option<u32>, text: &str, origin: LineOrigin) {
        e.ingest_from(
            e.session(),
            origin,
            Segment {
                id: id.into(),
                at_ms: 1_000,
                speaker: "Speaker".into(),
                speaker_id: speaker,
                text: text.into(),
            },
        )
        .unwrap();
    }
    fn pending(e: &Engine) -> Vec<Proposal> {
        e.speaker_name_proposals(&e.state.session).unwrap()
    }
    #[test]
    fn confirmation_changes_all_lines_not_user_identity_or_cue_scope() {
        let mut e = live();
        ingest(
            &mut e,
            "before",
            Some(0),
            "A fictional greenhouse update.",
            LineOrigin::Application,
        );
        ingest(
            &mut e,
            "intro",
            Some(0),
            "My name is River.",
            LineOrigin::Application,
        );
        let p = pending(&e).remove(0);
        let session = e.state.session.clone();
        assert_eq!(p.sources[0].id, "intro");
        assert_eq!(e.state.transcript[0].speaker, "Speaker 1");
        let revision = e.state.speaker_name_revision;
        e.advance(11_000);
        assert_eq!(e.state.speaker_name_revision, revision);
        e.respond_speaker_name(&session, &p.id, true).unwrap();
        assert!(e.state.transcript.iter().all(|l| l.speaker == "River"));
        assert!(e.meeting.iter().all(|l| l.speaker == "River"));
        assert!(e.state.user_name.is_none());
        assert!(pending(&e).is_empty());
        assert!(e.respond_speaker_name(&session, &p.id, true).is_err());
        let companion = serde_json::to_value(e.cue_snapshot()).unwrap();
        assert!(companion.get("speakerNameRevision").is_none());
        assert!(!companion.to_string().contains("My name is River"));
    }
    #[test]
    fn manual_reset_dismiss_correction_conflict_stop_and_replacement_win() {
        for boundary in [
            "manual",
            "reset",
            "dismiss",
            "correction",
            "conflict",
            "stop",
            "replace",
        ] {
            let mut e = live();
            ingest(
                &mut e,
                "intro",
                Some(0),
                "My name is River.",
                LineOrigin::Application,
            );
            let p = pending(&e).remove(0);
            let session = e.state.session.clone();
            match boundary {
                "manual" => e.rename_speaker(0, "Avery").unwrap(),
                "reset" => e.rename_speaker(0, "").unwrap(),
                "dismiss" => e.respond_speaker_name(&session, &p.id, false).unwrap(),
                "correction" => ingest(
                    &mut e,
                    "corrected",
                    Some(0),
                    "Actually, my name is Avery.",
                    LineOrigin::Application,
                ),
                "conflict" => ingest(
                    &mut e,
                    "conflict",
                    Some(0),
                    "My name is Avery.",
                    LineOrigin::Application,
                ),
                "stop" => e.begin_live_stop(),
                "replace" => {
                    e.end();
                    e.start().unwrap();
                    e.set_sources(SessionSources::system_audio());
                    e.advance(10_000);
                    ingest(
                        &mut e,
                        "replacement-intro",
                        Some(0),
                        "My name is Kai.",
                        LineOrigin::Application,
                    );
                }
                _ => unreachable!(),
            }
            assert!(
                e.respond_speaker_name(&session, &p.id, true).is_err(),
                "{boundary}"
            );
            assert_ne!(
                e.state.speaker_names.get(&0).map(String::as_str),
                Some("River")
            );
            if matches!(boundary, "reset" | "dismiss" | "manual") {
                ingest(
                    &mut e,
                    "repeat",
                    Some(0),
                    "My name is River.",
                    LineOrigin::Application,
                );
                assert!(pending(&e).is_empty());
            }
        }
    }
    #[test]
    fn wrong_channel_unknown_id_and_removed_or_changed_sources_never_rename() {
        for origin in [LineOrigin::Microphone, LineOrigin::Application] {
            let mut e = live();
            ingest(&mut e, "unknown", None, "My name is River.", origin);
            assert!(pending(&e).is_empty());
        }
        let mut e = live();
        ingest(
            &mut e,
            "mic",
            Some(0),
            "My name is River.",
            LineOrigin::Microphone,
        );
        assert!(pending(&e).is_empty());
        for mutation in ["text", "speaker", "time", "removed"] {
            let mut e = live();
            ingest(
                &mut e,
                "intro",
                Some(0),
                "My name is River.",
                LineOrigin::Application,
            );
            let p = pending(&e).remove(0);
            let session = e.state.session.clone();
            match mutation {
                "text" => e.state.transcript[0].text = "Other words.".into(),
                "speaker" => e.state.transcript[0].speaker_id = Some(1),
                "time" => e.state.transcript[0].at_ms += 1,
                "removed" => e.state.transcript.clear(),
                _ => unreachable!(),
            }
            assert!(e.respond_speaker_name(&session, &p.id, true).is_err());
            assert!(e.state.speaker_names.is_empty());
        }
    }
    #[test]
    fn truncation_retires_before_publication_and_processing_off_keeps_local_offer() {
        let mut e = live();
        ingest(
            &mut e,
            "intro",
            Some(0),
            "My name is River.",
            LineOrigin::Application,
        );
        let p = pending(&e).remove(0);
        let session = e.state.session.clone();
        e.revoke_processing();
        assert_eq!(pending(&e).len(), 1);
        // Fill directly to exercise the production bounded consume eviction,
        // without a quadratic 50k-line test ingestion loop.
        e.state
            .transcript
            .resize(MAX_TRANSCRIPT_SEGMENTS, e.state.transcript[0].clone());
        ingest(
            &mut e,
            "next",
            Some(1),
            "A fictional next line.",
            LineOrigin::Application,
        );
        assert!(pending(&e).is_empty());
        assert!(e.respond_speaker_name(&session, &p.id, true).is_err());
    }
}
