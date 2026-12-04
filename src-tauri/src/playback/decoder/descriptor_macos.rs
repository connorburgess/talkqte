//! D2: actual Store capability -> callback AudioFile -> SAME checked Adapter.
//! Included only by macOS actual-library tests. No URL/root/output activation.
use super::{CallbackAccess, Control, DescriptorPreparation, PreparedGrant, ReadAccess, ReadError};
use crate::{
    audio_recording::Track,
    meeting_history::{Error, Store},
    playback::{
        core,
        decoder::{
            self,
            macos_ffi::{Frame, Handle as ExtHandle, Io, NativeStatus},
            Api, Epoch, FileFormat, Open, Span,
        },
        owner::{BindingPermit, DecoderPermit, OperationEpoch},
        source::{Decoder, Read, Ticket},
        Fault,
    },
};
use std::{
    cell::UnsafeCell,
    ffi::c_void,
    mem,
    panic::{catch_unwind, AssertUnwindSafe},
    path::Path,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering},
        OnceLock,
    },
    thread::{self, ThreadId},
};
const READ_CAP: usize = 64 * 1024;
const BYTE_CAP: u64 = 8 * 1024 * 1024;
const CALL_CAP: u64 = 4096;
const IO_ERROR: i32 = -1;
const NONE: u8 = 0;
const STALE: u8 = 1;
const DATA: u8 = 2;
const BUDGET: u8 = 3;
const THREAD: u8 = 4;
const REENTRY: u8 = 5;
const PANIC: u8 = 6;
type ReadProc = unsafe extern "C" fn(*mut c_void, i64, u32, *mut c_void, *mut u32) -> i32;
type SizeProc = unsafe extern "C" fn(*mut c_void) -> i64;
type WriteProc = unsafe extern "C" fn(*mut c_void, i64, u32, *const c_void, *mut u32) -> i32;
type SetSizeProc = unsafe extern "C" fn(*mut c_void, i64) -> i32;
type OpenFn = unsafe extern "C" fn(
    *mut c_void,
    ReadProc,
    Option<WriteProc>,
    SizeProc,
    Option<SetSizeProc>,
    u32,
    *mut *mut c_void,
) -> i32;
type WrapFn = unsafe extern "C" fn(*mut c_void, u8, *mut *mut c_void) -> i32;
type CloseFn = unsafe extern "C" fn(*mut c_void) -> i32;
#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioFileOpenWithCallbacks(
        data: *mut c_void,
        read: ReadProc,
        write: Option<WriteProc>,
        size: SizeProc,
        set: Option<SetSizeProc>,
        hint: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn ExtAudioFileWrapAudioFileID(file: *mut c_void, writing: u8, out: *mut *mut c_void) -> i32;
    fn AudioFileClose(file: *mut c_void) -> i32;
}
#[derive(Clone, Copy)]
struct Acquisition {
    open: OpenFn,
    wrap: WrapFn,
    close: CloseFn,
}
impl Acquisition {
    fn native() -> Self {
        Self {
            open: AudioFileOpenWithCallbacks,
            wrap: ExtAudioFileWrapAudioFileID,
            close: AudioFileClose,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Empty,
    Audio,
    Ext,
    Unknown,
    Gone,
}
#[derive(Clone, Copy)]
struct Token {
    slot: usize,
    generation: u64,
    owner: ThreadId,
}
struct Entry {
    stage: Stage,
    generation: u64,
    file: *mut c_void,
    ext: Option<ExtHandle>,
    ext_attempted: bool,
    file_attempted: bool,
    // Fixed raw receipts, including contradictory/failed acquisitions.
    status: [Option<NativeStatus>; 4],
}
impl Entry {
    fn new() -> Self {
        Self {
            stage: Stage::Empty,
            generation: 0,
            file: ptr::null_mut(),
            ext: None,
            ext_attempted: false,
            file_attempted: false,
            status: [None; 4],
        }
    }
    fn record(&mut self, at: usize, operation: &'static str, status: i32) {
        self.status[at] = Some(NativeStatus {
            operation,
            status,
            bytes: 0,
        });
    }
}
struct Context {
    // Set once while uniquely boxed, before Bound/C exposure; never moved later.
    graph: *const Graph,
    track: Track,
    length: AtomicU64,
    generation: AtomicU64,
    frame: AtomicBool,
    cause: AtomicU8,
    first_cause: AtomicU8,
    panic_next: AtomicBool,
    inflight: AtomicUsize,
    calls: AtomicU64,
    requested: AtomicU64,
    returned: AtomicU64,
    drops: std::sync::Arc<AtomicUsize>,
}
impl Context {
    fn new(track: Track, drops: std::sync::Arc<AtomicUsize>) -> Self {
        Self {
            graph: ptr::null(),
            track,
            length: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            frame: AtomicBool::new(false),
            cause: AtomicU8::new(NONE),
            first_cause: AtomicU8::new(NONE),
            panic_next: AtomicBool::new(false),
            inflight: AtomicUsize::new(0),
            calls: AtomicU64::new(0),
            requested: AtomicU64::new(0),
            returned: AtomicU64::new(0),
            drops,
        }
    }
    fn fault(&self, cause: u8) {
        // Preserve first diagnostic AND never lose a terminal cause to a racing refusal.
        let _ = self
            .first_cause
            .compare_exchange(NONE, cause, Ordering::AcqRel, Ordering::Acquire);
        self.cause.fetch_max(cause, Ordering::AcqRel);
        // Atomic withdrawal only inside C; owner poisoning happens on return.
        let graph = unsafe { &*self.graph };
        graph.input_fault.fetch_max(cause, Ordering::AcqRel);
        if cause >= THREAD {
            graph.terminal.store(true, Ordering::Release);
        }
    }
    fn charge(&self, counter: &AtomicU64, amount: u64, limit: u64) -> Result<(), u8> {
        // Only the admitted owning callback updates these counters; no retry loop.
        let next = counter
            .load(Ordering::Relaxed)
            .checked_add(amount)
            .filter(|n| *n <= limit)
            .ok_or(BUDGET)?;
        counter.store(next, Ordering::Relaxed);
        Ok(())
    }
    fn enter(&self, requested: u64) -> Result<CallbackGuard<'_>, u8> {
        // SAFETY: SDK receives only our live, pinned context; graph is retained
        // through both closes, including ambiguous acquisition with null output.
        let graph = unsafe { &*self.graph };
        if graph.owner.get() != Some(&thread::current().id()) {
            return Err(THREAD);
        }
        if !self.frame.load(Ordering::Acquire) || graph.borrowed.load(Ordering::Acquire) {
            return Err(REENTRY);
        }
        self.inflight
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| REENTRY)?;
        let guard = CallbackGuard(&self.inflight);
        self.charge(&self.calls, 1, CALL_CAP)?;
        self.charge(&self.requested, requested, BYTE_CAP)?;
        if self.cause.load(Ordering::Acquire) != NONE {
            return Err(self.cause.load(Ordering::Acquire));
        }
        if graph.input_fault.load(Ordering::Acquire) != NONE {
            return Err(DATA);
        }
        Ok(guard)
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}
impl Drop for Graph {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}
struct CallbackGuard<'a>(&'a AtomicUsize);
impl Drop for CallbackGuard<'_> {
    fn drop(&mut self) {
        self.0.store(0, Ordering::Release);
    }
}
struct BorrowGuard<'a>(&'a AtomicBool);
impl Drop for BorrowGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
struct Graph {
    // NO &mut Graph/D1 exists across C. Only admitted callbacks borrow this IO.
    io: UnsafeCell<DescriptorPreparation>,
    access: UnsafeCell<Option<CallbackAccess>>,
    contexts: [Box<Context>; 2],
    owner: OnceLock<ThreadId>,
    borrowed: AtomicBool,
    calling: AtomicBool,
    terminal: AtomicBool,
    input_fault: AtomicU8,
    reader_entries: AtomicU64,
    quarantine: UnsafeCell<Option<([Entry; 2], Io)>>,
    drops: std::sync::Arc<AtomicUsize>,
}
impl Graph {
    fn borrow(&self) -> Result<BorrowGuard<'_>, Fault> {
        if self
            .owner
            .get()
            .is_some_and(|t| *t != thread::current().id())
        {
            return Err(Fault::Cleanup);
        }
        self.borrowed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Fault::Cleanup)?;
        Ok(BorrowGuard(&self.borrowed))
    }
    fn poison(&self) {
        self.terminal.store(true, Ordering::Release);
        self.input_fault.fetch_max(DATA, Ordering::AcqRel);
        // Outside C only. Foreign callbacks never acquire IO, and synchronous
        // owning callbacks have returned before this method is called.
        unsafe { &*self.io.get() }.permit.poison();
    }
    fn outer(&self, cleanup: bool) -> Result<(), Fault> {
        if self.terminal.load(Ordering::Acquire) {
            self.poison(); // publish before any later known-sibling cleanup C call
            if !cleanup {
                return Err(Fault::Cleanup);
            }
        }
        let _borrow = self.borrow()?;
        let io = unsafe { &*self.io.get() };
        if cleanup {
            io.permit.cleanup_thread()
        } else {
            io.permit.check()?;
            if let Some(access) = unsafe { &*self.access.get() }.as_ref() {
                io.check_identity(&access.operation).map_err(read_fault)?;
            }
            Ok(())
        }
    }
    fn start(&self, slot: usize, cleanup: bool) -> Result<(), Fault> {
        self.outer(cleanup)?;
        let context = &self.contexts[slot];
        if self.calling.swap(true, Ordering::AcqRel)
            || context.inflight.load(Ordering::Acquire) != 0
            || self.borrowed.load(Ordering::Acquire)
            || context.frame.swap(true, Ordering::AcqRel)
        {
            self.poison();
            return Err(Fault::Cleanup);
        }
        context.calls.store(0, Ordering::Relaxed);
        context.requested.store(0, Ordering::Relaxed);
        context.returned.store(0, Ordering::Relaxed);
        Ok(())
    }
    fn end(&self, slot: usize, cleanup: bool) -> Result<(), Fault> {
        let context = &self.contexts[slot];
        // This closes the application's call frame, NOT the registered SDK lease.
        context.frame.store(false, Ordering::Release);
        self.calling.store(false, Ordering::Release);
        let cause = context.cause.load(Ordering::Acquire);
        if context.inflight.load(Ordering::Acquire) != 0
            || self.borrowed.load(Ordering::Acquire)
            || cause >= THREAD
        {
            self.poison();
            return Err(Fault::Cleanup);
        }
        let shared = self.input_fault.load(Ordering::Acquire);
        if shared >= THREAD {
            self.poison();
            if !cleanup {
                return Err(Fault::Cleanup);
            }
        }
        self.outer(cleanup)?;
        let cause = cause.max(shared);
        if cleanup || cause == NONE {
            Ok(())
        } else if cause == STALE {
            Err(Fault::Stale)
        } else {
            Err(Fault::Decoder)
        }
    }
}
// SAFETY for callbacks: client data must be exactly our live Context from SDK.
// Null/alignment can be refused; arbitrary dangling non-null pointers are NOT
// validated. No test invents one. SDK owns the writable buffer/count contract.
unsafe fn context<'a>(data: *mut c_void) -> Option<&'a Context> {
    if data.is_null() || !(data as usize).is_multiple_of(mem::align_of::<Context>()) {
        None
    } else {
        Some(unsafe { &*data.cast::<Context>() })
    }
}
unsafe extern "C" fn read_proc(
    data: *mut c_void,
    position: i64,
    count: u32,
    output: *mut c_void,
    actual: *mut u32,
) -> i32 {
    let actual_valid =
        !actual.is_null() && (actual as usize).is_multiple_of(mem::align_of::<u32>());
    // Valid count storage is zeroed before fallible admission; invalid storage
    // is never dereferenced, even when protocol failure takes priority.
    if actual_valid {
        unsafe {
            *actual = 0;
        }
    }
    let Some(context) = (unsafe { context(data) }) else {
        return IO_ERROR;
    };
    // EVERY valid-context callback checks worker/frame/reentry first. Invalid
    // parameters cannot disguise a post-close/foreign callback as ordinary DATA.
    let admitted = catch_unwind(AssertUnwindSafe(|| context.enter(0)));
    let _callback = match admitted {
        Ok(Ok(guard)) => guard,
        other => {
            context.fault(match other {
                Ok(Err(cause)) => cause,
                _ => PANIC,
            });
            return IO_ERROR;
        }
    };
    let graph = unsafe { &*context.graph };
    let _borrow = match graph.borrow() {
        Ok(guard) => guard,
        Err(_) => {
            context.fault(REENTRY);
            return IO_ERROR;
        }
    };
    if !actual_valid
        || count as usize > READ_CAP
        || position < 0
        || (count != 0 && output.is_null())
    {
        context.fault(DATA);
        return IO_ERROR;
    }
    if let Err(cause) = context.charge(&context.requested, u64::from(count), BYTE_CAP) {
        context.fault(cause);
        return IO_ERROR;
    }
    let bytes = if count == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(output.cast::<u8>(), count as usize) }
    };
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<usize, u8> {
        let io = unsafe { &mut *graph.io.get() };
        let access = unsafe { &*graph.access.get() }.as_ref().ok_or(STALE)?;
        let next = graph
            .reader_entries
            .load(Ordering::Relaxed)
            .checked_add(1)
            .ok_or(BUDGET)?;
        graph.reader_entries.store(next, Ordering::Relaxed);
        let read = io
            .read_with(
                ReadAccess::Callback(access),
                context.track,
                position as u64,
                bytes,
            )
            .map_err(|e| if e == ReadError::Stale { STALE } else { DATA })?;
        if context.panic_next.swap(false, Ordering::AcqRel) {
            panic!("fictional callback panic");
        }
        context.charge(&context.returned, read as u64, BYTE_CAP)?;
        Ok(read)
    }));
    match result {
        Ok(Ok(read)) => {
            unsafe {
                *actual = read as u32;
            }
            0
        }
        other => {
            context.fault(match other {
                Ok(Err(cause)) => cause,
                _ => PANIC,
            });
            bytes.fill(0);
            IO_ERROR
        }
    }
}

