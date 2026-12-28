//! A child process that speaks JSON, one object a line.

use futures::channel::{mpsc, oneshot};
use serde_json::Value;
use std::cell::Cell;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Write as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc as line};
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_OUTBOUND};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type Waiting = Arc<Mutex<HashMap<String, oneshot::Sender<Value>>>>;

/// Dropping it closes the process's stdin, which ends it.
pub struct Link {
    out: line::Sender<String>,
    waiting: Waiting,
    next: Cell<u64>,
    job: Option<Job>,
}

impl Drop for Link {
    /// Its stdin closes now. What it was saving gets a moment before the rest of it is ended.
    fn drop(&mut self) {
        self.let_go();
    }
}

/// A process whose link is gone, while it may still be there.
pub struct Leaving(Arc<Mutex<Option<Job>>>);

impl Leaving {
    /// For when another one is to take over its files. OMP keeps a chat's file until the commands of the chat have ended,
    /// and the next OMP would write on in a new one. It finds that again, but it stays when the person deletes the chat.
    pub fn hurry(self) {
        self.ends(Duration::from_millis(400));
    }

    fn ends(&self, after: Duration) {
        let job = self.0.clone();
        std::thread::spawn(move || {
            std::thread::sleep(after);
            job.lock().unwrap_or_else(|e| e.into_inner()).take();
        });
    }
}

impl Link {
    fn let_go(&mut self) -> Option<Leaving> {
        let left = Leaving(Arc::new(Mutex::new(Some(self.job.take()?))));
        left.ends(Duration::from_secs(3));
        Some(left)
    }

    /// The same as dropping it, for who may need it gone sooner.
    pub fn leave(mut self) -> Option<Leaving> {
        self.let_go()
    }

    /// Ends the process and all it started at once. What it was doing is lost.
    pub fn end(mut self) {
        self.job.take();
    }

    /// The receiver gets what is not an answer to a call, and ends when the process does.
    /// With `tied`, the process and all it started die together with the link, or with this window.
    pub fn start(mut command: Command, log: &Path, tied: bool) -> std::io::Result<(Self, mpsc::UnboundedReceiver<Value>)> {
        let (mut stdin, theirs) = input()?;
        let mut child = command.stdin(theirs).stdout(Stdio::piped()).stderr(File::create(log)?).creation_flags(CREATE_NO_WINDOW).spawn()?;
        let job = match tied.then(|| Job::around(&child)).transpose() {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                return Err(error);
            }
        };
        // Its end of the input must close here too, or nothing would notice that it is gone.
        drop(command);
        let stdout = child.stdout.take().unwrap();
        // Its own thread, so a process that stops reading cannot freeze the window.
        let (out, lines) = line::channel::<String>();
        std::thread::spawn(move || while lines.recv().is_ok_and(|text| stdin.write_all(text.as_bytes()).is_ok()) {});
        let waiting = Waiting::default();
        let (events, receiver) = mpsc::unbounded();
        std::thread::spawn({
            let waiting = waiting.clone();
            move || {
                read(BufReader::new(stdout), &waiting, &events);
                waiting.lock().unwrap().clear();
                let _ = child.wait();
            }
        });
        Ok((Self { out, waiting, next: Cell::new(1), job }, receiver))
    }

    pub fn send(&self, message: &Value) {
        let _ = self.out.send(line_of(message));
    }

    /// Sends a message under a new id. The answer is dropped, not sent, when the process ends first.
    pub fn call(&self, mut message: Value) -> (String, oneshot::Receiver<Value>) {
        let id = format!("w{}", self.next.replace(self.next.get() + 1));
        message["id"] = id.clone().into();
        let (sender, receiver) = oneshot::channel();
        self.waiting.lock().unwrap().insert(id.clone(), sender);
        if self.out.send(line_of(&message)).is_err() {
            self.waiting.lock().unwrap().remove(&id);
        }
        (id, receiver)
    }
}

/// Node's reader also ends a line at these two signs, and only a text can have them. Written out they mean the same there.
fn line_of(message: &Value) -> String {
    message.to_string().replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029") + "\n"
}

/// A pipe to a process's input: the end to write to, and the one for the process.
/// While a process waits for more on an ordinary pipe, all that it starts with the same input hangs as soon as it looks
/// at it. OMP starts Python that way. The process's end of this one can do both at once.
fn input() -> std::io::Result<(File, File)> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!(r"\\.\pipe\luma-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let ours = unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_REJECT_REMOTE_CLIENTS, 1, 1 << 16, 0, 0, std::ptr::null()) };
    if ours == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    let ours = unsafe { File::from_raw_handle(ours) };
    Ok((ours, OpenOptions::new().read(true).custom_flags(FILE_FLAG_OVERLAPPED).open(name)?))
}

