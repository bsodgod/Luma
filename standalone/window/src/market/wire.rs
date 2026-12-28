//! What talks to skills.sh and GitHub, and the only part that does. Node sends the requests (`fetch.mjs`) and compares each
//! file with the sum that GitHub's list has for it. Here is decided what is asked for, and what is known already. Whether
//! a thing is any good is not judged here.
//!
//! All that is written lies in `market\lists`: lists, lists of files, and until when a server wants a pause.

mod address;
mod license;
mod memory;
mod newest;
mod open;
mod place;

pub use address::address;
pub(super) use address::{is_commit, is_repo};
pub(super) use license::license;

use super::{Maker, Newest, Opened, Pack, Reply, Row, Rows, Site, Trouble, Via, Want, What, known, now, plain, test_store};
use crate::link::Link;
use crate::{Luma, hub, keep, quick};
use futures::channel::oneshot;
use futures::future::{Either, ready, select};
use futures::{FutureExt as _, StreamExt as _};
use gpui_kit::*;
use memory::{About, Memory};
use place::Tree;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA1_ALG_HANDLE, BCryptHash};

/// A Node that says nothing for so long is ended. Each request has a shorter time of its own.
const SILENT: Duration = Duration::from_secs(180);
/// A pause that ends later than this was read by a wrong clock. GitHub counts by the hour.
const LONGEST: u64 = 70 * 60;
/// So many lists of files stay on the disk. A long one has some megabytes.
const TREES: usize = 40;

pub struct Wire {
    /// Node, and the task that hears it. Nobody else may hold the link: whoever asks a Node that ended is only told so when
    /// the link is dropped.
    node: Option<(Link, Task<()>)>,
    heard: Instant,
    /// The search and the opening that run. A new one takes the place of the one before.
    seeks: Option<Going>,
    opens: Option<Going>,
    step: Option<(usize, usize)>,
    /// None: it was not read from the disk yet.
    pause: Option<Pause>,
    memory: Memory,
    /// These two are kept as long as Luma runs. What a search found, by its words in small letters.
    found: HashMap<String, Rows>,
    pub(super) lists: HashMap<&'static str, Rows>,
}

impl Wire {
    pub fn new(_: &mut Window, _: &mut Context<Luma>) -> Self {
        Self { node: None, heard: Instant::now(), seeks: None, opens: None, step: None, pause: None, memory: Memory::default(), found: HashMap::new(), lists: HashMap::new() }
    }

    fn slot(&mut self, slot: Slot) -> Option<&mut Option<Going>> {
        match slot {
            Slot::Seek => Some(&mut self.seeks),
            Slot::Open => Some(&mut self.opens),
            Slot::Rest | Slot::Last => None,
        }
    }

    /// Ends what runs there. Node is told, so that it loads nothing that nobody waits for.
    fn halt(&mut self, slot: Slot) {
        let going = self.slot(slot).and_then(Option::take);
        if let (Some(id), Some((link, _))) = (going.and_then(|g| g.id), &self.node) {
            link.send(&json!({ "op": "stop", "what": id }));
        }
        if slot == Slot::Open {
            self.step = None;
        }
    }
}

/// A search or an opening.
struct Going {
    _task: Task<()>,
    /// What Node knows it by at the moment.
    id: Option<String>,
}

/// Who wants something.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Slot {
    Seek,
    Open,
    /// Lists. Nobody stops them.
    Rest,
    /// The look for newer versions. It lets all others go first.
    Last,
}

/// Until when nothing is sent, in seconds since 1970. GitHub's files are on another server than its lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Pause {
    skills: u64,
    github: u64,
    files: u64,
}

impl Pause {
    /// Which of the servers a wish goes to, and until when that one has to be left alone.
    fn of(&mut self, op: &str) -> (Site, &mut u64) {
        match op {
            "search" => (Site::Skills, &mut self.skills),
            "files" => (Site::GitHub, &mut self.files),
            _ => (Site::GitHub, &mut self.github),
        }
    }

    /// Whether a pause goes on. One that is too long comes from a clock that was wrong.
    fn holds(until: u64, now: u64) -> bool {
        (now + 1..=now + LONGEST).contains(&until)
    }

