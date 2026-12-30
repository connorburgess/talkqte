//! Reads the text in the meeting's window while a live session runs, for Ask.
//! Text only: a picture lives on this reader's thread until its text is out.
//!
//! It runs only if the person turned it on in Settings (`screenReading`),
//! macOS allows it, and this is no lab run. `screen_reader_commands` holds the
//! setting and the one request for access.
//!
//! ```text
//! reader's thread    find the window -> sample -> settle -> picture
//!                    -> recognise -> drop the picture -> Handover::offer
//! app's tick         Runtime::tend_screen_reader, under the session lock:
//!                    clock and call apps in, text and state out
//! ```
//!
//! - **The right window, or none.** `window::choose`. A browser window can
//!   show another tab a moment later, so `take` lists the windows right before
//!   and right after each picture and drops it unread if the window, its owner
//!   or its title is not the same, or can't be read. A full picture must also
//!   look like the samples it follows.
//! - **The page, not the browser.** `page::text` keeps what stands below the
//!   browser's bars, and only if the picture shows an address on
//!   meet.google.com in them.
//! - **On its own.** The reader never takes the session lock. `Shared` has a
//!   lock of its own, held only to copy a value; no audio code knows it. No
//!   one waits for the reader: Stop sets a flag, and whatever a slow capture
//!   or recognition gives after that is dropped.
//! - **Nothing said.** No text, title or picture is in an error, a state or a
//!   log. `Fault` and `ScreenReading` have no room for one.

pub(crate) mod page;
pub(crate) mod window;

use crate::screen_reader_commands::ScreenAccess;
use crate::screen_text::{
    pieces::Piece,
    reader::{Handover, Reading},
    settle::{Sample, Settle, SAMPLE_EVERY_MS},
    NotKept,
};
use serde::Serialize;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Receiver,
        Arc, Condvar, Mutex, MutexGuard, PoisonError, TryLockError,
    },
    time::Duration,
};
use window::{Choice, Window};

/// So many failures in a row end reading for the session.
const MAX_FAILURES: u32 = 3;
/// How often a new session's reader looks whether an earlier one, held up in
/// a capture or a recognition, is done. Only one of them works at a time.
const TURN_EVERY: Duration = Duration::from_millis(250);

/// How reading stands, for the notebook and the companion. Never a window's
/// title, an app's name or text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreenReading {
    /// On, and no meeting window found yet.
    Looking,
    /// Watching one window, whether or not anything was kept.
    Reading,
    /// More than one window could be the meeting, so none is read.
    Unsure,
    /// The person turned it off for this session.
    Stopped,
    /// macOS refuses, or withdrew access.
    NoAccess,
    /// It failed repeatedly; off for this session.
    Failed,
}

/// Why a look at the screen gave nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    Stopped,
    NoAccess,
    Failed,
}

/// What the rules need of the system. Everything is called on the reader's
/// thread, and none of it may show a dialog.
pub(crate) trait Screen {
    /// Stays on the reader's thread. Never written, logged or handed on.
    type Picture;
    /// Whether macOS allows reading, without asking the person.
    fn access(&self) -> bool;
    /// Every window, also those not on screen.
    fn windows(&self) -> Result<Vec<Window>, Fault>;
    /// A small grey sample of `window`. Its picture is gone on return.
    fn sample(&self, window: &Window) -> Result<Sample, Fault>;
    fn picture(&self, window: &Window) -> Result<Self::Picture, Fault>;
    /// `picture` as coarse as a sample.
    fn coarse(&self, picture: &Self::Picture) -> Result<Sample, Fault>;
    /// The text in `picture`, which is gone on return.
    fn recognise(&self, picture: Self::Picture) -> Result<Vec<Piece>, Fault>;
}

/// What the app's tick did with a reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Kept,
    /// Not kept, and not to be read again while it shows.
    Passed,
    /// Not now: the screen is read again.
    Again,
}

/// What passes between the reader and the app's tick, besides the text.
pub(crate) struct Shared {
    stopped: AtomicBool,
    /// The session's clock at the last tick.
    at_ms: AtomicU64,
    values: Mutex<Values>,
    wake: Condvar,
}

struct Values {
    /// The apps seen in the call that are read (`window::app`).
    call: Vec<String>,
    state: ScreenReading,
    /// The time of the last reading, and what became of it.
    outcome: Option<(u64, Outcome)>,
}

