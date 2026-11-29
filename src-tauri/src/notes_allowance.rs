//! Process-local notes accounting shared by the ended notebook and saved IDs.
//! A reservation belongs to an operation, never to a component or revision.
use crate::meeting_notes::{Refusal, SPEND_CAP_MICRO_USD};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default)]
pub(crate) struct Allowance(Arc<Mutex<Ledger>>);

#[derive(Debug, Default)]
struct Ledger {
    sent: u8,
    reserved: u64,
    unpriced: bool,
    next: u64,
    pending: Option<(u64, Option<u64>)>,
}

#[derive(Clone, Debug)]
pub(crate) struct Reservation {
    allowance: Allowance,
    id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Usage {
    pub sent_attempts: u8,
    pub reserved_micro_usd: u64,
    pub unpriced: bool,
    pub pending: bool,
}

impl Allowance {
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn check_locked(ledger: &Ledger, worst: Option<u64>) -> Result<(), Refusal> {
        if ledger.pending.is_some() {
            return Err(Refusal::Writing);
        }
        if ledger.sent >= 2 {
            return Err(Refusal::AlreadySent);
        }
        if ledger.unpriced || (worst.is_none() && ledger.sent > 0) {
            return Err(Refusal::RetryUnpriced);
        }
        if worst.is_some_and(|cost| {
            ledger
                .reserved
                .checked_add(cost)
                .is_none_or(|total| total > SPEND_CAP_MICRO_USD)
        }) {
            return Err(Refusal::SpendCap);
        }
        Ok(())
    }

    pub fn check(&self, worst: Option<u64>) -> Result<(), Refusal> {
        let ledger = self.0.lock().map_err(|_| Refusal::AlreadySent)?;
        Self::check_locked(&ledger, worst)
    }

    /// The existing current-session first request can be unpriced. Saved
    /// regeneration separately refuses unknown pricing before calling this.
    pub fn reserve(&self, worst: Option<u64>) -> Result<Reservation, Refusal> {
        let mut ledger = self.0.lock().map_err(|_| Refusal::AlreadySent)?;
        Self::check_locked(&ledger, worst)?;
        let id = ledger.next.checked_add(1).ok_or(Refusal::AlreadySent)?;
        ledger.next = id;
        ledger.pending = Some((id, worst));
        Ok(Reservation {
            allowance: self.clone(),
            id,
        })
    }

    pub fn usage(&self) -> Result<Usage, Refusal> {
        let ledger = self.0.lock().map_err(|_| Refusal::AlreadySent)?;
        Ok(Usage {
            sent_attempts: ledger.sent,
            reserved_micro_usd: ledger
                .reserved
                .saturating_add(ledger.pending.and_then(|(_, cost)| cost).unwrap_or(0)),
            unpriced: ledger.unpriced,
            pending: ledger.pending.is_some(),
        })
    }
}

impl Reservation {
    /// Called even when source acceptance fails. Unknown transport outcomes
    /// settle as sent; only a confirmed unsent result releases its reservation.
    /// Repeated or obsolete settlement cannot release a different operation.
    pub fn settle(&self, sent: bool) {
        let Ok(mut ledger) = self.allowance.0.lock() else {
            return;
        };
        if !ledger.pending.is_some_and(|(id, _)| id == self.id) {
            return;
        }
        let (_, worst) = ledger.pending.take().expect("matched reservation");
        if sent {
            ledger.sent = ledger.sent.saturating_add(1);
            if let Some(worst) = worst {
                ledger.reserved = ledger.reserved.saturating_add(worst);
            } else {
                ledger.unpriced = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_current_and_saved_allowance_never_admits_a_third_send() {
        let current = Allowance::default();
        let first = current.reserve(Some(300_000)).unwrap();
        // Keep shares the exact mutable account while the first send is held.
        let saved = current.clone();
        assert!(saved.same(&current));
        assert_eq!(saved.reserve(Some(300_000)).unwrap_err(), Refusal::Writing);
        first.settle(true);
        let second = saved.reserve(Some(400_000)).unwrap();
        second.settle(true);
        assert_eq!(current.check(Some(1)), Err(Refusal::AlreadySent));
        assert_eq!(saved.usage().unwrap().reserved_micro_usd, 700_000);
    }

    #[test]
    fn unsent_and_duplicate_old_settlement_cannot_release_new_reservation() {
        let allowance = Allowance::default();
        let first = allowance.reserve(Some(500_000)).unwrap();
        first.settle(false);
        let second = allowance.reserve(Some(600_000)).unwrap();
        first.settle(false);
        first.settle(true);
        assert!(allowance.usage().unwrap().pending);
        assert_eq!(allowance.usage().unwrap().sent_attempts, 0);
        second.settle(true);
        assert_eq!(allowance.check(Some(400_001)), Err(Refusal::SpendCap));
        allowance.reserve(Some(400_000)).unwrap().settle(true);
        assert_eq!(
            allowance.usage().unwrap().reserved_micro_usd,
            SPEND_CAP_MICRO_USD
        );
    }

    #[test]
    fn unknown_outcome_keeps_worst_case_and_unknown_price_refuses_followup() {
        let priced = Allowance::default();
        priced.reserve(Some(800_000)).unwrap().settle(true);
        assert_eq!(priced.check(Some(200_001)), Err(Refusal::SpendCap));
        let custom = Allowance::default();
        custom.reserve(None).unwrap().settle(true);
        assert_eq!(custom.check(Some(1)), Err(Refusal::RetryUnpriced));
    }

    #[test]
    fn simultaneous_reservations_share_one_slot_and_ledger_is_fixed_size() {
        let allowance = Allowance::default();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let (allowance, barrier) = (allowance.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    allowance.reserve(Some(100))
                })
            })
            .collect();
        barrier.wait();
        let results: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert!(std::mem::size_of::<Ledger>() <= 64);
    }

    #[test]
    fn poisoned_account_fails_closed_instead_of_resetting_allowance() {
        let allowance = Allowance::default();
        let other = allowance.clone();
        let _ = std::thread::spawn(move || {
            let _guard = other.0.lock().unwrap();
            panic!("fictional accounting failure");
        })
        .join();
        assert_eq!(allowance.check(Some(1)), Err(Refusal::AlreadySent));
        assert_eq!(allowance.usage(), Err(Refusal::AlreadySent));
    }
}
