//! Native placement stays outside the engine lock. All window queries run on
//! the main thread so a command cannot deadlock while waiting for that thread.
use crate::{
    engine::{CompanionPosition, CueSnapshot, QuestionSize, Status},
    microphone::{Controller as Microphone, Status as MicrophoneStatus},
    AppState,
};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager, PhysicalPosition, PhysicalSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Hidden,
    Compact,
    /// A compact call-starting offer when no session is running.
    Prompt,
    /// A cue, prepared-notes peek, or prompt is showing at question height.
    Question,
    /// Read-only live transcript peek; starts at question height and can be
    /// adjusted up to `TRANSCRIPT_PEEK_MAX_HEIGHT`, clamped to the work area.
    TranscriptPeek,
    /// Read-only Live list peek at question height, or the tall height.
    ListPeek {
        tall: bool,
    },
}

impl Mode {
    pub fn for_snapshot(state: &CueSnapshot, microphone: MicrophoneStatus) -> Self {
        let session_active = !matches!(state.status, Status::Ready | Status::Ended);
        let companion_bar = session_active || microphone != MicrophoneStatus::Off;
        if !state.overlay_enabled {
            Self::Hidden
        } else if state.cue.is_some()
            || state.call_end_prompt.is_some()
            || (session_active && state.notes_peek_open && state.has_prepared_notes)
            || (!companion_bar && (state.calendar_prompt.is_some() || state.end_prompt.is_some()))
        {
            Self::Question
        } else if session_active && state.transcript_peek_open {
            Self::TranscriptPeek
        } else if session_active && state.list_peek_open {
            Self::ListPeek {
                tall: state.list_peek_tall,
            }
        } else if !companion_bar && state.call_prompt.is_some() {
            Self::Prompt
        } else if !companion_bar {
            Self::Hidden
        } else {
            Self::Compact
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

// Physical coordinates include negative origins for monitors left/above the
// primary display. Clamp each dimension before anchoring on small work areas.
/// The preset frame for a mode, as the tests describe it.
#[cfg(test)]
fn frame(
    origin: (i32, i32),
    area: (u32, u32),
    scale: f64,
    mode: Mode,
    position: CompanionPosition,
    text_size: QuestionSize,
) -> Frame {
    frame_at(origin, area, scale, mode, position, text_size, None, None)
}

/// The companion's width in logical pixels, the bar's and a cue's alike, so
/// a cue grows out of the bar without the window changing its width. A cue
/// is a small prompt beside a call: about 30 characters a line at the
/// companion's 17 px cue size (an estimate from the font), far inside the
/// 80 characters WCAG 2.2 SC 1.4.8 asks a block of text to be kept within.
const COMPACT_WIDTH: f64 = 320.0;

/// A cue's height in logical pixels: an ordinary cue and the one line it
/// cites fit without scrolling. Large text adds `LARGE_EXTRA`.
const QUESTION_HEIGHT: f64 = 232.0;
const TRANSCRIPT_PEEK_MIN_HEIGHT: f64 = QUESTION_HEIGHT;
const TRANSCRIPT_PEEK_MAX_HEIGHT: f64 = 520.0;
/// Compact height of the call-starting offer in logical pixels. Large text
/// adds `LARGE_EXTRA`.
const PROMPT_HEIGHT: f64 = 160.0;
const LARGE_EXTRA: f64 = 44.0;
/// The Live list peek's tall height in logical pixels.
const LIST_PEEK_TALL_HEIGHT: f64 = 392.0;

fn max_logical_transcript_height(area_height: u32, scale: f64) -> f64 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let margin = (20.0 * scale).round() as u32;
    let usable = area_height.saturating_sub(2 * margin).max(1);
    (f64::from(usable) / scale)
        .floor()
        .clamp(1.0, TRANSCRIPT_PEEK_MAX_HEIGHT)
}

fn clamp_transcript_height(height: f64, work_max: Option<f64>) -> f64 {
    let upper = work_max
        .map(|limit| limit.min(TRANSCRIPT_PEEK_MAX_HEIGHT))
        .unwrap_or(TRANSCRIPT_PEEK_MAX_HEIGHT);
    if upper <= TRANSCRIPT_PEEK_MIN_HEIGHT {
        height.clamp(1.0, upper.max(1.0))
    } else {
        height.clamp(TRANSCRIPT_PEEK_MIN_HEIGHT, upper)
    }
}

/// The bar's height in logical pixels: the whole window at rest.
const BAR_HEIGHT: f64 = 76.0;

fn bar_height(scale: f64) -> i32 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    (BAR_HEIGHT * scale).round() as i32
}

/// The edge of the window the bar sits on. It stays put while a card opens
/// and closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Top,
    Bottom,
}

impl Edge {
    /// As the page names it.
    fn name(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}

/// Where the person put the companion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The bar's top-left corner in physical pixels, whichever way a card
    /// opens from it.
    pub bar: (i32, i32),
    /// The top-left corner of the display it was put on. Displays of
    /// different scales can share physical coordinates, so the bar alone does
    /// not always say which one. `None` in a place saved before this was.
    pub display: Option<(i32, i32)>,
}

/// A connected display, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Display {
    position: (i32, i32),
    /// The work area, without the menu bar and the Dock.
    origin: (i32, i32),
    area: (u32, u32),
    scale: f64,
}

impl Display {
    fn of(monitor: &tauri::Monitor) -> Self {
        let area = monitor.work_area();
        Self {
            position: (monitor.position().x, monitor.position().y),
            origin: (area.position.x, area.position.y),
            area: (area.size.width, area.size.height),
            scale: monitor.scale_factor(),
        }
    }

    /// Whether a window is wholly inside the work area.
    fn holds(&self, frame: Frame) -> bool {
        let inside = |at: i32, size: u32, from: i32, room: u32| {
            at >= from && i64::from(at) + i64::from(size) <= i64::from(from) + i64::from(room)
        };
        inside(frame.x, frame.width, self.origin.0, self.area.0)
            && inside(frame.y, frame.height, self.origin.1, self.area.1)
    }

    /// The edge a bar put at `y` keeps: a card opens away from the nearer
    /// end of the display, so it does not have to push the bar.
    fn edge_at(&self, y: i32) -> Edge {
        let bar = i64::from(bar_height(self.scale));
        let height = i64::from(self.area.1);
        let y = (i64::from(y) - i64::from(self.origin.1)).clamp(0, (height - bar).max(0));
        if 2 * y + bar >= height {
            Edge::Bottom
        } else {
            Edge::Top
        }
    }
}

/// The bar's top-left corner in a window that has it on `edge`.
fn bar_in(frame: Frame, edge: Edge, scale: f64) -> (i32, i32) {
    let y = match edge {
        Edge::Top => frame.y,
        Edge::Bottom => frame.y + frame.height as i32 - bar_height(scale),
    };
    (frame.x, y)
}

/// The display a place is on, if it is still connected. A place saved
/// without one is on the display its bar's middle is in.
fn display_of(place: Place, displays: &[Display]) -> Option<usize> {
    if let Some(position) = place.display {
        return displays.iter().position(|d| d.position == position);
    }
    displays.iter().position(|d| {
        let within = |at: f64, from: i32, room: u32| {
            at >= f64::from(from) && at < f64::from(from) + f64::from(room)
        };
        let middle = f64::from(place.bar.1) + f64::from(bar_height(d.scale)) / 2.0;
        let centre = f64::from(place.bar.0) + COMPACT_WIDTH * d.scale / 2.0;
        within(centre, d.origin.0, d.area.0) && within(middle, d.origin.1, d.area.1)
    })
}

/// The companion's frame for a mode. A bar the person put somewhere wins
/// over the Settings preset: the window grows from it, away from the edge
/// given with it, and is pulled back inside the work area if it would leave.
#[allow(clippy::too_many_arguments)]
fn frame_at(
    origin: (i32, i32),
    area: (u32, u32),
    scale: f64,
    mode: Mode,
    position: CompanionPosition,
    text_size: QuestionSize,
    dragged: Option<((i32, i32), Edge)>,
    transcript_height: Option<f64>,
) -> Frame {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let margin = (20.0 * scale).round() as u32;
    let question = matches!(
        mode,
        Mode::Question | Mode::Prompt | Mode::ListPeek { tall: false }
    ) || (mode == Mode::TranscriptPeek && transcript_height.is_none());
    let logical_width = COMPACT_WIDTH;
    let width =
        ((logical_width * scale).round() as u32).min(area.0.saturating_sub(2 * margin).max(1));
    let logical_height = match mode {
        Mode::Question => QUESTION_HEIGHT,
        Mode::TranscriptPeek => transcript_height
            .map(|custom| custom.clamp(TRANSCRIPT_PEEK_MIN_HEIGHT, TRANSCRIPT_PEEK_MAX_HEIGHT))
            .unwrap_or(QUESTION_HEIGHT),
        Mode::Prompt => PROMPT_HEIGHT,
        Mode::ListPeek { tall: false } => QUESTION_HEIGHT,
        Mode::ListPeek { tall: true } => LIST_PEEK_TALL_HEIGHT,
        _ => BAR_HEIGHT,
    } + if question && text_size == QuestionSize::Large {
        // Large text wraps more in the narrow window.
        LARGE_EXTRA
    } else {
        0.0
    };
    let height =
        ((logical_height * scale).round() as u32).min(area.1.saturating_sub(2 * margin).max(1));
    let left = margin.min(area.0.saturating_sub(width));
    let right = area.0.saturating_sub(width + margin);
    let top = margin.min(area.1.saturating_sub(height));
    let x = match position {
        CompanionPosition::BottomRight | CompanionPosition::TopRight => right,
        CompanionPosition::TopLeft => left,
        CompanionPosition::TopCenter => area.0.saturating_sub(width) / 2,
    };
    let y = if position == CompanionPosition::BottomRight {
        area.1.saturating_sub(height + margin)
    } else {
        top
    };
    let (x, y) = match dragged {
        Some(((bar_x, bar_y), edge)) => {
            let within = |at: i64, from: i32, room: u32, size: u32| {
                let from = i64::from(from);
                at.clamp(from, from + i64::from(room.saturating_sub(size)))
            };
            let bar = (bar_height(scale) as u32).min(height);
            let bar_y = within(bar_y.into(), origin.1, area.1, bar);
            let y = match edge {
                Edge::Top => bar_y,
                Edge::Bottom => bar_y + i64::from(bar) - i64::from(height),
            };
            (
                within(bar_x.into(), origin.0, area.0, width),
                within(y, origin.1, area.1, height),
            )
        }
        None => (
            i64::from(origin.0) + i64::from(x),
            i64::from(origin.1) + i64::from(y),
        ),
    };
    Frame {
        x: x.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
        y: y.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
        width,
        height,
    }
}