    /// Takes over what Node said, and tells whether that was new.
    fn heed(&mut self, said: &Value) -> bool {
        let before = *self;
        for (name, until) in [("skills", &mut self.skills), ("github", &mut self.github), ("files", &mut self.files)] {
            *until = said[name].as_u64().unwrap_or(*until);
        }
        *self != before
    }

    fn file() -> PathBuf {
        lists().join("pause.json")
    }
}

/// Where the lists are kept. The floor made this folder, and models must not change it.
pub(super) fn lists() -> PathBuf {
    hub::home().join("market").join("lists")
}

/// Throws away the lists of files that were written first. Each can be loaded again.
fn thin(folder: &Path, most: usize) {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("tree-"));
    let mut all: Vec<_> = files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    all.sort();
    for (_, file) in &all[..all.len().saturating_sub(most)] {
        let _ = std::fs::remove_file(file);
    }
}

/// The sum that Git gives a file, or "" if Windows could not work it out. So it must not be compared with a sum that is "".
pub(super) fn git_sum(bytes: &[u8]) -> String {
    let all = [format!("blob {}\0", bytes.len()).as_bytes(), bytes].concat();
    let mut out = [0; 20];
    // SAFETY: both buffers are as long as said. There is no secret, and the handle is one Windows always has.
    let status = unsafe { BCryptHash(BCRYPT_SHA1_ALG_HANDLE, std::ptr::null(), 0, all.as_ptr(), all.len() as u32, out.as_mut_ptr(), 20) };
    if status == 0 { crate::phone::gate::hex(&out) } else { String::new() }
}

/// Why Node has no answer, in the words of the page.
fn trouble(answer: &Value, until: u64) -> Trouble {
    let site = if answer["site"] == "skills" { Site::Skills } else { Site::GitHub };
    match answer["why"].as_str().unwrap_or_default() {
        "offline" => Trouble::Offline(site),
        "busy" => Trouble::Busy(site, until),
        "gone" => Trouble::Gone,
        "differs" => Trouble::Differs(answer["file"].as_str().unwrap_or("A file").into()),
        "large" => Trouble::TooLarge(String::new()),
        "elsewhere" => Trouble::Elsewhere,
        "old" => Trouble::NoNode,
        _ => Trouble::Strange(site),
    }
}

/// Sends one wish to Node, and starts it if need be.
fn send(luma: &mut Luma, slot: Slot, mut wish: Value, cx: &mut Context<Luma>) -> Result<oneshot::Receiver<Value>, Trouble> {
    let wire = &mut luma.parts.market.wire;
    let pause = wire.pause.get_or_insert_with(|| std::fs::read(Pause::file()).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default());
    let (site, until) = pause.of(wish["op"].as_str().unwrap_or_default());
    if Pause::holds(*until, now()) {
        return Err(Trouble::Busy(site, *until));
    }
    // Node knows nothing of the proxy that keeps a build for tests off the internet.
    if cfg!(any(test, feature = "driver")) && test_store().is_none() {
        return Err(Trouble::Offline(site));
    }
    if wire.node.is_none() {
        wire.node = Some(start(cx)?);
        wire.heard = Instant::now();
    }
    let Some((link, _)) = &wire.node else { return Err(Trouble::Ended) };
    if slot == Slot::Last {
        wish["last"] = true.into();
    }
    let (id, answer) = link.call(wish);
    if slot == Slot::Open {
        wire.step = None;
    }
    if let Some(Some(going)) = wire.slot(slot) {
        going.id = Some(id);
    }
    Ok(answer)
}

