//! Chief: one chat that runs the others. It starts chats and swarms in the person's folders, and their results come back
//! to it. What it may do is decided in `rights.rs`; its tools are in `tools.rs`, and all that is said to it in `told.rs`.
//!
//! A model holds this power, so nothing that comes from one counts as the person's word: neither what the chief says, nor
//! what stands in a result. Only a button counts, or a message from the box.

mod rights;
mod told;
mod tools;
mod view;

use crate::{Luma, folders};
use crate::board::{now, place, wait};
use crate::chat::start::Start;
use crate::chat::{Chat, End, Message, Say};
use crate::done::spent as fresh;
use crate::doors::{State, ended, paid};
use crate::features::{BARE, Call, Event, Feature};
use crate::form::Form;
use crate::hub::Snapshot;
use crate::keep::Kept;
use crate::look::folder;
use crate::omp::{Ask, Kind, Mode};
use crate::phone::{NOT_ALL, Reply};
use crate::saved::{Known, Saved};
use crate::squad::{MARK, Phase, Squad};
use futures::future::join_all;
use gpui_kit::*;
pub use rights::PLAN;
use rights::{AT_ONCE, Caller, Deed, MORE, Right, SWARM, Target, WORDS, room, within};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;
use tools::{CHIEF, CHILD, Order, Wish};

pub const FEATURE: Feature = Feature {
    id: CHIEF,
    start: Some(Luma::chief_opens),
    beat: Some(Luma::chief_beat),
    news: Some(Luma::chief_news),
    deeds: &[("chief", "New chief chat", "", Luma::chief_new)],
    over_box: Some(Luma::chief_lines),
    over_chat: Some(Luma::chief_bar),
    beside_chat: Some(Luma::chief_column),
    in_box: Some(Luma::chief_switch),
    tools: tools::TOOLS,
    on_swarm: Some(Luma::chief_of_swarm),
    answered: Some(Luma::chief_answered),
    ..BARE
};

const YES: &str = "Approve";
const NO: &str = "Deny";
const YES_MORE: &str = "Approve, and up to 5 more here";
const GONE: &str = "There is no chat or swarm with this ID. list_work shows the ones there are.";
/// How many of its own a list for a chief has, and how many chats of others.
const OWN: usize = 40;
const OTHERS: usize = 20;
/// Models by name in the list for a chief. The routes come first, and most need no more.
const MODELS: usize = 30;

/// A chat or swarm that a chief started.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Work {
    id: String,
    title: String,
    folder: String,
    /// Empty for a swarm, whose routes have their own.
    model: String,
    /// In milliseconds since 1970, as `ended`.
    at: u64,
    ended: u64,
    /// When the chief's message set it going again after it had come to rest.
    sent: u64,
    state: State,
    /// It is done, but reads as if the model left something out by refusing it.
    partly: bool,
    /// The chief has its result, or needs none.
    told: bool,
    /// The message that brings the result has not reached the chief's model yet.
    on_way: bool,
    /// What the history knows its last answer by.
    turn: Option<u64>,
    tokens: u64,
    /// The same without those that its service still knew, for a limit. Only since Luma started.
    #[serde(skip)]
    spent: u64,
}

impl Work {
    fn swarm(&self) -> bool {
        self.id.starts_with(MARK)
    }

    fn works(&self) -> bool {
        self.state == State::Working
    }

    /// A model refused it, or perhaps a part of it.
    fn refused(&self) -> bool {
        self.state == State::Refused || self.partly
    }

    /// It is at work again. The chief hears of that if it has no good result from it yet.
    fn go_on(&mut self) {
        self.told &= self.works() || self.state == State::Done;
        self.on_way &= self.told;
        (self.state, self.partly, self.turn) = (State::Working, false, None);
    }

    /// It got a message from its chief. One that worked before that takes it in and is no newer for it.
    fn hears(&mut self, worked: bool, now: u64) {
        if !worked {
            self.sent = now;
        }
        (self.state, self.partly) = (State::Working, false);
        self.is_news();
    }

    /// Its chief does not have what comes of it.
    fn is_news(&mut self) {
        (self.told, self.on_way) = (false, false);
    }

    /// What became of the message that brings its result: the model has it, or not yet, or it is gone.
    fn brought(&mut self, heard: Option<bool>) {
        if self.on_way {
            (self.told, self.on_way) = (heard == Some(true), heard == Some(false));
        }
    }

    /// Luma was closed. Nothing goes on by itself then, and nobody knows whether a message arrived.
    fn reopened(&mut self) {
        if self.works() {
            self.state = State::Stopped;
        }
        self.brought(None);
    }

    /// The chief set it going at this time or later, and it is still at work.
    fn works_since(&self, since: u64) -> bool {
        self.works() && self.at.max(self.sent) >= since
    }

    /// How it went, for a model.
    fn told(&self) -> &'static str {
        match self.state {
            State::Working => "at work",
            State::Done if self.partly => "done, but it may have refused a part",
            State::Done => "done",
            State::Failed => "failed",
            State::Refused => "refused",
            State::Stopped => "stopped",
        }
    }
}

/// What is remembered of a chief when Luma is closed.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Chief {
    started: Vec<Work>,
    /// The folders the person let it work in, besides its own.
    folders: Vec<String>,
    /// Chats of others that the person let it read.
    open: Vec<String>,
    /// So many it started, and so many messages it sent them, since the person last wrote. A job can write to it after a
    /// restart, so this and the next one are kept.
    begun: usize,
    words: usize,
    /// A model refused something it started since then.
    refused: bool,
}

impl Chief {
    fn work(&mut self, id: &str) -> Option<&mut Work> {
        self.started.iter_mut().find(|w| w.id == id)
    }
}

/// What holds until the window closes. Without it nothing goes on by itself, so after a restart the person comes first.
#[derive(Default)]
struct Live {
    /// Its last answer ended well, so results may be brought to it.
    calm: bool,
    more: Vec<More>,
    /// When it was last given results, in milliseconds since 1970.
    woke: Option<u64>,
    /// The message that brought them, as it shows, until its model has it.
    brought: Option<String>,
}

/// A yes that covers more chats like the one it was given for.
struct More {
    folder: String,
    mode: Mode,
    left: usize,
}

impl More {
    /// A swarm is always asked about.
    fn covers(&self, folder: &str, order: &Order) -> bool {
        order.agents.is_none() && self.left > 0 && self.folder == folder && within(order.mode, self.mode)
    }
}

enum What {
    /// And whether the person was told that it costs money.
    Start(Order, bool),
    Read { id: String, part: usize },
    Tell { id: String, message: String },
}

/// Something that waits for a yes.
struct Asked {
    ask: Ask,
    call: Call,
    what: What,
}

impl Asked {
    /// Whether this answer lets something run commands unasked.
    fn gives_all(&self, reply: &Reply) -> bool {
        let yes = matches!(reply, Reply::Choice(i) if self.ask.options.get(*i).is_some_and(|o| o != NO));
        yes && matches!(&self.what, What::Start(order, _) if order.mode == Mode::Full)
    }
}

struct Waiting {
    call: Call,
    ids: Vec<String>,
    until: u64,
}

pub struct Chiefs {
    kept: Kept<BTreeMap<String, Chief>>,
    live: HashMap<String, Live>,
    /// The uses of these tools that a chief's own model has asked for, by chat and by OMP's name for the use. Each counts
    /// once, and is empty after that.
    begun: HashMap<(String, String), Option<String>>,
    asked: Vec<Asked>,
    waiting: Vec<Waiting>,
    /// Messages for chats that are still being opened.
    letters: Vec<(String, String)>,
    /// The last answers and errors of this run. They are not written down here: the history has them.
    said: HashMap<String, (String, String)>,
    /// The list is open where it has no column of its own.
    unfolded: bool,
    window: AnyWindowHandle,
}

impl Chiefs {
    pub fn new(window: &Window) -> Self {
        Self { kept: Kept::load(CHIEF), live: HashMap::new(), begun: HashMap::new(), asked: vec![], waiting: vec![], letters: vec![], said: HashMap::new(), unfolded: false, window: window.window_handle() }
    }

    fn started(&self, chief: &str) -> &[Work] {
        self.kept.now.get(chief).map_or(&[], |c| &c.started)
    }

    /// The chief that started this, and what is known of it.
    fn of(&self, id: &str) -> Option<(&String, &Work)> {
        self.kept.now.iter().find_map(|(chief, c)| Some((chief, c.started.iter().find(|w| w.id == id)?)))
    }

    fn work(&mut self, id: &str) -> Option<&mut Work> {
        self.kept.now.values_mut().find_map(|c| c.work(id))
    }

    /// How many are at work, and how many started since the person last wrote. What waits for a yes counts as both, or
    /// many asked for at once would all get in.
    fn busy(&self, chief: &str) -> (usize, usize) {
        let asked = self.asked.iter().filter(|a| a.call.chat == chief && matches!(a.what, What::Start(..))).count();
        let works = self.started(chief).iter().filter(|w| w.works()).count();
        (works + asked, self.kept.now.get(chief).map_or(0, |c| c.begun) + asked)
    }

