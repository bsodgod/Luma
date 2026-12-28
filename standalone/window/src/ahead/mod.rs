//! "Plan first": the model looks, asks at most three things and shows a plan in plain steps. Nothing is changed before the
//! person presses "Do it". `Known::may` holds that, for a chat that plans has only the tools of one that reads. `told.rs` has
//! the words, `plan.mjs` what the model hears, and `view.rs` shows it.

mod told;
mod view;

use crate::check::Paid;
use crate::chat::Message;
use crate::features::{BARE, Call, Event, Feature, HostTool, Phone};
use crate::keep::Kept;
use crate::notice::{News, wanted};
use crate::omp::Mode;
use crate::phone::Back;
use crate::saved::Known;
use crate::work::{Group, Row};
use crate::{Page, Luma};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};
pub use told::can;
use told::{Around, Change, Plan};

pub const FEATURE: Feature = Feature {
    id: "ahead",
    news: Some(|this, event, window, cx| this.ahead_news(event, window, cx)),
    deeds: &[("ahead", "Plan first, on or off", "ctrl-shift-p", Luma::ahead_turn)],
    under_answer: Some(Luma::ahead_view),
    in_box: Some(Luma::ahead_button),
    rows: Some(Luma::ahead_rows),
    pressed: Some(|this, tag, _, window, cx| this.open_work(tag.trim_start_matches("ahead-"), window, cx)),
    phone: Some(Phone { told: |this, id| this.ahead_told(id), act: Luma::ahead_act }),
    loses: Some(Luma::ahead_loses),
    closes: Some(|this, window, cx| this.ahead_keep(None, window, cx)),
    tools: &[HostTool {
        name: SHOW,
        label: "Show the plan",
        about: "Show the person your plan, before you change anything. They see each step with its files and what you are unsure of, change it as they like, and say yes or send it back.",
        takes: || {
            json!({ "type": "object", "required": ["steps"], "properties": {
                "steps": { "type": "array", "minItems": 1, "maxItems": 10, "items": { "type": "object", "required": ["do"], "properties": {
                    "do": { "type": "string", "description": "One plain sentence: what you will do, and what is different after it" },
                    "files": { "type": "array", "items": { "type": "string" }, "description": "The files this step changes or makes, as paths from the folder" },
                } } },
                "unsure": { "type": "array", "items": { "type": "string" }, "description": "What you could not find out, what may go wrong, and what cannot be undone. One plain sentence each" },
            } })
        },
        looks: true,
        whose: |chat| chat.plans && can(chat),
        // The plan is taken from the frame, which knows the call as the chat does, and comes right after this.
        run: |_, _, _, _, _| {},
    }],
    ..BARE
};

const SHOW: &str = "show_plan";
const SEEN: &str = "The person sees the plan now. They can change it, leave steps out and comment on it, and nothing may be changed before they press \"Do it\" under it. End your answer here, in one short sentence at most, and do not repeat the plan.";

pub const ABOUT: &str = "It looks first and shows you a plan. Nothing is changed before you press “Do it”.";
pub const REFUSED: &str = "Refused, because nothing may change before you press “Do it”.";
pub const CHIEF: &str = "This chat starts other chats, so it cannot show a plan first.";
pub const BUSY: &str = "“Work until” is still busy with this chat. Wait for it or stop it first.";
const GONE: &str = "This plan is gone.";
const OTHER: &str = "Something about this plan has changed. Look at it again.";
const ON_PC: &str = "Somebody began to write about this plan on the PC. Send or clear that there first.";
const HOME: &str = "These words name your own folder on the PC. Change them there.";
const RUNS: &str = "Something that was started here still runs, and could end with this. Stop it first, or do this on the PC.";

