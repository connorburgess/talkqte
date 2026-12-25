//! A saved meeting was resumed and its update failed, so the recovery copy
//! names it. Then its own file is damaged or gone for good, and that copy can
//! hold the only text left. Fictional speech and a synthetic encoder, through
//! the app's own launch, offer, Keep and Discard.
use super::*;

/// How the saved meeting is lost. `damaged_files` gives the first four.
const LOST: [&str; 6] = [
    "empty",
    "cut short",
    "not JSON",
    "wrong shape",
    "file gone",
    "folder gone",
];

/// Loses saved meeting `id`. Returns what is left of its file.
fn lose(root: &Path, id: &str, how: &str) -> Option<Vec<u8>> {
    let body = root.join(id).join("meeting.json");
    match how {
        "file gone" => fs::remove_file(body).unwrap(),
        "folder gone" => fs::remove_dir_all(root.join(id)).unwrap(),
        _ => {
            let files = damaged_files(&fs::read(&body).unwrap());
            let (_, bytes) = files.into_iter().find(|(tag, _)| *tag == how).unwrap();
            fs::write(&body, &bytes).unwrap();
            return Some(bytes);
        }
    }
    None
}

/// As `failed_update`, with the resumed part recorded or not.
fn refused(recorded: bool) -> (App, String, u64) {
    let app = App::unsaved_first_part();
    let (id, _) = app.keep();
    let content = app.store.open_meeting(&id).unwrap().content;
    let kept = Some((id.clone(), content));
    let second = app.start_from(Some(SIBLING), recorded, true, kept);
    app.fail_update(&id, AfterSessionKeep::Ask);
    (app, id, second)
}

/// What the card says Keep does, and whether it warns of a deleted meeting.
fn told(app: &App) -> (bool, bool) {
    let keeping = app.keeping.0.lock().unwrap();
    let offer = keeping.recovery_offer(&app.store).unwrap();
    (offer.continues_kept, offer.uncertain_source)
}

const ADDS_A_MEETING: (bool, bool) = (false, false);
const UPDATES_ITS_MEETING: (bool, bool) = (true, false);

#[test]
fn an_update_of_a_lost_meeting_is_offered_and_each_answer_is_carried_out() {
    for how in LOST {
        for recorded in [false, true] {
            for set_aside in [false, true] {
                for keep in [false, true] {
                    let tag = format!("{how}, {recorded}, {set_aside}, {keep}");
                    let (app, id, second) = refused(recorded);
                    let root = app.root();
                    if set_aside {
                        meet(&app, "Marlgate", AfterSessionKeep::Ask);
                        go_home(&app, true).unwrap();
                        assert_eq!(queued(&root), 1, "{tag}");
                    }
                    let left = lose(&root, &id, how);
                    let own = audio_files(&root.join(&id));
                    let app = relaunched(app, AfterSessionKeep::Ask);
                    assert_eq!(on_screen(&app), showing(RECOVERED, 0), "{tag}");
                    assert_eq!(told(&app), ADDS_A_MEETING, "{tag}");
                    let part = usize::from(recorded);
                    assert_eq!(audio_files(&root), own + part, "{tag}");

                    let saved = answer(&app, keep).expect(&tag);
                    let app = relaunched(app, AfterSessionKeep::Ask);
                    assert_eq!(on_screen(&app), NOTHING, "{tag}");
                    assert_eq!(queued(&root), 0, "{tag}");
                    assert!(live_recordings(&root).is_empty(), "{tag}");
                    let list = app.store.list(None);
                    let count = (list.meetings.len(), list.unreadable);
                    assert_eq!(count, (usize::from(keep), 1), "{tag}");
                    if let Some(saved) = saved {
                        assert_ne!(saved.id, id, "{tag}");
                        assert_eq!(lines(&app, &saved.id), [RECOVERED, SIBLING], "{tag}");
                        let parts = if recorded { vec![second] } else { vec![] };
                        assert_eq!(audio(&root, &saved.id), (parts, vec![]), "{tag}");
                    } else {
                        assert!(holding(&root, SIBLING).is_empty(), "{tag}");
                    }
                    // What is left of the lost meeting is as it was.
                    assert_eq!(audio_files(&root.join(&id)), own, "{tag}");
                    let body = fs::read(root.join(&id).join("meeting.json"));
                    assert_eq!(body.ok(), left, "{tag}");
                }
            }
        }
    }
}

/// The offer follows the meeting's file: put back, it is updated as before.
#[test]
fn a_lost_meeting_that_is_put_back_is_updated_again() {
    for how in ["empty", "file gone"] {
        for relaunch in [false, true] {
            let (app, id, second) = refused(true);
            let root = app.root();
            let body = root.join(&id).join("meeting.json");
            let good = fs::read(&body).unwrap();
            lose(&root, &id, how);
            let mut app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(told(&app), ADDS_A_MEETING, "{how}");
            fs::write(&body, good).unwrap();
            if relaunch {
                app = relaunched(app, AfterSessionKeep::Ask);
            }
            assert_eq!(told(&app), UPDATES_ITS_MEETING, "{how}");
            assert_eq!(answer(&app, true).unwrap().unwrap().id, id, "{how}");
            assert_eq!(audio(&root, &id), (vec![0, second], vec![]), "{how}");
            assert_eq!(app.store.list(None).meetings.len(), 1, "{how}");
        }
    }
}

