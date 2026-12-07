//! Connects the two feeds of one session. The call feed writes what it
//! captures into a shared reference, indexed by session time; the
//! microphone feed holds each chunk until the reference covers it (or a
//! short wait has passed), cancels it, and hands it on with its own times.
//! Without an attached call feed the microphone passes straight through.
//!
//! Neither side waits for its own next drain: a held microphone chunk goes
//! out as soon as the call's audio covering it is written, and while the
//! microphone waits for the call, the call side is asked to drain early.
//! When the call side drains and its device has delivered nothing for a
//! while (nobody on the call is talking and the tap sends nothing, or the
//! tap stalls), no call audio is coming for what the microphone holds, so
//! that goes out at once instead of after the full wait.

use super::{Canceller, Stats, RATE};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

/// Samples per millisecond.
const PER_MS: u64 = (RATE / 1_000) as u64;
/// Reference kept: four seconds, more than the largest lag plus a wait.
const KEEP: u64 = 4 * RATE as u64;
/// The longest a microphone chunk waits for the call's audio, if the call
/// side neither covers it nor reports its device silent (a stalled drain).
pub const HOLD: Duration = Duration::from_millis(300);
/// While the microphone waits for the call, the call side drains at most
/// this often instead of at its usual pace.
pub const CALL_RETRY: Duration = Duration::from_millis(20);
/// How long the call's device must have delivered nothing before a drain
/// that finds nothing counts as a silent call: a few device periods (512
/// frames at 48 kHz is under 11 ms), so a drain between two periods of a
/// talking call does not count.
pub const QUIET: Duration = Duration::from_millis(50);

/// The call's audio for one session, shared by both feeds.
#[derive(Default)]
pub struct Reference {
    inner: Mutex<Ring>,
    /// Signalled when the call writes, a call feed detaches, or the
    /// microphone starts waiting for more of the call.
    changed: Condvar,
}

#[derive(Default)]
struct Ring {
    /// Session sample index of `samples[0]`.
    start: u64,
    samples: VecDeque<f32>,
    /// One past the last sample written: how far the call is known.
    covered: u64,
    writers: usize,
    /// One past the last call sample the microphone is waiting for; no more
    /// than `covered` when it waits for nothing.
    wanted: u64,
    /// When the call side last drained its device, and when a drain last
    /// found audio the device had delivered.
    checked: Option<Instant>,
    heard: Option<Instant>,
}

impl Ring {
    /// The last drain, if the call's device had delivered nothing for
    /// [`QUIET`] by then: no call audio is coming for microphone audio held
    /// before it. Only with one call feed, which is the one that reported.
    fn quiet(&self) -> Option<Instant> {
        let checked = self.checked.filter(|_| self.writers == 1)?;
        self.heard
            .is_none_or(|heard| checked.saturating_duration_since(heard) >= QUIET)
            .then_some(checked)
    }

    /// Whether audio held since `since` need not wait for the call.
    fn quiet_since(&self, since: Instant) -> bool {
        self.quiet().is_some_and(|checked| checked >= since)
    }
}

impl Reference {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Call audio captured from `start_ms` on the session clock.
    pub fn write(&self, start_ms: u64, samples: &[f32]) {
        let Ok(mut ring) = self.inner.lock() else {
            return;
        };
        let mut at = start_ms * PER_MS;
        // Chunk times are whole milliseconds; within one of where the last
        // chunk ended, this one follows on from it.
        if ring.covered > 0 && at.abs_diff(ring.covered) < PER_MS {
            at = ring.covered;
        }
        if ring.samples.is_empty() {
            ring.start = at;
        }
        let end = ring.start + ring.samples.len() as u64;
        if at < ring.start {
            return;
        }
        if at > end {
            // Silence the call did not send: zeros.
            let gap = (at - end).min(KEEP);
            if gap < at - end {
                ring.samples.clear();
                ring.start = at - gap;
            }
            ring.samples.extend(std::iter::repeat_n(0.0, gap as usize));
        }
        let end = ring.start + ring.samples.len() as u64;
        let overlap = (end - at) as usize;
        let base = (at - ring.start) as usize;
        for (i, &x) in samples.iter().enumerate() {
            if i < overlap {
                ring.samples[base + i] = x;
            } else {
                ring.samples.push_back(x);
            }
        }
        ring.covered = ring.covered.max(at + samples.len() as u64);
        let excess = ring.samples.len().saturating_sub(KEEP as usize);
        ring.samples.drain(..excess);
        ring.start += excess as u64;
        drop(ring);
        self.changed.notify_all();
    }

