//! The pipe by which other programs of the same person on this PC reach Luma: one line of JSON there, one back.
//! There is no port, so nothing on the network can come near it, and Windows keeps other accounts of this PC out.

use crate::link;
use crate::phone::fingerprint;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT};
use windows_sys::Win32::Security::{GetTokenInformation, OWNER_SECURITY_INFORMATION, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, PIPE_NOWAIT, PIPE_REJECT_REMOTE_CLIENTS, PeekNamedPipe, SetNamedPipeHandleState};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};

/// The longest request.
pub const LONGEST: usize = 256 << 10;
/// The longest answer.
const REPLY: usize = 4 << 20;
/// Those who are heard at the same time. One more can be connected and waits.
const AT_ONCE: u32 = 8;
/// What Windows passes on in one go. Of more than there is room for it takes nothing at all.
const PIECE: usize = 16 << 10;
/// How long a request may take to arrive, and an answer to be fetched.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the window may take to answer.
const THOUGHT: Duration = Duration::from_secs(10);

/// What somebody wants.
pub struct Call {
    pub ask: Value,
    /// It comes from one of this Luma's own chats.
    pub own: bool,
    pub back: mpsc::Sender<Value>,
    pipe: Arc<File>,
}

impl Call {
    /// Whoever asked has hung up, and takes it for failed. It may be asked again, so it must not be done now.
    pub fn gone(&self) -> bool {
        // SAFETY: a plain call on an open handle, which only looks whether the other end is there.
        unsafe { PeekNamedPipe(self.pipe.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) == 0 }
    }
}

/// Why there is no answer.
#[derive(Debug, PartialEq)]
pub enum Miss {
    /// There is no Luma with this home.
    Nobody,
    Broken(String),
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The pipe of the Luma with this home. Another home has another one, however its path is written.
pub fn name(home: &Path) -> Option<String> {
    let whole = home.canonicalize().unwrap_or_else(|_| home.into());
    let sum = fingerprint(&whole.to_string_lossy().to_lowercase())?;
    Some(format!(r"\\.\pipe\luma-{}", sum.get(..16)?))
}

/// Text that Windows made and that has to be given back.
fn text_of(text: *mut u16) -> String {
    // SAFETY: Windows ends its texts with a zero, and this one is given back once.
    unsafe {
        let length = (0..).take_while(|i| *text.add(*i) != 0).count();
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        out
    }
}

fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text = std::ptr::null_mut();
    // SAFETY: the caller has a whole SID, and the text is taken over by `text_of`.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 { Err(io::Error::last_os_error()) } else { Ok(text_of(text)) }
}

/// The account this program runs under, as Windows writes it.
fn own_account() -> io::Result<String> {
    // Numbers of eight bytes, because the form at its start has to lie at such a place.
    let (mut token, mut room, mut size) = (std::ptr::null_mut(), [0u64; 32], 0);
    // SAFETY: the room is as large as said and outlives the use of the SID, which points into it.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let done = GetTokenInformation(token, TokenUser, room.as_mut_ptr().cast(), size_of_val(&room) as u32, &mut size);
        let error = io::Error::last_os_error();
        CloseHandle(token);
        if done == 0 { Err(error) } else { sid_text((*room.as_ptr().cast::<TOKEN_USER>()).User.Sid) }
    }
}

/// One end of the pipe that waits for somebody. Without a rule of its own, everybody on this PC could read from it.
fn open(name: &str, account: &str, first: bool) -> io::Result<File> {
    // Owned by the account and open to it alone, whatever a folder or a group would pass on.
    let rule = wide(&format!("O:{account}D:P(A;;GA;;;{account})"));
    let mut rights = std::ptr::null_mut();
    let flags = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
    // SAFETY: the texts end with a zero, the rights live until the pipe has them, and the handle is taken over once.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(rule.as_ptr(), SDDL_REVISION_1, &mut rights, std::ptr::null_mut()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let how = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: rights, bInheritHandle: 0 };
        let pipe = CreateNamedPipeW(wide(name).as_ptr(), flags, PIPE_REJECT_REMOTE_CLIENTS, AT_ONCE + 2, 1 << 16, 1 << 16, 0, &how);
        let error = io::Error::last_os_error();
        LocalFree(rights);
        if pipe == INVALID_HANDLE_VALUE { Err(error) } else { Ok(File::from_raw_handle(pipe)) }
    }
}

