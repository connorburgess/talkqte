//! What is written must be readable: the list, at its declared limits, and
//! the deletion record. All content is fictional.
use super::tests::{content, Folder};
use super::*;

fn hex(kind: usize, n: usize) -> String {
    format!("{kind:08x}{n:024x}")
}

/// `length` characters of four bytes each, the most a stored character takes:
/// a quote or backslash is escaped to two, and control characters are refused.
/// The first one tells names apart.
fn wide(n: usize, length: usize) -> String {
    let first = char::from_u32(0x20000 + n as u32).unwrap();
    std::iter::once(first)
        .chain(std::iter::repeat_n('\u{20000}', length - 1))
        .collect()
}

fn entry(id: String, recordings: usize) -> Summary {
    Summary {
        recording_ids: (0..recordings).map(|n| hex(2, n)).collect(),
        id,
        title: wide(0, MAX_TITLE_CHARS),
        revision: u64::MAX,
        started_at_ms: u64::MAX,
        duration_ms: u64::MAX,
        sources: Sources::Application,
        has_meeting_notes: false,
        has_notes: false,
        folder: Some(wide(0, MAX_FOLDER_CHARS)),
        archived: false,
        shared_with_ai_apps: false,
    }
}

/// A series at its limits, holding `pairs` pairs with the longest values.
fn paired_series(n: usize, pairs: usize) -> StoredSeries {
    let side = |member| {
        serde_json::json!({
            "meetingId": hex(1, member),
            "section": "openQuestions",
            "lineNumber": usize::MAX,
            "words": hex(4, member),
        })
    };
    let changes: Vec<_> = (0..pairs)
        .map(|pair| serde_json::json!({ "id": hex(5, n * pairs + pair), "sides": [side(0), side(1)] }))
        .collect();
    serde_json::from_value(serde_json::json!({
        "id": hex(3, n),
        "name": wide(n, MAX_SERIES_NAME_CHARS),
        "meetingIds": (0..MAX_SERIES_MEMBERS).map(|n| hex(1, n)).collect::<Vec<_>>(),
        "changes": changes,
    }))
    .unwrap()
}

#[test]
fn the_largest_list_the_limits_allow_can_be_read_back() {
    let folder = Folder::new("largest-list");
    let store = folder.store();
    let mut largest = IndexData {
        meetings: (0..MAX_MEETINGS)
            .map(|n| entry(hex(1, n), MAX_MEETINGS))
            .collect(),
        folders: (0..MAX_FOLDERS)
            .map(|n| wide(n, MAX_FOLDER_CHARS))
            .collect(),
        series: (0..MAX_SERIES)
            .map(|n| paired_series(n, MAX_SERIES_CHANGES / MAX_SERIES))
            .collect(),
        // Every repeating calendar event remembered, each still collecting
        // the most meetings: the largest a record gets.
        calendar_series: (0..MAX_CALENDAR_SERIES)
            .map(|n| {
                serde_json::from_value(serde_json::json!({
                    "event": hex(6, n),
                    "account": &hex(7, n)[..16],
                    "meetingIds": (0..MAX_CALENDAR_SERIES_MEETINGS)
                        .map(|member| hex(1, n + member))
                        .collect::<Vec<_>>(),
                }))
                .unwrap()
            })
            .collect(),
        // Every choice for the next call, with the longest values.
        next_call: (0..MAX_NEXT_CALL)
            .map(|n| {
                serde_json::from_value(serde_json::json!({
                    "kind": "question",
                    "seriesId": hex(3, n),
                    "meetingId": hex(1, n),
                    "notesRevision": u64::MAX,
                    "lineNumber": usize::MAX,
                }))
                .unwrap()
            })
            .collect(),
        needs_series_repair: false,
    };
    // Every name is one the app accepts, at its full length.
    assert!(valid_title(&largest.meetings[0].title).is_ok());
    assert!(valid_folder_name(&largest.folders[199]).is_ok());
    assert!(valid_series_name(&largest.series[199].links.name).is_ok());
    let pairs: usize = largest.series.iter().map(|s| s.changes.len()).sum();
    assert_eq!(pairs, MAX_SERIES_CHANGES);
    Store::write_index_data(&folder.root(), &largest).unwrap();
    let size = fs::metadata(folder.root().join(INDEX)).unwrap().len();
    let read = store.read_index_data(&folder.root());
    let read = read.unwrap_or_else(|_| panic!("written at {size} bytes, then unreadable"));
    assert!(read.meetings == largest.meetings);
    assert!(read.folders == largest.folders);
    assert!(read.series == largest.series && !read.needs_series_repair);
    assert_eq!(read.calendar_series.len(), MAX_CALENDAR_SERIES);
    assert!(read.calendar_series == largest.calendar_series);
    assert_eq!(read.next_call.len(), MAX_NEXT_CALL);
    assert!(read.next_call == largest.next_call);
    // What the fullest list of choices adds to the file, with the longest
    // values a choice can hold.
    largest.next_call.clear();
    Store::write_index_data(&folder.root(), &largest).unwrap();
    let added = size - fs::metadata(folder.root().join(INDEX)).unwrap().len();
    assert!(added <= 12 * 1024, "fifty choices add {added} bytes");
}

