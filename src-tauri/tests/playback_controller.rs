//! Product controller/worker tests, not a duplicate playback implementation.
#[path = "../src/playback/mod.rs"]
pub mod playback;
use playback::{
    controller::{Choice, Controller, Phase, Request},
    core::{End, Track},
    handoff::{self, test_hooks},
    output::*,
    source::*,
    worker::Step,
    Fault,
};
use std::sync::{
    atomic::{AtomicU8, AtomicUsize, Ordering},
    Arc, Barrier,
};

// Setup adapter only: existing cases keep their actual worker/core assertions.
// Fake decoders have no native thread affinity. The new owner tests exercise
// mandatory permit affinity separately, without changing these interleavings.
mod worker {
    use super::*;
    use playback::owner::{DecoderPermit, ProcessOwner};
    pub struct Wrapped<D> {
        inner: D,
        permit: DecoderPermit,
    }
    impl<D: Decoder> Decoder for Wrapped<D> {
        fn begin(&mut self, t: &Ticket, p: u32, tracks: &[Track], at: u64) -> Result<(), Fault> {
            self.inner.begin(t, p, tracks, at)
        }
        fn read(&mut self, t: Track, at: u64, out: &mut [f32]) -> Result<Read, Fault> {
            self.inner.read(t, at, out)
        }
        fn close(&mut self) -> Result<(), Fault> {
            let result = self.inner.close();
            if result.is_ok() {
                self.permit.confirm_closed();
            } else {
                self.permit.poison();
            }
            result
        }
    }
    pub struct Worker<C: Catalog, D: Decoder, R: Renderer, O: Backend>(
        Option<playback::worker::Worker<C, Wrapped<D>, R, O>>,
    );
    impl<C: Catalog, D: Decoder, R: Renderer, O: Backend> Worker<C, D, R, O> {
        pub fn step(&mut self) -> Step {
            let Some(worker) = self.0.as_mut() else {
                return Step::Retired;
            };
            let step = worker.step();
            if step == Step::Retired {
                self.0.take().unwrap().finish_retirement().unwrap();
            }
            step
        }
    }
    pub type Created<C, D, R, O> = (Controller, Worker<C, D, R, O>, handoff::Output);
    pub fn create<C: Catalog, D: Decoder, R: Renderer, O: Backend>(
        c: C,
        d: D,
        r: R,
        o: O,
    ) -> Result<Created<C, D, R, O>, Fault> {
        let (controller, worker, output) = ProcessOwner::isolated()
            .create(move |permit| Ok((c, Wrapped { inner: d, permit }, r, o)))?;
        Ok((controller, Worker(Some(worker)), output))
    }
}

