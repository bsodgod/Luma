//! A picture of the window the person was in. Windows itself paints it: Luma opens no other program's memory, and does
//! nothing in its window. What a program hides from pictures stays hidden.

use crate::omp::plain;
use image::RgbImage;
use std::path::Path;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GW_HWNDPREV, GetClassNameW, GetWindow, GetWindowDisplayAffinity, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible};

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(window: HWND, what: u32, into: *mut core::ffi::c_void, size: u32) -> i32;
}

/// What the edge that can be seen is, without the shadow and the invisible border around it.
const VISIBLE_EDGE: u32 = 9;
/// Whether Windows hides a window that is there, as those of another desktop.
const CLOAKED: u32 = 14;
/// Modern programs are painted by the graphics card, and only show with this.
const FULL_CONTENT: u32 = 2;

pub const BLACK: &str = "The picture is black. Some programs and games do not allow it.";
pub const NOTHING: &str = "There was no window to take a picture of.";
const HIDDEN: &str = "This window does not let anyone take pictures of it.";
const STUCK: &str = "The program does not answer, so there is no picture of it.";

/// What is never in a picture, one a line: a program by the name of its file, or words in the title of a window.
pub const NEVER: &str = "1Password.exe\nBitwarden.exe\nDashlane.exe\nEnpass.exe\nKeePass.exe\nKeePassXC.exe\nKeeperPasswordManager.exe\nLastPass.exe\nNordPass.exe\nProtonPass.exe\nRoboForm.exe\nCredentialUIBroker.exe\nconsent.exe\nSign in\nSign-in\nLog in\nLogin\nPassword\nPasswords\n1Password\nBitwarden\nDashlane\nLastPass";

/// What a window is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub title: String,
    /// The name of its file, such as "notepad.exe".
    pub program: String,
    pub version: String,
}

impl About {
    /// "Readme.txt, notepad.exe 11.2.3"
    pub fn line(&self) -> String {
        let program = [&self.program, &self.version].into_iter().filter(|w| !w.is_empty()).cloned().collect::<Vec<_>>().join(" ");
        [&self.title, &program].into_iter().filter(|w| !w.is_empty()).cloned().collect::<Vec<_>>().join(", ")
    }

    /// Its program, for a sentence.
    pub fn name(&self) -> String {
        let name = if self.program.is_empty() { &self.title } else { &self.program };
        name.strip_suffix(".exe").unwrap_or(name).into()
    }
}

pub struct Shot {
    pub picture: RgbImage,
    pub about: About,
}

/// Why there is no picture.
#[derive(Debug, PartialEq)]
pub enum No {
    /// It shows nothing when Windows paints it, and it is not in front, so the screen does not show it either.
    Covered,
    Because(String),
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn class(window: HWND) -> String {
    let mut name = [0u16; 64];
    // SAFETY: the buffer is as long as said; a handle that is no window gives nothing.
    let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

/// Whether this is a window of a program, and not the desktop or the taskbar.
pub fn sound(window: isize) -> bool {
    let window = window as HWND;
    // SAFETY: these take any handle.
    let there = unsafe { IsWindow(window) != 0 && IsWindowVisible(window) != 0 && IsIconic(window) == 0 };
    there && !matches!(class(window).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow")
}

pub fn about(window: isize) -> About {
    let window = window as HWND;
    let mut text = [0u16; 512];
    // SAFETY: the buffer is as long as said. Windows keeps the titles of others, so nothing waits for the program.
    let length = unsafe { GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32) };
    let title = plain(&String::from_utf16_lossy(&text[..length.max(0) as usize]));
    let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    // A program from the Store stands in a frame that belongs to Windows.
    // SAFETY: the name ends with a zero; a window that is gone has no process.
    let process = unsafe {
        let inner = FindWindowExW(window, null_mut(), wide("Windows.UI.Core.CoreWindow").as_ptr(), std::ptr::null());
        let mut process = 0;
        GetWindowThreadProcessId(if inner.is_null() { window } else { inner }, &mut process);
        process
    };
    let path = file_of(process).unwrap_or_default();
    let program = Path::new(&path).file_name().map(|n| plain(&n.to_string_lossy())).unwrap_or_default();
    About { title, program, version: version(&path).unwrap_or_default() }
}

/// The file a program was started from. This right shows its name, and nothing of what is in it.
fn file_of(process: u32) -> Option<String> {
    let (mut path, mut length) = ([0u16; 1024], 1024);
    // SAFETY: the handle is closed here, and the buffer is as long as said.
    let known = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let known = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut length);
        CloseHandle(handle);
        known
    };
    (known != 0).then(|| String::from_utf16_lossy(&path[..length as usize]))
}

