//! The reader against a made-up desk: its windows, pages, pictures and
//! recognition are fictional, and nothing on this Mac is looked at.
use super::*;
use crate::{
    call_prompt::{Frontmost, Signals},
    screen_reader_commands::Grant,
    screen_text::settle::{COLUMNS, ROWS},
    settings::Store,
    AppState, Runtime,
};
use std::{
    sync::{atomic::AtomicUsize, mpsc},
    time::Instant,
};

const CHROME: &str = "com.google.Chrome";
const ZOOM: &str = "us.zoom.xos";
const TEAMS: &str = "com.microsoft.teams2";
const CALL: &str = "Meet - abc-defg-hij";
const PRIVATE: &str = "Fictional salary review";
const OWN: i32 = 4_242;

fn window(id: u32, owner: &str, title: &str) -> Window {
    Window {
        id,
        pid: 100,
        owner: owner.into(),
        title: (!title.is_empty()).then(|| title.into()),
        on_screen: true,
        ordinary: true,
        size: (1_280, 800),
    }
}

fn call(apps: &[&str]) -> Vec<String> {
    apps.iter().map(|app| app.to_string()).collect()
}

/// The ID of the window that is read.
fn chosen(windows: &[Window], apps: &[&str]) -> Option<u32> {
    match window::choose(windows, &call(apps), OWN) {
        Choice::One(window) => Some(window.id),
        _ => None,
    }
}

// ---- which window ----

#[test]
fn a_browser_window_is_read_only_while_its_title_names_the_call() {
    for title in [
        "Meet - abc-defg-hij",
        "Meet \u{2013} abc-defg-hij",
        "Meet - abc-defg-hij - Google Chrome",
        "Meet - abc-defg-hij - Camera recording - Google Chrome",
        "Meet - Harbour Street weekly",
        "Meet \u{2013} Harbour Street weekly \u{2013} Google Chrome \u{2013} Work",
    ] {
        assert_eq!(
            chosen(&[window(1, CHROME, title)], &[CHROME]),
            Some(1),
            "{title}"
        );
    }
    for title in [
        "",
        "Google Meet",
        "Meet",
        "Meet - Google Chrome",
        "Meet - Google Search",
        "Meet - notes - Google Docs",
        "Meet the team",
        "Meet - our team | Fictional Ltd",
        "Inbox (3) - Meet - abc-defg-hij",
        PRIVATE,
    ] {
        assert_eq!(
            chosen(&[window(1, CHROME, title)], &[CHROME]),
            None,
            "{title}"
        );
    }
    // The same title in a browser that has no part in this call.
    assert_eq!(chosen(&[window(1, CHROME, CALL)], &[ZOOM]), None);
}

#[test]
fn zoom_is_known_by_the_name_of_its_meeting_window() {
    let zoom = [
        window(1, ZOOM, "Zoom Workplace"),
        window(2, ZOOM, "Zoom Meeting"),
        window(3, ZOOM, "Chat"),
    ];
    assert_eq!(chosen(&zoom, &[ZOOM]), Some(2));
    assert_eq!(chosen(&zoom[..1], &[ZOOM]), None);
    assert_eq!(chosen(&[window(1, ZOOM, "Zoom Meetings")], &[ZOOM]), None);
    assert_eq!(
        chosen(&[window(1, ZOOM, "Zoom Meeting 40-Minutes")], &[ZOOM]),
        Some(1)
    );
}

/// As Zoom 7.2.5 (90525) names its meeting and webinar windows.
const ZOOM_TITLES: [(&str, &str, &str); 17] = [
    ("de", "Zoom Meeting", "Zoom-Webinar"),
    ("en", "Zoom Meeting", "Zoom Webinar"),
    ("es", "Reunión de Zoom", "Seminario web de Zoom"),
    ("fr", "Réunion Zoom", "Webinaire Zoom"),
    ("id", "Zoom Meeting", "Zoom Webinar"),
    ("it", "Riunione Zoom", "Webinar Zoom"),
    ("ja", "Zoom ミーティング", "Zoom ウェビナー"),
    ("ko-KR", "Zoom 회의", "Zoom 웨비나"),
    ("nl", "Zoom-vergadering", "Zoom Webinar"),
    ("pl", "Spotkanie Zoom", "Webinar w Zoomie"),
    ("pt-PT", "Reunião Zoom", "Webinar Zoom"),
    ("ru", "Конференция Zoom", "Вебинар Zoom"),
    ("sv", "Zoom-möte", "Zoom Webinar"),
    ("tr", "Zoom Toplantısı", "Zoom Web Semineri"),
    (
        "vi",
        "Cu\u{f4}\u{323}c ho\u{323}p Zoom",
        "Hội thảo trực tuyến Zoom",
    ),
    ("zh-Hans", "Zoom会议", "Zoom网络研讨会"),
    ("zh-Hant", "Zoom會議", "Zoom網路研討會"),
];

