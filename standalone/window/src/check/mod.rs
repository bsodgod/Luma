//! A second look: a model of another maker checks an answer and says what holds, what is wrong and what nothing shows.
//! `told.rs` has the words for it and reads what it writes, `view.rs` shows it, and `check.mjs` keeps it in the history.

mod told;
mod view;

pub use told::{Line, as_data, cut, list, read_lines};
pub use view::{NOBODY, keyed_link, label, name};

use crate::{Page, Luma, apikeys};
use crate::chat::start::Start;
use crate::chat::{Chat, End, Message};
use crate::features::{BARE, Event, Feature};
use crate::hub::{Snapshot, by_use, same_maker};
use crate::keep::Kept;
use crate::look::{Maker, whose};
use crate::omp::Mode;
use crate::refusals::Refused;
use crate::saved::Saved;
use crate::undo::{self, Change};
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use told::Given;
use view::Dialog;

pub const FEATURE: Feature = Feature {
    id: "check",
    start: Some(Luma::clear_checkers),
    beat: Some(Luma::mind_checks),
    news: Some(|this, event, window, cx| this.check_news(event, window, cx)),
    under_answer: Some(|this, at, cx| this.check_row(at, cx)),
    answer_menu: Some(|this, at, rows| this.check_rows(at, rows)),
    chat_menu: Some(|this, chat, rows| this.check_chat_rows(chat, rows)),
    dialog: Some((Luma::check_dialog, |this| this.parts.check.dialog = None)),
    closes: Some(Luma::forget_checks),
    ..BARE
};

/// A checker that takes longer than this is stopped.
pub const LONGEST: Duration = Duration::from_secs(15 * 60);
/// So much counts between two looks at something at work, which are two seconds apart.
const BEAT: Duration = Duration::from_secs(10);
/// Percent of a plan's limit from which on nothing is checked by itself.
pub const FULL: f32 = 80.;
/// Answers that are checked by themselves in a day.
const A_DAY: u32 = 30;
/// Letters of an answer the history knows it by.
const START: usize = 1000;

/// What the person chose, kept in `check.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Wishes {
    /// The checker used last, as "provider/model".
    by: String,
    /// The providers that may get answers of others to look at.
    told: BTreeSet<String>,
    /// The chats whose answers are checked by themselves, each with who does it.
    alone: BTreeMap<String, Pick>,
    /// How many of them there were on the latest day, by days since 1970.
    day: (u64, u32),
}

/// A model the person picked, and how its account was paid when they did.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub model: String,
    pub paid: Paid,
}

/// How an account is paid, in the order in which they are taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Paid {
    #[default]
    Plan,
    /// It comes from the environment or a file, and nothing says how it is paid.
    Unknown,
    ByUse,
}

/// What the history says about an answer on screen.
#[derive(Clone, Deserialize)]
struct Seen {
    turn: u64,
    /// It, or its question, was refused, so nobody else gets it.
    closed: bool,
    check: Option<Found>,
}

#[derive(Clone, Deserialize)]
struct Found {
    /// The hidden chat the checker worked in.
    chat: String,
    model: String,
    state: State,
    /// The answer was too long to be checked as a whole.
    long: bool,
    lines: Vec<Line>,
    /// What it wrote, if no lines could be read from it.
    text: String,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Sorted,
    Text,
    Refused,
}

/// An answer to be checked.
struct Job {
    chat: String,
    folder: String,
    turn: u64,
    model: String,
    changed: Vec<Change>,
    /// Nobody asked for it just now.
    alone: bool,
}

/// How long something has worked. While the PC sleeps nothing works, so that time does not count.
pub struct Worked {
    all: Duration,
    seen: Instant,
}

impl Default for Worked {
    fn default() -> Self {
        Self { all: Duration::ZERO, seen: Instant::now() }
    }
}

impl Worked {
    /// Every beat has to ask, or what lies between two of them is lost.
    pub fn until(&mut self, now: Instant) -> Duration {
        self.all += now.duration_since(self.seen).min(BEAT);
        self.seen = now;
        self.all
    }
}

/// The check at work.
struct Run {
    job: Job,
    number: usize,
    /// The checker's chat, once it started.
    chat: String,
    took: Worked,
    /// It did not get all of the answer.
    long: bool,
    /// Its answer could not be read, and it was asked once more.
    again: bool,
    /// It asked something, which nobody answers.
    asked: bool,
    /// It ended, and the history looks at how.
    ended: bool,
}

pub struct Check {
    kept: Kept<Wishes>,
    /// The chat on screen, with the letters each answer had when the history was asked about it.
    seen: (String, Vec<Option<(usize, Seen)>>),
    /// Which of its answers stood as refusals then.
    refused: Vec<bool>,
    now: Option<Run>,
    next: Vec<Job>,
    count: usize,
    /// Answers in chats that are checked by themselves, until it is known what they changed: chat, place, turn.
    due: Vec<(String, usize, u64)>,
    /// Why there is no check of an answer.
    why: HashMap<u64, SharedString>,
    /// Checks the person unfolded or folded.
    folds: HashMap<String, bool>,
    dialog: Option<Dialog>,
}

