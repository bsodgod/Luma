//! A desktop that nobody sees, for the apps that a model uses. Windows lets each program make one within the sign-in of the
//! person, so it needs no password, no administrator and nothing to install. `computer.mjs` starts Luma with `ARG`. That one
//! makes the desktop and starts Luma once more on it, which reads a request in each line and answers in one. When the input
//! ends, the apps there are closed and the desktop is gone.
//!
//! Only the desktop on screen has the real mouse and keyboard. Here, controls are used by name, and the rest is posted to
//! the windows.

use crate::hub;
use crate::link::encode;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Security::TOKEN_QUERY;
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::*;
use windows::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, BSTR, HSTRING, Interface as _, PWSTR};

pub const ARG: &str = "--second-desktop";
const INSIDE: &str = "inside";
/// A window is made no larger than this, so that a picture of it is not.
const MOST: (i32, i32) = (1400, 950);
const MOST_CONTROLS: usize = 600;

pub type Told<T> = Result<T, String>;

/// Does its part if Luma was started for this.
pub fn run() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next()? != ARG {
        return None;
    }
    let done = if args.next().as_deref() == Some(INSIDE) { inside() } else { around() };
    if let Err(why) = &done {
        answer(&json!({ "id": 0, "error": why }));
    }
    Some(done.is_err() as i32)
}

fn answer(what: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{what}").and_then(|()| out.flush());
}

pub fn why(error: windows::core::Error) -> String {
    error.message().trim().to_string()
}

/// Makes the desktop, and waits for the one that works on it. If this ends in any way, so does all that was started there.
fn around() -> Told<()> {
    let name = format!("Luma-{}", std::process::id());
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    // SAFETY: all that is pointed to lives until the call returns, and the handles end with this process.
    unsafe {
        let _desktop = CreateDesktopW(&HSTRING::from(&name), None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None).map_err(why)?;
        let job = CreateJobObjectW(None, None).map_err(why)?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32).map_err(why)?;
        let (input, output) = (GetStdHandle(STD_INPUT_HANDLE).map_err(why)?, GetStdHandle(STD_OUTPUT_HANDLE).map_err(why)?);
        for pipe in [input, output] {
            SetHandleInformation(pipe, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).map_err(why)?;
        }
        let mut place: Vec<u16> = format!("WinSta0\\{name}\0").encode_utf16().collect();
        let mut line: Vec<u16> = format!("\"{}\" {ARG} {INSIDE}\0", own.display()).encode_utf16().collect();
        let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(place.as_mut_ptr()), dwFlags: STARTF_USESTDHANDLES, hStdInput: input, hStdOutput: output, ..Default::default() };
        let mut made = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, true, CREATE_SUSPENDED, None, None, &start, &mut made).map_err(why)?;
        if let Err(error) = AssignProcessToJobObject(job, made.hProcess) {
            let _ = TerminateProcess(made.hProcess, 1);
            return Err(why(error));
        }
        ResumeThread(made.hThread);
        WaitForSingleObject(made.hProcess, INFINITE);
    }
    Ok(())
}

fn inside() -> Told<()> {
    let mut desk = Desk::new(false)?;
    serve(&mut desk, std::io::stdin().lock(), std::io::stdout());
    desk.clear();
    Ok(())
}

/// Answers each line with one, until there are no more or it is told to leave.
pub fn serve(desk: &mut Desk, from: impl std::io::BufRead, mut to: impl Write) -> bool {
    for line in from.lines() {
        let Ok(line) = line else { break };
        let Ok(asked) = serde_json::from_str::<Value>(&line) else { continue };
        let told = match desk.does(&asked) {
            Ok(is) => json!({ "id": asked["id"], "is": is }),
            Err(why) => json!({ "id": asked["id"], "error": why }),
        };
        if writeln!(to, "{told}").and_then(|()| to.flush()).is_err() {
            break;
        }
        if asked["do"] == "leave" {
            return true;
        }
    }
    false
}

pub struct Desk {
    /// This desktop has a real mouse and keyboard, for it is on the screen of a session.
    real: bool,
    ui: IUIAutomation,
    /// What is asked of all controls at once, for each question alone takes time.
    wants: IUIAutomationCacheRequest,
    /// The controls of each window, as it was looked at last. Several chats can be at work here, each in its own.
    seen: BTreeMap<isize, Vec<IUIAutomationElement>>,
    /// Of each window, how much smaller its picture was.
    scale: BTreeMap<isize, f64>,
    since: u64,
    /// The apps that were started here so far, and of the last one that never was before: when, and the windows from before it.
    begun: BTreeSet<String>,
    fresh: Option<(Instant, BTreeSet<isize>)>,
}

#[derive(Clone, Copy)]
struct Win {
    at: HWND,
    process: u32,
}

impl Win {
    fn id(self) -> isize {
        self.at.0 as isize
    }

    fn title(self) -> String {
        let mut text = [0u16; 400];
        // SAFETY: the buffer is as long as said.
        let long = unsafe { GetWindowTextW(self.at, &mut text) };
        String::from_utf16_lossy(&text[..long as usize])
    }

    fn class(self) -> String {
        let mut text = [0u16; 200];
        // SAFETY: the buffer is as long as said.
        let long = unsafe { GetClassNameW(self.at, &mut text) };
        String::from_utf16_lossy(&text[..long as usize])
    }

    fn place(self) -> RECT {
        let mut place = RECT::default();
        // SAFETY: it writes one RECT.
        let _ = unsafe { GetWindowRect(self.at, &mut place) };
        place
    }

    /// Windows keeps some apps ready, whose windows are not to be seen.
    fn cloaked(self) -> bool {
        let mut on = 0u32;
        // SAFETY: it writes one number.
        unsafe { DwmGetWindowAttribute(self.at, DWMWA_CLOAKED, (&raw mut on).cast(), 4) }.is_ok() && on != 0
    }

    fn has(self, at: POINT) -> bool {
        let r = self.place();
        at.x >= r.left && at.x < r.right && at.y >= r.top && at.y < r.bottom
    }
}

