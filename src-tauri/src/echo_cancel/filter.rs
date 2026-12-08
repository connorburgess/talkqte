//! The adaptive echo filter: a partitioned-block frequency-domain NLMS (the
//! multidelay filter, overlap-save with a constrained gradient), after the
//! design of Valin's MDF ("On adjusting the learning rate in frequency
//! domain echo cancellation with double-talk", IEEE TASLP 2007).
//!
//! - Two copies of the taps. The background adapts; the foreground makes
//!   the output and takes the background's taps only when they cancel
//!   better, and gives them back when the background has wandered off.
//! - The step size follows the share of the error that is residual echo
//!   (estimated from how error and echo-estimate spectra move together), so
//!   learning slows by itself while the person speaks over the call: their
//!   voice is error the filter cannot explain.
//! - A block is passed through unchanged when the call is silent, and
//!   whenever cancelling would make it louder.
//!
//! Signals are scaled to 16-bit units inside, so the constants match the
//! published ones.

use super::fft::{Complex, Fft};
use std::collections::VecDeque;

/// Samples per block: 16 ms at 16 kHz.
pub const BLOCK: usize = 256;
const SIZE: usize = 2 * BLOCK;
const BINS: usize = BLOCK + 1;
const SCALE: f32 = 32_768.0;
/// Pre-emphasis: flattens speech's spectrum so the filter learns faster. Its
/// inverse is applied to the output, so it changes nothing by itself.
const EMPHASIS: f32 = 0.9;
/// A far end quieter than this (mean square over the filter span, in 16-bit
/// units, about -60 dBFS) gives nothing to cancel.
const FAR_FLOOR: f32 = 1.0;
const MIN_LEAK: f32 = 0.005;
const VAR1_UPDATE: f32 = 0.5;
const VAR2_UPDATE: f32 = 0.25;
const VAR_BACKTRACK: f32 = 4.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Blocks whose output came from the filter.
    pub cancelled: u64,
    /// Blocks passed through because cancelling would have made them louder.
    pub guarded: u64,
    /// Blocks passed through because the call was silent.
    pub silent: u64,
    /// Times the foreground took the background's taps.
    pub copies: u64,
    /// Times the background was put back to the foreground's taps.
    pub backtracks: u64,
    /// Times the filter was cleared after its numbers went out of range.
    pub resets: u64,
}

pub struct Filter {
    partitions: usize,
    fft: Fft,
    /// Spectra of the last `partitions` reference frames, newest first.
    spectra: VecDeque<Vec<Complex>>,
    /// Mean square of each of those reference blocks.
    far: VecDeque<f32>,
    background: Vec<Vec<Complex>>,
    foreground: Vec<Vec<Complex>>,
    /// Smoothed reference power per bin.
    power: Vec<f32>,
    /// Smoothed error and echo-estimate power per bin, for the leak.
    smooth_error: Vec<f32>,
    smooth_echo: Vec<f32>,
    pey: f32,
    pyy: f32,
    leak: f32,
    adapted: bool,
    sum_adapt: f32,
    davg1: f32,
    davg2: f32,
    dvar1: f32,
    dvar2: f32,
    /// Last microphone sample before emphasis, for the next block's.
    last_mic: f32,
    /// Last output sample, for de-emphasis.
    last_out: f32,
    /// This block's echo estimate as captured (de-emphasised, unscaled);
    /// zeros when the filter did not run. The residual suppressor reads it.
    echo: [f32; BLOCK],
    /// Last echo-estimate sample, for its de-emphasis.
    last_echo: f32,
    used_filter: bool,
    pub counts: Counts,
}

impl Filter {
    pub fn new(partitions: usize) -> Self {
        let zero = vec![vec![Complex::ZERO; SIZE]; partitions];
        Self {
            partitions,
            fft: Fft::new(SIZE),
            spectra: VecDeque::with_capacity(partitions + 1),
            far: VecDeque::with_capacity(partitions + 1),
            background: zero.clone(),
            foreground: zero,
            power: vec![0.0; BINS],
            smooth_error: vec![0.0; BINS],
            smooth_echo: vec![0.0; BINS],
            pey: 1.0,
            pyy: 1.0,
            leak: 0.0,
            adapted: false,
            sum_adapt: 0.0,
            davg1: 0.0,
            davg2: 0.0,
            dvar1: 0.0,
            dvar2: 0.0,
            last_mic: 0.0,
            last_out: 0.0,
            echo: [0.0; BLOCK],
            last_echo: 0.0,
            used_filter: false,
            counts: Counts::default(),
        }
    }

