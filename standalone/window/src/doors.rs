//! Ways into Luma from elsewhere on this PC: Claude Code and Codex, IDA, and a right click in Explorer.
//! They all come through one pipe (`pipe.rs`). What comes in may read, or ask the person first, and never more. It answers
//! no questions, changes no settings, and stops only what came in this way itself.

mod explorer;
pub mod ida;
mod page;
mod pipe;
mod say;

pub use say::{cannot, renewed, said, tell};

use crate::board::{place, wait::needs_you};
use crate::chat::Chat;
use crate::chat::start::Start;
use crate::desk;
use crate::features::{BARE, Event, Feature, Sheet};
use crate::hub::{self, Snapshot};
use crate::keep::Kept;
use crate::omp::Mode;
use crate::squad::{self, Phase, SIZES, Squad, Way};
use crate::{Page, Luma};
use futures::StreamExt as _;
use gpui_kit::*;
use pipe::{Call, no};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::{SystemTime, UNIX_EPOCH};

pub const FEATURE: Feature = Feature {
    id: "doors",
    // It is shown as a part of the settings.
    page: Some(Sheet {
        name: "Other programs",
        title: "Other programs",
        about: "Start chats from other programs on this PC.",
        icon: "door-open",
        project: false,
        key: "",
        draw: |this, cx| this.doors_page(cx).into_any_element(),
        actions: None,
        badge: Some(Luma::doors_badge),
        menu: None,
        opened: None,
    }),
    start: Some(Luma::open_doors),
    beat: Some(Luma::door_beat),
    news: Some(Luma::door_news),
    on_swarm: Some(|this, squad, _| Some(page::from_line(this.parts.doors.came(&squad.id)?))),
    ..BARE
};

/// What may come in within an hour, and how much of it works at the same time.
const HOURLY: usize = 60;
const AT_ONCE: usize = 6;
/// How many of them are remembered.
const KNOWN: usize = 100;
const FILES: usize = 20;
const HOUR: u64 = 3_600_000;
pub const OWN: &str = "This comes from one of Luma's own chats. Those cannot start others this way, or they could go on without end.";
const UNKNOWN: &str = "Nothing with this ID came from another program.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Working,
    Done,
    Failed,
    Refused,
    #[default]
    Stopped,
}

/// A chat or a swarm that another program started.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Came {
    id: String,
    title: String,
    /// The program, as it calls itself.
    from: String,
    /// Empty for a swarm, whose routes have their own.
    model: String,
    /// In milliseconds since 1970.
    at: u64,
    state: State,
    /// It is done, but reads as if the model left something out by refusing it.
    partly: bool,
    /// What the history knows its first answer by. What the person talks about there later is not the program's.
    turn: Option<u64>,
}

