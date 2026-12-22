use super::*;
use crate::{
    application_audio::{Gate, Phase},
    engine::SessionSources,
    transcription::{
        cloud::{Full, StreamingTranscriber, SttEvent},
        SAMPLE_RATE,
    },
    Runtime,
};
use std::sync::{atomic::AtomicU64, Mutex};

const WAIT: Duration = Duration::from_secs(5);

fn process(pid: u32, parent: u32, exe: &str) -> ProcessEntry {
    ProcessEntry {
        pid,
        parent,
        exe: exe.into(),
    }
}

fn names(candidates: &[Candidate]) -> Vec<(u32, &str)> {
    candidates
        .iter()
        .map(|candidate| (candidate.pid, candidate.name.as_str()))
        .collect()
}

#[test]
fn sessions_fold_into_the_application_whose_tree_capture_would_include() {
    let processes = [
        process(4, 0, "System"),
        process(600, 4, "wininit.exe"),
        process(700, 600, "services.exe"),
        process(900, 700, "svchost.exe"),
        process(1000, 900, "explorer.exe"),
        // A browser and two renderers that own sessions.
        process(2000, 1000, "chrome.exe"),
        process(2001, 2000, "chrome.exe"),
        process(2002, 2000, "chrome.exe"),
        // Teams plays through its WebView2 child.
        process(3000, 1000, "ms-teams.exe"),
        process(3001, 3000, "msedgewebview2.exe"),
        // TalkQTE and its own WebView2: never offered.
        process(4000, 1000, "talkqte.exe"),
        process(4001, 4000, "msedgewebview2.exe"),
        process(4002, 4001, "msedgewebview2.exe"),
        // A service with a session, and Explorer's own sounds.
        process(5000, 700, "svchost.exe"),
        process(6000, 1000, "Fictional Player.exe"),
    ];
    let sessions = [0, 2001, 2002, 3001, 4002, 4000, 900, 1000, 6000, 77_777];
    let offered = candidates(&sessions, &processes, 4000);
    assert_eq!(
        names(&offered),
        [
            (6000, "Fictional Player"),
            (2000, "Google Chrome"),
            (3000, "Microsoft Teams"),
        ]
    );
}

#[test]
fn two_trees_with_one_name_are_told_apart_and_a_parent_cycle_ends() {
    let processes = [
        process(10, 1, "explorer.exe"),
        process(20, 10, "zoom.exe"),
        process(30, 10, "zoom.exe"),
        // A reused parent number can make a loop; it must still end.
        process(40, 41, "fictional.exe"),
        process(41, 40, "fictional.exe"),
    ];
    let offered = candidates(&[20, 30, 40], &processes, 999);
    assert_eq!(
        names(&offered),
        [
            (41, "fictional"),
            (20, "Zoom (process 20)"),
            (30, "Zoom (process 30)"),
        ]
    );
}

#[test]
fn listed_applications_get_unique_safe_identities() {
    let candidate = Candidate {
        pid: 42,
        name: "Fictional Player".into(),
    };
    let first = application(1, &candidate).unwrap();
    let second = application(2, &candidate).unwrap();
    assert_ne!(first.selection_id(), second.selection_id());
    assert_eq!(first.name(), "Fictional Player");
    let unsafe_name = Candidate {
        pid: 43,
        name: "Fictional\u{202e}reyalP".into(),
    };
    assert!(application(1, &unsafe_name).is_none());
    // Windows names rank with the meeting applications, by name.
    let shown = crate::application_audio::listing::shown(vec![
        application(
            1,
            &Candidate {
                pid: 1,
                name: "Atlas".into(),
            },
        )
        .unwrap(),
        application(
            1,
            &Candidate {
                pid: 2,
                name: "Zoom".into(),
            },
        )
        .unwrap(),
        application(
            1,
            &Candidate {
                pid: 3,
                name: "Microsoft Teams".into(),
            },
        )
        .unwrap(),
    ]);
    let order: Vec<_> = shown.iter().map(Application::name).collect();
    assert_eq!(order, ["Zoom", "Microsoft Teams", "Atlas"]);
}