    /// The earlier yes that covers this.
    fn covers(&mut self, chief: &str, folder: &str, order: &Order) -> Option<&mut More> {
        self.live.get_mut(chief)?.more.iter_mut().find(|m| m.covers(folder, order))
    }
}

/// The uses of these tools in a message of a chat's own model, by OMP's name for each. Some services have a tool used
/// before the message has ended, so the pieces it comes in count too.
fn wanted(raw: &Value) -> impl Iterator<Item = (String, String)> + '_ {
    let piece = &raw["assistantMessageEvent"];
    let said = raw["message"]["content"].as_array().into_iter().flatten().chain([&piece["block"], &piece["toolCall"]]);
    let calls = said.filter(|c| raw["message"]["role"] == "assistant" && c["type"] == "toolCall");
    calls.filter_map(|c| Some((c["id"].as_str()?.to_string(), c["name"].as_str()?.to_string()))).filter(|(_, name)| tools::ours(name))
}

/// Those that work first, and then the latest first.
fn latest(started: &[Work]) -> Vec<&Work> {
    let mut all: Vec<_> = started.iter().collect();
    all.sort_by_key(|w| (!w.works(), std::cmp::Reverse(w.at)));
    all
}

/// The chiefs that the person took out of the list.
fn gone(kept: &BTreeMap<String, Chief>, saved: &Saved) -> Vec<String> {
    kept.keys().filter(|id| saved.whole() && !saved.chats.iter().any(|c| c.id == **id)).cloned().collect()
}

/// Whether results are brought to a chief now: at once if nothing else is at work, and else a little later, so that those
/// that end together come together. Never more often than once a minute. `first` is when the first of them ended.
fn due(first: u64, others: bool, woke: Option<u64>, now: u64) -> bool {
    const TOGETHER: u64 = 20_000;
    const APART: u64 = 60_000;
    // Both lie ahead of now if the clock was set back since, and nobody would wait for that.
    (!others || first > now || now >= first + TOGETHER) && woke.is_none_or(|woke| woke > now || now >= woke + APART)
}

/// The model for a chat, and whether it is paid by use. A chief may take one that is only if it runs on that itself: the
/// person chose it then.
fn model(s: &Snapshot, wanted: Option<&str>, own: &str) -> Result<(String, bool), String> {
    let route = |word: &str| s.categories.iter().find(|(id, r)| id.eq_ignore_ascii_case(word) || r.label.eq_ignore_ascii_case(word));
    let found = match wanted {
        None => own.to_string(),
        Some(word) => match route(word) {
            Some((_, r)) => r.resolved.chain.iter().find(|step| step.ready).map(|step| format!("{}/{}", step.provider, step.model)).ok_or(format!("The route \"{word}\" has no model now."))?,
            None => s.on_plan(word),
        },
    };
    if !s.choices().contains(&found) {
        return Err(format!("There is no model \"{}\" in Luma now. list_folders shows the routes and models there are.", tools::title(&found)));
    }
    let paid = paid(s, &found);
    if paid && found != own {
        return Err(format!("{found} is paid by use, and only the person can choose such a model. Take another one, or ask them to start this themselves."));
    }
    Ok((found, paid))
}

/// How old, in milliseconds, the figures of the plans may get for a chief. It asks more often than Luma reads them.
const BLIND: u64 = 5 * 60_000;

/// Why this model is left alone: most of its plan is used up.
fn spent(s: &Snapshot, model: &str, now: u64) -> Option<String> {
    let back = wait::full(&s.omp.quotas, model, PLAN, now)?;
    let again = back.map_or(String::new(), |at| format!(" It starts over at {}.", wait::clock(at, now)));
    Some(format!("The plan of {} is used to {PLAN} % or more, and the rest is the person's.{again} Tell them, or go on without it.", wait::seller(s, model)))
}

/// How one is called on screen: "opus-4, Claude (API key)".
fn called(s: &Snapshot, model: &str, paid: bool) -> String {
    format!("{}, {}{}", model.split_once('/').map_or(model, |m| m.1), wait::seller(s, model), if paid { " (API key)" } else { "" })
}

/// A chat's first message, or what is new since its last one, counts for this.
fn tokens(m: &Message) -> u64 {
    let used = m.used();
    used.0 + used.1 + used.2
}

