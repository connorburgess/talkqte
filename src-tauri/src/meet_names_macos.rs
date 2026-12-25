//! macOS side of the Meet names reader: the Accessibility permission and
//! Chrome's front window, through the public accessibility client API
//! (`AXUIElement`, ApplicationServices). It only reads. It never sets an
//! attribute (in particular not `AXEnhancedUserInterface`), performs an
//! action, or posts an event to another app.
//!
//! Nothing here runs unless the check in Settings is pressed. None of it has
//! been run against Chrome yet: tests may not read the windows of the Mac
//! they run on, so they cover only the string handling, the type check and
//! which answers count as failed requests.

use crate::meet_names::check::{Access, Backend, NoWindow};
use crate::meet_names::{Attribute, Node};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

type CfRef = *const c_void;
type CfIndex = isize;

#[repr(C)]
struct CfRange {
    location: CfIndex,
    length: CfIndex,
}

const UTF8: u32 = 0x0800_0100;
const AX_SUCCESS: i32 = 0;
/// `kAXErrorAttributeUnsupported`: the element has no such attribute.
const AX_ATTRIBUTE_UNSUPPORTED: i32 = -25205;
/// `kAXErrorNoValue`: the attribute is there and empty.
const AX_NO_VALUE: i32 = -25212;
/// Longest a single request may take before the system gives it up, asked
/// for on the system-wide element, where `AXUIElement.h` says it holds for
/// every request this process makes. Nothing else in the app makes
/// accessibility requests. What the limit does against a Chrome that has
/// stopped answering has not been measured.
const MESSAGE_TIMEOUT_SECONDS: f32 = 0.25;
const CHROME: &str = "com.google.Chrome";

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: CfRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFRelease(value: CfRef);
    fn CFRetain(value: CfRef) -> CfRef;
    fn CFGetTypeID(value: CfRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFURLGetTypeID() -> usize;
    fn CFStringCreateWithBytes(
        allocator: CfRef,
        bytes: *const u8,
        length: CfIndex,
        encoding: u32,
        external: u8,
    ) -> CfRef;
    fn CFStringGetLength(string: CfRef) -> CfIndex;
    fn CFStringGetBytes(
        string: CfRef,
        range: CfRange,
        encoding: u32,
        loss_byte: u8,
        external: u8,
        buffer: *mut u8,
        capacity: CfIndex,
        used: *mut CfIndex,
    ) -> CfIndex;
    fn CFArrayGetCount(array: CfRef) -> CfIndex;
    fn CFArrayGetValueAtIndex(array: CfRef, index: CfIndex) -> CfRef;
    fn CFURLGetString(url: CfRef) -> CfRef;
    fn CFDictionaryCreate(
        allocator: CfRef,
        keys: *const CfRef,
        values: *const CfRef,
        count: CfIndex,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CfRef;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: CfRef;
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CfRef) -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> CfRef;
    fn AXUIElementCreateSystemWide() -> CfRef;
    fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementSetMessagingTimeout(element: CfRef, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(element: CfRef, attribute: CfRef, value: *mut CfRef) -> i32;
    fn AXUIElementCopyAttributeValues(
        element: CfRef,
        attribute: CfRef,
        index: CfIndex,
        max: CfIndex,
        values: *mut CfRef,
    ) -> i32;
}

/// An owned Core Foundation object, released on drop.
struct Owned(CfRef);

impl Owned {
    /// Takes ownership of a reference a Create or Copy function returned.
    fn created(value: CfRef) -> Option<Self> {
        (!value.is_null()).then_some(Owned(value))
    }
    /// Keeps a borrowed reference alive.
    fn retained(value: CfRef) -> Option<Self> {
        if value.is_null() {
            return None;
        }
        // SAFETY: `value` is a live Core Foundation object borrowed from a
        // container the caller still holds.
        Some(Owned(unsafe { CFRetain(value) }))
    }
    fn is(&self, type_id: usize) -> bool {
        // SAFETY: `self.0` is a live Core Foundation object.
        unsafe { CFGetTypeID(self.0) == type_id }
    }
}

impl Clone for Owned {
    fn clone(&self) -> Self {
        // SAFETY: `self.0` is a live Core Foundation object.
        Owned(unsafe { CFRetain(self.0) })
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: this value owns one reference to a live object.
        unsafe { CFRelease(self.0) }
    }
}

fn cf_string(text: &str) -> Option<Owned> {
    // SAFETY: the pointer and length describe `text`, which is valid UTF-8
    // and outlives the call; the result is an owned object or null.
    Owned::created(unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            text.as_ptr(),
            text.len() as CfIndex,
            UTF8,
            0,
        )
    })
}