#[test]
fn names_and_builds() {
    assert_eq!(friendly_name("MS-Teams.exe"), "Microsoft Teams");
    assert_eq!(friendly_name("Fictional Tool.EXE"), "Fictional Tool");
    assert_eq!(friendly_name("noext"), "noext");
    assert!(!supported(Some(18_363)));
    assert!(supported(Some(FIRST_BUILD)));
    assert!(supported(Some(26_100)));
    assert!(supported(None), "an unreadable build is tried");
}

#[test]
fn every_readable_format_decodes_to_floats_and_others_are_refused() {
    let format =
        |tag, channels, bits, align| PcmFormat::from_wave(tag, channels, 48_000, bits, align);
    let i16 = format(WAVE_FORMAT_PCM, 2, 16, 4).unwrap();
    assert_eq!(
        i16,
        PcmFormat {
            sample: Sample::I16,
            channels: 2,
            rate: 48_000
        }
    );
    let bytes: Vec<u8> = [i16::MIN, 0, 16_384, i16::MAX]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let decoded: Vec<f32> = decode(i16, &bytes).collect();
    assert_eq!(decoded[..3], [-1.0, 0.0, 0.5]);
    assert!((decoded[3] - 1.0).abs() < 1e-4);

    let i24 = format(WAVE_FORMAT_PCM, 1, 24, 3).unwrap();
    let decoded: Vec<f32> = decode(i24, &[0, 0, 0x40, 0, 0, 0xc0, 1]).collect();
    assert_eq!(decoded, [0.5, -0.5], "a trailing partial sample is ignored");

    let i32 = format(WAVE_FORMAT_PCM, 1, 32, 4).unwrap();
    let decoded: Vec<f32> = decode(i32, &(i32::MIN / 4).to_le_bytes()).collect();
    assert_eq!(decoded, [-0.25]);

    let f32 = format(WAVE_FORMAT_IEEE_FLOAT, 1, 32, 4).unwrap();
    let decoded: Vec<f32> = decode(f32, &0.75_f32.to_le_bytes()).collect();
    assert_eq!(decoded, [0.75]);

    assert_eq!(format(WAVE_FORMAT_PCM, 2, 16, 3), None, "block align");
    assert_eq!(format(WAVE_FORMAT_PCM, 0, 16, 0), None, "no channels");
    assert_eq!(format(WAVE_FORMAT_IEEE_FLOAT, 1, 64, 8), None);
    assert_eq!(format(2, 1, 16, 2), None, "compressed");
    assert_eq!(PcmFormat::REQUESTED.frame_bytes(), 4);
}

/// What a fake client was asked to do, shared with the test.
#[derive(Clone, Default)]
struct Calls {
    starts: Arc<AtomicU64>,
    reads: Arc<AtomicU64>,
    stops: Arc<AtomicU64>,
    released: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    fail_read: Arc<AtomicBool>,
    refuse_start: Arc<AtomicBool>,
}

/// A client that hands over 10 ms of fictional stereo audio per read.
struct Fake {
    calls: Calls,
    stop_ok: bool,
    read: Option<mpsc::SyncSender<()>>,
    dropped: Option<mpsc::SyncSender<()>>,
}

impl Fake {
    fn new(calls: &Calls) -> Self {
        Self {
            calls: calls.clone(),
            stop_ok: true,
            read: None,
            dropped: None,
        }
    }
}

impl Client for Fake {
    fn format(&self) -> PcmFormat {
        PcmFormat {
            sample: Sample::F32,
            channels: 2,
            rate: 48_000,
        }
    }

    fn start(&mut self) -> bool {
        self.calls.starts.fetch_add(1, Ordering::SeqCst);
        !self.calls.refuse_start.load(Ordering::SeqCst)
    }

    fn read(&mut self, input: &mut TapInput) -> Result<(), Problem> {
        assert_eq!(self.calls.starts.load(Ordering::SeqCst), 1);
        assert!(
            !self.calls.released.load(Ordering::SeqCst),
            "read after release"
        );
        self.calls.reads.fetch_add(1, Ordering::SeqCst);
        if let Some(read) = &self.read {
            let _ = read.try_send(());
        }
        if self.calls.fail_read.load(Ordering::SeqCst) {
            return Err(Problem::SourceGone);
        }
        input.push_interleaved(std::iter::repeat_n(0.25, 480 * 2));
        Ok(())
    }

