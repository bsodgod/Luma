//! The keys that work in every program. Windows tells only the thread that asked for them, so they have one of their own.
//! Luma listens to no other key: it asks Windows for these two, and there is no hook.

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::channel::oneshot;
use std::ptr::null_mut;
use std::sync::mpsc;
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, GetLastError, POINT};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY, WM_QUIT};

/// The box alone, and the box with a picture.
pub const BOX: usize = 0;
pub const SHOT: usize = 1;
pub const NAMES: [&str; 2] = ["Open the box", "Open it with a picture"];
pub const DEFAULT: [&str; 2] = ["ctrl-alt-space", "ctrl-alt-s"];

/// A key as Windows wants it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Combo {
    held: u32,
    key: u32,
}

/// What Windows said to a key.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Held {
    #[default]
    None,
    Ours,
    /// Another program has it.
    Taken,
    Failed(u32),
}

/// One of the keys was pressed.
#[derive(Debug)]
pub struct Press {
    pub which: usize,
    /// The window that was in front, and where the mouse was. Both are asked at once, for they change.
    pub front: isize,
    pub mouse: (i32, i32),
}

struct Order {
    keys: [Option<Combo>; 2],
    done: oneshot::Sender<[Held; 2]>,
}

/// The thread with the keys. They are free again when it is dropped.
pub struct Hotkeys {
    thread: u32,
    orders: mpsc::Sender<Order>,
}

const CHANGED: u32 = WM_APP + 1;

impl Hotkeys {
    pub fn start() -> Option<(Self, UnboundedReceiver<Press>)> {
        let (presses, heard) = unbounded();
        let (orders, coming) = mpsc::channel();
        let (ready, begun) = mpsc::channel();
        std::thread::Builder::new().name("hotkeys".into()).spawn(move || live(&presses, &coming, &ready)).ok()?;
        let thread = begun.recv_timeout(Duration::from_secs(2)).ok()?;
        Some((Self { thread, orders }, heard))
    }

    /// Asks Windows for these keys and lets go of those before.
    pub fn hold(&self, keys: [Option<Combo>; 2]) -> oneshot::Receiver<[Held; 2]> {
        let (done, said) = oneshot::channel();
        let _ = self.orders.send(Order { keys, done });
        // SAFETY: a message without anything in it.
        unsafe { PostThreadMessageW(self.thread, CHANGED, 0, 0) };
        said
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        // SAFETY: as above. The thread lets go of its keys and ends.
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
    }
}

fn live(presses: &UnboundedSender<Press>, orders: &mpsc::Receiver<Order>, ready: &mpsc::Sender<u32>) {
    let (mut message, mut now) = (MSG::default(), [Held::None; 2]);
    // SAFETY: plain calls of this thread about its own keys and messages. The first one makes its queue, so that no message is lost.
    unsafe {
        PeekMessageW(&mut message, null_mut(), WM_APP, WM_APP, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            match message.message {
                WM_HOTKEY => {
                    let mut at = POINT::default();
                    GetCursorPos(&mut at);
                    let press = Press { which: message.wParam, front: front(), mouse: (at.x, at.y) };
                    let _ = presses.unbounded_send(press);
                }
                CHANGED => {
                    while let Ok(order) = orders.try_recv() {
                        let_go(&now);
                        now = std::array::from_fn(|i| order.keys[i].map_or(Held::None, |key| take(i, key)));
                        let _ = order.done.send(now);
                    }
                }
                _ => {}
            }
        }
    }
    let_go(&now);
}

fn front() -> isize {
    // A test only looks at its own windows, never at what the person has open.
    #[cfg(feature = "driver")]
    if std::env::var_os("GPUI_KIT_DRIVER").is_some() {
        let title: Vec<u16> = std::env::var("LUMA_TEST_FRONT").unwrap_or_default().encode_utf16().chain([0]).collect();
        // SAFETY: the title ends with a zero.
        return if title.len() > 1 { unsafe { windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(std::ptr::null(), title.as_ptr()) as isize } } else { 0 };
    }
    // SAFETY: a plain question.
    unsafe { GetForegroundWindow() as isize }
}

fn let_go(now: &[Held; 2]) {
    for i in (0..2).filter(|i| now[*i] == Held::Ours) {
        // SAFETY: this thread asked for it.
        unsafe { UnregisterHotKey(null_mut(), i as i32) };
    }
}

fn take(i: usize, key: Combo) -> Held {
    // SAFETY: a plain call. Without a window the thread itself hears of the key.
    unsafe {
        match RegisterHotKey(null_mut(), i as i32, key.held | MOD_NOREPEAT, key.key) {
            0 if GetLastError() == ERROR_HOTKEY_ALREADY_REGISTERED => Held::Taken,
            0 => Held::Failed(GetLastError()),
            _ => Held::Ours,
        }
    }
}

const PLAIN: &str = "Take a letter, a digit, Space or an F key.";

