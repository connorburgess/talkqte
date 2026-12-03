//! Pure paired decoded-frame transport; intentionally not wired into the app.
//!
//! One frame coordinate addresses both lanes. Frame zero is the decoder's zero:
//! no priming inference, correlation, resampling or manifest-duration truncation.
//! The planner supplies source selection, metadata lead order and an exclusive
//! local turn end. A lead EOF ends this part, preserving current playback policy;
//! a known nonlead EOF contributes zero. Part rollover/gap policy stays outside.
//!
//! Ownership: construct/drop on a control thread. Two fixed-capacity buffers are
//! allocated once. All later methods retain their storage. `pull` uses only
//! bounded loops, copies and arithmetic: no allocation/free, locks, atomics,
//! callbacks, timers or I/O. The exclusive `&mut self` owner must serialize calls;
//! this is not a concurrent queue or an output-device callback implementation.
#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicU64, Ordering};

pub const SAMPLE_RATE: u64 = 16_000;
pub const QUEUE_FRAMES: usize = 3_200;
pub const MAX_PULL_FRAMES: usize = 1_024;
/// Same maximum part count as the current history store; planner work is bounded.
pub const MAX_PARTS: usize = 100;
pub const QUEUE_SAMPLE_BYTES: usize = 2 * QUEUE_FRAMES * std::mem::size_of::<f32>();
pub type Pair = [f32; 2];
pub type PullBuffer = [Pair; MAX_PULL_FRAMES];

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

fn claim_owner(counter: &AtomicU64) -> Result<u64, Error> {
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
            next.checked_add(1)
        })
        .map_err(|_| Error::OwnerExhausted)
}

/// Process-local identity only, not a bridge authorization or persistent ID.
/// A different core instance never accepts this token even if part/epoch match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    owner: u64,
    epoch: u64,
    part: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Microphone,
    Call,
}
impl Track {
    fn index(self) -> usize {
        match self {
            Self::Microphone => 0,
            Self::Call => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Microphone,
    Call,
    Both,
}
impl Selection {
    fn contains(self, track: Track) -> bool {
        matches!(self, Self::Both)
            || matches!(
                (self, track),
                (Self::Microphone, Track::Microphone) | (Self::Call, Track::Call)
            )
    }
}

/// Sources must already be filtered to tracks present in this part. Both with
/// only a call file is planned as Selection::Call; the core opens no files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    pub part: u32,
    pub frame: u64,
    pub selected: Selection,
    pub lead: Track,
    pub turn_end: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Buffering,
    Playing,
    Ended,
    Cancelled,
    Failed,
    Exhausted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Turn,
    LeadEof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    OwnerExhausted,
    EpochExhausted,
    Stale,
    Inactive,
    InvalidLead,
    TrackNotSelected,
    InvalidSpan,
    Full,
    Overflow,
    NonFinite,
    PullTooLarge,
    InvalidParts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub frames: usize,
    pub position: u64,
    pub phase: Phase,
    pub end: Option<End>,
}

struct Lane {
    samples: Box<[f32; QUEUE_FRAMES]>,
    head: usize,
    len: usize,
    next: u64,
    eof: Option<u64>,
}
impl Lane {
    fn new() -> Self {
        Self {
            samples: Box::new([0.0; QUEUE_FRAMES]),
            head: 0,
            len: 0,
            next: 0,
            eof: None,
        }
    }
    fn reset(&mut self, frame: u64) {
        self.head = 0;
        self.len = 0;
        self.next = frame;
        self.eof = None;
    }
    fn append(&mut self, samples: &[f32], next: u64) {
        let tail = (self.head + self.len) % QUEUE_FRAMES;
        let first = (QUEUE_FRAMES - tail).min(samples.len());
        self.samples[tail..tail + first].copy_from_slice(&samples[..first]);
        self.samples[..samples.len() - first].copy_from_slice(&samples[first..]);
        self.len += samples.len();
        self.next = next;
    }
    fn pop(&mut self) -> f32 {
        let value = self.samples[self.head];
        self.head = (self.head + 1) % QUEUE_FRAMES;
        self.len -= 1;
        value
    }
}

pub struct Transport {
    owner: u64,
    epoch: u64,
    part: u32,
    phase: Phase,
    selected: Selection,
    lead: Track,
    cursor: u64,
    until: Option<u64>,
    end: Option<End>,
    lanes: [Lane; 2],
}
impl Transport {
    /// Allocates exactly QUEUE_SAMPLE_BYTES of lane sample storage. Construction
    /// can fail closed if process-local identity space is exhausted; no wrap.
    pub fn new() -> Result<Self, Error> {
        let owner = claim_owner(&NEXT_OWNER)?;
        Ok(Self {
            owner,
            epoch: 0,
            part: 0,
            phase: Phase::Idle,
            selected: Selection::Both,
            lead: Track::Microphone,
            cursor: 0,
            until: None,
            end: None,
            lanes: [Lane::new(), Lane::new()],
        })
    }