/// At most the first `max_chars` UTF-16 units of a string, so a huge label
/// is never copied whole.
fn string_prefix(string: &Owned, max_chars: usize) -> Option<String> {
    // SAFETY: the type is checked before the object is used as a string.
    if !string.is(unsafe { CFStringGetTypeID() }) {
        return None;
    }
    // SAFETY: `string` is a live CFString.
    let length = unsafe { CFStringGetLength(string.0) };
    let take = usize::try_from(length).ok()?.min(max_chars);
    if take == 0 {
        return None;
    }
    // One UTF-16 unit is at most three bytes of UTF-8.
    let mut buffer = vec![0u8; take * 3];
    let mut used: CfIndex = 0;
    // SAFETY: the range lies inside the string, and the buffer is as long as
    // the capacity passed.
    unsafe {
        CFStringGetBytes(
            string.0,
            CfRange {
                location: 0,
                length: take as CfIndex,
            },
            UTF8,
            b'?',
            0,
            buffer.as_mut_ptr(),
            buffer.len() as CfIndex,
            &mut used,
        );
    }
    buffer.truncate(usize::try_from(used).ok()?.min(buffer.len()));
    Some(String::from_utf8_lossy(&buffer).into_owned())
}

/// Whether an answer other than success means the request itself failed
/// (timed out, could not complete, element gone), not that the element
/// simply has nothing under that name.
fn is_failure(result: i32) -> bool {
    !matches!(result, AX_SUCCESS | AX_ATTRIBUTE_UNSUPPORTED | AX_NO_VALUE)
}

/// One element of Chrome's accessibility tree, with the count of failed
/// requests it shares with every element reached from the same window.
#[derive(Clone)]
pub struct Element {
    object: Owned,
    failed: Arc<AtomicUsize>,
}

impl Element {
    /// `None` unless `object` really is an accessibility element.
    fn checked(object: Owned, failed: &Arc<AtomicUsize>) -> Option<Self> {
        // SAFETY: the type is checked before the object is used as an
        // element.
        object
            .is(unsafe { AXUIElementGetTypeID() })
            .then(|| Element {
                object,
                failed: failed.clone(),
            })
    }

