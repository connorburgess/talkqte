// Unwired synthetic boundary. No file/codec/SRC/output/bridge implementation.
// Worker and Control MUST remain off the callback thread. Output is its only
// callback-owned endpoint. Admission limits one live pair per admission owner.
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};

pub type Frame = [f32; 2];
pub const BLOCK: usize = 256;
pub const SLOTS: usize = 64;
pub const POP_BUDGET: usize = 8;
pub const MAX_CALLBACK: usize = 1024;
pub const MAX_EPOCH: u64 = u64::MAX >> 2;
static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Busy,
    OwnerExhausted,
    EpochExhausted,
    Stale,
    Closed,
    Full,
    Bounds,
    NonFinite,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    owner: u64,
    epoch: u64,
    part: u32,
}
impl Lease {
    pub fn epoch(self) -> u64 {
        self.epoch
    }
    pub fn part(self) -> u32 {
        self.part
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Terminal {
    Ended = 1,
    Failed = 2,
    Cancelled = 3,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub lease: Lease,
    pub consumed: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub lease_epoch: u64,
    pub part: Option<u32>,
    pub consumed: Option<u64>,
    pub frames: usize,
    pub pops: usize,
    pub stale: usize,
    pub terminal: Option<Terminal>,
    pub receipt_dropped: bool,
}
#[derive(Clone, Copy)]
struct Packet {
    lease: Lease,
    first: u64,
    count: usize,
    terminal: bool,
    data: [Frame; BLOCK],
}
impl Packet {
    fn marker(lease: Lease, first: u64) -> Self {
        Self {
            lease,
            first,
            count: 0,
            terminal: true,
            data: [[0.; 2]; BLOCK],
        }
    }
}

/// Creating/cloning admission owners is control work. One live or quarantined
/// pair per owner: failed retirement cannot silently grow a deferred-free list.
#[derive(Clone)]
pub struct Admission(Arc<AtomicBool>);
impl Default for Admission {
    fn default() -> Self {
        Self::new()
    }
}
impl Admission {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
    pub fn open(&self) -> Result<(Worker, Output, Control), Error> {
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::Busy)?;
        let owner = match allocate_owner(&NEXT_OWNER) {
            Ok(owner) => owner,
            Err(error) => {
                self.0.store(false, Ordering::Release);
                return Err(error);
            }
        };
        let (ready_tx, ready_rx) = RingBuffer::new(SLOTS);
        let (progress_tx, progress_rx) = RingBuffer::new(1);
        let shared = Arc::new(Shared {
            owner,
            gate: AtomicU64::new(0),
            request: AtomicU64::new(0),
            ack: AtomicU64::new(0),
            admission: self.0.clone(),
        });
        Ok((
            Worker {
                ready: Some(ready_tx),
                shared: Some(shared.clone()),
                current: None,
                next: 0,
                prepared: 0,
                ending: false,
            },
            Output {
                ready: Some(ready_rx),
                progress: Some(progress_tx),
                shared: Some(shared.clone()),
                partial: None,
                index: 0,
                epoch: 0,
                part: None,
                consumed: None,
                terminal: None,
            },
            Control {
                progress: Some(progress_rx),
                shared: Some(shared),
            },
        ))
    }
}
fn allocate_owner(counter: &AtomicU64) -> Result<u64, Error> {
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| Error::OwnerExhausted)
}
struct Shared {
    owner: u64,
    gate: AtomicU64,
    request: AtomicU64,
    ack: AtomicU64,
    admission: Arc<AtomicBool>,
}
impl Drop for Shared {
    fn drop(&mut self) {
        self.admission.store(false, Ordering::Release);
    }
}
impl Shared {
    fn active(&self, lease: Lease) -> Result<(), Error> {
        if lease.owner != self.owner || self.gate.load(Ordering::Acquire) >> 1 != lease.epoch {
            Err(Error::Stale)
        } else {
            Ok(())
        }
    }
    fn requested(&self, epoch: u64) -> Option<Terminal> {
        decode(self.request.load(Ordering::Acquire), epoch)
    }
    fn signal(&self, lease: Lease, kind: Terminal) -> Result<(), Error> {
        self.active(lease)?;
        self.request
            .fetch_max((lease.epoch << 2) | kind as u64, Ordering::AcqRel);
        self.gate
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |g| {
                (g >> 1 == lease.epoch).then_some(g & !1)
            })
            .map_err(|_| Error::Stale)?;
        Ok(())
    }
    fn admit(&self, lease: Lease) -> Result<(), Error> {
        self.active(lease)?;
        if self.requested(lease.epoch).is_some() {
            return Err(Error::Closed);
        }
        let expected = lease.epoch << 1;
        match self.gate.compare_exchange(
            expected,
            expected | 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => (),
            Err(g) if g == expected | 1 => (),
            Err(_) => return Err(Error::Stale),
        }
        // A racing cancellation remains authoritative even if admission CAS won.
        if self.requested(lease.epoch).is_some() {
            let _ = self
                .gate
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |g| {
                    (g >> 1 == lease.epoch).then_some(g & !1)
                });
            return Err(Error::Closed);
        }
        Ok(())
    }
}
fn decode(word: u64, epoch: u64) -> Option<Terminal> {
    if epoch == 0 || word >> 2 != epoch {
        return None;
    }
    match word & 3 {
        1 => Some(Terminal::Ended),
        2 => Some(Terminal::Failed),
        3 => Some(Terminal::Cancelled),
        _ => None,
    }
}

