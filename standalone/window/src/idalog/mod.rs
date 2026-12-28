//! The page IDA changes: every name, comment and type that agents set in the databases of IDA. `guard.mjs` lets one agent
//! at a time change a database, and writes down in the folder `ida` who that is and what was changed. `ida.mjs` keeps it.

mod before;
mod told;

use crate::chat::mild;
use crate::features::{BARE, Event, Feature, Phone, Sheet};
use crate::history::{Said, ago};
use crate::link::tied;
use crate::look::*;
use crate::menu::Rows;
use crate::omp::{Ask, plain};
use crate::{Page, Luma, hub};
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::*;
use gpui_kit::*;
use before::Was;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ID: &str = "idalog";

pub const FEATURE: Feature = Feature {
    id: ID,
    page: Some(Sheet {
        name: "IDA changes",
        title: "IDA changes",
        about: "What agents of this folder set in IDA, and what you had Luma put there. What you change in IDA yourself is not listed.",
        icon: "scroll-text",
        project: true,
        key: "",
        draw: Luma::idalog_page,
        actions: Some(Luma::idalog_actions),
        badge: Some(|this| (this.parts.idalog.found.total.to_string(), (!this.parts.idalog.holds.is_empty()).then_some(GOOD))),
        menu: Some(|this, rows| if this.parts.idalog.found.total == 0 { rows } else { rows.add("Save as a table (CSV)…", |this, window, cx| this.export_idalog(window, cx)) }),
        opened: Some(Luma::list_idalog),
    }),
    beat: Some(Luma::idalog_beat),
    news: Some(Luma::idalog_news),
    chat_menu: Some(Luma::idalog_of_chat),
    over_box: Some(Luma::idalog_waits),
    phone: Some(Phone { told: Luma::told_idalog, act: Luma::idalog_from_phone }),
    // An agent may wait a minute for a database, and OMP gives a rule of Luma's only half of that.
    omp: Some(|_| Some(json!({ "extensionHandlers": { "toolCallTimeoutMs": 75_000 } }))),
    about_ask: Some(Luma::idalog_warns),
    ..BARE
};

/// The sorts of changes, as `ida.mjs` names them.
const SORTS: [(&str, &str); 8] = [("", "All"), ("names", "Names"), ("comments", "Comments"), ("types", "Types"), ("bytes", "Bytes"), ("scripts", "Scripts"), ("other", "Other"), ("failed", "Failed")];
/// In hours.
const TIMES: [(&str, &str); 4] = [("", "Any time"), ("1", "Last hour"), ("24", "Last 24 hours"), ("168", "Last 7 days")];
/// Before a chat makes more changes than this, the person is asked about a backup.
pub const MANY: usize = 50;
/// What `guard.mjs` writes over again each minute is out of date after ten.
const KEPT: Duration = Duration::from_secs(600);

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Found {
    list: Vec<Change>,
    /// How many match, for the list has only the first of them.
    found: usize,
    total: usize,
    counts: BTreeMap<String, usize>,
    dbs: Vec<Tally>,
    /// The file of each database that an agent saw in IDA, also of those that nobody changed.
    files: BTreeMap<String, String>,
    chats: Vec<Tally>,
    agents: Vec<Tally>,
}

/// How many there are of something.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Tally {
    id: String,
    name: String,
    n: usize,
}

/// One place that a call changed, or meant to.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Change {
    id: u64,
    kind: String,
    ea: String,
    new: String,
    /// 1, 0, or nothing if nobody knows.
    ok: Option<u8>,
    why: String,
    ts: u64,
    tool: String,
    sort: String,
    db: String,
    file: String,
    chat: String,
    /// The helper that did it, or "" for the chat itself.
    who: String,
    model: String,
    /// What stood there, if somebody knows. "" is nothing.
    before: Option<String>,
    /// All that follows is there only for the open one.
    offset: String,
    code: String,
    reply: String,
    others: Vec<Change>,
    said: Option<Said>,
    /// What IDA's plugin saw of it: this place, or all that changed while a script ran.
    was: Vec<Was>,
    /// So many more there are.
    more: usize,
    /// The plugin looked, and nothing that it knows of changed.
    none: bool,
}

/// Who changes a database now.
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Hold {
    free: bool,
    pid: u32,
    chat: String,
    agent: String,
    db: String,
}

/// What this page remembers.
pub struct Idalog {
    find: Entity<InputState>,
    sort: &'static str,
    db: String,
    chat: String,
    agent: String,
    since: String,
    asked: usize,
    found: Found,
    /// The one that was picked last. It is `open` once the history has given it.
    picked: Option<u64>,
    open: Option<Change>,
    holds: Vec<Hold>,
    /// The database that a chat waits for, by chat.
    waits: HashMap<String, String>,
    /// Something was taken in since the list was read.
    stale: bool,
    taking: bool,
    /// The names of the chats, as the chats were last told them.
    names: String,
    /// How many changes a chat comes to with a call that waits for a yes, and where: by chat, and OMP's name for the call.
    soon: HashMap<(String, String), (usize, String)>,
    _typing: Subscription,
}

