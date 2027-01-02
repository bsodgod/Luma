//! The page "Needs you": all that runs in any folder, what waits for an answer, and what ended while nobody looked.
//! The notices of Windows are in `notice.rs`; they and the sign next to the clock are made of the same rows.

mod draw;
mod keys;
mod later;
mod told;

use crate::board::{first_line, place};
use crate::chat::Chat;
use crate::chat::start::Start;
use crate::features::{self, BARE, Event, Feature, Phone, Sheet};
use crate::keep::Kept;
use crate::look::*;
use crate::notice::{News, Out};
use crate::omp::{Ask, Mode};
use crate::saved::Known;
use crate::squad::{Phase, Squad, State};
use crate::{Page, Luma};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
pub use later::DUE;
use later::{Later, Until};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

pub const PAGE: Page = Page::More("work");

pub const FEATURE: Feature = Feature {
    id: "work",
    page: Some(Sheet {
        name: "Needs you",
        title: "Needs you",
        about: "Chats and swarms of every folder.",
        icon: "inbox",
        project: false,
        key: "alt-shift-w",
        draw: Luma::work_page,
        actions: None,
        badge: Some(|this| match this.rows().iter().filter(|r| r.group == Group::Asks).count() {
            0 => Default::default(),
            n => (n.to_string(), Some(WAIT)),
        }),
        menu: None,
        opened: Some(|this, _, cx| {
            (this.parts.work.marked, this.parts.work.all) = (None, false);
            this.drop_notice(DUE, cx);
        }),
    }),
    beat: Some(Luma::work_beat),
    news: Some(Luma::work_news),
    settings: &[(crate::settings::Part::General, Luma::notice_text)],
    phone: Some(Phone { told: |this, _| this.told_work(), act: Luma::work_from_phone }),
    pressed: Some(Luma::notice_pressed),
    hushes: Some(Luma::later_aside),
    chat_menu: Some(Luma::later_rows),
    dialog: Some((Luma::later_form, |this| this.parts.work.asking = None)),
    deeds: &[("later", "Set this chat or swarm aside…", "", Luma::later_ask_here)],
    loses: Some(|this, cx| (!this.parts.work.text.read(cx).value().trim().is_empty()).then(|| "What you are writing on the page Needs you is not started yet. Closing throws it away.".into())),
    ..BARE
};

/// Without a key or the mouse for this long, in milliseconds, the person is away.
const AWAY: u64 = 10 * 60_000;

/// The parts of the page, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Asks,
    /// The person is not done with it.
    Mine,
    Works,
    Done,
    Failed,
    /// It was set aside until later.
    Aside,
}

impl Group {
    const ALL: [(Self, &str); 6] = [(Self::Asks, "Needs you"), (Self::Mine, "Not done yet"), (Self::Works, "Working"), (Self::Done, "Done since you looked"), (Self::Failed, "Failed"), (Self::Aside, "Set aside")];

    /// It is at rest, and says how long ago that began.
    pub fn over(self) -> bool {
        self == Self::Mine || self.ended()
    }

    /// It leaves the page as soon as it was seen.
    fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed)
    }
}

/// One line of the page: a chat, or a swarm with all its agents.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub project: String,
    pub model: String,
    pub swarm: bool,
    pub group: Group,
    /// Since when, in milliseconds since 1970.
    pub at: u64,
    /// What it does, or what came of it.
    pub line: String,
    /// The feature whose hidden chat this is, or whose own thing.
    pub of: String,
    /// It is neither a chat nor a swarm. Its feature has it on its own page, and stops it there.
    pub own: bool,
}

/// A chat as it is now.
struct One<'a> {
    known: &'a Known,
    runs: bool,
    /// Since when it waits for an answer.
    asks: Option<u64>,
    since: u64,
    line: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum How {
    Done,
    Failed,
    Refused,
}

/// How something ended that the person has not looked at since.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Over {
    how: How,
    at: u64,
    /// In Luma's own words, never the model's.
    #[serde(default)]
    why: String,
    /// The first words of the answer, for a chat that leaves the memory to make room for others. They are not saved.
    #[serde(skip)]
    said: String,
    /// The history finds a refusal a moment after the end, by this number.
    #[serde(skip)]
    turn: u64,
}

/// What is kept in `work.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    /// By the id of the chat or the swarm. It goes as soon as the person has seen it.
    ended: BTreeMap<String, Over>,
    /// What was set aside, and what the person is not done with, by the same IDs.
    later: BTreeMap<String, Later>,
    show_text: bool,
}

