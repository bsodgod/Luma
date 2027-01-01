//! An account of Windows that belongs to the AI, signed in beside the person: a second session with a mouse, a keyboard and a
//! screen of its own. Windows calls it a child session and lets each person have one, over a Remote Desktop connection that
//! never leaves this PC. Luma makes up the password of the account, so nobody types one.
//!
//! Three more runs of Luma do the work. The one with `ask` belongs to a chat and passes its lines on. The one with `keep` holds
//! the connection, for all chats. The one with `host` is started by Windows in the session, and is the `Desk` there.

use super::hidden::{Desk, person, serve, why};
use crate::hub;
use serde_json::{Value, json};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{BufRead as _, BufReader, Read as _, Write};
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
use windows::Win32::Security::{LookupAccountNameW, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SID_NAME_USE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Ole::{DISPID_PROPERTYPUT, OleInitialize};
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS};
use windows::Win32::System::RemoteDesktop::{WTSEnableChildSessions, WTSGetChildSessionId, WTSIsChildSessionsEnabled};
use windows::Win32::System::Shutdown::{EWX_FORCE, EWX_LOGOFF, ExitWindowsEx, SHUTDOWN_REASON};
use windows::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, GUID, HRESULT, HSTRING, IUnknown, Interface as _, PCSTR, PCWSTR, PWSTR, w};

pub const ARG: &str = "--ai-account";
const NAME: &str = "LumaAI";
/// How large its screen is.
const SCREEN: (i32, i32) = (1600, 1000);
/// With nobody there it stays on for a moment, for the next answer.
const IDLE: Duration = Duration::from_secs(90);
/// The first sign-in of an account takes Windows a while.
const PATIENCE: Duration = Duration::from_secs(150);
const NOBODY: &str = "The AI's account is not set up. The person can do that in Luma's settings, under Computer.";

type Told<T> = Result<T, String>;

/// Does its part if Luma was started for this.
pub fn run() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next()? != ARG {
        return None;
    }
    let (part, more) = (args.next().unwrap_or_default(), args.collect::<Vec<_>>());
    let done = match (part.as_str(), &more[..]) {
        ("ask", _) => ask(),
        ("keep", _) => keep(),
        ("host", _) => host(),
        ("set-up", [word, person]) => made(Path::new(word), person),
        ("remove", _) => unmade(),
        _ => Err("Nothing to do.".into()),
    };
    if let Err(why) = &done {
        match part.as_str() {
            "ask" => println!("{}", json!({ "id": 0, "error": why })),
            // Nobody reads what the one with more rights writes.
            "set-up" | "remove" => _ = std::fs::write(said(), why),
            _ => {}
        }
    }
    Some(done.is_err() as i32)
}

/// Where the account can read: Luma's program for it, and how Windows was set before.
fn place() -> PathBuf {
    std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_default().join(NAME)
}

/// Its password, which only the account of the person can decipher.
fn word() -> PathBuf {
    hub::home().join("ai-account")
}

fn said() -> PathBuf {
    std::env::temp_dir().join("luma-ai-account.txt")
}

/// Where files go that both should reach: it cannot open those of the person.
pub fn shared() -> PathBuf {
    place().join("Shared")
}

pub fn there() -> bool {
    word().is_file() && place().join("Luma.exe").is_file()
}

/// Whether Windows can do this at all.
fn able() -> bool {
    let mut on = Default::default();
    // The home edition lacks the Remote Desktop host.
    // SAFETY: a plain call.
    !edition().starts_with("Core") && unsafe { WTSIsChildSessionsEnabled(&mut on) }.as_bool()
}

fn edition() -> String {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let (mut text, mut long) = ([0u16; 64], 128);
    // SAFETY: the buffer is as long as said.
    let _ = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("EditionID"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut long)) };
    String::from_utf16_lossy(&text[..(long as usize / 2).saturating_sub(1).min(64)])
}

/// Encrypts something so that only this account of Windows can read it, or reads it back.
pub fn guard(data: &[u8], back: bool) -> Told<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut to = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Windows gives a buffer as long as it says, which is given back once.
    unsafe {
        if back { CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) } else { CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) }.map_err(why)?;
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(to.pbData.cast())));
        Ok(out)
    }
}