    fn note(&self, result: i32) {
        if is_failure(result) {
            self.failed.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn attribute(&self, name: &str) -> Option<Owned> {
        let name = cf_string(name)?;
        let mut value: CfRef = std::ptr::null();
        // SAFETY: the element and attribute name are live; `value` receives
        // an owned object only on success.
        let result = unsafe { AXUIElementCopyAttributeValue(self.object.0, name.0, &mut value) };
        self.note(result);
        if result != AX_SUCCESS {
            return None;
        }
        Owned::created(value)
    }
}

impl Node for Element {
    fn role(&self) -> Option<String> {
        string_prefix(&self.attribute("AXRole")?, 64)
    }

    fn text(&self, attribute: Attribute, max_chars: usize) -> Option<String> {
        let name = match attribute {
            Attribute::Title => "AXTitle",
            Attribute::Description => "AXDescription",
            Attribute::Value => "AXValue",
        };
        // A value that is not a string (a number, a range) is not text.
        string_prefix(&self.attribute(name)?, max_chars)
    }

    fn url(&self, max_chars: usize) -> Option<String> {
        let value = self.attribute("AXURL")?;
        // SAFETY: the type is checked before the object is used as a URL.
        if !value.is(unsafe { CFURLGetTypeID() }) {
            return string_prefix(&value, max_chars);
        }
        // SAFETY: `value` is a live CFURL; the string it returns is borrowed
        // from it and retained before use.
        let string = Owned::retained(unsafe { CFURLGetString(value.0) })?;
        string_prefix(&string, max_chars)
    }

    fn children(&self, max: usize) -> Vec<Self> {
        let Some(name) = cf_string("AXChildren") else {
            return Vec::new();
        };
        let Ok(max) = CfIndex::try_from(max) else {
            return Vec::new();
        };
        let mut values: CfRef = std::ptr::null();
        // SAFETY: the element and attribute name are live; at most `max`
        // children are copied, into an owned array on success.
        let result =
            unsafe { AXUIElementCopyAttributeValues(self.object.0, name.0, 0, max, &mut values) };
        self.note(result);
        if result != AX_SUCCESS {
            return Vec::new();
        }
        let Some(array) = Owned::created(values) else {
            return Vec::new();
        };
        // SAFETY: the type is checked before the object is used as an array.
        if !array.is(unsafe { CFArrayGetTypeID() }) {
            return Vec::new();
        }
        // SAFETY: `array` is a live CFArray.
        let count = unsafe { CFArrayGetCount(array.0) }.clamp(0, max);
        (0..count)
            // SAFETY: the index is inside the array, which holds the
            // element until it is retained here.
            .filter_map(|index| Owned::retained(unsafe { CFArrayGetValueAtIndex(array.0, index) }))
            .filter_map(|child| Element::checked(child, &self.failed))
            .collect()
    }

    fn failures(&self) -> usize {
        self.failed.load(Ordering::Relaxed)
    }
}

/// Puts the time limit on every accessibility request this process makes.
/// False when the system refused it.
fn limit_request_time() -> bool {
    // SAFETY: creating the system-wide element has no side effect; the
    // result is an owned object or null.
    let Some(system) = Owned::created(unsafe { AXUIElementCreateSystemWide() }) else {
        return false;
    };
    // SAFETY: `system` is a live element; the call changes only how long
    // this process waits for an answer.
    unsafe { AXUIElementSetMessagingTimeout(system.0, MESSAGE_TIMEOUT_SECONDS) == AX_SUCCESS }
}

fn chrome_pid() -> Option<i32> {
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::NSString;
    objc2::rc::autoreleasepool(|_| {
        let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(CHROME),
        );
        running
            .iter()
            .find(|app| !app.isTerminated())
            .map(|app| app.processIdentifier())
            .filter(|pid| *pid > 0)
    })
}

/// The system's own Accessibility permission and Chrome's windows.
pub struct System;

impl Backend for System {
    type Window = Element;

    fn access(&self) -> Access {
        // SAFETY: no arguments; reads this process's trust without asking.
        if unsafe { AXIsProcessTrusted() } != 0 {
            Access::Granted
        } else {
            Access::NotGranted
        }
    }

