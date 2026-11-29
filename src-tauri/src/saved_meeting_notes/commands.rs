//! Explicit saved-source operations. Store -> registry -> credential memo at
//! acceptance only. No store/registry guard survives key access or transport.
use super::{
    lifecycle::{ReviewPlan, ReviewedDraft, Source},
    SavedNotes,
};
use crate::{
    llm_provider,
    meeting_history::Store,
    meeting_notes::{self, Failure, Written},
    provider_keys::{self, KeyState},
};
use tauri::Manager;

fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or("Only the notebook can generate saved meeting notes.".into())
}

async fn access<T: Send + 'static>(
    app: &tauri::AppHandle,
    source: Source,
    work: impl FnOnce(
            &mut super::Registry,
            &crate::meeting_history::Meeting,
            crate::notes_allowance::Allowance,
            &Store,
        ) -> Result<T, String>
        + Send
        + 'static,
) -> Result<T, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Store>();
        app.state::<SavedNotes>().with_snapshot(
            &store,
            &source.id,
            source.revision,
            |state, meeting, allowance| work(state, meeting, allowance, &store),
        )
    })
    .await
    .map_err(|_| "Saved notes worker stopped; no summary was replaced.".to_string())?
}

#[tauri::command]
pub(crate) async fn saved_notes_plan(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    source: Source,
    include_notes: bool,
) -> Result<ReviewPlan, String> {
    main_only(&window)?;
    access(&app, source, move |state, meeting, allowance, _| {
        state.lifecycle.plan(
            meeting,
            &allowance,
            include_notes,
            llm_provider::resolved_notes_model(),
        )
    })
    .await
}

#[tauri::command]
pub(crate) fn cancel_saved_notes(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    ticket: String,
) -> Result<(), String> {
    main_only(&window)?;
    app.state::<SavedNotes>()
        .0
        .lock()
        .map_err(|_| "Saved notes are unavailable.")?
        .lifecycle
        .cancel(&ticket);
    Ok(())
}

#[tauri::command]
pub(crate) async fn write_saved_notes(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    source: Source,
    ticket: String,
) -> Result<ReviewedDraft, String> {
    main_only(&window)?;
    let begin_ticket = ticket.clone();
    let (prepared, lease) = access(
        &app,
        source.clone(),
        move |state, meeting, allowance, store| {
            let (prepared, lease) = state.lifecycle.begin(
                meeting,
                &allowance,
                &llm_provider::resolved_notes_model(),
                &begin_ticket,
            )?;
            if store
                .track_notes(&meeting.id, prepared.cancel_flag())
                .is_err()
            {
                state.lifecycle.unavailable(&begin_ticket);
                lease.settle(false);
                return Err("The saved source cannot be tracked. Nothing was sent.".into());
            }
            Ok((prepared, lease))
        },
    )
    .await?;
    let provider = prepared.target().provider;
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let keys = provider_keys::global();
        let key_provider = provider.key_provider();
        let read = keys.get_with_revision(key_provider);
        let receipt = read.as_ref().ok().map(|(_, receipt)| receipt.clone());
        let key = meeting_notes::key(
            read.map(|(key, _)| key),
            keys.status().of(key_provider).state == KeyState::Rejected,
        );
        match key {
            Ok(key) => {
                let mut rejected = false;
                let written = meeting_notes::write_network(key, &prepared, || rejected = true);
                (written, receipt.filter(|_| rejected), None)
            }
            Err(refusal) => (
                Written {
                    sent: false,
                    spent_micro_usd: Some(0),
                    result: Err(Failure::Unavailable),
                },
                None,
                Some(refusal.message_for(provider).to_string()),
            ),
        }
    })
    .await;
    let (written, observation, unsent_error) = match outcome {
        Ok((written, observation, message)) => (written, observation, message),
        Err(_) => (
            Written {
                sent: true,
                spent_micro_usd: None,
                result: Err(Failure::Unavailable),
            },
            None,
            None,
        ),
    };
    // Original operation accounting is independent of source acceptance and
    // survives navigation, deletion, replacement, worker failure and poison.
    lease.settle(written.sent);
    let finish_ticket = ticket.clone();
    let result = access(&app, source, move |state, meeting, _, _| {
        let (accepted, result) = state.lifecycle.finish(
            meeting,
            &llm_provider::resolved_notes_model(),
            &finish_ticket,
            written,
        );
        if accepted {
            if let Some(receipt) = observation {
                provider_keys::global().mark_rejected(&receipt);
            }
        }
        result
    })
    .await;
    if result.is_err() {
        if let Ok(mut state) = app.state::<SavedNotes>().0.lock() {
            state.lifecycle.unavailable(&ticket);
        }
    }
    if let Some(message) = unsent_error {
        return Err(message);
    }
    result
}

/// Validate the still-frozen draft and CAS under Store -> registry, keeping
/// both guards through disk commit. No fetch/key/transport is involved.
#[tauri::command]
pub(crate) async fn replace_saved_notes(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    source: Source,
    ticket: String,
    markdown: String,
) -> Result<crate::meeting_history::Meeting, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let notes = app.state::<SavedNotes>();
        let store = app.state::<Store>();
        store.edit_meeting_notes_reviewed(&source.id, source.revision, Some(markdown.clone()), |meeting| {
            let state = notes.0.lock().map_err(|_| crate::meeting_history::Error::Unreadable)?;
            let target = llm_provider::resolved_notes_model();
            let draft = state.lifecycle.replacement(meeting, &target, &ticket).map_err(|_| crate::meeting_history::Error::Revision)?;
            let provenance = crate::meeting_history::SummaryGeneration {
                provider: target.provider.name().into(), model: target.id,
                source_revision: source.revision,
                checked_markdown: draft.markdown.clone(),
                person_edited: markdown != draft.markdown,
            };
            Ok((Some(provenance), state))
        }, |state| state.lifecycle.replaced(&ticket)).map_err(|error| error.message().to_string())
    }).await.map_err(|_| "The saved-notes worker stopped. Reopen the meeting to check its saved text before retrying.".to_string())?
}