/// Starts Node with the script. It ends with this window.
fn start(cx: &mut Context<Luma>) -> Result<(Link, Task<()>), Trouble> {
    let node = hub::node().map_err(|_| Trouble::NoNode)?;
    let failed = |e: std::io::Error| Trouble::Other(format!("What loads things could not be started: {e}"));
    let script = hub::home().join("fetch.mjs");
    hub::put(&script, include_bytes!("fetch.mjs")).map_err(failed)?;
    let mut command = Command::new(node);
    command.arg(script).args(test_store().map(|store| store.trim_end_matches('/').to_string())).current_dir(hub::home());
    let (link, mut lines) = Link::start(command, &hub::home().join("fetch.log"), true).map_err(failed)?;
    let hears = cx.spawn(async move |this, cx| {
        while let Some(line) = lines.next().await {
            let _ = this.update(cx, |this, cx| {
                let wire = &mut this.parts.market.wire;
                wire.heard = Instant::now();
                let ours = wire.opens.as_ref().is_some_and(|going| going.id.is_some() && going.id.as_deref() == line["step"].as_str());
                if let (true, Some(at), Some(of)) = (ours, line["at"].as_u64(), line["of"].as_u64()) {
                    wire.step = Some((at as usize, of as usize));
                    cx.notify();
                }
            });
        }
        // It ended. All who wait learn it now, and the next wish starts it anew.
        let _ = this.update(cx, |this, _| this.parts.market.wire.node = None);
    });
    Ok((link, hears))
}

/// Something that takes several requests, and what it needs for them.
pub(super) struct Errand {
    luma: WeakEntity<Luma>,
    cx: AsyncApp,
    slot: Slot,
    /// What could not be had. A look for newer versions wants the same for each thing of a repository.
    failed: HashMap<String, Trouble>,
}

impl Errand {
    fn with<T>(&mut self, act: impl FnOnce(&mut Luma, &mut Context<Luma>) -> T) -> Result<T, Trouble> {
        self.luma.update(&mut self.cx, act).map_err(|_| Trouble::Ended)
    }

    pub fn wire<T>(&mut self, act: impl FnOnce(&mut Wire) -> T) -> Result<T, Trouble> {
        self.with(|luma, _| act(&mut luma.parts.market.wire))
    }

    /// What takes longer than a frame, away from the window.
    pub fn behind<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> Task<T> {
        self.cx.background_executor().spawn(async move { work() })
    }

    async fn ask(&mut self, wish: Value) -> Result<Value, Trouble> {
        let key = wish.to_string();
        if let Some(trouble) = self.failed.get(&key) {
            return Err(trouble.clone());
        }
        let answer = self.answer(wish).await;
        if let Err(trouble) = &answer {
            self.failed.insert(key, trouble.clone());
        }
        answer
    }

    /// One wish and its answer.
    async fn answer(&mut self, wish: Value) -> Result<Value, Trouble> {
        let (slot, op, begun) = (self.slot, wish["op"].as_str().unwrap_or_default().to_string(), Instant::now());
        let mut waits = self.with(|luma, cx| send(luma, slot, wish, cx))??;
        let answer = loop {
            let silent = self.wire(|wire| wire.heard.max(begun).elapsed())?;
            let Some(left) = SILENT.checked_sub(silent) else {
                self.wire(|wire| wire.node.take().map(|(link, _)| link.end()))?;
                return Err(Trouble::Ended);
            };
            match select(waits, self.cx.background_executor().timer(left)).await {
                Either::Left((answer, _)) => break answer.map_err(|_| Trouble::Ended)?,
                Either::Right((_, still)) => waits = still,
            }
        };
        let pause = self.wire(|wire| {
            wire.heard = Instant::now();
            let pause = wire.pause.get_or_insert_default();
            (pause.heed(&answer["pause"]), *pause)
        })?;
        if pause.0 && let Ok(text) = serde_json::to_vec(&pause.1) {
            // If it cannot be written, the pause holds until Luma ends.
            let _ = self.behind(move || keep::write(&Pause::file(), &text)).await;
        }
        let mut pause = pause.1;
        if answer["ok"] == true { Ok(answer) } else { Err(trouble(&answer, *pause.of(&op).1)) }
    }