/// What this page remembers.
pub struct Work {
    kept: Kept<Stored>,
    /// A moment on both clocks, for questions only know the one that has no date.
    begun: (Instant, u64),
    /// Since when the chats at work are at it.
    since: HashMap<String, u64>,
    /// The swarms whose agents show.
    open: HashSet<String>,
    /// The row the keys are for.
    marked: Option<String>,
    /// When a key last answered, or was held down since.
    answered: Option<Instant>,
    /// Also the older ones of what is over show.
    all: bool,
    drawn: RefCell<Vec<keys::Drawn>>,
    scroll: ScrollHandle,
    /// The notices that are out, and the questions there was one for or that were seen before that.
    pub out: Out,
    pub told: HashSet<String>,
    /// Since when nobody is there.
    away: Option<u64>,
    /// What happened meanwhile and since when, until it was read, and whether it is on screen.
    meanwhile: Option<(u64, String)>,
    read: bool,
    /// The last moment at which nobody was at the PC, and the last look at the clock.
    left: u64,
    beat: u64,
    /// The chat or swarm that the person is asked about: until when to set it aside.
    asking: Option<String>,
    /// What phones showed at the last beat.
    phones: Vec<String>,
    /// What the next chat starts with.
    text: Entity<TextareaState>,
    folder: Option<String>,
    model: Option<String>,
    mode: Mode,
    _heard: [Subscription; 2],
}

impl Work {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("Start something new").auto_grow(1, 6).submit_on_enter(true));
        let typing = cx.subscribe_in(&text, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } if !this.covered() => this.start_new(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        let out = Out::default();
        crate::notice::drop_notices_at_the_end(out.clone(), window, cx);
        Self {
            kept: Kept::load("work"),
            begun: (Instant::now(), now()),
            left: now(),
            beat: now(),
            asking: None,
            since: HashMap::new(),
            open: HashSet::new(),
            marked: None,
            answered: None,
            all: false,
            drawn: Default::default(),
            scroll: ScrollHandle::new(),
            out,
            told: HashSet::new(),
            away: None,
            meanwhile: None,
            read: false,
            phones: vec![],
            text,
            folder: None,
            model: None,
            mode: Mode::default(),
            _heard: [typing, keys::listen(window, cx)],
        }
    }

    /// Notices may say what is asked.
    pub fn shows_text(&self) -> bool {
        self.kept.now.show_text
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}

/// As much of a text as a line can show. An answer or a command may be one line of many pages.
fn words(text: &str) -> String {
    first_line(text.trim()).chars().take(200).collect()
}

/// The same of what a model said, without the signs that make it bold, code, a heading or a list. A single * or _ is
/// mostly part of a name.
fn plain(text: &str) -> String {
    let line = first_line(text.trim()).replace('`', "");
    // One that has no partner is part of a path.
    let line = if line.matches("**").count() % 2 == 0 { line.replace("**", "") } else { line };
    let sign = |s: &str| matches!(s, ">" | "-" | "*") || !s.is_empty() && s.chars().all(|c| c == '#');
    words(line.split_once(' ').filter(|l| sign(l.0)).map_or(&line, |l| l.1))
}

/// The swarm a chat belongs to, if it is still there.
fn home<'a>(known: &Known, swarms: &'a [Squad]) -> Option<&'a Squad> {
    let (id, _) = place(&known.swarm)?;
    swarms.iter().find(|s| s.id == id)
}

/// How far a swarm is.
pub fn tally(s: &Squad) -> String {
    match s.phase {
        Phase::Planning => return "The lead is planning".into(),
        Phase::Finishing => return "The lead is joining the parts".into(),
        _ => {}
    }
    let like = |state: State| s.agents.iter().filter(|a| a.state == state).count();
    let mut out = format!("{} of {} done", like(State::Done), s.agents.len());
    for (n, word) in [(like(State::Running), "working"), (like(State::Failed), "failed"), (like(State::Skipped), "skipped")] {
        if n > 0 {
            out += &format!(", {n} {word}");
        }
    }
    out
}

