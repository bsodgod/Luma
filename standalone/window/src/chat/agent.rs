//! The chat of an agent that a chat or a route started, as it looks from inside: what it was told, what it thinks, says and
//! does. While it works, a message goes to it. Once it has ended, the first message makes a chat of its own of it.

use super::pictures::Words;
use super::{Chat, End, GONE, Message, Tool, ToolState, past, start};
use crate::helpers::told::{Part, spaced};
use crate::look::*;
use crate::omp;
use crate::swarm::Run;
use crate::{Page, Luma};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What OMP puts before the task of an agent.
const BEFORE: &str = "Complete assignment thoroughly:";
const NO_TELL: &str = "This agent was started outside this window, so it cannot be told anything while it works.";
const NO_FILE: &str = "OMP kept no conversation of this agent, so it cannot go on. Start it again to give it another task.";

/// Where the words of an agent come from.
#[derive(Default)]
pub struct Agent {
    /// The run that it is on the Swarm page.
    pub run: String,
    /// OMP's file of what was said. Agents of routes have none.
    file: Option<PathBuf>,
    /// The chat that started it, and its name there.
    parent: Option<(String, String)>,
    pub works: bool,
    /// How much of the file was read.
    size: u64,
    reading: bool,
    /// The file has more since then.
    more: bool,
    /// What the person told it, until that is in the file.
    pub told: Vec<Words>,
    /// How long the last answer and its thoughts are without what is being written.
    whole: (usize, usize),
}

/// The chat that a file of an agent belongs to, and its name there: `…/<time>_<chat>/<name>.jsonl`.
pub fn whose(file: &Path) -> Option<(String, String)> {
    let chat = file.parent()?.file_name()?.to_str()?.rsplit_once('_')?.1;
    Some((chat.into(), file.file_stem()?.to_str()?.into()))
}

/// What was said in a file of an agent. A line that is not whole yet is left out.
fn read(text: &str, works: bool) -> Vec<Message> {
    let entries: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let mut all = past(&entries.iter().collect::<Vec<_>>(), works);
    if let Some(m) = all.first_mut() {
        m.prompt = m.prompt.trim_start().strip_prefix(BEFORE).map_or(m.prompt.clone(), |task| task.trim().to_string().into());
    }
    all
}

/// Adds what a model thought before the words of a message.
pub(super) fn add_thoughts(to: &mut String, message: &Value) {
    add(to, crate::helpers::told::so_far(message).iter().filter_map(|p| if let Part::Thought(t) = p { Some(t.as_str()) } else { None }));
}

fn add<'a>(to: &mut String, all: impl Iterator<Item = &'a str>) {
    for text in all {
        super::split(to);
        to.push_str(text);
    }
}

/// What the record of an agent has, if there is no file.
fn recorded(run: &Run) -> Vec<Message> {
    let prompt = if run.prompt.is_empty() { &run.prompt_preview } else { &run.prompt };
    let tool = |s: &crate::swarm::Step| {
        let title = omp::plain(&if s.summary.starts_with(&s.what) { s.summary.clone() } else { format!("{} {}", s.what, s.summary) });
        Tool { id: String::new(), title, says: String::new(), args: Value::Null, state: ToolState::Done, said: String::new(), step: Default::default() }
    };
    let end = match run.status.as_str() {
        "running" | "waiting" => End::Running,
        "ok" => End::Done,
        "stopped" => End::Stopped,
        _ => End::Failed,
    };
    let error = (end == End::Failed).then(|| run.current_action.clone().into());
    vec![Message { prompt: prompt.trim().to_string().into(), foreign: true, model: run.model.clone().into(), reply: run.output.clone(), tools: run.steps.iter().map(tool).collect(), tokens: (run.tokens.input, run.tokens.cache, run.tokens.out), end, error, ..Default::default() }]
}