/// One saved meeting in a full list of more than 1 MiB, the earlier limit.
fn long_list(name: &str) -> (Folder, Store, Summary) {
    let folder = Folder::new(name);
    let store = folder.store();
    let kept = store
        .keep("Fictional orchard", content(1, "Prune in March."))
        .unwrap();
    let mut data = store.read_index_data(&folder.root()).ok().unwrap();
    data.meetings
        .extend((1..MAX_MEETINGS).map(|n| entry(hex(1, n), 1)));
    Store::write_index_data(&folder.root(), &data).unwrap();
    assert!(fs::metadata(folder.root().join(INDEX)).unwrap().len() > 1024 * 1024);
    (folder, store, kept)
}

#[test]
fn a_list_over_one_mebibyte_still_opens_changes_and_deletes() {
    let (folder, store, kept) = long_list("long-list");
    assert_eq!(store.list(None).meetings, vec![kept.clone()]);
    store.rename(&kept.id, "Fictional garden").unwrap();
    store.create_folder("Plans").unwrap();
    let store = folder.store();
    assert_eq!(
        store.open_meeting(&kept.id).unwrap().title,
        "Fictional garden"
    );
    assert_eq!(
        store.keep("One more", content(2, "Hi.")),
        Err(Error::Full),
        "says what to do about it"
    );
    store.delete(&kept.id).unwrap();
    assert!(folder.store().list(None).meetings.is_empty());
    folder
        .store()
        .keep("One more", content(2, "Hi."))
        .expect("there is room again");
}

/// About 1.1 MiB: what a few busy weeks of deletions can leave.
#[test]
fn a_long_deletion_record_never_blocks_a_deletion() {
    for all in [false, true] {
        let folder = Folder::new("long-record");
        let store = folder.store();
        let mut old = content(1, "Fictional pond.");
        old.recording_ids = vec![hex(4, 0)];
        let kept = store.keep("Fictional pond", old).unwrap();
        let ids: Vec<String> = (0..25_000).map(|n| hex(5, n)).collect();
        Deleted::remove(&folder.root(), &store.deletion_epoch, Some(&hex(6, 0)), ids).unwrap();
        if all {
            assert_eq!(store.delete_all(), Ok(1));
        } else {
            store.delete(&kept.id).unwrap();
        }
        let store = folder.store();
        assert!(store.list(None).meetings.is_empty(), "all: {all}");
        for id in [hex(4, 0), hex(5, 24_999)] {
            assert!(store.deleted_recording(&id), "all: {all}");
        }
        // The record can still be read, so later saves are not refused.
        store.keep("After it", content(2, "Hi.")).unwrap();
    }
}

/// While it lives, this thread writes no list of over `limit` bytes.
struct Limit;

impl Limit {
    fn new(limit: u64) -> Self {
        INDEX_LIMIT.set(limit);
        Self
    }
}

impl Drop for Limit {
    fn drop(&mut self) {
        INDEX_LIMIT.set(MAX_INDEX_BYTES);
    }
}

fn recorded(recording: usize, started_at_ms: u64, line: &str) -> Content {
    let mut content = content(started_at_ms, line);
    content.recording_ids = vec![hex(4, recording)];
    content
}

/// Three saved meetings, one in a folder and two in a series, and the list as
/// it is on disk.
fn saved_three(name: &str) -> (Folder, Store, Vec<Summary>, Vec<u8>) {
    let folder = Folder::new(name);
    let store = folder.store();
    let keep = |n: usize| {
        let content = recorded(n, n as u64 + 1, "Fictional hedge.");
        store.keep(&format!("Hedge {n}"), content).unwrap()
    };
    let mut kept: Vec<Summary> = (0..3).map(keep).collect();
    store.create_folder("Garden").unwrap();
    kept[0] = store.set_folder(&kept[0].id, Some("Garden")).unwrap();
    store.create_series("Hedges", &refs(&kept[..2])).unwrap();
    let list = fs::read(folder.root().join(INDEX)).unwrap();
    (folder, store, kept, list)
}

