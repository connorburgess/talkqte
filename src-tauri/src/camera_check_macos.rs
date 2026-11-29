//! macOS 14+ AVFoundation camera preview adapter (video-only, in-memory JPEG).
//!
//! Uses only Apple system frameworks (`AVFoundation`, `CoreMedia`, `CoreVideo`,
//! `CoreImage`, `CoreGraphics`) through existing `objc2` bindings—no new third-
//! party crates, no audio inputs, no file outputs, and no disk writes.

use crate::camera_check::{
    ActiveStream, CameraBackend, CleanupOutcome, FrameSink, NativeDevice, OpenError, Permission,
    MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH, MAX_JPEG_BYTES, MIN_FRAME_INTERVAL,
};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::{
    class, define_class, msg_send,
    rc::{autoreleasepool, Retained},
    runtime::{AnyObject, Bool},
    sel, AnyThread, DefinedClass, Encode, Encoding,
};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeVideo};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString,
};
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVCaptureDeviceTypeBuiltInWideAngleCamera: *const NSString;
    static AVCaptureDeviceTypeExternal: *const NSString;
    static AVCaptureDeviceTypeContinuityCamera: *const NSString;
    static AVCaptureSessionPreset640x480: *const NSString;
    static AVCaptureSessionPresetMedium: *const NSString;
    static AVCaptureDeviceWasDisconnectedNotification: *const NSString;
    static AVCaptureSessionRuntimeErrorNotification: *const NSString;
}

#[link(name = "CoreMedia", kind = "framework")]
extern "C" {
    fn CMSampleBufferGetImageBuffer(sbuf: *const c_void) -> *const c_void;
}

#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: *const NSString;
    fn CVPixelBufferGetWidth(pixel_buffer: *const c_void) -> usize;
    fn CVPixelBufferGetHeight(pixel_buffer: *const c_void) -> usize;
}

#[link(name = "CoreImage", kind = "framework")]
extern "C" {}

#[link(name = "ImageIO", kind = "framework")]
extern "C" {
    static kCGImageDestinationLossyCompressionQuality: *const NSString;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *const c_void;
    fn CGColorSpaceRelease(space: *const c_void);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AffineTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

// SAFETY: Matches Apple's 64-bit `CGAffineTransform` C struct layout and ObjC encoding.
unsafe impl Encode for AffineTransform {
    const ENCODING: Encoding = Encoding::Struct("CGAffineTransform", &[f64::ENCODING; 6]);
}

const PIXEL_FORMAT_32BGRA: u32 = 0x4247_5241; // 'BGRA'
const JPEG_QUALITY_PRIMARY: f64 = 0.70;
const JPEG_QUALITY_FALLBACK: f64 = 0.48;

struct ColorSpaceGuard(*const c_void);
unsafe impl Send for ColorSpaceGuard {}
unsafe impl Sync for ColorSpaceGuard {}
impl Drop for ColorSpaceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: created via CGColorSpaceCreateWithName.
            unsafe { CGColorSpaceRelease(self.0) };
        }
    }
}

struct OutputIvars {
    sink: Arc<dyn FrameSink>,
    stopped: Arc<AtomicBool>,
    encoding: AtomicBool,
    last_encoded: Mutex<Option<Instant>>,
    ci_context: Retained<AnyObject>,
    color_space: ColorSpaceGuard,
}

// SAFETY: `ci_context` (CIContext) is thread-safe per Apple documentation;
// callbacks are serialized on a single serial dispatch queue and guarded by
// `encoding` + `stopped`.
unsafe impl Send for OutputIvars {}
unsafe impl Sync for OutputIvars {}

