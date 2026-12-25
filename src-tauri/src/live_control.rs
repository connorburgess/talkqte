//! Native startup ownership across model loading and microphone reservation.
//! No device or model is opened here; the same gates accept fictional loaders.
use crate::{carry_over, engine};
use crate::{Live, Runtime};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

const CANCELLED: &str = "Live session start was cancelled.";
const NOTHING_TO_RESUME: &str = "There is no ended meeting to resume.";

#[derive(Clone, Default)]
pub(crate) struct StartGate(Arc<Mutex<StartState>>);

#[derive(Default)]
struct StartState {
    current: Option<Arc<AtomicBool>>,
    // Retained after the loader exits, through capture and drain. A new
    // explicit start replaces it, so old Stop requests cannot cancel a retry.
    operation: Option<String>,
}

#[derive(Clone)]
pub(crate) struct StartGuard(Arc<AtomicBool>);

pub(crate) struct StartTicket {
    gate: StartGate,
    guard: StartGuard,
    operation: String,
    /// The capture sources the session will have; the microphone alone
    /// unless the start says otherwise.
    sources: engine::SessionSources,
    /// Optional explicit meeting title override from the notebook:
    /// `None` falls back to any pending/active calendar match;
    /// `Some(title)` uses that exact value (clearing pending/active matches).
    meeting_title: Option<Option<String>>,
    /// Continue the ended meeting instead of starting a new one.
    resume: Option<ResumeRequest>,
}

/// What a Resume this meeting start carries: the kept meeting as saved, if
/// the ended session was kept, and whether it keeps the application's name.
#[derive(Clone, Debug)]
pub(crate) struct ResumeRequest {
    /// Captured before loading the saved copy, even for an unsaved meeting.
    pub origin_session: u64,
    pub kept: Option<(String, crate::meeting_history::Content)>,
    pub include_application: bool,
}

impl StartGate {
    /// A live start holds the gate: loading, or cancelling.
    fn starting(&self) -> bool {
        self.0.lock().map_or(true, |state| state.current.is_some())
    }

    fn begin(&self) -> Result<StartTicket, String> {
        let mut current = self.0.lock().map_err(|_| "Live startup is unavailable.")?;
        if current.current.is_some() {
            return Err(
                "A live session is still starting or cancelling. Wait for it to finish.".into(),
            );
        }
        let flag = Arc::new(AtomicBool::new(false));
        let mut bytes = [0_u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| "Live startup is unavailable.")?;
        let operation: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        current.operation = Some(operation.clone());
        current.current = Some(flag.clone());
        Ok(StartTicket {
            gate: self.clone(),
            guard: StartGuard(flag),
            operation,
            sources: engine::SessionSources::microphone(),
            meeting_title: None,
            resume: None,
        })
    }

    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    pub(crate) fn try_control(&self) -> Option<(Option<String>, crate::engine::StartupState)> {
        use crate::engine::StartupState;
        let state = self.0.try_lock().ok()?;
        let phase = match &state.current {
            None => StartupState::Idle,
            Some(flag) if flag.load(Ordering::Acquire) => StartupState::Cancelling,
            Some(_) => StartupState::Loading,
        };
        Some((state.operation.clone(), phase))
    }

    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    #[cfg(test)]
    pub(crate) fn with_test_control_lock<R>(&self, action: impl FnOnce() -> R) -> R {
        let _held = self.0.lock().unwrap();
        action()
    }

    pub(crate) fn cancel(&self) {
        if let Ok(current) = self.0.lock() {
            if let Some(flag) = current.current.as_ref() {
                flag.store(true, Ordering::Release);
            }
        }
    }

    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    pub(crate) fn lab_stop_settled(&self) -> bool {
        self.0.try_lock().is_ok_and(|state| state.current.is_none())
    }

    pub(crate) fn control(&self) -> Result<(Option<String>, crate::engine::StartupState), String> {
        use crate::engine::StartupState;
        let state = self.0.lock().map_err(|_| "Live startup is unavailable.")?;
        let phase = match &state.current {
            None => StartupState::Idle,
            Some(flag) if flag.load(Ordering::Acquire) => StartupState::Cancelling,
            Some(_) => StartupState::Loading,
        };
        Ok((state.operation.clone(), phase))
    }

    fn accepts(&self, guard: &StartGuard) -> bool {
        self.0.lock().is_ok_and(|current| {
            current
                .current
                .as_ref()
                .is_some_and(|flag| Arc::ptr_eq(flag, &guard.0) && !flag.load(Ordering::Acquire))
        })
    }
}

impl StartTicket {
    /// The session this start installs has these capture sources. Its
    /// review names them, and an application can feed it only if they
    /// include that application.
    pub(crate) fn with_sources(mut self, sources: engine::SessionSources) -> Self {
        self.sources = sources;
        self
    }

    pub(crate) fn with_meeting_title(mut self, title: Option<Option<String>>) -> Self {
        self.meeting_title = title;
        self
    }

    /// This start continues the ended meeting (Resume this meeting).
    pub(crate) fn with_resume(mut self, resume: Option<ResumeRequest>) -> Self {
        self.resume = resume;
        self
    }

    pub(crate) fn check_cancelled(&self) -> Result<(), String> {
        if self.guard.0.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        Ok(())
    }

    pub(crate) fn guard(&self) -> StartGuard {
        self.guard.clone()
    }

    /// Move the ticket onto the loading worker. Cancelling an async waiter
    /// cannot release the reservation while its blocking loader still runs.
    pub(crate) fn load<T>(
        self,
        load: impl FnOnce() -> Result<T, String>,
    ) -> Result<(Self, T), String> {
        if !self.gate.accepts(&self.guard) {
            return Err(CANCELLED.into());
        }
        let loaded = load()?;
        if !self.gate.accepts(&self.guard) {
            return Err(CANCELLED.into());
        }
        Ok((self, loaded))
    }
}

impl Drop for StartTicket {
    fn drop(&mut self) {
        if let Ok(mut current) = self.gate.0.lock() {
            if current
                .current
                .as_ref()
                .is_some_and(|flag| Arc::ptr_eq(flag, &self.guard.0))
            {
                current.current = None;
            }
        }
    }
}

impl Runtime {
    pub(crate) fn begin_live_start(&mut self) -> Result<StartTicket, String> {
        self.check_live_start()?;
        self.live_start.begin()
    }

    /// A different meeting can start and end while Resume reads the saved
    /// copy, before the start gate protects this request.
    pub(crate) fn check_resume_origin(&self, resume: Option<&ResumeRequest>) -> Result<(), String> {
        if resume.is_some_and(|request| request.origin_session != self.engine.history_session()) {
            return Err("The meeting changed. Check the current meeting before resuming.".into());
        }
        Ok(())
    }

    /// A live session is starting, running or still finishing, so settings
    /// it was started with (the transcription language) must not change.
    pub(crate) fn live_session_open(&self) -> bool {
        self.live.is_some()
            || self.live_start.starting()
            || (self.engine.state.live
                && matches!(
                    self.engine.state.status,
                    engine::Status::Running | engine::Status::Paused
                ))
    }

