//! Bulk delay of the call's echo in the microphone: GCC-PHAT accumulated
//! over seconds in which the call is playing, searched over a bounded lag
//! range (the microphone later than the call, never earlier).

use super::fft::{Complex, Fft};

/// Samples per analysed frame of microphone audio (about 1 s at 16 kHz).
pub const FRAME: usize = 16_384;
/// Largest lag searched, in samples: 800 ms at 16 kHz. Measured meetings
/// were 8 to 38 ms, and 382 ms in one with a high-latency output.
pub const MAX_LAG: usize = 12_800;
const FFT_SIZE: usize = 65_536;
/// A frame counts only when the call plays in it: RMS above about -45 dBFS.
const ACTIVE_RMS: f32 = 0.0056;
/// Active frames needed before a decision, and the most kept before the
/// accumulation starts over without one.
const MIN_FRAMES: usize = 6;
const MAX_FRAMES: usize = 20;
/// Peak over mean absolute correlation in the lag range. Unrelated signals
/// stay near 5; an echo 20 dB down over six seconds is well above 20.
pub const SALIENT: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// Samples by which the echo in the microphone follows the call.
    pub lag: usize,
    pub salience: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Still gathering call-active frames.
    Pending,
    /// A clear peak.
    Found(Estimate),
    /// Enough call audio without a clear peak: no echo to cancel (the
    /// person is on headphones, or the speakers are off).
    NoEcho,
}

pub struct DelayEstimator {
    fft: Fft,
    /// Reference history: the last `MAX_LAG + FRAME` samples.
    reference: Vec<f32>,
    microphone: Vec<f32>,
    accumulated: Vec<Complex>,
    frames: usize,
    /// False after `idle`: the microphone frame in progress is stale.
    listening: bool,
    scratch_mic: Vec<Complex>,
    scratch_ref: Vec<Complex>,
}

impl Default for DelayEstimator {
    fn default() -> Self {
        Self::new()
    }
}

impl DelayEstimator {
    pub fn new() -> Self {
        Self {
            fft: Fft::new(FFT_SIZE),
            reference: vec![0.0; MAX_LAG + FRAME],
            microphone: Vec::with_capacity(FRAME),
            accumulated: vec![Complex::ZERO; FFT_SIZE],
            frames: 0,
            listening: true,
            scratch_mic: Vec::new(),
            scratch_ref: Vec::new(),
        }
    }

    /// Keeps the reference history current without analysing anything,
    /// between checks.
    pub fn idle(&mut self, reference: &[f32]) {
        self.listening = false;
        let take = reference.len().min(self.reference.len());
        self.reference.drain(..take);
        self.reference
            .extend_from_slice(&reference[reference.len() - take..]);
    }

    /// Starts a fresh accumulation; the reference history is kept.
    pub fn restart(&mut self) {
        self.accumulated.fill(Complex::ZERO);
        self.frames = 0;
        self.microphone.clear();
    }

    /// Feeds time-aligned microphone and call samples (same length). Returns
    /// a decision once one is reached; the accumulation then starts over.
    pub fn push(&mut self, microphone: &[f32], reference: &[f32]) -> Outcome {
        debug_assert_eq!(microphone.len(), reference.len());
        if !self.listening {
            self.listening = true;
            self.microphone.clear();
        }
        let mut outcome = Outcome::Pending;
        let mut offset = 0;
        while offset < microphone.len() {
            let take = (FRAME - self.microphone.len()).min(microphone.len() - offset);
            self.microphone
                .extend_from_slice(&microphone[offset..offset + take]);
            self.reference.drain(..take);
            self.reference
                .extend_from_slice(&reference[offset..offset + take]);
            offset += take;
            if self.microphone.len() == FRAME {
                if let Some(decided) = self.frame() {
                    outcome = decided;
                }
                self.microphone.clear();
            }
        }
        outcome
    }

    fn frame(&mut self) -> Option<Outcome> {
        let recent = &self.reference[MAX_LAG..];
        let rms = (recent.iter().map(|x| x * x).sum::<f32>() / FRAME as f32).sqrt();
        if !rms.is_finite() || rms < ACTIVE_RMS {
            return None;
        }
        // Cross-correlation of the microphone frame against the reference
        // window that starts MAX_LAG earlier: the echo lag `l` appears at
        // index MAX_LAG - l of the circular correlation of ref with mic.
        self.fft
            .forward_real(&self.microphone, &mut self.scratch_mic);
        self.fft
            .forward_real(&self.reference, &mut self.scratch_ref);
        for (sum, (m, r)) in self
            .accumulated
            .iter_mut()
            .zip(self.scratch_mic.iter().zip(&self.scratch_ref))
        {
            let cross = r.times(m.conj());
            let magnitude = cross.norm_sqr().sqrt();
            if magnitude > 1e-12 {
                *sum = sum.plus(cross.scale(1.0 / magnitude));
            }
        }
        self.frames += 1;
        if self.frames < MIN_FRAMES {
            return None;
        }
        let estimate = self.peak();
        if estimate.salience >= SALIENT {
            self.restart();
            return Some(Outcome::Found(estimate));
        }
        if self.frames >= MAX_FRAMES {
            self.restart();
            return Some(Outcome::NoEcho);
        }
        None
    }

    fn peak(&mut self) -> Estimate {
        let mut correlation = self.accumulated.clone();
        self.fft.inverse(&mut correlation);
        // corr[k] = sum_n ref[n + k] * mic[n]; the echo at lag l lines up
        // ref[n + MAX_LAG - l] with mic[n], so k = MAX_LAG - l.
        let mut best = (0, 0.0f32);
        let mut total = 0.0f32;
        for lag in 0..=MAX_LAG {
            let value = correlation[MAX_LAG - lag].re.abs();
            total += value;
            if value > best.1 {
                best = (lag, value);
            }
        }
        let mean = total / (MAX_LAG + 1) as f32;
        Estimate {
            lag: best.0,
            salience: if mean > 0.0 { best.1 / mean } else { 0.0 },
        }
    }
}
