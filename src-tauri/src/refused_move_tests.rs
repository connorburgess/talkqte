//! A finished recording whose move into its saved meeting is refused, as when
//! another program holds an audio file open on Windows, or the disk fails:
//! it stays, belongs to that meeting, and is moved by a later try. Fictional
//! speech and a synthetic encoder, through the app's own functions.
use super::*;

/// Refuses every move out of `.recording` until dropped.
#[cfg(unix)]
struct Refused(PathBuf);

#[cfg(unix)]
impl Refused {
    fn new(root: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = root.join(".recording");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
        Self(dir)
    }
}

#[cfg(unix)]
impl Drop for Refused {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
    }
}

/// How the meeting came to be saved.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Saved {
    AtStop,
    Keep,
    Update,
    Recovery,
}

const WAYS: [Saved; 4] = [Saved::AtStop, Saved::Keep, Saved::Update, Saved::Recovery];

/// Saves a meeting of one or two recorded parts in this `way`, with its move
/// refused by `refuse`. Returns the meeting and where all its parts start.
fn save_refused<R>(
    way: Saved,
    parts: usize,
    refuse: impl FnOnce(&Path) -> R,
) -> (App, String, Vec<u64>, R) {
    let mut app = App::new();
    let mut offsets = vec![app.start(Some(RECOVERED), true, false)];
    if way == Saved::Update {
        assert_eq!(app.stop(AfterSessionKeep::Auto, false), StopOutcome::Kept);
        offsets.push(app.start(Some(SIBLING), true, true));
    }
    if parts == 2 {
        if way == Saved::Update {
            // A failed update leaves a part waiting for the next one.
            let id = app.store.list(None).meetings[0].id.clone();
            app.fail_update(&id, AfterSessionKeep::Ask);
        } else {
            app.stop(AfterSessionKeep::Ask, false);
        }
        offsets.push(app.start(Some("Marlgate"), true, true));
    }
    let root = app.root();
    let refused = match way {
        Saved::AtStop | Saved::Update => {
            // The encoder's own files are closed before the move.
            let session = app.finish_recording();
            let refused = refuse(&root);
            assert_eq!(
                app.end(session, AfterSessionKeep::Auto, false),
                StopOutcome::Kept
            );
            refused
        }
        Saved::Keep => {
            app.stop(AfterSessionKeep::Ask, false);
            let refused = refuse(&root);
            app.keep();
            refused
        }
        Saved::Recovery => {
            app.checkpoint();
            let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
            app = App {
                store,
                data,
                ..App::new()
            };
            app.keeping.0.lock().unwrap().recovery = offer;
            let refused = refuse(&root);
            answer(&app, true).unwrap().unwrap();
            refused
        }
    };
    let meetings = app.store.list(None).meetings;
    assert_eq!(meetings.len(), 1);
    (app, meetings[0].id.clone(), offsets, refused)
}

/// Nothing of the wait is left: no copy, recording, lock or note.
fn assert_settled(root: &Path, id: &str) {
    assert!(live_recordings(root).is_empty());
    for left in ["undecided", "recovery.json"] {
        assert!(!root.join(left).exists(), "{left}");
    }
    let locks = fs::read_dir(root.join(".recording")).map_or(0, |dir| dir.count());
    assert_eq!(locks, 0);
    assert!(!root.join(id).join("audio-missing.json").exists());
}

#[cfg(unix)]
#[test]
fn a_refused_move_keeps_every_part_and_the_next_launch_moves_them_in_order() {
    for way in WAYS {
        for parts in [1, 2] {
            let (app, id, offsets, refused) = save_refused(way, parts, Refused::new);
            let root = app.root();
            assert_eq!(audio_files(&root), offsets.len(), "{way:?} {parts}");
            assert_eq!(live_recordings(&root).len(), 1, "{way:?} {parts}");
            // Refused again at one launch, then moved at the next.
            let (data, _, offer) = app.relaunch(AfterSessionKeep::Off);
            assert!(offer.is_none(), "{way:?} {parts}");
            assert_eq!(audio_files(&root), offsets.len(), "{way:?} {parts}");
            drop(refused);
            let (_, offer) = launch(&root, AfterSessionKeep::Ask);
            assert!(offer.is_none(), "{way:?} {parts}");
            assert_settled(&root, &id);
            assert_eq!(
                audio(&root, &id),
                (offsets.clone(), vec![]),
                "{way:?} {parts}"
            );
            assert_eq!(audio_files(&root), offsets.len());
            drop(data);
        }
    }
}