define_class!(
    // SAFETY: NSObject subclass whose ivars use thread-safe synchronization;
    // AVFoundation invokes `captureOutput:didOutputSampleBuffer:fromConnection:`
    // on the dedicated serial dispatch queue.
    #[unsafe(super = NSObject)]
    #[name = "TalkQTECameraCheckOutput"]
    #[ivars = OutputIvars]
    struct CameraOutputDelegate;

    unsafe impl NSObjectProtocol for CameraOutputDelegate {}

    impl CameraOutputDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        unsafe fn did_output_sample_buffer(
            &self,
            _output: *mut AnyObject,
            sample_buffer: *const c_void,
            _connection: *mut AnyObject,
        ) {
            self.ivars().handle_sample_buffer(sample_buffer);
        }
    }
);

impl CameraOutputDelegate {
    fn new(sink: Arc<dyn FrameSink>, stopped: Arc<AtomicBool>) -> Option<Retained<Self>> {
        autoreleasepool(|_| {
            let ci_context: Option<Retained<AnyObject>> =
                unsafe { msg_send![class!(CIContext), context] };
            let ci_context = ci_context?;
            // SAFETY: kCGColorSpaceSRGB is a static CoreGraphics constant.
            let cs = unsafe { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) };
            if cs.is_null() {
                return None;
            }
            let this = Self::alloc().set_ivars(OutputIvars {
                sink,
                stopped,
                encoding: AtomicBool::new(false),
                last_encoded: Mutex::new(None),
                ci_context,
                color_space: ColorSpaceGuard(cs),
            });
            // SAFETY: NSObject initialization with initialized ivars.
            Some(unsafe { msg_send![super(this), init] })
        })
    }
}

impl OutputIvars {
    fn handle_sample_buffer(&self, sample_buffer: *const c_void) {
        if sample_buffer.is_null() || self.stopped.load(Ordering::Acquire) {
            return;
        }
        // Single-slot drop-while-busy + ~15 fps throttle before touching CoreImage.
        if self.encoding.swap(true, Ordering::AcqRel) {
            return;
        }
        struct Reset<'a>(&'a AtomicBool);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _reset = Reset(&self.encoding);

        let now = Instant::now();
        if let Ok(mut last) = self.last_encoded.try_lock() {
            if last.is_some_and(|prev| now.saturating_duration_since(prev) < MIN_FRAME_INTERVAL) {
                return;
            }
            *last = Some(now);
        } else {
            return;
        }

