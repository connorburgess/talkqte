use crate::{
    llm_provider,
    meeting_history::{Meeting, Store},
    meeting_qa::{self, Answer, Entry, Record, SavedQuestions, Scope, Source},
    provider_keys, AppState,
};
use serde::Deserialize;
use tauri::{Emitter, Manager};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SavedRef {
    pub(crate) id: String,
    pub(crate) revision: u64,
}
impl SavedRef {
    fn source(&self) -> Source {
        Source::Saved {
            id: self.id.clone(),
            revision: self.revision,
        }
    }
}
const CHANGED: &str = "The selected saved meeting changed or is unavailable. Reopen it before asking. No answer was added.";

const WITHDRAWN: &str = "Question cancelled, expired, or its source changed. No answer was added.";

/// Caller holds the matching source/record guard through acceptance and auth.
fn finish_question(
    record: &mut Record,
    prepared: &meeting_qa::Prepared,
    question: String,
    outcome: meeting_qa::NetworkResult,
    credential_revision: Option<provider_keys::CredentialRevision>,
    keys: &provider_keys::Keys,
) -> Result<Answer, String> {
    if !record.finish(prepared, question, &outcome.answer) {
        return Err(WITHDRAWN.into());
    }
    if outcome.rejected {
        if let Some(revision) = credential_revision {
            keys.mark_rejected(&revision);
        }
    }
    outcome.answer
}

/// Store -> saved record is the only nested lock order here, and the session
/// (`AppState`) is never locked inside either: a stopping call takes the
/// session and then the store. What a path needs to know about the session it
/// asks first, with neither held. Never holds either during transport, key
/// access, or an async wait. Disk work stays off the UI.
async fn saved_access<T: Send + 'static>(
    app: &tauri::AppHandle,
    selected: SavedRef,
    work: impl FnOnce(&mut Record, &Meeting) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        with_saved(
            &app.state::<Store>(),
            &app.state::<SavedQuestions>(),
            &selected,
            work,
        )
    })
    .await
    .map_err(|_| "Ask worker stopped.".to_string())?
}

fn with_saved<T>(
    store: &Store,
    questions: &SavedQuestions,
    selected: &SavedRef,
    work: impl FnOnce(&mut Record, &Meeting) -> Result<T, String>,
) -> Result<T, String> {
    let result = store.with_question_snapshot(&selected.id, selected.revision, |meeting| {
        let mut record = questions.0.lock().map_err(|_| "Ask unavailable.")?;
        work(&mut record, meeting)
    });
    match result {
        Ok(value) => value,
        Err(_) => {
            // Invalidate chat/tickets as well as withholding the answer/auth
            // side effect. Keep the process-lifetime ledger unchanged.
            let mut record = questions.0.lock().map_err(|_| "Ask unavailable.")?;
            let source = selected.source();
            if record.source() == Some(&source) {
                record.forget();
            }
            record.forget_selected(&source);
            record.forget_draft(&source);
            Err(CHANGED.into())
        }
    }
}

#[tauri::command]
pub async fn question_scope(
    app: tauri::AppHandle,
    saved: Option<SavedRef>,
    reset_conversation: Option<bool>,
) -> Result<Scope, String> {
    if let Some(selected) = saved {
        let source = selected.source();
        saved_access(&app, selected, move |record, meeting| {
            if reset_conversation == Some(true) {
                record.forget();
            }
            record.prepare_with_screens(
                meeting_qa::saved_lines(meeting),
                &meeting.content.screens,
                source,
                false,
                llm_provider::resolved_cue_model(),
            )
        })
        .await
    } else {
        let state = app.state::<AppState>();
        let mut runtime = state.0.lock().map_err(|_| "Notebook unavailable.")?;
        if reset_conversation == Some(true) {
            runtime.engine.meeting_qa.forget();
        }
        runtime.engine.question_scope()
    }
}
#[tauri::command]
pub async fn question_history(
    app: tauri::AppHandle,
    saved: Option<SavedRef>,
) -> Result<Vec<Entry>, String> {
    if let Some(selected) = saved {
        let source = selected.source();
        saved_access(&app, selected, move |record, _| {
            Ok(if record.source() == Some(&source) {
                record.history()
            } else {
                vec![]
            })
        })
        .await
    } else {
        Ok(app
            .state::<AppState>()
            .0
            .lock()
            .map_err(|_| "Notebook unavailable.")?
            .engine
            .meeting_qa
            .history())
    }
}
#[tauri::command]
pub fn cancel_question(
    app: tauri::AppHandle,
    ticket: String,
    saved: Option<SavedRef>,
    close: Option<bool>,
) -> Result<(), String> {
    let close = close == Some(true);
    if saved.is_none() {
        cancel_in(
            &mut app
                .state::<AppState>()
                .0
                .lock()
                .map_err(|_| "Notebook unavailable.")?
                .engine
                .meeting_qa,
            &ticket,
            close,
        );
    }
    // The session's lock is released before the saved record's is taken.
    let state = app.state::<SavedQuestions>();
    let mut record = state.0.lock().map_err(|_| "Ask unavailable.")?;
    cancel_saved(
        &mut record,
        &ticket,
        saved.map(|selected| selected.source()).as_ref(),
        close,
    );
    Ok(())
}

