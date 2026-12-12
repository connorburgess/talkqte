//! The agenda time check beside a connected model. Fictional lines only.
use super::*;
use crate::engine::{MeetingWindow, TIME_CHECK};

const T0_S: i64 = 1_900_000_000;
const MIN: u64 = 60_000;

/// A model session started at the beginning of a fictional 60-minute
/// calendar meeting, with two focus lines.
fn meeting() -> Harness {
    let mut h = Harness::new();
    h.engine.time_check_gate_open = true;
    h.engine
        .set_focus(vec![
            "Agree the newsletter launch plan".into(),
            "Decide who owns the compost bins".into(),
        ])
        .unwrap();
    h.engine
        .set_meeting_window(MeetingWindow::from_epoch_s(T0_S, T0_S + 3_600));
    h.engine.fake_epoch_ms = Some(T0_S as u64 * 1_000);
    h
}

fn carries_focus(request: &Request) -> bool {
    let text = format!(
        "{}{}",
        serde_json::to_string(request).unwrap(),
        request.prompt_input().unwrap()
    );
    text.contains("compost") || text.contains("min left") || text.contains(TIME_CHECK)
}

#[test]
fn a_model_session_shows_the_time_check_and_never_sends_it() {
    let mut h = meeting();
    h.line("The newsletter launch plan looks fine to me.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    // A line just before the trigger point; its reply is still out when
    // the card appears, and cannot replace it.
    h.until(50 * MIN - 1_000);
    h.line("Someone should look at the river path soon.");
    let in_flight = h.request();
    assert!(!carries_focus(&in_flight));
    h.until(50 * MIN);
    let cue = h.engine.state.cue.as_ref().expect("the time check");
    assert_eq!(cue.kind, TIME_CHECK);
    assert_eq!(
        cue.question,
        "10 min left · 1 of 2 focus lines not raised yet"
    );
    let (id, question) = (cue.id.clone(), cue.question.clone());
    h.reply(
        "show",
        Some("Who will look at the river path?"),
        &["transcript:line-2"],
    );
    assert_eq!(h.engine.state.cue.as_ref().unwrap().id, id);
    // While it holds the slot, new speech sends nothing.
    h.line("The hall is free on Saturday as well.");
    assert!(h.requests.recv_timeout(Duration::from_millis(200)).is_err());
    // Once it has gone, requests resume without it: not as the cue on
    // screen and not among earlier cues.
    h.until(50 * MIN + 20_000);
    assert!(h.engine.state.cue.is_none());
    h.line("Saturday works for the whole group then.");
    let next = h.request();
    assert!(next.existing_cue().is_none());
    assert!(next.earlier_cues().iter().all(|cue| cue.text != question));
    assert!(!carries_focus(&next));
}

#[test]
fn paused_cues_raise_no_time_check_in_a_model_session() {
    let mut h = meeting();
    h.until(49 * MIN);
    h.engine.set_live_cues_paused(true).unwrap();
    h.until(55 * MIN);
    assert!(h.engine.state.cue.is_none());
}