impl Came {
    fn swarm(&self) -> bool {
        self.id.starts_with(squad::MARK)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct On {
    /// Other programs may start chats and swarms.
    programs: bool,
    /// Also with models that are paid by use.
    paid: bool,
    /// They may search the messages.
    search: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    on: On,
    started: Vec<Came>,
    /// Where this Luma is, for `serve.mjs`.
    program: PathBuf,
}

pub struct Doors {
    kept: Kept<Saved>,
    /// The first answers and errors of this run, by chat. They are not written down here: the history has them.
    said: HashMap<String, (String, String)>,
    /// Why nobody can come in.
    shut: Option<String>,
    /// The page lists all of them, not only the latest.
    all: bool,
    explorer: bool,
    ida: ida::There,
    /// The plugin that puts names into IDA.
    pub hand: ida::There,
}

impl Doors {
    pub fn new(_window: &mut Window, _cx: &mut Context<Luma>) -> Self {
        let mut doors = Self { kept: Kept::load("doors"), said: HashMap::new(), shut: None, all: false, explorer: false, ida: ida::There::Nowhere, hand: ida::There::Nowhere };
        doors.look();
        doors
    }

    /// Looks at what is set up outside of Luma.
    pub fn look(&mut self) {
        (self.explorer, self.ida, self.hand) = (explorer::is_on(), ida::there(), ida::HAND.there());
    }

    fn came(&self, id: &str) -> Option<&Came> {
        self.kept.now.started.iter().find(|c| c.id == id)
    }

    fn came_mut(&mut self, id: &str) -> Option<&mut Came> {
        self.kept.now.started.iter_mut().find(|c| c.id == id)
    }

    fn add(&mut self, came: Came) {
        let started = &mut self.kept.now.started;
        started.insert(0, came);
        forget(started);
        self.said.retain(|id, _| started.iter().any(|c| c.id == *id));
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}

/// Lets go of the oldest, but not of one at work. That would no longer be counted, and nobody could stop it.
fn forget(started: &mut Vec<Came>) {
    let mut place = 0;
    started.retain(|c| {
        place += 1;
        place <= KNOWN || c.state == State::Working
    });
}

/// Why nothing more may start now.
fn full(started: &[Came], now: u64) -> Option<String> {
    if started.iter().filter(|c| c.state == State::Working).count() >= AT_ONCE {
        return Some(format!("{AT_ONCE} chats and swarms from other programs are at work already. Wait for one of them."));
    }
    (started.iter().filter(|c| c.at + HOUR > now).count() >= HOURLY).then(|| format!("Other programs have started {HOURLY} chats within an hour, which is as many as they may."))
}

/// What it may do in the chat.
fn access(word: &Value) -> Result<Mode, Value> {
    match word.as_str().unwrap_or("read") {
        "read" => Ok(Mode::Read),
        "ask" => Ok(Mode::Ask),
        "full" => Err(no("refused", "Full access can only be given in Luma itself.")),
        _ => Err(no("wrong", "The access is \"read\" or \"ask\".")),
    }
}

/// A path on a drive of this PC. Windows would offer another computer the person's sign-in.
fn local(path: &str) -> Result<PathBuf, Value> {
    here(path, crate::jobs::mapped)
}

/// The same. `mapped`: whether a drive stands for a folder on another computer, which may take long to answer.
fn here(path: &str, mapped: fn(&Path) -> bool) -> Result<PathBuf, Value> {
    let path = Path::new(path);
    let prefix = path.components().next().and_then(|c| if let Component::Prefix(p) = c { Some(p.kind()) } else { None });
    let away = || Err(no("wrong", format!("{} is on another computer. Open it in Luma itself.", path.display())));
    match prefix {
        Some(Prefix::UNC(..) | Prefix::VerbatimUNC(..)) => away(),
        Some(Prefix::Disk(_)) if mapped(path) => away(),
        Some(Prefix::Disk(_)) if path.is_absolute() => if path.exists() { Ok(spelled(path)) } else { Err(no("wrong", format!("{} is not there.", path.display()))) },
        _ => Err(no("wrong", format!("{} is not a full path on a drive of this PC.", path.display()))),
    }
}

/// A path the way Windows shows it. Programs write "c:/work/" for "C:\\Work", and Luma would take that for another folder.
fn spelled(path: &Path) -> PathBuf {
    let own: PathBuf = std::path::absolute(path).unwrap_or_else(|_| path.into()).components().collect();
    let real = path.canonicalize().map(|real| real.to_string_lossy().trim_start_matches(r"\\?\").to_string());
    // What leads elsewhere, such as a link, keeps the name it was called by.
    real.ok().filter(|real| real.to_lowercase() == own.to_string_lossy().to_lowercase()).map_or(own, PathBuf::from)
}

fn files(ask: &Value) -> Result<Vec<PathBuf>, Value> {
    let all = ask["files"].as_array().map_or(&[][..], |all| all);
    if all.len() > FILES {
        return Err(no("wrong", format!("Luma takes up to {FILES} files at once.")));
    }
    all.iter().map(|path| local(path.as_str().unwrap_or_default())).collect()
}

/// The name a program gives itself, in one short line.
fn named(from: &Value) -> String {
    let words = from.as_str().unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    let name: String = crate::omp::plain(&words).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    if name.is_empty() { "another program".into() } else { name }
}

fn with_files(text: &str, files: &[PathBuf]) -> String {
    let list: String = files.iter().map(|f| format!("\n- {}", f.display())).collect();
    if list.is_empty() { text.into() } else { format!("{text}\n\nFiles:{list}") }
}

fn title(text: &str) -> String {
    let line = crate::omp::plain(text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim());
    match line.char_indices().nth(60) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}

/// Whether a "provider/model" may cost money each time.
pub fn paid(s: &Snapshot, choice: &str) -> bool {
    s.may_cost(choice.split_once('/').map_or(choice, |c| c.0))
}

/// The model for a chat: the one that was named, or the person's usual one. Without a yes to paying, that is one of a plan.
fn model(s: &Snapshot, wanted: Option<&str>, usual: &str, may_pay: bool) -> Result<String, Value> {
    let choices = s.choices();
    let free = |m: &String| may_pay || !paid(s, m);
    if let Some(wanted) = wanted {
        let model = s.on_plan(wanted);
        return match () {
            _ if !choices.contains(&model) => Err(no("wrong", format!("There is no model \"{}\" in Luma now.", crate::omp::plain(wanted)))),
            _ if !free(&model) => Err(no("person", format!("{model} may be paid by use. Allow such models in Luma, under Settings, Other programs."))),
            _ => Ok(model),
        };
    }
    let first = s.accounts_by_use().into_iter().map(|a| format!("{}/{}", a.provider, a.first_model));
    let found = std::iter::once(s.on_plan(usual)).chain(first).filter(|m| choices.contains(m)).find(free);
    found.ok_or_else(|| if choices.is_empty() { no("person", format!("Luma says: {}", crate::apikeys::none(s))) } else { no("person", "Every model in Luma may be paid by use. Allow that there, under Settings, Other programs.") })
}

/// How an answer ended, and whether a part of it may have been refused. Without a word from the history, `status` says it.
pub fn ended(told: &Value, status: &str) -> (State, bool) {
    let refusal = &told["refusal"];
    match told["status"].as_str().unwrap_or(status) {
        status if refusal["sure"] == true && (refusal["extent"] == "full" || status == "failed") => (State::Refused, false),
        "done" => (State::Done, refusal.is_object()),
        "failed" => (State::Failed, false),
        _ => (State::Stopped, false),
    }
}

impl Luma {
    fn open_doors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kept = &mut self.parts.doors.kept;
        // Nothing goes on by itself after a restart.
        kept.now.started.iter_mut().filter(|c| c.state == State::Working).for_each(|c| c.state = State::Stopped);
        kept.now.program = std::env::current_exe().unwrap_or_default();
        self.keep_doors(window, cx);
        let calls = pipe::name(&hub::home()).ok_or("Windows cannot make its name.".to_string()).and_then(|name| pipe::serve(name).map_err(|e| e.to_string()));
        let mut calls = match calls {
            Ok(calls) => calls,
            Err(why) => return self.parts.doors.shut = Some(why),
        };
        cx.spawn_in(window, async move |this, cx| {
            while let Some(call) = calls.next().await {
                if this.update_in(cx, |this, window, cx| this.come_in(call, window, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// The page says it if this fails; there is no window yet when Luma starts.
    fn keep_doors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.doors.kept.save()
            && self.loaded
        {
            self.fail(why, window, cx);
        }
    }

    fn come_in(&mut self, call: Call, window: &mut Window, cx: &mut Context<Self>) {
        if call.gone() {
            return;
        }
        let Call { ask, own, back, .. } = call;
        let what = ask["do"].as_str().unwrap_or_default();
        let answer = match what {
            // As the window shows it.
            "version" => Ok(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })),
            _ if own => Err(no("refused", OWN)),
            "open" => self.door_open(&ask, window, cx),
            "ask" | "swarm" => self.door_start(&ask, what == "swarm", window, cx),
            "stop" => self.door_stop(&ask, window, cx),
            "routes" => self.door_routes(),
            // These two may have to look it up first.
            "result" => match self.door_result(&ask) {
                Ok(None) => return self.door_past(&ask, back, cx),
                Ok(Some(answer)) => Ok(answer),
                Err(why) => Err(why),
            },
            "search" => match self.door_search(&ask) {
                Ok(found) => {
                    let answer = async move { found.await.and_then(|f| Some(json!({ "ok": true, "answer": f["data"].as_str()? }))).unwrap_or_else(|| no("failed", "The messages cannot be searched now.")) };
                    return cx.background_spawn(async move { _ = back.send(answer.await) }).detach();
                }
                Err(why) => Err(why),
            },
            _ => Err(no("wrong", "Luma does not know this request. It may be older than the program that asks.")),
        };
        let _ = back.send(answer.unwrap_or_else(|why| why));
        cx.notify();
    }

    /// Whether other programs may start something here, and it can be started.
    fn door_ready(&self) -> Result<(), Value> {
        match &self.stopped {
            _ if !self.parts.doors.kept.now.on.programs => Err(no("person", "Luma does not take requests from other programs yet. Switch that on in Luma, under Settings, Other programs.")),
            Some(why) => Err(no("failed", why.to_string())),
            None if !self.loaded => Err(no("soon", "Luma is still starting. Try again in a moment.")),
            None => Ok(()),
        }
    }

    fn door_start(&mut self, ask: &Value, swarm: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, Value> {
        self.door_ready()?;
        if let Some(why) = full(&self.parts.doors.kept.now.started, now()) {
            return Err(no("failed", why));
        }
        let text = ask["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| no("wrong", "Say what to do."))?;
        let mode = access(&ask["access"])?;
        let folder = match ask["folder"].as_str() {
            Some(folder) => local(folder)?,
            None => self.project().ok_or_else(|| no("wrong", "Name the folder it is about."))?,
        };
        if !folder.is_dir() {
            return Err(no("wrong", format!("{} is not a folder.", folder.display())));
        }
        let (folder, from, words) = (folder.display().to_string(), named(&ask["from"]), with_files(text, &files(ask)?));
        let may_pay = self.parts.doors.kept.now.on.paid;
        let (id, model) = if swarm {
            let size = ask["agents"].as_u64().unwrap_or(4) as usize;
            if !SIZES.contains(&size) {
                return Err(no("wrong", "A swarm has 2, 4, 8, 16 or 32 agents."));
            }
            if let Some(model) = self.route_models().find(|m| !may_pay && paid(&self.state.snapshot, m)) {
                return Err(no("person", format!("A swarm could use {model}, which may be paid by use. Allow such models in Luma, under Settings, Other programs.")));
            }
            (self.start_swarm(&folder, words, mode, size, false, None, window, cx), String::new())
        } else {
            let model = model(&self.state.snapshot, ask["model"].as_str(), &self.saved.model, may_pay)?;
            // It starts with words of Luma's own, because OMP takes a message that starts with a stroke for a command.
            let start = Start { folder, model: Some(model.clone()), mode, text: format!("From {from}:\n\n{words}"), title: title(text), origin: "doors", unpaid: !may_pay, ..Default::default() };
            (self.start_chat(start, window, cx), model)
        };
        let id = id.map_err(|why| no("failed", why))?;
        self.parts.doors.add(Came { id: id.clone(), title: title(text), from, model: model.clone(), at: now(), state: State::Working, partly: false, turn: None });
        self.keep_doors(window, cx);
        Ok(json!({ "ok": true, "id": id, "state": "working", "model": model }))
    }

    /// The models that a swarm can come to by itself, each once.
    pub fn route_models(&self) -> impl Iterator<Item = String> {
        models_of(self.ready_ways()).into_iter()
    }

    fn door_routes(&self) -> Result<Value, Value> {
        self.door_ready()?;
        let s = &self.state.snapshot;
        let models: Vec<_> = s.choices().into_iter().map(|m| json!({ "paid": paid(s, &m), "id": m })).collect();
        let routes: Vec<_> = s.categories.iter().map(|(id, r)| {
            let model = r.resolved.chain.iter().find(|step| step.ready).map(|step| format!("{}/{}", step.provider, step.model));
            json!({ "id": id, "name": if r.label.is_empty() { id } else { &r.label }, "model": model })
        }).collect();
        Ok(json!({ "ok": true, "models": models, "routes": routes }))
    }

    /// Finds what it was that a program asks about.
    fn door_came(&self, ask: &Value) -> Result<&Came, Value> {
        self.door_ready()?;
        self.parts.doors.came(ask["id"].as_str().unwrap_or_default()).ok_or_else(|| no("wrong", UNKNOWN))
    }

    /// How many are at work, in amber if one waits for the person.
    fn doors_badge(&self) -> (String, Option<u32>) {
        let working = || self.parts.doors.kept.now.started.iter().filter(|c| c.state == State::Working);
        match working().count() {
            0 => (String::new(), None),
            n => (n.to_string(), working().any(|c| self.door_asks(c)).then_some(crate::look::WAIT)),
        }
    }

    fn door_asks(&self, came: &Came) -> bool {
        self.questions().any(|(known, _)| if came.swarm() { place(&known.swarm).is_some_and(|p| p.0 == came.id) } else { known.id == came.id })
    }

    /// How it stands with something that came in, or nothing if the history has to be asked.
    fn door_result(&self, ask: &Value) -> Result<Option<Value>, Value> {
        let came = self.door_came(ask)?;
        let asks = self.door_asks(came);
        let told = |state: &str, answer: &str, error: &str| Ok(Some(json!({ "ok": true, "id": came.id, "title": came.title, "model": came.model, "state": state, "partly": came.partly, "answer": answer, "error": error })));
        if came.state == State::Working {
            let waits = self.board.find(&came.id).is_some_and(needs_you);
            return told(if asks || waits { "asks" } else { "working" }, "", "");
        }
        if came.swarm() {
            return match self.board.find(&came.id) {
                None => told("stopped", "", "This swarm is no longer in Luma's list."),
                Some(s) if s.phase == Phase::Done => told("done", s.lead.reply.trim(), ""),
                // What the lead said last is then its plan, and no answer.
                Some(s) => told(if s.stopped() { "stopped" } else { "failed" }, "", s.error.as_deref().unwrap_or_default()),
            };
        }
        match self.parts.doors.said.get(&came.id) {
            Some((answer, error)) => told(json!(came.state).as_str().unwrap_or_default(), answer, error),
            None if came.turn.is_some() && self.history.stopped.is_none() => Ok(None),
            None => told("stopped", "", "Luma was closed while it worked."),
        }
    }

    /// The same for an answer from before Luma was closed.
    fn door_past(&self, ask: &Value, back: std::sync::mpsc::Sender<Value>, cx: &mut Context<Self>) {
        let Ok(came) = self.door_came(ask).cloned() else { return };
        let told = self.history.ask(json!({ "op": "door", "turn": came.turn }));
        cx.background_spawn(async move {
            let told = match told {
                Some(told) => told.await.ok().map(|t| t["data"].clone()).filter(Value::is_object),
                None => None,
            };
            let _ = back.send(match told {
                Some(told) => json!({ "ok": true, "id": came.id, "title": came.title, "model": came.model, "state": came.state, "partly": came.partly, "answer": told["reply"], "error": "" }),
                None => no("failed", "Luma's history does not have this answer any more."),
            });
        })
        .detach();
    }

    fn door_search(&self, ask: &Value) -> Result<impl Future<Output = Option<Value>> + use<>, Value> {
        self.door_ready()?;
        if !self.parts.doors.kept.now.on.search {
            return Err(no("person", "Other programs may not search Luma's messages. That can be allowed in Luma, under Settings, Other programs."));
        }
        let folder = local(ask["folder"].as_str().unwrap_or_default())?;
        let query = ask["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| no("wrong", "Say what to look for."))?;
        Ok(self.look_up(&folder.display().to_string(), "history_search", &json!({ "query": query })))
    }

    fn door_stop(&mut self, ask: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, Value> {
        let came = self.door_came(ask)?.clone();
        if came.state == State::Working {
            if !came.swarm() {
                self.stop(came.id.clone(), window, cx);
            } else {
                self.stop_squad(&came.id, window, cx);
            }
        }
        Ok(json!({ "ok": true, "id": came.id, "title": came.title, "model": came.model, "state": if came.state == State::Working { State::Stopped } else { came.state } }))
    }

    /// Puts something in the message box, or opens a folder. Nothing is sent.
    fn door_open(&mut self, ask: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, Value> {
        let (files, text) = (files(ask)?, crate::omp::plain(ask["text"].as_str().unwrap_or_default().trim()));
        desk::come_back(window, cx);
        // A dialog belongs to the folder and the page it was opened on.
        if self.dialog_open {
            self.say("Close the dialog first.", window, cx);
            return Err(no("person", "A dialog is open in Luma. Close it first."));
        }
        let (folders, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| f.is_dir());
        let folder = folders.first().map(PathBuf::as_path).or_else(|| files.first().filter(|_| self.project().is_none()).and_then(|f| f.parent()));
        let folder = folder.map(|f| f.display().to_string()).filter(|f| self.saved.project.as_ref() != Some(f));
        // IDA can ask for the chat that is open. In one of a swarm nobody else may write.
        let stay = ask["chat"] == "open" && self.chat().is_some_and(|c| c.known.own() && !self.in_swarm(c));
        match folder {
            // A document that is being written in the Vault belongs to the folder that is open, so the person is asked first.
            Some(folder) => self.leaving_doc(window, cx, move |this, window, cx| {
                this.open_project(&folder, window, cx);
                this.fill_box(&files, &text, stay, window, cx);
            }),
            None => self.fill_box(&files, &text, stay, window, cx),
        }
        Ok(json!({ "ok": true }))
    }

    /// Adds files and words to the message box of a new chat, or of the open one to `stay` in, after what is there already.
    fn fill_box(&mut self, files: &[PathBuf], text: &str, stay: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !stay {
            self.new_chat(window, cx);
        }
        self.page = Page::Chat;
        self.add_files(files, window, cx);
        if !text.is_empty() {
            self.input.update(cx, |input, cx| {
                let before = input.value().trim_end().to_string();
                let gap = if before.is_empty() { "" } else { "\n\n" };
                input.set_value("", window, cx);
                input.insert(format!("{before}{gap}{text}"), window, cx);
            });
            self.say("Another program wrote this into the box. Read it before you send it.", window, cx);
        }
    }

    fn door_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Ended { chat, turn, status } => {
                let out = self.chats.iter().find(|c| c.known.id == *chat).and_then(Chat::outcome).unwrap_or_default();
                let doors = &mut self.parts.doors;
                let Some(came) = doors.came_mut(chat).filter(|c| c.state == State::Working && c.turn.is_none()) else { return };
                came.turn = Some(*turn);
                doors.said.insert(chat.to_string(), (out.reply, out.error.unwrap_or_default()));
                let status = *status;
                self.door_settle(chat.to_string(), json!({ "op": "door", "turn": turn }), move |told| ended(told, status), window, cx);
            }
            Event::SwarmEnded { swarm, well } => {
                let stopped = self.board.find(swarm).is_some_and(Squad::stopped);
                if self.parts.doors.came(swarm).is_none() { return }
                let state = if *well { State::Done } else if stopped { State::Stopped } else { State::Failed };
                self.door_settle(swarm.to_string(), json!({ "op": "door_swarm", "swarm": swarm }), move |told| (state, state == State::Done && *told == true), window, cx);
            }
            _ => {}
        }
    }

    /// If the history could not note the message, nothing says that its answer ended.
    fn door_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting: Vec<_> = self.parts.doors.kept.now.started.iter().filter(|c| c.state == State::Working && !c.swarm() && c.turn.is_none()).map(|c| c.id.clone()).collect();
        for id in waiting {
            let chat = self.chats.iter().find(|c| c.known.id == id);
            if chat.is_some_and(Chat::running) {
                continue;
            }
            let out = chat.and_then(Chat::outcome).unwrap_or_default();
            let state = match out.state {
                squad::State::Done => State::Done,
                squad::State::Failed => State::Failed,
                _ => State::Stopped,
            };
            self.parts.doors.said.insert(id.clone(), (out.reply, out.error.unwrap_or_default()));
            if let Some(came) = self.parts.doors.came_mut(&id) {
                came.state = state;
            }
            self.keep_doors(window, cx);
            cx.notify();
        }
    }

    /// The history looks at each answer that ended, and answers in order. So once it answers this, it knows whether it was a refusal.
    /// `how` makes of that how it ended, and whether a part was refused.
    fn door_settle(&mut self, id: String, ask: Value, how: impl FnOnce(&Value) -> (State, bool) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let told = self.history.ask(ask);
        cx.spawn_in(window, async move |this, cx| {
            let told = match told {
                Some(told) => told.await.map_or(Value::Null, |mut told| told["data"].take()),
                None => Value::Null,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(came) = this.parts.doors.came_mut(&id) {
                    (came.state, came.partly) = how(&told);
                }
                this.keep_doors(window, cx);
                cx.notify();
            });
        })
        .detach();
    }
}

/// What a swarm uses on these routes without asking. It never goes from a plan to a key by itself, so such a key is left out.
fn models_of(ways: Vec<Way>) -> BTreeSet<String> {
    ways.into_iter().flat_map(|way| [Some(way.model), way.spare]).flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::{AT_ONCE, Came, FILES, HOUR, HOURLY, KNOWN, Mode, PathBuf, Saved, Snapshot, State, Value, access, ended, files, forget, full, json, local, model, models_of, named, paid, title, with_files};
    use crate::squad::Way;

    fn code<T: std::fmt::Debug>(said: Result<T, Value>) -> String {
        said.unwrap_err()["code"].as_str().unwrap().into()
    }

    fn came(at: u64, state: State) -> Came {
        Came { at, state, ..Default::default() }
    }

    #[test]
    fn only_so_many_may_come_in() {
        let day = 24 * HOUR;
        assert_eq!(full(&vec![came(day, State::Working); AT_ONCE - 1], day), None);
        assert!(full(&vec![came(0, State::Working); AT_ONCE], day).unwrap().contains("at work already"));
        assert!(full(&vec![came(day - HOUR + 1, State::Done); HOURLY], day).unwrap().contains("within an hour"));
        assert_eq!(full(&vec![came(day - HOUR, State::Done); KNOWN], day), None);
    }

    #[test]
    fn a_swarm_comes_to_what_its_routes_use_unasked() {
        let way = |model: &str, spare: Option<&str>, other: &str| Way { id: String::new(), name: String::new(), model: model.into(), paid: false, fallen: None, spare: spare.map(String::from), other: Some((other.into(), true)), hint: String::new(), effort: String::new() };
        // A plan first and a key second, and then two keys.
        assert_eq!(models_of(vec![way("plan/a", None, "key/b")]).into_iter().collect::<Vec<_>>(), ["plan/a"]);
        let both = models_of(vec![way("key/b", Some("key/a"), "key/a"), way("plan/a", None, "key/b"), way("plan/a", None, "key/c")]);
        assert_eq!(both.into_iter().collect::<Vec<_>>(), ["key/a", "key/b", "plan/a"]);
    }

    #[test]
    fn what_is_at_work_is_never_forgotten() {
        let mut all = vec![came(0, State::Done); KNOWN + 5];
        all[KNOWN + 2].state = State::Working;
        forget(&mut all);
        assert!(all.len() == KNOWN + 1 && all[KNOWN].state == State::Working);
    }

    #[test]
    fn nothing_gets_full_access() {
        assert!(access(&Value::Null) == Ok(Mode::Read) && access(&json!("read")) == Ok(Mode::Read) && access(&json!("ask")) == Ok(Mode::Ask));
        assert_eq!((code(access(&json!("full"))), code(access(&json!("Full"))), code(access(&json!("")))), ("refused".into(), "wrong".into(), "wrong".into()));
    }

    #[test]
    fn a_folder_has_one_name_however_it_is_written() {
        let folder = std::env::temp_dir().canonicalize().unwrap().join(format!("Luma-Doors-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("In")).unwrap();
        let real = folder.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        for other in [real.clone(), real.to_lowercase(), real.to_uppercase(), real.replace('\\', "/"), format!("{real}\\"), format!("{real}\\in\\..\\.")] {
            assert_eq!(local(&other), Ok(PathBuf::from(&real)), "{other}");
        }
        assert_eq!(local("c:/"), Ok(PathBuf::from("C:\\")));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_paths_of_this_pc_are_taken() {
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(local(&here.display().to_string()), Ok(here.clone()));
        for path in ["", "work", "..\\work", "C:work", "\\Windows", "\\\\server\\share", "\\\\?\\UNC\\server\\share", "\\\\.\\pipe\\x", "file:///C:/Windows", "C:\\not\\there"] {
            assert_eq!(code(local(path)), "wrong", "{path}");
        }
        assert!(local("\\\\server\\share").unwrap_err()["error"].as_str().unwrap().contains("in Luma itself"));
        assert!(super::here("C:\\", |_| true).unwrap_err()["error"].as_str().unwrap().contains("in Luma itself"));
        let one = here.display().to_string();
        assert_eq!(files(&json!({ "files": [one] })), Ok(vec![here]));
        assert_eq!(files(&json!({})), Ok(vec![]));
        assert_eq!((code(files(&json!({ "files": [one, 5] }))), code(files(&json!({ "files": vec![one.as_str(); FILES + 1] })))), ("wrong".into(), "wrong".into()));
    }

    #[test]
    fn a_program_names_itself_in_one_short_line() {
        assert_eq!(named(&json!("Claude Code")), "Claude Code");
        assert_eq!(named(&json!("a\n\n/share\tnow")), "a /share now");
        assert_eq!(named(&json!("x".repeat(500))).len(), 40);
        assert_eq!((named(&json!(" \n")), named(&Value::Null)), ("another program".into(), "another program".into()));
        assert_eq!((title("\n  What is this?\nmore"), title(""), title("a\u{202E}b")), ("What is this?".into(), String::new(), "a<U+202E>b".into()));
        assert_eq!((title(&"é".repeat(60)), title(&"é".repeat(61))), ("é".repeat(60), "é".repeat(60) + "…"));
        assert_eq!(with_files("Look", &["C:\\a".into()]), "Look\n\nFiles:\n- C:\\a");
    }

    #[test]
    fn a_plan_comes_first_and_a_key_only_with_a_yes() {
        let account = |count: usize, how: &str, model: &str| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "accountCount": count, "credentialType": how, "models": [{ "id": model }] }] });
        let mut state = json!({ "providers": { "openai": account(1, "api_key", "gpt"), "zai": account(1, "api_key", "glm"), "ollama": account(0, "", "llama") } });
        let read = |state: &Value| serde_json::from_value::<Snapshot>(state.clone()).unwrap();
        let s = read(&state);
        assert_eq!(["openai/gpt", "zai/glm", "ollama/llama", "gone/x"].map(|m| paid(&s, m)), [true, true, false, true]);
        // One on this PC costs nothing.
        assert_eq!(model(&s, None, "openai/gpt", false), Ok("ollama/llama".into()));
        assert_eq!(model(&s, None, "openai/gpt", true), Ok("openai/gpt".into()));
        assert_eq!((code(model(&s, Some("zai/glm"), "", false)), code(model(&s, Some("zai/other"), "", true))), ("person".into(), "wrong".into()));
        // The plan has the same model.
        state["providers"]["openai-codex"] = account(1, "oauth", "gpt");
        state["providers"]["ollama"]["enabled"] = json!(false);
        let s = read(&state);
        assert_eq!((model(&s, Some("openai/gpt"), "", false), model(&s, None, "zai/glm", false)), (Ok("openai-codex/gpt".into()), Ok("openai-codex/gpt".into())));
        state["providers"] = json!({ "openai": account(1, "api_key", "gpt") });
        assert_eq!(code(model(&read(&state), None, "openai/gpt", false)), "person");
        assert_eq!(code(model(&Snapshot::default(), None, "openai/gpt", true)), "person");
    }

    #[test]
    fn a_refusal_is_no_answer() {
        let told = |status: &str, refusal: Value| ended(&json!({ "status": status, "refusal": refusal }), "stopped");
        assert_eq!([told("done", Value::Null), told("failed", Value::Null), told("stopped", Value::Null)], [State::Done, State::Failed, State::Stopped].map(|s| (s, false)));
        // The history may be gone.
        assert_eq!((ended(&Value::Null, "done"), ended(&Value::Null, "failed")), ((State::Done, false), (State::Failed, false)));
        assert_eq!(told("done", json!({ "sure": true, "extent": "full" })), (State::Refused, false));
        assert_eq!(told("failed", json!({ "sure": true, "extent": "partial" })), (State::Refused, false));
        // One that only reads like it is the person's to judge.
        assert_eq!((told("done", json!({ "sure": false, "extent": "full" })), told("done", json!({ "sure": true, "extent": "partial" }))), ((State::Done, true), (State::Done, true)));
    }

    #[test]
    fn what_came_in_is_read_again() {
        let kept: Saved = serde_json::from_value(json!({ "on": { "programs": true }, "started": [{ "id": "team-1", "from": "Codex", "state": "refused", "later": 1 }] })).unwrap();
        assert!(kept.on.programs && !kept.on.paid && !kept.on.search);
        assert!(kept.started[0].swarm() && kept.started[0].state == State::Refused);
    }
}
