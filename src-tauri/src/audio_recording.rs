//! The local audio recording of a live session, when the person turns it on
//! (Settings → Capture & prompts, off by default). Kept only on this Mac: never
//! sent to a transcription or cue provider, a model, an export or the companion.
//!
//! Two tracks, `microphone` and `call` (system or application audio), each
//! AAC-LC mono at 16 kHz in ADTS (`.aac`), about 24 kbit/s: roughly 11 MB an
//! hour per track. ADTS frames stand alone, so a crash keeps everything
//! written so far with no header or index to repair. Each track starts at
//! session time 0; silence fills any stretch with no audio, so a file's time
//! is the transcript's time.
//!
//! Capture is never slowed: the transcription workers hand each 16 kHz chunk
//! to a bounded queue with `try_send` and move on. A full queue drops the
//! chunk (filled with silence later). Encoding and writing run on their own
//! thread; a failure there stops the recording, says so, and never touches
//! the session or its transcription.
//!
//! Layout of a recording folder (`meetings/.recording/<id>/` while live,
//! `meetings/<meeting>/audio/<part>/` once kept):
//!
//! - `microphone.aac`, `call.aac`: the tracks, present once they had audio.
//! - `audio.json`: timing and format only:
//!   `{"version":1,"format":"aac-adts","sampleRate":16000,"channels":1,
//!   "offsetMs":0,"tracks":{"microphone":{"file":"microphone.aac",
//!   "durationMs":…},…}}`. `offsetMs` is where the part starts in the
//!   meeting (non-zero for a resumed part).

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender, TrySendError},
        Arc, Mutex,
    },
    thread::JoinHandle,
};

/// The recorded sample rate: the transcription chunks' own.
pub const SAMPLE_RATE: u32 = crate::transcription::SAMPLE_RATE as u32;
/// Chunks the queue holds before dropping: about 20 s of 100 ms chunks per
/// track, far beyond any encoder hiccup.
const QUEUE: usize = 400;
/// The longest stretch of silence one chunk may add: a jump past this is
/// treated as a clock fault and not filled.
const MAX_FILL_MS: u64 = 6 * 60 * 60 * 1_000;
pub const MANIFEST: &str = "audio.json";
const MANIFEST_VERSION: u64 = 1;

/// Which track a chunk belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Track {
    Microphone,
    Call,
}

impl Track {
    pub fn file(self) -> &'static str {
        match self {
            Track::Microphone => "microphone.aac",
            Track::Call => "call.aac",
        }
    }
}

/// `audio.json`: timing and format, nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub version: u64,
    pub format: String,
    pub sample_rate: u32,
    pub channels: u32,
    /// Where this part starts in the meeting, in milliseconds.
    pub offset_ms: u64,
    pub tracks: BTreeMap<Track, TrackInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrackInfo {
    pub file: String,
    pub duration_ms: u64,
}

impl Manifest {
    fn new() -> Self {
        Self {
            version: MANIFEST_VERSION,
            format: "aac-adts".into(),
            sample_rate: SAMPLE_RATE,
            channels: 1,
            offset_ms: 0,
            tracks: BTreeMap::new(),
        }
    }

    pub fn read(dir: &Path) -> Option<Self> {
        Self::parse(&std::fs::read(dir.join(MANIFEST)).ok()?)
    }

    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        let manifest: Self = serde_json::from_slice(bytes).ok()?;
        (manifest.version == MANIFEST_VERSION).then_some(manifest)
    }

    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        let mut bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        bytes.push(b'\n');
        write_owner_only(&dir.join(MANIFEST), &bytes)
    }
}

fn write_owner_only(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let temporary = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&temporary, path)
}

/// Writes one track's samples. Implementations encode; `finish` flushes and
/// closes. Neither is ever called from a capture callback.
pub trait Encoder: Send {
    fn write(&mut self, samples: &[f32]) -> Result<(), String>;
    fn finish(self: Box<Self>) -> Result<(), String>;
}

/// Opens an encoder writing to a path.
pub type OpenEncoder = Arc<dyn Fn(&Path) -> Result<Box<dyn Encoder>, String> + Send + Sync>;

enum Message {
    Chunk {
        track: Track,
        start_ms: u64,
        samples: Vec<f32>,
    },
    Finish,
}

