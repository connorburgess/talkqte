//! The files of the pictures kept with a meeting (`crate::screen_pictures`).
//!
//! A saved meeting's are in `<meeting>/screens/<screen>.jpg`, owner-only. The
//! name is the ID of the entry in the meeting's file, which stores no path.
//!
//! **Until its meeting is saved** a picture waits in `.screens/<screen>.jpg`,
//! as a recording waits in `.recording`. It has a folder of its own because
//! recording is optional: a recording folder without audio would be reported
//! as lost audio, and builds from before pictures delete it at launch.
//!
//! **Which file comes first.** A picture is written before anything names it,
//! and moved into its meeting after that meeting's file names it. A crash in
//! between leaves the file in `.screens`, where the next look at the meeting,
//! or a launch, finishes the move. A picture is removed before its entry.
//!
//! **What is an orphan.** Every process that lets pictures wait shares a lock
//! on `.screens/.lock` until it ends. A launch deletes waiting files only when
//! it holds that lock alone and has read every recovery copy and every
//! meeting's file, in that order: a Keep moves a name from the first to the
//! second. If any of them cannot be read, or a running process may still be
//! writing one, all files stay. What a process that ended left unfinished only
//! keeps the pictures that it names.
use super::*;
use crate::screen_pictures::{Jpeg, Picture, MAX_PICTURE_BYTES};
use crate::screen_text::Screen;
use std::collections::HashSet;
use std::fs::File;

/// Where pictures wait, in the history folder.
const WAITING: &str = ".screens";
/// Where they are, in a meeting's folder.
const SCREENS: &str = "screens";
const LOCK: &str = ".lock";

/// The pictures of the session open now that no saved meeting has.
#[derive(Default)]
pub(super) struct Waiting(Mutex<OfSession>);

#[derive(Default)]
struct OfSession {
    session: u64,
    ids: HashSet<String>,
    lock: Option<Lock>,
}

/// Given up when dropped, as a recording's (`recording_lock::Lock`).
struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn picture_path(dir: &Path, screen: &str) -> PathBuf {
    dir.join(format!("{screen}.jpg"))
}

fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}

/// Removes a picture. One that is gone already is no error.
fn remove(path: &Path) -> Result<bool, Error> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Error::Write),
    }
}

/// The files in `dir` that this app makes: each picture with its screen's ID,
/// and what a crash left of one being written.
fn files_in(dir: &Path) -> (Vec<(String, PathBuf)>, Vec<PathBuf>) {
    let (mut pictures, mut unfinished) = (Vec::new(), Vec::new());
    if !real_dir(dir) {
        return (pictures, unfinished);
    }
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        if !is_file(&path) {
            continue;
        }
        let Some(name) = name.to_str() else { continue };
        if let Some(id) = name.strip_suffix(".jpg").filter(|id| valid_id(id)) {
            pictures.push((id.to_owned(), path));
        } else if name.strip_prefix('.').is_some_and(|name| {
            name.ends_with(".tmp") && name.split_once(".jpg.").is_some_and(|(id, _)| valid_id(id))
        }) {
            unfinished.push(path);
        }
    }
    (pictures, unfinished)
}

/// Every ID in a file of this app, whatever it stands for. This also finds
/// those in what the reader skips.
fn ids_in(bytes: &[u8]) -> HashSet<String> {
    const LENGTH: usize = 32;
    let quoted = bytes
        .windows(LENGTH + 2)
        .filter(|part| part[0] == b'"' && part[LENGTH + 1] == b'"' && part[1..=LENGTH].is_ascii());
    quoted
        .filter_map(|part| std::str::from_utf8(&part[1..=LENGTH]).ok())
        .filter(|id| valid_id(id))
        .map(str::to_owned)
        .collect()
}

/// The folders of all meetings, listed or not. `None` if that is not known.
fn meeting_folders(root: &Path) -> Option<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(root).ok()? {
        let entry = entry.ok()?;
        if let Some(id) = entry.file_name().to_str().filter(|id| valid_id(id)) {
            found.push((id.to_owned(), entry.path()));
        }
    }
    Some(found)
}

impl Content {
    /// A build from before pictures drops their sizes when it changes a
    /// meeting, but keeps each entry. The files in `dir` say them again.
    pub(super) fn find_pictures(&mut self, dir: &Path) {
        let dir = dir.join(SCREENS);
        let without = |screen: &&mut Screen| screen.picture.is_none();
        if self.screens.iter().all(|s| s.picture.is_some()) || !real_dir(&dir) {
            return;
        }
        for screen in self.screens.iter_mut().filter(without) {
            let path = picture_path(&dir, &screen.id);
            screen.picture = is_file(&path).then(|| Picture::of_file(&path)).flatten();
        }
        // That build may have filled the room the sizes took. A meeting over
        // the bounds could be opened and not changed.
        crate::screen_text::fit(&mut self.screens);
    }
}