pub struct Ahead {
    /// The last plan of each chat, by the chat.
    kept: Kept<BTreeMap<String, Plan>>,
    field: Entity<TextareaState>,
    /// The chat whose plan the field is in, and what it is about there.
    open: Option<(String, Open)>,
    _typing: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Open {
    Text(usize),
    Note(Part, usize),
    Again,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Step,
    Doubt,
}

impl Ahead {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).submit_on_enter(true));
        let _typing = cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } if !this.covered() => this.ahead_enter(window, cx),
            // It grows with what is written.
            InputEvent::Change => {
                let id = this.current.clone();
                this.remeasure_last(&id, cx);
            }
            _ => {}
        });
        Self { kept: Kept::load(FEATURE.id), field, open: None, _typing }
    }
}

fn line_of<'a>(plan: &'a mut Plan, part: Part, at: usize) -> Option<&'a mut told::Line> {
    match part {
        Part::Step => plan.steps.get_mut(at),
        Part::Doubt => plan.unsure.get_mut(at),
    }
}

/// Whether an answer brought this plan.
fn brought(m: &Message, plan: &Plan) -> bool {
    m.tools.iter().any(|t| t.id == plan.call)
}

/// Whether the answer to a message was a plan, whatever became of that.
pub fn planned(m: &Message) -> bool {
    m.tools.iter().any(|t| t.title.split(' ').next() == Some(SHOW))
}

impl Luma {
    /// The plan of a chat, while it can be looked at.
    fn ahead_there(&self, id: &str) -> Option<&Plan> {
        let plan = self.parts.ahead.kept.now.get(id)?;
        let chat = self.chats.iter().find(|c| c.known.id == id);
        let known = chat.map(|c| &c.known).or_else(|| self.saved.chats.iter().find(|known| known.id == id))?;
        let open = chat.map(|c| (c.running() || c.loading() || c.shortening(), c.whole().then(|| c.messages.iter().any(|m| brought(m, plan)))));
        told::there(known.plans && can(known), open).then_some(plan)
    }