unsafe extern "C" fn size_proc(data: *mut c_void) -> i64 {
    let Some(context) = (unsafe { context(data) }) else {
        return 0;
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _callback = context.enter(0)?;
        let graph = unsafe { &*context.graph };
        let access = unsafe { &*graph.access.get() }.as_ref().ok_or(STALE)?;
        let io = unsafe { &*graph.io.get() };
        // Immutable authority only: NO permit-affinity/Store/Runtime mutex.
        ReadAccess::Callback(access).check(io).map_err(|_| STALE)
    }));
    match result {
        Ok(Ok(())) => (),
        Ok(Err(cause)) => context.fault(cause),
        Err(_) => context.fault(PANIC),
    }
    // No error channel; retained real full-file size, never stale-as-empty EOF.
    context.length.load(Ordering::Acquire) as i64
}
struct Native {
    // Sole owner of Box::into_raw allocation; Drop frees only after proved SDK
    // AND D1 teardown. No implicit Box/FD destructor on unknown ownership.
    graph: *mut Graph,
    entries: [Entry; 2],
    acquisition: Acquisition,
    io: Io,
    part: Option<u32>,
}
// SAFETY: one owning graph may MOVE factory->worker; !Sync remains structural.
// No raw SDK/FD use or destruction on a foreign thread: all paths check Graph
// owner/permit, callbacks reject foreign reads BEFORE an IO borrow. Wrong-thread
// destruction poisons and retains the entire allocation; no Box field drops it.
unsafe impl Send for Native {}
impl Native {
    fn graph(&self) -> &Graph {
        unsafe { &*self.graph }
    }
    fn retain(&mut self) {
        let graph = unsafe { &*self.graph };
        graph.poison();
        // Retain the literal SDK ledger/statuses too, not just callbacks/FDs.
        // All fields are preallocated and this never allocates or calls SDK.
        let entries = mem::replace(&mut self.entries, [Entry::new(), Entry::new()]);
        let io = mem::replace(&mut self.io, Io::new());
        unsafe {
            *graph.quarantine.get() = Some((entries, io));
        }
    }
    fn rejected(fault: Fault) -> Open<Token> {
        Open {
            handle: None,
            owned: false,
            fault: Some(fault),
        }
    }
    fn quarantine(&mut self, slot: usize) {
        self.entries[slot].stage = Stage::Unknown;
        self.graph().poison();
    }
    fn token(&self, slot: usize) -> Token {
        Token {
            slot,
            generation: self.entries[slot].generation,
            owner: thread::current().id(),
        }
    }
    fn checked(&self, token: Token) -> Result<usize, Fault> {
        if token.owner != thread::current().id()
            || token.slot >= 2
            || token.generation == 0
            || self.entries[token.slot].generation != token.generation
            || self.graph().contexts[token.slot]
                .generation
                .load(Ordering::Acquire)
                != token.generation
            || !matches!(self.entries[token.slot].stage, Stage::Audio | Stage::Ext)
        {
            return Err(Fault::Cleanup);
        }
        self.graph().outer(true)?;
        Ok(token.slot)
    }
    fn complete<T>(&mut self, slot: usize, result: Result<T, Fault>) -> Result<T, Fault> {
        if matches!(result, Err(Fault::Cleanup))
            || self.graph().contexts[slot].cause.load(Ordering::Acquire) >= THREAD
        {
            self.quarantine(slot);
            return Err(Fault::Cleanup);
        }
        result
    }
    fn ext(&self, token: Token) -> Result<(usize, ExtHandle), Fault> {
        let slot = self.checked(token)?;
        if self.entries[slot].stage != Stage::Ext {
            return Err(Fault::Cleanup);
        }
        Ok((slot, self.entries[slot].ext.ok_or(Fault::Cleanup)?))
    }
    fn retire(&mut self, token: Token) -> Result<(), Fault> {
        let slot = self.checked(token)?;
        // Access through raw pointer keeps NO reference into mutable ledger/native.
        let graph = unsafe { &*self.graph };
        if let Some(ext) = self.entries[slot].ext {
            if self.entries[slot].ext_attempted {
                return Err(Fault::Cleanup);
            }
            self.entries[slot].ext_attempted = true;
            let enter = || graph.start(slot, true);
            let leave = || graph.end(slot, true);
            self.io.last = None; // no raw Dispose receipt if the frame refuses entry
            let result = self.io.dispose(
                ext,
                &Frame {
                    enter: &enter,
                    leave: &leave,
                },
            );
            self.entries[slot].status[2] = self.io.last;
            if result.is_err() {
                self.quarantine(slot);
                return Err(Fault::Cleanup);
            }
            self.entries[slot].ext = None;
            self.entries[slot].stage = Stage::Audio;
        }
        if self.entries[slot].file_attempted {
            return Err(Fault::Cleanup);
        }
        self.entries[slot].file_attempted = true;
        let enter = || graph.start(slot, true);
        let leave = || graph.end(slot, true);
        let file = self.entries[slot].file;
        let (status, completion) = Frame {
            enter: &enter,
            leave: &leave,
        }
        .call(|| unsafe { (self.acquisition.close)(file) })?;
        self.entries[slot].record(3, "audio-close", status);
        if status != 0 || completion.is_err() {
            self.quarantine(slot);
            return Err(Fault::Cleanup);
        }
        // Last permissible SDK context use was INSIDE the just-returned Close.
        self.entries[slot].stage = Stage::Gone;
        self.entries[slot].file = ptr::null_mut();
        Ok(())
    }
}
impl Api for Native {
    type Handle = Token;
    fn open(
        &mut self,
        ticket: &Ticket,
        part: u32,
        track: core::Track,
        current: &dyn Fn() -> bool,
    ) -> Open<Token> {
        let slot = index(track);
        if self.graph().terminal.load(Ordering::Acquire) {
            self.graph().poison();
            return Self::rejected(Fault::Cleanup);
        }
        if !current() {
            return Self::rejected(Fault::Stale);
        }
        if self.part != Some(part) {
            return Self::rejected(Fault::CatalogChanged);
        }
        let graph = unsafe { &*self.graph };
        if let Err(error) = graph.outer(false) {
            if error == Fault::Cleanup {
                graph.poison();
            }
            return Self::rejected(error);
        }
        if !matches!(self.entries[slot].stage, Stage::Empty | Stage::Gone) {
            self.quarantine(slot);
            return Self::rejected(Fault::Cleanup);
        }
        {
            let Ok(_borrow) = graph.borrow() else {
                return Self::rejected(Fault::Cleanup);
            };
            let io = unsafe { &*graph.io.get() };
            let Some(expected) = &io.ticket else {
                return Self::rejected(Fault::CatalogChanged);
            };
            if ticket.key() != expected.key()
                || ticket.stamp() != expected.stamp()
                || ticket.parts() != expected.parts()
                || ticket.part(part).is_err()
                || io.track(audio_track(track)).is_err()
            {
                return Self::rejected(Fault::CatalogChanged);
            }
        }
        let Some(generation) = self.entries[slot]
            .generation
            .checked_add(1)
            .filter(|v| *v != 0)
        else {
            graph.poison();
            return Self::rejected(Fault::Cleanup);
        };
        self.entries[slot] = Entry {
            generation,
            ..Entry::new()
        };
        let context = &graph.contexts[slot];
        context.generation.store(generation, Ordering::Release);
        // MUST set Unknown before SDK exposure; even failed-null keeps graph.
        self.entries[slot].stage = Stage::Unknown;
        let mut raw = ptr::null_mut();
        let enter = || graph.start(slot, false);
        let leave = || graph.end(slot, false);
        let result = Frame {
            enter: &enter,
            leave: &leave,
        }
        .call(|| unsafe {
            (self.acquisition.open)(
                (&**context as *const Context).cast_mut().cast(),
                read_proc,
                None,
                size_proc,
                None,
                u32::from_be_bytes(*b"adts"),
                &mut raw,
            )
        });
        let (status, completion) = match result {
            Ok(value) => value,
            Err(error) => {
                // Frame refused BEFORE C exposure; no native owner was created.
                self.entries[slot].stage = Stage::Gone;
                if error == Fault::Cleanup {
                    self.graph().poison();
                }
                return Self::rejected(error);
            }
        };
        self.entries[slot].record(0, "callback-open", status);
        self.entries[slot].file = raw;
        if status != 0 || raw.is_null() {
            self.quarantine(slot);
            return Self::rejected(Fault::Cleanup);
        }
        self.entries[slot].stage = Stage::Audio;
        if let Err(fault) = completion {
            if fault == Fault::Cleanup {
                self.quarantine(slot);
                return Self::rejected(fault);
            }
            return Open {
                handle: Some(self.token(slot)),
                owned: true,
                fault: Some(fault),
            };
        }
        if !current() {
            return Open {
                handle: Some(self.token(slot)),
                owned: true,
                fault: Some(Fault::Stale),
            };
        }
        // Keep context/FDs/AudioFile live through wrapping, including failure.
        self.entries[slot].stage = Stage::Unknown;
        let mut wrapped = ptr::null_mut();
        let enter = || graph.start(slot, false);
        let leave = || graph.end(slot, false);
        let result = Frame {
            enter: &enter,
            leave: &leave,
        }
        .call(|| unsafe { (self.acquisition.wrap)(raw, 0, &mut wrapped) });
        let (status, completion) = match result {
            Ok(value) => value,
            Err(error) => {
                self.entries[slot].stage = Stage::Audio;
                if error == Fault::Cleanup {
                    self.graph().poison();
                }
                return Open {
                    handle: Some(self.token(slot)),
                    owned: true,
                    fault: Some(error),
                };
            }
        };
        self.entries[slot].record(1, "wrap", status);
        if !wrapped.is_null() {
            self.entries[slot].ext = Some(unsafe { ExtHandle::from_returned_raw(wrapped) });
        }
        if status != 0 || wrapped.is_null() {
            self.quarantine(slot);
            return Self::rejected(Fault::Cleanup);
        }
        self.entries[slot].stage = Stage::Ext;
        if completion == Err(Fault::Cleanup) {
            self.quarantine(slot);
            return Self::rejected(Fault::Cleanup);
        }
        Open {
            handle: Some(self.token(slot)),
            owned: true,
            fault: completion
                .err()
                .or_else(|| (!current()).then_some(Fault::Stale)),
        }
    }
    fn configure(
        &mut self,
        token: Token,
        current: &dyn Fn() -> bool,
    ) -> Result<(FileFormat, u64), Fault> {
        let (slot, ext) = self.ext(token)?;
        let graph = unsafe { &*self.graph };
        let enter = || graph.start(slot, false);
        let leave = || graph.end(slot, false);
        let result = self.io.configure(
            ext,
            current,
            &Frame {
                enter: &enter,
                leave: &leave,
            },
        );
        self.complete(slot, result)
    }
    fn seek(&mut self, token: Token, frame: i64, current: &dyn Fn() -> bool) -> Result<(), Fault> {
        let (slot, ext) = self.ext(token)?;
        let graph = unsafe { &*self.graph };
        let enter = || graph.start(slot, false);
        let leave = || graph.end(slot, false);
        let result = self.io.seek(
            ext,
            frame,
            current,
            &Frame {
                enter: &enter,
                leave: &leave,
            },
        );
        self.complete(slot, result)
    }
    fn tell(&mut self, token: Token, current: &dyn Fn() -> bool) -> Result<i64, Fault> {
        let (slot, ext) = self.ext(token)?;
        let graph = unsafe { &*self.graph };
        let enter = || graph.start(slot, false);
        let leave = || graph.end(slot, false);
        let result = self.io.tell(
            ext,
            current,
            &Frame {
                enter: &enter,
                leave: &leave,
            },
        );
        self.complete(slot, result)
    }
    fn read(
        &mut self,
        token: Token,
        output: &mut [f32],
        current: &dyn Fn() -> bool,
    ) -> Result<Span, Fault> {
        let (slot, ext) = self.ext(token)?;
        let graph = unsafe { &*self.graph };
        let enter = || graph.start(slot, false);
        let leave = || graph.end(slot, false);
        let result = self.io.read(
            ext,
            output,
            current,
            &Frame {
                enter: &enter,
                leave: &leave,
            },
        );
        self.complete(slot, result)
    }
    fn dispose(&mut self, token: Token) -> Result<(), Fault> {
        let result = self.retire(token);
        if result.is_err() {
            self.graph().poison();
        }
        result
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        // Known siblings get one attempt even if another acquisition was unknown.
        for slot in 0..2 {
            if matches!(self.entries[slot].stage, Stage::Audio | Stage::Ext) {
                let token = self.token(slot);
                let _ = self.dispose(token);
            }
        }
        let graph = unsafe { &*self.graph };
        if self
            .entries
            .iter()
            .any(|e| !matches!(e.stage, Stage::Empty | Stage::Gone))
            || graph.terminal.load(Ordering::Acquire)
            || graph.outer(true).is_err()
        {
            self.retain();
            return; // Deliberately retain FULL ledger/context/permit/FD allocation.
        }
        {
            let Ok(_borrow) = graph.borrow() else {
                self.retain();
                return;
            };
            if unsafe { &mut *graph.io.get() }.close().is_err() {
                self.retain();
                return;
            }
        }
        // SAFETY: exclusive owner, all SDK leases ended through successful
        // ExtDispose/AudioFileClose epilogues, checked FDs gone. No async calls,
        // escaped references or active callback. This is NOT an OS output fence.
        unsafe {
            drop(Box::from_raw(self.graph));
        }
    }
}
struct SavedEpoch(OperationEpoch);
impl Epoch for SavedEpoch {
    fn current(&self) -> Option<u64> {
        self.0.current()
    }
}
/// Source-only mechanism, not registered with commands or a production root.
struct SavedDecoder {
    inner: decoder::Adapter<Native, SavedEpoch>,
}
impl SavedDecoder {
    fn new(permit: DecoderPermit) -> Result<Self, Fault> {
        permit.construction()?;
        let epoch = permit.operation_epoch();
        let drops = std::sync::Arc::new(AtomicUsize::new(0));
        let mut graph = Box::new(Graph {
            io: UnsafeCell::new(DescriptorPreparation::new(permit)),
            access: UnsafeCell::new(None),
            contexts: [
                Box::new(Context::new(Track::Microphone, drops.clone())),
                Box::new(Context::new(Track::Call, drops.clone())),
            ],
            owner: OnceLock::new(),
            borrowed: AtomicBool::new(false),
            calling: AtomicBool::new(false),
            terminal: AtomicBool::new(false),
            input_fault: AtomicU8::new(NONE),
            reader_entries: AtomicU64::new(0),
            quarantine: UnsafeCell::new(None),
            drops,
        });
        let raw = &*graph as *const Graph;
        for context in &mut graph.contexts {
            context.graph = raw;
        }
        let native = Native {
            graph: Box::into_raw(graph),
            entries: [Entry::new(), Entry::new()],
            acquisition: Acquisition::native(),
            io: Io::new(),
            part: None,
        };
        Ok(Self {
            inner: decoder::Adapter::new(native, SavedEpoch(epoch)),
        })
    }
    fn admit_fixture(
        &mut self,
        store: &Store,
        parent: &Path,
        grant: PreparedGrant,
        binding: BindingPermit,
        part: u32,
        tracks: &[Track],
    ) -> Result<Control, Error> {
        let graph = self.inner.api.graph();
        // No pointer has been exposed; all boxes existed before the sole Bound CAS.
        unsafe { &mut *graph.io.get() }.admit_fixture(store, parent, grant, binding, part, tracks)
    }
    fn ticket(&self) -> &Ticket {
        unsafe { &*self.inner.api.graph().io.get() }
            .ticket
            .as_ref()
            .expect("admitted private decoder")
    }
    fn outcome<T>(&self, result: Result<T, Fault>) -> Result<T, Fault> {
        if matches!(result, Err(Fault::Cleanup)) {
            self.inner.api.graph().poison();
        }
        result
    }

