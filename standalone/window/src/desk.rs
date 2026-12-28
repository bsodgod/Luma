//! The window on the Windows desktop: always on top, one of it for each home folder, and there when Windows starts.

use crate::tray::sign;
use crate::{doors, hub};
use gpui_kit::App;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, SetWindowPlacement, WINDOWPLACEMENT};

type Window = isize;

/// When something was last pressed or moved, in the milliseconds of `GetTickCount`.
#[repr(C)]
struct LastInput {
    size: u32,
    at: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumThreadWindows(thread: u32, each: unsafe extern "system" fn(Window, isize) -> i32, found: isize) -> i32;
    fn GetWindowTextW(window: Window, text: *mut u16, room: i32) -> i32;
    fn SetWindowPos(window: Window, after: Window, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    fn IsIconic(window: Window) -> i32;
    fn ShowWindow(window: Window, how: i32) -> i32;
    fn SetForegroundWindow(window: Window) -> i32;
    fn GetLastInputInfo(last: *mut LastInput) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount() -> u32;
}

/// How long nobody touched the mouse or the keyboard of this PC.
pub fn idle() -> Duration {
    // Nobody can be away and test at once.
    if let Some(away) = std::env::var("LUMA_TEST_IDLE").ok().filter(|_| cfg!(feature = "driver")).and_then(|s| s.parse().ok()) {
        return Duration::from_secs(away);
    }
    let mut last = LastInput { size: size_of::<LastInput>() as u32, at: 0 };
    // SAFETY: the struct says how long it is. The count starts anew after 49 days, for both.
    let gone = unsafe { if GetLastInputInfo(&mut last) == 0 { 0 } else { GetTickCount().wrapping_sub(last.at) } };
    Duration::from_millis(gone.into())
}

/// Windows lets others read a file that is shared this way, and refuses a second writer.
const SHARE_READ: u32 = 1;
const SHARING_VIOLATION: i32 = 32;

pub enum Claim {
    /// This is the only window; the file says so for as long as it is open.
    Ours(Option<File>),
    Theirs,
}

fn titled_luma(window: Window) -> bool {
    let mut text = [0u16; 16];
    // SAFETY: the buffer is as long as said; a handle that is no window gives nothing.
    let length = unsafe { GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..length.max(0) as usize]) == "Luma"
}

/// Takes the home folder for this window. If another window has it, that one is brought to the front, unless it was
/// not the person who started this one.
pub fn claim() -> Claim {
    let (path, quiet) = (hub::home().join("window.lock"), std::env::args().any(|a| a == QUIET));
    // The one before may still be closing. Then this one takes its place, for otherwise nothing would open at all.
    for _ in 0..50 {
        if let Some(claim) = try_claim(&path, quiet) {
            return claim;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    doors::tell("Luma is still closing. Try again in a moment.");
    Claim::Theirs
}

/// Nothing if another one has the home, but no window that could come to the front.
fn try_claim(path: &Path, quiet: bool) -> Option<Claim> {
    Some(match OpenOptions::new().write(true).create(true).truncate(true).share_mode(SHARE_READ).open(path) {
        Ok(file) => Claim::Ours(Some(file)),
        Err(error) if error.raw_os_error() == Some(SHARING_VIOLATION) => {
            if quiet {
                return Some(Claim::Theirs);
            }
            // The other one wrote down which window it is.
            let window = std::fs::read_to_string(path).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            // Its sign brings the window back, also when that is hidden. Without a sign it is the window itself.
            if !sign::call(window) {
                if !titled_luma(window) {
                    return None;
                }
                // SAFETY: these take any handle, and do nothing with one that is gone.
                unsafe {
                    ShowWindow(window, if IsIconic(window) != 0 { 9 } else { 5 });
                    SetForegroundWindow(window);
                }
            }
            Claim::Theirs
        }
        // A home that cannot hold the file is no reason to stay shut.
        Err(_) => Claim::Ours(None),
    })
}

unsafe extern "system" fn look(window: Window, found: isize) -> i32 {
    if !titled_luma(window) {
        return 1;
    }
    // SAFETY: `found` is the address of the variable `own_window` waits on.
    unsafe { *(found as *mut Window) = window };
    0
}

/// The window this thread shows.
fn own_window() -> Option<Window> {
    let mut found: Window = 0;
    // SAFETY: the callback gets the address of `found`, which outlives the call.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), look, &raw mut found as isize) };
    (found != 0).then_some(found)
}

/// The window is down in the taskbar.
pub fn minimized() -> bool {
    // SAFETY: a plain question about this program's own window.
    own_window().is_some_and(|window| unsafe { IsIconic(window) != 0 })
}

fn put_on_top(window: Window, on: bool) {
    // HWND_TOPMOST or HWND_NOTOPMOST, keeping size, place and focus.
    // SAFETY: a plain call on this program's own window.
    unsafe { SetWindowPos(window, if on { -1 } else { -2 }, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010) };
}

/// Both run a moment later: Windows calls back into the window while it moves it.
pub fn on_top(on: bool, cx: &App) {
    cx.spawn(async move |_| {
        if let Some(window) = own_window() {
            put_on_top(window, on);
        }
    })
    .detach();
}

/// Takes the window away, from the taskbar too.
pub fn hide(cx: &App) {
    cx.spawn(async move |_| {
        if let Some(window) = own_window() {
            // SAFETY: a plain call on this program's own window.
            unsafe { ShowWindow(window, 0) };
        }
    })
    .detach();
}

/// Brings the window to the front, also when it is hidden or minimized.
pub fn come_back(window: &gpui_kit::Window, cx: &App) {
    // This leaves a hidden window hidden. But one that was never shown gets its place from it, so it comes first.
    window.activate_window();
    cx.spawn(async move |_| {
        if let Some(window) = own_window() {
            // SAFETY: as above, and the size of the form is said. The 5 leaves a large window large; what is minimized was
            // brought back by the kit.
            unsafe {
                // Its screen may have been taken away while it was hidden. Windows puts a window that is told its own place in sight.
                if MonitorFromWindow(window as HWND, MONITOR_DEFAULTTONULL).is_null() {
                    let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                    GetWindowPlacement(window as HWND, &mut place);
                    SetWindowPlacement(window as HWND, &place);
                }
                ShowWindow(window, 5);
                SetForegroundWindow(window);
            }
        }
    })
    .detach();
}

/// Goes along when Windows starts Luma.
pub const QUIET: &str = "--quiet";
/// Where Windows keeps what it starts when this person signs in, and Luma's name there.
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const NAME: &str = "Luma";
/// Where Windows keeps what the person switched off in its own list of such programs.
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// What Windows is to start: this very program.
fn start_line() -> std::io::Result<String> {
    Ok(format!("\"{}\" {QUIET}", std::env::current_exe()?.display()))
}

pub fn begins_with_windows() -> bool {
    let (run, name, mut line) = (wide(RUN), wide(NAME), vec![0u16; 1024]);
    let mut size = (line.len() * 2) as u32;
    // SAFETY: the names end with a zero, and the buffer is as long as said.
    let error = unsafe { RegGetValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), line.as_mut_ptr().cast(), &raw mut size) };
    let line = String::from_utf16_lossy(&line[..(size as usize / 2).saturating_sub(1).min(line.len())]);
    // One for a Luma elsewhere is not this one's.
    error == 0 && start_line().is_ok_and(|own| own.eq_ignore_ascii_case(&line)) && !switched_off(APPROVED)
}

