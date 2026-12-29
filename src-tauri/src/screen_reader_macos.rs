//! macOS's side of `screen_reader`: ScreenCaptureKit for the list of windows
//! and a still picture of one, Vision for the text in it. No network, no file.
//!
//! Only `Access::request` may show a dialog, and only the person's **Allow**
//! calls it. Everything else is preceded by `CGPreflightScreenCaptureAccess`,
//! which shows none (`screen_reader::find`).
//!
//! A picture is one `CGImage`. ScreenCaptureKit hands it over on a queue of
//! its own; there it is only passed on, or let go if the reader has stopped
//! waiting. The system may keep its own copies meanwhile; this can't see them.

use crate::{
    screen_reader::{window::Window, Fault, Screen, Shared},
    screen_reader_commands::Grant,
    screen_text::{
        pieces::Piece,
        settle::{Sample, COLUMNS, ROWS},
    },
};
use block2::RcBlock;
use objc2::{
    rc::{autoreleasepool, Retained},
    AnyThread,
};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGInterpolationQuality, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess,
};
use objc2_foundation::{NSArray, NSDictionary, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
    SCStreamErrorCode, SCStreamErrorDomain, SCWindow,
};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use std::{
    cell::RefCell,
    ptr::NonNull,
    sync::{
        mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};

/// How long macOS may take to answer. Then the look has failed, and what
/// still comes is let go.
const PATIENCE: Duration = Duration::from_secs(8);
/// How soon a wait for macOS notices that reading was stopped.
const NOTICE: Duration = Duration::from_millis(100);
/// The longer side of a full picture, in pixels, at most. A larger window is
/// made smaller; its text stays far above what recognition needs.
const LONGEST: f64 = 3_840.0;
/// Cells of the grey picture to one cell of a sample, a side.
const FINER: usize = 4;

pub(crate) struct Access;

impl Grant for Access {
    fn supported(&self) -> bool {
        // The app needs macOS 14 anyway; so do still pictures of a window.
        objc2::available!(macos = 14.0)
    }

    fn granted(&self) -> bool {
        CGPreflightScreenCaptureAccess()
    }

    fn request(&self) {
        // Its answer is of no use: the person has not answered yet. It is
        // false too where macOS showed nothing.
        let _ = CGRequestScreenCaptureAccess();
    }

    fn open_settings(&self) -> bool {
        open::that("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            .is_ok()
    }
}

/// Made and used on the reader's thread only.
pub(crate) struct Mac {
    shared: Arc<Shared>,
    /// The windows of the last list, which a picture is taken from.
    listed: RefCell<Vec<Retained<SCWindow>>>,
}

pub(crate) fn screen(shared: Arc<Shared>) -> Mac {
    // Behind the call: recognition may use every core for a moment.
    // SAFETY: changes the class of the calling thread only.
    let _ = unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
    Mac {
        shared,
        listed: RefCell::default(),
    }
}

pub(crate) struct Picture(CFRetained<CGImage>);

/// An object that the framework made on its queue, on its way to the reader.
struct Crossing<T>(T);

// SAFETY: the list of windows is made for its one receiver, is not changed
// after, and is used and released by the thread that takes it from here, or
// released where the send failed.
unsafe impl Send for Crossing<Retained<SCShareableContent>> {}
// SAFETY: a CGImage does not change and may be used from any thread, as the
// binding says too.
unsafe impl Send for Crossing<CFRetained<CGImage>> {}

/// Only an error's domain and code are looked at; its text goes nowhere.
fn fault(error: Option<&NSError>) -> Fault {
    let declined = error.is_some_and(|error| {
        error.code() == SCStreamErrorCode::UserDeclined.0
            // SAFETY: a constant string of the framework.
            && error.domain().isEqualToString(unsafe { SCStreamErrorDomain })
    });
    if declined {
        Fault::NoAccess
    } else {
        Fault::Failed
    }
}

type Answer<T> = Result<Crossing<T>, Fault>;

/// A place for one answer. If nobody waits any more, `try_send` gives the
/// answer back and it is released on the spot.
fn place<T>() -> (SyncSender<Answer<T>>, Receiver<Answer<T>>) {
    sync_channel(1)
}

impl Mac {
    fn answer<T>(&self, answered: &Receiver<Answer<T>>) -> Result<T, Fault> {
        let asked = Instant::now();
        loop {
            if self.shared.stopped() {
                return Err(Fault::Stopped);
            }
            match answered.recv_timeout(NOTICE) {
                Ok(answer) => return answer.map(|crossing| crossing.0),
                Err(RecvTimeoutError::Timeout) if asked.elapsed() < PATIENCE => {}
                Err(_) => return Err(Fault::Failed),
            }
        }
    }

    /// A still picture of `window` alone: no other window over it, no cursor.
    fn capture(
        &self,
        window: &Window,
        size: impl FnOnce(CGSize, f64) -> CGSize,
    ) -> Result<CFRetained<CGImage>, Fault> {
        let listed = self.listed.borrow();
        // SAFETY: property reads and calls on objects of this thread, on a
        // system that has them (`Access::supported`). The block owns only the
        // end of a channel.
        unsafe {
            let window = listed
                .iter()
                .find(|listed| listed.windowID() == window.id)
                .ok_or(Fault::Failed)?;
            let filter =
                SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window);
            let size = size(filter.contentRect().size, filter.pointPixelScale().into());
            let configuration = SCStreamConfiguration::new();
            configuration.setWidth(size.width.max(1.0) as usize);
            configuration.setHeight(size.height.max(1.0) as usize);
            configuration.setScalesToFit(true);
            configuration.setShowsCursor(false);
            configuration.setIgnoreShadowsSingleWindow(true);
            if objc2::available!(macos = 14.2) {
                configuration.setIncludeChildWindows(false);
            }
            let (answer, answered) = place();
            let completion = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
                let _ = answer.try_send(match NonNull::new(image) {
                    Some(image) if error.is_null() => Ok(Crossing(CFRetained::retain(image))),
                    _ => Err(fault(error.as_ref())),
                });
            });
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &configuration,
                Some(&completion),
            );
            self.answer(&answered)
        }
    }
}

