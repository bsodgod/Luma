//! The shelf: pictures, tables, charts and files that answers made, under the answer itself and together on a page.
//! `paths.rs` has the rules for what a click may open, `show.rs` the tool that takes tables and charts, `chart.rs` draws
//! them, `copies.rs` keeps the pictures, and `shelf.mjs` remembers all of it beside the history.

mod chart;
mod copies;
mod paths;
mod show;
mod told;
pub mod view;

pub use paths::{code, link, prose, tag};

use crate::chat::End;
use crate::features::{BARE, Event, Feature, HostTool, Phone, Sheet};
use crate::look::folder;
use crate::omp::plain;
use crate::saved::Known;
use crate::{Page, Luma};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use paths::File;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use view::Preview;

const ID: &str = "shelf";
pub const PAGE: Page = Page::More(ID);

pub const FEATURE: Feature = Feature {
    id: ID,
    page: Some(Sheet {
        name: "Shelf",
        title: "Shelf",
        about: "Pictures, tables and files from the answers in all folders.",
        icon: "shelving-unit",
        project: false,
        key: "alt-shift-r",
        draw: Luma::shelf_page,
        actions: None,
        badge: None,
        menu: None,
        opened: Some(|this, _, cx| {
            this.parts.shelf.most = view::STEP;
            this.shelf_list(cx);
        }),
    }),
    beat: Some(Luma::shelf_beat),
    news: Some(Luma::shelf_news),
    dialog: Some((Luma::shelf_preview, |this| this.parts.shelf.open = None)),
    phone: Some(Phone { told: Luma::shelf_told, act: Luma::shelf_from_phone }),
    tools: &[HostTool {
        name: SHOW,
        label: "Show",
        about: show::ABOUT,
        takes: show::takes,
        looks: true,
        whose: collects,
        // The table itself is taken from the frame, which knows the call as the answer does, and comes right after this.
        run: |this, call, args, _, _| {
            let full = this.parts.shelf.doing.iter().any(|d| d.chat == call.chat && d.turn.is_none() && d.made.len() >= MANY);
            let said = |t: show::Table| format!("The person sees it under your answer: {} with {}. Do not repeat its numbers.", t.kind.word(), many(t.rows.len(), "row"));
            this.answer_call(&call, if full { Err(format!("An answer shows {MANY} things at most. Write the rest into a file.")) } else { show::read(args).map(said) });
        },
    }],
    ..BARE
};

const SHOW: &str = "show";
/// What a phone gets of the list.
const STEP_PHONE: usize = 60;
/// Pictures that came with one answer, and files it made.
const MANY: usize = 40;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// A clock of a disk can be a little behind.
const SLACK: Duration = Duration::from_secs(2);
/// Kinds of files that are a result, and those that are one only if the answer names them. Many a project has these too.
const RESULTS: [&str; 7] = ["md", "pdf", "html", "htm", "csv", "docx", "xlsx"];
const NAMED: [&str; 2] = ["json", "txt"];
const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Picture,
    Table,
    Bars,
    Line,
    #[default]
    File,
}

impl Kind {
    /// It is made of rows.
    fn rows(self) -> bool {
        matches!(self, Self::Table | Self::Bars | Self::Line)
    }

    fn chart(self) -> bool {
        matches!(self, Self::Bars | Self::Line)
    }

    fn word(self) -> &'static str {
        match self {
            Self::Picture => "a picture",
            Self::Table => "a table",
            Self::Bars | Self::Line => "a chart",
            Self::File => "a file",
        }
    }
}

/// One thing that came with an answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    /// Nothing until it is saved.
    id: u64,
    ts: u64,
    /// The folder of its chat.
    project: String,
    chat: String,
    /// The tool use it came from.
    call: String,
    model: String,
    kind: Kind,
    name: String,
    /// The file it is, from the chat's folder on.
    path: String,
    /// The name of the copy of a picture.
    hash: String,
    size: u64,
    star: bool,
    /// The answer made it, and did not only look at it.
    made: bool,
    /// The file was not there before.
    fresh: bool,
    columns: Vec<String>,
    /// Only the first ones, for a long table in a list. `total` says how many there are.
    rows: Vec<Vec<String>>,
    total: usize,
}