/// All that is worth a line, in the order of the page. A swarm is one line, whatever its agents do, and a chat that a
/// feature hides is there only while it asks. `waits` says whether a swarm waits for the person, and what for. `more` is
/// what the features have besides chats and swarms.
fn rows(chats: &[One], swarms: &[Squad], ended: &BTreeMap<String, Over>, later: &BTreeMap<String, Later>, waits: impl Fn(&Squad) -> Option<(bool, String)>, more: Vec<Row>) -> Vec<Row> {
    let group = |id: &str, asks: Option<u64>, works: bool, since: u64, over: Option<&Over>| match (asks, over) {
        _ if let Some((l, until)) = later.get(id).and_then(|l| Some((l, l.until.as_ref()?))) => Some((Group::Aside, if let Until::At(at) = until { *at } else { l.at })),
        (Some(at), _) => Some((Group::Asks, at)),
        _ if works => Some((Group::Works, since)),
        _ if let Some(l) = later.get(id).filter(|l| l.new) => Some((Group::Mine, l.at)),
        (_, Some(over)) => Some((if over.how == How::Done { Group::Done } else { Group::Failed }, over.at)),
        _ => later.get(id).map(|l| (Group::Mine, l.at)),
    };
    // The words before it say until when.
    let aside = |asks: bool, works: bool| if asks { ", waits for your answer" } else if works { ", still at work" } else { "" };
    let said = |group: Group, over: Option<&Over>, line: &str| match over.filter(|_| group.over()) {
        Some(o) => [&o.why, line, &o.said].into_iter().find(|words| !words.is_empty()).unwrap_or_default().to_string(),
        None => line.to_string(),
    };
    let chat = |one: &One| {
        let k = one.known;
        if home(k, swarms).is_some() {
            return None;
        }
        let over = ended.get(&k.id).filter(|_| !k.hidden);
        let (group, at) = group(&k.id, one.asks, one.runs && !k.hidden, one.since, over)?;
        let line = if group == Group::Aside { aside(one.asks.is_some(), one.runs) } else { &one.line };
        let of = features::sheet(&k.origin).filter(|_| k.hidden).map(|s| if s.name.is_empty() { s.title } else { s.name });
        let title = match of {
            Some(of) if k.title.is_empty() => of.into(),
            Some(of) => format!("{of}: {}", k.title),
            None if k.title.is_empty() => "New chat".into(),
            None => k.title.clone(),
        };
        Some(Row { id: k.id.clone(), title, project: k.project.clone(), model: k.model.clone(), swarm: false, group, at, line: said(group, over, line), of: if k.hidden { k.origin.clone() } else { String::new() }, own: false })
    };
    let swarm = |s: &Squad| {
        let its = || chats.iter().filter(|c| home(c.known, swarms).is_some_and(|h| h.id == s.id));
        let (busy, over, asks, waits) = (its().find(|c| c.runs), ended.get(&s.id), its().filter_map(|c| c.asks).min(), waits(s));
        let begun = busy.filter(|_| !s.active()).map_or(s.at, |c| c.since);
        let needs = asks.or(waits.as_ref().filter(|w| w.0).map(|_| s.at));
        let (group, at) = group(&s.id, needs, s.active() || busy.is_some() || waits.is_some(), begun, over)?;
        let line = match (group, busy) {
            (Group::Aside, _) => aside(needs.is_some(), s.active() || busy.is_some()).into(),
            (Group::Done, _) => plain(&s.lead.reply),
            (Group::Mine, _) if s.phase == Phase::Done => plain(&s.lead.reply),
            _ if asks.is_none() && let Some((_, text)) = waits => text,
            // Its agents can be talked to after it ended.
            (_, Some(c)) if s.over() => c.line.clone(),
            _ => tally(s),
        };
        Some(Row { id: s.id.clone(), title: words(&s.goal), project: s.project.clone(), model: s.lead.model.clone(), swarm: true, group, at, line: said(group, over, &line), of: String::new(), own: false })
    };
    let mut out: Vec<Row> = chats.iter().filter_map(chat).chain(swarms.iter().filter_map(swarm)).chain(more).collect();
    // What waits or works longest comes first, and of what is over the latest.
    out.sort_by_key(|r| (r.group, if r.group.over() { u64::MAX - r.at } else { r.at }));
    out
}

/// How long something goes on already.
pub fn lasted(ms: u64) -> String {
    match ms / 1000 {
        s @ 0..60 => format!("{s}s"),
        s @ 60..3600 => format!("{}m", s / 60),
        s @ 3600..86_400 => format!("{}h {}m", s / 3600, s / 60 % 60),
        s => format!("{}d", s / 86_400),
    }
}

/// Where an answer goes that the history took for a refusal, and what is said of it.
fn refusal(sure: bool, whole: bool) -> (How, &'static str) {
    match (sure, whole) {
        (true, true) => (How::Refused, "Refused"),
        (true, false) => (How::Done, "Refused in part"),
        (false, _) => (How::Done, "Maybe a refusal"),
    }
}

/// Since when the person is away, and since when they were if they just came back. What they did not read the last time is
/// told again with the rest.
fn absence(was: Option<u64>, unread: Option<u64>, idle: u64, now: u64) -> (Option<u64>, Option<u64>) {
    if idle >= AWAY { (Some(was.unwrap_or(now.saturating_sub(idle))), None) } else { (None, was.map(|since| unread.unwrap_or(since))) }
}

fn meanwhile(done: usize, failed: usize, asks: usize) -> Option<String> {
    let all = [(done, "done"), (failed, "failed"), (asks, if asks == 1 { "needs you" } else { "need you" })];
    let all: Vec<_> = all.into_iter().filter(|(n, _)| *n > 0).map(|(n, word)| format!("{n} {word}")).collect();
    (!all.is_empty()).then(|| format!("While you were away: {}", all.join(", ")))
}

/// The chats and swarms that somebody just opened on a phone. One that stays on screen may lie in a pocket.
fn opened<'a>(before: &[String], now: &'a [String]) -> Vec<&'a str> {
    now.iter().filter(|name| !before.contains(name)).map(|name| name.strip_prefix("team/").unwrap_or(name)).collect()
}

/// The work that is in no list any more. While the list of chats is not `whole`, nobody knows that of any.
fn gone<'a>(all: impl Iterator<Item = &'a String>, whole: bool, there: impl Fn(&String) -> bool) -> Vec<String> {
    all.filter(|id| whole && !there(id)).cloned().collect()
}

/// How long nobody touched a key or the mouse, in any program, in milliseconds.
fn idle() -> u64 {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: `last` is whole and says how large it is, and the call only fills it in.
    let told = unsafe { GetLastInputInfo(&mut last) } != 0;
    // SAFETY: it takes nothing.
    if told { unsafe { GetTickCount() }.wrapping_sub(last.dwTime).into() } else { 0 }
}

