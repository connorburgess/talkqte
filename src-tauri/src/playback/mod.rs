//! Unwired saved-playback controller and worker. No app setup, IPC, file adapter,
//! codec, output device, gain or SRC policy is installed by this module.
pub mod controller;
#[path = "../playback_core.rs"]
pub mod core;
#[cfg(target_os = "macos")]
pub mod decoder;
pub mod handoff;
pub mod output;
pub mod owner;
pub mod source;
pub mod worker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Invalid,
    Exhausted,
    Stale,
    Busy,
    MissingSource,
    CatalogChanged,
    Decoder,
    Renderer,
    Output,
    Mapping,
    NativeUnavailable,
    Cleanup,
}
