//! The Windows calls behind `windows_loopback`: list the processes that own
//! an audio session, and activate, read, stop and release a process loopback
//! capture client. Compiled only for Windows, by the CI Windows job; nothing
//! here has run against a device.
//!
//! COM interfaces come from the `windows` crate (already built into the app
//! through cpal): `windows-sys` has no COM interface methods and cannot
//! implement the completion handler `ActivateAudioInterfaceAsync` needs.
//! Plain Win32 functions (processes, the process snapshot, the registry)
//! come from `windows-sys`.

use super::{
    application, candidates, decode, spawn_stream, supported, Client, PcmFormat, ProcessEntry,
    WAVE_FORMAT_PCM,
};
use crate::{
    application_audio::{status::Problem, Application, Control, Failure},
    audio_tap::{Chunker, TapInput},
    system_audio_tap::{TapError, TapStream},
};
use std::{
    mem::ManuallyDrop,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{implement, IUnknown, Interface, Ref, HRESULT, PCWSTR},
    Win32::{
        Foundation::{CloseHandle, E_INVALIDARG, HANDLE, RPC_E_CHANGED_MODE},
        Media::Audio::{
            eRender, ActivateAudioInterfaceAsync, AudioSessionStateExpired,
            IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
            IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
            AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
            DEVICE_STATE_ACTIVE, PROCESS_LOOPBACK_MODE,
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, StructuredStorage::PROPVARIANT,
                BLOB, CLSCTX_ALL, COINIT_MULTITHREADED,
            },
            Threading::CreateEventW,
            Variant::VT_BLOB,
        },
    },
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle as CloseRawHandle, FILETIME, HANDLE as RawHandle, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
        Threading::{
            GetCurrentProcessId, GetProcessTimes, OpenProcess, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        },
    },
};

/// How long activation may take before the start is refused. Host policy,
/// not a measured bound.
const ACTIVATE_WAIT: Duration = Duration::from_secs(5);
/// How often a waiting activation looks for cancellation.
const ACTIVATE_POLL: Duration = Duration::from_millis(50);
/// The client's buffer, in 100 ns units: 200 ms, far longer than the 10 ms
/// between reads.
const BUFFER: i64 = 2_000_000;
/// Packets read per pass at most, so one pass always ends.
const MAX_PACKETS: usize = 64;

/// One listed application: what the person sees, and the process it names,
/// with its creation time so a reused process number is never captured.
pub(crate) struct Selection {
    pub application: Application,
    pid: u32,
    created: u64,
}

/// COM for this thread, released when dropped.
struct Com {
    owned: bool,
}

impl Com {
    fn new() -> Option<Self> {
        // SAFETY: plain initialisation of this thread's COM apartment.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            Some(Self { owned: true })
        } else if result == RPC_E_CHANGED_MODE {
            // Already initialised as a single-threaded apartment; usable.
            Some(Self { owned: false })
        } else {
            None
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: balances the successful CoInitializeEx above, on the
            // same thread, after every COM object of this guard's owner.
            unsafe { CoUninitialize() };
        }
    }
}

/// A kernel handle from `windows-sys`, closed when dropped.
struct Raw(RawHandle);

impl Drop for Raw {
    fn drop(&mut self) {
        // SAFETY: the handle was returned open and is closed once.
        unsafe { CloseRawHandle(self.0) };
    }
}

/// An open process, for its creation time and whether it has exited.
struct Process(Raw);

impl Process {
    fn open(pid: u32) -> Option<Self> {
        // SAFETY: no pointer arguments; a null result is checked.
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        (!handle.is_null()).then(|| Self(Raw(handle)))
    }

    fn created(&self) -> Option<u64> {
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: four valid FILETIME out-pointers and an open handle.
        let ok = unsafe { GetProcessTimes(self.0 .0, created, exited, kernel, user) };
        (ok != 0)
            .then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }

