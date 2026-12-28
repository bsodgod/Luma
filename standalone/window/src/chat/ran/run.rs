//! The process of "Try it": the person's command, run at Windows' command prompt as if they typed it there.

use super::told::shown;
use crate::link::{CREATE_NO_WINDOW, Job};
use futures::channel::oneshot;
use std::io::{PipeReader, Read as _};
use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// How many bytes are kept of the end of what it writes.
const KEPT: usize = 64 * 1024;
/// How long the last words may take that are still on their way when it has ended.
const REST: Duration = Duration::from_millis(300);

type Tail = Arc<Mutex<Vec<u8>>>;

/// The last try in a folder.
pub struct Try {
    pub number: u64,
    pub folder: String,
    pub command: String,
    pub began: Instant,
    /// When, in milliseconds since 1970.
    pub at: u64,
    /// Its exit code and how long it took, in milliseconds.
    pub ended: Option<(Option<i64>, u64)>,
    pub stopped: bool,
    /// Something else worked in the folder since it began, so it says nothing about the files as they are.
    pub stale: bool,
    pub tail: Tail,
    /// Ends all that it started. It is kept after the end, for a program may go on by itself until the next try.
    pub job: Option<Job>,
}

impl Try {
    pub fn runs(&self) -> bool {
        self.ended.is_none()
    }

    /// Whether it says something about the files as they are.
    pub fn counts(&self) -> bool {
        !self.runs() && !self.stopped && !self.stale
    }

    /// The last lines that it wrote.
    pub fn lines(&self) -> String {
        shown(&String::from_utf8_lossy(&self.tail.lock().unwrap_or_else(|e| e.into_inner())))
    }
}

/// The folder as the command prompt takes it. In one without a drive letter it would work in the folder of Windows, and
/// say that all went well.
pub fn at(folder: &str) -> Result<String, String> {
    let path = folder.strip_prefix(r"\\?\").unwrap_or(folder).replace('/', "\\");
    match path.as_bytes() {
        [drive, b':'] if drive.is_ascii_alphabetic() => Ok(path + "\\"),
        [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic() => Ok(path),
        _ => Err("This folder is on another computer, and the command prompt cannot work there. Give it a drive letter in Windows and open it by that.".into()),
    }
}

pub fn begin(folder: &str, command: &str) -> Result<(Child, Job, PipeReader), String> {
    let folder = at(folder)?;
    let not = |e: std::io::Error| format!("The command could not be started. {e}");
    let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let (reader, writer) = std::io::pipe().map_err(not)?;
    let mut prompt = Command::new(windows.join(r"System32\cmd.exe"));
    prompt.raw_arg(format!("/d /s /c \"{command}\"")).current_dir(folder).creation_flags(CREATE_NO_WINDOW);
    let mut child = prompt.stdin(Stdio::null()).stdout(writer.try_clone().map_err(not)?).stderr(writer).spawn().map_err(not)?;
    // It holds the pipe too, which would never close.
    drop(prompt);
    match Job::around(&child) {
        Ok(job) => Ok((child, job, reader)),
        Err(e) => {
            // What cannot be stopped does not run.
            let _ = child.kill();
            Err(not(e))
        }
    }
}

/// Reads what it writes and waits for its end, which is that of the prompt. A program that it started may still have the
/// pipe then.
pub fn follow(mut child: Child, mut pipe: PipeReader) -> (Tail, oneshot::Receiver<Option<i64>>) {
    let (tail, (over, end)) = (Tail::default(), oneshot::channel());
    let (all, read) = mpsc::channel::<()>();
    let to = tail.clone();
    std::thread::spawn(move || {
        let mut part = [0; 4096];
        while let Ok(n @ 1..) = pipe.read(&mut part) {
            let mut tail = to.lock().unwrap_or_else(|e| e.into_inner());
            tail.extend_from_slice(&part[..n]);
            let more = tail.len().saturating_sub(KEPT);
            tail.drain(..more);
        }
        drop(all);
    });
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|status| status.code()).map(i64::from);
        let _ = read.recv_timeout(REST);
        let _ = over.send(code);
    });
    (tail, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here() -> String {
        std::env::temp_dir().to_string_lossy().trim_end_matches('\\').into()
    }

    #[test]
    fn it_only_works_in_a_folder_with_a_drive_letter() {
        assert_eq!(at(r"C:\a"), Ok(r"C:\a".into()));
        assert_eq!(at(r"\\?\C:\a"), Ok(r"C:\a".into()));
        assert_eq!((at("D:/a/b"), at("D:")), (Ok(r"D:\a\b".into()), Ok(r"D:\".into())));
        for other in [r"\\server\a", r"\\?\UNC\server\a", r"\\wsl$\a", r"a\b", "", r"\a", "1:\\a", "C:a"] {
            assert!(at(other).is_err(), "{other}");
        }
    }

    #[test]
    fn what_it_wrote_and_how_it_ended() {
        let (child, _job, pipe) = begin(&here(), "echo out& echo err 1>&2& echo \"%CD%\"& exit /b 3").unwrap();
        let (tail, end) = follow(child, pipe);
        assert_eq!(futures::executor::block_on(end), Ok(Some(3)));
        let said = String::from_utf8_lossy(&tail.lock().unwrap()).replace("\r\n", "\n");
        assert_eq!(said.to_lowercase(), format!("out\nerr \n\"{}\"\n", here()).to_lowercase());
    }

    #[test]
    fn a_program_that_goes_on_ends_with_the_job() {
        let (child, job, mut pipe) = begin(&here(), "start /b ping -n 30 127.0.0.1").unwrap();
        let again = pipe.try_clone().unwrap();
        let began = Instant::now();
        assert_eq!(futures::executor::block_on(follow(child, again).1), Ok(Some(0)));
        assert!(began.elapsed() < Duration::from_secs(20));
        drop(job);
        // Only now nobody has the pipe any more.
        std::io::copy(&mut pipe, &mut std::io::sink()).unwrap();
        assert!(began.elapsed() < Duration::from_secs(20));
    }
}
