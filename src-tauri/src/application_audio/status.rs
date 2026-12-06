//! The stages and problems a native application-audio owner reports, shared
//! by the macOS ScreenCaptureKit owner and the Windows process-loopback owner
//! so the host can turn either into the same status. Labels only.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Starting,
    CancellingStart,
    Running,
    Stopping,
    StopFailed,
    RemoveFailed,
    Draining,
    Released,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    StreamFailed,
    StartFailed,
    StopFailed,
    RemoveFailed,
    /// macOS refused capture to this process. Just after the Screen
    /// Recording grant, that means TalkQTE must be quit and reopened.
    PermissionNeeded,
    /// The selected application quit or can no longer be captured.
    SourceGone,
    /// The stream began but the system could not capture the application's
    /// audio.
    AudioFailed,
    /// Capture was stopped outside TalkQTE, by the person or the system.
    /// macOS only: Windows has no such control.
    StoppedByMacOS,
    /// Audio arrived in a form TalkQTE could not read.
    AudioUnreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub stage: Stage,
    pub problem: Option<Problem>,
}