    fn target_exited(&self) -> bool {
        self.calls.exited.load(Ordering::SeqCst)
    }

    fn stop(&mut self) -> bool {
        self.calls.stops.fetch_add(1, Ordering::SeqCst);
        self.stop_ok
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.calls.released.store(true, Ordering::SeqCst);
        if let Some(dropped) = &self.dropped {
            let _ = dropped.try_send(());
        }
    }
}

fn approved(gate: &Gate) -> Start {
    let mut review = gate
        .review(Application::new("windows-1-42".into(), "Fictional Player".into()).unwrap())
        .unwrap();
    gate.approve(&mut review).unwrap()
}

#[test]
fn stop_stops_and_releases_the_client_and_frees_the_gate() {
    let gate = Gate::default();
    let calls = Calls::default();
    let start = approved(&gate);
    let control = start.control();
    let (mut owner, mut chunker) = Owner::begin(start, |_, _| Ok(Fake::new(&calls)), 100).unwrap();
    assert_eq!(gate.snapshot().unwrap().phase, Phase::Capturing);
    for _ in 0..20 {
        assert_eq!(owner.poll().stage, Stage::Running);
    }
    // 200 ms of 48 kHz stereo is 3,200 samples once mono at 16 kHz.
    let samples: usize = chunker.drain(0).iter().map(|c| c.samples.len()).sum();
    assert!((3_000..=3_200).contains(&samples), "{samples}");

    assert!(gate.stop(&control).unwrap());
    assert_eq!(gate.snapshot().unwrap().phase, Phase::Stopping);
    let status = owner.poll();
    assert_eq!(
        status,
        Status {
            stage: Stage::Released,
            problem: None
        }
    );
    assert_eq!(calls.stops.load(Ordering::SeqCst), 1);
    assert!(calls.released.load(Ordering::SeqCst));
    assert_eq!(gate.snapshot().unwrap().phase, Phase::Idle);
    // Released is final: no second stop, read or release.
    let reads = calls.reads.load(Ordering::SeqCst);
    assert_eq!(owner.poll().stage, Stage::Released);
    drop(owner);
    assert_eq!(calls.stops.load(Ordering::SeqCst), 1);
    assert_eq!(calls.reads.load(Ordering::SeqCst), reads);
}

#[test]
fn an_exited_application_or_a_failed_read_ends_capture_with_its_reason() {
    for (exit, fail) in [(true, false), (false, true)] {
        let gate = Gate::default();
        let calls = Calls::default();
        let start = approved(&gate);
        let (mut owner, _chunker) = Owner::begin(start, |_, _| Ok(Fake::new(&calls)), 100).unwrap();
        assert_eq!(owner.poll().stage, Stage::Running);
        calls.exited.store(exit, Ordering::SeqCst);
        calls.fail_read.store(fail, Ordering::SeqCst);
        let status = owner.poll();
        assert_eq!(status.stage, Stage::Released);
        assert_eq!(status.problem, Some(Problem::SourceGone));
        assert_eq!(calls.stops.load(Ordering::SeqCst), 1);
        assert!(calls.released.load(Ordering::SeqCst));
        assert_eq!(gate.snapshot().unwrap().phase, Phase::Idle);
    }
}

