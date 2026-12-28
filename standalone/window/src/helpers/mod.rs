//! What works in a chat besides its model: the helpers it started, commands that take long, and programs it left running.
//! Each has a line above the message box, can be looked at and stopped alone, and a helper can be told something.
//! What helpers said stays under the answer that they worked for (`crew`), and else none of it is kept.

pub mod crew;
pub mod told;
mod view;

use crate::chat::mild;
use crate::features::{BARE, Event, Feature, Phone, losses};
use crate::hub;
use crate::link::CREATE_NO_WINDOW;
use crate::omp::Mode;
use crate::phone::Back;
use crate::saved::Known;
use crate::{Page, Luma, recipes};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::time::{Duration, Instant};
use told::{Command, Helper, State, Team, Unit};

pub const FEATURE: Feature = Feature {
    id: "helpers",
    beat: Some(Luma::helpers_beat),
    news: Some(|this, event, window, cx| match event {
        Event::Frame { chat, raw } => this.hear_helpers(chat, raw, window, cx),
        Event::Ended { chat, .. } => this.helpers_ended(chat),
        Event::Folder => this.parts.helpers.due = true,
        _ => {}
    }),
    over_box: Some(Luma::helpers_strip),
    under_answer: Some(Luma::crew_view),
    dialog: Some((Luma::helpers_look, Luma::close_look)),
    loses: Some(|this, _| this.helpers_lose()),
    phone: Some(Phone { told: Luma::told_helpers, act: Luma::helpers_act }),
    ..BARE
};

/// How often the list of what was left running is read while something of it shows: less and less, if it stays the same.
const AGAIN: [Duration; 3] = [Duration::from_secs(10), Duration::from_secs(30), Duration::from_secs(60)];
/// How often the output of one of them is read while it is open. Each time a whole OMP starts for it.
const OUTPUT: Duration = Duration::from_secs(5);
/// How long OMP may take for an answer.
const PATIENCE: Duration = Duration::from_secs(8);
const ENDED: &str = "It had just ended.";
const SILENT: &str = "OMP did not answer. Press Enter to try again.";

pub struct Helpers {
    /// By the id of the chat.
    teams: HashMap<String, Team>,
    crew: crew::Crew,
    /// What still runs in the folders of the open chats, and the one of them on screen.
    left: Vec<Unit>,
    folder: String,
    /// That list may have changed.
    due: bool,
    reading: bool,
    read: Option<Instant>,
    /// So many times in a row there was nothing new in it.
    same: usize,
    /// When the lines were last on screen.
    drawn: Cell<Option<Instant>>,
    look: Option<Look>,
    /// When the person last pressed a stop button.
    stopped: Option<Instant>,
    tell: Entity<InputState>,
    /// What the person writes to a helper, by its chat and its id, until that is told.
    drafts: HashMap<(String, String), String>,
    /// Words to a helper that OMP did not answer yet, and when they were sent.
    told: HashMap<(String, String), (String, Instant)>,
    _typing: Subscription,
}

impl Helpers {
    /// Whether something works beside the model of a chat. OMP wakes the model with what comes of it.
    pub fn beside(&self, id: &str) -> bool {
        self.teams.get(id).is_some_and(|t| t.commands.iter().any(|c| c.job.is_some()) || t.helpers.iter().any(told::Helper::works))
    }

    /// Whether something would end with the OMP of a chat.
    pub fn needs(&self, chat: &Known) -> bool {
        self.beside(&chat.id) || self.left.iter().any(|u| u.folder == chat.place())
    }

    /// The names of all that.
    pub fn running(&self, chat: &Known) -> Vec<String> {
        let own = self.teams.get(&chat.id).into_iter().flat_map(|t| t.commands.iter().map(Command::name).chain(t.helpers.iter().filter(|h| h.works()).map(Helper::name)));
        own.chain(self.left.iter().filter(|u| u.folder == chat.place()).map(Unit::name)).collect()
    }

    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let tell = cx.new(|cx| InputState::new(window, cx).placeholder("Tell it something"));
        let _typing = cx.subscribe_in(&tell, window, |this, tell, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } if !this.covered() => this.tell_helper(cx),
            InputEvent::Change => {
                let text = tell.read(cx).value().to_string();
                this.parts.helpers.draft(text);
            }
            _ => {}
        });
        Self { teams: HashMap::new(), crew: crew::Crew::default(), left: vec![], folder: String::new(), due: false, reading: false, read: None, same: 0, drawn: Cell::default(), look: None, stopped: None, tell, drafts: HashMap::new(), told: HashMap::new(), _typing }
    }

    /// Keeps what is written to the helper on screen, for its dialog may be closed before it is told.
    fn draft(&mut self, text: String) {
        let Some(about) = self.look.as_ref().and_then(Look::about) else { return };
        if text.trim().is_empty() {
            self.drafts.remove(&about);
        } else {
            self.drafts.insert(about, text);
        }
    }
}

