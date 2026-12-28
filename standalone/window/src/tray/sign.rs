//! The sign next to the clock. It has a thread and a hidden window of its own: Windows holds the thread while the menu is
//! open, and while the taskbar is slow to answer. Luma's window must not wait for either.

use super::draw;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// What the person wants from it.
#[derive(Debug, PartialEq)]
pub enum Wish {
    Open,
    New,
    /// One of the chats or swarms in the menu.
    Show(String),
    Quit,
}

/// How it looks.
#[derive(Clone, Default, PartialEq)]
pub struct Look {
    /// It is to be there.
    pub on: bool,
    /// How much is at work, and whether something of it waits for an answer.
    pub count: usize,
    pub asks: bool,
    /// The same in words, for when one points at it.
    pub words: String,
    /// The chats and swarms in its menu, each with its ID.
    pub work: Vec<(String, String)>,
}

struct Shared {
    /// Its own window; 0 when there is none.
    window: isize,
    /// The taskbar has it.
    there: bool,
    look: Look,
    wishes: Option<UnboundedSender<Wish>>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { window: 0, there: false, look: Look { on: false, count: 0, asks: false, words: String::new(), work: vec![] }, wishes: None });

fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|broken| broken.into_inner())
}

const CLASS: &str = "Luma.Sign";
/// What its window hears: from the taskbar, from `show`, from a second start, and from `leave`.
const CLICKED: u32 = WM_APP + 1;
const CHANGED: u32 = WM_APP + 2;
const OPEN: u32 = WM_APP + 3;
const LEAVE: u32 = WM_APP + 4;
/// Enter on the sign, which the taskbar can be walked to with the keyboard.
const KEY_SELECT: u32 = NIN_SELECT | 1;
/// The lines of the menu; those of the chats follow.
const LINE_OPEN: usize = 1;
const LINE_NEW: usize = 2;
const LINE_QUIT: usize = 3;
const LINE_WORK: usize = 10;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Windows says this when there is a new taskbar, which knows nothing of the old one's signs.
fn new_taskbar() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name ends with a zero.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) })
}

/// Starts it. It shows nothing before the first `show`. What the person does with it comes out here.
pub fn start() -> UnboundedReceiver<Wish> {
    let (wishes, heard) = unbounded();
    shared().wishes = Some(wishes);
    let (ready, begun) = std::sync::mpsc::channel();
    std::thread::spawn(move || live(move || _ = ready.send(())));
    // Its window is written down for a second start to find, so it has to be there.
    let _ = begun.recv_timeout(Duration::from_secs(2));
    heard
}

fn live(ready: impl FnOnce()) {
    let (class, mut message) = (wide(CLASS), MSG::default());
    // SAFETY: the names outlive the calls, and only this thread uses the window's messages.
    unsafe {
        dark_menus();
        let module = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), hInstance: module, lpszClassName: class.as_ptr(), ..Default::default() });
        // Not one of the windows that only get messages: Windows tells those nothing of new taskbars and colors.
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), module, null());
        if window.is_null() {
            return;
        }
        // Windows keeps messages of ordinary programs from one that runs as administrator, unless it says otherwise.
        for message in [new_taskbar(), OPEN] {
            ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, null_mut());
        }
        shared().window = window as isize;
        ready();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Menus are dark when Windows is. There is no other way to say so than this one without a name, which many programs use;
/// where it is missing they stay light.
unsafe fn dark_menus() {
    // SAFETY: number 135 takes a number and gives one, in every Windows since 1903. Older ones have no such window colors.
    unsafe {
        let theme = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if let Some(allow) = GetProcAddress(theme, 135 as *const u8) {
            let allow: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(allow);
            allow(1);
        }
    }
}

unsafe extern "system" fn hear(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        CLICKED => match l as u32 & 0xffff {
            NIN_SELECT | KEY_SELECT => wish(Wish::Open),
            WM_CONTEXTMENU => menu(window, w as i16 as i32, (w >> 16) as i16 as i32),
            _ => {}
        },
        OPEN => wish(Wish::Open),
        // The size of its picture and the color of the taskbar are looked up each time.
        CHANGED | WM_TIMER | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => put(window),
        LEAVE => take_away(window),
        WM_ENDSESSION if w != 0 => take_away(window),
        // Programs that want to end others say it to all their windows. Luma's own window answers that.
        WM_CLOSE => {}
        _ if message == new_taskbar() => put(window),
        // SAFETY: what Windows sent goes on to Windows.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    0
}

fn wish(wish: Wish) {
    if let Some(wishes) = &shared().wishes {
        let _ = wishes.unbounded_send(wish);
    }
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

/// Whether the taskbar is light. That is not the color of the programs' windows.
fn light() -> bool {
    let (key, name, mut on, mut size) = (wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), wide("SystemUsesLightTheme"), 0u32, 4u32);
    // SAFETY: the names end with a zero, and the number is as large as said.
    let error = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&raw mut on).cast(), &mut size) };
    error == 0 && on == 1
}

/// How large the taskbar shows pictures.
fn side() -> usize {
    // SAFETY: plain questions to Windows; without a taskbar the first answers 0.
    unsafe {
        let dpi = match GetDpiForWindow(FindWindowW(wide("Shell_TrayWnd").as_ptr(), null())) {
            0 => GetDpiForSystem(),
            dpi => dpi,
        };
        GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(16, 64) as usize
    }
}

