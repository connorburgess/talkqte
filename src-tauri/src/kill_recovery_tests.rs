//! A recording process that is really killed, and what the next launches find.
//!
//! The other crash tests drop objects or unwind a panic inside this process.
//! Here a second process of this test binary records through the app's own
//! session, checkpoint and audio code, with fictional speech and synthetic
//! audio. It stops at a known point, says so, and is then ended by the system
//! (`SIGKILL`, or `TerminateProcess` on Windows), so nothing of it can clean
//! up. This does not start the built app, and says nothing about power loss.
use super::*;
use crate::audio_recording::Manifest;
use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const FOLDER: &str = "TALKQTE_TEST_KILLED_FOLDER";
const POINT: &str = "TALKQTE_TEST_KILLED_AT";
const RECORDS: &str = "record_until_killed";
/// Begins the line that says how much audio the encoders took, in ms.
const HELD: &str = "held with audio to ";
/// A guard against a hang, never what a test waits for.
const TOO_LONG: Duration = Duration::from_secs(120);
const CHUNK_MS: u64 = 100;
const TRACKS: [Track; 2] = [Track::Microphone, Track::Call];

const CHECKPOINTED: &str = "between two checkpoints";
const PARTWAY: &str = "partway through the recovery copy";
const UNPLACED: &str = "before the recovery copy is in place";
const POINTS: [&str; 6] = [CHECKPOINTED, PARTWAY, UNPLACED, PREPARED, WRITTEN, LISTED];

/// Killed when dropped, so a failed test leaves no process behind. If this
/// process is itself killed, the other one sees its standard input close.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Recording {
    process: Process,
    data: DataFolder,
}

impl Recording {
    fn start(point: &str) -> Self {
        let data = DataFolder::new("killed");
        // Test names leave out the crate's own.
        let (_, module) = module_path!().split_once("::").unwrap();
        let process = Command::new(std::env::current_exe().unwrap())
            .arg(format!("{module}::{RECORDS}"))
            .args(["--exact", "--ignored", "--nocapture", "--test-threads=1"])
            .env(FOLDER, &data.0)
            .env(POINT, point)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            process: Process(process),
            data,
        }
    }

    /// Kills it where it holds. Returns its folder, and up to where it had
    /// given audio to the encoders.
    fn kill(self) -> (DataFolder, u64) {
        let Self { mut process, data } = self;
        let printed = BufReader::new(process.0.stdout.take().unwrap());
        let (said, says) = mpsc::channel();
        std::thread::spawn(move || {
            for line in printed.lines().map_while(Result::ok) {
                let _ = said.send(line);
            }
        });
        let heard_ms = loop {
            // Fails at once if the process ends before it holds.
            let line = says.recv_timeout(TOO_LONG).expect("it never held");
            if let Some((_, ms)) = line.split_once(HELD) {
                break ms.parse().unwrap();
            }
        };
        let id = process.0.id();
        // `wait` closes it, and the process could then end itself first.
        let input = process.0.stdin.take();
        process.0.kill().unwrap();
        let status = process.0.wait().unwrap();
        drop(input);
        #[cfg(unix)]
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&status),
            Some(libc::SIGKILL)
        );
        // What `kill` gives as the exit code; a test process that ends by
        // itself has another.
        #[cfg(windows)]
        assert_eq!(status.code(), Some(1));
        // The app leaves alone what a process wrote for as long as the system
        // knows that process. Windows still does for a moment after it ended,
        // and for as long as anything holds a handle to it, as this test did.
        drop(process);
        let since = std::time::Instant::now();
        while Store::knows_process_for_test(id) {
            assert!(
                since.elapsed() < TOO_LONG,
                "the system still knows the killed process {id}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        (data, heard_ms)
    }
}

/// The encoder the app records with, or a synthetic one where it has none.
/// Says when each chunk has been taken.
struct Heard(Box<dyn Encoder>, mpsc::Sender<()>);

