//! Exact-module standalone tests: rustc --edition=2021 --test this file.
//! Intentionally no Cargo/app wiring. All data are synthetic numeric frame tags.
#[path = "playback_core.rs"]
mod playback;

use playback::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

// Test-binary-only instrumentation, not part of the core or application allocator.
// Const thread-local cells avoid recursive allocations and isolate parallel tests.
thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static COUNTS: Cell<[usize; 4]> = const { Cell::new([0; 4]) };
}
struct Allocator;
fn record(index: usize, bytes: usize) {
    if COUNTING.try_with(Cell::get).unwrap_or(false) {
        let _ = COUNTS.try_with(|counts| {
            let mut values = counts.get();
            values[index] += 1;
            values[3] += bytes;
            counts.set(values);
        });
    }
}
// SAFETY: every allocation is forwarded unchanged to System. Instrumentation
// uses only non-allocating thread-local Cells and never inspects returned memory.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(0, layout.size());
        // SAFETY: preserve GlobalAlloc's caller-provided layout contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record(2, 0);
        // SAFETY: pointer/layout are forwarded to their allocating system allocator.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(1, size);
        // SAFETY: preserve the original allocation and requested resize contract.
        unsafe { System.realloc(ptr, layout, size) }
    }
}
#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

fn counted<T>(run: impl FnOnce() -> T) -> (T, [usize; 4]) {
    COUNTS.with(|counts| counts.set([0; 4]));
    COUNTING.with(|active| active.set(true));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTING.with(|active| active.set(false));
        }
    }
    let reset = Reset;
    let result = run();
    drop(reset);
    (result, COUNTS.with(Cell::get))
}
fn both(frame: u64, until: Option<u64>) -> Start {
    Start {
        part: 0,
        frame,
        selected: Selection::Both,
        lead: Track::Microphone,
        turn_end: until,
    }
}
fn buffer() -> PullBuffer {
    [[99.0; 2]; MAX_PULL_FRAMES]
}

#[test]
fn construction_has_exact_fixed_sample_allocations_and_drop_is_control_owned() {
    let (p, allocation) = counted(|| std::hint::black_box(Transport::new().unwrap()));
    assert_eq!(allocation, [2, 0, 0, QUEUE_SAMPLE_BYTES]);
    assert_eq!(QUEUE_SAMPLE_BYTES, 25_600);
    let (_, freeing) = counted(|| drop(p));
    assert_eq!(freeing, [0, 0, 2, 0]);
}

#[test]
fn either_lane_can_arrive_first_but_neither_is_consumed_alone() {
    for first in [Track::Microphone, Track::Call] {
        let mut p = Transport::new().unwrap();
        let token = p.begin(both(0, None)).unwrap();
        p.push(token, first, 0, &[0.1, 0.2, 0.3]).unwrap();
        let mut out = buffer();
        let r = p.pull(&mut out, 2).unwrap();
        assert_eq!((r.frames, r.position, r.phase), (0, 0, Phase::Buffering));
        assert!(out.iter().all(|v| *v == [0.0; 2]));
        assert_eq!(p.buffered_frames(first), 3);
        let second = if first == Track::Microphone {
            Track::Call
        } else {
            Track::Microphone
        };
        p.push(token, second, 0, &[0.4, 0.5, 0.6]).unwrap();
        assert_eq!(p.pull(&mut out, 2).unwrap().position, 2);
        let expected = if first == Track::Microphone {
            [[0.1, 0.4], [0.2, 0.5]]
        } else {
            [[0.4, 0.1], [0.5, 0.2]]
        };
        assert_eq!(out[..2], expected);
    }
}

#[test]
fn starvation_mid_block_freezes_the_shared_cursor_and_resumes_contiguously() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(100, None)).unwrap();
    p.push(t, Track::Microphone, 100, &[1., 2., 3.]).unwrap();
    p.push(t, Track::Call, 100, &[4.]).unwrap();
    let mut out = buffer();
    let r = p.pull(&mut out, 3).unwrap();
    assert_eq!((r.frames, r.position, r.phase), (1, 101, Phase::Buffering));
    assert_eq!(out[0], [1., 4.]);
    assert!(out[1..].iter().all(|v| *v == [0.; 2]));
    assert_eq!(p.pull(&mut out, 3).unwrap().position, 101);
    p.push(t, Track::Call, 101, &[5., 6.]).unwrap();
    assert_eq!(p.pull(&mut out, 3).unwrap().position, 103);
    assert_eq!(out[..2], [[2., 5.], [3., 6.]]);
}

