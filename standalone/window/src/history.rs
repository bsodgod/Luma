//! Every message to a model, with its answer: kept for the person to look up, and for the models to
//! build on. `history.mjs` does the work; it reads one line of JSON for each request.

use crate::Luma;
use crate::features;
use crate::hub;
use crate::link::Link;
use crate::look::*;
use crate::menu::{Aim, Rows, aimed};
use crate::omp::{Effort, Mode};
use crate::recipes::shown;
use crate::refusals::Refused;
use crate::saved::Known;
use crate::skills::AROUND;
use futures::StreamExt as _;
use futures::channel::oneshot;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::text::TextView;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::ops::Range;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// About how many tokens of past work a message brings along.
const GIVEN: u64 = 1200;
/// How the end of an old chat begins that a message brings along. `brought.mjs` writes it.
const RECORD: &str = "<past_records note=\"The end of a chat from";
/// So many ends of answers are kept for later while nothing can be saved.
const KEPT: usize = 50;
/// How long the search waits for the next letter.
const PAUSE: Duration = Duration::from_millis(200);

pub struct History {
    link: Option<Link>,
    /// Counts how often it was started. One that was let go has nothing more to say.
    run: usize,
    /// Why nothing is saved, and nothing can be read either.
    pub stopped: Option<SharedString>,
    /// Why it takes long now. Messages wait for it.
    waits: Option<SharedString>,
    /// Why the last message was not saved, though the history answers.
    failing: Option<SharedString>,
    /// How answers ended that could not be saved, the oldest first.
    unsaved: Vec<Ended>,
    /// Folders that moved, for which that is not saved yet.
    moves: Vec<Value>,
    /// The tab is open.
    pub on: bool,
    find: Entity<InputState>,
    /// Counts the lists asked for, so that a late one is not shown over a newer one.
    asked: usize,
    list: List,
    /// The last list could not be read.
    unread: bool,
    turn: Option<Turn>,
    _typing: Subscription,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct List {
    total: u64,
    /// Messages of features, which are not shown here.
    hidden: u64,
    /// What the person struck of all that models are told from before.
    struck: usize,
    turns: Vec<Brief>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Brief {
    #[serde(rename = "ref")]
    id: String,
    title: String,
    reply: String,
    model: String,
    status: String,
    origin: String,
    when: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Turn {
    id: u64,
    prompt: String,
    reply: String,
    tools: String,
    model: String,
    status: String,
    ts: u64,
}

/// How a message ended, to be saved with it.
pub struct Ended {
    pub turn: u64,
    pub model: String,
    pub reply: String,
    pub tools: String,
    pub status: &'static str,
    /// The model said something, and not only an error came.
    pub answered: bool,
    pub tokens: (u64, u64, u64),
    /// What models' services said when they failed on the way.
    pub faults: Vec<Value>,
    /// The chat, and which of its messages.
    pub at: (String, usize),
    pub provider: String,
    pub effort: Effort,
    pub mode: Mode,
}

impl Ended {
    /// One that nothing more is known of. `at` is its place in the chat.
    pub fn new(turn: u64, status: &'static str, known: &Known, at: usize) -> Self {
        let provider = known.model.split_once('/').map_or("", |m| m.0).into();
        Self { turn, status, at: (known.id.clone(), at), provider, effort: known.effort, mode: known.mode, model: String::new(), reply: String::new(), tools: String::new(), answered: false, tokens: (0, 0, 0), faults: vec![] }
    }
}

/// What a message is saved with, and what goes in front of it.
#[derive(Default, Deserialize)]
pub struct Begun {
    pub turn: u64,
    pub before: String,
}

/// Where something was said, and the words around it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Said {
    #[serde(rename = "ref")]
    pub id: String,
    pub chat: String,
    /// The person's words of that message, and how often they were sent in the chat before.
    pub prompt: String,
    pub before: usize,
    /// What was looked for stands between `\u{1}` and `\u{2}`.
    pub text: String,
    pub when: u64,
    /// Where that is, if it is no chat of Luma's.
    pub place: String,
}

impl Said {
    /// The words around it, and where in them the ones are that were looked for.
    pub fn marked(&self) -> (String, Vec<Range<usize>>) {
        let (mut text, mut marks) = (String::new(), vec![]);
        for part in self.text.split_inclusive('\u{2}') {
            let (before, found) = part.split_once('\u{1}').unwrap_or((part, ""));
            text += before;
            let from = text.len();
            text += found.trim_end_matches('\u{2}');
            if text.len() > from {
                marks.push(from..text.len());
            }
        }
        (text, marks)
    }
}

impl History {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search messages…"));
        let _typing = cx.subscribe_in(&find, window, |this, _, event: &InputEvent, _, cx| if matches!(event, InputEvent::Change) { this.list_soon(cx) });
        Self { link: None, run: 0, stopped: None, waits: None, failing: None, unsaved: vec![], moves: vec![], on: false, find, asked: 0, list: List::default(), unread: false, turn: None, _typing }
    }

    /// Asks the file something, if it is open.
    pub fn ask(&self, ask: Value) -> Option<oneshot::Receiver<Value>> {
        self.link.as_ref().map(|link| link.call(ask).1)
    }

    /// Why messages are not saved now, and whether that ends by itself.
    pub fn trouble(&self) -> Option<(&SharedString, bool)> {
        let ends = self.waits.as_ref().map(|why| (why, true));
        self.stopped.as_ref().map(|why| (why, false)).or(ends).or(self.failing.as_ref().map(|why| (why, false)))
    }

    /// Keeps the end of an answer until something can be saved again.
    fn keep(&mut self, end: Ended) {
        self.unsaved.push(end);
        if self.unsaved.len() > KEPT {
            self.unsaved.remove(0);
        }
    }
}

/// What the history gave as an answer, or why it did not. Without words it is not there at all.
fn told(answer: Option<Value>) -> Result<Value, String> {
    let mut answer = answer.ok_or_else(String::new)?;
    if answer["ok"] == true { Ok(answer["data"].take()) } else { Err(answer["error"].as_str().unwrap_or_default().into()) }
}

/// What outside of Luma is in the way of the history, if it is that, and what the person can do about it.
fn outside(error: &str) -> Option<[&'static str; 2]> {
    let its = error.to_lowercase();
    if its.contains("disk is full") {
        Some(["the disk is full", "Make room"])
    } else if its.contains("locked") {
        Some(["another program holds the file with your messages", "Close it"])
    } else {
        None
    }
}

/// An error of the history, in words that say what to do about it.
fn reason(error: &str) -> String {
    match outside(error) {
        Some([why, act]) => format!("Messages are not saved now, because {why}. {act}, and Luma goes on by itself."),
        None => format!("Messages are not saved now: {}.", error.trim_end_matches('.')),
    }
}

/// The same for words that were to be deleted.
pub fn undeleted(error: &str) -> String {
    match outside(error) {
        Some([why, act]) => format!("Nothing was deleted, because {why}. {act} and try again."),
        None if error.is_empty() => "Nothing was deleted, because the history does not answer now.".into(),
        None => format!("Nothing was deleted: {}.", error.trim_end_matches('.')),
    }
}

/// Where words that were deleted can still be read, and why. Nothing, if they are gone for good.
pub fn remains(done: &Value) -> String {
    let later = "so some of their words stay in it until a later start of Luma.";
    let file = match done["later"].as_str() {
        Some("full") => format!(" The disk is too full to clean the file now, {later}"),
        Some("held") => format!(" Another program holds the file now, {later}"),
        _ => String::new(),
    };
    let aside = if done["aside"] == true { " A damaged file that Luma kept can still have them. Settings shows it under “OMP and Vault”." } else { "" };
    file + aside
}

/// Whether to save something once more after it failed with this error. What outside of Luma was in the way can go, and
/// without words the history did not run. Anything else would only fail again, so it gets one more try and not a second (`again`).
fn once_more(error: &str, again: bool) -> bool {
    !again || error.is_empty() || outside(error).is_some()
}

/// Whether the end of an old chat goes along with this message.
pub fn goes_on(text: &str) -> bool {
    text.starts_with(RECORD)
}

/// The two tools a model has for what was said before.
pub fn tools() -> Value {
    json!([
        {
            "name": "history_search",
            "label": "Search history",
            "description": "Search every past message, reply and Vault note of this project, by any model. Gives short matches with a [ref] each.",
            "parameters": { "type": "object", "properties": { "query": { "type": "string" }, "limit": { "type": "integer", "minimum": 1, "maximum": 30 } }, "required": ["query"] },
            "loadMode": "essential"
        },
        {
            "name": "history_read",
            "label": "Read history",
            "description": "Read one past message or note in full by its ref, such as turn:12 or note:02-Notes/parser.md. A long one comes in parts: turn:62/2 is the second.",
            "parameters": { "type": "object", "properties": { "ref": { "type": "string" } }, "required": ["ref"] },
            "loadMode": "essential"
        }
    ])
}

/// The answer to a model that used one of them.
pub fn result(id: &str, answer: Option<&Value>) -> Value {
    let failed = answer.is_none_or(|a| a["ok"] != true);
    let text = answer.and_then(|a| a["data"].as_str().or(a["error"].as_str())).unwrap_or("The history cannot be read now.");
    json!({ "type": "host_tool_result", "id": id, "result": { "content": [{ "type": "text", "text": text }] }, "isError": failed })
}

/// A message without what the window put in front of it.
fn bare(text: &str) -> &str {
    let text = match text.strip_prefix("<past_records").and_then(|t| t.split_once("</past_records>")) {
        Some((_, rest)) => rest.trim_start(),
        None => text,
    };
    let text = match text.strip_prefix("<files_put_back>\n").and_then(|t| t.split_once("\n</files_put_back>\n\n")) {
        Some((_, rest)) => rest,
        None => text,
    };
    let [before, after] = AROUND;
    text.strip_prefix(before).and_then(|t| t.split_once(after)).map_or(text, |(_, rest)| rest)
}

/// The person's words, without what the window put around them.
pub fn said(text: &str) -> String {
    let text = crate::code::without_screen(bare(text));
    shown(match text.split_once("\n\n<swarm>\n") {
        Some((about, rules)) if rules.trim_end().ends_with("</swarm>") => about,
        _ => text,
    })
}

/// Whether something in it was made harmless when it was sent. Then it is not taken for the person's own.
pub fn others(text: &str) -> bool {
    crate::recipes::hushed(bare(text))
}

/// All that a model got to do with, if the window put something under the words that `said` leaves out.
pub fn whole(text: &str) -> Option<String> {
    (text.contains("\n\n<swarm>\n") && text.trim_end().ends_with("</swarm>")).then(|| shown(bare(text)))
}

/// How long ago something was.
pub fn ago(when: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    match now.saturating_sub(when) / 60_000 {
        0 => "just now".into(),
        m @ 1..60 => format!("{m}m ago"),
        m @ 60..1440 => format!("{}h ago", m / 60),
        m => format!("{}d ago", m / 1440),
    }
}

fn color(status: &str) -> u32 {
    match status {
        "done" => GOOD,
        "running" => WAIT,
        "stopped" => DIM,
        _ => BAD,
    }
}

impl Luma {
    pub fn start_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One that cannot save may do so when it opens the file anew.
        if self.history.link.is_some() && self.history.failing.is_none() {
            return;
        }
        self.history.run += 1;
        let run = self.history.run;
        let start = || {
            let node = hub::node()?;
            let script = hub::home().join("history.mjs");
            hub::put(&script, include_bytes!("history.mjs")).map_err(|e| format!("{} cannot be written: {e}", script.display()))?;
            for (name, text) in features::FILES {
                hub::put(&hub::home().join(name), text).map_err(|e| format!("{name} cannot be written: {e}"))?;
            }
            let mut command = Command::new(node);
            command.arg("--disable-warning=ExperimentalWarning").arg(script).arg(hub::home().join("history.db")).current_dir(hub::home());
            Link::start(command, &hub::home().join("history.log"), true).map_err(|e| e.to_string())
        };
        let mut events = match start() {
            Ok((link, events)) => {
                (self.history.link, self.history.stopped, self.history.waits, self.history.failing) = (Some(link), None, None, None);
                self.list_refusals(cx);
                for ask in std::mem::take(&mut self.history.moves) {
                    self.move_saved(ask, false, window, cx);
                }
                for end in std::mem::take(&mut self.history.unsaved) {
                    self.finish(end, false, window, cx);
                }
                if self.history.on {
                    self.list_turns(cx);
                }
                events
            }
            Err(why) => {
                (self.history.link, self.history.stopped) = (None, Some(format!("Messages are not saved: {why}").into()));
                return;
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            while let Some(line) = events.next().await {
                let _ = this.update_in(cx, |this, window, cx| if this.history.run == run { this.history_says(&line, window, cx) });
            }
            let _ = this.update(cx, |this, cx| {
                if this.history.run != run {
                    return;
                }
                (this.history.link, this.history.waits) = (None, None);
                let why = || format!("Messages are not saved, because what saves them stopped. Press Start again. Details are in {}.", hub::home().join("history.log").display()).into();
                this.history.stopped.get_or_insert_with(why);
                cx.notify();
            });
        })
        .detach();
    }