    fn exited(&self) -> bool {
        // SAFETY: an open handle with SYNCHRONIZE access; no wait.
        unsafe { WaitForSingleObject(self.0 .0, 0) == WAIT_OBJECT_0 }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The Windows build number, read from the registry. None if it cannot be
/// read, in which case the start is tried anyway.
pub(crate) fn build() -> Option<u32> {
    let key = wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let value = wide("CurrentBuildNumber");
    let mut text = [0_u16; 32];
    let mut size = (text.len() * 2) as u32;
    // SAFETY: valid strings, a buffer of `size` bytes and its size.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end]).trim().parse().ok()
}

/// Every running process, from one snapshot.
fn processes() -> Option<Vec<ProcessEntry>> {
    // SAFETY: a snapshot of processes; the result is checked and closed.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot.is_null() || snapshot == INVALID_HANDLE_VALUE {
        return None;
    }
    let snapshot = Raw(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = Vec::new();
    // SAFETY: an open snapshot and an entry whose size field is set.
    if unsafe { Process32FirstW(snapshot.0, &mut entry) } == 0 {
        return None;
    }
    loop {
        let end = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        found.push(ProcessEntry {
            pid: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            exe: String::from_utf16_lossy(&entry.szExeFile[..end]),
        });
        // SAFETY: as above.
        if unsafe { Process32NextW(snapshot.0, &mut entry) } == 0 {
            break;
        }
    }
    Some(found)
}

/// The processes owning an audio session on any active output device,
/// except system sounds and expired sessions.
fn session_pids() -> windows::core::Result<Vec<u32>> {
    let mut pids = Vec::new();
    // SAFETY: COM is initialised on this thread by the caller; every
    // interface is used on it and released when it goes out of scope.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            let Ok(device) = devices.Item(index) else {
                continue;
            };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                continue;
            };
            for session in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(control) = sessions
                    .GetSession(session)
                    .and_then(|session| session.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                // S_OK means it is the system sounds session.
                if control.IsSystemSoundsSession() == HRESULT(0) {
                    continue;
                }
                if control
                    .GetState()
                    .is_ok_and(|state| state == AudioSessionStateExpired)
                {
                    continue;
                }
                if let Ok(pid) = control.GetProcessId() {
                    pids.push(pid);
                }
            }
        }
    }
    Ok(pids)
}

/// The applications a person can choose now. Opens nothing that captures.
pub(crate) fn list(listing: u64) -> Result<Vec<Selection>, Failure> {
    let _com = Com::new().ok_or(Failure::Unavailable)?;
    let pids = session_pids().map_err(|_| Failure::Unavailable)?;
    let processes = processes().ok_or(Failure::Unavailable)?;
    // SAFETY: no arguments.
    let own = unsafe { GetCurrentProcessId() };
    Ok(candidates(&pids, &processes, own)
        .iter()
        .filter_map(|candidate| {
            let created = Process::open(candidate.pid)?.created()?;
            Some(Selection {
                application: application(listing, candidate)?,
                pid: candidate.pid,
                created,
            })
        })
        .collect())
}

/// Receives the activation's result. It also owns the parameters Windows was
/// given, so they live until Windows releases the handler, even when `open`
/// has stopped waiting.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated {
    result: mpsc::Sender<windows::core::Result<IUnknown>>,
    _params: Box<AUDIOCLIENT_ACTIVATION_PARAMS>,
    _variant: Box<ManuallyDrop<PROPVARIANT>>,
}

fn activate_result(
    operation: &IActivateAudioInterfaceAsyncOperation,
) -> windows::core::Result<IUnknown> {
    let mut result = HRESULT::default();
    let mut interface: Option<IUnknown> = None;
    // SAFETY: two valid out-pointers on a completed operation.
    unsafe { operation.GetActivateResult(&mut result, &mut interface)? };
    result.ok()?;
    interface.ok_or_else(|| {
        windows::core::Error::new(AUDCLNT_E_DEVICE_INVALIDATED, "no interface was activated")
    })
}

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(
        &self,
        operation: Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.result.send(operation.ok().and_then(activate_result));
        Ok(())
    }
}

/// An event the client signals; read by polling, never waited on.
struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: created below and closed once, after the client released.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// An activated, initialised process loopback client. Fields drop in order:
/// the capture service and client first, then the event, the process
/// handle, and COM last.
pub(crate) struct Loopback {
    capture: IAudioCaptureClient,
    client: IAudioClient,
    _event: Event,
    target: Option<Process>,
    format: PcmFormat,
    _com: Com,
}

fn problem(error: &windows::core::Error) -> Problem {
    if error.code() == AUDCLNT_E_DEVICE_INVALIDATED {
        Problem::SourceGone
    } else {
        Problem::StreamFailed
    }
}

impl Client for Loopback {
    fn format(&self) -> PcmFormat {
        self.format
    }

