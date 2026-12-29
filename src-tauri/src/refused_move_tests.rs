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

/// A second try that finds the recording gone, while the first has moved it
/// but not numbered its later part yet, takes no part for lost.
#[cfg(unix)]
#[test]
fn a_part_numbered_while_another_try_looks_is_not_noted_as_missing() {
    use std::sync::{mpsc::channel, Arc};
    let wait = std::time::Duration::from_millis(300);
    let (app, id, offsets, refused) = save_refused(Saved::Keep, 2, Refused::new);
    let root = app.root();
    let (_data, store, _) = app.relaunch(AfterSessionKeep::Off);
    drop(refused);
    let store = Arc::new(store);
    let (looked, first_goes_on) = channel();
    let (numbered, second_goes_on) = channel();
    let (joined, second) = channel();
    let (other, meeting) = (store.clone(), id.clone());
    store.during_for_test("recording moved", move || {
        let try_again = std::thread::spawn(move || {
            other.during_for_test("between the looks", move || {
                let _ = looked.send(());
                let _ = second_goes_on.recv_timeout(wait);
            });
            playing(&other, &meeting)
        });
        joined.send(try_again).unwrap();
        // Until it has looked once, or has to wait for this try.
        let _ = first_goes_on.recv_timeout(wait);
    });
    assert_eq!(playing(&store, &id), offsets);
    let _ = numbered.send(());
    assert_eq!(second.recv().unwrap().join().unwrap(), offsets);
    assert_settled(&root, &id);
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
/// audio takes. The checkpoint, written before the text, can wait in place of
/// a copy that finds no room. Only if neither could be written is the audio
/// given up, by the next launch, and the meeting says so at once.
#[cfg(unix)]
#[test]
fn a_full_disk_costs_the_audio_only_if_nothing_can_name_it() {
    for checkpoint in ["earlier", "at the save", "none"] {
        let app = App::new();
        app.start(Some(RECOVERED), true, false);
        match checkpoint {
            "earlier" => app.checkpoint(),
            "none" => app.store.fail_next_checkpoint_for_test(),
            _ => {}
        }
        let root = app.root();
        let session = app.finish_recording();
        let refused = Refused::new(&root);
        app.store.refuse_copy_for_test();
        let outcome = app.end(session, AfterSessionKeep::Auto, false);
        assert_eq!(outcome, StopOutcome::Kept);
        let id = app.store.list(None).meetings[0].id.clone();
        let prompt = app.state.0.lock().unwrap().end_prompt.clone();
        let said = prompt.unwrap().error.unwrap();
        assert_eq!(audio_files(&root), 1);
        drop(refused);
        if checkpoint == "none" {
            assert_eq!(said, "This session’s audio wasn’t saved.");
            let (data, ..) = app.relaunch(AfterSessionKeep::Ask);
            assert_eq!(audio_files(&root), 0);
            assert_eq!(audio(&root, &id), (vec![], vec![0]));
            drop(data);
        } else {
            assert_eq!(said, recording_lifecycle::AUDIO_WAITS);
            // It is not written over if the person resumes.
            let first = live_recordings(&root).pop().unwrap();
            let held = Refused::folder(&first);
            assert_eq!(app.store.waiting_audio(&id), [0]);
            drop(held);
            let second = app.start(Some(SIBLING), true, true);
            app.checkpoint();
            assert_eq!(app.stop(AfterSessionKeep::Auto, false), StopOutcome::Kept);
            assert_eq!(audio(&root, &id), (vec![0, second], vec![]));
            assert_settled(&root, &id);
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

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
const FILE_HANDLES: libc::rlim_t = 256;

/// Lets this process open only a few files, so that using them all up leaves
/// the rest for everything else. Without this, one process may open half of
/// all the files a Mac allows, and two test runs at once leave it none.
#[cfg(unix)]
fn limit_file_handles() {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: both calls only use `limit`, which outlives them.
    unsafe {
        assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit), 0);
        limit.rlim_cur = limit.rlim_cur.min(FILE_HANDLES);
        assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &limit), 0);
    }
}