/// The edge the window keeps at a Settings preset, so a cue grows out of the
/// bar without the bar moving on screen.
fn preset_edge(position: CompanionPosition) -> Edge {
    if position == CompanionPosition::BottomRight {
        Edge::Bottom
    } else {
        Edge::Top
    }
}

/// The edge the companion window keeps when it grows, for a page that has
/// just loaded: a reload with a cue showing, or a frame change before the
/// page listened, would otherwise leave the bar on the wrong edge until the
/// next move. Locks are taken one at a time, as in `refresh`.
#[tauri::command]
pub fn companion_anchor(
    state: tauri::State<AppState>,
    window: tauri::State<WindowState>,
) -> Result<&'static str, String> {
    let position = state
        .0
        .lock()
        .map_err(|_| "The session is unavailable.")?
        .engine
        .state
        .companion_position;
    let shown = window
        .0
        .lock()
        .map_err(|_| "The companion is unavailable.")?
        .edge;
    Ok(shown.unwrap_or(preset_edge(position)).name())
}

/// The companion is being moved, by the person's drag or by something else
/// such as a window manager. Its frame is left alone until it is put down.
#[derive(Clone, Copy, Debug)]
struct Hand {
    /// Where the window was when it was picked up; unknown when the first
    /// sign was the window having moved.
    from: Option<(i32, i32)>,
    /// When it last moved, or was picked up.
    moved: Instant,
}

#[derive(Default)]
pub struct Placement {
    /// The mode and frame last applied to the window.
    applied: Option<(Mode, Option<Frame>)>,
    /// The edge the page was last told the bar is on.
    edge: Option<Edge>,
    /// The display the window was last placed on, by its top-left corner.
    display: Option<(i32, i32)>,
    /// Where the person put the companion, until a Settings preset replaces
    /// it. Saved in the settings file on each drop, and restored at launch.
    dragged: Option<Place>,
    /// A card that was open when the companion was put down, and the edge its
    /// bar was on. It stays exactly where it was put; the way cards open
    /// there is taken up by the next one, when nothing on screen has to move.
    put_down_open: Option<(Mode, Edge)>,
    /// Set while the companion is being moved.
    hand: Option<Hand>,
    /// The position our own move will end at, and when it was requested.
    /// Moved events until then are the window settling (a resize moves the
    /// top-left corner first, then the move lands), not a drag; after
    /// SETTLE_MS without the expected position they count again, so a move
    /// the system refused cannot swallow later drags.
    expected: Option<((i32, i32), Instant)>,
    /// When a cue was first seen gone while the window was still at its
    /// size, until the window returns to the bar.
    leaving: Option<Instant>,
    /// Logical height stored for the read-only live transcript peek during
    /// this launch, clamped between `TRANSCRIPT_PEEK_MIN_HEIGHT` and
    /// `TRANSCRIPT_PEEK_MAX_HEIGHT` (and to the work area when applied).
    transcript_height: Option<f64>,
    /// Upper logical height allowed by the active monitor's work area.
    transcript_max_height: Option<f64>,
}

/// What a placement check does with the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Nothing: the companion is being moved.
    Held,
    /// Waits for a leaving cue to fold away.
    Fold(Duration),
    /// Puts the window where it belongs.
    Place,
}

/// How long the app's own move may take to land.
const SETTLE_MS: u64 = 1_000;

/// How long the window keeps a cue's size after the cue goes, so the card's
/// leaving animation (190 ms in `cue-card.css`) finishes inside it.
const LEAVE_MS: u64 = 220;
// The wait covers the animation, and stays too short to read as a pause.
const _: () = assert!(LEAVE_MS >= 190 && LEAVE_MS <= 300);

#[derive(Default)]
pub struct WindowState(Mutex<Placement>);

impl Placement {
    /// A cue has gone and the bar is about to replace it. Returns how much
    /// longer the window should keep the cue's size, or None to resize now:
    /// when motion is reduced, when there was no cue, when another cue has
    /// arrived, or when the companion is being hidden altogether.
    fn leave_wait(&mut self, mode: Mode, now: Instant, reduce_motion: bool) -> Option<Duration> {
        let was_cue = self
            .applied
            .is_some_and(|(applied, _)| applied == Mode::Question);
        if reduce_motion || !was_cue || mode != Mode::Compact {
            self.leaving = None;
            return None;
        }
        let waited = now.duration_since(*self.leaving.get_or_insert(now));
        let wait = Duration::from_millis(LEAVE_MS).checked_sub(waited);
        match wait {
            Some(left) if !left.is_zero() => Some(left),
            _ => {
                self.leaving = None;
                None
            }
        }
    }

    /// What a placement check may do now. While the companion is being moved
    /// nothing may resize or place it: it would jump, or drop the drag.
    /// `settle` checks again once it is put down.
    fn next_step(&mut self, mode: Mode, now: Instant, reduce_motion: bool) -> Step {
        if self.hand.is_some() {
            return Step::Held;
        }
        // Let a leaving cue fold away before the window shrinks to the bar.
        match self.leave_wait(mode, now, reduce_motion) {
            Some(wait) => Step::Fold(wait),
            None => Step::Place,
        }
    }

    /// The person pressed on the companion to move it.
    fn pick_up(&mut self, from: Option<(i32, i32)>, now: Instant) {
        self.hand = Some(Hand { from, moved: now });
        self.expected = None;
    }

    /// Records a Moved event. Returns true when it is the first sign that
    /// something other than the app is moving the window.
    fn note_move(&mut self, position: (i32, i32), now: Instant) -> bool {
        if let Some(hand) = &mut self.hand {
            hand.moved = now;
            return false;
        }
        if let Some((expected, since)) = self.expected {
            if position == expected {
                self.expected = None;
                return false;
            }
            if now.duration_since(since) < Duration::from_millis(SETTLE_MS) {
                return false;
            }
            self.expected = None;
        }
        let ours = self
            .applied
            .and_then(|(_, frame)| frame)
            .is_some_and(|frame| (frame.x, frame.y) == position);
        if ours {
            return false;
        }
        self.hand = Some(Hand {
            from: None,
            moved: now,
        });
        true
    }

    /// Takes the hand off once the button is up and the window has stopped.
    /// `pressed` is None where the button cannot be read; a longer rest then
    /// stands for letting go.
    fn let_go(&mut self, pressed: Option<bool>, now: Instant) -> Option<Hand> {
        let hand = self.hand?;
        let rest = match (pressed, hand.from) {
            (Some(true), _) => return None,
            (Some(false), Some(_)) => REST_MS,
            // A window manager may still be animating it.
            (Some(false), None) => FOREIGN_REST_MS,
            (None, _) => UNREADABLE_REST_MS,
        };
        if now.duration_since(hand.moved) < Duration::from_millis(rest) {
            return None;
        }
        self.hand.take()
    }

    /// The window was put down at `frame`, on `on`. Returns true when that is
    /// a new place to keep and save.
    fn put_down(&mut self, hand: Hand, frame: Frame, on: Display, connected: &[Display]) -> bool {
        // A press that moved nothing.
        if hand.from == Some((frame.x, frame.y)) {
            return false;
        }
        // The system moves windows off a display that is unplugged. That is
        // not the person's choice of place.
        if hand.from.is_none()
            && self
                .display
                .is_some_and(|gone| !connected.iter().any(|d| d.position == gone))
        {
            self.applied = None;
            return false;
        }
        let mode = self.applied.map_or(Mode::Compact, |(mode, _)| mode);
        let edge = self.edge.unwrap_or(Edge::Top);
        self.dragged = Some(Place {
            bar: bar_in(frame, edge, on.scale),
            display: Some(on.position),
        });
        self.put_down_open = (mode != Mode::Compact && on.holds(frame)).then_some((mode, edge));
        // The frame it has now, so a pull-back is a change and no change is not.
        self.applied = Some((mode, Some(frame)));
        self.display = Some(on.position);
        true
    }

    /// The window's frame on a display, and the edge its bar is on.
    fn layout(
        &mut self,
        mode: Mode,
        position: CompanionPosition,
        text_size: QuestionSize,
        on: Display,
    ) -> (Frame, Edge) {
        let transcript_height = self.transcript_height;
        let at = |dragged| {
            frame_at(
                on.origin,
                on.area,
                on.scale,
                mode,
                position,
                text_size,
                dragged,
                transcript_height,
            )
        };
        let Some(place) = self.dragged else {
            self.put_down_open = None;
            return (at(None), preset_edge(position));
        };
        if let Some((open, edge)) = self.put_down_open.take() {
            let frame = at(Some((place.bar, edge)));
            let same_display = place.display == Some(on.position);
            let bar_stays = bar_in(frame, edge, on.scale) == place.bar;
            if mode != Mode::Compact && same_display && (mode == open || bar_stays) {
                self.put_down_open = Some((mode, edge));
                return (frame, edge);
            }
        }
        let edge = on.edge_at(place.bar.1);
        (at(Some((place.bar, edge))), edge)
    }
}

/// How long the window must be still, with the button up, before a drag
/// counts as over.
const REST_MS: u64 = 60;
/// The same for a window something else moved, which may animate it.
const FOREIGN_REST_MS: u64 = 300;
/// The same where the button cannot be read.
const UNREADABLE_REST_MS: u64 = 600;
/// How often a held companion is looked at.
const HAND_POLL_MS: u64 = 30;