fn version(path: &str) -> Option<String> {
    let path = wide(path);
    // SAFETY: the buffer is as long as Windows asked for, and what it points to lies in it.
    let (high, low) = unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        let mut all = vec![0u8; size as usize];
        let (mut fixed, mut length) = (null_mut(), 0);
        if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, all.as_mut_ptr().cast()) == 0 || VerQueryValueW(all.as_ptr().cast(), wide("\\").as_ptr(), &mut fixed, &mut length) == 0 || (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let fixed: VS_FIXEDFILEINFO = std::ptr::read_unaligned(fixed.cast());
        (fixed.dwFileVersionMS, fixed.dwFileVersionLS)
    };
    let mut parts = vec![high >> 16, high & 0xffff, low >> 16, low & 0xffff];
    while parts.len() > 2 && parts.last() == Some(&0) {
        parts.pop();
    }
    parts.iter().any(|p| *p > 0).then(|| parts.iter().map(u32::to_string).collect::<Vec<_>>().join("."))
}

/// The line of the list that keeps this window out of pictures.
pub fn barred<'a>(never: &'a str, about: &About) -> Option<&'a str> {
    let (program, title) = (about.program.to_lowercase(), about.title.to_lowercase());
    never.lines().map(str::trim).filter(|line| !line.is_empty()).find(|line| {
        let line = line.to_lowercase();
        if line.ends_with(".exe") { program == line } else { has_words(&title, &line) }
    })
}

/// Whether the words stand in the text as whole words, so that "catalog in" is no "log in".
fn has_words(text: &str, words: &str) -> bool {
    text.match_indices(words).any(|(at, _)| {
        let before = text[..at].chars().next_back().is_some_and(char::is_alphanumeric);
        !before && !text[at + words.len()..].chars().next().is_some_and(char::is_alphanumeric)
    })
}

/// Takes the picture. With `front` nothing lies over the window, so what Windows cannot paint may come from the screen.
pub fn take(window: isize, never: &str, front: bool) -> Result<Shot, No> {
    let because = |why: &str| Err(No::Because(why.into()));
    if !sound(window) {
        return because(NOTHING);
    }
    let about = about(window);
    let listed = |line: &str| Err(No::Because(format!("No picture was taken: “{line}” is on your list of what is never in one.")));
    if let Some(line) = barred(never, &about) {
        return listed(line);
    }
    let (handle, mut hides) = (window as HWND, 0);
    // SAFETY: plain questions to Windows about a window.
    if unsafe { GetWindowDisplayAffinity(handle, &mut hides) != 0 && hides != 0 } {
        return because(HIDDEN);
    }
    // SAFETY: as above. A program that hangs would keep Luma waiting.
    if unsafe { IsHungAppWindow(handle) } != 0 {
        return because(STUCK);
    }
    let Some((whole, seen)) = edges(handle) else { return because(NOTHING) };
    let painted = paint(whole, seen, |to, _| {
        // SAFETY: the canvas is as large as the window.
        unsafe { PrintWindow(handle, to, FULL_CONTENT) != 0 }
    });
    let color = painted.as_ref().map(one_color);
    if let (Some(picture), Some(None)) = (painted.as_ref(), color) {
        return Ok(Shot { picture: picture.clone(), about });
    }
    if front {
        // What lies over the window would be in this picture too.
        if let Some(line) = over(handle, seen).find_map(|w| barred(never, &self::about(w as isize))) {
            return listed(line);
        }
        let screen = paint(seen, seen, |to, from| {
            // SAFETY: both belong to this call. What lies outside of the screen stays black.
            unsafe { BitBlt(to, 0, 0, seen.right - seen.left, seen.bottom - seen.top, from, seen.left, seen.top, SRCCOPY) != 0 }
        });
        if let Some(picture) = screen.filter(|p| one_color(p).is_none_or(|c| !dark(c))) {
            return Ok(Shot { picture, about });
        }
    }
    match (painted, color.flatten()) {
        // An empty page is one color too, and no fault.
        (Some(picture), Some(color)) if !dark(color) => Ok(Shot { picture, about }),
        _ if front => because(BLACK),
        _ => Err(No::Covered),
    }
}

