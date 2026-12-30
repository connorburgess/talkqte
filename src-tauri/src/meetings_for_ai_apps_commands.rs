//! The switch for `meetings_for_ai_apps`: whether AI apps on this computer
//! may read the kept meetings the person shares with them. The switch for
//! one meeting is `set_kept_meeting_shared_with_ai_apps`, with the other
//! kept-meeting commands.
//!
//! The settings file decides, because the other process reads that and not
//! this one's memory. So a choice counts only once it is written: if it
//! cannot be, the command says so and the earlier choice stands.
//!
//! Only the notebook may call these (`capabilities/main.json`); the
//! companion may not (`tests/command_permissions.rs`).

use crate::settings::{Saving, Store};
use serde::Serialize;

const ONLY_NOTEBOOK: &str = "Only the notebook can change this.";
const LAB_RUN: &str = "Lab runs do not share meetings with AI apps.";
const NOT_SAVED: &str =
    "That could not be saved, so nothing changed: AI apps can read what they could before.";
const NOWHERE: &str = "Settings are not being saved, so this cannot be changed.";

/// Why the choice cannot be changed in this launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Fixed {
    /// A lab run neither reads nor writes the settings file.
    LabRun,
    /// The settings file was written by a newer TalkQTE and is left alone.
    NewerSettings,
    /// There is no folder to keep settings in.
    NoFolder,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingsForAiApps {
    /// Whether AI apps may read shared meetings, as the settings file says.
    on: bool,
    /// Whether the choice can be changed: only while settings are saved.
    can_change: bool,
    /// Why it cannot be, for Settings to say.
    #[serde(skip_serializing_if = "Option::is_none")]
    fixed: Option<Fixed>,
    /// The path of this running executable, which an AI app starts with the
    /// argument `mcp`. Settings shows it for the person to copy; it is not
    /// logged or sent anywhere. Absent when the system does not say where
    /// the executable is, or the path is not text.
    #[serde(skip_serializing_if = "Option::is_none")]
    executable: Option<String>,
}

/// Where this executable is, as the system reports it.
fn executable() -> Option<String> {
    let path = std::env::current_exe().ok()?;
    path.is_absolute()
        .then(|| path.into_os_string().into_string().ok())
        .flatten()
}

fn status(store: &Store) -> MeetingsForAiApps {
    let saving = store.status().saving;
    MeetingsForAiApps {
        on: store.saved().meetings_for_ai_apps,
        can_change: saving == Saving::On,
        fixed: match saving {
            Saving::On => None,
            Saving::LabRun => Some(Fixed::LabRun),
            Saving::Newer => Some(Fixed::NewerSettings),
            Saving::Unavailable => Some(Fixed::NoFolder),
        },
        executable: executable(),
    }
}

/// Turns the feature on or off in the settings file, or changes nothing.
pub(crate) fn set(store: &Store, on: bool) -> Result<MeetingsForAiApps, String> {
    if store.status().saving != Saving::On {
        return Err(NOWHERE.into());
    }
    let before = store.saved().meetings_for_ai_apps;
    store.record(|settings| settings.meetings_for_ai_apps = on);
    if before != on && store.status().error.is_some() {
        // The file still says `before`. So does this, again.
        store.record(|settings| settings.meetings_for_ai_apps = before);
        return Err(NOT_SAVED.into());
    }
    Ok(status(store))
}

fn notebook(label: &str) -> Result<(), String> {
    if label != "main" {
        return Err(ONLY_NOTEBOOK.into());
    }
    Ok(())
}

/// In a lab run this answers "off, and cannot be changed" so that Settings
/// can say why; nothing can be turned on there.
#[tauri::command]
pub(crate) fn meetings_for_ai_apps_status<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    store: tauri::State<'_, Store>,
) -> Result<MeetingsForAiApps, String> {
    notebook(window.label())?;
    Ok(status(&store))
}

