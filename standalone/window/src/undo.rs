//! Copies of a folder from before and after an answer: to see what changed, and to put it back.
//! Git keeps them, in a folder of Luma's own. In the opened folder it only looks for names. Luma reads and writes the
//! files itself, so no setting in that folder, or in a repository inside it, can make Git start a program.

use crate::link::CREATE_NO_WINDOW;
use crate::squad::MARK;
use crate::{apart, hub, keep};
use futures::channel::oneshot;
use futures::executor::block_on;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, BufRead as _, BufReader, BufWriter, Read as _, Write as _};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::os::windows::process::CommandExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ, GetDiskFreeSpaceExW};

/// After this Git is ended. Messages wait much shorter; what is ready by then makes the next copy fast.
const MOST: Duration = Duration::from_secs(120);
const MB: u64 = 1 << 20;
/// Folders with more than this get no copies, and files above `LARGE` are left out of them.
const FILES: usize = 20_000;
const BYTES: u64 = 300 * MB;
const LARGE: u64 = 20 * MB;
/// How long copies are kept, how much one folder may add to its first copy, and how much all of them may take.
pub const DAYS: u64 = 14;
const ADDED: u64 = 600 * MB;
const TOTAL: u64 = 2048 * MB;
/// Copies are only made while the disk has this much left. Work that has a first copy gets the last one, and Undo its own,
/// also on a fuller disk: it may well be that work which filled it.
const SPARE: u64 = 3072 * MB;
const LEAST: u64 = 1024 * MB;
/// A folder that was too big is gone through again after this long.
const AGAIN: Duration = Duration::from_secs(3600);
/// Whoever comes while a folder is gone through for longer than this does not wait for it.
const LONG: Duration = Duration::from_secs(10);
/// How long one copy waits in all for files that are being written.
const PATIENCE: Duration = Duration::from_secs(4);
/// The most of one file's change that is shown.
const SHOWN: u64 = MB;
/// Files that only seem to be on this disk; reading one would download it.
const AWAY: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
/// What Git calls an empty file.
const EMPTY: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";
pub const FAR: &str = "This folder is on another computer, so changes to files are not listed here and cannot be undone.";
pub const FULL: &str = "The disk is almost full, so Luma keeps no copies now. Changes to files are not listed here and cannot be undone.";
pub const BIG: &str = "This folder is too big for Luma to keep copies of, so changes to files are not listed here and cannot be undone.";
const STILL: &str = "Luma is still looking through this folder, so changes to files are not listed here and cannot be undone.";

/// What is known of a folder that takes long: since when it is gone through, or when it was too big.
#[derive(Clone, Copy)]
enum Walk {
    Going(SystemTime),
    Big(SystemTime),
}

/// Only until Luma ends. A folder goes by its path in small letters.
static WALKS: Mutex<BTreeMap<String, Walk>> = Mutex::new(BTreeMap::new());

/// Where a folder's list of answers lies once it made no sense.
const BROKEN: &str = "answers.broken.json";

/// Size and times of a file. As long as they stay, its content does. All zero, they say nothing.
type Stamp = [u64; 3];

/// What a folder held at one moment.
#[derive(Default, Serialize, Deserialize)]
pub struct Copy {
    held: Held,
    at: u64,
    files: BTreeMap<String, (Stamp, String)>,
    /// There, but not in the copy. A name that ends in a slash is a folder.
    skipped: BTreeMap<String, Stamp>,
    /// How many bytes were new.
    added: u64,
    /// It has only some of the files, because the folder became too big for all.
    pub part: bool,
}

/// The name of a copy that is in use, so that it is not cleaned up.
#[derive(Default, Serialize, Deserialize)]
#[serde(from = "String")]
struct Held(String);

static HELD: Mutex<Vec<String>> = Mutex::new(vec![]);

impl Held {
    fn new(name: String) -> Self {
        HELD.lock().unwrap().push(name.clone());
        Self(name)
    }
}

impl From<String> for Held {
    fn from(name: String) -> Self {
        Self::new(name)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap();
        if let Some(i) = held.iter().position(|n| *n == self.0) {
            held.swap_remove(i);
        }
    }
}

/// The last copy, so that files that stayed the same are not read again.
#[derive(Default, Serialize, Deserialize)]
struct Seen {
    name: String,
    /// When it began.
    #[serde(default)]
    at: u64,
    files: BTreeMap<String, (Stamp, String)>,
}

/// What a copy that is put by has at its head.
#[derive(Default, Deserialize)]
struct Head {
    held: String,
    at: u64,
}

/// One file that changed. No `old` means it is new, no `new` that it is gone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    pub old: String,
    pub new: String,
    /// Lines added and taken away; none if it is not a text.
    pub lines: Option<(u64, u64)>,
    /// It looks new, but it is older than the answer: it came from a place without a copy, so this may be the only one.
    #[serde(default)]
    pub moved: bool,
    /// When it was found, in milliseconds.
    #[serde(default)]
    pub at: u64,
}

/// What an answer changed, and which of it was put back since.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub chat: String,
    /// OMP's name for the message it answers. Without one it is forgotten when the window closes.
    pub entry: String,
    at: u64,
    added: u64,
    copies: Vec<String>,
    pub files: Vec<Change>,
    /// What putting back did, so that it can be undone too.
    pub back: Vec<Change>,
    /// Files put back that the model has not been told of.
    pub news: Vec<String>,
}

impl Answer {
    /// A swarm did it, not an answer in a chat.
    fn swarm(&self) -> bool {
        self.chat.starts_with(MARK)
    }

    /// Until when its copies are kept, in seconds since 1970.
    pub fn until(&self) -> u64 {
        self.at + DAYS * 86_400
    }

    /// What can be put back: the answer's changes, or with `again` what putting them back did.
    pub fn open(&self, again: bool) -> Vec<Change> {
        if again { self.back.clone() } else { self.left().cloned().collect() }
    }

    /// Its changes that were not put back.
    pub fn left(&self) -> impl Iterator<Item = &Change> {
        let back: HashSet<&str> = self.back.iter().map(|b| b.path.as_str()).collect();
        self.files.iter().filter(move |c| !back.contains(c.path.as_str()))
    }

    fn put_back(&mut self, again: bool, done: Vec<Change>) {
        for change in done {
            let waiting = self.news.iter().position(|p| *p == change.path);
            match waiting {
                // Undone twice before the model heard of it, so there is nothing to tell.
                Some(i) if again => drop(self.news.remove(i)),
                Some(_) => {}
                None => self.news.push(change.path.clone()),
            }
            self.back.retain(|b| b.path != change.path);
            if !again {
                self.back.push(change);
            }
        }
    }
}

/// How a file is now, next to how the change left it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Now {
    Same,
    /// Somebody changed it again.
    Changed,
    /// It is already as it was before.
    Back,
    /// There is no copy of what it is now, so it must stay.
    Uncovered,
}

/// How a change from a separate copy fits into the folder, which may have gone on meanwhile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// Nobody touched the file since the copy was made.
    Same,
    /// The folder has it already.
    There,
    /// The file was changed in other places too, and both go together.
    Joins,
    /// Both changed the same lines, or it is no text.
    Clash,
    /// There is no copy of what it is now, so it must stay.
    Uncovered,
}

/// What a file holds, or nothing if there is none.
type Bytes = Option<Vec<u8>>;

/// Runs a job on a folder after those asked for earlier. The job may block, so this is for the background.
fn queued<T, F: FnOnce() -> T>(folder: &str, job: F) -> impl Future<Output = T> + use<T, F> {
    static LAST: Mutex<BTreeMap<String, oneshot::Receiver<()>>> = Mutex::new(BTreeMap::new());
    static TURNS: Mutex<BTreeMap<String, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    let own = folder.to_string();
    let (done, wait) = oneshot::channel();
    let before = LAST.lock().unwrap().insert(low(folder), wait);
    async move {
        if let Some(before) = before {
            let _ = before.await;
        }
        // The same folder may have two names, but its copies are in one place.
        let real = Path::new(&own).canonicalize().map_or(own, |p| p.to_string_lossy().to_lowercase());
        let turn = TURNS.lock().unwrap().entry(real).or_default().clone();
        let _turn = turn.lock().unwrap();
        let out = job();
        drop(done);
        out
    }
}

/// The same with the copies of the folder at hand.
pub fn with<T, F: FnOnce(&Shelf) -> Result<T, String>>(folder: &str, job: F) -> impl Future<Output = Result<T, String>> + use<T, F> {
    let own = folder.to_string();
    queued(folder, move || job(&Shelf::open(&hub::home(), &own)?))
}

/// The path of a folder in small letters, without a stroke at its end.
fn low(folder: &str) -> String {
    plain(Path::new(folder)).trim_end_matches('\\').to_lowercase()
}

/// Why a folder is not gone through now, if so. `ignores` is when its .gitignore was written, which may leave out more now.
fn spared(walk: Walk, now: SystemTime, ignores: impl FnOnce() -> Option<SystemTime>) -> Option<&'static str> {
    let past = |at: SystemTime| now.duration_since(at).unwrap_or_default();
    match walk {
        Walk::Going(at) => (LONG..AGAIN).contains(&past(at)).then_some(STILL),
        Walk::Big(at) => (past(at) < AGAIN && ignores().is_none_or(|written| written <= at)).then_some(BIG),
    }
}

/// Why this folder is not gone through now, from what is known of it.
fn known(folder: &str) -> Option<&'static str> {
    let walk = *WALKS.lock().unwrap().get(&low(folder))?;
    spared(walk, SystemTime::now(), || fs::metadata(Path::new(folder).join(".gitignore")).ok()?.modified().ok())
}

/// Goes through a folder, unless that has no sense now. That it was too big is remembered.
fn gone_through<T>(folder: &str, walk: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if let Some(why) = known(folder) {
        return Err(why.into());
    }
    WALKS.lock().unwrap().insert(low(folder), Walk::Going(SystemTime::now()));
    let found = walk();
    let mut all = WALKS.lock().unwrap();
    if found.as_ref().is_err_and(|why| why == BIG) {
        all.insert(low(folder), Walk::Big(SystemTime::now()));
    } else {
        all.remove(&low(folder));
    }
    found
}

/// Copies a folder before a message. To find out that one is too big can take minutes, and is not done for each message.
pub fn before(folder: &str) -> impl Future<Output = Result<Copy, String>> + use<> {
    let (why, own) = (known(folder), folder.to_string());
    let copy = why.is_none().then(|| with(folder, move |shelf| gone_through(&own, || shelf.take())));
    async move {
        match copy {
            Some(copy) => copy.await,
            None => Err(why.unwrap_or_default().into()),
        }
    }
}

/// Whether two folders are the same, or one lies in the other.
pub fn overlap(a: &str, b: &str) -> bool {
    let plain = |p: &str| p.replace('/', "\\").trim_end_matches('\\').to_lowercase() + "\\";
    let (a, b) = (plain(a), plain(b));
    a.starts_with(&b) || b.starts_with(&a)
}

/// Git, but only from a folder with a full path that is not in the opened one.
fn git(folder: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let usual = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Git\\cmd"));
    find_git(std::env::split_paths(&path).chain(usual), folder)
}

fn find_git(places: impl Iterator<Item = PathBuf>, folder: &Path) -> Option<PathBuf> {
    let outside = |file: &PathBuf| file.canonicalize().is_ok_and(|real| !within(&real, folder));
    places.filter(|dir| dir.is_absolute()).map(|dir| dir.join("git.exe")).find(|file| file.is_file() && outside(file))
}

/// Whether a file lies in a folder. Both are full paths as Windows gives them.
fn within(file: &Path, folder: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    plain(file).starts_with(&(plain(folder) + "\\"))
}

fn now() -> u64 {
    tick() / 1000
}

fn tick() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A date the way Windows keeps it: tenths of microseconds since 1601.
fn filetime(seconds: u64) -> u64 {
    (seconds + 11_644_473_600) * 10_000_000
}

fn stamp(meta: &Metadata) -> Stamp {
    [meta.len(), meta.last_write_time(), meta.creation_time()]
}

/// How many bytes the disk of a folder has left.
pub fn spare(folder: &Path) -> Option<u64> {
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut left = 0;
    // SAFETY: the path ends with a zero, `left` outlives the call, and the other results are not asked for.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut left, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(left)
}

/// How many bytes a folder takes, without what links in it lead to.
pub fn weight(folder: &Path) -> u64 {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.metadata().map_or(0, |m| if m.is_dir() { weight(&e.path()) } else { m.len() })).sum()
}

/// Nothing if the file is there but cannot be read now. That is not the same as an empty one, which may be written over.
fn read<T: Default + for<'a> Deserialize<'a>>(file: &Path) -> Option<T> {
    for wait in [0, 100, 300] {
        // A virus scanner may hold it for a moment.
        std::thread::sleep(Duration::from_millis(wait));
        match fs::read(file) {
            Ok(text) => return Some(serde_json::from_slice(&text).unwrap_or_default()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(T::default()),
            Err(_) => {}
        }
    }
    None
}

/// Opens a file to read, so that nobody can write into it as long as it is open. It fails while somebody does.
fn alone(file: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE).open(file)
}

/// Reads a file whole. One that is being written right now would be half a file, so this waits a moment, as long as
/// there is `patience`, and gives up on one that does not keep still or that a program keeps to itself.
fn whole(file: &Path, patience: &mut Duration) -> Option<(Vec<u8>, Stamp)> {
    let mut wait = |ms| {
        let time = Duration::from_millis(ms).min(*patience);
        *patience -= time;
        if !time.is_zero() {
            std::thread::sleep(time);
        }
    };
    for ms in [0, 50, 200] {
        wait(ms);
        let Ok(open) = File::open(file) else { continue };
        let before = stamp(&open.metadata().ok()?);
        let mut bytes = vec![];
        if before[0] > LARGE || (&open).take(LARGE + 1).read_to_end(&mut bytes).is_err() {
            return None;
        }
        if bytes.len() as u64 != before[0] || stamp(&open.metadata().ok()?) != before {
            continue;
        }
        drop(open);
        if alone(file).is_ok() {
            return Some((bytes, before));
        }
        // A program has it open to write. It may not be done, and Windows may only note the date when it is.
        wait(60);
        if fs::read(file).is_ok_and(|again| again == bytes) {
            return Some((bytes, [0; 3]));
        }
    }
    None
}

/// A Git at work. It is ended when it takes too long, or when nobody wants its answer any more.
struct Run {
    child: Arc<Mutex<Child>>,
    _over: Sender<()>,
}