/// Whether the main mouse button is down, where that can be asked. Runs on
/// the main thread.
#[cfg(target_os = "macos")]
fn button_down() -> Option<bool> {
    Some(crate::companion_macos::button_down())
}

#[cfg(windows)]
fn button_down() -> Option<bool> {
    Some(crate::companion_windows::button_down())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn button_down() -> Option<bool> {
    None
}

/// The page asks to move the companion: the person pressed on a part of it
/// that is not a control and does not scroll. The system then moves the
/// window with the pointer. Returns false when the button is already up.
/// Takes and returns nothing about the position.
#[tauri::command]
pub fn drag_companion(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<WindowState>,
) -> Result<bool, String> {
    if button_down() == Some(false) {
        return Ok(false);
    }
    let from = window.outer_position().ok().map(|at| (at.x, at.y));
    // Before the drag starts, so nothing can resize the window under it.
    state
        .0
        .lock()
        .map_err(|_| "The companion is unavailable.")?
        .pick_up(from, Instant::now());
    let started = window.start_dragging();
    watch_hand(&app);
    started
        .map(|_| true)
        .map_err(|_| "The companion could not be moved.".into())
}

/// The companion window reported a new position.
pub fn moved(app: &tauri::AppHandle, position: (i32, i32)) {
    let window = app.state::<WindowState>();
    let foreign = window
        .0
        .lock()
        .is_ok_and(|mut placement| placement.note_move(position, Instant::now()));
    if foreign {
        watch_hand(app);
    }
}

/// Looks at a moving companion until it is put down, on the main thread.
fn watch_hand(app: &tauri::AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(HAND_POLL_MS));
        let (tell, told) = std::sync::mpsc::channel();
        let handle = app.clone();
        let asked = app.run_on_main_thread(move || {
            let _ = tell.send(settle(&handle));
        });
        // An answer that cannot come means the app is closing.
        if asked.is_err() || told.recv().unwrap_or(true) {
            return;
        }
    });
}

/// Keeps the place of a companion that has been put down, and applies what
/// waited for it. Returns true when nothing is moving any more.
fn settle(app: &tauri::AppHandle) -> bool {
    let Some(window) = app.get_webview_window("cue") else {
        return true;
    };
    let placed = {
        let state = app.state::<WindowState>();
        let Ok(mut placement) = state.0.lock() else {
            return true;
        };
        let Some(hand) = placement.let_go(button_down(), Instant::now()) else {
            return placement.hand.is_none();
        };
        let connected: Vec<Display> = monitors(app, &window).iter().map(Display::of).collect();
        let on = window
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| select_monitor(app, &window));
        match (window.outer_position(), window.outer_size(), on) {
            (Ok(at), Ok(size), Some(on)) => placement.put_down(
                hand,
                Frame {
                    x: at.x,
                    y: at.y,
                    width: size.width,
                    height: size.height,
                },
                Display::of(&on),
                &connected,
            ),
            _ => false,
        }
    };
    let _ = window.emit("companion:put-down", ());
    if placed {
        let app = app.clone();
        std::thread::spawn(move || {
            let place = app
                .state::<WindowState>()
                .0
                .lock()
                .ok()
                .and_then(|placement| placement.dragged);
            crate::settings_commands::record(&app, |settings| {
                settings.companion_dragged = place.map(|place| place.bar);
                settings.companion_dragged_display = place.and_then(|place| place.display);
            });
        });
    }
    refresh(app);
    true
}

/// The saved place, at launch. The frame pulls it back onto a display if
/// its own is gone or smaller.
pub fn restore_drag(app: &tauri::AppHandle, place: Option<Place>) {
    if let Ok(mut placement) = app.state::<WindowState>().0.lock() {
        placement.dragged = place;
        placement.put_down_open = None;
        placement.applied = None;
    }
}

/// Forget the dragged position for this launch. The settings file is left
/// to the caller: a reset deletes it, a preset choice saves over it.
pub fn reset_drag(app: &tauri::AppHandle) {
    if let Ok(mut placement) = app.state::<WindowState>().0.lock() {
        placement.dragged = None;
        placement.put_down_open = None;
        placement.applied = None;
        // A drag still going on must not bring it back.
        placement.hand = None;
    }
}

/// Validates and stores the user-adjusted companion transcript peek height
/// (logical px) in `WindowState`, clamped to `[232, 520]` and the active
/// monitor's work area, and refreshes the companion window.
pub fn set_transcript_height(app: &tauri::AppHandle, height: f64) -> Result<f64, String> {
    if !height.is_finite() || height <= 0.0 {
        return Err("Choose a valid transcript height.".into());
    }
    let applied = {
        let window = app.state::<WindowState>();
        let Ok(mut placement) = window.0.lock() else {
            return Err("The companion is unavailable.".into());
        };
        let clamped = clamp_transcript_height(height, placement.transcript_max_height);
        placement.transcript_height = Some(clamped);
        clamped
    };
    refresh(app);
    Ok(applied)
}

/// Whether the system asks for reduced motion. Only macOS is asked; other
/// platforms resize at once, as they did before the leaving animation.
#[cfg(target_os = "macos")]
fn reduce_motion() -> bool {
    use objc2::{class, msg_send, runtime::AnyObject};
    // SAFETY: `refresh` calls this on the main thread. NSWorkspace's shared
    // instance lives for the whole process, and the property is a plain BOOL.
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        !workspace.is_null() && msg_send![workspace, accessibilityDisplayShouldReduceMotion]
    }
}

#[cfg(not(target_os = "macos"))]
fn reduce_motion() -> bool {
    true
}

pub fn refresh(app: &tauri::AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let cue = {
            let state = handle.state::<AppState>();
            let Ok(runtime) = state.0.lock() else { return };
            runtime.cue_snapshot()
        }; // Release the engine lock before every native window operation.
        let Some(microphone) = handle.state::<Microphone>().try_status() else {
            return;
        };
        let mode = Mode::for_snapshot(&cue, microphone);
        let Some(window) = handle.get_webview_window("cue") else {
            return;
        };
        let state = handle.state::<WindowState>();
        let Ok(mut placement) = state.0.lock() else {
            return;
        };
        let already_waiting = placement.leaving.is_some();
        match placement.next_step(mode, Instant::now(), reduce_motion()) {
            Step::Held => return,
            Step::Fold(wait) => {
                if !already_waiting {
                    let later = handle.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(wait);
                        refresh(&later);
                    });
                }
                return;
            }
            Step::Place => {}
        }
        let mut scale = 1.0;
        let layout = if mode == Mode::Hidden {
            None
        } else {
            // A companion the person put somewhere stays on that display.
            // Otherwise follow the active display (frontmost call/browser app
            // or cursor), falling back to the notebook's display and then
            // primary.
            let own = placement.dragged.and_then(|place| {
                let monitors = monitors(&handle, &window);
                let displays: Vec<Display> = monitors.iter().map(Display::of).collect();
                display_of(place, &displays).map(|at| displays[at])
            });
            let Some(on) =
                own.or_else(|| select_monitor(&handle, &window).as_ref().map(Display::of))
            else {
                return;
            };
            scale = on.scale;
            placement.transcript_max_height = Some(max_logical_transcript_height(on.area.1, scale));
            let (frame, edge) =
                placement.layout(mode, cue.companion_position, cue.question_size, on);
            placement.display = Some(on.position);
            // Before the frame changes, so the page has the bar on the edge
            // that stays put. It rarely changes: only with a preset or a drag.
            if placement.edge != Some(edge) {
                placement.edge = Some(edge);
                let _ = window.emit("companion:anchor", edge.name());
            }
            Some(frame)
        };
        let currently_visible = window.is_visible().unwrap_or(false);
        if !should_apply(placement.applied, mode, layout, currently_visible) {
            if layout.is_some() {
                ensure_front(&window);
            }
            return;
        }
        placement.expected = layout.map(|frame| ((frame.x, frame.y), Instant::now()));
        let result = if let Some(frame) = layout {
            set_frame(&window, frame, scale).and_then(|_| show_window(&window))
        } else {
            hide_window(&window)
        };
        if result.is_ok() {
            placement.applied = Some((mode, layout));
            if let (Mode::TranscriptPeek, Some(frame)) = (mode, layout) {
                let eff_scale = if scale.is_finite() && scale > 0.0 {
                    scale
                } else {
                    1.0
                };
                let effective = (f64::from(frame.height) / eff_scale).round();
                let _ = window.emit("companion:transcript_height", effective);
            }
        }
    });
}

/// Whether the window must be updated (`show` / `hide` / frame change).
/// Never treats an actually-hidden window as already applied for a visible
/// mode so the companion cannot silently stay hidden.
fn should_apply(
    applied: Option<(Mode, Option<Frame>)>,
    mode: Mode,
    layout: Option<Frame>,
    currently_visible: bool,
) -> bool {
    if applied != Some((mode, layout)) {
        return true;
    }
    if layout.is_some() {
        !currently_visible
    } else {
        currently_visible
    }
}

/// Display rectangle in top-left global coordinates matching the active
/// platform's pointer/window query coordinates (logical points on macOS,
/// physical pixels elsewhere).
#[derive(Clone, Copy, Debug, PartialEq)]
struct MonitorBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ActiveDisplayHint {
    frontmost_is_self: bool,
    frontmost_window: Option<MonitorBounds>,
    cursor: Option<(f64, f64)>,
    main_monitor: Option<usize>,
    main_visible: bool,
    main_focused: bool,
    companion_monitor: Option<usize>,
    primary_monitor: Option<usize>,
}

fn monitor_containing_point(monitors: &[MonitorBounds], (px, py): (f64, f64)) -> Option<usize> {
    if !px.is_finite() || !py.is_finite() {
        return None;
    }
    monitors
        .iter()
        .position(|m| px >= m.x && px < m.x + m.width && py >= m.y && py < m.y + m.height)
        .or_else(|| {
            monitors
                .iter()
                .position(|m| px >= m.x && px <= m.x + m.width && py >= m.y && py <= m.y + m.height)
        })
}