        autoreleasepool(|_| {
            // SAFETY: sample_buffer is borrowed for the duration of this callback.
            let pixel_buffer = unsafe { CMSampleBufferGetImageBuffer(sample_buffer) };
            if pixel_buffer.is_null() {
                return;
            }
            let src_w = unsafe { CVPixelBufferGetWidth(pixel_buffer) } as u32;
            let src_h = unsafe { CVPixelBufferGetHeight(pixel_buffer) } as u32;
            if src_w == 0 || src_h == 0 {
                return;
            }
            let image: Option<Retained<AnyObject>> =
                unsafe { msg_send![class!(CIImage), imageWithCVPixelBuffer: pixel_buffer] };
            let Some(mut image) = image else {
                return;
            };

            // Enforce actual output dimensions <= 640x480 regardless of camera preset.
            let (out_w, out_h) = if src_w > MAX_FRAME_WIDTH || src_h > MAX_FRAME_HEIGHT {
                let scale_x = MAX_FRAME_WIDTH as f64 / src_w as f64;
                let scale_y = MAX_FRAME_HEIGHT as f64 / src_h as f64;
                let scale = scale_x.min(scale_y);
                let transform = AffineTransform {
                    a: scale,
                    b: 0.0,
                    c: 0.0,
                    d: scale,
                    tx: 0.0,
                    ty: 0.0,
                };
                let scaled: Option<Retained<AnyObject>> =
                    unsafe { msg_send![&*image, imageByApplyingTransform: transform] };
                let Some(scaled) = scaled else {
                    return;
                };
                image = scaled;
                let extent: CGRect = unsafe { msg_send![&*image, extent] };
                let w = extent.size.width.round().max(1.0) as u32;
                let h = extent.size.height.round().max(1.0) as u32;
                if w > MAX_FRAME_WIDTH || h > MAX_FRAME_HEIGHT {
                    let crop = CGRect::new(
                        CGPoint::new(extent.origin.x, extent.origin.y),
                        CGSize::new(
                            w.min(MAX_FRAME_WIDTH) as f64,
                            h.min(MAX_FRAME_HEIGHT) as f64,
                        ),
                    );
                    let cropped: Option<Retained<AnyObject>> =
                        unsafe { msg_send![&*image, imageByCroppingToRect: crop] };
                    let Some(cropped) = cropped else {
                        return;
                    };
                    image = cropped;
                    (w.min(MAX_FRAME_WIDTH), h.min(MAX_FRAME_HEIGHT))
                } else {
                    (w, h)
                }
            } else {
                (src_w, src_h)
            };

            if self.stopped.load(Ordering::Acquire) {
                return;
            }
            for quality in [JPEG_QUALITY_PRIMARY, JPEG_QUALITY_FALLBACK] {
                let Some(bytes) = self.encode_jpeg(&image, quality) else {
                    continue;
                };
                if bytes.len() <= MAX_JPEG_BYTES {
                    if !self.stopped.load(Ordering::Acquire) {
                        self.sink.on_frame(out_w, out_h, &bytes);
                    }
                    return;
                }
            }
        });
    }

    fn encode_jpeg(&self, image: &AnyObject, quality: f64) -> Option<Vec<u8>> {
        unsafe {
            let quality_key = kCGImageDestinationLossyCompressionQuality;
            if quality_key.is_null() {
                return None;
            }
            let num = NSNumber::new_f64(quality);
            let options = NSDictionary::from_slices(&[&*quality_key], &[&*num]);
            let data: Option<Retained<AnyObject>> = msg_send![
                &*self.ci_context,
                JPEGRepresentationOfImage: image,
                colorSpace: self.color_space.0,
                options: &*options
            ];
            let data = data?;
            let len: usize = msg_send![&*data, length];
            if len == 0 || len > MAX_JPEG_BYTES * 2 {
                return None;
            }
            let ptr: *const c_void = msg_send![&*data, bytes];
            if ptr.is_null() {
                return None;
            }
            Some(std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec())
        }
    }
}

struct NotificationToken {
    center: Retained<AnyObject>,
    token: Retained<AnyObject>,
}

// SAFETY: tokens are released on cleanup via removeObserver:.
unsafe impl Send for NotificationToken {}
impl Drop for NotificationToken {
    fn drop(&mut self) {
        autoreleasepool(|_| unsafe {
            let _: () = msg_send![&*self.center, removeObserver: &*self.token];
        });
    }
}

struct MacActiveStream {
    session: Retained<AnyObject>,
    input: Retained<AnyObject>,
    output: Retained<AnyObject>,
    _delegate: Retained<CameraOutputDelegate>,
    queue: DispatchRetained<DispatchQueue>,
    stopped: Arc<AtomicBool>,
    observers: Vec<NotificationToken>,
}

// SAFETY: `MacActiveStream` owns its AVFoundation objects exclusively and
// tears them down once on the blocking cleanup worker.
unsafe impl Send for MacActiveStream {}

/// Enqueues a drain barrier on the dedicated serial sample-buffer queue and
/// waits until that barrier actually runs. Never treats a timeout as confirmed
/// cleanup: returns `true` only on actual drain acknowledgement and `false`
/// only if the closure was dropped without executing.
fn drain_serial_queue(queue: &DispatchQueue) -> bool {
    let (tx, rx) = mpsc::channel();
    queue.exec_async(move || {
        let _ = tx.send(());
    });
    rx.recv().is_ok()
}

