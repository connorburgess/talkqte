//! Echo cancellation of the call in the microphone, with the call tap as the
//! reference. When the call plays through speakers, the microphone picks it
//! up again 8 to 400 ms later and 8 to 19 dB down, and the transcriber then
//! hears it as the person. This removes that copy before the microphone's
//! audio reaches the transcriber or the local recording.
//!
//! Pipeline, per microphone block of 16 ms:
//! 1. The bulk delay of the echo is found by GCC-PHAT over seconds in which
//!    the call plays ([`delay`]), and checked again every minute.
//! 2. A partitioned frequency-domain NLMS filter after that delay models
//!    the speakers-to-microphone path and subtracts its estimate
//!    ([`filter`]). It learns only while the person is not speaking over
//!    the call, and its output is used only where it makes a block quieter.
//! 3. Optionally ([`suppress`], off unless `TALKQTE_ECHO_SUPPRESS=on`), a
//!    residual echo suppressor then turns down, band by band, what the
//!    filter's echo estimate says is still echo. It adds one block (16 ms)
//!    of delay.
//! 4. Until a delay is found, when nothing plays, or when no call tap is
//!    attached, the microphone passes through exactly as captured (one
//!    block later with the suppressor, within float rounding).
//!
//! Live sessions use it only with `TALKQTE_ECHO_CANCEL=on`: it is off by
//! default until residual suppression lands (see [`link::enabled`]).
//!
//! Nothing here stores or sends anything; it changes only the microphone
//! samples already on their way to the transcriber and the recording.

pub mod delay;
pub mod fft;
pub mod filter;
pub mod link;
pub mod suppress;

use delay::{DelayEstimator, Outcome};
use filter::{Filter, BLOCK};
use std::collections::VecDeque;
use suppress::Suppressor;

pub use filter::Counts;

/// Samples per second; the transcription rate.
pub const RATE: usize = crate::transcription::SAMPLE_RATE;
/// The filter starts this many samples before the measured delay (16 ms),
/// so a delay that shrinks a little stays inside it.
pub const PRE_DELAY: usize = 256;
/// Filter partitions of `BLOCK` samples: 1,280 taps, 80 ms (16 ms before
/// the measured delay and 64 ms after it).
pub const PARTITIONS: usize = 5;
/// Samples between delay checks once one is found: one minute.
const RECHECK: usize = 60 * RATE;
/// A new estimate this far (in samples, 6 ms) from the current delay moves
/// the filter; nearer ones are inside its span.
const SHIFT: usize = 96;
/// Reference kept for the delayed filter input.
const HISTORY: usize = delay::MAX_LAG + 2 * BLOCK;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Listening for the call's echo; the microphone passes through.
    Estimating,
    /// Cancelling after this bulk delay, in samples.
    Cancelling { delay: usize },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub filter: Counts,
    /// Delay estimates that moved the filter after the first.
    pub delay_changes: u64,
    /// Checks that found no echo (headphones, speakers off).
    pub no_echo: u64,
}

/// One microphone's canceller. Feed it time-aligned microphone and call
/// samples; it returns the microphone with the echo removed, in order and
/// with the same number of samples overall. Up to one block is held between
/// calls; [`Canceller::flush`] returns it.
pub struct Canceller {
    estimator: DelayEstimator,
    filter: Filter,
    state: State,
    /// The measured echo lag, in samples, while cancelling.
    lag: usize,
    rechecking: bool,
    /// A different lag seen once, waiting for a second estimate to agree.
    candidate: Option<usize>,
    since_check: usize,
    history: VecDeque<f32>,
    pending_mic: Vec<f32>,
    pending_ref: Vec<f32>,
    stats: Stats,
    /// The residual echo suppressor, when switched on, and how many real
    /// samples of the block it holds.
    suppressor: Option<Suppressor>,
    suppressor_held: usize,
    scratch: Vec<f32>,
}

impl Default for Canceller {
    fn default() -> Self {
        Self::new()
    }
}

impl Canceller {
    pub fn new() -> Self {
        Self {
            estimator: DelayEstimator::new(),
            filter: Filter::new(PARTITIONS),
            state: State::Estimating,
            lag: 0,
            rechecking: false,
            candidate: None,
            since_check: 0,
            history: VecDeque::from(vec![0.0; HISTORY]),
            pending_mic: Vec::with_capacity(BLOCK),
            pending_ref: Vec::with_capacity(BLOCK),
            stats: Stats::default(),
            suppressor: None,
            suppressor_held: 0,
            scratch: Vec::with_capacity(BLOCK),
        }
    }