#[test]
fn a_refused_stop_still_releases_and_a_refused_open_holds_nothing() {
    let gate = Gate::default();
    let calls = Calls::default();
    let start = approved(&gate);
    let control = start.control();
    let (mut owner, _chunker) = Owner::begin(
        start,
        |_, _| {
            let mut fake = Fake::new(&calls);
            fake.stop_ok = false;
            Ok(fake)
        },
        100,
    )
    .unwrap();
    gate.stop(&control).unwrap();
    assert_eq!(owner.poll().stage, Stage::Released);
    assert!(calls.released.load(Ordering::SeqCst));
    assert_eq!(gate.snapshot().unwrap().phase, Phase::Idle);

    let start = approved(&gate);
    let refused = Owner::<Fake>::begin(start, |_, _| Err(Failure::StartFailed), 100);
    assert!(matches!(refused, Err(Failure::StartFailed)));
    let snapshot = gate.snapshot().unwrap();
    assert_eq!(snapshot.phase, Phase::Failed);
    assert_eq!(snapshot.failure, Some(Failure::StartFailed));

    // Opened, but Windows refused to start it: released without a read.
    let calls = Calls::default();
    calls.refuse_start.store(true, Ordering::SeqCst);
    let refused = Owner::begin(approved(&gate), |_, _| Ok(Fake::new(&calls)), 100);
    assert!(matches!(refused, Err(Failure::StartFailed)));
    assert!(calls.released.load(Ordering::SeqCst));
    assert_eq!(calls.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn an_application_stopped_while_it_opens_is_released_without_starting() {
    let gate = Gate::default();
    let calls = Calls::default();
    let stopped = Owner::begin(
        approved(&gate),
        |_, control| {
            assert!(gate.stop(control).unwrap());
            Ok(Fake::new(&calls))
        },
        100,
    );
    assert!(matches!(stopped, Err(Failure::Cancelled)));
    assert_eq!(calls.starts.load(Ordering::SeqCst), 0);
    assert!(calls.released.load(Ordering::SeqCst));
    assert_eq!(gate.snapshot().unwrap().phase, Phase::Idle);
}

#[test]
fn an_owner_dropped_while_running_still_stops_and_releases() {
    let gate = Gate::default();
    let calls = Calls::default();
    let (owner, _chunker) =
        Owner::begin(approved(&gate), |_, _| Ok(Fake::new(&calls)), 100).unwrap();
    drop(owner);
    assert_eq!(calls.stops.load(Ordering::SeqCst), 1);
    assert!(calls.released.load(Ordering::SeqCst));
    assert_eq!(gate.snapshot().unwrap().phase, Phase::Idle);
}

#[test]
fn call_audio_runs_on_its_own_thread_until_stop_releases_the_client() {
    let calls = Calls::default();
    let opened = calls.clone();
    let (mut chunker, mut stream) = spawn_paced(
        move |_| Ok(Fake::new(&opened)),
        100,
        Arc::default(),
        Duration::from_millis(1),
    )
    .unwrap();
    let deadline = Instant::now() + WAIT;
    let mut samples = 0;
    while samples < SAMPLE_RATE / 10 && Instant::now() < deadline {
        samples += chunker
            .drain(0)
            .iter()
            .map(|c| c.samples.len())
            .sum::<usize>();
        thread::sleep(Duration::from_millis(2));
    }
    assert!(samples >= SAMPLE_RATE / 10, "audio flows: {samples}");
    assert!(!calls.released.load(Ordering::SeqCst));
    stream.stop();
    assert_eq!(calls.stops.load(Ordering::SeqCst), 1);
    assert!(
        calls.released.load(Ordering::SeqCst),
        "Stop waits for release"
    );
    drop(stream);
    assert_eq!(calls.stops.load(Ordering::SeqCst), 1);
}

#[test]
fn call_audio_that_cannot_open_reports_why_and_leaves_no_thread() {
    for error in [TapError::Unsupported, TapError::StartFailed] {
        let result = spawn_stream::<Fake, _>(move |_| Err(error), 100, Arc::default());
        assert!(matches!(result, Err(e) if e == error));
    }
    // A read failure ends the thread, marks the stream failed, and releases
    // the client; Stop still returns promptly.
    let calls = Calls::default();
    calls.fail_read.store(true, Ordering::SeqCst);
    let opened = calls.clone();
    let (_chunker, mut stream) = spawn_paced(
        move |_| Ok(Fake::new(&opened)),
        100,
        Arc::default(),
        Duration::from_millis(1),
    )
    .unwrap();
    let deadline = Instant::now() + WAIT;
    while !stream.failed() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(2));
    }
    assert!(stream.failed(), "mid-session read failure must be surfaced");
    let stop_started = Instant::now();
    stream.stop();
    assert!(stop_started.elapsed() < Duration::from_secs(1));
    assert!(calls.released.load(Ordering::SeqCst));
    assert_eq!(calls.stops.load(Ordering::SeqCst), 1);
}

