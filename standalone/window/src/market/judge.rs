//! A model of the person's choice reads a thing before it is added. It can only warn: what Luma's own rules stop is never
//! given to it, and it takes away none of their lines.
//!
//! The chat it reads in is hidden and begins as `FEATURE.id`, so it gets no tools and nothing else (`market::reads_alone`).
//! All it knows stands in its one message, which `text` writes. `text` also reads the answer and believes none of it.

mod text;

use super::{File, Load, Look, Reply, Trouble};
use crate::Luma;
use crate::board::wait::clock;
use crate::chat::start::Start;
use crate::chat::{End, Message};
use crate::check::{Other, Paid, Pick, Worked, label, name, paid, provider};
use crate::features::Event;
use crate::hub::{self, Snapshot};
use crate::keep::Kept;
use crate::look::*;
use crate::omp::Mode;
use crate::phone::gate::{hash, hex, random};
use crate::settings::entry_more;
use crate::squad::{Fault, Outcome};
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::{Either, select};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, Instant};
use text::{Asked, Cover};

/// A reader that takes longer is stopped.
const LONGEST: Duration = Duration::from_secs(5 * 60);
/// Words that are kept. The oldest go first.
const KEPT: usize = 400;
/// Things whose sums are known without working them out again: the ones on screen.
const KNOWN: usize = 3;
/// What small, fast models have in their names, the ones for reading first.
const FAST: [&str; 8] = ["haiku", "luna", "flash", "mini", "fast", "small", "lite", "nano"];
/// What such a model has in its name if it is not for reading.
const OTHERS: [&str; 7] = ["image", "audio", "tts", "live", "realtime", "transcribe", "embedding"];

const STOPS: &str = "Luma does not add this, so no model reads it.";
pub(super) const BUSY: &str = "Another one is being read.";
/// Somebody pressed Stop, here or elsewhere, so nothing went wrong.
pub(super) const STOPPED: &str = "It was stopped.";
const REFUSED: &str = "It refused. Luma asks no other model about this.";
/// The history does not run, so nobody looked at the answer.
const UNSURE: &str = "It gave no answer that Luma can use, and Luma cannot tell whether that was a refusal. So it asks no other model about this.";
const BROKE: &str = "It ended without an answer.";
const SLOW: &str = "It took too long, so it was stopped.";
const TOO_LONG: &str = "It cannot take so much at once. Pick a model that can.";
/// The history covers the keys in what lies on this PC. Without it nothing of that goes to anybody.
const UNCOVERED: &str = "Luma could not look for keys in it, so it was not sent.";
/// Why nobody reads although somebody should.
const LOADING: &str = "Luma has no list of your models yet. Try again in a moment.";
const GONE: &str = "Luma cannot use it for this any more. Pick another model for it.";
const DEARER: &str = "It may cost something now, and did not when you picked it. Pick it again if that is fine, or another one.";
const LOST: &str = "Luma could not read what you chose for this. Pick a model for it, or add it without one.";
/// The name for one that was not picked yet, in sentences such as "A model could not read it".
const SOME: &str = "A model";

/// What the model makes of it, the gravest last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Word {
    Fine,
    Careful,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub what: String,
    /// "" where it is about no place.
    pub file: String,
    /// Counted from 1. None is the whole file.
    pub line: Option<usize>,
}

/// What a model said of a thing. If its word is "fine" and there are points, those are Luma's own on what nobody read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    /// As "provider/model", and as the person reads it.
    pub model: String,
    pub name: String,
    pub word: Word,
    /// One sentence on what the thing really does.
    pub does: String,
    pub points: Vec<Point>,
    /// So many files of so many.
    pub read: usize,
    pub of: usize,
    /// In seconds since 1970.
    pub at: i64,
}

/// What lies in `market-read.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Read {
    /// The model the person picked.
    by: Option<Pick>,
    /// Things are added without a reader.
    off: bool,
    /// What stood here could not be read. It may have been that the person wants no reader, so nobody reads before they choose
    /// once more.
    lost: bool,
    /// Each with the sum of the thing. The latest last.
    said: Vec<(String, Verdict)>,
    /// What was refused, by the sum of its files alone, each with the model that did.
    refused: Vec<(String, String)>,
}

impl Read {
    /// Puts down how a reading went: what was said, or that the model refused.
    fn note(&mut self, sums: &Sums, model: &str, said: Option<&Verdict>) {
        self.refused.retain(|(of, by)| *of != sums.files || by != model);
        match said {
            Some(said) => {
                self.said.retain(|(of, by)| *of != sums.whole || by.model != model);
                self.said.push((sums.whole.clone(), said.clone()));
            }
            None => self.refused.push((sums.files.clone(), model.into())),
        }
        self.said.drain(..self.said.len().saturating_sub(KEPT));
        self.refused.drain(..self.refused.len().saturating_sub(KEPT));
    }

    /// Puts down what a reading came to, and says whether that is something to keep: an answer, or a refusal. If it was read
    /// `again`, its answer takes the place of all before.
    fn heard(&mut self, sums: &Sums, model: &str, again: bool, said: &Result<Verdict, (String, bool)>) -> bool {
        match said {
            Ok(said) => {
                if again {
                    self.anew(sums);
                }
                self.note(sums, model, Some(said));
            }
            Err((_, true)) => self.note(sums, model, None),
            Err(_) => return false,
        }
        true
    }

    /// All that was said of a thing makes room for what is said of it next. What was refused stays.
    fn anew(&mut self, sums: &Sums) {
        self.said.retain(|(of, _)| *of != sums.whole);
    }