/// It may hold the update, and another look or a newer version can tell.
#[test]
fn an_update_of_a_meeting_that_is_only_unreadable_now_stays_hidden() {
    for newer in [true, false] {
        let (app, id, _) = refused(true);
        let root = app.root();
        let restore = unreadable(&root.join(&id).join("meeting.json"), newer);
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), NOTHING, "newer: {newer}");
        assert_eq!(tracks(&root), 2, "newer: {newer}");
        restore();
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(told(&app), UPDATES_ITS_MEETING, "newer: {newer}");
    }
}

/// The deletion record wins, also over a list and a copy that are put back.
#[test]
fn an_update_of_a_lost_meeting_that_was_deleted_does_not_come_back() {
    for how in LOST {
        for all in [false, true] {
            let (app, id, _) = refused(true);
            let root = app.root();
            lose(&root, &id, how);
            let app = relaunched(app, AfterSessionKeep::Ask);
            let list = fs::read(root.join("index.json")).unwrap();
            let copy = fs::read(root.join("recovery.json")).unwrap();
            if all {
                app.store.delete_all().unwrap();
            } else {
                app.store.delete(&id).unwrap();
            }
            assert!(holding(&root, SIBLING).is_empty(), "{how}, all: {all}");
            fs::create_dir_all(&root).unwrap();
            fs::write(root.join("index.json"), list).unwrap();
            fs::write(root.join("recovery.json"), copy).unwrap();
            let app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(on_screen(&app), NOTHING, "{how}, all: {all}");
        }
    }
}

/// A Keep that updated the meeting, or was about to, crashed. The meeting is
/// damaged before the next launch.
#[test]
fn a_keep_that_crashed_before_its_meeting_was_lost_can_be_answered_again() {
    for point in ["before attachment", "after attachment", "after publication"] {
        for keep in [false, true] {
            let (app, id, second) = refused(true);
            let root = app.root();
            let app = relaunched(app, AfterSessionKeep::Ask);
            crash(&app, point, || answer(&app, true));
            lose(&root, &id, "cut short");
            let app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(on_screen(&app), showing(RECOVERED, 0), "{point}");
            let saved = answer(&app, keep).unwrap();
            assert_eq!(audio_files(&root), 1 + usize::from(keep), "{point}");
            if let Some(saved) = saved {
                assert_eq!(lines(&app, &saved.id), [RECOVERED, SIBLING], "{point}");
                assert_eq!(audio(&root, &saved.id), (vec![second], vec![]), "{point}");
            }
        }
    }
}

/// Once a Keep has numbered the audio in the meeting's folder, nothing says
/// which copy it came from. It stays there, and the new meeting names it.
#[test]
fn audio_already_added_to_a_lost_meeting_stays_there() {
    for keep in [false, true] {
        let (app, id, second) = refused(true);
        let root = app.root();
        let app = relaunched(app, AfterSessionKeep::Ask);
        crash(&app, "after promotion", || answer(&app, true));
        lose(&root, &id, "cut short");
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), showing(RECOVERED, 0));
        let saved = answer(&app, keep).unwrap();
        assert_eq!(audio_files(&root.join(&id)), 2);
        if let Some(saved) = saved {
            assert_eq!(lines(&app, &saved.id), [RECOVERED, SIBLING]);
            assert_eq!(audio(&root, &saved.id), (vec![], vec![second]));
        }
    }
}

/// The Keep that makes a separate meeting crashes. It is saved once.
#[test]
fn a_keep_beside_a_lost_meeting_that_crashes_saves_the_update_once() {
    let points = ["after a queued copy's intent", WRITTEN, LISTED];
    for how in ["empty", "folder gone"] {
        for point in points {
            let (app, id, second) = refused(true);
            let root = app.root();
            lose(&root, &id, how);
            let app = relaunched(app, AfterSessionKeep::Ask);
            crash(&app, point, || answer(&app, true));
            let mut app = relaunched(app, AfterSessionKeep::Ask);
            if offered(&app).is_some() {
                answer(&app, true).unwrap();
                app = relaunched(app, AfterSessionKeep::Ask);
            }
            assert_eq!(on_screen(&app), NOTHING, "{how}, {point}");
            let saved = app.store.list(None).meetings;
            assert_eq!(saved.len(), 1, "{how}, {point}");
            let saved = &saved[0].id;
            assert_eq!(lines(&app, saved), [RECOVERED, SIBLING], "{how}, {point}");
            assert_eq!(
                audio(&root, saved),
                (vec![second], vec![]),
                "{how}, {point}"
            );
        }
    }
}

/// Discarding a third part is no answer about the text of the two before it.
#[test]
fn a_discard_leaves_an_earlier_update_whose_meeting_is_lost() {
    for how in LOST {
        let (app, id, _) = refused(true);
        let root = app.root();
        lose(&root, &id, how);
        let app = relaunched(app, AfterSessionKeep::Ask);
        let mut ids = app.store.read_recovery().unwrap().content.recording_ids;
        ids.push(crate::meeting_history::new_id().unwrap());
        assert_eq!(app.store.discard_copies(&ids), Ok(true), "{how}");
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), showing(RECOVERED, 0), "{how}");
        assert_eq!(live_recordings(&root).len(), 1, "{how}");
    }
}

#[path = "kept_marks_tests.rs"]
mod kept_marks_tests;
