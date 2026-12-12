//! The agenda time check (ROADMAP U12, [design](../../../docs/agenda-time-check.md)):
//! near the end of a calendar meeting, one card says how much time is left
//! and how many Focus lines have not been raised. A timer, not a transcript
//! line, raises it, so it works the same with and without a cue model. No
//! model is asked and nothing leaves the device: the card holds Focus
//! lines, so it never goes into a model request or a kept meeting's record.
use super::*;

/// Off until the card has a coverage signal that passes a blind check. The
/// word match said Focus lines were "not raised" when a meeting had covered
/// them in other words, and a blind replay rated all 17 cards it raised as
/// distracting (PR #815). While this is false the card never fires and
/// Settings hides its switch; the stored `timeCheckOn` choice is left as it
/// is, so a person who never turned it off still has it on once this opens.
pub const TIME_CHECK_ENABLED: bool = false;

/// No card for a meeting scheduled shorter than this.
const MIN_MEETING_MS: u64 = 20 * 60_000;
/// Meetings this long or longer get the card at `LONG_LEAD_MS` left.
const LONG_MEETING_MS: u64 = 40 * 60_000;
const LONG_LEAD_MS: u64 = 10 * 60_000;
/// Shorter meetings get it at a quarter of their length left (whole
/// minutes, rounded down), never less than this.
const MIN_LEAD_MS: u64 = 5 * 60_000;
/// How long after the trigger point the card may still show. Past it, the
/// card is skipped, never shown late.
const WINDOW_MS: u64 = 3 * 60_000;
/// No card in a session's first ten minutes: someone who joins late has
/// not had the chance to raise anything.
const QUIET_START_MS: u64 = 10 * 60_000;

/// A calendar meeting's scheduled start and end, in milliseconds since
/// 1970, as captured at Start. Held in memory for the session only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeetingWindow {
    start_ms: u64,
    end_ms: u64,
}

impl MeetingWindow {
    /// The window for a meeting from `start_epoch_s` to `end_epoch_s`, or
    /// None when the times are not a meeting.
    pub fn from_epoch_s(start_epoch_s: i64, end_epoch_s: i64) -> Option<Self> {
        let start = u64::try_from(start_epoch_s).ok()?.checked_mul(1_000)?;
        let end = u64::try_from(end_epoch_s).ok()?.checked_mul(1_000)?;
        (start > 0 && end > start).then_some(Self {
            start_ms: start,
            end_ms: end,
        })
    }

    /// How long before the end the card is due; None for a short meeting.
    fn lead_ms(&self) -> Option<u64> {
        let length = self.end_ms - self.start_ms;
        if length < MIN_MEETING_MS {
            return None;
        }
        Some(if length >= LONG_MEETING_MS {
            LONG_LEAD_MS
        } else {
            (length / 4 / 60_000 * 60_000).max(MIN_LEAD_MS)
        })
    }

    /// The time left when `now_ms` is inside the card's window, which opens
    /// at the trigger point and closes three minutes later, never after the
    /// meeting's end.
    fn left_in_window(&self, now_ms: u64) -> Option<u64> {
        let lead = self.lead_ms()?;
        let trigger = self.end_ms - lead;
        let close = trigger.saturating_add(WINDOW_MS).min(self.end_ms);
        (trigger..close)
            .contains(&now_ms)
            .then(|| self.end_ms - now_ms)
    }
}

/// The focus-coverage cards a session showed, carried into the session that
/// resumes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusCardsShown {
    pub time_check: bool,
    pub still_open: bool,
}

/// The card's statement: the time left, rounded up to the minute, and how
/// many Focus lines no line has used. "Raised", not "covered": the check is
/// a word match, so it can tell a topic was not named, not that it was
/// settled.
fn statement(left_ms: u64, open: usize, total: usize) -> String {
    let minutes = left_ms.div_ceil(60_000);
    if total == 1 {
        format!("{minutes} min left · your focus line not raised yet")
    } else if open == total {
        format!("{minutes} min left · none of your {total} focus lines raised yet")
    } else {
        format!("{minutes} min left · {open} of {total} focus lines not raised yet")
    }
}

impl Engine {
    /// The calendar meeting this session starts from, or None. Set before
    /// `start`; a session without one never shows the card.
    pub fn set_meeting_window(&mut self, window: Option<MeetingWindow>) {
        self.meeting_window = window;
    }