    /// A live start holds the gate and its session is not running yet.
    pub(crate) fn live_session_starting(&self) -> bool {
        self.live.is_none()
            && self.live_start.starting()
            && !(self.engine.state.live
                && matches!(
                    self.engine.state.status,
                    engine::Status::Running | engine::Status::Paused
                ))
    }

    /// A live session is actively running and not stopping.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn live_session_running(&self) -> bool {
        self.engine.state.live
            && self.engine.state.status == engine::Status::Running
            && !self.engine.is_live_stopping()
    }

    fn check_live_start(&self) -> Result<(), String> {
        if self.engine.unsaved_continuation() {
            return Err(
                "Keep the new transcript or discard it in Notebook before starting.".into(),
            );
        }
        #[cfg(all(
            debug_assertions,
            target_os = "macos",
            feature = "native-audio-spike",
            feature = "lab-evaluator"
        ))]
        if crate::dev_stop::requested() {
            return Err(CANCELLED.into());
        }
        #[cfg(debug_assertions)]
        if let Some(refusal) = crate::dev_user_name::refusal() {
            return Err(refusal.into());
        }
        if self.live.is_some()
            || matches!(
                self.engine.state.status,
                engine::Status::Running | engine::Status::Paused
            )
        {
            return Err(if self.engine.state.live || self.live.is_some() {
                "A live session is already running."
            } else {
                "End the current session before starting a live session."
            }
            .into());
        }
        Ok(())
    }

    /// Whether an admitted start may still become the session: not cancelled,
    /// and nothing changed since that would refuse it.
    pub(crate) fn check_admitted_start(&self, ticket: &StartTicket) -> Result<(), String> {
        if !self.live_start.accepts(&ticket.guard) {
            return Err(CANCELLED.into());
        }
        self.check_live_start()?;
        self.check_resume_origin(ticket.resume.as_ref())
    }

    #[cfg(test)]
    pub(crate) fn install_live_start(&mut self, ticket: &StartTicket) -> Result<u64, String> {
        self.install_live_start_with(ticket, false)
    }

    pub(crate) fn install_live_start_with(
        &mut self,
        ticket: &StartTicket,
        auto_started: bool,
    ) -> Result<u64, String> {
        let next = crate::live_engine(&ticket.sources);
        self.install_live_start_engine(ticket, next, auto_started)
    }

    #[cfg(feature = "native-acceptance-host")]
    pub(crate) fn install_acceptance_start(
        &mut self,
        ticket: &StartTicket,
        next: engine::Engine,
    ) -> Result<u64, String> {
        self.install_live_start_engine(ticket, next, false)
    }

    fn install_live_start_engine(
        &mut self,
        ticket: &StartTicket,
        next: engine::Engine,
        auto_started: bool,
    ) -> Result<u64, String> {
        self.check_admitted_start(ticket)?;
        #[cfg(all(
            debug_assertions,
            target_os = "macos",
            feature = "native-audio-spike",
            feature = "lab-evaluator"
        ))]
        crate::lab_evaluator::cancel_active(crate::lab_evaluator::ControlReason::Replace);
        // A resumed start continues exactly the ended meeting it was asked
        // for, or does not start at all.
        let resumed = match &ticket.resume {
            Some(request) => Some(
                self.engine
                    .resume_point(request.kept.clone(), request.include_application)
                    .ok_or(NOTHING_TO_RESUME)?,
            ),
            None => None,
        };
        let mut engine = carry_over(&self.engine, next);
        // Any new session that does not start from a prepared meeting restores
        // the free working copy before capture starts so session type can
        // change cleanly while the engine is still Ready.
        if self.prepared.is_none() && resumed.is_none() {
            if let Some(free) = self.free_copy.take() {
                engine.open_text(&self.engine, free);
            }
        }
        let pending_window = self.pending_calendar_window.take();
        let active_window = self.calendar.active_window(None);
        let pending_title = self.pending_calendar_title.take();
        let active_title = self.calendar.take_active_title();
        // The agenda time check's meeting: the prepared Home agenda meeting,
        // else the one calendar event the prompt matched. The end captured
        // here is the one used, even if the event changes later.
        let calendar_window = match (&self.prepared, &pending_title) {
            (Some(selected), _) => Some((selected.start_epoch_s, selected.end_epoch_s)),
            (None, Some(_)) => pending_window,
            (None, None) => active_title.as_ref().and(active_window),
        };
        engine.set_meeting_window(
            calendar_window
                .and_then(|(start, end)| engine::MeetingWindow::from_epoch_s(start, end)),
        );
        let resolved_title = match &ticket.meeting_title {
            Some(explicit) => explicit.clone(),
            None => pending_title.or(active_title),
        };
        engine.set_meeting_title(resolved_title);
        engine.start()?;
        if let Some(resumed) = resumed {
            engine.continue_meeting(resumed);
            // The same meeting continues: its end and its one
            // focus-coverage card carry over.
            engine.continue_time_check(
                self.engine.meeting_window(),
                self.engine.focus_cards_shown(),
            );
        }
        engine.set_sources(ticket.sources.clone());
        engine.state.auto_started = auto_started;
        // The last session's meeting notes, if still being written, stop:
        // their result would belong to a session that is gone.
        self.engine.cancel_meeting_notes();
        #[cfg(all(
            debug_assertions,
            any(feature = "claude-cli", feature = "lab-evaluator"),
            feature = "native-audio-spike"
        ))]
        crate::dev_model::apply(&mut engine);
        self.export = None;
        self.end_prompt = None;
        self.call_prompt.clear_live();
        self.ended_source_session = None;
        self.processing_reviews.clear();
        self.engine = engine;
        // One-click live session start for own-key provider builds (Anthropic,
        // OpenAI, Gemini): reuse the single-use review/approval machinery
        // immediately so transcription and cue processing start with capture,
        // keeping all safety bounds and revocation intact. Lab and development
        // CLI backends keep their explicit review or launch-setting behavior.
        if !crate::settings::lab_run() && self.engine.is_own_key() {
            if let Ok(id) = self.processing_reviews.prepare(
                &self.engine,
                engine::ConversationScope::NewSpeechOnly,
                &[],
            ) {
                let _ = self.processing_reviews.approve(&mut self.engine, &id);
            }
        }
        self.last_tick = std::time::Instant::now();
        let session = self.engine.session();
        self.live = Some(Live {
            operation: Some(ticket.operation.clone()),
            session,
            microphone: None,
            runner: None,
            system_audio: None,
        });
        Ok(session)
    }

    pub(crate) fn reserve_live_microphone(
        &mut self,
        guard: &StartGuard,
        session: u64,
        generation: u64,
    ) -> bool {
        #[cfg(all(
            debug_assertions,
            target_os = "macos",
            feature = "native-audio-spike",
            feature = "lab-evaluator"
        ))]
        if crate::dev_stop::requested() || crate::dev_stop::source_only() {
            return false;
        }
        if !self.live_start.accepts(guard)
            || !self.engine.state.live
            || self.engine.session() != session
            || self.engine.state.status != engine::Status::Running
        {
            return false;
        }
        let Some(live) = self
            .live
            .as_mut()
            .filter(|live| live.session == session && live.microphone.is_none())
        else {
            return false;
        };
        live.microphone = Some(generation);
        true
    }

    /// The live session's microphone was refused, failed, disconnected, or
    /// stopped. A session that declared call audio waits while the call audio
    /// is still starting and, once attached, runs on with call audio alone
    /// (releasing the lost microphone start and any active microphone runner);
    /// otherwise it ends. Call under the runtime lock.
    pub(crate) fn microphone_lost(&mut self) -> MicrophoneLost {
        let call = self
            .live
            .as_ref()
            .and_then(|live| live.system_audio.as_ref())
            .map(crate::system_audio_tap::Handle::attachment);
        self.microphone_lost_with(call)
    }

    pub(crate) fn microphone_lost_with(
        &mut self,
        call: Option<crate::system_audio_tap::Attachment>,
    ) -> MicrophoneLost {
        use crate::system_audio_tap::Attachment;
        let Some(live) = self.live.as_ref() else {
            return MicrophoneLost::Ended(None);
        };
        let session = live.session;
        // The call audio this session declared beside the microphone, and
        // whether it is still to be heard.
        let call_declared = self.engine.session() == session
            && self.engine.state.sources.as_ref().is_some_and(|status| {
                status.sources.is_system_audio() && status.application_ended.is_none()
            });
        let never_captured = live.runner.is_none();
        match (call_declared, call) {
            // Not installed yet or still opening: the start installs it next,
            // or reports that call audio could not start.
            (true, None) if never_captured => MicrophoneLost::Waiting,
            (true, Some(Attachment::Starting)) => MicrophoneLost::Waiting,
            (true, Some(Attachment::Attached)) => {
                let code = if never_captured {
                    MICROPHONE_NOT_STARTED
                } else {
                    MICROPHONE_DISCONNECTED
                };
                let continued = self.engine.continue_without_microphone(
                    session,
                    code,
                    crate::transcription::cloud::review_sentence,
                );
                if continued {
                    let (microphone, runner) = self
                        .live
                        .as_mut()
                        .map(|live| (live.microphone.take(), live.runner.take()))
                        .unwrap_or((None, None));
                    MicrophoneLost::CallAudioOnly { microphone, runner }
                } else {
                    MicrophoneLost::Ended(self.take_live_for_stop())
                }
            }
            _ => MicrophoneLost::Ended(self.take_live_for_stop()),
        }
    }

    /// Call under the runtime lock BEFORE draining queued transcription.
    pub(crate) fn take_live_for_stop(&mut self) -> Option<Live> {
        #[cfg(all(
            debug_assertions,
            target_os = "macos",
            feature = "native-audio-spike",
            feature = "lab-evaluator"
        ))]
        crate::lab_evaluator::cancel_active(crate::lab_evaluator::ControlReason::Stop);
        self.live_start.cancel();
        self.retire_live_source();
        self.call_prompt.clear_live();
        self.processing_reviews.clear();
        self.engine.begin_live_stop();
        let live = self.live.take();
        #[cfg(all(
            debug_assertions,
            target_os = "macos",
            feature = "native-audio-spike",
            feature = "lab-evaluator"
        ))]
        if let Some(live) = &live {
            // Register before ownership escapes Runtime; an overlapping Stop
            // must still see this drain after `live` becomes None.
            self.lab_stop_drains.begin(
                live.session,
                live.microphone.is_none() && live.runner.is_none(),
            );
        }
        live
    }
}