/// The windows here that show, the topmost first.
fn windows() -> Vec<Win> {
    unsafe extern "system" fn each(at: HWND, all: LPARAM) -> BOOL {
        // SAFETY: `all` is the list below, which lives until the call returns.
        unsafe {
            if IsWindowVisible(at).as_bool() {
                let mut process = 0;
                GetWindowThreadProcessId(at, Some(&mut process));
                (*(all.0 as *mut Vec<Win>)).push(Win { at, process });
            }
        }
        true.into()
    }
    let mut all: Vec<Win> = vec![];
    // SAFETY: the callback gets the list and is not used after the call.
    let _ = unsafe { EnumDesktopWindows(None, Some(each), LPARAM(&raw mut all as isize)) };
    all.retain(|w| w.process != std::process::id() && !matches!(w.class().as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") && !w.cloaked());
    all
}

/// Where the program of a process is, and when it was started.
fn process(id: u32) -> Option<(PathBuf, u64)> {
    // SAFETY: the buffers are as long as said, and the handle is closed.
    unsafe {
        let it = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let (mut text, mut long) = ([0u16; 1024], 1024);
        let named = QueryFullProcessImageNameW(it, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut long);
        let mut times = [FILETIME::default(); 4];
        let [made, ended, kernel, user] = &mut times;
        let timed = GetProcessTimes(it, made, ended, kernel, user);
        let _ = CloseHandle(it);
        named.and(timed).ok()?;
        Some((String::from_utf16_lossy(&text[..long as usize]).into(), (times[0].dwHighDateTime as u64) << 32 | times[0].dwLowDateTime as u64))
    }
}

impl Desk {
    pub fn new(real: bool) -> Told<Self> {
        // SAFETY: plain calls of COM on a thread that stays as it is.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(why)?;
            // Windows gives a thread the state of the keyboard only once it has messages.
            let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(why)?;
            if let Ok(newer) = ui.cast::<IUIAutomation2>() {
                let _ = newer.SetTransactionTimeout(8000);
            }
            let wants = ui.CreateCacheRequest().map_err(why)?;
            for property in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_IsPasswordPropertyId, UIA_IsEnabledPropertyId, UIA_HasKeyboardFocusPropertyId, UIA_BoundingRectanglePropertyId, UIA_ValueValuePropertyId, UIA_ToggleToggleStatePropertyId, UIA_SelectionItemIsSelectedPropertyId] {
                wants.AddProperty(property).map_err(why)?;
            }
            wants.SetTreeScope(TreeScope_Subtree).map_err(why)?;
            wants.SetTreeFilter(&ui.ControlViewCondition().map_err(why)?).map_err(why)?;
            let since = process(std::process::id()).map_or(u64::MAX, |(_, since)| since);
            Ok(Self { real, ui, wants, seen: BTreeMap::new(), scale: BTreeMap::new(), since, begun: BTreeSet::new(), fresh: None })
        }
    }

    fn does(&mut self, asked: &Value) -> Told<Value> {
        let window = || {
            let id = asked["window"].as_str().and_then(|id| id.parse().ok()).unwrap_or(0);
            windows().into_iter().find(|w| w.id() == id).ok_or("This window is gone.")
        };
        match asked["do"].as_str().unwrap_or_default() {
            "windows" => Ok(windows().into_iter().map(|w| (w, w.title())).filter(|(_, title)| !title.trim().is_empty()).map(|(w, title)| {
                let app = process(w.process).and_then(|(file, _)| Some(file.file_stem()?.to_string_lossy().into_owned())).unwrap_or_default();
                json!({ "id": w.id().to_string(), "app": app, "title": title })
            }).collect()),
            "find" => found(asked["name"].as_str().unwrap_or_default()).map_err(why),
            "leave" => Ok(Value::Null),
            "open" if self.real => {
                let (app, before) = (asked["app"].as_str().unwrap_or_default(), windows().iter().map(|w| w.id()).collect());
                begin(app)?;
                if self.begun.insert(app.to_string()) {
                    self.fresh = Some((Instant::now(), before));
                }
                Ok(Value::Null)
            }
            "open" => open(asked["app"].as_str().unwrap_or_default(), asked["path"].as_str().unwrap_or_default()).map(|()| Value::Null),
            "look" => self.look(window()?, asked["sees"] == true),
            "step" => self.step(window()?, &asked["step"]).map(|()| Value::Null),
            other => Err(format!("There is no {other}.")),
        }
    }

    /// Menus and lists that belong to a window but are one of their own.
    fn over(&self, w: Win) -> Vec<Win> {
        windows().into_iter().take_while(|one| one.at != w.at).filter(|one| one.process == w.process && one.title().is_empty()).filter(|one| {
            let r = one.place();
            r.right - r.left > 8 && r.bottom - r.top > 8
        }).collect()
    }

    fn look(&mut self, w: Win, sees: bool) -> Told<Value> {
        // SAFETY: calls with a handle, which may be gone; then they fail.
        unsafe {
            let r = w.place();
            if IsIconic(w.at).as_bool() || IsZoomed(w.at).as_bool() {
                let _ = ShowWindow(w.at, SW_RESTORE);
            }
            if !self.scale.contains_key(&w.id()) || r.right - r.left > MOST.0 || r.bottom - r.top > MOST.1 {
                let r = w.place();
                let _ = SetWindowPos(w.at, None, 0, 0, (r.right - r.left).min(MOST.0), (r.bottom - r.top).min(MOST.1), SWP_NOZORDER | SWP_NOACTIVATE);
                sleep(Duration::from_millis(250));
            }
        }
        let mut controls = self.controls(w)?;
        // Browsers, and what is made of one, tell their controls only once somebody asks.
        for _ in 0..6 {
            if controls.len() > 14 || !w.class().starts_with("Chrome_") {
                break;
            }
            sleep(Duration::from_millis(400));
            controls = self.controls(w)?;
        }
        let picture = if sees { Some(self.picture(w)?) } else { None };
        self.scale.entry(w.id()).or_insert(1.);
        Ok(json!({ "elements": controls, "picture": picture }))
    }

    fn controls(&mut self, w: Win) -> Told<Vec<Value>> {
        let (mut told, mut seen) = (vec![], vec![]);
        // SAFETY: a plain call.
        self.seen.retain(|id, _| *id != w.id() && unsafe { IsWindow(Some(HWND(*id as *mut _))) }.as_bool());
        for (i, one) in std::iter::once(w).chain(self.over(w)).enumerate() {
            // SAFETY: COM calls on the thread that made the objects.
            match unsafe { self.ui.ElementFromHandleBuildCache(one.at, &self.wants) } {
                Ok(top) => add(&top, 0, &mut told, &mut seen),
                Err(error) if i == 0 => return Err(format!("This app does not tell what it shows: {}", why(error))),
                Err(_) => {}
            }
        }
        self.seen.insert(w.id(), seen);
        Ok(told)
    }

    fn picture(&mut self, w: Win) -> Told<String> {
        let place = w.place();
        let mut all = shot(w).ok_or("Windows gave no picture of this window.")?;
        for one in self.over(w).into_iter().rev() {
            let r = one.place();
            if let Some(more) = shot(one) {
                image::imageops::overlay(&mut all, &more, (r.left - place.left) as i64, (r.top - place.top) as i64);
            }
        }
        let scale = (MOST.0 as f64 / all.width() as f64).min(MOST.1 as f64 / all.height() as f64).min(1.);
        if scale < 1. {
            all = image::imageops::thumbnail(&all, (all.width() as f64 * scale) as u32, (all.height() as f64 * scale) as u32);
        }
        self.scale.insert(w.id(), scale);
        let mut file = std::io::Cursor::new(vec![]);
        image::DynamicImage::ImageRgba8(all).to_rgb8().write_to(&mut file, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(encode(file.get_ref()))
    }

    fn step(&mut self, w: Win, step: &Value) -> Told<()> {
        let number = |key: &str| step[key].as_f64().unwrap_or_default();
        let text = step["text"].as_str().unwrap_or_default();
        let (scale, r) = (self.scale.get(&w.id()).copied().unwrap_or(1.), w.place());
        let at = |x: &str, y: &str| {
            let at = POINT { x: r.left + (number(x) / scale) as i32, y: r.top + (number(y) / scale) as i32 };
            // A menu may reach over the edge of its window.
            if w.has(at) || self.over(w).iter().any(|one| one.has(at)) { Ok(at) } else { Err("This place is outside of the window.".to_string()) }
        };
        let kind = step["do"].as_str().unwrap_or_default();
        let control = match step["ref"].as_str() {
            Some(name) if ["press", "set", "type"].contains(&kind) => {
                let it = name.strip_prefix('e').and_then(|n| n.parse::<usize>().ok()).and_then(|n| self.seen.get(&w.id())?.get(n));
                Some(it.cloned().ok_or_else(|| format!("There is no {name} in this window. Look at it again."))?)
            }
            _ => None,
        };
        // SAFETY: COM calls on the thread that made the objects.
        if let Some(it) = &control && kind != "press" && unsafe { it.CurrentIsPassword() }.is_ok_and(|on| on.as_bool()) {
            return Err(PASSWORD.into());
        }
        if self.real {
            if !reached() {
                return Err("Windows shows a page of its own over everything there, such as a question for administrator rights. Tell the person: they can see it with Show.".into());
            }
            // Some apps, such as Calculator, take letters at once, but no Enter or shortcuts in the first seconds after their first start.
            if let Some((since, before)) = self.fresh.as_ref().filter(|_| kind == "keys") && !before.contains(&w.id()) {
                sleep(Duration::from_secs(6).saturating_sub(since.elapsed()));
            }
            front(w)?;
        }
        match (kind, control) {
            ("press", Some(it)) => press(&it),
            ("set", Some(it)) => {
                // SAFETY: as above.
                let value: IUIAutomationValuePattern = unsafe { it.GetCurrentPatternAs(UIA_ValuePatternId) }.map_err(|_| "This control takes no text this way. Click it and use `type`.")?;
                // Some windows only notice a text that was typed, such as the one that asks where to save.
                // SAFETY: as above.
                let kind = unsafe { it.CurrentControlType() }.unwrap_or_default();
                if self.real && text.len() < 400 && (kind == UIA_DocumentControlTypeId || [UIA_EditControlTypeId, UIA_ComboBoxControlTypeId].contains(&kind) && !text.contains('\n')) && unsafe { it.SetFocus() }.is_ok() {
                    sleep(Duration::from_millis(80));
                    struck(0x41, [true, false, false]);
                    if text.is_empty() { struck(0x2E, [false; 3]) } else { written(text) }
                    sleep(Duration::from_millis(120));
                    // SAFETY: as above.
                    if unsafe { value.CurrentValue() }.is_ok_and(|now| now.to_string().replace("\r\n", "\n").replace('\r', "\n") == text.replace("\r\n", "\n")) {
                        return Ok(());
                    }
                }
                unsafe { value.SetValue(&BSTR::from(text)) }.map_err(|e| format!("This control did not take the text ({}). Click it and use `type`.", why(e)))
            }
            ("type", control) => {
                if let Some(it) = control {
                    // SAFETY: as above.
                    unsafe { it.SetFocus() }.map_err(why)?;
                    sleep(Duration::from_millis(80));
                }
                self.open_to_text(w)?;
                if self.real {
                    written(text);
                    return Ok(());
                }
                let to = focus(w);
                for unit in text.replace("\r\n", "\n").encode_utf16() {
                    if unit == 10 { key(to, 0x0D, [false; 3]) } else { post(to, WM_CHAR, unit as usize, 1) }
                    sleep(Duration::from_millis(2));
                }
                Ok(())
            }
            ("keys", _) => {
                self.open_to_text(w)?;
                for (code, with) in keys(step["keys"].as_str().unwrap_or_default())? {
                    if self.real { struck(code, with) } else { key(focus(w), code, with) }
                }
                Ok(())
            }
            ("click", _) => {
                let (at, right) = (at("x", "y")?, step["button"] == "right");
                if self.real {
                    moved(at);
                    let (down, up) = if right { (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP) } else { (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP) };
                    for _ in 0..number("count").clamp(1., 3.) as u32 {
                        button(down, 0);
                        button(up, 0);
                    }
                    return Ok(());
                }
                if !right && self.by_name(w, at) {
                    return Ok(());
                }
                let to = self.under(w, at);
                let (down, up, twice, held) = if right { (WM_RBUTTONDOWN, WM_RBUTTONUP, WM_RBUTTONDBLCLK, 2) } else { (WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, 1) };
                mouse(to, WM_MOUSEMOVE, 0, at);
                for i in 0..number("count").clamp(1., 3.) as u32 {
                    mouse(to, if i == 1 { twice } else { down }, held, at);
                    mouse(to, up, 0, at);
                }
                Ok(())
            }
            ("drag", _) => {
                let (from, end) = (at("x", "y")?, at("to_x", "to_y")?);
                if self.real {
                    // Some apps take it for a drag only if it is as slow as that of a hand.
                    let rest = || sleep(Duration::from_millis(90));
                    moved(from);
                    rest();
                    button(MOUSEEVENTF_LEFTDOWN, 0);
                    rest();
                    for i in 1..=24 {
                        moved(POINT { x: from.x + (end.x - from.x) * i / 24, y: from.y + (end.y - from.y) * i / 24 });
                    }
                    rest();
                    button(MOUSEEVENTF_LEFTUP, 0);
                    return Ok(());
                }
                let to = self.under(w, from);
                mouse(to, WM_MOUSEMOVE, 0, from);
                mouse(to, WM_LBUTTONDOWN, 1, from);
                for i in 1..=12 {
                    mouse(to, WM_MOUSEMOVE, 1, POINT { x: from.x + (end.x - from.x) * i / 12, y: from.y + (end.y - from.y) * i / 12 });
                    sleep(Duration::from_millis(12));
                }
                mouse(to, WM_LBUTTONUP, 0, end);
                Ok(())
            }
            ("scroll", _) => {
                let at = at("x", "y")?;
                let turns = -(number("down") * 1.2).clamp(-12000., 12000.) as i32;
                if self.real {
                    moved(at);
                    button(MOUSEEVENTF_WHEEL, turns);
                    return Ok(());
                }
                // The place of a wheel is one of the screen, unlike that of a click.
                post(self.under(w, at), WM_MOUSEWHEEL, (turns as i16 as u16 as usize) << 16, pair(at.x, at.y));
                Ok(())
            }
            _ => Err(format!("There is no step `{kind}`.")),
        }
    }

    /// Nothing is typed into a password.
    fn open_to_text(&self, w: Win) -> Told<()> {
        // SAFETY: COM calls on the thread that made the objects.
        let secret = unsafe {
            let both = || self.ui.CreateAndCondition(&self.ui.CreatePropertyCondition(UIA_IsPasswordPropertyId, &true.into())?, &self.ui.CreatePropertyCondition(UIA_HasKeyboardFocusPropertyId, &true.into())?);
            both().and_then(|both| self.ui.ElementFromHandle(w.at)?.FindFirst(TreeScope_Subtree, &both)).is_ok()
        };
        if secret { Err(PASSWORD.into()) } else { Ok(()) }
    }

    /// The window that a click there reaches.
    fn under(&self, w: Win, at: POINT) -> HWND {
        let mut to = self.over(w).into_iter().find(|one| one.has(at)).unwrap_or(w).at;
        // SAFETY: calls with handles, which may be gone; then they fail.
        unsafe {
            loop {
                let mut here = at;
                let _ = ScreenToClient(to, &mut here);
                let next = ChildWindowFromPointEx(to, here, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
                if next.is_invalid() || next == to {
                    return to;
                }
                to = next;
            }
        }
    }

    /// Apps made with WPF ask where the real mouse is, so a click there goes to the control at this place.
    fn by_name(&self, w: Win, at: POINT) -> bool {
        let Some(seen) = self.seen.get(&w.id()).filter(|_| w.class().starts_with("HwndWrapper")) else { return false };
        // SAFETY: COM calls on the thread that made the objects.
        let mut there: Vec<_> = seen.iter().filter_map(|one| unsafe { one.CachedBoundingRectangle() }.ok().map(|r| (one, r))).filter(|(_, r)| at.x >= r.left && at.x < r.right && at.y >= r.top && at.y < r.bottom).collect();
        there.sort_by_key(|(_, r)| (r.right - r.left) as i64 * (r.bottom - r.top) as i64);
        there.iter().any(|(one, _)| press(one).is_ok())
    }

    /// Closes what was started here. Some programs do not end with the others by themselves, such as those of the store.
    fn clear(&self) {
        let mine = || windows().into_iter().filter(|w| process(w.process).is_some_and(|(_, made)| made >= self.since)).collect::<Vec<_>>();
        let ids: BTreeSet<u32> = mine().iter().map(|w| w.process).collect();
        mine().iter().for_each(|w| post(w.at, WM_CLOSE, 0, 0));
        for _ in 0..10 {
            if mine().is_empty() {
                break;
            }
            sleep(Duration::from_millis(100));
        }
        for id in ids.into_iter().filter(|id| process(*id).is_some_and(|(_, made)| made >= self.since)) {
            // SAFETY: the handle is closed. The process was started here, as its window and its age say.
            unsafe {
                if let Ok(it) = OpenProcess(PROCESS_TERMINATE, false, id) {
                    let _ = TerminateProcess(it, 0);
                    let _ = CloseHandle(it);
                }
            }
        }
    }
}

/// Tells of a control and of all in it.
fn add(one: &IUIAutomationElement, depth: usize, told: &mut Vec<Value>, seen: &mut Vec<IUIAutomationElement>) {
    if told.len() >= MOST_CONTROLS {
        return;
    }
    // SAFETY: COM calls on the thread that made the objects.
    unsafe {
        let name = one.CachedName().unwrap_or_default().to_string();
        let kind = one.CachedControlType().unwrap_or_default();
        let password = one.CachedIsPassword().unwrap_or_default().as_bool();
        let value = |property| one.GetCachedPropertyValue(property).ok();
        let text = value(UIA_ValueValuePropertyId).filter(|_| !password).and_then(|v| BSTR::try_from(&v).ok()).map(|text| text.to_string()).unwrap_or_default();
        // Boxes without a name only hold others.
        let bare = [UIA_PaneControlTypeId, UIA_GroupControlTypeId, UIA_CustomControlTypeId].contains(&kind) && name.trim().is_empty() && text.is_empty();
        if !bare {
            let toggled = value(UIA_ToggleToggleStatePropertyId).and_then(|v| i32::try_from(&v).ok()).filter(|on| kind == UIA_CheckBoxControlTypeId || kind == UIA_ButtonControlTypeId && *on != 2);
            told.push(json!({
                "id": format!("e{}", seen.len()), "depth": depth, "role": role(kind), "name": name, "text": text, "password": password,
                "enabled": one.CachedIsEnabled().map_or(true, |on| on.as_bool()),
                "focused": one.CachedHasKeyboardFocus().unwrap_or_default().as_bool(),
                "selected": value(UIA_SelectionItemIsSelectedPropertyId).and_then(|v| bool::try_from(&v).ok()).unwrap_or_default(),
                "toggleState": toggled.map(|on| ["off", "on", "partly"][on.clamp(0, 2) as usize]),
            }));
            seen.push(one.clone());
        }
        let Ok(under) = one.GetCachedChildren() else { return };
        for i in 0..under.Length().unwrap_or(0) {
            if let Ok(child) = under.GetElement(i) {
                add(&child, depth + !bare as usize, told, seen);
            }
        }
    }
}

/// Whether the mouse and the keyboard reach this desktop. A page of Windows itself, such as the greeting of a new account or a
/// question for more rights, is on another one and takes them all.
pub fn reached() -> bool {
    // SAFETY: the buffer is as long as said, and the desktop is closed.
    unsafe {
        let Ok(desktop) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) else { return false };
        let mut name = [0u16; 64];
        let done = GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 128, None);
        let _ = CloseDesktop(desktop);
        done.is_ok() && String::from_utf16_lossy(&name).trim_end_matches('\0') == "Default"
    }
}