fn monitor_for_rect(monitors: &[MonitorBounds], rect: MonitorBounds) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (idx, m) in monitors.iter().enumerate() {
        let ix = (m.x + m.width).min(rect.x + rect.width) - m.x.max(rect.x);
        let iy = (m.y + m.height).min(rect.y + rect.height) - m.y.max(rect.y);
        let area = ix.max(0.0) * iy.max(0.0);
        if area > 0.0 && best.is_none_or(|(_, best_area)| area > best_area) {
            best = Some((idx, area));
        }
    }
    best.map(|(idx, _)| idx).or_else(|| {
        monitor_containing_point(
            monitors,
            (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
        )
    })
}

/// Chooses the monitor index for the companion dock.
///
/// Priority:
/// 1. When TalkQTE itself is frontmost and the `main` notebook window is
///    visible and focused, anchor to `main`'s monitor.
/// 2. When another app (such as Chrome or Zoom) is frontmost with an onscreen
///    window, anchor to the display containing that window.
/// 3. Otherwise anchor to the monitor containing the mouse cursor (which also
///    keeps the companion on the call's display when clicked while `main` is
///    hidden or unfocused).
/// 4. Fall back to a visible `main`, `companion_monitor`, `main_monitor`,
///    `primary_monitor`, or the first available monitor.
fn select_monitor_index(monitors: &[MonitorBounds], hint: &ActiveDisplayHint) -> Option<usize> {
    if monitors.is_empty() {
        return None;
    }
    let valid = |idx: Option<usize>| idx.filter(|&i| i < monitors.len());

    if hint.frontmost_is_self && hint.main_visible && hint.main_focused {
        if let Some(idx) = valid(hint.main_monitor) {
            return Some(idx);
        }
    }
    if let Some(rect) = hint.frontmost_window {
        if let Some(idx) = monitor_for_rect(monitors, rect) {
            return Some(idx);
        }
    }
    if let Some(cursor) = hint.cursor {
        if let Some(idx) = monitor_containing_point(monitors, cursor) {
            return Some(idx);
        }
    }
    if hint.main_visible {
        if let Some(idx) = valid(hint.main_monitor) {
            return Some(idx);
        }
    }
    valid(hint.companion_monitor)
        .or_else(|| valid(hint.main_monitor))
        .or_else(|| valid(hint.primary_monitor))
        .or(Some(0))
}

fn same_monitor(a: &tauri::Monitor, b: &tauri::Monitor) -> bool {
    a.position() == b.position()
        && a.size() == b.size()
        && a.name() == b.name()
        && (a.scale_factor() - b.scale_factor()).abs() < 1e-6
}

fn monitor_bounds(monitor: &tauri::Monitor) -> MonitorBounds {
    #[cfg(target_os = "macos")]
    {
        let scale = if monitor.scale_factor().is_finite() && monitor.scale_factor() > 0.0 {
            monitor.scale_factor()
        } else {
            1.0
        };
        MonitorBounds {
            x: f64::from(monitor.position().x) / scale,
            y: f64::from(monitor.position().y) / scale,
            width: f64::from(monitor.size().width) / scale,
            height: f64::from(monitor.size().height) / scale,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        MonitorBounds {
            x: f64::from(monitor.position().x),
            y: f64::from(monitor.position().y),
            width: f64::from(monitor.size().width),
            height: f64::from(monitor.size().height),
        }
    }
}

fn monitors(handle: &tauri::AppHandle, window: &tauri::WebviewWindow) -> Vec<tauri::Monitor> {
    handle
        .available_monitors()
        .ok()
        .filter(|list| !list.is_empty())
        .or_else(|| window.available_monitors().ok())
        .unwrap_or_default()
}

fn select_monitor(
    handle: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
) -> Option<tauri::Monitor> {
    let monitors = monitors(handle, window);
    let main_window = handle.get_webview_window("main");
    let main_mon = main_window
        .as_ref()
        .and_then(|main| main.current_monitor().ok().flatten());
    let companion_mon = window.current_monitor().ok().flatten();
    let primary_mon = window.primary_monitor().ok().flatten();

    if monitors.is_empty() {
        return main_mon.or(companion_mon).or(primary_mon);
    }

    let find_index = |target: Option<&tauri::Monitor>| {
        target.and_then(|t| monitors.iter().position(|m| same_monitor(m, t)))
    };

    #[cfg(target_os = "macos")]
    let (frontmost_is_self, frontmost_window, cursor) = {
        let primary_height = primary_mon
            .as_ref()
            .filter(|p| p.scale_factor().is_finite() && p.scale_factor() > 0.0)
            .map(|p| f64::from(p.size().height) / p.scale_factor());
        let signals = crate::companion_macos::active_display_signals(primary_height);
        let frontmost_window = signals.frontmost_window.map(|r| MonitorBounds {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        });
        (signals.frontmost_is_self, frontmost_window, signals.cursor)
    };
    #[cfg(not(target_os = "macos"))]
    let (frontmost_is_self, frontmost_window, cursor) = {
        let cursor = handle.cursor_position().ok().map(|pos| (pos.x, pos.y));
        (false, None, cursor)
    };

    let main_visible = main_window
        .as_ref()
        .and_then(|main| main.is_visible().ok())
        .unwrap_or(false);
    let main_focused = main_window
        .as_ref()
        .and_then(|main| main.is_focused().ok())
        .unwrap_or(false);

    let bounds: Vec<MonitorBounds> = monitors.iter().map(monitor_bounds).collect();
    let hint = ActiveDisplayHint {
        frontmost_is_self,
        frontmost_window,
        cursor,
        main_monitor: find_index(main_mon.as_ref()),
        main_visible,
        main_focused,
        companion_monitor: find_index(companion_mon.as_ref()),
        primary_monitor: find_index(primary_mon.as_ref()),
    };
    select_monitor_index(&bounds, &hint)
        .and_then(|idx| monitors.into_iter().nth(idx))
        .or(main_mon)
        .or(companion_mon)
        .or(primary_mon)
}

#[cfg(target_os = "macos")]
fn show_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    crate::companion_macos::show(window).or_else(|()| window.show())
}

/// Windows activates a window that tao shows, so the companion is shown and
/// hidden without tao there; see `companion_windows`.
#[cfg(windows)]
fn show_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    crate::companion_windows::show(window)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn show_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.show()
}

#[cfg(windows)]
fn hide_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    crate::companion_windows::hide(window)
}

#[cfg(not(windows))]
fn hide_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.hide()
}

#[cfg(target_os = "macos")]
fn ensure_front(window: &tauri::WebviewWindow) {
    crate::companion_macos::ensure_front(window);
}

#[cfg(not(target_os = "macos"))]
fn ensure_front(_: &tauri::WebviewWindow) {}

/// Moves and resizes the companion as one change on macOS, so no
/// transitional frame exists between them.
#[cfg(target_os = "macos")]
fn set_frame(window: &tauri::WebviewWindow, frame: Frame, scale: f64) -> tauri::Result<()> {
    crate::companion_macos::set_frame(window, (frame.x, frame.y, frame.width, frame.height), scale)
        .or_else(|()| set_frame_in_steps(window, frame))
}

#[cfg(not(target_os = "macos"))]
fn set_frame(window: &tauri::WebviewWindow, frame: Frame, _: f64) -> tauri::Result<()> {
    set_frame_in_steps(window, frame)
}

