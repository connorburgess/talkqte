//! The notebook's commands for kept meetings, plus the companion's narrow
//! `respond_to_end_prompt` action for the end-of-call dock card. The
//! companion can never list, search, read, rename or export kept meetings.
//! File work runs off the main thread.

use crate::{
    engine::{EndPrompt, EndPromptAction, EndPromptState, StaleRecoveryCopy},
    meeting_history::{
        default_title, Availability, CommitmentFilter, CommitmentId, CommitmentRecord,
        CommitmentUndo, CommitmentsListing, ConfirmCommitmentInput, Content, Error,
        KeepLineCommitmentInput, LetGo, Listing, LooseEndCitation, Meeting, MeetingRef,
        NextCallChoice, NextCallCleared, NextCallListing, Opened, Recovery, Series, SeriesListing,
        SeriesLooseEnds, SeriesReadProvenance, Store, Summary, UpdateCommitmentInput,
    },
    settings::{AfterSessionKeep, Store as SettingsStore},
    AppState,
};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{Emitter, Manager};

fn main_only<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or_else(|| "Only the notebook can use saved meetings.".into())
}

fn message(error: Error) -> String {
    error.message().into()
}

/// The meeting the current session was kept as, so later notes or meeting
/// notes can be added to it.
pub(crate) struct Keeping(Mutex<KeepingState>);

#[derive(Default)]
struct KeepingState {
    kept: Option<Kept>,
    /// The Markdown previewed from the Meetings view, held so the save
    /// dialog writes exactly what the person reviewed.
    export: Option<String>,
    /// The unsaved transcript offered for recovery now. Its copy waits on
    /// disk until it is answered.
    recovery: Option<Recovery>,
    /// How many more wait behind it.
    waiting: usize,
    offer_id: u64,
    /// A retry gets a new decision ID but can still show the previous error.
    retry_of: Option<u64>,
}

impl KeepingState {
    /// They are gone from the disk. A recovery offer needs no change. One that
    /// continues a saved meeting, is uncertain or is queued is answered from
    /// its copy on disk, which is found whichever screens it has. Any other is
    /// saved from memory (`decided_in_queue`): it is of no session or saved
    /// meeting here, and only the screens of those can be removed.
    fn forget_screens(&mut self, ids: &[String]) {
        if let Some(kept) = &mut self.kept {
            let screens = &mut kept.content.screens;
            screens.retain(|screen| !ids.contains(&screen.id));
        }
    }

    fn recovery_offer(&self, store: &Store) -> Option<RecoveryOffer> {
        self.recovery
            .as_ref()
            .filter(|r| store.can_offer(r))
            .map(|recovery| RecoveryOffer {
                offer_id: self.offer_id,
                retry_of: self.retry_of,
                started_at_ms: recovery.content.started_at_ms,
                duration_ms: recovery.content.duration_ms,
                lines: recovery.content.transcript.len(),
                continues_kept: recovery.kept_id.is_some() && !store.outlasts_its_meeting(recovery),
                uncertain_source: store.uncertain_recovery(recovery),
                waiting: self.waiting,
            })
    }

    /// Puts `recovery` on screen, and counts those behind it.
    fn show(&mut self, store: &Store, recovery: Option<Recovery>) {
        self.waiting = recovery
            .as_ref()
            .map_or(0, |offer| store.others_waiting(offer));
        self.recovery = recovery;
    }

    fn take_offer(&mut self, offer_id: u64) -> Result<Recovery, String> {
        if self.offer_id != offer_id || self.recovery.is_none() {
            return Err("This recovery offer has changed. Review the current meeting.".into());
        }
        self.offer_id += 1;
        self.retry_of = None;
        Ok(self
            .recovery
            .take()
            .expect("checked under the keeping lock"))
    }

    fn decision_pending(&self, offer_id: u64) -> bool {
        self.offer_id == offer_id + 1 && self.recovery.is_none()
    }

    fn finish_decision(&mut self, store: &Store, offer_id: u64, recovery: Recovery, failed: bool) {
        // Delete all can retire the pending decision while its worker runs.
        // A single deletion may instead revoke just this offer's parent.
        if !self.decision_pending(offer_id) {
            return;
        }
        // A refused answer is explained beside the next offer, if any.
        if failed && store.recovery_allowed(&recovery) {
            self.retry_of = Some(offer_id);
        }
        let next = if failed && store.can_offer(&recovery) {
            Some(recovery)
        } else {
            store.next_offer()
        };
        self.show(store, next);
    }
}

/// Replacement and local editing both retire a previously reviewed export,
/// including ambiguous disk/worker outcomes. A new destination needs review.
pub(crate) fn invalidate_export(app: &tauri::AppHandle) {
    app.state::<Keeping>().invalidate_export();
}
impl Keeping {
    pub(crate) fn source_for_session(&self, session: u64) -> Result<Option<String>, String> {
        let keeping = self
            .0
            .lock()
            .map_err(|_| "Saved meetings are unavailable.")?;
        Ok(keeping
            .kept
            .as_ref()
            .filter(|k| k.session == session)
            .map(|k| k.id.clone()))
    }

    pub(crate) fn set_export(&self, markdown: String) {
        if let Ok(mut keeping) = self.0.lock() {
            keeping.export = Some(markdown);
        }
    }
    pub(crate) fn reviewed_export(&self) -> Result<String, &'static str> {
        self.0
            .lock()
            .map_err(|_| "Saved meetings are unavailable.")?
            .export
            .clone()
            .ok_or("Review the export before choosing a destination.")
    }
    pub(crate) fn invalidate_export(&self) {
        if let Ok(mut keeping) = self.0.lock() {
            keeping.export = None;
        }
    }
}

/// After kept meeting `id` was deleted: forgets it as this session's kept
/// meeting and any reviewed export, and lets go of a recovered transcript
/// offered at launch that continues it. That offer holds the deleted
/// meeting's whole transcript, and keeping it would write the meeting back,
/// so it goes with the meeting, its recording and its matching checkpoint.
/// The next one waiting, if any, takes its place.
fn forget_deleted_meeting_in(store: &Store, keeping: &Keeping, id: &str) {
    let Ok(mut keeping) = keeping.0.lock() else {
        return;
    };
    if keeping.kept.as_ref().is_some_and(|kept| kept.id == id) {
        keeping.kept = None;
    }
    keeping.export = None;
    // Nothing on screen, or an answer still being carried out.
    let Some(offer) = keeping.recovery.take() else {
        return;
    };
    if offer.kept_id.as_deref() == Some(id) || !store.not_deleted(&offer) {
        finish_recovery_offer(store, &offer, None);
        keeping.offer_id += 1;
        keeping.retry_of = None;
        let next = store.next_offer();
        keeping.show(store, next);
    } else {
        keeping.show(store, Some(offer));
    }
}

/// Why a kept meeting cannot be deleted now. A live session that continues
/// a kept meeting would save its earlier part again, and its recording
/// folder sits beside the kept meetings, so deletion waits for Stop.
pub(crate) const DELETE_WHILE_LIVE: &str = "Delete meetings when no live session is running.";

/// Runs `delete` unless a live session is starting, running or still
/// finishing, as Reset settings does. The session lock is held throughout,
/// so a session cannot start while meetings are being deleted.
fn unless_live<T>(
    store: &Store,
    state: &AppState,
    deleted: Option<&str>,
    delete: impl FnOnce() -> Result<T, Error>,
) -> Result<T, String> {
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    if runtime.live_session_open() {
        return Err(DELETE_WHILE_LIVE.into());
    }
    let result = delete().map_err(message)?;
    runtime.engine.forget_stored_text(deleted);
    if runtime.engine.delete_notes_source(deleted) {
        runtime.export = None;
    }
    let continued = runtime
        .engine
        .resumed_kept()
        .is_some_and(|(id, _)| deleted.is_none_or(|target| id == target));
    let removed = store.deleted_recording(runtime.engine.recording_id());
    if continued || removed {
        runtime.export = None;
        runtime.end_prompt = None;
        // The person's own waiting notes are no part of any saved meeting:
        // home shows them now, a continuation's answer or next start later.
        runtime.prepared = None;
        runtime.pending_calendar_title = None;
        if continued && !removed {
            runtime.engine.retire_continuation(deleted);
        } else {
            runtime.reset_to_notebook_home()?;
        }
        runtime.engine.state.cleared_working_copy = Some(runtime.engine.state.revision);
        // A save still on its way for the deleted text is refused.
        runtime.engine.state.text += 1;
    }
    Ok(result)
}

/// Deletes one kept meeting's files, refused during a live session.
fn delete_meeting_in(store: &Store, state: &AppState, id: &str) -> Result<(), String> {
    unless_live(store, state, Some(id), || store.delete(id))
}

/// Deletes every kept meeting's files, refused during a live session.
fn delete_all_in(
    store: &Store,
    state: &AppState,
    keeping: &Keeping,
    prepared: Option<&crate::prepared_meetings::Store>,
) -> Result<usize, String> {
    let count = unless_live(store, state, None, || {
        // Invalidate even a launch offer whose checkpoint was replaced.
        // No pending answer may publish between deletion and retirement.
        let mut keeping = keeping.0.lock().map_err(|_| Error::Unreadable)?;
        let count = store.delete_all()?;
        keeping.kept = None;
        keeping.export = None;
        keeping.offer_id += 1;
        keeping.recovery = None;
        Ok(count)
    })?;
    if let Some(prepared) = prepared {
        let _ = prepared.clear();
    }
    Ok(count)
}

/// Finish only the launch offer that was answered or deleted.
fn finish_recovery_offer(store: &Store, recovery: &Recovery, saved_id: Option<&str>) {
    if let Some(audio) = &recovery.recording {
        if let Some(id) = saved_id {
            crate::recording_lifecycle::attach_recovered(store, recovery, audio, id);
        } else {
            crate::recording_lifecycle::discard_recovered(store, audio);
        }
    }
    store.clear_answered_recovery(recovery, saved_id.is_some());
}

struct Kept {
    // Only the ended session knows whether it tried to attach audio.
    audio_save_error: Option<&'static str>,
    session: u64,
    id: String,
    title: String,
    include_application: bool,
    content: Content,
}

impl Keeping {
    /// Whether `session` has been kept as a saved meeting, or has written
    /// its lines into the one it resumed. If that can't be read, the answer
    /// is no.
    pub(crate) fn kept_from(&self, session: u64) -> bool {
        self.0.lock().is_ok_and(|keeping| {
            keeping
                .kept
                .as_ref()
                .is_some_and(|kept| kept.session == session)
        })
    }

    /// As a stop leaves it once `session` is saved as meeting `id`.
    #[cfg(test)]
    pub(crate) fn kept_as(session: u64, id: &str, content: Content) -> Self {
        let keeping = Self::default();
        keeping.0.lock().unwrap().kept = Some(Kept {
            audio_save_error: None,
            session,
            id: id.into(),
            title: "Fictional meeting".into(),
            include_application: false,
            content,
        });
        keeping
    }
}

impl Default for Keeping {
    fn default() -> Self {
        Self(Mutex::new(KeepingState::default()))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionKept {
    #[serde(skip_serializing_if = "Option::is_none")]
    audio_save_error: Option<&'static str>,
    id: String,
    title: String,
    /// The session's notes, meeting notes or transcript changed since it
    /// was kept, so an update would add something.
    changed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    deleted_continuation: bool,
    availability: Availability,
    /// Latest diagnostic-bearing completed content/recovery write, not the
    /// selected meeting. Failed primary writes leave the previous outcome.
    #[serde(skip_serializing_if = "Option::is_none")]
    cue_outcome_history_issue: Option<crate::cue_outcome_history::Issue>,
    after_session_keep: AfterSessionKeep,
    auto_prior_context: bool,
    /// Where kept meetings are written, as Settings shows it
    /// (`platform::shown_folder`); absent when nothing is kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    /// The current session's number, so a choice in the notebook (Not this
    /// one) applies to that session only.
    session: u64,
    /// The ended session's kept meeting, if the person kept it or it was
    /// auto-saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    kept: Option<SessionKept>,
    /// The ended session's save failed, and a copy of it waits on disk.
    copy_waits: bool,
    /// The ended session continues a saved meeting that lacks the new part.
    updates_saved: bool,
    /// An unsaved transcript from a session that did not end normally
    /// (a crash, or a quit mid-meeting), offered for recovery.
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<RecoveryOffer>,
}

/// What the notebook shows about a recoverable transcript: never its words.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecoveryOffer {
    offer_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_of: Option<u64>,
    started_at_ms: u64,
    duration_ms: u64,
    lines: usize,
    /// It continues a kept meeting, which recovery would update.
    continues_kept: bool,
    uncertain_source: bool,
    /// How many more unsaved meetings wait to be offered after this one.
    waiting: usize,
}

pub(crate) fn manage(app: &tauri::App) {
    let store = Store::for_app(app.handle());
    // At launch, every recovery copy on disk is from an earlier run.
    let mode = app
        .try_state::<SettingsStore>()
        .map(|settings| settings.saved().after_session_keep)
        .unwrap_or_default();
    let keeping = keeping_at_launch(&store, mode);
    app.manage(store);
    app.manage(keeping);
    app.manage(crate::saved_meeting_notes::SavedNotes::default());
}

fn keeping_at_launch(store: &Store, mode: AfterSessionKeep) -> Keeping {
    let mut keeping = KeepingState::default();
    let recovery = recovery_at_launch(store, mode);
    keeping.show(store, recovery);
    Keeping(Mutex::new(keeping))
}

/// The unsaved meeting an earlier run left to decide on, if any. Recordings
/// it left without one are deleted.
fn recovery_at_launch(store: &Store, mode: AfterSessionKeep) -> Option<Recovery> {
    store.finish_saved_recoveries();
    store.drop_every_superseded();
    let recovery = store.next_offer();
    store.settle_parts_after_recovery(mode == AfterSessionKeep::Off);
    crate::recording_lifecycle::clean_at_launch(
        store,
        recovery
            .as_ref()
            .and_then(|recovery| recovery.recording.as_ref())
            .map(|audio| audio.folder.as_str()),
    );
    recovery
}

/// Same recovery offer ownership as manage(), with no application-path lookup
/// or launch cleanup outside the host's already-validated synthetic Store.
#[cfg(feature = "native-acceptance-host")]
pub(crate) fn manage_acceptance(app: &tauri::AppHandle) {
    let store = app.state::<Store>();
    app.manage(keeping_at_launch(&store, AfterSessionKeep::Ask));
    app.manage(crate::saved_meeting_notes::SavedNotes::default());
}

#[cfg(feature = "native-acceptance-host")]
pub(crate) fn acceptance_checkpoint(app: &tauri::AppHandle) {
    if app.state::<SettingsStore>().saved().after_session_keep == AfterSessionKeep::Off {
        return;
    }
    if let Ok(runtime) = app.state::<AppState>().0.lock() {
        write_recovery(&app.state::<Store>(), &runtime.engine);
    }
}

/// A fixed unavailable auxiliary fixture, retaining primary content and using
/// the SAME recovery Store/status outcome. Never enabled in Off mode.
#[cfg(feature = "native-acceptance-host")]
pub(crate) fn acceptance_issue(app: &tauri::AppHandle) -> Result<(), String> {
    if app.state::<SettingsStore>().saved().after_session_keep == AfterSessionKeep::Off {
        return Err("Off mode forbids a persisted fixture.".into());
    }
    let mut recovery = {
        let state = app.state::<AppState>();
        let runtime = state
            .0
            .lock()
            .map_err(|_| "Synthetic runtime unavailable.")?;
        recovery_of(&runtime.engine).ok_or("No synthetic primary content.")?
    };
    recovery.content.cue_outcome_history = Some(crate::cue_outcome_history::History::unavailable(
        crate::cue_outcome_history::Issue::Limit,
    ));
    app.state::<Store>()
        .write_recovery(&recovery)
        .map_err(message)?;
    Ok(())
}

/// The companion's snapshot, with whether its stop card can offer a save.
pub(crate) fn companion_snapshot(
    app: &tauri::AppHandle,
    runtime: &crate::Runtime,
) -> crate::engine::CueSnapshot {
    let mut snapshot = runtime.cue_snapshot();
    if let Some(store) = app.try_state::<Store>() {
        mark_unsaveable(&store, &mut snapshot);
    }
    snapshot
}

fn mark_unsaveable(store: &Store, snapshot: &mut crate::engine::CueSnapshot) {
    if let Some(prompt) = &mut snapshot.call_end_prompt {
        prompt.cannot_save = store.availability() != Availability::On;
    }
}

/// Runs `work` with the store on a blocking thread.
async fn blocking<R: tauri::Runtime, T: Send + 'static>(
    app: &tauri::AppHandle<R>,
    work: impl FnOnce(&Store) -> T + Send + 'static,
) -> Result<T, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || work(&app.state::<Store>()))
        .await
        .map_err(|_| "Saved meetings are unavailable.".to_string())
}

#[tauri::command]
pub(crate) fn meeting_history_status(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    store: tauri::State<Store>,
    keeping: tauri::State<Keeping>,
) -> Result<Status, String> {
    main_only(&window)?;
    let runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    let keeping = keeping
        .0
        .lock()
        .map_err(|_| "Saved meetings are unavailable.")?;
    let session = runtime.engine.history_session();
    let after_session_keep = app
        .try_state::<SettingsStore>()
        .map_or(AfterSessionKeep::Auto, |settings| {
            settings.saved().after_session_keep
        });
    let auto_prior_context = !crate::settings::lab_run()
        && app
            .try_state::<SettingsStore>()
            .is_none_or(|settings| settings.saved().auto_prior_context);
    let kept = keeping
        .kept
        .as_ref()
        .filter(|kept| kept.session == session)
        .map(|kept| SessionKept {
            // Opening the meeting can have moved the audio since.
            audio_save_error: kept.audio_save_error.filter(|error| {
                *error != crate::recording_lifecycle::AUDIO_WAITS || store.audio_waits(&kept.id)
            }),
            id: kept.id.clone(),
            title: kept.title.clone(),
            changed: runtime
                .engine
                .keepable_meeting(kept.include_application)
                .is_some_and(|now| now != kept.content),
        });
    let (copy_waits, updates_saved) = if kept.is_none() {
        ended_unsaved(&store, &runtime.engine)
    } else {
        (false, false)
    };
    let recovery = keeping.recovery_offer(&store);
    let folder = store.folder().map(|folder| {
        let path = app.path();
        crate::platform::shown_folder(
            folder,
            path.home_dir().ok().as_deref(),
            path.data_dir().ok().as_deref(),
            cfg!(windows),
        )
    });
    Ok(Status {
        deleted_continuation: runtime.engine.deleted_continuation(),
        availability: store.availability(),
        cue_outcome_history_issue: store.cue_outcome_history_issue(),
        after_session_keep,
        auto_prior_context,
        folder,
        session,
        kept,
        copy_waits,
        updates_saved,
        recovery,
    })
}

/// For a session that is not saved: whether it ended with a copy waiting on
/// disk after a failed save, and whether it continues a saved meeting.
fn ended_unsaved(store: &Store, engine: &crate::engine::Engine) -> (bool, bool) {
    if engine.state.status != crate::engine::Status::Ended {
        return (false, false);
    }
    let ids = meeting_ids(engine);
    let updates_saved = engine.resumed_kept().is_some();
    // Asked at every edit: the disk is read only after a failed save.
    let failed = updates_saved || store.save_outstanding(&ids);
    (failed && store.ended_waits(&ids), updates_saved)
}

/// The recording IDs of `engine`'s meeting, or of its new part alone when the
/// meeting it continued was deleted.
fn meeting_ids(engine: &crate::engine::Engine) -> Vec<String> {
    engine
        .capture_ids()
        .unwrap_or_else(|| vec![engine.recording_id().to_owned()])
}

#[tauri::command]
pub(crate) fn set_after_session_keep(
    window: tauri::WebviewWindow,
    store: tauri::State<SettingsStore>,
    mode: AfterSessionKeep,
) -> Result<(), String> {
    main_only(&window)?;
    store.record(|settings| settings.after_session_keep = mode);
    Ok(())
}

#[tauri::command]
pub(crate) async fn set_auto_prior_context(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    store: tauri::State<'_, SettingsStore>,
    enabled: bool,
) -> Result<(), String> {
    main_only(&window)?;
    if crate::settings::lab_run() {
        return Err("Auto prior context is not available in lab runs.".into());
    }
    store.record(|settings| settings.auto_prior_context = enabled);
    crate::refresh_auto_prior_context(&app).await;
    Ok(())
}

/// Why the ended session was not written over its saved meeting, and what the
/// person can do where they are told.
fn update_refused(error: Error) -> String {
    match error {
        Error::Revision => "The saved meeting has been changed since, so it was left as it is. Copy your text from here to keep it, or return to Notebook and discard your changes.".into(),
        other => message(other),
    }
}

/// Saved meeting `id`, or the copy that waits, now holds the session's notes
/// and focus.
fn text_stored(engine: &mut crate::engine::Engine, id: &str, content: &Content) {
    engine.text_stored(
        Some(id.to_owned()),
        content.notes.clone(),
        content.focus.clone(),
    );
}

fn own_text(content: &Content) -> (String, Vec<String>) {
    (content.notes.clone(), content.focus.clone())
}

/// Adds what was changed in an ended session's notes and focus after it was
/// saved to its saved meeting, once a start has replaced them, or once a
/// resume of that meeting has heard nothing.
pub(crate) fn keep_last_edits(app: &tauri::AppHandle, runtime: &mut crate::Runtime) {
    let Some(edits) = runtime.engine.take_last_edits() else {
        return;
    };
    let (Some(store), Some(keeping)) = (app.try_state::<Store>(), app.try_state::<Keeping>())
    else {
        return;
    };
    if keep_last_edits_in(&store, &keeping, &mut runtime.engine, edits) {
        let _ = app.emit_to("main", "meeting-history:changed", ());
    }
}

/// Whether anything was written: only over the notes and focus this session
/// itself stored last. It never saves a meeting that is not saved, and only a
/// field the person emptied is written blank.
fn keep_last_edits_in(
    store: &Store,
    keeping: &Keeping,
    engine: &mut crate::engine::Engine,
    edits: crate::engine::LastEdits,
) -> bool {
    let Ok(mut keeping) = keeping.0.lock() else {
        return false;
    };
    let kept = keeping
        .kept
        .as_mut()
        .filter(|kept| kept.session == edits.session);
    let resumed = edits
        .resumed
        .and_then(|text| Some((text.meeting?, (text.notes, text.focus))));
    let Some((id, stored)) = resumed.or_else(|| {
        let kept = kept.as_ref()?;
        Some((kept.id.clone(), own_text(&kept.content)))
    }) else {
        return false;
    };
    let text = (
        edits.notes.unwrap_or_else(|| stored.0.clone()),
        edits.focus.unwrap_or_else(|| stored.1.clone()),
    );
    if text == stored
        || (store.replace_own_text(&id, &stored, &text).is_err()
            && !store.holds_own_text(&id, &text))
    {
        return false;
    }
    if let Some(kept) = kept {
        kept.content.notes.clone_from(&text.0);
        kept.content.focus.clone_from(&text.1);
    }
    engine.last_edits_stored(&id, text.0, text.1);
    true
}

// Generation, successful publication and deletion are serialized by the
// runtime lock. Never await, read a key or contact a provider under it.
// The engine generation exists before the first save. Reject an old worker
// rather than binding its saved ID to a replacement session.
#[allow(clippy::too_many_arguments)]
fn publish_session(
    runtime: &mut crate::Runtime,
    keeping: &Keeping,
    store: &Store,
    notes: &crate::saved_meeting_notes::SavedNotes,
    session: u64,
    title: &str,
    include_application: bool,
    mut content: Content,
    allowance: crate::notes_allowance::Allowance,
    attach: impl FnOnce(&str, &Content) -> Option<&'static str>,
) -> Result<(Summary, Option<&'static str>), Error> {
    if runtime.engine.history_session() != session
        || runtime.engine.state.status != crate::engine::Status::Ended
        || runtime.engine.state.meeting_notes == crate::meeting_notes::Phase::Deleted
        || runtime.engine.resumed_kept().is_some()
        || runtime.engine.capture_ids().as_ref() != Some(&content.recording_ids)
    {
        return Err(Error::Revision);
    }
    // The caller let go of the runtime lock after it copied `content`.
    runtime.engine.drop_removed_screens(&mut content);
    let mut current = keeping.0.lock().map_err(|_| Error::Unreadable)?;
    if current.kept.as_ref().is_some_and(|k| k.session == session) {
        return Err(Error::Revision);
    }
    let summary = store
        .keep_with_publication(title, content.clone(), |id| {
            notes.publication(id, allowance)
        })
        .inspect_err(|_| store.save_failed(&content.recording_ids))?;
    // Finish under the same runtime and Keeping locks as publication. A new
    // session cannot start, and any periodic write has already finished.
    let audio_save_error = attach(&summary.id, &content);
    store.clear_published_checkpoint(&content);
    runtime.engine.bind_notes_source(Some(summary.id.clone()));
    text_stored(&mut runtime.engine, &summary.id, &content);
    current.kept = Some(Kept {
        audio_save_error,
        session,
        id: summary.id.clone(),
        title: summary.title.clone(),
        include_application,
        content,
    });
    Ok((summary, audio_save_error))
}

