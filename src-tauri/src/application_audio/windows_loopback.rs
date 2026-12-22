//! Windows application audio through WASAPI process loopback (Windows 10
//! version 2004, build 19041, and later). Two uses share one capture client:
//!
//! - One application, chosen from a listing and approved through the review
//!   gate in `application_audio`: `PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE`
//!   on the listed process, run by `run_with` on the application-audio host's
//!   worker.
//! - A live session's call audio, as on macOS: every application except
//!   TalkQTE, with `PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE` on
//!   TalkQTE's own process, fed through `system_audio_tap::Handle` by
//!   `spawn_stream`.
//!
//! Everything in this file builds and is tested on every platform with fake
//! clients. Only the `native` submodule calls Windows, and nothing in it has
//! run against a device: the CI Windows job compiles it.

use super::{
    status::{Problem, Stage, Status},
    Application, Capture, Control, Failure, Start,
};
use crate::{
    audio_tap::{tap, Chunker, TapInput},
    source_feed::{cloud_feed, Abandon, Access, AudioRows, Monitor, Refused, Report},
    system_audio_tap::{chunk_end_ms, TapClock, TapError, TapStream, CLOUD_CHUNK_MS},
    transcription::cloud::Streams,
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(windows)]
pub(crate) mod native;

/// The first Windows build with process loopback (version 2004).
pub(crate) const FIRST_BUILD: u32 = 19_041;

/// Whether this Windows build has process loopback. An unknown build is
/// tried, and a refusal then reads as a failed start.
pub(crate) fn supported(build: Option<u32>) -> bool {
    build.is_none_or(|build| build >= FIRST_BUILD)
}

/// How often a capture loop asks Windows for waiting packets. The client's
/// buffer holds far longer than this, so a late pass loses nothing.
const POLL: Duration = Duration::from_millis(10);
/// Passes between checks that the source is still attached to the session.
const ATTACHED_EVERY: u32 = 50;

// ---------------------------------------------------------------------------
// Listing

/// One running process, as a process snapshot reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProcessEntry {
    pub pid: u32,
    pub parent: u32,
    /// The executable's file name, such as `ms-teams.exe`.
    pub exe: String,
}

/// An application a person can choose: the root of a process tree with at
/// least one audio session, named for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub pid: u32,
    pub name: String,
}

/// Processes that start applications rather than being one. A tree is
/// folded up to the process just below one of these; one of these is never
/// offered itself. Compared in lower case.
const LAUNCHERS: &[&str] = &[
    "explorer.exe",
    "svchost.exe",
    "services.exe",
    "wininit.exe",
    "winlogon.exe",
    "userinit.exe",
    "sihost.exe",
    "csrss.exe",
    "smss.exe",
    "system",
];

/// Names people know, for executables whose file name is not one.
const KNOWN: &[(&str, &str)] = &[
    ("ms-teams.exe", "Microsoft Teams"),
    ("teams.exe", "Microsoft Teams"),
    ("zoom.exe", "Zoom"),
    ("webex.exe", "Webex"),
    ("ciscocollabhost.exe", "Webex"),
    ("slack.exe", "Slack"),
    ("chrome.exe", "Google Chrome"),
    ("msedge.exe", "Microsoft Edge"),
    ("firefox.exe", "Firefox"),
    ("brave.exe", "Brave"),
    ("arc.exe", "Arc"),
    ("opera.exe", "Opera"),
    ("discord.exe", "Discord"),
    ("spotify.exe", "Spotify"),
    ("vlc.exe", "VLC"),
    ("wmplayer.exe", "Windows Media Player"),
    ("microsoft.media.player.exe", "Media Player"),
];

/// The name to show for an executable: a known name, else its file name
/// without `.exe`.
pub(crate) fn friendly_name(exe: &str) -> String {
    let lower = exe.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(known, _)| *known == lower) {
        return (*name).to_owned();
    }
    let stem = if lower.ends_with(".exe") {
        &exe[..exe.len() - 4]
    } else {
        exe
    };
    stem.trim().to_owned()
}

fn is_launcher(exe: &str) -> bool {
    LAUNCHERS.contains(&exe.to_lowercase().as_str())
}

