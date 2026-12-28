//! What OMP tells about the helpers and commands of a chat, in the words the window needs.

use crate::features;
use crate::net::short;
use crate::omp::{self, plain, words};
use crate::steps;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// A command shows once it takes this long.
const LONG: Duration = Duration::from_secs(5);
/// This much of what a command wrote is kept, in letters.
const KEPT: usize = 4000;
/// Two clicks within this time are one of a hasty hand.
pub const TWICE: Duration = Duration::from_millis(600);
/// How much of what a helper said and did is kept.
const PARTS: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Works,
    Done,
    Failed,
    Stopped,
}

impl State {
    fn from(status: &str) -> Self {
        match status {
            "completed" => State::Done,
            "failed" => State::Failed,
            "aborted" => State::Stopped,
            _ => State::Works,
        }
    }

    pub fn name(self) -> &'static str {
        ["Works", "Done", "Failed", "Stopped"][self as usize]
    }
}

/// An agent that a chat's model started.
#[derive(Clone, Debug)]
pub struct Helper {
    /// OMP's name for it.
    pub id: String,
    pub task: String,
    pub model: String,
    /// What it does right now.
    pub now: String,
    pub steps: u64,
    pub state: State,
    /// The last thing it wanted to do and may not do in this chat, and whether it did nothing else since.
    denied: String,
    stuck: bool,
    /// It is writing what a tool gets, which can be a whole file.
    pub writes: bool,
    /// The call that started it, and its place among those of that call.
    place: (String, u64),
    began: Instant,
    took: Option<Duration>,
}

impl Helper {
    fn new(id: &str, from: &Value) -> Self {
        let place = (from["parentToolCallId"].as_str().unwrap_or_default().into(), from["index"].as_u64().unwrap_or(0));
        Self { id: id.into(), task: String::new(), model: String::new(), now: "Starting".into(), steps: 0, state: State::Works, denied: String::new(), stuck: false, writes: false, place, began: Instant::now(), took: None }
    }

    pub fn name(&self) -> String {
        spaced(&plain(&self.id))
    }

    pub fn works(&self) -> bool {
        self.state == State::Works
    }

    pub fn took(&self) -> String {
        time(self.took.unwrap_or_else(|| self.began.elapsed()))
    }

    /// "3 steps", once there are any.
    pub fn count(&self) -> String {
        match self.steps {
            0 => String::new(),
            1 => "1 step".into(),
            n => format!("{n} steps"),
        }
    }

    /// It could not do all it wanted to. One that found something else to do says so again at its end.
    pub fn blocked(&self) -> bool {
        match self.state {
            State::Works => self.stuck,
            State::Done => !self.denied.is_empty(),
            State::Failed | State::Stopped => false,
        }
    }

    /// Its state in a few words: the step it is at, or how it ended.
    pub fn line(&self) -> String {
        match self.state {
            _ if self.blocked() => format!("Was not allowed: {}", self.denied),
            State::Works => self.now.clone(),
            state => state.name().into(),
        }
    }

    pub fn end(&mut self, state: State) {
        if self.works() && state != State::Works {
            (self.state, self.took) = (state, Some(self.began.elapsed()));
        }
    }

    /// Takes in how it stands. In a chat that asks before changes, `strict`, it can only look around.
    fn follow(&mut self, p: &Value, strict: bool) {
        let text = |key: &str| p[key].as_str().unwrap_or_default();
        // A model often begins with a heading, which says nothing yet.
        let task = text("assignment");
        self.task = first(task.lines().find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).unwrap_or(task));
        self.model = text("resolvedModelIdentity").to_string();
        self.writes = p["streaming"]["tool"].is_string();
        self.steps = p["toolCount"].as_u64().unwrap_or(self.steps);
        self.began = p["durationMs"].as_u64().and_then(|ms| Instant::now().checked_sub(Duration::from_millis(ms))).unwrap_or(self.began);
        self.now = match (text("currentTool"), p["streaming"]["kind"].as_str()) {
            _ if p["retryState"].is_object() => "Trying again".into(),
            ("", Some("text")) => "Writing".into(),
            ("", _) if self.steps == 0 && text("status") == "pending" => "Starting".into(),
            ("", _) => "Thinking".into(),
            (tool, _) => match steps::words(tool, &p["currentToolIntent"]) {
                says if says.is_empty() => steps::own(&step(tool, text("currentToolArgs")), &Value::Null),
                says => steps::quoted(&says),
            },
        };
        // Several steps can end between two messages. The newest comes first.
        let word = |t: &Value, key: &str| t[key].as_str().unwrap_or_default().to_string();
        let last = p["recentTools"].as_array().into_iter().flatten().position(|t| strict && t["isError"] == true && !looks(&word(t, "tool")));
        if let Some(t) = last.map(|at| &p["recentTools"][at]) {
            self.denied = step(&word(t, "tool"), &word(t, "args"));
        }
        self.stuck = last == Some(0) && text("currentTool").is_empty();
        self.end(State::from(text("status")));
    }
}