/// What to tell the person about a save that failed. `waits`: the whole
/// meeting is in the recovery file, which outlasts this session.
fn not_saved(error: Error, waits: bool) -> String {
    let error = match error {
        Error::Write if waits => "The meeting could not be saved.",
        error => error.message(),
    };
    if !waits {
        return error.into();
    }
    format!(
        "{error} {}",
        concat!(
            "It waits on ",
            crate::platform::this_device!(),
            ", with any audio, and TalkQTE will offer it again."
        )
    )
}

/// Keeps the ended session with its audio: at Stop, or when the person asks.
/// If that fails, whatever the setting, the whole meeting waits as an offer.
/// Returns what to tell the person.
#[allow(clippy::too_many_arguments)]
fn keep_session(
    runtime: &mut crate::Runtime,
    keeping: &Keeping,
    store: &Store,
    notes: &crate::saved_meeting_notes::SavedNotes,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    session: u64,
    title: &str,
    include_application: bool,
    content: Content,
    allowance: crate::notes_allowance::Allowance,
) -> Result<(Summary, Option<&'static str>), String> {
    if runtime.engine.history_session() == session
        && runtime.engine.state.status == crate::engine::Status::Ended
    {
        name_recording_first(store, recordings, &runtime.engine);
    }
    publish_session(
        runtime,
        keeping,
        store,
        notes,
        session,
        title,
        include_application,
        content,
        allowance,
        |id, content| {
            crate::recording_lifecycle::attach_in(recordings, store, session, id, content)
        },
    )
    .map_err(|error| {
        // A session replaced or already kept meanwhile has nothing to write.
        let waits =
            error != Error::Revision && leave_waiting(store, recordings, &mut runtime.engine);
        not_saved(error, waits)
    })
}

/// Keeps only the lines heard since a meeting that was deleted meanwhile.
fn keep_new_transcript(
    store: &Store,
    state: &AppState,
    keeping: &Keeping,
    notes: &crate::saved_meeting_notes::SavedNotes,
    expected: &str,
) -> Result<Summary, String> {
    let mut runtime = state.0.lock().map_err(|_| message(Error::Unreadable))?;
    let session = runtime.engine.history_session();
    if session.to_string() != expected {
        return Err(message(Error::Revision));
    }
    let content = runtime
        .engine
        .new_transcript_only()
        .ok_or_else(|| message(Error::Revision))?;
    let mut current = keeping.0.lock().map_err(|_| message(Error::Unreadable))?;
    if current.kept.as_ref().is_some_and(|k| k.session == session) {
        return Err(message(Error::Revision));
    }
    let allowance = runtime.engine.meeting_notes().allowance();
    let summary = store
        .keep_with_publication(
            &default_title(content.started_at_ms),
            content.clone(),
            |id| notes.publication(id, allowance),
        )
        .map_err(|error| {
            store.save_failed(&content.recording_ids);
            let copy = Recovery {
                title: None,
                kept_id: None,
                content: content.clone(),
                recording: None,
            };
            not_saved(error, store.write_recovery(&copy).is_ok())
        })?;
    runtime.engine.mark_detached_saved();
    runtime.engine.bind_notes_source(Some(summary.id.clone()));
    text_stored(&mut runtime.engine, &summary.id, &content);
    current.kept = Some(Kept {
        audio_save_error: None,
        session,
        id: summary.id.clone(),
        title: summary.title.clone(),
        include_application: false,
        content,
    });
    Ok(summary)
}

/// Notebook home, with anything the person has to know about the way there.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Home {
    #[serde(flatten)]
    copy: crate::WorkingCopy,
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<&'static str>,
}

/// Returns the ended session to Notebook home. `discard` is the person's
/// confirmed Discard; without it, nothing was asked.
pub(crate) fn go_home_in(
    runtime: &mut crate::Runtime,
    store: Option<&Store>,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    discard: bool,
) -> Result<Home, String> {
    use crate::recording_lifecycle::DiscardRefused;
    runtime.may_go_home()?;
    let mut notice = None;
    if let Some(store) = store {
        let engine = &runtime.engine;
        let how = if discard {
            LetGo::Discarded
        } else {
            LetGo::Left
        };
        // Before the session goes, so a refused Discard can be tried again.
        let checked = crate::recording_lifecycle::let_go_in(
            recordings,
            store,
            engine.history_session(),
            &meeting_ids(engine),
            how,
        )
        .map_err(|refused| match refused {
            DiscardRefused::Whole => {
                "This meeting could not be discarded, so nothing was closed. Try again."
            }
            DiscardRefused::AudioGone => {
                "The audio was deleted, but the transcript could not be. Try again."
            }
        })?;
        notice = (!checked).then_some(
            "Discarded. TalkQTE could not check for older copies, so one may be offered again.",
        );
    }
    let copy = runtime.reset_to_notebook_home()?;
    Ok(Home { copy, notice })
}

/// Keeps the session that just ended, under `title`. The application's
/// name only with `include_application`.
#[tauri::command]
pub(crate) async fn keep_meeting_in_history(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    title: String,
    include_application: bool,
    new_transcript_session: Option<String>,
) -> Result<Summary, String> {
    main_only(&window)?;
    if let Some(expected) = new_transcript_session {
        let worker = app.clone();
        return blocking(&app, move |store| {
            keep_new_transcript(
                store,
                &worker.state::<AppState>(),
                &worker.state::<Keeping>(),
                &worker.state::<crate::saved_meeting_notes::SavedNotes>(),
                &expected,
            )
        })
        .await?;
    }
    let (session, kept) = {
        let state = app.state::<AppState>();
        let runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
        let session = runtime.engine.history_session();
        if runtime.engine.resumed_kept().is_some() {
            (session, None)
        } else {
            let kept = runtime
                .engine
                .keepable_with_allowance(include_application)
                .ok_or("Only a live session that has ended, with a transcript, can be saved.")?;
            (session, Some(kept))
        }
    };
    {
        let keeping = app.state::<Keeping>();
        let keeping = keeping
            .0
            .lock()
            .map_err(|_| "Saved meetings are unavailable.")?;
        if keeping
            .kept
            .as_ref()
            .is_some_and(|kept| kept.session == session)
        {
            return Err("This meeting is already saved.".into());
        }
    }
    let worker = app.clone();
    let Some((content, allowance)) = kept else {
        let result = blocking(&app, move |store| {
            retry_resumed_update(
                store,
                &worker.state::<AppState>(),
                &worker.state::<Keeping>(),
                crate::recording_lifecycle::state(),
                session,
            )
        })
        .await?;
        if result.is_ok() {
            drop_prepared_after_keep(&app, session);
        }
        if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
            if result.is_ok()
                && runtime
                    .end_prompt
                    .as_ref()
                    .is_some_and(|prompt| prompt.session == session)
            {
                runtime.end_prompt = None;
            }
            crate::publish(&app, &mut runtime);
        }
        // Also when it was refused: the meeting can have been deleted.
        let _ = app.emit_to("main", "meeting-history:changed", ());
        crate::companion::refresh(&app);
        return result;
    };
    let (summary, _) = blocking(&app, move |store| {
        let state = worker.state::<AppState>();
        let mut runtime = state.0.lock().map_err(|_| message(Error::Unreadable))?;
        keep_session(
            &mut runtime,
            &worker.state::<Keeping>(),
            store,
            &worker.state::<crate::saved_meeting_notes::SavedNotes>(),
            crate::recording_lifecycle::state(),
            session,
            &title,
            include_application,
            content,
            allowance,
        )
    })
    .await??;
    // The saved meeting holds the session's notes now; only then does
    // a prepared calendar meeting drop them.
    drop_prepared_after_keep(&app, session);
    if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
        if runtime
            .end_prompt
            .as_ref()
            .is_some_and(|prompt| prompt.session == session)
        {
            runtime.end_prompt = None;
            crate::publish(&app, &mut runtime);
        }
    }
    crate::companion::refresh(&app);
    Ok(summary)
}

/// Saved meeting `id` now holds the notes and focus of `content`, and all of
/// it if the update succeeded, with `updated`.
fn update_held(
    state: &AppState,
    keeping: &Keeping,
    session: u64,
    id: &str,
    mut content: Content,
    updated: Option<&Summary>,
) {
    // Both locks, in their usual order, so no screen is removed in between.
    let mut runtime = state.0.lock().ok();
    if let Some(runtime) = &mut runtime {
        if runtime.engine.history_session() == session {
            text_stored(&mut runtime.engine, id, &content);
            // One can have been removed since `content` was copied. The saved
            // meeting's own list decided what the update wrote.
            runtime.engine.drop_removed_screens(&mut content);
        }
    }
    let Ok(mut keeping) = keeping.0.lock() else {
        return;
    };
    if let Some(kept) = keeping.kept.as_mut().filter(|kept| kept.id == id) {
        match updated {
            Some(summary) => {
                kept.title = summary.title.clone();
                kept.content = content;
            }
            // It holds this text all the same: a retry must know it.
            None => (kept.content.notes, kept.content.focus) = own_text(&content),
        }
    }
}

/// Adds the session's later changes (notes, meeting notes kept after it
/// ended, echo answers) to the meeting it was kept as.
#[tauri::command]
pub(crate) async fn update_kept_session_meeting(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Summary, String> {
    main_only(&window)?;
    let (id, include_application, session, before) = {
        let keeping = app.state::<Keeping>();
        let keeping = keeping
            .0
            .lock()
            .map_err(|_| "Saved meetings are unavailable.")?;
        let kept = keeping.kept.as_ref().ok_or(message(Error::Missing))?;
        (
            kept.id.clone(),
            kept.include_application,
            kept.session,
            own_text(&kept.content),
        )
    };
    let content = {
        let state = app.state::<AppState>();
        let runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
        if runtime.engine.history_session() != session {
            return Err("A new session has started; the saved meeting stays as it was.".into());
        }
        runtime
            .engine
            .keepable_meeting(include_application)
            .ok_or("This session can no longer be saved.")?
    };
    let stored = content.clone();
    let target = id.clone();
    // Written without the session lock, so a start may add newer last edits
    // first: then this older copy is refused.
    let (result, held) = blocking(&app, move |store| {
        let text = own_text(&stored);
        let result = store.update_unless_changed(&target, &before, stored);
        let held = result.is_ok() || store.holds_own_text(&target, &text);
        (result, held)
    })
    .await?;
    if held {
        let (state, keeping) = (app.state::<AppState>(), app.state::<Keeping>());
        update_held(
            &state,
            &keeping,
            session,
            &id,
            content,
            result.as_ref().ok(),
        );
    }
    // The saved meeting's lines may have changed (an echo answer does that),
    // so every page that holds words from it must read it again. Said here
    // and not left to the page that asked: that page says nothing when its
    // next step fails.
    if result.is_ok() {
        let _ = app.emit_to("main", "meeting-history:changed", ());
    }
    result.map_err(update_refused)
}

#[tauri::command]
pub(crate) async fn kept_meetings(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    query: Option<String>,
) -> Result<Listing, String> {
    main_only(&window)?;
    blocking(&app, move |store| store.list(query.as_deref())).await
}

#[tauri::command]
pub(crate) async fn open_kept_meeting(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
) -> Result<Opened, String> {
    main_only(&window)?;
    blocking(&app, move |store| store.open_for_page(&id))
        .await?
        .map_err(message)
}

/// Reads kept meeting `id`'s audio, which first moves in any that waits. The
/// ended session's own notice is asked for again once nothing does.
async fn reading_audio<T: Send + 'static>(
    app: &tauri::AppHandle,
    id: String,
    read: impl FnOnce(&Store, &str) -> T + Send + 'static,
) -> Result<T, String> {
    let (found, moved) = blocking(app, move |store| {
        let waited = store.audio_waits(&id);
        let found = read(store, &id);
        (found, waited && !store.audio_waits(&id))
    })
    .await?;
    if moved {
        let _ = app.emit_to("main", "meeting-history:changed", ());
    }
    Ok(found)
}

/// One part of a kept meeting's local audio recording, for the player:
/// where it starts in the meeting and how long each track is. No path.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AudioPart {
    part: usize,
    offset_ms: u64,
    tracks: Vec<AudioTrack>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AudioTrack {
    track: crate::audio_recording::Track,
    duration_ms: u64,
}

/// The parts of kept meeting `id`'s local audio recording; empty without one.
#[tauri::command]
pub(crate) async fn kept_meeting_audio_parts(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
) -> Result<Vec<AudioPart>, String> {
    main_only(&window)?;
    reading_audio(&app, id, listed_audio).await
}

/// In the order they start, which the player relies on. `part` is still the
/// place in `Store::audio_parts`, which `kept_meeting_audio` reads by: a part
/// that joins later goes last there, so numbers already handed out stay right.
fn listed_audio(store: &Store, id: &str) -> Vec<AudioPart> {
    let mut parts: Vec<_> = store
        .audio_parts(id)
        .into_iter()
        .enumerate()
        .map(|(part, (dir, manifest))| AudioPart {
            part,
            offset_ms: manifest.offset_ms,
            tracks: manifest
                .tracks
                .into_iter()
                .filter(|(track, _)| dir.join(track.file()).is_file())
                .map(|(track, info)| AudioTrack {
                    track,
                    duration_ms: info.duration_ms,
                })
                .collect(),
        })
        .collect();
    parts.sort_by_key(|part| part.offset_ms);
    parts
}

/// Where the parts of a kept meeting start that were recorded but do not
/// play. Both are empty with recording off.
#[derive(Serialize)]
pub(crate) struct UnplayedAudio {
    /// Not saved, for good.
    lost: Vec<u64>,
    /// Safe on disk, and moved into the meeting by a later try.
    waiting: Vec<u64>,
}

/// The parts of kept meeting `id`'s recording that are lost or still wait.
#[tauri::command]
pub(crate) async fn kept_meeting_missing_audio(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
) -> Result<UnplayedAudio, String> {
    main_only(&window)?;
    reading_audio(&app, id, |store, id| UnplayedAudio {
        waiting: store.waiting_audio(id),
        lost: store.missing_audio(id),
    })
    .await
}

/// The largest track the player is handed at once: far beyond a long
/// meeting at about 11 MB an hour.
const MAX_TRACK_BYTES: u64 = 256 * 1024 * 1024;

/// One track of one part of kept meeting `id`'s local audio recording, as
/// bytes for the notebook's player only. Never a path, a URL or an export.
#[tauri::command]
pub(crate) async fn kept_meeting_audio(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    part: usize,
    track: crate::audio_recording::Track,
) -> Result<tauri::ipc::Response, String> {
    main_only(&window)?;
    let bytes = blocking(&app, move |store| {
        let (dir, manifest) = store.audio_parts(&id).into_iter().nth(part)?;
        manifest.tracks.get(&track)?;
        let path = dir.join(track.file());
        let size = std::fs::metadata(&path).ok()?.len();
        (size <= MAX_TRACK_BYTES).then(|| std::fs::read(path).ok())?
    })
    .await?
    .ok_or(concat!(
        "This meeting's audio is not on ",
        crate::platform::this_device!(),
        "."
    ))?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// The picture of a shared screen in kept meeting `id`, as bytes for the
/// notebook's review only. Never a path or a URL.
#[tauri::command]
pub(crate) async fn kept_screen_picture(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    screen: String,
) -> Result<tauri::ipc::Response, String> {
    main_only(&window)?;
    let jpeg = blocking(&app, move |store| store.screen_picture(&id, &screen))
        .await?
        .map_err(message)?;
    Ok(tauri::ipc::Response::new(jpeg.into_bytes()))
}

/// Saves that picture where the person chooses. False if they chose nothing.
#[tauri::command]
pub(crate) async fn save_kept_screen_picture(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    screen: String,
) -> Result<bool, String> {
    main_only(&window)?;
    let jpeg = blocking(&app, move |store| store.screen_picture(&id, &screen))
        .await?
        .map_err(message)?;
    tauri::async_runtime::spawn_blocking(move || -> Result<bool, String> {
        use tauri_plugin_dialog::DialogExt;
        let Some(file) = app
            .dialog()
            .file()
            .add_filter("JPEG", &["jpg"])
            .set_file_name("talkqte-screen.jpg")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file
            .into_path()
            .map_err(|_| "Choose a local file destination.")?;
        save_picture(&path, &jpeg)?;
        Ok(true)
    })
    .await
    .map_err(|_| "Could not open the save dialog.")?
}

fn save_picture(
    path: &std::path::Path,
    jpeg: &crate::screen_pictures::Jpeg,
) -> Result<(), &'static str> {
    use crate::export_file::{write_bytes, FULL};
    write_bytes(path, jpeg.bytes()).map_err(|error| match error {
        FULL => {
            "There is not enough space to save the picture. Free some space or choose another disk."
        }
        other => other,
    })
}

/// Explicit local-only edit, scoped to the revision the person reviewed.
#[tauri::command]
pub(crate) async fn edit_kept_meeting_notes(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    revision: u64,
    edit: Option<String>,
) -> Result<Meeting, String> {
    main_only(&window)?;
    let result = blocking(&app, move |store| {
        store.edit_meeting_notes(&id, revision, edit)
    })
    .await?;
    // Any prepared export is stale even after an ambiguous index-commit failure.
    invalidate_export(&app);
    result.map_err(message)
}

/// Removes or puts back the mark of one saved line, scoped to the revision on
/// screen. Neither a reviewed export nor the list holds anything about marks.
#[tauri::command]
pub(crate) async fn set_kept_line_mark(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    revision: u64,
    index: usize,
    marked: bool,
) -> Result<(), String> {
    main_only(&window)?;
    blocking(&app, move |store| {
        store.set_line_mark(&id, revision, index, marked)
    })
    .await?
    .map_err(message)
}

/// Removes one screen of a saved meeting, or all of them without `screen`,
/// scoped to the revision on screen. Returns the meeting as it is now.
#[tauri::command]
pub(crate) async fn remove_kept_screens(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    revision: u64,
    screen: Option<String>,
) -> Result<Meeting, String> {
    main_only(&window)?;
    let work = app.clone();
    let meeting = blocking(&app, move |store| {
        let (state, keeping) = (work.state::<AppState>(), work.state::<Keeping>());
        remove_kept_screens_in(store, &state, &keeping, &id, revision, screen.as_deref())
    })
    .await?
    .map_err(message)?;
    publish_now(&app);
    Ok(meeting)
}

/// The screens kept with the meeting on screen, to read and remove.
#[tauri::command]
pub(crate) fn session_screens(
    window: tauri::WebviewWindow,
    state: tauri::State<AppState>,
    session: String,
) -> Result<crate::engine::SessionScreens, String> {
    main_only(&window)?;
    let runtime = state.0.lock().map_err(|_| "Notebook unavailable.")?;
    if runtime.engine.state.session != session {
        return Err(message(Error::Revision));
    }
    Ok(runtime.engine.session_screens())
}

/// Removes one screen of the meeting on screen, or all of them without
/// `screen`: from the session, its recovery copy and the saved meeting.
/// True if that withdrew a question about this meeting that was out.
#[tauri::command]
pub(crate) async fn remove_session_screens(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    session: String,
    screen: Option<String>,
) -> Result<bool, String> {
    main_only(&window)?;
    let work = app.clone();
    let withdrew = blocking(&app, move |store| {
        let (state, keeping) = (work.state::<AppState>(), work.state::<Keeping>());
        remove_session_screens_in(store, &state, &keeping, &session, screen.as_deref())
    })
    .await?
    .map_err(message)?;
    publish_now(&app);
    Ok(withdrew)
}

fn publish_now(app: &tauri::AppHandle) {
    if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
        crate::publish(app, &mut runtime);
    }
}

/// Both locks are held through the write, in their usual order, so no
/// checkpoint overtakes a removal. A Keep, the save at Stop, an update and a
/// resume can copy the meeting before a removal and use that copy after it.
/// The first two and the resume drop what the engine says was removed since
/// (`Engine::drop_removed_screens`), and an update takes the list of the saved
/// meeting (`Content::take_saved_screens`). Memory follows the disk: after an
/// error the screen is still shown.
fn remove_kept_screens_in(
    store: &Store,
    state: &AppState,
    keeping: &Keeping,
    id: &str,
    revision: u64,
    screen: Option<&str>,
) -> Result<Meeting, Error> {
    let mut runtime = state.0.lock().map_err(|_| Error::Unreadable)?;
    let mut keeping = keeping.0.lock().map_err(|_| Error::Unreadable)?;
    let (meeting, gone) = store.remove_screens(id, revision, screen)?;
    keeping.forget_screens(&gone);
    runtime.engine.forget_screens(&gone);
    Ok(meeting)
}

fn remove_session_screens_in(
    store: &Store,
    state: &AppState,
    keeping: &Keeping,
    session: &str,
    screen: Option<&str>,
) -> Result<bool, Error> {
    let mut runtime = state.0.lock().map_err(|_| Error::Unreadable)?;
    let engine = &mut runtime.engine;
    if engine.state.session != session {
        return Err(Error::Revision);
    }
    let held = engine.session_screens();
    let mut ids: Vec<String> = held
        .screens
        .into_iter()
        .chain(held.earlier)
        .map(|held| held.id)
        .collect();
    ids.retain(|id| screen.is_none_or(|screen| screen == id));
    if ids.is_empty() && screen.is_some() {
        return Ok(false);
    }
    let mut keeping = keeping.0.lock().map_err(|_| Error::Unreadable)?;
    // This session's saved meeting, or the one it continues.
    let kept = keeping.kept.as_ref();
    let saved = kept
        .filter(|kept| kept.session == engine.history_session())
        .map(|kept| kept.id.clone())
        .or_else(|| engine.resumed_kept().map(|(id, _)| id.to_owned()));
    if let Some(id) = saved {
        match store.open_meeting(&id) {
            // All of them: also what the reader skipped, so nothing shows it.
            Ok(saved) => {
                let (_, gone) = store.remove_screens(&id, saved.revision, screen)?;
                ids.extend(gone);
            }
            // Deleted: nothing of it is left to remove.
            Err(Error::Missing) => {}
            Err(error) => return Err(error),
        }
    }
    let own = || vec![engine.recording_id().to_owned()];
    let recordings = engine.capture_ids().unwrap_or_else(own);
    store.remove_unsaved_screens(&recordings, &ids, screen.is_none())?;
    keeping.forget_screens(&ids);
    Ok(engine.forget_screens(&ids))
}

#[tauri::command]
pub(crate) async fn rename_kept_meeting(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    title: String,
) -> Result<Summary, String> {
    main_only(&window)?;
    let summary = blocking(&app, move |store| store.rename(&id, &title))
        .await?
        .map_err(message)?;
    if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
        if let Some(kept) = keeping.kept.as_mut().filter(|kept| kept.id == summary.id) {
            kept.title = summary.title.clone();
        }
        keeping.export = None;
    }
    Ok(summary)
}