impl Check {
    pub fn new() -> Self {
        Self { kept: Kept::load("check"), seen: Default::default(), refused: vec![], now: None, next: vec![], count: 0, due: vec![], why: HashMap::new(), folds: HashMap::new(), dialog: None }
    }

    /// What the history said about an answer, if that is still the one on screen.
    fn seen(&self, chat: &str, at: usize, m: &Message) -> Option<&Seen> {
        let (of, all) = &self.seen;
        all.get(at)?.as_ref().filter(|(long, _)| of == chat && *long == m.reply.len()).map(|(_, seen)| seen)
    }

    /// It is being checked, or waits for that.
    fn busy(&self, turn: u64) -> bool {
        self.next.iter().chain(self.now.iter().map(|run| &run.job)).any(|job| job.turn == turn)
    }
}

/// A model that can check an answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    /// As "provider/model".
    pub model: String,
    pub paid: Paid,
}

pub fn provider(model: &str) -> Option<&str> {
    model.split_once('/').map(|m| m.0)
}

pub fn paid(s: &Snapshot, provider: &str) -> Paid {
    let costs = s.may_cost(provider);
    match s.signed_in(provider) {
        Some(f) if costs && (f.credential_type == "api_key" || by_use(provider) || apikeys::costs(&s.keys, provider).is_some()) => Paid::ByUse,
        Some(f) if !costs && f.account_count > 0 => Paid::Plan,
        _ => Paid::Unknown,
    }
}

/// Whether two models come from two makers, as far as their names tell.
fn differ(a: &str, b: &str) -> bool {
    let (one, two) = (whose(a), whose(b));
    let strangers = matches!((&one, &two), (Maker::Stranger(_), Maker::Stranger(_)));
    one != two && !(strangers && provider(a).zip(provider(b)).is_some_and(|(a, b)| same_maker(a, b)))
}

/// The models of other makers than the one of `model`: what a chat with each account starts with, plans first.
pub fn other_maker(s: &Snapshot, model: &str) -> Vec<Other> {
    let accounts = s.accounts_by_use().into_iter().filter(|a| !s.beside_plan(&a.provider));
    let mut all: Vec<_> = accounts.map(|a| Other { paid: paid(s, &a.provider), model: format!("{}/{}", a.provider, a.first_model) }).filter(|o| differ(&o.model, model)).collect();
    let choices = s.choices();
    all.retain(|o| choices.contains(&o.model));
    all.sort_by_key(|o| o.paid);
    all
}

/// A model that was picked, if it is still there and of another maker than `made`. One that is paid by use is not, once
/// its maker's plan is there.
pub fn usable(s: &Snapshot, picked: &str, made: &str) -> Option<Other> {
    let account = provider(picked)?;
    let fits = differ(picked, made) && !s.beside_plan(account) && s.choices().iter().any(|c| c == picked);
    fits.then(|| Other { model: picked.into(), paid: paid(s, account) })
}

/// Who checks an answer of `made` by itself: the one picked for its chat, unless that costs more now than it did then, or
/// else one on a plan. Only those the person agreed to.
fn alone(s: &Snapshot, picked: &Pick, made: &str, told: &BTreeSet<String>) -> Option<Other> {
    let agreed = |o: &Other| provider(&o.model).is_some_and(|p| told.contains(p));
    let plan = || other_maker(s, made).into_iter().find(|o| o.paid == Paid::Plan && agreed(o));
    usable(s, &picked.model, made).filter(|o| o.paid <= picked.paid && agreed(o)).or_else(plan)
}

/// How much of the fullest limit that counts for a model is used, in percent. Not knowing counts as nothing.
fn used(s: &Snapshot, model: &str) -> f32 {
    s.left_for(model).map_or(0., |left| (100 - left.pct) as f32)
}

/// Why nothing is checked by itself now, if so. `used` is how much of the fullest limit of the account is, in percent,
/// and `done` how many answers were checked by themselves today.
fn held_back(who: Option<&Other>, used: f32, done: u32) -> Option<String> {
    match who {
        None => Some("Not checked by itself: the model you picked cannot do it now, and you agreed to no plan of another maker.".into()),
        Some(o) if used > FULL => Some(format!("Not checked by itself: {used:.0} % of the limit for {} is used.", view::name(&o.model))),
        Some(_) if done >= A_DAY => Some(format!("Not checked by itself: that is done {A_DAY} times a day at most.")),
        Some(_) => None,
    }
}

