//! All content is fictional; every store is a temporary folder.

use super::*;
use crate::calendar_series_commands::{
    accept, account_connected, agreed, answer, clean_at_launch, decline, record_saved, view, Joined,
};
use crate::direct_calendar::Provider;
use crate::meeting_history::{
    tests::{content, Folder},
    Availability, Recovery, INDEX, RECOVERY,
};
use serde_json::{json, Value};
use std::fs;

const ACCOUNT: &str = "google-acct-fictional";

/// The fingerprint of a fictional repeating event on the fictional account.
fn event(id: &str) -> SeriesFingerprint {
    event_in(ACCOUNT, id)
}

fn event_in(account: &str, id: &str) -> SeriesFingerprint {
    SeriesFingerprint::of(Provider::Google, account, "cal-fictional", id)
}

fn tags() -> Vec<String> {
    vec![SeriesFingerprint::account_tag(ACCOUNT)]
}

/// A fictional history, with the memory a running app holds beside it.
struct Weeks {
    folder: Folder,
    store: Store,
    joined: Joined,
}

impl Weeks {
    fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        let store = folder.store();
        Self {
            folder,
            store,
            joined: Joined::default(),
        }
    }

    /// Saves a meeting in `week`, as the app does after Stop: the meeting is
    /// kept, then counted if its session came from a repeating event.
    fn save(&self, title: &str, week: u64, from: Option<&SeriesFingerprint>) -> String {
        let started = 1_796_000_000_000 + week * 604_800_000;
        let id = self
            .store
            .keep(title, content(started, "Fictional transcript."))
            .unwrap()
            .id;
        record_saved(&self.store, &self.joined, from.cloned(), &tags(), &id);
        id
    }

    /// The offer on this meeting in Meetings.
    fn offer(&self, id: &str) -> Option<CalendarSeriesOffer> {
        self.store
            .calendar_series_offer(id, false, &tags())
            .unwrap()
    }

    /// The offer on the ended session whose meeting this is.
    fn after_stop(&self, id: &str) -> Option<CalendarSeriesOffer> {
        self.store.calendar_series_offer(id, true, &tags()).unwrap()
    }

    /// One press on the offer shown for this meeting.
    fn accept(&self, id: &str) -> Result<Series, Error> {
        let offer = self.offer(id).expect("an offer to accept");
        self.press(id, &offer)
    }

    fn press(&self, id: &str, offer: &CalendarSeriesOffer) -> Result<Series, Error> {
        self.store
            .accept_calendar_series(id, &offer.members, offer.series_id.as_deref(), &tags())
    }

    fn index_path(&self) -> std::path::PathBuf {
        self.folder.root().join(INDEX)
    }

    fn index(&self) -> String {
        fs::read_to_string(self.index_path()).unwrap()
    }

    /// The stored list, or null when the file has none.
    fn records(&self) -> Value {
        serde_json::from_str::<Value>(&self.index()).unwrap()["calendarSeries"].clone()
    }

    fn set_records(&self, records: Value) {
        let mut index: Value = serde_json::from_str(&self.index()).unwrap();
        index["calendarSeries"] = records;
        fs::write(
            self.index_path(),
            serde_json::to_vec_pretty(&index).unwrap(),
        )
        .unwrap();
    }

    fn series(&self) -> Vec<Series> {
        self.store.list_series().unwrap().series
    }

    fn revision(&self, id: &str) -> MeetingRef {
        MeetingRef {
            id: id.into(),
            revision: self.store.open_meeting(id).unwrap().revision,
        }
    }
}

fn owned(ids: &[&String]) -> Vec<String> {
    ids.iter().map(|id| (*id).clone()).collect()
}

