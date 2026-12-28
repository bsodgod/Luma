//! Notices that files change, that a program ends, and that a program's file is another version. Windows writes down what
//! changes in a folder by itself, so a look costs the same for ten files and for a hundred thousand.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{ERROR_IO_INCOMPLETE, FILETIME, GetLastError, HANDLE, HWND, LPARAM, STILL_ACTIVE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_ACTION_MODIFIED, GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, ReadDirectoryChangesW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible};
use windows_sys::core::BOOL;

/// Windows keeps this much about changes between two looks, which is some thousand files. When more happens, it only says
/// that something did.
const ROOM: usize = 2 << 20;
/// How many of the changed files are named.
pub const NAMED: usize = 20;
/// Git and OMP write here also when nobody changed anything.
const ASIDE: [&str; 2] = [".git", ".omp"];
/// A drive in this computer, as Windows calls it.
const FIXED: u32 = 3;
/// One that stands for a folder on another computer.
const REMOTE: u32 = 4;

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// Whether a path is on a drive in this computer. Others can hold Luma up, and may be gone at any moment.
pub fn local(path: &Path) -> bool {
    path.is_absolute() && kind(path) == Some(FIXED)
}

/// Whether the drive of a path is a folder on another computer.
pub fn mapped(path: &Path) -> bool {
    kind(path) == Some(REMOTE)
}

/// What Windows says about the drive of a path, which it knows without a look at it.
fn kind(path: &Path) -> Option<u32> {
    let Component::Prefix(drive) = path.components().next()? else { return None };
    let Prefix::Disk(letter) = drive.kind() else { return None };
    // SAFETY: the text ends with a zero.
    Some(unsafe { GetDriveTypeW(wide(Path::new(&format!("{}:\\", letter as char))).as_ptr()) })
}

/// Whether a file, seen from the folder, fits one of these patterns, such as "*.log, notes?.txt". Without any, all do. One
/// that has a "\" is about the way to the file, too.
fn fits(path: &str, patterns: &str) -> bool {
    fn one(name: &[char], pattern: &[char]) -> bool {
        match pattern {
            [] => name.is_empty(),
            ['*', rest @ ..] => (0..=name.len()).any(|skip| one(&name[skip..], rest)),
            ['?', rest @ ..] => !name.is_empty() && one(&name[1..], rest),
            [c, rest @ ..] => name.first() == Some(c) && one(&name[1..], rest),
        }
    }
    let letters = |text: &str| text.to_lowercase().chars().collect::<Vec<_>>();
    let (path, name) = (letters(path), letters(path.rsplit('\\').next().unwrap_or(path)));
    let fits = |pattern: &str| one(if pattern.contains('\\') { &path } else { &name }, &letters(&pattern.replace("**", "*")));
    let patterns = patterns.replace('/', "\\");
    let mut all = patterns.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()).peekable();
    // A space can be part of a name, or stand between two patterns.
    let apart = |p: &str| p.split(' ').all(|word| word.contains(['*', '?', '.'])) && p.split(' ').any(fits);
    all.peek().is_none() || all.any(|p| fits(p) || apart(p))
}

/// What a look at a folder found.
#[derive(Debug, PartialEq)]
pub enum Seen {
    Nothing,
    /// The first of the files that changed, seen from the folder. Empty if there were too many to keep.
    Changed(Vec<String>),
    /// There were too many, and only some files count. Whether one of those changed takes a search.
    Lost(Search),
    /// The folder cannot be watched any more.
    Gone,
}

/// Which files count.
#[derive(Clone, Debug, PartialEq)]
struct Files {
    /// Only this one.
    only: Option<String>,
    patterns: String,
}

impl Files {
    fn all(&self) -> bool {
        self.only.is_none() && self.patterns.trim().is_empty()
    }

    fn count(&self, path: &str) -> bool {
        match &self.only {
            Some(only) => path.to_lowercase() == *only,
            None => !path.split('\\').any(|part| ASIDE.contains(&part.to_lowercase().as_str())) && fits(path, &self.patterns),
        }
    }
}

