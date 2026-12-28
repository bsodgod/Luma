//! The conditions over the message box and on the page of a swarm, the dialog they are written in, and a phone's part.

use super::told::{self, State, Step, Work};
use super::{Chosen, FEATURE, Hint, Luma};
use crate::chat::start::Start;
use crate::chat::{Chat, End, mild};
use crate::check::{NOBODY, Other, Paid, Pick, Worked, by, keyed_link, label, name, other_maker, usable};
use crate::dialog::{body, foot, once, put_back};
use crate::look::*;
use crate::menu::Rows;
use crate::omp::Mode;
use crate::phone::Back;
use crate::squad::{Phase, Squad};
use crate::{Page, board};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};

pub const BROKE: &str = "The check ended before it was finished.";
const SIGN: &str = "icons/target.svg";
const RUNS: [(bool, &str); 2] = [(false, "Only look"), (true, "Ask to run")];
const REPAIRS: [(u32, &str); 4] = [(0, "Never"), (1, "Once"), (3, "3 times"), (5, "5 times")];
const TOKENS: [(u64, &str); 3] = [(100_000, "100k"), (300_000, "300k"), (1_000_000, "1M")];

/// The dialog, while it is open.
pub struct Form {
    /// The chat or the swarm it is for.
    pub id: String,
    lines: Entity<TextareaState>,
    /// What stood in it when it opened.
    was: String,
    chosen: Chosen,
    /// Why no model wrote conditions.
    why: Option<SharedString>,
    _typing: Subscription,
}

impl Form {
    pub fn typed(&self, cx: &App) -> bool {
        self.lines.read(cx).value() != self.was
    }
}

/// "2 met, 1 missing, 1 not shown", each with its color.
pub fn counted(w: &Work) -> Vec<(String, u32)> {
    let all = [(State::Met, "met", GOOD), (State::Missing, "missing", BAD), (State::Unclear, "not shown", WAIT), (State::Open, "not checked", DIM)];
    all.into_iter().map(|(state, word, color)| (w.count(state), word, color)).filter(|a| a.0 > 0).map(|(n, word, color)| (format!("{n} {word}"), color)).collect()
}

fn conditions(n: usize) -> String {
    format!("{n} condition{}", if n == 1 { "" } else { "s" })
}

/// A condition with what the last check said about it.
fn line(l: &told::Line, checked: bool) -> Div {
    let (word, color) = match l.state {
        State::Open => ("Not checked", DIM),
        State::Met => ("Met", GOOD),
        State::Missing => ("Missing", BAD),
        State::Unclear => ("Not shown", WAIT),
    };
    let sign = if checked {
        div().flex_none().w(px(68.)).pt(px(1.)).text_size(px(12.)).text_color(rgb(color)).child(word)
    } else {
        div().flex_none().w(px(14.)).h(px(20.)).flex().items_center().justify_center().child(div().size(px(7.)).rounded_full().border_1().border_color(rgb(DIM)))
    };
    let words = col().flex_1().min_w_0().child(div().text_size(px(12.5)).when(l.state == State::Met, |d| d.text_color(rgb(SOFT))).child(l.text.clone()));
    row().items_start().w_full().gap_2().child(sign).child(words.children((!l.proof.is_empty()).then(|| small().text_size(px(12.)).child(l.proof.clone()))))
}

/// The last thing a chat was told is done, and nothing else waits. One that plans first has done nothing of it yet.
fn rests(chat: &Chat) -> bool {
    !chat.running() && !chat.unsent() && !chat.known.plans
}

/// Something will be there to check, or is.
fn fits(s: &Squad) -> bool {
    !matches!(s.phase, Phase::Failed | Phase::Cancelled)
}