/// Whether the person switched Luma off in the Task Manager or in Windows' settings. The line in `RUN` stays there then.
fn switched_off(key: &str) -> bool {
    let (key, name, mut said) = (wide(key), wide(NAME), [0u8; 64]);
    let mut size = said.len() as u32;
    // SAFETY: the names end with a zero, and the buffer is as long as said.
    let error = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), said.as_mut_ptr().cast(), &raw mut size) };
    error == 0 && size > 0 && said[0] % 2 == 1
}

/// Takes that back. There is nothing to take back if it never was switched off.
fn approve(key: &str) {
    let (key, name) = (wide(key), wide(NAME));
    // SAFETY: the names end with a zero.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
}

pub fn begin_with_windows(on: bool) -> std::io::Result<()> {
    let (run, name, line) = (wide(RUN), wide(NAME), wide(&start_line()?));
    // SAFETY: the names and the line end with a zero, and the line is as long as said.
    let error = unsafe {
        if on {
            RegSetKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr(), REG_SZ, line.as_ptr().cast(), (line.len() * 2) as u32)
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr())
        }
    };
    if error != 0 {
        return Err(std::io::Error::from_raw_os_error(error as i32));
    }
    if on {
        approve(APPROVED);
    }
    Ok(())
}

/// Writes down which window holds the home, or that of its sign, for a second start to find.
pub fn announce(lock: Option<File>, cx: &App) {
    cx.spawn(async move |_| {
        let window = Some(sign::window()).filter(|sign| *sign != 0).or_else(own_window);
        let (Some(window), Some(mut file)) = (window, lock) else { return };
        let _ = write!(file, "{window}");
        // Held until the program ends.
        std::mem::forget(file);
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{Claim, HKEY_CURRENT_USER, NAME, RegSetKeyValueW, approve, switched_off, try_claim, wide};
    use windows_sys::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    #[test]
    fn a_luma_that_is_closing_is_waited_for() {
        let folder = std::env::temp_dir().join(format!("luma-claim-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("window.lock");
        let Some(Claim::Ours(Some(first))) = try_claim(&file, false) else { panic!("nobody has it") };
        // It has no window any more, or none yet.
        assert!(try_claim(&file, false).is_none() && matches!(try_claim(&file, true), Some(Claim::Theirs)));
        drop(first);
        assert!(matches!(try_claim(&file, false), Some(Claim::Ours(Some(_)))));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_windows_was_told_to_leave_out_does_not_start() {
        // A key of its own, for the real one is the person's.
        let key = format!("Software\\Luma-test-{}", uuid::Uuid::new_v4());
        let (path, name) = (wide(&key), wide(NAME));
        let say = |first: u8| {
            let said = [first, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            // SAFETY: the names end with a zero, and the value is as long as said.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr(), REG_BINARY, said.as_ptr().cast(), said.len() as u32) }
        };
        let nothing = switched_off(&key);
        let said: Vec<_> = [2, 3, 6, 7].into_iter().map(|first| (say(first), switched_off(&key))).collect();
        approve(&key);
        let after = switched_off(&key);
        // SAFETY: the name ends with a zero, and the key is this test's own.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
        assert_eq!((nothing, said, after), (false, vec![(0, false), (0, true), (0, false), (0, true)], false));
    }
}