/// What a passing error keeps TalkQTE from reading or writing as the audio is
/// moved. Dropping the result ends it.
#[cfg(unix)]
fn passing_error(kind: &str, root: &Path) -> Box<dyn std::any::Any> {
    struct Restore(PathBuf, u32);
    impl Drop for Restore {
        fn drop(&mut self) {
            set_mode(&self.0, self.1);
        }
    }
    let refuse = |path: PathBuf, during: u32, after: u32| {
        set_mode(&path, during);
        Restore(path, after)
    };
    match kind {
        "no file handles" => {
            limit_file_handles();
            let mut held = Vec::new();
            while let Ok(file) = File::open("/dev/null") {
                held.push(file);
            }
            assert!(held.len() < FILE_HANDLES as usize);
            Box::new(held)
        }
        "list" => Box::new((
            refuse(root.join(".recording"), 0o500, 0o700),
            refuse(root.join("index.json"), 0o000, 0o600),
        )),
        "timing" => {
            let dir = live_recordings(root).pop().unwrap();
            Box::new(refuse(dir.join("audio.json"), 0o000, 0o600))
        }
        "queue" => {
            let queue = root.join("undecided");
            fs::create_dir_all(&queue).unwrap();
            Box::new((
                refuse(root.join(".recording"), 0o500, 0o700),
                refuse(queue, 0o500, 0o700),
            ))
        }
        _ => {
            // Another copy of the app replaced a damaged deletion record.
            let name = root.file_name().unwrap().to_str().unwrap();
            let dir = root.with_file_name(format!("{name}.deletions"));
            fs::create_dir_all(&dir).unwrap();
            let epoch = crate::meeting_history::new_id().unwrap();
            let record = format!("{{\"ids\":{{}},\"all_at\":null,\"epoch\":\"{epoch}\"}}");
            fs::write(dir.join("ids.json"), record).unwrap();
            Box::new(())
        }
    }
}

#[cfg(unix)]
const PASSING: [&str; 5] = [
    "no file handles",
    "list",
    "timing",
    "queue",
    "deletion record",
];