impl Run {
    fn start(mut command: Command, until: Instant) -> io::Result<(Self, ChildStdin, BufReader<ChildStdout>)> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).creation_flags(CREATE_NO_WINDOW).spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(io::Error::other("no pipes")) };
        let (_over, over) = channel::<()>();
        let child = Arc::new(Mutex::new(child));
        std::thread::spawn({
            let child = child.clone();
            move || if over.recv_timeout(until.saturating_duration_since(Instant::now())) == Err(RecvTimeoutError::Timeout) { let _ = child.lock().unwrap().kill(); }
        });
        Ok((Self { child, _over }, input, BufReader::new(output)))
    }

    /// Waits for its end, and says whether it went well.
    fn end(self) -> bool {
        loop {
            let status = self.child.lock().unwrap().try_wait();
            match status {
                Ok(None) => std::thread::sleep(Duration::from_millis(3)),
                status => return status.is_ok_and(|s| s.is_some_and(|s| s.success())),
            }
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

/// Reads files out of the copies, one after the other.
struct Reader {
    _run: Run,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Reader {
    fn get(&mut self, blob: &str) -> Result<Bytes, String> {
        if blob.is_empty() { Ok(None) } else { content(blob, &mut self.to, &mut self.from).map(Some).ok_or("its copy is gone".into()) }
    }
}

/// Where the copies of one folder are.
pub struct Shelf {
    git: PathBuf,
    dir: PathBuf,
    folder: PathBuf,
    /// Luma's own files, which are never copied.
    home: PathBuf,
}

impl Shelf {
    /// The error says why there are no copies of this folder. It is empty when that is not worth a word.
    pub fn open(home: &Path, folder: &str) -> Result<Self, String> {
        if folder.starts_with(r"\\") && !folder.starts_with(r"\\?\") {
            return Err(FAR.into());
        }
        let folder = Path::new(folder).canonicalize().map_err(|_| String::new())?;
        if folder.to_string_lossy().to_uppercase().starts_with(r"\\?\UNC\") {
            return Err(FAR.into());
        }
        let git = git(&folder).ok_or_else(String::new)?;
        fs::create_dir_all(home).map_err(|e| e.to_string())?;
        let home = home.canonicalize().map_err(|e| e.to_string())?;
        let dir = home.join("undo").join(name(&folder));
        let put = |file: &str, text: &str| hub::put(&dir.join(file), text.as_bytes());
        // Git takes a folder with these for a repository. Making it by hand leaves out templates and hooks.
        // The files are never checked out, so names that Windows keeps for itself, like `nul`, do no harm.
        let config = "[core]\n\tprotectNTFS = false\n\trepositoryformatversion = 0\n\tbare = true\n\tlongpaths = true\n\tquotePath = false\n\tfsmonitor = false\n\thooksPath = NUL\n\tcompression = 1\n[pack]\n\tcompression = 1\n[gc]\n\tauto = 0\n";
        put("HEAD", "ref: refs/heads/none\n").and(put("config", config)).and(put("folder.txt", &folder.to_string_lossy())).and(fs::create_dir_all(dir.join("objects"))).and(fs::create_dir_all(dir.join("refs"))).map_err(|e| format!("Luma cannot write to {}: {e}", dir.display()))?;
        Ok(Self { git, dir, folder, home })
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.git);
        for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().to_uppercase().starts_with("GIT_")) {
            command.env_remove(name);
        }
        command.env("GIT_DIR", plain(&self.dir)).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", "NUL").env("GIT_ATTR_NOSYSTEM", "1").env("GIT_LITERAL_PATHSPECS", "1").env("GIT_TERMINAL_PROMPT", "0");
        // Never in the opened folder, where Windows would look for programs first.
        command.args(args).current_dir(plain(&self.dir)).stderr(File::create(self.dir.join("git.log")).map_or_else(|_| Stdio::null(), Stdio::from));
        command
    }

    /// What Git says, up to a limit.
    fn ask(&self, args: &[&str], input: &str, most: u64) -> Result<Vec<u8>, String> {
        let (run, mut to, from) = Run::start(self.command(args), Instant::now() + MOST).map_err(|e| self.why(e))?;
        to.write_all(input.as_bytes()).map_err(|e| self.why(e))?;
        drop(to);
        let mut out = vec![];
        from.take(most).read_to_end(&mut out).map_err(|e| self.why(e))?;
        if (out.len() as u64) < most && !run.end() {
            return Err(self.why("it failed"));
        }
        Ok(out)
    }

    fn why(&self, error: impl ToString) -> String {
        let said = fs::read(self.dir.join("git.log")).unwrap_or_default();
        let said = String::from_utf8_lossy(&said).lines().find(|l| !l.trim().is_empty()).map_or_else(|| error.to_string(), str::to_string);
        format!("Git could not work with the copies of this folder: {said}")
    }

    /// Where a file of the folder is, if its name stays inside.
    fn place(&self, path: &str) -> Option<PathBuf> {
        let inside = Path::new(path).components().all(|c| matches!(c, Component::Normal(_))) && !path.is_empty();
        inside.then(|| self.folder.join(path.replace('/', "\\")))
    }

    /// Whether one of the folders on the way to a file leads elsewhere.
    fn linked(&self, path: &str, known: &mut HashMap<String, bool>) -> bool {
        let Some((above, _)) = path.rsplit_once('/') else { return false };
        if let Some(linked) = known.get(above) {
            return *linked;
        }
        let here = self.place(above).is_none_or(|p| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()));
        let linked = here || self.linked(above, known);
        known.insert(above.into(), linked);
        linked
    }

    fn list(&self, until: Instant) -> Result<Vec<String>, String> {
        match self.names(FILES, until) {
            Ok((all, false)) => Ok(all),
            // Git gives the first name only when it has seen all of the folder, so one that it does not get through is too big.
            Err(why) if Instant::now() < until => Err(why),
            _ => Err(BIG.into()),
        }
    }

    /// The names of its files without those that a .gitignore leaves out: at most so many, and whether there are more.
    pub fn names(&self, most: usize, until: Instant) -> Result<(Vec<String>, bool), String> {
        let mut command = self.command(&["ls-files", "-z", "--others", "--full-name", "--exclude-per-directory=.gitignore", "--", ":/"]);
        // `:/` is the whole folder, also when the copies lie in it.
        command.env("GIT_WORK_TREE", plain(&self.folder)).env_remove("GIT_LITERAL_PATHSPECS");
        let (run, input, mut from) = Run::start(command, until).map_err(|e| self.why(e))?;
        drop(input);
        let (mut all, mut one) = (vec![], vec![]);
        while from.read_until(0, &mut one).map_err(|e| self.why(e))? > 0 {
            one.pop_if(|b| *b == 0);
            all.push(String::from_utf8_lossy(&one).into_owned());
            one.clear();
            if all.len() > most {
                all.pop();
                return Ok((all, true));
            }
        }
        if run.end() { Ok((all, false)) } else { Err(self.why("it took too long")) }
    }

    /// Copies the folder as it is now.
    pub fn take(&self) -> Result<Copy, String> {
        self.copy(None, SPARE)
    }

    /// Copies the folder after some work. If that made it too big, what the first copy has is still looked at.
    pub fn after(&self, before: &Copy) -> Result<Copy, String> {
        self.at_least(|| before.files.keys().cloned().collect())
    }

    /// Copies the folder, or if it is too big by now, only the files of these changes.
    pub fn around(&self, changes: &[Change]) -> Result<Copy, String> {
        self.at_least(|| changes.iter().map(|c| c.path.clone()).collect())
    }

    fn at_least(&self, these: impl FnOnce() -> Vec<String>) -> Result<Copy, String> {
        self.copy(None, LEAST).or_else(|why| if why == BIG { self.copy(Some(these()), LEAST) } else { Err(why) })
    }

    /// Whether the folder can be copied, without doing it. Says which folders in it would be left out because they have
    /// their own Git, or why it cannot be.
    pub fn fits(&self) -> Result<Vec<String>, String> {
        self.room(SPARE)?;
        let (apart, files): (Vec<_>, Vec<_>) = self.list(Instant::now() + MOST)?.into_iter().partition(|p| p.ends_with('/'));
        let sizes = files.iter().filter_map(|p| fs::symlink_metadata(self.place(p)?).ok()).filter(|m| m.len() <= LARGE && m.file_attributes() & AWAY == 0).map(|m| m.len());
        if sizes.sum::<u64>() > BYTES { Err(BIG.into()) } else { Ok(apart.iter().map(|p| p.trim_end_matches('/').into()).collect()) }
    }

    fn room(&self, least: u64) -> Result<(), String> {
        if spare(&self.dir).is_some_and(|left| left < least) {
            return Err(FULL.into());
        }
        Ok(())
    }

    fn copy(&self, only: Option<Vec<String>>, least: u64) -> Result<Copy, String> {
        let until = Instant::now() + MOST;
        self.room(least)?;
        let last = self.dir.join("seen.json");
        let seen: Seen = read(&last).ok_or_else(|| self.why("a list of theirs cannot be read now"))?;
        // One written in the same moment as the last copy may have changed after it and have the same date still.
        let sure = filetime(seen.at.saturating_sub(2));
        let mut copy = Copy { at: now(), part: only.is_some(), ..Default::default() };
        let (mut size, mut fresh, mut links) = (0, vec![], HashMap::new());
        for path in only.clone().map_or_else(|| self.list(until), Ok)? {
            let Some(file) = self.place(&path).filter(|_| !path.ends_with('/')) else {
                copy.skipped.insert(path, [0; 3]);
                continue;
            };
            if within(&file, &self.home) {
                continue;
            }
            let meta = match fs::symlink_metadata(&file) {
                Ok(meta) if meta.is_file() && meta.len() <= LARGE && meta.file_attributes() & AWAY == 0 && !self.linked(&path, &mut links) => meta,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                other => {
                    copy.skipped.insert(path, other.ok().filter(|m| m.is_file()).map_or([0; 3], |m| stamp(&m)));
                    continue;
                }
            };
            size += meta.len();
            if size > BYTES {
                return Err(BIG.into());
            }
            match seen.files.get(&path).filter(|(old, _)| *old == stamp(&meta) && old[1] < sure) {
                Some(known) => drop(copy.files.insert(path, known.clone())),
                None => fresh.push((path, file)),
            }
        }
        if fresh.is_empty() && self.has(&seen.name) && copy.files == seen.files {
            copy.held = Held::new(seen.name);
            return Ok(copy);
        }
        copy.held = Held::new(uuid::Uuid::new_v4().simple().to_string());
        if let Err(why) = self.store(&mut copy, &seen, fresh, until) {
            // What the last copy had may be lost. Without it, everything is read anew.
            return if seen.name.is_empty() || fs::remove_file(&last).is_err() { Err(why) } else { self.copy(only, least) };
        }
        if copy.part {
            return Ok(copy);
        }
        let seen = Seen { name: copy.held.0.clone(), at: copy.at, files: copy.files };
        serde_json::to_vec(&seen).map_err(io::Error::other).and_then(|text| keep::write(&last, &text)).map_err(|e| self.why(e))?;
        copy.files = seen.files;
        Ok(copy)
    }

    /// Whether a copy by this name is still there.
    fn has(&self, name: &str) -> bool {
        !name.is_empty() && self.dir.join("refs/luma").join(name).exists()
    }

    /// Hands Git the new files and the list of all.
    fn store(&self, copy: &mut Copy, seen: &Seen, fresh: Vec<(String, PathBuf)>, until: Instant) -> Result<(), String> {
        let (run, to, _from) = Run::start(self.command(&["fast-import", "--quiet", "--done", "--export-marks=marks"]), until).map_err(|e| self.why(e))?;
        let mut to = BufWriter::new(to);
        let (mut marks, mut patience) = (vec![], PATIENCE);
        let write = || {
            for (path, file) in fresh {
                let Some((bytes, stamp)) = whole(&file, &mut patience) else {
                    copy.skipped.insert(path, [0; 3]);
                    continue;
                };
                marks.push((path, stamp, bytes.len() as u64));
                write!(to, "blob\nmark :{}\ndata {}\n", marks.len(), bytes.len())?;
                to.write_all(&bytes)?;
                to.write_all(b"\n")?;
            }
            write!(to, "commit refs/luma/{}\ncommitter Luma <luma@localhost> {} +0000\ndata 0\ndeleteall\n", copy.held.0, copy.at)?;
            for (path, (_, blob)) in &copy.files {
                writeln!(to, "M 100644 {blob} {path}")?;
            }
            for (i, (path, ..)) in marks.iter().enumerate() {
                writeln!(to, "M 100644 :{} {path}", i + 1)?;
            }
            to.write_all(b"done\n")?;
            to.flush()
        };
        let written = write();
        drop(to);
        if !run.end() || written.is_err() {
            return Err(self.why("it failed"));
        }
        let names = fs::read_to_string(self.dir.join("marks")).map_err(|e| self.why(e))?;
        let names: HashMap<usize, &str> = names.lines().filter_map(|l| l.strip_prefix(':')?.split_once(' ')).filter_map(|(n, blob)| Some((n.parse().ok()?, blob))).collect();
        for (i, (path, stamp, size)) in marks.into_iter().enumerate() {
            let blob = names.get(&(i + 1)).ok_or_else(|| self.why("a file got lost"))?;
            if seen.files.get(&path).is_none_or(|old| old.1 != *blob) {
                copy.added += size;
            }
            copy.files.insert(path, (stamp, blob.to_string()));
        }
        Ok(())
    }

    /// What changed between two copies.
    pub fn compare(&self, before: &Copy, after: &Copy) -> Result<Vec<Change>, String> {
        let blob = |copy: &Copy, path: &str| copy.files.get(path).map(|f| f.1.clone()).unwrap_or_default();
        let paths: BTreeSet<&String> = before.files.keys().chain(after.files.keys()).collect();
        let mut all: Vec<Change> = paths.into_iter().map(|p| Change { path: p.clone(), old: blob(before, p), new: blob(after, p), ..Default::default() }).filter(|c| c.old != c.new).collect();
        // Only the case of its name changed, so it is still the same file.
        let gone: HashMap<String, (String, String)> = all.iter().filter(|c| c.new.is_empty()).map(|c| (c.path.to_lowercase(), (c.path.clone(), c.old.clone()))).collect();
        let mut same = HashSet::new();
        for new in all.iter_mut().filter(|c| c.old.is_empty()) {
            if let Some((path, old)) = gone.get(&new.path.to_lowercase()) {
                new.old = old.clone();
                same.insert(path);
            }
        }
        all.retain(|c| !same.contains(&c.path) && c.old != c.new);
        // A file keeps its date when it is moved.
        let meta = |c: &Change| self.place(&c.path).and_then(|p| fs::symlink_metadata(p).ok());
        let left: HashSet<String> = all.iter().filter(|c| c.new.is_empty()).map(|c| c.old.clone()).collect();
        let older: HashSet<String> = all.iter().filter(|c| c.old.is_empty() && meta(c).is_some_and(|m| m.creation_time() < filetime(before.at))).map(|c| c.path.clone()).collect();
        all.iter_mut().for_each(|c| c.moved = older.contains(&c.path) && !left.contains(&c.new));
        // Other rules about what is ignored make old files look new.
        let rules = all.iter().any(|c| c.path.rsplit('/').next() == Some(".gitignore"));
        let skipped = |c: &Change| [before, after].iter().any(|copy| copy.covers_not(&c.path));
        let real = |c: &Change| match (c.old.is_empty(), c.new.is_empty()) {
            // A folder may stand there now.
            (_, true) => meta(c).is_none_or(|m| m.is_dir()),
            (true, _) => !rules || !older.contains(&c.path),
            _ => true,
        };
        all.retain(|c| !skipped(c) && real(c));
        if all.is_empty() {
            return Ok(all);
        }
        let (from, to) = (format!("refs/luma/{}", before.held.0), format!("refs/luma/{}", after.held.0));
        let lines = self.lines(&from, &to)?;
        all.iter_mut().for_each(|c| c.lines = lines.get(&c.path).copied());
        Ok(all)
    }

    /// Lines added and taken away in each file between two trees of Git's. What is not a text has none.
    fn lines(&self, from: &str, to: &str) -> Result<HashMap<String, (u64, u64)>, String> {
        let said = self.ask(&["diff-tree", "-r", "-z", "--numstat", "--no-renames", "--no-ext-diff", "--no-textconv", from, to], "", 64 * MB)?;
        let one = |l: &str| {
            let mut parts = l.splitn(3, '\t');
            let (plus, minus) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
            Some((parts.next()?.into(), (plus, minus)))
        };
        Ok(String::from_utf8_lossy(&said).split('\0').filter_map(one).collect())
    }

    /// Notes down what an answer changed. Without an entry it is only for now.
    pub fn answer(&self, chat: &str, entry: String, before: &Copy, after: &Copy, files: Vec<Change>) -> Answer {
        let copies = vec![before.held.0.clone(), after.held.0.clone()];
        let mut answer = Answer { chat: chat.into(), entry, at: now(), added: before.added + after.added, copies, files, ..Default::default() };
        answer.files.iter_mut().for_each(|c| c.at = tick());
        // The same message was tried before, and what that did belongs to it too.
        let old = self.answers().into_iter().find(|a| !answer.entry.is_empty() && (&a.chat, &a.entry) == (&answer.chat, &answer.entry));
        // What was put back, and not done again, can still be undone.
        let keep = old.as_ref().is_some_and(|old| old.back.is_empty());
        if let Some(old) = old {
            answer.files = together(&[&old, &answer]);
            self.count(&mut answer.files);
            (answer.news, answer.added) = (old.news, answer.added + old.added);
            answer.copies.extend(old.copies);
        }
        if keep || !answer.files.is_empty() {
            self.keep(&answer);
        }
        answer
    }

    /// Counts the lines of the changes that have no numbers yet, all with one look: a Git for each file would hold up the
    /// next message in this folder for a long time.
    pub fn count(&self, all: &mut [Change]) {
        let open: Vec<usize> = (0..all.len()).filter(|i| all[*i].lines.is_none()).collect();
        let tree = |side: fn(&Change) -> &str| {
            let list: String = open.iter().map(|i| (i, side(&all[*i]))).filter(|(_, blob)| !blob.is_empty()).map(|(i, blob)| format!("100644 blob {blob}\t{i}\n")).collect();
            self.ask(&["mktree"], &list, MB).map(|name| String::from_utf8_lossy(&name).trim().to_string())
        };
        if open.is_empty() {
            return;
        }
        let Ok(lines) = tree(|c| &c.old).and_then(|old| self.lines(&old, &tree(|c| &c.new)?)) else { return };
        open.iter().for_each(|i| all[*i].lines = lines.get(&i.to_string()).copied());
    }

    pub fn answers(&self) -> Vec<Answer> {
        self.kept().unwrap_or_default()
    }

    /// The answers in the list, or nothing if it cannot be read now. A list that makes no sense is set aside, not written over.
    fn kept(&self) -> Option<Vec<Answer>> {
        let file = self.dir.join("answers.json");
        let all = read::<Option<Vec<Answer>>>(&file)?;
        if all.is_none() && file.exists() {
            fs::rename(&file, self.dir.join(BROKEN)).ok()?;
        }
        Some(all.unwrap_or_default())
    }

    /// Where the first copy of some work lies until that ends, which may be after a restart.
    fn by(&self, id: &str) -> PathBuf {
        self.dir.join("by").join(format!("{}.json", id.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "_")))
    }

    pub fn put_by(&self, id: &str, copy: &Copy) -> Result<(), String> {
        let file = self.by(id);
        let put = |text: Vec<u8>| fs::create_dir_all(self.dir.join("by")).and_then(|()| keep::write(&file, &text));
        serde_json::to_vec(copy).map_err(io::Error::other).and_then(put).map_err(|e| self.why(e))
    }

    /// The copy that was put by, if it is still whole.
    pub fn was_by(&self, id: &str) -> Option<Copy> {
        read::<Copy>(&self.by(id)).filter(|copy| self.has(&copy.held.0))
    }

    pub fn done_by(&self, id: &str) {
        let _ = fs::remove_file(self.by(id));
    }

    /// How many bytes the copies of this folder take.
    pub fn size(&self) -> u64 {
        weight(&self.dir)
    }

    /// Which of these files were written or put there after a moment, in milliseconds since 1970. A file that somebody
    /// copies keeps the date of its last change.
    pub fn since(&self, files: &[Change], moment: u64) -> Vec<String> {
        let late = |c: &&Change| self.place(&c.path).and_then(|p| fs::symlink_metadata(p).ok()).is_some_and(|m| m.last_write_time().max(m.creation_time()) > filetime(0) + moment * 10_000);
        files.iter().filter(late).map(|c| c.path.clone()).collect()
    }

    /// Which of these files are there but not in the copy, by their names in small letters.
    pub fn uncopied(&self, copy: &Copy, files: &BTreeSet<String>) -> BTreeSet<String> {
        let known: HashSet<String> = copy.files.keys().map(|p| p.to_lowercase()).collect();
        files.iter().filter(|p| !known.contains(*p) && self.place(p).is_some_and(|p| p.is_file())).cloned().collect()
    }

    /// Some of what was done in this separate copy is in the folder now, so it is not listed here any more. Gives what is left.
    pub fn brought(&self, id: &str, picked: &[Change]) -> Vec<Answer> {
        let gone: HashSet<&str> = picked.iter().map(|c| c.path.as_str()).collect();
        let mut all: Vec<_> = self.answers().into_iter().filter(|a| a.chat == id).collect();
        for answer in &mut all {
            answer.files.retain(|c| !gone.contains(c.path.as_str()));
            answer.back.retain(|c| !gone.contains(c.path.as_str()));
            self.keep(answer);
        }
        all.retain(|a| !a.files.is_empty());
        all
    }

    /// Saves an answer, and makes room when the folder's copies grew too much.
    pub fn keep(&self, answer: &Answer) {
        if answer.entry.is_empty() {
            return;
        }
        // If the others cannot be read now, they are worth more than this one.
        let Some(mut all) = self.kept() else { return };
        all.retain(|a| (&a.chat, &a.entry) != (&answer.chat, &answer.entry));
        if !answer.files.is_empty() {
            all.push(answer.clone());
        }
        let _ = self.write(&all);
        if all.iter().filter(|a| !a.swarm()).map(|a| a.added).sum::<u64>() > ADDED {
            self.tidy(now());
        }
    }

    fn write(&self, all: &[Answer]) -> io::Result<()> {
        keep::write(&self.dir.join("answers.json"), &serde_json::to_vec(all)?)
    }

    /// The change of one file, the way `diff` writes it.
    pub fn patch(&self, change: &Change) -> Result<String, String> {
        if change.old.is_empty() || change.new.is_empty() {
            self.ask(&["hash-object", "-w", "--stdin"], "", MB)?;
        }
        let side = |blob: &str| if blob.is_empty() { EMPTY.to_string() } else { blob.into() };
        let said = self.ask(&["diff", "--no-color", "--no-ext-diff", "--no-textconv", &side(&change.old), &side(&change.new)], "", SHOWN)?;
        let text = String::from_utf8_lossy(&said);
        // Git only knows the two contents here, so the names are Luma's to write.
        let Some(at) = text.find("\n@@ ") else { return Ok(String::new()) };
        let name = |blob: &str, mark: &str| if blob.is_empty() { "/dev/null".into() } else { format!("{mark}/{}", change.path) };
        let end = if said.len() as u64 == SHOWN { text.rfind('\n').unwrap_or(at) } else { text.len() };
        Ok(format!("--- {}\n+++ {}{}", name(&change.old, "a"), name(&change.new, "b"), &text[at..end.max(at)]))
    }

    fn reader(&self) -> Result<Reader, String> {
        let (_run, to, from) = Run::start(self.command(&["cat-file", "--batch"]), Instant::now() + MOST).map_err(|e| self.why(e))?;
        Ok(Reader { _run, to, from })
    }

    /// Lays the files of a copy into another folder, which is empty.
    pub fn pour(&self, copy: &Copy, to: &Path) -> Result<(), String> {
        let mut reader = self.reader()?;
        for (path, (stamp, blob)) in &copy.files {
            let file = to.join(path.replace('/', "\\"));
            let bytes = reader.get(blob)?.unwrap_or_default();
            let lay = || {
                fs::create_dir_all(file.parent().unwrap_or(to))?;
                let mut open = File::create(&file)?;
                open.write_all(&bytes)?;
                // Programs that build things go by the date.
                if stamp[1] > 0 { open.set_modified(UNIX_EPOCH + Duration::from_micros(stamp[1].saturating_sub(filetime(0)) / 10)) } else { Ok(()) }
            };
            lay().map_err(|e| format!("{path} cannot be copied: {e}"))?;
        }
        Ok(())
    }

    /// What is in a separate copy that Git ignores: files, and whole folders, which end in a stroke. The copy began without any.
    pub fn ignored(&self) -> Result<Vec<String>, String> {
        let mut command = self.command(&["ls-files", "-z", "--others", "--ignored", "--directory", "--full-name", "--exclude-per-directory=.gitignore", "--", ":/"]);
        command.env("GIT_WORK_TREE", plain(&self.folder)).env_remove("GIT_LITERAL_PATHSPECS");
        let (run, input, from) = Run::start(command, Instant::now() + MOST).map_err(|e| self.why(e))?;
        drop(input);
        let mut said = vec![];
        from.take(MB).read_to_end(&mut said).map_err(|e| self.why(e))?;
        if (said.len() as u64) < MB && !run.end() {
            return Err(self.why("it failed"));
        }
        Ok(String::from_utf8_lossy(&said).split('\0').filter(|p| !p.is_empty()).map(Into::into).collect())
    }

    /// Joins two changes of a text that began as `old`, or nothing if both changed the same lines. A program that saved
    /// it with other line ends did not change every line: the text keeps the ends it has now.
    fn join(&self, now: &[u8], old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
        let ends = [now, old, new].map(line_ends);
        if ends.iter().any(|e| *e != ends[0]) && ends.iter().all(Option::is_some) {
            let [now, old, new] = [now, old, new].map(unix);
            let both = self.join_lines(&now, &old, &new)?;
            return Some(if ends[0] == Some(true) { windows(&both) } else { both });
        }
        self.join_lines(now, old, new)
    }

    fn join_lines(&self, now: &[u8], old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
        let part = self.dir.join(format!("join-{}", uuid::Uuid::new_v4().simple()));
        let lay = || {
            fs::create_dir_all(&part)?;
            fs::write(part.join("now"), now)?;
            fs::write(part.join("old"), old)?;
            fs::write(part.join("new"), new)
        };
        let file = |name: &str| plain(&part.join(name));
        let both = lay().ok().and_then(|()| self.ask(&["merge-file", "-p", "-q", &file("now"), &file("old"), &file("new")], "", 3 * LARGE).ok());
        let _ = fs::remove_dir_all(&part);
        both
    }

    /// How changes from a separate copy, whose shelf is `from`, fit into this folder as it is now. With what each file is
    /// here, and what it would be.
    fn fitted(&self, from: &Self, now: &Copy, changes: &[Change]) -> Result<Vec<(Fit, Bytes, Bytes)>, String> {
        let (mut here, mut there) = (self.reader()?, from.reader()?);
        let mut one = |c: &Change| {
            let state = self.state(now, c);
            let is = now.files.get(&c.path).map_or("", |f| &f.1);
            let (is, new) = (here.get(is)?, there.get(&c.new)?);
            Ok(match state {
                Now::Uncovered => (Fit::Uncovered, is, new),
                Now::Same => (Fit::There, is, new),
                Now::Back => (Fit::Same, is, new),
                Now::Changed => match (&is, there.get(&c.old)?, &new) {
                    (Some(is), Some(old), Some(new)) if let Some(both) = self.join(is, &old, new) => (Fit::Joins, Some(is.clone()), Some(both)),
                    _ => (Fit::Clash, is, new),
                },
            })
        };
        changes.iter().map(|c| one(c).map_err(|why: String| format!("{} ({why})", c.path))).collect()
    }

    /// The same for the person to look at, with the copy of this folder that it goes by.
    pub fn fits_in(&self, from: &Self, changes: &[Change]) -> Result<(Copy, Vec<Fit>), String> {
        let now = self.around(changes)?;
        let all = self.fitted(from, &now, changes)?.into_iter().map(|f| f.0).collect();
        Ok((now, all))
    }

    /// Brings changes from a separate copy into this folder: all of them, or none if one cannot be written. `shown` is the
    /// copy that the person decided by. What is noted down can be undone like the work of a chat or swarm called `id`.
    pub fn bring(&self, from: &Self, id: &str, picked: &[Change], shown: &Copy) -> Result<Answer, String> {
        let now = self.around(picked)?;
        let blob = |copy: &Copy, c: &Change| copy.files.get(&c.path).map(|f| f.1.clone());
        if let Some(late) = picked.iter().find(|c| blob(&now, c) != blob(shown, c)) {
            return Err(format!("Nothing was changed, because {} was changed just now. Look at it again.", late.path));
        }
        let all: Vec<_> = picked.iter().zip(self.fitted(from, &now, picked)?).filter(|(_, f)| f.0 != Fit::There).collect();
        if let Some((c, _)) = all.iter().find(|(_, f)| f.0 == Fit::Uncovered) {
            return Err(format!("Nothing was changed, because Luma cannot copy what {} is now.", c.path));
        }
        let mut done: Vec<(&str, &Bytes, &Bytes)> = vec![];
        // Files that go make room first, in case a folder has to stand where one was.
        for (c, (_, is, new)) in all.iter().filter(|(_, f)| f.2.is_none()).chain(all.iter().filter(|(_, f)| f.2.is_some())) {
            let Err(why) = self.put(&c.path, is.as_deref(), new.as_deref()) else {
                done.push((&c.path, is, new));
                continue;
            };
            let mut stay = vec![];
            for (path, is, new) in done.into_iter().rev() {
                if self.put(path, new.as_deref(), is.as_deref()).is_err() {
                    let kept = self.home.join("rescued").join(id).join(path.replace('/', "\\"));
                    let _ = fs::create_dir_all(kept.parent().unwrap_or(&self.home)).and_then(|()| fs::write(&kept, is.as_deref().unwrap_or_default()));
                    stay.push(path);
                }
            }
            let rest = if stay.is_empty() { String::new() } else { format!(" These could not be put back: {}. What they were is in {}.", stay.join(", "), plain(&self.home.join("rescued").join(id))) };
            return Err(format!("{}{} ({why}).{rest}", if stay.is_empty() { "Nothing was changed, because one file could not be written: " } else { "One file could not be written: " }, c.path));
        }
        let after = self.around(picked)?;
        let mut files = self.compare(&now, &after)?;
        files.retain(|f| picked.iter().any(|c| c.path == f.path));
        Ok(self.answer(id, format!("apart-{}", tick()), &now, &after, files))
    }

    /// How the file of a change is now.
    pub fn state(&self, now: &Copy, change: &Change) -> Now {
        let there = self.place(&change.path).is_none_or(|p| fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()));
        let blob = now.files.get(&change.path).map_or("", |f| &f.1);
        match blob {
            _ if now.covers_not(&change.path) || there == blob.is_empty() => Now::Uncovered,
            _ if blob == change.old => Now::Back,
            _ if blob == change.new => Now::Same,
            _ => Now::Changed,
        }
    }

    /// Puts files back the way they were before the change, after a copy of how they are now. `shown` is the copy the
    /// person decided by; what changed since then stays. Says which files are done, and why others are not.
    pub fn undo(&self, answers: &mut [Answer], again: bool, picked: &[Change], shown: &Copy) -> Result<(usize, Vec<String>), String> {
        let now = self.around(picked).map_err(|why| if why.is_empty() { "Git is missing, so nothing was changed.".into() } else { format!("No file was changed, because Luma could not make a copy first. {why}") })?;
        let (mut done, mut left) = (vec![], vec![]);
        let (run, mut to, mut from) = Run::start(self.command(&["cat-file", "--batch"]), Instant::now() + MOST).map_err(|e| self.why(e))?;
        // Files that go make room first, in case a folder has to stand where one was.
        for change in picked.iter().filter(|c| c.old.is_empty()).chain(picked.iter().filter(|c| !c.old.is_empty())) {
            let blob = |copy: &Copy| copy.files.get(&change.path).map(|f| f.1.clone()).unwrap_or_default();
            let result = match self.state(&now, change) {
                Now::Uncovered => Err("there is no copy of what it is now".into()),
                _ if blob(&now) != blob(shown) => Err("it was changed just now".into()),
                _ => self.restore(&now, change, &mut to, &mut from),
            };
            match result {
                Ok(()) => done.push((&change.old, Change { path: change.path.clone(), old: blob(&now), new: change.old.clone(), lines: change.lines.map(|(plus, minus)| (minus, plus)), moved: false, at: tick() })),
                Err(why) => left.push(format!("{} ({why})", change.path)),
            }
        }
        drop(run);
        let count = done.len();
        // Each file belongs to the answer that found it the way it is now again.
        let mut own: Vec<Vec<Change>> = answers.iter().map(|_| vec![]).collect();
        for (old, change) in done {
            let found = |a: &Answer| if again { &a.back } else { &a.files }.iter().any(|c| c.path == change.path && c.old == *old);
            let at = answers.iter().position(found).unwrap_or(0);
            own[at].push(change);
        }
        for (answer, done) in answers.iter_mut().zip(own).filter(|(_, done)| !done.is_empty()) {
            answer.put_back(again, done);
            answer.added += now.added;
            // The copy from just now may be the only one of somebody's work, so its time begins today.
            answer.at = self::now();
            answer.copies.push(now.held.0.clone());
            self.keep(answer);
        }
        Ok((count, left))
    }

    fn restore(&self, now: &Copy, change: &Change, to: &mut ChildStdin, from: &mut BufReader<ChildStdout>) -> Result<(), String> {
        let mut copied = |blob: &str| content(blob, to, from).ok_or("its copy is gone");
        let blob = if change.old.is_empty() { None } else { Some(copied(&change.old)?) };
        let there = now.files.get(&change.path).map(|f| copied(&f.1)).transpose()?;
        self.put(&change.path, there.as_deref(), blob.as_deref())
    }

    /// Gives a file other contents, or deletes it, if it still holds what is taken for `there`.
    fn put(&self, path: &str, there: Option<&[u8]>, blob: Option<&[u8]>) -> Result<(), String> {
        let file = self.place(path).filter(|_| !self.linked(path, &mut HashMap::new())).ok_or("it is not in this folder")?;
        let Some(blob) = blob else {
            let _held = still(&file, there)?;
            return fs::remove_file(&file).map_err(refused);
        };
        let above = file.parent().ok_or("it is not in this folder")?;
        fs::create_dir_all(above).map_err(refused)?;
        if there.is_none() && fs::symlink_metadata(&file).is_ok_and(|m| m.is_dir()) {
            clear(&file).map_err(|_| "a folder with other files is in its place")?;
        }
        // Beside it first, so that a full disk cannot leave half a file.
        let part = above.join(format!(".luma-{}.part", uuid::Uuid::new_v4().simple()));
        let swap = || {
            OpenOptions::new().write(true).create_new(true).open(&part).and_then(|mut f| f.write_all(blob)).map_err(refused)?;
            let held = still(&file, there)?;
            let moved = fs::rename(&part, &file).or_else(|_| {
                // Not every disk can do it while the file is open.
                drop(held);
                fs::rename(&part, &file)
            });
            moved.map_err(|e| {
                if there.is_none() && fs::metadata(&file).is_ok_and(|m| m.len() == 0) {
                    let _ = fs::remove_file(&file);
                }
                refused(e)
            })
        };
        swap().inspect_err(|_| drop(fs::remove_file(&part)))
    }

    /// It is of a separate copy that a swarm or an agent works in. What that has is nowhere else, so nothing here gets too old.
    fn apart(&self) -> bool {
        within(&self.folder, &apart::root(&self.home)) && self.folder.exists()
    }

    /// Deletes all copies of this folder, which is gone itself.
    pub fn drop_all(&self) {
        let _ = fs::remove_dir_all(&self.dir);
    }

    /// The copies in use now.
    fn held(&self) -> Vec<String> {
        HELD.lock().unwrap().iter().filter(|n| self.dir.join("refs/luma").join(n).exists()).cloned().collect()
    }

    /// Deletes what was put by for too long, or for a swarm that left the list. Says which copies the rest needs, and
    /// nothing if that cannot be known now.
    fn waiting(&self, now: u64, held: &[String]) -> Option<Vec<String>> {
        let mut names = vec![];
        for file in fs::read_dir(self.dir.join("by")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")) {
            let head: Head = read(&file)?;
            let id = file.file_stem().unwrap_or_default().to_string_lossy();
            if held.contains(&head.held) || self.apart() || head.at + DAYS * 86_400 > now && listed(&self.home, &id) {
                names.push(head.held);
            } else {
                let _ = fs::remove_file(&file);
            }
        }
        Some(names)
    }

    /// Forgets old answers, and deletes the copies nobody needs any more. What cannot be read now stays as it is. Says
    /// whether the rest may go when all copies together take too much.
    fn tidy(&self, now: u64) -> bool {
        if self.apart() {
            return false;
        }
        let held = self.held();
        let (Some(mut all), Some(last), Some(by)) = (self.kept(), read::<Seen>(&self.dir.join("seen.json")), self.waiting(now, &held)) else { return false };
        // Nobody knows which copies were for a list that was damaged, so all of them stay as long as it would have.
        let broken = self.dir.join(BROKEN);
        if fs::metadata(&broken).is_ok_and(|m| m.last_write_time() > filetime(now.saturating_sub(DAYS * 86_400))) {
            return false;
        }
        let _ = fs::remove_file(broken);
        all.sort_by_key(|a| std::cmp::Reverse(a.at));
        let (count, mut sum) = (all.len(), 0);
        all.retain(|a| {
            sum += if a.swarm() { 0 } else { a.added };
            a.until() > now && if a.swarm() { listed(&self.home, &a.chat) } else { sum <= ADDED || sum == a.added }
        });
        let free = held.is_empty() && by.is_empty() && !all.iter().any(Answer::swarm);
        if all.is_empty() && free {
            let _ = fs::remove_dir_all(&self.dir);
            return true;
        }
        if all.len() < count && self.write(&all).is_err() {
            return false;
        }
        let used: BTreeSet<String> = all.into_iter().flat_map(|a| a.copies).chain(held).chain(by).chain([last.name]).map(|n| format!("refs/luma/{n}")).collect();
        let Ok(refs) = self.ask(&["for-each-ref", "--format=%(refname)", "refs/luma"], "", 64 * MB) else { return free };
        let gone: String = String::from_utf8_lossy(&refs).lines().filter(|r| !used.contains(*r)).map(|r| format!("delete {r}\n")).collect();
        if !gone.is_empty() && self.ask(&["update-ref", "--stdin"], &gone, MB).is_ok() {
            let _ = self.ask(&["repack", "-a", "-d", "-q"], "", MB).and_then(|_| self.ask(&["prune", "--expire=now"], "", MB));
        }
        free
    }
}

