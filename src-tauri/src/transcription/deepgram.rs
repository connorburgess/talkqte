//! Deepgram Nova-3 live streaming, the first `StreamingTranscriber`.
//!
//! The request is fixed: `ListenRequest::lab` is its only constructor and
//! its URL always carries `mip_opt_out=true` (Deepgram's per-request opt-out
//! from model training and retention), checked again before connecting. The
//! credential is the person's own Deepgram API key from the Keychain, sent
//! once as a `Token` header on connect, or in a development launch a
//! short-lived token from an owner-only file, sent as a `Bearer` header. An
//! open stream outlives either.
//!
//! A socket thread sends 100 ms linear16 frames, a KeepAlive while no audio
//! is sent, a Finalize when speech has gone 6 s without a final, and
//! CloseStream on finish or at the minute cap.

use super::cloud::{Budget, Full, Language, StreamingTranscriber, SttEvent, SttFailure};
use super::send_queue::SendQueue;
use super::turns::{Piece, TurnAssembler, Word};
use super::vad::{StreamTimeline, VadGate};
use super::SAMPLE_RATE;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

/// English: Nova-3 with `language=en`, `smart_format=true`, and 600 ms endpointing
/// so natural conversational pauses do not chop sentences into tiny fragments.
pub const QUERY_EN: &str = "model=nova-3&language=en&encoding=linear16&sample_rate=16000&channels=1&interim_results=true&punctuate=true&smart_format=true&diarize=true&endpointing=600&utterance_end_ms=1000&vad_events=true&mip_opt_out=true";
/// Multilingual: Nova-3 with `language=multi`, which transcribes several
/// languages and follows switches between them within one stream. Deepgram
/// recommends 100 ms endpointing for code-switching; everything else is the
/// English request. Deepgram cannot detect a language on a live stream, so
/// the choice is made before a session starts.
pub const QUERY_MULTI: &str = "model=nova-3&language=multi&encoding=linear16&sample_rate=16000&channels=1&interim_results=true&punctuate=true&smart_format=true&diarize=true&endpointing=100&utterance_end_ms=1000&vad_events=true&mip_opt_out=true";
#[cfg(test)]
const QUERY: &str = QUERY_EN;
const HOST: &str = "api.deepgram.com";
/// Samples per frame sent: 100 ms.
const FRAME: usize = SAMPLE_RATE / 10;
/// Sent while no audio is, so the stream stays open through silence.
const KEEP_ALIVE: Duration = Duration::from_secs(5);
/// Speech that has gone this long without a final is finalized by request,
/// so a speaker who runs on does not hold a line back indefinitely.
pub const FINALIZE_AFTER: Duration = Duration::from_secs(6);
/// Blocks waiting for the socket thread (12.8 s of 100 ms blocks); audio
/// beyond them is held, bounded, by [`SendQueue`] and sent late.
const QUEUE: usize = 128;

/// One of the two requests this app makes. Neither can be built without the
/// opt-out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListenRequest {
    language: Language,
}

impl ListenRequest {
    /// The English request.
    pub fn lab() -> Self {
        Self::for_language(Language::English)
    }

    pub fn for_language(language: Language) -> Self {
        Self { language }
    }

    /// The exact query string sent, for the run's evidence.
    pub fn query(&self) -> &'static str {
        match self.language {
            Language::English => QUERY_EN,
            Language::Multilingual => QUERY_MULTI,
        }
    }

    pub fn url(&self) -> String {
        format!("wss://{HOST}/v1/listen?{}", self.query())
    }
}

/// Refuses a URL that does not carry the opt-out exactly once.
fn checked(url: &str) -> Result<&str, SttFailure> {
    let query = url.split_once('?').map_or("", |(_, q)| q);
    let opt_outs = query
        .split('&')
        .filter(|p| *p == "mip_opt_out=true")
        .count();
    let others = query
        .split('&')
        .filter(|p| p.starts_with("mip_opt_out"))
        .count();
    if opt_outs == 1 && others == 1 {
        Ok(url)
    } else {
        Err(SttFailure::Protocol)
    }
}

/// One open stream's transport. Tests supply a fake; nothing in tests
/// reaches the network.
pub trait Socket: Send {
    fn send_binary(&mut self, data: Vec<u8>) -> Result<(), SttFailure>;
    fn send_text(&mut self, text: &str) -> Result<(), SttFailure>;
    /// A text message if one arrives within a short wait, else None.
    fn recv(&mut self) -> Result<Option<String>, SttFailure>;
    fn close(&mut self);
}

pub trait Connector: Send + 'static {
    fn connect(&self, url: &str, token: &str) -> Result<Box<dyn Socket>, SttFailure>;
}

/// An HTTP refusal at the handshake, as a fixed code.
pub fn handshake_failure(status: u16) -> SttFailure {
    match status {
        401 | 403 => SttFailure::Auth,
        402 => SttFailure::Quota,
        429 => SttFailure::RateLimited,
        500..=599 => SttFailure::Unavailable,
        _ => SttFailure::Network,
    }
}