    fn attach(&self) {
        if let Ok(mut ring) = self.inner.lock() {
            ring.writers += 1;
            ring.checked = None;
            ring.heard = None;
        }
    }

    /// The call side drained its device at `now`; `delivered`: it found
    /// audio there (written or still being cut into a chunk).
    fn drained(&self, delivered: bool, now: Instant) {
        let Ok(mut ring) = self.inner.lock() else {
            return;
        };
        ring.checked = Some(now);
        if delivered {
            ring.heard = Some(now);
        }
        let quiet = ring.quiet().is_some();
        drop(ring);
        if quiet {
            self.changed.notify_all();
        }
    }

    fn detach(&self) {
        if let Ok(mut ring) = self.inner.lock() {
            ring.writers = ring.writers.saturating_sub(1);
        }
        self.changed.notify_all();
    }

    fn attached(&self) -> bool {
        self.inner.lock().is_ok_and(|ring| ring.writers > 0)
    }

    /// How far the call is known, and the drain by which it was known silent.
    fn known(&self) -> (u64, Option<Instant>) {
        self.inner
            .lock()
            .map_or((0, None), |ring| (ring.covered, ring.quiet()))
    }

    /// The microphone waits for the call up to sample `end` (0: for nothing).
    fn want(&self, end: u64) {
        let Ok(mut ring) = self.inner.lock() else {
            return;
        };
        let changed = end > ring.covered && end != ring.wanted;
        ring.wanted = end;
        drop(ring);
        if changed {
            self.changed.notify_all();
        }
    }

    /// Blocks until the call covers sample `end`, no call feed is attached,
    /// the call side finds it has nothing for audio held since `since`, or
    /// `until`, whichever is first. May return early.
    fn wait_for(&self, end: u64, since: Instant, until: Instant) {
        let Ok(ring) = self.inner.lock() else {
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
            return;
        };
        let _ = self.changed.wait_timeout_while(
            ring,
            until.saturating_duration_since(Instant::now()),
            |ring| ring.writers > 0 && ring.covered < end && !ring.quiet_since(since),
        );
    }

    /// The call's samples from `start` (a session sample index), zeros
    /// where none were written or they are gone.
    fn read(&self, start: u64, out: &mut [f32]) {
        out.fill(0.0);
        let Ok(ring) = self.inner.lock() else {
            return;
        };
        for (i, slot) in out.iter_mut().enumerate() {
            let at = start + i as u64;
            if at >= ring.start {
                if let Some(x) = ring.samples.get((at - ring.start) as usize) {
                    *slot = *x;
                }
            }
        }
    }
}

/// The call feed's handle: writes the reference while it lives.
pub struct Writer(Arc<Reference>, Instant);

impl Writer {
    pub fn new(reference: Arc<Reference>) -> Self {
        reference.attach();
        Self(reference, Instant::now())
    }

    pub fn write(&self, start_ms: u64, samples: &[f32]) {
        self.0.write(start_ms, samples);
    }

    /// Reports one drain of the call's device at `now`, after writing what
    /// it gave: `delivered` if the device had delivered any audio since the
    /// last drain. Microphone audio held before a drain that finds the
    /// device silent for [`QUIET`] goes out without waiting for the call.
    pub fn drained(&self, delivered: bool, now: Instant) {
        self.0.drained(delivered, now);
    }

