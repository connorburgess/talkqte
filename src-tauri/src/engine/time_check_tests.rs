//! The agenda time check, on fictional meetings with a fake wall clock.
use super::*;

/// A fictional meeting start, seconds since 1970.
const T0_S: i64 = 1_900_000_000;
const MIN: u64 = 60_000;

const FOCUS: [&str; 4] = [
    "Review the quarterly budget forecast",
    "Choose the venue for the summer picnic",
    "Confirm the contract signoff window",
    "Agree the pilot owner",
];

/// A live session that starts `late_min` minutes into a calendar meeting
/// of `length_min` minutes, with `focus` lines. The time check's and Still
/// open's gates are open, to test the logic behind them;
/// `the_gate_decides_whether_the_card_fires_and_leaves_the_setting_on` and
/// `this_build_shows_no_focus_coverage_card_across_a_resumed_meeting` check
/// the gates themselves.
fn meeting_joined(length_min: i64, late_min: u64, focus: &[&str]) -> Engine {
    let mut e = Engine::live();
    e.time_check_gate_open = true;
    e.still_open_gate_open = true;
    e.set_focus(focus.iter().map(|line| line.to_string()).collect())
        .unwrap();
    e.set_meeting_window(MeetingWindow::from_epoch_s(T0_S, T0_S + length_min * 60));
    e.fake_epoch_ms = Some(T0_S as u64 * 1_000 + late_min * MIN);
    e.start().unwrap();
    e
}

fn meeting(length_min: i64, focus: &[&str]) -> Engine {
    meeting_joined(length_min, 0, focus)
}

/// Moves the session (and the wall clock with it) to `at_ms`.
fn until(e: &mut Engine, at_ms: u64) {
    let now = e.state.elapsed_ms;
    e.advance(at_ms.saturating_sub(now));
}

fn say(e: &mut Engine, id: &str, text: &str) {
    let at_ms = e.state.elapsed_ms;
    e.ingest(
        e.session(),
        Segment {
            id: id.into(),
            at_ms,
            speaker: "Ines".into(),
            speaker_id: None,
            text: text.into(),
            end_ms: None,
        },
    )
    .unwrap();
}

/// Raises the two first focus lines early in the meeting.
fn raise_two(e: &mut Engine) {
    until(e, MIN);
    say(e, "a", "The quarterly budget forecast looks fine to me.");
    until(e, 2 * MIN);
    say(e, "b", "For the summer picnic the venue is booked.");
}

fn time_check(e: &Engine) -> Option<&Cue> {
    e.state.cue.as_ref().filter(|cue| cue.kind == TIME_CHECK)
}

#[test]
fn a_long_meeting_gets_one_card_at_ten_minutes_left_with_the_lines_not_raised() {
    let mut e = meeting(60, &FOCUS);
    raise_two(&mut e);
    until(&mut e, 50 * MIN - 1_000);
    assert!(time_check(&e).is_none(), "not before the trigger point");
    until(&mut e, 50 * MIN);
    let cue = time_check(&e).expect("the time check");
    assert_eq!(
        cue.question,
        "10 min left · 2 of 4 focus lines not raised yet"
    );
    assert_eq!(
        cue.evidence,
        "Confirm the contract signoff window · Agree the pilot owner"
    );
    assert_eq!((cue.total_ms, cue.held), (CUE_MS, false));
    assert!(cue.about_focus && cue.sources.is_empty());
    // It goes after 18 s and leaves no pause behind it.
    let cooldown = e.cooldown_until;
    until(&mut e, 50 * MIN + CUE_MS);
    assert!(e.state.cue.is_none());
    assert_eq!(e.cooldown_until, cooldown);
    // Never again, and Still open does not follow it at the wrap-up.
    until(&mut e, 52 * MIN);
    assert!(time_check(&e).is_none());
    say(&mut e, "w", "Before we finish, anything else?");
    assert!(e
        .state
        .cue
        .as_ref()
        .is_none_or(|cue| cue.kind != STILL_OPEN));
}