fn refs(meetings: &[Summary]) -> Vec<MeetingRef> {
    let of = |meeting: &Summary| MeetingRef {
        id: meeting.id.clone(),
        revision: meeting.revision,
    };
    meetings.iter().map(of).collect()
}

#[test]
fn a_refused_list_leaves_the_old_one_and_every_meeting_in_it() {
    let (folder, store, kept, list) = saved_three("refused-list");
    let text = store.open_meeting(&kept[0].id).unwrap();
    let limit = Limit::new(list.len() as u64);

    let new = recorded(9, 9, "Fictional new hedge.");
    let refused = store.keep("One more", new.clone());
    assert_eq!(refused, Err(Error::Write));
    let mut longer = text.content.clone();
    longer.recording_ids.push(hex(4, 8));
    let refused = store.update(&kept[0].id, longer.clone());
    assert_eq!(refused, Err(Error::Write));
    assert_eq!(store.create_folder("Shed"), Err(Error::Write));
    let long_name = "Garden, by the fictional pond";
    assert_eq!(store.rename_folder("Garden", long_name), Err(Error::Write));
    let two = refs(&store.list(None).meetings[1..]);
    assert_eq!(store.create_series("More", &two), Err(Error::Write));

    assert_eq!(fs::read(folder.root().join(INDEX)).unwrap(), list);
    let reopened = folder.store();
    let listing = reopened.list(None);
    assert_eq!((listing.meetings.len(), listing.unreadable), (3, 0));
    let after = reopened.open_meeting(&kept[0].id).unwrap();
    assert_eq!(after.content, text.content, "an error means unchanged");
    assert_eq!(after.folder.as_deref(), Some("Garden"));

    // The part of a resumed meeting that nothing else holds stays in its file.
    store
        .update_resumed(&kept[0].id, longer.clone(), false)
        .unwrap();
    assert_eq!(store.open_meeting(&kept[0].id).unwrap().content, longer);

    // Nothing of the refused save is in the way of the next try.
    drop(limit);
    store.keep("One more", new).unwrap();
    assert_eq!(folder.store().list(None).meetings.len(), 4);
}

#[test]
fn a_deletion_goes_ahead_when_the_shorter_list_is_still_too_large() {
    let (folder, store, kept, list) = saved_three("refused-delete");
    let limit = Limit::new(1);
    store.delete(&kept[0].id).unwrap();
    assert!(!folder.root().join(&kept[0].id).exists());
    // The next launch cannot shorten the list either.
    for store in [store, folder.store()] {
        assert_eq!(fs::read(folder.root().join(INDEX)).unwrap(), list);
        let listing = store.list(None);
        let listed: Vec<_> = listing.meetings.iter().map(|m| &m.id).collect();
        assert_eq!(listed, [&kept[2].id, &kept[1].id]);
        assert_eq!(listing.unreadable, 0);
        assert_eq!(store.open_meeting(&kept[0].id), Err(Error::Missing));
    }
    drop(limit);
    let store = folder.store();
    let list = fs::read_to_string(folder.root().join(INDEX)).unwrap();
    assert!(!list.contains(&kept[0].id), "caught up at a later launch");
    assert_eq!(store.list(None).meetings.len(), 2);
}

#[test]
fn an_interrupted_first_save_waits_while_its_list_is_refused() {
    let (folder, store, _, list) = saved_three("refused-first-save");
    store.interrupt_linked_for_test("after the first save's file");
    let save = || store.keep("One more", recorded(9, 9, "Fictional new hedge."));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(save)).is_err());
    let limit = Limit::new(list.len() as u64);
    let launched = folder.store();
    launched.finish_first_saves(&folder.root());
    assert_eq!(fs::read(folder.root().join(INDEX)).unwrap(), list);
    let listing = launched.list(None);
    assert_eq!((listing.meetings.len(), listing.unreadable), (3, 1));
    drop(limit);
    let launched = folder.store();
    launched.finish_first_saves(&folder.root());
    let listing = launched.list(None);
    assert_eq!((listing.meetings.len(), listing.unreadable), (4, 0));
}
