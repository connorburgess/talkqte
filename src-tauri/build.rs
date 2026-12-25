mod build_metadata;
mod native_acceptance_manifest;

/// The application-audio command exists, and is allowed for the main window,
/// only in macOS and Windows builds, the platforms with an application-audio
/// host (ScreenCaptureKit and WASAPI process loopback). The host adds this
/// permission at startup, so a build with the host but without the command
/// here fails to start.
fn with_development_commands(commands: &[&'static str]) -> &'static [&'static str] {
    let mut commands = commands.to_vec();
    if matches!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("macos" | "windows")
    ) {
        commands.push("application_audio");
    }
    commands.leak()
}

fn main() {
    build_metadata::emit();
    if std::env::var_os("CARGO_FEATURE_NATIVE_ACCEPTANCE_HOST").is_some() {
        assert_eq!(
            std::env::var("PROFILE").as_deref(),
            Ok("debug"),
            "acceptance host is debug-only"
        );
        assert_eq!(
            std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
            Ok("macos"),
            "acceptance host is macOS-only"
        );
        for other in [
            "LAB_EVALUATOR",
            "CLAUDE_CLI",
            "NATIVE_AUDIO_SPIKE",
            "TIMING_LOG",
            "CLOUD_TRANSCRIPTION",
        ] {
            assert!(
                std::env::var_os(format!("CARGO_FEATURE_{other}")).is_none(),
                "acceptance host cannot compose with development transports"
            );
        }
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("tauri.acceptance.conf.json")).expect("host config");
        let actual: serde_json::Value = serde_json::from_str(
            &std::env::var("TAURI_CONFIG").expect("explicit isolated TAURI_CONFIG required"),
        )
        .expect("host config JSON");
        assert_eq!(
            actual, expected,
            "bundle configuration must exactly match reviewed host configuration"
        );
        println!("cargo:rerun-if-changed=tauri.acceptance.conf.json");
        println!("cargo:rerun-if-changed=native_acceptance_manifest.rs");
        tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(native_acceptance_manifest::COMMANDS),
        ))
        .expect("isolated acceptance manifest");
        return;
    }

    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(with_development_commands(&[
            "snapshot",
            "build_info",
            "processing_snapshot",
            "call_prompt_settings",
            "set_call_prompt",
            "clear_call_prompt_apps",
            "respond_to_call_prompt",
            "calendar_agenda",
            "set_calendar_agenda",
            "set_included_calendars",
            "refresh_calendar_agenda",
            "calendar_settings",
            "set_calendar_prompts",
            "respond_to_calendar_prompt",
            "open_calendar_settings",
            "respond_to_call_end_prompt",
            "stop_capture",
            "review_processing_scope",
            "approve_processing_scope",
            "cancel_processing_review",
            "revoke_processing",
            "turn_off_processing",
            "set_processing_paused",
            "set_live_cues_paused",
            "set_live_list_off",
            "respond_to_cue",
            "inspect_cue",
            "set_companion_position",
            "set_question_size",
            "update_notes",
            "set_sensitivity",
            "set_mention_cues",
            "set_time_check",
            "set_record_audio",
            "set_user_name",
            "set_focus",
            "select_prepared_meeting",
            "unselect_prepared_meeting",
            "prepared_meeting_markers",
            "set_session_mode",
            "set_overlay",
            "set_companion_notes_peek",
            "set_companion_transcript_peek",
            "set_companion_list_peek",
            "set_companion_transcript_height",
            "export_markdown",
            "export_preview",
            "set_keep_meeting",
            "resolve_echo_line",
            "mark_transcript_line",
            "rename_speaker",
            "merge_speaker",
            "unmerge_speaker",
            "speaker_name_suggestions",
            "respond_speaker_name",
            "question_scope",
            "ask_question",
            "cancel_question",
            "question_history",
            "selected_lines_scope",
            "ask_selected_lines",
            "open_meeting_panel",
            "meeting_notes_plan",
            "write_meeting_notes",
            "cancel_meeting_notes",
            "meeting_notes_result",
            "keep_meeting_notes",
            "meeting_history_status",
            "set_after_session_keep",
            "respond_to_end_prompt",
            "keep_meeting_in_history",
            "update_kept_session_meeting",
            "answer_recovery",
            "kept_meeting_audio_parts",
            "kept_meeting_audio",
            "kept_meeting_missing_audio",
            "kept_meetings",
            "open_kept_meeting",
            "rename_kept_meeting",
            "rename_kept_meeting_speaker",
            "merge_kept_meeting_speaker",
            "unmerge_kept_meeting_speaker",
            "edit_kept_meeting_notes",
            "set_kept_line_mark",
            "saved_notes_plan",
            "write_saved_notes",
            "cancel_saved_notes",
            "replace_saved_notes",
            "set_kept_meeting_archived",
            "set_auto_prior_context",
            "delete_kept_meeting",
            "delete_all_kept_meetings",
            "create_meeting_folder",
            "rename_meeting_folder",
            "delete_meeting_folder",
            "set_kept_meeting_folder",
            "position_kept_meeting",
            "kept_meeting_export_preview",
            "export_kept_meeting",
            "list_kept_meetings_for_context",
            "list_meeting_series",
            "create_meeting_series",
            "add_meetings_to_series",
            "unlink_meeting_from_series",
            "read_meeting_series_loose_ends",
            "verify_meeting_series_sources",
            "add_series_change",
            "remove_series_change",
            "confirm_meeting_commitment",
            "keep_line_commitment",
            "update_meeting_commitment",
            "remove_meeting_commitment",
            "list_meeting_commitments",
            "discard_meeting_notes",
            "meeting_notes_model",
            "set_meeting_notes_model",
            "microphone_snapshot",
            "default_input_device_name",
            "start_microphone",
            "stop_microphone",
            "camera_check_snapshot",
            "camera_check_start",
            "camera_check_select_device",
            "camera_check_stop",
            "camera_check_frame",
            "camera_check_heartbeat",
            "open_camera_settings",
            "note_dictation_snapshot",
            "start_note_dictation",
            "stop_note_dictation",
            "live_status",
            "platform_capabilities",
            "provider_keys_status",
            "set_provider_key",
            "test_provider_key",
            "remove_provider_key",
            "check_permissions",
            "cue_usage",
            "transcription_provider",
            "set_transcription_provider",
            "provider_preferences",
            "set_cue_provider",
            "set_cue_model_override",
            "set_cue_running_list",
            "set_cue_utterances",
            "set_live_list",
            "set_notes_model_override",
            "transcription_language",
            "set_transcription_language",
            "companion_anchor",
            "pick_context_file",
            "read_context_file_path",
            "import_context_notes",
            "cancel_context_import",
            "context_items",
            "remove_context_item",
            "remove_context_from",
            "connect_granola",
            "cancel_granola_sign_in",
            "granola_status",
            "list_granola_notes",
            "disconnect_granola",
            "suggest_granola_focus",
            "check_granola_updates",
            "stop_granola_update_check",
            "direct_calendar_status",
            "open_meeting_link",
            "direct_calendar_connect",
            "direct_calendar_cancel_connect",
            "direct_calendar_select",
            "direct_calendar_sync",
            "direct_calendar_set_auto_sync",
            "direct_calendar_disconnect",
            "fireflies_status",
            "fireflies_connect",
            "fireflies_set_auto_sync",
            "fireflies_sync_now",
            "fireflies_pause_sync",
            "fireflies_disconnect",
            "fireflies_catalog_list",
            "fireflies_body_read",
            "fireflies_delete_local_archive",
            "settings_status",
            "panel_sizes",
            "set_panel_sizes",
            "speaker_sides_from_attendees",
            "set_speaker_sides_from_attendees",
            "reset_settings",
            "presence_settings",
            "set_keep_running_in_menu_bar",
            "set_open_at_login",
            "open_login_items",
            "update_status",
            "set_check_for_updates_at_launch",
            "check_for_updates",
            "download_and_install_update",
            "start_live_session",
            "stop_live_session",
            "resume_live_session",
            "return_to_notebook_home",
        ])),
    ))
    .expect("Tauri build configuration failed");
}