#[test]
fn zooms_meeting_window_is_known_in_each_language_zoom_has() {
    for (language, meeting, webinar) in ZOOM_TITLES {
        for title in [meeting, webinar] {
            let read = |title: &str| chosen(&[window(1, ZOOM, title)], &[ZOOM]);
            assert_eq!(read(title), Some(1), "{language}: {title}");
            // With anything more it can be another window: a chat, a list, a
            // meeting named after its host.
            for near in [
                format!("{title} - Chat"),
                format!("{title}: Chat"),
                format!("{title} | Zoom Workplace"),
                format!("{title} Ana"),
                format!("{title}s"),
                format!("Chat - {title}"),
                format!("Ana {title}"),
                format!("{title} (2)"),
            ] {
                assert_eq!(read(&near), None, "{language}: {near}");
            }
        }
    }
    // The same letters as one character each.
    let composed = [window(1, ZOOM, "Cu\u{1ed9}c h\u{1ecd}p Zoom")];
    assert_eq!(chosen(&composed, &[ZOOM]), Some(1));
}

#[test]
fn zooms_other_windows_are_not_the_meeting_in_any_language() {
    for title in [
        "Zoom",
        "Meetings",
        "Zoom Meetings",
        "Zoom Meeting 40-Minutes - Chat",
        "Zoom Meeting -Minutes",
        "Not a Zoom Meeting",
        "Zoom Meeting in Harbour Street",
        "Zoom Meeting di Harbour Street",
        "Reunión de Zoom de Ana Ruiz",
        "Reuniones de Zoom",
        "Réunion Zoom de Ana Ruiz",
        "Réunions Zoom",
        "Riunione Zoom di Ana Ruiz",
        "Zoom ミーティング中",
        "Zoom 회의 참가 중",
        "Zoom 회의 아님",
        "Zoom-vergadering van Ana Ruiz",
        "Spotkanie Zoom Ana Ruiz",
        "Reunião Zoom de Ana Ruiz",
        "Конференция Zoom Ana Ruiz",
        "Cu\u{1ed9}c h\u{1ecd}p Zoom Cloud",
        "Zoom会议设置",
    ] {
        assert_eq!(chosen(&[window(1, ZOOM, title)], &[ZOOM]), None, "{title}");
    }
}

#[test]
fn no_window_of_another_app_is_read_whatever_its_title() {
    for owner in [
        TEAMS,
        "com.microsoft.teams",
        "com.cisco.webexmeetingsapp",
        "app.tuple.app",
        "co.around.Around",
        "com.tinyspeck.slackmacgap",
        "company.thebrowser.Browser",
        "app.zen-browser.zen",
        "company.thebrowser.dia",
        "com.vivaldi.Vivaldi",
        "com.operasoftware.Opera",
    ] {
        for title in [
            "Harbour Street weekly | Microsoft Teams",
            "Ben Ortiz | Microsoft Teams",
            "Zoom Meeting",
            CALL,
        ] {
            assert_eq!(
                chosen(&[window(1, owner, title)], &[owner]),
                None,
                "{owner}"
            );
        }
    }
}

#[test]
fn two_windows_that_could_be_the_meeting_leave_both_unread() {
    let two = [
        window(1, CHROME, CALL),
        window(2, CHROME, "Meet - Harbour Street weekly"),
    ];
    assert_eq!(window::choose(&two, &call(&[CHROME]), OWN), Choice::Several);
    let apps = [window(1, CHROME, CALL), window(2, ZOOM, "Zoom Meeting")];
    let both = call(&[CHROME, ZOOM]);
    assert_eq!(window::choose(&apps, &both, OWN), Choice::Several);
}

#[test]
fn a_window_without_a_readable_title_is_not_read() {
    assert_eq!(chosen(&[window(1, CHROME, "")], &[CHROME]), None);
    assert_eq!(chosen(&[window(1, ZOOM, "")], &[ZOOM]), None);
}

#[test]
fn a_minimised_call_leaves_another_window_of_that_name_uncertain() {
    let mut hidden = window(1, ZOOM, "Zoom Meeting");
    hidden.on_screen = false;
    let two = [hidden, window(2, ZOOM, "Zoom Webinar")];
    assert_eq!(window::choose(&two, &call(&[ZOOM]), OWN), Choice::Several);
}

#[test]
fn never_talkqtes_own_window_a_hidden_a_small_or_a_special_one_or_a_chat_app() {
    let good = window(1, CHROME, CALL);
    let with = |change: fn(&mut Window)| {
        let mut window = good.clone();
        change(&mut window);
        chosen(
            &[window],
            &[CHROME, "com.talkqte.desktop", "com.tinyspeck.slackmacgap"],
        )
    };
    assert_eq!(with(|_| {}), Some(1));
    assert_eq!(with(|w| w.pid = OWN), None);
    assert_eq!(with(|w| w.owner = "com.talkqte.desktop".into()), None);
    assert_eq!(with(|w| w.owner = "com.tinyspeck.slackmacgap".into()), None);
    assert_eq!(with(|w| w.owner = String::new()), None);
    assert_eq!(with(|w| w.on_screen = false), None);
    assert_eq!(with(|w| w.ordinary = false), None);
    assert_eq!(with(|w| w.size = (320, 180)), None);
}