    pub fn begin(&mut self, start: Start) -> Result<Token, Error> {
        if self.phase == Phase::Exhausted {
            return Err(Error::EpochExhausted);
        }
        if !start.selected.contains(start.lead) {
            return Err(Error::InvalidLead);
        }
        let Some(epoch) = self.epoch.checked_add(1) else {
            // Stop admitting the previous operation too: exhaustion is terminal
            // for this instance, not an excuse to reuse a prior generation.
            self.retire(Phase::Exhausted);
            return Err(Error::EpochExhausted);
        };
        self.epoch = epoch;
        self.part = start.part;
        self.cursor = start.frame;
        self.selected = start.selected;
        self.lead = start.lead;
        self.until = start.turn_end;
        self.end = None;
        for lane in &mut self.lanes {
            lane.reset(start.frame);
        }
        self.phase = Phase::Buffering;
        self.mark_terminal();
        Ok(Token {
            owner: self.owner,
            epoch,
            part: self.part,
        })
    }

    fn accepts(&self, token: Token) -> Result<(), Error> {
        if token.owner != self.owner || token.epoch != self.epoch || token.part != self.part {
            return Err(Error::Stale);
        }
        if !matches!(self.phase, Phase::Buffering | Phase::Playing) {
            return Err(Error::Inactive);
        }
        Ok(())
    }

    /// Ordered decoded data only. Oversize/full/noncontiguous blocks are rejected
    /// without mutation. Validation scans at most QUEUE_FRAMES samples. A current
    /// valid-span block containing NaN/infinity fails the whole group; no sample
    /// sanitization, clipping or substitution hides malformed decoder output.
    pub fn push(
        &mut self,
        token: Token,
        track: Track,
        start: u64,
        samples: &[f32],
    ) -> Result<(), Error> {
        self.accepts(token)?;
        if !self.selected.contains(track) {
            return Err(Error::TrackNotSelected);
        }
        let lane = &self.lanes[track.index()];
        if lane.eof.is_some() || start != lane.next {
            return Err(Error::InvalidSpan);
        }
        if samples.len() > QUEUE_FRAMES - lane.len {
            return Err(Error::Full);
        }
        let count = u64::try_from(samples.len()).map_err(|_| Error::Overflow)?;
        let next = start.checked_add(count).ok_or(Error::Overflow)?;
        if samples.iter().any(|sample| !sample.is_finite()) {
            self.retire(Phase::Failed);
            return Err(Error::NonFinite);
        }
        self.lanes[track.index()].append(samples, next);
        Ok(())
    }

    /// EOF is a decoded-coordinate fact, not a manifest duration or empty queue.
    pub fn eof(&mut self, token: Token, track: Track, end: u64) -> Result<(), Error> {
        self.accepts(token)?;
        if !self.selected.contains(track) {
            return Err(Error::TrackNotSelected);
        }
        let lane = &mut self.lanes[track.index()];
        if lane.eof.is_some() || end != lane.next {
            return Err(Error::InvalidSpan);
        }
        lane.eof = Some(end);
        Ok(())
    }

