//! "Work until…": a model of another maker checks an answer, or what a swarm made, against the person's conditions. What is
//! missing goes back to the one who worked, as often as the person allowed, and then it ends. `told.rs` has the words, the
//! reading and the rules for going on, and `view.rs` shows it.
//!
//! It works only while the person can see and stop it. After a restart, or once they write something, it waits for a click.

mod told;
mod view;

use crate::{Page, Luma};
use crate::chat::start::Start;
use crate::chat::{Chat, End, Message, ToolState};
use crate::check::{LONGEST, Other, Worked, by, usable};
use crate::features::{BARE, Event, Feature, Phone, losses};
use crate::keep::Kept;
use crate::notice::{News, wanted};
use crate::omp::Mode;
use crate::refusals::Refused;
use crate::saved::{Known, Saved};
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};
pub use told::spent;
use told::{State, Step, Why, Work};
use view::Form;

pub const FEATURE: Feature = Feature {
    id: "done",
    start: Some(Luma::done_start),
    beat: Some(Luma::done_beat),
    news: Some(|this, event, window, cx| this.done_news(event, window, cx)),
    deeds: &[("done", "Work until…", "", Luma::done_ask_here)],
    chat_menu: Some(|this, chat, rows| this.done_chat_rows(chat, rows)),
    works_for: Some(Luma::done_works_for),
    over_box: Some(Luma::done_strip),
    in_box: Some(Luma::done_button),
    // What was typed before a click beside it is still there the next time.
    dialog: Some((Luma::done_dialog, |this| this.parts.done.left.extend(this.parts.done.form.take()))),
    phone: Some(Phone { told: Luma::done_told, act: Luma::done_act }),
    on_swarm: Some(|this, squad, cx| this.done_on_swarm(squad, cx)),
    loses: Some(Luma::done_loses),
    closes: Some(Luma::done_closes),
    ..BARE
};

/// An answer to what was sent back that takes longer than this is stopped. Waiting for the person does not count.
const REPAIR: Duration = Duration::from_secs(60 * 60);
/// Works that are kept, with those that ended.
const KEPT: usize = 40;

/// What is kept in `done.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Shelf {
    works: Vec<Work>,
    /// What the person chose last.
    last: Option<Chosen>,
    /// The conditions each chat had last, as they were written.
    lines: Vec<(String, String)>,
}

/// What the person chose for a work besides its conditions.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Chosen {
    model: String,
    repairs: u32,
    most: u64,
    runs: bool,
}

impl Default for Chosen {
    fn default() -> Self {
        Self { model: String::new(), repairs: 1, most: 300_000, runs: false }
    }
}

/// A check at work, or an answer to what was sent back.
struct Run {
    number: usize,
    /// The checker's hidden chat, once it started, or the one that repairs.
    chat: String,
    model: String,
    /// How many messages the chat had before a repair.
    before: usize,
    took: Worked,
    /// The checker's answer could not be read, and it was asked once more.
    again: bool,
    /// It asked something that nobody answers.
    asked: bool,
    /// It ended, and the history looks at how.
    ended: bool,
}

/// A model that writes conditions for the open dialog.
struct Hint {
    chat: String,
    goal: String,
    took: Worked,
    /// It ended, and the history looks at how.
    ended: bool,
}

pub struct Done {
    kept: Kept<Shelf>,
    /// What is at work, by the work it is for.
    runs: HashMap<String, Run>,
    count: usize,
    /// The message on its way is this feature's, not the person's.
    pub own: bool,
    form: Option<Form>,
    /// What was typed before a click beside the dialog, one for each chat or swarm.
    left: Vec<Form>,
    hint: Option<Hint>,
    /// What a model refused to write conditions for. No other one is asked for that.
    refused: Vec<String>,
    /// Works the person unfolded or folded.
    folds: HashMap<String, bool>,
}

impl Done {
    pub fn new() -> Self {
        Self { kept: Kept::load("done"), runs: HashMap::new(), count: 0, own: false, form: None, left: vec![], hint: None, refused: vec![], folds: HashMap::new() }
    }

    fn work(&self, id: &str) -> Option<&Work> {
        self.kept.now.works.iter().find(|w| w.id == id)
    }

