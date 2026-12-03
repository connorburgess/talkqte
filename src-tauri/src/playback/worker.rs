//! The intended product worker: bounded mailbox, trait IO outside locks, one
//! paired core and renderer, one output lease. No actual adapters or app wiring.
use super::owner::{Adapters, RetirementReceipt, WorkerPermit};
use super::{
    controller::{Controller, Intent, IntentKind, Owner, Phase, Request, Timeline},
    core, handoff,
    output::{
        Backend, Drain, Mapping, Prepared, RenderRequest, Renderer, Stopped, TerminalMapping,
    },
    source::{Catalog, Decoder, Read, Ticket},
    Fault,
};
use std::sync::Arc;
const READ: usize = 512;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Idle,
    Opened,
    Prepared,
    Buffered,
    Advanced,
    Ended,
    Stopping,
    Retired,
    Stale,
    Failed(Fault),
}
struct Run {
    intent: Intent,
    ticket: Ticket,
    request: Request,
    target: core::Target,
    tracks: Vec<core::Track>,
    token: core::Token,
    lease: handoff::Lease,
    mapping: Option<Mapping>,
    ready: bool,
    next: [u64; 2],
    eof: [bool; 2],
    rendered_source: u64,
    input_len: usize,
    input_at: usize,
    terminal: Option<(u64, core::End)>,
    terminal_map: Option<TerminalMapping>,
    marker: bool,
}
pub struct Worker<C: Catalog, D: Decoder, R: Renderer, O: Backend> {
    permit: Option<WorkerPermit>,
    shared: Arc<super::controller::Shared>,
    output: handoff::Worker,
    core: core::Transport,
    catalog: Option<C>,
    decoder: Option<D>,
    renderer: Option<R>,
    backend: Option<O>,
    opened: Option<(Owner, Ticket)>,
    run: Option<Run>,
    software_lease: Option<handoff::Lease>,
    pending: Option<Intent>,
    pairs: core::PullBuffer,
    scratch: [f32; READ],
    converted: [handoff::Frame; handoff::BLOCK],
    converted_len: usize,
    resources: bool,
    shutdown: bool,
    retired: bool,
    failed: Option<(u64, Fault)>,
}
pub type Created<C, D, R, O> = (Controller, Worker<C, D, R, O>, handoff::Output);