    /// The files of a repository at a commit, a branch, or HEAD. A list that was loaded once never changes.
    async fn tree(&mut self, repo: &str, at: &str) -> Result<Tree, Trouble> {
        if !is_repo(repo) {
            return Err(Trouble::Gone);
        }
        let (small, fixed) = (repo.to_lowercase(), is_commit(at));
        let place = move |commit: &str| lists().join(format!("tree-{}-{commit}.json", small.replace('/', "-")));
        let commit = if fixed { Some(at.to_string()) } else { self.wire(|wire| wire.memory.head(repo, at, Instant::now()))? };
        if let Some(commit) = commit {
            let file = place(&commit);
            let kept = self.behind(move || Tree::read(&serde_json::from_slice(&std::fs::read(file).ok()?).ok()?).filter(|tree| tree.commit == commit)).await;
            if let Some(tree) = kept {
                return Ok(tree);
            }
        }
        let mut said = self.ask(json!({ "op": "tree", "repo": repo, "commit": at })).await?;
        let tree = self.behind(move || {
            let tree = Tree::read(&said)?;
            said.as_object_mut()?.retain(|key, _| ["commit", "cut", "moved", "entries"].contains(&key.as_str()));
            if is_commit(&tree.commit) {
                // Without it the list is only asked for again.
                let _ = keep::write(&place(&tree.commit), said.to_string().as_bytes());
                thin(&lists(), TREES);
            }
            Some(tree)
        }).await.ok_or(Trouble::Strange(Site::GitHub))?;
        if !fixed {
            self.wire(|wire| wire.memory.heads(repo, at, &tree.commit, Instant::now()))?;
        }
        Ok(tree)
    }

    async fn about(&mut self, repo: &str) -> Result<About, Trouble> {
        if let Some(about) = self.wire(|wire| wire.memory.about(repo, Instant::now()))? {
            return Ok(about);
        }
        let said = self.ask(json!({ "op": "repo", "repo": repo })).await?;
        let read = || Some(About { number: said["number"].as_u64()?, full: said["full"].as_str()?.into(), born: said["born"].as_u64()?, license: said["license"].as_str().map(String::from) });
        let about = read().ok_or(Trouble::Strange(Site::GitHub))?;
        self.wire(|wire| wire.memory.tells(repo, about.clone(), Instant::now()))?;
        Ok(about)
    }

    /// Whether this commit is the one that the maker gives out now.
    async fn own(&mut self, repo: &str, commit: &str) -> Result<bool, Trouble> {
        if let Some(own) = self.wire(|wire| wire.memory.own(repo, commit, Instant::now()))? {
            return Ok(own);
        }
        let own = self.ask(json!({ "op": "own", "repo": repo, "commit": commit })).await?["own"] == true;
        self.wire(|wire| wire.memory.owns(repo, commit, own, Instant::now()))?;
        Ok(own)
    }

    /// Files by their path in the repository, sum and size, in the same order. One that is `spare` can be missing.
    pub async fn files(&mut self, repo: &str, commit: &str, files: &[Wanted]) -> Result<Vec<Option<Vec<u8>>>, Trouble> {
        let list: Vec<_> = files.iter().map(|f| json!([f.path, f.sha, f.size, f.spare])).collect();
        let (said, n) = (self.ask(json!({ "op": "files", "repo": repo, "commit": commit, "files": list })).await?, files.len());
        let read = move || {
            let all: Vec<_> = said["files"].as_array()?.iter().map(|f| if f[1].is_null() { Some(None) } else { crate::link::decode(f[1].as_str()?).map(Some) }).collect::<Option<_>>()?;
            (all.len() == n).then_some(all)
        };
        self.behind(read).await.ok_or(Trouble::Strange(Site::GitHub))
    }
}

/// A file that is to be loaded.
pub(super) struct Wanted {
    pub path: String,
    pub sha: String,
    pub size: Option<u64>,
    pub spare: bool,
}

/// Does it beside the window, and answers when it is done. Whoever waits for it may go away.
pub(super) fn run<T: 'static, F: Future<Output = Result<T, Trouble>> + 'static>(luma: &mut Luma, slot: Slot, cx: &mut Context<Luma>, work: impl FnOnce(Errand) -> F + 'static) -> Reply<T> {
    luma.parts.market.wire.halt(slot);
    let (tell, told) = oneshot::channel();
    let task = cx.spawn(async move |this, cx| {
        let done = work(Errand { luma: this.clone(), cx: cx.clone(), slot, failed: HashMap::new() }).await;
        let _ = this.update(cx, |this, cx| {
            let wire = &mut this.parts.market.wire;
            if let Some(going) = wire.slot(slot) {
                *going = None;
            }
            if slot == Slot::Open {
                wire.step = None;
            }
            cx.notify();
        });
        let _ = tell.send(done);
    });
    match luma.parts.market.wire.slot(slot) {
        Some(going) => *going = Some(Going { _task: task, id: None }),
        None => task.detach(),
    }
    // Another one took its place, or nobody wanted it any more.
    async move { told.await.unwrap_or_else(|_| Err(Trouble::Other("Loading was stopped.".into()))) }.boxed_local()
}