impl Luma {
    fn chief_opens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.chief.kept.now.values_mut().flat_map(|c| &mut c.started).for_each(Work::reopened);
        self.chief_keep(window, cx);
        self.chief_tidy(window, cx);
    }

    /// Forgets the chiefs that are gone, and the questions and waits of those whose answer has ended.
    fn chief_tidy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.parts.chief;
        let gone = gone(&c.kept.now, &self.saved);
        for id in &gone {
            c.kept.now.remove(id);
            c.live.remove(id);
        }
        let open = c.asked.iter().map(|a| &a.call.chat).chain(c.waiting.iter().map(|w| &w.call.chat)).chain(c.begun.keys().map(|(chat, _)| chat));
        let over: HashSet<_> = open.filter(|id| !self.chats.iter().any(|c| c.known.id == **id && c.running())).cloned().collect();
        over.iter().for_each(|id| self.chief_drop(id, None, cx));
        if !gone.is_empty() {
            self.chief_keep(window, cx);
        }
    }

    fn chief_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.chief.kept.save()
            && self.loaded
        {
            self.fail(why, window, cx);
        }
    }

    fn chief_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_chat(window, cx);
        self.chief_turn(true, cx);
    }

    /// Makes a chief of the chat on screen, or a usual one again. Only before the first message: its tools are given to it
    /// when it starts.
    fn chief_turn(&mut self, on: bool, cx: &mut Context<Self>) {
        let id = self.current.clone();
        if let Some(chat) = self.chat_mut(&id).filter(|c| view::fresh(c)) {
            chat.known.origin = if on { CHIEF.into() } else { String::new() };
            // Its tools run unasked, so a plan would hold it back from nothing.
            chat.known.plans &= !on;
            chat.rest();
        }
        cx.notify();
    }

    fn chief_known(&self, id: &str) -> Option<&Known> {
        self.chats.iter().map(|c| &c.known).chain(&self.saved.chats).find(|k| k.id == id)
    }

    fn is_chief(&self, id: &str) -> bool {
        self.chief_known(id).is_some_and(|k| k.origin == CHIEF)
    }

    fn chief_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } => self.chief_hears(chat, raw, window, cx),
            // What Luma brings a chief goes by `tell`, which says nothing here.
            Event::Sent { chat } | Event::Joined { chat } if self.is_chief(chat) => {
                // What a job sends to it is not the person's word, and neither is what "Work until" sends back, so it gets
                // nothing anew then.
                let theirs = !self.parts.jobs.sends && !self.parts.done.own;
                self.parts.chief.live.entry(chat.to_string()).or_default().calm = false;
                if let Some(c) = self.parts.chief.kept.now.get_mut(*chat).filter(|_| theirs) {
                    (c.begun, c.words, c.refused) = (0, 0, false);
                    self.chief_keep(window, cx);
                }
            }
            Event::Sent { chat } | Event::Joined { chat } => {
                self.chief_work_goes_on(chat, window, cx);
                // A check found something missing in what the chief has already, so it hears of the mended one too.
                if self.parts.done.own && let Some(work) = self.parts.chief.work(chat) {
                    work.is_news();
                }
            }
            Event::Ended { chat, status, .. } if self.is_chief(chat) => {
                // A message that went into its answer makes two of it.
                let rests = !self.chats.iter().any(|c| c.known.id == *chat && c.running());
                if rests {
                    self.chief_drop(chat, None, cx);
                    self.chief_heard(chat, window, cx);
                }
                self.parts.chief.live.entry(chat.to_string()).or_default().calm = rests && *status == "done";
            }
            Event::Ended { chat, turn, status } => self.chief_child_ended(chat, *turn, status, window, cx),
            Event::Refused { chat, .. } if self.is_chief(chat) => {
                let chat = chat.to_string();
                // The chat learns of it right after this.
                cx.defer_in(window, move |this, _, _| {
                    let sure = this.last_of(&chat).is_some_and(|m| m.refused.as_ref().is_some_and(|r| r.sure));
                    this.parts.chief.live.get_mut(&chat).into_iter().for_each(|live| live.calm &= !sure);
                });
            }
            Event::Swarm { swarm } if self.board.find(swarm).is_some_and(Squad::active) => self.chief_work_is_back(swarm, window, cx),
            Event::SwarmEnded { swarm, well } => self.chief_swarm_ended(swarm, *well, window, cx),
            // An unused chat is given out again as a new one, and that is no chief.
            Event::Shown { chat } if self.chat().is_some_and(|c| c.known.origin == CHIEF && view::fresh(c)) => {
                self.chat_mut(chat).into_iter().for_each(|c| c.known.origin.clear());
            }
            _ => {}
        }
    }

    /// Follows the tools of a chief in what its OMP says. A use counts as the chief's own only if it stands in a message of
    /// its own model, which comes right before: what an agent or a script of it does is not told that way.
    fn chief_hears(&mut self, chat: &str, raw: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let word = |key: &str| raw[key].as_str().unwrap_or_default().to_string();
        match raw["type"].as_str().unwrap_or_default() {
            "message_update" | "message_end" => {
                for (call, name) in wanted(raw) {
                    if self.is_chief(chat) {
                        self.parts.chief.begun.entry((chat.to_string(), call)).or_insert(Some(name));
                    }
                }
            }
            "host_tool_cancel" => self.chief_drop(chat, Some(&word("targetId")), cx),
            "host_tool_call" if tools::ours(raw["toolName"].as_str().unwrap_or_default()) => {
                let (name, key) = (word("toolName"), (chat.to_string(), word("toolCallId")));
                let itself = self.parts.chief.begun.get_mut(&key).and_then(Option::take).is_some_and(|begun| begun == name);
                let works = self.chats.iter().any(|c| c.known.id == chat && c.running());
                let caller = Caller { chief: self.is_chief(chat), works, itself };
                let call = Call { chat: chat.into(), id: word("id") };
                let own = Call { chat: chat.into(), id: word("id") };
                let done = caller.may().map_err(String::from).and_then(|_| tools::wish(&name, &raw["arguments"])).and_then(|wish| self.chief_does(call, wish, window, cx));
                match done {
                    Ok(Some(text)) => self.answer_call(&own, Ok(text)),
                    // It is answered later.
                    Ok(None) => {}
                    Err(why) => self.answer_call(&own, Err(why)),
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// Forgets the questions and waits of one use of a tool, or of all when the chief's answer has ended.
    fn chief_drop(&mut self, chat: &str, call: Option<&str>, cx: &mut Context<Self>) {
        let meant = |c: &Call| c.chat == chat && call.is_none_or(|id| id == c.id);
        let c = &mut self.parts.chief;
        c.waiting.retain(|w| !meant(&w.call));
        let gone: Vec<_> = c.asked.extract_if(.., |a| meant(&a.call)).collect();
        if call.is_none() {
            c.begun.retain(|(of, _), _| of != chat);
        }
        gone.iter().for_each(|a| self.answer(&a.ask, None, cx));
    }

    /// Does what a chief wants. Nothing means that the answer comes later.
    fn chief_does(&mut self, call: Call, wish: Wish, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        let chief = call.chat.clone();
        match wish {
            Wish::Folders => Ok(Some(self.chief_folders(&chief))),
            Wish::Work { folder } => self.chief_list(&chief, folder.as_deref()).map(Some),
            Wish::Start(order) => self.chief_order(call, order, window, cx),
            Wish::Read { id, part } => match self.chief_target(&chief, &id)?.right(Deed::Read)? {
                Right::Goes => self.chief_read(call, &id, part, window, cx),
                Right::Asks => {
                    let (title, project) = self.chief_name(&id).ok_or(GONE)?;
                    let text = format!("Read the last answer of a chat this one did not start\n\nChat: {}\nFolder: {}", tools::title(&title), folder(&project));
                    self.chief_ask(call, What::Read { id, part }, text, false, window, cx)
                }
            },
            Wish::Tell { id, message } => match self.chief_may_tell(&chief, &id)? {
                Right::Goes => self.chief_tell(&chief, &id, &message, window, cx).map(Some),
                Right::Asks => {
                    let (title, project) = self.chief_name(&id).ok_or(GONE)?;
                    let text = told::may_tell(&tools::title(&title), &folder(&project), &message);
                    self.chief_ask(call, What::Tell { id, message }, text, false, window, cx)
                }
            },
            Wish::Stop { id } => {
                self.chief_target(&chief, &id)?.right(Deed::Stop)?;
                let work = self.parts.chief.work(&id).ok_or(GONE)?;
                if !work.works() {
                    return Ok(Some("It had ended already.".into()));
                }
                // The chief knows, so it is not told again.
                work.told = true;
                self.chief_stop(&id, window, cx);
                Ok(Some("Stopped.".into()))
            }
            Wish::Wait { ids, minutes } => {
                for id in &ids {
                    self.chief_target(&chief, id)?.right(Deed::Wait)?;
                }
                self.parts.chief.waiting.push(Waiting { call, ids, until: now() + minutes * 60_000 });
                self.chief_waits(window, cx);
                Ok(None)
            }
        }
    }

    /// A folder has another place or name now. The person picked it, so a chief may go on there.
    pub fn chief_moved(&mut self, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut found = false;
        for chief in self.parts.chief.kept.now.values_mut() {
            for folder in chief.folders.iter_mut().chain(chief.started.iter_mut().map(|w| &mut w.folder)) {
                if let Some(now) = folders::moved(folder, from, to) {
                    (*folder, found) = (now, true);
                }
            }
        }
        if found {
            self.chief_keep(window, cx);
        }
    }

    /// Nothing that a chief started is brought to it by itself any more. The person's next message brings it, or a click.
    pub fn chief_rests(&mut self, chief: &str) {
        if let Some(live) = self.parts.chief.live.get_mut(chief) {
            live.calm = false;
        }
    }

    pub fn chief_stop(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let letters = self.parts.chief.letters.len();
        self.parts.chief.letters.retain(|(to, _)| to != id);
        if self.parts.chief.letters.len() < letters {
            // Its chat was still being opened, so nothing runs in it.
            self.chief_over(id, State::Stopped, window, cx);
        } else if id.starts_with(MARK) {
            self.stop_squad(id, window, cx);
        } else {
            self.stop(id.into(), window, cx);
        }
    }

    /// The title and folder of a chat or swarm the person can see.
    fn chief_name(&self, id: &str) -> Option<(String, String)> {
        let chat = self.saved.chats.iter().find(|k| k.id == id && k.own()).map(|k| (k.title.clone(), k.project.clone()));
        chat.or_else(|| self.board.find(id).map(|s| (tools::title(&s.goal), s.project.clone())))
    }

    fn chief_target(&self, chief: &str, id: &str) -> Result<Target, String> {
        let c = &self.parts.chief;
        let own = c.started(chief).iter().find(|w| w.id == id);
        if own.is_none() && (id == chief || self.chief_name(id).is_none()) {
            return Err(GONE.into());
        }
        let (mine, its) = (self.chief_known(chief).ok_or(GONE)?, self.chief_known(id));
        let doubt = self.chief_refused(chief);
        let above = its.is_some_and(|k| !within(k.mode, mine.may()) || k.model != mine.model && paid(&self.state.snapshot, &k.model));
        Ok(Target {
            own: own.is_some(),
            open: c.kept.now.get(chief).is_some_and(|c| c.open.iter().any(|o| o == id)),
            asks: self.chief_asks_person(id),
            // What the person wrote since may have settled a doubt.
            refused: own.is_some_and(|w| w.state == State::Refused || w.partly && doubt),
            doubt,
            above,
        })
    }

    pub fn chief_asks_person(&self, id: &str) -> bool {
        self.questions().any(|(k, _)| k.id == id || place(&k.swarm).is_some_and(|(swarm, _)| swarm == id)) || self.board.find(id).is_some_and(wait::needs_you)
    }

    /// Who else is at work in a folder, by name.
    fn chief_beside(&self, chief: &str, project: &str) -> Vec<String> {
        let chats = self.chats.iter().filter(|c| c.running() && c.known.own() && c.known.id != chief && crate::undo::overlap(&c.known.project, project)).map(|c| tools::title(&c.known.title));
        chats.chain(self.board.all.iter().filter(|s| s.at_work() && crate::undo::overlap(&s.project, project)).map(|s| format!("the swarm {}", tools::title(&s.goal)))).collect()
    }

    /// Looks up what an order comes down to: the folder, the model, and what there is to know for its right.
    fn chief_ready(&mut self, chief: &str, order: &Order) -> Result<(Order, rights::Start), String> {
        let project = tools::which(&self.saved.projects, &order.folder)?.clone();
        if folders::look(&project) != folders::Is::There {
            return Err(format!("The folder {} is not there any more.", folder(&project)));
        }
        let own = self.chief_known(chief).ok_or(GONE)?.clone();
        let s = &self.state.snapshot;
        let (model, paid) = match order.agents {
            Some(_) => (None, self.route_models().any(|m| paid(s, &m))),
            None => model(s, order.model.as_deref(), &own.model).map(|(model, paid)| (Some(model), paid))?,
        };
        let models: Vec<_> = model.clone().into_iter().chain(self.route_models().filter(|_| order.agents.is_some())).collect();
        if let Some(why) = self.chief_blind().or_else(|| models.iter().find_map(|m| spent(s, m, now()))) {
            return Err(why);
        }
        let known = project == own.project || self.parts.chief.kept.now.get(chief).is_some_and(|c| c.folders.contains(&project));
        let covered = self.parts.chief.covers(chief, &project, order).is_some();
        let refused = self.chief_refused(chief);
        let large = order.agents.is_some_and(|n| n > SWARM);
        Ok((Order { folder: project, model, ..order.clone() }, rights::Start { chief: own.may(), child: order.mode, known, covered, paid, refused, large }))
    }

    fn chief_order(&mut self, call: Call, order: Order, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        let (order, start) = self.chief_ready(&call.chat, &order)?;
        let right = start.right()?;
        let (works, begun) = self.parts.chief.busy(&call.chat);
        room(works, begun)?;
        if right == Right::Goes {
            return self.chief_begin(&call.chat, order, window, cx).map(Some);
        }
        let s = &self.state.snapshot;
        let paid_routes = || self.route_models().find(|m| paid(s, m)).map(|m| format!("One of them costs money each time: {}", called(s, &m, true)));
        let (model, costs) = match &order.model {
            Some(model) => (called(s, model, start.paid), None),
            None => ("As your routes are set".to_string(), paid_routes()),
        };
        let beside = self.chief_beside(&call.chat, &order.folder);
        let why: Vec<_> = [
            costs,
            (!start.known).then(|| "This folder is new to this chat.".to_string()),
            start.refused.then(|| told::DOUBT.to_string()),
            (!beside.is_empty()).then(|| format!("Also at work there: {}", beside.join(", "))),
        ].into_iter().flatten().collect();
        let text = told::question(&order, &order.folder, &model, &why);
        let more = order.agents.is_none() && !start.paid && !start.refused;
        self.chief_ask(call, What::Start(order, start.paid), text, more, window, cx)
    }

    /// Asks the person. The question stands in the chief's chat, and wherever else questions show.
    fn chief_ask(&mut self, call: Call, what: What, text: String, more: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        let options = [Some(YES), more.then_some(YES_MORE), Some(NO)].into_iter().flatten().map(String::from).collect();
        let ask = Ask { id: format!("chief-{}", call.id), chat: call.chat.clone(), at: Instant::now(), text, options, kind: Kind::Approval, call: String::new(), form: Form::default() };
        self.put(ask.clone(), window, cx);
        if !self.questions().any(|(_, a)| a.id == ask.id && a.chat == ask.chat) {
            return Err("The person cannot be asked now.".into());
        }
        self.parts.chief.asked.push(Asked { ask, call, what });
        Ok(None)
    }

    /// The person answered. The window is busy with their click, so it goes on right after that.
    fn chief_answered(&mut self, ask: &Ask, choice: Option<&str>, cx: &mut Context<Self>) {
        let c = &mut self.parts.chief;
        let Some(at) = c.asked.iter().position(|a| a.ask.id == ask.id && a.ask.chat == ask.chat) else { return };
        let (asked, own, view, choice) = (c.asked.remove(at), c.window, cx.weak_entity(), choice.map(String::from));
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| view.update(cx, |this, cx| this.chief_goes_on(asked, choice.as_deref(), window, cx)));
        });
    }

    fn chief_goes_on(&mut self, asked: Asked, choice: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Asked { call, what, .. } = asked;
        let chief = call.chat.clone();
        if !self.chats.iter().any(|c| c.known.id == chief && c.running()) {
            // It was stopped by now.
            return;
        }
        let said = match (choice, what) {
            (Some(YES | YES_MORE), What::Start(order, paid)) => self.chief_approved(&chief, order, paid, choice == Some(YES_MORE), window, cx).map(Some),
            (Some(YES), What::Read { id, part }) => {
                self.parts.chief.kept.now.entry(chief.clone()).or_default().open.push(id.clone());
                self.chief_keep(window, cx);
                let own = Call { chat: chief.clone(), id: call.id.clone() };
                self.chief_read(own, &id, part, window, cx)
            }
            (Some(YES), What::Tell { id, message }) => self.chief_tell(&chief, &id, &message, window, cx).map(Some),
            _ => Err(told::NO.into()),
        };
        if let Some(said) = said.transpose() {
            self.answer_call(&call, said);
        }
        if choice == Some(YES_MORE) {
            self.chief_covered(&chief, window, cx);
        }
        cx.notify();
    }

    /// Starts what the person said yes to. Things may have changed while it waited, so it is looked at once more, and the
    /// yes is only for what was shown.
    fn chief_approved(&mut self, chief: &str, order: Order, paid: bool, more: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        let (now, start) = self.chief_ready(chief, &order)?;
        start.right()?;
        if now != order {
            return Err("The model or the folder is another one by now. Try again.".into());
        }
        if start.paid && !paid {
            return Err("Its model costs money each time by now, and the person was not told that. Try again.".into());
        }
        let (works, begun) = self.parts.chief.busy(chief);
        room(works, begun)?;
        let (project, mode) = (order.folder.clone(), order.mode);
        let said = self.chief_begin(chief, order, window, cx)?;
        let c = &mut self.parts.chief;
        let folders = &mut c.kept.now.entry(chief.into()).or_default().folders;
        if !folders.contains(&project) {
            folders.push(project.clone());
        }
        if more {
            c.live.entry(chief.into()).or_default().more.push(More { folder: project, mode, left: MORE });
        }
        self.chief_keep(window, cx);
        Ok(said)
    }

    /// Lets those go that wait for a yes and are covered by the one that was just given.
    fn chief_covered(&mut self, chief: &str, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.parts.chief;
        let waits: Vec<_> = c.asked.extract_if(.., |a| a.call.chat == chief && matches!(a.what, What::Start(..))).collect();
        for asked in waits {
            let What::Start(order, _) = &asked.what else { continue };
            let goes = self.chief_ready(chief, order).is_ok_and(|(now, start)| now == *order && start.right() == Ok(Right::Goes));
            if !goes {
                self.parts.chief.asked.push(asked);
                continue;
            }
            let (works, begun) = self.parts.chief.busy(chief);
            let said = room(works, begun).and_then(|_| self.chief_begin(chief, order.clone(), window, cx));
            self.answer(&asked.ask, None, cx);
            self.answer_call(&asked.call, said);
        }
    }

    fn chief_begin(&mut self, chief: &str, order: Order, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        let (_, start) = self.chief_ready(chief, &order)?;
        let beside = self.chief_beside(chief, &order.folder);
        let from = self.chief_known(chief).map(|k| k.title.clone()).unwrap_or_default();
        let id = match order.agents {
            Some(size) => self.start_swarm(&order.folder, order.task.clone(), order.mode, size, false, None, window, cx)?,
            None => {
                let start = Start { folder: order.folder.clone(), model: order.model.clone(), mode: order.mode, text: told::letter(&from, &order.task), title: order.title.clone(), origin: CHILD, unpaid: true, ..Default::default() };
                self.start_chat(start, window, cx)?
            }
        };
        let c = &mut self.parts.chief;
        if start.covered && !(start.chief == Mode::Full && start.known) {
            c.covers(chief, &order.folder, &order).into_iter().for_each(|m| m.left -= 1);
        }
        let work = Work { id: id.clone(), title: order.title, folder: order.folder, model: order.model.unwrap_or_default(), at: now(), state: State::Working, ..Default::default() };
        let kept = c.kept.now.entry(chief.into()).or_default();
        kept.started.push(work);
        kept.begun += 1;
        self.chief_keep(window, cx);
        let beside = if beside.is_empty() { String::new() } else { format!(" Also at work in this folder: {}. Take care that they do not change the same files.", beside.join(", ")) };
        Ok(format!("Started. Its ID is {id}. Its result comes to you when your answer has ended, or use wait_for.{beside}"))
    }

    fn chief_may_tell(&self, chief: &str, id: &str) -> Result<Right, String> {
        let right = self.chief_target(chief, id)?.right(Deed::Tell)?;
        let c = &self.parts.chief;
        let work = c.started(chief).iter().find(|w| w.id == id).ok_or(GONE)?;
        if work.swarm() {
            return Err("A swarm takes no messages. Stop it and start another one, or start a chat.".into());
        }
        if self.chief_known(id).is_some_and(|k| k.plans) {
            return Err("The person has Plan first on in this chat, so it would only make a plan. Tell them, or start another chat.".into());
        }
        if c.kept.now.get(chief).is_some_and(|c| c.words >= WORDS) {
            return Err(format!("You have written {WORDS} messages, and that is all until the person writes in this chat again."));
        }
        if !work.works() && c.busy(chief).0 >= AT_ONCE {
            room(AT_ONCE, 0)?;
        }
        let its = self.chief_known(id).ok_or("This chat is no longer in Luma's list.")?.model.clone();
        self.chief_blind().or_else(|| spent(&self.state.snapshot, &its, now())).map_or(Ok(right), Err)
    }

    /// Why a chief starts nothing by itself while nobody knows how much of the plans is used.
    fn chief_blind(&self) -> Option<String> {
        self.blind(BLIND).then(|| "How much of the plans is used is not known, because Luma's core does not run or does not answer. Start nothing new. Tell the person, or go on without it.".into())
    }

    fn chief_tell(&mut self, chief: &str, id: &str, message: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        // The person may have thought about it for long.
        self.chief_may_tell(chief, id)?;
        let from = self.chief_known(chief).map(|k| k.title.clone()).unwrap_or_default();
        let letter = told::letter(&from, message);
        let works = self.parts.chief.work(id).is_some_and(|w| w.works());
        let open = self.chats.iter().any(|c| c.known.id == id && !c.loading());
        if open {
            self.put_in(id, letter, window, cx)?;
        } else {
            // Its past messages come first, or they would be missing on screen.
            self.open_unseen(id, window, cx)?;
            self.parts.chief.letters.push((id.into(), letter));
        }
        let c = &mut self.parts.chief;
        c.kept.now.entry(chief.into()).or_default().words += 1;
        if let Some(work) = c.work(id) {
            work.hears(works, now());
        }
        self.chief_keep(window, cx);
        Ok(if works { "It gets this at its next step." } else { "Sent. It is at work again." }.into())
    }

    /// The last answer of a chat or swarm, for the chief that may have it.
    fn chief_read(&mut self, call: Call, id: &str, part: usize, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        let own = self.parts.chief.started(&call.chat).iter().find(|w| w.id == id).cloned();
        let (title, project) = own.as_ref().map(|w| (w.title.clone(), w.folder.clone())).or_else(|| self.chief_name(id)).ok_or(GONE)?;
        let work = own.unwrap_or_else(|| Work { id: id.into(), title, folder: project, state: self.chief_state(id), ..Default::default() });
        if !work.works() && let Some(w) = self.parts.chief.kept.now.get_mut(&call.chat).and_then(|c| c.work(id)) {
            w.told = true;
            self.chief_keep(window, cx);
        }
        let show = move |(reply, error)| told::results_of(&told::Result { work: &work, reply, error }, part);
        if let Some(said) = self.chief_said(id) {
            return Ok(Some(show(said)));
        }
        let found = self.chief_recall(id, cx);
        cx.spawn(async move |this, cx| {
            let said = found.await;
            let _ = this.update(cx, |this, _| this.answer_call(&call, Ok(show(said))));
        })
        .detach();
        Ok(None)
    }

    /// The last answer of a chat or swarm and its error, as far as this window knows them.
    fn chief_said(&self, id: &str) -> Option<(String, String)> {
        let works = self.parts.chief.of(id).is_some_and(|(_, w)| w.works());
        self.parts.chief.said.get(id).filter(|_| !works).cloned().or_else(|| self.chief_says(id))
    }

    /// The same from the history, which has it after a restart too.
    fn chief_recall(&self, id: &str, cx: &mut Context<Self>) -> Task<(String, String)> {
        let turn = self.parts.chief.of(id).and_then(|(_, w)| w.turn);
        let found = self.history.ask(json!({ "op": "chief", "chat": id, "turn": turn }));
        cx.background_spawn(async move {
            let found = match found {
                Some(found) => found.await.unwrap_or_default(),
                None => Value::Null,
            };
            found["data"]["reply"].as_str().map_or((String::new(), "Nothing of it was saved.".into()), |reply| (reply.into(), String::new()))
        })
    }

    /// How a chat or swarm of somebody else stands.
    fn chief_state(&self, id: &str) -> State {
        if let Some(s) = self.board.find(id) {
            return match s.phase {
                Phase::Done => State::Done,
                _ if s.stopped() => State::Stopped,
                Phase::Failed => State::Failed,
                _ => State::Working,
            };
        }
        let last = self.last_of(id);
        match last.map(|m| m.end) {
            _ if last.is_some_and(|m| m.refused.as_ref().is_some_and(|r| r.sure)) => State::Refused,
            Some(End::Running) => State::Working,
            Some(End::Failed | End::CutOff) => State::Failed,
            Some(End::Stopped) => State::Stopped,
            _ => State::Done,
        }
    }

    /// What a chat or swarm that is in memory said last, and its error.
    fn chief_says(&self, id: &str) -> Option<(String, String)> {
        if let Some(s) = self.board.find(id) {
            // What the lead said before the end is its plan, and no answer.
            let reply = if s.phase == Phase::Done { s.lead.reply.trim() } else { "" };
            return Some((reply.into(), s.error.clone().unwrap_or_default()));
        }
        let out = self.chats.iter().find(|c| c.known.id == id && !c.loading()).and_then(Chat::outcome)?;
        Some((out.reply, out.error.unwrap_or_default()))
    }

    /// Something was sent to a chat of a chief, by the person or because it had waited there. Or the person has a chat or
    /// a swarm go on that had failed.
    fn chief_work_goes_on(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(work) = self.parts.chief.work(id) else { return };
        work.go_on();
        self.parts.chief.said.remove(id);
        self.chief_keep(window, cx);
    }

    /// The same for one that is seen at work, whatever set it going.
    fn chief_work_is_back(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.chief.work(id).is_some_and(|w| !w.works()) {
            self.chief_work_goes_on(id, window, cx);
        }
    }

    fn chief_child_ended(&mut self, chat: &str, turn: u64, status: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // An answer that is tried again ends without a new message.
        self.chief_work_is_back(chat, window, cx);
        let Some(open) = self.chats.iter().find(|c| c.known.id == chat) else { return };
        // A message that went into its answer makes two of it, and only the last one ends the work.
        let (runs, out) = (open.running(), open.outcome().unwrap_or_default());
        let last = open.messages.iter().rev().find(|m| m.end != End::Running);
        let (used, new) = (last.map_or(0, tokens), last.map_or(0, |m| fresh(m.used())));
        let c = &mut self.parts.chief;
        let Some(work) = c.work(chat) else { return };
        (work.tokens, work.spent) = (work.tokens + used, work.spent + new);
        if runs {
            return;
        }
        work.turn = Some(turn);
        c.said.insert(chat.into(), (out.reply, out.error.unwrap_or_default()));
        self.chief_settle(chat.into(), json!({ "op": "door", "turn": turn }), move |told| ended(told, status), window, cx);
    }

    fn chief_swarm_ended(&mut self, swarm: &str, well: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.board.find(swarm) else { return };
        let (stopped, used) = (s.stopped(), s.members().map(|m| m.tokens.0 + m.tokens.1 + m.tokens.2).sum());
        let new = s.members().map(|m| fresh(m.tokens)).sum();
        let said = self.chief_says(swarm).unwrap_or_default();
        let c = &mut self.parts.chief;
        // Stopping one that is over ends it a second time.
        let Some(work) = c.work(swarm).filter(|w| w.works()) else { return };
        (work.tokens, work.spent) = (used, new);
        c.said.insert(swarm.into(), said);
        let state = if well { State::Done } else if stopped { State::Stopped } else { State::Failed };
        self.chief_settle(swarm.into(), json!({ "op": "door_swarm", "swarm": swarm }), move |told| match (*told == true, state) {
            (true, State::Failed) => (State::Refused, false),
            (refused, _) => (state, refused && state == State::Done),
        }, window, cx);
    }

    /// Notes how something ended. The history looks at each answer first, so once it answers this it knows of a refusal.
    fn chief_settle(&mut self, id: String, ask: Value, how: impl FnOnce(&Value) -> (State, bool) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let (told, turn) = (self.history.ask(ask), self.parts.chief.work(&id).and_then(|w| w.turn));
        cx.spawn_in(window, async move |this, cx| {
            let told = match told {
                Some(told) => told.await.map_or(Value::Null, |mut told| told["data"].take()),
                None => Value::Null,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let c = &mut this.parts.chief;
                // Not if it goes on by now.
                if let Some(work) = c.work(&id).filter(|w| w.turn == turn) {
                    ((work.state, work.partly), work.ended) = (how(&told), now());
                    if work.refused() && let Some(chief) = c.of(&id).map(|(chief, _)| chief.clone()) {
                        c.kept.now.entry(chief).or_default().refused = true;
                    }
                }
                this.chief_keep(window, cx);
                this.chief_waits(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn chief_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chief_tidy(window, cx);
        self.chief_post(window, cx);
        self.chief_lost(window, cx);
        self.chief_waits(window, cx);
        let chiefs: Vec<_> = self.parts.chief.live.iter().filter(|(_, l)| l.calm).map(|(id, _)| id.clone()).collect();
        for chief in chiefs {
            self.chief_wake(&chief, window, cx);
        }
    }

    /// Sends the messages for chats that are open by now.
    fn chief_post(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (id, letter) in std::mem::take(&mut self.parts.chief.letters) {
            if self.chats.iter().any(|c| c.known.id == id && c.loading()) {
                self.parts.chief.letters.push((id, letter));
            } else if let Err(why) = self.put_in(&id, letter, window, cx) {
                self.parts.chief.said.insert(id.clone(), (String::new(), why));
                self.chief_over(&id, State::Failed, window, cx);
            }
        }
    }

    /// If the history could not note a message, nothing says that its answer ended. Nor does anything say that one is tried
    /// again. And the person can take a swarm away.
    fn chief_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let runs = self.chats.iter().filter(|c| c.running()).map(|c| c.known.id.clone()).collect::<Vec<_>>();
        runs.iter().for_each(|id| self.chief_work_is_back(id, window, cx));
        let c = &self.parts.chief;
        let works = |w: &&Work| w.works() && !c.letters.iter().any(|(id, _)| *id == w.id);
        let lost: Vec<_> = c.kept.now.values().flat_map(|c| &c.started).filter(works).filter(|w| match w.swarm() {
            // One whose file cannot be read now is not gone.
            true => self.board.find(&w.id).is_none() && !crate::undo::listed(&crate::hub::home(), &w.id),
            // An answer that was noted is on its way to be settled.
            false => !self.chats.iter().any(|c| c.known.id == w.id && (c.running() || c.loading())) && !c.said.contains_key(&w.id),
        }).map(|w| w.id.clone()).collect();
        for id in lost {
            let state = if id.starts_with(MARK) { State::Stopped } else { self.last_of(&id).map_or(State::Stopped, |_| self.chief_state(&id)) };
            if let Some(said) = self.chief_says(&id) {
                self.parts.chief.said.insert(id.clone(), said);
            }
            self.chief_over(&id, state, window, cx);
        }
    }

    fn chief_over(&mut self, id: &str, state: State, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.parts.chief;
        if let Some(work) = c.work(id) {
            (work.state, work.ended) = (state, now());
        }
        if state == State::Refused && let Some(chief) = c.of(id).map(|(chief, _)| chief.clone()) {
            c.kept.now.entry(chief).or_default().refused = true;
        }
        self.chief_keep(window, cx);
        cx.notify();
    }

    /// Answers the chiefs that wait for something that has ended, or have waited long enough.
    fn chief_waits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = &self.parts.chief;
        let over = |w: &Waiting| {
            let works = |id: &String| c.started(&w.call.chat).iter().any(|k| k.id == *id && k.works());
            // The person has something to say, so it does not sit there until the end.
            now() >= w.until || !w.ids.iter().any(works) || self.chats.iter().any(|k| k.known.id == w.call.chat && k.unsent())
        };
        let done: Vec<_> = (0..c.waiting.len()).rev().filter(|i| over(&c.waiting[*i])).collect();
        for i in done {
            let Waiting { call, ids, .. } = self.parts.chief.waiting.remove(i);
            let (still, ended): (Vec<_>, Vec<_>) = self.parts.chief.started(&call.chat).iter().filter(|w| ids.contains(&w.id)).cloned().partition(Work::works);
            let waits = still.iter().map(|w| format!("\n- {} ({}): {}", w.title, w.id, if self.chief_asks_person(&w.id) { "waits for an answer of the person" } else { "still at work" })).collect::<String>();
            let said = told::results(&self.chief_told(&ended), still.len());
            let said = [(!ended.is_empty()).then_some(said), (!waits.is_empty()).then(|| format!("Not done yet:{waits}"))].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
            self.chief_handed(&call.chat, &ended, window, cx);
            self.answer_call(&call, Ok(said));
        }
    }

    fn chief_told<'a>(&self, all: &'a [Work]) -> Vec<told::Result<'a>> {
        // What ended before Luma was closed is in the history, and read_result looks there.
        let away = || (String::new(), "read_result has its answer.".into());
        all.iter().map(|work| (work, self.chief_said(&work.id).unwrap_or_else(away))).map(|(work, (reply, error))| told::Result { work, reply, error }).collect()
    }

    fn chief_handed(&mut self, chief: &str, all: &[Work], window: &mut Window, cx: &mut Context<Self>) {
        let c = self.parts.chief.kept.now.entry(chief.into()).or_default();
        c.started.iter_mut().filter(|w| all.iter().any(|a| a.id == w.id)).for_each(|w| w.told = true);
        self.chief_keep(window, cx);
    }

    /// Results are told once their message reached the chief's model. If it was stopped before that, or taken back, they come
    /// again.
    fn chief_heard(&mut self, chief: &str, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.parts.chief;
        let Some(live) = c.live.get_mut(chief).filter(|l| l.brought.is_some()) else { return };
        let said = self.chats.iter().find(|c| c.known.id == chief).and_then(|c| c.messages.iter().rev().find(|m| live.brought.as_deref() == Some(m.prompt.as_ref())));
        let heard = said.map(Message::heard);
        live.brought.take_if(|_| heard != Some(false));
        c.kept.now.get_mut(chief).into_iter().flat_map(|c| &mut c.started).for_each(|w| w.brought(heard));
        self.chief_keep(window, cx);
    }

    /// What ended and was not told to its chief yet.
    fn chief_news_for(&self, chief: &str) -> Vec<Work> {
        self.parts.chief.started(chief).iter().filter(|w| !w.works() && !w.told).cloned().collect()
    }

    /// Whether results are brought to a chief by themselves. Not after an answer that did not end well, not over messages of
    /// the person that wait there, not while they went back in it, not with the last part of a plan, and not with a model that
    /// costs money if it had another one so far.
    pub fn chief_gets_results(&self, chief: &str) -> bool {
        let Some(own) = self.chief_known(chief).map(|k| k.model.clone()) else { return false };
        let (s, chat) = (&self.state.snapshot, self.chats.iter().find(|c| c.known.id == chief));
        if chat.is_some_and(Chat::went_back) {
            return false;
        }
        let model = chat.map_or(Some(own.clone()), |c| self.model_of(Some(c)));
        let goes = model.is_some_and(|m| spent(s, &m, now()).is_none() && (m == own || !paid(s, &m)));
        goes && !self.blind(BLIND) && self.parts.chief.live.get(chief).is_some_and(|l| l.calm) && !chat.is_some_and(Chat::unsent)
    }

    /// Whether a model refused something this chief started, and the person has not written to it since.
    pub fn chief_refused(&self, chief: &str) -> bool {
        self.parts.chief.kept.now.get(chief).is_some_and(|c| c.refused)
    }

    /// What this chief set going since then and is still at work, with the models that work there now.
    pub fn chief_at_work(&self, chief: &str, since: u64) -> Vec<(String, Vec<String>)> {
        let models = |w: &Work| match self.board.find(&w.id) {
            Some(s) => s.members().filter(|m| m.state == crate::squad::State::Running).map(|m| m.model.clone()).collect(),
            None => self.chief_known(&w.id).map(|k| k.model.clone()).into_iter().collect(),
        };
        self.parts.chief.started(chief).iter().filter(|w| w.works_since(since)).map(|w| (w.id.clone(), models(w))).collect()
    }

    /// The tokens of all that a chief started, without those a service still knew, and with the answers that are still
    /// being written.
    pub fn chief_used(&self, chief: &str) -> u64 {
        let running = |id: &str| self.chats.iter().find(|c| c.known.id == id).and_then(|c| c.messages.last()).filter(|m| m.end == End::Running).map_or(0, |m| fresh(m.used()));
        let used = |w: &Work| match self.board.find(&w.id).filter(|_| w.works()) {
            Some(s) => s.members().map(|m| fresh(m.tokens)).sum(),
            // It is added once it has ended.
            None => w.spent + if w.works() { running(&w.id) } else { 0 },
        };
        self.parts.chief.started(chief).iter().map(used).sum()
    }

    /// Whether a chief started this.
    pub fn chief_started(&self, id: &str) -> bool {
        self.parts.chief.of(id).is_some()
    }

    /// Whether this chief still has something at work, or a result that it did not get yet.
    pub fn chief_expects(&self, chief: &str) -> bool {
        self.parts.chief.started(chief).iter().any(|w| w.works() || !w.told && w.state != State::Stopped)
    }

    /// Whether a chief goes on after this ended: the chief itself, or something it started whose result it gets. The
    /// person hears of the end then, and not of each part.
    pub fn chief_goes_with(&self, id: &str) -> bool {
        match self.parts.chief.of(id) {
            Some((chief, _)) => self.chats.iter().any(|c| c.known.id == *chief && c.running()) || self.chief_gets_results(chief),
            None => self.chief_expects(id),
        }
    }

    /// Brings a chief at rest its results, if it is time.
    fn chief_wake(&mut self, chief: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (new, c) = (self.chief_news_for(chief), &self.parts.chief);
        // What was stopped has no result. It is told with the next one that does.
        let Some(first) = new.iter().filter(|w| w.state != State::Stopped).map(|w| w.ended).min() else { return };
        let (others, woke) = (c.started(chief).iter().any(Work::works), c.live.get(chief).and_then(|l| l.woke));
        if due(first, others, woke, now()) && self.chief_gets_results(chief) {
            self.chief_bring(chief, &new, window, cx);
        }
    }

    /// Gives a chief these results as a message, which it answers. It has to be open for that, and at rest.
    fn chief_bring(&mut self, chief: &str, new: &[Work], window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.iter().find(|c| c.known.id == chief) else {
            if let Err(why) = self.open_unseen(chief, window, cx) {
                // It is said once, and then the person sees to it.
                self.parts.chief.live.get_mut(chief).into_iter().for_each(|l| l.calm = false);
                self.fail(why, window, cx);
            }
            return;
        };
        if new.is_empty() || chat.running() || chat.loading() {
            return;
        }
        let missing: Vec<_> = new.iter().filter(|w| self.chief_said(&w.id).is_none()).map(|w| w.id.clone()).collect();
        if !missing.is_empty() {
            let (found, chief): (Vec<_>, _) = (missing.iter().map(|id| self.chief_recall(id, cx)).collect(), chief.to_string());
            cx.spawn_in(window, async move |this, cx| {
                let found = join_all(found).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.parts.chief.said.extend(missing.into_iter().zip(found));
                    this.chief_bring(&chief, &this.chief_news_for(&chief), window, cx);
                });
            })
            .detach();
            return;
        }
        let Some(model) = self.model_of(Some(chat)) else { return self.fail(self.no_model().into(), window, cx) };
        let still = self.parts.chief.started(chief).iter().filter(|w| w.works()).count();
        let (about, text) = told::news(&self.chief_told(new), still);
        let brought = about.clone();
        let sent = self.tell(chief, &model, Say { text, about, effort: None, pictures: vec![] }, window, cx);
        let live = self.parts.chief.live.entry(chief.into()).or_default();
        (live.calm, live.woke, live.brought) = (false, Some(now()), sent.is_ok().then_some(brought));
        match sent {
            Ok(()) => {
                let c = self.parts.chief.kept.now.entry(chief.into()).or_default();
                c.started.iter_mut().filter(|w| new.iter().any(|n| n.id == w.id)).for_each(|w| w.on_way = true);
                self.chief_handed(chief, new, window, cx);
            }
            Err(why) => self.fail(why, window, cx),
        }
    }

    /// Full access is given at the PC, unless the person allowed it for phones, and a yes to a chief can give it too.
    pub fn chief_lets_phone(&self, chat: &str, key: &str, reply: &Reply) -> Result<(), String> {
        let asked = self.parts.chief.asked.iter().find(|a| a.ask.chat == chat && crate::chat::asked(&a.ask)["key"] == key);
        if asked.is_some_and(|a| a.gives_all(reply)) && !self.phone_gives_all() { Err(NOT_ALL.into()) } else { Ok(()) }
    }

    /// The folders, routes and models there are for a chief.
    fn chief_folders(&self, chief: &str) -> String {
        let (s, own) = (&self.state.snapshot, self.chief_known(chief));
        let known = |path: &String| own.is_some_and(|k| k.project == *path) || self.parts.chief.kept.now.get(chief).is_some_and(|c| c.folders.contains(path));
        let folders: String = tools::names(&self.saved.projects).into_iter().map(|(name, path)| format!("\n- {name}{}", if own.is_some_and(|k| k.project == *path) { " (this chat's own)" } else if known(path) { "" } else { " (the person is asked first)" })).collect();
        let routes: String = s.categories.iter().filter_map(|(id, r)| {
            let model = r.resolved.chain.iter().find(|step| step.ready).map(|step| format!("{}/{}", step.provider, step.model))?;
            (!paid(s, &model)).then(|| format!("\n- {id}: {model}{}", if r.description.is_empty() { String::new() } else { format!(", {}", tools::title(&r.description)) }))
        }).collect();
        let models: String = s.choices().iter().filter(|m| !paid(s, m)).take(MODELS).map(|m| format!("\n- {m}")).collect();
        let part = |head: &str, list: String| if list.is_empty() { String::new() } else { format!("\n\n{head}:{list}") };
        let (mode, model) = own.map(|k| (k.may(), k.model.clone())).unwrap_or_default();
        format!("Folders:{folders}{}{}\n\nYour own model is {model}. This chat has the access \"{}\", and what you start never gets more. {AT_ONCE} can work at once.", part("Routes, each with its model", routes), part("Models", models), mode.name())
    }

    /// What a chief started, and what else there is in the folders it may work in.
    fn chief_list(&self, chief: &str, wanted: Option<&str>) -> Result<String, String> {
        let only = wanted.map(|w| tools::which(&self.saved.projects, w)).transpose()?;
        let here = |path: &String| only.is_none_or(|o| o == path);
        let c = &self.parts.chief;
        let line = |id: &str, title: &str, project: &str, state: &str| format!("\n- {id}: \"{}\" in {}, {state}", told::safe(&tools::title(title)), folder(project));
        let state = |id: &str, state: &'static str| if self.chief_asks_person(id) { "waits for an answer of the person" } else { state };
        let all: Vec<_> = latest(c.started(chief)).into_iter().filter(|w| here(&w.folder)).collect();
        let more = all.len().saturating_sub(OWN);
        let own: String = all.iter().take(OWN).map(|w| line(&w.id, &w.title, &w.folder, state(&w.id, w.told()))).chain((more > 0).then(|| format!("\n- and {more} older ones"))).collect();
        let mine = self.chief_known(chief).map(|k| k.project.clone()).unwrap_or_default();
        let open = |path: &String| *path == mine || c.kept.now.get(chief).is_some_and(|c| c.folders.contains(path));
        let foreign = |id: &str| id != chief && !c.started(chief).iter().any(|w| w.id == id);
        // One that is not open could have ended in any way.
        let named = |id: &str| if self.board.find(id).is_none() && self.last_of(id).is_none() { "at rest" } else { Work { state: self.chief_state(id), ..Default::default() }.told() };
        let chats = self.saved.chats.iter().filter(|k| k.own() && foreign(&k.id)).map(|k| (&k.id, &k.title, &k.project));
        let swarms = self.board.all.iter().filter(|s| foreign(&s.id)).map(|s| (&s.id, &s.goal, &s.project));
        let others: String = chats.chain(swarms).filter(|(_, _, path)| open(path) && here(path)).take(OTHERS).map(|(id, title, path)| line(id, title, path, state(id, named(id)))).collect();
        let closed = only.is_some_and(|o| !open(o));
        let none = |list: String, words: &str| if list.is_empty() { format!(" {words}") } else { list };
        let others = if closed { " The person has not let you work in this folder yet.".into() } else { none(others, "nothing") };
        Ok(format!("You started:{}\n\nOthers, which you can only read, and only after the person says yes:{others}", none(own, "nothing yet")))
    }
}