    /// Blocks until `until`, or returns early so the call side drains now:
    /// when the microphone waits for call audio not yet written, at most
    /// once every [`CALL_RETRY`].
    pub fn wait(&mut self, until: Instant) {
        let Ok(mut ring) = self.0.inner.lock() else {
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
            return;
        };
        loop {
            let now = Instant::now();
            if now >= until {
                return;
            }
            let wake = if ring.wanted > ring.covered {
                if now >= self.1 {
                    self.1 = now + CALL_RETRY;
                    return;
                }
                until.min(self.1)
            } else {
                until
            };
            ring = match self.0.changed.wait_timeout(ring, wake - now) {
                Ok((ring, _)) => ring,
                Err(_) => return,
            };
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.0.detach();
    }
}

/// Microphone audio ready to send: its session times and samples.
#[derive(Debug, PartialEq)]
pub struct Ready {
    pub start_ms: u64,
    pub end_ms: u64,
    pub samples: Vec<f32>,
}

struct Held {
    start: u64,
    samples: Vec<f32>,
    since: Instant,
}

/// The microphone feed's side.
pub struct Microphone {
    reference: Arc<Reference>,
    canceller: Canceller,
    held: VecDeque<Held>,
    /// Session sample index one past the last sample given to the
    /// canceller, and of the first sample it still holds.
    next: Option<u64>,
    out_start: u64,
    scratch: Vec<f32>,
}

impl Microphone {
    pub fn new(reference: Arc<Reference>) -> Self {
        let canceller = if suppressor_enabled() {
            Canceller::with_suppressor(super::suppress::Params::default())
        } else {
            Canceller::new()
        };
        Self::with_canceller(reference, canceller)
    }

    /// A microphone feed cancelling with `canceller` (for one with the
    /// residual suppressor).
    pub fn with_canceller(reference: Arc<Reference>, canceller: Canceller) -> Self {
        Self {
            reference,
            canceller,
            held: VecDeque::new(),
            next: None,
            out_start: 0,
            scratch: Vec::new(),
        }
    }

    pub fn stats(&self) -> Stats {
        self.canceller.stats()
    }

    pub fn state(&self) -> super::State {
        self.canceller.state()
    }

    /// A microphone chunk captured from `start_ms`. Returns what is ready
    /// to send, in order.
    pub fn push(&mut self, start_ms: u64, samples: &[f32], now: Instant) -> Vec<Ready> {
        if !samples.is_empty() {
            self.held.push_back(Held {
                start: start_ms * PER_MS,
                samples: samples.to_vec(),
                since: now,
            });
        }
        self.release(now, false)
    }

    /// Releases chunks the reference now covers, held before the call side
    /// found it silent, or that waited long enough.
    pub fn poll(&mut self, now: Instant) -> Vec<Ready> {
        self.release(now, false)
    }

    /// Blocks until held audio is ready or `until`, and returns what is
    /// ready: a held chunk is released as soon as the call's audio covering
    /// it is written or the call side finds it has none, or when it has
    /// waited [`HOLD`], not at the next poll.
    /// Empty only once `until` has passed.
    pub fn wait(&mut self, until: Instant) -> Vec<Ready> {
        loop {
            let now = Instant::now();
            let ready = self.release(now, false);
            if !ready.is_empty() || now >= until {
                return ready;
            }
            match self.held.front() {
                Some(front) => {
                    let end = front.start + front.samples.len() as u64;
                    self.reference
                        .wait_for(end, front.since, until.min(front.since + HOLD));
                }
                None => {
                    std::thread::sleep(until - now);
                    return Vec::new();
                }
            }
        }
    }

    /// Everything held, for a normal stop.
    pub fn finish(&mut self) -> Vec<Ready> {
        let mut ready = self.release(Instant::now(), true);
        self.flush(&mut ready);
        ready
    }

    fn release(&mut self, now: Instant, all: bool) -> Vec<Ready> {
        let mut ready = Vec::new();
        let attached = self.reference.attached();
        let (covered, quiet) = self.reference.known();
        while let Some(front) = self.held.front() {
            let end = front.start + front.samples.len() as u64;
            let waited = now.saturating_duration_since(front.since) >= HOLD;
            // Nothing is coming from the call for it: cancelled against
            // zeros where the call wrote nothing, as at the end of the wait.
            let silent = quiet.is_some_and(|checked| checked >= front.since);
            if !(all || !attached || covered >= end || silent || waited) {
                break;
            }
            let chunk = self.held.pop_front().expect("front exists");
            self.cancel(chunk, &mut ready);
        }
        // What the call side should drain early for.
        let wanted = self
            .held
            .front()
            .map_or(0, |front| front.start + front.samples.len() as u64);
        self.reference.want(wanted);
        ready
    }