    /// The word that counts: the gravest, and of two alike the later. While something is still to be added, that another
    /// model than the `reader` found nothing does not count.
    fn word(&self, sum: &str, reader: Option<&str>, added: bool) -> Option<&Verdict> {
        let all = self.said.iter().filter(|(of, _)| of == sum).map(|(_, said)| said);
        all.filter(|said| added || said.word != Word::Fine || reader.is_none_or(|reader| reader == said.model)).max_by_key(|said| said.word)
    }

    /// The model that refused something with these files.
    fn refusal(&self, files: &str) -> Option<&str> {
        self.refused.iter().find(|(of, _)| of == files).map(|(_, by)| by.as_str())
    }

    fn nothing(&self) -> bool {
        self.by.is_none() && !self.off && self.said.is_empty() && self.refused.is_empty()
    }
}

/// What a thing is known by.
#[derive(Clone, Debug, PartialEq)]
struct Sums {
    /// Of all its files. What one model refuses, no other gets, wherever else it lies.
    files: String,
    /// Of these, of whose it is, and of what the list says of it: the same files from somebody else are another thing.
    whole: String,
}

/// A thing whose sums are known.
struct Known {
    repo: String,
    entry: Option<Value>,
    files: Vec<File>,
    sums: Sums,
}

impl Known {
    fn is(&self, load: &Load) -> bool {
        let same = |(one, other): (&File, &File)| Arc::ptr_eq(&one.bytes, &other.bytes) && one.path == other.path;
        self.repo == load.from.repo && self.files.len() == load.files.len() && self.files.iter().zip(&load.files).all(same) && self.entry == load.entry
    }
}

/// SHA-256 over all of a thing.
fn sums(load: &Load) -> Option<Sums> {
    let mut files: Vec<_> = load.files.iter().collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut all = vec![];
    for file in files {
        all.extend(hash(file.path.as_bytes())?);
        all.extend(hash(&file.bytes)?);
    }
    let files = hash(&all)?;
    let entry = load.entry.as_ref().map(Value::to_string).unwrap_or_default();
    let whole = hash(&[hash(load.from.repo.to_lowercase().as_bytes())?, hash(entry.as_bytes())?, files].concat())?;
    Some(Sums { files: hex(&files), whole: hex(&whole) })
}

/// What is being read now.
struct Reading {
    number: usize,
    /// As it went to the model: what looked like a key is covered in it.
    load: Arc<Load>,
    sums: Sums,
    /// It was read before, and the person wants a new word in the place of all others.
    again: bool,
    model: String,
    /// The hidden chat, once it started, and what it was asked.
    chat: String,
    asked: Asked,
    took: Worked,
    /// It ended, and the history looks at how.
    ended: bool,
    /// Who waits for it.
    tell: Vec<oneshot::Sender<Result<Verdict, String>>>,
    _work: Task<()>,
}

pub struct Judge {
    kept: Kept<Read>,
    now: Option<Reading>,
    count: usize,
    sums: RefCell<Vec<Known>>,
}

impl Judge {
    pub fn new(_: &mut Window, _: &mut Context<Luma>) -> Self {
        let mut kept = Kept::<Read>::load("market-read");
        // It is empty for most people. Else it was set aside, or it is there and cannot be read, and then `save` says so.
        if kept.aside.is_some() || kept.now.nothing() && !kept.now.lost && hub::home().join("market-read.json").exists() && kept.save().is_err() {
            kept.now.lost = true;
            // So that the next start knows it too. A file that cannot be read stays as it is.
            let _ = kept.save();
        }
        Self { kept, now: None, count: 0, sums: RefCell::default() }
    }

    /// The sums of a thing. They are asked for whenever the page is drawn.
    fn sums(&self, load: &Load) -> Option<Sums> {
        let mut all = self.sums.borrow_mut();
        if let Some(known) = all.iter().find(|known| known.is(load)) {
            return Some(known.sums.clone());
        }
        let sums = sums(load)?;
        all.truncate(KNOWN - 1);
        all.insert(0, Known { repo: load.from.repo.clone(), entry: load.entry.clone(), files: load.files.clone(), sums: sums.clone() });
        Some(sums)
    }
}

/// The models that can read, those on a plan first.
fn readers(s: &Snapshot) -> Vec<Other> {
    let account = |model: &str| provider(model).filter(|p| !s.beside_plan(p)).map(|p| paid(s, p));
    let mut all: Vec<_> = s.choices().into_iter().filter_map(|model| Some(Other { paid: account(&model)?, model })).collect();
    all.sort_by_key(|o| o.paid);
    all
}

/// The model that reads while the person picked none: a small, fast one on a plan, or else what a chat on a plan starts
/// with. Never one that may cost something.
fn first(s: &Snapshot) -> Option<Other> {
    let plans = || readers(s).into_iter().filter(|o| o.paid == Paid::Plan);
    let parts = |model: &str| name(model).to_lowercase().split(['-', '.', '_', ':', ' ']).map(String::from).collect::<Vec<_>>();
    let place = |model: &str| {
        let parts = parts(model);
        let kind = FAST.iter().position(|fast| parts.iter().any(|p| p == fast)).filter(|_| !parts.iter().any(|p| OTHERS.contains(&&**p)))?;
        // Longer numbers are dates, not versions.
        Some((kind, std::cmp::Reverse(parts.iter().filter(|p| p.len() < 4).filter_map(|p| p.parse::<u32>().ok()).collect::<Vec<_>>())))
    };
    let small = plans().filter_map(|o| Some((place(&o.model)?, o))).min_by(|a, b| a.0.cmp(&b.0)).map(|(_, o)| o);
    small.or_else(|| {
        let usual = s.accounts_by_use().into_iter().map(|a| format!("{}/{}", a.provider, a.first_model));
        usual.filter_map(|model| plans().find(|o| o.model == model)).next()
    })
}