    /// Why nothing may be sent from the plan of a chat, if that is because of a refusal.
    fn ahead_refused(&self, id: &str, plan: &Plan) -> Option<&'static str> {
        let said = |m: &Message| (m.prompt.to_string(), m.turned_down());
        let since: Vec<_> = match self.chats.iter().find(|c| c.known.id == id) {
            Some(c) if c.whole() => c.messages.iter().skip_while(|m| !brought(m, plan)).map(said).collect(),
            Some(c) if !plan.refused => c.messages.last().map(said).into_iter().collect(),
            _ => vec![(String::new(), plan.refused)],
        };
        told::refused(since.iter().map(|(said, no)| (said.as_str(), *no)))
    }

    /// Whether a plan waits for the person's yes.
    pub fn ahead_waits(&self, id: &str) -> bool {
        self.ahead_there(id).is_some_and(|plan| self.ahead_refused(id, plan).is_none())
    }

    /// The same of one that came with the last answer.
    pub fn ahead_new(&self, id: &str) -> bool {
        self.parts.ahead.kept.now.get(id).is_some_and(|plan| plan.new) && self.ahead_waits(id)
    }

    /// The chats with a plan that waits.
    pub fn ahead_all(&self) -> impl Iterator<Item = &str> {
        self.parts.ahead.kept.now.keys().map(String::as_str).filter(|id| self.ahead_waits(id))
    }

    /// Why there is no "Do it" now, or no "Think `again`".
    fn ahead_why(&self, id: &str, again: bool) -> Option<String> {
        let (chat, plan) = (self.chats.iter().find(|c| c.known.id == id)?, self.ahead_there(id)?);
        let model = || self.model_of(Some(chat)).is_none().then(|| self.no_model_here());
        let back = || chat.went_back().then_some("You went back in this chat. Return, or say something in the box first.");
        told::why(plan, again, self.ahead_refused(id, plan).or_else(model).or_else(back))
    }

    fn ahead_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut all = std::mem::take(&mut self.parts.ahead.kept.now);
        all.retain(|id, _| self.saved.chats.iter().chain(self.chats.iter().map(|c| &c.known)).any(|known| known.id == *id));
        let paper = all.iter().map(|(id, plan)| (id.clone(), told::paper(plan))).collect();
        let kept = &mut self.parts.ahead.kept;
        kept.now = paper;
        let saved = kept.save();
        kept.now = all;
        if let Err(why) = saved {
            self.fail(why, window, cx);
        }
    }

    fn ahead_loses(&self, cx: &App) -> Option<String> {
        let ahead = &self.parts.ahead;
        // What stands in the field is a comment as good as any.
        let field = ahead.open.as_ref().map(|_| Plan { but: ahead.field.read(cx).value().to_string(), ..Default::default() });
        ahead.kept.now.values().chain(&field).find_map(told::loses)
    }

    /// An answer is over, or was found to be a refusal. The chat may not be open the next time, so the plan remembers it.
    fn ahead_ended(&mut self, id: &str, well: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.parts.ahead.kept.now.get(id) else { return };
        // Nobody knows whether the model got the person's changes with a message that failed.
        let (refused, told) = (self.ahead_refused(id, plan).is_some(), plan.told && well);
        if (plan.refused, plan.told) != (refused, told) {
            self.parts.ahead.kept.now.get_mut(id).into_iter().for_each(|plan| (plan.refused, plan.told) = (refused, told));
            self.ahead_save(window, cx);
        }
    }

    /// Says that a plan is there.
    fn ahead_ready(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let seen = self.looks_at(id, window);
        let Some(chat) = self.chat_mut(id) else { return };
        chat.news = (!seen).then_some(News::Done);
        let title = if chat.known.title.is_empty() { "New chat".into() } else { chat.known.title.clone() };
        if !self.hushed(id) && wanted(News::Asks, seen, self.saved.notices) {
            self.notice(id, &title, "The plan is ready. Nothing changes before you press “Do it”.", vec![], cx);
        }
        self.ring_with(format!("chat/{id}"), id, &title, News::Asks, "The plan is ready.", window, cx);
    }

    fn ahead_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } if raw["type"] == "host_tool_call" && raw["toolName"] == SHOW => {
                let said = self.ahead_show(chat, raw, window, cx);
                self.answer_call(&Call { chat: chat.to_string(), id: raw["id"].as_str().unwrap_or_default().into() }, said);
            }
            Event::Sent { chat } if self.parts.ahead.kept.now.contains_key(*chat) => {
                // What was being written about it counts, and a model that shows a new plan hears of it.
                self.ahead_keep(Some(chat), window, cx);
                let open = self.chats.iter().find(|c| c.known.id == *chat);
                // The person went back to before it, or goes on without one.
                let stays = |plan: &Plan| open.is_some_and(|c| c.known.plans && (!c.whole() || c.messages.iter().any(|m| brought(m, plan))));
                let plan = self.parts.ahead.kept.now.get(*chat).filter(|plan| stays(plan)).map(|plan| Plan { new: false, ..plan.clone() });
                match plan {
                    Some(plan) => self.parts.ahead.kept.now.insert(chat.to_string(), plan),
                    None => self.parts.ahead.kept.now.remove(*chat),
                };
                self.ahead_save(window, cx);
                self.drop_notice(chat, cx);
                // It stood under the answer before this message.
                let count = self.chat().filter(|c| c.known.id == *chat).map_or(0, |c| c.messages.len());
                if count > 1 {
                    self.scroller.update(cx, |s, cx| s.remeasure_items(count - 2..count - 1, cx));
                }
            }
            Event::Ended { chat, status, .. } if self.parts.ahead.kept.now.contains_key(*chat) => {
                self.ahead_ended(chat, *status == "done", window, cx);
                if *status == "done" && self.ahead_new(chat) && !self.chats.iter().any(|c| c.known.id == *chat && c.sends_next()) {
                    self.ahead_ready(chat, window, cx);
                }
            }
            Event::Refused { chat, .. } if self.parts.ahead.kept.now.contains_key(*chat) => {
                let chat = chat.to_string();
                // The chat learns of it right after this.
                cx.defer_in(window, move |this, window, cx| {
                    this.ahead_ended(&chat, true, window, cx);
                    if !this.ahead_waits(&chat) {
                        this.drop_notice(&chat, cx);
                        this.tidy_rings(window, cx);
                    }
                    this.remeasure_last(&chat, cx);
                    cx.notify();
                });
            }
            _ => {}
        }
    }

    /// Takes a plan that a model shows. Gives what the model hears of it.
    fn ahead_show(&mut self, chat: &str, raw: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        let c = self.chats.iter().find(|c| c.known.id == chat).filter(|c| c.known.plans && can(&c.known) && c.running()).ok_or("This chat does not show a plan first.")?;
        // What was refused goes to no model again, not even like this.
        let there = |old: &&Plan| (!c.whole() || c.messages.iter().any(|m| brought(m, old))) && self.ahead_refused(chat, old).is_none();
        let old = self.parts.ahead.kept.now.get(chat).filter(there);
        if let Some(why) = old.and_then(told::unseen) {
            self.parts.ahead.kept.now.get_mut(chat).into_iter().for_each(|old| old.told = true);
            self.ahead_save(window, cx);
            return Err(why);
        }
        let mut plan = told::read(&raw["arguments"])?;
        if let Some(old) = old {
            plan = told::instead(old, plan);
        }
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        self.parts.ahead.open.take_if(|open| open.0 == chat);
        self.parts.ahead.kept.now.insert(chat.into(), Plan { call: raw["toolCallId"].as_str().unwrap_or_default().into(), at, new: true, ..plan });
        self.ahead_save(window, cx);
        Ok(SEEN.into())
    }

    /// Opens the field on something of a plan. What stands in it for something else counts.
    fn ahead_open(&mut self, id: &str, what: Open, window: &mut Window, cx: &mut Context<Self>) {
        self.ahead_keep(None, window, cx);
        let Some(plan) = self.ahead_there(id) else { return };
        let (text, hint) = match what {
            Open::Text(at) => (plan.steps.get(at).map(|s| s.text.clone()), "What it should do"),
            Open::Note(Part::Step, at) => (plan.steps.get(at).map(|s| s.note.clone()), "Your comment"),
            Open::Note(Part::Doubt, at) => (plan.unsure.get(at).map(|d| d.note.clone()), "Your answer"),
            Open::Again => (Some(plan.but.clone()), "You can leave this empty if your comments say it"),
        };
        self.parts.ahead.field.update(cx, |field, cx| {
            field.set_placeholder(hint, window, cx);
            field.set_value(text.unwrap_or_default(), window, cx);
            field.focus(window, cx);
        });
        self.parts.ahead.open = Some((id.into(), what));
        self.remeasure_last(id, cx);
        cx.notify();
    }

    /// Closes the field and throws away what stands in it.
    fn ahead_shut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, what)) = self.parts.ahead.open.take() else { return };
        if let Some(plan) = self.parts.ahead.kept.now.get_mut(&id).filter(|_| what == Open::Again) {
            plan.but.clear();
            self.ahead_save(window, cx);
        }
        self.remeasure_last(&id, cx);
        cx.notify();
    }

    /// Takes over what stands in the field, if it is open, and closes it. With a chat, only if it is open there: the person
    /// may be writing in another one.
    fn ahead_keep(&mut self, only: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, what)) = self.parts.ahead.open.take_if(|open| only.is_none_or(|only| open.0 == only)) else { return };
        let text = self.parts.ahead.field.read(cx).value().to_string();
        if let Some(plan) = self.parts.ahead.kept.now.get_mut(&id) {
            let was = plan.clone();
            match what {
                Open::Text(at) => line_of(plan, Part::Step, at).into_iter().for_each(|line| told::change(line, Change::Text(text.clone()))),
                Open::Note(part, at) => line_of(plan, part, at).into_iter().for_each(|line| told::change(line, Change::Note(text.clone()))),
                Open::Again => plan.but = told::clean(&text),
            }
            if *plan != was {
                plan.told = false;
                self.ahead_save(window, cx);
            }
        }
        self.remeasure_last(&id, cx);
        cx.notify();
    }

    fn ahead_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.parts.ahead.open.clone() {
            Some((id, Open::Again)) => if let Err(why) = self.ahead_again(&id, None, None, window, cx) { self.fail(why, window, cx) },
            _ => self.ahead_keep(None, window, cx),
        }
    }

    /// Whether the plan is still there, and for a phone also the one it showed.
    fn ahead_same(&mut self, id: &str, key: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.ahead_keep(Some(id), window, cx);
        let plan = self.ahead_there(id).ok_or(GONE)?;
        match key {
            Some(_) if !plan.but.is_empty() => Err(ON_PC.into()),
            Some(key) if self.ahead_told(id)["key"] != key => Err(OTHER.into()),
            _ => Ok(()),
        }
    }

    fn ahead_change(&mut self, id: &str, key: Option<&str>, (part, at): (Part, usize), to: Change, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.ahead_same(id, key, window, cx)?;
        let plan = self.parts.ahead.kept.now.get_mut(id).ok_or(GONE)?;
        let line = line_of(plan, part, at).ok_or(GONE)?;
        // Its words are other ones on the phone.
        let own = match to {
            Change::Text(_) => &line.text,
            Change::Note(_) => &line.note,
            Change::Off(_) => "",
        };
        if key.is_some() && crate::chat::mild(own) != own {
            return Err(HOME.into());
        }
        told::change(line, to);
        plan.told = false;
        self.ahead_save(window, cx);
        self.remeasure_last(id, cx);
        cx.notify();
        Ok(())
    }

    /// The person's yes. The chat goes on with the access that was chosen for it. The plan itself goes once the message is on
    /// its way, so if it cannot start, all is as before.
    fn ahead_go(&mut self, id: &str, key: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.ahead_same(id, key, window, cx)?;
        self.ahead_why(id, false).map_or(Ok(()), Err)?;
        let text = told::go(self.ahead_there(id).ok_or(GONE)?);
        self.ahead_set(id, false, window, cx)?;
        let sent = self.send_to(id, text, window, cx);
        if sent.is_err() {
            self.ahead_set(id, true, window, cx)?;
        }
        sent
    }

    /// Sends the plan back as it stands, with what should be different. The chat goes on planning.
    fn ahead_again(&mut self, id: &str, key: Option<&str>, but: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.ahead_same(id, key, window, cx)?;
        self.ahead_why(id, true).map_or(Ok(()), Err)?;
        let mut plan = self.ahead_there(id).ok_or(GONE)?.clone();
        if let Some(but) = but {
            plan.but = told::clean(but);
        }
        self.send_to(id, told::again(&plan), window, cx)?;
        if let Some(plan) = self.parts.ahead.kept.now.get_mut(id) {
            plan.told = true;
            plan.but.clear();
        }
        self.ahead_save(window, cx);
        Ok(())
    }

    /// The shortcut. From another page it goes to the chat first, so that nothing is switched unseen.
    fn ahead_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.beside() {
            self.go(Page::Chat, window, cx);
        }
        self.ahead_keep(None, window, cx);
        let (id, on) = (self.current.clone(), self.chat().is_some_and(|c| c.known.plans));
        if !on {
            self.ahead_ask(&id, window, cx);
        } else if let Err(why) = self.ahead_set(&id, false, window, cx) {
            self.fail(why, window, cx);
        }
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Switches it on. The chat's OMP ends with that, so the person is asked first if something of it still runs.
    pub fn ahead_ask(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let runs = self.ahead_runs(id);
        let on = |this: &mut Self, id: &str, window: &mut Window, cx: &mut Context<Self>| if let Err(why) = this.ahead_set(id, true, window, cx) { this.fail(why, window, cx) };
        match told::stops(&runs).filter(|_| self.ahead_may(id, true).is_ok()) {
            Some(about) => {
                let id = id.to_string();
                self.confirm("Switch Plan first on?", about, "Switch on", move |this, window, cx| on(this, &id, window, cx), cx);
            }
            None => on(self, id, window, cx),
        }
    }

    /// What still runs beside a chat.
    fn ahead_runs(&self, id: &str) -> Vec<String> {
        self.chats.iter().find(|c| c.known.id == id).map(|c| self.parts.helpers.running(&c.known)).unwrap_or_default()
    }

    fn ahead_rows(&self) -> Vec<Row> {
        let row = |id: &str| {
            let known = self.saved.chats.iter().chain(self.chats.iter().map(|c| &c.known)).find(|k| k.id == id)?;
            let plan = self.parts.ahead.kept.now.get(id)?;
            let title = if known.title.is_empty() { "New chat" } else { &known.title };
            let line = format!("The plan is ready: {}", told::some(plan.steps.iter().filter(|s| !s.off).count(), "step"));
            Some(Row { id: format!("ahead-{id}"), title: title.into(), project: known.project.clone(), model: known.model.clone(), swarm: false, group: Group::Asks, at: plan.at, line, of: FEATURE.id.into(), own: true })
        };
        self.ahead_all().filter_map(row).collect()
    }

    /// What "Do it" leads to with the access of the chat, and whether that is worth a warning.
    fn ahead_line(known: &Known) -> (&'static str, bool) {
        match known.mode {
            Mode::Full => ("After “Do it” it changes files and runs commands without asking you.", true),
            Mode::Read => ("After “Do it” it still cannot change anything, because its access is Read only.", true),
            _ => ("After “Do it” it asks you before it changes a file or runs a command.", false),
        }
    }

    /// The plan of a chat for a phone, or null.
    pub fn ahead_told(&self, id: &str) -> Value {
        let Some((plan, chat)) = self.ahead_there(id).zip(self.chats.iter().find(|c| c.known.id == id)) else { return Value::Null };
        let model = self.model_of(Some(chat)).unwrap_or_default();
        let paid = if model.is_empty() { Paid::Plan } else { self.how_paid(&model) };
        told::shown(plan, Around { model: &model, paid, line: Self::ahead_line(&chat.known), why: [false, true].map(|again| self.ahead_why(id, again)) }, crate::chat::mild)
    }

    fn ahead_act(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let (word, text) = (|key: &str| with[key].as_str().unwrap_or_default(), with["text"].as_str());
        let (id, key) = (word("id"), Some(word("key")));
        let done = match what {
            "turn" if with["on"] == true && self.ahead_may(id, true).is_ok() && !self.ahead_runs(id).is_empty() => Err(RUNS.into()),
            "turn" => self.ahead_set(id, with["on"] == true, window, cx),
            "go" => self.ahead_go(id, key, window, cx),
            "again" => self.ahead_again(id, key, Some(text.unwrap_or_default()), window, cx),
            "step" => {
                let part = match word("part") { "steps" => Some(Part::Step), "unsure" => Some(Part::Doubt), _ => None };
                let to = match (word("what"), text, with["off"].as_bool()) {
                    ("text", Some(text), _) if part == Some(Part::Step) => Some(Change::Text(text.into())),
                    ("note", Some(text), _) => Some(Change::Note(text.into())),
                    ("off", _, Some(off)) if part == Some(Part::Step) => Some(Change::Off(off)),
                    _ => None,
                };
                match (part, to, with["at"].as_u64()) {
                    (Some(part), Some(to), Some(at)) => self.ahead_change(id, key, (part, at as usize), to, window, cx),
                    _ => Err(OTHER.into()),
                }
            }
            _ => Err("This is done on the PC.".into()),
        };
        back.done(done);
    }
}