    /// Forgets everything learned, for a new bulk delay.
    pub fn reset(&mut self) {
        let counts = self.counts;
        let last_out = if self.last_out.is_finite() {
            self.last_out
        } else {
            0.0
        };
        let used = self.used_filter;
        *self = Self::new(self.partitions);
        self.counts = counts;
        self.last_out = last_out;
        self.used_filter = used;
    }

    /// Forgets only the reference history, after a gap in the audio: the
    /// taps still describe the room.
    pub fn gap(&mut self) {
        self.spectra.clear();
        self.far.clear();
        self.last_mic = 0.0;
        self.last_out = 0.0;
        self.last_echo = 0.0;
        self.used_filter = false;
    }

    /// The echo estimate of the last block, as captured; zeros where the
    /// filter did not run.
    pub fn echo(&self) -> &[f32; BLOCK] {
        &self.echo
    }

    fn set_echo(&mut self, echo: Option<&[f32; BLOCK]>, n: usize) {
        match echo {
            None => {
                self.echo = [0.0; BLOCK];
                self.last_echo = 0.0;
            }
            Some(estimate) => {
                let mut last = self.last_echo * SCALE;
                self.echo = [0.0; BLOCK];
                for (slot, &value) in self.echo.iter_mut().zip(estimate).take(n) {
                    last = value + EMPHASIS * last;
                    *slot = last / SCALE;
                }
                self.last_echo = if n > 0 { self.echo[n - 1] } else { 0.0 };
            }
        }
    }

    fn forward(&self, real: &[f32]) -> Vec<Complex> {
        let mut out = Vec::with_capacity(SIZE);
        self.fft.forward_real(real, &mut out);
        let scale = 1.0 / SIZE as f32;
        for value in &mut out {
            *value = value.scale(scale);
        }
        out
    }

    /// The last `BLOCK` samples of the inverse transform of `spectrum`.
    fn response(&self, mut spectrum: Vec<Complex>) -> [f32; BLOCK] {
        self.fft.inverse(&mut spectrum);
        let mut out = [0.0f32; BLOCK];
        for (i, value) in out.iter_mut().enumerate() {
            *value = spectrum[BLOCK + i].re * SIZE as f32;
        }
        out
    }

    fn estimate(&self, taps: &[Vec<Complex>]) -> [f32; BLOCK] {
        let mut sum = vec![Complex::ZERO; SIZE];
        for (w, x) in taps.iter().zip(&self.spectra) {
            for ((s, w), x) in sum.iter_mut().zip(w).zip(x) {
                *s = s.plus(w.times(*x));
            }
        }
        self.response(sum)
    }