#[tauri::command]
pub(crate) fn set_meetings_for_ai_apps<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    store: tauri::State<'_, Store>,
    on: bool,
) -> Result<MeetingsForAiApps, String> {
    notebook(window.label())?;
    if crate::settings::lab_run() {
        return Err(LAB_RUN.into());
    }
    set(&store, on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{self, Contents, FILE_NAME};

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "talkqte-ai-apps-switch-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self) -> std::path::PathBuf {
            self.0.join(FILE_NAME)
        }

        fn on_disk(&self) -> bool {
            match settings::read(&self.file()) {
                Contents::Settings(saved) => saved.meetings_for_ai_apps,
                Contents::Newer => panic!("a newer file"),
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_switch_is_off_until_set_and_the_file_holds_each_choice() {
        let folder = Folder::new("choice");
        let (store, saved) = Store::open(Some(folder.file()), false);
        assert!(!saved.meetings_for_ai_apps);
        let first = status(&store);
        assert!(!first.on && first.can_change);
        assert_eq!(first.fixed, None);
        assert!(!folder.file().exists(), "reading the switch writes nothing");

        assert!(set(&store, true).unwrap().on);
        assert!(folder.on_disk());
        // A second app launch reads the same choice.
        assert!(
            Store::open(Some(folder.file()), false)
                .1
                .meetings_for_ai_apps
        );

        assert!(!set(&store, false).unwrap().on);
        assert!(!folder.on_disk());
        let text = std::fs::read_to_string(folder.file()).unwrap();
        assert!(!text.contains("meetingsForAiAppsOn"), "absent while off");
    }

    #[test]
    fn a_choice_that_cannot_be_written_changes_nothing_and_says_so() {
        let folder = Folder::new("refused");
        let (store, _) = Store::open(Some(folder.file()), false);
        set(&store, true).unwrap();
        // A folder where the temporary file would go: the write fails.
        let temporary = folder
            .0
            .join(format!(".{FILE_NAME}.{}.tmp", std::process::id()));
        std::fs::create_dir(&temporary).unwrap();
        assert_eq!(set(&store, false), Err(NOT_SAVED.into()));
        assert!(status(&store).on, "the app still says what the file says");
        assert!(folder.on_disk(), "AI apps still read what they could");
    }

    #[test]
    fn it_cannot_be_turned_on_where_settings_are_not_saved() {
        // A lab run, no folder, and a file from a newer TalkQTE.
        let folder = Folder::new("newer");
        std::fs::write(
            folder.file(),
            br#"{"version": 99, "meetingsForAiAppsOn": true}"#,
        )
        .unwrap();
        for ((store, _), why) in [
            (Store::open(Some(folder.file()), true), Fixed::LabRun),
            (Store::open(None, false), Fixed::NoFolder),
            (
                Store::open(Some(folder.file()), false),
                Fixed::NewerSettings,
            ),
        ] {
            let now = status(&store);
            assert!(!now.on && !now.can_change);
            assert_eq!(now.fixed, Some(why), "Settings can say why");
            assert_eq!(set(&store, true), Err(NOWHERE.into()));
            assert!(!status(&store).on);
        }
        // The newer file is left as it was.
        assert_eq!(
            std::fs::read(folder.file()).unwrap(),
            br#"{"version": 99, "meetingsForAiAppsOn": true}"#
        );
    }

    #[test]
    fn the_companion_may_not_ask() {
        assert_eq!(notebook("cue"), Err(ONLY_NOTEBOOK.into()));
        assert_eq!(notebook("main"), Ok(()));
    }

    /// Settings shows this path in the entry a person copies into an AI
    /// app, so it has to be the program that is running: here, this test.
    #[test]
    fn the_status_gives_the_path_of_the_running_executable() {
        let folder = Folder::new("path");
        let (store, _) = Store::open(Some(folder.file()), false);
        let path = status(&store).executable.expect("a path");
        let path = std::path::Path::new(&path);
        assert!(path.is_absolute());
        assert!(path.is_file());
        assert_eq!(path, std::env::current_exe().unwrap());
        // As the page receives it: under `executable`, beside the switch.
        let sent = serde_json::to_value(status(&store)).unwrap();
        assert_eq!(sent["executable"], path.to_str().unwrap());
        assert_eq!(sent["on"], false);
        assert_eq!(sent["canChange"], true);
        assert!(sent.get("fixed").is_none());
        // Reading it wrote nothing.
        assert!(!folder.file().exists());
    }
}
