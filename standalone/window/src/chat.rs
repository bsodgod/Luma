//! The conversations: what is sent, what is heard, and what becomes of it.

pub mod again;
pub mod agent;
mod answer;
pub mod changes;
mod composer;
pub mod fast;
pub mod fill;
mod find;
pub mod fork;
mod from_box;
mod from_phone;
mod list;
mod mind;
mod next;
pub mod pictures;
pub mod quote;
pub mod ran;
pub mod resume;
mod side;
pub mod start;
mod told;
pub mod trail;

use crate::features::{self, Call, Event};
use crate::folders;
use crate::history::{self, Ended};
use crate::hub::{self, Snapshot};
use crate::link::{Leaving, Link};
use crate::look::*;
use crate::menu::Rows;
use crate::notice::News;
use crate::omp::{self, Ask, Effort, Heard, Kind, Mode, Task};
use crate::question::Sheet;
use crate::refusals::Refused;
use crate::saved::Known;
use crate::squad::{Fault, Outcome, State};
use crate::{Page, Luma, ahead, apikeys, board, recipes, steps};
use futures::channel::mpsc;
use futures::future::{OptionFuture, Shared};
use futures::{FutureExt as _, StreamExt as _};
use pictures::Words;
pub use find::Goal;
pub use pictures::sent_picture;
pub use told::{asked, mild};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::message_scroller::MessageScroller;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::WindowExt as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

pub const WIDTH: Pixels = px(760.);
/// Chats that keep their OMP while another one is on screen.
const KEPT: usize = 4;
/// Chats of swarms that stay readable without asking OMP for them again.
const KEPT_AGENTS: usize = 40;
/// Steps of an answer that a swarm remembers.
const STEPS: usize = 200;
/// Letters of a command that show below its first line.
const LONG: usize = 1000;
const PENDING: &str = "pending-";
const GONE: &str = "The chat is gone.";
const MODEL_GONE: &str = "The model of this chat is not there any more. Pick another one.";
/// OMP gives no more than 64 MB at once. The chat itself is whole, and goes on.
const TOO_LARGE: &str = "This chat is too large to show here. You can still write to it.";
const WENT_BACK: &str = "You went back in this chat, so nothing was sent to it.";

/// What one delivery to OMP is known by, and what stands for its prompt until OMP has that. No two are the same, for a
/// message that was taken back leaves its place to the next one.
fn mark() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    format!("{PENDING}{}", COUNT.fetch_add(1, Ordering::Relaxed))
}

/// Says in time why OMP does not use the model it was told to, if it does not.
type Switched = Shared<gpui_kit::Task<Option<String>>>;

/// A message for a model.
pub struct Say {
    pub text: String,
    /// What is shown and saved of it.
    pub about: String,
    /// How hard to think, in OMP's words.
    pub effort: Option<&'static str>,
    pub pictures: Vec<Arc<Image>>,
}

#[derive(Default)]
pub struct Chat {
    pub known: Known,
    /// What it begins with, until its OMP is there.
    source: Option<start::Source>,
    /// It shows what an agent says, and is no chat of its own yet.
    pub agent: Option<agent::Agent>,
    link: Option<Link>,
    /// The one before it, which may not be gone yet.
    leaving: Option<Leaving>,
    /// Counts the OMPs started for it, so that the end of an old one is not taken for the new one's.
    run: usize,
    /// The model OMP was last told to use.
    model: String,
    /// Whether OMP took that one.
    switched: Option<Switched>,
    /// The accounts there were when OMP started. It does not find those that came later.
    accounts: Vec<String>,
    pub messages: Vec<Message>,
    /// The prompt being answered.
    prompt: Option<String>,
    /// The model answered, but its agents still work.
    lingers: bool,
    /// Its past messages are still on their way.
    loading: bool,
    /// They could not be read, or nobody did. That is made up for when somebody opens the chat.
    unread: bool,
    /// Why they could not, until somebody tries again.
    shut: String,
    /// What is being written to it. The text is in the box while the chat is on screen.
    draft: Words,
    next: next::Next,
    /// The model is being asked, and may still refuse.
    asked: bool,
    /// Pictures on their way into the message, and whether Enter was pressed meanwhile (with Ctrl for `true`).
    adding: usize,
    send_after: Option<bool>,
    /// The model's own to-do list, and whether all of it shows.
    todo: Vec<Task>,
    todo_open: bool,
    /// How much of what the model can take in is used, in percent.
    full: Option<f32>,
    /// OMP makes room in it, such as with a summary in place of its beginning. Nothing else goes on meanwhile.
    shortening: bool,
    /// What Luma has OMP do for that. OMP can also shorten it by itself.
    making: Option<fill::Making>,
    /// How hard its model can think, in OMP's words.
    levels: Vec<String>,
    /// Whether it can answer fast, and does.
    heard: fast::Heard,
    /// What the person has not seen yet.
    pub news: Option<News>,
    /// What was taken away to say something else instead, until the next message.
    left: Option<again::Left>,
    /// Where OMP goes back to with the next message, until it has that.
    back: Option<again::Place>,
    /// OMP has it in a file, which it writes with the first answer.
    written: bool,
    /// What became of its folder, when it was last needed.
    folder: Option<folders::Is>,
    /// The question on the side that is shown.
    aside: Option<side::Aside>,
    /// Files put back that went into a message, until OMP has it.
    untold: Vec<String>,
    /// How the last thing that took a while went, such as shortening, for a phone. The next message takes it away.
    notice: String,
}

#[derive(Default)]
pub struct Message {
    pub prompt: SharedString,
    /// All that the model got, if that is more than shows here, such as the results that a chief gets.
    whole: Option<String>,
    /// What came along with it from before.
    pub knew: Vec<crate::knew::Record>,
    /// Luma or a model wrote it, and not the person.
    pub foreign: bool,
    /// Which delivery to OMP this is. Empty for one that was read again.
    mark: String,
    pictures: Vec<Arc<Image>>,
    pub model: SharedString,
    pub reply: String,
    /// What the model thought, and whether all of it shows. Only agents have it.
    thoughts: String,
    thinks: bool,
    /// Where in the reply the words after its latest step begin.
    last: usize,
    pub tools: Vec<Tool>,
    /// The helpers that it started, by OMP's names for them.
    pub crew: Vec<String>,
    /// The tool list is unfolded.
    open: bool,
    asks: Vec<Ask>,
    pub notes: Vec<SharedString>,
    pub error: Option<SharedString>,
    /// The number the model's service gave the failure, such as 429.
    code: u16,
    /// OMP's name for the person's message, if it was read from there.
    entry: String,
    /// What OMP has the person's message as, once it is in the conversation. A command stands there in other words.
    taken: Option<SharedString>,
    pub end: End,
    pub tokens: (u64, u64, u64),
    /// How many of them an earlier try has written down already.
    counted: (u64, u64, u64),
    /// What the history knows it by, until its answer is saved too.
    pub turn: Option<u64>,
    /// Its end was not told yet.
    owed: bool,
    /// What the models' services said when they failed on the way.
    faults: Vec<Value>,
    /// What the service said to the latest step, and its number, if that step failed.
    fault: Option<(String, u16)>,
    /// One of them was a safety check that stopped the model. `faults` is gone by the time a swarm asks.
    stopped: bool,
    /// When the plan that ended it is back, in milliseconds since 1970, if its service said so.
    until: Option<u64>,
    /// The model refused.
    pub refused: Option<Refused>,
    changes: changes::State,
    /// It went into the answer to the one before it, while that was being written.
    joins: bool,
    /// The end of the old chat that this chat goes on with went along with it.
    record: bool,
}

pub struct Tool {
    pub id: String,
    pub title: String,
    /// What the model says it is for. Only shown.
    pub says: String,
    pub args: Value,
    pub state: ToolState,
    /// The start of what came out.
    pub said: String,
    /// What it ran or changed.
    pub step: ran::told::Step,
}

impl Tool {
    /// What it is for, in a line.
    pub fn line(&self) -> String {
        if self.says.is_empty() { steps::own(&self.title, &self.args) } else { steps::quoted(&self.says) }
    }