    fn chrome_window(&self) -> Result<Element, NoWindow> {
        let pid = chrome_pid().ok_or(NoWindow::ChromeNotRunning)?;
        // Before the first request: without the limit, one request could
        // wait for the system's own, much longer one.
        if !limit_request_time() {
            return Err(NoWindow::NoTimeLimit);
        }
        let failed = Arc::new(AtomicUsize::new(0));
        // SAFETY: creating an element for a process identifier has no side
        // effect; the result is an owned object or null.
        let app = Owned::created(unsafe { AXUIElementCreateApplication(pid) })
            .and_then(|app| Element::checked(app, &failed))
            .ok_or(NoWindow::NoWindow)?;
        for name in ["AXFocusedWindow", "AXMainWindow"] {
            if let Some(window) = app
                .attribute(name)
                .and_then(|window| Element::checked(window, &failed))
            {
                return Ok(window);
            }
        }
        // The first of its windows is the one in front.
        app.first_of("AXWindows").ok_or(NoWindow::NoWindow)
    }
}

impl Element {
    /// The first element of an attribute that holds a list of elements.
    fn first_of(&self, attribute: &str) -> Option<Element> {
        let value = self.attribute(attribute)?;
        // SAFETY: the type is checked before the object is used as an array.
        if !value.is(unsafe { CFArrayGetTypeID() }) {
            return None;
        }
        // SAFETY: `value` is a live CFArray.
        if unsafe { CFArrayGetCount(value.0) } < 1 {
            return None;
        }
        // SAFETY: index 0 is inside the array, which holds the element
        // until it is retained here.
        Owned::retained(unsafe { CFArrayGetValueAtIndex(value.0, 0) })
            .and_then(|first| Element::checked(first, &self.failed))
    }
}

/// Asks macOS to show its Accessibility request for this app, if the
/// permission is not held, and returns what is held now. macOS shows its
/// dialog at most once per launch; afterwards the person turns the app on
/// in System Settings.
pub fn request_access() -> Access {
    // SAFETY: the key and value are live constants; the callbacks are the
    // standard ones for Core Foundation objects; the dictionary is owned.
    let options = Owned::created(unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        )
    });
    let Some(options) = options else {
        return Access::NotGranted;
    };
    // SAFETY: `options` is a live dictionary.
    if unsafe { AXIsProcessTrustedWithOptions(options.0) } != 0 {
        Access::Granted
    } else {
        Access::NotGranted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // These never touch another app: no trust check, no element.

    #[test]
    fn a_string_is_copied_only_up_to_the_limit() {
        let long = cf_string(&"fictional ".repeat(10_000)).unwrap();
        assert_eq!(string_prefix(&long, 9).as_deref(), Some("fictional"));
        let accents = cf_string("Zoë Brontë").unwrap();
        assert_eq!(string_prefix(&accents, 3).as_deref(), Some("Zoë"));
        assert_eq!(string_prefix(&accents, 200).as_deref(), Some("Zoë Brontë"));
        assert_eq!(string_prefix(&cf_string("").unwrap(), 10), None);
    }

    #[test]
    fn a_cut_through_an_emoji_does_not_break_the_text() {
        // One character, two UTF-16 units: a cut after the first unit must
        // still give valid text.
        let emoji = cf_string("a🙂b").unwrap();
        let cut = string_prefix(&emoji, 2).unwrap();
        assert!(cut.starts_with('a'));
        assert_eq!(string_prefix(&emoji, 4).as_deref(), Some("a🙂b"));
    }

    #[test]
    fn only_a_request_that_did_not_get_through_counts_as_failed() {
        // -25204 cannot complete (what a timeout gives), -25202 invalid
        // element, -25211 not allowed.
        for failed in [-25204, -25202, -25211, -25200] {
            assert!(is_failure(failed), "{failed}");
        }
        for fine in [AX_SUCCESS, AX_ATTRIBUTE_UNSUPPORTED, AX_NO_VALUE] {
            assert!(!is_failure(fine), "{fine}");
        }
    }

    #[test]
    fn something_that_is_not_an_element_is_never_used_as_one() {
        let failed = Arc::new(AtomicUsize::new(0));
        assert!(Element::checked(cf_string("fictional").unwrap(), &failed).is_none());
    }

    #[test]
    fn something_that_is_not_a_string_is_not_text() {
        // SAFETY: a live constant, retained for the wrapper to release.
        let truth = Owned::retained(unsafe { kCFBooleanTrue }).unwrap();
        assert_eq!(string_prefix(&truth, 10), None);
    }
}