/// A command that the model runs.
#[derive(Clone, Debug)]
pub struct Command {
    pub call: String,
    /// All of it.
    pub text: String,
    /// What it wrote so far, the end of it.
    pub said: String,
    /// OMP's name for it, once the model no longer waits for it.
    pub job: Option<String>,
    began: Instant,
}

impl Command {
    pub fn name(&self) -> String {
        first(&self.text)
    }

    pub fn long(&self) -> bool {
        self.began.elapsed() >= LONG
    }

    pub fn took(&self) -> String {
        time(self.began.elapsed())
    }
}

/// What works in one chat besides its model.
#[derive(Default)]
pub struct Team {
    pub helpers: Vec<Helper>,
    pub commands: Vec<Command>,
    /// OMP can stop a single command.
    pub kills: bool,
    /// So many commands were told to end, and OMP did not answer yet.
    pub ends: usize,
    /// OMP was asked to tell about helpers.
    pub heard: bool,
    /// It tells their words too.
    pub close: bool,
    /// So many times in a row OMP was asked whether it is still there, and said nothing.
    pub silent: usize,
}

impl Team {
    /// Takes in a message of the chat's OMP. `runs` says that an answer is on its way.
    pub fn hear(&mut self, raw: &Value, strict: bool, runs: bool) {
        match raw["type"].as_str().unwrap_or_default() {
            "subagent_lifecycle" => {
                let Some(id) = raw["payload"]["id"].as_str() else { return };
                let state = State::from(raw["payload"]["status"].as_str().unwrap_or_default());
                match self.helpers.iter_mut().find(|h| h.id == id) {
                    // One that starts anew was done before.
                    Some(h) if state == State::Works && !h.works() => *h = Helper::new(id, &raw["payload"]),
                    Some(h) => h.end(state),
                    None if state == State::Works && runs => self.add(Helper::new(id, &raw["payload"])),
                    None => {}
                }
            }
            "subagent_progress" => self.follow(&raw["payload"], strict, runs),
            kind @ ("tool_execution_start" | "tool_execution_update" | "tool_execution_end") if raw["toolName"] == "bash" => self.command(kind, raw),
            _ => {}
        }
    }

    /// They start in any order, but show in the one the model gave them.
    fn add(&mut self, new: Helper) {
        let at = self.helpers.iter().position(|h| h.place.0 == new.place.0 && h.place.1 > new.place.1).unwrap_or(self.helpers.len());
        self.helpers.insert(at, new);
    }

    fn follow(&mut self, told: &Value, strict: bool, runs: bool) {
        let progress = &told["progress"];
        let Some(id) = progress["id"].as_str() else { return };
        // Of one that is gone, OMP may still send the last bit.
        if runs && State::from(progress["status"].as_str().unwrap_or_default()) == State::Works && !self.helpers.iter().any(|h| h.id == id) {
            self.add(Helper::new(id, told));
        }
        if let Some(h) = self.helpers.iter_mut().find(|h| h.id == id && h.works()) {
            h.follow(progress, strict);
        }
    }

    /// Takes in the list of all that work now, after this window did not listen for a while.
    pub fn catch_up(&mut self, all: &Value, strict: bool, runs: bool) {
        for one in all.as_array().into_iter().flatten() {
            self.follow(one, strict, runs);
        }
    }

    fn command(&mut self, kind: &str, raw: &Value) {
        let Some(call) = raw["toolCallId"].as_str() else { return };
        // A service goes on by itself, and is in the list of those.
        if kind == "tool_execution_start" && raw["args"]["name"].is_null() {
            self.commands.push(Command { call: call.into(), text: whole(&raw["args"]["command"]), said: String::new(), job: None, began: Instant::now() });
        }
        let result = if kind == "tool_execution_end" { &raw["result"] } else { &raw["partialResult"] };
        let job = &result["details"]["async"];
        let away = job["state"] == "running";
        if (kind == "tool_execution_end" || job.is_object()) && !away {
            return self.commands.retain(|c| c.call != call);
        }
        let Some(c) = self.commands.iter_mut().find(|c| c.call == call) else { return };
        if away {
            c.job = job["jobId"].as_str().filter(|id| safe(id)).map(Into::into);
        }
        // The last message only repeats it, with a remark for the model.
        if kind == "tool_execution_update" {
            c.said = clean(&words(result));
        }
    }

