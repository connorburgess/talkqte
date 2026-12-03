//! Exact production adapter + actual Decoder trait. No allocator instrumentation
//! in this binary; playback_handoff retains its independent allocator root.
#[path = "../src/playback/mod.rs"]
pub mod playback;
// The native adapter is a macOS module. Other targets load its actual generic
// implementation only in this root, where the mocks exercise it.
#[cfg(not(target_os = "macos"))]
#[path = "../src/playback/decoder.rs"]
mod decoder;
#[cfg(not(target_os = "macos"))]
use decoder::{Adapter, Api, Epoch, FileFormat, Open, Span, MAX_READ};
#[cfg(target_os = "macos")]
use playback::decoder::{Adapter, Api, Epoch, FileFormat, Open, Span, MAX_READ};
#[cfg(not(target_os = "macos"))]
use playback::{core, source};
use playback::{
    core::Track,
    source::{Decoder, Key, Part, Read, Ticket},
    Fault,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};

#[derive(Clone)]
struct Gate(Arc<AtomicU64>);
impl Epoch for Gate {
    fn current(&self) -> Option<u64> {
        match self.0.load(Ordering::Acquire) {
            0 => None,
            n => Some(n),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Open,
    Configure,
    Seek,
    Tell,
    Read,
    Dispose,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bad {
    None,
    Count,
    LowBytes,
    HighBytes,
    Channels,
    Pointer,
    Nan,
    Infinite,
    Unwritten,
    ReadError,
    ReadPosition,
}
struct State {
    calls: Vec<(Op, Track)>,
    threads: Vec<std::thread::ThreadId>,
    alive: [bool; 2],
    pos: [u64; 2],
    length: [u64; 2],
    report_length: Option<u64>,
    limit: usize,
    bad: Bad,
    format: FileFormat,
    seek_to: Option<u64>,
    revoke_at: Option<usize>,
    fail: Option<(Op, Track)>,
    ambiguous_open: bool,
    null_success: bool,
    fail_dispose: [bool; 2],
}
fn ix(t: Track) -> usize {
    if t == Track::Microphone {
        0
    } else {
        1
    }
}
fn sample(t: Track, at: u64) -> f32 {
    (at % 97) as f32 + if t == Track::Call { 1000. } else { 0. }
}
struct Mock {
    state: Arc<Mutex<State>>,
    gate: Gate,
}
impl Mock {
    fn call(&self, op: Op, track: Track) -> Result<(), Fault> {
        let mut s = self.state.lock().unwrap();
        s.calls.push((op, track));
        s.threads.push(std::thread::current().id());
        if s.revoke_at == Some(s.calls.len()) {
            self.gate.0.store(0, Ordering::Release);
        }
        if s.fail == Some((op, track)) {
            Err(Fault::Decoder)
        } else {
            Ok(())
        }
    }
}
impl Api for Mock {
    type Handle = Track;
    fn open(&mut self, _: &Ticket, _: u32, track: Track, _: &dyn Fn() -> bool) -> Open<Track> {
        let result = self.call(Op::Open, track);
        let mut s = self.state.lock().unwrap();
        if s.null_success {
            return Open {
                handle: None,
                owned: true,
                fault: None,
            };
        }
        let uncertain = result.is_err() && s.ambiguous_open;
        if result.is_ok() || uncertain {
            assert!(
                !s.alive[ix(track)],
                "a live/quarantined handle was overwritten"
            );
            s.alive[ix(track)] = true;
        }
        Open {
            handle: (result.is_ok() || uncertain).then_some(track),
            owned: result.is_ok(),
            fault: result.err(),
        }
    }
    fn configure(
        &mut self,
        track: Track,
        _: &dyn Fn() -> bool,
    ) -> Result<(FileFormat, u64), Fault> {
        self.call(Op::Configure, track)?;
        let s = self.state.lock().unwrap();
        Ok((s.format, s.report_length.unwrap_or(s.length[ix(track)])))
    }
    fn seek(&mut self, track: Track, at: i64, _: &dyn Fn() -> bool) -> Result<(), Fault> {
        self.call(Op::Seek, track)?;
        let mut s = self.state.lock().unwrap();
        s.pos[ix(track)] = s.seek_to.unwrap_or(at as u64);
        Ok(())
    }
    fn tell(&mut self, track: Track, _: &dyn Fn() -> bool) -> Result<i64, Fault> {
        self.call(Op::Tell, track)?;
        Ok(self.state.lock().unwrap().pos[ix(track)] as i64)
    }
    fn read(&mut self, track: Track, out: &mut [f32], _: &dyn Fn() -> bool) -> Result<Span, Fault> {
        assert!(!out.is_empty() && out.len() <= MAX_READ);
        self.call(Op::Read, track)?;
        let mut s = self.state.lock().unwrap();
        let i = ix(track);
        let at = s.pos[i];
        let count = out.len().min(s.limit).min(
            s.length[i]
                .saturating_sub(at)
                .try_into()
                .unwrap_or(usize::MAX),
        );
        if s.bad != Bad::Unwritten {
            for (n, value) in out[..count].iter_mut().enumerate() {
                *value = sample(track, at + n as u64);
            }
        }
        s.pos[i] += count as u64;
        if count > 0 {
            if s.bad == Bad::Nan {
                out[0] = f32::NAN;
            }
            if s.bad == Bad::Infinite {
                out[0] = f32::INFINITY;
            }
        }
        if s.bad == Bad::ReadPosition {
            s.pos[i] += 1;
        }
        if s.bad == Bad::ReadError {
            return Err(Fault::Decoder);
        }
        Ok(Span {
            count: if s.bad == Bad::Count {
                out.len() + 1
            } else {
                count
            },
            bytes: match s.bad {
                Bad::LowBytes => count.saturating_mul(4).saturating_sub(1),
                Bad::HighBytes => out.len() * 4 + 1,
                _ => out.len() * 4,
            },
            one_buffer_one_channel: s.bad != Bad::Channels,
            same_pointer: s.bad != Bad::Pointer,
        })
    }
    fn dispose(&mut self, track: Track) -> Result<(), Fault> {
        self.call(Op::Dispose, track)?;
        let mut s = self.state.lock().unwrap();
        assert!(s.alive[ix(track)]);
        if s.fail_dispose[ix(track)] {
            return Err(Fault::Cleanup);
        }
        s.alive[ix(track)] = false;
        Ok(())
    }
}
fn ticket() -> Ticket {
    Ticket::validated(
        Key::new(42, 1).unwrap(),
        7,
        vec![Part::new(9, 1000, vec![Track::Microphone, Track::Call]).unwrap()],
    )
    .unwrap()
}
fn make() -> (Adapter<Mock, Gate>, Arc<Mutex<State>>, Gate) {
    let gate = Gate(Arc::new(AtomicU64::new(1)));
    let state = Arc::new(Mutex::new(State {
        calls: vec![],
        threads: vec![],
        alive: [false; 2],
        pos: [0; 2],
        length: [2048, 2048],
        report_length: None,
        limit: MAX_READ,
        bad: Bad::None,
        format: FileFormat {
            rate: 16000.,
            format: u32::from_be_bytes(*b"aac "),
            flags: 0,
            frames_per_packet: 1024,
            channels: 1,
            container: u32::from_be_bytes(*b"adts"),
        },
        seek_to: None,
        revoke_at: None,
        fail: None,
        ambiguous_open: false,
        null_success: false,
        fail_dispose: [false; 2],
    }));
    (
        Adapter::new(
            Mock {
                state: state.clone(),
                gate: gate.clone(),
            },
            gate.clone(),
        ),
        state,
        gate,
    )
}
fn begin(d: &mut Adapter<Mock, Gate>, tracks: &[Track], at: u64) -> Result<(), Fault> {
    d.begin(&ticket(), 9, tracks, at)
}
#[test]
fn decoder_paired_reads_keep_exact_zero_origin_and_part_local_coordinates() {
    let (mut d, s, _) = make();
    begin(&mut d, &[Track::Microphone, Track::Call], 0).unwrap();
    for track in [Track::Microphone, Track::Call] {
        let mut data = [-1.; MAX_READ];
        assert_eq!(
            d.read(track, 0, &mut data),
            Ok(Read::Frames {
                count: 512,
                eof: false
            })
        );
        for (n, v) in data.iter().enumerate() {
            assert_eq!(*v, sample(track, n as u64));
        }
        assert_eq!(d.next(track), Some(512));
    }
    d.close().unwrap();
    assert_eq!(s.lock().unwrap().alive, [false; 2]);
    begin(&mut d, &[Track::Call], 17).unwrap();
    let mut data = [-1.; 17];
    d.read(Track::Call, 17, &mut data).unwrap();
    assert_eq!(data[0], sample(Track::Call, 17));
    assert_eq!(d.next(Track::Call), Some(34));
}
#[test]
fn decoder_short_positive_read_is_not_eof_and_zero_confirms_actual_end() {
    let (mut d, s, _) = make();
    s.lock().unwrap().length[0] = 4;
    begin(&mut d, &[Track::Microphone], 0).unwrap();
    let mut data = [-1.; 8];
    assert_eq!(
        d.read(Track::Microphone, 0, &mut data),
        Ok(Read::Frames {
            count: 4,
            eof: false
        })
    );
    assert_eq!(&data[..4], &[0., 1., 2., 3.]);
    assert_eq!(&data[4..], &[-1.; 4]);
    assert_eq!(
        d.read(Track::Microphone, 4, &mut data),
        Ok(Read::Frames {
            count: 0,
            eof: true
        })
    );
    let calls = s.lock().unwrap().calls.len();
    assert_eq!(
        d.read(Track::Microphone, 4, &mut data),
        Ok(Read::Frames {
            count: 0,
            eof: true
        })
    );
    assert_eq!(calls, s.lock().unwrap().calls.len());
}
#[test]
fn decoder_cached_last_sample_survives_native_zero_eof() {
    let (mut d, s, _) = make();
    s.lock().unwrap().length[0] = 4;
    begin(&mut d, &[Track::Microphone], 3).unwrap();
    let mut data = [-1.; 8];
    assert_eq!(
        d.read(Track::Microphone, 3, &mut data),
        Ok(Read::Frames {
            count: 1,
            eof: true
        })
    );
    assert_eq!(data[0], 3.);
    assert_eq!(&data[1..], &[-1.; 7]);
}
#[test]
fn decoder_endpoint_and_beyond_are_rejected_without_clamp_or_fake_eof() {
    for frame in [2048, 2049] {
        let (mut d, s, _) = make();
        assert_eq!(
            begin(&mut d, &[Track::Microphone], frame),
            Err(Fault::Mapping)
        );
        assert!(!s
            .lock()
            .unwrap()
            .calls
            .iter()
            .any(|(op, _)| *op == Op::Seek));
    }
    let (mut d, s, _) = make();
    s.lock().unwrap().report_length = Some(4096);
    assert_eq!(
        begin(&mut d, &[Track::Microphone], 3000),
        Err(Fault::Mapping)
    );
    assert_eq!(s.lock().unwrap().alive, [false; 2]);
}
#[test]
fn decoder_successful_but_clamped_seek_is_mapping_error() {
    let (mut d, s, _) = make();
    s.lock().unwrap().seek_to = Some(5);
    assert_eq!(begin(&mut d, &[Track::Call], 17), Err(Fault::Mapping));
    assert_eq!(s.lock().unwrap().alive, [false; 2]);
}
#[test]
fn decoder_invalid_capacity_track_and_frame_do_no_native_read() {
    let (mut d, s, _) = make();
    assert_eq!(
        begin(&mut d, &[Track::Microphone], u64::MAX),
        Err(Fault::Mapping)
    );
    assert!(s.lock().unwrap().calls.is_empty());
    assert!(begin(&mut d, &[], 0).is_err());
    assert!(begin(&mut d, &[Track::Call, Track::Call], 0).is_err());
    begin(&mut d, &[Track::Microphone], 0).unwrap();
    let n = s.lock().unwrap().calls.len();
    assert_eq!(d.read(Track::Microphone, 0, &mut []), Err(Fault::Invalid));
    assert_eq!(
        d.read(Track::Microphone, 0, &mut [0.; 513]),
        Err(Fault::Invalid)
    );
    assert_eq!(
        d.read(Track::Call, 0, &mut [0.; 1]),
        Err(Fault::MissingSource)
    );
    assert_eq!(s.lock().unwrap().calls.len(), n);
}
#[test]
fn decoder_wrong_coordinate_never_returns_or_advances_audio() {
    let (mut d, s, _) = make();
    begin(&mut d, &[Track::Microphone], 17).unwrap();
    let mut out = [77.; 32];
    assert_eq!(d.read(Track::Microphone, 18, &mut out), Err(Fault::Mapping));
    assert_eq!(out, [77.; 32]);
    assert_eq!(s.lock().unwrap().alive, [false; 2]);
}
#[test]
fn decoder_malformed_native_spans_and_nonfinite_or_unwritten_data_never_escape() {
    for bad in [
        Bad::Count,
        Bad::LowBytes,
        Bad::HighBytes,
        Bad::Channels,
        Bad::Pointer,
        Bad::Nan,
        Bad::Infinite,
        Bad::Unwritten,
        Bad::ReadError,
        Bad::ReadPosition,
    ] {
        let (mut d, s, _) = make();
        begin(&mut d, &[Track::Microphone], 0).unwrap();
        s.lock().unwrap().bad = bad;
        let mut out = [77.; 32];
        assert!(d.read(Track::Microphone, 0, &mut out).is_err(), "{bad:?}");
        assert_eq!(out, [77.; 32]);
        assert_eq!(s.lock().unwrap().alive, [false; 2]);
    }
}
#[test]
fn decoder_rejects_unsupported_format_and_unrepresentable_extent() {
    for field in 0..7 {
        let (mut d, s, _) = make();
        {
            let mut s = s.lock().unwrap();
            match field {
                0 => s.format.rate = 48000.,
                1 => s.format.rate = f64::NAN,
                2 => s.format.channels = 2,
                3 => s.format.container = 0,
                4 => s.format.flags = 5,
                5 => s.format.frames_per_packet = 960,
                _ => s.report_length = Some(u64::MAX),
            }
        }
        assert_eq!(begin(&mut d, &[Track::Microphone], 0), Err(Fault::Decoder));
        assert_eq!(s.lock().unwrap().alive, [false; 2]);
    }
}
#[test]
fn decoder_cancel_before_and_after_each_open_prepare_boundary_releases_known_ownership() {
    let (mut d, s, g) = make();
    g.0.store(0, Ordering::Release);
    assert_eq!(begin(&mut d, &[Track::Microphone], 0), Err(Fault::Stale));
    assert!(s.lock().unwrap().calls.is_empty());
    for at in 1..=12 {
        let (mut d, s, _) = make();
        s.lock().unwrap().revoke_at = Some(at);
        assert_eq!(
            begin(&mut d, &[Track::Microphone, Track::Call], 17),
            Err(Fault::Stale),
            "boundary{at}"
        );
        assert_eq!(s.lock().unwrap().alive, [false; 2]);
    }
}
#[test]
fn decoder_cancel_during_read_or_new_epoch_rejects_return_and_preserves_caller() {
    for replace in [false, true] {
        let (mut d, s, g) = make();
        begin(&mut d, &[Track::Microphone], 0).unwrap();
        if replace {
            g.0.store(2, Ordering::Release);
        } else {
            let mut s = s.lock().unwrap();
            s.revoke_at = Some(s.calls.len() + 2);
        }
        let mut out = [55.; 32];
        assert_eq!(d.read(Track::Microphone, 0, &mut out), Err(Fault::Stale));
        assert_eq!(out, [55.; 32]);
        assert_eq!(s.lock().unwrap().alive, [false; 2]);
    }
}
#[test]
fn decoder_partial_second_open_and_configuration_failure_close_all_acquired_handles() {
    for op in [Op::Open, Op::Configure, Op::Seek, Op::Tell, Op::Read] {
        let (mut d, s, _) = make();
        s.lock().unwrap().fail = Some((op, Track::Call));
        assert_eq!(
            begin(&mut d, &[Track::Microphone, Track::Call], 0),
            Err(Fault::Decoder)
        );
        assert_eq!(s.lock().unwrap().alive, [false; 2]);
    }
}
#[test]
fn decoder_ambiguous_open_is_bounded_quarantine_not_an_unsafe_dispose() {
    let (mut d, s, _) = make();
    {
        let mut s = s.lock().unwrap();
        s.fail = Some((Op::Open, Track::Call));
        s.ambiguous_open = true;
    }
    assert_eq!(
        begin(&mut d, &[Track::Microphone, Track::Call], 0),
        Err(Fault::Cleanup)
    );
    assert!(d.quarantined());
    let n = s.lock().unwrap().calls.len();
    assert_eq!(d.close(), Err(Fault::Cleanup));
    assert_eq!(begin(&mut d, &[Track::Call], 0), Err(Fault::Cleanup));
    assert_eq!(n, s.lock().unwrap().calls.len());
    let state = s.lock().unwrap();
    assert_eq!(state.alive, [false, true]);
    assert!(!state.calls.contains(&(Op::Dispose, Track::Call)));
}
#[test]
fn decoder_contradictory_success_without_a_handle_cannot_be_retried() {
    let (mut d, s, _) = make();
    s.lock().unwrap().null_success = true;
    assert_eq!(begin(&mut d, &[Track::Microphone], 0), Err(Fault::Cleanup));
    assert!(d.quarantined());
    assert_eq!(begin(&mut d, &[Track::Microphone], 0), Err(Fault::Cleanup));
    assert_eq!(s.lock().unwrap().calls.len(), 1);
}
#[test]
fn decoder_dispose_failure_attempts_sibling_once_and_never_retries_uncertain_handle() {
    let (mut d, s, g) = make();
    begin(&mut d, &[Track::Microphone, Track::Call], 0).unwrap();
    s.lock().unwrap().fail_dispose[0] = true;
    g.0.store(0, Ordering::Release);
    assert_eq!(d.close(), Err(Fault::Cleanup));
    let n = s.lock().unwrap().calls.len();
    assert_eq!(d.close(), Err(Fault::Cleanup));
    assert_eq!(s.lock().unwrap().calls.len(), n);
    drop(d);
    let s = s.lock().unwrap();
    assert_eq!(s.alive, [true, false]);
    assert_eq!(s.calls.iter().filter(|(o, _)| *o == Op::Dispose).count(), 2);
}
#[test]
fn decoder_wrong_thread_use_never_invokes_api_and_quarantines() {
    let (mut d, s, _) = make();
    let owner = std::thread::current().id();
    begin(&mut d, &[Track::Microphone], 0).unwrap();
    let n = s.lock().unwrap().calls.len();
    let mut d = std::thread::spawn(move || {
        assert_eq!(
            d.read(Track::Microphone, 0, &mut [0.; 1]),
            Err(Fault::Cleanup)
        );
        assert_eq!(d.close(), Err(Fault::Cleanup));
        d
    })
    .join()
    .unwrap();
    assert_eq!(n, s.lock().unwrap().calls.len());
    assert_eq!(d.close(), Err(Fault::Cleanup));
    assert!(!s.lock().unwrap().alive[0]);
    assert!(s.lock().unwrap().threads.iter().all(|t| *t == owner));
}
#[test]
fn decoder_wrong_thread_drop_leaks_without_foreign_native_calls() {
    let (mut d, s, _) = make();
    let owner = std::thread::current().id();
    begin(&mut d, &[Track::Microphone, Track::Call], 0).unwrap();
    let calls = s.lock().unwrap().calls.len();
    std::thread::spawn(move || drop(d)).join().unwrap();
    let s = s.lock().unwrap();
    assert_eq!(s.calls.len(), calls);
    assert_eq!(s.alive, [true, true]);
    assert!(s.threads.iter().all(|thread| *thread == owner));
}

#[test]
fn decoder_drop_uses_owner_only_and_clean_close_is_idempotent() {
    let (mut d, s, _) = make();
    begin(&mut d, &[Track::Microphone, Track::Call], 0).unwrap();
    d.close().unwrap();
    d.close().unwrap();
    drop(d);
    assert_eq!(
        s.lock()
            .unwrap()
            .calls
            .iter()
            .filter(|(o, _)| *o == Op::Dispose)
            .count(),
        2
    );
    let (mut d, s, _) = make();
    begin(&mut d, &[Track::Call], 0).unwrap();
    drop(d);
    assert_eq!(s.lock().unwrap().alive, [false; 2]);
}
#[test]
fn decoder_long_logical_duration_has_fixed_storage_and_bounded_reads() {
    let (mut d, s, _) = make();
    s.lock().unwrap().length = [1_000_000_001_024; 2];
    let at = 1_000_000_000_000;
    begin(&mut d, &[Track::Microphone], at).unwrap();
    let mut out = [0.; 512];
    assert_eq!(
        d.read(Track::Microphone, at, &mut out),
        Ok(Read::Frames {
            count: 512,
            eof: false
        })
    );
    assert_eq!(out[0], sample(Track::Microphone, at));
    assert!(std::mem::size_of_val(&d) < 4096);
    assert!(s.lock().unwrap().calls.len() < 16);
}

#[cfg(target_os = "macos")]
#[path = "playback_decoder/native_fixtures.rs"]
mod native_fixtures;

// The actual Adapter with the managed operation view. No native function is
// called; hooks execute control intents during synchronous mocked API work.
type BridgeHook = Box<dyn FnOnce() + Send>;
type ApiHook = Arc<Mutex<Option<(Op, Track, BridgeHook)>>>;
struct BridgeEpoch(playback::owner::OperationEpoch);
impl Epoch for BridgeEpoch {
    fn current(&self) -> Option<u64> {
        self.0.current()
    }
}
struct BridgeApi {
    inner: Mock,
    hook: ApiHook,
}
impl BridgeApi {
    fn after(&self, op: Op, track: Track) {
        let hook = {
            let mut slot = self.hook.lock().unwrap();
            if slot
                .as_ref()
                .is_some_and(|(at, lane, _)| *at == op && *lane == track)
            {
                slot.take().map(|(_, _, hook)| hook)
            } else {
                None
            }
        };
        if let Some(hook) = hook {
            hook();
        }
    }
}
impl Api for BridgeApi {
    type Handle = Track;
    fn open(
        &mut self,
        ticket: &Ticket,
        part: u32,
        track: Track,
        current: &dyn Fn() -> bool,
    ) -> Open<Track> {
        let result = self.inner.open(ticket, part, track, current);
        self.after(Op::Open, track);
        result
    }
    fn configure(
        &mut self,
        track: Track,
        current: &dyn Fn() -> bool,
    ) -> Result<(FileFormat, u64), Fault> {
        let result = self.inner.configure(track, current);
        self.after(Op::Configure, track);
        result
    }
    fn seek(&mut self, track: Track, frame: i64, current: &dyn Fn() -> bool) -> Result<(), Fault> {
        let result = self.inner.seek(track, frame, current);
        self.after(Op::Seek, track);
        result
    }
    fn tell(&mut self, track: Track, current: &dyn Fn() -> bool) -> Result<i64, Fault> {
        let result = self.inner.tell(track, current);
        self.after(Op::Tell, track);
        result
    }
    fn read(
        &mut self,
        track: Track,
        out: &mut [f32],
        current: &dyn Fn() -> bool,
    ) -> Result<Span, Fault> {
        let result = self.inner.read(track, out, current);
        self.after(Op::Read, track);
        result
    }
    fn dispose(&mut self, track: Track) -> Result<(), Fault> {
        self.inner.dispose(track)
    }
}
struct BridgeDecoder {
    inner: Adapter<BridgeApi, BridgeEpoch>,
    permit: playback::owner::DecoderPermit,
    before_begin: Arc<Mutex<Option<BridgeHook>>>,
}
impl Decoder for BridgeDecoder {
    fn begin(
        &mut self,
        ticket: &Ticket,
        part: u32,
        tracks: &[Track],
        frame: u64,
    ) -> Result<(), Fault> {
        self.permit.started()?;
        let hook = self.before_begin.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        let result = self.inner.begin(ticket, part, tracks, frame);
        if result == Err(Fault::Cleanup) {
            self.permit.poison();
        }
        result
    }
    fn read(&mut self, track: Track, frame: u64, out: &mut [f32]) -> Result<Read, Fault> {
        self.permit.check()?;
        let result = self.inner.read(track, frame, out);
        if result == Err(Fault::Cleanup) {
            self.permit.poison();
        }
        result
    }
    fn close(&mut self) -> Result<(), Fault> {
        self.permit.cleanup_thread()?;
        let result = self.inner.close();
        if result.is_ok() {
            self.permit.confirm_closed();
        } else {
            self.permit.poison();
        }
        result
    }
}
impl Drop for BridgeDecoder {
    fn drop(&mut self) {
        if self.close().is_err() {
            self.permit.poison();
        }
    }
}
struct BridgeCatalog(Ticket);
impl playback::source::Catalog for BridgeCatalog {
    fn resolve(&mut self, key: Key) -> Result<Ticket, Fault> {
        if key != self.0.key() {
            return Err(Fault::MissingSource);
        }
        Ok(self.0.clone())
    }
    fn current(&mut self, value: &Ticket) -> bool {
        value.key() == self.0.key()
            && value.stamp() == self.0.stamp()
            && value.parts() == self.0.parts()
    }
}
struct BridgeRenderer(u64);
impl playback::output::Renderer for BridgeRenderer {
    fn begin(
        &mut self,
        r: playback::output::RenderRequest,
    ) -> Result<playback::output::Mapping, Fault> {
        self.0 = 0;
        playback::output::Mapping::explicit(
            r.source_start,
            0,
            1,
            1,
            r.exclusive_source_end.map(|end| end - r.source_start),
        )
    }
    fn process(
        &mut self,
        input: &[[f32; 2]],
        out: &mut [[f32; 2]],
    ) -> Result<playback::output::Converted, Fault> {
        let n = input.len().min(out.len());
        out[..n].copy_from_slice(&input[..n]);
        self.0 += n as u64;
        Ok(playback::output::Converted {
            input_used: n,
            output_written: n,
        })
    }
    fn drain(
        &mut self,
        end: u64,
        reason: playback::core::End,
        _: &mut [[f32; 2]],
    ) -> Result<playback::output::Drain, Fault> {
        Ok(playback::output::Drain {
            output_written: 0,
            terminal: Some(playback::output::TerminalMapping {
                source_end: end,
                output_end: self.0,
                reason,
            }),
        })
    }
    fn close(&mut self) -> Result<(), Fault> {
        Ok(())
    }
}
struct BridgeBackend;
impl playback::output::Backend for BridgeBackend {
    fn prepare(
        &mut self,
        _: playback::output::Mapping,
    ) -> Result<playback::output::Prepared, Fault> {
        Ok(playback::output::Prepared::Ready)
    }
    fn stop(&mut self) -> playback::output::Stopped {
        playback::output::Stopped::Confirmed
    }
    fn retire(&mut self) -> playback::output::Stopped {
        playback::output::Stopped::Confirmed
    }
}
type BridgeWorker =
    playback::worker::Worker<BridgeCatalog, BridgeDecoder, BridgeRenderer, BridgeBackend>;
struct Bridge {
    process: playback::owner::ProcessOwner,
    control: playback::controller::Controller,
    worker: BridgeWorker,
    output: playback::handoff::Output,
    state: Arc<Mutex<State>>,
    hook: ApiHook,
    before_begin: Arc<Mutex<Option<BridgeHook>>>,
    epoch: playback::owner::OperationEpoch,
}
fn bridge() -> Bridge {
    bridge_with_ticket(ticket())
}
fn bridge_with_ticket(value: Ticket) -> Bridge {
    let (unused, state, gate) = make();
    drop(unused); // same fixed Mock configuration; never opened a handle
    let hook: ApiHook = Arc::new(Mutex::new(None));
    let before_begin: Arc<Mutex<Option<BridgeHook>>> = Arc::new(Mutex::new(None));
    let process = playback::owner::ProcessOwner::isolated();
    let mut epoch = None;
    let (control, worker, output) = process
        .create(|permit| {
            let view = permit.operation_epoch();
            epoch = Some(view.clone());
            Ok((
                BridgeCatalog(value),
                BridgeDecoder {
                    inner: Adapter::new(
                        BridgeApi {
                            inner: Mock {
                                state: state.clone(),
                                gate,
                            },
                            hook: hook.clone(),
                        },
                        BridgeEpoch(view),
                    ),
                    permit,
                    before_begin: before_begin.clone(),
                },
                BridgeRenderer(0),
                BridgeBackend,
            ))
        })
        .unwrap();
    Bridge {
        process,
        control,
        worker,
        output,
        state,
        hook,
        before_begin,
        epoch: epoch.unwrap(),
    }
}
fn bridge_request(at_ms: u64) -> playback::controller::Request {
    playback::controller::Request::validated(
        at_ms,
        playback::controller::Choice::Both,
        Some(1100),
        Some(1),
    )
    .unwrap()
}
fn bridge_open(b: &mut Bridge) -> playback::controller::Owner {
    let owner = b.control.open(1, ticket().key()).unwrap();
    assert_eq!(b.worker.step(), playback::worker::Step::Opened);
    owner
}
fn bridge_finish(mut b: Bridge) {
    b.control.shutdown().unwrap();
    assert_eq!(b.worker.step(), playback::worker::Step::Stopping);
    drop(b.output);
    assert_eq!(b.worker.step(), playback::worker::Step::Retired);
    b.worker.finish_retirement().unwrap();
    assert_eq!(b.process.status(), playback::owner::Status::Idle);
    assert_eq!(b.epoch.current(), None);
    assert_eq!(b.state.lock().unwrap().alive, [false; 2]);
}
#[test]
fn bridge_stale_begin_cannot_capture_newer_intent_epoch() {
    let mut b = bridge();
    assert_eq!(b.epoch.current(), None);
    let owner = bridge_open(&mut b);
    b.control.apply(owner, 1, bridge_request(1000)).unwrap();
    let control = b.control.clone();
    *b.before_begin.lock().unwrap() = Some(Box::new(move || {
        control.apply(owner, 2, bridge_request(1001)).unwrap()
    }));
    assert_eq!(b.worker.step(), playback::worker::Step::Stale);
    assert!(b.state.lock().unwrap().calls.is_empty());
    assert_eq!(b.epoch.current(), None);
    assert_eq!(b.worker.step(), playback::worker::Step::Prepared);
    assert_eq!(b.state.lock().unwrap().pos, [17, 17]); // 1ms=16 frames plus retained probe
    assert_eq!(b.process.status(), playback::owner::Status::Live);
    bridge_finish(b);
}
#[test]
fn bridge_each_prepare_boundary_rejects_latest_intent_without_follow_on_io() {
    for op in [Op::Open, Op::Configure, Op::Seek, Op::Tell, Op::Read] {
        for lane in [Track::Microphone, Track::Call] {
            let mut b = bridge();
            let owner = bridge_open(&mut b);
            b.control.apply(owner, 1, bridge_request(1000)).unwrap();
            let control = b.control.clone();
            *b.hook.lock().unwrap() =
                Some((op, lane, Box::new(move || control.pause(owner, 2).unwrap())));
            assert_eq!(
                b.worker.step(),
                playback::worker::Step::Stale,
                "{op:?}/{lane:?}"
            );
            assert!(b.hook.lock().unwrap().is_none());
            let state = b.state.lock().unwrap();
            let at = state
                .calls
                .iter()
                .position(|call| *call == (op, lane))
                .unwrap();
            assert!(state.calls[at + 1..]
                .iter()
                .all(|(op, _)| *op == Op::Dispose));
            assert_eq!(state.alive, [false; 2]);
            drop(state);
            assert_eq!(b.output.render(&mut [[9.; 2]; 1]).unwrap().frames, 0);
            assert_eq!(b.worker.step(), playback::worker::Step::Idle);
            assert_eq!(b.process.status(), playback::owner::Status::Live);
            bridge_finish(b);
        }
    }
}
#[test]
fn bridge_read_replacement_withdraws_partial_output_and_reuses_graph() {
    let mut b = bridge();
    let owner = bridge_open(&mut b);
    b.control.apply(owner, 1, bridge_request(1000)).unwrap();
    assert_eq!(b.worker.step(), playback::worker::Step::Prepared);
    assert_eq!(b.worker.step(), playback::worker::Step::Advanced);
    assert_eq!(b.output.render(&mut [[0.; 2]; 1]).unwrap().frames, 1);
    let control = b.control.clone();
    *b.hook.lock().unwrap() = Some((
        Op::Read,
        Track::Microphone,
        Box::new(move || control.apply(owner, 2, bridge_request(1002)).unwrap()),
    ));
    // Core may still hold a bounded prefix; step until the one-shot API hook.
    for _ in 0..8 {
        b.worker.step();
        if b.hook.lock().unwrap().is_none() {
            break;
        }
    }
    assert!(b.hook.lock().unwrap().is_none());
    assert_eq!(b.output.render(&mut [[9.; 2]; 32]).unwrap().frames, 0);
    assert_eq!(b.process.status(), playback::owner::Status::Live);
    assert_eq!(b.worker.step(), playback::worker::Step::Prepared);
    assert_eq!(b.state.lock().unwrap().pos, [33, 33]);
    bridge_finish(b);
}

#[test]
fn bridge_same_intent_part_rollover_keeps_revision_and_disarms_at_end() {
    let value = Ticket::validated(
        ticket().key(),
        7,
        vec![
            Part::new(9, 1000, vec![Track::Microphone, Track::Call]).unwrap(),
            Part::new(10, 1100, vec![Track::Microphone, Track::Call]).unwrap(),
        ],
    )
    .unwrap();
    let mut b = bridge_with_ticket(value);
    b.state.lock().unwrap().length = [17, 17];
    let owner = bridge_open(&mut b);
    b.control
        .apply(
            owner,
            1,
            playback::controller::Request::validated(
                1000,
                playback::controller::Choice::Both,
                Some(1200),
                Some(1),
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(b.worker.step(), playback::worker::Step::Prepared);
    let revision = b.epoch.current().unwrap();
    let mut rolled = false;
    let mut ended = false;
    for _ in 0..32 {
        let step = b.worker.step();
        if step == playback::worker::Step::Prepared {
            assert!(!rolled);
            rolled = true;
            assert_eq!(b.epoch.current(), Some(revision));
        }
        b.output.render(&mut [[0.; 2]; 256]).unwrap();
        if step == playback::worker::Step::Ended {
            ended = true;
            break;
        }
        assert!(!matches!(step, playback::worker::Step::Failed(_)));
    }
    assert!(rolled && ended);
    assert_eq!(b.epoch.current(), None); // latest intent unchanged; cleanup must disarm
    assert_eq!(b.control.snapshot().unwrap().position_ms, 1101);
    bridge_finish(b);
}
#[test]
fn bridge_cleanup_uncertainty_remains_terminal_instead_of_stale() {
    let mut b = bridge();
    let owner = bridge_open(&mut b);
    b.control.apply(owner, 1, bridge_request(1000)).unwrap();
    b.state.lock().unwrap().fail_dispose[0] = true;
    let control = b.control.clone();
    *b.hook.lock().unwrap() = Some((
        Op::Open,
        Track::Call,
        Box::new(move || control.pause(owner, 2).unwrap()),
    ));
    assert_eq!(
        b.worker.step(),
        playback::worker::Step::Failed(Fault::Cleanup)
    );
    assert_eq!(b.process.status(), playback::owner::Status::Terminal);
    assert_eq!(b.epoch.current(), None);
    let state = b.state.lock().unwrap();
    assert_eq!(state.alive, [true, false]);
    assert_eq!(
        state
            .calls
            .iter()
            .filter(|(op, lane)| *op == Op::Dispose && *lane == Track::Microphone)
            .count(),
        1
    );
    drop(state);
    assert_eq!(b.output.render(&mut [[9.; 2]; 32]).unwrap().frames, 0);
    assert_eq!(b.control.pause(owner, 3), Err(Fault::Busy));
    // Uncertain instance intentionally retained by worker Drop, no retry.
    drop(b);
}

#[test]
fn bridge_poison_during_read_withdraws_in_same_step_without_snapshot() {
    for controller_poison in [false, true] {
        let mut b = bridge();
        let owner = bridge_open(&mut b);
        b.control.apply(owner, 1, bridge_request(1000)).unwrap();
        assert_eq!(b.worker.step(), playback::worker::Step::Prepared);
        assert_eq!(b.worker.step(), playback::worker::Step::Advanced);
        assert_eq!(b.output.render(&mut [[0.; 2]; 1]).unwrap().frames, 1);
        let control = b.control.clone();
        let process = b.process.clone();
        *b.hook.lock().unwrap() = Some((
            Op::Read,
            Track::Microphone,
            Box::new(move || {
                assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if controller_poison {
                        control.poison_state_for_test();
                    } else {
                        process.poison_mutex_for_test();
                    }
                }))
                .is_err());
            }),
        ));
        let mut final_step = playback::worker::Step::Idle;
        for _ in 0..8 {
            final_step = b.worker.step();
            if b.hook.lock().unwrap().is_none() {
                break;
            }
        }
        assert!(b.hook.lock().unwrap().is_none());
        assert_eq!(final_step, playback::worker::Step::Failed(Fault::Cleanup));
        let mut after = [[9.; 2]; 32];
        assert_eq!(b.output.render(&mut after).unwrap().frames, 0);
        assert_eq!(after, [[0.; 2]; 32]);
        assert_eq!(b.epoch.current(), None);
        assert_eq!(b.process.status(), playback::owner::Status::Terminal);
        // No second step/snapshot/destructor may mask failed withdrawal.
        drop(b);
    }
}