#[cfg(test)]
mod tests {
    use super::{Ask, Asked, Call, Chief, Form, Instant, Kind, Known, Mode, More, NO, Order, Reply, Saved, Snapshot, State, What, Work, YES, YES_MORE, due, gone, json, latest, model, spent, wanted};
    use std::collections::BTreeMap;

    #[test]
    fn results_that_end_together_come_together() {
        // Nothing else is at work, so there is nothing to wait for.
        assert!(due(100_000, false, None, 100_000));
        assert!(!due(100_000, true, None, 119_999) && due(100_000, true, None, 120_000));
        // At most once a minute, whatever ended.
        assert!(!due(100_000, false, Some(90_000), 149_999) && due(100_000, false, Some(90_000), 150_000));
        assert!(!due(100_000, true, Some(100_000), 130_000));
        // The clock was set back by an hour after they ended, or after the last ones were brought.
        assert!(due(3_700_000, true, None, 100_000) && due(100_000, false, Some(3_700_000), 100_000));
    }

    #[test]
    fn a_model_that_costs_money_is_never_taken_unasked() {
        let account = |kind: &str| json!({ "enabled": true, "display_name": "x", "profiles": [{ "name": "default", "ready": true, "credential_type": kind, "models": [{ "id": "one" }, { "id": "two" }] }], "account_count": 1, "credential_type": kind });
        let s: Snapshot = serde_json::from_value(json!({
            "providers": { "ollama": account("api_key"), "openrouter": account("api_key") },
            "categories": { "coding": { "label": "Coding", "resolved": { "chain": [{ "provider": "ollama", "model": "two", "ready": true }] } }, "dear": { "resolved": { "chain": [{ "provider": "openrouter", "model": "one", "ready": true }] } }, "empty": {} },
        })).unwrap();
        assert_eq!(model(&s, None, "ollama/one"), Ok(("ollama/one".into(), false)));
        assert_eq!(model(&s, Some("Coding"), "ollama/one"), Ok(("ollama/two".into(), false)));
        assert_eq!(model(&s, Some("ollama/two"), "ollama/one"), Ok(("ollama/two".into(), false)));
        for dear in ["dear", "openrouter/one"] {
            assert!(model(&s, Some(dear), "ollama/one").unwrap_err().contains("only the person can choose"), "{dear}");
        }
        // The person chose it for the chief itself, so another chat may have it, but it is known to cost money.
        assert_eq!(model(&s, None, "openrouter/one"), Ok(("openrouter/one".into(), true)));
        assert!(model(&s, Some("openrouter/two"), "openrouter/one").is_err());
        assert!(model(&s, Some("empty"), "ollama/one").unwrap_err().contains("no model now"));
        assert!(model(&s, Some("ollama/none"), "ollama/one").unwrap_err().contains("no model"));
    }