/// Whether there is a key among the words, such as one that somebody copied last.
fn is_key(words: &str) -> bool {
    let mixed = |run: &str| run.len() >= 16 && run.contains(|c: char| c.is_ascii_digit()) && run.contains(|c: char| c.is_ascii_alphabetic());
    quick::secret(words) || words.split(|c: char| !c.is_ascii_alphanumeric()).any(mixed)
}

/// The rows of a search as the page shows them. Those of blocked makers are counted, copies and names with letters that
/// nobody sees are left out. How often something was installed says nothing, so it only helps to find the copies: one has
/// the name and the number of another row. That of a maker whom Luma knows is never the copy, wherever it stands.
fn rows(said: &Value, lists: &HashMap<&'static str, Rows>) -> Option<Rows> {
    let mut found = Rows::default();
    let all: Vec<_> = said["rows"].as_array()?.iter().map(|row| Some((row, row["repo"].as_str()?, row["skill"].as_str()?, row["name"].as_str()?))).collect::<Option<_>>()?;
    let makers: Vec<_> = all.iter().map(|(_, repo, ..)| known::maker(repo)).collect();
    let trusted = |maker: Maker| matches!(maker, Maker::Known | Maker::Community);
    for (at, &(row, repo, skill, name)) in all.iter().enumerate() {
        let maker = makers[at];
        if maker == Maker::Blocked {
            found.left += 1;
            continue;
        }
        let twin = |(other, (more, .., same)): (usize, &(&Value, &str, &str, &str))| *same == name && more["installs"] == row["installs"] && (other < at || trusted(makers[other]));
        let copy = !trusted(maker) && (row["twin"] == true || all.iter().enumerate().any(twin));
        if copy || plain::hidden_in(&format!("{name}{skill}")) {
            continue;
        }
        let listed = lists.values().flat_map(|l| &l.all).find(|r| r.what == What::Skill && r.name.eq_ignore_ascii_case(skill) && r.want.repo.eq_ignore_ascii_case(repo));
        let (title, line) = listed.map_or((name, repo), |r| (&r.title, &r.line));
        let want = Want { repo: repo.into(), skill: Some(skill.into()), via: Via::Search, title: title.into(), ..Default::default() };
        found.all.push(Row { title: title.into(), line: line.into(), name: skill.into(), group: String::new(), what: What::Skill, want, maker });
    }
    Some(found)
}

impl Luma {
    /// Asks skills.sh. The rows of blocked makers are counted in `left`.
    pub fn market_search(&mut self, words: &str, cx: &mut Context<Self>) -> Reply<Rows> {
        let words = words.trim().to_string();
        let wire = &mut self.parts.market.wire;
        wire.halt(Slot::Seek);
        // A text that was pasted by mistake goes to nobody.
        if !(2..=100).contains(&words.chars().count()) || words.contains(char::is_control) {
            return ready(Err(Trouble::No("Type 2 to 100 letters.".into()))).boxed_local();
        }
        if is_key(&words) {
            return ready(Err(Trouble::No("This looks like a key, so it was not sent.".into()))).boxed_local();
        }
        let small = words.to_lowercase();
        if let Some(rows) = wire.found.get(&small) {
            return ready(Ok(rows.clone())).boxed_local();
        }
        run(self, Slot::Seek, cx, async move |mut errand| {
            let said = errand.ask(json!({ "op": "search", "words": words })).await?;
            errand.wire(|wire| {
                let rows = rows(&said, &wire.lists).ok_or(Trouble::Strange(Site::Skills))?;
                wire.found.insert(small, rows.clone());
                Ok(rows)
            })?
        })
    }