/// Looks for files that changed since a moment, by their dates. One that was deleted or moved is not found that way.
#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    at: PathBuf,
    files: Files,
    since: SystemTime,
}

impl Search {
    /// The first of them, seen from the folder. In a large folder this takes a while.
    pub fn find(&self) -> Vec<String> {
        let (mut found, mut folders) = (vec![], vec![self.at.clone()]);
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let (path, Ok(about)) = (entry.path(), entry.metadata()) else { continue };
                let name = path.strip_prefix(&self.at).unwrap_or(&path).to_string_lossy().into_owned();
                if about.is_dir() {
                    if self.files.only.is_none() && !ASIDE.contains(&entry.file_name().to_string_lossy().to_lowercase().as_str()) {
                        folders.push(path);
                    }
                    continue;
                }
                // A file that was copied or unpacked keeps the date of its last change, but was made here just now.
                let new = [about.modified(), about.created()].into_iter().flatten().any(|at| at >= self.since);
                if new && self.files.count(&name) {
                    found.push(name);
                    if found.len() == NAMED {
                        return found;
                    }
                }
            }
        }
        found
    }
}

/// Searches one after the other. In a large folder one takes a while, and as long as much is written there, notes are lost
/// at every look.
#[derive(Default)]
pub struct Searches {
    runs: bool,
    next: Option<Search>,
}

impl Searches {
    /// The search to start now, if none runs. One that waits already goes back further, so it finds the same and more.
    pub fn lost(&mut self, search: Search) -> Option<Search> {
        let search = self.next.take().unwrap_or(search);
        if !self.runs {
            self.runs = true;
            return Some(search);
        }
        self.next = Some(search);
        None
    }

    /// One is through. The next, if there is one, is to start.
    pub fn found(&mut self) -> Option<Search> {
        let next = self.next.take();
        self.runs = next.is_some();
        next
    }

    /// What was lost until now does not matter any more.
    pub fn forget(&mut self) {
        self.next = None;
    }
}

/// A folder with all below it, or one file.
pub struct Folder {
    at: PathBuf,
    folder: File,
    /// Windows writes here at any time until it is told to stop, so neither of these may move.
    room: Box<[u32]>,
    asked: Box<OVERLAPPED>,
    /// When Windows was asked the last two times. Between two answers it keeps what happens, so what an answer lost can be
    /// as old as the question before.
    since: [SystemTime; 2],
    files: Files,
}

impl Folder {
    pub fn new(path: &Path, patterns: &str) -> Result<Self, String> {
        Self::with_room(path, patterns, ROOM)
    }