    #[test]
    fn the_last_part_of_a_plan_is_left_for_the_person() {
        let used = |percent: u8| -> Snapshot { serde_json::from_value(json!({ "omp": { "quotas": [{ "provider": "anthropic", "label": "Claude 5 Hour", "usedPct": percent, "resetsAt": "2030-01-01T10:00:00Z" }] } })).unwrap() };
        assert!(spent(&used(79), "anthropic/opus", 0).is_none() && spent(&used(80), "xai/grok", 0).is_none());
        assert!(spent(&used(80), "anthropic/opus", 0).unwrap().contains("80 % or more"));
    }

    #[test]
    fn only_what_the_model_itself_wrote_is_its_own() {
        let said = |role: &str, kind: &str, name: &str| json!({ "type": "message_end", "message": { "role": role, "content": [{ "type": "text", "text": "start_chat" }, { "type": kind, "id": "c1", "name": name }] } });
        assert_eq!(wanted(&said("assistant", "toolCall", "start_chat")).collect::<Vec<_>>(), [("c1".to_string(), "start_chat".to_string())]);
        for other in [said("user", "toolCall", "start_chat"), said("toolResult", "toolCall", "stop"), said("assistant", "text", "stop"), said("assistant", "toolCall", "bash"), json!({ "message": { "content": "start_chat" } })] {
            assert_eq!(wanted(&other).count(), 0, "{other}");
        }
    }

