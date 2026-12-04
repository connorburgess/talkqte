//! Production metadata observation only. Readers remain a macOS test child.
//! No production reader, deletion gate or Runtime callback is activated.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

/// One bounded registration slot. No consumer/admission exists in production.
/// Observers cannot change the result of the enclosing Store mutation.
pub(super) struct MetadataState {
    disabled: AtomicBool,
    registration: Mutex<Option<(String, Arc<AtomicBool>)>>,
}
impl MetadataState {
    pub(super) fn new() -> Self {
        Self {
            disabled: AtomicBool::new(false),
            registration: Mutex::new(None),
        }
    }
    pub(super) fn revoke(&self, id: Option<&str>) {
        if self.disabled.load(Ordering::Acquire) {
            return;
        }
        match self.registration.lock() {
            Ok(mut slot) => {
                if slot
                    .as_ref()
                    .is_some_and(|(at, _)| id.is_none_or(|id| id == at))
                {
                    if let Some((_, revoked)) = slot.take() {
                        revoked.store(true, Ordering::Release);
                    }
                }
            }
            Err(_) => {
                // No Err, Runtime/controller callback, allocation, generation
                // increment or wait for playback. Every retained view also
                // checks this latch, even if the poisoned slot is inaccessible.
                self.disabled.store(true, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]
#[path = "../playback/catalog.rs"]
mod catalog_adapter;
#[cfg(all(test, target_os = "macos"))]
#[path = "descriptor.rs"]
mod descriptor;
#[cfg(test)]
#[path = "playback_tests.rs"]
mod tests;

// Snapshot construction and projection have no production caller in Packet A.
// This exact Store-local algorithm must be explicitly promoted with a mandatory
// descriptor reader/retirement contract before any production reader is activated.
#[cfg(test)]
use super::{Availability, Error, Store, AUDIO, INDEX, MAX_AUDIO_PARTS, MEETING};
#[cfg(test)]
use crate::audio_recording::{Manifest, Track, MANIFEST, SAMPLE_RATE};
#[cfg(test)]
use std::{fs, path::Path, sync::atomic::AtomicU64, time::SystemTime};

#[cfg(test)]
const MAX_MANIFEST_BYTES: u64 = 16 * 1024;
#[cfg(test)]
static NEXT_GRANT: AtomicU64 = AtomicU64::new(1);

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Observation {
    bytes: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    change_seconds: i64,
    #[cfg(unix)]
    change_nanos: i64,
}
#[cfg(test)]
impl Observation {
    fn of(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            bytes: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            device: meta.dev(),
            #[cfg(unix)]
            inode: meta.ino(),
            #[cfg(unix)]
            change_seconds: meta.ctime(),
            #[cfg(unix)]
            change_nanos: meta.ctime_nsec(),
        }
    }
}
#[cfg(test)]
struct Lane {
    track: Track,
    duration_ms: u64,
    observation: Observation,
}
#[cfg(test)]
struct PreparedPart {
    ordinal: u32,
    physical: u32,
    offset_ms: u64,
    manifest: Observation,
    lanes: Vec<Lane>,
}
/// Not serializable, not a file capability. Numeric keys alone cannot create it.
#[cfg(test)]
struct PreparedGrant {
    store: Arc<MetadataState>,
    revoked: Arc<AtomicBool>,
    serial: u64,
    root_observation: Observation,
    parts: Vec<PreparedPart>,
}
#[cfg(test)]
impl PreparedGrant {
    fn current(&self) -> bool {
        if self.store.registration.is_poisoned() {
            self.store.disabled.store(true, Ordering::Release);
        }
        !self.store.disabled.load(Ordering::Acquire) && !self.revoked.load(Ordering::Acquire)
    }
}
#[cfg(test)]
fn issue_serial(counter: &AtomicU64) -> Result<u64, Error> {
    counter
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            if n == 0 {
                None
            } else {
                n.checked_add(1)
            }
        })
        .map_err(|_| Error::Unreadable)
}
#[cfg(test)]
fn directory(path: &Path) -> Result<fs::Metadata, Error> {
    let metadata = fs::symlink_metadata(path).map_err(|_| Error::Unreadable)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        Ok(metadata)
    } else {
        Err(Error::Unreadable)
    }
}
#[cfg(test)]
fn regular(path: &Path) -> Result<Option<fs::Metadata>, Error> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => Ok(Some(meta)),
        Ok(_) => Err(Error::Unreadable),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::Unreadable),
    }
}
#[cfg(test)]
impl Store {
    fn prepare_audio_metadata(&self, id: &str) -> Result<PreparedGrant, Error> {
        if !super::valid_id(id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        if self.root.is_none() || self.availability() != Availability::On {
            return Err(Error::Off);
        }
        if self.audio_metadata.disabled.load(Ordering::Acquire) {
            return Err(Error::Unreadable);
        }
        let root = self.root.as_ref().ok_or(Error::Off)?;
        let root_observation = Observation::of(&directory(root)?);
        let meeting = root.join(id);
        directory(&meeting)?;
        if regular(&root.join(INDEX))?.is_none() || regular(&meeting.join(MEETING))?.is_none() {
            return Err(Error::Missing);
        }
        // Actual index/schema/content checks, not a second Store implementation.
        // Component observations are metadata only, not a TOCTOU guarantee.
        self.open_meeting_locked(id)?;
        let audio = meeting.join(AUDIO);
        if !audio.exists() {
            return Err(Error::Missing);
        }
        directory(&audio)?;
        let mut parts = Vec::new();
        for physical in 0..MAX_AUDIO_PARTS {
            let path = audio.join(physical.to_string());
            match fs::symlink_metadata(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                Err(_) => return Err(Error::Unreadable),
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => (),
                Ok(_) => return Err(Error::Unreadable),
            }
            let manifest_path = path.join(MANIFEST);
            let Some(meta) = regular(&manifest_path)? else {
                continue;
            };
            if meta.len() > MAX_MANIFEST_BYTES {
                return Err(Error::Unreadable);
            }
            let Some(bytes) = super::read_bounded(&manifest_path, MAX_MANIFEST_BYTES) else {
                return Err(Error::Unreadable);
            };
            let Ok(manifest) = serde_json::from_slice::<Manifest>(&bytes) else {
                continue; // preserve filtered ordinal mapping for unreadable JSON
            };
            if manifest.version != 1 {
                continue; // same discovery exclusion as Manifest::read
            }
            if manifest.format != "aac-adts"
                || manifest.sample_rate != SAMPLE_RATE
                || manifest.channels != 1
                || manifest
                    .offset_ms
                    .checked_mul(u64::from(SAMPLE_RATE / 1000))
                    .is_none()
            {
                return Err(Error::Unreadable);
            }
            let mut lanes = Vec::new();
            for (track, info) in manifest.tracks {
                if info
                    .duration_ms
                    .checked_mul(u64::from(SAMPLE_RATE / 1000))
                    .is_none()
                    || manifest.offset_ms.checked_add(info.duration_ms).is_none()
                {
                    return Err(Error::Unreadable);
                }
                // Deliberately ignore TrackInfo.file. Only enum-derived names
                // can be inspected; no compressed track bytes are opened/read.
                if let Some(meta) = regular(&path.join(track.file()))? {
                    lanes.push(Lane {
                        track,
                        duration_ms: info.duration_ms,
                        observation: Observation::of(&meta),
                    });
                }
            }
            parts.push(PreparedPart {
                ordinal: parts.len() as u32,
                physical: physical as u32,
                offset_ms: manifest.offset_ms,
                manifest: Observation::of(&meta),
                lanes, // empty-lane manifests MUST still occupy an ordinal
            });
        }
        if parts.is_empty() {
            return Err(Error::Missing);
        }
        let mut slot = self.audio_metadata.registration.lock().map_err(|_| {
            self.audio_metadata.disabled.store(true, Ordering::Release);
            Error::Unreadable
        })?;
        let serial = issue_serial(&NEXT_GRANT).inspect_err(|_| {
            self.audio_metadata.disabled.store(true, Ordering::Release);
        })?;
        let revoked = Arc::new(AtomicBool::new(false));
        if let Some((_, old)) = slot.replace((id.into(), revoked.clone())) {
            old.store(true, Ordering::Release);
        }
        Ok(PreparedGrant {
            store: self.audio_metadata.clone(),
            revoked,
            serial,
            root_observation,
            parts,
        })
    }
}

// Packet B remains a test-only metadata association, never an active reader or
// a deletion reservation. Production observers and Packet A admission stay as-is.
#[cfg(test)]
use crate::playback::owner::{BindingPermit, BindingWitness, RetirementReceipt};

#[cfg(test)]
struct BoundAssociation {
    grant: PreparedGrant,
    witness: BindingWitness,
}
#[cfg(test)]
impl BoundAssociation {
    /// Historical confirmation of this exact private Store/grant/Session pair.
    /// Consumes both values; no registration release, file or Delete operation.
    fn confirm(self, store: &Store, receipt: RetirementReceipt) -> Result<(), Error> {
        if !Arc::ptr_eq(&self.grant.store, &store.audio_metadata) {
            return Err(Error::Revision);
        }
        if self.witness.accepts(receipt) {
            Ok(())
        } else {
            Err(Error::Revision)
        }
    }
}
// Both metadata-only binding and descriptor preparation use this exact
// Store/registration validation and final commit, never a second catalog.
#[cfg(test)]
struct AudioAdmission<'a> {
    _store: std::sync::MutexGuard<'a, ()>,
    _registration: std::sync::MutexGuard<'a, Option<(String, Arc<AtomicBool>)>>,
}
#[cfg(test)]
fn commit_audio_binding(
    binding: BindingPermit,
    association: &BoundAssociation,
) -> Result<(), Error> {
    binding
        .commit(&association.witness)
        .map_err(|_| Error::Unreadable)
}
#[cfg(test)]
impl Store {
    fn audio_admission(&self, grant: &PreparedGrant) -> Result<AudioAdmission<'_>, Error> {
        let guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        if !Arc::ptr_eq(&grant.store, &self.audio_metadata) {
            return Err(Error::Revision);
        }
        let registration = self.audio_metadata.registration.lock().map_err(|_| {
            self.audio_metadata.disabled.store(true, Ordering::Release);
            Error::Unreadable
        })?;
        if !grant.current()
            || !registration
                .as_ref()
                .is_some_and(|(_, revoked)| Arc::ptr_eq(revoked, &grant.revoked))
        {
            return Err(Error::Revision);
        }
        Ok(AudioAdmission {
            _store: guard,
            _registration: registration,
        })
    }
    fn bind_audio_metadata(
        &self,
        grant: PreparedGrant,
        mut binding: BindingPermit,
    ) -> Result<BoundAssociation, Error> {
        let _admission = self.audio_admission(&grant)?;
        let witness = binding.take_witness().map_err(|_| Error::Unreadable)?;
        let association = BoundAssociation { grant, witness };
        // Every allocation/check/field precedes the one shared final commit.
        commit_audio_binding(binding, &association)?;
        Ok(association)
    }
}
