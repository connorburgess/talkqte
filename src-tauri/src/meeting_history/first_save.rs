//! The first save of a meeting writes the meeting's file, then the list. A
//! crash in between would leave text that no list names, beside a recovery
//! copy that offers to discard it.
//!
//! So a mark goes into the meeting's folder first and goes away once the list
//! names the meeting. It holds a digest of exactly the file being saved, the
//! meeting's recording IDs and the process that saves it. The save was asked
//! for, so the next launch finishes it. Not being in the list proves nothing by
//! itself: the list can be lost or restored from a backup. Whatever cannot be
//! read is not known, so it is left for the next launch, and until then no
//! question is asked about that meeting.
//!
//! A replacement of the recovery copy that a crash kept from its place is
//! settled here too, by the same rules.
use super::*;

const MARK: &str = ".first-save";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mark {
    digest: [u8; 32],
    process: u32,
    recording_ids: Vec<String>,
}

impl Mark {
    fn proves(&self, id: &str, body: &[u8]) -> bool {
        self.digest == digest(id, body)
    }

    fn shares(&self, ids: &[String]) -> bool {
        self.recording_ids.iter().any(|id| ids.contains(id))
    }

    /// Whether `held` is true of every part of this recording. One part does
    /// not stand for a longer meeting, and no IDs are no evidence.
    fn whole(&self, held: impl Fn(&String) -> bool) -> bool {
        !self.recording_ids.is_empty() && self.recording_ids.iter().all(held)
    }

    /// A listed meeting already holds all of this recording, as far as its
    /// file can be read now.
    fn listed_elsewhere(&self, root: &Path, entries: &[Summary]) -> bool {
        entries.iter().any(|entry| {
            self.whole(|id| entry.recording_ids.contains(id)) && !lost(root, &entry.id)
        })
    }

    /// All of it was deleted, with the meetings that held it.
    fn deleted(&self, record: &Deleted) -> bool {
        self.whole(|id| record.contains(id))
    }
}

/// A first save that this run saw refused, while the disk kept its file.
pub(super) struct Refused {
    id: String,
    recording_ids: Vec<String>,
}

/// What a crash left of a meeting's file.
pub(super) enum Left {
    InPlace,
    /// Read in full, and no file is the one being saved.
    Unfinished(Vec<PathBuf>),
    /// Something could not be read or renamed, or is still being written.
    Unknown,
}

fn digest(id: &str, body: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(Sha256::digest(id.as_bytes()));
    hash.update(Sha256::digest(body));
    hash.finalize().into()
}

/// Whether another process with this ID runs, as far as the system says.
/// Another copy of the app may be saving. At worst the ID was given to an
/// unrelated process, and a later launch finishes the work.
fn running(process: u32) -> bool {
    process != std::process::id() && alive(process)
}

/// Whether a process with this ID has yet to end. What cannot be known, such
/// as a process this one may not ask about, counts as running.
#[cfg(unix)]
fn alive(process: u32) -> bool {
    let Some(process) = i32::try_from(process).ok().filter(|id| *id > 0) else {
        return false;
    };
    // SAFETY: signal 0 only checks; nothing is sent.
    let found = unsafe { libc::kill(process, 0) } == 0;
    found || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// Whether a process with this ID has yet to end. What cannot be known, such
/// as a process this one may not ask about, counts as running.
///
/// That the ID can be opened says too little: Windows keeps an ended process,
/// and its ID, for as long as anything holds a handle to it. An ended process
/// is signaled, so a wait of no time tells the two apart. Its exit code would
/// not: a process can end with 259, which also means "still active".
#[cfg(windows)]
fn alive(process: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    // SAFETY: plain values in; the handle is used only while open, and closed
    // once, if there is one.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
        if handle.is_null() {
            // No process has this ID. Any other refusal is not known.
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        // Not yet ended (`WAIT_TIMEOUT`), or the wait failed: not known.
        let ended = WaitForSingleObject(handle, 0) == WAIT_OBJECT_0;
        CloseHandle(handle);
        !ended
    }
}

/// All of a regular file, or `None` if it is no such file or over `limit`.
fn read_whole(path: &Path, limit: u64) -> std::io::Result<Option<Vec<u8>>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > limit {
        return Ok(None);
    }
    fs::read(path).map(Some)
}