#[cfg(unix)]
#[test]
fn opening_the_meeting_moves_its_waiting_audio_and_ends_the_notice() {
    for way in WAYS {
        for parts in [1, 2] {
            let (app, id, offsets, refused) = save_refused(way, parts, Refused::new);
            let root = app.root();
            // An update's first part was saved with the meeting before.
            let (plays, waits) = offsets.split_at(usize::from(way == Saved::Update));
            for _ in 0..2 {
                assert_eq!(playing(&app.store, &id), plays, "{way:?} {parts}");
                assert_eq!(app.store.waiting_audio(&id), waits, "{way:?} {parts}");
                assert!(app.store.missing_audio(&id).is_empty());
                assert!(app.store.audio_waits(&id));
            }
            if way != Saved::Recovery {
                let keeping = app.keeping.0.lock().unwrap();
                let said = keeping.kept.as_ref().unwrap().audio_save_error;
                assert_eq!(said, Some(recording_lifecycle::AUDIO_WAITS));
            }
            // The copy that waits with the audio repeats none of the text.
            for word in [RECOVERED, SIBLING, "Marlgate"] {
                let held = holding(&root, word);
                assert!(held.iter().all(|path| path.ends_with("meeting.json")));
            }
            assert!(app.store.next_offer().is_none());
            drop(refused);
            assert_eq!(playing(&app.store, &id), offsets, "{way:?} {parts}");
            assert!(!app.store.audio_waits(&id));
            assert!(app.store.missing_audio(&id).is_empty());
            assert_settled(&root, &id);
        }
    }
}

/// The notebook asks for the parts and the notices at the same time.
#[cfg(unix)]
#[test]
fn two_tries_at_once_move_each_part_once() {
    for _ in 0..20 {
        let (app, id, offsets, refused) = save_refused(Saved::Keep, 2, Refused::new);
        let root = app.root();
        drop(refused);
        std::thread::scope(|scope| {
            let parts = scope.spawn(|| playing(&app.store, &id));
            let waits =
                scope.spawn(|| (app.store.waiting_audio(&id), app.store.missing_audio(&id)));
            assert_eq!(parts.join().unwrap(), offsets);
            assert_eq!(waits.join().unwrap(), (vec![], vec![]));
        });
        assert_eq!(playing(&app.store, &id), offsets);
        assert_settled(&root, &id);
    }
}

/// Where the parts that play start, tried again by this store.
fn playing(store: &Store, id: &str) -> Vec<u64> {
    let parts = store.audio_parts(id);
    parts.iter().map(|(_, part)| part.offset_ms).collect()
}