    #[test]
    fn a_result_is_told_once_the_model_has_it() {
        let on_way = || Work { state: State::Done, told: true, on_way: true, ..Default::default() };
        let after = |change: &dyn Fn(&mut Work)| {
            let mut work = on_way();
            change(&mut work);
            (work.told, work.on_way)
        };
        assert_eq!(after(&|w| w.brought(Some(true))), (true, false));
        // Stopped before that, it comes again, and so does one that was taken back or that was on its way when Luma closed.
        assert_eq!(after(&|w| w.brought(Some(false))), (false, true));
        assert_eq!((after(&|w| w.brought(None)), after(&Work::reopened)), ((false, false), (false, false)));
        // Tried again, it arrives.
        assert_eq!(after(&|w| [Some(false), Some(true)].into_iter().for_each(|heard| w.brought(heard))), (true, false));
        // The chief sent it back to work in that same answer, so what comes now is news.
        assert_eq!(after(&|w| { w.hears(false, 1); w.brought(Some(true)) }), (false, false));
        let mut told = Work { state: State::Working, told: true, ..Default::default() };
        told.reopened();
        assert!(told.told && told.state == State::Stopped);
    }

    #[test]
    fn a_message_to_an_old_chat_sets_it_going_anew() {
        let mut work = Work { at: 5, state: State::Done, told: true, ..Default::default() };
        assert!(!work.works_since(0));
        // Its answer begins with the message, before anything is noted here.
        work.go_on();
        work.hears(false, 100);
        assert!(work.works_since(90) && !work.works_since(101) && !work.told && work.at == 5);
        // It was at work for something else before that, and only takes the message in.
        let mut busy = Work { at: 5, state: State::Working, ..Default::default() };
        busy.hears(true, 100);
        assert!(busy.works_since(5) && !busy.works_since(90));
    }