/// Stop returns while session A's client is still opening, and session B
/// starts. When A's open then completes, its client is released without ever
/// being started or read, and B keeps its own client.
#[test]
fn call_audio_that_opens_after_stop_never_starts_and_leaves_the_next_session_running() {
    use crate::{
        system_audio_tap::{Attachment, Handle},
        transcription::cloud::CloudFeed,
    };
    use mpsc::RecvTimeoutError::Disconnected;

    /// The handle, and what its worker reported. Every callback owns a
    /// sender, so a disconnect means the worker has ended and nothing more
    /// can be reported, even though Stop did not wait for it.
    fn start(
        session: u64,
        open: impl FnOnce(&AtomicBool) -> Result<Fake, TapError> + Send + 'static,
    ) -> (Handle, mpsc::Receiver<&'static str>) {
        let (events, observed) = mpsc::sync_channel(3);
        let attached = events.clone();
        let unavailable = events.clone();
        let opener = streams(&Arc::default()).into_parts().0;
        let feed = CloudFeed::new(
            session,
            1,
            Box::new(move || {
                let _ = events.send("feed opened");
                opener()
            }),
            || Some(0),
            |_, _| Ok(()),
        );
        let handle = Handle::start_with(
            session,
            0,
            feed,
            move |chunk_ms, cancelled| spawn_stream(open, chunk_ms, cancelled),
            move || {
                let _ = attached.send("attached");
            },
            move |_| {
                let _ = unavailable.send("unavailable");
            },
        );
        (handle, observed)
    }

    let a = Calls::default();
    let client = a.clone();
    let (entered, opening) = mpsc::sync_channel(1);
    let (resume, gate) = mpsc::sync_channel::<()>(1);
    let (signal, signalled) = mpsc::sync_channel(1);
    let (dropped, released_a) = mpsc::sync_channel(2);
    let (pending, events_a) = start(1, move |cancelled| {
        entered.send(()).unwrap();
        gate.recv_timeout(WAIT * 3).unwrap();
        // Activation completes anyway, as if it had just missed the signal.
        signal.send(cancelled.load(Ordering::SeqCst)).unwrap();
        let mut fake = Fake::new(&client);
        fake.dropped = Some(dropped);
        Ok(fake)
    });
    opening.recv_timeout(WAIT).unwrap();
    assert_eq!(pending.attachment(), Attachment::Starting);
    let stopping = Instant::now();
    pending.stop(true);
    assert!(stopping.elapsed() < Duration::from_secs(1));

    let b = Calls::default();
    let client = b.clone();
    let (read, reads) = mpsc::sync_channel(1);
    let (dropped, released_b) = mpsc::sync_channel(2);
    let (replacement, events_b) = start(2, move |_| {
        let mut fake = Fake::new(&client);
        fake.read = Some(read);
        fake.dropped = Some(dropped);
        Ok(fake)
    });
    assert_eq!(events_b.recv_timeout(WAIT), Ok("attached"));
    reads.recv_timeout(WAIT).unwrap();

    resume.send(()).unwrap();
    assert_eq!(signalled.recv_timeout(WAIT), Ok(true), "the open sees Stop");
    released_a.recv_timeout(WAIT).unwrap();
    assert_eq!(released_a.recv_timeout(WAIT), Err(Disconnected));
    assert_eq!(events_a.recv_timeout(WAIT), Err(Disconnected));
    assert_eq!(a.starts.load(Ordering::SeqCst), 0, "started after Stop");
    assert_eq!(a.reads.load(Ordering::SeqCst), 0, "read after Stop");
    assert_eq!(a.stops.load(Ordering::SeqCst), 0, "nothing ran to stop");

    // One notice may have been waiting since before A was released; the
    // second is a read made after it.
    reads.recv_timeout(WAIT).unwrap();
    reads.recv_timeout(WAIT).unwrap();
    assert_eq!(b.stops.load(Ordering::SeqCst), 0);
    assert!(!b.released.load(Ordering::SeqCst));
    replacement.stop(true);
    assert_eq!(b.starts.load(Ordering::SeqCst), 1);
    assert_eq!(b.stops.load(Ordering::SeqCst), 1);
    released_b.try_recv().unwrap();
    assert_eq!(released_b.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    assert!(events_b.try_iter().all(|event| event == "feed opened"));
}

/// A cloud stream that returns one final per second of audio received.
struct Lines {
    received: Arc<AtomicU64>,
    emitted: u64,
}

impl StreamingTranscriber for Lines {
    fn push(&mut self, samples: &[f32]) -> Result<(), Full> {
        self.received
            .fetch_add(samples.len() as u64, Ordering::SeqCst);
        Ok(())
    }
    fn poll(&mut self) -> Vec<SttEvent> {
        let seconds = self.received.load(Ordering::SeqCst) / SAMPLE_RATE as u64;
        if self.emitted >= seconds {
            return Vec::new();
        }
        self.emitted += 1;
        vec![SttEvent::Final {
            seq: self.emitted,
            text: format!("Fictional line {}.", self.emitted),
            start_ms: (self.emitted - 1) * 1_000,
            end_ms: self.emitted * 1_000 - 100,
            untrusted_speaker: None,
        }]
    }
    fn finish(&mut self, _: Duration) -> Vec<SttEvent> {
        Vec::new()
    }
    fn abort(&mut self) {}
}

/// A live session started with the microphone and the fictional player,
/// and that player's approved start. Its processing review is not approved,
/// so no cloud stream opens: sending after approval is the shared
/// `source_feed` path, covered by the macOS source loop's tests.
fn session(gate: &Gate) -> (Arc<Mutex<Runtime>>, Start) {
    let start = approved(gate);
    let mut runtime = Runtime::default();
    let ticket = runtime
        .begin_live_start()
        .unwrap()
        .with_sources(SessionSources::both(start.control().application()));
    runtime.install_live_start(&ticket).unwrap();
    drop(ticket);
    (Arc::new(Mutex::new(runtime)), start)
}

fn streams(opened: &Arc<AtomicU64>) -> Streams {
    let opened = opened.clone();
    Streams::new(
        Box::new(move || {
            opened.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Lines {
                received: Arc::default(),
                emitted: 0,
            }) as Box<dyn StreamingTranscriber>)
        }),
        None,
    )
}