    /// The person is asked about these calls. So they do not run yet, and their time begins later.
    pub fn wait(&mut self, asked: &[&str]) {
        self.commands.iter_mut().filter(|c| asked.contains(&c.call.as_str())).for_each(|c| c.began = Instant::now());
    }

    /// All helpers in a line: how many still work, and what those do.
    pub fn line(&self) -> Option<String> {
        let busy: Vec<_> = self.helpers.iter().filter(|h| h.works()).collect();
        let all = match self.helpers.len() {
            0 => return None,
            1 => "1 helper".into(),
            n => format!("{n} helpers"),
        };
        Some(match busy[..] {
            [] => format!("{all}, all have ended"),
            [one] => format!("{all}, 1 at work: {}: {}", one.name(), one.line()),
            _ => format!("{all}, {} at work: {}", busy.len(), busy.iter().map(|h| h.name()).collect::<Vec<_>>().join(", ")),
        })
    }
}

/// Whether a helper may use this tool where the person is asked before changes. That list is in `guard.mjs`.
pub fn looks(tool: &str) -> bool {
    let list = include_str!("../guard.mjs").split_once("const LOOK = new Set([").and_then(|(_, rest)| rest.split_once("]);")).map_or("", |(list, _)| list);
    list.contains(&format!("\"{tool}\"")) || features::tool(tool).is_some_and(|t| t.looks)
}

fn step(tool: &str, args: &str) -> String {
    omp::title(tool, &json!({ "command": args }))
}

/// The first line of a text that has words.
fn first(text: &str) -> String {
    plain(text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default())
}

/// Pressed again before anybody can have read the lines anew. What was stopped is gone by then,
/// and the next one took its place under the pointer.
pub fn twice(last: &mut Option<Instant>, now: Instant) -> bool {
    last.replace(now).is_some_and(|at| now.duration_since(at) < TWICE)
}

/// A command as it was written, so far as anybody would read it.
fn whole(command: &Value) -> String {
    plain(&short(command.as_str().unwrap_or_default().trim(), KEPT))
}

/// "ReadNotes" as "Read notes".
pub fn spaced(name: &str) -> String {
    let (mut out, mut before) = (String::new(), ' ');
    let letters: Vec<char> = name.chars().collect();
    for (i, &c) in letters.iter().enumerate() {
        let next = letters.get(i + 1).is_some_and(|n| n.is_lowercase());
        // The last capital of "HTTPServer" begins a word, and one alone after small letters does too.
        let begins = c.is_uppercase() && (before.is_lowercase() || before.is_numeric() || before.is_uppercase() && next) || c.is_numeric() && before.is_alphabetic();
        if begins && !out.ends_with(' ') {
            out.push(' ');
        }
        match c {
            '_' | '-' | ' ' => if !out.ends_with(' ') { out.push(' ') },
            _ if begins && next => out.extend(c.to_lowercase()),
            _ => out.push(c),
        }
        before = c;
    }
    let mut out = out.trim().chars();
    out.next().map_or(String::new(), |c| c.to_uppercase().chain(out).collect())
}

/// "12 s", "3 min" or "2 h 5 min".
pub fn time(took: Duration) -> String {
    match took.as_secs() {
        s @ 0..60 => format!("{s} s"),
        s @ 60..3600 => format!("{} min", s / 60),
        s => format!("{} h {} min", s / 3600, s / 60 % 60),
    }
}

/// What a terminal would show of it: without codes for colors, and with a line that was written over only as it is last.
pub fn clean(text: &str) -> String {
    let start = text.char_indices().rev().nth(KEPT * 4).map_or(0, |(at, _)| at);
    let (mut out, mut line, mut over) = (String::new(), String::new(), false);
    let mut letters = text[start..].chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '\x1b' => skip(&mut letters),
            '\r' => over = true,
            '\n' => {
                out.push_str(&line);
                out.push('\n');
                line.clear();
                over = false;
            }
            '\x08' => drop(line.pop()),
            c if c.is_control() && c != '\t' => {}
            c => {
                if std::mem::take(&mut over) {
                    line.clear();
                }
                line.push(c);
            }
        }
    }
    out.push_str(&line);
    let out = out.trim_end();
    let from = out.char_indices().rev().nth(KEPT - 1).map_or(0, |(at, _)| at);
    plain(&out[from..])
}