/// The applications to offer, from the processes that own an audio session.
/// Each session's process is folded up its parents to the topmost one below a
/// launcher, because capture includes that process's whole tree: a browser's
/// renderer becomes the browser, Teams' WebView2 process becomes Teams. A
/// tree that reaches `own` (TalkQTE, whose WebView2 plays its sounds) is never
/// offered, nor is a launcher, PID 0 (system sounds), or a process the
/// snapshot does not know. Two different trees with the same name are told
/// apart by process number. Sorted by name.
pub(crate) fn candidates(
    session_pids: &[u32],
    processes: &[ProcessEntry],
    own: u32,
) -> Vec<Candidate> {
    let by_pid: HashMap<u32, &ProcessEntry> =
        processes.iter().map(|entry| (entry.pid, entry)).collect();
    let mut roots: Vec<&ProcessEntry> = Vec::new();
    let mut seen = HashSet::new();
    'sessions: for &pid in session_pids {
        if pid == 0 || pid == own {
            continue;
        }
        let Some(mut current) = by_pid.get(&pid).copied() else {
            continue;
        };
        let mut visited = HashSet::from([current.pid]);
        while let Some(parent) = by_pid.get(&current.parent).copied() {
            if parent.pid == own {
                continue 'sessions;
            }
            if is_launcher(&parent.exe) || !visited.insert(parent.pid) {
                break;
            }
            current = parent;
        }
        if is_launcher(&current.exe) || current.pid == 0 {
            continue;
        }
        if seen.insert(current.pid) {
            roots.push(current);
        }
    }
    let mut named: Vec<Candidate> = roots
        .iter()
        .map(|entry| Candidate {
            pid: entry.pid,
            name: friendly_name(&entry.exe),
        })
        .filter(|candidate| !candidate.name.is_empty())
        .collect();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for candidate in &named {
        *counts.entry(candidate.name.clone()).or_default() += 1;
    }
    for candidate in &mut named {
        if counts[&candidate.name] > 1 {
            candidate.name = format!("{} (process {})", candidate.name, candidate.pid);
        }
    }
    named.sort_by_cached_key(|candidate| (candidate.name.to_lowercase(), candidate.pid));
    named
}

/// The listing's selection identity for one candidate: unique to this
/// listing, never reused by a later one.
pub(crate) fn selection_id(listing: u64, pid: u32) -> String {
    format!("windows-{listing}-{pid}")
}

/// A candidate as the review gate's application, or None when its name
/// cannot be shown safely.
pub(crate) fn application(listing: u64, candidate: &Candidate) -> Option<Application> {
    Application::new(selection_id(listing, candidate.pid), candidate.name.clone()).ok()
}

// ---------------------------------------------------------------------------
// Audio format

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sample {
    I16,
    I24,
    I32,
    F32,
}

/// An uncompressed interleaved format WASAPI hands over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PcmFormat {
    pub sample: Sample,
    pub channels: u16,
    pub rate: u32,
}

/// `WAVE_FORMAT_PCM` and `WAVE_FORMAT_IEEE_FLOAT`.
pub(crate) const WAVE_FORMAT_PCM: u16 = 1;
pub(crate) const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;

impl PcmFormat {
    /// The format a `WAVEFORMATEX` (or an extensible format's sub-format,
    /// passed as `tag`) describes, if TalkQTE can read it.
    pub(crate) fn from_wave(
        tag: u16,
        channels: u16,
        rate: u32,
        bits: u16,
        block_align: u16,
    ) -> Option<Self> {
        let sample = match (tag, bits) {
            (WAVE_FORMAT_PCM, 16) => Sample::I16,
            (WAVE_FORMAT_PCM, 24) => Sample::I24,
            (WAVE_FORMAT_PCM, 32) => Sample::I32,
            (WAVE_FORMAT_IEEE_FLOAT, 32) => Sample::F32,
            _ => return None,
        };
        let format = Self {
            sample,
            channels,
            rate,
        };
        (channels > 0 && rate > 0 && usize::from(block_align) == format.frame_bytes())
            .then_some(format)
    }

    pub(crate) fn sample_bytes(self) -> usize {
        match self.sample {
            Sample::I16 => 2,
            Sample::I24 => 3,
            Sample::I32 | Sample::F32 => 4,
        }
    }