/// Cancel in one record. A selection's ticket withdraws only the selection.
fn cancel_in(record: &mut Record, ticket: &str, close: bool) {
    if record.cancel_selected(ticket) {
        return;
    }
    if close {
        record.close_ticket(ticket);
    } else {
        record.cancel_ticket(ticket);
    }
}

/// Cancel in the saved-meeting record. A draft is only ever a saved
/// meeting's, so its ticket withdraws it whether or not the caller named the
/// meeting, and withdraws nothing else. Any other ticket acts only when
/// `named` is the meeting whose chat is open, or the ticket is a selection's.
pub(crate) fn cancel_saved(record: &mut Record, ticket: &str, named: Option<&Source>, close: bool) {
    if record.cancel_draft(ticket) {
        return;
    }
    let Some(named) = named else {
        return;
    };
    // A selection's ticket is its own; it does not open the saved chat.
    if record.source() == Some(named) || record.selected_ticket(ticket) {
        cancel_in(record, ticket, close);
    }
}
pub(crate) type Sent<T = Answer> = (
    meeting_qa::NetworkResult<T>,
    Option<provider_keys::CredentialRevision>,
);
fn unsent<T>(message: &str) -> Sent<T> {
    (
        meeting_qa::NetworkResult {
            answer: Err(message.into()),
            rejected: false,
        },
        None,
    )
}
/// The one place a question leaves this computer: one request, no retry.
fn transport(request: &meeting_qa::Prepared) -> Sent {
    carry(
        request,
        || {
            provider_keys::global()
                .get_with_revision(request.target.provider.key_provider())
                .ok()
        },
        |key| meeting_qa::network(request, key),
    )
}
pub(crate) fn carry<T>(
    request: &meeting_qa::Prepared,
    key: impl FnOnce() -> Option<(provider_keys::Secret, provider_keys::CredentialRevision)>,
    post: impl FnOnce(provider_keys::Secret) -> meeting_qa::NetworkResult<T>,
) -> Sent<T> {
    if request.cancelled() {
        return unsent("Question cancelled.");
    }
    let Some((key, revision)) = key() else {
        // No key, or one the Keychain would not give.
        return unsent(&format!(
            "TalkQTE has no {} key it can read. Check your keys in Settings before asking.",
            request.scope.provider_name
        ));
    };
    // Reading the key can wait on a system prompt. Look again.
    if !request.leave() {
        return unsent("Question cancelled.");
    }
    (post(key), Some(revision))
}
#[tauri::command]
pub async fn ask_question(
    app: tauri::AppHandle,
    ticket: String,
    question: String,
    saved: Option<SavedRef>,
) -> Result<Answer, String> {
    let flight = meeting_qa::Flight::acquire()?;
    let target = llm_provider::resolved_cue_model();
    let sent_question = question.clone();
    let p = if let Some(selected) = saved.clone() {
        let source = selected.source();
        let store_app = app.clone();
        saved_access(&app, selected, move |record, meeting| {
            if !record.matches_saved(meeting) || record.source() != Some(&source) {
                return Err(CHANGED.into());
            }
            let request = record.begin(&ticket, &question, &target)?;
            store_app
                .state::<Store>()
                .track_question(&meeting.id, request.withdrawal())
                .map_err(|_| CHANGED.to_string())?;
            Ok(request)
        })
        .await?
    } else {
        app.state::<AppState>()
            .0
            .lock()
            .map_err(|_| "Notebook unavailable.")?
            .engine
            .begin_question(&ticket, &question, &target)?
    };
    let request = p.clone();
    let (outcome, credential_revision) = tauri::async_runtime::spawn_blocking(move || {
        let _flight = flight;
        transport(&request)
    })
    .await
    .unwrap_or_else(|_| unsent("The answer worker stopped. You can retry."));
    let complete = move |record: &mut Record| {
        // Acceptance and auth effects share the source/record lock. Never mark a
        // credential rejected because a withdrawn/edited/deleted source replied.
        finish_question(
            record,
            &p,
            sent_question,
            outcome,
            credential_revision,
            provider_keys::global(),
        )
    };
    if let Some(selected) = saved {
        saved_access(&app, selected, move |record, meeting| {
            if !record.matches_saved(meeting) {
                record.forget();
                return Err(CHANGED.into());
            }
            complete(record)
        })
        .await
    } else {
        complete(
            &mut app
                .state::<AppState>()
                .0
                .lock()
                .map_err(|_| "Notebook unavailable.")?
                .engine
                .meeting_qa,
        )
    }
}
/// Reviews exactly the lines the person selected; sends nothing. Its own
/// command, not an option of `question_scope`, because leaving that option
/// out would mean the whole transcript. The page names lines, never words.
#[tauri::command]
pub async fn selected_lines_scope(
    app: tauri::AppHandle,
    source: Source,
    lines: Vec<String>,
) -> Result<Scope, String> {
    blocking(move || {
        let target = llm_provider::resolved_cue_model();
        match source {
            Source::Saved { id, revision } => selected_saved_scope(
                &app.state::<Store>(),
                &app.state::<SavedQuestions>(),
                &SavedRef { id, revision },
                &lines,
                target,
            ),
            Source::Current { session } => live(&app.state::<AppState>())?
                .engine
                .selected_scope(&session, &lines, target),
        }
    })
    .await
}