    /// One block. `microphone` has `BLOCK` samples (fewer for a final partial
    /// block, which is never learned from); `reference` has the `2 * BLOCK`
    /// samples of the call ending where the delayed echo of this block ends.
    pub fn process(&mut self, microphone: &[f32], reference: &[f32], out: &mut Vec<f32>) {
        debug_assert!(microphone.len() <= BLOCK);
        debug_assert_eq!(reference.len(), SIZE);
        let n = microphone.len();
        let learn = n == BLOCK;

        // Emphasised reference frame, from the raw samples alone.
        let mut x = [0.0f32; SIZE];
        let mut previous = reference[0] * SCALE;
        for (slot, &r) in x.iter_mut().zip(reference) {
            let s = r * SCALE;
            *slot = s - EMPHASIS * previous;
            previous = s;
        }
        let spectrum = self.forward(&x);
        let block_far = x[BLOCK..].iter().map(|v| v * v).sum::<f32>() / BLOCK as f32;
        self.spectra.push_front(spectrum);
        self.spectra.truncate(self.partitions);
        self.far.push_front(block_far);
        self.far.truncate(self.partitions);
        let far = self.far.iter().sum::<f32>() / self.partitions as f32;

        // Emphasised microphone block.
        let mut d = [0.0f32; BLOCK];
        let mut prev = self.last_mic;
        for (i, &m) in microphone.iter().enumerate() {
            let s = m * SCALE;
            d[i] = s - EMPHASIS * prev;
            prev = s;
        }
        self.last_mic = prev;

        if far < FAR_FLOOR || self.spectra.len() < self.partitions {
            // Nothing playing: the microphone exactly as captured.
            self.counts.silent += 1;
            self.set_echo(None, n);
            self.emit(microphone, None, out);
            return;
        }

        let foreground = self.estimate(&self.foreground);
        let background = self.estimate(&self.background);
        let mut fore_error = [0.0f32; BLOCK];
        let mut back_error = [0.0f32; BLOCK];
        for i in 0..n {
            fore_error[i] = d[i] - foreground[i];
            back_error[i] = d[i] - background[i];
        }
        let sff = energy(&fore_error[..n]);
        let mut see = energy(&back_error[..n]);
        let sdd = energy(&d[..n]);
        let syy = energy(&background[..n]);
        let sxx = block_far * BLOCK as f32;
        if !(sff.is_finite() && see.is_finite() && syy.is_finite())
            || sff > BLOCK as f32 * 1e9
            || syy > BLOCK as f32 * 1e9
        {
            self.counts.resets += 1;
            self.reset();
            self.set_echo(None, n);
            self.emit(microphone, None, out);
            return;
        }

        let mut update = false;
        if learn {
            // Foreground and background: copy when the background is
            // clearly better, back off when it is clearly worse.
            let dbf = 10.0
                + foreground
                    .iter()
                    .zip(&background)
                    .map(|(f, b)| (f - b) * (f - b))
                    .sum::<f32>();
            let diff = sff - see;
            self.davg1 = 0.6 * self.davg1 + 0.4 * diff;
            self.davg2 = 0.85 * self.davg2 + 0.15 * diff;
            self.dvar1 = 0.36 * self.dvar1 + 0.16 * sff * dbf;
            self.dvar2 = 0.7225 * self.dvar2 + 0.0225 * sff * dbf;
            update = diff * diff.abs() > sff * dbf
                || self.davg1 * self.davg1.abs() > VAR1_UPDATE * self.dvar1
                || self.davg2 * self.davg2.abs() > VAR2_UPDATE * self.dvar2;
            if update {
                self.foreground.clone_from(&self.background);
                self.counts.copies += 1;
                self.davg1 = 0.0;
                self.davg2 = 0.0;
                self.dvar1 = 0.0;
                self.dvar2 = 0.0;
            } else if -diff * diff.abs() > VAR_BACKTRACK * sff * dbf
                || -self.davg1 * self.davg1.abs() > VAR_BACKTRACK * self.dvar1
                || -self.davg2 * self.davg2.abs() > VAR_BACKTRACK * self.dvar2
            {
                self.background.clone_from(&self.foreground);
                back_error = fore_error;
                see = sff;
                self.counts.backtracks += 1;
                self.davg1 = 0.0;
                self.davg2 = 0.0;
                self.dvar1 = 0.0;
                self.dvar2 = 0.0;
            }
            let echo = if update { &background } else { &foreground };
            self.adapt(&back_error, echo, see, syy, sxx);
        }

        // Taps just copied make this block's output too.
        let (error, error_energy) = if update {
            (back_error, see)
        } else {
            (fore_error, sff)
        };
        let echo = if update { background } else { foreground };
        self.set_echo(Some(&echo), n);
        if error_energy > sdd {
            // Cancelling would add energy: the filter is wrong for this
            // block. Pass the microphone through.
            self.counts.guarded += 1;
            self.emit(microphone, None, out);
        } else {
            self.counts.cancelled += 1;
            let mut cancelled = [0.0f32; BLOCK];
            let mut last = self.last_out * SCALE;
            for i in 0..n {
                last = error[i] + EMPHASIS * last;
                cancelled[i] = last / SCALE;
            }
            self.emit(microphone, Some(&cancelled[..n]), out);
        }
    }

    /// Writes the block, fading over it when switching between the
    /// microphone as captured and the cancelled signal.
    fn emit(&mut self, microphone: &[f32], cancelled: Option<&[f32]>, out: &mut Vec<f32>) {
        let n = microphone.len();
        match (cancelled, self.used_filter) {
            (Some(cancelled), true) => out.extend_from_slice(cancelled),
            (None, false) => out.extend_from_slice(microphone),
            (Some(cancelled), false) => {
                for i in 0..n {
                    let t = (i + 1) as f32 / n as f32;
                    out.push(microphone[i] * (1.0 - t) + cancelled[i] * t);
                }
            }
            (None, true) => {
                // No cancelled signal to fade from: the switch back happens
                // where cancelling stopped helping, so take the microphone.
                out.extend_from_slice(microphone);
            }
        }
        self.used_filter = cancelled.is_some();
        if let Some(last) = out.last() {
            self.last_out = if last.is_finite() { *last } else { 0.0 };
        }
    }