impl Luma {
    /// All that is worth a line, for the page, the phone and the sign next to the clock.
    pub fn rows(&self) -> Vec<Row> {
        let (now, w) = (now(), &self.parts.work);
        let (ended, later) = (&w.kept.now.ended, &w.kept.now.later);
        let listed = |id: &String| ended.contains_key(id) || later.contains_key(id);
        let open = self.chats.iter().filter(|c| c.running() || c.asking() || listed(&c.known.id)).map(|c| One {
            known: &c.known,
            runs: c.running(),
            asks: c.asks().iter().map(|a| a.at).min().map(|at| w.begun.1 + at.saturating_duration_since(w.begun.0).as_millis() as u64),
            since: w.since.get(&c.known.id).copied().unwrap_or(now),
            line: self.line_of(c),
        });
        let away = self.saved.chats.iter().filter(|k| listed(&k.id) && !self.chats.iter().any(|c| c.known.id == k.id));
        let all: Vec<One> = open.chain(away.map(|known| One { known, runs: false, asks: None, since: now, line: String::new() })).collect();
        // Such as the plan that waits in a chat, which is set aside with it.
        let about = |r: &Row| r.id.strip_prefix(&r.of).and_then(|rest| rest.strip_prefix('-')).is_some_and(|chat| self.later_aside(chat));
        let more = features::ALL.iter().filter_map(|f| f.rows).flat_map(|own| own(self)).filter(|r| !about(r)).collect();
        let mut all = rows(&all, &self.board.all, ended, later, |s| self.waits(s), more);
        for row in all.iter_mut().filter(|r| r.group == Group::Aside) {
            row.line = self.later_until(&row.id).unwrap_or_default() + &row.line;
        }
        all
    }

    /// What a chat does now, or the first words of what it said.
    pub fn line_of(&self, c: &Chat) -> String {
        match () {
            // The question itself is right under it.
            _ if c.asking() => String::new(),
            _ if c.running() => [Some(words(&c.activity())), c.steps()].into_iter().flatten().collect::<Vec<_>>().join(", "),
            _ => plain(c.last_reply()),
        }
    }

    /// The questions behind a row, the oldest first, so that a new one never takes the place of the one being read.
    fn asks_of(&self, row: &Row) -> Vec<(&Known, &Ask)> {
        if row.group == Group::Aside {
            return vec![];
        }
        let mine = |k: &Known| if row.swarm { place(&k.swarm).is_some_and(|(id, _)| id == row.id) } else { k.id == row.id };
        let mut all: Vec<_> = self.questions().filter(|(k, _)| mine(k)).collect();
        all.sort_by_key(|(_, ask)| ask.at);
        all
    }

    /// The color of a chat that ended while nobody looked, also once it is no longer open.
    pub fn ended_color(&self, id: &str) -> Option<u32> {
        if self.later_new(id) {
            return Some(News::Back.color());
        }
        self.parts.work.kept.now.ended.get(id).map(|over| if over.how == How::Done { GOOD } else { BAD })
    }

    /// The color of a folder in which something waits or ended.
    pub fn news_in(rows: &[Row], project: &str) -> Option<u32> {
        let group = rows.iter().filter(|r| r.project == project && r.group != Group::Works).map(|r| r.group);
        [(Group::Asks, WAIT), (Group::Failed, BAD), (Group::Done, GOOD)].into_iter().find(|(g, _)| group.clone().any(|one| one == *g)).map(|g| g.1)
    }