#[test]
fn turn_end_is_exclusive_even_inside_a_larger_pull() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(10, Some(13))).unwrap();
    for track in [Track::Microphone, Track::Call] {
        p.push(t, track, 10, &[1., 2., 3., 4., 5.]).unwrap();
    }
    let mut out = buffer();
    let r = p.pull(&mut out, 8).unwrap();
    assert_eq!(
        (r.frames, r.position, r.phase, r.end),
        (3, 13, Phase::Ended, Some(End::Turn))
    );
    assert_eq!(out[..3], [[1., 1.], [2., 2.], [3., 3.]]);
    assert!(out[3..].iter().all(|v| *v == [0.; 2]));
    assert_eq!(p.pull(&mut out, 8).unwrap().frames, 0);
    assert_eq!(p.push(t, Track::Call, 15, &[6.]), Err(Error::Inactive));
}

#[test]
fn empty_or_past_turn_range_cannot_admit_a_start() {
    for end in [9, 10] {
        let mut p = Transport::new().unwrap();
        let t = p.begin(both(10, Some(end))).unwrap();
        assert_eq!(p.push(t, Track::Call, 10, &[1.]), Err(Error::Inactive));
        let r = p.pull(&mut buffer(), 1).unwrap();
        assert_eq!((r.frames, r.position, r.end), (0, 10, Some(End::Turn)));
    }
}

#[test]
fn cancel_retires_current_data_and_all_late_messages() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(0, None)).unwrap();
    for track in [Track::Microphone, Track::Call] {
        p.push(t, track, 0, &[1.]).unwrap();
    }
    p.cancel(t).unwrap();
    let mut out = buffer();
    let r = p.pull(&mut out, 1).unwrap();
    assert_eq!((r.frames, r.position, r.phase), (0, 0, Phase::Cancelled));
    assert!(out.iter().all(|v| *v == [0.; 2]));
    assert_eq!(p.buffered_frames(Track::Microphone), 0);
    assert_eq!(p.push(t, Track::Call, 0, &[2.]), Err(Error::Inactive));
    assert_eq!(p.eof(t, Track::Microphone, 1), Err(Error::Inactive));
}

#[test]
fn replacement_rejects_old_push_eof_failure_and_cancel_without_harming_new_data() {
    let mut p = Transport::new().unwrap();
    let old = p.begin(both(0, None)).unwrap();
    p.push(old, Track::Call, 0, &[99.]).unwrap();
    let mut start = both(16, None);
    start.part = 1;
    let new = p.begin(start).unwrap();
    assert_eq!(p.push(old, Track::Call, 0, &[f32::NAN]), Err(Error::Stale));
    assert_eq!(p.eof(old, Track::Call, 1), Err(Error::Stale));
    assert_eq!(p.fail(old), Err(Error::Stale));
    assert_eq!(p.cancel(old), Err(Error::Stale));
    for track in [Track::Microphone, Track::Call] {
        p.push(new, track, 16, &[7.]).unwrap();
    }
    let mut out = buffer();
    assert_eq!(p.pull(&mut out, 1).unwrap().position, 17);
    assert_eq!(out[0], [7., 7.]);
}

#[test]
fn identical_epoch_and_part_in_another_instance_do_not_alias() {
    let mut a = Transport::new().unwrap();
    let mut b = Transport::new().unwrap();
    let ta = a.begin(both(0, None)).unwrap();
    let tb = b.begin(both(0, None)).unwrap();
    assert_ne!(ta, tb);
    assert_eq!(b.push(ta, Track::Call, 0, &[1.]), Err(Error::Stale));
    assert_eq!(b.cancel(ta), Err(Error::Stale));
    b.push(tb, Track::Call, 0, &[2.]).unwrap();
}

#[test]
fn nonlead_eof_is_zero_while_lead_continues_and_lead_eof_ends_both() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(0, None)).unwrap();
    p.push(t, Track::Microphone, 0, &[1., 2., 3., 4.]).unwrap();
    p.eof(t, Track::Microphone, 4).unwrap();
    p.push(t, Track::Call, 0, &[5., 6.]).unwrap();
    p.eof(t, Track::Call, 2).unwrap();
    let mut out = buffer();
    let r = p.pull(&mut out, 8).unwrap();
    assert_eq!((r.frames, r.position, r.end), (4, 4, Some(End::LeadEof)));
    assert_eq!(out[..4], [[1., 5.], [2., 6.], [3., 0.], [4., 0.]]);
    let t = p.begin(both(0, None)).unwrap();
    p.push(t, Track::Microphone, 0, &[1., 2.]).unwrap();
    p.eof(t, Track::Microphone, 2).unwrap();
    p.push(t, Track::Call, 0, &[5., 6., 7., 8.]).unwrap();
    p.eof(t, Track::Call, 4).unwrap();
    assert_eq!(p.pull(&mut out, 8).unwrap().position, 2);
    assert_eq!(p.buffered_frames(Track::Call), 2); // Legacy lead policy, not maximum sibling duration.
}