/// Skips the rest of a terminal's code.
fn skip(letters: &mut std::iter::Peekable<std::str::Chars>) {
    match letters.next() {
        Some('[') => while letters.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
        // A title for the window or a link. It ends with a bell or with another code.
        Some(']') => while letters.next_if(|c| *c != '\x1b').is_some_and(|c| c != '\x07') {},
        _ => {}
    }
}

/// The last lines of it.
pub fn last(text: &str, lines: usize) -> Vec<&str> {
    let all: Vec<_> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    all[all.len().saturating_sub(lines)..].to_vec()
}

/// Whether this can be one of OMP's names. They go into commands, so nothing else may.
pub fn safe(id: &str) -> bool {
    !id.starts_with('-') && (1..=80).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Whether OMP would take this for a command and not for words. Neither spaces nor letters without a shape hide that.
pub fn command(text: &str) -> bool {
    text.chars().find(|c| c.is_alphanumeric() || c.is_ascii_graphic()) == Some('/')
}

/// Whether this OMP can stop a single command, by its list of commands.
pub fn kills(answer: &Value) -> bool {
    let list = answer["data"]["commands"].as_array().into_iter().flatten();
    list.filter(|c| c["name"] == "jobs").flat_map(|c| c["subcommands"].as_array().into_iter().flatten()).any(|c| c["name"] == "kill")
}

/// A program that a chat left running.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub id: String,
    /// The whole command.
    pub text: String,
    /// Which of the folders that were asked for it runs in.
    pub folder: String,
    /// In milliseconds since 1970.
    since: u64,
}

impl Unit {
    pub fn name(&self) -> String {
        first(&self.text)
    }

    pub fn took(&self) -> String {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        time(now.saturating_sub(Duration::from_millis(self.since)))
    }
}

/// Those in these folders that still run, from what `omp ps` lists.
pub fn units(all: &Value, folders: &[String]) -> Vec<Unit> {
    let same = |path: &str| path.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let runs = |u: &&Value| u["kind"] == "proc" && !matches!(u["state"].as_str(), None | Some("exited" | "failed" | "stopped"));
    let unit = |u: &Value| {
        let dir = same(u["cwd"].as_str()?);
        let folder = folders.iter().find(|f| same(f) == dir)?.clone();
        // Before that stands how OMP starts it.
        let own = u["command"].as_str().map(|text| text.split_once(" -- ").map_or(text, |(_, own)| own)).filter(|own| !own.trim().is_empty());
        Some(Unit { id: u["id"].as_str().filter(|id| safe(id))?.into(), text: own.map_or_else(|| whole(&u["label"]), |own| whole(&own.into())), folder, since: u["startedAt"].as_u64().unwrap_or_default() })
    };
    all["reports"].as_array().into_iter().flatten().flat_map(|r| r["units"].as_array().into_iter().flatten()).filter(runs).filter_map(unit).collect()
}

/// What the person is told about commands that ended with their OMP.
pub fn lost(gone: &[String]) -> Option<String> {
    match gone {
        [] => None,
        [one] => Some(format!("This command ended, because its chat was started anew: {one}")),
        all => Some(format!("{} commands ended, because their chat was started anew.", all.len())),
    }
}

/// What closing the window means for what still runs. Another OMP may have started it, and then it goes on.
pub fn loses(still: &[String]) -> Option<String> {
    match still {
        [] => None,
        [one] => Some(format!("A program that a chat started still runs: {}. Closing can stop it.", short(one, 60))),
        all => Some(format!("{} programs that chats started still run. Closing can stop them.", all.len())),
    }
}

/// What a person hears whose words to a helper came too late, with those words, for they are nowhere else.
pub fn too_late(words: &str) -> String {
    format!("A helper ended before it got this from you: {}", short(words.trim(), 600))
}

/// What such a program wrote. The last line is OMP's own, about its state.
pub fn output(said: &str) -> String {
    let said = said.trim_end();
    let own = said.rsplit_once('\n').map_or(("", said), |(rest, last)| (rest, last));
    clean(if own.1.starts_with('[') && own.1.ends_with(']') { own.0 } else { said })
}