#[cfg(unix)]
#[test]
fn a_part_recorded_after_a_refused_one_goes_behind_it() {
    for mode in MODES {
        for (freed, crash) in [(false, false), (true, false), (false, true), (true, true)] {
            let (app, id, mut offsets, refused) = save_refused(Saved::Keep, 2, Refused::new);
            let root = app.root();
            drop(refused);
            // Only the first recording stays refused.
            let first = live_recordings(&root).pop().unwrap();
            let held = Refused::folder(&first);
            offsets.push(app.start(Some("Fernhollow"), true, true));
            assert!(app.store.next_offer().is_none());
            if mode != AfterSessionKeep::Off || crash {
                app.checkpoint();
            }
            if freed {
                drop(held);
            } else {
                std::mem::forget(held);
            }
            let app = if crash {
                let (data, store, offer) = app.relaunch(mode);
                let app = App {
                    store,
                    data,
                    ..App::new()
                };
                // The unsaved update is offered; the saved part never is.
                let offer = offer.expect("the update waits for an answer");
                assert_eq!(offer.content.transcript.len(), 3);
                app.keeping.0.lock().unwrap().recovery = Some(offer);
                // Nothing is saved or queued out of order meanwhile.
                assert!(playing(&app.store, &id).len() != 1);
                answer(&app, true).unwrap().unwrap();
                app
            } else {
                assert_eq!(app.stop(mode, false), StopOutcome::Kept);
                app
            };
            if !freed {
                assert!(playing(&app.store, &id).is_empty(), "{mode:?} {crash}");
                Refused::free(&first);
            }
            let (data, ..) = app.relaunch(mode);
            let (_, offer) = launch(&root, mode);
            assert!(offer.is_none(), "{mode:?} {freed} {crash}");
            let found = audio(&root, &id);
            assert_eq!(found, (offsets, vec![]), "{mode:?} {freed} {crash}");
            assert_settled(&root, &id);
            drop(data);
        }
    }
}

#[cfg(unix)]
impl Refused {
    /// Refuses the move of this one recording. macOS and Linux need write
    /// access to a folder to move it elsewhere.
    fn folder(dir: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o500)).unwrap();
        Self(dir.to_path_buf())
    }

    fn free(dir: &Path) {
        drop(Self(dir.to_path_buf()));
    }
}

#[cfg(unix)]
#[test]
fn other_meetings_and_dont_save_leave_waiting_audio_to_its_own_meeting() {
    for mode in MODES {
        let (app, id, offsets, refused) = save_refused(Saved::AtStop, 2, Refused::new);
        let root = app.root();
        drop(refused);
        let held = Refused::folder(&live_recordings(&root).pop().unwrap());
        // Another meeting is held, checkpointed and left, or not saved.
        app.start(Some("Fernhollow"), true, false);
        if mode != AfterSessionKeep::Off {
            app.checkpoint();
        }
        app.stop(mode, false);
        app.start(Some("Fernhollow"), false, false);
        app.stop(AfterSessionKeep::Off, false);
        assert_eq!(app.store.waiting_audio(&id), offsets, "{mode:?}");
        // The app ends without any cleanup, and the person still waits.
        let (data, store, offer) = app.relaunch(AfterSessionKeep::Off);
        assert!(offer.is_none(), "{mode:?}");
        assert_eq!(store.waiting_audio(&id), offsets, "{mode:?}");
        drop(held);
        let (_, offer) = launch(&root, mode);
        assert!(offer.is_none(), "{mode:?}");
        assert_eq!(audio(&root, &id), (offsets, vec![]), "{mode:?}");
        assert!(live_recordings(&root).is_empty());
        drop(data);
    }
}