/// An answer that is being written, or was a moment ago, and what came with it so far.
struct Doing {
    number: u64,
    /// The chat's ID here. The history knows a member of a swarm by its place instead.
    chat: String,
    key: String,
    project: String,
    model: String,
    since: SystemTime,
    /// The history's number of the message, once the answer ended.
    turn: Option<u64>,
    /// Its last tool use. What only the words of the answer name belongs to that one, or nobody would find it again.
    last: String,
    /// Pictures and files that are being looked at.
    waits: usize,
    made: Vec<Rc<Item>>,
    /// Files the model wrote itself, each with its tool use.
    writes: Vec<(String, String)>,
    /// What a picture was asked to be, by the tool use.
    names: HashMap<String, String>,
}

/// An answer with links to the files it names.
struct Read {
    source: String,
    text: SharedString,
    files: Arc<[File]>,
    /// Something happened since that may have made or removed files.
    old: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Listed {
    items: Vec<Rc<Item>>,
    found: usize,
    total: usize,
}

/// What this page remembers.
pub struct Shelf {
    /// What came with the answers of the chats that were on screen, by the history's name of the chat.
    chats: HashMap<String, Vec<Rc<Item>>>,
    doing: Vec<Doing>,
    count: u64,
    /// The chat whose answers are in `read`, by their places.
    reads: String,
    read: HashMap<usize, Read>,
    find: Entity<InputState>,
    pick: &'static str,
    most: usize,
    listed: Listed,
    /// Counts the questions to the history, so that a late answer is not taken for a new one.
    asked: usize,
    open: Option<Preview>,
    over: chart::Over,
    tidied: Option<Instant>,
    _typing: Subscription,
}

impl Shelf {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search the shelf…"));
        let _typing = cx.subscribe_in(&find, window, |this, _, event: &InputEvent, _, cx| if matches!(event, InputEvent::Change) { this.shelf_list(cx) });
        Self {
            chats: HashMap::new(),
            doing: vec![],
            count: 0,
            reads: String::new(),
            read: HashMap::new(),
            find,
            pick: "",
            most: view::STEP,
            listed: Listed::default(),
            asked: 0,
            open: None,
            over: None,
            tidied: None,
            _typing,
        }
    }
}

/// Whether what its answers make is for the person. A chat that is hidden belongs to a feature, which shows what it needs
/// itself. Only a job's is like any other, and hidden so that the list of chats stays short.
fn collects(chat: &Known) -> bool {
    !chat.hidden || chat.origin == crate::jobs::ID
}

/// The history's name of a chat. A member of a swarm has its place there.
fn key(chat: &Known) -> &str {
    if chat.swarm.is_empty() { &chat.id } else { &chat.swarm }
}

/// What to call a picture that has no file.
fn called(tool: &str, asked: Option<&String>) -> String {
    let words = asked.map(|a| plain(&a.split_whitespace().take(12).collect::<Vec<_>>().join(" "))).unwrap_or_default();
    match tool {
        _ if !words.is_empty() => words.chars().take(80).collect(),
        "browser" | "computer" | "use_computer" => "Screenshot".into(),
        _ => "Picture".into(),
    }
}

/// These only look at what is there, so a picture from them is not what the answer made.
fn looks(tool: &str) -> bool {
    matches!(tool, "read" | "browser" | "computer" | "use_computer") || tool.contains("screenshot")
}

/// Puts something to the rest, unless the same picture is there.
fn put(made: &mut Vec<Rc<Item>>, new: Item) {
    let Some(same) = made.iter_mut().find(|i| !new.hash.is_empty() && i.hash == new.hash) else {
        if made.len() < MANY {
            made.push(Rc::new(new));
        }
        return;
    };
    // The one that has a file says more.
    let made = same.made || new.made;
    if same.path.is_empty() && !new.path.is_empty() {
        *same = Rc::new(Item { call: same.call.clone(), ..new });
    }
    Rc::make_mut(same).made = made;
}

