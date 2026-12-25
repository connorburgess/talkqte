use super::*;

impl Engine {
    /// Marks or unmarks one line of the running session, for the notebook's
    /// Marks list. Held in memory for this session only: marks are not part of
    /// the saved meeting, its recovery copy, an export or any request.
    ///
    /// Asking again for what already holds changes nothing, and neither does
    /// unmarking a line that has gone.
    pub fn mark_transcript_line(
        &mut self,
        session: &str,
        id: &str,
        marked: bool,
    ) -> Result<(), String> {
        if session != self.state.session || !self.takes_marks() {
            return Err("This meeting has changed. Open its transcript and try again.".into());
        }
        let changed = if marked {
            if !self.can_mark(id) {
                return Err("That line is no longer in this session.".into());
            }
            self.state.marked_lines.insert(id.into())
        } else {
            self.state.marked_lines.remove(id)
        };
        if changed {
            self.changed();
        }
        Ok(())
    }

    /// Drops the mark of every line that can no longer be marked: one now
    /// taken for an echo, removed, or past the transcript's bound, and all of
    /// them once the session is over. `changed` runs this, so no mark outlives
    /// its line in what is published, and a later line with the same ID starts
    /// without one.
    pub(super) fn drop_stale_marks(&mut self) {
        if self.state.marked_lines.is_empty() {
            return;
        }
        let mut marks = std::mem::take(&mut self.state.marked_lines);
        if self.takes_marks() {
            marks.retain(|id| self.can_mark(id));
            self.state.marked_lines = marks;
        }
    }

    /// Whether the session's lines can be marked. Lines still arrive, and can
    /// be marked, while a session is stopping.
    fn takes_marks(&self) -> bool {
        self.state.live && self.state.status == Status::Running
    }