    /// What it really was: its title, but with all of a command, of which that has only the first line.
    pub fn whole(&self) -> String {
        let command = omp::plain(&self.step.command);
        let first = command.lines().next().unwrap_or_default().trim_end();
        let (rest, more) = changes::cut(command[first.len()..].into(), LONG);
        // What stands behind it in the title is Luma's own word on it.
        let (title, own) = self.title.split_at(self.title.find(first).map_or(self.title.len(), |at| at + first.len()));
        format!("{title}{rest}{}{own}", if more { "…" } else { "" })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum ToolState {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum End {
    #[default]
    Running,
    Done,
    Stopped,
    Failed,
    /// OMP ended first.
    CutOff,
    /// OMP has no answer to it.
    Unsaved,
}

impl Message {
    /// The step it is at, the latest one if several run. While a question waits, its step does not run and maybe never will.
    pub fn at(&self) -> Option<&Tool> {
        self.tools.iter().rev().find(|t| self.asks.is_empty() && t.state == ToolState::Running)
    }

    /// The step it is at, or how many there were.
    fn steps(&self) -> String {
        let failed = self.tools.iter().filter(|t| t.state == ToolState::Failed).count();
        match (self.at(), self.tools.len()) {
            (Some(tool), _) => tool.line(),
            (None, 0) => String::new(),
            (None, n) => format!("{n} step{}{}", if n == 1 { "" } else { "s" }, if failed > 0 { format!(", {failed} failed") } else { String::new() }),
        }
    }

    pub fn has_more(&self) -> bool {
        self.whole.is_some()
    }

    /// What this try took. The number on screen has the earlier ones in it.
    pub fn used(&self) -> (u64, u64, u64) {
        let (all, before) = (self.tokens, self.counted);
        (all.0.saturating_sub(before.0), all.1.saturating_sub(before.1), all.2.saturating_sub(before.2))
    }

    /// What the history gets of an answer that ended, once. Its number there is 0 if it does not know the message.
    fn ended(&mut self, known: &Known, at: usize) -> Option<Ended> {
        let status = match self.end {
            End::Running => return None,
            End::Done => "done",
            End::Stopped => "stopped",
            End::Failed | End::CutOff | End::Unsaved => "failed",
        };
        if !std::mem::take(&mut self.owed) {
            return None;
        }
        let (turn, answered) = (self.turn.take().unwrap_or(0), !self.reply.trim().is_empty());
        let reply = [Some(self.reply.trim().to_string()), self.error.as_ref().map(ToString::to_string)].into_iter().flatten().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        let tools = self.tools.iter().map(|t| t.title.as_str()).collect::<Vec<_>>().join("\n");
        Some(Ended { model: self.model.to_string(), reply, tools, answered, tokens: self.used(), faults: std::mem::take(&mut self.faults), ..Ended::new(turn, status, known, at) })
    }

    /// A safety check of the model's maker stopped it, or the model said no. Nobody else gets the same words then.
    pub fn turned_down(&self) -> bool {
        self.stopped || self.refused.as_ref().is_some_and(Refused::stands) || self.error.as_ref().is_some_and(|e| again::refused(e))
    }

    /// Its words reached the model.
    pub fn heard(&self) -> bool {
        self.taken.is_some()
    }

    /// What the history knows of a refusal. Those words are not asked again.
    fn judge(&mut self, refused: &Value) {
        self.refused = serde_json::from_value(refused.clone()).ok();
        if self.refused.as_ref().is_some_and(Refused::stands) {
            self.end = End::Failed;
        }
    }
}

impl From<&Words> for Message {
    fn from(words: &Words) -> Self {
        Self { prompt: words.text.clone().into(), pictures: words.pictures.clone(), foreign: words.foreign, ..Default::default() }
    }
}

impl Message {
    /// Why it failed: what that means, and then what the service said.
    pub fn failure(&self) -> Option<String> {
        let error = self.error.as_ref()?;
        Some(if self.end == End::Failed { format!("{} {error}", again::meaning(self.code, error)) } else { error.to_string() })
    }
}

impl Chat {
    fn new(project: &str, effort: Effort) -> Self {
        Self { known: Known { id: uuid::Uuid::new_v4().to_string(), project: project.into(), effort, ..Default::default() }, ..Default::default() }
    }

    pub fn running(&self) -> bool {
        self.prompt.is_some()
    }

    pub fn asking(&self) -> bool {
        self.messages.last().is_some_and(|m| !m.asks.is_empty())
    }

    /// What was said in it is still on its way from OMP.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// OMP makes what was said in it shorter.
    pub fn shortening(&self) -> bool {
        self.shortening
    }

    /// What it waits for an answer to.
    pub fn asks(&self) -> &[Ask] {
        self.messages.last().map_or(&[], |m| &m.asks)
    }

    /// The tool call that a question is about.
    pub fn call_of(&self, ask: &Ask) -> Option<&Tool> {
        self.messages.last()?.tools.iter().find(|t| t.id == ask.call)
    }

    /// Messages wait for their turn.
    pub fn unsent(&self) -> bool {
        self.next.any()
    }

    /// Messages wait that go out by themselves after this answer.
    pub fn sends_next(&self) -> bool {
        self.next.any() && !self.next.paused
    }

    /// Where the message of a delivery is now, if it was not taken back.
    fn delivered(&self, mark: &str) -> Option<usize> {
        self.messages.iter().position(|m| m.mark == mark)
    }

    /// The person went back in it, and has not said anything since.
    pub fn went_back(&self) -> bool {
        self.left.is_some()
    }

    /// Whether a part of Luma may write to it. Otherwise what the person left out would be gone for good.
    fn may_put(&self) -> Result<(), String> {
        if self.went_back() { Err(WENT_BACK.into()) } else { Ok(()) }
    }

    /// All that was said in it is here.
    pub fn whole(&self) -> bool {
        !self.unread && !self.loading
    }

    /// The old chat that it goes on with, if the model was not told of that with one of the messages before this place.
    pub fn follows(&self, before: usize) -> Option<&str> {
        let told = self.messages.iter().take(before).any(|m| m.heard() && m.record);
        Some(self.known.follows.as_str()).filter(|old| !old.is_empty() && self.whole() && !told)
    }

    /// Notes why its messages could not be read.
    fn stays_shut(&mut self, why: String) {
        (self.shut, self.notice) = (why.clone(), why);
    }

    /// What was said before is still in OMP, although there are messages, and nothing goes on that this would be in the way
    /// of. While the person went back in it, OMP has more than what is to stand before these.
    fn behind(&self) -> bool {
        let busy = self.running() || self.shortening || self.loading || self.messages.iter().any(|m| matches!(m.changes, changes::State::Comparing(_)));
        self.unread && !self.messages.is_empty() && !busy && !self.apart() && self.shut.is_empty()
    }

    /// Why the messages are not all of them, and whether they could not be read.
    fn earlier(&self) -> Option<(String, bool)> {
        let words = match () {
            _ if self.messages.is_empty() || self.whole() => return None,
            _ if self.loading => "Reading the earlier messages.",
            _ if self.running() => "The earlier messages come when this answer is done.",
            _ if self.apart() => "The earlier messages come after your next message.",
            _ if self.shut.is_empty() => "The earlier messages come in a moment.",
            _ => return Some((format!("The earlier messages could not be read. {}", self.why_shut().0), true)),
        };
        Some((words.into(), false))
    }

    /// Why it cannot be read, and whether its folder can be picked: first, or only if trying again does not help.
    fn why_shut(&self) -> (String, Option<bool>) {
        let why = &self.shut;
        match self.folder {
            Some(folders::Is::Gone) => (format!("The folder {} is gone. Put it back, or pick where it is now.", self.known.project), Some(true)),
            Some(folders::Is::Away) => (format!("{why} If it has another letter or name now, pick the folder."), Some(false)),
            _ => (why.clone(), None),
        }
    }

    /// Nothing would be lost if it were let go of.
    fn idle(&self) -> bool {
        !self.running() && !self.shortening && !self.unsent() && self.adding == 0 && self.draft.is_empty() && !self.aside.as_ref().is_some_and(|a| a.busy || a.unseen)
    }

    /// OMP says that it is done with shortening it. What Luma asked for goes on until it is known how full the chat is now.
    fn shortened(&mut self) {
        self.shortening = self.making.is_some();
    }

    /// Ends OMP while it makes room in the chat, for it takes no other order until it is done. Gives what to say then, and
    /// nothing if it does not do that.
    fn stop_shortening(&mut self) -> Option<&'static str> {
        if !self.shortening || self.running() {
            return None;
        }
        self.link.take().into_iter().for_each(Link::end);
        self.rest();
        (self.run, self.shortening) = (self.run + 1, false);
        self.next.hold();
        Some(fill::stopped(self.making.take()))
    }

    /// Adds spoken words to its draft while it is not on screen.
    pub fn jot(&mut self, words: &str) {
        let text = &mut self.draft.text;
        text.push_str(&crate::voice::spaced(text.chars().next_back(), words, None));
    }

    /// OMP never got its last message, so that is only here with its pictures and keys.
    fn holds(&self) -> bool {
        self.known.own() && self.messages.last().is_some_and(|m| m.repeats() && !m.heard() && !m.mark.is_empty())
    }

    /// What it is doing, in a line.
    pub fn activity(&self) -> String {
        let Some(m) = self.messages.last().filter(|_| self.running()) else { return String::new() };
        if !m.asks.is_empty() {
            return "Needs your answer".into();
        }
        m.at().map_or("Thinking".into(), Tool::line)
    }

    /// How its latest answer went, also while it is still being written.
    pub fn outcome(&self) -> Option<Outcome> {
        let m = self.messages.last()?;
        let state = match m.end {
            End::Running => State::Running,
            End::Done => State::Done,
            End::Stopped => State::Cancelled,
            End::Failed | End::CutOff | End::Unsaved => State::Failed,
        };
        let error = m.error.as_ref().map(ToString::to_string).or((state == State::Failed).then(|| "OMP ended before this was finished.".into()));
        // What was said to it on the way did not make another answer of it.
        let all = &self.messages[self.messages.iter().rposition(|m| !m.joins).unwrap_or_default()..];
        let tokens = all.iter().fold((0, 0, 0), |sum, m| (sum.0 + m.tokens.0, sum.1 + m.tokens.1, sum.2 + m.tokens.2));
        let tools: Vec<_> = all.iter().flat_map(|m| &m.tools).collect();
        let steps = tools[tools.len().saturating_sub(STEPS)..].iter().map(|t| t.title.clone()).collect();
        let said = error.as_deref().unwrap_or_default();
        let fault = match m.end {
            End::CutOff => Fault::Ended,
            End::Failed if m.turned_down() => Fault::Refused,
            End::Failed if again::used_up(m.code, said) => Fault::Limit,
            _ => Fault::Other,
        };
        // What it said between its steps is of no use to the others.
        let reply = Some(m.reply[m.last..].trim()).filter(|r| !r.is_empty()).unwrap_or(m.reply.trim()).to_string();
        Some(Outcome { state, reply, error, fault, until: m.until, turn: None, tokens, steps })
    }

    /// Lets OMP go; the next message starts it again where it was. After a refusal it ends at once: while it closes, it can
    /// still ask the model for all of it again.
    pub fn rest(&mut self) {
        match self.link.take() {
            Some(link) if self.messages.last().is_some_and(Message::turned_down) => link.end(),
            Some(link) => self.leaving = link.leave(),
            None => {}
        }
        if let Some(aside) = &mut self.aside {
            aside.cut();
        }
    }

    /// Whether the model of a chat that works by itself refused.
    fn told_no(&self) -> bool {
        !self.known.own() && self.messages.last().is_some_and(Message::turned_down)
    }

    /// Ends the answer of such a chat with the refusal, and that of the person's own chat if OMP would go on there. A
    /// command that somebody's words moved to the side keeps OMP from telling of the end, and with what came of it, or
    /// with a message that it still has, OMP asks the model for all of it again. `beside` says that something still runs.
    fn give_up(&mut self, beside: bool) {
        let goes_on = beside || !self.next.given.is_empty() || !self.next.leaving.is_empty();
        let Some(m) = self.messages.last().filter(|m| m.stopped && (self.told_no() || goes_on)) else { return };
        let said = |f: &Value| f["said"].as_str().map(without_request);
        let said = m.faults.last().and_then(said);
        self.finish(End::Failed, said);
        if self.known.own() {
            self.next.take_back();
            if let Some(m) = self.messages.last_mut().filter(|_| beside) {
                m.notes.push("What still ran beside it was stopped. OMP would have sent the refused message again with what came of it.".into());
            }
            self.rest();
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if self.known.mode != mode {
            self.known.mode = mode;
            self.rest();
        }
    }

    /// The words of the latest reply that has any.
    pub fn last_reply(&self) -> &str {
        self.messages.iter().rev().map(|m| m.reply.trim()).find(|r| !r.is_empty()).unwrap_or_default()
    }

    /// Ends the answer the way its model's service said, and notes when a used-up plan is back.
    fn over(&mut self, end: End, error: Option<String>, code: u16) {
        self.finish(end, error);
        if let Some(m) = self.messages.last_mut() {
            m.code = code;
            let wait = m.error.as_ref().filter(|e| again::used_up(code, e)).and_then(|e| board::wait::back_in(e));
            m.until = wait.map(|s| board::now() + s * 1000);
        }
    }

    /// OMP came to rest after an answer that went on when its agents reported back. It says nothing of how that went, so the
    /// latest step tells.
    fn settled(&mut self) {
        if self.lingers {
            match self.messages.last_mut().and_then(|m| m.fault.take()) {
                Some((said, code)) => self.over(End::Failed, Some(said).filter(|s| !s.is_empty()), code),
                None => self.over(End::Done, None, 0),
            }
        }
    }

    fn finish(&mut self, end: End, error: Option<String>) {
        self.prompt = None;
        self.lingers = false;
        self.asked = false;
        self.next.slipped.clear();
        self.next.too_late();
        self.next.left_over();
        if let Some(m) = self.messages.last_mut().filter(|m| m.end == End::Running) {
            m.end = end;
            // A chat that could not be read is written down already, or has nothing in front of this.
            if end == End::CutOff && !self.written && !self.unread {
                m.taken = None;
            }
            m.error = error.map(|e| apikeys::plain(&e).into());
            m.asks.clear();
            m.tools.iter_mut().filter(|t| t.state == ToolState::Running).for_each(|t| t.state = ToolState::Failed);
        }
    }
}

/// Whether OMP has more to say than fits into one answer.
fn too_large(answer: &Value) -> bool {
    answer["success"] != true && answer["error"].as_str().is_some_and(|why| why.contains("transport limit"))
}

/// The entries that lead to where the chat is now. Those of ways it did not go on are among them.
fn way<'a>(entries: &'a [Value], leaf: &Value) -> Vec<&'a Value> {
    let known: HashMap<&str, &Value> = entries.iter().filter_map(|e| Some((e["id"].as_str()?, e))).collect();
    let Some(last) = leaf.as_str().and_then(|id| known.get(id)) else { return if leaf.is_null() && !known.is_empty() { vec![] } else { entries.iter().collect() } };
    let mut out: Vec<_> = std::iter::successors(Some(*last), |e| known.get(e["parentId"].as_str()?).copied()).take(entries.len()).collect();
    out.reverse();
    out
}

/// What a service said. OMP adds a line about where it keeps the request.
fn without_request(said: &str) -> String {
    apikeys::plain(&said.lines().filter(|l| !l.starts_with("raw-http-request")).collect::<Vec<_>>().join("\n"))
}

/// What OMP kept of a chat, as one message for each of the person's.
fn history(entries: &[&Value]) -> Vec<Message> {
    past(entries, false)
}

/// The same for one that still `works`, so that its last steps are not over.
fn past(entries: &[&Value], works: bool) -> Vec<Message> {
    let mut out: Vec<Message> = vec![];
    // The model asked for a tool, and has not said anything since.
    let mut waits = false;
    for e in entries {
        ran::late(e, &mut out);
        // An answer that a safety check stopped stands apart, so that no model gets it.
        if let (true, Some(last)) = (e["customType"] == "provider_refusal", out.last_mut()) {
            let said = |key: &str| e["data"][key].as_str().unwrap_or_default();
            split(&mut last.reply);
            last.reply += &omp::words(&e["data"]);
            (last.end, last.stopped, last.model) = (End::Failed, true, said("model").to_string().into());
            last.error = Some(without_request(said("errorMessage")).into()).filter(|e: &SharedString| !e.is_empty());
            waits = false;
        }
        if e["type"] != "message" {
            continue;
        }
        let m = &e["message"];
        waits &= m["role"] != "user";
        if m["role"] == "user" {
            let words = omp::words(m);
            let prompt = SharedString::from(history::said(&words));
            out.push(Message { prompt: prompt.clone(), whole: history::whole(&words), knew: crate::knew::records(&words), foreign: history::others(&words), pictures: pictures::kept(m), entry: e["id"].as_str().unwrap_or_default().into(), taken: Some(prompt), record: history::goes_on(&words), end: End::Unsaved, joins: m["steering"] == true, ..Default::default() });
            continue;
        }
        let Some(last) = out.last_mut() else { continue };
        if m["role"] == "assistant" {
            split(&mut last.reply);
            last.last = last.reply.len();
            last.reply += &omp::words(m);
            agent::add_thoughts(&mut last.thoughts, m);
            last.model = m["model"].as_str().unwrap_or_default().to_string().into();
            let n = |key: &str| m["usage"][key].as_u64().unwrap_or(0);
            last.tokens = (last.tokens.0 + n("input") + n("cacheWrite"), last.tokens.1 + n("cacheRead"), last.tokens.2 + n("output"));
            last.end = match m["stopReason"].as_str() {
                Some("aborted") => End::Stopped,
                Some("error") => End::Failed,
                _ => End::Done,
            };
            last.error = m["errorMessage"].as_str().filter(|_| last.end == End::Failed).map(|e| without_request(e).into());
            waits = m["stopReason"] == "toolUse";
            let calls = m["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "toolCall");
            last.tools.extend(calls.map(|c| Tool { id: c["id"].as_str().unwrap_or_default().into(), title: omp::title(c["name"].as_str().unwrap_or("tool"), &c["arguments"]), says: steps::words(c["name"].as_str().unwrap_or_default(), &c["intent"]), args: Value::Null, state: ToolState::Running, said: String::new(), step: ran::told::Step::begun(c["name"].as_str().unwrap_or_default(), &c["arguments"], last.reply.len()) }));
        } else if m["role"] == "toolResult" {
            if m["toolName"] == "task" {
                last.crew.extend(crate::helpers::crew::of(m));
            }
            if let Some(tool) = last.tools.iter_mut().find(|t| m["toolCallId"] == t.id.as_str()) {
                tool.said = omp::brief(&omp::words(m));
                tool.state = if m["isError"] == true { ToolState::Failed } else { ToolState::Done };
                tool.step.ends(m["toolName"].as_str().unwrap_or_default(), m["isError"] == true, m);
            }
        }
    }
    // An answer before the last can end so too, when a message was put in.
    let last = out.len().saturating_sub(1);
    for (i, m) in out.iter_mut().enumerate() {
        let cut = waits && i == last;
        if cut && works {
            m.end = End::Running;
            break;
        }
        m.tools.iter_mut().filter(|t| t.state == ToolState::Running).for_each(|t| t.state = if cut { ToolState::Failed } else { ToolState::Done });
        m.end = if cut { End::CutOff } else { m.end };
    }
    out
}

/// The messages that only Luma's own history has.
fn unanswered(turns: &Value) -> Vec<Message> {
    let word = |t: &Value, key: &str| t[key].as_str().unwrap_or_default().to_string();
    let read = |t: &Value| {
        let mut m = Message { model: word(t, "model").into(), prompt: word(t, "prompt").into(), reply: word(t, "reply"), end: End::Unsaved, ..Default::default() };
        m.judge(&t["refused"]);
        m
    };
    turns.as_array().into_iter().flatten().map(read).collect()
}

/// All messages of a chat: those that OMP has, and those that are `here` already with more than OMP knows of them. The
/// `lost` ones, which only the history has, are among these if there are any.
fn joined(mut all: Vec<Message>, mut here: Vec<Message>, lost: Vec<Message>) -> Vec<Message> {
    if all.is_empty() {
        // OMP ended before it wrote any of them down.
        here.iter_mut().for_each(|m| m.taken = None);
    }
    let twice = here.iter().filter(|m| m.heard()).count();
    all.truncate(all.len().saturating_sub(twice));
    all.extend(if here.is_empty() { lost } else { here });
    all
}

/// The access that an unused chat has as a new one. Read only stays with what was written for it, but Full access is given
/// anew each time.
fn fresh(now: Mode, wrote: bool) -> Mode {
    if wrote && now == Mode::Read { now } else { Mode::default() }
}

/// Ends the paragraph.
fn split(text: &mut String) {
    if !text.is_empty() && !text.ends_with("\n\n") {
        text.push_str("\n\n");
    }
}

/// Which model answers. A chat that has its `own` gets no other one in its place, whoever would pay for that, but its
/// maker's plan goes before a key, unless the chat `keeps` to that. A new chat has none yet and gets the `usual` one.
fn answers(s: &Snapshot, own: &str, keeps: bool, usual: &str) -> Option<String> {
    let choices = s.choices();
    if own.is_empty() {
        let all = std::iter::once(s.on_plan(usual)).chain(s.accounts_by_use().into_iter().map(|a| format!("{}/{}", a.provider, a.first_model)));
        return all.into_iter().find(|m| choices.contains(m)).or(choices.first().cloned());
    }
    let own = if keeps { own.into() } else { s.on_plan(own) };
    // It is still there, only its key is off now. Whoever asks it something says that.
    if own.split('/').next().is_some_and(|id| s.off(id)) {
        return Some(own);
    }
    choices.into_iter().find(|c| *c == own)
}

/// Whether OMP has to be told of another model before it is asked something. While it answers with the one it has, that
/// would move the answer.
fn asks(running: bool, now: &str, wanted: &str) -> Result<bool, String> {
    match now == wanted {
        true => Ok(false),
        false if running => Err(format!("This chat still works with {}. Ask again when it is done.", told::short(now))),
        false => Ok(true),
    }
}

/// Why OMP did not do what it was told, if it says so.
fn denied(answer: &Value) -> Option<String> {
    (answer["success"] == false).then(|| apikeys::plain(answer["error"].as_str().unwrap_or("OMP refused the message.")))
}

/// The last lines a chat's OMP complained with.
fn complaint(id: &str) -> Option<String> {
    // Only the end counts, and a log can grow for days.
    let mut text = vec![];
    let mut file = std::fs::File::open(omp::log(id)).ok()?;
    let _ = file.seek(SeekFrom::End(-65_536));
    file.read_to_end(&mut text).ok()?;
    drop(file);
    let _ = std::fs::remove_file(omp::log(id));
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<_> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(4)..].join("\n").chars().take(600).collect())
}