/// Who reads a thing before it is added.
#[derive(Debug, PartialEq)]
enum Who {
    Is(Other),
    /// This one should, and why it cannot. No other one steps in.
    Not(String, &'static str),
    /// The person wants none, or has none that costs nothing and picked none.
    Nobody,
}

impl Who {
    /// What stands on the button while nobody can read.
    fn lacks(&self, pick: &str) -> String {
        match self {
            Who::Not(model, _) if model != SOME => format!("{} cannot read it now", name(model)),
            _ => pick.into(),
        }
    }
}

/// `loaded`: the list of models is there.
fn reader(s: &Snapshot, read: &Read, loaded: bool) -> Who {
    let all = || readers(s).into_iter();
    match &read.by {
        _ if read.off => Who::Nobody,
        Some(by) => match all().find(|o| o.model == by.model) {
            Some(o) if o.paid <= by.paid => Who::Is(o),
            Some(_) => Who::Not(by.model.clone(), DEARER),
            None => Who::Not(by.model.clone(), if loaded { GONE } else { LOADING }),
        },
        None if read.lost => Who::Not(SOME.into(), LOST),
        None if !loaded && all().next().is_none() => Who::Not(SOME.into(), LOADING),
        None => first(s).map_or(Who::Nobody, Who::Is),
    }
}

/// What is said of a thing that a model did not want to read. Nobody is asked about it again, also not in other words.
pub(super) fn refused(by: &str) -> String {
    format!("{} refused to read this, as far as Luma can tell. What one model refuses, Luma asks nobody again.", name(by))
}

/// What there is to say of a thing before a model is asked: why none is, or the word that counts already, unless it is to be
/// read `again`.
fn before(look: &Look, read: &Read, sums: &Sums, model: &str, again: bool) -> Result<Option<Verdict>, String> {
    if look.odd.iter().any(|o| o.stop) {
        return Err(STOPS.into());
    }
    if let Some(said) = read.word(&sums.whole, Some(model), false).filter(|_| !again) {
        return Ok(Some(said.clone()));
    }
    read.refusal(&sums.files).map_or(Ok(None), |by| Err(refused(by)))
}

/// What comes of an answer. The second says that no other model gets this. `refused` is what the history makes of the answer,
/// if it runs.
fn judged(out: &Outcome, m: &Message, refused: Option<bool>, load: &Load, asked: &Asked) -> Result<text::Answer, (String, bool)> {
    let whole = m.end == End::Done || m.end == End::Failed && m.error.is_none();
    match text::answer(&out.reply, load, asked, out.tokens.0 + out.tokens.1) {
        // It did its work, so what sounded like a refusal is a part of that.
        Ok(said) if whole => Ok(said),
        _ if refused == Some(true) || out.fault == Fault::Refused => Err((REFUSED.into(), true)),
        _ if refused.is_none() && (whole || !out.reply.trim().is_empty()) => Err((UNSURE.into(), true)),
        Err(why) if whole => Err((why.into(), false)),
        _ => Err((failure(out, m), false)),
    }
}

/// Why a model gave no whole answer.
fn failure(out: &Outcome, m: &Message) -> String {
    match (out.fault, m.trouble()) {
        (Fault::Limit, _) => match out.until.filter(|until| *until > crate::board::now()) {
            Some(until) => format!("Its limit is used up until {}.", clock(until, crate::board::now())),
            None => "Its limit is used up for now.".into(),
        },
        (_, "") => BROKE.into(),
        (_, why) if why.contains("too long") => TOO_LONG.into(),
        (_, why) => why.into(),
    }
}

/// Runs once, when the window is there. A reading does not go on after a restart, so what is left of its chats goes here.
pub fn start(luma: &mut Luma, window: &mut Window, cx: &mut Context<Luma>) {
    let before = luma.saved.chats.len();
    luma.saved.chats.retain(|c| !super::reads_alone(c));
    if luma.saved.chats.len() < before {
        luma.save(window, cx);
    }
}

/// The chat that reads is heard here.
pub fn news(luma: &mut Luma, event: &Event, window: &mut Window, cx: &mut Context<Luma>) {
    let Some(now) = &mut luma.parts.market.judge.now else { return };
    match event {
        // Whether it refused is known once the history has looked at it.
        Event::Ended { chat, turn, .. } if now.chat == *chat && !now.ended => {
            now.ended = true;
            let number = now.number;
            luma.ask_checks(json!({ "op": "check_over", "turn": turn }), window, cx, move |this, over, window, cx| this.judge_ended(number, over["refused"].as_bool(), window, cx));
        }
        // Nobody would see its question, and it was told to ask none.
        Event::Asks { chat } if now.chat == *chat => {
            let asks: Vec<_> = luma.questions().filter(|(known, _)| known.id == *chat).map(|(_, ask)| ask.clone()).collect();
            asks.iter().for_each(|ask| luma.answer(ask, None, cx));
        }
        _ => {}
    }
}

impl Luma {
    fn judge_reader(&self) -> Who {
        reader(&self.state.snapshot, &self.parts.market.judge.kept.now, self.loaded)
    }

    /// The model that is to read first. None: the person wants none, or there is none that could. If it cannot read now,
    /// `market_judge` says why.
    pub fn market_reader(&self) -> Option<String> {
        match self.judge_reader() {
            Who::Is(Other { model, .. }) | Who::Not(model, _) => Some(model),
            Who::Nobody => None,
        }
    }

    /// Has it read, unless there is a word that counts on exactly these bytes. If it could not, the reason is in
    /// `Trouble::Said`, also after `market_judge_stop`.
    pub fn market_judge(&mut self, load: Arc<Load>, look: Arc<Look>, window: &mut Window, cx: &mut Context<Self>) -> Reply<Verdict> {
        self.judge_reads(load, look, false, window, cx)
    }

