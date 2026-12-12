//! The Still open list beside a connected model. Fictional lines only.
use super::*;
use crate::engine::{STILL_OPEN, STILL_OPEN_ENABLED};

/// A model session with two focus lines, with Still open's gate open to
/// test the logic behind it.
fn focused() -> Harness {
    let mut h = Harness::new();
    h.engine.still_open_gate_open = true;
    h.engine
        .set_focus(vec![
            "Agree the newsletter launch plan".into(),
            "Decide who owns the compost bins".into(),
        ])
        .unwrap();
    h
}

#[test]
fn a_model_session_still_shows_the_untouched_focus_lines_when_the_meeting_wraps_up() {
    let mut h = focused();
    h.line("The newsletter launch plan looks fine to me.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("Before we finish, anything else?");
    let cue = h.engine.state.cue.as_ref().expect("the Still open list");
    assert_eq!(cue.kind, STILL_OPEN);
    assert_eq!(
        cue.question,
        "Not covered: Decide who owns the compost bins"
    );
    // Nothing about the list goes to the model, and while it is up no
    // request is sent: the list holds the one cue slot.
    assert!(h.requests.recv_timeout(Duration::from_millis(200)).is_err());
    // A second wrap-up line does not raise it again.
    let id = cue.id.clone();
    h.engine.respond(&id, Response::Dismiss).unwrap();
    h.line("To wrap up then, thanks everyone.");
    assert!(h
        .engine
        .state
        .cue
        .as_ref()
        .is_none_or(|cue| cue.kind != STILL_OPEN));
}

#[test]
fn a_model_reply_in_flight_cannot_replace_the_still_open_list() {
    let mut h = focused();
    h.line("Someone should look at the river path soon.");
    h.request();
    // The wrap-up line arrives before the model has answered the line before.
    h.line("Before we finish, anything else?");
    let id = h.engine.state.cue.as_ref().expect("the list").id.clone();
    h.reply(
        "show",
        Some("Who will look at the river path?"),
        &["transcript:line-1"],
    );
    let cue = h.engine.state.cue.as_ref().unwrap();
    assert_eq!(cue.id, id);
    assert_eq!(cue.kind, STILL_OPEN);
}

#[test]
fn paused_cues_raise_no_still_open_list_in_a_model_session() {
    let mut h = focused();
    h.engine.set_live_cues_paused(true).unwrap();
    h.line("Before we finish, anything else?");
    assert!(h.engine.state.cue.is_none());
}

#[test]
fn this_build_shows_no_still_open_list_in_a_model_session() {
    // `STILL_OPEN_ENABLED` as built, with no test override. The fictional
    // meeting covers a focus line in other words, then wraps up: the line
    // reaches the model like any other, and no Still open card shows.
    let mut h = Harness::new();
    h.engine
        .set_focus(vec!["Decide who owns the compost bins".into()])
        .unwrap();
    h.line("Priya will look after the bins by the shed from now on.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("Before we finish, anything else?");
    let shown = h
        .engine
        .state
        .cue
        .as_ref()
        .is_some_and(|cue| cue.kind == STILL_OPEN);
    assert_eq!(shown, STILL_OPEN_ENABLED);
    if STILL_OPEN_ENABLED {
        return;
    }
    let request = h.request();
    assert_eq!(request.sources().last().unwrap().id, "transcript:line-2");
    h.reply("quiet", None, &["transcript:line-2"]);
    assert!(h.engine.state.cue.is_none());
}