impl Luma {
    pub fn chat(&self) -> Option<&Chat> {
        self.chats.iter().find(|c| c.known.id == self.current)
    }

    pub fn chat_mut(&mut self, id: &str) -> Option<&mut Chat> {
        self.chats.iter_mut().find(|c| c.known.id == id)
    }

    /// The model messages go to, if there is one to choose.
    pub fn model(&self) -> Option<String> {
        self.model_of(self.chat())
    }

    /// The same for any chat, or for a new one.
    pub fn model_of(&self, chat: Option<&Chat>) -> Option<String> {
        // Picked for this chat, or by the route of a swarm that works.
        let keeps = chat.is_some_and(|c| c.known.keyed || self.in_swarm(c));
        answers(&self.state.snapshot, chat.map_or("", |c| &c.known.model), keeps, &self.saved.model)
    }

    pub fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.saved.project.clone().unwrap_or_default();
        // An unused one is as good as new.
        let unused = self.chats.iter().find(|c| c.messages.is_empty() && !c.loading && c.known.title.is_empty() && c.known.project == project);
        let id = match unused.map(|c| (c.known.id.clone(), fresh(c.known.mode, self.wrote(c, cx)))) {
            Some((id, mode)) => {
                self.chat_mut(&id).into_iter().for_each(|c| c.set_mode(mode));
                id
            }
            None => {
                let chat = Chat::new(&project, self.saved.effort);
                let id = chat.known.id.clone();
                self.keep(chat);
                id
            }
        };
        self.turn_to(id, window, cx);
        self.show_chat(window, cx);
    }

    /// Puts a chat on screen, with what was being written to it.
    fn turn_to(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.current == id {
            return;
        }
        // A reply that is being written belongs to the chat it is about.
        self.put_quoting_away(cx);
        let text = self.input.read(cx).value().to_string();
        let now = std::mem::replace(&mut self.current, id.clone());
        if let Some(chat) = self.chat_mut(&now) {
            chat.draft.text = text;
        }
        let text = self.chat_mut(&id).map(|c| std::mem::take(&mut c.draft.text)).unwrap_or_default();
        self.write(text, window, cx);
    }

    /// Puts words in the box in place of what is there, ready to go on with.
    pub fn write(&self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.lay_down(text, window, cx);
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// The same, while the keyboard stays where it is.
    fn lay_down(&self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            // Setting a text leaves the cursor before it.
            input.insert(text, window, cx);
        });
    }

    /// Adds an open chat and lets go of old ones that are not answering.
    fn keep(&mut self, chat: Chat) {
        let (team, new, watched) = (!chat.known.own(), chat.known.id.clone(), self.phone.watched());
        self.chats.push(chat);
        // A swarm does not push out the person's own chats, and neither does what a feature started.
        let alike = |c: &Chat| c.known.own() != team;
        while self.chats.iter().filter(|c| alike(c)).count() > if team { KEPT_AGENTS } else { KEPT } {
            let rests = |c: &Chat| alike(c) && c.idle() && !self.has_more(c) && c.known.id != self.current && c.known.id != new;
            let free = |c: &Chat| rests(c) && !c.holds();
            // One that a phone shows goes last, and not while it opens, or two phones could take turns for ever.
            let shown = |c: &Chat| watched.contains(&c.known.id);
            let Some(i) = self.chats.iter().position(|c| free(c) && !shown(c)).or_else(|| self.chats.iter().position(|c| free(c) && !c.loading)) else {
                // What OMP never got stays here, but its OMP need not wait with it.
                let ids: Vec<_> = self.chats.iter().filter(|c| rests(c) && !c.loading).map(|c| c.known.id.clone()).collect();
                return self.chats.iter_mut().filter(|c| ids.contains(&c.known.id)).for_each(Chat::rest);
            };
            self.chats.remove(i);
        }
    }

    /// Whether it goes on by itself: one that waits, or whose answer is checked and that then does what is missing.
    fn has_more(&self, c: &Chat) -> bool {
        self.board.wait.chats.iter().any(|w| w.chat == c.known.id) || self.works_for(&c.known.id).is_some()
    }

    /// Whether nothing is lost if its OMP ends now.
    pub fn quiet(&self, c: &Chat) -> bool {
        let works = c.running() || c.shortening || c.loading || c.unsent() || c.aside.as_ref().is_some_and(|a| a.busy);
        !works && !self.has_more(c) && !self.parts.helpers.needs(&c.known)
    }

    /// Makes sure there is a chat for a member of a swarm. If it has `begun` before, there is more of it in OMP.
    pub fn keep_member(&mut self, known: Known, begun: bool) {
        if self.chat_mut(&known.id).is_none() {
            self.keep(Chat { known, unread: begun, ..Default::default() });
        }
    }

    /// The menu of a chat in the sidebar.
    pub fn chat_rows(&self, id: String, rows: Rows) -> Rows {
        let Some(known) = self.saved.chats.iter().find(|c| c.id == id).cloned() else { return rows };
        let named = known.clone();
        let open = self.page == Page::Chat && self.current == id;
        let rows = if open { rows } else { rows.add("Open chat", move |this, window, cx| this.open_chat(known.clone(), window, cx)) };
        let (pin, name) = (id.clone(), named.clone());
        let rows = rows
            .add(if named.pinned { "Do not keep at the top" } else { "Keep at the top" }, move |this, window, cx| this.pin_chat(&pin, !named.pinned, window, cx))
            .add("Rename…", move |this, window, cx| this.name_chat(&name, window, cx))
            .copy("Copy chat ID", id.clone());
        let rows = features::ALL.iter().filter_map(|f| f.chat_menu).fold(rows, |rows, more| more(self, &id, rows));
        if self.chats.iter().any(|c| c.known.id == id && c.running()) {
            return rows;
        }
        let gone = id.clone();
        let rows = rows.danger("Remove from the list", move |this, _, cx| {
            let id = id.clone();
            let mut about = "Its messages stay in the Vault's history, and OMP keeps the conversation.".to_string();
            if this.chats.iter().any(|c| c.known.id == id && this.wrote(c, cx)) {
                about += " What you wrote but did not send is lost.";
            }
            this.confirm("Remove this chat from the list?", about, "Remove", move |this, window, cx| this.remove_chat(&id, window, cx), cx);
        });
        rows.danger("Delete for good…", move |this, window, cx| this.delete_chat(&gone, window, cx))
    }

    pub(crate) fn remove_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.saved.chats.retain(|c| c.id != id);
        self.chats.retain(|c| c.known.id != id);
        self.save(window, cx);
        self.resume_soon(window, cx);
        if self.current == id {
            let page = self.page;
            self.new_chat(window, cx);
            self.page = page;
        }
    }

    pub fn open_chat(&mut self, known: Known, window: &mut Window, cx: &mut Context<Self>) {
        let id = known.id.clone();
        let new = self.chat_mut(&id).is_none();
        if new {
            self.keep(Chat { known: known.clone(), loading: true, ..Default::default() });
        }
        self.turn_to(id.clone(), window, cx);
        if new {
            self.load(known, window, cx);
        } else {
            self.read_again(&id, window, cx);
        }
        self.show_chat(window, cx);
    }

    /// Asks for the past messages of an open chat once more if they could not be read before.
    pub fn read_again(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id).filter(|c| c.unread && !c.loading && !c.running() && !c.apart()) else { return };
        (chat.unread, chat.loading) = (false, true);
        chat.shut.clear();
        chat.notice.clear();
        let known = chat.known.clone();
        self.load(known, window, cx);
    }

    /// Reads what was said before in the chats that somebody looks at, once the answer is there that began before that, and
    /// what a feature does with that answer.
    pub fn catch_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let watched = self.phone.watched();
        let ids: Vec<_> = self.chats.iter().filter(|c| c.behind() && (c.known.id == self.current || watched.contains(&c.known.id)) && self.works_for(&c.known.id).is_none()).map(|c| c.known.id.clone()).collect();
        ids.iter().for_each(|id| self.read_again(id, window, cx));
    }

    /// Starts OMP for a chat and asks it for what was said before.
    fn load(&mut self, known: Known, window: &mut Window, cx: &mut Context<Self>) {
        let (alone, id, key) = (known.swarm.is_empty(), known.id, known.swarm);
        let key = if alone { id.clone() } else { key };
        // A phone opens chats that are not on screen here. Then it is the one to tell.
        let phone = self.current != id;
        if phone {
            self.shelf_of(key.clone(), cx);
        }
        // To read it, any model will do.
        let model = self.model_of(self.chats.iter().find(|c| c.known.id == id)).or_else(|| self.model_of(None)).unwrap_or(known.model);
        let answer = match self.connect(&id, &model, window, cx) {
            Ok(()) => self.chat_mut(&id).and_then(|c| c.link.as_ref()).map(|l| l.call(json!({ "type": "get_entries" })).1),
            Err(error) => {
                self.chat_mut(&id).into_iter().for_each(|c| c.stays_shut(error.clone()));
                None
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = match answer {
                Some(answer) => answer.await.ok(),
                None => None,
            };
            let large = answer.as_ref().is_some_and(too_large);
            // A long chat with many pictures takes a while to take apart, and to throw away. The window draws meanwhile.
            let read = cx.background_spawn(async move {
                let answer = answer?;
                let all = answer["data"]["entries"].as_array()?;
                let said = history(&way(all, &answer["data"]["leafId"]));
                let last = said.last().and_then(|m| all.iter().find(|e| e["id"] == m.entry.as_str())).map(|e| e["timestamp"].clone());
                Some((said, last))
            });
            let (mut said, when) = read.await.unzip();
            let written = said.as_ref().is_some_and(|s| !s.is_empty());
            // OMP may have ended before it wrote down a refusal, or what was said first or last.
            let last = said.as_ref().and_then(|s| s.last());
            let refused = last.filter(|m| matches!(m.end, End::Unsaved | End::CutOff)).map(|m| json!({ "op": "refused", "chat": key, "prompt": m.prompt.to_string() }));
            let after = last.map(|m| json!({ "prompt": m.prompt.to_string(), "done": m.end == End::Done, "when": when.flatten() }));
            let lost = said.as_ref().filter(|_| alone || after.is_none()).map(|_| json!({ "op": "lost", "chat": key, "after": after }));
            let [refused, lost] = [refused, lost].map(|ask| OptionFuture::from(ask.and_then(|ask| this.update(cx, |this, _| this.history.ask(ask)).ok().flatten())));
            let (refused, lost) = futures::join!(refused, lost);
            if let (Some(Ok(known)), Some(m)) = (refused, said.as_mut().and_then(|s| s.last_mut())) {
                m.judge(&known["data"]);
            }
            let lost = lost.and_then(Result::ok).map(|known| unanswered(&known["data"])).unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                let current = this.current == id;
                let phone = phone && !current;
                let Some(chat) = this.chat_mut(&id) else { return };
                let mut forked = false;
                if let Some(all) = &mut said {
                    match chat.trim(all) {
                        Ok(new) => forked = new,
                        Err(why) => {
                            chat.stays_shut(why);
                            said = None;
                        }
                    }
                }
                (chat.loading, chat.unread, chat.written) = (false, said.is_none(), written);
                let here = chat.messages.len();
                match said {
                    Some(said) => chat.messages = joined(said, std::mem::take(&mut chat.messages), lost),
                    // The page says why.
                    None if chat.shut.is_empty() => chat.stays_shut(if large { TOO_LARGE } else { "OMP could not open this chat again." }.into()),
                    None => {}
                }
                let more = chat.messages.len() - here;
                if chat.whole() {
                    this.done_moved(&id, more, window, cx);
                }
                this.resume_fill(&id, window, cx);
                if forked {
                    this.forked(&id, window, cx);
                }
                if current {
                    this.show_messages(cx);
                    this.reach(window, cx);
                    this.seen(window, cx);
                    this.on_screen(window, cx);
                }
                this.recall(&id, cx);
                // What an agent said is only read again, and OMP comes back for the next message. A swarm has many of them.
                let over = !current && this.chats.iter().any(|c| c.known.id == id && !c.known.own() && !this.in_swarm(c) && !c.running());
                match this.chat_mut(&id) {
                    Some(chat) if over => chat.rest(),
                    _ => this.ask_mind(&id, cx),
                }
                this.send_from_box_now(&id, phone, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn show_messages(&mut self, cx: &mut Context<Self>) {
        let count = self.chat().map_or(0, |c| c.messages.len());
        self.scroller.update(cx, |s, cx| s.reset(count, cx));
    }

    /// The model the next message of the chat on screen goes to.
    pub fn choose_model(&mut self, model: String, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current.clone();
        self.set_model(&id, model);
        // It has to be there again after a restart, or an old one on a key would come back.
        self.note(&id, window, cx);
    }

    /// Has another model answer in this chat from its next message on.
    pub fn set_model(&mut self, id: &str, model: String) {
        let keyed = self.state.snapshot.on_plan(&model) != model;
        if let Some(chat) = self.chat_mut(id) {
            (chat.known.model, chat.known.keyed) = (model, keyed);
        }
    }

    /// OMP is started again with it for the next message, and picks the chat up where it was.
    fn choose_mode(&mut self, id: &str, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id).filter(|c| !c.running() && !c.loading && !c.shortening && c.known.mode != mode) else { return };
        chat.set_mode(mode);
        let swarm = chat.known.swarm.clone();
        if !self.note(id, window, cx) && !swarm.is_empty() {
            self.keep_member_mode(&swarm, mode, window, cx);
        }
        cx.notify();
    }

    /// Whether "Plan first" can be switched in a chat now.
    pub fn ahead_may(&self, id: &str, on: bool) -> Result<(), String> {
        let chat = self.shown_chat(id)?;
        self.at_rest(chat)?;
        match () {
            _ if on && !ahead::can(&chat.known) => Err(ahead::CHIEF.into()),
            _ if on && self.works_for(id).is_some() => Err(ahead::BUSY.into()),
            _ => Ok(()),
        }
    }

    /// Whether a chat shows a plan before it changes anything. OMP is started again for it, as for another access.
    pub fn ahead_set(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.ahead_may(id, on)?;
        let chat = self.chat_mut(id).ok_or(GONE)?;
        if chat.known.plans != on {
            chat.known.plans = on;
            // OMP may close in peace, but what an earlier answer left running beside it would go on changing things as long.
            chat.link.take_if(|_| on).into_iter().for_each(Link::end);
            chat.rest();
            self.note(id, window, cx);
        }
        self.remeasure_last(id, cx);
        cx.notify();
        Ok(())
    }

    /// Whether the model of a chat may use the computer. OMP is started again for it.
    pub fn computer_set(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let chat = self.shown_chat(id)?;
        self.at_rest(chat)?;
        if on && !crate::computer::can(&chat.known) {
            return Err("This chat cannot use the computer, because it only reads or is not your own.".into());
        }
        let chat = self.chat_mut(id).ok_or(GONE)?;
        if chat.known.computer != on {
            chat.known.computer = on;
            chat.rest();
            self.note(id, window, cx);
        }
        cx.notify();
        Ok(())
    }

    /// Writes down what changed about an open chat, if it is in the list.
    fn note(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(known) = self.chat_mut(id).map(|c| c.known.clone()) else { return false };
        let Some(saved) = self.saved.chats.iter_mut().find(|c| c.id == id) else { return false };
        *saved = known;
        self.save(window, cx);
        true
    }

    /// Says how something in a chat ended. A phone reads it in the chat; here it is only said if no `phone` asked for it.
    fn report(&mut self, id: &str, phone: bool, said: Result<&str, String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat_mut(id) {
            chat.notice = said.as_ref().map_or_else(String::clone, |text| text.to_string());
        }
        match said {
            _ if phone => cx.notify(),
            Ok(text) => self.say(text.to_string(), window, cx),
            Err(error) => self.fail(error, window, cx),
        }
    }

    fn show_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !(self.agent_side() || self.saved.beside && crate::beside::fits(Room::now())) {
            self.page = Page::Chat;
        }
        self.sync_picker(window, cx);
        self.seen(window, cx);
        self.show_messages(cx);
        self.input.update(cx, |input, cx| input.focus(window, cx));
        self.on_screen(window, cx);
        cx.notify();
    }

    fn on_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current.clone();
        self.happened(Event::Shown { chat: &id }, window, cx);
    }

    /// Makes sure the chat has a running OMP.
    fn connect(&mut self, id: &str, model: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let provider = |model: &str| model.split('/').next().unwrap_or_default().to_string();
        let Some(known) = self.chats.iter().find(|c| c.known.id == id).map(|c| &c.known) else { return Ok(()) };
        // Those that are left out are not there for it. Whoever picks a model of one has OMP start again with it.
        let left = self.state.snapshot.left_out(&provider(model), known.takes_named());
        let all: Vec<_> = self.state.snapshot.accounts().into_iter().map(|a| a.provider).collect();
        let Some(chat) = self.chat_mut(id) else { return Ok(()) };
        let known = provider(&chat.model) == provider(model) || chat.accounts.contains(&provider(model));
        if chat.link.is_some() && (known || chat.running() || chat.loading || chat.shortening) {
            // OMP runs, but it can do nothing in a folder that is away.
            if !folders::there(chat.known.place()) {
                let folder = folders::look(chat.known.place());
                chat.folder = Some(folder);
                if folder != folders::Is::There {
                    return Err(folder.why(chat.known.place()));
                }
            }
            return Ok(());
        }
        chat.rest();
        let folder = folders::look(chat.known.place());
        chat.folder = Some(folder);
        if folder != folders::Is::There {
            return Err(folder.why(chat.known.place()));
        }
        chat.leaving.take().into_iter().for_each(Leaving::hurry);
        let (link, events) = omp::start(&chat.known, chat.source.as_ref().map(|s| s.chat.as_str()), model, &left, features::tools(&chat.known))?;
        chat.link = Some(link);
        let named = hub::omp().and_then(|omp| omp::named(&omp, &left).ok()).unwrap_or_default();
        let accounts = all.into_iter().filter(|id| named.contains(id) || !left.has(id)).collect();
        (chat.model, chat.switched, chat.accounts) = (model.into(), None, accounts);
        chat.run += 1;
        let run = chat.run;
        self.listen(id.into(), run, events, window, cx);
        Ok(())
    }

    fn listen(&self, id: String, run: usize, mut events: mpsc::UnboundedReceiver<Value>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(first) = events.next().await {
                // Words arrive faster than frames, so all that are here share one.
                let mut batch = vec![first];
                while let Some(Some(event)) = events.next().now_or_never() {
                    batch.push(event);
                }
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.chat_mut(&id).is_none_or(|c| c.run != run || c.link.is_none()) {
                        return;
                    }
                    for event in &batch {
                        if let (Some(list), Some(chat)) = (omp::listed(event), this.chat_mut(&id)) {
                            if let (Some(new), Some(m)) = (list::begun(&chat.todo, &list), chat.messages.last_mut().filter(|m| m.end == End::Running)) {
                                m.notes.push(new.into());
                            }
                            chat.todo = list;
                        }
                        if let Some(heard) = omp::hear(event) {
                            this.hear(&id, heard, window, cx);
                        }
                        this.happened(Event::Frame { chat: &id, raw: event }, window, cx);
                    }
                    this.update(&id, window, cx);
                });
            }
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(chat) = this.chat_mut(&id).filter(|c| c.run == run && c.link.is_some()) else { return };
                let why = complaint(&id);
                if chat.loading || chat.unread && chat.messages.is_empty() {
                    // This says more than that it could not be opened.
                    chat.stays_shut(["OMP ended while it opened this chat.", why.as_deref().unwrap_or_default()].join("\n").trim_end().into());
                }
                (chat.link, chat.shortening, chat.making) = (None, false, None);
                chat.next.take_back();
                chat.finish(End::CutOff, why);
                chat.aside.iter_mut().for_each(side::Aside::cut);
                this.give_words_back(&id, window, cx);
                this.update(&id, window, cx);
            });
        })
        .detach();
    }

    pub fn remeasure_last(&mut self, id: &str, cx: &mut Context<Self>) {
        let count = self.chat().map_or(0, |c| c.messages.len());
        if self.current == id && count > 0 {
            self.scroller.update(cx, |s, cx| s.remeasure_items(count - 1..count, cx));
        }
    }

    fn hear(&mut self, id: &str, mut heard: Heard, window: &mut Window, cx: &mut Context<Self>) {
        if let Heard::Ask(ask) = &mut heard {
            ask.chat = id.into();
        }
        let sheet = match &heard {
            Heard::Ask(ask) if !ask.form.fields.is_empty() => Some((ask.id.clone(), Sheet::new(ask, window, cx))),
            Heard::Unask(id) => {
                self.sheets.remove(id);
                None
            }
            _ => None,
        };
        self.sheets.extend(sheet);
        if let Heard::Look { id: call, name, args } = heard {
            return match features::tool(&name) {
                Some(tool) => (tool.run)(self, Call { chat: id.into(), id: call }, &args, window, cx),
                None => self.look(id, call, &name, &args, cx),
            };
        }
        if let Heard::Said(text) = heard {
            return self.arrived(id, &text, window, cx);
        }
        if heard == Heard::Turn {
            return self.hold_back(id, window, cx);
        }
        if heard == Heard::Next {
            self.taken(id, None, cx);
        }
        if matches!(heard, Heard::Tokens { fault: None, .. }) {
            self.member_read(id, window, cx);
        }
        let beside = matches!(heard, Heard::Tokens { .. }) && self.parts.helpers.beside(id);
        let Some(chat) = self.chat_mut(id) else { return };
        match &heard {
            Heard::Next => chat.asked = true,
            Heard::Tokens { .. } => chat.asked = false,
            _ => {}
        }
        if heard == Heard::Shortens {
            chat.shortening = true;
            return;
        }
        if let Heard::Shortened(done) = heard {
            chat.shortened();
            // The summary has the words, but not what came along with them.
            if let Some(known) = done.then(|| chat.known.clone()) {
                self.given_back(&known);
            }
            return;
        }
        if let Heard::Aside(text) = &heard {
            return chat.aside.iter_mut().for_each(|a| a.grow(text));
        }
        if let Heard::AsideIs(record) = &heard {
            chat.aside.iter_mut().for_each(|a| a.follow(record));
            return self.give_words_back(id, window, cx);
        }
        if let Heard::Done { id, status, settled, error, code } = heard {
            if chat.prompt.as_ref() == Some(&id) {
                if status == "completed" && !settled {
                    chat.lingers = true;
                    return;
                }
                let end = match status.as_str() {
                    "completed" => End::Done,
                    "aborted" => End::Stopped,
                    _ => End::Failed,
                };
                chat.over(end, error, code);
            }
            return;
        }
        if heard == Heard::Settled {
            return chat.settled();
        }
        let Some(m) = chat.messages.last_mut().filter(|m| m.end == End::Running) else {
            match (&heard, &chat.link) {
                // Nothing is on screen to answer it at, and OMP would wait for ever.
                (Heard::Ask(ask), Some(link)) => link.send(&omp::answer(ask, None)),
                // An agent that was stopped woke the model, unless it was a message that came just after the end.
                (Heard::Awake, Some(link)) if chat.next.given.is_empty() && chat.next.leaving.is_empty() => link.send(&json!({ "id": "stop", "type": "abort" })),
                _ => {}
            }
            return;
        };
        match heard {
            Heard::Text(text) => m.reply += &text,
            Heard::Next => {
                split(&mut m.reply);
                m.last = m.reply.len();
            }
            Heard::Thinking => split(&mut m.thoughts),
            Heard::Thought(more) => m.thoughts += &more,
            Heard::Awake | Heard::Turn | Heard::Settled | Heard::Said(_) | Heard::Shortens | Heard::Shortened(_) | Heard::Aside(_) | Heard::AsideIs(_) | Heard::Done { .. } | Heard::Look { .. } => {}
            Heard::Tool { id: call, title, says, args } => {
                let step = ran::told::Step::begun(title.split(' ').next().unwrap_or_default(), &args, m.reply.len());
                m.tools.push(Tool { id: call, title, says, args, state: ToolState::Running, said: String::new(), step });
                self.hand_soon(id, false, window, cx);
            }
            Heard::ToolDone { id, failed, said } => {
                if let Some(tool) = m.tools.iter_mut().find(|t| t.id == id) {
                    tool.state = if failed { ToolState::Failed } else { ToolState::Done };
                    (tool.args, tool.said) = (Value::Null, said);
                }
            }
            Heard::Ask(mut ask) => {
                if ask.kind == Kind::Approval {
                    match m.tools.iter().find(|t| t.id == ask.call) {
                        Some(tool) => ask.text += &omp::unsaid(&tool.args, &ask.text),
                        None => ask.text += "\n\nThis comes from code the model runs. What it would change is not all shown here.",
                    }
                }
                if matches!(ask.kind, Kind::Approval | Kind::YesNo) {
                    ask.text = omp::plain(&ask.text);
                    if ask.kind == Kind::Approval && m.tools.iter().any(|t| t.id == ask.call && t.title.starts_with("lsp")) {
                        ask.text += "\n\nThis starts a language server. Some run code of the folder, such as its build scripts.";
                    }
                    if ask.text.contains("$$") && (!crate::jobs::local(Path::new(chat.known.place())) || Path::new(chat.known.place()).join(".omp/secrets.yml").exists()) {
                        ask.text += "\n\nCareful: $$…$$ stands for words that OMP hides. This folder may have its own list of them, so it can be any command.";
                    }
                }
                if let (Mode::Read, Kind::Approval, Some(link)) = (chat.known.may(), ask.kind, &chat.link) {
                    link.send(&omp::answer(&ask, None));
                    m.notes.push(if chat.known.plans { ahead::REFUSED } else { "Refused, because this chat is read only." }.into());
                    return;
                }
                if let Some(choice) = features::ALL.iter().filter_map(|f| f.asked).find_map(|answer| answer(self, id, &ask)) {
                    if let Some(link) = self.chat_mut(id).and_then(|c| c.link.as_ref()) {
                        link.send(&omp::answer(&ask, Some(&choice)));
                    }
                    return;
                }
                if !features::ALL.iter().filter_map(|f| f.takes).any(|take| take(self, &ask, window, cx)) {
                    self.put(ask, window, cx);
                }
                return;
            }
            Heard::Unask(id) => m.asks.retain(|a| a.id != id),
            Heard::Note(text) => m.notes.push(text.into()),
            Heard::Tokens { model, input, cached, output, fault, code } => {
                m.fault = fault.as_ref().map(|f| (f["said"].as_str().map(without_request).unwrap_or_default(), code));
                m.stopped |= fault.as_ref().is_some_and(|f| matches!(f["kind"].as_str(), Some("refusal" | "sensitive")) || f["said"].as_str().is_some_and(again::refused));
                m.faults.extend(fault);
                // OMP keeps a refusal apart, which alone makes no file.
                chat.written |= !m.stopped;
                m.model = model.into();
                m.tokens = (m.tokens.0 + input, m.tokens.1 + cached, m.tokens.2 + output);
                chat.give_up(beside);
                self.hand_soon(id, false, window, cx);
            }
        }
    }

    /// OMP has the message that is being answered in the conversation now, in these words if it says so, at the place where
    /// the chat goes on. One that is not sent yet is not meant: an agent of an earlier answer can wake the model too.
    fn taken(&mut self, id: &str, words: Option<&str>, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id).filter(|c| c.prompt.as_ref().is_some_and(|p| !p.starts_with(PENDING))) else { return };
        let Some(m) = chat.messages.last_mut().filter(|m| m.end == End::Running) else { return };
        if let Some(words) = words {
            m.knew = crate::knew::records(words);
        }
        m.taken = words.map(|w| history::said(w).into()).or(m.taken.take()).or(Some(m.prompt.clone()));
        if chat.back.take().is_some() {
            chat.known.cut.clear();
            self.saved.chats.iter_mut().filter(|c| c.id == id).for_each(|c| c.cut.clear());
            self.ask_mind(id, cx);
        }
    }

    /// Shows the person a question of a chat.
    pub fn put(&mut self, mut ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        self.permit_each(&mut ask);
        let id = ask.chat.clone();
        let Some(m) = self.chat_mut(&id).and_then(|c| c.messages.last_mut()).filter(|m| m.end == End::Running) else { return };
        m.asks.push(ask);
        self.chat_news(&id, News::Asks, window, cx);
        self.happened(Event::Asks { chat: &id }, window, cx);
        self.update(&id, window, cx);
    }

    /// Lets the model search the history.
    fn look(&self, id: &str, call: String, name: &str, args: &Value, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.iter().find(|c| c.known.id == id) else { return };
        let (id, found) = (id.to_string(), self.look_up(&chat.known.project, name, args));
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, _| if let Some(link) = this.chat_mut(&id).and_then(|c| c.link.as_ref()) { link.send(&history::result(&call, found.as_ref())) });
        })
        .detach();
    }

    /// Saves the answers that ended, and shows what is new in a chat.
    fn update(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ended = |c: &mut Chat| c.messages.iter_mut().enumerate().filter_map(|(at, m)| m.ended(&c.known, at)).collect();
        let ended: Vec<_> = self.chat_mut(id).map(ended).unwrap_or_default();
        let (over, turn) = (!ended.is_empty(), ended.last().map(|e| e.turn).filter(|turn| *turn > 0));
        if over {
            self.ask_mind(id, cx);
        }
        for end in ended {
            let (turn, status) = (end.turn, end.status);
            if turn > 0 {
                self.finish_turn(end, window, cx);
            }
            self.happened(Event::Ended { chat: id, turn, status }, window, cx);
        }
        self.compare(id, cx);
        self.remeasure_last(id, cx);
        // Of an answer that OMP went on with on another model nobody knows which one it speaks of.
        let model = |c: &Chat| c.messages.last().filter(|m| !m.notes.iter().any(|n| n.starts_with("OMP switched"))).map(|m| (m.model.to_string(), m.end == End::Done));
        let heard = self.chat_mut(id).filter(|c| over && !c.running()).and_then(|c| Some((model(c)?, c.outcome()?)));
        if let Some(((model, done), out)) = heard {
            self.spent_heard(&model, (!done).then_some(out.fault), out.until);
        }
        self.member_heard(id, turn, window, cx);
        self.send_waiting(id, window, cx);
        // With the next message on its way there is nothing to come back for.
        if let Some(chat) = self.chat_mut(id).filter(|c| over && !c.running()) {
            match chat.messages.last().map(|m| m.end) {
                Some(End::Done) => self.chat_news(id, News::Done, window, cx),
                Some(End::Failed | End::CutOff) => self.chat_news(id, News::Failed, window, cx),
                _ => {}
            }
        }
        // Its program is not needed until somebody writes to it again.
        let away = self.current != id;
        let idle = |c: &&mut Chat| c.told_no() || away && over && c.known.hidden;
        if let Some(chat) = self.chat_mut(id).filter(idle).filter(|c| !c.running() && !c.unsent()) {
            chat.rest();
        }
        cx.notify();
    }

    /// The history knows a delivery by this number now, or could not save it. If its message was taken back meanwhile, nobody
    /// else says there that it is over.
    fn begun(&mut self, known: &Known, mark: &str, turn: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let m = self.chat_mut(&known.id).and_then(|c| c.messages.iter_mut().find(|m| m.mark == mark));
        match (m, turn) {
            (Some(m), _) => (m.turn, m.owed) = (turn, true),
            (None, Some(turn)) => self.finish_turn(Ended { model: known.model.clone(), ..Ended::new(turn, "stopped", known, usize::MAX) }, window, cx),
            (None, None) => {}
        }
        // It may have been stopped by now.
        self.update(&known.id, window, cx);
    }

    /// Sends a message of the person's to a chat, which the list of chats then shows first.
    fn post(&mut self, id: &str, words: Words, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let chat = self.chats.iter().find(|c| c.known.id == id);
        let model = self.model_of(chat).ok_or(self.no_model())?;
        self.apikeys_allowed(&model)?;
        self.seen_by(&model, &words.pictures)?;
        let effort = chat.and_then(|c| c.known.effort.level(&c.levels));
        let about = words.about();
        // Before anything of it shows.
        self.worded(&words.text)?;
        let words = self.goto_sent(id, words, cx)?;
        self.hand(id, &model, Say { about: about.clone(), text: words.text, effort, pictures: words.pictures }, words.foreign, window, cx)?;
        let here = self.current == id;
        let Some(chat) = self.chat_mut(id) else { return Ok(()) };
        chat.notice.clear();
        // OMP is there, so what was said before is read once more after this answer.
        chat.shut.clear();
        if chat.known.title.is_empty() {
            chat.known.title = quote::own(&about).lines().next().unwrap_or_default().chars().take(60).collect();
        }
        let known = chat.known.clone();
        if here {
            window.clear_notifications(cx);
        }
        if known.swarm.is_empty() {
            self.saved.touch(known);
        }
        self.save(window, cx);
        self.happened(Event::Sent { chat: id }, window, cx);
        Ok(())
    }

    /// Whether this model can see the pictures of a message; each way to send one asks here. OMP would leave them out without a word.
    fn seen_by(&self, model: &str, pictures: &[Arc<Image>]) -> Result<(), String> {
        let blind = !pictures.is_empty() && !self.state.snapshot.sees(model);
        if blind { Err(format!("{} cannot see pictures. Pick another model, or take the picture out.", told::short(model))) } else { Ok(()) }
    }

    /// Sends a message of a swarm's to a chat, whose answer shows up there.
    pub fn tell(&mut self, id: &str, model: &str, say: Say, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        // OMP takes no second prompt while it answers, and the first answer would be lost with it.
        if self.chats.iter().any(|c| c.known.id == id && c.running()) {
            return Err("This chat is still at work.".into());
        }
        self.chats.iter().find(|c| c.known.id == id).map_or(Ok(()), Chat::may_put)?;
        self.hand(id, model, say, true, window, cx)?;
        // Nor is it taken for the person's own after a restart.
        self.note(id, window, cx);
        Ok(())
    }

    fn hand(&mut self, id: &str, model: &str, say: Say, foreign: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        // The messages that are on their way would take the place of this one.
        if self.chats.iter().any(|c| c.known.id == id && c.loading) {
            return Err(told::OPENING.into());
        }
        self.connect(id, model, window, cx)?;
        let chat = self.chat_mut(id).ok_or(GONE)?;
        chat.known.foreign = foreign;
        let prompt = if say.text.is_empty() { SharedString::default() } else { say.about.clone().into() };
        chat.messages.push(Message { prompt, whole: history::whole(&say.text), foreign, pictures: say.pictures.clone(), ..Default::default() });
        self.show_new(id, cx);
        self.deliver(id, model, say, false, window, cx)
    }

    /// Makes room on screen for a message that was added.
    fn show_new(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.current == id {
            let holds = self.trail_holds();
            self.scroller.update(cx, |s, cx| {
                s.append(1, cx);
                if !holds {
                    s.scroll_to_end(cx);
                }
            });
        }
    }

    /// Has a chat's OMP use this model from now on, and says in time why it does not.
    fn switch(&mut self, id: &str, model: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<Switched, String> {
        // Whatever is asked goes through here.
        self.apikeys_allowed(model)?;
        // It does not know an account that came after it.
        self.connect(id, model, window, cx)?;
        let chat = self.chat_mut(id).ok_or(GONE)?;
        if !asks(chat.running(), &chat.model, model)? {
            // It may still be at that, for something that was asked just before.
            return Ok(chat.switched.clone().unwrap_or_else(|| gpui_kit::Task::ready(None).shared()));
        }
        let (provider, name) = model.split_once('/').unwrap_or((model, ""));
        let answer = chat.link.as_ref().ok_or(GONE)?.call(json!({ "type": "set_model", "provider": provider, "modelId": name })).1;
        chat.model = model.into();
        let (own, wanted) = (id.to_string(), model.to_string());
        let switched = cx.spawn(async move |this, cx| {
            // Without an answer OMP is gone, and that is told by itself.
            let why = answer.await.ok().as_ref().and_then(denied)?;
            // It has to be told again.
            let _ = this.update(cx, |this, _| this.chat_mut(&own).filter(|c| c.model == wanted).into_iter().for_each(|c| c.model.clear()));
            Some(why)
        });
        let switched = switched.shared();
        self.chat_mut(id).into_iter().for_each(|c| c.switched = Some(switched.clone()));
        Ok(switched)
    }

    /// Gives OMP what the last message on screen says. With `again` OMP has it already, and goes on from where it failed.
    fn deliver(&mut self, id: &str, model: &str, say: Say, again: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let worded = if again { String::new() } else { self.worded(&say.text)? };
        let switched = self.switch(id, model, window, cx)?;
        let chat = self.chat_mut(id).ok_or(GONE)?;
        let mark = mark();
        let m = chat.messages.last_mut().ok_or(GONE)?;
        (m.mark, m.model) = (mark.clone(), model.to_string().into());
        chat.prompt = Some(mark.clone());
        chat.known.model = model.into();
        // What came along with the messages that are left out may come along again, and so may what came with one that OMP
        // lost. In a chat that nobody has read, nothing says that it did.
        let anew = chat.apart() || !again && !chat.messages.last().is_some_and(Message::heard) && !chat.written && !chat.unread;
        let known = chat.known.clone();
        let follows = chat.follows(chat.messages.len() - 1).filter(|_| !again).map(Into::into);
        if anew {
            self.given_back(&known);
        }
        // OMP's own commands go out without it.
        let tells_old = follows.is_some() && !say.about.starts_with('/');
        // What belongs to the message went along the first time.
        let begun = self.begin_turn(&known, model, &say.about, !again, follows);
        let copied = self.copy_before(&known, cx);
        let theirs = if known.foreign { String::new() } else { history::said(&say.text) };
        let brought = self.brings(&known, if again || worded.starts_with('/') { "" } else { &theirs });
        let back = self.step_back(id, cx);
        let (id, model) = (id.to_string(), model.to_string());
        cx.spawn_in(window, async move |this, cx| {
            let (back, switched, begun, copied, brought) = futures::join!(back, switched, begun, copied, brought);
            let wrong = back.or(switched).or(brought.as_ref().err().cloned());
            let sent = this.update_in(cx, |this, window, cx| {
                let begun = this.saved_now(begun, window, cx);
                // Whatever went wrong, the history has the message by now and has to hear how it ended.
                this.begun(&known, &mark, begun.as_ref().map(|b| b.turn), window, cx);
                let chat = this.chat_mut(&id).filter(|c| c.prompt.as_ref() == Some(&mark))?;
                let at = chat.delivered(&mark)?;
                if wrong.is_some() {
                    this.end(&id, End::Failed, wrong, window, cx);
                    return None;
                }
                chat.copied(at, copied);
                if let Some(begun) = begun.as_ref().filter(|_| tells_old) {
                    chat.messages[at].record = history::goes_on(&begun.before);
                    // The old chat is not there any more.
                    if !chat.messages[at].record {
                        chat.known.follows.clear();
                    }
                }
                let before = || begun.map_or(String::new(), |b| b.before) + &this.put_back_news(&id, &worded, cx);
                let text = if again { "/retry".into() } else { recipes::safe(&before(), &worded, &brought.unwrap_or_default(), &theirs, Path::new(known.place())) };
                let chat = this.chat_mut(&id)?;
                let link = chat.link.as_ref()?;
                if let Some(level) = say.effort {
                    link.send(&json!({ "id": "think", "type": "set_thinking_level", "level": level }));
                }
                this.tell_fast(&id, cx);
                let link = this.chat_mut(&id)?.link.as_ref()?;
                let mut ask = json!({ "type": "prompt", "message": text });
                if !again && !say.pictures.is_empty() {
                    ask["images"] = pictures::parts(&say.pictures).into();
                }
                let (prompt, answer) = link.call(ask);
                this.chat_mut(&id)?.prompt = Some(prompt);
                cx.notify();
                Some(answer)
            });
            let tells = !again && !worded.starts_with('/');
            let Ok(Some(answer)) = sent else {
                let _ = this.update(cx, |this, _| if tells { this.given_back(&known) });
                return;
            };
            let Ok(answer) = answer.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let (wrong, unheard) = (denied(&answer), answer["data"]["agentInvoked"] == false);
                // Without the message, what came along with it is not in OMP's conversation either.
                if tells && (wrong.is_some() || unheard) || again && unheard {
                    this.given_back(&known);
                }
                match wrong {
                    Some(error) => this.end(&id, End::Failed, Some(error), window, cx),
                    // The message never got that far, so there is nothing to go on from.
                    None if unheard && again => {
                        if let Err(error) = this.deliver(&id, &model, say, false, window, cx) {
                            this.end(&id, End::Failed, Some(error), window, cx);
                        }
                    }
                    None if unheard => this.end(&id, End::Done, None, window, cx),
                    None if tells => this.chat_mut(&id).into_iter().for_each(|c| c.untold.clear()),
                    None => {}
                }
            });
        })
        .detach();
        cx.notify();
        Ok(())
    }

    fn end(&mut self, id: &str, end: End, error: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat_mut(id) {
            chat.finish(end, error);
        }
        self.update(id, window, cx);
    }

    /// Ends every answer at once and saves what there is of it.
    pub fn stop_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_squads(window, cx);
        let ids: Vec<_> = self.chats.iter().filter(|c| c.running()).map(|c| c.known.id.clone()).collect();
        for id in ids {
            self.stop(id.clone(), window, cx);
            self.end(&id, End::Stopped, None, window, cx);
        }
    }

    /// Ends an answer that OMP does not end by itself, and its program with it.
    pub fn cut(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.end(id, End::Stopped, None, window, cx);
        if let Some(chat) = self.chat_mut(id) {
            chat.rest();
        }
    }

    /// Ends the answer, and the agents it started, which OMP would leave running.
    pub fn stop(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(said) = self.chat_mut(&id).and_then(Chat::stop_shortening) {
            self.report(&id, false, Ok(said), window, cx);
            return self.lose_commands(&id, window, cx);
        }
        let Some(chat) = self.chat_mut(&id).filter(|c| c.running()) else { return };
        // Also if the answer is done before OMP hears of this.
        chat.next.hold();
        if chat.prompt.as_ref().is_some_and(|p| p.starts_with(PENDING)) {
            // OMP does not have the prompt yet, so it never gets it.
            return self.end(&id, End::Stopped, None, window, cx);
        }
        // Open questions first, so that nothing can still be allowed.
        if let (Some(link), Some(m)) = (&chat.link, chat.messages.last_mut()) {
            m.asks.drain(..).for_each(|ask| link.send(&omp::answer(&ask, None)));
        }
        if chat.lingers {
            // OMP already ended this answer, so it will not do it again.
            chat.finish(End::Stopped, None);
        }
        if chat.link.is_some() {
            let (back, id) = (self.withdraw(&id), id.clone());
            cx.spawn_in(window, async move |this, cx| {
                let back = OptionFuture::from(back).await.unwrap_or_default();
                let Ok(Some((over, agents))) = this.update(cx, |this, _| {
                    let chat = this.chat_mut(&id)?;
                    chat.next.returned(&back);
                    let link = chat.link.as_ref()?;
                    // Only so does OMP let go of a message that it has taken up and not put into the answer yet.
                    let over = link.call(json!({ "type": if chat.next.leaving.is_empty() { "abort" } else { "abort_and_restore_queue" } })).1;
                    Some((over, link.call(json!({ "type": "get_subagents" })).1))
                }) else { return };
                let (_, agents) = futures::join!(over, agents);
                let _ = this.update_in(cx, |this, window, cx| {
                    if let Some(chat) = this.chat_mut(&id) {
                        chat.next.left_over();
                        chat.next.hold_over();
                    }
                    // Nothing goes out after a Stop, but the line over the box says that they are on hold.
                    this.send_waiting(&id, window, cx);
                    cx.notify();
                });
                let Ok(answer) = agents else { return };
                let _ = this.update(cx, |this, _| {
                    let Some(link) = this.chat_mut(&id).and_then(|c| c.link.as_ref()) else { return };
                    for agent in answer["data"]["subagents"].as_array().into_iter().flatten() {
                        link.send(&json!({ "id": "stop-agent", "type": "cancel_subagent", "subagentId": agent["id"] }));
                    }
                });
            })
            .detach();
        }
        self.update(&id, window, cx);
    }

    pub fn answer(&mut self, ask: &Ask, choice: Option<&str>, cx: &mut Context<Self>) {
        self.reply(ask, &omp::answer(ask, choice), cx);
    }

    /// Answers a question, once.
    pub fn reply(&mut self, ask: &Ask, reply: &Value, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(&ask.chat) else { return };
        let Some(m) = chat.messages.last_mut() else { return };
        let before = m.asks.len();
        m.asks.retain(|a| a.id != ask.id);
        let open = m.asks.len() < before;
        if let Some(link) = chat.link.as_ref().filter(|_| open) {
            link.send(reply);
        }
        if open {
            features::ALL.iter().filter_map(|f| f.answered).for_each(|hear| hear(self, ask, reply["value"].as_str(), cx));
        }
        self.sheets.remove(&ask.id);
        self.remeasure_last(&ask.chat, cx);
        self.show_activity(&ask.chat);
        cx.notify();
    }

    /// The refusals in the chats that are open, to change what is said about them.
    pub fn refused_here(&mut self) -> impl Iterator<Item = &mut Refused> {
        self.chats.iter_mut().flat_map(|c| &mut c.messages).filter_map(|m| m.refused.as_mut())
    }

    /// The history found that an answer was a refusal.
    pub fn was_refused(&mut self, turn: u64, (id, at): &(String, usize), refused: Refused, window: &mut Window, cx: &mut Context<Self>) {
        self.happened(Event::Refused { chat: id, turn, sure: refused.sure, whole: refused.whole() }, window, cx);
        let Some(chat) = self.chat_mut(id) else { return };
        let count = chat.messages.len();
        let Some(m) = chat.messages.get_mut(*at) else { return };
        m.refused = Some(refused);
        if self.current == *id && *at < count {
            self.scroller.update(cx, |s, cx| s.remeasure_items(*at..*at + 1, cx));
        }
    }

    /// What to do about messages that could not be read, as `why_shut` says it.
    fn ways_in(pick: Option<bool>, cx: &Context<Self>) -> Vec<Button> {
        let folder = || button("moved-folder", "Pick the folder").on_click(cx.listener(|this, _, window, cx| this.pick_moved(window, cx)));
        let again = || {
            button("read-again", "Try again").on_click(cx.listener(|this, _, window, cx| {
                let id = this.current.clone();
                this.read_again(&id, window, cx);
                cx.notify();
            }))
        };
        match pick {
            Some(true) => vec![folder().primary(), again().outline()],
            Some(false) => vec![again().primary(), folder().outline()],
            None => vec![again().outline()],
        }
    }

    /// In place of the messages that could not be read: why, and what to do about it.
    fn unreadable(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let (why, pick) = chat.why_shut();
        col()
            .size_full()
            .px_6()
            .items_center()
            .justify_center()
            .gap_2()
            .text_center()
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child("This chat could not be opened"))
            .child(small().max_w(px(560.)).text_size(px(13.)).child(why))
            .child(row().pt_2().gap_2().children(Self::ways_in(pick, cx)))
    }

    /// Above the messages of a chat whose earlier ones are not here.
    fn earlier_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.chat()?;
        let (words, failed) = chat.earlier()?;
        let ways = failed.then(|| row().flex_none().gap_2().children(Self::ways_in(chat.why_shut().1, cx)));
        Some(row().w_full().flex_none().flex_wrap().justify_center().gap_2().px_6().py_1().child(small().min_w_0().child(words)).children(ways))
    }

    /// Lets the person say where the folder of the chat on screen is now. All its chats go along.
    fn pick_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(known) = self.chat().map(|c| c.known.clone()) else { return };
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(to) = paths.first().map(|p| p.display().to_string()) else { return };
            let _ = this.update_in(cx, |this, window, cx| this.folder_moved(known, to, window, cx));
        })
        .detach();
    }

    fn folder_moved(&mut self, known: Known, to: String, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.saved.chats.iter().chain(self.chats.iter().map(|c| &c.known)).filter(|k| k.project == known.project);
        let chats: Vec<_> = all.map(|k| k.called().to_string()).collect::<BTreeSet<_>>().into_iter().collect();
        self.saved.moved(&known.project, &to);
        self.chats.iter_mut().filter(|c| c.known.project == known.project).for_each(|c| c.known.project = to.clone());
        self.save(window, cx);
        self.history_moved(&known.project, &to, &chats, window, cx);
        self.jobs_moved(&known.project, &to, window, cx);
        self.parts.ran.moved(&known.project, &to);
        self.chief_moved(&known.project, &to, window, cx);
        self.squads_moved(&known.project, &to, window, cx);
        self.open_anywhere(Known { project: to, ..known }, window, cx);
    }

    pub fn chat_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.current.clone();
        self.chat_mut(&id).and_then(|c| c.aside.as_mut()).filter(|a| !a.busy).into_iter().for_each(|a| a.unseen = false);
        let middle = || col().size_full().px_6().items_center().justify_center().gap_2().text_center();
        let title = |text: String| div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(text);
        let Some(project) = self.chat().map(|c| c.known.project.clone()).filter(|p| !p.is_empty()) else {
            return middle()
                .child(title("Pick a folder to work in".into()))
                .child(small().text_size(px(13.)).child("Models read and change files there. They ask you before each change, unless you choose otherwise."))
                .child(div().pt_2().child(button("first-folder", "Open folder").primary().on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx)))))
                .into_any_element();
        };
        let body = match self.chat() {
            Some(c) if c.loading && c.messages.is_empty() => middle().child(Spinner::new().color(rgb(LIGHT).into())).child(small().child("Opening the chat")).into_any_element(),
            Some(c) if c.messages.is_empty() && c.unread => self.unreadable(c, cx).into_any_element(),
            Some(c) if c.messages.is_empty() => self.opening(&project, if c.known.plans { ahead::ABOUT } else { c.known.mode.about() }, cx),
            _ => {
                let messages = MessageScroller::new("messages", self.scroller.clone(), cx.processor(|this: &mut Self, i: usize, _, cx| this.message(i, cx)));
                self.quotable(messages, cx)
            }
        };
        let chat = col().flex_1().min_w_0().h_full().children(self.member_bar(cx)).children(self.drawn(|f| f.over_chat, cx)).children(self.earlier_line(cx)).child(div().flex_1().min_h_0().child(body)).child(self.composer(cx));
        div().flex().size_full().child(chat).children(self.drawn(|f| f.beside_chat, cx)).into_any_element()
    }

}

