//! Actual managed saved-playback boundary with bounded fake adapters. No SDK.
#[path = "../src/playback/mod.rs"]
pub mod playback;
use playback::{
    controller::{Choice, Controller, Phase, Request},
    core::{End, Track},
    handoff,
    output::{
        Backend, Converted, Drain, Mapping, Prepared, RenderRequest, Renderer, Stopped,
        TerminalMapping,
    },
    owner::{DecoderPermit, ProcessOwner, Status},
    source::{Catalog, Decoder, Key, Part, Read, Ticket},
    worker::{Step, Worker},
    Fault,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
    Arc, Barrier, Mutex,
};

#[derive(Clone)]
struct Hold {
    arrived: Arc<Barrier>,
    resume: Arc<Barrier>,
}
impl Hold {
    fn new() -> Self {
        Self {
            arrived: Arc::new(Barrier::new(2)),
            resume: Arc::new(Barrier::new(2)),
        }
    }
    fn block(&self) {
        self.arrived.wait();
        self.resume.wait();
    }
}
#[derive(Default)]
struct Probe {
    factories: AtomicUsize,
    opened: AtomicUsize,
    active: AtomicUsize,
    high: AtomicUsize,
    api: AtomicUsize,
    closes: AtomicUsize,
    renderer_closes: AtomicUsize,
    stop: AtomicU8,
    retire: AtomicU8,
    begin_error: AtomicU8,
    close_error: AtomicBool,
    render_error: AtomicBool,
    valid: AtomicBool,
    panic_drop: AtomicBool,
    panic_process: AtomicBool,
    read_hold: Mutex<Option<Hold>>,
    process_hold: Mutex<Option<Hold>>,
    renderer_hold: Mutex<Option<Hold>>,
    drop_hold: Mutex<Option<Hold>>,
    drops: Mutex<Vec<&'static str>>,
    epoch: Mutex<Option<playback::owner::OperationEpoch>>,
    catalog_poison: Mutex<Option<ProcessOwner>>,
}
impl Probe {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            valid: AtomicBool::new(true),
            ..Self::default()
        })
    }
}
fn key() -> Key {
    Key::new(1, 1).unwrap()
}
fn ticket() -> Ticket {
    Ticket::validated(
        key(),
        1,
        vec![Part::new(0, 0, vec![Track::Microphone, Track::Call]).unwrap()],
    )
    .unwrap()
}
struct Cat(Arc<Probe>);
impl Catalog for Cat {
    fn resolve(&mut self, _: Key) -> Result<Ticket, Fault> {
        Ok(ticket())
    }
    fn current(&mut self, _: &Ticket) -> bool {
        self.0.valid.load(Ordering::Acquire)
    }
}
impl Drop for Cat {
    fn drop(&mut self) {
        self.0.drops.lock().unwrap().push("catalog");
        if let Some(owner) = self.0.catalog_poison.lock().unwrap().take() {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                owner.poison_mutex_for_test();
            }))
            .is_err());
        }
    }
}
struct Dec {
    p: Arc<Probe>,
    permit: DecoderPermit,
}
impl Decoder for Dec {
    fn begin(&mut self, _: &Ticket, _: u32, tracks: &[Track], _: u64) -> Result<(), Fault> {
        self.permit.started()?;
        self.p.api.fetch_add(1, Ordering::Relaxed);
        self.p.opened.fetch_add(tracks.len(), Ordering::Relaxed);
        self.p.active.store(tracks.len(), Ordering::Release);
        self.p.high.fetch_max(tracks.len(), Ordering::Relaxed);
        match self.p.begin_error.load(Ordering::Acquire) {
            0 => Ok(()),
            1 => Err(Fault::Decoder),
            _ => Err(Fault::Cleanup),
        }
    }
    fn read(&mut self, _: Track, _: u64, out: &mut [f32]) -> Result<Read, Fault> {
        self.permit.check()?;
        self.p.api.fetch_add(1, Ordering::Relaxed);
        let hold = self.p.read_hold.lock().unwrap().take();
        if let Some(hold) = hold {
            hold.block();
        }
        let count = out.len().min(32);
        out[..count].fill(0.25);
        Ok(Read::Frames { count, eof: false })
    }
    fn close(&mut self) -> Result<(), Fault> {
        self.permit.cleanup_thread()?;
        self.p.api.fetch_add(1, Ordering::Relaxed);
        self.p.closes.fetch_add(1, Ordering::Relaxed);
        if self.p.close_error.load(Ordering::Acquire) {
            Err(Fault::Cleanup)
        } else {
            self.p.active.store(0, Ordering::Release);
            self.permit.confirm_closed();
            Ok(())
        }
    }
}
impl Drop for Dec {
    fn drop(&mut self) {
        self.p.drops.lock().unwrap().push("decoder");
        if self.close().is_err() {
            self.permit.poison();
        }
    }
}
struct Render {
    p: Arc<Probe>,
    written: u64,
}
impl Renderer for Render {
    fn begin(&mut self, r: RenderRequest) -> Result<Mapping, Fault> {
        self.written = 0;
        Mapping::explicit(
            r.source_start,
            0,
            1,
            1,
            r.exclusive_source_end.map(|e| e - r.source_start),
        )
    }
    fn process(&mut self, input: &[[f32; 2]], out: &mut [[f32; 2]]) -> Result<Converted, Fault> {
        let hold = self.p.process_hold.lock().unwrap().take();
        if let Some(hold) = hold {
            hold.block();
        }
        assert!(
            !self.p.panic_process.load(Ordering::Acquire),
            "synthetic renderer process failure"
        );
        let n = input.len().min(out.len());
        out[..n].copy_from_slice(&input[..n]);
        self.written += n as u64;
        Ok(Converted {
            input_used: n,
            output_written: n,
        })
    }
    fn drain(&mut self, end: u64, reason: End, _: &mut [[f32; 2]]) -> Result<Drain, Fault> {
        Ok(Drain {
            output_written: 0,
            terminal: Some(TerminalMapping {
                source_end: end,
                output_end: self.written,
                reason,
            }),
        })
    }
    fn close(&mut self) -> Result<(), Fault> {
        self.p.renderer_closes.fetch_add(1, Ordering::Relaxed);
        let hold = self.p.renderer_hold.lock().unwrap().take();
        if let Some(hold) = hold {
            hold.block();
        }
        if self.p.render_error.load(Ordering::Acquire) {
            Err(Fault::Cleanup)
        } else {
            Ok(())
        }
    }
}
impl Drop for Render {
    fn drop(&mut self) {
        self.p.drops.lock().unwrap().push("renderer");
    }
}
struct Back(Arc<Probe>);
fn stopped(at: u8) -> Stopped {
    match at {
        0 => Stopped::Confirmed,
        1 => Stopped::Pending,
        _ => Stopped::Unconfirmed,
    }
}
impl Backend for Back {
    fn prepare(&mut self, _: Mapping) -> Result<Prepared, Fault> {
        Ok(Prepared::Ready)
    }
    fn stop(&mut self) -> Stopped {
        stopped(self.0.stop.load(Ordering::Acquire))
    }
    fn retire(&mut self) -> Stopped {
        stopped(self.0.retire.load(Ordering::Acquire))
    }
}
impl Drop for Back {
    fn drop(&mut self) {
        self.0.drops.lock().unwrap().push("backend");
        let hold = self.0.drop_hold.lock().unwrap().take();
        if let Some(hold) = hold {
            hold.block();
        }
        assert!(
            !self.0.panic_drop.load(Ordering::Acquire),
            "synthetic backend destructor failure"
        );
    }
}
type W = Worker<Cat, Dec, Render, Back>;
type Created = (Controller, W, handoff::Output);
fn make(owner: &ProcessOwner, p: &Arc<Probe>) -> Result<Created, Fault> {
    let p = p.clone();
    owner.create(move |permit| {
        p.factories.fetch_add(1, Ordering::Relaxed);
        permit.construction()?;
        *p.epoch.lock().unwrap() = Some(permit.operation_epoch());
        Ok((
            Cat(p.clone()),
            Dec {
                p: p.clone(),
                permit,
            },
            Render {
                p: p.clone(),
                written: 0,
            },
            Back(p),
        ))
    })
}
fn request() -> Request {
    Request::validated(0, Choice::Both, None, None).unwrap()
}
fn prepare(c: &Controller, w: &mut W) -> playback::controller::Owner {
    let at = c.open(1, key()).unwrap();
    assert_eq!(w.step(), Step::Opened);
    c.apply(at, 1, request()).unwrap();
    assert_eq!(w.step(), Step::Prepared);
    at
}
fn retired(c: &Controller, w: &mut W, o: handoff::Output) {
    c.shutdown().unwrap();
    assert_eq!(w.step(), Step::Stopping);
    drop(o);
    assert_eq!(w.step(), Step::Retired);
    assert_eq!(c.snapshot().unwrap().phase, Phase::Retired);
}
fn blocked(owner: &ProcessOwner, p: &Arc<Probe>) {
    let before = p.factories.load(Ordering::Relaxed);
    println!("terminal_probe status={:?} factories={before} api={} active={} high={} closes={} drops={:?}",
        owner.status(),p.api.load(Ordering::Relaxed),p.active.load(Ordering::Acquire),
        p.high.load(Ordering::Relaxed),p.closes.load(Ordering::Relaxed),p.drops.lock().unwrap());
    for _ in 0..32 {
        assert!(matches!(make(owner, p), Err(Fault::Cleanup)));
    }
    assert_eq!(p.factories.load(Ordering::Relaxed), before);
    assert_eq!(owner.status(), Status::Terminal);
}