/// Who made an answer. Read again from OMP, it only has the model's own name.
pub fn by(chat: &Chat, m: &Message) -> String {
    let own = provider(&chat.known.model).map(|p| format!("{p}/{}", m.model));
    own.filter(|own| *own == chat.known.model).unwrap_or_else(|| m.model.to_string())
}

/// The changes of some files, the way `diff` writes them.
fn patches(shelf: &undo::Shelf, files: &[Change]) -> String {
    let (mut all, mut letters) = (String::new(), 0);
    for (i, file) in files.iter().enumerate() {
        // The whole of it is cut again later, and the person is told of that.
        if letters > told::MOST {
            return format!("{all}\n[… and {} more files …]", files.len() - i);
        }
        let lines = shelf.patch(file).ok().filter(|text| !text.is_empty());
        let lines = lines.unwrap_or_else(|| format!("{}: {}", file.path, if file.new.is_empty() { "deleted" } else { "changed, but it has no lines to show" }));
        letters += lines.chars().count();
        all += &lines;
        all += "\n";
    }
    all
}

/// Notes an answer that is to be checked by itself. One that stood in its place before is gone: the person went back.
fn expect(due: &mut Vec<(String, usize, u64)>, chat: &str, at: usize, turn: u64) {
    due.retain(|(of, place, _)| of != chat || *place != at);
    due.push((chat.into(), at, turn));
}

fn refusals(chat: &Chat) -> impl Iterator<Item = bool> {
    chat.messages.iter().map(|m| m.refused.as_ref().is_some_and(Refused::stands))
}

/// Chats that are gone have no checks of their own any more.
fn forget_gone(alone: &mut BTreeMap<String, Pick>, saved: &Saved) {
    alone.retain(|id, _| !saved.whole() || saved.chats.iter().any(|c| c.id == *id));
}

fn today() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() / 86_400)
}

