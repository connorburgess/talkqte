//! Letting go of the archive before an update restarts the app.
//!
//! The restart starts the new copy while this one is still running, so a catalog
//! still locked here would leave Fireflies unavailable in the new copy.
use super::{open_catalog, retire, Error, Host, State};
use crate::integration_catalog as catalog;
use std::{
    sync::{MutexGuard, PoisonError},
    time::Duration,
};

impl Host {
    /// Stops new work, cancels a page or setup in flight, lets a deletion
    /// finish, then closes the catalog and with it the lock. False if that
    /// operation is still running after `wait`: nothing was closed, and the
    /// caller must not restart but call `reclaim_after_deferred_restart`.
    pub fn release_for_restart(&self, wait: Duration) -> bool {
        let mut s = self.settled_state();
        s.released = true;
        if s.busy {
            retire(&mut s, false);
        } else {
            // Nothing to cancel, so a deferred restart can keep the connection.
            s.generation += 1;
            s.auto_sync = false;
            s.once = false;
            if let Some(sync) = &mut s.sync {
                let disconnected = sync.status().state == catalog::SyncState::Disconnected;
                sync.stop(disconnected);
            }
        }
        s.pause_retired = true;
        let (mut s, _) = self
            .idle
            .wait_timeout_while(s, wait, |s| s.busy)
            .unwrap_or_else(PoisonError::into_inner);
        if s.busy {
            return false;
        }
        s.sync = None;
        s.fence_reads();
        true
    }

    /// The restart is not happening after all: reopen the archive, paused.
    /// Scanning resumes only when the person asks, as after a real restart.
    pub fn reclaim_after_deferred_restart(&self) {
        let mut s = self.settled_state();
        s.released = false;
        if s.sync.is_none() && !s.busy {
            if let Some(scope) = s.saved.scope.clone() {
                match open_catalog(&self.root, &scope) {
                    Ok(opened) => {
                        let mut sync = catalog::Sync::new(opened);
                        sync.stop(!s.verified && s.disconnect_retired);
                        s.sync = Some(sync);
                    }
                    Err(_) => s.error = Some(Error::Storage),
                }
            }
        }
        s.snapshot += 1;
        // Admitting nothing this close to the revision ceiling, so the reserve
        // for settling operations stays whole.
        if s.can_admit() {
            let _ = s.bump_settlement();
        }
        s.fence_reads();
    }

    /// Restarting must stay possible after a panic elsewhere; catalog and
    /// connection files are replaced whole, so none is half-written.
    fn settled_state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
