//! Shared checked Ext operations; acquisition and callback ownership stay in their adapters.
use super::{FileFormat, Span, MAX_READ, RATE};
use crate::playback::Fault;
use std::{
    ffi::c_void,
    mem,
    thread::{self, ThreadId},
};

/// Brackets EVERY SDK call. Plain URL acquisition has no registered Store context.
pub(crate) struct Frame<'a> {
    pub(crate) enter: &'a dyn Fn() -> Result<(), Fault>,
    pub(crate) leave: &'a dyn Fn() -> Result<(), Fault>,
}
impl Frame<'_> {
    pub(crate) fn plain() -> Self {
        Self {
            enter: &|| Ok(()),
            leave: &|| Ok(()),
        }
    }
    pub(crate) fn call<T>(
        &self,
        call: impl FnOnce() -> T,
    ) -> Result<(T, Result<(), Fault>), Fault> {
        (self.enter)()?;
        let value = call();
        let completion = (self.leave)();
        Ok((value, completion))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeStatus {
    pub operation: &'static str,
    pub status: i32,
    pub bytes: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Format {
    rate: f64,
    id: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
impl Format {
    fn client() -> Self {
        Self {
            rate: f64::from(RATE),
            id: u32::from_be_bytes(*b"lpcm"),
            flags: 1 | 8 | if cfg!(target_endian = "big") { 2 } else { 0 },
            bytes_per_packet: 4,
            frames_per_packet: 1,
            bytes_per_frame: 4,
            channels: 1,
            bits: 32,
            reserved: 0,
        }
    }
}
#[repr(C)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *mut c_void,
}
#[repr(C)]
struct Buffers {
    count: u32,
    buffer: [Buffer; 1],
}
const _: () = {
    assert!(mem::size_of::<Format>() == 40 && mem::align_of::<Format>() == 8);
    assert!(mem::size_of::<Buffer>() == 16 && mem::align_of::<Buffer>() == 8);
    assert!(mem::size_of::<Buffers>() == 24 && mem::offset_of!(Buffers, buffer) == 8);
    assert!(mem::size_of::<isize>() == 8);
};

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn ExtAudioFileGetProperty(
        file: *mut c_void,
        property: u32,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn ExtAudioFileSetProperty(
        file: *mut c_void,
        property: u32,
        size: u32,
        data: *const c_void,
    ) -> i32;
    fn ExtAudioFileSeek(file: *mut c_void, frame: i64) -> i32;
    fn ExtAudioFileTell(file: *mut c_void, frame: *mut i64) -> i32;
    fn ExtAudioFileRead(file: *mut c_void, frames: *mut u32, data: *mut Buffers) -> i32;
    fn ExtAudioFileDispose(file: *mut c_void) -> i32;
    fn AudioFileGetProperty(
        file: *mut c_void,
        property: u32,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}
#[derive(Clone, Copy)]
pub(crate) struct Handle {
    raw: *mut c_void,
    owner: ThreadId,
}
// SAFETY: only opaque address bits move. No native object is used or freed on another thread:
// every native handle operation checks owner, Adapter checks affinity too, and
// Handle has NO destructor. Wrong-thread or ambiguous destruction deliberately
// leaks native allocations (bounded per instance, not process-wide) rather than
// invoking native code. There is no recovery registry. No Sync implementation.
unsafe impl Send for Handle {}
impl Handle {
    /// SAFETY: nonnull raw came from SDK acquisition on this thread. The caller
    /// MUST separately enforce status-zero ownership before ANY Io operation;
    /// error+nonnull is opaque quarantine only. Never a borrowed property.
    pub(crate) unsafe fn from_returned_raw(raw: *mut c_void) -> Self {
        Self {
            raw,
            owner: thread::current().id(),
        }
    }
    fn checked(self) -> Result<*mut c_void, Fault> {
        if self.owner != thread::current().id() || self.raw.is_null() {
            Err(Fault::Cleanup)
        } else {
            Ok(self.raw)
        }
    }
}
pub(crate) struct Io {
    pub(crate) last: Option<NativeStatus>,
    pub(crate) error: Option<NativeStatus>,
    pub(crate) reported_extent: Option<u64>,
    pub(crate) seek_calls: Option<u64>,
    pub(crate) last_tell: Option<(i32, i64)>,
    pub(crate) dispose_fn: unsafe extern "C" fn(*mut c_void) -> i32,
}
impl Io {
    pub(crate) fn new() -> Self {
        Self {
            last: None,
            error: None,
            dispose_fn: ExtAudioFileDispose,
            reported_extent: None,
            seek_calls: Some(0),
            last_tell: None,
        }
    }
    pub(crate) fn status(
        &mut self,
        operation: &'static str,
        status: i32,
        bytes: u32,
    ) -> Result<(), Fault> {
        let record = NativeStatus {
            operation,
            status,
            bytes,
        };
        self.last = Some(record);
        if status != 0 {
            self.error.get_or_insert(record);
            Err(Fault::Decoder)
        } else {
            Ok(())
        }
    }
    fn get<T: Copy + Default>(
        &mut self,
        handle: Handle,
        property: u32,
        operation: &'static str,
        current: &dyn Fn() -> bool,
        calls: &Frame<'_>,
    ) -> Result<T, Fault> {
        let raw = handle.checked()?;
        if !current() {
            return Err(Fault::Stale);
        }
        let mut value = T::default();
        let expected = u32::try_from(mem::size_of::<T>()).map_err(|_| Fault::Invalid)?;
        let mut size = expected;
        // SAFETY: owned worker handle, correctly sized initialized T; property
        // selects the matching SDK type at each private call site below.
        let (status, completion) = calls.call(|| unsafe {
            ExtAudioFileGetProperty(raw, property, &mut size, (&mut value as *mut T).cast())
        })?;
        let recorded = self.status(operation, status, size);
        completion?;
        recorded?;
        if !current() {
            return Err(Fault::Stale);
        }
        if size != expected {
            return Err(Fault::Mapping);
        }
        Ok(value)
    }
    pub(crate) fn configure(
        &mut self,
        handle: Handle,
        current: &dyn Fn() -> bool,
        calls: &Frame<'_>,
    ) -> Result<(FileFormat, u64), Fault> {
        let format: Format = self.get(
            handle,
            u32::from_be_bytes(*b"ffmt"),
            "file-format",
            current,
            calls,
        )?;
        let file: *mut c_void = self.get(
            handle,
            u32::from_be_bytes(*b"afil"),
            "borrow-file",
            current,
            calls,
        )?;
        if file.is_null() {
            return Err(Fault::Decoder);
        }
        let mut container = 0u32;
        let mut size = 4u32;
        if !current() {
            return Err(Fault::Stale);
        }
        // SAFETY: AudioFileID is borrowed from the live owned ExtAudioFile.
        // It is never closed separately and does not escape this method.
        let (status, completion) = calls.call(|| unsafe {
            AudioFileGetProperty(
                file,
                u32::from_be_bytes(*b"ffmt"),
                &mut size,
                (&mut container as *mut u32).cast(),
            )
        })?;
        let recorded = self.status("container", status, size);
        completion?;
        recorded?;
        if !current() {
            return Err(Fault::Stale);
        }
        if size != 4 {
            return Err(Fault::Mapping);
        }
        let description = FileFormat {
            rate: format.rate,
            format: format.id,
            flags: format.flags,
            frames_per_packet: format.frames_per_packet,
            channels: format.channels,
            container,
        };
        // Reject another rate/container/profile BEFORE configuring the client;
        // this decoder must not silently become a sample-rate converter.
        if !description.supported() {
            return Err(Fault::Decoder);
        }
        let client = Format::client();
        let raw = handle.checked()?;
        if !current() {
            return Err(Fault::Stale);
        }
        // SAFETY: repr(C) ASBD, exact SDK byte size, same live worker handle.
        let (status, completion) = calls.call(|| unsafe {
            ExtAudioFileSetProperty(
                raw,
                u32::from_be_bytes(*b"cfmt"),
                mem::size_of::<Format>() as u32,
                (&client as *const Format).cast(),
            )
        })?;
        let recorded = self.status("set-client", status, mem::size_of::<Format>() as u32);
        completion?;
        recorded?;
        if !current() {
            return Err(Fault::Stale);
        }
        let readback: Format = self.get(
            handle,
            u32::from_be_bytes(*b"cfmt"),
            "client-readback",
            current,
            calls,
        )?;
        if readback != client {
            return Err(Fault::Decoder);
        }
        let length: i64 = self.get(
            handle,
            u32::from_be_bytes(*b"#frm"),
            "length",
            current,
            calls,
        )?;
        let length = u64::try_from(length).map_err(|_| Fault::Mapping)?;
        self.reported_extent = Some(length);
        Ok((description, length))
    }
    pub(crate) fn seek(
        &mut self,
        handle: Handle,
        frame: i64,
        current: &dyn Fn() -> bool,
        calls: &Frame<'_>,
    ) -> Result<(), Fault> {
        let raw = handle.checked()?;
        if !current() {
            return Err(Fault::Stale);
        }
        // SAFETY: known owned worker handle, nonnegative checked caller frame.
        let (status, completion) = calls.call(|| unsafe { ExtAudioFileSeek(raw, frame) })?;
        self.seek_calls = self.seek_calls.and_then(|n| n.checked_add(1));
        let recorded = self.status("seek", status, 0);
        completion?;
        recorded?;
        if current() {
            Ok(())
        } else {
            Err(Fault::Stale)
        }
    }
    pub(crate) fn tell(
        &mut self,
        handle: Handle,
        current: &dyn Fn() -> bool,
        calls: &Frame<'_>,
    ) -> Result<i64, Fault> {
        let raw = handle.checked()?;
        if !current() {
            return Err(Fault::Stale);
        }
        let mut frame = -1;
        // SAFETY: output has exact SDK SInt64 layout and initialized storage.
        let (status, completion) = calls.call(|| unsafe { ExtAudioFileTell(raw, &mut frame) })?;
        self.last_tell = Some((status, frame));
        let recorded = self.status("tell", status, 8);
        completion?;
        recorded?;
        if current() {
            Ok(frame)
        } else {
            Err(Fault::Stale)
        }
    }
    pub(crate) fn read(
        &mut self,
        handle: Handle,
        out: &mut [f32],
        current: &dyn Fn() -> bool,
        calls: &Frame<'_>,
    ) -> Result<Span, Fault> {
        let raw = handle.checked()?;
        if out.is_empty() || out.len() > MAX_READ {
            return Err(Fault::Invalid);
        }
        let bytes = u32::try_from(
            out.len()
                .checked_mul(mem::size_of::<f32>())
                .ok_or(Fault::Invalid)?,
        )
        .map_err(|_| Fault::Invalid)?;
        if !current() {
            return Err(Fault::Stale);
        }
        let data = out.as_mut_ptr().cast();
        let mut buffers = Buffers {
            count: 1,
            buffer: [Buffer {
                channels: 1,
                bytes,
                data,
            }],
        };
        let mut frames = out.len() as u32;
        // SAFETY: aligned exclusive float storage, capacity declared in both
        // frames/bytes, one repr(C) AudioBufferList entry, synchronous read.
        let (status, completion) =
            calls.call(|| unsafe { ExtAudioFileRead(raw, &mut frames, &mut buffers) })?;
        let recorded = self.status("read", status, buffers.buffer[0].bytes);
        completion?;
        recorded?;
        if !current() {
            return Err(Fault::Stale);
        }
        Ok(Span {
            count: frames as usize,
            bytes: buffers.buffer[0].bytes as usize,
            one_buffer_one_channel: buffers.count == 1 && buffers.buffer[0].channels == 1,
            same_pointer: buffers.buffer[0].data == data,
        })
    }
    pub(crate) fn dispose(&mut self, handle: Handle, calls: &Frame<'_>) -> Result<(), Fault> {
        let raw = handle.checked()?;
        // SAFETY: adapter grants exactly one attempt for each known owned ref.
        // Nonzero status is ambiguous; the reference is never retried or used.
        let (status, completion) = calls.call(|| unsafe { (self.dispose_fn)(raw) })?;
        let recorded = self
            .status("dispose", status, 0)
            .map_err(|_| Fault::Cleanup);
        completion?;
        recorded
    }
}