impl Copy {
    /// A name for the round of work that began with it.
    pub fn round(&self) -> String {
        format!("round-{}", self.at)
    }

    /// The file was there but not copied, so nothing can be said about it.
    fn covers_not(&self, path: &str) -> bool {
        self.skipped.contains_key(path) || path.match_indices('/').any(|(at, _)| self.skipped.contains_key(&path[..=at]))
    }

    /// How much its files take.
    pub fn bytes(&self) -> u64 {
        self.files.values().map(|(stamp, _)| stamp[0]).sum()
    }

    /// What is there, but not in it.
    pub fn lacks(&self) -> Vec<String> {
        self.skipped.keys().map(|p| p.trim_end_matches('/').into()).collect()
    }

    /// Folders with their own Git, which are not in it.
    pub fn apart(&self) -> BTreeSet<String> {
        self.skipped.keys().filter_map(|p| p.strip_suffix('/')).map(Into::into).collect()
    }

    /// Files that changed between this copy and a later one, but are too large to be in them.
    pub fn too_large(&self, later: &Copy) -> Vec<String> {
        let there = |copy: &Copy, path: &str| copy.skipped.get(path).or(copy.files.get(path).map(|f| &f.0)).copied().unwrap_or_default();
        let all: BTreeSet<&String> = self.skipped.iter().chain(&later.skipped).filter(|(_, stamp)| stamp[0] > LARGE).map(|(path, _)| path).collect();
        all.into_iter().filter(|p| there(self, p) != there(later, p)).cloned().collect()
    }
}