/// The files that an answer made since it began: those it wrote with a tool, and those it names. Pictures get a copy.
fn results(project: &str, writes: &[(String, String)], reply: &str, since: SystemTime) -> Vec<(Item, Option<String>)> {
    let wrote = writes.iter().filter_map(|(call, path)| Some((call.clone(), paths::find(project, path)?)));
    let named = paths::linked(project, reply).1.into_iter().map(|file| (String::new(), file));
    let mut all: Vec<(String, File, bool)> = vec![];
    for (call, file) in wrote.chain(named) {
        let says = call.is_empty();
        match all.iter_mut().find(|(_, known, _)| known.path == file.path) {
            Some((_, _, named)) => *named |= says,
            None => all.push((call, file, says)),
        }
    }
    let begin = since - SLACK;
    let look = |(call, file, named): (String, File, bool)| {
        let kind = paths::kind(&file.name);
        let picture = PICTURES.contains(&kind.as_str());
        let is = std::fs::metadata(&file.path).ok()?;
        let after = |time: std::io::Result<SystemTime>| time.is_ok_and(|t| t >= begin);
        let (fresh, changed) = (after(is.created()), after(is.modified()));
        // What lies in a folder of a tool is no result, such as `.git` or `node_modules`.
        let inner = file.name.split('\\').any(|s| s.starts_with('.') || matches!(s, "node_modules" | "target"));
        if !file.inside || inner || !(fresh || changed) || !(picture || RESULTS.contains(&kind.as_str()) || named && NAMED.contains(&kind.as_str())) {
            return None;
        }
        // A picture that was drawn anew is a new one, wherever it is kept.
        let item = Item { call, kind: Kind::File, name: folder(&file.name), path: file.name, size: is.len(), made: true, fresh: fresh || picture, ..Default::default() };
        if !picture {
            return Some((item, None));
        }
        Some(match copies::from_file(&file.path).and_then(|bytes| copies::keep(&bytes)) {
            Ok(hash) => (Item { kind: Kind::Picture, hash, ..item }, None),
            Err(why) => (item, Some(why)),
        })
    };
    all.into_iter().filter(|(_, f, _)| f.inside).filter_map(look).take(MANY).collect()
}

/// What a click on a link does, for the person to see before they do it.
fn hint(files: &[File], url: &str) -> String {
    match paths::meant(files, url) {
        Some(file) if file.opens => format!("Open {}", file.name),
        Some(file) => format!("Show {} in Explorer", file.name),
        None => plain(&url.chars().take(300).collect::<String>()),
    }
}

