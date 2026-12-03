//! Process-owner/sequence intent mailbox. No IPC or app lifecycle registration.
use super::{core, handoff, output::Mapping, owner::Fence, source::Key, Fault};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
pub const MAX_RETIRED_NONCES: usize = 1024;
static NEXT_CONTROLLER: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    controller: u64,
    generation: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Microphone,
    Call,
    Both,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub at_ms: u64,
    pub choice: Choice,
    pub end_ms: Option<u64>,
    pub turn: Option<u64>,
}
impl Request {
    pub fn validated(
        at_ms: u64,
        choice: Choice,
        end_ms: Option<u64>,
        turn: Option<u64>,
    ) -> Result<Self, Fault> {
        core::local_frame(at_ms, 0).map_err(|_| Fault::Invalid)?;
        if let Some(end) = end_ms {
            if end <= at_ms {
                return Err(Fault::Invalid);
            }
            core::local_frame(end, 0).map_err(|_| Fault::Invalid)?;
        }
        if turn == Some(0) {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            at_ms,
            choice,
            end_ms,
            turn,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Opening,
    Ready,
    Preparing,
    Active,
    Stopping,
    Paused,
    Released,
    Ended,
    Failed,
    Quarantined,
    Retired,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub controller: u64,
    pub owner: Option<Owner>,
    pub sequence: u64,
    pub phase: Phase,
    pub position_ms: u64,
    pub active_turn: Option<u64>,
    pub fault: Option<Fault>,
    pub native_available: bool,
}
#[derive(Clone, Copy)]
pub(super) enum IntentKind {
    Open,
    Apply(Request),
    Pause,
    Release,
    Shutdown,
}
#[derive(Clone, Copy)]
pub(super) struct Intent {
    pub version: u64,
    pub owner: Option<Owner>,
    pub key: Option<Key>,
    pub kind: IntentKind,
}
#[derive(Clone, Copy)]
pub(super) struct Timeline {
    pub owner: Owner,
    pub lease: handoff::Lease,
    pub mapping: Mapping,
    pub offset: u64,
}
pub(super) struct State {
    pub id: u64,
    pub owner: Option<Owner>,
    pub nonce: Option<u64>,
    pub generation: u64,
    pub sequence: u64,
    pub version: u64,
    pub key: Option<Key>,
    pub pending: Option<Intent>,
    pub phase: Phase,
    pub position: u64,
    pub turn: Option<u64>,
    pub fault: Option<Fault>,
    pub lease: Option<handoff::Lease>,
    pub timeline: Option<Timeline>,
    pub retiring: Option<Timeline>,
    pub control: handoff::Control,
    pub closed: bool,
    fence: Fence,
    retired: HashSet<u64>,
}
impl State {
    fn usable(&self) -> Result<(), Fault> {
        if self.closed || self.phase == Phase::Quarantined || !self.fence.usable() {
            Err(Fault::Busy)
        } else {
            Ok(())
        }
    }
    fn nonce(&mut self, nonce: u64) -> Result<(), Fault> {
        if nonce == 0 {
            return Err(Fault::Invalid);
        }
        if !self.retired.contains(&nonce) {
            if self.retired.len() == MAX_RETIRED_NONCES {
                return Err(Fault::Exhausted);
            }
            self.retired.insert(nonce);
        }
        Ok(())
    }
    fn exhaust(&mut self) {
        self.fence.poison();
        if let Some(lease) = self.lease {
            let _ = self.control.cancel(lease);
        }
        self.closed = true;
        self.phase = Phase::Quarantined;
        self.fault = Some(Fault::Exhausted);
        self.pending = None;
        self.timeline = None;
        self.turn = None;
    }
    fn position_from(&mut self, t: Timeline, at: u64) -> Result<(), Fault> {
        let position = t
            .mapping
            .source_at(at)
            .and_then(|frame| core::position_ms(t.offset, frame).map_err(|_| Fault::Mapping));
        match position {
            Ok(position) => {
                self.position = position;
                Ok(())
            }
            Err(fault) => {
                self.exhaust();
                self.fault = Some(fault);
                Err(fault)
            }
        }
    }
    fn queue(&mut self, kind: IntentKind) -> Result<(), Fault> {
        let Some(next) = self.version.checked_add(1) else {
            self.exhaust();
            return Err(Fault::Exhausted);
        };
        if let Some(progress) = self.control.progress() {
            if let (Some(t), Some(at)) = (self.timeline, progress.consumed) {
                if t.lease == progress.lease {
                    self.position_from(t, at)?;
                }
            }
        }
        if let Some(lease) = self.lease {
            let _ = self.control.cancel(lease);
        }
        self.version = next;
        self.fence.revision(next);
        self.pending = Some(Intent {
            version: next,
            owner: self.owner,
            key: self.key,
            kind,
        });
        if self.timeline.is_some() {
            self.retiring = self.timeline.take();
        }
        self.turn = None;
        self.fault = None;
        Ok(())
    }
    fn sequence(&mut self, owner: Owner, sequence: u64) -> Result<(), Fault> {
        self.usable()?;
        if self.owner != Some(owner) || sequence <= self.sequence {
            return Err(Fault::Stale);
        }
        self.sequence = sequence;
        Ok(())
    }
}
pub(super) struct Shared {
    pub fence: Fence,
    pub state: Mutex<State>,
    pub _admission: handoff::Admission,
}
impl Shared {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, State>, Fault> {
        self.state.lock().map_err(|_| {
            self.fence.poison();
            Fault::Busy
        })
    }
}
#[derive(Clone)]
pub struct Controller {
    pub(super) shared: Arc<Shared>,
}
impl Controller {
    #[cfg(test)]
    pub fn poison_state_for_test(&self) {
        let _guard = self.shared.state.lock().unwrap();
        panic!("synthetic controller mutex poison");
    }
    #[cfg(test)]
    pub fn exhaust_revision_for_test(&self) {
        let mut s = self.shared.state.lock().unwrap();
        s.version = u64::MAX;
        s.fence.revision(u64::MAX);
    }
    pub(super) fn claim_id() -> Result<u64, Fault> {
        NEXT_CONTROLLER
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| Fault::Exhausted)
    }
    pub(super) fn create(
        id: u64,
        admission: handoff::Admission,
        control: handoff::Control,
        fence: Fence,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                fence: fence.clone(),
                state: Mutex::new(State {
                    id,
                    owner: None,
                    nonce: None,
                    generation: 0,
                    sequence: 0,
                    version: 0,
                    key: None,
                    pending: None,
                    phase: Phase::Idle,
                    position: 0,
                    turn: None,
                    fault: None,
                    lease: None,
                    timeline: None,
                    retiring: None,
                    control,
                    closed: false,
                    fence,
                    retired: HashSet::new(),
                }),
                _admission: admission,
            }),
        }
    }
    pub fn open(&self, nonce: u64, key: Key) -> Result<Owner, Fault> {
        let mut s = self.shared.lock()?;
        s.usable()?;
        if nonce == 0 || s.retired.contains(&nonce) {
            return Err(Fault::Stale);
        }
        let Some(generation) = s.generation.checked_add(1) else {
            s.exhaust();
            return Err(Fault::Exhausted);
        };
        s.nonce(nonce)?;
        let owner = Owner {
            controller: s.id,
            generation,
        };
        s.generation = generation;
        s.owner = Some(owner);
        s.nonce = Some(nonce);
        s.key = Some(key);
        s.sequence = 0;
        s.queue(IntentKind::Open)?;
        s.position = 0;
        s.phase = Phase::Opening;
        self.shared.fence.notify();
        Ok(owner)
    }
    pub fn cancel_open(&self, nonce: u64) -> Result<(), Fault> {
        let mut s = self.shared.lock()?;
        s.usable()?;
        s.nonce(nonce)?;
        if s.nonce == Some(nonce) {
            s.queue(IntentKind::Release)?;
            s.owner = None;
            s.nonce = None;
            s.phase = Phase::Stopping;
            self.shared.fence.notify();
        }
        Ok(())
    }
    pub fn apply(&self, owner: Owner, sequence: u64, request: Request) -> Result<(), Fault> {
        // Revalidate even a directly constructed Rust request before reserving.
        Request::validated(request.at_ms, request.choice, request.end_ms, request.turn)?;
        let mut s = self.shared.lock()?;
        s.sequence(owner, sequence)?;
        s.queue(IntentKind::Apply(request))?;
        s.phase = Phase::Preparing;
        self.shared.fence.notify();
        Ok(())
    }
    pub fn pause(&self, owner: Owner, sequence: u64) -> Result<(), Fault> {
        let mut s = self.shared.lock()?;
        s.sequence(owner, sequence)?;
        s.queue(IntentKind::Pause)?;
        s.phase = Phase::Stopping;
        self.shared.fence.notify();
        Ok(())
    }
    pub fn release(&self, owner: Owner) -> Result<(), Fault> {
        let mut s = self.shared.lock()?;
        s.usable()?;
        if s.owner != Some(owner) {
            return Err(Fault::Stale);
        }
        s.queue(IntentKind::Release)?;
        s.owner = None;
        s.nonce = None;
        s.phase = Phase::Stopping;
        self.shared.fence.notify();
        Ok(())
    }
    pub fn shutdown(&self) -> Result<(), Fault> {
        let mut s = self.shared.lock()?;
        s.usable()?;
        s.queue(IntentKind::Shutdown)?;
        s.closed = true;
        s.fence.retiring();
        s.phase = Phase::Stopping;
        self.shared.fence.notify();
        Ok(())
    }
    pub fn snapshot(&self) -> Result<Snapshot, Fault> {
        let mut s = self.shared.lock()?;
        if self.shared.fence.terminal() {
            if let Some(lease) = s.lease {
                let _ = s.control.cancel(lease);
            }
            s.closed = true;
            if s.phase != Phase::Quarantined {
                s.fault = Some(Fault::Cleanup);
            }
            s.phase = Phase::Quarantined;
            s.pending = None;
            s.timeline = None;
            s.turn = None;
        }
        if let Some(progress) = s.control.progress() {
            let timeline = s
                .timeline
                .filter(|t| t.lease == progress.lease)
                .or_else(|| {
                    s.retiring.filter(|t| {
                        t.lease == progress.lease
                            && s.owner == Some(t.owner)
                            && matches!(s.phase, Phase::Stopping | Phase::Paused)
                    })
                });
            if let (Some(t), Some(at)) = (timeline, progress.consumed) {
                s.position_from(t, at)?;
            }
        }
        Ok(Snapshot {
            controller: s.id,
            owner: s.owner,
            sequence: s.sequence,
            phase: s.phase,
            position_ms: s.position,
            active_turn: s.turn,
            fault: s.fault,
            native_available: false,
        })
    }
}