#[tauri::command]
pub(crate) async fn rename_kept_meeting_speaker(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    speaker_id: u32,
    name: String,
) -> Result<Meeting, String> {
    main_only(&window)?;
    let target = id.clone();
    let meeting = blocking(&app, move |store| {
        store.rename_speaker(&target, speaker_id, &name)
    })
    .await?
    .map_err(message)?;
    let linked_session = if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
        let linked = keeping
            .kept
            .as_mut()
            .filter(|kept| kept.id == meeting.id)
            .map(|kept| {
                kept.content.speaker_names = meeting.content.speaker_names.clone();
                kept.session
            });
        keeping.export = None;
        linked
    } else {
        None
    };
    // Never hold Keeping while acquiring Runtime (status reads use the reverse
    // order). A new session may have started while the disk write was pending.
    if let Some(session) = linked_session {
        let state = app.state::<AppState>();
        if let Ok(mut runtime) = state.0.lock() {
            let name = meeting
                .content
                .speaker_names
                .get(&speaker_id)
                .map_or("", String::as_str);
            if sync_ended_speaker(&mut runtime.engine, session, speaker_id, name) {
                runtime.export = None;
                crate::publish(&app, &mut runtime);
            }
        };
    }
    Ok(meeting)
}

/// Marks diarized speaker `speaker_id` as the same person as
/// `into_speaker_id` in a kept meeting: labels only (Meetings, its export
/// and its notes request); lines keep their own speaker.
#[tauri::command]
pub(crate) async fn merge_kept_meeting_speaker(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    speaker_id: u32,
    into_speaker_id: u32,
) -> Result<Meeting, String> {
    main_only(&window)?;
    let target = id.clone();
    let meeting = blocking(&app, move |store| {
        store.merge_speaker(&target, speaker_id, into_speaker_id)
    })
    .await?
    .map_err(message)?;
    sync_kept_speaker_merges(&app, &meeting);
    Ok(meeting)
}

/// Undoes `merge_kept_meeting_speaker` for `speaker_id`.
#[tauri::command]
pub(crate) async fn unmerge_kept_meeting_speaker(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    speaker_id: u32,
) -> Result<Meeting, String> {
    main_only(&window)?;
    let target = id.clone();
    let meeting = blocking(&app, move |store| {
        store.unmerge_speaker(&target, speaker_id)
    })
    .await?
    .map_err(message)?;
    sync_kept_speaker_merges(&app, &meeting);
    Ok(meeting)
}

/// Same order as `rename_kept_meeting_speaker`: Keeping first, released
/// before Runtime.
fn sync_kept_speaker_merges(app: &tauri::AppHandle, meeting: &Meeting) {
    let linked_session = if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
        let linked = keeping
            .kept
            .as_mut()
            .filter(|kept| kept.id == meeting.id)
            .map(|kept| {
                kept.content.speaker_merges = meeting.content.speaker_merges.clone();
                kept.session
            });
        keeping.export = None;
        linked
    } else {
        None
    };
    if let Some(session) = linked_session {
        let state = app.state::<AppState>();
        if let Ok(mut runtime) = state.0.lock() {
            if sync_ended_speaker_merges(
                &mut runtime.engine,
                session,
                meeting.content.speaker_merges.clone(),
            ) {
                runtime.export = None;
                crate::publish(app, &mut runtime);
            }
        };
    }
}

#[tauri::command]
pub(crate) async fn create_meeting_folder(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    name: String,
) -> Result<Vec<String>, String> {
    main_only(&window)?;
    blocking(&app, move |store| store.create_folder(&name))
        .await?
        .map_err(message)
}

#[tauri::command]
pub(crate) async fn rename_meeting_folder(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    old_name: String,
    new_name: String,
) -> Result<Vec<String>, String> {
    main_only(&window)?;
    let folders = blocking(&app, move |store| store.rename_folder(&old_name, &new_name))
        .await?
        .map_err(message)?;
    if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
        keeping.export = None;
    }
    Ok(folders)
}

#[tauri::command]
pub(crate) async fn delete_meeting_folder(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    name: String,
) -> Result<Vec<String>, String> {
    main_only(&window)?;
    let folders = blocking(&app, move |store| store.delete_folder(&name))
        .await?
        .map_err(message)?;
    if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
        keeping.export = None;
    }
    Ok(folders)
}

#[tauri::command]
pub(crate) async fn set_kept_meeting_folder(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    folder: Option<String>,
) -> Result<Summary, String> {
    main_only(&window)?;
    let summary = blocking(&app, move |store| store.set_folder(&id, folder.as_deref()))
        .await?
        .map_err(message)?;
    if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
        keeping.export = None;
    }
    Ok(summary)
}

#[tauri::command]
pub(crate) async fn position_kept_meeting(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    folder: Option<String>,
    anchor_id: Option<String>,
    placement: crate::meeting_history::Placement,
) -> Result<Summary, String> {
    main_only(&window)?;
    let summary = blocking(&app, move |store| {
        store.position(&id, folder.as_deref(), anchor_id.as_deref(), placement)
    })
    .await?
    .map_err(message)?;
    if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
        keeping.export = None;
    }
    Ok(summary)
}

/// Lets AI apps on this computer read one kept meeting, or stops that
/// (`meetings_for_ai_apps`). The meeting's own file holds the choice, and
/// that mode reads it again at every request. Only the notebook may call it.
#[tauri::command]
pub(crate) async fn set_kept_meeting_shared_with_ai_apps(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    shared: bool,
) -> Result<Summary, String> {
    main_only(&window)?;
    let summary = blocking(&app, move |store| {
        store.set_shared_with_ai_apps(&id, shared)
    })
    .await?
    .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(summary)
}

#[tauri::command]
pub(crate) async fn set_kept_meeting_archived(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    archived: bool,
) -> Result<Summary, String> {
    main_only(&window)?;
    let target = id.clone();
    let summary = blocking(&app, move |store| store.set_archived(&target, archived))
        .await?
        .map_err(message)?;
    let mut refresh_companion = false;
    if archived {
        if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
            runtime.auto_context_ids.remove(&id);
            runtime.dismissed_auto_context_ids.insert(id.clone());
            if let Some(cue_changed) =
                runtime.remove_imported_note(crate::context::Provider::History, &id)
            {
                crate::emit_context(&app, &mut runtime, cue_changed);
                refresh_companion = cue_changed;
            }
        }
    } else if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
        runtime.dismissed_auto_context_ids.remove(&id);
    }
    if refresh_companion {
        crate::companion::refresh(&app);
    }
    let _ = app.emit_to("main", "meeting-history:changed", ());
    if !archived {
        crate::refresh_auto_prior_context(&app).await;
    }
    Ok(summary)
}

#[tauri::command]
pub(crate) async fn delete_kept_meeting(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
) -> Result<(), String> {
    main_only(&window)?;
    let target = id.clone();
    let worker = app.clone();
    blocking(&app, move |store| {
        delete_meeting_in(store, &worker.state::<AppState>(), &target)
    })
    .await??;
    forget_deleted_meeting_in(&app.state::<Store>(), &app.state::<Keeping>(), &id);
    if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
        // Auto-selected or chosen, a deleted meeting's notes leave Prior
        // context at once.
        if let Some(cue_changed) = runtime.forget_deleted_meeting(&id) {
            crate::emit_context(&app, &mut runtime, cue_changed);
        }
        crate::publish(&app, &mut runtime);
    }
    crate::companion::refresh(&app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn delete_all_kept_meetings(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<usize, String> {
    main_only(&window)?;
    let worker = app.clone();
    let count = blocking(&app, move |store| {
        delete_all_in(
            store,
            &worker.state::<AppState>(),
            &worker.state::<Keeping>(),
            worker
                .try_state::<crate::prepared_meetings::Store>()
                .as_deref(),
        )
    })
    .await??;
    // The list went with the folder; so does what memory held for it.
    crate::forget_calendar_series(&app, None);
    if let Some(joined) = app.try_state::<crate::calendar_series_commands::Joined>() {
        joined.clear();
    }
    if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
        if let Some(cue_changed) = runtime.forget_all_kept_meetings() {
            crate::emit_context(&app, &mut runtime, cue_changed);
        }
        crate::publish(&app, &mut runtime);
    }
    crate::companion::refresh(&app);
    Ok(count)
}

#[tauri::command]
pub(crate) async fn kept_meeting_export_preview(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: String,
    selection: Option<crate::engine::ExportSelection>,
) -> Result<String, String> {
    main_only(&window)?;
    let meeting = blocking(&app, move |store| store.open_meeting(&id))
        .await?
        .map_err(message)?;
    let markdown = meeting.markdown_with_selection(selection.as_ref());
    app.state::<Keeping>().set_export(markdown.clone());
    Ok(markdown)
}

#[tauri::command]
pub(crate) async fn export_kept_meeting(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<bool, String> {
    main_only(&window)?;
    let markdown = app.state::<Keeping>().reviewed_export()?;
    let handle = app.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || -> Result<bool, String> {
        use tauri_plugin_dialog::DialogExt;
        let Some(file) = handle
            .dialog()
            .file()
            .add_filter("Markdown", &["md"])
            .set_file_name("talkqte-meeting.md")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file
            .into_path()
            .map_err(|_| "Choose a local file destination.")?;
        crate::export_file::write(&path, &markdown)?;
        Ok(true)
    })
    .await
    .map_err(|_| "Could not open the save dialog.")??;
    if saved {
        if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
            keeping.export = None;
        }
    }
    Ok(saved)
}

/// Lists kept meetings (their kept meeting notes and the person's own notes
/// only, never transcripts) for selection into Prior context.
#[tauri::command]
pub(crate) async fn list_kept_meetings_for_context(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<crate::PickedNotes, String> {
    main_only(&window)?;
    let source = blocking(&app, crate::meeting_history::HistorySource::read)
        .await?
        .map_err(message)?;
    let notes = source.summaries();
    let skipped = source.skipped;
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime.pending_file_pick = None;
    runtime.pending_import = Some(crate::context_import::PendingImport::new(Box::new(source)));
    Ok(crate::PickedNotes {
        files: vec![],
        file_name: "saved meetings".into(),
        notes,
        skipped,
        asks_for_dates: false,
    })
}

#[tauri::command]
pub(crate) async fn list_meeting_series(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<SeriesListing, String> {
    main_only(&window)?;
    blocking(&app, Store::list_series).await?.map_err(message)
}

#[tauri::command]
pub(crate) async fn create_meeting_series(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    name: String,
    members: Vec<MeetingRef>,
) -> Result<Series, String> {
    main_only(&window)?;
    let series = blocking(&app, move |store| store.create_series(&name, &members))
        .await?
        .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(series)
}

#[tauri::command]
pub(crate) async fn add_meetings_to_series(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    series_id: String,
    members: Vec<MeetingRef>,
) -> Result<Series, String> {
    main_only(&window)?;
    let series = blocking(&app, move |store| {
        store.add_meetings_to_series(&series_id, &members)
    })
    .await?
    .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(series)
}

#[tauri::command]
pub(crate) async fn unlink_meeting_from_series(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    series_id: String,
    meeting_id: String,
) -> Result<Option<Series>, String> {
    main_only(&window)?;
    let series = blocking(&app, move |store| {
        store.unlink_meeting_from_series(&series_id, &meeting_id)
    })
    .await?
    .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(series)
}

#[tauri::command]
pub(crate) async fn read_meeting_series_loose_ends(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    series_id: String,
) -> Result<SeriesLooseEnds, String> {
    main_only(&window)?;
    blocking(&app, move |store| store.read_series_loose_ends(&series_id))
        .await?
        .map_err(message)
}

/// Keeps two cited entries as a pair and returns its id.
#[tauri::command]
pub(crate) async fn add_series_change(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    series_id: String,
    sides: [LooseEndCitation; 2],
) -> Result<String, String> {
    main_only(&window)?;
    let id = blocking(&app, move |store| {
        store.add_series_change(&series_id, &sides)
    })
    .await?
    .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(id)
}

#[tauri::command]
pub(crate) async fn remove_series_change(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    series_id: String,
    change_id: String,
) -> Result<(), String> {
    main_only(&window)?;
    blocking(&app, move |store| {
        store.remove_series_change(&series_id, &change_id)
    })
    .await?
    .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(())
}

/// Ticks or unticks one row for the next call. The payload names the row by
/// IDs and numbers and never carries its words.
#[tauri::command]
pub(crate) async fn set_next_call_choice<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    app: tauri::AppHandle<R>,
    choice: NextCallChoice,
    on: bool,
) -> Result<(), String> {
    main_only(&window)?;
    let changed = blocking(&app, move |store| store.set_next_call_choice(&choice, on))
        .await?
        .map_err(message)?;
    if changed {
        let _ = app.emit_to("main", "meeting-history:changed", ());
    }
    Ok(())
}

/// Empties what is chosen for the next call, or with `goneOnly` removes only
/// the choices that lead to no row.
#[tauri::command]
pub(crate) async fn clear_next_call<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    app: tauri::AppHandle<R>,
    gone_only: bool,
) -> Result<NextCallCleared, String> {
    main_only(&window)?;
    let cleared = blocking(&app, move |store| store.clear_next_call(gone_only))
        .await?
        .map_err(message)?;
    if cleared.removed > 0 {
        let _ = app.emit_to("main", "meeting-history:changed", ());
    }
    Ok(cleared)
}

/// What is chosen for the next call, each row as its source reads now.
#[tauri::command]
pub(crate) async fn list_next_call<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    app: tauri::AppHandle<R>,
) -> Result<NextCallListing, String> {
    main_only(&window)?;
    blocking(&app, Store::list_next_call)
        .await?
        .map_err(message)
}

#[tauri::command]
pub(crate) async fn verify_meeting_series_sources(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    provenance: SeriesReadProvenance,
) -> Result<(), String> {
    main_only(&window)?;
    blocking(&app, move |store| {
        store.verify_series_provenance(&provenance)
    })
    .await?
    .map_err(message)
}

#[tauri::command]
pub(crate) async fn confirm_meeting_commitment(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    input: ConfirmCommitmentInput,
) -> Result<CommitmentRecord, String> {
    main_only(&window)?;
    let record = blocking(&app, move |store| store.confirm_commitment(input))
        .await?
        .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(record)
}

/// Keeps a marked line of a saved meeting as a commitment for the person the
/// input names. Local only: the line's words stay on the line.
#[tauri::command]
pub(crate) async fn keep_line_commitment(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    input: KeepLineCommitmentInput,
) -> Result<CommitmentRecord, String> {
    main_only(&window)?;
    let record = blocking(&app, move |store| store.keep_line_commitment(input))
        .await?
        .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(record)
}

#[tauri::command]
pub(crate) async fn update_meeting_commitment(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    input: UpdateCommitmentInput,
) -> Result<CommitmentRecord, String> {
    main_only(&window)?;
    let record = blocking(&app, move |store| store.update_commitment(input))
        .await?
        .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(record)
}

#[tauri::command]
pub(crate) async fn remove_meeting_commitment(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: CommitmentId,
    meeting_revision: u64,
) -> Result<(), String> {
    main_only(&window)?;
    blocking(&app, move |store| {
        store.remove_commitment(&id, meeting_revision)
    })
    .await?
    .map_err(message)?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(())
}

/// Undo of the last removal. The page names the commitment; the record that
/// goes back is the one the store kept.
#[tauri::command]
pub(crate) async fn undo_remove_meeting_commitment(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    id: CommitmentId,
) -> Result<CommitmentUndo, String> {
    main_only(&window)?;
    let answer = blocking(&app, move |store| store.undo_remove_commitment(&id))
        .await?
        .map_err(message)?;
    if matches!(answer, CommitmentUndo::Restored { .. }) {
        let _ = app.emit_to("main", "meeting-history:changed", ());
    }
    Ok(answer)
}

#[tauri::command]
pub(crate) async fn list_meeting_commitments(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    filter: Option<CommitmentFilter>,
) -> Result<CommitmentsListing, String> {
    main_only(&window)?;
    blocking(&app, move |store| store.list_commitments(filter))
        .await?
        .map_err(message)
}