#[test]
fn production_singleton_and_clones_cannot_recreate_after_worker_loss() {
    let owner = ProcessOwner::process();
    let facade = owner.clone();
    let p = Probe::new();
    let (c, w, o) = make(owner, &p).unwrap();
    drop(o);
    drop(w);
    drop(c);
    blocked(&facade, &p);
    blocked(ProcessOwner::process(), &p);
}
#[test]
fn racing_construction_invokes_only_one_deferred_factory() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let start = Arc::new(Barrier::new(2));
    let mut jobs = Vec::new();
    for _ in 0..2 {
        let (owner, p, start) = (owner.clone(), p.clone(), start.clone());
        jobs.push(std::thread::spawn(move || {
            start.wait();
            make(&owner, &p)
        }));
    }
    let mut graph = None;
    let mut busy = 0;
    for job in jobs {
        match job.join().unwrap() {
            Ok(value) => {
                assert!(graph.is_none());
                graph = Some(value);
            }
            Err(Fault::Busy) => busy += 1,
            _ => panic!("unexpected admission"),
        }
    }
    assert_eq!(busy, 1);
    assert_eq!(p.factories.load(Ordering::Relaxed), 1);
    let (c, mut w, o) = graph.unwrap();
    retired(&c, &mut w, o);
    w.finish_retirement().unwrap();
    assert_eq!(owner.status(), Status::Idle);
}
#[test]
fn factory_failure_and_unwind_are_terminal_after_invocation() {
    for panic in [false, true] {
        let owner = ProcessOwner::isolated();
        let p = Probe::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            owner.create::<Cat, Dec, Render, Back, _>(|_permit| {
                p.factories.fetch_add(1, Ordering::Relaxed);
                assert!(!panic, "synthetic factory unwind");
                Err(Fault::MissingSource)
            })
        }));
        if panic {
            assert!(result.is_err());
        } else {
            assert!(matches!(result.unwrap(), Err(Fault::MissingSource)));
        }
        blocked(&owner, &p);
    }
}
#[test]
fn terminal_during_factory_completion_never_publishes_a_graph() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let hold = Hold::new();
    let (other, probe, inside) = (owner.clone(), p.clone(), hold.clone());
    let job = std::thread::spawn(move || {
        other.create::<Cat, Dec, Render, Back, _>(move |permit| {
            probe.factories.fetch_add(1, Ordering::Relaxed);
            permit.construction()?;
            inside.block();
            Ok((
                Cat(probe.clone()),
                Dec {
                    p: probe.clone(),
                    permit,
                },
                Render {
                    p: probe.clone(),
                    written: 0,
                },
                Back(probe),
            ))
        })
    });
    hold.arrived.wait();
    assert_eq!(owner.status(), Status::Building);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || owner.poison_mutex_for_test()
    ))
    .is_err());
    assert_eq!(owner.status(), Status::Terminal);
    hold.resume.wait();
    assert!(matches!(job.join().unwrap(), Err(Fault::Cleanup)));
    assert_eq!(p.opened.load(Ordering::Relaxed), 0);
    blocked(&owner, &p);
}
#[test]
fn clean_finish_keeps_admission_until_all_owned_drops_complete() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let (c, mut w, o) = make(&owner, &p).unwrap();
    prepare(&c, &mut w);
    p.retire.store(1, Ordering::Release);
    c.shutdown().unwrap();
    assert_eq!(w.step(), Step::Stopping);
    drop(o);
    assert_eq!(w.step(), Step::Stopping);
    assert!(matches!(make(&owner, &p), Err(Fault::Busy)));
    p.retire.store(0, Ordering::Release);
    assert_eq!(w.step(), Step::Retired);
    assert_eq!(owner.status(), Status::Retiring);
    assert!(p.drops.lock().unwrap().is_empty());
    let hold = Hold::new();
    *p.drop_hold.lock().unwrap() = Some(hold.clone());
    let (other, probe) = (owner.clone(), p.clone());
    let observer = std::thread::spawn(move || {
        hold.arrived.wait();
        assert_eq!(*probe.drops.lock().unwrap(), vec!["backend"]);
        assert!(matches!(make(&other, &probe), Err(Fault::Busy)));
        hold.resume.wait();
    });
    w.finish_retirement().unwrap();
    observer.join().unwrap();
    assert_eq!(
        *p.drops.lock().unwrap(),
        vec!["backend", "renderer", "decoder", "catalog"]
    );
    assert_eq!(owner.status(), Status::Idle);
    assert_eq!(p.active.load(Ordering::Acquire), 0);
    let (c, mut w, o) = make(&owner, &p).unwrap();
    retired(&c, &mut w, o);
    w.finish_retirement().unwrap();
    assert_eq!(p.factories.load(Ordering::Relaxed), 2);
}
#[test]
fn decoder_close_failure_is_terminal_at_renderer_close_entry() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let hold = Hold::new();
    *p.renderer_hold.lock().unwrap() = Some(hold.clone());
    let (c, mut w, o) = make(&owner, &p).unwrap();
    let control = c.clone();
    let probe = p.clone();
    let job = std::thread::spawn(move || {
        let at = prepare(&c, &mut w);
        // This fake returns Err without poisoning its permit: the worker must
        // fence admission BEFORE invoking the sibling renderer close.
        probe.close_error.store(true, Ordering::Release);
        c.pause(at, 2).unwrap();
        let step = w.step();
        (w, step)
    });
    hold.arrived.wait();
    let observed = owner.status();
    let phase = control.snapshot().unwrap().phase;
    let rejected = matches!(make(&owner, &p), Err(Fault::Cleanup));
    println!("renderer_close_entry owner={observed:?} phase={phase:?} new_factory_rejected={rejected} decoder_closes={} renderer_closes={}",
        p.closes.load(Ordering::Relaxed), p.renderer_closes.load(Ordering::Relaxed));
    hold.resume.wait();
    let (mut w, step) = job.join().unwrap();
    assert_eq!(observed, Status::Terminal);
    assert_eq!(phase, Phase::Quarantined);
    assert!(rejected);
    assert_eq!(step, Step::Failed(Fault::Cleanup));
    assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
    assert_eq!(p.closes.load(Ordering::Relaxed), 1);
    assert_eq!(p.renderer_closes.load(Ordering::Relaxed), 1);
    assert_eq!(p.factories.load(Ordering::Relaxed), 1);
    drop(o);
    drop(w);
    blocked(&owner, &p);
}
#[test]
fn decoder_close_uncertainty_never_retries_or_recreates() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let (c, mut w, o) = make(&owner, &p).unwrap();
    let at = prepare(&c, &mut w);
    p.close_error.store(true, Ordering::Release);
    c.pause(at, 2).unwrap();
    assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
    for _ in 0..3 {
        assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
    }
    assert_eq!(p.closes.load(Ordering::Relaxed), 1);
    assert_eq!(p.high.load(Ordering::Relaxed), 2);
    assert_eq!(c.snapshot().unwrap().phase, Phase::Quarantined);
    drop(o);
    drop(w);
    blocked(&owner, &p);
    assert_eq!(p.closes.load(Ordering::Relaxed), 1);
}
#[test]
fn stop_renderer_retire_and_explicit_cleanup_failures_are_terminal() {
    for kind in 0..4 {
        let owner = ProcessOwner::isolated();
        let p = Probe::new();
        if kind == 3 {
            p.begin_error.store(2, Ordering::Release);
        }
        let (c, mut w, o) = make(&owner, &p).unwrap();
        let at = c.open(1, key()).unwrap();
        w.step();
        c.apply(at, 1, request()).unwrap();
        if kind == 3 {
            assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
            assert_eq!(p.closes.load(Ordering::Relaxed), 0);
        } else {
            assert_eq!(w.step(), Step::Prepared);
            if kind == 0 {
                p.stop.store(2, Ordering::Release);
            }
            if kind == 1 {
                p.render_error.store(true, Ordering::Release);
            }
            if kind == 2 {
                p.retire.store(2, Ordering::Release);
            }
            c.shutdown().unwrap();
            assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
        }
        drop(o);
        drop(w);
        blocked(&owner, &p);
    }
}
#[test]
fn loss_before_or_after_step_retired_is_not_a_release_receipt() {
    for confirmed in [false, true] {
        let owner = ProcessOwner::isolated();
        let p = Probe::new();
        let (c, mut w, o) = make(&owner, &p).unwrap();
        if confirmed {
            retired(&c, &mut w, o);
        } else {
            drop(o);
        }
        drop(w);
        blocked(&owner, &p);
        assert!(p.drops.lock().unwrap().is_empty());
    }
}
#[test]
fn wrong_thread_decoder_drop_has_no_foreign_api_and_poisons_owner() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let mut fixture = owner.fixture().unwrap();
    let mut d = Dec {
        p: p.clone(),
        permit: fixture.decoder().unwrap(),
    };
    fixture.activate().unwrap();
    d.begin(&ticket(), 0, &[Track::Microphone, Track::Call], 0)
        .unwrap();
    let calls = p.api.load(Ordering::Relaxed);
    std::thread::spawn(move || drop(d)).join().unwrap();
    assert_eq!(p.api.load(Ordering::Relaxed), calls);
    assert!(fixture.finish().is_err());
    blocked(&owner, &p);
}
#[test]
fn wrong_thread_finish_and_destructor_unwind_cannot_release_admission() {
    for panic in [false, true] {
        let owner = ProcessOwner::isolated();
        let p = Probe::new();
        let (c, mut w, o) = make(&owner, &p).unwrap();
        prepare(&c, &mut w);
        retired(&c, &mut w, o);
        if panic {
            p.panic_drop.store(true, Ordering::Release);
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || w.finish_retirement()
            ))
            .is_err());
        } else {
            assert!(matches!(
                std::thread::spawn(move || w.finish_retirement())
                    .join()
                    .unwrap(),
                Err(Fault::Cleanup)
            ));
        }
        blocked(&owner, &p);
    }
}
#[test]
fn ordinary_decoder_error_reuses_the_same_graph_after_confirmed_cleanup() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    p.begin_error.store(1, Ordering::Release);
    let (c, mut w, o) = make(&owner, &p).unwrap();
    let at = c.open(1, key()).unwrap();
    w.step();
    c.apply(at, 1, request()).unwrap();
    assert_eq!(w.step(), Step::Failed(Fault::Decoder));
    assert_eq!(owner.status(), Status::Live);
    p.begin_error.store(0, Ordering::Release);
    c.apply(at, 2, request()).unwrap();
    assert_eq!(w.step(), Step::Prepared);
    assert_eq!(p.factories.load(Ordering::Relaxed), 1);
    assert_eq!(p.high.load(Ordering::Relaxed), 2);
    retired(&c, &mut w, o);
    w.finish_retirement().unwrap();
    assert_eq!(owner.status(), Status::Idle);
}
#[test]
fn cancellation_during_read_keeps_owner_until_confirmed_retirement() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let hold = Hold::new();
    let done = Hold::new();
    *p.read_hold.lock().unwrap() = Some(hold.clone());
    let (c, mut w, mut o) = make(&owner, &p).unwrap();
    let at = c.open(1, key()).unwrap();
    w.step();
    let control = c.clone();
    let (other, finish) = (owner.clone(), done.clone());
    let worker = std::thread::spawn(move || {
        c.apply(at, 1, request()).unwrap();
        assert_eq!(w.step(), Step::Prepared);
        assert_eq!(w.step(), Step::Stale);
        assert_eq!(w.step(), Step::Idle);
        finish.block();
        c.shutdown().unwrap();
        assert_eq!(w.step(), Step::Retired);
        w.finish_retirement().unwrap();
    });
    hold.arrived.wait();
    control.release(at).unwrap();
    assert!(matches!(make(&other, &p), Err(Fault::Busy)));
    hold.resume.wait();
    done.arrived.wait();
    assert_eq!(o.render(&mut [[9.; 2]; 16]).unwrap().frames, 0);
    assert_eq!(owner.status(), Status::Live);
    drop(o);
    done.resume.wait();
    worker.join().unwrap();
    assert_eq!(owner.status(), Status::Idle);
    assert_eq!(p.factories.load(Ordering::Relaxed), 1);
}
#[test]
fn catalog_revocation_during_read_never_admits_or_resets_terminal() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let hold = Hold::new();
    let done = Hold::new();
    let finish = done.clone();
    *p.read_hold.lock().unwrap() = Some(hold.clone());
    let (c, mut w, mut o) = make(&owner, &p).unwrap();
    let at = c.open(1, key()).unwrap();
    w.step();
    let worker = std::thread::spawn(move || {
        c.apply(at, 1, request()).unwrap();
        w.step();
        assert_eq!(w.step(), Step::Failed(Fault::CatalogChanged));
        finish.block();
        c.shutdown().unwrap();
        assert_eq!(w.step(), Step::Retired);
        w.finish_retirement().unwrap();
    });
    hold.arrived.wait();
    p.valid.store(false, Ordering::Release);
    hold.resume.wait();
    done.arrived.wait();
    assert_eq!(o.render(&mut [[9.; 2]; 16]).unwrap().frames, 0);
    drop(o);
    done.resume.wait();
    worker.join().unwrap();
    assert_eq!(owner.status(), Status::Idle);
    p.valid.store(true, Ordering::Release);
    let (c, w, o) = make(&owner, &p).unwrap();
    drop(o);
    drop(w);
    assert_eq!(c.open(2, Key::new(2, 1).unwrap()), Err(Fault::Busy));
    blocked(&owner, &p);
}
#[test]
fn caught_adapter_panic_cannot_leave_admitted_output_on_a_retained_worker() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let ready = Hold::new();
    let pause = ready.clone();
    let (c, mut w, mut o) = make(&owner, &p).unwrap();
    let job = std::thread::spawn(move || {
        prepare(&c, &mut w);
        for _ in 0..8 {
            w.step();
        }
        pause.block();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| w.step())).is_err();
        (w, caught)
    });
    ready.arrived.wait();
    let mut prefix = [[0.; 2]; 1];
    assert_eq!(o.render(&mut prefix).unwrap().frames, 1);
    assert_eq!(prefix, [[0.25; 2]; 1]);
    p.panic_process.store(true, Ordering::Release);
    ready.resume.wait();
    let (w, caught) = job.join().unwrap();
    assert!(caught);
    // Worker is still retained, no Drop/second step/snapshot can cancel for us.
    let mut after = [[9.; 2]; 32];
    assert_eq!(o.render(&mut after).unwrap().frames, 0);
    assert_eq!(after, [[0.; 2]; 32]);
    assert_eq!(owner.status(), Status::Terminal);
    drop(o);
    drop(w);
    blocked(&owner, &p);
}
#[test]
fn poison_during_adapter_call_withdraws_output_in_the_same_step() {
    for renderer in [false, true] {
        for controller_poison in [false, true] {
            let owner = ProcessOwner::isolated();
            let p = Probe::new();
            let ready = Hold::new();
            let inside = Hold::new();
            let pause = ready.clone();
            let (c, mut w, mut o) = make(&owner, &p).unwrap();
            let control = c.clone();
            let job = std::thread::spawn(move || {
                prepare(&c, &mut w);
                for _ in 0..8 {
                    w.step();
                }
                pause.block();
                // Exactly ONE public step runs after the held adapter resumes.
                let step = w.step();
                (w, step)
            });
            ready.arrived.wait();
            let mut prefix = [[0.; 2]; 1];
            assert_eq!(o.render(&mut prefix).unwrap().frames, 1);
            assert_eq!(prefix, [[0.25; 2]; 1]);
            if renderer {
                *p.process_hold.lock().unwrap() = Some(inside.clone());
            } else {
                *p.read_hold.lock().unwrap() = Some(inside.clone());
            }
            ready.resume.wait();
            inside.arrived.wait();
            let api_at_poison = p.api.load(Ordering::Relaxed);
            if controller_poison {
                assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    control.poison_state_for_test()
                }))
                .is_err());
            } else {
                assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    owner.poison_mutex_for_test()
                }))
                .is_err());
                // No status() call to prime the latch: the step must observe
                // owner poison itself at its mandatory post-adapter exit fence.
            }
            inside.resume.wait();
            let (w, step) = job.join().unwrap();
            // No second step and no controller snapshot may mask the defect.
            let mut after = [[9.; 2]; 32];
            let rendered = o.render(&mut after).unwrap().frames;
            println!("post_adapter renderer={renderer} controller_poison={controller_poison} same_step={step:?} delivered_after_return={rendered}");
            assert_eq!(step, Step::Failed(Fault::Cleanup));
            assert_eq!(rendered, 0);
            assert_eq!(after, [[0.; 2]; 32]);
            assert_eq!(p.api.load(Ordering::Relaxed), api_at_poison);
            drop(o);
            drop(w);
            blocked(&owner, &p);
        }
    }
}
#[test]
fn poisoned_active_run_withdraws_partial_and_queued_software_frames() {
    for controller_poison in [true, false] {
        let owner = ProcessOwner::isolated();
        let p = Probe::new();
        let (c, mut w, mut o) = make(&owner, &p).unwrap();
        prepare(&c, &mut w);
        for _ in 0..8 {
            w.step();
        }
        let mut prefix = [[0.; 2]; 1];
        assert_eq!(o.render(&mut prefix).unwrap().frames, 1);
        assert_eq!(prefix, [[0.25; 2]; 1]);
        let api_before_failure = p.api.load(Ordering::Relaxed);
        if controller_poison {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                c.poison_state_for_test()
            }))
            .is_err());
        } else {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                owner.poison_mutex_for_test()
            }))
            .is_err());
            assert_eq!(owner.status(), Status::Terminal);
        }
        assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
        // Do not read controller.snapshot here: its best-effort cancel would
        // mask a missing worker-owned withdrawal when the lock is healthy.
        for _ in 0..3 {
            let mut after = [[9.; 2]; 32];
            let result = o.render(&mut after).unwrap();
            println!(
                "poisoned_active controller_poison={controller_poison} delivered_after_failure={}",
                result.frames
            );
            assert_eq!(result.frames, 0);
            assert_eq!(after, [[0.; 2]; 32]);
        }
        assert_eq!(p.api.load(Ordering::Relaxed), api_before_failure);
        drop(o);
        drop(w);
        blocked(&owner, &p);
    }
}
#[test]
fn poisoned_owner_or_controller_state_fails_closed() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || owner.poison_mutex_for_test()
    ))
    .is_err());
    blocked(&owner, &p);
    let owner = ProcessOwner::isolated();
    let (c, mut w, o) = make(&owner, &p).unwrap();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| c.poison_state_for_test()))
            .is_err()
    );
    assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
    drop(o);
    drop(w);
    blocked(&owner, &p);
}
#[test]
fn generation_exhaustion_never_invokes_factory_or_wraps() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    owner.exhaust_next_for_test();
    assert!(matches!(make(&owner, &p), Err(Fault::Exhausted)));
    assert_eq!(p.factories.load(Ordering::Relaxed), 0);
    blocked(&owner, &p);
}
#[test]
fn stale_controller_cannot_release_a_replacement_or_clear_terminal() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let (old, mut w, o) = make(&owner, &p).unwrap();
    let token = prepare(&old, &mut w);
    retired(&old, &mut w, o);
    w.finish_retirement().unwrap();
    let (_c, w, o) = make(&owner, &p).unwrap();
    assert_eq!(old.release(token), Err(Fault::Busy));
    assert_eq!(owner.status(), Status::Live);
    drop(o);
    drop(w);
    assert_eq!(old.cancel_open(99), Err(Fault::Busy));
    blocked(&owner, &p);
}
#[test]
fn queued_shutdown_and_terminal_notification_are_not_lost_before_wait() {
    for terminal in [false, true] {
        let owner = ProcessOwner::isolated();
        let p = Probe::new();
        let (c, w, o) = make(&owner, &p).unwrap();
        let hold = Hold::new();
        let hook = hold.clone();
        let worker = std::thread::spawn(move || {
            ProcessOwner::before_wait_for_test(move || hook.block());
            let result = w.wait_for_intent();
            (w, result)
        });
        hold.arrived.wait();
        if terminal {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || owner.poison_mutex_for_test()
            ))
            .is_err());
            assert_eq!(owner.status(), Status::Terminal);
        } else {
            c.shutdown().unwrap();
        }
        hold.resume.wait();
        let (mut w, result) = worker.join().unwrap();
        if terminal {
            assert_eq!(result, Err(Fault::Cleanup));
            drop(o);
            drop(w);
            blocked(&owner, &p);
        } else {
            result.unwrap();
            assert_eq!(w.step(), Step::Stopping);
            drop(o);
            assert_eq!(w.step(), Step::Retired);
            w.finish_retirement().unwrap();
        }
    }
}
#[test]
fn unique_decoder_permit_and_early_finish_are_fail_closed() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let mut fixture = owner.fixture().unwrap();
    let permit = fixture.decoder().unwrap();
    assert!(matches!(fixture.decoder(), Err(Fault::Busy)));
    fixture.activate().unwrap();
    assert_eq!(fixture.finish(), Err(Fault::Cleanup));
    drop(permit);
    blocked(&owner, &p);
}