impl Luma {
    /// Checks do not go on after a restart, so what their checkers left in the list goes.
    fn clear_checkers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_helpers(FEATURE.id, window, cx);
        forget_gone(&mut self.parts.check.kept.now.alone, &self.saved);
    }

    /// Luma ends, so the check at work does not make room for the next one.
    fn forget_checks(&mut self, _: &mut Window, _: &mut Context<Self>) {
        let c = &mut self.parts.check;
        (c.now, c.next, c.due) = (None, vec![], vec![]);
    }

    fn check_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        let checker = |this: &Self, chat: &str| this.parts.check.now.as_ref().is_some_and(|run| run.chat == chat);
        match event {
            Event::Ended { chat, turn, .. } if checker(self, chat) => self.checker_ended(*turn, window, cx),
            // Nobody would see its question, and it was told to ask none.
            Event::Asks { chat } if checker(self, chat) => {
                let asks: Vec<_> = self.questions().filter(|(known, _)| known.id == *chat).map(|(_, ask)| ask.clone()).collect();
                asks.iter().for_each(|ask| self.answer(ask, None, cx));
                self.parts.check.now.iter_mut().for_each(|run| run.asked = true);
            }
            Event::Ended { chat, turn, status } => {
                self.look_at_answers(chat, window, cx);
                let at = self.chats.iter().find(|c| c.known.id == *chat && c.known.own()).map(|c| c.messages.len());
                if let Some(at) = at.filter(|at| *at > 0 && *turn > 0 && *status == "done" && self.checks_alone(chat)) {
                    expect(&mut self.parts.check.due, chat, at - 1, *turn);
                }
            }
            Event::Shown { chat } | Event::Refused { chat, .. } => self.look_at_answers(chat, window, cx),
            _ => {}
        }
    }

    /// Asks the history about the answers on screen. It answers in turn, so after an answer it also knows whether that
    /// was a refusal.
    fn look_at_answers(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat().filter(|c| c.known.id == id && c.known.own()) else { return };
        let said: Vec<_> = chat.messages.iter().map(|m| json!({ "prompt": if m.prompt.is_empty() { "[picture]" } else { &m.prompt }, "reply": m.reply.trim().chars().take(START).collect::<String>() })).collect();
        let long: Vec<_> = chat.messages.iter().map(|m| m.reply.len()).collect();
        let (id, refused) = (id.to_string(), refusals(chat).collect());
        self.parts.check.refused = refused;
        self.ask_checks(json!({ "op": "check_here", "chat": id, "said": said }), window, cx, move |this, said, _, cx| {
            let all: Vec<Option<Seen>> = serde_json::from_value(said).unwrap_or_default();
            this.parts.check.seen = (id, long.into_iter().zip(all).map(|(long, seen)| Some((long, seen?))).collect());
            this.checks_changed(cx);
        });
    }

    /// Asks the history's file something about checks. Without an answer it is null.
    pub fn ask_checks(&self, ask: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Value, &mut Window, &mut Context<Self>) + 'static) {
        let answer = self.history.ask(ask);
        cx.spawn_in(window, async move |this, cx| {
            let said = match answer {
                Some(answer) => answer.await.map(|mut a| a["data"].take()).unwrap_or_default(),
                None => Value::Null,
            };
            let _ = this.update_in(cx, |this, window, cx| then(this, said, window, cx));
        })
        .detach();
    }

    /// Another feature's checker refused an answer, so no other model gets that.
    pub fn note_refused(&self, chat: &str, turn: u64, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_checks(json!({ "op": "check_keep", "chat": chat, "turn": turn, "model": model, "state": "refused" }), window, cx, move |this, found, _, cx| {
            if let Some(seen) = this.parts.check.seen.1.iter_mut().flatten().map(|(_, seen)| seen).find(|seen| seen.turn == turn) {
                (seen.check, seen.closed) = (serde_json::from_value(found).ok(), true);
            }
            this.checks_changed(cx);
        });
    }

    /// Something else stands under an answer now, so that may need more room.
    fn checks_changed(&mut self, cx: &mut Context<Self>) {
        let count = self.chat().map_or(0, |c| c.messages.len());
        if count > 0 {
            self.scroller.update(cx, |s, cx| s.remeasure_items(0..count, cx));
        }
        cx.notify();
    }

    fn keep_wishes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.check.kept.save() {
            self.fail(why, window, cx);
        }
    }

    /// An answer in the chat on screen that somebody else may look at.
    fn checkable(&self, at: usize) -> Option<(&Chat, &Message, &Seen)> {
        let chat = self.chat().filter(|c| c.known.own())?;
        let m = chat.messages.get(at).filter(|m| m.end == End::Done && !m.reply.trim().is_empty() && m.changed().is_some())?;
        let seen = self.parts.check.seen(&chat.known.id, at, m)?;
        (!seen.closed && !m.refused.as_ref().is_some_and(Refused::stands)).then_some((chat, m, seen))
    }

    /// The number of an answer on screen and who made it, if others may be asked the same.
    pub fn may_share(&self, at: usize) -> Option<(u64, String)> {
        self.checkable(at).map(|(chat, m, seen)| (seen.turn, by(chat, m)))
    }

    /// Has a model check an answer on screen, once the person agreed that its maker gets it.
    fn check_answer(&mut self, turn: u64, model: String, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.parts.check.seen.1.iter().position(|seen| seen.as_ref().is_some_and(|(_, seen)| seen.turn == turn));
        let Some((chat, m, _)) = place.and_then(|at| self.checkable(at)) else { return self.fail(view::CLOSED.into(), window, cx) };
        if usable(&self.state.snapshot, &model, &by(chat, m)).is_none() {
            return self.fail(format!("{} cannot check this now. Pick another model.", view::name(&model)), window, cx);
        }
        let job = Job { chat: chat.known.id.clone(), folder: chat.known.place().into(), turn, changed: m.changed().unwrap_or_default().to_vec(), model: model.clone(), alone: false };
        if !self.may_check(&model) {
            self.parts.check.dialog = Some(Dialog::Agree { model, then: view::Then::Check(turn) });
            return cx.notify();
        }
        if self.parts.check.kept.now.by != model {
            self.parts.check.kept.now.by = model;
            self.keep_wishes(window, cx);
        }
        // What was clicked goes away, so the person can go on writing.
        self.input.update(cx, |input, cx| input.focus(window, cx));
        self.add_check(job, window, cx);
    }

    fn add_check(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.parts.check;
        if c.busy(job.turn) {
            return;
        }
        c.why.remove(&job.turn);
        c.next.push(job);
        self.next_check(window, cx);
        self.checks_changed(cx);
    }

    /// Starts what waits, one at a time.
    fn next_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.parts.check;
        if c.now.is_some() || c.next.is_empty() {
            return;
        }
        let job = c.next.remove(0);
        c.count += 1;
        let (number, files, turn) = (c.count, job.changed.clone(), job.turn);
        let changed = (!files.is_empty()).then(|| cx.background_spawn(undo::with(&job.folder, move |shelf| Ok(patches(shelf, &files)))));
        c.now = Some(Run { job, number, chat: String::new(), took: Worked::default(), long: false, again: false, asked: false, ended: false });
        cx.spawn_in(window, async move |this, cx| {
            let changed = match changed {
                Some(changed) => changed.await.unwrap_or_default(),
                None => String::new(),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.ask_checks(json!({ "op": "check_give", "turn": turn, "changed": changed }), window, cx, move |this, given, window, cx| this.start_checker(number, serde_json::from_value(given).ok(), window, cx));
            });
        })
        .detach();
    }

    fn start_checker(&mut self, number: usize, given: Option<Given>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.parts.check.now.as_ref().filter(|run| run.number == number) else { return };
        let Some(given) = given else { return self.end_check(Some(view::CLOSED.into()), window, cx) };
        let (text, long) = told::task(&given);
        let start = Start { folder: run.job.folder.clone(), model: Some(run.job.model.clone()), mode: Mode::Read, text, title: "Check".into(), origin: FEATURE.id, hidden: true, bare: true, ..Default::default() };
        let (turn, model) = (run.job.turn, run.job.model.clone());
        match self.start_chat(start, window, cx) {
            Ok(chat) => {
                self.ask_checks(json!({ "op": "check_keep", "chat": chat, "turn": turn, "model": model, "state": "running", "long": long }), window, cx, |_, _, _, _| {});
                if let Some(run) = &mut self.parts.check.now {
                    (run.chat, run.long) = (chat, long);
                }
                cx.notify();
            }
            Err(why) => self.end_check(Some(why), window, cx),
        }
    }

    /// What a checker wrote is only used once it is known whether it refused.
    fn checker_ended(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = &mut self.parts.check.now else { return };
        run.ended = true;
        let number = run.number;
        self.ask_checks(json!({ "op": "check_over", "turn": turn }), window, cx, move |this, over, window, cx| this.judge_check(number, over["refused"].as_bool(), window, cx));
    }

    fn judge_check(&mut self, number: usize, refused: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.parts.check.now.as_mut().filter(|run| run.number == number) else { return };
        let Some(m) = self.chats.iter().find(|c| c.known.id == run.chat).and_then(|c| c.messages.last()) else { return self.end_check(Some(view::BROKE.into()), window, cx) };
        let lines = read_lines(&m.reply).filter(|_| m.end == End::Done);
        let (state, lines) = match (lines, refused) {
            (Some(lines), Some(false)) => ("sorted", lines),
            // It did its work, so what sounded like a refusal is a part of that.
            (Some(lines), Some(true)) if !lines.is_empty() => ("sorted", lines),
            (_, Some(true)) => ("refused", vec![]),
            (None, Some(false)) if m.end == End::Done && !run.again => {
                (run.again, run.ended) = (true, false);
                let chat = run.chat.clone();
                return match self.send_to(&chat, told::AGAIN.into(), window, cx) {
                    Ok(()) => {}
                    Err(why) => self.end_check(Some(why), window, cx),
                };
            }
            (None, Some(false)) if m.end == End::Done => ("text", vec![]),
            _ => {
                let failed = m.failure().map(|why| format!("{} could not check this. {why}", view::name(&run.job.model)));
                let why = failed.unwrap_or_else(|| if run.asked { view::ASKED } else { view::BROKE }.into());
                return self.end_check(Some(why), window, cx);
            }
        };
        let (chat, turn, model, long) = (run.chat.clone(), run.job.turn, run.job.model.clone(), run.long);
        self.ask_checks(json!({ "op": "check_keep", "chat": chat, "turn": turn, "model": model, "state": state, "long": long, "lines": lines }), window, cx, move |this, found, window, cx| {
            // It may have been stopped just now.
            if this.parts.check.now.as_ref().is_none_or(|run| run.number != number) {
                return;
            }
            let seen = this.parts.check.seen.1.iter_mut().flatten().map(|(_, seen)| seen).find(|seen| seen.turn == turn);
            if let Some(seen) = seen {
                seen.check = serde_json::from_value(found).ok();
                seen.closed |= seen.check.as_ref().is_some_and(|c| c.state == State::Refused);
            }
            this.end_check(None, window, cx);
        });
    }

    /// Lets go of the checker and turns to what waits. `why` is said if nothing came of it.
    fn end_check(&mut self, why: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.parts.check.now.take() else { return };
        if let Some(why) = why {
            self.parts.check.why.insert(run.job.turn, why.into());
        }
        if !run.chat.is_empty() {
            self.drop_chat(&run.chat, window, cx);
        }
        self.next_check(window, cx);
        self.checks_changed(cx);
    }

    /// The person does not want to wait for it.
    fn stop_check(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.check.next.retain(|job| job.turn != turn);
        if self.parts.check.now.as_ref().is_some_and(|run| run.job.turn == turn) {
            self.end_check(None, window, cx);
        }
        self.checks_changed(cx);
    }

    /// Looks after the check at work, and after the answers that are to be checked by themselves.
    fn mind_checks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The person may have said that an answer is no refusal, or that it is one.
        if let Some(chat) = self.chat().filter(|c| c.known.own() && !refusals(c).eq(self.parts.check.refused.iter().copied())) {
            let id = chat.known.id.clone();
            self.look_at_answers(&id, window, cx);
        }
        if let Some(run) = &mut self.parts.check.now {
            let working = self.chats.iter().any(|c| c.known.id == run.chat && c.running());
            if run.took.until(Instant::now()) > LONGEST {
                self.end_check(Some("The check took too long and was stopped.".into()), window, cx);
            } else if !run.chat.is_empty() && !working && !run.ended {
                // It ended without a word, such as when its message could not be sent.
                run.ended = true;
                let number = run.number;
                self.judge_check(number, None, window, cx);
            }
        }
        for (chat, at, turn) in std::mem::take(&mut self.parts.check.due) {
            let m = self.chats.iter().find(|c| c.known.id == chat).and_then(|c| Some((c, c.messages.get(at).filter(|m| m.end == End::Done)?)));
            match m.map(|(c, m)| (c, m, m.changed())) {
                Some((_, _, None)) => self.parts.check.due.push((chat, at, turn)),
                Some((c, m, Some(changed))) if !changed.is_empty() => {
                    let (made, changed, folder) = (by(c, m), changed.to_vec(), c.known.place().to_string());
                    self.check_alone(Job { chat, folder, turn, model: made, changed, alone: true }, window, cx);
                }
                _ => {}
            }
        }
    }

    /// Checks an answer that nobody asked about, unless that would use too much. `job.model` is who made the answer.
    fn check_alone(&mut self, mut job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picked) = self.parts.check.kept.now.alone.get(&job.chat).cloned() else { return };
        match self.who_checks(&picked, &job.model, window, cx) {
            Ok(who) => {
                job.model = who.model;
                self.add_check(job, window, cx);
            }
            Err(why) => {
                self.parts.check.why.insert(job.turn, why.into());
                self.checks_changed(cx);
            }
        }
    }

    /// Who checks what `made` did now though nobody asks for it just now, or why nobody does. It counts for today.
    pub fn who_checks(&mut self, picked: &Pick, made: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<Other, String> {
        let who = alone(&self.state.snapshot, picked, made, &self.parts.check.kept.now.told);
        let used = who.as_ref().map_or(0., |o| self.used_of(&o.model));
        let wishes = &mut self.parts.check.kept.now;
        if wishes.day.0 != today() {
            wishes.day = (today(), 0);
        }
        if let Some(why) = held_back(who.as_ref(), used, wishes.day.1) {
            return Err(why);
        }
        wishes.day.1 += 1;
        self.keep_wishes(window, cx);
        who.ok_or_else(|| NOBODY.into())
    }

    /// How much of the fullest limit that counts for a model is used, in percent.
    pub fn used_of(&self, model: &str) -> f32 {
        used(&self.state.snapshot, model)
    }

    /// Whether the person agreed that this model's provider gets answers of others.
    pub fn may_check(&self, model: &str) -> bool {
        provider(model).is_some_and(|p| self.parts.check.kept.now.told.contains(p))
    }

    /// The person agreed to that.
    pub fn let_check(&mut self, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_check(model) {
            self.parts.check.kept.now.told.extend(provider(model).map(Into::into));
            self.keep_wishes(window, cx);
        }
    }

    /// What the history calls the answers on screen from this one on, those that it knows.
    pub fn turns_from(&self, from: usize) -> Vec<u64> {
        let Some(chat) = self.chat() else { return vec![] };
        chat.messages.iter().enumerate().skip(from).filter_map(|(at, m)| Some(self.parts.check.seen(&chat.known.id, at, m)?.turn)).collect()
    }

    /// The same for the last one.
    pub fn last_turn(&self) -> Option<u64> {
        self.turns_from(self.chat()?.messages.len().checked_sub(1)?).pop()
    }

    fn checks_alone(&self, chat: &str) -> bool {
        self.parts.check.kept.now.alone.contains_key(chat)
    }

    pub fn how_paid(&self, model: &str) -> Paid {
        paid(&self.state.snapshot, provider(model).unwrap_or(model))
    }

    /// Turns the checks that come by themselves off for a chat, or asks who is to do them.
    fn toggle_alone(&mut self, chat: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.check.kept.now.alone.remove(&chat).is_some() {
            self.parts.check.due.retain(|due| due.0 != chat);
            self.parts.check.next.retain(|job| job.chat != chat || !job.alone);
            self.keep_wishes(window, cx);
            return cx.notify();
        }
        let (s, then) = (&self.state.snapshot, view::Then::Alone(chat));
        let made = self.maker_of(&then);
        let Some(first) = other_maker(s, &made).into_iter().next() else { return self.fail(view::NOBODY.into(), window, cx) };
        // The one used last, unless that costs more than another.
        let who = usable(s, &self.parts.check.kept.now.by, &made).filter(|o| o.paid <= first.paid).unwrap_or(first);
        self.parts.check.dialog = Some(Dialog::Agree { model: who.model, then });
        cx.notify();
    }

    /// The model that `then` is about, whose maker checks nothing of its own.
    fn maker_of(&self, then: &view::Then) -> String {
        match then {
            view::Then::Check(turn) => {
                let at = self.parts.check.seen.1.iter().position(|seen| seen.as_ref().is_some_and(|(_, seen)| seen.turn == *turn));
                at.and_then(|at| self.checkable(at)).map(|(chat, m, _)| by(chat, m)).unwrap_or_default()
            }
            // Only the chats that were opened are in memory.
            view::Then::Alone(id) => self.chats.iter().map(|c| &c.known).chain(&self.saved.chats).find(|c| c.id == *id).map(|c| c.model.clone()).unwrap_or_default(),
        }
    }

    /// The person agreed that a provider gets answers of others, and what that was for goes on.
    fn agree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Agree { model, then }) = self.parts.check.dialog.take() else { return };
        let paid = self.how_paid(&model);
        let wishes = &mut self.parts.check.kept.now;
        wishes.told.extend(provider(&model).map(Into::into));
        match then {
            view::Then::Check(turn) => {
                self.keep_wishes(window, cx);
                self.check_answer(turn, model, window, cx);
            }
            view::Then::Alone(chat) => {
                let words = format!("{} checks answers in this chat that change files.", view::label(&model, paid));
                let here = self.page == Page::Chat && self.current == chat;
                wishes.alone.insert(chat, Pick { model, paid });
                self.keep_wishes(window, cx);
                self.say(words, window, cx);
                if here {
                    self.input.update(cx, |input, cx| input.focus(window, cx));
                }
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{A_DAY, LONGEST, Other, Paid, Pick, Wishes, Worked, alone, differ, expect, forget_gone, held_back, other_maker, usable, used};
    use crate::hub::Snapshot;
    use crate::saved::{Known, Saved};
    use serde_json::{Value, json};
    use std::time::Duration;

    /// An account that OMP keeps sign-ins for, or none if it comes from a file.
    fn account(kind: &str, signed: u64, models: &[&str]) -> Value {
        json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": kind, "accountCount": signed, "models": models.iter().map(|id| json!({ "id": id })).collect::<Vec<Value>>() }] })
    }

    #[test]
    fn makers_are_told_apart_by_the_model() {
        assert!(differ("anthropic/claude-a", "openai-codex/gpt-b") && differ("mock/mock-1", "kimi-lab/kimi-1"));
        // The same maker, whoever sells it.
        assert!(!differ("github-copilot/claude-a", "anthropic/claude-b") && !differ("meta/spark", "muse-code/spark") && !differ("claude-a", "anthropic/claude-b"));
        assert!(!differ("mock-1", "mock/mock-2"));
        // Two strangers from one seller may well be of one maker.
        assert!(!differ("lab/ant", "lab/bee") && differ("lab/ant", "hive/bee"));
    }

    #[test]
    fn plans_come_first_and_the_own_maker_never() {
        let snapshot: Snapshot = serde_json::from_value(json!({ "providers": {
            "anthropic": account("oauth", 1, &["claude-a"]),
            "deepseek": account("api_key", 1, &["deepseek-a"]),
            "github-copilot": account("oauth", 1, &["claude-b", "gpt-b"]),
            "openai": account("api_key", 1, &["gpt-a"]),
            "openai-codex": account("oauth", 1, &["gpt-a"]),
            "lab": account("oauth", 0, &["ant"]),
            "zed": account("oauth", 1, &[]),
        } }))
        .unwrap();
        let names = |model: &str| other_maker(&snapshot, model).into_iter().map(|o| (o.model, o.paid)).collect::<Vec<_>>();
        // The account that is paid by use stays out while its maker's plan is there.
        assert_eq!(names("anthropic/claude-a"), [("openai-codex/gpt-a".to_string(), Paid::Plan), ("lab/ant".into(), Paid::Unknown), ("deepseek/deepseek-a".into(), Paid::ByUse)]);
        assert_eq!(names("deepseek-a").len(), 4);
        assert_eq!(names("gpt-a").first().unwrap().0, "anthropic/claude-a");
        // One that was used before is not used again for its maker's own answers, or beside a plan.
        assert_eq!(usable(&snapshot, "openai/gpt-a", "claude-a"), None);
        assert_eq!(usable(&snapshot, "anthropic/claude-a", "github-copilot/claude-b"), None);
        assert_eq!(usable(&snapshot, "github-copilot/gpt-b", "claude-a"), Some(Other { model: "github-copilot/gpt-b".into(), paid: Paid::Plan }));
    }

    #[test]
    fn only_an_agreed_one_checks_by_itself() {
        let snapshot: Snapshot = serde_json::from_value(json!({ "providers": {
            "anthropic": account("oauth", 1, &["claude-a", "claude-b"]),
            "deepseek": account("api_key", 1, &["deepseek-a", "deepseek-b"]),
            "lab": account("oauth", 0, &["ant"]),
            "openai-codex": account("oauth", 1, &["gpt-a", "gpt-b"]),
        } }))
        .unwrap();
        let who = |picked: &str, was: Paid, made: &str, told: &[&str]| alone(&snapshot, &Pick { model: picked.into(), paid: was }, made, &told.iter().map(|t| t.to_string()).collect()).map(|o| o.model);
        assert_eq!(who("", Paid::Plan, "claude-a", &[]), None);
        assert_eq!(who("openai-codex/gpt-a", Paid::Plan, "claude-a", &["deepseek"]), None);
        // Not only the first model of an account can be picked.
        assert_eq!(who("openai-codex/gpt-b", Paid::Plan, "claude-a", &["openai-codex"]).as_deref(), Some("openai-codex/gpt-b"));
        assert_eq!(who("gone/x", Paid::Plan, "claude-a", &["openai-codex"]).as_deref(), Some("openai-codex/gpt-a"));
        // One that costs money, or may do so, only if the person picked it for this and saw that.
        for (model, costs, account) in [("deepseek/deepseek-b", Paid::ByUse, "deepseek"), ("lab/ant", Paid::Unknown, "lab")] {
            assert_eq!(who(model, costs, "claude-a", &[account]).as_deref(), Some(model));
            assert_eq!(who(model, Paid::Plan, "claude-a", &[account]), None);
            assert_eq!(who("gone/x", Paid::ByUse, "claude-a", &[account]), None);
        }
        // The chat goes on with a model of the picked one's maker.
        assert_eq!(who("openai-codex/gpt-b", Paid::Plan, "gpt-a", &["openai-codex", "deepseek"]), None);
        assert_eq!(who("openai-codex/gpt-b", Paid::Plan, "gpt-a", &["openai-codex", "anthropic"]).as_deref(), Some("anthropic/claude-a"));
    }

    #[test]
    fn a_limit_that_is_not_about_the_model_holds_nothing_back() {
        let limit = |label: &str, used: u8| json!({ "provider": "anthropic", "label": label, "usedPct": used });
        let s: Snapshot = serde_json::from_value(json!({ "omp": { "quotas": [limit("Claude Extra Usage", 100), limit("Claude 7 Day (Fable)", 100), limit("Claude 5 Hour", 12)] } })).unwrap();
        assert_eq!([used(&s, "anthropic/claude-opus-5"), used(&s, "anthropic/claude-fable-5"), used(&s, "openai-codex/gpt-a")], [12., 100., 0.]);
    }

    #[test]
    fn the_time_a_pc_slept_is_not_worked() {
        let mut took = Worked::default();
        let mut now = took.seen;
        for _ in 0..30 {
            now += Duration::from_secs(2);
            took.until(now);
        }
        now += Duration::from_secs(8 * 3600);
        assert_eq!(took.until(now), Duration::from_secs(70));
        while took.until(now) <= LONGEST {
            now += Duration::from_secs(2);
        }
        assert_eq!(took.all, LONGEST + Duration::from_secs(2));
    }

    #[test]
    fn checks_by_themselves_outlive_a_list_of_chats_that_is_lost() {
        let (mut alone, mut saved) = (Wishes::default().alone, Saved::default());
        alone.insert("one".into(), Pick::default());
        alone.insert("gone".into(), Pick::default());
        forget_gone(&mut alone, &saved);
        assert_eq!(alone.len(), 2);
        saved.chats.push(Known { id: "one".into(), ..Default::default() });
        forget_gone(&mut alone, &saved);
        assert_eq!(alone.into_keys().collect::<Vec<_>>(), ["one"]);
    }

    #[test]
    fn an_answer_that_took_the_place_of_another_is_the_one_to_check() {
        let mut due = vec![];
        for (chat, at, turn) in [("one", 0, 1), ("one", 1, 2), ("two", 1, 3), ("one", 1, 4)] {
            expect(&mut due, chat, at, turn);
        }
        assert_eq!(due.iter().map(|d| d.2).collect::<Vec<_>>(), [1, 3, 4]);
    }

    #[test]
    fn who_checks_by_itself_is_read_again() {
        let mut wishes = Wishes::default();
        wishes.alone.insert("one".into(), Pick { model: "lab/ant".into(), paid: Paid::ByUse });
        let again: Wishes = serde_json::from_str(&serde_json::to_string(&wishes).unwrap()).unwrap();
        assert!(again.alone["one"].model == "lab/ant" && again.alone["one"].paid == Paid::ByUse);
    }

    #[test]
    fn nothing_uses_up_a_plan_by_itself() {
        let who = Other { model: "a/one".into(), paid: Paid::Plan };
        let why = |used, done| held_back(Some(&who), used, done);
        assert_eq!([why(0., 0), why(80., A_DAY - 1)], [None, None]);
        assert_eq!(why(81., 0).as_deref(), Some("Not checked by itself: 81 % of the limit for one is used."));
        assert!(why(0., A_DAY).is_some() && held_back(None, 0., 0).is_some());
    }
}