#[test]
fn explicit_metadata_lead_order_and_zero_length_eof_are_respected() {
    let mut p = Transport::new().unwrap();
    let mut start = both(0, None);
    start.lead = Track::Call;
    let t = p.begin(start).unwrap();
    p.eof(t, Track::Call, 0).unwrap();
    let r = p.pull(&mut buffer(), 8).unwrap();
    assert_eq!((r.frames, r.end), (0, Some(End::LeadEof)));
    let t = p.begin(both(0, None)).unwrap();
    p.eof(t, Track::Call, 0).unwrap();
    p.push(t, Track::Microphone, 0, &[1.]).unwrap();
    let mut out = buffer();
    assert_eq!(p.pull(&mut out, 1).unwrap().frames, 1);
    assert_eq!(out[0], [1., 0.]);
}

#[test]
fn ring_wrap_preserves_both_lanes_and_exact_capacity() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(0, None)).unwrap();
    let a: [f32; QUEUE_FRAMES] = std::array::from_fn(|i| i as f32);
    let b: [f32; QUEUE_FRAMES] = std::array::from_fn(|i| -(i as f32));
    p.push(t, Track::Microphone, 0, &a).unwrap();
    p.push(t, Track::Call, 0, &b).unwrap();
    assert_eq!(
        p.push(t, Track::Call, QUEUE_FRAMES as u64, &[1.]),
        Err(Error::Full)
    );
    let mut out = buffer();
    for _ in 0..3 {
        assert_eq!(p.pull(&mut out, 1024).unwrap().frames, 1024);
    }
    let c: [f32; QUEUE_FRAMES] = std::array::from_fn(|i| (i + QUEUE_FRAMES) as f32);
    let d: [f32; QUEUE_FRAMES] = std::array::from_fn(|i| -((i + QUEUE_FRAMES) as f32));
    p.push(t, Track::Microphone, 3200, &c[..3072]).unwrap();
    p.push(t, Track::Call, 3200, &d[..3072]).unwrap();
    assert_eq!(p.buffered_frames(Track::Call), QUEUE_FRAMES);
    p.pull(&mut out, 256).unwrap();
    for (i, pair) in out[..256].iter().enumerate() {
        assert_eq!(*pair, [(3072 + i) as f32, -((3072 + i) as f32)]);
    }
}

#[test]
fn nonfinite_current_data_fails_the_group_without_sanitizing_or_admitting_a_prefix() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut p = Transport::new().unwrap();
        let t = p.begin(both(0, None)).unwrap();
        p.push(t, Track::Microphone, 0, &[0.1, 0.2]).unwrap();
        assert_eq!(
            p.push(t, Track::Call, 0, &[0.1, value]),
            Err(Error::NonFinite)
        );
        let mut out = buffer();
        let r = p.pull(&mut out, 2).unwrap();
        assert_eq!((r.frames, r.position, r.phase), (0, 0, Phase::Failed));
        assert_eq!(p.buffered_frames(Track::Microphone), 0);
        assert!(out.iter().all(|v| *v == [0.; 2]));
    }
}

#[test]
fn finite_values_are_not_mixed_clipped_or_automatically_muted() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(0, None)).unwrap();
    p.push(t, Track::Microphone, 0, &[f32::MAX]).unwrap();
    p.push(t, Track::Call, 0, &[-f32::MAX]).unwrap();
    let mut out = buffer();
    p.pull(&mut out, 1).unwrap();
    assert_eq!(out[0], [f32::MAX, -f32::MAX]);
}

#[test]
fn invalid_spans_and_early_eof_do_not_change_accepted_data() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(10, None)).unwrap();
    assert_eq!(p.push(t, Track::Call, 11, &[1.]), Err(Error::InvalidSpan));
    p.push(t, Track::Call, 10, &[2., 3.]).unwrap();
    assert_eq!(p.push(t, Track::Call, 10, &[9.]), Err(Error::InvalidSpan));
    assert_eq!(p.eof(t, Track::Call, 11), Err(Error::InvalidSpan));
    assert_eq!(p.buffered_frames(Track::Call), 2);
    p.eof(t, Track::Call, 12).unwrap();
    assert_eq!(p.push(t, Track::Call, 12, &[4.]), Err(Error::InvalidSpan));
}