pub(super) fn assemble<C: Catalog, D: Decoder, R: Renderer, O: Backend>(
    permit: WorkerPermit,
    adapters: Adapters<C, D, R, O>,
) -> Result<Created<C, D, R, O>, Fault> {
    let (catalog, decoder, renderer, backend) = adapters;
    let id = Controller::claim_id()?;
    let core = core::Transport::new().map_err(|_| Fault::Exhausted)?;
    let admission = handoff::Admission::new();
    let (output, callback, control) = admission.open().map_err(|_| Fault::Exhausted)?;
    let controller = Controller::create(id, admission, control, permit.fence());
    let worker = Worker {
        permit: Some(permit),
        shared: controller.shared.clone(),
        output,
        core,
        catalog: Some(catalog),
        decoder: Some(decoder),
        renderer: Some(renderer),
        backend: Some(backend),
        opened: None,
        run: None,
        software_lease: None,
        pending: None,
        pairs: [[0.; 2]; core::MAX_PULL_FRAMES],
        scratch: [0.; READ],
        converted: [[0.; 2]; handoff::BLOCK],
        converted_len: 0,
        resources: false,
        shutdown: false,
        retired: false,
        failed: None,
    };
    Ok((controller, worker, callback))
}
fn index(t: core::Track) -> usize {
    match t {
        core::Track::Microphone => 0,
        core::Track::Call => 1,
    }
}
impl<C: Catalog, D: Decoder, R: Renderer, O: Backend> Worker<C, D, R, O> {
    fn current(&self, v: u64) -> bool {
        if !self.shared.fence.usable() {
            return false;
        }
        self.shared
            .state
            .lock()
            .is_ok_and(|s| !s.closed && s.phase != Phase::Quarantined && s.version == v)
    }
    fn publish(&self, v: u64, phase: Phase, fault: Option<Fault>) {
        if let Ok(mut s) = self.shared.state.lock() {
            if s.version == v
                && !s.closed
                && !self.shared.fence.terminal()
                && s.phase != Phase::Quarantined
            {
                s.phase = phase;
                s.fault = fault;
                if phase == Phase::Failed {
                    s.turn = None;
                    s.timeline = None;
                }
            }
        }
    }
    fn fence_failure(&self) {
        // Neither the process latch nor software withdrawal depends on a
        // healthy controller lock. Withdraw before any potentially blocking
        // notification/state publication; already-copied frames are not recalled.
        self.shared.fence.latch();
        if let Some(lease) = self.software_lease {
            let _ = self.output.fail(lease);
        }
        self.shared.fence.poison();
    }
    fn quarantine(&self, fault: Fault) {
        self.fence_failure();
        if let Ok(mut s) = self.shared.state.lock() {
            if let Some(l) = s.lease {
                let _ = s.control.cancel(l);
            }
            s.closed = true;
            s.phase = Phase::Quarantined;
            s.fault = Some(fault);
            s.pending = None;
            s.timeline = None;
            s.turn = None;
        }
    }
    fn cleanup(&mut self) -> Result<bool, Fault> {
        self.shared.fence.disarm();
        if let Some(r) = &self.run {
            let _ = self.core.cancel(r.token);
            let ended = self
                .shared
                .state
                .lock()
                .is_ok_and(|s| s.control.terminal(r.lease) == Some(handoff::Terminal::Ended));
            if !ended {
                let _ = self.output.fail(r.lease);
            }
        }
        if self.resources {
            match self.backend.as_mut().unwrap().stop() {
                Stopped::Pending => return Ok(false),
                Stopped::Unconfirmed => {
                    self.quarantine(Fault::Cleanup);
                    return Err(Fault::Cleanup);
                }
                Stopped::Confirmed => (),
            }
            let decoder = self.decoder.as_mut().unwrap().close();
            if decoder.is_err() {
                self.quarantine(Fault::Cleanup);
            }
            let renderer = self.renderer.as_mut().unwrap().close();
            if renderer.is_err() {
                self.quarantine(Fault::Cleanup);
            }
            if decoder.is_err() || renderer.is_err() {
                return Err(Fault::Cleanup);
            }
        }
        self.resources = false;
        self.run = None;
        self.converted_len = 0;
        Ok(true)
    }
    fn fail(&mut self, v: u64, fault: Fault) -> Step {
        if fault == Fault::Cleanup {
            self.quarantine(fault);
            return Step::Failed(fault);
        }
        self.failed = Some((v, fault));
        self.poll_failure()
    }
    fn poll_failure(&mut self) -> Step {
        let (v, fault) = self.failed.unwrap();
        match self.cleanup() {
            Ok(true) => {
                self.failed = None;
                self.publish(v, Phase::Failed, Some(fault));
                Step::Failed(fault)
            }
            Ok(false) => {
                self.publish(v, Phase::Stopping, Some(fault));
                Step::Stopping
            }
            Err(e) => Step::Failed(e),
        }
    }
    fn resolve(&mut self, intent: Intent) -> Result<Ticket, Fault> {
        let key = intent.key.ok_or(Fault::Invalid)?;
        let ticket = if let Some((owner, ticket)) = &self.opened {
            if Some(*owner) == intent.owner
                && ticket.key() == key
                && self.catalog.as_mut().unwrap().current(ticket)
            {
                ticket.clone()
            } else {
                self.catalog.as_mut().unwrap().resolve(key)?
            }
        } else {
            self.catalog.as_mut().unwrap().resolve(key)?
        };
        if ticket.key() != key || !self.catalog.as_mut().unwrap().current(&ticket) {
            return Err(Fault::CatalogChanged);
        }
        Ok(ticket)
    }
    fn begin(
        &mut self,
        intent: Intent,
        ticket: Ticket,
        request: Request,
        target: core::Target,
    ) -> Result<(), Fault> {
        let part = ticket.part(target.part)?;
        let tracks: Vec<_> = part
            .tracks()
            .iter()
            .copied()
            .filter(|t| {
                request.choice == super::controller::Choice::Both
                    || matches!(
                        (request.choice, t),
                        (
                            super::controller::Choice::Microphone,
                            core::Track::Microphone
                        ) | (super::controller::Choice::Call, core::Track::Call)
                    )
            })
            .collect();
        let lead = *tracks.first().ok_or(Fault::MissingSource)?;
        let selected = if tracks.len() == 2 {
            core::Selection::Both
        } else {
            match lead {
                core::Track::Microphone => core::Selection::Microphone,
                core::Track::Call => core::Selection::Call,
            }
        };
        let end = request
            .end_ms
            .map(|e| core::local_frame(e, target.offset_ms).map_err(|_| Fault::Mapping))
            .transpose()?;
        let token = self
            .core
            .begin(core::Start {
                part: target.part,
                frame: target.frame,
                selected,
                lead,
                turn_end: end,
            })
            .map_err(|_| Fault::Invalid)?;
        let lease = self
            .output
            .begin(target.part, 0)
            .map_err(|_| Fault::Exhausted)?;
        self.software_lease = Some(lease);
        {
            let mut s = self.shared.state.lock().map_err(|_| Fault::Busy)?;
            if s.version != intent.version || s.closed || self.shared.fence.terminal() {
                return Err(Fault::Stale);
            }
            s.lease = Some(lease);
        }
        self.run = Some(Run {
            intent,
            ticket,
            request,
            target,
            tracks,
            token,
            lease,
            mapping: None,
            ready: false,
            next: [target.frame; 2],
            eof: [false; 2],
            rendered_source: target.frame,
            input_len: 0,
            input_at: 0,
            terminal: None,
            terminal_map: None,
            marker: false,
        });
        self.resources = true;
        let r = self.run.as_ref().unwrap();
        {
            let s = self.shared.state.lock().map_err(|_| Fault::Busy)?;
            if s.version != intent.version || s.owner != intent.owner || s.closed {
                return Err(Fault::Stale);
            }
            self.shared.fence.arm(intent.version)?;
        }
        self.decoder
            .as_mut()
            .unwrap()
            .begin(&r.ticket, target.part, &r.tracks, target.frame)?;
        if !self.current(intent.version) {
            return Err(Fault::Stale);
        }
        let mapping = self.renderer.as_mut().unwrap().begin(RenderRequest {
            part: target.part,
            source_start: target.frame,
            exclusive_source_end: end,
        })?;
        if mapping.source_start() != target.frame || mapping.output_start() != 0 {
            return Err(Fault::Mapping);
        }
        self.run.as_mut().unwrap().mapping = Some(mapping);
        if !self.current(intent.version) {
            return Err(Fault::Stale);
        }
        let ready = self.backend.as_mut().unwrap().prepare(mapping)? == Prepared::Ready;
        self.run.as_mut().unwrap().ready = ready;
        if !self.current(intent.version) {
            return Err(Fault::Stale);
        }
        let mut s = self.shared.state.lock().map_err(|_| Fault::Busy)?;
        if s.version != intent.version || s.closed || self.shared.fence.terminal() {
            return Err(Fault::Stale);
        }
        s.timeline = Some(Timeline {
            owner: intent.owner.unwrap(),
            lease,
            mapping,
            offset: target.offset_ms,
        });
        s.retiring = None;
        s.position =
            core::position_ms(target.offset_ms, target.frame).map_err(|_| Fault::Mapping)?;
        s.turn = request.turn;
        Ok(())
    }
    /// At most one intent + bounded reads/render/queue insertion per step. This
    /// method runs on the sole IO worker, never the output callback.
    pub fn step(&mut self) -> Step {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.step_inner()));
        let step = match result {
            Ok(step) => step,
            Err(payload) => {
                // A caller may catch a Rust adapter panic and retain this
                // worker. Fence before propagating it; never turn it into a
                // successful step or silently swallow the original failure.
                self.fence_failure();
                std::panic::resume_unwind(payload)
            }
        };
        // This is an exit fence for EVERY return, including a private Stale or
        // Buffered result after a synchronous adapter call. Do not defer poison
        // discovered during that call until the next public step/snapshot.
        if self.shared.fence.terminal() || self.shared.state.is_poisoned() {
            self.fence_failure();
            Step::Failed(Fault::Cleanup)
        } else {
            step
        }
    }
    fn step_inner(&mut self) -> Step {
        if self.shared.fence.terminal() {
            self.fence_failure();
            return Step::Failed(Fault::Cleanup);
        }
        if self.retired {
            return Step::Retired;
        }
        let incoming = {
            let mut s = match self.shared.state.lock() {
                Ok(s) => s,
                Err(_) => {
                    self.fence_failure();
                    return Step::Failed(Fault::Cleanup);
                }
            };
            if s.phase == Phase::Quarantined || self.shared.fence.terminal() {
                self.fence_failure();
                return Step::Failed(Fault::Cleanup);
            }
            s.pending.take()
        };
        if let Some(intent) = incoming {
            self.pending = Some(intent);
        }
        if let Some(intent) = self.pending {
            match self.cleanup() {
                Ok(false) => return Step::Stopping,
                Err(e) => return Step::Failed(e),
                Ok(true) => (),
            }
            self.pending = None;
            self.failed = None;
            if matches!(intent.kind, IntentKind::Shutdown) {
                self.shutdown = true;
            } else if !self.current(intent.version) {
                return Step::Stale;
            } else {
                match intent.kind {
                    IntentKind::Open => {
                        let ticket = match self.resolve(intent) {
                            Ok(t) => t,
                            Err(e) => return self.fail(intent.version, e),
                        };
                        if !self.current(intent.version) {
                            return Step::Stale;
                        }
                        self.opened = Some((intent.owner.unwrap(), ticket));
                        self.publish(intent.version, Phase::Ready, None);
                        return Step::Opened;
                    }
                    IntentKind::Apply(request) => {
                        let ticket = match self.resolve(intent) {
                            Ok(t) => t,
                            Err(e) => return self.fail(intent.version, e),
                        };
                        if !self.current(intent.version) {
                            return Step::Stale;
                        }
                        let target = match core::plan_part(&ticket.planner(), request.at_ms) {
                            Ok(Some(t)) => t,
                            _ => return self.fail(intent.version, Fault::MissingSource),
                        };
                        self.opened = Some((intent.owner.unwrap(), ticket.clone()));
                        if let Err(e) = self.begin(intent, ticket, request, target) {
                            if e == Fault::Stale {
                                let _ = self.cleanup();
                                return Step::Stale;
                            }
                            return self.fail(intent.version, e);
                        }
                        return Step::Prepared;
                    }
                    IntentKind::Pause => {
                        self.publish(intent.version, Phase::Paused, None);
                        return Step::Idle;
                    }
                    IntentKind::Release => {
                        self.opened = None;
                        self.publish(intent.version, Phase::Released, None);
                        return Step::Idle;
                    }
                    IntentKind::Shutdown => unreachable!(),
                }
            }
        }
        if self.shutdown {
            match self.backend.as_mut().unwrap().retire() {
                Stopped::Pending => return Step::Stopping,
                Stopped::Unconfirmed => {
                    self.quarantine(Fault::Cleanup);
                    return Step::Failed(Fault::Cleanup);
                }
                Stopped::Confirmed => (),
            }
            if !self.output.try_retire() {
                return Step::Stopping;
            }
            let mut s = self.shared.state.lock().unwrap();
            if !s.control.try_retire() {
                return Step::Stopping;
            }
            s.phase = Phase::Retired;
            s.timeline = None;
            self.retired = true;
            return Step::Retired;
        }
        if self.failed.is_some() {
            return self.poll_failure();
        }
        let Some(v) = self.run.as_ref().map(|r| r.intent.version) else {
            return Step::Idle;
        };
        if !self.current(v) {
            return match self.cleanup() {
                Ok(true) => Step::Stale,
                Ok(false) => Step::Stopping,
                Err(e) => Step::Failed(e),
            };
        }
        match self.feed() {
            Ok(step) => step,
            Err(e) => self.fail(v, e),
        }
    }
    fn feed(&mut self) -> Result<Step, Fault> {
        let v = self.run.as_ref().unwrap().intent.version;
        if !self.run.as_ref().unwrap().ready {
            let m = self.run.as_ref().unwrap().mapping.unwrap();
            let ready = self.backend.as_mut().unwrap().prepare(m)? == Prepared::Ready;
            if !self.current(v) {
                return Ok(Step::Stale);
            }
            self.run.as_mut().unwrap().ready = ready;
            if !ready {
                return Ok(Step::Buffered);
            }
        }
        if self.run.as_ref().unwrap().marker {
            return self.after_terminal();
        }
        if self.converted_len > 0 {
            return self.flush();
        }
        let r = self.run.as_mut().unwrap();
        if r.input_at == r.input_len && r.terminal.is_none() {
            for &track in &r.tracks {
                let i = index(track);
                if r.eof[i] || self.core.buffered_frames(track) >= handoff::BLOCK {
                    continue;
                }
                let read =
                    self.decoder
                        .as_mut()
                        .unwrap()
                        .read(track, r.next[i], &mut self.scratch)?;
                // No controller lock across decoder work; stale return stays unqueued.
                if !self
                    .shared
                    .state
                    .lock()
                    .is_ok_and(|s| !s.closed && !self.shared.fence.terminal() && s.version == v)
                {
                    return Ok(Step::Stale);
                }
                match read {
                    Read::Pending => (),
                    Read::Frames { count, eof } => {
                        if count > READ || (count == 0 && !eof) {
                            return Err(Fault::Decoder);
                        }
                        let next = r.next[i].checked_add(count as u64).ok_or(Fault::Mapping)?;
                        if count > 0 {
                            self.core
                                .push(r.token, track, r.next[i], &self.scratch[..count])
                                .map_err(|_| Fault::Decoder)?;
                        }
                        r.next[i] = next;
                        if eof {
                            self.core
                                .eof(r.token, track, next)
                                .map_err(|_| Fault::Decoder)?;
                            r.eof[i] = true;
                        }
                    }
                }
            }
            let report = self
                .core
                .pull(&mut self.pairs, handoff::BLOCK)
                .map_err(|_| Fault::Decoder)?;
            r.input_len = report.frames;
            r.input_at = 0;
            if let Some(reason) = report.end {
                r.terminal = Some((report.position, reason));
            }
        }
        if r.input_at < r.input_len {
            let converted = self
                .renderer
                .as_mut()
                .unwrap()
                .process(&self.pairs[r.input_at..r.input_len], &mut self.converted)?;
            if converted.input_used > r.input_len - r.input_at
                || converted.output_written > handoff::BLOCK
            {
                return Err(Fault::Renderer);
            }
            r.input_at += converted.input_used;
            r.rendered_source = r
                .rendered_source
                .checked_add(converted.input_used as u64)
                .ok_or(Fault::Mapping)?;
            self.converted_len = converted.output_written;
            if !self.current(v) {
                self.converted_len = 0;
                return Ok(Step::Stale);
            }
            if self.converted_len > 0 {
                return self.flush();
            }
            return Ok(Step::Buffered);
        }
        if let Some((end, reason)) = r.terminal {
            if r.terminal_map.is_none() {
                let Drain {
                    output_written,
                    terminal,
                } = self
                    .renderer
                    .as_mut()
                    .unwrap()
                    .drain(end, reason, &mut self.converted)?;
                if output_written > handoff::BLOCK {
                    return Err(Fault::Renderer);
                }
                if let Some(t) = terminal {
                    if t.source_end != end
                        || t.reason != reason
                        || r.mapping.unwrap().source_at(t.output_end)? != end
                    {
                        return Err(Fault::Mapping);
                    }
                    r.terminal_map = Some(t);
                }
                self.converted_len = output_written;
                if !self.current(v) {
                    self.converted_len = 0;
                    return Ok(Step::Stale);
                }
                if self.converted_len > 0 {
                    return self.flush();
                }
            }
            if let Some(t) = self.run.as_ref().unwrap().terminal_map {
                let r = self.run.as_ref().unwrap();
                if self
                    .output
                    .prepared_cursor(r.lease)
                    .map_err(|_| Fault::Stale)?
                    != t.output_end
                {
                    return Err(Fault::Mapping);
                }
                if !self.catalog.as_mut().unwrap().current(&r.ticket) {
                    return Err(Fault::CatalogChanged);
                }
                let mut s = self.shared.state.lock().map_err(|_| Fault::Busy)?;
                if s.version != v || s.closed || self.shared.fence.terminal() {
                    return Ok(Step::Stale);
                }
                match self.output.finish(r.lease) {
                    Ok(()) => (),
                    Err(handoff::Error::Full) => return Ok(Step::Buffered),
                    Err(_) => return Err(Fault::Stale),
                }
                // An empty decoded span still needs an admitted terminal marker.
                // Serialize admission with intent withdrawal, just like data.
                s.control.admit(r.lease).map_err(|_| Fault::Stale)?;
                s.phase = Phase::Active;
                self.run.as_mut().unwrap().marker = true;
            }
        }
        Ok(Step::Buffered)
    }
    fn flush(&mut self) -> Result<Step, Fault> {
        let r = self.run.as_ref().unwrap();
        let v = r.intent.version;
        if !self.catalog.as_mut().unwrap().current(&r.ticket) {
            return Err(Fault::CatalogChanged);
        }
        let end = self
            .output
            .prepared_cursor(r.lease)
            .map_err(|_| Fault::Stale)?
            .checked_add(self.converted_len as u64)
            .ok_or(Fault::Mapping)?;
        if r.mapping.unwrap().source_at(end)? > r.rendered_source {
            return Err(Fault::Mapping);
        }
        if r.mapping.unwrap().limit().is_some_and(|limit| end > limit) {
            return Err(Fault::Mapping);
        }
        let mut s = self.shared.state.lock().map_err(|_| Fault::Busy)?;
        if s.version != v || s.closed || self.shared.fence.terminal() {
            self.converted_len = 0;
            return Ok(Step::Stale);
        }
        match self
            .output
            .push(r.lease, &self.converted[..self.converted_len])
        {
            Ok(()) => (),
            Err(handoff::Error::Full) => return Ok(Step::Buffered),
            Err(_) => return Err(Fault::Renderer),
        }
        self.converted_len = 0;
        s.control.admit(r.lease).map_err(|_| Fault::Stale)?;
        s.phase = Phase::Active;
        Ok(Step::Advanced)
    }
    fn after_terminal(&mut self) -> Result<Step, Fault> {
        let r = self.run.as_ref().unwrap();
        let Some(ack) = self
            .shared
            .state
            .lock()
            .map_err(|_| Fault::Busy)?
            .control
            .terminal(r.lease)
        else {
            return Ok(Step::Buffered);
        };
        if ack != handoff::Terminal::Ended {
            return Ok(Step::Stale);
        }
        let terminal = r.terminal_map.ok_or(Fault::Mapping)?;
        let v = r.intent.version;
        let next = if terminal.reason == core::End::LeadEof {
            core::next_part(&r.ticket.planner(), r.target.part, r.request.end_ms)
                .map_err(|_| Fault::Mapping)?
        } else {
            None
        };
        let intent = r.intent;
        let ticket = r.ticket.clone();
        let request = r.request;
        let position = core::position_ms(r.target.offset_ms, terminal.source_end)
            .map_err(|_| Fault::Mapping)?;
        if !self.catalog.as_mut().unwrap().current(&ticket) {
            return Err(Fault::CatalogChanged);
        }
        if !self.cleanup()? {
            return Ok(Step::Stopping);
        }
        if !self.current(v) {
            return Ok(Step::Stale);
        }
        if let Some(target) = next {
            self.begin(intent, ticket, request, target)?;
            return Ok(Step::Prepared);
        }
        let mut s = self.shared.state.lock().map_err(|_| Fault::Busy)?;
        if s.version == v && !s.closed && !self.shared.fence.terminal() {
            s.position = position;
            s.phase = Phase::Ended;
            s.turn = None;
            s.timeline = None;
        }
        Ok(Step::Ended)
    }
    /// Optional blocking wait for the product IO worker loop; callback never calls.
    pub fn wait_for_intent(&self) -> Result<(), Fault> {
        if self.run.is_some() || self.pending.is_some() || self.failed.is_some() {
            return Err(Fault::Busy);
        }
        let stamp = self.shared.fence.stamp()?;
        {
            let s = self.shared.state.lock().map_err(|_| {
                self.shared.fence.poison();
                Fault::Cleanup
            })?;
            if s.pending.is_some() || s.closed {
                return Ok(());
            }
        }
        // No owner lock overlaps a controller lock. Queue notifications and
        // terminal poisoning use the same owner predicate, preventing lost wake.
        self.shared.fence.wait(stamp)
    }
    /// Consume the retired graph. Every adapter and the worker's remaining
    /// fields are destroyed before the process reservation is released.
    pub fn finish_retirement(mut self) -> Result<RetirementReceipt, Fault> {
        if !self.retired || self.shared.fence.terminal() {
            self.quarantine(Fault::Cleanup);
            return Err(Fault::Cleanup);
        }
        self.permit
            .as_ref()
            .ok_or(Fault::Cleanup)?
            .finish_thread()?;
        drop(self.backend.take());
        drop(self.renderer.take());
        drop(self.decoder.take());
        drop(self.catalog.take());
        let permit = self.permit.take().ok_or(Fault::Cleanup)?;
        drop(self);
        let finished = permit.finish()?;
        Ok(finished.into_receipt())
    }
}
impl<C: Catalog, D: Decoder, R: Renderer, O: Backend> Drop for Worker<C, D, R, O> {
    fn drop(&mut self) {
        if self.permit.is_some() {
            self.quarantine(Fault::Cleanup);
            // Retain one unconfirmed graph. The controller stays closed; native
            // ownership cannot be freed merely because its worker was dropped.
            std::mem::forget(self.catalog.take());
            std::mem::forget(self.decoder.take());
            std::mem::forget(self.renderer.take());
            std::mem::forget(self.backend.take());
        }
    }
}