impl Luma {
    /// Asks the history for something of the shelf.
    fn shelf_ask(&self, ask: Value, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Value, &mut Context<Self>) + 'static) -> bool {
        let Some(answer) = self.history.ask(ask) else { return false };
        cx.spawn(async move |this, cx| {
            let Ok(mut answer) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                then(this, answer["data"].take(), cx);
                cx.notify();
            });
        })
        .detach();
        true
    }

    fn shelf_beat(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // An answer whose chat is gone never ends.
        let there = |chat: &str| self.chats.iter().any(|c| c.known.id == chat);
        self.parts.shelf.doing.retain(|d| d.turn.is_some() || there(&d.chat));
        if self.history.stopped.is_some() || self.parts.shelf.tidied.is_some_and(|t| t.elapsed() < DAY) {
            return;
        }
        self.parts.shelf.tidied = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            let files = cx.background_spawn(async { copies::old() }).await;
            let _ = this.update(cx, |this, cx| {
                let asked = this.shelf_ask(json!({ "op": "shelf_tidy", "files": files }), cx, |_, gone, cx| {
                    let gone: Vec<String> = serde_json::from_value(gone).unwrap_or_default();
                    cx.background_spawn(async move { copies::drop_all(&gone) }).detach();
                });
                // The history is not there yet, so it is tried again.
                if !asked {
                    this.parts.shelf.tidied = None;
                }
            });
        })
        .detach();
    }

    fn shelf_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } => self.shelf_frame(chat, raw, window, cx),
            Event::Ended { chat, turn, .. } => self.shelf_ended(chat, *turn, window, cx),
            Event::Shown { chat } => {
                if self.parts.shelf.reads != *chat {
                    self.parts.shelf.read.clear();
                    self.parts.shelf.reads = chat.to_string();
                }
                self.parts.shelf.over = None;
                self.parts.shelf.chats.retain(|own, _| self.chats.iter().any(|c| key(&c.known) == own));
                let Some(key) = self.chat().map(|c| key(&c.known).to_string()) else { return };
                self.shelf_of(key, cx);
            }
            _ => {}
        }
    }

    /// Asks for all that came with the answers of a chat, by the history's name of it.
    pub fn shelf_of(&self, key: String, cx: &mut Context<Self>) {
        self.shelf_ask(json!({ "op": "shelf_of", "chat": key }), cx, move |this, all, cx| this.shelf_has(key, all, cx));
    }

    /// What the history has of a chat.
    fn shelf_has(&mut self, key: String, all: Value, cx: &mut Context<Self>) {
        let Ok(all) = serde_json::from_value::<Vec<Rc<Item>>>(all) else { return };
        if all.is_empty() && self.parts.shelf.chats.remove(&key).is_none_or(|was| was.is_empty()) {
            return;
        }
        self.parts.shelf.chats.insert(key, all);
        self.shelf_grew(cx);
    }

    /// Something is under an answer of the chat on screen that was not there, so it is higher or lower now.
    fn shelf_grew(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.chat() else { return };
        let has = |m: &crate::chat::Message| self.shelf_items(chat, m).next().is_some();
        let places: Vec<usize> = chat.messages.iter().enumerate().filter(|(_, m)| has(m)).map(|(i, _)| i).collect();
        self.scroller.update(cx, |s, cx| places.into_iter().for_each(|i| { s.remeasure_items(i..i + 1, cx); }));
        cx.notify();
    }

    /// The answer that is being written in a chat.
    fn shelf_doing(&mut self, chat: &str) -> Option<&mut Doing> {
        let at = self.parts.shelf.doing.iter().position(|d| d.chat == chat && d.turn.is_none());
        let at = match at {
            Some(at) => at,
            None => {
                let known = self.chats.iter().map(|c| &c.known).find(|k| k.id == chat && collects(k))?;
                // What still comes after the person stopped an answer belongs to none.
                let model = self.last_of(chat).filter(|m| m.end == End::Running)?.model.to_string();
                let doing = Doing {
                    number: self.parts.shelf.count,
                    chat: chat.into(),
                    key: key(known).into(),
                    project: known.project.clone(),
                    model,
                    since: SystemTime::now(),
                    turn: None,
                    last: String::new(),
                    waits: 0,
                    made: vec![],
                    writes: vec![],
                    names: HashMap::new(),
                };
                self.parts.shelf.count += 1;
                self.parts.shelf.doing.push(doing);
                self.parts.shelf.doing.len() - 1
            }
        };
        self.parts.shelf.doing.get_mut(at)
    }

    fn shelf_frame(&mut self, chat: &str, raw: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let (tool, call) = (raw["toolName"].as_str().unwrap_or_default(), text(&raw["toolCallId"]));
        match raw["type"].as_str().unwrap_or_default() {
            "tool_execution_start" => {
                let Some(doing) = self.shelf_doing(chat) else { return };
                let args = &raw["args"];
                if tool == "write" && doing.writes.len() < 200 {
                    doing.writes.push((call, text(&args["path"])));
                } else if let Some(asked) = args["prompt"].as_str().or(args["subject"].as_str()).filter(|_| tool == "generate_image") {
                    doing.names.insert(call, asked.chars().take(500).collect());
                }
            }
            "host_tool_call" if tool == SHOW => {
                let (Ok(table), Some(doing)) = (show::read(&raw["arguments"]), self.shelf_doing(chat)) else { return };
                let total = table.rows.len();
                let item = Item { call, project: doing.project.clone(), model: doing.model.clone(), kind: table.kind, name: table.title, made: true, fresh: true, columns: table.columns, rows: table.rows, total, ..Default::default() };
                put(&mut doing.made, item);
                self.shelf_grew(cx);
            }
            "tool_execution_end" if raw["isError"] != true => {
                let result = &raw["result"];
                let sent: Vec<String> = copies::sent(result).take(MANY).map(str::to_string).collect();
                let seen = result["details"]["mediaPath"].as_str().map(str::to_string);
                if sent.is_empty() && seen.is_none() {
                    return;
                }
                let Some(doing) = self.shelf_doing(chat) else { return };
                let project = doing.project.clone();
                let item = Item { call: call.clone(), project: project.clone(), model: doing.model.clone(), kind: Kind::Picture, name: called(tool, doing.names.get(&call)), made: !looks(tool), fresh: true, ..Default::default() };
                let number = doing.number;
                doing.waits += 1;
                self.shelf_look(number, window, cx, move || {
                    // The file itself is better than the smaller picture that the model got, but only if it is one of the folder.
                    let file = seen.and_then(|path| paths::find(&project, &path)).filter(|f| f.inside && PICTURES.contains(&paths::kind(&f.name).as_str()));
                    if let Some(file) = file {
                        let item = Item { name: folder(&file.name), path: file.name, ..item };
                        return vec![kept(item, copies::from_file(&file.path))];
                    }
                    sent.into_iter().map(|data| kept(item.clone(), copies::from_text(&data))).collect()
                });
            }
            _ => {}
        }
    }

    fn shelf_ended(&mut self, chat: &str, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        // A later answer can make a file that an earlier one names.
        self.parts.shelf.read.values_mut().for_each(|r| r.old = true);
        // The next message may be on its way before all of this one is looked at.
        let (reply, last) = self.last_of(chat).map(|m| (m.reply.clone(), m.tools.last().map(|t| t.id.clone()).unwrap_or_default())).unwrap_or_default();
        let Some(doing) = self.parts.shelf.doing.iter_mut().find(|d| d.chat == chat && d.turn.is_none()) else { return };
        (doing.turn, doing.last) = (Some(turn), last);
        doing.waits += 1;
        let (number, project, writes, since) = (doing.number, doing.project.clone(), std::mem::take(&mut doing.writes), doing.since);
        self.shelf_look(number, window, cx, move || results(&project, &writes, &reply, since));
    }

    /// Looks at something that came with an answer, where that holds nobody up, and saves all of it once it is the last.
    fn shelf_look(&mut self, number: u64, window: &mut Window, cx: &mut Context<Self>, look: impl FnOnce() -> Vec<(Item, Option<String>)> + Send + 'static) {
        cx.spawn_in(window, async move |this, cx| {
            let found = cx.background_spawn(async move { look() }).await;
            let _ = this.update(cx, |this, cx| {
                let Some(doing) = this.parts.shelf.doing.iter_mut().find(|d| d.number == number) else { return };
                doing.waits -= 1;
                let mut notes: Vec<(String, SharedString)> = vec![];
                for (item, why) in found {
                    let call = if item.call.is_empty() { doing.last.clone() } else { item.call };
                    notes.extend(why.map(|why| (call.clone(), format!("The picture {} is not shown. {why}", item.name).into())));
                    // One without a copy has only its name to show, and that is of use only if it is a file.
                    if !item.path.is_empty() || !item.hash.is_empty() {
                        put(&mut doing.made, Item { call, project: doing.project.clone(), model: doing.model.clone(), ..item });
                    }
                }
                let chat = doing.chat.clone();
                for (call, note) in notes {
                    let own = this.chat_mut(&chat).and_then(|c| c.messages.iter_mut().rev().find(|m| m.tools.iter().any(|t| t.id == call)));
                    if let Some(m) = own.filter(|m| !m.notes.contains(&note)) {
                        m.notes.push(note);
                    }
                }
                this.shelf_grew(cx);
                this.shelf_save(number, cx);
            });
        })
        .detach();
    }

    fn shelf_save(&mut self, number: u64, cx: &mut Context<Self>) {
        let Some(at) = self.parts.shelf.doing.iter().position(|d| d.number == number && d.waits == 0 && d.turn.is_some()) else { return };
        let doing = &self.parts.shelf.doing[at];
        if doing.made.is_empty() {
            self.parts.shelf.doing.remove(at);
            return;
        }
        let key = doing.key.clone();
        let ask = json!({ "op": "shelf_add", "chat": key, "project": doing.project, "turn": doing.turn, "model": doing.model, "items": doing.made });
        let (own, all) = (key.clone(), doing.made.clone());
        let done = move |this: &mut Self, saved: Value, cx: &mut Context<Self>| {
            this.parts.shelf.doing.retain(|d| d.number != number);
            if saved.is_null() {
                return this.shelf_unsaved(own, all);
            }
            this.shelf_has(own, saved, cx);
            // A phone looks at the list too, whatever page is open here.
            this.shelf_list(cx);
        };
        if !self.shelf_ask(ask, cx, done) {
            let all = self.parts.shelf.doing.remove(at).made;
            self.shelf_unsaved(key, all);
        }
    }

    /// It could not be saved, but it is there as long as the window is.
    fn shelf_unsaved(&mut self, key: String, all: Vec<Rc<Item>>) {
        self.parts.shelf.chats.entry(key).or_default().extend(all);
    }

    /// What came with an answer. It is known by the tool uses of the answer.
    fn shelf_items<'a>(&'a self, chat: &'a crate::chat::Chat, m: &'a crate::chat::Message) -> impl Iterator<Item = &'a Rc<Item>> {
        let s = &self.parts.shelf;
        let doing = s.doing.iter().filter(|d| d.chat == chat.known.id).flat_map(|d| &d.made);
        let own = |i: &&Rc<Item>| m.tools.iter().any(|t| t.id == i.call);
        s.chats.get(key(&chat.known)).filter(|_| !m.tools.is_empty()).into_iter().flatten().chain(doing).filter(own)
    }

    /// The words of an answer. The files they name become links as soon as those are found, which happens in the background.
    pub fn shelf_words(&mut self, i: usize, cx: &mut Context<Self>) -> SharedString {
        let Some((project, m)) = self.chat().and_then(|c| Some((c.known.project.clone(), c.messages.get(i)?))) else { return "".into() };
        let source = m.reply.trim();
        let read = self.parts.shelf.read.get(&i).filter(|r| self.parts.shelf.reads == self.current && r.source == source);
        if let Some(read) = read.filter(|r| !r.old) {
            return read.text.clone();
        }
        // While it is written it would be searched again with every word.
        if m.end == End::Running || source.is_empty() {
            return source.to_string().into();
        }
        let source = source.to_string();
        let (text, files) = read.map_or_else(|| (source.clone().into(), Arc::from([])), |r| (r.text.clone(), r.files.clone()));
        if self.parts.shelf.reads != self.current {
            self.parts.shelf.read.clear();
            self.parts.shelf.reads = self.current.clone();
        }
        let (chat, words) = (self.current.clone(), source.clone());
        self.parts.shelf.read.insert(i, Read { source, text: text.clone(), files, old: false });
        cx.spawn(async move |this, cx| {
            let (words, linked, files) = cx.background_spawn(async move { let (linked, files) = paths::linked(&project, &words); (words, linked, files) }).await;
            let _ = this.update(cx, |this, cx| {
                let Some(read) = this.parts.shelf.read.get_mut(&i).filter(|r| this.parts.shelf.reads == chat && r.source == words) else { return };
                if read.text == linked && *read.files == *files {
                    return;
                }
                (read.text, read.files) = (linked.into(), files.into());
                this.scroller.update(cx, |s, cx| s.remeasure_items(i..i + 1, cx));
                cx.notify();
            });
        })
        .detach();
        text
    }

    fn shelf_files(&self, i: usize) -> Arc<[File]> {
        self.parts.shelf.read.get(&i).filter(|_| self.parts.shelf.reads == self.current).map_or_else(|| Arc::from([]), |r| r.files.clone())
    }

    /// Says what a link in an answer leads to, whatever its words are.
    pub fn shelf_hint(&self, i: usize) -> impl Fn(&SharedString, &mut Window, &mut App) -> AnyView + Send + Sync + use<> {
        let files = self.shelf_files(i);
        move |url, window, cx| Tooltip::new(hint(&files, url)).build(window, cx)
    }

    /// A link in an answer was clicked.
    pub fn shelf_click(&mut self, i: usize, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.chat().map(|c| c.known.project.clone()).unwrap_or_default();
        match paths::meant(&self.shelf_files(i), url) {
            Some(file) => self.shelf_open(project, file.name.clone(), false, window, cx),
            None => self.open_link(url, window, cx),
        }
    }

    /// Opens a file with the program Windows has for it, or shows it in Explorer if it is not surely harmless. It is looked
    /// at again first, for it may be another one by now.
    fn shelf_open(&mut self, project: String, name: String, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let said = name.clone();
            let file = cx.background_spawn(async move { paths::find(&project, &name) }).await;
            let _ = this.update_in(cx, |this, window, cx| match file {
                Some(file) => outside(&file.path, file.opens && !show, cx),
                None => this.fail(format!("{said} is no longer there."), window, cx),
            });
        })
        .detach();
    }

    fn shelf_list(&mut self, cx: &mut Context<Self>) {
        let s = &mut self.parts.shelf;
        s.asked += 1;
        let (asked, query) = (s.asked, s.find.read(cx).value().to_string());
        let ask = json!({ "op": "shelf_list", "pick": s.pick, "query": query, "most": s.most });
        self.shelf_ask(ask, cx, move |this, found, _| {
            if this.parts.shelf.asked == asked {
                this.parts.shelf.listed = serde_json::from_value(found).unwrap_or_default();
            }
        });
    }
}