impl Shared {
    fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            at_ms: AtomicU64::new(0),
            values: Mutex::new(Values {
                call: Vec::new(),
                state: ScreenReading::Looking,
                outcome: None,
            }),
            wake: Condvar::new(),
        }
    }

    fn values(&self) -> MutexGuard<'_, Values> {
        // Each value is written whole.
        self.values.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn stop(&self) {
        let _values = self.values();
        self.stopped.store(true, Ordering::Release);
        self.wake.notify_all();
    }

    /// Waits for `time`, or less if reading is stopped. True if it was.
    fn wait(&self, time: Duration) -> bool {
        let values = self.values();
        drop(
            self.wake
                .wait_timeout_while(values, time, |_| !self.stopped())
                .unwrap_or_else(PoisonError::into_inner),
        );
        self.stopped()
    }
}

/// What came of a picture between two looks at the list of windows.
enum Taken<T> {
    Of(Window, T),
    /// Nothing certain to read: it was not taken, or was dropped unread.
    Nothing(ScreenReading),
}

fn find<S: Screen>(screen: &S, shared: &Shared) -> Result<Choice, Fault> {
    if shared.stopped() {
        return Err(Fault::Stopped);
    }
    if !screen.access() {
        return Err(Fault::NoAccess);
    }
    let call = shared.values().call.clone();
    if call.is_empty() {
        // Nothing of the list could be read, so macOS is not asked for it.
        return Ok(Choice::None);
    }
    let windows = screen.windows()?;
    let own = i32::try_from(std::process::id()).unwrap_or(-1);
    Ok(window::choose(&windows, &call, own))
}

/// Takes a picture of the meeting's window, if it is certain right before and
/// right after which one that is, and nothing about it changed meanwhile.
fn take<S: Screen, T>(
    screen: &S,
    shared: &Shared,
    expected: Option<&Window>,
    capture: impl FnOnce(&S, &Window) -> Result<T, Fault>,
) -> Result<Taken<T>, Fault> {
    let before = match find(screen, shared)? {
        Choice::One(window) => window,
        Choice::None => return Ok(Taken::Nothing(ScreenReading::Looking)),
        Choice::Several => return Ok(Taken::Nothing(ScreenReading::Unsure)),
    };
    if expected.is_some_and(|expected| *expected != before) {
        return Ok(Taken::Nothing(ScreenReading::Reading));
    }
    let taken = capture(screen, &before);
    // On every other way out, `taken` goes unread. A window that closed makes
    // the capture fail, which is then no failure.
    match find(screen, shared)? {
        Choice::One(after) if after == before => taken.map(|taken| Taken::Of(before, taken)),
        Choice::One(_) => Ok(Taken::Nothing(ScreenReading::Reading)),
        Choice::None => Ok(Taken::Nothing(ScreenReading::Looking)),
        Choice::Several => Ok(Taken::Nothing(ScreenReading::Unsure)),
    }
}

/// What the reader remembers from one look to the next.
#[derive(Default)]
struct Reader {
    settle: Settle,
    /// The window of the last sample. Two samples agree only within one.
    window: Option<Window>,
    /// The last reading handed over, until the tick has said what became of
    /// it. Until then nothing more is read: a page whose answer was missed
    /// would leave the page before it as the last one known, never read again.
    offered: Option<(u64, Sample)>,
    failures: u32,
}

impl Reader {
    /// One look, every five seconds. The end of reading if it can't go on.
    fn look<S: Screen>(
        &mut self,
        screen: &S,
        shared: &Shared,
        session: &str,
        handover: &Handover,
    ) -> Option<ScreenReading> {
        match self.try_look(screen, shared, session, handover) {
            Ok(state) => {
                self.failures = 0;
                shared.values().state = state;
                None
            }
            Err(Fault::Stopped) => None,
            Err(Fault::NoAccess) => Some(ScreenReading::NoAccess),
            Err(Fault::Failed) => {
                self.failures += 1;
                (self.failures >= MAX_FAILURES).then_some(ScreenReading::Failed)
            }
        }
    }