/// Sends one question about the reviewed lines, once.
#[tauri::command]
pub async fn ask_selected_lines(
    app: tauri::AppHandle,
    source: Source,
    ticket: String,
    question: String,
) -> Result<Answer, String> {
    let flight = meeting_qa::Flight::acquire()?;
    let target = llm_provider::resolved_cue_model();
    let send = move |request: &meeting_qa::Prepared| {
        let _flight = flight;
        transport(request)
    };
    let (begin_app, asked) = (app.clone(), question.clone());
    match source {
        Source::Saved { id, revision } => {
            let saved = SavedRef { id, revision };
            let selected = saved.clone();
            send_once(
                move || {
                    begin_selected_saved(
                        &begin_app.state::<Store>(),
                        &begin_app.state::<SavedQuestions>(),
                        &selected,
                        &ticket,
                        &asked,
                        &target,
                    )
                },
                send,
                move |request, sent| {
                    finish_selected_saved(
                        &app.state::<Store>(),
                        &app.state::<SavedQuestions>(),
                        &saved,
                        request,
                        question,
                        sent,
                        provider_keys::global(),
                    )
                },
            )
            .await
        }
        Source::Current { session } => {
            send_once(
                move || {
                    live(&begin_app.state::<AppState>())?
                        .engine
                        .begin_selected_question(&session, &ticket, &asked, &target)
                },
                send,
                move |request, sent| {
                    finish_selected_live(
                        &mut live(&app.state::<AppState>())?.engine,
                        request,
                        question,
                        sent,
                        provider_keys::global(),
                    )
                },
            )
            .await
        }
    }
}

fn live(state: &AppState) -> Result<std::sync::MutexGuard<'_, crate::Runtime>, String> {
    state.0.lock().map_err(|_| "Notebook unavailable.".into())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "Ask worker stopped.".to_string())?
}