impl Encoder for Heard {
    fn write(&mut self, samples: &[f32]) -> Result<(), String> {
        self.0.write(samples)?;
        self.1.send(()).map_err(|e| e.to_string())
    }

    fn finish(self: Box<Self>) -> Result<(), String> {
        self.0.finish()
    }
}

fn hold(heard_ms: u64) {
    println!("\n{HELD}{heard_ms}");
    loop {
        std::thread::park();
    }
}

/// The process that is killed. It never ends by itself.
#[test]
#[ignore = "started by the tests below, which kill it"]
fn record_until_killed() {
    let (Some(folder), Ok(point)) = (std::env::var_os(FOLDER), std::env::var(POINT)) else {
        return;
    };
    let point = POINTS.into_iter().find(|known| *known == point).unwrap();
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        std::process::exit(2);
    });

    let root = PathBuf::from(folder).join(crate::meeting_history::DIR);
    let store = Store::open(Some(root.clone()), false);
    let (keeping, notes) = (Keeping::default(), Default::default());
    let recordings = recording_lifecycle::state();
    let mut engine = Engine::live();
    engine.set_record_audio(true);
    engine.start().unwrap();
    engine.set_sources(SessionSources::system_audio());
    store.begin_capture(&engine);
    let session = engine.session();
    let (taken, takes) = mpsc::channel();
    let encoder = crate::audio_recording::encoder().unwrap_or_else(synthetic_encoder);
    let encoder: OpenEncoder =
        Arc::new(move |path| Ok(Box::new(Heard(encoder(path)?, taken.clone()))));
    let started =
        recording_lifecycle::start_in(recordings, &store, session, true, false, Some(encoder), {
            |reason| panic!("{reason}")
        });
    let StartOutcome::Started(tee) = started else {
        panic!("a fictional recording should start");
    };

    // Audio at the pace of a call, until the recorder has noted how long both
    // tracks are, then a little more.
    let part = live_recordings(&root).pop().unwrap();
    let noted = || Manifest::read(&part).is_some_and(|m| m.tracks.len() == TRACKS.len());
    let mut heard_ms = 0;
    let mut more = 5;
    while more > 0 {
        if noted() {
            more -= 1;
        }
        for track in TRACKS {
            let tone = |n: usize| (n as f32 * 0.2).sin() * 0.3;
            let samples: Vec<_> = (0..CHUNK_MS as usize * 16).map(tone).collect();
            tee.send(track, heard_ms, &samples);
            takes.recv_timeout(TOO_LONG).unwrap();
        }
        heard_ms += CHUNK_MS;
        std::thread::sleep(Duration::from_millis(CHUNK_MS));
    }

    engine.advance(heard_ms);
    let state = state_with(Runtime {
        engine,
        ..Runtime::default()
    });
    let say = |word: &str| {
        let segment = Segment {
            end_ms: None,
            id: format!("fictional-{word}"),
            at_ms: 1_000,
            speaker: "You".into(),
            speaker_id: None,
            text: format!("The {word} crates ship on Friday."),
        };
        let engine = &mut state.0.lock().unwrap().engine;
        engine
            .ingest_from(session, LineOrigin::Microphone, segment)
            .unwrap();
    };
    let mut checkpoints = RecoveryCheckpoints::default();
    // What the app does every 15 seconds.
    let mut checkpoint =
        || checkpoint_live_session(&store, &state, &keeping, MODE, &mut checkpoints);

    say(RECOVERED);
    {
        let engine = &mut state.0.lock().unwrap().engine;
        let id = engine.state.session.clone();
        let line = format!("fictional-{RECOVERED}");
        engine.mark_transcript_line(&id, &line, true).unwrap();
    }
    checkpoint();
    match point {
        CHECKPOINTED => hold(heard_ms),
        PARTWAY | UNPLACED => {
            say(SIBLING);
            store.during_for_test(point, move || hold(heard_ms));
            checkpoint();
        }
        _ => {
            recording_lifecycle::finish_in(recordings, session, 0);
            state.0.lock().unwrap().engine.end();
            store.during_for_test(point, move || hold(heard_ms));
            handle_live_session_ended(
                &store, MODE, &state, &keeping, &notes, recordings, session, false,
            );
        }
    }
    panic!("it went past {point}");
}