#[derive(Clone)]
struct Gate {
    arrived: Arc<Barrier>,
    resume: Arc<Barrier>,
}
impl Gate {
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
struct Cat {
    ticket: Ticket,
    gate: Option<Gate>,
    calls: Arc<AtomicUsize>,
    valid: Arc<AtomicU8>,
}
impl Catalog for Cat {
    fn resolve(&mut self, _: Key) -> Result<Ticket, Fault> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if let Some(g) = self.gate.take() {
            g.block();
        }
        Ok(self.ticket.clone())
    }
    fn current(&mut self, _: &Ticket) -> bool {
        self.valid.load(Ordering::Acquire) == 1
    }
}
struct Decode {
    lengths: Vec<(u32, u64, u64)>,
    part: u32,
    gate: Option<Gate>,
    reads: Arc<AtomicUsize>,
    closes: Arc<AtomicUsize>,
    close_fails: bool,
}
impl Decoder for Decode {
    fn begin(&mut self, _: &Ticket, part: u32, _: &[Track], _: u64) -> Result<(), Fault> {
        self.part = part;
        Ok(())
    }
    fn read(&mut self, track: Track, frame: u64, out: &mut [f32]) -> Result<Read, Fault> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        if let Some(g) = self.gate.take() {
            g.block();
        }
        let (_, mic, call) = self
            .lengths
            .iter()
            .find(|p| p.0 == self.part)
            .copied()
            .ok_or(Fault::Decoder)?;
        let len = if track == Track::Microphone {
            mic
        } else {
            call
        };
        let n = usize::try_from(len.saturating_sub(frame))
            .unwrap()
            .min(out.len());
        out[..n].fill(if track == Track::Microphone {
            1. + self.part as f32 / 10.
        } else {
            2. + self.part as f32 / 10.
        });
        Ok(Read::Frames {
            count: n,
            eof: frame.saturating_add(n as u64) >= len,
        })
    }
    fn close(&mut self) -> Result<(), Fault> {
        self.closes.fetch_add(1, Ordering::Relaxed);
        if self.close_fails {
            Err(Fault::Cleanup)
        } else {
            Ok(())
        }
    }
}
struct Render {
    start: u64,
    written: u64,
    invalid_terminal: Arc<AtomicU8>,
}
impl Renderer for Render {
    fn begin(&mut self, r: RenderRequest) -> Result<Mapping, Fault> {
        self.start = r.source_start;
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
                output_end: self.written
                    + u64::from(self.invalid_terminal.load(Ordering::Acquire) != 0),
                reason,
            }),
        })
    }
    fn close(&mut self) -> Result<(), Fault> {
        Ok(())
    }
}
struct Sink(Arc<AtomicU8>);
impl Backend for Sink {
    fn prepare(&mut self, _: Mapping) -> Result<Prepared, Fault> {
        Ok(Prepared::Ready)
    }
    fn stop(&mut self) -> Stopped {
        match self.0.load(Ordering::Acquire) {
            0 => Stopped::Confirmed,
            1 => Stopped::Pending,
            _ => Stopped::Unconfirmed,
        }
    }
    fn retire(&mut self) -> Stopped {
        self.stop()
    }
}
type W = worker::Worker<Cat, Decode, Render, Sink>;
struct Evidence {
    catalog: Arc<AtomicUsize>,
    valid: Arc<AtomicU8>,
    reads: Arc<AtomicUsize>,
    closes: Arc<AtomicUsize>,
    stop: Arc<AtomicU8>,
    bad_mapping: Arc<AtomicU8>,
}
fn make(
    parts: Vec<Part>,
    lengths: Vec<(u32, u64, u64)>,
    cat_gate: Option<Gate>,
    read_gate: Option<Gate>,
) -> (Controller, W, handoff::Output, Evidence) {
    let e = Evidence {
        catalog: Arc::new(AtomicUsize::new(0)),
        valid: Arc::new(AtomicU8::new(1)),
        reads: Arc::new(AtomicUsize::new(0)),
        closes: Arc::new(AtomicUsize::new(0)),
        stop: Arc::new(AtomicU8::new(0)),
        bad_mapping: Arc::new(AtomicU8::new(0)),
    };
    let ticket = Ticket::validated(Key::new(1, 1).unwrap(), 1, parts).unwrap();
    let (c, w, o) = worker::create(
        Cat {
            ticket,
            gate: cat_gate,
            calls: e.catalog.clone(),
            valid: e.valid.clone(),
        },
        Decode {
            lengths,
            part: 0,
            gate: read_gate,
            reads: e.reads.clone(),
            closes: e.closes.clone(),
            close_fails: false,
        },
        Render {
            start: 0,
            written: 0,
            invalid_terminal: e.bad_mapping.clone(),
        },
        Sink(e.stop.clone()),
    )
    .unwrap();
    (c, w, o, e)
}
fn part(id: u32, offset: u64, tracks: Vec<Track>) -> Part {
    Part::new(id, offset, tracks).unwrap()
}
fn request(at: u64, choice: Choice, end: Option<u64>) -> Request {
    Request::validated(at, choice, end, None).unwrap()
}
fn open(c: &Controller, w: &mut W) -> playback::controller::Owner {
    let owner = c.open(1, Key::new(1, 1).unwrap()).unwrap();
    assert_eq!(w.step(), Step::Opened);
    owner
}
fn retire(c: &Controller, w: &mut W, o: handoff::Output) {
    c.shutdown().unwrap();
    assert_eq!(w.step(), Step::Stopping);
    drop(o);
    for _ in 0..3 {
        if w.step() == Step::Retired {
            assert_eq!(c.snapshot().unwrap().phase, Phase::Retired);
            return;
        }
    }
    panic!("retirement did not finish")
}