/// Brings a window to the front, where the mouse and the keyboard go. Without that, what is typed would go somewhere else.
fn front(w: Win) -> Told<()> {
    let mut first = Win { at: HWND::default(), process: 0 };
    for turn in 0..24 {
        // SAFETY: calls with a handle, which may be gone; then they fail.
        unsafe {
            if IsIconic(w.at).as_bool() {
                let _ = ShowWindow(w.at, SW_RESTORE);
            }
            first.at = GetForegroundWindow();
            GetWindowThreadProcessId(first.at, Some(&mut first.process));
            // A menu or a question of this window may be in front of it, and would close. Another window of the app does not count.
            let of = std::iter::successors(Some(first.at), |at| GetWindow(*at, GW_OWNER).ok().filter(|at| !at.is_invalid())).take(8).any(|at| at == w.at);
            if of || first.process == w.process && first.title().is_empty() {
                if turn > 0 {
                    sleep(Duration::from_millis(120));
                }
                return Ok(());
            }
            // The start menu and the search. A new account has them open from the start. The windows of apps have another class.
            let menu = first.class() == "Windows.UI.Core.CoreWindow";
            if menu && !first.cloaked() {
                // The first one may only empty it. Any other key would be searched for.
                if turn % 4 == 0 {
                    struck(0x1B, [false; 3]);
                }
            } else if let Some(at) = title(w).filter(|_| menu || turn > 1) {
                // Even closed they can stay in front. A click on the window counts always.
                moved(at);
                button(MOUSEEVENTF_LEFTDOWN, 0);
                button(MOUSEEVENTF_LEFTUP, 0);
            } else {
                // Windows lets a program do this only after it had the last word, for which any key counts.
                send(&[pressed(0xE8, KEYBD_EVENT_FLAGS(0)), pressed(0xE8, KEYEVENTF_KEYUP)]);
                let _ = SetForegroundWindow(w.at);
            }
        }
        sleep(Duration::from_millis(120));
    }
    Err(format!("This window does not come to the front: {:?} ({}) stays there. Look at it with Show, or try again in a moment.", first.title(), first.class()))
}