/// Only a request `begin` accepted reaches `send`, once. No lock is held
/// while it is out.
pub(crate) async fn send_once<T: Send + 'static, R: Send + 'static>(
    begin: impl FnOnce() -> Result<meeting_qa::Prepared, String> + Send + 'static,
    send: impl FnOnce(&meeting_qa::Prepared) -> Sent<T> + Send + 'static,
    complete: impl FnOnce(&meeting_qa::Prepared, Sent<T>) -> Result<R, String> + Send + 'static,
) -> Result<R, String> {
    let prepared = blocking(begin).await?;
    let request = prepared.clone();
    let sent = tauri::async_runtime::spawn_blocking(move || send(&request))
        .await
        .unwrap_or_else(|_| unsent("The answer worker stopped. You can retry."));
    blocking(move || complete(&prepared, sent)).await
}

const SELECTED_MEETING_CHANGED: &str = "This saved meeting was edited or deleted, so the lines you selected can’t be used. Nothing was sent. If the meeting is still there, open it again and select the lines.";
const MEETING_CHANGED_LATE: &str =
    "This saved meeting was edited or deleted before an answer arrived, so there is no answer to show.";
const LINES_CHANGED_LATE: &str = "The lines you selected changed before an answer arrived: one was removed or marked as a likely echo, or another line arrived between them. There is no answer to show.";
const SELECTED_WITHDRAWN: &str =
    "The question was cancelled, took too long or its session ended. There is no answer to show.";

/// Why a selected question has no answer, and whether it had gone out.
fn withdrawn(why: &str, request: &meeting_qa::Prepared) -> String {
    if request.has_left() {
        format!("{why} The question may already have been sent and billed.")
    } else {
        format!("{why} Nothing was sent.")
    }
}

pub(crate) fn selected_saved_scope(
    store: &Store,
    questions: &SavedQuestions,
    saved: &SavedRef,
    ids: &[String],
    target: llm_provider::ResolvedModel,
) -> Result<Scope, String> {
    with_saved(store, questions, saved, |record, meeting| {
        record.prepare_selected(
            ids,
            meeting_qa::saved_lines(meeting),
            saved.source(),
            target,
        )
    })
    .map_err(|error| reword(error, SELECTED_MEETING_CHANGED))
}

pub(crate) fn begin_selected_saved(
    store: &Store,
    questions: &SavedQuestions,
    saved: &SavedRef,
    ticket: &str,
    question: &str,
    target: &llm_provider::ResolvedModel,
) -> Result<meeting_qa::Prepared, String> {
    with_saved(store, questions, saved, |record, meeting| {
        let request = record.begin_selected(
            ticket,
            question,
            target,
            &saved.source(),
            meeting_qa::saved_lines(meeting),
        )?;
        // An edit or deletion from here on withdraws the request.
        if store
            .track_question(&meeting.id, request.withdrawal())
            .is_err()
        {
            record.cancel_selected(ticket);
            return Err(CHANGED.into());
        }
        Ok(request)
    })
    .map_err(|error| reword(error, SELECTED_MEETING_CHANGED))
}

pub(crate) fn finish_selected_saved(
    store: &Store,
    questions: &SavedQuestions,
    saved: &SavedRef,
    request: &meeting_qa::Prepared,
    question: String,
    (outcome, revision): Sent,
    keys: &provider_keys::Keys,
) -> Result<Answer, String> {
    // The same revision holds the same lines; any edit is refused here.
    with_saved(store, questions, saved, |record, _| {
        finish_question(record, request, question, outcome, revision, keys)
    })
    .map_err(|error| match error.as_str() {
        CHANGED => withdrawn(MEETING_CHANGED_LATE, request),
        WITHDRAWN => withdrawn(SELECTED_WITHDRAWN, request),
        _ => error,
    })
}