/// Whether the file of meeting `id` is known to be gone or damaged.
pub(super) fn lost(root: &Path, id: &str) -> bool {
    match try_read_bounded(&Store::meeting_path(root, id), MAX_MEETING_BYTES) {
        Ok(Some(bytes)) => matches!(parse_meeting(&bytes, id), Found::Unreadable),
        Ok(None) => false,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// The replacements for `name` in `dir` that `PreparedWrite` never put in
/// place, with the process that wrote each. The app itself never reads them.
fn temporaries(dir: &Path, name: &str) -> std::io::Result<Vec<(PathBuf, u32)>> {
    let prefix = format!(".{name}.");
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let process = path
            .file_name()
            .and_then(|file| file.to_str()?.strip_prefix(&prefix)?.strip_suffix(".tmp"))
            .and_then(|process| process.parse().ok());
        found.extend(process.map(|process| (path, process)));
    }
    Ok(found)
}

/// What the replacements for `name` in `dir` hold that were never put in place.
/// `None` if one cannot be read, or another running copy of the app may still
/// be writing it.
pub(super) fn left_behind(dir: &Path, name: &str, limit: u64) -> Option<Vec<Vec<u8>>> {
    let found = temporaries(dir, name).ok()?;
    let body = |(path, process): (PathBuf, u32)| {
        (!running(process)).then(|| read_whole(&path, limit).ok().flatten())?
    };
    found.into_iter().map(body).collect()
}

/// Deletes those of `paths`, replacements never put in place, that no other
/// running copy of the app may still be writing.
pub(super) fn drop_dead(paths: Vec<PathBuf>) {
    for path in paths {
        let process = path
            .file_name()
            .and_then(|name| name.to_str()?.strip_suffix(".tmp")?.rsplit_once('.'))
            .and_then(|(_, process)| process.parse().ok());
        if process.is_some_and(|process| !running(process)) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Whether a recovery copy waits for its place. True also when the folder
/// cannot be listed: that is not known.
pub(super) fn unplaced_checkpoint(root: &Path) -> bool {
    match temporaries(root, RECOVERY) {
        Ok(found) => !found.is_empty(),
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

/// Deletes the replacements for `name` in `dir` that were never put in place,
/// unless another running copy of the app may be about to. For a file that is
/// in place: what these hold is older, or was never saved.
pub(super) fn drop_unplaced(dir: &Path, name: &str) {
    for (path, process) in temporaries(dir, name).unwrap_or_default() {
        if !running(process) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Deletes the checkpoint that this run wrote and could not put in place.
pub(super) fn drop_own_checkpoint(root: &Path) {
    for (path, process) in temporaries(root, RECOVERY).unwrap_or_default() {
        if process == std::process::id() {
            let _ = fs::remove_file(path);
        }
    }
}

/// The list that the crashed save prepared previews the meeting's text.
pub(super) fn drop_prepared_lists(root: &Path) {
    for (path, process) in temporaries(root, INDEX).unwrap_or_default() {
        if !running(process) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Finds the meeting's file in `dir`, and puts it in place if the crash came
/// just before that. Only a complete one is `proven`.
pub(super) fn settle_body(dir: &Path, proven: impl Fn(&[u8]) -> bool) -> Left {
    let path = dir.join(MEETING);
    match fs::symlink_metadata(&path) {
        Ok(_) => return Left::InPlace,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Left::Unknown,
    }
    let found = match temporaries(dir, MEETING) {
        Ok(found) => found,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return Left::Unknown,
    };
    let mut unfinished = Vec::new();
    let mut unknown = false;
    for (temporary, process) in found {
        match read_whole(&temporary, MAX_MEETING_BYTES) {
            _ if running(process) => unknown = true,
            Ok(Some(body)) if proven(&body) => {
                return match fs::rename(temporary, path) {
                    Ok(()) => Left::InPlace,
                    Err(_) => Left::Unknown,
                };
            }
            Ok(Some(_)) => unfinished.push(temporary),
            Ok(None) | Err(_) => unknown = true,
        }
    }
    if unknown {
        Left::Unknown
    } else {
        Left::Unfinished(unfinished)
    }
}

/// Clears meeting folder `id`, which never got its file. The mark goes last,
/// and anything else in the folder keeps it. False if a file is still there.
fn clear(root: &Path, id: &str, unfinished: Vec<PathBuf>) -> bool {
    let dir = root.join(id);
    if !unfinished.is_empty() {
        drop_prepared_lists(root);
    }
    for path in unfinished {
        if fs::remove_file(path).is_err() {
            return false;
        }
    }
    #[cfg(test)]
    recovery_guard::interrupt("while clearing a first save");
    let _ = fs::remove_file(dir.join(MARK));
    let _ = fs::remove_dir(dir);
    true
}

/// Clears what a crashed Keep of queued copy `id` left before its intent. The
/// copy still holds the text. False if something is not known, or still there.
pub(super) fn clear_queued(root: &Path, id: &str) -> bool {
    let dir = root.join(id);
    if !real_dir(&dir) {
        return true;
    }
    match settle_body(&dir, |_| false) {
        Left::Unfinished(unfinished) => clear(root, id, unfinished),
        Left::InPlace | Left::Unknown => false,
    }
}

/// The marked meeting folders, by ID. `None` in place of a mark that cannot be
/// read now. What is no mark of this app is passed over.
fn marked(root: &Path) -> Vec<(String, Option<Mark>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let Some(id) = entry
            .file_name()
            .into_string()
            .ok()
            .filter(|id| valid_id(id))
        else {
            continue;
        };
        if !real_dir(&entry.path()) {
            continue;
        }
        match read_whole(&entry.path().join(MARK), MAX_INDEX_BYTES) {
            Ok(Some(bytes)) => {
                if let Ok(mark) = serde_json::from_slice(&bytes) {
                    found.push((id, Some(mark)));
                }
            }
            Ok(None) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => found.push((id, None)),
        }
    }
    found
}

/// The marked folders that may hold text a later launch lists. `entries` is
/// `None` when the list cannot be read.
fn unfinished(root: &Path, entries: Option<&[Summary]>) -> Vec<Option<Mark>> {
    let deleted = Deleted::read(root).unwrap_or_default();
    let mut found = marked(root);
    found.retain(|(id, mark)| {
        let dir = root.join(id);
        let text = fs::symlink_metadata(dir.join(MEETING))
            .map_or_else(|e| e.kind() != std::io::ErrorKind::NotFound, |_| true)
            || temporaries(&dir, MEETING).map_or(true, |found| !found.is_empty());
        let entries = entries.unwrap_or_default();
        text && !entries.iter().any(|entry| &entry.id == id)
            && !deleted.contains(id)
            && mark
                .as_ref()
                .is_none_or(|mark| !mark.listed_elsewhere(root, entries) && !mark.deleted(&deleted))
    });
    found.into_iter().map(|(_, mark)| mark).collect()
}

/// Whether the next launch finishes the save of the meeting recorded as `ids`.
/// A mark that cannot be read may be of any meeting.
pub(super) fn waits(root: &Path, entries: Option<&[Summary]>, ids: &[String]) -> bool {
    let mut saves = unfinished(root, entries).into_iter();
    saves.any(|mark| mark.is_none_or(|mark| mark.shares(ids)))
}

/// Whether a mark that can be read is of the meeting recorded as `ids`. One
/// that cannot is no evidence that a copy of it is no question.
pub(super) fn known_to_wait(root: &Path, ids: &[String]) -> bool {
    let mut saves = unfinished(root, None).into_iter().flatten();
    saves.any(|mark| mark.shares(ids))
}

pub(super) fn waiting_count(root: &Path, entries: &[Summary]) -> usize {
    unfinished(root, Some(entries)).len()
}

/// Removes the file of a meeting that was never listed, if its recording was
/// deleted with the listed meeting that also held it.
fn drop_if_deleted(root: &Path, id: &str, mark: &Mark, record: &Deleted, entries: &[Summary]) {
    let path = Store::meeting_path(root, id);
    if !record.contains(id)
        && mark.deleted(record)
        && !entries.iter().any(|entry| entry.id == id)
        && !running(mark.process)
        && read_whole(&path, MAX_MEETING_BYTES)
            .is_ok_and(|body| body.is_some_and(|body| mark.proves(id, &body)))
        && fs::remove_file(path).is_ok()
    {
        clear(root, id, Vec::new());
    }
}

/// After meetings were deleted and `entries` are left.
pub(super) fn drop_deleted(root: &Path, record: &Deleted, entries: &[Summary]) {
    for (id, mark) in marked(root) {
        if let Some(mark) = mark {
            drop_if_deleted(root, &id, &mark, record, entries);
        }
    }
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

impl Store {
    /// Whether a process with this ID has yet to end, as far as the system
    /// says: the question that decides if what it left is touched at launch.
    #[cfg(test)]
    pub(crate) fn process_alive_for_test(process: u32) -> bool {
        alive(process)
    }

    /// Before anything of the meeting is written.
    pub(super) fn mark_first_save(
        root: &Path,
        meeting: &Meeting,
        body: &[u8],
    ) -> Result<(), Error> {
        let mark = Mark {
            digest: digest(&meeting.id, body),
            process: std::process::id(),
            recording_ids: meeting.content.recording_ids.clone(),
        };
        let mark = serde_json::to_vec(&mark).map_err(|_| Error::Write)?;
        write_atomic(&root.join(&meeting.id).join(MARK), &mark).map_err(|_| Error::Write)
    }

    /// The list names the meeting.
    pub(super) fn first_save_listed(root: &Path, id: &str) {
        let _ = fs::remove_file(root.join(id).join(MARK));
    }

    /// A step of the save was refused, so the meeting is not saved: takes its
    /// file back. If that is refused too, it is tried again before the
    /// recording is saved again or discarded. True if it is saved after all:
    /// another copy of the app launched meanwhile and finished it.
    pub(super) fn take_back_first_save(&self, root: &Path, meeting: &Meeting) -> bool {
        let id = &meeting.id;
        match self.names(root, id) {
            Some(true) => return true,
            Some(false) if Self::remove_first_save(root, id) => return false,
            // The list may name it, or the disk keeps it.
            _ => {}
        }
        if let Ok(mut refused) = self.refused_saves.lock() {
            refused.push(Refused {
                id: id.clone(),
                recording_ids: meeting.content.recording_ids.clone(),
            });
        }
        false
    }

    /// Whether the list names `id` now. `None` when it cannot be read.
    fn names(&self, root: &Path, id: &str) -> Option<bool> {
        let data = self.read_index_data(root).ok()?;
        Some(data.meetings.iter().any(|entry| entry.id == id))
    }

    /// For a save that this run made and that the list does not name.
    fn remove_first_save(root: &Path, id: &str) -> bool {
        #[cfg(test)]
        recovery_guard::interrupt("before taking back a first save");
        #[cfg(test)]
        if recovery_guard::refuse_undo() {
            return false;
        }
        match fs::remove_file(Self::meeting_path(root, id)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return false,
            _ => {}
        }
        match temporaries(&root.join(id), MEETING) {
            Ok(found) => {
                let own = found
                    .into_iter()
                    .filter(|(_, by)| *by == std::process::id());
                clear(root, id, own.map(|(path, _)| path).collect())
            }
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }
    }

    /// The recording `ids` is about to be saved again or discarded: nothing
    /// may be left of a save that this run could not take back. `AlreadySaved`
    /// if the list names it by now.
    pub(super) fn clear_refused_saves(&self, root: &Path, ids: &[String]) -> Result<(), Error> {
        let mut refused = self.refused_saves.lock().map_err(|_| Error::Unreadable)?;
        let mut result = Ok(());
        refused.retain(|save| {
            if !save.recording_ids.iter().any(|id| ids.contains(id)) {
                return true;
            }
            match self.names(root, &save.id) {
                Some(true) => result = Err(Error::AlreadySaved),
                Some(false) if Self::remove_first_save(root, &save.id) => return false,
                _ => result = Err(Error::Write),
            }
            true
        });
        result
    }

    /// Whether `copy` is of a meeting whose first save has yet to be finished.
    /// It is not the person's to answer: Discard could not take that text, and
    /// Keep would save it twice.
    pub(super) fn first_save_waits(&self, copy: &Recovery) -> bool {
        self.root.as_deref().is_some_and(|root| {
            let data = self.read_index_data(root).ok();
            let entries = data.as_ref().map(|data| data.meetings.as_slice());
            waits(root, entries, &copy.content.recording_ids)
        })
    }

    /// At launch, under the store's lock: lists the meetings whose first save
    /// a crash interrupted.
    pub(super) fn finish_first_saves(&self, root: &Path) {
        for (id, mark) in marked(root) {
            if let Some(mark) = mark.filter(|mark| !running(mark.process)) {
                self.finish_first_save(root, &id, &mark);
            }
        }
    }

    fn finish_first_save(&self, root: &Path, id: &str, mark: &Mark) {
        let index = self.read_index_data(root);
        let listed = |data: &IndexData| data.meetings.iter().any(|entry| entry.id == id);
        if index.as_ref().is_ok_and(listed) {
            Self::first_save_listed(root, id);
            return;
        }
        let dir = root.join(id);
        let path = Self::meeting_path(root, id);
        match settle_body(&dir, |body| mark.proves(id, body)) {
            Left::InPlace => {}
            Left::Unknown => return,
            Left::Unfinished(files) => {
                // The file was still being written, so no list ever named it.
                // A meeting that lost its file may still have its recording.
                if index.is_ok() && matches!(dir.join(AUDIO).try_exists(), Ok(false)) {
                    clear(root, id, files);
                }
                return;
            }
        }
        let Ok(Some(body)) = read_whole(&path, MAX_MEETING_BYTES) else {
            return;
        };
        if !mark.proves(id, &body) {
            // Changed since, so it was listed once and the mark is out of date.
            Self::first_save_listed(root, id);
            return;
        }
        let Found::Meeting(meeting) = read_meeting(&path, id) else {
            return;
        };
        let (Ok(mut data), Ok(record)) = (index, Deleted::read(root)) else {
            return;
        };
        if record.contains(id) {
            return;
        }
        if mark.deleted(&record) {
            drop_if_deleted(root, id, mark, &record, &data.meetings);
            return;
        }
        // Answered in a build that does not know the mark. The file stays
        // until that meeting is deleted: it can hold more than the copy did.
        if mark.listed_elsewhere(root, &data.meetings) || data.meetings.len() >= MAX_MEETINGS {
            return;
        }
        #[cfg(test)]
        recovery_guard::interrupt("before a first save is listed");
        drop_prepared_lists(root);
        data.meetings.insert(0, meeting.summary());
        if Self::write_index_data(root, &data).is_ok() {
            #[cfg(test)]
            recovery_guard::interrupt("after a first save is listed");
            Self::first_save_listed(root, id);
        }
    }

    /// At launch, under the store's lock: a crash can come once a recovery
    /// copy is written but not yet in place. It holds text that a Discard of
    /// the copy in place would leave.
    pub(super) fn settle_checkpoints(&self, root: &Path) {
        for (path, process) in temporaries(root, RECOVERY).unwrap_or_default() {
            if !running(process) {
                self.settle_checkpoint(root, &path);
            }
        }
    }

    fn settle_checkpoint(&self, root: &Path, path: &Path) {
        let Ok(Some(bytes)) = read_whole(path, MAX_RECOVERY_BYTES) else {
            return;
        };
        if serde_json::from_slice::<Value>(&bytes).is_err() {
            // Cut short. The copy before it is still in place, if there was one.
            let _ = fs::remove_file(path);
            return;
        }
        // One of a newer version, for example, is left to that version.
        let (Some(copy), Some(others)) = (Self::read_copy(path), Self::copies(root)) else {
            return;
        };
        if !self.recovery_allowed(&copy) {
            let _ = fs::remove_file(path);
            return;
        }
        let replaces = |other: &Path, theirs: &Recovery| {
            Self::supersedes(&copy, theirs)
                && (!Self::supersedes(theirs, &copy) || modified(path) >= modified(other))
        };
        let held = others.iter().any(|other| {
            Self::read_copy(other)
                .is_some_and(|theirs| Self::supersedes(&theirs, &copy) && !replaces(other, &theirs))
        });
        if held {
            let _ = fs::remove_file(path);
            return;
        }
        // Complete, so the write is finished. With no copy in place this may be
        // all there is of the meeting, and only the person can let it go.
        let place = root.join(RECOVERY);
        let free = !others.contains(&place)
            || Self::read_copy(&place).is_some_and(|theirs| replaces(&place, &theirs));
        if free {
            let _ = fs::rename(path, place);
        } else if let Ok(id) = new_id() {
            let queue = root.join(recovery_guard::PENDING);
            if owner_only_dir(&queue).is_ok() {
                let _ = fs::rename(path, queue.join(id));
            }
        }
    }
}