/// A place in the title bar of a window, where a click does nothing else.
fn title(w: Win) -> Option<POINT> {
    let r = w.place();
    (6..40).step_by(6).flat_map(|y| (1..20).map(move |x| POINT { x: r.left + (r.right - r.left) * x / 20, y: r.top + y })).find(|at| {
        let mut what = 0;
        // SAFETY: plain calls, and a message without pointers.
        let its = unsafe { GetAncestor(WindowFromPoint(*at), GA_ROOT) == w.at && SendMessageTimeoutW(w.at, WM_NCHITTEST, WPARAM(0), LPARAM((at.y as i16 as isize) << 16 | at.x as u16 as isize), SMTO_ABORTIFHUNG, 500, Some(&mut what)).0 != 0 };
        its && what == HTCAPTION as usize
    })
}

fn send(all: &[INPUT]) {
    // SAFETY: a list with the size of its parts.
    unsafe { SendInput(all, size_of::<INPUT>() as i32) };
}

fn pressed(code: u16, how: KEYBD_EVENT_FLAGS) -> INPUT {
    let (key, scan) = if how.contains(KEYEVENTF_UNICODE) { (0, code) } else {
        // SAFETY: a plain call.
        (code, unsafe { MapVirtualKeyW(code as u32, MAPVK_VK_TO_VSC) } as u16)
    };
    let far = if key != 0 && matches!(code, 0x21..=0x28 | 0x2D | 0x2E) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(key), wScan: scan, dwFlags: how | far, ..Default::default() } } }
}