/// One of them, seen from near. It stays as it was last once it is gone.
struct Look {
    opened: Instant,
    chat: String,
    what: What,
    parts: Vec<told::Part>,
    /// How far its words were read.
    next: u64,
    asked: Option<Instant>,
    /// All was read after it ended.
    whole: bool,
    /// What became of them, and whether that went wrong.
    note: (String, bool),
    scroll: ScrollHandle,
}

#[derive(Clone)]
enum What {
    Helper(Helper),
    /// Whether it still runs comes after it.
    Command(Command, bool),
    Unit(Unit, bool, String),
}

impl Look {
    fn helper(&self) -> Option<&Helper> {
        if let What::Helper(helper) = &self.what { Some(helper) } else { None }
    }

    /// Its chat and its id, if it is a helper.
    fn about(&self) -> Option<(String, String)> {
        Some((self.chat.clone(), self.helper()?.id.clone()))
    }

    fn works(&self) -> bool {
        match &self.what {
            What::Helper(helper) => helper.works(),
            What::Command(_, runs) | What::Unit(_, runs, _) => *runs,
        }
    }

    /// Takes over how things are now.
    fn renew(&mut self, team: Option<&Team>) {
        match &mut self.what {
            What::Helper(h) => match team.and_then(|t| t.helpers.iter().find(|n| n.id == h.id)) {
                Some(new) => *h = new.clone(),
                None => h.end(State::Stopped),
            },
            What::Command(c, runs) => match team.and_then(|t| t.commands.iter().find(|n| n.call == c.call)) {
                Some(new) => *c = new.clone(),
                None => *runs = false,
            },
            What::Unit(..) => {}
        }
    }

    /// The end of it is on screen, or nothing is yet.
    fn low(&self) -> bool {
        -self.scroll.offset().y >= self.scroll.max_offset().y - px(30.)
    }
}

fn first(answer: &Value) -> &str {
    answer["error"].as_str().and_then(|e| e.lines().next()).unwrap_or("OMP did not say why.")
}

/// Runs `omp ps` hidden, where no folder's settings count.
fn ps(args: &[&str]) -> Result<String, String> {
    let mut command = std::process::Command::new(hub::omp().ok_or("OMP is missing.")?);
    command.arg("ps").args(args).current_dir(hub::home()).creation_flags(CREATE_NO_WINDOW);
    let said = hub::finish(command, PATIENCE).map_err(|e| e.to_string())?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    if said.status.success() { Ok(text(&said.stdout)) } else { Err(text(&said.stderr).lines().next().unwrap_or("OMP did not say why.").into()) }
}

impl Luma {
    /// The chat that is on screen.
    fn faced(&self) -> Option<&crate::chat::Chat> {
        self.chat().filter(|_| self.page == Page::Chat || self.beside())
    }

    fn strict(&self, chat: &str) -> bool {
        self.chats.iter().find(|c| c.known.id == chat).is_none_or(|c| c.known.may() != Mode::Full)
    }

