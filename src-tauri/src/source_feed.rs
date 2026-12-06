//! What a selected-application source worker shares on every platform: how
//! it reaches the runtime, what the host can watch while it runs, the cloud
//! stream its audio goes to and the sink its lines come back through. The
//! macOS ScreenCaptureKit loop (`native_source`) and the Windows process
//! loopback loop (`application_audio::windows_loopback`) both use it.

use crate::{
    application_audio::{
        status::{Stage, Status},
        timing::TimingError,
        Control, Failure,
    },
    live_source::LineRefused,
    transcription::cloud::{CloudFeed, CloudStats, Streams},
    Runtime,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// How the worker reaches the runtime. `with` runs its closure under the
/// runtime lock and returns `None` when the runtime is unavailable. An app
/// implementation may publish state afterwards; it must not block in between.
pub(crate) trait Access: Clone + Send + 'static {
    fn with<R>(&self, action: impl FnOnce(&mut Runtime) -> R) -> Option<R>;
}

impl Access for Arc<Mutex<Runtime>> {
    fn with<R>(&self, action: impl FnOnce(&mut Runtime) -> R) -> Option<R> {
        self.lock().ok().map(|mut runtime| action(&mut runtime))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The clock was not accepted, so the source was never attached and no
    /// native request was sent. `Occupied` leaves the attached source running.
    Clock(TimingError),
    /// The native owner refused the approved start.
    Start(Failure),
}

/// Batches stream audio into about a second per `audio_received` row.
#[derive(Default)]
pub(crate) struct AudioRows {
    start_ms: u64,
    samples: Vec<f32>,
}

impl AudioRows {
    pub(crate) fn add(&mut self, session: u64, start_ms: u64, samples: &[f32]) {
        if self.samples.is_empty() {
            self.start_ms = start_ms;
        }
        self.samples.extend_from_slice(samples);
        if self.samples.len() >= crate::transcription::SAMPLE_RATE {
            crate::timing_log::record_audio("application", session, self.start_ms, &self.samples);
            self.samples.clear();
        }
    }
}

/// Metadata only; no audio or text.
#[derive(Debug)]
pub(crate) struct Report {
    pub status: Status,
    /// What the cloud stream sent and delivered.
    pub transcription: CloudStats,
    /// Width of the accepted host-clock read, to keep with acceptance evidence.
    pub bracket_width: Duration,
}

/// What the host can see and do while the worker runs. Sendable; holds no
/// native object and never the runtime lock.
#[derive(Clone, Default)]
pub(crate) struct Monitor(pub(crate) Arc<Mutex<Watch>>);

#[derive(Default)]
pub(crate) struct Watch {
    status: Option<Status>,
    retry: bool,
    in_retry: bool,
    abandoned: bool,
}

impl Monitor {
    /// The last native stage the worker observed, once it has started. Only
    /// Released means native cleanup was confirmed.
    pub(crate) fn status(&self) -> Option<Status> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).status
    }

    /// True when the worker ended without reaching Released, for example by
    /// a panic. Native capture may still be running: the owner quarantines
    /// its resources instead of claiming a Stop it did not confirm. The last
    /// status is then only what was seen before the worker ended.
    pub(crate) fn abandoned(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).abandoned
    }

    /// Ask for one retry of a Stop or output removal that was observed to
    /// fail. Refused before such a failure, while a retry is waiting or being
    /// performed, and after abandonment. The status is refreshed after a
    /// performed retry, so a second request needs a newly observed failure.
    pub(crate) fn retry_cleanup(&self) -> bool {
        let mut watch = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let failed = watch
            .status
            .is_some_and(|status| matches!(status.stage, Stage::StopFailed | Stage::RemoveFailed));
        if !failed || watch.retry || watch.in_retry || watch.abandoned {
            return false;
        }
        watch.retry = true;
        true
    }

    /// Record the stage and take a waiting retry. The native call happens
    /// after this lock is released; `in_retry` covers it.
    pub(crate) fn observe(&self, status: Status) -> bool {
        let mut watch = self.0.lock().unwrap_or_else(|e| e.into_inner());
        watch.status = Some(status);
        let retry = std::mem::take(&mut watch.retry);
        watch.in_retry = retry;
        retry
    }

    /// Record the stage that followed a performed retry.
    pub(crate) fn retried(&self, status: Status) {
        let mut watch = self.0.lock().unwrap_or_else(|e| e.into_inner());
        watch.status = Some(status);
        watch.in_retry = false;
    }
}

