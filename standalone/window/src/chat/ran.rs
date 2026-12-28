//! What an answer really ran: one line under it that no model wrote, the list of its commands, and "Try it", which runs
//! one command that the person set for the folder.
//!
//! `told` says what each step did and counts, `line` knows what a command line is, `says` what an answer claims, `run`
//! is the process of "Try it", `view` draws, and `phone` tells phones.

mod line;
mod phone;
mod run;
mod says;
pub mod told;
mod view;

use super::changes::State;
use super::{Chat, End, Message};
use crate::board::{self, place};
use crate::features::{BARE, Event, Feature, Phone};
use crate::keep::Kept;
use crate::squad::{Phase, Squad};
use crate::undo::Change;
use crate::{Page, Luma, changed, folders, hub, undo};
use futures::future::{Either, select};
use gpui_kit::*;
use run::Try;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};
use told::{Did, Line, Tally, Whose};

pub const FEATURE: Feature = Feature {
    id: "ran",
    news: Some(Luma::ran_hears),
    beat: Some(Luma::ran_keeps),
    on_swarm: Some(Luma::ran_swarm),
    dialog: Some((Luma::ran_form, |this| this.parts.ran.form = None)),
    deeds: &[("try-it", "Try it", "", Luma::ran_key)],
    closes: Some(|this, _, _| this.ran_closes()),
    loses: Some(|this, _| this.parts.ran.tries.iter().find(|t| t.runs()).map(|t| format!("“{}” still runs. It ends with Luma.", told::brief(&t.command)))),
    phone: Some(Phone { told: |_, _| Value::Null, act: Luma::ran_from_phone }),
    ..BARE
};

/// What is noted is saved this often at most.
const SAVE: Duration = Duration::from_secs(10);
/// How often what a command writes is shown anew while it runs.
const TICK: Duration = Duration::from_millis(500);

/// What is kept in `ran.json`. Nothing of what a command wrote is in it, for that can hold keys.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    /// The command of each folder. Only the dialog on this PC sets it.
    folders: BTreeMap<String, String>,
    /// What the agents of each swarm ran.
    swarms: BTreeMap<String, Tally>,
}

pub struct Ran {
    notes: Kept<Notes>,
    fresh: bool,
    saved: Instant,
    /// The steps of agents: how many changes there were in the swarm when one began, by its chat and call, and whether it
    /// ended or went on in the background.
    began: HashMap<(String, String), (u32, bool)>,
    tries: Vec<Try>,
    count: u64,
    /// The answers whose commands are listed, by chat and place.
    open: HashSet<(String, usize)>,
    form: Option<view::Form>,
}