/// Makes the account. Windows asks the person for more rights once.
pub fn set_up() -> Told<()> {
    stop();
    if !able() {
        return Err("This needs Windows Pro. On the Home edition, use the invisible desktop.".into());
    }
    let new = word().with_extension("new");
    let text = format!("{}-{}-aA1!", uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let data = guard(text.as_bytes(), false)?;
    std::fs::create_dir_all(hub::home()).and_then(|()| std::fs::write(&new, data)).map_err(|e| e.to_string())?;
    let done = raised(&format!("{ARG} set-up \"{}\" {}", new.display(), person().ok_or("Windows does not say who you are.")?));
    if done.is_ok() {
        return std::fs::rename(&new, word()).map_err(|e| e.to_string());
    }
    // It may have got the new password already, so the one from before is worth nothing. Setting it up again makes it right.
    let _ = (std::fs::remove_file(&new), std::fs::remove_file(word()));
    done
}

/// Takes the account, its files and all settings away.
pub fn remove() -> Told<()> {
    stop();
    raised(&format!("{ARG} remove"))?;
    let _ = std::fs::remove_file(word());
    Ok(())
}

/// Runs Luma with the rights of an administrator and waits for it.
fn raised(args: &str) -> Told<()> {
    let _ = std::fs::remove_file(said());
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    if raise(&own, args)? == 0 { Ok(()) } else { Err(std::fs::read_to_string(said()).unwrap_or("Windows did not do it.".into())) }
}

/// Runs a program with the rights of an administrator, which Windows asks the person for, and waits for it. Gives its code.
pub fn raise(program: &Path, args: &str) -> Told<u32> {
    let (own, args) = (HSTRING::from(program), HSTRING::from(args));
    let mut how = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS, lpVerb: w!("runas"), lpFile: PCWSTR(own.as_ptr()), lpParameters: PCWSTR(args.as_ptr()), nShow: SW_HIDE.0, ..Default::default() };
    let mut code = 1;
    // SAFETY: the texts live until the call returns, and the handle is closed.
    unsafe {
        ShellExecuteExW(&mut how).map_err(|e| if e.code() == ERROR_CANCELLED.to_hresult() { "You said no to Windows' question.".into() } else { why(e) })?;
        WaitForSingleObject(how.hProcess, INFINITE);
        let _ = GetExitCodeProcess(how.hProcess, &mut code);
        let _ = CloseHandle(how.hProcess);
    }
    Ok(code)
}

const MAKE: &str = include_str!("seat-make.ps1");
const UNMAKE: &str = include_str!("seat-remove.ps1");

fn script(text: &str, more: &[(&str, &str)]) -> Told<()> {
    let mut child = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", "-"]).envs(more.iter().copied()).env("LUMA_NAME", NAME)
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(|e| e.to_string())?;
    // Read line by line, so a part in braces ends with an empty line.
    child.stdin.take().map(|mut to| write!(to, "& {{\n{text}\n}}\n\nexit $LASTEXITCODE\n")).transpose().map_err(|e| e.to_string())?;
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    let told = String::from_utf8_lossy(&done.stderr).trim().to_string();
    if told.is_empty() { Ok(()) } else { Err(told.lines().next().unwrap_or_default().chars().take(400).collect()) }
}

/// The part of `set_up` that has more rights.
fn made(new: &Path, person: &str) -> Told<()> {
    let text = std::fs::read(new).map_err(|e| e.to_string()).and_then(|data| guard(&data, true)).map_err(|_| "Your own Windows account has to be an administrator for this.")?;
    let mut on = Default::default();
    // SAFETY: plain calls.
    let _ = unsafe { WTSIsChildSessionsEnabled(&mut on) };
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    script(MAKE, &[("LUMA_WORD", &String::from_utf8_lossy(&text)), ("LUMA_PERSON", person), ("LUMA_EXE", &own.to_string_lossy()), ("LUMA_CHILD", if on.as_bool() { "1" } else { "0" })])?;
    unsafe { WTSEnableChildSessions(true) }.ok().map_err(why)
}

fn unmade() -> Told<()> {
    let was: Value = std::fs::read(place().join("before.json")).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
    script(UNMAKE, &[])?;
    // SAFETY: a plain call.
    if was["child"] == "0" { unsafe { WTSEnableChildSessions(false) }.ok().map_err(why) } else { Ok(()) }
}