fn read(mut from: impl std::io::BufRead, waiting: &Waiting, events: &mpsc::UnboundedSender<Value>) {
    let (mut bytes, mut chunks) = (vec![], Chunks::default());
    loop {
        bytes.clear();
        if from.read_until(b'\n', &mut bytes).unwrap_or(0) == 0 {
            return;
        }
        let Ok(mut message) = serde_json::from_slice::<Value>(&bytes) else { continue };
        if message["type"] == "rpc_chunk" {
            match chunks.add(&message) {
                Some(whole) => message = whole,
                None => continue,
            }
        }
        // Other messages can carry an id too, so only an answer counts as one.
        let answer = message["type"] == "response" || message.get("ok").is_some();
        let sender = message["id"].as_str().filter(|_| answer).and_then(|id| waiting.lock().unwrap().remove(id));
        match sender {
            Some(sender) => drop(sender.send(message)),
            None => {
                if events.unbounded_send(message).is_err() {
                    return;
                }
            }
        }
    }
}

/// Puts one long message back together. Its parts arrive in order, with nothing between them.
#[derive(Default)]
struct Chunks {
    id: String,
    count: u64,
    bytes: Vec<u8>,
}

impl Chunks {
    const LIMIT: usize = 64 << 20;

    fn add(&mut self, chunk: &Value) -> Option<Value> {
        let (id, index, total) = (chunk["chunkId"].as_str()?, chunk["index"].as_u64()?, chunk["count"].as_u64()?);
        if index == 0 {
            *self = Self { id: id.into(), ..Default::default() };
        }
        let data = decode(chunk["data"].as_str()?)?;
        if id != self.id || index != self.count || self.bytes.len() + data.len() > Self::LIMIT {
            *self = Self::default();
            return None;
        }
        self.count += 1;
        self.bytes.extend(data);
        if self.count < total {
            return None;
        }
        let whole = std::mem::take(self).bytes;
        (chunk["byteLength"].as_u64() == Some(whole.len() as u64)).then(|| serde_json::from_slice(&whole).ok()).flatten()
    }
}

pub fn encode(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let held = part.iter().enumerate().fold(0u32, |held, (i, b)| held | u32::from(*b) << (16 - 8 * i));
        out.extend((0..4).map(|i| if i <= part.len() { SIGNS[(held >> (18 - 6 * i)) as usize & 63] as char } else { '=' }));
    }
    out
}

/// Base64.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut held, mut bits) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for c in text.bytes().take_while(|c| *c != b'=') {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Some(out)
}

/// A Windows job object: closing it, or this program ending, ends every process in it.
pub struct Job(HANDLE);

// SAFETY: a job handle works from any thread, and only its owner closes it.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

/// Holds all that was ever tied to this program, and ends nothing.
fn everything() -> &'static Job {
    static ALL: OnceLock<Job> = OnceLock::new();
    // SAFETY: a plain call without a name or rights.
    ALL.get_or_init(|| Job(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) }))
}

/// Ends all that is tied to this program, as its own end would, for when their files have to be free before that. They have
/// a moment to end by themselves.
pub fn end_all() {
    let all = everything().0;
    if all.is_null() {
        return;
    }
    let left = || {
        let mut said = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the struct is as large as said, and the handle stays open.
        let known = unsafe { QueryInformationJobObject(all, JobObjectBasicAccountingInformation, (&raw mut said).cast(), size_of_val(&said) as u32, std::ptr::null_mut()) } != 0;
        known && said.ActiveProcesses > 0
    };
    let wait = || (0..20).any(|_| !left() || { std::thread::sleep(Duration::from_millis(100)); false });
    if !wait() {
        // SAFETY: as above.
        unsafe { TerminateJobObject(all, 0) };
        wait();
    }
}

/// Whether a process is tied to this program, or was started by one that is, also if that one is gone by now.
pub fn tied(process: u32) -> bool {
    let (all, mut inside) = (everything().0, 0);
    // SAFETY: plain calls, and the handle is given back.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        // Without a job of its own this would ask whether there is any.
        let known = !handle.is_null() && !all.is_null() && IsProcessInJob(handle, all, &mut inside) != 0;
        CloseHandle(handle);
        known && inside != 0
    }
}

