//! What was cut off or not sent when Luma ended. It is written down while Luma runs, so a crash needs nothing of its own.
//! After a start every chat has its texts back, and a strip above the message box says which answers were cut off and how far
//! they got. Nothing goes on or goes out by itself.

use super::next::Next;
use super::pictures::{self, Words};
use super::quote::Quote;
use super::told::{mild, title};
use super::{Chat, End, GONE, Message, fresh};
use crate::board::now;
use crate::board::wait::clock;
use crate::features::{BARE, Event, Feature, Phone};
use crate::folders;
use crate::keep::Kept;
use crate::look::*;
use crate::phone::{Back, UNKNOWN};
use crate::quick::secret;
use crate::recipes::shown;
use crate::saved::{Known, Saved};
use crate::{Luma, crash};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const FEATURE: Feature = Feature {
    id: "resume",
    start: Some(Luma::resume_start),
    beat: Some(Luma::resume_beat),
    news: Some(Luma::resume_hears),
    over_box: Some(Luma::resume_strip),
    loses: Some(Luma::resume_loses),
    closes: Some(|this, _, cx| this.resume_last(Why::Closed, cx)),
    phone: Some(Phone { told: |this, _| this.resume_told(), act: Luma::resume_from_phone }),
    ..BARE
};

/// How often it is written down how far the chats at work are, if nothing else changed.
const OFTEN: Duration = Duration::from_secs(15);
/// How often a chat that goes on is looked at until its message is out, and how many times.
const LOOK: Duration = Duration::from_millis(150);
const LOOKS: usize = 400;

const GO_ON: &str = "Luma was closed while you worked. First look at what is already in the folder, and whether your last step was done. Then go on where you stopped.";
const IN_IDA: &str = "Luma was closed while you worked. First look at what is already in the folder and in the open IDA window, and whether your last change there was made. Do not start IDA yourself. Then go on where you stopped.";
const BY_ITSELF: &str = "Nothing goes on by itself.";
const NOT_KEPT: &str = "The last message is not kept. Open the chat and write it again.";
const IN_USE: &str = "Another program had the file when Luma started, so Luma leaves it alone.";

/// How Luma ended. While it runs the file says that it went down, so that this holds after a crash.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Why {
    #[default]
    Down,
    /// The same, and it is known that Luma itself was to blame.
    Crashed,
    Closed,
    Windows,
}

/// The file.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Paper {
    /// When it was written, in milliseconds since 1970.
    seen: u64,
    why: Why,
    /// The chats that are at work.
    works: Vec<Cut>,
    /// Those that were when Luma ended an earlier time, and that the person has not seen to yet.
    cut: Vec<Cut>,
    /// Those of them that nobody needs to hear of any more, but whose message is only here.
    kept: Vec<Cut>,
    held: Vec<Held>,
    /// What stands in the small box, while that is open.
    small: Option<String>,
}

/// A chat that was at work.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Cut {
    chat: String,
    at: u64,
    why: Why,
    steps: usize,
    /// How far the model was on its own list, such as "3/7".
    list: String,
    last: String,
    said: bool,
    asked: bool,
    /// The model had answered, but its helpers still worked.
    beside: bool,
    /// Its last message, for as long as OMP does not have it in its file. Empty if it may not be written down here.
    words: Option<Put>,
    /// What the history knows that message by.
    turn: Option<u64>,
    /// It is going on right now.
    #[serde(skip)]
    busy: bool,
    /// Why it did not go on, and whether that stays so: then there is nothing left to press.
    #[serde(skip)]
    note: String,
    #[serde(skip)]
    stays: bool,
}

impl Cut {
    /// Its message, if that is written down here.
    fn message(&self) -> Option<&Put> {
        self.words.as_ref().filter(|w| !w.is_empty())
    }
}

/// What the person wrote to a chat and did not send.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Held {
    known: Known,
    text: String,
    /// Each with what is said to it.
    quotes: Vec<[String; 2]>,
    pictures: Vec<String>,
    waiting: Vec<Put>,
    /// Something of it looks like a key and is left out.
    hidden: bool,
}

/// A message, with the names that its pictures have in the file beside.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Put {
    text: String,
    pictures: Vec<String>,
    foreign: bool,
}

/// The pictures by their names: in the file in OMP's words, and as they show.
type Pictures = BTreeMap<String, Value>;
type Drawn = BTreeMap<String, Arc<Image>>;

fn name(picture: &Arc<Image>) -> String {
    format!("{:016x}", picture.id())
}

fn drawn(all: &Pictures) -> Drawn {
    all.iter().filter_map(|(name, p)| Some((name.clone(), pictures::kept(&json!({ "content": [p] })).pop()?))).collect()
}

/// Those of these pictures that are still there.
fn read(names: &[String], all: &Drawn) -> Vec<Arc<Image>> {
    names.iter().filter_map(|n| all.get(n).cloned()).collect()
}

impl Put {
    /// What OMP has of a message reads differently.
    fn new(words: &Words) -> Self {
        Self { text: shown(&words.text), pictures: words.pictures.iter().map(name).collect(), foreign: words.foreign }
    }

    fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.pictures.is_empty()
    }

    fn words(&self, all: &Drawn) -> Words {
        Words { text: self.text.clone(), pictures: read(&self.pictures, all), foreign: self.foreign, ..Default::default() }
    }
}

impl Held {
    /// What a part of Luma put in line is not the person's, and is not kept.
    fn new(known: Known, words: &Words, next: &Next) -> Self {
        Self {
            known,
            text: words.text.clone(),
            quotes: words.quotes.iter().map(|q| [q.text.clone(), q.reply.clone()]).collect(),
            pictures: words.pictures.iter().map(name).collect(),
            waiting: next.on_way().chain(&next.waiting).filter(|w| !w.foreign).map(Put::new).collect(),
            hidden: false,
        }
    }

    fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.quotes.is_empty() && self.pictures.is_empty() && self.waiting.is_empty() && !self.hidden
    }

    fn words(&self, all: &Drawn) -> Words {
        let quotes = self.quotes.iter().map(|[text, reply]| Quote { text: text.clone(), reply: reply.clone() }).collect();
        Words { text: self.text.clone(), quotes, pictures: read(&self.pictures, all), foreign: false, ida: None }
    }

    /// The messages that wait, which only the person sends from now on.
    fn next(&self, all: &Drawn) -> Next {
        let waiting: Vec<_> = self.waiting.iter().map(|w| w.words(all)).filter(|w| !w.is_empty()).collect();
        Next { paused: !waiting.is_empty(), waiting, ..Default::default() }
    }

    /// Takes out what looks like a key: all that stands in the box, or a message in line.
    fn clean(&mut self) {
        let waiting = self.waiting.len();
        self.waiting.retain(|w| !secret(&w.text));
        self.hidden = self.waiting.len() < waiting;
        if secret(&self.text) || self.quotes.iter().flatten().any(|t| secret(t)) {
            (self.text, self.quotes, self.hidden) = (String::new(), vec![], true);
        }
    }

    /// What the person knows its chat by.
    fn name(&self) -> String {
        if self.known.title.is_empty() { "a new chat".into() } else { format!("“{}”", self.known.title) }
    }
}

impl Paper {
    /// The same without what looks like a key, which is never written down.
    fn clean(mut self) -> Self {
        for words in self.works.iter_mut().filter_map(|c| c.words.as_mut()).filter(|w| secret(&w.text)) {
            *words = Put::default();
        }
        self.held.iter_mut().for_each(Held::clean);
        self.held.retain(|h| !h.is_empty());
        self.small = self.small.map(|text| if secret(&text) { String::new() } else { text });
        self
    }

    fn pictures(&self) -> impl Iterator<Item = &String> {
        let sent = self.works.iter().chain(&self.cut).chain(&self.kept).filter_map(|c| c.words.as_ref());
        sent.chain(self.held.iter().flat_map(|h| &h.waiting)).flat_map(|w| &w.pictures).chain(self.held.iter().flat_map(|h| &h.pictures))
    }