fn struck(code: u16, with: [bool; 3]) {
    let held: Vec<u16> = with.iter().zip([0x11, 0x10, 0x12]).filter(|(on, _)| **on).map(|(_, key)| key).collect();
    let up = |code| pressed(code, KEYEVENTF_KEYUP);
    // Held for a moment, as by a hand: some programs, such as games, only look now and then.
    send(&held.iter().chain([&code]).map(|key| pressed(*key, KEYBD_EVENT_FLAGS(0))).collect::<Vec<_>>());
    sleep(Duration::from_millis(40));
    send(&[up(code)].into_iter().chain(held.iter().rev().map(|key| up(*key))).collect::<Vec<_>>());
    sleep(Duration::from_millis(40));
}

fn written(text: &str) {
    for unit in text.replace("\r\n", "\n").encode_utf16() {
        match unit {
            10 => struck(0x0D, [false; 3]),
            9 => struck(0x09, [false; 3]),
            _ => send(&[pressed(unit, KEYEVENTF_UNICODE), pressed(unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]),
        }
        // Some apps, such as Notepad, look up a sign only later. If the next one is there by then, they take that one twice.
        sleep(Duration::from_millis(16));
    }
}

fn moved(at: POINT) {
    // SAFETY: a plain call.
    let (wide, high) = unsafe { (GetSystemMetrics(SM_CXSCREEN).max(2), GetSystemMetrics(SM_CYSCREEN).max(2)) };
    let part = |at: i32, of: i32| ((at as i64 * 65536 + of as i64 / 2) / of as i64) as i32;
    send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: part(at.x, wide), dy: part(at.y, high), dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, ..Default::default() } } }]);
    sleep(Duration::from_millis(12));
}

fn button(how: MOUSE_EVENT_FLAGS, turns: i32) {
    send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: turns as u32, dwFlags: how, ..Default::default() } } }]);
    sleep(Duration::from_millis(25));
}

/// The programs that start with Windows are for the person, not for this session.
pub fn quiet() {
    use windows::Win32::System::Registry::*;
    let mut id = 0;
    // SAFETY: the texts live until the calls return, and the keys are closed.
    unsafe {
        let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut id);
        for name in ["StartupHasBeenRun", "RunStuffHasBeenRun"] {
            let (path, mut key) = (HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{id}\{name}")), HKEY::default());
            if RegCreateKeyExW(HKEY_CURRENT_USER, &path, None, None, REG_OPTION_VOLATILE, KEY_WRITE, None, &mut key, None).is_ok() {
                let _ = RegCloseKey(key);
            }
        }
    }
}