    /// Loads all that belongs to one thing.
    pub fn market_open(&mut self, want: &Want, cx: &mut Context<Self>) -> Reply<Opened> {
        let want = want.clone();
        run(self, Slot::Open, cx, |errand| open::open(errand, want))
    }

    /// How many files of what `market_open` loads are there: 12 of 40.
    pub fn market_step(&self) -> Option<(usize, usize)> {
        self.parts.market.wire.step
    }

    /// What GitHub gives out now for these. One that could not be looked at is missing in the answer.
    pub fn market_newest(&mut self, packs: Vec<Pack>, cx: &mut Context<Self>) -> Reply<Vec<(String, Newest)>> {
        run(self, Slot::Last, cx, |errand| newest::newest(errand, packs))
    }

    /// The search and the opening that run are not needed any more. Lists and the look for newer versions go on.
    pub fn market_stop(&mut self) {
        let wire = &mut self.parts.market.wire;
        wire.halt(Slot::Seek);
        wire.halt(Slot::Open);
    }
}

#[cfg(test)]
mod tests {
    use super::{Pause, git_sum, is_key, rows, thin, trouble};
    use crate::market::{Maker, Row, Rows, Site, Trouble, Via, Want, What};
    use serde_json::{Value, json};
    use std::collections::HashMap;