/// The account as Windows writes it.
fn account() -> Told<String> {
    let (mut sid, mut long) = ([0u64; 16], 128);
    let (mut domain, mut wide, mut kind) = ([0u16; 256], 256, SID_NAME_USE::default());
    let mut text = PWSTR::null();
    // SAFETY: the buffers are as long as said, and the text is given back once.
    unsafe {
        LookupAccountNameW(None, &HSTRING::from(NAME), Some(PSID(sid.as_mut_ptr().cast())), &mut long, Some(PWSTR(domain.as_mut_ptr())), &mut wide, &mut kind).map_err(|_| NOBODY)?;
        windows::Win32::Security::Authorization::ConvertSidToStringSidW(PSID(sid.as_mut_ptr().cast()), &mut text).map_err(why)?;
        let out = text.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(out)
    }
}

/// One pipe is for the chats of the person, and one for the session. No other account can open them.
fn pipe(of: &str) -> String {
    format!(r"\\.\pipe\luma-ai-account-{of}")
}

fn end(name: &str, who: &str, first: bool) -> Told<File> {
    let rule = HSTRING::from(format!("D:P(A;;GA;;;{})(A;;GRGW;;;{who})", person().unwrap_or_default()));
    let mut rights = PSECURITY_DESCRIPTOR::default();
    let flags = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
    // SAFETY: the rights live until the pipe has them, and the handle is taken over once.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&rule, SDDL_REVISION_1, &mut rights, None).map_err(why)?;
        let how = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: rights.0, bInheritHandle: false.into() };
        let pipe = CreateNamedPipeW(&HSTRING::from(name), flags, PIPE_REJECT_REMOTE_CLIENTS, 32, 1 << 16, 1 << 16, 0, Some(&how));
        let error = windows::core::Error::from_thread();
        LocalFree(Some(HLOCAL(rights.0)));
        if pipe.is_invalid() { Err(why(error)) } else { Ok(File::from_raw_handle(pipe.0)) }
    }
}

fn waits(pipe: &File) -> bool {
    // SAFETY: a plain call on an open handle.
    unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) }.map_or_else(|e| e.code() == ERROR_PIPE_CONNECTED.to_hresult(), |()| true)
}

fn reach(name: &str) -> std::io::Result<File> {
    OpenOptions::new().read(true).write(true).security_qos_flags(windows::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION.0).open(name)
}