/// Whether OMP has `omp ps`. An older one would take it for a question to a model.
pub fn lists(version: &str) -> bool {
    let mut parts = version.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= (19, 8)
}

/// Something a helper said or did.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// The person's words to it.
    Told(String),
    /// What it thought, if its model shows that.
    Thought(String),
    Said(String),
    /// A step, by the call's id, and how it went once it did.
    Step(String, String, Option<bool>),
    /// Why its model stopped.
    Wrong(String),
}

/// Words or a thought of a message, if there are any in this piece of it.
fn uttered(p: &Value) -> Option<Part> {
    let (key, part): (_, fn(String) -> Part) = match p["type"].as_str()? {
        "text" => ("text", Part::Said),
        "thinking" => ("thinking", Part::Thought),
        _ => return None,
    };
    p[key].as_str().map(str::trim).filter(|t| !t.is_empty()).map(|t| part(plain(t)))
}

/// What a message has so far that is still being written.
pub fn so_far(message: &Value) -> Vec<Part> {
    message["content"].as_array().into_iter().flatten().filter_map(uttered).collect()
}

/// Adds what is new to what is known of a helper.
pub fn read(parts: &mut Vec<Part>, messages: &Value) {
    for m in messages.as_array().into_iter().flatten() {
        match m["role"].as_str().unwrap_or_default() {
            "user" if m["attribution"] == "user" => parts.push(Part::Told(plain(words(m).trim()))),
            "assistant" => {
                for p in m["content"].as_array().into_iter().flatten() {
                    match p["type"].as_str().unwrap_or_default() {
                        "text" | "thinking" => parts.extend(uttered(p)),
                        "toolCall" => parts.push(Part::Step(p["id"].as_str().unwrap_or_default().into(), omp::title(p["name"].as_str().unwrap_or("tool"), &p["arguments"]), None)),
                        _ => {}
                    }
                }
                // What stands below its first line names files of OMP's.
                if let Some(why) = m["errorMessage"].as_str().filter(|_| m["stopReason"] == "error") {
                    parts.push(Part::Wrong(first(why)));
                }
            }
            "toolResult" => {
                let step = parts.iter_mut().rev().find_map(|p| match p {
                    Part::Step(id, _, how) if m["toolCallId"] == id.as_str() => Some(how),
                    _ => None,
                });
                step.into_iter().for_each(|how| *how = Some(m["isError"] != true));
            }
            _ => {}
        }
    }
    parts.drain(..parts.len().saturating_sub(PARTS));
}

#[cfg(test)]
mod tests {
    use super::{State, Team, clean, command, kills, last, lists, looks, loses, lost, output, read, spaced, time, twice, units};
    use super::{Command, Part};
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

    // As OMP 19.8.11 sent them, without what is not read.
    fn started(id: &str) -> Value {
        json!({ "type": "subagent_lifecycle", "payload": { "id": id, "agent": "task", "parentToolCallId": "call_1", "detached": true, "agentSource": "bundled", "status": "started", "index": 0 } })
    }
    fn ended(id: &str, status: &str) -> Value {
        json!({ "type": "subagent_lifecycle", "payload": { "id": id, "agent": "task", "status": status, "index": 0 } })
    }
    fn progress(id: &str, more: Value) -> Value {
        let mut p = json!({ "index": 0, "id": id, "agent": "task", "status": "running", "assignment": "\nLook at the notes.\nThen report.", "recentTools": [], "recentOutput": [], "toolCount": 0, "durationMs": 1603, "resolvedModelIdentity": "mock/mock-1", "resolvedModel": "mock/mock-1:high" });
        more.as_object().unwrap().iter().for_each(|(key, value)| p[key] = value.clone());
        json!({ "type": "subagent_progress", "payload": { "index": 0, "agent": "task", "detached": true, "progress": p } })
    }
    fn hear(all: &[Value], strict: bool) -> Team {
        let mut team = Team::default();
        all.iter().for_each(|raw| team.hear(raw, strict, true));
        team
    }