    /// All of it that has to be in the file soon. How far a chat at work is can wait, but not that it did something: what was
    /// done is not asked for again.
    fn mark(&self) -> Vec<u8> {
        let works: Vec<_> = self.works.iter().map(|c| (&c.chat, c.turn, c.words.is_some(), c.steps > 0)).collect();
        let cut: Vec<_> = self.cut.iter().chain(&self.kept).map(|c| (&c.chat, c.message().is_some())).collect();
        serde_json::to_vec(&(&self.held, works, cut, self.kept.len(), &self.small)).unwrap_or_default()
    }
}

/// The file, and the one with the pictures, which are large and seldom change.
struct Files {
    /// The number of what was written last.
    n: u64,
    main: Kept<Paper>,
    pictures: Kept<Pictures>,
}

impl Files {
    fn load(main: &str, pictures: &str) -> Self {
        let (main, mut pictures) = (Kept::<Paper>::load(main), Kept::<Pictures>::load(pictures));
        if main.aside.is_some() {
            // Nothing names them any more, but they belong to what lies there.
            pictures.put_aside();
        }
        Self { n: 0, main, pictures }
    }

    /// One of them could not be read. Neither is written then, for each would lose what only the other one names.
    fn shut(&self) -> bool {
        self.main.locked() || self.pictures.locked()
    }

    /// Writes it down, unless something newer is there already: what is written in the background can come late.
    fn put(&mut self, n: u64, paper: Paper, new: &[Arc<Image>]) -> Result<(), String> {
        if self.shut() {
            return Err(IN_USE.into());
        }
        if n <= self.n {
            return Ok(());
        }
        self.n = n;
        let mut all = Pictures::new();
        for id in paper.pictures() {
            let known = self.pictures.now.get(id).cloned();
            let picture = known.or_else(|| pictures::parts(&[new.iter().find(|p| name(p) == *id)?.clone()]).pop());
            all.extend(picture.map(|p| (id.clone(), p)));
        }
        let mut drawn = Ok(());
        if !all.keys().eq(self.pictures.now.keys()) {
            let before = std::mem::replace(&mut self.pictures.now, all);
            drawn = self.pictures.save();
            if drawn.is_err() {
                // The file still has those.
                self.pictures.now = before;
            }
        }
        self.main.now = paper;
        self.main.save().and(drawn)
    }
}

fn lock(files: &Mutex<Files>) -> MutexGuard<'_, Files> {
    files.lock().unwrap_or_else(|e| e.into_inner())
}

/// A line of the strip.
struct Line<'a> {
    cut: &'a Cut,
    known: &'a Known,
    about: String,
    /// What stands on its button, if it can go on.
    go: Option<&'static str>,
}

pub struct Resume {
    files: Arc<Mutex<Files>>,
    /// They cannot be written, and the person heard that when Luma started.
    shut: bool,
    n: Cell<u64>,
    /// Something is being written, and there is more to write after it.
    busy: bool,
    again: bool,
    /// Luma ends, and what there was to say is written down.
    over: bool,
    /// What the file has, and since when.
    last: Vec<u8>,
    at: Instant,
    /// The file could not be written, and the person knows.
    trouble: bool,
    /// The lines of the strip.
    cut: Vec<Cut>,
    /// Those that it has no line for any more, until the message that is only here has gone out.
    kept: Vec<Cut>,
    /// The pictures of these messages.
    drawn: Drawn,
    /// The chats whose words came back, until the person has seen them.
    unsent: Vec<String>,
    /// Those that are not in the list, while that could not be read whole.
    rest: Vec<Cut>,
    /// When the chats were cut off that were at work the last time, if nobody ended Luma.
    down: Option<u64>,
}

impl Resume {
    pub fn new() -> Self {
        Self::of(Files::load("resume", "resume-pictures"))
    }

    fn of(files: Files) -> Self {
        let shut = files.shut();
        Self { files: Arc::new(Mutex::new(files)), shut, n: Cell::new(0), busy: false, again: false, over: false, last: vec![], at: Instant::now(), trouble: false, cut: vec![], kept: vec![], drawn: Drawn::new(), unsent: vec![], rest: vec![], down: None }
    }

    fn count(&self) -> u64 {
        self.n.set(self.n.get() + 1);
        self.n.get()
    }

    fn find(&mut self, id: &str) -> Option<&mut Cut> {
        self.cut.iter_mut().find(|c| c.chat == id)
    }

    /// The chat goes on, or is gone.
    fn drop_cut(&mut self, id: &str) {
        self.cut.retain(|c| c.chat != id);
        self.kept.retain(|c| c.chat != id);
    }

    /// The strip says nothing of these any more. A message that is only here still comes back when its chat is opened.
    fn put_away(&mut self, which: impl Fn(&Cut) -> bool) {
        let gone = self.cut.extract_if(.., |c| which(c));
        self.kept.extend(gone.filter(|c| c.message().is_some()));
    }

    /// Forgets the messages of these chats.
    fn forget(&mut self, which: impl Fn(&Cut) -> bool) {
        self.cut.iter_mut().chain(&mut self.rest).filter(|c| c.message().is_some() && which(c)).for_each(|c| c.words = Some(Put::default()));
        self.kept.retain(|c| !which(c));
    }

    /// The strip says that Luma ended by itself.
    fn crashed(&self) -> bool {
        newest(&self.cut) == Why::Crashed
    }
}

/// Whether it is time to write.
fn due(same: bool, works: bool, since: Duration) -> bool {
    !same || works && since >= OFTEN
}

/// The chats that were at work when Luma ended, each once. What is known of one from last time counts.
fn found(paper: &Paper, listed: impl Fn(&str) -> bool) -> Vec<Cut> {
    let works = paper.works.iter().map(|c| Cut { at: paper.seen, why: paper.why, ..c.clone() });
    let before = paper.cut.iter().filter(|old| !paper.works.iter().any(|c| c.chat == old.chat)).cloned();
    before.chain(works).filter(|c| listed(&c.chat)).collect()
}

/// Whether the message that was cut off is not in its chat, whose last one is this. That can be an older one, even one that a
/// model refused.
fn lacks(last: Option<&Message>, words: &Put) -> bool {
    last.is_none_or(|m| m.end == End::Done && !m.turned_down() || m.prompt.trim() != words.text.trim())
}

/// What "Go on" does.
#[derive(Debug, PartialEq)]
enum Then {
    /// The model goes on where it stopped.
    On,
    /// No model has answered, and nothing was done, so the same words go out once more.
    Same,
    /// It had finished after all.
    Over,
    /// The person has to look, for this reason.
    Look(String),
}

/// By the last message of the chat as it is after a start, and by what was written down about it.
fn then(last: Option<&Message>, cut: &Cut, command: bool) -> Then {
    let look = |why: &str| Then::Look(why.into());
    // Its message could not be written down, so nothing tells whether the last one is that.
    let hidden = cut.words.as_ref().is_some_and(Put::is_empty);
    let Some(m) = last else { return look(if hidden { NOT_KEPT } else { "Nothing of it was saved." }) };
    let pictures = cut.words.as_ref().map_or(0, |w| w.pictures.len());
    match m.end {
        _ if m.turned_down() => look("The model refused this. It is not sent again."),
        End::Unsaved if m.hides() => look("A key or password in it was not kept. Open the chat and write it again."),
        End::Unsaved if hidden => look("It has no answer yet. Open the chat to ask again."),
        _ if hidden => look(NOT_KEPT),
        End::Failed => look("It failed. Open it to see why."),
        End::Done if cut.beside => Then::On,
        End::Done => Then::Over,
        _ if m.repeats() && command => look("This was a command. Open the chat to run it again."),
        _ if m.repeats() && cut.steps > 0 => Then::Look(format!("It did {}, and OMP kept none of them. Open it and decide.", steps(cut.steps))),
        _ if m.repeats() && m.pictures.len() < pictures => look("Its picture is gone. Open the chat and write it again."),
        _ if m.repeats() => Then::Same,
        _ => Then::On,
    }
}

/// What the model is told, by whether its last answer changed something in IDA, and whether Luma ended in it.
fn went(changes: bool, cut: bool) -> &'static str {
    match (cut, changes) {
        (false, _) => "Continue where you stopped.",
        (true, true) => IN_IDA,
        (true, false) => GO_ON,
    }
}

