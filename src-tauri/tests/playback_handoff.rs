//! Pure prepared-frame handoff tests, isolated from the app's test allocator.
//! No app/codec/output/command wiring; Cargo's existing native test jobs run this
//! integration-test binary using the already locked rtrb dependency.
#[path = "playback_handoff/handoff.rs"]
pub mod playback_handoff;
