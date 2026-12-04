//! D1: private macOS library-test reader mechanism. Not a production root opener,
//! codec callback, deletion reservation, or immutable-content guarantee.
use super::{commit_audio_binding, BoundAssociation, Observation, PreparedGrant, PreparedPart};
use crate::{
    audio_recording::{Track, MANIFEST},
    meeting_history::{Error, Store, AUDIO},
    playback::owner::{BindingPermit, DecoderPermit, RetirementReceipt},
};
use std::{
    ffi::CString,
    io,
    os::{fd::RawFd, unix::ffi::OsStrExt},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const FD_SLOTS: usize = 5;
const MAX_TRANSFER: usize = 64 * 1024;
const MAX_TRACK_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadError {
    Bounds,
    Stale,
    Missing,
    Io,
    Cleanup,
}
struct Entry {
    raw: RawFd,
    attempted: bool,
}
struct TrackHandle {
    track: Track,
    slot: usize,
    observation: Observation,
}
// Fault hooks belong only to this already test-only private boundary. They do
// not replace Store discovery, descriptor authority, or the transport algorithm.
#[derive(Default)]
struct Hooks {
    after_read: Option<Box<dyn FnOnce() + Send>>,
    close: Option<Box<dyn FnMut(RawFd) -> io::Result<()> + Send>>,
}
/// Metadata/control identity only; never holds a readable descriptor itself.
struct Control(Arc<BoundAssociation>);
/// One immutable accepted operation for later IO. No descriptor, public numeric
/// constructor, clock mutation or latest-revision adoption on an old read.
struct Operation {
    revision: u64,
    scope: Arc<BoundAssociation>,
}
/// Created on the actual worker before SDK exposure, never from numeric input.
struct CallbackAccess {
    operation: Operation,
    epoch: crate::playback::owner::OperationEpoch,
    owner: std::thread::ThreadId,
}
#[derive(Clone, Copy)]
enum ReadAccess<'a> {
    Worker(&'a Operation),
    Callback(&'a CallbackAccess),
}
impl ReadAccess<'_> {
    fn check(&self, bundle: &DescriptorPreparation) -> Result<(), ReadError> {
        match self {
            Self::Worker(operation) => bundle.check_operation(operation),
            Self::Callback(access) => {
                if access.owner != std::thread::current().id()
                    || access.epoch.current() != Some(access.operation.revision)
                {
                    return Err(ReadError::Stale);
                }
                bundle.check_identity(&access.operation)
            }
        }
    }
}
impl Control {
    fn confirm(self, store: &Store, receipt: RetirementReceipt) -> Result<(), Error> {
        let association = Arc::try_unwrap(self.0).map_err(|_| Error::Revision)?;
        association.confirm(store, receipt)
    }
}
/// The unique permit and every acquired descriptor live in this one bundle.
/// Creation/Drop/explicit cleanup are OUTSIDE Store guards. No automatic close.
struct DescriptorPreparation {
    permit: DecoderPermit,
    scope: Option<Arc<BoundAssociation>>,
    ticket: Option<crate::playback::source::Ticket>,
    id: String,
    entries: [Option<Entry>; FD_SLOTS],
    root: Option<usize>,
    tracks: [Option<TrackHandle>; 2],
    peak: usize,
    acquisitions: usize,
    uncertain: bool,
    in_admission: bool,
    confirmed: bool,
    ready: bool,
    hooks: Hooks,
}
impl DescriptorPreparation {
    fn new(permit: DecoderPermit) -> Self {
        Self {
            permit,
            scope: None,
            ticket: None,
            id: String::new(),
            entries: std::array::from_fn(|_| None),
            root: None,
            tracks: [None, None],
            peak: 0,
            acquisitions: 0,
            uncertain: false,
            in_admission: false,
            confirmed: false,
            ready: false,
            hooks: Hooks::default(),
        }
    }
    /// The private test fixture supplies its exclusively owned parent anchor.
    /// Production application-root establishment is deliberately not present.
    fn admit_fixture(
        &mut self,
        store: &Store,
        parent: &Path,
        grant: PreparedGrant,
        binding: BindingPermit,
        ordinal: u32,
        selected: &[Track],
    ) -> Result<Control, Error> {
        if self.scope.is_some() || self.uncertain || self.confirmed {
            return Err(Error::Revision);
        }
        self.in_admission = true;
        let result = store.bind_audio_descriptors(self, parent, grant, binding, ordinal, selected);
        // All Store/registration guards have returned before locking the owner
        // or allowing outer explicit cleanup. Success does no post-CAS work.
        self.in_admission = false;
        if result.is_err() && self.uncertain {
            self.permit.poison();
        }
        result
    }
    fn count(&self) -> usize {
        self.entries.iter().flatten().count()
    }
    fn raw(&self, slot: usize) -> Result<RawFd, ReadError> {
        self.entries
            .get(slot)
            .and_then(Option::as_ref)
            .filter(|entry| !entry.attempted)
            .map(|entry| entry.raw)
            .ok_or(ReadError::Cleanup)
    }
    fn acquire(
        &mut self,
        parent: Option<usize>,
        name: &Path,
        directory: bool,
    ) -> Result<usize, ReadError> {
        if self.uncertain || self.confirmed {
            return Err(ReadError::Cleanup);
        }
        let slot = self
            .entries
            .iter()
            .position(Option::is_none)
            .ok_or(ReadError::Cleanup)?;
        let next_acquisition = self.acquisitions.checked_add(1).ok_or(ReadError::Bounds)?;
        let bytes = name.as_os_str().as_bytes();
        if parent.is_some()
            && (bytes.is_empty() || bytes == b"." || bytes == b".." || bytes.contains(&b'/'))
        {
            return Err(ReadError::Bounds);
        }
        let name = CString::new(bytes).map_err(|_| ReadError::Bounds)?;
        let flags = libc::O_RDONLY
            | libc::O_CLOEXEC
            | libc::O_NOFOLLOW
            | libc::O_NONBLOCK
            | if directory { libc::O_DIRECTORY } else { 0 };
        // SAFETY: owned CString and valid openat parent, no variadic mode is
        // needed without O_CREAT. A returned fd is recorded BEFORE validation.
        let raw = unsafe {
            match parent {
                Some(parent) => libc::openat(self.raw(parent)?, name.as_ptr(), flags),
                None => libc::open(name.as_ptr(), flags),
            }
        };
        if raw < 0 {
            return Err(ReadError::Io);
        }
        self.entries[slot] = Some(Entry {
            raw,
            attempted: false,
        });
        self.acquisitions = next_acquisition;
        self.peak = self.peak.max(self.count());
        let metadata = stat(raw)?;
        let expected = if directory {
            libc::S_IFDIR
        } else {
            libc::S_IFREG
        };
        if metadata.st_mode & libc::S_IFMT != expected {
            return Err(ReadError::Io);
        }
        Ok(slot)
    }
    fn close_slot(&mut self, slot: usize) -> Result<(), ReadError> {
        let Some(entry) = self.entries.get_mut(slot).and_then(Option::as_mut) else {
            return Ok(());
        };
        if entry.attempted {
            return Err(ReadError::Cleanup); // never retry an ambiguous numeric fd
        }
        entry.attempted = true;
        let raw = entry.raw;
        let result = match self.hooks.close.as_mut() {
            Some(close) => close(raw),
            None => close_fd(raw),
        };
        if result.is_err() {
            self.uncertain = true;
            if !self.in_admission {
                self.permit.poison(); // before another adapter/close call
            }
            return Err(ReadError::Cleanup);
        }
        self.entries[slot] = None;
        Ok(())
    }
    fn open_part(&mut self, part: &PreparedPart, selected: &[Track]) -> Result<(), ReadError> {
        if selected.is_empty()
            || selected.len() > 2
            || selected
                .iter()
                .enumerate()
                .any(|(i, track)| selected[..i].contains(track))
            || selected
                .iter()
                .any(|track| !part.lanes.iter().any(|lane| lane.track == *track))
        {
            return Err(ReadError::Missing);
        }
        let root = self.root.ok_or(ReadError::Cleanup)?;
        let meeting = self.acquire(Some(root), Path::new(&self.id.clone()), true)?;
        let audio = self.acquire(Some(meeting), Path::new(AUDIO), true)?;
        self.close_slot(meeting)?;
        let physical = part.physical.to_string();
        let folder = self.acquire(Some(audio), Path::new(&physical), true)?;
        self.close_slot(audio)?;
        let manifest = self.acquire(Some(folder), Path::new(MANIFEST), false)?;
        check_observation(self.raw(manifest)?, &part.manifest)?;
        self.close_slot(manifest)?;
        for (at, track) in selected.iter().enumerate() {
            let lane = part
                .lanes
                .iter()
                .find(|lane| lane.track == *track)
                .ok_or(ReadError::Missing)?;
            if lane.observation.bytes > MAX_TRACK_BYTES {
                return Err(ReadError::Bounds);
            }
            let slot = self.acquire(Some(folder), Path::new(track.file()), false)?;
            check_observation(self.raw(slot)?, &lane.observation)?;
            self.tracks[at] = Some(TrackHandle {
                track: *track,
                slot,
                observation: lane.observation.clone(),
            });
        }
        self.close_slot(folder)?;
        Ok(())
    }
    fn operation(&mut self) -> Result<Operation, ReadError> {
        if self.uncertain || self.confirmed || !self.ready {
            return Err(ReadError::Cleanup);
        }
        self.permit.check().map_err(permission_error)?;
        let operation = self
            .permit
            .operation_epoch()
            .current()
            .ok_or(ReadError::Stale)?;
        self.permit.started().map_err(permission_error)?;
        let operation = Operation {
            revision: operation,
            scope: self.scope.as_ref().ok_or(ReadError::Stale)?.clone(),
        };
        self.check_operation(&operation)?;
        Ok(operation)
    }
    fn check_operation(&self, operation: &Operation) -> Result<(), ReadError> {
        let scope = self.scope.as_ref().ok_or(ReadError::Stale)?;
        if operation.revision == 0 || !Arc::ptr_eq(scope, &operation.scope) {
            return Err(ReadError::Stale);
        }
        self.permit.check().map_err(permission_error)?;
        self.check_identity(operation)
    }
    fn check_identity(&self, operation: &Operation) -> Result<(), ReadError> {
        let scope = self.scope.as_ref().ok_or(ReadError::Stale)?;
        if operation.revision == 0
            || !Arc::ptr_eq(scope, &operation.scope)
            || self.permit.operation_epoch().current() != Some(operation.revision)
            || !self.permit.descriptors_bound_to(&scope.witness)
            || !scope.grant.current()
        {
            return Err(ReadError::Stale);
        }
        Ok(())
    }
    fn callback_access(&mut self) -> Result<CallbackAccess, ReadError> {
        // Arbitrary D1 test hooks must never be invoked from a native callback.
        if self.hooks.after_read.is_some() {
            return Err(ReadError::Cleanup);
        }
        // A failed part walk may leave ready=false. Capture authority for an
        // explicit new selection, never permission to read those partial FDs.
        if self.uncertain || self.confirmed {
            return Err(ReadError::Cleanup);
        }
        self.permit.check().map_err(permission_error)?;
        let revision = self
            .permit
            .operation_epoch()
            .current()
            .ok_or(ReadError::Stale)?;
        self.permit.started().map_err(permission_error)?;
        let operation = Operation {
            revision,
            scope: self.scope.as_ref().ok_or(ReadError::Stale)?.clone(),
        };
        self.check_operation(&operation)?;
        Ok(CallbackAccess {
            operation,
            epoch: self.permit.operation_epoch(),
            owner: std::thread::current().id(),
        })
    }
    fn track(&self, track: Track) -> Result<&TrackHandle, ReadError> {
        self.tracks
            .iter()
            .flatten()
            .find(|handle| handle.track == track)
            .ok_or(ReadError::Missing)
    }
    fn extent(&self, operation: &Operation, track: Track) -> Result<u64, ReadError> {
        if !self.ready {
            return Err(ReadError::Stale);
        }
        self.check_operation(operation)?;
        let length = self.track(track)?.observation.bytes;
        self.check_operation(operation)?;
        Ok(length) // captured checked size, not a fresh pathname lookup
    }
    fn validate_position(
        &self,
        operation: &Operation,
        track: Track,
        position: u64,
    ) -> Result<(), ReadError> {
        if position > i64::MAX as u64 || position > self.extent(operation, track)? {
            return Err(ReadError::Bounds);
        }
        Ok(()) // byte-coordinate validation only, never a decoded EOF claim
    }
    fn read_at(
        &mut self,
        operation: &Operation,
        track: Track,
        position: u64,
        output: &mut [u8],
    ) -> Result<usize, ReadError> {
        self.read_with(ReadAccess::Worker(operation), track, position, output)
    }
    fn read_with(
        &mut self,
        access: ReadAccess<'_>,
        track: Track,
        position: u64,
        output: &mut [u8],
    ) -> Result<usize, ReadError> {
        if output.len() > MAX_TRANSFER || position > i64::MAX as u64 {
            return Err(ReadError::Bounds);
        }
        output.fill(0);
        if !self.ready {
            return Err(ReadError::Stale);
        }
        access.check(self)?;
        let handle = self.track(track)?;
        let length = handle.observation.bytes;
        if position > length {
            return Err(ReadError::Bounds);
        }
        let raw = self.raw(handle.slot)?;
        check_observation(raw, &handle.observation)?;
        let count = output
            .len()
            .min(usize::try_from(length - position).map_err(|_| ReadError::Bounds)?);
        let read = if count == 0 {
            Ok(0)
        } else {
            // SAFETY: one owned live regular fd, checked nonnegative off_t,
            // valid caller capacity <=64KiB; no shared cursor, retry or allocation.
            let result = unsafe {
                libc::pread(
                    raw,
                    output.as_mut_ptr().cast(),
                    count,
                    position as libc::off_t,
                )
            };
            if result < 0 {
                Err(ReadError::Io)
            } else {
                usize::try_from(result).map_err(|_| ReadError::Io)
            }
        };
        if matches!(access, ReadAccess::Worker(_)) {
            if let Some(after_read) = self.hooks.after_read.take() {
                after_read();
            }
        } // Arbitrary test hooks are never called from a C input callback.
          // Check the SAME operation/identity after the call even on IO failure.
        let observation = check_observation(raw, &self.track(track)?.observation);
        let current = access.check(self);
        if let Err(error) = current.and(observation) {
            output.fill(0);
            return Err(error);
        }
        let read = match read {
            Ok(read) if read <= count && (read != 0 || count == 0) => read,
            _ => {
                output.fill(0);
                return Err(ReadError::Io);
            }
        };
        Ok(read)
    }
    fn select_part(
        &mut self,
        operation: &Operation,
        ordinal: u32,
        selected: &[Track],
    ) -> Result<(), ReadError> {
        self.check_operation(operation)?;
        let scope = self.scope.as_ref().ok_or(ReadError::Stale)?.clone();
        let part = scope
            .grant
            .parts
            .iter()
            .find(|part| part.ordinal == ordinal)
            .ok_or(ReadError::Missing)?;
        self.ready = false;
        self.tracks = [None, None];
        // Also retire known temporaries from a failed prior walk, not just
        // complete track slots. Keep only the admitted root between parts.
        let root = self.root.ok_or(ReadError::Cleanup)?;
        for slot in 0..FD_SLOTS {
            if slot != root {
                self.close_slot(slot)?;
            }
        }
        self.check_operation(operation)?;
        self.open_part(part, selected)?;
        self.check_operation(operation)?;
        self.ready = true;
        Ok(())
    }
    fn close(&mut self) -> Result<(), ReadError> {
        self.permit.cleanup_thread().map_err(|_| {
            self.uncertain = true;
            self.permit.poison();
            ReadError::Cleanup
        })?;
        // All known siblings still get ONE attempt after terminal publication.
        let mut failed = self.uncertain;
        for slot in 0..FD_SLOTS {
            if self.close_slot(slot).is_err() {
                failed = true;
            }
        }
        if failed || self.count() != 0 {
            self.permit.poison();
            return Err(ReadError::Cleanup);
        }
        self.ready = false;
        self.tracks = [None, None];
        self.root = None;
        self.permit.confirm_closed();
        self.confirmed = true;
        Ok(())
    }
}
impl Drop for DescriptorPreparation {
    fn drop(&mut self) {
        if !self.confirmed || self.count() != 0 || self.uncertain {
            // Raw fd values may disappear; uncertain OS resources are deliberately
            // leaked, never recycled/retried. Bound <=5 PER graph, not a registry.
            self.permit.poison();
        }
        // permit drops only AFTER this terminal decision; no implicit fd Drop.
    }
}

impl Store {
    fn bind_audio_descriptors(
        &self,
        bundle: &mut DescriptorPreparation,
        parent: &Path,
        grant: PreparedGrant,
        mut binding: BindingPermit,
        ordinal: u32,
        selected: &[Track],
    ) -> Result<Control, Error> {
        let admission = self.audio_admission(&grant)?;
        let id = admission
            ._registration
            .as_ref()
            .ok_or(Error::Revision)?
            .0
            .clone();
        let root = self.root.as_ref().ok_or(Error::Off)?;
        if root.parent() != Some(parent) {
            return Err(Error::Revision);
        }
        let name = root.file_name().ok_or(Error::Revision)?;
        let witness = binding.take_witness().map_err(|_| Error::Unreadable)?;
        let association = Arc::new(BoundAssociation { grant, witness });
        let control = Control(association.clone());
        bundle
            .permit
            .prepare_descriptors(&association.witness)
            .map_err(|_| Error::Revision)?;
        bundle.scope = Some(association.clone());
        bundle.id = id;
        // SAME A projection, fully prepared before the sole Bound CAS.
        bundle.ticket =
            Some(super::catalog_adapter::project(&association.grant).map_err(|_| Error::Revision)?);
        let prepare = (|| -> Result<(), ReadError> {
            let anchor = bundle.acquire(None, parent, true)?;
            let root_slot = bundle.acquire(Some(anchor), Path::new(name), true)?;
            let actual = stat(bundle.raw(root_slot)?)?;
            if actual.st_dev as u64 != association.grant.root_observation.device
                || actual.st_ino != association.grant.root_observation.inode
            {
                return Err(ReadError::Stale);
            }
            bundle.root = Some(root_slot);
            bundle.close_slot(anchor)?;
            let part = association
                .grant
                .parts
                .iter()
                .find(|part| part.ordinal == ordinal)
                .ok_or(ReadError::Missing)?;
            bundle.open_part(part, selected)?;
            bundle.permit.construction().map_err(|_| ReadError::Stale)?;
            if !association.grant.current() {
                return Err(ReadError::Stale);
            }
            Ok(())
        })();
        prepare.map_err(|_| Error::Revision)?;
        bundle.ready = true;
        // Association, control identity and owned initial reader tuple already
        // exist. This is the SAME sole commit used by metadata-only Packet B.
        commit_audio_binding(binding, &association)?;
        Ok(control)
    }
}
fn permission_error(error: crate::playback::Fault) -> ReadError {
    if error == crate::playback::Fault::Cleanup {
        ReadError::Cleanup
    } else {
        ReadError::Stale
    }
}
fn close_fd(raw: RawFd) -> io::Result<()> {
    // SAFETY: exactly one attempt for a known-owned fd. EINTR is ambiguous;
    // never retry close, because the number may already have been recycled.
    if unsafe { libc::close(raw) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
fn stat(raw: RawFd) -> Result<libc::stat, ReadError> {
    let mut result = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: valid pointer and owned fd; read initialized struct only on0.
    if unsafe { libc::fstat(raw, result.as_mut_ptr()) } != 0 {
        return Err(ReadError::Io);
    }
    Ok(unsafe { result.assume_init() })
}
fn timestamp(seconds: i64, nanos: i64) -> Option<SystemTime> {
    let nanos = u32::try_from(nanos).ok().filter(|n| *n < 1_000_000_000)?;
    if seconds >= 0 {
        UNIX_EPOCH.checked_add(Duration::new(seconds as u64, nanos))
    } else {
        UNIX_EPOCH
            .checked_sub(Duration::from_secs(seconds.unsigned_abs()))?
            .checked_add(Duration::from_nanos(u64::from(nanos)))
    }
}
fn check_observation(raw: RawFd, observed: &Observation) -> Result<(), ReadError> {
    let current = stat(raw)?;
    if current.st_mode & libc::S_IFMT != libc::S_IFREG
        || u64::try_from(current.st_size).ok() != Some(observed.bytes)
        || current.st_dev as u64 != observed.device
        || current.st_ino != observed.inode
        || current.st_ctime != observed.change_seconds
        || current.st_ctime_nsec != observed.change_nanos
        || timestamp(current.st_mtime, current.st_mtime_nsec) != observed.modified
    {
        return Err(ReadError::Stale);
    }
    Ok(())
}

#[path = "descriptor_tests.rs"]
mod tests;

#[path = "../playback/decoder/descriptor_macos.rs"]
mod codec;