/// Marks the monitor abandoned and closes delivery if the loop ends any way
/// other than through Released.
pub(crate) struct Abandon<'a> {
    pub(crate) monitor: &'a Monitor,
    pub(crate) control: &'a Control,
    pub(crate) released: bool,
}

impl Drop for Abandon<'_> {
    fn drop(&mut self) {
        if !self.released {
            self.control.cancel();
            let mut watch = self.monitor.0.lock().unwrap_or_else(|e| e.into_inner());
            watch.abandoned = true;
        }
    }
}

/// A cloud stream for this source. It opens, and audio is first sent, only
/// once the session's processing review is approved; until then the audio is
/// discarded. Its finals reach the engine through the same source sink.
pub(crate) fn cloud_feed<A: Access>(
    runtime: A,
    session: u64,
    control: &Control,
    streams: Streams,
) -> CloudFeed {
    let (opener, reopener) = streams.into_parts();
    let approval = runtime.clone();
    let notice = runtime.clone();
    let keep = runtime.clone();
    let dropped = runtime.clone();
    let reconnected = runtime.clone();
    let feed = CloudFeed::new(
        session,
        1,
        opener,
        move || {
            approval
                .with(|runtime| runtime.engine.audio_approval(session))
                .flatten()
        },
        source_sink(runtime, control),
    )
    .with_recording(
        crate::audio_recording::tee_for(session),
        crate::audio_recording::Track::Call,
    )
    .with_echo_reference(crate::echo_cancel::link::reference_for(session))
    .stop_sending_when(move || {
        keep.with(|runtime| {
            crate::transcription::cloud::withdrawal(runtime.engine.audio_withdrawal(session))
        })
        .unwrap_or(Some(crate::transcription::cloud::SttFailure::Withdrawn))
    })
    .on_dropped(move || {
        dropped.with(|runtime| runtime.engine.cloud_transcription_dropped(session));
    })
    .on_reconnect(move |lost_ms| {
        reconnected.with(|runtime| {
            runtime
                .engine
                .cloud_transcription_reconnected(session, lost_ms)
        });
    })
    // The pump then cancels the source. A session for the application alone
    // ends and keeps the reason; one with the microphone too runs on and
    // says the application's audio stopped, with the reason.
    .on_failure(move |failure| {
        notice.with(|runtime| {
            runtime.engine.source_transcription_stopped(
                session,
                crate::engine::LineOrigin::Application,
                failure.code(),
            )
        });
    });
    // One replacement stream at a time after a connection failure, under
    // the same approval, session and budget as the first.
    feed.with_reopener(reopener)
}

/// Delivers a line only while this source is attached to the session; a
/// source that is not, or an unreachable runtime, cancels the operation.
pub(crate) fn source_sink<A: Access>(
    runtime: A,
    control: &Control,
) -> impl FnMut(u64, crate::engine::Segment) -> Result<(), String> + Send + 'static {
    let control = control.clone();
    move |session, segment| {
        let taken = runtime.with(|runtime| runtime.ingest_source_line(session, &control, segment));
        match taken {
            Some(Ok(())) => Ok(()),
            Some(Err(LineRefused::Engine(reason))) => Err(reason),
            Some(Err(LineRefused::NotAttached)) => {
                control.cancel();
                Err("That audio source is not attached to this live session.".into())
            }
            None => {
                control.cancel();
                Err("The session is unavailable.".into())
            }
        }
    }
}
