//! Saved notes ownership. Store -> registry -> allowance is the only nested
//! order. Publication holds the registry across bounded disk writes only;
//! no key read, network transport or async wait may run under these guards.
use crate::{
    meeting_history::{self, Meeting, Store},
    notes_allowance::Allowance,
};
use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard},
};

#[derive(Default)]
pub(crate) struct SavedNotes(Mutex<Registry>);

#[derive(Default)]
pub(crate) struct Registry {
    // Includes deleted IDs until process exit. Never evict a spent account.
    allowances: BTreeMap<String, Allowance>,
}

pub(crate) struct AliasPublication<'a> {
    state: MutexGuard<'a, Registry>,
    id: String,
    inserted: bool,
    remove_unpublished: bool,
}

impl meeting_history::KeepPublication for AliasPublication<'_> {
    fn committed(&mut self) {
        self.remove_unpublished = false;
    }
    fn proven_unpublished(&mut self) {
        self.remove_unpublished = self.inserted;
    }
}

impl Drop for AliasPublication<'_> {
    fn drop(&mut self) {
        // Default is conservative retention, including panic and ambiguous
        // filesystem errors. Rollback requires an explicit proof from Store
        // that no canonical publication was attempted.
        if self.remove_unpublished {
            self.state.allowances.remove(&self.id);
        }
    }
}

impl SavedNotes {
    /// Called only by Store::keep_with_publication under its mutation lock.
    /// The Arc was captured together with this meeting's source under runtime.
    pub fn publication(
        &self,
        id: &str,
        allowance: Allowance,
    ) -> Result<AliasPublication<'_>, meeting_history::Error> {
        if !meeting_history::valid_id(id) {
            return Err(meeting_history::Error::Invalid);
        }
        let mut state = self
            .0
            .lock()
            .map_err(|_| meeting_history::Error::Unreadable)?;
        let inserted = if let Some(existing) = state.allowances.get(id) {
            if !existing.same(&allowance) {
                return Err(meeting_history::Error::Invalid);
            }
            false
        } else {
            if state.allowances.len() >= meeting_history::MAX_MEETINGS {
                return Err(meeting_history::Error::Full);
            }
            state.allowances.insert(id.into(), allowance);
            true
        };
        Ok(AliasPublication {
            state,
            id: id.into(),
            inserted,
            remove_unpublished: false,
        })
    }

    /// Legacy allocation is permitted only after the saved ID/revision has
    /// been read under Store's guard. It cannot race Keep publication.
    #[allow(dead_code)] // Command wiring follows the independently checked accounting boundary.
    pub fn with_snapshot<T>(
        &self,
        store: &Store,
        id: &str,
        revision: u64,
        work: impl FnOnce(&mut Registry, &Meeting, Allowance) -> Result<T, String>,
    ) -> Result<T, String> {
        store.with_question_snapshot(id, revision, |meeting| {
            let mut state = self.0.lock().map_err(|_| "Saved notes are unavailable.")?;
            let allowance = if let Some(existing) = state.allowances.get(id) {
                existing.clone()
            } else {
                if state.allowances.len() >= meeting_history::MAX_MEETINGS { return Err("This launch has reached its saved-notes scope limit. Nothing was sent.".into()); }
                let allowance = Allowance::default();
                state.allowances.insert(id.into(), allowance.clone());
                allowance
            };
            work(&mut state, meeting, allowance)
        }).map_err(|_| "The saved meeting changed or is unavailable. Nothing was sent.".to_string())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting_history::KeepPublication;

    #[test]
    fn repeated_alias_never_replaces_divergent_account_and_failed_preparation_only_releases_new_alias(
    ) {
        let notes = SavedNotes::default();
        let id = "00000000000000000000000000000001";
        let allowance = Allowance::default();
        notes
            .publication(id, allowance.clone())
            .unwrap()
            .committed();
        assert!(notes.publication(id, Allowance::default()).is_err());
        let mut repeated = notes.publication(id, allowance.clone()).unwrap();
        repeated.proven_unpublished();
        drop(repeated);
        assert!(notes.0.lock().unwrap().allowances[id].same(&allowance));
        let new_id = "00000000000000000000000000000002";
        let mut uncommitted = notes.publication(new_id, Allowance::default()).unwrap();
        uncommitted.proven_unpublished();
        drop(uncommitted);
        assert!(!notes.0.lock().unwrap().allowances.contains_key(new_id));
    }

    #[test]
    fn full_process_registry_refuses_new_alias_without_eviction_or_counter_reset() {
        let notes = SavedNotes::default();
        let spent = Allowance::default();
        spent.reserve(Some(1)).unwrap().settle(true);
        for index in 0..meeting_history::MAX_MEETINGS {
            notes
                .publication(&format!("{index:032x}"), spent.clone())
                .unwrap()
                .committed();
        }
        let id = format!("{:032x}", meeting_history::MAX_MEETINGS);
        assert!(matches!(
            notes.publication(&id, Allowance::default()),
            Err(meeting_history::Error::Full)
        ));
        assert_eq!(
            notes.0.lock().unwrap().allowances.len(),
            meeting_history::MAX_MEETINGS
        );
        assert_eq!(spent.usage().unwrap().sent_attempts, 1);
        assert!(std::mem::size_of::<(String, Allowance)>() <= 40);
    }
    #[test]
    fn simultaneous_legacy_reads_share_one_account_and_deletion_keeps_tombstone() {
        use std::sync::Arc;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "talkqte-notes-legacy-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let store = Arc::new(Store::open(Some(path), false));
        let content = serde_json::from_value(serde_json::json!({
            "startedAtMs":1,"durationMs":1,"sources":"microphone","notes":"Fictional labels.",
            "transcript":[{"atMs":0,"text":"Check the seed order."}],"cues":[]
        }))
        .unwrap();
        let meeting = store.keep("Fictional legacy meeting", content).unwrap();
        let notes = Arc::new(SavedNotes::default());
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let (store, notes, barrier, id) = (
                    store.clone(),
                    notes.clone(),
                    barrier.clone(),
                    meeting.id.clone(),
                );
                std::thread::spawn(move || {
                    barrier.wait();
                    notes
                        .with_snapshot(&store, &id, 1, |_, _, account| Ok(account))
                        .unwrap()
                })
            })
            .collect();
        barrier.wait();
        let accounts: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        assert!(accounts[0].same(&accounts[1]));
        accounts[0].reserve(Some(100)).unwrap().settle(true);
        assert_eq!(accounts[1].usage().unwrap().sent_attempts, 1);
        store.delete(&meeting.id).unwrap();
        assert!(notes
            .with_snapshot(&store, &meeting.id, 1, |_, _, _| Ok(()))
            .is_err());
        assert!(notes
            .publication(&meeting.id, Allowance::default())
            .is_err());
        assert!(notes.publication(&meeting.id, accounts[0].clone()).is_ok());
    }
}