#[test]
fn pending_open_cancel_before_and_during_resolution_never_admits() {
    let (c, mut w, o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 32, 0)],
        None,
        None,
    );
    c.cancel_open(9).unwrap();
    assert_eq!(c.open(9, Key::new(1, 1).unwrap()), Err(Fault::Stale));
    assert_eq!(e.catalog.load(Ordering::Relaxed), 0);
    retire(&c, &mut w, o);
    let gate = Gate::new();
    let (c, mut w, mut o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 32, 0)],
        Some(gate.clone()),
        None,
    );
    c.open(7, Key::new(1, 1).unwrap()).unwrap();
    let job = std::thread::spawn(move || {
        let step = w.step();
        (w, step)
    });
    gate.arrived.wait();
    c.cancel_open(7).unwrap();
    gate.resume.wait();
    let (mut w, step) = job.join().unwrap();
    assert_eq!(step, Step::Stale);
    w.step();
    assert_eq!(c.snapshot().unwrap().phase, Phase::Released);
    assert_eq!(e.reads.load(Ordering::Relaxed), 0);
    assert_eq!(o.render(&mut [[9.; 2]; 16]).unwrap().frames, 0);
    retire(&c, &mut w, o);
}
#[test]
fn latest_mailbox_and_owner_sequence_reject_stale_work() {
    let (c, mut w, mut o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 4096, 0)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    for sequence in 1..100 {
        c.apply(owner, sequence, request(sequence, Choice::Microphone, None))
            .unwrap();
    }
    assert_eq!(
        c.apply(owner, 99, request(0, Choice::Microphone, None)),
        Err(Fault::Stale)
    );
    assert_eq!(w.step(), Step::Prepared);
    assert_eq!(e.reads.load(Ordering::Relaxed), 0);
    assert_eq!(w.step(), Step::Advanced);
    let r = o.render(&mut [[0.; 2]; 64]).unwrap();
    assert_eq!(r.frames, 64);
    assert_eq!(c.snapshot().unwrap().sequence, 99);
    assert_eq!(c.snapshot().unwrap().position_ms, 103);
    let newer = c.open(2, Key::new(1, 1).unwrap()).unwrap();
    assert_ne!(newer, owner);
    assert_eq!(c.pause(owner, 100), Err(Fault::Stale));
    assert_eq!(c.release(owner), Err(Fault::Stale));
    retire(&c, &mut w, o);
}
#[test]
fn cancellation_during_decoder_call_rejects_the_returned_samples() {
    let gate = Gate::new();
    let (c, mut w, mut o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 4096, 0)],
        None,
        Some(gate.clone()),
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    w.step();
    let job = std::thread::spawn(move || {
        let step = w.step();
        (w, step)
    });
    gate.arrived.wait();
    c.pause(owner, 2).unwrap();
    gate.resume.wait();
    let (mut w, step) = job.join().unwrap();
    assert_eq!(step, Step::Stale);
    assert_eq!(w.step(), Step::Idle);
    assert_eq!(c.snapshot().unwrap().phase, Phase::Paused);
    assert!(e.closes.load(Ordering::Relaxed) > 0);
    assert_eq!(o.render(&mut [[0.; 2]; 64]).unwrap().frames, 0);
    retire(&c, &mut w, o);
}
#[test]
fn missing_source_is_not_replaced_by_an_available_sibling() {
    let (c, mut w, mut o, _) = make(
        vec![part(0, 0, vec![Track::Call])],
        vec![(0, 0, 64)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    assert_eq!(w.step(), Step::Failed(Fault::MissingSource));
    assert_eq!(o.render(&mut [[0.; 2]; 64]).unwrap().frames, 0);
    retire(&c, &mut w, o);
}
#[test]
fn lead_and_nonlead_eof_use_the_unchanged_core_policy() {
    for (mic, call, expected) in [(64, 16, 64), (16, 64, 16)] {
        let (c, mut w, mut o, _) = make(
            vec![part(0, 0, vec![Track::Microphone, Track::Call])],
            vec![(0, mic, call)],
            None,
            None,
        );
        let owner = open(&c, &mut w);
        c.apply(owner, 1, request(0, Choice::Both, None)).unwrap();
        w.step();
        let mut count = 0;
        let mut heard = Vec::new();
        for _ in 0..20 {
            w.step();
            let mut data = [[0.; 2]; 32];
            let r = o.render(&mut data).unwrap();
            count += r.frames;
            heard.extend_from_slice(&data[..r.frames]);
            if w.step() == Step::Ended {
                break;
            }
        }
        assert_eq!(count, expected);
        if mic > call {
            assert!(heard[..16].iter().all(|x| *x == [1., 2.]));
            assert!(heard[16..].iter().all(|x| *x == [1., 0.]));
        }
        assert_eq!(c.snapshot().unwrap().phase, Phase::Ended);
        retire(&c, &mut w, o);
    }
}
#[test]
fn explicit_turn_and_part_rollover_keep_offsets_once() {
    let (c, mut w, mut o, _) = make(
        vec![
            part(0, 0, vec![Track::Microphone]),
            part(1, 1000, vec![Track::Call]),
        ],
        vec![(0, 16, 0), (1, 0, 32)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Both, None)).unwrap();
    w.step();
    let mut count = 0;
    for _ in 0..30 {
        w.step();
        let r = o.render(&mut [[0.; 2]; 64]).unwrap();
        count += r.frames;
        w.step();
        if c.snapshot().unwrap().phase == Phase::Ended {
            break;
        }
    }
    assert_eq!(count, 48);
    assert_eq!(c.snapshot().unwrap().position_ms, 1002);
    c.apply(owner, 2, request(1000, Choice::Call, Some(1001)))
        .unwrap();
    w.step();
    let mut count = 0;
    for _ in 0..20 {
        w.step();
        count += o.render(&mut [[0.; 2]; 64]).unwrap().frames;
        w.step();
        if c.snapshot().unwrap().phase == Phase::Ended {
            break;
        }
    }
    assert_eq!(count, 16);
    assert_eq!(c.snapshot().unwrap().position_ms, 1001);
    retire(&c, &mut w, o);
}
#[test]
fn full_ready_and_progress_queues_do_not_repeat_converted_input() {
    let (c, mut w, mut o, _) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 20000, 0)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    w.step();
    for _ in 0..200 {
        w.step();
    }
    let mut count = 0;
    for _ in 0..1000 {
        w.step();
        count += o.render(&mut [[0.; 2]; 256]).unwrap().frames;
        if w.step() == Step::Ended {
            break;
        }
    }
    assert_eq!(count, 20000);
    assert_eq!(c.snapshot().unwrap().phase, Phase::Ended);
    retire(&c, &mut w, o);
}
#[test]
fn copied_partial_buffer_cancel_is_observed_without_retracting_its_prefix() {
    let (c, mut w, mut o, _) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 4096, 0)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    w.step();
    w.step();
    let gate = Gate::new();
    let hook = gate.clone();
    let job = std::thread::spawn(move || {
        let mut fired = false;
        test_hooks::install(move |p| {
            if p == test_hooks::Point::Copied && !fired {
                fired = true;
                hook.block();
            }
        });
        let mut data = [[0.; 2]; 64];
        let report = o.render(&mut data).unwrap();
        test_hooks::clear();
        (o, data, report)
    });
    gate.arrived.wait();
    c.pause(owner, 2).unwrap();
    gate.resume.wait();
    let (mut o, data, report) = job.join().unwrap();
    assert_eq!(report.frames, 64);
    assert_eq!(data, [[1., 0.]; 64]);
    w.step();
    assert_eq!(o.render(&mut [[9.; 2]; 64]).unwrap().frames, 0);
    assert_eq!(c.snapshot().unwrap().position_ms, 4);
    retire(&c, &mut w, o);
}
#[test]
fn cancellation_drain_retains_a_future_packet_from_actual_worker_replacement() {
    let (c, mut w, mut o, _) = make(
        vec![
            part(0, 0, vec![Track::Microphone]),
            part(1, 1000, vec![Track::Call]),
        ],
        vec![(0, 4096, 0), (1, 0, 4096)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    w.step();
    w.step();
    let gate = Gate::new();
    let hook = gate.clone();
    let job = std::thread::spawn(move || {
        let mut fired = false;
        test_hooks::install(move |p| {
            if p == test_hooks::Point::GateObserved && !fired {
                fired = true;
                hook.block();
            }
        });
        let r = o.render(&mut [[0.; 2]; 64]).unwrap();
        test_hooks::clear();
        (o, r)
    });
    gate.arrived.wait();
    c.apply(owner, 2, request(1000, Choice::Call, None))
        .unwrap();
    assert_eq!(w.step(), Step::Prepared);
    assert_eq!(w.step(), Step::Advanced);
    gate.resume.wait();
    let (mut o, old) = job.join().unwrap();
    assert_eq!(old.frames, 0);
    let mut data = [[0.; 2]; 64];
    let r = o.render(&mut data).unwrap();
    assert_eq!(r.frames, 64);
    assert_eq!(data, [[0., 2.1]; 64]);
    retire(&c, &mut w, o);
}
#[test]
fn retirement_pending_and_quarantine_never_claim_release() {
    let (c, mut w, o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 4096, 0)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    w.step();
    e.stop.store(1, Ordering::Release);
    c.pause(owner, 2).unwrap();
    assert_eq!(w.step(), Step::Stopping);
    assert_eq!(c.snapshot().unwrap().phase, Phase::Stopping);
    e.stop.store(0, Ordering::Release);
    assert_eq!(w.step(), Step::Idle);
    retire(&c, &mut w, o);
    let (c, mut w, o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 64, 0)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    w.step();
    e.stop.store(2, Ordering::Release);
    c.pause(owner, 2).unwrap();
    assert_eq!(w.step(), Step::Failed(Fault::Cleanup));
    assert_eq!(c.snapshot().unwrap().phase, Phase::Quarantined);
    assert_eq!(c.open(2, Key::new(1, 1).unwrap()), Err(Fault::Busy));
    drop(o);
    drop(w);
}
#[test]
fn catalog_and_checked_mapping_bounds_are_not_guessed() {
    assert_eq!(Key::new(0, 1), Err(Fault::Invalid));
    assert!(Ticket::validated(
        Key::new(1, 1).unwrap(),
        1,
        vec![part(0, 0, vec![]), part(0, 1, vec![])]
    )
    .is_err());
    assert!(Request::validated(u64::MAX, Choice::Both, None, None).is_err());
    assert!(Mapping::explicit(0, 0, 0, 1, None).is_err());
    let m = Mapping::explicit(u64::MAX, 0, 1, 1, None).unwrap();
    assert_eq!(m.source_at(1), Err(Fault::Mapping));
    let (c, mut w, o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 16, 0)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    e.valid.store(0, Ordering::Release);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    assert_eq!(w.step(), Step::Failed(Fault::CatalogChanged));
    assert!(!c.snapshot().unwrap().native_available);
    retire(&c, &mut w, o);
}

#[test]
fn contradictory_renderer_terminal_is_rejected_without_an_inferred_tail() {
    let (c, mut w, mut o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 16, 0)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    e.bad_mapping.store(1, Ordering::Release);
    c.apply(
        owner,
        1,
        Request::validated(0, Choice::Microphone, Some(2), Some(9)).unwrap(),
    )
    .unwrap();
    w.step();
    let mut rejected = false;
    for _ in 0..20 {
        if w.step() == Step::Failed(Fault::Mapping) {
            rejected = true;
            break;
        }
        o.render(&mut [[0.; 2]; 32]).unwrap();
    }
    assert!(rejected);
    assert_eq!(c.snapshot().unwrap().fault, Some(Fault::Mapping));
    assert_eq!(c.snapshot().unwrap().active_turn, None);
    retire(&c, &mut w, o);
}
#[test]
fn unavailable_native_backend_never_admits_prepared_samples() {
    let calls = Arc::new(AtomicUsize::new(0));
    let valid = Arc::new(AtomicU8::new(1));
    let ticket = Ticket::validated(
        Key::new(1, 1).unwrap(),
        1,
        vec![part(0, 0, vec![Track::Microphone])],
    )
    .unwrap();
    let (c, mut w, mut o) = worker::create(
        Cat {
            ticket,
            gate: None,
            calls: calls.clone(),
            valid,
        },
        Decode {
            lengths: vec![(0, 16, 0)],
            part: 0,
            gate: None,
            reads: calls.clone(),
            closes: calls,
            close_fails: false,
        },
        Render {
            start: 0,
            written: 0,
            invalid_terminal: Arc::new(AtomicU8::new(0)),
        },
        Unavailable,
    )
    .unwrap();
    let owner = c.open(1, Key::new(1, 1).unwrap()).unwrap();
    assert_eq!(w.step(), Step::Opened);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    assert_eq!(w.step(), Step::Failed(Fault::NativeUnavailable));
    assert!(!c.snapshot().unwrap().native_available);
    assert_eq!(o.render(&mut [[0.; 2]; 32]).unwrap().frames, 0);
    c.shutdown().unwrap();
    assert_eq!(w.step(), Step::Stopping);
    drop(o);
    assert_eq!(w.step(), Step::Retired);
}

#[test]
fn catalog_revocation_during_a_read_never_admits_the_stale_return() {
    let gate = Gate::new();
    let (c, mut w, mut o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 4096, 0)],
        None,
        Some(gate.clone()),
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Microphone, None))
        .unwrap();
    w.step();
    let job = std::thread::spawn(move || {
        let step = w.step();
        (w, step)
    });
    gate.arrived.wait();
    e.valid.store(0, Ordering::Release);
    gate.resume.wait();
    let (mut w, step) = job.join().unwrap();
    assert_eq!(step, Step::Failed(Fault::CatalogChanged));
    assert_eq!(o.render(&mut [[0.; 2]; 64]).unwrap().frames, 0);
    retire(&c, &mut w, o);
}
#[test]
fn retired_nonce_capacity_refuses_new_open_without_growing_the_mailbox() {
    let (c, mut w, o, e) = make(
        vec![part(0, 0, vec![Track::Microphone])],
        vec![(0, 16, 0)],
        None,
        None,
    );
    let mut last = None;
    for nonce in 1..=playback::controller::MAX_RETIRED_NONCES as u64 {
        last = Some(c.open(nonce, Key::new(1, 1).unwrap()).unwrap());
    }
    assert_eq!(
        c.open(
            playback::controller::MAX_RETIRED_NONCES as u64 + 1,
            Key::new(1, 1).unwrap()
        ),
        Err(Fault::Exhausted)
    );
    assert_eq!(e.catalog.load(Ordering::Relaxed), 0);
    assert_eq!(w.step(), Step::Opened);
    assert_eq!(e.catalog.load(Ordering::Relaxed), 1);
    c.release(last.unwrap()).unwrap();
    w.step();
    retire(&c, &mut w, o);
}

#[test]
fn empty_lead_span_acknowledges_terminal_without_starting_a_sibling() {
    let (c, mut w, mut o, _) = make(
        vec![part(0, 0, vec![Track::Microphone, Track::Call])],
        vec![(0, 0, 4096)],
        None,
        None,
    );
    let owner = open(&c, &mut w);
    c.apply(owner, 1, request(0, Choice::Both, None)).unwrap();
    assert_eq!(w.step(), Step::Prepared);
    assert_eq!(w.step(), Step::Buffered);
    let report = o.render(&mut [[0.; 2]; 64]).unwrap();
    assert_eq!(report.frames, 0);
    assert_eq!(report.terminal, Some(handoff::Terminal::Ended));
    assert_eq!(w.step(), Step::Ended);
    assert_eq!(c.snapshot().unwrap().position_ms, 0);
    retire(&c, &mut w, o);
}
