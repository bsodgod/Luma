//! What a swarm changed in its folder, by whom, and the way back. `undo` makes and keeps the copies.
//!
//! A swarm's work comes in rounds. One begins when somebody of it starts to work, and ends when nobody works any more:
//! it is done, was stopped, waits, or the window closed. The folder is copied at both ends. What changed between two
//! rounds is the person's own, and Undo leaves it as it is.

pub mod told;
mod view;

use crate::apart::{self, State as Copied};
use crate::board::place;
use crate::chat::changes::{Open, summary};
use crate::chat::start::Start;
use crate::features::{BARE, Event, Feature, Phone};
use crate::history::said;
use crate::hub;
use crate::keep::Kept;
use crate::omp::Mode;
use crate::squad::Squad;
use crate::undo::{self, Answer, Change, Copy, Shelf};
use crate::{Page, Luma, sessions};
use gpui_kit::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use told::{Did, Note};
pub use told::{changes, did, inside, secret};

pub const FEATURE: Feature = Feature {
    id: "changed",
    start: Some(Luma::start_changed),
    beat: Some(Luma::beat_changed),
    news: Some(Luma::hear_changed),
    on_swarm: Some(Luma::changed_panel),
    on_start: Some(Luma::changed_warning),
    settings: &[(crate::settings::Part::Storage, Luma::changed_cost)],
    loses: Some(|this, _| this.changes.busy.then(|| "Files are being put back right now. Wait a moment, or some of them stay as they are.".into())),
    closes: Some(Luma::close_changed),
    phone: Some(Phone { told: Luma::told_changed, act: Luma::changed_from_phone }),
    ..BARE
};

/// While a swarm works, the notes are saved this often at least. After a crash, what was written later than that is not
/// taken for the swarm's.
const SAVE: Duration = Duration::from_secs(10);
const LOST: &str = "Luma closed before its copy of the folder was ready, so what was changed then is not listed and cannot be undone.";
const MISSING: &str = "Luma cannot copy this folder, because the folder or Git is missing on this PC. Changes to files are not listed here and cannot be undone.";
/// How long a separate copy stays in which nothing was changed.
const BLANK: u64 = 60 * 60_000;
/// How long to wait before a folder that could not be looked at is tried again.
const AGAIN: Duration = Duration::from_secs(60);
/// How often old copies are cleaned up while the window stays open.
const TIDY: Duration = Duration::from_secs(24 * 3600);
/// How long it stands whether a folder is too big.
const FITS: Duration = Duration::from_secs(300);

/// Where a swarm's round of work is.
#[derive(Default)]
enum Round {
    /// Nobody works, or only reads.
    #[default]
    Rest,
    /// What was known before the window closed, or before something went wrong, is being read.
    Reading,
    /// The first copy is being made.
    Copying,
    Open(Arc<Copy>),
    /// It works, and there is no copy.
    Without,
    /// Its work ended, and the folder is being compared.
    Closing,
}

/// What is known of a swarm while the window is open.
#[derive(Default)]
struct Work {
    round: Round,
    /// One for each round that changed something.
    answers: Vec<Arc<Answer>>,
    /// What they changed as a whole, without what was put back.
    files: Vec<Change>,
    /// How many files were put back.
    back: usize,
    /// How many bytes the copies of this folder take.
    size: u64,
    /// A chat about it is being started.
    asking: bool,
    /// Files that its members wrote since its last round ended.
    wrote: HashSet<String>,
    /// Tools that began since then, while there was no first copy.
    began: HashSet<String>,
    /// Why the folder could not be looked at, and when that was tried.
    stuck: Option<(String, Instant)>,
    real: Real,
}

/// The folder's own name, which may be another than the one it was opened by. The disk may take long to say it.
#[derive(Default)]
enum Real {
    #[default]
    Unasked,
    /// Who wrote what meanwhile that is not in the folder by the name that is known.
    Asked(Vec<(Option<usize>, String)>),
    Known(Option<String>),
}

impl Real {
    /// Takes in what one wrote. Says whether the disk has to be asked now.
    fn hear(&mut self, note: &mut Note, who: Option<usize>, mut did: Did, own: &str) -> bool {
        if let Self::Known(real) = self {
            note.add(who, &did, real.as_deref(), own);
            return false;
        }
        let strange = did.split(&note.folder);
        note.add(who, &did, None, own);
        let ask = matches!(self, Self::Unasked) && !strange.is_empty();
        if ask {
            *self = Self::Asked(vec![]);
        }
        if let Self::Asked(waits) = self {
            waits.extend(strange.into_iter().map(|path| (who, path)));
            waits.truncate(MOST_WAIT);
        }
        ask
    }

    /// The disk answered.
    fn known(&mut self, note: &mut Note, real: Option<String>, own: &str) {
        if let Self::Asked(waits) = std::mem::replace(self, Self::Known(real.clone())) {
            waits.into_iter().for_each(|(who, path)| note.add(who, &Did { wrote: vec![path], ran: false }, real.as_deref(), own));
        }
    }
}

/// How many files wait until the folder's own name is known.
const MOST_WAIT: usize = 1000;

/// Where OMP keeps programs that a disassembler took apart, one folder for each of the three.
const PROGRAMS: [&str; 3] = ["idbs", "ghidra-projects", "bndbs"];

/// How many bytes everything takes that Luma and its chats keep.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cost {
    copies: u64,
    history: u64,
    /// Files with messages that were damaged, which `mend.mjs` set aside.
    damaged: u64,
    talks: u64,
    programs: u64,
}