#[test]
fn operation_epoch_follows_accepted_intents_not_public_sequence_or_generation() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let (c, mut w, o) = make(&owner, &p).unwrap();
    let epoch = p.epoch.lock().unwrap().clone().unwrap();
    assert_eq!(epoch.current(), None);
    let at = prepare(&c, &mut w);
    let first = epoch.current().unwrap();
    assert_eq!(c.apply(at, 1, request()), Err(Fault::Stale));
    assert_eq!(
        c.apply(
            at,
            2,
            Request {
                at_ms: 0,
                choice: Choice::Both,
                end_ms: Some(0),
                turn: None
            }
        ),
        Err(Fault::Invalid)
    );
    assert_eq!(epoch.current(), Some(first));
    c.apply(at, 2, request()).unwrap();
    assert_eq!(epoch.current(), None);
    assert_eq!(w.step(), Step::Prepared);
    let second = epoch.current().unwrap();
    assert!(second > first);
    c.pause(at, 3).unwrap();
    assert_eq!(epoch.current(), None);
    assert_eq!(w.step(), Step::Idle);
    c.apply(at, 4, request()).unwrap();
    assert_eq!(w.step(), Step::Prepared);
    c.release(at).unwrap();
    assert_eq!(epoch.current(), None);
    assert_eq!(w.step(), Step::Idle);
    let next = c.open(2, key()).unwrap();
    assert_ne!(next, at);
    assert_eq!(w.step(), Step::Opened);
    c.apply(next, 1, request()).unwrap();
    assert_eq!(w.step(), Step::Prepared);
    assert!(epoch.current().unwrap() > second); // sequence reset must not be epoch reset
    c.cancel_open(2).unwrap();
    assert_eq!(epoch.current(), None);
    assert_eq!(w.step(), Step::Idle);
    retired(&c, &mut w, o);
    w.finish_retirement().unwrap();
    assert_eq!(epoch.current(), None);
    let (new_c, mut new_w, new_o) = make(&owner, &p).unwrap();
    prepare(&new_c, &mut new_w);
    assert!(p
        .epoch
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .current()
        .is_some());
    assert_eq!(epoch.current(), None); // old session cannot adopt replacement graph
    retired(&new_c, &mut new_w, new_o);
    new_w.finish_retirement().unwrap();
}
#[test]
fn operation_epoch_is_disarmed_before_adapter_close_and_cannot_survive_terminal() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let (c, mut w, o) = make(&owner, &p).unwrap();
    let control = c.clone();
    let epoch = p.epoch.lock().unwrap().clone().unwrap();
    let ready = Hold::new();
    let worker_ready = ready.clone();
    let job = std::thread::spawn(move || {
        prepare(&c, &mut w);
        worker_ready.block();
        let result = w.step();
        (w, result)
    });
    ready.arrived.wait();
    let at = control.snapshot().unwrap().owner.unwrap();
    assert!(epoch.current().is_some());
    // Both prepare and close execute on the same IO owner. Wrong-thread
    // rejection must not masquerade as the configured close uncertainty.
    p.close_error.store(true, Ordering::Release);
    let hold = Hold::new();
    *p.renderer_hold.lock().unwrap() = Some(hold.clone());
    control.pause(at, 2).unwrap();
    ready.resume.wait();
    hold.arrived.wait();
    assert_eq!(p.closes.load(Ordering::Relaxed), 1);
    assert_eq!(epoch.current(), None);
    assert_eq!(owner.status(), Status::Terminal);
    hold.resume.wait();
    let (w, step) = job.join().unwrap();
    assert_eq!(step, Step::Failed(Fault::Cleanup));
    drop(o);
    drop(w);
    assert_eq!(epoch.current(), None);
}

