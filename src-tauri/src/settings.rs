//! The person's saved preferences: one small JSON file in the app's
//! Application Support directory, so the choices made in Settings are the same
//! at the next launch.
//!
//! It holds preferences only. Never a provider key (they stay in the
//! Keychain), and nothing from a meeting: no transcript, notes, cues, focus
//! lines, chosen sources or application names. The call-starting prompt's
//! "Not for <app>" answers are kept as bundle identifiers of the known
//! meeting applications and browsers, and nothing else.
//!
//! The file is read once at launch. Every field is checked on its own; one
//! that is missing, unknown or invalid takes its default, and the whole
//! result is built before any of it is applied, so a damaged file never stops
//! the app and is never half applied. What could not be read is never silent:
//! `Status::unread` says so for this launch, and the first write over such a
//! file keeps it beside the new one (`UNREADABLE_PREFIX`) until Reset
//! settings. Writes replace the file atomically (a temporary file in the same
//! directory, flushed, then renamed) and are readable by the owner only.
//!
//! A lab run neither reads nor writes it: its launch settings describe the
//! whole run, and the person's own choices must not leak into its evidence.
//! Other development launch settings (a name, a transcription language)
//! apply over the file for that launch and are never written to it.

use crate::{
    call_prompt,
    engine::{CompanionPosition, QuestionSize, Sensitivity},
    llm_provider::{self, CueProvider},
    transcription::cloud::{Language, Provider as TranscriptionProvider},
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Map, Value};
use std::{
    cell::Cell,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const FILE_NAME: &str = "settings.json";
/// A file that could not be read is kept under this name and a number before
/// it is replaced.
const UNREADABLE_PREFIX: &str = "settings-unreadable-";
/// The file's format. A file without this version is not read: its fields
/// may mean something else, so every setting takes its default. A file from
/// a newer version is also left untouched (see `Saving::Newer`).
pub const VERSION: u64 = 1;
/// A settings file is a few hundred bytes; anything far larger is not one.
const MAX_BYTES: u64 = 64 * 1024;

/// The key of `Settings::meetings_for_ai_apps`.
const MEETINGS_FOR_AI_APPS_KEY: &str = "meetingsForAiAppsOn";

pub const SIDEBAR_WIDTH: (f64, f64) = (200.0, 400.0);
pub const NOTES_RATIO: (f64, f64) = (0.15, 0.85);

/// What TalkQTE does with a non-empty live session when it stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AfterSessionKeep {
    /// Automatically save the meeting to local meeting history when it ends.
    #[default]
    Auto,
    /// Ask in the floating companion and notebook whether to keep it.
    Ask,
    /// Leave ended sessions in memory only until quit or the next session.
    Off,
}

/// Everything the file can hold, already validated.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub transcription_provider: TranscriptionProvider,
    pub transcription_language: Language,
    pub cue_provider: CueProvider,
    pub cue_model_override: Option<String>,
    /// One of `anthropic_api::MODELS`.
    pub notes_model: &'static str,
    pub notes_model_override: Option<String>,
    /// The running list for own-key cue requests; on unless turned off.
    pub cue_running_list: bool,
    /// The quiet live list for own-key sessions; on unless turned off.
    pub live_list: bool,
    /// Own-key cue requests join one speaker's split lines into whole
    /// utterances (`engine/evaluation/utterances.rs`); on unless turned off.
    /// Saved as `cueWholeUtterancesOn`; the earlier `cueUtterancesOn` key is
    /// ignored, because it was written on every save while this was an
    /// off-by-default lab flag, so a saved `false` could not be told from a
    /// choice.
    pub cue_utterances: bool,
    /// Lab flag, off by default and with no control in the app: own-key cue
    /// requests use the stronger owner-or-date wording. Set only in the
    /// settings file, pending a blind comparison.
    pub cue_owner_date_rule: bool,
    pub question_size: QuestionSize,
    pub companion_position: CompanionPosition,
    pub sensitivity: Sensitivity,
    /// Legacy floating-window value, retained for v1 file compatibility.
    /// Launch and live-session visibility no longer restore this value.
    pub overlay_enabled: bool,
    pub panels: Panels,
    pub user_name: Option<String>,
    /// The "a call seems to be starting" offer: on unless turned off. Saved
    /// as `callPrompt.offerOn`; the earlier `callPrompt.enabled` key is
    /// ignored, because it was written on every save while the default was
    /// off, so a saved `false` could not be told from a choice.
    pub call_prompt_enabled: bool,
    /// Start a live session automatically when a known call app or browser
    /// activates the microphone. Off by default; never enabled in lab runs.
    pub call_prompt_auto_start: bool,
    /// Bundle identifiers the call-starting prompt skips; each one is a
    /// known meeting application or browser.
    pub call_prompt_not_for: Vec<String>,
    /// Opt-in macOS Calendar pre-call prompts: off until turned on.
    pub calendar_prompts: bool,
    /// Separate wider local agenda opt-in; selected opaque calendar IDs persist.
    pub calendar_agenda: bool,
    /// None means all; an explicit empty set means no calendars.
    pub calendar_selected_ids: Option<Vec<String>>,
    /// Closing the notebook leaves TalkQTE in the menu bar instead of
    /// quitting, so the call-starting offer keeps working. On unless turned
    /// off; ignored where there is no menu bar item and in lab runs. Saved as
    /// `keepRunningInMenuBarOn`; the earlier `keepRunningInMenuBar` key is
    /// ignored, because it was written on every save while the default was
    /// off, so a saved `false` could not be told from a choice.
    pub keep_running_in_menu_bar: bool,
    /// What to do with a non-empty live session when it ends.
    pub after_session_keep: AfterSessionKeep,
    /// Check for signed app updates when TalkQTE launches (ignored in lab
    /// runs and in builds without an update-signing public key).
    pub check_for_updates_at_launch: bool,
    /// Pre-select up to 3 relevant recent kept meetings as prior context
    /// (notes only, never transcripts or archived meetings). On by default;
    /// never enabled, read, or written in lab runs.
    pub auto_prior_context: bool,
    /// Offer speaker names from the participant Google Meet shows speaking
    /// (confirmation still required). Off until turned on. No reader exists
    /// yet, so in this build it has no effect and no control.
    pub meet_speaker_names: bool,
    /// Read the attendee names and email domains of the one calendar event a
    /// session is prepared from, on this Mac only, to suggest which speakers
    /// are on the person's side. On unless turned off; off reads nothing and
    /// clears what is held.
    pub speaker_sides_from_attendees: bool,
    /// For repeating Google Calendar events, read which repeating event each
    /// belongs to and keep a fingerprint of it with the saved meetings, to
    /// offer linking them as a series. Turning it on is the person's
    /// agreement: `None` until they decide, and then left out of the file.
    /// Anything but `Some(true)` reads nothing and keeps no fingerprint. Saved
    /// as `calendarSeriesAgreed`; the earlier `suggestCalendarSeries` key is
    /// never read, because it was written on every save while the default was
    /// on, so a saved `true` could not be told from a choice. It is still
    /// written, for an earlier build that would take a missing key as on.
    pub calendar_series_agreed: Option<bool>,
    /// "Mentioned you" cues: a line said to the person by name, at most
    /// once every three minutes. Experimental and off unless turned on.
    /// Saved as `mentionCuesOn`; the earlier `mentionCues` key is ignored,
    /// because it was written on every save while the default was on, so a
    /// saved `true` could not be told from a choice. An earlier choice to
    /// turn it off stays off.
    pub mention_cues: bool,
    /// The agenda time check near the end of a calendar meeting with Focus
    /// lines not yet raised. On unless turned off; saved as `timeCheckOn`.
    pub time_check: bool,
    /// Keep a local audio recording of each live session, on this Mac only.
    /// Off unless the person turns it on; read when a session starts.
    pub record_audio: bool,
    /// Read the text in the meeting's window during a session, on this Mac
    /// only (`screen_reader`). `None` until the person presses **Allow** or
    /// uses the switch, and then left out of the file: access that macOS
    /// already gave for something else turns nothing on.
    pub screen_reading: Option<bool>,
    /// Let AI apps on this computer read the kept meetings the person shares
    /// with them (`meetings_for_ai_apps`). Off unless turned on, and left out
    /// of the file while off. That mode reads this file again at every
    /// request, so the file decides and not what a running app holds. Saved
    /// as `meetingsForAiAppsOn`.
    pub meetings_for_ai_apps: bool,
    /// Where the person last dragged the companion, as the window's top-left
    /// corner in physical pixels; `None` follows `companion_position`. The
    /// window is pulled back onto the display when it is restored.
    pub companion_dragged: Option<(i32, i32)>,
    /// The top-left corner of the display it was dragged to. The corner above
    /// is then the bar's own, which is the window's unless a card was open
    /// above it. `None` in a file written before this was saved, when the bar
    /// was always at the window's top.
    pub companion_dragged_display: Option<(i32, i32)>,
}

/// The largest coordinate a saved companion position may hold; anything
/// beyond it is not used.
const MAX_COMPANION_COORDINATE: i64 = 100_000;

/// A saved corner of the companion or of its display, if within the limits.
fn companion_corner((x, y): (i64, i64)) -> Option<(i32, i32)> {
    let valid = |n: i64| (-MAX_COMPANION_COORDINATE..=MAX_COMPANION_COORDINATE).contains(&n);
    (valid(x) && valid(y)).then_some((x as i32, y as i32))
}

