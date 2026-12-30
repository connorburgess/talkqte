//! When a screen is read: once it has settled. Pure: `screen_reader` passes a
//! small greyscale sample every five seconds. Mark and Ask read nothing, since
//! the line before **Send** has already said how many screens go.

/// How often the reader takes a sample.
pub(crate) const SAMPLE_EVERY_MS: u64 = 5_000;
pub(crate) const COLUMNS: usize = 64;
pub(crate) const ROWS: usize = 36;
const CELLS: usize = COLUMNS * ROWS;
/// A cell changed if its brightness did by more than this, out of 255, and a
/// screen changed if more than one cell in a hundred did. Chosen, not
/// measured: only real shared windows can show whether they are right.
const STEP: u8 = 16;
const CHANGED_CELLS: usize = CELLS / 100;
/// `resembles` compares blocks of so many cells a side.
const BLOCK: usize = 4;
const BLOCKS: usize = CELLS / (BLOCK * BLOCK);

/// The brightness of each cell of a coarse grid over the window. Too coarse
/// to read anything from, and never kept with the meeting, sent or logged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sample(pub [u8; CELLS]);

impl Sample {
    pub(crate) fn agrees(&self, other: &Self) -> bool {
        let cells = self.0.iter().zip(&other.0);
        cells.filter(|(a, b)| a.abs_diff(**b) > STEP).count() <= CHANGED_CELLS
    }

    /// Whether both show the same page, one made small by macOS and one here.
    /// Fine print comes out differently in the two, so this compares larger
    /// blocks and allows for one in twenty to differ.
    pub(crate) fn resembles(&self, other: &Self) -> bool {
        let (one, two) = (self.blocks(), other.blocks());
        let differ = one.iter().zip(&two).filter(|(a, b)| a.abs_diff(**b) > 24);
        differ.count() <= BLOCKS / 20
    }

    fn blocks(&self) -> [u32; BLOCKS] {
        let mut sums = [0; BLOCKS];
        for (at, cell) in self.0.iter().enumerate() {
            let (row, column) = (at / COLUMNS / BLOCK, at % COLUMNS / BLOCK);
            sums[row * (COLUMNS / BLOCK) + column] += u32::from(*cell);
        }
        sums.map(|sum| sum / (BLOCK * BLOCK) as u32)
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
}

impl Settle {
    /// The window is another one, or was out of sight: the next sample is the
    /// first again.
    pub(crate) fn unsettle(&mut self) {
        self.previous = None;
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
        steady && !known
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