#[test]
fn the_calls_apps_are_those_that_held_the_microphone_in_this_session() {
    let app = |bundle: &str| Frontmost {
        bundle_id: bundle.into(),
        name: "Fictional".into(),
    };
    let mut watcher = crate::call_prompt::Watcher::default();
    let mut see = |session, holding: &[&str], front: &str| {
        let signals = Signals {
            microphone_in_use: true,
            active_mic_apps: holding.iter().map(|bundle| app(bundle)).collect(),
            frontmost: Some(app(front)),
            ..Signals::default()
        };
        watcher.observe_session(&signals, Some(session), true, false, Instant::now());
        watcher.live_call()
    };
    // The browser's helper stands for the browser; the app in front doesn't.
    let seen = see(1, &["com.google.Chrome.helper"], TEAMS);
    assert_eq!(seen, [CHROME]);
    // Nobody is named: the app in front, if it is one that is read.
    assert_eq!(see(1, &[], TEAMS), [CHROME]);
    let seen = see(1, &["com.fictional.recorder"], "com.apple.Safari");
    assert_eq!(seen, [CHROME, "com.apple.Safari"]);
    assert_eq!(see(2, &[ZOOM], ZOOM), [ZOOM], "a new session");
    // A call in an app that is not read, with a browser in front.
    assert!(see(3, &[TEAMS], CHROME).is_empty());
}

// ---- the desk ----

/// One look calls these in this order: windows, sample, windows, and for a
/// screen that has settled windows, picture, windows, coarse, recognise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Windows,
    Sample,
    Picture,
    Recognise,
}

type Change = Box<dyn FnOnce(&mut Scene) + Send>;

struct Scene {
    access: bool,
    windows: Vec<Window>,
    /// What the window shows: its number makes the sample and the text.
    page: u8,
    /// What its bar shows.
    address: &'static str,
    failing: Option<At>,
    /// Changes to make at the nth time from now that something is called.
    plan: Vec<(At, usize, bool, Change)>,
    log: Vec<At>,
}

/// What a test holds up until it lets go.
type Gate = Mutex<Option<(At, mpsc::Receiver<()>)>>;

pub(crate) struct Desk {
    scene: Mutex<Scene>,
    gate: Gate,
    /// Pictures that exist now.
    pictures: Arc<AtomicUsize>,
}

pub(crate) struct Paper(u8, Arc<AtomicUsize>);