/// Notebook panel sizes. `None` follows the window's width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Panels {
    pub sidebar_width: Option<f64>,
    pub notes_ratio: Option<f64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            transcription_provider: TranscriptionProvider::Deepgram,
            transcription_language: Language::English,
            cue_provider: CueProvider::Anthropic,
            cue_model_override: None,
            notes_model: crate::meeting_notes::DEFAULT_MODEL,
            notes_model_override: None,
            cue_running_list: true,
            live_list: true,
            cue_utterances: true,
            cue_owner_date_rule: false,
            question_size: QuestionSize::Standard,
            companion_position: CompanionPosition::BottomRight,
            sensitivity: Sensitivity::Balanced,
            overlay_enabled: true,
            panels: Panels::default(),
            user_name: None,
            call_prompt_enabled: true,
            call_prompt_auto_start: false,
            call_prompt_not_for: Vec::new(),
            calendar_prompts: false,
            calendar_agenda: false,
            calendar_selected_ids: None,
            keep_running_in_menu_bar: true,
            after_session_keep: AfterSessionKeep::Auto,
            check_for_updates_at_launch: true,
            auto_prior_context: true,
            meet_speaker_names: false,
            speaker_sides_from_attendees: true,
            calendar_series_agreed: None,
            mention_cues: false,
            time_check: true,
            record_audio: false,
            screen_reading: None,
            meetings_for_ai_apps: false,
            companion_dragged: None,
            companion_dragged_display: None,
        }
    }
}

fn within(value: Option<f64>, (low, high): (f64, f64)) -> Option<f64> {
    value.filter(|value| value.is_finite() && (low..=high).contains(value))
}

impl Panels {
    /// Sizes outside the notebook's limits are dropped, not clamped: the
    /// notebook then uses its own default for that panel.
    pub fn validated(self) -> Self {
        Self {
            sidebar_width: within(self.sidebar_width, SIDEBAR_WIDTH),
            notes_ratio: within(self.notes_ratio, NOTES_RATIO),
        }
    }
}

fn valid_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && crate::engine::valid_user_name(name)).then(|| name.to_string())
}

fn known_skip(bundle_id: &str) -> bool {
    call_prompt::kind(bundle_id).is_some()
}

/// How much of a settings file that is there could not be read, so that its
/// defaults are in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Unread {
    /// Nothing in it: every setting has its default.
    All,
    /// Some choices: those have their defaults, the others are as saved.
    Some,
}

/// What could not be read of a settings file that is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Damage {
    unread: Option<Unread>,
    /// The answer about a calendar series is not known: nothing was read, or
    /// that answer was not one. An answer left out was read, as undecided.
    series_answer: bool,
}

impl Damage {
    const ALL: Self = Self {
        unread: Some(Unread::All),
        series_answer: true,
    };
}

/// The fields of one JSON object, and whether a saved one was not a value its
/// setting can have. A value that is understood and not used is not counted:
/// a model no longer offered, an app no longer known, or a size or position
/// outside the limits.
struct Fields<'a> {
    object: &'a Map<String, Value>,
    damaged: &'a Cell<bool>,
}

impl Fields<'_> {
    /// Its value if valid, otherwise the default.
    fn or<T: DeserializeOwned>(&self, key: &str, default: T) -> T {
        let Some(value) = self.object.get(key) else {
            return default;
        };
        serde_json::from_value(value.clone()).unwrap_or_else(|_| {
            self.damaged.set(true);
            default
        })
    }

    /// Its value if valid and not null, which is how no choice is saved.
    fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.or(key, None)
    }
}

/// Reads settings from the file's bytes. Never fails: anything unreadable
/// gives the defaults, field by field.
pub fn parse(bytes: &[u8]) -> Settings {
    examine(bytes).0
}

/// As `parse`, and what could not be read.
fn examine(bytes: &[u8]) -> (Settings, Damage) {
    let defaults = Settings::default();
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(bytes) else {
        return (defaults, Damage::ALL);
    };
    if object.get("version").and_then(Value::as_u64) != Some(VERSION) {
        return (defaults, Damage::ALL);
    }
    let damaged = Cell::new(false);
    let fields = Fields {
        object: &object,
        damaged: &damaged,
    };
    let cue_model_override = fields
        .get::<String>("cueModelOverride")
        .and_then(|value| llm_provider::validate_model_id(&value).ok().flatten());
    let notes_model = fields
        .get::<String>("notesModel")
        .and_then(|id| crate::anthropic_api::model(&id))
        .map_or(defaults.notes_model, |model| model.id);
    let notes_model_override = fields
        .get::<String>("notesModelOverride")
        .and_then(|value| llm_provider::validate_model_id(&value).ok().flatten());
    let panels: Map<String, Value> = fields.get("panels").unwrap_or_default();
    let panels = Fields {
        object: &panels,
        damaged: &damaged,
    };
    let panels = Panels {
        sidebar_width: panels.get("sidebarWidth"),
        notes_ratio: panels.get("notesRatio"),
    }
    .validated();
    let user_name = fields
        .get::<String>("userName")
        .and_then(|name| valid_name(&name));
    let call_prompt: Map<String, Value> = fields.get("callPrompt").unwrap_or_default();
    let call_prompt = Fields {
        object: &call_prompt,
        damaged: &damaged,
    };
    let call_prompt_enabled = call_prompt.or("offerOn", defaults.call_prompt_enabled);
    let call_prompt_auto_start = call_prompt.or("autoStart", defaults.call_prompt_auto_start);
    let mut call_prompt_not_for: Vec<String> = Vec::new();
    let not_for: Vec<Value> = call_prompt.get("notFor").unwrap_or_default();
    for entry in &not_for {
        match entry {
            Value::String(bundle) => {
                if known_skip(bundle) && !call_prompt_not_for.contains(bundle) {
                    call_prompt_not_for.push(bundle.clone());
                }
            }
            Value::Null => {}
            _ => damaged.set(true),
        }
    }
    // Notes a wrong type only: `parse_ids` decides what is used, and a list
    // over its limits is understood (an earlier build could save a longer one).
    let _ = fields.get::<Vec<String>>("calendarSelectedIds");
    let series_damaged = Cell::new(false);
    let calendar_series_agreed = Fields {
        object: &object,
        damaged: &series_damaged,
    }
    .get("calendarSeriesAgreed");
    let settings = Settings {
        transcription_provider: fields.or("transcriptionProvider", defaults.transcription_provider),
        transcription_language: fields.or("transcriptionLanguage", defaults.transcription_language),
        cue_provider: fields.or("cueProvider", defaults.cue_provider),
        cue_model_override,
        notes_model,
        notes_model_override,
        cue_running_list: fields.or("cueRunningListOn", defaults.cue_running_list),
        live_list: fields.or("liveListOn", defaults.live_list),
        cue_utterances: fields.or("cueWholeUtterancesOn", defaults.cue_utterances),
        cue_owner_date_rule: fields.or("cueOwnerDateRuleOn", defaults.cue_owner_date_rule),
        question_size: fields.or("questionSize", defaults.question_size),
        companion_position: fields.or("companionPosition", defaults.companion_position),
        sensitivity: fields.or("sensitivity", defaults.sensitivity),
        overlay_enabled: fields.or("floatingWindow", defaults.overlay_enabled),
        panels,
        user_name,
        call_prompt_enabled,
        call_prompt_auto_start,
        call_prompt_not_for,
        calendar_prompts: fields.or("calendarPrompts", defaults.calendar_prompts),
        calendar_agenda: fields.or("calendarAgenda", defaults.calendar_agenda),
        calendar_selected_ids: crate::calendar_agenda::parse_ids(object.get("calendarSelectedIds")),
        keep_running_in_menu_bar: fields
            .or("keepRunningInMenuBarOn", defaults.keep_running_in_menu_bar),
        after_session_keep: fields.or("afterSessionKeep", defaults.after_session_keep),
        check_for_updates_at_launch: fields.or(
            "checkForUpdatesAtLaunch",
            defaults.check_for_updates_at_launch,
        ),
        auto_prior_context: fields.or("autoPriorContext", defaults.auto_prior_context),
        meet_speaker_names: fields.or("meetSpeakerNames", defaults.meet_speaker_names),
        speaker_sides_from_attendees: fields.or(
            "speakerSidesFromAttendees",
            defaults.speaker_sides_from_attendees,
        ),
        calendar_series_agreed,
        mention_cues: fields.or("mentionCuesOn", defaults.mention_cues),
        time_check: fields.or("timeCheckOn", defaults.time_check),
        record_audio: fields.or("recordAudio", defaults.record_audio),
        screen_reading: fields.get("screenReading"),
        // Only `true` turns it on: a damaged value shares nothing.
        meetings_for_ai_apps: fields.or(MEETINGS_FOR_AI_APPS_KEY, defaults.meetings_for_ai_apps),
        companion_dragged: fields.get("companionDragged").and_then(companion_corner),
        companion_dragged_display: fields
            .get("companionDraggedDisplay")
            .and_then(companion_corner),
    };
    let series_answer = series_damaged.get();
    let damage = Damage {
        unread: (damaged.get() || series_answer).then_some(Unread::Some),
        series_answer,
    };
    (settings, damage)
}