/// The windows that lie over a part of this one.
fn over(window: HWND, seen: RECT) -> impl Iterator<Item = HWND> {
    // SAFETY: a plain question. Windows may change the order meanwhile, so it does not go on forever.
    let above = |w: &HWND| Some(unsafe { GetWindow(*w, GW_HWNDPREV) }).filter(|w| !w.is_null());
    std::iter::successors(Some(window), above).skip(1).take(2000).filter(move |w| {
        let mut cloaked = 0u32;
        // SAFETY: plain questions; the answer is as large as said.
        let there = unsafe { IsWindowVisible(*w) != 0 && IsIconic(*w) == 0 && (DwmGetWindowAttribute(*w, CLOAKED, (&raw mut cloaked).cast(), 4) != 0 || cloaked == 0) };
        there && edges(*w).is_some_and(|(_, e)| e.left < seen.right && e.right > seen.left && e.top < seen.bottom && e.bottom > seen.top)
    })
}

/// All of a window, and the part of it that can be seen.
fn edges(window: HWND) -> Option<(RECT, RECT)> {
    let (mut whole, mut seen) = (RECT::default(), RECT::default());
    // SAFETY: both are as large as said.
    let known = unsafe {
        if GetWindowRect(window, &mut whole) == 0 {
            return None;
        }
        DwmGetWindowAttribute(window, VISIBLE_EDGE, (&raw mut seen).cast(), size_of::<RECT>() as u32) == 0
    };
    let inside = known && seen.left >= whole.left && seen.top >= whole.top && seen.right <= whole.right && seen.bottom <= whole.bottom && seen.right > seen.left && seen.bottom > seen.top;
    let seen = if inside { seen } else { whole };
    let (across, down) = (whole.right - whole.left, whole.bottom - whole.top);
    (across > 0 && down > 0 && across <= 16_384 && down <= 16_384).then_some((whole, seen))
}

/// Gives a canvas as large as `whole` to `draw`, together with the screen, and gives back the part of it in `seen`.
fn paint(whole: RECT, seen: RECT, draw: impl FnOnce(HDC, HDC) -> bool) -> Option<RgbImage> {
    let (across, down) = ((whole.right - whole.left) as usize, (whole.bottom - whole.top) as usize);
    let mut info = BITMAPINFO::default();
    // A height below zero puts the first line on top.
    info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: across as i32, biHeight: -(down as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..Default::default() };
    // SAFETY: all that is made here is given back here. The points are four bytes each, and they are read while the bitmap lives.
    unsafe {
        let screen = GetDC(null_mut());
        let canvas = CreateCompatibleDC(screen);
        let mut points = null_mut();
        let bitmap = CreateDIBSection(canvas, &info, DIB_RGB_COLORS, &mut points, null_mut(), 0);
        let picture = if bitmap.is_null() || points.is_null() {
            None
        } else {
            let before = SelectObject(canvas, bitmap);
            let done = draw(canvas, screen);
            GdiFlush();
            let picture = done.then(|| {
                let points = std::slice::from_raw_parts(points.cast::<u8>(), across * down * 4);
                let (left, top) = ((seen.left - whole.left) as usize, (seen.top - whole.top) as usize);
                RgbImage::from_fn((seen.right - seen.left) as u32, (seen.bottom - seen.top) as u32, |x, y| {
                    let at = ((y as usize + top) * across + x as usize + left) * 4;
                    image::Rgb([points[at + 2], points[at + 1], points[at]])
                })
            });
            SelectObject(canvas, before);
            picture
        };
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(canvas);
        ReleaseDC(null_mut(), screen);
        picture
    }
}