/// The account this runs under, as Windows writes it.
pub fn person() -> Option<String> {
    use windows::Win32::Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_USER, TokenUser};
    let (mut token, mut room, mut size, mut text) = (HANDLE::default(), [0u64; 32], 0, PWSTR::null());
    // SAFETY: the room is as large as said and outlives the use of the SID in it, and the text is given back once.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let done = GetTokenInformation(token, TokenUser, Some(room.as_mut_ptr().cast()), size_of_val(&room) as u32, &mut size);
        let _ = CloseHandle(token);
        done.ok()?;
        ConvertSidToStringSidW((*room.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text).ok()?;
        let out = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.0.cast())));
        out
    }
}

/// The apps of the Start menu of this account.
fn found(name: &str) -> windows::core::Result<Value> {
    let name = name.trim().to_lowercase();
    let mut all = vec![];
    // SAFETY: COM calls on the thread that made the objects, and Windows' texts are given back once.
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(windows::core::w!("shell:AppsFolder"), None)?;
        let each: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let text = |item: &IShellItem, how| item.GetDisplayName(how).map(|text| { let out = text.to_string().unwrap_or_default(); CoTaskMemFree(Some(text.0.cast())); out }).unwrap_or_default();
        loop {
            let (mut one, mut count) = ([None], 0);
            if each.Next(&mut one, Some(&mut count)).is_err() || count == 0 {
                break;
            }
            if let Some(item) = &one[0] {
                let called = text(item, SIGDN_NORMALDISPLAY);
                if called.to_lowercase().contains(&name) {
                    all.push(json!({ "id": text(item, SIGDN_PARENTRELATIVEPARSING), "name": called }));
                }
            }
        }
    }
    // Many have a browser that is installed for them alone. The one of Windows is there for all, if not always in the Start menu.
    if "microsoft edge".contains(&name) && !all.iter().any(|one| one["name"] == "Microsoft Edge") && edge().is_some() {
        all.push(json!({ "id": "MSEdge", "name": "Microsoft Edge" }));
    }
    Ok(all.into())
}

fn edge() -> Option<PathBuf> {
    at_home("msedge").or_else(|| {
        let all = std::fs::read_dir(PathBuf::from(std::env::var_os("ProgramFiles(x86)")?).join("Microsoft\\EdgeCore")).ok()?;
        let number = |file: &PathBuf| file.file_name().map(|name| name.to_string_lossy().split('.').map(|n| n.parse().unwrap_or(0)).collect::<Vec<u32>>());
        all.flatten().map(|one| one.path()).filter(|folder| folder.join("msedge.exe").is_file()).max_by_key(number).map(|folder| folder.join("msedge.exe"))
    })
}

/// Starts an app the way the Start menu does.
fn begin(app: &str) -> Told<()> {
    // A browser tells what is in a page only if it is asked to from the start.
    let low = app.to_lowercase();
    if let Some(program) = ["msedge", "chrome", "brave", "vivaldi"].into_iter().find(|exe| low.starts_with(exe)).and_then(|exe| if exe == "msedge" { edge() } else { at_home(exe) }) {
        return launch(&program, FLAGS, None, false);
    }
    let what = HSTRING::from(format!("shell:AppsFolder\\{app}"));
    // SAFETY: the text lives until the call returns.
    let done = unsafe { ShellExecuteW(None, None, &what, None, None, SW_SHOWNORMAL) };
    if done.0 as isize > 32 { Ok(()) } else { Err(format!("Windows did not start it ({}).", done.0 as isize)) }
}

/// Where a program says it is.
fn at_home(exe: &str) -> Option<PathBuf> {
    use windows::Win32::System::Registry::*;
    let path = HSTRING::from(format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}.exe"));
    let (mut text, mut long) = ([0u16; 1024], 2048);
    // SAFETY: the buffer is as long as said.
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &path, None, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut long)) }.ok().ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&text[..(long as usize / 2).saturating_sub(1)]).trim_matches('"'))).filter(|file| file.is_file())
}

const FLAGS: &str = "--no-first-run --no-default-browser-check --disable-sync --disable-features=CalculateNativeWinOcclusion --force-renderer-accessibility";

const PASSWORD: &str = "The person fills in passwords themselves.";

fn role(kind: UIA_CONTROLTYPE_ID) -> &'static str {
    const NAMES: [&str; 41] = ["button", "calendar", "checkbox", "combobox", "edit", "link", "image", "listitem", "list", "menu", "menubar", "menuitem", "progressbar", "radio", "scrollbar", "slider", "spinner", "statusbar", "tabs", "tab", "text", "toolbar", "tooltip", "tree", "treeitem", "custom", "group", "thumb", "datagrid", "dataitem", "document", "splitbutton", "window", "pane", "header", "headeritem", "table", "titlebar", "separator", "zoom", "appbar"];
    NAMES.get((kind.0 - UIA_ButtonControlTypeId.0) as usize).copied().unwrap_or("control")
}

/// Uses a control the way it is meant to be.
fn press(it: &IUIAutomationElement) -> Told<()> {
    // SAFETY: COM calls on the thread that made the objects.
    unsafe {
        if !it.CurrentIsEnabled().map_err(|_| "The window is not as it was. Look at it again.")?.as_bool() {
            return Err("This control is switched off right now.".into());
        }
        if let Ok(p) = it.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            return p.Invoke().map_err(why);
        }
        if let Ok(p) = it.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            return p.Toggle().map_err(why);
        }
        if let Ok(p) = it.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
            return p.Select().map_err(why);
        }
        if let Ok(p) = it.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
            let open = p.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Expanded);
            return if open { p.Collapse() } else { p.Expand() }.map_err(why);
        }
        if let Ok(p) = it.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId) && p.CurrentDefaultAction().is_ok_and(|does| !does.is_empty()) {
            return p.DoDefaultAction().map_err(why);
        }
        if it.CurrentIsKeyboardFocusable().is_ok_and(|on| on.as_bool()) {
            return it.SetFocus().map_err(why);
        }
    }
    Err("This control cannot be pressed by its ref. Click it at its place in the picture.".into())
}

fn shot(w: Win) -> Option<image::RgbaImage> {
    let r = w.place();
    let (wide, high) = (r.right - r.left, r.bottom - r.top);
    if !(1..=8000).contains(&wide) || !(1..=8000).contains(&high) {
        return None;
    }
    let mut dots = vec![0u8; wide as usize * high as usize * 4];
    // SAFETY: the buffer has as many bytes as the size in `about` asks for, and all that is made here is let go.
    unsafe {
        let screen = GetDC(None);
        let (page, map) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, wide, high));
        let before = SelectObject(page, map.into());
        // 2: also what the graphics card draws.
        let done = PrintWindow(w.at, page, PRINT_WINDOW_FLAGS(2)).as_bool();
        SelectObject(page, before);
        let mut about = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: wide, biHeight: -high, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let lines = GetDIBits(page, map, 0, high as u32, Some(dots.as_mut_ptr().cast()), &mut about, DIB_RGB_COLORS);
        let _ = DeleteObject(map.into());
        let _ = DeleteDC(page);
        ReleaseDC(None, screen);
        if !done || lines == 0 {
            return None;
        }
    }
    dots.chunks_exact_mut(4).for_each(|dot| {
        dot.swap(0, 2);
        dot[3] = 255;
    });
    image::RgbaImage::from_raw(wide as u32, high as u32, dots)
}