/// What the app does with a meeting unless the person chose otherwise.
const MODE: AfterSessionKeep = AfterSessionKeep::Auto;

/// The first launch after the kill, as `manage` does it.
fn launched(data: DataFolder) -> App {
    let store = Store::open(Some(data.meetings()), false);
    App {
        keeping: keeping_at_launch(&store, MODE),
        store,
        data,
        ..App::new()
    }
}

/// How much of a track is whole: its complete AAC frames, or the synthetic
/// encoder's 16-bit samples. The frames are counted, not decoded.
fn readable_ms(path: &Path) -> u64 {
    let bytes = fs::read(path).unwrap();
    if !cfg!(target_os = "macos") {
        return bytes.len() as u64 / 2 / 16;
    }
    let (mut at, mut frames) = (0, 0);
    while let Some(header) = bytes.get(at..at + 7) {
        assert!(header[0] == 0xff && header[1] & 0xf0 == 0xf0, "{path:?}");
        let length = usize::from(header[3] & 3) << 11
            | usize::from(header[4]) << 3
            | usize::from(header[5]) >> 5;
        if length < 7 || at + length > bytes.len() {
            break;
        }
        at += length;
        frames += 1;
    }
    frames * 1024 / 16
}

/// Every track in `part` can be read at least as far as the app noted, and
/// to within half a second of what the encoders had been given.
fn assert_audio(part: &Path, heard_ms: u64, tag: &str) {
    let noted = Manifest::read(part).unwrap().tracks;
    assert_eq!(noted.len(), TRACKS.len(), "{tag}");
    for track in TRACKS {
        let noted_ms = noted[&track].duration_ms;
        let readable_ms = readable_ms(&part.join(track.file()));
        let tag = format!("{tag}, {track:?}: {noted_ms}, {readable_ms}, {heard_ms}");
        assert!(0 < noted_ms && noted_ms <= readable_ms, "{tag}");
        assert!(heard_ms <= readable_ms + 500, "{tag}");
    }
}

/// The words and the audio are on disk, so that finding none later means
/// something.
fn assert_on_disk(data: &DataFolder, words: &[(&str, bool)], tag: &str) {
    for (word, _) in words {
        assert!(!holding(&data.0, word).is_empty(), "{tag}: {word}");
    }
    assert_eq!(audio_files(&data.0), TRACKS.len(), "{tag}");
}

/// No file holds a word that is not in `lines`.
fn assert_only(app: &App, lines: &[(&str, bool)], tag: &str) {
    for word in [RECOVERED, SIBLING] {
        if !lines.iter().any(|(kept, _)| *kept == word) {
            let left = holding(&app.data.0, word);
            assert_eq!(left, Vec::<PathBuf>::new(), "{tag}: {word}");
        }
    }
}

fn assert_nothing_left(app: &App, tag: &str) {
    assert_eq!(on_screen(app), NOTHING, "{tag}");
    assert!(app.store.list(None).meetings.is_empty(), "{tag}");
    assert_only(app, &[], tag);
    assert_eq!(audio_files(&app.data.0), 0, "{tag}");
    assert!(live_recordings(&app.root()).is_empty(), "{tag}");
}

