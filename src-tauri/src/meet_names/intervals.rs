//! From successive readings of a call's tiles to the speaking intervals the
//! matcher takes (`speaker_name_suggestions::call_app`). A participant shown
//! speaking in two readings close together was speaking in between; one
//! reading alone says nothing about how long.
//!
//! The intervals go to `Engine::observe_call_app_speaking`, which only ever
//! offers a name for the person to confirm. Nothing reads a call during a
//! session yet, so nothing calls this outside tests.

use super::assumed::Tile;
use crate::speaker_name_suggestions::call_app::SpeakingInterval;

/// Two readings further apart than this are not joined into an interval.
pub const MAX_GAP_MS: u64 = 2_000;

struct Seen {
    key: String,
    name: String,
    own: bool,
    presentation: bool,
}

/// Remembers which tiles the previous reading showed speaking. Holds names
/// from the last reading only, in memory, until [`Tracker::reset`] or drop.
#[derive(Default)]
pub struct Tracker {
    last: Option<(u64, Vec<Seen>)>,
}

impl Tracker {
    /// Takes the tiles read at `at_ms` on the session clock and returns the
    /// intervals since the previous reading.
    pub fn observe(&mut self, at_ms: u64, tiles: &[Tile]) -> Vec<SpeakingInterval> {
        let mut speaking: Vec<Seen> = Vec::new();
        for (index, tile) in tiles.iter().enumerate() {
            if !tile.speaking {
                continue;
            }
            // Two people with one display name are different tiles: the
            // key adds which of them this is, in the order Meet lists them.
            let nth = tiles[..index]
                .iter()
                .filter(|t| t.name == tile.name)
                .count();
            speaking.push(Seen {
                key: format!("{}#{nth}", tile.name),
                name: tile.name.clone(),
                own: tile.own,
                presentation: tile.presentation,
            });
        }
        let intervals = match &self.last {
            Some((before, earlier)) if at_ms > *before && at_ms - before <= MAX_GAP_MS => speaking
                .iter()
                .filter(|now| earlier.iter().any(|then| then.key == now.key))
                .map(|now| SpeakingInterval {
                    participant: now.key.clone(),
                    name: now.name.clone(),
                    start_ms: *before,
                    end_ms: at_ms,
                    own_tile: now.own,
                    presentation: now.presentation,
                })
                .collect(),
            _ => Vec::new(),
        };
        self.last = Some((at_ms, speaking));
        intervals
    }

    /// Forgets the previous reading, as at Stop or when the call is no
    /// longer in front.
    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(name: &str, speaking: bool) -> Tile {
        Tile {
            name: name.into(),
            speaking,
            own: false,
            presentation: false,
        }
    }

    #[test]
    fn a_tile_speaking_in_two_close_readings_gives_the_time_between() {
        let mut tracker = Tracker::default();
        assert!(tracker.observe(1_000, &[tile("Ada Park", true)]).is_empty());
        let found = tracker.observe(1_500, &[tile("Ada Park", true), tile("Ben Ortiz", true)]);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].start_ms, found[0].end_ms),
            ("Ada Park", 1_000, 1_500)
        );
        // Ben was first seen speaking at 1,500; Ada has stopped.
        let found = tracker.observe(2_000, &[tile("Ada Park", false), tile("Ben Ortiz", true)]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Ben Ortiz");
    }

    #[test]
    fn a_long_gap_a_clock_that_goes_back_or_a_reset_joins_nothing() {
        let mut tracker = Tracker::default();
        tracker.observe(1_000, &[tile("Ada Park", true)]);
        assert!(tracker
            .observe(1_000 + MAX_GAP_MS + 1, &[tile("Ada Park", true)])
            .is_empty());
        assert!(tracker.observe(500, &[tile("Ada Park", true)]).is_empty());
        tracker.reset();
        assert!(tracker.observe(900, &[tile("Ada Park", true)]).is_empty());
    }

    #[test]
    fn two_people_with_one_name_keep_separate_keys_and_flags_carry_over() {
        let mut tracker = Tracker::default();
        let mut own = tile("You", true);
        own.own = true;
        let tiles = [tile("Sam Lee", false), tile("Sam Lee", true), own];
        tracker.observe(0, &tiles);
        let found = tracker.observe(500, &tiles);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].participant, "Sam Lee#1");
        assert!(found[1].own_tile);
    }
}