    fn work_mut(&mut self, id: &str) -> Option<&mut Work> {
        self.kept.now.works.iter_mut().find(|w| w.id == id)
    }

    /// The work whose checker works in this chat.
    fn checked_by(&self, chat: &str) -> Option<String> {
        self.kept.now.works.iter().filter(|w| w.step == Step::Checks).find(|w| self.runs.get(&w.id).is_some_and(|r| r.chat == chat)).map(|w| w.id.clone())
    }
}

/// What a checker needs to know of a work.
struct Given {
    folder: String,
    /// The model that worked.
    made: String,
    goal: String,
    steps: String,
}

fn steps_of(messages: &[Message]) -> String {
    messages.iter().flat_map(|m| &m.tools).map(|t| told::step(&t.title, t.state == ToolState::Failed, &t.said)).collect::<Vec<_>>().join("\n")
}

/// The chats and swarms with conditions that are gone. `there` knows those that the saved list may not have.
fn gone(shelf: &Shelf, saved: &Saved, there: impl Fn(&str) -> bool) -> Vec<String> {
    let known = |id: &str| saved.chats.iter().any(|c| c.id == id) || there(id);
    shelf.works.iter().map(|w| &w.id).chain(shelf.lines.iter().map(|l| &l.0)).filter(|id| saved.whole() && !known(id)).cloned().collect()
}