fn ids(offer: &CalendarSeriesOffer) -> Vec<&str> {
    offer.members.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn two_repeating_events_with_the_same_title_never_link() {
    let weeks = Weeks::new("calendar-same-title");
    let (plan, other) = (event("evt-plan"), event("evt-other"));
    let plan_1 = weeks.save("Thursday planning", 1, Some(&plan));
    let other_1 = weeks.save("Thursday planning", 2, Some(&other));
    // An ad-hoc session with the same title: no calendar event at all.
    let ad_hoc = weeks.save("Thursday planning", 3, None);
    // Three saved meetings share a title, and no two share an event.
    for id in [&plan_1, &other_1, &ad_hoc] {
        assert!(weeks.offer(id).is_none());
        assert!(weeks.after_stop(id).is_none());
    }

    let plan_2 = weeks.save("Thursday planning", 4, Some(&plan));
    let other_2 = weeks.save("Thursday planning", 5, Some(&other));
    assert_eq!(ids(&weeks.offer(&plan_2).unwrap()), [&plan_1, &plan_2]);
    assert_eq!(ids(&weeks.offer(&other_2).unwrap()), [&other_1, &other_2]);
    assert!(weeks.offer(&ad_hoc).is_none());

    // A yes links exactly that event's meetings.
    let linked = weeks.accept(&plan_2).unwrap();
    assert_eq!(linked.meeting_ids, [plan_1.clone(), plan_2.clone()]);
    assert_eq!(weeks.series(), [linked]);
    // The other event still stands alone, with its own two.
    assert_eq!(ids(&weeks.offer(&other_1).unwrap()), [&other_1, &other_2]);
    let second = weeks.accept(&other_1).unwrap();
    assert_eq!(second.meeting_ids, [other_1, other_2]);
    assert!(weeks
        .series()
        .iter()
        .all(|series| !series.meeting_ids.contains(&ad_hoc)));
}

#[test]
fn a_one_off_event_or_an_ad_hoc_session_leaves_the_list_byte_for_byte_unchanged() {
    let weeks = Weeks::new("calendar-one-off");
    let id = weeks.save("Supplier review", 1, None);
    let before = fs::read(weeks.index_path()).unwrap();
    // No repeating event: nothing is written at all.
    assert!(!record_saved(
        &weeks.store,
        &weeks.joined,
        None,
        &tags(),
        &id
    ));
    // A repeating event of an account that is no longer connected, or with
    // the setting off (no account counts as connected then).
    for connected in [vec![], vec!["0123456789abcdef".to_string()]] {
        assert!(!record_saved(
            &weeks.store,
            &weeks.joined,
            Some(event("evt-plan")),
            &connected,
            &id
        ));
    }
    assert_eq!(fs::read(weeks.index_path()).unwrap(), before);
    assert!(!weeks.index().contains("calendarSeries"));

    // A history from before this field loads and is rewritten identically.
    let root = weeks.folder.root();
    let read = weeks.store.read_index_data(&root).ok().unwrap();
    Store::write_index_data(&root, &read).unwrap();
    assert_eq!(fs::read(weeks.index_path()).unwrap(), before);
}

#[test]
fn the_first_occurrence_shows_nothing_and_the_ended_session_asks_twice_at_most() {
    let weeks = Weeks::new("calendar-first");
    let plan = event("evt-plan");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    // Recorded, and nothing to show anywhere.
    assert_eq!(weeks.records()[0]["meetingIds"], json!([first]));
    assert!(weeks.offer(&first).is_none() && weeks.after_stop(&first).is_none());

    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let offer = weeks.after_stop(&second).expect("the second occurrence");
    assert_eq!(ids(&offer), [&first, &second]);
    assert_eq!(offer.name, "Thursday planning");
    assert_eq!(offer.series_id, None);
    assert_eq!(offer.other_started_at_ms.len(), 1);
    // After Stop it is asked of the meeting just saved, not an older one,
    // which shows it in Meetings.
    assert!(weeks.after_stop(&first).is_none());
    assert!(weeks.offer(&first).is_some());

    let third = weeks.save("Thursday planning", 3, Some(&plan));
    assert_eq!(ids(&weeks.after_stop(&third).unwrap()).len(), 3);
    // Left unanswered a third time, the ended session stops asking.
    let fourth = weeks.save("Thursday planning", 4, Some(&plan));
    assert!(weeks.after_stop(&fourth).is_none());
    assert_eq!(ids(&weeks.offer(&fourth).unwrap()).len(), 4);

    // Never while a session is starting, running or paused, on any page.
    for after_stop in [false, true] {
        let shown = view(
            &weeks.store,
            &weeks.joined,
            true,
            &tags(),
            &third,
            after_stop,
        );
        assert_eq!(serde_json::to_value(shown).unwrap(), json!({}));
    }
    let shown = view(&weeks.store, &weeks.joined, false, &tags(), &third, false);
    assert!(serde_json::to_value(shown).unwrap()["offer"].is_object());
}

#[test]
fn one_yes_covers_later_occurrences_and_a_removed_meeting_stays_out() {
    let weeks = Weeks::new("calendar-yes");
    let plan = event("evt-plan");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning, week 2", 2, Some(&plan));
    let series = weeks.accept(&second).unwrap();
    // Named after the newest meeting's saved title.
    assert_eq!(series.name, "Thursday planning, week 2");
    assert_eq!(series.meeting_ids, [first.clone(), second.clone()]);
    // The record now holds the series and no meeting.
    assert_eq!(
        weeks.records(),
        json!([{ "event": plan.event(), "account": plan.account(), "seriesId": series.id }])
    );
    assert!(weeks.offer(&first).is_none() && weeks.offer(&second).is_none());

    // The next occurrence joins when it is saved, and the ended session says so.
    let third = weeks.save("Thursday planning", 3, Some(&plan));
    assert_eq!(
        weeks.series()[0].meeting_ids,
        owned(&[&first, &second, &third])
    );
    let shown = view(&weeks.store, &weeks.joined, false, &tags(), &third, true);
    let shown = serde_json::to_value(shown).unwrap();
    assert_eq!(shown["joined"]["id"], json!(series.id));
    assert!(shown.get("offer").is_none());
    // Only there: Meetings shows the series the usual way.
    let in_meetings = view(&weeks.store, &weeks.joined, false, &tags(), &third, false);
    assert_eq!(serde_json::to_value(in_meetings).unwrap(), json!({}));

    // **Remove from series** is the ordinary unlink: that meeting stays out,
    // the line goes, and later occurrences still join.
    weeks
        .store
        .unlink_meeting_from_series(&series.id, &third)
        .unwrap();
    let shown = view(&weeks.store, &weeks.joined, false, &tags(), &third, true);
    assert_eq!(serde_json::to_value(shown).unwrap(), json!({}));
    let fourth = weeks.save("Thursday planning", 4, Some(&plan));
    assert_eq!(
        weeks.series()[0].meeting_ids,
        owned(&[&first, &second, &fourth])
    );
    assert_eq!(weeks.records()[0]["seriesId"], json!(series.id));
}

#[test]
fn not_a_series_is_remembered_after_a_restart_and_records_nothing_more() {
    let weeks = Weeks::new("calendar-no");
    let plan = event("evt-plan");
    weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    weeks.store.decline_calendar_series(&second).unwrap();
    let declined = json!([{ "event": plan.event(), "account": plan.account(), "declined": true }]);
    assert_eq!(weeks.records(), declined);
    assert!(weeks.offer(&second).is_none());
    assert!(weeks.series().is_empty());

    let reopened = Weeks {
        store: weeks.folder.store(),
        joined: Joined::default(),
        folder: Folder::new("calendar-no-unused"),
    };
    let id = reopened
        .store
        .keep(
            "Thursday planning",
            content(1_799_000_000_000, "Fictional."),
        )
        .unwrap()
        .id;
    assert!(record_saved(
        &reopened.store,
        &reopened.joined,
        Some(plan),
        &tags(),
        &id
    ));
    assert_eq!(weeks.records(), declined);
    assert!(reopened
        .store
        .calendar_series_offer(&id, false, &tags())
        .unwrap()
        .is_none());
    assert!(reopened.store.list_series().unwrap().series.is_empty());
}

#[test]
fn meetings_already_in_a_series_are_added_to_and_never_removed_or_guessed() {
    // Some in one series, others in none: one press adds the others.
    let weeks = Weeks::new("calendar-add");
    let plan = event("evt-plan");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let extra = weeks.save("Roadmap review", 3, None);
    let by_hand = weeks
        .store
        .create_series(
            "Planning sync",
            &[weeks.revision(&first), weeks.revision(&extra)],
        )
        .unwrap();
    let offer = weeks.offer(&second).unwrap();
    assert_eq!(offer.name, "Planning sync");
    assert_eq!(offer.series_id.as_deref(), Some(by_hand.id.as_str()));
    assert_eq!((offer.in_series, offer.this_in_series), (1, false));
    assert!(weeks.offer(&first).unwrap().this_in_series);
    let added = weeks.press(&second, &offer).unwrap();
    assert_eq!(added.id, by_hand.id);
    assert_eq!(added.meeting_ids, owned(&[&first, &extra, &second]));
    assert_eq!(weeks.series().len(), 1);

    // All already in one series together: nothing to offer, until a later one.
    let weeks = Weeks::new("calendar-together");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    weeks
        .store
        .create_series(
            "Planning sync",
            &[weeks.revision(&first), weeks.revision(&second)],
        )
        .unwrap();
    assert!(weeks.offer(&first).is_none() && weeks.offer(&second).is_none());
    let third = weeks.save("Thursday planning", 3, Some(&plan));
    assert_eq!(weeks.offer(&third).unwrap().in_series, 2);

    // Spread over two series: the person sorts it by hand.
    let weeks = Weeks::new("calendar-spread");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let (one, two) = (
        weeks.save("Roadmap review", 3, None),
        weeks.save("Budget check", 4, None),
    );
    for pair in [[&first, &one], [&second, &two]] {
        weeks
            .store
            .create_series("By hand", &pair.map(|id| weeks.revision(id)))
            .unwrap();
    }
    let before = weeks.index();
    assert!(weeks.offer(&first).is_none() && weeks.offer(&second).is_none());
    assert_eq!(weeks.index(), before);
}

#[test]
fn a_series_taken_apart_is_a_no_and_one_lost_to_deletion_can_be_asked_about_again() {
    let plan = event("evt-plan");
    // Unlinked down to one member by the person: declined for good.
    let weeks = Weeks::new("calendar-apart");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let series = weeks.accept(&second).unwrap();
    assert_eq!(
        weeks
            .store
            .unlink_meeting_from_series(&series.id, &first)
            .unwrap(),
        None
    );
    assert_eq!(weeks.records()[0]["declined"], json!(true));
    assert!(weeks.records()[0].get("seriesId").is_none());
    let third = weeks.save("Thursday planning", 3, Some(&plan));
    let fourth = weeks.save("Thursday planning", 4, Some(&plan));
    assert!(weeks.offer(&third).is_none() && weeks.offer(&fourth).is_none());
    assert!(weeks.series().is_empty());

    // Dissolved because a meeting was deleted: the record goes with it.
    let weeks = Weeks::new("calendar-deleted-series");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    weeks.accept(&second).unwrap();
    weeks.store.delete(&first).unwrap();
    assert!(weeks.series().is_empty());
    assert_eq!(weeks.records(), Value::Null);
    let third = weeks.save("Thursday planning", 3, Some(&plan));
    assert!(weeks.offer(&third).is_none());
    let fourth = weeks.save("Thursday planning", 4, Some(&plan));
    assert_eq!(ids(&weeks.offer(&fourth).unwrap()), [&third, &fourth]);

    // A record pointing at a series the file never had reads as a no.
    let weeks = Weeks::new("calendar-dangling");
    let first = weeks.save("Thursday planning", 1, None);
    weeks.set_records(
        json!([{ "event": plan.event(), "account": plan.account(), "seriesId": "a".repeat(32) }]),
    );
    assert!(record_saved(
        &weeks.store,
        &weeks.joined,
        Some(plan.clone()),
        &tags(),
        &first
    ));
    assert!(weeks.series().is_empty());
    assert!(weeks.offer(&first).is_none());
    // And the next write stores it as a no, pointing at nothing.
    weeks.save("Supplier review", 2, None);
    assert_eq!(
        weeks.records(),
        json!([{ "event": plan.event(), "account": plan.account(), "declined": true }])
    );
}

#[test]
fn a_press_on_a_stale_offer_is_refused_and_writes_nothing() {
    let plan = event("evt-plan");
    let stale = |name: &str, change: &dyn Fn(&Weeks, &str, &str)| {
        let weeks = Weeks::new(name);
        let first = weeks.save("Thursday planning", 1, Some(&plan));
        let second = weeks.save("Thursday planning", 2, Some(&plan));
        let offer = weeks.offer(&second).unwrap();
        change(&weeks, &first, &second);
        let before = weeks.index();
        assert_eq!(
            weeks.press(&second, &offer),
            Err(Error::CalendarSeriesStale),
            "{name}"
        );
        assert_eq!(weeks.index(), before, "{name}");
        assert_eq!(
            Error::CalendarSeriesStale.message(),
            "These meetings changed since this was shown. Open the meeting again."
        );
    };
    stale("calendar-stale-renamed", &|weeks, first, _| {
        weeks.store.rename(first, "Quarterly planning").unwrap();
    });
    stale("calendar-stale-deleted", &|weeks, first, _| {
        weeks.store.delete(first).unwrap();
    });
    stale("calendar-stale-another", &|weeks, _, _| {
        weeks.save("Thursday planning", 3, Some(&plan));
    });
    stale("calendar-stale-linked-by-hand", &|weeks, first, _| {
        let extra = weeks.save("Roadmap review", 3, None);
        weeks
            .store
            .create_series("By hand", &[weeks.revision(first), weeks.revision(&extra)])
            .unwrap();
    });
    stale("calendar-stale-answered", &|weeks, _, second| {
        weeks.store.decline_calendar_series(second).unwrap();
    });

    // An account that is no longer connected cannot be answered for.
    let weeks = Weeks::new("calendar-stale-disconnected");
    weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let offer = weeks.offer(&second).unwrap();
    assert_eq!(
        weeks
            .store
            .accept_calendar_series(&second, &offer.members, None, &[]),
        Err(Error::CalendarSeriesStale)
    );
    assert!(weeks.series().is_empty());
}

#[test]
fn deleting_a_meeting_takes_its_id_out_of_every_record() {
    let plan = event("evt-plan");
    let weeks = Weeks::new("calendar-delete");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let third = weeks.save("Thursday planning", 3, Some(&plan));
    weeks.store.delete(&second).unwrap();
    assert_eq!(weeks.records()[0]["meetingIds"], json!([first, third]));
    assert!(!weeks.index().contains(&second));
    // The last meetings of a record take the record with them.
    weeks.store.delete(&first).unwrap();
    weeks.store.delete(&third).unwrap();
    assert!(!weeks.index().contains("calendarSeries"));

    // Interrupted: the meeting is gone and the list that names it stays.
    let weeks = Weeks::new("calendar-delete-interrupted");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let third = weeks.save("Thursday planning", 3, Some(&plan));
    weeks.store.fail_next_index_commit_for_test();
    weeks.store.delete(&first).unwrap();
    assert!(weeks.records()[0]["meetingIds"]
        .as_array()
        .unwrap()
        .contains(&json!(first)));
    // It is never shown or linked meanwhile.
    assert_eq!(ids(&weeks.offer(&third).unwrap()), [&second, &third]);
    // The next launch's repair removes it from the file.
    let reopened = weeks.folder.store();
    assert_eq!(reopened.list(None).meetings.len(), 2);
    assert_eq!(weeks.records()[0]["meetingIds"], json!([second, third]));
    assert!(!weeks.index().contains(&first));

    // An ID the list of meetings no longer names is dropped as the file is
    // read, so it is neither offered nor written back.
    let weeks = Weeks::new("calendar-delete-stale-id");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let gone = "b".repeat(32);
    weeks.set_records(json!([{
        "event": plan.event(),
        "account": plan.account(),
        "meetingIds": [gone, first, second],
    }]));
    assert_eq!(ids(&weeks.offer(&second).unwrap()), [&first, &second]);
    weeks.save("Supplier review", 3, None);
    assert_eq!(weeks.records()[0]["meetingIds"], json!([first, second]));
    assert!(!weeks.index().contains(&gone));
}

#[test]
fn delete_all_the_setting_and_a_disconnect_each_remove_the_records() {
    let plan = event("evt-plan");
    // Delete all meetings: the list goes with the folder.
    let weeks = Weeks::new("calendar-delete-all");
    weeks.save("Thursday planning", 1, Some(&plan));
    weeks.save("Thursday planning", 2, Some(&plan));
    weeks.store.delete_all().unwrap();
    assert!(!weeks.index_path().exists());

    // The setting turned off: every record, in every state; series stay.
    let weeks = Weeks::new("calendar-setting-off");
    weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let series = weeks.accept(&second).unwrap();
    for (title, id) in [("Budget check", "evt-budget"), ("Stand-up", "evt-standup")] {
        weeks.save(title, 3, Some(&event(id)));
    }
    let declined = weeks.save("Stand-up", 4, Some(&event("evt-standup")));
    weeks.store.decline_calendar_series(&declined).unwrap();
    assert_eq!(weeks.records().as_array().unwrap().len(), 3);
    weeks.store.clear_calendar_series().unwrap();
    assert!(!weeks.index().contains("calendarSeries"));
    assert_eq!(weeks.series(), [series]);

    // Two accounts, one disconnected: only its records go.
    let weeks = Weeks::new("calendar-disconnect");
    let (one, two) = (
        event_in("acct-one", "evt-plan"),
        event_in("acct-two", "evt-plan"),
    );
    let both = vec![one.account().to_owned(), two.account().to_owned()];
    let save = |title: &str, week, from: &SeriesFingerprint| {
        let id = weeks.save(title, week, None);
        assert!(record_saved(
            &weeks.store,
            &weeks.joined,
            Some(from.clone()),
            &both,
            &id
        ));
        id
    };
    save("Thursday planning", 1, &one);
    let one_2 = save("Thursday planning", 2, &one);
    save("Thursday planning", 3, &two);
    let two_2 = save("Thursday planning", 4, &two);
    let linked = weeks
        .store
        .accept_calendar_series(
            &two_2,
            &weeks
                .store
                .calendar_series_offer(&two_2, false, &both)
                .unwrap()
                .unwrap()
                .members,
            None,
            &both,
        )
        .unwrap();
    weeks
        .store
        .remove_calendar_series_account(two.account())
        .unwrap();
    let left = weeks.records();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(left[0]["account"], json!(one.account()));
    assert_eq!(
        weeks.series(),
        [linked],
        "a linked series is an ordinary series"
    );

    // The disconnect's write fails: the records stay in the file, and are
    // unusable at once, because the account is no longer connected.
    weeks.store.fail_next_index_commit_for_test();
    assert!(weeks
        .store
        .remove_calendar_series_account(one.account())
        .is_err());
    assert_eq!(weeks.records().as_array().unwrap().len(), 1);
    assert!(weeks
        .store
        .calendar_series_offer(&one_2, false, &[])
        .unwrap()
        .is_none());
    // The next launch removes them before anything is shown.
    let reopened = weeks.folder.store();
    reopened.retain_calendar_series_accounts(&[]).unwrap();
    assert!(!weeks.index().contains("calendarSeries"));
    assert_eq!(reopened.list(None).meetings.len(), 4);
}

#[test]
fn a_damaged_list_or_record_never_makes_meetings_unavailable() {
    let plan = event("evt-plan");
    let weeks = Weeks::new("calendar-damaged");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let good = weeks.records()[0].clone();
    for damaged in [
        json!(null),
        json!("none"),
        json!(7),
        json!({ "event": "x" }),
        json!([null, 3, [], {}, { "event": 5 }]),
    ] {
        weeks.set_records(damaged.clone());
        let reopened = weeks.folder.store();
        assert_eq!(reopened.availability(), Availability::On, "{damaged}");
        assert_eq!(reopened.list(None).meetings.len(), 2, "{damaged}");
        assert!(reopened.list_series().is_ok(), "{damaged}");
        assert!(reopened
            .calendar_series_offer(&second, false, &tags())
            .unwrap()
            .is_none());
    }

    // One damaged record drops only itself.
    let with = |change: &dyn Fn(&mut Value)| {
        let mut bad = good.clone();
        bad["event"] = json!("b".repeat(32));
        change(&mut bad);
        bad
    };
    let bad = [
        with(&|bad| bad["event"] = json!("not a fingerprint")),
        with(&|bad| bad["account"] = json!("short")),
        with(&|bad| bad["meetingIds"] = json!(["not an id"])),
        with(&|bad| bad["meetingIds"] = json!([])),
        with(&|bad| bad["declined"] = json!(true)),
        with(&|bad| bad["seriesId"] = json!("c".repeat(32))),
        with(&|bad| bad["declined"] = json!("yes")),
        // The same event twice: the first is kept.
        with(&|bad| bad["event"] = good["event"].clone()),
        // A meeting that is not in the list.
        with(&|bad| bad["meetingIds"] = json!(["d".repeat(32)])),
    ];
    let mut list = vec![good.clone()];
    list.extend(bad);
    weeks.set_records(Value::Array(list));
    let reopened = weeks.folder.store();
    assert_eq!(reopened.list(None).meetings.len(), 2);
    let offer = reopened
        .calendar_series_offer(&second, false, &tags())
        .unwrap()
        .unwrap();
    assert_eq!(ids(&offer), [&first, &second]);
    // The next write keeps only the good one.
    reopened
        .rename(&first, "Thursday planning, renamed")
        .unwrap();
    assert_eq!(weeks.records(), json!([good]));

    // The interrupted-deletion repair at launch parses the whole file
    // strictly. A damaged list must not stop it, or Meetings is unavailable.
    for damaged in [
        json!(7),
        json!({ "event": "x" }),
        json!([null, { "event": 5 }]),
    ] {
        let weeks = Weeks::new("calendar-damaged-repair");
        let first = weeks.save("Thursday planning", 1, Some(&plan));
        weeks.save("Thursday planning", 2, Some(&plan));
        weeks.store.fail_next_index_commit_for_test();
        weeks.store.delete(&first).unwrap();
        weeks.set_records(damaged.clone());
        let reopened = weeks.folder.store();
        assert_eq!(reopened.availability(), Availability::On, "{damaged}");
        assert_eq!(reopened.list(None).meetings.len(), 1, "{damaged}");
        assert!(!weeks.index().contains(&first), "{damaged}");
        reopened
            .keep("Budget check", content(1_799_000_000_000, "Fictional."))
            .unwrap();
    }
}

#[test]
fn the_list_stays_within_its_bounds() {
    // 21 meetings from one event: the newest 20 are kept.
    let weeks = Weeks::new("calendar-bound-meetings");
    let plan = event("evt-plan");
    let saved: Vec<String> = (0..=MAX_CALENDAR_SERIES_MEETINGS as u64)
        .map(|week| weeks.save("Thursday planning", week, Some(&plan)))
        .collect();
    assert_eq!(weeks.records()[0]["meetingIds"], json!(saved[1..]));

    // 101 events: the oldest still collecting goes for the newest.
    let weeks = Weeks::new("calendar-bound-events");
    let id = weeks.save("Thursday planning", 1, None);
    let events: Vec<SeriesFingerprint> = (0..=MAX_CALENDAR_SERIES)
        .map(|n| event(&format!("evt-{n}")))
        .collect();
    for event in &events {
        assert!(record_saved(
            &weeks.store,
            &weeks.joined,
            Some(event.clone()),
            &tags(),
            &id
        ));
    }
    let stored = weeks.index();
    assert_eq!(
        weeks.records().as_array().unwrap().len(),
        MAX_CALENDAR_SERIES
    );
    assert!(!stored.contains(events[0].event()));
    assert!(stored.contains(events[MAX_CALENDAR_SERIES].event()));

    // Full of answers: a new event is not recorded, and no answer is lost.
    let answered: Vec<Value> = (0..MAX_CALENDAR_SERIES)
        .map(|n| json!({ "event": format!("{n:032x}"), "account": plan.account(), "declined": true }))
        .collect();
    weeks.set_records(Value::Array(answered.clone()));
    assert!(record_saved(
        &weeks.store,
        &weeks.joined,
        Some(plan.clone()),
        &tags(),
        &id
    ));
    assert_eq!(weeks.records(), Value::Array(answered));

    // A file holding more than the bounds is read within them.
    let over: Vec<Value> = (0..MAX_CALENDAR_SERIES + 5)
        .map(|n| json!({ "event": format!("{n:032x}"), "account": plan.account(), "meetingIds": [id] }))
        .collect();
    weeks.set_records(Value::Array(over));
    let read = weeks
        .store
        .read_index_data(&weeks.folder.root())
        .ok()
        .unwrap();
    assert_eq!(read.calendar_series.len(), MAX_CALENDAR_SERIES);
}

#[test]
fn the_fingerprint_reaches_only_the_list_of_meetings() {
    let weeks = Weeks::new("calendar-nowhere-else");
    let plan = event("evt-plan-fictional-repeating");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let secrets = [plan.event(), plan.account(), "evt-plan-fictional-repeating"];
    let clean = |what: &str, text: &str| {
        for secret in secrets {
            assert!(!text.contains(secret), "{what} holds {secret}");
        }
    };

    // What the page is told: the offer, and after a yes the series.
    let offer = weeks.offer(&second).unwrap();
    clean("the offer", &serde_json::to_string(&offer).unwrap());
    // The recovery copy of a session, written while this history exists.
    weeks
        .store
        .write_recovery(&Recovery {
            title: Some("Thursday planning".into()),
            kept_id: None,
            content: content(1_799_000_000_000, "Fictional transcript."),
            recording: None,
        })
        .unwrap();
    let series = weeks.press(&second, &offer).unwrap();
    clean("the series", &serde_json::to_string(&series).unwrap());
    let third = weeks.save("Thursday planning", 3, Some(&plan));
    let shown = view(&weeks.store, &weeks.joined, false, &tags(), &third, true);
    clean("the ended session", &serde_json::to_string(&shown).unwrap());

    // Exports, the meetings list as the page gets it, and prior context,
    // which ranks by title as before and is the same with or without records.
    for id in [&first, &second, &third] {
        let meeting = weeks.store.open_meeting(id).unwrap();
        clean("an export", &meeting.markdown());
        clean("a meeting", &serde_json::to_string(&meeting).unwrap());
    }
    clean(
        "the list",
        &serde_json::to_string(&weeks.store.list(None)).unwrap(),
    );
    clean(
        "a series read",
        &serde_json::to_string(&weeks.store.list_series().unwrap()).unwrap(),
    );
    let context = |weeks: &Weeks| {
        let items = weeks
            .store
            .suggest_prior_context(&[], Some("Thursday planning"), 3)
            .unwrap();
        serde_json::to_string(&items).unwrap()
    };
    let with_records = context(&weeks);
    clean("prior context", &with_records);
    weeks.store.clear_calendar_series().unwrap();
    assert_eq!(context(&weeks), with_records);

    // On disk, only index.json ever held it: no meeting file, no recovery
    // copy, no deletion record.
    let weeks = Weeks::new("calendar-files");
    weeks.save("Thursday planning", 1, Some(&plan));
    weeks.save("Thursday planning", 2, Some(&plan));
    weeks
        .store
        .write_recovery(&Recovery {
            title: Some("Thursday planning".into()),
            kept_id: None,
            content: content(1_799_000_000_000, "Fictional transcript."),
            recording: None,
        })
        .unwrap();
    assert!(weeks.folder.root().join(RECOVERY).exists());
    let mut holding = Vec::new();
    let mut folders = vec![weeks.folder.root()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if String::from_utf8_lossy(&fs::read(&path).unwrap()).contains(plan.event()) {
                holding.push(path.file_name().unwrap().to_string_lossy().into_owned());
            }
        }
    }
    assert_eq!(holding, [INDEX]);
    clean(
        "the stored record's raw ID",
        &weeks
            .index()
            .replace(plan.event(), "")
            .replace(plan.account(), ""),
    );
}

