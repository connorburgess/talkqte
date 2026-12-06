//! Connects the two feeds of one session. The call feed writes what it
//! captures into a shared reference, indexed by session time; the
//! microphone feed holds each chunk until the reference covers it (or a
//! short wait has passed), cancels it, and hands it on with its own times.
//! Without an attached call feed the microphone passes straight through.

use super::{Canceller, Stats, RATE};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Samples per millisecond.
const PER_MS: u64 = (RATE / 1_000) as u64;
/// Reference kept: four seconds, more than the largest lag plus a wait.
const KEEP: u64 = 4 * RATE as u64;
/// The longest a microphone chunk waits for the call's audio. The call's
/// silent chunks are never sent, so its audio may never come.
pub const HOLD: Duration = Duration::from_millis(300);

/// The call's audio for one session, shared by both feeds.
#[derive(Default)]
pub struct Reference {
    inner: Mutex<Ring>,
}

#[derive(Default)]
struct Ring {
    /// Session sample index of `samples[0]`.
    start: u64,
    samples: VecDeque<f32>,
    /// One past the last sample written: how far the call is known.
    covered: u64,
    writers: usize,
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
    }

    fn attach(&self) {
        if let Ok(mut ring) = self.inner.lock() {
            ring.writers += 1;
        }
    }

    fn detach(&self) {
        if let Ok(mut ring) = self.inner.lock() {
            ring.writers = ring.writers.saturating_sub(1);
        }
    }

    fn attached(&self) -> bool {
        self.inner.lock().is_ok_and(|ring| ring.writers > 0)
    }

    fn covered(&self) -> u64 {
        self.inner.lock().map_or(0, |ring| ring.covered)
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
pub struct Writer(Arc<Reference>);

impl Writer {
    pub fn new(reference: Arc<Reference>) -> Self {
        reference.attach();
        Self(reference)
    }

    pub fn write(&self, start_ms: u64, samples: &[f32]) {
        self.0.write(start_ms, samples);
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
        Self {
            reference,
            canceller: Canceller::new(),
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

    /// Releases chunks the reference now covers, or that waited long enough.
    pub fn poll(&mut self, now: Instant) -> Vec<Ready> {
        self.release(now, false)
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
        let covered = self.reference.covered();
        while let Some(front) = self.held.front() {
            let end = front.start + front.samples.len() as u64;
            let waited = now.saturating_duration_since(front.since) >= HOLD;
            if !(all || !attached || covered >= end || waited) {
                break;
            }
            let chunk = self.held.pop_front().expect("front exists");
            self.cancel(chunk, &mut ready);
        }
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

/// Whether cancellation runs: on unless `TALKQTE_ECHO_CANCEL=off`, for
/// comparing with and without it.
pub fn enabled() -> bool {
    std::env::var("TALKQTE_ECHO_CANCEL").map_or(true, |value| value != "off")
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