fn kept(item: Item, bytes: Result<Vec<u8>, String>) -> (Item, Option<String>) {
    let size = bytes.as_ref().map_or(0, |b| b.len() as u64);
    match bytes.and_then(|bytes| copies::keep(&bytes)) {
        Ok(hash) => (Item { hash, size, ..item }, None),
        Err(why) => (Item { kind: Kind::File, ..item }, Some(why)),
    }
}

/// The one place from which something of the shelf leaves for another program.
pub fn outside(path: &Path, open: bool, cx: &mut App) {
    // A test of the window must not open anything on the desktop.
    if let Some(log) = std::env::var_os("LUMA_TEST_OPENS").filter(|_| cfg!(feature = "driver")) {
        let line = format!("{} {}\n", if open { "open" } else { "show" }, path.display());
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(log).and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        return;
    }
    if open { cx.open_with_system(path) } else { cx.reveal_path(path) }
}

/// "1 row", "1,200 rows".
fn many(n: usize, what: &str) -> String {
    let number = if n < 1000 { n.to_string() } else { format!("{},{:03}", n / 1000, n % 1000) };
    format!("{number} {what}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::paths::tests::Folder;
    use super::paths::{File, find};
    use super::{Item, Kind, called, hint, looks, many, put, results};
    use std::rc::Rc;
    use std::time::{Duration, SystemTime};

    #[test]
    fn files_an_answer_made_are_found() {
        let f = Folder::new("results");
        let work = f.work();
        for name in ["old.md", "plan.md", "notes.txt", "data.json", "main.rs", "docs/sheet.xlsx", ".tool/log.md", "run.ps1"] {
            f.put(&format!("work/{name}"));
        }
        let long_ago = SystemTime::now() - Duration::from_secs(3600);
        let writes = [("c1", "plan.md"), ("c2", "notes.txt"), ("c3", "main.rs"), ("c4", ".tool/log.md"), ("c5", "gone.md")].map(|(call, path)| (call.to_string(), path.to_string()));
        let reply = "See `plan.md`, `data.json`, docs/sheet.xlsx, main.rs and `run.ps1`.";
        let read = |since| results(&work, &writes, reply, since).into_iter().map(|(i, _)| (i.call, i.path, i.kind, i.fresh)).collect::<Vec<_>>();
        // Text counts when the answer names it, code and scripts never do.
        assert_eq!(read(long_ago), [("c1".into(), "plan.md".into(), Kind::File, true), (String::new(), "data.json".into(), Kind::File, true), (String::new(), "docs\\sheet.xlsx".to_string(), Kind::File, true)]);
        // What was there before is not what this answer made.
        assert_eq!(read(SystemTime::now() + Duration::from_secs(60)), []);
    }

    #[test]
    fn the_same_picture_shows_once() {
        let picture = |call: &str, path: &str, made| Item { call: call.into(), path: path.into(), hash: "a.png".into(), kind: Kind::Picture, made, ..Default::default() };
        let mut all = vec![];
        put(&mut all, picture("c1", "", false));
        put(&mut all, picture("", "out\\a.png", true));
        put(&mut all, Item::default());
        put(&mut all, Item::default());
        assert_eq!(all.len(), 3);
        assert_eq!(all[0], Rc::new(picture("c1", "out\\a.png", true)));
    }

    #[test]
    fn a_link_says_what_it_does() {
        let f = Folder::new("hint");
        ["a.md", "report.pdf.exe"].iter().for_each(|n| f.put(&format!("work/{n}")));
        let files: Vec<File> = ["a.md", "report.pdf.exe"].iter().filter_map(|n| find(&f.work(), n)).collect();
        assert_eq!([hint(&files, "luma-file:0"), hint(&files, "luma-file:1")], ["Open a.md", "Show report.pdf.exe in Explorer"]);
        // One that a model wrote itself, and words that turn the rest around.
        assert_eq!(hint(&files, "luma-file:7"), "luma-file:7");
        assert_eq!(hint(&files, "https://example.com/\u{202E}fdp"), "https://example.com/<U+202E>fdp");
    }

    #[test]
    fn pictures_get_a_name() {
        assert_eq!([many(1, "row"), many(999, "row"), many(2000, "row")], ["1 row", "999 rows", "2,000 rows"]);
        assert_eq!(called("generate_image", Some(&"A red\n fox in snow".to_string())), "A red fox in snow");
        assert_eq!((called("browser", None), called("mcp__plot", None)), ("Screenshot".into(), "Picture".into()));
        assert!(looks("read") && looks("mcp__x_take_screenshot") && !looks("generate_image") && !looks("mcp__plot"));
    }
}