    #[test]
    fn a_use_counts_before_the_message_has_ended() {
        let piece = |role: &str, key: &str| json!({ "type": "message_update", "message": { "role": role }, "assistantMessageEvent": { "type": "toolcall_end", key: { "type": "toolCall", "id": "c1", "name": "stop" } } });
        for key in ["block", "toolCall"] {
            assert_eq!(wanted(&piece("assistant", key)).collect::<Vec<_>>(), [("c1".to_string(), "stop".to_string())]);
            assert_eq!(wanted(&piece("toolResult", key)).count(), 0);
        }
        assert_eq!(wanted(&json!({ "type": "message_update", "message": { "role": "assistant" }, "assistantMessageEvent": { "type": "text_delta", "delta": "stop" } })).count(), 0);
    }

    #[test]
    fn what_is_tried_again_is_told_again_unless_it_was_fine() {
        let after = |state: State, told: bool| {
            let mut work = Work { state, told, partly: true, turn: Some(3), ..Default::default() };
            work.go_on();
            assert_eq!((work.state, work.partly, work.turn), (State::Working, false, None));
            work.told
        };
        assert!([State::Failed, State::Stopped, State::Refused].iter().all(|s| !after(*s, true) && !after(*s, false)));
        assert!(after(State::Done, true) && !after(State::Done, false));
        // What the chief stopped itself needs no result, also while it still winds down.
        assert!(after(State::Working, true) && !after(State::Working, false));
    }