impl Idalog {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search changes…"));
        let _typing = cx.subscribe_in(&find, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Change) { this.list_idalog(window, cx) });
        Self {
            find, sort: "", db: String::new(), chat: String::new(), agent: String::new(), since: String::new(), asked: 0, found: Found::default(), picked: None, open: None, holds: vec![], waits: HashMap::new(), stale: true, taking: false,
            names: String::new(), soon: HashMap::new(), _typing,
        }
    }

    fn all_again(&mut self, window: &mut Window, cx: &mut Context<Luma>) {
        self.find.update(cx, |input, cx| input.set_value("", window, cx));
        (self.sort, self.db, self.chat, self.agent, self.since) = ("", String::new(), String::new(), String::new(), String::new());
    }

    /// The name of a database's file. Two of the same name are told apart by their folders.
    fn file(&self, db: &str, file: &str) -> String {
        let path = if file.is_empty() { self.found.files.get(db).map_or(db, |f| f) } else { file };
        let same = self.found.dbs.iter().filter(|d| d.id != db && last(&d.name).eq_ignore_ascii_case(last(path))).count();
        let above = mild(path.trim_end_matches(last(path)).trim_end_matches(['/', '\\']));
        plain(&match (same, last(&above)) {
            (0, _) | (_, "") => last(path).to_string(),
            (_, "~") => format!("{} in your user folder", last(path)),
            (_, above) => format!("{} in {above}", last(path)),
        })
    }
}

fn folder_of() -> PathBuf {
    hub::home().join("ida")
}

fn last(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Text of a model for one line.
fn flat(text: &str) -> String {
    plain(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// What a change is called: what was set, or else what was done.
fn title(c: &Change) -> String {
    match c.sort.as_str() {
        "scripts" => "Ran a script".into(),
        _ if c.new.trim().is_empty() && c.before.is_some() => before::set_to(c, before::NARROW),
        _ if c.new.trim().is_empty() => plain(&c.tool),
        _ => flat(&c.new),
    }
}

/// What a line says of how it went. That of a script is never known, so that is no news.
fn mark(c: &Change) -> Option<&'static str> {
    match c.ok {
        Some(0) => Some("Failed"),
        None if c.sort != "scripts" => Some("Not known"),
        _ => None,
    }
}

/// What nobody knows about a change, and why.
fn unsure(c: &Change) -> Option<String> {
    let (script, looked) = (c.sort == "scripts", c.none || !c.was.is_empty());
    let what = if script { "What it changed is not known." } else { "Whether that worked is not known." };
    (c.ok.is_none() && !(script && looked)).then(|| format!("{what} {}", plain(&c.why)).trim_end().to_string())
}

/// Which agent it was: the model without the account it came by, and the helper if it was one.
fn agent(who: &str, model: &str) -> String {
    let model = model.rsplit('/').next().unwrap_or(model);
    [who, model].into_iter().filter(|t| !t.is_empty()).map(plain).collect::<Vec<_>>().join(" · ")
}

/// The database that a call is about, as `guard.mjs` finds it.
pub fn database(args: &Value, server: &str) -> String {
    let names = |key: &str| {
        let key = key.to_lowercase();
        let key = key.strip_suffix("id").map_or(key.as_str(), |rest| rest.trim_end_matches('_'));
        ["database", "db", "idb", "instance", "session"].contains(&key)
    };
    let given = args.as_object().into_iter().flatten().find(|(key, value)| names(key) && (value.is_string() || value.is_number()));
    let given = given.map(|(_, value)| value.as_str().map_or(value.to_string(), String::from)).filter(|db| !db.is_empty());
    given.unwrap_or(format!("the open database of {server}")).replace('\\', "/").to_lowercase()
}

/// About how many places a call names.
pub fn places(input: &Value) -> usize {
    match input {
        Value::Array(all) => all.iter().map(|one| places(one).max(1)).sum(),
        Value::Object(all) if all.values().any(|v| v.is_object() || v.is_array()) => all.values().map(places).sum(),
        Value::Object(_) => 1,
        _ => 0,
    }
}

/// Whose turn it is, from the names of the files and what is in them. The highest number of each database counts.
fn holds(files: &[String], read: impl Fn(&str) -> Option<Hold>) -> Vec<Hold> {
    let mut top: BTreeMap<&str, (u64, &str)> = BTreeMap::new();
    for file in files {
        let mut parts = file.split('.');
        let (Some(db), Some(n), Some("lock"), None) = (parts.next(), parts.next().and_then(|n| n.parse().ok()), parts.next(), parts.next()) else { continue };
        if top.get(db).is_none_or(|(old, _)| *old < n) {
            top.insert(db, (n, file));
        }
    }
    top.values().filter_map(|(_, file)| read(file)).filter(|hold| !hold.free).collect()
}

fn read_hold(file: &Path) -> Option<Hold> {
    let age = SystemTime::now().duration_since(std::fs::metadata(file).ok()?.modified().ok()?).unwrap_or_default();
    (age < KEPT).then(|| serde_json::from_slice(&std::fs::read(file).ok()?).ok())?
}

/// A button with a list to pick from.
fn pick(id: &'static str, label: String, choices: Vec<(String, String)>, now: &str, view: &Entity<Luma>, set: fn(&mut Idalog, String)) -> impl IntoElement + use<> {
    let (view, now) = (view.clone(), now.to_string());
    button(id, label).ghost().max_w(px(220.)).dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
        choices.iter().fold(menu.scrollable(true).max_h(px(360.)), |menu, (value, name)| {
            let (view, value) = (view.clone(), value.clone());
            menu.item(PopupMenuItem::new(name.clone()).checked(value == now).on_click(move |_, window, cx| view.update(cx, |this, cx| {
                set(&mut this.parts.idalog, value.clone());
                this.list_idalog(window, cx);
            })))
        })
    })
}