    #[test]
    fn a_helper_reads_as_a_line() {
        let mut team = hear(&[started("ReadNotes")], false);
        assert_eq!((team.helpers[0].name(), team.helpers[0].line()), ("Read notes".into(), "Starting".into()));
        team.hear(&progress("ReadNotes", json!({ "toolCount": 1, "durationMs": 3150, "currentTool": "read", "currentToolArgs": "readme.md", "currentToolArgsKey": "path" })), false, true);
        let h = &team.helpers[0];
        assert_eq!((h.line().as_str(), h.steps, h.task.as_str(), h.model.as_str(), h.took().as_str()), ("Reading readme.md", 1, "Look at the notes.", "mock/mock-1", "3 s"));
        team.hear(&progress("ReadNotes", json!({ "toolCount": 1, "streaming": { "kind": "text" } })), false, true);
        assert_eq!(team.helpers[0].line(), "Writing");
        team.hear(&progress("ReadNotes", json!({ "assignment": "# Target\n\nnotes.md in the folder.\n# Change" })), false, true);
        assert_eq!(team.helpers[0].task, "notes.md in the folder.");
        team.hear(&progress("ReadNotes", json!({ "retryState": { "attempt": 2 } })), false, true);
        assert_eq!(team.helpers[0].line(), "Trying again");
        team.hear(&ended("ReadNotes", "failed"), false, true);
        assert_eq!((team.helpers[0].state, team.helpers[0].line()), (State::Failed, "Failed".into()));
    }

    #[test]
    fn a_helper_says_what_its_step_is_for_but_not_what_was_refused() {
        let at = |more: Value| hear(&[progress("A", more)], true).helpers[0].line();
        assert_eq!(at(json!({ "currentTool": "read", "currentToolArgs": "a.md", "currentToolIntent": "Reading the note about the header." })), "\"Reading the note about the header\"");
        assert_eq!(at(json!({ "currentTool": "edit", "currentToolArgs": "src/a.rs, lib/b.rs" })), "Changing a.rs, b.rs");
        assert_eq!(at(json!({ "currentTool": "grep", "currentToolArgs": "src", "currentToolIntent": "" })), "Searching");
        let refused = json!({ "recentTools": [{ "tool": "write", "args": "notes.md", "isError": true, "intent": "Reading a file" }], "lastIntent": "Reading a file" });
        assert_eq!(at(refused), "Was not allowed: write notes.md");
    }

    #[test]
    fn a_helper_may_end_between_two_messages() {
        let mut team = hear(&[started("A"), ended("A", "completed"), progress("A", json!({ "currentTool": "read" }))], false);
        assert_eq!((team.helpers.len(), team.helpers[0].line()), (1, "Done".into()));
        // The last word about one that nobody knows starts no line, and neither does one after the answer was stopped.
        team.hear(&ended("B", "aborted"), false, true);
        team.hear(&progress("B", json!({ "status": "completed" })), false, true);
        team.hear(&progress("C", json!({})), false, false);
        team.hear(&started("D"), false, false);
        assert_eq!(team.helpers.len(), 1);
        team.hear(&started("A"), false, true);
        assert!(team.helpers[0].works());
    }

    #[test]
    fn what_a_helper_may_not_do_is_said() {
        let refused = |strict| {
            let last = json!({ "toolCount": 1, "recentTools": [{ "tool": "write", "args": "notes.md", "argsKey": "path", "isError": true, "endMs": 1 }] });
            hear(&[progress("A", last)], strict)
        };
        let end = |mut team: Team, status: &str| { team.hear(&ended("A", status), true, true); team.helpers[0].line() };
        assert_eq!((refused(true).helpers[0].line().as_str(), refused(false).helpers[0].line().as_str()), ("Was not allowed: write notes.md", "Thinking"));
        assert_eq!((end(refused(true), "completed").as_str(), end(refused(false), "completed").as_str()), ("Was not allowed: write notes.md", "Done"));
        assert_eq!((end(refused(true), "failed").as_str(), end(refused(true), "aborted").as_str()), ("Failed", "Stopped"));
        // It goes on with something else, which shows. That it could not do all of it is said again at its end.
        let on = |now: Value| {
            let mut team = refused(true);
            team.hear(&progress("A", now), true, true);
            team
        };
        let reads = json!({ "tool": "read", "args": "a.md", "isError": false });
        let after = on(json!({ "toolCount": 2, "recentTools": [reads.clone()] }));
        assert_eq!((after.helpers[0].line().as_str(), after.helpers[0].blocked()), ("Thinking", false));
        assert_eq!(end(after, "completed"), "Was not allowed: write notes.md");
        // Two steps that ended between two messages.
        let both = on(json!({ "toolCount": 3, "recentTools": [reads, { "tool": "bash", "args": "npm test", "isError": true }] }));
        assert_eq!(end(both, "completed"), "Was not allowed: bash npm test");
        // A file that is not there is no such thing.
        let missing = json!({ "recentTools": [{ "tool": "read", "args": "a.md", "isError": true }] });
        assert_eq!(hear(&[progress("A", missing)], true).helpers[0].line(), "Thinking");
        assert!(looks("read") && looks("task") && looks("history_search") && !looks("bash") && !looks("write") && !looks("mcp__x_y"));
    }