/// Why a live session's microphone is not heard: it never started.
pub(crate) const MICROPHONE_NOT_STARTED: &str = "not_started";
/// Why a live session's microphone is not heard: it disconnected mid-session.
pub(crate) const MICROPHONE_DISCONNECTED: &str = "disconnected";

/// What became of a live session whose microphone was lost.
pub(crate) enum MicrophoneLost {
    /// The session ends; the caller finishes what was taken, if anything.
    Ended(Option<Live>),
    /// Its call audio is still starting; asked again on the next tick.
    Waiting,
    /// It runs on with its call audio alone; the caller releases the
    /// microphone start and stops its runner, if either was still held.
    CallAudioOnly {
        microphone: Option<u64>,
        runner: Option<crate::live::LiveSession>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{atomic::AtomicUsize, mpsc},
        thread,
        time::Duration,
    };

    #[test]
    fn stop_during_loading_prevents_install_and_blocks_an_overlapping_loader() {
        let runtime = Arc::new(Mutex::new(Runtime::default()));
        let ticket = runtime.lock().unwrap().begin_live_start().unwrap();
        let original_session = runtime.lock().unwrap().engine.session();
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let owner = runtime.clone();
        let task = thread::spawn(move || {
            let (ticket, ()) = ticket.load(|| {
                entered_tx.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                Ok(()) // Fictional loaded model; no device or inference.
            })?;
            owner.lock().unwrap().install_live_start(&ticket)
        });
        entered.recv_timeout(Duration::from_secs(2)).unwrap();
        {
            let mut runtime = runtime.lock().unwrap();
            assert!(runtime.begin_live_start().is_err(), "one load at a time");
            assert!(runtime.take_live_for_stop().is_none());
            assert!(
                runtime.take_live_for_stop().is_none(),
                "repeated Stop is safe"
            );
            assert!(
                runtime.begin_live_start().is_err(),
                "cancelled loader still owns resources"
            );
        }
        release.send(()).unwrap();
        assert_eq!(task.join().unwrap().unwrap_err(), CANCELLED);
        let mut runtime = runtime.lock().unwrap();
        assert!(runtime.live.is_none());
        assert_eq!(runtime.engine.session(), original_session);
        assert!(!runtime.engine.state.live);
        let retry = runtime.begin_live_start().unwrap();
        let (retry, ()) = retry.load(|| Ok(())).unwrap();
        assert!(runtime.install_live_start(&retry).is_ok());
    }

