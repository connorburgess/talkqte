//! The audio waiting to go to a provider's socket thread.
//!
//! Each stream's socket thread drains a bounded channel of blocks. While the
//! thread cannot drain it (the Keychain is still asking for a password before
//! the key can be read, or the connection is still being made), the channel
//! fills in about 12.8 seconds of 100 ms blocks. Audio that arrives after that
//! is held here, in order, up to [`MAX_HELD_MS`], and sent late once the
//! channel has room again, instead of being dropped at once. Only audio beyond
//! that bound is refused, and the caller drops and reports it as before.
//!
//! The bound is on audio, not on pushes, so a source that pushes small blocks
//! holds as much time as one that pushes 100 ms blocks.

use super::{cloud::Full, SAMPLE_RATE};
use std::{
    collections::VecDeque,
    sync::mpsc::{SyncSender, TrySendError},
    time::{Duration, Instant},
};

/// Most audio held beyond the channel while the socket thread cannot take it.
pub const MAX_HELD_MS: usize = 30_000;
const MAX_HELD_SAMPLES: usize = MAX_HELD_MS * SAMPLE_RATE / 1_000;
/// Held audio is merged into blocks of up to one second.
const HELD_BLOCK: usize = SAMPLE_RATE;

/// The sending side of a stream's audio channel, with a bounded hold for
/// audio the channel cannot take yet.
pub struct SendQueue {
    audio: Option<SyncSender<Vec<f32>>>,
    held: VecDeque<Vec<f32>>,
    held_samples: usize,
}

impl SendQueue {
    pub fn new(audio: SyncSender<Vec<f32>>) -> Self {
        Self {
            audio: Some(audio),
            held: VecDeque::new(),
            held_samples: 0,
        }
    }

    /// Queues `samples` behind anything already held. Refused only when the
    /// channel is closed or the hold is full.
    pub fn push(&mut self, samples: &[f32]) -> Result<(), Full> {
        if self.audio.is_none() {
            return Err(Full);
        }
        self.release()?;
        if self.held.is_empty() {
            match self.audio.as_ref().ok_or(Full)?.try_send(samples.to_vec()) {
                Ok(()) => return Ok(()),
                Err(TrySendError::Full(block)) => return self.hold(block),
                Err(TrySendError::Disconnected(_)) => return Err(Full),
            }
        }
        self.hold(samples.to_vec())
    }

    /// Audio held here, in samples.
    #[cfg(test)]
    pub fn held_samples(&self) -> usize {
        self.held_samples
    }

    /// Moves held audio into the channel while it has room.
    fn release(&mut self) -> Result<(), Full> {
        let Some(audio) = self.audio.as_ref() else {
            return Err(Full);
        };
        while let Some(block) = self.held.pop_front() {
            let len = block.len();
            match audio.try_send(block) {
                Ok(()) => self.held_samples -= len,
                Err(TrySendError::Full(block)) => {
                    self.held.push_front(block);
                    break;
                }
                Err(TrySendError::Disconnected(_)) => {
                    self.held.clear();
                    self.held_samples = 0;
                    return Err(Full);
                }
            }
        }
        Ok(())
    }

    fn hold(&mut self, block: Vec<f32>) -> Result<(), Full> {
        if self.held_samples + block.len() > MAX_HELD_SAMPLES {
            return Err(Full);
        }
        self.held_samples += block.len();
        match self.held.back_mut() {
            Some(last) if last.len() + block.len() <= HELD_BLOCK => last.extend_from_slice(&block),
            _ => self.held.push_back(block),
        }
        Ok(())
    }

    /// Hands what is held to the channel, waiting until `until` for room,
    /// then closes the channel so the socket thread sends the rest and
    /// closes. `running` says whether the socket thread is still there.
    pub fn close_after_flush(&mut self, until: Instant, running: impl Fn() -> bool) {
        while !self.held.is_empty() && Instant::now() < until && running() {
            if self.release().is_err() {
                break;
            }
            if !self.held.is_empty() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        self.close();
    }

    /// Closes the channel at once; held audio is discarded.
    pub fn close(&mut self) {
        self.audio.take();
        self.held.clear();
        self.held_samples = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn audio_the_channel_cannot_take_is_held_and_sent_late_in_order() {
        let (tx, rx) = mpsc::sync_channel(2);
        let mut queue = SendQueue::new(tx);
        // A socket thread stuck before connecting takes nothing: two blocks
        // fill the channel, the next ten seconds are held, not dropped.
        for n in 0..102 {
            queue.push(&[n as f32; 1_600]).unwrap();
        }
        assert_eq!(queue.held_samples(), 100 * 1_600);
        // The thread starts draining: the held audio follows, in order.
        let mut seen = Vec::new();
        for _ in 0..200 {
            while let Ok(block) = rx.try_recv() {
                seen.extend(block);
            }
            queue.push(&[]).unwrap();
            if queue.held_samples() == 0 {
                break;
            }
        }
        while let Ok(block) = rx.try_recv() {
            seen.extend(block);
        }
        assert_eq!(seen.len(), 102 * 1_600);
        let firsts: Vec<f32> = seen.chunks(1_600).map(|chunk| chunk[0]).collect();
        assert!(firsts.windows(2).all(|pair| pair[0] <= pair[1]), "in order");
    }

    #[test]
    fn the_hold_is_bounded_by_audio_not_by_pushes() {
        let (tx, _rx) = mpsc::sync_channel(1);
        let mut queue = SendQueue::new(tx);
        queue.push(&[0.0; 160]).unwrap();
        // Ten-millisecond pushes: the hold takes 30 s of them, then refuses.
        let mut accepted = 0;
        while queue.push(&[0.0; 160]).is_ok() {
            accepted += 1;
            assert!(accepted <= 3_000);
        }
        assert_eq!(accepted, 3_000);
        assert_eq!(queue.held_samples(), MAX_HELD_SAMPLES);
        assert_eq!(queue.push(&[0.0; 160]), Err(Full));
    }

    #[test]
    fn a_closed_channel_refuses_and_drops_what_was_held() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut queue = SendQueue::new(tx);
        queue.push(&[0.0; 10]).unwrap();
        queue.push(&[0.0; 10]).unwrap();
        drop(rx);
        assert_eq!(queue.push(&[0.0; 10]), Err(Full));
        assert_eq!(queue.held_samples(), 0);
    }

    #[test]
    fn stopping_flushes_what_fits_before_the_deadline_then_closes() {
        let (tx, rx) = mpsc::sync_channel(4);
        let mut queue = SendQueue::new(tx);
        for _ in 0..6 {
            queue.push(&[0.5; 1_600]).unwrap();
        }
        let drain = std::thread::spawn(move || {
            let mut total = 0;
            while let Ok(block) = rx.recv() {
                total += block.len();
            }
            total
        });
        queue.close_after_flush(Instant::now() + Duration::from_secs(2), || true);
        assert_eq!(drain.join().unwrap(), 6 * 1_600);
    }
}