impl Store {
    /// Writes a picture of the running `session` to wait for its meeting. The
    /// caller then adds the entry `screen`, or calls `unstage_picture`.
    pub(crate) fn stage_picture(
        &self,
        session: u64,
        screen: &str,
        jpeg: &Jpeg,
    ) -> Result<(), Error> {
        let root = self.root.as_deref().ok_or(Error::Off)?;
        if self.availability() != Availability::On || !valid_id(screen) {
            return Err(Error::Off);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        self.ensure_current_deletion_epoch(root)?;
        let dir = root.join(WAITING);
        resumed_audio::own_dir(&dir)?;
        let mut waiting = self.pictures.0.lock().map_err(|_| Error::Write)?;
        share_lock(&dir, &mut waiting.lock)?;
        write_atomic(&picture_path(&dir, screen), jpeg.bytes()).map_err(|_| Error::Write)?;
        if waiting.session != session {
            // Any others were let go when their session was.
            waiting.ids.clear();
            waiting.session = session;
        }
        waiting.ids.insert(screen.to_owned());
        Ok(())
    }

    /// The session did not take the picture.
    pub(crate) fn unstage_picture(&self, screen: &str) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let _guard = self.lock.lock();
        let _ = remove(&picture_path(&root.join(WAITING), screen));
        self.forget_waiting([screen]);
    }