    fn helpers_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let helpers = &mut self.parts.helpers;
        helpers.teams.retain(|id, _| self.chats.iter().any(|c| c.known.id == *id));
        // A helper works only while its chat answers. After that nothing can be told to it any more.
        let (teams, answers) = (&helpers.teams, |id: &str| self.chats.iter().any(|c| c.known.id == id && c.running()));
        let ended = |(chat, id): &(String, String)| !answers(chat) || teams.get(chat).is_some_and(|t| t.helpers.iter().any(|h| h.id == *id && !h.works()));
        let late: Vec<_> = helpers.drafts.extract_if(|about, _| ended(about)).map(|(_, text)| told::too_late(&text)).collect();
        helpers.told.retain(|about, _| !ended(about));
        if let Some(look) = &mut helpers.look && look.about().and_then(|about| helpers.told.get(&about)).is_some_and(|told| told.1.elapsed() >= PATIENCE) {
            look.note = (SILENT.into(), true);
        }
        for chat in &self.chats {
            if let Some(team) = helpers.teams.get_mut(&chat.known.id) {
                team.wait(&chat.asks().iter().map(|ask| ask.call.as_str()).collect::<Vec<_>>());
            }
        }
        // A chat can go while something of it is looked at.
        if let Some(gone) = helpers.look.as_ref().map(|l| l.chat.clone()).filter(|id| !helpers.teams.contains_key(id)) {
            self.renew_look(&gone);
        }
        for text in late {
            self.fail(text, window, cx);
        }
        self.hear_members();
        self.hear_closely();
        self.miss_commands(window, cx);
        self.list_left(cx);
        self.read_look(cx);
        self.crew_goes();
        self.read_crew(cx);
        self.agent_beat(cx);
        // Their times go on, also while nothing is said.
        if self.faced().is_some_and(|c| self.parts.helpers.left.iter().any(|u| u.folder == c.known.place()) || self.parts.helpers.teams.get(&c.known.id).is_some_and(|t| !t.commands.is_empty() || !t.helpers.is_empty())) {
            cx.notify();
        }
    }

    /// The agents of a swarm are many, so of their helpers only those of the one on screen are heard.
    fn hear_members(&mut self) {
        let here = self.faced().filter(|c| !c.known.swarm.is_empty() && c.running()).map(|c| c.known.id.clone());
        let away: Vec<_> = self.chats.iter().filter(|c| !c.known.swarm.is_empty() && Some(&c.known.id) != here.as_ref()).map(|c| c.known.id.clone()).collect();
        for id in away {
            if let Some(team) = self.parts.helpers.teams.get_mut(&id).filter(|t| t.heard) {
                (team.heard, team.close) = (false, false);
                team.helpers.clear();
                self.to_omp(&id, &json!({ "id": "helpers:hear", "type": "set_subagent_subscription", "level": "off" }));
            }
        }
        let Some(id) = here else { return };
        // It is there once its OMP said something.
        if self.parts.helpers.teams.get_mut(&id).is_some_and(|t| !std::mem::replace(&mut t.heard, true)) {
            self.to_omp(&id, &json!({ "id": "helpers:hear", "type": "set_subagent_subscription", "level": "progress" }));
            self.to_omp(&id, &json!({ "id": "helpers:all", "type": "get_subagents" }));
        }
    }

    /// OMP tells every word and thought of the helpers that are on screen, and only how the others stand. While one of them
    /// writes a file, that would be all of the file again with each word, so it waits until that is over.
    pub fn hear_closely(&mut self) {
        let mut near: Vec<_> = self.faced().map(|c| c.known.id.clone()).into_iter().collect();
        near.extend(self.agent_near());
        let mut say = vec![];
        for (id, team) in self.parts.helpers.teams.iter_mut().filter(|(_, t)| t.heard) {
            let close = near.contains(id) && team.helpers.iter().any(Helper::works) && !team.helpers.iter().any(|h| h.works() && h.writes);
            if std::mem::replace(&mut team.close, close) != close {
                say.push((id.clone(), if close { "events" } else { "progress" }));
            }
        }
        for (id, level) in say {
            if level == "progress" {
                // The rest of what they are saying now comes from their files.
                self.crew_deaf(&id);
            }
            self.to_omp(&id, &json!({ "id": "helpers:hear", "type": "set_subagent_subscription", "level": level }));
        }
    }

    /// A command can go on after its answer, but not without its OMP, whose end is told to nobody then.
    fn miss_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let quiet: Vec<_> = self.chats.iter().filter(|c| !c.running()).map(|c| c.known.id.clone()).collect();
        for id in quiet {
            let Some(team) = self.parts.helpers.teams.get_mut(&id).filter(|t| !t.commands.is_empty()) else { continue };
            team.silent += 1;
            if team.silent > 3 {
                self.lose_commands(&id, window, cx);
            } else {
                self.to_omp(&id, &json!({ "id": "helpers:here", "type": "get_state" }));
            }
        }
    }

    /// Commands end with the OMP they run in, such as when the person picks another mode for the chat.
    pub fn lose_commands(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let gone = self.parts.helpers.teams.get_mut(id).map(|t| std::mem::take(&mut t.commands)).unwrap_or_default();
        if let Some(text) = told::lost(&gone.iter().map(Command::name).collect::<Vec<_>>()) {
            self.say(text, window, cx);
        }
        self.renew_look(id);
    }

    fn hear_helpers(&mut self, id: &str, raw: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let (strict, runs) = (self.strict(id), self.chats.iter().any(|c| c.known.id == id && c.running()));
        match raw["type"].as_str().unwrap_or_default() {
            // This OMP just started, so nothing of the one before it is left.
            "ready" => {
                self.lose_commands(id, window, cx);
                let own = self.chats.iter().any(|c| c.known.id == id && c.known.own());
                self.parts.helpers.teams.insert(id.into(), Team { heard: own, ..Team::default() });
                if own {
                    self.to_omp(id, &json!({ "id": "helpers:hear", "type": "set_subagent_subscription", "level": "progress" }));
                }
            }
            "response" => {
                if let Some(what) = raw["id"].as_str().and_then(|id| id.strip_prefix("helpers:")) {
                    self.helpers_answer(id, what, raw, strict, runs, window, cx);
                }
            }
            "command_output" if self.parts.helpers.teams.get(id).is_some_and(|t| t.ends > 0) => self.take_out(id, raw["text"].as_str().unwrap_or_default()),
            "subagent_event" => {
                let (told, writes) = (&raw["payload"], raw["payload"]["event"]["assistantMessageEvent"]["type"] == "toolcall_start");
                let helper = self.parts.helpers.teams.get_mut(id).and_then(|t| t.helpers.iter_mut().find(|h| told["id"] == h.id.as_str()));
                if let Some(h) = helper.filter(|_| writes) {
                    h.writes = true;
                    self.hear_closely();
                }
                self.crew_hears(id, told, cx);
            }
            "subagent_lifecycle" | "subagent_progress" | "tool_execution_start" | "tool_execution_update" | "tool_execution_end" => {
                let Some(team) = self.parts.helpers.teams.get_mut(id) else { return };
                team.hear(raw, strict, runs);
                let asks = !team.kills && team.commands.iter().any(|c| c.job.is_some()) && raw["type"] == "tool_execution_end";
                let details = &raw["result"]["details"];
                self.parts.helpers.due |= details["service"].is_object();
                if asks {
                    self.to_omp(id, &json!({ "id": "helpers:can", "type": "get_available_commands" }));
                }
                self.renew_look(id);
                self.crew_grows(id, cx);
                if raw["type"] != "tool_execution_update" {
                    self.hear_closely();
                }
            }
            _ => {}
        }
    }

    fn helpers_answer(&mut self, id: &str, what: &str, raw: &Value, strict: bool, runs: bool, window: &mut Window, cx: &mut Context<Self>) {
        let well = raw["success"] == true;
        let helpers = &mut self.parts.helpers;
        match what.split_once(':').unwrap_or((what, "")) {
            ("can", _) => helpers.teams.get_mut(id).into_iter().for_each(|t| t.kills = told::kills(raw)),
            ("all", _) => helpers.teams.get_mut(id).into_iter().for_each(|t| t.catch_up(&raw["data"]["subagents"], strict, runs)),
            ("here", _) => helpers.teams.get_mut(id).into_iter().for_each(|t| t.silent = 0),
            ("end", _) => helpers.teams.get_mut(id).into_iter().for_each(|t| t.ends = t.ends.saturating_sub(1)),
            ("stop", who) => {
                // Whoever pressed Stop twice knows why it ended.
                let name = helpers.teams.get(id).and_then(|t| t.helpers.iter().find(|h| h.id == who && h.state != State::Stopped)).map(Helper::name);
                if let Some(name) = name.filter(|_| raw["data"]["cancelled"] != true) {
                    self.say(format!("{name} had just ended."), window, cx);
                }
            }
            ("tell", who) => {
                let why = if first(raw).contains("not running") { ENDED } else { first(raw) };
                let about = (id.to_string(), who.to_string());
                let told = helpers.told.remove(&about);
                // What was written meanwhile stays.
                let same = well && told.is_some_and(|told| helpers.drafts.get(&about).is_some_and(|text| text.trim() == told.0));
                if same {
                    helpers.drafts.remove(&about);
                }
                let Some(look) = helpers.look.as_mut().filter(|l| l.chat == id && l.helper().is_some_and(|h| h.id == who)) else {
                    // Of one that ended the person hears with their words.
                    if !well && why != ENDED {
                        self.fail(format!("A helper did not get your words. {why}"), window, cx);
                    }
                    return;
                };
                look.note = if well { ("It reads this before its next step.".into(), false) } else { (why.into(), true) };
                let tell = helpers.tell.clone();
                if same {
                    tell.update(cx, |input, cx| input.set_value("", window, cx));
                }
            }
            ("read", who) => {
                let Some(look) = helpers.look.as_mut().filter(|l| l.chat == id && l.helper().is_some_and(|h| h.id == who)) else { return };
                let (low, data) = (look.low(), &raw["data"]);
                look.asked = None;
                if data["reset"] == true {
                    look.parts.clear();
                }
                let before = look.parts.len();
                told::read(&mut look.parts, &data["messages"]);
                look.next = data["nextByte"].as_u64().unwrap_or(look.next);
                if look.parts[before.min(look.parts.len())..].iter().any(|p| matches!(p, told::Part::Told(_))) {
                    look.note.0.clear();
                }
                if low {
                    look.scroll.scroll_to_bottom();
                }
            }
            _ => {}
        }
    }

    /// Nothing helps with an answer that ended. A command may go on after it.
    fn helpers_ended(&mut self, id: &str) {
        self.parts.helpers.due |= id == self.current;
        if let Some(team) = self.parts.helpers.teams.get_mut(id) {
            team.helpers.clear();
        }
        self.renew_look(id);
    }

    fn renew_look(&mut self, id: &str) {
        let helpers = &mut self.parts.helpers;
        if let Some(look) = helpers.look.as_mut().filter(|l| l.chat == id) {
            let low = look.low();
            look.renew(helpers.teams.get(id));
            if low {
                look.scroll.scroll_to_bottom();
            }
        }
    }

    /// What closing the window would end, besides the answers that still come.
    fn helpers_lose(&self) -> Option<String> {
        let helpers = &self.parts.helpers;
        let writes = (!helpers.drafts.is_empty()).then(|| "What you wrote to a helper is not sent. Closing throws it away.".into());
        let still = self.chats.iter().filter(|c| !c.running()).filter_map(|c| helpers.teams.get(&c.known.id)).flat_map(|t| &t.commands).map(Command::name);
        losses([writes, told::loses(&still.chain(helpers.left.iter().map(Unit::name)).collect::<Vec<_>>())])
    }

    fn stop_helper(&mut self, chat: &str, id: &str) {
        self.to_omp(chat, &json!({ "id": format!("helpers:stop:{id}"), "type": "cancel_subagent", "subagentId": id }));
    }

    /// Ends one command. OMP has no message for that, only the words that a person would type.
    fn stop_command(&mut self, chat: &str, call: &str) -> Result<(), String> {
        let team = self.parts.helpers.teams.get_mut(chat).ok_or(ENDED)?;
        let job = team.commands.iter().find(|c| c.call == call).ok_or(ENDED)?.job.clone().filter(|_| team.kills).ok_or("This one ends only with the answer.")?;
        team.ends += 1;
        self.to_omp(chat, &json!({ "id": "helpers:end", "type": "prompt", "message": format!("/jobs kill {job}") }));
        Ok(())
    }

    /// OMP says that it ended a command. The chat takes such words for the model's.
    fn take_out(&mut self, id: &str, said: &str) {
        if let Some(m) = self.chat_mut(id).and_then(|c| c.messages.last_mut())
            && let Some(rest) = m.reply.strip_suffix(&format!("{said}\n\n"))
        {
            m.reply.truncate(rest.len());
        }
    }

    /// Reads what was left running in the folders of the open chats.
    fn list_left(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.faced().map(|c| c.known.place().to_string()) else { return };
        if !self.state.snapshot.omp.version.as_deref().is_some_and(told::lists) {
            return;
        }
        let helpers = &mut self.parts.helpers;
        // Closing the window tells about those in other folders too, which nobody sees meanwhile.
        let often = if helpers.left.iter().any(|u| u.folder == folder) { AGAIN[helpers.same.saturating_sub(1).min(2)] } else { AGAIN[2] };
        if helpers.folder != folder {
            (helpers.folder, helpers.due) = (folder, true);
        }
        let seen = helpers.drawn.get().is_some_and(|at| at.elapsed() < PATIENCE);
        let again = seen && !helpers.left.is_empty() && helpers.read.is_none_or(|at| at.elapsed() >= often);
        if helpers.reading || !(helpers.due || again) {
            return;
        }
        if helpers.due {
            helpers.same = 0;
        }
        (helpers.reading, helpers.due) = (true, false);
        let all = cx.background_executor().spawn(async { ps(&["--all", "--json"]) });
        cx.spawn(async move |this, cx| {
            let all = all.await.ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
            let _ = this.update(cx, |this, cx| {
                let folders: Vec<_> = this.chats.iter().map(|c| c.known.place().to_string()).collect();
                let helpers = &mut this.parts.helpers;
                (helpers.reading, helpers.read) = (false, Some(Instant::now()));
                // If OMP had no time to answer, what is known still counts.
                if let Some(all) = all {
                    let left = told::units(&all, &folders);
                    let ids = |all: &[Unit]| all.iter().map(|u| u.id.clone()).collect::<Vec<_>>();
                    helpers.same = if ids(&left) == ids(&helpers.left) { helpers.same + 1 } else { 0 };
                    helpers.left = left;
                    if let Some(What::Unit(unit, runs, _)) = helpers.look.as_mut().map(|l| &mut l.what) {
                        *runs = helpers.left.iter().any(|u| u.id == unit.id);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn stop_left(&mut self, unit: Unit, cx: &mut Context<Self>) {
        let (text, id) = (format!("{}\nRunning for {}.", unit.name(), unit.took()), unit.id);
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let id = id.clone();
            this.parts.helpers.look = None;
            let done = cx.background_executor().spawn(async move { ps(&["stop", &id, "--json"]) });
            cx.spawn_in(window, async move |this, cx| {
                let done = done.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.parts.helpers.due = true;
                    if let Err(why) = done {
                        this.fail(format!("It could not be stopped: {why}"), window, cx);
                    }
                    this.list_left(cx);
                });
            })
            .detach();
        };
        self.confirm("Stop this program?", text, "Stop", act, cx);
    }

    fn open_look(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) {
        let tells = matches!(what, What::Helper(_));
        let look = Look { opened: Instant::now(), chat: self.current.clone(), what, parts: vec![], next: 0, asked: None, whole: false, note: (String::new(), false), scroll: ScrollHandle::new() };
        look.scroll.scroll_to_bottom();
        let draft = look.about().and_then(|about| self.parts.helpers.drafts.get(&about).cloned()).unwrap_or_default();
        self.parts.helpers.look = Some(look);
        self.parts.helpers.tell.update(cx, |input, cx| {
            input.set_value(draft, window, cx);
            if tells {
                input.focus(window, cx);
            }
        });
        self.read_look(cx);
        cx.notify();
    }

    /// A click beside a dialog closes it, and there lands the second one of whoever clicks a line twice.
    fn close_look(&mut self) {
        self.parts.helpers.look.take_if(|l| l.opened.elapsed() >= told::TWICE);
    }

    /// Asks for what is new about the one that is open.
    fn read_look(&mut self, cx: &mut Context<Self>) {
        let Some(look) = self.parts.helpers.look.as_mut() else { return };
        if look.whole || look.asked.is_some_and(|at| at.elapsed() < PATIENCE) {
            return;
        }
        look.asked = Some(Instant::now());
        look.whole = !look.works();
        match &look.what {
            What::Helper(h) => {
                let (chat, ask) = (look.chat.clone(), json!({ "id": format!("helpers:read:{}", h.id), "type": "get_subagent_messages", "subagentId": h.id, "fromByte": look.next }));
                self.to_omp(&chat, &ask);
            }
            What::Unit(unit, ..) => {
                let id = unit.id.clone();
                let said = cx.background_executor().spawn({ let id = id.clone(); async move { ps(&["logs", &id, "--json", "-n", "50"]) } });
                cx.spawn(async move |this, cx| {
                    let said = said.await;
                    let _ = this.update(cx, |this, cx| {
                        let Some(look) = this.parts.helpers.look.as_mut() else { return };
                        let low = look.low();
                        if let What::Unit(unit, _, output) = &mut look.what && unit.id == id {
                            look.asked = Instant::now().checked_sub(PATIENCE - OUTPUT);
                            *output = said.map_or_else(|why| format!("Its output cannot be read: {why}"), |text| told::output(&text));
                            if low {
                                look.scroll.scroll_to_bottom();
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            What::Command(..) => look.whole = true,
        }
    }

    fn tell_helper(&mut self, cx: &mut Context<Self>) {
        let text = self.parts.helpers.tell.read(cx).value().trim().to_string();
        let helpers = &mut self.parts.helpers;
        let Some(look) = &mut helpers.look else { return };
        let Some(id) = look.helper().filter(|h| h.works() && !text.is_empty()).map(|h| h.id.clone()) else { return };
        cx.notify();
        if look.about().and_then(|about| helpers.told.get(&about)).is_some_and(|told| told.1.elapsed() < PATIENCE) {
            look.note = ("OMP has not answered yet.".into(), false);
            return;
        }
        if told::command(&text) {
            look.note = ("OMP takes what starts with / for a command. Start with a word.".into(), true);
            return;
        }
        look.note = (String::new(), false);
        let chat = look.chat.clone();
        self.give_helper(&chat, &id, text);
    }

    /// As with a message to the chat itself: OMP would open what stands behind an @.
    fn give_helper(&mut self, chat: &str, id: &str, text: String) {
        let Some(folder) = self.chats.iter().find(|c| c.known.id == chat).map(|c| c.known.place().to_string()) else { return };
        self.parts.helpers.told.insert((chat.into(), id.into()), (text.clone(), Instant::now()));
        let text = recipes::safe("", &text, "", &text, Path::new(&folder));
        self.to_omp(chat, &json!({ "id": format!("helpers:tell:{id}"), "type": "steer_subagent", "subagentId": id, "message": text }));
    }

    /// Tells a helper something from its own chat. If it ends before it reads that, the person hears so with their words.
    pub fn tell_crew(&mut self, chat: &str, id: &str, text: String) -> Result<(), String> {
        let about = (chat.to_string(), id.to_string());
        if self.parts.helpers.told.get(&about).is_some_and(|told| told.1.elapsed() < PATIENCE) {
            return Err("OMP has not answered to your last words yet. Try again in a moment.".into());
        }
        if told::command(&text) {
            return Err("OMP takes what starts with / for a command. Start with a word.".into());
        }
        self.parts.helpers.drafts.insert(about, text.clone());
        self.give_helper(chat, id, text);
        Ok(())
    }

    /// Stops one of them from its own chat.
    pub fn stop_crew(&mut self, chat: &str, id: &str) {
        if !told::twice(&mut self.parts.helpers.stopped, Instant::now()) {
            self.stop_helper(chat, id);
        }
    }

    /// What works in a chat, for a phone.
    fn told_helpers(&self, chat: &str) -> Value {
        let Some(team) = self.parts.helpers.teams.get(chat) else { return json!({ "all": [] }) };
        let helper = |h: &Helper| json!({ "id": h.id, "kind": "helper", "name": mild(&h.name()), "now": format!("{}{}", mild(&h.line()), self.state.snapshot.mark(&h.model)), "color": format!("#{:06x}", view::color(h)), "works": h.works(), "stops": h.works(), "tone": if h.blocked() { "small wait" } else if h.state == State::Failed { "bad" } else { "" } });
        let command = |c: &Command| json!({ "id": c.call, "kind": "command", "name": mild(&c.name()), "now": told::last(&c.said, 1).first().map(|l| mild(l)), "color": "", "works": true, "stops": team.kills && c.job.is_some() });
        json!({ "all": team.helpers.iter().map(helper).chain(team.commands.iter().filter(|c| c.long()).map(command)).collect::<Vec<_>>() })
    }

    fn helpers_act(&mut self, what: &str, with: &Value, back: Back, _: &mut Window, _: &mut Context<Self>) {
        let (chat, id) = (with["chat"].as_str().unwrap_or_default(), with["id"].as_str().unwrap_or_default());
        if what == "said" {
            return back.give(Ok(self.crew_said(chat, id)));
        }
        if what != "stop" {
            return back.no(crate::phone::UNKNOWN);
        }
        if told::twice(&mut self.parts.helpers.stopped, Instant::now()) {
            return back.done(Ok(()));
        }
        let helper = self.parts.helpers.teams.get(chat).is_some_and(|t| t.helpers.iter().any(|h| h.id == id && h.works()));
        if helper {
            self.stop_helper(chat, id);
        }
        back.done(if helper { Ok(()) } else { self.stop_command(chat, id) });
    }
}