#[test]
fn a_chosen_application_attaches_and_ending_the_session_releases_it() {
    let gate = Gate::default();
    let (runtime, start) = session(&gate);
    let calls = Calls::default();
    let opened = Arc::new(AtomicU64::new(0));
    let client = calls.clone();
    let watcher = runtime.clone();
    let reads = calls.reads.clone();
    let ender = thread::spawn(move || {
        let deadline = Instant::now() + WAIT;
        while reads.load(Ordering::SeqCst) < 20 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        let mut runtime = watcher.lock().unwrap();
        assert!(runtime
            .engine
            .state
            .sources
            .as_ref()
            .is_some_and(|status| status.application_attached));
        // The notebook's Stop: the session ends and its source with it.
        runtime.take_live_for_stop().expect("a live session");
    });
    let report = run_paced(
        runtime.clone(),
        start,
        move |application, _| {
            assert_eq!(application.name(), "Fictional Player");
            Ok(Fake::new(&client))
        },
        streams(&opened),
        Monitor::default(),
        Duration::from_millis(1),
    )
    .unwrap();
    ender.join().unwrap();
    assert_eq!(report.status.stage, Stage::Released);
    assert_eq!(
        opened.load(Ordering::SeqCst),
        0,
        "no stream without approval"
    );
    assert_eq!(calls.stops.load(Ordering::SeqCst), 1);
    assert!(calls.released.load(Ordering::SeqCst));
    assert_eq!(gate.snapshot().unwrap().phase, Phase::Idle);
}