/// The size of a small picture for a sample: as the window is shaped, and
/// twice as fine as the sample's grid at least.
fn small(points: CGSize, _: f64) -> CGSize {
    let (columns, rows) = (2.0 * COLUMNS as f64, 2.0 * ROWS as f64);
    let scale = (columns / points.width.max(1.0)).max(rows / points.height.max(1.0));
    scaled(points, scale)
}

/// Every pixel of the window, up to `LONGEST`.
fn full(points: CGSize, pixels: f64) -> CGSize {
    let longer = points.width.max(points.height).max(1.0);
    scaled(points, pixels.min(LONGEST / longer))
}

fn scaled(size: CGSize, by: f64) -> CGSize {
    CGSize::new((size.width * by).round(), (size.height * by).round())
}

/// `image` drawn over the sample's grid, in grey.
fn grey(image: &CGImage) -> Result<Sample, Fault> {
    const WIDE: usize = COLUMNS * FINER;
    const HIGH: usize = ROWS * FINER;
    let mut cells = vec![0_u8; WIDE * HIGH];
    {
        let space = CGColorSpace::new_device_gray();
        // SAFETY: `cells` holds HIGH rows of WIDE bytes, one a pixel, and
        // outlives the context, which this block drops.
        let context = unsafe {
            CGBitmapContextCreate(
                cells.as_mut_ptr().cast(),
                WIDE,
                HIGH,
                8,
                WIDE,
                space.as_deref(),
                CGImageAlphaInfo::None.0,
            )
        }
        .ok_or(Fault::Failed)?;
        CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
        let all = CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(WIDE as f64, HIGH as f64),
        );
        CGContext::draw_image(Some(&context), all, Some(image));
    }
    let mut sample = Sample([0; COLUMNS * ROWS]);
    for (at, cell) in sample.0.iter_mut().enumerate() {
        let (row, column) = (at / COLUMNS * FINER, at % COLUMNS * FINER);
        let sum: usize = (row..row + FINER)
            .flat_map(|row| &cells[row * WIDE + column..][..FINER])
            .map(|cell| usize::from(*cell))
            .sum();
        *cell = (sum / (FINER * FINER)) as u8;
    }
    Ok(sample)
}