    #[test]
    fn cancellation_before_worker_start_skips_loading_and_releases_the_slot() {
        let mut runtime = Runtime::default();
        let ticket = runtime.begin_live_start().unwrap();
        runtime.take_live_for_stop();
        let calls = AtomicUsize::new(0);
        assert!(ticket
            .load(|| {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(runtime.begin_live_start().is_ok());
    }

    #[test]
    fn load_failure_and_worker_panic_release_start_for_explicit_retry() {
        let mut runtime = Runtime::default();
        let ticket = runtime.begin_live_start().unwrap();
        assert!(ticket
            .load(|| Err::<(), _>("Fictional load failure".into()))
            .is_err());
        let ticket = runtime.begin_live_start().unwrap();
        assert!(thread::spawn(
            move || ticket.load(|| -> Result<(), String> { panic!("fictional loader panic") })
        )
        .join()
        .is_err());
        assert!(runtime.live.is_none());
        let ticket = runtime.begin_live_start().unwrap();
        assert!(runtime.install_live_start(&ticket).is_ok());
    }

    #[test]
    fn foreign_or_cancelled_start_cannot_install_or_claim_a_new_session() {
        let mut runtime = Runtime::default();
        let mut other = Runtime::default();
        let foreign = other.begin_live_start().unwrap();
        assert!(runtime.install_live_start(&foreign).is_err());
        let old = runtime.begin_live_start().unwrap();
        let old_guard = old.guard();
        let old_session = runtime.install_live_start(&old).unwrap();
        assert!(runtime.take_live_for_stop().is_some());
        runtime.engine.end();
        assert!(runtime.install_live_start(&old).is_err());
        drop(old);
        let current = runtime.begin_live_start().unwrap();
        let session = runtime.install_live_start(&current).unwrap();
        assert_ne!(session, old_session);
        assert!(!runtime.reserve_live_microphone(&old_guard, session, 10));
        assert!(!runtime.reserve_live_microphone(&current.guard(), old_session, 10));
        assert!(runtime.reserve_live_microphone(&current.guard(), session, 11));
        assert_eq!(runtime.take_live_for_stop().unwrap().microphone, Some(11));
    }

    #[test]
    fn stop_revokes_processing_before_queued_transcript_drains() {
        use crate::cue_evaluator::{Cancellation, Evaluator, Failure, Request, Worker};
        struct Fictional(Arc<AtomicUsize>);
        impl Evaluator for Fictional {
            fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(Failure::EvaluatorUnavailable)
            }
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let processor = engine::ProcessorConfiguration::new(
            "fictional".into(),
            1,
            "fixture".into(),
            engine::ProcessingLocation::OnDevice,
            "fictional-policy".into(),
            engine::ProcessorDisclosure::new(
                "Fictional worker".into(),
                "Fictional in-memory test only.".into(),
            )
            .unwrap(),
        )
        .unwrap();
        let mut runtime = Runtime {
            engine: crate::engine::Engine::live_with_evaluator(
                Worker::start(Fictional(calls.clone()), Duration::from_secs(1)).unwrap(),
                processor,
            ),
            ..Runtime::default()
        };
        runtime.engine.start().unwrap();
        runtime
            .engine
            .update_notes("Keep this manual note.".into())
            .unwrap();
        let review = runtime
            .engine
            .review_processing(engine::ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        runtime.engine.approve_processing(review).unwrap();
        let old_review = runtime
            .engine
            .review_processing(engine::ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        let session = runtime.engine.session();
        runtime.live = Some(Live {
            operation: None,
            session,
            microphone: Some(12),
            runner: None,
            system_audio: None,
        });
        let live = runtime.take_live_for_stop().unwrap();
        assert_eq!(live.microphone, Some(12));
        assert!(!runtime.engine.has_processing_permission());
        assert_eq!(
            runtime.engine.approve_processing(old_review),
            Err(engine::ProcessingError::SessionInactive)
        );
        assert!(runtime.engine.is_live_stopping());
        assert!(runtime.engine.set_live_cues_paused(false).is_err());
        assert_eq!(
            runtime
                .engine
                .review_processing(engine::ConversationScope::NewSpeechOnly, &[])
                .unwrap_err(),
            engine::ProcessingError::SessionInactive
        );
        assert_eq!(
            runtime.engine.state.status,
            engine::Status::Running,
            "transcript can drain"
        );
        runtime.engine.advance(10);
        runtime
            .engine
            .ingest(
                session,
                engine::Segment {
                    end_ms: None,
                    id: "drained".into(),
                    at_ms: 10,
                    speaker: "Maya".into(),
                    speaker_id: None,
                    text: "Someone should take the checklist.".into(),
                },
            )
            .unwrap();
        assert_eq!(runtime.engine.state.transcript.len(), 1);
        assert_eq!(runtime.engine.state.notes, "Keep this manual note.");
        assert!(runtime.engine.state.cue.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(runtime
            .engine
            .evaluation_status()
            .is_some_and(|state| state == engine::EvaluationStatus::Idle));
    }

    fn processor_named(id: &str) -> engine::ProcessorConfiguration {
        engine::ProcessorConfiguration::new(
            id.into(),
            1,
            "fixture".into(),
            engine::ProcessingLocation::OnDevice,
            "fixture-policy".into(),
            engine::ProcessorDisclosure::new(
                "Fixture worker".into(),
                "Fixture in-memory test only.".into(),
            )
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn live_start_immediately_approves_processing_and_tracks_auto_started() {
        use crate::cue_evaluator::{Cancellation, Evaluator, Failure, Request, Worker};
        struct Dummy;
        impl Evaluator for Dummy {
            fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
                Err(Failure::EvaluatorUnavailable)
            }
        }
        let mut runtime = Runtime::default();
        let next = engine::Engine::live_with_evaluator(
            Worker::start(Dummy, Duration::from_secs(1)).unwrap(),
            processor_named("anthropic-api"),
        );
        let ticket = runtime.begin_live_start().unwrap();
        let session = runtime
            .install_live_start_engine(&ticket, next, true)
            .unwrap();
        assert_eq!(runtime.engine.session(), session);
        assert!(runtime.engine.has_processing_permission());
        assert!(runtime.engine.state.auto_started);
        assert!(runtime.engine.cue_snapshot().auto_started);
    }

    #[test]
    fn calendar_title_is_local_and_explicit_edits_or_clear_override_the_match() {
        for (explicit, expected) in [
            (None, Some("Fictional Planning")),
            (
                Some(Some("Fictional Review".to_string())),
                Some("Fictional Review"),
            ),
            (Some(None), None),
        ] {
            let mut runtime = Runtime {
                pending_calendar_title: Some("Fictional Planning".into()),
                ..Runtime::default()
            };
            let ticket = runtime
                .begin_live_start()
                .unwrap()
                .with_meeting_title(explicit);
            runtime
                .install_live_start_engine(&ticket, engine::Engine::live(), false)
                .unwrap();
            assert_eq!(runtime.engine.meeting_title(), expected);
            assert!(runtime.pending_calendar_title.is_none());
            let companion = serde_json::to_string(&runtime.engine.cue_snapshot()).unwrap();
            assert!(!companion.contains("Fictional"));
            assert!(!companion.contains("meetingTitle"));
        }
    }

    #[test]
    fn a_calendar_meetings_start_and_end_reach_the_session_and_nothing_else_does() {
        let (start, end) = (1_900_000_000, 1_900_003_600);
        let window = engine::MeetingWindow::from_epoch_s(start, end);
        // The event the calendar prompt matched.
        let mut runtime = Runtime {
            pending_calendar_title: Some("Fictional Planning".into()),
            pending_calendar_window: Some((start, end)),
            ..Runtime::default()
        };
        let ticket = runtime.begin_live_start().unwrap();
        runtime
            .install_live_start_engine(&ticket, engine::Engine::live(), false)
            .unwrap();
        assert_eq!(runtime.engine.meeting_window(), window);
        assert!(runtime.pending_calendar_window.is_none());
        // The prepared Home agenda meeting.
        let mut runtime = Runtime {
            prepared: Some(crate::prepared_meetings::Selected {
                key: "fictional-key".into(),
                start_epoch_s: start,
                end_epoch_s: end,
                series: None,
            }),
            ..Runtime::default()
        };
        let ticket = runtime.begin_live_start().unwrap();
        runtime
            .install_live_start_engine(&ticket, engine::Engine::live(), false)
            .unwrap();
        assert_eq!(runtime.engine.meeting_window(), window);
        let companion = serde_json::to_string(&runtime.engine.cue_snapshot()).unwrap();
        assert!(!companion.contains(&start.to_string()));
        // No calendar meeting: no end time.
        let mut runtime = Runtime::default();
        let ticket = runtime.begin_live_start().unwrap();
        runtime
            .install_live_start_engine(&ticket, engine::Engine::live(), false)
            .unwrap();
        assert_eq!(runtime.engine.meeting_window(), None);
    }

    #[test]
    fn lab_evaluator_keeps_explicit_manual_review_on_live_start() {
        use crate::cue_evaluator::{Cancellation, Evaluator, Failure, Request, Worker};
        struct Dummy;
        impl Evaluator for Dummy {
            fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
                Err(Failure::EvaluatorUnavailable)
            }
        }
        let mut runtime = Runtime::default();
        let next = engine::Engine::live_with_evaluator(
            Worker::start(Dummy, Duration::from_secs(1)).unwrap(),
            processor_named("lab-api"),
        );
        let ticket = runtime.begin_live_start().unwrap();
        let session = runtime
            .install_live_start_engine(&ticket, next, false)
            .unwrap();
        assert_eq!(runtime.engine.session(), session);
        assert!(!runtime.engine.has_processing_permission());
        assert!(!runtime.engine.state.auto_started);
    }

    #[test]
    fn new_and_resumed_sessions_show_the_dock_and_unpause_cues_but_hide_stays_local() {
        let mut runtime = Runtime::default();
        runtime.engine.set_overlay(false);
        let ticket = runtime.begin_live_start().unwrap();
        runtime
            .install_live_start_engine(&ticket, engine::Engine::live(), false)
            .unwrap();
        drop(ticket);
        assert!(runtime.engine.state.overlay_enabled);
        assert!(!runtime.engine.state.cues_paused);
        assert!(!runtime.engine.has_processing_permission());

        runtime.engine.set_live_cues_paused(true).unwrap();
        runtime.engine.set_overlay(false);
        runtime.engine.advance(1_000);
        assert!(!runtime.engine.state.overlay_enabled);
        assert!(runtime.engine.state.cues_paused);
        assert!(
            runtime.engine.start().is_err(),
            "running Start cannot undo Hide"
        );
        assert!(!runtime.engine.state.overlay_enabled);
        runtime.engine.set_overlay(true);
        assert!(runtime.engine.state.cues_paused, "Show is not Resume cues");
        runtime.engine.set_overlay(false);
        runtime.engine.state.transcript.push(engine::Segment {
            end_ms: None,
            id: "fictional-line".into(),
            at_ms: 1_000,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: "The fictional gate needs a latch.".into(),
        });
        // End through Runtime too: ending only the Engine leaves the live
        // operation reserved, which correctly blocks Resume admission.
        let stopped = runtime.take_live_for_stop().unwrap();
        assert!(stopped.microphone.is_none() && stopped.runner.is_none());
        assert!(stopped.system_audio.is_none());
        assert!(
            runtime.begin_live_start().is_err(),
            "Stop is still finishing"
        );
        assert!(runtime.engine.finish_live_stop(stopped.session));
        #[cfg(all(
            debug_assertions,
            target_os = "macos",
            feature = "native-audio-spike",
            feature = "lab-evaluator"
        ))]
        runtime.lab_stop_drains.acknowledge(stopped.session, true);
        assert!(!runtime.engine.state.overlay_enabled);
        let ticket = runtime
            .begin_live_start()
            .unwrap()
            .with_resume(Some(ResumeRequest {
                origin_session: runtime.engine.history_session(),
                kept: None,
                include_application: false,
            }));
        runtime
            .install_live_start_engine(&ticket, engine::Engine::live(), false)
            .unwrap();
        assert!(runtime.engine.state.overlay_enabled);
        assert!(!runtime.engine.state.cues_paused);
        assert!(!runtime.engine.has_processing_permission());
        assert_eq!(
            runtime
                .engine
                .meeting_so_far(false)
                .unwrap()
                .transcript
                .len(),
            1
        );
    }

    #[test]
    fn a_start_that_opens_the_free_copy_says_so_and_which_old_text_is_stored() {
        let text = |notes: &str, focus: &str| crate::WorkingCopy {
            notes: notes.into(),
            focus: vec![focus.into()],
            session_mode: Default::default(),
        };
        let ended = text("Confirm the fictional date.", "agree the launch plan");
        let free = text("My own note.", "water the greenhouse tomatoes");
        let start = |runtime: &mut Runtime| {
            let ticket = runtime.begin_live_start().unwrap();
            runtime.install_live_start(&ticket).unwrap()
        };
        let mut runtime = Runtime::default();
        let session = start(&mut runtime);
        assert_eq!(runtime.engine.state.text, 0, "nothing was replaced");
        let engine = &mut runtime.engine;
        engine.set_meeting_title(Some("Northwind launch".into()));
        engine.update_notes(ended.notes.clone()).unwrap();
        engine.set_focus(ended.focus.clone()).unwrap();
        engine.text_stored(
            Some("saved-1".into()),
            ended.notes.clone(),
            ended.focus.clone(),
        );
        engine
            .update_notes("A later fictional line.".into())
            .unwrap();
        let _ = runtime.take_live_for_stop();
        assert!(runtime.engine.finish_live_stop(session));

        runtime.free_copy = Some(free.clone());
        let session = start(&mut runtime);
        assert_eq!(crate::working_copy(&runtime.engine), free);
        assert_eq!(runtime.engine.state.text, 1);
        // A save sent for the old text comes too late; one for this does not.
        assert_eq!(
            runtime.engine.check_text(0),
            Err(engine::TEXT_REPLACED.into())
        );
        assert_eq!(runtime.engine.check_text(1), Ok(()));
        let shown = serde_json::to_value(&runtime.engine.state).unwrap();
        assert_eq!(
            shown["replaced"],
            serde_json::json!([{
                "title": "Northwind launch",
                "text": 1,
                "notes": ended.notes,
                "focus": ended.focus,
            }])
        );
        // The companion is told nothing of it.
        let companion = serde_json::to_value(runtime.cue_snapshot()).unwrap();
        for key in ["text", "replaced", "notes", "focus"] {
            assert!(companion.get(key).is_none(), "{key}");
        }

        // Only its own meeting's deletion, or Delete all, takes it away.
        runtime.engine.forget_stored_text(Some("saved-2"));
        assert_eq!(runtime.engine.state.replaced.len(), 1);
        let mut all = carry_over(&runtime.engine, engine::Engine::default());
        all.forget_stored_text(None);
        assert!(all.state.replaced.is_empty());
        // That still holds after another start has opened other text.
        let _ = runtime.take_live_for_stop();
        assert!(runtime.engine.finish_live_stop(session));
        runtime.free_copy = Some(ended);
        start(&mut runtime);
        runtime.engine.forget_stored_text(Some("saved-1"));
        let left: Vec<u64> = runtime
            .engine
            .state
            .replaced
            .iter()
            .map(|old| old.text)
            .collect();
        assert_eq!(left, [2]);
    }

    #[test]
    fn a_resumed_start_continues_the_ended_meeting_or_refuses_to_start() {
        let mut runtime = Runtime::default();
        // Nothing has ended: a resume start installs nothing.
        let ticket = runtime
            .begin_live_start()
            .unwrap()
            .with_resume(Some(ResumeRequest {
                origin_session: runtime.engine.history_session(),
                kept: None,
                include_application: false,
            }));
        assert_eq!(
            runtime.install_live_start(&ticket),
            Err(NOTHING_TO_RESUME.to_string())
        );
        drop(ticket);

        let mut ended = engine::Engine::live();
        ended.start().unwrap();
        ended.state.transcript.push(engine::Segment {
            end_ms: None,
            id: "t-1".into(),
            at_ms: 1_000,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: "The fictional gate needs a latch.".into(),
        });
        ended.set_meeting_title(Some("Fictional orchard planning".into()));
        ended.end();
        runtime.engine = ended;
        let before = runtime.engine.session();
        let ticket = runtime
            .begin_live_start()
            .unwrap()
            .with_resume(Some(ResumeRequest {
                origin_session: runtime.engine.history_session(),
                kept: None,
                include_application: false,
            }));
        let session = runtime.install_live_start(&ticket).unwrap();
        assert_ne!(session, before, "a new session, with its own review");
        assert_eq!(
            runtime.engine.meeting_title(),
            Some("Fictional orchard planning")
        );
        assert!(runtime.engine.state.transcript.is_empty());
        let so_far = runtime.engine.meeting_so_far(false).unwrap();
        assert_eq!(
            so_far.transcript[0].text,
            "The fictional gate needs a latch."
        );
        assert_eq!(so_far.gaps.len(), 1);
    }

    #[test]
    fn delayed_resume_cannot_bind_a_kept_topic_to_a_different_ended_session() {
        fn end_meeting(runtime: &mut Runtime, text: &str) -> u64 {
            let ticket = runtime.begin_live_start().unwrap();
            let session = runtime
                .install_live_start_engine(&ticket, engine::Engine::live(), false)
                .unwrap();
            drop(ticket);
            runtime.engine.advance(1_000);
            runtime
                .engine
                .ingest(
                    session,
                    engine::Segment {
                        id: "fictional-line".into(),
                        at_ms: 1_000,
                        end_ms: None,
                        speaker: "You".into(),
                        speaker_id: None,
                        text: text.into(),
                    },
                )
                .unwrap();
            let stopped = runtime.take_live_for_stop().unwrap();
            assert!(runtime.engine.finish_live_stop(stopped.session));
            #[cfg(all(
                debug_assertions,
                target_os = "macos",
                feature = "native-audio-spike",
                feature = "lab-evaluator"
            ))]
            runtime.lab_stop_drains.acknowledge(stopped.session, true);
            session
        }

        let mut runtime = Runtime::default();
        let a = end_meeting(&mut runtime, "The orchard crates arrive Friday.");
        // Model the saved copy returned by kept_content after A's closing topic settled.
        let mut saved = runtime.engine.keepable_meeting(false).unwrap();
        saved.live_list = Some(vec![crate::meeting_history::ListItem {
            section: crate::live_list::Section::Topic,
            text: "Orchard crates".into(),
            owner: None,
            due: None,
            state: crate::live_list::ItemState::Open,
            at_ms: 1_000,
            sources_at_ms: vec![1_000],
        }]);
        let request = ResumeRequest {
            origin_session: a,
            kept: Some(("fictional-orchard".into(), saved)),
            include_application: false,
        };

        assert!(runtime.check_resume_origin(Some(&request)).is_ok());
        // Another start and stop complete before Resume acquires the start gate.
        let b = end_meeting(&mut runtime, "The telescope needs a new lens.");
        assert_ne!(a, b);
        assert!(runtime.check_resume_origin(Some(&request)).is_err());
        let before = runtime.engine.keepable_meeting(false).unwrap();
        let ticket = runtime
            .begin_live_start()
            .unwrap()
            .with_resume(Some(request));
        let result = runtime.install_live_start_engine(&ticket, engine::Engine::live(), false);
        assert!(
            result.is_err(),
            "stale Resume installed {result:?} with parent {:?}",
            runtime.engine.resumed_kept()
        );
        assert_eq!(runtime.engine.history_session(), b);
        assert_eq!(runtime.engine.keepable_meeting(false), Some(before));
        assert!(runtime.live.is_none());
    }