impl Chat {
    /// Puts in what it is saying right now, after what is in the file.
    fn lay(&mut self, live: &[Part]) {
        let Some((agent, m)) = self.agent.as_ref().zip(self.messages.last_mut()) else { return };
        m.reply.truncate(agent.whole.0);
        m.thoughts.truncate(agent.whole.1);
        // The file can have it already.
        let has = |part: &Part| match part {
            Part::Said(text) => m.reply.ends_with(text.as_str()),
            Part::Thought(text) => m.thoughts.ends_with(text.as_str()),
            _ => true,
        };
        let live = if live.iter().any(|p| matches!(p, Part::Said(_))) && live.iter().all(has) { &[] } else { live };
        for part in live {
            match part {
                Part::Said(text) => add(&mut m.reply, std::iter::once(text.as_str())),
                Part::Thought(text) => add(&mut m.thoughts, std::iter::once(text.as_str())),
                _ => {}
            }
        }
        if agent.works {
            m.end = End::Running;
        }
    }

    /// Takes in all that was said so far.
    fn takes_past(&mut self, mut all: Vec<Message>) {
        let Some(agent) = &mut self.agent else { return };
        // Unfolded steps and thoughts stay so.
        for (new, old) in all.iter_mut().zip(&self.messages) {
            (new.open, new.thinks) = (old.open, old.thinks);
        }
        agent.told.retain(|w| agent.works && !all.iter().any(|m| m.prompt.trim() == w.text));
        agent.whole = all.last().map_or((0, 0), |m| (m.reply.len(), m.thoughts.len()));
        self.messages = all;
        (self.loading, self.unread) = (false, false);
    }
}

impl Luma {
    /// The agents of this window's chats end with OMP. Those of a chat that has none now were cut off, such as when the PC
    /// was turned off, though their files do not say so.
    pub fn agents_cut_off(&mut self) {
        let ends = |run: &Run| {
            let (chat, _) = whose(Path::new(&run.file))?;
            let ours = self.saved.chats.iter().any(|k| k.id == chat) && !self.chats.iter().any(|c| c.known.id == chat && c.link.is_some());
            ours.then(|| run.id.clone())
        };
        let all = &self.state.snapshot.runs_summary;
        let over: Vec<_> = all.runs.iter().filter(|r| r.inside_omp() && r.running()).filter_map(ends).collect();
        let all = &mut self.state.snapshot.runs_summary;
        for run in all.runs.iter_mut().filter(|r| over.contains(&r.id)) {
            (run.status, run.current_action) = ("stopped".into(), "It was cut off, for Luma or the PC stopped.".into());
            all.active_count = all.active_count.saturating_sub(1);
        }
        for swarm in all.swarms.iter_mut().filter(|s| s.id.starts_with("omp-") && s.status == "running") {
            if !all.runs.iter().any(|r| r.swarm_id == swarm.id && r.running()) {
                swarm.status = "partial".into();
            }
        }
    }

    /// Opens the chat of an agent beside the page with the swarm.
    pub fn agent_open(&mut self, run: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.run_of(run).cloned() else { return };
        // It went on as a chat, or its chat is open already.
        let mine = self.saved.chats.iter().find(|k| k.agent == run.id).cloned();
        if let Some(known) = mine {
            return self.side_open(known, window, cx);
        }
        let open = self.chats.iter().find(|c| c.agent.as_ref().is_some_and(|a| a.run == run.id)).map(|c| c.known.clone());
        let known = open.unwrap_or_else(|| {
            let file = Some(PathBuf::from(&run.file)).filter(|f| f.is_file());
            let parent = file.as_deref().and_then(whose);
            let mode = parent.as_ref().and_then(|p| self.chats.iter().find(|c| c.known.id == p.0)).map(|c| c.known.mode).unwrap_or_default();
            let mut chat = Chat::new(self.saved.project.as_deref().unwrap_or_default(), Default::default());
            let known = &mut chat.known;
            (known.title, known.model, known.hidden, known.mode) = (spaced(run.title()), format!("{}/{}", run.provider, run.model), true, mode);
            known.agent.clone_from(&run.id);
            let known = known.clone();
            (chat.agent, chat.loading) = (Some(Agent { run: run.id.clone(), file, parent, ..Default::default() }), true);
            self.keep(chat);
            known
        });
        self.side_open(known, window, cx);
        self.agent_beat(cx);
        self.hear_closely();
    }

    /// The chat of the agent on screen, whose words OMP is to tell.
    pub fn agent_near(&self) -> Option<String> {
        let chat = self.chat().filter(|_| self.page == Page::Chat || self.beside())?;
        Some(chat.agent.as_ref()?.parent.as_ref()?.0.clone())
    }