pub struct Worker {
    ready: Option<Producer<Packet>>,
    shared: Option<Arc<Shared>>,
    current: Option<Lease>,
    next: u64,
    prepared: u64,
    ending: bool,
}
impl Worker {
    fn shared(&self) -> &Shared {
        self.shared.as_ref().unwrap()
    }
    fn writable(&self, lease: Lease) -> Result<(), Error> {
        if self.current != Some(lease) {
            return Err(Error::Stale);
        }
        self.shared().active(lease)?;
        if self.ending
            || self.shared().requested(lease.epoch).is_some()
            || decode(self.shared().ack.load(Ordering::Acquire), lease.epoch).is_some()
        {
            Err(Error::Closed)
        } else {
            Ok(())
        }
    }
    pub fn begin(&mut self, part: u32, first_output_frame: u64) -> Result<Lease, Error> {
        let epoch = self.next.checked_add(1).filter(|&e| e <= MAX_EPOCH);
        let Some(epoch) = epoch else {
            if let Some(old) = self.current {
                let _ = self.shared().signal(old, Terminal::Failed);
            }
            return Err(Error::EpochExhausted);
        };
        let lease = Lease {
            owner: self.shared().owner,
            epoch,
            part,
        };
        self.next = epoch;
        self.prepared = first_output_frame;
        self.current = Some(lease);
        self.ending = false;
        self.shared().gate.store(epoch << 1, Ordering::Release);
        Ok(lease)
    }
    pub fn prepared_cursor(&self, lease: Lease) -> Result<u64, Error> {
        if self.current != Some(lease) {
            return Err(Error::Stale);
        }
        Ok(self.prepared)
    }
    pub fn push(&mut self, lease: Lease, frames: &[Frame]) -> Result<(), Error> {
        self.writable(lease)?; // stale/closed wins over validation of delayed output
        if frames.is_empty() || frames.len() > BLOCK {
            return Err(Error::Bounds);
        }
        let next = self
            .prepared
            .checked_add(frames.len() as u64)
            .ok_or(Error::Bounds)?;
        if frames.iter().flatten().any(|v| !v.is_finite()) {
            return Err(Error::NonFinite);
        }
        let mut packet = Packet::marker(lease, self.prepared);
        packet.terminal = false;
        packet.count = frames.len();
        packet.data[..frames.len()].copy_from_slice(frames);
        self.ready
            .as_mut()
            .ok_or(Error::Closed)?
            .push(packet)
            .map_err(|_| Error::Full)?;
        self.prepared = next;
        Ok(())
    }
    pub fn finish(&mut self, lease: Lease) -> Result<(), Error> {
        self.writable(lease)?;
        let marker = Packet::marker(lease, self.prepared);
        self.ready
            .as_mut()
            .ok_or(Error::Closed)?
            .push(marker)
            .map_err(|_| Error::Full)?;
        self.ending = true;
        Ok(())
    }
    pub fn fail(&self, lease: Lease) -> Result<(), Error> {
        self.shared().signal(lease, Terminal::Failed)
    }
    /// Control/worker only. false means caller must retain this owner; no wait.
    pub fn try_retire(&mut self) -> bool {
        if self.ready.as_ref().is_some_and(|p| !p.is_abandoned()) {
            return false;
        }
        drop(self.ready.take());
        true
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if self.ready.as_ref().is_some_and(|p| !p.is_abandoned()) {
            if let Some(lease) = self.current {
                let _ = self.shared().signal(lease, Terminal::Failed);
            }
            // Explicit bounded quarantine on caller lifetime violation. Retain
            // shared admission too: this admission owner cannot create a new pair.
            std::mem::forget(self.ready.take());
            std::mem::forget(self.shared.take());
        }
    }
}