#[cfg(unix)]
#[test]
fn deleting_the_meeting_or_everything_takes_its_waiting_audio() {
    for way in WAYS {
        for all in [false, true] {
            for freed in [false, true] {
                if all && !freed {
                    // Delete all moves the refusing folder itself away.
                    continue;
                }
                let (app, id, _, refused) = save_refused(way, 2, Refused::new);
                let root = app.root();
                let refused = (!freed).then_some(refused);
                if all {
                    delete_all_in(&app.store, &app.state, &app.keeping, None).unwrap();
                } else {
                    delete_meeting_in(&app.store, &app.state, &id).unwrap();
                }
                assert_eq!(audio_files(&app.data.0), 0, "{way:?} {all} {freed}");
                assert!(app.store.next_offer().is_none());
                drop(refused);
                let (data, ..) = app.relaunch(AfterSessionKeep::Ask);
                let (store, offer) = launch(&root, AfterSessionKeep::Ask);
                assert!(offer.is_none(), "{way:?} {all} {freed}");
                assert!(store.list(None).meetings.is_empty());
                assert!(live_recordings(&root).is_empty());
                assert!(!root.join("undecided").exists());
                for word in [RECOVERED, SIBLING, "Marlgate"] {
                    assert!(holding(&data.0, word).is_empty(), "{way:?} {all} {freed}");
                }
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn a_crash_as_the_audio_is_left_waiting_loses_nothing() {
    for parts in [1, 2] {
        let app = App::unsaved_first_part();
        let mut offsets = vec![0];
        if parts == 2 {
            offsets.push(app.start(Some(SIBLING), true, true));
            app.stop(AfterSessionKeep::Ask, false);
        }
        let root = app.root();
        let refused = Refused::new(&root);
        app.store.interrupt_linked_for_test("audio left waiting");
        let keep = std::panic::AssertUnwindSafe(|| app.keep());
        assert!(std::panic::catch_unwind(keep).is_err());
        // Now both the checkpoint and the waiting copy name the recording.
        let (data, _, offer) = app.relaunch(AfterSessionKeep::Off);
        assert!(offer.is_none());
        drop(refused);
        let (store, offer) = launch(&root, AfterSessionKeep::Ask);
        assert!(offer.is_none());
        let meetings = store.list(None).meetings;
        assert_eq!(meetings.len(), 1);
        assert_eq!(audio(&root, &meetings[0].id), (offsets, vec![]));
        assert_settled(&root, &meetings[0].id);
        drop(data);
    }
}

/// The meeting's text is on disk by then, so nothing else needs the room the
/// audio takes. It is given up only if no file at all can say whose it is.
#[cfg(unix)]
#[test]
fn a_full_disk_costs_the_audio_only_if_nothing_can_name_it() {
    for checkpointed in [false, true] {
        let app = App::new();
        app.start(Some(RECOVERED), true, false);
        if checkpointed {
            app.checkpoint();
        }
        let root = app.root();
        let session = app.finish_recording();
        let refused = Refused::new(&root);
        app.store.refuse_copy_for_test();
        let outcome = app.end(session, AfterSessionKeep::Auto, false);
        assert_eq!(outcome, StopOutcome::Kept);
        let id = app.store.list(None).meetings[0].id.clone();
        let runtime = app.state.0.lock().unwrap();
        let said = runtime.end_prompt.clone().unwrap().error.unwrap();
        drop(runtime);
        if checkpointed {
            assert_eq!(said, recording_lifecycle::AUDIO_WAITS);
            // The checkpoint waits in its place, even if the person resumes.
            assert_eq!(app.store.waiting_audio(&id), [0]);
            drop(refused);
            let second = app.start(Some(SIBLING), true, true);
            app.checkpoint();
            assert_eq!(app.stop(AfterSessionKeep::Auto, false), StopOutcome::Kept);
            assert_eq!(audio(&root, &id), (vec![0, second], vec![]));
            assert_settled(&root, &id);
        } else {
            assert_eq!(said, "This session’s audio wasn’t saved.");
            assert_eq!(audio_files(&root), 0);
            assert_eq!(audio(&root, &id), (vec![], vec![0]));
        }
    }
}

/// How a waiting recording turns out never to play.
#[cfg(unix)]
#[test]
fn waiting_audio_that_is_gone_or_can_never_play_is_named_and_not_tried_again() {
    for loss in ["gone", "no timing", "damaged", "a folder", "no room"] {
        for at_launch in [false, true] {
            let (app, id, _, refused) = save_refused(Saved::Keep, 1, Refused::new);
            let root = app.root();
            drop(refused);
            let dir = live_recordings(&root).pop().unwrap();
            let timing = dir.join("audio.json");
            match loss {
                "gone" => fs::remove_dir_all(&dir).unwrap(),
                "no timing" => fs::remove_file(timing).unwrap(),
                "damaged" => fs::write(timing, b"{\"version\":1,").unwrap(),
                "a folder" => {
                    fs::remove_file(&timing).unwrap();
                    fs::create_dir(timing).unwrap();
                }
                _ => {
                    for n in 0..100 {
                        fs::create_dir_all(root.join(&id).join(format!("audio/{n}"))).unwrap();
                    }
                }
            }
            let (data, store) = if at_launch {
                let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
                assert!(offer.is_none(), "{loss}");
                (data, store)
            } else {
                (app.data, app.store)
            };
            assert!(playing(&store, &id).is_empty(), "{loss}");
            assert_eq!(store.missing_audio(&id), [0], "{loss} {at_launch}");
            assert!(store.waiting_audio(&id).is_empty(), "{loss} {at_launch}");
            assert!(!root.join("undecided").exists(), "{loss} {at_launch}");
            assert!(live_recordings(&root).is_empty(), "{loss} {at_launch}");
            assert_eq!(audio_files(&root), 0, "{loss} {at_launch}");
            drop(data);
        }
    }
}

#[cfg(unix)]
#[test]
fn waiting_audio_outlasts_a_meeting_that_cannot_be_read_but_not_one_that_is_gone() {
    for gone in [false, true] {
        let (app, id, offsets, refused) = save_refused(Saved::Keep, 2, Refused::new);
        let root = app.root();
        drop(refused);
        let file = root.join(&id).join("meeting.json");
        let good = fs::read(&file).unwrap();
        if gone {
            fs::remove_dir_all(root.join(&id)).unwrap();
        } else {
            fs::write(&file, b"{\"version\":99}").unwrap();
        }
        let (data, _, offer) = app.relaunch(AfterSessionKeep::Ask);
        assert!(offer.is_none());
        assert_eq!(audio_files(&root), if gone { 0 } else { 2 });
        assert_eq!(live_recordings(&root).len(), usize::from(!gone));
        if !gone {
            fs::write(&file, good).unwrap();
            launch(&root, AfterSessionKeep::Ask);
            assert_eq!(audio(&root, &id), (offsets, vec![]));
            assert_settled(&root, &id);
        }
        drop(data);
    }
}

/// Another program, such as a virus scanner, holds the audio files open:
/// Windows then refuses to move their folder. TalkQTE records no audio on
/// Windows yet; this checks only the move.
#[cfg(windows)]
#[test]
fn windows_audio_held_open_waits_and_is_moved_once_released() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let hold = |root: &Path| -> Vec<File> {
        let mut files = audio_paths(&root.join(".recording"));
        files.retain(|path| path.extension().is_some_and(|e| e == "aac"));
        assert!(!files.is_empty());
        let mut options = fs::OpenOptions::new();
        options.read(true).share_mode(FILE_SHARE_READ);
        files
            .iter()
            .map(|path| options.open(path).unwrap())
            .collect()
    };
    for way in WAYS {
        for parts in [1, 2] {
            for at_launch in [false, true] {
                let (app, id, offsets, held) = save_refused(way, parts, hold);
                let root = app.root();
                let waits = offsets[usize::from(way == Saved::Update)..].to_vec();
                assert_eq!(app.store.waiting_audio(&id), waits, "{way:?} {parts}");
                assert!(app.store.missing_audio(&id).is_empty());
                assert_eq!(audio_files(&root), offsets.len(), "{way:?} {parts}");
                if at_launch {
                    let (data, _, offer) = app.relaunch(AfterSessionKeep::Ask);
                    assert!(offer.is_none());
                    assert_eq!(audio_files(&root), offsets.len(), "{way:?} {parts}");
                    drop(held);
                    let (_, offer) = launch(&root, AfterSessionKeep::Ask);
                    assert!(offer.is_none());
                    assert_settled(&root, &id);
                    assert_eq!(audio(&root, &id), (offsets, vec![]), "{way:?} {parts}");
                    drop(data);
                } else {
                    drop(held);
                    assert_eq!(playing(&app.store, &id), offsets, "{way:?} {parts}");
                    assert_settled(&root, &id);
                }
            }
        }
    }
}