fn text_in(image: &CGImage) -> Result<Vec<Piece>, Fault> {
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setAutomaticallyDetectsLanguage(true);
    // SAFETY: a valid image and no options.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            image,
            &NSDictionary::new(),
        )
    };
    let requests: Retained<NSArray<VNRequest>> =
        NSArray::from_retained_slice(&[Retained::into_super(Retained::into_super(
            request.clone(),
        ))]);
    handler
        .performRequests_error(&requests)
        .map_err(|_| Fault::Failed)?;
    let found = request.results().ok_or(Fault::Failed)?;
    Ok(found
        .iter()
        .filter_map(|found| {
            let text = found.topCandidates(1).firstObject()?.string().to_string();
            // SAFETY: a plain property. Shares of the picture, from its lower
            // left corner; a piece counts from the upper left.
            let at = unsafe { found.boundingBox() };
            Some(Piece {
                text,
                x: at.origin.x as f32,
                y: (1.0 - at.origin.y - at.size.height) as f32,
                w: at.size.width as f32,
                h: at.size.height as f32,
            })
        })
        .collect())
}

impl Screen for Mac {
    type Picture = Picture;

    fn access(&self) -> bool {
        CGPreflightScreenCaptureAccess()
    }

    fn windows(&self) -> Result<Vec<Window>, Fault> {
        autoreleasepool(|_| {
            let (answer, answered) = place();
            let completion = RcBlock::new(
                move |content: *mut SCShareableContent, error: *mut NSError| {
                    // SAFETY: each is a valid object or null.
                    let _ = answer.try_send(match unsafe { Retained::retain(content) } {
                        Some(content) if error.is_null() => Ok(Crossing(content)),
                        _ => Err(fault(unsafe { error.as_ref() })),
                    });
                },
            );
            // SAFETY: the block owns only the end of a channel. Desktop
            // windows are left out; windows that can't be seen are listed, so
            // that they count.
            unsafe {
                SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                    true, false, &completion,
                );
            }
            let content = self.answer(&answered)?;
            // SAFETY: property reads of the list, on this thread.
            let listed = unsafe { content.windows() }.to_vec();
            let windows = listed.iter().map(|window| unsafe { described(window) });
            let windows = windows.collect();
            *self.listed.borrow_mut() = listed;
            Ok(windows)
        })
    }

    fn sample(&self, window: &Window) -> Result<Sample, Fault> {
        autoreleasepool(|_| grey(&*self.capture(window, small)?))
    }

    fn picture(&self, window: &Window) -> Result<Picture, Fault> {
        autoreleasepool(|_| self.capture(window, full).map(Picture))
    }

    fn coarse(&self, picture: &Picture) -> Result<Sample, Fault> {
        autoreleasepool(|_| grey(&picture.0))
    }

    fn recognise(&self, picture: Picture) -> Result<Vec<Piece>, Fault> {
        // The pool ends first, and with it all that Vision held of the
        // picture for this call; then the picture itself goes.
        let pieces = autoreleasepool(|_| text_in(&picture.0));
        drop(picture);
        pieces
    }
}

/// # Safety
/// `window` is a listed window, on the thread that owns the list.
unsafe fn described(window: &SCWindow) -> Window {
    let owner = window.owningApplication();
    let size = window.frame().size;
    Window {
        id: window.windowID(),
        pid: owner.as_ref().map_or(-1, |owner| owner.processID()),
        owner: owner.map_or_else(String::new, |owner| owner.bundleIdentifier().to_string()),
        title: window
            .title()
            .map(|title| title.to_string())
            .filter(|title| !title.trim().is_empty()),
        on_screen: window.isOnScreen(),
        ordinary: window.windowLayer() == 0,
        size: (size.width.max(0.0) as u32, size.height.max(0.0) as u32),
    }
}

#[cfg(test)]
#[path = "screen_reader/vision_tests.rs"]
mod tests;
