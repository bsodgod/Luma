//! The plan of a swarm before its agents start: its cards, what the person changes in them, and asking the lead for
//! another one. `squad/plan.rs` decides, this shows it.

use super::draft::Sheet;
use super::{first_line, pick, wait};
use crate::Luma;
use crate::dialog::{body, foot, once, put_back};
use crate::features::{BARE, Feature};
use crate::keep::Kept;
use crate::look::*;
use crate::squad::{MOST, Member, SIZES, Squad, Way, Wish};
use crate::usage::{Left, sign};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};

pub const FEATURE: Feature = Feature {
    id: "plan",
    beat: Some(Luma::fit_plans),
    dialog: Some((Luma::plan_dialog, |this| this.board.plan.close())),
    loses: Some(Luma::swarm_texts),
    ..BARE
};

/// From this many agents on a swarm shows its plan first, unless the person chose otherwise.
const MANY: usize = 4;
/// How narrow a card gets and how wide, and what is between two of them.
const CARD: (f32, f32) = (220., 340.);
const GAP: f32 = 10.;
/// What stands between two steps.
const BETWEEN: f32 = 24.;
const GONE: &str = "The swarm has moved on meanwhile.";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Chosen {
    show_first: Option<bool>,
    /// The next swarm works in a separate copy of the folder.
    apart: bool,
}

/// What this remembers.
pub struct Plan {
    chosen: Kept<Chosen>,
    open: Option<Open>,
    /// An agent that was taken out, and the plan with it: the swarm, its title, and what `draft` was after that.
    out: Option<(String, String, u32, Vec<Member>)>,
    title: Entity<InputState>,
    task: Entity<TextareaState>,
    but: Entity<TextareaState>,
    again: Sheet,
    /// What the fields for an agent are about, and what was left in them for others.
    agent: Option<Written>,
    left: Vec<Written>,
    _typing: [Subscription; 3],
}

/// An agent as the person changes it, in a dialog that may be closed meanwhile.
#[derive(Clone, Default)]
struct Written {
    swarm: String,
    new: bool,
    /// The plan it was opened in. In another one the places of the agents mean others.
    draft: u32,
    was: Wish,
    now: Wish,
}

impl Written {
    fn changed(&self) -> bool {
        let whole = |w: &Wish| (w.title.trim().to_string(), w.task.trim().to_string(), w.route.clone(), w.after.clone());
        whole(&self.was) != whole(&self.now) && !(self.now.title.trim().is_empty() && self.now.task.trim().is_empty())
    }

    /// Whether it is about the same agent. Its place may be another one by now, but not what it is for.
    fn same(&self, other: &Self) -> bool {
        self.swarm == other.swarm && self.new == other.new && self.was.title == other.was.title && self.was.task == other.was.task
    }

    /// What this one goes on from, of what was left.
    fn taken_up(mut self, left: &mut Vec<Self>) -> Self {
        if let Some(old) = put_back(left, Self::changed, |old| old.same(&self)) {
            let after = if old.draft == self.draft { old.now.after } else { self.was.after.clone() };
            self.now = Wish { after, ..old.now };
        }
        self
    }
}

/// The dialog that is open, for the swarm of this ID.
enum Open {
    /// An agent, by its place or a new one, with its route and those it waits for.
    Agent(String, Option<usize>, String, Vec<usize>),
    /// What should be different.
    Again(String),
}