pub(crate) fn finish_selected_live(
    engine: &mut crate::engine::Engine,
    request: &meeting_qa::Prepared,
    question: String,
    (outcome, revision): Sent,
    keys: &provider_keys::Keys,
) -> Result<Answer, String> {
    // The engine withdrew it when the lines changed; this says why.
    let changed = request.scope.source
        == (Source::Current {
            session: engine.state.session.clone(),
        })
        && !engine.selection_holds(request);
    finish_question(
        &mut engine.meeting_qa,
        request,
        question,
        outcome,
        revision,
        keys,
    )
    .map_err(|error| match error.as_str() {
        WITHDRAWN if changed => withdrawn(LINES_CHANGED_LATE, request),
        WITHDRAWN => withdrawn(SELECTED_WITHDRAWN, request),
        _ => error,
    })
}

const DRAFT_SAVED_ONLY: &str =
    "A follow-up can be drafted from a saved meeting only. Nothing was sent.";
const DRAFT_RUNNING: &str =
    "This meeting's call is running again. Nothing was sent. Stop it first.";
const DRAFT_STARTING: &str = "A call is starting. Nothing was sent. Try again in a moment.";
const DRAFT_UNSAVED: &str = "This meeting's call has ended and its new lines are not saved yet. Nothing was sent. Try again once the meeting is saved.";
const DRAFT_MEETING_CHANGED: &str = "This saved meeting was edited or deleted, so the lines you reviewed can’t be used. Nothing was sent. If the meeting is still there, review its marks again.";
const DRAFT_MEETING_CHANGED_LATE: &str =
    "This saved meeting was edited or deleted before a draft arrived, so there is no draft to show.";
const DRAFT_MARKS_CHANGED_LATE: &str = "A mark in this meeting was added or removed before a draft arrived, so there is no draft to show.";
const DRAFT_RUNNING_LATE: &str =
    "This meeting's call started running again before a draft arrived, so there is no draft to show.";
const DRAFT_STARTING_LATE: &str =
    "A call started before a draft arrived, so there is no draft to show.";
const DRAFT_UNSAVED_LATE: &str = "This meeting's call ended before a draft arrived and its new lines are not saved yet, so there is no draft to show.";
const DRAFT_WITHDRAWN: &str = "The draft was cancelled or took too long, or a mark in this meeting changed while it waited. There is no draft to show.";

/// Every draft message that follows Send ends with what happened to the
/// request: nothing left this computer, or it may have been sent and billed.
fn draft_settled(why: &str, request: &meeting_qa::Prepared) -> String {
    if why.contains("Nothing was sent") || why.contains("billed") {
        why.into()
    } else if request.has_left() {
        format!("{why} The request may already have been sent and billed.")
    } else {
        format!("{why} Nothing was sent.")
    }
}

/// What a call is doing that keeps a draft from a saved meeting back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    /// A call is starting from the session this meeting was kept from. It
    /// may be a resume of this meeting or a new call: until it has started
    /// there is no telling which.
    Starting,
    /// A call that continues this meeting is running or still finishing.
    Running,
    /// A call that continued this meeting has ended, and the lines it added
    /// are not in the saved meeting: not yet, or the save failed.
    Unsaved,
}

impl Call {
    fn refusal(self) -> &'static str {
        match self {
            Call::Starting => DRAFT_STARTING,
            Call::Running => DRAFT_RUNNING,
            Call::Unsaved => DRAFT_UNSAVED,
        }
    }
    fn late(self) -> &'static str {
        match self {
            Call::Starting => DRAFT_STARTING_LATE,
            Call::Running => DRAFT_RUNNING_LATE,
            Call::Unsaved => DRAFT_UNSAVED_LATE,
        }
    }
}

/// Whether a call keeps a draft from the saved meeting `id` back: one that
/// continues it (resumed from it, or the session it was kept from) and is
/// starting, running or still finishing, or one that has ended without its
/// lines reaching the saved meeting. Such a call adds lines to that meeting.
pub(crate) fn call_state(
    runtime: &crate::Runtime,
    keeping: &crate::meeting_history_commands::Keeping,
    id: &str,
) -> Option<Call> {
    let engine = &runtime.engine;
    let continues = crate::meeting_history_commands::kept_to_resume(engine, keeping)
        .is_some_and(|(kept, _)| kept == id);
    if !continues {
        return None;
    }
    if runtime.live_session_starting() {
        return Some(Call::Starting);
    }
    if runtime.live_session_open() {
        return Some(Call::Running);
    }
    // Stopped. Until the stop has written the resumed part into the saved
    // meeting, the saved lines are not the whole meeting. A meeting that
    // is continued and was not kept from this session is one it resumed.
    let unsaved = engine.state.status == crate::engine::Status::Ended
        && !keeping.kept_from(engine.history_session());
    unsaved.then_some(Call::Unsaved)
}