    fn try_look<S: Screen>(
        &mut self,
        screen: &S,
        shared: &Shared,
        session: &str,
        handover: &Handover,
    ) -> Result<ScreenReading, Fault> {
        if let Some((at_ms, sample)) = self.offered.take() {
            let outcome = shared.values().outcome.take();
            match outcome.filter(|(of, _)| *of == at_ms) {
                Some((_, Outcome::Kept)) => self.settle.read(at_ms, sample, true),
                Some((_, Outcome::Passed)) => self.settle.read(at_ms, sample, false),
                Some((_, Outcome::Again)) => {}
                None => self.offered = Some((at_ms, sample)),
            }
        }
        let (window, sample) = match take(screen, shared, None, S::sample)? {
            Taken::Of(window, sample) => (window, sample),
            Taken::Nothing(state) => {
                self.window = None;
                self.settle.unsettle();
                return Ok(state);
            }
        };
        if self.window.as_ref() != Some(&window) {
            self.settle.unsettle();
        }
        self.window = Some(window.clone());
        let settled = self
            .settle
            .look(shared.at_ms.load(Ordering::Acquire), &sample);
        if !settled || self.offered.is_some() {
            return Ok(ScreenReading::Reading);
        }
        let picture = match take(screen, shared, Some(&window), S::picture)? {
            Taken::Of(_, picture) => picture,
            Taken::Nothing(state) => {
                self.window = None;
                self.settle.unsettle();
                return Ok(state);
            }
        };
        let at_ms = shared.at_ms.load(Ordering::Acquire);
        // A tab shown only between the two lists looks different. Repeated,
        // this is a failure: then the two can't be compared on this Mac.
        if !screen.coarse(&picture)?.resembles(&sample) {
            return Err(Fault::Failed);
        }
        let pieces = screen.recognise(picture)?;
        if shared.stopped() {
            return Err(Fault::Stopped);
        }
        let Some(pieces) = page::text(&window, pieces) else {
            // Not again until the window looks different.
            self.settle.read(at_ms, sample, false);
            return Ok(ScreenReading::Reading);
        };
        let reading = Reading {
            session: session.into(),
            at_ms,
            pieces,
        };
        if handover.offer(reading) {
            self.offered = Some((at_ms, sample));
        }
        Ok(ScreenReading::Reading)
    }
}

/// Says how reading ended, also if its thread panicked.
struct Ending<'a>(&'a Shared, ScreenReading);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.0.values().state = self.1;
    }
}

fn work<S: Screen>(
    make: impl FnOnce(Arc<Shared>) -> S,
    turn: &Mutex<()>,
    shared: &Arc<Shared>,
    session: &str,
    handover: &Handover,
    every: Duration,
) {
    let mut ending = Ending(shared, ScreenReading::Failed);
    let _turn = loop {
        match turn.try_lock() {
            Ok(turn) => break turn,
            Err(TryLockError::Poisoned(turn)) => break turn.into_inner(),
            Err(TryLockError::WouldBlock) if shared.wait(TURN_EVERY) => return,
            Err(TryLockError::WouldBlock) => {}
        }
    };
    let screen = make(shared.clone());
    let mut reader = Reader::default();
    loop {
        if let Some(end) = reader.look(&screen, shared, session, handover) {
            ending.1 = end;
            return;
        }
        if shared.wait(every) {
            return;
        }
    }
}

/// The running session's reader, seen from the app.
struct Running {
    session: u64,
    shared: Arc<Shared>,
    readings: Receiver<Reading>,
}

impl Drop for Running {
    /// Only tells the thread. Nobody waits for it.
    fn drop(&mut self) {
        self.shared.stop();
    }
}

#[derive(Default)]
pub(crate) struct Slot {
    turn: Arc<Mutex<()>>,
    running: Option<Running>,
    /// The person's **Turn off** is not published yet.
    unseen: bool,
}

impl Slot {
    /// Ends reading at once. What comes later is dropped.
    pub(crate) fn end(&mut self) {
        self.running = None;
    }

    #[cfg(test)]
    pub(crate) fn ended(&self) -> bool {
        self.running.is_none()
    }
}