#[cfg(test)]
mod tests {
    use super::{Chat, End, Message, PENDING, Tool, ToolState, WENT_BACK, Words, again, answers, asks, fresh, history, joined, mark, ran, unanswered, way};
    use crate::folders;
    use crate::hub::Snapshot;
    use crate::omp::{self, Ask, Mode};
    use crate::saved::Known;
    use crate::squad::Fault;
    use serde_json::{Value, json};
    use std::time::Instant;

    #[test]
    fn a_chat_keeps_the_model_whose_key_is_off() {
        let account = |id: &str| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "models": [{ "id": id }] }] });
        let mut s: Snapshot = serde_json::from_value(json!({ "providers": { "groq": account("g"), "mistral": account("m") } })).unwrap();
        s.keys = std::sync::Arc::new([("groq".to_string(), serde_json::from_value(json!({ "has": ["typed"] })).unwrap())].into());
        // It says why it cannot answer. No other account steps in, and no key is used.
        assert!(s.off("groq") && !s.choices().contains(&"groq/g".into()));
        assert_eq!((answers(&s, "groq/g", false, ""), answers(&s, "groq/g", true, "")), (Some("groq/g".into()), Some("groq/g".into())));
        // A new chat has no reason to wait for that key.
        assert_eq!(answers(&s, "", false, "groq/g"), Some("mistral/m".into()));
        assert_eq!(answers(&s, "gone/one", false, ""), None);
    }

    #[test]
    fn past_messages_are_grouped_by_question() {
        let messages = [
            json!({ "role": "user", "content": [{ "type": "text", "text": "do it" }] }),
            json!({ "role": "assistant", "model": "m", "stopReason": "toolUse", "usage": { "input": 5, "output": 1 }, "content": [{ "type": "text", "text": "First." }, { "type": "toolCall", "id": "c1", "name": "bash", "arguments": { "command": "ls" } }] }),
            json!({ "role": "toolResult", "toolCallId": "c1", "isError": true, "content": [{ "type": "text", "text": "no such folder" }] }),
            json!({ "role": "assistant", "model": "m", "stopReason": "stop", "usage": { "input": 7, "output": 2 }, "content": [{ "type": "text", "text": "Then." }] }),
            json!({ "role": "user", "content": "again" }),
            json!({ "role": "assistant", "model": "m", "stopReason": "aborted", "content": [] }),
        ];
        let entries = messages.map(|m| json!({ "type": "message", "message": m }));
        let seen = history(&entries.iter().collect::<Vec<_>>());
        assert_eq!(seen.len(), 2);
        assert_eq!((seen[0].reply.as_str(), seen[0].tokens), ("First.\n\nThen.", (12, 0, 3)));
        assert!(seen[0].tools[0].title == "bash ls" && seen[0].tools[0].said == "no such folder" && seen[0].tools[0].state == ToolState::Failed && seen[0].end == End::Done);
        assert!(seen[1].prompt.as_ref() == "again" && seen[1].end == End::Stopped);
    }

    #[test]
    fn what_a_step_was_for_comes_back_beside_its_title() {
        let call = |id: &str, more: Value| {
            let mut c = json!({ "type": "toolCall", "id": id, "name": "bash", "arguments": { "command": "ls" } });
            more.as_object().unwrap().iter().for_each(|(key, value)| c[key] = value.clone());
            c
        };
        let calls = [call("c1", json!({ "intent": "Looking around", "arguments": { "i": "Looking around.", "command": "ls" } })), call("c2", json!({}))];
        let entries = [json!({ "role": "user", "content": "do it" }), json!({ "role": "assistant", "stopReason": "stop", "content": calls })].map(|m| json!({ "type": "message", "message": m }));
        let seen = history(&entries.iter().collect::<Vec<_>>());
        let tools: Vec<_> = seen[0].tools.iter().map(|t| (t.title.as_str(), t.says.as_str(), t.line())).collect();
        assert_eq!(tools, [("bash ls", "Looking around", "\"Looking around\"".into()), ("bash ls", "", "Running ls".into())]);
        assert_eq!(seen[0].steps(), "2 steps");
    }

    #[test]
    fn a_line_says_what_runs_and_nothing_of_what_waits() {
        let tool = |title: &str, says: &str, state| Tool { id: title.into(), title: title.into(), says: says.into(), args: Value::Null, state, said: String::new(), step: Default::default() };
        let mut m = Message { tools: vec![tool("bash cargo build", "", ToolState::Running), tool("read a.txt", "Reading the note", ToolState::Running)], ..Default::default() };
        assert_eq!(m.steps(), "\"Reading the note\"");
        // OMP starts all calls of a message at once, so a later one can end first.
        m.tools[1].state = ToolState::Failed;
        assert_eq!(m.steps(), "Running cargo build");
        m.asks = vec![Ask { id: "1".into(), chat: String::new(), at: Instant::now(), text: "Allow tool: bash".into(), options: vec![], kind: omp::Kind::Approval, call: "bash cargo build".into(), form: Default::default() }];
        assert_eq!((m.steps().as_str(), m.at().is_none()), ("2 steps, 1 failed", true));
    }

    #[test]
    fn a_step_shows_all_of_its_command() {
        let whole = |command: &str, mark: &str| Tool { id: String::new(), title: omp::title("bash", &json!({ "command": command })) + mark, says: String::new(), args: Value::Null, state: ToolState::Done, said: String::new(), step: ran::told::Step::begun("bash", &json!({ "command": command }), 0) }.whole();
        assert_eq!((whole("ls", ""), whole("\n ls \n", " · allowed by your rule")), ("bash ls".into(), "bash ls · allowed by your rule".into()));
        assert_eq!(whole("# list the notes\r\nrm -rf ../build", " · allowed by your rule"), "bash # list the notes\nrm -rf ../build · allowed by your rule");
        assert_eq!(whole("ls\nrm \u{202E}a", ""), "bash ls\nrm <U+202E>a");
        let (line, long) = ("é".repeat(5000), whole(&format!("ls\n{}", "é".repeat(5000)), ""));
        assert_eq!((whole(&line, ""), long), (format!("bash {line}"), format!("bash ls\n{}…", "é".repeat(999))));
        // A tool without a command has only its title.
        assert_eq!(Tool { id: String::new(), title: "read a.txt".into(), says: String::new(), args: Value::Null, state: ToolState::Done, said: String::new(), step: Default::default() }.whole(), "read a.txt");
    }

    #[test]
    fn results_for_a_chief_are_whole_when_read_again() {
        let told = "Results: Fix it (done)\n\n<swarm>\nFixed in a.rs\n</swarm>";
        let user = |text: String| json!({ "type": "message", "message": { "role": "user", "content": text } });
        let seen = history(&[&user(format!("<past_records note=\"x\">\n[turn:1] a\n</past_records>\n\n{told}")), &user("fix it".into())]);
        assert_eq!((seen[0].prompt.as_ref(), seen[0].whole.as_deref()), ("Results: Fix it (done)", Some(told)));
        assert!(seen[0].has_more() && !seen[1].has_more());
    }

    #[test]
    fn an_answer_that_was_cut_off_does_not_look_finished() {
        let user = json!({ "role": "user", "content": "do it" });
        let calls = json!({ "role": "assistant", "stopReason": "toolUse", "content": [{ "type": "toolCall", "id": "c1", "name": "bash" }, { "type": "toolCall", "id": "c2", "name": "bash" }] });
        let result = json!({ "role": "toolResult", "toolCallId": "c1", "content": "ok" });
        let read = |messages: &[&Value]| {
            let entries: Vec<_> = messages.iter().map(|m| json!({ "type": "message", "message": m })).collect();
            history(&entries.iter().collect::<Vec<_>>())
        };
        let seen = read(&[&user, &calls, &result]);
        assert!(seen[0].end == End::CutOff && seen[0].tools[0].state == ToolState::Done && seen[0].tools[1].state == ToolState::Failed);
        // A message that was put in ended the first one.
        let seen = read(&[&user, &calls, &result, &user]);
        assert!(seen[0].end == End::Done && seen[0].tools[1].state == ToolState::Done && seen[1].end == End::Unsaved);
    }

    #[test]
    fn a_failure_is_told_without_where_the_request_is_kept() {
        let failed = json!({ "type": "message", "message": { "role": "assistant", "stopReason": "error", "errorMessage": "400 no\nraw-http-request=C:\\x", "content": [] } });
        let user = json!({ "type": "message", "message": { "role": "user", "content": "a" } });
        assert_eq!(history(&[&user, &failed])[0].error.as_deref(), Some("400 no"));
    }

    #[test]
    fn a_refusal_stays_one_when_the_chat_is_read_again() {
        let user = json!({ "type": "message", "message": { "role": "user", "content": "a" } });
        let calls = json!({ "type": "message", "message": { "role": "assistant", "stopReason": "toolUse", "content": [{ "type": "toolCall", "id": "c1", "name": "bash" }] } });
        let stopped = json!({ "type": "custom", "customType": "provider_refusal", "data": { "model": "m", "errorMessage": "Refusal (cyber): no", "content": [{ "type": "text", "text": "Half" }] } });
        for way in [vec![&user, &stopped], vec![&user, &calls, &stopped]] {
            let m = history(&way).remove(0);
            assert!(m.end == End::Failed && m.turned_down() && m.reply == "Half" && m.error.as_deref() == Some("Refusal (cyber): no"));
        }
        // OMP may have ended before it wrote that down. Luma's own history knows it too.
        let mut m = history(&[&user]).remove(0);
        m.judge(&Value::Null);
        assert!(m.end == End::Unsaved && !m.turned_down());
        m.judge(&json!({ "id": 1, "sure": true }));
        assert!(m.end == End::Failed && m.turned_down());
    }

    #[test]
    fn a_message_that_was_taken_back_is_not_taken_for_the_next_one() {
        let sent = |text: &str| Message { prompt: text.to_string().into(), mark: mark(), ..Default::default() };
        let mut chat = Chat { messages: vec![sent("old")], ..Default::default() };
        let old = chat.messages[0].mark.clone();
        chat.prompt = Some(old.clone());
        // Stopped before OMP had it, and written anew.
        chat.finish(End::Stopped, None);
        assert_eq!(chat.go_back(0, Words::default()).text, "old");
        chat.messages.push(sent("new"));
        let new = chat.messages[0].mark.clone();
        chat.prompt = Some(new.clone());
        assert!(old != new && old.starts_with(PENDING) && chat.prompt.as_ref() != Some(&old));
        assert_eq!((chat.delivered(&old), chat.delivered(&new)), (None, Some(0)));
    }

    #[test]
    fn omp_has_nothing_of_a_first_message_without_an_answer() {
        let repeats = |written, end| {
            let mut chat = Chat { written, messages: vec![Message { taken: Some("a".into()), ..Default::default() }], ..Default::default() };
            chat.finish(end, None);
            chat.messages[0].repeats()
        };
        assert!(repeats(false, End::CutOff) && !repeats(true, End::CutOff) && !repeats(false, End::Stopped));
    }

    #[test]
    fn what_omp_never_had_comes_from_the_history() {
        let seen = unanswered(&json!([{ "prompt": "a", "reply": "" }, { "model": "a/one", "prompt": "b", "reply": "Half" }]));
        assert!(seen.len() == 2 && seen[1].prompt.as_ref() == "b" && seen[1].reply == "Half" && seen[1].model.as_ref() == "a/one" && seen[1].end == End::Unsaved && seen[1].taken.is_none());
        assert!(unanswered(&Value::Null).is_empty());
        // A refusal stays one, unless the person said that it is none.
        let refused = |verdict: &str| unanswered(&json!([{ "prompt": "a", "refused": { "id": 1, "code": "", "sure": true, "verdict": verdict } }])).remove(0);
        assert!(refused("").turned_down() && refused("").end == End::Failed && !refused("none").turned_down() && refused("none").end == End::Unsaved);
    }

    #[test]
    fn each_way_to_send_a_picture_asks_whether_the_model_sees() {
        for (text, name) in [(include_str!("chat.rs"), "fn post("), (include_str!("chat/next.rs"), "fn send_now("), (include_str!("chat/again.rs"), "fn retry(")] {
            let body = text.split_once(name).and_then(|(_, rest)| rest.split("\n    }").next()).unwrap();
            assert!(body.contains("self.seen_by("), "{name}");
        }
    }

    #[test]
    fn a_refusal_ends_an_agent_before_omp_says_so() {
        let chat = |swarm: &str, stopped| Chat {
            known: Known { swarm: swarm.into(), ..Default::default() },
            prompt: Some("w1".into()),
            messages: vec![Message { stopped, faults: vec![json!({ "kind": "refusal", "said": "This request was stopped.\nraw-http-request=C:\\x" })], ..Default::default() }],
            ..Default::default()
        };
        let after = |mut chat: Chat| {
            chat.give_up(false);
            (chat.running(), chat.outcome().map(|o| (o.fault, o.error)))
        };
        assert_eq!(after(chat("team-1/2", true)), (false, Some((Fault::Refused, Some("This request was stopped.".into())))));
        // A model that only had trouble is asked again by OMP, and where the person writes, OMP tells of the end.
        assert!(after(chat("team-1/2", false)).0 && after(chat("", true)).0);
        // There OMP would go on with what came too late for that answer, or with what still runs.
        let words = || Words { text: "go on".into(), ..Default::default() };
        let mut given = chat("", true);
        given.next.given.push(words());
        given.give_up(false);
        assert!(!given.running() && given.next.given.is_empty() && given.next.waiting.len() == 1);
        let mut beside = chat("", true);
        beside.next.soon.push(words());
        beside.give_up(true);
        assert!(!beside.running() && beside.next.soon.is_empty() && beside.next.waiting.len() == 1 && beside.messages[0].notes.len() == 1);
    }

    #[test]
    fn earlier_messages_come_in_front_of_those_that_are_here() {
        let m = |prompt: &str, heard: bool| Message { prompt: prompt.to_string().into(), taken: heard.then(|| "x".into()), end: End::Done, ..Default::default() };
        let all = |omp: &[&str], here: Vec<Message>, lost: Vec<Message>| joined(omp.iter().map(|p| m(p, true)).collect(), here, lost).iter().map(|m| m.prompt.to_string()).collect::<Vec<_>>();
        assert_eq!(all(&["a", "b"], vec![], vec![m("never", false)]), ["a", "b", "never"]);
        assert_eq!(all(&["a", "job"], vec![m("Job", true)], vec![]), ["a", "Job"]);
        // OMP never got the second one, and the history has it too.
        assert_eq!(all(&["a", "job"], vec![m("Job", true), m("failed", false)], vec![m("failed", false)]), ["a", "Job", "failed"]);
        assert_eq!(all(&["b"], vec![m("A", true), m("B", true)], vec![]), ["A", "B"]);
        // OMP ended in the middle of the answer, in a chat that could not be read before.
        let cut = |unread| {
            let mut chat = Chat { unread, prompt: Some("w1".into()), messages: vec![Message { end: End::Running, ..m("job", true) }], ..Default::default() };
            chat.finish(End::CutOff, None);
            chat.messages
        };
        assert_eq!(all(&["a", "job"], cut(true), vec![]), ["a", "job"]);
        assert!(!cut(false)[0].heard() && joined(vec![], cut(true), vec![]).iter().all(|m| !m.heard()));
    }

    #[test]
    fn earlier_messages_are_read_when_the_answer_is_there() {
        let chat = |change: fn(&mut Chat)| {
            let mut chat = Chat { unread: true, messages: vec![Message { end: End::Done, ..Default::default() }], ..Default::default() };
            change(&mut chat);
            (chat.behind(), chat.earlier().map(|e| e.1))
        };
        assert_eq!(chat(|_| {}), (true, Some(false)));
        assert_eq!((chat(|c| c.prompt = Some("w1".into())), chat(|c| c.loading = true)), ((false, Some(false)), (false, Some(false))));
        // It is not tried for ever. How something else went is no reason not to.
        assert_eq!((chat(|c| c.stays_shut("no".into())), chat(|c| c.notice = "The chat is shorter now.".into())), ((false, Some(true)), (true, Some(false))));
        // What the person left out would come back in front of the rest.
        assert_eq!(chat(|c| _ = c.go_back(0, Words::default())), (false, None));
        assert_eq!(chat(|c| c.back = Some(again::Place::Entry("e1".into()))), (false, Some(false)));
        assert_eq!((chat(|c| c.unread = false), chat(|c| c.messages.clear())), ((false, None), (false, None)));
    }

    #[test]
    fn a_chat_that_cannot_be_opened_says_what_helps() {
        let said = |folder| Chat { folder, shut: "It does not answer.".into(), known: Known { project: "D:\\work".into(), ..Default::default() }, unread: true, ..Default::default() }.why_shut();
        assert_eq!(said(None), ("It does not answer.".into(), None));
        assert!(said(Some(folders::Is::Gone)).0.starts_with("The folder D:\\work is gone.") && said(Some(folders::Is::Gone)).1 == Some(true));
        // A drive that sleeps is the usual case.
        assert_eq!(said(Some(folders::Is::Away)), ("It does not answer. If it has another letter or name now, pick the folder.".into(), Some(false)));
    }

    #[test]
    fn a_new_chat_never_begins_with_full_access() {
        assert_eq!([fresh(Mode::Full, true), fresh(Mode::Read, false), fresh(Mode::Ask, true)], [Mode::Ask; 3]);
        assert_eq!(fresh(Mode::Read, true), Mode::Read);
    }

    #[test]
    fn a_chat_keeps_to_its_own_model() {
        let account = |ready: bool, models: &[&str]| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": ready, "models": models.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() }] });
        let snapshot = |plan: bool| -> Snapshot { serde_json::from_value(json!({ "providers": { "openai": account(true, &["a", "b"]), "openai-codex": account(plan, &["a"]), "xai": account(true, &["x"]) } })).unwrap() };
        let s = snapshot(true);
        let gets = |own: &str, keeps: bool| answers(&s, own, keeps, "xai/x");
        // The plan has it too, so that goes first, unless the person picked the key.
        assert_eq!((gets("openai/a", false), gets("openai/a", true)), (Some("openai-codex/a".into()), Some("openai/a".into())));
        assert_eq!((gets("openai/b", false), gets("xai/x", false)), (Some("openai/b".into()), Some("xai/x".into())));
        assert_eq!((gets("gone/one", false), gets("gone/one", true)), (None, None));
        // The plan is signed out, and nobody else steps in, whoever would pay.
        assert_eq!(answers(&snapshot(false), "openai-codex/a", false, "xai/x"), None);
        // A new chat has none yet.
        assert_eq!((gets("", false), answers(&s, "", false, "openai/a")), (Some("xai/x".into()), Some("openai-codex/a".into())));
        assert!(answers(&s, "", false, "gone/one").is_some() && answers(&Snapshot::default(), "", false, "").is_none());
    }

    #[test]
    fn a_running_answer_stays_with_its_model() {
        assert_eq!((asks(false, "a/one", "a/one"), asks(true, "a/one", "a/one")), (Ok(false), Ok(false)));
        assert_eq!(asks(false, "a/one", "a/two"), Ok(true));
        assert_eq!(asks(true, "a/one", "a/two"), Err("This chat still works with one. Ask again when it is done.".into()));
    }

    #[test]
    fn a_failure_after_the_agents_reported_back_is_one() {
        let ended = |fault: Option<(&str, u16)>, stopped| {
            let m = Message { fault: fault.map(|(said, code)| (said.into(), code)), stopped, ..Default::default() };
            let mut chat = Chat { prompt: Some("w1".into()), lingers: true, messages: vec![m], ..Default::default() };
            chat.settled();
            assert!(!chat.running());
            (chat.messages[0].end == End::Done, chat.messages[0].code, chat.messages[0].turned_down(), chat.outcome().map(|o| o.fault))
        };
        assert_eq!(ended(Some(("You have hit your usage limit", 429)), false), (false, 429, false, Some(Fault::Limit)));
        assert_eq!(ended(Some(("Refusal (cyber): no", 0)), true), (false, 0, true, Some(Fault::Refused)));
        // A step after the one that failed went well, or none failed.
        assert!(ended(None, false).0);
        // Without agents OMP says itself how the answer ended.
        let mut chat = Chat { prompt: Some("w1".into()), messages: vec![Message::default()], ..Default::default() };
        chat.settled();
        assert!(chat.running());
    }

    #[test]
    fn what_an_earlier_try_took_is_written_down_once() {
        let mut chat = Chat { messages: vec![Message { taken: Some("a".into()), ..Default::default() }], ..Default::default() };
        for all in 1..4 {
            let m = &mut chat.messages[0];
            m.tokens = (m.tokens.0 + 10, m.tokens.1, m.tokens.2 + 5);
            chat.finish(End::Failed, None);
            let m = &mut chat.messages[0];
            (m.turn, m.owed) = (Some(all), true);
            assert_eq!((m.ended(&Known::default(), 0).map(|e| (e.turn, e.tokens)), m.tokens), (Some((all, (10, 0, 5))), (10 * all, 0, 5 * all)));
            assert!(m.ended(&Known::default(), 0).is_none() && chat.once_more() == Some(true));
        }
    }

    #[test]
    fn each_end_is_told_once_also_if_nothing_was_saved() {
        let told = |m: &mut Message| m.ended(&Known::default(), 0).map(|e| (e.turn, e.status, e.answered));
        let mut m = Message { owed: true, ..Default::default() };
        assert_eq!(told(&mut m), None);
        m.end = End::Done;
        m.reply = "yes".into();
        assert_eq!([told(&mut m), told(&mut m)], [Some((0, "done", true)), None]);
        // An error is no answer, though the history gets its words.
        let mut m = Message { owed: true, turn: Some(4), end: End::Failed, reply: " \n".into(), error: Some("429".into()), ..Default::default() };
        assert_eq!(told(&mut m), Some((4, "failed", false)));
        // One that was read again ended long ago.
        assert_eq!(told(&mut Message { end: End::Done, ..Default::default() }), None);
    }

    #[test]
    fn a_chat_goes_on_with_an_old_one_until_the_model_knows() {
        let message = |record: bool, taken: bool| Message { record, taken: taken.then(|| "a".into()), end: End::Stopped, ..Default::default() };
        let chat = |messages| Chat { known: Known { follows: "codex:1".into(), ..Default::default() }, messages, ..Default::default() };
        let follows = |c: &Chat, before| c.follows(before).is_some();
        assert!(follows(&chat(vec![]), 0));
        // It was stopped before OMP had it.
        let mut stopped = chat(vec![message(true, false), message(true, true)]);
        assert!(follows(&stopped, 1) && !follows(&stopped, 2) && follows(&stopped, 0));
        stopped.unread = true;
        assert!(!follows(&stopped, 1));
        // A command of OMP's goes out without the record, and so does a message while the history does not answer.
        assert!(follows(&chat(vec![message(false, true), message(false, true)]), 2));
        assert!(!follows(&Chat { messages: vec![message(false, false)], ..Default::default() }, 1));
        // What OMP has says it too.
        let sent = |text: &str| history(&[&json!({ "type": "message", "id": "a", "message": { "role": "user", "content": text } })]);
        let record = "<past_records note=\"The end of a chat from Codex that the person goes on with here.\">\na\n</past_records>\n\nb";
        assert!(!follows(&chat(sent(record)), 1) && follows(&chat(sent("b")), 1));
    }

    #[test]
    fn nothing_is_put_into_a_chat_that_went_back() {
        let mut chat = Chat { messages: vec![Message { end: End::Done, ..Default::default() }], ..Default::default() };
        assert_eq!(chat.may_put(), Ok(()));
        chat.go_back(0, Words::default());
        assert_eq!(chat.may_put(), Err(WENT_BACK.into()));
        chat.go_forward(Words::default());
        assert_eq!(chat.may_put(), Ok(()));
    }

    #[test]
    fn omp_gets_words_only_while_no_model_is_asked() {
        let tool = |state| Tool { id: "t".into(), title: "bash".into(), says: String::new(), args: Value::Null, state, said: String::new(), step: Default::default() };
        let chat = |state, asked, lingers| Chat { asked, lingers, messages: vec![Message { tools: vec![tool(state)], ..Default::default() }], ..Default::default() };
        assert!(chat(ToolState::Running, false, false).between() && chat(ToolState::Done, false, true).between());
        assert!(!chat(ToolState::Running, true, false).between() && !chat(ToolState::Done, false, false).between() && !chat(ToolState::Done, true, true).between());
    }

    #[test]
    fn only_the_way_that_was_taken_shows() {
        let entry = |id: &str, parent: Value, role: &str, text: &str| json!({ "type": "message", "id": id, "parentId": parent, "message": { "role": role, "content": text } });
        let entries = [
            entry("a", Value::Null, "user", "one"),
            entry("b", json!("a"), "assistant", "1"),
            entry("c", json!("b"), "user", "two"),
            entry("d", json!("c"), "assistant", "2"),
            json!({ "type": "model_change", "id": "e", "parentId": "b" }),
            entry("f", json!("e"), "user", "zwei"),
        ];
        let prompts = |leaf: Value| history(&way(&entries, &leaf)).iter().map(|m| (m.entry.clone(), m.prompt.to_string())).collect::<Vec<_>>();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(prompts(json!("f")), [pair("a", "one"), pair("f", "zwei")]);
        assert_eq!(prompts(json!("d")), [pair("a", "one"), pair("c", "two")]);
        // Before the first message there is no way yet.
        assert_eq!(prompts(Value::Null), []);
    }
}
