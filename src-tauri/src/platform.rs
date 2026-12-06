//! What this build can do on the platform it was built for, for the notebook
//! to say truthfully. Each answer is fixed at build time from the adapters
//! this platform has; nothing here queries a device, a permission or the
//! network. See docs/platforms.md for the evidence behind each platform.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Macos,
    Windows,
    Linux,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub os: Os,
    /// The microphone check and microphone-only live sessions have a capture
    /// adapter here (Core Audio on macOS, WASAPI on Windows, ALSA on Linux).
    pub microphone: bool,
    /// Another application's audio: ScreenCaptureKit and the Core Audio
    /// system tap on macOS, WASAPI process loopback on Windows.
    pub application_audio: bool,
    /// The "a call seems to be starting" offer: macOS only so far.
    pub call_prompt: bool,
    /// Opt-in macOS Calendar pre-call prompts (EventKit): macOS only so far.
    pub calendar_prompts: bool,
    /// The companion follows the person over full-screen apps on every
    /// Space: macOS only so far. Elsewhere it is an always-on-top window
    /// whose stacking depends on the window manager.
    pub companion_over_full_screen: bool,
}

pub const fn capabilities() -> Capabilities {
    let os = if cfg!(target_os = "macos") {
        Os::Macos
    } else if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "linux") {
        Os::Linux
    } else {
        Os::Other
    };
    let macos = matches!(os, Os::Macos);
    Capabilities {
        os,
        microphone: !matches!(os, Os::Other),
        application_audio: macos || matches!(os, Os::Windows),
        call_prompt: macos,
        calendar_prompts: macos,
        companion_over_full_screen: macos,
    }
}

#[tauri::command]
pub fn platform_capabilities() -> Capabilities {
    capabilities()
}

/// Where this build keeps saved provider keys, as named mid-sentence in a
/// message ("could not be read from …"). The same words the notebook uses
/// (`keyStoreName` in src/lib/providerKeys.ts). Expands to a string literal so
/// fixed messages can `concat!` it and stay `&'static str`.
#[cfg(target_os = "macos")]
macro_rules! key_store {
    () => {
        "your Mac's Keychain"
    };
}
#[cfg(windows)]
macro_rules! key_store {
    () => {
        "Windows Credential Manager"
    };
}
#[cfg(not(any(target_os = "macos", windows)))]
macro_rules! key_store {
    () => {
        "your desktop keyring"
    };
}
pub(crate) use key_store;