    pub fn meeting_window(&self) -> Option<MeetingWindow> {
        self.meeting_window
    }

    /// Which focus-coverage cards this session already showed: the time
    /// check and Still open. A resumed session carries both over, so a
    /// meeting gets one such card.
    pub fn focus_cards_shown(&self) -> FocusCardsShown {
        FocusCardsShown {
            time_check: self.time_check_shown,
            still_open: self.still_open_shown,
        }
    }

    /// Continues a meeting's end and its focus-coverage cards from the
    /// session it resumes.
    pub(crate) fn continue_time_check(
        &mut self,
        window: Option<MeetingWindow>,
        shown: FocusCardsShown,
    ) {
        if self.meeting_window.is_none() {
            self.meeting_window = window;
        }
        self.time_check_shown |= shown.time_check;
        self.still_open_shown |= shown.still_open;
    }

    /// Whether the time check may fire at all: `TIME_CHECK_ENABLED`, which
    /// tests can override to run the logic behind it.
    fn time_check_enabled(&self) -> bool {
        #[cfg(test)]
        if self.time_check_gate_open {
            return true;
        }
        TIME_CHECK_ENABLED
    }

    /// Turns the time check on or off: the person's choice in Settings.
    pub fn set_time_check(&mut self, on: bool) {
        self.state.time_check = on;
        self.changed();
    }

    fn epoch_now_ms(&self) -> u64 {
        #[cfg(test)]
        if let Some(start) = self.fake_epoch_ms {
            return start + self.state.elapsed_ms;
        }
        history::now_ms()
    }

    /// Checked on every clock tick, like the live list's poll.
    pub(super) fn poll_time_check(&mut self) {
        let now = self.epoch_now_ms();
        self.maybe_time_check(now);
    }

    /// Raises the card once per meeting when every condition holds. While
    /// the person cannot take it in (another cue, the pause after one, a
    /// turn of their own) it waits; once the window closes it is skipped.
    fn maybe_time_check(&mut self, now_epoch_ms: u64) {
        if !self.time_check_enabled()
            || !self.state.time_check
            || self.time_check_shown
            // One focus-coverage card per meeting: after an early wrap-up
            // showed Still open, the time check does not follow it.
            || self.still_open_shown
            || self.state.status != Status::Running
            || self.live_stopping
            || self.state.cues_paused
            || self.state.cue.is_some()
        {
            return;
        }
        let Some(left_ms) = self
            .meeting_window
            .and_then(|window| window.left_in_window(now_epoch_ms))
        else {
            return;
        };
        let now = self.state.elapsed_ms;
        if self.meeting_offset_ms().saturating_add(now) < QUIET_START_MS
            || now < self.cooldown_until
            || now < self.model_pause_until
            || self.listener_mid_turn(now)
        {
            return;
        }
        let open: Vec<&str> = self
            .state
            .focus
            .iter()
            .zip(&self.focus_touched)
            .filter(|(_, touched)| !**touched)
            .map(|(line, _)| line.as_str())
            .collect();
        if open.is_empty() {
            return;
        }
        let question = statement(left_ms, open.len(), self.state.focus.len());
        let evidence = open.join(" · ");
        self.time_check_shown = true;
        self.unshown = None;
        self.cue_deadline = now + CUE_MS;
        self.state.cue = Some(Cue {
            sources: Vec::new(),
            id: format!("{}:time-check", self.generation),
            kind: TIME_CHECK.into(),
            question,
            evidence,
            source_id: String::new(),
            remaining_ms: CUE_MS,
            total_ms: CUE_MS,
            held: false,
            resolved_by: None,
            note: None,
            about_focus: true,
        });
    }

    /// With both sources: the listener is talking now, by the same rule a
    /// question put to them uses, or their microphone has a fresh turn of a
    /// few words in progress.
    fn listener_mid_turn(&self, now: u64) -> bool {
        let both = self.sources().is_some_and(SessionSources::both_sources);
        both && (self.listener_spoke_near("", now)
            || self.forming[LineOrigin::Microphone as usize]
                .as_ref()
                .is_some_and(|mic| {
                    mic.updated_ms.saturating_add(FORMING_FRESH_MS) >= now
                        && mic.text.split_whitespace().count() >= LISTENER_TURN_WORDS
                }))
    }
}

#[cfg(test)]
#[path = "time_check_tests.rs"]
mod tests;