    #[test]
    fn all_helpers_read_as_one_line_in_the_order_of_the_model() {
        let nth = |(i, id): (usize, &str)| { let mut one = started(id); one["payload"]["index"] = i.into(); one };
        let all: Vec<_> = ["A", "B", "C"].into_iter().enumerate().map(nth).collect();
        let mut team = hear(&[2, 0, 1].map(|i| all[i].clone()), false);
        assert_eq!((team.line().unwrap().as_str(), Team::default().line()), ("3 helpers, 3 at work: A, B, C", None));
        team.hear(&ended("A", "completed"), false, true);
        team.hear(&ended("B", "failed"), false, true);
        assert_eq!(team.line().unwrap(), "3 helpers, 1 at work: C: Starting");
        team.hear(&ended("C", "completed"), false, true);
        assert_eq!(team.line().unwrap(), "3 helpers, all have ended");
    }

    #[test]
    fn a_command_stays_until_it_ended_also_in_the_background() {
        let start = json!({ "type": "tool_execution_start", "toolCallId": "c1", "toolName": "bash", "args": { "command": "npm test\n" } });
        let update = |text: &str, job: Value| json!({ "type": "tool_execution_update", "toolCallId": "c1", "toolName": "bash", "partialResult": { "content": [{ "type": "text", "text": text }], "details": { "async": job } } });
        let end = |job: Value| json!({ "type": "tool_execution_end", "toolCallId": "c1", "toolName": "bash", "result": { "content": [{ "type": "text", "text": "one\n[backgrounded as sh-1]" }], "details": { "async": job } } });
        let mut team = hear(&[start.clone(), update("one\n", Value::Null)], false);
        assert_eq!((team.commands[0].text.as_str(), team.commands[0].said.as_str(), &team.commands[0].job), ("npm test", "one", &None));
        assert!(!team.commands[0].long());
        team.hear(&end(json!({ "state": "running", "jobId": "sh-1", "type": "bash" })), false, true);
        assert_eq!((team.commands[0].said.as_str(), team.commands[0].job.as_deref()), ("one", Some("sh-1")));
        team.hear(&update("one\ntwo", json!({ "state": "running", "jobId": "sh-1" })), false, false);
        assert_eq!(team.commands[0].said, "one\ntwo");
        team.hear(&update("one\ntwo", json!({ "state": "cancelled", "jobId": "sh-1" })), false, false);
        assert!(team.commands.is_empty());
        assert!(hear(&[start, end(Value::Null)], false).commands.is_empty());
        let service = json!({ "type": "tool_execution_start", "toolCallId": "c2", "toolName": "bash", "args": { "command": "npm run dev", "name": "web" } });
        assert!(hear(&[service], false).commands.is_empty());
        let long = Command { call: "c".into(), text: "x".into(), said: String::new(), job: None, began: Instant::now() - Duration::from_secs(5) };
        assert!(long.long());
        // While the person is asked about it, it does not run.
        let mut team = Team { commands: vec![long.clone(), Command { call: "d".into(), ..long }], ..Team::default() };
        team.wait(&["d"]);
        assert_eq!(team.commands.iter().map(Command::long).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn output_reads_as_on_a_terminal() {
        assert_eq!(clean("\x1b[32mok\x1b[0m 1\r\nloading 10%\rloading 90%\r\ndone\r\n"), "ok 1\nloading 90%\ndone");
        assert_eq!(clean("half 10%\rhalf 20%\r"), "half 20%");
        assert_eq!(clean("\x1b]0;title\x07a\x1b]8;;http://x\x1b\\b\x1b[?25l\x07c"), "abc");
        assert_eq!(clean(&"é".repeat(9000)).chars().count(), 4000);
        assert_eq!(last("1\n2\n\n3\n4", 3), ["2", "3", "4"]);
        assert_eq!(output("\x1b[0mtick\n\x1b[0mtock\n[web: running]\n"), "tick\ntock");
        assert_eq!((output("[web: running]"), output("[1/2] build\nready")), (String::new(), "[1/2] build\nready".into()));
    }

    #[test]
    fn only_what_this_folder_left_running_counts() {
        let folder = ["C:", "Users", "x", "work"].join("\\");
        let unit = |id: &str, kind: &str, dir: &str, state: &str| json!({ "id": id, "kind": kind, "label": "web", "state": state, "startedAt": 1798183710554u64, "command": "C:\\omp.exe __omp_worker_shell_process --source C:\\shell.sh -- npm run dev", "cwd": dir });
        let own = folder.replace('\\', "/").to_uppercase();
        let all = json!({ "daemon": {}, "reports": [
            { "scope": { "kind": "global" }, "units": [{ "id": "agents", "kind": "agents", "state": "running" }] },
            { "scope": { "kind": "project" }, "units": [unit("c3e6-1", "proc", &own, "running"), unit("c3e6-2", "proc", &folder, "exited"), unit("c3e6-3", "session-leases", &folder, "running"), unit("--all", "proc", &folder, "running")] },
            { "scope": { "kind": "project" }, "units": [unit("c3e6-4", "proc", &format!("{folder}2"), "running")] },
        ] });
        let found = |folders: &[String]| units(&all, folders).iter().map(|u| (u.id.clone(), u.text.clone(), u.folder.clone())).collect::<Vec<_>>();
        let here = ("c3e6-1".to_string(), "npm run dev".to_string(), folder.clone());
        assert_eq!(found(&[folder.clone()]), [here.clone()]);
        let other = format!("{folder}2");
        assert_eq!(found(&[other.clone(), folder.clone()]), [here, ("c3e6-4".into(), "npm run dev".into(), other)]);
        assert!(found(&[]).is_empty() && units(&json!("no"), &[folder]).is_empty());
        assert_eq!((loses(&[]), loses(&["npm run dev".into()]).unwrap()), (None, "A program that a chat started still runs: npm run dev. Closing can stop it.".into()));
        assert!(loses(&["a".into(), "b".into()]).unwrap().starts_with("2 programs"));
        assert_eq!((lost(&[]), lost(&["npm test".into()]).unwrap()), (None, "This command ended, because its chat was started anew: npm test".into()));
        assert!(lost(&["a".into(), "b".into()]).unwrap().starts_with("2 commands"));
    }

    #[test]
    fn what_a_helper_said_and_did_is_a_list() {
        let mut parts = vec![];
        read(&mut parts, &json!([
            { "role": "user", "content": [{ "type": "text", "text": "Complete assignment thoroughly:\n\nlook" }], "attribution": "agent" },
            { "role": "assistant", "content": [{ "type": "text", "text": "I look." }, { "type": "toolCall", "id": "t1", "name": "read", "arguments": { "path": "a.md" } }], "stopReason": "toolUse" },
        ]));
        read(&mut parts, &json!([
            { "role": "toolResult", "toolCallId": "t1", "toolName": "read", "content": [], "isError": true },
            { "role": "user", "content": [{ "type": "text", "text": "Look at b too." }], "steering": true, "attribution": "user" },
            { "role": "assistant", "content": [], "stopReason": "error", "errorMessage": "500 broken\nraw-http-request=C:\\x" },
        ]));
        assert_eq!(parts, [Part::Said("I look.".into()), Part::Step("t1".into(), "read a.md".into(), Some(false)), Part::Told("Look at b too.".into()), Part::Wrong("500 broken".into())]);
    }

    #[test]
    fn a_double_click_stops_only_one() {
        let (mut last, at) = (None, Instant::now());
        let pressed = [0, 300, 700, 1400].map(|ms| twice(&mut last, at + Duration::from_millis(ms)));
        assert_eq!(pressed, [false, true, true, false]);
    }

    #[test]
    fn names_times_and_answers() {
        assert_eq!(["ReadNotes", "fix_auth-tests", "HTTPServer2", "ReadNotes-2", "A"].map(spaced), ["Read notes", "Fix auth tests", "HTTP server 2", "Read notes 2", "A"]);
        assert_eq!([12, 75, 7500].map(|s| time(Duration::from_secs(s))), ["12 s", "1 min", "2 h 5 min"]);
        assert!(command("/jobs") && command(" \u{200b}/x") && !command("look at a/b") && !command("é /x"));
        assert!(kills(&json!({ "data": { "commands": [{ "name": "jobs", "subcommands": [{ "name": "full" }, { "name": "kill" }] }] } })) && !kills(&json!({ "data": { "commands": [{ "name": "jobs" }] } })));
        assert!(lists("19.8.11") && lists("20.0.1") && !lists("19.7.9") && !lists("?"));
    }
}