fn started() -> Told<File> {
    if !there() {
        return Err(NOBODY.into());
    }
    if let Ok(pipe) = reach(&pipe("chats")) {
        return Ok(pipe);
    }
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    // It outlives the chat that needed it first, if Windows lets it.
    let run = |flags| Command::new(&own).args([ARG, "keep"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn();
    run(CREATE_NO_WINDOW.0 | CREATE_BREAKAWAY_FROM_JOB.0).or_else(|_| run(CREATE_NO_WINDOW.0)).map_err(|e| e.to_string())?;
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match reach(&pipe("chats")) {
            Ok(pipe) => return Ok(pipe),
            Err(error) if Instant::now() > until => return Err(format!("The AI's session did not start: {error}")),
            Err(_) => sleep(Duration::from_millis(100)),
        }
    }
}

/// Passes the lines of a chat on.
fn ask() -> Told<()> {
    let to = started()?;
    let mut back = BufReader::new(to.try_clone().map_err(|e| e.to_string())?);
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let mut told = String::new();
        writeln!(&to, "{line}").and_then(|()| back.read_line(&mut told)).ok().filter(|long| *long > 0).ok_or("The AI's session ended, with all that was open there.")?;
        let mut out = std::io::stdout().lock();
        out.write_all(told.as_bytes()).and_then(|()| out.flush()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Asks the one that keeps the session, for the window.
fn tell(what: &str, start: bool) -> Told<Value> {
    let to = if start { started()? } else { reach(&pipe("chats")).map_err(|_| "It is not on.")? };
    let mut told = String::new();
    writeln!(&to, "{}", json!({ "id": 1, "do": what })).and_then(|()| BufReader::new(&to).read_line(&mut told)).map_err(|e| e.to_string())?;
    let told: Value = serde_json::from_str(&told).map_err(|_| "It does not answer.")?;
    told["error"].as_str().map_or_else(|| Ok(told["is"].clone()), |why| Err(why.into()))
}

/// Shows its screen in a window, in which the mouse and the keyboard of the person work too.
pub fn show() -> Told<()> {
    tell("show", true).map(drop)
}

fn on() -> bool {
    reach(&pipe("chats")).is_ok()
}

pub fn stop() {
    let gone = |tenths| (0..tenths).any(|_| {
        let gone = !on() && child().is_none();
        if !gone {
            sleep(Duration::from_millis(100));
        }
        gone
    });
    let kept = tell("stop", false).is_ok();
    // A session can outlive the one that kept it, for example if that was ended by force. Only a new one can close it then. But it
    // may also be about to go, so this waits first.
    if !gone(if kept { 200 } else { 30 }) && there() && tell("stop", true).is_ok() {
        gone(200);
    }
}

/// What the threads of the one that keeps the session share.
#[derive(Default)]
struct Shared {
    host: Mutex<Option<File>>,
    /// Chats that are connected, and when it was used last.
    chats: AtomicU32,
    used: Mutex<Option<Instant>>,
    /// The window with its screen is to be shown, and is.
    show: AtomicBool,
    shown: AtomicBool,
    /// Why there will be no session.
    failed: Mutex<String>,
    ending: AtomicBool,
}

static SHARED: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

impl Shared {
    fn passes(&self, line: &str) -> Told<String> {
        let until = Instant::now() + PATIENCE;
        loop {
            if self.ending.load(SeqCst) {
                return Err("The AI's session is being closed.".into());
            }
            let failed = self.failed.lock().unwrap().clone();
            if !failed.is_empty() {
                return Err(failed);
            }
            let mut host = self.host.lock().unwrap();
            if let Some(pipe) = &*host {
                let mut told = String::new();
                if writeln!(&*pipe, "{line}").is_ok() && BufReader::new(pipe).read_line(&mut told).is_ok_and(|long| long > 0) {
                    return Ok(told);
                }
                *host = None;
                return Err("The AI's session was interrupted. Look at the window again.".into());
            }
            drop(host);
            if Instant::now() > until {
                return Err("The AI's session did not start in time.".into());
            }
            sleep(Duration::from_millis(100));
        }
    }

    fn chat(&self, pipe: File) {
        self.chats.fetch_add(1, SeqCst);
        let Ok(from) = pipe.try_clone() else { return };
        for line in BufReader::new(from).lines() {
            let Ok(line) = line else { break };
            // The window only looked whether it is on, unless a line came.
            *self.used.lock().unwrap() = Some(Instant::now());
            let asked: Value = serde_json::from_str(&line).unwrap_or_default();
            let told = match asked["do"].as_str() {
                Some("show") => { self.show.store(true, SeqCst); Ok(json!({ "id": asked["id"], "is": true }).to_string() + "\n") }
                Some("stop") => { self.ending.store(true, SeqCst); Ok(json!({ "id": asked["id"], "is": true }).to_string() + "\n") }
                _ => self.passes(&line),
            }.unwrap_or_else(|why| json!({ "id": asked["id"], "error": why }).to_string() + "\n");
            if (&pipe).write_all(told.as_bytes()).is_err() {
                break;
            }
        }
        self.chats.fetch_sub(1, SeqCst);
    }
}

/// The account gets the program that runs here, after an update too.
fn fresh() -> Told<()> {
    let (own, its) = (std::env::current_exe().map_err(|e| e.to_string())?, place().join("Luma.exe"));
    let about = |file: &Path| std::fs::metadata(file).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
    // While its session goes on, its program does too.
    if child().is_none() && about(&own) != about(&its) {
        std::fs::copy(&own, &its).map_err(|e| format!("The program of the AI's account could not be renewed: {e}"))?;
    }
    Ok(())
}

/// Holds the session until nobody needs it.
fn keep() -> Told<()> {
    let (its, me) = (account()?, person().ok_or("Windows does not say who you are.")?);
    let shared = Arc::new(Shared::default());
    *SHARED.lock().unwrap() = Some(shared.clone());
    let (mut chats, mut hosts) = (end(&pipe("chats"), &me, true)?, end(&pipe("host"), &its, true)?);
    let one = shared.clone();
    spawn(move || loop {
        let came = waits(&chats);
        let Ok(next) = end(&pipe("chats"), &me, false) else { return };
        let (now, one) = (std::mem::replace(&mut chats, next), one.clone());
        if came {
            spawn(move || one.chat(now));
        }
    });
    let one = shared.clone();
    spawn(move || loop {
        let came = waits(&hosts);
        let Ok(next) = end(&pipe("host"), &its, false) else { return };
        let now = std::mem::replace(&mut hosts, next);
        if came {
            *one.host.lock().unwrap() = Some(now);
        }
    });
    if let Err(why) = fresh().and_then(|()| session(&shared)) {
        *shared.failed.lock().unwrap() = why;
        // Long enough for those who wait to hear it.
        sleep(Duration::from_secs(3));
    }
    Ok(())
}

/// A session of the AI that is there, if any.
fn child() -> Option<u32> {
    let mut id = 0;
    // SAFETY: it writes one number.
    unsafe { WTSGetChildSessionId(&mut id) }.as_bool().then_some(id).filter(|id| *id != u32::MAX && *id != 0)
}

/// Makes it the session of the AI instead of a sign-in from afar. Scripts have no word for this part of the control.
fn beside(view: &IDispatch) -> Told<()> {
    const EXTENDED: GUID = GUID::from_u128(0x302D8188_0052_4807_806A_362B628F9AC5);
    type Put = unsafe extern "system" fn(*mut c_void, *mut c_void, *const VARIANT) -> HRESULT;
    let (name, yes, mut it) = (BSTR::from("ConnectToChildSession"), VARIANT::from(true), std::ptr::null_mut());
    // SAFETY: the interface has this function right after the three that all have. It is let go once, by `_held`.
    unsafe {
        view.query(&EXTENDED, &mut it).ok().map_err(why)?;
        let _held = IUnknown::from_raw(it);
        let put = std::mem::transmute::<*const c_void, Put>(*(*it.cast::<*const *const c_void>()).add(3));
        put(it, name.as_ptr() as *mut c_void, &yes).ok().map_err(why)
    }
}

/// A property or a method by its name.
fn invoke(on: &IDispatch, name: &str, flags: DISPATCH_FLAGS, value: Option<VARIANT>) -> Told<VARIANT> {
    let (text, mut id, mut put, mut out) = (HSTRING::from(name), 0, DISPID_PROPERTYPUT, VARIANT::default());
    let mut value = value.map(|v| [v]);
    // SAFETY: all that is pointed to lives until the call returns.
    unsafe {
        on.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(text.as_ptr()), 1, 0, &mut id).map_err(|e| format!("{name}: {}", why(e)))?;
        let mut with = DISPPARAMS::default();
        if let Some(value) = &mut value {
            (with.rgvarg, with.cArgs, with.rgdispidNamedArgs, with.cNamedArgs) = (value.as_mut_ptr(), 1, &mut put, 1);
        }
        on.Invoke(id, &GUID::zeroed(), 0, flags, &with, Some(&mut out), None, None).map_err(|e| format!("{name}: {}", why(e)))?;
    }
    Ok(out)
}

fn put(on: &IDispatch, name: &str, value: impl Into<VARIANT>) -> Told<()> {
    invoke(on, name, DISPATCH_PROPERTYPUT, Some(value.into())).map(drop)
}

fn get(on: &IDispatch, name: &str) -> Told<VARIANT> {
    invoke(on, name, DISPATCH_PROPERTYGET, None)
}

fn part(on: &IDispatch, name: &str) -> Told<IDispatch> {
    IDispatch::try_from(&get(on, name)?).map_err(why)
}

/// Puts the control of Windows that shows a Remote Desktop into a window.
fn control(window: HWND) -> Told<(HWND, IDispatch)> {
    // SAFETY: the functions have these forms, and the objects stay on this thread.
    unsafe {
        let atl = LoadLibraryW(w!("atl.dll")).map_err(why)?;
        let find = |name: &'static [u8]| GetProcAddress(atl, PCSTR(name.as_ptr())).ok_or("Windows lacks a part that this needs.");
        let begin: extern "system" fn() -> i32 = std::mem::transmute(find(b"AtlAxWinInit\0")?);
        let of: extern "system" fn(HWND, *mut *mut c_void) -> HRESULT = std::mem::transmute(find(b"AtlAxGetControl\0")?);
        begin();
        let holder = CreateWindowExW(WINDOW_EX_STYLE(0), w!("AtlAxWin"), w!("{8B918B82-7985-4C24-89DF-C33AD2BBFBCD}"), WS_CHILD | WS_VISIBLE, 0, 0, SCREEN.0, SCREEN.1, Some(window), None, None, None).map_err(why)?;
        let mut it = std::ptr::null_mut();
        of(holder, &mut it).ok().map_err(why)?;
        Ok((holder, IUnknown::from_raw(it).cast().map_err(why)?))
    }
}

/// Where nobody sees it. Smaller than all, it would get no picture any more.
const AWAY: i32 = -30_000;

/// Puts the window with its screen in the middle, and in front.
fn shows(window: HWND) {
    // SAFETY: plain calls with a window of this thread.
    unsafe {
        let (wide, high) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let part = (wide as f64 * 0.8 / SCREEN.0 as f64).min(high as f64 * 0.8 / SCREEN.1 as f64).min(1.);
        let size = ((SCREEN.0 as f64 * part) as i32, (SCREEN.1 as f64 * part) as i32);
        let _ = ShowWindow(window, SW_HIDE);
        SetWindowLongPtrW(window, GWL_EXSTYLE, WS_EX_APPWINDOW.0 as isize);
        let _ = SetWindowPos(window, None, (wide - size.0) / 2, (high - size.1) / 2, size.0, size.1, SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(window);
    }
}

unsafe extern "system" fn heard(window: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let shared = SHARED.lock().unwrap().clone();
    // SAFETY: calls with the window that this is about.
    unsafe {
        match what {
            WM_CLOSE => {
                let _ = ShowWindow(window, SW_HIDE);
                SetWindowLongPtrW(window, GWL_EXSTYLE, (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize);
                let _ = SetWindowPos(window, None, AWAY, AWAY, SCREEN.0, SCREEN.1, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                shared.inspect(|s| {
                    s.shown.store(false, SeqCst);
                    *s.used.lock().unwrap() = Some(Instant::now());
                });
            }
            WM_SIZE => {
                if let Ok(inner) = GetWindow(window, GW_CHILD) {
                    let _ = MoveWindow(inner, 0, 0, (l.0 & 0xffff) as i32, (l.0 >> 16 & 0xffff) as i32, true);
                }
            }
            _ => return DefWindowProcW(window, what, w, l),
        }
    }
    LRESULT(0)
}

/// Signs the AI in, and stays until it is out again.
fn session(shared: &Arc<Shared>) -> Told<()> {
    let text = std::fs::read(word()).map_err(|_| NOBODY.to_string()).and_then(|data| guard(&data, true))?;
    // SAFETY: a window and COM objects on the thread that made them.
    let (window, view) = unsafe {
        OleInitialize(None).map_err(why)?;
        let class = WNDCLASSW { lpfnWndProc: Some(heard), lpszClassName: w!("LumaAIAccount"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
        let window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("LumaAIAccount"), w!("The AI's desktop. Close this to hide it again"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, AWAY, AWAY, SCREEN.0, SCREEN.1, None, None, None, None).map_err(why)?;
        (window, control(window)?.1)
    };
    *shared.used.lock().unwrap() = Some(Instant::now());
    put(&view, "Server", "localhost")?;
    put(&view, "Domain", std::env::var("COMPUTERNAME").unwrap_or_default().as_str())?;
    put(&view, "UserName", NAME)?;
    put(&view, "DesktopWidth", SCREEN.0)?;
    put(&view, "DesktopHeight", SCREEN.1)?;
    let more = part(&view, "AdvancedSettings9")?;
    put(&more, "ClearTextPassword", String::from_utf8_lossy(&text).as_ref())?;
    put(&more, "EnableCredSspSupport", true)?;
    put(&more, "AuthenticationLevel", 0)?;
    put(&more, "SmartSizing", true)?;
    // Nothing of the person goes there by itself.
    for shares in ["RedirectClipboard", "RedirectDrives", "RedirectPrinters", "RedirectPorts", "RedirectSmartCards", "RedirectDevices", "RedirectPOSDevices", "AudioCaptureRedirectionMode"] {
        put(&more, shares, false)?;
    }
    let sound = part(&view, "SecuredSettings3")?;
    put(&sound, "AudioRedirectionMode", 2)?;
    put(&sound, "KeyboardHookMode", 0)?;
    beside(&view)?;
    // SAFETY: plain calls with the window from above.
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        SetTimer(Some(window), 1, 200, None);
    }
    invoke(&view, "Connect", DISPATCH_METHOD, None)?;
    let (from, mut was, mut asked) = (Instant::now(), false, None::<Instant>);
    let mut message = MSG::default();
    // SAFETY: the usual loop.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if message.message != WM_TIMER {
            continue;
        }
        if shared.show.swap(false, SeqCst) {
            shows(window);
            shared.shown.store(true, SeqCst);
        }
        let state = get(&view, "Connected").ok().and_then(|v| i16::try_from(&v).ok()).unwrap_or(0);
        was |= state == 1;
        if asked.is_none() && state == 0 && from.elapsed() > Duration::from_secs(2) {
            // It ended by itself, or never began.
            let reason = get(&view, "ExtendedDisconnectReason").ok().and_then(|v| i32::try_from(&v).ok()).unwrap_or(0);
            return if was && child().is_none() { Ok(()) } else { Err(format!("Windows did not let the AI's account in (reason {reason}).")) };
        }
        if from.elapsed() > PATIENCE && shared.host.try_lock().is_ok_and(|host| host.is_none()) && child().is_none() {
            return Err("Windows did not start the AI's session in time.".into());
        }
        let idle = shared.chats.load(SeqCst) == 0 && !shared.shown.load(SeqCst) && shared.used.lock().unwrap().is_none_or(|at| at.elapsed() > IDLE);
        if asked.is_none() && (idle || shared.ending.load(SeqCst)) {
            shared.ending.store(true, SeqCst);
            asked = Some(Instant::now());
            let shared = shared.clone();
            // It signs itself out, which closes all that is open there.
            spawn(move || loop {
                // It may still be signing in.
                if let Some(mut host) = shared.host.lock().unwrap().take() {
                    let _ = (writeln!(host, "{}", json!({ "id": 0, "do": "leave" })), host.read(&mut [0; 64]));
                }
                sleep(Duration::from_millis(100));
            });
        }
        if asked.is_some_and(|at| child().is_none() || at.elapsed() > Duration::from_secs(12)) {
            break;
        }
    }
    Ok(())
}

/// What runs in the session of the AI.
fn host() -> Told<()> {
    super::hidden::quiet();
    let begun = Instant::now();
    // SAFETY: a plain call.
    let bar = || unsafe { FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|bar| IsWindowVisible(bar).as_bool()) };
    // A new account is greeted for a while, with the desktop ready behind it.
    while !(bar() && super::hidden::reached()) && begun.elapsed() < Duration::from_secs(120) {
        sleep(Duration::from_millis(100));
    }
    sleep(Duration::from_millis(500));
    let mut desk = Desk::new(true)?;
    let mut alone = Instant::now();
    loop {
        if let Ok(pipe) = reach(&pipe("host")) && let Ok(from) = pipe.try_clone() {
            if serve(&mut desk, BufReader::new(from), &pipe) {
                break;
            }
            alone = Instant::now();
        }
        // The one that keeps the session is gone, so nobody would ever close it.
        if alone.elapsed() > IDLE {
            break;
        }
        sleep(Duration::from_millis(200));
    }
    // SAFETY: a plain call. This is the account of the AI, which only Luma uses.
    unsafe { ExitWindowsEx(EWX_LOGOFF | EWX_FORCE, SHUTDOWN_REASON(0)) }.map_err(why)
}

#[cfg(test)]
mod tests {
    use super::{MAKE, UNMAKE, guard, script};

    #[test]
    fn the_password_is_kept_so_that_only_this_account_reads_it() {
        let kept = guard(b"a word", false).unwrap();
        assert!(!kept.windows(6).any(|part| part == b"a word"));
        assert_eq!(guard(&kept, true).unwrap(), b"a word");
        assert!(guard(b"something else", true).is_err());
    }

    #[test]
    fn a_script_tells_why_it_failed() {
        assert_eq!(script("if (1) {\n  $x = 1\n\n}\n", &[]), Ok(()));
        assert!(script("throw \"Not $env:A\"", &[("A", "today")]).unwrap_err().contains("Not today"));
    }

    #[test]
    fn what_is_made_is_taken_away_again() {
        for left in ["Luma AI account", "UserList", "fDenyTSConnections", "before.json"] {
            assert!(MAKE.contains(left) && UNMAKE.contains(left), "{left}");
        }
        assert!(UNMAKE.contains("Remove-LocalUser") && UNMAKE.contains("Win32_UserProfile"));
        assert!(!MAKE.contains("New-NetFirewallRule"));
    }
}