#[test]
fn operation_revision_exhaustion_cannot_wrap_or_rearm() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let (c, mut w, mut o) = make(&owner, &p).unwrap();
    let at = prepare(&c, &mut w);
    let epoch = p.epoch.lock().unwrap().clone().unwrap();
    c.exhaust_revision_for_test();
    assert_eq!(c.apply(at, 2, request()), Err(Fault::Exhausted));
    assert_eq!(epoch.current(), None);
    assert_eq!(owner.status(), Status::Terminal);
    assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
    assert_eq!(o.render(&mut [[9.; 2]; 32]).unwrap().frames, 0);
    drop(o);
    drop(w);
    blocked(&owner, &p);
}

// Same actual graph boundary as the existing fixtures, with construction-time
// binding configured before the factory returns. No new playback algorithm.
fn make_bound(
    owner: &ProcessOwner,
    p: &Arc<Probe>,
    configure: impl FnOnce(&mut DecoderPermit),
) -> Result<Created, Fault> {
    let p = p.clone();
    owner.create(move |mut permit| {
        p.factories.fetch_add(1, Ordering::Relaxed);
        permit.construction()?;
        configure(&mut permit);
        Ok((
            Cat(p.clone()),
            Dec {
                p: p.clone(),
                permit,
            },
            Render {
                p: p.clone(),
                written: 0,
            },
            Back(p),
        ))
    })
}
#[test]
fn binding_one_shot_prebuilt_witness_and_consuming_receipt_match() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let mut witness = None;
    let (c, mut w, o) = make_bound(&owner, &p, |permit| {
        let mut binding = permit.take_binding().unwrap();
        assert!(matches!(permit.take_binding(), Err(Fault::Busy)));
        let prepared = binding.take_witness().unwrap();
        assert!(matches!(binding.take_witness(), Err(Fault::Busy)));
        binding.commit(&prepared).unwrap();
        witness = Some(prepared);
    })
    .unwrap();
    prepare(&c, &mut w);
    retired(&c, &mut w, o);
    let receipt = w.finish_retirement().unwrap();
    assert_eq!(
        *p.drops.lock().unwrap(),
        vec!["backend", "renderer", "decoder", "catalog"]
    );
    assert_eq!(owner.status(), Status::Idle);
    assert!(witness.unwrap().accepts(receipt));
}
#[test]
fn binding_unresolved_issued_ticket_prevents_live_and_late_commit() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let mut held = None;
    let result = make_bound(&owner, &p, |permit| {
        held = Some(permit.take_binding().unwrap());
    });
    assert!(matches!(result, Err(Fault::Cleanup)));
    let mut held = held.unwrap();
    let witness = held.take_witness().unwrap();
    assert_eq!(held.commit(&witness), Err(Fault::Cleanup));
    assert_eq!(owner.status(), Status::Terminal);
    assert_eq!(p.opened.load(Ordering::Relaxed), 0);
    blocked(&owner, &p);
}
#[test]
fn binding_abandonment_allows_unbound_factory_without_reissue_or_fixture_receipt() {
    let owner = ProcessOwner::isolated();
    let mut fixture = owner.fixture().unwrap();
    let mut decoder = fixture.decoder().unwrap();
    let binding = decoder.take_binding().unwrap();
    drop(binding);
    assert!(matches!(decoder.take_binding(), Err(Fault::Busy)));
    fixture.activate().unwrap();
    assert!(matches!(decoder.take_binding(), Err(Fault::Cleanup)));
    drop(decoder);
    let unit: Result<(), Fault> = fixture.finish(); // direct fixture cannot expose graph proof
    assert_eq!(unit, Ok(()));
    assert_eq!(owner.status(), Status::Idle);
    let p = Probe::new();
    let (c, mut w, o) = make_bound(&owner, &p, |permit| {
        drop(permit.take_binding().unwrap());
    })
    .unwrap();
    retired(&c, &mut w, o);
    drop(w.finish_retirement().unwrap());
    assert_eq!(owner.status(), Status::Idle);
}
#[test]
fn binding_foreign_witness_cannot_commit_another_session() {
    let owner = ProcessOwner::isolated();
    let other = ProcessOwner::isolated();
    let mut first = owner.fixture().unwrap();
    let mut second = other.fixture().unwrap();
    let mut a = first.decoder().unwrap();
    let mut b = second.decoder().unwrap();
    let mut permit = a.take_binding().unwrap();
    let witness = permit.take_witness().unwrap();
    let mut foreign = b.take_binding().unwrap();
    let _foreign_view = foreign.take_witness().unwrap();
    assert_eq!(foreign.commit(&witness), Err(Fault::Cleanup));
    permit.commit(&witness).unwrap();
    first.activate().unwrap();
    second.activate().unwrap();
    drop(a);
    drop(b);
    first.finish().unwrap();
    second.finish().unwrap();
}
#[test]
fn retirement_receipt_is_unavailable_until_owned_drop_barrier_completes() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let mut witness = None;
    let (c, mut w, o) = make_bound(&owner, &p, |permit| {
        let mut binding = permit.take_binding().unwrap();
        let ready = binding.take_witness().unwrap();
        binding.commit(&ready).unwrap();
        witness = Some(ready);
    })
    .unwrap();
    // No decoder begin, so no native/fake IO thread has been bound before move.
    retired(&c, &mut w, o);
    let hold = Hold::new();
    *p.drop_hold.lock().unwrap() = Some(hold.clone());
    let (send, receive) = std::sync::mpsc::channel();
    let job = std::thread::spawn(move || {
        assert!(send.send(w.finish_retirement()).is_ok());
    });
    hold.arrived.wait();
    assert!(matches!(
        receive.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    assert_eq!(*p.drops.lock().unwrap(), vec!["backend"]);
    assert_eq!(owner.status(), Status::Retiring);
    hold.resume.wait();
    job.join().unwrap();
    let receipt = receive.recv().unwrap().unwrap();
    assert_eq!(
        *p.drops.lock().unwrap(),
        vec!["backend", "renderer", "decoder", "catalog"]
    );
    assert_eq!(owner.status(), Status::Idle);
    assert!(witness.unwrap().accepts(receipt));
}
#[test]
fn retirement_catalog_drop_poison_prevents_receipt_after_all_adapter_drops() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let (c, mut w, o) = make(&owner, &p).unwrap();
    prepare(&c, &mut w);
    retired(&c, &mut w, o);
    *p.catalog_poison.lock().unwrap() = Some(owner.clone());
    assert!(matches!(w.finish_retirement(), Err(Fault::Cleanup)));
    assert_eq!(
        *p.drops.lock().unwrap(),
        vec!["backend", "renderer", "decoder", "catalog"]
    );
    assert_eq!(owner.status(), Status::Terminal);
    blocked(&owner, &p);
}
#[test]
fn retirement_receipt_rejects_other_session_and_survives_later_owner_terminal() {
    let owner = ProcessOwner::isolated();
    let p = Probe::new();
    let mut witness = None;
    let (c, mut w, o) = make_bound(&owner, &p, |permit| {
        let mut binding = permit.take_binding().unwrap();
        let prepared = binding.take_witness().unwrap();
        binding.commit(&prepared).unwrap();
        witness = Some(prepared);
    })
    .unwrap();
    retired(&c, &mut w, o);
    let receipt = w.finish_retirement().unwrap();
    let (next, mut worker, output) = make(&owner, &p).unwrap();
    retired(&next, &mut worker, output);
    let newer = worker.finish_retirement().unwrap();
    let witness = witness.unwrap();
    assert!(!witness.accepts(newer));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || owner.poison_mutex_for_test()
    ))
    .is_err());
    assert!(witness.accepts(receipt)); // historical retirement is not current machine health
}

#[test]
fn binding_terminal_before_commit_cannot_publish_or_revive_live() {
    let owner = ProcessOwner::isolated();
    let mut fixture = owner.fixture().unwrap();
    let mut decoder = fixture.decoder().unwrap();
    let mut binding = decoder.take_binding().unwrap();
    let witness = binding.take_witness().unwrap();
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        owner.poison_mutex_for_test();
    }))
    .is_err());
    assert_eq!(binding.commit(&witness), Err(Fault::Cleanup));
    assert_eq!(fixture.activate(), Err(Fault::Cleanup));
    drop(decoder);
    assert_eq!(fixture.finish(), Err(Fault::Cleanup));
    assert_eq!(owner.status(), Status::Terminal);
}
