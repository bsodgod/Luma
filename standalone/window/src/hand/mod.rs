//! "Put into IDA": names that agents proposed, and what they found out as comments, go into the database that is open in
//! IDA. The person ticks each of them, and no model takes part. What was there is written down first (`hand.mjs`), so it can
//! be put back. The plugin in IDA (`ida_hand.py`) compares the database and each place once more before it writes.
//! "Take back in IDA" goes the same way with what agents set. The plugin remembers what stood there before, and Luma asks it
//! for that after each call of an agent.

mod back;
mod door;
mod lines;
mod view;
mod write;

use crate::features::{BARE, Feature};
use crate::goto::{Here, Place, folder, hex, program, same_file};
use crate::omp::plain;
use crate::{Luma, look};
pub use back::shown;
use back::{Filter, KNOWS, Past};
use door::Not;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use lines::{At, Found, From, Known, Line, Want};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use view::told;
use write::{NO_HISTORY, Never, settled};

pub const FEATURE: Feature = Feature {
    id: "hand",
    start: Some(Luma::hand_start),
    beat: Some(Luma::hand_beat),
    dialog: Some((Luma::hand_dialog, |this| this.parts.hand.sheet = None)),
    loses: Some(|this, _| this.parts.hand.going.is_some().then(|| "Names are being put into IDA right now.".into())),
    ..BARE
};

/// So many places IDA looks at, for it stands still meanwhile.
const LOOK: usize = 1000;
/// So many findings the dialog takes.
const MOST: usize = 5000;
/// How long an IDA that is busy may take until it goes on, and how often it is asked.
const GOES_ON: Duration = Duration::from_secs(60);
const AGAIN: Duration = Duration::from_secs(2);
/// A save this long ago has the state from before, in milliseconds.
const FRESH: u64 = 120_000;
/// How often IDA is asked about a call that got no answer in time, for it may still be at it.
const LATE: Duration = Duration::from_secs(60);
const BUSY: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Hand {
    /// The databases that are open in an IDA with the plugin, the one that was used last first.
    here: Vec<Here>,
    sheet: Option<Sheet>,
    /// What nobody knows of whether it is in IDA.
    open: Vec<Open>,
    /// What is being written now. It goes on without the dialog.
    going: Option<String>,
    settling: bool,
    reading: bool,
    /// The history could not say what is open, so it is asked again.
    stale: bool,
    /// Counts what IDA was asked for the dialog, so that a late answer to an older question does not count.
    asked: usize,
    /// Agents changed something that the plugin was not asked about yet, or it is not known whether they did.
    look: bool,
    looking: bool,
    /// When it is asked again, because IDA was busy or an answer came too late.
    next: Option<Instant>,
}

/// A call of an agent, as the history waits for what stood there before.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Call {
    id: u64,
    began: u64,
    ts: u64,
    late: bool,
    /// It names no places, such as a script.
    wide: bool,
    file: String,
}

impl Call {
    /// The window that this call was made in, if that is certain.
    fn window(&self, open: &[Here]) -> Option<usize> {
        let own = |h: &Here| match () {
            _ if self.file.contains(['/', '\\']) => same_file(&h.database, &self.file),
            _ if self.file.is_empty() => open.len() == 1 && !self.wide,
            _ => program(&h.database).eq_ignore_ascii_case(&program(&self.file)),
        };
        let mut fit = (0..open.len()).filter(|at| own(&open[*at]));
        fit.next().filter(|_| fit.next().is_none())
    }
}

impl Hand {
    /// Whether something here depends on which databases are open.
    fn waits(&self) -> bool {
        self.going.is_none() && (self.sheet.is_some() || !self.open.is_empty())
    }
}

/// Where the names come from.
#[derive(Clone)]
enum Source {
    List(u64),
    /// These findings.
    Findings(Vec<u64>),
    /// All that these filters of the page let through.
    Shown(Value),
    /// These changes are taken back.
    Back(Filter),
}

/// The dialog.
struct Sheet {
    /// Its number, for an answer that comes when another one is open.
    id: usize,
    source: Source,
    /// The folder whose history it belongs to.
    cwd: String,
    /// What the fields of a list are called, and which of them are the name, the comment and the address.
    fields: Vec<String>,
    rows: Rc<Vec<(Vec<String>, String)>>,
    name: Option<usize>,
    note: Option<usize>,
    address: usize,
    wants: Rc<Vec<Want>>,
    /// That there are more than the dialog takes, or "".
    cut: String,
    to: Option<Here>,
    /// What IDA and the history said about each of them.
    seen: Vec<Value>,
    known: Known,
    /// What can be taken back, if the dialog is about that.
    back: Rc<Past>,
    /// The person looked, and this is the right build.
    trust: Option<Here>,
    /// The agents of the list are known to have worked in this one, and it is another.
    from: Option<String>,
    /// What the person ticked or not, as they saw it then, by the number of the want.
    ticks: HashMap<usize, Line>,
    found: Found,
    which: Which,
    /// The lines that are listed. One that is not ticked any more stays until something else is picked.
    shown: Rc<Vec<usize>>,
    /// Which of these the keys are at.
    at: usize,
    keys: Option<FocusHandle>,
    scroll: UniformListScrollHandle,
    /// The open databases were looked at since the dialog opened.
    looked: bool,
    installed: bool,
    /// The agent that changes this database now, as a sentence, or "".
    in_way: String,
    step: Step,
}

#[derive(Clone, Copy, PartialEq)]
enum Which {
    All,
    Ticked,
    Not,
}

enum Step {
    /// IDA is asked, or it is not known yet which one.
    Look,
    Pick,
    /// The person shall save in IDA first. When that was done last, as this came on the screen.
    Save(u64),
    Work { back: bool, done: usize, of: usize, busy: bool, stop: Rc<Cell<bool>> },
    Said(Said),
    Not(String),
}