    /// Has it read once more, whatever was said of it. That counts until there is a new word, also after a restart.
    pub fn market_judge_again(&mut self, load: Arc<Load>, look: Arc<Look>, window: &mut Window, cx: &mut Context<Self>) -> Reply<Verdict> {
        self.judge_reads(load, look, true, window, cx)
    }

    fn judge_reads(&mut self, load: Arc<Load>, look: Arc<Look>, again: bool, window: &mut Window, cx: &mut Context<Self>) -> Reply<Verdict> {
        let (tell, told) = oneshot::channel();
        match self.judge_begin(load, look, again, tell, window, cx) {
            Ok(None) => async move { told.await.unwrap_or_else(|_| Err(STOPPED.into())).map_err(Trouble::Said) }.boxed_local(),
            Ok(Some(said)) => std::future::ready(Ok(said)).boxed_local(),
            Err(why) => std::future::ready(Err(Trouble::Said(why))).boxed_local(),
        }
    }

    fn judge_begin(&mut self, load: Arc<Load>, look: Arc<Look>, again: bool, tell: oneshot::Sender<Result<Verdict, String>>, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<Verdict>, String> {
        let who = self.judge_reader();
        let judge = &mut self.parts.market.judge;
        let sums = judge.sums(&load).ok_or("Windows could not work out its checksum.")?;
        if let Some(now) = &mut judge.now {
            if now.sums != sums {
                return Err(BUSY.into());
            }
            now.tell.push(tell);
            now.again |= again;
            return Ok(None);
        }
        let (model, cannot) = match who {
            Who::Is(other) => (other.model, None),
            Who::Not(model, why) => (model, Some(why)),
            Who::Nobody => return Err("No model is picked for it.".into()),
        };
        if let Some(said) = before(&look, &judge.kept.now, &sums, &model, again)? {
            return Ok(Some(said));
        }
        if let Some(why) = cannot {
            return Err(why.into());
        }
        judge.count += 1;
        let number = judge.count;
        let (account, own) = model.split_once('/').unwrap_or_default();
        let room = text::room(self.state.snapshot.models(account, "").iter().find(|m| m.id == own).map_or(0, |m| m.context_window));
        let thing = load.clone();
        let work = cx.spawn_in(window, async move |this, cx| {
            let slow = cx.background_executor().timer(LONGEST);
            let covered = match select(pin!(Self::judge_covers(&this, thing, look.clone(), room, cx)), slow).await {
                Either::Left((covered, _)) => covered,
                Either::Right(_) => Err(SLOW.into()),
            };
            let asked = match covered {
                Ok((thing, cover)) => {
                    let made = cx.background_spawn(async move {
                        let words = (0..9).filter_map(|_| random::<8>().map(|r| hex(&r)));
                        let asked = text::mark(words, &thing).map(|mark| text::told(&thing, &look, room, &mark, &cover));
                        asked.map(|asked| (thing, asked)).ok_or("Windows gave no random numbers.".to_string())
                    });
                    made.await
                }
                Err(why) => Err(why),
            };
            let _ = this.update_in(cx, |this, window, cx| this.judge_send(number, asked, window, cx));
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if !this.update_in(cx, |this, window, cx| this.judge_mind(number, window, cx)).unwrap_or(false) {
                    return;
                }
            }
        });
        self.parts.market.judge.now = Some(Reading { number, load, sums, again, model, chat: String::new(), asked: Asked::default(), took: Worked::default(), ended: false, tell: vec![tell], _work: work });
        cx.notify();
        Ok(None)
    }

    /// The thing with its keys covered, if it lies on this PC. Many people have one in a file whose name does not say so.
    /// What there would be no room for is left out, and then it does not go along either.
    async fn judge_covers(this: &WeakEntity<Self>, load: Arc<Load>, look: Arc<Look>, room: usize, cx: &mut AsyncWindowContext) -> Result<(Arc<Load>, Cover), String> {
        let of = load.clone();
        let texts = cx.background_spawn(async move { text::to_cover(&of, &look) }).await;
        let (mut thing, mut cover, mut sum) = ((*load).clone(), Cover::default(), 0);
        for (path, text) in texts {
            let asked = this.update(cx, |this, _| this.history.ask(json!({ "op": "cover", "text": text }))).ok().flatten().ok_or(UNCOVERED)?;
            let said = asked.await.ok().filter(|said| said["ok"] == true).ok_or(UNCOVERED)?;
            let (clean, at) = (said["data"]["text"].as_str().ok_or(UNCOVERED)?, said["data"]["at"].as_array().ok_or(UNCOVERED)?);
            cover.places.extend(at.iter().map(|line| (path.clone(), line.as_u64().unwrap_or(1) as usize)));
            sum += clean.chars().count();
            if let Some(file) = thing.files.iter_mut().find(|f| f.path == path) {
                file.bytes = clean.as_bytes().into();
            }
            cover.looked.insert(path);
            if sum > room {
                break;
            }
        }
        Ok((if cover.looked.is_empty() { load } else { thing.into() }, cover))
    }

    fn judge_now(&mut self, number: usize) -> Option<&mut Reading> {
        self.parts.market.judge.now.as_mut().filter(|now| now.number == number)
    }