impl ActiveStream for MacActiveStream {
    fn stop(mut self: Box<Self>) -> CleanupOutcome {
        self.stopped.store(true, Ordering::Release);
        self.observers.clear();
        autoreleasepool(|_| unsafe {
            let _: () = msg_send![&*self.session, stopRunning];
            let _: () = msg_send![
                &*self.output,
                setSampleBufferDelegate: std::ptr::null::<AnyObject>(),
                queue: std::ptr::null::<AnyObject>()
            ];
            let _: () = msg_send![&*self.session, beginConfiguration];
            let _: () = msg_send![&*self.session, removeOutput: &*self.output];
            let _: () = msg_send![&*self.session, removeInput: &*self.input];
            let _: () = msg_send![&*self.session, commitConfiguration];
        });
        // Keep `self` (delegate, CoreImage context, color space, session,
        // output, queue) alive until the serial callback queue actually drains.
        if drain_serial_queue(&self.queue) {
            CleanupOutcome::Released
        } else {
            CleanupOutcome::Unconfirmed(self)
        }
    }
}

pub struct MacCameraBackend;

impl MacCameraBackend {
    pub fn new() -> Self {
        Self
    }
}

fn nsstring_to_string(value: Option<Retained<NSString>>) -> Option<String> {
    value.map(|s| s.to_string())
}

fn discover_video_devices() -> Vec<(Retained<AnyObject>, NativeDevice)> {
    autoreleasepool(|_| unsafe {
        let Some(video_type) = AVMediaTypeVideo else {
            return Vec::new();
        };
        let default_device: Option<Retained<AnyObject>> =
            msg_send![class!(AVCaptureDevice), defaultDeviceWithMediaType: video_type];
        let default_uid = default_device
            .as_ref()
            .and_then(|d| nsstring_to_string(msg_send![&**d, uniqueID]));

        let mut types: Vec<&NSString> = Vec::new();
        for ptr in [
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
            AVCaptureDeviceTypeExternal,
            AVCaptureDeviceTypeContinuityCamera,
        ] {
            if !ptr.is_null() {
                types.push(&*ptr);
            }
        }
        if types.is_empty() {
            return Vec::new();
        }
        let type_array = NSArray::from_slice(&types);
        // AVCaptureDevicePositionUnspecified = 0
        let discovery: Option<Retained<AnyObject>> = msg_send![
            class!(AVCaptureDeviceDiscoverySession),
            discoverySessionWithDeviceTypes: &*type_array,
            mediaType: video_type,
            position: 0_isize
        ];
        let Some(discovery) = discovery else {
            return Vec::new();
        };
        let devices: Option<Retained<NSArray<AnyObject>>> = msg_send![&*discovery, devices];
        let Some(devices) = devices else {
            return Vec::new();
        };
        let count: usize = msg_send![&*devices, count];
        let mut out = Vec::with_capacity(count);
        for index in 0..count {
            let obj: *mut AnyObject = msg_send![&*devices, objectAtIndex: index];
            if obj.is_null() {
                continue;
            }
            let Some(retained) = Retained::retain(obj) else {
                continue;
            };
            let Some(uid) = nsstring_to_string(msg_send![&*retained, uniqueID]) else {
                continue;
            };
            let label = nsstring_to_string(msg_send![&*retained, localizedName])
                .unwrap_or_else(|| "Camera".into());
            let is_default = default_uid.as_deref() == Some(uid.as_str());
            out.push((
                retained,
                NativeDevice {
                    native_id: uid,
                    label,
                    is_default,
                },
            ));
        }
        // Keep the system default first so deterministic selection matches macOS.
        out.sort_by_key(|(_, d)| (!d.is_default, d.label.clone()));
        out
    })
}

fn observe_notification(
    name: *const NSString,
    object: &AnyObject,
    callback: impl Fn() + Send + Sync + 'static,
) -> Option<NotificationToken> {
    if name.is_null() {
        return None;
    }
    autoreleasepool(|_| unsafe {
        let center: Option<Retained<AnyObject>> =
            msg_send![class!(NSNotificationCenter), defaultCenter];
        let center = center?;
        let block = RcBlock::new(move |_notification: *mut AnyObject| {
            callback();
        });
        let token: Option<Retained<AnyObject>> = msg_send![
            &*center,
            addObserverForName: &*name,
            object: object,
            queue: std::ptr::null::<AnyObject>(),
            usingBlock: &*block
        ];
        token.map(|token| NotificationToken { center, token })
    })
}