impl Luma {
    /// Nothing goes on by itself after a restart, so what was at work waits, and its checkers leave the list.
    fn done_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_helpers(FEATURE.id, window, cx);
        for w in self.parts.done.kept.now.works.iter_mut() {
            w.reopened();
            if w.step != Step::Over {
                w.step = Step::Held;
            }
        }
        self.done_clear(window, cx);
    }

    /// Forgets the conditions of chats and swarms that are gone.
    fn done_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A swarm whose file cannot be read now is not gone.
        let there = |id: &str| self.chats.iter().any(|c| c.known.id == id) || self.board.find(id).is_some() || id.starts_with(crate::squad::MARK) && crate::undo::listed(&crate::hub::home(), id);
        for id in gone(&self.parts.done.kept.now, &self.saved, there) {
            self.parts.done.kept.now.lines.retain(|l| l.0 != id);
            self.done_forget(&id, window, cx);
        }
        let there = |id: &str| self.saved.chats.iter().any(|c| c.id == id) || self.chats.iter().any(|c| c.known.id == id) || self.board.find(id).is_some();
        if self.saved.whole() {
            self.parts.done.left.retain(|form| there(&form.id));
        }
    }

    /// So many earlier messages of a chat are here now, before the others.
    pub fn done_moved(&mut self, chat: &str, by: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(w) = self.parts.done.work_mut(chat).filter(|w| w.partly) {
            w.moved(by);
            self.done_save(window, cx);
        }
    }

    fn done_loses(&self, cx: &App) -> Option<String> {
        let done = &self.parts.done;
        let writes = done.form.iter().chain(&done.left).any(|form| form.typed(cx)).then(|| "The conditions you are writing are not saved. Closing throws them away.".into());
        let checks = done.kept.now.works.iter().any(Work::busy).then(|| "Luma still checks whether something is done. After a restart that waits for your click.".into());
        losses([writes, checks])
    }

    /// Luma ends, so what ends now does not start the next step.
    fn done_closes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.done.runs.clear();
        for w in self.parts.done.kept.now.works.iter_mut().filter(|w| w.step != Step::Over) {
            w.step = Step::Held;
        }
        self.done_save(window, cx);
    }

    fn done_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let works = &mut self.parts.done.kept.now.works;
        if works.len() > KEPT {
            let mut over = works.len() - KEPT;
            works.retain(|w| w.step != Step::Over || over == 0 || { over -= 1; false });
        }
        if let Err(why) = self.parts.done.kept.save() {
            self.fail(why, window, cx);
        }
        cx.notify();
    }

    /// The chat that did the work: the work's own, or that of the swarm's lead.
    fn done_worker(&self, id: &str) -> Option<String> {
        match self.board.find(id) {
            Some(s) => Some(s.lead.chat.clone()).filter(|chat| !chat.is_empty()),
            None => Some(id.into()),
        }
    }

    /// The work that a chat works for.
    fn done_for(&self, chat: &str) -> Option<String> {
        self.parts.done.kept.now.works.iter().find(|w| self.done_worker(&w.id).as_deref() == Some(chat)).map(|w| w.id.clone())
    }

    fn done_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Sent { chat } if !self.parts.done.own => self.done_spoke(chat, window, cx),
            Event::Ended { chat, turn, .. } if self.parts.done.hint.as_ref().is_some_and(|h| h.chat == *chat) => self.done_hinted(*turn, window, cx),
            Event::Ended { chat, turn, status } => {
                if let Some(id) = self.parts.done.checked_by(chat) {
                    self.done_checked(&id, *turn, window, cx);
                } else if let Some(id) = self.done_for(chat) {
                    self.done_answered(&id, *turn, status, window, cx);
                }
            }
            // While nothing is at work for it. A check finds out by itself, before it sends anything.
            Event::Refused { chat, turn, sure, .. } => {
                if let Some(id) = self.done_for(chat).filter(|id| self.parts.done.work(id).is_some_and(|w| w.step == Step::Waits && w.turns.contains(turn))) {
                    self.done_over(&id, if *sure { Why::Refused } else { Why::Declined }, window, cx);
                }
            }
            Event::Asks { chat } => self.done_asks(chat, window, cx),
            Event::SwarmEnded { swarm, well } if self.parts.done.work(swarm).is_some_and(|w| w.step == Step::Waits) => {
                let turns = self.done_turns(swarm);
                if let Some(w) = self.parts.done.work_mut(swarm) {
                    w.turns = turns;
                }
                if *well {
                    self.done_check(swarm, false, window, cx);
                } else {
                    self.done_ends(swarm, Why::Said("The swarm did not finish, so nothing was checked.".into()), false, window, cx);
                }
            }
            _ => {}
        }
    }

    /// What the history calls the answers of a swarm's models.
    fn done_turns(&self, swarm: &str) -> Vec<u64> {
        self.board.find(swarm).map(|s| s.members().filter_map(|m| m.turn).collect()).unwrap_or_default()
    }

    /// The person wrote something themselves. What is at work ends, and what ended is about an older answer now.
    fn done_spoke(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.done_for(chat) else { return };
        let Some(w) = self.parts.done.work(&id) else { return };
        match w.step {
            Step::Checks | Step::Repairs => self.done_over(&id, Why::Spoke, window, cx),
            Step::Over => self.done_forget(&id, window, cx),
            // What a chief does from now on is for the person's message.
            Step::Waits => self.parts.done.work_mut(&id).into_iter().for_each(|w| w.mends = None),
            Step::Held => {}
        }
    }

    /// An answer of the one who works is there.
    fn done_answered(&mut self, id: &str, turn: u64, status: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.done_worker(id) else { return };
        let Some(chat) = self.chats.iter().find(|c| c.known.id == chat) else { return };
        // Messages of the person's wait and go out next, or one went into the answer.
        let (waits, runs, count) = (chat.unsent(), chat.running(), chat.messages.len());
        // It shows what it wants to do, and has done nothing yet.
        let plans = chat.known.plans;
        let spent = chat.messages.last().map_or(0, |m| told::spent(m.used()));
        let before = self.parts.done.runs.get(id).map(|run| run.before);
        // The lead of a swarm also answers with its plan, even while the swarm waits. The swarm says itself when it is done.
        let swarm = self.board.find(id).is_some_and(|s| !s.over());
        // A chief answers again once it has the results of what it started.
        let more = self.chief_expects(id);
        let Some(w) = self.parts.done.work_mut(id) else { return };
        w.turns.retain(|known| *known != turn);
        if turn > 0 {
            w.turns.push(turn);
        } else {
            // Nobody knows whether this one was refused, so none of it goes to another model.
            w.turns.clear();
        }
        let repaired = w.step == Step::Repairs;
        // Also a chief's answers about what it started for the repair.
        if repaired || w.step == Step::Waits && w.mends.is_some() {
            w.used += spent;
        }
        if !repaired && (swarm || more || plans || waits || runs || w.step != Step::Waits || status != "done") {
            // One that was stopped or failed is not done yet, so its conditions still wait.
            return self.done_save(window, cx);
        }
        let mixed = repaired && (runs || before.is_none_or(|before| count != before + 1));
        match status {
            "stopped" => self.done_over(id, Why::Stopped, window, cx),
            "done" if mixed => self.done_over(id, Why::Spoke, window, cx),
            // The person's message ends it in a moment.
            "done" if waits => {}
            // It started chats for what was missing, and answers again once it has their results.
            "done" if more => {
                self.done_let_go(id, window, cx);
                if let Some(w) = self.parts.done.work_mut(id) {
                    w.step = Step::Waits;
                }
                self.done_save(window, cx);
            }
            "done" => self.done_check(id, false, window, cx),
            // That a chat's answer failed is told by itself. Of the lead of a swarm nobody else tells it.
            _ => self.done_ends(id, Why::Failed, self.board.find(id).is_some(), window, cx),
        }
    }

    /// Whether this chat or swarm is not done yet, although an answer of it ended: it is checked first, or a chief goes on
    /// with it, or it only showed a plan. Until then nobody says that it is.
    pub fn ends_later(&self, id: &str) -> bool {
        let checked = |w: &Work| matches!(w.step, Step::Checks | Step::Repairs) || w.step == Step::Waits && !self.done_plans(id);
        self.parts.done.work(id).is_some_and(checked) || self.chief_goes_with(id) || self.ahead_new(id)
    }

    fn done_given(&self, w: &Work) -> Option<Given> {
        let messages = |chat: &str| self.chats.iter().find(|c| c.known.id == chat).map(|c| &c.messages[..]);
        if let Some(s) = self.board.find(&w.id) {
            let member = |m: &crate::squad::Member| {
                let known = m.steps.iter().map(|title| told::step(title, false, "")).collect::<Vec<_>>().join("\n");
                let steps = messages(&m.chat).map(steps_of).filter(|steps| !steps.is_empty()).unwrap_or(known);
                (!steps.is_empty()).then(|| format!("{}:\n{steps}", m.title))
            };
            // The lead's own steps come last, for it joins and repairs what the others did.
            let steps = s.agents.iter().chain([&s.lead]).filter_map(member).collect::<Vec<_>>().join("\n\n");
            return Some(Given { folder: s.place().into(), made: s.lead.model.clone(), goal: s.goal.clone(), steps });
        }
        let chat = self.chats.iter().find(|c| c.known.id == w.id)?;
        let part = &chat.messages[w.from(chat.messages.iter().map(|m| m.prompt.as_ref()))..];
        let made = by(chat, part.last()?);
        Some(Given { folder: chat.known.place().into(), made, goal: told::goal(part.iter().map(|m| m.prompt.as_ref())), steps: steps_of(part) })
    }

    /// Has the work checked. If the person did not click for it, only within what they allowed.
    fn done_check(&mut self, id: &str, clicked: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.done_mended(id);
        let Some(w) = self.parts.done.work(id).cloned() else { return };
        // Without its number nobody could say whether it was refused.
        if w.turns.is_empty() {
            return self.done_over(id, Why::Said("The history does not know this answer yet, so nothing was checked.".into()), window, cx);
        }
        let Some(given) = self.done_given(&w) else { return self.done_over(id, Why::Said("There is nothing here that could be checked.".into()), window, cx) };
        if !clicked && w.used >= w.most {
            return self.done_unseen(id, Why::Tokens, window, cx);
        }
        let who = match self.done_same(&w, &given.made).filter(|_| clicked) {
            Some(who) => who.model,
            None => match self.who_checks(&w.by, &given.made, window, cx) {
                Ok(who) => who.model,
                Err(why) => return self.done_unseen(id, Why::Said(why), window, cx),
            },
        };
        let text = told::task(&given.goal, &w.lines, &given.steps, w.runs);
        self.parts.done.count += 1;
        let number = self.parts.done.count;
        self.parts.done.runs.insert(id.into(), Run { number, chat: String::new(), model: who.clone(), before: 0, took: Worked::default(), again: false, asked: false, ended: false });
        if let Some(w) = self.parts.done.work_mut(id) {
            w.step = Step::Checks;
            w.why.clear();
        }
        self.done_save(window, cx);
        let id = id.to_string();
        // A refusal is only known once the history has the answer.
        self.ask_checks(json!({ "op": "check_over", "turns": w.turns, "text": text }), window, cx, move |this, over, window, cx| {
            if this.parts.done.runs.get(&id).is_none_or(|r| r.number != number) {
                return;
            }
            let text = match (over["closed"].as_bool(), over["text"].as_str()) {
                (Some(false), Some(text)) => text.to_string(),
                (Some(true), _) => return this.done_unseen(&id, Why::Refused, window, cx),
                _ => return this.done_over(&id, Why::Said("Nothing was checked, because messages are not saved now.".into()), window, cx),
            };
            if let Some(w) = this.parts.done.work_mut(&id) {
                w.look();
            }
            let mode = if w.runs { Mode::Ask } else { Mode::Read };
            let start = Start { folder: given.folder, model: Some(who), mode, text, title: format!("Check of “{}”", this.done_title(&id)), origin: FEATURE.id, hidden: true, bare: true, ..Default::default() };
            match this.start_chat(start, window, cx) {
                Ok(chat) => {
                    if let Some(run) = this.parts.done.runs.get_mut(&id) {
                        run.chat = chat;
                    }
                    cx.notify();
                }
                Err(why) => this.done_over(&id, Why::Said(why), window, cx),
            }
        });
    }

    /// A repair is over, and what a chief started for it counts with it.
    fn done_mended(&mut self, id: &str) {
        let all = self.done_worker(id).map_or(0, |chat| self.chief_used(&chat));
        if let Some(w) = self.parts.done.work_mut(id) {
            w.used = told::spent_on(w.used, w.mends.take(), all).unwrap_or(w.used);
        }
    }

    /// The model the person picked for it, if it can still check that and costs no more than it did then.
    fn done_same(&self, w: &Work, made: &str) -> Option<Other> {
        usable(&self.state.snapshot, &w.by.model, made).filter(|o| o.paid <= w.by.paid && self.may_check(&o.model))
    }

    /// What a checker wrote is only used once it is known whether it refused, and without keys it may have seen.
    fn done_checked(&mut self, id: &str, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.parts.done.runs.get_mut(id) else { return };
        run.ended = true;
        let (number, chat, id) = (run.number, run.chat.clone(), id.to_string());
        let wrote = self.last_of(&chat).map(|m| m.reply.clone()).unwrap_or_default();
        self.ask_checks(json!({ "op": "check_over", "turn": turn, "text": wrote }), window, cx, move |this, over, window, cx| this.done_judge(&id, number, over, window, cx));
    }

    /// `over` is what the history says about it, or null.
    fn done_judge(&mut self, id: &str, number: usize, over: Value, window: &mut Window, cx: &mut Context<Self>) {
        let d = &mut self.parts.done;
        let Some(run) = d.runs.get_mut(id).filter(|run| run.number == number) else { return };
        let Some(w) = d.kept.now.works.iter_mut().find(|w| w.id == id) else { return };
        let who = crate::check::name(&run.model).to_string();
        let Some(m) = self.chats.iter().find(|c| c.known.id == run.chat).and_then(|c| c.messages.last()) else { return self.done_over(id, Why::Said(view::BROKE.into()), window, cx) };
        w.used += told::spent(m.tokens);
        let ended = m.end == End::Done;
        let found = match (over["text"].as_str().filter(|_| ended).and_then(|text| told::read(text, w.lines.len())), over["refused"].as_bool()) {
            // It did its work, so what sounded like a refusal is a part of that.
            (Some(found), Some(_)) => found,
            (_, Some(true)) => {
                // Noted at the answer, so that no other checker gets it. Of a swarm that is its lead's.
                let (chat, model) = (run.chat.clone(), run.model.clone());
                if let Some(turn) = self.board.find(id).and_then(|s| s.lead.turn).or(w.turns.last().copied()) {
                    self.note_refused(&chat, turn, &model, window, cx);
                }
                return self.done_over(id, Why::Said(format!("{who} refused to check this, so nothing more was sent.")), window, cx);
            }
            (None, Some(false)) if ended && !run.again => {
                (run.again, run.ended) = (true, false);
                let (chat, text) = (run.chat.clone(), told::again(w.lines.len()));
                return match self.send_to(&chat, text, window, cx) {
                    Ok(()) => {}
                    Err(why) => self.done_over(id, Why::Said(why), window, cx),
                };
            }
            (None, Some(false)) if ended => vec![(State::Unclear, "The check wrote nothing that can be read.".into()); w.lines.len()],
            _ => {
                let failed = m.failure().map(|why| format!("{who} could not check this. {why}"));
                let why = failed.unwrap_or_else(|| if run.asked { format!("{who} asked something instead of checking.") } else { view::BROKE.into() });
                return self.done_over(id, Why::Said(why), window, cx);
            }
        };
        for (line, (state, proof)) in w.lines.iter_mut().zip(found) {
            (line.state, line.proof) = (state, proof);
        }
        let next = w.next();
        self.done_let_go(id, window, cx);
        match next {
            // One of its chats was refused. It would be asked for that part again, and only the person decides about it.
            Ok(()) if self.chief_refused(id) => self.done_over(id, Why::Refused, window, cx),
            Ok(()) => self.done_repair(id, false, window, cx),
            Err(why) => self.done_over(id, why, window, cx),
        }
    }

    /// It ends before anybody looked at what was done about the missing lines.
    fn done_unseen(&mut self, id: &str, why: Why, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(w) = self.parts.done.work_mut(id) {
            w.unseen();
        }
        self.done_over(id, why, window, cx);
    }

    /// Sends back what is missing. If the person did not click for it, not when that would use up their plan.
    fn done_repair(&mut self, id: &str, clicked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((chat, w)) = self.done_worker(id).zip(self.parts.done.work(id).cloned()) else { return };
        if let Some(s) = self.board.find(id) {
            let known = Known { id: chat.clone(), title: "Lead".into(), project: s.project.clone(), model: s.lead.model.clone(), mode: s.lead.mode.unwrap_or(s.mode), swarm: format!("{id}/0"), apart: s.apart.clone(), ..Default::default() };
            self.keep_member(known, true);
        }
        let there = self.chats.iter().find(|c| c.known.id == chat);
        if there.is_some_and(|c| c.running() || c.unsent()) {
            return self.done_over(id, Why::Spoke, window, cx);
        }
        if there.is_some_and(Chat::went_back) {
            return self.done_over(id, Why::Said("You went back in this chat, so nothing was sent to it.".into()), window, cx);
        }
        let model = there.map(|c| &c.known).or(self.saved.chats.iter().find(|c| c.id == chat)).map(|c| c.model.clone()).unwrap_or_default();
        if let Some(why) = told::nearly(&model, self.used_of(&model)).filter(|_| !clicked) {
            return self.done_over(id, Why::Said(why), window, cx);
        }
        let before = there.map_or(0, |c| c.messages.len());
        self.parts.done.count += 1;
        let mends = self.chief_used(&chat);
        let run = Run { number: self.parts.done.count, chat: chat.clone(), model, before, took: Worked::default(), again: false, asked: false, ended: false };
        self.parts.done.runs.insert(id.into(), run);
        if let Some(w) = self.parts.done.work_mut(id) {
            (w.step, w.mends) = (Step::Repairs, Some(mends));
            w.why.clear();
            w.send();
        }
        self.parts.done.own = true;
        let sent = self.send_to(&chat, told::repair(&w), window, cx);
        self.parts.done.own = false;
        match sent {
            Ok(()) => self.done_save(window, cx),
            Err(why) => self.done_over(id, Why::Said(why), window, cx),
        }
    }

    /// A checker asks something. If it may run things, the person answers; if not, it was told to ask nothing.
    fn done_asks(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        let hint = self.parts.done.hint.as_ref().is_some_and(|h| h.chat == chat);
        let id = self.parts.done.checked_by(chat);
        if !hint && id.is_none() {
            return;
        }
        let runs = id.as_ref().and_then(|id| self.parts.done.work(id)).is_some_and(|w| w.runs);
        let asks: Vec<_> = self.questions().filter(|(known, _)| known.id == chat).map(|(_, ask)| ask.clone()).collect();
        for ask in asks.iter().filter(|ask| !runs || ask.kind != crate::omp::Kind::Approval) {
            self.answer(ask, None, cx);
            self.parts.done.runs.values_mut().filter(|run| run.chat == chat).for_each(|run| run.asked = true);
        }
        if let Some(id) = id.filter(|_| self.questions().any(|(known, _)| known.id == chat)) {
            self.parts.done.folds.remove(&id);
            self.done_notice(&id, News::Asks, "The check asks whether it may run something.", window, cx);
        }
    }

    /// Tells the person outside of the window, if they want that and do not look.
    fn done_notice(&self, id: &str, news: News, words: &str, window: &Window, cx: &App) {
        let swarm = self.board.find(id);
        let seen = if swarm.is_some() { window.is_window_active() && self.page == Page::Swarm } else { self.looks_at(id, window) };
        // A job tells of its chat itself.
        if wanted(news, seen, self.saved.notices) && !self.hushed(id) {
            self.notice(id, &self.done_title(id), words, vec![], cx);
        }
    }

    fn done_title(&self, id: &str) -> String {
        let title = match self.board.find(id) {
            Some(s) => s.goal.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim().chars().take(80).collect(),
            None => self.chats.iter().map(|c| &c.known).chain(&self.saved.chats).find(|c| c.id == id).map(|c| c.title.clone()).unwrap_or_default(),
        };
        if title.is_empty() { "New chat".into() } else { title }
    }

    /// Lets go of what is at work for it. A checker leaves the list, and the one who worked keeps its chat.
    fn done_let_go(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let checks = self.parts.done.work(id).is_some_and(|w| w.step == Step::Checks);
        if let Some(run) = self.parts.done.runs.remove(id).filter(|run| checks && !run.chat.is_empty()) {
            self.drop_chat(&run.chat, window, cx);
        }
    }

    /// It ends here, whatever was at work.
    fn done_over(&mut self, id: &str, why: Why, window: &mut Window, cx: &mut Context<Self>) {
        let tells = !matches!(why, Why::Stopped | Why::Spoke);
        self.done_ends(id, why, tells, window, cx);
    }

    fn done_ends(&mut self, id: &str, why: Why, tells: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.done_let_go(id, window, cx);
        self.done_mended(id);
        self.parts.done.folds.remove(id);
        let Some(w) = self.parts.done.work_mut(id) else { return };
        w.step = Step::Over;
        w.why = why.words(w);
        let words = format!("Checked: {}.", view::counted(w).iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(", "));
        let words = if w.lines.iter().all(|l| l.state == State::Open) { w.why.clone() } else { words };
        self.done_save(window, cx);
        if tells {
            self.done_tell(id, &words, window, cx);
        }
    }

    /// Tells the end everywhere: in the lists, on the phone, and outside of the window.
    fn done_tell(&mut self, id: &str, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (swarm, title) = (self.board.find(id).is_some(), self.done_title(id));
        let turn = self.parts.done.work(id).and_then(|w| w.turns.last().copied()).unwrap_or_default();
        self.note_checked(id, swarm, words, turn, window, cx);
        if swarm {
            self.ring_with(format!("team/{id}"), "", &title, News::Done, words, window, cx);
        } else {
            let seen = self.looks_at(id, window);
            if let Some(chat) = self.chat_mut(id) {
                chat.news = (!seen).then_some(News::Done);
            }
            self.ring_with(format!("chat/{id}"), id, &title, News::Done, words, window, cx);
        }
        self.done_notice(id, News::Done, words, window, cx);
    }

    /// Stops all of it: a check, or the answer to what was sent back.
    pub fn done_stop(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.parts.done.work(id).filter(|w| w.busy()) else { return };
        let repairs = w.step == Step::Repairs;
        self.done_over(id, Why::Stopped, window, cx);
        self.done_halt(id, repairs, window, cx);
    }

    /// Stops the answer that Luma asked for, once the work does not listen to it any more.
    fn done_halt(&mut self, id: &str, repairs: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self.done_worker(id).filter(|_| repairs) {
            self.stop(chat, window, cx);
        }
    }

    /// Takes the conditions away. The dialog still knows them the next time.
    fn done_forget(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.done_let_go(id, window, cx);
        self.parts.done.kept.now.works.retain(|w| w.id != id);
        self.done_save(window, cx);
    }

    /// Ends a repair that reached its limit, with all that a chief started for it. A chief may rest meanwhile.
    fn done_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mending = self.parts.done.kept.now.works.iter().filter(|w| matches!(w.step, Step::Repairs | Step::Waits) && w.mends.is_some());
        let mending: Vec<_> = mending.map(|w| (w.id.clone(), w.used, w.mends, w.most)).collect();
        for (id, used, mends, most) in mending {
            let Some(chat) = self.done_worker(&id) else { continue };
            let last = self.chats.iter().find(|c| c.known.id == chat && c.running()).and_then(|c| c.messages.last());
            let own = last.map_or(0, |m| told::spent(m.used()));
            if told::spent_on(used + own, mends, self.chief_used(&chat)).is_none_or(|used| used < most) {
                continue;
            }
            if let Some(w) = self.parts.done.work_mut(&id) {
                w.used += own;
            }
            self.done_over(&id, Why::Tokens, window, cx);
            self.chief_rests(&chat);
            for (one, _) in self.chief_at_work(&chat, 0) {
                self.chief_stop(&one, window, cx);
            }
            self.stop(chat, window, cx);
        }
    }

    /// Looks after what is at work, so that nothing goes on for ever.
    fn done_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(hint) = &mut self.parts.done.hint {
            let works = self.chats.iter().any(|c| c.known.id == hint.chat && c.running());
            if self.parts.done.form.is_none() || hint.took.until(Instant::now()) > LONGEST || !works && !hint.ended {
                let chat = hint.chat.clone();
                self.done_hint(&chat, false, window, cx);
            }
        }
        self.done_clear(window, cx);
        self.done_limits(window, cx);
        let busy: Vec<_> = self.parts.done.kept.now.works.iter().filter(|w| w.busy()).map(|w| (w.id.clone(), w.step == Step::Repairs, w.used, w.most)).collect();
        for (id, repairs, used, most) in busy {
            // Nothing may look as if it worked when nothing does.
            let Some(run) = self.parts.done.runs.get_mut(&id) else {
                self.done_over(&id, Why::Said(view::BROKE.into()), window, cx);
                continue;
            };
            let chat = self.chats.iter().find(|c| c.known.id == run.chat);
            let (working, asking) = (chat.is_some_and(Chat::running), chat.is_some_and(Chat::asking));
            if asking {
                run.took = Worked::default();
            }
            // It ended without a word, such as when its message could not be sent.
            let lost = !run.chat.is_empty() && !working && !run.ended;
            let (long, number) = (run.took.until(Instant::now()), run.number);
            let now = chat.and_then(|c| c.messages.last()).map_or(0, |m| told::spent(m.used()));
            if working && !repairs && used + now >= most {
                self.done_over(&id, Why::Tokens, window, cx);
            } else if long > if repairs { REPAIR } else { LONGEST } {
                let what = if repairs { "The repair" } else { "The check" };
                self.done_over(&id, Why::Said(format!("{what} took too long and was stopped.")), window, cx);
                self.done_halt(&id, repairs, window, cx);
            } else if lost && repairs {
                self.done_over(&id, Why::Failed, window, cx);
            } else if lost {
                run.ended = true;
                self.done_judge(&id, number, Value::Null, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::told::Work;
    use super::{Shelf, gone};
    use crate::saved::{Known, Saved};

    #[test]
    fn a_list_of_chats_that_is_lost_takes_no_conditions_with_it() {
        let work = |id: &str| Work { id: id.into(), ..Default::default() };
        let shelf = Shelf { works: vec![work("one"), work("two")], lines: vec![("three".into(), "It builds".into())], ..Default::default() };
        let mut saved = Saved::default();
        assert_eq!(gone(&shelf, &saved, |_| false), Vec::<String>::new());
        saved.chats.push(Known { id: "one".into(), ..Default::default() });
        assert_eq!(gone(&shelf, &saved, |id| id == "two"), ["three"]);
    }
}