impl Luma {
    fn ask_idalog(&mut self, ask: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static) {
        let Some(answer) = self.history.ask(ask) else { return then(self, Err("The changes are kept with the history, and that is not running.".into()), window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let said = match answer.await {
                Ok(mut answer) if answer["ok"] == true => Ok(answer["data"].take()),
                Ok(answer) => Err(answer["error"].as_str().unwrap_or("That did not work.").to_string()),
                Err(_) => Err("The history ended before it answered.".into()),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                then(this, said, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn idalog_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The folder is there since the first agent looked into IDA.
        if let Ok(files) = std::fs::read_dir(folder_of()) {
            let files: Vec<_> = files.flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
            self.tell_names();
            let now = holds(&files, |file| read_hold(&folder_of().join(file)).filter(|hold| tied(hold.pid)));
            if now != self.parts.idalog.holds {
                self.parts.idalog.holds = now;
                cx.notify();
            }
            if !self.parts.idalog.taking && files.iter().any(|f| f == "changes.jsonl" || f == "taken.jsonl") {
                self.take_idalog(window, cx);
            }
        }
        if self.parts.idalog.stale {
            self.list_idalog(window, cx);
            // What stood there before comes a moment after the change.
            if let Some(id) = self.parts.idalog.picked {
                self.open_change(id, window, cx);
            }
        }
    }

    /// Has the history take in what the chats wrote down since.
    fn take_idalog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The history knows a member of a swarm by its place there.
        let keys: BTreeMap<_, _> = self.idalog_members().into_iter().map(|(chat, place, _)| (chat, place)).collect();
        self.parts.idalog.taking = true;
        self.ask_idalog(json!({ "op": "ida_take", "folder": folder_of(), "keys": keys }), window, cx, |this, said, _, _| {
            this.parts.idalog.taking = false;
            if said.is_ok_and(|v| v["lines"] != 0) {
                this.parts.idalog.stale = true;
                this.hand_ask_past();
                this.goto_stale();
            }
        });
    }

    /// The agents of all swarms: the id of the chat, the place in the swarm, and what it is called.
    fn idalog_members(&self) -> Vec<(String, String, String)> {
        let of = |s: &crate::squad::Squad| (0..=s.agents.len()).filter_map(|who| s.member(who).map(|m| (m.chat.clone(), format!("{}/{who}", s.id), if who == 0 { "The lead of a swarm".to_string() } else { format!("{} (in a swarm)", m.title) }))).collect::<Vec<_>>();
        self.board.all.iter().flat_map(of).filter(|(chat, ..)| !chat.is_empty()).collect()
    }

    /// The file of a database, if an agent asked IDA for the list of them.
    pub fn idalog_path(&self, db: &str) -> Option<&str> {
        self.parts.idalog.found.files.get(db).map(String::as_str)
    }

    /// Something was changed or put back, so the list is read again.
    pub fn idalog_stale(&mut self) {
        self.parts.idalog.stale = true;
    }

    /// Gives the chats each other's names, for the one that has to wait.
    fn tell_names(&mut self) {
        let own = self.saved.chats.iter().map(|c| (c.id.clone(), c.title.clone()));
        let names = json!(own.chain(self.idalog_members().into_iter().map(|(chat, _, name)| (chat, name))).collect::<BTreeMap<_, _>>()).to_string();
        if names != self.parts.idalog.names && hub::put(&folder_of().join("chats.json"), names.as_bytes()).is_ok() {
            self.parts.idalog.names = names;
        }
    }

    /// What a chat is called that the history knows by `key`.
    pub fn idalog_chat(&self, key: &str) -> String {
        if let Some(own) = [("you", "Put into IDA"), ("back", "Take back")].iter().find(|(id, _)| *id == key) {
            return own.1.into();
        }
        let own = self.saved.chats.iter().find(|c| c.id == key).map(|c| c.title.clone());
        let member = || self.idalog_members().into_iter().find(|(chat, place, _)| place == key || chat == key).map(|(.., name)| name);
        let gone = || self.parts.idalog.found.chats.iter().find(|c| c.id == key).map(|c| c.name.clone()).filter(|name| !name.is_empty());
        flat(&own.or_else(member).or_else(gone).unwrap_or_else(|| "A chat that is gone".into()))
    }

    fn idalog_filters(&self, cx: &App) -> Value {
        let l = &self.parts.idalog;
        let since = l.since.parse::<u64>().map_or(0, |hours| (SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64).saturating_sub(hours * 3_600_000));
        json!({ "cwd": self.saved.project, "query": l.find.read(cx).value(), "sort": l.sort, "db": l.db, "chat": l.chat, "agent": l.agent, "since": since })
    }

    fn list_idalog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = &mut self.parts.idalog;
        l.asked += 1;
        l.stale = false;
        if self.saved.project.is_none() {
            self.parts.idalog.found = Found::default();
            return;
        }
        let mut ask = self.idalog_filters(cx);
        ask["op"] = "ida_changes".into();
        let asked = self.parts.idalog.asked;
        self.ask_idalog(ask, window, cx, move |this, said, _, _| {
            let l = &mut this.parts.idalog;
            if l.asked == asked {
                // The history may not have started yet, so it is asked again.
                l.stale = said.is_err();
                l.found = said.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            }
        });
    }

    fn open_change(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.idalog.picked = Some(id);
        self.parts.doors.look();
        self.ask_idalog(json!({ "op": "ida_change", "change": id }), window, cx, move |this, said, _, _| {
            // Another one was picked since, or another folder.
            if this.parts.idalog.picked == Some(id) {
                this.parts.idalog.open = said.ok().and_then(|v| serde_json::from_value(v).ok());
            }
        });
    }

    fn close_change(&mut self, cx: &mut Context<Self>) {
        (self.parts.idalog.picked, self.parts.idalog.open) = (None, None);
        cx.notify();
    }

    fn idalog_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Folder => {
                self.parts.idalog.all_again(window, cx);
                self.parts.idalog.found = Found::default();
                self.close_change(cx);
                self.list_idalog(window, cx);
            }
            Event::Frame { chat, raw } if raw["type"] == "tool_execution_start" => self.count_soon(chat, raw, window, cx),
            Event::Frame { chat, raw } if raw["method"] == "setStatus" && raw["statusKey"] == "luma-ida" => {
                match raw["statusText"].as_str().filter(|db| !db.is_empty()) {
                    Some(db) => self.parts.idalog.waits.insert(chat.to_string(), db.to_string()),
                    None => self.parts.idalog.waits.remove(*chat),
                };
                cx.notify();
            }
            Event::Ended { chat, .. } => {
                self.parts.idalog.waits.remove(*chat);
                self.parts.idalog.soon.retain(|(of, _), _| of != chat);
            }
            _ => {}
        }
    }