/// What a folder goes by, however its path is written.
fn key(folder: &str) -> String {
    folder.strip_prefix(r"\\?\").unwrap_or(folder).replace('\\', "/").trim_end_matches('/').to_lowercase()
}

impl Ran {
    pub fn new() -> Self {
        let mut notes = Kept::<Notes>::load("ran");
        // Luma did not close as it should, so what came after this was saved is missing.
        for tally in notes.now.swarms.values_mut().filter(|t| t.open) {
            tally.cut_off();
            tally.open = false;
        }
        Self { notes, fresh: false, saved: Instant::now(), began: HashMap::new(), tries: vec![], count: 0, open: HashSet::new(), form: None }
    }

    fn command(&self, folder: &str) -> Option<&str> {
        // A copy is tried with the command of its original.
        self.notes.now.folders.get(&key(&crate::apart::original(&hub::home(), folder))).map(String::as_str)
    }

    /// The folder lies elsewhere now. A command that was set for the new place stays.
    pub fn moved(&mut self, from: &str, to: &str) {
        if let Some(command) = self.notes.now.folders.remove(&key(from)) {
            self.notes.now.folders.entry(key(to)).or_insert(command);
            self.fresh = true;
        }
    }

    /// Whether a command of the person's runs in this folder, or in one above or below it.
    pub fn runs_in(&self, folder: &str) -> bool {
        self.tries.iter().any(|t| t.runs() && undo::overlap(&t.folder, folder))
    }

    /// Files in this folder may be others now, so what was tried before says nothing any more.
    pub fn stale(&mut self, folder: &str) {
        self.tries.iter_mut().filter(|t| undo::overlap(&t.folder, folder)).for_each(|t| t.stale = true);
    }

    /// The last try in a folder, if there is something to show of it.
    fn tried(&self, folder: &str) -> Option<&Try> {
        self.tries.iter().find(|t| key(&t.folder) == key(folder)).filter(|t| t.runs() || !t.stale)
    }

    fn save(&mut self) -> Result<(), String> {
        self.saved = Instant::now();
        let done = self.notes.save();
        self.fresh = done.is_err();
        done
    }

    /// What this agent still runs, or every agent, was not heard to the end and can have been anything.
    fn cut_off(&mut self, chat: Option<&str>, swarm: impl Fn(&str) -> Option<String>) {
        for ((of, _), _) in self.began.extract_if(|(of, _), (_, ended)| chat.is_none_or(|chat| chat == of && !*ended)) {
            if let Some(id) = swarm(&of) {
                self.notes.now.swarms.entry(id).or_default().cut_off();
                self.fresh = true;
            }
        }
    }
}

/// Reads the end of a command that went on in the background, from what OMP kept of a chat.
pub(super) fn late(entry: &Value, all: &mut [Message]) {
    if entry["customType"] == "job_result" {
        let (data, result) = (&entry["data"], &entry["data"]["result"]);
        ends(all, &data["toolCallId"], &data["toolName"], result["isError"] == true, result);
    }
}

/// The result of a step, if this line of OMP's tells of its end. One that went on in the background ends with an update.
fn ended(raw: &Value) -> Option<&Value> {
    let over = |result: &Value| matches!(result["details"]["async"]["state"].as_str(), Some("completed" | "failed" | "cancelled"));
    match raw["type"].as_str()? {
        "tool_execution_end" => Some(&raw["result"]),
        "tool_execution_update" => Some(&raw["partialResult"]).filter(|result| over(result)),
        _ => None,
    }
}

/// Notes how a step ended, in whichever message it began. Says where that is.
fn ends(all: &mut [Message], call: &Value, tool: &Value, failed: bool, result: &Value) -> Option<(usize, usize)> {
    let (call, tool) = (call.as_str()?, tool.as_str()?);
    let (at, i) = all.iter().enumerate().rev().find_map(|(at, m)| Some((at, m.tools.iter().position(|t| t.id == call)?)))?;
    let failed = failed || result["details"]["async"]["state"] == "failed";
    all[at].tools[i].step.ends(tool, failed, result);
    Some((at, i))
}

impl Chat {
    /// The messages of the answer that ends here. What was put into one while it was written is no answer of its own.
    fn answered(&self, at: usize) -> Option<&[Message]> {
        let goes_on = self.messages.get(at + 1).is_some_and(|next| next.joins);
        self.messages.get(at).filter(|m| m.end != End::Running && !goes_on)?;
        let from = self.messages[..=at].iter().rposition(|m| !m.joins).unwrap_or_default();
        Some(&self.messages[from..=at])
    }
}

impl Message {
    /// The files that are different since it, if Luma looked.
    fn made(&self) -> Option<&[Change]> {
        if let State::Made(answer) = &self.changes { Some(&answer.files) } else { None }
    }

    /// Whether it can have changed files. Most answers have not, and are not looked at closer.
    fn touched(&self) -> bool {
        self.made().is_some_and(|files| !files.is_empty()) || self.tools.iter().any(|t| matches!(t.step.did, Did::Wrote(_) | Did::Ran { changes: true, .. }))
    }
}

impl Luma {
    fn ran_hears(&mut self, event: &Event, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } => self.ran_step(chat, raw, cx),
            Event::Ended { chat, .. } => {
                self.ran_cut_off(Some(chat));
                if self.current == *chat {
                    // The one before it loses its button.
                    self.ran_measure(true, cx);
                }
            }
            Event::SwarmEnded { swarm, .. } => {
                let ran = &mut self.parts.ran;
                if let Some(tally) = ran.notes.now.swarms.get_mut(*swarm).filter(|t| t.open) {
                    tally.open = false;
                    let _ = ran.save();
                }
            }
            _ => {}
        }
    }

    /// Notes what a step of a chat did when it ends.
    fn ran_step(&mut self, chat: &str, raw: &Value, cx: &mut Context<Self>) {
        if raw["type"] == "tool_execution_start" {
            return self.ran_begins(chat, raw);
        }
        let Some(result) = ended(raw) else { return };
        let Some(c) = self.chats.iter_mut().find(|c| c.known.id == chat) else { return };
        let at = ends(&mut c.messages, &raw["toolCallId"], &raw["toolName"], raw["isError"] == true, result);
        // One that began when no answer ran is not in the chat.
        let step = at.map_or_else(|| told::Step { did: Did::Unsure, ..Default::default() }, |(at, i)| c.messages[at].tools[i].step.clone());
        let (folder, swarm) = (c.known.place().to_string(), place(&c.known.swarm).map(|(id, _)| id.to_string()));
        let ran = &mut self.parts.ran;
        if step.did != Did::Look {
            ran.stale(&folder);
        }
        if let Some(id) = swarm {
            let call = (chat.to_string(), raw["toolCallId"].as_str().unwrap_or_default().to_string());
            let began = ran.began.remove(&call).map_or(0, |b| b.0);
            if step.did == Did::Open {
                ran.began.insert(call, (began, true));
            }
            let tally = ran.notes.now.swarms.entry(id).or_default();
            tally.takes(began, &step, &folder);
            tally.open = true;
            ran.fresh = true;
        }
        if let Some((at, _)) = at.filter(|_| self.current == chat) {
            self.scroller.update(cx, |s, cx| s.remeasure_items(at..at + 1, cx));
        }
        if step.did != Did::Look {
            self.ran_measure(false, cx);
        }
    }

    fn ran_begins(&mut self, chat: &str, raw: &Value) {
        let swarm = self.chats.iter().find(|c| c.known.id == chat).and_then(|c| place(&c.known.swarm));
        if let Some((id, _)) = swarm {
            let ran = &mut self.parts.ran;
            let round = ran.notes.now.swarms.get(id).map_or(0, Tally::round);
            ran.began.insert((chat.into(), raw["toolCallId"].as_str().unwrap_or_default().into()), (round, false));
        }
    }

    fn ran_cut_off(&mut self, chat: Option<&str>) {
        let chats = &self.chats;
        self.parts.ran.cut_off(chat, |of| chats.iter().find(|c| c.known.id == of).and_then(|c| place(&c.known.swarm)).map(|(id, _)| id.to_string()));
    }

    /// Writes down what the swarms did until now, for they wait until Luma opens again.
    fn ran_closes(&mut self) {
        self.ran_cut_off(None);
        let ran = &mut self.parts.ran;
        for tally in ran.notes.now.swarms.values_mut().filter(|t| t.open) {
            tally.open = false;
            ran.fresh = true;
        }
        if ran.fresh {
            let _ = ran.save();
        }
    }

    fn ran_keeps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (board, ran) = (&self.board, &mut self.parts.ran);
        // Without its swarm nobody asks for it. One that could not be read is not gone.
        let before = ran.notes.now.swarms.len();
        ran.notes.now.swarms.retain(|id, _| board.find(id).is_some() || undo::listed(&hub::home(), id));
        ran.fresh |= ran.notes.now.swarms.len() < before;
        if ran.fresh && ran.saved.elapsed() > SAVE {
            if let Err(why) = ran.save() {
                self.fail(why, window, cx);
            }
        }
    }

    /// Whether an answer of this chat is one of a swarm's agent.
    fn ran_whose(chat: &Chat) -> Whose {
        if place(&chat.known.swarm).is_some() { Whose::Agent } else { Whose::Answer }
    }

    /// What the messages of an answer come to.
    fn ran_tally(all: &[Message], folder: &str) -> Tally {
        let mut tally = Tally::of(all.iter().flat_map(|m| &m.tools).map(|t| &t.step), folder);
        if all.iter().any(|m| matches!(&m.changes, State::Made(answer) if !answer.back.is_empty())) {
            tally.put_back();
        }
        tally
    }

    /// What is to say of an answer of a chat. `tried` says that the person ran something since, and `claims` whether to look
    /// at what the answer says of itself, which takes a millisecond in a long one.
    fn ran_says(chat: &Chat, at: usize, tried: bool, claims: bool) -> Option<Line> {
        let all = chat.answered(at).filter(|all| all.iter().any(Message::touched))?;
        let (m, whose) = (all.last()?, Self::ran_whose(chat));
        let tally = Self::ran_tally(all, chat.known.place());
        // Its last words are often about what it saved in the Vault. What it says of its work comes before them.
        let from = m.tools.iter().rfind(|t| t.step.did != Did::Look).map_or(0, |t| t.step.said);
        let reply = m.reply.get(from..).filter(|_| claims && m.end == End::Done && m.refused.is_none());
        told::line(&tally, reply, m.made(), whose, tried)
    }

    /// The last answer of a chat that changed something. "Try it" stands there and nowhere else, for older ones are about
    /// files that are different by now.
    fn ran_place(chat: &Chat) -> Option<usize> {
        let code = |m: &Message| {
            let wrote = m.tools.iter().any(|t| matches!(&t.step.did, Did::Wrote(paths) if paths.iter().filter_map(|p| changed::inside(chat.known.place(), p)).any(|p| line::code(&p))));
            wrote || m.made().is_some_and(|files| files.iter().any(|c| line::code(&c.path)))
        };
        // The agents of a swarm work in one folder, so it is tried on the swarm's page.
        let mut from_last = (0..chat.messages.len()).rev().filter(|_| Self::ran_whose(chat) == Whose::Answer);
        from_last.find(|at| Self::ran_says(chat, *at, false, false).is_some() || chat.answered(*at).is_some_and(|all| all.iter().any(code)))
    }

    /// What stands under an answer of a chat, if there is anything to say.
    fn ran_line(&self, chat: &Chat, at: usize, last: bool) -> Option<Line> {
        Self::ran_says(chat, at, last && self.parts.ran.tried(chat.known.place()).is_some_and(Try::counts), true)
    }

    /// The heights of answers are other ones now.
    fn ran_measure(&mut self, whole: bool, cx: &mut Context<Self>) {
        let Some((count, at)) = self.chat().map(|c| (c.messages.len(), Self::ran_place(c))) else { return };
        let range = if whole { 0..count } else { at.map_or(0..0, |at| at..at + 1) };
        if !range.is_empty() {
            self.scroller.update(cx, |s, cx| s.remeasure_items(range, cx));
        }
    }

    /// The same for all that a swarm did.
    fn ran_swarm_line(&self, s: &Squad) -> Option<Line> {
        let tally = self.parts.ran.notes.now.swarms.get(&s.id).filter(|t| t.changed && !s.active())?;
        let reply = (s.phase == Phase::Done).then_some(s.lead.reply.as_str());
        told::line(tally, reply, None, Whose::Swarm, self.parts.ran.tried(s.place()).is_some_and(Try::counts))
    }

    /// Why nothing can be tried in this folder right now.
    fn ran_waits(&self, folder: &str) -> Option<&'static str> {
        if self.comparing() {
            // What a command writes now would count as the answer's own files.
            Some("Luma still looks at what changed. One moment.")
        } else {
            self.at_work(folder).map(|_| "Something still works in this folder. Wait for its end or stop it.")
        }
    }

    fn ran_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It is about what the person sees, which can be a swarm.
        let swarm = self.board.shown.as_deref().filter(|_| self.page == Page::Swarm).and_then(|id| self.board.find(id));
        let chat = self.chat().filter(|_| self.page == Page::Chat || self.beside());
        let shown = match (swarm, chat) {
            (Some(s), _) => Some((self.ran_swarm_line(s).map(|_| s.place().to_string()), "There is no finished work of this swarm to try.")),
            (_, Some(c)) if Self::ran_whose(c) == Whose::Agent => Some((None, "What an agent did is tried on the page of its swarm.")),
            (_, chat) => chat.map(|c| (Self::ran_place(c).map(|_| c.known.place().to_string()), "No answer in this chat changed files.")),
        };
        match shown {
            Some((Some(folder), _)) => self.ran_press(&folder, window, cx),
            Some((None, why)) => self.say(why, window, cx),
            None => self.say("Open the chat or the swarm whose work you want to try.", window, cx),
        }
    }

    /// Runs the command of a folder, or asks for one first.
    fn ran_press(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.ran.command(folder).is_none() {
            return self.ran_ask(folder, window, cx);
        }
        if let Err(why) = self.ran_begin(folder, cx) {
            self.fail(why, window, cx);
        }
    }

    /// Runs the command that was just set for a folder, in place of the one that still runs there.
    fn ran_anew(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (of, ran) = (key(folder), &mut self.parts.ran);
        let old = ran.tries.iter().position(|t| t.runs() && key(&t.folder) == of).map(|at| ran.tries.remove(at));
        if let Some(why) = self.ran_waits(folder) {
            self.parts.ran.tries.extend(old);
            return self.fail(why.into(), window, cx);
        }
        // It ends here, with all that it started.
        drop(old);
        self.ran_press(folder, window, cx);
    }

    /// Runs the command that the person set for a folder. Whatever the last try there left running ends first.
    fn ran_begin(&mut self, folder: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let command = self.parts.ran.command(folder).ok_or("Set a command for this folder on the PC first.")?.to_string();
        let of = key(folder);
        if self.parts.ran.tries.iter().any(|t| t.runs() && key(&t.folder) == of) {
            return Ok(());
        }
        if let Some(why) = self.ran_waits(folder) {
            return Err(why.into());
        }
        match folders::look(folder) {
            folders::Is::There => {}
            other => return Err(other.why(folder)),
        }
        self.parts.ran.tries.retain(|t| key(&t.folder) != of);
        let (child, job, pipe) = run::begin(folder, &command)?;
        let (tail, mut end) = run::follow(child, pipe);
        let ran = &mut self.parts.ran;
        ran.count += 1;
        let number = ran.count;
        ran.tries.push(Try { number, folder: folder.into(), command, began: Instant::now(), at: board::now(), ended: None, stopped: false, stale: false, tail, job: Some(job) });
        cx.spawn(async move |this, cx| {
            loop {
                match select(end, cx.background_executor().timer(TICK)).await {
                    Either::Left((code, _)) => {
                        let _ = this.update(cx, |this, cx| this.ran_over(number, code.ok().flatten(), cx));
                        return;
                    }
                    Either::Right((_, still)) => end = still,
                }
                if this.update(cx, |this, cx| this.ran_moves(number, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        self.ran_moves(number, cx);
        Ok(())
    }

    fn ran_over(&mut self, number: u64, code: Option<i64>, cx: &mut Context<Self>) {
        if let Some(t) = self.parts.ran.tries.iter_mut().find(|t| t.number == number) {
            t.ended = Some((code, t.began.elapsed().as_millis() as u64));
        }
        self.ran_moves(number, cx);
    }

    /// Ends what runs in a folder, with all that it started.
    fn ran_stop(&mut self, folder: &str, cx: &mut Context<Self>) {
        let of = key(folder);
        if let Some(t) = self.parts.ran.tries.iter_mut().find(|t| t.runs() && key(&t.folder) == of) {
            (t.stopped, t.job) = (true, None);
        }
        self.ran_measure(false, cx);
        cx.notify();
    }

    /// Something is new about a try, which may need more or less room under the last answer.
    fn ran_moves(&mut self, number: u64, cx: &mut Context<Self>) {
        let of = self.parts.ran.tries.iter().find(|t| t.number == number).map(|t| key(&t.folder));
        if of.is_none_or(|of| self.chat().is_some_and(|c| key(&c.known.project) == of)) {
            self.ran_measure(false, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::told::{How, Step};
    use super::{Did, Ran, Tally, ended, ends, key};
    use crate::chat::{Chat, End, Message, Tool, ToolState, history};
    use serde_json::{Value, json};

    #[test]
    fn a_folder_goes_by_one_name() {
        assert_eq!(key(r"\\?\D:\Work\"), key("d:/work"));
        assert_ne!(key("d:/work"), key("d:/work/a"));
    }

    #[test]
    fn a_command_goes_along_with_its_folder() {
        let mut ran = Ran::new();
        ran.notes.now.folders = [("d:/a", "cargo test"), ("d:/c", "own")].map(|(a, b)| (a.into(), b.into())).into();
        ran.moved(r"D:\a", r"D:\b");
        assert_eq!((ran.command(r"D:\a"), ran.command(r"D:\b"), ran.fresh), (None, Some("cargo test"), true));
        ran.moved(r"D:\b", r"D:\c");
        assert_eq!((ran.command("d:/b"), ran.command("d:/c")), (None, Some("own")));
    }

    fn said(role: &str, more: Value) -> Value {
        let mut message = json!({ "role": role });
        message.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({ "type": "message", "id": "e", "message": message })
    }

    fn called(id: &str, name: &str, args: Value) -> Value {
        said("assistant", json!({ "content": [{ "type": "toolCall", "id": id, "name": name, "arguments": args }], "stopReason": "toolUse" }))
    }

    fn result(id: &str, name: &str, details: Value) -> Value {
        said("toolResult", json!({ "toolCallId": id, "toolName": name, "content": [{ "type": "text", "text": "ok" }], "details": details, "isError": false }))
    }

    fn words(role: &str, text: &str, more: Value) -> Value {
        let mut out = said(role, json!({ "content": [{ "type": "text", "text": text }], "stopReason": "stop" }));
        out["message"].as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        out
    }

    fn tally(entries: &[Value], at: usize) -> Option<(Tally, usize)> {
        let messages = history(&entries.iter().collect::<Vec<_>>());
        let chat = Chat { messages, ..Default::default() };
        let all = chat.answered(at)?;
        Some((Tally::of(all.iter().flat_map(|m| &m.tools).map(|t| &t.step), "D:/work"), all.len()))
    }

    #[test]
    fn a_chat_that_is_read_again_says_the_same() {
        let wrote = [called("1", "write", json!({ "path": "a.rs" })), result("1", "write", json!({ "resolvedPath": "D:\\work\\a.rs" }))];
        let ran = |state: Value| [called("2", "bash", json!({ "command": "cargo test" })), result("2", "bash", state)];
        let steers = words("user", "and test it", json!({ "steering": true }));
        let mut all = vec![words("user", "fix it", json!({}))];
        all.extend(wrote);
        all.push(steers);
        all.extend(ran(json!({ "access": "execute", "wallTimeMs": 12_000 })));
        all.push(words("assistant", "All tests pass.", json!({})));
        // What was put in while it ran belongs to it, and the line stands under the last of them.
        assert!(tally(&all, 0).is_none());
        let (whole, count) = tally(&all, 1).unwrap();
        assert_eq!((count, whole.ran, whole.changed, whole.after.map(|a| a.command)), (2, 1, true, Some("cargo test".into())));
        // One that went on in the background, until its end is there.
        let mut all = vec![words("user", "fix it", json!({}))];
        all.extend(ran(json!({ "async": { "state": "running" }, "trace": {} })));
        all.push(words("assistant", "It runs.", json!({})));
        let (before, _) = tally(&all, 0).unwrap();
        assert!(before.vague && before.ran == 0);
        all.push(json!({ "type": "custom", "customType": "job_result", "data": { "toolCallId": "2", "toolName": "bash", "result": { "content": [], "details": { "async": { "state": "failed" }, "access": "execute", "exitCode": 1 } } } }));
        let (after, _) = tally(&all, 0).unwrap();
        assert_eq!((after.vague, after.ran, after.failed), (false, 1, 1));
    }

    #[test]
    fn a_step_is_the_same_live_and_read_again() {
        let details = json!({ "access": "execute", "wallTimeMs": 1500, "exitCode": 1 });
        let content = json!([{ "type": "text", "text": "1 test failed\n[exit code 1]" }]);
        let args = json!({ "command": "npm test" });
        let end = |id: &str, details: &Value| json!({ "type": "tool_execution_end", "toolCallId": id, "toolName": "bash", "isError": details["exitCode"] == 1, "result": { "content": content, "details": details } });
        let gone = json!({ "async": { "state": "running" } });
        let later = |state: &str| json!({ "type": "tool_execution_update", "toolCallId": "2", "toolName": "bash", "partialResult": { "content": content, "details": { "async": { "state": state }, "access": "execute", "wallTimeMs": 1500, "exitCode": 1 } } });
        let mut live = vec![Message { tools: ["1", "2"].map(|id| Tool { id: id.into(), title: "bash".into(), says: String::new(), args: Value::Null, state: ToolState::Running, said: String::new(), step: Step::begun("bash", &args, 0) }).into(), ..Default::default() }];
        for raw in [end("1", &details), end("2", &gone), later("running"), later("failed")] {
            if let Some(result) = ended(&raw) {
                ends(&mut live, &raw["toolCallId"], &raw["toolName"], raw["isError"] == true, result);
            }
        }
        let mut one = result("1", "bash", details.clone());
        (one["message"]["content"], one["message"]["isError"]) = (content.clone(), json!(true));
        let job = json!({ "type": "custom", "customType": "job_result", "data": { "toolCallId": "2", "toolName": "bash", "result": later("failed")["partialResult"] } });
        let entries = [words("user", "test it", json!({})), called("1", "bash", args.clone()), one, called("2", "bash", args.clone()), result("2", "bash", gone), job];
        let read = history(&entries.iter().collect::<Vec<_>>());
        let steps = |all: &[Message]| all.iter().flat_map(|m| &m.tools).map(|t| t.step.clone()).collect::<Vec<_>>();
        assert_eq!(steps(&live), steps(&read));
        assert_eq!(steps(&live)[1].did, Did::Ran { how: How::Failed(Some(1)), changes: false, checks: true });
    }

    #[test]
    fn what_an_agent_did_not_finish_can_have_been_anything() {
        let mut ran = Ran::new();
        let tests = Step { did: Did::Ran { how: How::Worked, changes: false, checks: true }, ..Default::default() };
        ran.notes.now.swarms.entry("s".into()).or_default().takes(0, &tests, "D:/work");
        ran.began.extend([(("a".to_string(), "1".to_string()), (0, true)), (("b".into(), "2".into()), (0, false))]);
        let swarm = |_: &str| Some("s".to_string());
        // What went on in the background is no matter of the answer that ended.
        ran.cut_off(Some("a"), swarm);
        assert!(!ran.notes.now.swarms["s"].vague && ran.began.len() == 2);
        ran.cut_off(Some("b"), swarm);
        let swarm_now = &ran.notes.now.swarms["s"];
        assert!(swarm_now.vague && swarm_now.more && ran.fresh && ran.began.len() == 1);
        ran.cut_off(None, swarm);
        assert!(ran.began.is_empty());
    }

    #[test]
    fn a_claim_is_found_before_the_words_about_the_vault() {
        let all = [words("user", "fix it", json!({})), called("1", "write", json!({ "path": "a.rs" })), result("1", "write", json!({ "resolvedPath": "D:\\work\\a.rs" })), words("assistant", "All 14 tests pass.", json!({})), called("2", "mcp__luma_vault_write", json!({})), result("2", "mcp__luma_vault_write", json!({})), words("assistant", "Saved.", json!({}))];
        let m = history(&all.iter().collect::<Vec<_>>()).remove(0);
        let steps: Vec<_> = m.tools.iter().map(|t| (t.step.did.clone(), &m.reply[t.step.said..])).collect();
        assert_eq!(steps, [(Did::Wrote(vec!["D:\\work\\a.rs".into()]), "All 14 tests pass.\n\nSaved."), (Did::Look, "Saved.")]);
    }

    #[test]
    fn an_answer_that_still_runs_has_no_line() {
        let mut chat = Chat { messages: vec![Message { end: End::Done, ..Default::default() }, Message::default()], ..Default::default() };
        assert!(chat.answered(0).is_some_and(|all| all.len() == 1) && chat.answered(1).is_none() && chat.answered(2).is_none());
        chat.messages[1].joins = true;
        assert!(chat.answered(0).is_none());
        chat.messages[1].end = End::Stopped;
        assert!(chat.answered(1).is_some_and(|all| all.len() == 2));
        // The one before it was left out, or is not here.
        chat.messages.remove(0);
        assert!(chat.answered(0).is_some_and(|all| all.len() == 1));
    }
}