impl crate::Runtime {
    /// Starts reading for `session`, which has just started, if `on`. `make`
    /// is called on the reader's own thread.
    pub(crate) fn begin_screen_reading<S: Screen + 'static>(
        &mut self,
        session: u64,
        on: bool,
        granted: bool,
        every: Duration,
        make: impl FnOnce(Arc<Shared>) -> S + Send + 'static,
    ) {
        self.screen_reader.end();
        if !on
            || crate::settings::lab_run()
            || self.engine.session() != session
            || !self.live_session_running()
        {
            return;
        }
        if !granted {
            self.engine
                .set_screen_reading(Some(ScreenReading::NoAccess));
            return;
        }
        let (handover, readings) = Handover::new();
        let shared = Arc::new(Shared::new());
        let (turn, theirs) = (self.screen_reader.turn.clone(), shared.clone());
        let name = self.engine.state.session.clone();
        let started = std::thread::Builder::new()
            .name("talkqte-screen-reader".into())
            .spawn(move || work(make, &turn, &theirs, &name, &handover, every));
        let state = if started.is_ok() {
            self.screen_reader.running = Some(Running {
                session,
                shared,
                readings,
            });
            ScreenReading::Looking
        } else {
            ScreenReading::Failed
        };
        self.engine.set_screen_reading(Some(state));
    }

    /// The app's tick: tells the reader the time and the call's apps, keeps
    /// what it read, and publishes how it stands. Ends it once its session is
    /// not running any more, however that came. True if the windows must be
    /// told of a change made since the last tick.
    pub(crate) fn tend_screen_reader(&mut self) -> bool {
        self.tend_reader();
        std::mem::take(&mut self.screen_reader.unseen)
    }

    fn tend_reader(&mut self) {
        let live = self.live_session_running();
        let Some(running) = &self.screen_reader.running else {
            return;
        };
        if !live || running.session != self.engine.session() {
            self.screen_reader.end();
            return;
        }
        let shared = &running.shared;
        shared
            .at_ms
            .store(self.engine.state.elapsed_ms, Ordering::Release);
        let state = {
            let mut values = shared.values();
            values.call = self.call_prompt.live_call();
            values.state
        };
        let names = self.engine.names_on_screen();
        while let Ok(reading) = running.readings.try_recv() {
            let lab = crate::settings::lab_run();
            let outcome = match self.engine.keep_screen(&reading, &names, lab) {
                Ok(()) => Outcome::Kept,
                Err(
                    NotKept::TooFewWords | NotKept::Same | NotKept::Removed | NotKept::HourFull,
                ) => Outcome::Passed,
                Err(NotKept::TooSoon | NotKept::NoSession) => Outcome::Again,
            };
            shared.values().outcome = Some((reading.at_ms, outcome));
        }
        self.engine.set_screen_reading(Some(state));
        if matches!(state, ScreenReading::NoAccess | ScreenReading::Failed) {
            self.screen_reader.end();
        }
    }

    /// The person turned reading off for the running session. What was kept
    /// stays.
    pub(crate) fn stop_screen_reading(&mut self) {
        self.screen_reader.end();
        if self.engine.state.screen_reading.is_some() {
            self.engine.set_screen_reading(Some(ScreenReading::Stopped));
            self.screen_reader.unseen = true;
        }
    }
}

/// Called once a live session is installed. Does nothing unless the person
/// turned reading on. Never waits for the reader, and never asks macOS.
pub(crate) fn start(app: &tauri::AppHandle, session: u64) {
    use tauri::Manager;
    let (Some(access), Some(store)) = (
        app.try_state::<ScreenAccess>(),
        app.try_state::<crate::settings::Store>(),
    ) else {
        return;
    };
    let every = Duration::from_millis(SAMPLE_EVERY_MS);
    let state = app.state::<crate::AppState>();
    if start_in(&state, &access, &store, session, every, system::screen) {
        if let Ok(mut runtime) = state.0.lock() {
            crate::publish(app, &mut runtime);
        }
    }
}

/// True if `session` says how reading stands.
fn start_in<S: Screen + 'static>(
    state: &crate::AppState,
    access: &ScreenAccess,
    store: &crate::settings::Store,
    session: u64,
    every: Duration,
    make: impl FnOnce(Arc<Shared>) -> S + Send + 'static,
) -> bool {
    if !access.0.supported() || crate::settings::lab_run() {
        return false;
    }
    let granted = access.0.granted();
    let Ok(mut runtime) = state.0.lock() else {
        return false;
    };
    // Read under the session lock: a switch turned off after this finds the
    // reader and ends it.
    let on = store.saved().screen_reading == Some(true);
    runtime.begin_screen_reading(session, on, granted, every, make);
    on
}

#[cfg(target_os = "macos")]
use crate::screen_reader_macos as system;

/// No reader on this platform: never supported, so never started.
#[cfg(not(target_os = "macos"))]
pub(crate) mod system {
    use super::*;

    pub(crate) struct NoScreen;

    pub(crate) fn screen(_: Arc<Shared>) -> NoScreen {
        NoScreen
    }

    impl Screen for NoScreen {
        type Picture = ();
        fn access(&self) -> bool {
            false
        }
        fn windows(&self) -> Result<Vec<Window>, Fault> {
            Err(Fault::NoAccess)
        }
        fn sample(&self, _: &Window) -> Result<Sample, Fault> {
            Err(Fault::NoAccess)
        }
        fn picture(&self, _: &Window) -> Result<(), Fault> {
            Err(Fault::NoAccess)
        }
        fn coarse(&self, _: &()) -> Result<Sample, Fault> {
            Err(Fault::NoAccess)
        }
        fn recognise(&self, _: ()) -> Result<Vec<Piece>, Fault> {
            Err(Fault::NoAccess)
        }
    }

    pub(crate) struct Access;

    impl crate::screen_reader_commands::Grant for Access {
        fn supported(&self) -> bool {
            false
        }
        fn granted(&self) -> bool {
            false
        }
        fn request(&self) {}
        fn open_settings(&self) -> bool {
            false
        }
    }
}

#[cfg(test)]
#[path = "screen_reader/page_tests.rs"]
mod page_tests;
#[cfg(test)]
#[path = "screen_reader/tests.rs"]
pub(crate) mod tests;