    /// A running session that declared the microphone and the call audio,
    /// with a microphone start held and no capture yet.
    fn system_audio_session(engine: engine::Engine) -> (Runtime, u64) {
        let mut runtime = Runtime {
            engine,
            ..Runtime::default()
        };
        runtime.engine.start().unwrap();
        runtime
            .engine
            .set_sources(engine::SessionSources::system_audio());
        let session = runtime.engine.session();
        runtime.live = Some(Live {
            operation: None,
            session,
            microphone: Some(21),
            runner: None,
            system_audio: None,
        });
        (runtime, session)
    }

    #[test]
    fn a_microphone_that_never_started_leaves_the_session_on_call_audio_once_it_attached() {
        use crate::system_audio_tap::Attachment;
        let (mut runtime, session) = system_audio_session(engine::Engine::live());
        // While the call audio is still starting, nothing ends yet.
        assert!(matches!(
            runtime.microphone_lost_with(None),
            MicrophoneLost::Waiting
        ));
        assert!(matches!(
            runtime.microphone_lost_with(Some(Attachment::Starting)),
            MicrophoneLost::Waiting
        ));
        assert!(runtime.live.is_some());
        // The call audio started: the session runs on with it alone, and
        // the held microphone start is handed back for release.
        assert!(matches!(
            runtime.microphone_lost_with(Some(Attachment::Attached)),
            MicrophoneLost::CallAudioOnly {
                microphone: Some(21),
                runner: None,
            }
        ));
        let live = runtime.live.as_ref().expect("the session runs on");
        assert_eq!((live.session, live.microphone), (session, None));
        assert!(!runtime.engine.is_live_stopping());
        assert_eq!(runtime.engine.state.status, engine::Status::Running);
        let status = runtime.engine.state.sources.clone().unwrap();
        assert!(!status.sources.microphone);
        assert_eq!(
            status.sources.application.as_deref(),
            Some(engine::SYSTEM_AUDIO)
        );
        assert_eq!(
            status.microphone_unavailable.as_deref(),
            Some(MICROPHONE_NOT_STARTED)
        );
        let json = serde_json::to_value(&runtime.engine.state).unwrap();
        assert_eq!(json["sources"]["microphone"], false);
        assert_eq!(json["sources"]["microphoneUnavailable"], "not_started");
        // The call audio's lines are the call's, never the person's.
        runtime.engine.advance(10);
        runtime
            .engine
            .ingest_from(
                session,
                engine::LineOrigin::Application,
                engine::Segment {
                    end_ms: None,
                    id: "call".into(),
                    at_ms: 10,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: "Fictional Orchard ships on Friday.".into(),
                },
            )
            .unwrap();
        assert_eq!(runtime.engine.state.transcript[0].speaker, engine::THEM);
    }