    /// Reads on in the words of the agent on screen, and sees how it stands.
    pub fn agent_beat(&mut self, cx: &mut Context<Self>) {
        let id = self.current.clone();
        let Some((run, parent, file, old)) = self.chat().and_then(|c| c.agent.as_ref()).map(|a| (a.run.clone(), a.parent.clone(), a.file.clone(), a.works)) else { return };
        let detail = self.run_known(&run).cloned();
        let live = parent.as_ref().and_then(|(chat, id)| self.crew_works(chat, id));
        let works = live.unwrap_or_else(|| detail.as_ref().is_some_and(|r| r.running() || r.status == "waiting"));
        let Some(agent) = self.chat_mut(&id).and_then(|c| c.agent.as_mut()) else { return };
        agent.works = works;
        if let Some(file) = file {
            if std::mem::replace(&mut agent.reading, true) {
                agent.more = true;
                return;
            }
            // How it ended may stand in the file already.
            let (from, moved) = (agent.size, works != old);
            let got = cx.background_spawn(async move {
                let size = std::fs::metadata(&file).ok()?.len();
                if size == from && !moved {
                    return None;
                }
                let bytes = std::fs::read(&file).ok()?;
                Some((bytes.len() as u64, read(&String::from_utf8_lossy(&bytes), works)))
            });
            cx.spawn(async move |this, cx| {
                let got = got.await;
                let _ = this.update(cx, |this, cx| {
                    let Some(agent) = this.chat_mut(&id).and_then(|c| c.agent.as_mut()) else { return };
                    agent.reading = false;
                    let again = std::mem::take(&mut agent.more);
                    if let Some((size, all)) = got {
                        agent.size = size;
                        this.agent_shows(&id, all, cx);
                    }
                    if again {
                        this.agent_beat(cx);
                    }
                });
            })
            .detach();
        } else if let Some(run) = detail {
            let all = recorded(&run);
            self.agent_shows(&id, all, cx);
        }
    }

    fn agent_shows(&mut self, id: &str, all: Vec<Message>, cx: &mut Context<Self>) {
        let live = self.agent_live(id);
        let here = self.current == id;
        let Some(chat) = self.chat_mut(id) else { return };
        let before = chat.messages.len();
        chat.takes_past(all);
        chat.lay(&live);
        let now = chat.messages.len();
        if here {
            let holds = self.trail_holds();
            self.scroller.update(cx, |s, cx| match now.checked_sub(before) {
                _ if before == 0 => drop(s.reset(now, cx)),
                Some(0) => drop(s.remeasure_items(now.saturating_sub(1)..now, cx)),
                Some(more) => {
                    s.append(more, cx);
                    s.remeasure_items(0..now, cx);
                    if !holds {
                        s.scroll_to_end(cx);
                    }
                }
                None => drop(s.reset(now, cx)),
            });
        }
        cx.notify();
    }

    fn agent_live(&self, id: &str) -> Vec<Part> {
        let parent = self.chats.iter().find(|c| c.known.id == id).and_then(|c| c.agent.as_ref()?.parent.clone());
        parent.map(|(chat, name)| self.crew_live(&chat, &name).to_vec()).unwrap_or_default()
    }

    /// The agent `name` of a chat says something, or there is `more` in its file.
    pub fn agent_says(&mut self, chat: &str, name: &str, more: bool, cx: &mut Context<Self>) {
        let mine = |a: &Agent| a.parent.as_ref().is_some_and(|p| p.0 == chat && p.1 == name);
        if !self.chat().and_then(|c| c.agent.as_ref()).is_some_and(mine) {
            return;
        }
        let id = self.current.clone();
        let live = self.agent_live(&id);
        self.chat_mut(&id).filter(|c| !c.loading).into_iter().for_each(|c| c.lay(&live));
        self.remeasure_last(&id, cx);
        if more {
            self.agent_beat(cx);
        }
    }