impl Luma {
    pub(super) fn done_ask_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // On the page of a swarm, and in the chats of its models, that is about the swarm.
        let shown = self.board.shown.as_deref().filter(|_| self.page == Page::Swarm);
        let swarm = shown.or(self.chat().and_then(|c| board::place(&c.known.swarm)).map(|p| p.0)).and_then(|id| self.board.find(id));
        match swarm {
            Some(s) if fits(s) => self.done_ask(s.id.clone(), window, cx),
            Some(_) => self.say("This swarm did not finish, so there is nothing to check.", window, cx),
            None if self.model().is_none() => self.say(self.no_model(), window, cx),
            None => self.done_ask(self.current.clone(), window, cx),
        }
    }

    pub(super) fn done_chat_rows(&self, chat: &str, rows: Rows) -> Rows {
        // Only what is said in a chat that is open can be checked.
        if self.current != chat {
            return rows;
        }
        let id = chat.to_string();
        rows.add("Work until…", move |this, window, cx| this.done_ask(id.clone(), window, cx))
    }

    pub(super) fn done_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.chat().filter(|c| c.known.own())?;
        // The strip over the box has what can be done with these.
        if self.done_for(&self.current).and_then(|id| self.parts.done.work(&id)).is_some_and(|w| w.step != Step::Over) {
            return None;
        }
        let button = Button::new("done").ghost().small().icon(Icon::empty().path(SIGN)).tooltip("Work until your conditions are met").accessibility_label("Work until…").disabled(self.model().is_none());
        Some(button.on_click(cx.listener(|this, _, window, cx| this.done_ask_here(window, cx))).into_any_element())
    }

    /// Over the message box: the conditions of this chat, and what is at work for others.
    pub(super) fn done_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let own = self.done_for(&self.current).and_then(|id| self.parts.done.work(&id));
        let others = self.parts.done.kept.now.works.iter().filter(|w| w.busy() && own.is_none_or(|own| own.id != w.id)).map(|w| self.done_elsewhere(w, cx)).collect::<Vec<_>>();
        let own = own.map(|w| self.done_state(w, cx));
        (own.is_some() || !others.is_empty()).then(|| col().w_full().children(own).children(others).into_any_element())
    }

    /// Something is at work for another chat or a swarm. It must not go on unseen.
    fn done_elsewhere(&self, w: &Work, cx: &mut Context<Self>) -> Div {
        let title = self.done_title(&w.id);
        let who = self.parts.done.runs.get(&w.id).map_or("", |run| name(&run.model));
        let (what, color) = match w.step {
            _ if self.done_waits(w) => ("Needs your answer:".into(), WAIT),
            Step::Checks => (format!("{who} checks"), SOFT),
            _ => (format!("{who} repairs"), SOFT),
        };
        let (open, stop) = (w.id.clone(), w.id.clone());
        let key = |what: &str| SharedString::from(format!("done-{what}-{}", w.id));
        row()
            .w_full()
            .min_h(px(28.))
            .gap_2()
            .child(Spinner::new().small().color(rgb(self.done_color(w)).into()))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(rgb(color)).child(format!("{what} “{title}”")))
            .child(button(key("open"), "Open").ghost().accessibility_label(format!("Open {title}")).on_click(cx.listener(move |this, _, window, cx| this.open_work(&open, window, cx))))
            .child(button(key("stop"), "Stop").ghost().accessibility_label(format!("Stop {title}")).on_click(cx.listener(move |this, _, window, cx| this.done_stop(&stop, window, cx))))
    }

    /// What is at work for it asks the person something.
    fn done_waits(&self, w: &Work) -> bool {
        self.parts.done.runs.get(&w.id).is_some_and(|run| self.questions().any(|(known, _)| known.id == run.chat))
    }

    pub(super) fn done_works_for(&self, id: &str) -> Option<u32> {
        let w = self.parts.done.work(id).filter(|w| w.busy())?;
        Some(if self.done_waits(w) { WAIT } else { self.done_color(w) })
    }

    fn done_color(&self, w: &Work) -> u32 {
        maker(self.parts.done.runs.get(&w.id).map_or(&w.by.model, |run| &run.model))
    }

    /// The round it is in. The next one begins with what goes back, or with the checker's chat.
    fn done_round(&self, w: &Work) -> u32 {
        let begins = w.step == Step::Checks && self.parts.done.runs.get(&w.id).is_some_and(|run| run.chat.is_empty());
        w.round + u32::from(w.step == Step::Repairs || begins)
    }

    /// Where a work stands, with its conditions.
    fn done_state(&self, w: &Work, cx: &mut Context<Self>) -> Div {
        let d = &self.parts.done;
        let run = d.runs.get(&w.id);
        let checked = matches!(w.step, Step::Over) && w.count(State::Open) < w.lines.len();
        let asks: Vec<_> = run.filter(|_| w.step == Step::Checks).map(|run| self.questions().filter(|(known, _)| known.id == run.chat).map(|(_, ask)| ask.clone()).collect()).unwrap_or_default();
        let open = d.folds.get(&w.id).copied().unwrap_or(w.step == Step::Over && !w.met());
        let who = run.map(|run| label(&run.model, self.how_paid(&run.model))).unwrap_or_default();
        let doing = run.and_then(|run| self.chats.iter().find(|c| c.known.id == run.chat)).map(Chat::activity).filter(|a| w.step == Step::Checks && !a.is_empty() && a != "Thinking");
        let round = if w.last > 1 { format!(", round {} of {}", self.done_round(w), w.last) } else { String::new() };
        let n = w.lines.len();
        let swarm = self.board.find(&w.id).is_some();
        let words = match w.step {
            Step::Waits => format!("{} to check when {} is done", conditions(n), if swarm { "the swarm" } else { "the answer" }),
            Step::Held => format!("{} not checked, because Luma was closed", conditions(n)),
            Step::Checks => format!("{who} checks {}{round}", conditions(n)),
            Step::Repairs => format!("{who} does what is missing{round}"),
            Step::Over if checked => String::new(),
            Step::Over => format!("{} not checked", conditions(n)),
        };
        let numbers = checked.then(|| row().gap_x_2().flex_wrap().children(counted(w).into_iter().map(|(text, color)| div().flex_none().text_color(rgb(color)).child(text))));
        let all = if checked { counted(w).into_iter().map(|p| p.0).collect::<Vec<_>>().join(", ") } else { words.clone() };
        let sign = match (w.busy(), w.met()) {
            (true, _) => Spinner::new().small().color(rgb(self.done_color(w)).into()).into_any_element(),
            (_, true) => Icon::empty().path("icons/circle-check.svg").small().text_color(rgb(GOOD)).into_any_element(),
            _ => Icon::empty().path(SIGN).small().text_color(rgb(SOFT)).into_any_element(),
        };
        let part = |text: String| div().min_w_0().truncate().child(text);
        let said = row().flex_1().min_w_0().gap_1().text_size(px(12.5)).children((!words.is_empty()).then(|| part(words))).children(numbers).children(doing.map(|d| part(d).text_color(rgb(DIM))));
        let id = w.id.clone();
        let fold = keyed_link(SharedString::from(format!("done-fold-{id}")), all).flex_1().text_color(rgb(TEXT)).child(sign).child(said).child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(rgb(DIM)));
        let fold = fold.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            this.parts.done.folds.insert(id.clone(), !open);
            // Or the next words typed would go nowhere.
            if matches!(event, ClickEvent::Mouse(_)) && this.page == Page::Chat {
                this.input.update(cx, |input, cx| input.focus(window, cx));
            }
            cx.notify();
        }));
        let head = row().w_full().min_h(px(28.)).gap_1().child(fold).children(self.done_deeds(w, cx));
        let any = w.lines.iter().any(|l| l.state != State::Open);
        let lines = open.then(|| col().w_full().gap(px(6.)).pt_1().pb_2().children(w.lines.iter().map(|l| line(l, any))));
        let why = (!w.why.is_empty()).then(|| small().pb_2().text_size(px(12.)).child(w.why.clone()));
        let asks = (!asks.is_empty()).then(|| col().w_full().pb_2().gap_1().children(self.first_ask(&asks, (Room::now().page - 60.).min(700.), cx)));
        col().w_full().child(head).children(asks).children(why).children(lines)
    }

    /// What the person can do about a work now.
    fn done_deeds(&self, w: &Work, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let key = |what: &str| SharedString::from(format!("done-{what}-{}", w.id));
        let drop = Button::new(key("drop")).ghost().small().icon(IconName::Close).tooltip("Take the conditions away").accessibility_label("Take the conditions away").on_click(on_work(&w.id, Self::done_forget, cx));
        let edit = || button(key("edit"), "Change").ghost();
        match w.step {
            Step::Checks | Step::Repairs => vec![button(key("stop"), "Stop").ghost().accessibility_label(if w.step == Step::Checks { "Stop the check" } else { "Stop the repair" }).on_click(on_work(&w.id, Self::done_stop, cx)).into_any_element()],
            Step::Waits => vec![edit().on_click(on_work(&w.id, |this, id, window, cx| this.done_ask(id.into(), window, cx), cx)).into_any_element(), drop.into_any_element()],
            Step::Held => vec![button(key("go"), if self.done_plans(&w.id) { "Check when done" } else { "Check now" }).ghost().on_click(on_work(&w.id, Self::done_go, cx)).into_any_element(), drop.into_any_element()],
            Step::Over => {
                let repair = (w.count(State::Missing) > 0).then(|| button(key("repair"), "Repair").outline().tooltip("Sends back what is missing, once").on_click(on_work(&w.id, Self::done_send_back, cx)).into_any_element());
                let again = button(key("go"), if self.done_plans(&w.id) { "Check when done" } else if w.count(State::Open) < w.lines.len() { "Check again" } else { "Check now" }).ghost().on_click(on_work(&w.id, Self::done_go, cx)).into_any_element();
                repair.into_iter().chain([again, drop.into_any_element()]).collect()
            }
        }
    }

    /// The person wants it checked now, or once the answer at work is there.
    fn done_go(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.parts.done.work(id).filter(|w| !w.busy()) else { return };
        let Some(made) = self.done_given(w).map(|given| given.made) else { return self.say("This chat is still being opened. Try it again in a moment.", window, cx) };
        if self.done_same(w, &made).is_none() {
            // The person looks at who does it, and what that costs, before anything is sent.
            let why = format!("{} cannot check this as before. See who does it now.", name(&w.by.model));
            self.done_ask(id.into(), window, cx);
            return self.done_unhinted(&why, cx);
        }
        let turns = if self.current == id { self.last_turn().into_iter().collect() } else { self.done_turns(id) };
        let waits = !self.done_rests(id);
        let Some(w) = self.parts.done.work_mut(id) else { return };
        w.turns.extend(turns);
        w.turns.sort_unstable();
        w.turns.dedup();
        w.anew();
        w.why.clear();
        if waits {
            w.step = Step::Waits;
            return self.done_save(window, cx);
        }
        self.done_check(id, true, window, cx);
    }

    /// Its chat only shows a plan for now.
    pub(super) fn done_plans(&self, id: &str) -> bool {
        self.chats.iter().any(|c| c.known.id == id && c.known.plans)
    }

    fn done_send_back(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.done_plans(id) {
            return self.say("Plan first is on in this chat, so it would only make a plan.", window, cx);
        }
        if !self.done_rests(id) {
            return self.say("The answer at work has to end first.", window, cx);
        }
        let Some(w) = self.parts.done.work_mut(id).filter(|w| w.step == Step::Over && w.count(State::Missing) > 0) else { return };
        w.once_more();
        self.done_repair(id, true, window, cx);
    }

    /// Nothing is at work in the chat, or the swarm is over. One that waits goes on later.
    fn done_rests(&self, id: &str) -> bool {
        let chat = self.done_worker(id);
        self.board.find(id).is_none_or(Squad::over) && self.chats.iter().find(|c| Some(&c.known.id) == chat.as_ref()).is_none_or(rests)
    }

    /// On the page of a swarm.
    pub(super) fn done_on_swarm(&self, s: &Squad, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(w) = self.parts.done.work(&s.id) {
            return Some(panel().max_w(px(780.)).px_3().py_1().child(self.done_state(w, cx)).into_any_element());
        }
        let id = s.id.clone();
        (fits(s) && s.alone.is_none()).then(|| row().child(button("done-when", "Done when…").outline().icon(Icon::empty().path(SIGN)).on_click(cx.listener(move |this, _, window, cx| this.done_ask(id.clone(), window, cx)))).into_any_element())
    }

    /// The model that gets the next message.
    fn done_writer(&self, id: &str) -> String {
        self.board.find(id).map(|s| s.lead.model.clone()).or_else(|| self.model()).unwrap_or_default()
    }

    /// The model that works, whose maker checks nothing of its own. The next message may go to another one than the last.
    fn done_made(&self, id: &str, cx: &App) -> String {
        let chat = self.chats.iter().find(|c| c.known.id == id).filter(|c| c.running() || self.done_now(id, cx));
        chat.and_then(|c| Some(by(c, c.messages.last()?))).unwrap_or_else(|| self.done_writer(id))
    }

    /// Opens the dialog, with what was there the last time.
    fn done_ask(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.done.work(&id).is_some_and(Work::busy) {
            return self.say("It is being checked now. Stop that first.", window, cx);
        }
        // One for a dialog that was closed just now would write into this one.
        if let Some(hint) = self.parts.done.hint.take() {
            self.drop_chat(&hint.chat, window, cx);
        }
        let done = &mut self.parts.done;
        done.left.extend(done.form.take());
        if let Some(form) = put_back(&mut done.left, |form| form.typed(cx), |form| form.id == id) {
            form.lines.update(cx, |lines, cx| lines.focus(window, cx));
            self.parts.done.form = Some(Form { why: None, ..form });
            return cx.notify();
        }
        let shelf = &self.parts.done.kept.now;
        let (mut chosen, before) = match self.parts.done.work(&id) {
            Some(w) => (Chosen { model: w.by.model.clone(), repairs: w.repairs, most: w.most, runs: w.runs }, w.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")),
            None => (shelf.last.clone().unwrap_or_default(), shelf.lines.iter().find(|l| l.0 == id).map(|l| l.1.clone()).unwrap_or_default()),
        };
        let (s, made) = (&self.state.snapshot, self.done_made(&id, cx));
        // The one used last, unless that costs more than another.
        let first = other_maker(s, &made).into_iter().next();
        let who = usable(s, &chosen.model, &made).filter(|o| first.as_ref().is_none_or(|first| o.paid <= first.paid)).or(first);
        chosen.model = who.map(|o| o.model).unwrap_or_default();
        let lines = cx.new(|cx| TextareaState::new(window, cx).placeholder("The tests pass\nThe README says how to start it").auto_grow(3, 8));
        lines.update(cx, |lines, cx| {
            lines.set_value(before.clone(), window, cx);
            lines.focus(window, cx);
        });
        let _typing = cx.subscribe(&lines, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        self.parts.done.form = Some(Form { id, lines, was: before, chosen, why: None, _typing });
        cx.notify();
    }

    /// An answer is there that can be checked right away. With words in the box the person is about to say more.
    fn done_now(&self, id: &str, cx: &App) -> bool {
        match self.board.find(id) {
            Some(s) => s.phase == Phase::Done && self.done_rests(id),
            None => {
                let there = self.chat().filter(|c| c.known.id == id && rests(c)).is_some_and(|c| c.messages.last().is_some_and(|m| m.end == End::Done));
                there && self.last_turn().is_some() && self.input.read(cx).value().trim().is_empty()
            }
        }
    }

    fn done_set(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.parts.done.form.take() else { return };
        let text = form.lines.read(cx).value().to_string();
        cx.notify();
        if self.page == Page::Chat {
            self.input.update(cx, |input, cx| input.focus(window, cx));
        }
        // They are kept without keys, like all that is said.
        self.ask_checks(json!({ "op": "check_over", "turns": [], "text": text }), window, cx, move |this, over, window, cx| match over["text"].as_str() {
            Some(text) => this.done_put(form.id, text.into(), form.chosen, window, cx),
            None => {
                let done = &mut this.parts.done;
                if done.form.is_some() {
                    done.left.push(form);
                } else {
                    done.form = Some(form);
                }
                this.done_unhinted("Nothing can be checked, because messages are not saved now.", cx);
            }
        });
    }

    /// Sets the conditions of a chat or a swarm, in place of those it had.
    fn done_put(&mut self, id: String, text: String, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        let lines = told::conditions(&text);
        if lines.is_empty() || chosen.model.is_empty() {
            return;
        }
        // While the dialog was open, a check of the old ones may have begun.
        self.done_let_go(&id, window, cx);
        self.parts.done.left.retain(|form| form.id != id);
        let now = self.done_now(&id, cx);
        // An answer that was stopped or failed goes on with the next message, so its own message is a part of the goal.
        let goes_on = |c: &Chat| now || c.messages.last().is_some_and(|m| m.end != End::Done);
        let since = self.chats.iter().find(|c| c.known.id == id).map_or(0, |c| if goes_on(c) { told::began(c.messages.iter().map(|m| m.prompt.as_ref())) } else { c.messages.len() });
        let partly = self.chats.iter().find(|c| c.known.id == id).is_none_or(|c| !c.whole());
        let turns = if self.current == id { self.turns_from(since) } else { self.done_turns(&id) };
        self.let_check(&chosen.model, window, cx);
        let by = Pick { model: chosen.model.clone(), paid: self.how_paid(&chosen.model) };
        let mut work = Work { id: id.clone(), lines, by, runs: chosen.runs, repairs: chosen.repairs, most: chosen.most, since, partly, turns, step: Step::Waits, ..Work::default() };
        work.anew();
        let shelf = &mut self.parts.done.kept.now;
        shelf.last = Some(chosen);
        shelf.lines.retain(|l| l.0 != id);
        shelf.lines.insert(0, (id.clone(), text));
        shelf.lines.truncate(super::KEPT);
        shelf.works.retain(|w| w.id != id);
        shelf.works.push(work);
        self.parts.done.folds.remove(&id);
        self.done_save(window, cx);
        if now {
            self.done_check(&id, true, window, cx);
        }
    }

    pub(super) fn done_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.parts.done.form.as_ref()?;
        let swarm = self.board.find(&form.id).is_some();
        let (chosen, made, writes) = (&form.chosen, self.done_made(&form.id, cx), self.done_writer(&form.id));
        let text = form.lines.read(cx).value();
        let too_much = told::too_much(&text);
        let ready = !told::conditions(&text).is_empty() && too_much.is_none() && !chosen.model.is_empty();
        let hint = self.parts.done.hint.is_some();
        let writer = label(&writes, self.how_paid(&writes));
        let suggest = button("done-suggest", "Suggest").ghost().icon(Icon::empty().path("icons/list-checks.svg")).disabled(hint || writes.is_empty()).tooltip(format!("{writer} writes them")).on_click(cx.listener(|this, _, window, cx| this.done_suggest(window, cx)));
        let by_whom = hint.then(|| row().min_w_0().gap_2().child(Spinner::new().xsmall().color(rgb(maker(&writes)).into())).child(small().min_w_0().truncate().child(format!("{writer} writes them"))));
        let lines = field("Conditions, one on each line", Textarea::new(&form.lines).bg(rgb(INSET))).child(row().min_w_0().gap_2().ml(px(-9.)).child(suggest).children(by_whom)).children(too_much.map(|why| small().text_color(rgb(WAIT)).child(why))).children(form.why.clone().map(|why| small().child(why)));
        let who = match chosen.model.as_str() {
            "" => small().child(NOBODY).into_any_element(),
            model => self.done_checkers(&made, model, cx).into_any_element(),
        };
        let choice = |words: &'static str, control: AnyElement| row().flex_wrap().justify_between().gap_x_3().gap_y_1().child(div().text_size(px(12.5)).child(words)).child(control);
        let runs = one_of("done-runs", RUNS, chosen.runs, |c, on| c.runs = on, cx);
        let repairs = one_of("done-repairs", REPAIRS, chosen.repairs, |c, n| c.repairs = n, cx);
        let tokens = one_of("done-tokens", TOKENS, chosen.most, |c, n| c.most = n, cx);
        let choices = col().gap_3().child(choice("Checked by", who)).child(choice("The check may", runs)).child(choice("Send back what is missing", repairs)).child(choice("Tokens for all of that, at most", tokens));
        let sends = (!chosen.model.is_empty() && !self.may_check(&chosen.model)).then(|| format!("This sends the goal, the conditions and what was run to {}. The model can also read the files of this folder and what was said about it before.", self.seller(&chosen.model)));
        let paid = match self.how_paid(&chosen.model) {
            _ if chosen.model.is_empty() => None,
            Paid::Plan => None,
            Paid::Unknown => Some("Luma cannot tell how the account that checks is paid, so it may cost money.".into()),
            Paid::ByUse => Some("The account that checks is paid by use (API key), so it costs money.".into()),
        };
        let repairs_cost = (chosen.repairs > 0 && self.how_paid(&made) == Paid::ByUse).then(|| format!("What is sent back goes to {}. That is paid by use (API key) too.", name(&made)));
        let notes: Vec<_> = [sends, paid, repairs_cost].into_iter().flatten().map(|t| small().child(t)).collect();
        let body = body("done-form").child(lines).child(choices).when(!notes.is_empty(), |d| d.child(col().gap_1().children(notes)));
        let yes = button("done-yes", if self.done_now(&form.id, cx) { "Check now" } else { "Check when done" }).primary().disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.done_set(window, cx)));
        // It can be opened from every page, so it says which chat it is about.
        let about = if self.page == Page::Chat { String::new() } else { self.done_title(&form.id) };
        let cancel = button("close-dialog", "Cancel").outline().on_click(once(cx, |this, _, cx| {
            this.parts.done.form = None;
            cx.notify();
        }));
        Some(self.modal(500., if swarm { "Done when…" } else { "Work until…" }, about, body, foot().justify_end().child(cancel).child(yes), cx))
    }

    fn done_choose(&mut self, choose: impl FnOnce(&mut Chosen), cx: &mut Context<Self>) {
        if let Some(form) = &mut self.parts.done.form {
            choose(&mut form.chosen);
        }
        cx.notify();
    }

    /// The models of other makers, plans first.
    fn done_checkers(&self, made: &str, now: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut others: Vec<_> = other_maker(&self.state.snapshot, made).into_iter().take(12).collect();
        if !others.iter().any(|o| o.model == now) {
            others.insert(0, Other { model: now.into(), paid: self.how_paid(now) });
        }
        let (view, now) = (cx.entity(), now.to_string());
        let face = made_name(&now, &label(&now, self.how_paid(&now)));
        Button::new("done-by").outline().small().h(px(24.)).px(px(9.)).child(face).dropdown_caret(true).accessibility_label(format!("Checked by {}", name(&now))).dropdown_menu(move |menu: PopupMenu, _, _| {
            others.iter().fold(menu.min_w(px(200.)), |menu, other| {
                let (view, model, words) = (view.clone(), other.model.clone(), crate::cyber::with(label(&other.model, other.paid), &other.model));
                let line = PopupMenuItem::element(move |_, _| made_name(&model, &words)).checked(other.model == now);
                let model = other.model.clone();
                menu.item(line.on_click(move |_, _, cx| view.update(cx, |this, cx| this.done_choose(|c| c.model = model.clone(), cx))))
            })
        })
    }

    /// Has the model that works write conditions. The person reads and changes them before they count.
    fn done_suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.parts.done.form.as_ref().map(|f| f.id.clone()) else { return };
        let (folder, goal) = match self.board.find(&id) {
            Some(s) => (s.project.clone(), s.goal.clone()),
            None => {
                let Some(chat) = self.chats.iter().find(|c| c.known.id == id) else { return };
                // What was refused is not said again by Luma.
                let said = chat.messages.iter().filter(|m| !m.refused.as_ref().is_some_and(super::Refused::stands)).map(|m| m.prompt.to_string());
                let said: Vec<_> = said.chain([self.input.read(cx).value().to_string()]).filter(|t| !t.trim().is_empty()).collect();
                (chat.known.project.clone(), told::goal(said[said.len().saturating_sub(3)..].iter().map(String::as_str)))
            }
        };
        if goal.is_empty() {
            return self.done_unhinted("Write in the message box what you want done. The conditions come from that.", cx);
        }
        if self.parts.done.refused.contains(&goal) {
            return self.done_unhinted("A model refused to write conditions for this.", cx);
        }
        let start = Start { folder, model: Some(self.done_writer(&id)), mode: Mode::Read, text: told::wish(&goal), title: "Conditions".into(), origin: FEATURE.id, hidden: true, bare: true, ..Default::default() };
        match self.start_chat(start, window, cx) {
            Ok(chat) => {
                self.parts.done.hint = Some(Hint { chat, goal, took: Worked::default(), ended: false });
                self.done_unhinted("", cx);
            }
            Err(why) => self.done_unhinted(&why, cx),
        }
    }

    /// Says under the conditions why nobody wrote some.
    fn done_unhinted(&mut self, why: &str, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.parts.done.form {
            form.why = (!why.is_empty()).then(|| why.to_string().into());
        }
        cx.notify();
    }

    pub(super) fn done_hinted(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hint) = &mut self.parts.done.hint else { return };
        hint.ended = true;
        let chat = hint.chat.clone();
        self.ask_checks(json!({ "op": "check_over", "turn": turn }), window, cx, move |this, over, window, cx| this.done_hint(&chat, over["refused"] == true, window, cx));
    }

    /// Its conditions go into the dialog, if that is still open.
    pub(super) fn done_hint(&mut self, chat: &str, refused: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hint) = self.parts.done.hint.take_if(|h| h.chat == chat) else { return };
        if refused {
            self.parts.done.refused.push(hint.goal);
        }
        let m = self.chats.iter().find(|c| c.known.id == chat).and_then(|c| c.messages.last());
        let lines = m.and_then(|m| told::wished(&m.reply).filter(|_| m.end == End::Done));
        let failed = m.and_then(|m| m.failure());
        self.drop_chat(chat, window, cx);
        let Some(lines) = lines else {
            let why = if refused { "The model refused to write any.".into() } else { failed.unwrap_or_else(|| "The model wrote no conditions.".into()) };
            return self.done_unhinted(&why, cx);
        };
        let Some(form) = &self.parts.done.form else { return };
        let before = form.lines.read(cx).value().trim().to_string();
        let all = [before, lines].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
        form.lines.update(cx, |input, cx| {
            input.set_value(all, window, cx);
            input.focus(window, cx);
        });
        self.done_unhinted("", cx);
    }

    /// What a phone shows: every work, the newest first.
    pub(super) fn done_told(&self, _: &str) -> Value {
        let state = |s: State| ["open", "met", "missing", "unclear"][s as usize];
        let one = |w: &Work| {
            let run = self.parts.done.runs.get(&w.id);
            json!({
                "id": w.id,
                "title": mild(&self.done_title(&w.id)),
                "swarm": self.board.find(&w.id).is_some(),
                "step": match w.step { Step::Waits => "waits", Step::Checks => "checks", Step::Repairs => "repairs", Step::Over => "over", Step::Held => "held" },
                "who": run.map(|run| label(&run.model, self.how_paid(&run.model))),
                "color": format!("#{:06x}", self.done_color(w)),
                "round": self.done_round(w),
                "last": w.last,
                "why": mild(&w.why),
                "lines": w.lines.iter().map(|l| json!({ "text": mild(&l.text), "state": state(l.state), "proof": mild(&l.proof) })).collect::<Vec<_>>(),
            })
        };
        json!({ "works": self.parts.done.kept.now.works.iter().rev().map(one).collect::<Vec<_>>() })
    }

    /// A phone can stop a work, and nothing else.
    pub(super) fn done_act(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let id = with["id"].as_str().unwrap_or_default().to_string();
        match what {
            "stop" if self.parts.done.work(&id).is_some_and(Work::busy) => {
                self.done_stop(&id, window, cx);
                back.done(Ok(()));
            }
            "stop" => back.no("Nothing is at work for this any more."),
            _ => back.no("This is done on the PC."),
        }
    }
}