fn steps(n: usize) -> String {
    format!("{n} step{}", if n == 1 { "" } else { "s" })
}

/// How far it got.
fn far(cut: &Cut) -> String {
    let list = cut.list.split_once('/').map(|(done, all)| format!("{done} of {all} on its list"));
    let some = |on: bool, text: String| on.then_some(text);
    let parts = [
        some(cut.asked, "it waited for your answer".into()),
        some(cut.beside, "its helpers still worked".into()),
        some(cut.steps > 0, steps(cut.steps)),
        list,
        // The question itself says nothing more.
        some(!cut.last.is_empty() && cut.last != "ask", format!("the last: {}", cut.last)),
    ];
    let all: Vec<_> = parts.into_iter().flatten().collect();
    match all.is_empty() {
        true if cut.said => "it was writing its answer".into(),
        true => "it had not said anything yet".into(),
        false => all.join(", "),
    }
}

/// "at 03:12", or "on 24 Dec, 23:40".
fn when(at: u64, now: u64) -> String {
    let time = clock(at, now);
    format!("{} {time}", if time.contains(',') { "on" } else { "at" })
}

/// Whether they were all cut off at the same time.
fn together(all: &[Cut], now: u64) -> bool {
    all.windows(2).all(|two| clock(two[0].at, now) == clock(two[1].at, now))
}

fn heading(all: &[Cut], now: u64) -> String {
    let who = if all.len() == 1 { "A chat was cut off".into() } else { format!("{} chats were cut off", all.len()) };
    match all.first().filter(|_| together(all, now)) {
        Some(one) => format!("{who} {}", when(one.at, now)),
        None => who,
    }
}

/// How Luma ended when the latest of them was cut off.
fn newest(all: &[Cut]) -> Why {
    all.iter().max_by_key(|c| c.at).map(|c| c.why).unwrap_or_default()
}

/// The same in words.
fn reason(all: &[Cut]) -> String {
    let who = if all.len() == 1 { "it" } else { "they" };
    let what = match newest(all) {
        Why::Closed => "Luma was closed",
        Why::Windows => "Windows shut down",
        Why::Crashed => "Luma ended by itself",
        Why::Down => "Luma or the PC stopped without warning",
    };
    format!("{what} while {who} worked.")
}

/// The start of a text. The sign at its end also says that a path in it can be cut in the middle.
fn brief(text: &str, most: usize) -> String {
    text.char_indices().nth(most).map_or_else(|| text.into(), |(at, _)| format!("{}…", text[..at].trim_end()))
}

/// "“A”, “B” and “C”".
fn list(names: &[String]) -> String {
    match names.split_last() {
        Some((last, more)) if !more.is_empty() => format!("{} and {last}", more.join(", ")),
        _ => names.concat(),
    }
}

impl Chat {
    /// How far it is, if it is at work. One that a model refused is over, whatever still runs.
    fn at_work(&self) -> Option<Cut> {
        let last = self.messages.last().filter(|m| self.known.own() && self.running() && !m.turned_down())?;
        // What was said to it on the way did not make another answer of it.
        let all = &self.messages[self.messages.iter().rposition(|m| !m.joins).unwrap_or_default()..];
        let tool = all.iter().flat_map(|m| &m.tools).next_back();
        let line = tool.and_then(|t| t.title.lines().next()).filter(|line| !secret(line));
        // OMP writes its file with the first answer, and until then has the message only in its memory. If the model got more
        // than what shows, that is not here.
        let words = (!last.heard() || !self.written && !self.unread).then(|| match last.has_more() {
            true => Put::default(),
            false => Put { text: last.prompt.to_string(), pictures: last.pictures.iter().map(name).collect(), foreign: self.known.foreign },
        });
        Some(Cut {
            chat: self.known.id.clone(),
            steps: all.iter().map(|m| m.tools.len()).sum(),
            list: self.steps().unwrap_or_default(),
            last: brief(line.unwrap_or_default(), 120),
            said: all.iter().any(|m| !m.reply.trim().is_empty()),
            asked: self.asking(),
            beside: self.lingers,
            words,
            turn: last.turn,
            ..Default::default()
        })
    }
}

impl Luma {
    /// All that has to be there again after the next start, and the pictures that belong to it.
    fn resume_paper(&self, why: Why, cx: &App) -> (Paper, Vec<Arc<Image>>) {
        let r = &self.parts.resume;
        let mut new: Vec<_> = r.drawn.values().cloned().collect();
        let mut paper = Paper { seen: now(), why, cut: [&r.rest[..], &r.cut].concat(), kept: r.kept.clone(), small: self.quick_text(cx), ..Default::default() };
        for chat in self.chats.iter().filter(|c| c.known.own()) {
            if let Some(cut) = chat.at_work() {
                new.extend(chat.messages.last().filter(|_| cut.message().is_some()).into_iter().flat_map(|m| m.pictures.clone()));
                paper.works.push(cut);
            }
            let words = if chat.known.id == self.current { self.resume_box(cx) } else { chat.draft.clone() };
            let held = Held::new(chat.known.clone(), &words, &chat.next);
            if !held.is_empty() {
                new.extend(words.pictures.into_iter().chain(chat.next.on_way().chain(&chat.next.waiting).filter(|w| !w.foreign).flat_map(|w| w.pictures.clone())));
                paper.held.push(held);
            }
        }
        (paper, new)
    }

    /// What is in the box, with the reply to a quote that is being written.
    fn resume_box(&self, cx: &App) -> Words {
        let mut words = self.boxed(cx);
        match self.quoting_now(cx) {
            Some((Some(at), quote)) => words.quotes.get_mut(at).into_iter().for_each(|q| *q = quote.clone()),
            Some((None, quote)) => words.quotes.push(quote),
            None => {}
        }
        words
    }