    fn cancel(&mut self, chunk: Held, ready: &mut Vec<Ready>) {
        let mut start = chunk.start;
        match self.next {
            // Within a millisecond of where the last chunk ended: the same
            // run of audio.
            Some(next) if start.abs_diff(next) < PER_MS => start = next,
            Some(_) => self.flush(ready),
            None => {}
        }
        if self.next.is_none() {
            self.out_start = start;
        }
        let mut reference = vec![0.0; chunk.samples.len()];
        self.reference.read(start, &mut reference);
        self.scratch.clear();
        self.canceller
            .process(&chunk.samples, &reference, &mut self.scratch);
        self.next = Some(start + chunk.samples.len() as u64);
        self.emit(ready);
    }

    /// Ends the current run: the canceller's held partial block goes out.
    fn flush(&mut self, ready: &mut Vec<Ready>) {
        if self.next.is_some() {
            self.scratch.clear();
            self.canceller.flush(&mut self.scratch);
            self.emit(ready);
        }
        self.next = None;
    }

    fn emit(&mut self, ready: &mut Vec<Ready>) {
        if self.scratch.is_empty() {
            return;
        }
        let samples = std::mem::take(&mut self.scratch);
        let start = self.out_start;
        self.out_start += samples.len() as u64;
        ready.push(Ready {
            start_ms: start / PER_MS,
            end_ms: self.out_start / PER_MS,
            samples,
        });
    }
}

/// The reference of the session being captured now, so both of its feeds
/// find the same one without being handed it.
static CURRENT: Mutex<Option<(u64, Arc<Reference>)>> = Mutex::new(None);

/// Whether this platform's live sessions have a call feed for the
/// microphone to cancel against: the Core Audio tap on macOS, WASAPI process
/// loopback on Windows. Both reach the reference as 16 kHz mono chunks on
/// the session clock through `system_audio_tap::Handle`, and both
/// microphones (the macOS backends, cpal on Windows) through the same tap
/// conversion and live runner, so nothing else differs per platform.
pub const CALL_FEED: bool = cfg!(any(target_os = "macos", windows));

/// Whether cancellation runs: off unless `TALKQTE_ECHO_CANCEL=on`
/// (`TALKQTE_ECHO_CANCEL=off` also leaves it off). Off by default since
/// 7 December 2026: replayed through Deepgram on six saved meetings, the
/// about 10 dB it removes left garbled residue, and copies the text echo
/// guard does not flag rose from 42 to 137. It stays off until residual
/// suppression lands; the microphone then passes straight through.
pub fn enabled() -> bool {
    switched_on(std::env::var("TALKQTE_ECHO_CANCEL").ok().as_deref())
}

/// `enabled` for a given value of `TALKQTE_ECHO_CANCEL`.
pub(super) fn switched_on(value: Option<&str>) -> bool {
    value == Some("on")
}

/// Whether the residual echo suppressor follows the canceller: off unless
/// `TALKQTE_ECHO_SUPPRESS=on`, until it is tried on live calls.
pub fn suppressor_enabled() -> bool {
    suppressor_switched_on(std::env::var("TALKQTE_ECHO_SUPPRESS").ok().as_deref())
}

/// `suppressor_enabled` for a given value of `TALKQTE_ECHO_SUPPRESS`.
pub(super) fn suppressor_switched_on(value: Option<&str>) -> bool {
    value == Some("on")
}

/// The reference the microphone feed of `session` cancels against: none
/// where the platform has no call feed (the microphone then passes
/// straight through without waiting), or when cancellation is off.
pub fn microphone_reference_for(session: u64) -> Option<Arc<Reference>> {
    if !CALL_FEED {
        return None;
    }
    reference_for(session)
}

/// The shared reference of `session`, made when first asked for. Asking for
/// another session replaces it.
pub fn reference_for(session: u64) -> Option<Arc<Reference>> {
    if !enabled() {
        return None;
    }
    let mut slot = CURRENT.lock().ok()?;
    match slot.as_ref() {
        Some((current, reference)) if *current == session => Some(reference.clone()),
        _ => {
            let reference = Reference::new();
            *slot = Some((session, reference.clone()));
            Some(reference)
        }
    }
}