    pub(crate) fn frame_bytes(self) -> usize {
        self.sample_bytes() * usize::from(self.channels)
    }

    /// The format TalkQTE asks process loopback for: the one Microsoft's
    /// sample uses, 16-bit stereo at 44.1 kHz, converted by Windows.
    pub(crate) const REQUESTED: Self = Self {
        sample: Sample::I16,
        channels: 2,
        rate: 44_100,
    };
}

/// The interleaved samples in `bytes`, as floats in -1..=1. A trailing
/// partial sample is ignored.
pub(crate) fn decode(format: PcmFormat, bytes: &[u8]) -> impl Iterator<Item = f32> + '_ {
    bytes
        .chunks_exact(format.sample_bytes())
        .map(move |raw| match format.sample {
            Sample::I16 => f32::from(i16::from_le_bytes([raw[0], raw[1]])) / 32_768.0,
            Sample::I24 => {
                let value = i32::from_le_bytes([0, raw[0], raw[1], raw[2]]) >> 8;
                value as f32 / 8_388_608.0
            }
            Sample::I32 => {
                i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as f32 / 2_147_483_648.0
            }
            Sample::F32 => f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]),
        })
}

// ---------------------------------------------------------------------------
// The capture client and its owner

/// One activated loopback capture client, opened but not yet started.
/// Dropping it releases every Windows object it holds. All calls are on the
/// thread that opened it.
pub(crate) trait Client {
    fn format(&self) -> PcmFormat;
    /// Start the stream, once, before any read. False if Windows refused.
    fn start(&mut self) -> bool;
    /// Move every waiting packet into `input`. Never blocks.
    fn read(&mut self, input: &mut TapInput) -> Result<(), Problem>;
    /// The listed process has exited. Always false for call audio.
    fn target_exited(&self) -> bool;
    /// Stop the stream. False if Windows reported a failure; the client is
    /// released either way.
    fn stop(&mut self) -> bool;
}

/// Start a client that has just opened, unless its start was cancelled while
/// it was opening. A client that is not started is released here, unread.
/// Cancellation after the check cannot recall the start: call audio is then
/// stopped and released, and a chosen application is released.
fn start_opened<C: Client>(mut client: C, cancelled: impl Fn() -> bool) -> Option<C> {
    (!cancelled() && client.start()).then_some(client)
}

fn record(problem: Problem, detail: Option<String>) {
    let label = match problem {
        Problem::StreamFailed => "stream_failed",
        Problem::StartFailed => "start_failed",
        Problem::StopFailed => "stop_failed",
        Problem::RemoveFailed => "remove_failed",
        Problem::PermissionNeeded => "permission_needed",
        Problem::SourceGone => "source_gone",
        Problem::AudioFailed => "audio_failed",
        Problem::StoppedByMacOS => "stopped_by_macos",
        Problem::AudioUnreadable => "audio_unreadable",
    };
    crate::timing_log::record(crate::timing_log::Event::SourceProblem {
        problem: label,
        os_code: None,
        detail,
    });
}

/// Owns one approved operation's client from start to release. Unlike the
/// macOS owner, every Windows call here completes before it returns, so
/// Stopping lasts only for the Stop and release calls themselves.
pub(crate) struct Owner<C: Client> {
    /// Dropping the capture releases the client, then retires the operation.
    capture: Option<Capture<C>>,
    control: Control,
    input: TapInput,
    status: Status,
}

impl<C: Client> Owner<C> {
    /// Open and start the client for the approved operation. The gate reads Capturing
    /// once this returns. Also returns the reader for the client's audio,
    /// already converted to 16 kHz mono.
    pub(crate) fn begin(
        start: Start,
        open: impl FnOnce(&Application, &Control) -> Result<C, Failure>,
        chunk_ms: u64,
    ) -> Result<(Self, Chunker), Failure> {
        let control = start.control();
        let mut capture = start.run(|application, control| {
            start_opened(open(application, control)?, || control.is_cancelled())
                .ok_or(Failure::StartFailed)
        })?;
        let format = capture.stream_mut().format();
        let (input, chunker) = tap(format.rate, format.channels, chunk_ms);
        Ok((
            Self {
                capture: Some(capture),
                control,
                input,
                status: Status {
                    stage: Stage::Running,
                    problem: None,
                },
            },
            chunker,
        ))
    }