    fn start(&mut self) -> bool {
        // SAFETY: an initialised client with its event set, started once on
        // its own thread.
        match unsafe { self.client.Start() } {
            Ok(()) => true,
            Err(error) => {
                eprintln!(
                    "TalkQTE: process loopback did not start, code {:#x}.",
                    error.code().0
                );
                false
            }
        }
    }

    fn read(&mut self, input: &mut TapInput) -> Result<(), Problem> {
        let frame = self.format.frame_bytes();
        let channels = usize::from(self.format.channels);
        for _ in 0..MAX_PACKETS {
            // SAFETY: a started client, used on the thread that opened it.
            let waiting = unsafe { self.capture.GetNextPacketSize() }.map_err(|e| problem(&e))?;
            if waiting == 0 {
                break;
            }
            let mut data = std::ptr::null_mut();
            let mut frames = 0_u32;
            let mut flags = 0_u32;
            // SAFETY: valid out-pointers; the buffer is read before release.
            unsafe {
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
            }
            .map_err(|e| problem(&e))?;
            let count = frames as usize;
            if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                input.push_interleaved(std::iter::repeat_n(0.0, count * channels));
            } else {
                // SAFETY: Windows hands over `frames` whole frames of the
                // format this client was initialised with.
                let bytes = unsafe { std::slice::from_raw_parts(data, count * frame) };
                input.push_interleaved(decode(self.format, bytes));
            }
            // SAFETY: releases exactly the frames just read.
            unsafe { self.capture.ReleaseBuffer(frames) }.map_err(|e| problem(&e))?;
        }
        Ok(())
    }

    fn target_exited(&self) -> bool {
        self.target.as_ref().is_some_and(Process::exited)
    }

    fn stop(&mut self) -> bool {
        // SAFETY: a started client on its own thread.
        unsafe { self.client.Stop() }.is_ok()
    }
}

/// Activate and initialise a loopback client for `pid` in `mode`, without
/// starting it. Waits up to `ACTIVATE_WAIT` for activation, then goes no
/// further if `cancelled` says so. With `wait_out`, cancellation does not cut
/// that wait short, so COM stays initialised here until activation completes
/// or the wait runs out.
fn open(
    com: Com,
    pid: u32,
    mode: PROCESS_LOOPBACK_MODE,
    target: Option<Process>,
    cancelled: &dyn Fn() -> bool,
    wait_out: bool,
) -> windows::core::Result<Loopback> {
    let params = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: mode,
            },
        },
    });
    // Never dropped. The `windows` crate gives PROPVARIANT a destructor that
    // calls PropVariantClear, which for VT_BLOB hands `pBlobData` to
    // CoTaskMemFree. Here that is `params`, not COM memory: when it was on
    // this stack, freeing it ended the process with a heap fast fail
    // (0xc0000409, code 0x23, on Windows Arm64) as soon as this function
    // returned.
    let mut variant = Box::new(ManuallyDrop::new(PROPVARIANT::default()));
    // SAFETY: fills the blob member of a zeroed PROPVARIANT, pointing at the
    // boxed `params`. The handler below owns both boxes, so the pointer is
    // valid for as long as the variant is. PROPVARIANT's destructor never
    // runs, so nothing else frees it.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: std::ptr::from_ref(&*params).cast_mut().cast(),
        };
    }
    let (sender, answer) = mpsc::channel();
    let activation = std::ptr::from_ref(&**variant);
    let handler: IActivateAudioInterfaceCompletionHandler = Activated {
        result: sender,
        _params: params,
        _variant: variant,
    }
    .into();
    // SAFETY: valid path, interface ID and handler. `activation` points into
    // a box the handler owns; this function holds a reference to the handler
    // during the call, and Windows holds its own until it is done with it.
    let _operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(activation),
            &handler,
        )
    }?;
    let began = Instant::now();
    let activated = loop {
        match answer.recv_timeout(ACTIVATE_POLL) {
            Ok(result) if !cancelled() => break result?,
            Err(mpsc::RecvTimeoutError::Timeout)
                if (wait_out || !cancelled()) && began.elapsed() < ACTIVATE_WAIT => {}
            _ => {
                return Err(windows::core::Error::new(
                    AUDCLNT_E_DEVICE_INVALIDATED,
                    "process loopback activation did not finish",
                ))
            }
        }
    };
    let client: IAudioClient = activated.cast()?;
    let requested = PcmFormat::REQUESTED;
    let wave = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM,
        nChannels: requested.channels,
        nSamplesPerSec: requested.rate,
        nAvgBytesPerSec: requested.rate * requested.frame_bytes() as u32,
        nBlockAlign: requested.frame_bytes() as u16,
        wBitsPerSample: (requested.sample_bytes() * 8) as u16,
        cbSize: 0,
    };
    // Read back as the samples will be read, so the two cannot disagree.
    let format = PcmFormat::from_wave(
        wave.wFormatTag,
        wave.nChannels,
        wave.nSamplesPerSec,
        wave.wBitsPerSample,
        wave.nBlockAlign,
    )
    .ok_or_else(|| windows::core::Error::new(E_INVALIDARG, "unreadable capture format"))?;
    // SAFETY: the client is initialised once, with a valid format, and
    // used on this thread only.
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            BUFFER,
            0,
            &wave,
            None,
        )?;
        let event = Event(CreateEventW(None, false, false, PCWSTR::null())?);
        client.SetEventHandle(event.0)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        Ok(Loopback {
            capture,
            client,
            _event: event,
            target,
            format,
            _com: com,
        })
    }
}