/// From here on reading and writing never wait, so that nobody can hold a thread for ever.
fn do_not_wait(pipe: &File) -> io::Result<()> {
    // SAFETY: a plain call on an open handle.
    if unsafe { SetNamedPipeHandleState(pipe.as_raw_handle(), &PIPE_NOWAIT, std::ptr::null(), std::ptr::null()) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// What has come, if anything. `File` itself takes "nothing yet" for the end.
fn next(pipe: &File, into: &mut [u8]) -> io::Result<usize> {
    let mut count = 0;
    // SAFETY: the room is as large as said.
    let done = unsafe { ReadFile(pipe.as_raw_handle(), into.as_mut_ptr(), into.len() as u32, &mut count, std::ptr::null_mut()) };
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok(count as usize) }
}

/// A line, without its end.
fn take(pipe: &File, most: usize, until: Instant) -> io::Result<Vec<u8>> {
    let (mut line, mut part) = (vec![], [0u8; PIECE]);
    loop {
        match next(pipe, &mut part) {
            Ok(n) => {
                let end = part[..n].iter().position(|b| *b == b'\n');
                line.extend(&part[..end.unwrap_or(n)]);
                if line.len() > most {
                    return Err(io::ErrorKind::FileTooLarge.into());
                }
                if end.is_some() {
                    return Ok(line);
                }
            }
            Err(error) if error.raw_os_error() == Some(ERROR_NO_DATA as i32) => {
                if Instant::now() > until {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error),
        }
    }
}

fn give(mut pipe: &File, line: &Value, until: Instant) -> io::Result<()> {
    let text = format!("{line}\n");
    let mut rest = text.as_bytes();
    while !rest.is_empty() {
        match pipe.write(&rest[..rest.len().min(PIECE)])? {
            0 if Instant::now() > until => return Err(io::ErrorKind::TimedOut.into()),
            // The other side has not read what is there yet.
            0 => std::thread::sleep(Duration::from_millis(5)),
            n => rest = &rest[n..],
        }
    }
    Ok(())
}

pub fn no(code: &str, why: impl Into<String>) -> Value {
    json!({ "ok": false, "code": code, "error": why.into() })
}

/// Opens the pipe and hears everybody who comes by it, each in a thread of its own. The window answers.
pub fn serve(name: String) -> io::Result<UnboundedReceiver<Call>> {
    let account = own_account()?;
    // Somebody who took the name before would hear what is meant for Luma.
    let mut pipe = open(&name, &account, true)?;
    let (calls, heard) = unbounded();
    let (leave, places) = mpsc::channel();
    (0..AT_ONCE).for_each(|_| _ = leave.send(()));
    std::thread::spawn(move || while places.recv().is_ok() {
        // SAFETY: a plain call on an open handle.
        let came = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) } != 0 || io::Error::last_os_error().raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32);
        // The next end is there before this one can be gone, so the name is never free for others.
        let mut next = open(&name, &account, false);
        let (calls, leave) = (calls.clone(), leave.clone());
        std::thread::spawn(move || {
            if came {
                hear(pipe, &calls);
            }
            let _ = leave.send(());
        });
        while next.is_err() {
            std::thread::sleep(Duration::from_millis(20));
            next = open(&name, &account, false);
        }
        let Ok(next) = next else { return };
        pipe = next;
    });
    Ok(heard)
}

fn hear(pipe: File, calls: &UnboundedSender<Call>) {
    let pipe = Arc::new(pipe);
    if do_not_wait(&pipe).is_err() {
        return;
    }
    let ask = match take(&pipe, LONGEST, Instant::now() + PATIENCE) {
        Ok(line) => serde_json::from_slice::<Value>(&line).ok().filter(Value::is_object).ok_or("This is not a request in JSON."),
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => Err("This is too long. Luma takes up to 256 KB."),
        Err(_) => return,
    };
    let answer = match ask {
        Ok(ask) => {
            let (back, answer) = mpsc::channel();
            let _ = calls.unbounded_send(Call { ask, own: from_a_chat(&pipe), back, pipe: pipe.clone() });
            answer.recv_timeout(THOUGHT).unwrap_or_else(|_| no("failed", "Luma is busy and did not answer."))
        }
        Err(why) => no("wrong", why),
    };
    let until = Instant::now() + PATIENCE;
    if give(&pipe, &answer, until).is_ok() {
        // The other side hangs up once it has all of it.
        let _ = take(&pipe, 0, until);
    }
}