pub struct DeepgramStream {
    audio: SendQueue,
    events: Receiver<SttEvent>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DeepgramStream {
    /// Starts the socket thread. The token is moved to that thread and
    /// dropped as soon as the connection is open.
    /// `budget` is the audio this launch may still send, shared by every
    /// stream of the launch.
    pub fn start(
        connector: impl Connector,
        request: ListenRequest,
        token: impl Into<Token>,
        budget: impl Into<Budget>,
    ) -> Self {
        Self::start_with(connector, request, token, budget, Timing::default())
    }

    fn start_with(
        connector: impl Connector,
        request: ListenRequest,
        token: impl Into<Token>,
        budget: impl Into<Budget>,
        timing: Timing,
    ) -> Self {
        let budget = budget.into();
        let token = token.into();
        let (audio, queue) = mpsc::sync_channel(QUEUE);
        let (tx, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("talkqte-cloud-transcription".into())
            .spawn(move || run(connector, request, token, budget, timing, queue, tx, flag))
            .ok();
        Self {
            audio: SendQueue::new(audio),
            events,
            stop,
            thread,
        }
    }
}

impl StreamingTranscriber for DeepgramStream {
    fn push(&mut self, samples: &[f32]) -> Result<(), Full> {
        self.audio.push(samples)
    }

    fn poll(&mut self) -> Vec<SttEvent> {
        self.events.try_iter().collect()
    }

    fn finish(&mut self, wait: Duration) -> Vec<SttEvent> {
        // Audio still held for a slow start goes first, within the wait;
        // closing the queue then asks the thread to send the rest and close.
        let until = Instant::now() + wait;
        let thread = self.thread.as_ref();
        self.audio
            .close_after_flush(until, || thread.is_some_and(|t| !t.is_finished()));
        let mut events = Vec::new();
        while Instant::now() < until {
            match self.events.recv_timeout(Duration::from_millis(20)) {
                Ok(event) => events.push(event),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.thread.as_ref().is_some_and(|t| t.is_finished()) {
                        events.extend(self.events.try_iter());
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        self.abort();
        events
    }

    fn abort(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.audio.close();
    }
}

impl Drop for DeepgramStream {
    fn drop(&mut self) {
        self.abort();
    }
}

/// When the socket thread speaks without audio to send.
#[derive(Clone, Copy)]
struct Timing {
    keep_alive: Duration,
    finalize_after: Duration,
    token_wait: Duration,
    /// Audio sent but nothing heard back for this long: ask for a reply
    /// (`Finalize`, which Deepgram answers even when there is no speech).
    quiet_probe: Duration,
    /// Audio sent but nothing heard back for this long: the stream is
    /// stalled and ends with `stalled`.
    stall_after: Duration,
    /// One frame write that takes longer than this means the connection is
    /// not keeping up; the stream ends with `stalled`.
    slow_write: Duration,
    /// Frames sent between two reads, so replies and a close are read even
    /// while audio is backed up.
    frames_per_read: usize,
    #[cfg(test)]
    now: fn() -> Instant,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            keep_alive: KEEP_ALIVE,
            finalize_after: FINALIZE_AFTER,
            token_wait: TOKEN_WAIT,
            quiet_probe: QUIET_PROBE,
            stall_after: STALL_AFTER,
            slow_write: SLOW_WRITE,
            frames_per_read: FRAMES_PER_READ,
            #[cfg(test)]
            now: Instant::now,
        }
    }
}

impl Timing {
    fn now(&self) -> Instant {
        #[cfg(test)]
        {
            (self.now)()
        }
        #[cfg(not(test))]
        {
            Instant::now()
        }
    }

    fn elapsed(&self, since: Instant) -> Duration {
        self.now().duration_since(since)
    }
}

/// See `Timing`.
const QUIET_PROBE: Duration = Duration::from_secs(5);
const STALL_AFTER: Duration = Duration::from_secs(10);
const SLOW_WRITE: Duration = Duration::from_secs(3);
/// One second of 100 ms frames.
const FRAMES_PER_READ: usize = 10;
/// At most this much audio (two seconds) waits on the socket thread beyond
/// the bounded queue.
const MAX_PENDING_SAMPLES: usize = FRAME * 20;

#[allow(clippy::too_many_arguments)]
fn run(
    connector: impl Connector,
    request: ListenRequest,
    mut token: Token,
    budget: Budget,
    timing: Timing,
    queue: Receiver<Vec<f32>>,
    events: mpsc::Sender<SttEvent>,
    stop: Arc<AtomicBool>,
) {
    let mut events = Out::new(events);
    // The token may arrive after approval: the lab hands it over only once
    // it has seen the review. Audio waits in the bounded queue meanwhile.
    let until = timing.now() + timing.token_wait;
    let credential = loop {
        if stop.load(Ordering::Acquire) {
            return;
        }
        match token.take() {
            Ok(Some(token)) => break token,
            Ok(None) => {}
            Err(failure) => {
                let _ = events.send(SttEvent::Failed(failure));
                return;
            }
        }
        if timing.now() >= until {
            let _ = events.send(SttEvent::Failed(SttFailure::Settings));
            return;
        }
        std::thread::sleep(TOKEN_POLL);
    };
    let url = request.url();
    let socket = checked(&url).and_then(|url| connector.connect(url, &credential));
    drop(credential);
    // Only a credential read for this exact stream can affect key status.
    // Development/file tokens have no receipt; withdrawn streams have no effect.
    if !stop.load(Ordering::Acquire) && matches!(&socket, Err(SttFailure::Auth)) {
        token.note_rejected();
    }
    let mut socket = match socket {
        Ok(socket) => socket,
        Err(failure) => {
            let _ = events.send(SttEvent::Failed(failure));
            return;
        }
    };
    if stop.load(Ordering::Acquire) {
        socket.close();
        return;
    }
    let query = url.split_once('?').map_or("", |(_, query)| query);
    let _ = events.send(SttEvent::Connected {
        query: query.to_string(),
    });
    let mut vad = VadGate::new();
    let mut pending: Vec<i16> = Vec::with_capacity(FRAME * 2);
    let mut last_send = timing.now();
    // When anything was last heard from Deepgram, and whether audio has gone
    // out since; a probe is sent once per quiet spell, and the spell is
    // declared a stall only once the probe has had its own time to be
    // answered.
    let mut last_heard = timing.now();
    let mut sent_since_heard = false;
    let mut probed_at: Option<Instant> = None;
    let mut unfinalized: Option<Instant> = None;
    let mut closing: Option<Instant> = None;
    let mut cap_reached = false;
    loop {
        if stop.load(Ordering::Acquire) {
            socket.close();
            return;
        }
        if closing.is_none() {
            // Take from the bounded queue only while little is waiting here:
            // if the socket falls behind, audio backs up in the queue, where
            // it is dropped and counted, instead of piling up unbounded.
            while pending.len() < MAX_PENDING_SAMPLES {
                match queue.try_recv() {
                    Ok(block) => vad.push_samples(&block, |start_sample, pcm| {
                        events.timeline.record(start_sample, pcm.len() as u64);
                        pending.extend_from_slice(pcm);
                    }),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        closing = Some(timing.now());
                        vad.flush_end(|start_sample, pcm| {
                            events.timeline.record(start_sample, pcm.len() as u64);
                            pending.extend_from_slice(pcm);
                        });
                        break;
                    }
                }
            }
            let flush = closing.is_some();
            let mut sent_frames = 0;
            while (pending.len() >= FRAME || (flush && !pending.is_empty()))
                && sent_frames < timing.frames_per_read
            {
                // Checked per frame, so a withdrawn review stops what is
                // queued from going out.
                if stop.load(Ordering::Acquire) {
                    socket.close();
                    return;
                }
                let take = budget.reserve(pending.len().min(FRAME) as u64) as usize;
                if take == 0 {
                    cap_reached = true;
                    break;
                }
                let bytes: Vec<u8> = pending.drain(..take).flat_map(i16::to_le_bytes).collect();
                let started = timing.now();
                if let Err(failure) = socket.send_binary(bytes) {
                    let _ = events.send(SttEvent::Failed(failure));
                    return;
                }
                if timing.elapsed(started) > timing.slow_write {
                    let _ = events.send(SttEvent::Failed(SttFailure::Stalled));
                    socket.close();
                    return;
                }
                last_send = timing.now();
                // An idle socket owes no transcript reply. Start its response
                // deadline with the first newly sent audio after that idle spell.
                if !sent_since_heard {
                    last_heard = last_send;
                }
                sent_since_heard = true;
                sent_frames += 1;
            }
            // Audio is going out but nothing has come back: ask once, then
            // give up, rather than let audio pile up unheard. The stall is
            // timed from the probe, not only from the last reply, so a slow
            // turn of this loop (a busy machine, slow writes, a wake from
            // sleep) can never skip the probe and end a live transcript
            // without first asking Deepgram for a reply.
            if sent_since_heard
                && probed_at.is_some_and(|at| {
                    timing.elapsed(at) >= timing.stall_after.saturating_sub(timing.quiet_probe)
                })
            {
                let _ = events.send(SttEvent::Failed(SttFailure::Stalled));
                socket.close();
                return;
            }
            if sent_since_heard
                && probed_at.is_none()
                && timing.elapsed(last_heard) >= timing.quiet_probe
            {
                probed_at = Some(timing.now());
                if socket.send_text(r#"{"type":"Finalize"}"#).is_err() {
                    let _ = events.send(SttEvent::Failed(SttFailure::Network));
                    return;
                }
            }
            if cap_reached || closing.is_some() {
                closing.get_or_insert_with(|| timing.now());
                if socket.send_text(r#"{"type":"CloseStream"}"#).is_err() {
                    let _ = events.send(SttEvent::Failed(SttFailure::Network));
                    return;
                }
            } else if timing.elapsed(last_send) >= timing.keep_alive {
                if socket.send_text(r#"{"type":"KeepAlive"}"#).is_err() {
                    let _ = events.send(SttEvent::Failed(SttFailure::Network));
                    return;
                }
                last_send = timing.now();
            }
            // A turn that has run on past the Finalize and its reply is
            // given out as it stands, so a line is never held back long.
            if events
                .turn_since
                .is_some_and(|since| timing.elapsed(since) >= timing.finalize_after + TURN_GRACE)
                && events.end_turn().is_err()
            {
                socket.close();
                return;
            }
            if unfinalized.is_some_and(|since| timing.elapsed(since) >= timing.finalize_after) {
                if socket.send_text(r#"{"type":"Finalize"}"#).is_err() {
                    let _ = events.send(SttEvent::Failed(SttFailure::Network));
                    return;
                }
                unfinalized = None;
            }
        } else if closing.is_some_and(|at| timing.elapsed(at) > Duration::from_secs(5)) {
            socket.close();
            if cap_reached {
                let _ = events.send(SttEvent::Failed(SttFailure::CapReached));
            }
            return;
        }
        let reply = socket.recv();
        if matches!(reply, Ok(Some(_))) {
            last_heard = timing.now();
            sent_since_heard = false;
            probed_at = None;
        }
        match reply {
            Ok(Some(text)) => match parse_message(&text) {
                Ok(Message::Ignored) => {}
                Ok(Message::Partial { interim }) => {
                    unfinalized.get_or_insert_with(|| timing.now());
                    events.interim = Some(interim);
                    if events.send(SttEvent::Partial).is_err() || events.forming().is_err() {
                        socket.close();
                        return;
                    }
                }
                Ok(Message::Final { piece, ends_turn }) => {
                    events.turns.add(piece);
                    events.interim = None;
                    events.turn_since.get_or_insert_with(|| timing.now());
                    if !ends_turn && events.forming().is_err() {
                        socket.close();
                        return;
                    }
                    if ends_turn {
                        unfinalized = None;
                        if events.end_turn().is_err() {
                            socket.close();
                            return;
                        }
                    }
                }
                Ok(Message::TurnEnd) => {
                    unfinalized = None;
                    if events.end_turn().is_err() {
                        socket.close();
                        return;
                    }
                }
                Err(failure) => {
                    let _ = events.send(SttEvent::Failed(failure));
                    socket.close();
                    return;
                }
            },
            Ok(None) => {}
            Err(SttFailure::Closed) if closing.is_some() => {
                if cap_reached {
                    let _ = events.send(SttEvent::Failed(SttFailure::CapReached));
                }
                return;
            }
            Err(failure) => {
                let _ = events.send(SttEvent::Failed(failure));
                return;
            }
        }
    }
}

/// A turn that has run this long past `finalize_after` without its
/// `Finalize` reply ending it is given out as it stands.
const TURN_GRACE: Duration = Duration::from_secs(2);

/// Where the socket thread's events go. Final results wait in the turn in
/// progress until it ends; a failure, and the thread ending, give out that
/// turn first, so no recognized speech is held back or lost.
struct Out {
    tx: mpsc::Sender<SttEvent>,
    turns: TurnAssembler,
    seq: u64,
    timeline: StreamTimeline,
    /// When the turn in progress took its first final result.
    turn_since: Option<Instant>,
    /// The latest interim result, until a final settles it.
    interim: Option<(String, u64, Option<u32>)>,
    /// A forming line is showing, so a turn that ends with no line must
    /// take it away.
    forming_shown: bool,
}

impl Out {
    fn new(tx: mpsc::Sender<SttEvent>) -> Self {
        Self {
            tx,
            turns: TurnAssembler::default(),
            seq: 0,
            timeline: StreamTimeline::default(),
            turn_since: None,
            interim: None,
            forming_shown: false,
        }
    }

    /// Sends the turn in progress as the forming line.
    fn forming(&mut self) -> Result<(), mpsc::SendError<SttEvent>> {
        let Some((text, start_ms, untrusted_speaker)) = self.turns.so_far(self.interim.as_ref())
        else {
            return Ok(());
        };
        self.forming_shown = true;
        let event = SttEvent::Forming {
            text,
            start_ms,
            untrusted_speaker,
        };
        self.tx.send(self.timeline.remap_event(event))
    }

    fn send(&mut self, event: SttEvent) -> Result<(), mpsc::SendError<SttEvent>> {
        if matches!(event, SttEvent::Failed(_)) {
            let _ = self.end_turn();
        }
        self.tx.send(event)
    }

    fn end_turn(&mut self) -> Result<(), mpsc::SendError<SttEvent>> {
        self.turn_since = None;
        self.interim = None;
        let lines = self.turns.end_turn(&mut self.seq);
        // The final line replaces the forming one; with no line, it goes.
        if lines.is_empty() && self.forming_shown {
            self.tx.send(SttEvent::Forming {
                text: String::new(),
                start_ms: 0,
                untrusted_speaker: None,
            })?;
        }
        self.forming_shown = false;
        for event in lines {
            self.tx.send(self.timeline.remap_event(event))?;
        }
        Ok(())
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        let _ = self.end_turn();
    }
}

/// One provider message.
#[derive(Debug, PartialEq)]
pub(crate) enum Message {
    /// Metadata, speech-started and anything unknown.
    Ignored,
    /// An interim result: speech is being heard, with its text so far,
    /// when it began (stream ms) and its most common speaker label.
    Partial { interim: (String, u64, Option<u32>) },
    /// A final result. `ends_turn` when Deepgram's endpointing heard the
    /// speaker pause (`speech_final`) or it answers a `Finalize`.
    Final { piece: Piece, ends_turn: bool },
    /// The turn in progress has ended: `UtteranceEnd`, or an empty final
    /// that closes it.
    TurnEnd,
}

/// One provider message, read. Only `Results` with words carry text.
pub(crate) fn parse_message(text: &str) -> Result<Message, SttFailure> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| SttFailure::Protocol)?;
    match value.get("type").and_then(|t| t.as_str()) {
        Some("Results") => {}
        Some("UtteranceEnd") => return Ok(Message::TurnEnd),
        Some("Metadata" | "SpeechStarted") => return Ok(Message::Ignored),
        Some("Error") | None => return Err(SttFailure::Protocol),
        Some(_) => return Ok(Message::Ignored),
    }
    let alternative = &value["channel"]["alternatives"][0];
    let transcript = alternative["transcript"]
        .as_str()
        .ok_or(SttFailure::Protocol)?
        .trim();
    let is_final = value["is_final"].as_bool() == Some(true);
    let ends_turn = value["speech_final"].as_bool() == Some(true)
        || value["from_finalize"].as_bool() == Some(true);
    if transcript.is_empty() {
        return Ok(if is_final && ends_turn {
            Message::TurnEnd
        } else {
            Message::Ignored
        });
    }
    if !is_final {
        let words = alternative["words"].as_array();
        let start = words
            .and_then(|w| w.first())
            .and_then(|w| w["start"].as_f64())
            .or_else(|| value["start"].as_f64())
            .filter(|t| t.is_finite() && *t >= 0.0)
            .unwrap_or(0.0);
        let mut counts = std::collections::BTreeMap::new();
        for word in words.into_iter().flatten() {
            if let Some(speaker) = word["speaker"].as_u64().and_then(|s| u32::try_from(s).ok()) {
                *counts.entry(speaker).or_insert(0u32) += 1;
            }
        }
        let speaker = counts
            .into_iter()
            .max_by_key(|&(speaker, count)| (count, std::cmp::Reverse(speaker)))
            .map(|(speaker, _)| speaker);
        return Ok(Message::Partial {
            interim: (
                transcript.chars().take(1_000).collect(),
                (start * 1_000.0) as u64,
                speaker,
            ),
        });
    }
    let start = value["start"].as_f64().ok_or(SttFailure::Protocol)?;
    let duration = value["duration"].as_f64().ok_or(SttFailure::Protocol)?;
    if !(start.is_finite() && duration.is_finite() && start >= 0.0 && duration >= 0.0) {
        return Err(SttFailure::Protocol);
    }
    // A result's start and duration cover its audio window, which can begin
    // well before the first word (the first result starts at the stream's
    // first sample, the moment of approval). Time the line by its words
    // when they say, within that window.
    let window_end = start + duration;
    let time = |word: &serde_json::Value, key: &str| {
        word[key]
            .as_f64()
            .filter(|t| t.is_finite() && (start..=window_end).contains(t))
    };
    let words = alternative["words"].as_array();
    let first = words.and_then(|w| w.first()).and_then(|w| time(w, "start"));
    let last = words.and_then(|w| w.last()).and_then(|w| time(w, "end"));
    let (from, to) = match (first, last) {
        (Some(from), Some(to)) if from <= to => (from, to),
        _ => (start, window_end),
    };
    let ms = |seconds: f64| (seconds * 1_000.0) as u64;
    // Each word with its untrusted speaker label, for the turn's split.
    let words = words
        .into_iter()
        .flatten()
        .filter_map(|word| {
            let text = word["punctuated_word"]
                .as_str()
                .or_else(|| word["word"].as_str())?
                .trim();
            if text.is_empty() {
                return None;
            }
            let word_start = time(word, "start").unwrap_or(from);
            let word_end = time(word, "end").unwrap_or(to).max(word_start);
            Some(Word {
                text: text.into(),
                start_ms: ms(word_start),
                end_ms: ms(word_end),
                speaker: word["speaker"].as_u64().and_then(|s| u32::try_from(s).ok()),
            })
        })
        .collect();
    Ok(Message::Final {
        piece: Piece {
            transcript: transcript.chars().take(1_000).collect(),
            start_ms: ms(from),
            end_ms: ms(to),
            words,
        },
        ends_turn,
    })
}