/// One saved meeting with these lines and its audio, and nothing to answer.
fn assert_saved(app: &App, lines: &[(&str, bool)], heard_ms: u64, tag: &str) {
    assert_eq!(on_screen(app), NOTHING, "{tag}");
    let id = only_meeting(app);
    assert_eq!(saved(app, &id), expect(lines), "{tag}");
    assert_only(app, lines, tag);
    assert_eq!(audio(&app.root(), &id), (vec![0], vec![]), "{tag}");
    assert_audio(&app.store.audio_parts(&id)[0].0, heard_ms, tag);
    assert_eq!(audio_files(&app.data.0), TRACKS.len(), "{tag}");
    assert!(live_recordings(&app.root()).is_empty(), "{tag}");
}

/// One offer with these lines, whose audio waits where it was recorded.
fn assert_offered(app: &App, lines: &[(&str, bool)], heard_ms: u64, tag: &str) {
    assert_eq!(on_screen(app), showing(RECOVERED, 0), "{tag}");
    assert!(app.store.list(None).meetings.is_empty(), "{tag}");
    let copy = app.keeping.0.lock().unwrap().recovery.clone().unwrap();
    let found: Vec<_> = copy.content.transcript.iter().collect();
    assert_eq!(found.len(), lines.len(), "{tag}");
    for (line, (word, marked)) in found.iter().zip(lines) {
        assert!(line.text.contains(word), "{tag}");
        assert_eq!(line.marked, *marked, "{tag}");
    }
    let part = app.store.recording_dir(&copy.recording.unwrap().folder);
    assert_audio(&part.unwrap(), heard_ms, tag);
    assert_on_disk(&app.data, lines, tag);
    assert_only(app, lines, tag);
}

/// Killed at `point`, the meeting is offered with `lines` at every launch
/// until it is answered. `written` is what was on disk at the kill.
fn offered_until_answered(point: &str, written: &[(&str, bool)], lines: &[(&str, bool)]) {
    let killed = [true, false].map(|keep| (keep, Recording::start(point)));
    for (keep, recording) in killed {
        let tag = format!("{point}, keep: {keep}");
        let (data, heard_ms) = recording.kill();
        assert_on_disk(&data, written, &tag);
        let mut app = launched(data);
        assert_offered(&app, lines, heard_ms, &tag);
        app = relaunched(app, MODE);
        assert_offered(&app, lines, heard_ms, &tag);
        assert_eq!(answer(&app, keep).unwrap().is_some(), keep, "{tag}");
        for _ in 0..2 {
            if keep {
                assert_saved(&app, lines, heard_ms, &tag);
            } else {
                assert_nothing_left(&app, &tag);
            }
            app = relaunched(app, MODE);
        }
    }
}

#[test]
fn a_killed_recording_is_offered_until_it_is_kept_or_discarded() {
    let lines = [(RECOVERED, true)];
    offered_until_answered(CHECKPOINTED, &lines, &lines);
}

/// The copy before it is offered. The cut one held a later line, which goes.
#[test]
fn a_kill_partway_through_a_checkpoint_costs_only_that_checkpoint() {
    let written = [(RECOVERED, true), (SIBLING, false)];
    offered_until_answered(PARTWAY, &written, &written[..1]);
}

#[test]
fn a_kill_before_a_whole_checkpoint_is_in_place_costs_nothing() {
    let lines = [(RECOVERED, true), (SIBLING, false)];
    offered_until_answered(UNPLACED, &lines, &lines);
}

/// The save was asked for, so the next launch finishes it without a question.
#[test]
fn a_kill_during_the_first_save_leaves_one_saved_meeting() {
    let lines = [(RECOVERED, true)];
    for (point, recording) in [PREPARED, WRITTEN, LISTED].map(|p| (p, Recording::start(p))) {
        let (data, heard_ms) = recording.kill();
        assert_on_disk(&data, &lines, point);
        let mut app = launched(data);
        assert_saved(&app, &lines, heard_ms, point);
        app = relaunched(app, MODE);
        assert_saved(&app, &lines, heard_ms, point);
        app.store.delete(&only_meeting(&app)).unwrap();
        assert_nothing_left(&app, point);
    }
}