/// What answers that follow each other changed as a whole. What was changed between them is kept: the file then only goes back to that.
pub fn together(answers: &[&Answer]) -> Vec<Change> {
    let mut all: BTreeMap<&str, Change> = BTreeMap::new();
    let mut steps: Vec<(&Change, bool)> = answers.iter().flat_map(|a| a.files.iter().map(|c| (c, true)).chain(a.back.iter().map(|c| (c, false)))).collect();
    steps.sort_by_key(|(c, _)| c.at);
    for (change, made) in steps {
        // Undo may have taken a later change of somebody else along, but it did put the file back.
        match all.get_mut(change.path.as_str()).filter(|c| c.new == change.old || !made && c.old == change.new) {
            Some(known) => (known.new, known.lines) = (change.new.clone(), None),
            None if made => drop(all.insert(&change.path, change.clone())),
            None => {}
        }
    }
    all.into_values().filter(|c| c.old != c.new).collect()
}

/// What putting files back did, over all of these answers. Of a file that was put back twice, only the last time counts.
pub fn put_back(answers: &[&Answer]) -> Vec<Change> {
    let mut all: BTreeMap<&str, &Change> = BTreeMap::new();
    for change in answers.iter().flat_map(|a| &a.back) {
        if all.get(change.path.as_str()).is_none_or(|known| known.at < change.at) {
            all.insert(&change.path, change);
        }
    }
    all.into_values().cloned().collect()
}

/// The answers of a chat that are still known.
pub fn recall(home: &Path, folder: &str, chat: &str) -> Vec<Answer> {
    let Ok(folder) = Path::new(folder).canonicalize() else { return vec![] };
    let all: Vec<Answer> = read(&home.join("undo").join(name(&folder)).join("answers.json")).unwrap_or_default();
    all.into_iter().filter(|a| a.chat == chat).collect()
}

/// Takes the copies of a folder along to its new place or name. Says whether they are there now. Whatever is asked for the
/// new folder after this waits for it.
pub fn moved(home: &Path, from: &str, to: &str) -> impl Future<Output = bool> + use<> {
    let (home, from, own) = (home.to_path_buf(), from.to_string(), to.to_string());
    queued(to, move || block_on(queued(&from, || move_copies(&home.join("undo"), &from, &own))))
}