/// One provider message as at most one line, as a turn of its own.
#[cfg(test)]
pub(crate) fn parse(text: &str, seq: &mut u64) -> Result<Option<SttEvent>, SttFailure> {
    Ok(match parse_message(text)? {
        Message::Partial { .. } => Some(SttEvent::Partial),
        Message::Final { piece, .. } => {
            let mut turns = TurnAssembler::default();
            turns.add(piece);
            turns.end_turn(seq).into_iter().next()
        }
        Message::Ignored | Message::TurnEnd => None,
    })
}

/// Opens the live stream with the token from the settings' owner-only file.
/// The token is read on the socket thread, from the owner-only file, as
/// soon as a valid one is there: an empty placeholder is waited for, up to
/// `TOKEN_WAIT` after approval.
pub fn opener(settings: super::cloud::Settings) -> super::cloud::Opener {
    Box::new(move || {
        let budget = super::cloud::launch_budget(&settings);
        let path = settings.token_file;
        Ok(Box::new(DeepgramStream::start(
            Network(Auth::Bearer),
            ListenRequest::for_language(settings.language),
            Token::from_file(path),
            budget,
        )) as Box<dyn StreamingTranscriber>)
    })
}

/// Opens replacement streams after a connection failure. Each reads the
/// token file again, so the token must stay there until Stop.
pub fn reopener(settings: super::cloud::Settings) -> super::cloud::Reopener {
    Box::new(move || {
        Ok(Box::new(DeepgramStream::start(
            Network(Auth::Bearer),
            ListenRequest::for_language(settings.language),
            Token::from_file(settings.token_file.clone()),
            super::cloud::launch_budget(&settings),
        )) as Box<dyn StreamingTranscriber>)
    })
}

/// The stream and its replacements for one session with the person's own
/// key: both draw on the one `budget` made for that session, so reconnects
/// share its cap. The key is read from the Keychain on the socket thread
/// once the review is approved, and again by each replacement, so a key
/// replaced in Settings is used.
pub fn key_streams(
    budget: Budget,
    language: Language,
) -> (super::cloud::Opener, super::cloud::Reopener) {
    key_streams_with(Network(Auth::Key), Token::from_keychain, budget, language)
}

fn key_streams_with<C: Connector + Clone>(
    connector: C,
    token: fn() -> Token,
    budget: Budget,
    language: Language,
) -> (super::cloud::Opener, super::cloud::Reopener) {
    let first = (connector.clone(), budget.clone());
    let opener: super::cloud::Opener = Box::new(move || {
        Ok(Box::new(DeepgramStream::start(
            first.0,
            ListenRequest::for_language(language),
            token(),
            first.1,
        )) as Box<dyn StreamingTranscriber>)
    });
    let reopener: super::cloud::Reopener = Box::new(move || {
        Ok(Box::new(DeepgramStream::start(
            connector.clone(),
            ListenRequest::for_language(language),
            token(),
            budget.clone(),
        )) as Box<dyn StreamingTranscriber>)
    });
    (opener, reopener)
}

/// How long a stream waits after approval for a valid token.
const TOKEN_WAIT: Duration = Duration::from_secs(10);
/// How often it looks.
const TOKEN_POLL: Duration = Duration::from_millis(50);

/// Where the socket thread gets its credential: a fixed one, the owner-only
/// file read when a valid token is there, or the stored key. The text is
/// wiped once the handshake is sent.
pub struct Token(
    Box<dyn FnMut() -> Result<Option<Zeroizing<String>>, SttFailure> + Send>,
    Option<crate::provider_keys::RequestRejection>,
);

impl Token {
    pub fn from_file(path: std::path::PathBuf) -> Self {
        Self(
            Box::new(move || Ok(super::cloud::read_token(&path).ok().map(Zeroizing::new))),
            None,
        )
    }

    /// The person's own Deepgram key, from the Keychain.
    pub fn from_keychain() -> Self {
        Self::from_keys(crate::provider_keys::global())
    }

    /// Read once per stream attempt: a missing key, or a Keychain that
    /// refuses or asks, is not asked again. The stream stops at once with
    /// `key_unavailable`, so the person is told to check the key rather than
    /// waiting out the token wait for a settings problem.
    fn from_keys(keys: &'static crate::provider_keys::Keys) -> Self {
        let mut source = keys.request_key(crate::provider_keys::Provider::Deepgram);
        let rejected_source = source.rejection_handler();
        Self(
            Box::new(move || {
                source
                    .get()
                    .map(|key| Some(Zeroizing::new(key.expose().to_string())))
                    .map_err(|_| SttFailure::KeyUnavailable)
            }),
            Some(rejected_source),
        )
    }

    fn take(&mut self) -> Result<Option<Zeroizing<String>>, SttFailure> {
        (self.0)()
    }

    fn note_rejected(&self) {
        if let Some(source) = &self.1 {
            source.mark_rejected();
        }
    }
}

impl From<String> for Token {
    fn from(token: String) -> Self {
        let mut token = Some(Zeroizing::new(token));
        Self(Box::new(move || Ok(token.take())), None)
    }
}

/// How long opening the TCP connection may take before the stream fails.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How the credential is presented to Deepgram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth {
    /// A short-lived token from `/v1/auth/grant` (development launches).
    Bearer,
    /// The person's own API key.
    Key,
}

impl Auth {
    /// The `Authorization` header value. Never logged.
    pub fn header(self, credential: &str) -> Zeroizing<String> {
        Zeroizing::new(match self {
            Self::Bearer => format!("Bearer {credential}"),
            Self::Key => format!("Token {credential}"),
        })
    }
}

/// The network connector: TLS with the bundled web roots, a WebSocket
/// handshake carrying the credential in the `Authorization` header, then
/// short read waits. A key Deepgram refuses is marked rejected, so Settings
/// says so and the next live start is refused until it is replaced.
#[derive(Clone)]
pub struct Network(pub Auth);

impl Connector for Network {
    fn connect(&self, url: &str, token: &str) -> Result<Box<dyn Socket>, SttFailure> {
        self.connect_inner(url, token)
    }
}