fn dark(color: [u8; 3]) -> bool {
    color.iter().all(|part| *part < 24)
}

/// The color, if nearly all of the picture has the same. A frame and a title around an empty middle do not count.
fn one_color(picture: &RgbImage) -> Option<[u8; 3]> {
    const POINTS: u32 = 64;
    let (across, down) = picture.dimensions();
    let place = |i: u32, length: u32, from: f32| ((from + (0.98 - from) * i as f32 / (POINTS - 1) as f32) * length as f32) as u32;
    let all: Vec<[u8; 3]> = (0..POINTS * POINTS).map(|i| picture.get_pixel(place(i % POINTS, across, 0.02).min(across - 1), place(i / POINTS, down, 0.12).min(down - 1)).0).collect();
    let middle: [u8; 3] = std::array::from_fn(|c| {
        let mut parts: Vec<u8> = all.iter().map(|p| p[c]).collect();
        *parts.select_nth_unstable(all.len() / 2).1
    });
    let near = all.iter().filter(|p| p.iter().zip(middle).all(|(a, b)| a.abs_diff(b) <= 6)).count();
    (near * 200 >= all.len() * 199).then_some(middle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    #[test]
    fn one_color_is_told_from_a_page() {
        let picture = |f: &dyn Fn(u32, u32) -> [u8; 3]| RgbImage::from_fn(400, 300, |x, y| image::Rgb(f(x, y)));
        assert_eq!(one_color(&picture(&|_, _| [0; 3])), Some([0; 3]));
        // A window whose frame shows, and nothing else of it.
        assert!(one_color(&picture(&|_, y| if y < 30 { [240; 3] } else { [2, 1, 3] })).is_some_and(dark));
        assert!(one_color(&picture(&|_, _| [250; 3])).is_some_and(|c| !dark(c)));
        // Dark, with a few words on it.
        assert_eq!(one_color(&picture(&|x, y| if y % 40 < 8 && x < 160 { [200; 3] } else { [20; 3] })), None);
        assert!(one_color(&RgbImage::new(1, 1)).is_some());
    }

    #[test]
    fn a_window_on_the_list_is_never_pictured() {
        let window = |title: &str, program: &str| About { title: title.into(), program: program.into(), version: String::new() };
        for (title, program) in [("Bank - KeePass", "keepass.exe"), ("Sign in to your account", "msedge.exe"), ("Please LOG IN", "a.exe"), ("Login - Shop", "a.exe"), ("Vaults | Bitwarden Web vault", "firefox.exe"), ("", "ONSENT.exe".replace("ON", "con").as_str())] {
            assert!(barred(NEVER, &window(title, program)).is_some(), "{title} {program}");
        }
        for (title, program) in [("Catalog in pieces", "a.exe"), ("design in color", "b.exe"), ("How KeePass.exe works", "msedge.exe"), ("", "")] {
            assert_eq!(barred(NEVER, &window(title, program)), None, "{title} {program}");
        }
        assert_eq!(barred("\n  \nMy bank \n", &window("Welcome to my bank", "x.exe")), Some("My bank"));
        assert!(barred("", &window("Sign in", "keepass.exe")).is_none());
    }

    #[test]
    fn a_window_is_told_in_a_line() {
        let about = About { title: "Readme".into(), program: "notepad.exe".into(), version: "11.2".into() };
        assert_eq!((about.line().as_str(), about.name().as_str()), ("Readme, notepad.exe 11.2", "notepad"));
        assert_eq!(About { program: "a.exe".into(), ..Default::default() }.line(), "a.exe");
    }

    unsafe extern "system" fn draw(window: HWND, message: u32, w: usize, l: isize) -> isize {
        // SAFETY: Windows calls this with a window of this test.
        unsafe {
            if message != WM_PAINT {
                return DefWindowProcW(window, message, w, l);
            }
            let mut paint = PAINTSTRUCT::default();
            let to = BeginPaint(window, &mut paint);
            if GetWindowLongPtrW(window, GWLP_USERDATA) == 0 {
                for (x, color) in [(0, 0x0000ff), (150, 0x00ff00), (300, 0xff0000)] {
                    let brush = CreateSolidBrush(color);
                    FillRect(to, &RECT { left: x, top: 0, right: x + 150, bottom: 600 }, brush);
                    DeleteObject(brush);
                }
            }
            EndPaint(window, &paint);
            0
        }
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(window: HWND, what: u32, value: *const core::ffi::c_void, size: u32) -> i32;
    }
    /// Windows draws a window that is cloaked, but shows it to nobody.
    const CLOAK: u32 = 13;

    /// A window of this test that nobody sees. With `black` it paints nothing.
    fn own_window(title: &str, black: bool) -> HWND {
        let name = wide("Luma.Test.Shot");
        // SAFETY: names end with a zero, and the class stays as long as the program.
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(draw), hInstance: module, lpszClassName: name.as_ptr(), hbrBackground: GetStockObject(BLACK_BRUSH), ..Default::default() });
            let window = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, name.as_ptr(), wide(title).as_ptr(), WS_POPUP, 40, 40, 450, 300, null_mut(), null_mut(), module, std::ptr::null());
            SetWindowLongPtrW(window, GWLP_USERDATA, black as isize);
            let on = 1i32;
            assert_eq!(DwmSetWindowAttribute(window, CLOAK, (&raw const on).cast(), 4), 0);
            ShowWindow(window, SW_SHOWNOACTIVATE);
            UpdateWindow(window);
            // Windows needs a moment to put it together.
            std::thread::sleep(std::time::Duration::from_millis(150));
            window
        }
    }

    #[test]
    fn what_lies_over_a_window_is_found() {
        // Nobody sees these either: they are clear as glass.
        let glass = |title: &str, left: i32| {
            // SAFETY: the kind of window is one of Windows' own, and the names end with a zero.
            unsafe {
                let window = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT, wide("Static").as_ptr(), wide(title).as_ptr(), WS_POPUP, left, 40, 40, 40, null_mut(), null_mut(), null_mut(), std::ptr::null());
                SetLayeredWindowAttributes(window, 0, 0, LWA_ALPHA);
                ShowWindow(window, SW_SHOWNOACTIVATE);
                window
            }
        };
        let (low, high, beside) = (glass("Luma test, low", 40), glass("Luma test, high", 60), glass("Luma test, beside", 90));
        let order = |upper: HWND, lower: HWND| {
            // SAFETY: windows of this thread.
            unsafe { SetWindowPos(lower, upper, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        };
        let own = |w: HWND| over(w, edges(w).unwrap().1).filter(|w| [low, high, beside].contains(w)).collect::<Vec<_>>();
        order(beside, high);
        order(high, low);
        assert_eq!((own(low), own(high)), (vec![high], vec![beside]));
        order(low, high);
        assert_eq!(own(low), Vec::<HWND>::new());
        for window in [low, high, beside] {
            // SAFETY: as above.
            unsafe { DestroyWindow(window) };
        }
    }

    #[test]
    fn a_window_of_this_test_is_pictured() {
        let window = own_window("Luma test\nof a picture", false);
        let shot = take(window as isize, NEVER, false).map_err(|no| format!("{no:?}")).unwrap();
        assert_eq!(shot.picture.dimensions(), (450, 300));
        assert_eq!([10, 200, 400].map(|x| shot.picture.get_pixel(x, 150).0), [[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        assert!(shot.about.title == "Luma test of a picture" && shot.about.program.starts_with("Luma-"));
        assert_eq!(take(window as isize, "luma test", false).err(), Some(No::Because("No picture was taken: “luma test” is on your list of what is never in one.".into())));
        // SAFETY: a window of this thread.
        unsafe {
            SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
            assert_eq!(take(window as isize, NEVER, false).err(), Some(No::Because(HIDDEN.into())));
            DestroyWindow(window);
        }
        assert_eq!(take(window as isize, NEVER, true).err(), Some(No::Because(NOTHING.into())));
        let black = own_window("Luma test, black", true);
        assert_eq!(take(black as isize, NEVER, false).err(), Some(No::Covered));
        // SAFETY: as above.
        unsafe { DestroyWindow(black) };
    }
}