    #[test]
    fn a_session_ends_when_neither_the_microphone_nor_the_call_audio_starts() {
        use crate::system_audio_tap::Attachment;
        // The tap reported it could not open.
        let (mut runtime, session) = system_audio_session(engine::Engine::live());
        let MicrophoneLost::Ended(Some(live)) =
            runtime.microphone_lost_with(Some(Attachment::Unavailable))
        else {
            panic!("the session ends");
        };
        assert_eq!((live.session, live.microphone), (session, Some(21)));
        assert!(runtime.live.is_none());
        assert!(runtime.engine.is_live_stopping());
        // The call audio said it ended before its handle was installed.
        let (mut runtime, session) = system_audio_session(engine::Engine::live());
        runtime.engine.application_ended(session, "not_started");
        assert!(matches!(
            runtime.microphone_lost_with(None),
            MicrophoneLost::Ended(Some(_))
        ));
        assert!(runtime.live.is_none());
        let status = runtime.engine.state.sources.clone().unwrap();
        assert!(status.sources.microphone);
        assert_eq!(status.microphone_unavailable, None);
    }

    #[test]
    fn a_session_without_call_audio_still_ends_when_its_microphone_is_lost() {
        use crate::system_audio_tap::Attachment;
        let mut runtime = Runtime {
            engine: engine::Engine::live(),
            ..Runtime::default()
        };
        runtime.engine.start().unwrap();
        runtime
            .engine
            .set_sources(engine::SessionSources::microphone());
        runtime.live = Some(Live {
            operation: None,
            session: runtime.engine.session(),
            microphone: Some(5),
            runner: None,
            system_audio: None,
        });
        assert!(matches!(
            runtime.microphone_lost_with(Some(Attachment::Attached)),
            MicrophoneLost::Ended(Some(_))
        ));
        assert!(runtime.engine.is_live_stopping());
    }