/// There is no draft from a running session: its marks are not saved yet.
pub(crate) fn saved_only(source: Source) -> Result<SavedRef, String> {
    match source {
        Source::Saved { id, revision } => Ok(SavedRef { id, revision }),
        Source::Current { .. } => Err(DRAFT_SAVED_ONLY.into()),
    }
}

/// Asked with no other lock held: the session's lock is never taken inside
/// the store's or the saved record's. If the session can't be read, the
/// answer is a running call, so nothing is sent.
fn call_now(app: &tauri::AppHandle, id: &str) -> Option<Call> {
    app.state::<AppState>()
        .0
        .lock()
        .map_or(Some(Call::Running), |runtime| {
            call_state(
                &runtime,
                &app.state::<crate::meeting_history_commands::Keeping>(),
                id,
            )
        })
}

/// A refusal made before anything left says so, whatever else it says.
fn unsent_draft(error: String) -> String {
    if error.contains("Nothing was sent") {
        error
    } else {
        format!("{error} Nothing was sent.")
    }
}

/// Reviews the lines a follow-up would be drafted from: each named mark's
/// line with the two lines before and after it. Sends nothing. Its own
/// command, so that leaving out the marks is an error and never "every
/// mark" or the whole transcript. The page names lines, never words.
#[tauri::command]
pub async fn marks_draft_scope(
    app: tauri::AppHandle,
    source: Source,
    marks: Vec<String>,
) -> Result<Scope, String> {
    let saved = saved_only(source)?;
    blocking_draft(move || {
        marks_saved_scope(
            &app.state::<Store>(),
            &app.state::<SavedQuestions>(),
            &saved,
            &marks,
            llm_provider::resolved_cue_model(),
            |id| call_now(&app, id),
        )
    })
    .await
}

/// `blocking` for work that sends nothing: if the worker stops, that is said.
async fn blocking_draft<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    blocking(work).await.map_err(unsent_draft)
}

/// Sends the reviewed lines once and returns the checked draft. Nothing of
/// it is kept here.
#[tauri::command]
pub async fn draft_from_marks(
    app: tauri::AppHandle,
    source: Source,
    ticket: String,
) -> Result<meeting_qa::Draft, String> {
    let saved = saved_only(source)?;
    let flight =
        meeting_qa::Flight::acquire().map_err(|busy| format!("{busy} Nothing was sent."))?;
    let target = llm_provider::resolved_cue_model();
    let (begin_app, send_app, selected) = (app.clone(), app.clone(), saved.clone());
    let meeting = saved.id.clone();
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let was_accepted = accepted.clone();
    send_once(
        move || {
            let request = begin_marks_saved(
                &begin_app.state::<Store>(),
                &begin_app.state::<SavedQuestions>(),
                &selected,
                &ticket,
                &target,
                |id| call_now(&begin_app, id),
            )?;
            accepted.store(true, std::sync::atomic::Ordering::Release);
            Ok(request)
        },
        move |request| {
            let _flight = flight;
            carry_draft(
                request,
                || {
                    provider_keys::global()
                        .get_with_revision(request.target.provider.key_provider())
                        .ok()
                },
                || call_now(&send_app, &meeting).is_some(),
                |key| meeting_qa::network_with(request, key, meeting_qa::check_draft),
            )
        },
        move |request, sent| {
            finish_marks_saved(
                &app.state::<Store>(),
                &app.state::<SavedQuestions>(),
                &saved,
                request,
                sent,
                provider_keys::global(),
                |id| call_now(&app, id),
            )
        },
    )
    .await
    .map_err(|error| {
        draft_message(
            error,
            was_accepted.load(std::sync::atomic::Ordering::Acquire),
        )
    })
}