impl Network {
    fn connect_inner(&self, url: &str, token: &str) -> Result<Box<dyn Socket>, SttFailure> {
        use tungstenite::client::IntoClientRequest;
        let mut request = url
            .into_client_request()
            .map_err(|_| SttFailure::Protocol)?;
        let mut value = tungstenite::http::HeaderValue::from_str(&self.0.header(token))
            .map_err(|_| SttFailure::Settings)?;
        value.set_sensitive(true);
        request.headers_mut().insert("Authorization", value);
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| SttFailure::Network)?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let name =
            rustls::pki_types::ServerName::try_from(HOST).map_err(|_| SttFailure::Network)?;
        let tls = rustls::ClientConnection::new(Arc::new(config), name)
            .map_err(|_| SttFailure::Network)?;
        let tcp = {
            use std::net::ToSocketAddrs;
            let addresses = (HOST, 443)
                .to_socket_addrs()
                .map_err(|_| SttFailure::Network)?;
            addresses
                .into_iter()
                .find_map(|address| {
                    std::net::TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).ok()
                })
                .ok_or(SttFailure::Network)?
        };
        tcp.set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|_| SttFailure::Network)?;
        tcp.set_read_timeout(Some(Duration::from_secs(10)))
            .map_err(|_| SttFailure::Network)?;
        let stream = rustls::StreamOwned::new(tls, tcp);
        let (socket, _) = tungstenite::client(request, stream).map_err(|error| match error {
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response)) => {
                handshake_failure(response.status().as_u16())
            }
            _ => SttFailure::Network,
        })?;
        socket
            .get_ref()
            .sock
            .set_read_timeout(Some(Duration::from_millis(20)))
            .map_err(|_| SttFailure::Network)?;
        Ok(Box::new(NetworkSocket(socket)))
    }
}

type TlsSocket =
    tungstenite::WebSocket<rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>>;

struct NetworkSocket(TlsSocket);

fn io_failure(error: tungstenite::Error) -> Result<Option<String>, SttFailure> {
    match error {
        tungstenite::Error::Io(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) =>
        {
            Ok(None)
        }
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
            Err(SttFailure::Closed)
        }
        _ => Err(SttFailure::Network),
    }
}

impl Socket for NetworkSocket {
    fn send_binary(&mut self, data: Vec<u8>) -> Result<(), SttFailure> {
        self.0
            .send(tungstenite::Message::Binary(data.into()))
            .map_err(|_| SttFailure::Network)
    }

    fn send_text(&mut self, text: &str) -> Result<(), SttFailure> {
        self.0
            .send(tungstenite::Message::Text(text.into()))
            .map_err(|_| SttFailure::Network)
    }

    fn recv(&mut self) -> Result<Option<String>, SttFailure> {
        match self.0.read() {
            Ok(tungstenite::Message::Text(text)) => Ok(Some(text.to_string())),
            Ok(tungstenite::Message::Close(_)) => Err(SttFailure::Closed),
            Ok(_) => Ok(None),
            Err(error) => io_failure(error),
        }
    }

    fn close(&mut self) {
        let _ = self.0.close(None);
        let _ = self.0.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc::SyncSender, Mutex};

    /// What the fake socket saw, and what it will answer.
    #[derive(Default)]
    struct Wire {
        url: Option<String>,
        token: Option<String>,
        binary: Vec<usize>,
        binary_bytes: Vec<Vec<u8>>,
        text: Vec<String>,
        replies: std::collections::VecDeque<Result<Option<String>, SttFailure>>,
        closed: bool,
        /// Each binary send takes this long, as on a slow network.
        send_delay: Duration,
        /// How many binary frames had been sent when the first reply was read.
        binary_at_first_reply: Option<usize>,
        /// The connection is not made until this is cleared, so a test can
        /// queue audio and replies first and every run starts the same.
        hold_connect: bool,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Wire>>, Option<SttFailure>);

    impl Connector for Fake {
        fn connect(&self, url: &str, token: &str) -> Result<Box<dyn Socket>, SttFailure> {
            if let Some(failure) = self.1 {
                return Err(failure);
            }
            while self.0.lock().unwrap().hold_connect {
                std::thread::sleep(Duration::from_millis(1));
            }
            let mut wire = self.0.lock().unwrap();
            wire.url = Some(url.into());
            wire.token = Some(token.into());
            Ok(Box::new(self.clone()))
        }
    }

    impl Socket for Fake {
        fn send_binary(&mut self, data: Vec<u8>) -> Result<(), SttFailure> {
            let delay = self.0.lock().unwrap().send_delay;
            std::thread::sleep(delay);
            let mut wire = self.0.lock().unwrap();
            wire.binary.push(data.len());
            wire.binary_bytes.push(data);
            Ok(())
        }
        fn send_text(&mut self, text: &str) -> Result<(), SttFailure> {
            let mut wire = self.0.lock().unwrap();
            wire.text.push(text.into());
            if text.contains("CloseStream") {
                wire.replies.push_back(Err(SttFailure::Closed));
            }
            Ok(())
        }
        fn recv(&mut self) -> Result<Option<String>, SttFailure> {
            std::thread::sleep(Duration::from_millis(2));
            let mut wire = self.0.lock().unwrap();
            let reply = wire.replies.pop_front().unwrap_or(Ok(None));
            if matches!(reply, Ok(Some(_))) && wire.binary_at_first_reply.is_none() {
                wire.binary_at_first_reply = Some(wire.binary.len());
            }
            reply
        }
        fn close(&mut self) {
            self.0.lock().unwrap().closed = true;
        }
    }

    fn result(transcript: &str, is_final: bool, start: f64, speakers: &[u64]) -> String {
        let words: Vec<_> = speakers
            .iter()
            .map(|s| serde_json::json!({"word":"fictional","start":start,"end":start+0.1,"speaker":s}))
            .collect();
        serde_json::json!({"type":"Results","is_final":is_final,"speech_final":is_final,"start":start,"duration":1.5,
            "channel":{"alternatives":[{"transcript":transcript,"words":words}]}})
        .to_string()
    }