fn pair(x: i32, y: i32) -> isize {
    ((y as u32) << 16 | (x as u32 & 0xffff)) as i32 as isize
}

fn post(to: HWND, what: u32, w: usize, l: isize) {
    // SAFETY: a message without pointers.
    let _ = unsafe { PostMessageW(Some(to), what, WPARAM(w), LPARAM(l)) };
}

fn mouse(to: HWND, what: u32, held: usize, mut at: POINT) {
    // SAFETY: it writes one POINT.
    let _ = unsafe { ScreenToClient(to, &mut at) };
    post(to, what, held, pair(at.x, at.y));
}

/// The part of a window that the keyboard goes to.
fn focus(w: Win) -> HWND {
    let mut about = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: it writes one struct of the size it says.
    unsafe {
        let thread = GetWindowThreadProcessId(w.at, None);
        if GetGUIThreadInfo(thread, &mut about).is_ok() && !about.hwndFocus.is_invalid() { about.hwndFocus } else { w.at }
    }
}

/// A key and which of Ctrl, Shift and Alt are held with it.
type Chord = (u16, [bool; 3]);

/// Shortcuts such as `ctrl+s`, one after the other.
fn keys(text: &str) -> Told<Vec<Chord>> {
    text.split_whitespace().map(|one| {
        let (mut with, mut code) = ([false; 3], None);
        // The plus itself is a key too.
        let parts: Vec<&str> = if one == "+" { vec!["+"] } else { one.split('+').map(|part| if part.is_empty() { "+" } else { part }).collect() };
        for part in parts {
            let low = part.to_lowercase();
            match low.as_str() {
                "ctrl" | "control" => with[0] = true,
                "shift" => with[1] = true,
                "alt" => with[2] = true,
                _ => code = Some(named(&low).or_else(|| {
                    let mut all = part.encode_utf16();
                    let unit = all.next().filter(|_| all.next().is_none())?;
                    // SAFETY: a plain call.
                    let found = unsafe { VkKeyScanW(unit) };
                    with[1] |= found != -1 && found & 0x100 != 0 && !part.chars().all(char::is_alphabetic);
                    (found != -1).then_some(found as u16 & 0xff)
                }).ok_or_else(|| format!("There is no key {part}."))?),
            }
        }
        code.map(|code| (code, with)).ok_or_else(|| format!("{one} lacks a key."))
    }).collect()
}

fn named(key: &str) -> Option<u16> {
    Some(match key {
        "enter" | "return" => 0x0D, "tab" => 0x09, "esc" | "escape" => 0x1B, "space" => 0x20, "backspace" => 0x08, "delete" | "del" => 0x2E, "insert" => 0x2D,
        "home" => 0x24, "end" => 0x23, "pageup" => 0x21, "pagedown" => 0x22, "left" => 0x25, "up" => 0x26, "right" => 0x27, "down" => 0x28,
        _ => 0x6F + key.strip_prefix('f')?.parse::<u16>().ok().filter(|n| (1..=24).contains(n))?,
    })
}

/// Posts a key. Apps ask Windows which others are held, so these are held in the state that both threads share for a moment.
fn key(to: HWND, code: u16, with: [bool; 3]) {
    // SAFETY: the state has 256 bytes, and the threads are parted again.
    unsafe {
        let (own, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(to, None));
        let any = with.contains(&true);
        let joined = any && AttachThreadInput(own, other, true).as_bool();
        let mut before = [0u8; 256];
        if joined && GetKeyboardState(&mut before).is_ok() {
            let mut now = before;
            for (held, keys) in with.iter().zip([[0x11, 0xA2], [0x10, 0xA0], [0x12, 0xA4]]) {
                keys.iter().for_each(|key| now[*key] = if *held { 0x80 } else { 0 });
            }
            let _ = SetKeyboardState(&now);
        }
        let far = matches!(code, 0x21..=0x28 | 0x2D | 0x2E) as isize;
        let about = 1 | (MapVirtualKeyW(code as u32, MAPVK_VK_TO_VSC) as isize) << 16 | far << 24 | (with[2] as isize) << 29;
        let (down, up) = if with[2] && !with[0] { (WM_SYSKEYDOWN, WM_SYSKEYUP) } else { (WM_KEYDOWN, WM_KEYUP) };
        post(to, down, code as usize, about);
        sleep(Duration::from_millis(if any { 90 } else { 15 }));
        post(to, up, code as usize, about | 3 << 30);
        sleep(Duration::from_millis(if any { 40 } else { 5 }));
        if joined {
            let _ = SetKeyboardState(&before);
            let _ = AttachThreadInput(own, other, false);
        }
    }
}

/// Starts an app of the Start menu here. `app` is its name for Windows, `path` its program or shortcut, if it has one.
fn open(app: &str, path: &str) -> Told<()> {
    if let Some((family, name)) = app.split_once('!') {
        return launch(&packaged(family, name)?, "", None, true);
    }
    let file = Path::new(path);
    let ends = |end: &str| file.extension().is_some_and(|e| e.eq_ignore_ascii_case(end));
    if app.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default();
        return launch(&root.join("explorer.exe"), "/separate,", None, true);
    }
    if ends("exe") {
        return launch(file, "", None, true);
    }
    if !ends("lnk") {
        return Err("Windows does not say which program this is, so it cannot be started here.".into());
    }
    let (program, args, folder) = shortcut(file).map_err(why)?;
    if !program.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Err("This is not a program of its own, so it cannot be started here.".into());
    }
    launch(&program, &args, Some(folder).filter(|folder| folder.is_dir()), true)
}

fn shortcut(file: &Path) -> windows::core::Result<(PathBuf, String, PathBuf)> {
    // SAFETY: the buffers are as long as said.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(file), STGM_READ)?;
        let (mut path, mut args, mut folder) = ([0u16; 1024], [0u16; 4096], [0u16; 1024]);
        link.GetPath(&mut path, std::ptr::null_mut(), 0)?;
        link.GetArguments(&mut args)?;
        link.GetWorkingDirectory(&mut folder)?;
        let text = |all: &[u16]| String::from_utf16_lossy(all.split(|unit| *unit == 0).next().unwrap_or_default());
        Ok((text(&path).into(), text(&args), text(&folder).into()))
    }
}