/// A process: the one that started it, and its program.
type Processes = HashMap<u32, (u32, String)>;

fn processes() -> Processes {
    let mut all = HashMap::new();
    // SAFETY: the form says its own size, and the list is given back.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = list != INVALID_HANDLE_VALUE && Process32FirstW(list, &mut one) != 0;
        while more {
            let name = String::from_utf16_lossy(one.szExeFile.split(|c| *c == 0).next().unwrap_or_default());
            all.insert(one.th32ProcessID, (one.th32ParentProcessID, name));
            more = Process32NextW(list, &mut one) != 0;
        }
        CloseHandle(list);
    }
    all
}

/// Whether OMP is among those who started a process, below the Luma `own`. What else Luma starts, such as IDA, is no chat.
/// This finds the agents that outlive the window, which are not tied to it.
fn below_omp(all: &Processes, from: u32, own: u32) -> bool {
    let (mut at, mut omp) = (from, false);
    // A number can be given to a new process once the old one is gone, so this could go round.
    for _ in 0..64 {
        let Some((parent, name)) = all.get(&at) else { return false };
        omp |= name.eq_ignore_ascii_case("omp.exe");
        if *parent == own {
            return omp;
        }
        at = *parent;
    }
    false
}

fn from_a_chat(pipe: &File) -> bool {
    let mut client = 0;
    // SAFETY: a plain call on an open handle.
    unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut client) != 0 && (link::tied(client) || below_omp(&processes(), client, std::process::id())) }
}

/// The program of a process.
fn program(process: u32) -> Option<PathBuf> {
    let (mut path, mut size) = ([0u16; 1024], 1024);
    // SAFETY: the room is as large as said, and the handle is given back.
    let there = unsafe {
        let handle: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        let there = !handle.is_null() && QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut size) != 0;
        CloseHandle(handle);
        there
    };
    there.then(|| String::from_utf16_lossy(&path[..size as usize]).into())
}

/// Whose pipe it is. Only the account itself can make one that says so.
fn owner(pipe: &File) -> io::Result<String> {
    let (mut sid, mut rights): (PSID, _) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: the SID points into the rights, which are given back after it was read.
    unsafe {
        let error = GetSecurityInfo(pipe.as_raw_handle(), SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, &mut sid, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), &mut rights);
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        let owner = sid_text(sid);
        LocalFree(rights);
        owner
    }
}

/// Connects to a Luma, and says which process it is.
pub fn reach(name: &str, theirs: &str) -> Result<(File, u32), Miss> {
    let until = Instant::now() + PATIENCE;
    let pipe = loop {
        // Whoever has the pipe learns who calls, but cannot act in their name.
        match OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(name) {
            Ok(pipe) => break pipe,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(Miss::Nobody),
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(Miss::Broken(format!("Luma cannot be reached: {error}"))),
        }
    };
    let mut process = 0;
    // SAFETY: a plain call on an open handle.
    let known = unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut process) } != 0;
    let same = known && program(process).is_some_and(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(theirs)));
    if !same || owner(&pipe).ok() != own_account().ok() {
        return Err(Miss::Broken("Another program answers in Luma's place, so nothing was sent.".into()));
    }
    Ok((pipe, process))
}