/// The file's bytes for `settings`.
pub fn render(settings: &Settings) -> Vec<u8> {
    let mut value = json!({
        "version": VERSION,
        "transcriptionProvider": settings.transcription_provider,
        "transcriptionLanguage": settings.transcription_language,
        "cueProvider": settings.cue_provider,
        "cueModelOverride": settings.cue_model_override,
        "notesModel": settings.notes_model,
        "notesModelOverride": settings.notes_model_override,
        "cueRunningListOn": settings.cue_running_list,
        "liveListOn": settings.live_list,
        "cueWholeUtterancesOn": settings.cue_utterances,
        "cueOwnerDateRuleOn": settings.cue_owner_date_rule,
        "questionSize": settings.question_size,
        "companionPosition": settings.companion_position,
        "companionDragged": settings.companion_dragged.map(|(x, y)| json!([x, y])),
        "companionDraggedDisplay": settings
            .companion_dragged
            .and(settings.companion_dragged_display)
            .map(|(x, y)| json!([x, y])),
        "sensitivity": settings.sensitivity,
        "mentionCuesOn": settings.mention_cues,
        "timeCheckOn": settings.time_check,
        "recordAudio": settings.record_audio,
        "floatingWindow": settings.overlay_enabled,
        "panels": settings.panels,
        "userName": settings.user_name,
        "callPrompt": {
            "offerOn": settings.call_prompt_enabled,
            "autoStart": settings.call_prompt_auto_start,
            "notFor": settings.call_prompt_not_for,
        },
        "calendarPrompts": settings.calendar_prompts,
        "calendarAgenda": settings.calendar_agenda,
        "calendarSelectedIds": settings.calendar_selected_ids,
        "keepRunningInMenuBarOn": settings.keep_running_in_menu_bar,
        "afterSessionKeep": settings.after_session_keep,
        "checkForUpdatesAtLaunch": settings.check_for_updates_at_launch,
        "autoPriorContext": settings.auto_prior_context,
        "meetSpeakerNames": settings.meet_speaker_names,
        "speakerSidesFromAttendees": settings.speaker_sides_from_attendees,
        "suggestCalendarSeries": settings.calendar_series_agreed == Some(true),
    });
    if let Some(on) = settings.screen_reading {
        value["screenReading"] = on.into();
    }
    if let Some(agreed) = settings.calendar_series_agreed {
        value["calendarSeriesAgreed"] = agreed.into();
    }
    if settings.meetings_for_ai_apps {
        value[MEETINGS_FOR_AI_APPS_KEY] = true.into();
    }
    let mut bytes = serde_json::to_vec_pretty(&value).expect("settings serialize");
    bytes.push(b'\n');
    bytes
}

/// Whether `bytes` were written by a newer TalkQTE, whose format this one
/// does not know.
pub fn newer(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|value| value.get("version").and_then(Value::as_u64))
        .is_some_and(|version| version > VERSION)
}

/// What the file at `path` gave.
#[derive(Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "read once per launch or save; boxing buys nothing"
)]
pub enum Contents {
    Settings(Settings),
    /// Written by a newer version: not applied, and not to be overwritten.
    Newer,
}

/// Reads the file at `path`. A missing, oversized, unreadable or damaged
/// file gives the defaults.
pub fn read(path: &Path) -> Contents {
    read_noting(path).0
}

/// As `read`, and what of a file that is there could not be read.
fn read_noting(path: &Path) -> (Contents, Damage) {
    let defaults = |damage| (Contents::Settings(Settings::default()), damage);
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return defaults(Damage::default()),
        Err(_) => return defaults(Damage::ALL),
    };
    if file
        .metadata()
        .map_or(true, |meta| !meta.is_file() || meta.len() > MAX_BYTES)
    {
        return defaults(Damage::ALL);
    }
    let mut bytes = Vec::new();
    use std::io::Read;
    if file.take(MAX_BYTES + 1).read_to_end(&mut bytes).is_err() {
        return defaults(Damage::ALL);
    }
    if newer(&bytes) {
        return (Contents::Newer, Damage::default());
    }
    let (settings, damage) = examine(&bytes);
    (Contents::Settings(settings), damage)
}

/// Keeps the file at `path` under a name of its own beside it, over no
/// earlier one. A link needs no reading, so a file that can't be opened is
/// kept too; where the disk has no links, its bytes are copied.
fn keep_unreadable(path: &Path) -> std::io::Result<()> {
    let mut number = 1;
    loop {
        let copy = path.with_file_name(format!("{UNREADABLE_PREFIX}{number}.json"));
        let kept = fs::hard_link(path, &copy).or_else(|error| match error.kind() {
            ErrorKind::AlreadyExists | ErrorKind::NotFound => Err(error),
            _ => copy_new(path, &copy),
        });
        match kept {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => number += 1,
            // Gone since launch: there is nothing to keep.
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            other => return other,
        }
    }
}

fn copy_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut source = fs::File::open(from)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut copy = options.open(to)?;
    let result = std::io::copy(&mut source, &mut copy).and_then(|_| copy.sync_all());
    if result.is_err() {
        let _ = fs::remove_file(to);
    }
    result
}