impl Job {
    pub fn around(child: &Child) -> std::io::Result<Self> {
        // SAFETY: plain calls with a fresh handle, a zeroed plain-data struct of the right size, and the live child's handle.
        unsafe {
            // This one first, because Windows takes a smaller job only inside a larger one. Without it all else still works.
            if !everything().0.is_null() {
                AssignProcessToJobObject(everything().0, child.as_raw_handle().cast());
            }
            let job = Self(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ready = !job.0.is_null()
                && SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32) != 0
                && AssignProcessToJobObject(job.0, child.as_raw_handle().cast()) != 0;
            if ready { Ok(job) } else { Err(std::io::Error::last_os_error()) }
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle is ours and still open.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Instant;
    use windows_sys::Win32::Storage::FileSystem::ReadFile;
    use windows_sys::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::CreateEventW;

    #[test]
    fn base64_goes_both_ways() {
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|t| encode(t.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(&encode(&all)), Some(all));
    }

    fn run(lines: &str, ids: &[&str]) -> (Vec<Value>, Vec<Option<Value>>) {
        let waiting = Waiting::default();
        let answers: Vec<_> = ids.iter().map(|id| { let (s, r) = oneshot::channel(); waiting.lock().unwrap().insert(id.to_string(), s); r }).collect();
        let (events, mut receiver) = mpsc::unbounded();
        read(lines.as_bytes(), &waiting, &events);
        drop(events);
        waiting.lock().unwrap().clear();
        let mut seen = vec![];
        while let Ok(event) = receiver.try_recv() {
            seen.push(event);
        }
        (seen, answers.into_iter().map(|mut a| a.try_recv().ok().flatten()).collect())
    }

    /// Reads the way OMP and Node do, so that other uses of the pipe can go on.
    fn wait_for_line(from: &File) -> String {
        let (mut bytes, mut count) = ([0u8; 64], 0);
        unsafe {
            let mut how: OVERLAPPED = std::mem::zeroed();
            how.hEvent = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
            ReadFile(from.as_raw_handle(), bytes.as_mut_ptr(), bytes.len() as u32, std::ptr::null_mut(), &mut how);
            GetOverlappedResult(from.as_raw_handle(), &how, &mut count, 1);
            CloseHandle(how.hEvent);
        }
        String::from_utf8_lossy(&bytes[..count as usize]).into()
    }

    #[test]
    fn a_process_that_waits_for_input_does_not_block_what_it_starts() {
        let (mut ours, theirs) = input().unwrap();
        let (own, (done, looked)) = (theirs.try_clone().unwrap(), line::channel());
        let waits = std::thread::spawn(move || wait_for_line(&own));
        std::thread::sleep(Duration::from_millis(200));
        std::thread::spawn(move || {
            let _ = theirs.metadata();
            let _ = done.send(());
        });
        assert!(looked.recv_timeout(Duration::from_secs(5)).is_ok());
        ours.write_all(b"hello\n").unwrap();
        assert_eq!(waits.join().unwrap(), "hello\n");
    }

    #[test]
    fn one_that_makes_room_for_the_next_is_gone_sooner() {
        // It does not look at its input, so it does not end when that closes.
        let gone = |hurried: bool| {
            let mut command = Command::new("ping");
            command.args(["-n", "30", "127.0.0.1"]);
            let log = std::env::temp_dir().join(format!("luma-leaving-{}-{hurried}.log", std::process::id()));
            let (link, mut events) = Link::start(command, &log, true).unwrap();
            let (at, left) = (Instant::now(), link.leave().unwrap());
            if hurried {
                left.hurry();
            }
            while !matches!(events.try_recv(), Err(mpsc::TryRecvError::Closed)) && at.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = std::fs::remove_file(log);
            at.elapsed()
        };
        let (soon, late) = (gone(true), gone(false));
        assert!(soon >= Duration::from_millis(400) && soon < Duration::from_millis(2500), "{soon:?}");
        assert!(late >= Duration::from_secs(3) && late < Duration::from_secs(15), "{late:?}");
    }

    #[test]
    fn answers_and_events_go_their_own_ways() {
        let lines = "{\"type\":\"ready\"}\nnot json\n{\"type\":\"response\",\"id\":\"w1\",\"success\":true}\n{\"type\":\"prompt_result\",\"id\":\"w1\"}\n{\"id\":\"w2\",\"ok\":true}\n";
        let (events, answers) = run(lines, &["w1", "w2", "w3"]);
        assert_eq!(events, [json!({ "type": "ready" }), json!({ "type": "prompt_result", "id": "w1" })]);
        assert!(answers[0].is_some() && answers[1].is_some() && answers[2].is_none());
    }

    #[test]
    fn a_message_is_one_line_whatever_its_text_has() {
        let message = json!({ "prompt": "one\u{2028}two\u{2029}three\nfour \\u2028" });
        let line = line_of(&message);
        let text = line.strip_suffix('\n').unwrap();
        assert!(!text.contains(['\n', '\r', '\u{2028}', '\u{2029}']), "{text}");
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), message);
    }

    #[test]
    fn long_messages_are_joined() {
        // {"type":"ready"} in two parts.
        let part = |i: u32, data: &str| format!("{}\n", json!({ "type": "rpc_chunk", "chunkId": "a", "index": i, "count": 2, "byteLength": 16, "data": data }));
        let whole = part(0, "eyJ0eXBl") + &part(1, "IjoicmVhZHkifQ==");
        assert_eq!(run(&whole, &[]).0, [json!({ "type": "ready" })]);
        assert_eq!(run(&(part(1, "IjoicmVhZHkifQ==") + "{\"a\":1}\n"), &[]).0, [json!({ "a": 1 })]);
    }
}