    #[test]
    fn held_auth_handshake_cannot_reject_replacement_or_aborted_stream() {
        use crate::provider_keys::{
            KeyState, Keys, MemoryStore, Probe, ProbeResult, Provider, Secret,
        };
        use std::sync::mpsc;
        struct Offline;
        impl Probe for Offline {
            fn check(&self, _: Provider, _: &Secret) -> ProbeResult {
                panic!("no provider probe");
            }
        }
        struct Held {
            entered: mpsc::Sender<()>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl Connector for Held {
            fn connect(&self, _: &str, _: &str) -> Result<Box<dyn Socket>, SttFailure> {
                self.entered.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
                Err(SttFailure::Auth)
            }
        }
        const KEY: &str = "0123456789abcdef0123456789abcdef01234567";
        for boundary in ["current", "replace", "abort", "overlap"] {
            let keys = Box::leak(Box::new(Keys::new(
                Box::<MemoryStore>::default(),
                Box::new(Offline),
            )));
            keys.set(Provider::Deepgram, KEY).unwrap();
            let (entered, started) = mpsc::channel();
            let (release, held) = mpsc::channel();
            let connector = Held {
                entered,
                release: Mutex::new(held),
            };
            let mut stream = DeepgramStream::start(
                connector,
                ListenRequest::lab(),
                Token::from_keys(keys),
                Duration::from_secs(60),
            );
            started.recv_timeout(Duration::from_secs(2)).unwrap();
            if matches!(boundary, "replace" | "overlap") {
                keys.set(Provider::Deepgram, &format!("{KEY}replacement"))
                    .unwrap();
            }
            // A reconnect/new stream has its own acquisition even while
            // the old handshake is still held in its connector.
            let newer = if boundary == "overlap" {
                let (entered, started) = mpsc::channel();
                let (release, held) = mpsc::channel();
                let stream = DeepgramStream::start(
                    Held {
                        entered,
                        release: Mutex::new(held),
                    },
                    ListenRequest::lab(),
                    Token::from_keys(keys),
                    Duration::from_secs(60),
                );
                started.recv_timeout(Duration::from_secs(2)).unwrap();
                Some((stream, release))
            } else {
                None
            };
            if boundary == "abort" {
                stream.abort();
            }
            release.send(()).unwrap();
            wait_for(&mut stream, |events| {
                events.contains(&SttEvent::Failed(SttFailure::Auth))
            });
            assert_eq!(
                keys.status().of(Provider::Deepgram).state,
                if boundary == "current" {
                    KeyState::Rejected
                } else {
                    KeyState::Set
                }
            );
            if let Some((mut newer, release)) = newer {
                release.send(()).unwrap();
                wait_for(&mut newer, |events| {
                    events.contains(&SttEvent::Failed(SttFailure::Auth))
                });
                assert_eq!(
                    keys.status().of(Provider::Deepgram).state,
                    KeyState::Rejected
                );
                if let Some(thread) = newer.thread.take() {
                    thread.join().unwrap();
                }
            }
            if let Some(thread) = stream.thread.take() {
                thread.join().unwrap();
            }
        }
    }

    #[test]
    fn a_line_is_timed_by_its_words_not_by_its_audio_window() {
        // The first result's window starts at the stream's first sample, the
        // moment of approval; its words start two seconds later.
        let text = serde_json::json!({"type":"Results","is_final":true,"start":0.0,"duration":3.5,
            "channel":{"alternatives":[{"transcript":"Before I go tomorrow,","words":[
                {"word":"before","start":2.04,"end":2.3,"speaker":0},
                {"word":"tomorrow","start":2.9,"end":3.32,"speaker":0}]}]}})
        .to_string();
        let mut seq = 0;
        let Some(SttEvent::Final {
            start_ms, end_ms, ..
        }) = parse(&text, &mut seq).unwrap()
        else {
            panic!("a final")
        };
        assert_eq!((start_ms, end_ms), (2_040, 3_320));
        // Word times outside the window are not trusted: the window is used.
        let odd = serde_json::json!({"type":"Results","is_final":true,"start":1.0,"duration":1.0,
            "channel":{"alternatives":[{"transcript":"Fictional.","words":[
                {"word":"fictional","start":9.0,"end":9.5}]}]}})
        .to_string();
        let Some(SttEvent::Final {
            start_ms, end_ms, ..
        }) = parse(&odd, &mut seq).unwrap()
        else {
            panic!("a final")
        };
        assert_eq!((start_ms, end_ms), (1_000, 2_000));
    }

    fn wait_for(
        stream: &mut DeepgramStream,
        mut done: impl FnMut(&[SttEvent]) -> bool,
    ) -> Vec<SttEvent> {
        let until = Instant::now() + Duration::from_secs(5);
        let mut events = Vec::new();
        while !done(&events) {
            assert!(
                Instant::now() < until,
                "socket thread did not deliver: {events:?}"
            );
            events.extend(stream.poll());
            std::thread::sleep(Duration::from_millis(5));
        }
        events
    }

    #[test]
    fn each_language_sends_its_exact_query_and_reports_it_when_connected() {
        for (language, query) in [
            (Language::English, QUERY_EN),
            (Language::Multilingual, QUERY_MULTI),
        ] {
            let fake = Fake::default();
            let mut stream = DeepgramStream::start(
                fake.clone(),
                ListenRequest::for_language(language),
                "t".repeat(24),
                Duration::from_secs(60),
            );
            stream.push(&[0.25; FRAME]).unwrap();
            let events = stream.finish(Duration::from_secs(2));
            let url = fake.0.lock().unwrap().url.clone().unwrap();
            assert_eq!(url, format!("wss://api.deepgram.com/v1/listen?{query}"));
            assert_eq!(checked(&url), Ok(url.as_str()));
            assert!(events.contains(&SttEvent::Connected {
                query: query.to_string()
            }));
        }
        // The two differ only where Deepgram's documentation says they should.
        assert_eq!(
            QUERY_MULTI,
            QUERY_EN
                .replace("language=en", "language=multi")
                .replace("endpointing=600", "endpointing=100")
        );
    }

    #[test]
    fn a_multilingual_sessions_replacement_streams_stay_multilingual() {
        let fake = Fake::default();
        let (opener, mut reopener) = key_streams_with(
            fake.clone(),
            || Token::from("t".repeat(24)),
            Budget::new(Duration::from_secs(60)),
            Language::Multilingual,
        );
        let mut first = opener().unwrap();
        first.push(&[0.25; FRAME]).unwrap();
        let _ = first.finish(Duration::from_secs(2));
        let opened = fake.0.lock().unwrap().url.take().unwrap();
        assert!(opened.ends_with(QUERY_MULTI));
        // The replacement after a connection failure keeps the language.
        let mut replacement = reopener().unwrap();
        replacement.push(&[0.25; FRAME]).unwrap();
        let _ = replacement.finish(Duration::from_secs(2));
        let reopened = fake.0.lock().unwrap().url.take().unwrap();
        assert_eq!(reopened, opened);
    }

    #[test]
    fn the_request_always_opts_out_and_the_token_is_only_a_header() {
        let request = ListenRequest::lab();
        let url = request.url();
        assert!(url.starts_with("wss://api.deepgram.com/v1/listen?"));
        assert_eq!(checked(&url), Ok(url.as_str()));
        for part in [
            "model=nova-3",
            "encoding=linear16",
            "sample_rate=16000",
            "channels=1",
            "punctuate=true",
            "smart_format=true",
            "diarize=true",
            "endpointing=600",
            "mip_opt_out=true",
        ] {
            assert!(request.query().split('&').any(|p| p == part), "{part}");
        }
        assert_eq!(
            checked("wss://h/v1/listen?model=nova-3"),
            Err(SttFailure::Protocol)
        );
        assert_eq!(
            checked("wss://h/v1/listen?mip_opt_out=false"),
            Err(SttFailure::Protocol)
        );
        assert_eq!(
            checked("wss://h/v1/listen?mip_opt_out=true&mip_opt_out=false"),
            Err(SttFailure::Protocol)
        );
        let fake = Fake::default();
        let token = "fictional.token_".to_string() + &"y".repeat(30);
        let mut stream = DeepgramStream::start(
            fake.clone(),
            request,
            token.clone(),
            Duration::from_secs(60),
        );
        stream.push(&[0.25; FRAME]).unwrap();
        let _ = stream.finish(Duration::from_secs(2));
        let wire = fake.0.lock().unwrap();
        assert_eq!(wire.url.as_deref(), Some(url.as_str()));
        assert!(!wire.url.as_deref().unwrap().contains(&token));
        assert_eq!(wire.token.as_deref(), Some(token.as_str()));
    }

    /// A store that counts reads, so a test can see the Keychain is asked
    /// once per stream attempt.
    #[derive(Default)]
    struct Counting(
        crate::provider_keys::MemoryStore,
        std::sync::atomic::AtomicUsize,
    );
    impl crate::provider_keys::SecretStore for &'static Counting {
        fn get(
            &self,
            account: &str,
        ) -> Result<Option<crate::provider_keys::Secret>, crate::provider_keys::StoreError>
        {
            self.1.fetch_add(1, Ordering::SeqCst);
            self.0.get(account)
        }
        fn set(
            &self,
            account: &str,
            secret: &crate::provider_keys::Secret,
        ) -> Result<(), crate::provider_keys::StoreError> {
            self.0.set(account, secret)
        }
        fn delete(&self, account: &str) -> Result<(), crate::provider_keys::StoreError> {
            self.0.delete(account)
        }
    }

    struct Offline;
    impl crate::provider_keys::Probe for Offline {
        fn check(
            &self,
            _: crate::provider_keys::Provider,
            _: &crate::provider_keys::Secret,
        ) -> crate::provider_keys::ProbeResult {
            crate::provider_keys::ProbeResult::Unreachable
        }
    }