    #[test]
    fn a_microphone_that_starts_beside_failed_call_audio_keeps_the_session_on_the_microphone() {
        // Today's fallback, unchanged: the call audio did not start, the
        // microphone captures, and the session runs on with it alone.
        let (mut runtime, session) = system_audio_session(engine::Engine::live());
        runtime.engine.application_ended(session, "not_started");
        assert_eq!(runtime.engine.state.status, engine::Status::Running);
        assert!(!runtime.engine.is_live_stopping());
        let status = runtime.engine.state.sources.clone().unwrap();
        assert!(status.sources.microphone);
        assert_eq!(status.application_ended.as_deref(), Some("not_started"));
        assert_eq!(status.microphone_unavailable, None);
        // The microphone was never lost, so it is never released.
        assert_eq!(runtime.live.as_ref().unwrap().microphone, Some(21));
        // And the call audio it lost can no longer carry the session.
        assert!(!runtime.engine.continue_without_microphone(
            session,
            MICROPHONE_NOT_STARTED,
            |_| None
        ));
    }

    #[test]
    fn the_review_names_only_the_call_audio_once_the_microphone_did_not_start() {
        use crate::cue_evaluator::{Cancellation, Evaluator, Failure, Request, Worker};
        struct Fictional;
        impl Evaluator for Fictional {
            fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
                Err(Failure::EvaluatorUnavailable)
            }
        }
        const BOTH: &str = "Audio: your microphone and the call audio.";
        const CALL: &str = "Audio: the call audio, not your microphone.";
        let review = |sources: &engine::SessionSources| {
            Some(if sources.microphone { BOTH } else { CALL }.to_string())
        };
        let processor = || {
            engine::ProcessorConfiguration::new(
                "fictional".into(),
                1,
                "fixture".into(),
                engine::ProcessingLocation::OnDevice,
                "fictional-policy".into(),
                engine::ProcessorDisclosure::new(
                    "Fictional worker".into(),
                    format!("Fictional in-memory test only. {BOTH}"),
                )
                .unwrap(),
            )
            .unwrap()
        };
        let engine = || {
            engine::Engine::live_with_evaluator(
                Worker::start(Fictional, Duration::from_secs(1)).unwrap(),
                processor(),
            )
        };
        let policy = |runtime: &Runtime| {
            runtime
                .engine
                .processing_snapshot(engine::CaptureState::Unknown, 0)
                .processor
                .unwrap()
                .data_policy
        };
        // Not approved yet: the review is reworded and a review prepared
        // before can no longer be approved.
        let (mut runtime, session) = system_audio_session(engine());
        let prepared = runtime
            .engine
            .review_processing(engine::ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        assert!(runtime.engine.continue_without_microphone(
            session,
            MICROPHONE_NOT_STARTED,
            review
        ));
        assert_eq!(
            policy(&runtime),
            format!("Fictional in-memory test only. {CALL}")
        );
        assert_eq!(
            runtime.engine.approve_processing(prepared),
            Err(engine::ProcessingError::StaleReview)
        );
        let fresh = runtime
            .engine
            .review_processing(engine::ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        runtime.engine.approve_processing(fresh).unwrap();
        assert!(runtime.engine.has_processing_permission());
        // Already approved: the approval stands and its review is unchanged.
        // Approved sources and the status line name what is heard now.
        let os = if cfg!(windows) { "Windows" } else { "macOS" };
        let system = format!("{os} system audio (all apps except TalkQTE)");
        let heard = |runtime: &Runtime| {
            (
                runtime.engine.state.sources.as_ref().unwrap().heard.clone(),
                runtime
                    .engine
                    .processing_snapshot(engine::CaptureState::Unknown, 0)
                    .audio_sources,
            )
        };
        let (mut runtime, session) = system_audio_session(engine::Engine::live_with_evaluator(
            Worker::start(Fictional, Duration::from_secs(1)).unwrap(),
            processor().with_audio_destination("Fictional transcription".into()),
        ));
        let both = format!("your microphone and {system}");
        assert_eq!(heard(&runtime), (both.clone(), Some(both)));
        let approved = runtime
            .engine
            .review_processing(engine::ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        runtime.engine.approve_processing(approved).unwrap();
        assert!(runtime.engine.continue_without_microphone(
            session,
            MICROPHONE_NOT_STARTED,
            review
        ));
        assert_eq!(heard(&runtime), (system.clone(), Some(system)));
        assert!(runtime.engine.has_processing_permission());
        assert_eq!(
            policy(&runtime),
            format!("Fictional in-memory test only. {BOTH}")
        );
    }

    #[test]
    fn mid_session_microphone_disconnect_continues_on_call_audio_and_stop_releases_promptly() {
        use crate::audio_tap::tap;
        use crate::system_audio_tap::{Attachment, Handle, TapStream, CLOUD_CHUNK_MS};
        use crate::transcription::cloud::{CloudFeed, Full, StreamingTranscriber, SttEvent};
        use std::sync::atomic::AtomicU64;
        use std::time::Instant;

        struct IdleStream;
        impl StreamingTranscriber for IdleStream {
            fn push(&mut self, _: &[f32]) -> Result<(), Full> {
                Ok(())
            }
            fn poll(&mut self) -> Vec<SttEvent> {
                Vec::new()
            }
            fn finish(&mut self, _: Duration) -> Vec<SttEvent> {
                Vec::new()
            }
            fn abort(&mut self) {}
        }

        struct CountingTap(Arc<AtomicU64>);
        impl TapStream for CountingTap {
            fn stop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let (mut runtime, session) = system_audio_session(engine::Engine::live());
        // Attach an active microphone runner AND an attached call-audio tap.
        let (_mic_in, mic_chunker) = tap(16_000, 1, CLOUD_CHUNK_MS);
        let mic_feed = CloudFeed::new(
            session,
            2,
            Box::new(|| Ok(Box::new(IdleStream) as Box<dyn StreamingTranscriber>)),
            || Some(0),
            |_, _| Ok(()),
        );
        let runner = crate::live::LiveSession::start_cloud(mic_chunker, session, 0, mic_feed);

        let tap_stopped = Arc::new(AtomicU64::new(0));
        let tap_stopped_open = tap_stopped.clone();
        let (attached_tx, attached_rx) = mpsc::channel();
        let (_tap_in, tap_chunker) = tap(16_000, 1, CLOUD_CHUNK_MS);
        let tap_feed = CloudFeed::new(
            session,
            1,
            Box::new(|| Ok(Box::new(IdleStream) as Box<dyn StreamingTranscriber>)),
            || Some(0),
            |_, _| Ok(()),
        );
        let tap_handle = Handle::start_with(
            session,
            0,
            tap_feed,
            move |_, _| Ok((tap_chunker, Box::new(CountingTap(tap_stopped_open)))),
            move || {
                let _ = attached_tx.send(());
            },
            |_| panic!("unexpected tap error"),
        );
        attached_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(tap_handle.attachment(), Attachment::Attached);

        {
            let live = runtime.live.as_mut().unwrap();
            live.runner = Some(runner);
            live.system_audio = Some(tap_handle);
        }

        // Microphone disconnects mid-session: session degrades cleanly to call
        // audio only, hands back mic generation + runner for release, and keeps
        // the call-audio tap running uninterrupted.
        let MicrophoneLost::CallAudioOnly {
            microphone: released_mic,
            runner: released_runner,
        } = runtime.microphone_lost()
        else {
            panic!("mid-session mic disconnect must continue on attached call audio");
        };
        assert_eq!(released_mic, Some(21));
        let released_runner = released_runner.expect("mic runner returned for cleanup");
        let runner_stop = Instant::now();
        released_runner.stop();
        assert!(runner_stop.elapsed() < Duration::from_secs(1));

        assert_eq!(runtime.engine.state.status, engine::Status::Running);
        assert!(!runtime.engine.is_live_stopping());
        assert_eq!(
            tap_stopped.load(Ordering::SeqCst),
            0,
            "call audio tap must stay running after mic disconnect"
        );
        let status = runtime.engine.state.sources.as_ref().unwrap();
        assert!(!status.sources.microphone);
        assert_eq!(
            status.sources.application.as_deref(),
            Some(engine::SYSTEM_AUDIO)
        );
        assert_eq!(
            status.microphone_unavailable.as_deref(),
            Some(MICROPHONE_DISCONNECTED)
        );
        // Call audio continues delivering Them lines.
        runtime.engine.advance(500);
        runtime
            .engine
            .ingest_from(
                session,
                engine::LineOrigin::Application,
                engine::Segment {
                    end_ms: None,
                    id: "call-after-mic-drop".into(),
                    at_ms: 400,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: "Fictional remote speaker continues cleanly.".into(),
                },
            )
            .unwrap();
        assert_eq!(runtime.engine.state.transcript[0].speaker, engine::THEM);

        // Stop during degraded call-audio-only state releases the remaining tap
        // handle cleanly within a second.
        let live = runtime.take_live_for_stop().unwrap();
        assert!(live.microphone.is_none());
        assert!(live.runner.is_none());
        let stop_started = Instant::now();
        live.system_audio.expect("tap handle still held").stop(true);
        assert!(
            stop_started.elapsed() < Duration::from_secs(1),
            "degraded call-only stop must release within a second"
        );
        assert_eq!(tap_stopped.load(Ordering::SeqCst), 1);
        assert!(runtime.engine.finish_live_stop(session));
    }

    #[test]
    fn mid_session_microphone_disconnect_ends_session_when_call_audio_already_ended() {
        use crate::audio_tap::tap;
        use crate::system_audio_tap::{Attachment, CLOUD_CHUNK_MS};
        use crate::transcription::cloud::{CloudFeed, Full, StreamingTranscriber, SttEvent};

        struct IdleStream;
        impl StreamingTranscriber for IdleStream {
            fn push(&mut self, _: &[f32]) -> Result<(), Full> {
                Ok(())
            }
            fn poll(&mut self) -> Vec<SttEvent> {
                Vec::new()
            }
            fn finish(&mut self, _: Duration) -> Vec<SttEvent> {
                Vec::new()
            }
            fn abort(&mut self) {}
        }

        let (mut runtime, session) = system_audio_session(engine::Engine::live());
        let (_mic_in, mic_chunker) = tap(16_000, 1, CLOUD_CHUNK_MS);
        let mic_feed = CloudFeed::new(
            session,
            2,
            Box::new(|| Ok(Box::new(IdleStream) as Box<dyn StreamingTranscriber>)),
            || Some(0),
            |_, _| Ok(()),
        );
        runtime.live.as_mut().unwrap().runner = Some(crate::live::LiveSession::start_cloud(
            mic_chunker,
            session,
            0,
            mic_feed,
        ));
        // Call audio already dropped earlier, leaving mic-only.
        runtime.engine.application_ended(session, "ended");

        let MicrophoneLost::Ended(Some(live)) =
            runtime.microphone_lost_with(Some(Attachment::Unavailable))
        else {
            panic!("losing the last remaining source must end the session");
        };
        assert_eq!(live.microphone, Some(21));
        live.runner.expect("mic runner returned").end();
        assert!(runtime.engine.is_live_stopping());
        assert!(runtime.engine.finish_live_stop(session));
    }
}