    /// Why the box takes nothing now, if the chat is one of an agent.
    pub(super) fn agent_deaf(&self, chat: &Chat) -> Option<&'static str> {
        let agent = chat.agent.as_ref()?;
        let hears = agent.parent.as_ref().is_some_and(|(chat, id)| self.crew_works(chat, id) == Some(true));
        match agent.works {
            true if !hears => Some(NO_TELL),
            false if agent.file.is_none() => Some(NO_FILE),
            _ => None,
        }
    }

    /// Gives an agent at work what the person wrote. One that has ended becomes a chat like any other, which begins as a copy
    /// of all that it said and did. Says whether the message still has to go out that way.
    pub(super) fn agent_takes(&mut self, id: &str, text: &str, cx: &mut Context<Self>) -> Result<bool, String> {
        let chat = self.chats.iter().find(|c| c.known.id == id).ok_or(GONE)?;
        let Some(agent) = &chat.agent else { return Ok(true) };
        if let Some(why) = self.agent_deaf(chat) {
            return Err(why.into());
        }
        if agent.works {
            if !chat.draft.pictures.is_empty() {
                return Err("An agent at work takes only words. Take the picture out, or wait until it has ended.".into());
            }
            let (parent, name) = agent.parent.clone().ok_or(NO_TELL)?;
            self.tell_crew(&parent, &name, text.into())?;
            if let Some(agent) = self.chat_mut(id).and_then(|c| c.agent.as_mut()) {
                agent.told.push(Words { text: text.into(), ..Default::default() });
            }
            cx.notify();
            return Ok(false);
        }
        let file = agent.file.as_ref().ok_or(NO_FILE)?.display().to_string();
        let chat = self.chat_mut(id).ok_or(GONE)?;
        (chat.agent, chat.known.hidden, chat.written) = (None, false, true);
        chat.source = Some(start::Source { chat: file, before: None });
        Ok(true)
    }

    pub(super) fn agent_stops(&self, chat: &Chat) -> bool {
        chat.agent.as_ref().is_some_and(|a| a.works && (a.parent.as_ref().is_some_and(|(chat, id)| self.crew_works(chat, id) == Some(true)) || a.file.is_none()))
    }

    pub(super) fn agent_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.chat().and_then(|c| c.agent.as_ref()) else { return };
        match (agent.parent.clone(), agent.run.clone()) {
            (Some((chat, id)), _) => self.stop_crew(&chat, &id),
            (None, run) => self.stop_run(run, window, cx),
        }
    }

    /// What the model of an agent thought, if that is known. While it works, the latest of it shows, and all of it after a click.
    pub(super) fn thoughts_view(&self, i: usize, m: &Message, cx: &mut Context<Self>) -> Option<AnyElement> {
        let agent = self.chat().is_some_and(|c| c.agent.is_some() || !c.known.agent.is_empty() || !c.known.swarm.is_empty());
        if m.thoughts.is_empty() || !agent {
            return None;
        }
        let lines = |text: &str| div().pl_5().pt_1().text_color(rgb(DIM)).italic().children(text.lines().map(|l| div().min_h(px(8.)).child(l.to_string())));
        let line = keyed(small().id(("thoughts", i)))
            .test_support()
            .aria_label("Thoughts")
            .aria_expanded(m.thinks)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .rounded(px(4.))
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .hover(|d| d.text_color(rgb(TEXT)))
            .child(Icon::new(if m.thinks { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall())
            .child("Thoughts")
            .on_click(cx.listener(move |this, _, _, cx| {
                let id = this.current.clone();
                let Some(m) = this.chat_mut(&id).and_then(|c| c.messages.get_mut(i)) else { return };
                m.thinks = !m.thinks;
                this.scroller.update(cx, |s, cx| s.remeasure_items(i..i + 1, cx));
                cx.notify();
            }));
        let latest = (!m.thinks && m.end == End::Running).then(|| lines(m.thoughts.rsplit("\n\n").next().unwrap_or_default()));
        Some(col().pb_2().child(line).children(latest).children(m.thinks.then(|| lines(&m.thoughts))).into_any_element())
    }

    /// How the agent on screen stands, for the line over its chat.
    pub fn agent_line(&self) -> Option<String> {
        let chat = self.chat()?;
        let agent = chat.agent.as_ref()?;
        let from = agent.parent.as_ref().and_then(|p| self.saved.chats.iter().find(|k| k.id == p.0)).map(|k| format!(", started by “{}”", k.title)).unwrap_or_default();
        let how = match chat.messages.last().map(|m| m.end) {
            _ if agent.works => "At work",
            Some(End::Failed) => "Failed",
            Some(End::Stopped | End::CutOff) => "Stopped",
            _ => "Done",
        };
        Some(format!("{how}{from}"))
    }
}

#[cfg(test)]
mod tests {
    use super::{Agent, Words, read, recorded, whose};
    use crate::chat::{Chat, End, ToolState};
    use crate::helpers::told::Part;
    use crate::swarm::Run;
    use serde_json::json;
    use std::path::Path;

    fn file(messages: &[serde_json::Value]) -> String {
        messages.iter().map(|m| format!("{}\n", json!({ "type": "message", "message": m }))).collect()
    }

    #[test]
    fn a_file_of_an_agent_reads_as_a_chat() {
        assert_eq!(whose(Path::new("s/-work/2026-01-01T00-00-00-000Z_ab-12/ReadNotes.jsonl")), Some(("ab-12".into(), "ReadNotes".into())));
        let task = json!({ "role": "user", "attribution": "agent", "content": [{ "type": "text", "text": "Complete assignment thoroughly:\n\nRead a.md." }] });
        let step = json!({ "role": "assistant", "model": "m", "stopReason": "toolUse", "content": [{ "type": "thinking", "thinking": "Where is it?" }, { "type": "text", "text": "I look." }, { "type": "toolCall", "id": "c", "name": "read", "arguments": { "path": "a.md" } }] });
        let text = file(&[task, step]) + "{\"type\":\"mess";
        let now = read(&text, true);
        assert_eq!((now.len(), now[0].prompt.as_ref(), now[0].reply.as_str(), now[0].thoughts.as_str()), (1, "Read a.md.", "I look.", "Where is it?"));
        assert!(now[0].tools[0].state == ToolState::Running);
        // The same of one that is gone was cut off there.
        let gone = read(&text, false);
        assert!(gone[0].tools[0].state == ToolState::Failed && gone[0].end == End::CutOff);
    }

    #[test]
    fn what_it_says_now_stands_after_what_it_said() {
        let said = file(&[json!({ "role": "user", "content": "do" }), json!({ "role": "assistant", "stopReason": "toolUse", "content": [{ "type": "text", "text": "One." }] })]);
        let mut chat = Chat { agent: Some(Agent { works: true, told: vec![Words { text: "and b".into(), ..Default::default() }], ..Default::default() }), loading: true, ..Default::default() };
        chat.takes_past(read(&said, true));
        // What the person told it waits over the box, until it is in the file.
        assert_eq!((chat.messages.len(), chat.agent.as_ref().unwrap().told.len(), chat.loading), (1, 1, false));
        let heard = said.clone() + &file(&[json!({ "role": "user", "content": "and b" })]);
        chat.takes_past(read(&heard, true));
        assert_eq!((chat.messages.len(), chat.agent.as_ref().unwrap().told.len()), (2, 0));
        chat.takes_past(read(&said, true));
        for (text, all) in [("Tw", "One.\n\nTw"), ("Two.", "One.\n\nTwo.")] {
            chat.lay(&[Part::Thought("Hm.".into()), Part::Said(text.into())]);
            assert_eq!((chat.messages[0].reply.as_str(), chat.messages[0].thoughts.as_str(), chat.messages[0].end == End::Running), (all, "Hm.", true));
        }
        chat.lay(&[]);
        assert_eq!((chat.messages[0].reply.as_str(), chat.messages[0].thoughts.as_str()), ("One.", ""));
    }

    #[test]
    fn one_without_a_file_shows_its_record() {
        let run = Run::from(json!({ "id": "run-1", "status": "error", "model": "m", "prompt": "Do it", "outputTail": "Half", "currentAction": "No key", "steps": [{ "tool": "read", "summary": "read: a.md" }, { "kind": "start", "summary": "Began" }] }));
        let m = recorded(&run).remove(0);
        assert_eq!((m.prompt.as_ref(), m.reply.as_str(), m.error.as_deref(), m.end == End::Failed), ("Do it", "Half", Some("No key"), true));
        assert_eq!(m.tools.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["read: a.md", "start Began"]);
    }
}