    /// Whether the notebook shows `id` as an ordinary line: a transcript line,
    /// or a likely echo the person kept as theirs.
    fn can_mark(&self, id: &str) -> bool {
        self.seen_ids.contains(id)
            || self.state.sources.as_ref().is_some_and(|sources| {
                sources
                    .echoes
                    .iter()
                    .any(|echo| echo.kept && echo.line.id == id)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL_LINE: &str = "The fictional greenhouse valve needs a new seal before Tuesday";

    fn hear(e: &mut Engine, origin: LineOrigin, id: &str, at_ms: u64, text: &str) {
        let line = Segment {
            end_ms: None,
            id: id.into(),
            at_ms,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: text.into(),
        };
        let taken = e.ingest_from(e.session(), origin, line);
        assert!(
            taken.is_ok() || taken == Err(ECHO_DROPPED.into()),
            "{taken:?}"
        );
    }

    /// A call with two of the person's own lines, "a" and "b".
    fn two_lines() -> Engine {
        let mut e = Engine::live();
        e.start().unwrap();
        e.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
        e.advance(100_000);
        let you = LineOrigin::Microphone;
        hear(&mut e, you, "a", 10_000, "I can water the orchard.");
        hear(&mut e, you, "b", 20_000, "The pots arrive next week.");
        e
    }

    fn mark(e: &mut Engine, id: &str, marked: bool) -> Result<(), String> {
        let session = e.state.session.clone();
        e.mark_transcript_line(&session, id, marked)
    }

    /// The marks as the notebook receives them.
    fn marks(e: &Engine) -> Vec<String> {
        let state = serde_json::to_value(&e.state).unwrap();
        state
            .get("markedLines")
            .map_or(vec![], |ids| serde_json::from_value(ids.clone()).unwrap())
    }

    #[test]
    fn a_line_is_marked_and_unmarked_and_asking_twice_changes_nothing() {
        let mut e = two_lines();
        mark(&mut e, "b", true).unwrap();
        mark(&mut e, "a", true).unwrap();
        assert_eq!(marks(&e), ["a", "b"]);
        let revision = e.state.revision;
        mark(&mut e, "a", true).unwrap();
        assert_eq!((marks(&e).len(), e.state.revision), (2, revision));

        mark(&mut e, "a", false).unwrap();
        assert_eq!(marks(&e), ["b"]);
        let revision = e.state.revision;
        mark(&mut e, "a", false).unwrap();
        mark(&mut e, "never-heard", false).unwrap();
        assert_eq!((marks(&e), e.state.revision), (vec!["b".into()], revision));
    }

    #[test]
    fn another_session_an_unknown_line_and_an_ended_session_are_refused() {
        let mut e = two_lines();
        mark(&mut e, "a", true).unwrap();
        assert!(e.mark_transcript_line("previous", "b", true).is_err());
        assert!(e.mark_transcript_line("previous", "a", false).is_err());
        assert!(mark(&mut e, "never-heard", true).is_err());
        assert_eq!(marks(&e), ["a"]);
        e.end();
        assert!(mark(&mut e, "b", true).is_err());
    }

    #[test]
    fn a_likely_echo_can_be_marked_only_once_kept_and_loses_its_mark_when_removed() {
        let mut e = two_lines();
        hear(&mut e, LineOrigin::Application, "c", 30_000, CALL_LINE);
        hear(&mut e, LineOrigin::Microphone, "echo", 30_200, CALL_LINE);
        assert!(mark(&mut e, "echo", true).is_err());
        e.resolve_echo("echo", true).unwrap();
        mark(&mut e, "echo", true).unwrap();
        mark(&mut e, "c", true).unwrap();
        assert_eq!(marks(&e), ["c", "echo"]);
        e.resolve_echo("echo", false).unwrap();
        assert_eq!(marks(&e), ["c"]);
    }

    #[test]
    fn a_marked_line_that_becomes_a_likely_echo_loses_its_mark_for_good() {
        let mut e = two_lines();
        hear(&mut e, LineOrigin::Microphone, "early", 30_000, CALL_LINE);
        mark(&mut e, "early", true).unwrap();
        mark(&mut e, "a", true).unwrap();
        // The call's own line arrives after its copy from the speakers.
        hear(&mut e, LineOrigin::Application, "c", 30_000, CALL_LINE);
        let echoes = &e.state.sources.as_ref().unwrap().echoes;
        assert_eq!(echoes[0].line.id, "early");
        assert_eq!(marks(&e), ["a"]);
        // "It was me" brings the line back, not its mark.
        e.resolve_echo("early", true).unwrap();
        assert_eq!(marks(&e), ["a"]);
    }

    #[test]
    fn the_oldest_line_loses_its_mark_when_dropped_and_its_id_starts_unmarked() {
        let mut e = Engine::live();
        e.start().unwrap();
        e.advance(20_000);
        for index in 0..MAX_TRANSCRIPT_SEGMENTS {
            let id = format!("w{index}");
            hear(&mut e, LineOrigin::Microphone, &id, 9_000, "Noted.");
        }
        mark(&mut e, "w0", true).unwrap();
        mark(&mut e, "w1", true).unwrap();
        hear(&mut e, LineOrigin::Microphone, "next", 9_000, "Noted.");
        assert_eq!(marks(&e), ["w1"]);
        hear(&mut e, LineOrigin::Microphone, "w0", 9_000, "Other words.");
        assert!(marks(&e).is_empty());
    }

    #[test]
    fn marks_end_with_the_session_and_a_new_or_resumed_one_starts_with_none() {
        let mut e = two_lines();
        mark(&mut e, "a", true).unwrap();
        // Lines can still be marked while capture closes.
        e.begin_live_stop();
        mark(&mut e, "b", true).unwrap();
        assert_eq!(marks(&e), ["a", "b"]);
        e.end();
        assert!(marks(&e).is_empty());

        let point = e.resume_point(None, false).unwrap();
        let mut resumed = Engine::live();
        resumed.continue_sessions_from(&e);
        resumed.start().unwrap();
        resumed.continue_meeting(point);
        assert!(marks(&resumed).is_empty());

        // The same line IDs in the same engine's next session.
        let mut e = two_lines();
        mark(&mut e, "a", true).unwrap();
        e.end();
        e.start().unwrap();
        e.advance(100_000);
        let you = LineOrigin::Microphone;
        hear(&mut e, you, "a", 10_000, "Different fictional words.");
        assert!(marks(&e).is_empty());
    }

    #[test]
    fn renaming_or_joining_speakers_keeps_marks() {
        let mut e = two_lines();
        for (id, speaker) in [("s0", 0), ("s1", 1)] {
            let line = Segment {
                end_ms: None,
                id: id.into(),
                at_ms: 40_000,
                speaker: "Speaker".into(),
                speaker_id: Some(speaker),
                text: format!("Fictional delivery update number {speaker}."),
            };
            e.ingest_from(e.session(), LineOrigin::Application, line)
                .unwrap();
        }
        mark(&mut e, "s1", true).unwrap();
        let session = e.state.session.clone();
        e.rename_speaker(1, "Fictional Ines").unwrap();
        e.merge_session_speaker(&session, 1, 0).unwrap();
        assert_eq!(marks(&e), ["s1"]);
    }

    #[test]
    fn the_companion_never_receives_marks() {
        let mut e = two_lines();
        e.set_companion_transcript_peek(true).unwrap();
        let before = serde_json::to_value(e.cue_snapshot()).unwrap();
        assert!(before["transcriptPeek"].is_array());
        mark(&mut e, "a", true).unwrap();
        let mut after = serde_json::to_value(e.cue_snapshot()).unwrap();
        after["revision"] = before["revision"].clone();
        assert_eq!(after, before);
    }

    #[test]
    fn the_saved_meeting_export_and_notes_request_are_the_same_with_and_without_marks() {
        let results = [false, true].map(|with_marks| {
            let mut e = two_lines();
            // What differs between any two sessions.
            e.started_at_ms = 1_796_000_000_000;
            e.recording_id = "fictional-recording".into();
            hear(&mut e, LineOrigin::Application, "c", 30_000, CALL_LINE);
            hear(&mut e, LineOrigin::Microphone, "echo", 30_200, CALL_LINE);
            e.resolve_echo("echo", true).unwrap();
            if with_marks {
                mark(&mut e, "a", true).unwrap();
                mark(&mut e, "echo", true).unwrap();
                assert_eq!(marks(&e).len(), 2);
            }
            let saved = |content: Option<crate::meeting_history::Content>| {
                let mut content = content.unwrap();
                content.cue_outcome_history = None;
                serde_json::to_string(&content).unwrap()
            };
            e.set_keep_meeting(true);
            let running = saved(e.meeting_so_far(true));
            e.end();
            let request = e.meeting_notes_input(true).unwrap().body().to_string();
            (
                running,
                saved(e.keepable_meeting(true)),
                e.markdown(),
                request,
            )
        });
        assert!(results[0].1.contains("I can water the orchard."));
        assert_eq!(results[0], results[1]);
    }
}