/// Removes every file `keep_unreadable` kept beside `path`.
fn remove_unreadable(path: &Path) -> std::io::Result<()> {
    let Some(directory) = path.parent() else {
        return Ok(());
    };
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if name
            .to_str()
            .and_then(|name| name.strip_prefix(UNREADABLE_PREFIX)?.strip_suffix(".json"))
            .is_some_and(|number| number.parse::<u32>().is_ok())
        {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Replaces the file at `path` with `settings`, atomically, owner-only.
pub fn write(path: &Path, settings: &Settings) -> std::io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| std::io::Error::other("The settings file has no folder."))?;
    fs::create_dir_all(directory)?;
    let temporary = directory.join(format!(".{FILE_NAME}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        // A leftover temporary file from an earlier failed write keeps its
        // own mode; set it again.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(&render(settings))?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Whether this launch is a lab run: the lab launcher always gives these,
/// and nothing else does. Development launches only; a release build has no
/// lab runs and always uses the file.
pub(crate) fn lab_run() -> bool {
    #[cfg(debug_assertions)]
    {
        lab_run_in(|name| std::env::var_os(name).is_some())
    }
    #[cfg(not(debug_assertions))]
    false
}

/// The lab launcher (`scripts/cue-lab-launcher.mjs`) always sets the run
/// identifier and the timing log; the others mark a lab launch made by hand.
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub(crate) const LAB_SETTINGS: &[&str] = &[
    "TALKQTE_DEV_LAB_RUN_ID",
    "TALKQTE_TIMING_LOG",
    "TALKQTE_DEV_CUE_BACKEND",
    "TALKQTE_DEV_LAB_DESCRIPTOR",
    "TALKQTE_DEV_LAB_CONTEXT",
    "TALKQTE_DEV_APPLICATION_SOURCE",
    "TALKQTE_DEV_PLAYER_PID",
];

#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub(crate) fn lab_run_in(present: impl Fn(&str) -> bool) -> bool {
    LAB_SETTINGS.iter().any(|name| present(name))
}

/// Whether choices are being saved, for Settings to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Saving {
    /// Saved to the settings file.
    On,
    /// A lab run: the file is not read or written.
    LabRun,
    /// The app has no Application Support directory to use.
    Unavailable,
    /// The file was written by a newer TalkQTE. This one uses its defaults
    /// and leaves the file as it is, so going back a version loses nothing;
    /// Reset settings deletes it.
    Newer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub saving: Saving,
    /// The last write's failure, if it failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What this launch could not read of the saved settings, until a reset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unread: Option<Unread>,
    /// As `Store::series_answer_unread`, for Settings to say beside that
    /// switch what happens to the answers kept meanwhile.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub series_answer_unread: bool,
}

struct Inner {
    path: Option<PathBuf>,
    saving: Saving,
    saved: Settings,
    error: Option<String>,
    damage: Damage,
    /// The file could not be read and is still in place: it is kept beside
    /// the new one before the first write.
    keep_first: bool,
}

impl Inner {
    fn series_answer_unread(&self) -> bool {
        self.damage.series_answer && self.saved.calendar_series_agreed.is_none()
    }
}

/// The settings file for this launch: what it holds and where it is.
pub struct Store(Mutex<Inner>);

impl Store {
    /// Opens the settings at `path` (`None` when there is nowhere to keep
    /// them) and returns what to apply. In a lab run nothing is read.
    pub fn open(path: Option<PathBuf>, lab_run: bool) -> (Self, Settings) {
        let (path, saving) = match (lab_run, path) {
            (true, _) => (None, Saving::LabRun),
            (false, None) => (None, Saving::Unavailable),
            (false, Some(path)) => (Some(path), Saving::On),
        };
        let (contents, damage) = path.as_deref().map(read_noting).unzip();
        let damage: Damage = damage.unwrap_or_default();
        let (saving, saved) = match contents {
            Some(Contents::Newer) => (Saving::Newer, Settings::default()),
            Some(Contents::Settings(saved)) => (saving, saved),
            None if lab_run => (
                saving,
                Settings {
                    call_prompt_enabled: false,
                    ..Settings::default()
                },
            ),
            None => (saving, Settings::default()),
        };
        let store = Self(Mutex::new(Inner {
            path,
            saving,
            saved: saved.clone(),
            error: None,
            damage,
            keep_first: damage.unread.is_some(),
        }));
        (store, saved)
    }

    /// The store for the running app, in its Application Support directory.
    pub fn for_app(app: &tauri::AppHandle) -> (Self, Settings) {
        use tauri::Manager;
        let path = app
            .path()
            .app_data_dir()
            .ok()
            .map(|dir| dir.join(FILE_NAME));
        Self::open(path, lab_run())
    }

    pub fn saved(&self) -> Settings {
        self.0
            .lock()
            .map(|inner| inner.saved.clone())
            .unwrap_or_default()
    }

    pub fn status(&self) -> Status {
        self.0
            .lock()
            .map(|inner| Status {
                saving: inner.saving,
                error: inner.error.clone(),
                unread: inner.damage.unread,
                series_answer_unread: inner.series_answer_unread(),
            })
            .unwrap_or(Status {
                saving: Saving::Unavailable,
                error: None,
                unread: None,
                series_answer_unread: false,
            })
    }

    /// Whether the saved answer about a calendar series could not be read at
    /// launch, and none was given since: `calendar_series_agreed` is then
    /// undecided, which is off, without saying what the person chose.
    pub(crate) fn series_answer_unread(&self) -> bool {
        self.0
            .lock()
            .map_or(true, |inner| inner.series_answer_unread())
    }

    /// Records a change the person made and writes the file when it changed
    /// anything. A failed write leaves the choice in effect for this launch
    /// and is reported in Settings. A file that could not be read is kept
    /// first; if it can't be, it is not written over.
    pub fn record(&self, change: impl FnOnce(&mut Settings)) {
        let Ok(mut inner) = self.0.lock() else {
            return;
        };
        let mut next = inner.saved.clone();
        change(&mut next);
        if next == inner.saved {
            return;
        }
        inner.saved = next;
        let Some(path) = inner.path.clone().filter(|_| inner.saving == Saving::On) else {
            return;
        };
        let kept = if inner.keep_first {
            keep_unreadable(&path)
        } else {
            Ok(())
        };
        inner.keep_first &= kept.is_err();
        inner.error = kept
            .and_then(|()| write(&path, &inner.saved))
            .err()
            .map(|_| "Your settings could not be saved, so they last until you quit.".into());
    }

    /// Deletes the file, and any unreadable one kept beside it; every setting
    /// is back to its default.
    pub fn reset(&self) -> Result<(), String> {
        let mut inner = self.0.lock().map_err(|_| "Settings are unavailable.")?;
        if let Some(path) = &inner.path {
            remove_unreadable(path).map_err(|_| "The settings file could not be removed.")?;
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err("The settings file could not be removed.".into()),
            }
        }
        inner.saved = Settings::default();
        inner.error = None;
        inner.damage = Damage::default();
        inner.keep_first = false;
        if inner.saving == Saving::Newer {
            inner.saving = Saving::On;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> tempdir::Folder {
        tempdir::Folder::new()
    }

    /// A temporary folder for one test, removed afterwards. Never the real
    /// Application Support directory.
    mod tempdir {
        pub struct Folder(pub std::path::PathBuf);
        impl Folder {
            pub fn new() -> Self {
                use std::sync::atomic::{AtomicU64, Ordering};
                static NEXT: AtomicU64 = AtomicU64::new(0);
                let path = std::env::temp_dir().join(format!(
                    "talkqte-settings-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                let _ = std::fs::remove_dir_all(&path);
                Self(path)
            }
            pub fn file(&self) -> std::path::PathBuf {
                self.0.join("com.talkqte.desktop").join(super::FILE_NAME)
            }
        }
        impl Drop for Folder {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn chosen() -> Settings {
        Settings {
            transcription_provider: TranscriptionProvider::ElevenLabs,
            transcription_language: Language::Multilingual,
            cue_provider: CueProvider::OpenAi,
            cue_model_override: Some("gpt-5.4-codex".into()),
            notes_model: "claude-haiku-5-5",
            notes_model_override: Some("gpt-4.1".into()),
            cue_running_list: false,
            live_list: false,
            cue_utterances: true,
            cue_owner_date_rule: true,
            question_size: QuestionSize::Large,
            companion_position: CompanionPosition::TopLeft,
            sensitivity: Sensitivity::Focused,
            overlay_enabled: false,
            panels: Panels {
                sidebar_width: Some(312.0),
                notes_ratio: Some(0.6),
            },
            user_name: Some("Zoë O’Neil-Ray".into()),
            call_prompt_enabled: false,
            call_prompt_auto_start: true,
            call_prompt_not_for: vec!["us.zoom.xos".into(), "com.apple.Safari".into()],
            calendar_prompts: true,
            calendar_agenda: true,
            calendar_selected_ids: Some(vec!["fictional-calendar".into()]),
            keep_running_in_menu_bar: false,
            after_session_keep: AfterSessionKeep::Ask,
            check_for_updates_at_launch: false,
            auto_prior_context: false,
            meet_speaker_names: true,
            speaker_sides_from_attendees: false,
            calendar_series_agreed: Some(true),
            mention_cues: true,
            time_check: false,
            record_audio: true,
            screen_reading: Some(true),
            meetings_for_ai_apps: true,
            companion_dragged: Some((1_180, 640)),
            companion_dragged_display: Some((0, 0)),
        }
    }

    #[test]
    fn agenda_filters_persist_exactly_and_reset_without_event_content() {
        let folder = folder();
        let (store, _) = Store::open(Some(folder.file()), false);
        store.record(|settings| {
            settings.calendar_agenda = true;
            settings.calendar_selected_ids = Some(vec!["fictional-removed-calendar".into()]);
        });
        let (_, saved) = Store::open(Some(folder.file()), false);
        assert!(saved.calendar_agenda);
        assert_eq!(
            saved.calendar_selected_ids,
            Some(vec!["fictional-removed-calendar".into()])
        );
        store.record(|settings| settings.calendar_selected_ids = Some(vec![]));
        let (_, empty) = Store::open(Some(folder.file()), false);
        assert_eq!(empty.calendar_selected_ids, Some(vec![]));
        store.reset().unwrap();
        let (_, reset) = Store::open(Some(folder.file()), false);
        assert!(!reset.calendar_agenda);
        assert_eq!(reset.calendar_selected_ids, None);
        let legacy = parse(br#"{"version":1,"calendarPrompts":true}"#);
        assert!(legacy.calendar_prompts);
        assert!(!legacy.calendar_agenda);
        assert_eq!(legacy.calendar_selected_ids, None);
        let invalid = parse(br#"{"version":1,"calendarSelectedIds":["ok",false]}"#);
        assert_eq!(invalid.calendar_selected_ids, Some(vec![]));
    }

    #[test]
    fn every_choice_survives_a_write_and_a_read() {
        let folder = folder();
        let (store, first) = Store::open(Some(folder.file()), false);
        assert_eq!(first, Settings::default());
        store.record(|settings| *settings = chosen());
        assert_eq!(store.status().error, None);
        let (_, next_launch) = Store::open(Some(folder.file()), false);
        assert_eq!(next_launch, chosen());
    }

    #[test]
    fn the_file_is_the_owners_alone_and_leaves_no_temporary_file() {
        let folder = folder();
        let (store, _) = Store::open(Some(folder.file()), false);
        store.record(|settings| settings.call_prompt_enabled = false);
        store.record(|settings| settings.sensitivity = Sensitivity::Quiet);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(folder.file()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let names: Vec<_> = fs::read_dir(folder.file().parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, [FILE_NAME]);
    }

    #[test]
    fn it_holds_preferences_and_nothing_else() {
        let text = String::from_utf8(render(&chosen())).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "afterSessionKeep",
                "autoPriorContext",
                "calendarAgenda",
                "calendarPrompts",
                "calendarSelectedIds",
                "calendarSeriesAgreed",
                "callPrompt",
                "checkForUpdatesAtLaunch",
                "companionDragged",
                "companionDraggedDisplay",
                "companionPosition",
                "cueModelOverride",
                "cueOwnerDateRuleOn",
                "cueProvider",
                "cueRunningListOn",
                "cueWholeUtterancesOn",
                "floatingWindow",
                "keepRunningInMenuBarOn",
                "liveListOn",
                "meetSpeakerNames",
                "meetingsForAiAppsOn",
                "mentionCuesOn",
                "notesModel",
                "notesModelOverride",
                "panels",
                "questionSize",
                "recordAudio",
                "screenReading",
                "sensitivity",
                "speakerSidesFromAttendees",
                "suggestCalendarSeries",
                "timeCheckOn",
                "transcriptionLanguage",
                "transcriptionProvider",
                "userName",
                "version"
            ]
        );
        // The skipped applications are bundle identifiers, not names.
        assert_eq!(
            value["callPrompt"]["notFor"],
            json!(["us.zoom.xos", "com.apple.Safari"])
        );
        assert!(!text.contains("Zoom\""));
    }

    #[test]
    fn a_missing_damaged_or_foreign_file_gives_the_defaults() {
        let folder = folder();
        assert_eq!(
            read(&folder.file()),
            Contents::Settings(Settings::default())
        );
        for bytes in [
            &b""[..],
            b"not json",
            b"[1, 2]",
            b"{\"sensitivity\": \"quiet\"}",
            b"{\"version\": \"1\", \"sensitivity\": \"quiet\"}",
        ] {
            assert_eq!(parse(bytes), Settings::default(), "{:?}", bytes);
        }
        fs::create_dir_all(folder.file().parent().unwrap()).unwrap();
        fs::write(folder.file(), vec![b' '; (MAX_BYTES + 1) as usize]).unwrap();
        assert_eq!(
            read(&folder.file()),
            Contents::Settings(Settings::default())
        );
    }

    #[test]
    fn a_file_from_a_newer_version_is_not_applied_or_overwritten_until_reset() {
        let folder = folder();
        fs::create_dir_all(folder.file().parent().unwrap()).unwrap();
        let newer = br#"{"version": 2, "sensitivity": "quiet", "new": true}"#;
        fs::write(folder.file(), newer).unwrap();
        let (store, applied) = Store::open(Some(folder.file()), false);
        assert_eq!(applied, Settings::default());
        assert_eq!(store.status().saving, Saving::Newer);
        store.record(|settings| settings.sensitivity = Sensitivity::Focused);
        assert_eq!(fs::read(folder.file()).unwrap(), newer);
        // The person can choose to start over; then choices are saved.
        store.reset().unwrap();
        assert!(!folder.file().exists());
        store.record(|settings| settings.sensitivity = Sensitivity::Focused);
        assert_eq!(read(&folder.file()), Contents::Settings(store.saved()));
    }

    fn put(file: &Path, bytes: &[u8]) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }

    /// What was kept beside `file`, in order.
    fn kept(file: &Path) -> Vec<Vec<u8>> {
        (1..)
            .map(|n| file.with_file_name(format!("settings-unreadable-{n}.json")))
            .map_while(|copy| fs::read(copy).ok())
            .collect()
    }

    #[test]
    fn a_file_that_could_not_be_read_is_said_and_kept_before_it_is_replaced() {
        let oversized = vec![b' '; (MAX_BYTES + 1) as usize];
        for damaged in [
            &b""[..],
            b"{\"version\": 1, \"liveListOn\": fal",
            b"[1, 2]",
            b"{\"liveListOn\": false}",
            b"{\"version\": 0, \"liveListOn\": false}",
            b"\xff\xfe",
            &oversized,
        ] {
            let folder = folder();
            let file = folder.file();
            put(&file, damaged);
            let (store, applied) = Store::open(Some(file.clone()), false);
            assert_eq!(applied, Settings::default());
            let status = store.status();
            assert_eq!((status.saving, status.error), (Saving::On, None));
            assert_eq!(status.unread, Some(Unread::All));
            // Launch, and a choice that changes nothing, leave it alone.
            store.record(|_| {});
            assert_eq!(fs::read(&file).unwrap(), damaged);
            assert!(kept(&file).is_empty());

            store.record(|settings| settings.live_list = false);
            store.record(|settings| settings.time_check = false);
            assert_eq!(store.status().error, None);
            assert_eq!(kept(&file), [damaged], "one copy, whole");
            assert_eq!(read(&file), Contents::Settings(store.saved()));
            // Still said in this launch, and not in the next.
            assert_eq!(store.status().unread, Some(Unread::All));
            let (next, saved) = Store::open(Some(file.clone()), false);
            assert_eq!(next.status().unread, None);
            assert!(!saved.live_list);

            // Damaged again: the earlier copy is not replaced.
            put(&file, b"again");
            let (store, _) = Store::open(Some(file.clone()), false);
            store.record(|settings| settings.live_list = false);
            assert_eq!(kept(&file), [damaged, b"again"]);

            // Reset settings leaves nothing of them.
            let other = file.with_file_name("settings-unreadable-notes.txt");
            put(&other, b"not ours");
            store.reset().unwrap();
            assert!(!file.exists() && kept(&file).is_empty() && other.exists());
            assert_eq!(store.status().unread, None);
            store.record(|settings| settings.live_list = false);
            assert!(kept(&file).is_empty());
        }
    }

    #[test]
    fn one_choice_that_could_not_be_read_is_said_and_the_others_hold() {
        for (damaged, wrong) in [
            (r#""liveListOn": "no""#, "a switch"),
            (r#""liveListOn": null"#, "a switch without a value"),
            (r#""cueProvider": "fictional""#, "a provider"),
            (r#""callPrompt": {"offerOn": 0}"#, "the call offer"),
            (r#""callPrompt": false"#, "the call offer's group"),
            (r#""screenReading": "no""#, "a choice that can be absent"),
            (r#""calendarSeriesAgreed": "yes""#, "an answer"),
            (r#""meetingsForAiAppsOn": 1"#, "sharing"),
            (r#""notesModelOverride": 4"#, "a model"),
            (r#""panels": {"sidebarWidth": "wide"}"#, "a size"),
            (r#""companionDragged": "left""#, "a position"),
            (r#""companionDragged": [640]"#, "half a position"),
            (r#""companionDragged": [640, "48"]"#, "a position in words"),
            (r#""companionDraggedDisplay": {"x": 0}"#, "a display"),
            (r#""callPrompt": {"notFor": [4]}"#, "a skipped app"),
        ] {
            let folder = folder();
            let file = folder.file();
            let bytes = format!(r#"{{"version": 1, "timeCheckOn": false, {damaged}}}"#);
            put(&file, bytes.as_bytes());
            let (store, applied) = Store::open(Some(file.clone()), false);
            assert_eq!(store.status().unread, Some(Unread::Some), "{wrong}");
            let expected = Settings {
                time_check: false,
                ..Settings::default()
            };
            assert_eq!(applied, expected, "{wrong}");
            store.record(|settings| settings.sensitivity = Sensitivity::Quiet);
            assert_eq!(kept(&file), [bytes.as_bytes()], "{wrong}");
        }
    }

    #[test]
    fn what_can_still_be_read_beside_a_damaged_value_is_used() {
        for (damaged, expected) in [
            (
                r#""callPrompt": {"notFor": ["us.zoom.xos", {}, "com.apple.Safari"]}"#,
                Settings {
                    call_prompt_not_for: vec!["us.zoom.xos".into(), "com.apple.Safari".into()],
                    ..Settings::default()
                },
            ),
            (
                r#""companionDragged": [640, 48], "companionDraggedDisplay": [0]"#,
                Settings {
                    companion_dragged: Some((640, 48)),
                    ..Settings::default()
                },
            ),
            // A calendar choice that is not known includes no calendar.
            (
                r#""calendarSelectedIds": ["fictional-calendar", 7]"#,
                Settings {
                    calendar_selected_ids: Some(vec![]),
                    ..Settings::default()
                },
            ),
            (
                r#""calendarSelectedIds": "fictional-calendar""#,
                Settings {
                    calendar_selected_ids: Some(vec![]),
                    ..Settings::default()
                },
            ),
        ] {
            let folder = folder();
            let file = folder.file();
            let bytes = format!(r#"{{"version": 1, {damaged}}}"#);
            put(&file, bytes.as_bytes());
            let (store, applied) = Store::open(Some(file.clone()), false);
            assert_eq!(applied, expected, "{damaged}");
            assert_eq!(store.status().unread, Some(Unread::Some), "{damaged}");
            store.record(|settings| settings.time_check = false);
            assert_eq!(kept(&file), [bytes.as_bytes()], "{damaged}");
        }
    }

    /// Every build since 24 November wrote these keys as lists of text, pairs
    /// of 32-bit whole numbers, null, or not at all.
    #[test]
    fn what_earlier_builds_wrote_for_calendars_position_and_skipped_apps_is_not_damage() {
        let long: Vec<_> = (0..100).map(|n| format!("{n:0>400}")).collect();
        let over_a_later_limit = format!(r#""calendarSelectedIds": {}"#, json!(long));
        for written in [
            // 24 November (945a6fcc), before the other keys existed.
            r#""callPrompt": {"enabled": true, "notFor": []}"#,
            r#""callPrompt": {"enabled": true, "notFor": ["us.zoom.xos", "com.example.retired"]}"#,
            // 28 November (1171234c): no choice of calendars, none, and more
            // text than a later build takes.
            r#""calendarSelectedIds": null"#,
            r#""calendarSelectedIds": []"#,
            &over_a_later_limit,
            // 1 December (e1e8487e): never moved, moved, and off any display.
            r#""companionDragged": null"#,
            r#""companionDragged": [-1440, 320]"#,
            r#""companionDragged": [2147483647, -2147483648]"#,
            // 29 December (853d5dd1): with the display it was on.
            r#""companionDragged": null, "companionDraggedDisplay": null"#,
            r#""companionDragged": [640, 48], "companionDraggedDisplay": null"#,
            r#""companionDragged": [640, 48], "companionDraggedDisplay": [200000, 0]"#,
            // Written by none of them, and no value either.
            r#""callPrompt": {"notFor": null}"#,
            r#""callPrompt": {"notFor": [null]}"#,
        ] {
            let folder = folder();
            let file = folder.file();
            put(&file, format!(r#"{{"version": 1, {written}}}"#).as_bytes());
            let (store, _) = Store::open(Some(file.clone()), false);
            assert_eq!(store.status().unread, None, "{written:.80}");
            store.record(|settings| settings.time_check = false);
            assert!(kept(&file).is_empty(), "{written:.80}");
        }
    }

    #[test]
    fn an_unread_series_answer_is_said_until_one_is_given_or_settings_are_reset() {
        for (text, unread) in [
            ("", true),
            (r#"{"version": 1, "calendarSeriesAgreed": "yes"}"#, true),
            (r#"{"version": 1, "calendarSeriesAgreed": false}"#, false),
            (r#"{"version": 1, "liveListOn": "no"}"#, false),
            (r#"{"version": 2, "calendarSeriesAgreed": "yes"}"#, false),
        ] {
            let folder = folder();
            put(&folder.file(), text.as_bytes());
            let open = || Store::open(Some(folder.file()), false).0;
            let said = |store: &Store| {
                let status = serde_json::to_value(store.status()).unwrap();
                status.get("seriesAnswerUnread") == Some(&json!(true))
            };
            let store = open();
            assert_eq!(said(&store), unread, "{text}");
            for on in [true, false] {
                let store = open();
                store.record(|settings| settings.calendar_series_agreed = Some(on));
                assert!(!said(&store), "{text}");
                put(&folder.file(), text.as_bytes());
            }
            // Another choice is no answer: still so in this launch, and the
            // next one reads a file without any.
            store.record(|settings| settings.time_check = false);
            assert_eq!(said(&store), unread, "{text}");
            assert!(!said(&open()), "{text}");
            store.reset().unwrap();
            assert!(!said(&store), "{text}");
        }
    }

    #[test]
    fn a_file_that_was_read_or_was_never_there_is_not_called_unread() {
        let folder = folder();
        let file = folder.file();
        let (store, _) = Store::open(Some(file.clone()), false);
        assert_eq!(store.status().unread, None);
        store.record(|settings| *settings = chosen());
        let whole = [
            render(&chosen()),
            render(&Settings::default()),
            // Left out, unknown, retired, no longer offered, out of bounds.
            br#"{"version": 1}"#.to_vec(),
            br#"{"version": 1, "later": [], "mentionCues": "x"}"#.to_vec(),
            br#"{"version": 1, "notesModel": "fictional-model"}"#.to_vec(),
            br#"{"version": 1, "panels": {"notesRatio": 7}}"#.to_vec(),
            br#"{"version": 2, "liveListOn": "x"}"#.to_vec(),
        ];
        for bytes in whole {
            put(&file, &bytes);
            let (store, _) = Store::open(Some(file.clone()), false);
            let text = String::from_utf8_lossy(&bytes);
            assert_eq!(store.status().unread, None, "{text}");
            store.record(|settings| settings.user_name = Some("Mina".into()));
            assert!(kept(&file).is_empty(), "{text}");
        }
        // A lab run does not look.
        put(&file, b"damaged");
        let (lab, _) = Store::open(Some(file.clone()), true);
        assert_eq!(lab.status().unread, None);
    }

    #[test]
    fn a_file_that_cannot_be_kept_is_not_written_over() {
        let folder = folder();
        let file = folder.file();
        // A folder where the file should be can be neither linked nor copied.
        fs::create_dir_all(file.join("fictional")).unwrap();
        let (store, _) = Store::open(Some(file.clone()), false);
        assert_eq!(store.status().unread, Some(Unread::All));
        store.record(|settings| settings.live_list = false);
        assert!(store.status().error.is_some());
        assert!(!store.saved().live_list, "the choice holds until Quit");
        assert!(file.join("fictional").exists());
        assert!(kept(&file).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_without_read_access_is_said_and_kept_as_it_is() {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder();
        let file = folder.file();
        put(&file, &render(&chosen()));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&file).is_ok() {
            return; // Run as an administrator, who can read anything.
        }
        let (store, _) = Store::open(Some(file.clone()), false);
        assert_eq!(store.status().unread, Some(Unread::All));
        store.record(|settings| settings.time_check = false);
        assert_eq!(store.status().error, None);
        let copy = file.with_file_name("settings-unreadable-1.json");
        fs::set_permissions(&copy, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read(&copy), Contents::Settings(chosen()));
        assert_eq!(read(&file), Contents::Settings(store.saved()));
    }

    #[test]
    fn where_files_cannot_be_linked_the_bytes_are_copied_over_nothing() {
        let folder = folder();
        let (from, to) = (folder.file(), folder.file().with_file_name("copy"));
        put(&from, b"damaged");
        copy_new(&from, &to).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"damaged");
        put(&from, b"later");
        let refused = copy_new(&from, &to).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&to).unwrap(), b"damaged");
    }

    /// Version 1 as this release writes it. A later format must still read
    /// this file (or migrate it); change the test only with a migration.
    #[test]
    fn a_version_1_file_reads_as_written() {
        let file = br#"{
  "callPrompt": { "offerOn": true, "notFor": ["com.microsoft.teams2"] },
  "companionPosition": "topCenter",
  "floatingWindow": true,
  "notesModel": "claude-sonnet-5-5",
  "panels": { "notesRatio": null, "sidebarWidth": 240.0 },
  "questionSize": "standard",
  "sensitivity": "quiet",
  "transcriptionLanguage": "en",
  "userName": "Sam",
  "version": 1
}"#;
        let settings = parse(file);
        assert_eq!(
            settings,
            Settings {
                notes_model: "claude-sonnet-5-5",
                companion_position: CompanionPosition::TopCenter,
                sensitivity: Sensitivity::Quiet,
                panels: Panels {
                    sidebar_width: Some(240.0),
                    notes_ratio: None,
                },
                user_name: Some("Sam".into()),
                call_prompt_enabled: true,
                call_prompt_not_for: vec!["com.microsoft.teams2".into()],
                ..Settings::default()
            }
        );
        assert_eq!(parse(&render(&settings)), settings);
    }

    /// Whole files as earlier releases rendered them (keys from `render` at
    /// each commit; values fictional). Every choice an earlier release could
    /// save is kept, keys it did not know take today's defaults, and the
    /// six keys retired when a default changed (`cueRunningList`,
    /// `mentionCues`, `keepRunningInMenuBar`, `callPrompt.enabled`,
    /// `cueUtterancesOn`, `suggestCalendarSeries`) are ignored as documented on `Settings`. Change a fixture only with a migration.
    #[test]
    fn files_written_by_each_earlier_release_keep_their_choices() {
        // 24 November (945a6fcc): the first settings file.
        let nov_24 = parse(
            br#"{
  "version": 1,
  "transcriptionLanguage": "multi",
  "notesModel": "claude-haiku-5-5",
  "questionSize": "large",
  "companionPosition": "topLeft",
  "sensitivity": "focused",
  "floatingWindow": false,
  "panels": { "sidebarWidth": 280.0, "notesRatio": 0.55 },
  "userName": "Rowan",
  "callPrompt": { "enabled": true, "notFor": ["us.zoom.xos"] }
}"#,
        );
        assert_eq!(
            nov_24,
            Settings {
                transcription_language: Language::Multilingual,
                notes_model: "claude-haiku-5-5",
                question_size: QuestionSize::Large,
                companion_position: CompanionPosition::TopLeft,
                sensitivity: Sensitivity::Focused,
                overlay_enabled: false,
                panels: Panels {
                    sidebar_width: Some(280.0),
                    notes_ratio: Some(0.55),
                },
                user_name: Some("Rowan".into()),
                call_prompt_not_for: vec!["us.zoom.xos".into()],
                ..Settings::default()
            }
        );

        // The call offer's default turned on later on 25 November (2a41bf4f)
        // without a new key, so this release wrote `enabled: false` by
        // default. That key is retired: the offer reads as on.
        assert!(
            parse(br#"{"version": 1, "callPrompt": {"enabled": false, "notFor": []}}"#)
                .call_prompt_enabled
        );

        // 25 November (0c50d458): providers, keep-after-session, updates.
        let nov_25 = parse(
            br#"{
  "version": 1,
  "transcriptionProvider": "elevenlabs",
  "transcriptionLanguage": "en",
  "cueProvider": "gemini",
  "cueModelOverride": "gemini-3-flash",
  "notesModel": "claude-opus-5-5",
  "notesModelOverride": null,
  "questionSize": "standard",
  "companionPosition": "bottomRight",
  "sensitivity": "quiet",
  "floatingWindow": true,
  "panels": { "sidebarWidth": null, "notesRatio": null },
  "userName": null,
  "callPrompt": { "enabled": false, "autoStart": true, "notFor": [] },
  "keepRunningInMenuBar": false,
  "afterSessionKeep": "ask",
  "checkForUpdatesAtLaunch": false
}"#,
        );
        assert_eq!(
            nov_25,
            Settings {
                transcription_provider: TranscriptionProvider::ElevenLabs,
                cue_provider: CueProvider::Gemini,
                cue_model_override: Some("gemini-3-flash".into()),
                sensitivity: Sensitivity::Quiet,
                // Retired key: saved on every write while the default was off.
                call_prompt_enabled: true,
                call_prompt_auto_start: true,
                after_session_keep: AfterSessionKeep::Ask,
                check_for_updates_at_launch: false,
                // Retired key: saved on every write while the default was off.
                keep_running_in_menu_bar: true,
                ..Settings::default()
            }
        );

        // 1 December (089399fd~1): calendar, companion drag, prior context,
        // and the retired `cueRunningList` and `mentionCues` keys.
        let dec_1 = parse(
            br#"{
  "version": 1,
  "transcriptionProvider": "deepgram",
  "transcriptionLanguage": "en",
  "cueProvider": "anthropic",
  "cueModelOverride": null,
  "notesModel": "claude-sonnet-5-5",
  "notesModelOverride": null,
  "cueRunningList": false,
  "questionSize": "standard",
  "companionPosition": "topCenter",
  "companionDragged": [640, 48],
  "sensitivity": "balanced",
  "mentionCues": true,
  "floatingWindow": true,
  "panels": { "sidebarWidth": 240.0, "notesRatio": null },
  "userName": "Ines",
  "callPrompt": { "enabled": true, "autoStart": false, "notFor": ["com.google.Chrome"] },
  "calendarPrompts": true,
  "calendarAgenda": true,
  "calendarSelectedIds": ["fictional-calendar-a"],
  "keepRunningInMenuBar": true,
  "afterSessionKeep": "off",
  "checkForUpdatesAtLaunch": true,
  "autoPriorContext": false,
  "meetSpeakerNames": true
}"#,
        );
        assert_eq!(
            dec_1,
            Settings {
                notes_model: "claude-sonnet-5-5",
                companion_position: CompanionPosition::TopCenter,
                companion_dragged: Some((640, 48)),
                panels: Panels {
                    sidebar_width: Some(240.0),
                    notes_ratio: None,
                },
                user_name: Some("Ines".into()),
                call_prompt_not_for: vec!["com.google.Chrome".into()],
                calendar_prompts: true,
                calendar_agenda: true,
                calendar_selected_ids: Some(vec!["fictional-calendar-a".into()]),
                after_session_keep: AfterSessionKeep::Off,
                auto_prior_context: false,
                meet_speaker_names: true,
                // Retired keys take today's defaults.
                cue_running_list: true,
                mention_cues: false,
                ..Settings::default()
            }
        );

        // 9 December (1cd58f5c~1): everything but the menu bar rename.
        let dec_9 = parse(
            br#"{
  "version": 1,
  "transcriptionProvider": "deepgram",
  "transcriptionLanguage": "en",
  "cueProvider": "openai",
  "cueModelOverride": null,
  "notesModel": "claude-opus-5-5",
  "notesModelOverride": null,
  "cueRunningListOn": false,
  "liveListOn": false,
  "cueUtterancesOn": true,
  "cueOwnerDateRuleOn": false,
  "questionSize": "standard",
  "companionPosition": "topRight",
  "companionDragged": null,
  "sensitivity": "balanced",
  "mentionCuesOn": true,
  "recordAudio": true,
  "floatingWindow": true,
  "panels": { "sidebarWidth": null, "notesRatio": 0.5 },
  "userName": null,
  "callPrompt": { "enabled": true, "autoStart": false, "notFor": [] },
  "calendarPrompts": false,
  "calendarAgenda": false,
  "calendarSelectedIds": [],
  "keepRunningInMenuBar": false,
  "afterSessionKeep": "auto",
  "checkForUpdatesAtLaunch": true,
  "autoPriorContext": true,
  "meetSpeakerNames": false,
  "speakerSidesFromAttendees": false
}"#,
        );
        assert_eq!(
            dec_9,
            Settings {
                cue_provider: CueProvider::OpenAi,
                cue_running_list: false,
                live_list: false,
                // Retired key (`cueUtterancesOn`): whole utterances take
                // today's default, on.
                companion_position: CompanionPosition::TopRight,
                mention_cues: true,
                record_audio: true,
                panels: Panels {
                    sidebar_width: None,
                    notes_ratio: Some(0.5),
                },
                calendar_selected_ids: Some(vec![]),
                speaker_sides_from_attendees: false,
                keep_running_in_menu_bar: true,
                ..Settings::default()
            }
        );

        // Each reads back unchanged once this release has saved it, in the
        // current keys only.
        for settings in [nov_24, nov_25, dec_1, dec_9] {
            let bytes = render(&settings);
            assert_eq!(parse(&bytes), settings);
            let text = String::from_utf8(bytes).unwrap();
            for retired in [
                "\"cueRunningList\"",
                "\"mentionCues\"",
                "\"keepRunningInMenuBar\"",
                "\"enabled\"",
                "\"cueUtterancesOn\"",
            ] {
                assert!(!text.contains(retired), "{retired}");
            }
        }
    }

    #[test]
    fn each_invalid_field_takes_its_default_and_the_rest_are_kept() {
        let parsed = parse(
            br#"{
                "version": 1,
                "transcriptionProvider": "other",
                "transcriptionLanguage": "fr",
                "cueProvider": "other-provider",
                "cueModelOverride": "bad model with spaces",
                "notesModel": "some-other-model",
                "notesModelOverride": "../traversal",
                "questionSize": "large",
                "companionPosition": "middle",
                "sensitivity": 3,
                "floatingWindow": "no",
                "panels": { "sidebarWidth": 9000, "notesRatio": 0.4 },
                "userName": "Robert'); DROP",
                "callPrompt": {
                    "offerOn": "yes",
                    "notFor": ["us.zoom.xos", "com.example.unknown", 4, "us.zoom.xos"]
                },
                "transcript": "an unknown field is ignored",
                "keys": { "anthropic": "never read" },
                "checkForUpdatesAtLaunch": "yes"
            }"#,
        );
        assert_eq!(
            parsed,
            Settings {
                question_size: QuestionSize::Large,
                panels: Panels {
                    sidebar_width: None,
                    notes_ratio: Some(0.4),
                },
                call_prompt_enabled: true,
                call_prompt_not_for: vec!["us.zoom.xos".into()],
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_lab_run_neither_reads_nor_writes_the_file() {
        let folder = folder();
        let (store, _) = Store::open(Some(folder.file()), false);
        store.record(|settings| *settings = chosen());
        let before = fs::read(folder.file()).unwrap();

        let (lab, applied) = Store::open(Some(folder.file()), true);
        assert!(!applied.call_prompt_enabled);
        assert!(!applied.call_prompt_auto_start);
        assert_eq!(
            applied,
            Settings {
                call_prompt_enabled: false,
                ..Settings::default()
            }
        );
        assert_eq!(lab.status().saving, Saving::LabRun);
        lab.record(|settings| settings.sensitivity = Sensitivity::Balanced);
        lab.reset().unwrap();
        assert_eq!(fs::read(folder.file()).unwrap(), before);
    }

    #[test]
    fn a_lab_launch_is_recognised_and_other_development_settings_are_not() {
        assert!(!lab_run_in(|_| false));
        for name in ["TALKQTE_DEV_LAB_RUN_ID", "TALKQTE_TIMING_LOG"] {
            assert!(lab_run_in(|present| present == name), "{name}");
        }
        // A development name or language applies over the file instead.
        for name in ["TALKQTE_DEV_USER_NAME", "TALKQTE_DEV_STT_LANGUAGE"] {
            assert!(!lab_run_in(|present| present == name), "{name}");
        }
    }

    #[test]
    fn reset_deletes_the_file_and_an_unchanged_choice_writes_nothing() {
        let folder = folder();
        let (store, _) = Store::open(Some(folder.file()), false);
        store.record(|_| {});
        assert!(!folder.file().exists());
        store.record(|settings| settings.overlay_enabled = false);
        assert!(folder.file().exists());
        store.reset().unwrap();
        assert!(!folder.file().exists());
        assert_eq!(store.saved(), Settings::default());
        // Resetting with no file is fine too.
        store.reset().unwrap();
    }

    #[test]
    fn reset_restores_the_live_list_default_and_turns_local_recording_back_off() {
        let folder = folder();
        let (store, _) = Store::open(Some(folder.file()), false);
        store.record(|settings| {
            settings.live_list = false;
            settings.record_audio = true;
        });
        let saved = parse(&fs::read(folder.file()).unwrap());
        assert!(!saved.live_list && saved.record_audio);
        store.reset().unwrap();
        assert!(!folder.file().exists());
        let (_, reopened) = Store::open(Some(folder.file()), false);
        assert!(reopened.live_list);
        assert!(!reopened.record_audio);
    }

    #[test]
    fn a_failed_write_is_reported_and_the_choice_still_holds() {
        let folder = folder();
        // A file where the folder should be: the write cannot happen.
        fs::create_dir_all(&folder.0).unwrap();
        let blocked = folder.0.join("blocked");
        fs::write(&blocked, b"").unwrap();
        let (store, _) = Store::open(Some(blocked.join(FILE_NAME)), false);
        store.record(|settings| settings.sensitivity = Sensitivity::Quiet);
        assert!(store.status().error.is_some());
        assert_eq!(store.saved().sensitivity, Sensitivity::Quiet);
    }

    #[test]
    fn call_prompt_enabled_defaults_true_and_auto_start_defaults_false() {
        assert!(Settings::default().call_prompt_enabled);
        assert!(!Settings::default().call_prompt_auto_start);
        assert!(parse(br#"{"version":1}"#).call_prompt_enabled);
        assert!(parse(br#"{"version":1,"callPrompt":{"offerOn":"no"}}"#).call_prompt_enabled);
        assert!(!parse(br#"{"version":1,"callPrompt":{"offerOn":true}}"#).call_prompt_auto_start);
        let parsed = parse(br#"{"version":1,"callPrompt":{"offerOn":false,"autoStart":true}}"#);
        assert!(!parsed.call_prompt_enabled);
        assert!(parsed.call_prompt_auto_start);
        let non_bool = parse(br#"{"version":1,"callPrompt":{"autoStart":"yes"}}"#);
        assert!(!non_bool.call_prompt_auto_start);
    }

    #[test]
    fn after_session_keep_defaults_to_auto_and_parses_all_modes_safely() {
        assert_eq!(
            Settings::default().after_session_keep,
            AfterSessionKeep::Auto
        );
        for mode in [
            AfterSessionKeep::Auto,
            AfterSessionKeep::Ask,
            AfterSessionKeep::Off,
        ] {
            let settings = Settings {
                after_session_keep: mode,
                ..Default::default()
            };
            assert_eq!(parse(&render(&settings)).after_session_keep, mode);
        }
        // An unknown or invalid value falls back to Auto without dropping valid fields.
        let invalid =
            parse(br#"{"version": 1, "afterSessionKeep": "sometimes", "sensitivity": "quiet"}"#);
        assert_eq!(invalid.after_session_keep, AfterSessionKeep::Auto);
        assert_eq!(invalid.sensitivity, Sensitivity::Quiet);
        assert!(!invalid.calendar_prompts);
        let invalid_cal = parse(br#"{"version": 1, "calendarPrompts": "yes"}"#);
        assert!(!invalid_cal.calendar_prompts);
    }

    #[test]
    fn auto_prior_context_defaults_true_and_parses_safely() {
        assert!(Settings::default().auto_prior_context);
        assert!(parse(br#"{"version": 1, "sensitivity": "quiet"}"#).auto_prior_context);
        let disabled = Settings {
            auto_prior_context: false,
            ..Default::default()
        };
        assert!(!parse(&render(&disabled)).auto_prior_context);
        let invalid = parse(br#"{"version": 1, "autoPriorContext": "yes"}"#);
        assert!(invalid.auto_prior_context);
    }

    #[test]
    fn speaker_sides_from_attendees_defaults_on_and_parses_safely() {
        assert!(Settings::default().speaker_sides_from_attendees);
        assert!(parse(br#"{"version": 1}"#).speaker_sides_from_attendees);
        let off = Settings {
            speaker_sides_from_attendees: false,
            ..Settings::default()
        };
        assert!(!parse(&render(&off)).speaker_sides_from_attendees);
        assert!(
            parse(br#"{"version": 1, "speakerSidesFromAttendees": "no"}"#)
                .speaker_sides_from_attendees
        );
    }

    #[test]
    fn a_calendar_series_is_agreed_to_only_by_a_choice_never_by_the_old_default() {
        let agreed = |file: &str| parse(file.as_bytes()).calendar_series_agreed;
        assert_eq!(Settings::default().calendar_series_agreed, None);
        // The earlier key was saved on every write while the default was on:
        // neither value is an answer, and an earlier off is off either way.
        for file in [
            r#"{"version": 1}"#,
            r#"{"version": 1, "suggestCalendarSeries": true}"#,
            r#"{"version": 1, "suggestCalendarSeries": false}"#,
            r#"{"version": 1, "calendarSeriesAgreed": "yes"}"#,
            r#"{"version": 1, "calendarSeriesAgreed": null}"#,
        ] {
            assert_eq!(agreed(file), None, "{file}");
        }

        // Undecided, the file has no answer in it, whatever else is saved.
        // An earlier build reads the old key, and a missing one as on, so
        // that key says off until the person agrees.
        let written =
            |settings: &Settings| -> Value { serde_json::from_slice(&render(settings)).unwrap() };
        let undecided = written(&Settings::default());
        assert!(undecided.get("calendarSeriesAgreed").is_none());
        assert_eq!(undecided["suggestCalendarSeries"], json!(false));
        for answer in [true, false] {
            let settings = Settings {
                calendar_series_agreed: Some(answer),
                ..Settings::default()
            };
            let file = written(&settings);
            assert_eq!(file["calendarSeriesAgreed"], json!(answer));
            assert_eq!(file["suggestCalendarSeries"], json!(answer));
            assert_eq!(parse(&render(&settings)), settings);
        }

        // An older file saved again for another reason still holds no answer.
        let folder = folder();
        fs::create_dir_all(folder.file().parent().unwrap()).unwrap();
        fs::write(
            folder.file(),
            br#"{"version": 1, "suggestCalendarSeries": true}"#,
        )
        .unwrap();
        let (store, _) = Store::open(Some(folder.file()), false);
        store.record(|settings| settings.sensitivity = Sensitivity::Quiet);
        let (store, saved) = Store::open(Some(folder.file()), false);
        assert_eq!(saved.calendar_series_agreed, None);
        // Reset settings goes back to undecided, not to a no.
        store.record(|settings| settings.calendar_series_agreed = Some(true));
        store.reset().unwrap();
        assert_eq!(store.saved().calendar_series_agreed, None);
        let (_, next_launch) = Store::open(Some(folder.file()), false);
        assert_eq!(next_launch.calendar_series_agreed, None);
    }

    #[test]
    fn meet_speaker_names_defaults_off_and_parses_safely() {
        assert!(!Settings::default().meet_speaker_names);
        assert!(!parse(br#"{"version": 1}"#).meet_speaker_names);
        let on = Settings {
            meet_speaker_names: true,
            ..Default::default()
        };
        assert!(parse(&render(&on)).meet_speaker_names);
        assert!(!parse(br#"{"version": 1, "meetSpeakerNames": "yes"}"#).meet_speaker_names);
    }

    #[test]
    fn audio_recording_defaults_off_and_parses_safely() {
        assert!(!Settings::default().record_audio);
        assert!(!parse(br#"{"version": 1}"#).record_audio);
        let on = Settings {
            record_audio: true,
            ..Default::default()
        };
        assert!(parse(&render(&on)).record_audio);
        assert!(!parse(br#"{"version": 1, "recordAudio": "yes"}"#).record_audio);
    }

    #[test]
    fn mention_cues_default_off_and_parse_safely() {
        assert!(!Settings::default().mention_cues);
        assert!(!parse(br#"{"version": 1}"#).mention_cues);
        let on = Settings {
            mention_cues: true,
            ..Default::default()
        };
        assert!(parse(&render(&on)).mention_cues);
        assert!(!parse(br#"{"version": 1, "mentionCuesOn": "yes"}"#).mention_cues);
        // The earlier key was saved on every write while the default was
        // on: neither value is read as a choice to turn it on.
        assert!(!parse(br#"{"version": 1, "mentionCues": true}"#).mention_cues);
        assert!(!parse(br#"{"version": 1, "mentionCues": false}"#).mention_cues);
    }

    #[test]
    fn the_time_check_defaults_on_and_an_earlier_file_reads_as_on() {
        assert!(Settings::default().time_check);
        // A settings file from before the time check has no key: on.
        assert!(parse(br#"{"version": 1, "mentionCuesOn": true}"#).time_check);
        let off = Settings {
            time_check: false,
            ..Default::default()
        };
        assert!(!parse(&render(&off)).time_check);
        assert!(parse(br#"{"version": 1, "timeCheckOn": "no"}"#).time_check);
    }

    #[test]
    fn a_call_offer_turned_off_stays_off_and_an_old_saved_off_reads_as_on() {
        let off = Settings {
            call_prompt_enabled: false,
            ..Settings::default()
        };
        assert!(!parse(&render(&off)).call_prompt_enabled);
        // A file from before the new key: `enabled: false` was written on
        // every save while the default was off, so it is not read as a choice.
        // Skipped applications and starting automatically are still kept.
        let old = parse(
            br#"{"version": 1, "callPrompt": {"enabled": false, "autoStart": false, "notFor": ["us.zoom.xos"]}}"#,
        );
        assert!(old.call_prompt_enabled);
        assert!(!old.call_prompt_auto_start);
        assert_eq!(old.call_prompt_not_for, vec!["us.zoom.xos".to_string()]);
    }

    #[test]
    fn keep_running_in_menu_bar_defaults_on_and_parses_safely() {
        assert!(Settings::default().keep_running_in_menu_bar);
        assert!(parse(br#"{"version": 1}"#).keep_running_in_menu_bar);
        let off = Settings {
            keep_running_in_menu_bar: false,
            ..Settings::default()
        };
        assert!(!parse(&render(&off)).keep_running_in_menu_bar);
        assert!(
            parse(br#"{"version": 1, "keepRunningInMenuBarOn": "no"}"#).keep_running_in_menu_bar
        );
        // The earlier key was saved on every write while the default was
        // off: neither value is read as a choice.
        assert!(
            parse(br#"{"version": 1, "keepRunningInMenuBar": false}"#).keep_running_in_menu_bar
        );
        assert!(parse(br#"{"version": 1, "keepRunningInMenuBar": true}"#).keep_running_in_menu_bar);
    }

    #[test]
    fn live_list_defaults_on_and_parses_safely() {
        assert!(Settings::default().live_list);
        // Settings files from before the key existed read as on.
        assert!(parse(br#"{"version": 1}"#).live_list);
        let off = Settings {
            live_list: false,
            ..Settings::default()
        };
        assert!(!parse(&render(&off)).live_list);
        assert!(parse(br#"{"version": 1, "liveListOn": "no"}"#).live_list);
    }

    #[test]
    fn whole_utterances_default_on_and_the_owner_date_flag_stays_off() {
        let defaults = Settings::default();
        assert!(defaults.cue_utterances && !defaults.cue_owner_date_rule);
        let old = parse(br#"{"version": 1}"#);
        assert!(old.cue_utterances && !old.cue_owner_date_rule);
        let off =
            parse(br#"{"version": 1, "cueWholeUtterancesOn": false, "cueOwnerDateRuleOn": true}"#);
        assert!(!off.cue_utterances && off.cue_owner_date_rule);
        assert!(parse(br#"{"version": 1, "cueWholeUtterancesOn": "no"}"#).cue_utterances);
        assert!(!parse(br#"{"version": 1, "cueOwnerDateRuleOn": "yes"}"#).cue_owner_date_rule);
        // Turned off in Settings, it stays off.
        let saved = parse(&render(&Settings {
            cue_utterances: false,
            ..Settings::default()
        }));
        assert!(!saved.cue_utterances && !saved.cue_owner_date_rule);
        // The earlier lab key was saved as `false` on every write while it was
        // off by default: neither value is read as a choice.
        assert!(parse(br#"{"version": 1, "cueUtterancesOn": false}"#).cue_utterances);
        assert!(parse(br#"{"version": 1, "cueUtterancesOn": true}"#).cue_utterances);
    }

    #[test]
    fn cue_running_list_defaults_on_and_parses_safely() {
        assert!(Settings::default().cue_running_list);
        assert!(parse(br#"{"version": 1}"#).cue_running_list);
        let off = Settings {
            cue_running_list: false,
            ..Default::default()
        };
        assert!(!parse(&render(&off)).cue_running_list);
        assert!(parse(br#"{"version": 1, "cueRunningListOn": "no"}"#).cue_running_list);
        // The earlier key was saved on every write while the default was
        // off: neither value is read as a choice to turn it off or override.
        assert!(parse(br#"{"version": 1, "cueRunningList": false}"#).cue_running_list);
        assert!(parse(br#"{"version": 1, "cueRunningList": true}"#).cue_running_list);
    }

    #[test]
    fn a_dragged_companion_position_round_trips_and_damage_is_ignored() {
        assert_eq!(Settings::default().companion_dragged, None);
        let dragged = Settings {
            companion_dragged: Some((-1_440, 320)),
            ..Default::default()
        };
        assert_eq!(
            parse(&render(&dragged)).companion_dragged,
            Some((-1_440, 320))
        );
        // With the display it was on, which goes when a preset is chosen.
        let mut placed = Settings {
            companion_dragged_display: Some((-1_920, 0)),
            ..dragged
        };
        assert_eq!(parse(&render(&placed)), placed);
        placed.companion_dragged = None;
        assert_eq!(parse(&render(&placed)).companion_dragged_display, None);
        // A file from before the display was saved, and one where only the
        // display is damaged, still say where the companion was put.
        for old in [
            &br#"{"version": 1, "companionDragged": [-1440, 320]}"#[..],
            br#"{"version": 1, "companionDragged": [-1440, 320], "companionDraggedDisplay": [0]}"#,
        ] {
            let read = parse(old);
            assert_eq!(read.companion_dragged, Some((-1_440, 320)));
            assert_eq!(read.companion_dragged_display, None);
        }
        for bad in [
            &br#"{"version": 1, "companionDragged": [1]}"#[..],
            br#"{"version": 1, "companionDragged": [1, 2, 3]}"#,
            br#"{"version": 1, "companionDragged": ["1", 2]}"#,
            br#"{"version": 1, "companionDragged": [1.5, 2]}"#,
            br#"{"version": 1, "companionDragged": [100001, 2]}"#,
            br#"{"version": 1, "companionDragged": {"x": 1, "y": 2}}"#,
        ] {
            assert_eq!(parse(bad).companion_dragged, None, "{:?}", bad);
        }
    }
}