    pub fn cancel(&mut self, token: Token) -> Result<(), Error> {
        self.accepts(token)?;
        self.retire(Phase::Cancelled);
        Ok(())
    }

    /// An adapter failure is group-wide; a late failure cannot stop a new token.
    pub fn fail(&mut self, token: Token) -> Result<(), Error> {
        self.accepts(token)?;
        self.retire(Phase::Failed);
        Ok(())
    }

    fn retire(&mut self, phase: Phase) {
        self.phase = phase;
        self.end = None;
        for lane in &mut self.lanes {
            lane.reset(self.cursor);
        }
    }

    fn mark_terminal(&mut self) {
        self.end = if self.until.is_some_and(|end| self.cursor >= end) {
            Some(End::Turn)
        } else if self.lanes[self.lead.index()]
            .eof
            .is_some_and(|end| self.cursor >= end)
        {
            Some(End::LeadEof)
        } else {
            None
        };
        if self.end.is_some() {
            self.phase = Phase::Ended;
        }
    }

    /// Always clears this fixed-size caller buffer, including unused slots and
    /// error paths. Cost is bounded by MAX_PULL_FRAMES, not caller duration. No
    /// source is consumed without its selected sibling's frame (or known EOF).
    pub fn pull(&mut self, out: &mut PullBuffer, requested: usize) -> Result<Report, Error> {
        out.fill([0.0; 2]);
        if requested > MAX_PULL_FRAMES {
            return Err(Error::PullTooLarge);
        }
        let mut written = 0;
        if matches!(self.phase, Phase::Buffering | Phase::Playing) {
            self.mark_terminal();
            while written < requested && self.phase != Phase::Ended {
                let mut waiting = false;
                for track in [Track::Microphone, Track::Call] {
                    let lane = &self.lanes[track.index()];
                    if self.selected.contains(track)
                        && lane.len == 0
                        && !lane.eof.is_some_and(|end| self.cursor >= end)
                    {
                        waiting = true;
                    }
                }
                if waiting {
                    self.phase = Phase::Buffering;
                    break;
                }
                // A queued frame's checked exclusive end makes this impossible
                // through the safe API; still fail closed rather than wrap.
                let Some(next) = self.cursor.checked_add(1) else {
                    self.retire(Phase::Failed);
                    out.fill([0.0; 2]);
                    return Err(Error::Overflow);
                };
                for track in [Track::Microphone, Track::Call] {
                    let lane = &mut self.lanes[track.index()];
                    if self.selected.contains(track) && lane.len != 0 {
                        out[written][track.index()] = lane.pop();
                    }
                }
                self.cursor = next;
                written += 1;
                self.phase = Phase::Playing;
                self.mark_terminal();
            }
        }
        Ok(Report {
            frames: written,
            position: self.cursor,
            phase: self.phase,
            end: self.end,
        })
    }

    pub fn buffered_frames(&self, track: Track) -> usize {
        self.lanes[track.index()].len
    }
}

/// Same integer-ms request mapping as the app, with no inferred priming trim.
pub fn local_frame(at_ms: u64, offset_ms: u64) -> Result<u64, Error> {
    at_ms
        .saturating_sub(offset_ms)
        .checked_mul(SAMPLE_RATE / 1_000)
        .ok_or(Error::Overflow)
}

/// Unclamped decoded-coordinate position. Native/browser decoder equivalence to
/// original PCM/transcript time is not established by this mapping.
pub fn position_ms(offset_ms: u64, frame: u64) -> Result<u64, Error> {
    offset_ms
        .checked_add(frame / (SAMPLE_RATE / 1_000))
        .ok_or(Error::Overflow)
}

/// Manifest total remains a display-only clamp, never a transport stop.
pub fn slider_ms(offset_ms: u64, frame: u64, manifest_total_ms: u64) -> Result<u64, Error> {
    Ok(position_ms(offset_ms, frame)?.min(manifest_total_ms))
}

/// Location metadata only; no file duration is a transport stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub part: u32,
    pub offset_ms: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub part: u32,
    pub offset_ms: u64,
    pub frame: u64,
}
fn validate_parts(parts: &[Part]) -> Result<(), Error> {
    if parts.len() > MAX_PARTS {
        return Err(Error::InvalidParts);
    }
    for (i, part) in parts.iter().enumerate() {
        if parts[..i].iter().any(|earlier| earlier.part == part.part) {
            return Err(Error::InvalidParts);
        }
    }
    Ok(())
}