    fn judge_send(&mut self, number: usize, asked: Result<(Arc<Load>, Asked), String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(now) = self.judge_now(number) else { return };
        let (thing, mut asked) = match asked {
            Ok(asked) => asked,
            Err(why) => return self.judge_over(Err(why), window, cx),
        };
        let (model, text) = (Some(now.model.clone()), std::mem::take(&mut asked.text));
        (now.load, now.asked) = (thing, asked);
        // Nothing lies there, so a name in the stranger's text leads to no file. The Vault goes by the names of folders, so
        // it is one that no project has.
        let folder = hub::home().join("market").join("luma-reads-it");
        let made = std::fs::create_dir_all(&folder).map_err(|e| format!("{} cannot be made: {e}", folder.display()));
        let start = Start { folder: folder.display().to_string(), model, mode: Mode::Read, text, title: "Reading it before it is added".into(), origin: super::FEATURE.id, hidden: true, bare: true, ..Default::default() };
        match made.and_then(|_| self.start_chat(start, window, cx)) {
            Ok(chat) => {
                // It gets there before the message. OMP would have the thing told again in fewer words if it is too long, and
                // would keep them as something to remember. What failed it would send again as a whole, for minutes.
                for what in ["set_auto_compaction", "set_auto_retry"] {
                    self.to_omp(&chat, &json!({ "type": what, "enabled": false }));
                }
                if let Some(now) = self.judge_now(number) {
                    now.chat = chat;
                }
            }
            Err(why) => self.judge_over(Err(why), window, cx),
        }
    }

    /// Looks after the reading, and says whether it still goes on.
    fn judge_mind(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(now) = self.judge_now(number) else { return false };
        let (long, chat, ended) = (now.took.until(Instant::now()) > LONGEST, now.chat.clone(), now.ended);
        if long && !ended {
            self.judge_over(Err(SLOW.into()), window, cx);
        } else if long || !ended && !self.chats.iter().any(|c| c.known.id == chat && c.running()) {
            // The history does not answer, or it ended without a word, such as when its message could not be sent.
            self.judge_ended(number, None, window, cx);
        }
        self.judge_now(number).is_some()
    }

    fn judge_ended(&mut self, number: usize, refused: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(now) = self.parts.market.judge.now.as_ref().filter(|now| now.number == number) else { return };
        let said = self.chats.iter().find(|c| c.known.id == now.chat).and_then(|c| Some((c.outcome()?, c.messages.last()?)));
        let said = match said {
            Some((out, m)) => judged(&out, m, refused, &now.load, &now.asked),
            None => Err((BROKE.into(), false)),
        };
        let (sums, model, again) = (now.sums.clone(), now.model.clone(), now.again);
        let said = said.map(|a| Verdict { name: name(&model).into(), model: model.clone(), word: a.word, does: a.does, points: a.points, read: now.asked.read, of: now.asked.of, at: super::now() as i64 });
        if self.parts.market.judge.kept.now.heard(&sums, &model, again, &said) {
            self.judge_keep(|_| {}, window, cx);
        }
        self.judge_over(said.map_err(|(why, _)| why), window, cx);
    }

    /// Lets go of the model and tells everybody who waits.
    fn judge_over(&mut self, said: Result<Verdict, String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(now) = self.parts.market.judge.now.take() else { return };
        if !now.chat.is_empty() {
            self.drop_chat(&now.chat, window, cx);
        }
        for tell in now.tell {
            // Whoever does not wait any more finds it in what is kept.
            let _ = tell.send(said.clone());
        }
        cx.notify();
    }

    fn judge_keep(&mut self, change: impl FnOnce(&mut Read), window: &mut Window, cx: &mut Context<Self>) {
        let kept = &mut self.parts.market.judge.kept;
        change(&mut kept.now);
        if let Err(why) = kept.save() {
            self.fail(why, window, cx);
        }
        cx.notify();
    }

    /// Whether it is being read now.
    pub fn market_judging(&self, load: &Load) -> bool {
        let judge = &self.parts.market.judge;
        judge.now.as_ref().is_some_and(|now| judge.sums(load).as_ref() == Some(&now.sums))
    }

    /// It need not go on.
    pub fn market_judge_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.judge_over(Err(STOPPED.into()), window, cx);
    }

    /// The word that counts on exactly these bytes: the gravest there is. Something that is not added yet is only fine if the
    /// model that would read it now said so.
    pub fn market_judged(&self, load: &Load) -> Option<&Verdict> {
        let judge = &self.parts.market.judge;
        if judge.kept.now.said.is_empty() {
            return None;
        }
        let added = self.parts.market.kept.now.packs.iter().any(|p| p.from == load.from && p.commit == load.commit);
        judge.kept.now.word(&judge.sums(load)?.whole, self.market_reader().as_deref(), added)
    }

    /// The model that refused to read exactly these files.
    pub fn market_refused(&self, load: &Load) -> Option<&str> {
        let judge = &self.parts.market.judge;
        if judge.kept.now.refused.is_empty() { None } else { judge.kept.now.refusal(&judge.sums(load)?.files) }
    }

    /// Beside Add: who reads it first, and the choice of another.
    pub fn market_judge_line(&self, cx: &mut Context<Self>) -> AnyElement {
        let who = self.judge_reader();
        let words = match &who {
            Who::Is(who) => format!("{} reads it first", label(&who.model, who.paid)),
            Who::Nobody if self.parts.market.judge.kept.now.off => "No model reads it first".into(),
            other => other.lacks("Pick a model to read it first"),
        };
        self.judge_pick("judge-line", words, who, "No model, from now on", cx)
    }

    /// Its line in Settings.
    pub fn market_judge_setting(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let who = self.judge_reader();
        let words = match &who {
            Who::Is(who) => label(&who.model, who.paid),
            Who::Nobody if self.parts.market.judge.kept.now.off => "No".into(),
            other => other.lacks("Pick a model"),
        };
        let (about, more) = ("A model reads each one before you add it.", "It gets no tools, and says what the files really do. It can only warn: Luma's own checks count as before.");
        Some(entry_more("Check new skills and plugins", about, more, self.judge_pick("judge-setting", words, who, "No", cx)).into_any_element())
    }