    /// What it tells by itself: that it mends the file and then that it did, or why it ends.
    fn history_says(&mut self, line: &Value, window: &mut Window, cx: &mut Context<Self>) {
        self.history.waits = line["wait"].as_str().map(|why| why.to_string().into());
        if let Some(text) = line["say"].as_str() {
            self.fail(text.into(), window, cx);
        }
        if let Some(why) = line["stop"].as_str() {
            self.history.stopped = Some(why.to_string().into());
        }
        cx.notify();
    }

    /// Saves a message and finds what belongs to it, if that can still go along (`brings`). `from` is an old chat that this
    /// one goes on with, for a model that was not told of it yet. `saved_now` takes the answer.
    pub fn begin_turn(&self, known: &Known, model: &str, prompt: &str, brings: bool, from: Option<String>) -> impl Future<Output = Result<Begun, String>> + use<> {
        let (project, chat, origin) = (&known.project, known.called(), known.asker());
        // OMP's own commands have to come first in a message. A chat that only a feature shows gets what that gives it.
        let tokens = if !brings || prompt.starts_with('/') || origin.starts_with('.') { 0 } else { GIVEN };
        // While this folder is still being read, the message goes without its notes. It does not wait for them.
        let notes = self.vault_here().filter(|_| self.saved.project.as_ref() == Some(project)).map(|v| &v.path);
        let ask = json!({ "op": "begin", "cwd": project, "chat": chat, "origin": origin, "model": model, "prompt": prompt, "notes": notes, "tokens": tokens, "from": from });
        let answer = self.history_answer(ask);
        async move { serde_json::from_value(answer.await?).map_err(|e| e.to_string()) }
    }