/// Every message from Send says what happened to the request. One that
/// says neither (a worker that stopped) gets the statement that is true of
/// it: nothing was sent before Send was accepted, and after that it may
/// have been.
pub(crate) fn draft_message(error: String, accepted: bool) -> String {
    if error.contains("Nothing was sent") || error.contains("billed") {
        error
    } else if accepted {
        format!("{error} The request may already have been sent and billed.")
    } else {
        format!("{error} Nothing was sent.")
    }
}

pub(crate) fn marks_saved_scope(
    store: &Store,
    questions: &SavedQuestions,
    saved: &SavedRef,
    marks: &[String],
    target: llm_provider::ResolvedModel,
    call: impl FnOnce(&str) -> Option<Call>,
) -> Result<Scope, String> {
    // Asked before the store and the record are locked, never inside them.
    if let Some(call) = call(&saved.id) {
        return Err(call.refusal().into());
    }
    with_saved(store, questions, saved, |record, meeting| {
        let lines: Vec<_> = meeting_qa::saved_marked(meeting).collect();
        record.prepare_marks(marks, &lines, saved.source(), target)
    })
    .map_err(|error| unsent_draft(reword(error, DRAFT_MEETING_CHANGED)))
}

pub(crate) fn begin_marks_saved(
    store: &Store,
    questions: &SavedQuestions,
    saved: &SavedRef,
    ticket: &str,
    target: &llm_provider::ResolvedModel,
    call: impl FnOnce(&str) -> Option<Call>,
) -> Result<meeting_qa::Prepared, String> {
    // Asked before the store and the record are locked, never inside them.
    if let Some(call) = call(&saved.id) {
        return Err(call.refusal().into());
    }
    with_saved(store, questions, saved, |record, meeting| {
        let lines: Vec<_> = meeting_qa::saved_marked(meeting).collect();
        let request = record.begin_marks(ticket, target, &saved.source(), &lines)?;
        // An edit, a deletion or a changed mark from here on withdraws it.
        if store
            .track_draft(&meeting.id, request.withdrawal())
            .is_err()
        {
            record.cancel_draft(ticket);
            return Err(CHANGED.into());
        }
        Ok(request)
    })
    .map_err(|error| unsent_draft(reword(error, DRAFT_MEETING_CHANGED)))
}

/// The one place a draft leaves this computer. Reading the key can wait on
/// a system prompt, so the call is looked at once more after it: a draft
/// whose meeting is being continued does not go out.
pub(crate) fn carry_draft<T>(
    request: &meeting_qa::Prepared,
    key: impl FnOnce() -> Option<(provider_keys::Secret, provider_keys::CredentialRevision)>,
    running: impl FnOnce() -> bool,
    post: impl FnOnce(provider_keys::Secret) -> meeting_qa::NetworkResult<T>,
) -> Sent<T> {
    carry(
        request,
        || {
            let key = key();
            if running() {
                request
                    .withdrawal()
                    .store(true, std::sync::atomic::Ordering::Release);
            }
            key
        },
        post,
    )
}

pub(crate) fn finish_marks_saved(
    store: &Store,
    questions: &SavedQuestions,
    saved: &SavedRef,
    request: &meeting_qa::Prepared,
    (outcome, revision): Sent<meeting_qa::Draft>,
    keys: &provider_keys::Keys,
    call: impl FnOnce(&str) -> Option<Call>,
) -> Result<meeting_qa::Draft, String> {
    // Asked first, with neither lock held: a stopping call holds the session
    // while it waits for the store, so asking inside them could wait for ever.
    // It only words the message of a draft that was withdrawn.
    let call = call(&saved.id);
    // The same revision holds the same lines; any edit is refused here.
    with_saved(store, questions, saved, |record, meeting| {
        if !record.settle(request) {
            let lines: Vec<_> = meeting_qa::saved_marked(meeting).collect();
            let why = if let Some(call) = call {
                call.late()
            } else if request.scope.marks_stand(&lines).is_err() {
                DRAFT_MARKS_CHANGED_LATE
            } else {
                DRAFT_WITHDRAWN
            };
            return Err(draft_settled(why, request));
        }
        // As for a question: only a draft still accepted may mark its key.
        if outcome.rejected {
            if let Some(revision) = revision {
                keys.mark_rejected(&revision);
            }
        }
        outcome.answer
    })
    .map_err(|error| {
        if error == CHANGED {
            draft_settled(DRAFT_MEETING_CHANGED_LATE, request)
        } else {
            // Every other failure too, "Ask unavailable." among them, says
            // what happened to the request.
            draft_settled(&error, request)
        }
    })
}

