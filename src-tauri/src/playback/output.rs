//! Explicit source/output coordinate contract; no chosen SRC/gain/native policy.
use super::{core, handoff::Frame, Fault};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    source_start: u64,
    output_start: u64,
    numerator: u64,
    denominator: u64,
    output_limit: Option<u64>,
}
impl Mapping {
    pub fn explicit(
        source_start: u64,
        output_start: u64,
        numerator: u64,
        denominator: u64,
        output_limit: Option<u64>,
    ) -> Result<Self, Fault> {
        if numerator == 0 || denominator == 0 || output_limit.is_some_and(|end| end < output_start)
        {
            return Err(Fault::Mapping);
        }
        let m = Self {
            source_start,
            output_start,
            numerator,
            denominator,
            output_limit,
        };
        if let Some(end) = output_limit {
            m.source_at(end)?;
        }
        Ok(m)
    }
    pub fn source_start(self) -> u64 {
        self.source_start
    }
    pub fn output_start(self) -> u64 {
        self.output_start
    }
    pub fn limit(self) -> Option<u64> {
        self.output_limit
    }
    pub fn source_at(self, output: u64) -> Result<u64, Fault> {
        let delta = output
            .checked_sub(self.output_start)
            .ok_or(Fault::Mapping)?;
        let frames = (delta as u128)
            .checked_mul(self.denominator as u128)
            .ok_or(Fault::Mapping)?
            / self.numerator as u128;
        let frames = u64::try_from(frames).map_err(|_| Fault::Mapping)?;
        self.source_start.checked_add(frames).ok_or(Fault::Mapping)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct RenderRequest {
    pub part: u32,
    pub source_start: u64,
    pub exclusive_source_end: Option<u64>,
}
#[derive(Clone, Copy, Debug)]
pub struct Converted {
    pub input_used: usize,
    pub output_written: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalMapping {
    pub source_end: u64,
    pub output_end: u64,
    pub reason: core::End,
}
#[derive(Clone, Copy, Debug)]
pub struct Drain {
    pub output_written: usize,
    pub terminal: Option<TerminalMapping>,
}
/// Mapping/terminal statements are explicit adapter contracts, not guessed
/// delay/tail policy. close is safe before/after a partially failed begin.
pub trait Renderer: Send {
    fn begin(&mut self, request: RenderRequest) -> Result<Mapping, Fault>;
    fn process(&mut self, input: &[core::Pair], output: &mut [Frame]) -> Result<Converted, Fault>;
    fn drain(
        &mut self,
        source_end: u64,
        reason: core::End,
        output: &mut [Frame],
    ) -> Result<Drain, Fault>;
    fn close(&mut self) -> Result<(), Fault>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prepared {
    Ready,
    Pending,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    Confirmed,
    Pending,
    Unconfirmed,
}
/// All methods are off-callback. stop/retire must tolerate partial prepare and
/// repeated polling; Pending is not permission to drop owners or admit a retry.
pub trait Backend: Send {
    fn prepare(&mut self, mapping: Mapping) -> Result<Prepared, Fault>;
    /// Operation stop is NOT proof that callback/context ownership is gone.
    fn stop(&mut self) -> Stopped;
    /// Full host retirement still requires observed SPSC endpoint destruction.
    fn retire(&mut self) -> Stopped;
}
pub struct Unavailable;
impl Backend for Unavailable {
    fn prepare(&mut self, _: Mapping) -> Result<Prepared, Fault> {
        Err(Fault::NativeUnavailable)
    }
    fn stop(&mut self) -> Stopped {
        Stopped::Confirmed
    }
    fn retire(&mut self) -> Stopped {
        Stopped::Confirmed
    }
}