/// How it went, as `hand.mjs` tells it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Said {
    #[serde(skip)]
    go: String,
    /// The go that was put back.
    #[serde(skip)]
    back: Option<String>,
    /// Why it ended early, or "".
    #[serde(skip)]
    early: String,
    /// The history did not say this. It ended, and these are the numbers of who wrote.
    #[serde(skip)]
    lost: bool,
    /// Changes were taken back, or came again after that.
    #[serde(skip)]
    taken: bool,
    names: usize,
    comments: usize,
    /// Declarations and bytes.
    others: usize,
    /// So many places that is, for two comments can be at one.
    places: usize,
    /// So many nobody knows of.
    open: usize,
    /// It did not come to so many.
    rest: usize,
    left: Vec<Left>,
}

/// One about which there is something to say. `done`: it is in, but not as it was proposed.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Left {
    kind: String,
    ea: String,
    new: String,
    why: String,
    done: bool,
}

/// Places of one go of which nobody knows whether they are in IDA, because it did not answer or Luma was ended.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Open {
    go: String,
    database: String,
    sum: String,
    base: String,
    places: Vec<Value>,
}

impl Open {
    fn is_in(&self, h: &Here) -> bool {
        hex(&self.base).is_some_and(|base| door::alike(h, &Here { database: self.database.clone(), sum: self.sum.clone(), base, ..Default::default() }))
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn base(h: &Here) -> String {
    format!("0x{:x}", h.base)
}

/// Whether the person is asked to save first: many places change, and what was saved is not from just now.
fn save_first(places: usize, saved: u64, now: u64) -> bool {
    places > crate::idalog::MANY && crate::old(saved, now, FRESH)
}

/// Which of the open databases this is about, as far as that can be told: by the checksums of findings, by where the agents
/// of a list `worked`, or because no other is open.
fn into(wants: &[Want], worked: &Result<usize, Option<String>>, open: &[Here]) -> Option<usize> {
    let from = |h: &Here| wants.iter().filter(|w| w.from.as_ref().is_some_and(|f| !f.sum.is_empty() && f.sum == h.sum)).count();
    let most = open.iter().map(from).max().filter(|n| *n > 0);
    // The same program can be open twice, from two files.
    let mut best = (0..open.len()).filter(|at| Some(from(&open[*at])) == most);
    let by_sum = best.next().filter(|_| best.next().is_none());
    worked.as_ref().ok().copied().or(by_sum).or_else(|| (open.len() == 1).then_some(0))
}

/// What the agents of a list worked in, if that is another database than this one.
fn other(worked: Result<usize, Option<String>>, open: &[Here], to: &Here) -> Option<String> {
    match worked {
        Ok(at) => open.get(at).filter(|h| !door::alike(h, to)).map(|h| view::called(h, open)),
        Err(name) => name,
    }
}

/// That there are more findings than the dialog takes, or "".
fn too_many(taken: usize, found: usize) -> String {
    if found > taken { format!("Only the first {taken} of {found} are here. Pick a program or a kind on the page for the others.") } else { String::new() }
}

/// Asks the history, from something that runs beside the window.
async fn ask(this: &WeakEntity<Luma>, ask: Value, cx: &mut AsyncWindowContext) -> Result<Value, String> {
    let answer = this.update(cx, |this, _| this.history.ask(ask)).ok().flatten().ok_or(NO_HISTORY)?;
    match answer.await {
        Ok(mut answer) if answer["ok"] == true => Ok(answer["data"].take()),
        Ok(answer) => Err(answer["error"].as_str().unwrap_or("That did not work.").to_string()),
        Err(_) => Err(NO_HISTORY.into()),
    }
}

/// Has IDA do something, beside the window.
async fn ida(to: &Here, what: &'static str, first: bool, places: Vec<Value>, cx: &AsyncWindowContext) -> Result<Vec<Value>, Not> {
    cx.background_spawn(door::ask(folder(), to.clone(), what, first, places)).await
}

/// The findings that a dialog is about, and how many there are.
async fn findings(this: &WeakEntity<Luma>, source: Source, cx: &mut AsyncWindowContext) -> Result<(Vec<Want>, usize), String> {
    let (ids, found) = match source {
        Source::Shown(filters) => {
            let said = ask(this, filters, cx).await?;
            (said["list"].as_array().into_iter().flatten().filter_map(|f| f["id"].as_u64()).collect(), said["found"].as_u64().unwrap_or(0) as usize)
        }
        Source::Findings(ids) => (ids, 0),
        Source::List(_) | Source::Back(_) => (vec![], 0),
    };
    let said = ask(this, json!({ "op": "hand_findings", "ids": ids }), cx).await?;
    let wants: Vec<_> = said.as_array().into_iter().flatten().map(finding).collect();
    if wants.is_empty() { Err("These findings are gone.".into()) } else { Ok((wants, found)) }
}

/// What IDA and the history say about each of these, for names that shall go in.
async fn looked(this: &WeakEntity<Luma>, to: &Here, wants: &[Want], cx: &mut AsyncWindowContext) -> Result<(Vec<Value>, Known), String> {
    let known = ask(this, json!({ "op": "hand_known", "database": to.database }), cx).await?;
    let mut seen = vec![Value::Null; wants.len()];
    let there: Vec<_> = wants.iter().enumerate().filter_map(|(i, w)| Some((i, lines::ea(w, to)?))).collect();
    for part in there.chunks(LOOK) {
        let places = part.iter().map(|(i, ea)| json!({ "ea": format!("0x{ea:x}"), "name": wants[*i].name.as_deref().map(lines::named).unwrap_or_default() })).collect();
        let said = ida(to, "look", false, places, cx).await.map_err(|why| why.words())?;
        part.iter().zip(said).for_each(|((i, _), said)| seen[*i] = said);
    }
    Ok((seen, serde_json::from_value(known).unwrap_or_default()))
}

/// What stands now at each place where something is taken back.
async fn stands(to: &Here, past: &Past, cx: &AsyncWindowContext) -> Result<Vec<Value>, String> {
    let mut seen = vec![];
    // Up to three things are asked about each.
    for part in past.places.chunks(LOOK / 3) {
        let asks: Vec<_> = part.iter().map(|s| s.asks()).collect();
        let mut said = ida(to, "read", false, asks.concat(), cx).await.map_err(|why| why.words())?.into_iter();
        seen.extend(asks.iter().map(|a| Value::Array(said.by_ref().take(a.len()).collect())));
    }
    Ok(seen)
}

/// Asks the plugin of each window what stood there before these calls changed it, and has the history keep that. Gives back
/// whether IDA has to be asked again soon.
async fn before(this: &WeakEntity<Luma>, calls: Vec<Call>, cx: &mut AsyncWindowContext) -> Result<bool, String> {
    let open = cx.background_spawn(async { door::here(&folder(), &[]) }).await;
    // The plugin of an older Luma remembers nothing.
    let whose: Vec<_> = calls.iter().map(|c| c.window(&open).filter(|at| open[*at].v >= KNOWS)).collect();
    let of = |at: Option<usize>| calls.iter().zip(&whose).filter(|(_, own)| **own == at).map(|(c, _)| c).collect::<Vec<_>>();
    let ids = |calls: &[&Call]| calls.iter().map(|c| c.id).collect::<Vec<_>>();
    let mut again = false;
    for (at, here) in open.iter().enumerate() {
        let own = of(Some(at));
        let Some(from) = own.iter().map(|c| c.began).min() else { continue };
        let end = own.iter().map(|c| if c.late { now() } else { c.ts }).max().unwrap_or(0);
        let said = cx.background_spawn(door::past(folder(), here.clone(), from, end)).await;
        let told = match said {
            Ok(mut said) => json!({ "op": "hand_past", "calls": ids(&own), "file": here.database, "sum": here.sum, "base": base(here), "since": said["since"], "lost": said["lost"], "changes": said["changes"].take() }),
            // It was closed a moment ago, and what it remembered is gone.
            Err(Not::Gone | Not::Other) => json!({ "op": "hand_past", "calls": ids(&own) }),
            Err(_) => {
                again = true;
                continue;
            }
        };
        ask(this, told, cx).await?;
    }
    let none = of(None);
    if !none.is_empty() {
        ask(this, json!({ "op": "hand_past", "calls": ids(&none) }), cx).await?;
    }
    Ok(again)
}

impl Luma {
    fn hand_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.background_spawn(async { door::forget(&folder()) }).detach();
        // Luma may have ended before it had asked.
        self.parts.hand.look = true;
        self.hand_unknown(window, cx);
    }

    fn hand_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The history runs again.
        if self.parts.hand.stale && self.history.stopped.is_none() {
            self.hand_unknown(window, cx);
        }
        if self.parts.hand.waits() {
            self.hand_read(window, cx);
        }
        if self.history.stopped.is_none() && (self.parts.hand.look || self.parts.hand.next.is_some_and(|at| at <= Instant::now())) {
            self.hand_before(window, cx);
        }
    }