pub struct Control {
    progress: Option<Consumer<Progress>>,
    shared: Option<Arc<Shared>>,
}
impl Control {
    pub fn admit(&self, lease: Lease) -> Result<(), Error> {
        self.shared.as_ref().unwrap().admit(lease)
    }
    pub fn cancel(&self, lease: Lease) -> Result<(), Error> {
        self.shared
            .as_ref()
            .unwrap()
            .signal(lease, Terminal::Cancelled)
    }
    pub fn terminal(&self, lease: Lease) -> Option<Terminal> {
        let shared = self.shared.as_ref().unwrap();
        if lease.owner != shared.owner {
            return None;
        }
        decode(shared.ack.load(Ordering::Acquire), lease.epoch)
    }
    pub fn progress(&mut self) -> Option<Progress> {
        self.progress.as_mut()?.pop().ok()
    }
    pub fn try_retire(&mut self) -> bool {
        if self.progress.as_ref().is_some_and(|c| !c.is_abandoned()) {
            return false;
        }
        drop(self.progress.take());
        true
    }
}
impl Drop for Control {
    fn drop(&mut self) {
        if self.progress.as_ref().is_some_and(|p| !p.is_abandoned()) {
            std::mem::forget(self.progress.take());
            std::mem::forget(self.shared.take());
        }
    }
}