impl Drop for Paper {
    fn drop(&mut self) {
        self.1.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Desk {
    pub(crate) fn meeting() -> Arc<Self> {
        Arc::new(Self {
            scene: Mutex::new(Scene {
                access: true,
                windows: vec![window(1, CHROME, CALL)],
                page: 1,
                address: "meet.google.com/abc-defg-hij",
                failing: None,
                plan: Vec::new(),
                log: Vec::new(),
            }),
            gate: Mutex::new(None),
            pictures: Arc::default(),
        })
    }

    fn change<T>(&self, change: impl FnOnce(&mut Scene) -> T) -> T {
        change(&mut self.scene.lock().unwrap())
    }

    /// Just before the `nth` next call of `at`.
    fn before(&self, at: At, nth: usize, change: impl FnOnce(&mut Scene) + Send + 'static) {
        self.change(|scene| scene.plan.push((at, nth, true, Box::new(change))));
    }

    /// Right after it.
    fn after(&self, at: At, nth: usize, change: impl FnOnce(&mut Scene) + Send + 'static) {
        self.change(|scene| scene.plan.push((at, nth, false, Box::new(change))));
    }

    /// The next call of `at` hangs until the sender is used or dropped.
    fn hang(&self, at: At) -> mpsc::Sender<()> {
        let (go, wait) = mpsc::channel();
        *self.gate.lock().unwrap() = Some((at, wait));
        go
    }

    /// As `hang`, in the recognition, for tests elsewhere.
    pub(crate) fn hang_recognition(&self) -> mpsc::Sender<()> {
        self.hang(At::Recognise)
    }

    fn count(&self, at: At) -> usize {
        self.change(|scene| scene.log.iter().filter(|seen| **seen == at).count())
    }

    pub(crate) fn recognising(&self) -> bool {
        self.count(At::Recognise) > 0
    }

    pub(crate) fn pictures(&self) -> usize {
        self.pictures.load(Ordering::SeqCst)
    }

    fn call<T>(&self, at: At, answer: impl FnOnce(&Scene) -> T) -> Result<T, Fault> {
        let due = |scene: &mut Scene, before: bool| {
            let mut later = Vec::new();
            for (when, nth, early, change) in std::mem::take(&mut scene.plan) {
                match (when == at && early == before, nth) {
                    (true, 1) => change(scene),
                    (true, nth) => later.push((when, nth - 1, early, change)),
                    (false, nth) => later.push((when, nth, early, change)),
                }
            }
            scene.plan.extend(later);
        };
        let answer = self.change(|scene| {
            scene.log.push(at);
            due(scene, true);
            let failing = scene.failing == Some(at);
            let answer = (!failing).then(|| answer(scene)).ok_or(Fault::Failed);
            due(scene, false);
            answer
        });
        let gate = self.gate.lock().unwrap().take_if(|(gate, _)| *gate == at);
        if let Some((_, wait)) = gate {
            let _ = wait.recv();
        }
        answer
    }
}

fn sample(page: u8) -> Sample {
    Sample([page.wrapping_mul(60); COLUMNS * ROWS])
}

fn text(page: u8) -> String {
    let private = if page == 9 { PRIVATE } else { "slide" };
    format!("Page {page} {private}: the fictional café reopens on the fourteenth of March at noon")
}

impl Screen for Arc<Desk> {
    type Picture = Paper;

    fn access(&self) -> bool {
        self.change(|scene| scene.access)
    }
    fn windows(&self) -> Result<Vec<Window>, Fault> {
        self.call(At::Windows, |scene| scene.windows.clone())
    }
    fn sample(&self, _: &Window) -> Result<Sample, Fault> {
        self.call(At::Sample, |scene| sample(scene.page))
    }
    fn picture(&self, _: &Window) -> Result<Paper, Fault> {
        self.pictures.fetch_add(1, Ordering::SeqCst);
        let pictures = self.pictures.clone();
        self.call(At::Picture, |scene| scene.page)
            .map(|page| Paper(page, pictures.clone()))
            .inspect_err(|_| {
                self.pictures.fetch_sub(1, Ordering::SeqCst);
            })
    }
    fn coarse(&self, picture: &Paper) -> Result<Sample, Fault> {
        Ok(sample(picture.0))
    }
    fn recognise(&self, picture: Paper) -> Result<Vec<Piece>, Fault> {
        self.call(At::Recognise, |scene| {
            let at = |text: &str, x, y| Piece {
                text: text.into(),
                x,
                y,
                w: 0.3,
                h: 0.02,
            };
            vec![
                at(PRIVATE, 0.1, 0.015),
                at(scene.address, 0.12, 0.067),
                at("Fictional bank account and clinic results", 0.1, 0.115),
                at(&text(picture.0), 0.1, 0.3),
            ]
        })
    }
}

// ---- one look at a time ----

struct Looking {
    desk: Arc<Desk>,
    reader: Reader,
    shared: Shared,
    handover: Handover,
    readings: Receiver<Reading>,
}

impl Looking {
    fn new() -> Self {
        let (handover, readings) = Handover::new();
        let shared = Shared::new();
        shared.values().call = call(&[CHROME]);
        Self {
            desk: Desk::meeting(),
            reader: Reader::default(),
            shared,
            handover,
            readings,
        }
    }

    fn look(&mut self) -> Option<ScreenReading> {
        self.shared
            .at_ms
            .fetch_add(SAMPLE_EVERY_MS, Ordering::SeqCst);
        let end = self
            .reader
            .look(&self.desk, &self.shared, "7", &self.handover);
        assert_eq!(self.desk.pictures(), 0, "no picture outlives its look");
        end
    }

    fn state(&self) -> ScreenReading {
        self.shared.values().state
    }

    fn read(&self) -> Vec<String> {
        let texts = self.readings.try_iter().map(|r| r.pieces[0].text.clone());
        texts.collect()
    }
}

#[test]
fn a_settled_page_is_read_once_and_the_next_one_after_it() {
    let mut l = Looking::new();
    assert_eq!(l.look(), None);
    assert_eq!((l.state(), l.read().len()), (ScreenReading::Reading, 0));
    l.look();
    let reading = l.readings.try_recv().unwrap();
    assert_eq!((reading.session.as_str(), reading.at_ms), ("7", 10_000));
    assert_eq!(reading.pieces[0].text, text(1));
    l.shared.values().outcome = Some((10_000, Outcome::Kept));
    for _ in 0..5 {
        l.look();
    }
    assert!(l.read().is_empty(), "already kept");
    l.desk.change(|scene| scene.page = 2);
    l.look();
    l.look();
    assert_eq!(l.read(), [text(2)]);
}

#[test]
fn an_answer_that_comes_after_the_next_look_still_counts() {
    let mut l = Looking::new();
    l.look();
    l.look();
    assert_eq!(l.read(), [text(1)]);
    l.shared.values().outcome = Some((10_000, Outcome::Kept));
    // Late enough for the next page to be kept.
    l.shared.at_ms.fetch_add(60_000, Ordering::SeqCst);
    l.desk.change(|scene| scene.page = 2);
    l.look();
    l.look();
    let reading = l.readings.try_recv().unwrap();
    assert_eq!(reading.pieces[0].text, text(2));
    // The app is slow: the reader looks again before it hears.
    l.look();
    assert!(l.read().is_empty(), "not read twice for want of an answer");
    l.shared.values().outcome = Some((reading.at_ms, Outcome::Kept));
    l.shared.at_ms.fetch_add(60_000, Ordering::SeqCst);
    l.desk.change(|scene| scene.page = 1);
    l.look();
    l.look();
    assert_eq!(l.read(), [text(1)], "the page before it is new again");
}

/// The private tab: another title, another page, the same window.
fn switch(scene: &mut Scene) {
    scene.windows[0].title = Some(PRIVATE.into());
    scene.page = 9;
}

fn switch_back(scene: &mut Scene) {
    scene.windows[0].title = Some(CALL.into());
    scene.page = 1;
}

#[test]
fn a_tab_switched_around_a_sample_is_never_compared_or_read() {
    for (at, nth) in [(At::Sample, 1), (At::Windows, 2)] {
        let mut l = Looking::new();
        l.desk.before(at, nth, switch);
        l.look();
        assert_eq!(l.state(), ScreenReading::Looking, "{at:?}");
        for _ in 0..3 {
            l.look();
        }
        assert_eq!(
            l.desk.count(At::Sample),
            1,
            "none while the title is another"
        );
        l.desk.change(switch_back);
        l.look();
        assert_eq!(l.desk.count(At::Picture), 0, "the first sample again");
        l.look();
        assert_eq!(l.read(), [text(1)]);
    }
}

#[test]
fn a_page_seen_before_and_after_another_tab_has_not_settled() {
    let mut l = Looking::new();
    l.look();
    l.desk.change(switch);
    l.look();
    l.desk.change(switch_back);
    l.look();
    assert_eq!(l.desk.count(At::Picture), 0);
    l.look();
    assert_eq!(l.read(), [text(1)]);
}

#[test]
fn a_tab_switched_before_the_picture_is_not_photographed() {
    let mut l = Looking::new();
    l.look();
    // The second look lists twice for its sample; the third is the picture's.
    l.desk.before(At::Windows, 3, switch);
    l.look();
    assert_eq!(l.desk.count(At::Picture), 0);
    assert!(l.read().is_empty());
}

#[test]
fn a_tab_switched_during_or_right_after_the_picture_leaves_it_unread() {
    for early in [true, false] {
        let mut l = Looking::new();
        l.look();
        if early {
            l.desk.before(At::Picture, 1, switch);
        } else {
            l.desk.after(At::Picture, 1, switch);
        }
        l.look();
        assert_eq!(l.desk.count(At::Picture), 1);
        assert_eq!(l.desk.count(At::Recognise), 0, "dropped unread");
        assert_eq!(l.state(), ScreenReading::Looking);
        assert!(l.read().is_empty());
    }
}

#[test]
fn a_tab_shown_only_between_the_two_lists_is_not_read_either() {
    let mut l = Looking::new();
    l.look();
    l.desk.before(At::Picture, 1, switch);
    l.desk.after(At::Picture, 1, switch_back);
    l.look();
    // Both lists said that this was the call. The picture says otherwise.
    assert_eq!(l.desk.count(At::Picture), 1);
    assert_eq!(l.desk.count(At::Recognise), 0);
    l.look();
    assert_eq!(l.read(), [text(1)], "the call itself is read next");
}

#[test]
fn another_window_or_owner_under_the_same_title_is_a_change_too() {
    let changes: [fn(&mut Scene); 3] = [
        |scene| scene.windows[0].id = 2,
        |scene| scene.windows[0].pid = 101,
        |scene| scene.windows.push(window(2, CHROME, CALL)),
    ];
    for change in changes {
        let mut l = Looking::new();
        l.look();
        l.desk.after(At::Picture, 1, change);
        l.look();
        assert_eq!(l.desk.count(At::Recognise), 0);
        assert!(l.read().is_empty());
    }
}

#[test]
fn two_windows_with_the_same_page_never_settle_together() {
    let mut l = Looking::new();
    l.look();
    l.desk.change(|scene| scene.windows[0].id = 2);
    l.look();
    assert_eq!(l.desk.count(At::Picture), 0, "the first sample of this one");
    l.look();
    assert_eq!(l.read(), [text(1)]);
}

#[test]
fn a_title_that_can_no_longer_be_read_leaves_the_picture_unread() {
    let mut l = Looking::new();
    l.look();
    l.desk
        .after(At::Picture, 1, |scene| scene.windows[0].title = None);
    l.look();
    assert_eq!(l.desk.count(At::Recognise), 0);
    assert_eq!(l.state(), ScreenReading::Looking);
}

#[test]
fn two_candidates_are_said_and_neither_is_photographed() {
    let mut l = Looking::new();
    l.desk
        .change(|scene| scene.windows.push(window(2, CHROME, CALL)));
    l.look();
    l.look();
    assert_eq!(l.state(), ScreenReading::Unsure);
    assert_eq!(l.desk.count(At::Sample), 0);
    l.desk.change(|scene| scene.windows.truncate(1));
    l.look();
    assert_eq!(l.state(), ScreenReading::Reading);
}

#[test]
fn access_withdrawn_ends_reading_and_drops_what_was_just_taken() {
    let mut l = Looking::new();
    l.look();
    l.desk.after(At::Picture, 1, |scene| scene.access = false);
    assert_eq!(l.look(), Some(ScreenReading::NoAccess));
    assert_eq!(l.desk.count(At::Recognise), 0);
    let listed = l.desk.count(At::Windows);
    assert_eq!(l.look(), Some(ScreenReading::NoAccess));
    assert_eq!(
        l.desk.count(At::Windows),
        listed,
        "macOS is not asked again"
    );
}

#[test]
fn repeated_failure_ends_reading_and_a_passing_one_does_not() {
    for at in [At::Windows, At::Sample, At::Picture, At::Recognise] {
        let mut l = Looking::new();
        let fail = |l: &Looking, at| l.desk.change(|scene| scene.failing = at);
        fail(&l, Some(at));
        let mut ends: Vec<_> = (0..2).map(|_| l.look()).collect();
        fail(&l, None);
        ends.push(l.look());
        assert_eq!(ends, [None; 3], "{at:?}");
        if let Ok(reading) = l.readings.try_recv() {
            l.shared.values().outcome = Some((reading.at_ms, Outcome::Kept));
        }
        // A new page, so that the full picture is wanted again.
        l.desk.change(|scene| scene.page = 2);
        l.shared.at_ms.fetch_add(60_000, Ordering::SeqCst);
        fail(&l, Some(at));
        let end = (0..5).find_map(|_| l.look());
        assert_eq!(end, Some(ScreenReading::Failed), "{at:?}");
    }
}

#[test]
fn a_window_that_closes_under_the_picture_is_no_failure() {
    let mut l = Looking::new();
    for _ in 0..5 {
        l.desk.change(|scene| {
            scene.windows = vec![window(1, CHROME, CALL)];
            scene.failing = Some(At::Sample);
        });
        l.desk.after(At::Sample, 1, |scene| scene.windows.clear());
        assert_eq!(l.look(), None);
        assert_eq!(l.state(), ScreenReading::Looking);
    }
}

#[test]
fn a_full_queue_drops_the_reading_and_the_page_is_read_again() {
    let mut l = Looking::new();
    let reading = || Reading {
        session: "7".into(),
        at_ms: 0,
        pieces: Vec::new(),
    };
    assert!(l.handover.offer(reading()) && l.handover.offer(reading()));
    l.look();
    l.look();
    assert_eq!(l.desk.count(At::Recognise), 1);
    let waiting: Vec<_> = l.readings.try_iter().collect();
    assert!(waiting.iter().all(|r| r.pieces.is_empty()), "dropped");
    l.look();
    assert_eq!(l.read(), [text(1)]);
}

#[test]
fn no_state_or_error_or_debug_text_can_carry_a_title() {
    let seen = window(3, CHROME, PRIVATE);
    let said = format!(
        "{seen:?} {:?} {:?}",
        Choice::One(seen.clone()),
        [Fault::Stopped, Fault::NoAccess, Fault::Failed]
    );
    assert!(!said.contains("salary") && !said.contains(CHROME), "{said}");
}

#[test]
fn only_the_page_leaves_the_reader() {
    let mut l = Looking::new();
    l.look();
    l.look();
    let reading = l.readings.try_recv().unwrap();
    let texts: Vec<_> = reading.pieces.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, [text(1)]);
}

#[test]
fn a_page_that_is_not_meets_keeps_nothing_and_is_no_failure() {
    let mut l = Looking::new();
    l.desk.change(|scene| scene.address = "example.test/notes");
    for _ in 0..10 {
        assert_eq!(l.look(), None);
    }
    assert_eq!(l.state(), ScreenReading::Reading);
    assert_eq!(l.desk.count(At::Recognise), 1, "once, until it changes");
    assert!(l.read().is_empty());
    l.desk.change(|scene| {
        scene.address = "meet.google.com/abc-defg-hij";
        scene.page = 2;
    });
    l.look();
    l.look();
    assert_eq!(l.read(), [text(2)]);
}

#[test]
fn windows_are_not_listed_until_an_app_that_is_read_is_in_the_call() {
    let mut l = Looking::new();
    l.shared.values().call.clear();
    for _ in 0..3 {
        assert_eq!(l.look(), None);
    }
    assert_eq!(l.desk.count(At::Windows), 0);
    assert_eq!(l.state(), ScreenReading::Looking);
    l.shared.values().call = call(&[CHROME]);
    l.look();
    assert_eq!(l.state(), ScreenReading::Reading);
}

// ---- with the app ----

pub(crate) struct Mac {
    pub supported: bool,
    pub granted: Arc<AtomicBool>,
    pub requests: Arc<AtomicUsize>,
    /// How often System Settings was opened, and whether that works.
    pub opened: Arc<AtomicUsize>,
    pub opens: bool,
    /// Happens while macOS is asked whether access is granted.
    pub meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Mac {
    pub(crate) fn new(granted: bool) -> Self {
        Self {
            supported: true,
            granted: Arc::new(AtomicBool::new(granted)),
            requests: Arc::default(),
            opened: Arc::default(),
            opens: true,
            meanwhile: Mutex::new(None),
        }
    }
}

impl Grant for Mac {
    fn supported(&self) -> bool {
        self.supported
    }
    fn granted(&self) -> bool {
        let meanwhile = self.meanwhile.lock().unwrap().take();
        if let Some(meanwhile) = meanwhile {
            meanwhile();
        }
        self.granted.load(Ordering::SeqCst)
    }
    fn request(&self) {
        self.requests.fetch_add(1, Ordering::SeqCst);
    }
    fn open_settings(&self) -> bool {
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.opens
    }
}

pub(crate) const QUICK: Duration = Duration::from_millis(2);

/// The browser holds the microphone, as the app's watcher sees it.
pub(crate) fn in_a_call(runtime: &mut Runtime) {
    let session = runtime.engine.session();
    let signals = Signals {
        microphone_in_use: true,
        active_mic_apps: vec![Frontmost {
            bundle_id: CHROME.into(),
            name: "Google Chrome".into(),
        }],
        ..Signals::default()
    };
    runtime
        .call_prompt
        .observe_session(&signals, Some(session), true, false, Instant::now());
}

struct App {
    state: AppState,
    access: ScreenAccess,
    store: Store,
    desk: Arc<Desk>,
}

impl App {
    fn new(on: Option<bool>, granted: bool) -> Self {
        let (store, _) = Store::open(None, false);
        store.record(|settings| settings.screen_reading = on);
        Self {
            state: AppState(Mutex::new(Runtime::default())),
            access: ScreenAccess(Box::new(Mac::new(granted))),
            store,
            desk: Desk::meeting(),
        }
    }