    /// Read what is waiting, notice a failure or an exited application, and
    /// release everything once the operation is cancelled for any reason.
    pub(crate) fn poll(&mut self) -> Status {
        if self.status.stage != Stage::Running {
            return self.status;
        }
        if let Some(capture) = self.capture.as_mut() {
            if !self.control.is_cancelled() {
                let client = capture.stream_mut();
                let failed = match client.read(&mut self.input) {
                    Err(problem) => Some(problem),
                    Ok(()) if client.target_exited() => Some(Problem::SourceGone),
                    Ok(()) => None,
                };
                if let Some(problem) = failed {
                    record(problem, None);
                    self.status.problem.get_or_insert(problem);
                    self.control.cancel();
                }
            }
        }
        if self.control.is_cancelled() {
            self.release();
        }
        self.status
    }

    fn release(&mut self) {
        self.status.stage = Stage::Stopping;
        if let Some(mut capture) = self.capture.take() {
            if !capture.stream_mut().stop() {
                // Releasing the client ends its stream regardless.
                record(Problem::StopFailed, None);
            }
            drop(capture);
        }
        self.status.stage = Stage::Released;
    }
}

impl<C: Client> Drop for Owner<C> {
    fn drop(&mut self) {
        // Reached without Released only while unwinding; nothing here needs
        // a callback to finish, so stopping and releasing is safe.
        self.control.cancel();
        if self.capture.is_some() {
            self.release();
        }
    }
}

// ---------------------------------------------------------------------------
// One chosen application, on the host's worker

fn attach<A: Access>(runtime: &A, control: &Control) -> Result<(u64, u64), Refused> {
    use super::timing::TimingError;
    use crate::live_source::Refused as Attach;
    runtime
        .with(|runtime| {
            runtime.sync();
            runtime
                .attach_live_source(control)
                .map(|()| (runtime.engine.session(), runtime.engine.state.elapsed_ms))
        })
        .ok_or(Refused::Clock(TimingError::SessionChanged))?
        .map_err(|refused| {
            Refused::Clock(match refused {
                Attach::SessionChanged => TimingError::SessionChanged,
                Attach::Occupied => TimingError::Occupied,
                Attach::Undeclared | Attach::Spent => TimingError::Undeclared,
            })
        })
}

/// Run one approved application to release on the calling worker: attach it
/// to the live session, open its client, and move its audio to the cloud
/// stream until the operation is cancelled (Stop, the session ending, the
/// application exiting, a stream failure). Its lines reach the engine only
/// through the attached-source sink. Audio still waiting at the end is
/// discarded, as on macOS. Times come from the session clock when the audio
/// is read, as for the macOS call audio tap; there is no device clock binding.
pub(crate) fn run_with<A: Access, C: Client>(
    runtime: A,
    start: Start,
    open: impl FnOnce(&Application, &Control) -> Result<C, Failure>,
    streams: Streams,
    monitor: Monitor,
) -> Result<Report, Refused> {
    run_paced(runtime, start, open, streams, monitor, POLL)
}

fn run_paced<A: Access, C: Client>(
    runtime: A,
    start: Start,
    open: impl FnOnce(&Application, &Control) -> Result<C, Failure>,
    streams: Streams,
    monitor: Monitor,
    poll: Duration,
) -> Result<Report, Refused> {
    let control = start.control();
    let (session, origin_ms) = attach(&runtime, &control)?;
    // Before any Windows request. Nothing is sent until the review is approved.
    let mut feed = cloud_feed(runtime.clone(), session, &control, streams);
    let (mut owner, mut chunker) =
        Owner::begin(start, open, CLOUD_CHUNK_MS).map_err(Refused::Start)?;
    let mut abandon = Abandon {
        monitor: &monitor,
        control: &control,
        released: false,
    };
    let began = Instant::now();
    let mut clock = TapClock::new(origin_ms);
    let mut rows = AudioRows::default();
    let mut reading = true;
    let mut passes = 0_u32;
    loop {
        let status = owner.poll();
        // No stage here waits for a cleanup retry, so none is ever taken;
        // the monitor's bookkeeping is kept as the macOS loop keeps it.
        if monitor.observe(status) {
            monitor.retried(status);
        }
        if status.stage == Stage::Released {
            abandon.released = true;
            return Ok(Report {
                status,
                transcription: feed.end(),
                bracket_width: Duration::ZERO,
            });
        }
        passes = passes.wrapping_add(1);
        if reading && passes.is_multiple_of(ATTACHED_EVERY) {
            reading = runtime.with(|runtime| runtime.live_source_accepts(session, &control))
                == Some(true);
        }
        if feed.failure().is_some() {
            reading = false;
        }
        let chunks = chunker.drain(0);
        if reading && !chunks.is_empty() {
            let now = began.elapsed();
            let accounted = Some(chunker.accounted_ms());
            for chunk in clock.align_accounted(chunks, now, accounted) {
                let end_ms = chunk_end_ms(&chunk, origin_ms, now);
                let start_ms = chunk.start_ms.min(end_ms);
                rows.add(session, start_ms, &chunk.samples);
                if feed.push(start_ms, end_ms, &chunk.samples).is_err() {
                    reading = false;
                    break;
                }
            }
        }
        if feed.poll().is_err() {
            reading = false;
        }
        if !reading {
            control.cancel();
        }
        thread::park_timeout(poll);
    }
}