/// The key for a chord such as "ctrl-alt-space", or why it cannot be one that works everywhere.
pub fn read(chord: &str) -> Result<Combo, &'static str> {
    let mut parts: Vec<&str> = chord.split('-').collect();
    let name = parts.pop().unwrap_or_default();
    let [control, alt, shift] = ["ctrl", "alt", "shift"].map(|held| parts.contains(&held));
    if parts.contains(&"win") {
        return Err("Windows keeps the keys with the Windows key for itself.");
    }
    if parts.iter().any(|held| !matches!(*held, "ctrl" | "alt" | "shift")) {
        return Err(PLAIN);
    }
    let function = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok());
    let code = match (function, name.as_bytes()) {
        (Some(12), _) => return Err("Windows keeps F12 for debuggers."),
        (Some(n @ 1..=24), _) => VK_F1 as u32 + n - 1,
        (_, b"space") => VK_SPACE as u32,
        (_, [c @ (b'a'..=b'z' | b'0'..=b'9')]) => c.to_ascii_uppercase().into(),
        _ => return Err(PLAIN),
    };
    if parts.len() < 2 {
        return Err("It needs two of Ctrl, Alt and Shift, because other programs lose the key.");
    }
    if alt && !control && matches!(code as u16, VK_F4 | VK_SPACE) {
        return Err("Windows needs that one for its windows.");
    }
    let held = [(control, MOD_CONTROL), (alt, MOD_ALT), (shift, MOD_SHIFT)].into_iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum();
    Ok(Combo { held, key: code })
}

/// The character this key types, on keyboards where Ctrl+Alt is AltGr. It could not be typed any more.
pub fn types(key: Combo) -> Option<char> {
    if key.held & (MOD_CONTROL | MOD_ALT) != MOD_CONTROL | MOD_ALT {
        return None;
    }
    let mut keys = [0u8; 256];
    let shift = if key.held & MOD_SHIFT != 0 { 0x80 } else { 0 };
    (keys[VK_CONTROL as usize], keys[VK_MENU as usize], keys[VK_SHIFT as usize]) = (0x80, 0x80, shift);
    let mut text = [0u16; 8];
    // SAFETY: the lists are as long as Windows wants them. The 4 keeps it from remembering an accent for the next key.
    let length = unsafe {
        let layout = GetKeyboardLayout(0);
        ToUnicodeEx(key.key, MapVirtualKeyExW(key.key, MAPVK_VK_TO_VSC, layout), keys.as_ptr(), text.as_mut_ptr(), text.len() as i32, 4, layout)
    };
    // An accent that waits for its letter counts too.
    let length = length.unsigned_abs() as usize;
    String::from_utf16_lossy(&text[..length.min(text.len())]).chars().next().filter(|c| !c.is_control() && !c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT, Held, Hotkeys, read, types};
    use futures::executor::block_on;

    #[test]
    fn keys_that_others_need_are_refused() {
        for chord in DEFAULT.into_iter().chain(["ctrl-shift-9", "alt-shift-q", "ctrl-alt-shift-f9", "ctrl-shift-f1", "ctrl-alt-f13"]) {
            assert!(read(chord).is_ok(), "{chord}");
        }
        for (chord, word) in [("ctrl-alt-f12", "F12"), ("win-alt-s", "Windows key"), ("ctrl-win-space", "Windows key"), ("ctrl-s", "two of"), ("s", "two of"), ("f9", "two of"), ("ctrl-alt-delete", "letter"), ("ctrl-alt--", "letter"), ("ctrl-alt-ä", "letter"), ("ctrl-alt-f25", "letter"), ("alt-shift-f4", "windows")] {
            assert!(read(chord).is_err_and(|why| why.contains(word)), "{chord}: {:?}", read(chord));
        }
    }

    #[test]
    fn only_ctrl_and_alt_together_type_something() {
        assert_eq!(types(read("ctrl-shift-s").unwrap()), None);
        assert_eq!(types(read("ctrl-alt-f9").unwrap()), None);
    }

    /// With keys nobody uses, and only for a moment.
    #[test]
    fn a_key_has_one_owner_and_is_free_again() {
        let odd = [read("ctrl-alt-shift-f22").ok(), read("ctrl-alt-shift-f23").ok()];
        let (first, _heard) = Hotkeys::start().unwrap();
        assert_eq!(block_on(first.hold(odd)).unwrap(), [Held::Ours; 2]);
        let (second, _heard) = Hotkeys::start().unwrap();
        assert_eq!(block_on(second.hold([odd[1], None])).unwrap(), [Held::Taken, Held::None]);
        // Changed in one go, though the two swap places.
        assert_eq!(block_on(first.hold([odd[1], odd[0]])).unwrap(), [Held::Ours; 2]);
        assert_eq!(block_on(first.hold([None, None])).unwrap(), [Held::None; 2]);
        assert_eq!(block_on(second.hold(odd)).unwrap(), [Held::Ours; 2]);
        drop(second);
        let free = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            block_on(first.hold(odd)).unwrap() == [Held::Ours; 2]
        });
        assert!(free);
    }
}