pub struct Output {
    ready: Option<Consumer<Packet>>,
    progress: Option<Producer<Progress>>,
    shared: Option<Arc<Shared>>,
    partial: Option<Packet>,
    index: usize,
    epoch: u64,
    part: Option<u32>,
    consumed: Option<u64>,
    terminal: Option<Terminal>,
}
impl Output {
    fn ack(&mut self, kind: Terminal) {
        self.terminal = Some(kind);
        self.shared
            .as_ref()
            .unwrap()
            .ack
            .store((self.epoch << 2) | kind as u64, Ordering::Release);
    }
    /// Only this method and Output destruction belong on the callback thread.
    /// Already copied frames cannot be withdrawn by a concurrent cancel/replace.
    /// Each loop observes admission again; this is NOT device quiescence.
    pub fn render(&mut self, out: &mut [Frame]) -> Result<Report, Error> {
        if out.len() > MAX_CALLBACK {
            return Err(Error::Bounds);
        } // caller owns invalid-buffer policy
        out.fill([0.; 2]);
        let mut written = 0;
        let mut pops = 0;
        let mut stale = 0;
        loop {
            let gate = self.shared.as_ref().unwrap().gate.load(Ordering::Acquire);
            let epoch = gate >> 1;
            #[cfg(test)]
            test_hooks::run(test_hooks::Point::GateObserved);
            if epoch != self.epoch {
                if written != 0 {
                    break;
                } // do not mix different leases in one delivered buffer
                if self.partial.is_some_and(|p| p.lease.epoch != epoch) {
                    self.partial = None;
                    stale += 1;
                }
                self.index = 0;
                self.epoch = epoch;
                self.part = None;
                self.consumed = None;
                self.terminal = None;
            }
            if let Some(kind) = self.shared.as_ref().unwrap().requested(epoch) {
                self.ack(kind);
                // A producer may replace while this cancellation is observed.
                // Retain a future-lease packet rather than discard its first block.
                if self.partial.is_some_and(|p| p.lease.epoch > epoch) {
                    break;
                }
                if self.partial.take().is_some() {
                    stale += 1;
                }
                self.index = 0;
                while pops < POP_BUDGET {
                    match self.ready.as_mut().unwrap().pop() {
                        Ok(packet) => {
                            pops += 1;
                            if packet.lease.epoch > epoch {
                                self.partial = Some(packet);
                                break;
                            }
                            stale += 1;
                        }
                        Err(_) => break,
                    }
                }
                break;
            }
            if written == out.len() || self.terminal.is_some() || epoch == 0 {
                break;
            }
            if self.partial.is_some_and(|p| p.lease.epoch != epoch) {
                self.partial = None;
                self.index = 0;
                stale += 1;
            }
            if self.partial.is_none() {
                if pops == POP_BUDGET {
                    break;
                }
                match self.ready.as_mut().unwrap().pop() {
                    Ok(packet) => {
                        pops += 1;
                        self.partial = Some(packet);
                        self.index = 0;
                        continue;
                    }
                    Err(_) => break,
                }
            }
            if gate & 1 == 0 {
                break;
            } // retain a matching fresh packet until admission
            let packet = self.partial.as_ref().unwrap();
            let cursor = self.consumed.unwrap_or(packet.first);
            if packet.lease.owner != self.shared.as_ref().unwrap().owner
                || packet.count > BLOCK
                || packet.first.checked_add(packet.count as u64).is_none()
                || packet.first.checked_add(self.index as u64) != Some(cursor)
                || self.part.is_some_and(|part| part != packet.lease.part)
                || (!packet.terminal && packet.count == 0)
                || (packet.terminal && packet.count != 0)
            {
                self.partial = None;
                self.ack(Terminal::Failed);
                break;
            }
            self.part = Some(packet.lease.part);
            self.consumed = Some(cursor);
            if packet.terminal {
                self.partial = None;
                self.ack(Terminal::Ended);
                break;
            }
            let count = (packet.count - self.index).min(out.len() - written);
            out[written..written + count]
                .copy_from_slice(&packet.data[self.index..self.index + count]);
            written += count;
            #[cfg(test)]
            test_hooks::run(test_hooks::Point::Copied);
            self.index += count;
            self.consumed = Some(cursor + count as u64);
            if self.index == packet.count {
                self.partial = None;
                self.index = 0;
            }
        }
        let mut dropped = false;
        if let (Some(part), Some(shared)) = (self.part, self.shared.as_ref()) {
            let progress = Progress {
                lease: Lease {
                    owner: shared.owner,
                    epoch: self.epoch,
                    part,
                },
                consumed: self.consumed,
            };
            dropped = self.progress.as_mut().unwrap().push(progress).is_err();
        }
        Ok(Report {
            lease_epoch: self.epoch,
            part: self.part,
            consumed: self.consumed,
            frames: written,
            pops,
            stale,
            terminal: self.terminal,
            receipt_dropped: dropped,
        })
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        // Publish endpoint abandonment ONLY AFTER callback shared ownership is
        // gone, so the opposite endpoint's final free remains off callback.
        drop(self.shared.take());
        drop(self.progress.take());
        drop(self.ready.take());
    }
}

// Deterministic interleaving seam, absent from non-test code. Barrier waits in
// these instrumentation hooks are NOT callback realtime/allocator acceptance.
#[cfg(test)]
pub mod test_hooks {
    use std::cell::RefCell;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Point {
        GateObserved,
        Copied,
    }
    type Hook = Box<dyn FnMut(Point)>;
    thread_local! { static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) }; }
    pub fn install(hook: impl FnMut(Point) + 'static) {
        HOOK.with(|h| {
            assert!(h.borrow().is_none());
            *h.borrow_mut() = Some(Box::new(hook));
        });
    }
    pub fn clear() {
        HOOK.with(|h| drop(h.borrow_mut().take()));
    }
    pub(super) fn run(point: Point) {
        HOOK.with(|h| {
            if let Some(hook) = h.borrow_mut().as_mut() {
                hook(point);
            }
        });
    }
}