/// Called from a blocking thread when a live session finishes stopping.
/// Under `"auto"`, saves the non-empty meeting to local history (without
/// keeping any application name) and shows `Meeting saved` in the dock.
/// Under `"ask"`, shows `Meeting ended` in the dock. Lab runs and `"off"`
/// never save or prompt.
/// After a session's saved meeting is recorded: hands its notes and focus,
/// as saved, to the meeting preparation, which drops its own only if they
/// are there.
fn drop_prepared_after_keep(app: &tauri::AppHandle, session: u64) {
    let saved = app.state::<Keeping>().0.lock().ok().and_then(|keeping| {
        keeping
            .kept
            .as_ref()
            .filter(|kept| kept.session == session)
            .map(|kept| {
                (
                    kept.id.clone(),
                    kept.content.notes.clone(),
                    kept.content.focus.clone(),
                )
            })
    });
    if let Some((id, notes, focus)) = saved {
        // First, while the started session still holds it: which repeating
        // calendar event this meeting came from, if any.
        crate::calendar_series_commands::session_kept(app, session, &id);
        crate::prepared_session_kept(app, session, &notes, &focus);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StopOutcome {
    None,
    Publish,
    Kept,
    ResumedFailed,
}

pub(crate) fn on_live_session_ended(app: &tauri::AppHandle, session: u64) {
    on_live_session_ended_with(app, session, false);
}

pub(crate) fn on_live_session_ended_with(app: &tauri::AppHandle, session: u64, force_save: bool) {
    let Some(store) = app.try_state::<Store>() else {
        return;
    };
    let Some(keeping_state) = app.try_state::<Keeping>() else {
        return;
    };
    let mode = app
        .try_state::<SettingsStore>()
        .map_or(AfterSessionKeep::Auto, |settings| {
            settings.saved().after_session_keep
        });
    let state = app.state::<AppState>();
    let notes = app.state::<crate::saved_meeting_notes::SavedNotes>();
    match handle_live_session_ended(
        &store,
        mode,
        &state,
        &keeping_state,
        &notes,
        crate::recording_lifecycle::state(),
        session,
        force_save,
    ) {
        StopOutcome::None => {}
        StopOutcome::Publish => {
            if let Ok(mut runtime) = state.0.lock() {
                crate::publish(app, &mut runtime);
            }
            crate::companion::refresh(app);
        }
        StopOutcome::Kept => {
            // The saved meeting holds the session's notes now; only then does
            // a prepared calendar meeting drop them.
            drop_prepared_after_keep(app, session);
            if let Ok(mut runtime) = state.0.lock() {
                crate::publish(app, &mut runtime);
            }
            let _ = app.emit_to("main", "meeting-history:changed", ());
            crate::companion::refresh(app);
        }
        StopOutcome::ResumedFailed => {
            if let Ok(mut runtime) = state.0.lock() {
                crate::publish(app, &mut runtime);
            }
            let _ = app.emit_to("main", "meeting-history:changed", ());
            crate::companion::refresh(app);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_live_session_ended(
    store: &Store,
    mode: AfterSessionKeep,
    state: &AppState,
    keeping_state: &Keeping,
    notes: &crate::saved_meeting_notes::SavedNotes,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    session: u64,
    force_save: bool,
) -> StopOutcome {
    if store.availability() != Availability::On {
        return StopOutcome::None;
    }
    // Nothing was heard or written, so the notebook is ready again and there
    // is no meeting to keep: the session's audio recording goes now, and any
    // recovery copy, which can hold notes emptied since.
    let empty = state.0.lock().ok().and_then(|runtime| {
        let engine = &runtime.engine;
        (engine.history_session() == session && engine.state.status == crate::engine::Status::Ready)
            .then(|| meeting_ids(engine))
    });
    if let Some(ids) = empty {
        crate::recording_lifecycle::discard_ended_for_in(recordings, store, session);
        // A checkpoint being written now finishes first.
        let _publication = keeping_state.0.lock();
        let _ = store.discard_copies(&ids);
        return StopOutcome::None;
    }
    // A resumed session continues a kept meeting: it updates that meeting,
    // whatever the after-session setting says, and never keeps a second.
    if let Some(outcome) =
        update_resumed_meeting_in(store, state, keeping_state, recordings, session)
    {
        return outcome;
    }
    // An earlier part's save was wanted and failed. That wish stands, and it
    // is one meeting, so all of it is saved now, whatever the setting.
    let force_save = force_save
        || state.0.lock().is_ok_and(|runtime| {
            runtime.engine.history_session() == session
                && runtime
                    .engine
                    .capture_ids()
                    .is_some_and(|ids| store.save_outstanding(&ids))
        });
    if !force_save && mode == AfterSessionKeep::Off {
        drop_unsaved_session(store, state, recordings, session);
        return StopOutcome::None;
    }
    let (counts, content, meeting_title, allowance) = {
        let Ok(mut runtime) = state.0.lock() else {
            return StopOutcome::None;
        };
        if runtime.engine.history_session() != session
            || runtime.engine.state.status != crate::engine::Status::Ended
        {
            return StopOutcome::None;
        }
        let already_kept = keeping_state
            .0
            .lock()
            .is_ok_and(|keeping| keeping.kept.as_ref().is_some_and(|k| k.session == session));
        if already_kept {
            return StopOutcome::None;
        }
        let Some(counts) = runtime.engine.end_prompt_counts() else {
            // Nothing was heard or written: there is no meeting to keep and
            // no recovery file, so the session's audio recording goes now
            // rather than waiting unseen until the next session or launch.
            drop(runtime);
            crate::recording_lifecycle::discard_ended_for_in(recordings, store, session);
            return StopOutcome::None;
        };
        if !force_save && mode == AfterSessionKeep::Ask {
            // Until the person decides, the recovery file holds the whole
            // session, so a crash before then loses nothing.
            write_recovery_in(store, recordings, &runtime.engine);
            runtime.end_prompt = Some(EndPrompt {
                session,
                state: EndPromptState::Ask,
                transcript_lines: counts.0,
                has_notes: counts.1,
                error: None,
            });
            return StopOutcome::Publish;
        }
        let Some((content, allowance)) = runtime.engine.keepable_with_allowance(false) else {
            return StopOutcome::None;
        };
        (
            counts,
            content,
            runtime.engine.meeting_title().map(str::to_string),
            allowance,
        )
    };

    let title = meeting_title.unwrap_or_else(|| default_title(content.started_at_ms));
    let Ok(mut runtime) = state.0.lock() else {
        return StopOutcome::None;
    };
    if runtime.engine.history_session() != session
        || runtime.engine.state.status != crate::engine::Status::Ended
    {
        return StopOutcome::None;
    }
    match keep_session(
        &mut runtime,
        keeping_state,
        store,
        notes,
        recordings,
        session,
        &title,
        false,
        content,
        allowance,
    ) {
        Ok((_, audio_save_error)) => {
            runtime.end_prompt = Some(EndPrompt {
                session,
                state: EndPromptState::Saved,
                transcript_lines: counts.0,
                has_notes: counts.1,
                error: audio_save_error.map(str::to_owned),
            });
            StopOutcome::Kept
        }
        Err(error) => {
            runtime.end_prompt = Some(EndPrompt {
                session,
                state: EndPromptState::Ask,
                transcript_lines: counts.0,
                has_notes: counts.1,
                error: Some(error),
            });
            StopOutcome::Publish
        }
    }
}

/// Don't save: nothing of `session` stays on disk. Its recording goes first,
/// as the text on screen can still be kept, and then names what was deleted.
fn drop_unsaved_session(
    store: &Store,
    state: &AppState,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    session: u64,
) {
    crate::recording_lifecycle::discard_ended_for_in(recordings, store, session);
    let ids = state.0.lock().ok().and_then(|runtime| {
        let ended = runtime.engine.history_session() == session && !runtime.live_session_running();
        ended.then(|| runtime.engine.capture_ids())?
    });
    if let Some(ids) = ids {
        let _ = store.discard_copies(&ids);
    }
    clear_recovery_unless_live_in(state, store);
}

/// A continuation with a saved parent is update-only. Missing parents
/// must never fall through to creation with the merged transcript.
fn update_resumed_meeting_in(
    store: &Store,
    state: &AppState,
    keeping_state: &Keeping,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    session: u64,
) -> Option<StopOutcome> {
    let Ok(mut runtime) = state.0.lock() else {
        return Some(StopOutcome::None);
    };
    if runtime.engine.history_session() != session
        || runtime.engine.state.status != crate::engine::Status::Ended
    {
        return Some(StopOutcome::None);
    }
    if runtime.engine.deleted_continuation() {
        crate::recording_lifecycle::discard_ended_for_in(recordings, store, session);
        return Some(StopOutcome::ResumedFailed);
    }
    let (id, include_application) = runtime.engine.resumed_kept()?;
    let id = id.to_owned();
    let content = runtime.engine.keepable_meeting(include_application)?;
    let counts = runtime.engine.end_prompt_counts()?;
    // First, so that a refused update can be undone without losing the part.
    let copied = write_recovery_in(store, recordings, &runtime.engine);
    let result = store.update_resumed(&id, content.clone(), copied);
    if matches!(result, Err(Error::Missing)) {
        runtime.engine.retire_continuation(Some(&id));
        crate::recording_lifecycle::discard_ended_for_in(recordings, store, session);
        runtime.end_prompt = None;
        return Some(StopOutcome::ResumedFailed);
    }
    match result {
        Ok(summary) => {
            runtime.engine.bind_notes_source(Some(summary.id.clone()));
            text_stored(&mut runtime.engine, &summary.id, &content);
            let audio_save_error = crate::recording_lifecycle::attach_in(
                recordings,
                store,
                session,
                &summary.id,
                &content,
            );
            if let Ok(mut keeping) = keeping_state.0.lock() {
                keeping.kept = Some(Kept {
                    audio_save_error,
                    session,
                    id: summary.id,
                    title: summary.title,
                    include_application,
                    content,
                });
            }
            runtime.end_prompt = Some(EndPrompt {
                session,
                state: EndPromptState::Saved,
                transcript_lines: counts.0,
                has_notes: counts.1,
                error: audio_save_error.map(str::to_owned),
            });
            store.clear_recovery();
            Some(StopOutcome::Kept)
        }
        Err(error) => {
            // The recovery file keeps the whole meeting until this is fixed.
            let waits = leave_waiting(store, recordings, &mut runtime.engine);
            runtime.end_prompt = Some(EndPrompt {
                session,
                state: EndPromptState::Ask,
                transcript_lines: counts.0,
                has_notes: counts.1,
                error: Some(not_saved(error, waits)),
            });
            Some(StopOutcome::ResumedFailed)
        }
    }
}

/// Saves the resumed part again after its update failed: the same update Stop
/// tried, as it can only go into the meeting it continues.
fn retry_resumed_update(
    store: &Store,
    state: &AppState,
    keeping: &Keeping,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    session: u64,
) -> Result<Summary, String> {
    let unavailable = || message(Error::Unreadable);
    let shown = {
        let runtime = state.0.lock().map_err(|_| unavailable())?;
        if runtime.engine.history_session() != session {
            return Err(message(Error::Revision));
        }
        runtime.end_prompt.clone()
    };
    let outcome = update_resumed_meeting_in(store, state, keeping, recordings, session);
    if outcome == Some(StopOutcome::Kept) {
        let id = keeping
            .0
            .lock()
            .ok()
            .and_then(|keeping| keeping.kept.as_ref().map(|kept| kept.id.clone()))
            .ok_or_else(unavailable)?;
        return store
            .open_meeting(&id)
            .map(|meeting| meeting.summary())
            .map_err(message);
    }
    let mut runtime = state.0.lock().map_err(|_| unavailable())?;
    if runtime.engine.deleted_continuation() {
        return Err(message(Error::Missing));
    }
    // The page that asked says why. The companion's card stays as it was.
    let error = runtime.end_prompt.take().and_then(|prompt| prompt.error);
    runtime.end_prompt = shown;
    Err(error.unwrap_or_else(unavailable))
}

/// The recovery file's contents for `engine`'s session so far, if it has
/// any.
fn recovery_of(engine: &crate::engine::Engine) -> Option<Recovery> {
    recovery_of_in(crate::recording_lifecycle::state(), engine)
}

fn recovery_of_in(
    recordings: &Mutex<crate::recording_lifecycle::State>,
    engine: &crate::engine::Engine,
) -> Option<Recovery> {
    let (kept_id, include_application) = engine
        .resumed_kept()
        .map_or((None, false), |(id, include)| {
            (Some(id.to_string()), include)
        });
    Some(Recovery {
        title: engine.meeting_title().map(str::to_string),
        kept_id,
        content: engine.meeting_so_far(include_application)?,
        recording: crate::recording_lifecycle::recovered_audio_in(
            recordings,
            engine.session(),
            engine.meeting_offset_ms(),
        ),
    })
}

/// Before a save: a file names the session's recording, if it has one, however
/// the save ends and even if nothing more can be written after it.
fn name_recording_first(
    store: &Store,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    engine: &crate::engine::Engine,
) {
    let copy = recovery_of_in(recordings, engine);
    if let Some(copy) = copy.filter(|copy| copy.recording.is_some()) {
        let _ = store.write_recovery(&copy);
    }
}

/// Leaves the ended session waiting after its save failed. Its notes and focus
/// are then stored in the copy, under the kept meeting it continues or, without
/// one, its own recording ID. False if the disk refused the copy too.
fn leave_waiting(
    store: &Store,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    engine: &mut crate::engine::Engine,
) -> bool {
    store.recording_unsaved();
    let Some(copy) = recovery_of_in(recordings, engine) else {
        return false;
    };
    if store.write_recovery(&copy).is_err() {
        return false;
    }
    let owner = copy
        .kept_id
        .unwrap_or_else(|| engine.recording_id().to_owned());
    text_stored(engine, &owner, &copy.content);
    true
}

/// Whether the recovery file now holds the session so far.
#[cfg(any(test, feature = "native-acceptance-host"))]
fn write_recovery(store: &Store, engine: &crate::engine::Engine) -> bool {
    write_recovery_in(store, crate::recording_lifecycle::state(), engine)
}

/// As `write_recovery`, naming the recording in `recordings`.
fn write_recovery_in(
    store: &Store,
    recordings: &Mutex<crate::recording_lifecycle::State>,
    engine: &crate::engine::Engine,
) -> bool {
    recovery_of_in(recordings, engine)
        .is_some_and(|recovery| store.write_recovery(&recovery).is_ok())
}

/// Removes the recovery file, unless a live session is writing it now.
fn clear_recovery_unless_live_in(state: &AppState, store: &Store) {
    let live = state
        .0
        .lock()
        .is_ok_and(|runtime| runtime.live_session_running());
    if !live {
        store.clear_recovery();
    }
}

/// How often the running session's recovery file is brought up to date.
const RECOVERY_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(PartialEq)]
struct CheckpointMark {
    session: u64,
    lines_heard: u64,
    speaker_edits: u64,
    mark_edits: u64,
    screen_edits: u64,
    focus_edits: u64,
    questions_asked: u32,
    notes: String,
    echo_count: usize,
    confirmed_count: usize,
}

impl CheckpointMark {
    fn of(engine: &crate::engine::Engine) -> Self {
        // Between incoming lines, Remove shrinks the bounded echo list and
        // It was me only raises the confirmed count. Neither adds speech.
        let echoes = engine
            .state
            .sources
            .as_ref()
            .map_or(&[][..], |s| s.echoes.as_slice());
        Self {
            session: engine.session(),
            lines_heard: engine.lines_heard(),
            speaker_edits: engine.speaker_edits(),
            mark_edits: engine.mark_edits(),
            screen_edits: engine.screen_edits(),
            focus_edits: engine.focus_edits(),
            questions_asked: engine.questions_asked(),
            notes: engine.state.notes.clone(),
            echo_count: echoes.len(),
            confirmed_count: echoes.iter().filter(|echo| echo.kept).count(),
        }
    }
}

/// Refused copies in a row before the notebook says so, about 30 seconds after
/// the first. Counts tries, not time, so waking the Mac raises nothing.
const REFUSALS_BEFORE_NOTICE: u32 = 3;

/// What the recovery writer remembers of the session it copies.
#[derive(Default)]
struct RecoveryCheckpoints {
    session: Option<u64>,
    last_checked: Option<CheckpointMark>,
    /// The copy on disk holds what `last_checked` describes. False after a
    /// rejected snapshot, which is not tried again until something changes.
    current: bool,
    /// The session clock at the last good copy.
    last_at_ms: Option<u64>,
    refused_in_a_row: u32,
}

impl RecoveryCheckpoints {
    fn notice(&self) -> Option<StaleRecoveryCopy> {
        (self.refused_in_a_row >= REFUSALS_BEFORE_NOTICE).then_some(StaleRecoveryCopy {
            last_at_ms: self.last_at_ms,
        })
    }

    /// Takes in the result of copying the session as `mark` describes it, at
    /// `at_ms` on its clock.
    fn record<T>(&mut self, mark: CheckpointMark, at_ms: u64, written: Result<T, Error>) {
        match written {
            Ok(_) => {
                self.last_at_ms = Some(at_ms);
                self.refused_in_a_row = 0;
            }
            Err(Error::Write | Error::Unreadable | Error::PendingRecovery | Error::Invalid) => {
                self.refused_in_a_row = self.refused_in_a_row.saturating_add(1)
            }
            // Its meeting was deleted, so no copy is wanted.
            Err(Error::Missing) => self.refused_in_a_row = 0,
            Err(_) => {}
        }
        // Retry a failed disk write on the next eligible tick, even if nobody
        // speaks or edits notes. Always take a fresh snapshot, never queue a
        // copy. A rejected or oversized snapshot still waits for a content change.
        if !matches!(written, Err(Error::Write)) {
            self.current = written.is_ok();
            self.last_checked = Some(mark);
        }
    }
}

/// Checks for new speech, speaker edits, marks, screens, notes, Focus, Ask counts or echo decisions.
/// A crash can lose changes since the last successful write; the notebook says
/// so once the disk keeps refusing. Skips lab runs, unavailable history stores
/// and Don't save. Releases the runtime lock before writing.
pub(crate) fn install_recovery_writer(app: &tauri::AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("talkqte-recovery".into())
        .spawn(move || {
            let mut checkpoints = RecoveryCheckpoints::default();
            loop {
                std::thread::sleep(RECOVERY_EVERY);
                let Some(store) = app.try_state::<Store>() else {
                    return;
                };
                if store.availability() != Availability::On {
                    continue;
                }
                let preference = app
                    .try_state::<SettingsStore>()
                    .map(|settings| settings.saved().after_session_keep)
                    .unwrap_or_default();
                let state = app.state::<AppState>();
                if checkpoint_live_session(
                    &store,
                    &state,
                    &app.state::<Keeping>(),
                    preference,
                    &mut checkpoints,
                ) {
                    if let Ok(mut runtime) = state.0.lock() {
                        crate::publish(&app, &mut runtime);
                    };
                }
            }
        });
}

/// Brings the running session's recovery copy up to date. True if that changed
/// what the notebook should say about it.
fn checkpoint_live_session(
    store: &Store,
    state: &AppState,
    keeping: &Keeping,
    preference: AfterSessionKeep,
    checkpoints: &mut RecoveryCheckpoints,
) -> bool {
    if preference == AfterSessionKeep::Off {
        checkpoints.refused_in_a_row = 0;
        return show_recovery_notice(state, checkpoints);
    }
    let (mark, at_ms, recovery, publication) = {
        let Ok(mut runtime) = state.0.lock() else {
            return false;
        };
        if !runtime.live_session_running() {
            return false;
        }
        let engine = &mut runtime.engine;
        if checkpoints.session != Some(engine.session()) {
            *checkpoints = RecoveryCheckpoints {
                session: Some(engine.session()),
                ..Default::default()
            };
        }
        let mark = CheckpointMark::of(engine);
        if checkpoints.last_checked.as_ref() == Some(&mark) {
            // An edit made since the last good copy can have been undone.
            if checkpoints.current {
                checkpoints.refused_in_a_row = 0;
            }
            return engine.set_recovery_copy(checkpoints.notice());
        }
        // Take the publication lock before releasing runtime so
        // Stop/Keep cannot overtake this checkpoint and leave a
        // late write behind. Release runtime before disk I/O.
        let Ok(guard) = keeping.0.lock() else {
            return false;
        };
        (mark, engine.state.elapsed_ms, recovery_of(engine), guard)
    };
    match recovery {
        Some(recovery) => checkpoints.record(mark, at_ms, store.write_recovery(&recovery)),
        // Nothing to lose.
        None => {
            checkpoints.current = false;
            checkpoints.refused_in_a_row = 0;
            checkpoints.last_checked = Some(mark);
        }
    }
    // The order everywhere is runtime, then publication, so let go of this one
    // before taking runtime again.
    drop(publication);
    show_recovery_notice(state, checkpoints)
}

/// Shows what `checkpoints` found, unless its session has stopped or been
/// replaced since. True if that changed the notebook.
fn show_recovery_notice(state: &AppState, checkpoints: &RecoveryCheckpoints) -> bool {
    state.0.lock().is_ok_and(|mut runtime| {
        runtime.live_session_running()
            && checkpoints.session == Some(runtime.engine.session())
            && runtime.engine.set_recovery_copy(checkpoints.notice())
    })
}

fn save_recovery(store: &Store, recovery: Recovery) -> Result<Summary, Error> {
    if store.uncertain_recovery(&recovery) && store.recovery_allowed(&recovery) {
        return Err(Error::PendingRecovery);
    }
    if !store.recovery_allowed(&recovery) {
        return Err(Error::Missing);
    }
    if let Some(id) = recovery.kept_id {
        return store.update(&id, recovery.content);
    }
    let title = recovery
        .title
        .unwrap_or_else(|| default_title(recovery.content.started_at_ms));
    store.keep(&title, recovery.content)
}

/// Serialize the decision with deletion. The launch offer can exist only
/// in memory by now, so the on-disk deletion record alone is insufficient.
fn with_pending_offer<T>(
    state: &AppState,
    keeping: &Keeping,
    offer_id: u64,
    decide: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    let _runtime = state.0.lock().map_err(|_| Error::Unreadable)?;
    if !keeping
        .0
        .lock()
        .map_err(|_| Error::Unreadable)?
        .decision_pending(offer_id)
    {
        return Err(Error::Missing);
    }
    decide()
}

/// One answer to a recovery offer, decided whole under the session lock: a
/// session cannot start, and take over its recording, halfway through.
fn decide_recovery_in(
    store: &Store,
    state: &AppState,
    keeping: &Keeping,
    offer_id: u64,
    recovery: &Recovery,
    keep: bool,
    saw_source_warning: bool,
) -> Result<Option<Summary>, Error> {
    with_pending_offer(state, keeping, offer_id, || {
        store.check_decision(recovery)?;
        if keep && store.uncertain_recovery(recovery) && !saw_source_warning {
            return Err(Error::PendingRecovery);
        }
        if decided_in_queue(store, recovery) {
            return store.decide_copy(recovery, keep);
        }
        let saved = keep
            .then(|| save_recovery(store, recovery.clone()))
            .transpose();
        // Offered again after any other error: nothing is lost by a failed save.
        if matches!(saved, Ok(_) | Err(Error::Missing)) {
            let id = saved.as_ref().ok().and_then(Option::as_ref);
            finish_recovery_offer(store, recovery, id.map(|saved| saved.id.as_str()));
        }
        saved
    })
}

/// Whether the answer needs the copy on disk, rather than the offer in memory.
fn decided_in_queue(store: &Store, recovery: &Recovery) -> bool {
    recovery.kept_id.is_some() || store.uncertain_recovery(recovery) || store.queued(recovery)
}

/// The notebook's answer to the recovery offer: keep the unsaved transcript
/// as a meeting (updating the kept meeting it continued, if that can still be
/// read), or discard it. Either way the offer and its file go.
#[tauri::command]
pub(crate) async fn answer_recovery(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    keep: bool,
    offer_id: u64,
    saw_source_warning: Option<bool>,
) -> Result<Option<Summary>, String> {
    main_only(&window)?;
    let recovery = {
        let keeping = app.state::<Keeping>();
        let mut keeping = keeping
            .0
            .lock()
            .map_err(|_| "Saved meetings are unavailable.")?;
        keeping.take_offer(offer_id)?
    };
    let worker = app.clone();
    let (recovery, queued, decision) = blocking(&app, move |store| {
        let queued = decided_in_queue(store, &recovery);
        let decision = decide_recovery_in(
            store,
            &worker.state::<AppState>(),
            &worker.state::<Keeping>(),
            offer_id,
            &recovery,
            keep,
            saw_source_warning.unwrap_or(false),
        );
        (recovery, queued, decision)
    })
    .await?;
    if let Ok(mut keeping) = app.state::<Keeping>().0.lock() {
        keeping.finish_decision(&app.state::<Store>(), offer_id, recovery, decision.is_err());
    }
    let _ = app.emit_to("main", "meeting-history:changed", ());
    decision.map_err(|error| match error {
        Error::Missing if keep && !queued => {
            "The earlier meeting was deleted. The recovered copy was not saved.".into()
        }
        error => message(error),
    })
}

/// Asks the notebook to show kept meeting `id`.
fn emit_open_meeting<R: tauri::Runtime>(app: &tauri::AppHandle<R>, id: String) {
    let _ = app.emit_to(
        "main",
        "end-prompt:open-meeting",
        serde_json::json!({ "id": id }),
    );
}

/// Companion action for the end-of-call card (`respond_to_end_prompt`).
/// Keeps only with a default date/time title and no application name, deletes
/// only the meeting kept for `session`, or opens the notebook to write notes
/// or view the kept meeting.
#[tauri::command]
pub(crate) async fn respond_to_end_prompt(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    session: u64,
    action: EndPromptAction,
) -> Result<(), String> {
    let prompt = {
        let runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        if runtime.engine.history_session() != session {
            return Ok(());
        }
        let Some(prompt) = runtime.end_prompt.clone().filter(|p| p.session == session) else {
            return Ok(());
        };
        prompt
    };

    match action {
        EndPromptAction::Dismiss => {
            if let Ok(mut runtime) = state.0.lock() {
                if runtime
                    .end_prompt
                    .as_ref()
                    .is_some_and(|p| p.session == session)
                {
                    runtime.end_prompt = None;
                    crate::publish(&app, &mut runtime);
                }
            }
            crate::companion::refresh(&app);
            Ok(())
        }
        EndPromptAction::WriteNotes => {
            if prompt.transcript_lines == 0 {
                return Ok(());
            }
            if let Ok(mut runtime) = state.0.lock() {
                if runtime
                    .end_prompt
                    .as_ref()
                    .is_some_and(|p| p.session == session)
                {
                    runtime.end_prompt = None;
                    crate::publish(&app, &mut runtime);
                }
            }
            crate::companion::refresh(&app);
            crate::menu_bar::show_notebook(&app);
            let _ = app.emit_to("main", "end-prompt:write-notes", ());
            Ok(())
        }
        EndPromptAction::Open => {
            let kept_id = app.state::<Keeping>().0.lock().ok().and_then(|keeping| {
                keeping
                    .kept
                    .as_ref()
                    .filter(|k| k.session == session)
                    .map(|k| k.id.clone())
            });
            if let Ok(mut runtime) = state.0.lock() {
                if runtime
                    .end_prompt
                    .as_ref()
                    .is_some_and(|p| p.session == session)
                {
                    runtime.end_prompt = None;
                    crate::publish(&app, &mut runtime);
                }
            }
            crate::companion::refresh(&app);
            if let Some(id) = kept_id {
                crate::menu_bar::show_notebook(&app);
                emit_open_meeting(&app, id);
            }
            Ok(())
        }
        EndPromptAction::Keep => {
            if prompt.state != EndPromptState::Ask {
                return Ok(());
            }
            let (content, meeting_title, allowance) = {
                let runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
                if runtime.engine.history_session() != session {
                    return Ok(());
                }
                if runtime.engine.resumed_kept().is_some() {
                    return Err("This continuation can only update its original meeting.".into());
                }
                let (content, allowance) = runtime
                    .engine
                    .keepable_with_allowance(false)
                    .ok_or("Only an ended session with transcript or notes can be saved.")?;
                (
                    content,
                    runtime.engine.meeting_title().map(str::to_string),
                    allowance,
                )
            };
            let already_kept =
                app.state::<Keeping>().0.lock().is_ok_and(|keeping| {
                    keeping.kept.as_ref().is_some_and(|k| k.session == session)
                });
            if already_kept {
                return Ok(());
            }
            let title = meeting_title.unwrap_or_else(|| default_title(content.started_at_ms));
            let worker = app.clone();
            let result = blocking(&app, move |store| {
                let state = worker.state::<AppState>();
                let mut runtime = state.0.lock().map_err(|_| message(Error::Unreadable))?;
                keep_session(
                    &mut runtime,
                    &worker.state::<Keeping>(),
                    store,
                    &worker.state::<crate::saved_meeting_notes::SavedNotes>(),
                    crate::recording_lifecycle::state(),
                    session,
                    &title,
                    false,
                    content,
                    allowance,
                )
            })
            .await?;
            match result {
                Ok((_, audio_save_error)) => {
                    // The saved meeting holds the session's notes now; only then does
                    // a prepared calendar meeting drop them.
                    drop_prepared_after_keep(&app, session);
                    if let Ok(mut runtime) = state.0.lock() {
                        if runtime
                            .end_prompt
                            .as_ref()
                            .is_some_and(|p| p.session == session)
                        {
                            runtime.end_prompt = Some(EndPrompt {
                                session,
                                state: EndPromptState::Kept,
                                transcript_lines: prompt.transcript_lines,
                                has_notes: prompt.has_notes,
                                error: audio_save_error.map(str::to_owned),
                            });
                            crate::publish(&app, &mut runtime);
                        }
                    }
                    let _ = app.emit_to("main", "meeting-history:changed", ());
                    crate::companion::refresh(&app);
                    if audio_save_error.is_some() {
                        // Leave the partial save visible until the listener dismisses it.
                        return Ok(());
                    }
                    let handle = app.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(2_500));
                        let cleared = handle.state::<AppState>().0.lock().is_ok_and(|mut rt| {
                            if rt.end_prompt.as_ref().is_some_and(|p| {
                                p.session == session && p.state == EndPromptState::Kept
                            }) {
                                rt.end_prompt = None;
                                crate::publish(&handle, &mut rt);
                                true
                            } else {
                                false
                            }
                        });
                        if cleared {
                            crate::companion::refresh(&handle);
                        }
                    });
                    Ok(())
                }
                Err(msg) => {
                    if let Ok(mut runtime) = state.0.lock() {
                        if let Some(p) =
                            runtime.end_prompt.as_mut().filter(|p| p.session == session)
                        {
                            p.error = Some(msg.clone());
                            crate::publish(&app, &mut runtime);
                        }
                    }
                    Err(msg)
                }
            }
        }
        EndPromptAction::Delete => {
            let kept_id = app.state::<Keeping>().0.lock().ok().and_then(|keeping| {
                keeping
                    .kept
                    .as_ref()
                    .filter(|k| k.session == session)
                    .map(|k| k.id.clone())
            });
            let Some(id) = kept_id else {
                return Ok(());
            };
            let target = id.clone();
            let worker = app.clone();
            let result = blocking(&app, move |store| {
                delete_meeting_in(store, &worker.state::<AppState>(), &target)
            })
            .await?;
            match result {
                Ok(()) => {
                    forget_deleted_meeting_in(&app.state::<Store>(), &app.state::<Keeping>(), &id);
                    if let Ok(mut runtime) = state.0.lock() {
                        if let Some(cue_changed) = runtime.forget_deleted_meeting(&id) {
                            crate::emit_context(&app, &mut runtime, cue_changed);
                        }
                        crate::publish(&app, &mut runtime);
                    }
                    let _ = app.emit_to("main", "meeting-history:changed", ());
                    crate::companion::refresh(&app);
                    Ok(())
                }
                Err(msg) => {
                    if let Ok(mut runtime) = state.0.lock() {
                        if let Some(p) =
                            runtime.end_prompt.as_mut().filter(|p| p.session == session)
                        {
                            p.error = Some(msg.clone());
                            crate::publish(&app, &mut runtime);
                        }
                    }
                    Err(msg)
                }
            }
        }
    }
}

/// Keep the linked ended notebook consistent with an independently renamed
/// saved meeting, so its next notes update cannot restore the old name.
fn sync_ended_speaker(
    engine: &mut crate::engine::Engine,
    session: u64,
    speaker_id: u32,
    name: &str,
) -> bool {
    engine.history_session() == session
        && engine.state.status == crate::engine::Status::Ended
        && engine.rename_speaker(speaker_id, name).is_ok()
}

/// Like `sync_ended_speaker`, for merges changed on the kept meeting.
fn sync_ended_speaker_merges(
    engine: &mut crate::engine::Engine,
    session: u64,
    merges: std::collections::BTreeMap<u32, u32>,
) -> bool {
    let linked =
        engine.history_session() == session && engine.state.status == crate::engine::Status::Ended;
    if linked {
        engine.set_ended_speaker_merges(merges);
    }
    linked
}

/// The kept meeting that resuming `engine`'s ended session continues, and
/// whether it keeps the application's name: the one it was kept as, or the one
/// it could not update.
pub(crate) fn kept_to_resume(
    engine: &crate::engine::Engine,
    keeping: &Keeping,
) -> Option<(String, bool)> {
    let session = engine.history_session();
    keeping.0.lock().ok().and_then(|keeping| {
        keeping
            .kept
            .as_ref()
            .filter(|kept| kept.session == session)
            .map(|kept| (kept.id.clone(), kept.include_application))
            .or_else(|| {
                let (id, include_application) = engine.resumed_kept()?;
                Some((id.to_owned(), include_application))
            })
    })
}

/// The kept meeting `id` as saved, for Resume this meeting to continue.
pub(crate) async fn kept_content(app: &tauri::AppHandle, id: String) -> Option<Content> {
    blocking(app, move |store| store.open_meeting(&id).ok())
        .await
        .ok()
        .flatten()
        .map(|meeting| meeting.content)
}

#[cfg(test)]
mod speaker_sync_tests {
    use super::*;
    use crate::engine::{Engine, LineOrigin, Segment, SessionSources};

    fn ended_meeting() -> Engine {
        let mut engine = Engine::live();
        engine.start().unwrap();
        engine.set_sources(SessionSources::system_audio());
        engine.advance(2_000);
        engine
            .ingest_from(
                engine.session(),
                LineOrigin::Application,
                Segment {
                    end_ms: None,
                    id: "fictional-remote".into(),
                    at_ms: 1_000,
                    speaker: "Speaker".into(),
                    speaker_id: Some(0),
                    text: "I will check the fictional garden gate.".into(),
                },
            )
            .unwrap();
        engine.end();
        engine
    }

    #[test]
    fn saved_speaker_rename_survives_a_later_notebook_notes_update() {
        let mut engine = ended_meeting();
        let session = engine.history_session();
        let folder = std::env::temp_dir().join(format!(
            "talkqte-fictional-speaker-sync-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = Store::open(Some(folder.clone()), false);
        let saved = store
            .keep(
                "Fictional garden planning",
                engine.keepable_meeting(false).unwrap(),
            )
            .unwrap();
        store.create_folder("Fictional garden").unwrap();
        store
            .set_folder(&saved.id, Some("Fictional garden"))
            .unwrap();
        drop(store);
        let reopened = Store::open(Some(folder.clone()), false);
        let renamed = reopened
            .rename_speaker(&saved.id, 0, "Priya Patel")
            .unwrap();
        let name = renamed.content.speaker_names.get(&0).unwrap();
        assert!(sync_ended_speaker(&mut engine, session, 0, name));
        engine
            .update_notes("Bring the spare garden key.".into())
            .unwrap();
        reopened
            .update(&saved.id, engine.keepable_meeting(false).unwrap())
            .unwrap();
        let updated = reopened.open_meeting(&saved.id).unwrap();
        assert_eq!(
            updated.content.speaker_names.get(&0).map(String::as_str),
            Some("Priya Patel")
        );
        assert_eq!(updated.content.notes, "Bring the spare garden key.");
        assert_eq!(updated.folder.as_deref(), Some("Fictional garden"));
        assert_eq!(reopened.list(None).folders, ["Fictional garden"]);
        assert_eq!(engine.state.transcript[0].speaker, "Priya Patel");
        assert!(updated
            .markdown()
            .contains("Priya Patel: I will check the fictional garden gate."));
        assert!(sync_ended_speaker(&mut engine, session, 0, ""));
        assert!(engine
            .keepable_meeting(false)
            .unwrap()
            .speaker_names
            .is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn saved_speaker_merge_survives_reopening_and_undo_restores_the_split() {
        let mut engine = ended_meeting();
        let session = engine.history_session();
        let folder = std::env::temp_dir().join(format!(
            "talkqte-fictional-speaker-merge-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = Store::open(Some(folder.clone()), false);
        let mut content = engine.keepable_meeting(false).unwrap();
        let mut second = content.transcript[0].clone();
        second.speaker_id = Some(2);
        second.text = "The same fictional voice, numbered again.".into();
        content.transcript.push(second);
        let saved = store.keep("Fictional orchard review", content).unwrap();
        assert!(store.merge_speaker(&saved.id, 2, 2).is_err());
        assert!(store.merge_speaker(&saved.id, 2, 5).is_err());
        let merged = store.merge_speaker(&saved.id, 2, 0).unwrap();
        assert_eq!(
            merged.content.speaker_merges,
            std::collections::BTreeMap::from([(2, 0)])
        );
        assert!(sync_ended_speaker_merges(
            &mut engine,
            session,
            merged.content.speaker_merges.clone()
        ));
        drop(store);

        let reopened = Store::open(Some(folder.clone()), false);
        let loaded = reopened.open_meeting(&saved.id).unwrap();
        assert_eq!(loaded.content.speaker_merges, merged.content.speaker_merges);
        // Lines keep their own speaker; only the shown label joins.
        assert_eq!(loaded.content.transcript[1].speaker_id, Some(2));
        assert!(loaded.content.speaker_names.is_empty());

        let undone = reopened.unmerge_speaker(&saved.id, 2).unwrap();
        assert!(undone.content.speaker_merges.is_empty());
        assert!(reopened.unmerge_speaker(&saved.id, 2).is_err());
        assert!(sync_ended_speaker_merges(
            &mut engine,
            session,
            undone.content.speaker_merges.clone()
        ));
        assert!(engine.state.speaker_merges.is_empty());
        drop(reopened);
        let again = Store::open(Some(folder.clone()), false);
        assert!(again
            .open_meeting(&saved.id)
            .unwrap()
            .content
            .speaker_merges
            .is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_delayed_saved_rename_cannot_change_a_replacement_meeting() {
        let mut engine = ended_meeting();
        let previous = engine.history_session();
        engine.start().unwrap();
        engine.set_sources(SessionSources::system_audio());
        engine.advance(2_000);
        engine
            .ingest_from(
                engine.session(),
                LineOrigin::Application,
                Segment {
                    end_ms: None,
                    id: "replacement-remote".into(),
                    at_ms: 1_000,
                    speaker: "Speaker".into(),
                    speaker_id: Some(0),
                    text: "A different fictional conversation.".into(),
                },
            )
            .unwrap();
        assert!(!sync_ended_speaker(&mut engine, previous, 0, "Priya Patel"));
        engine.end();
        assert!(!sync_ended_speaker(&mut engine, previous, 0, "Priya Patel"));
        assert_eq!(engine.state.transcript[0].speaker, "Speaker 1");
        assert!(engine.state.speaker_names.is_empty());
    }
}

// Tauri's mock runtime is a dev-dependency on these platforms only.
#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
mod open_meeting_event_tests {
    use super::*;
    use std::sync::Arc;
    use tauri::{
        test::{mock_builder, mock_context, noop_assets},
        Listener,
    };

    /// The browser stand-in sends the notebook this same file's payload, so
    /// the sender and the listener cannot drift apart unnoticed.
    #[test]
    fn open_sends_the_notebook_the_payload_its_listener_is_tested_with() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/open-meeting-event.json"))
                .unwrap();
        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let received = Arc::new(Mutex::new(Vec::new()));
        let windows = ["main", "cue"].map(|label| {
            let window = tauri::WebviewWindowBuilder::new(&app, label, Default::default())
                .build()
                .unwrap();
            let received = received.clone();
            window.listen(contract["event"].as_str().unwrap(), move |event| {
                let payload: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
                received.lock().unwrap().push((label, payload));
            });
            window
        });
        emit_open_meeting(app.handle(), "fictional-meeting".into());
        assert_eq!(
            *received.lock().unwrap(),
            [("main", contract["payload"].clone())]
        );
        drop(windows);
    }
}

#[cfg(test)]
mod cue_history_status_tests {
    use super::*;

    #[test]
    fn fixed_write_issue_is_optional_on_existing_status_only() {
        let mut status = Status {
            copy_waits: false,
            updates_saved: false,
            deleted_continuation: false,
            availability: Availability::On,
            cue_outcome_history_issue: None,
            after_session_keep: AfterSessionKeep::Auto,
            auto_prior_context: true,
            folder: None,
            session: 7,
            kept: None,
            recovery: None,
        };
        let clean = serde_json::to_value(&status).unwrap();
        assert!(clean.get("cueOutcomeHistoryIssue").is_none());
        status.cue_outcome_history_issue = Some(crate::cue_outcome_history::Issue::Conflict);
        let unavailable = serde_json::to_value(&status).unwrap();
        assert_eq!(unavailable["cueOutcomeHistoryIssue"], "conflict");
        status.cue_outcome_history_issue = None;
        assert_eq!(serde_json::to_value(&status).unwrap(), clean);
        assert!(clean.get("folder").is_none());
        status.folder = Some("~/.local/share/com.talkqte.desktop/meetings".into());
        assert_eq!(
            serde_json::to_value(&status).unwrap()["folder"],
            "~/.local/share/com.talkqte.desktop/meetings"
        );
    }
}

#[cfg(test)]
mod stop_path_privacy_tests {
    use super::*;
    use crate::{
        application_audio::Application,
        audio_recording::{self, Encoder, OpenEncoder, Track},
        engine::{Engine, LineOrigin, Segment, SessionSources},
        recording_lifecycle::{self, StartOutcome},
        Runtime,
    };
    use std::{
        fs::{self, File},
        io::Write,
        path::{Path, PathBuf},
        sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        },
    };

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new(name: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "talkqte-fictional-stop-{name}-{}-{n}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Minimal cross-platform encoder for tests so recording lifecycle tests
    /// run identically on macOS and Windows without needing AudioToolbox.
    struct SyntheticEncoder(File);

    impl Encoder for SyntheticEncoder {
        fn write(&mut self, samples: &[f32]) -> Result<(), String> {
            let bytes = vec![0u8; samples.len() * 2];
            self.0.write_all(&bytes).map_err(|e| e.to_string())
        }

        fn finish(mut self: Box<Self>) -> Result<(), String> {
            self.0.flush().map_err(|e| e.to_string())
        }
    }

    fn synthetic_encoder() -> OpenEncoder {
        Arc::new(|path: &Path| {
            let file = File::create(path).map_err(|e| e.to_string())?;
            Ok(Box::new(SyntheticEncoder(file)) as Box<dyn Encoder>)
        })
    }

    fn live_fictional_session(record_audio: bool) -> (Engine, u64) {
        let mut engine = Engine::live();
        engine.set_record_audio(record_audio);
        engine.start().unwrap();
        engine.set_sources(SessionSources::system_audio());
        engine.set_meeting_title(Some("Fictional Orchard Sync".into()));
        engine.advance(2_000);
        let session = engine.session();
        engine
            .ingest_from(
                session,
                LineOrigin::Microphone,
                Segment {
                    end_ms: None,
                    id: "fictional-mic-1".into(),
                    at_ms: 1_000,
                    speaker: "You".into(),
                    speaker_id: None,
                    text: "We can deliver the fictional crates on Friday.".into(),
                },
            )
            .unwrap();
        (engine, session)
    }

    fn any_audio_files_under(root: &Path) -> bool {
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if path.is_dir() {
                    if (name == ".recording" || name == "audio")
                        && fs::read_dir(&path)
                            .ok()
                            .is_some_and(|mut it| it.next().is_some())
                    {
                        return true;
                    }
                    stack.push(path);
                } else if name.ends_with(".aac") || name == audio_recording::MANIFEST {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn save_during_generation_binds_only_successful_publication_before_delete() {
        use crate::meeting_notes::{Draft, Phase};
        for all in [false, true] {
            let folder = TempFolder::new("generation-before-save");
            let store = Store::open(Some(folder.path().to_path_buf()), false);
            let (mut engine, session) = live_fictional_session(false);
            engine.end();
            let plan = engine.meeting_notes_plan(false).unwrap();
            let _request = engine
                .begin_meeting_notes(false, &plan.fingerprint)
                .unwrap();
            let generation = engine.meeting_notes().generation();
            let (mut other_engine, _) = live_fictional_session(false);
            other_engine.end();
            let other = store
                .keep("Unrelated", other_engine.keepable_meeting(false).unwrap())
                .unwrap();
            let state = AppState(Mutex::new(Runtime {
                engine,
                ..Runtime::default()
            }));
            let keeping = Keeping::default();
            let notes = crate::saved_meeting_notes::SavedNotes::default();
            let recordings = Mutex::new(recording_lifecycle::State::default());
            let save = || {
                handle_live_session_ended(
                    &store,
                    AfterSessionKeep::Auto,
                    &state,
                    &keeping,
                    &notes,
                    &recordings,
                    session,
                    false,
                )
            };

            store.fail_next_index_commit_for_test();
            assert_eq!(save(), StopOutcome::Publish);
            assert!(keeping.source_for_session(session).unwrap().is_none());
            assert!(state
                .0
                .lock()
                .unwrap()
                .engine
                .meeting_notes()
                .source_meeting
                .is_none());
            assert_eq!(save(), StopOutcome::Kept);
            let id = keeping.source_for_session(session).unwrap().unwrap();
            delete_meeting_in(&store, &state, &other.id).unwrap();
            assert!(state.0.lock().unwrap().engine.observe_meeting_notes_auth(
                session,
                generation,
                || {}
            ));
            if all {
                delete_all_in(&store, &state, &keeping, None).unwrap();
            } else {
                delete_meeting_in(&store, &state, &id).unwrap();
            }
            let mut runtime = state.0.lock().unwrap();
            let engine = &mut runtime.engine;
            assert!(
                !engine.observe_meeting_notes_auth(session, generation, || panic!(
                    "deleted source authenticated"
                ))
            );
            assert!(!engine.finish_meeting_notes_attempt(
                session,
                generation,
                crate::llm_provider::CueProvider::Anthropic,
                Ok(Draft {
                    markdown: "Late result".into(),
                    items: vec![],
                    notice: None,
                    spent_micro_usd: None
                }),
                None
            ));
            assert_eq!(engine.state.meeting_notes, Phase::None);
            assert!(engine.state.cleared_working_copy.is_some());
            assert_eq!(engine.state.text, 1, "a save still on its way is refused");
            assert!(engine.meeting_notes().draft().is_none());
        }
    }

    #[test]
    fn notes_count_as_stored_only_as_the_saved_meeting_holds_them() {
        for (later, stored) in [(None, true), (Some("Added after the save."), false)] {
            let folder = TempFolder::new("text-stored");
            let store = Store::open(Some(folder.path().to_path_buf()), false);
            let (mut engine, session) = live_fictional_session(false);
            engine.update_notes("Fictional crates.".into()).unwrap();
            engine.end();
            let state = AppState(Mutex::new(Runtime {
                engine,
                ..Runtime::default()
            }));
            assert_eq!(
                handle_live_session_ended(
                    &store,
                    AfterSessionKeep::Auto,
                    &state,
                    &Keeping::default(),
                    &crate::saved_meeting_notes::SavedNotes::default(),
                    &Mutex::new(recording_lifecycle::State::default()),
                    session,
                    false,
                ),
                StopOutcome::Kept
            );
            let mut runtime = state.0.lock().unwrap();
            if let Some(notes) = later {
                runtime.engine.update_notes(notes.into()).unwrap();
            }
            let free = crate::working_copy(&Engine::default());
            let mut next = Engine::default();
            next.open_text(&runtime.engine, free);
            assert_eq!(
                (next.state.replaced[0].notes.as_ref() == Some(&runtime.engine.state.notes)),
                stored
            );
        }
    }

    #[test]
    fn a_start_adds_the_last_edits_only_over_what_the_session_stored() {
        #[derive(PartialEq, Debug)]
        enum Before {
            Nothing,
            Title,
            Notes,
            Deleted,
            Unsaved,
        }
        for before in [
            Before::Nothing,
            Before::Title,
            Before::Notes,
            Before::Deleted,
            Before::Unsaved,
        ] {
            let folder = TempFolder::new("last-edits");
            let store = Store::open(Some(folder.path().to_path_buf()), false);
            let keeping = Keeping::default();
            let (mut engine, session) = live_fictional_session(false);
            engine.update_notes("Fictional crates.".into()).unwrap();
            engine
                .set_focus(vec!["agree the crate order".into()])
                .unwrap();
            engine.end();
            let state = AppState(Mutex::new(Runtime {
                engine,
                ..Runtime::default()
            }));
            let keep = if before == Before::Unsaved {
                AfterSessionKeep::Off
            } else {
                AfterSessionKeep::Auto
            };
            handle_live_session_ended(
                &store,
                keep,
                &state,
                &keeping,
                &crate::saved_meeting_notes::SavedNotes::default(),
                &Mutex::new(recording_lifecycle::State::default()),
                session,
                false,
            );
            let id = keeping
                .0
                .lock()
                .unwrap()
                .kept
                .as_ref()
                .map(|k| k.id.clone());
            let mut runtime = state.0.lock().unwrap();
            // The person adds a line and empties Focus, in one write.
            let added = "Fictional crates. Ask Priya.";
            runtime.engine.edit_notes(0, added.into()).unwrap();
            runtime.engine.edit_focus(0, Vec::new()).unwrap();
            match before {
                Before::Title => drop(store.rename(id.as_ref().unwrap(), "Orchard").unwrap()),
                Before::Notes => {
                    let stored = (
                        "Fictional crates.".into(),
                        vec!["agree the crate order".into()],
                    );
                    let elsewhere = ("Changed in Meetings.".into(), stored.1.clone());
                    store
                        .replace_own_text(id.as_ref().unwrap(), &stored, &elsewhere)
                        .unwrap();
                }
                Before::Deleted => store.delete(id.as_ref().unwrap()).unwrap(),
                _ => {}
            }
            let free = crate::working_copy(&Engine::default());
            let mut next = Engine::default();
            next.open_text(&runtime.engine, free);
            let edits = next.take_last_edits().unwrap();
            let written = keep_last_edits_in(&store, &keeping, &mut next, edits);
            assert_eq!(
                written,
                matches!(before, Before::Nothing | Before::Title),
                "{before:?}"
            );
            let replaced = &next.state.replaced[0];
            assert_eq!(replaced.notes.as_deref() == Some(added), written);
            let saved = store.list(None).meetings;
            assert_eq!(
                saved.len(),
                usize::from(id.is_some() && before != Before::Deleted)
            );
            if let (Some(id), true) = (&id, before != Before::Deleted) {
                let meeting = store.open_meeting(id).unwrap();
                assert_eq!(meeting.content.focus.is_empty(), written);
                assert_eq!(meeting.title == "Orchard", before == Before::Title);
                assert_eq!(
                    meeting.content.notes,
                    if written {
                        added
                    } else {
                        "Changed in Meetings."
                    }
                );
                assert!(!meeting.content.transcript.is_empty());
            }
            assert!(next.take_last_edits().is_none(), "once");
        }
    }

    /// A saved, ended meeting with notes and focus, while a free draft waits.
    struct Ended {
        folder: TempFolder,
        store: Store,
        keeping: Keeping,
        state: AppState,
        id: String,
    }

    impl Ended {
        const NOTES: &'static str = "Fictional crates.";
        const DRAFT: &'static str = "My own draft.";

        fn new(name: &str) -> Self {
            let folder = TempFolder::new(name);
            let store = Store::open(Some(folder.path().to_path_buf()), false);
            let (mut engine, session) = live_fictional_session(false);
            engine.update_notes(Self::NOTES.into()).unwrap();
            engine
                .set_focus(vec!["agree the crate order".into()])
                .unwrap();
            engine.end();
            let mut ended = Self {
                folder,
                store,
                keeping: Keeping::default(),
                state: AppState(Mutex::new(Runtime {
                    engine,
                    free_copy: Some(crate::WorkingCopy {
                        notes: Self::DRAFT.into(),
                        focus: vec![],
                        session_mode: Default::default(),
                    }),
                    ..Runtime::default()
                })),
                id: String::new(),
            };
            assert_eq!(ended.stop(session), StopOutcome::Kept);
            ended.id = ended.keeping.source_for_session(session).unwrap().unwrap();
            ended
        }

        fn stop(&self, session: u64) -> StopOutcome {
            handle_live_session_ended(
                &self.store,
                AfterSessionKeep::Auto,
                &self.state,
                &self.keeping,
                &crate::saved_meeting_notes::SavedNotes::default(),
                &Mutex::new(recording_lifecycle::State::default()),
                session,
                false,
            )
        }

        /// The meeting is resumed, and saving it again fails at Stop.
        fn resumed_and_not_updated(name: &str) -> Self {
            let ended = Self::new(name);
            let session = {
                let mut runtime = ended.state.0.lock().unwrap();
                let point = runtime
                    .engine
                    .resume_point(Some((ended.id.clone(), ended.saved())), false)
                    .unwrap();
                let mut next = crate::carry_over(&runtime.engine, Engine::live());
                next.start().unwrap();
                next.continue_meeting(point);
                let session = next.history_session();
                next.end();
                runtime.engine = next;
                session
            };
            ended.store.fail_next_summary_commit_for_test(&ended.id);
            assert_eq!(ended.stop(session), StopOutcome::ResumedFailed);
            ended
        }

        fn engine<T>(&self, act: impl FnOnce(&mut Engine) -> T) -> T {
            act(&mut self.state.0.lock().unwrap().engine)
        }

        fn saved(&self) -> Content {
            self.store.open_meeting(&self.id).unwrap().content
        }

        fn draft(&self) -> Option<String> {
            let runtime = self.state.0.lock().unwrap();
            runtime.free_copy.as_ref().map(|free| free.notes.clone())
        }

        /// The next start, as far as text goes, and whether it wrote any.
        fn start(&self) -> (Engine, bool) {
            let mut runtime = self.state.0.lock().unwrap();
            let free = runtime.free_copy.take().unwrap();
            let mut next = crate::carry_over(&runtime.engine, Engine::live());
            next.open_text(&runtime.engine, free);
            let edits = next.take_last_edits().unwrap();
            let written = keep_last_edits_in(&self.store, &self.keeping, &mut next, edits);
            (next, written)
        }
    }

    #[test]
    fn deleting_the_ended_meeting_brings_the_waiting_draft_back() {
        for all in [false, true] {
            let ended = Ended::new("draft-back");
            if all {
                delete_all_in(&ended.store, &ended.state, &ended.keeping, None).unwrap();
            } else {
                delete_meeting_in(&ended.store, &ended.state, &ended.id).unwrap();
            }
            assert!(ended.store.list(None).meetings.is_empty());
            ended.engine(|engine| {
                assert_eq!(engine.state.notes, Ended::DRAFT, "all: {all}");
                assert_eq!(engine.state.status, crate::engine::Status::Ready);
            });
        }
    }

    /// The person's own draft waits while a meeting with nothing prepared is
    /// selected.
    fn selected() -> Runtime {
        let mut runtime = Runtime::default();
        runtime
            .engine
            .edit_notes(0, Ended::DRAFT.to_string())
            .unwrap();
        select(&mut runtime, "b");
        runtime
    }

    fn select(runtime: &mut Runtime, key: &str) {
        let title = format!("Fictional {key}");
        runtime
            .apply_selected_prepared(key.into(), (0, 1), title, Default::default(), true)
            .unwrap();
    }

    /// As a microphone start does: the meeting is no longer selected.
    fn begin(runtime: &mut Runtime) -> u64 {
        let title = runtime.engine.meeting_title().map(str::to_string);
        let ticket = runtime
            .begin_live_start()
            .unwrap()
            .with_meeting_title(Some(title));
        let session = runtime.install_live_start(&ticket).unwrap();
        runtime.prepared = None;
        session
    }

    /// Stop, or a capture that failed: both end here.
    fn finish(runtime: &mut Runtime, session: u64) {
        drop(runtime.take_live_for_stop());
        assert!(runtime.finish_live_session(session));
    }

    /// Ready again after nothing was heard.
    fn empty_session() -> Runtime {
        let mut runtime = selected();
        let session = begin(&mut runtime);
        finish(&mut runtime, session);
        runtime
    }

    fn into_runtime(ended: Ended) -> Runtime {
        ended.state.0.into_inner().unwrap()
    }

    /// Every way back to a ready notebook with no meeting selected shows the
    /// person's own notes, and leaves none waiting unseen.
    #[test]
    fn a_ready_notebook_with_no_meeting_selected_shows_the_persons_own_notes() {
        type Way = (&'static str, fn() -> Runtime);
        let ways: [Way; 13] = [
            ("unselect", || {
                let mut runtime = selected();
                runtime.apply_unselect_prepared().unwrap();
                runtime
            }),
            ("another meeting, then unselect", || {
                let mut runtime = selected();
                select(&mut runtime, "c");
                runtime.apply_unselect_prepared().unwrap();
                runtime
            }),
            ("a cancelled start, then unselect", || {
                let mut runtime = selected();
                let ticket = runtime.begin_live_start().unwrap();
                runtime.live_start.cancel();
                assert!(runtime.install_live_start(&ticket).is_err());
                drop(ticket);
                assert!(runtime.prepared.is_some());
                runtime.apply_unselect_prepared().unwrap();
                runtime
            }),
            ("an empty session", empty_session),
            ("an empty session, then home", || {
                let mut runtime = empty_session();
                runtime.reset_to_notebook_home().unwrap();
                runtime
            }),
            ("an empty session, another meeting, then unselect", || {
                let mut runtime = empty_session();
                select(&mut runtime, "c");
                runtime.apply_unselect_prepared().unwrap();
                runtime
            }),
            ("an empty session of an application alone", || {
                let mut runtime = selected();
                let gate = crate::application_audio::Gate::default();
                let player = Application::new("fictional-player".into(), "Fictional player".into());
                let review = gate.review(player.unwrap()).unwrap();
                let control = review.control();
                let session = runtime.begin_source_session(&control).unwrap();
                finish(&mut runtime, session);
                runtime
            }),
            ("an ended session, then home", || {
                let ended = Ended::new("way-home");
                let mut runtime = into_runtime(ended);
                runtime.reset_to_notebook_home().unwrap();
                runtime
            }),
            ("deleting the ended meeting", || {
                let ended = Ended::new("way-delete");
                delete_meeting_in(&ended.store, &ended.state, &ended.id).unwrap();
                into_runtime(ended)
            }),
            ("deleting every meeting", || {
                let ended = Ended::new("way-delete-all");
                delete_all_in(&ended.store, &ended.state, &ended.keeping, None).unwrap();
                into_runtime(ended)
            }),
            ("Reset settings, then home", || {
                let ended = Ended::new("way-reset");
                let mut runtime = into_runtime(ended);
                runtime.engine.forget_prepared_text();
                runtime.reset_to_notebook_home().unwrap();
                runtime
            }),
            (
                "deleting a resumed meeting that was not updated, then home",
                || {
                    let ended = Ended::resumed_and_not_updated("way-resumed");
                    delete_meeting_in(&ended.store, &ended.state, &ended.id).unwrap();
                    let mut runtime = into_runtime(ended);
                    runtime.reset_to_notebook_home().unwrap();
                    runtime
                },
            ),
            (
                "an empty resumed session, then deleting its meeting",
                || {
                    let ended = Ended::new("way-resumed-empty");
                    resume_without_notes(&ended);
                    delete_meeting_in(&ended.store, &ended.state, &ended.id).unwrap();
                    into_runtime(ended)
                },
            ),
        ];
        for (way, back) in ways {
            let runtime = back();
            let state = &runtime.engine.state;
            assert_eq!(state.status, crate::engine::Status::Ready, "{way}");
            assert!(!state.live && runtime.prepared.is_none(), "{way}");
            assert_eq!(state.notes, Ended::DRAFT, "{way}");
            assert_eq!(state.meeting_title, None, "{way}");
            assert_eq!(runtime.free_copy, None, "{way}");
        }
    }

    /// Resumes a meeting saved without notes, and stops before anything is
    /// heard.
    fn resume_without_notes(ended: &Ended) {
        let mut runtime = ended.state.0.lock().unwrap();
        runtime.engine.edit_notes(0, String::new()).unwrap();
        let mut content = ended.saved();
        content.notes.clear();
        let request = crate::live_control::ResumeRequest {
            origin_session: runtime.engine.history_session(),
            kept: Some((ended.id.clone(), content)),
            include_application: false,
        };
        let ticket = runtime
            .begin_live_start()
            .unwrap()
            .with_resume(Some(request));
        let session = runtime.install_live_start(&ticket).unwrap();
        assert!(runtime.free_copy.is_some());
        finish(&mut runtime, session);
    }

    /// The one empty Stop that stays ended: the part before it is stored
    /// nowhere yet, so home and the draft wait until that is settled.
    #[test]
    fn an_empty_resume_of_an_unsaved_meeting_keeps_it_open_and_the_draft_waiting() {
        let ended = Ended::new("resumed-unsaved");
        let mut runtime = ended.state.0.lock().unwrap();
        let lines = runtime
            .engine
            .keepable_meeting(false)
            .unwrap()
            .transcript
            .len();
        runtime.engine.edit_notes(0, String::new()).unwrap();
        let request = crate::live_control::ResumeRequest {
            origin_session: runtime.engine.history_session(),
            kept: None,
            include_application: false,
        };
        let ticket = runtime
            .begin_live_start()
            .unwrap()
            .with_resume(Some(request));
        let session = runtime.install_live_start(&ticket).unwrap();
        drop(ticket);
        finish(&mut runtime, session);
        assert_eq!(runtime.engine.state.status, crate::engine::Status::Ended);
        let content = runtime.engine.keepable_meeting(false).unwrap();
        assert_eq!(content.transcript.len(), lines);
        assert_eq!(runtime.free_copy.as_ref().unwrap().notes, Ended::DRAFT);
        let copy = runtime.reset_to_notebook_home().unwrap();
        assert_eq!(copy.notes, Ended::DRAFT);
        assert_eq!(runtime.free_copy, None);
    }

    #[test]
    fn notes_typed_after_an_empty_session_belong_to_the_next_start() {
        let mut runtime = selected();
        let session = begin(&mut runtime);
        let during = runtime.engine.state.text;
        finish(&mut runtime, session);
        assert_eq!(
            runtime.engine.edit_notes(during, "late".into()),
            Err(crate::engine::TEXT_REPLACED.into())
        );
        let text = runtime.engine.state.text;
        runtime
            .engine
            .edit_notes(text, "Typed at home since.".into())
            .unwrap();
        begin(&mut runtime);
        assert_eq!(runtime.engine.state.notes, "Typed at home since.");
        assert_eq!(runtime.engine.state.text, text);
    }

    #[test]
    fn focus_typed_in_an_empty_session_is_reported_as_stored_nowhere() {
        let mut runtime = selected();
        let session = begin(&mut runtime);
        let text = runtime.engine.state.text;
        runtime.engine.text_stored(None, String::new(), vec![]);
        let line = vec!["agree the crate order".to_string()];
        runtime.engine.edit_focus(text, line).unwrap();
        finish(&mut runtime, session);
        let state = &runtime.engine.state;
        assert!(state.focus.is_empty());
        let replaced = state.replaced.last().unwrap();
        assert_eq!(replaced.text, state.text);
        assert_eq!(replaced.title.as_deref(), Some("Fictional b"));
        assert_eq!(replaced.focus, Some(vec![]));
    }

    /// The selected meeting's typed text while an application-only session of
    /// it, never saved, is replaced by the next start: what is called stored.
    fn stored_after_an_application_session(
        before: impl FnOnce(&Ended, &crate::prepared_meetings::Store),
    ) -> Option<String> {
        const TYPED: &str = "Typed for B.";
        use crate::prepared_meetings::{now_s, Entry};
        let ended = Ended::new("application-stored");
        *ended.state.0.lock().unwrap() = selected();
        let prepared = crate::prepared_meetings::Store::open(None);
        ended.engine(|engine| engine.edit_notes(0, TYPED.into()).unwrap());
        let entry = Entry {
            notes: TYPED.into(),
            end_epoch_s: now_s() + 3_600,
            ..Entry::default()
        };
        prepared.put("b", entry, now_s()).unwrap();
        before(&ended, &prepared);
        let mut runtime = ended.state.0.lock().unwrap();
        assert_eq!(runtime.engine.state.notes, TYPED);
        let gate = crate::application_audio::Gate::default();
        let player = Application::new("fictional-player".into(), "Fictional player".into());
        let review = gate.review(player.unwrap()).unwrap();
        let session = runtime
            .begin_source_session_from(&review.control(), Some(&prepared))
            .unwrap();
        assert!(runtime.prepared.is_none());
        assert!(runtime.end_source_session(session));
        begin(&mut runtime);
        assert_eq!(runtime.engine.state.notes, Ended::DRAFT);
        runtime.engine.state.replaced.last().unwrap().notes.clone()
    }

    #[test]
    fn an_application_start_calls_stored_only_what_the_preparation_holds() {
        let kept = stored_after_an_application_session(|_, _| {});
        assert_eq!(kept.as_deref(), Some("Typed for B."));
        let reset = stored_after_an_application_session(|ended, prepared| {
            ended.engine(|engine| engine.forget_prepared_text());
            prepared.clear().unwrap();
        });
        assert_eq!(reset, None, "Reset settings");
        let deleted = stored_after_an_application_session(|ended, prepared| {
            delete_all_in(&ended.store, &ended.state, &ended.keeping, Some(prepared)).unwrap();
        });
        assert_eq!(deleted, None, "Delete all meetings");
    }

    #[test]
    fn a_refused_update_says_what_can_be_done_there() {
        let refused = update_refused(Error::Revision);
        assert!(refused.contains("Copy your text"), "{refused}");
        // The button there has another label while meeting notes are unsettled.
        assert!(refused.contains("discard your changes"), "{refused}");
        assert!(!refused.contains("Discard"), "{refused}");
        assert!(!refused.contains("Reopen"), "{refused}");
        assert_eq!(update_refused(Error::Missing), message(Error::Missing));
    }

    #[test]
    fn deleting_another_meeting_changes_neither_text() {
        let ended = Ended::new("other-deleted");
        let (mut engine, _) = live_fictional_session(false);
        engine.end();
        let other = ended
            .store
            .keep("Fictional other", engine.keepable_meeting(false).unwrap())
            .unwrap();
        delete_meeting_in(&ended.store, &ended.state, &other.id).unwrap();
        assert_eq!(
            ended.engine(|engine| engine.state.notes.clone()),
            Ended::NOTES
        );
        assert_eq!(ended.draft().as_deref(), Some(Ended::DRAFT));
    }

    #[test]
    fn deleting_waits_for_a_pending_start_which_then_opens_the_draft() {
        let ended = Ended::new("pending-start");
        let ticket = ended.state.0.lock().unwrap().begin_live_start().unwrap();
        for refused in [
            delete_meeting_in(&ended.store, &ended.state, &ended.id).unwrap_err(),
            delete_all_in(&ended.store, &ended.state, &ended.keeping, None).unwrap_err(),
        ] {
            assert_eq!(refused, DELETE_WHILE_LIVE);
        }
        let mut runtime = ended.state.0.lock().unwrap();
        runtime.install_live_start(&ticket).unwrap();
        assert_eq!(runtime.engine.state.notes, Ended::DRAFT);
        assert_eq!(ended.saved().notes, Ended::NOTES);
    }

    #[test]
    fn deleting_a_resumed_meeting_that_was_not_updated_leaves_the_draft_waiting() {
        let ended = Ended::resumed_and_not_updated("resumed-draft");
        delete_meeting_in(&ended.store, &ended.state, &ended.id).unwrap();
        let shown = ended.engine(|engine| engine.state.notes.clone());
        assert_ne!(shown, Ended::NOTES);
        assert!(
            shown == Ended::DRAFT || ended.draft().as_deref() == Some(Ended::DRAFT),
            "shown {shown:?}"
        );
    }

    #[test]
    fn text_of_a_resumed_meeting_counts_as_stored_until_it_is_deleted() {
        let ended = Ended::resumed_and_not_updated("resumed-stored");
        let (mut next, _) = ended.start();
        assert_eq!(ended.saved().notes, Ended::NOTES);
        let replaced = next.state.replaced[0].clone();
        assert_eq!(replaced.notes.as_deref(), Some(Ended::NOTES));
        assert_eq!(replaced.focus, Some(ended.saved().focus));
        next.forget_stored_text(Some("another"));
        assert_eq!(next.state.replaced.len(), 1);
        next.forget_stored_text(Some(&ended.id));
        assert!(next.state.replaced.is_empty());
    }

    #[test]
    fn text_only_the_recovery_copy_holds_counts_as_stored_and_later_text_does_not() {
        let ended = Ended::new("resumed-recovery");
        let added = "Fictional crates. Added after resuming.";
        let session = {
            let mut runtime = ended.state.0.lock().unwrap();
            let point = runtime
                .engine
                .resume_point(Some((ended.id.clone(), ended.saved())), false)
                .unwrap();
            let mut next = crate::carry_over(&runtime.engine, Engine::live());
            next.start().unwrap();
            next.continue_meeting(point);
            next.edit_notes(0, added.into()).unwrap();
            next.end();
            runtime.engine = next;
            runtime.engine.history_session()
        };
        ended.store.fail_next_summary_commit_for_test(&ended.id);
        assert_eq!(ended.stop(session), StopOutcome::ResumedFailed);
        assert_eq!(ended.saved().notes, Ended::NOTES);
        let point = ended.engine(|engine| engine.resume_point(None, false).unwrap());
        ended.engine(|engine| engine.edit_notes(0, "Later still.".into()).unwrap());
        let (next, written) = ended.start();
        assert!(!written);
        assert_eq!(next.state.replaced[0].notes.as_deref(), Some(added));
        // Resumed once more, the copy still says what is stored.
        let mut again = Engine::live();
        again.start().unwrap();
        again.continue_meeting(point);
        let mut after = Engine::live();
        after.open_text(&again, crate::working_copy(&Engine::default()));
        assert_eq!(after.state.replaced[0].notes.as_deref(), Some(added));
        // The next session's own recovery file does not replace that copy.
        let (other, _) = live_fictional_session(false);
        ended.store.begin_capture(&other);
        assert!(write_recovery(&ended.store, &other));
        fn holds(folder: &std::path::Path, text: &str) -> bool {
            std::fs::read_dir(folder).unwrap().flatten().any(|entry| {
                let path = entry.path();
                if path.is_dir() {
                    holds(&path, text)
                } else {
                    std::fs::read_to_string(&path).is_ok_and(|file| file.contains(text))
                }
            })
        }
        assert!(holds(ended.folder.path(), added));
    }

    #[test]
    fn only_a_field_the_person_emptied_is_emptied_in_the_saved_meeting() {
        let ended = Ended::new("emptied");
        ended.engine(|engine| engine.edit_notes(0, String::new()).unwrap());
        let (next, written) = ended.start();
        assert!(written);
        assert_eq!(ended.saved().notes, "");
        assert_eq!(ended.saved().focus, ["agree the crate order"]);
        assert_eq!(next.state.replaced[0].notes.as_deref(), Some(""));

        // Blank without the person: also when a save repeats it.
        let ended = Ended::new("blank");
        ended.engine(|engine| {
            engine.update_notes(String::new()).unwrap();
            engine.set_focus(Vec::new()).unwrap();
            engine.edit_notes(0, String::new()).unwrap();
            engine.edit_focus(0, Vec::new()).unwrap();
        });
        assert!(!ended.start().1);
        assert_eq!(ended.saved().notes, Ended::NOTES);
        assert_eq!(ended.saved().focus, ["agree the crate order"]);

        // Emptied, then written again: the new words.
        let ended = Ended::new("rewritten");
        ended.engine(|engine| {
            engine.edit_notes(0, String::new()).unwrap();
            engine.edit_notes(0, "Rewritten.".into()).unwrap();
        });
        assert!(ended.start().1);
        assert_eq!(ended.saved().notes, "Rewritten.");
    }

    /// Resumes the saved meeting, does `during`, and stops: with `heard`, only
    /// after a line. Then what every change of the session publishes.
    fn resume_and_stop(
        ended: &Ended,
        heard: bool,
        during: impl FnOnce(&mut Engine),
    ) -> StopOutcome {
        let request = crate::live_control::ResumeRequest {
            origin_session: ended.engine(|engine| engine.history_session()),
            kept: Some((ended.id.clone(), ended.saved())),
            include_application: false,
        };
        let session = {
            let mut runtime = ended.state.0.lock().unwrap();
            let ticket = runtime
                .begin_live_start()
                .unwrap()
                .with_resume(Some(request));
            let session = runtime.install_live_start(&ticket).unwrap();
            drop(ticket);
            during(&mut runtime.engine);
            if heard {
                let line = crate::engine::Segment {
                    end_ms: None,
                    id: "heard".into(),
                    at_ms: 0,
                    speaker: crate::engine::YOU.into(),
                    speaker_id: None,
                    text: "Order two more crates.".into(),
                };
                runtime.engine.state.transcript.push(line);
            }
            finish(&mut runtime, session);
            if let Some(edits) = runtime.engine.take_last_edits() {
                keep_last_edits_in(&ended.store, &ended.keeping, &mut runtime.engine, edits);
            }
            session
        };
        ended.stop(session)
    }

    #[test]
    fn a_resume_that_hears_nothing_empties_only_what_the_person_emptied() {
        fn notes(engine: &mut Engine) {
            let text = engine.state.text;
            engine.edit_notes(text, String::new()).unwrap();
        }
        fn focus(engine: &mut Engine) {
            let text = engine.state.text;
            engine.edit_focus(text, Vec::new()).unwrap();
        }
        fn both(engine: &mut Engine) {
            notes(engine);
            focus(engine);
        }
        fn neither(_: &mut Engine) {}
        fn blank(engine: &mut Engine) {
            engine.update_notes(String::new()).unwrap();
            engine.set_focus(Vec::new()).unwrap();
            both(engine);
        }
        type Act = fn(&mut Engine);
        let cases: [(&str, Act, Act, bool, bool); 6] = [
            ("notes while resumed", neither, notes, true, false),
            ("both while resumed", neither, both, true, true),
            ("notes before Resume", notes, neither, true, false),
            ("focus before, notes after", focus, notes, true, true),
            ("neither", neither, neither, false, false),
            ("blank for another reason", neither, blank, false, false),
        ];
        for (name, before, during, no_notes, no_focus) in cases {
            for draft in [true, false] {
                let tag = format!("{name}, draft waiting: {draft}");
                let ended = Ended::new("resumed-silent");
                if !draft {
                    ended.state.0.lock().unwrap().free_copy = None;
                }
                let mut expected = ended.saved();
                if no_notes {
                    expected.notes.clear();
                }
                if no_focus {
                    expected.focus.clear();
                }
                ended.engine(before);
                let outcome = resume_and_stop(&ended, false, during);
                let saved = ended.saved();
                if name == "neither" {
                    // It still has notes, so it ends as an update.
                    assert_eq!(outcome, StopOutcome::Kept, "{tag}");
                    assert_eq!(saved.notes, expected.notes, "{tag}");
                    assert_eq!(saved.focus, expected.focus, "{tag}");
                    continue;
                }
                assert_eq!(outcome, StopOutcome::None, "{tag}");
                assert_eq!(saved, expected, "{tag}");
                assert_eq!(ended.store.list(None).meetings.len(), 1, "{tag}");
                ended.engine(|engine| {
                    assert_eq!(engine.state.notes, if draft { Ended::DRAFT } else { "" });
                    if draft {
                        let replaced = engine.state.replaced.last().unwrap();
                        assert_eq!(replaced.notes.as_ref(), Some(&expected.notes), "{tag}");
                        assert_eq!(replaced.focus.as_ref(), Some(&expected.focus), "{tag}");
                    }
                });
            }
        }
    }

    #[test]
    fn a_resume_that_hears_nothing_empties_focus_in_a_meeting_without_notes() {
        let ended = Ended::new("resumed-focus-only");
        let stored = own_text(&ended.saved());
        let text = (String::new(), stored.1.clone());
        ended
            .store
            .replace_own_text(&ended.id, &stored, &text)
            .unwrap();
        ended.engine(|engine| engine.update_notes(String::new()).unwrap());
        resume_and_stop(&ended, false, |engine| {
            engine.edit_focus(engine.state.text, Vec::new()).unwrap();
        });
        assert_eq!(own_text(&ended.saved()), (String::new(), vec![]));
    }

    /// Its recovery copy can hold the notes from before they were emptied.
    #[test]
    fn a_resume_that_hears_nothing_leaves_no_copy_to_offer() {
        let ended = Ended::new("resumed-copy");
        resume_and_stop(&ended, false, |engine| {
            ended.store.begin_capture(engine);
            assert!(write_recovery(&ended.store, engine));
            engine.edit_notes(engine.state.text, String::new()).unwrap();
            // The disk refuses later copies, and the notebook says so.
            let last_at_ms = None;
            engine.set_recovery_copy(Some(StaleRecoveryCopy { last_at_ms }));
        });
        ended.engine(|engine| {
            assert_eq!(engine.state.status, crate::engine::Status::Ready);
            assert_eq!(engine.state.recovery_copy, None);
        });
        assert_eq!(ended.saved().notes, "");
        let relaunched = Store::open(Some(ended.folder.path().to_path_buf()), false);
        assert_eq!(relaunched.next_offer(), None);
    }

    #[test]
    fn a_resume_that_hears_nothing_leaves_notes_changed_elsewhere() {
        let ended = Ended::new("resumed-elsewhere");
        let elsewhere = "Changed in Meetings.";
        resume_and_stop(&ended, false, |engine| {
            let stored = own_text(&ended.saved());
            let text = (elsewhere.into(), stored.1.clone());
            ended
                .store
                .replace_own_text(&ended.id, &stored, &text)
                .unwrap();
            engine.edit_notes(engine.state.text, String::new()).unwrap();
        });
        assert_eq!(ended.saved().notes, elsewhere);
    }

    #[test]
    fn focus_emptied_before_a_resume_stays_empty_once_something_is_heard() {
        let ended = Ended::new("resumed-focus");
        ended.engine(|engine| engine.edit_focus(engine.state.text, Vec::new()).unwrap());
        resume_and_stop(&ended, true, |_| {});
        assert_eq!(ended.saved().focus, Vec::<String>::new());
        assert_eq!(ended.saved().notes, Ended::NOTES);
        // Blank without the person, it keeps the saved topics.
        let ended = Ended::new("resumed-focus-blank");
        ended.engine(|engine| engine.set_focus(Vec::new()).unwrap());
        resume_and_stop(&ended, true, |_| {});
        assert_eq!(ended.saved().focus, ["agree the crate order"]);
    }

    #[test]
    fn a_slower_update_does_not_undo_the_last_edits() {
        let ended = Ended::new("update-race");
        let before = own_text(&ended.saved());
        // Update saved meeting has read this and not yet written it.
        let older = ended.engine(|engine| {
            engine.edit_notes(0, "First line.".into()).unwrap();
            let older = engine.keepable_meeting(false).unwrap();
            engine.edit_notes(0, "First line. Second.".into()).unwrap();
            older
        });
        assert!(ended.start().1);
        let late = ended
            .store
            .update_unless_changed(&ended.id, &before, older.clone());
        assert!(matches!(late, Err(Error::Revision)));
        assert_eq!(ended.saved().notes, "First line. Second.");
        // Over what it read, it writes.
        let now = own_text(&ended.saved());
        ended
            .store
            .update_unless_changed(&ended.id, &now, older)
            .unwrap();
        assert_eq!(ended.saved().notes, "First line.");
    }

    #[test]
    fn last_edits_written_but_not_listed_count_as_stored() {
        let ended = Ended::new("partial");
        let added = "Fictional crates. Added.";
        ended.engine(|engine| engine.edit_notes(0, added.into()).unwrap());
        ended.store.fail_next_index_commit_for_test();
        let (next, _) = ended.start();
        assert_eq!(ended.saved().notes, added);
        assert_eq!(next.state.replaced[0].notes.as_deref(), Some(added));
        // A write that failed outright does not.
        let ended = Ended::new("failed");
        ended.engine(|engine| engine.edit_notes(0, added.into()).unwrap());
        ended.store.fail_next_summary_commit_for_test(&ended.id);
        let (next, written) = ended.start();
        assert!(!written);
        assert_eq!(next.state.replaced[0].notes.as_deref(), Some(Ended::NOTES));
    }

    #[test]
    fn delete_all_contending_with_publication_observes_the_saved_source() {
        let folder = TempFolder::new("save-delete-lock");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (mut engine, session) = live_fictional_session(false);
        engine.end();
        let plan = engine.meeting_notes_plan(false).unwrap();
        let _request = engine
            .begin_meeting_notes(false, &plan.fingerprint)
            .unwrap();
        let generation = engine.meeting_notes().generation();
        let (content, allowance) = engine.keepable_with_allowance(false).unwrap();
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let mut runtime = state.0.lock().unwrap();
        let ready = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let deletion = scope.spawn(|| {
                ready.wait();
                delete_all_in(&store, &state, &Keeping::default(), None).unwrap()
            });
            ready.wait();
            publish_session(
                &mut runtime,
                &Keeping::default(),
                &store,
                &crate::saved_meeting_notes::SavedNotes::default(),
                session,
                "Orchard",
                false,
                content,
                allowance,
                |_, _| None,
            )
            .unwrap();
            drop(runtime);
            assert_eq!(deletion.join().unwrap(), 1);
        });
        let mut runtime = state.0.lock().unwrap();
        let engine = &mut runtime.engine;
        assert!(
            !engine.observe_meeting_notes_auth(session, generation, || panic!(
                "deleted source authenticated"
            ))
        );
        assert_eq!(
            engine.state.meeting_notes,
            crate::meeting_notes::Phase::None
        );
        assert!(engine.state.cleared_working_copy.is_some());
    }

    #[test]
    fn late_answer_cannot_take_the_next_offer() {
        let folder = TempFolder::new("two-offers");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (engine, _) = live_fictional_session(false);
        write_recovery(&store, &engine);
        let mut keeping = KeepingState {
            recovery: store.read_recovery(),
            ..Default::default()
        };
        let mut second = keeping.take_offer(0).unwrap();
        second.title = Some("Fictional second session".into());
        keeping.recovery = Some(second.clone());
        assert!(keeping.take_offer(0).is_err());
        assert_eq!(keeping.take_offer(1).unwrap(), second);
    }

    #[test]
    fn quiet_focus_clear_refreshes_recovery() {
        check_quiet_focus(false);
    }

    #[test]
    fn quiet_focus_clear_during_resume_does_not_restore_the_old_topics() {
        check_quiet_focus(true);
    }

    fn check_quiet_focus(resume: bool) {
        let folder = TempFolder::new("focus-edit");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (mut engine, session) = live_fictional_session(false);
        let topics = vec!["Confirm orchard delivery times".to_string()];
        engine.set_focus(topics.clone()).unwrap();
        if resume {
            engine.begin_live_stop();
            assert!(engine.finish_live_stop(session));
            let point = engine.resume_point(None, false).unwrap();
            let mut next = Engine::live();
            next.copy_focus_from(&engine);
            next.continue_sessions_from(&engine);
            next.start().unwrap();
            next.continue_meeting(point);
            engine = next;
        }
        store.begin_capture(&engine);
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let mut checkpoints = RecoveryCheckpoints::default();
        let mut tick = |preference| {
            checkpoint_live_session(&store, &state, &keeping, preference, &mut checkpoints);
        };
        tick(AfterSessionKeep::Ask);
        let first = store.read_recovery().unwrap();
        assert_eq!(first.content.focus, topics);

        // Validation errors and unchanged topics do not refresh the file.
        {
            let mut runtime = state.0.lock().unwrap();
            runtime.engine.advance(15_000);
            assert!(runtime.engine.set_focus(vec!["Decide".into()]).is_err());
            runtime.engine.set_focus(topics).unwrap();
        }
        tick(AfterSessionKeep::Ask);
        assert_eq!(store.read_recovery().unwrap(), first);
        {
            let mut runtime = state.0.lock().unwrap();
            runtime.engine.set_focus(vec![]).unwrap();
            assert!(runtime
                .engine
                .meeting_so_far(false)
                .unwrap()
                .focus
                .is_empty());
        }
        tick(AfterSessionKeep::Off);
        assert_eq!(store.read_recovery().unwrap(), first);
        tick(AfterSessionKeep::Ask);
        let reopened = Store::open(Some(folder.path().to_path_buf()), false);
        let after = reopened.read_recovery().unwrap();
        assert!(after.content.focus.is_empty());
        assert_eq!(after.content.transcript, first.content.transcript);

        let new_topics = vec!["Review greenhouse watering plan".to_string()];
        state
            .0
            .lock()
            .unwrap()
            .engine
            .set_focus(new_topics.clone())
            .unwrap();
        tick(AfterSessionKeep::Auto);
        assert_eq!(store.read_recovery().unwrap().content.focus, new_topics);

        let mut runtime = state.0.lock().unwrap();
        let engine = &mut runtime.engine;
        engine.set_focus(Vec::new()).unwrap();
        let current = engine.session();
        engine.begin_live_stop();
        assert!(engine.finish_live_stop(current));
        assert!(engine.keepable_meeting(false).unwrap().focus.is_empty());
    }

    #[test]
    fn quiet_ask_updates_the_recovered_count_without_keeping_the_question() {
        let folder = TempFolder::new("quiet-ask");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (engine, _) = live_fictional_session(false);
        store.begin_capture(&engine);
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let mut checkpoints = RecoveryCheckpoints::default();
        let mut tick = |preference| {
            checkpoint_live_session(&store, &state, &keeping, preference, &mut checkpoints);
        };
        tick(AfterSessionKeep::Ask);
        let first = store.read_recovery().unwrap();
        assert_eq!(first.content.questions_asked, Some(0));

        let ask = |question| {
            let engine = &mut state.0.lock().unwrap().engine;
            engine.advance(15_000);
            let scope = engine.question_scope().unwrap();
            let target = crate::llm_provider::resolved_cue_model();
            engine.begin_question(&scope.ticket, question, &target)
        };
        assert!(ask("   ").is_err());
        tick(AfterSessionKeep::Ask);
        assert_eq!(store.read_recovery().unwrap(), first);

        // A locally accepted question counts before an answer arrives.
        let question = "What day did the orchard promise?";
        let _pending = ask(question).unwrap();
        tick(AfterSessionKeep::Off);
        assert_eq!(store.read_recovery().unwrap(), first);
        tick(AfterSessionKeep::Ask);
        let reopened = Store::open(Some(folder.path().to_path_buf()), false);
        let recovered = reopened.read_recovery().unwrap().content;
        assert_eq!(recovered.questions_asked, Some(1));
        assert_eq!(recovered.transcript, first.content.transcript);
        assert!(!serde_json::to_string(&recovered)
            .unwrap()
            .contains(question));
    }

    #[test]
    fn a_mark_made_or_removed_in_silence_reaches_the_recovery_copy() {
        let folder = TempFolder::new("marks");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (engine, _) = live_fictional_session(false);
        let session = engine.state.session.clone();
        store.begin_capture(&engine);
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let mut checkpoints = RecoveryCheckpoints::default();
        let mut tick = |preference| {
            checkpoint_live_session(&store, &state, &keeping, preference, &mut checkpoints);
            store
                .read_recovery()
                .map(|copy| copy.content.transcript.iter().any(|line| line.marked))
        };
        let mark = |marked| {
            let engine = &mut state.0.lock().unwrap().engine;
            engine
                .mark_transcript_line(&session, "fictional-mic-1", marked)
                .unwrap();
        };
        assert_eq!(tick(AfterSessionKeep::Ask), Some(false));
        mark(true);
        assert_eq!(tick(AfterSessionKeep::Off), Some(false));
        assert_eq!(tick(AfterSessionKeep::Ask), Some(true));
        mark(false);
        assert_eq!(tick(AfterSessionKeep::Ask), Some(false));
    }

    #[test]
    fn quiet_speaker_reset_removes_the_previous_name_from_recovery() {
        check_quiet_speaker_edit(false);
    }

    #[test]
    fn quiet_speaker_split_removes_the_previous_join_from_recovery() {
        check_quiet_speaker_edit(true);
    }

    fn check_quiet_speaker_edit(split: bool) {
        let folder = TempFolder::new("speaker-edit");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (mut engine, session) = live_fictional_session(false);
        for (id, text) in [(0, "Check the apple trees."), (1, "The pears are ready.")] {
            engine
                .ingest_from(
                    session,
                    LineOrigin::Application,
                    Segment {
                        id: format!("orchard-{id}"),
                        at_ms: 1200 + u64::from(id) * 500,
                        end_ms: None,
                        speaker: "Speaker".into(),
                        speaker_id: Some(id),
                        text: text.into(),
                    },
                )
                .unwrap();
        }
        let token = engine.state.session.clone();
        engine.rename_session_speaker(&token, 0, "River").unwrap();
        engine.merge_session_speaker(&token, 1, 0).unwrap();
        store.begin_capture(&engine);
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let mut checkpoints = RecoveryCheckpoints::default();
        let mut tick = |preference| {
            checkpoint_live_session(&store, &state, &keeping, preference, &mut checkpoints);
        };
        tick(AfterSessionKeep::Ask);
        let first = store.read_recovery().unwrap();
        assert_eq!(first.content.speaker_names[&0], "River");
        assert_eq!(first.content.speaker_merges[&1], 0);

        // Neither a rejected change nor reapplying the same normalized name
        // should rewrite a quiet checkpoint with a later duration.
        let edit = |change: fn(&mut Engine, &str) -> Result<(), String>| {
            change(&mut state.0.lock().unwrap().engine, &token)
        };
        state.0.lock().unwrap().engine.advance(15_000);
        assert!(edit(|e, _| e.unmerge_session_speaker("stale", 1)).is_err());
        edit(|e, s| e.rename_session_speaker(s, 0, "  River ")).unwrap();
        tick(AfterSessionKeep::Ask);
        assert_eq!(store.read_recovery().unwrap(), first);

        if split {
            edit(|e, s| e.unmerge_session_speaker(s, 1)).unwrap();
        } else {
            edit(|e, s| e.rename_session_speaker(s, 0, "")).unwrap();
        }
        tick(AfterSessionKeep::Off);
        assert_eq!(store.read_recovery().unwrap(), first);
        tick(AfterSessionKeep::Ask);
        let reopened = Store::open(Some(folder.path().to_path_buf()), false);
        let recovered = reopened.read_recovery().unwrap().content;
        assert_eq!(recovered.transcript, first.content.transcript);
        if split {
            assert!(recovered.speaker_merges.is_empty());
            assert_eq!(recovered.speaker_names, first.content.speaker_names);
            edit(|e, s| e.merge_session_speaker(s, 1, 0)).unwrap();
            tick(AfterSessionKeep::Auto);
            assert_eq!(
                store.read_recovery().unwrap().content.speaker_merges,
                first.content.speaker_merges
            );
        } else {
            assert!(recovered.speaker_names.is_empty());
            assert_eq!(recovered.speaker_merges, first.content.speaker_merges);
            // A replacement name need not change the number of named speakers.
            edit(|e, s| e.rename_session_speaker(s, 0, "River")).unwrap();
            tick(AfterSessionKeep::Auto);
            assert_eq!(
                store.read_recovery().unwrap().content.speaker_names[&0],
                "River"
            );
            edit(|e, s| e.rename_session_speaker(s, 0, "Robin")).unwrap();
            tick(AfterSessionKeep::Auto);
            assert_eq!(
                store.read_recovery().unwrap().content.speaker_names[&0],
                "Robin"
            );
        }
    }

    #[test]
    fn quiet_checkpoint_drops_a_removed_echo() {
        check_quiet_checkpoint(false);
    }

    #[test]
    fn quiet_checkpoint_keeps_a_confirmed_echo_as_ordinary_speech() {
        check_quiet_checkpoint(true);
    }

    fn check_quiet_checkpoint(keep: bool) {
        let folder = TempFolder::new("echo-decision");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (mut engine, session) = live_fictional_session(false);
        let mic = engine.state.transcript[0].clone();
        engine
            .ingest_from(
                session,
                LineOrigin::Application,
                Segment {
                    id: "fictional-app-1".into(),
                    speaker: "Them".into(),
                    at_ms: mic.at_ms + 120,
                    ..mic.clone()
                },
            )
            .unwrap();
        store.begin_capture(&engine);
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let mut checkpoints = RecoveryCheckpoints::default();
        let mut tick = |preference| {
            checkpoint_live_session(&store, &state, &keeping, preference, &mut checkpoints);
        };
        tick(AfterSessionKeep::Ask);
        let first = store.read_recovery().unwrap();
        assert_eq!(first.content.transcript.len(), 2);
        assert!(first.content.transcript[0].echo);

        // Resolve the microphone copy without speaking again or editing notes.
        state
            .0
            .lock()
            .unwrap()
            .engine
            .resolve_echo(&mic.id, keep)
            .unwrap();
        tick(AfterSessionKeep::Off);
        assert_eq!(store.read_recovery().unwrap(), first);
        tick(AfterSessionKeep::Ask);
        let reopened = Store::open(Some(folder.path().to_path_buf()), false);
        let lines = reopened.read_recovery().unwrap().content.transcript;
        assert_eq!(lines.len(), if keep { 2 } else { 1 });
        assert!(lines.iter().all(|line| !line.echo));
        assert_eq!(lines.last().unwrap().at_ms, mic.at_ms + 120);
        if keep {
            assert_eq!(lines[0].at_ms, mic.at_ms);
            assert_eq!(lines[0].text, mic.text);
        }
    }

    #[test]
    fn a_failed_checkpoint_retries_without_new_speech_but_respects_dont_save_and_stop() {
        let folder = TempFolder::new("retry-checkpoint");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (engine, _) = live_fictional_session(false);
        store.begin_capture(&engine);
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let mut checkpoints = RecoveryCheckpoints::default();
        let mut tick = |preference| {
            checkpoint_live_session(&store, &state, &keeping, preference, &mut checkpoints);
        };
        tick(AfterSessionKeep::Ask);
        let first = store.read_recovery().unwrap();

        // Block only this store's atomic temporary file, without filling the disk.
        let blocked = folder
            .path()
            .join(format!(".recovery.json.{}.tmp", std::process::id()));
        fs::create_dir(&blocked).unwrap();
        let note = "Check the fictional delivery date.";
        state
            .0
            .lock()
            .unwrap()
            .engine
            .update_notes(note.into())
            .unwrap();
        tick(AfterSessionKeep::Ask);
        assert_eq!(store.read_recovery().unwrap(), first);
        fs::remove_dir(&blocked).unwrap();

        tick(AfterSessionKeep::Off);
        assert_eq!(store.read_recovery().unwrap(), first);
        // No new speech or edit has arrived since the failed write.
        tick(AfterSessionKeep::Ask);
        let retried = store.read_recovery().unwrap();
        assert_eq!(retried.content.notes, note);
        // A successful retry must not start rewriting the same quiet session.
        state.0.lock().unwrap().engine.advance(15_000);
        tick(AfterSessionKeep::Ask);
        assert_eq!(store.read_recovery().unwrap(), retried);

        fs::create_dir(&blocked).unwrap();
        state
            .0
            .lock()
            .unwrap()
            .engine
            .update_notes("Another fictional edit.".into())
            .unwrap();
        tick(AfterSessionKeep::Ask);
        fs::remove_dir(&blocked).unwrap();
        state.0.lock().unwrap().engine.begin_live_stop();
        tick(AfterSessionKeep::Ask);
        assert_eq!(store.read_recovery().unwrap().content.notes, note);
    }

    /// A running fictional session, its store, and the recovery writer.
    struct Writing {
        folder: TempFolder,
        store: Store,
        state: AppState,
        keeping: Keeping,
        checkpoints: RecoveryCheckpoints,
    }

    impl Writing {
        fn new(name: &str) -> Self {
            Self::of(name, |_, _| live_fictional_session(false).0)
        }

        fn of(name: &str, engine: impl FnOnce(&Store, &Path) -> Engine) -> Self {
            let folder = TempFolder::new(name);
            let store = Store::open(Some(folder.path().to_path_buf()), false);
            let engine = engine(&store, folder.path());
            store.begin_capture(&engine);
            Self {
                folder,
                store,
                state: AppState(Mutex::new(Runtime {
                    engine,
                    ..Runtime::default()
                })),
                keeping: Keeping::default(),
                checkpoints: RecoveryCheckpoints::default(),
            }
        }

        fn engine<T>(&self, act: impl FnOnce(&mut Engine) -> T) -> T {
            act(&mut self.state.0.lock().unwrap().engine)
        }

        fn note(&self, text: &str) {
            self.engine(|engine| engine.update_notes(text.into()).unwrap());
        }

        /// The next 15-second check: whether it changed the notice.
        fn tick(&mut self, preference: AfterSessionKeep) -> bool {
            self.engine(|engine| engine.advance(15_000));
            checkpoint_live_session(
                &self.store,
                &self.state,
                &self.keeping,
                preference,
                &mut self.checkpoints,
            )
        }

        fn notice(&self) -> Option<Option<u64>> {
            self.engine(|engine| engine.state.recovery_copy.as_ref().map(|n| n.last_at_ms))
        }

        /// Refuses this store's atomic writes, without filling the disk.
        fn refuse(&self) -> PathBuf {
            let blocked = self
                .folder
                .path()
                .join(format!(".recovery.json.{}.tmp", std::process::id()));
            fs::create_dir(&blocked).unwrap();
            blocked
        }

        /// One good copy at 0:17, then three refused ones.
        fn refused_three_times(name: &str) -> (Self, PathBuf) {
            let mut app = Self::new(name);
            assert!(!app.tick(AfterSessionKeep::Ask));
            let blocked = app.refuse();
            app.note("Check the fictional delivery date.");
            for _ in 0..3 {
                app.tick(AfterSessionKeep::Ask);
            }
            assert_eq!(app.notice(), Some(Some(17_000)));
            (app, blocked)
        }
    }

    #[test]
    fn the_third_refused_copy_in_a_row_is_shown_until_one_succeeds() {
        let mut app = Writing::new("third-refusal");
        let ask = AfterSessionKeep::Ask;
        assert!(!app.tick(ask));

        // Two refusals that the next try repairs say nothing.
        let blocked = app.refuse();
        app.note("Check the fictional delivery date.");
        assert!(!app.tick(ask));
        assert!(!app.tick(ask));
        fs::remove_dir(&blocked).unwrap();
        assert!(!app.tick(ask));
        assert_eq!(app.notice(), None);

        // The last good copy was the fourth check, at 1:02.
        let blocked = app.refuse();
        app.note("Ask about the fictional crates.");
        assert!(!app.tick(ask));
        assert!(!app.tick(ask));
        assert_eq!(app.notice(), None);
        assert!(app.tick(ask));
        assert_eq!(app.notice(), Some(Some(62_000)));
        // Further refusals change nothing, so nothing is published again.
        assert!(!app.tick(ask));

        fs::remove_dir(&blocked).unwrap();
        assert!(app.tick(ask));
        assert_eq!(app.notice(), None);
        assert_eq!(
            app.store.read_recovery().unwrap().content.notes,
            "Ask about the fictional crates."
        );
    }

    #[test]
    fn a_session_whose_older_offer_cannot_be_queued_has_no_copy_yet() {
        let mut app = Writing::of("refused-queue", |_, root| {
            // An earlier launch left this one unanswered.
            let (older, _) = live_fictional_session(false);
            let earlier = Store::open(Some(root.to_path_buf()), false);
            earlier.begin_capture(&older);
            assert!(write_recovery(&earlier, &older));
            live_fictional_session(false).0
        });
        let older = app.store.read_recovery().unwrap();
        let queue = app.folder.path().join("undecided");
        fs::write(&queue, b"").unwrap();
        assert!(!app.tick(AfterSessionKeep::Auto));
        assert!(!app.tick(AfterSessionKeep::Auto));
        assert!(app.tick(AfterSessionKeep::Auto));
        assert_eq!(app.notice(), Some(None));
        assert_eq!(app.store.read_recovery().unwrap(), older);

        fs::remove_file(&queue).unwrap();
        assert!(app.tick(AfterSessionKeep::Auto));
        assert_eq!(app.notice(), None);
    }

    #[test]
    fn dont_save_an_undone_edit_and_a_new_session_each_clear_the_notice() {
        let (mut app, _blocked) = Writing::refused_three_times("notice-dont-save");
        assert!(app.tick(AfterSessionKeep::Off));
        assert_eq!(app.notice(), None);
        // Saving again starts a new count.
        assert!(!app.tick(AfterSessionKeep::Ask));
        assert!(!app.tick(AfterSessionKeep::Ask));
        assert!(app.tick(AfterSessionKeep::Ask));

        // Without the edit, the last good copy is current again.
        app.note("");
        assert!(app.tick(AfterSessionKeep::Ask));
        assert_eq!(app.notice(), None);

        let (mut app, _blocked) = Writing::refused_three_times("notice-new-session");
        let session = app.engine(|engine| {
            let session = engine.session();
            engine.begin_live_stop();
            session
        });
        // The risk remains while the session finishes, and ends with it.
        assert!(!app.tick(AfterSessionKeep::Ask));
        assert_eq!(app.notice(), Some(Some(17_000)));
        app.engine(|engine| assert!(engine.finish_live_stop(session)));
        assert_eq!(app.notice(), None);
        app.engine(|engine| engine.start().unwrap());
        app.note("A fictional second session.");
        app.store.begin_capture(&app.state.0.lock().unwrap().engine);
        assert!(!app.tick(AfterSessionKeep::Ask));
        assert!(!app.tick(AfterSessionKeep::Ask));
        assert_eq!(app.notice(), None);
        // It has no copy of its own: the earlier session's time is not used.
        assert!(app.tick(AfterSessionKeep::Ask));
        assert_eq!(app.notice(), Some(None));
    }

    #[test]
    fn a_rejected_snapshot_is_not_taken_for_a_current_copy() {
        let mut app = Writing::new("rejected-snapshot");
        assert!(!app.tick(AfterSessionKeep::Ask));
        for text in ["One.", "Two.", "Three."] {
            app.note(text);
            let (mark, at_ms) =
                app.engine(|engine| (CheckpointMark::of(engine), engine.state.elapsed_ms));
            app.checkpoints
                .record::<()>(mark, at_ms, Err(Error::Invalid));
        }
        // Nothing changed since the last rejection, so it is not tried again,
        // and that check must not read as a success.
        assert!(app.tick(AfterSessionKeep::Ask));
        assert_eq!(app.notice(), Some(Some(17_000)));
        assert!(!app.tick(AfterSessionKeep::Ask));
        assert_eq!(app.notice(), Some(Some(17_000)));
    }

    #[test]
    fn a_deleted_meeting_never_raises_the_notice() {
        let mut deleted = String::new();
        let mut app = Writing::of("deleted-parent", |store, _| {
            let (mut engine, session) = live_fictional_session(false);
            engine.begin_live_stop();
            assert!(engine.finish_live_stop(session));
            let content = engine.keepable_meeting(false).unwrap();
            let kept = store.keep("Fictional orchard", content.clone()).unwrap();
            let point = engine
                .resume_point(Some((kept.id.clone(), content)), false)
                .unwrap();
            let mut next = Engine::live();
            next.continue_sessions_from(&engine);
            next.start().unwrap();
            next.continue_meeting(point);
            deleted = kept.id;
            next
        });
        app.store.delete(&deleted).unwrap();
        for text in ["One.", "Two.", "Three.", "Four."] {
            app.note(text);
            assert_eq!(
                app.store
                    .write_recovery(&app.engine(|engine| recovery_of(engine)).unwrap())
                    .map(|_| ()),
                Err(Error::Missing)
            );
            assert!(!app.tick(AfterSessionKeep::Ask));
        }
        assert_eq!(app.notice(), None);
    }

    #[test]
    fn a_result_that_arrives_after_stop_or_for_an_older_session_changes_nothing() {
        let (mut app, _blocked) = Writing::refused_three_times("late-result");
        let session = app.engine(|engine| {
            engine.begin_live_stop();
            engine.session()
        });
        app.checkpoints.refused_in_a_row = 0;
        assert!(!show_recovery_notice(&app.state, &app.checkpoints));
        assert_eq!(app.notice(), Some(Some(17_000)));

        app.engine(|engine| {
            assert!(engine.finish_live_stop(session));
            engine.start().unwrap();
        });
        app.checkpoints.refused_in_a_row = 3;
        assert!(!show_recovery_notice(&app.state, &app.checkpoints));
        assert_eq!(app.notice(), None);
    }

    #[test]
    fn only_the_notebook_hears_about_the_recovery_copy() {
        let (app, _blocked) = Writing::refused_three_times("notice-companion");
        app.engine(|engine| {
            let companion = |engine: &Engine| {
                let mut value = serde_json::to_value(engine.cue_snapshot()).unwrap();
                value.as_object_mut().unwrap().remove("revision").unwrap();
                value
            };
            let notebook = serde_json::to_value(&engine.state).unwrap();
            assert_eq!(
                notebook["recoveryCopy"],
                serde_json::json!({ "lastAtMs": 17_000 })
            );
            let shown = companion(engine);
            assert!(engine.set_recovery_copy(None));
            assert_eq!(companion(engine), shown);
            let notebook = serde_json::to_value(&engine.state).unwrap();
            assert!(notebook.get("recoveryCopy").is_none());
        });
    }

    #[test]
    fn keeping_a_session_on_stop_clears_recovery_json() {
        let folder = TempFolder::new("keep-clears-recovery");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (engine, session) = live_fictional_session(false);
        let mut runtime = Runtime {
            engine,
            ..Runtime::default()
        };

        store.begin_capture(&runtime.engine);
        // Refusing a live export does not prevent a local recovery checkpoint.
        assert!(runtime.prepare_export().is_err());
        write_recovery(&store, &runtime.engine);
        assert!(folder.path().join("recovery.json").is_file());
        assert_eq!(
            store.read_recovery().unwrap().content.transcript[0].text,
            "We can deliver the fictional crates on Friday."
        );

        runtime.engine.end();
        let state = AppState(Mutex::new(runtime));
        let keeping = Keeping::default();
        let notes = crate::saved_meeting_notes::SavedNotes::default();
        let recordings = Mutex::new(recording_lifecycle::State::default());

        let outcome = handle_live_session_ended(
            &store,
            AfterSessionKeep::Auto,
            &state,
            &keeping,
            &notes,
            &recordings,
            session,
            false,
        );
        assert_eq!(outcome, StopOutcome::Kept);
        assert_eq!(store.list(None).meetings.len(), 1);
        assert!(
            !folder.path().join("recovery.json").exists(),
            "recovery.json must be cleared after keeping a session"
        );
        assert!(store.read_recovery().is_none());
    }

    #[test]
    fn stopping_under_dont_keep_writes_no_meeting_clears_recovery_and_deletes_recording() {
        for had_prior_recovery in [false, true] {
            let folder = TempFolder::new(if had_prior_recovery {
                "dont-keep-clears-recovery"
            } else {
                "dont-keep-writes-none"
            });
            let store = Store::open(Some(folder.path().to_path_buf()), false);
            let (mut engine, session) = live_fictional_session(true);
            let recordings = Mutex::new(recording_lifecycle::State::default());

            // Start a local recording and write a synthetic audio chunk so a
            // recording folder and track file actually exist on disk.
            let tee = match recording_lifecycle::start_in(
                &recordings,
                &store,
                session,
                engine.state.record_audio,
                false,
                Some(synthetic_encoder()),
                |_| {},
            ) {
                StartOutcome::Started(tee) => tee,
                _ => panic!("expected recording to start when record_audio is true"),
            };
            tee.send(Track::Microphone, 0, &[0.1_f32; 160]);

            if had_prior_recovery {
                // Even if a prior recovery.json existed before switching to Don't keep,
                // the stop path must clear it and leave nothing on disk.
                store.begin_capture(&engine);
                write_recovery(&store, &engine);
                assert!(folder.path().join("recovery.json").is_file());
            } else {
                assert!(!folder.path().join("recovery.json").exists());
            }

            // Finish recording and end session, as finish_live_with does on Stop.
            assert!(recording_lifecycle::finish_in(&recordings, session, 0));
            assert!(any_audio_files_under(folder.path()));
            engine.end();

            let state = AppState(Mutex::new(Runtime {
                engine,
                ..Runtime::default()
            }));
            let keeping = Keeping::default();
            let notes = crate::saved_meeting_notes::SavedNotes::default();

            let outcome = handle_live_session_ended(
                &store,
                AfterSessionKeep::Off,
                &state,
                &keeping,
                &notes,
                &recordings,
                session,
                false,
            );
            assert_eq!(outcome, StopOutcome::None);
            assert!(
                store.list(None).meetings.is_empty(),
                "Don't keep must not save a meeting"
            );
            assert!(
                !folder.path().join("recovery.json").exists(),
                "Don't keep must leave no recovery.json on disk"
            );
            assert!(store.read_recovery().is_none());
            assert!(
                !any_audio_files_under(folder.path()),
                "Don't keep must leave no recording folder or audio tracks behind"
            );
        }
    }

    /// Every file under `root` with its bytes, and every folder.
    fn contents(root: &Path) -> std::collections::BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut found = std::collections::BTreeMap::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path.clone());
                    found.insert(path, None);
                } else {
                    let bytes = fs::read(&path).unwrap();
                    found.insert(path, Some(bytes));
                }
            }
        }
        found
    }

    /// What the notebook says in these states, held to what happens: no audio,
    /// no recovery copy, no save and no prompt, but an export with everything.
    #[test]
    fn a_session_that_cannot_be_saved_writes_nothing_and_can_still_be_exported() {
        for newer in [true, false] {
            for mode in [
                AfterSessionKeep::Auto,
                AfterSessionKeep::Ask,
                AfterSessionKeep::Off,
            ] {
                for force_save in [false, true] {
                    let folder = TempFolder::new("cannot-save");
                    fs::write(
                        folder.path().join("index.json"),
                        br#"{"version": 2, "meetings": [], "somethingNew": true}"#,
                    )
                    .unwrap();
                    let store = Store::open(newer.then(|| folder.path().to_path_buf()), false);
                    // Known from launch, before anything lists the meetings.
                    assert_eq!(
                        store.availability(),
                        if newer {
                            Availability::Newer
                        } else {
                            Availability::Unavailable
                        }
                    );
                    let before = contents(folder.path());
                    let (mut engine, session) = live_fictional_session(true);
                    let recordings = Mutex::new(recording_lifecycle::State::default());
                    assert!(matches!(
                        recording_lifecycle::start_in(
                            &recordings,
                            &store,
                            session,
                            true,
                            false,
                            Some(synthetic_encoder()),
                            |_| {},
                        ),
                        StartOutcome::Failed
                    ));
                    store.begin_capture(&engine);
                    assert!(!write_recovery(&store, &engine));
                    engine.end();
                    let state = AppState(Mutex::new(Runtime {
                        engine,
                        ..Runtime::default()
                    }));
                    let outcome = handle_live_session_ended(
                        &store,
                        mode,
                        &state,
                        &Keeping::default(),
                        &crate::saved_meeting_notes::SavedNotes::default(),
                        &recordings,
                        session,
                        force_save,
                    );
                    assert_eq!(outcome, StopOutcome::None);
                    let mut runtime = state.0.lock().unwrap();
                    assert!(runtime.end_prompt.is_none());
                    assert_eq!(ended_unsaved(&store, &runtime.engine), (false, false));
                    runtime.engine.set_keep_meeting(true);
                    assert!(runtime
                        .prepare_export()
                        .unwrap()
                        .contains("We can deliver the fictional crates on Friday."));
                    assert_eq!(contents(folder.path()), before, "left exactly as it was");
                }
            }
        }
    }

    #[test]
    fn the_stop_card_offers_a_save_only_where_one_can_be_made() {
        let card = |store: &Store| {
            let mut snapshot = Runtime::default().cue_snapshot();
            snapshot.call_end_prompt = Some(crate::call_prompt::CallEndPrompt {
                id: 1,
                reason: crate::call_prompt::CallEndReason::CallEnded,
                auto_save_minutes: 1,
                cannot_save: false,
            });
            mark_unsaveable(store, &mut snapshot);
            serde_json::to_value(snapshot).unwrap()["callEndPrompt"]["cannotSave"].clone()
        };
        let folder = TempFolder::new("stop-card");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        assert!(card(&store).is_null());
        fs::write(
            folder.path().join("index.json"),
            br#"{"version": 2, "meetings": []}"#,
        )
        .unwrap();
        let newer = Store::open(Some(folder.path().to_path_buf()), false);
        assert_eq!(card(&newer), true);
        assert_eq!(card(&Store::open(None, false)), true);
    }

    #[test]
    fn stopping_with_record_audio_off_writes_no_recording_folder_or_tracks() {
        let folder = TempFolder::new("record-audio-off");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (mut engine, session) = live_fictional_session(false);
        let recordings = Mutex::new(recording_lifecycle::State::default());

        let started = recording_lifecycle::start_in(
            &recordings,
            &store,
            session,
            engine.state.record_audio,
            false,
            Some(synthetic_encoder()),
            |_| {},
        );
        assert!(matches!(started, StartOutcome::Off));
        assert!(!folder.path().join(".recording").exists());

        assert!(!recording_lifecycle::finish_in(&recordings, session, 0));
        engine.end();

        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let notes = crate::saved_meeting_notes::SavedNotes::default();

        let outcome = handle_live_session_ended(
            &store,
            AfterSessionKeep::Auto,
            &state,
            &keeping,
            &notes,
            &recordings,
            session,
            false,
        );
        assert_eq!(outcome, StopOutcome::Kept);
        let meetings = store.list(None).meetings;
        assert_eq!(meetings.len(), 1);
        assert!(store.audio_parts(&meetings[0].id).is_empty());
        assert!(!folder.path().join(".recording").exists());
        assert!(!folder.path().join(&meetings[0].id).join("audio").exists());
        assert!(!any_audio_files_under(folder.path()));
        assert!(!folder.path().join("recovery.json").exists());
    }

    fn settle_topics(engine: &mut Engine) {
        use std::time::{Duration, Instant};
        let until = Instant::now() + Duration::from_secs(2);
        while engine.live_list_pending_input().is_some() {
            assert!(Instant::now() < until, "live list reply did not settle");
            std::thread::sleep(Duration::from_millis(5));
            engine.poll_live_list();
        }
    }

    fn fictional_topic_session() -> (Engine, u64) {
        use crate::cue_evaluator::{Cancellation, Evaluator, Failure, Request, Worker};
        use crate::engine::{
            ConversationScope, ProcessingLocation, ProcessorConfiguration, ProcessorDisclosure,
        };
        use crate::live_list::net::{ListEvaluator, ListWorker};
        use std::sync::atomic::AtomicBool;
        use std::time::{Duration, Instant};

        struct QuietCue;
        impl Evaluator for QuietCue {
            fn evaluate(&mut self, request: &Request, _: &Cancellation) -> Result<String, Failure> {
                let id = request
                    .sources()
                    .last()
                    .map(|s| s.id.clone())
                    .unwrap_or_default();
                Ok(
                    serde_json::json!({"action": "quiet", "cue": null, "sourceIds": [id]})
                        .to_string(),
                )
            }
        }

        struct TopicReply;
        impl ListEvaluator for TopicReply {
            fn evaluate(
                &mut self,
                input: &str,
                _: Instant,
                _: &AtomicBool,
            ) -> Result<String, Failure> {
                let request: serde_json::Value = serde_json::from_str(input).unwrap();
                let text = if request["closing"] == true {
                    "Fictional delivery date"
                } else {
                    "Fictional orchard crates"
                };
                Ok(serde_json::json!({
                    "ops": [{
                        "op": "add",
                        "id": null,
                        "into": null,
                        "section": "topic",
                        "text": text,
                        "ownerName": null,
                        "ownerSpeakerOf": null,
                        "due": null,
                        "reason": null,
                        "sourceIds": [request["newFrom"]]
                    }]
                })
                .to_string())
            }
        }

        let processor = ProcessorConfiguration::new(
            "fictional".into(),
            1,
            "fixture-v1".into(),
            ProcessingLocation::OnDevice,
            "fictional-policy-v1".into(),
            ProcessorDisclosure::new(
                "Fictional worker".into(),
                "Fictional in-memory test only.".into(),
            )
            .unwrap(),
        )
        .unwrap()
        .with_live_list()
        .unwrap();
        let worker = Worker::start(QuietCue, Duration::from_secs(5)).unwrap();
        let list_worker = ListWorker::start(TopicReply, Duration::from_secs(5)).unwrap();
        let mut engine =
            Engine::live_with_evaluator(worker, processor).with_shipped_live_list(list_worker);
        engine.start().unwrap();
        engine.set_sources(SessionSources::system_audio());
        let review = engine
            .review_processing(ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        engine.approve_processing(review).unwrap();
        engine.advance(2_000);
        let session = engine.session();
        engine
            .ingest_from(
                session,
                LineOrigin::Microphone,
                Segment {
                    end_ms: None,
                    id: "fictional-mic-1".into(),
                    at_ms: 1_000,
                    speaker: "You".into(),
                    speaker_id: None,
                    text: "We can deliver the fictional crates on Friday.".into(),
                },
            )
            .unwrap();
        while engine.state.elapsed_ms < 60_000 {
            engine.advance(1_000);
        }
        settle_topics(&mut engine);
        assert_eq!(
            engine.state.live_list.as_ref().unwrap().items[0].text,
            "Fictional orchard crates"
        );

        (engine, session)
    }

    #[test]
    fn dock_keep_retires_stop_checkpoint_after_a_closing_topic() {
        let folder = TempFolder::new("dock-keep");
        let reopen = || Store::open(Some(folder.path().to_path_buf()), false);
        let store = reopen();
        let (mut engine, session) = fictional_topic_session();
        store.begin_capture(&engine);
        engine.advance(1_000);
        engine
            .ingest_from(
                session,
                LineOrigin::Application,
                Segment {
                    end_ms: None,
                    id: "fictional-call-2".into(),
                    at_ms: 61_000,
                    speaker: "Them".into(),
                    speaker_id: None,
                    text: "Delivery is now planned for Saturday.".into(),
                },
            )
            .unwrap();
        engine.begin_live_stop();
        assert!(engine.live_list_pending_input().is_some());
        assert!(engine.finish_live_stop(session));
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let notes = crate::saved_meeting_notes::SavedNotes::default();
        let recordings = Mutex::new(recording_lifecycle::State::default());
        assert_eq!(
            handle_live_session_ended(
                &store,
                AfterSessionKeep::Ask,
                &state,
                &keeping,
                &notes,
                &recordings,
                session,
                false
            ),
            StopOutcome::Publish
        );
        let checkpoint = reopen().next_offer().unwrap();
        let topics = checkpoint.content.live_list.unwrap();
        assert_eq!(topics.len(), 1);
        assert!(store.list(None).meetings.is_empty());

        let mut runtime = state.0.lock().unwrap();
        assert_eq!(
            runtime.end_prompt.as_ref().unwrap().state,
            EndPromptState::Ask
        );
        settle_topics(&mut runtime.engine);

        // Same snapshot and blocking publication as the dock's Keep action.
        let (content, allowance) = runtime.engine.keepable_with_allowance(false).unwrap();
        let title = runtime
            .engine
            .meeting_title()
            .map(str::to_string)
            .unwrap_or_else(|| default_title(content.started_at_ms));
        let (saved, _) = publish_session(
            &mut runtime,
            &keeping,
            &store,
            &notes,
            session,
            &title,
            false,
            content,
            allowance,
            |_, _| None,
        )
        .unwrap();
        drop(runtime);
        let reopened = reopen();
        assert_eq!(reopened.list(None).meetings.len(), 1);
        let saved = reopened.open_meeting(&saved.id).unwrap().content;
        assert_eq!(saved.transcript, checkpoint.content.transcript);
        let kept = saved.live_list.unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0], topics[0]);
        assert_eq!(kept[1].text, "Fictional delivery date");
        assert_eq!(kept[1].sources_at_ms, [61_000]);
        assert!(reopened.read_recovery().is_none());
    }

    #[test]
    fn failed_or_superseded_keep_preserves_recovery() {
        let folder = TempFolder::new("failed-keep");
        let reopen = || Store::open(Some(folder.path().join("meetings")), false);
        let store = reopen();
        let (mut engine, session) = live_fictional_session(false);
        store.begin_capture(&engine);
        engine.end();
        write_recovery(&store, &engine);
        let original = reopen().read_recovery().unwrap();
        let mut runtime = Runtime {
            engine,
            ..Runtime::default()
        };
        let keeping = Keeping::default();
        let notes = crate::saved_meeting_notes::SavedNotes::default();
        let attempt = |runtime: &mut Runtime, content, allowance| {
            publish_session(
                runtime,
                &keeping,
                &store,
                &notes,
                session,
                "Orchard",
                false,
                content,
                allowance,
                |_, _| panic!("failed save took the recording"),
            )
        };
        let (content, allowance) = runtime.engine.keepable_with_allowance(false).unwrap();
        store.fail_next_index_commit_for_test();
        assert!(attempt(&mut runtime, content, allowance).is_err());
        assert_eq!(reopen().read_recovery().unwrap(), original);

        // A delayed worker resumes after a replacement session has stopped.
        let (content, allowance) = runtime.engine.keepable_with_allowance(false).unwrap();
        runtime.engine.start().unwrap();
        store.begin_capture(&runtime.engine);
        runtime.engine.state.notes = "Fictional new delivery".into();
        runtime.engine.end();
        write_recovery(&store, &runtime.engine);
        let copies = || {
            let newest = fs::read(folder.path().join("meetings/recovery.json")).unwrap();
            // The failed save waits in front of the newer session.
            assert_eq!(reopen().read_recovery().unwrap(), original);
            newest
        };
        let newer = copies();
        assert!(String::from_utf8_lossy(&newer).contains("Fictional new delivery"));
        assert!(matches!(
            attempt(&mut runtime, content, allowance),
            Err(Error::Revision)
        ));
        assert_eq!(copies(), newer);
        assert!(store.list(None).meetings.is_empty());
    }

    #[test]
    fn successful_keep_preserves_a_different_checkpoint() {
        for (same_capture, queued) in [(false, false), (true, false), (true, true)] {
            let folder = TempFolder::new("other-checkpoint");
            let root = folder.path().join("meetings");
            let store = Store::open(Some(root.clone()), false);
            let (mut engine, session) = live_fictional_session(false);
            store.begin_capture(&engine);
            engine.end();
            let (content, allowance) = engine.keepable_with_allowance(false).unwrap();
            let mut other = recovery_of(&engine).unwrap();
            if same_capture {
                other.content.duration_ms += 1000;
            } else {
                // Even a matching clock and transcript cannot identify a capture.
                other.content.recording_ids = vec![crate::meeting_history::new_id().unwrap()];
            }
            write_recovery(&store, &engine);
            // An undecided older meeting is offered before recovery.json.
            // Its presence must not authorize deleting a newer checkpoint.
            let pending = root
                .join("undecided")
                .join(crate::meeting_history::new_id().unwrap());
            if queued {
                let mut older = recovery_of(&engine).unwrap();
                older.content.recording_ids = vec![crate::meeting_history::new_id().unwrap()];
                store.write_recovery(&older).unwrap();
                fs::create_dir_all(pending.parent().unwrap()).unwrap();
                fs::rename(root.join("recovery.json"), &pending).unwrap();
            }
            let mut expected = None;
            let mut runtime = Runtime {
                engine,
                ..Runtime::default()
            };
            publish_session(
                &mut runtime,
                &Keeping::default(),
                &store,
                &crate::saved_meeting_notes::SavedNotes::default(),
                session,
                "Orchard",
                false,
                content,
                allowance,
                |_, _| {
                    // Replace the file after publication but before cleanup.
                    store.write_recovery(&other).unwrap();
                    expected = Some(fs::read(root.join("recovery.json")).unwrap());
                    None
                },
            )
            .unwrap();
            if queued {
                assert!(pending.exists());
            }
            assert_eq!(
                fs::read(root.join("recovery.json")).unwrap(),
                expected.unwrap()
            );
            let reopened = Store::open(Some(root), false);
            assert!(reopened.read_recovery().is_some());
        }
    }

    #[test]
    fn stopping_under_dont_keep_omits_live_list_and_clears_recovery_with_live_list() {
        let folder = TempFolder::new("dont-keep-live-list");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let (mut engine, session) = fictional_topic_session();
        store.begin_capture(&engine);
        // Mid-session recovery.json contains the live-list topic.
        write_recovery(&store, &engine);
        let recovery_text = fs::read_to_string(folder.path().join("recovery.json")).unwrap();
        assert!(recovery_text.contains("Fictional orchard crates"));
        assert!(recovery_text.contains("liveList"));

        // Stopping under Don't keep saves no meeting and clears recovery.json completely.
        engine.end();
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        let keeping = Keeping::default();
        let notes = crate::saved_meeting_notes::SavedNotes::default();
        let recordings = Mutex::new(recording_lifecycle::State::default());

        let outcome = handle_live_session_ended(
            &store,
            AfterSessionKeep::Off,
            &state,
            &keeping,
            &notes,
            &recordings,
            session,
            false,
        );
        assert_eq!(outcome, StopOutcome::None);
        assert!(store.list(None).meetings.is_empty());
        assert!(!folder.path().join("recovery.json").exists());
        assert!(store.read_recovery().is_none());
    }

    #[test]
    fn live_session_delete_refusal_preserves_series_and_deletion_counter() {
        let folder = TempFolder::new("live-delete-series");
        let store = Store::open(Some(folder.path().to_path_buf()), false);
        let make = |started_at_ms: u64, heading: &str| Content {
            recording_ids: Vec::new(),
            transcript_cut: None,
            cue_outcomes: None,
            cue_outcome_history: None,
            started_at_ms,
            duration_ms: 60_000,
            sources: crate::meeting_history::Sources::Microphone,
            application: None,
            transcribed_by: None,
            transcript: vec![],
            speaker_names: Default::default(),
            speaker_merges: Default::default(),
            notes: String::new(),
            focus: vec![],
            cues: vec![],
            meeting_notes: Some(format!("### Decisions\n\n- {heading}\n")),
            meeting_notes_edit: None,
            meeting_notes_original_retained: false,
            meeting_notes_generation: None,
            ended_automatically: None,
            microphone: None,
            gaps: vec![],
            live_list: None,
            questions_asked: None,
            notes_revision: None,
            commitments: Vec::new(),
            screens: Vec::new(),
        };
        let m1 = store
            .keep("Beacon 1", make(1_796_000_000_000, "Beacon 1 decision."))
            .unwrap();
        let m2 = store
            .keep("Beacon 2", make(1_796_100_000_000, "Beacon 2 decision."))
            .unwrap();
        let series = store
            .create_series(
                "Beacon series",
                &[
                    MeetingRef {
                        id: m1.id.clone(),
                        revision: m1.revision,
                    },
                    MeetingRef {
                        id: m2.id.clone(),
                        revision: m2.revision,
                    },
                ],
            )
            .unwrap();
        let view = store.read_series_loose_ends(&series.id).unwrap();

        let mut engine = Engine::live();
        engine.start().unwrap();
        let state = AppState(Mutex::new(Runtime {
            engine,
            ..Runtime::default()
        }));
        assert_eq!(
            delete_meeting_in(&store, &state, &m1.id).unwrap_err(),
            DELETE_WHILE_LIVE
        );
        assert_eq!(
            delete_all_in(&store, &state, &Keeping::default(), None).unwrap_err(),
            DELETE_WHILE_LIVE
        );
        assert_eq!(store.deletion_counter(), 0);
        assert!(store.verify_series_provenance(&view.provenance).is_ok());
        assert_eq!(store.list_series().unwrap().series.len(), 1);

        // Once the live session ends, deletion proceeds, increments counter, and invalidates provenance.
        state.0.lock().unwrap().engine.end();
        delete_meeting_in(&store, &state, &m1.id).unwrap();
        assert_eq!(store.deletion_counter(), 1);
        assert!(store.list_series().unwrap().series.is_empty());
        assert_eq!(
            store.verify_series_provenance(&view.provenance),
            Err(Error::SourceUnverifiedAfterDeletion)
        );
    }
}

#[cfg(test)]
#[path = "deletion_retention_tests.rs"]
mod deletion_retention_tests;

#[cfg(test)]
#[path = "next_call_command_tests.rs"]
mod next_call_command_tests;

#[cfg(test)]
#[path = "recovery_commitments_tests.rs"]
mod recovery_commitments_tests;