    #[test]
    fn a_chief_is_forgotten_only_when_the_person_took_it_away() {
        let kept = BTreeMap::from([("a".to_string(), Chief::default()), ("b".to_string(), Chief::default())]);
        let saved = |ids: &[&str]| {
            let mut saved = Saved::default();
            saved.chats.extend(ids.iter().map(|id| Known { id: (*id).into(), ..Default::default() }));
            saved
        };
        assert_eq!(gone(&kept, &saved(&["a", "x"])), ["b"]);
        assert!(gone(&kept, &saved(&["a", "b"])).is_empty());
        // The list of chats was lost, and what is known of chiefs is not to be lost with it.
        assert!(gone(&kept, &saved(&[])).is_empty());
    }

    #[test]
    fn what_works_comes_first_and_then_the_latest() {
        let work = |id: &str, at: u64, state: State| Work { id: id.into(), at, state, ..Default::default() };
        let all = [work("a", 1, State::Done), work("b", 2, State::Working), work("c", 3, State::Failed), work("d", 4, State::Working)];
        assert_eq!(latest(&all).iter().map(|w| w.id.as_str()).collect::<String>(), "dbca");
    }

    #[test]
    fn a_yes_from_a_phone_gives_full_access_only_as_the_person_set_it() {
        let asked = |what: What| Asked {
            ask: Ask { id: "chief-1".into(), chat: "a".into(), at: Instant::now(), text: String::new(), options: [YES, YES_MORE, NO].map(String::from).into(), kind: Kind::Approval, call: String::new(), form: Form::default() },
            call: Call { chat: "a".into(), id: "1".into() },
            what,
        };
        let gives = |a: &Asked| [0, 1, 2, 3].map(|i| a.gives_all(&Reply::Choice(i)));
        assert_eq!(gives(&asked(What::Start(order("D:\\a", Mode::Full, None), false))), [true, true, false, false]);
        assert_eq!(gives(&asked(What::Start(order("D:\\a", Mode::Ask, None), false))), [false; 4]);
        assert_eq!(gives(&asked(What::Read { id: "x".into(), part: 0 })), [false; 4]);
    }

    fn order(folder: &str, mode: Mode, agents: Option<usize>) -> Order {
        Order { folder: folder.into(), title: "t".into(), task: "x".into(), model: None, mode, agents }
    }

    #[test]
    fn one_yes_covers_only_more_of_the_same() {
        let yes = More { folder: "D:\\a".into(), mode: Mode::Ask, left: 1 };
        let covers = |yes: &More, folder: &str, mode: Mode, agents: Option<usize>| yes.covers(folder, &order(folder, mode, agents));
        assert!(covers(&yes, "D:\\a", Mode::Read, None) && covers(&yes, "D:\\a", Mode::Ask, None));
        assert!(!covers(&yes, "D:\\a", Mode::Full, None) && !covers(&yes, "D:\\b", Mode::Read, None) && !covers(&yes, "D:\\a", Mode::Read, Some(2)));
        assert!(!covers(&More { left: 0, ..yes }, "D:\\a", Mode::Read, None));
    }

    #[test]
    fn what_was_started_is_read_again_as_it_was() {
        let work = Work { id: "a".into(), state: State::Refused, at: 5, told: true, ..Default::default() };
        let all = BTreeMap::from([("chief".to_string(), Chief { started: vec![work.clone()], folders: vec!["D:\\a".into()], begun: 3, words: 1, refused: true, ..Default::default() })]);
        let back: BTreeMap<String, Chief> = serde_json::from_str(&serde_json::to_string(&all).unwrap()).unwrap();
        assert_eq!((&back["chief"].started, &back["chief"].folders), (&vec![work], &vec!["D:\\a".to_string()]));
        // One that is not whole does no harm.
        assert_eq!(serde_json::from_str::<Chief>(r#"{"started":[{"id":"x"}]}"#).unwrap().started[0].state, State::Stopped);
    }
}