#[test]
fn nothing_is_opened_for_an_undeclared_application_or_sent_without_approval() {
    // The session was started with the microphone alone.
    let gate = Gate::default();
    let start = approved(&gate);
    let mut runtime = Runtime::default();
    let ticket = runtime.begin_live_start().unwrap();
    runtime.install_live_start(&ticket).unwrap();
    drop(ticket);
    let opened = Arc::new(AtomicU64::new(0));
    let refused = run_with(
        Arc::new(Mutex::new(runtime)),
        start,
        |_, _| -> Result<Fake, Failure> { panic!("opened for an undeclared application") },
        streams(&opened),
        Monitor::default(),
    );
    assert!(matches!(
        refused,
        Err(Refused::Clock(
            crate::application_audio::timing::TimingError::Undeclared
        ))
    ));
    assert_eq!(opened.load(Ordering::SeqCst), 0);

    // Declared but not approved: capture runs, nothing is sent, and a
    // cancelled operation releases the client.
    let gate = Gate::default();
    let (runtime, start) = session(&gate);
    let control = start.control();
    let calls = Calls::default();
    let client = calls.clone();
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        control.cancel();
    });
    let report = run_paced(
        runtime,
        start,
        move |_, _| Ok(Fake::new(&client)),
        streams(&opened),
        Monitor::default(),
        Duration::from_millis(1),
    )
    .unwrap();
    stopper.join().unwrap();
    assert_eq!(report.status.stage, Stage::Released);
    assert_eq!(
        opened.load(Ordering::SeqCst),
        0,
        "no stream without approval"
    );
    assert!(calls.released.load(Ordering::SeqCst));
}

#[test]
fn application_quit_mid_call_reports_ended_while_microphone_session_continues() {
    let gate = Gate::default();
    let (runtime, start) = session(&gate);
    // Record a live microphone alongside the chosen application.
    let session_id = {
        let mut rt = runtime.lock().unwrap();
        rt.live.as_mut().unwrap().microphone = Some(42);
        rt.engine.session()
    };
    let calls = Calls::default();
    let opened = Arc::new(AtomicU64::new(0));
    let client = calls.clone();
    let reads = calls.reads.clone();
    let exited = calls.exited.clone();
    let quitter = thread::spawn(move || {
        let deadline = Instant::now() + WAIT;
        while reads.load(Ordering::SeqCst) < 5 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        exited.store(true, Ordering::SeqCst);
    });
    let report = run_paced(
        runtime.clone(),
        start,
        move |_, _| Ok(Fake::new(&client)),
        streams(&opened),
        Monitor::default(),
        Duration::from_millis(1),
    )
    .unwrap();
    quitter.join().unwrap();
    assert_eq!(report.status.stage, Stage::Released);
    assert_eq!(report.status.problem, Some(Problem::SourceGone));
    assert!(calls.released.load(Ordering::SeqCst));
    assert_eq!(gate.snapshot().unwrap().phase, Phase::Idle);

    // Syncing the runtime reconciles the exited application source: status
    // clearly reports application_ended while the microphone continues.
    let mut rt = runtime.lock().unwrap();
    rt.sync();
    assert_eq!(rt.engine.state.status, crate::engine::Status::Running);
    assert!(!rt.engine.is_live_stopping());
    assert_eq!(rt.live.as_ref().unwrap().microphone, Some(42));
    let status = rt.engine.state.sources.as_ref().unwrap();
    assert!(status.sources.microphone);
    assert!(status.application_attached);
    assert_eq!(status.application_ended.as_deref(), Some("ended"));
    rt.engine.advance(1_000);
    rt.engine
        .ingest_from(
            session_id,
            crate::engine::LineOrigin::Microphone,
            crate::engine::Segment {
                end_ms: None,
                id: "mic-after-app-quit".into(),
                at_ms: 800,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: "Fictional microphone keeps going after the call app quits.".into(),
            },
        )
        .unwrap();
    assert_eq!(rt.engine.state.transcript[0].speaker, crate::engine::YOU);

    // Stop during the degraded mic-only state releases cleanly.
    let live = rt.take_live_for_stop().unwrap();
    assert_eq!(live.microphone, Some(42));
    assert!(rt.engine.finish_live_stop(session_id));
}