#[test]
fn shorter_meetings_get_it_at_a_quarter_of_their_length_left() {
    // 30 minutes: 7 minutes left (a quarter, rounded down to the minute).
    let mut e = meeting(30, &FOCUS);
    until(&mut e, 23 * MIN - 1_000);
    assert!(time_check(&e).is_none());
    until(&mut e, 23 * MIN);
    assert_eq!(
        time_check(&e).unwrap().question,
        "7 min left · none of your 4 focus lines raised yet"
    );
    // 20 minutes: 5 minutes left, the least.
    let mut e = meeting(20, &FOCUS[..3]);
    until(&mut e, 15 * MIN - 1_000);
    assert!(time_check(&e).is_none());
    until(&mut e, 15 * MIN);
    assert_eq!(
        time_check(&e).unwrap().question,
        "5 min left · none of your 3 focus lines raised yet"
    );
    // 40 minutes is a long meeting: 10 minutes left.
    let mut e = meeting(40, &FOCUS);
    until(&mut e, 30 * MIN);
    assert!(time_check(&e).is_some());
}

#[test]
fn the_wording_for_one_some_and_all_lines_open() {
    let mut e = meeting(60, &FOCUS[..3]);
    raise_two(&mut e);
    until(&mut e, 50 * MIN);
    assert_eq!(
        time_check(&e).unwrap().question,
        "10 min left · 1 of 3 focus lines not raised yet"
    );
    let mut e = meeting(60, &FOCUS[2..3]);
    until(&mut e, 50 * MIN);
    assert_eq!(
        time_check(&e).unwrap().question,
        "10 min left · your focus line not raised yet"
    );
}

#[test]
fn no_card_without_an_end_time_open_lines_or_enough_meeting() {
    // No calendar meeting: no end time.
    let mut e = meeting(60, &FOCUS);
    e.set_meeting_window(None);
    until(&mut e, 55 * MIN);
    assert!(e.state.cue.is_none());
    // Every line raised.
    let mut e = meeting(60, &FOCUS[..2]);
    raise_two(&mut e);
    until(&mut e, 55 * MIN);
    assert!(e.state.cue.is_none());
    // No focus lines.
    let mut e = meeting(60, &[]);
    until(&mut e, 55 * MIN);
    assert!(e.state.cue.is_none());
    // A meeting under 20 minutes.
    let mut e = meeting(19, &FOCUS);
    until(&mut e, 19 * MIN);
    assert!(e.state.cue.is_none());
    // Joined 45 minutes in: the window passes within the first 10 minutes.
    let mut e = meeting_joined(60, 45, &FOCUS);
    until(&mut e, 9 * MIN);
    assert!(e.state.cue.is_none());
    // Times that are not a meeting.
    assert!(MeetingWindow::from_epoch_s(T0_S, T0_S).is_none());
    assert!(MeetingWindow::from_epoch_s(-60, 60).is_none());
}

#[test]
fn nothing_fires_after_the_end_or_once_the_window_has_closed() {
    // Joined 20 minutes before the end of a 30-minute meeting: the window
    // (7 to 4 minutes left) passes in the first 10 minutes, and the end
    // passes later with nothing shown.
    let mut e = meeting_joined(30, 10, &FOCUS);
    until(&mut e, 30 * MIN);
    assert!(e.state.cue.is_none());
    // The window closes 3 minutes after the trigger point.
    let mut e = meeting(60, &FOCUS);
    e.set_time_check(false);
    until(&mut e, 53 * MIN);
    e.set_time_check(true);
    until(&mut e, 59 * MIN);
    assert!(e.state.cue.is_none());
}

#[test]
fn a_busy_slot_holds_it_back_and_past_the_window_it_is_skipped() {
    // A cue still up at the trigger point: the card waits for it to go and
    // for the pause after it, then says the real time left.
    let mut e = meeting(60, &FOCUS);
    until(&mut e, 50 * MIN - 2_000);
    say(&mut e, "q", "Someone should send the checklist.");
    let id = e.state.cue.as_ref().expect("another cue").id.clone();
    until(&mut e, 50 * MIN);
    assert!(time_check(&e).is_none(), "the slot is busy");
    e.respond(&id, Response::Dismiss).unwrap();
    until(&mut e, 50 * MIN + 2_000);
    assert!(e.state.cue.is_none(), "the pause after a dismissed cue");
    until(&mut e, 51 * MIN + 30_000);
    assert_eq!(
        time_check(&e).unwrap().question,
        "9 min left · none of your 4 focus lines raised yet"
    );

    // A held cue past the whole window: the card is skipped, never late,
    // and Still open still covers the wrap-up.
    let mut e = meeting(60, &FOCUS);
    until(&mut e, 49 * MIN);
    say(&mut e, "q", "Someone should send the checklist.");
    let id = e.state.cue.as_ref().expect("another cue").id.clone();
    e.inspect_cue(&id).unwrap();
    until(&mut e, 53 * MIN);
    e.respond(&id, Response::Dismiss).unwrap();
    until(&mut e, 56 * MIN);
    assert!(e.state.cue.is_none());
    say(&mut e, "w", "Before we finish, anything else?");
    assert_eq!(e.state.cue.as_ref().unwrap().kind, STILL_OPEN);
}