/// Where something is kept, mid-sentence ("on …", "… 's disk"): "this Mac"
/// on macOS and "this computer" elsewhere. The same words the notebook uses
/// (`thisDevice` in src/lib/platform.ts). Expands to a string literal like
/// `key_store!`.
#[cfg(target_os = "macos")]
macro_rules! this_device {
    () => {
        "this Mac"
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! this_device {
    () => {
        "this computer"
    };
}
pub(crate) use this_device;

/// The sentence telling the person where to allow the microphone or camera,
/// without the closing ", then try again." Starts with a capital so a message
/// can begin a sentence with it. macOS lists TalkQTE by name; Windows has one
/// switch for every desktop app; Linux desktops differ, so it names none.
#[cfg(target_os = "macos")]
macro_rules! allow_in_privacy_settings {
    (microphone) => {
        "Allow TalkQTE in System Settings → Privacy & Security → Microphone"
    };
    (camera) => {
        "Allow TalkQTE in System Settings → Privacy & Security → Camera"
    };
}
#[cfg(windows)]
macro_rules! allow_in_privacy_settings {
    (microphone) => {
        "Allow microphone access for desktop apps in Settings → Privacy & security → Microphone"
    };
    (camera) => {
        "Allow camera access for desktop apps in Settings → Privacy & security → Camera"
    };
}
#[cfg(not(any(target_os = "macos", windows)))]
macro_rules! allow_in_privacy_settings {
    (microphone) => {
        "Allow microphone access for TalkQTE in your desktop's privacy settings"
    };
    (camera) => {
        "Allow camera access for TalkQTE in your desktop's privacy settings"
    };
}
pub(crate) use allow_in_privacy_settings;

/// A data folder as the notebook shows it: under the home folder as
/// `~/…` on macOS and Linux, under the roaming app data folder as
/// `%APPDATA%\…` on Windows, and otherwise in full. `windows` is
/// `cfg!(windows)` outside tests, so either form can be checked anywhere.
pub fn shown_folder(
    folder: &std::path::Path,
    home: Option<&std::path::Path>,
    app_data: Option<&std::path::Path>,
    windows: bool,
) -> String {
    let (base, prefix, separator) = if windows {
        (app_data, "%APPDATA%", "\\")
    } else {
        (home, "~", "/")
    };
    match base.and_then(|base| folder.strip_prefix(base).ok()) {
        Some(rest) => std::iter::once(prefix.into())
            .chain(
                rest.components()
                    .map(|part| part.as_os_str().to_string_lossy()),
            )
            .collect::<Vec<_>>()
            .join(separator),
        None => folder.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The notebook's claims follow the adapters compiled in: application
    /// audio exists on macOS and Windows; the call prompt only where its
    /// macOS adapter does.
    #[test]
    fn capabilities_match_the_adapters_built_for_this_platform() {
        let caps = capabilities();
        assert_eq!(
            caps.application_audio,
            cfg!(any(target_os = "macos", windows))
        );
        assert_eq!(caps.call_prompt, cfg!(target_os = "macos"));
        assert_eq!(caps.calendar_prompts, cfg!(target_os = "macos"));
        assert_eq!(
            caps.microphone,
            cfg!(any(target_os = "macos", windows, target_os = "linux"))
        );
        let json = serde_json::to_value(caps).unwrap();
        assert!(json.get("applicationAudio").is_some());
        assert!(json.get("calendarPrompts").is_some());
        assert!(json.get("companionOverFullScreen").is_some());
        #[cfg(windows)]
        assert_eq!(json["os"], "windows");
        #[cfg(target_os = "linux")]
        assert_eq!(json["os"], "linux");
        #[cfg(target_os = "macos")]
        assert_eq!(json["os"], "macos");
    }

    /// Messages built in Rust name the store and the settings the way the
    /// notebook does on the same platform, never macOS words elsewhere.
    #[test]
    fn platform_words_name_this_platforms_store_and_settings() {
        let words = [
            this_device!(),
            key_store!(),
            allow_in_privacy_settings!(microphone),
            allow_in_privacy_settings!(camera),
        ];
        #[cfg(target_os = "macos")]
        assert_eq!(
            words,
            [
                "this Mac",
                "your Mac's Keychain",
                "Allow TalkQTE in System Settings → Privacy & Security → Microphone",
                "Allow TalkQTE in System Settings → Privacy & Security → Camera",
            ]
        );
        #[cfg(windows)]
        assert_eq!(
            words,
            [
                "this computer",
                "Windows Credential Manager",
                "Allow microphone access for desktop apps in Settings → Privacy & security → Microphone",
                "Allow camera access for desktop apps in Settings → Privacy & security → Camera",
            ]
        );
        #[cfg(not(any(target_os = "macos", windows)))]
        assert_eq!(
            words,
            [
                "this computer",
                "your desktop keyring",
                "Allow microphone access for TalkQTE in your desktop's privacy settings",
                "Allow camera access for TalkQTE in your desktop's privacy settings",
            ]
        );
        if !cfg!(target_os = "macos") {
            for text in words {
                assert!(
                    !text.contains("Keychain")
                        && !text.contains("System Settings")
                        && !text.contains("Mac")
                );
            }
        }
    }

    /// Settings shows the meetings folder as each platform writes it, not
    /// the macOS path everywhere.
    #[test]
    fn shown_folder_abbreviates_the_home_or_app_data_folder() {
        use std::path::Path;
        let home = Path::new("/home/ada");
        let data = Path::new("/roaming");
        assert_eq!(
            shown_folder(
                Path::new("/home/ada/Library/Application Support/com.talkqte.desktop/meetings"),
                Some(home),
                Some(data),
                false,
            ),
            "~/Library/Application Support/com.talkqte.desktop/meetings"
        );
        assert_eq!(
            shown_folder(
                Path::new("/home/ada/.local/share/com.talkqte.desktop/meetings"),
                Some(home),
                None,
                false,
            ),
            "~/.local/share/com.talkqte.desktop/meetings"
        );
        assert_eq!(
            shown_folder(
                Path::new("/roaming/com.talkqte.desktop/meetings"),
                Some(home),
                Some(data),
                true,
            ),
            "%APPDATA%\\com.talkqte.desktop\\meetings"
        );
        // Outside the expected base, the full path.
        assert_eq!(
            shown_folder(Path::new("/srv/meetings"), Some(home), Some(data), false),
            "/srv/meetings"
        );
        assert_eq!(
            shown_folder(Path::new("/srv/meetings"), Some(home), None, true),
            "/srv/meetings"
        );
    }
}
