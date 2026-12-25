//! Which recordings another running copy of the app is still making.
//!
//! Two copies can use one history folder, such as an installed app beside a
//! development run. Each holds an advisory lock on `.recording/<id>.lock` for
//! every recording it made, until that recording is kept or deleted. The
//! system drops the lock when the process ends, however it ends. The file is
//! beside the folder, not in it, so that Windows can still rename the folder.
use super::*;
use std::collections::HashMap;
use std::fs::{File, TryLockError};

const LOCK: &str = ".lock";
const TRIES: usize = 3;

/// The locks this copy holds, by recording folder name.
#[derive(Default)]
pub(super) struct Held(Mutex<HashMap<String, Lock>>);

/// One held lock, given up when it is dropped. Closing the file is not
/// enough: a process this copy is just starting shares every open file until
/// it has loaded its own program, and the system keeps a lock for as long as
/// anything shares its file. A store opened in that moment would take the
/// recording for one that another running copy still makes.
struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn lock_path(recordings: &Path, name: &str) -> PathBuf {
    recordings.join(format!("{name}{LOCK}"))
}

fn create(path: &Path) -> std::io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

impl Store {
    /// Names a new recording and locks it, before its folder exists. Where
    /// the disk has no locks, it is recorded without one.
    pub(super) fn claim_recording(&self, recordings: &Path) -> Result<String, Error> {
        for _ in 0..TRIES {
            let name = new_id()?;
            let path = lock_path(recordings, &name);
            let file = create(&path).map_err(|_| Error::Write)?;
            match file.try_lock() {
                // Another copy's cleanup can take the file before it is locked.
                Ok(()) if !path.exists() => {}
                Err(TryLockError::WouldBlock) => {}
                Ok(()) => {
                    let mut held = self.recording_locks.0.lock().map_err(|_| Error::Write)?;
                    held.insert(name.clone(), Lock(file));
                    return Ok(name);
                }
                Err(TryLockError::Error(_)) => {
                    let _ = fs::remove_file(path);
                    return Ok(name);
                }
            }
        }
        Err(Error::Write)
    }

    /// The recording left `.recording`, or was deleted.
    pub(super) fn release_recording(&self, recording: &Path) {
        let Some((recordings, name)) = recording.parent().zip(recording.file_name()) else {
            return;
        };
        let Some(name) = name.to_str().filter(|name| valid_id(name)) else {
            return;
        };
        let _ = fs::remove_file(lock_path(recordings, name));
        if let Ok(mut held) = self.recording_locks.0.lock() {
            held.remove(name);
        }
    }

    /// Before the whole history folder goes: Windows moves no folder that
    /// holds an open file.
    pub(super) fn release_every_recording(&self) {
        if let Ok(mut held) = self.recording_locks.0.lock() {
            held.clear();
        }
    }

    /// Whether another running copy of the app holds the recording `name`.
    /// Checking shares the lock, so two checks never mistake each other for
    /// a recorder.
    pub(super) fn recorded_elsewhere(&self, name: &str) -> bool {
        let Some(root) = self.root.as_deref().filter(|_| valid_id(name)) else {
            return false;
        };
        if self
            .recording_locks
            .0
            .lock()
            .is_ok_and(|held| held.contains_key(name))
        {
            return false;
        }
        match File::open(lock_path(&root.join(RECORDINGS), name)) {
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
            Ok(file) => file.try_lock_shared().is_err(),
        }
    }

    /// The open lock files as a process this copy is just starting shares
    /// them, until that process has loaded its own program.
    #[cfg(test)]
    pub(crate) fn locks_as_a_starting_process_shares_them_for_test(&self) -> Vec<File> {
        let held = self.recording_locks.0.lock().unwrap();
        held.values()
            .map(|lock| lock.0.try_clone().unwrap())
            .collect()
    }

    /// Removes the lock file `entry` of a recording that is gone. False when
    /// `entry` is not a lock file.
    pub(super) fn clean_recording_lock(&self, entry: &Path) -> bool {
        let Some(name) = entry
            .file_name()
            .and_then(|name| name.to_str()?.strip_suffix(LOCK))
            .filter(|name| valid_id(name))
        else {
            return false;
        };
        let Ok(file) = File::open(entry) else {
            return true;
        };
        // Held while the file goes: a copy just making it then tries again.
        if file.try_lock_shared().is_ok()
            && fs::symlink_metadata(entry.with_file_name(name)).is_err()
        {
            let _ = fs::remove_file(entry);
        }
        true
    }
}