#[test]
fn it_waits_while_the_listener_is_talking() {
    let mut e = meeting(60, &FOCUS);
    e.set_sources(SessionSources::system_audio());
    until(&mut e, 50 * MIN - 1_000);
    let at_ms = e.state.elapsed_ms;
    e.ingest_from(
        e.session(),
        LineOrigin::Microphone,
        Segment {
            id: "you".into(),
            at_ms,
            speaker: YOU.into(),
            speaker_id: None,
            text: "I think we can settle that one next week".into(),
            end_ms: Some(50 * MIN + 1_000),
        },
    )
    .unwrap();
    until(&mut e, 50 * MIN + 3_000);
    assert!(time_check(&e).is_none(), "the listener is mid-turn");
    until(&mut e, 50 * MIN + 5_000);
    assert!(time_check(&e).is_some());
}

#[test]
fn paused_cues_or_the_setting_off_raise_no_card() {
    let mut e = meeting(60, &FOCUS);
    until(&mut e, 49 * MIN);
    e.set_live_cues_paused(true).unwrap();
    until(&mut e, 54 * MIN);
    assert!(e.state.cue.is_none());

    // Off in Settings: no card, and Still open works as before.
    let mut e = meeting(60, &FOCUS);
    e.set_time_check(false);
    until(&mut e, 55 * MIN);
    assert!(e.state.cue.is_none());
    say(&mut e, "w", "Before we finish, anything else?");
    assert_eq!(e.state.cue.as_ref().unwrap().kind, STILL_OPEN);
    // The engine's default, before any setting reaches it, is on.
    assert!(Engine::live().state.time_check);
}

#[test]
fn a_clock_jump_into_the_window_fires_and_one_past_it_skips() {
    // Asleep from 20 to 51 minutes: the wall clock lands in the window.
    let mut e = meeting(60, &FOCUS);
    until(&mut e, 20 * MIN);
    *e.fake_epoch_ms.as_mut().unwrap() += 31 * MIN;
    e.advance(1);
    assert_eq!(
        time_check(&e).unwrap().question,
        "9 min left · none of your 4 focus lines raised yet"
    );
    // Asleep from 20 to 54 minutes: past the window, no card.
    let mut e = meeting(60, &FOCUS);
    until(&mut e, 20 * MIN);
    *e.fake_epoch_ms.as_mut().unwrap() += 34 * MIN;
    until(&mut e, 25 * MIN);
    assert!(e.state.cue.is_none());
}

#[test]
fn the_card_stays_out_of_a_kept_meeting() {
    let mut e = meeting(60, &FOCUS);
    until(&mut e, 50 * MIN);
    assert!(time_check(&e).is_some());
    assert!(!e.shown_cues.iter().any(|cue| cue.kind == TIME_CHECK));
    e.set_keep_meeting(true);
    let kept = e.markdown();
    for excluded in [TIME_CHECK, "min left", FOCUS[2]] {
        assert!(!kept.contains(excluded), "{excluded} in {kept}");
    }
}

#[test]
fn a_resumed_meeting_keeps_its_end_and_its_one_card() {
    let window = MeetingWindow::from_epoch_s(T0_S, T0_S + 3_600);
    for shown in [true, false] {
        // The second part starts 30 minutes into the meeting, with no
        // calendar match of its own.
        let mut e = Engine::live();
        e.time_check_gate_open = true;
        e.still_open_gate_open = true;
        e.set_focus(vec![FOCUS[0].into()]).unwrap();
        e.fake_epoch_ms = Some(T0_S as u64 * 1_000 + 30 * MIN);
        e.start().unwrap();
        e.continue_time_check(
            window,
            FocusCardsShown {
                time_check: shown,
                still_open: false,
            },
        );
        assert_eq!(e.meeting_window(), window);
        until(&mut e, 20 * MIN);
        assert_eq!(time_check(&e).is_some(), !shown, "shown before: {shown}");
    }
}