    /// The answer of the history. The error has no words if it does not run, for that is told already.
    fn history_answer(&self, ask: Value) -> impl Future<Output = Result<Value, String>> + use<> {
        let answer = self.history.link.as_ref().map(|l| l.call(ask).1);
        async move {
            let answer = match answer {
                Some(answer) => answer.await.ok(),
                None => None,
            };
            told(answer)
        }
    }

    /// Shows whether the history can save now. If it can, it also gets what it could not save before.
    pub fn saved_now<T>(&mut self, answer: Result<T, String>, window: &mut Window, cx: &mut Context<Self>) -> Option<T> {
        match answer {
            Ok(answer) => {
                self.history.failing = None;
                for ask in std::mem::take(&mut self.history.moves) {
                    self.move_saved(ask, true, window, cx);
                }
                for end in std::mem::take(&mut self.history.unsaved) {
                    self.finish(end, true, window, cx);
                }
                Some(answer)
            }
            Err(why) => {
                if !why.is_empty() {
                    self.history.failing = Some(reason(&why).into());
                }
                None
            }
        }
    }

    /// The person said that the folder of these chats is another one now. What was saved for it goes there.
    pub fn history_moved(&mut self, from: &str, to: &str, chats: &[String], window: &mut Window, cx: &mut Context<Self>) {
        self.move_saved(json!({ "op": "moved", "from": from, "to": to, "chats": chats }), false, window, cx);
    }