/// Brings the taskbar up to date.
fn put(window: HWND) {
    let look = shared().look.clone();
    let mut data = data(window);
    // SAFETY: the icon lives until the taskbar has made its own of it.
    let there = unsafe {
        if look.on {
            let icon = draw::icon(side(), look.count, look.asks, light());
            (data.uFlags, data.uCallbackMessage, data.hIcon) = (NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP, CLICKED, icon);
            // The last place stays a zero.
            let room = data.szTip.len() - 1;
            data.szTip.iter_mut().zip(look.words.encode_utf16().take(room)).for_each(|(to, from)| *to = from);
            // A taskbar that does not know it refuses to change it.
            let taken = Shell_NotifyIconW(NIM_MODIFY, &data) != 0 || Shell_NotifyIconW(NIM_ADD, &data) != 0;
            DestroyIcon(icon);
            // Which kind it is has to be said, or clicks are told in an older way. It is said each time: a busy taskbar can say
            // no to a new one and take it all the same, and then the next change works on one whose kind it was never told.
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            taken && Shell_NotifyIconW(NIM_SETVERSION, &data) != 0
        } else {
            Shell_NotifyIconW(NIM_DELETE, &data);
            false
        }
    };
    shared().there = there;
    // Right after signing in there may be no taskbar yet, or one that is too busy to answer.
    // SAFETY: a clock on this thread's own window.
    unsafe {
        if look.on && !there { SetTimer(window, 1, 2000, None) } else { KillTimer(window, 1) as usize };
    }
}

fn take_away(window: HWND) {
    {
        let mut shared = shared();
        (shared.window, shared.there, shared.wishes) = (0, false, None);
    }
    // SAFETY: this thread's own window; a sign that is not there is none to take away.
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &data(window));
        PostQuitMessage(0);
    }
}

/// A line of a menu. Windows underlines what follows a single "&".
unsafe fn line(menu: HMENU, id: usize, text: &str) {
    // SAFETY: Windows copies the text.
    unsafe { AppendMenuW(menu, if id == 0 { MF_SEPARATOR } else { MF_STRING }, id, wide(&text.replace('&', "&&")).as_ptr()) };
}

/// Shows the menu, and waits until it closes.
fn menu(window: HWND, x: i32, y: i32) {
    let work = shared().look.work.clone();
    // SAFETY: the menu is made and given back here.
    let picked = unsafe {
        let menu = CreatePopupMenu();
        line(menu, LINE_OPEN, "Open Luma");
        line(menu, LINE_NEW, "New chat");
        line(menu, 0, "");
        for (i, (_, text)) in work.iter().enumerate() {
            line(menu, LINE_WORK + i, text);
        }
        if !work.is_empty() {
            line(menu, 0, "");
        }
        line(menu, LINE_QUIT, "Quit Luma");
        // What a click on the sign itself does stands out.
        SetMenuDefaultItem(menu, LINE_OPEN as u32, 0);
        // The menu closes on a click elsewhere only if its window is in front, and the next one only if something came after it.
        SetForegroundWindow(window);
        let picked = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, x, y, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        picked as usize
    };
    match picked {
        LINE_OPEN => wish(Wish::Open),
        LINE_NEW => wish(Wish::New),
        LINE_QUIT => wish(Wish::Quit),
        // The list may have changed since, so this is the one that was shown.
        _ => {
            if let Some((id, _)) = picked.checked_sub(LINE_WORK).and_then(|i| work.into_iter().nth(i)) {
                wish(Wish::Show(id));
            }
        }
    }
}

/// Changes how it looks, if that is different from now.
pub fn show(look: Look) {
    let mut shared = shared();
    if shared.window != 0 && shared.look != look {
        shared.look = look;
        // SAFETY: a message without anything in it.
        unsafe { PostMessageW(shared.window as HWND, CHANGED, 0, 0) };
    }
}

/// Whether the taskbar has it, so that there is a way back to a window that is closed.
pub fn there() -> bool {
    shared().there
}

/// Its window, for `call`.
pub fn window() -> isize {
    shared().window
}

/// Takes it away before Luma ends. Without that it stays until somebody points at it.
pub fn leave() {
    // It is asked once, though the end comes by here twice.
    let window = std::mem::take(&mut shared().window);
    if window != 0 {
        // SAFETY: the window is its thread's, which does this in between. A taskbar that hangs does not hold up the end.
        unsafe { SendMessageTimeoutW(window as HWND, LEAVE, 0, 0, SMTO_BLOCK, 500, null_mut()) };
    }
}

/// Asks the Luma whose sign has this window to come to the front. Runs in a second Luma, which Windows lets hand on its right to do so.
/// Says whether there is one.
pub fn call(window: isize) -> bool {
    let (mut name, mut process) = ([0u16; 16], 0);
    // SAFETY: a window that is gone has no name; the name's room is as large as said.
    unsafe {
        let length = GetClassNameW(window as HWND, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        let there = String::from_utf16_lossy(&name[..length]) == CLASS;
        if there {
            GetWindowThreadProcessId(window as HWND, &mut process);
            AllowSetForegroundWindow(process);
            PostMessageW(window as HWND, OPEN, 0, 0);
        }
        there
    }
}
