//! Read-only AudioToolbox binding. Constructing this adapter opens nothing.
use super::{Adapter, Api, Epoch, FileFormat, Open, Span};
use crate::playback::owner::{DecoderPermit, Fence, OperationEpoch};
use crate::playback::{
    core::Track,
    source::{Decoder, Read, Ticket},
    Fault,
};
use std::{ffi::c_void, os::unix::ffi::OsStrExt, path::PathBuf, ptr};

/// Trusted, injected fixture resolver only. Not a Store/catalog or an IPC path
/// capability. Implementations must resolve only the explicitly reviewed fixed
/// synthetic fixture set; no owner/session data or untrusted caller paths.
pub trait FixtureOpener: Send {
    fn resolve(&mut self, ticket: &Ticket, part: u32, track: Track) -> Result<PathBuf, Fault>;
}
pub use super::macos_ffi::NativeStatus;
use super::macos_ffi::{Frame, Handle, Io};
#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn ExtAudioFileOpenURL(url: *const c_void, output: *mut *mut c_void) -> i32;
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
struct Native<O> {
    opener: O,
    io: Io,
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
        let fault = self.io.status("open", status, 0).err().or_else(|| {
            if current() {
                None
            } else {
                Some(Fault::Stale)
            }
        });
        let handle = (!raw.is_null()).then(|| {
            // Acquisition accounting remains in Adapter; error+nonnull is never used/disposed.
            unsafe { Handle::from_returned_raw(raw) }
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
        h: Handle,
        current: &dyn Fn() -> bool,
    ) -> Result<(FileFormat, u64), Fault> {
        self.io.configure(h, current, &Frame::plain())
    }
    fn seek(&mut self, h: Handle, frame: i64, current: &dyn Fn() -> bool) -> Result<(), Fault> {
        self.io.seek(h, frame, current, &Frame::plain())
    }
    fn tell(&mut self, h: Handle, current: &dyn Fn() -> bool) -> Result<i64, Fault> {
        self.io.tell(h, current, &Frame::plain())
    }
    fn read(
        &mut self,
        h: Handle,
        out: &mut [f32],
        current: &dyn Fn() -> bool,
    ) -> Result<Span, Fault> {
        self.io.read(h, out, current, &Frame::plain())
    }
    fn dispose(&mut self, h: Handle) -> Result<(), Fault> {
        self.io.dispose(h, &Frame::plain())
    }
}

struct ManagedEpoch {
    source: OperationEpoch,
    fence: Fence,
}
impl Epoch for ManagedEpoch {
    fn current(&self) -> Option<u64> {
        self.fence.usable().then(|| self.source.current()).flatten()
    }
}
/// Production-intended Decoder implementation, still runtime-unwired. The
/// supplied opener is fixture-only; no default filesystem/catalog capability.
pub struct MacDecoder<O: FixtureOpener> {
    inner: Adapter<Native<O>, ManagedEpoch>,
    permit: DecoderPermit,
}
impl<O: FixtureOpener> MacDecoder<O> {
    pub fn new(opener: O, permit: DecoderPermit) -> Result<Self, Fault> {
        permit.construction()?;
        let fence = permit.fence();
        let epoch = permit.operation_epoch();
        Ok(Self {
            inner: Adapter::new(
                Native {
                    opener,
                    io: Io::new(),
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
        self.inner.api.io.last
    }
    pub fn first_error(&self) -> Option<NativeStatus> {
        self.inner.api.io.error
    }
    pub fn next_frame(&self, track: Track) -> Option<u64> {
        self.inner.next(track)
    }
    pub fn quarantined(&self) -> bool {
        self.inner.quarantined()
    }
}
impl<O: FixtureOpener> Decoder for MacDecoder<O> {
    fn begin(
        &mut self,
        ticket: &Ticket,
        part: u32,
        tracks: &[Track],
        frame: u64,
    ) -> Result<(), Fault> {
        self.permit.started()?;
        self.inner.api.io.last = None;
        self.inner.api.io.error = None;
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
impl<O: FixtureOpener> Drop for MacDecoder<O> {
    fn drop(&mut self) {
        if self.close().is_err() {
            self.permit.poison();
        }
    }
}
