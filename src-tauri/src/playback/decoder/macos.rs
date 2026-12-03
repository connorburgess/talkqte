//! Read-only AudioToolbox binding. Constructing this adapter opens nothing.
use super::{Adapter, Api, Epoch, FileFormat, Open, Span, MAX_READ, RATE};
use crate::playback::owner::{DecoderPermit, Fence};
use crate::playback::{
    core::Track,
    source::{Decoder, Read, Ticket},
    Fault,
};
use std::{
    ffi::c_void,
    mem,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    ptr,
    thread::{self, ThreadId},
};

/// Trusted, injected fixture resolver only. Not a Store/catalog or an IPC path
/// capability. Implementations must resolve only the explicitly reviewed fixed
/// synthetic fixture set; no owner/session data or untrusted caller paths.
pub trait FixtureOpener: Send {
    fn resolve(&mut self, ticket: &Ticket, part: u32, track: Track) -> Result<PathBuf, Fault>;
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
    fn ExtAudioFileOpenURL(url: *const c_void, output: *mut *mut c_void) -> i32;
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
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        bytes: *const u8,
        len: isize,
        directory: u8,
    ) -> *const c_void;
    fn CFRelease(value: *const c_void);
}

struct Url(*const c_void);
impl Drop for Url {
    fn drop(&mut self) {
        // Local non-Send value, created and released in this synchronous call.
        unsafe { CFRelease(self.0) }
    }
}
#[derive(Clone, Copy)]
struct Handle {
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
    fn checked(self) -> Result<*mut c_void, Fault> {
        if self.owner != thread::current().id() || self.raw.is_null() {
            Err(Fault::Cleanup)
        } else {
            Ok(self.raw)
        }
    }
}
struct Native<O> {
    opener: O,
    last: Option<NativeStatus>,
    error: Option<NativeStatus>,
}
impl<O> Native<O> {
    fn status(&mut self, operation: &'static str, status: i32, bytes: u32) -> Result<(), Fault> {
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
        let status = unsafe {
            ExtAudioFileGetProperty(raw, property, &mut size, (&mut value as *mut T).cast())
        };
        self.status(operation, status, size)?;
        if !current() {
            return Err(Fault::Stale);
        }
        if size != expected {
            return Err(Fault::Mapping);
        }
        Ok(value)
    }
}
impl<O: FixtureOpener> Api for Native<O> {
    type Handle = Handle;
    fn open(
        &mut self,
        ticket: &Ticket,
        part: u32,
        track: Track,
        current: &dyn Fn() -> bool,
    ) -> Open<Handle> {
        let rejected = |fault| Open {
            handle: None,
            owned: false,
            fault: Some(fault),
        };
        if !current() {
            return rejected(Fault::Stale);
        }
        let path = match self.opener.resolve(ticket, part, track) {
            Ok(path) => path,
            Err(fault) => return rejected(fault),
        };
        if !current() {
            return rejected(Fault::Stale);
        }
        let bytes = path.as_os_str().as_bytes();
        let Ok(len) = isize::try_from(bytes.len()) else {
            return rejected(Fault::Invalid);
        };
        if !path.is_absolute() || bytes.is_empty() || bytes.len() > 4096 || bytes.contains(&0) {
            return rejected(Fault::Invalid);
        }
        // SAFETY: borrowed byte slice is live for this synchronous CF call.
        let url =
            unsafe { CFURLCreateFromFileSystemRepresentation(ptr::null(), bytes.as_ptr(), len, 0) };
        if url.is_null() {
            return rejected(Fault::Decoder);
        }
        let url = Url(url);
        if !current() {
            return rejected(Fault::Stale);
        }
        let mut raw = ptr::null_mut();
        // SAFETY: valid locally owned CFURL; output initialized null. This API
        // opens an existing file for READING. No create/write API is linked.
        let status = unsafe { ExtAudioFileOpenURL(url.0, &mut raw) };
        let fault = self.status("open", status, 0).err().or_else(|| {
            if current() {
                None
            } else {
                Some(Fault::Stale)
            }
        });
        let handle = (!raw.is_null()).then(|| Handle {
            raw,
            owner: thread::current().id(),
        });
        // The CFURL is released after open returns, including failure/cancel.
        // Error+nonnull is NOT assumed safe to dispose: adapter quarantines it.
        Open {
            handle,
            owned: status == 0,
            fault: fault.or_else(|| raw.is_null().then_some(Fault::Decoder)),
        }
    }
    fn configure(
        &mut self,
        handle: Handle,
        current: &dyn Fn() -> bool,
    ) -> Result<(FileFormat, u64), Fault> {
        let format: Format =
            self.get(handle, u32::from_be_bytes(*b"ffmt"), "file-format", current)?;
        let file: *mut c_void =
            self.get(handle, u32::from_be_bytes(*b"afil"), "borrow-file", current)?;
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
        let status = unsafe {
            AudioFileGetProperty(
                file,
                u32::from_be_bytes(*b"ffmt"),
                &mut size,
                (&mut container as *mut u32).cast(),
            )
        };
        self.status("container", status, size)?;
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
        let status = unsafe {
            ExtAudioFileSetProperty(
                raw,
                u32::from_be_bytes(*b"cfmt"),
                mem::size_of::<Format>() as u32,
                (&client as *const Format).cast(),
            )
        };
        self.status("set-client", status, mem::size_of::<Format>() as u32)?;
        if !current() {
            return Err(Fault::Stale);
        }
        let readback: Format = self.get(
            handle,
            u32::from_be_bytes(*b"cfmt"),
            "client-readback",
            current,
        )?;
        if readback != client {
            return Err(Fault::Decoder);
        }
        let length: i64 = self.get(handle, u32::from_be_bytes(*b"#frm"), "length", current)?;
        let length = u64::try_from(length).map_err(|_| Fault::Mapping)?;
        Ok((description, length))
    }
    fn seek(
        &mut self,
        handle: Handle,
        frame: i64,
        current: &dyn Fn() -> bool,
    ) -> Result<(), Fault> {
        let raw = handle.checked()?;
        if !current() {
            return Err(Fault::Stale);
        }
        // SAFETY: known owned worker handle, nonnegative checked caller frame.
        let status = unsafe { ExtAudioFileSeek(raw, frame) };
        self.status("seek", status, 0)?;
        if current() {
            Ok(())
        } else {
            Err(Fault::Stale)
        }
    }
    fn tell(&mut self, handle: Handle, current: &dyn Fn() -> bool) -> Result<i64, Fault> {
        let raw = handle.checked()?;
        if !current() {
            return Err(Fault::Stale);
        }
        let mut frame = -1;
        // SAFETY: output has exact SDK SInt64 layout and initialized storage.
        let status = unsafe { ExtAudioFileTell(raw, &mut frame) };
        self.status("tell", status, 8)?;
        if current() {
            Ok(frame)
        } else {
            Err(Fault::Stale)
        }
    }
    fn read(
        &mut self,
        handle: Handle,
        out: &mut [f32],
        current: &dyn Fn() -> bool,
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
        let status = unsafe { ExtAudioFileRead(raw, &mut frames, &mut buffers) };
        self.status("read", status, buffers.buffer[0].bytes)?;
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
    fn dispose(&mut self, handle: Handle) -> Result<(), Fault> {
        let raw = handle.checked()?;
        // SAFETY: adapter grants exactly one attempt for each known owned ref.
        // Nonzero status is ambiguous; the reference is never retried or used.
        let status = unsafe { ExtAudioFileDispose(raw) };
        self.status("dispose", status, 0)
            .map_err(|_| Fault::Cleanup)
    }
}

struct ManagedEpoch<G> {
    source: G,
    fence: Fence,
}
impl<G: Epoch> Epoch for ManagedEpoch<G> {
    fn current(&self) -> Option<u64> {
        self.fence.usable().then(|| self.source.current()).flatten()
    }
}
/// Production-intended Decoder implementation, still runtime-unwired. The
/// supplied opener is fixture-only; no default filesystem/catalog capability.
pub struct MacDecoder<O: FixtureOpener, G: Epoch> {
    inner: Adapter<Native<O>, ManagedEpoch<G>>,
    permit: DecoderPermit,
}
impl<O: FixtureOpener, G: Epoch> MacDecoder<O, G> {
    pub fn new(opener: O, epoch: G, permit: DecoderPermit) -> Result<Self, Fault> {
        permit.construction()?;
        let fence = permit.fence();
        Ok(Self {
            inner: Adapter::new(
                Native {
                    opener,
                    last: None,
                    error: None,
                },
                ManagedEpoch {
                    source: epoch,
                    fence,
                },
            ),
            permit,
        })
    }
    pub fn last_status(&self) -> Option<NativeStatus> {
        self.inner.api.last
    }
    pub fn first_error(&self) -> Option<NativeStatus> {
        self.inner.api.error
    }
    pub fn next_frame(&self, track: Track) -> Option<u64> {
        self.inner.next(track)
    }
    pub fn quarantined(&self) -> bool {
        self.inner.quarantined()
    }
}
impl<O: FixtureOpener, G: Epoch> Decoder for MacDecoder<O, G> {
    fn begin(
        &mut self,
        ticket: &Ticket,
        part: u32,
        tracks: &[Track],
        frame: u64,
    ) -> Result<(), Fault> {
        self.permit.started()?;
        self.inner.api.last = None;
        self.inner.api.error = None;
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
impl<O: FixtureOpener, G: Epoch> Drop for MacDecoder<O, G> {
    fn drop(&mut self) {
        if self.close().is_err() {
            self.permit.poison();
        }
    }
}