    fn select(&mut self, part: u32, tracks: &[core::Track]) -> Result<(), Fault> {
        // Slice matching is constant work; never collect/traverse caller-sized
        // input before the fixed two-lane/nonempty/unique contract is checked.
        let selected = match tracks {
            [first] => [audio_track(*first), audio_track(*first)],
            [first, second] if first != second => [audio_track(*first), audio_track(*second)],
            _ => return Err(Fault::Invalid),
        };
        let graph = self.inner.api.graph();
        // Independent of Adapter slot accounting, including direct mocked Api
        // use: NEVER touch a D1 descriptor while any SDK context lease remains.
        if self
            .inner
            .api
            .entries
            .iter()
            .any(|e| !matches!(e.stage, Stage::Empty | Stage::Gone))
        {
            graph.poison();
            return Err(Fault::Cleanup);
        }
        if graph.terminal.load(Ordering::Acquire) {
            return Err(Fault::Cleanup);
        }
        graph.owner.get_or_init(|| thread::current().id());
        {
            let _borrow = graph.borrow()?;
            let io = unsafe { &mut *graph.io.get() };
            let access = io.callback_access().map_err(read_fault)?;
            io.select_part(&access.operation, part, &selected[..tracks.len()])
                .map_err(read_fault)?;
            graph.input_fault.store(NONE, Ordering::Release);
            for context in &graph.contexts {
                context.cause.store(NONE, Ordering::Release);
                context.first_cause.store(NONE, Ordering::Release);
                context.length.store(
                    io.track(context.track)
                        .map(|t| t.observation.bytes)
                        .unwrap_or(0),
                    Ordering::Release,
                );
            }
            unsafe {
                *graph.access.get() = Some(access);
            }
        }
        self.inner.api.part = Some(part);
        Ok(())
    }
}
impl Decoder for SavedDecoder {
    fn begin(
        &mut self,
        ticket: &Ticket,
        part: u32,
        tracks: &[core::Track],
        frame: u64,
    ) -> Result<(), Fault> {
        let result = (|| {
            self.close()?; // SDK leases end BEFORE reselecting any D1 descriptor.
            self.select(part, tracks)?;
            self.inner.begin(ticket, part, tracks, frame)
        })();
        self.outcome(result)
    }
    fn read(&mut self, track: core::Track, frame: u64, out: &mut [f32]) -> Result<Read, Fault> {
        let result = (|| {
            self.inner.api.graph().outer(false)?;
            self.inner.read(track, frame, out)
        })();
        self.outcome(result)
    }
    fn close(&mut self) -> Result<(), Fault> {
        let result = (|| {
            self.inner.api.graph().outer(true)?;
            let result = self.inner.close();
            if self.inner.api.graph().terminal.load(Ordering::Acquire) {
                Err(Fault::Cleanup)
            } else {
                result
            }
        })();
        // Still NO confirm_closed while root/FDs remain for the next begin.
        self.outcome(result)
    }
}

