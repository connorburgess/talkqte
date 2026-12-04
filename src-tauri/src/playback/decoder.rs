//! Worker-only decoded-coordinate adapter. No catalog, output or app wiring.
//!
//! The injected epoch must never be reused: `None` withdraws admission. Native
//! calls are synchronous; cancellation rejects their return, not interrupts IO.
//! Exact-EOF seeks are deliberately unsupported in this first adapter. A
//! one-frame lookahead proves a requested start contains data; it is retained,
//! never trimmed, and returned at the original decoded coordinate.
//! Quarantine bounds apply to ONE adapter, not the process. Wrong-thread Drop
//! intentionally leaks native allocations; there is no recoverable registry.
//! A future owner must treat cleanup failure as terminal and must not recreate
//! decoders to retry around it. That app-level policy is not wired here.
use super::{
    core::Track,
    source::{Decoder, Read, Ticket},
    Fault,
};
use std::thread::{self, ThreadId};

pub const MAX_READ: usize = 512;
pub const RATE: u32 = 16_000;

/// Trusted operation revision supplied by the eventual worker owner. No default
/// always-current implementation or controller/IPC connection is installed.
pub trait Epoch: Send {
    fn current(&self) -> Option<u64>;
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) mod macos_ffi;
#[cfg(target_os = "macos")]
pub use macos::{FixtureOpener, MacDecoder, NativeStatus};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FileFormat {
    pub rate: f64,
    pub format: u32,
    pub flags: u32,
    pub frames_per_packet: u32,
    pub channels: u32,
    pub container: u32,
}
impl FileFormat {
    fn supported(self) -> bool {
        self.rate == f64::from(RATE)
            && self.format == u32::from_be_bytes(*b"aac ")
            && matches!(self.flags, 0 | 2) // Unspecified (retained encoder) / AAC-LC.
            && self.frames_per_packet == 1024
            && self.channels == 1
            && self.container == u32::from_be_bytes(*b"adts")
    }
}
pub(crate) struct Open<H> {
    pub handle: Option<H>,
    /// Only status-zero acquisition grants permission to use/dispose a handle.
    pub owned: bool,
    pub fault: Option<Fault>,
}
#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub count: usize,
    pub bytes: usize,
    pub one_buffer_one_channel: bool,
    pub same_pointer: bool,
}
/// All implementations are private to this crate. Native calls additionally
/// enforce handle thread affinity; mocked APIs exercise this exact adapter.
pub(crate) trait Api: Send {
    type Handle: Copy + Send;
    fn open(
        &mut self,
        ticket: &Ticket,
        part: u32,
        track: Track,
        current: &dyn Fn() -> bool,
    ) -> Open<Self::Handle>;
    fn configure(
        &mut self,
        handle: Self::Handle,
        current: &dyn Fn() -> bool,
    ) -> Result<(FileFormat, u64), Fault>;
    fn seek(
        &mut self,
        handle: Self::Handle,
        frame: i64,
        current: &dyn Fn() -> bool,
    ) -> Result<(), Fault>;
    fn tell(&mut self, handle: Self::Handle, current: &dyn Fn() -> bool) -> Result<i64, Fault>;
    fn read(
        &mut self,
        handle: Self::Handle,
        out: &mut [f32],
        current: &dyn Fn() -> bool,
    ) -> Result<Span, Fault>;
    fn dispose(&mut self, handle: Self::Handle) -> Result<(), Fault>;
}
struct Slot<H> {
    handle: H,
    owned: bool,
    track: Track,
    next: u64,
    physical: u64,
    extent: u64,
    first: Option<f32>,
    eof: bool,
}
pub(crate) struct Adapter<A: Api, G: Epoch> {
    pub(crate) api: A,
    gate: G,
    owner: Option<ThreadId>,
    epoch: Option<u64>,
    slots: [Option<Slot<A::Handle>>; 2],
    quarantined: bool,
    scratch: [f32; MAX_READ],
}
impl<A: Api, G: Epoch> Adapter<A, G> {
    pub(crate) fn new(api: A, gate: G) -> Self {
        Self {
            api,
            gate,
            owner: None,
            epoch: None,
            slots: [None, None],
            quarantined: false,
            scratch: [0.; MAX_READ],
        }
    }
    fn affinity(&mut self) -> Result<(), Fault> {
        if self
            .owner
            .is_some_and(|owner| owner != thread::current().id())
        {
            self.quarantined = true;
            return Err(Fault::Cleanup);
        }
        Ok(())
    }
    fn current(&self) -> Result<u64, Fault> {
        self.epoch
            .filter(|epoch| self.gate.current() == Some(*epoch))
            .ok_or(Fault::Stale)
    }
    fn fail<T>(&mut self, fault: Fault) -> Result<T, Fault> {
        // Cleanup is not cancelled by epoch withdrawal. All known owned handles
        // are attempted once; cleanup uncertainty takes precedence over data.
        self.close()?;
        Err(fault)
    }
    pub(crate) fn quarantined(&self) -> bool {
        self.quarantined
    }
    pub(crate) fn next(&self, track: Track) -> Option<u64> {
        self.slots
            .iter()
            .flatten()
            .find(|slot| slot.track == track)
            .map(|slot| slot.next)
    }
    fn prepare(
        &mut self,
        ticket: &Ticket,
        part: u32,
        tracks: &[Track],
        frame: u64,
        epoch: u64,
    ) -> Result<(), Fault> {
        for (index, track) in tracks.iter().copied().enumerate() {
            let current = || self.gate.current() == Some(epoch);
            if !current() {
                return Err(Fault::Stale);
            }
            let opened = self.api.open(ticket, part, track, &current);
            if opened.owned && opened.handle.is_none() {
                self.quarantined = true;
                return Err(Fault::Cleanup);
            }
            if let Some(handle) = opened.handle {
                self.slots[index] = Some(Slot {
                    handle,
                    owned: opened.owned,
                    track,
                    next: frame,
                    physical: frame,
                    extent: 0,
                    first: None,
                    eof: false,
                });
                if !opened.owned {
                    self.quarantined = true;
                }
            }
            if let Some(fault) = opened.fault {
                return Err(fault);
            }
            if !current() {
                return Err(Fault::Stale);
            }
            let handle = self.slots[index]
                .as_ref()
                .filter(|s| s.owned)
                .ok_or(Fault::Decoder)?
                .handle;
            let (format, extent) = self.api.configure(handle, &current)?;
            if !current() {
                return Err(Fault::Stale);
            }
            if !format.supported() || extent > i64::MAX as u64 {
                return Err(Fault::Decoder);
            }
            // FileLengthFrames is a conservative seek bound, not a priming
            // partition or proof that seeking exactly to EOF is supported.
            if frame >= extent {
                return Err(Fault::Mapping);
            }
            self.api.seek(handle, frame as i64, &current)?;
            if !current() {
                return Err(Fault::Stale);
            }
            if self.api.tell(handle, &current)? != frame as i64 {
                return Err(Fault::Mapping);
            }
            if !current() {
                return Err(Fault::Stale);
            }
            self.scratch[..1].fill(f32::NAN);
            let span = self.api.read(handle, &mut self.scratch[..1], &current)?;
            if !current() {
                return Err(Fault::Stale);
            }
            validate_span(span, 1, &self.scratch)?;
            // Never turn a successful beyond-end seek/Tell into fabricated EOF.
            if span.count != 1 {
                return Err(Fault::Mapping);
            }
            let after = frame
                .checked_add(1)
                .filter(|n| *n <= i64::MAX as u64)
                .ok_or(Fault::Mapping)?;
            if self.api.tell(handle, &current)? != after as i64 {
                return Err(Fault::Mapping);
            }
            if !current() {
                return Err(Fault::Stale);
            }
            let slot = self.slots[index].as_mut().unwrap();
            slot.extent = extent;
            slot.physical = after;
            slot.first = Some(self.scratch[0]);
        }
        Ok(())
    }
    fn read_inner(
        &mut self,
        index: usize,
        frame: u64,
        out: &mut [f32],
        epoch: u64,
    ) -> Result<Read, Fault> {
        let slot = self.slots[index].as_ref().unwrap();
        if slot.next != frame {
            return Err(Fault::Mapping);
        }
        if slot.eof {
            if self.gate.current() != Some(epoch) {
                return Err(Fault::Stale);
            }
            return Ok(Read::Frames {
                count: 0,
                eof: true,
            });
        }
        let first = slot.first;
        let prefix = usize::from(first.is_some());
        let handle = slot.handle;
        let physical = slot.physical;
        let extent = slot.extent;
        let current = || self.gate.current() == Some(epoch);
        let mut count = prefix;
        if let Some(sample) = first {
            self.scratch[0] = sample;
        }
        let mut eof = false;
        if out.len() > prefix {
            let wanted = out.len() - prefix;
            physical
                .checked_add(wanted as u64)
                .filter(|n| *n <= i64::MAX as u64)
                .ok_or(Fault::Mapping)?;
            if !current() {
                return Err(Fault::Stale);
            }
            if self.api.tell(handle, &current)? != physical as i64 {
                return Err(Fault::Mapping);
            }
            if !current() {
                return Err(Fault::Stale);
            }
            self.scratch[prefix..out.len()].fill(f32::NAN);
            let span = self
                .api
                .read(handle, &mut self.scratch[prefix..out.len()], &current)?;
            if !current() {
                return Err(Fault::Stale);
            }
            validate_span(span, wanted, &self.scratch[prefix..])?;
            let after = physical
                .checked_add(span.count as u64)
                .filter(|n| *n <= i64::MAX as u64)
                .ok_or(Fault::Mapping)?;
            if after > extent {
                return Err(Fault::Mapping);
            }
            if self.api.tell(handle, &current)? != after as i64 {
                return Err(Fault::Mapping);
            }
            if !current() {
                return Err(Fault::Stale);
            }
            count += span.count;
            eof = span.count == 0;
        }
        if !current() {
            return Err(Fault::Stale);
        }
        let next = frame
            .checked_add(count as u64)
            .filter(|n| *n <= i64::MAX as u64)
            .ok_or(Fault::Mapping)?;
        let slot = self.slots[index].as_mut().unwrap();
        slot.next = next;
        slot.physical = next;
        slot.first = None;
        slot.eof = eof;
        out[..count].copy_from_slice(&self.scratch[..count]);
        Ok(Read::Frames { count, eof })
    }
}
fn validate_span(span: Span, capacity: usize, data: &[f32]) -> Result<(), Fault> {
    if span.count > capacity
        || !span.one_buffer_one_channel
        || !span.same_pointer
        || span.bytes > capacity.checked_mul(4).ok_or(Fault::Invalid)?
        || span.bytes < span.count.checked_mul(4).ok_or(Fault::Invalid)?
        || data[..span.count].iter().any(|sample| !sample.is_finite())
    {
        return Err(Fault::Decoder);
    }
    Ok(())
}
impl<A: Api, G: Epoch> Decoder for Adapter<A, G> {
    fn begin(
        &mut self,
        ticket: &Ticket,
        part: u32,
        tracks: &[Track],
        frame: u64,
    ) -> Result<(), Fault> {
        self.close()?;
        if self.quarantined {
            return Err(Fault::Cleanup);
        }
        let available = ticket.part(part)?;
        if tracks.is_empty()
            || tracks.len() > 2
            || tracks
                .iter()
                .enumerate()
                .any(|(i, t)| tracks[..i].contains(t) || !available.tracks().contains(t))
        {
            return Err(Fault::MissingSource);
        }
        i64::try_from(frame).map_err(|_| Fault::Mapping)?;
        let epoch = self
            .gate
            .current()
            .filter(|v| *v != 0)
            .ok_or(Fault::Stale)?;
        self.owner = Some(thread::current().id());
        self.epoch = Some(epoch);
        if let Err(fault) = self.prepare(ticket, part, tracks, frame, epoch) {
            return self.fail(fault);
        }
        Ok(())
    }
    fn read(&mut self, track: Track, frame: u64, out: &mut [f32]) -> Result<Read, Fault> {
        self.affinity()?;
        if self.quarantined {
            return Err(Fault::Cleanup);
        }
        if out.is_empty() || out.len() > MAX_READ {
            return Err(Fault::Invalid);
        }
        let epoch = match self.current() {
            Ok(v) => v,
            Err(e) => return self.fail(e),
        };
        let index = self
            .slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| s.track == track))
            .ok_or(Fault::MissingSource)?;
        match self.read_inner(index, frame, out, epoch) {
            Ok(read) => Ok(read),
            Err(fault) => self.fail(fault),
        }
    }
    fn close(&mut self) -> Result<(), Fault> {
        self.affinity()?;
        for slot in &mut self.slots {
            let Some(mut held) = slot.take() else {
                continue;
            };
            if !held.owned {
                *slot = Some(held);
                self.quarantined = true;
                continue;
            }
            if self.api.dispose(held.handle).is_err() {
                held.owned = false;
                *slot = Some(held);
                self.quarantined = true;
            }
        }
        self.epoch = None;
        if self.slots.iter().all(Option::is_none) {
            self.owner = None;
        }
        if self.quarantined {
            Err(Fault::Cleanup)
        } else {
            Ok(())
        }
    }
}
impl<A: Api, G: Epoch> Drop for Adapter<A, G> {
    fn drop(&mut self) {
        // Wrong-thread/ambiguous native allocations intentionally leak (at
        // most two per instance). Rust address values disappear; this is NOT
        // a recoverable registry or process-wide bound. Never retry Dispose.
        let _ = self.close();
    }
}
