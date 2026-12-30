//! How `screen_reader` hands over what it read. It takes its samples and
//! recognises text on a thread of its own, never in an audio callback, and
//! must never hold up the call: the queue is short, `offer` returns at once,
//! and a screen that finds it full is dropped. It is read again, if it is
//! still there, seconds later.
//!
//! ```text
//! reader's thread    settle::Settle::look -> recognise -> Handover::offer
//! app's tick         try_recv -> session lock -> Engine::keep_screen
//! ```
//!
//! Only text with its places crosses. The picture stays with the reader, which
//! drops it once the text is read.
use super::pieces::Piece;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

const WAITING: usize = 2;

/// One screen as recognised, for the session it was read in.
pub(crate) struct Reading {
    pub session: String,
    pub at_ms: u64,
    pub pieces: Vec<Piece>,
}

pub(crate) struct Handover(SyncSender<Reading>);

impl Handover {
    pub(crate) fn new() -> (Self, Receiver<Reading>) {
        let (sender, receiver) = sync_channel(WAITING);
        (Self(sender), receiver)
    }

    /// Never waits. False if the reading was dropped.
    pub(crate) fn offer(&self, reading: Reading) -> bool {
        self.0.try_send(reading).is_ok()
    }
}