    fn with_room(path: &Path, patterns: &str, room: usize) -> Result<Self, String> {
        let name = path.display();
        if !local(path) {
            return Err(format!("{name} is not on a drive in this PC. Only those can be watched."));
        }
        let only = path.is_file().then(|| path.file_name().unwrap_or_default().to_string_lossy().to_lowercase());
        let at = if only.is_some() { path.parent().unwrap_or(path) } else { path };
        let folder = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY)
            // Nobody is kept from renaming or deleting it.
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
            .open(at)
            .map_err(|_| format!("{name} is not there, or Windows does not let Luma look into it."))?;
        let files = Files { only, patterns: patterns.into() };
        let mut this = Self { at: at.into(), folder, room: vec![0; room / 4].into(), asked: Box::default(), since: [SystemTime::now(); 2], files };
        if this.ask() { Ok(this) } else { Err(format!("Windows cannot watch {name}.")) }
    }

    fn handle(&self) -> HANDLE {
        self.folder.as_raw_handle()
    }

    /// Has Windows write down what changes from here on.
    fn ask(&mut self) -> bool {
        *self.asked = OVERLAPPED::default();
        self.since = [self.since[1], SystemTime::now()];
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
        // SAFETY: both places stay where they are until `drop` has made Windows let go of them.
        unsafe { ReadDirectoryChangesW(self.handle(), self.room.as_mut_ptr().cast(), size_of_val(&*self.room) as u32, i32::from(self.files.only.is_none()), what, std::ptr::null_mut(), &mut *self.asked, None) != 0 }
    }

    /// The folder that has to be there. A file may be gone for a while, such as when a program is built anew.
    pub fn needs<'a>(&self, path: &'a Path) -> &'a Path {
        path.parent().filter(|_| self.files.only.is_some()).unwrap_or(path)
    }

    /// Never waits.
    pub fn look(&mut self) -> Seen {
        let mut written = 0;
        // SAFETY: a plain call about the request that was made.
        if unsafe { GetOverlappedResult(self.handle(), &*self.asked, &mut written, 0) } == 0 {
            // SAFETY: a plain call.
            return if unsafe { GetLastError() } == ERROR_IO_INCOMPLETE { Seen::Nothing } else { Seen::Gone };
        }
        // The date of a file can be a little behind the clock.
        let (names, since) = (self.names((written as usize).div_ceil(4)), self.since[0] - Duration::from_secs(1));
        if !self.ask() {
            return Seen::Gone;
        }
        let Some(names) = names else {
            return if self.files.all() { Seen::Changed(vec![]) } else { Seen::Lost(Search { at: self.at.clone(), files: self.files.clone(), since }) };
        };
        let mut counts: Vec<String> = vec![];
        for (what, name) in names {
            if counts.len() < NAMED && !counts.contains(&name) && self.files.count(&name) && !self.only_dated(what, &name) {
                counts.push(name);
            }
        }
        if counts.is_empty() { Seen::Nothing } else { Seen::Changed(counts) }
    }

    /// What happened to which file, or nothing if it was too much for Windows.
    fn names(&self, written: usize) -> Option<Vec<(u32, String)>> {
        let room = &self.room[..written.min(self.room.len())];
        let (mut names, mut at) = (vec![], 0);
        // Each has the way to the next, what happened, how long its name is, and the name.
        while let Some([next, what, long, name @ ..]) = room.get(at..) {
            let letters: Vec<u16> = name.iter().flat_map(|two| [*two as u16, (*two >> 16) as u16]).take(*long as usize / 2).collect();
            names.push((*what, String::from_utf16_lossy(&letters)));
            if *next == 0 {
                break;
            }
            at += *next as usize / 4;
        }
        (!names.is_empty()).then_some(names)
    }

    /// Whether this is only a folder's new date. Windows sets that up to a minute after a file in it changed, which was told
    /// by then.
    fn only_dated(&self, what: u32, path: &str) -> bool {
        what == FILE_ACTION_MODIFIED && self.at.join(path).is_dir()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let mut written = 0;
        // SAFETY: after this Windows does not write any more, and only then the places are given back.
        unsafe {
            CancelIoEx(self.handle(), &*self.asked);
            GetOverlappedResult(self.handle(), &*self.asked, &mut written, 1);
        }
    }
}

/// A program that runs. Windows gives its number to another one later, so its file and its start belong to it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Program {
    pub id: u32,
    pub name: String,
    pub path: String,
    /// As Windows counts it.
    pub start: u64,
}

fn open(id: u32) -> Option<OwnedHandle> {
    // SAFETY: a plain call, and what it gives belongs to nobody else.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        (!handle.is_null()).then(|| OwnedHandle::from_raw_handle(handle))
    }
}

/// The file and the start of a program.
fn known(handle: &OwnedHandle) -> Option<(String, u64)> {
    let (mut path, mut size) = ([0u16; 1024], 1024);
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the room is as large as said, and the others are plain numbers to write to.
    let ok = unsafe { QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut size) != 0 && GetProcessTimes(handle.as_raw_handle(), &mut start, &mut end, &mut kernel, &mut user) != 0 };
    ok.then(|| (String::from_utf16_lossy(&path[..size as usize]), u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime)))
}