/// The cheap, cloneable handle the transcription workers hold.
#[derive(Clone)]
pub struct Tee {
    sender: SyncSender<Message>,
    dropped: Arc<AtomicU64>,
}

impl Tee {
    /// Hands a chunk to the recorder without waiting. A full queue drops it.
    pub fn send(&self, track: Track, start_ms: u64, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let message = Message::Chunk {
            track,
            start_ms,
            samples: samples.to_vec(),
        };
        if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) =
            self.sender.try_send(message)
        {
            self.dropped
                .fetch_add(samples.len() as u64, Ordering::Relaxed);
        }
    }
}

/// A running recording.
pub struct Recorder {
    dir: PathBuf,
    tee: Tee,
    thread: Option<JoinHandle<Manifest>>,
}

impl Recorder {
    /// Starts recording into `dir` (created owner-only). `on_stop` runs on
    /// the recorder's thread if writing fails, with a fixed sentence.
    pub fn start(
        dir: PathBuf,
        open: OpenEncoder,
        on_stop: impl Fn(String) + Send + 'static,
    ) -> std::io::Result<Self> {
        owner_only_dir(&dir)?;
        Manifest::new().write(&dir)?;
        let (sender, receiver) = sync_channel(QUEUE);
        let worker_dir = dir.clone();
        let thread = std::thread::Builder::new()
            .name("talkqte-recorder".into())
            .spawn(move || {
                run(
                    worker_dir,
                    open,
                    receiver,
                    on_stop,
                    std::time::Duration::from_secs(5),
                )
            })?;
        Ok(Self {
            dir,
            tee: Tee {
                sender,
                dropped: Arc::new(AtomicU64::new(0)),
            },
            thread: Some(thread),
        })
    }

    pub fn tee(&self) -> Tee {
        self.tee.clone()
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Writes what is queued, closes the tracks and the manifest. Call once
    /// capture has stopped; it waits for the recorder's thread.
    pub fn finish(mut self) -> Manifest {
        let _ = self.tee.sender.send(Message::Finish);
        self.thread
            .take()
            .and_then(|thread| thread.join().ok())
            .unwrap_or_else(Manifest::new)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = self.tee.sender.send(Message::Finish);
            let _ = thread.join();
        }
    }
}

struct Writer {
    encoder: Option<Box<dyn Encoder>>,
    /// Samples written so far, from session time 0.
    written: u64,
}

fn run(
    dir: PathBuf,
    open: OpenEncoder,
    receiver: Receiver<Message>,
    on_stop: impl Fn(String),
    checkpoint_every: std::time::Duration,
) -> Manifest {
    let mut writers: BTreeMap<Track, Writer> = BTreeMap::new();
    let mut manifest = Manifest::new();
    let mut failed = false;
    let mut last_manifest = std::time::Instant::now();
    let fail = |reason: String, failed: &mut bool| {
        if !*failed {
            *failed = true;
            on_stop(reason);
        }
    };
    for message in receiver {
        let (track, start_ms, samples) = match message {
            Message::Finish => break,
            Message::Chunk {
                track,
                start_ms,
                samples,
            } => (track, start_ms, samples),
        };
        if failed || samples.is_empty() {
            continue;
        }
        let writer = match writers.entry(track) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                match open(&dir.join(track.file())) {
                    Ok(encoder) => entry.insert(Writer {
                        encoder: Some(encoder),
                        written: 0,
                    }),
                    Err(_) => {
                        fail(
                            "the recording file could not be created.".into(),
                            &mut failed,
                        );
                        continue;
                    }
                }
            }
        };
        if let Err(reason) = place(writer, start_ms, &samples) {
            fail(reason, &mut failed);
            continue;
        }
        if last_manifest.elapsed() >= checkpoint_every {
            last_manifest = std::time::Instant::now();
            update(&mut manifest, &writers);
            if write_manifest_phase(&manifest, &dir, false).is_err() {
                fail(MANIFEST_FAILED.into(), &mut failed);
            }
        }
    }
    for writer in writers.values_mut() {
        if let Some(encoder) = writer.encoder.take() {
            if encoder.finish().is_err() {
                fail("the recording could not be finished.".into(), &mut failed);
            }
        }
    }
    update(&mut manifest, &writers);
    if write_manifest_phase(&manifest, &dir, true).is_err() {
        fail(MANIFEST_FAILED.into(), &mut failed);
    }
    manifest
}

