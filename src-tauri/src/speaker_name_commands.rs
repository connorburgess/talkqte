//! Main-window-only local transcript assertions. No provider or capture access.
use crate::{speaker_name_suggestions::Proposal, AppState};
use serde::Serialize;

fn require_main(label: &str) -> Result<(), String> {
    if label != "main" {
        return Err("Only the notebook can review speaker names.".into());
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct List {
    session: String,
    revision: u64,
    proposals: Vec<Proposal>,
}

#[tauri::command]
pub(crate) fn speaker_name_suggestions(
    window: tauri::WebviewWindow,
    state: tauri::State<AppState>,
    session: String,
) -> Result<List, String> {
    require_main(window.label())?;
    let runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    let proposals = runtime.engine.speaker_name_proposals(&session)?;
    Ok(List {
        session,
        revision: runtime.engine.state.speaker_name_revision,
        proposals,
    })
}

#[tauri::command]
pub(crate) fn respond_speaker_name(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    session: String,
    candidate_id: String,
    accept: bool,
    side: Option<bool>,
) -> Result<(), String> {
    require_main(window.label())?;
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    let result = if accept && side == Some(true) {
        runtime.engine.respond_speaker_side(&session, &candidate_id)
    } else {
        runtime
            .engine
            .respond_speaker_name(&session, &candidate_id, accept)
    };
    runtime.export = None;
    crate::publish(&app, &mut runtime);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_notebook_can_read_or_decide_names() {
        assert!(require_main("main").is_ok());
        for window in ["cue", "settings", "", "main-other"] {
            assert!(require_main(window).is_err());
        }
    }
}
