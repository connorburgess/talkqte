//! Live session runner: moves audio from the capture tap's `Chunker` to a
//! cloud transcription stream on a background thread, and stops both in
//! order. It knows nothing about Tauri, so the session lifecycle can be tested
//! with synthetic audio and a scripted stream. Nothing here records or keeps
//! audio; chunks go straight to the stream and are dropped after use. The
//! stream sends nothing until the session's review is approved.

use crate::{
    audio_tap::Chunker,
    transcription::cloud::{CloudFeed, CloudStats},
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::Duration,
};

/// How often the runner moves queued audio to the stream.
pub const DRAIN_EVERY: Duration = Duration::from_millis(250);
/// How long a normal stop waits for the stream's last results.
pub const FINISH_WAIT: Duration = Duration::from_secs(10);

/// What the runner saw, for diagnostics and tests. Contains no audio or text.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub transcription: CloudStats,
    /// Device samples dropped because the tap's ring was full.
    pub tap_overruns: u64,
}

/// The session time at which capture began, given the session time now and
/// the moment capture began. Line times count captured samples from this
/// point, so taking "now" instead would date every microphone line late by
/// however long the runner took to attach (a held lock, a dialog), while the
/// call audio, anchored to the wall clock, stayed on time.
pub(crate) fn capture_origin_ms(now_ms: u64, captured_at: std::time::Instant) -> u64 {
    now_ms.saturating_sub(u64::try_from(captured_at.elapsed().as_millis()).unwrap_or(u64::MAX))
}

pub struct LiveSession {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<(Chunker, Box<CloudFeed>)>>,
    session_start_ms: u64,
}

impl LiveSession {
    /// Starts moving audio from `chunker` to a cloud stream. `session` and
    /// `session_start_ms` come from the engine when capture starts, so line
    /// times line up with its clock. The feed sends nothing until the
    /// session's review is approved, and only its finals reach the engine.
    pub fn start_cloud(
        mut chunker: Chunker,
        session: u64,
        session_start_ms: u64,
        feed: CloudFeed,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let mut feed = Box::new(feed);
        let thread = std::thread::Builder::new()
            .name("talkqte-live-session".into())
            .spawn(move || {
                while !flag.load(Ordering::Acquire) {
                    for chunk in chunker.drain(session_start_ms) {
                        if flag.load(Ordering::Acquire) {
                            feed.disable_reconnect();
                        }
                        crate::timing_log::record_audio(
                            "microphone",
                            session,
                            chunk.start_ms,
                            &chunk.samples,
                        );
                        push(&mut feed, chunk);
                    }
                    if flag.load(Ordering::Acquire) {
                        feed.disable_reconnect();
                    }
                    // A failed stream refuses further audio; nothing falls
                    // back to another recognizer. The failure is reported
                    // through the feed.
                    let _ = feed.poll();
                    if flag.load(Ordering::Acquire) {
                        break;
                    }
                    // Returns early to send microphone audio the call's
                    // audio has just covered.
                    feed.wait(DRAIN_EVERY);
                }
                (chunker, feed)
            })
            .expect("live session thread starts");
        Self {
            stop,
            thread: Some(thread),
            session_start_ms,
        }
    }

    /// Stops after capture has stopped: sends the remaining audio, then
    /// closes the stream and waits for its last results. Call without
    /// holding the engine lock, because delivering lines takes it.
    pub fn stop(mut self) -> Report {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Report::default();
        };
        let Ok((mut chunker, mut feed)) = thread.join() else {
            return Report::default();
        };
        feed.disable_reconnect();
        for chunk in chunker.finish(self.session_start_ms) {
            push(&mut feed, chunk);
        }
        Report {
            tap_overruns: chunker.overruns(),
            transcription: feed.finish(FINISH_WAIT),
        }
    }

    /// Stops at once for End: queued audio and results in progress are
    /// discarded, and nothing more reaches the engine.
    pub fn end(mut self) -> Report {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Report::default();
        };
        let Ok((chunker, feed)) = thread.join() else {
            return Report::default();
        };
        Report {
            tap_overruns: chunker.overruns(),
            transcription: feed.end(),
        }
    }
}