fn write_manifest_phase(manifest: &Manifest, dir: &Path, finalizing: bool) -> std::io::Result<()> {
    #[cfg(feature = "native-acceptance-host")]
    {
        crate::native_acceptance::manifest_write(dir, finalizing, || manifest.write(dir))
    }
    #[cfg(not(feature = "native-acceptance-host"))]
    {
        let _ = finalizing;
        manifest.write(dir)
    }
}

fn update(manifest: &mut Manifest, writers: &BTreeMap<Track, Writer>) {
    for (track, writer) in writers {
        manifest.tracks.insert(
            *track,
            TrackInfo {
                file: track.file().into(),
                duration_ms: writer.written * 1_000 / SAMPLE_RATE as u64,
            },
        );
    }
}

/// Puts `samples` at `start_ms` on the session clock: silence fills a gap
/// before it, and audio already written is not written twice.
fn place(writer: &mut Writer, start_ms: u64, samples: &[f32]) -> Result<(), String> {
    let encoder = writer
        .encoder
        .as_mut()
        .ok_or_else(|| "the recording was closed.".to_string())?;
    let at = start_ms
        .checked_mul(SAMPLE_RATE as u64)
        .map(|samples| samples / 1_000)
        .ok_or_else(|| "the session clock jumped, so the recording stopped.".to_string())?;
    if at > writer.written {
        let gap = at - writer.written;
        if gap * 1_000 / SAMPLE_RATE as u64 > MAX_FILL_MS {
            return Err("the session clock jumped, so the recording stopped.".into());
        }
        let silence = [0.0f32; SAMPLE_RATE as usize / 10];
        let mut left = gap;
        while left > 0 {
            let take = left.min(silence.len() as u64) as usize;
            encoder
                .write(&silence[..take])
                .map_err(|_| WRITE_FAILED.to_string())?;
            left -= take as u64;
        }
        writer.written = at;
    }
    let skip = (writer.written - at.min(writer.written)) as usize;
    if skip < samples.len() {
        encoder
            .write(&samples[skip..])
            .map_err(|_| WRITE_FAILED.to_string())?;
        writer.written += (samples.len() - skip) as u64;
    }
    Ok(())
}

const WRITE_FAILED: &str = concat!(
    "the recording could not be written to ",
    crate::platform::this_device!(),
    "'s disk."
);
const MANIFEST_FAILED: &str = concat!(
    "the recording timing could not be saved to ",
    crate::platform::this_device!(),
    "'s disk."
);

#[cfg(unix)]
fn owner_only_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn owner_only_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// The recorder of the session that is recording now, so each of its
/// transcription feeds can tee its chunks without being handed one.
static CURRENT: Mutex<Option<(u64, Tee)>> = Mutex::new(None);

/// Makes `tee` the one for `session`, or clears it.
pub fn set_current(current: Option<(u64, Tee)>) {
    if let Ok(mut slot) = CURRENT.lock() {
        *slot = current;
    }
}

/// The tee of `session`'s recording, if it is being recorded.
pub fn tee_for(session: u64) -> Option<Tee> {
    CURRENT.lock().ok().and_then(|slot| {
        slot.as_ref()
            .filter(|(current, _)| *current == session)
            .map(|(_, tee)| tee.clone())
    })
}

