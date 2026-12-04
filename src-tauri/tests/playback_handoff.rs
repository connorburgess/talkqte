//! Independent allocator instrumentation stays in this test binary only.
pub mod playback_handoff {
    include!("../src/playback/handoff.rs");
    mod tests {
        include!("playback_handoff/tests.rs");
    }
}
