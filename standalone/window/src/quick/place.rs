//! Where the small box stands on the Windows desktop. The kit opens such a window over the others but gives it no focus,
//! and moves it only together with that, so this is done by hand.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(window: HWND, what: u32, value: *const core::ffi::c_void, size: u32) -> i32;
}

/// Two things Windows does for a window: rounding its corners, and keeping it from being seen while it stays where it is.
const CORNERS: u32 = 33;
const CLOAK: u32 = 13;

/// Its name for Windows. The main window is found by "Luma", so this is another one.
pub const TITLE: &str = "Ask Luma";
pub const WIDE: f32 = 640.;
/// What stays free around it.
const EDGE: f32 = 12.;

/// Left, top, width and height in the points of the screen. `work` is the screen without its taskbar.
fn spot(work: RECT, scale: f32, high: f32) -> (i32, i32, i32, i32) {
    let real = |points: f32| (points * scale).round() as i32;
    let (across, down) = (work.right - work.left, work.bottom - work.top);
    let wide = real(WIDE).min(across - 2 * real(EDGE)).max(1);
    let high = real(high).min(down - 2 * real(EDGE)).max(1);
    // A little above the middle, where one looks. A high one moves up instead of leaving the screen.
    let top = (down as f32 * 0.2) as i32;
    (work.left + (across - wide) / 2, work.top + top.min(down - high - real(EDGE)).max(real(EDGE)), wide, high)
}

unsafe extern "system" fn look(window: HWND, found: LPARAM) -> i32 {
    let mut text = [0u16; 32];
    // SAFETY: the buffer is as long as said, and `found` is the address of the variable `find` waits on.
    unsafe {
        let length = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32).max(0) as usize;
        if String::from_utf16_lossy(&text[..length]) != TITLE {
            return 1;
        }
        *(found as *mut isize) = window as isize;
    }
    0
}

/// The box, among the windows of this thread; 0 if there is none.
pub fn find() -> isize {
    let mut found = 0isize;
    // SAFETY: the callback gets the address of `found`, which outlives the call.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(look), &raw mut found as isize) };
    found
}

/// Where the mouse is.
pub fn mouse() -> (i32, i32) {
    let mut at = POINT::default();
    // SAFETY: it writes the place and nothing else.
    unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

/// Takes the frame off that Windows gives a window of this kind. Without it the window is as large as what is in it.
pub fn bare(window: isize) {
    let round = 2i32;
    // SAFETY: plain calls on this program's own window; the value is as long as said.
    unsafe {
        SetWindowLongPtrW(window as HWND, GWL_STYLE, WS_POPUP as isize);
        SetWindowPos(window as HWND, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER);
        DwmSetWindowAttribute(window as HWND, CORNERS, (&raw const round).cast(), 4);
    }
}

/// How high the screen with this point is, in the units windows are drawn in.
pub fn room(at: (i32, i32)) -> f32 {
    let (work, scale) = screen(at);
    (work.bottom - work.top) as f32 / scale
}

fn screen(at: (i32, i32)) -> (RECT, f32) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: plain questions to Windows; the form says how long it is.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    (info.rcWork, dpi.max(96) as f32 / 96.)
}

/// Shows the box on the screen with this point, over all others, and gives it the keyboard. Windows allows that to the
/// program whose key was just pressed.
pub fn show(window: isize, at: (i32, i32), high: f32) {
    let ((work, scale), window) = (screen(at), window as HWND);
    let (left, top, across, down) = spot(work, scale, high);
    // SAFETY: plain calls on this program's own window.
    unsafe {
        // On a screen with another scaling Windows resizes it on the way, so its size is said again.
        for _ in 0..2 {
            SetWindowPos(window, HWND_TOPMOST, left, top, across, down, SWP_NOACTIVATE);
        }
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
    }
}

/// Makes it as high as what is in it. The rest of the desktop does not notice.
pub fn resize(window: isize, high: f32) {
    let (window, mut now) = (window as HWND, RECT::default());
    // SAFETY: as above.
    unsafe {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info);
        GetWindowRect(window, &mut now);
        let scale = GetDpiForWindow(window).max(96) as f32 / 96.;
        let down = ((high * scale).round() as i32).min(info.rcWork.bottom - info.rcWork.top);
        // One that was pulled to the lower edge moves up as it grows.
        let top = now.top.min(info.rcWork.bottom - down).max(info.rcWork.top);
        SetWindowPos(window, null_mut(), now.left, top, now.right - now.left, down, SWP_NOACTIVATE | SWP_NOZORDER);
    }
}

/// Takes the box away and gives the keyboard back to the window that had it.
pub fn hide(window: isize, behind: isize) {
    // SAFETY: as above. The other window only gets the focus back, and one that is gone gets nothing.
    unsafe {
        let back = behind != 0 && in_front(window) && IsWindowVisible(behind as HWND) != 0;
        if back {
            SetForegroundWindow(behind as HWND);
        }
        ShowWindow(window as HWND, SW_HIDE);
        // If the box was still the active one, Windows has picked another window by itself.
        if back && !in_front(behind) {
            SetForegroundWindow(behind as HWND);
        }
    }
}

pub fn in_front(window: isize) -> bool {
    // SAFETY: a plain question.
    window != 0 && unsafe { GetForegroundWindow() } as isize == window
}

/// Whether nobody can see the box though it is there. What is under it shows on the screen then.
pub fn cloak(window: isize, on: bool) {
    let on = i32::from(on);
    // SAFETY: as above; the value is as long as said.
    unsafe { DwmSetWindowAttribute(window as HWND, CLOAK, (&raw const on).cast(), 4) };
}

#[cfg(test)]
mod tests {
    use super::{RECT, spot};

    fn work(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn the_box_stands_in_the_middle_of_its_screen() {
        assert_eq!(spot(work(0, 0, 1920, 1040), 1., 150.), (640, 208, 640, 150));
        // The same screen, with everything drawn half as large again.
        assert_eq!(spot(work(0, 0, 1920, 1040), 1.5, 150.), (480, 208, 960, 225));
        // One to the left of the first, a little lower.
        assert_eq!(spot(work(-2560, 200, 0, 1600), 1.25, 200.), (-2560 + 880, 200 + 280, 800, 250));
    }

    #[test]
    fn the_box_never_leaves_its_screen() {
        for (screen, scale, high) in [(work(0, 0, 1366, 728), 2., 700.), (work(0, 0, 480, 640), 1., 900.), (work(1920, -1080, 3000, -40), 1.5, 640.)] {
            let (left, top, wide, down) = spot(screen, scale, high);
            assert!(left >= screen.left && top >= screen.top && left + wide <= screen.right && top + down <= screen.bottom, "{left} {top} {wide} {down}");
        }
        // Growing, it moves up only as far as it has to.
        assert_eq!(spot(work(0, 0, 1000, 1000), 1., 850.).1, 138);
    }
}