/// The encoder this build records with: AAC through macOS's own AudioToolbox,
/// or none elsewhere, where the setting says recording is unavailable.
pub fn encoder() -> Option<OpenEncoder> {
    #[cfg(target_os = "macos")]
    {
        Some(Arc::new(|path: &Path| {
            aac::AacEncoder::create(path).map(|e| Box::new(e) as Box<dyn Encoder>)
        }))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(target_os = "macos")]
mod aac {
    //! AAC-LC in ADTS through ExtAudioFile (AudioToolbox, part of macOS).
    use std::ffi::c_void;
    use std::path::Path;

    type OsStatus = i32;
    type ExtAudioFileRef = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
    struct Asbd {
        sample_rate: f64,
        format_id: u32,
        format_flags: u32,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        reserved: u32,
    }

    #[repr(C)]
    struct AudioBuffer {
        number_channels: u32,
        data_byte_size: u32,
        data: *mut c_void,
    }

    #[repr(C)]
    struct AudioBufferList {
        number_buffers: u32,
        buffers: [AudioBuffer; 1],
    }

    const fn code(tag: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*tag)
    }
    const FORMAT_LPCM: u32 = code(b"lpcm");
    const FORMAT_AAC: u32 = code(b"aac ");
    const FILE_ADTS: u32 = code(b"adts");
    const FLAG_FLOAT: u32 = 1;
    const FLAG_PACKED: u32 = 8;
    const ERASE_FILE: u32 = 1;
    const CLIENT_FORMAT: u32 = code(b"cfmt");
    const CONVERTER: u32 = code(b"acnv");
    const CONVERTER_CONFIG: u32 = code(b"acfg");
    const BIT_RATE: u32 = code(b"brat");
    /// Bits per second asked of the encoder; it may pick the nearest it has.
    const BITS_PER_SECOND: u32 = 24_000;

    #[link(name = "AudioToolbox", kind = "framework")]
    extern "C" {
        fn ExtAudioFileCreateWithURL(
            url: *const c_void,
            file_type: u32,
            format: *const Asbd,
            layout: *const c_void,
            flags: u32,
            out: *mut ExtAudioFileRef,
        ) -> OsStatus;
        fn ExtAudioFileSetProperty(
            file: ExtAudioFileRef,
            id: u32,
            size: u32,
            data: *const c_void,
        ) -> OsStatus;
        fn ExtAudioFileGetProperty(
            file: ExtAudioFileRef,
            id: u32,
            size: *mut u32,
            data: *mut c_void,
        ) -> OsStatus;
        fn ExtAudioFileWrite(
            file: ExtAudioFileRef,
            frames: u32,
            data: *const AudioBufferList,
        ) -> OsStatus;
        fn ExtAudioFileDispose(file: ExtAudioFileRef) -> OsStatus;
        fn AudioConverterSetProperty(
            converter: *mut c_void,
            id: u32,
            size: u32,
            data: *const c_void,
        ) -> OsStatus;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: *const c_void,
            buffer: *const u8,
            length: isize,
            is_directory: u8,
        ) -> *const c_void;
        fn CFRelease(object: *const c_void);
    }

    pub struct AacEncoder {
        file: ExtAudioFileRef,
    }

    // The handle is used by one thread at a time: the recorder's.
    unsafe impl Send for AacEncoder {}

    impl AacEncoder {
        pub fn create(path: &Path) -> Result<Self, String> {
            use std::os::unix::ffi::OsStrExt;
            let bytes = path.as_os_str().as_bytes();
            // SAFETY: plain CoreFoundation and AudioToolbox calls with valid
            // pointers; every created object is released on every path.
            unsafe {
                let url = CFURLCreateFromFileSystemRepresentation(
                    std::ptr::null(),
                    bytes.as_ptr(),
                    bytes.len() as isize,
                    0,
                );
                if url.is_null() {
                    return Err("no file URL".into());
                }
                let aac = Asbd {
                    sample_rate: super::SAMPLE_RATE as f64,
                    format_id: FORMAT_AAC,
                    frames_per_packet: 1024,
                    channels_per_frame: 1,
                    ..Asbd::default()
                };
                let mut file: ExtAudioFileRef = std::ptr::null_mut();
                let status = ExtAudioFileCreateWithURL(
                    url,
                    FILE_ADTS,
                    &aac,
                    std::ptr::null(),
                    ERASE_FILE,
                    &mut file,
                );
                CFRelease(url);
                if status != 0 || file.is_null() {
                    return Err(format!("create {status}"));
                }
                let client = Asbd {
                    sample_rate: super::SAMPLE_RATE as f64,
                    format_id: FORMAT_LPCM,
                    format_flags: FLAG_FLOAT | FLAG_PACKED,
                    bytes_per_packet: 4,
                    frames_per_packet: 1,
                    bytes_per_frame: 4,
                    channels_per_frame: 1,
                    bits_per_channel: 32,
                    reserved: 0,
                };
                let status = ExtAudioFileSetProperty(
                    file,
                    CLIENT_FORMAT,
                    std::mem::size_of::<Asbd>() as u32,
                    (&client as *const Asbd).cast(),
                );
                if status != 0 {
                    ExtAudioFileDispose(file);
                    return Err(format!("client format {status}"));
                }
                // A smaller file when the encoder takes the asked bit rate;
                // its own default otherwise.
                let mut converter: *mut c_void = std::ptr::null_mut();
                let mut size = std::mem::size_of::<*mut c_void>() as u32;
                if ExtAudioFileGetProperty(
                    file,
                    CONVERTER,
                    &mut size,
                    (&mut converter as *mut *mut c_void).cast(),
                ) == 0
                    && !converter.is_null()
                {
                    let rate = BITS_PER_SECOND;
                    if AudioConverterSetProperty(
                        converter,
                        BIT_RATE,
                        4,
                        (&rate as *const u32).cast(),
                    ) == 0
                    {
                        let none: *const c_void = std::ptr::null();
                        ExtAudioFileSetProperty(
                            file,
                            CONVERTER_CONFIG,
                            std::mem::size_of::<*const c_void>() as u32,
                            (&none as *const *const c_void).cast(),
                        );
                    }
                }
                Ok(Self { file })
            }
        }
    }

    impl super::Encoder for AacEncoder {
        fn write(&mut self, samples: &[f32]) -> Result<(), String> {
            if samples.is_empty() {
                return Ok(());
            }
            let list = AudioBufferList {
                number_buffers: 1,
                buffers: [AudioBuffer {
                    number_channels: 1,
                    data_byte_size: (samples.len() * 4) as u32,
                    data: samples.as_ptr() as *mut c_void,
                }],
            };
            // SAFETY: `list` points at `samples`, alive for the call, which
            // only reads it.
            let status = unsafe { ExtAudioFileWrite(self.file, samples.len() as u32, &list) };
            if status == 0 {
                Ok(())
            } else {
                Err(format!("write {status}"))
            }
        }

        fn finish(self: Box<Self>) -> Result<(), String> {
            let file = self.file;
            std::mem::forget(self);
            // SAFETY: disposed once; `forget` keeps Drop from doing it again.
            let status = unsafe { ExtAudioFileDispose(file) };
            if status == 0 {
                Ok(())
            } else {
                Err(format!("dispose {status}"))
            }
        }
    }

    impl Drop for AacEncoder {
        fn drop(&mut self) {
            // SAFETY: only reached when `finish` did not run.
            unsafe {
                ExtAudioFileDispose(self.file);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failed write names this platform's device: "this Mac" on macOS,
    /// "this computer" on Windows and Linux.
    #[test]
    fn failure_messages_name_this_platforms_device() {
        let device = if cfg!(target_os = "macos") {
            "this Mac's disk."
        } else {
            "this computer's disk."
        };
        for message in [WRITE_FAILED, MANIFEST_FAILED] {
            assert!(message.ends_with(device), "{message}");
            if !cfg!(target_os = "macos") {
                assert!(!message.contains("Mac"), "{message}");
            }
        }
    }

    /// Writes 16-bit PCM, so a test can read back exactly what was placed.
    struct Pcm(std::fs::File);
    impl Encoder for Pcm {
        fn write(&mut self, samples: &[f32]) -> Result<(), String> {
            use std::io::Write;
            let bytes: Vec<u8> = samples
                .iter()
                .flat_map(|s| ((s * 32_767.0) as i16).to_le_bytes())
                .collect();
            self.0.write_all(&bytes).map_err(|e| e.to_string())
        }
        fn finish(self: Box<Self>) -> Result<(), String> {
            Ok(())
        }
    }
    fn pcm() -> OpenEncoder {
        Arc::new(|path: &Path| {
            std::fs::File::create(path)
                .map(|f| Box::new(Pcm(f)) as Box<dyn Encoder>)
                .map_err(|e| e.to_string())
        })
    }

    /// Fails on its third write, like a full disk.
    struct Failing(u32);
    impl Encoder for Failing {
        fn write(&mut self, _: &[f32]) -> Result<(), String> {
            self.0 += 1;
            if self.0 >= 3 {
                Err("disk full".into())
            } else {
                Ok(())
            }
        }
        fn finish(self: Box<Self>) -> Result<(), String> {
            Ok(())
        }
    }

    fn folder(name: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "talkqte-recording-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn tone(ms: u64) -> Vec<f32> {
        (0..ms * 16)
            .map(|i| 0.5 * ((i as f32) * 440.0 * std::f32::consts::TAU / 16_000.0).sin())
            .collect()
    }

    #[test]
    fn tracks_line_up_with_the_session_clock_and_silence_fills_gaps() {
        let dir = folder("aligned");
        let recorder = Recorder::start(dir.clone(), pcm(), |_| {}).unwrap();
        let tee = recorder.tee();
        tee.send(Track::Microphone, 0, &tone(100));
        // 400 ms with no microphone audio, then more.
        tee.send(Track::Microphone, 500, &tone(100));
        // The call joins late: its file still starts at session time 0.
        tee.send(Track::Call, 1_000, &tone(100));
        // An overlapping chunk is not written twice.
        tee.send(Track::Call, 1_050, &tone(100));
        let manifest = recorder.finish();
        let mic = std::fs::read(dir.join("microphone.aac")).unwrap();
        assert_eq!(mic.len(), 600 * 16 * 2, "600 ms of 16 kHz 16-bit");
        assert!(mic[100 * 16 * 2..500 * 16 * 2].iter().all(|b| *b == 0));
        let call = std::fs::read(dir.join("call.aac")).unwrap();
        assert_eq!(call.len(), 1_150 * 16 * 2);
        assert_eq!(manifest.tracks[&Track::Microphone].duration_ms, 600);
        assert_eq!(manifest.tracks[&Track::Call].duration_ms, 1_150);
        assert_eq!(Manifest::read(&dir), Some(manifest));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn audio_json_holds_timing_and_format_only() {
        let dir = folder("manifest");
        let recorder = Recorder::start(dir.clone(), pcm(), |_| {}).unwrap();
        recorder.tee().send(Track::Microphone, 0, &tone(100));
        recorder.finish();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(MANIFEST)).unwrap()).unwrap();
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "channels",
                "format",
                "offsetMs",
                "sampleRate",
                "tracks",
                "version"
            ]
        );
        let track = value["tracks"]["microphone"].as_object().unwrap();
        let mut keys: Vec<_> = track.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["durationMs", "file"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir), 0o700);
            assert_eq!(mode(&dir.join(MANIFEST)), 0o600);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_write_failure_stops_the_recording_says_why_and_never_blocks_the_sender() {
        let dir = folder("failing");
        let told = Arc::new(Mutex::new(Vec::new()));
        let seen = told.clone();
        let open: OpenEncoder = Arc::new(|_: &Path| Ok(Box::new(Failing(0)) as Box<dyn Encoder>));
        let recorder = Recorder::start(dir.clone(), open, move |reason| {
            seen.lock().unwrap().push(reason)
        })
        .unwrap();
        let tee = recorder.tee();
        let started = std::time::Instant::now();
        for i in 0..2_000u64 {
            // Far more than the queue holds: sending never waits.
            tee.send(Track::Microphone, i * 100, &tone(100));
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        let health_dir = recorder.dir().to_path_buf();
        assert_eq!(health_dir, dir);
        recorder.finish();
        assert_eq!(
            *told.lock().unwrap(),
            vec![WRITE_FAILED.to_string()],
            "said once"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_final_manifest_failure_is_reported_and_preserves_audio_and_previous_metadata() {
        let dir = folder("final-manifest-failure");
        let told = Arc::new(Mutex::new(Vec::new()));
        let seen = told.clone();
        let recorder = Recorder::start(dir.clone(), pcm(), move |reason| {
            seen.lock().unwrap().push(reason)
        })
        .unwrap();
        let previous = std::fs::read(dir.join(MANIFEST)).unwrap();
        // Refuse the metadata temporary file without filling the host disk.
        std::fs::create_dir(dir.join("audio.tmp")).unwrap();
        recorder.tee().send(Track::Microphone, 0, &tone(100));
        let result = recorder.finish();
        assert_eq!(*told.lock().unwrap(), vec![MANIFEST_FAILED.to_string()]);
        assert_eq!(std::fs::read(dir.join(MANIFEST)).unwrap(), previous);
        assert_eq!(Manifest::read(&dir), Some(Manifest::new()));
        assert_eq!(result.tracks[&Track::Microphone].duration_ms, 100);
        assert_eq!(
            std::fs::read(dir.join("microphone.aac")).unwrap().len(),
            3_200
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_checkpoint_failure_stops_later_audio_and_preserves_the_last_playable_manifest() {
        struct BlockSecondCheckpoint {
            pcm: Pcm,
            dir: PathBuf,
            writes: u32,
            closed: Arc<AtomicU64>,
        }
        impl Encoder for BlockSecondCheckpoint {
            fn write(&mut self, samples: &[f32]) -> Result<(), String> {
                self.pcm.write(samples)?;
                self.writes += 1;
                if self.writes == 2 {
                    std::fs::create_dir(self.dir.join("audio.tmp")).unwrap();
                }
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                self.closed.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        }
        let dir = folder("checkpoint-manifest-failure");
        owner_only_dir(&dir).unwrap();
        Manifest::new().write(&dir).unwrap();
        let closed = Arc::new(AtomicU64::new(0));
        let seen = closed.clone();
        let open: OpenEncoder = Arc::new(move |path: &Path| {
            Ok(Box::new(BlockSecondCheckpoint {
                pcm: Pcm(std::fs::File::create(path).unwrap()),
                dir: path.parent().unwrap().to_path_buf(),
                writes: 0,
                closed: seen.clone(),
            }))
        });
        let (sender, receiver) = sync_channel(4);
        for i in 0..3 {
            sender
                .send(Message::Chunk {
                    track: Track::Microphone,
                    start_ms: i * 100,
                    samples: tone(100),
                })
                .unwrap();
        }
        sender.send(Message::Finish).unwrap();
        let told = Mutex::new(Vec::new());
        // Exercise the production loop at every chunk without a wall-clock sleep.
        run(
            dir.clone(),
            open,
            receiver,
            |reason| told.lock().unwrap().push(reason),
            std::time::Duration::ZERO,
        );
        assert_eq!(*told.lock().unwrap(), vec![MANIFEST_FAILED.to_string()]);
        assert_eq!(
            closed.load(Ordering::Relaxed),
            1,
            "still closes the encoder"
        );
        let previous = Manifest::read(&dir).unwrap();
        assert_eq!(previous.tracks[&Track::Microphone].duration_ms, 100);
        let bytes = std::fs::read(dir.join("microphone.aac")).unwrap();
        assert_eq!(bytes.len(), 6_400, "third queued chunk was not recorded");
        let expected: Vec<_> = tone(100)
            .iter()
            .flat_map(|s| ((s * 32_767.0) as i16).to_le_bytes())
            .collect();
        assert_eq!(&bytes[..expected.len()], expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_full_queue_drops_instead_of_waiting() {
        let (sender, _receiver) = sync_channel(1);
        let tee = Tee {
            sender,
            dropped: Arc::new(AtomicU64::new(0)),
        };
        tee.send(Track::Call, 0, &tone(100));
        tee.send(Track::Call, 100, &tone(100));
        assert_eq!(tee.dropped.load(Ordering::Relaxed), 1_600);
    }

    #[test]
    fn only_the_recording_session_gets_its_tee() {
        let (sender, _receiver) = sync_channel(1);
        let tee = Tee {
            sender,
            dropped: Arc::new(AtomicU64::new(0)),
        };
        set_current(Some((7, tee)));
        assert!(tee_for(7).is_some());
        assert!(tee_for(8).is_none());
        set_current(None);
        assert!(tee_for(7).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_encoder_writes_adts_aac_far_smaller_than_pcm() {
        let dir = folder("aac");
        let recorder = Recorder::start(dir.clone(), encoder().unwrap(), |_| {}).unwrap();
        let tee = recorder.tee();
        for i in 0..100u64 {
            tee.send(Track::Microphone, i * 100, &tone(100));
        }
        let manifest = recorder.finish();
        assert_eq!(manifest.tracks[&Track::Microphone].duration_ms, 10_000);
        let bytes = std::fs::read(dir.join("microphone.aac")).unwrap();
        // ADTS sync word on the first frame.
        assert_eq!(bytes[0], 0xFF);
        assert_eq!(bytes[1] & 0xF0, 0xF0);
        // 10 s of 16-bit PCM would be 320 kB; about 24 kbit/s is near 30 kB.
        assert!(
            bytes.len() > 5_000 && bytes.len() < 80_000,
            "{}",
            bytes.len()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_and_zero_frame_sessions_create_no_track_files() {
        for send_empty in [false, true] {
            let dir = folder(if send_empty { "zero-frame" } else { "empty" });
            let recorder = Recorder::start(dir.clone(), pcm(), |_| {}).unwrap();
            if send_empty {
                let tee = recorder.tee();
                tee.send(Track::Microphone, 0, &[]);
                tee.send(Track::Call, 5_000, &[]);
            }
            let manifest = recorder.finish();
            assert!(manifest.tracks.is_empty());
            assert!(!dir.join("microphone.aac").exists());
            assert!(!dir.join("call.aac").exists());
            assert_eq!(Manifest::read(&dir), Some(manifest));
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn single_track_sessions_write_only_the_active_track() {
        for (active, absent) in [
            (Track::Call, Track::Microphone),
            (Track::Microphone, Track::Call),
        ] {
            let dir = folder(match active {
                Track::Call => "call-only",
                Track::Microphone => "mic-only",
            });
            let recorder = Recorder::start(dir.clone(), pcm(), |_| {}).unwrap();
            recorder.tee().send(active, 200, &tone(100));
            let manifest = recorder.finish();
            assert_eq!(manifest.tracks.len(), 1);
            assert_eq!(manifest.tracks[&active].duration_ms, 300);
            assert!(!manifest.tracks.contains_key(&absent));
            assert!(dir.join(active.file()).exists());
            assert!(!dir.join(absent.file()).exists());
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn short_truncated_overlapping_and_clock_jump_frames_never_panic() {
        let dir = folder("short-and-jump");
        let told = Arc::new(Mutex::new(Vec::new()));
        let seen = told.clone();
        let recorder = Recorder::start(dir.clone(), pcm(), move |reason| {
            seen.lock().unwrap().push(reason);
        })
        .unwrap();
        let tee = recorder.tee();
        // Sub-millisecond 1-sample, 3-sample, and 17-sample frames.
        tee.send(Track::Microphone, 0, &[0.25]);
        tee.send(Track::Microphone, 1, &[0.1, -0.1, 0.2]);
        tee.send(Track::Microphone, 10, &[0.05; 17]);
        // Completely behind already-written audio: skipped cleanly.
        tee.send(Track::Microphone, 0, &[0.5; 5]);
        // Clock jump past MAX_FILL_MS and overflowing u64::MAX stop cleanly without panicking.
        tee.send(Track::Call, 0, &[0.2; 3]);
        tee.send(Track::Call, MAX_FILL_MS + 1_000, &[0.2; 4]);
        tee.send(Track::Microphone, u64::MAX, &[0.2; 4]);
        let manifest = recorder.finish();
        assert_eq!(manifest.tracks[&Track::Microphone].duration_ms, 11);
        assert_eq!(
            *told.lock().unwrap(),
            vec!["the session clock jumped, so the recording stopped.".to_string()]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_encoder_handles_short_and_truncated_frames_cleanly() {
        let dir = folder("aac-short");
        let told = Arc::new(Mutex::new(Vec::new()));
        let seen = told.clone();
        let recorder = Recorder::start(dir.clone(), encoder().unwrap(), move |reason| {
            seen.lock().unwrap().push(reason);
        })
        .unwrap();
        let tee = recorder.tee();
        tee.send(Track::Microphone, 0, &[0.1]);
        tee.send(Track::Microphone, 5, &[0.2; 17]);
        tee.send(Track::Call, 0, &[-0.1; 3]);
        let manifest = recorder.finish();
        assert!(
            told.lock().unwrap().is_empty(),
            "{:?}",
            told.lock().unwrap()
        );
        assert_eq!(manifest.tracks.len(), 2);
        assert!(dir.join("microphone.aac").exists());
        assert!(dir.join("call.aac").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