/// Open the approved application's process tree. Its process must still be
/// the one listed: same number and same creation time.
pub(crate) fn open_application(
    selection: &Selection,
    control: &Control,
) -> Result<Loopback, Failure> {
    let com = Com::new().ok_or(Failure::StartFailed)?;
    if !supported(build()) {
        return Err(Failure::StartFailed);
    }
    let process = Process::open(selection.pid)
        .filter(|process| process.created() == Some(selection.created))
        .ok_or(Failure::SourceUnavailable)?;
    open(
        com,
        selection.pid,
        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
        Some(process),
        &|| control.is_cancelled(),
        false,
    )
    .map_err(|error| {
        eprintln!(
            "TalkQTE application audio: process loopback refused, code {:#x}.",
            error.code().0
        );
        Failure::StartFailed
    })
}

/// A live session's call audio: every application except TalkQTE's own
/// process tree, so nothing TalkQTE plays is heard. For
/// `system_audio_tap::Handle`, whose Stop sets `cancelled`.
pub(crate) fn open_call_audio(
    chunk_ms: u64,
    cancelled: Arc<AtomicBool>,
) -> Result<(Chunker, Box<dyn TapStream>), TapError> {
    spawn_stream(
        |cancelled| {
            let cancelled = || cancelled.load(Ordering::Acquire);
            let com = Com::new().ok_or(TapError::StartFailed)?;
            if !supported(build()) {
                return Err(TapError::Unsupported);
            }
            // SAFETY: no arguments.
            let own = unsafe { GetCurrentProcessId() };
            open(
                com,
                own,
                PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                None,
                &cancelled,
                // Stop does not wait for this thread, so it stays prompt.
                true,
            )
            .map_err(|error| {
                if !cancelled() {
                    eprintln!(
                        "TalkQTE call audio: process loopback refused, code {:#x}.",
                        error.code().0
                    );
                }
                TapError::StartFailed
            })
        },
        chunk_ms,
        cancelled,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    /// The live-session sequence that crashed TalkQTE on Windows Arm64
    /// (0xc0000409, fast fail 0x23): call audio starts through process
    /// loopback, the microphone delivers nothing, and its 3-second timeout
    /// ends the session within 4 s, stopping and releasing the client. The
    /// process must survive the start, the stop and a few seconds after,
    /// with the heap in use meanwhile.
    ///
    /// Where process loopback cannot start (a machine without the audio
    /// service), only the refusal is checked; the CI Windows runners start it.
    #[test]
    fn call_audio_starts_and_stops_within_four_seconds_without_ending_the_process() {
        match open_call_audio(100, Arc::default()) {
            Ok((chunker, mut stream)) => {
                thread::sleep(Duration::from_secs(3));
                stream.stop();
                drop(chunker);
            }
            Err(error) => assert_eq!(error, TapError::StartFailed),
        }
        for round in 0..40_usize {
            let churn: Vec<Vec<u8>> = (0..512).map(|size| vec![0; size + round]).collect();
            drop(churn);
            thread::sleep(Duration::from_millis(25));
        }
    }

    /// A start already cancelled returns no stream. This cannot tell a
    /// cancelled open from a machine that cannot start process loopback, as
    /// both are refused alike; the fake-client tests cover not starting.
    #[test]
    fn call_audio_cancelled_before_it_opens_is_refused() {
        let result = open_call_audio(100, Arc::new(AtomicBool::new(true)));
        assert!(matches!(result, Err(TapError::StartFailed)));
    }
}