    fn adapt(&mut self, error: &[f32; BLOCK], echo: &[f32; BLOCK], see: f32, syy: f32, sxx: f32) {
        let mut padded = [0.0f32; SIZE];
        padded[BLOCK..].copy_from_slice(error);
        let e = self.forward(&padded);
        padded[BLOCK..].copy_from_slice(echo);
        let y = self.forward(&padded);
        let sey: f32 = error.iter().zip(echo).map(|(a, b)| a * b).sum();
        let x = &self.spectra[0];

        let ss = 0.35 / self.partitions as f32;
        let spec_average = BLOCK as f32 / super::RATE as f32;
        let beta0 = 2.0 * spec_average;
        let beta_max = 0.5 * spec_average;
        let (mut pey, mut pyy) = (0.0f32, 0.0f32);
        let mut rf = [0.0f32; BINS];
        let mut yf = [0.0f32; BINS];
        for j in 0..BINS {
            rf[j] = e[j].norm_sqr();
            yf[j] = y[j].norm_sqr();
            self.power[j] = (1.0 - ss) * self.power[j] + 1.0 + ss * x[j].norm_sqr();
            let eh = rf[j] - self.smooth_error[j];
            let yh = yf[j] - self.smooth_echo[j];
            pey += eh * yh;
            pyy += yh * yh;
            self.smooth_error[j] =
                (1.0 - spec_average) * self.smooth_error[j] + spec_average * rf[j];
            self.smooth_echo[j] = (1.0 - spec_average) * self.smooth_echo[j] + spec_average * yf[j];
        }
        let pyy = pyy.sqrt().max(1e-9);
        let pey = pey / pyy;
        let see = see.max(1.0);
        let alpha = (beta0 * syy).min(beta_max * see) / see;
        self.pey = (1.0 - alpha) * self.pey + alpha * pey;
        self.pyy = ((1.0 - alpha) * self.pyy + alpha * pyy).max(1.0);
        self.pey = self.pey.clamp(MIN_LEAK * self.pyy, self.pyy);
        self.leak = self.pey / self.pyy;

        let mut rer = (0.0001 * sxx + 3.0 * self.leak * syy) / see;
        let floor = sey * sey / (1.0 + see * syy);
        if rer < floor {
            rer = floor;
        }
        rer = rer.min(0.5);
        if !self.adapted && self.sum_adapt > self.partitions as f32 && self.leak > 0.03 {
            self.adapted = true;
        }

        let mut rate = [0.0f32; BINS];
        if self.adapted {
            for j in 0..BINS {
                let e = rf[j] + 1.0;
                let r = (self.leak * yf[j]).min(0.5 * e);
                let r = 0.7 * r + 0.3 * rer * e;
                rate[j] = r / (e * (self.power[j] + 10.0));
            }
        } else {
            let mut adapt_rate = 0.0;
            if sxx > SIZE as f32 * 1_000.0 {
                adapt_rate = (0.25 * sxx).min(0.25 * see) / see;
            }
            for (rate, power) in rate.iter_mut().zip(&self.power) {
                *rate = adapt_rate / (power + 10.0);
            }
            self.sum_adapt += adapt_rate;
        }

        // Proportionate share of the step per partition.
        let mut share: Vec<f32> = self
            .background
            .iter()
            .map(|w| (1.0 + w[..BINS].iter().map(|c| c.norm_sqr()).sum::<f32>()).sqrt())
            .collect();
        let most = share.iter().copied().fold(0.0, f32::max);
        for s in &mut share {
            *s += 0.1 * most;
        }
        let total: f32 = share.iter().sum();
        for s in &mut share {
            *s = 0.99 * *s / total;
        }

        for (p, share) in share.iter().enumerate() {
            let x = &self.spectra[p];
            let mut gradient = vec![Complex::ZERO; SIZE];
            for k in 0..SIZE {
                let bin = if k < BINS { k } else { SIZE - k };
                gradient[k] = x[k].conj().times(e[k]).scale(rate[bin] * share);
            }
            // Keep the taps causal and BLOCK long (overlap-save constraint).
            self.fft.inverse(&mut gradient);
            gradient[BLOCK..].fill(Complex::ZERO);
            for g in gradient.iter_mut() {
                g.im = 0.0;
            }
            self.fft.forward(&mut gradient);
            for (w, g) in self.background[p].iter_mut().zip(&gradient) {
                *w = w.plus(*g);
            }
        }
    }
}

fn energy(samples: &[f32]) -> f32 {
    samples.iter().map(|x| x * x).sum()
}