impl Cost {
    /// In Luma's own folder, and in OMP's. For the background.
    fn of(home: &Path, agent: &Path) -> Self {
        let file = |name: &str| std::fs::metadata(home.join(name)).map_or(0, |m| m.len());
        let damaged = damaged(home).iter().filter_map(|path| path.metadata().ok()).map(|m| m.len()).sum();
        Self { copies: undo::cost(home), history: file("history.db") + file("history.db-wal"), damaged, talks: sessions::size(agent), programs: PROGRAMS.iter().map(|name| undo::weight(&agent.join(name))).sum() }
    }
}

/// The damaged files with messages that lie in Luma's folder.
fn damaged(home: &Path) -> Vec<PathBuf> {
    let one = |path: &PathBuf| path.file_name().and_then(|n| n.to_str()).is_some_and(|name| name.starts_with("history.damaged-"));
    std::fs::read_dir(home).into_iter().flatten().flatten().map(|f| f.path()).filter(one).collect()
}

/// What the background finds out about all rounds of a swarm.
struct Found {
    answers: Vec<Answer>,
    files: Vec<Change>,
    size: u64,
}

/// What it finds out about a round that ended.
struct Ended {
    after: Copy,
    found: Found,
    /// Files that changed, but are too large for a copy.
    large: Vec<String>,
    /// Files that were written after the round.
    later: Vec<String>,
    /// Files that its members wrote and that are not in the copy.
    uncopied: BTreeSet<String>,
}

pub struct Changed {
    notes: Kept<BTreeMap<String, Note>>,
    /// Something in the notes is not saved yet.
    fresh: bool,
    saved: Instant,
    tidied: Instant,
    works: HashMap<String, Work>,
    /// What is to be said about copies of the folder that a swarm would start in, if anything, and when that was looked at.
    fits: Option<(String, Instant, Option<String>)>,
    cost: Option<Cost>,
    /// The page with what all of it takes was open a moment ago.
    shown: bool,
    /// The window is about to close.
    closes: bool,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}

/// Why something did not work. For a chat it is not worth a word when Git is missing, but a swarm's page would seem to
/// say that nothing changed.
fn reason(why: String) -> String {
    if why.is_empty() { MISSING.into() } else { why }
}

/// Whether one of a swarm may change files.
fn writes(s: &Squad) -> bool {
    s.mode != Mode::Read || s.members().any(|m| m.mode.is_some_and(|mode| mode != Mode::Read))
}

impl Found {
    fn new(shelf: &Shelf, answers: Vec<Answer>) -> Self {
        let mut files = undo::together(&answers.iter().collect::<Vec<_>>());
        // What came together from several rounds has no numbers yet.
        if answers.len() > 1 {
            shelf.count(&mut files);
        }
        Self { answers, files, size: shelf.size() }
    }

    fn known(shelf: &Shelf, id: &str) -> Self {
        Self::new(shelf, shelf.answers().into_iter().filter(|a| a.chat == id).collect())
    }
}

impl Work {
    fn set(&mut self, answers: Vec<Answer>, files: Vec<Change>) {
        self.back = undo::put_back(&answers.iter().collect::<Vec<_>>()).len();
        (self.answers, self.files) = (answers.into_iter().map(Arc::new).collect(), files);
    }

    fn found(&mut self, found: Found) {
        self.set(found.answers, found.files);
        self.size = found.size;
    }

    fn answers(&self) -> Vec<Answer> {
        self.answers.iter().map(|a| (**a).clone()).collect()
    }

    /// The same after something was put back or got too old. Numbers that are known already stay.
    fn renew(&mut self, answers: Vec<Answer>) {
        let mut files = undo::together(&answers.iter().collect::<Vec<_>>());
        let known: HashMap<&str, &Change> = self.files.iter().map(|c| (&*c.path, c)).collect();
        for file in files.iter_mut().filter(|c| c.lines.is_none()) {
            file.lines = known.get(&*file.path).filter(|c| (&c.old, &c.new) == (&file.old, &file.new)).and_then(|c| c.lines);
        }
        self.set(answers, files);
    }

    /// Takes in rounds of which files were put back. Another round may have ended since they were asked for.
    fn put_back(&mut self, done: Vec<Answer>) {
        let mut all = self.answers();
        for one in done {
            if let Some(known) = all.iter_mut().find(|a| a.entry == one.entry) {
                *known = one;
            }
        }
        self.renew(all);
    }

    /// Forgets the rounds whose copies are deleted by now.
    fn expire(&mut self, now: u64) {
        if matches!(self.round, Round::Rest) && self.answers.iter().any(|a| a.until() <= now) {
            let left = self.answers().into_iter().filter(|a| a.until() > now).collect();
            self.renew(left);
        }
    }
}

impl Changed {
    pub fn new() -> Self {
        Self { notes: Kept::load("changed"), fresh: false, saved: Instant::now(), tidied: Instant::now(), works: HashMap::new(), fits: None, cost: None, shown: false, closes: false }
    }

    /// Whether a swarm's work is still being compared. A window that closes waits a while for that.
    pub fn comparing(&self) -> bool {
        self.works.values().any(|w| matches!(w.round, Round::Closing) || self.closes && matches!(w.round, Round::Open(_)))
    }

