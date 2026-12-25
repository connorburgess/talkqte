use super::*;
use crate::speaker_name_suggestions::call_app::{self, SpeakingInterval, TimedLine};
use crate::speaker_name_suggestions::{Proposal, Source};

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

    /// Installs (at a prepared session's start) or clears (setting turned
    /// off, calendar disconnected) the prepared event's attendees for this
    /// session's speaker suggestions. Held in memory only; Stop clears them.
    pub fn set_speaker_attendees(
        &mut self,
        roster: Option<crate::speaker_name_suggestions::attendees::Roster>,
    ) {
        let before = self.speaker_suggestions.revision;
        self.speaker_suggestions.set_attendees(roster);
        if self.speaker_suggestions.revision != before {
            self.changed();
        }
    }

    /// Whether this session holds a prepared event's attendees.
    #[cfg(test)]
    pub(crate) fn holds_speaker_attendees(&self) -> bool {
        self.speaker_suggestions.has_attendees()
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
            if !proposal.shared_with.is_empty() {
                return Err(
                    "The call showed one name for several speakers. Rename manually.".into(),
                );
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

    /// Applies the side of an offer's matched attendee (**Teammate** for our
    /// side, **External** for theirs) as the speaker's label, never the
    /// attendee's name. Same checks as accepting a name; the offer is used up.
    pub fn respond_speaker_side(&mut self, session: &str, id: &str) -> Result<(), String> {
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
        if proposal.conflicted || !proposal.shared_with.is_empty() {
            return Err("This speaker's suggestion is unclear. Rename manually.".into());
        }
        let label = match proposal.side {
            Some(crate::speaker_name_suggestions::attendees::Side::Ours) => "Teammate",
            Some(crate::speaker_name_suggestions::attendees::Side::Theirs) => "External",
            None => return Err("This suggestion has no side to use.".into()),
        };
        self.rename_session_speaker(session, proposal.speaker_id, label)
    }

    /// Takes speaking intervals a call-app reader observed and offers names
    /// from them through the same confirmation as an introduction. Does
    /// nothing unless `enabled` (the person's `Settings::meet_speaker_names`,
    /// off by default) and a live session is running. No reader calls this
    /// yet. A line uses the end time its transcription provider reported;
    /// a line without one counts until the next remote line starts. Returns
    /// whether the offers changed.
    pub fn observe_call_app_speaking(
        &mut self,
        enabled: bool,
        intervals: Vec<SpeakingInterval>,
    ) -> bool {
        if !enabled
            || !self.state.live
            || self.state.status != Status::Running
            || self.live_stopping
        {
            return false;
        }
        self.speaker_suggestions.call_app.extend(intervals);
        let lines: Vec<TimedLine> = self
            .state
            .transcript
            .iter()
            .map(|line| TimedLine {
                id: &line.id,
                start_ms: line.at_ms,
                end_ms: line.end_ms,
                speaker_id: line.speaker_id,
            })
            .collect();
        let found = call_app::findings(self.speaker_suggestions.call_app.items(), &lines);
        let before = self.speaker_suggestions.revision;
        let transcript = &self.state.transcript;
        self.speaker_suggestions.apply_call_app(found, |id| {
            transcript
                .iter()
                .find(|line| line.id == id)
                .map(|line| Source {
                    id: line.id.clone(),
                    at_ms: line.at_ms,
                    text: line.text.clone(),
                })
        });
        let changed = self.speaker_suggestions.revision != before;
        if changed {
            self.changed();
        }
        changed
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
                end_ms: None,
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
    fn fictional_roster() -> crate::speaker_name_suggestions::attendees::Roster {
        use crate::speaker_name_suggestions::attendees::{
            clean_name, email_domain, Attendee, Roster,
        };
        let at = |name: &str, email: &str| Attendee {
            name: clean_name(name),
            domain: email_domain(email),
            is_self: false,
        };
        Roster::classify(
            Some("example.com"),
            vec![
                at("Ben Ortiz", "ben@example.com"),
                at("Cleo Ruiz", "cleo@example.org"),
            ],
        )
    }
    #[test]
    fn a_matched_side_applies_only_as_teammate_or_external_on_click() {
        let mut e = live();
        e.set_speaker_attendees(Some(fictional_roster()));
        let session = e.state.session.clone();
        ingest(
            &mut e,
            "b",
            Some(0),
            "My name is Ben.",
            LineOrigin::Application,
        );
        ingest(
            &mut e,
            "c",
            Some(1),
            "My name is Cleo.",
            LineOrigin::Application,
        );
        ingest(
            &mut e,
            "d",
            Some(2),
            "My name is Dana.",
            LineOrigin::Application,
        );
        let offers = pending(&e);
        assert_eq!(offers.len(), 3);
        // Nothing is applied without a click.
        assert!(e.state.speaker_names.is_empty());
        let ben = offers.iter().find(|p| p.speaker_id == 0).unwrap();
        let cleo = offers.iter().find(|p| p.speaker_id == 1).unwrap();
        let dana = offers.iter().find(|p| p.speaker_id == 2).unwrap();
        assert_eq!(ben.name, "Ben");
        e.respond_speaker_side(&session, &ben.id).unwrap();
        e.respond_speaker_side(&session, &cleo.id).unwrap();
        assert!(e.respond_speaker_side(&session, &dana.id).is_err());
        assert_eq!(e.state.speaker_names[&0], "Teammate");
        assert_eq!(e.state.speaker_names[&1], "External");
        assert!(!e.state.speaker_names.contains_key(&2));
        // Used up, and no attendee name was applied anywhere.
        assert!(e.respond_speaker_side(&session, &ben.id).is_err());
        assert!(e
            .state
            .transcript
            .iter()
            .all(|l| !l.speaker.contains("Ortiz") && !l.speaker.contains("Ruiz")));
        // Stop clears the attendees with the offers.
        e.begin_live_stop();
        assert!(!e.speaker_suggestions.has_attendees());
    }
    #[test]
    fn attendees_and_offers_never_reach_the_recovery_file_or_kept_meeting() {
        let mut e = live();
        e.set_speaker_attendees(Some(fictional_roster()));
        let session = e.state.session.clone();
        ingest(
            &mut e,
            "b",
            Some(0),
            "My name is Ben.",
            LineOrigin::Application,
        );
        ingest(
            &mut e,
            "c",
            Some(1),
            "My name is Cleo.",
            LineOrigin::Application,
        );
        ingest(
            &mut e,
            "x",
            Some(3),
            "Fictional reply.",
            LineOrigin::Application,
        );
        let offers = pending(&e);
        let ben = offers.iter().find(|p| p.speaker_id == 0).unwrap();
        e.respond_speaker_side(&session, &ben.id).unwrap();
        e.merge_session_speaker(&session, 3, 0).unwrap();
        // Cleo's offer is still open: suggestion state, never stored.
        assert!(pending(&e).iter().any(|p| p.speaker_id == 1));
        let so_far = serde_json::to_string(&e.meeting_so_far(false).unwrap()).unwrap();
        e.end();
        let kept = e.keepable_meeting(false).unwrap();
        assert_eq!(kept.speaker_names, BTreeMap::from([(0, "Teammate".into())]));
        assert_eq!(kept.speaker_merges, BTreeMap::from([(3, 0)]));
        let kept = serde_json::to_string(&kept).unwrap();
        for stored in [so_far, kept] {
            for absent in [
                "Ortiz",
                "Ruiz",
                "example.com",
                "example.org",
                "External",
                "attendee",
                "proposal",
                "side",
                "offer",
            ] {
                assert!(!stored.contains(absent), "{absent} was stored");
            }
        }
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

    // Google Meet evidence. Names, lines and tiles are fictional.

    fn remote(e: &mut Engine, id: &str, speaker: u32, at_ms: u64, text: &str) {
        let behind = at_ms.saturating_sub(e.state.elapsed_ms);
        e.advance(behind);
        e.ingest_from(
            e.session(),
            LineOrigin::Application,
            Segment {
                end_ms: None,
                id: id.into(),
                at_ms,
                speaker: "Speaker".into(),
                speaker_id: Some(speaker),
                text: text.into(),
            },
        )
        .unwrap();
    }
    fn meet(participant: &str, name: &str, start_ms: u64, end_ms: u64) -> SpeakingInterval {
        SpeakingInterval {
            participant: participant.into(),
            name: name.into(),
            start_ms,
            end_ms,
            own_tile: false,
            presentation: false,
        }
    }
    /// Four lines from `speaker`, three seconds apart, from `from`.
    fn talks(e: &mut Engine, prefix: &str, speaker: u32, from: u64) {
        for n in 0..4u64 {
            remote(
                e,
                &format!("{prefix}{n}"),
                speaker,
                from + n * 3_000,
                "A fictional update about the garden rota.",
            );
        }
    }

    #[test]
    fn meet_evidence_does_nothing_until_enabled_then_offers_and_confirms() {
        let mut e = live();
        talks(&mut e, "ada", 0, 10_000);
        let ada = || vec![meet("tile-ada", "Ada Park", 10_000, 22_000)];
        assert!(!crate::settings::Settings::default().meet_speaker_names);
        assert!(!e.observe_call_app_speaking(false, ada()));
        assert!(pending(&e).is_empty());
        assert!(e.speaker_suggestions.call_app.items().is_empty());

        assert!(e.observe_call_app_speaking(true, ada()));
        let p = pending(&e).remove(0);
        assert_eq!((p.speaker_id, p.name.as_str()), (0, "Ada Park"));
        assert_eq!(
            p.evidence,
            crate::speaker_name_suggestions::Evidence::CallApp
        );
        let cited: Vec<_> = p.sources.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(cited, ["ada0", "ada1", "ada2"]);
        // Nothing is renamed until the person confirms.
        assert!(e.state.transcript.iter().all(|l| l.speaker == "Speaker 1"));
        // Repeating the same evidence changes nothing.
        assert!(!e.observe_call_app_speaking(true, ada()));

        let session = e.state.session.clone();
        e.respond_speaker_name(&session, &p.id, true).unwrap();
        assert!(e.state.transcript.iter().all(|l| l.speaker == "Ada Park"));
        assert!(e.state.user_name.is_none());
        // After confirmation a renamed tile is ignored.
        assert!(
            !e.observe_call_app_speaking(true, vec![meet("tile-ada", "Guest 7", 22_000, 40_000)])
        );
        assert!(pending(&e).is_empty());
        assert!(e.state.transcript.iter().all(|l| l.speaker == "Ada Park"));
    }

    #[test]
    fn a_room_tile_for_two_speakers_cannot_be_accepted() {
        let mut e = live();
        talks(&mut e, "r", 1, 10_000);
        talks(&mut e, "q", 2, 30_000);
        e.observe_call_app_speaking(true, vec![meet("tile-room", "Room 4B", 10_000, 45_000)]);
        let offers = pending(&e);
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].shared_with, [2]);
        assert_eq!(offers[1].shared_with, [1]);
        let session = e.state.session.clone();
        assert!(e
            .respond_speaker_name(&session, &offers[0].id, true)
            .is_err());
        assert!(e.state.transcript.iter().all(|l| l.speaker != "Room 4B"));
        // Dismissing one leaves the other for the person to handle.
        e.respond_speaker_name(&session, &offers[0].id, false)
            .unwrap();
        assert_eq!(pending(&e).len(), 1);
    }

    #[test]
    fn meet_and_an_introduction_that_disagree_conflict() {
        let mut e = live();
        remote(&mut e, "intro", 0, 10_000, "My name is River.");
        talks(&mut e, "ada", 0, 13_000);
        e.observe_call_app_speaking(true, vec![meet("tile-ada", "Ada Park", 10_000, 25_000)]);
        let p = pending(&e).remove(0);
        assert!(p.conflicted);
        assert_eq!(p.sources.len(), 2);
        let session = e.state.session.clone();
        assert!(e.respond_speaker_name(&session, &p.id, true).is_err());
    }

    #[test]
    fn a_tile_renamed_before_confirmation_conflicts() {
        let mut e = live();
        talks(&mut e, "ada", 0, 10_000);
        e.observe_call_app_speaking(true, vec![meet("tile-ada", "Guest 7", 10_000, 22_000)]);
        assert_eq!(pending(&e)[0].name, "Guest 7");
        talks(&mut e, "more", 0, 22_000);
        assert!(
            e.observe_call_app_speaking(true, vec![meet("tile-ada", "Ada Park", 22_000, 34_000)])
        );
        assert!(pending(&e)[0].conflicted);
    }

    #[test]
    fn provider_end_times_let_the_newest_line_count_and_stay_private() {
        let mut e = live();
        for n in 0..3u64 {
            let at_ms = 10_000 + n * 4_000;
            e.advance(at_ms.saturating_sub(e.state.elapsed_ms));
            e.ingest_from(
                e.session(),
                LineOrigin::Application,
                Segment {
                    end_ms: Some(at_ms + 3_000),
                    id: format!("ada{n}"),
                    at_ms,
                    speaker: "Speaker".into(),
                    speaker_id: Some(0),
                    text: "A fictional update about the garden rota.".into(),
                },
            )
            .unwrap();
        }
        assert_eq!(e.state.transcript[2].end_ms, Some(21_000));
        // With ends from the provider, all three lines count at once; without
        // them the newest would wait and two lines would not be enough.
        assert!(
            e.observe_call_app_speaking(true, vec![meet("tile-ada", "Ada Park", 10_000, 22_000)])
        );
        assert_eq!(pending(&e)[0].sources.len(), 3);
        // Live snapshots still omit local playback end metadata.
        let line = serde_json::to_value(&e.state.transcript[0]).unwrap();
        assert!(line.get("endMs").is_none() && line.get("end_ms").is_none());
        let snapshot = serde_json::to_value(&e.state).unwrap();
        assert!(snapshot["transcript"]
            .as_array()
            .unwrap()
            .iter()
            .all(|line| line.get("endMs").is_none()));
    }

    #[test]
    fn manual_name_dismissal_and_stop_win_over_meet_evidence() {
        for boundary in ["manual", "dismiss", "stop"] {
            let mut e = live();
            talks(&mut e, "ada", 0, 10_000);
            let ada = || vec![meet("tile-ada", "Ada Park", 10_000, 22_000)];
            e.observe_call_app_speaking(true, ada());
            let p = pending(&e).remove(0);
            let session = e.state.session.clone();
            match boundary {
                "manual" => e.rename_speaker(0, "Avery").unwrap(),
                "dismiss" => e.respond_speaker_name(&session, &p.id, false).unwrap(),
                "stop" => e.begin_live_stop(),
                _ => unreachable!(),
            }
            assert!(!e.observe_call_app_speaking(true, ada()), "{boundary}");
            assert!(pending(&e).is_empty(), "{boundary}");
            assert!(
                e.respond_speaker_name(&session, &p.id, true).is_err(),
                "{boundary}"
            );
            if boundary == "stop" {
                assert!(e.speaker_suggestions.call_app.items().is_empty());
            }
        }
    }

    #[test]
    fn turning_off_attendees_clears_sides_and_keeps_domains_out_of_snapshots_and_storage() {
        use crate::speaker_name_suggestions::attendees::{
            clean_name, email_domain, Attendee, Roster, Side,
        };
        let mut e = live();
        let at = |name: &str, email: &str| Attendee {
            name: clean_name(name),
            domain: email_domain(email),
            is_self: false,
        };
        e.set_speaker_attendees(Some(Roster::classify(
            Some("northwind.example"),
            vec![
                at("Ada Park", "ada@northwind.example"),
                at("Samira Chen", "samira@contoso.example"),
            ],
        )));
        let session = e.state.session.clone();
        ingest(
            &mut e,
            "a",
            Some(0),
            "My name is Ada.",
            LineOrigin::Application,
        );
        ingest(
            &mut e,
            "s",
            Some(1),
            "My name is Samira.",
            LineOrigin::Application,
        );
        let offers = pending(&e);
        assert_eq!(offers[0].side, Some(Side::Ours));
        assert_eq!(offers[1].side, Some(Side::Theirs));

        // Turning off the attendee setting removes pending sides and rejects side apply,
        // while keeping the spoken name offers intact.
        e.set_speaker_attendees(None);
        assert!(!e.speaker_suggestions.has_attendees());
        let offers_after = pending(&e);
        assert_eq!(offers_after.len(), 2);
        assert!(offers_after.iter().all(|p| p.side.is_none()));
        assert!(e
            .respond_speaker_side(&session, &offers_after[0].id)
            .is_err());

        // Companion cue snapshot, recovery file, and kept meeting never carry
        // attendee surnames or domains.
        let companion = serde_json::to_string(&e.cue_snapshot()).unwrap();
        let so_far = serde_json::to_string(&e.meeting_so_far(false).unwrap()).unwrap();
        e.end();
        let kept = serde_json::to_string(&e.keepable_meeting(false).unwrap()).unwrap();
        for payload in [companion, so_far, kept] {
            for absent in ["Park", "Chen", "northwind.example", "contoso.example"] {
                assert!(!payload.contains(absent), "{absent} leaked");
            }
        }
    }

    /// The whole path from a window to an offer, with a tree shaped as the
    /// reader's untested guess expects (`meet_names::assumed`): a name that
    /// was read is offered with its evidence and applied only on Use name.
    #[test]
    fn a_name_read_from_a_call_window_is_only_offered_never_applied_by_itself() {
        use crate::meet_names::assumed::fixtures::{call, tile};
        use crate::meet_names::{assumed, intervals::Tracker, read, READ};
        let go = std::sync::atomic::AtomicBool::new(false);
        let mut e = live();
        talks(&mut e, "ada", 0, 10_000);
        let mut tracker = Tracker::default();
        let mut offered = false;
        // Two readings a second, as the session reader would take them.
        for at_ms in (10_000..=22_000).step_by(500) {
            let window = call(vec![tile("Ada Park", true), tile("You", false)]);
            let tiles = assumed::tiles(&read(window, &READ, &go).unwrap());
            let intervals = tracker.observe(at_ms, &tiles);
            // Off, as it is by default: the readings change nothing.
            assert!(!e.observe_call_app_speaking(false, intervals.clone()));
            offered |= e.observe_call_app_speaking(true, intervals);
        }
        assert!(offered);
        let p = pending(&e).remove(0);
        assert_eq!((p.speaker_id, p.name.as_str()), (0, "Ada Park"));
        assert_eq!(
            p.evidence,
            crate::speaker_name_suggestions::Evidence::CallApp
        );
        assert!(e.state.transcript.iter().all(|l| l.speaker == "Speaker 1"));
        let session = e.state.session.clone();
        e.respond_speaker_name(&session, &p.id, false).unwrap();
        assert!(e.state.transcript.iter().all(|l| l.speaker == "Speaker 1"));
    }
}