#[test]
fn neither_answer_is_taken_while_a_session_is_live() {
    let plan = event("evt-plan");
    let weeks = Weeks::new("calendar-live-answers");
    weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let offer = weeks.offer(&second).unwrap();
    let before = weeks.index();

    // A row left open in Meetings when a call starts: neither press counts.
    assert_eq!(
        decline(&weeks.store, true, &second),
        Err(Error::CalendarSeriesStale)
    );
    assert_eq!(
        accept(&weeks.store, true, &second, &offer.members, None, &tags()),
        Err(Error::CalendarSeriesStale)
    );
    assert_eq!(weeks.index(), before, "nothing was written during the call");
    assert_eq!(weeks.offer(&second), Some(offer));

    // After the call the same press is taken.
    decline(&weeks.store, false, &second).unwrap();
    assert_eq!(weeks.records()[0]["declined"], json!(true));
}

/// The settings of a launch whose file holds `text`.
fn settings(weeks: &Weeks, text: &str) -> crate::settings::Store {
    let file = weeks.folder.root().with_file_name("settings.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, text).unwrap();
    crate::settings::Store::open(Some(file), false).0
}

/// What #993 wrote on any save, while on was the default.
const EARLIER_ON: &str = r#"{"version": 1, "suggestCalendarSeries": true}"#;

/// A history as #993 left it: one event linked, one declined, one still
/// collecting, a pair and a choice beside them, and a key and an entry this
/// build does not know.
fn kept_without_agreement(name: &str) -> (Weeks, Vec<Series>) {
    let weeks = Weeks::new(name);
    let (plan, other) = (event("evt-plan"), event("evt-standup"));
    weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    weeks.accept(&second).unwrap();
    weeks.save("Stand-up", 3, Some(&other));
    let no = weeks.save("Stand-up", 4, Some(&other));
    weeks.store.decline_calendar_series(&no).unwrap();
    weeks.save("Budget check", 5, Some(&event("evt-budget")));
    let mut index: Value = serde_json::from_str(&weeks.index()).unwrap();
    assert_eq!(index["calendarSeries"].as_array().unwrap().len(), 3);
    index["folders"] = json!(["Clients", "clients"]);
    index["fromALaterBuild"] = json!({ "kept": [1, 2] });
    fs::write(weeks.index_path(), index.to_string()).unwrap();
    let series = weeks.series();
    (weeks, series)
}

#[test]
fn a_launch_without_agreement_removes_the_fingerprints_once_and_nothing_else() {
    // An earlier on is no agreement, and it does not matter whether the
    // calendar could be loaded or its account is still connected.
    for (n, connected) in [None, Some(tags()), Some(vec![])].iter().enumerate() {
        let (weeks, series) = kept_without_agreement(&format!("calendar-unagreed-{n}"));
        let settings = settings(&weeks, EARLIER_ON);
        let mut expected: Value = serde_json::from_str(&weeks.index()).unwrap();
        expected.as_object_mut().unwrap().remove("calendarSeries");

        // Interrupted before the new file took its place: the old one is
        // whole, and the next launch removes them.
        let before = weeks.index();
        weeks.store.fail_next_index_commit_for_test();
        clean_at_launch(&weeks.store, &settings, connected.as_deref());
        assert_eq!(weeks.index(), before);
        let reopened = weeks.folder.store();
        clean_at_launch(&reopened, &settings, connected.as_deref());
        let index: Value = serde_json::from_str(&weeks.index()).unwrap();
        assert_eq!(index, expected);
        // Series already linked stay; the no is gone with its fingerprint.
        assert_eq!(weeks.series(), series);
        assert_eq!(reopened.list(None).meetings.len(), 5);

        // Once: with none left the file is not written again.
        let stamp = |weeks: &Weeks| {
            fs::metadata(weeks.index_path())
                .unwrap()
                .modified()
                .unwrap()
        };
        let written = stamp(&weeks);
        std::thread::sleep(std::time::Duration::from_millis(20));
        clean_at_launch(&reopened, &settings, connected.as_deref());
        assert_eq!(stamp(&weeks), written);
    }

    // A damaged record still holds a hash, though a read only leaves it out.
    let (weeks, _) = kept_without_agreement("calendar-unagreed-damaged");
    weeks.set_records(json!([{ "event": "a".repeat(32) }]));
    clean_at_launch(&weeks.store, &settings(&weeks, EARLIER_ON), None);
    assert!(!weeks.index().contains("calendarSeries"));

    // No history at all: none is made.
    let weeks = Weeks::new("calendar-unagreed-none");
    clean_at_launch(&weeks.store, &settings(&weeks, "{}"), None);
    assert!(!weeks.folder.root().exists());
}

#[test]
fn a_launch_without_agreement_leaves_a_list_it_cannot_read_as_it_is() {
    let (weeks, _) = kept_without_agreement("calendar-unagreed-unread");
    let unagreed = settings(&weeks, EARLIER_ON);
    let good: Value = serde_json::from_str(&weeks.index()).unwrap();
    let with = |key: &str, value: Value| {
        let mut index = good.clone();
        index[key] = value;
        index.to_string()
    };
    for text in [
        weeks.index()[..200].to_string(),
        "[]".into(),
        with("version", json!("1")),
        with("version", json!(99)),
        with("seriesVersion", json!(99)),
    ] {
        fs::write(weeks.index_path(), &text).unwrap();
        clean_at_launch(&weeks.folder.store(), &unagreed, Some(&tags()));
        assert_eq!(weeks.index(), text);
        // Nor can they be agreed to afterwards while they are still there.
        assert!(answer(&weeks.store, &unagreed, true).is_err());
        assert_eq!(unagreed.saved().calendar_series_agreed, None);
    }

    // Settings from a newer build: whether the person agreed is not known.
    fs::write(weeks.index_path(), good.to_string()).unwrap();
    let newer = settings(&weeks, r#"{"version": 2, "calendarSeriesAgreed": true}"#);
    clean_at_launch(&weeks.store, &newer, Some(&tags()));
    assert_eq!(weeks.index(), good.to_string());
}

/// Settings files that do not say whether the person agreed, because all of
/// one, or that answer in it, could not be read.
const ANSWER_UNREAD: [&str; 6] = [
    "",
    r#"{"version": 1, "calendarSeriesAgreed": tr"#,
    r#"{"calendarSeriesAgreed": true}"#,
    r#"{"version": 1, "calendarSeriesAgreed": "yes"}"#,
    r#"{"version": 1, "calendarSeriesAgreed": 1}"#,
    r#"{"version": 1, "calendarSeriesAgreed": [], "liveListOn": "no"}"#,
];

#[test]
fn a_launch_that_cannot_read_whether_the_person_agreed_keeps_every_answer() {
    for (n, text) in ANSWER_UNREAD.iter().enumerate() {
        let (weeks, series) = kept_without_agreement(&format!("calendar-answer-unread-{n}"));
        let before = weeks.index();
        for connected in [None, Some(tags()), Some(vec![])] {
            let unread = settings(&weeks, text);
            clean_at_launch(&weeks.folder.store(), &unread, connected.as_deref());
            assert_eq!(weeks.index(), before, "{text}");
            // Unknown is still off, so the calendar is not asked.
            assert!(!agreed(&unread), "{text}");
        }
        assert_eq!(weeks.series(), series);

        // The file can be read again, and says yes: nothing was lost.
        let yes = settings(&weeks, r#"{"version": 1, "calendarSeriesAgreed": true}"#);
        clean_at_launch(&weeks.folder.store(), &yes, Some(&tags()));
        assert_eq!(weeks.index(), before, "{text}");
    }
}

#[test]
fn another_setting_that_cannot_be_read_does_not_change_what_the_answer_does() {
    let with = |answer: &str| format!(r#"{{"version": 1, "liveListOn": "no"{answer}}}"#);
    let (weeks, _) = kept_without_agreement("calendar-other-unread");
    let before = weeks.index();
    let yes = settings(&weeks, &with(r#", "calendarSeriesAgreed": true"#));
    clean_at_launch(&weeks.store, &yes, Some(&tags()));
    assert_eq!(weeks.index(), before);
    clean_at_launch(&weeks.store, &yes, Some(&[]));
    assert!(weeks.records().is_null(), "a disconnected account's go");

    for (n, answer) in [
        "",
        r#", "calendarSeriesAgreed": null"#,
        r#", "calendarSeriesAgreed": false"#,
        r#", "suggestCalendarSeries": true"#,
    ]
    .iter()
    .enumerate()
    {
        let (weeks, _) = kept_without_agreement(&format!("calendar-other-unread-{n}"));
        clean_at_launch(&weeks.store, &settings(&weeks, &with(answer)), None);
        assert!(!weeks.index().contains("calendarSeries"), "{answer}");
    }
}

#[test]
fn records_kept_while_the_answer_was_unread_go_once_there_is_none_to_read() {
    for (n, text) in ANSWER_UNREAD.iter().enumerate() {
        let start = |step: &str| {
            let (weeks, series) = kept_without_agreement(&format!("calendar-{step}-{n}"));
            let unread = settings(&weeks, text);
            clean_at_launch(&weeks.store, &unread, Some(&tags()));
            assert!(weeks.index().contains("calendarSeries"));
            (weeks, series, unread)
        };
        let gone = |weeks: &Weeks, series: &[Series]| {
            assert!(!weeks.index().contains("calendarSeries"), "{text}");
            assert_eq!(weeks.series(), series, "linked series stay");
        };

        // Another choice replaces the file: it can be read, and holds no
        // answer, so the next launch does not keep them.
        let (weeks, series, unread) = start("unread-then-saved");
        unread.record(|settings| settings.time_check = !settings.time_check);
        let file = weeks.folder.root().with_file_name("settings.json");
        let next = crate::settings::Store::open(Some(file), false).0;
        clean_at_launch(&weeks.folder.store(), &next, Some(&tags()));
        gone(&weeks, &series);

        // Reset settings: no answer is unread any more.
        let (weeks, series, unread) = start("unread-then-reset");
        unread.reset().unwrap();
        clean_at_launch(&weeks.store, &unread, Some(&tags()));
        gone(&weeks, &series);

        // A yes covers what is read from now on, as it does without damage.
        let (weeks, series, unread) = start("unread-then-yes");
        answer(&weeks.store, &unread, true).unwrap();
        gone(&weeks, &series);
        weeks.save("Stand-up", 6, Some(&event("evt-standup")));
        let kept = weeks.index();
        clean_at_launch(&weeks.store, &unread, Some(&tags()));
        assert_eq!(weeks.index(), kept);
    }
}

#[test]
fn a_yes_covers_nothing_kept_before_it_and_is_remembered() {
    let (weeks, series) = kept_without_agreement("calendar-answer");
    // The launch could not remove them, so the yes does, or is refused.
    let choice = settings(&weeks, EARLIER_ON);
    weeks.store.fail_next_index_commit_for_test();
    assert!(answer(&weeks.store, &choice, true).is_err());
    assert_eq!(choice.saved().calendar_series_agreed, None);
    answer(&weeks.store, &choice, true).unwrap();
    assert!(!weeks.index().contains("calendarSeries"));
    assert_eq!(weeks.series(), series);

    // From then on it counts, across launches and a second yes.
    let plan = event("evt-standup");
    weeks.save("Stand-up", 6, Some(&plan));
    let second = weeks.save("Stand-up", 7, Some(&plan));
    answer(&weeks.store, &choice, true).unwrap();
    let file = fs::read_to_string(weeks.folder.root().with_file_name("settings.json")).unwrap();
    clean_at_launch(&weeks.store, &settings(&weeks, &file), Some(&tags()));
    // The event declined before the agreement can be asked about once more.
    assert!(weeks.offer(&second).is_some());

    // A no is an answer too, and the next launch leaves nothing.
    answer(&weeks.store, &choice, false).unwrap();
    assert_eq!(choice.saved().calendar_series_agreed, Some(false));
    clean_at_launch(&weeks.store, &choice, None);
    assert!(!weeks.index().contains("calendarSeries"));
}

#[test]
fn a_launch_that_cannot_load_the_calendar_keeps_every_answer() {
    let plan = event("evt-plan");
    let other = event("evt-other");
    let weeks = Weeks::new("calendar-launch-no-host");
    weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    weeks.store.decline_calendar_series(&second).unwrap();
    weeks.save("Supplier review", 3, Some(&other));
    let before = weeks.index();

    // `accounts.json` unreadable or from a newer build: which accounts are
    // connected is not known, so the no and the count both stay.
    let reopened = weeks.folder.store();
    let agreed = settings(&weeks, r#"{"version": 1, "calendarSeriesAgreed": true}"#);
    clean_at_launch(&reopened, &agreed, None);
    assert_eq!(weeks.index(), before);
    // Nothing is offered meanwhile: no account counts as connected.
    assert!(reopened
        .calendar_series_offer(&second, false, &[])
        .unwrap()
        .is_none());

    // The calendar loaded and the account is still connected: they stay.
    clean_at_launch(&reopened, &agreed, Some(&tags()));
    assert_eq!(weeks.index(), before);
    // The calendar loaded and the account is gone: they go.
    clean_at_launch(&reopened, &agreed, Some(&[]));
    assert!(!weeks.index().contains("calendarSeries"));
}

#[test]
fn an_account_connected_again_starts_from_nothing() {
    let plan = event("evt-plan");
    let elsewhere = event_in("google-acct-second", "evt-plan");
    let weeks = Weeks::new("calendar-reconnect");
    weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let kept = weeks.save("Supplier review", 3, None);
    let both = vec![tags()[0].clone(), elsewhere.account().to_owned()];
    record_saved(
        &weeks.store,
        &weeks.joined,
        Some(elsewhere.clone()),
        &both,
        &kept,
    );
    assert_eq!(weeks.records().as_array().unwrap().len(), 2);

    // The disconnect's write failed, so the records are still in the file.
    weeks.store.fail_next_index_commit_for_test();
    assert!(weeks
        .store
        .remove_calendar_series_account(plan.account())
        .is_err());
    let only_other = vec![elsewhere.account().to_owned()];
    assert!(weeks
        .store
        .calendar_series_offer(&second, false, &only_other)
        .unwrap()
        .is_none());

    // The same account is connected again before TalkQTE is quit. Its
    // records go before it can count for an offer; the other account's stay.
    account_connected(&weeks.store, &only_other, &both);
    let left = weeks.records();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(left[0]["account"], json!(elsewhere.account()));
    assert!(weeks
        .store
        .calendar_series_offer(&second, false, &both)
        .unwrap()
        .is_none());

    // A sign-in renewed for an account that stayed connected removes nothing.
    let before = weeks.index();
    account_connected(&weeks.store, &both, &both);
    assert_eq!(weeks.index(), before);
}

#[test]
fn a_linked_series_the_file_no_longer_holds_whole_removes_its_record() {
    let plan = event("evt-plan");
    let weeks = Weeks::new("calendar-series-dropped-on-read");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    weeks.accept(&second).unwrap();
    assert!(weeks.records()[0]["seriesId"].is_string());

    // As after an interrupted deletion of its meetings: the file still names
    // the series, with members the list of meetings no longer holds. The
    // read drops the series, and its record with it, not as a no.
    let mut index: Value = serde_json::from_str(&weeks.index()).unwrap();
    index["series"][0]["meetingIds"] = json!(["c".repeat(32), "d".repeat(32)]);
    fs::write(
        weeks.index_path(),
        serde_json::to_vec_pretty(&index).unwrap(),
    )
    .unwrap();
    let weeks = Weeks {
        store: weeks.folder.store(),
        joined: Joined::default(),
        folder: weeks.folder,
    };
    assert!(weeks.series().is_empty());
    // So two later occurrences can bring the question back once.
    let third = weeks.save("Thursday planning", 3, Some(&plan));
    assert_eq!(weeks.records()[0]["meetingIds"], json!([third]));
    let fourth = weeks.save("Thursday planning", 4, Some(&plan));
    assert_eq!(ids(&weeks.offer(&fourth).unwrap()), [&third, &fourth]);
    let _ = (first, second);
}

#[test]
fn a_press_names_the_series_the_offer_showed_or_is_refused() {
    let plan = event("evt-plan");
    let weeks = Weeks::new("calendar-press-other-series");
    let first = weeks.save("Thursday planning", 1, Some(&plan));
    let second = weeks.save("Thursday planning", 2, Some(&plan));
    let extra = weeks.save("Roadmap review", 3, None);
    let other = weeks.save("Supplier review", 4, None);
    let shown = weeks
        .store
        .create_series(
            "Planning sync",
            &[weeks.revision(&first), weeks.revision(&extra)],
        )
        .unwrap();
    let elsewhere = weeks
        .store
        .create_series(
            "Suppliers",
            &[weeks.revision(&extra), weeks.revision(&other)],
        )
        .unwrap();
    let offer = weeks.offer(&second).unwrap();
    assert_eq!(offer.series_id.as_deref(), Some(shown.id.as_str()));
    let before = weeks.index();

    // A press that names another series, or none, is not what was shown.
    for asked in [Some(elsewhere.id.as_str()), None] {
        assert_eq!(
            weeks
                .store
                .accept_calendar_series(&second, &offer.members, asked, &tags()),
            Err(Error::CalendarSeriesStale)
        );
    }
    assert_eq!(weeks.index(), before);
    assert_eq!(weeks.press(&second, &offer).unwrap().id, shown.id);
}