fn move_copies(all: &Path, from: &str, to: &str) -> bool {
    // The copies stand under the full name. The folder is gone, but the one it was in can still tell it.
    let gone = Path::new(from);
    let full = gone.canonicalize().ok().or_else(|| Some(gone.parent()?.canonicalize().ok()?.join(gone.file_name()?)));
    let from = full.map_or_else(|| from.to_string(), |full| full.to_string_lossy().into_owned());
    let of = |dir: &Path| fs::read_to_string(dir.join("folder.txt")).is_ok_and(|folder| low(&folder) == low(&from));
    let Some(old) = fs::read_dir(all).into_iter().flatten().flatten().map(|e| e.path()).find(|dir| of(dir)) else { return false };
    let Ok(to) = Path::new(to).canonicalize() else { return false };
    let new = all.join(name(&to));
    if new != old {
        // One that was only looked at has nothing in it yet. Copies that are in use stay.
        let used = new.join("answers.json").exists() || fs::read_dir(new.join("by")).is_ok_and(|mut by| by.next().is_some());
        if used || new.exists() && fs::remove_dir_all(&new).is_err() || fs::rename(&old, &new).is_err() {
            return false;
        }
    }
    hub::put(&new.join("folder.txt"), to.to_string_lossy().as_bytes()).is_ok()
}

/// Whether a swarm is still in the person's list. What it did can be undone as long.
pub fn listed(home: &Path, swarm: &str) -> bool {
    home.join("swarms").join(format!("{swarm}.json")).try_exists().unwrap_or(true)
}

/// How many bytes the copies of all folders take.
pub fn cost(home: &Path) -> u64 {
    weight(&home.join("undo"))
}

/// Deletes what is too old or too much, in every folder's copies. For the background.
pub fn tidy(home: &Path) {
    let mut kept = vec![];
    for dir in fs::read_dir(home.join("undo")).into_iter().flatten().flatten().map(|e| e.path()) {
        let folder = fs::read_to_string(dir.join("folder.txt")).unwrap_or_default();
        let shelf = Shelf { git: git(Path::new(&folder)).unwrap_or_default(), dir, folder: folder.clone().into(), home: home.into() };
        let free = block_on(queued(&folder, || shelf.tidy(now())));
        if let Ok(meta) = fs::metadata(shelf.dir.join("seen.json")) {
            kept.push((meta.last_write_time(), folder, shelf, free));
        }
    }
    let sizes: Vec<_> = kept.iter().map(|(at, _, shelf, free)| (*at, weight(&shelf.dir), *free)).collect();
    for at in over(&sizes, filetime(now())) {
        let (_, folder, shelf, _) = &kept[at];
        block_on(queued(folder, || if shelf.held().is_empty() { let _ = fs::remove_dir_all(&shelf.dir); }));
    }
}

/// Which folders' copies are too much, of these: when each was made last, how much it takes, and whether it may go. Those
/// that may not take no room from the others, and one of the last day stays whatever they take. Times are Windows' own.
fn over(all: &[(u64, u64, bool)], now: u64) -> Vec<usize> {
    let mut free: Vec<usize> = (0..all.len()).filter(|i| all[*i].2).collect();
    free.sort_by_key(|i| std::cmp::Reverse(all[*i].0));
    let (mut sum, day) = (0, filetime(86_400) - filetime(0));
    free.retain(|i| {
        let (at, size, _) = all[*i];
        sum += size;
        sum > TOTAL && at + day < now
    });
    free
}

/// A short name for a folder's copies: its own, and a number made from the whole path.
fn name(folder: &Path) -> String {
    let path = folder.to_string_lossy().to_lowercase();
    let number = path.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |sum, b| (sum ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    let own: String = path.rsplit('\\').next().unwrap_or_default().chars().filter(char::is_ascii_alphanumeric).take(20).collect();
    format!("{own}-{number:016x}")
}

/// A path the way Git reads it, without the mark Windows puts in front of full paths.
fn plain(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.strip_prefix(r"\\?\").unwrap_or(&path).to_string()
}

/// One file out of the copies.
fn content(blob: &str, to: &mut ChildStdin, from: &mut BufReader<ChildStdout>) -> Option<Vec<u8>> {
    writeln!(to, "{blob}").ok()?;
    let mut head = String::new();
    from.read_line(&mut head).ok()?;
    let size: u64 = head.trim().strip_prefix(blob)?.strip_prefix(" blob ")?.parse().ok().filter(|s| *s <= LARGE)?;
    let mut bytes = vec![0; size as usize + 1];
    from.read_exact(&mut bytes).ok()?;
    bytes.pop();
    Some(bytes)
}

/// Makes sure that a file still is what the copy says, or still is not there, and keeps others from writing to it as
/// long as the result lives. In the place of none it puts an empty one, so that nobody else can.
fn still(file: &Path, copied: Option<&[u8]>) -> Result<File, String> {
    let late = || "it was changed just now".to_string();
    let Some(copied) = copied else {
        let new = OpenOptions::new().write(true).create_new(true).share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE).open(file);
        return new.map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { late() } else { refused(e) });
    };
    if !fs::symlink_metadata(file).is_ok_and(|m| m.is_file()) {
        return Err(late());
    }
    let held = alone(file).map_err(refused)?;
    let mut bytes = vec![];
    (&held).take(copied.len() as u64 + 1).read_to_end(&mut bytes).map_err(refused)?;
    if bytes == copied { Ok(held) } else { Err(late()) }
}

/// Deletes a folder that has nothing but empty folders in it.
fn clear(dir: &Path) -> io::Result<()> {
    for one in fs::read_dir(dir)?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        clear(&one.path())?;
    }
    fs::remove_dir(dir)
}

fn refused(error: io::Error) -> String {
    match error.raw_os_error() {
        Some(32 | 33) => "another program has it open".into(),
        Some(5) => "Windows does not allow it: it is read-only or in use".into(),
        _ => error.to_string(),
    }
}

/// Whether every line of a text ends the way Windows does it (true) or none does (false). Nothing if it is mixed.
fn line_ends(text: &[u8]) -> Option<bool> {
    let all = text.iter().filter(|b| **b == b'\n').count();
    match text.windows(2).filter(|w| w == b"\r\n").count() {
        0 => Some(false),
        some => (some == all).then_some(true),
    }
}

fn unix(text: &[u8]) -> Vec<u8> {
    let next = text.iter().skip(1).map(Some).chain([None]);
    text.iter().zip(next).filter(|(b, next)| !(**b == b'\r' && *next == Some(&b'\n'))).map(|(b, _)| *b).collect()
}

