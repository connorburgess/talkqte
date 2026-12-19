//! A "Mentioned you" cue beside a connected model. Fictional lines only.
use super::*;

const STATEMENT: &str =
    "Mara, I am trying to get the figures; the supplier is busy with other work.";
const COMMITMENT: &str = "I will call them today and see what they can do, maybe tomorrow.";

#[test]
fn a_mention_never_holds_up_the_model_and_a_model_cue_takes_its_place() {
    let mut h = Harness::named("Mara");
    h.engine.set_mention_cues(true);
    h.line(STATEMENT);
    assert_eq!(
        h.engine.state.cue.as_ref().unwrap().kind,
        super::super::super::MENTIONED
    );
    // The model is still asked, and not told about the mention.
    let request = h.request();
    assert!(request.existing_cue().is_none());
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line(COMMITMENT);
    let request = h.request();
    assert!(request.existing_cue().is_none());
    // Its cue for the soft commitment takes the same slot: one cue at a time.
    h.reply(
        "show",
        Some("When will the supplier call back?"),
        &["transcript:line-2"],
    );
    let cue = h.engine.state.cue.as_ref().expect("the model's cue");
    assert_eq!(cue.kind, "Suggestion");
    assert_eq!(cue.question, "When will the supplier call back?");
}

#[test]
fn an_opened_mention_keeps_its_slot() {
    let mut h = Harness::named("Mara");
    h.engine.set_mention_cues(true);
    h.line(STATEMENT);
    let id = h.engine.state.cue.as_ref().unwrap().id.clone();
    h.engine.inspect_cue(&id).unwrap();
    let request = h.request();
    assert!(request.existing_cue().is_none());
    h.reply(
        "show",
        Some("When will the figures arrive?"),
        &["transcript:line-1"],
    );
    assert_eq!(h.engine.state.cue.as_ref().unwrap().id, id);
    assert_eq!(h.engine.last_dropped, Some("slot"));
    assert_eq!(
        serde_json::to_value(&h.engine.decision_diagnostics).unwrap()["dropReasons"],
        serde_json::json!({"slot":1})
    );
    h.engine.end();
    let saved = serde_json::to_value(h.engine.keepable_meeting(false).unwrap()).unwrap();
    assert!(!saved.to_string().contains("dropReasons"));
    h.engine.start().unwrap();
    assert_eq!(
        serde_json::to_value(&h.engine.decision_diagnostics).unwrap()["dropReasons"],
        serde_json::json!({})
    );
}