    /// Which members of a swarm changed each file, by its place in the folder in small letters. What commands change is
    /// not among them.
    pub fn writers(&self, id: &str) -> impl Iterator<Item = (&String, &BTreeSet<usize>)> + use<'_> {
        self.notes.now.get(id).into_iter().flat_map(|note| &note.by)
    }

    fn save(&mut self) {
        // It is tried again with the next change.
        if self.notes.save().is_ok() {
            self.fresh = false;
        }
        self.saved = Instant::now();
    }

    fn note(&mut self, id: &str) -> &mut Note {
        self.fresh = true;
        self.notes.now.entry(id.into()).or_default()
    }
}

/// Runs a job on the folder's copies in the background, and then `then` in the window.
fn job<T: Send + 'static>(folder: &str, cx: &mut Context<Luma>, job: impl FnOnce(&Shelf) -> Result<T, String> + Send + 'static, then: impl FnOnce(&mut Luma, Result<T, String>, &mut Context<Luma>) + 'static) {
    let done = cx.background_spawn(undo::with(folder, job));
    cx.spawn(async move |this, cx| {
        let done = done.await;
        let _ = this.update(cx, |this, cx| {
            then(this, done, cx);
            cx.notify();
        });
    })
    .detach();
}

impl Luma {
    fn start_changed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.weigh_copies(false, cx);
        cx.background_spawn(async { apart::sweep(&hub::home()) }).detach();
        let known: Vec<String> = self.parts.changed.notes.now.keys().cloned().collect();
        for id in known {
            self.take_up(&id, cx);
        }
    }

    /// The copies of a folder go along to its new place or name, also those of its chats.
    pub fn changed_moved(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        let c = &mut self.parts.changed;
        let mut ids = vec![];
        for (id, note) in c.notes.now.iter_mut().filter(|(_, note)| note.folder == from) {
            note.folder = to.into();
            if let Some(work) = c.works.get_mut(id) {
                work.real = Real::Unasked;
            }
            ids.push(id.clone());
        }
        c.fits = None;
        c.save();
        // It takes its turn now, before anything looks for copies under the new name.
        let moved = cx.background_spawn(undo::moved(&hub::home(), from, to));
        cx.spawn(async move |this, cx| {
            let moved = moved.await;
            let _ = this.update(cx, |this, cx| {
                for id in ids {
                    let c = &mut this.parts.changed;
                    let Some(work) = c.works.get_mut(&id) else { continue };
                    let (had, free) = (work.stuck.is_some() || !work.files.is_empty(), matches!(work.round, Round::Rest | Round::Open(_)));
                    if !moved {
                        work.set(vec![], vec![]);
                        c.note(&id).missed |= had;
                    }
                    if free {
                        this.take_up(&id, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads what is known of a swarm. If the end of a round was not seen, because the window closed or the folder could
    /// not be read then, that round ends now.
    fn take_up(&mut self, id: &str, cx: &mut Context<Self>) {
        let c = &mut self.parts.changed;
        let Some(note) = c.notes.now.get(id) else { return };
        let (folder, seen) = (note.folder.clone(), note.seen);
        c.works.entry(id.into()).or_default().round = Round::Reading;
        let (id, own) = (id.to_string(), id.to_string());
        job(&folder, cx, move |shelf| Ok((shelf.was_by(&own), Found::known(shelf, &own))), move |this, known, cx| {
            let c = &mut this.parts.changed;
            let (Some(work), Some(note)) = (c.works.get_mut(&id), c.notes.now.get_mut(&id)) else { return };
            work.round = Round::Rest;
            match known {
                Ok((before, found)) => {
                    work.stuck = None;
                    // One that could not be written down is only known here.
                    if found.answers.len() >= work.answers.len() {
                        work.found(found);
                    }
                    if let Some(before) = before {
                        return this.end_round(&id, Arc::new(before), seen, cx);
                    }
                    if std::mem::take(&mut note.open) {
                        (note.not, c.fresh) = (LOST.into(), true);
                    }
                }
                Err(why) => work.stuck = Some((reason(why), Instant::now())),
            }
            this.look_at_round(&id, cx);
        });
    }

    fn beat_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all: Vec<String> = self.board.all.iter().map(|s| s.id.clone()).collect();
        for id in &all {
            self.look_at_round(id, cx);
        }
        self.end_empty(window, cx);
        // What waits in a separate copy never gets too old.
        let waits: Vec<String> = self.board.all.iter().filter(|s| s.in_copy()).map(|s| s.id.clone()).collect();
        let c = &mut self.parts.changed;
        // Without its swarm nobody can come back to it, so its copies go too. One that could not be read is not gone.
        let gone: Vec<String> = c.notes.now.keys().filter(|id| !all.contains(id) && !undo::listed(&hub::home(), id)).cloned().collect();
        for id in &gone {
            c.works.remove(id);
            c.notes.now.remove(id);
            c.fresh = true;
        }
        c.works.iter_mut().filter(|(id, _)| !waits.contains(id)).for_each(|(_, w)| w.expire(now() / 1000));
        let works = c.works.values().any(|w| matches!(w.round, Round::Open(_)));
        if c.fresh || works && c.saved.elapsed() > SAVE {
            c.save();
        }
        let settings = self.page == Page::Settings;
        let opened = !std::mem::replace(&mut c.shown, settings) && settings;
        let tidy = !gone.is_empty() || c.tidied.elapsed() > TIDY;
        if tidy {
            c.tidied = Instant::now();
        }
        if tidy || opened {
            self.weigh_copies(tidy, cx);
        }
        self.look_at_folder(cx);
    }

    fn hear_changed(&mut self, event: &Event, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } => self.hear_tool(chat, raw, cx),
            Event::Swarm { swarm } | Event::SwarmEnded { swarm, .. } => self.look_at_round(swarm, cx),
            // The person talks on with one of its agents.
            Event::Sent { chat } => {
                let swarm = self.chats.iter().find(|c| c.known.id == *chat).and_then(|c| place(&c.known.swarm)).map(|(id, _)| id.to_string());
                if let Some(id) = swarm {
                    self.look_at_round(&id, cx);
                }
            }
            Event::Folder => self.look_at_folder(cx),
            _ => {}
        }
    }

    fn close_changed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.parts.changed;
        for (id, _) in c.works.iter().filter(|(_, w)| matches!(w.round, Round::Open(_))) {
            if let Some(note) = c.notes.now.get_mut(id) {
                note.seen = now();
            }
        }
        c.closes = true;
        c.save();
        // The agents are stopped after this.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let looked = this.update(cx, |this, cx| {
                    let all: Vec<String> = this.board.all.iter().map(|s| s.id.clone()).collect();
                    all.iter().for_each(|id| this.look_at_round(id, cx));
                });
                if looked.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Whether somebody of a swarm works now. That may be after its end, when the person talks on with an agent.
    fn swarm_works(&self, s: &Squad) -> bool {
        s.active() || self.chats.iter().any(|c| c.running() && place(&c.known.swarm).is_some_and(|(id, _)| id == s.id))
    }

    /// Begins or ends a swarm's round if it is time to.
    fn look_at_round(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(s) = self.board.find(id) else { return };
        // Nobody works before the copy is there that it works in.
        let due = s.apart.as_ref().is_some_and(|a| a.state == Copied::Due);
        let (works, writes, folder) = (self.swarm_works(s) && !due, writes(s), s.place().to_string());
        let c = &mut self.parts.changed;
        let work = c.works.get(id);
        match work.map_or(&Round::Rest, |w| &w.round) {
            // The last round comes first, or the person's own work since then would count as the swarm's.
            Round::Rest if let Some((_, tried)) = work.and_then(|w| w.stuck.as_ref()) => {
                if tried.elapsed() > AGAIN {
                    self.take_up(id, cx);
                }
            }
            Round::Rest if works && writes => self.begin_round(id, folder, cx),
            Round::Open(_) if works => {
                if let Some(note) = c.notes.now.get_mut(id) {
                    note.seen = now();
                }
            }
            Round::Open(before) => {
                let before = before.clone();
                if let Some(work) = c.works.get_mut(id) {
                    work.wrote.clear();
                }
                self.end_round(id, before, now(), cx);
            }
            Round::Without if !works => {
                if let Some(work) = c.works.get_mut(id) {
                    work.round = Round::Rest;
                }
            }
            _ => {}
        }
    }

    fn begin_round(&mut self, id: &str, folder: String, cx: &mut Context<Self>) {
        let c = &mut self.parts.changed;
        let note = c.note(id);
        (note.folder, note.seen, note.open) = (folder.clone(), now(), true);
        note.missed |= !std::mem::take(&mut note.not).is_empty();
        c.works.entry(id.into()).or_default().round = Round::Copying;
        c.save();
        let (id, own) = (id.to_string(), id.to_string());
        let copy = move |shelf: &Shelf| {
            let copy = shelf.take()?;
            shelf.put_by(&own, &copy)?;
            Ok(copy)
        };
        job(&folder, cx, copy, move |this, copy, cx| {
            // A tool that waits for a yes did nothing yet.
            let waits: HashSet<&String> = this.chats.iter().flat_map(|c| c.asks()).map(|ask| &ask.call).collect();
            let c = &mut this.parts.changed;
            let Some(work) = c.works.get_mut(&id) else { return };
            let late = std::mem::take(&mut work.began).iter().any(|call| !waits.contains(call));
            let not = match copy {
                Ok(copy) => {
                    work.round = Round::Open(Arc::new(copy));
                    c.note(&id).late |= late;
                    String::new()
                }
                Err(why) => {
                    work.round = Round::Without;
                    reason(why)
                }
            };
            let note = c.note(&id);
            (note.open, note.not) = (not.is_empty(), not);
            this.look_at_round(&id, cx);
        });
    }

    /// Finds out what a round changed. `seen` is when the window last saw the swarm at work. What was written after that
    /// is somebody else's, such as the person's.
    fn end_round(&mut self, id: &str, before: Arc<Copy>, seen: u64, cx: &mut Context<Self>) {
        let c = &mut self.parts.changed;
        let note = c.note(id);
        note.seen = seen;
        let (folder, by) = (note.folder.clone(), note.by.keys().cloned().collect::<BTreeSet<String>>());
        let work = c.works.entry(id.into()).or_default();
        work.round = Round::Closing;
        work.began.clear();
        let kept_apart = self.board.find(id).is_some_and(Squad::in_copy);
        let (id, own) = (id.to_string(), id.to_string());
        let compare = move |shelf: &Shelf| {
            let after = shelf.after(&before)?;
            let files = shelf.compare(&before, &after)?;
            // The clock of a disk may be a little off.
            let later = shelf.since(&files, seen + 2000);
            let large = before.too_large(&after);
            let mut uncopied = if after.part { BTreeSet::new() } else { shelf.uncopied(&after, &by) };
            if kept_apart {
                // All of it was made there. Whole folders are such as installed packages, and nobody misses those.
                uncopied = shelf.ignored()?.into_iter().filter(|path| !path.ends_with('/')).collect();
            }
            uncopied.retain(|path| !large.iter().any(|known| known.to_lowercase() == *path));
            let answer = shelf.answer(&own, before.round(), &before, &after, files);
            let mut found = Found::known(shelf, &own);
            if answer.files.is_empty() || found.answers.contains(&answer) {
                shelf.done_by(&own);
            } else {
                // It could not be written down. The first copy stays, so that it can be found out again after a restart.
                found.answers.push(answer);
                found = Found::new(shelf, found.answers);
            }
            Ok(Ended { after, found, large, later, uncopied })
        };
        job(&folder.clone(), cx, compare, move |this, done, cx| {
            let works = this.board.find(&id).is_some_and(|s| writes(s) && this.swarm_works(s));
            let c = &mut this.parts.changed;
            let Some(work) = c.works.get_mut(&id) else { return };
            work.round = Round::Rest;
            match done {
                Ok(Ended { after, found, large, later, uncopied }) => {
                    work.found(found);
                    let (wrote, apart) = (work.wrote.clone(), after.apart());
                    // It went on meanwhile. What it did since that copy is the next round's.
                    let (whole, goes_on) = (!after.part, works && !after.part);
                    if goes_on {
                        let after = Arc::new(after);
                        work.round = Round::Open(after.clone());
                        let own = id.clone();
                        job(&folder, cx, move |shelf| shelf.put_by(&own, &after), |_, _, _| {});
                    }
                    let note = c.note(&id);
                    note.open = goes_on;
                    note.part |= !whole;
                    note.large.extend(large);
                    if whole {
                        (note.uncopied, note.apart) = (uncopied, apart);
                    }
                    // It may have gone on already while this was found out.
                    note.later.extend(later.into_iter().map(|path| path.to_lowercase()).filter(|path| !wrote.contains(path)));
                }
                Err(why) => work.stuck = Some((reason(why), Instant::now())),
            }
            c.save();
            this.weigh_copies(false, cx);
            this.look_at_round(&id, cx);
        });
    }

    /// Notes which files a member of a swarm changes, and which ones other chats do meanwhile.
    fn hear_tool(&mut self, chat: &str, raw: &Value, cx: &mut Context<Self>) {
        let kind = raw["type"].as_str().unwrap_or_default();
        if !matches!(kind, "tool_execution_start" | "tool_execution_end") {
            return;
        }
        let Some(known) = self.chats.iter().map(|c| &c.known).find(|known| known.id == chat) else { return };
        let (from, member) = (known.place().to_string(), place(&known.swarm).map(|(id, who)| (id.to_string(), who)));
        let c = &mut self.parts.changed;
        if kind == "tool_execution_start" {
            if let Some(work) = member.and_then(|(id, _)| c.works.get_mut(&id))
                && matches!(work.round, Round::Rest | Round::Reading | Round::Copying)
                && told::changes(raw["toolName"].as_str().unwrap_or_default())
            {
                work.began.insert(raw["toolCallId"].as_str().unwrap_or_default().into());
            }
            return;
        }
        let did = told::did(raw).from(&from);
        if did == told::Did::default() {
            return;
        }
        let home = hub::home().to_string_lossy().into_owned();
        let mut asks = vec![];
        for (id, note) in &mut c.notes.now {
            let who = member.as_ref().filter(|(of, _)| of == id).map(|(_, who)| *who);
            let Some(work) = c.works.get_mut(id).filter(|w| who.is_some() || matches!(w.round, Round::Copying | Round::Open(_) | Round::Closing) && undo::overlap(&from, &note.folder)) else { continue };
            let folder = note.folder.clone();
            if work.real.hear(note, who, did.clone(), &home) {
                asks.push((id.clone(), folder.clone()));
            }
            if who.is_some() {
                work.wrote.extend(did.wrote.iter().filter_map(|path| told::inside(&folder, path)));
            }
            c.fresh = true;
        }
        for (id, folder) in asks {
            let asked = folder.clone();
            let real = cx.background_spawn(async move { Path::new(&asked).canonicalize().ok().map(|p| p.to_string_lossy().into_owned()) });
            cx.spawn(async move |this, cx| {
                let real = real.await;
                let _ = this.update(cx, |this, cx| {
                    let c = &mut this.parts.changed;
                    if let (Some(work), Some(note)) = (c.works.get_mut(&id), c.notes.now.get_mut(&id).filter(|note| note.folder == folder)) {
                        work.real.known(note, real, &hub::home().to_string_lossy());
                        c.fresh = true;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// Finds out whether the open folder can be copied, before a swarm starts in it.
    fn look_at_folder(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.saved.project.clone().filter(|_| self.page == crate::Page::Swarm) else { return };
        if self.parts.changed.fits.as_ref().is_some_and(|(of, at, _)| *of == folder && at.elapsed() < FITS) {
            return;
        }
        let known = self.parts.changed.fits.take().filter(|(of, ..)| *of == folder).and_then(|(_, _, why)| why);
        self.parts.changed.fits = Some((folder.clone(), Instant::now(), known));
        job(&folder.clone(), cx, |shelf| shelf.fits(), move |this, fits, _| {
            if let Some((_, _, why)) = this.parts.changed.fits.as_mut().filter(|(of, ..)| *of == folder) {
                *why = view::warning(fits);
            }
        });
    }

    /// Finds out how much everything takes, after old copies were cleaned up if `tidy` says so.
    fn weigh_copies(&mut self, tidy: bool, cx: &mut Context<Self>) {
        let cost = cx.background_spawn(async move {
            if tidy {
                undo::tidy(&hub::home());
            }
            Cost::of(&hub::home(), &hub::agent())
        });
        cx.spawn(async move |this, cx| {
            let cost = cost.await;
            let _ = this.update(cx, |this, _| this.parts.changed.cost = Some(cost));
        })
        .detach();
    }

    /// The dialog about what a swarm changed.
    fn open_changed(&self, id: &str) -> Option<Open> {
        let (s, c) = (self.board.find(id)?, &self.parts.changed);
        let (work, note) = (c.works.get(id)?, c.notes.now.get(id)?);
        Some(Open::swarm(id, &note.folder, s.in_copy().then(|| s.project.clone()), &work.answers, work.files.clone(), note.whose(s, &work.files)))
    }

    /// Files of a swarm were put back, or changed again after that.
    pub fn swarm_put_back(&mut self, id: &str, answers: Vec<Answer>, cx: &mut Context<Self>) {
        let c = &mut self.parts.changed;
        let (Some(work), Some(note)) = (c.works.get_mut(id), c.notes.now.get(id)) else { return };
        work.put_back(answers);
        let (id, answers) = (id.to_string(), work.answers());
        job(&note.folder, cx, move |shelf| Ok(Found::new(shelf, answers)), move |this, found, _| {
            // Another round may have ended meanwhile, and knows more.
            if let (Ok(found), Some(work)) = (found, this.parts.changed.works.get_mut(&id)) && work.answers.len() == found.answers.len() {
                work.found(found);
            }
        });
        cx.notify();
    }

    /// Some of what a swarm did in its copy is in the folder now. `left` is the rest. If there is none, the copy goes.
    pub fn swarm_brought(&mut self, id: &str, left: Vec<Answer>, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.parts.changed;
        let (Some(work), Some(note)) = (c.works.get_mut(id), c.notes.now.get(id)) else { return };
        work.renew(left);
        if work.files.is_empty() && !note.more() {
            self.leave_apart(id, window, cx);
        }
        cx.notify();
    }

    /// The copy of a swarm goes, whatever is in it, and what it did in the folder is listed from now on.
    fn leave_apart(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.board.find(id).filter(|s| s.in_copy()).map(|s| s.project.clone()) else { return };
        self.end_apart(id, window, cx);
        let c = &mut self.parts.changed;
        c.works.remove(id);
        if c.notes.now.contains_key(id) {
            c.note(id).settle(project);
            c.save();
            self.take_up(id, cx);
        }
        cx.notify();
    }

    /// The copies of swarms that are over and changed nothing in them. They stay for a while, for somebody may try again.
    fn end_empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = &self.parts.changed;
        let empty = |s: &&Squad| {
            let (work, note) = (c.works.get(&s.id), c.notes.now.get(&s.id));
            let none = work.is_none_or(|w| matches!(w.round, Round::Rest) && w.stuck.is_none() && w.files.is_empty()) && note.is_none_or(|n| !n.more() && !n.open);
            s.over() && s.in_copy() && !self.swarm_works(s) && none
        };
        let blank: HashSet<String> = self.board.all.iter().filter(empty).map(|s| s.id.clone()).collect();
        self.board.all.iter_mut().for_each(|s| s.blank = blank.contains(&s.id));
        let old = |id: &String| self.parts.changed.notes.now.get(id).map_or_else(|| self.board.find(id).map_or(0, |s| s.at), |n| n.seen).saturating_add(BLANK) < now();
        let all: Vec<String> = blank.into_iter().filter(old).collect();
        all.iter().for_each(|id| self.leave_apart(id, window, cx));
    }

    /// Asks before what waits in a copy is lost.
    fn ask_discard(&mut self, id: &str, cx: &mut Context<Self>) {
        let count = self.parts.changed.works.get(id).map_or(0, |w| w.files.len());
        let what = if count == 0 { "The copy is deleted with all that is in it.".into() } else { format!("The changes to {} are deleted with the copy, and nothing brings them back.", crate::chat::changes::files(count)) };
        let id = id.to_string();
        self.confirm("Discard the changes?", format!("{what} Your folder stays as it is."), "Discard", move |this, window, cx| {
            if let Err(why) = this.discard(&id, window, cx) {
                this.fail(why, window, cx);
            }
        }, cx);
    }

    /// Throws away what waits in a copy.
    fn discard(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let s = self.board.find(id).filter(|s| s.in_copy()).ok_or("There is nothing left to discard.")?;
        if !s.over() {
            return Err("The swarm is not over yet. Stop it first.".into());
        }
        if let Some(why) = self.at_work(s.place()) {
            return Err(why.into());
        }
        if self.parts.changed.works.get(id).is_some_and(|w| !matches!(w.round, Round::Rest)) {
            return Err("Luma still looks at what changed. One moment.".into());
        }
        self.changes.close_form();
        if self.parts.changed.notes.now.contains_key(id) {
            self.parts.changed.note(id).thrown = true;
        }
        self.leave_apart(id, window, cx);
        Ok(())
    }

    /// Starts a chat that only reads, and asks it what the swarm changed.
    pub fn explain_swarm(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.changes.close_form();
        let Some(s) = self.board.find(id) else { return };
        // A goal that a model refused goes to no other.
        let (goal, folder, copy) = (if s.lead.refused { String::new() } else { s.goal.clone() }, s.project.clone(), s.place().to_string());
        let apart = if s.in_copy() { format!("\n\nThese changes are not in the folder yet. They wait in a copy of it: {copy}") } else { String::new() };
        // A plan of the same maker goes before a key. Without the lead's model it is the one new chats start with.
        let snapshot = &self.state.snapshot;
        let model = Some(snapshot.on_plan(&s.lead.model)).filter(|model| snapshot.choices().contains(model));
        let Some(work) = self.parts.changed.works.get_mut(id).filter(|w| !w.files.is_empty() && !w.asking) else { return };
        work.asking = true;
        let files = work.files.clone();
        let text = cx.background_spawn(undo::with(&copy, move |shelf| Ok(told::ask_why(&goal, &files, &lines(shelf, &files)) + &apart)));
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let text = text.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(work) = this.parts.changed.works.get_mut(&id) {
                    work.asking = false;
                }
                let start = |text| Start { folder, model, mode: Mode::Read, text, title: "What the swarm changed".into(), ..Default::default() };
                match text.and_then(|text| this.start_chat(start(text), window, cx)) {
                    Ok(chat) => {
                        // The rest of the message is for the model. A chat that is read again shows no more than this either.
                        if let Some(message) = this.chat_mut(&chat).and_then(|c| c.messages.last_mut()) {
                            message.prompt = said(&message.prompt).to_string().into();
                        }
                        this.open_work(&chat, window, cx);
                    }
                    Err(why) if why.is_empty() => this.fail("Git or the folder is missing, so the changes cannot be read.".into(), window, cx),
                    Err(why) => this.fail(why, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// The changed lines of these files, as far as a model gets them.
fn lines(shelf: &Shelf, files: &[Change]) -> String {
    let mut all = String::new();
    for (i, file) in files.iter().enumerate() {
        let left = told::LINES.saturating_sub(all.chars().count());
        if left == 0 {
            return format!("{all}\n[and {} more files]", files.len() - i);
        }
        let said = if told::secret(&file.path) { None } else { shelf.patch(file).ok().filter(|text| !text.is_empty()) };
        let what = if file.old.is_empty() { "is new" } else if file.new.is_empty() { "was deleted" } else { "changed" };
        let (text, cut) = crate::chat::changes::cut(said.unwrap_or_else(|| format!("{} {what}. Its lines are not shown here.", file.path)), left);
        all += &text;
        all += if cut { "\n[the rest of this file is left out]\n" } else { "\n" };
    }
    all
}

#[cfg(test)]
mod tests {
    use super::told::{Did, Note};
    use super::{Cost, Found, MISSING, Real, Work, lines, reason, writes};
    use crate::omp::Mode;
    use crate::squad::{Member, Squad};
    use crate::undo::{Answer, Change, DAYS, Shelf};
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn a_file_under_the_folders_other_name_waits_for_that_name() {
        let mut note = Note { folder: r"D:\w".into(), ..Default::default() };
        let wrote = |path: &str| Did { wrote: vec![path.into()], ran: false };
        let mut real = Real::default();
        assert!(!real.hear(&mut note, Some(1), wrote(r"D:\w\a.rs"), "") && real.hear(&mut note, Some(1), wrote(r"F:\real\b.rs"), ""));
        // The disk is asked once, and nothing is said of a file until it answered.
        assert!(!real.hear(&mut note, Some(2), wrote(r"E:\c.txt"), "") && note.elsewhere.is_empty() && note.by.len() == 1);
        real.known(&mut note, Some(r"\\?\F:\real".into()), "");
        assert!(!real.hear(&mut note, Some(2), wrote(r"F:\real\d.rs"), ""));
        assert_eq!((note.by.keys().map(String::as_str).collect::<Vec<_>>(), note.elsewhere.len()), (vec!["a.rs", "b.rs", "d.rs"], 1));
    }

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

        fn shelf(&self) -> Shelf {
            Shelf::open(&self.0.join("home"), &self.0.join("work").display().to_string()).unwrap()
        }

        fn put(&self, path: &str, text: &str) {
            fs::write(self.0.join("work").join(path), text).unwrap();
        }

        fn get(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.0.join("work").join(path)).ok()
        }
    }

    #[test]
    fn what_everything_takes_is_known_for_each_part() {
        let p = Place::new();
        let (home, agent) = (p.0.join("home"), p.0.join("agent"));
        assert_eq!(Cost::of(&home, &agent), Cost { copies: 0, history: 0, damaged: 0, talks: 0, programs: 0 });
        for (path, size) in [("home/undo/a/x", 1), ("home/history.db", 10), ("home/history.db-wal", 20), ("home/history.damaged-2026-01-05.db", 40), ("home/history.damaged-2026-01-05.db-wal", 2), ("home/other", 5), ("agent/sessions/-w/a.jsonl", 100), ("agent/idbs/1-a.exe/a.i64", 1000), ("agent/bndbs/x", 2000), ("agent/other/x", 5)] {
            let path = p.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![0; size]).unwrap();
        }
        assert_eq!(Cost::of(&home, &agent), Cost { copies: 1, history: 30, damaged: 42, talks: 100, programs: 3000 });
    }

    #[test]
    fn a_swarm_that_only_reads_gets_no_copies() {
        let mut s = Squad { mode: Mode::Read, agents: vec![Member::default()], ..Default::default() };
        assert!(!writes(&s));
        // The person gave one of its agents more.
        s.agents[0].mode = Some(Mode::Ask);
        assert!(writes(&s));
        assert!(writes(&Squad { mode: Mode::Full, ..Default::default() }));
    }

    /// Two rounds, with the person's own work in the pause and a restart in the second.
    #[test]
    fn what_the_person_did_in_a_pause_stays() {
        let p = Place::new();
        for name in ["plan.txt", "mine.txt", "both.txt"] {
            p.put(name, "old\n");
        }
        let shelf = p.shelf();
        fs::create_dir_all(p.0.join("home/swarms")).unwrap();
        fs::write(p.0.join("home/swarms/team-1.json"), "{}").unwrap();
        let round = |before: crate::undo::Copy| {
            let after = shelf.after(&before).unwrap();
            let files = shelf.compare(&before, &after).unwrap();
            shelf.answer("team-1", before.round(), &before, &after, files);
            shelf.done_by("team-1");
        };
        let before = shelf.take().unwrap();
        shelf.put_by("team-1", &before).unwrap();
        p.put("plan.txt", "one\n");
        p.put("both.txt", "swarm\n");
        round(before);
        p.put("mine.txt", "by hand\n");
        p.put("both.txt", "by hand\n");
        // Rounds are told apart by the second in which they begin.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        shelf.put_by("team-1", &shelf.take().unwrap()).unwrap();
        p.put("plan.txt", "one\ntwo\n");
        p.put("both.txt", "swarm again\n");
        p.put("new.txt", "new\n");
        // The window closes here, and another one goes on with it.
        let shelf = p.shelf();
        let before = shelf.was_by("team-1").unwrap();
        let after = shelf.after(&before).unwrap();
        let files = shelf.compare(&before, &after).unwrap();
        shelf.answer("team-1", before.round(), &before, &after, files);
        shelf.done_by("team-1");
        assert!(shelf.was_by("team-1").is_none());
        let found = Found::known(&shelf, "team-1");
        assert_eq!(found.answers.len(), 2);
        // The numbers are those of both rounds together.
        assert_eq!(found.files.iter().map(|c| (c.path.as_str(), c.lines)).collect::<Vec<_>>(), [("both.txt", Some((1, 1))), ("new.txt", Some((1, 0))), ("plan.txt", Some((2, 1)))]);
        let mut answers = found.answers;
        let shown = shelf.take().unwrap();
        assert_eq!(shelf.undo(&mut answers, false, &found.files, &shown), Ok((3, vec![])));
        assert_eq!([p.get("plan.txt"), p.get("both.txt"), p.get("mine.txt"), p.get("new.txt")], [Some("old\n".into()), Some("by hand\n".into()), Some("by hand\n".into()), None]);
        assert!(Found::known(&shelf, "team-1").files.is_empty());
    }

    fn round(entry: &str, path: &str) -> Answer {
        let mut answer = Answer::default();
        answer.entry = entry.into();
        answer.files = vec![Change { path: path.into(), old: "1".into(), new: "2".into(), lines: Some((3, 1)), ..Default::default() }];
        answer
    }

    /// The dialog knew one round, and a second ended before the files were back.
    #[test]
    fn an_undo_does_not_forget_a_round_that_ended_meanwhile() {
        let (first, second) = (round("round-1", "a"), round("round-2", "b"));
        let mut work = Work::default();
        work.renew(vec![first.clone(), second]);
        let mut done = first;
        done.back = vec![Change { path: "a".into(), old: "2".into(), new: "1".into(), at: 9, ..Default::default() }];
        work.put_back(vec![done]);
        assert_eq!((work.answers.len(), work.back), (2, 1));
        assert_eq!(work.files.iter().map(|c| (c.path.as_str(), c.lines)).collect::<Vec<_>>(), [("b", Some((3, 1)))]);
    }

    #[test]
    fn a_window_that_stays_open_forgets_what_is_too_old() {
        let mut work = Work::default();
        work.renew(vec![round("round-1", "a")]);
        work.expire(DAYS * 86_400 - 1);
        assert_eq!(work.answers.len(), 1);
        work.expire(DAYS * 86_400);
        assert!(work.answers.is_empty() && work.files.is_empty());
    }

    #[test]
    fn a_missing_git_is_never_taken_for_no_changes() {
        assert_eq!(reason(String::new()), MISSING);
        assert_eq!(reason("The disk is full.".into()), "The disk is full.");
    }

    #[test]
    fn a_model_does_not_get_the_lines_of_a_file_with_keys() {
        let p = Place::new();
        let shelf = p.shelf();
        let before = shelf.take().unwrap();
        p.put("secrets.json", "key-1234");
        p.put("a.txt", "hello");
        p.put("x.txt", &"line of text\n".repeat(8000));
        p.put("z.txt", "last");
        let files = shelf.compare(&before, &shelf.take().unwrap()).unwrap();
        let text = lines(&shelf, &files);
        assert!(text.contains("+hello") && text.contains("secrets.json is new.") && !text.contains("key-1234"));
        assert!(text.contains("[the rest of this file is left out]") || text.contains("more files"));
        assert!(text.chars().count() < super::told::LINES + 200);
    }
}
