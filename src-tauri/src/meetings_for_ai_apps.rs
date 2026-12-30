//! Lets AI apps on this computer read the kept meetings a person shares with
//! them: a second way to start the same executable, `talkqte mcp`, that
//! speaks the Model Context Protocol over its standard input and output and
//! is nothing else. See `docs/meetings-for-ai-apps.md`.
//!
//! `lib.rs` asks [`asked`] before anything of Tauri exists. This mode then
//! has no window, no menu bar item, no updater and no capture. It reads no
//! provider key, opens no connection, and writes nothing anywhere: no file,
//! no log, and nothing on standard error. It ends when its input closes.
//!
//! Two switches decide what it gives, and both are read again from disk at
//! every tool call, so a change in the app applies without restarting the
//! AI app:
//!
//! - `meetingsForAiAppsOn` in `settings.json`. While it is off, every tool
//!   answers with one fixed sentence and nothing from any meeting.
//! - `sharedWithAiApps` in a kept meeting's own file. Only meetings with it
//!   are listed, read or searched; any other ID gives the same answer as one
//!   that does not exist.
//!
//! Both are off by default. `meetings_for_ai_apps_commands.rs` holds the
//! switch's commands and `meeting_history_commands.rs` the one for a meeting;
//! only the notebook window may call them.
//!
//! - `protocol.rs`: JSON-RPC lines and the two generations of the protocol.
//! - `tools.rs`: the three read-only tools and what each answer holds.

mod protocol;
mod tools;

use crate::{
    meeting_history::{self, SharedReader},
    settings,
};
use std::{
    ffi::OsString,
    io::{BufRead, Write},
    path::PathBuf,
};

/// The first argument that starts this mode.
pub const ARGUMENT: &str = "mcp";

/// The app's identifier in `tauri.conf.json`, which names its folder in the
/// system's place for application data. A test holds the two together.
const IDENTIFIER: &str = "com.talkqte.desktop";

/// A debug build reads its data from the folder this names, so a test can
/// start the real executable on made-up meetings. A release build ignores it.
#[cfg(debug_assertions)]
const DEV_DATA_DIR: &str = "TALKQTE_DEV_MCP_DATA_DIR";

/// Whether the process was started as `talkqte mcp`: the first argument is
/// exactly that word. Anything else starts the app as before.
pub fn asked(mut arguments: impl Iterator<Item = OsString>) -> bool {
    arguments.nth(1).is_some_and(|first| first == ARGUMENT)
}

/// Serves standard input and output until input ends.
pub fn run() {
    // A panic's message goes nowhere: it could quote what was being read.
    std::panic::set_hook(Box::new(|_| {}));
    let library = Library::on_this_computer();
    serve(std::io::stdin().lock(), std::io::stdout().lock(), &library);
}

/// Where the app keeps its settings and meetings on this computer.
pub(crate) struct Library {
    data: Option<PathBuf>,
    lab_run: bool,
}

impl Library {
    fn on_this_computer() -> Self {
        #[cfg(debug_assertions)]
        if let Some(folder) = std::env::var_os(DEV_DATA_DIR).filter(|folder| !folder.is_empty()) {
            return Self::at(PathBuf::from(folder));
        }
        Self {
            data: data_folder(),
            // A lab run keeps the person's meetings out of its evidence.
            lab_run: settings::lab_run(),
        }
    }

    /// The app's data folder at `data`, which holds `settings.json` and
    /// `meetings`.
    #[cfg_attr(not(any(debug_assertions, test)), allow(dead_code))]
    pub(crate) fn at(data: PathBuf) -> Self {
        Self {
            data: Some(data),
            lab_run: false,
        }
    }

    /// The shared meetings, if the person turned the feature on. Reads the
    /// settings file now; a file from a newer TalkQTE counts as off.
    fn shared(&self) -> Option<SharedReader> {
        let data = self.data.as_ref().filter(|_| !self.lab_run)?;
        match settings::read(&data.join(settings::FILE_NAME)) {
            settings::Contents::Settings(saved) if saved.meetings_for_ai_apps => {
                Some(SharedReader::open(data.join(meeting_history::DIR)))
            }
            _ => None,
        }
    }
}

/// The folder Tauri gives the app for its data (`app_data_dir`): the
/// system's data folder and the app's identifier.
fn data_folder() -> Option<PathBuf> {
    dirs::data_dir().map(|folder| folder.join(IDENTIFIER))
}

/// Answers the requests on `input`, one line each, until it ends or `output`
/// is closed. Never panics and never reads a line without a bound.
pub(crate) fn serve(mut input: impl BufRead, mut output: impl Write, library: &Library) {
    let mut connection = protocol::Connection::default();
    loop {
        let reply = match protocol::read_line(&mut input) {
            protocol::Incoming::End => return,
            protocol::Incoming::TooLong => Some(protocol::too_long()),
            protocol::Incoming::Line(line) => {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    connection.handle(&line, library)
                }))
                .unwrap_or_else(|_| Some(protocol::internal_error(serde_json::Value::Null)))
            }
        };
        let Some(reply) = reply else {
            continue;
        };
        // Compact JSON holds no line break of its own.
        let Ok(mut line) = serde_json::to_vec(&reply) else {
            continue;
        };
        line.push(b'\n');
        if output.write_all(&line).is_err() || output.flush().is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