    /// A canceller followed by the residual echo suppressor. Its output is
    /// one block (16 ms) later than the canceller's alone.
    pub fn with_suppressor(params: suppress::Params) -> Self {
        Self {
            suppressor: Some(Suppressor::new(params)),
            ..Self::new()
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn stats(&self) -> Stats {
        Stats {
            filter: self.filter.counts,
            ..self.stats
        }
    }

    /// Microphone samples and the call samples captured at the same session
    /// times (zeros where the call had nothing). Appends the output for
    /// every complete block to `out`.
    pub fn process(&mut self, microphone: &[f32], reference: &[f32], out: &mut Vec<f32>) {
        assert_eq!(microphone.len(), reference.len());
        let mut offset = 0;
        while offset < microphone.len() {
            let take = (BLOCK - self.pending_mic.len()).min(microphone.len() - offset);
            self.pending_mic
                .extend_from_slice(&microphone[offset..offset + take]);
            self.pending_ref
                .extend_from_slice(&reference[offset..offset + take]);
            offset += take;
            if self.pending_mic.len() == BLOCK {
                self.block(out);
            }
        }
    }

    /// Returns the held partial block, cancelled without learning from it,
    /// and treats what follows as after a gap in the audio.
    pub fn flush(&mut self, out: &mut Vec<f32>) {
        if !self.pending_mic.is_empty() {
            self.block(out);
        }
        if let Some(suppressor) = &mut self.suppressor {
            let start = self.scratch.len();
            suppressor.drain(&mut self.scratch);
            out.extend_from_slice(&self.scratch[start..start + self.suppressor_held]);
            self.scratch.clear();
            self.suppressor_held = 0;
        }
        self.filter.gap();
    }

    fn block(&mut self, out: &mut Vec<f32>) {
        let microphone = std::mem::take(&mut self.pending_mic);
        let mut reference = std::mem::take(&mut self.pending_ref);
        let n = microphone.len();
        // A partial block's missing samples are zeros: its outputs depend
        // only on the reference up to their own times.
        reference.resize(BLOCK, 0.0);
        for &x in &reference {
            self.history.pop_front();
            self.history.push_back(x);
        }

        if n == BLOCK {
            self.check_delay(&microphone, &reference);
        }
        let target = if self.suppressor.is_some() {
            &mut self.scratch
        } else {
            &mut *out
        };
        let start = target.len();
        let mut echo = [0.0f32; BLOCK];
        match self.state {
            State::Estimating => target.extend_from_slice(&microphone),
            State::Cancelling { delay } => {
                let end = self.history.len() - delay;
                let frame: Vec<f32> = self.history.range(end - 2 * BLOCK..end).copied().collect();
                self.filter.process(&microphone, &frame, target);
                echo = *self.filter.echo();
            }
        }
        if let Some(suppressor) = &mut self.suppressor {
            let mut block = [0.0f32; BLOCK];
            block[..n].copy_from_slice(&self.scratch[start..start + n]);
            self.scratch.clear();
            suppressor.process(&block, &echo, &mut self.scratch);
            out.extend_from_slice(&self.scratch[..self.suppressor_held]);
            self.scratch.clear();
            self.suppressor_held = n;
        }
        if n < BLOCK {
            // The history holds zeros where this block had no audio; the
            // next block starts after a gap, so its reference is unknown.
            self.filter.gap();
        }
        self.pending_mic = microphone;
        self.pending_mic.clear();
        self.pending_ref = reference;
        self.pending_ref.clear();
    }

    fn check_delay(&mut self, microphone: &[f32], reference: &[f32]) {
        let checking = matches!(self.state, State::Estimating) || self.rechecking;
        if !checking {
            self.since_check += BLOCK;
            if self.since_check >= RECHECK {
                self.rechecking = true;
                self.estimator.restart();
            }
            if !self.rechecking {
                // Keep the estimator's reference history current.
                self.estimator.idle(reference);
                return;
            }
        }
        match self.estimator.push(microphone, reference) {
            Outcome::Pending => {}
            Outcome::Found(estimate) => {
                let delay = estimate.lag.saturating_sub(PRE_DELAY);
                match self.state {
                    State::Estimating => {
                        self.filter.reset();
                        self.state = State::Cancelling { delay };
                        self.lag = estimate.lag;
                    }
                    State::Cancelling { .. } if estimate.lag.abs_diff(self.lag) > SHIFT => {
                        // Move only when a second estimate agrees: one
                        // stray peak must not throw away a working filter.
                        let confirmed = self
                            .candidate
                            .is_some_and(|lag| lag.abs_diff(estimate.lag) <= SHIFT);
                        if !confirmed {
                            self.candidate = Some(estimate.lag);
                            return;
                        }
                        self.filter.reset();
                        self.state = State::Cancelling { delay };
                        self.lag = estimate.lag;
                        self.stats.delay_changes += 1;
                    }
                    State::Cancelling { .. } => {}
                }
                self.candidate = None;
                self.rechecking = false;
                self.since_check = 0;
            }
            Outcome::NoEcho => {
                // Keep a filter that works (it guards itself); with none
                // yet, keep listening.
                self.stats.no_echo += 1;
                self.candidate = None;
                self.rechecking = false;
                self.since_check = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests;