impl CameraBackend for MacCameraBackend {
    fn supported(&self) -> bool {
        true
    }

    fn request_permission(&self) -> Permission {
        autoreleasepool(|_| unsafe {
            let Some(video) = AVMediaTypeVideo else {
                return Permission::Unavailable;
            };
            match AVCaptureDevice::authorizationStatusForMediaType(video) {
                AVAuthorizationStatus::Authorized => Permission::Granted,
                AVAuthorizationStatus::NotDetermined => {
                    let (tx, rx) = mpsc::channel::<bool>();
                    let block = RcBlock::new(move |allowed: Bool| {
                        let _ = tx.send(allowed.as_bool());
                    });
                    AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &block);
                    match rx.recv_timeout(Duration::from_secs(60)) {
                        Ok(true) => Permission::Granted,
                        _ => Permission::Denied,
                    }
                }
                _ => Permission::Denied,
            }
        })
    }

    fn list_devices(&self) -> Vec<NativeDevice> {
        discover_video_devices()
            .into_iter()
            .map(|(_, info)| info)
            .collect()
    }

    fn open(
        &self,
        native_device_id: Option<&str>,
        sink: Arc<dyn FrameSink>,
    ) -> Result<(NativeDevice, Box<dyn ActiveStream>), OpenError> {
        let devices = discover_video_devices();
        let (device_obj, device_info) = match native_device_id {
            Some(wanted) => devices
                .into_iter()
                .find(|(_, info)| info.native_id == wanted)
                .ok_or(OpenError::Missing)?,
            None => devices.into_iter().next().ok_or(OpenError::Missing)?,
        };

        autoreleasepool(|_| unsafe {
            let mut err_ptr: *mut NSError = std::ptr::null_mut();
            let input: Option<Retained<AnyObject>> = msg_send![
                class!(AVCaptureDeviceInput),
                deviceInputWithDevice: &*device_obj,
                error: &mut err_ptr
            ];
            let Some(input) = input else {
                return Err(OpenError::Busy);
            };

            let session: Option<Retained<AnyObject>> = msg_send![class!(AVCaptureSession), new];
            let Some(session) = session else {
                return Err(OpenError::Failed("Could not create camera session.".into()));
            };

            let output: Option<Retained<AnyObject>> =
                msg_send![class!(AVCaptureVideoDataOutput), new];
            let Some(output) = output else {
                return Err(OpenError::Failed(
                    "Could not configure camera output.".into(),
                ));
            };

            let stopped = Arc::new(AtomicBool::new(false));
            let Some(delegate) = CameraOutputDelegate::new(Arc::clone(&sink), Arc::clone(&stopped))
            else {
                return Err(OpenError::Failed(
                    "Could not initialize frame encoder.".into(),
                ));
            };
            // Confirm the delegate responds to the AVFoundation selector BEFORE
            // attaching it to the capture output or starting the session.
            let responds: Bool = msg_send![
                &*delegate,
                respondsToSelector: sel!(captureOutput:didOutputSampleBuffer:fromConnection:)
            ];
            if !responds.as_bool() {
                return Err(OpenError::Failed("Camera delegate unavailable.".into()));
            }
            let queue = DispatchQueue::new("talkqte.camera-check", None);

            let _: () = msg_send![&*session, beginConfiguration];
            for preset in [AVCaptureSessionPreset640x480, AVCaptureSessionPresetMedium] {
                if !preset.is_null() {
                    let can_set: Bool = msg_send![&*session, canSetSessionPreset: &*preset];
                    if can_set.as_bool() {
                        let _: () = msg_send![&*session, setSessionPreset: &*preset];
                        break;
                    }
                }
            }

            let can_add_input: Bool = msg_send![&*session, canAddInput: &*input];
            if !can_add_input.as_bool() {
                let _: () = msg_send![&*session, commitConfiguration];
                return Err(OpenError::Busy);
            }
            let _: () = msg_send![&*session, addInput: &*input];

            let can_add_output: Bool = msg_send![&*session, canAddOutput: &*output];
            if !can_add_output.as_bool() {
                let _: () = msg_send![&*session, removeInput: &*input];
                let _: () = msg_send![&*session, commitConfiguration];
                return Err(OpenError::Failed("Could not attach video output.".into()));
            }

            if !kCVPixelBufferPixelFormatTypeKey.is_null() {
                let fmt = NSNumber::new_u32(PIXEL_FORMAT_32BGRA);
                let video_settings =
                    NSDictionary::from_slices(&[&*kCVPixelBufferPixelFormatTypeKey], &[&*fmt]);
                let _: () = msg_send![&*output, setVideoSettings: &*video_settings];
            }
            let _: () = msg_send![&*output, setAlwaysDiscardsLateVideoFrames: Bool::YES];
            let queue_ptr = std::ptr::from_ref::<DispatchQueue>(&*queue).cast::<AnyObject>();
            let _: () = msg_send![
                &*output,
                setSampleBufferDelegate: &*delegate,
                queue: queue_ptr
            ];
            let _: () = msg_send![&*session, addOutput: &*output];
            let _: () = msg_send![&*session, commitConfiguration];

            let mut observers = Vec::new();
            let disc_sink = Arc::clone(&sink);
            let disc_stopped = Arc::clone(&stopped);
            if let Some(token) = observe_notification(
                AVCaptureDeviceWasDisconnectedNotification,
                &device_obj,
                move || {
                    if !disc_stopped.load(Ordering::Acquire) {
                        disc_sink.on_disconnected();
                    }
                },
            ) {
                observers.push(token);
            }
            let err_sink = Arc::clone(&sink);
            let err_stopped = Arc::clone(&stopped);
            if let Some(token) = observe_notification(
                AVCaptureSessionRuntimeErrorNotification,
                &session,
                move || {
                    if !err_stopped.load(Ordering::Acquire) {
                        err_sink.on_runtime_error(
                            "Camera preview stopped due to a macOS camera error. Try again.".into(),
                        );
                    }
                },
            ) {
                observers.push(token);
            }

            // Wrap ownership in `MacActiveStream` immediately after attaching
            // delegate/output/observers so every post-attach failure uses the
            // exact same confirmed-drain cleanup path.
            let stream = Box::new(MacActiveStream {
                session,
                input,
                output,
                _delegate: delegate,
                queue,
                stopped,
                observers,
            });

            let _: () = msg_send![&*stream.session, startRunning];
            let is_running: Bool = msg_send![&*stream.session, isRunning];
            if !is_running.as_bool() {
                return match stream.stop() {
                    CleanupOutcome::Released => Err(OpenError::Busy),
                    CleanupOutcome::Unconfirmed(retained) => {
                        Err(OpenError::UnconfirmedCleanup(retained))
                    }
                };
            }

            let stream: Box<dyn ActiveStream> = stream;
            Ok((device_info, stream))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_queue_drain_waits_for_held_callback_before_returning() {
        let queue = DispatchQueue::new("talkqte.camera-check.test-drain", None);
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let cb_finished = Arc::new(AtomicBool::new(false));
        let cb_finished_in_cb = Arc::clone(&cb_finished);

        queue.exec_async(move || {
            let _ = entered_tx.send(());
            let _ = release_rx.recv();
            cb_finished_in_cb.store(true, Ordering::Release);
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        let drain_returned = Arc::new(AtomicBool::new(false));
        let drain_returned_check = Arc::clone(&drain_returned);
        let cb_finished_check = Arc::clone(&cb_finished);
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            // While the serial callback is still running, drain MUST NOT have returned.
            assert!(!drain_returned_check.load(Ordering::Acquire));
            assert!(!cb_finished_check.load(Ordering::Acquire));
            release_tx.send(()).unwrap();
        });

        let drained = drain_serial_queue(&queue);
        drain_returned.store(true, Ordering::Release);
        releaser.join().unwrap();

        assert!(drained);
        assert!(cb_finished.load(Ordering::Acquire));
    }
}
