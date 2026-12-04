//! Process-lifetime admission for managed saved playback. No app registration.
//! Terminal uncertainty never releases admission, even after all facades drop.
use super::{
    output::{Backend, Renderer},
    source::{Catalog, Decoder},
    worker, Fault,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
    Arc, Condvar, Mutex, MutexGuard, OnceLock,
};
use std::thread::{self, ThreadId};

const BUILDING: u8 = 1;
const LIVE: u8 = 2;
const RETIRING: u8 = 3;
const RELEASED: u8 = 4;
const DECODER_HELD: u8 = 0;
const DECODER_CLOSED: u8 = 1;
const DECODER_UNKNOWN: u8 = 2;
const UNISSUED: u8 = 0;
const ISSUED: u8 = 1;
const BOUND: u8 = 2;
const ABANDONED: u8 = 3;
#[cfg(test)]
std::thread_local! {
    static BEFORE_WAIT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Idle,
    Building,
    Live,
    Retiring,
    Terminal,
}
struct State {
    next: u64,
    active: Option<u64>,
    wake: u64,
}
struct Gate {
    terminal: AtomicBool,
    phase: AtomicU8,
    state: Mutex<State>,
    wake: Condvar,
}
impl Gate {
    fn is_terminal(&self) -> bool {
        if self.state.is_poisoned() {
            self.latch();
        }
        self.terminal.load(Ordering::Acquire)
    }
    fn latch(&self) {
        self.terminal.store(true, Ordering::Release);
        self.wake.notify_all();
    }
    fn poison(&self) {
        self.terminal.store(true, Ordering::Release);
        // Synchronize with the wait predicate without touching controller
        // state. Never call while already holding this owner's state lock.
        let _guard = self.state.lock();
        self.wake.notify_all();
    }
    fn lock(&self) -> Result<MutexGuard<'_, State>, Fault> {
        self.state.lock().map_err(|_| {
            self.latch();
            Fault::Cleanup
        })
    }
}
struct Session {
    gate: Arc<Gate>,
    id: u64,
    phase: AtomicU8,
    decoder: AtomicU8,
    affinity: Mutex<Option<ThreadId>>,
    latest: AtomicU64,
    operation: AtomicU64,
    binding: AtomicU8,
}
impl Session {
    fn usable(&self) -> bool {
        !self.gate.is_terminal() && self.phase.load(Ordering::Acquire) == LIVE
    }
    fn thread(&self, bind: bool) -> Result<(), Fault> {
        let mut at = self.affinity.lock().map_err(|_| {
            self.gate.poison();
            Fault::Cleanup
        })?;
        match *at {
            Some(owner) if owner != thread::current().id() => {
                self.gate.poison();
                Err(Fault::Cleanup)
            }
            None if bind => {
                *at = Some(thread::current().id());
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
/// Historical software retirement only. Not OS quiescence or file authority.
/// No public constructor, clone, numeric conversion or release-on-Drop.
pub struct RetirementReceipt {
    session: Arc<Session>,
}
/// The one construction-time binding authority for this exact Session.
/// Dropping an unresolved permit abandons it permanently, without callbacks.
pub struct BindingPermit {
    session: Arc<Session>,
    witness: Option<BindingWitness>,
    abandon_on_drop: bool,
}
/// Read-only identity held inside a prebuilt private Store association.
/// Extracting this view cannot itself commit a binding or mint a receipt.
pub struct BindingWitness {
    session: Arc<Session>,
}
impl BindingWitness {
    /// Consume real proof, never a bool, Key, path or caller numeric identity.
    pub fn accepts(&self, receipt: RetirementReceipt) -> bool {
        self.session.binding.load(Ordering::Acquire) == BOUND
            && Arc::ptr_eq(&self.session, &receipt.session)
    }
}
impl BindingPermit {
    /// Prepare the sole view BEFORE building an immutable association. The
    /// permit remains unique authority until commit consumes it.
    pub fn take_witness(&mut self) -> Result<BindingWitness, Fault> {
        self.witness.take().ok_or(Fault::Busy)
    }
    /// The association containing this exact witness must already be built.
    /// No allocation/callback/owner lock follows the release CAS. Live acquires
    /// this latch and cannot pass an unresolved Issued binding.
    pub fn commit(mut self, witness: &BindingWitness) -> Result<(), Fault> {
        if self.witness.is_some()
            || !Arc::ptr_eq(&self.session, &witness.session)
            || self.session.phase.load(Ordering::Acquire) != BUILDING
            || self.session.gate.is_terminal()
        {
            return Err(Fault::Cleanup);
        }
        self.session
            .binding
            .compare_exchange(ISSUED, BOUND, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Fault::Cleanup)?;
        self.abandon_on_drop = false;
        Ok(())
    }
}
impl Drop for BindingPermit {
    fn drop(&mut self) {
        if self.abandon_on_drop {
            let _ = self.session.binding.compare_exchange(
                ISSUED,
                ABANDONED,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }
}
/// Internal proof returned only after successful owner-state completion. It is
/// not a public graph receipt and has no release-on-Drop behavior.
pub(super) struct FinishedSession(Arc<Session>);
impl FinishedSession {
    pub(super) fn into_receipt(self) -> RetirementReceipt {
        RetirementReceipt { session: self.0 }
    }
}

/// Read-only operation revision for the one permit-owned decoder graph.
/// It cannot publish or arm an intent, reset admission, or authorize output.
#[derive(Clone)]
pub struct OperationEpoch(Arc<Session>);
impl OperationEpoch {
    pub fn current(&self) -> Option<u64> {
        let armed = self.0.operation.load(Ordering::Acquire);
        (armed != 0 && self.0.latest.load(Ordering::Acquire) == armed && self.0.usable())
            .then_some(armed)
    }
}
#[derive(Clone)]
pub(super) struct Fence(Arc<Session>);
impl Fence {
    // Controller-only publication, while holding the existing mailbox lock.
    pub(super) fn revision(&self, version: u64) {
        self.0.latest.store(version, Ordering::Release);
    }
    // Sole worker, exact intent validated under the controller lock. Never
    // adopt the latest value on behalf of an older operation.
    pub(super) fn arm(&self, version: u64) -> Result<(), Fault> {
        if version == 0 || self.0.latest.load(Ordering::Acquire) != version || !self.usable() {
            return Err(Fault::Stale);
        }
        self.0.operation.store(version, Ordering::Release);
        Ok(())
    }
    pub(super) fn disarm(&self) {
        self.0.operation.store(0, Ordering::Release);
    }
    pub(super) fn latch(&self) {
        self.0.gate.latch();
    }
    pub(super) fn usable(&self) -> bool {
        self.0.usable()
    }
    pub(super) fn poison(&self) {
        self.0.gate.poison();
    }
    pub(super) fn terminal(&self) -> bool {
        self.0.gate.is_terminal()
    }
    pub(super) fn notify(&self) {
        if let Ok(mut state) = self.0.gate.lock() {
            if let Some(next) = state.wake.checked_add(1) {
                state.wake = next;
            } else {
                self.0.gate.latch();
            }
            self.0.gate.wake.notify_all();
        }
    }
    pub(super) fn stamp(&self) -> Result<u64, Fault> {
        Ok(self.0.gate.lock()?.wake)
    }
    pub(super) fn wait(&self, stamp: u64) -> Result<(), Fault> {
        #[cfg(test)]
        BEFORE_WAIT.with(|slot| {
            let hook = slot.borrow_mut().take();
            if let Some(hook) = hook {
                hook();
            }
        });
        let state = self.0.gate.lock()?;
        let _guard = self
            .0
            .gate
            .wake
            .wait_while(state, |s| s.wake == stamp && !self.terminal())
            .map_err(|_| {
                self.0.gate.latch();
                Fault::Cleanup
            })?;
        if self.terminal() {
            Err(Fault::Cleanup)
        } else {
            Ok(())
        }
    }
    pub(super) fn retiring(&self) {
        if self
            .0
            .phase
            .compare_exchange(LIVE, RETIRING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.0.gate.phase.store(RETIRING, Ordering::Release);
        }
    }
}
/// Non-Clone authority to construct one decoder, not a reusable path capability.
pub struct DecoderPermit {
    session: Arc<Session>,
    closed: bool,
}
impl DecoderPermit {
    /// Call outside Store locks, during the managed construction factory.
    /// Issuance serializes with live() under the existing owner-state lock.
    pub fn take_binding(&mut self) -> Result<BindingPermit, Fault> {
        let state = self.session.gate.lock()?;
        if state.active != Some(self.session.id)
            || self.session.gate.terminal.load(Ordering::Acquire)
            || self.session.phase.load(Ordering::Acquire) != BUILDING
        {
            return Err(Fault::Cleanup);
        }
        self.session
            .binding
            .compare_exchange(UNISSUED, ISSUED, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Fault::Busy)?;
        Ok(BindingPermit {
            session: self.session.clone(),
            witness: Some(BindingWitness {
                session: self.session.clone(),
            }),
            abandon_on_drop: true,
        })
    }

    /// Test-only saved-file preparation: exact Issued Session, no owner lock
    /// or thread binding. Called before the first descriptor is acquired.
    #[cfg(all(test, target_os = "macos"))]
    pub fn prepare_descriptors(&mut self, witness: &BindingWitness) -> Result<(), Fault> {
        if !self.closed
            || !Arc::ptr_eq(&self.session, &witness.session)
            || self.session.binding.load(Ordering::Acquire) != ISSUED
            || self.session.phase.load(Ordering::Acquire) != BUILDING
            || self.session.gate.is_terminal()
        {
            return Err(Fault::Cleanup);
        }
        self.closed = false;
        Ok(())
    }
    /// Identity only, not a numeric validator or a source/read authorization.
    #[cfg(all(test, target_os = "macos"))]
    pub fn descriptors_bound_to(&self, witness: &BindingWitness) -> bool {
        Arc::ptr_eq(&self.session, &witness.session)
            && self.session.binding.load(Ordering::Acquire) == BOUND
            && self.session.usable()
    }

    pub fn operation_epoch(&self) -> OperationEpoch {
        OperationEpoch(self.session.clone())
    }
    pub fn construction(&self) -> Result<(), Fault> {
        if self.session.gate.is_terminal() || self.session.phase.load(Ordering::Acquire) != BUILDING
        {
            Err(Fault::Cleanup)
        } else {
            Ok(())
        }
    }
    /// Bind native IO to its sole worker thread before acquiring any handle.
    pub fn started(&mut self) -> Result<(), Fault> {
        self.check()?;
        self.session.thread(true)?;
        self.closed = false;
        Ok(())
    }
    pub fn check(&self) -> Result<(), Fault> {
        if self.session.gate.is_terminal() {
            return Err(Fault::Cleanup);
        }
        if !self.session.usable() {
            return Err(Fault::Stale);
        }
        self.cleanup_thread()
    }
    #[cfg(target_os = "macos")]
    pub(super) fn fence(&self) -> Fence {
        Fence(self.session.clone())
    }
    /// Cleanup remains permitted after process fencing, only on the IO owner.
    pub fn cleanup_thread(&self) -> Result<(), Fault> {
        self.session.thread(false)
    }
    pub fn confirm_closed(&mut self) {
        self.closed = true;
    }
    pub fn poison(&self) {
        self.session.gate.poison();
    }
}
impl Drop for DecoderPermit {
    fn drop(&mut self) {
        if self.closed && !thread::panicking() && self.cleanup_thread().is_ok() {
            self.session
                .decoder
                .store(DECODER_CLOSED, Ordering::Release);
        } else {
            self.session
                .decoder
                .store(DECODER_UNKNOWN, Ordering::Release);
            self.poison();
        }
    }
}
pub(super) struct WorkerPermit {
    session: Arc<Session>,
    armed: bool,
}
impl WorkerPermit {
    pub(super) fn fence(&self) -> Fence {
        Fence(self.session.clone())
    }
    fn live(&self) -> Result<(), Fault> {
        let state = self.session.gate.lock()?;
        if state.active != Some(self.session.id)
            || self.session.gate.terminal.load(Ordering::Acquire)
            || self.session.phase.load(Ordering::Acquire) != BUILDING
            || self.session.decoder.load(Ordering::Acquire) != DECODER_HELD
            || self.session.binding.load(Ordering::Acquire) == ISSUED
        {
            self.session.gate.latch();
            return Err(Fault::Cleanup);
        }
        self.session.phase.store(LIVE, Ordering::Release);
        self.session.gate.phase.store(LIVE, Ordering::Release);
        Ok(())
    }
    pub(super) fn finish_thread(&self) -> Result<(), Fault> {
        self.session.thread(false)
    }
    pub(super) fn finish(mut self) -> Result<FinishedSession, Fault> {
        {
            let mut state = self.session.gate.lock()?;
            if state.active != Some(self.session.id)
                || self.session.phase.load(Ordering::Acquire) != RETIRING
                || self.session.gate.terminal.load(Ordering::Acquire)
                || self.session.decoder.load(Ordering::Acquire) != DECODER_CLOSED
            {
                return Err(Fault::Cleanup);
            }
            self.session.phase.store(RELEASED, Ordering::Release);
            state.active = None;
            self.session.gate.phase.store(0, Ordering::Release);
        }
        self.armed = false;
        Ok(FinishedSession(self.session.clone()))
    }
}
impl Drop for WorkerPermit {
    fn drop(&mut self) {
        if self.armed {
            self.session.gate.poison();
        }
    }
}

/// Only production instance is process(). Cloning never creates new admission.
#[derive(Clone)]
pub struct ProcessOwner {
    gate: Arc<Gate>,
}
pub type Adapters<C, D, R, O> = (C, D, R, O);
impl ProcessOwner {
    fn fresh() -> Self {
        Self {
            gate: Arc::new(Gate {
                terminal: AtomicBool::new(false),
                phase: AtomicU8::new(0),
                state: Mutex::new(State {
                    next: 1,
                    active: None,
                    wake: 0,
                }),
                wake: Condvar::new(),
            }),
        }
    }
    pub fn process() -> &'static Self {
        static PROCESS: OnceLock<ProcessOwner> = OnceLock::new();
        PROCESS.get_or_init(Self::fresh)
    }
    #[cfg(test)]
    pub fn isolated() -> Self {
        Self::fresh()
    }
    pub fn status(&self) -> Status {
        if self.gate.state.is_poisoned() {
            self.gate.latch();
        }
        if self.gate.terminal.load(Ordering::Acquire) {
            return Status::Terminal;
        }
        match self.gate.phase.load(Ordering::Acquire) {
            BUILDING => Status::Building,
            LIVE => Status::Live,
            RETIRING => Status::Retiring,
            _ => Status::Idle,
        }
    }
    fn reserve(&self) -> Result<(WorkerPermit, DecoderPermit), Fault> {
        let mut state = self.gate.lock()?;
        if self.gate.terminal.load(Ordering::Acquire) {
            return Err(Fault::Cleanup);
        }
        if state.active.is_some() {
            return Err(Fault::Busy);
        }
        let id = state.next;
        let Some(next) = id.checked_add(1) else {
            self.gate.latch();
            return Err(Fault::Exhausted);
        };
        state.next = next;
        state.active = Some(id);
        self.gate.phase.store(BUILDING, Ordering::Release);
        let session = Arc::new(Session {
            gate: self.gate.clone(),
            id,
            phase: AtomicU8::new(BUILDING),
            decoder: AtomicU8::new(DECODER_HELD),
            affinity: Mutex::new(None),
            latest: AtomicU64::new(0),
            operation: AtomicU64::new(0),
            binding: AtomicU8::new(UNISSUED),
        });
        Ok((
            WorkerPermit {
                session: session.clone(),
                armed: true,
            },
            DecoderPermit {
                session,
                closed: true,
            },
        ))
    }
    /// The factory is invoked only after admission, with exactly one decoder
    /// permit. Any failure/unwind after invocation is conservatively terminal.
    pub fn create<C, D, R, O, F>(&self, factory: F) -> Result<worker::Created<C, D, R, O>, Fault>
    where
        C: Catalog,
        D: Decoder,
        R: Renderer,
        O: Backend,
        F: FnOnce(DecoderPermit) -> Result<Adapters<C, D, R, O>, Fault>,
    {
        let (permit, decoder) = self.reserve()?;
        let adapters = factory(decoder)?;
        // live() checks terminal and the still-held decoder permit. No owner
        // lock spans factory, assembly, native call or destructor.
        permit.live()?;
        worker::assemble(permit, adapters)
    }
    #[cfg(test)]
    pub fn fixture(&self) -> Result<Fixture, Fault> {
        let (permit, decoder) = self.reserve()?;
        Ok(Fixture {
            permit: Some(permit),
            decoder: Some(decoder),
        })
    }
    #[cfg(test)]
    pub fn exhaust_next_for_test(&self) {
        self.gate.lock().unwrap().next = u64::MAX;
    }
    #[cfg(test)]
    pub fn poison_mutex_for_test(&self) {
        let _guard = self.gate.state.lock().unwrap();
        panic!("synthetic owner mutex poison");
    }
    #[cfg(test)]
    pub fn before_wait_for_test(hook: impl FnOnce() + 'static) {
        BEFORE_WAIT.with(|slot| {
            assert!(slot.borrow().is_none());
            *slot.borrow_mut() = Some(Box::new(hook));
        });
    }
}
/// Only for isolated synthetic decoder fixtures: no output/worker is created.
#[cfg(test)]
pub struct Fixture {
    permit: Option<WorkerPermit>,
    decoder: Option<DecoderPermit>,
}
#[cfg(test)]
impl Fixture {
    pub fn decoder(&mut self) -> Result<DecoderPermit, Fault> {
        self.decoder.take().ok_or(Fault::Busy)
    }
    pub fn activate(&self) -> Result<(), Fault> {
        self.permit.as_ref().ok_or(Fault::Cleanup)?.live()
    }
    /// Isolated direct-adapter tests have no controller/worker mailbox.
    /// This synthetic setup is absent from production builds.
    pub fn arm_for_test(&self, version: u64) -> Result<(), Fault> {
        if version == 0 {
            return Err(Fault::Invalid);
        }
        let fence = self.permit.as_ref().ok_or(Fault::Cleanup)?.fence();
        fence.revision(version);
        fence.arm(version)
    }
    pub fn finish(mut self) -> Result<(), Fault> {
        let permit = self.permit.take().ok_or(Fault::Cleanup)?;
        permit.fence().retiring();
        permit.finish_thread()?;
        permit.finish().map(drop)
    }
}