    /// Adds up what a chat has changed with what this call is about to change.
    fn count_soon(&mut self, chat: &str, raw: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(tool), Some(call)) = (raw["toolName"].as_str(), raw["toolCallId"].as_str()) else { return };
        let Some(server) = self.changes_ida(tool) else { return };
        let (db, new) = (database(&raw["args"], server), places(&raw["args"]));
        let (key, at) = (self.idalog_members().into_iter().find(|m| m.0 == chat).map_or(chat.to_string(), |m| m.1), (chat.to_string(), call.to_string()));
        self.ask_idalog(json!({ "op": "ida_count", "chat": key, "db": db }), window, cx, move |this, said, _, _| {
            let before = said.ok().and_then(|n| n.as_u64()).unwrap_or(0) as usize;
            // Once is enough, unless one call alone is that many.
            if before + new > MANY && (before <= MANY || new > MANY) {
                this.parts.idalog.soon.insert(at, (before + new, db));
            }
        });
    }

    /// For the question whether such a call may run.
    fn idalog_warns(&self, ask: &Ask) -> Option<String> {
        let (n, db) = self.parts.idalog.soon.get(&(ask.chat.clone(), ask.call.clone()))?;
        Some(format!("With this, the chat makes {n} changes in {}. Make a backup first?", self.parts.idalog.file(db, "")))
    }

    fn idalog_of_chat(&self, chat: &str, rows: Rows) -> Rows {
        if !self.parts.idalog.found.chats.iter().any(|c| c.id == chat) {
            return rows;
        }
        let (chat, back) = (chat.to_string(), chat.to_string());
        let rows = rows.add("Take back its IDA changes…", move |this, window, cx| this.idalog_back_chat(&back, window, cx));
        rows.add("Show its IDA changes", move |this, window, cx| {
            this.parts.idalog.all_again(window, cx);
            this.parts.idalog.chat = chat.clone();
            this.close_change(cx);
            this.go(Page::More(ID), window, cx);
        })
    }

    fn export_idalog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.saved.project.clone().unwrap_or_default();
        let picked = cx.prompt_for_new_path(Path::new(&folder), Some(&format!("ida-changes-{}.csv", crate::look::folder(&folder))));
        let mut ask = self.idalog_filters(cx);
        let titles: BTreeMap<_, _> = self.parts.idalog.found.chats.iter().map(|c| (c.id.clone(), self.idalog_chat(&c.id))).collect();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            (ask["op"], ask["file"], ask["titles"]) = ("ida_export".into(), path.display().to_string().into(), json!(titles));
            let _ = this.update_in(cx, |this, window, cx| {
                this.ask_idalog(ask, window, cx, move |this, said, window, cx| match said.map(|v| v["saved"].as_u64().unwrap_or(0)) {
                    Ok(n) => {
                        this.say(format!("{} saved. Read the file through before you share it.", many(n as usize)), window, cx);
                        cx.reveal_path(&path);
                    }
                    Err(why) => this.fail(format!("The changes could not be saved: {why}"), window, cx),
                });
            });
        })
        .detach();
    }

    fn empty_idalog(&mut self, cx: &mut Context<Self>) {
        let act = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            // What stood there before is kept with the list.
            if this.parts.hand.works() {
                return this.fail("Names are being put into IDA right now. Wait until that is done.".into(), window, cx);
            }
            this.close_change(cx);
            this.ask_idalog(json!({ "op": "ida_drop", "cwd": this.saved.project }), window, cx, |this, said, window, cx| {
                if let Err(why) = said {
                    this.fail(why, window, cx);
                }
                this.parts.idalog.all_again(window, cx);
                this.list_idalog(window, cx);
            });
        };
        let about = format!("This removes {} of this folder, also those that do not show now. Nobody can then look up what the agents did, or take it back. Nothing changes in IDA.", many(self.parts.idalog.found.total));
        self.confirm("Empty the whole list?", about, "Empty it", act, cx);
    }

    fn idalog_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let l = &self.parts.idalog;
        if self.saved.project.is_none() || l.found.total == 0 {
            return None;
        }
        let (view, some, tight) = (cx.entity(), l.found.found, Room::now().tight());
        let back = (some > 0 && !tight).then(|| button("idalog-back", "Take back…").ghost().on_click(cx.listener(|this, _, window, cx| this.idalog_back(window, cx))));
        let files = button("idalog-files", "Files").ghost().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            let (save, empty, back) = (view.clone(), view.clone(), view.clone());
            let menu = if some == 0 { menu } else { menu.label(many(some)) };
            let menu = if some == 0 || !tight { menu } else { menu.item(PopupMenuItem::new("Take back…").on_click(move |_, window, cx| back.update(cx, |this, cx| this.idalog_back(window, cx)))) };
            let menu = if some == 0 { menu } else { menu.item(PopupMenuItem::new("Save as a table (CSV)…").on_click(move |_, window, cx| save.update(cx, |this, cx| this.export_idalog(window, cx)))).separator() };
            menu.item(PopupMenuItem::new("Empty the list…").on_click(move |_, _, cx| empty.update(cx, |this, cx| this.empty_idalog(cx))))
        });
        Some(row().children(back).child(files).into_any_element())
    }

    fn idalog_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = &self.parts.idalog;
        if let Some(why) = self.history.stopped.clone() {
            return scrolled(ID, empty(why));
        }
        if self.saved.project.is_none() {
            return scrolled(ID, empty("Open a folder first. The changes belong to the folder of the chat that made them."));
        }
        if l.found.total == 0 {
            let about = "No agent of this folder changed anything in IDA yet. Connect ida-pro-mcp on the page MCPs and ask a chat to name something: each name, comment and type it sets is then listed here. Two agents never change the same database at once.";
            return scrolled(ID, col().children(self.idalog_now()).child(empty(about)));
        }
        let n = |sort: &str| l.found.counts.get(sort).copied().unwrap_or(0);
        let sorts = SORTS.iter().filter(|(id, _)| id.is_empty() || n(id) > 0 || l.sort == *id).map(|(id, name)| {
            keyed(chip(SharedString::from(format!("idalog-{name}")), format!("{name} {}", n(id)), l.sort == *id)).on_click(cx.listener(move |this, _, window, cx| {
                this.parts.idalog.sort = id;
                this.list_idalog(window, cx);
            }))
        });
        let view = cx.entity();
        let some = |all: &[Tally], any: &str, name: &dyn Fn(&Tally) -> String| std::iter::once((String::new(), any.to_string())).chain(all.iter().map(|t| (t.id.clone(), format!("{} · {}", name(t), t.n)))).collect::<Vec<_>>();
        let choose = |id, any: &str, all: &[Tally], now: &str, name: &dyn Fn(&Tally) -> String, set| {
            let label = if now.is_empty() { any.to_string() } else { all.iter().find(|t| t.id == now).map_or("…".into(), name) };
            (all.len() > 1 || !now.is_empty()).then(|| pick(id, label, some(all, any, name), now, &view, set))
        };
        let db = choose("idalog-db", "Every database", &l.found.dbs, &l.db, &|t| l.file(&t.id, &t.name), |l, value| l.db = value);
        let chat = choose("idalog-chat", "Every chat", &l.found.chats, &l.chat, &|t| self.idalog_chat(&t.id), |l, value| l.chat = value);
        let by = choose("idalog-agent", "Every agent", &l.found.agents, &l.agent, &|t| t.id.split_once('|').map_or(t.id.clone(), |(who, model)| agent(who, model)), |l, value| l.agent = value);
        let time = TIMES.iter().find(|(id, _)| *id == l.since).map_or("", |(_, name)| name).to_string();
        let time = pick("idalog-time", time, TIMES.iter().map(|(id, name)| (id.to_string(), name.to_string())).collect(), &l.since, &view, |l, value| l.since = value);
        let top = row().flex_none().flex_wrap().gap_x_3().gap_y_1().pb(px(if Room::now().tight() { 6. } else { 12. })).child(chips().children(sorts)).child(row().flex_wrap().children(db).children(chat).children(by).child(time));
        let list = l.found.list.iter().map(|c| self.idalog_line(c, false, cx));
        let none = l.found.list.is_empty().then(|| small().p_4().text_center().child("None match."));
        let more = (l.found.found > l.found.list.len()).then(|| small().px_3().py_2().child(format!("The first {} of {}. Search to see the others.", l.found.list.len(), count(l.found.found as u64))));
        let list = aside(&l.find).child(col().id("idalog-list").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(list).children(none).children(more));
        // Where the list stands above the reader, it has the whole height until one is picked.
        let alone = Room::now().stacked() && l.open.is_none();
        let list = list.when(alone, |d| d.h_full().max_h(relative(1.)).border_b_0());
        studio().children(self.idalog_now()).child(top).child(split().child(list).children((!alone).then(|| self.idalog_view(cx)))).into_any_element()
    }

    /// Who changes something at this moment, for others have to wait for it.
    fn idalog_now(&self) -> Option<Div> {
        let l = &self.parts.idalog;
        let one = |h: &Hold| row().gap_2().child(dot(GOOD)).child(small().min_w_0().truncate().child(self.idalog_changes(h)));
        (!l.holds.is_empty()).then(|| col().flex_none().gap_1().pb_2().children(l.holds.iter().map(one)))
    }

    fn idalog_changes(&self, h: &Hold) -> String {
        if h.chat == "you" {
            return format!("Luma is changing {} for you", self.parts.idalog.file(&h.db, ""));
        }
        let name = self.idalog_chat(&h.chat);
        let chat = if self.saved.chats.iter().any(|c| c.id == h.chat) { format!("“{name}”") } else { name };
        let who = if h.agent.is_empty() { chat } else { format!("{} (a helper in {chat})", flat(&h.agent)) };
        format!("{who} is changing {}", self.parts.idalog.file(&h.db, ""))
    }

    /// Why nothing happens in the chat on screen. OMP does not name a call before it may be made.
    fn idalog_waits(&self, _: &mut Context<Self>) -> Option<AnyElement> {
        let l = &self.parts.idalog;
        let db = l.waits.get(&self.current)?;
        let now = l.holds.iter().find(|h| h.db == *db).or_else(|| l.holds.iter().find(|h| h.chat == "you")).map_or_else(|| format!("Another agent is changing {}", l.file(db, "")), |h| self.idalog_changes(h));
        Some(row().w_full().min_h(px(28.)).gap_2().child(Spinner::new().small()).child(small().flex_1().min_w_0().child(format!("{now}. This chat waits for its turn, up to a minute."))).into_any_element())
    }

    /// A change in a list. `then`: the list is about one place, so the time matters more than where it is.
    fn idalog_line(&self, c: &Change, then: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, name) = (c.id, title(c));
        let place = if c.ea.is_empty() { String::new() } else { flat(&c.ea) };
        let about = if then { [ago(c.ts), self.idalog_chat(&c.chat), String::new()] } else { [before::was(c).unwrap_or_default(), place, self.parts.idalog.file(&c.db, &c.file)] };
        let about = about.into_iter().filter(|t| !t.is_empty()).chain((!then).then(|| ago(c.ts))).collect::<Vec<_>>().join(" · ");
        keyed(entry(SharedString::from(format!("change-{then}-{id}")), !then && self.parts.idalog.open.as_ref().is_some_and(|o| o.id == id)))
            .aria_label(name.clone())
            .child(row().gap_2().child(div().flex_1().min_w_0().child(pair(name, about))).children(mark(c).map(|text| small().flex_none().when(c.ok == Some(0), |d| d.text_color(rgb(BAD))).child(text))))
            .on_click(cx.listener(move |this, _, window, cx| this.open_change(id, window, cx)))
    }

    fn idalog_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let side = reader();
        let Some(c) = &self.parts.idalog.open else {
            return side.items_center().justify_center().p_6().child(small().text_center().max_w(px(420.)).child("Pick a change to see where it is and who made it."));
        };
        // The list has all of a narrow page again once this one is closed.
        let back = Room::now().stacked().then(|| {
            Button::new("change-close").ghost().small().icon(IconName::ArrowLeft).tooltip("Back to the list").accessibility_label("Back to the list").on_click(cx.listener(|this, _, _, cx| this.close_change(cx)))
        });
        let about = [plain(&c.tool), plain(&c.kind), ago(c.ts)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let file = if c.file.is_empty() { self.idalog_path(&c.db).unwrap_or(&c.db) } else { &c.file };
        let show = self.goto_button("change-goto", self.goto_change(&title(c), &c.ea, &c.offset, file, &c.chat), &c.chat, cx).map(|b| b.outline());
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .children(back)
            .child(col().flex_1().min_w(px(160.)).child(div().line_clamp(2).text_ellipsis().font_weight(FontWeight::MEDIUM).child(title(c))).child(small().truncate().child(about)))
            // Together, so that they go below the title together.
            .child(row().flex_none().gap_2().children(show).children(self.idalog_back_one(c, cx)).children(self.idalog_goto(c, cx)));
        side.child(head).child(self.idalog_text(c, cx))
    }

    /// The way to the answer that made it, or to its chat if the answer is forgotten.
    fn idalog_goto(&self, c: &Change, cx: &mut Context<Self>) -> Option<Button> {
        let (said, key) = (c.said.clone(), c.chat.clone());
        let member = self.idalog_members().iter().any(|(_, place, _)| *place == key);
        let known = self.saved.chats.iter().find(|k| k.id == key).cloned();
        let open = button("change-chat", if known.is_some() || member { "Open the chat" } else { "Read the answer" }).outline();
        (member || known.is_some() || said.is_some()).then(|| {
            open.on_click(cx.listener(move |this, _, window, cx| match (&said, &known) {
                _ if member => this.open_member(&key, window, cx),
                (Some(said), _) => this.open_said(said.clone(), window, cx),
                (None, Some(known)) => this.open_anywhere(known.clone(), window, cx),
                _ => {}
            }))
        })
    }

    fn idalog_text(&self, c: &Change, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = c.id;
        let part = |name: &str| small().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).pt_2().child(name.to_string());
        let word = |label: &str, value: Div| row().gap_2().min_h(px(24.)).child(small().flex_none().w(px(64.)).child(label.to_string())).child(value.min_w_0().text_color(rgb(SOFT)));
        let copy = |what: &'static str, value: &str| Clipboard::new(SharedString::from(format!("copy-{what}-{id}"))).value(value.to_string()).tooltip(format!("Copy the {what}"));
        let copied = |label: &str, what: &'static str, value: &str| word(label, mono().child(plain(value))).child(copy(what, value));
        let block = |text: &str| div().flex_none().p_2().rounded(px(6.)).bg(rgb(INSET)).font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(plain(text.trim_end()));
        let said = match c.ok {
            Some(0) => Some(col().flex_none().gap_1().pl_3().border_l_2().border_color(rgb(BAD)).child(small().text_color(rgb(BAD)).child("Failed")).children((!c.why.is_empty()).then(|| div().child(plain(&c.why))))),
            _ => unsure(c).map(|text| div().flex_none().child(text)),
        };
        // The head has no room for all of a long one.
        let (stood, new, none) = (before::stood(c, before::fits()), before::set_to(c, before::fits()), before::nothing(c));
        let long = before::long(stood.as_deref().unwrap_or_default(), &new);
        let where_ = col()
            .flex_none()
            .when(!c.ea.is_empty(), |d| d.child(copied("Address", "address", &c.ea)))
            .when(!c.offset.is_empty(), |d| d.child(copied("Offset", "offset", &c.offset)))
            .children(stood.filter(|_| !long).map(|stood| if none.0 { word("Before", div().child(stood)) } else { copied("Before", "old value", &stood) }))
            .when(!new.is_empty() && !long, |d| d.child(if none.1 { word("Set to", div().child(new)) } else { copied("Set to", "new value", &new) }))
            .child(word("Database", div().child(self.parts.idalog.file(&c.db, &c.file))))
            .child(word("Agent", if c.model.is_empty() { div().child(agent(&c.who, "")) } else { made(&c.model, agent(&c.who, &c.model)) }))
            .child(word("Chat", div().child(self.idalog_chat(&c.chat))));
        let others: Vec<_> = c.others.iter().map(|o| self.idalog_line(o, true, cx).into_any_element()).collect();
        col()
            .id(SharedString::from(format!("change-text-{id}")))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_2()
            .children(said)
            .child(where_)
            .children(self.idalog_sides(c, cx))
            .when(!c.code.is_empty(), |d| d.child(part("The script")).child(block(&c.code)))
            .when(!others.is_empty(), |d| d.child(part("Also set at this address")).child(col().flex_none().mx(px(-9.)).children(others)))
            .when(!c.reply.trim().is_empty(), |d| d.child(part("What IDA answered")).child(block(&c.reply)))
    }
}