    fn forget_waiting<'a>(&self, ids: impl IntoIterator<Item = &'a str>) {
        if let Ok(mut waiting) = self.pictures.0.lock() {
            for id in ids {
                waiting.ids.remove(id);
            }
        }
    }

    /// `session` resumes the meeting that just ended, and with it the pictures
    /// that wait for it to be saved.
    pub(crate) fn carry_pictures(&self, session: u64) {
        if let Ok(mut waiting) = self.pictures.0.lock() {
            waiting.session = session;
        }
    }

    /// Before the whole history folder goes, as `release_every_recording`.
    pub(super) fn release_pictures(&self) {
        if let Ok(mut waiting) = self.pictures.0.lock() {
            waiting.lock = None;
        }
    }

    /// Every other session's meeting is left, and none is running but `next`:
    /// deletes the pictures that wait for one, unless its save was wanted and
    /// failed. Those wait with the recovery copy that names them.
    pub(crate) fn leave_pictures(&self, next: Option<u64>) {
        self.let_go_of_pictures(
            |session| next != Some(session),
            |store, copy| store.save_wanted(copy) && store.not_deleted(copy),
            true,
        );
    }

    /// The ended `session` is not saved: deletes its waiting pictures, as its
    /// text and audio go. What another copy or meeting names stays.
    pub(crate) fn discard_pictures(&self, session: u64) {
        self.let_go_of_pictures(|own| own == session, |_, _| true, false);
    }

    fn let_go_of_pictures(
        &self,
        of: impl Fn(u64) -> bool,
        waits: impl Fn(&Self, &Recovery) -> bool,
        left: bool,
    ) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let Ok(_guard) = self.lock.lock() else {
            return;
        };
        let ids = match self.pictures.0.lock() {
            Ok(mut waiting) if of(waiting.session) => std::mem::take(&mut waiting.ids),
            _ => return,
        };
        if ids.is_empty() {
            return;
        }
        // Until a copy that cannot be read can be, it may be the one that a
        // failed save left. If no save failed, there is none.
        let unsure = left && self.any_save_failed();
        let mut kept = HashSet::new();
        let Some(copies) = Self::copies(root).or_else(|| (!unsure).then(Vec::new)) else {
            return;
        };
        for path in copies {
            match Self::read_copy(&path) {
                Some(copy) if waits(self, &copy) => {
                    kept.extend(copy.content.screens.into_iter().map(|s| s.id));
                }
                Some(_) => {}
                None if unsure => return,
                None => {}
            }
        }
        // A first save that a later launch finishes.
        let listed = self.read_index_data(root).map(|data| data.meetings);
        for (id, folder) in meeting_folders(root).unwrap_or_default() {
            if listed.as_ref().is_ok_and(|l| l.iter().any(|e| e.id == id)) {
                continue;
            }
            if let Some(bytes) = read_bounded(&folder.join(MEETING), MAX_MEETING_BYTES) {
                kept.extend(ids_in(&bytes));
            }
        }
        for id in ids.difference(&kept) {
            let _ = remove(&picture_path(&root.join(WAITING), id));
        }
    }

    /// Deletes the waiting pictures among `ids`, of a copy that is gone or is
    /// `going` next, unless another copy, a meeting or the session open now has
    /// them. If one of those cannot be read, it may: then a launch decides.
    /// Call under the store's lock.
    pub(super) fn drop_waiting(&self, root: &Path, ids: &[String], going: Option<&Path>) {
        let dir = root.join(WAITING);
        let mut gone: Vec<&String> = ids
            .iter()
            .filter(|id| valid_id(id) && is_file(&picture_path(&dir, id)))
            .collect();
        if gone.is_empty() {
            return;
        }
        let Ok(own) = self.pictures.0.lock().map(|waiting| waiting.ids.clone()) else {
            return;
        };
        gone.retain(|id| !own.contains(*id));
        let (Some(copies), Some(meetings)) = (Self::copies(root), meeting_folders(root)) else {
            return;
        };
        let copies = copies.into_iter().filter(|path| Some(&**path) != going);
        let copies = copies.map(|path| (path, MAX_RECOVERY_BYTES));
        let meetings = meetings.into_iter();
        let meetings = meetings.map(|(_, dir)| (dir.join(MEETING), MAX_MEETING_BYTES));
        for (path, limit) in copies.chain(meetings) {
            if gone.is_empty() {
                return;
            }
            match try_read_bounded(&path, limit) {
                Ok(Some(bytes)) => {
                    let named = ids_in(&bytes);
                    gone.retain(|id| !named.contains(*id));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Ok(None) | Err(_) => return,
            }
        }
        for id in gone {
            let _ = remove(&picture_path(&dir, id));
        }
    }

    /// Moves the pictures that wait for meeting `id`, whose file names
    /// `screens`, into its folder. One that the disk refuses is tried again at
    /// the next look at it. Call under the store's lock.
    pub(super) fn settle_pictures(&self, root: &Path, id: &str, screens: &[Screen]) {
        if screens.is_empty() {
            return;
        }
        // They are this meeting's now, wherever they are.
        self.forget_waiting(screens.iter().map(|screen| screen.id.as_str()));
        let (from, to) = (root.join(WAITING), root.join(id).join(SCREENS));
        if !real_dir(&from) {
            return;
        }
        for screen in screens {
            let path = picture_path(&from, &screen.id);
            if !is_file(&path) {
                continue;
            }
            #[cfg(test)]
            recovery_guard::interrupt("before a picture joins its meeting");
            if resumed_audio::own_dir(&to).is_err() {
                return;
            }
            let _ = fs::rename(path, picture_path(&to, &screen.id));
            #[cfg(test)]
            recovery_guard::interrupt("after a picture joined its meeting");
        }
    }

    /// As `settle_pictures`, after a new meeting was published from content
    /// with the screens `ids`.
    pub(super) fn settle_new_pictures(&self, id: &str, ids: &[String]) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let _guard = self.lock.lock();
        #[cfg(test)]
        recovery_guard::interrupt("before new pictures join their meeting");
        match self.open_meeting_locked(id) {
            Ok(meeting) => self.settle_pictures(root, id, &meeting.content.screens),
            // They are the meeting's all the same, and join it at the next look
            // at it. The session must not take them along when it goes.
            Err(_) => self.forget_waiting(ids.iter().map(String::as_str)),
        }
    }

    /// Meeting `id` was kept from a copy that repeats the screens of saved
    /// meetings of the same recordings, which keep their own pictures.
    pub(super) fn repeat_pictures(&self, id: &str, from: Option<&str>, recordings: &[String]) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let _guard = self.lock.lock();
        let Ok(meeting) = self.open_meeting_locked(id) else {
            return;
        };
        let to = root.join(id).join(SCREENS);
        let mut missing = meeting.content.screens;
        missing.retain(|s| s.picture.is_some() && !is_file(&picture_path(&to, &s.id)));
        if missing.is_empty() {
            return;
        }
        let listed = self.read_index_data(root).map(|data| data.meetings);
        let shares = |entry: &Summary| entry.recording_ids.iter().any(|id| recordings.contains(id));
        let others = listed.into_iter().flatten().filter(shares).map(|e| e.id);
        for other in from.map(str::to_owned).into_iter().chain(others) {
            let from = root.join(&other).join(SCREENS);
            if other == id || !valid_id(&other) || !real_dir(&from) {
                continue;
            }
            for screen in &missing {
                let target = picture_path(&to, &screen.id);
                if is_file(&target) || resumed_audio::own_dir(&to).is_err() {
                    continue;
                }
                if let Some(jpeg) = read_picture(&from, &screen.id) {
                    let _ = write_atomic(&target, jpeg.bytes());
                }
            }
        }
    }

    /// The picture of `screen` in saved meeting `id`. Nothing outside that
    /// meeting's own folder is read: both are IDs and no part of a path.
    pub(crate) fn screen_picture(&self, id: &str, screen: &str) -> Result<Jpeg, Error> {
        let root = self.root.as_deref().ok_or(Error::Off)?;
        if !valid_id(id) || !valid_id(screen) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let dir = root.join(id).join(SCREENS);
        let read = || {
            real_dir(&root.join(id))
                .then(|| read_picture(&dir, screen))
                .flatten()
        };
        read()
            .or_else(|| {
                // Its move was interrupted or refused.
                let meeting = self.open_meeting_locked(id).ok()?;
                self.settle_pictures(root, id, &meeting.content.screens);
                read()
            })
            .ok_or(Error::PictureMissing)
    }

    /// Deletes the pictures of the screens `ids`, waiting or in meeting `id`,
    /// and with `all` whatever else of them its folder holds. True if any was
    /// there. An error says whether some are gone. Call under the store's lock,
    /// before anything stops naming them.
    pub(super) fn delete_pictures(
        &self,
        root: &Path,
        id: Option<&str>,
        ids: &[String],
        all: bool,
    ) -> Result<bool, Error> {
        let own = id.map(|id| root.join(id).join(SCREENS));
        let waiting = root.join(WAITING);
        let mut any = false;
        let refused = |any, error| {
            if any {
                Error::pictures_gone(all)
            } else {
                error
            }
        };
        for dir in own.iter().chain([&waiting]).filter(|dir| real_dir(dir)) {
            for screen in ids.iter().filter(|screen| valid_id(screen)) {
                any |= remove(&picture_path(dir, screen)).map_err(|e| refused(any, e))?;
            }
        }
        if let Some(own) = own.filter(|dir| all && real_dir(dir)) {
            let (pictures, unfinished) = files_in(&own);
            for path in pictures.into_iter().map(|(_, path)| path).chain(unfinished) {
                any |= remove(&path).map_err(|e| refused(any, e))?;
            }
            let _ = fs::remove_dir(own);
        }
        self.forget_waiting(ids.iter().map(String::as_str));
        #[cfg(test)]
        recovery_guard::interrupt("after a picture is deleted");
        Ok(any)
    }

    /// At launch: finishes the moves that a crash or a refusal left, and
    /// deletes the files that nothing names. See the module's comment.
    pub(crate) fn clean_pictures(&self) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let Ok(_guard) = self.lock.lock() else {
            return;
        };
        if matches!(self.deletion_state(root), DeletionState::Stale) {
            return;
        }
        self.clean_waiting(root);
        self.clean_meeting_pictures(root);
    }

    fn clean_waiting(&self, root: &Path) {
        let dir = root.join(WAITING);
        if !real_dir(&dir) {
            return;
        }
        let Some(lock) = own_lock(&dir) else {
            return;
        };
        let (pictures, unfinished) = files_in(&dir);
        // The lock says that nobody is writing one.
        for path in unfinished {
            let _ = remove(&path);
        }
        if self
            .settle_and_find_named(root, &pictures)
            .is_some_and(|named| {
                #[cfg(test)]
                recovery_guard::interrupt("before a launch deletes a picture");
                for (id, path) in &pictures {
                    if !named.contains(id) {
                        let _ = remove(path);
                    }
                }
                true
            })
            && files_in(&dir).0.is_empty()
        {
            // A process that has just opened it sees that it is gone.
            let _ = fs::remove_file(dir.join(LOCK));
            drop(lock);
            let _ = fs::remove_dir(dir);
        }
    }

    /// Moves each of the waiting `pictures` that a listed meeting names into
    /// it, and returns what else is named. `None` if that is not known.
    fn settle_and_find_named(
        &self,
        root: &Path,
        pictures: &[(String, PathBuf)],
    ) -> Option<HashSet<String>> {
        if pictures.is_empty() {
            return Some(HashSet::new());
        }
        let copies = named_by_copies(root);
        let listed = self.read_index_data(root).ok()?.meetings;
        let mut known = copies.is_some();
        let mut all = copies.unwrap_or_default();
        for (id, folder) in meeting_folders(root)? {
            let path = folder.join(MEETING);
            let mut left = || match first_save::left_behind(&folder, MEETING, MAX_MEETING_BYTES) {
                Some(bodies) => all.extend(bodies.iter().flat_map(|body| ids_in(body))),
                None => known = false,
            };
            let bytes = match try_read_bounded(&path, MAX_MEETING_BYTES) {
                Ok(Some(bytes)) => bytes,
                // A first save that a crash interrupted has a file of another
                // name, and a later launch can put it in place.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    left();
                    continue;
                }
                Ok(None) | Err(_) => {
                    known = false;
                    continue;
                }
            };
            let sound = serde_json::from_slice::<serde::de::IgnoredAny>(&bytes).is_ok();
            if sound {
                // Changes that were never made.
                first_save::drop_unplaced(&folder, MEETING);
            }
            left();
            known &= sound;
            let held = ids_in(&bytes);
            if listed.iter().any(|entry| entry.id == id)
                && pictures.iter().any(|(picture, _)| held.contains(picture))
            {
                if let Found::Meeting(meeting) = parse_meeting(&bytes, &id) {
                    self.settle_pictures(root, &id, &meeting.content.screens);
                }
            }
            all.extend(held);
        }
        known.then_some(all)
    }

    /// Deletes the pictures in each meeting's folder that its file does not
    /// name: builds from before pictures can drop entries they cannot read. A
    /// file moves in only after its meeting names it, so what was there before
    /// that is read and is not named never will be.
    fn clean_meeting_pictures(&self, root: &Path) {
        let mut copies = None;
        for (id, folder) in meeting_folders(root).unwrap_or_default() {
            let (pictures, unfinished) = files_in(&folder.join(SCREENS));
            if pictures.is_empty() && unfinished.is_empty() {
                continue;
            }
            let Some(bytes) = read_bounded(&folder.join(MEETING), MAX_MEETING_BYTES) else {
                continue;
            };
            // A newer or damaged file may name them in its own way.
            if !matches!(parse_meeting(&bytes, &id), Found::Meeting(_)) {
                continue;
            }
            let named = ids_in(&bytes);
            let mut orphans = pictures;
            orphans.retain(|(picture, _)| !named.contains(picture));
            if !orphans.is_empty() {
                let Some(copies) = copies.get_or_insert_with(|| named_by_copies(root)) else {
                    return;
                };
                orphans.retain(|(picture, _)| !copies.contains(picture));
            }
            for (_, path) in orphans {
                let _ = remove(&path);
            }
            first_save::drop_dead(unfinished);
            let _ = fs::remove_dir(folder.join(SCREENS));
        }
    }
}