impl Plan {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Two to five words"));
        let task = cx.new(|cx| TextareaState::new(window, cx).placeholder("All it needs to know. It sees only this, the goal, and what those it waits for came to.").auto_grow(5, 12));
        let but = cx.new(|cx| TextareaState::new(window, cx).placeholder("Fewer agents, and leave the tests to me.").auto_grow(3, 10));
        // The button under each needs words in it.
        let _typing = [
            cx.subscribe(&title, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }),
            cx.subscribe(&task, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }),
            cx.subscribe(&but, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }),
        ];
        Self { chosen: Kept::load("plan"), open: None, out: None, title, task, but, again: Sheet::default(), agent: None, left: vec![], _typing }
    }

    /// Whether a swarm of this size shows its plan first.
    pub fn first(&self, size: usize) -> bool {
        self.chosen.now.show_first.unwrap_or(size >= MANY)
    }

    pub fn apart(&self) -> bool {
        self.chosen.now.apart
    }

    /// The sizes for which it does.
    pub fn sizes(&self) -> Vec<usize> {
        SIZES.into_iter().filter(|n| self.first(*n)).collect()
    }

    /// What was written stays for the next time.
    pub fn close(&mut self) {
        if let (Some(Open::Agent(_, _, route, after)), Some(written)) = (self.open.take(), &mut self.agent) {
            (written.now.route, written.now.after) = (route, after);
        }
    }

    /// It is in the plan, or the person threw it away.
    fn done(&mut self) {
        (self.open, self.agent) = (None, None);
    }

    /// What the fields for an agent hold now.
    fn written(&self, cx: &App) -> Option<Written> {
        let mut written = self.agent.clone()?;
        (written.now.title, written.now.task) = (self.title.read(cx).value().to_string(), self.task.read(cx).value().to_string());
        if let Some(Open::Agent(_, _, route, after)) = &self.open {
            (written.now.route, written.now.after) = (route.clone(), after.clone());
        }
        Some(written)
    }

    pub(super) fn typed(&self, cx: &App, there: impl Fn(&str) -> bool) -> bool {
        self.again.typed(&self.but.read(cx).value(), &there) || self.written(cx).iter().chain(&self.left).any(|w| w.changed() && there(&w.swarm))
    }
}

/// How many cards of each step stand side by side, if all steps do too, in as few lines as there is room for. None if
/// there is none for that.
fn abreast(steps: &[usize], places: usize) -> Option<Vec<usize>> {
    let most = steps.iter().copied().max()?;
    (1..=most).map(|lines| steps.iter().map(|n| n.div_ceil(lines)).collect::<Vec<_>>()).find(|all| all.iter().sum::<usize>() <= places)
}

/// How many cards fit in this width, with `lost` of it for what is between the steps.
fn places(wide: f32, lost: f32) -> usize {
    (((wide - lost + GAP) / (CARD.0 + GAP)) as usize).max(1)
}

/// "1 agent", "7 agents".
pub(super) fn agents(n: usize) -> String {
    if n == 1 { "1 agent".into() } else { format!("{n} agents") }
}

/// Up to three titles, or two and how many more.
pub fn quoted(names: &[&str]) -> String {
    let shown = if names.len() > 3 { 2 } else { names.len() };
    let mut all: Vec<_> = names[..shown].iter().map(|n| format!("\u{201c}{n}\u{201d}")).collect();
    if shown < names.len() {
        all.push(format!("{} more", names.len() - shown));
    }
    wait::list(&all)
}

/// Those an agent waits for, by title.
pub(super) fn after<'a>(s: &'a Squad, m: &Member) -> Vec<&'a str> {
    m.after.iter().filter_map(|n| s.agents.get(*n)).map(|a| a.title.as_str()).collect()
}

/// What a swarm says that waits for the person to see its plan.
pub(super) fn ready(s: &Squad) -> String {
    // The lead was asked for another one, and there is none.
    let which = if s.error.is_some() { "The plan from before is still there" } else { "The plan is ready" };
    format!("{which}: {}. Nothing runs until you start it.", agents(s.agents.len()))
}

/// What is said under such a plan. What keeps it from starting goes before `note`, unless its folder is gone.
pub(super) fn under(s: &Squad, note: &str, gone: bool) -> String {
    let missing = missing(s);
    if gone || missing.is_empty() { note.into() } else { missing }
}

/// What keeps such a plan from being started, or nothing.
pub(super) fn missing(s: &Squad) -> String {
    match s.agents.iter().filter(|a| a.model.is_empty()).count() {
        0 => String::new(),
        1 => "One agent has no model now. Pick another route for it.".into(),
        n => format!("{n} agents have no model now. Pick another route for them."),
    }
}