    fn fictional_keys() -> &'static crate::provider_keys::Keys {
        Box::leak(Box::new(crate::provider_keys::Keys::new(
            Box::new(crate::provider_keys::MemoryStore::default()),
            Box::new(Offline),
        )))
    }

    #[test]
    fn the_persons_key_is_sent_only_as_a_token_header_on_the_opt_out_url() {
        use crate::provider_keys::{KeyState, Provider};
        const KEY: &str = "0123456789abcdef0123456789abcdef01234567";
        let keys = fictional_keys();
        keys.set(Provider::Deepgram, KEY).unwrap();
        let fake = Fake::default();
        let mut stream = DeepgramStream::start(
            fake.clone(),
            ListenRequest::lab(),
            Token::from_keys(keys),
            Duration::from_secs(60),
        );
        stream.push(&[0.25; FRAME]).unwrap();
        let _ = stream.finish(Duration::from_secs(2));
        let wire = fake.0.lock().unwrap();
        // The stored key, on the opt-out URL, never in it.
        assert_eq!(wire.token.as_deref(), Some(KEY));
        let url = wire.url.as_deref().unwrap();
        assert!(url.ends_with("mip_opt_out=true") && !url.contains(KEY));
        // The header Deepgram expects for an API key, unlike the lab's token.
        assert_eq!(*Auth::Key.header(KEY), format!("Token {KEY}"));
        assert_eq!(*Auth::Bearer.header("t"), "Bearer t");
        // A refusal of the key marks it rejected; a lab token's does not.
        let mut development = Token::from("fictional-development-token".to_string());
        development.take().unwrap();
        development.note_rejected();
        assert_eq!(keys.status().deepgram.state, KeyState::Set);
        let mut stored = Token::from_keys(keys);
        stored.take().unwrap();
        stored.note_rejected();
        assert_eq!(keys.status().deepgram.state, KeyState::Rejected);
    }

    #[test]
    fn a_removed_key_opens_no_stream_and_the_keychain_is_asked_once() {
        let counting: &'static Counting = Box::leak(Box::default());
        let keys: &'static crate::provider_keys::Keys = Box::leak(Box::new(
            crate::provider_keys::Keys::new(Box::new(counting), Box::new(Offline)),
        ));
        let fake = Fake::default();
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            Token::from_keys(keys),
            Duration::from_secs(60),
            Timing {
                // Long enough that only an immediate stop passes.
                token_wait: Duration::from_secs(30),
                ..Timing::default()
            },
        );
        // The socket thread may already have failed and closed the queue, so
        // the audio can be refused (`Full`) as well as taken; either is fine.
        let _ = stream.push(&[0.25; FRAME]);
        let events = stream.finish(Duration::from_secs(2));
        // Said as the key, not as development settings, and at once.
        assert!(events.contains(&SttEvent::Failed(SttFailure::KeyUnavailable)));
        assert!(fake.0.lock().unwrap().url.is_none());
        assert_eq!(counting.1.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_sessions_replacement_streams_share_its_minute_budget() {
        // A one-second budget: the first stream spends it; the replacement
        // made from the same session's streams sends nothing more.
        let fake = Fake::default();
        let (opener, mut reopener) = key_streams_with(
            fake.clone(),
            || Token::from("t".repeat(24)),
            Budget::new(Duration::from_secs(1)),
            Language::English,
        );
        let mut first = opener().unwrap();
        first.push(&[0.1; SAMPLE_RATE]).unwrap();
        let _ = first.finish(Duration::from_secs(2));
        let sent = fake.0.lock().unwrap().binary.iter().sum::<usize>();
        assert_eq!(sent, SAMPLE_RATE * 2);
        let mut replacement = reopener().unwrap();
        replacement.push(&[0.1; FRAME]).unwrap();
        let mut events = Vec::new();
        let until = Instant::now() + Duration::from_secs(5);
        while !events.contains(&SttEvent::Failed(SttFailure::CapReached)) && Instant::now() < until
        {
            events.extend(replacement.poll());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(events.contains(&SttEvent::Failed(SttFailure::CapReached)));
        assert_eq!(fake.0.lock().unwrap().binary.iter().sum::<usize>(), sent);
    }

    #[test]
    fn audio_goes_out_in_100_ms_linear16_frames_and_finish_flushes_and_closes() {
        let fake = Fake::default();
        let mut stream = DeepgramStream::start(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        stream.push(&[0.1; 4_000]).unwrap();
        let _ = stream.finish(Duration::from_secs(2));
        let wire = fake.0.lock().unwrap();
        assert_eq!(
            wire.binary,
            vec![3_200, 3_200, 1_600],
            "two full frames and the rest"
        );
        assert_eq!(
            wire.text.last().map(String::as_str),
            Some(r#"{"type":"CloseStream"}"#)
        );
    }

    #[test]
    fn finals_carry_audio_times_and_an_untrusted_speaker_and_partials_only_form_a_line() {
        let fake = Fake::default();
        fake.0.lock().unwrap().replies.extend([
            Ok(Some(r#"{"type":"Metadata"}"#.into())),
            Ok(Some(result("Fictional partial", false, 0.0, &[0]))),
            Ok(Some(result("Fictional final line.", true, 2.0, &[1, 1, 0]))),
            Ok(Some(result("", true, 3.5, &[]))),
        ]);
        let mut stream = DeepgramStream::start(
            fake,
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        let events = wait_for(&mut stream, |e| e.len() >= 4);
        assert!(matches!(events[0], SttEvent::Connected { .. }));
        assert_eq!(events[1], SttEvent::Partial);
        // The interim words become the forming line, never a final.
        assert_eq!(
            events[2],
            SttEvent::Forming {
                text: "Fictional partial".into(),
                start_ms: 0,
                untrusted_speaker: Some(0),
            }
        );
        assert_eq!(
            events[3],
            SttEvent::Final {
                seq: 1,
                text: "Fictional final line.".into(),
                start_ms: 2_000,
                end_ms: 2_100,
                untrusted_speaker: Some(1),
            }
        );
    }

    /// A final result with labelled words, as Deepgram sends it.
    fn piece(words: &[(&str, f64, u64)], speech_final: bool) -> String {
        let transcript = words.iter().map(|w| w.0).collect::<Vec<_>>().join(" ");
        let start = words[0].1;
        let words: Vec<_> = words
            .iter()
            .map(|(w, at, s)| {
                serde_json::json!({"word": w.to_lowercase(), "punctuated_word": w,
                    "start": at, "end": at + 0.3, "speaker": s})
            })
            .collect();
        serde_json::json!({"type":"Results","is_final":true,"speech_final":speech_final,
            "start":start,"duration":2.0,
            "channel":{"alternatives":[{"transcript":transcript,"words":words}]}})
        .to_string()
    }

    fn finals(events: &[SttEvent]) -> Vec<(String, Option<u32>)> {
        events
            .iter()
            .filter_map(|e| match e {
                SttEvent::Final {
                    text,
                    untrusted_speaker,
                    ..
                } => Some((text.clone(), *untrusted_speaker)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn final_fragments_become_one_line_when_the_speaker_pauses() {
        let fake = Fake::default();
        fake.0.lock().unwrap().replies.extend([
            Ok(Some(result("The fictional", false, 0.0, &[0]))),
            Ok(Some(piece(
                &[("The", 0.0, 0), ("fictional", 0.35, 0), ("depot", 0.7, 0)],
                false,
            ))),
            Ok(Some(piece(&[("count", 1.05, 0), ("moves", 1.4, 2)], false))),
            Ok(Some(piece(&[("to", 1.75, 0), ("Thursday.", 2.1, 0)], true))),
            // A pause long enough for an utterance end, not for endpointing.
            Ok(Some(piece(
                &[
                    ("Then", 3.0, 1),
                    ("the", 3.35, 1),
                    ("night", 3.7, 1),
                    ("shift", 4.05, 1),
                    ("starts.", 4.4, 1),
                ],
                false,
            ))),
            Ok(Some(
                r#"{"type":"UtteranceEnd","last_word_end":4.7}"#.into(),
            )),
        ]);
        let mut stream = DeepgramStream::start(
            fake,
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        let events = wait_for(&mut stream, |e| finals(e).len() >= 2);
        assert_eq!(
            finals(&events),
            vec![
                (
                    "The fictional depot count moves to Thursday.".into(),
                    Some(0)
                ),
                ("Then the night shift starts.".into(), Some(1)),
            ]
        );
        let numbers: Vec<u64> = events
            .iter()
            .filter_map(|e| match e {
                SttEvent::Final { seq, start_ms, .. } => Some(seq * 100_000 + start_ms),
                _ => None,
            })
            .collect();
        assert_eq!(numbers, vec![100_000, 203_000]);
        stream.abort();
    }

    #[test]
    fn the_turn_so_far_is_sent_as_it_forms_and_the_final_line_follows() {
        let fake = Fake::default();
        fake.0.lock().unwrap().replies.extend([
            Ok(Some(result("The fictional", false, 0.0, &[0]))),
            Ok(Some(piece(
                &[("The", 0.0, 0), ("fictional", 0.35, 0), ("depot", 0.7, 0)],
                false,
            ))),
            Ok(Some(result("count moves", false, 1.05, &[0]))),
            Ok(Some(piece(&[("count", 1.05, 0), ("moves.", 1.4, 0)], true))),
        ]);
        let mut stream = DeepgramStream::start(
            fake,
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        let events = wait_for(&mut stream, |e| !finals(e).is_empty());
        let forming: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                SttEvent::Forming { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            forming,
            vec![
                "The fictional",
                "The fictional depot",
                "The fictional depot count moves",
            ]
        );
        assert_eq!(
            finals(&events),
            vec![("The fictional depot count moves.".into(), Some(0))]
        );
        // Every forming event comes before the line that settles it.
        let last_forming = events
            .iter()
            .rposition(|e| matches!(e, SttEvent::Forming { .. }))
            .unwrap();
        let line = events
            .iter()
            .position(|e| matches!(e, SttEvent::Final { .. }))
            .unwrap();
        assert!(last_forming < line);
        stream.abort();
    }

    #[test]
    fn a_turn_in_progress_is_delivered_before_a_failure() {
        let fake = Fake::default();
        fake.0.lock().unwrap().replies.extend([
            Ok(Some(piece(
                &[("Fictional", 0.0, 0), ("words", 0.35, 0)],
                false,
            ))),
            Err(SttFailure::Network),
        ]);
        let mut stream = DeepgramStream::start(
            fake,
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        let events = wait_for(&mut stream, |e| {
            e.iter().any(|e| matches!(e, SttEvent::Failed(_)))
        });
        let failed = events
            .iter()
            .position(|e| matches!(e, SttEvent::Failed(SttFailure::Network)))
            .unwrap();
        let line = events
            .iter()
            .position(|e| matches!(e, SttEvent::Final { .. }))
            .expect("the words already final are not lost");
        assert!(line < failed);
    }

    #[test]
    fn a_turn_without_a_pause_is_given_out_after_the_finalize_wait() {
        let fake = Fake::default();
        fake.0.lock().unwrap().replies.push_back(Ok(Some(piece(
            &[("Fictional", 0.0, 0), ("monologue", 0.35, 0)],
            false,
        ))));
        let mut stream = DeepgramStream::start_with(
            fake,
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
            Timing {
                finalize_after: Duration::from_millis(50),
                ..Timing::default()
            },
        );
        // No speech_final, no utterance end, no reply to Finalize: the turn
        // still comes out once `finalize_after` and the grace have passed.
        let started = Instant::now();
        let mut events = Vec::new();
        while finals(&events).is_empty() {
            events.extend(stream.poll());
            assert!(started.elapsed() < Duration::from_secs(5), "{events:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(started.elapsed() >= TURN_GRACE);
        assert_eq!(
            finals(&events),
            vec![("Fictional monologue".into(), Some(0))]
        );
        stream.abort();
    }

    #[test]
    fn handshake_refusals_and_protocol_errors_are_fixed_codes() {
        assert_eq!(handshake_failure(401), SttFailure::Auth);
        assert_eq!(handshake_failure(403), SttFailure::Auth);
        assert_eq!(handshake_failure(402), SttFailure::Quota);
        assert_eq!(handshake_failure(429), SttFailure::RateLimited);
        // A server error is the provider's outage, not the person's network.
        assert_eq!(handshake_failure(500), SttFailure::Unavailable);
        assert_eq!(handshake_failure(503), SttFailure::Unavailable);
        assert_eq!(handshake_failure(418), SttFailure::Network);
        let mut stream = DeepgramStream::start(
            Fake(Default::default(), Some(SttFailure::Auth)),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        let events = wait_for(&mut stream, |e| !e.is_empty());
        assert_eq!(events, vec![SttEvent::Failed(SttFailure::Auth)]);
        let mut seq = 0;
        assert_eq!(
            parse(r#"{"type":"Error","description":"x"}"#, &mut seq),
            Err(SttFailure::Protocol)
        );
        assert_eq!(parse("not json", &mut seq), Err(SttFailure::Protocol));
    }

    /// An owner-only folder and an empty placeholder token file in it, as
    /// the lab launcher leaves them before the review.
    #[cfg(unix)]
    fn placeholder() -> (std::path::PathBuf, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        // Unique per call: two tests can read the same clock value.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "talkqte-stt-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = dir.join("stt-token");
        std::fs::write(&file, "").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        (dir, file)
    }

    #[cfg(unix)]
    #[test]
    fn a_token_handed_over_after_approval_is_waited_for_and_the_audio_kept() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, file) = placeholder();
        // The placeholder passes the start-time check without being read.
        assert_eq!(super::super::cloud::check_token_file(&file), Ok(()));
        let fake = Fake::default();
        let mut stream = DeepgramStream::start(
            fake.clone(),
            ListenRequest::lab(),
            Token::from_file(file.clone()),
            Duration::from_secs(60),
        );
        // Speech after approval, before the token: kept, not sent yet.
        for _ in 0..5 {
            stream.push(&[0.1; FRAME]).unwrap();
        }
        std::thread::sleep(Duration::from_millis(200));
        assert!(fake.0.lock().unwrap().url.is_none(), "no connection yet");
        // The lab writes the token beside it and renames it over the placeholder.
        let next = dir.join("stt-token.next");
        std::fs::write(&next, "fictional.token_".to_string() + &"z".repeat(30)).unwrap();
        std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::rename(&next, &file).unwrap();
        let events = wait_for(&mut stream, |e| {
            e.iter().any(|e| matches!(e, SttEvent::Connected { .. }))
        });
        // The query actually used, with the opt-out and without the token.
        assert!(events.contains(&SttEvent::Connected {
            query: QUERY.to_string()
        }));
        assert!(QUERY.split('&').any(|p| p == "mip_opt_out=true"));
        let _ = stream.finish(Duration::from_secs(2));
        assert_eq!(fake.0.lock().unwrap().binary.len(), 5, "nothing was lost");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_token_that_never_arrives_stops_the_stream_with_settings() {
        let (dir, file) = placeholder();
        let fake = Fake::default();
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            Token::from_file(file),
            Duration::from_secs(60),
            Timing {
                token_wait: Duration::from_millis(150),
                ..Timing::default()
            },
        );
        // On a slow machine the wait can end before this push, closing the
        // queue: the audio is then refused (`Full`) rather than taken.
        let _ = stream.push(&[0.1; FRAME]);
        let events = wait_for(&mut stream, |e| !e.is_empty());
        assert_eq!(events, vec![SttEvent::Failed(SttFailure::Settings)]);
        assert!(fake.0.lock().unwrap().url.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn queued_audio_stops_going_out_as_soon_as_the_stream_is_stopped() {
        let fake = Fake::default();
        fake.0.lock().unwrap().send_delay = Duration::from_millis(20);
        let mut stream = DeepgramStream::start(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        // About 6 s of audio queued, which takes over a second to send.
        for _ in 0..64 {
            stream.push(&[0.1; FRAME]).unwrap();
        }
        let until = Instant::now() + Duration::from_secs(5);
        while fake.0.lock().unwrap().binary.is_empty() {
            assert!(Instant::now() < until, "nothing was sent");
            std::thread::sleep(Duration::from_millis(2));
        }
        stream.abort();
        std::thread::sleep(Duration::from_millis(300));
        let wire = fake.0.lock().unwrap();
        assert!(
            wire.binary.len() < 10,
            "{} frames went out",
            wire.binary.len()
        );
        assert!(wire.closed);
    }

    /// Short timings so the stall tests run in well under a second.
    fn quick() -> Timing {
        Timing {
            quiet_probe: Duration::from_millis(100),
            stall_after: Duration::from_millis(250),
            slow_write: Duration::from_millis(60),
            ..Timing::default()
        }
    }

    #[test]
    fn a_stream_that_takes_audio_but_never_answers_is_probed_then_stopped_as_stalled() {
        let fake = Fake::default();
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
            quick(),
        );
        // Audio keeps going out; Deepgram never says anything back.
        let until = Instant::now() + Duration::from_secs(5);
        let mut events = Vec::new();
        while !events.contains(&SttEvent::Failed(SttFailure::Stalled)) {
            assert!(Instant::now() < until, "never stopped: {events:?}");
            let _ = stream.push(&[0.1; FRAME]);
            events.extend(stream.poll());
            std::thread::sleep(Duration::from_millis(10));
        }
        let wire = fake.0.lock().unwrap();
        // It asked for a reply once before giving up, and closed the socket.
        assert_eq!(
            wire.text.iter().filter(|t| t.contains("Finalize")).count(),
            1,
            "{:?}",
            wire.text
        );
        assert!(wire.closed);
    }

    thread_local! {
        static SCRIPT_TIME: std::cell::Cell<Instant> = std::cell::Cell::new(Instant::now());
    }

    // A synchronous socket script owns audio, reply delivery and logical time.
    // Caller scheduling and wall-clock pauses cannot invent a network stall.
    fn scripted_quiet_spell(
        answer: bool,
        initial_silence: bool,
    ) -> (Vec<SttEvent>, usize, usize, bool) {
        scripted_reads(answer, initial_silence, Duration::from_millis(75))
    }

    // `per_read` is the logical time each pass of the socket loop takes.
    fn scripted_reads(
        answer: bool,
        initial_silence: bool,
        per_read: Duration,
    ) -> (Vec<SttEvent>, usize, usize, bool) {
        struct Script {
            audio: SyncSender<Vec<f32>>,
            stop: Arc<AtomicBool>,
            state: Arc<Mutex<(usize, usize, bool)>>,
            answer: bool,
            initial_silence: bool,
            per_read: Duration,
        }
        impl Connector for Script {
            fn connect(&self, _: &str, _: &str) -> Result<Box<dyn Socket>, SttFailure> {
                Ok(Box::new(Script {
                    audio: self.audio.clone(),
                    stop: self.stop.clone(),
                    state: self.state.clone(),
                    answer: self.answer,
                    initial_silence: self.initial_silence,
                    per_read: self.per_read,
                }))
            }
        }
        impl Socket for Script {
            fn send_binary(&mut self, _: Vec<u8>) -> Result<(), SttFailure> {
                Ok(())
            }
            fn send_text(&mut self, text: &str) -> Result<(), SttFailure> {
                assert_eq!(text, r#"{"type":"Finalize"}"#);
                self.state.lock().unwrap().1 += 1;
                Ok(())
            }
            fn recv(&mut self) -> Result<Option<String>, SttFailure> {
                SCRIPT_TIME.with(|t| t.set(t.get() + self.per_read));
                let mut state = self.state.lock().unwrap();
                state.0 += 1;
                if self.initial_silence && state.0 == 1 {
                    SCRIPT_TIME.with(|t| t.set(t.get() + Duration::from_secs(30)));
                }
                // Each quiet spell crosses the100ms probe but stays below250ms.
                if state.0 == 12 {
                    self.stop.store(true, Ordering::Release);
                }
                self.audio.try_send(vec![0.1; FRAME]).unwrap();
                Ok((self.answer && state.0.is_multiple_of(3))
                    .then(|| r#"{"type":"Metadata"}"#.into()))
            }
            fn close(&mut self) {
                self.state.lock().unwrap().2 = true;
            }
        }
        SCRIPT_TIME.with(|t| t.set(Instant::now()));
        let (audio, queue) = mpsc::sync_channel(QUEUE);
        audio
            .send(vec![if initial_silence { 0.0 } else { 0.1 }; FRAME])
            .unwrap();
        let (tx, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new((0, 0, false)));
        run(
            Script {
                audio,
                stop: stop.clone(),
                state: state.clone(),
                answer,
                initial_silence,
                per_read,
            },
            ListenRequest::lab(),
            Token::from("t".repeat(24)),
            Duration::from_secs(60).into(),
            Timing {
                now: || SCRIPT_TIME.with(|t| t.get()),
                ..quick()
            },
            queue,
            tx,
            stop,
        );
        let (reads, probes, closed) = *state.lock().unwrap();
        (events.try_iter().collect(), reads, probes, closed)
    }

    #[test]
    fn speech_after_long_gated_silence_gets_a_fresh_response_deadline() {
        let (events, reads, _, closed) = scripted_quiet_spell(true, true);
        assert_eq!(reads, 12);
        assert!(closed);
        assert!(!events.iter().any(|e| matches!(e, SttEvent::Failed(_))));
    }

    #[test]
    fn a_reply_keeps_the_stream_alive_through_a_quiet_spell() {
        let (events, reads, probes, closed) = scripted_quiet_spell(true, false);
        assert_eq!(
            events,
            vec![SttEvent::Connected {
                query: QUERY.into()
            }]
        );
        assert_eq!((reads, probes, closed), (12, 4, true));
    }

    #[test]
    fn the_same_quiet_spell_without_replies_is_probed_then_stalled() {
        let (events, reads, probes, closed) = scripted_quiet_spell(false, false);
        assert_eq!(
            events,
            vec![
                SttEvent::Connected {
                    query: QUERY.into()
                },
                SttEvent::Failed(SttFailure::Stalled)
            ]
        );
        assert_eq!((reads, probes, closed), (4, 1, true));
    }

    #[test]
    fn a_slow_pass_longer_than_the_stall_window_still_probes_before_stopping() {
        // A busy machine or a wake from sleep: each pass of the socket loop
        // takes 400 ms, past both the 100 ms probe and the 250 ms stall.
        // The stream must still ask for a reply and give it a pass to come
        // back before it ends the transcript as stalled.
        let (events, reads, probes, closed) =
            scripted_reads(false, false, Duration::from_millis(400));
        assert_eq!(
            events,
            vec![
                SttEvent::Connected {
                    query: QUERY.into()
                },
                SttEvent::Failed(SttFailure::Stalled)
            ]
        );
        assert_eq!((reads, probes, closed), (2, 1, true));
    }

    #[test]
    fn a_write_that_takes_too_long_stops_the_stream_as_stalled() {
        let fake = Fake::default();
        fake.0.lock().unwrap().send_delay = Duration::from_millis(120);
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
            quick(),
        );
        stream.push(&[0.1; FRAME]).unwrap();
        let events = wait_for(&mut stream, |e| {
            e.contains(&SttEvent::Failed(SttFailure::Stalled))
        });
        assert!(events.contains(&SttEvent::Failed(SttFailure::Stalled)));
        assert!(fake.0.lock().unwrap().closed);
    }

    #[test]
    fn a_socket_that_falls_behind_backs_audio_up_in_the_bounded_queue_not_without_limit() {
        // Audio arrives every 5 ms and each frame takes 50 ms to send: the
        // socket thread holds at most two seconds, the queue fills, the
        // bounded hold behind it fills, and later audio is refused (the feed
        // counts and discloses it) instead of collecting without limit.
        let fake = Fake::default();
        fake.0.lock().unwrap().send_delay = Duration::from_millis(50);
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(600),
            Timing::default(),
        );
        let mut refused = 0;
        for _ in 0..800 {
            if stream.push(&[0.1; FRAME]).is_err() {
                refused += 1;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let sent = fake.0.lock().unwrap().binary.len();
        assert!(refused > 0, "nothing was refused; {sent} frames sent");
        // Everything accepted is either sent, queued, held behind the queue,
        // or among the two seconds held on the socket thread.
        let held = super::super::send_queue::MAX_HELD_MS / 100;
        assert!(800 - refused <= sent + QUEUE + held + MAX_PENDING_SAMPLES / FRAME + 1);
        stream.abort();
    }

    /// How many frames had gone out when a reply, arriving while 3 s of
    /// audio was backed up, was read.
    fn frames_before_reply(frames_per_read: usize) -> usize {
        let fake = Fake::default();
        fake.0.lock().unwrap().send_delay = Duration::from_millis(5);
        // The connection waits until three seconds of audio and the reply
        // are queued, so the socket thread never reads before the backlog
        // is there, however the threads are scheduled.
        fake.0.lock().unwrap().hold_connect = true;
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
            Timing {
                frames_per_read,
                ..Timing::default()
            },
        );
        for _ in 0..30 {
            stream.push(&[0.1; FRAME]).unwrap();
        }
        fake.0.lock().unwrap().replies.push_back(Ok(Some(result(
            "Fictional line.",
            true,
            0.0,
            &[0],
        ))));
        fake.0.lock().unwrap().hold_connect = false;
        wait_for(&mut stream, |e| {
            e.iter().any(|e| matches!(e, SttEvent::Final { .. }))
        });
        let at = fake.0.lock().unwrap().binary_at_first_reply.unwrap();
        at
    }

    #[test]
    fn replies_are_read_between_seconds_of_backed_up_audio() {
        // With a second of frames between reads, the reply is read long
        // before the backlog is gone; without a limit, only after all the
        // socket thread holds (two seconds; the rest waits in the queue).
        assert!(frames_before_reply(FRAMES_PER_READ) < 20);
        assert_eq!(frames_before_reply(usize::MAX), MAX_PENDING_SAMPLES / FRAME);
    }

    #[test]
    fn two_streams_of_one_launch_share_its_minute_cap() {
        let budget = Budget::new(Duration::from_secs(1));
        let first = Fake::default();
        let mut stream = DeepgramStream::start(
            first.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            budget.clone(),
        );
        stream.push(&[0.1; SAMPLE_RATE]).unwrap();
        let _ = stream.finish(Duration::from_secs(2));
        assert_eq!(
            first.0.lock().unwrap().binary.iter().sum::<usize>(),
            SAMPLE_RATE * 2
        );
        // The launch's minute is spent: a later stream sends nothing.
        let second = Fake::default();
        let mut later =
            DeepgramStream::start(second.clone(), ListenRequest::lab(), "t".repeat(24), budget);
        later.push(&[0.1; FRAME]).unwrap();
        let events = wait_for(&mut later, |e| {
            e.contains(&SttEvent::Failed(SttFailure::CapReached))
        });
        assert!(events.contains(&SttEvent::Failed(SttFailure::CapReached)));
        assert!(second.0.lock().unwrap().binary.is_empty());
    }

    #[test]
    fn the_minute_cap_stops_sending_and_reports_why() {
        let fake = Fake::default();
        // A one-minute cap, then 61 s of audio: exactly 60 s is sent.
        let mut stream = DeepgramStream::start(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        for _ in 0..61 {
            stream.push(&[0.1; SAMPLE_RATE]).unwrap();
        }
        let events = wait_for(&mut stream, |e| {
            e.contains(&SttEvent::Failed(SttFailure::CapReached))
        });
        assert!(events.contains(&SttEvent::Failed(SttFailure::CapReached)));
        let wire = fake.0.lock().unwrap();
        assert_eq!(wire.binary.iter().sum::<usize>(), 60 * SAMPLE_RATE * 2);
        assert!(wire.text.iter().any(|t| t.contains("CloseStream")));
    }

    #[test]
    fn speech_without_a_final_is_finalized_and_silence_is_kept_alive() {
        let fake = Fake::default();
        fake.0.lock().unwrap().replies.push_back(Ok(Some(result(
            "A speaker who runs on",
            false,
            0.0,
            &[0],
        ))));
        let timing = Timing {
            keep_alive: Duration::from_millis(60),
            finalize_after: Duration::from_millis(80),
            ..Timing::default()
        };
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
            timing,
        );
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let text = fake.0.lock().unwrap().text.clone();
            let finalized = text.iter().filter(|t| t.contains("Finalize")).count();
            if finalized == 1 && text.iter().any(|t| t.contains("KeepAlive")) {
                break;
            }
            assert!(Instant::now() < until, "{text:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        // One Finalize per run of speech without a final, not a stream of them.
        std::thread::sleep(Duration::from_millis(200));
        let text = fake.0.lock().unwrap().text.clone();
        assert_eq!(text.iter().filter(|t| t.contains("Finalize")).count(), 1);
        stream.abort();
    }

    #[test]
    fn a_lost_connection_is_reported_once_with_no_reconnect() {
        let fake = Fake::default();
        fake.0
            .lock()
            .unwrap()
            .replies
            .push_back(Err(SttFailure::Network));
        let mut stream = DeepgramStream::start(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
        );
        let events = wait_for(&mut stream, |e| e.len() >= 2);
        assert!(matches!(events[0], SttEvent::Connected { .. }));
        assert_eq!(events[1..], [SttEvent::Failed(SttFailure::Network)]);
        std::thread::sleep(Duration::from_millis(50));
        assert!(stream.poll().is_empty());
        assert!(fake.0.lock().unwrap().url.is_some());
    }

    #[test]
    fn vad_gates_pure_silence_and_keeps_connection_alive_with_keepalive() {
        let fake = Fake::default();
        let timing = Timing {
            keep_alive: Duration::from_millis(40),
            ..Timing::default()
        };
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
            timing,
        );
        // Feed 2 seconds of silence and quiet sub-threshold noise.
        for i in 0..20 {
            let val = if i % 2 == 0 { 0.0 } else { 0.002 };
            stream.push(&[val; FRAME]).unwrap();
        }
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let wire = fake.0.lock().unwrap();
            let keep_alives = wire
                .text
                .iter()
                .filter(|t| *t == r#"{"type":"KeepAlive"}"#)
                .count();
            if keep_alives >= 2 {
                assert!(
                    wire.binary.is_empty(),
                    "silence should send zero PCM frames"
                );
                assert!(!wire.closed);
                break;
            }
            drop(wire);
            assert!(Instant::now() < until, "expected KeepAlive frames");
            std::thread::sleep(Duration::from_millis(10));
        }
        let events = stream.finish(Duration::from_secs(2));
        assert!(!events.iter().any(|e| matches!(e, SttEvent::Failed(_))));
        assert!(fake.0.lock().unwrap().binary.is_empty());
    }

    #[test]
    fn vad_flushes_pre_roll_on_speech_onset_and_sends_hangover_before_gating() {
        use std::f32::consts::PI;
        let fake = Fake::default();
        let timing = Timing {
            keep_alive: Duration::from_millis(60),
            ..Timing::default()
        };
        let mut stream = DeepgramStream::start_with(
            fake.clone(),
            ListenRequest::lab(),
            "t".repeat(24),
            Duration::from_secs(60),
            timing,
        );
        // 700 ms digital silence, then 300 ms tagged sub-threshold pre-roll.
        for _ in 0..7 {
            stream.push(&[0.0; FRAME]).unwrap();
        }
        for _ in 0..3 {
            stream.push(&[0.002; FRAME]).unwrap();
        }
        // 500 ms synthetic sine speech starting at input 1,000 ms.
        for f in 0..5 {
            let chunk: Vec<f32> = (0..FRAME)
                .map(|n| {
                    0.2 * (2.0 * PI * 440.0 * (f * FRAME + n) as f32 / SAMPLE_RATE as f32).sin()
                })
                .collect();
            stream.push(&chunk).unwrap();
        }
        // 2,500 ms trailing silence (beyond 1,400 ms hangover).
        for _ in 0..25 {
            stream.push(&[0.0; FRAME]).unwrap();
        }
        // Wait for 22 active+hangover frames (300ms pre-roll + 500ms speech + 1400ms hangover)
        // and at least one KeepAlive after gating resumes.
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let wire = fake.0.lock().unwrap();
            let has_keepalive = wire.text.iter().any(|t| *t == r#"{"type":"KeepAlive"}"#);
            if wire.binary.len() == 22 && has_keepalive {
                break;
            }
            drop(wire);
            assert!(
                Instant::now() < until,
                "timed out waiting for VAD + KeepAlive"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // Deepgram sends a Final timed at 0.30..0.80 s on its compressed stream.
        let final_msg = serde_json::json!({
            "type": "Results",
            "is_final": true,
            "speech_final": true,
            "start": 0.0,
            "duration": 1.2,
            "channel": {
                "alternatives": [{
                    "transcript": "Fictional speech line.",
                    "words": [
                        {"word": "Fictional", "start": 0.30, "end": 0.50, "speaker": 0},
                        {"word": "line", "start": 0.50, "end": 0.80, "speaker": 0}
                    ]
                }]
            }
        })
        .to_string();
        fake.0
            .lock()
            .unwrap()
            .replies
            .push_back(Ok(Some(final_msg)));
        let events = wait_for(&mut stream, |e| {
            e.iter().any(|ev| matches!(ev, SttEvent::Final { .. }))
        });
        let _ = stream.finish(Duration::from_secs(2));

        let wire = fake.0.lock().unwrap();
        // 22 * 100ms frames = 2,200ms = 70,400 bytes; 1,800ms of silence suppressed.
        assert_eq!(wire.binary.len(), 22);
        assert_eq!(wire.binary.iter().sum::<usize>(), 22 * FRAME * 2);
        // First emitted pre-roll sample matches the tagged 0.002 pre-roll, not 0.0.
        let first_sample = i16::from_le_bytes([wire.binary_bytes[0][0], wire.binary_bytes[0][1]]);
        assert_eq!(first_sample, (0.002 * i16::MAX as f32) as i16);
        // Provider 300..800 ms maps back to true input 1,000..1,500 ms.
        assert!(events.contains(&SttEvent::Final {
            seq: 1,
            text: "Fictional speech line.".into(),
            start_ms: 1_000,
            end_ms: 1_500,
            untrusted_speaker: Some(0),
        }));
    }

    #[test]
    fn abort_during_in_flight_connect_closes_socket_without_emitting_connected() {
        let fake = Fake::default();
        fake.0.lock().unwrap().hold_connect = true;
        let mut stream = DeepgramStream::start(
            fake.clone(),
            ListenRequest::lab(),
            "fictional-token".to_string(),
            Duration::from_secs(60),
        );
        // Abort while connect() is still blocked in-flight.
        stream.abort();
        fake.0.lock().unwrap().hold_connect = false;
        if let Some(thread) = stream.thread.take() {
            thread.join().unwrap();
        }
        let events = stream.poll();
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SttEvent::Connected { .. })),
            "aborted stream must not emit Connected: {events:?}"
        );
        let wire = fake.0.lock().unwrap();
        if wire.url.is_some() {
            assert!(wire.closed, "socket opened after abort must be closed");
        }
    }
}