impl Program {
    /// When it started, in milliseconds since 1970.
    pub fn since(&self) -> u64 {
        (self.start / 10_000).saturating_sub(11_644_473_600_000)
    }
}

/// What stands over the windows in sight, by the program that has them.
fn titles() -> HashMap<u32, String> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        let (mut text, mut id) = ([0u16; 100], 0);
        // SAFETY: the text is as long as said, and `found` is the map below, which waits for this to end.
        unsafe {
            let long = if IsWindowVisible(window) == 0 { 0 } else { GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32) };
            GetWindowThreadProcessId(window, &mut id);
            if long > 0 {
                (*(found as *mut HashMap<u32, String>)).entry(id).or_insert_with(|| String::from_utf16_lossy(&text[..long as usize]));
            }
        }
        1
    }
    let mut found = HashMap::new();
    // SAFETY: it calls `each` for every window before it comes back.
    unsafe { EnumWindows(Some(each), &raw mut found as LPARAM) };
    found
}

/// All that run and that Luma may ask about, each with the title of its window. Those with a window come first, from A to
/// Z, and of the same name the newest.
pub fn programs() -> Vec<(Program, String)> {
    let (mut all, titles) = (vec![], titles());
    // SAFETY: the form says its own size, and the list belongs to nobody else.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list.is_null() || list as isize == -1 {
            return all;
        }
        let list = OwnedHandle::from_raw_handle(list);
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list.as_raw_handle(), &mut one) != 0;
        while more {
            let id = one.th32ProcessID;
            if let Some((path, start)) = open(id).filter(|_| id != std::process::id()).and_then(|h| known(&h)) {
                all.push((Program { id, name: crate::look::folder(&path), path, start }, titles.get(&id).cloned().unwrap_or_default()));
            }
            more = Process32NextW(list.as_raw_handle(), &mut one) != 0;
        }
    }
    all.sort_by_cached_key(|(p, title)| (title.is_empty(), p.name.to_lowercase(), u64::MAX - p.start));
    all
}

/// Waits for the end of a program. It only holds on to what Windows remembers of it.
pub struct Running(OwnedHandle);

impl Running {
    /// Nothing if it does not run any more, also when another one has its number now.
    pub fn new(program: &Program) -> Option<Self> {
        let handle = open(program.id)?;
        let same = known(&handle)? == (program.path.clone(), program.start);
        let this = Self(handle);
        (same && this.ended().is_none()).then_some(this)
    }

    /// The number it ended with, once it did.
    pub fn ended(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: a plain call on an open handle.
        let ok = unsafe { GetExitCodeProcess(self.0.as_raw_handle(), &mut code) } != 0;
        (ok && code != STILL_ACTIVE as u32).then_some(code)
    }
}

/// What tells one version of a program's file from another: its size, its time, and the version it says it is.
pub fn stamp(path: &Path) -> Option<String> {
    let file = path.metadata().ok().filter(|m| m.is_file())?;
    let time = file.modified().ok()?.duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis());
    Some(format!("{} {time} {}", file.len(), version(path).unwrap_or_default()))
}

/// Whether the file is another one now. A time alone says nothing where there is a version: programs that check their
/// files touch them.
pub fn newer(old: &str, new: &str) -> bool {
    let parts = |stamp: &str| {
        let mut parts = stamp.splitn(3, ' ').map(String::from);
        [parts.next(), parts.next(), parts.next()].map(Option::unwrap_or_default)
    };
    let ([size, time, version], [then_size, then_time, then_version]) = (parts(new), parts(old));
    !old.is_empty() && (size != then_size || version != then_version || version.is_empty() && time != then_time)
}

/// The version in a stamp, or "".
pub fn version_in(stamp: &str) -> &str {
    stamp.splitn(3, ' ').nth(2).unwrap_or_default()
}