/// What one account has to do for a swarm.
pub struct Share {
    /// One of its models, for the color.
    pub model: String,
    pub name: String,
    pub answers: usize,
    pub left: Option<Left>,
    pub paid: &'static str,
}

impl Luma {
    /// A model that a route lost or got since shows on the cards.
    fn fit_plans(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Before the first state came no route has a model.
        if !self.loaded || !self.board.all.iter().any(Squad::shows_plan) {
            return;
        }
        let ways = self.ready_ways();
        let new: Vec<_> = self.board.all.iter_mut().filter(|s| s.shows_plan()).filter_map(|s| s.fit(&ways).then(|| s.id.clone())).collect();
        for id in new {
            self.plan_changed(&id, window, cx);
        }
    }

    fn plan_changed(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_squad(id, window, cx);
        self.mix_squads();
        cx.notify();
    }

    /// The swarm, if its plan still waits for the person.
    fn with_plan(&mut self, id: &str) -> Result<&mut Squad, String> {
        self.board.all.iter_mut().find(|s| s.id == id && s.shows_plan()).ok_or(GONE.into())
    }

    pub(super) fn put_in_plan(&mut self, id: &str, at: Option<usize>, wish: Wish, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let ways = self.ready_ways();
        self.with_plan(id)?.put_agent(at, wish, &ways)?;
        self.plan_changed(id, window, cx);
        Ok(())
    }

    fn drop_from_plan(&mut self, id: &str, i: usize, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let s = self.with_plan(id)?;
        let title = s.agents.get(i).map(|a| a.title.clone()).unwrap_or_default();
        let before = s.drop_agent(i).ok_or("A swarm needs at least one agent.")?;
        let draft = s.draft;
        self.board.plan.out = Some((id.into(), title, draft, before));
        self.plan_changed(id, window, cx);
        Ok(())
    }

    /// Has the lead make another plan, by what the person says about this one.
    pub(super) fn plan_again(&mut self, id: &str, but: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if but.trim().is_empty() {
            return Err("Say what should be different.".into());
        }
        let s = self.with_plan(id)?;
        if !crate::folders::there(s.place()) {
            return Err("Its folder is gone.".into());
        }
        s.plan_again(but.trim().into());
        self.board.plan.close();
        self.drop_notice(id, cx);
        self.go_on(id, window, cx);
        Ok(())
    }

    /// Who gives how many answers in a swarm, and what is left of each plan.
    pub(super) fn plan_shares(&self, s: &Squad) -> Vec<Share> {
        let snapshot = &self.state.snapshot;
        let share = |(account, answers, models): (&str, usize, Vec<&str>)| Share {
            model: models[0].into(),
            name: wait::seller(snapshot, models[0]),
            answers,
            // Some plans have a limit of its own for a model, and the tightest one decides.
            left: models.iter().filter_map(|m| snapshot.left_for(m)).min_by_key(|l| l.pct),
            paid: snapshot.paid(account),
        };
        s.answers().into_iter().map(share).collect()
    }

    /// The same in a line, for the bar of the plan.
    pub(super) fn plan_line(&self, s: &Squad) -> Option<Div> {
        let shares = Some(self.plan_shares(s)).filter(|all| s.shows_plan() && !all.is_empty())?;
        let all: usize = shares.iter().map(|a| a.answers).sum();
        let one = |a: Share| row().gap(px(6.)).child(dot(maker(&a.model))).child(small().text_color(rgb(SOFT)).child(format!("{} by {}", a.answers, a.name))).child(sign(a.left.as_ref(), a.paid));
        Some(row().flex_wrap().gap_x_4().gap_y_1().child(small().flex_none().child(format!("About {all} answers with the lead's at the end"))).children(shares.into_iter().map(one)))
    }

    pub(super) fn add_button(&self, s: &Squad, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = s.id.clone();
        let add = button("plan-add", "Add an agent").outline().on_click(once(cx, move |this, window, cx| this.edit_agent(&id, None, window, cx)));
        (s.shows_plan() && s.agents.len() < MOST).then(|| add.into_any_element())
    }