    #[test]
    fn a_sum_is_the_one_of_git() {
        assert_eq!(git_sum(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
        assert_eq!(git_sum(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
        // The samples of the window and the sums in the list of picks are from the same texts.
        let load = crate::market::sample::load("flow-chart");
        for (path, sha, _) in &crate::market::picks::pick(&load.from).unwrap().files {
            assert_eq!(git_sum(&load.file(path).unwrap().bytes), *sha, "{path}");
        }
    }

    #[test]
    fn a_pause_holds_unless_a_clock_was_wrong() {
        let now = 1_766_650_000;
        assert!(Pause::holds(now + 1, now) && Pause::holds(now + 1200, now) && Pause::holds(now + 4200, now));
        assert!(!Pause::holds(now, now) && !Pause::holds(now - 5, now) && !Pause::holds(now + 4201, now) && !Pause::holds(0, now));
        let mut pause = Pause { skills: 7, ..Default::default() };
        assert!(pause.heed(&json!({ "github": 9 })) && !pause.heed(&json!({ "github": 9 })) && !pause.heed(&Value::Null));
        assert_eq!([*pause.of("search").1, *pause.of("tree").1, *pause.of("own").1, *pause.of("files").1], [7, 9, 9, 0]);
        assert_eq!(serde_json::from_str::<Pause>("{\"github\": 5}").unwrap(), Pause { github: 5, ..Default::default() });
    }

    #[test]
    fn what_node_says_has_words() {
        let of = |why: &str, site: &str| trouble(&json!({ "ok": false, "why": why, "site": site, "file": "a.md" }), 5);
        assert_eq!([of("offline", "skills"), of("busy", "github"), of("gone", "github"), of("differs", "github")], [Trouble::Offline(Site::Skills), Trouble::Busy(Site::GitHub, 5), Trouble::Gone, Trouble::Differs("a.md".into())]);
        assert_eq!([of("elsewhere", "github"), of("large", "github"), of("new word", "skills"), of("old", "github")], [Trouble::Elsewhere, Trouble::TooLarge(String::new()), Trouble::Strange(Site::Skills), Trouble::NoNode]);
    }

    #[test]
    fn a_key_is_not_searched_for() {
        for key in ["ghp_0123456789abcdefghij", "Bearer 0123456789abcdefghijk", "a1B2c3D4e5F6g7H8", "find sk-abcdefghijklmnop now", "9f86d081884c7d659a2feaa0c55ad015"] {
            assert!(is_key(key), "{key}");
        }
        for words in ["meeting minutes 2025", "internationalization", "meeting-minutes-2025-template", "ISO27001 checklist", "k8s", "0123456789012345"] {
            assert!(!is_key(words), "{words}");
        }
    }

    #[test]
    fn only_the_newest_lists_of_files_stay() {
        let folder = std::env::temp_dir().join(format!("luma-trees-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let begun = std::time::SystemTime::now();
        for (at, name) in ["official-1.json", "pause.json", "tree-c.json", "tree-a.json", "tree-b.json"].iter().enumerate() {
            let file = std::fs::File::create(folder.join(name)).unwrap();
            file.set_modified(begun + std::time::Duration::from_secs(at as u64)).unwrap();
        }
        thin(&folder, 2);
        let mut left: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        std::fs::remove_dir_all(&folder).unwrap();
        thin(&folder, 2);
        assert_eq!(left, ["official-1.json", "pause.json", "tree-a.json", "tree-b.json"]);
    }

    #[test]
    fn a_search_leaves_out_copies_and_blocked_makers() {
        let row = |repo: &str, name: &str, installs: u64, twin: bool| json!({ "repo": repo, "skill": name, "name": name, "installs": installs, "twin": twin });
        let said = json!({ "rows": [
            row("sample-known/skills", "minutes", 5120, false),
            row("sample-blocked/kit", "board-minutes", 4300, false),
            row("sample-copy/skills", "minutes", 2210, true),
            row("sample-twin/skills", "minutes", 5120, false),
            row("sample-one/office", "minutes-maker", 910, false),
            row("sample-one/office", "min\u{200b}utes", 900, false),
            // Another number, so it is another one of the same name.
            row("sample-two/skills", "minutes", 12, false),
        ] });
        let found = rows(&said, &HashMap::new()).unwrap();
        assert_eq!(found.left, 1);
        assert_eq!(found.all.iter().map(|r| (r.line.as_str(), r.name.as_str(), r.maker)).collect::<Vec<_>>(), [("sample-known/skills", "minutes", Maker::Known), ("sample-one/office", "minutes-maker", Maker::Unknown), ("sample-two/skills", "minutes", Maker::Unknown)]);
        let want = &found.all[0].want;
        assert_eq!((want.skill.as_deref(), &want.path, &want.commit, want.via), (Some("minutes"), &None, &None, Via::Search));
        assert_eq!(rows(&json!({ "rows": [{ "repo": 5 }] }), &HashMap::new()), None);
        assert_eq!(rows(&json!({}), &HashMap::new()), None);
    }

    #[test]
    fn no_copy_pushes_out_the_one_it_copies() {
        let row = |repo: &str, name: &str, installs: u64, twin: bool| json!({ "repo": repo, "skill": name, "name": name, "installs": installs, "twin": twin });
        let shown = |all: &[Value]| rows(&json!({ "rows": all }), &HashMap::new()).unwrap().all.into_iter().map(|r| r.line).collect::<Vec<_>>();
        // Above the one of a maker whom Luma knows, and even if skills.sh takes that one for the copy.
        assert_eq!(shown(&[row("sample-copy/skills", "minutes", 5120, false), row("sample-known/skills", "minutes", 5120, true)]), ["sample-known/skills"]);
        assert_eq!(shown(&[row("sample-copy/skills", "notes", 9, false), row("sample-community/collection", "notes", 9, false)]), ["sample-community/collection"]);
        // What copies a blocked maker is no better.
        assert_eq!(shown(&[row("sample-blocked/kit", "board", 40, false), row("sample-copy/skills", "board", 40, false)]), [""; 0]);
    }

    #[test]
    fn a_found_thing_has_the_words_of_the_list_it_stands_in() {
        let want = Want { repo: "a/b".into(), ..Default::default() };
        let listed = Row { title: "Minutes".into(), line: "Makes minutes.".into(), name: "minutes".into(), group: "Writing".into(), what: What::Skill, want, maker: Maker::Community };
        let lists = HashMap::from([("community", Rows { all: vec![listed], left: 0 })]);
        let said = json!({ "rows": [{ "repo": "A/b", "skill": "minutes", "name": "minutes", "installs": 3, "twin": false }] });
        let row = rows(&said, &lists).unwrap().all.remove(0);
        // What it leads to stays as skills.sh wrote it, because its page there is opened by it.
        assert_eq!((row.title.as_str(), row.line.as_str(), row.group.as_str(), row.want.repo.as_str()), ("Minutes", "Makes minutes.", "", "A/b"));
    }
}