    /// Writes it down in the background if something changed. Never on the way of a key that is typed.
    fn resume_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gone = |c: &Cut| !self.saved.chats.iter().any(|k| k.id == c.chat) || self.chats.iter().any(|k| k.known.id == c.chat && k.running());
        let r = &self.parts.resume;
        let over: Vec<_> = r.cut.iter().chain(&r.kept).filter(|c| gone(c)).map(|c| c.chat.clone()).collect();
        if !over.is_empty() {
            over.iter().for_each(|id| self.parts.resume.drop_cut(id));
            cx.notify();
        }
        if self.parts.resume.over || self.parts.resume.shut {
            return;
        }
        if self.parts.resume.busy {
            self.parts.resume.again = true;
            return;
        }
        let (paper, new) = self.resume_paper(Why::Down, cx);
        let (mark, r) = (paper.mark(), &mut self.parts.resume);
        if !due(mark == r.last, !paper.works.is_empty(), r.at.elapsed()) {
            return;
        }
        (r.busy, r.again) = (true, false);
        let (n, files) = (r.count(), r.files.clone());
        let written = cx.background_spawn(async move { lock(&files).put(n, paper.clean(), &new) });
        cx.spawn_in(window, async move |this, cx| {
            let written = written.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let r = &mut this.parts.resume;
                (r.busy, r.at) = (false, Instant::now());
                let first = !std::mem::replace(&mut r.trouble, written.is_err());
                match written {
                    Ok(()) => r.last = mark,
                    Err(why) if first => this.fail(format!("What you write in the chats is not kept if Luma ends now. {why}"), window, cx),
                    Err(_) => {}
                }
                // Something was sent meanwhile, whose words must not stay in the file.
                if std::mem::take(&mut this.parts.resume.again) && !this.parts.resume.trouble {
                    this.resume_beat(window, cx);
                }
            });
        })
        .detach();
    }

    /// The same at once, once the work that goes on now is done.
    pub(super) fn resume_soon(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.defer_in(window, |this, window, cx| this.resume_beat(window, cx));
    }

    fn resume_hears(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Sent { chat } | Event::Joined { chat } | Event::Ended { chat, .. } => {
                self.parts.resume.drop_cut(chat);
                // The words are still in the box now.
                self.resume_soon(window, cx);
            }
            Event::Shown { chat } => {
                let r = &mut self.parts.resume;
                r.unsent.retain(|id| id != chat);
                // What it said is seen to now, or is no longer so.
                r.put_away(|c| c.chat == *chat && c.stays);
                r.find(chat).into_iter().for_each(|c| c.note.clear());
            }
            _ => {}
        }
    }

    fn resume_write(&self, paper: Paper, new: &[Arc<Image>]) -> Result<(), String> {
        let r = &self.parts.resume;
        lock(&r.files).put(r.count(), paper, new)
    }

    /// What would be lost although it is written down: what looks like a key, or all of it if that does not work.
    fn resume_loses(&self, cx: &App) -> Option<String> {
        let (paper, new) = self.resume_paper(Why::Down, cx);
        let paper = paper.clean();
        let (wrote, works) = (!paper.held.is_empty(), !paper.works.is_empty());
        let keys: Vec<_> = paper.held.iter().filter(|h| h.hidden).map(Held::name).collect();
        match self.resume_write(paper, &new) {
            Err(why) if wrote => Some(format!("What you wrote in the chats could not be saved, and closing throws it away. {why}")),
            Err(why) if works => Some(format!("Luma could not write down which chats are at work, so open them from the list to go on. {why}")),
            _ => (!keys.is_empty()).then(|| format!("What you wrote in {} looks like it has a key in it, so Luma does not write it down. Closing throws it away.", list(&keys))),
        }
    }

    /// Writes it down for the last time. The chats are stopped after this, which must not look as if none was at work.
    fn resume_last(&mut self, why: Why, cx: &App) {
        if !std::mem::replace(&mut self.parts.resume.over, true) {
            let (paper, new) = self.resume_paper(why, cx);
            // Nobody is there any more to be told.
            let _ = self.resume_write(paper.clean(), &new);
        }
    }

    /// Gives every chat its words back. Nothing is read, asked or sent for that.
    fn resume_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_app_quit(|this, cx| {
            this.resume_last(Why::Windows, cx);
            async {}
        })
        .detach();
        let (paper, all) = {
            let files = lock(&self.parts.resume.files);
            (files.main.now.clone(), drawn(&files.pictures.now))
        };
        let listed = |saved: &Saved, id: &str| saved.chats.iter().find(|c| c.id == id && c.own()).cloned();
        // A chat that is not in the list was removed there, unless a part of the list is lost. Then it goes back with its words.
        if !self.saved.whole() {
            let gone: Vec<_> = paper.held.iter().map(|h| &h.known).filter(|k| !k.title.is_empty() && listed(&self.saved, &k.id).is_none()).cloned().collect();
            if !gone.is_empty() {
                gone.into_iter().for_each(|known| self.saved.touch(known));
                // If another program has the list now, it is whole again the next time.
                let _ = self.saved.save();
            }
            self.parts.resume.rest = found(&paper, |id| listed(&self.saved, id).is_none());
        }
        self.parts.resume.cut = found(&paper, |id| listed(&self.saved, id).is_some());
        self.parts.resume.kept = paper.kept.iter().filter(|c| listed(&self.saved, &c.chat).is_some() || !self.saved.whole()).cloned().collect();
        self.parts.resume.down = (paper.why == Why::Down && !paper.works.is_empty()).then_some(paper.seen);
        let r = &self.parts.resume;
        let names: Vec<_> = [&r.cut, &r.kept, &r.rest].into_iter().flatten().filter_map(Cut::message).flat_map(|w| w.pictures.clone()).collect();
        self.parts.resume.drawn = all.iter().filter(|(name, _)| names.contains(name)).map(|(name, p)| (name.clone(), p.clone())).collect();
        if let Some(text) = paper.small {
            self.keep_draft(text, window, cx);
        }
        // When Luma is closed, it says this before.
        let keys: Vec<_> = paper.held.iter().filter(|h| h.hidden && paper.why != Why::Closed).map(Held::name).collect();
        let mut news = vec![];
        if !keys.is_empty() {
            news.push(format!("What you had written in {} is not there any more. It looked like it had a key in it, so Luma did not write it down.", list(&keys)));
        }
        for held in paper.held {
            let (draft, next) = (held.words(&all), held.next(&all));
            if draft.is_empty() && next.waiting.is_empty() {
                continue;
            }
            match listed(&self.saved, &held.known.id) {
                Some(known) => {
                    self.parts.resume.unsent.push(known.id.clone());
                    self.keep(Chat { known, unread: true, draft, next, ..Default::default() });
                }
                None if !held.known.title.is_empty() => {}
                // It never had a message, so it is as good as the new chat of its folder.
                None => {
                    let known = Known { mode: fresh(held.known.mode, true), ..held.known };
                    if self.saved.project.as_ref() == Some(&known.project) {
                        let id = self.current.clone();
                        self.chat_mut(&id).into_iter().for_each(|c| c.known = Known { id: id.clone(), ..known.clone() });
                        // Another one may stand there already, from a folder that is gone.
                        let words = self.boxed(cx).packed().above(draft);
                        self.set_box(words, window, cx);
                        self.sync_picker(window, cx);
                    } else if self.saved.project.is_some() && folders::look(&known.project) == folders::Is::Gone {
                        // Nobody would ever see it there again.
                        news.push(format!("The folder {} is gone. What you had written for a new chat there is in the message box now.", folder(&known.project)));
                        let words = self.boxed(cx).packed().above(draft);
                        self.set_box(words, window, cx);
                    } else {
                        self.keep(Chat { known, draft, ..Default::default() });
                    }
                }
            }
        }
        cx.defer_in(window, |_, window, cx| news.into_iter().for_each(|text| window.push_notification(Notification::warning(text).autohide(false), cx)));
    }

    /// Luma ended by itself. The strip says it if chats were at work then, so no other notice does. An earlier start that
    /// nobody saw can have found that out already.
    pub fn resume_tells_crash(&mut self) -> bool {
        let r = &mut self.parts.resume;
        r.cut.iter_mut().filter(|c| Some(c.at) == r.down).for_each(|c| c.why = Why::Crashed);
        r.crashed()
    }

    /// The folders of the chats of which something is kept here.
    pub fn resume_folders(&self) -> BTreeSet<&str> {
        let r = &self.parts.resume;
        let kept = |id: &str| r.cut.iter().chain(&r.rest).chain(&r.kept).any(|c| c.chat == id);
        self.saved.chats.iter().filter(|k| kept(&k.id)).map(|k| k.project.as_str()).collect()
    }

    /// The person took a message out of the history, by its name there, or all of a project, which these folders share. What
    /// was kept here of it goes too.
    pub fn resume_forgets(&mut self, id: Option<&str>, folders: &[&str], window: &mut Window, cx: &mut Context<Self>) {
        let turn = id.and_then(|id| id.strip_prefix("turn:")?.parse::<u64>().ok());
        let chats = &self.saved.chats;
        let there = |chat: &str| chats.iter().any(|k| k.id == chat && folders.contains(&k.project.as_str()));
        self.parts.resume.forget(|c| if id.is_some() { turn.is_some() && c.turn == turn } else { there(&c.chat) });
        self.resume_soon(window, cx);
    }

    /// Gives a chat that was just read the message back that was cut off. Its pictures are only here, and one that is not in
    /// the chat at all waits there for the person.
    pub(super) fn resume_fill(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let r = &self.parts.resume;
        let Some((put, done)) = r.cut.iter().chain(&r.kept).find(|c| c.chat == id).and_then(|c| Some((c.message()?.clone(), c.steps))) else { return };
        let (words, here) = (put.words(&r.drawn), self.current == id);
        let Some(chat) = self.chat_mut(id).filter(|c| c.whole()) else { return };
        if !lacks(chat.messages.last(), &put) {
            if let Some(m) = chat.messages.last_mut().filter(|m| m.end == End::Unsaved) {
                (m.prompt, m.pictures) = (words.text.into(), words.pictures);
            }
            return;
        }
        if words.is_empty() {
            // Only a picture was in it, and that is gone. "Go on" says so.
            let r = &mut self.parts.resume;
            r.kept.retain(|c| c.chat != id);
            return r.find(id).into_iter().for_each(|c| c.words = Some(Put::default()));
        }
        let mut news = format!("Your last message in “{}” had not gone out. It waits there.", title(&chat.known));
        if done > 0 {
            news += &format!(" The model had done {}, of which OMP kept nothing.", steps(done));
        }
        chat.next.waiting.insert(0, words);
        chat.next.paused = true;
        self.parts.resume.drop_cut(id);
        if !here {
            self.parts.resume.unsent.push(id.into());
        }
        if !here || done > 0 {
            self.say(news, window, cx);
        }
        self.resume_soon(window, cx);
    }

    /// What the model of a chat is told to go on with.
    pub(super) fn resume_words(&self, id: &str) -> &'static str {
        let cut = self.parts.resume.cut.iter().any(|c| c.chat == id);
        let tools = self.last_of(id).map(|m| m.tools.as_slice()).unwrap_or_default();
        went(tools.iter().any(|t| self.changes_ida(t.title.split_whitespace().next().unwrap_or_default()).is_some()), cut)
    }

    /// Has these chats go on, one after the other.
    fn resume_go(&mut self, ids: &[String], window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if self.model_of(None).is_none() {
            return Err(self.no_model().into());
        }
        let mut go = vec![];
        for cut in self.parts.resume.cut.iter_mut().filter(|c| !c.busy && !c.stays && ids.contains(&c.chat)) {
            (cut.busy, cut.note) = (true, String::new());
            go.push(cut.chat.clone());
        }
        cx.spawn_in(window, async move |this, cx| {
            for id in go {
                let _ = this.update_in(cx, |this, window, cx| this.resume_open(&id, window, cx));
                for look in 0..=LOOKS {
                    let over = this.update_in(cx, |this, window, cx| match this.resume_send(&id, window, cx) {
                        false if look == LOOKS => {
                            this.resume_note(&id, "OMP did not open it. Open the chat to see why.".into(), false, cx);
                            true
                        }
                        over => over,
                    });
                    match over {
                        Ok(false) => cx.background_executor().timer(LOOK).await,
                        Ok(true) => break,
                        Err(_) => return,
                    }
                }
            }
        })
        .detach();
        cx.notify();
        Ok(())
    }

    /// Has the line say why the chat did not go on, and whether that `stays` so.
    fn resume_note(&mut self, id: &str, note: String, stays: bool, cx: &mut Context<Self>) {
        self.parts.resume.find(id).into_iter().for_each(|c| (c.busy, c.note, c.stays) = (false, note.clone(), stays));
        cx.notify();
    }

    /// Reads the chat, as a click on it does.
    fn resume_open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.resume.cut.iter().any(|c| c.chat == id) {
            // One that is not in the list any more has no line either.
            let _ = self.open_unseen(id, window, cx);
            self.read_again(id, window, cx);
        }
    }

    /// Says to the model that it goes on, once the chat is read. True when there is nothing more to do here.
    fn resume_send(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The person said "Not now" meanwhile or wrote there, or its message waits there now.
        let Some(cut) = self.parts.resume.cut.iter().find(|c| c.chat == id).cloned() else { return true };
        let Some(chat) = self.chats.iter().find(|c| c.known.id == id) else {
            self.resume_note(id, GONE.into(), true, cx);
            return true;
        };
        if chat.running() {
            self.parts.resume.drop_cut(id);
            return true;
        }
        if chat.loading || chat.shortening {
            return false;
        }
        let last = chat.messages.last();
        let command = last.is_some_and(|m| self.commands(&m.prompt));
        let name = title(&chat.known).to_string();
        // These can be put right, and then it can be tried again.
        let ready = if chat.unread { Err(chat.why_shut().0) } else { self.can_answer(chat).and_then(|()| chat.may_put()) };
        let done = match ready.map(|()| then(last, &cut, command)) {
            Ok(Then::On) => self.go_on_with(id, window, cx),
            Ok(Then::Same) => self.retry(id, None, window, cx).and_then(|went| if went { Ok(()) } else { Err("It did not go on. Open the chat to see why.".into()) }),
            Ok(Then::Over) => {
                self.say(format!("“{name}” had finished."), window, cx);
                Ok(())
            }
            Ok(Then::Look(why)) => {
                self.resume_note(id, why, true, cx);
                return true;
            }
            Err(why) => Err(why),
        };
        match done {
            Ok(()) => {
                self.parts.resume.drop_cut(id);
                self.resume_soon(window, cx);
                cx.notify();
            }
            Err(why) => self.resume_note(id, why, false, cx),
        }
        true
    }

    fn resume_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.resume.put_away(|_| true);
        self.resume_soon(window, cx);
        cx.notify();
    }

    /// Whether going on costs extra beside a plan.
    fn resume_paid(&self, known: &Known) -> bool {
        self.next_model(known).is_some_and(|model| self.paid(&model))
    }

    /// The second part of a line, and whether it can go on.
    fn resume_about(&self, cut: &Cut, known: &Known, now: u64, together: bool) -> (String, bool) {
        match () {
            _ if cut.busy => ("Opening the chat…".into(), false),
            _ if !cut.note.is_empty() => (cut.note.clone(), !cut.stays),
            _ if together => (format!("{}, {}", folder(&known.project), far(cut)), true),
            _ => (format!("{}, cut off {}, {}", folder(&known.project), when(cut.at, now), far(cut)), true),
        }
    }

    fn resume_lines(&self) -> Vec<Line<'_>> {
        let (now, all) = (now(), &self.parts.resume.cut);
        let together = together(all, now);
        let lines = all.iter().filter_map(|cut| {
            let known = self.saved.chats.iter().find(|k| k.id == cut.chat)?;
            let (about, go) = self.resume_about(cut, known, now, together);
            Some(Line { cut, known, about, go: go.then(|| if self.resume_paid(known) { "Go on (API key)" } else { "Go on" }) })
        });
        lines.collect()
    }

    /// The other chats that hold words which came back.
    fn resume_unsent(&self, cx: &App) -> Vec<&Known> {
        let ids = self.parts.resume.unsent.iter().filter(|id| **id != self.current);
        ids.filter_map(|id| self.chats.iter().find(|c| c.known.id == *id && self.wrote(c, cx))).map(|c| &c.known).collect()
    }

    fn resume_narrow(&self) -> bool {
        (if self.beside_wide() > 0. { self.beside_wide() } else { Room::now().page }) < 560.
    }

    /// About how much room the strip takes from what stands above it.
    pub fn resume_high(&self, cx: &App) -> f32 {
        let (cut, names) = (self.parts.resume.cut.len() as f32, !self.resume_unsent(cx).is_empty());
        let lines = if cut > 0. { 72. + 43. * cut } else { 0. } + if names { 33. } else { 0. };
        lines.min(Room::now().high * 0.4)
    }

    fn resume_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.chat().filter(|c| c.known.own())?;
        let r = &self.parts.resume;
        let unsent = self.resume_unsent(cx);
        if r.cut.is_empty() && unsent.is_empty() {
            return None;
        }
        let ready = self.model_of(None).is_some();
        let go = |id: SharedString, label: &'static str, ids: Vec<String>, main: bool, cx: &mut Context<Self>| {
            let b = button(id, label).disabled(!ready).when(!ready, |b| b.tooltip(self.no_model()));
            let act = cx.listener(move |this, click: &ClickEvent, window, cx| {
                // After the first click another line may stand in the same place.
                if click.click_count() < 2
                    && let Err(why) = this.resume_go(&ids, window, cx)
                {
                    this.fail(why, window, cx);
                }
            });
            if main { b.primary() } else { b.outline() }.on_click(act)
        };
        let lines = self.resume_lines();
        let can: Vec<_> = lines.iter().filter(|l| l.go.is_some()).map(|l| l.cut.chat.clone()).collect();
        let paid = lines.iter().any(|l| l.go.is_some_and(|go| go != "Go on"));
        let all = (can.len() > 1).then(|| go("resume-all".into(), if paid { "Go on with all (API key)" } else { "Go on with all" }, can.clone(), true, cx));
        let later = button("resume-later", "Not now").ghost().tooltip(if r.cut.is_empty() { "They stay in their chats." } else { "They stay in the list. Open one to go on any time." }).on_click(cx.listener(|this, _, window, cx| {
            this.parts.resume.unsent.clear();
            this.resume_later(window, cx);
        }));
        let names = (!unsent.is_empty()).then(|| {
            let names = unsent.iter().enumerate().map(|(i, known)| {
                let (known, name) = ((*known).clone(), title(known).to_string());
                button(("resume-unsent", i), brief(&name, 31)).ghost().text_color(rgb(TEXT)).tooltip("What you wrote there is not sent yet").accessibility_label(format!("Open {name}")).on_click(cx.listener(move |this, _, window, cx| this.open_anywhere(known.clone(), window, cx)))
            });
            row().flex_1().min_w_0().flex_wrap().gap_1().child(small().flex_none().child("Not sent yet:")).children(names)
        });
        if r.cut.is_empty() {
            return Some(row().w_full().gap_2().py(px(3.)).child(dot(WAIT)).children(names).child(later).into_any_element());
        }
        let crash = r.crashed().then(|| button("resume-crash", "What went wrong").ghost().tooltip(crash::WORDS).on_click(|_, _, _| crash::show()));
        // In a narrow window the time in the heading has to show, and three chats have to fit.
        let narrow = self.resume_narrow();
        let (beside, below) = if narrow { (None, all) } else { (all, None) };
        let head = row().w_full().gap_2().child(dot(WAIT)).child(div().flex_1().min_w_0().pl_1().truncate().font_weight(FontWeight::MEDIUM).child(heading(&r.cut, now()))).children(beside).child(later);
        let words = if narrow { reason(&r.cut) } else { format!("{} {BY_ITSELF}", reason(&r.cut)) };
        let why = row().w_full().gap_2().child(small().when(narrow, |d| d.flex_1()).min_w_0().child(words)).children(crash).children(below);
        let only = can.len() == 1;
        let rows = lines.into_iter().enumerate().map(|(i, Line { cut, known, about, go: word })| {
            let (open, see, name) = (known.clone(), known.clone(), title(known).to_string());
            let words = keyed(div().id(("resume-line", i)).test_support().aria_label(format!("Open {name}, {about}")))
                .flex_1()
                .min_w(px(140.))
                .cursor_pointer()
                .rounded(px(4.))
                .child(div().truncate().child(name.clone()))
                .child(small().map(|d| if cut.note.is_empty() { d.truncate() } else { d.text_color(rgb(WAIT)) }).child(about))
                .on_click(cx.listener(move |this, _, window, cx| this.open_anywhere(open.clone(), window, cx)));
            let way = match word {
                Some(word) => Some(go(SharedString::from(format!("resume-go-{i}")), word, vec![cut.chat.clone()], only, cx).accessibility_label(word.replace("Go on", &format!("Go on with {name}")))),
                None if cut.busy => None,
                None => Some(button(("resume-open", i), "Open").outline().accessibility_label(format!("Open {name}")).on_click(cx.listener(move |this, _, window, cx| this.open_anywhere(see.clone(), window, cx)))),
            };
            row().w_full().flex_wrap().gap_x_3().gap_y_1().child(words).children(way)
        });
        Some(col().w_full().gap(px(5.)).py(px(5.)).child(head).child(why).children(rows).children(names).into_any_element())
    }

    /// The same for a phone. What is not sent yet shows in the chats themselves there.
    pub(super) fn resume_told(&self) -> Value {
        let lines = self.resume_lines();
        if lines.is_empty() {
            return Value::Null;
        }
        let ready = self.model_of(None).is_some();
        let words: Vec<_> = lines.iter().filter_map(|l| l.go).filter(|_| ready).collect();
        let all = match words.len() {
            0 | 1 => "",
            _ if words.iter().any(|w| *w != "Go on") => "Go on with all (API key)",
            _ => "Go on with all",
        };
        let rows = lines.iter().map(|l| json!({ "id": l.cut.chat, "title": mild(title(l.known)), "about": mild(&l.about), "go": l.go.filter(|_| ready).unwrap_or_default() }));
        let r = &self.parts.resume;
        json!({ "title": heading(&r.cut, now()), "why": format!("{} {BY_ITSELF}", reason(&r.cut)), "all": all, "rows": rows.collect::<Vec<_>>() })
    }

    fn resume_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let all: Vec<_> = self.parts.resume.cut.iter().filter(|c| !c.stays).map(|c| c.chat.clone()).collect();
        match what {
            "go" => {
                let one: Vec<_> = all.into_iter().filter(|id| with["id"] == id.as_str()).collect();
                let known = if one.is_empty() { Err("This chat has gone on already.".into()) } else { Ok(()) };
                back.done(known.and_then(|()| self.resume_go(&one, window, cx)));
            }
            "all" => back.done(self.resume_go(&all, window, cx)),
            "later" => {
                self.resume_later(window, cx);
                back.done(Ok(()));
            }
            _ => back.no(UNKNOWN),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Chat, Cut, Duration, End, Files, Held, Known, Message, NOT_KEPT, Next, OFTEN, Paper, Pictures, Put, Quote, Resume, Then, Why, Words, brief, clock, drawn, due, far, found, heading, lacks, list, name, pictures, reason, then, went};
    use crate::chat::{Tool, ToolState};
    use gpui_kit::{Image, ImageFormat};
    use serde_json::Value;
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::path::PathBuf;
    use std::sync::Arc;

    const NOON: u64 = 1_766_577_600_000;
    const DAY: u64 = 86_400_000;

    fn cut(chat: &str) -> Cut {
        Cut { chat: chat.into(), at: NOON, ..Default::default() }
    }

    fn put(text: &str) -> Put {
        Put { text: text.into(), ..Default::default() }
    }

    fn key() -> String {
        ["Use sk-", "abcdefghijklmnopqrst"].concat()
    }

    fn typed(text: &str) -> Words {
        Words { text: text.into(), ..Default::default() }
    }

    fn picture(byte: u8) -> Arc<Image> {
        Arc::new(Image::from_bytes(ImageFormat::Png, vec![byte; 8]))
    }

    /// A message that a model has read.
    fn message(prompt: &str, end: End) -> Message {
        Message { prompt: prompt.to_string().into(), taken: Some(prompt.to_string().into()), reply: "Some of it".into(), end, ..Default::default() }
    }

    /// One that nobody has answered.
    fn silent(prompt: &str) -> Message {
        Message { reply: "".into(), taken: None, ..message(prompt, End::Unsaved) }
    }

    /// A folder of its own, and how the files in it are read.
    fn place() -> (PathBuf, impl Fn() -> Files) {
        let folder = std::env::temp_dir().join(format!("luma-resume-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = |name: &str| folder.join(name).to_string_lossy().into_owned();
        let (main, drawn) = (path("resume"), path("pictures"));
        (folder, move || Files::load(&main, &drawn))
    }

    fn paper(text: &str, pictures: &[&Arc<Image>]) -> Paper {
        Paper { held: vec![Held { text: text.into(), pictures: pictures.iter().map(|p| name(p)).collect(), ..Default::default() }], ..Default::default() }
    }

    fn named(all: &[Cut]) -> Vec<&str> {
        all.iter().map(|c| c.chat.as_str()).collect()
    }

    #[test]
    fn what_was_at_work_is_found_once() {
        let paper = Paper { seen: NOON + 5, why: Why::Windows, cut: vec![cut("a"), cut("b"), cut("gone")], works: vec![Cut { steps: 3, ..cut("b") }, cut("c")], ..Default::default() };
        let all = found(&paper, |id| id != "gone");
        assert_eq!(named(&all), ["a", "b", "c"]);
        assert_eq!(all.iter().map(|c| (c.at - NOON, c.why)).collect::<Vec<_>>(), [(0, Why::Down), (5, Why::Windows), (5, Why::Windows)]);
        assert_eq!(all[1].steps, 3);
    }

    #[test]
    fn only_what_changed_is_written() {
        let second = Duration::from_secs(1);
        assert!(due(false, false, second) && !due(true, false, OFTEN) && !due(true, true, second) && due(true, true, OFTEN));
        let held = |text: &str| Held { text: text.into(), ..Default::default() };
        let paper = |text: &str, works: Cut| Paper { works: vec![works], held: vec![held(text)], ..Default::default() };
        let before = paper("Half", cut("a"));
        // How far it got can wait. What was typed cannot, nor that it did something, nor that OMP has the message now.
        let far = |steps: usize| paper("Half", Cut { steps, last: "read".into(), ..cut("a") });
        assert_eq!(far(1).mark(), Paper { seen: 9, ..far(2) }.mark());
        assert_ne!(before.mark(), far(1).mark());
        assert_ne!(before.mark(), paper("Half a", cut("a")).mark());
        assert_ne!(before.mark(), paper("Half", Cut { words: Some(put("Hello")), ..cut("a") }).mark());
        let forgotten = |words: Put| Paper { cut: vec![Cut { words: Some(words), ..cut("a") }], ..Default::default() };
        assert_ne!(forgotten(put("Hello")).mark(), forgotten(Put::default()).mark());
    }

    #[test]
    fn an_older_paper_never_replaces_a_newer() {
        let (folder, open) = place();
        let (one, two) = (picture(1), picture(2));
        let mut files = open();
        files.put(2, paper("New", &[&one]), &[one.clone()]).unwrap();
        files.put(1, paper("Old", &[]), &[]).unwrap();
        let again = open();
        assert_eq!(again.main.now.held[0].text, "New");
        assert_eq!(again.main.now.held[0].words(&drawn(&again.pictures.now)).pictures[0].bytes(), one.bytes());
        // A picture that is there already is not needed again, and one that nothing names goes.
        files.put(3, paper("Newer", &[&one, &two]), &[two.clone()]).unwrap();
        assert_eq!(open().pictures.now.len(), 2);
        files.put(4, paper("Sent", &[]), &[]).unwrap();
        assert!(open().pictures.now.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_in_use_costs_neither_of_them() {
        let (folder, open) = place();
        let one = picture(1);
        open().put(1, paper("Half", &[&one]), &[one.clone()]).unwrap();
        for name in ["resume.json", "pictures.json"] {
            let held = std::fs::File::options().read(true).share_mode(0).open(folder.join(name)).unwrap();
            let mut files = open();
            drop(held);
            assert!(files.shut() && files.put(1, paper("Other", &[]), &[]).is_err());
            let again = open();
            assert_eq!((again.main.now.held[0].text.as_str(), again.pictures.now.len()), ("Half", 1));
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_keeps_its_pictures_beside() {
        let (folder, open) = place();
        let one = picture(1);
        open().put(1, paper("Half", &[&one]), &[one.clone()]).unwrap();
        std::fs::write(folder.join("resume.json"), "{ half").unwrap();
        let mut files = open();
        assert!(files.pictures.now.is_empty() && !files.shut());
        files.put(1, paper("New", &[]), &[]).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("resume.broken.json")).unwrap(), "{ half");
        assert!(std::fs::read_to_string(folder.join("pictures.broken.json")).unwrap().contains(&name(&one)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_that_could_not_be_written_is_not_forgotten() {
        let (folder, open) = place();
        let (one, two) = (picture(1), picture(2));
        let mut files = open();
        files.put(1, paper("Half", &[&one]), &[one.clone()]).unwrap();
        let held = std::fs::File::options().read(true).share_mode(1).open(folder.join("pictures.json")).unwrap();
        assert!(files.put(2, paper("Half", &[&one, &two]), &[two.clone()]).is_err());
        drop(held);
        assert_eq!(open().pictures.now.len(), 1);
        // The next time it goes in, and the first one is still known.
        files.put(3, paper("Half", &[&one, &two]), &[two.clone()]).unwrap();
        assert_eq!(open().pictures.now.len(), 2);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_put_away_or_forgotten() {
        let (folder, open) = place();
        let with = |chat: &str, turn: u64| Cut { words: Some(put("Look at it")), turn: Some(turn), ..cut(chat) };
        let mut r = Resume::of(open());
        r.cut = vec![with("a", 1), cut("b"), with("c", 2)];
        r.rest = vec![with("d", 3)];
        r.put_away(|c| c.chat != "c");
        // What nobody has to hear of goes, but no message that is only here.
        assert_eq!((named(&r.cut), named(&r.kept)), (vec!["c"], vec!["a"]));
        r.forget(|c| c.turn == Some(1) || c.turn == Some(3));
        assert!(r.kept.is_empty() && r.rest[0].message().is_none() && r.cut[0].message().is_some());
        r.forget(|c| c.turn == Some(2));
        // Its line stays, for the chat was cut off all the same.
        assert!(r.cut[0].words == Some(Put::default()));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_refused_message_is_never_sent_again() {
        let look = Then::Look("The model refused this. It is not sent again.".into());
        let judged = || serde_json::from_value(serde_json::json!({ "id": 7, "sure": true })).ok();
        for end in [End::Failed, End::Stopped, End::CutOff, End::Unsaved, End::Done] {
            let ways = [
                Message { stopped: true, ..message("Do it", end) },
                Message { refused: judged(), ..message("Do it", end) },
                Message { error: Some("400 This was stopped. (cyber_policy)".into()), ..message("Do it", end) },
            ];
            for refused in &ways {
                for words in [None, Some(Put::default()), Some(put("Do it"))] {
                    assert_eq!(then(Some(refused), &Cut { words, steps: 2, beside: true, ..cut("a") }, false), look);
                }
            }
        }
        // While it runs, it is not even written down.
        let mut chat = Chat { prompt: Some("p".into()), messages: vec![Message { stopped: true, ..message("Do it", End::Running) }], ..Default::default() };
        assert!(chat.at_work().is_none());
        chat.messages[0].stopped = false;
        assert!(chat.at_work().is_some());
    }

    #[test]
    fn a_message_omp_never_got_waits() {
        let next = put("And the next");
        for end in [End::Done, End::Stopped, End::Failed] {
            assert!(lacks(Some(&message("The first", end)), &next));
        }
        assert!(lacks(Some(&Message { stopped: true, ..message("The first", End::Failed) }), &next) && lacks(None, &next));
        // The same words, said twice.
        assert!(lacks(Some(&message("And the next", End::Done)), &next));
        // This is it, and if a model refused it, it stays with that.
        assert!(!lacks(Some(&silent("And the next")), &next) && !lacks(Some(&Message { stopped: true, ..message("And the next", End::Done) }), &next));
    }

    #[test]
    fn a_message_that_is_not_written_down_is_not_guessed() {
        let hidden = Cut { words: Some(Put::default()), ..cut("a") };
        for last in [None, Some(&message("The first", End::Done)), Some(&message("The first", End::Stopped))] {
            assert_eq!(then(last, &hidden, false), Then::Look(NOT_KEPT.into()));
        }
        assert_eq!(then(None, &cut("a"), false), Then::Look("Nothing of it was saved.".into()));
        // The history has it without its key, or a part of Luma had said more than what shows.
        assert_eq!(then(Some(&silent("Use --token=[secret removed]")), &hidden, false), Then::Look("A key or password in it was not kept. Open the chat and write it again.".into()));
        assert_eq!(then(Some(&silent("Look at it")), &hidden, false), Then::Look("It has no answer yet. Open the chat to ask again.".into()));
    }

    #[test]
    fn a_message_does_not_go_out_without_its_picture() {
        let one = picture(1);
        let lost = Cut { words: Some(Put { pictures: vec![name(&one)], ..put("Look at it") }), ..cut("a") };
        assert_eq!(then(Some(&silent("Look at it")), &lost, false), Then::Look("Its picture is gone. Open the chat and write it again.".into()));
        assert_eq!(then(Some(&Message { pictures: vec![one], ..silent("Look at it") }), &lost, false), Then::Same);
    }

    #[test]
    fn what_no_model_got_goes_out_once_more() {
        let lost = Cut { words: Some(put("Look at it")), ..cut("a") };
        assert_eq!(then(Some(&silent("Look at it")), &lost, false), Then::Same);
        assert_eq!(then(Some(&silent("Look at it")), &cut("a"), false), Then::Same);
        assert_eq!(then(Some(&message("Look at it", End::Stopped)), &cut("a"), false), Then::On);
    }

    #[test]
    fn steps_nobody_knows_of_stop_that() {
        assert_eq!(then(Some(&silent("Look at it")), &Cut { steps: 2, ..cut("a") }, false), Then::Look("It did 2 steps, and OMP kept none of them. Open it and decide.".into()));
    }

    #[test]
    fn a_command_is_left_to_the_person() {
        assert_eq!(then(Some(&silent("/shorten")), &cut("a"), true), Then::Look("This was a command. Open the chat to run it again.".into()));
        assert_eq!(then(Some(&message("/shorten", End::Stopped)), &cut("a"), true), Then::On);
    }

    #[test]
    fn helpers_that_were_cut_off_go_on() {
        assert_eq!(then(Some(&message("Do it", End::Done)), &Cut { beside: true, ..cut("a") }, false), Then::On);
    }

    #[test]
    fn a_finished_one_is_over() {
        assert_eq!(then(Some(&message("Do it", End::Done)), &cut("a"), false), Then::Over);
        assert_eq!(then(Some(&message("Do it", End::Failed)), &cut("a"), false), Then::Look("It failed. Open it to see why.".into()));
    }

    #[test]
    fn how_far_it_got() {
        assert_eq!(far(&cut("a")), "it had not said anything yet");
        assert_eq!(far(&Cut { said: true, ..cut("a") }), "it was writing its answer");
        assert_eq!(far(&Cut { steps: 14, list: "3/7".into(), last: "read main.cpp".into(), said: true, ..cut("a") }), "14 steps, 3 of 7 on its list, the last: read main.cpp");
        assert_eq!(far(&Cut { asked: true, steps: 1, last: "ask".into(), ..cut("a") }), "it waited for your answer, 1 step");
        assert_eq!(far(&Cut { beside: true, ..cut("a") }), "its helpers still worked");
        // What was said to it on the way did not start it anew.
        let tool = |title: &str| Tool { id: "t".into(), title: title.into(), says: String::new(), args: Value::Null, state: ToolState::Done, said: String::new(), step: Default::default() };
        let messages = vec![Message { tools: vec![tool("old")], ..message("Before", End::Done) }, Message { tools: vec![tool("read a"), tool("bash b\nmore")], ..message("Do it", End::Done) }, Message { joins: true, end: End::Running, ..Default::default() }];
        let now = Chat { prompt: Some("p".into()), written: true, messages, ..Default::default() }.at_work().unwrap();
        assert_eq!((now.steps, now.last.as_str(), now.words), (2, "bash b", Some(Put::default())));
        // One that is shortened says so, and what looks like a key is not said, wherever it stands.
        let long = |title: String| Chat { prompt: Some("p".into()), messages: vec![Message { tools: vec![tool(&title)], ..message("Do it", End::Running) }], ..Default::default() }.at_work().unwrap().last;
        assert_eq!(long("x".repeat(130)), format!("{}…", "x".repeat(120)));
        assert_eq!(long(format!("bash {} --token={}", "x".repeat(108), "a1b2".repeat(5))), "");
        assert_eq!((brief("four", 4), brief("five and", 5)), ("four".into(), "five…".into()));
    }

    #[test]
    fn a_message_of_a_part_of_luma_can_go_out_again() {
        let chat = |foreign: bool, whole: Option<&str>| Chat { prompt: Some("p".into()), known: Known { foreign, ..Default::default() }, messages: vec![Message { whole: whole.map(Into::into), turn: Some(7), taken: None, ..message("Look at it", End::Running) }], ..Default::default() };
        let now = chat(true, None).at_work().unwrap();
        assert_eq!((now.turn, now.words), (Some(7), Some(Put { foreign: true, ..put("Look at it") })));
        // The model got more than what shows. That is not here, so it is not sent without it.
        assert_eq!(chat(true, Some("Look at it, and more")).at_work().unwrap().words, Some(Put::default()));
    }

    #[test]
    fn names_make_a_sentence() {
        let names = |n: usize| list(&["“A”", "“B”", "“C”"][..n].iter().map(|n| n.to_string()).collect::<Vec<_>>());
        assert_eq!([names(0), names(1), names(2), names(3)], ["", "“A”", "“A” and “B”", "“A”, “B” and “C”"]);
    }

    #[test]
    fn the_heading_has_the_time() {
        let time = clock(NOON, NOON);
        assert_eq!(heading(&[cut("a")], NOON), format!("A chat was cut off at {time}"));
        assert_eq!(heading(&[cut("a"), cut("b"), cut("c")], NOON), format!("3 chats were cut off at {time}"));
        assert_eq!(heading(&[cut("a"), cut("b")], NOON + 3 * DAY), format!("2 chats were cut off on {}", clock(NOON, NOON + 3 * DAY)));
        assert_eq!(heading(&[cut("a"), Cut { at: NOON + DAY, ..cut("b") }], NOON + DAY), "2 chats were cut off");
        let why = |why| reason(&[cut("a"), Cut { at: NOON + 1, why, ..cut("b") }]);
        assert_eq!(why(Why::Closed), "Luma was closed while they worked.");
        assert_eq!(why(Why::Windows), "Windows shut down while they worked.");
        assert_eq!(why(Why::Crashed), "Luma ended by itself while they worked.");
        assert_eq!(reason(&[cut("a")]), "Luma or the PC stopped without warning while it worked.");
    }

    #[test]
    fn words_come_back_as_they_were() {
        let (one, two) = (picture(1), picture(2));
        let quote = |text: &str, reply: &str| Quote { text: text.into(), reply: reply.into() };
        let words = Words { quotes: vec![quote("first", "why?"), quote("second", "")], pictures: vec![one.clone()], ..typed("Half a mess") };
        let line = vec![Words { pictures: vec![two.clone()], ..typed("Then this") }, Words { foreign: true, ..typed("From a swarm") }, typed("And this"), typed(&key())];
        let held = Held::new(Known { title: "Notes".into(), ..Default::default() }, &words, &Next { waiting: line, ..Default::default() });
        let hidden = Held { text: key(), ..Default::default() };
        let paper = Paper { held: vec![held, hidden], small: Some(key()), ..Default::default() }.clean();
        let written = serde_json::to_string(&paper).unwrap();
        assert!(!written.contains("From a swarm") && !written.contains("sk-abc"));
        let again: Paper = serde_json::from_str(&written).unwrap();
        // Of what is left out it is known that something was there.
        assert_eq!((again.held.len(), again.held[0].hidden, again.held[1].hidden, again.held[1].name()), (2, true, true, "a new chat".into()));
        assert_eq!(again.small.as_deref(), Some(""));
        let all: Pictures = [&one, &two].into_iter().map(|p| (name(p), pictures::parts(&[p.clone()]).remove(0))).collect();
        let all = drawn(&all);
        let (back, next) = (again.held[0].words(&all), again.held[0].next(&all));
        assert_eq!((back.text.as_str(), &back.quotes, back.pictures[0].bytes()), ("Half a mess", &words.quotes, one.bytes()));
        assert_eq!(next.waiting.iter().map(|w| (w.text.as_str(), w.pictures.len())).collect::<Vec<_>>(), [("Then this", 1), ("And this", 0)]);
        // They wait for the person.
        assert!(next.paused && next.soon.is_empty());
    }

    #[test]
    fn a_key_is_never_written_down() {
        let works = Cut { words: Some(put(&key())), ..cut("a") };
        let quoted = Held { quotes: vec![["q".into(), key()]], waiting: vec![put("Then this")], ..Default::default() };
        let paper = Paper { works: vec![works], held: vec![quoted], ..Default::default() }.clean();
        assert!(!serde_json::to_string(&paper).unwrap().contains("sk-"));
        assert_eq!((paper.works[0].words.as_ref(), paper.held[0].waiting.len()), (Some(&Put::default()), 1));
    }

    #[test]
    fn our_words_are_no_command() {
        for words in [went(false, true), went(true, true)] {
            assert!(words.starts_with("Luma was closed") && words.contains("First look at what is already in the folder"));
        }
        assert!(went(true, true).contains("IDA window") && !went(false, true).contains("IDA"));
        // One that the person stopped goes on with fewer words.
        assert_eq!((went(true, false), went(false, false)), ("Continue where you stopped.", "Continue where you stopped."));
    }
}