    /// The way back for the last agent that was taken out, until something else changes.
    pub(super) fn put_back_line(&self, s: &Squad, cx: &mut Context<Self>) -> Option<Div> {
        let (id, title, draft, _) = self.board.plan.out.as_ref()?;
        if *id != s.id || *draft != s.draft || !s.shows_plan() {
            return None;
        }
        let back = button("plan-put-back", "Put it back").ghost().on_click(once(cx, |this, window, cx| {
            let Some((id, _, draft, before)) = this.board.plan.out.take() else { return };
            if let Ok(s) = this.with_plan(&id)
                && s.draft == draft
            {
                s.put_back(before);
                this.plan_changed(&id, window, cx);
            }
        }));
        Some(row().flex_wrap().gap_x_2().child(say(format!("{} is out of the plan.", quoted(&[title]))).min_w_0()).child(back))
    }

    /// The cards of a plan. Those that wait for others stand right of them, or below where there is no room for that.
    pub(super) fn plan_cards(&self, s: &Squad, cx: &mut Context<Self>) -> Div {
        let (room, steps) = (Room::now(), s.steps());
        // The edges of the page, and those of the board in it.
        let edges = match room.window { ..=520. => 16., ..=760. => 20., _ => 44. };
        let wide = room.page - edges - 30.;
        let counts: Vec<_> = steps.iter().map(Vec::len).collect();
        let lost = BETWEEN * (steps.len() as f32 - 1.).max(0.);
        let beside = abreast(&counts, places(wide, lost - GAP * (steps.len() as f32 - 1.).max(0.)));
        let (columns, free) = match &beside {
            Some(all) => {
                let n: usize = all.iter().sum();
                (n, wide - lost - GAP * (n - steps.len()) as f32)
            }
            None => {
                let n = places(wide, 0.).min(counts.iter().copied().max().unwrap_or(1));
                (n, wide - GAP * (n - 1) as f32)
            }
        };
        let card = (free / columns as f32).floor();
        // One that has a line for itself on a narrow page takes all of it.
        let card = if columns == 1 && room.tight() { card } else { card.min(CARD.1) };
        let only = steps.len() == 1;
        let parts: Vec<_> = steps.iter().enumerate().map(|(n, step)| {
            let cards: Vec<_> = step.iter().filter_map(|i| self.plan_card(s, *i, card, cx)).collect();
            let across = beside.as_ref().map_or(columns, |all| all[n]) as f32;
            let head = (!only).then(|| small().child(if n == 0 { "First" } else { "Then" }));
            col().flex_none().gap(px(8.)).w(px(across * card + (across - 1.) * GAP)).children(head).child(div().flex().flex_wrap().gap(px(GAP)).children(cards))
        }).collect();
        if beside.is_some() { div().flex().items_start().gap(px(BETWEEN)).children(parts) } else { col().gap(px(16.)).children(parts) }
    }