/// Move before the resize so a window that is about to get wider is never
/// off the display's edge in between, and again after it, because a resize
/// keeps the bottom edge in place.
fn set_frame_in_steps(window: &tauri::WebviewWindow, frame: Frame) -> tauri::Result<()> {
    window
        .set_position(PhysicalPosition::new(frame.x, frame.y))
        .and_then(|_| window.set_size(PhysicalSize::new(frame.width, frame.height)))
        .and_then(|_| window.set_position(PhysicalPosition::new(frame.x, frame.y)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Engine, Response};

    #[test]
    fn a_cue_that_goes_keeps_the_window_until_its_fold_has_played() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let showing = |mode| Placement {
            applied: Some((mode, None)),
            ..Placement::default()
        };

        // The cue goes and the bar is next: wait out the leaving animation.
        let mut placement = showing(Mode::Question);
        assert_eq!(
            placement.leave_wait(Mode::Compact, at(0), false),
            Some(Duration::from_millis(LEAVE_MS))
        );
        assert_eq!(
            placement.leave_wait(Mode::Compact, at(100), false),
            Some(Duration::from_millis(LEAVE_MS - 100))
        );
        assert_eq!(
            placement.leave_wait(Mode::Compact, at(LEAVE_MS), false),
            None
        );
        assert!(placement.leaving.is_none());

        // Reduced motion plays no fold, so the window returns at once.
        let mut placement = showing(Mode::Question);
        assert_eq!(placement.leave_wait(Mode::Compact, at(0), true), None);

        // Hiding the companion, or having had no cue, waits for nothing.
        assert_eq!(
            showing(Mode::Question).leave_wait(Mode::Hidden, at(0), false),
            None
        );
        assert_eq!(
            showing(Mode::Compact).leave_wait(Mode::Compact, at(0), false),
            None
        );
        assert_eq!(
            Placement::default().leave_wait(Mode::Compact, at(0), false),
            None
        );

        // Another cue arriving during the wait cancels it; the next one to
        // go starts a full wait of its own.
        let mut placement = showing(Mode::Question);
        assert!(placement.leave_wait(Mode::Compact, at(0), false).is_some());
        assert_eq!(placement.leave_wait(Mode::Question, at(50), false), None);
        assert_eq!(
            placement.leave_wait(Mode::Compact, at(150), false),
            Some(Duration::from_millis(LEAVE_MS))
        );
    }

    #[test]
    fn a_call_starting_offer_shows_the_companion_with_no_session_unless_it_is_hidden() {
        let mut engine = Engine::default();
        let mut snapshot = engine.cue_snapshot();
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Off),
            Mode::Hidden
        );
        snapshot.call_prompt = Some(crate::call_prompt::Prompt {
            application: Some("Fictional Call".into()),
            kind: Some(crate::call_prompt::Kind::Meeting),
            id: 1,
        });
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Off),
            Mode::Prompt
        );
        let compact = frame(
            (0, 0),
            (1600, 1000),
            1.0,
            Mode::Prompt,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
        );
        let large = frame(
            (0, 0),
            (1600, 1000),
            1.0,
            Mode::Prompt,
            CompanionPosition::BottomRight,
            QuestionSize::Large,
        );
        assert_eq!((compact.width, compact.height), (320, 160));
        assert_eq!((large.width, large.height), (320, 204));
        // The person hid the companion: the offer does not bring it back.
        engine.set_overlay(false);
        let mut hidden = engine.cue_snapshot();
        hidden.call_prompt = snapshot.call_prompt.clone();
        assert_eq!(
            Mode::for_snapshot(&hidden, MicrophoneStatus::Off),
            Mode::Hidden
        );
    }

    #[test]
    fn a_calendar_prompt_shows_the_companion_with_no_session_unless_it_is_hidden() {
        let mut engine = Engine::default();
        let mut snapshot = engine.cue_snapshot();
        snapshot.calendar_prompt = Some(crate::calendar::Prompt {
            id: 1,
            title: "Weekly Design Sync".into(),
            minutes_until_start: 2,
        });
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Off),
            Mode::Question
        );
        engine.set_overlay(false);
        let mut hidden = engine.cue_snapshot();
        hidden.calendar_prompt = snapshot.calendar_prompt.clone();
        assert_eq!(
            Mode::for_snapshot(&hidden, MicrophoneStatus::Off),
            Mode::Hidden
        );
    }

    #[test]
    fn a_call_end_prompt_keeps_the_companion_open_unless_hidden() {
        let mut engine = Engine::live();
        engine.start().unwrap();
        let mut snapshot = engine.cue_snapshot();
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Listening),
            Mode::Compact
        );
        snapshot.call_end_prompt = Some(crate::call_prompt::CallEndPrompt {
            id: 1,
            reason: crate::call_prompt::CallEndReason::CallEnded,
            auto_save_minutes: 10,
            cannot_save: false,
        });
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Listening),
            Mode::Question
        );
        snapshot.overlay_enabled = false;
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Listening),
            Mode::Hidden
        );
    }

    #[test]
    fn an_end_prompt_keeps_the_companion_open_unless_hidden() {
        let mut engine = Engine::live();
        engine.start().unwrap();
        engine.end();
        let mut snapshot = engine.cue_snapshot();
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Off),
            Mode::Hidden
        );
        snapshot.end_prompt = Some(crate::engine::EndPrompt {
            session: 1,
            state: crate::engine::EndPromptState::Saved,
            transcript_lines: 3,
            has_notes: true,
            error: None,
        });
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Off),
            Mode::Question
        );
        snapshot.overlay_enabled = false;
        assert_eq!(
            Mode::for_snapshot(&snapshot, MicrophoneStatus::Off),
            Mode::Hidden
        );
    }

    #[test]
    fn companion_follows_session_and_question_lifecycle() {
        let mut engine = Engine::fictional();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Hidden
        );
        engine.start().unwrap();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Compact
        );
        engine.advance(8_200);
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Question
        );
        engine.pause().unwrap();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Question
        );
        engine.resume().unwrap();
        let id = engine.state.cue.as_ref().unwrap().id.clone();
        engine.respond(&id, Response::Dismiss).unwrap();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Compact
        );
        engine.set_overlay(false);
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Hidden
        );
        engine.set_overlay(true);
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Compact
        );
        engine.end();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Hidden
        );
    }

    #[test]
    fn a_cue_keeps_the_bars_width_on_every_display() {
        let width = |area: (u32, u32), scale: f64, mode| {
            frame(
                (0, 0),
                area,
                scale,
                mode,
                CompanionPosition::BottomRight,
                QuestionSize::Standard,
            )
            .width
        };
        // One width on every display: the bar's, in physical pixels.
        assert_eq!(width((1024, 768), 1.0, Mode::Question), 320);
        assert_eq!(width((2880, 1800), 2.0, Mode::Question), 640);
        assert_eq!(width((2560, 1440), 1.0, Mode::Question), 320);
        assert_eq!(width((5120, 2880), 2.0, Mode::Question), 640);
        assert_eq!(width((1708, 960), 1.25, Mode::Question), 400);
        assert_eq!(width((2560, 1440), 1.0, Mode::Compact), 320);
        // Nothing exceeds the display.
        assert_eq!(width((300, 200), 1.0, Mode::Question), 260);
    }

    #[test]
    fn a_preset_keeps_the_bar_on_the_edge_that_stays_put_when_a_cue_grows() {
        // The default preset grows upward from its bottom edge, the rest
        // downward from their top.
        assert_eq!(preset_edge(CompanionPosition::BottomRight), Edge::Bottom);
        for position in [
            CompanionPosition::TopLeft,
            CompanionPosition::TopCenter,
            CompanionPosition::TopRight,
        ] {
            assert_eq!(preset_edge(position), Edge::Top);
        }
        // The page's names for them.
        assert_eq!((Edge::Top.name(), Edge::Bottom.name()), ("top", "bottom"));
        // And the frames agree.
        let mut placement = Placement::default();
        let (bar, _) = show(&mut placement, Mode::Compact, DESK);
        let (cue, edge) = show(&mut placement, Mode::Question, DESK);
        assert_eq!(edge, Edge::Bottom);
        assert_eq!(bar.y + bar.height as i32, cue.y + cue.height as i32);
    }

    /// A made-up 1600 by 1000 display with a 25-pixel menu bar.
    const DESK: Display = Display {
        position: (0, 0),
        origin: (0, 25),
        area: (1600, 975),
        scale: 1.0,
    };
    /// A smaller one to its left, at twice the scale.
    const SIDE: Display = Display {
        position: (-2400, -100),
        origin: (-2400, -100),
        area: (2400, 1400),
        scale: 2.0,
    };

    /// What `refresh` does with a mode, without a window.
    fn show(placement: &mut Placement, mode: Mode, on: Display) -> (Frame, Edge) {
        let (frame, edge) = placement.layout(
            mode,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
            on,
        );
        placement.applied = Some((mode, Some(frame)));
        placement.edge = Some(edge);
        placement.display = Some(on.position);
        (frame, edge)
    }

    /// The person drags the window to a corner and lets go.
    fn drag_to(placement: &mut Placement, corner: (i32, i32), on: Display) -> bool {
        let frame = placement.applied.unwrap().1.unwrap();
        placement.pick_up(Some((frame.x, frame.y)), Instant::now());
        let hand = placement.hand.take().unwrap();
        let (x, y) = corner;
        placement.put_down(hand, Frame { x, y, ..frame }, on, &[DESK, SIDE])
    }

    fn bar_after(frame: Frame, edge: Edge) -> (i32, i32) {
        bar_in(frame, edge, 1.0)
    }

    #[test]
    fn a_card_opens_away_from_the_nearer_end_of_the_display_and_the_bar_stays() {
        for (corner, opens) in [
            ((300, 40), Edge::Top),
            ((300, 400), Edge::Top),
            ((300, 600), Edge::Bottom),
            ((300, 900), Edge::Bottom),
        ] {
            let mut placement = Placement::default();
            show(&mut placement, Mode::Compact, DESK);
            assert!(drag_to(&mut placement, corner, DESK));
            // Every card, and the bar between them, leaves the bar where the
            // person put it.
            for mode in [
                Mode::Compact,
                Mode::Question,
                Mode::Compact,
                Mode::ListPeek { tall: true },
                Mode::Question,
            ] {
                let (frame, edge) = show(&mut placement, mode, DESK);
                assert_eq!(edge, opens, "{corner:?}");
                assert_eq!(bar_after(frame, edge), corner, "{mode:?}");
                assert!(DESK.holds(frame));
            }
        }
    }

    #[test]
    fn a_card_open_when_it_is_put_down_stays_exactly_there() {
        let mut placement = Placement::default();
        show(&mut placement, Mode::Compact, DESK);
        drag_to(&mut placement, (300, 40), DESK);
        show(&mut placement, Mode::Question, DESK);
        // Carried by its card to the lower part, with room for the card.
        assert!(drag_to(&mut placement, (500, 700), DESK));
        let (held, edge) = show(&mut placement, Mode::Question, DESK);
        assert_eq!((held.x, held.y, edge), (500, 700, Edge::Top));
        // The card goes and the bar has not moved; the next card opens up.
        let (bar, edge) = show(&mut placement, Mode::Compact, DESK);
        assert_eq!((bar.x, bar.y, edge), (500, 700, Edge::Bottom));
        let (next, edge) = show(&mut placement, Mode::Question, DESK);
        assert_eq!(bar_after(next, edge), (500, 700));
        assert_eq!(edge, Edge::Bottom);

        // Put down with the card hanging off the display, the card goes to
        // the other side of the bar rather than pushing it.
        let mut placement = Placement::default();
        show(&mut placement, Mode::Compact, DESK);
        drag_to(&mut placement, (300, 40), DESK);
        show(&mut placement, Mode::Question, DESK);
        assert!(drag_to(&mut placement, (500, 850), DESK));
        let (frame, edge) = show(&mut placement, Mode::Question, DESK);
        assert_eq!((bar_after(frame, edge), edge), ((500, 850), Edge::Bottom));
        assert!(DESK.holds(frame));
    }

    #[test]
    fn a_companion_put_off_the_display_or_on_one_that_is_gone_is_pulled_back() {
        for corner in [(2000, -50), (-900, 500), (1500, 3000)] {
            let mut placement = Placement::default();
            show(&mut placement, Mode::Compact, DESK);
            assert!(drag_to(&mut placement, corner, DESK));
            for mode in [Mode::Compact, Mode::Question] {
                assert!(DESK.holds(show(&mut placement, mode, DESK).0), "{corner:?}");
            }
        }
        // Dragged off an edge from where it already was: the pull-back is a
        // change to apply, not the frame the app believes it has.
        let mut placement = Placement::default();
        let (rest, _) = show(&mut placement, Mode::Compact, DESK);
        drag_to(&mut placement, (3000, 3000), DESK);
        drag_to(&mut placement, (rest.x, rest.y + 500), DESK);
        let applied = placement.applied;
        let (frame, _) = show(&mut placement, Mode::Compact, DESK);
        assert!(should_apply(applied, Mode::Compact, Some(frame), true));

        // On the display to the left, which then goes or shrinks.
        let mut placement = Placement::default();
        show(&mut placement, Mode::Compact, SIDE);
        assert!(drag_to(&mut placement, (-700, 1000), SIDE));
        let place = placement.dragged.unwrap();
        assert_eq!(display_of(place, &[DESK, SIDE]), Some(1));
        assert_eq!(display_of(place, &[DESK]), None);
        assert!(DESK.holds(show(&mut placement, Mode::Question, DESK).0));
        let shrunk = Display {
            area: (1200, 700),
            ..SIDE
        };
        assert_eq!(display_of(place, &[DESK, shrunk]), Some(1));
        assert!(shrunk.holds(show(&mut placement, Mode::Question, shrunk).0));
        // Its place there is not forgotten while it is away.
        assert_eq!(placement.dragged, Some(place));
    }

    #[test]
    fn a_place_saved_by_an_earlier_version_still_loads() {
        // Only the window's corner was saved, and the bar was always at its
        // top, so the corner is the bar's.
        let place = |bar| Place { bar, display: None };
        assert_eq!(display_of(place((300, 850)), &[DESK, SIDE]), Some(0));
        assert_eq!(display_of(place((-900, 400)), &[DESK, SIDE]), Some(1));
        assert_eq!(display_of(place((9000, 400)), &[DESK, SIDE]), None);
        let mut placement = Placement {
            dragged: Some(place((300, 850))),
            ..Placement::default()
        };
        let (frame, edge) = show(&mut placement, Mode::Question, DESK);
        assert_eq!((bar_after(frame, edge), edge), ((300, 850), Edge::Bottom));
    }

    #[test]
    fn a_restart_and_a_preset_treat_a_place_as_the_person_expects() {
        let mut before = Placement::default();
        show(&mut before, Mode::Compact, DESK);
        drag_to(&mut before, (420, 640), DESK);
        // A restart has only what was saved.
        let mut after = Placement {
            dragged: before.dragged,
            ..Placement::default()
        };
        for mode in [Mode::Compact, Mode::Question] {
            assert_eq!(show(&mut after, mode, DESK), show(&mut before, mode, DESK));
        }
        // A preset puts it back, open card or not.
        after.dragged = None;
        let mut preset = Placement::default();
        assert_eq!(
            show(&mut after, Mode::Question, DESK),
            show(&mut preset, Mode::Question, DESK)
        );
    }

    #[test]
    fn a_companion_is_held_until_the_button_is_up_and_it_has_stopped() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut placement = Placement::default();
        show(&mut placement, Mode::Compact, DESK);
        placement.expected = Some(((9, 9), start));
        placement.pick_up(Some((10, 10)), start);
        // Moves during the drag are neither a second drag nor the app's own.
        assert!(!placement.note_move((9, 9), at(900)));
        assert!(!placement.note_move((200, 200), at(1_000)));
        // Held for as long as the button is, moving or not.
        assert!(placement.let_go(Some(true), at(1_010)).is_none());
        assert!(placement.let_go(Some(true), at(60_000)).is_none());
        // Nothing resizes it meanwhile: not a cue that comes or goes, not the
        // check made every second, not hiding.
        for mode in [Mode::Question, Mode::Compact, Mode::Hidden] {
            assert_eq!(placement.next_step(mode, at(60_000), true), Step::Held);
        }
        // A last move that arrives with the button up is waited for.
        assert!(!placement.note_move((210, 200), at(60_010)));
        assert!(placement.let_go(Some(false), at(60_020)).is_none());
        assert!(placement
            .let_go(Some(false), at(60_010 + REST_MS))
            .is_some());
        assert_eq!(
            placement.next_step(Mode::Question, at(61_000), true),
            Step::Place
        );
    }

    #[test]
    fn a_press_that_moves_nothing_leaves_the_companion_at_its_preset() {
        let mut placement = Placement::default();
        let (frame, _) = show(&mut placement, Mode::Question, DESK);
        assert!(!drag_to(&mut placement, (frame.x, frame.y), DESK));
        assert_eq!(placement.dragged, None);
        assert_eq!(show(&mut placement, Mode::Question, DESK).0, frame);
    }

    #[test]
    fn a_cue_that_comes_or_goes_during_a_drag_waits_for_the_drop() {
        let mut placement = Placement::default();
        show(&mut placement, Mode::Compact, DESK);
        // The cue came while the bar was held: the window was still the bar.
        assert!(drag_to(&mut placement, (300, 800), DESK));
        let (frame, edge) = show(&mut placement, Mode::Question, DESK);
        assert_eq!((bar_after(frame, edge), edge), ((300, 800), Edge::Bottom));
        // It went while its card was held: the bar is where the card had it,
        // and the card still folds away first.
        assert!(drag_to(&mut placement, (300, 500), DESK));
        assert!(matches!(
            placement.next_step(Mode::Compact, Instant::now(), false),
            Step::Fold(_)
        ));
        let (bar, _) = show(&mut placement, Mode::Compact, DESK);
        assert_eq!((bar.x, bar.y), (300, 500 + 232 - 76));
    }

    #[test]
    fn a_move_the_system_makes_is_not_taken_for_the_persons_choice() {
        let start = Instant::now();
        let later = start + Duration::from_millis(2_000);
        let mut placement = Placement::default();
        let (frame, _) = show(&mut placement, Mode::Question, DESK);
        placement.expected = Some(((frame.x, frame.y), start));
        // A resize moves the corner first; then the move lands. Neither is a drag.
        assert!(!placement.note_move((frame.x, 904), start));
        assert!(!placement.note_move((frame.x, frame.y), start));
        // The window reporting the frame it already has is not one either.
        assert!(!placement.note_move((frame.x, frame.y), later));
        assert!(placement.hand.is_none());
        // A move the system refused does not swallow later ones for ever.
        placement.expected = Some(((0, 0), start));
        assert!(!placement.note_move((50, 50), start + Duration::from_millis(500)));
        assert!(placement.note_move((60, 60), later));
        // A window manager moved it: kept, like a drag, once it has stopped.
        assert!(placement.let_go(Some(false), later).is_none());
        let hand = placement
            .let_go(Some(false), later + Duration::from_millis(FOREIGN_REST_MS))
            .unwrap();
        let moved = Frame {
            x: 60,
            y: 60,
            ..frame
        };
        let mut unplugged = Placement {
            display: Some(SIDE.position),
            ..Placement::default()
        };
        assert!(placement.put_down(hand, moved, DESK, &[DESK]));
        // The system moved it off a display that was unplugged: not kept.
        assert!(!unplugged.put_down(hand, moved, DESK, &[DESK]));
        assert_eq!(unplugged.dragged, None);
    }

    #[test]
    fn a_held_or_answered_question_keeps_the_window_at_one_size() {
        let mut engine = Engine::fictional();
        engine.start().unwrap();
        engine.advance(37_000);
        let id = engine.state.cue.as_ref().unwrap().id.clone();
        let mode =
            |engine: &Engine| Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off);
        assert_eq!(mode(&engine), Mode::Question);
        engine.inspect_cue(&id).unwrap();
        assert_eq!(mode(&engine), Mode::Question);
        engine.advance(14_000); // The scenario agrees on Friday at 51 s.
        assert!(engine.state.cue.as_ref().unwrap().resolved_by.is_some());
        assert_eq!(mode(&engine), Mode::Question);
        let height = |size| {
            frame(
                (0, 0),
                (1600, 1000),
                1.0,
                Mode::Question,
                CompanionPosition::BottomRight,
                size,
            )
            .height
        };
        // One height for a cue; large text adds 44 px.
        assert_eq!(height(QuestionSize::Standard), 232);
        assert_eq!(height(QuestionSize::Large), 276);
    }

    #[test]
    fn microphone_keeps_companion_available_without_a_session_and_respects_hide() {
        let mut engine = Engine::fictional();
        for status in [
            MicrophoneStatus::Starting,
            MicrophoneStatus::Listening,
            MicrophoneStatus::Stopping,
            MicrophoneStatus::Error,
        ] {
            assert_eq!(
                Mode::for_snapshot(&engine.cue_snapshot(), status),
                Mode::Compact
            );
            engine.start().unwrap();
            engine.advance(8_200);
            assert_eq!(
                Mode::for_snapshot(&engine.cue_snapshot(), status),
                Mode::Question
            );
            engine.pause().unwrap();
            assert_eq!(
                Mode::for_snapshot(&engine.cue_snapshot(), status),
                Mode::Question
            );
            engine.end();
            assert_eq!(
                Mode::for_snapshot(&engine.cue_snapshot(), status),
                Mode::Compact
            );
            engine.set_overlay(false);
            assert_eq!(
                Mode::for_snapshot(&engine.cue_snapshot(), status),
                Mode::Hidden
            );
            engine.set_overlay(true);
        }
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Hidden
        );
    }

    #[test]
    fn expands_upward_above_the_dock_on_scaled_negative_origin_display() {
        let compact = frame(
            (-2560, 50),
            (2560, 1330),
            2.0,
            Mode::Compact,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
        );
        let question = frame(
            (-2560, 50),
            (2560, 1330),
            2.0,
            Mode::Question,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
        );
        assert_eq!(compact.x, -680);
        assert_eq!(compact.y, 1188);
        assert_eq!(question.width, compact.width);
        assert!(question.height > compact.height);
        assert_eq!(
            question.x + question.width as i32,
            compact.x + compact.width as i32
        );
        assert_eq!(
            question.y + question.height as i32,
            compact.y + compact.height as i32
        );
        assert_eq!(question.y + question.height as i32, 1340);
    }

    #[test]
    fn stays_inside_small_work_areas() {
        for (width, height) in [(320, 240), (1, 1), (1280, 720)] {
            for scale in [1.0, 1.5, 2.0] {
                let result = frame(
                    (40, -200),
                    (width, height),
                    scale,
                    Mode::Question,
                    CompanionPosition::BottomRight,
                    QuestionSize::Standard,
                );
                assert!(result.x >= 40 && result.y >= -200);
                assert!(result.x as i64 + i64::from(result.width) <= 40 + i64::from(width));
                assert!(result.y as i64 + i64::from(result.height) <= -200 + i64::from(height));
            }
        }
    }

    #[test]
    fn top_placements_keep_their_anchor_when_the_text_is_larger() {
        for position in [
            CompanionPosition::TopLeft,
            CompanionPosition::TopCenter,
            CompanionPosition::TopRight,
        ] {
            let question = frame(
                (-1600, -900),
                (1600, 860),
                1.0,
                Mode::Question,
                position,
                QuestionSize::Standard,
            );
            let large = frame(
                (-1600, -900),
                (1600, 860),
                1.0,
                Mode::Question,
                position,
                QuestionSize::Large,
            );
            assert_eq!(question.y, -880);
            assert_eq!(large.y, question.y);
            assert_eq!(large.x, question.x);
            assert!(large.height > question.height);
            if position == CompanionPosition::TopCenter {
                assert_eq!(question.x + question.width as i32 / 2, -800);
            }
        }
    }

    #[test]
    fn every_placement_clamps_a_large_text_cue_to_small_or_scaled_work_areas() {
        for position in [
            CompanionPosition::BottomRight,
            CompanionPosition::TopCenter,
            CompanionPosition::TopLeft,
            CompanionPosition::TopRight,
        ] {
            for area in [(1, 1), (280, 240), (1440, 850)] {
                for scale in [1.0, 2.0] {
                    let f = frame(
                        (-500, 40),
                        area,
                        scale,
                        Mode::Question,
                        position,
                        QuestionSize::Large,
                    );
                    assert!(f.x >= -500 && f.y >= 40);
                    assert!(i64::from(f.x) + i64::from(f.width) <= -500 + i64::from(area.0));
                    assert!(i64::from(f.y) + i64::from(f.height) <= 40 + i64::from(area.1));
                }
            }
        }
    }

    #[test]
    fn a_held_cue_stays_visible_after_playback_finishes() {
        let mut engine = Engine::fictional();
        engine.start().unwrap();
        engine.advance(8_000);
        engine.inspect_cue("1:s2").unwrap();
        engine.advance(200_000);
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Question
        );
        engine.respond("1:s2", Response::Dismiss).unwrap();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Hidden
        );
    }

    fn display(x: f64, y: f64, width: f64, height: f64) -> MonitorBounds {
        MonitorBounds {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn active_display_prefers_frontmost_call_window_over_notebook_display() {
        let builtin = display(0.0, 0.0, 1512.0, 982.0);
        let external = display(1512.0, 0.0, 1920.0, 1080.0);
        let monitors = [builtin, external];

        // Notebook is visible on the built-in display while a browser call runs
        // in the foreground on the external display; even with the pointer left
        // on the built-in display, the companion anchors to the call display.
        let hint = ActiveDisplayHint {
            frontmost_is_self: false,
            frontmost_window: Some(display(1560.0, 40.0, 1400.0, 900.0)),
            cursor: Some((400.0, 500.0)),
            main_monitor: Some(0),
            main_visible: true,
            main_focused: false,
            companion_monitor: Some(0),
            primary_monitor: Some(0),
        };
        assert_eq!(select_monitor_index(&monitors, &hint), Some(1));
    }

    #[test]
    fn active_display_picks_largest_overlap_and_negative_coordinate_displays() {
        let left = display(-2560.0, 0.0, 2560.0, 1440.0);
        let center = display(0.0, 0.0, 1512.0, 982.0);
        let above = display(0.0, -1080.0, 1920.0, 1080.0);
        let monitors = [center, left, above];

        // Window mostly on the left external display, slightly straddling center.
        let mostly_left = ActiveDisplayHint {
            frontmost_window: Some(display(-1200.0, 100.0, 1400.0, 800.0)),
            main_monitor: Some(0),
            main_visible: true,
            ..ActiveDisplayHint::default()
        };
        assert_eq!(select_monitor_index(&monitors, &mostly_left), Some(1));

        // Cursor on the upper display when frontmost app has no onscreen window.
        let cursor_above = ActiveDisplayHint {
            cursor: Some((600.0, -400.0)),
            main_monitor: Some(0),
            main_visible: true,
            ..ActiveDisplayHint::default()
        };
        assert_eq!(select_monitor_index(&monitors, &cursor_above), Some(2));
    }

    #[test]
    fn clicking_companion_or_hiding_notebook_keeps_companion_on_cursor_display() {
        let builtin = display(0.0, 0.0, 1512.0, 982.0);
        let external = display(1512.0, 0.0, 1920.0, 1080.0);
        let monitors = [builtin, external];

        // Notebook hidden in the menu bar on display 0; user clicked the
        // companion on display 1 so TalkQTE is briefly frontmost.
        let clicked_while_main_hidden = ActiveDisplayHint {
            frontmost_is_self: true,
            frontmost_window: None,
            cursor: Some((3100.0, 900.0)),
            main_monitor: Some(0),
            main_visible: false,
            main_focused: false,
            companion_monitor: Some(1),
            primary_monitor: Some(0),
        };
        assert_eq!(
            select_monitor_index(&monitors, &clicked_while_main_hidden),
            Some(1)
        );

        // Notebook visible and unfocused on display 0 while user interacts with
        // companion on display 1.
        let clicked_while_main_unfocused = ActiveDisplayHint {
            main_visible: true,
            main_focused: false,
            ..clicked_while_main_hidden
        };
        assert_eq!(
            select_monitor_index(&monitors, &clicked_while_main_unfocused),
            Some(1)
        );

        // User explicitly focused the notebook on display 0.
        let focused_notebook = ActiveDisplayHint {
            main_visible: true,
            main_focused: true,
            ..clicked_while_main_hidden
        };
        assert_eq!(select_monitor_index(&monitors, &focused_notebook), Some(0));
    }

    #[test]
    fn active_display_fallback_order_handles_missing_signals_and_empty_lists() {
        let monitors = [
            display(0.0, 0.0, 1440.0, 900.0),
            display(1440.0, 0.0, 1920.0, 1080.0),
        ];
        assert_eq!(
            select_monitor_index(&[], &ActiveDisplayHint::default()),
            None
        );
        // Visible notebook wins over stale companion/primary if no window/cursor.
        assert_eq!(
            select_monitor_index(
                &monitors,
                &ActiveDisplayHint {
                    main_monitor: Some(1),
                    main_visible: true,
                    companion_monitor: Some(0),
                    primary_monitor: Some(0),
                    ..ActiveDisplayHint::default()
                },
            ),
            Some(1)
        );
        // Hidden notebook falls back to companion, then main, then primary, then 0.
        assert_eq!(
            select_monitor_index(
                &monitors,
                &ActiveDisplayHint {
                    main_monitor: Some(0),
                    main_visible: false,
                    companion_monitor: Some(1),
                    primary_monitor: Some(0),
                    ..ActiveDisplayHint::default()
                },
            ),
            Some(1)
        );
        assert_eq!(
            select_monitor_index(
                &monitors,
                &ActiveDisplayHint {
                    primary_monitor: Some(1),
                    ..ActiveDisplayHint::default()
                },
            ),
            Some(1)
        );
        assert_eq!(
            select_monitor_index(&monitors, &ActiveDisplayHint::default()),
            Some(0)
        );
    }

    #[test]
    fn overlay_defaults_to_enabled_and_visible_modes_never_stay_silently_hidden() {
        let settings = crate::settings::Settings::default();
        assert!(settings.overlay_enabled);
        assert!(crate::settings::parse(b"{}").overlay_enabled);

        let mut engine = Engine::live();
        assert!(engine.cue_snapshot().overlay_enabled);

        // Call-starting offer -> Prompt -> live session -> Compact -> cue -> Hidden.
        let mut offer = engine.cue_snapshot();
        offer.call_prompt = Some(crate::call_prompt::Prompt {
            application: Some("Fictional Browser".into()),
            kind: Some(crate::call_prompt::Kind::Browser),
            id: 7,
        });
        assert_eq!(
            Mode::for_snapshot(&offer, MicrophoneStatus::Off),
            Mode::Prompt
        );

        engine.start().unwrap();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Listening),
            Mode::Compact
        );

        let prompt_frame = frame(
            (1512, 0),
            (1920, 1080),
            1.0,
            Mode::Prompt,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
        );
        // Matching cached state still re-applies if the native window is not visible.
        assert!(should_apply(
            Some((Mode::Prompt, Some(prompt_frame))),
            Mode::Prompt,
            Some(prompt_frame),
            false,
        ));
        assert!(!should_apply(
            Some((Mode::Prompt, Some(prompt_frame))),
            Mode::Prompt,
            Some(prompt_frame),
            true,
        ));
        // Hidden mode does not hide again once already hidden, but does if still visible.
        assert!(!should_apply(
            Some((Mode::Hidden, None)),
            Mode::Hidden,
            None,
            false,
        ));
        assert!(should_apply(
            Some((Mode::Hidden, None)),
            Mode::Hidden,
            None,
            true,
        ));

        engine.end();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Hidden
        );
    }

    #[test]
    fn transcript_peek_uses_the_question_size_closes_the_notes_peek_and_on_a_new_cue() {
        let mut engine = Engine::live();
        engine
            .update_notes("Fictional talking point for the garden tour.".into())
            .unwrap();
        engine.start().unwrap();
        engine.advance(4_000);
        let session = engine.session();
        engine
            .ingest(
                session,
                crate::engine::Segment {
                    end_ms: None,
                    id: "t1".into(),
                    at_ms: 1_000,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: "The fictional seedlings arrive on Tuesday.".into(),
                },
            )
            .unwrap();
        assert_eq!(engine.cue_snapshot().transcript_count, 1);

        // Opening it from the notes peek replaces that peek.
        engine.set_companion_notes_peek(true).unwrap();
        engine.set_companion_transcript_peek(true).unwrap();
        let open = engine.cue_snapshot();
        assert!(open.transcript_peek_open);
        assert!(!open.notes_peek_open);
        assert_eq!(open.transcript_peek.as_ref().map(Vec::len), Some(1));
        assert_eq!(
            Mode::for_snapshot(&open, MicrophoneStatus::Listening),
            Mode::TranscriptPeek
        );

        let default_std = frame_at(
            (0, 0),
            (1600, 1000),
            1.0,
            Mode::TranscriptPeek,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
            None,
            None,
        );
        let default_large = frame_at(
            (0, 0),
            (1600, 1000),
            1.0,
            Mode::TranscriptPeek,
            CompanionPosition::BottomRight,
            QuestionSize::Large,
            None,
            None,
        );
        assert_eq!((default_std.width, default_std.height), (320, 232));
        assert_eq!((default_large.width, default_large.height), (320, 276));

        // Explicit height grows upward cleanly from BottomRight and clamps cleanly.
        let tall = frame_at(
            (0, 0),
            (1600, 1000),
            1.0,
            Mode::TranscriptPeek,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
            None,
            Some(clamp_transcript_height(412.0, Some(960.0))),
        );
        assert_eq!((tall.width, tall.height), (320, 412));
        assert_eq!(
            tall.y + tall.height as i32,
            default_std.y + default_std.height as i32
        );
        assert_eq!(clamp_transcript_height(100.0, None), 232.0);
        assert_eq!(clamp_transcript_height(900.0, None), 520.0);
        assert_eq!(clamp_transcript_height(480.0, Some(360.0)), 360.0);
        assert_eq!(clamp_transcript_height(480.0, Some(180.0)), 180.0);
        let small_screen = frame_at(
            (0, 0),
            (1600, 400),
            1.0,
            Mode::TranscriptPeek,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
            None,
            Some(520.0),
        );
        assert_eq!(small_screen.height, 360);

        // Closing restores the resting bar.
        engine.set_companion_transcript_peek(false).unwrap();
        let closed = engine.cue_snapshot();
        assert!(!closed.transcript_peek_open);
        assert!(closed.transcript_peek.is_none());
        assert_eq!(
            Mode::for_snapshot(&closed, MicrophoneStatus::Listening),
            Mode::Compact
        );

        // A new cue closes it so the cue is never hidden behind lines.
        engine.set_companion_transcript_peek(true).unwrap();
        engine
            .ingest(
                session,
                crate::engine::Segment {
                    end_ms: None,
                    id: "t2".into(),
                    at_ms: 2_000,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: "Someone should send the checklist.".into(),
                },
            )
            .unwrap();
        let cue_snap = engine.cue_snapshot();
        assert!(cue_snap.cue.is_some());
        assert!(!cue_snap.transcript_peek_open);
        assert!(cue_snap.transcript_peek.is_none());

        // Not outside a running live session.
        let mut idle = Engine::default();
        assert!(idle.set_companion_transcript_peek(true).is_err());
    }

    #[test]
    fn dock_notes_peek_expands_and_restores_companion_window_height() {
        let mut engine = Engine::live();
        engine
            .update_notes("Fictional talking point for the garden tour.".into())
            .unwrap();
        engine.start().unwrap();
        engine.advance(2_000);

        // Resting live bar: compact 320x76.
        let resting = engine.cue_snapshot();
        assert!(resting.has_prepared_notes);
        assert!(!resting.notes_peek_open);
        assert_eq!(
            Mode::for_snapshot(&resting, MicrophoneStatus::Listening),
            Mode::Compact
        );
        let compact_frame = frame(
            (0, 0),
            (1440, 900),
            1.0,
            Mode::Compact,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
        );
        assert_eq!((compact_frame.width, compact_frame.height), (320, 76));

        // Opening peek expands to Question height (232 standard / 276 large) anchored at bottom.
        engine.set_companion_notes_peek(true).unwrap();
        let open_snap = engine.cue_snapshot();
        assert!(open_snap.notes_peek_open);
        assert_eq!(
            Mode::for_snapshot(&open_snap, MicrophoneStatus::Listening),
            Mode::Question
        );
        let standard_frame = frame(
            (0, 0),
            (1440, 900),
            1.0,
            Mode::Question,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
        );
        let large_frame = frame(
            (0, 0),
            (1440, 900),
            1.0,
            Mode::Question,
            CompanionPosition::BottomRight,
            QuestionSize::Large,
        );
        assert_eq!((standard_frame.width, standard_frame.height), (320, 232));
        assert_eq!((large_frame.width, large_frame.height), (320, 276));
        assert_eq!(
            standard_frame.y + standard_frame.height as i32,
            compact_frame.y + compact_frame.height as i32
        );

        // Closing peek restores Compact height.
        engine.set_companion_notes_peek(false).unwrap();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Listening),
            Mode::Compact
        );

        // New cue closes peek; dismissing the cue restores Compact height.
        engine.set_companion_notes_peek(true).unwrap();
        let session = engine.session();
        engine
            .ingest(
                session,
                crate::engine::Segment {
                    end_ms: None,
                    id: "l1".into(),
                    at_ms: 2_000,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: "Someone should send the checklist.".into(),
                },
            )
            .unwrap();
        let cue_snap = engine.cue_snapshot();
        assert!(!cue_snap.notes_peek_open);
        assert!(cue_snap.cue.is_some());
        assert_eq!(
            Mode::for_snapshot(&cue_snap, MicrophoneStatus::Listening),
            Mode::Question
        );
        let cue_id = cue_snap.cue.unwrap().id;
        engine
            .respond(&cue_id, crate::engine::Response::Dismiss)
            .unwrap();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Listening),
            Mode::Compact
        );

        // Hide companion closes peek so showing it again restores Compact height.
        engine.set_companion_notes_peek(true).unwrap();
        engine.set_overlay(false);
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Listening),
            Mode::Hidden
        );
        engine.set_overlay(true);
        assert!(!engine.cue_snapshot().notes_peek_open);
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Listening),
            Mode::Compact
        );

        // Stop live session closes peek immediately and restores Compact -> Hidden.
        engine.set_companion_notes_peek(true).unwrap();
        engine.begin_live_stop();
        assert!(!engine.cue_snapshot().notes_peek_open);
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Stopping),
            Mode::Compact
        );
        engine.end();
        assert_eq!(
            Mode::for_snapshot(&engine.cue_snapshot(), MicrophoneStatus::Off),
            Mode::Hidden
        );

        // Session replacement starts with peek closed in Compact mode.
        let mut replacement = Engine::live();
        replacement
            .update_notes("Fictional talking point for the garden tour.".into())
            .unwrap();
        replacement.start().unwrap();
        assert!(!replacement.cue_snapshot().notes_peek_open);
        assert_eq!(
            Mode::for_snapshot(&replacement.cue_snapshot(), MicrophoneStatus::Listening),
            Mode::Compact
        );
    }

    #[test]
    fn non_live_microphone_control_stays_compact_even_when_prompts_or_peeks_remain() {
        let mut ready = Engine::default().cue_snapshot();
        ready.call_prompt = Some(crate::call_prompt::Prompt {
            application: Some("Fictional Call".into()),
            kind: Some(crate::call_prompt::Kind::Meeting),
            id: 1,
        });
        ready.calendar_prompt = Some(crate::calendar::Prompt {
            id: 2,
            title: "Weekly Design Sync".into(),
            minutes_until_start: 1,
        });
        ready.end_prompt = Some(crate::engine::EndPrompt {
            session: 3,
            state: crate::engine::EndPromptState::Saved,
            transcript_lines: 2,
            has_notes: true,
            error: None,
        });
        ready.notes_peek_open = true;
        ready.has_prepared_notes = true;
        ready.transcript_peek_open = true;

        let mut ended_engine = Engine::live();
        ended_engine.start().unwrap();
        ended_engine.end();
        let mut ended = ended_engine.cue_snapshot();
        ended.call_prompt = ready.call_prompt.clone();
        ended.calendar_prompt = ready.calendar_prompt.clone();
        ended.end_prompt = ready.end_prompt.clone();
        ended.notes_peek_open = true;
        ended.has_prepared_notes = true;
        ended.transcript_peek_open = true;

        for snapshot in [&ready, &ended] {
            for mic in [
                MicrophoneStatus::Starting,
                MicrophoneStatus::Listening,
                MicrophoneStatus::Stopping,
                MicrophoneStatus::Error,
            ] {
                assert_eq!(Mode::for_snapshot(snapshot, mic), Mode::Compact);
            }
        }

        let compact = frame(
            (0, 0),
            (1440, 900),
            1.0,
            Mode::Compact,
            CompanionPosition::BottomRight,
            QuestionSize::Standard,
        );
        assert_eq!((compact.width, compact.height), (320, 76));

        // While running with no prepared notes, notes_peek_open never inflates to Question.
        let mut live_no_notes = Engine::live();
        live_no_notes.start().unwrap();
        let mut running_snap = live_no_notes.cue_snapshot();
        running_snap.notes_peek_open = true;
        running_snap.has_prepared_notes = false;
        assert_eq!(
            Mode::for_snapshot(&running_snap, MicrophoneStatus::Listening),
            Mode::Compact
        );

        // Once microphone is Off and no session is running, idle prompts still size as Prompt/Question.
        let mut idle_call = Engine::default().cue_snapshot();
        idle_call.call_prompt = ready.call_prompt.clone();
        assert_eq!(
            Mode::for_snapshot(&idle_call, MicrophoneStatus::Off),
            Mode::Prompt
        );
        let mut idle_cal = Engine::default().cue_snapshot();
        idle_cal.calendar_prompt = ready.calendar_prompt;
        assert_eq!(
            Mode::for_snapshot(&idle_cal, MicrophoneStatus::Off),
            Mode::Question
        );
    }
}