/// The IDs in every recovery copy, and in one that a crash kept from its place.
/// `None` if one cannot be read or may still be written.
fn named_by_copies(root: &Path) -> Option<HashSet<String>> {
    let left = first_save::left_behind(root, RECOVERY, MAX_RECOVERY_BYTES)?;
    let mut named: HashSet<_> = left.iter().flat_map(|body| ids_in(body)).collect();
    for path in Store::copies(root)? {
        let bytes = read_bounded(&path, MAX_RECOVERY_BYTES)?;
        serde_json::from_slice::<serde::de::IgnoredAny>(&bytes).ok()?;
        named.extend(ids_in(&bytes));
    }
    Some(named)
}

fn read_picture(dir: &Path, screen: &str) -> Option<Jpeg> {
    let path = picture_path(dir, screen);
    let bytes = (real_dir(dir) && is_file(&path))
        .then(|| read_bounded(&path, MAX_PICTURE_BYTES as u64))??;
    Jpeg::check(bytes)
}

fn open_lock(path: &Path) -> std::io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Makes sure that `held` shares the lock in `dir`. Where the disk has no
/// locks, no launch gets one alone either, so nothing is deleted.
fn share_lock(dir: &Path, held: &mut Option<Lock>) -> Result<(), Error> {
    let path = dir.join(LOCK);
    if held.is_some() && is_file(&path) {
        return Ok(());
    }
    *held = None;
    for _ in 0..3 {
        let file = open_lock(&path).map_err(|_| Error::Write)?;
        match file.try_lock_shared() {
            // A launch can remove the file before it is locked.
            Ok(()) if !is_file(&path) => {}
            // It is cleaning up, and soon done.
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Ok(()) => {
                *held = Some(Lock(file));
                return Ok(());
            }
            Err(std::fs::TryLockError::Error(_)) => return Ok(()),
        }
    }
    Err(Error::Write)
}

/// The lock in `dir`, held by nobody else.
fn own_lock(dir: &Path) -> Option<Lock> {
    let file = open_lock(&dir.join(LOCK)).ok()?;
    file.try_lock().ok()?;
    Some(Lock(file))
}