    fn plan_card(&self, s: &Squad, i: usize, wide: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = s.agents.get(i)?;
        let lost = m.model.is_empty();
        let (account, name) = m.model.split_once('/').unwrap_or_default();
        let paid = wait::by_key(&self.state.snapshot, account).then(|| small().flex_none().child("API key"));
        let model = if lost {
            small().text_color(rgb(BAD)).child(format!("The route {} has no model now", m.route))
        } else {
            row().min_w_0().gap(px(6.)).child(dot(maker(&m.model))).child(mono().min_w_0().truncate().child(format!("{} · {name}", m.route))).children(paid)
        };
        let (after, id) = (after(s, m), s.id.clone());
        let missed: Vec<&str> = m.lost.iter().map(String::as_str).collect();
        let card = keyed(col().id(SharedString::from(format!("plan-{i}"))))
            .test_support()
            .aria_label(format!("Change {}", m.title))
            .w(px(wide))
            .p_3()
            .gap(px(5.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(if lost { BAD } else { LINE }))
            .bg(rgb(RAISED))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(HOVER)).border_color(rgb(if lost { BAD } else { EDGE })))
            .child(div().line_clamp(2).text_ellipsis().font_weight(FontWeight::MEDIUM).child(m.title.clone()))
            .child(model)
            .child(small().line_clamp(4).text_ellipsis().text_color(rgb(SOFT)).child(m.task.clone()))
            .children((!after.is_empty()).then(|| small().line_clamp(2).text_ellipsis().child(format!("After {}", quoted(&after)))))
            .children((!missed.is_empty()).then(|| small().line_clamp(2).text_ellipsis().text_color(rgb(WAIT)).child(format!("No longer waits for {}", quoted(&missed)))))
            .on_click(once(cx, move |this, window, cx| this.edit_agent(&id, Some(i), window, cx)));
        Some(card.into_any_element())
    }

    /// Opens the dialog for an agent of a plan, or for a new one.
    fn edit_agent(&mut self, id: &str, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let ways = self.ready_ways();
        let Some(s) = self.board.find(id).filter(|s| s.shows_plan()) else { return };
        let m = match at {
            Some(i) => s.agents.get(i).cloned(),
            // A new one is like the last, which is mostly what is wanted once more.
            None => Some(Member { route: s.agents.last().map(|a| a.route.clone()).filter(|r| ways.iter().any(|w| w.id == *r)).or(ways.first().map(|w| w.id.clone())).unwrap_or_default(), ..Default::default() }),
        };
        let Some(m) = m else { return };
        let was = Wish { title: m.title, task: m.task, route: m.route, after: m.after };
        let written = Written { swarm: id.into(), new: at.is_none(), draft: s.draft, now: was.clone(), was };
        let left = self.board.plan.written(cx);
        self.board.plan.left.extend(left);
        let written = written.taken_up(&mut self.board.plan.left);
        let m = written.now.clone();
        self.board.plan.agent = Some(written);
        self.board.plan.title.update(cx, |title, cx| {
            title.set_value(m.title, window, cx);
            title.focus(window, cx);
        });
        self.board.plan.task.update(cx, |task, cx| task.set_value(m.task, window, cx));
        self.board.plan.open = Some(Open::Agent(id.into(), at, m.route, m.after));
        cx.notify();
    }

    pub(super) fn ask_plan_again(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.board.plan;
        let text = p.again.open(&p.but.read(cx).value(), (id.into(), None, false), "");
        self.board.plan.but.update(cx, |but, cx| {
            but.set_value(text, window, cx);
            but.focus(window, cx);
        });
        self.board.plan.open = Some(Open::Again(id.into()));
        cx.notify();
    }

    fn plan_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.board.plan.open.as_ref()? {
            Open::Agent(id, at, route, after) => self.agent_form(self.board.find(id).filter(|s| s.shows_plan())?, *at, route, after, cx),
            Open::Again(id) => Some(self.again_form(self.board.find(id).filter(|s| s.shows_plan())?, cx)),
        }
    }

    fn agent_form(&self, s: &Squad, at: Option<usize>, route: &str, after: &[usize], cx: &mut Context<Self>) -> Option<AnyElement> {
        let (p, ways) = (&self.board.plan, self.ready_ways());
        let now = ways.iter().find(|w| w.id == route);
        let choices = ways.iter().map(|w| (w.id.clone(), w.words())).collect();
        let picked = pick("plan-route", now.map_or(format!("The route {route} has no model now"), Way::words), choices, route, &cx.entity(), |this, value| {
            if let Some(Open::Agent(_, _, route, _)) = &mut this.board.plan.open {
                *route = value.into();
            }
        });
        // Those that wait for this one cannot come before it.
        let held = at.map_or(vec![], |i| s.held_by(i));
        let others: Vec<_> = s.agents.iter().enumerate().filter(|(i, _)| !held.contains(i)).map(|(i, a)| {
            chip(SharedString::from(format!("plan-after-{i}")), a.title.clone(), after.contains(&i)).max_w_full().truncate().on_click(once(cx, move |this, _, cx| {
                if let Some(Open::Agent(_, _, _, after)) = &mut this.board.plan.open {
                    match after.iter().position(|n| *n == i) {
                        Some(on) => { after.remove(on); }
                        None => after.push(i),
                    }
                    cx.notify();
                }
            }))
        }).collect();
        let content = body("plan-agent")
            .child(field("Title", Input::new(&p.title).bg(rgb(INSET))))
            .child(field("Task", Textarea::new(&p.task).bg(rgb(INSET))))
            .child(field("Route", row().ml(px(-9.)).child(picked)))
            .children((!others.is_empty()).then(|| field("Waits for", chips().children(others))));
        let (id, whole) = (s.id.clone(), now.is_some() && !p.title.read(cx).value().trim().is_empty() && !p.task.read(cx).value().trim().is_empty());
        let save = button("plan-save", if at.is_some() { "Save" } else { "Add" }).primary().disabled(!whole).on_click(once(cx, move |this, window, cx| {
            let (title, task) = (this.board.plan.title.read(cx).value().to_string(), this.board.plan.task.read(cx).value().to_string());
            let Some(Open::Agent(_, _, route, after)) = &this.board.plan.open else { return };
            let wish = Wish { title, task, route: route.clone(), after: after.clone() };
            match this.put_in_plan(&id, at, wish, window, cx) {
                Ok(()) => this.board.plan.done(),
                Err(why) => this.fail(why, window, cx),
            }
            cx.notify();
        }));
        let id = s.id.clone();
        let out = at.filter(|_| s.agents.len() > 1).map(|i| {
            button("plan-drop", "Take it out").danger().on_click(once(cx, move |this, window, cx| {
                match this.drop_from_plan(&id, i, window, cx) {
                    Ok(()) => this.board.plan.done(),
                    Err(why) => this.fail(why, window, cx),
                }
                cx.notify();
            }))
        });
        let foot = foot().children(out).child(div().flex_1()).child(self.throw_away(|this| this.board.plan.done(), cx)).child(save);
        Some(self.modal(560., if at.is_some() { "Change this agent" } else { "Add an agent" }, first_line(&s.goal), content, foot, cx))
    }

    fn again_form(&self, s: &Squad, cx: &mut Context<Self>) -> AnyElement {
        let but = &self.board.plan.but;
        let content = body("plan-but").child(field("What should be different?", Textarea::new(but).bg(rgb(INSET)))).child(say("The lead gets this with the plan as it stands now, and makes a new one. If it finds none, this one is still here."));
        let id = s.id.clone();
        let go = button("plan-again", "Plan again").primary().disabled(but.read(cx).value().trim().is_empty()).on_click(once(cx, move |this, window, cx| {
            let words = this.board.plan.but.read(cx).value().to_string();
            match this.plan_again(&id, &words, window, cx) {
                Ok(()) => this.board.plan.again.done(),
                Err(why) => this.fail(why, window, cx),
            }
        }));
        self.modal(520., "Plan again, but\u{2026}", first_line(&s.goal), content, foot().justify_end().child(self.throw_away(|this| this.board.plan.again.done(), cx)).child(go), cx)
    }

    /// In the form for a new swarm.
    pub(super) fn apart_switch(&self, cx: &mut Context<Self>) -> Switch {
        Switch::new("work-apart").small().label("Work in a copy").checked(self.board.plan.apart()).on_click(cx.listener(|this, on: &bool, window, cx| {
            this.board.plan.chosen.now.apart = *on;
            if let Err(why) = this.board.plan.chosen.save() {
                this.fail(why, window, cx);
            }
            cx.notify();
        }))
    }

    pub(super) fn plan_switch(&self, cx: &mut Context<Self>) -> Switch {
        Switch::new("plan-first").small().label("Show me the plan first").checked(self.board.plan.first(self.board.size)).on_click(cx.listener(|this, on: &bool, window, cx| {
            this.board.plan.chosen.now.show_first = Some(*on);
            if let Err(why) = this.board.plan.chosen.save() {
                this.fail(why, window, cx);
            }
            cx.notify();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Written, abreast, places, quoted, ready, under};
    use crate::squad::{Member, Squad, Wish};

    #[test]
    fn an_agent_that_was_not_saved_is_there_again() {
        let wish = |title: &str, task: &str, after: &[usize]| Wish { title: title.into(), task: task.into(), route: "coding".into(), after: after.into() };
        let open = |draft, title: &str, task: &str| Written { swarm: "team-1".into(), draft, was: wish(title, task, &[]), now: wish(title, task, &[]), ..Default::default() };
        let mut left = vec![open(1, "Docs", "write"), Written { now: wish("Tests", "test it well", &[2]), ..open(1, "Tests", "test it") }];
        // Another one gets nothing of it, and what was not changed is forgotten.
        assert_eq!((open(1, "Docs", "write").taken_up(&mut left).now.task.as_str(), left.len()), ("write", 1));
        assert!(!Written { new: true, ..open(1, "Tests", "test it") }.taken_up(&mut left).changed());
        // In a newer plan the places are others, but the words are the same.
        let kept = left.clone();
        let again = open(2, "Tests", "test it").taken_up(&mut left);
        assert_eq!((again.now.task.as_str(), again.now.after.is_empty(), left.len()), ("test it well", true, 0));
        left = kept;
        assert_eq!(open(1, "Tests", "test it").taken_up(&mut left).now.after, [2]);
        // Emptied by hand is nothing to keep.
        assert!(!Written { now: wish(" ", "", &[]), ..open(1, "Tests", "test it") }.changed());
    }

    #[test]
    fn a_long_row_of_titles_is_cut() {
        assert_eq!(quoted(&["A", "B", "C"]), "\u{201c}A\u{201d}, \u{201c}B\u{201d} and \u{201c}C\u{201d}");
        assert_eq!(quoted(&["A", "B", "C", "D"]), "\u{201c}A\u{201d}, \u{201c}B\u{201d} and 2 more");
    }

    #[test]
    fn a_long_step_gets_the_room_that_is_left() {
        assert_eq!(abreast(&[8, 1], 4), Some(vec![3, 1]));
        assert_eq!(abreast(&[2, 1], 6), Some(vec![2, 1]));
        assert_eq!(abreast(&[4, 4], 6), Some(vec![2, 2]));
        assert_eq!(abreast(&[2, 1, 1], 2), None);
        assert_eq!((abreast(&[5], 3), abreast(&[], 3)), (Some(vec![3]), None));
    }

    #[test]
    fn what_keeps_a_plan_from_starting_is_said_first() {
        let agent = |model: &str| Member { model: model.into(), ..Default::default() };
        let plan = |models: &[&str]| Squad { agents: models.iter().map(|m| agent(m)).collect(), ..Default::default() };
        assert_eq!(under(&plan(&["lab/a", "lab/b"]), "Another swarm is at work.", false), "Another swarm is at work.");
        assert_eq!(under(&plan(&["lab/a", ""]), "Another swarm is at work.", false), "One agent has no model now. Pick another route for it.");
        assert_eq!(under(&plan(&["lab/a", ""]), "Its folder is gone.", true), "Its folder is gone.");
    }

    #[test]
    fn a_plan_from_before_is_not_called_a_new_one() {
        let mut s = Squad { agents: vec![Member::default()], ..Default::default() };
        assert_eq!(ready(&s), "The plan is ready: 1 agent. Nothing runs until you start it.");
        s.error = Some("The lead refused to plan it that way.".into());
        assert_eq!(ready(&s), "The plan from before is still there: 1 agent. Nothing runs until you start it.");
    }

    #[test]
    fn there_is_always_room_for_one_card() {
        assert_eq!([places(100., 0.), places(220., 0.), places(449., 0.), places(450., 0.), places(474., 24.)], [1, 1, 1, 2, 2]);
    }
}