/// Run alone in its own process: the shortage of file handles would reach
/// tests beside it.
#[cfg(unix)]
#[test]
fn a_passing_error_never_costs_the_audio() {
    const NAME: &str = "a_passing_error_never_costs_the_audio";
    if std::env::var_os("TALKQTE_TEST_ALONE").is_none() {
        let name = std::thread::current().name().unwrap().to_owned();
        assert!(name.ends_with(NAME));
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--test-threads=1"])
            .env("TALKQTE_TEST_ALONE", "1")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        return;
    }
    let mut lost = Vec::new();
    for error in PASSING {
        for way in WAYS {
            for (checkpointed, at_launch) in
                [(false, false), (false, true), (true, false), (true, true)]
            {
                let (app, id, offsets, said, noted) = save_during(error, way, checkpointed);
                let root = app.root();
                // Nothing in this run may change after the record did.
                let opened = if at_launch || error == "deletion record" {
                    offsets.clone()
                } else {
                    playing(&app.store, &id)
                };
                let (data, _, offer) = app.relaunch(AfterSessionKeep::Ask);
                let found = audio(&root, &id);
                if offer.is_some()
                    || (way != Saved::Recovery && said != Some(recording_lifecycle::AUDIO_WAITS))
                    || noted
                    || opened != offsets
                    || found != (offsets, vec![])
                {
                    lost.push(format!(
                        "{error}, {way:?}, checkpoint {checkpointed}, launch {at_launch}: \
                         {said:?} {noted} {opened:?} {found:?}"
                    ));
                }
                drop(data);
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

/// Saves a meeting, with `error` lasting from when its text is on disk until
/// its audio was tried. Returns it with where its parts start, what the person
/// is told, and whether the meeting names any part as lost.
#[cfg(unix)]
fn save_during(
    error: &'static str,
    way: Saved,
    checkpointed: bool,
) -> (App, String, Vec<u64>, Option<&'static str>, bool) {
    let mut app = App::new();
    app.start(Some(RECOVERED), true, false);
    let mut offsets = vec![0];
    if way == Saved::Update {
        assert_eq!(app.stop(AfterSessionKeep::Auto, false), StopOutcome::Kept);
        offsets.push(app.start(Some(SIBLING), true, true));
    }
    if checkpointed || way == Saved::Recovery {
        app.checkpoint();
    }
    let root = app.root();
    let begin = {
        let root = root.clone();
        move || passing_error(error, &root)
    };
    match way {
        Saved::AtStop | Saved::Update => {
            let session = app.finish_recording();
            app.store.during_attachment_for_test(begin);
            let outcome = app.end(session, AfterSessionKeep::Auto, false);
            assert_eq!(outcome, StopOutcome::Kept);
        }
        Saved::Keep => {
            app.stop(AfterSessionKeep::Ask, false);
            app.store.during_attachment_for_test(begin);
            app.keep();
        }
        Saved::Recovery => {
            let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
            app = App {
                store,
                data,
                ..App::new()
            };
            app.keeping.0.lock().unwrap().recovery = offer;
            app.store.during_attachment_for_test(begin);
            answer(&app, true).unwrap().unwrap();
        }
    }
    let id = app.store.list(None).meetings[0].id.clone();
    let said = {
        let keeping = app.keeping.0.lock().unwrap();
        keeping.kept.as_ref().and_then(|kept| kept.audio_save_error)
    };
    // As the meeting's folder has it: reading it through the store retries.
    let noted = root.join(&id).join("audio-missing.json").exists();
    (app, id, offsets, said, noted)
}

/// The notebook asks for the parts and the notices at the same time.
#[cfg(unix)]
#[test]
fn two_reads_at_once_hide_no_part_of_two_waiting_recordings() {
    for _ in 0..40 {
        let (app, id, first) = first_part_waits();
        let root = app.root();
        let second = app.start(Some(SIBLING), true, true);
        assert_eq!(app.stop(AfterSessionKeep::Auto, false), StopOutcome::Kept);
        assert_eq!(live_recordings(&root).len(), 2);
        Refused::free(&first);
        let shown = std::thread::scope(|scope| {
            let plays = scope.spawn(|| playing(&app.store, &id));
            let named =
                scope.spawn(|| (app.store.waiting_audio(&id), app.store.missing_audio(&id)));
            let (waiting, missing) = named.join().unwrap();
            assert!(missing.is_empty());
            let mut shown = [plays.join().unwrap(), waiting].concat();
            shown.sort_unstable();
            shown.dedup();
            shown
        });
        assert_eq!(shown, [0, second]);
        assert_eq!(playing(&app.store, &id), [0, second]);
        assert_settled(&root, &id);
    }
}

/// A kept meeting whose first part waits: only that recording is refused.
#[cfg(unix)]
fn first_part_waits() -> (App, String, PathBuf) {
    let (app, id, _, refused) = save_refused(Saved::Keep, 1, Refused::new);
    drop(refused);
    let first = live_recordings(&app.root()).pop().unwrap();
    std::mem::forget(Refused::folder(&first));
    (app, id, first)
}

/// An update recovered after a crash is staged inside the meeting while the
/// parts before it still wait outside.
#[cfg(unix)]
#[test]
fn an_update_kept_behind_waiting_audio_is_named_and_follows_it() {
    for between in [false, true] {
        for at_launch in [false, true] {
            let (app, id, first) = first_part_waits();
            let root = app.root();
            let mut offsets = vec![0];
            if between {
                offsets.push(app.start(Some("Marlgate"), true, true));
                assert_eq!(app.stop(AfterSessionKeep::Auto, false), StopOutcome::Kept);
            }
            offsets.push(app.start(Some(SIBLING), true, true));
            app.checkpoint();
            let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
            let app = App {
                store,
                data,
                ..App::new()
            };
            app.keeping.0.lock().unwrap().recovery = Some(offer.unwrap());
            answer(&app, true).unwrap().unwrap();
            for _ in 0..2 {
                assert!(playing(&app.store, &id).is_empty());
                assert_eq!(app.store.waiting_audio(&id), offsets);
                assert!(app.store.missing_audio(&id).is_empty());
                assert!(app.store.audio_waits(&id));
                assert!(app.store.next_offer().is_none());
            }
            Refused::free(&first);
            let (data, store) = if at_launch {
                let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
                assert!(offer.is_none());
                (data, store)
            } else {
                (app.data, app.store)
            };
            assert_eq!(playing(&store, &id), offsets, "{between} {at_launch}");
            assert!(!store.audio_waits(&id));
            assert_eq!(audio(&root, &id), (offsets, vec![]));
            assert_settled(&root, &id);
            drop(data);
        }
    }
}

#[cfg(unix)]
#[test]
fn every_part_of_a_waiting_recording_that_disappears_is_named() {
    for lost in ["all", "the later part", "all, before the save"] {
        for at_launch in [false, true] {
            let app = App::unsaved_first_part();
            let root = app.root();
            let second = app.start(Some(SIBLING), true, true);
            app.stop(AfterSessionKeep::Ask, false);
            let dir = live_recordings(&root).pop().unwrap();
            if lost == "all, before the save" {
                fs::remove_dir_all(&dir).unwrap();
            }
            let refused = Refused::new(&root);
            let (id, _) = app.keep();
            drop(refused);
            match lost {
                "all" => fs::remove_dir_all(&dir).unwrap(),
                "the later part" => fs::remove_dir_all(later_part(&root)).unwrap(),
                _ => {}
            }
            let (data, store) = if at_launch {
                let (data, store, _) = app.relaunch(AfterSessionKeep::Ask);
                (data, store)
            } else {
                (app.data, app.store)
            };
            let (plays, named) = if lost == "the later part" {
                (vec![0], vec![second])
            } else {
                (vec![], vec![0, second])
            };
            assert_eq!(playing(&store, &id), plays, "{lost} {at_launch}");
            assert_eq!(store.missing_audio(&id), named, "{lost} {at_launch}");
            assert!(store.waiting_audio(&id).is_empty(), "{lost} {at_launch}");
            drop(data);
        }
    }
}

#[cfg(unix)]
#[test]
fn a_nearly_full_meeting_gives_up_and_names_the_part_that_cannot_fit() {
    for at_launch in [false, true] {
        let (app, id, offsets, refused) = save_refused(Saved::Keep, 2, Refused::new);
        let root = app.root();
        for n in 0..99 {
            fs::create_dir_all(root.join(&id).join(format!("audio/{n}"))).unwrap();
        }
        drop(refused);
        let (data, store) = if at_launch {
            let (data, store, _) = app.relaunch(AfterSessionKeep::Ask);
            (data, store)
        } else {
            (app.data, app.store)
        };
        assert_eq!(playing(&store, &id), offsets[..1]);
        assert_eq!(store.missing_audio(&id), offsets[1..], "{at_launch}");
        assert!(store.waiting_audio(&id).is_empty(), "{at_launch}");
        assert_eq!(audio_files(&root), 1);
        assert!(!store.audio_waits(&id));
        drop(data);
    }
}

/// Only its own copies hold no text. A resumed session whose update failed
/// keeps what it holds, even if the meeting never had a transcript or notes.
#[cfg(unix)]
#[test]
fn an_update_without_a_transcript_or_notes_is_still_offered() {
    for focus in [vec![], vec!["Fictional topic".to_owned()]] {
        let app = App::unsaved_first_part();
        let root = app.root();
        let (id, _) = app.keep();
        let file = root.join(&id).join("meeting.json");
        let mut meeting: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        meeting["transcript"] = serde_json::json!([]);
        fs::write(&file, serde_json::to_vec(&meeting).unwrap()).unwrap();
        let second = app.start(None, true, true);
        app.state.0.lock().unwrap().engine.state.focus = focus.clone();
        app.checkpoint();
        let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
        assert_eq!(offer.expect("still offered").content.focus, focus);
        assert_eq!(playing(&store, &id), [0]);
        assert!(!playing(&store, &id).contains(&second));
        assert_eq!(audio_files(&root), 2);
        drop(data);
    }
}

/// Discarding a resumed part, or leaving a meeting whose save failed, must
/// not take audio that could not be checked just then.
#[cfg(unix)]
#[test]
fn audio_that_cannot_be_checked_outlasts_a_discard_and_a_new_session() {
    // The checkpoint waits for the saved first part, as nothing could be
    // written, and the list cannot be read when the resumed part is discarded.
    let app = App::unsaved_first_part();
    let root = app.root();
    let refused = Refused::new(&root);
    app.store.refuse_copy_for_test();
    let (id, _) = app.keep();
    drop(refused);
    let first = live_recordings(&root).pop().unwrap();
    let held = Refused::folder(&first);
    app.start(Some("Fernhollow"), true, true);
    app.fail_update(&id, AfterSessionKeep::Ask);
    set_mode(&root.join("index.json"), 0o000);
    let checked = discard(&app);
    set_mode(&root.join("index.json"), 0o600);
    // The part goes whole, and the person hears that an older copy may remain.
    assert_eq!(checked, Ok(false));
    assert!(holding(&root, "Fernhollow").is_empty());
    assert_eq!(app.store.waiting_audio(&id), [0]);
    drop(held);
    assert_eq!(playing(&app.store, &id), [0]);

    // A meeting whose save failed waits, although its copy cannot be read.
    for update in [false, true] {
        let app = App::new();
        let root = app.root();
        app.start(Some(RECOVERED), true, false);
        if update {
            app.stop_as_app(AfterSessionKeep::Auto, false);
            app.start(Some(SIBLING), true, true);
        }
        app.store.fail_next_index_commit_for_test();
        app.stop_as_app(AfterSessionKeep::Auto, false);
        let copy = root.join("recovery.json");
        set_mode(&copy, 0o000);
        recording_lifecycle::discard_ended_in(&app.recordings, &app.store);
        set_mode(&copy, 0o600);
        assert_eq!(audio_files(&root), 1 + usize::from(update));
    }
}

/// What the notebook reads of a meeting while a session runs or waits for an
/// answer: each of these looks for audio that waits.
#[cfg(unix)]
type Read = fn(&Store, &str);

#[cfg(unix)]
const READS: [(&str, Read); 6] = [
    ("the parts to play", |store, id| drop(store.audio_parts(id))),
    ("the audio that waits", |store, id| {
        drop(store.waiting_audio(id));
    }),
    ("the audio that is missing", |store, id| {
        drop(store.missing_audio(id));
    }),
    ("the notice after a Stop", |store, id| {
        store.audio_waits(id);
    }),
    ("the meeting", |store, id| drop(store.open_meeting(id))),
    ("the offers", |store, _| drop(store.next_offer())),
];

/// A kept meeting and a resumed part whose Stop failed. With `text_saved` its
/// text is in the meeting by now, and its audio is still the session's.
#[cfg(unix)]
fn failed_part(mode: AfterSessionKeep, text_saved: bool) -> (App, String, u64) {
    let app = App::unsaved_first_part();
    let (id, _) = app.keep();
    let second = app.start(Some(SIBLING), true, true);
    app.store.fail_next_index_commit_for_test();
    assert_eq!(app.stop_as_app(mode, false), StopOutcome::ResumedFailed);
    if text_saved {
        let content = app.state.0.lock().unwrap().engine.keepable_meeting(false);
        app.store.update(&id, content.unwrap()).unwrap();
    }
    (app, id, second)
}

#[cfg(unix)]
#[test]
fn reading_a_meeting_never_moves_the_recording_of_the_session_open_now() {
    for mode in MODES {
        for checkpointed in [false, true] {
            for (name, read) in READS {
                let case = format!("{name}, {mode:?}, checkpoint {checkpointed}");
                let (app, id, second) = failed_part(mode, true);
                let root = app.root();
                let folder = live_recordings(&root);
                // Ended and unanswered.
                read(&app.store, &id);
                assert_eq!(live_recordings(&root), folder, "{case}");
                // Running.
                let third = app.start(Some("Fernhollow"), true, true);
                read(&app.store, &id);
                if checkpointed {
                    app.checkpoint();
                    read(&app.store, &id);
                }
                assert_eq!(live_recordings(&root), folder, "{case}");
                assert_eq!(playing(&app.store, &id), [0], "{case}");
                // The session decides about it, so nothing says it waits.
                assert!(app.store.waiting_audio(&id).is_empty(), "{case}");
                assert!(app.store.missing_audio(&id).is_empty(), "{case}");
                let outcome = app.stop_as_app(mode, false);
                assert_eq!(outcome, StopOutcome::Kept, "{case}");
                let said = app.keeping.0.lock().unwrap();
                assert_eq!(said.kept.as_ref().unwrap().audio_save_error, None);
                drop(said);
                let (data, ..) = app.relaunch(mode);
                let found = audio(&root, &id);
                assert_eq!(found, (vec![0, second, third], vec![]), "{case}");
                assert_settled(&root, &id);
                drop(data);
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn a_part_can_still_be_discarded_after_its_meeting_was_opened() {
    for (name, read) in READS {
        let (app, id, _) = failed_part(AfterSessionKeep::Ask, false);
        let root = app.root();
        read(&app.store, &id);
        discard(&app).unwrap();
        assert_eq!(audio_files(&root), 1, "{name}");
        assert_eq!(playing(&app.store, &id), [0], "{name}");
        assert!(holding(&root, SIBLING).is_empty(), "{name}");
    }
}

/// The person's confirmed Discard of the session that ended.
#[cfg(unix)]
fn discard(app: &App) -> Result<bool, recording_lifecycle::DiscardRefused> {
    let (ids, session) = {
        let runtime = app.state.0.lock().unwrap();
        let engine = &runtime.engine;
        (engine.capture_ids().unwrap(), engine.history_session())
    };
    let how = crate::meeting_history::LetGo::Discarded;
    recording_lifecycle::let_go_in(&app.recordings, &app.store, session, &ids, how)
}

/// A queued file nobody can read says nothing about meetings the person was
/// asked about and left.
#[cfg(unix)]
#[test]
fn an_unreadable_queued_file_keeps_no_audio_that_nobody_saved() {
    for mode in MODES {
        let app = App::new();
        let root = app.root();
        let queue = root.join("undecided");
        fs::create_dir_all(&queue).unwrap();
        fs::write(queue.join("ab".repeat(16)), b"{damaged").unwrap();
        let mut saved = 0;
        for line in [RECOVERED, SIBLING, "Marlgate"] {
            app.start(Some(line), true, false);
            saved += usize::from(app.stop(mode, false) == StopOutcome::Kept);
        }
        app.start(Some("Fernhollow"), false, false);
        assert_eq!(saved, if mode == AfterSessionKeep::Auto { 3 } else { 0 });
        assert_eq!(audio_files(&root), saved, "{mode:?}");
        assert!(live_recordings(&root).is_empty(), "{mode:?}");
    }
}

/// Nothing can be queued, so the checkpoint names the audio that waits.
#[cfg(unix)]
#[test]
fn a_part_recorded_after_audio_that_waits_by_the_checkpoint_goes_behind_it() {
    for mode in MODES {
        for (checkpointed, queue_freed) in [(false, false), (true, false), (false, true)] {
            for opened in [false, true] {
                let case = format!("{mode:?} {checkpointed} {queue_freed} {opened}");
                let app = App::unsaved_first_part();
                let root = app.root();
                let queue = root.join("undecided");
                fs::write(&queue, b"in the way").unwrap();
                let refused = Refused::new(&root);
                let (id, said) = app.keep();
                assert_eq!(said, Some(recording_lifecycle::AUDIO_WAITS));
                assert_eq!(app.store.waiting_audio(&id), [0], "{case}");
                drop(refused);
                let second = app.start(Some(SIBLING), true, true);
                if checkpointed {
                    let _ = app.try_checkpoint();
                }
                if opened {
                    assert!(!playing(&app.store, &id).contains(&second), "{case}");
                }
                if queue_freed {
                    fs::remove_file(&queue).unwrap();
                }
                let outcome = app.stop_as_app(mode, false);
                assert_eq!(outcome, StopOutcome::Kept, "{case}");
                let _ = fs::remove_file(&queue);
                let (data, ..) = app.relaunch(mode);
                assert_eq!(audio(&root, &id), (vec![0, second], vec![]), "{case}");
                assert_settled(&root, &id);
                drop(data);
            }
        }
    }
}

/// The earlier recording still cannot move, and no file can name the later
/// one: out of order is better than lost.
#[cfg(unix)]
#[test]
fn a_part_that_can_neither_wait_nor_go_behind_is_kept_all_the_same() {
    let app = App::unsaved_first_part();
    let root = app.root();
    let queue = root.join("undecided");
    fs::write(&queue, b"in the way").unwrap();
    let refused = Refused::new(&root);
    let (id, _) = app.keep();
    drop(refused);
    let first = live_recordings(&root).pop().unwrap();
    let held = Refused::folder(&first);
    let second = app.start(Some(SIBLING), true, true);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    assert_eq!(playing(&app.store, &id), [second]);
    assert_eq!(app.store.waiting_audio(&id), [0]);
    fs::remove_file(&queue).unwrap();
    drop(held);
    let (data, ..) = app.relaunch(AfterSessionKeep::Ask);
    // The later part keeps the number it was given first.
    assert_eq!(audio(&root, &id), (vec![second, 0], vec![]));
    // The player gets them in meeting order, each with its own number.
    let store = Store::open(Some(root.clone()), false);
    let listed: Vec<_> = listed_audio(&store, &id)
        .iter()
        .map(|part| (part.offset_ms, part.part))
        .collect();
    assert_eq!(listed, [(0, 1), (second, 0)]);
    assert_settled(&root, &id);
    drop(data);
}

/// An update kept after a crash is staged behind audio that waits, and the
/// meeting's last room goes to that audio.
#[cfg(unix)]
#[test]
fn a_staged_update_without_room_is_given_up_and_every_part_of_it_named() {
    for at_launch in [false, true] {
        let (app, id, first) = first_part_waits();
        let root = app.root();
        let second = app.start(Some(SIBLING), true, true);
        app.fail_update(&id, AfterSessionKeep::Ask);
        let third = app.start(Some("Marlgate"), true, true);
        app.checkpoint();
        for n in 0..99 {
            fs::create_dir_all(root.join(&id).join(format!("audio/{n}"))).unwrap();
        }
        let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
        let app = App {
            store,
            data,
            ..App::new()
        };
        app.keeping.0.lock().unwrap().recovery = Some(offer.unwrap());
        answer(&app, true).unwrap().unwrap();
        assert_eq!(app.store.waiting_audio(&id), [0, second, third]);
        Refused::free(&first);
        let (data, store) = if at_launch {
            let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
            assert!(offer.is_none());
            (data, store)
        } else {
            (app.data, app.store)
        };
        assert_eq!(playing(&store, &id), [0], "{at_launch}");
        assert_eq!(store.missing_audio(&id), [second, third], "{at_launch}");
        assert!(store.waiting_audio(&id).is_empty(), "{at_launch}");
        assert!(!store.audio_waits(&id));
        assert_eq!(audio_files(&root), 1);
        assert!(!root.join("undecided").exists());
        drop(data);
    }
}