fn reword(error: String, changed: &str) -> String {
    if error == CHANGED {
        changed.into()
    } else {
        error
    }
}
/// Explicit dock clicks alone focus the notebook. Passive cues never use this.
#[tauri::command]
pub fn open_meeting_panel(app: tauri::AppHandle, panel: String) -> Result<(), String> {
    if !matches!(panel.as_str(), "transcript" | "ask") {
        return Err("Unknown notebook panel.".into());
    }
    crate::menu_bar::show_notebook(&app);
    app.emit_to("main", "meeting:open-panel", panel)
        .map_err(|_| "Notebook unavailable.".into())
}

#[cfg(test)]
mod credential_tests {
    use super::*;
    use provider_keys::{KeyState, MemoryStore, Probe, ProbeResult, Provider, Secret};

    struct Offline;
    impl Probe for Offline {
        fn check(&self, _: Provider, _: &Secret) -> ProbeResult {
            panic!("Ask completion must not probe a provider");
        }
    }

    #[test]
    fn ask_auth_completion_requires_both_current_source_and_original_credential() {
        for model in [
            &llm_provider::ANTHROPIC_MODELS[0],
            &llm_provider::OPENAI_MODELS[0],
            &llm_provider::GEMINI_MODELS[0],
        ] {
            let target = llm_provider::ResolvedModel::from_curated(model);
            let provider = target.provider.key_provider();
            let text = match provider {
                Provider::Anthropic => "sk-ant-api03-FICTIONALfictional0123456789abcdefghij-_XYZ",
                Provider::OpenAi => "sk-proj-FICTIONALfictional0123456789abcdefghij-_XYZ",
                Provider::Gemini => "AIzaSyFICTIONALfictional0123456789abcdef",
                _ => unreachable!(),
            };
            for boundary in ["current", "replace", "remove", "readd", "cancel", "source"] {
                let keys =
                    provider_keys::Keys::new(Box::<MemoryStore>::default(), Box::new(Offline));
                keys.set(provider, text).unwrap();
                let mut record = Record::default();
                let scope = record
                    .prepare_source(
                        [meeting_qa::Line {
                            id: "fictional-line".into(),
                            at_ms: 0,
                            text: "The fictional greenhouse check is Saturday.".into(),
                        }],
                        Source::Current {
                            session: "fictional-session".into(),
                        },
                        false,
                        target.clone(),
                    )
                    .unwrap();
                let prepared = record
                    .begin(&scope.ticket, "When is the check?", &target)
                    .unwrap();
                let (_, revision) = keys.get_with_revision(provider).unwrap();
                // The original request is held here, then a source/credential
                // boundary occurs before the existing 401 outcome is released.
                match boundary {
                    "replace" => {
                        keys.set(provider, &format!("{text}replacement")).unwrap();
                    }
                    "remove" => {
                        keys.remove(provider).unwrap();
                    }
                    "readd" => {
                        keys.remove(provider).unwrap();
                        keys.set(provider, text).unwrap();
                    }
                    "cancel" => record.cancel(),
                    "source" => record.bind(Source::Saved {
                        id: "fictional-other".into(),
                        revision: 1,
                    }),
                    _ => {}
                }
                let outcome = meeting_qa::NetworkResult {
                    answer: Err("The provider rejected its key.".into()),
                    rejected: true,
                };
                assert!(finish_question(
                    &mut record,
                    &prepared,
                    "When is the check?".into(),
                    outcome,
                    Some(revision),
                    &keys
                )
                .is_err());
                assert_eq!(
                    keys.status().of(provider).state,
                    if boundary == "current" {
                        KeyState::Rejected
                    } else if boundary == "remove" {
                        KeyState::NotSet
                    } else {
                        KeyState::Set
                    }
                );
                assert!(record.history().is_empty());
            }
        }
    }
}
