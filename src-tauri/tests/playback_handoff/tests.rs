use super::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    thread,
    time::{Duration, Instant},
};
thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static EVENTS: Cell<[u64;3]> = const { Cell::new([0;3]) };
}
struct Tracked;
fn event(i: usize) {
    if ACTIVE.try_with(Cell::get).unwrap_or(false) {
        let _ = EVENTS.try_with(|v| {
            let mut a = v.get();
            a[i] += 1;
            v.set(a);
        });
    }
}
unsafe impl GlobalAlloc for Tracked {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        event(0);
        unsafe { System.alloc(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        event(1);
        unsafe { System.realloc(p, l, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        event(2);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static ALLOCATOR: Tracked = Tracked;
fn measured<T>(f: impl FnOnce() -> T) -> (T, [u64; 3]) {
    EVENTS.with(|v| v.set([0; 3]));
    ACTIVE.with(|v| v.set(true));
    let result = f();
    ACTIVE.with(|v| v.set(false));
    (result, EVENTS.with(Cell::get))
}
fn pull(mut output: Output, count: usize) -> (Output, [Frame; MAX_CALLBACK], Report) {
    thread::spawn(move || {
        let mut data = [[9.; 2]; MAX_CALLBACK];
        let (result, events) = measured(|| output.render(&mut data[..count]));
        assert_eq!(events, [0; 3]);
        let report = result.unwrap();
        println!("callback epoch={} frames={} pops={} stale={} consumed={:?} terminal={:?} allocator={events:?}", report.lease_epoch, report.frames, report.pops, report.stale, report.consumed, report.terminal);
        (output, data, report)
    })
    .join()
    .unwrap()
}
fn close(output: Output) {
    let events = thread::spawn(move || measured(|| drop(output)).1)
        .join()
        .unwrap();
    assert_eq!(events, [0; 3]);
    println!("callback_endpoint_drop_allocator={events:?}");
}
fn retire(worker: &mut Worker, control: &mut Control) {
    let (ok, events) = measured(|| worker.try_retire());
    assert!(ok);
    assert!(events[2] > 0);
    let (ok2, events2) = measured(|| control.try_retire());
    assert!(ok2);
    assert!(events2[2] > 0);
    println!(
        "final_ready_free_off_callback={events:?} final_receipt_free_off_callback={events2:?}"
    );
}
struct FakeConverter {
    pending: Option<Lease>,
    count: usize,
    output: [Frame; BLOCK],
}
impl FakeConverter {
    fn new() -> Self {
        Self {
            pending: None,
            count: 0,
            output: [[0.; 2]; BLOCK],
        }
    }
    fn stage(&mut self, lease: Lease, count: usize, value: f32) {
        self.pending = Some(lease);
        self.count = count;
        self.output.fill([value, -value]);
    }
    fn complete(&mut self, worker: &mut Worker) -> Result<(), Error> {
        worker.push(self.pending.take().unwrap(), &self.output[..self.count])
    }
}

#[test]
fn paired_sequence_partial_blocks_and_exclusive_terminal() {
    let admission = Admission::new();
    let (mut w, mut o, mut c) = admission.open().unwrap();
    let lease = w.begin(7, 0).unwrap();
    let mut expected = [[0.; 2]; BLOCK];
    for (i, pair) in expected.iter_mut().enumerate() {
        *pair = [i as f32, -(i as f32)];
    }
    w.push(lease, &expected).unwrap();
    w.push(lease, &expected[..67]).unwrap();
    w.finish(lease).unwrap();
    assert_eq!(w.prepared_cursor(lease), Ok(323));
    let (output, quiet, r) = pull(o, 37);
    o = output;
    assert_eq!(r.frames, 0);
    assert_eq!(r.consumed, None);
    assert_eq!(quiet[..37], [[0.; 2]; 37]);
    c.admit(lease).unwrap();
    let mut index = 0;
    for count in [1, 17, 37, 128, 73, 101] {
        let (output, data, r) = pull(o, count);
        o = output;
        for sample in &data[..r.frames] {
            let at = if index < BLOCK { index } else { index - BLOCK };
            assert_eq!(*sample, expected[at]);
            index += 1;
        }
        assert!(data[r.frames..count].iter().all(|x| *x == [0.; 2]));
        assert!(r.pops <= POP_BUDGET);
        assert_eq!(r.consumed, Some(index as u64));
    }
    assert_eq!(index, 323);
    assert_eq!(c.terminal(lease), Some(Terminal::Ended));
    assert!(c.progress().is_some());
    for _ in 0..4 {
        let (output, data, r) = pull(o, 19);
        o = output;
        assert_eq!(r.frames, 0);
        assert_eq!(r.terminal, Some(Terminal::Ended));
        assert_eq!(data[..19], [[0.; 2]; 19]);
    }
    assert_eq!(w.push(lease, &[[1.; 2]]), Err(Error::Closed));
    close(o);
    retire(&mut w, &mut c);
    drop(w);
    drop(c);
    let (mut w, o, mut c) = admission.open().unwrap();
    close(o);
    retire(&mut w, &mut c);
}

#[test]
fn cold_and_stalled_fake_converter_never_advances_consumed_cursor() {
    let a = Admission::new();
    let (mut w, mut o, mut c) = a.open().unwrap();
    let l = w.begin(0, 0).unwrap();
    c.admit(l).unwrap();
    let mut converter = FakeConverter::new();
    converter.stage(l, 64, 0.25);
    for _ in 0..3 {
        let (out, data, r) = pull(o, 32);
        o = out;
        assert_eq!(r.frames, 0);
        assert_eq!(r.consumed, None);
        assert_eq!(data[..32], [[0.; 2]; 32]);
    }
    assert_eq!(w.prepared_cursor(l), Ok(0));
    converter.complete(&mut w).unwrap();
    assert_eq!(w.prepared_cursor(l), Ok(64));
    let (out, _, r) = pull(o, 64);
    o = out;
    assert_eq!(r.consumed, Some(64));
    converter.stage(l, 16, 0.5);
    let (out, data, r) = pull(o, 64);
    o = out;
    assert_eq!(r.frames, 0);
    assert_eq!(r.consumed, Some(64));
    assert_eq!(data[..64], [[0.; 2]; 64]);
    converter.complete(&mut w).unwrap();
    w.finish(l).unwrap();
    let (out, data, r) = pull(o, 64);
    o = out;
    assert_eq!(r.frames, 16);
    assert_eq!(r.consumed, Some(80));
    assert_eq!(data[..16], [[0.5, -0.5]; 16]);
    close(o);
    retire(&mut w, &mut c);
}

#[test]
fn full_queue_bounds_stale_draining_and_matching_packet_admission() {
    let a = Admission::new();
    let (mut w, mut o, mut c) = a.open().unwrap();
    let old = w.begin(0, 0).unwrap();
    for _ in 0..SLOTS {
        w.push(old, &[[0.9; 2]; BLOCK]).unwrap();
    }
    let before = w.prepared_cursor(old);
    assert_eq!(w.push(old, &[[0.9; 2]]), Err(Error::Full));
    assert_eq!(w.finish(old), Err(Error::Full));
    assert_eq!(w.prepared_cursor(old), before);
    let fresh = w.begin(1, 0).unwrap();
    let mut stale = 0;
    let (out, _, r) = pull(o, 64);
    o = out;
    assert_eq!(r.frames, 0);
    assert_eq!(r.pops, POP_BUDGET);
    stale += r.stale;
    w.push(fresh, &[[0.25, -0.25]; 96]).unwrap();
    w.finish(fresh).unwrap();
    for _ in 0..8 {
        let (out, data, r) = pull(o, 64);
        o = out;
        assert_eq!(r.frames, 0);
        assert!(r.pops <= POP_BUDGET);
        assert_eq!(data[..64], [[0.; 2]; 64]);
        stale += r.stale;
    }
    assert_eq!(stale, SLOTS);
    assert_eq!(w.prepared_cursor(fresh), Ok(96));
    c.admit(fresh).unwrap();
    let (out, data, r) = pull(o, 64);
    o = out;
    assert_eq!(r.frames, 64);
    assert_eq!(r.consumed, Some(64));
    assert_eq!(data[..64], [[0.25, -0.25]; 64]);
    let (out, data, r) = pull(o, 64);
    o = out;
    assert_eq!(r.frames, 32);
    assert_eq!(data[..32], [[0.25, -0.25]; 32]);
    assert!(r.receipt_dropped);
    assert_eq!(c.terminal(fresh), Some(Terminal::Ended));
    assert_eq!(c.terminal(old), None);
    for _ in 0..3 {
        let (out, _, r) = pull(o, 16);
        o = out;
        assert_eq!(r.frames, 0);
        assert!(r.receipt_dropped);
        assert_eq!(c.terminal(fresh), Some(Terminal::Ended));
    }
    close(o);
    retire(&mut w, &mut c);
}

#[test]
fn cancellation_before_admission_during_partial_and_under_queue_pressure() {
    for mode in 0..3 {
        let a = Admission::new();
        let (mut w, mut o, mut c) = a.open().unwrap();
        let l = w.begin(0, 0).unwrap();
        let packets = if mode == 2 { SLOTS } else { 1 };
        for _ in 0..packets {
            w.push(l, &[[0.75, -0.75]; BLOCK]).unwrap();
        }
        let mut copied = 0;
        if mode == 1 {
            c.admit(l).unwrap();
            let (out, data, r) = pull(o, 17);
            o = out;
            copied = 17;
            assert_eq!(data[..17], [[0.75, -0.75]; 17]);
            assert_eq!(r.consumed, Some(17));
        }
        c.cancel(l).unwrap();
        assert_eq!(c.admit(l), Err(Error::Closed));
        assert_eq!(w.push(l, &[[f32::NAN; 2]]), Err(Error::Closed));
        for _ in 0..9 {
            let (out, data, r) = pull(o, 31);
            o = out;
            assert_eq!(r.frames, 0);
            assert!(r.pops <= POP_BUDGET);
            assert_eq!(data[..31], [[0.; 2]; 31]);
            if copied > 0 {
                assert_eq!(r.consumed, Some(copied));
            }
        }
        assert_eq!(c.terminal(l), Some(Terminal::Cancelled));
        close(o);
        retire(&mut w, &mut c);
    }
}

#[test]
fn replacement_rejects_delayed_converter_output_and_discards_old_partial() {
    let a = Admission::new();
    let (mut w, mut o, mut c) = a.open().unwrap();
    let old = w.begin(4, 100).unwrap();
    let mut converter = FakeConverter::new();
    converter.stage(old, 8, 0.7);
    w.push(old, &[[0.1, -0.1]; 128]).unwrap();
    c.admit(old).unwrap();
    let (out, data, r) = pull(o, 16);
    o = out;
    assert_eq!(r.consumed, Some(116));
    assert_eq!(data[..16], [[0.1, -0.1]; 16]);
    let fresh = w.begin(5, 0).unwrap();
    assert_eq!(converter.complete(&mut w), Err(Error::Stale));
    assert_eq!(w.push(old, &[[f32::NAN; 2]]), Err(Error::Stale));
    assert_eq!(c.cancel(old), Err(Error::Stale));
    assert_eq!(w.fail(old), Err(Error::Stale));
    converter.stage(fresh, 4, 0.3);
    converter.complete(&mut w).unwrap();
    w.finish(fresh).unwrap();
    c.admit(fresh).unwrap();
    let (out, data, r) = pull(o, 64);
    o = out;
    assert_eq!(r.frames, 4);
    assert_eq!(r.stale, 1);
    assert_eq!(r.part, Some(5));
    assert_eq!(r.consumed, Some(4));
    assert_eq!(data[..4], [[0.3, -0.3]; 4]);
    close(o);
    retire(&mut w, &mut c);
}

#[test]
fn producer_failure_before_first_block_or_midstream_is_persistent_and_retires_off_callback() {
    for midstream in [false, true] {
        let a = Admission::new();
        let (mut w, mut o, mut c) = a.open().unwrap();
        let l = w.begin(0, 0).unwrap();
        c.admit(l).unwrap();
        if midstream {
            w.push(l, &[[0.5; 2]; BLOCK]).unwrap();
            let (out, _, r) = pull(o, 13);
            o = out;
            assert_eq!(r.consumed, Some(13));
        }
        let worker = thread::spawn(move || {
            w.fail(l).unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            while !w.ready.as_ref().unwrap().is_abandoned() {
                assert!(Instant::now() < until);
                thread::yield_now();
            }
            let (ok, events) = measured(|| w.try_retire());
            assert!(ok);
            assert!(events[2] > 0);
            events
        });
        let mut failed = false;
        for _ in 0..1000 {
            let (out, _, r) = pull(o, 16);
            o = out;
            if r.terminal == Some(Terminal::Failed) {
                failed = true;
                break;
            }
            thread::yield_now();
        }
        assert!(failed);
        assert_eq!(c.terminal(l), Some(Terminal::Failed));
        for _ in 0..3 {
            let (out, data, r) = pull(o, 16);
            o = out;
            assert_eq!(r.frames, 0);
            assert_eq!(r.terminal, Some(Terminal::Failed));
            assert_eq!(data[..16], [[0.; 2]; 16]);
        }
        close(o);
        let events = worker.join().unwrap();
        assert!(events[2] > 0);
        let (ok, events) = measured(|| c.try_retire());
        assert!(ok);
        assert!(events[2] > 0);
    }
}

#[test]
fn bounds_nonfinite_owner_and_epoch_exhaustion_fail_closed() {
    let counter = AtomicU64::new(u64::MAX);
    assert_eq!(allocate_owner(&counter), Err(Error::OwnerExhausted));
    assert_eq!(counter.load(Ordering::Relaxed), u64::MAX);
    let a = Admission::new();
    let (mut w, mut o, mut c) = a.open().unwrap();
    let l = w.begin(0, u64::MAX - 2).unwrap();
    assert_eq!(w.push(l, &[]), Err(Error::Bounds));
    assert_eq!(w.push(l, &[[0.; 2]; BLOCK + 1]), Err(Error::Bounds));
    assert_eq!(w.push(l, &[[0.; 2]; 3]), Err(Error::Bounds));
    assert_eq!(w.push(l, &[[f32::INFINITY; 2]]), Err(Error::NonFinite));
    assert_eq!(w.push(l, &[[f32::NAN; 2]]), Err(Error::NonFinite));
    assert_eq!(w.prepared_cursor(l), Ok(u64::MAX - 2));
    let foreign = Lease {
        owner: l.owner.wrapping_add(1),
        ..l
    };
    assert_eq!(c.admit(foreign), Err(Error::Stale));
    assert_eq!(c.cancel(foreign), Err(Error::Stale));
    w.push(l, &[[0.5; 2]; 2]).unwrap();
    assert_eq!(w.prepared_cursor(l), Ok(u64::MAX));
    c.admit(l).unwrap();
    let (out, _, r) = pull(o, 2);
    o = out;
    assert_eq!(r.consumed, Some(u64::MAX));
    w.next = MAX_EPOCH;
    assert_eq!(w.begin(1, 0), Err(Error::EpochExhausted));
    let (out, data, r) = pull(o, 32);
    o = out;
    assert_eq!(r.terminal, Some(Terminal::Failed));
    assert_eq!(data[..32], [[0.; 2]; 32]);
    let mut invalid = [[7.; 2]; MAX_CALLBACK + 1];
    let (result, events) = measured(|| o.render(&mut invalid));
    assert_eq!(result, Err(Error::Bounds));
    assert_eq!(events, [0; 3]);
    assert_eq!(invalid, [[7.; 2]; MAX_CALLBACK + 1]);
    close(o);
    retire(&mut w, &mut c);
}

#[test]
fn eight_hour_logical_cursor_uses_the_same_fixed_slots_and_no_duration_storage() {
    let a = Admission::new();
    let (mut w, mut o, mut c) = a.open().unwrap();
    let at = 8 * 60 * 60 * 48_000;
    let l = w.begin(99, at).unwrap();
    w.push(l, &[[0.125, -0.125]; 3]).unwrap();
    w.finish(l).unwrap();
    c.admit(l).unwrap();
    let (out, data, r) = pull(o, 16);
    o = out;
    assert_eq!(r.consumed, Some(at + 3));
    assert_eq!(r.frames, 3);
    assert_eq!(data[..3], [[0.125, -0.125]; 3]);
    assert_eq!(w.ready.as_ref().unwrap().buffer().capacity(), SLOTS);
    assert!(SLOTS * std::mem::size_of::<Packet>() + 2 * MAX_CALLBACK * 8 + 65536 < 8 * 1024 * 1024);
    println!("fixed_ready_slots={SLOTS} packet_bytes={} ready_payload_bound={} max_callback={MAX_CALLBACK} pop_budget={POP_BUDGET}",std::mem::size_of::<Packet>(),SLOTS*std::mem::size_of::<Packet>());
    close(o);
    retire(&mut w, &mut c);
}

#[test]
fn concurrent_replacement_preserves_one_lease_per_delivered_buffer() {
    let a = Admission::new();
    let (mut w, mut o, mut c) = a.open().unwrap();
    let callback = thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(10);
        let mut buffer = [[0.; 2]; 73];
        let mut calls = 0;
        let mut observed = 0;
        loop {
            let (result, events) = measured(|| o.render(&mut buffer));
            assert_eq!(events, [0; 3]);
            let r = result.unwrap();
            calls += 1;
            assert!(r.pops <= POP_BUDGET);
            for frame in &buffer[..r.frames] {
                assert_eq!(*frame, [r.lease_epoch as f32, -(r.lease_epoch as f32)]);
                observed += 1;
            }
            assert!(buffer[r.frames..].iter().all(|x| *x == [0.; 2]));
            if r.terminal == Some(Terminal::Ended) {
                assert_eq!(r.lease_epoch, 64);
                break;
            }
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        assert_eq!(measured(|| drop(o)).1, [0; 3]);
        (calls, observed)
    });
    let worker = thread::spawn(move || {
        let mut final_lease = None;
        for part in 0..64 {
            let l = w.begin(part, 0).unwrap();
            w.shared().admit(l).unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            loop {
                match w.push(l, &[[l.epoch as f32, -(l.epoch as f32)]; 64]) {
                    Ok(()) => break,
                    Err(Error::Full) => {
                        assert!(Instant::now() < until);
                        thread::yield_now();
                    }
                    Err(e) => panic!("{e:?}"),
                }
            }
            final_lease = Some(l);
        }
        let last = final_lease.unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while w.finish(last) == Err(Error::Full) {
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        while !w.ready.as_ref().unwrap().is_abandoned() {
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        assert!(w.try_retire());
        last
    });
    let (calls, observed) = callback.join().unwrap();
    let last = worker.join().unwrap();
    assert_eq!(c.terminal(last), Some(Terminal::Ended));
    assert!(c.try_retire());
    println!("concurrent_callback_calls={calls} accepted_frames={observed}");
}

#[test]
fn premature_owner_drop_quarantines_one_fixed_pair_and_blocks_readmission() {
    let a = Admission::new();
    let (mut w, mut o, c) = a.open().unwrap();
    let lease = w.begin(0, 0).unwrap();
    assert!(matches!(a.open(), Err(Error::Busy)));
    // Deliberate caller lifetime violation: fail safe, never transfer final frees
    // to callback. This one admission remains unavailable, not a deferred list.
    drop(w);
    let (out, data, report) = pull(o, 16);
    o = out;
    assert_eq!(report.terminal, Some(Terminal::Failed));
    assert_eq!(report.frames, 0);
    assert_eq!(data[..16], [[0.; 2]; 16]);
    assert_eq!(c.terminal(lease), Some(Terminal::Failed));
    drop(c);
    close(o);
    assert!(matches!(a.open(), Err(Error::Busy)));
    println!("quarantined_pairs_for_this_admission=1 readmission=false callback_free=0");
}

#[test]
fn malformed_packet_header_fails_closed_without_callback_allocation() {
    let a = Admission::new();
    let (mut w, mut o, mut c) = a.open().unwrap();
    let l = w.begin(0, 0).unwrap();
    c.admit(l).unwrap();
    let mut malformed = Packet::marker(l, 0);
    malformed.count = 1; // terminal cannot claim data
    w.ready.as_mut().unwrap().push(malformed).ok().unwrap();
    let (out, data, r) = pull(o, 16);
    o = out;
    assert_eq!(r.frames, 0);
    assert_eq!(r.terminal, Some(Terminal::Failed));
    assert_eq!(data[..16], [[0.; 2]; 16]);
    assert_eq!(w.push(l, &[[0.5; 2]]), Err(Error::Closed));
    assert_eq!(c.terminal(l), Some(Terminal::Failed));
    close(o);
    retire(&mut w, &mut c);
}