#[test]
fn overflow_and_invalid_lead_are_rejected_before_replacing_live_state() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(0, None)).unwrap();
    for track in [Track::Microphone, Track::Call] {
        p.push(t, track, 0, &[1.]).unwrap();
    }
    let invalid = Start {
        selected: Selection::Call,
        lead: Track::Microphone,
        ..both(0, None)
    };
    assert_eq!(p.begin(invalid), Err(Error::InvalidLead));
    assert_eq!(p.pull(&mut buffer(), 1).unwrap().position, 1);
    let t = p.begin(both(u64::MAX, None)).unwrap();
    assert_eq!(
        p.push(t, Track::Call, u64::MAX, &[1.]),
        Err(Error::Overflow)
    );
    assert_eq!(p.buffered_frames(Track::Call), 0);
    p.eof(t, Track::Microphone, u64::MAX).unwrap();
    assert_eq!(p.pull(&mut buffer(), 1).unwrap().end, Some(End::LeadEof));
}

#[test]
fn pull_request_size_is_bounded_and_clears_poison_without_consumption() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(0, None)).unwrap();
    for track in [Track::Microphone, Track::Call] {
        p.push(t, track, 0, &[1.]).unwrap();
    }
    let mut out = buffer();
    assert_eq!(p.pull(&mut out, usize::MAX), Err(Error::PullTooLarge));
    assert!(out.iter().all(|v| *v == [0.; 2]));
    assert_eq!(p.pull(&mut out, 0).unwrap().position, 0);
    assert_eq!(p.pull(&mut out, 1).unwrap().position, 1);
}

#[test]
fn selection_changes_replace_epoch_at_the_same_decoded_cursor() {
    let mut p = Transport::new().unwrap();
    let old = p.begin(both(16, None)).unwrap();
    let call = Start {
        selected: Selection::Call,
        lead: Track::Call,
        ..both(16, None)
    };
    let t = p.begin(call).unwrap();
    assert_eq!(
        p.push(t, Track::Microphone, 16, &[1.]),
        Err(Error::TrackNotSelected)
    );
    assert_eq!(p.push(old, Track::Call, 16, &[1.]), Err(Error::Stale));
    p.push(t, Track::Call, 16, &[0.5]).unwrap();
    let mut out = buffer();
    assert_eq!(p.pull(&mut out, 1).unwrap().position, 17);
    assert_eq!(out[0], [0., 0.5]);
}

#[test]
fn decoder_failure_retires_group_and_a_new_operation_can_retry() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(0, None)).unwrap();
    p.push(t, Track::Call, 0, &[1.]).unwrap();
    p.fail(t).unwrap();
    assert_eq!(p.pull(&mut buffer(), 1).unwrap().phase, Phase::Failed);
    let new = p.begin(both(0, None)).unwrap();
    assert_eq!(p.fail(t), Err(Error::Stale));
    for track in [Track::Microphone, Track::Call] {
        p.push(new, track, 0, &[2.]).unwrap();
    }
    assert_eq!(p.pull(&mut buffer(), 1).unwrap().frames, 1);
}

#[test]
fn decoded_zero_and_tail_survive_while_manifest_clamp_is_display_only() {
    let mut p = Transport::new().unwrap();
    let start = Start {
        selected: Selection::Microphone,
        ..both(0, None)
    };
    let t = p.begin(start).unwrap();
    let mut samples = [0.5; 64];
    samples[..2].fill(0.);
    p.push(t, Track::Microphone, 0, &samples).unwrap();
    p.eof(t, Track::Microphone, 64).unwrap();
    let mut out = buffer();
    let r = p.pull(&mut out, 64).unwrap();
    assert_eq!((r.frames, r.position), (64, 64));
    assert_eq!(out[..3], [[0., 0.], [0., 0.], [0.5, 0.]]);
    assert_eq!(position_ms(0, r.position), Ok(4));
    assert_eq!(slider_ms(0, r.position, 3), Ok(3));
}

#[test]
fn lifetime_operations_after_construction_do_not_allocate_reallocate_or_free() {
    let mut p = Transport::new().unwrap();
    let mut out = buffer();
    let samples = [0.25; 128];
    let (_, events) = counted(|| {
        for round in 0..1000 {
            let t = p.begin(both(round * 128, None)).unwrap();
            for track in [Track::Microphone, Track::Call] {
                p.push(t, track, round * 128, &samples).unwrap();
            }
            let r = p.pull(&mut out, 128).unwrap();
            assert_eq!(r.frames, 128);
            if round % 2 == 0 {
                p.cancel(t).unwrap();
            } else {
                p.fail(t).unwrap();
            }
        }
    });
    assert_eq!(events, [0; 4]);
}