const STORE: &str = "This store app only runs on the desktop of the person. Use another app, or tell them that it needs \"My desktop\", in Luma's settings under Computer.";

/// The program of an app of the store, if it is one that also runs by itself.
fn packaged(family: &str, app: &str) -> Told<PathBuf> {
    let (mut count, mut long) = (0, 0);
    // SAFETY: the buffers are as long as Windows asked for.
    let folder = unsafe {
        let family = HSTRING::from(family);
        let _ = GetPackagesByPackageFamily(&family, &mut count, None, &mut long, None);
        if count == 0 {
            return Err("This app is not installed.".into());
        }
        let (mut names, mut text) = (vec![PWSTR::null(); count as usize], vec![0u16; long as usize]);
        GetPackagesByPackageFamily(&family, &mut count, Some(names.as_mut_ptr()), &mut long, Some(PWSTR(text.as_mut_ptr()))).ok().map_err(why)?;
        let (mut place, mut long) = ([0u16; 1024], 1024);
        GetPackagePathByFullName(names[0], &mut long, Some(PWSTR(place.as_mut_ptr()))).ok().map_err(why)?;
        PathBuf::from(String::from_utf16_lossy(&place[..(long as usize).saturating_sub(1)]))
    };
    let about = std::fs::read_to_string(folder.join("AppxManifest.xml")).map_err(|e| e.to_string())?;
    Ok(folder.join(program(&about, app).ok_or(STORE)?))
}

fn program(about: &str, app: &str) -> Option<String> {
    let has = |tag: &str, name: &str| tag.split_once(&format!(" {name}=\"")).and_then(|(_, rest)| Some(rest.split_once('"')?.0.to_string()));
    let all = about.replace(['\r', '\n', '\t'], " ");
    let tag = all.split("<Application ").skip(1).filter_map(|rest| rest.split_once('>')).map(|(tag, _)| format!(" {tag}")).find(|tag| has(tag, "Id").as_deref() == Some(app))?;
    let whole = has(&tag, "EntryPoint").as_deref() == Some("Windows.FullTrustApplication") || tag.contains(":TrustLevel=\"mediumIL\"");
    has(&tag, "Executable").filter(|_| whole)
}

/// What a browser gets, so that it does not go on in the one that the person has open, and is not signed in as them.
fn browser(program: &Path) -> Option<String> {
    let name = program.file_stem()?.to_string_lossy().to_lowercase();
    let own = hub::home().join("computer-browser").join(&name);
    match name.as_str() {
        "msedge" | "chrome" | "brave" | "vivaldi" | "opera" | "chromium" => Some(format!("--user-data-dir=\"{}\" {FLAGS}", own.display())),
        "firefox" => std::fs::create_dir_all(&own).ok().map(|()| format!("-no-remote -profile \"{}\"", own.display())),
        _ => None,
    }
}

fn launch(program: &Path, args: &str, folder: Option<PathBuf>, apart: bool) -> Told<()> {
    let line = format!("\"{}\" {args} {}\0", program.display(), if apart { browser(program) } else { None }.unwrap_or_default());
    let mut line: Vec<u16> = line.encode_utf16().collect();
    let folder = folder.or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from)).unwrap_or_default();
    // SAFETY: all that is pointed to lives until the call returns, and what is made here is let go.
    unsafe {
        // Not what this one was given, which can hold keys of the chat.
        let (mut token, mut fresh): (HANDLE, *mut c_void) = (HANDLE::default(), std::ptr::null_mut());
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(why)?;
        let made = CreateEnvironmentBlock(&mut fresh, Some(token), false);
        let _ = CloseHandle(token);
        made.map_err(why)?;
        let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut one = PROCESS_INFORMATION::default();
        let done = CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_UNICODE_ENVIRONMENT, Some(fresh), &HSTRING::from(folder.as_path()), &start, &mut one);
        let _ = DestroyEnvironmentBlock(fresh);
        match done {
            Ok(()) => {
                let _ = CloseHandle(one.hThread);
                let _ = CloseHandle(one.hProcess);
                Ok(())
            }
            Err(error) if error.code() == ERROR_ELEVATION_REQUIRED.to_hresult() => Err("This app wants to run as administrator, which only the person can allow.".into()),
            Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => Err("Windows does not start this app here. If the person has it open, they have to close it first.".into()),
            Err(error) => Err(why(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{browser, keys, program, role};
    use std::path::Path;
    use windows::Win32::UI::Accessibility::{UIA_AppBarControlTypeId, UIA_ButtonControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_WindowControlTypeId};

    #[test]
    fn shortcuts_are_read_as_people_write_them() {
        assert_eq!(keys("ctrl+shift+Home enter F5").unwrap(), [(0x24, [true, true, false]), (0x0D, [false; 3]), (0x74, [false; 3])]);
        assert_eq!(keys("Ctrl+s").unwrap(), [(0x53, [true, false, false])]);
        assert!(keys("ctrl+").is_ok() && keys("ctrl").is_err() && keys("ctrl+nokey").is_err());
    }

    #[test]
    fn only_store_apps_that_run_by_themselves_do_here() {
        let about = r#"<Applications><Application Id="App" Executable="PaintApp\mspaint.exe" EntryPoint="Windows.FullTrustApplication"><uap:X Id="Other"/></Application>
            <Application Id="New" Executable="a.exe" uap10:TrustLevel="mediumIL">x</Application><Application Id="Calc" Executable="CalculatorApp.exe" EntryPoint="CalculatorApp.App"/></Applications>"#;
        assert_eq!(program(about, "App").as_deref(), Some("PaintApp\\mspaint.exe"));
        assert_eq!(program(about, "New").as_deref(), Some("a.exe"));
        assert_eq!([program(about, "Calc"), program(about, "Other")], [None, None]);
    }

    #[test]
    fn a_browser_is_not_the_one_of_the_person() {
        assert!(browser(Path::new("C:\\x\\MSEdge.exe")).unwrap().contains("computer-browser\\msedge\""));
        assert_eq!(browser(Path::new("C:\\x\\notepad.exe")), None);
    }

    #[test]
    fn kinds_of_controls_have_their_names() {
        let names = [UIA_ButtonControlTypeId, UIA_EditControlTypeId, UIA_DocumentControlTypeId, UIA_WindowControlTypeId, UIA_AppBarControlTypeId].map(role);
        assert_eq!(names, ["button", "edit", "document", "window", "appbar"]);
    }
}