    /// A live session through the app's own start, and its reader.
    fn start(&self) -> u64 {
        let session = {
            let mut runtime = self.state.0.lock().unwrap();
            let ticket = runtime.begin_live_start().unwrap();
            let session = runtime.install_live_start(&ticket).unwrap();
            in_a_call(&mut runtime);
            session
        };
        let desk = self.desk.clone();
        start_in(
            &self.state,
            &self.access,
            &self.store,
            session,
            QUICK,
            move |_| desk,
        );
        session
    }

    /// The app's tick, `ms` later on the session's clock.
    fn tick(&self, ms: u64) -> bool {
        let mut runtime = self.state.0.lock().unwrap();
        runtime.engine.advance(ms);
        runtime.tend_screen_reader()
    }

    /// Ticks until `done`. The clock runs far faster than the looks do.
    fn until(&self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let started = Instant::now();
        while !done(self) {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            self.tick(500);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn state(&self) -> Option<ScreenReading> {
        self.state.0.lock().unwrap().engine.state.screen_reading
    }

    fn kept(&self) -> Vec<String> {
        let runtime = self.state.0.lock().unwrap();
        let screens = runtime.engine.session_screens().screens;
        screens.into_iter().map(|screen| screen.text).collect()
    }

    /// Stop, as every way of stopping claims the session. How long it took.
    fn stop(&self) -> Duration {
        let started = Instant::now();
        let mut runtime = self.state.0.lock().unwrap();
        let live = runtime.take_live_for_stop().unwrap();
        assert!(
            runtime.screen_reader.ended(),
            "by Stop, not by a later tick"
        );
        assert!(runtime.finish_live_session(live.session));
        started.elapsed()
    }

    /// Nothing of the reader is left at work.
    fn idle(&self) -> bool {
        let runtime = self.state.0.lock().unwrap();
        let idle = runtime.screen_reader.turn.try_lock().is_ok();
        idle
    }
}

#[test]
fn a_live_session_keeps_what_its_window_showed_and_says_how_it_stands() {
    let app = App::new(Some(true), true);
    app.start();
    assert_eq!(app.state(), Some(ScreenReading::Looking));
    app.until("the first page", |app| app.kept().len() == 1);
    app.desk.change(|scene| scene.page = 2);
    app.until("the second", |app| app.kept().len() == 2);
    assert_eq!(app.kept(), [text(1), text(2)]);
    assert_eq!(app.state(), Some(ScreenReading::Reading));
    let runtime = app.state.0.lock().unwrap();
    let page = serde_json::to_value(&runtime.engine.state).unwrap();
    let companion = serde_json::to_value(runtime.cue_snapshot()).unwrap();
    assert_eq!(page["screenReading"], "reading");
    assert_eq!(page["screens"]["kept"], 2);
    assert_eq!(companion["screenReading"], "reading");
    for published in [page.to_string(), companion.to_string()] {
        assert!(!published.contains("café") && !published.contains(CALL));
    }
}

#[test]
fn pausing_cues_does_not_change_reading() {
    let app = App::new(Some(true), true);
    app.start();
    let pause = |on| {
        let mut runtime = app.state.0.lock().unwrap();
        runtime.engine.set_live_cues_paused(on).unwrap();
    };
    pause(true);
    app.until("a page", |app| app.kept().len() == 1);
    app.state.0.lock().unwrap().stop_screen_reading();
    pause(false);
    app.tick(500);
    assert_eq!(app.state(), Some(ScreenReading::Stopped));
}

#[test]
fn a_grant_without_the_persons_choice_reads_nothing() {
    for on in [None, Some(false)] {
        let app = App::new(on, true);
        app.start();
        for _ in 0..20 {
            app.tick(500);
            std::thread::sleep(QUICK);
        }
        assert_eq!(app.state(), None);
        assert_eq!(app.desk.count(At::Windows), 0);
        let runtime = app.state.0.lock().unwrap();
        let page = serde_json::to_value(&runtime.engine.state).unwrap();
        assert!(page.get("screenReading").is_none());
    }
}

#[test]
fn without_the_grant_it_says_so_and_looks_at_nothing() {
    let app = App::new(Some(true), false);
    app.start();
    app.tick(500);
    assert_eq!(app.state(), Some(ScreenReading::NoAccess));
    assert_eq!(app.desk.count(At::Windows), 0);
    app.stop();
    assert_eq!(app.state(), None);
}

#[test]
fn access_withdrawn_mid_session_ends_reading_and_nothing_else() {
    let app = App::new(Some(true), true);
    app.start();
    app.until("a page", |app| app.kept().len() == 1);
    app.desk.change(|scene| scene.access = false);
    app.until("the end", |app| {
        app.state() == Some(ScreenReading::NoAccess)
    });
    assert!(app.state.0.lock().unwrap().live_session_running());
    assert_eq!(app.kept().len(), 1);
}

#[test]
fn repeated_failure_is_said_and_the_session_runs_on() {
    let app = App::new(Some(true), true);
    app.desk.change(|scene| scene.failing = Some(At::Windows));
    app.start();
    app.until("the end", |app| app.state() == Some(ScreenReading::Failed));
    assert!(app.state.0.lock().unwrap().live_session_running());
    assert_eq!(app.desk.count(At::Windows), MAX_FAILURES as usize);
}

/// Every way out while macOS holds the reader up, in each place it can.
#[test]
fn stop_and_turn_off_never_wait_and_keep_nothing_that_comes_later() {
    for at in [At::Windows, At::Sample, At::Picture, At::Recognise] {
        for turn_off in [true, false] {
            let app = App::new(Some(true), true);
            let go = app.desk.hang(at);
            app.start();
            app.until("the hang", |app| app.desk.count(at) > 0);
            if turn_off {
                let started = Instant::now();
                app.state.0.lock().unwrap().stop_screen_reading();
                assert!(started.elapsed() < Duration::from_secs(1));
                assert!(app.tick(500), "both windows are told");
                assert_eq!(app.state(), Some(ScreenReading::Stopped));
            } else {
                assert!(app.stop() < Duration::from_secs(1), "{at:?}");
                assert_eq!(app.state(), None);
            }
            assert!(!app.idle(), "still held up");
            drop(go);
            app.until("the reader's end", |app| app.idle());
            for _ in 0..5 {
                app.tick(20_000);
            }
            assert!(app.kept().is_empty(), "{at:?}");
            assert_eq!(app.desk.pictures(), 0);
            let expected = turn_off.then_some(ScreenReading::Stopped);
            assert_eq!(app.state(), expected, "{at:?}");
        }
    }
}

#[test]
fn a_reading_that_waits_in_the_queue_at_stop_is_dropped() {
    let app = App::new(Some(true), true);
    app.start();
    // One tick names the call's app. No other comes to take the reading.
    app.tick(500);
    let started = Instant::now();
    let waiting = |app: &App| {
        app.desk.change(|scene| {
            // The reader has gone on since, so it has handed over the text.
            let read = scene.log.iter().position(|at| *at == At::Recognise);
            read.is_some_and(|read| scene.log[read..].contains(&At::Windows))
        })
    };
    while !waiting(&app) {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(QUICK);
    }
    assert!(app.kept().is_empty());
    app.stop();
    app.until("the reader's end", |app| app.idle());
    app.tick(20_000);
    assert!(app.kept().is_empty());
}

#[test]
fn a_slide_that_was_removed_is_not_kept_again_in_that_session() {
    let app = App::new(Some(true), true);
    app.start();
    app.until("the slide", |app| app.kept().len() == 1);
    let remove = |app: &App| {
        let mut runtime = app.state.0.lock().unwrap();
        let screens = runtime.engine.session_screens().screens;
        let ids: Vec<_> = screens.into_iter().map(|screen| screen.id).collect();
        runtime.engine.forget_screens(&ids);
    };
    remove(&app);
    // Another page, and the slide again: it looks new to the reader.
    app.desk.change(|scene| scene.page = 2);
    app.until("the next page", |app| app.kept().len() == 1);
    let read = app.desk.count(At::Recognise);
    app.desk.change(|scene| scene.page = 1);
    app.until("the slide is read", |app| {
        app.desk.count(At::Recognise) > read
    });
    for _ in 0..20 {
        app.tick(20_000);
        std::thread::sleep(QUICK);
    }
    assert_eq!(app.kept(), [text(2)]);
    // Another session knows nothing of it.
    app.stop();
    app.start();
    app.until("the slide", |app| app.kept() == [text(1)]);
}

#[test]
fn a_session_ended_in_any_other_way_ends_its_reader_at_the_next_tick() {
    let app = App::new(Some(true), true);
    app.start();
    app.until("a look", |app| app.desk.count(At::Windows) > 0);
    app.state.0.lock().unwrap().engine.end();
    app.tick(500);
    assert_eq!(app.state(), None);
    app.until("the reader's end", |app| app.idle());
}

#[test]
fn the_next_session_reads_only_once_the_earlier_reader_is_done() {
    let app = App::new(Some(true), true);
    let go = app.desk.hang(At::Recognise);
    app.start();
    app.until("the hang", |app| app.desk.recognising());
    app.stop();
    app.start();
    let looks = app.desk.count(At::Windows);
    for _ in 0..50 {
        app.tick(500);
        std::thread::sleep(QUICK);
    }
    assert_eq!(app.desk.count(At::Windows), looks, "one at a time");
    assert_eq!(app.state(), Some(ScreenReading::Looking));
    app.desk.change(|scene| scene.page = 2);
    drop(go);
    app.until("the new session's page", |app| !app.kept().is_empty());
    assert_eq!(app.kept(), [text(2)], "nothing of the earlier session");
}

#[test]
fn a_reader_that_panics_is_a_failure_and_does_not_block_the_next() {
    let app = App::new(Some(true), true);
    app.desk
        .before(At::Sample, 1, |_| panic!("a fictional fault"));
    app.start();
    app.until("the end", |app| app.state() == Some(ScreenReading::Failed));
    let mut app = app;
    app.desk = Desk::meeting();
    app.stop();
    app.start();
    app.until("a page", |app| app.kept().len() == 1);
}

#[test]
#[ignore = "run through test_isolation by the test below"]
fn isolated_lab_run() {
    let app = App::new(Some(true), true);
    let session = app.start();
    let desk = app.desk.clone();
    // Also if the caller had not looked.
    let mut runtime = app.state.0.lock().unwrap();
    runtime.begin_screen_reading(session, true, true, QUICK, move |_| desk);
    drop(runtime);
    for _ in 0..20 {
        app.tick(500);
        std::thread::sleep(QUICK);
    }
    assert_eq!(app.desk.count(At::Windows), 0);
    assert_eq!(app.state(), None);
}

// Lab runs exist in debug builds only (`settings::lab_run`).
#[cfg(debug_assertions)]
#[test]
fn a_lab_run_never_reads_the_screen() {
    crate::test_isolation::run(
        "screen_reader::tests::isolated_lab_run",
        &[("TALKQTE_DEV_LAB_RUN_ID", "fictional-lab-run")],
        &[],
    );
}