#[test]
fn eight_hour_logical_position_and_many_wraps_keep_constant_buffers() {
    let start = 8 * 3600 * SAMPLE_RATE;
    let end = start + 1000 * 257;
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(start, Some(end))).unwrap();
    let mut a = [0.; 257];
    let mut b = [0.; 257];
    let mut out = buffer();
    let (_, events) = counted(|| {
        for block in 0..1000 {
            let frame = start + block * 257;
            for i in 0..257 {
                a[i] = ((frame + i as u64) % 2048) as f32 / 2048.;
                b[i] = -a[i];
            }
            p.push(t, Track::Microphone, frame, &a).unwrap();
            p.push(t, Track::Call, frame, &b).unwrap();
            let r = p.pull(&mut out, 257).unwrap();
            assert_eq!(r.position, frame + 257);
            for i in 0..257 {
                assert_eq!(out[i], [a[i], b[i]]);
            }
            assert_eq!(p.buffered_frames(Track::Microphone), 0);
        }
    });
    assert_eq!(events, [0; 4]);
    let r = p.pull(&mut out, 1).unwrap();
    assert_eq!((r.position, r.end), (end, Some(End::Turn)));
    assert_eq!(position_ms(0, start), Ok(28_800_000));
}

#[test]
fn numeric_mapping_and_part_rollover_match_existing_offset_rules() {
    let parts = [
        Part {
            part: 0,
            offset_ms: 0,
        },
        Part {
            part: 1,
            offset_ms: 720_000,
        },
    ];
    assert_eq!(
        plan_part(&parts, 730_000),
        Ok(Some(Target {
            part: 1,
            offset_ms: 720_000,
            frame: 160_000
        }))
    );
    assert_eq!(plan_part(&parts, 700_000).unwrap().unwrap().part, 0); // No invented gap UI.
    assert_eq!(
        next_part(&parts, 0, None),
        Ok(Some(Target {
            part: 1,
            offset_ms: 720_000,
            frame: 0
        }))
    );
    assert_eq!(next_part(&parts, 0, Some(720_000)), Ok(None));
    assert_eq!(
        next_part(&parts, 0, Some(720_001)).unwrap().unwrap().part,
        1
    );
    assert_eq!(position_ms(720_000, 1600), Ok(720_100));
    assert_eq!(local_frame(720_100, 720_000), Ok(1600));
    assert_eq!(local_frame(0, 1000), Ok(0));
    assert_eq!(local_frame(u64::MAX, 0), Err(Error::Overflow));
    assert_eq!(position_ms(u64::MAX, 16), Err(Error::Overflow));
}

#[test]
fn planner_preserves_array_precedence_and_refuses_ambiguous_or_oversize_metadata() {
    let parts = [
        Part {
            part: 0,
            offset_ms: 100,
        },
        Part {
            part: 1,
            offset_ms: 300,
        },
        Part {
            part: 2,
            offset_ms: 200,
        },
    ];
    assert_eq!(plan_part(&parts, 400).unwrap().unwrap().part, 2);
    assert_eq!(plan_part(&parts, 0).unwrap().unwrap().offset_ms, 100);
    assert_eq!(plan_part(&[], 0), Ok(None));
    assert_eq!(next_part(&parts, 99, None), Err(Error::InvalidParts));
    assert_eq!(
        plan_part(&[parts[0], parts[0]], 0),
        Err(Error::InvalidParts)
    );
    assert_eq!(
        plan_part(&[parts[0]; MAX_PARTS + 1], 0),
        Err(Error::InvalidParts)
    );
}

#[test]
fn last_representable_frame_can_be_consumed_without_wrapping() {
    let mut p = Transport::new().unwrap();
    let t = p.begin(both(u64::MAX - 1, None)).unwrap();
    for track in [Track::Microphone, Track::Call] {
        p.push(t, track, u64::MAX - 1, &[0.25]).unwrap();
        p.eof(t, track, u64::MAX).unwrap();
    }
    let mut out = buffer();
    let r = p.pull(&mut out, 2).unwrap();
    assert_eq!(
        (r.frames, r.position, r.end),
        (1, u64::MAX, Some(End::LeadEof))
    );
    assert_eq!(out[0], [0.25, 0.25]);
}

#[test]
fn new_transport_starts_with_both_tracks_empty() {
    let transport = Transport::new().unwrap();
    assert_eq!(transport.buffered_frames(Track::Microphone), 0);
    assert_eq!(transport.buffered_frames(Track::Call), 0);
}