// ---------------------------------------------------------------------------
// Call audio for a live session, through `system_audio_tap::Handle`

/// A client running on its own thread, which opened it and is the only one
/// that touches it. `stop` ends the thread, which stops and releases the
/// client before it exits.
struct Running {
    stop: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TapStream for Running {
    fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }

    fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        TapStream::stop(self);
    }
}

/// Open and start a client on a new thread and keep reading it there into a
/// ring whose reader is returned. Waits for that to succeed or fail; a failure
/// ends the thread and is returned, so the session carries on with the
/// microphone. `cancelled` is set by a Stop that did not wait for this open:
/// `open` should go no further than it must, and a client that opens anyway is released
/// without being started.
pub(crate) fn spawn_stream<C, F>(
    open: F,
    chunk_ms: u64,
    cancelled: Arc<AtomicBool>,
) -> Result<(Chunker, Box<dyn TapStream>), TapError>
where
    C: Client,
    F: FnOnce(&AtomicBool) -> Result<C, TapError> + Send + 'static,
{
    spawn_paced(open, chunk_ms, cancelled, POLL)
}

fn spawn_paced<C, F>(
    open: F,
    chunk_ms: u64,
    cancelled: Arc<AtomicBool>,
    poll: Duration,
) -> Result<(Chunker, Box<dyn TapStream>), TapError>
where
    C: Client,
    F: FnOnce(&AtomicBool) -> Result<C, TapError> + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let (opened, answer) = mpsc::channel::<Result<Chunker, TapError>>();
    let stopping = stop.clone();
    let failed_flag = failed.clone();
    let thread = thread::Builder::new()
        .name("talkqte-windows-loopback".into())
        .spawn(move || {
            let started = open(&cancelled).and_then(|client| {
                start_opened(client, || cancelled.load(Ordering::Acquire))
                    .ok_or(TapError::StartFailed)
            });
            let mut client = match started {
                Ok(client) => client,
                Err(error) => {
                    let _ = opened.send(Err(error));
                    return;
                }
            };
            let format = client.format();
            let (mut input, chunker) = tap(format.rate, format.channels, chunk_ms);
            if opened.send(Ok(chunker)).is_err() {
                client.stop();
                return;
            }
            while !stopping.load(Ordering::Acquire) {
                if let Err(problem) = client.read(&mut input) {
                    record(problem, None);
                    failed_flag.store(true, Ordering::Release);
                    break;
                }
                thread::park_timeout(poll);
            }
            if !client.stop() {
                record(Problem::StopFailed, None);
            }
            drop(client);
        })
        .map_err(|_| TapError::StartFailed)?;
    let mut running = Running {
        stop,
        failed,
        thread: Some(thread),
    };
    match answer.recv() {
        Ok(Ok(chunker)) => Ok((chunker, Box::new(running))),
        Ok(Err(error)) => {
            TapStream::stop(&mut running);
            Err(error)
        }
        Err(_) => {
            TapStream::stop(&mut running);
            Err(TapError::StartFailed)
        }
    }
}

#[cfg(test)]
mod tests;
