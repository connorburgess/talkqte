//! The Still open list beside a connected model. Fictional lines only.
use super::*;
use crate::engine::STILL_OPEN;

fn focused() -> Harness {
    let mut h = Harness::new();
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