    /// Agents changed something, so the plugin in IDA is asked what stood there before.
    pub fn hand_ask_past(&mut self) {
        self.parts.hand.look = true;
    }

    /// Asks the plugin about the calls that it was not asked about yet. No agent waits for that.
    fn hand_before(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let h = &mut self.parts.hand;
        if std::mem::replace(&mut h.looking, true) {
            return;
        }
        (h.look, h.next) = (false, None);
        cx.spawn_in(window, async move |this, cx| {
            let waits = ask(&this, json!({ "op": "hand_wait" }), cx).await;
            let calls: Vec<Call> = waits.as_ref().ok().and_then(|all| serde_json::from_value(all.clone()).ok()).unwrap_or_default();
            let (some, late) = (!calls.is_empty(), calls.iter().any(|c| c.late));
            let again = if some { before(&this, calls, cx).await } else { Ok(waits.is_err()) };
            let _ = this.update_in(cx, |this, _, cx| {
                let h = &mut this.parts.hand;
                h.looking = false;
                h.next = if again.unwrap_or(true) { Some(BUSY) } else { late.then_some(LATE) }.map(|wait| Instant::now() + wait);
                if some {
                    this.idalog_stale();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Asks the history what is not known.
    fn hand_unknown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.hand.stale = false;
        cx.spawn_in(window, async move |this, cx| {
            let open = ask(&this, json!({ "op": "hand_open" }), cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let h = &mut this.parts.hand;
                match open {
                    Ok(open) => h.open = serde_json::from_value(open).unwrap_or_default(),
                    Err(_) => h.stale = true,
                }
                let lost = h.sheet.as_ref().and_then(|s| if let Step::Said(said) = &s.step { said.lost.then(|| said.go.clone()) } else { None });
                if let Some(go) = lost.filter(|_| !h.stale) {
                    this.hand_told(go, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads again how a go went, for the dialog that says so.
    fn hand_told(&mut self, go: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let Ok(said) = ask(&this, json!({ "op": "hand_said", "go": go }), cx).await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(Step::Said(old)) = this.parts.hand.sheet.as_mut().map(|s| &mut s.step) && old.go == go {
                    let new: Said = serde_json::from_value(said).unwrap_or_default();
                    // That the history had ended is over.
                    let early = if old.lost && new.rest == 0 { String::new() } else { std::mem::take(&mut old.early) };
                    *old = Said { go, back: old.back.take(), early, taken: old.taken, ..new };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The button under a finding.
    pub fn hand_button(&self, id: u64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        use gpui_kit::component::button::ButtonVariants as _;
        look::button("finding-hand", "Put into IDA…").ghost().on_click(cx.listener(move |this, _, window, cx| this.hand_findings(Source::Findings(vec![id]), window, cx)))
    }

    /// All findings that these filters let through.
    pub fn hand_shown(&mut self, mut filters: Value, window: &mut Window, cx: &mut Context<Self>) {
        (filters["op"], filters["most"]) = ("findings".into(), MOST.into());
        self.hand_findings(Source::Shown(filters), window, cx);
    }

    /// Takes back what the history gives for `ask`, after a list with ticks. `about` says the same in words.
    pub fn hand_take_back(&mut self, ask: Value, about: String, window: &mut Window, cx: &mut Context<Self>) {
        self.hand_findings(Source::Back(Filter { ask, about }), window, cx);
    }

    fn hand_findings(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        let cwd = self.saved.project.clone().unwrap_or_default();
        if self.hand_sheet(source, cwd, window, cx) {
            self.hand_fetch(window, cx);
        }
    }

    /// Reads what can be taken back in the database with this `id`, or in that of the newest change.
    fn hand_past(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.parts.hand.sheet else { return };
        let Source::Back(Filter { ask: it, .. }) = &sheet.source else { return };
        let (number, mut it) = (sheet.id, it.clone());
        (it["op"], it["cwd"], it["file"]) = ("hand_back".into(), sheet.cwd.clone().into(), id.into());
        // Another list has other places under the same numbers.
        sheet.ticks.clear();
        (sheet.step, sheet.to, sheet.looked, sheet.wants, sheet.found) = (Step::Look, None, false, Default::default(), Found::default());
        sheet.show(Which::All);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let said = ask(&this, it, cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let past = said.map(|said| serde_json::from_value::<Past>(said).unwrap_or_default()).map(|mut past| {
                    for spot in &mut past.places {
                        spot.by = this.hand_who(&spot.chat);
                        if let Some(later) = &mut spot.later {
                            later.by = this.hand_who(&later.chat);
                        }
                    }
                    past
                });
                let Some(sheet) = this.parts.hand.sheet.as_mut().filter(|s| s.id == number) else { return };
                match past {
                    Ok(past) => {
                        sheet.cut = if past.cut > 0 { format!("Only the newest {} of {} are here. Take these back first, then the others.", past.places.len(), past.places.len() + past.cut) } else { String::new() };
                        (sheet.wants, sheet.back) = (Rc::new(past.wants()), Rc::new(past));
                        if sheet.wants.is_empty() {
                            sheet.step = Step::Pick;
                        }
                    }
                    Err(why) => sheet.step = Step::Not(why),
                }
                this.hand_read(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Who set something, by the chat that it stands under in the history.
    fn hand_who(&self, chat: &str) -> String {
        if ["you", "back"].contains(&chat) { "You".into() } else { format!("“{}”", self.idalog_chat(chat)) }
    }

    /// Reads the findings that the dialog is about.
    fn hand_fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.parts.hand.sheet else { return };
        if sheet.taking() {
            let id = sheet.back.id.clone();
            return self.hand_past(id, window, cx);
        }
        sheet.step = Step::Look;
        let (id, source) = (sheet.id, sheet.source.clone());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let said = findings(&this, source, cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Another one may be open by now.
                let Some(sheet) = this.parts.hand.sheet.as_mut().filter(|s| s.id == id) else { return };
                match said {
                    Ok((wants, found)) => (sheet.cut, sheet.wants) = (too_many(wants.len(), found), Rc::new(wants)),
                    Err(why) => sheet.step = Step::Not(why),
                }
                this.hand_read(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Tries once more what did not work.
    fn hand_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.parts.hand.sheet.as_ref().map(|s| (s.wants.is_empty(), s.to.clone())) {
            Some((true, _)) => self.hand_fetch(window, cx),
            Some((_, to)) => self.hand_look(to, window, cx),
            None => {}
        }
    }

    /// What a list found out.
    pub fn hand_list(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.many_taken(id) else { return };
        if !self.hand_sheet(Source::List(id), list.folder, window, cx) {
            return;
        }
        let Some(sheet) = &mut self.parts.hand.sheet else { return };
        let (name, note, address) = list.guessed;
        // The field that has an address in most rows, and of several the one that is called so.
        let have = |at: usize| list.rows.iter().filter(|(row, _)| row.get(at).is_some_and(|text| lines::place(text) != At::None)).count();
        sheet.address = (0..list.fields.len()).rev().max_by_key(|at| (have(*at), Some(*at) == address)).unwrap_or(0);
        (sheet.name, sheet.note) = (name.filter(|at| *at != sheet.address), note);
        (sheet.fields, sheet.rows) = (list.fields, Rc::new(list.rows));
        sheet.wants = Rc::new(sheet.rows_as_wants());
        self.hand_read(window, cx);
    }

    /// Opens the dialog, still empty. Not while something is being written, for that has a dialog of its own.
    fn hand_sheet(&mut self, source: Source, cwd: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.parts.hand.going.is_some() {
            self.fail("Names are being put into IDA right now. Wait until that is done.".into(), window, cx);
            return false;
        }
        self.parts.doors.look();
        self.parts.hand.asked += 1;
        self.parts.hand.sheet = Some(Sheet {
            id: self.parts.hand.asked, source, cwd, fields: vec![], rows: Default::default(), name: None, note: None, address: 0, wants: Default::default(), cut: String::new(), to: None, seen: vec![], known: Known::default(), back: Default::default(), trust: None, from: None,
            ticks: HashMap::new(), found: Found::default(), which: Which::All, shown: Default::default(), at: 0, keys: Some(cx.focus_handle().tab_index(0).tab_stop(true)), scroll: UniformListScrollHandle::new(), looked: false, installed: false, in_way: String::new(), step: Step::Look,
        });
        cx.notify();
        true
    }

    /// Reads which databases are open.
    fn hand_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.parts.hand.reading, true) {
            return;
        }
        let before = self.parts.hand.here.clone();
        cx.spawn_in(window, async move |this, cx| {
            let here = cx.background_spawn(async move { door::here(&folder(), &before) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.hand.reading = false;
                this.hand_saw(here, window, cx);
            });
        })
        .detach();
    }

    fn hand_saw(&mut self, here: Vec<Here>, window: &mut Window, cx: &mut Context<Self>) {
        let new = self.parts.hand.here != here;
        if new {
            self.parts.hand.here = here;
            cx.notify();
        }
        self.hand_settle(window, cx);
        let h = &mut self.parts.hand;
        let Some(sheet) = h.sheet.as_mut().filter(|s| !s.wants.is_empty()) else { return };
        // The same database may be open in another IDA by now, and what is in it can be put back there.
        if let (Step::Said(_), Some(to)) = (&sheet.step, &mut sheet.to) {
            if let Some(now) = h.here.iter().find(|h| door::alike(h, to)) {
                *to = now.clone();
            }
            return self.hand_in_way(window, cx);
        }
        if matches!(sheet.step, Step::Work { .. }) {
            return;
        }
        let first = !std::mem::replace(&mut sheet.looked, true);
        if first {
            cx.notify();
        }
        let same = sheet.to.as_ref().and_then(|to| h.here.iter().find(|h| door::same(h, to))).cloned();
        if same.is_some() {
            // It may have been saved.
            sheet.to = same;
            return self.hand_in_way(window, cx);
        }
        let closed = sheet.to.is_some();
        // To look through a long list takes a moment, so not each time.
        if !(closed || new || first) {
            return;
        }
        let to = if sheet.taking() {
            sheet.back.window(&h.here).ok().cloned()
        } else {
            let wants = sheet.wants.clone();
            into(&wants, &self.hand_worked(), &self.parts.hand.here).map(|at| self.parts.hand.here[at].clone())
        };
        if closed || to.is_some() {
            self.hand_look(to, window, cx);
        }
    }

    /// Where the agents of a list worked, by the first of its rows that tells: which of the open databases that is, or what it
    /// is called if it is not open.
    fn hand_worked(&self) -> Result<usize, Option<String>> {
        let sheet = self.parts.hand.sheet.as_ref().ok_or(None)?;
        let Source::List(id) = sheet.source else { return Err(None) };
        let of = |(row, chat): &(Vec<String>, String)| (self.goto_row(id, chat, row.iter()), chat.clone());
        let (places, chat): (Vec<Place>, String) = sheet.rows.iter().map(of).find(|(places, _)| !places.is_empty()).ok_or(None)?;
        self.goto_among(&places, &chat, &self.parts.hand.here)
    }

    /// Asks IDA what stands at each place, and then works out the lines.
    fn hand_look(&mut self, to: Option<Here>, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.hand.asked += 1;
        let from = to.as_ref().and_then(|to| other(self.hand_worked(), &self.parts.hand.here, to));
        let (asked, Some(sheet)) = (self.parts.hand.asked, &mut self.parts.hand.sheet) else { return };
        sheet.turn_to(to.clone());
        (sheet.from, sheet.step, sheet.found, sheet.shown) = (from, Step::Look, Found::default(), Default::default());
        sheet.in_way.clear();
        cx.notify();
        let Some(to) = to else { return };
        let (wants, past) = (sheet.wants.clone(), sheet.taking().then(|| sheet.back.clone()));
        cx.spawn_in(window, async move |this, cx| {
            let said = match past {
                Some(past) => stands(&to, &past, cx).await.map(|seen| (seen, Known::default())),
                None => looked(&this, &to, &wants, cx).await,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(sheet) = this.parts.hand.sheet.as_mut().filter(|_| this.parts.hand.asked == asked) else { return };
                match said {
                    Err(why) => sheet.step = Step::Not(why),
                    Ok(said) => {
                        (sheet.seen, sheet.known) = said;
                        sheet.step = Step::Pick;
                        sheet.sort();
                        // So that the arrows and Space work at once.
                        if let Some(keys) = &sheet.keys {
                            keys.focus(window, cx);
                        }
                        this.hand_in_way(window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Looks whether an agent changes this database now.
    fn hand_in_way(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = self.parts.hand.sheet.as_ref().and_then(|s| s.to.clone()) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(who) = ask(&this, json!({ "op": "hand_agents", "database": to.database }), cx).await else { return };
            let _ = this.update(cx, |this, cx| {
                let words = match who["chat"].as_str() {
                    None => String::new(),
                    Some(chat) if !chat.is_empty() && who["known"] == true => format!("“{}” is changing {} right now. Wait until its answer ends.", plain(&this.idalog_chat(chat)), plain(&look::folder(&to.database))),
                    Some(_) => "An agent is changing a database right now, and Luma cannot tell which one. Wait until its answer ends.".into(),
                };
                if let Some(sheet) = this.parts.hand.sheet.as_mut().filter(|s| s.in_way != words) {
                    sheet.in_way = words;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Puts in what is ticked, or asks first to save if that is much. `saved`: the person did, or does not want to.
    fn hand_put(&mut self, saved: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.parts.hand.sheet else { return };
        let (Some(to), mut sets) = (sheet.to.clone(), lines::sets(&sheet.found.lines)) else { return };
        if sheet.taking() {
            sets.sort_by_key(|p| back::rank(&p.set));
        }
        if sets.is_empty() || !sheet.in_way.is_empty() {
            return;
        }
        if !saved && save_first(sheet.ticked(), to.saved, now()) {
            sheet.step = Step::Save(to.saved);
            return cx.notify();
        }
        let places = sets.iter().map(|p| json!({ "kind": p.set.kind, "ea": format!("0x{:x}", p.ea), "was": p.set.was, "new": p.set.new })).collect();
        self.hand_write(None, places, window, cx);
    }

    /// Puts back what was there before. If that ended early, all of the go is tried again: what is back already stays so.
    fn hand_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Step::Said(said)) = self.parts.hand.sheet.as_ref().map(|s| &s.step) else { return };
        let (now, go) = (said.go.clone(), said.back.clone().unwrap_or_else(|| said.go.clone()));
        cx.spawn_in(window, async move |this, cx| {
            let places = ask(&this, json!({ "op": "hand_go", "go": go }), cx).await;
            let _ = this.update_in(cx, |this, window, cx| match places {
                Ok(Value::Array(places)) if this.parts.hand.is_over(&now) => this.hand_write(Some(go), places, window, cx),
                Err(why) => this.fail(why, window, cx),
                _ => {}
            });
        })
        .detach();
    }

    /// Has it written, and says how it went. `back`: the go that is put back.
    fn hand_write(&mut self, back: Option<String>, places: Vec<Value>, window: &mut Window, cx: &mut Context<Self>) {
        let h = &mut self.parts.hand;
        let (None, Some(sheet)) = (&h.going, &mut h.sheet) else { return };
        let Some(to) = sheet.to.clone() else { return };
        let (id, go, stop, taken) = (sheet.id, uuid::Uuid::new_v4().simple().to_string(), Rc::new(Cell::new(false)), sheet.taking());
        let before = std::mem::replace(&mut sheet.step, Step::Work { back: back.is_some(), done: 0, of: places.len(), busy: false, stop: stop.clone() });
        sheet.in_way.clear();
        h.going = Some(go.clone());
        h.asked += 1;
        let tool = if back.is_some() { "undo" } else if taken { "take back" } else { "put into IDA" };
        let plan = json!({ "op": "hand_plan", "cwd": sheet.cwd, "go": go, "tool": tool, "chat": if taken { "back" } else { "you" }, "database": to.database, "sum": to.sum, "base": base(&to), "places": places });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let tell = |done: usize, busy: bool| {
                let _ = this.update(&mut cx.clone(), |this, cx| {
                    if let Some(Step::Work { done: d, busy: b, .. }) = this.parts.hand.sheet.as_mut().map(|s| &mut s.step) {
                        (*d, *b) = (done, busy);
                    }
                    cx.notify();
                });
            };
            let came = write::write(plan, &stop, GOES_ON, async |it| ask(&this, it, &mut cx.clone()).await, async |first, part| ida(&to, "put", first, part, &*cx).await, async || cx.background_executor().timer(AGAIN).await, tell).await;
            let said = ask(&this, json!({ "op": "hand_said", "go": go }), cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.hand.going = None;
                this.idalog_stale();
                this.goto_stale();
                match came {
                    Ok(end) => {
                        let told = said.ok().and_then(|said| serde_json::from_value::<Said>(said).ok());
                        let lost = told.is_none();
                        let said = told.unwrap_or(Said { names: end.names, comments: end.comments, others: end.others, places: end.names + end.comments + end.others, open: end.open, rest: end.rest, ..Default::default() });
                        this.hand_over(id, Said { go, back, early: end.early, lost, taken, ..said }, &to, window, cx);
                    }
                    Err(why) => this.hand_never(id, why, before, window, cx),
                }
                this.hand_unknown(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Nothing was begun, so all is as it was before. `step`: what was on the screen then.
    fn hand_never(&mut self, id: usize, why: Never, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.parts.hand.sheet.as_mut().filter(|s| s.id == id);
        match (why, sheet) {
            // The next look says who that is, or that they are done.
            (Never::Held, Some(sheet)) => {
                sheet.in_way = "An agent began to change something in IDA a moment ago. Wait until its answer ends.".into();
                sheet.step = if matches!(step, Step::Said(_)) { step } else { Step::Pick };
            }
            (Never::Because(why), Some(sheet)) if matches!(step, Step::Said(_)) => {
                sheet.step = step;
                self.fail(why, window, cx);
            }
            (Never::Because(why), Some(sheet)) => sheet.step = Step::Not(why),
            (Never::Because(why), None) => self.fail(format!("Nothing was changed in IDA. {why}"), window, cx),
            (Never::Held, None) => self.fail("Nothing was changed in IDA, for an agent began to change something there a moment ago.".into(), window, cx),
        }
    }

    /// Says how it went, in the dialog or, if that was closed, beside whatever is open.
    fn hand_over(&mut self, id: usize, said: Said, to: &Here, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sheet) = self.parts.hand.sheet.as_mut().filter(|s| s.id == id) {
            sheet.step = Step::Said(said);
            return;
        }
        let out = said.left.iter().filter(|l| !l.done).count();
        let left = (out > 0).then(|| format!("{} left out. The page IDA changes says why.", if out == 1 { "One was".into() } else { format!("{out} were") }));
        let rest = Some(view::ended(&said)).filter(|text| !text.is_empty());
        let there = self.parts.hand.here.iter().any(|h| door::same(h, to));
        let save = said.some().then(|| view::save(to, there));
        let open = (said.open > 0).then(|| format!("Luma does not know yet about {}. It looks as soon as IDA answers.", view::places(said.open)));
        let text = [Some(told(&said, there) + "."), save, rest, left, open].into_iter().flatten().collect::<Vec<_>>().join(" ");
        let notice = if out + said.open + said.rest == 0 && said.early.is_empty() { Notification::success(text) } else { Notification::warning(text) };
        window.push_notification(notice.autohide(false), cx);
    }

    /// Looks at places that nobody knows of, as soon as their database is open.
    fn hand_settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let h = &mut self.parts.hand;
        let some = h.open.iter().find_map(|open| Some((open.clone(), h.here.iter().find(|h| open.is_in(h))?.clone())));
        let Some((open, to)) = some.filter(|_| h.going.is_none() && !h.settling) else { return };
        h.settling = true;
        cx.spawn_in(window, async move |this, cx| {
            let mut marks = vec![];
            for part in open.places.chunks(LOOK) {
                match ida(&to, "read", false, part.to_vec(), cx).await {
                    Ok(now) => marks.extend(part.iter().zip(&now).map(|(place, now)| settled(place, now))),
                    Err(_) => break,
                }
            }
            let some = !marks.is_empty() && ask(&this, json!({ "op": "hand_done", "marks": marks }), cx).await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.hand.settling = false;
                if !some {
                    return;
                }
                this.idalog_stale();
                this.hand_told(open.go, window, cx);
                this.hand_unknown(window, cx);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Hand {
    /// Whether something is being written now.
    pub fn works(&self) -> bool {
        self.going.is_some()
    }

    /// Whether the dialog says how this went.
    fn is_over(&self, go: &str) -> bool {
        matches!(self.sheet.as_ref().map(|s| &s.step), Some(Step::Said(said)) if said.go == go)
    }
}

/// A finding, as the history gives it.
fn finding(f: &Value) -> Want {
    let word = |key: &str| f[key].as_str().unwrap_or_default().to_string();
    let base = f["base"] == true;
    Want {
        at: hex(&word("rva")).map_or(At::None, |at| if base { At::Rva(at, String::new()) } else { At::Ea(at) }),
        // What a structure is called does not belong on an address.
        name: matches!(f["kind"].as_str(), Some("function" | "global")).then(|| word("name")),
        note: word("claim"),
        doubt: if f["status"] == "wrong" { lines::WRONG } else if f["doubt"] == true { lines::DOUBTED } else if f["status"] == "guess" { lines::GUESS } else { "" },
        from: Some(From { title: word("name"), program: word("program"), version: word("version"), sum: word("sum"), base }),
    }
}

impl Said {
    /// Whether something was changed in IDA.
    fn some(&self) -> bool {
        self.names + self.comments + self.others > 0
    }
}

impl Sheet {
    fn rows_as_wants(&self) -> Vec<Want> {
        let text = |row: &[String], at: Option<usize>| at.and_then(|at| row.get(at)).cloned();
        self.rows.iter().map(|(row, _)| Want { at: lines::place(&text(row, Some(self.address)).unwrap_or_default()), name: text(row, self.name), note: text(row, self.note).unwrap_or_default(), doubt: "", from: None }).collect()
    }

    fn turn_to(&mut self, to: Option<Here>) {
        // What the person ticked was for that database. What they took away is right in none.
        if !matches!((&self.to, &to), (Some(was), Some(to)) if door::alike(was, to)) {
            self.ticks.retain(|_, chose| !chose.on);
        }
        self.to = to;
    }

    /// Whether something is taken back, and not put in.
    fn taking(&self) -> bool {
        matches!(self.source, Source::Back(_))
    }

    fn title(&self) -> &'static str {
        if self.taking() { "Take back in IDA" } else { "Put into IDA" }
    }

    /// Works out the lines from what is known now.
    fn sort(&mut self) {
        let Some(to) = &self.to else { return };
        let trust = self.trust.as_ref().is_some_and(|sure| door::alike(sure, to));
        self.found = if self.taking() { back::lines(&self.back.places, &self.seen) } else { lines::lines(&self.wants, &self.seen, &self.known, trust, self.from.is_some(), to) };
        for line in &mut self.found.lines {
            line.on = line.stays_on(self.ticks.get(&line.want));
        }
        self.show(self.which);
    }

    /// The person ticked a line or took that away.
    fn tick(&mut self, at: usize, on: bool) {
        if let Some(line) = self.found.lines.get_mut(at).filter(|l| l.can) {
            line.on = on;
            self.ticks.insert(line.want, line.clone());
        }
    }

    fn tick_none(&mut self) {
        (0..self.found.lines.len()).for_each(|at| self.tick(at, false));
    }

    /// The person says that it is the right build. What was held back goes by what was suggested then.
    fn trusted(&mut self) {
        for line in self.found.lines.iter().filter(|l| l.held) {
            self.ticks.remove(&line.want);
        }
        self.trust = self.to.clone();
        self.sort();
    }

    fn show(&mut self, which: Which) {
        self.which = which;
        let fits = |l: &Line| match which {
            Which::All => true,
            Which::Ticked => l.on,
            Which::Not => !l.on,
        };
        self.shown = Rc::new(self.found.lines.iter().enumerate().filter(|(_, l)| fits(l)).map(|(i, _)| i).collect());
        self.at = self.at.min(self.shown.len().saturating_sub(1));
    }

    /// What a key does in the list, and whether it is one of its keys.
    fn key(&mut self, key: &str) -> bool {
        const PAGE: usize = 8;
        let last = self.shown.len().saturating_sub(1);
        self.at = match key {
            "up" => self.at.saturating_sub(1),
            "down" => self.at + 1,
            "pageup" => self.at.saturating_sub(PAGE),
            "pagedown" => self.at + PAGE,
            "home" => 0,
            "end" => last,
            "space" => {
                if let Some(at) = self.shown.get(self.at).copied() {
                    self.tick(at, self.found.lines.get(at).is_some_and(|l| !l.on));
                }
                self.at
            }
            _ => return false,
        }
        .min(last);
        self.scroll.scroll_to_item(self.at, ScrollStrategy::Nearest);
        true
    }

    fn ticked(&self) -> usize {
        self.found.lines.iter().filter(|l| l.on && l.can).count()
    }
}

#[cfg(test)]
mod tests {
    use super::lines::{self, At, Found, From, Known, Want};
    use super::{Call, FRESH, Sheet, Source, Step, Which, finding, into, other, save_first, too_many};
    use crate::goto::Here;
    use gpui_kit::UniformListScrollHandle;
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::rc::Rc;

    fn here(database: &str, sum: &str) -> Here {
        Here { database: format!("D:\\work\\{database}"), sum: sum.into(), base: 0x140000000, min: 0x140001000, end: 0x140100000, ..Default::default() }
    }

    fn of(sum: &str) -> Want {
        Want { at: At::Rva(0x1000, String::new()), name: None, note: String::new(), doubt: "", from: Some(From { sum: sum.into(), ..Default::default() }) }
    }

    #[test]
    fn the_database_is_chosen_only_where_that_is_certain() {
        let (a, b, twin) = (here("a.exe.i64", "aaaaaaaaaaaa"), here("b.exe.i64", "bbbbbbbbbbbb"), here("copy.i64", "aaaaaaaaaaaa"));
        let none = Err(None);
        assert_eq!([into(&[], &none, &[]), into(&[], &none, &[a.clone()]), into(&[], &none, &[a.clone(), b.clone()])], [None, Some(0), None]);
        // By the checksum that most findings have. Not if two windows have that one, and an empty one says nothing.
        let wants = [of("bbbbbbbbbbbb"), of("bbbbbbbbbbbb"), of("aaaaaaaaaaaa"), of("")];
        assert_eq!([into(&wants, &none, &[a.clone(), b.clone()]), into(&wants[2..], &none, &[a.clone(), b.clone(), twin]), into(&wants[3..], &none, &[here("c.i64", ""), b.clone()])], [Some(1), None, None]);
        // By where the agents of a list worked. If that one is closed, the only one that is open is shown, with a question.
        assert_eq!([into(&[], &Ok(1), &[a.clone(), b.clone()]), into(&[], &Err(Some("c.exe".into())), &[a, b])], [Some(1), None]);
    }

    #[test]
    fn a_list_asks_only_about_another_database_than_its_own() {
        let open = [here("a.exe.i64", "aaaaaaaaaaaa"), here("b.exe.i64", "bbbbbbbbbbbb")];
        assert_eq!([other(Ok(0), &open, &open[0]), other(Ok(0), &open, &open[1])], [None, Some("a.exe.i64".into())]);
        assert_eq!([other(Err(Some("c.exe".into())), &open, &open[0]), other(Err(None), &open, &open[0])], [Some("c.exe".into()), None]);
    }

    #[test]
    fn a_save_counts_only_if_it_is_from_just_now() {
        let now = 1_800_000_000_000;
        assert_eq!([(50, 0), (51, 0), (51, now - FRESH), (51, now - FRESH - 1)].map(|(n, saved)| save_first(n, saved, now)), [false, true, false, true]);
        // The clock of a drive in the network is ahead.
        assert!(save_first(51, now + 600_000, now));
    }

    #[test]
    fn the_window_of_a_call_is_found_only_where_that_is_certain() {
        let (a, b) = (here("a.exe.i64", "aaaaaaaaaaaa"), here("b.exe.i64", "bbbbbbbbbbbb"));
        let of = |file: &str, wide, open: &[Here]| Call { file: file.into(), wide, ..Default::default() }.window(open);
        let both = [a.clone(), b.clone()];
        assert_eq!([of("d:/WORK/b.exe.i64", false, &both), of("D:\\other\\b.exe.i64", false, &both), of("b.exe", true, &both), of("c.exe", false, &both)], [Some(1), None, Some(1), None]);
        // Two of that name are open. And a server that does not say which file it is about.
        assert_eq!(of("a.exe.i64", false, &[a.clone(), Here { database: "E:\\a.exe.i64".into(), ..b }]), None);
        assert_eq!([of("", false, &both), of("", false, &[a.clone()]), of("", true, &[a])], [None, Some(0), None]);
    }

    #[test]
    fn it_is_said_that_there_are_more() {
        assert_eq!([too_many(12, 12), too_many(1, 0)], ["", ""]);
        assert!(too_many(5000, 6000).starts_with("Only the first 5000 of 6000 are here."));
    }

    #[test]
    fn what_the_person_ticked_lives_as_long_as_the_dialog() {
        let (a, b) = (here("a.exe.i64", "aaaaaaaaaaaa"), here("b.exe.i64", ""));
        let row = |i: usize| Want { at: At::Ea(0x140001000 + 0x100 * i as u64), name: Some(format!("Name{i}")), note: String::new(), doubt: "", from: Some(From { program: "a.exe".into(), version: "1.0".into(), sum: if i == 3 { String::new() } else { "aaaaaaaaaaaa".into() }, base: true, ..Default::default() }) };
        let seen = |i: usize| json!({ "ea": format!("0x{:x}", 0x140001000 + 0x100 * i), "name": if i == 2 { "Mine" } else { "" }, "func": "start", "how": "rfcmt", "cmt": "" });
        let mut sheet = Sheet {
            id: 1, source: Source::Findings(vec![]), cwd: String::new(), fields: vec![], rows: Default::default(), name: None, note: None, address: 0, wants: Rc::new((0..4).map(row).collect()), cut: String::new(), to: Some(Here { program: "a.exe".into(), ..a.clone() }), seen: (0..4).map(seen).collect(), known: Known::default(), back: Default::default(), trust: None, from: None,
            ticks: HashMap::new(), found: Found::default(), which: Which::All, shown: Default::default(), at: 0, keys: None, scroll: UniformListScrollHandle::new(), looked: true, installed: false, in_way: String::new(), step: Step::Pick,
        };
        let on = |sheet: &Sheet| sheet.found.lines.iter().map(|l| l.on).collect::<Vec<_>>();
        sheet.sort();
        // The third one has a name of the person's, and the last does not say which build it is from.
        assert_eq!((on(&sheet), sheet.found.held), (vec![true, true, false, false], 1));
        sheet.tick(0, false);
        sheet.tick(2, true);
        sheet.sort();
        assert_eq!(on(&sheet), [false, true, true, false]);
        // "Tick none", and then "Tick them" about what is held back.
        sheet.tick_none();
        sheet.sort();
        assert_eq!((on(&sheet), sheet.found.held), (vec![false; 4], 1));
        sheet.trusted();
        assert_eq!((on(&sheet), sheet.found.held), (vec![false, false, false, true], 0));
        // It was said about that database, not about another one.
        sheet.tick(3, true);
        sheet.turn_to(Some(Here { program: "a.exe".into(), ..b }));
        sheet.sort();
        assert_eq!((on(&sheet), sheet.found.held), (vec![false; 4], 3));
        // Back in the first one it still is.
        sheet.turn_to(Some(Here { program: "a.exe".into(), ..a }));
        sheet.sort();
        assert_eq!(on(&sheet), [false, false, false, true]);
        // By the keys, also what is not on the screen, and not beyond the end.
        assert!(sheet.key("end") && sheet.key("down") && sheet.key("space") && !sheet.key("x"));
        assert_eq!((sheet.at, on(&sheet)), (3, vec![false; 4]));
        assert!(sheet.key("home") && sheet.key("up") && sheet.key("space"));
        assert_eq!((sheet.at, on(&sheet)), (0, vec![true, false, false, false]));
    }

    #[test]
    fn a_finding_says_what_it_can_be_used_for() {
        let made = |more: Value| {
            let mut f = json!({ "name": "Update", "claim": "Runs.", "kind": "function", "status": "checked", "doubt": false, "program": "demo.exe", "version": "1.0", "sum": "3f2a9c01b7de", "rva": "0x1000", "base": true });
            f.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            finding(&f)
        };
        assert_eq!((made(json!({})).at, made(json!({})).name.as_deref(), made(json!({})).doubt), (At::Rva(0x1000, String::new()), Some("Update"), ""));
        assert_eq!([made(json!({ "base": false })).at, made(json!({ "rva": "" })).at], [At::Ea(0x1000), At::None]);
        assert_eq!(made(json!({ "kind": "structure" })).name, None);
        assert_eq!([made(json!({ "status": "guess" })).doubt, made(json!({ "doubt": true, "status": "guess" })).doubt, made(json!({ "status": "wrong", "doubt": true })).doubt], [lines::GUESS, lines::DOUBTED, lines::WRONG]);
    }
}