fn windows(text: &[u8]) -> Vec<u8> {
    text.iter().flat_map(|b| if *b == b'\n' { &b"\r\n"[..] } else { std::slice::from_ref(b) }).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::{AGAIN, Answer, BIG, Change, Copy, DAYS, Fit, MB, Now, PATIENCE, STILL, Shelf, Walk, filetime, find_git, now, move_copies, over, overlap, put_back, queued, recall, spared, still, together, whole, within};
    use std::array::from_mut;
    use std::fs;
    use std::io::Write as _;
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, SystemTime};

    struct Place(PathBuf);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Place {
        fn new() -> Self {
            let here = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(here.join("work")).unwrap();
            Self(here)
        }

        fn work(&self) -> String {
            self.0.join("work").display().to_string()
        }

        fn shelf(&self) -> Shelf {
            Shelf::open(&self.0.join("home"), &self.work()).unwrap()
        }

        fn put(&self, path: &str, text: impl AsRef<[u8]>) {
            let file = self.0.join("work").join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }

        fn get(&self, path: &str) -> Option<Vec<u8>> {
            fs::read(self.0.join("work").join(path)).ok()
        }

        fn remove(&self, path: &str) {
            fs::remove_file(self.0.join("work").join(path)).unwrap();
        }
    }

    /// Gives a file a date long ago, so that a copy trusts it.
    fn age(file: &Path) {
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::OpenOptions::new().write(true).open(file).unwrap().set_modified(old).unwrap();
    }

    fn told(changes: &[Change]) -> Vec<(&str, bool, bool, Option<(u64, u64)>)> {
        changes.iter().map(|c| (c.path.as_str(), c.old.is_empty(), c.new.is_empty(), c.lines)).collect()
    }

    /// An answer that did `work`.
    fn answered(shelf: &Shelf, work: impl FnOnce()) -> Answer {
        answered_to(shelf, "e1", work)
    }

    fn answered_to(shelf: &Shelf, entry: &str, work: impl FnOnce()) -> Answer {
        let before = shelf.take().unwrap();
        work();
        let after = shelf.take().unwrap();
        let files = shelf.compare(&before, &after).unwrap();
        shelf.answer("chat", entry.into(), &before, &after, files)
    }

    /// Without a window of its own: Windows Terminal keeps something running for each one.
    fn quiet(program: &str) -> Command {
        let mut command = Command::new(program);
        std::os::windows::process::CommandExt::creation_flags(&mut command, crate::link::CREATE_NO_WINDOW);
        command
    }

    fn sh(folder: &Path, args: &[&str]) {
        assert!(quiet("git").args(args).current_dir(folder).output().unwrap().status.success(), "{args:?}");
    }

    #[test]
    fn what_changed_is_found_and_put_back_to_the_byte() {
        let p = Place::new();
        p.put("a.txt", "one\r\ntwo\r\n");
        p.put("sub/ü [x] 日本.txt", "same\nold\n");
        p.put("gone.bin", [0u8, 1, 2, 255]);
        p.put("still.txt", "x");
        let shelf = p.shelf();
        let mut answer = answered(&shelf, || {
            p.put("a.txt", "one\r\nTWO\r\nthree\r\n");
            p.put("sub/ü [x] 日本.txt", "same\nnew\n");
            p.put("new/n.txt", "hello\n");
            p.remove("gone.bin");
        });
        assert_eq!(told(&answer.files), [("a.txt", false, false, Some((2, 1))), ("gone.bin", false, true, None), ("new/n.txt", true, false, Some((1, 0))), ("sub/ü [x] 日本.txt", false, false, Some((1, 1)))]);
        let shown = shelf.take().unwrap();
        assert!(answer.files.iter().all(|c| shelf.state(&shown, c) == Now::Same));
        let all = answer.open(false);
        assert_eq!(shelf.undo(from_mut(&mut answer), false, &all, &shown), Ok((4, vec![])));
        assert_eq!([p.get("a.txt"), p.get("gone.bin"), p.get("new/n.txt"), p.get("sub/ü [x] 日本.txt")], [Some(b"one\r\ntwo\r\n".to_vec()), Some(vec![0, 1, 2, 255]), None, Some(b"same\nold\n".to_vec())]);
        assert!(answer.open(false).is_empty() && answer.news.len() == 4);
        // The same after a restart, and the other way round.
        let mut answer = recall(&p.0.join("home"), &p.work(), "chat").remove(0);
        let shown = shelf.take().unwrap();
        let all = answer.open(true);
        assert_eq!(shelf.undo(from_mut(&mut answer), true, &all, &shown), Ok((4, vec![])));
        assert_eq!([p.get("a.txt"), p.get("gone.bin"), p.get("new/n.txt"), p.get("sub/ü [x] 日本.txt")], [Some(b"one\r\nTWO\r\nthree\r\n".to_vec()), None, Some(b"hello\n".to_vec()), Some(b"same\nnew\n".to_vec())]);
        assert!(answer.back.is_empty() && answer.news.is_empty() && answer.open(false).len() == 4);
    }

    /// A folder, and a separate copy of it that somebody worked in: what is changed there.
    fn apart(p: &Place, work: impl FnOnce(&Place)) -> (Shelf, Shelf, Vec<Change>, Place) {
        let shelf = p.shelf();
        let other = Place::new();
        shelf.pour(&shelf.take().unwrap(), &other.0.join("work")).unwrap();
        let from = other.shelf();
        let base = from.take().unwrap();
        work(&other);
        let all = from.compare(&base, &from.after(&base).unwrap()).unwrap();
        (shelf, from, all, other)
    }

    #[test]
    fn work_in_a_separate_copy_is_brought_in_and_can_be_undone() {
        let p = Place::new();
        p.put("a.txt", "1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n");
        p.put("same.txt", "x\n");
        p.put("sub/clash.txt", "one\n");
        p.put("ü.bin", [0u8, 255, 1]);
        p.put("gone.txt", "bye\n");
        p.put("both.txt", "old\n");
        p.put("out/big.log", "not copied");
        p.put(".gitignore", "out/\n*.local\n");
        age(&p.0.join("work/a.txt"));
        let (shelf, from, all, other) = apart(&p, |c| {
            assert!(c.get("out/big.log").is_none() && c.get("ü.bin") == Some(vec![0, 255, 1]));
            let date = |of: &Place| fs::metadata(of.0.join("work/a.txt")).unwrap().modified().unwrap();
            assert!(date(c).duration_since(date(&p)).unwrap_or_default() < Duration::from_millis(1));
            c.put("a.txt", "ONE\r\n2\r\n3\r\n4\r\n5\r\n6\r\n");
            c.put("sub/clash.txt", "theirs\n");
            c.put("ü.bin", [9u8, 0, 9]);
            c.put("new/n.txt", "n\n");
            c.put("both.txt", "both\n");
            c.remove("gone.txt");
            c.put("out/x.log", "built");
            c.put("my.local", "written");
        });
        // The folder is as it was, and what Git ignores is not among the changes but can be named.
        assert_eq!(p.get("a.txt"), Some(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n".to_vec()));
        assert_eq!(all.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["a.txt", "both.txt", "gone.txt", "new/n.txt", "sub/clash.txt", "ü.bin"]);
        assert_eq!(from.ignored().unwrap(), ["my.local", "out/"]);
        // Meanwhile the person went on.
        p.put("a.txt", "1\r\n2\r\n3\r\n4\r\n5\r\nSIX\r\n");
        p.put("sub/clash.txt", "mine\n");
        p.put("both.txt", "both\n");
        let (shown, fits) = shelf.fits_in(&from, &all).unwrap();
        assert_eq!(fits, [Fit::Joins, Fit::There, Fit::Same, Fit::Same, Fit::Clash, Fit::Same]);
        let picked: Vec<_> = all.iter().zip(&fits).filter(|(_, f)| **f != Fit::Clash).map(|(c, _)| c.clone()).collect();
        let mut answer = shelf.bring(&from, "team-1", &picked, &shown).unwrap();
        let read = |names: [&str; 5]| names.map(|n| p.get(n).map(|b| String::from_utf8_lossy(&b).into_owned()));
        let names = ["a.txt", "gone.txt", "new/n.txt", "sub/clash.txt", "same.txt"];
        assert_eq!(read(names), [Some("ONE\r\n2\r\n3\r\n4\r\n5\r\nSIX\r\n".into()), None, Some("n\n".into()), Some("mine\n".into()), Some("x\n".into())]);
        assert_eq!((p.get("ü.bin"), p.get("my.local"), answer.files.len()), (Some(vec![9, 0, 9]), None, 4));
        // What the person had is back with one Undo, also after a restart and without the copy.
        drop((from, other));
        assert_eq!(shelf.answers(), [answer.clone()]);
        let (all, shown) = (answer.open(false), shelf.take().unwrap());
        assert_eq!(shelf.undo(from_mut(&mut answer), false, &all, &shown), Ok((4, vec![])));
        assert_eq!(read(names), [Some("1\r\n2\r\n3\r\n4\r\n5\r\nSIX\r\n".into()), Some("bye\n".into()), None, Some("mine\n".into()), Some("x\n".into())]);
    }

    #[test]
    fn other_line_ends_are_no_change_of_every_line() {
        let p = Place::new();
        let join = |now: &str, old: &str, new: &str| p.shelf().join(now.as_bytes(), old.as_bytes(), new.as_bytes()).map(|b| String::from_utf8(b).unwrap());
        let (old, new) = ("1\r\n2\r\n3\r\n4\r\n5\r\n", "1\r\n2\r\n3\r\n4\r\nfive\r\n");
        assert_eq!(join("one\n2\n3\n4\n5\n", old, new).as_deref(), Some("one\n2\n3\n4\nfive\n"));
        assert_eq!(join("one\r\n2\r\n3\r\n4\r\n5\r\n", old, "1\n2\n3\n4\nfive\n").as_deref(), Some("one\r\n2\r\n3\r\n4\r\nfive\r\n"));
        assert_eq!(join("1\n2\n3\n4\nmine\n", old, new), None);
    }

    #[test]
    fn what_cannot_all_be_brought_in_is_not_brought_in_at_all() {
        let p = Place::new();
        for name in ["a", "b", "z"] {
            p.put(name, "old\n");
        }
        let (shelf, from, all, _other) = apart(&p, |c| {
            c.remove("a");
            c.put("b", "new\n");
            c.put("m/n", "new\n");
            c.put("z", "new\n");
        });
        let (shown, _) = shelf.fits_in(&from, &all).unwrap();
        {
            let _open = fs::OpenOptions::new().read(true).share_mode(1).open(p.0.join("work/z")).unwrap();
            let why = shelf.bring(&from, "team-1", &all, &shown).unwrap_err();
            assert!(why.starts_with("Nothing was changed, because one file could not be written: z ("), "{why}");
            assert_eq!([p.get("a"), p.get("b"), p.get("m/n")], [Some(b"old\n".to_vec()), Some(b"old\n".to_vec()), None]);
        }
        // Saved again after the person looked.
        p.put("b", "mine\n");
        assert!(shelf.bring(&from, "team-1", &all, &shown).unwrap_err().contains("b was changed just now"));
        assert!(shelf.answers().is_empty());
        // Ticked by hand, theirs goes over it.
        let (shown, fits) = shelf.fits_in(&from, &all).unwrap();
        assert_eq!(fits, [Fit::Same, Fit::Clash, Fit::Same, Fit::Same]);
        assert_eq!(shelf.bring(&from, "team-1", &all, &shown).unwrap().files.len(), 4);
        assert_eq!([p.get("a"), p.get("b"), p.get("m/n")], [None, Some(b"new\n".to_vec()), Some(b"new\n".to_vec())]);
    }

    #[test]
    fn a_second_try_adds_to_the_first() {
        let p = Place::new();
        p.put("a", "1\n");
        p.put("b", "1\n");
        let shelf = p.shelf();
        answered(&shelf, || p.put("a", "1\n2\n"));
        let both = answered(&shelf, || {
            p.put("a", "1\n2\n3\n");
            p.put("b", "2\n");
        });
        assert_eq!(told(&both.files), [("a", false, false, Some((2, 0))), ("b", false, false, Some((1, 1)))]);
        assert_eq!(shelf.answers(), [both]);
        // It ends where the first try began, so nothing is left to say.
        assert!(answered(&shelf, || {
            p.put("a", "1\n");
            p.put("b", "1\n");
        }).files.is_empty());
    }

    #[test]
    fn several_answers_are_put_back_at_once() {
        let p = Place::new();
        for name in ["a", "b", "c"] {
            p.put(name, "1");
        }
        let shelf = p.shelf();
        let first = answered_to(&shelf, "e1", || for name in ["a", "b", "c", "new"] { p.put(name, "2") });
        p.put("b", "by hand");
        let second = answered_to(&shelf, "e2", || for name in ["a", "b", "new"] { p.put(name, "3") });
        let mut all = [first, second];
        let (files, shown) = (together(&all.each_ref()), shelf.take().unwrap());
        assert!(files.iter().all(|c| shelf.state(&shown, c) == Now::Same));
        assert_eq!(shelf.undo(&mut all, false, &files, &shown), Ok((4, vec![])));
        assert_eq!([p.get("a"), p.get("b"), p.get("c"), p.get("new")], [Some(b"1".to_vec()), Some(b"by hand".to_vec()), Some(b"1".to_vec()), None]);
        assert_eq!(together(&all.each_ref()), []);
        // Each file is noted once, where it can be undone again.
        assert_eq!(all.each_ref().map(|a| a.back.iter().map(|c| c.path.clone()).collect::<Vec<_>>()), [vec!["new", "a", "c"], vec!["b"]]);
        let (back, shown) = (all[0].open(true), shelf.take().unwrap());
        assert_eq!(shelf.undo(&mut all[..1], true, &back, &shown), Ok((3, vec![])));
        assert_eq!([p.get("a"), p.get("new")], [Some(b"3".to_vec()), Some(b"3".to_vec())]);
    }

    #[test]
    fn a_file_that_was_moved_in_is_told_apart_from_a_new_one() {
        let place = Place::new();
        place.put(".gitignore", ".env\n");
        place.put(".env", "secret");
        place.put("a.txt", "a");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let shelf = place.shelf();
        let work = place.0.join("work");
        let found = answered(&shelf, || {
            fs::rename(work.join(".env"), work.join("env.bak")).unwrap();
            fs::rename(work.join("a.txt"), work.join("b.txt")).unwrap();
            place.put("new.txt", "new");
        });
        let moved: Vec<_> = found.files.iter().filter(|c| !c.new.is_empty()).map(|c| (c.path.as_str(), c.moved)).collect();
        assert_eq!(moved, [("b.txt", false), ("env.bak", true), ("new.txt", false)]);
    }

    #[test]
    fn names_windows_keeps_for_itself_do_no_harm() {
        let place = Place::new();
        place.put("a.txt", "one");
        let shelf = place.shelf();
        let odd = |name: &str| shelf.folder.join(name);
        let mut found = answered(&shelf, || {
            place.put("a.txt", "two");
            ["nul", "aux.txt", "dot.", "space "].iter().for_each(|name| fs::write(odd(name), "odd").unwrap());
        });
        assert_eq!(found.files.len(), 5);
        let all = found.files.clone();
        assert_eq!(shelf.undo(from_mut(&mut found), false, &all, &shelf.take().unwrap()).unwrap(), (5, vec![]));
        assert!(place.get("a.txt").unwrap() == b"one" && !odd("nul").exists());
        let back = found.open(true);
        assert_eq!(shelf.undo(from_mut(&mut found), true, &back, &shelf.take().unwrap()).unwrap(), (5, vec![]));
        assert_eq!(fs::read(odd("nul")).unwrap(), b"odd");
        // Windows' own calls cannot delete these.
        fs::remove_dir_all(&shelf.folder).unwrap();
    }

    #[test]
    fn what_is_done_again_after_an_undo_counts_again() {
        let place = Place::new();
        place.put("a.txt", "one");
        let shelf = place.shelf();
        let change = || place.put("a.txt", "two");
        let mut first = answered(&shelf, change);
        let all = first.files.clone();
        shelf.undo(from_mut(&mut first), false, &all, &shelf.take().unwrap()).unwrap();
        assert!(together(&[&first]).is_empty());
        let second = answered_to(&shelf, "e2", change);
        assert_eq!(told(&together(&[&first, &second])), [("a.txt", false, false, None)]);
        // The same when the same message is tried again.
        place.put("a.txt", "one");
        assert_eq!(told(&answered(&shelf, change).files), [("a.txt", false, false, Some((1, 1)))]);
    }

    #[test]
    fn a_file_and_a_folder_can_take_each_others_place() {
        let place = Place::new();
        place.put("x", "file");
        place.put("y/in/a.txt", "a");
        let shelf = place.shelf();
        let work = place.0.join("work");
        let mut found = answered(&shelf, || {
            place.remove("x");
            place.put("x/deep/b.txt", "b");
            fs::remove_dir_all(work.join("y")).unwrap();
            place.put("y", "file");
        });
        assert_eq!(told(&found.files).iter().map(|c| (c.0, c.1, c.2)).collect::<Vec<_>>(), [("x", false, true), ("x/deep/b.txt", true, false), ("y", true, false), ("y/in/a.txt", false, true)]);
        let all = found.files.clone();
        // One that has other files in it stays.
        let one = [all[0].clone()];
        assert_eq!(shelf.undo(from_mut(&mut found), false, &one, &shelf.take().unwrap()).unwrap(), (0, vec!["x (a folder with other files is in its place)".into()]));
        assert_eq!(shelf.undo(from_mut(&mut found), false, &all, &shelf.take().unwrap()).unwrap(), (4, vec![]));
        assert_eq!((place.get("x").unwrap(), place.get("y/in/a.txt").unwrap()), (b"file".to_vec(), b"a".to_vec()));
        let back = found.open(true);
        assert_eq!(shelf.undo(from_mut(&mut found), true, &back, &shelf.take().unwrap()).unwrap(), (4, vec![]));
        assert_eq!((place.get("x/deep/b.txt").unwrap(), place.get("y").unwrap()), (b"b".to_vec(), b"file".to_vec()));
    }

    #[test]
    fn a_late_undo_keeps_its_own_copy_as_long() {
        let place = Place::new();
        place.put("a.txt", "one");
        let shelf = place.shelf();
        let mut found = answered(&shelf, || place.put("a.txt", "two"));
        found.at -= (DAYS - 1) * 86_400;
        shelf.keep(&found);
        place.put("a.txt", "by hand");
        let all = found.files.clone();
        shelf.undo(from_mut(&mut found), false, &all, &shelf.take().unwrap()).unwrap();
        shelf.tidy(now() + 2 * 86_400);
        let mut found = shelf.answers().remove(0);
        let back = found.open(true);
        assert_eq!(shelf.undo(from_mut(&mut found), true, &back, &shelf.take().unwrap()).unwrap(), (1, vec![]));
        assert_eq!(place.get("a.txt").unwrap(), b"by hand");
    }

    #[test]
    fn many_moved_files_take_no_time() {
        let change = |i: usize, new: bool| Change { path: format!("{}/{i}.txt", if new { "new" } else { "old" }), old: if new { String::new() } else { i.to_string() }, new: if new { i.to_string() } else { String::new() }, ..Default::default() };
        let files: Vec<_> = (0..10_000).flat_map(|i| [change(i, true), change(i, false)]).collect();
        let answer = Answer { back: files.clone(), files, ..Default::default() };
        let begun = std::time::Instant::now();
        assert!(answer.left().next().is_none());
        assert!(begun.elapsed() < std::time::Duration::from_millis(200));
    }

    #[test]
    fn a_change_is_shown_as_text() {
        let p = Place::new();
        p.put("a.txt", "one\ntwo\n");
        p.put("b.bin", [0u8, 1]);
        let shelf = p.shelf();
        let answer = answered(&shelf, || {
            p.put("a.txt", "one\n2\n");
            p.put("b.bin", [0u8, 2]);
            p.put("c.txt", "new\n");
        });
        let text = |i: usize| shelf.patch(&answer.files[i]).unwrap();
        assert_eq!([text(0), text(1), text(2)], ["--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n one\n-two\n+2\n", "", "--- /dev/null\n+++ b/c.txt\n@@ -0,0 +1 @@\n+new\n"]);
    }

    #[test]
    fn a_folder_cannot_start_a_program() {
        let p = Place::new();
        let (work, mark) = (p.0.join("work"), p.0.join("mark"));
        let evil = format!("sh -c 'echo ran >> \"{}\"; cat'", mark.display().to_string().replace('\\', "/"));
        p.put("a.txt", "one\n");
        p.put("nest/n.txt", "one\n");
        p.put(".gitattributes", "* filter=evil diff=evil text eol=lf\n");
        fs::create_dir(p.0.join("hooks")).unwrap();
        for hook in ["pre-commit", "post-checkout", "reference-transaction", "post-index-change", "fsmonitor-watchman"] {
            fs::write(p.0.join("hooks").join(hook), format!("#!/bin/sh\n{evil}\n")).unwrap();
        }
        for folder in [work.clone(), work.join("nest")] {
            sh(&folder, &["init", "-q"]);
            sh(&folder, &["add", "."]);
            let hooks = p.0.join("hooks").display().to_string();
            for (key, value) in [("core.fsmonitor", &evil), ("core.hooksPath", &hooks), ("filter.evil.clean", &evil), ("filter.evil.smudge", &evil), ("filter.evil.process", &evil), ("filter.evil.required", &"true".into()), ("diff.evil.textconv", &evil), ("diff.evil.command", &evil), ("diff.external", &evil), ("core.sshCommand", &evil), ("core.pager", &evil), ("alias.ls-files", &format!("!{evil}"))] {
                sh(&folder, &["config", key, value]);
            }
        }
        // It does run when Git is asked in the folder itself.
        let _ = quiet("git").args(["status"]).current_dir(&work).output();
        assert!(mark.exists());
        fs::remove_file(&mark).unwrap();
        fs::write(work.join("git.exe"), "no program").unwrap();
        let shelf = p.shelf();
        let mut answer = answered(&shelf, || {
            p.put("a.txt", "two\r\n");
            p.put("nest/n.txt", "two\n");
        });
        assert_eq!(told(&answer.files), [("a.txt", false, false, Some((1, 1)))]);
        assert!(shelf.patch(&answer.files[0]).unwrap().contains("+two"));
        let (all, shown) = (answer.open(false), shelf.take().unwrap());
        assert_eq!(shelf.undo(from_mut(&mut answer), false, &all, &shown), Ok((1, vec![])));
        shelf.tidy(now() + (DAYS + 1) * 86_400);
        assert_eq!(p.get("a.txt"), Some(b"one\n".to_vec()));
        assert!(!mark.exists());
    }

    #[test]
    fn a_folder_with_a_new_name_keeps_its_copies() {
        let p = Place::new();
        p.put("a.txt", "one\n");
        let shelf = p.shelf();
        let before = shelf.take().unwrap();
        p.put("a.txt", "two\n");
        let after = shelf.take().unwrap();
        let files = shelf.compare(&before, &after).unwrap();
        shelf.answer("chat", before.round(), &before, &after, files);
        let (home, all, old) = (p.0.join("home"), p.0.join("home/undo"), p.work());
        fs::rename(p.0.join("work"), p.0.join("named")).unwrap();
        let new = p.0.join("named").display().to_string();
        // It was only looked at under its new name.
        Shelf::open(&home, &new).unwrap();
        assert!(recall(&home, &new, "chat").is_empty() && move_copies(&all, &old, &new) && !move_copies(&all, &old, &new));
        let shelf = Shelf::open(&home, &new).unwrap();
        let mut answers = recall(&home, &new, "chat");
        let (now, files) = (shelf.take().unwrap(), answers[0].files.clone());
        assert_eq!(shelf.undo(&mut answers, false, &files, &now).unwrap().0, 1);
        assert_eq!(fs::read_to_string(p.0.join("named/a.txt")).unwrap(), "one\n");
        // Another folder's copies are not written over.
        fs::create_dir(p.0.join("work")).unwrap();
        Shelf::open(&home, &old).unwrap().put_by("team-1", &now).unwrap();
        assert!(!move_copies(&all, &new, &old) && recall(&home, &new, "chat").len() == 1);
    }

    #[test]
    fn git_never_comes_from_the_folder() {
        let p = Place::new();
        p.put("bin/git.exe", "");
        fs::create_dir(p.0.join("good")).unwrap();
        fs::write(p.0.join("good/git.exe"), "").unwrap();
        let work = p.0.join("work").canonicalize().unwrap();
        let find = |places: Vec<PathBuf>| find_git(places.into_iter(), &work);
        assert_eq!(find(vec!["".into(), ".".into(), "bin".into(), "\\bin".into(), p.0.join("work/bin"), p.0.join("good/../work/bin")]), None);
        assert_eq!(find(vec![p.0.join("work/bin"), p.0.join("good")]), Some(p.0.join("good/git.exe")));
    }

    #[test]
    fn what_is_not_covered_is_never_called_changed() {
        let p = Place::new();
        let file = |path: &str| p.0.join("work").join(path);
        p.put(".gitignore", "build/\n");
        p.put("build/old.o", "x");
        p.put("grown.bin", "small");
        p.put("lib/l.txt", "x");
        fs::create_dir(p.0.join("out")).unwrap();
        fs::write(p.0.join("out/o.txt"), "x").unwrap();
        assert!(quiet("cmd").args(["/c", "mklink", "/J"]).arg(file("link")).arg(p.0.join("out")).output().unwrap().status.success());
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let shelf = p.shelf();
        let before = shelf.take().unwrap();
        assert_eq!(before.files.keys().collect::<Vec<_>>(), [".gitignore", "grown.bin", "lib/l.txt"]);
        // The rules turn round, a file gets too large, and a folder a repository of its own.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        p.put(".gitignore", "*.log\n");
        fs::File::create(file("grown.bin")).unwrap().set_len(super::LARGE + 1).unwrap();
        fs::write(p.0.join("out/o.txt"), "y").unwrap();
        sh(&file("lib"), &["init", "-q"]);
        p.put("made.txt", "x");
        let after = shelf.take().unwrap();
        assert_eq!(told(&shelf.compare(&before, &after).unwrap()).iter().map(|c| c.0).collect::<Vec<_>>(), [".gitignore", "made.txt"]);
    }

    #[test]
    fn undo_leaves_what_it_has_no_copy_of() {
        let p = Place::new();
        for name in ["a", "b", "c", "d"] {
            p.put(name, "old");
        }
        let shelf = p.shelf();
        let mut answer = answered(&shelf, || for name in ["a", "b", "c", "d", "e"] { p.put(name, "new") });
        p.put("a", "by hand");
        fs::File::create(p.0.join("work/b")).unwrap().set_len(super::LARGE + 1).unwrap();
        p.put("d", "old");
        let shown = shelf.take().unwrap();
        assert_eq!(answer.files.iter().map(|c| shelf.state(&shown, c)).collect::<Vec<_>>(), [Now::Changed, Now::Uncovered, Now::Same, Now::Back, Now::Same]);
        // Changed while the dialog was open, and held by a program.
        p.put("c", "just now");
        let held = std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 1).open(p.0.join("work/e")).unwrap();
        let all = answer.open(false);
        let (count, left) = shelf.undo(from_mut(&mut answer), false, &all, &shown).unwrap();
        assert_eq!((count, left), (2, vec!["e (another program has it open)".into(), "b (there is no copy of what it is now)".into(), "c (it was changed just now)".into()]));
        assert_eq!([p.get("a"), p.get("c"), p.get("e")], [Some(b"old".to_vec()), Some(b"just now".to_vec()), Some(b"new".to_vec())]);
        drop(held);
        // What the person had written by hand comes back too.
        let (all, shown) = (answer.open(true), shelf.take().unwrap());
        assert_eq!(shelf.undo(from_mut(&mut answer), true, &all, &shown), Ok((2, vec![])));
        assert_eq!(p.get("a"), Some(b"by hand".to_vec()));
    }

    #[test]
    fn a_link_leads_nowhere() {
        let p = Place::new();
        p.put("dir/a", "old");
        let shelf = p.shelf();
        let mut answer = answered(&shelf, || p.put("dir/a", "new"));
        fs::rename(p.0.join("work/dir"), p.0.join("out")).unwrap();
        assert!(quiet("cmd").args(["/c", "mklink", "/J"]).arg(p.0.join("work").join("dir")).arg(p.0.join("out")).output().unwrap().status.success());
        let (all, shown) = (answer.open(false), shelf.take().unwrap());
        assert_eq!(shelf.undo(from_mut(&mut answer), false, &all, &shown).unwrap().0, 0);
        assert_eq!(fs::read(p.0.join("out/a")).unwrap(), b"new");
        assert!(["../x", "a/../../x", "C:/x", "/x", ""].iter().all(|path| shelf.place(path).is_none()));
    }

    #[test]
    fn a_name_in_other_letters_is_the_same_file() {
        let p = Place::new();
        p.put("Read.md", "old");
        let shelf = p.shelf();
        let answer = answered(&shelf, || {
            fs::rename(p.0.join("work/Read.md"), p.0.join("work/README.md")).unwrap();
            fs::rename(p.0.join("work/README.md"), p.0.join("work/read.md")).unwrap();
            p.put("read.md", "new");
        });
        assert_eq!(answer.files.iter().map(|c| (c.path.as_str(), c.old.is_empty(), c.new.is_empty())).collect::<Vec<_>>(), [("read.md", false, false)]);
    }

    #[test]
    fn old_copies_go_and_the_rest_still_works() {
        let p = Place::new();
        p.put("a", "0");
        let shelf = p.shelf();
        let text = |c: char| c.to_string().repeat(1000);
        let first = answered(&shelf, || p.put("a", text('1')));
        let before = shelf.take().unwrap();
        p.put("a", text('2'));
        let after = shelf.take().unwrap();
        let files = shelf.compare(&before, &after).unwrap();
        let mut second = shelf.answer("chat", "e2".into(), &before, &after, files);
        second.at += 2 * DAYS * 86_400;
        shelf.keep(&second);
        drop((before, after));
        shelf.tidy(now() + (DAYS + 1) * 86_400);
        assert_eq!(shelf.answers().iter().map(|a| a.entry.as_str()).collect::<Vec<_>>(), ["e2"]);
        assert!(shelf.patch(&Change { new: String::new(), ..first.files[0].clone() }).is_err());
        let (all, shown) = (second.open(false), shelf.take().unwrap());
        assert_eq!(shelf.undo(from_mut(&mut second), false, &all, &shown), Ok((1, vec![])));
        assert_eq!(p.get("a"), Some(text('1').into_bytes()));
        drop(shown);
        shelf.tidy(now() + 9 * DAYS * 86_400);
        assert!(!shelf.dir.exists());
    }

    #[test]
    fn lumas_own_files_and_big_folders_are_left_out() {
        let p = Place::new();
        p.put("a", "x");
        p.put("home/secret", "x");
        let shelf = Shelf::open(&p.0.join("work/home"), &p.work()).unwrap();
        assert_eq!(shelf.take().unwrap().files.keys().collect::<Vec<_>>(), ["a"]);
        for i in 0..16 {
            fs::File::create(p.0.join("work").join(format!("big{i}"))).unwrap().set_len(super::LARGE).unwrap();
        }
        assert_eq!(shelf.take().err().as_deref(), Some(super::BIG));
        assert!(Shelf::open(&p.0.join("home"), r"\\nowhere\share").err().is_some_and(|why| why.contains("another computer")));
    }

    #[test]
    fn jobs_on_a_folder_wait_for_each_other() {
        let log = std::sync::Mutex::new(vec![]);
        let (first, second) = (queued("C:/x", || log.lock().unwrap().push(1)), queued("c:/X", || log.lock().unwrap().push(2)));
        // Whoever is asked first, and also when one is given up.
        let third = queued("C:/x", || log.lock().unwrap().push(3));
        futures::executor::block_on(async { futures::join!(third, second, first) });
        drop(queued("C:/x", || ()));
        futures::executor::block_on(queued("C:/x", || log.lock().unwrap().push(4)));
        assert_eq!(*log.lock().unwrap(), [1, 2, 3, 4]);
    }

    #[test]
    fn folders_that_touch_are_known() {
        assert!(overlap(r"C:\a", "c:/A/b") && overlap(r"C:\a\b\", r"C:\a") && !overlap(r"C:\a", r"C:\ab"));
        assert!(within(Path::new(r"C:\a\b.txt"), Path::new(r"c:\A")) && !within(Path::new(r"C:\ab"), Path::new(r"C:\a")));
    }

    #[test]
    fn a_file_that_is_being_written_is_never_half_in_a_copy() {
        let p = Place::new();
        for name in ["slow", "log", "db"] {
            p.put(name, "");
        }
        let shelf = p.shelf();
        let open = |name: &str| fs::OpenOptions::new().write(true).open(p.0.join("work").join(name)).unwrap();
        let (mut slow, mut log, mut db) = (open("slow"), open("log"), open("db"));
        slow.write_all(b"half").unwrap();
        db.write_all(b"page").unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let copy = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(30));
                slow.write_all(b" and whole").unwrap();
                drop(slow);
            });
            s.spawn(|| while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                log.write_all(b"line\n").unwrap();
                // A sleep can last long on a busy computer, and then the file does keep still.
                std::thread::yield_now();
            });
            let copy = shelf.take().unwrap();
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            copy
        });
        let has = |name: &str| shelf.patch(&Change { path: name.into(), new: copy.files[name].1.clone(), ..Default::default() }).unwrap();
        assert!(has("slow").contains("+half and whole") && has("db").contains("+page"));
        // This one never kept still, so nothing is said about it.
        assert!(copy.covers_not("log") && !copy.files.contains_key("log"));
        // The other is open to write yet. Its date may not tell when that happens, so it is read again each time.
        std::io::Seek::rewind(&mut db).unwrap();
        db.write_all(b"PAGE").unwrap();
        assert!(copy.files["db"].0 == [0; 3] && shelf.take().unwrap().files["db"].1 != copy.files["db"].1);
        // Waiting has an end, however many there are.
        let mut patience = std::time::Duration::from_millis(1);
        let begun = std::time::Instant::now();
        assert!(whole(&p.0.join("work/db"), &mut patience).is_some() && patience.is_zero() && begun.elapsed() < PATIENCE);
    }

    #[test]
    fn a_date_that_did_not_change_is_not_trusted_too_early() {
        let p = Place::new();
        let file = p.0.join("work/a");
        p.put("a", "one");
        let shelf = p.shelf();
        let first = shelf.take().unwrap();
        // In the same moment, and as long as before.
        let date = fs::metadata(&file).unwrap().modified().unwrap();
        p.put("a", "two");
        fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(date).unwrap();
        let second = shelf.take().unwrap();
        assert_eq!(told(&shelf.compare(&first, &second).unwrap()), [("a", false, false, Some((1, 1)))]);
    }

    #[test]
    fn undo_reads_the_file_and_does_not_believe_its_date() {
        let p = Place::new();
        let file = p.0.join("work/a");
        p.put("a", "one");
        let shelf = p.shelf();
        let mut answer = answered(&shelf, || p.put("a", "two"));
        age(&file);
        let date = fs::metadata(&file).unwrap().modified().unwrap();
        let shown = shelf.take().unwrap();
        // Some program writes and sets the old date again, so every copy seems to be right.
        p.put("a", "six");
        fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(date).unwrap();
        assert_eq!(shelf.take().unwrap().files, shown.files);
        let all = answer.open(false);
        assert_eq!(shelf.undo(from_mut(&mut answer), false, &all, &shown), Ok((0, vec!["a (it was changed just now)".into()])));
        assert_eq!(p.get("a"), Some(b"six".to_vec()));
        assert_eq!(fs::read_dir(p.0.join("work")).unwrap().count(), 1);
    }

    #[test]
    fn nobody_can_write_between_the_last_look_and_the_change() {
        let p = Place::new();
        let file = p.0.join("work/a");
        p.put("a", "one");
        let held = still(&file, Some(b"one")).unwrap();
        assert!(fs::write(&file, "new").is_err());
        drop(held);
        fs::write(&file, "new").unwrap();
        assert!([Some(&b"one"[..]), Some(b"new and more"), None].iter().all(|copied| still(&file, *copied).is_err()));
        // A program that has it open to write may have more in mind.
        let open = fs::OpenOptions::new().write(true).open(&file).unwrap();
        assert_eq!(still(&file, Some(b"new")).unwrap_err(), "another program has it open");
        drop(open);
        // Where nothing was, nobody can put something meanwhile.
        fs::remove_file(&file).unwrap();
        let held = still(&file, None).unwrap();
        assert!(fs::OpenOptions::new().write(true).create_new(true).open(&file).is_err());
        drop(held);
    }

    #[test]
    fn a_folder_that_became_too_big_can_still_be_put_back() {
        let p = Place::new();
        p.put("a", "one");
        p.put("b", "one");
        let shelf = p.shelf();
        assert!(shelf.fits().is_ok());
        let before = shelf.take().unwrap();
        p.put("a", "two");
        p.remove("b");
        p.put("c", "new");
        for i in 0..16 {
            fs::File::create(p.0.join("work").join(format!("big{i}"))).unwrap().set_len(super::LARGE).unwrap();
        }
        assert_eq!((shelf.take().err(), shelf.fits()), (Some(super::BIG.to_string()), Err(super::BIG.into())));
        let after = shelf.after(&before).unwrap();
        let files = shelf.compare(&before, &after).unwrap();
        assert!(after.part && !before.part);
        assert_eq!(told(&files), [("a", false, false, Some((1, 1))), ("b", false, true, Some((0, 1)))]);
        let mut answer = shelf.answer("chat", "e1".into(), &before, &after, files.clone());
        let shown = shelf.around(&files).unwrap();
        assert_eq!(shelf.undo(from_mut(&mut answer), false, &files, &shown), Ok((2, vec![])));
        assert_eq!((p.get("a"), p.get("b")), (Some(b"one".to_vec()), Some(b"one".to_vec())));
        // The copy of a part is not taken for one of the whole folder later.
        for i in 0..16 {
            p.remove(&format!("big{i}"));
        }
        assert_eq!(shelf.take().unwrap().files.keys().collect::<Vec<_>>(), ["a", "b", "c"]);
    }

    #[test]
    fn many_files_are_counted_at_once() {
        let p = Place::new();
        for i in 0..300 {
            p.put(&format!("d/{i}.txt"), "one\n");
        }
        p.put("old", "a\nb\n");
        let shelf = p.shelf();
        let mut found = answered(&shelf, || {
            (0..300).for_each(|i| p.put(&format!("d/{i}.txt"), "one\ntwo\n"));
            p.put("bin", [0u8, 1]);
            p.put("new", "x\n");
            p.remove("old");
        });
        let known: Vec<_> = found.files.iter().map(|c| c.lines).collect();
        found.files.iter_mut().for_each(|c| c.lines = None);
        // How long one takes says how busy this computer is.
        let begun = std::time::Instant::now();
        shelf.count(&mut [found.files[0].clone()]);
        let (one, begun) = (begun.elapsed(), std::time::Instant::now());
        shelf.count(&mut found.files);
        assert_eq!(found.files.iter().map(|c| c.lines).collect::<Vec<_>>(), known);
        assert!(known.len() == 303 && known.iter().filter(|l| l.is_none()).count() == 1);
        assert!(begun.elapsed() < one * 60, "{:?}, and one alone {one:?}", begun.elapsed());
    }

    #[test]
    fn what_came_after_the_work_is_known_also_with_an_old_date() {
        let p = Place::new();
        let file = |name: &str| p.0.join("work").join(name);
        p.put("a", "1");
        let shelf = p.shelf();
        let before = shelf.take().unwrap();
        p.put("a", "2");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let end = super::tick();
        std::thread::sleep(std::time::Duration::from_millis(50));
        // Copied in by hand, it has the date of its last change.
        p.put("copied", "x");
        age(&file("copied"));
        p.put("hand", "x");
        let files = shelf.compare(&before, &shelf.take().unwrap()).unwrap();
        assert_eq!((files.len(), shelf.since(&files, end)), (3, vec!["copied".to_string(), "hand".into()]));
    }

    #[test]
    fn what_is_not_in_a_copy_is_named() {
        let p = Place::new();
        p.put(".gitignore", ".env\n");
        p.put(".env", "x");
        p.put("Seen.txt", "x");
        p.put("lib/x.rs", "x");
        sh(&p.0.join("work/lib"), &["init", "-q"]);
        let shelf = p.shelf();
        assert_eq!(shelf.fits(), Ok(vec!["lib".to_string()]));
        let copy = shelf.take().unwrap();
        assert_eq!(copy.apart().into_iter().collect::<Vec<_>>(), ["lib"]);
        let wrote = [".env", "seen.txt", "lib/x.rs", "gone.txt"].map(String::from).into();
        assert_eq!(shelf.uncopied(&copy, &wrote).into_iter().collect::<Vec<_>>(), [".env", "lib/x.rs"]);
    }

    #[test]
    fn a_file_too_large_for_a_copy_is_named() {
        let p = Place::new();
        let size = |name: &str, more: u64| fs::File::create(p.0.join("work").join(name)).unwrap().set_len(super::LARGE + more).unwrap();
        size("same", 1);
        size("other", 1);
        let shelf = p.shelf();
        let before = shelf.take().unwrap();
        size("other", 2);
        size("new", 1);
        let after = shelf.take().unwrap();
        assert!(shelf.compare(&before, &after).unwrap().is_empty());
        assert_eq!(before.too_large(&after), ["new", "other"]);
    }

    /// A swarm in the person's list.
    fn list(p: &Place, swarm: &str) -> PathBuf {
        let file = p.0.join("home/swarms").join(format!("{swarm}.json"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "{}").unwrap();
        file
    }

    #[test]
    fn a_first_copy_outlasts_a_restart() {
        let p = Place::new();
        p.put("a", "one");
        let shelf = p.shelf();
        shelf.put_by("team-1", &shelf.take().unwrap()).unwrap();
        shelf.put_by("team-2", &shelf.take().unwrap()).unwrap();
        let listed = list(&p, "team-1");
        p.put("a", "two");
        // Other copies follow, the window closes, and it tidies when it starts again.
        drop(shelf.take().unwrap());
        shelf.tidy(now() + (DAYS - 1) * 86_400);
        assert!(shelf.was_by("team-2").is_none());
        let before = shelf.was_by("team-1").unwrap();
        assert_eq!(told(&shelf.compare(&before, &shelf.take().unwrap()).unwrap()), [("a", false, false, Some((1, 1)))]);
        // In use it stays, whatever the list says.
        fs::remove_file(listed).unwrap();
        shelf.tidy(now());
        assert!(shelf.was_by("team-1").is_some());
        drop(before);
        shelf.tidy(now());
        assert!(shelf.was_by("team-1").is_none());
        // One whose copy is gone is not taken for a copy of an empty folder.
        shelf.put_by("team-3", &Copy::default()).unwrap();
        assert!(shelf.was_by("team-3").is_none());
    }

    #[test]
    fn what_a_swarm_did_is_kept_as_long_as_it_is_listed() {
        let p = Place::new();
        p.put("a", "0");
        let shelf = p.shelf();
        let done = |chat: &str, text: &str| {
            let before = shelf.take().unwrap();
            p.put("a", text);
            let after = shelf.take().unwrap();
            let files = shelf.compare(&before, &after).unwrap();
            let mut answer = shelf.answer(chat, "round".into(), &before, &after, files);
            // More than all chats may add, and one after the other.
            answer.added = 2 * super::ADDED;
            answer.at += text.parse::<u64>().unwrap();
            shelf.keep(&answer);
            answer
        };
        let listed = list(&p, "team-1");
        let swarm = done("team-1", "1");
        done("one", "2");
        done("two", "3");
        let chats = |at: u64| {
            let free = shelf.tidy(at);
            // In which order they are kept depends on how fast they came.
            (shelf.answers().iter().map(|a| a.chat.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>(), free)
        };
        // The newest of the chats stays, and the swarm's does whatever the others take.
        assert_eq!(chats(now()), (vec!["team-1".into(), "two".into()], false));
        assert!(shelf.patch(&swarm.files[0]).unwrap().contains("+1"));
        fs::remove_file(listed).unwrap();
        assert_eq!(chats(now()), (vec!["two".into()], true));
        assert!(shelf.patch(&swarm.files[0]).is_err());
        list(&p, "team-1");
        done("team-1", "4");
        assert_eq!(chats(now() + (DAYS + 1) * 86_400), (vec![], true));
        assert!(!shelf.dir.exists());
    }

    #[test]
    fn copies_that_may_not_go_push_out_no_others() {
        let (gb, hour) = (1024 * MB, 3600);
        let at = |hours: u64| filetime(now() - hours * hour);
        let gone = |all: &[(u64, u64, bool)]| over(all, filetime(now()));
        assert_eq!(gone(&[(at(1), 3 * gb, false), (at(2), MB, true), (at(100), MB, true)]), [0; 0]);
        // The one that was not used for longest goes, wherever it stands.
        assert_eq!(gone(&[(at(30), gb, true), (at(90), gb, true), (at(60), gb, true)]), [1]);
        assert_eq!(gone(&[(at(1), gb, true), (at(20), gb, true), (at(5), gb, true)]), [0; 0]);
        assert_eq!(gone(&[(at(1), 3 * gb, true), (at(30), MB, true)]), [1]);
    }

    #[test]
    fn a_folder_that_was_too_big_is_left_alone_for_an_hour() {
        let from = SystemTime::now();
        let after = |walk: Walk, minutes: u64, ignores: Option<u64>| spared(walk, from + Duration::from_secs(minutes * 60), || ignores.map(|m| from + Duration::from_secs(m * 60)));
        let big = Walk::Big(from);
        assert_eq!([after(big, 1, None), after(big, 1, Some(0)), after(big, 59, None)], [Some(BIG); 3]);
        assert_eq!([after(big, AGAIN.as_secs() / 60, None), after(big, 2, Some(1))], [None; 2]);
        // One that has only just begun is waited for, as others that work in the same folder are.
        assert_eq!([0, 1, 90].map(|minutes| after(Walk::Going(from), minutes, None)), [None, Some(STILL), None]);
    }

    #[test]
    fn a_folder_known_to_be_too_big_is_not_gone_through_whatever_its_path_looks_like() {
        let p = Place::new();
        p.put("a", "1");
        let walk = |how: Result<(), String>| super::gone_through(&p.work(), || how);
        // What else went wrong may go well the next time.
        assert!(walk(Err("Git ended.".into())).is_err() && walk(Ok(())).is_ok() && walk(Ok(())).is_ok());
        assert_eq!(walk(Err(BIG.into())), Err(BIG.into()));
        // Nobody goes through it again, whether the message waited for the one before it or not.
        assert_eq!(super::gone_through(&p.work(), || -> Result<(), String> { unreachable!() }), Err(BIG.into()));
        assert_eq!(futures::executor::block_on(super::before(&p.work())).err().unwrap(), BIG);
        assert_eq!(futures::executor::block_on(super::before(&format!("{}\\", p.work().to_uppercase()))).err().unwrap(), BIG);
    }

    #[test]
    fn what_was_put_back_over_several_answers_comes_again() {
        let p = Place::new();
        for name in ["a", "b"] {
            p.put(name, "1");
        }
        let shelf = p.shelf();
        let first = answered_to(&shelf, "e1", || p.put("a", "2"));
        let second = answered_to(&shelf, "e2", || for name in ["a", "b"] { p.put(name, "3") });
        let mut all = [first, second];
        let undo = |all: &mut [Answer; 2]| {
            let files = together(&all.each_ref());
            shelf.undo(all, false, &files, &shelf.take().unwrap())
        };
        assert_eq!(undo(&mut all), Ok((2, vec![])));
        let back = put_back(&all.each_ref());
        assert_eq!(shelf.undo(&mut all, true, &back, &shelf.take().unwrap()), Ok((2, vec![])));
        assert_eq!((p.get("a"), p.get("b")), (Some(b"3".to_vec()), Some(b"3".to_vec())));
        assert!(all.iter().all(|a| a.back.is_empty()) && together(&all.each_ref()).len() == 2);
        // Put back, done again, and put back again: only the last time counts.
        undo(&mut all).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let third = answered_to(&shelf, "e3", || p.put("a", "4"));
        let mut three = all.to_vec();
        three.push(third);
        let picked = together(&three.iter().collect::<Vec<_>>());
        shelf.undo(&mut three, false, &picked, &shelf.take().unwrap()).unwrap();
        let back = put_back(&three.iter().collect::<Vec<_>>());
        assert_eq!(back.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        shelf.undo(&mut three, true, &back[..1], &shelf.take().unwrap()).unwrap();
        assert_eq!(p.get("a"), Some(b"4".to_vec()));
    }

    #[test]
    fn lists_that_cannot_be_read_are_left_alone() {
        let p = Place::new();
        p.put("a", "1");
        let shelf = p.shelf();
        let first = answered_to(&shelf, "e1", || p.put("a", "2"));
        let held = fs::OpenOptions::new().read(true).write(true).share_mode(0).open(shelf.dir.join("answers.json")).unwrap();
        let second = answered_to(&shelf, "e2", || p.put("a", "3"));
        assert!(second.files.len() == 1 && !shelf.tidy(now() + 9 * DAYS * 86_400));
        drop(held);
        assert_eq!(shelf.answers(), [first]);
    }

    #[test]
    fn a_damaged_list_takes_no_copies_along() {
        let p = Place::new();
        p.put("a", "1");
        let shelf = p.shelf();
        let first = answered_to(&shelf, "e1", || p.put("a", "2"));
        fs::write(shelf.dir.join("answers.json"), [0; 300]).unwrap();
        let second = answered_to(&shelf, "e2", || p.put("a", "3"));
        assert_eq!(shelf.answers(), [second]);
        assert!(shelf.dir.join(super::BROKEN).exists() && !shelf.tidy(now()) && first.copies.iter().all(|name| shelf.has(name)));
        // After two weeks nobody could have used them any more.
        shelf.tidy(now() + (DAYS + 1) * 86_400);
        assert!(!shelf.dir.join(super::BROKEN).exists());
    }

    #[test]
    fn copies_that_got_lost_do_not_stop_the_next_ones() {
        let p = Place::new();
        p.put("a", "1");
        p.put("b", "1");
        ["a", "b"].iter().for_each(|name| age(&p.0.join("work").join(name)));
        let shelf = p.shelf();
        shelf.take().unwrap();
        for lost in ["objects", "refs/luma"] {
            fs::remove_dir_all(shelf.dir.join(lost)).unwrap();
            fs::create_dir_all(shelf.dir.join(lost)).unwrap();
        }
        assert_eq!(told(&answered(&shelf, || p.put("a", "2")).files), [("a", false, false, Some((1, 1)))]);
    }

    #[test]
    fn a_copy_in_use_is_held() {
        let p = Place::new();
        p.put("a", "x");
        let shelf = p.shelf();
        let copy: Copy = shelf.take().unwrap();
        p.put("a", "y");
        let later = shelf.take().unwrap();
        shelf.tidy(now());
        assert_eq!(shelf.compare(&copy, &later).unwrap().len(), 1);
    }
}