/// Preserve the current player's reverse-array offset selection and first-part
/// fallback. Does not infer new gap behavior, sort parts, or apply a file trim.
/// Control-side helper: bounded to MAX_PARTS, with no allocations.
pub fn plan_part(parts: &[Part], at_ms: u64) -> Result<Option<Target>, Error> {
    validate_parts(parts)?;
    let part = parts
        .iter()
        .rev()
        .find(|part| part.offset_ms <= at_ms)
        .or(parts.first());
    part.map(|part| {
        Ok(Target {
            part: part.part,
            offset_ms: part.offset_ms,
            frame: local_frame(at_ms, part.offset_ms)?,
        })
    })
    .transpose()
}

/// Preserve continuous rollover to the first later-offset part, skipping the
/// unrecorded gap. A bounded turn must end before a part at/after its end time.
/// Selection/availability and user-facing gap policy are not decided here.
pub fn next_part(
    parts: &[Part],
    current: u32,
    turn_end_ms: Option<u64>,
) -> Result<Option<Target>, Error> {
    validate_parts(parts)?;
    let current = parts
        .iter()
        .find(|part| part.part == current)
        .ok_or(Error::InvalidParts)?;
    Ok(parts
        .iter()
        .find(|part| part.offset_ms > current.offset_ms)
        .filter(|part| turn_end_ms.is_none_or(|end| part.offset_ms < end))
        .map(|part| Target {
            part: part.part,
            offset_ms: part.offset_ms,
            frame: 0,
        }))
}

#[cfg(test)]
mod exhaustion_tests {
    use super::*;

    #[test]
    fn owner_counter_never_wraps_or_reuses_an_identity() {
        let counter = AtomicU64::new(u64::MAX - 1);
        assert_eq!(claim_owner(&counter), Ok(u64::MAX - 1));
        assert_eq!(claim_owner(&counter), Err(Error::OwnerExhausted));
        assert_eq!(counter.load(Ordering::Relaxed), u64::MAX);
    }

    #[test]
    fn epoch_exhaustion_silences_and_retires_the_existing_operation() {
        let mut p = Transport::new().unwrap();
        // Seed only the impractically distant boundary; exercise public methods.
        p.epoch = u64::MAX - 1;
        let start = Start {
            part: 0,
            frame: 0,
            selected: Selection::Both,
            lead: Track::Microphone,
            turn_end: None,
        };
        let token = p.begin(start).unwrap();
        for track in [Track::Microphone, Track::Call] {
            p.push(token, track, 0, &[0.25]).unwrap();
        }
        assert_eq!(p.begin(start), Err(Error::EpochExhausted));
        let mut out = [[9.0; 2]; MAX_PULL_FRAMES];
        let result = p.pull(&mut out, 1).unwrap();
        assert_eq!((result.frames, result.phase), (0, Phase::Exhausted));
        assert!(out.iter().all(|pair| *pair == [0.0; 2]));
        assert_eq!(p.push(token, Track::Call, 0, &[1.0]), Err(Error::Inactive));
        assert_eq!(p.begin(start), Err(Error::EpochExhausted));
    }
}
