//! Residual echo suppression after the adaptive filter: a per-band gain
//! from the filter's echo estimate against what it left behind, as in the
//! Speex and WebRTC post-filters.
//!
//! On real speakers the linear filter removes only about 10 dB of the call,
//! and what is left is quiet but still transcribed. This stage looks at the
//! cancelled microphone and the echo estimate in short overlapping frames
//! (32 ms, half overlapped, square-root Hann windows on both sides, so with
//! unit gains the output is the input delayed by one block):
//!
//! 1. Per band, it learns how much of the echo estimate's power is left in
//!    the output while the call plays: quickly downwards, slowly upwards, so
//!    the person speaking over the call barely moves it.
//! 2. That ratio times the echo estimate (held over a short decay for the
//!    room's tail) is the residual echo it expects in each bin.
//! 3. Each bin keeps the share of its power that is not expected residual,
//!    down to a floor, with a quick attack and a slower release.
//!
//! Where the filter has no echo estimate (no call, no delay found yet) the
//! gains are 1 and the signal passes unchanged, one block later.

use super::fft::{Complex, Fft};
use super::filter::BLOCK;

const SIZE: usize = 2 * BLOCK;
const BINS: usize = BLOCK + 1;
/// Bands the residual ratio is learned in (bins per band grow with
/// frequency).
const BANDS: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Over-subtraction: how many times the expected residual to remove.
    pub over: f32,
    /// Lowest gain per bin, as a power ratio.
    pub floor: f32,
    /// Per-block decay of the held echo estimate (room tail).
    pub tail: f32,
    /// Smoothing of the residual ratio when it falls and when it rises.
    pub ratio_down: f32,
    pub ratio_up: f32,
    /// Gain smoothing when it rises again (release); falls are immediate.
    pub release: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            over: 16.0,
            floor: 0.0001,
            tail: 0.7,
            ratio_down: 0.2,
            ratio_up: 0.01,
            release: 0.5,
        }
    }
}

pub struct Suppressor {
    params: Params,
    fft: Fft,
    window: [f32; SIZE],
    /// The last two blocks of cancelled microphone and echo estimate.
    frame: [f32; SIZE],
    echo_frame: [f32; SIZE],
    /// Second half of the last synthesis frame, to add to the next.
    tail: [f32; BLOCK],
    /// Echo estimate power per bin, held over the room's tail.
    held: [f32; BINS],
    /// Smoothed output power per bin.
    smooth: [f32; BINS],
    /// Residual-to-echo power ratio per band.
    ratio: [f32; BANDS],
    gain: [f32; BINS],
    band_of: [usize; BINS],
    /// Blocks in which the echo estimate was active (ratio learned).
    pub active: u64,
}

impl Suppressor {
    pub fn new(params: Params) -> Self {
        let mut window = [0.0; SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = (std::f32::consts::PI * i as f32 / SIZE as f32).sin();
        }
        // Bands about evenly spaced on a log scale above 250 Hz.
        let mut band_of = [0usize; BINS];
        let low = 8.0f32; // bin 8 = 250 Hz
        for (k, b) in band_of.iter_mut().enumerate() {
            *b = if (k as f32) < low {
                0
            } else {
                let t = (k as f32 / low).ln() / ((BINS - 1) as f32 / low).ln();
                (1 + (t * (BANDS - 2) as f32).round() as usize).min(BANDS - 1)
            };
        }
        Self {
            params,
            fft: Fft::new(SIZE),
            window,
            frame: [0.0; SIZE],
            echo_frame: [0.0; SIZE],
            tail: [0.0; BLOCK],
            held: [0.0; BINS],
            smooth: [0.0; BINS],
            ratio: [0.1; BANDS],
            gain: [1.0; BINS],
            band_of,
            active: 0,
        }
    }

    fn spectrum(&self, frame: &[f32; SIZE]) -> Vec<Complex> {
        let mut data: Vec<Complex> = frame
            .iter()
            .zip(&self.window)
            .map(|(x, w)| Complex::new(x * w, 0.0))
            .collect();
        self.fft.forward(&mut data);
        data
    }

    /// One block of cancelled microphone and its echo estimate (zeros when
    /// there is none). Appends the block before it, suppressed.
    pub fn process(&mut self, cancelled: &[f32; BLOCK], echo: &[f32; BLOCK], out: &mut Vec<f32>) {
        self.frame.copy_within(BLOCK.., 0);
        self.frame[BLOCK..].copy_from_slice(cancelled);
        self.echo_frame.copy_within(BLOCK.., 0);
        self.echo_frame[BLOCK..].copy_from_slice(echo);

        let mut e = self.spectrum(&self.frame);
        let p = self.params;
        let echo_active = self.echo_frame.iter().any(|&v| v != 0.0);
        if echo_active {
            self.active += 1;
            let y = self.spectrum(&self.echo_frame);
            let mut band_e = [0.0f32; BANDS];
            let mut band_y = [0.0f32; BANDS];
            for (k, (ek, yk)) in e.iter().zip(&y).take(BINS).enumerate() {
                let pe = ek.norm_sqr();
                let py = yk.norm_sqr();
                self.held[k] = py.max(p.tail * self.held[k]);
                self.smooth[k] = 0.5 * self.smooth[k] + 0.5 * pe;
                band_e[self.band_of[k]] += pe;
                band_y[self.band_of[k]] += self.held[k];
            }
            for b in 0..BANDS {
                if band_y[b] <= 1e-12 {
                    continue;
                }
                let r = (band_e[b] / band_y[b]).clamp(1e-4, 4.0);
                let a = if r < self.ratio[b] {
                    p.ratio_down
                } else {
                    p.ratio_up
                };
                self.ratio[b] += a * (r - self.ratio[b]);
            }
            for (k, ek) in e.iter().take(BINS).enumerate() {
                let residual = p.over * self.ratio[self.band_of[k]] * self.held[k];
                let power = self.smooth[k].max(ek.norm_sqr()) + 1e-12;
                let target = (1.0 - residual / power).max(p.floor);
                self.gain[k] = if target < self.gain[k] {
                    target
                } else {
                    self.gain[k] + p.release * (target - self.gain[k])
                };
            }
        } else {
            for (k, ek) in e.iter().take(BINS).enumerate() {
                self.held[k] *= p.tail;
                self.smooth[k] = 0.5 * self.smooth[k] + 0.5 * ek.norm_sqr();
                self.gain[k] = self.gain[k] + p.release * (1.0 - self.gain[k]);
            }
        }
        for (k, ek) in e.iter_mut().enumerate() {
            let bin = if k < BINS { k } else { SIZE - k };
            // Power gain to amplitude.
            *ek = ek.scale(self.gain[bin].sqrt());
        }
        self.fft.inverse(&mut e);
        for i in 0..BLOCK {
            out.push(self.tail[i] + e[i].re * self.window[i]);
            self.tail[i] = e[BLOCK + i].re * self.window[BLOCK + i];
        }
    }

    /// Lowest gain over bins in the last block, for tests.
    pub fn min_gain(&self) -> f32 {
        self.gain.iter().copied().fold(1.0, f32::min)
    }

    /// The signal still held (one block), for the end of the audio.
    pub fn drain(&mut self, out: &mut Vec<f32>) {
        let zeros = [0.0; BLOCK];
        self.process(&zeros, &zeros, out);
        self.frame = [0.0; SIZE];
        self.echo_frame = [0.0; SIZE];
        self.tail = [0.0; BLOCK];
    }
}