    fn work_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Sent { chat } => {
                self.parts.work.since.insert(chat.to_string(), now());
                self.seen_work(chat, window, cx);
                self.later_sent(chat, window, cx);
            }
            Event::Ended { chat, turn, status } => {
                let own = self.chats.iter().any(|c| c.known.id == *chat && c.known.own());
                if *status == "done" && self.ends_later(chat) {
                    return;
                }
                if own && *status != "stopped" {
                    self.note_answer(chat, *turn, *status == "failed", "", window, cx);
                }
            }
            Event::Refused { chat, turn, .. } => {
                let (chat, turn) = (chat.to_string(), *turn);
                // The chat learns of it right after this.
                cx.defer_in(window, move |this, window, cx| this.note_refusal(&chat, turn, window, cx));
            }
            Event::SwarmEnded { swarm, well } => {
                let Some(s) = self.board.find(swarm).filter(|s| !s.stopped()) else { return self.seen_work(swarm, window, cx) };
                let why = if *well { String::new() } else { crate::chat::mild(s.error.as_deref().unwrap_or("It could not finish.")) };
                if !self.sees_swarm(swarm, window) && !(*well && self.ends_later(swarm)) {
                    self.note_end(swarm, Over { how: if *well { How::Done } else { How::Failed }, at: now(), why, said: String::new(), turn: 0 }, window, cx);
                }
            }
            _ => {}
        }
    }

    /// The answer of a chat ended, and the person did not see it.
    fn note_answer(&mut self, chat: &str, turn: u64, failed: bool, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.looks_at(chat, window) {
            return;
        }
        // Told as the phone tells it: what the failure means, without the service's own words.
        let told = || self.told_chat(chat).1.last().map_or("", |m| if m.why.is_empty() { m.end } else { m.why });
        let why = if failed && why.is_empty() { told().to_string() } else { why.to_string() };
        let said = self.last_of(chat).map(|m| plain(&m.reply)).unwrap_or_default();
        self.note_end(chat, Over { how: if failed { How::Failed } else { How::Done }, at: now(), why, said, turn }, window, cx);
    }

    /// The same for a chat that a feature hid until its answer had ended. `why` says more than its last message, or nothing.
    pub fn note_shown(&mut self, chat: &str, failed: bool, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        let turn = self.last_of(chat).and_then(|m| m.turn).unwrap_or_default();
        self.note_answer(chat, turn, failed, why, window, cx);
        self.note_refusal(chat, turn, window, cx);
    }

    /// The same once it was checked. `words` say what came of it.
    pub fn note_checked(&mut self, id: &str, swarm: bool, words: &str, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let seen = if swarm { self.sees_swarm(id, window) } else { self.looks_at(id, window) };
        if !seen {
            self.note_end(id, Over { how: How::Done, at: now(), why: words.into(), said: String::new(), turn }, window, cx);
        }
    }

    /// The same for a swarm that a job stopped at a limit. `why` says which.
    pub fn note_cut(&mut self, swarm: &str, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sees_swarm(swarm, window) {
            self.note_end(swarm, Over { how: How::Failed, at: now(), why: why.into(), said: String::new(), turn: 0 }, window, cx);
        }
    }

    fn note_end(&mut self, id: &str, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.work.kept.now.ended.insert(id.into(), over);
        self.keep_work(window, cx);
    }

    fn note_refusal(&mut self, chat: &str, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.last_of(chat) else { return };
        let Some(refused) = &m.refused else { return };
        // One that did a part of the work, or wrote much, did not turn all of it down.
        let whole = !m.tools.iter().any(|t| crate::changed::told::makes(&t.title)) && m.reply.len() < 1500;
        let sure = refused.sure;
        let Some(over) = self.parts.work.kept.now.ended.get_mut(chat).filter(|o| o.turn == turn) else { return };
        if over.how == How::Failed && !sure {
            return;
        }
        let (how, why) = refusal(sure, whole || over.how == How::Failed);
        (over.how, over.why) = (how, why.into());
        if how == How::Refused && let Some(c) = self.chat_mut(chat) {
            c.news = c.news.map(|_| News::Failed);
        }
        self.keep_work(window, cx);
    }

    fn keep_work(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.work.kept.save() {
            self.fail(why, window, cx);
        }
        cx.notify();
    }

    /// The person has seen how this ended, so it leaves the page, and its notice goes.
    pub fn seen_work(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let new = self.chat_mut(id).is_some_and(|c| c.news.take().is_some());
        let kept = &mut self.parts.work.kept.now;
        // That it is back was seen, but it stays until the person is done with it.
        let back = kept.later.get_mut(id).is_some_and(|l| std::mem::take(&mut l.new));
        let over = kept.ended.remove(id).is_some() || back;
        if new || over {
            self.drop_notice(id, cx);
        }
        if over {
            self.keep_work(window, cx);
        }
    }

    fn seen_all(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        for row in self.rows().iter().filter(|r| r.group == group) {
            self.seen_work(&row.id, window, cx);
        }
    }

    fn work_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = now();
        let busy: HashSet<String> = self.chats.iter().filter(|c| c.running()).map(|c| c.known.id.clone()).collect();
        let since = &mut self.parts.work.since;
        since.retain(|id, _| busy.contains(id));
        busy.into_iter().for_each(|id| { since.entry(id).or_insert(now); });
        if let Some(id) = self.board.shown.clone().filter(|id| self.sees_swarm(id, window)) {
            self.seen_work(&id, window, cx);
        }
        let phones = self.phone.on_screen();
        for id in opened(&std::mem::replace(&mut self.parts.work.phones, phones.clone()), &phones) {
            self.seen_work(id, window, cx);
        }
        // A question can be answered in another place.
        for c in self.chats.iter_mut().filter(|c| c.news == Some(News::Asks) && !c.asking()) {
            c.news = None;
        }
        let there = |id: &String| self.board.find(id).is_some() || self.saved.chats.iter().any(|c| c.id == *id);
        for id in gone(self.parts.work.kept.now.ended.keys(), self.saved.whole(), there) {
            self.seen_work(&id, window, cx);
        }
        let idle = idle();
        self.later_beat(idle, window, cx);
        self.tell_asks(window, cx);
        self.welcome(idle, now, window);
        if self.page == PAGE {
            cx.notify();
        }
    }

    /// Counts what happened while the person was away, for when they are back. It is said once.
    fn welcome(&mut self, idle: u64, now: u64, window: &Window) {
        let on = self.page == PAGE && window.is_window_active();
        let w = &self.parts.work;
        let (away, back) = absence(w.away, w.meanwhile.as_ref().filter(|_| !w.read).map(|m| m.0), idle, now);
        self.parts.work.away = away;
        if let Some(since) = back {
            let rows = self.rows();
            let count = |group: Group| rows.iter().filter(|r| r.group == group && (group == Group::Asks || r.at >= since)).count();
            (self.parts.work.meanwhile, self.parts.work.read) = (meanwhile(count(Group::Done), count(Group::Failed), count(Group::Asks)).map(|text| (since, text)), false);
        }
        let w = &mut self.parts.work;
        if on && away.is_none() {
            w.read = true;
        } else if w.read && self.page != PAGE {
            (w.meanwhile, w.read) = (None, false);
        }
    }

    fn sees_swarm(&self, id: &str, window: &Window) -> bool {
        window.is_window_active() && self.page == Page::Swarm && self.board.shown.as_deref() == Some(id)
    }

    /// The question of this chat is on screen: in the chat, on its swarm's board, or in the list.
    pub fn sees_ask(&self, known: &Known, window: &Window) -> bool {
        self.sees_list(window) || self.looks_at(&known.id, window) || place(&known.swarm).is_some_and(|(id, _)| self.sees_swarm(id, window))
    }

    pub fn sees_list(&self, window: &Window) -> bool {
        window.is_window_active() && self.page == PAGE
    }

    /// Opens the chat of one of a swarm's agents, by its place such as "team-1a2b/3".
    fn open_agent(&mut self, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = place(at).and_then(|(id, _)| self.board.find(id)).map(|s| s.project.clone()) else { return };
        let at = at.to_string();
        self.in_folder(&project, window, cx, move |this, window, cx| this.open_member(&at, window, cx));
    }

    fn stop_row(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.find(id).is_some_and(Squad::active) {
            return self.stop_squad(id, window, cx);
        }
        // An agent that is talked to after its swarm ended.
        let its = |c: &&Chat| c.known.id == id || place(&c.known.swarm).is_some_and(|(swarm, _)| swarm == id);
        let chats: Vec<_> = self.chats.iter().filter(its).map(|c| c.known.id.clone()).collect();
        for chat in chats {
            self.stop(chat, window, cx);
        }
    }

    fn new_folder(&self) -> Option<String> {
        self.parts.work.folder.clone().filter(|f| self.saved.projects.contains(f)).or(self.saved.project.clone())
    }

    /// Starts a chat with what is in the box. The page stays.
    fn start_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.parts.work.text.read(cx).value().trim().to_string();
        let Some(folder) = self.new_folder().filter(|_| !text.is_empty()) else { return };
        let start = Start { folder, model: self.new_model(), mode: self.parts.work.mode, effort: self.saved.effort, text, ..Default::default() };
        match self.start_chat(start, window, cx) {
            Ok(_) => {
                // Full access is for the one chat it was chosen for.
                self.parts.work.mode = Mode::default();
                self.parts.work.text.update(cx, |text, cx| text.set_value("", window, cx));
            }
            Err(why) => self.fail(why, window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AWAY, Group, How, Later, One, Over, Row, absence, gone, lasted, meanwhile, opened, plain, refusal, tally, words, Until};
    use crate::saved::Known;
    use crate::squad::{Member, Phase, Squad, State};
    use std::collections::BTreeMap;

    #[test]
    fn work_is_only_gone_from_a_whole_list() {
        let all = ["one".to_string(), "two".to_string()];
        let left = |whole| gone(all.iter(), whole, |id| id == "one");
        assert_eq!((left(true), left(false)), (vec!["two".to_string()], vec![]));
    }

    fn rows(chats: &[One], swarms: &[Squad], ended: &BTreeMap<String, Over>) -> Vec<Row> {
        super::rows(chats, swarms, ended, &BTreeMap::new(), |_| None, vec![])
    }

    fn known(id: &str, project: &str) -> Known {
        Known { id: id.into(), title: format!("Title {id}"), project: project.into(), model: "mock/one".into(), ..Default::default() }
    }

    fn one(known: &Known, runs: bool, asks: Option<u64>, since: u64) -> One<'_> {
        One { known, runs, asks, since, line: "Reading a.rs".into() }
    }

    fn over(how: How, at: u64, why: &str) -> Over {
        Over { how, at, why: why.into(), said: String::new(), turn: 1 }
    }

    fn seen(rows: &[Row]) -> Vec<(&str, Group)> {
        rows.iter().map(|r| (r.id.as_str(), r.group)).collect()
    }

    #[test]
    fn every_folder_is_there_and_what_waits_longest_comes_first() {
        let all = [known("a", "x"), known("b", "y"), known("c", "x"), known("d", "y"), known("e", "x")];
        let now = [one(&all[0], true, None, 5), one(&all[1], true, Some(9), 1), one(&all[2], true, Some(7), 2), one(&all[3], true, None, 3), one(&all[4], false, None, 0)];
        let rows = rows(&now, &[], &BTreeMap::new());
        // One that asks is not at work too, and one at rest is not there at all.
        assert_eq!(seen(&rows), [("c", Group::Asks), ("b", Group::Asks), ("d", Group::Works), ("a", Group::Works)]);
        assert_eq!((rows[1].project.as_str(), rows[1].at, rows[2].line.as_str()), ("y", 9, "Reading a.rs"));
    }

    #[test]
    fn what_ended_stays_until_it_was_seen() {
        let all = [known("a", "x"), known("b", "y"), known("c", "x"), known("d", "x")];
        let now: Vec<_> = all.iter().map(|k| one(k, false, None, 0)).collect();
        let mut ended = BTreeMap::from([("a".to_string(), over(How::Done, 1, "")), ("b".into(), over(How::Done, 2, "Maybe a refusal")), ("c".into(), over(How::Failed, 3, "No limit left.")), ("d".into(), over(How::Refused, 4, "Refused"))]);
        let list = rows(&now, &[], &ended);
        assert_eq!(seen(&list), [("b", Group::Done), ("a", Group::Done), ("d", Group::Failed), ("c", Group::Failed)]);
        assert_eq!(list.iter().map(|r| r.line.as_str()).collect::<Vec<_>>(), ["Maybe a refusal", "Reading a.rs", "Refused", "No limit left."]);
        ended.remove("a");
        assert_eq!(seen(&rows(&now, &[], &ended)), [("b", Group::Done), ("d", Group::Failed), ("c", Group::Failed)]);
        // One that left the memory still says what came of it.
        let away = |said: &str| rows(&[One { line: String::new(), ..one(&all[1], false, None, 0) }], &[], &BTreeMap::from([("b".to_string(), Over { said: said.into(), ..over(How::Done, 2, "") })]))[0].line.clone();
        assert_eq!((away("All is well."), away("")), ("All is well.".into(), String::new()));
        // Written to again, it works, whatever came of it before.
        assert_eq!(rows(&[one(&all[2], true, None, 8)], &[], &ended).iter().map(|r| (r.group, r.line.as_str())).collect::<Vec<_>>(), [(Group::Works, "Reading a.rs")]);
    }

    #[test]
    fn what_was_set_aside_stands_last_and_what_came_back_before_the_others() {
        let all = ["aside", "back", "mine", "works", "done", "busy"].map(|id| known(id, "x"));
        let now = [one(&all[0], true, Some(3), 1), one(&all[1], false, None, 0), one(&all[2], false, None, 0), one(&all[3], true, None, 5), one(&all[4], false, None, 0), one(&all[5], true, None, 6)];
        let ended = ["aside", "back", "done"].map(|id| (id.to_string(), over(How::Failed, 2, ""))).into();
        let later = |until, new| Later { at: 9, until, new, ..Default::default() };
        let later = BTreeMap::from([("aside".to_string(), later(Some(Until::At(70)), false)), ("back".into(), later(None, true)), ("mine".into(), later(None, false)), ("busy".into(), later(None, false)), ("team-1".into(), later(Some(Until::Pc), false))]);
        let squad = Squad { id: "team-1".into(), goal: "Look".into(), at: 4, phase: Phase::Working, ..Default::default() };
        let list = super::rows(&now, &[squad], &ended, &later, |_| None, vec![]);
        // One that works again is among those that work, until it is at rest.
        let groups = [("back", Group::Mine), ("mine", Group::Mine), ("works", Group::Works), ("busy", Group::Works), ("done", Group::Failed), ("team-1", Group::Aside), ("aside", Group::Aside)];
        assert_eq!(seen(&list), groups);
        assert_eq!([(list[5].line.as_str(), list[5].at), (&list[6].line, list[6].at)], [(", still at work", 9), (", waits for your answer", 70)]);
    }

    #[test]
    fn a_swarm_is_one_line() {
        let agent = |state| Member { state, ..Default::default() };
        let agents = vec![agent(State::Done), agent(State::Running), agent(State::Running), agent(State::Waiting)];
        let mut squad = Squad { id: "team-1".into(), goal: "Look at it\nall".into(), project: "x".into(), at: 4, phase: Phase::Working, agents, ..Default::default() };
        let member = |n: u32| Known { swarm: format!("team-1/{n}"), ..known(&format!("m{n}"), "x") };
        let all = [member(2), member(3), Known { swarm: "team-9/1".into(), ..known("lost", "x") }];
        let quiet = [one(&all[0], true, None, 5), one(&all[1], true, None, 5)];
        let list = rows(&quiet, std::slice::from_ref(&squad), &BTreeMap::new());
        assert_eq!((seen(&list), list[0].title.as_str(), list[0].line.as_str()), (vec![("team-1", Group::Works)], "Look at it", "1 of 4 done, 2 working"));
        let asks = [one(&all[0], true, Some(8), 5), one(&all[1], true, Some(6), 5), one(&all[2], true, None, 5)];
        let list = rows(&asks, std::slice::from_ref(&squad), &BTreeMap::new());
        // One whose swarm was taken off the list stands for itself.
        assert_eq!((seen(&list), list[0].at), (vec![("team-1", Group::Asks), ("lost", Group::Works)], 6));
        (squad.phase, squad.lead.reply) = (Phase::Done, "All is well.\nMore".into());
        let ended = BTreeMap::from([("team-1".to_string(), over(How::Done, 9, ""))]);
        let list = rows(&[], std::slice::from_ref(&squad), &ended);
        assert_eq!((seen(&list), list[0].line.as_str()), (vec![("team-1", Group::Done)], "All is well."));
        assert!(rows(&[], &[squad], &BTreeMap::new()).is_empty());
    }

    #[test]
    fn what_a_model_said_is_shown_without_its_signs() {
        assert_eq!(plain("**You have** a small page: open `page.html`.\nMore"), "You have a small page: open page.html.");
        assert_eq!(["## Done", "> **Note:** x", "- one", "* two"].map(plain), ["Done", "Note: x", "one", "two"]);
        assert_eq!(["my_file * 2", "__init__.py", "src/**/a.rs", "#1 is best", "-5"].map(plain), ["my_file * 2", "__init__.py", "src/**/a.rs", "#1 is best", "-5"]);
    }

    #[test]
    fn a_swarm_that_waits_needs_the_person() {
        let squad = Squad { id: "team-1".into(), goal: "Look".into(), at: 4, phase: Phase::Paused, agents: vec![Member { state: State::Done, ..Default::default() }], ..Default::default() };
        let agent = Known { swarm: "team-1/1".into(), ..known("m", "x") };
        let list = |chats: &[One], needs: Option<bool>| super::rows(chats, std::slice::from_ref(&squad), &BTreeMap::new(), &BTreeMap::new(), |_| needs.map(|n| (n, "It is used up.".into())), vec![]).into_iter().map(|r| (r.group, r.line)).collect::<Vec<_>>();
        assert_eq!(list(&[], Some(true)), [(Group::Asks, "It is used up.".to_string())]);
        // It goes on by itself later.
        assert_eq!(list(&[], Some(false)), [(Group::Works, "It is used up.".to_string())]);
        // The person paused it, and one of its agents still works.
        assert_eq!((list(&[], None), list(&[one(&agent, true, None, 5)], None)), (vec![], vec![(Group::Works, "1 of 1 done".to_string())]));
        assert_eq!(list(&[one(&agent, true, Some(6), 5)], Some(true)), [(Group::Asks, "1 of 1 done".to_string())]);
    }

    #[test]
    fn a_hidden_chat_shows_only_while_it_asks() {
        let hidden = Known { hidden: true, origin: "refusals".into(), ..known("h", "x") };
        let ended = BTreeMap::from([("h".to_string(), over(How::Done, 1, ""))]);
        assert!(rows(&[one(&hidden, true, None, 1)], &[], &ended).is_empty());
        let list = rows(&[one(&hidden, true, Some(2), 1)], &[], &ended);
        assert_eq!((seen(&list), list[0].title.as_str(), list[0].of.as_str()), (vec![("h", Group::Asks)], "Refusals: Title h", "refusals"));
        // The page of this feature has no place in the sidebar, and so no short name.
        let hidden = Known { origin: "versus".into(), ..hidden };
        assert_eq!(rows(&[one(&hidden, true, Some(2), 1)], &[], &ended)[0].title, "Answers side by side: Title h");
    }

    #[test]
    fn a_refusal_is_the_end_of_it() {
        assert_eq!(refusal(true, true), (How::Refused, "Refused"));
        assert_eq!([refusal(true, false).0, refusal(false, true).0], [How::Done; 2]);
    }

    #[test]
    fn what_goes_on_is_said_in_words() {
        assert_eq!([5_000, 180_000, 3_900_000, 200_000_000].map(lasted), ["5s", "3m", "1h 5m", "2d"]);
        assert_eq!((words(&"ä".repeat(9000)).chars().count(), words("\n one\ntwo").as_str()), (200, "one"));
        assert_eq!(tally(&Squad { phase: Phase::Planning, ..Default::default() }), "The lead is planning");
    }

    #[test]
    fn who_was_away_is_told_once() {
        assert_eq!(absence(None, None, AWAY - 1, 9 * AWAY), (None, None));
        assert_eq!(absence(None, None, AWAY, 9 * AWAY), (Some(8 * AWAY), None));
        assert_eq!(absence(Some(8 * AWAY), None, 2 * AWAY, 10 * AWAY), (Some(8 * AWAY), None));
        assert_eq!(absence(Some(8 * AWAY), None, 0, 11 * AWAY), (None, Some(8 * AWAY)));
        // Away a second time before it was read.
        assert_eq!(absence(Some(8 * AWAY), Some(3 * AWAY), 0, 11 * AWAY), (None, Some(3 * AWAY)));
        assert_eq!(meanwhile(3, 1, 2).as_deref(), Some("While you were away: 3 done, 1 failed, 2 need you"));
        assert_eq!((meanwhile(0, 0, 1).as_deref(), meanwhile(0, 0, 0)), (Some("While you were away: 1 needs you"), None));
    }

    #[test]
    fn what_a_phone_opens_is_seen_and_what_it_goes_on_showing_is_not() {
        let names = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(opened(&names(&["work"]), &names(&["a", "team/team-1", "work"])), ["a", "team-1"]);
        assert!(opened(&names(&["a", "team/team-1"]), &names(&["a", "team/team-1"])).is_empty());
    }
}