fn push(feed: &mut CloudFeed, chunk: crate::transcription::AudioChunk) {
    let end_ms = chunk.start_ms
        + (chunk.samples.len() as u64 * 1_000) / crate::transcription::SAMPLE_RATE as u64;
    let _ = feed.push(chunk.start_ms, end_ms, &chunk.samples);
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            if let Ok((_, feed)) = thread.join() {
                feed.end();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        audio_tap::tap,
        engine::{Engine, Segment},
        transcription::{
            cloud::{Full, StreamingTranscriber, SttEvent},
            SAMPLE_RATE,
        },
    };
    use std::sync::{atomic::AtomicU64, mpsc, Mutex};

    /// A scripted stream: each full second of loud audio it is sent becomes
    /// one final with a fixed line; silence becomes nothing. Finish returns
    /// a final for any loud audio left over. Records whether it was aborted.
    #[derive(Clone)]
    struct Loudness {
        line: &'static str,
        loud: Arc<AtomicU64>,
        received: Arc<AtomicU64>,
        finals: Arc<AtomicU64>,
        aborted: Arc<AtomicBool>,
    }

    impl Loudness {
        fn new(line: &'static str) -> Self {
            Self {
                line,
                loud: Arc::default(),
                received: Arc::default(),
                finals: Arc::default(),
                aborted: Arc::default(),
            }
        }

        fn final_(&self, start: u64, samples: u64) -> SttEvent {
            let seq = self.finals.fetch_add(1, Ordering::SeqCst) + 1;
            let start_ms = start * 1_000 / SAMPLE_RATE as u64;
            SttEvent::Final {
                seq,
                text: self.line.into(),
                start_ms,
                end_ms: start_ms + samples * 1_000 / SAMPLE_RATE as u64,
                untrusted_speaker: Some(0),
            }
        }
    }

    impl StreamingTranscriber for Loudness {
        fn push(&mut self, samples: &[f32]) -> Result<(), Full> {
            let loud = samples.iter().filter(|sample| sample.abs() > 0.1).count() as u64;
            self.loud.fetch_add(loud, Ordering::SeqCst);
            self.received
                .fetch_add(samples.len() as u64, Ordering::SeqCst);
            Ok(())
        }
        fn poll(&mut self) -> Vec<SttEvent> {
            let loud = self.loud.load(Ordering::SeqCst);
            if loud < SAMPLE_RATE as u64 {
                return vec![SttEvent::Partial];
            }
            self.loud.fetch_sub(SAMPLE_RATE as u64, Ordering::SeqCst);
            let end = self.received.load(Ordering::SeqCst);
            vec![self.final_(end.saturating_sub(loud), SAMPLE_RATE as u64)]
        }
        fn finish(&mut self, _: Duration) -> Vec<SttEvent> {
            let mut events = self.poll();
            let left = self.loud.swap(0, Ordering::SeqCst);
            if left > 0 {
                let end = self.received.load(Ordering::SeqCst);
                events.push(self.final_(end - left, left));
            }
            events
        }
        fn abort(&mut self) {
            self.aborted.store(true, Ordering::SeqCst);
        }
    }

    fn live_engine() -> Arc<Mutex<Engine>> {
        let mut engine = Engine::live();
        engine.start().unwrap();
        Arc::new(Mutex::new(engine))
    }

    fn sink(
        engine: &Arc<Mutex<Engine>>,
    ) -> (
        impl FnMut(u64, Segment) -> Result<(), String> + Send + 'static,
        mpsc::Receiver<bool>,
    ) {
        let engine = engine.clone();
        let (report, outcomes) = mpsc::channel();
        (
            move |session, segment: Segment| {
                let mut engine = engine.lock().unwrap();
                // Keep the engine clock at least as far as the line.
                let behind = segment.at_ms.saturating_sub(engine.state.elapsed_ms);
                engine.advance(behind);
                let result = engine.ingest(session, segment);
                let _ = report.send(result.is_ok());
                result
            },
            outcomes,
        )
    }

    /// A session fed through `stream`, approved from the start.
    fn session_with(
        engine: &Arc<Mutex<Engine>>,
        chunker: Chunker,
        stream: &Loudness,
    ) -> (LiveSession, mpsc::Receiver<bool>) {
        session_from(engine, chunker, stream, 0)
    }

    /// As `session_with`, with capture counted from `start_ms`.
    fn session_from(
        engine: &Arc<Mutex<Engine>>,
        chunker: Chunker,
        stream: &Loudness,
        start_ms: u64,
    ) -> (LiveSession, mpsc::Receiver<bool>) {
        let session = engine.lock().unwrap().session();
        let (sink, outcomes) = sink(engine);
        let opened = stream.clone();
        let feed = CloudFeed::new(
            session,
            2,
            Box::new(move || Ok(Box::new(opened) as Box<dyn StreamingTranscriber>)),
            || Some(0),
            sink,
        );
        (
            LiveSession::start_cloud(chunker, session, start_ms, feed),
            outcomes,
        )
    }

    #[test]
    fn a_runner_attached_long_after_capture_began_dates_lines_by_capture_time() {
        let engine = live_engine();
        engine.lock().unwrap().advance(20_000);
        let (mut input, chunker) = tap(16_000, 1, 100);
        // Speech captured as capture began, 15.8 s before the runner could
        // attach (behind a held lock or a dialog).
        input.push_interleaved(std::iter::repeat_n(0.5, SAMPLE_RATE));
        let captured_at = std::time::Instant::now()
            .checked_sub(Duration::from_millis(15_800))
            .expect("the test host has been up 16 s");
        let now_ms = engine.lock().unwrap().state.elapsed_ms;
        let origin = capture_origin_ms(now_ms, captured_at);
        assert!(
            (now_ms - 16_000..=now_ms - 15_800).contains(&origin),
            "{origin}"
        );
        let stream = Loudness::new("Fictional line from the start.");
        let (live, outcomes) = session_from(&engine, chunker, &stream, origin);
        assert!(outcomes.recv_timeout(Duration::from_secs(5)).unwrap());
        let at = engine.lock().unwrap().state.transcript[0].at_ms;
        assert!(
            (origin..origin + 200).contains(&at),
            "line at {at}, capture began at {origin}"
        );
        live.end();
    }

    #[test]
    fn captured_speech_becomes_a_sourced_question_and_stop_flushes_the_rest() {
        let engine = live_engine();
        let (mut input, chunker) = tap(16_000, 1, 100);
        let stream = Loudness::new("Someone can take the first draft.");
        let (live, outcomes) = session_with(&engine, chunker, &stream);
        // One second of "speech", then half a second that only stop delivers.
        input.push_interleaved(std::iter::repeat_n(0.5, SAMPLE_RATE));
        assert!(outcomes.recv_timeout(Duration::from_secs(5)).unwrap());
        assert_eq!(
            engine.lock().unwrap().state.cue.as_ref().unwrap().kind,
            "Owner"
        );
        input.push_interleaved(std::iter::repeat_n(0.5, SAMPLE_RATE / 2));
        let report = live.stop();
        assert_eq!(
            report.transcription.accepted, 2,
            "the final half second is transcribed too"
        );
        assert_eq!(report.tap_overruns, 0);
        assert!(!stream.aborted.load(Ordering::SeqCst));
    }

    /// One whole live session with a scripted stream: speech, a cue, a
    /// flushing Stop, then a second session ended with audio still queued.
    /// Run only in a child process by the test below.
    #[test]
    #[ignore = "run in a child process by the test below"]
    fn isolated_live_session() {
        for flush in [true, false] {
            let engine = live_engine();
            let (mut input, chunker) = tap(16_000, 1, 100);
            let stream = Loudness::new("Someone can take the first draft.");
            let (live, outcomes) = session_with(&engine, chunker, &stream);
            input.push_interleaved(std::iter::repeat_n(0.5, SAMPLE_RATE));
            assert!(outcomes.recv_timeout(Duration::from_secs(5)).unwrap());
            assert_eq!(engine.lock().unwrap().state.transcript.len(), 1);
            input.push_interleaved(std::iter::repeat_n(0.5, SAMPLE_RATE / 2));
            if flush {
                assert_eq!(live.stop().transcription.accepted, 2);
            } else {
                live.end();
            }
        }
    }

    #[test]
    fn a_live_session_writes_no_file_and_prints_nothing() {
        let crate::test_isolation::Isolated { left, printed } =
            crate::test_isolation::run("live::tests::isolated_live_session", &[], &[]);
        assert!(left.is_empty(), "the session left files: {left:?}");
        // Neither what was heard nor the question it raised.
        for private in ["Someone can take", "first draft"] {
            assert!(!printed.contains(private), "printed {private}: {printed}");
        }
    }

    #[test]
    fn silence_produces_no_lines() {
        let engine = live_engine();
        let (mut input, chunker) = tap(48_000, 2, 100);
        let stream = Loudness::new("unused");
        let (live, _) = session_with(&engine, chunker, &stream);
        input.push_interleaved(std::iter::repeat_n(0.0, 48_000 * 2 * 2));
        std::thread::sleep(DRAIN_EVERY * 3);
        let report = live.stop();
        assert_eq!(report.transcription.accepted, 0);
        assert!(report.transcription.sent_ms > 0, "silence is still sent");
        assert!(engine.lock().unwrap().state.transcript.is_empty());
    }

    #[test]
    fn end_discards_queued_audio_and_nothing_more_reaches_the_engine() {
        let engine = live_engine();
        let (mut input, chunker) = tap(16_000, 1, 100);
        let stream = Loudness::new("Someone can take it.");
        let (live, _) = session_with(&engine, chunker, &stream);
        engine.lock().unwrap().end();
        input.push_interleaved(std::iter::repeat_n(0.5, SAMPLE_RATE * 3));
        let report = live.end();
        assert_eq!(report.transcription.accepted, 0);
        assert!(engine.lock().unwrap().state.transcript.is_empty());
    }

    #[test]
    fn dropping_a_session_stops_its_threads() {
        let engine = live_engine();
        let (_input, chunker) = tap(16_000, 1, 100);
        let stream = Loudness::new("unused");
        let (live, _) = session_with(&engine, chunker, &stream);
        drop(live); // must return rather than hang
    }

    #[test]
    fn only_finals_reach_the_engine_on_the_capture_clock() {
        let engine = live_engine();
        let session = engine.lock().unwrap().session();
        let (mut input, chunker) = tap(16_000, 1, 100);
        let stream = Loudness::new("Someone can take the first draft.");
        let (live, outcomes) = session_with(&engine, chunker, &stream);
        // Under a second of speech: partials only, so nothing is delivered.
        input.push_interleaved(std::iter::repeat_n(0.0, SAMPLE_RATE / 5));
        input.push_interleaved(std::iter::repeat_n(0.3, SAMPLE_RATE / 2));
        std::thread::sleep(DRAIN_EVERY * 3);
        assert!(outcomes.try_recv().is_err());
        let report = live.stop();
        assert!(outcomes.recv_timeout(Duration::from_secs(2)).unwrap());
        assert_eq!(report.transcription.accepted, 1);
        let engine = engine.lock().unwrap();
        let line = engine.state.transcript.last().unwrap();
        assert_eq!((line.at_ms, line.speaker.as_str()), (200, "Speaker"));
        assert!(line.id.starts_with(&format!("c{session}-2-")));
    }

    #[test]
    fn stop_while_backing_off_exits_promptly_without_opening_replacement_stream() {
        use crate::transcription::cloud::SttFailure;
        use std::time::Instant;

        #[derive(Clone, Default)]
        struct FailOnce {
            events: Arc<Mutex<Vec<SttEvent>>>,
            aborted: Arc<AtomicBool>,
            on_poll: Option<mpsc::Sender<()>>,
        }
        impl StreamingTranscriber for FailOnce {
            fn push(&mut self, _: &[f32]) -> Result<(), Full> {
                Ok(())
            }
            fn poll(&mut self) -> Vec<SttEvent> {
                let events = std::mem::take(&mut *self.events.lock().unwrap());
                if !events.is_empty() {
                    if let Some(tx) = self.on_poll.take() {
                        let _ = tx.send(());
                    }
                }
                events
            }
            fn finish(&mut self, _: Duration) -> Vec<SttEvent> {
                Vec::new()
            }
            fn abort(&mut self) {
                self.aborted.store(true, Ordering::SeqCst);
            }
        }

        let engine = live_engine();
        let session = engine.lock().unwrap().session();
        let (sink, _) = sink(&engine);
        let first = FailOnce::default();
        first
            .events
            .lock()
            .unwrap()
            .push(SttEvent::Failed(SttFailure::Network));
        let opened = Arc::new(Mutex::new(0usize));
        let opened_count = opened.clone();
        let failures = Arc::new(Mutex::new(Vec::new()));
        let failure_log = failures.clone();
        let (backoff_tx, backoff_rx) = mpsc::channel();
        let first_stream = first.clone();
        let feed = CloudFeed::new(
            session,
            2,
            Box::new(move || Ok(Box::new(first_stream) as Box<dyn StreamingTranscriber>)),
            || Some(0),
            sink,
        )
        .reconnect_with(Box::new(move || {
            let mut n = opened_count.lock().unwrap();
            *n += 1;
            let mut replacement = FailOnce::default();
            // First replacement immediately fails so feed enters 1 s backoff.
            replacement
                .events
                .lock()
                .unwrap()
                .push(SttEvent::Failed(SttFailure::Network));
            if *n == 1 {
                replacement.on_poll = Some(backoff_tx.clone());
            }
            Ok(Box::new(replacement) as Box<dyn StreamingTranscriber>)
        }))
        .on_failure(move |f| failure_log.lock().unwrap().push(f));

        // Use 300 ms chunks so we can advance audio time up to 1,200 ms
        // (still below the 1,300 ms retry_at) and leave a 200 ms partial chunk
        // that chunker.drain() cannot emit before live.stop(); only
        // chunker.finish() emits it, which crosses retry_at (1,400 >= 1,300)
        // if Stop fails to disable reconnects first.
        let (mut input, chunker) = tap(16_000, 1, 300);
        let live = LiveSession::start_cloud(chunker, session, 0, feed);
        // Trigger initial stream open (0..300 ms), first failure, immediate
        // replacement, and second failure into 1 s backoff (retry_at = 1,300 ms).
        input.push_interleaved(std::iter::repeat_n(0.2, SAMPLE_RATE * 3 / 10));
        backoff_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("replacement stream never polled its failure into backoff");
        // Queue 900 ms (3 full chunks -> 1,200 ms, still < 1,300 ms even if
        // drained before Stop) plus 200 ms (partial chunk -> 1,400 ms on
        // chunker.finish(), crossing retry_at = 1,300 ms).
        input.push_interleaved(std::iter::repeat_n(0.3, SAMPLE_RATE * 11 / 10));
        let started_stop = Instant::now();
        let report = live.stop();
        assert!(
            started_stop.elapsed() < Duration::from_secs(2),
            "stop while backing off must exit promptly, took {:?}",
            started_stop.elapsed()
        );
        assert_eq!(
            *opened.lock().unwrap(),
            1,
            "stop must not open a replacement stream"
        );
        assert!(
            failures.lock().unwrap().is_empty(),
            "clean stop must not fire on_failure"
        );
        assert!(
            report.transcription.dropped_samples > 0,
            "held audio during backoff is accounted as dropped"
        );
    }

    #[test]
    fn ring_buffer_overflow_during_outage_drops_cleanly_and_resumes_after_reconnect() {
        use crate::audio_tap::RING_SECONDS;
        use crate::transcription::cloud::SttFailure;
        use std::time::Instant;

        #[derive(Clone)]
        struct ControlledStream {
            inner: Loudness,
            injected: Arc<Mutex<Vec<SttEvent>>>,
        }
        impl ControlledStream {
            fn new(line: &'static str) -> Self {
                Self {
                    inner: Loudness::new(line),
                    injected: Arc::default(),
                }
            }
        }
        impl StreamingTranscriber for ControlledStream {
            fn push(&mut self, samples: &[f32]) -> Result<(), Full> {
                self.inner.push(samples)
            }
            fn poll(&mut self) -> Vec<SttEvent> {
                let mut events = std::mem::take(&mut *self.injected.lock().unwrap());
                events.extend(self.inner.poll());
                events
            }
            fn finish(&mut self, wait: Duration) -> Vec<SttEvent> {
                self.inner.finish(wait)
            }
            fn abort(&mut self) {
                self.inner.abort();
            }
        }

        let engine = live_engine();
        let session = engine.lock().unwrap().session();
        let (sink, outcomes) = sink(&engine);
        let first = ControlledStream::new("Fictional opening before outage.");
        let first_clone = first.clone();
        let outage = Arc::new(AtomicBool::new(false));
        let outage_flag = outage.clone();
        let reconnected = Arc::new(AtomicBool::new(false));
        let reconnected_flag = reconnected.clone();
        let feed = CloudFeed::new(
            session,
            2,
            Box::new(move || Ok(Box::new(first_clone) as Box<dyn StreamingTranscriber>)),
            || Some(0),
            sink,
        )
        .reconnect_with(Box::new(move || {
            if outage_flag.load(Ordering::Acquire) {
                return Err(SttFailure::Network);
            }
            let next = ControlledStream::new("Fictional speech after reconnect.");
            next.injected.lock().unwrap().push(SttEvent::Connected {
                query: "fictional".into(),
            });
            reconnected_flag.store(true, Ordering::Release);
            Ok(Box::new(next) as Box<dyn StreamingTranscriber>)
        }));

        let (mut input, chunker) = tap(16_000, 1, 100);
        let live = LiveSession::start_cloud(chunker, session, 0, feed);

        // 1. Transcribe an initial line before the outage.
        input.push_interleaved(std::iter::repeat_n(0.4, SAMPLE_RATE));
        assert!(outcomes.recv_timeout(Duration::from_secs(3)).unwrap());

        // 2. Drop the connection and refuse reconnects while flooding the tap's
        // bounded ring buffer past RING_SECONDS (must never panic or block).
        outage.store(true, Ordering::Release);
        first
            .injected
            .lock()
            .unwrap()
            .push(SttEvent::Failed(SttFailure::Network));
        input.push_interleaved(std::iter::repeat_n(0.4, SAMPLE_RATE * (RING_SECONDS + 3)));

        // 3. End the outage and push fresh speech so the replacement connects
        // and resumes transcribing.
        outage.store(false, Ordering::Release);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !reconnected.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline, "never reconnected after outage");
            input.push_interleaved(std::iter::repeat_n(0.4, SAMPLE_RATE / 2));
            std::thread::sleep(Duration::from_millis(50));
        }
        input.push_interleaved(std::iter::repeat_n(0.4, SAMPLE_RATE));
        let report = live.stop();
        assert!(
            report.tap_overruns > 0,
            "ring buffer overflow during outage must be counted"
        );
        let engine = engine.lock().unwrap();
        let texts: Vec<&str> = engine
            .state
            .transcript
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert!(texts.contains(&"Fictional opening before outage."));
        assert!(
            texts.contains(&"Fictional speech after reconnect."),
            "transcription must resume after ring overflow and reconnect: {texts:?}"
        );
        assert!(
            engine
                .state
                .transcript
                .windows(2)
                .all(|w| w[0].at_ms <= w[1].at_ms),
            "transcript timestamps remain monotonic across overflow and reconnect"
        );
    }
}