    /// What cannot be moved now is moved once the history can save. `again` is that second time.
    fn move_saved(&mut self, ask: Value, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let moved = self.history_answer(ask.clone());
        cx.spawn_in(window, async move |this, cx| {
            let moved = moved.await;
            let _ = this.update_in(cx, |this, window, cx| {
                cx.notify();
                let more = moved.as_ref().is_err_and(|why| once_more(why, again));
                if this.saved_now(moved, window, cx).is_none() && more {
                    this.history.moves.push(ask);
                }
            });
        })
        .detach();
    }

    /// What came along with a chat's messages is not all in its conversation, so it may come along again.
    pub fn given_back(&self, known: &Known) {
        if let Some(link) = &self.history.link {
            link.send(&json!({ "op": "given_back", "chat": known.called() }));
        }
    }

    pub fn finish_turn(&mut self, end: Ended, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(end, false, window, cx);
        if self.history.on {
            self.list_turns(cx);
        }
    }

    /// Saves how an answer ended. `again` is one that was kept for that before.
    fn finish(&mut self, end: Ended, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (input, cached, output) = end.tokens;
        let saved = self.history_answer(json!({ "op": "finish", "turn": end.turn, "model": end.model, "reply": end.reply, "tools": end.tools, "status": end.status, "answered": end.answered, "input": input, "cached": cached, "output": output, "provider": end.provider, "effort": end.effort, "access": end.mode, "faults": end.faults }));
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            let _ = this.update_in(cx, |this, window, cx| {
                cx.notify();
                let more = saved.as_ref().is_err_and(|why| once_more(why, again));
                let Some(found) = this.saved_now(saved, window, cx) else {
                    if more {
                        this.history.keep(end);
                    }
                    return;
                };
                if let Ok(refused) = serde_json::from_value::<Refused>(found) {
                    this.was_refused(end.turn, &end.at, refused, window, cx);
                    this.list_refusals(cx);
                }
            });
        })
        .detach();
    }

    /// Runs one of the tools for a model.
    pub fn look_up(&self, project: &str, name: &str, args: &Value) -> impl Future<Output = Option<Value>> + use<> {
        let answer = self.history.link.as_ref().map(|l| l.call(json!({ "op": "tool", "cwd": project, "name": name, "args": args })).1);
        async move { answer?.await.ok() }
    }

    fn ask_history(&self, mut ask: Value, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Value, &mut Context<Self>) + 'static) {
        let (Some(link), Some(project)) = (&self.history.link, &self.saved.project) else { return };
        ask["cwd"] = project.as_str().into();
        let answer = link.call(ask).1;
        cx.spawn(async move |this, cx| {
            let Ok(mut answer) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                then(this, answer["data"].take(), cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Looks for words in what was said in every chat that is listed, the newest first. With `rest` also in what else the
    /// history of this folder has.
    pub fn find_said(&self, query: &str, rest: bool, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Vec<Said>, String>, &mut Context<Self>) + 'static) {
        let chats: Vec<_> = self.saved.chats.iter().map(|c| c.id.as_str()).collect();
        let ask = json!({ "op": "said", "query": query, "chats": chats, "cwd": self.saved.project.as_ref().filter(|_| rest) });
        let answer = self.history.link.as_ref().map(|l| l.call(ask).1);
        cx.spawn(async move |this, cx| {
            let answer = match answer {
                Some(answer) => answer.await.ok(),
                None => None,
            };
            let said = answer.and_then(|mut a| serde_json::from_value(a["data"].take()).ok()).ok_or("The messages cannot be searched now. Luma's window on the PC says why.".to_string());
            let _ = this.update(cx, |this, cx| {
                then(this, said, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn show_history(&mut self, cx: &mut Context<Self>) {
        self.history.on = true;
        self.list_turns(cx);
        cx.notify();
    }

    /// The person still types.
    fn list_soon(&mut self, cx: &mut Context<Self>) {
        self.history.asked += 1;
        let asked = self.history.asked;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| if this.history.asked == asked { this.list_turns(cx) });
        })
        .detach();
    }

    pub fn list_turns(&mut self, cx: &mut Context<Self>) {
        self.history.asked += 1;
        let (asked, query) = (self.history.asked, self.history.find.read(cx).value().to_string());
        self.ask_history(json!({ "op": "list", "query": query }), cx, move |this, data, _| {
            if this.history.asked == asked {
                this.history.unread = data.is_null();
                this.history.list = serde_json::from_value(data).unwrap_or_default();
            }
        });
    }

    /// The project changed, so this is another history.
    pub fn leave_history(&mut self, cx: &mut Context<Self>) {
        (self.history.list, self.history.turn) = (List::default(), None);
        self.list_turns(cx);
    }

    pub fn open_turn(&mut self, id: &str, cx: &mut Context<Self>) {
        self.ask_history(json!({ "op": "turn", "ref": id }), cx, |this, data, _| this.history.turn = serde_json::from_value(data).ok());
    }

    fn forget_turn(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let (title, text) = match id {
            Some(_) => ("Forget this message?", "It is removed from the history and from the refusals, and models no longer find it. What came with its answer goes from the Shelf too, except what has a star. The chat itself stays."),
            None => ("Forget all messages?", "The whole history of this project is removed, and models no longer find it. What came with the answers goes from the Shelf too, except what has a star. The chats, the documents and what the Refusals page collected stay. The list of IDA changes stays, without its scripts. The chats themselves still hold the words."),
        };
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let gone = this.history.ask(json!({ "op": "forget", "ref": id, "cwd": this.saved.project, "folders": this.resume_folders() }));
            let id = id.clone();
            cx.spawn_in(window, async move |this, cx| {
                let answer = match gone {
                    Some(gone) => gone.await.ok(),
                    None => None,
                };
                let _ = this.update_in(cx, |this, window, cx| {
                    let done = told(answer);
                    if let Ok(done) = &done {
                        let folders: Vec<_> = done["same"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                        this.resume_forgets(id.as_deref(), &folders, window, cx);
                    }
                    match done.map(|gone| remains(&gone)) {
                        Ok(left) if left.is_empty() => {}
                        Ok(left) => this.say(format!("The messages are forgotten.{left}"), window, cx),
                        Err(why) => this.fail(undeleted(&why), window, cx),
                    }
                    this.history.turn = None;
                    this.list_turns(cx);
                });
            })
            .detach();
        };
        self.confirm(title, text, "Forget", act, cx);
    }

    pub fn turn_rows(&self, id: String, rows: Rows) -> Rows {
        let gone = id.clone();
        let recipe = id.clone();
        rows.add("Open", move |this, _, cx| this.open_turn(&id, cx)).add("Save as a recipe…", move |this, window, cx| this.recipe_of_turn(&recipe, window, cx)).danger("Forget…", move |this, _, cx| this.forget_turn(Some(gone.clone()), cx))
    }

    /// What stands at the right of the tabs.
    pub fn history_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let total = self.history.list.total;
        let clear = (total + self.history.list.hidden > 0).then(|| button("forget-all", "Forget all").ghost().on_click(cx.listener(|this, _, _, cx| this.forget_turn(None, cx))));
        let struck = self.history.list.struck;
        let struck = (struck > 0).then(|| button("struck", format!("Out of date ({struck})")).ghost().on_click(cx.listener(|this, _, window, cx| this.knew_struck(window, cx))));
        row().gap_2().child(mono().child(format!("{total} message{}", if total == 1 { "" } else { "s" }))).children(struck).children(clear)
    }

    pub fn history_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let h = &self.history;
        let open = h.turn.as_ref().map(|t| format!("turn:{}", t.id));
        let rows = h.list.turns.iter().map(|t| {
            let (id, about) = (t.id.clone(), format!("{} · {} · {}", ago(t.when), t.origin, t.model));
            aimed(keyed(entry(SharedString::from(t.id.clone()), open.as_ref() == Some(&t.id))), Aim::Turn(t.id.clone()), cx)
                .aria_label(t.title.clone())
                .child(row().gap_2().child(dot(color(&t.status))).child(div().flex_1().min_w_0().child(pair(t.title.clone(), about))))
                .when(!t.reply.is_empty(), |d| d.child(small().pl(px(15.)).truncate().child(t.reply.clone())))
                .on_click(cx.listener(move |this, _, _, cx| this.open_turn(&id, cx)))
        });
        let none = h.list.turns.is_empty().then(|| {
            let why = match h.list.total {
                0 if h.stopped.is_some() || h.unread => "Your messages cannot be read now.",
                0 => "Nothing yet. Every message you send in this project is saved here, with its answer.",
                _ => "No messages match.",
            };
            small().p_4().text_center().child(why)
        });
        let list = aside(&h.find).child(col().id("turns").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(rows).children(none));
        split().child(list).child(self.turn_view(cx))
    }

    fn turn_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let side = reader();
        let Some(t) = &self.history.turn else {
            return side.items_center().justify_center().p_6().child(small().text_center().child("Pick a message to read it with its answer. Models get the ones that match what you ask, and can search the rest."));
        };
        let (id, turn) = (format!("turn:{}", t.id), t.id);
        let gone = id.clone();
        let head = row()
            .flex_none()
            .gap_2()
            .px_4()
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(div().flex_1().min_w_0().child(pair(t.model.clone(), format!("{} · {} · {id}", ago(t.ts), t.status))))
            .child(button("turn-refused", "Was refused").ghost().tooltip("The model turned this down, and Luma did not notice").on_click(cx.listener(move |this, _, window, cx| this.add_refusal(turn, window, cx))))
            .child(button("forget-turn", "Forget").ghost().on_click(cx.listener(move |this, _, _, cx| this.forget_turn(Some(gone.clone()), cx))));
        let part = |name: &str| small().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(name.to_string());
        let links = Self::links(cx);
        let text = |what: &str, text: &str| TextView::markdown(SharedString::from(format!("{what}-{}-{}", t.id, t.status)), text.to_string()).selectable(true).on_link_click(links.clone());
        let words = col()
            .id(SharedString::from(format!("turn-text-{}", t.id)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_2()
            .child(part("Message"))
            .child(text("message", &t.prompt))
            .child(part("Answer").pt_2())
            .child(if t.reply.is_empty() { small().child("None.").into_any_element() } else { text("answer", &t.reply).into_any_element() })
            .when(!t.tools.is_empty(), |d| d.child(part("Tools").pt_2()).children(t.tools.lines().map(|l| mono().child(l.to_string()))));
        side.child(head).child(words)
    }
}

#[cfg(test)]
mod tests {
    use super::{RECORD, Said, goes_on, once_more, reason, remains, result, said, told, undeleted, whole};
    use serde_json::json;

    #[test]
    fn only_the_persons_words_are_shown() {
        assert_eq!(said("<past_records note=\"x\">\n[turn:1] a\n</past_records>\n\nfix it"), "fix it");
        assert_eq!(said("what is <past_records>?"), "what is <past_records>?");
        assert_eq!(said("<past_records without an end"), "<past_records without an end");
        assert_eq!(said("<past_records>\na\n</past_records>\n\nTitle\n\nTask\n\n<swarm>\nrules\n</swarm>"), "Title\n\nTask");
        assert_eq!(said("see\n\n<swarm>\nhere"), "see\n\n<swarm>\nhere");
        // Without the past records, which would come along once more.
        let results = "Results: a\n\n<swarm>\nall of it\n</swarm>";
        assert_eq!(whole(&format!("<past_records note=\"x\">\n[turn:1] a\n</past_records>\n\n{results}")).as_deref(), Some(results));
        assert!(whole("see\n\n<swarm>\nhere").is_none() && whole("Results: a").is_none());
    }

    #[test]
    fn found_words_are_marked() {
        let marked = |text: &str| Said { text: text.into(), ..Default::default() }.marked();
        assert_eq!(marked("the \u{1}caché\u{2} is \u{1}full\u{2}."), ("the caché is full.".into(), vec![4..10, 14..18]));
        assert_eq!(marked("nothing"), ("nothing".into(), vec![]));
        assert_eq!(marked("cut \u{1}off"), ("cut off".into(), vec![4..7]));
    }

    #[test]
    fn the_person_hears_why_nothing_is_saved() {
        assert_eq!(reason("database or disk is full"), "Messages are not saved now, because the disk is full. Make room, and Luma goes on by itself.");
        assert_eq!(reason("database is locked"), "Messages are not saved now, because another program holds the file with your messages. Close it, and Luma goes on by itself.");
        assert_eq!(reason("disk I/O error"), "Messages are not saved now: disk I/O error.");
        assert_eq!(undeleted("database is locked"), "Nothing was deleted, because another program holds the file with your messages. Close it and try again.");
        assert_eq!(undeleted(""), "Nothing was deleted, because the history does not answer now.");
        assert_eq!(told(Some(json!({ "ok": true, "data": 7 }))), Ok(json!(7)));
        assert_eq!(told(Some(json!({ "ok": false, "error": "no" }))), Err("no".into()));
        assert_eq!(told(None), Err(String::new()));
    }

    /// Another program can hold the file over many messages, and none of the ends may be lost to that.
    #[test]
    fn what_was_in_the_way_does_not_cost_an_answer() {
        for why in ["database is locked", "database or disk is full", ""] {
            assert!(once_more(why, false) && once_more(why, true), "{why}");
        }
        assert!(once_more("no such column: x", false) && !once_more("no such column: x", true));
    }

    #[test]
    fn the_person_hears_where_deleted_words_still_are() {
        assert_eq!(remains(&json!({ "gone": 3, "later": "", "aside": false })), "");
        assert_eq!(remains(&json!({ "gone": 1 })), "");
        assert!(remains(&json!({ "later": "full" })).contains("disk is too full") && remains(&json!({ "later": "held" })).contains("Another program"));
        assert!(remains(&json!({ "later": "", "aside": true })).starts_with(" A damaged file"));
    }

    #[test]
    fn the_end_of_an_old_chat_is_known_by_its_start() {
        assert!(include_str!("brought.mjs").contains(&format!("`{RECORD} ")));
        assert!(goes_on(&format!("{RECORD} Codex that\">\na\n</past_records>\n\nb")) && !goes_on("<past_records note=\"x\">\na\n</past_records>\n\nb"));
    }

    #[test]
    fn a_model_always_gets_an_answer() {
        assert_eq!(result("7", Some(&json!({ "ok": true, "data": "hit" }))), json!({ "type": "host_tool_result", "id": "7", "result": { "content": [{ "type": "text", "text": "hit" }] }, "isError": false }));
        assert_eq!(result("7", None)["isError"], true);
        assert_eq!(result("7", Some(&json!({ "ok": false, "error": "no" })))["result"]["content"][0]["text"], "no");
    }
}
