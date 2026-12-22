//! Explicit deletion of every locally stored Fireflies meeting.
//!
//! Removes each scope catalog folder (named by the SHA-256 digest of its scope)
//! under the host's own root: meeting content (`catalog.json`), unfinished
//! writes and the catalog lock. It never follows a symlink, never touches a
//! name it did not create, and keeps `connection.json` (retained scope, whether
//! a key is saved, and the provider retry deadline, which stays binding) and the
//! Keychain key; Disconnect removes the key. Files are unlinked, not securely
//! erased, and backups made by the operating system are outside its reach.
use super::{catalog, open_catalog, Error, Host, State, Status};
use std::{fs, path::Path};

/// Meeting text: the catalog itself.
pub const MEETING_CONTENT: &str = "meetingContent";
/// A catalog write that never finished; it holds meeting text too.
pub const UNFINISHED_WRITE: &str = "unfinishedWrite";
pub const LOCK_FILE: &str = "lockFile";
pub const OTHER_FILE: &str = "otherFile";
/// A catalog folder that could not be listed or removed.
pub const ARCHIVE_FOLDER: &str = "archiveFolder";
/// The parent folder could not be flushed, so the removal may not survive a crash.
#[cfg(unix)]
pub const DURABILITY: &str = "durability";
/// The emptied catalog for the retained scope could not be reopened.
pub const REOPEN: &str = "catalogReopen";

/// The production file removal; tests substitute a failing one.
pub(super) fn unlink(path: &Path) -> std::io::Result<()> {
    fs::remove_file(path)
}

fn is_catalog_folder(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn file_kind(name: &str) -> &'static str {
    if name == "catalog.json" {
        MEETING_CONTENT
    } else if name.starts_with(".catalog-") && name.ends_with(".tmp") {
        UNFINISHED_WRITE
    } else if name == ".catalog.lock" {
        LOCK_FILE
    } else {
        OTHER_FILE
    }
}

fn note(failed: &mut Vec<&'static str>, kind: &'static str) {
    if !failed.contains(&kind) {
        failed.push(kind);
    }
}

/// Removes every catalog folder under `root`; returns the kinds left behind.
pub(super) fn remove_catalogs(
    root: &Path,
    remove_file: fn(&Path) -> std::io::Result<()>,
) -> Vec<&'static str> {
    let mut failed = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        note(&mut failed, ARCHIVE_FOLDER);
        return failed;
    };
    for entry in entries {
        let Ok(entry) = entry else {
            note(&mut failed, ARCHIVE_FOLDER);
            continue;
        };
        let name = entry.file_name();
        if !name.to_str().is_some_and(is_catalog_folder) {
            continue;
        }
        // file_type does not follow symlinks, so a link is never entered.
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let dir = entry.path();
        let Ok(files) = fs::read_dir(&dir) else {
            note(&mut failed, ARCHIVE_FOLDER);
            continue;
        };
        for file in files {
            let Ok(file) = file else {
                note(&mut failed, ARCHIVE_FOLDER);
                continue;
            };
            let kind = file.file_name().to_str().map_or(OTHER_FILE, file_kind);
            if !file
                .file_type()
                .is_ok_and(|t| t.is_file() || t.is_symlink())
            {
                note(&mut failed, kind);
                continue;
            }
            match remove_file(&file.path()) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => note(&mut failed, kind),
            }
        }
        match fs::remove_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => note(&mut failed, ARCHIVE_FOLDER),
        }
    }
    #[cfg(unix)]
    {
        if fs::File::open(root).and_then(|dir| dir.sync_all()).is_err() {
            note(&mut failed, DURABILITY);
        }
    }
    failed
}

impl Host {
    /// Deletes every locally stored Fireflies meeting, in every retained scope.
    /// Refused while a page, setup or another deletion is in flight; otherwise
    /// it first stops scanning and retires pending summary reads, so nothing
    /// admitted before it can write a record back. Connection and key stay.
    pub fn delete_archive_status(&self) -> Result<(Result<(), Error>, Status), Error> {
        let prior_disconnected = {
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            if s.busy {
                return Ok((Err(Error::Busy), self.project_status(&s)));
            }
            if !s.can_admit() {
                return Ok((Err(Error::Unavailable), self.project_status(&s)));
            }
            let prior_disconnected = s
                .sync
                .as_ref()
                .is_some_and(|sync| sync.status().state == catalog::SyncState::Disconnected);
            s.bump_admission()?;
            // Stop: no further page can begin, and the open catalog (with its
            // lock) is dropped so its files can be removed on every platform.
            s.generation += 1;
            s.auto_sync = false;
            s.once = false;
            s.pause_retired = true;
            s.sync = None;
            s.busy = true;
            s.error = None;
            s.snapshot += 1;
            s.fence_reads();
            prior_disconnected
        };
        let mut failed = remove_catalogs(&self.root, self.remove_file);
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        self.settle_deletion(&mut s, prior_disconnected, &mut failed);
        s.busy = false;
        self.idle.notify_all();
        s.snapshot += 1;
        let result = if failed.is_empty() {
            Ok(())
        } else {
            s.error = Some(Error::DeleteIncomplete);
            Err(Error::DeleteIncomplete)
        };
        s.delete_failures = failed;
        s.bump_settlement()?;
        s.fence_reads();
        Ok((result, self.project_status(&s)))
    }

    /// Reopens the retained scope's catalog: empty after a complete deletion,
    /// or whatever truly remains after a partial one.
    fn settle_deletion(
        &self,
        s: &mut State,
        prior_disconnected: bool,
        failed: &mut Vec<&'static str>,
    ) {
        let Some(scope) = s.saved.scope.clone() else {
            return;
        };
        match open_catalog(&self.root, &scope) {
            Ok(opened) => {
                let mut sync = catalog::Sync::new(opened);
                sync.stop(prior_disconnected || (!s.verified && s.disconnect_retired));
                s.sync = Some(sync);
            }
            Err(_) => note(failed, REOPEN),
        }
    }
}