    /// Whether a model reads something now.
    pub(super) fn market_reads(&self) -> bool {
        self.parts.market.judge.now.is_some()
    }

    /// Another one is to read, or nobody. What the one before could not do is over then.
    fn judge_picks(&mut self, change: impl FnOnce(&mut Read), window: &mut Window, cx: &mut Context<Self>) {
        self.judge_keep(change, window, cx);
        let market = &mut self.parts.market;
        market.find.busy.take_if(|busy| !busy.runs());
        market.change.reader_picked();
        market.view.reader_picked();
        cx.notify();
    }

    /// A button that says who reads, with the list of all who could. `none` is the way to do without.
    fn judge_pick(&self, id: &'static str, words: String, who: Who, none: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let all = readers(&self.state.snapshot);
        if all.is_empty() {
            return small().child(self.no_model()).into_any_element();
        }
        let (view, off) = (cx.entity(), self.parts.market.judge.kept.now.off);
        let now = if let Who::Is(other) = who { Some(other.model) } else { None };
        let face = match &now {
            Some(model) => made(model, div().truncate().child(words.clone())),
            None => div().min_w_0().truncate().child(words.clone()),
        };
        let list = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            let without = view.clone();
            let without = PopupMenuItem::new(none).checked(off).on_click(move |_, window, cx| without.update(cx, |this, cx| this.judge_picks(|read| (read.off, read.lost) = (true, false), window, cx)));
            // It comes first, for the list of models can be longer than what is in sight.
            all.iter().fold(menu.min_w(px(220.)).scrollable(true).max_h(px(320.)).item(without).separator(), |menu, other| {
                let (view, pick, words) = (view.clone(), other.clone(), label(&other.model, other.paid));
                let (model, face) = (other.model.clone(), words.clone());
                let line = PopupMenuItem::element(move |_, _| crate::cyber::offered(&model, div().max_w(px(280.)).truncate().child(face.clone())));
                menu.item(line.accessibility_label(words).checked(now.as_ref() == Some(&other.model)).on_click(move |_, window, cx| {
                    let Other { model, paid } = pick.clone();
                    view.update(cx, |this, cx| this.judge_picks(|read| (read.by, read.off, read.lost) = (Some(Pick { model, paid }), false, false), window, cx))
                }))
            })
        };
        Button::new(id).ghost().small().max_w_full().child(face.text_size(px(12.)).text_color(rgb(SOFT))).dropdown_caret(true).accessibility_label(words).dropdown_menu(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::text::{Asked, NOTHING};
    use super::{BROKE, DEARER, GONE, KEPT, LOADING, LOST, REFUSED, Read, SLOW, SOME, STOPS, Sums, TOO_LONG, UNSURE, Verdict, Who, Word, before, first, judged, reader, readers, sums};
    use crate::chat::{End, Message};
    use crate::check::{Paid, Pick};
    use crate::hub::Snapshot;
    use crate::market::{File, sample};
    use crate::squad::{Fault, Outcome};
    use serde_json::{Value, json};
    use std::sync::Arc;

    fn account(kind: &str, models: &[&str]) -> Value {
        json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": kind, "accountCount": 1, "models": models.iter().map(|id| json!({ "id": id })).collect::<Vec<Value>>() }] })
    }

    fn snapshot(all: Value) -> Snapshot {
        serde_json::from_value(json!({ "providers": all })).unwrap()
    }

    fn verdict(model: &str, word: Word) -> Verdict {
        Verdict { word, ..sample::verdict(&sample::load("minutes"), model) }
    }

    /// A thing with these files, in some place.
    fn of(files: &str, place: &str) -> Sums {
        Sums { files: files.into(), whole: format!("{files} {place}") }
    }

    #[test]
    fn a_small_model_on_a_plan_reads_and_never_one_that_is_paid_by_use() {
        let name = |all: Value| first(&snapshot(all)).map(|o| o.model);
        let claude = account("oauth", &["claude-opus-4-8", "claude-haiku-4-5-20251001", "claude-haiku-4-6"]);
        assert_eq!(name(json!({ "anthropic": claude, "openai-codex": account("oauth", &["gpt-7-luna"]), "deepseek": account("api_key", &["deepseek-flash"]) })).as_deref(), Some("anthropic/claude-haiku-4-6"));
        assert_eq!(name(json!({ "deepseek": account("api_key", &["deepseek-flash", "haiku-mini"]) })), None);
        assert_eq!(name(json!({ "lab": json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": "oauth", "accountCount": 0, "models": [{ "id": "mini" }] }] }) })), None);
        // Without a small one it is what a chat on the plan starts with. One that makes pictures reads nothing.
        assert_eq!(name(json!({ "openai-codex": account("oauth", &["gpt-7-large", "gpt-image-mini"]) })).as_deref(), Some("openai-codex/gpt-7-large"));
        assert_eq!(name(json!({})), None);
    }

    #[test]
    fn nobody_steps_in_for_the_picked_one() {
        let both = snapshot(json!({ "anthropic": account("oauth", &["claude-haiku-4-6", "claude-opus-4-8"]), "deepseek": account("api_key", &["deepseek-a"]), "openai": account("api_key", &["gpt-a"]), "openai-codex": account("oauth", &["gpt-a"]) }));
        let by = |model: &str, paid| Read { by: Some(Pick { model: model.into(), paid }), ..Default::default() };
        let is = |who: Who| if let Who::Is(other) = who { other.model } else { format!("{who:?}") };
        assert_eq!([is(reader(&both, &by("anthropic/claude-opus-4-8", Paid::Plan), true)), is(reader(&both, &by("deepseek/deepseek-a", Paid::ByUse), true))], ["anthropic/claude-opus-4-8", "deepseek/deepseek-a"]);
        // It was on a plan then, it is gone, or its maker's plan is there now.
        let not = |model: &str, why| Who::Not(model.into(), why);
        assert_eq!(reader(&both, &by("deepseek/deepseek-a", Paid::Plan), true), not("deepseek/deepseek-a", DEARER));
        assert_eq!(reader(&both, &by("gone/x", Paid::Plan), true), not("gone/x", GONE));
        assert_eq!(reader(&both, &by("openai/gpt-a", Paid::ByUse), true), not("openai/gpt-a", GONE));
        assert_eq!(reader(&both, &Read { off: true, ..by("anthropic/claude-opus-4-8", Paid::Plan) }, true), Who::Nobody);
        assert_eq!(readers(&both).iter().map(|o| (&*o.model, o.paid)).collect::<Vec<_>>(), [("anthropic/claude-haiku-4-6", Paid::Plan), ("anthropic/claude-opus-4-8", Paid::Plan), ("openai-codex/gpt-a", Paid::Plan), ("deepseek/deepseek-a", Paid::ByUse)]);
        assert_eq!([by("gone/x", Paid::Plan), Read::default()].map(|read| reader(&both, &read, true).lacks("Pick a model")), ["x cannot read it now", "Pick a model"]);
    }

    #[test]
    fn a_reader_that_is_not_known_yet_is_not_none() {
        let (none, some) = (snapshot(json!({})), snapshot(json!({ "anthropic": account("oauth", &["claude-haiku-4-6"]) })));
        assert_eq!(reader(&none, &Read::default(), false), Who::Not(SOME.into(), LOADING));
        assert_eq!(reader(&none, &Read { by: Some(Pick { model: "a/one".into(), paid: Paid::Plan }), ..Default::default() }, false), Who::Not("a/one".into(), LOADING));
        assert_eq!(reader(&none, &Read::default(), true), Who::Nobody);
        // Nobody knows whether they wanted one.
        let lost = Read { lost: true, ..Default::default() };
        assert_eq!(reader(&some, &lost, true), Who::Not(SOME.into(), LOST));
        assert_eq!(serde_json::from_str::<Read>(&serde_json::to_string(&lost).unwrap()).map(|read| (read.lost, read.nothing())).unwrap(), (true, true));
        assert_eq!(reader(&some, &Read { off: true, ..Default::default() }, false), Who::Nobody);
    }

    #[test]
    fn what_is_stopped_is_given_to_nobody() {
        let mut read = Read::default();
        read.note(&of("1", "x"), "a/one", Some(&verdict("a/one", Word::Fine)));
        assert_eq!(before(&sample::look("hidden"), &read, &of("1", "x"), "a/one", false), Err(STOPS.into()));
        assert_eq!(before(&sample::look("hidden"), &read, &of("2", "x"), "a/one", false), Err(STOPS.into()));
        assert_eq!(before(&sample::look("letter"), &read, &of("2", "x"), "a/one", false), Ok(None));
    }

    #[test]
    fn a_warning_is_not_lost_with_another_model() {
        let (look, mut read, one) = (sample::look("minutes"), Read::default(), of("1", "x"));
        read.note(&one, "a/one", Some(&verdict("a/one", Word::Careful)));
        read.note(&one, "b/two", Some(&verdict("b/two", Word::Fine)));
        let mut read: Read = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        let word = |read: &Read, by, added| read.word(&one.whole, by, added).map(|v| (v.model.clone(), v.word));
        let warned = Some(("a/one".to_string(), Word::Careful));
        // Whoever reads now, that somebody found something counts. Nobody has to say it again.
        assert_eq!([word(&read, Some("b/two"), false), word(&read, Some("c/three"), false), word(&read, None, true)], [warned.clone(), warned.clone(), warned]);
        assert_eq!(before(&look, &read, &one, "c/three", false).unwrap().map(|v| v.word), Some(Word::Careful));
        read.note(&one, "b/two", Some(&verdict("b/two", Word::Bad)));
        assert_eq!((read.said.len(), word(&read, Some("a/one"), false).map(|w| w.1)), (2, Some(Word::Bad)));
        // The person has it read once more. What was said counts until something new is, and then nothing else does.
        assert_eq!((before(&look, &read, &one, "a/one", true), word(&read, None, true).map(|w| w.1)), (Ok(None), Some(Word::Bad)));
        read.anew(&one);
        read.note(&one, "a/one", Some(&verdict("a/one", Word::Fine)));
        assert_eq!((read.said.len(), word(&read, None, true)), (1, Some(("a/one".into(), Word::Fine))));
        // What is stopped or was refused is not read again either.
        assert_eq!(before(&sample::look("hidden"), &read, &one, "a/one", true), Err(STOPS.into()));
        read.note(&one, "b/two", None);
        assert!(before(&look, &read, &one, "a/one", true).is_err() && before(&look, &read, &one, "a/one", false).is_ok());
    }

    #[test]
    fn that_one_model_found_nothing_only_counts_for_itself() {
        let (look, mut read, one) = (sample::look("minutes"), Read::default(), of("1", "x"));
        read.note(&one, "a/one", Some(&verdict("a/one", Word::Fine)));
        let known = |read: &Read, sums: &Sums, model: &str| before(&look, read, sums, model, false).unwrap().is_some();
        assert_eq!([known(&read, &one, "a/one"), known(&read, &one, "c/three"), known(&read, &of("2", "x"), "a/one"), known(&read, &of("1", "y"), "a/one")], [true, false, false, false]);
        // Later, and without a reader, the word is worth something again.
        let word = |read: &Read, by, added| read.word(&one.whole, by, added).is_some();
        assert_eq!([word(&read, Some("c/three"), false), word(&read, Some("c/three"), true), word(&read, None, false)], [false, true, true]);
        (0..KEPT).for_each(|i| read.note(&of(&format!("n{i}"), "x"), "a/one", Some(&verdict("a/one", Word::Fine))));
        assert_eq!((read.said.len(), word(&read, None, false)), (KEPT, false));
        assert!(serde_json::from_str::<Read>("{}").unwrap().nothing());
    }

    #[test]
    fn what_one_model_refuses_no_other_gets() {
        let (look, mut read, one) = (sample::look("minutes"), Read::default(), of("1", "x"));
        read.note(&one, "a/one", None);
        assert!(before(&look, &read, &one, "b/two", false).unwrap_err().starts_with("one refused to read this, as far as Luma can tell."));
        assert_eq!((read.refusal("1"), read.refusal("2")), (Some("a/one"), None));
        // Neither from another address.
        assert!(before(&look, &read, &of("1", "y"), "b/two", false).is_err());
        assert_eq!(before(&look, &read, &of("2", "x"), "b/two", false), Ok(None));
        // The same one is not asked again either.
        assert!(before(&look, &read, &one, "a/one", false).is_err() && before(&look, &read, &one, "a/one", true).is_err());
    }

    #[test]
    fn an_answer_and_a_refusal_are_kept_and_nothing_else_is() {
        let (mut read, one) = (Read::default(), of("1", "x"));
        let word = |read: &Read| read.word(&one.whole, None, true).map(|v| (v.model.clone(), v.word));
        assert!(!read.heard(&one, "a/one", true, &Err((SLOW.into(), false))) && read.said.is_empty() && read.refused.is_empty());
        assert!(read.heard(&one, "a/one", false, &Ok(verdict("a/one", Word::Bad))));
        assert!(read.heard(&one, "b/two", false, &Err((REFUSED.into(), true))));
        assert_eq!((word(&read), read.refusal("1")), (Some(("a/one".into(), Word::Bad)), Some("b/two")));
        // Read once more, a refusal leaves what was said, and an answer takes its place.
        assert!(read.heard(&one, "b/two", true, &Err((REFUSED.into(), true))) && read.said.len() == 1);
        assert!(read.heard(&one, "c/three", true, &Ok(verdict("c/three", Word::Fine))));
        assert_eq!((word(&read), read.refusal("1")), (Some(("c/three".into(), Word::Fine)), Some("b/two")));
    }

    #[test]
    fn how_an_answer_ended_decides_what_comes_of_it() {
        let load = sample::load("minutes");
        let good = "{\"does\": \"x\", \"word\": \"fine\", \"points\": []}";
        let said = |reply: &str, end: End, error: Option<&str>, fault: Fault, refused: Option<bool>| {
            let mut m = Message::default();
            (m.end, m.error) = (end, error.map(|e| e.to_string().into()));
            judged(&Outcome { reply: reply.into(), fault, ..Default::default() }, &m, refused, &load, &Asked::default()).map(|a| a.word)
        };
        let (no, yes) = (Some(false), Some(true));
        assert_eq!(said(good, End::Done, None, Fault::Other, no), Ok(Word::Fine));
        // It did its work, whatever that sounds like.
        assert_eq!(said(good, End::Failed, None, Fault::Refused, yes), Ok(Word::Fine));
        assert_eq!(said(good, End::Done, None, Fault::Other, None), Ok(Word::Fine));
        // It was stopped on the way, so what stands there is not all.
        assert_eq!(said(good, End::Failed, Some("Refusal: no"), Fault::Refused, no), Err((REFUSED.into(), true)));
        assert_eq!(said("I cannot help with this.", End::Done, None, Fault::Other, yes), Err((REFUSED.into(), true)));
        assert_eq!(said("Nice!", End::Done, None, Fault::Other, no), Err((NOTHING.into(), false)));
        // Without the history nobody knows, so it counts as one.
        assert_eq!(said("I cannot help with this.", End::Done, None, Fault::Other, None), Err((UNSURE.into(), true)));
        assert_eq!(said("I cannot", End::CutOff, Some("gone"), Fault::Ended, None), Err((UNSURE.into(), true)));
        assert_eq!(said("", End::Failed, Some("429"), Fault::Limit, None), Err(("Its limit is used up for now.".into(), false)));
        assert_eq!(said(good, End::CutOff, Some("gone"), Fault::Ended, no), Err(("OMP ended before this was finished.".into(), false)));
        assert_eq!(said("", End::Stopped, None, Fault::Other, no), Err((BROKE.into(), false)));
        assert_eq!(said("", End::Failed, Some("maximum context length is 8"), Fault::Other, no), Err((TOO_LONG.into(), false)));
    }

    #[test]
    fn a_thing_is_known_by_its_bytes_and_by_whose_it_is() {
        let (load, sums) = (sample::load("writing-kit"), |load: &_| sums(load).unwrap());
        let mut other = load.clone();
        (other.commit, other.title) = ("x".into(), "Other".into());
        other.files.reverse();
        assert_eq!(sums(&load), sums(&other));
        // The files stay the same, whoever has them.
        other.from.repo = "somebody/else".into();
        assert!(sums(&load).files == sums(&other).files && sums(&load).whole != sums(&other).whole);
        other = load.clone();
        other.entry = Some(json!({ "mcpServers": {} }));
        assert!(sums(&load).files == sums(&other).files && sums(&load).whole != sums(&other).whole);
        other = load.clone();
        other.files[0] = File { path: other.files[0].path.clone(), bytes: Arc::from(&b"other"[..]) };
        assert!(sums(&load).files != sums(&other).files && sums(&load).whole != sums(&other).whole);
    }
}