fn index(track: core::Track) -> usize {
    match track {
        core::Track::Microphone => 0,
        core::Track::Call => 1,
    }
}
fn audio_track(track: core::Track) -> Track {
    match track {
        core::Track::Microphone => Track::Microphone,
        core::Track::Call => Track::Call,
    }
}
fn read_fault(error: ReadError) -> Fault {
    match error {
        ReadError::Cleanup => Fault::Cleanup,
        ReadError::Stale => Fault::Stale,
        ReadError::Missing => Fault::MissingSource,
        _ => Fault::Decoder,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Seed;
    use super::*;
    use crate::playback::owner::{Fixture, ProcessOwner, Status};
    use std::{cell::RefCell, fs, sync::Arc};
    #[derive(Clone)]
    struct Sim {
        open_status: i32,
        open_ref: bool,
        wrap_status: i32,
        wrap_ref: bool,
        ext_status: i32,
        file_status: i32,
        input: bool,
        closing_input: bool,
        invalid_actual: u8,
        rejected_actual: usize,
        refused_reads: usize,
        context: usize,
        reads: usize,
        events: Vec<&'static str>,
    }
    impl Default for Sim {
        fn default() -> Self {
            Self {
                open_status: 0,
                open_ref: true,
                wrap_status: 0,
                wrap_ref: true,
                ext_status: 0,
                file_status: 0,
                input: true,
                closing_input: false,
                invalid_actual: 0,
                rejected_actual: 0,
                refused_reads: 0,
                context: 0,
                reads: 0,
                events: Vec::new(),
            }
        }
    }
    type AcquisitionHook = Option<(&'static str, Box<dyn FnOnce()>)>;
    thread_local! {
        static SIM:RefCell<Sim>=RefCell::new(Sim::default());
        static ACQUISITION_HOOK:RefCell<AcquisitionHook>=RefCell::new(None);
    }
    fn acquisition_hook(at: &str) {
        let hook = ACQUISITION_HOOK.with(|s| {
            let mut slot = s.borrow_mut();
            if slot.as_ref().is_some_and(|(point, _)| *point == at) {
                slot.take()
            } else {
                None
            }
        });
        if let Some((_, hook)) = hook {
            hook();
        }
    }
    fn simulate(config: Sim) {
        SIM.with(|s| *s.borrow_mut() = config);
    }
    fn callback_input(data: *mut c_void, read: ReadProc, size: SizeProc) {
        let length = unsafe { size(data) };
        let mut bytes = [0u8; 8];
        let mut actual = 99;
        let status = unsafe { read(data, 0, 8, bytes.as_mut_ptr().cast(), &mut actual) };
        SIM.with(|s| {
            let mut s = s.borrow_mut();
            if status == 0 && actual == 8 && length > 0 {
                s.reads += 1;
            } else if status != 0 && actual == 0 {
                s.refused_reads += 1;
            }
        });
    }
    unsafe extern "C" fn fake_open(
        data: *mut c_void,
        read: ReadProc,
        _: Option<WriteProc>,
        size: SizeProc,
        _: Option<SetSizeProc>,
        _: u32,
        out: *mut *mut c_void,
    ) -> i32 {
        let config = SIM.with(|s| {
            let mut s = s.borrow_mut();
            s.events.push("open");
            s.context = data as usize;
            s.clone()
        });
        if config.invalid_actual != 0 {
            let mut bytes = [9u8; 8];
            let mut counts = [0xA5A5A5A5u32; 2]; // known aligned, owned valid storage
            let actual = if config.invalid_actual == 1 {
                ptr::null_mut()
            } else {
                unsafe { counts.as_mut_ptr().cast::<u8>().add(1).cast::<u32>() }
            };
            let status = unsafe { read(data, 0, 8, bytes.as_mut_ptr().cast(), actual) };
            SIM.with(|slot| {
                if status != 0 && bytes == [9; 8] && counts == [0xA5A5A5A5; 2] {
                    slot.borrow_mut().rejected_actual += 1;
                }
            });
            // SDK deliberately ignores the first refusal: input must STAY
            // withdrawn and its eventual status0 must not validate the open.
            callback_input(data, read, size);
        }
        if config.input {
            callback_input(data, read, size);
        }
        unsafe {
            *out = if config.open_ref {
                ptr::dangling_mut::<c_void>()
            } else {
                ptr::null_mut()
            };
        }
        acquisition_hook("open");
        config.open_status
    }
    unsafe extern "C" fn fake_wrap(_: *mut c_void, _: u8, out: *mut *mut c_void) -> i32 {
        let config = SIM.with(|s| {
            let mut s = s.borrow_mut();
            s.events.push("wrap");
            s.clone()
        });
        unsafe {
            *out = if config.wrap_ref {
                2usize as *mut c_void
            } else {
                ptr::null_mut()
            };
        }
        acquisition_hook("wrap");
        config.wrap_status
    }
    unsafe extern "C" fn fake_ext_close(_: *mut c_void) -> i32 {
        let config = SIM.with(|s| {
            let mut s = s.borrow_mut();
            s.events.push("ext-close");
            s.clone()
        });
        if config.closing_input {
            callback_input(config.context as *mut c_void, read_proc, size_proc);
        }
        config.ext_status
    }
    unsafe extern "C" fn fake_file_close(_: *mut c_void) -> i32 {
        let config = SIM.with(|s| {
            let mut s = s.borrow_mut();
            s.events.push("file-close");
            s.clone()
        });
        if config.closing_input {
            callback_input(config.context as *mut c_void, read_proc, size_proc);
        }
        config.file_status
    }
    fn mock(decoder: &mut SavedDecoder) {
        decoder.inner.api.acquisition = Acquisition {
            open: fake_open,
            wrap: fake_wrap,
            close: fake_file_close,
        };
        decoder.inner.api.io.dispose_fn = fake_ext_close;
    }
    struct Live {
        seed: Seed,
        owner: Arc<ProcessOwner>,
        fixture: Fixture,
        decoder: SavedDecoder,
        control: Control,
    }
    fn live() -> Live {
        simulate(Sim::default());
        let seed = Seed::new();
        seed.add(0, &[Track::Microphone, Track::Call]);
        live_seed(seed)
    }
    fn live_seed(seed: Seed) -> Live {
        let owner = Arc::new(ProcessOwner::isolated());
        let mut fixture = owner.fixture().unwrap();
        let mut permit = fixture.decoder().unwrap();
        let binding = permit.take_binding().unwrap();
        let mut decoder = SavedDecoder::new(permit).unwrap();
        mock(&mut decoder);
        let control = decoder
            .admit_fixture(
                &seed.store,
                &seed.base,
                seed.grant(),
                binding,
                0,
                &[Track::Microphone, Track::Call],
            )
            .unwrap();
        fixture.activate().unwrap();
        fixture.arm_for_test(1).unwrap();
        decoder
            .select(0, &[core::Track::Microphone, core::Track::Call])
            .unwrap();
        Live {
            seed,
            owner,
            fixture,
            decoder,
            control,
        }
    }
    fn open(live: &mut Live, track: core::Track) -> Open<Token> {
        let ticket = live.decoder.ticket().clone();
        live.decoder.inner.api.open(&ticket, 0, track, &|| true)
    }
    fn dump(decoder: &SavedDecoder) {
        println!(
            "last_successful_extent={:?} seek_calls={:?} last_tell={:?} last={:?} first_error={:?}",
            decoder.inner.api.io.reported_extent,
            decoder.inner.api.io.seek_calls,
            decoder.inner.api.io.last_tell,
            decoder.inner.api.io.last,
            decoder.inner.api.io.error
        );
        for (i, entry) in decoder.inner.api.entries.iter().enumerate() {
            let c = &decoder.inner.api.graph().contexts[i];
            println!("slot={i} generation={} stage={:?} statuses={:?} first={} cause={} calls={} requested={} returned={} inflight={} frame={}",entry.generation,entry.stage,entry.status,c.first_cause.load(Ordering::Acquire),c.cause.load(Ordering::Acquire),c.calls.load(Ordering::Relaxed),c.requested.load(Ordering::Relaxed),c.returned.load(Ordering::Relaxed),c.inflight.load(Ordering::Acquire),c.frame.load(Ordering::Acquire));
        }
    }
    fn finish(live: Live) {
        let Live {
            seed,
            owner,
            fixture,
            decoder,
            control,
        } = live;
        let drops = decoder.inner.api.graph().drops.clone();
        dump(&decoder);
        drop(decoder);
        assert_eq!(drops.load(Ordering::Relaxed), 3);
        drop(control);
        fixture.finish().unwrap();
        assert_eq!(owner.status(), Status::Idle);
        drop(seed);
    }
    fn direct(live: &mut Live, position: i64, count: u32) -> (i32, u32, Vec<u8>) {
        let graph = live.decoder.inner.api.graph();
        graph.start(0, false).unwrap();
        let mut data = vec![9; usize::try_from(count).unwrap().min(READ_CAP)];
        let mut actual = 99;
        let context = (&*graph.contexts[0] as *const Context).cast_mut().cast();
        let status = unsafe {
            read_proc(
                context,
                position,
                count,
                data.as_mut_ptr().cast(),
                &mut actual,
            )
        };
        let completion = graph.end(0, false);
        println!("direct position={position} count={count} status={status} actual={actual} completion={completion:?}");
        (status, actual, data)
    }
    #[test]
    fn callback_route_uses_actual_store_bytes_and_keeps_context_through_both_closes() {
        let mut live = live();
        simulate(Sim {
            closing_input: true,
            ..Sim::default()
        });
        let opened = open(&mut live, core::Track::Microphone);
        dump(&live.decoder);
        assert_eq!(opened.fault, None);
        let token = opened.handle.unwrap();
        live.decoder.inner.api.dispose(token).unwrap();
        SIM.with(|s| {
            let s = s.borrow();
            assert_eq!(s.events, ["open", "wrap", "ext-close", "file-close"]);
            assert_eq!(s.reads, 3);
        });
        assert_eq!(
            live.decoder.inner.api.graph().drops.load(Ordering::Relaxed),
            0
        );
        finish(live);
    }
    #[test]
    fn callback_zero_byte_eof_and_short_tail_are_distinct_from_refusal() {
        let mut live = live();
        let length = live.decoder.inner.api.graph().contexts[0]
            .length
            .load(Ordering::Acquire);
        assert_eq!(direct(&mut live, 0, 0).0, 0);
        assert_eq!(direct(&mut live, length as i64, 8), (0, 0, vec![0; 8]));
        let (status, actual, data) = direct(&mut live, length as i64 - 3, 8);
        assert_eq!((status, actual), (0, 3));
        assert_eq!(&data[3..], &[0; 5]);
        finish(live);
    }
    #[test]
    fn callback_negative_overflow_oversize_and_null_count_refuse_without_io() {
        for (position, count) in [(-1, 8), (i64::MAX, 8), (0, READ_CAP as u32 + 1)] {
            let mut live = live();
            let (status, actual, _) = direct(&mut live, position, count);
            assert_ne!(status, 0);
            assert_eq!(actual, 0);
            finish(live);
        }
        let live = live();
        let graph = live.decoder.inner.api.graph();
        graph.start(0, false).unwrap();
        let c = (&*graph.contexts[0] as *const Context).cast_mut().cast();
        assert_ne!(
            unsafe { read_proc(c, 0, 0, ptr::null_mut(), ptr::null_mut()) },
            0
        );
        assert_eq!(unsafe { size_proc(ptr::null_mut()) }, 0);
        assert_eq!(graph.end(0, false), Err(Fault::Decoder));
        finish(live);
    }
    #[test]
    fn callback_refusal_keeps_real_size_and_does_not_adopt_new_operation() {
        let live = live();
        let graph = live.decoder.inner.api.graph();
        let length = graph.contexts[0].length.load(Ordering::Acquire);
        graph.start(0, false).unwrap(); // accepted old intent enters SDK first
        live.fixture.arm_for_test(2).unwrap(); // new intent arrives while in C
        let c = (&*graph.contexts[0] as *const Context).cast_mut().cast();
        let mut bytes = [9u8; 8];
        let mut actual = 99;
        let status = unsafe { read_proc(c, 0, 8, bytes.as_mut_ptr().cast(), &mut actual) };
        let size = unsafe { size_proc(c) };
        let completion = graph.end(0, false);
        println!("replaced callback status={status} actual={actual} size={size} completion={completion:?}");
        assert_ne!(status, 0);
        assert_eq!(actual, 0);
        assert_eq!(bytes, [0; 8]);
        assert_eq!(size, length as i64);
        assert_eq!(completion, Err(Fault::Stale));
        assert_eq!(graph.contexts[0].first_cause.load(Ordering::Acquire), STALE);
        finish(live);
    }
    #[test]
    fn callback_path_replacement_never_redirects_admitted_descriptor() {
        let mut live = live();
        let path = live.seed.part(0).join(Track::Microphone.file());
        fs::rename(&path, path.with_extension("old")).unwrap();
        fs::write(&path, b"replacement fictional bytes").unwrap();
        let (status, actual, data) = direct(&mut live, 0, 8);
        match (status, actual) {
            (0, 8) => assert_eq!(&data, b"fictiona"),
            (status, 0) if status != 0 => assert_eq!(data, vec![0; 8]),
            other => panic!("unexpected opened-object outcome {other:?}"),
        }
        finish(live);
    }
    #[test]
    fn callback_in_place_change_refuses_instead_of_false_eof() {
        let mut live = live();
        fs::write(live.seed.part(0).join(Track::Microphone.file()), b"new").unwrap();
        let (status, actual, data) = direct(&mut live, 0, 8);
        assert_ne!(status, 0);
        assert_eq!(actual, 0);
        assert_eq!(data, vec![0; 8]);
        finish(live);
    }
    #[test]
    fn callback_missing_frame_and_recursive_borrow_are_terminal_before_io() {
        for held in [false, true] {
            let live = live();
            let graph = live.decoder.inner.api.graph();
            if held {
                graph.start(0, false).unwrap();
                graph.borrowed.store(true, Ordering::Release);
            }
            let c = (&*graph.contexts[0] as *const Context).cast_mut().cast();
            let mut bytes = [9u8; 8];
            let mut actual = 9;
            assert_ne!(
                unsafe { read_proc(c, 0, 8, bytes.as_mut_ptr().cast(), &mut actual) },
                0
            );
            assert_eq!(actual, 0);
            assert_eq!(bytes, [9; 8]);
            graph.borrowed.store(false, Ordering::Release);
            if held {
                assert_eq!(graph.end(0, false), Err(Fault::Cleanup));
            } else {
                graph.poison();
            }
            let drops = graph.drops.clone();
            drop(live.decoder);
            assert_eq!(drops.load(Ordering::Relaxed), 0);
            assert_eq!(live.owner.status(), Status::Terminal);
        }
    }
    #[test]
    fn callback_work_caps_and_checked_counter_exhaustion_refuse_before_transfer() {
        for requested in [BYTE_CAP, u64::MAX] {
            let live = live();
            let graph = live.decoder.inner.api.graph();
            graph.start(0, false).unwrap();
            let c = &graph.contexts[0];
            c.requested.store(requested, Ordering::Relaxed);
            let mut bytes = [9u8; 8];
            let mut actual = 9;
            assert_ne!(
                unsafe {
                    read_proc(
                        (&**c as *const Context).cast_mut().cast(),
                        0,
                        8,
                        bytes.as_mut_ptr().cast(),
                        &mut actual,
                    )
                },
                0
            );
            assert_eq!(actual, 0);
            assert_eq!(c.returned.load(Ordering::Relaxed), 0);
            assert_eq!(c.first_cause.load(Ordering::Acquire), BUDGET);
            assert_eq!(graph.end(0, false), Err(Fault::Decoder));
            finish(live);
        }
        let live = live();
        let graph = live.decoder.inner.api.graph();
        graph.start(0, false).unwrap();
        let c = &graph.contexts[0];
        c.calls.store(CALL_CAP, Ordering::Relaxed);
        let _ = unsafe { size_proc((&**c as *const Context).cast_mut().cast()) };
        assert_eq!(c.first_cause.load(Ordering::Acquire), BUDGET);
        let _ = graph.end(0, false);
        finish(live);
    }
    #[test]
    fn ambiguous_open_matrix_retains_full_graph_even_without_adapter_slot() {
        for (status, reference) in [(-1, false), (-1, true), (0, false)] {
            let mut live = live();
            simulate(Sim {
                open_status: status,
                open_ref: reference,
                ..Sim::default()
            });
            let opened = open(&mut live, core::Track::Microphone);
            dump(&live.decoder);
            assert_eq!(opened.fault, Some(Fault::Cleanup));
            assert!(opened.handle.is_none());
            let graph = live.decoder.inner.api.graph();
            let drops = graph.drops.clone();
            assert!(unsafe { &*graph.io.get() }.count() > 0);
            drop(live.decoder);
            assert_eq!(drops.load(Ordering::Relaxed), 0);
            assert_eq!(live.owner.status(), Status::Terminal);
            SIM.with(|s| assert_eq!(s.borrow().events, ["open"]));
        }
    }
    #[test]
    fn ambiguous_wrap_matrix_never_disposes_unowned_result_or_closes_dependencies() {
        for (status, reference) in [(-1, false), (-1, true), (0, false)] {
            let mut live = live();
            simulate(Sim {
                wrap_status: status,
                wrap_ref: reference,
                ..Sim::default()
            });
            assert_eq!(
                open(&mut live, core::Track::Microphone).fault,
                Some(Fault::Cleanup)
            );
            dump(&live.decoder);
            let drops = live.decoder.inner.api.graph().drops.clone();
            drop(live.decoder);
            assert_eq!(drops.load(Ordering::Relaxed), 0);
            SIM.with(|s| assert_eq!(s.borrow().events, ["open", "wrap"]));
            assert_eq!(live.owner.status(), Status::Terminal);
        }
    }
    #[test]
    fn close_failures_publish_terminal_and_never_retry_or_free_dependent_context() {
        for ext in [false, true] {
            let mut live = live();
            let token = open(&mut live, core::Track::Microphone).handle.unwrap();
            simulate(Sim {
                ext_status: if ext { -1 } else { 0 },
                file_status: if ext { 0 } else { -1 },
                ..Sim::default()
            });
            assert_eq!(live.decoder.inner.api.dispose(token), Err(Fault::Cleanup));
            dump(&live.decoder);
            assert_eq!(live.owner.status(), Status::Terminal);
            let drops = live.decoder.inner.api.graph().drops.clone();
            drop(live.decoder);
            assert_eq!(drops.load(Ordering::Relaxed), 0);
            SIM.with(|s| {
                assert_eq!(
                    s.borrow().events,
                    if ext {
                        vec!["ext-close"]
                    } else {
                        vec!["ext-close", "file-close"]
                    }
                )
            });
        }
    }
    #[test]
    fn stale_token_never_targets_reused_lease_and_generation_exhaustion_stops_before_open() {
        {
            let mut live = live();
            let first = open(&mut live, core::Track::Microphone).handle.unwrap();
            live.decoder.inner.api.dispose(first).unwrap();
            let next = open(&mut live, core::Track::Microphone).handle.unwrap();
            assert_ne!(first.generation, next.generation);
            assert_eq!(live.decoder.inner.api.checked(first), Err(Fault::Cleanup));
            live.decoder.inner.api.dispose(next).unwrap();
            finish(live);
        }
        let mut live = live();
        live.decoder.inner.api.entries[0].generation = u64::MAX;
        assert_eq!(
            open(&mut live, core::Track::Microphone).fault,
            Some(Fault::Cleanup)
        );
        SIM.with(|s| assert!(s.borrow().events.is_empty()));
        drop(live.decoder);
        assert_eq!(live.owner.status(), Status::Terminal);
    }
    #[test]
    fn rejected_ticket_or_part_never_acquires_sdk_handle() {
        let mut live = live();
        let ticket = live.decoder.ticket().clone();
        let forged = Ticket::validated(
            crate::playback::source::Key::new(999, 1).unwrap(),
            ticket.stamp(),
            ticket.parts().to_vec(),
        )
        .unwrap();
        assert_eq!(
            live.decoder
                .inner
                .api
                .open(&forged, 0, core::Track::Microphone, &|| true)
                .fault,
            Some(Fault::CatalogChanged)
        );
        assert_eq!(
            live.decoder
                .inner
                .api
                .open(&ticket, 1, core::Track::Microphone, &|| true)
                .fault,
            Some(Fault::CatalogChanged)
        );
        SIM.with(|s| assert!(s.borrow().events.is_empty()));
        finish(live);
    }
    #[test]
    fn foreign_callback_and_wrong_thread_drop_never_use_or_free_foreign_graph() {
        let mut live = live();
        let _token = open(&mut live, core::Track::Microphone).handle.unwrap();
        let drops = live.decoder.inner.api.graph().drops.clone();
        let address = &*live.decoder.inner.api.graph().contexts[0] as *const Context as usize;
        // Only a live immutable callback pointer crosses; it remains allocated.
        let result = thread::spawn(move || unsafe { size_proc(address as *mut c_void) })
            .join()
            .unwrap();
        assert!(result > 0);
        let graph = live.decoder.inner.api.graph();
        assert_eq!(graph.contexts[0].cause.load(Ordering::Acquire), THREAD);
        thread::spawn(move || drop(live.decoder)).join().unwrap();
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        assert_eq!(live.owner.status(), Status::Terminal);
        SIM.with(|s| assert_eq!(s.borrow().events, ["open", "wrap"]));
    }
    #[test]
    fn operation_close_does_not_confirm_permit_while_root_and_tracks_remain() {
        let mut live = live();
        let token = open(&mut live, core::Track::Microphone).handle.unwrap();
        live.decoder.inner.api.dispose(token).unwrap();
        live.decoder.close().unwrap();
        let graph = live.decoder.inner.api.graph();
        assert!(unsafe { &*graph.io.get() }.count() > 0);
        assert!(!unsafe { &*graph.io.get() }.confirmed);
        live.fixture.arm_for_test(2).unwrap();
        live.decoder.select(0, &[core::Track::Call]).unwrap();
        let token = open(&mut live, core::Track::Call).handle.unwrap();
        live.decoder.inner.api.dispose(token).unwrap();
        finish(live);
    }
    struct NeverCatalog;
    impl crate::playback::source::Catalog for NeverCatalog {
        fn resolve(&mut self, _: crate::playback::source::Key) -> Result<Ticket, Fault> {
            Err(Fault::NativeUnavailable)
        }
        fn current(&mut self, _: &Ticket) -> bool {
            false
        }
    }
    struct NeverRenderer;
    impl crate::playback::output::Renderer for NeverRenderer {
        fn begin(
            &mut self,
            _: crate::playback::output::RenderRequest,
        ) -> Result<crate::playback::output::Mapping, Fault> {
            Err(Fault::NativeUnavailable)
        }
        fn process(
            &mut self,
            _: &[core::Pair],
            _: &mut [crate::playback::handoff::Frame],
        ) -> Result<crate::playback::output::Converted, Fault> {
            Err(Fault::NativeUnavailable)
        }
        fn drain(
            &mut self,
            _: u64,
            _: core::End,
            _: &mut [crate::playback::handoff::Frame],
        ) -> Result<crate::playback::output::Drain, Fault> {
            Err(Fault::NativeUnavailable)
        }
        fn close(&mut self) -> Result<(), Fault> {
            Ok(())
        }
    }
    #[test]
    fn consuming_actual_worker_receipt_requires_final_descriptor_cleanup() {
        for fail in [false, true] {
            let seed = Seed::new();
            seed.add(0, &[Track::Microphone]);
            let owner = ProcessOwner::isolated();
            let mut association = None;
            let (control, mut worker, output) = owner
                .create(|mut permit| {
                    let binding = permit.take_binding()?;
                    let mut decoder = SavedDecoder::new(permit)?;
                    let bound = decoder
                        .admit_fixture(
                            &seed.store,
                            &seed.base,
                            seed.grant(),
                            binding,
                            0,
                            &[Track::Microphone],
                        )
                        .map_err(|_| Fault::CatalogChanged)?;
                    if fail {
                        let graph = decoder.inner.api.graph();
                        let mut first = true;
                        unsafe { &mut *graph.io.get() }.hooks.close = Some(Box::new(move |raw| {
                            super::super::close_fd(raw)?;
                            if mem::take(&mut first) {
                                Err(std::io::Error::from_raw_os_error(libc::EIO))
                            } else {
                                Ok(())
                            }
                        }));
                    }
                    association = Some(bound);
                    Ok((
                        NeverCatalog,
                        decoder,
                        NeverRenderer,
                        crate::playback::output::Unavailable,
                    ))
                })
                .unwrap();
            control.shutdown().unwrap();
            assert_eq!(worker.step(), crate::playback::worker::Step::Stopping);
            drop(output);
            assert_eq!(worker.step(), crate::playback::worker::Step::Retired);
            let receipt = worker.finish_retirement();
            println!(
                "idle graph fail={fail} retirement_success={} owner={:?}",
                receipt.is_ok(),
                owner.status()
            );
            if fail {
                assert!(matches!(receipt, Err(Fault::Cleanup)));
                assert_eq!(owner.status(), Status::Terminal);
            } else {
                association
                    .take()
                    .unwrap()
                    .confirm(&seed.store, receipt.unwrap())
                    .unwrap();
                assert_eq!(owner.status(), Status::Idle);
            }
        }
    }

    #[test]
    fn cancellation_during_successful_open_or_wrap_keeps_known_cleanup_ownership() {
        for at in ["open", "wrap"] {
            let mut live = live();
            let revoke = unsafe { &*live.decoder.inner.api.graph().io.get() }
                .scope
                .as_ref()
                .unwrap()
                .grant
                .revoked
                .clone();
            ACQUISITION_HOOK.with(|slot| {
                *slot.borrow_mut() =
                    Some((at, Box::new(move || revoke.store(true, Ordering::Release))))
            });
            let opened = open(&mut live, core::Track::Microphone);
            dump(&live.decoder);
            assert_eq!(opened.fault, Some(Fault::Stale));
            assert!(opened.owned);
            live.decoder
                .inner
                .api
                .dispose(opened.handle.unwrap())
                .unwrap();
            SIM.with(|s| {
                assert_eq!(
                    s.borrow().events,
                    if at == "open" {
                        vec!["open", "file-close"]
                    } else {
                        vec!["open", "wrap", "ext-close", "file-close"]
                    }
                )
            });
            finish(live);
        }
    }
    #[test]
    fn ambiguous_second_lane_still_cleans_known_sibling_once_after_terminal() {
        let mut live = live();
        let first = open(&mut live, core::Track::Microphone).handle.unwrap();
        simulate(Sim {
            open_status: -1,
            open_ref: false,
            ..Sim::default()
        });
        assert_eq!(
            open(&mut live, core::Track::Call).fault,
            Some(Fault::Cleanup)
        );
        assert_eq!(live.owner.status(), Status::Terminal);
        live.decoder.inner.api.dispose(first).unwrap();
        dump(&live.decoder);
        let drops = live.decoder.inner.api.graph().drops.clone();
        drop(live.decoder);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        SIM.with(|s| assert_eq!(s.borrow().events, ["open", "ext-close", "file-close"]));
    }
    #[test]
    fn callback_unwind_is_caught_without_crossing_c_or_freeing_graph() {
        let mut live = live();
        let graph = live.decoder.inner.api.graph();
        // This private test-only context injection is caught INSIDE the C boundary.
        graph.contexts[0].panic_next.store(true, Ordering::Release);
        let (status, actual, data) = direct(&mut live, 0, 8);
        assert_ne!(status, 0);
        assert_eq!(actual, 0);
        assert_eq!(data, vec![0; 8]);
        assert_eq!(live.owner.status(), Status::Terminal);
        let drops = live.decoder.inner.api.graph().drops.clone();
        drop(live.decoder);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn worker_initializes_affinity_after_factory_move_before_first_exposure() {
        let seed = Seed::new();
        seed.add(0, &[Track::Microphone]);
        let owner = Arc::new(ProcessOwner::isolated());
        let mut fixture = owner.fixture().unwrap();
        let mut permit = fixture.decoder().unwrap();
        let binding = permit.take_binding().unwrap();
        let mut decoder = SavedDecoder::new(permit).unwrap();
        let control = decoder
            .admit_fixture(
                &seed.store,
                &seed.base,
                seed.grant(),
                binding,
                0,
                &[Track::Microphone],
            )
            .unwrap();
        assert!(decoder.inner.api.graph().owner.get().is_none());
        fixture.activate().unwrap();
        fixture.arm_for_test(1).unwrap();
        thread::spawn(move || {
            simulate(Sim::default());
            mock(&mut decoder);
            decoder.select(0, &[core::Track::Microphone]).unwrap();
            let ticket = decoder.ticket().clone();
            let token = decoder
                .inner
                .api
                .open(&ticket, 0, core::Track::Microphone, &|| true)
                .handle
                .unwrap();
            assert_eq!(
                decoder.inner.api.graph().owner.get(),
                Some(&thread::current().id())
            );
            decoder.inner.api.dispose(token).unwrap();
            drop(decoder);
            drop(control);
            fixture.finish().unwrap();
        })
        .join()
        .unwrap();
        assert_eq!(owner.status(), Status::Idle);
    }

    #[test]
    fn failed_part_selection_can_recover_only_by_explicit_valid_part_selection() {
        let seed = Seed::new();
        seed.add(0, &[Track::Microphone, Track::Call]);
        seed.add(1000, &[Track::Microphone]);
        let mut live = live_seed(seed);
        fs::write(
            live.seed.part(1).join(crate::audio_recording::MANIFEST),
            b"changed fictional manifest",
        )
        .unwrap();
        assert_eq!(
            live.decoder.select(1, &[core::Track::Microphone]),
            Err(Fault::Stale)
        );
        assert!(!unsafe { &*live.decoder.inner.api.graph().io.get() }.ready);
        live.decoder.select(0, &[core::Track::Microphone]).unwrap();
        let opened = open(&mut live, core::Track::Microphone);
        assert_eq!(opened.fault, None);
        live.decoder
            .inner
            .api
            .dispose(opened.handle.unwrap())
            .unwrap();
        finish(live);
    }

    #[test]
    fn invalid_selection_refuses_before_fd_reselection_or_sdk_acquisition() {
        let mut live = live();
        let ticket = live.decoder.ticket().clone();
        let before = {
            let io = unsafe { &*live.decoder.inner.api.graph().io.get() };
            (io.acquisitions, io.count(), io.root)
        };
        for selected in [
            vec![],
            vec![core::Track::Microphone, core::Track::Microphone],
            vec![
                core::Track::Microphone,
                core::Track::Call,
                core::Track::Microphone,
            ],
        ] {
            assert_eq!(
                live.decoder.begin(&ticket, 0, &selected, 0),
                Err(Fault::Invalid)
            );
            let io = unsafe { &*live.decoder.inner.api.graph().io.get() };
            assert_eq!((io.acquisitions, io.count(), io.root), before);
            assert!(io.ready);
            assert!(live
                .decoder
                .inner
                .api
                .entries
                .iter()
                .all(|e| e.stage == Stage::Empty));
            SIM.with(|s| assert!(s.borrow().events.is_empty()));
        }
        let (status, actual, data) = direct(&mut live, 0, 8);
        assert_eq!((status, actual), (0, 8));
        assert_eq!(&data, b"fictiona");
        finish(live);
    }

    #[test]
    fn invalid_actual_count_latches_refusal_despite_sdk_status_zero() {
        for invalid_actual in [1, 2] {
            let mut live = live();
            simulate(Sim {
                input: false,
                invalid_actual,
                ..Sim::default()
            });
            let opened = open(&mut live, core::Track::Microphone);
            dump(&live.decoder);
            assert_eq!(opened.fault, Some(Fault::Decoder));
            assert!(opened.owned);
            let graph = live.decoder.inner.api.graph();
            let context = &graph.contexts[0];
            assert_eq!(context.first_cause.load(Ordering::Acquire), DATA);
            assert_eq!(graph.input_fault.load(Ordering::Acquire), DATA);
            assert_eq!(context.returned.load(Ordering::Relaxed), 0);
            assert_eq!(
                live.decoder.inner.api.entries[0].status[0].unwrap().status,
                0
            );
            SIM.with(|slot| {
                let sim = slot.borrow();
                assert_eq!(sim.rejected_actual, 1);
                assert_eq!(sim.refused_reads, 1);
                assert_eq!(sim.reads, 0);
                assert_eq!(sim.events, ["open"]);
            });
            // Known status0 ownership remains eligible for ordinary cleanup.
            live.decoder
                .inner
                .api
                .dispose(opened.handle.unwrap())
                .unwrap();
            finish(live);
        }
    }

    #[test]
    fn invalid_parameters_cannot_mask_no_frame_or_foreign_callback_lifetime_failure() {
        for foreign in [false, true] {
            for mode in 0..5 {
                let mut live = live();
                let token = open(&mut live, core::Track::Microphone).handle.unwrap();
                live.decoder.inner.api.dispose(token).unwrap();
                let graph = live.decoder.inner.api.graph();
                assert_eq!(live.decoder.inner.api.entries[0].stage, Stage::Gone);
                let returned = graph.contexts[0].returned.load(Ordering::Relaxed);
                let reader_entries = graph.reader_entries.load(Ordering::Relaxed);
                let descriptors = unsafe { &*graph.io.get() }.count();
                let address = &*graph.contexts[0] as *const Context as usize;
                let invoke = move || {
                    let mut bytes = [9u8; 8];
                    let mut actual = 99u32;
                    let mut invalid = [0xA5A5A5A5u32; 2];
                    let count = if mode == 2 { READ_CAP as u32 + 1 } else { 8 };
                    let position = if mode == 1 { -1 } else { 0 };
                    let output = if mode == 3 {
                        ptr::null_mut()
                    } else {
                        bytes.as_mut_ptr().cast()
                    };
                    let count_pointer = match mode {
                        0 => ptr::null_mut(),
                        4 => unsafe { invalid.as_mut_ptr().cast::<u8>().add(1).cast::<u32>() },
                        _ => &mut actual,
                    };
                    let status = unsafe {
                        read_proc(
                            address as *mut c_void,
                            position,
                            count,
                            output,
                            count_pointer,
                        )
                    };
                    (status, actual, bytes, invalid)
                };
                if foreign {
                    graph.start(0, false).unwrap();
                }
                let (status, actual, bytes, invalid) = if foreign {
                    thread::spawn(invoke).join().unwrap()
                } else {
                    invoke()
                };
                assert_ne!(status, 0);
                assert_eq!(actual, if mode == 0 || mode == 4 { 99 } else { 0 });
                assert_eq!(bytes, [9; 8]);
                assert_eq!(invalid, [0xA5A5A5A5; 2]);
                assert_eq!(
                    graph.contexts[0].cause.load(Ordering::Acquire),
                    if foreign { THREAD } else { REENTRY }
                );
                assert_eq!(graph.contexts[0].returned.load(Ordering::Relaxed), returned);
                assert_eq!(graph.reader_entries.load(Ordering::Relaxed), reader_entries);
                assert!(graph.terminal.load(Ordering::Acquire));
                if foreign {
                    assert_eq!(graph.end(0, false), Err(Fault::Cleanup));
                }
                let drops = graph.drops.clone();
                let retained = live.decoder.inner.api.graph;
                assert_eq!(live.decoder.close(), Err(Fault::Cleanup));
                assert_eq!(live.owner.status(), Status::Terminal);
                drop(live.decoder);
                assert_eq!(drops.load(Ordering::Relaxed), 0);
                assert!(unsafe { &*(*retained).quarantine.get() }.is_some());
                let retained_io = unsafe { &*(*retained).io.get() };
                assert_eq!(retained_io.count(), descriptors);
                assert!(!retained_io.confirmed);
                SIM.with(|slot| {
                    assert_eq!(
                        slot.borrow().events,
                        ["open", "wrap", "ext-close", "file-close"]
                    )
                });
            }
        }
    }

    #[test]
    #[ignore = "separate exact-fixture/artifact/context native execution approval required"]
    fn native_descriptor_callback_roundtrip() {
        // Explicit opt-in only. No default personal path, URL fallback, encoder,
        // device/output/provider or original-PCM claim. Wrapper pins both inputs.
        let supplied = std::path::PathBuf::from(
            std::env::var_os("TALKQTE_PLAYBACK_DECODER_FIXTURES")
                .expect("reviewed synthetic fixture directory required"),
        );
        assert!(supplied.is_absolute());
        let seed = Seed::new();
        seed.add(0, &[Track::Microphone, Track::Call]);
        for (track, name, length) in [
            (Track::Microphone, "synthetic-0.aac", 5389),
            (Track::Call, "synthetic-1.aac", 3636),
        ] {
            let input = supplied.join(name);
            let metadata = fs::symlink_metadata(&input).unwrap();
            assert!(metadata.is_file());
            assert_eq!(metadata.len(), length);
            fs::copy(input, seed.part(0).join(track.file())).unwrap();
        }
        let owner = ProcessOwner::isolated();
        let mut fixture = owner.fixture().unwrap();
        let mut permit = fixture.decoder().unwrap();
        let binding = permit.take_binding().unwrap();
        let mut decoder = SavedDecoder::new(permit).unwrap();
        let control = decoder
            .admit_fixture(
                &seed.store,
                &seed.base,
                seed.grant(),
                binding,
                0,
                &[Track::Microphone, Track::Call],
            )
            .unwrap();
        fixture.activate().unwrap();
        fixture.arm_for_test(1).unwrap();
        let ticket = decoder.ticket().clone();
        for track in [core::Track::Microphone, core::Track::Call] {
            let result = decoder.begin(&ticket, 0, &[track], 0);
            dump(&decoder);
            assert_eq!(result, Ok(()));
            let mut reference = Vec::with_capacity(120000);
            let mut ended = false;
            for _ in 0..1024 {
                let mut block = [0f32; 512];
                let result = decoder.read(track, reference.len() as u64, &mut block);
                if result.is_err() {
                    dump(&decoder);
                }
                let Read::Frames { count, eof } = result.unwrap() else {
                    panic!("synchronous callback decoder returned Pending")
                };
                assert!(reference.len() + count <= 120000);
                reference.extend_from_slice(&block[..count]);
                if eof {
                    ended = true;
                    break;
                }
            }
            dump(&decoder);
            println!(
                "native track={track:?} decoded_frames={} ended={ended}",
                reference.len()
            );
            assert!(ended);
            assert!(reference.len() > 16017);
            for at in [17, 16017, reference.len() - 1] {
                let result = decoder.begin(&ticket, 0, &[track], at as u64);
                dump(&decoder);
                assert_eq!(result, Ok(()));
                let mut block = [0f32; 32];
                let result = decoder.read(track, at as u64, &mut block);
                dump(&decoder);
                let Read::Frames { count, .. } = result.unwrap() else {
                    panic!("Pending")
                };
                assert!(count > 0);
                assert_eq!(&block[..count], &reference[at..at + count]);
            }
            for at in [reference.len(), reference.len() + 1] {
                let result = decoder.begin(&ticket, 0, &[track], at as u64);
                dump(&decoder);
                println!("endpoint={at} result={result:?} reported/seek stages require raw ledger qualification");
                assert_eq!(result, Err(Fault::Mapping));
            }
        }
        let result = decoder.begin(
            &ticket,
            0,
            &[core::Track::Microphone, core::Track::Call],
            17,
        );
        dump(&decoder);
        assert_eq!(result, Ok(()));
        for track in [core::Track::Microphone, core::Track::Call] {
            let mut block = [0f32; 512];
            let result = decoder.read(track, 17, &mut block);
            dump(&decoder);
            assert_eq!(
                result,
                Ok(Read::Frames {
                    count: 512,
                    eof: false
                })
            );
        }
        let result = decoder.close();
        dump(&decoder);
        assert_eq!(result, Ok(()));
        let drops = decoder.inner.api.graph().drops.clone();
        drop(decoder);
        assert_eq!(drops.load(Ordering::Relaxed), 3);
        drop(control);
        fixture.finish().unwrap();
        assert_eq!(owner.status(), Status::Idle);
    }
}
