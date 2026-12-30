//! Shows and hides the companion on Windows without activating it.
//!
//! The window is created topmost and not focusable (`WS_EX_NOACTIVATE`), but
//! tao shows an already-created window with `SW_SHOW`, which activates it:
//! each time the companion appeared it took the foreground from the meeting
//! or the notebook (found in the Windows 11 Arm VM, 7 December 2026). Showing
//! with `SW_SHOWNOACTIVATE` leaves the foreground window and its keyboard
//! focus where they were.
//!
//! tao is not told about these calls, so its own visibility flag stays off
//! for the companion and it never re-applies `SW_SHOW` later. Hiding goes
//! through here too: with tao's flag off, tao's `hide` would change nothing.
//! `is_visible` reads the real window state (`IsWindowVisible`), so the
//! companion's placement checks keep working.
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE},
};

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
}

/// Whether a main mouse button is down now. The two are read as one, because
/// this asks about the physical buttons, which Windows lets a person swap.
pub fn button_down() -> bool {
    const VK_LBUTTON: i32 = 1;
    const VK_RBUTTON: i32 = 2;
    // SAFETY: takes a key code and returns its state; no pointers.
    // The sign bit is set while the button is down.
    [VK_LBUTTON, VK_RBUTTON]
        .into_iter()
        .any(|key| unsafe { GetAsyncKeyState(key) } < 0)
}

fn handle(window: &tauri::WebviewWindow) -> tauri::Result<HWND> {
    window.hwnd().map(|hwnd| hwnd.0)
}

/// Shows the window without activating it. The return value of
/// `ShowWindow` is the previous visibility, not success, so it is ignored.
pub fn show_without_activation(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn hide_window(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn show(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    handle(window).map(show_without_activation)
}

pub fn hide(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    handle(window).map(hide_window)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetForegroundWindow, IsWindowVisible, SetForegroundWindow,
        SW_SHOW, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// A real hidden window shaped like the companion: a topmost,
    /// non-activating popup of the system STATIC class.
    fn window(ex_style: u32, style: u32, title: &str) -> HWND {
        let class = wide("STATIC");
        let title = wide(title);
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                class.as_ptr(),
                title.as_ptr(),
                style,
                40,
                40,
                320,
                76,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null(), "CreateWindowExW failed");
        hwnd
    }

    #[test]
    fn showing_the_companion_leaves_the_foreground_window_in_front() {
        // Stands in for the meeting or the notebook. A runner may refuse to
        // change the foreground, so the check compares with whatever window
        // is in front before the companion appears.
        let front = window(0, WS_OVERLAPPEDWINDOW, "TalkQTE test front window");
        unsafe {
            ShowWindow(front, SW_SHOW);
            SetForegroundWindow(front);
        }
        let before = unsafe { GetForegroundWindow() };
        let companion = window(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            WS_POPUP,
            "TalkQTE test companion",
        );
        assert_eq!(unsafe { IsWindowVisible(companion) }, 0);

        show_without_activation(companion);
        assert_ne!(unsafe { IsWindowVisible(companion) }, 0);
        let after = unsafe { GetForegroundWindow() };
        assert_ne!(after, companion, "the companion took the foreground");
        assert_eq!(after, before, "the foreground window changed");

        hide_window(companion);
        assert_eq!(unsafe { IsWindowVisible(companion) }, 0);
        // Showing again after a hide behaves the same.
        show_without_activation(companion);
        assert_ne!(unsafe { IsWindowVisible(companion) }, 0);
        assert_eq!(unsafe { GetForegroundWindow() }, before);

        unsafe {
            DestroyWindow(companion);
            DestroyWindow(front);
        }
    }
}