fn version(path: &Path) -> Option<String> {
    let name = wide(path);
    // SAFETY: Windows says how much room it needs and gets it, and the place it names lies in that room.
    unsafe {
        let size = GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut());
        let mut room = vec![0u32; size as usize / 4 + 1];
        let (mut at, mut long): (*mut c_void, u32) = (std::ptr::null_mut(), 0);
        let root = ['\\' as u16, 0];
        let ok = size > 0 && GetFileVersionInfoW(name.as_ptr(), 0, size, room.as_mut_ptr().cast()) != 0 && VerQueryValueW(room.as_ptr().cast(), root.as_ptr(), &mut at, &mut long) != 0;
        if !ok || (long as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let v = at.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some([v.dwFileVersionMS >> 16, v.dwFileVersionMS & 0xffff, v.dwFileVersionLS >> 16, v.dwFileVersionLS & 0xffff].map(|n| n.to_string()).join("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("luma-watch-{name}-{}", std::process::id()));
            fs::create_dir_all(&at).unwrap();
            Self(at)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// All that is seen until nothing more comes, for one change can arrive in several parts. "" stands for too many.
    fn heard(folder: &mut Folder) -> Vec<String> {
        let (mut names, mut last) = (vec![], Instant::now());
        while last.elapsed() < Duration::from_millis(300) {
            match folder.look() {
                Seen::Nothing => std::thread::sleep(Duration::from_millis(20)),
                Seen::Gone => return vec!["gone".into()],
                Seen::Changed(new) => {
                    names.extend(if new.is_empty() { vec![String::new()] } else { new });
                    last = Instant::now();
                }
                Seen::Lost(search) => {
                    names.extend(search.find());
                    last = Instant::now();
                }
            }
        }
        names.sort();
        names.dedup();
        names
    }

    #[test]
    fn patterns_are_those_of_windows() {
        for (name, pattern) in [("a.log", "*.log"), ("A.LOG", "*.log"), ("a.log", "*.txt, *.log"), ("a.log", "*.txt;a.*"), ("a1.log", "a?.log"), ("any", ""), ("any", "*"), ("x", " , "), ("b.log", "*.txt *.log"), ("Report 2026.docx", "report 2026.docx"), ("Report 2026.docx", "Report *.docx, *.pdf"), (r"logs\a.log", r"logs\*.log"), (r"logs\a.log", "logs/*"), (r"logs\a.log", "*.log")] {
            assert!(fits(name, pattern), "{name} {pattern}");
        }
        for (name, pattern) in [("a.log2", "*.log"), ("a.log", "b*"), ("a.log", "a?.log"), ("", "?"), ("Report", "Report 2026.docx"), (r"old\a.log", r"logs\*.log")] {
            assert!(!fits(name, pattern), "{name} {pattern}");
        }
    }

    #[test]
    fn only_drives_of_this_computer_are_watched() {
        assert!(local(&std::env::temp_dir()));
        for path in [r"\\server\share", r"\\?\UNC\server\share", "relative", r"\rooted", r"C:relative", ""] {
            assert!(!local(Path::new(path)), "{path}");
        }
        assert!(Folder::new(Path::new(r"\\server\share"), "").is_err());
        assert!(Folder::new(&std::env::temp_dir().join("luma-is-not-there"), "").is_err());
    }

    #[test]
    fn a_change_in_a_folder_is_seen() {
        let place = Place::new("folder");
        fs::create_dir_all(place.0.join("in\\.git")).unwrap();
        let mut folder = Folder::new(&place.0, "*.log").unwrap();
        assert_eq!(folder.look(), Seen::Nothing);
        fs::write(place.0.join("a.txt"), "1").unwrap();
        fs::write(place.0.join("in\\.git\\b.log"), "1").unwrap();
        assert!(heard(&mut folder).is_empty());
        fs::write(place.0.join("in\\Größe.log"), "1").unwrap();
        assert_eq!(heard(&mut folder), ["in\\Größe.log"]);
        fs::rename(place.0.join("in\\Größe.log"), place.0.join("c.log")).unwrap();
        assert_eq!(heard(&mut folder), ["c.log", "in\\Größe.log"]);
        fs::remove_file(place.0.join("c.log")).unwrap();
        assert_eq!(heard(&mut folder), ["c.log"]);
    }

    #[test]
    fn a_folder_that_is_moved_in_is_a_change() {
        let (from, to) = (Place::new("from"), Place::new("to"));
        fs::create_dir(from.0.join("photos")).unwrap();
        fs::write(from.0.join("photos\\1.jpg"), "1").unwrap();
        let mut folder = Folder::new(&to.0, "").unwrap();
        fs::rename(from.0.join("photos"), to.0.join("photos")).unwrap();
        assert_eq!(heard(&mut folder), ["photos"]);
    }

    #[test]
    fn the_date_of_a_folder_is_no_change() {
        let place = Place::new("dated");
        fs::create_dir(place.0.join("in")).unwrap();
        let mut folder = Folder::new(&place.0, "").unwrap();
        let date = |name: &str, how: &mut OpenOptions| how.write(true).open(place.0.join(name)).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
        date("in", OpenOptions::new().custom_flags(FILE_FLAG_BACKUP_SEMANTICS));
        assert!(heard(&mut folder).is_empty());
        fs::write(place.0.join("in\\a.txt"), "1").unwrap();
        assert_eq!(heard(&mut folder), ["in\\a.txt"]);
        date("in\\a.txt", &mut OpenOptions::new());
        assert_eq!(heard(&mut folder), ["in\\a.txt"]);
    }

    #[test]
    fn a_file_is_watched_alone() {
        let place = Place::new("file");
        fs::write(place.0.join("a.txt"), "1").unwrap();
        let mut file = Folder::new(&place.0.join("a.txt"), "").unwrap();
        fs::write(place.0.join("b.txt"), "1").unwrap();
        assert!(heard(&mut file).is_empty());
        fs::write(place.0.join("a.txt"), "2").unwrap();
        assert_eq!(heard(&mut file), ["a.txt"]);
        // It is gone for a while and comes back.
        fs::remove_file(place.0.join("a.txt")).unwrap();
        assert_eq!((heard(&mut file), file.needs(&place.0.join("a.txt"))), (vec!["a.txt".into()], place.0.as_path()));
        fs::write(place.0.join("a.txt"), "3").unwrap();
        assert_eq!(heard(&mut file), ["a.txt"]);
    }

    #[test]
    fn more_than_can_be_kept_is_still_a_change() {
        let place = Place::new("many");
        let mut folder = Folder::with_room(&place.0, "", 4 << 10).unwrap();
        fill(&place, "first", 300);
        assert_eq!(heard(&mut folder)[0], "");
        fs::write(place.0.join("one.txt"), "1").unwrap();
        assert_eq!(heard(&mut folder), ["one.txt"]);
    }

    fn fill(place: &Place, name: &str, count: usize) {
        for i in 0..count {
            fs::write(place.0.join(format!("a rather long name of a file, {name} {i}.txt")), "1").unwrap();
        }
    }

    #[test]
    fn many_other_files_are_no_change_of_those_that_count() {
        let place = Place::new("others");
        fs::create_dir_all(place.0.join("in\\.git")).unwrap();
        fs::write(place.0.join("old.docx"), "1").unwrap();
        std::thread::sleep(Duration::from_millis(1200));
        let mut folder = Folder::with_room(&place.0, "*.docx", 4 << 10).unwrap();
        fill(&place, "first", 300);
        fs::write(place.0.join("in\\.git\\b.docx"), "1").unwrap();
        assert!(heard(&mut folder).is_empty());
        // One that was copied here has an old date of change.
        fs::write(place.0.join("in\\new.docx"), "1").unwrap();
        OpenOptions::new().write(true).open(place.0.join("in\\new.docx")).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
        fill(&place, "second", 300);
        assert_eq!(heard(&mut folder), ["in\\new.docx"]);
        let mut file = Folder::with_room(&place.0.join("old.docx"), "", 4 << 10).unwrap();
        fill(&place, "third", 300);
        assert!(heard(&mut file).is_empty());
        // Without that, there is room for what a build writes in a moment.
        let mut folder = Folder::new(&place.0, "").unwrap();
        fill(&place, "fourth", 1500);
        assert!(!heard(&mut folder).contains(&String::new()));
    }

    #[test]
    fn only_one_search_runs_at_a_time() {
        let search = |second| Search { at: PathBuf::new(), files: Files { only: None, patterns: "*.log".into() }, since: UNIX_EPOCH + Duration::from_secs(second) };
        let mut all = Searches::default();
        assert_eq!(all.lost(search(1)), Some(search(1)));
        assert_eq!([2, 3, 4].map(|second| all.lost(search(second))), [None, None, None]);
        assert_eq!([all.found(), all.found()], [Some(search(2)), None]);
        assert_eq!((all.lost(search(5)), all.lost(search(6))), (Some(search(5)), None));
        // The job began to write there itself.
        all.forget();
        assert_eq!((all.found(), all.lost(search(7))), (None, Some(search(7))));
    }

    #[test]
    fn a_folder_that_is_deleted_is_gone() {
        let place = Place::new("gone");
        let mut folder = Folder::new(&place.0, "").unwrap();
        fs::remove_dir_all(&place.0).unwrap();
        assert_eq!(heard(&mut folder), ["gone"]);
    }

    #[test]
    fn a_program_is_known_by_more_than_its_number() {
        let mut child = Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        let found = programs().into_iter().map(|p| p.0).find(|p| p.id == child.id()).unwrap();
        let now = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        assert!(found.name.eq_ignore_ascii_case("ping.exe") && now.abs_diff(found.since()) < 60_000);
        // One that began at another time only has the number of this one.
        assert!(Running::new(&Program { start: found.start - 1, ..found.clone() }).is_none());
        assert!(Running::new(&Program { path: "C:\\other.exe".into(), ..found.clone() }).is_none());
        let running = Running::new(&found).unwrap();
        assert_eq!(running.ended(), None);
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(running.ended(), Some(1));
        assert!(Running::new(&found).is_none());
    }

    #[test]
    fn a_new_version_is_told_from_a_new_date() {
        assert!(!newer("", "5 1 "));
        assert!(newer("5 1 ", "5 2 ") && newer("5 1 ", "6 1 ") && !newer("5 1 ", "5 1 "));
        assert!(!newer("5 1 1.0.0.0", "5 2 1.0.0.0") && newer("5 1 1.0.0.0", "5 1 1.0.0.1"));
        let place = Place::new("version");
        let file = place.0.join("a.exe");
        assert_eq!(stamp(&file), None);
        fs::write(&file, "1").unwrap();
        let old = stamp(&file).unwrap();
        fs::write(&file, "22").unwrap();
        assert!(newer(&old, &stamp(&file).unwrap()) && version_in(&old).is_empty());
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32\\notepad.exe");
        assert_eq!(version_in(&stamp(&windows).unwrap()).split('.').count(), 4);
    }

    /// What it costs to watch a large folder. Run it by name: `measure_a_large_folder --ignored --nocapture`.
    #[test]
    #[ignore = "makes 50,000 files"]
    fn measure_a_large_folder() {
        let place = Place::new("large");
        for i in 0..50_000 {
            let folder = place.0.join((i / 100).to_string());
            if i % 100 == 0 {
                fs::create_dir(&folder).unwrap();
            }
            fs::write(folder.join(format!("{i}.txt")), "").unwrap();
        }
        let from = Instant::now();
        let mut folder = Folder::new(&place.0, "*.txt").unwrap();
        let opened = from.elapsed();
        heard(&mut folder);
        let from = Instant::now();
        assert!((0..10_000).all(|_| folder.look() == Seen::Nothing));
        println!("opened in {opened:?}, a look takes {:?}", from.elapsed() / 10_000);
        assert!(opened < Duration::from_millis(100) && from.elapsed() < Duration::from_secs(1));
    }
}