#[test]
fn the_gate_decides_whether_the_card_fires_and_leaves_the_setting_on() {
    // The build's gate, not the test override: while it is closed (pending a
    // better coverage signal) the card never fires and Settings hides the
    // switch, and the person's setting still reads on.
    let mut e = meeting(60, &FOCUS);
    e.time_check_gate_open = false;
    assert!(e.state.time_check, "the person's setting still reads on");
    assert_eq!(e.state.time_check_available, TIME_CHECK_ENABLED);
    until(&mut e, 50 * MIN);
    assert_eq!(time_check(&e).is_some(), TIME_CHECK_ENABLED);
    if TIME_CHECK_ENABLED {
        return;
    }
    until(&mut e, 59 * MIN);
    assert!(time_check(&e).is_none());
    // Still open works as it does without a calendar meeting.
    say(&mut e, "w", "Before we finish, anything else?");
    assert_eq!(e.state.cue.as_ref().unwrap().kind, STILL_OPEN);
}

#[test]
fn an_early_wrap_up_with_still_open_means_no_time_check_later() {
    // A fictional meeting wraps up early, someone carries on talking, and
    // the trigger point comes after Still open has shown.
    let mut e = meeting(60, &FOCUS);
    raise_two(&mut e);
    until(&mut e, 30 * MIN);
    say(&mut e, "w", "Before we finish, anything else?");
    let id = e.state.cue.as_ref().expect("Still open").id.clone();
    assert_eq!(e.state.cue.as_ref().unwrap().kind, STILL_OPEN);
    e.respond(&id, Response::Dismiss).unwrap();
    for minute in [50, 51, 52, 53] {
        until(&mut e, minute * MIN);
        assert!(time_check(&e).is_none(), "no second card at {minute} min");
    }
}

#[test]
fn a_resumed_meeting_that_showed_still_open_gets_no_time_check() {
    let window = MeetingWindow::from_epoch_s(T0_S, T0_S + 3_600);
    let mut first = meeting(60, &FOCUS);
    until(&mut first, 20 * MIN);
    say(&mut first, "w", "Before we finish, anything else?");
    assert_eq!(first.state.cue.as_ref().unwrap().kind, STILL_OPEN);
    let shown = first.focus_cards_shown();

    let mut e = Engine::live();
    e.time_check_gate_open = true;
    e.still_open_gate_open = true;
    e.set_focus(vec![FOCUS[0].into()]).unwrap();
    e.fake_epoch_ms = Some(T0_S as u64 * 1_000 + 30 * MIN);
    e.start().unwrap();
    e.continue_time_check(window, shown);
    until(&mut e, 20 * MIN);
    assert!(time_check(&e).is_none());
    until(&mut e, 25 * MIN);
    say(&mut e, "w2", "Before we finish, anything else?");
    assert!(e.state.cue.is_none(), "and Still open does not show again");
}

#[test]
fn this_build_shows_no_focus_coverage_card_across_a_resumed_meeting() {
    // Both gates as built, with no test override, on a fictional calendar
    // meeting with a fake wall clock. The meeting discusses its focus in
    // other words, which the word match cannot see, wraps up early, is
    // stopped and resumed, and wraps up again near its end. Neither the
    // time check nor Still open shows in either part.
    let shows_card = |e: &Engine| {
        e.state
            .cue
            .as_ref()
            .is_some_and(|cue| cue.kind == STILL_OPEN || cue.kind == TIME_CHECK)
    };
    let mut first = Engine::live();
    first
        .set_focus(FOCUS.iter().map(|line| line.to_string()).collect())
        .unwrap();
    first.set_meeting_window(MeetingWindow::from_epoch_s(T0_S, T0_S + 3_600));
    first.fake_epoch_ms = Some(T0_S as u64 * 1_000);
    first.start().unwrap();
    until(&mut first, 5 * MIN);
    say(
        &mut first,
        "w1",
        "The spending outlook for next quarter looks fine.",
    );
    until(&mut first, 20 * MIN);
    say(&mut first, "w2", "Before we finish, anything else?");
    assert!(!shows_card(&first));
    let window = first.meeting_window();
    let shown = first.focus_cards_shown();
    assert_eq!(shown, FocusCardsShown::default());

    let mut e = Engine::live();
    e.set_focus(FOCUS.iter().map(|line| line.to_string()).collect())
        .unwrap();
    e.fake_epoch_ms = Some(T0_S as u64 * 1_000 + 30 * MIN);
    e.start().unwrap();
    e.continue_time_check(window, shown);
    for minute in 1..=29 {
        until(&mut e, minute * MIN);
        assert!(!shows_card(&e), "no card at {minute} min");
    }
    say(&mut e, "w3", "To wrap up then, thanks everyone.");
    assert_eq!(
        shows_card(&e),
        STILL_OPEN_ENABLED || TIME_CHECK_ENABLED,
        "the gates decide"
    );
}