/// Does something with a work when it is clicked.
fn on_work(id: &str, act: fn(&mut Luma, &str, &mut Window, &mut Context<Luma>), cx: &mut Context<Luma>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let id = id.to_string();
    cx.listener(move |this, _, window, cx| act(this, &id, window, cx))
}

/// One out of a few, side by side.
fn one_of<T: Copy + PartialEq + 'static, const N: usize>(id: &'static str, all: [(T, &'static str); N], now: T, choose: fn(&mut Chosen, T), cx: &mut Context<Luma>) -> AnyElement {
    let parts = all.into_iter().enumerate().map(|(i, (value, word))| {
        keyed(part((id, i), word, value == now)).on_click(cx.listener(move |this, _, _, cx| this.done_choose(|c| choose(c, value), cx)))
    });
    segment().children(parts).into_any_element()
}

fn made_name(model: &str, words: &str) -> Div {
    made(model, div().max_w(px(240.)).truncate().child(words.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{State, Work, conditions, counted, told};

    #[test]
    fn a_work_is_told_in_a_few_words() {
        let mut w = Work { lines: told::conditions("a\nb\nc\nd"), ..Work::default() };
        let words = |w: &Work| counted(w).into_iter().map(|p| p.0).collect::<Vec<_>>().join(", ");
        assert_eq!(words(&w), "4 not checked");
        (w.lines[0].state, w.lines[1].state, w.lines[2].state, w.lines[3].state) = (State::Missing, State::Met, State::Unclear, State::Met);
        assert_eq!((words(&w), w.met()), ("2 met, 1 missing, 1 not shown".into(), false));
        assert_eq!((conditions(1), conditions(2)), ("1 condition".into(), "2 conditions".into()));
    }
}