/// Says one thing, and gives the answer.
pub fn say(pipe: &File, ask: &Value) -> Result<Value, Miss> {
    if ask.to_string().len() > LONGEST {
        return Ok(no("wrong", "This is too long. Luma takes up to 256 KB."));
    }
    let broken = |error: io::Error| Miss::Broken(format!("Luma did not answer: {error}"));
    do_not_wait(pipe).map_err(broken)?;
    give(pipe, ask, Instant::now() + PATIENCE).map_err(broken)?;
    let line = take(pipe, REPLY, Instant::now() + THOUGHT + PATIENCE).map_err(broken)?;
    serde_json::from_slice(&line).map_err(|error| broken(error.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt as _;
    use std::os::windows::process::CommandExt as _;
    use std::process::{Command, Stdio};

    fn own_name() -> String {
        std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into()
    }

    /// A pipe that says back what it hears, with a word of its own.
    fn echo(home: &Path, word: &'static str) -> String {
        let name = name(home).unwrap();
        let mut calls = serve(name.clone()).unwrap();
        std::thread::spawn(move || futures::executor::block_on(async {
            while let Some(call) = calls.next().await {
                let _ = call.back.send(json!({ "ok": true, "word": word, "said": call.ask, "own": call.own }));
            }
        }));
        name
    }

    fn homes() -> [PathBuf; 2] {
        ["a", "b"].map(|part| {
            let home = std::env::temp_dir().join(format!("luma-pipe-{}-{part}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&home).unwrap();
            home
        })
    }

    fn call(name: &str, ask: &Value) -> Result<Value, Miss> {
        reach(name, &own_name()).and_then(|(pipe, _)| say(&pipe, ask))
    }

    #[test]
    fn each_home_has_a_name_of_its_own() {
        let [a, b] = homes();
        let name_a = name(&a).unwrap();
        assert!(name_a.starts_with(r"\\.\pipe\luma-") && name_a.len() == r"\\.\pipe\luma-".len() + 16);
        // The same folder, written in other ways.
        let other = PathBuf::from(a.to_string_lossy().to_uppercase());
        assert_eq!(name(&other).unwrap(), name_a);
        assert_eq!(name(&b.join("..").join(a.file_name().unwrap())).unwrap(), name_a);
        assert_ne!(name(&b).unwrap(), name_a);
        // What `link.rs` calls its own pipes is never the same.
        assert!(!name_a["\\\\.\\pipe\\luma-".len()..].contains('-'));
        [a, b].iter().for_each(|h| std::fs::remove_dir_all(h).unwrap());
    }

    #[test]
    fn two_homes_do_not_meet() {
        let [a, b] = homes();
        let name_a = echo(&a, "a");
        assert_eq!(call(&name(&b).unwrap(), &json!({})), Err(Miss::Nobody));
        let name_b = echo(&b, "b");
        for (name, word) in [(&name_a, "a"), (&name_b, "b"), (&name_a, "a")] {
            let answer = call(name, &json!({ "do": "version" })).unwrap();
            assert!(answer["word"] == word && answer["said"]["do"] == "version" && answer["own"] == false);
        }
        // Nobody else can take the name.
        assert!(serve(name_a).is_err());
        [a, b].iter().for_each(|h| std::fs::remove_dir_all(h).unwrap());
    }

    #[test]
    fn long_and_broken_lines_are_turned_away() {
        let [a, b] = homes();
        let name = echo(&a, "a");
        // As much as there may be goes there and back in whole.
        let most = json!({ "text": "x".repeat(LONGEST - 20) });
        assert_eq!(call(&name, &most).unwrap()["said"], most);
        assert_eq!(call(&name, &json!({ "text": "x".repeat(LONGEST) })).unwrap()["code"], "wrong");
        let raw = |text: &[u8]| {
            let (pipe, _) = reach(&name, &own_name()).unwrap();
            do_not_wait(&pipe).unwrap();
            let until = Instant::now() + PATIENCE;
            let mut rest = text;
            while !rest.is_empty() && Instant::now() < until {
                match (&pipe).write(&rest[..rest.len().min(PIECE)]) {
                    Ok(n) => rest = &rest[n..],
                    Err(_) => break,
                }
            }
            take(&pipe, REPLY, until).map(|line| serde_json::from_slice::<Value>(&line).unwrap())
        };
        for text in ["no json\n", "[1]\n", "{\"a\":\n", "\u{0}\n"] {
            assert_eq!(raw(text.as_bytes()).unwrap()["code"], "wrong", "{text}");
        }
        assert_eq!(raw(&vec![b'x'; LONGEST + (32 << 10)]).unwrap()["code"], "wrong");
        // Those who say nothing do not keep others out.
        let silent: Vec<_> = (0..6).map(|_| reach(&name, &own_name()).unwrap()).collect();
        assert_eq!(call(&name, &json!({})).unwrap()["ok"], true);
        drop(silent);
        [a, b].iter().for_each(|h| std::fs::remove_dir_all(h).unwrap());
    }

    #[test]
    fn many_can_ask_at_once() {
        let [a, b] = homes();
        let name = echo(&a, "a");
        std::thread::scope(|s| {
            let all: Vec<_> = (0..24).map(|i| { let name = &name; s.spawn(move || call(name, &json!({ "i": i })).unwrap()["said"]["i"] == i) }).collect();
            assert!(all.into_iter().all(|one| one.join().unwrap()));
        });
        [a, b].iter().for_each(|h| std::fs::remove_dir_all(h).unwrap());
    }

    #[test]
    fn only_a_luma_of_the_same_person_is_told_anything() {
        let [a, b] = homes();
        let name = echo(&a, "a");
        assert!(matches!(reach(&name, "Luma.exe"), Err(Miss::Broken(_))));
        let (pipe, process) = reach(&name, &own_name()).unwrap();
        assert!(process == std::process::id() && owner(&pipe).unwrap() == own_account().unwrap());
        [a, b].iter().for_each(|h| std::fs::remove_dir_all(h).unwrap());
    }

    #[test]
    fn who_hung_up_is_not_served_any_more() {
        let [a, b] = homes();
        let name = name(&a).unwrap();
        let mut calls = serve(name.clone()).unwrap();
        let (pipe, _) = reach(&name, &own_name()).unwrap();
        do_not_wait(&pipe).unwrap();
        give(&pipe, &json!({ "do": "ask" }), Instant::now() + PATIENCE).unwrap();
        let one = futures::executor::block_on(calls.next()).unwrap();
        assert!(!one.gone());
        drop(pipe);
        assert!(one.gone());
        [a, b].iter().for_each(|h| std::fs::remove_dir_all(h).unwrap());
    }

    #[test]
    fn a_chat_is_known_also_when_its_parents_are_gone() {
        let begin = |line: &str| Command::new("cmd").raw_arg(line).stdout(Stdio::null()).creation_flags(link::CREATE_NO_WINDOW).spawn().unwrap();
        // It leaves a program behind and ends, a moment after it was tied.
        let mut child = begin("/d /c ping -n 2 127.0.0.1 & start \"\" /b ping -n 30 127.0.0.1");
        let job = link::Job::around(&child).unwrap();
        let mut free = Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).creation_flags(link::CREATE_NO_WINDOW).spawn().unwrap();
        assert!(link::tied(child.id()) && !link::tied(free.id()) && !link::tied(std::process::id()));
        child.wait().unwrap();
        let left: Vec<u32> = processes().into_iter().filter(|(_, (parent, name))| *parent == child.id() && name.eq_ignore_ascii_case("ping.exe")).map(|(id, _)| id).collect();
        assert!(left.len() == 1 && link::tied(left[0]), "{left:?}");
        drop(job);
        free.kill().unwrap();
    }

    #[test]
    fn a_chat_of_luma_is_known_by_its_parents() {
        let one = |id: u32, parent: u32, name: &str| (id, (parent, name.to_string()));
        let all: Processes = [one(10, 1, "Luma.exe"), one(20, 10, "omp.exe"), one(21, 20, "bash.exe"), one(22, 21, "node.exe"), one(30, 10, "ida.exe"), one(31, 30, "Luma.exe"), one(40, 1, "omp.exe"), one(41, 40, "Luma.exe"), one(50, 51, "x"), one(51, 50, "y")].into();
        assert!(below_omp(&all, 22, 10) && below_omp(&all, 20, 10));
        // IDA that Luma opened, an OMP of the person's own, and a ring.
        assert!(!below_omp(&all, 31, 10) && !below_omp(&all, 41, 10) && !below_omp(&all, 50, 10) && !below_omp(&all, 99, 10));
        assert!(processes().contains_key(&std::process::id()));
    }
}
