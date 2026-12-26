//! When a screen is read: once it has settled, on Mark, and on Ask. Pure: the
//! reader to come passes a small greyscale sample every five seconds.

/// How often the reader takes a sample.
pub(crate) const SAMPLE_EVERY_MS: u64 = 5_000;
pub(crate) const COLUMNS: usize = 64;
pub(crate) const ROWS: usize = 36;
const CELLS: usize = COLUMNS * ROWS;
/// A cell changed if its brightness did by more than this, out of 255, and a
/// screen changed if more than one cell in a hundred did. Chosen, not
/// measured: the reader checks them against real shared windows.
const STEP: u8 = 16;
const CHANGED_CELLS: usize = CELLS / 100;

/// The brightness of each cell of a coarse grid over the window. Too coarse
/// to read anything from, and never kept with the meeting, sent or logged.
#[derive(Clone)]
pub(crate) struct Sample(pub [u8; CELLS]);

impl Sample {
    pub(crate) fn agrees(&self, other: &Self) -> bool {
        let cells = self.0.iter().zip(&other.0);
        cells.filter(|(a, b)| a.abs_diff(**b) > STEP).count() <= CHANGED_CELLS
    }
}

/// What the reader remembers between samples.
#[derive(Default)]
pub(crate) struct Settle {
    previous: Option<Sample>,
    kept: Option<(u64, Sample)>,
    /// The last screen that was read and not kept, so that a screen with too
    /// few words is not read again every five seconds.
    passed: Option<Sample>,
    asked: bool,
}

impl Settle {
    /// The person marked a line or is asking a question: what is on screen is
    /// read without waiting for it to settle.
    pub(crate) fn ask(&mut self) {
        self.asked = true;
    }

    /// Whether to read the screen that `sample` was taken from, now.
    pub(crate) fn look(&mut self, at_ms: u64, sample: &Sample) -> bool {
        let steady = self.previous.as_ref().is_some_and(|p| p.agrees(sample));
        self.previous = Some(sample.clone());
        let kept = self.kept.as_ref();
        if kept.is_some_and(|(last, _)| at_ms < last.saturating_add(super::SPACING_MS)) {
            return false;
        }
        let known = kept.is_some_and(|(_, kept)| kept.agrees(sample))
            || self.passed.as_ref().is_some_and(|p| p.agrees(sample));
        let read = !known && (steady || self.asked);
        if known || read {
            self.asked = false;
        }
        read
    }

    /// What became of the screen that was read.
    pub(crate) fn read(&mut self, at_ms: u64, sample: Sample, kept: bool) {
        if kept {
            self.kept = Some((at_ms, sample));
            self.passed = None;
        } else {
            self.passed = Some(sample);
        }
    }
}