fn many(n: usize) -> String {
    format!("{} change{}", count(n as u64), if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::{Change, Hold, SORTS, agent, database, holds, mark, places, title, unsure};
    use serde_json::json;

    #[test]
    fn the_last_word_about_a_database_counts() {
        let files = ["aa.9.lock", "aa.10.lock", "bb.3.lock", "cc.x.lock", "changes.jsonl", "dd.1.lock.tmp", "ee.1.lock"].map(String::from);
        let read = |file: &str| match file {
            "ee.1.lock" => None,
            _ => Some(Hold { free: file == "bb.3.lock", chat: file.into(), ..Default::default() }),
        };
        assert_eq!(holds(&files, read).iter().map(|h| h.chat.as_str()).collect::<Vec<_>>(), ["aa.10.lock"]);
    }

    #[test]
    fn a_change_says_what_was_set() {
        let of = |sort: &str, new: &str| title(&Change { sort: sort.into(), new: new.into(), tool: "idb_save".into(), ..Default::default() });
        assert_eq!([of("names", "Take\nDamage"), of("scripts", "x"), of("other", " ")], ["Take Damage", "Ran a script", "idb_save"]);
        assert_eq!([Some("Old"), None].map(|before| title(&Change { sort: "names".into(), before: before.map(String::from), tool: "take back".into(), ..Default::default() })), ["IDA's own name", "take back"]);
        assert_eq!(unsure(&Change { sort: "scripts".into(), none: true, ..Default::default() }), None);
        let doubt = |sort: &str, ok, why: &str| unsure(&Change { sort: sort.into(), ok, why: why.into(), ..Default::default() });
        assert_eq!([doubt("names", Some(1), ""), doubt("names", Some(0), "No"), doubt("scripts", None, "")], [None, None, Some("What it changed is not known.".into())]);
        let mark = |sort: &str, ok| mark(&Change { sort: sort.into(), ok, ..Default::default() });
        assert_eq!([mark("names", Some(1)), mark("names", Some(0)), mark("names", None), mark("scripts", None), mark("scripts", Some(0))], [None, Some("Failed"), Some("Not known"), None, Some("Failed")]);
        assert_eq!(doubt("names", None, "IDA gave no answer.").as_deref(), Some("Whether that worked is not known. IDA gave no answer."));
        assert_eq!([agent("", "seller/maker/one"), agent("Helper", "maker/one")], ["one", "Helper · one"]);
    }

    #[test]
    fn the_places_of_a_call_are_counted() {
        assert_eq!(places(&json!({ "database": "x", "batch": { "func": [{ "addr": "1" }, { "addr": "2" }], "local": { "func": "3" } } })), 3);
        assert_eq!([places(&json!({ "database": "x", "code": "1" })), places(&json!({ "decls": ["a", "b"] })), places(&json!(null))], [1, 2, 0]);
    }

    #[test]
    fn a_call_names_its_database_in_many_ways() {
        let of = |args: serde_json::Value| database(&args, "IDA");
        assert_eq!([of(json!({ "database": "D:\\Games\\A.i64" })), of(json!({ "db_id": 7 })), of(json!({ "sessionId": "X", "addr": "1" }))], ["d:/games/a.i64", "7", "x"]);
        assert_eq!([of(json!({ "database": "" })), of(json!({ "databases": "x", "id": "y", "database": ["z"] })), of(json!(null))], ["the open database of ida"; 3]);
    }

    /// The words that both files use for the sorts of changes.
    #[test]
    fn every_sort_is_known_to_the_history() {
        let script = include_str!("ida.mjs");
        assert!(SORTS.iter().all(|(id, _)| id.is_empty() || script.contains(&format!("\"{id}\""))));
    }
}
