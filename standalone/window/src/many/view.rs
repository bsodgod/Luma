//! The page of a long list: how far it is, what it waits for, and its table.

use super::form::Dialog;
use super::rules::{By, Kind, List, Pause, Phase, Row, Spec, State, TRIAL, Trial, Which, Why, asks_ida};
use super::{ID, many, now, short, whole};
use crate::work::{Group, Row as Waits};
use crate::{FRESH, Page, Luma};
use crate::board::wait::{by_key, clock};
use crate::dialog::{body, foot};
use crate::look::*;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

/// How high a line of the table is.
const LOW: f32 = 31.;

/// How the table is looked at.
pub struct Table {
    find: Entity<InputState>,
    which: Which,
    by: Option<(By, bool)>,
    /// The row that is read beside it, with fields for its answers.
    row: Option<Open>,
    /// The rows shown, in order, and what they were worked out from.
    order: RefCell<(Option<Seen>, Rc<Vec<u32>>)>,
}

type Seen = (u64, u64, Which, Option<(By, bool)>, SharedString);

struct Open {
    at: usize,
    cells: Vec<Entity<TextareaState>>,
    /// What the answers were when the fields were filled.
    was: Vec<String>,
}

impl Table {
    pub fn new(find: Entity<InputState>) -> Self {
        Self { find, which: Which::All, by: None, row: None, order: Default::default() }
    }

    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Luma>) {
        (self.which, self.by, self.row) = (Which::All, None, None);
        self.find.update(cx, |find, cx| find.set_value("", window, cx));
    }

    /// The rows it shows. That is only worked out again when something changed.
    pub fn order(&self, list: &List, cx: &App) -> Rc<Vec<u32>> {
        let words = self.find.read(cx).value();
        let seen = (list.id, list.version, self.which, self.by, words.clone());
        let mut order = self.order.borrow_mut();
        if order.0.as_ref() != Some(&seen) {
            *order = (Some(seen), Rc::new(list.order(self.which, &words, self.by)));
        }
        order.1.clone()
    }
}

/// The names of all fields of a row: what was given, and then the answers.
fn fields(spec: &Spec) -> Vec<String> {
    let given = if spec.names.len() > 1 { spec.names.clone() } else if spec.files { vec!["File".into()] } else { vec!["Item".into()] };
    given.into_iter().chain(spec.columns.iter().map(|c| c.name.clone())).collect()
}

/// What stands in one of these fields. `given` is how many come before the answers.
fn in_field(r: &Row, given: usize, at: usize) -> &str {
    if at < given { r.given.get(at) } else { r.cells.get(at - given) }.map_or("", String::as_str)
}

/// Which fields are likely to be the name, what was found out, and the address. An answer goes before what was given.
fn guessed(spec: &Spec) -> (Option<usize>, Option<usize>, Option<usize>) {
    let (all, given) = (fields(spec), spec.names.len().max(1));
    let words = |some: &[&str]| (given..all.len()).chain(0..given).find(|at| some.iter().any(|w| all[*at].to_lowercase().contains(w)));
    let (name, address) = (words(&["name"]), words(&["address", "offset"]));
    let text = spec.columns.iter().position(|c| c.kind == Kind::Text).map(|at| at + given);
    let claim = words(&["what", "does", "purpose", "claim", "about"]).filter(|at| *at >= given).or(text).filter(|c| Some(*c) != name && Some(*c) != address);
    (name, claim, address)
}

/// What a list found out, for what goes on with it elsewhere.
pub struct Taken {
    pub folder: String,
    /// What was given and then the answers, and which of them are likely the name, what was found out, and the address.
    pub fields: Vec<String>,
    pub guessed: (Option<usize>, Option<usize>, Option<usize>),
    /// What stands in these fields of each row that is done, and its chat.
    pub rows: Vec<(Vec<String>, String)>,
}

/// Which field of a row stands for which part of a finding.
pub struct Match {
    list: u64,
    /// The kind of thing, and the fields that say its name, what was found out, and where it is.
    kind: &'static str,
    name: Option<usize>,
    claim: Option<usize>,
    address: Option<usize>,
    program: Entity<InputState>,
    build: Entity<InputState>,
    base: Entity<InputState>,
    wrong: Option<String>,
}

const FOUND: [&str; 7] = ["function", "global", "structure", "field", "constant", "string", "behavior"];

/// Something that can be done about a list.
pub struct Way {
    /// What a phone and the buttons call it.
    pub what: &'static str,
    pub name: String,
    pub main: bool,
}

/// What a list waits for, and what can be done about it.
pub struct Bar {
    pub text: String,
    pub note: String,
    pub ways: Vec<Way>,
    /// It waits for the person.
    pub needs: bool,
}

fn rest(left: usize) -> String {
    if left == 1 { "One is left.".into() } else { format!("{} are left.", whole(left)) }
}

/// A time that is left or was needed, in milliseconds.
pub fn lasts(ms: u64) -> String {
    match (ms + 500) / 1000 {
        s @ 0..90 => format!("{} s", s.max(1)),
        s @ 90..5400 => format!("{} min", (s + 30) / 60),
        s => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

/// What a trial took, for one item.
fn took(t: &Trial) -> String {
    let n = t.items.max(1) as u64;
    format!("{} and {} tokens", lasts(t.ms / n), count(t.tokens / n))
}

/// What the trials say about the rest.
fn tried(list: &List, now: u64) -> String {
    let left = list.counts().waits;
    let mut text = match list.stand.trials.as_slice() {
        [] => return rest(left),
        [one] => format!("{} took {} each.", many(one.items, "item"), took(one)),
        [first, .., last] => {
            let (a, b) = (first.ms / first.items.max(1) as u64, last.ms / last.items.max(1) as u64);
            // An eighth is not worth a word.
            let faster = b * 8 < a * 7;
            format!("With {} at once an item took {}, with one {}. {}", last.agents, lasts(b), lasts(a), if faster { "More agents are faster here." } else { "More agents are no faster here, so one will do." })
        }
    };
    if let Some((tokens, ms)) = list.to_come(now).filter(|_| left > 0) {
        let others = if left == 1 { "The last one takes".into() } else { format!("The other {} take", whole(left)) };
        text += &format!(" {others} about {} tokens and {}.", count(tokens), lasts(ms));
    }
    text
}

/// The word for how a row stands, and its color.
pub fn state(state: State) -> (&'static str, u32) {
    match state {
        State::Waits => ("waits", DIM),
        State::Works => ("at work", GOOD),
        State::Done => ("done", SOFT),
        State::Failed => ("failed", BAD),
        State::Refused => ("refused", BAD),
        State::Missing => ("missing", BAD),
    }
}

/// How far it is, in one line.
pub fn far(list: &List, now: u64) -> String {
    let n = list.counts();
    let mut all = vec![if n.over() == n.all { format!("All {} are through", whole(n.all)) } else { format!("{} of {}", whole(n.over()), whole(n.all)) }];
    if !list.agents.is_empty() {
        all.push(format!("{} at work", many(list.agents.len(), "agent")));
    }
    if list.tokens() > 0 {
        all.push(format!("{} tokens", count(list.tokens())));
    }
    if let Some((_, ms)) = list.to_come(now).filter(|_| list.stand.phase == Phase::Works && list.stand.trying == 0 && n.waits + n.works > 0 && list.held(now).is_none()) {
        all.push(format!("about {} left", lasts(ms)));
    }
    all.join(" · ")
}

/// How wide the columns of the table are: that of the items, and those of the answers that fit.
fn widths(columns: &[Kind], page: f32) -> Vec<(f32, f32)> {
    let one = |kind: &Kind| match kind {
        Kind::Text => (1.6, 130.),
        Kind::Number => (0., 84.),
        Kind::YesNo => (0., 70.),
        Kind::Choice => (0.6, 92.),
    };
    let mut all = vec![(1., 130.)];
    let mut left = page - 24. - 130.;
    for column in columns.iter().map(one) {
        left -= column.1 + 10.;
        if left < 0. {
            break;
        }
        all.push(column);
    }
    // The first one is measured, so what stands across all the others begins where they begin.
    let (shares, fixed) = all.iter().fold((0., 0.), |(shares, fixed), c| if c.0 > 0. { (shares + c.0, fixed) } else { (shares, fixed + c.1) });
    all[0] = (0., ((page - 24. - fixed - 10. * (all.len() - 1) as f32) / shares).clamp(130., if shares > 1. { 420. } else { f32::MAX }));
    all
}

impl Luma {
    pub(super) fn many_badge(&self) -> (String, Option<u32>) {
        let m = &self.parts.many;
        let lists = || m.lists.iter().filter(|l| m.briefs.iter().any(|b| b.id == l.id));
        if let Some(list) = lists().find(|l| l.works()) {
            let n = list.counts();
            return (format!("{}/{}", n.over(), n.all), Some(GOOD));
        }
        let waits = lists().any(|l| l.stand.phase == Phase::Tried || self.many_bar(l).is_some_and(|b| b.needs));
        if waits { ("waits".into(), Some(WAIT)) } else { (if self.parts.many.briefs.is_empty() { String::new() } else { self.parts.many.briefs.len().to_string() }, None) }
    }

    pub(super) fn many_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.saved.project.as_ref()?;
        // An empty page has the button itself.
        self.parts.many.shown()?;
        let new = button("many-new", if Room::now().tight() { "+ New" } else { "+ New list" }).on_click(cx.listener(|this, _, window, cx| this.many_new(None, window, cx)));
        Some(new.into_any_element())
    }

    /// What a list waits for.
    pub(super) fn many_bar(&self, list: &List) -> Option<Bar> {
        let way = |what: &'static str, name: &str, main: bool| Way { what, name: name.into(), main };
        let left = list.counts().waits;
        let model = &list.spec.model;
        let ida = || asks_ida(&list.spec.text, list.rows.iter().map(Row::label));
        let costs = || if by_key(&self.state.snapshot, super::provider(model)) { "This account is paid by use (API key)." } else { "" };
        if list.stand.phase == Phase::Tried {
            let mut ways = vec![way("run", &if left == 1 { "Do the last one".to_string() } else { format!("Do the other {}", whole(left)) }, true)];
            let mut note = costs().to_string();
            if ida() && list.stand.trials.len() < 2 {
                if list.spec.at_once > 1 && left > 4 * TRIAL {
                    ways.push(way("four", "Try 4 at once", false));
                }
                note = format!("IDA answers one question after another, so more agents may not be faster. {note}").trim().into();
            }
            ways.push(way("change", "Change the job", false));
            return Some(Bar { text: tried(list, now()), note, ways, needs: true });
        }
        if list.stand.phase == Phase::Works {
            let asks = list.agents.iter().filter(|a| self.chats.iter().any(|c| c.known.id == a.chat && c.asking())).count();
            if asks == 0 && self.parts.many.short && list.agents.is_empty() {
                return Some(Bar { text: "There is hardly any free memory. It goes on when there is some.".into(), note: String::new(), ways: vec![], needs: false });
            }
            if asks == 0 && list.spec.most < 100 && list.agents.is_empty() && self.blind(FRESH) {
                let (still, why) = (self.stands_still(), "It waits, because the limits of your plans are not known right now.");
                let then = if still { "It goes on once Luma's core runs again. Start it with the button at the top." } else { "It goes on by itself." };
                return Some(Bar { text: format!("{why} {then}"), note: String::new(), ways: vec![], needs: still });
            }
            if asks == 0 && let Some((until, why, n)) = list.held(now()) {
                let who = if n == 1 { "One agent waits".into() } else { format!("{n} agents wait") };
                return Some(Bar { text: format!("{who} for the model. It is asked again at {}.", clock(until, now())), note: why.into(), ways: vec![], needs: false });
            }
            let text = if asks == 1 { "An agent asks you something.".to_string() } else { format!("{asks} agents ask you something.") };
            return (asks > 0).then(|| Bar { text, note: String::new(), ways: vec![way("answer", "Answer", true)], needs: true });
        }
        if list.stand.phase == Phase::Done {
            let n = list.without().len();
            let again = way("again", if n == 1 { "Do it again" } else { "Do them again" }, false);
            return (n > 0).then(|| Bar { text: format!("{} of {} got no answer.", whole(n), whole(list.rows.len())), note: costs().into(), ways: vec![again], needs: false });
        }
        let pause = list.stand.pause.as_ref().filter(|_| list.stand.phase == Phase::Paused)?;
        Some(self.many_pause(list, pause, left, way))
    }

    fn many_pause(&self, list: &List, pause: &Pause, left: usize, way: impl Fn(&'static str, &str, bool) -> Way) -> Bar {
        let (now, seller, model) = (now(), self.many_seller(&list.spec.model), short(&list.spec.model));
        let back = pause.until.filter(|until| *until > now).map(|until| clock(until, now));
        let on = way("go", if list.stand.upto == 0 { "Start" } else { "Go on" }, true);
        let mut ways = vec![];
        let (text, note) = match pause.why {
            Why::Closed => (format!("Interrupted when Luma was closed. {}", rest(left)), String::new()),
            Why::Asked if !list.agents.is_empty() => (format!("Paused. {}", if list.agents.len() == 1 { "One agent still finishes what it has." } else { "The agents still finish what they have." }), String::new()),
            Why::Asked => (format!("Paused. {}", rest(left)), String::new()),
            Why::Limit => (match &back {
                Some(at) => format!("The plan for {seller} is used up. It is back at {at}."),
                None => format!("The plan for {seller} is used up."),
            }, pause.said.clone()),
            Why::Share => (format!("{} % of the plan for {seller} is used, as much as this list may use.{}", list.spec.most, back.as_ref().map(|at| format!(" It starts over at {at}.")).unwrap_or_default()), String::new()),
            Why::Fails => ("It does not get on, so it waits.".into(), pause.said.clone()),
            Why::Refused => (format!("{model} refused five times in a row, so the list waits."), "What it refused is not asked again.".into()),
        };
        match pause.why {
            Why::Limit | Why::Share => {
                match &back {
                    Some(_) if pause.alone => ways.push(way("stay", "Do not go on by itself", false)),
                    Some(at) => ways.push(way("alone", &format!("Go on by itself at {at}"), true)),
                    None => {}
                }
                ways.push(if pause.why == Why::Limit { way("go", "Try now", back.is_none()) } else { way("past", &format!("Go on past {} %", list.spec.most), back.is_none()) });
                ways.extend(self.part_models(&list.spec.model).first().map(|(other, _)| way("other", &format!("Go on with {}", self.many_model(other)), false)));
            }
            Why::Refused => ways.push(on),
            Why::Fails => {
                ways.push(on);
                ways.extend(self.part_models(&list.spec.model).first().map(|(other, _)| way("other", &format!("Go on with {}", self.many_model(other)), false)));
            }
            Why::Closed | Why::Asked => ways.push(on),
        }
        let text = if pause.alone { format!("{text} It goes on by itself then.") } else { text };
        Bar { text, note, ways, needs: list.stand.needs_person() }
    }

    /// The lists for the page "Needs you". What an agent asks has a line of its own there.
    pub(super) fn many_waits(&self) -> Vec<Waits> {
        let row = |l: &List| {
            let bar = self.many_bar(l).filter(|b| b.needs && !l.works());
            let (group, line) = match bar {
                Some(bar) => (Group::Asks, bar.text),
                None if l.works() => (Group::Works, far(l, now())),
                None => return None,
            };
            Some(Waits { id: format!("{ID}-{}", l.id), title: l.title.clone(), project: l.folder.clone(), model: l.spec.model.clone(), swarm: false, group, at: l.began(now()), line, of: ID.into(), own: true })
        };
        self.parts.many.lists.iter().filter_map(row).collect()
    }

    /// Does one of the things that can be done about a list, for the window or a phone.
    pub(super) fn many_way(&mut self, id: u64, what: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let list = self.parts.many.list(id).ok_or("This list is not open any more.")?;
        let there = list.works() && what == "pause" || !list.agents.is_empty() && what == "stop" || self.many_bar(list).is_some_and(|b| b.ways.iter().any(|w| w.what == what));
        if !there {
            return Err("The list has moved on meanwhile.".into());
        }
        let model = list.spec.model.clone();
        match what {
            "run" => self.many_rest(id, window, cx),
            "go" => self.many_run(id, window, cx),
            "four" => self.many_try(id, 4, window, cx),
            "pause" => {
                self.many_with(id, window, cx, |list| list.pause(Why::Asked));
            }
            "stop" => self.many_stop(id, window, cx),
            "alone" | "stay" => {
                let on = what == "alone";
                self.many_with(id, window, cx, |list| list.stand.pause.iter_mut().for_each(|p| p.alone = on));
            }
            "past" => {
                self.many_with(id, window, cx, |list| list.spec.most = 100);
                self.many_noted(id, window, cx);
                self.many_run(id, window, cx);
            }
            "other" => {
                let (other, _) = self.part_models(&model).into_iter().next().ok_or("There is no other model for it now.")?;
                self.many_other(id, &other, window, cx);
            }
            "again" => {
                let rows = list.without();
                self.many_again(id, &rows, None, window, cx);
            }
            "change" => self.many_new(Some(id), window, cx),
            "answer" => self.go(Page::More("work"), window, cx),
            _ => return Err("This cannot be done.".into()),
        }
        Ok(())
    }

    fn many_button(&self, id: u64, what: &'static str, name: impl Into<SharedString>, cx: &mut Context<Self>) -> Button {
        button(SharedString::from(format!("many-{what}")), name).on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
            if click.click_count() < 2 && let Err(why) = this.many_way(id, what, window, cx) {
                this.fail(why, window, cx);
            }
        }))
    }

    pub(super) fn many_page(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(why) = self.history.stopped.clone() {
            return scrolled(ID, empty(why));
        }
        if self.saved.project.is_none() {
            return scrolled(ID, empty("Open a folder first. A list belongs to one."));
        }
        let m = &self.parts.many;
        let Some(list) = m.shown() else {
            if m.open.is_some() || !m.briefs.is_empty() {
                return scrolled(ID, small().p_4().text_center().child("Reading the list…"));
            }
            let new = button("many-new", "New list").primary().on_click(cx.listener(|this, _, window, cx| this.many_new(None, window, cx)));
            let words = "Give it functions, files or names, up to 5,000, and say what to do with one. Three are done first, so you see what the rest will take.";
            return scrolled(ID, empty("").child(col().items_center().gap_3().child(div().max_w(px(440.)).child(words)).child(new)));
        };
        let order = m.table.order(list, cx);
        let room = Room::now();
        // On a narrow page a row takes the place of the table while it is read.
        let alone = room.page <= 640.;
        let reads = m.table.row.is_some();
        let table = (!alone || !reads).then(|| self.many_table(list, &order, if reads { room.page - self.many_side() } else { room.page }, cx));
        let read = m.table.row.as_ref().map(|open| self.many_read(list, open, alone, cx));
        let split = div().flex().flex_1().min_h_0().overflow_hidden().rounded(px(9.)).border_1().border_color(rgb(LINE)).children(table).children(read);
        studio().gap(px(if room.tight() { 6. } else { 10. })).child(self.many_head(list, cx)).children(self.many_note(list, cx)).child(self.many_filter(list, cx)).child(split).into_any_element()
    }

    /// Its name, how far it is, and what can be done with all of it.
    fn many_head(&self, list: &List, cx: &mut Context<Self>) -> Div {
        let (id, n) = (list.id, list.counts());
        let view = cx.entity();
        let m = &self.parts.many;
        // Lists with the same name are told apart by how far they are.
        let briefs: Vec<_> = m.briefs.iter().map(|b| {
            let (over, all) = m.list(b.id).map_or_else(|| b.stands(), |l| (l.counts().over(), l.rows.len()));
            (b.id, format!("{} · {}", b.title, if over == all { whole(all) } else { format!("{} of {}", whole(over), whole(all)) }))
        }).collect();
        let mut buttons = vec![];
        if list.stand.phase == Phase::Works {
            buttons.push(self.many_button(id, "pause", "Pause", cx).outline());
        }
        if !list.agents.is_empty() {
            buttons.push(self.many_button(id, "stop", "Stop", cx).ghost());
        }
        let name = div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).child(list.title.clone());
        let name = if briefs.len() < 2 {
            name.into_any_element()
        } else {
            Button::new("many-lists").ghost().h(px(26.)).px(px(6.)).ml(px(-6.)).accessibility_label(format!("{}. Pick another list", list.title)).child(name.flex_none().max_w(px((Room::now().page - 110. - 62. * buttons.len() as f32).max(120.)))).dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _, _| {
                briefs.iter().fold(menu.max_h(px(320.)).scrollable(true), |menu, (one, words)| {
                    let (view, one, words) = (view.clone(), *one, words.clone());
                    let line = PopupMenuItem::element(move |_, _| div().max_w(px(340.)).truncate().child(words.clone())).checked(one == id);
                    menu.item(line.on_click(move |_, window, cx| view.update(cx, |this, cx| this.many_open(Some(one), window, cx))))
                })
            }).into_any_element()
        };
        let left = small().flex_none().child(far(list, now()));
        let words = col().flex_1().min_w(px(170.)).gap(px(1.)).child(row().min_w_0().child(name)).child(row().gap_2().min_w_0().child(dot(maker(&list.spec.model))).child(small().min_w_0().truncate().child(self.many_who(list))));
        let head = row().flex_none().flex_wrap().gap_x_3().gap_y_1().child(words).child(row().flex_none().gap(px(6.)).children(buttons).child(self.many_more(list, cx)));
        // Once all is done there is nothing left to measure.
        let bar = (list.stand.phase != Phase::Done).then(|| div().flex_1().min_w_0().child(meter(n.over() as f32 / n.all.max(1) as f32, if list.works() { GOOD } else { LIGHT })));
        col().flex_none().gap(px(8.)).child(head).child(row().gap_3().children(bar).child(left))
    }

    /// Who does it, and how.
    fn many_who(&self, list: &List) -> String {
        let route = self.state.snapshot.categories.get(&list.spec.route).map(|r| if r.label.is_empty() { list.spec.route.clone() } else { r.label.clone() });
        let model = self.many_model(&list.spec.model);
        let who = route.map_or(model.clone(), |r| format!("{r}: {model}"));
        format!("{who} · {} for each agent, up to {} at once", list.spec.each, list.spec.at_once)
    }

    /// The menu of a list.
    fn many_more(&self, list: &List, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (view, id, n) = (cx.entity(), list.id, list.counts());
        let shown = Some(self.parts.many.table.order(list, cx).len()).filter(|shown| *shown < list.rows.len());
        let save = move |form: &str| shown.map_or_else(|| format!("Save as {form}…"), |shown| format!("Save the {} shown as {form}…", many(shown, "row")));
        let again = list.without();
        let others: Vec<_> = if again.is_empty() { vec![] } else { self.part_models(&list.spec.model).into_iter().take(3).map(|(m, _)| (self.many_model(&m), m)).collect() };
        Button::new("many-more").ghost().small().h(px(24.)).icon(IconName::Ellipsis).tooltip("More").accessibility_label("More for this list").dropdown_menu(move |mut menu: PopupMenu, _, _| {
            let add = |menu: PopupMenu, name: String, act: Rc<dyn Fn(&mut Luma, &mut Window, &mut Context<Luma>)>| {
                let view = view.clone();
                menu.item(PopupMenuItem::new(name).on_click(move |_, window, cx| view.update(cx, |this, cx| act(this, window, cx))))
            };
            if !again.is_empty() {
                let rows = again.clone();
                menu = add(menu, if again.len() == 1 { "Do the failed one again".into() } else { format!("Do the {} failed ones again", whole(again.len())) }, Rc::new(move |this, window, cx| this.many_again(id, &rows, None, window, cx)));
                for (name, model) in others.clone() {
                    let rows = again.clone();
                    menu = add(menu, format!("The same with {name}"), Rc::new(move |this, window, cx| this.many_again(id, &rows, Some(&model), window, cx)));
                }
                menu = menu.separator();
            }
            if n.over() > 0 {
                menu = add(menu, "Ask about this table".into(), Rc::new(|this, window, cx| this.many_ask(window, cx)));
                menu = add(menu, save("a table (CSV)"), Rc::new(|this, window, cx| this.many_export("csv", window, cx)));
                menu = add(menu, save("JSON"), Rc::new(|this, window, cx| this.many_export("json", window, cx)));
                menu = add(menu, "Save to the Vault".into(), Rc::new(move |this, window, cx| this.many_to_vault(id, window, cx)));
                if n.done > 0 {
                    menu = add(menu, "Save as findings…".into(), Rc::new(move |this, window, cx| this.many_findings(id, window, cx)));
                    menu = add(menu, "Put into IDA…".into(), Rc::new(move |this, window, cx| this.hand_list(id, window, cx)));
                }
                menu = menu.separator();
            }
            menu = add(menu, "Change the job…".into(), Rc::new(move |this, window, cx| this.many_new(Some(id), window, cx)));
            let view = view.clone();
            menu.item(PopupMenuItem::new("Remove this list…").danger().on_click(move |_, _, cx| {
                view.update(cx, |this, cx| this.confirm("Remove this list?", "Its table goes for good, and what its agents said cannot be opened after that. To keep the table, save it as CSV first.", "Remove", move |this, window, cx| this.many_drop(id, window, cx), cx));
            }))
        })
    }

    pub fn many_taken(&self, id: u64) -> Option<Taken> {
        let list = self.parts.many.list(id)?;
        let (fields, given) = (fields(&list.spec), list.spec.names.len().max(1));
        let rows = list.rows.iter().filter(|r| r.state == State::Done).map(|r| ((0..fields.len()).map(|at| in_field(r, given, at).to_string()).collect(), r.chat.clone())).collect();
        Some(Taken { folder: list.folder.clone(), guessed: guessed(&list.spec), fields, rows })
    }

    /// The bar for what it waits for.
    fn many_note(&self, list: &List, cx: &mut Context<Self>) -> Option<Div> {
        let bar = self.many_bar(list)?;
        let ways = bar.ways.into_iter().map(|w| {
            let b = self.many_button(list.id, w.what, w.name, cx);
            if w.main { b.primary() } else { b.outline() }
        });
        let words = row().items_start().gap_2().child(div().pt(px(6.)).child(dot(if bar.needs { WAIT } else { EDGE }))).child(col().flex_1().min_w_0().gap(px(2.)).child(div().child(bar.text)).children((!bar.note.is_empty()).then(|| small().text_size(px(12.)).line_clamp(3).child(bar.note))));
        Some(panel().flex_none().px(px(12.)).py(px(10.)).child(row().flex_wrap().gap_x_4().gap_y_2().child(words.flex_1().min_w(px(240.))).child(row().flex_wrap().gap(px(6.)).children(ways))))
    }

    fn many_filter(&self, list: &List, cx: &mut Context<Self>) -> Div {
        let (t, n) = (&self.parts.many.table, list.counts());
        let all = [(Which::All, "All"), (Which::Is(State::Works), "At work"), (Which::Is(State::Done), "Done"), (Which::Is(State::Failed), "Failed"), (Which::Is(State::Missing), "Missing"), (Which::Is(State::Refused), "Refused"), (Which::Is(State::Waits), "Waits")];
        let some = |which: Which| which == Which::All || n.of(which) > 0 || t.which == which;
        let which = all.into_iter().filter(|(which, _)| some(*which)).map(|(which, name)| {
            chip(SharedString::from(format!("many-which-{name}")), format!("{name} {}", whole(n.of(which))), t.which == which).on_click(cx.listener(move |this, _, _, cx| {
                this.parts.many.table.which = which;
                cx.notify();
            }))
        });
        let find = div().flex_1().min_w(px(150.)).max_w(px(280.)).child(Input::new(&t.find).small().bg(rgb(INSET)));
        row().flex_none().flex_wrap().justify_between().gap_x_3().gap_y_1().child(chips().children(which)).child(find)
    }

    fn many_table(&self, list: &List, order: &Rc<Vec<u32>>, page: f32, cx: &mut Context<Self>) -> Div {
        let kinds: Vec<_> = list.spec.columns.iter().map(|c| c.kind).collect();
        let room = Room::now();
        let columns = widths(&kinds, page - if room.window <= 520. { 16. } else if room.tight() { 20. } else { 44. });
        let now = self.parts.many.table.by;
        let head = |i: usize, name: String, cx: &mut Context<Self>| {
            let by = if i == 0 { By::Item } else { By::Cell(i - 1) };
            let on = now.filter(|n| n.0 == by).map(|n| n.1);
            let arrow = on.map(|down| gpui_kit::component::Icon::new(if down { IconName::ChevronDown } else { IconName::ChevronUp }).xsmall());
            let said = SharedString::from(format!("Sort by {name}"));
            let words = keyed(row().id(("many-by", i))).test_support().aria_label(said).gap_1().min_w_0().max_w_full().cursor_pointer().rounded(px(4.)).when(on.is_some(), |d| d.text_color(rgb(TEXT))).hover(|d| d.text_color(rgb(TEXT))).child(div().min_w_0().truncate().child(name)).children(arrow);
            // The third click puts the table back in the order of the list.
            let turn = move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                let t = &mut this.parts.many.table;
                t.by = match t.by {
                    Some((old, false)) if old == by => Some((by, true)),
                    Some((old, true)) if old == by => None,
                    _ => Some((by, false)),
                };
                cx.notify();
            };
            cell(columns[i]).child(row().child(words.on_click(cx.listener(turn))))
        };
        let (names, given) = (fields(&list.spec), list.spec.names.len().max(1));
        let heads: Vec<_> = names.iter().take(1).chain(&names[given..]).cloned().take(columns.len()).enumerate().map(|(i, name)| head(i, name, cx)).collect();
        let top = row().flex_none().h(px(28.)).gap(px(10.)).px(px(12.)).bg(rgb(RAIL)).border_b_1().border_color(rgb(LINE)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).children(heads);
        let rows = if order.is_empty() {
            small().p_4().text_center().child("None match.").into_any_element()
        } else {
            let (order, count) = (order.clone(), order.len());
            uniform_list("many-rows", count, cx.processor(move |this, range: Range<usize>, _, cx| {
                let Some(list) = this.parts.many.shown() else { return vec![] };
                range.filter_map(|i| order.get(i)).filter_map(|at| Some(this.many_row(*at as usize, list.rows.get(*at as usize)?, &columns, cx))).collect::<Vec<_>>()
            }))
            .flex_1()
            .min_h_0()
            .into_any_element()
        };
        col().flex_1().min_w_0().h_full().child(top).child(rows)
    }

    fn many_row(&self, at: usize, r: &Row, columns: &[(f32, f32)], cx: &mut Context<Self>) -> AnyElement {
        let on = self.parts.many.table.row.as_ref().is_some_and(|o| o.at == at);
        let (word, color) = state(r.state);
        let flat = |text: &str| -> SharedString { text.lines().next().unwrap_or_default().chars().take(300).collect::<String>().into() };
        let name = flat(r.label());
        let line = keyed(row().id(("many-row", at)))
            .test_support()
            .aria_label(format!("{name}, {word}"))
            .w_full()
            .h(px(LOW))
            .gap(px(10.))
            .px(px(12.))
            .cursor_pointer()
            .border_b_1()
            .border_color(rgb(LINE))
            .when(on, |d| d.bg(rgb(HOVER)))
            .hover(|d| d.bg(rgb(HOVER)))
            .child(cell(columns[0]).truncate().child(name))
            .on_click(cx.listener(move |this, _, window, cx| this.many_pick(at, window, cx)));
        // What has no answers says why, over the whole width.
        if r.cells.iter().all(String::is_empty) {
            let note = (!r.note.is_empty()).then(|| div().flex_1().min_w_0().truncate().text_color(rgb(DIM)).child(flat(&r.note)));
            return line.child(div().flex_1().min_w_0().child(row().min_w_0().gap_2().child(div().flex_none().text_color(rgb(color)).child(word)).children(note))).into_any_element();
        }
        // One that has some answers of the person's, and waits for the others, says so in the first place that is empty.
        let gap = r.cells.iter().position(String::is_empty).filter(|_| r.state != State::Done);
        let cells = r.cells.iter().zip(&columns[1..]).enumerate().map(|(i, (text, column))| {
            if gap == Some(i) {
                return cell(*column).text_color(rgb(color)).child(word);
            }
            let hand = r.by_hand(i).then(|| div().flex_none().size(px(5.)).rounded_full().bg(rgb(LIGHT)));
            cell(*column).child(row().min_w_0().gap(px(6.)).children(hand).child(div().min_w_0().truncate().text_color(rgb(SOFT)).child(flat(text))))
        });
        line.children(cells).into_any_element()
    }

    /// Opens a row beside the table, or closes it if it is the open one.
    fn many_pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let same = self.parts.many.table.row.as_ref().is_some_and(|o| o.at == at);
        self.many_close(window, cx);
        if same {
            return;
        }
        let Some(list) = self.parts.many.shown() else { return };
        let Some(r) = list.rows.get(at) else { return };
        let id = list.id;
        let was: Vec<String> = (0..list.spec.columns.len()).map(|i| r.cells.get(i).cloned().unwrap_or_default()).collect();
        let cells = was.iter().enumerate().map(|(i, text)| {
            let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).default_value(text.clone()));
            cx.subscribe_in(&state, window, move |this, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Blur) {
                    let text = state.read(cx).value().to_string();
                    this.many_correct(id, at, i, text, window, cx);
                }
            })
            .detach();
            state
        });
        let cells = cells.collect();
        self.parts.many.table.row = Some(Open { at, cells, was });
    }

    /// Closes the row that is read, with what was written into it.
    fn many_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.many_written(window, cx);
        self.parts.many.table.row = None;
        cx.notify();
    }

    /// Takes over what the person wrote into the open row, for its fields may be gone before they say so.
    pub(super) fn many_written(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let m = &self.parts.many;
        let (Some(id), Some(open)) = (m.open, &m.table.row) else { return };
        let (at, all): (_, Vec<_>) = (open.at, open.cells.iter().map(|c| c.read(cx).value().to_string()).collect());
        for (i, text) in all.into_iter().enumerate() {
            self.many_correct(id, at, i, text, window, cx);
        }
    }

    /// Shows what came into the open row meanwhile. Where the person is writing, that stays.
    pub(super) fn many_refill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let m = &mut self.parts.many;
        let (Some(list), Some(open)) = (m.lists.iter().find(|l| Some(l.id) == m.open), &mut m.table.row) else { return };
        let Some(row) = list.rows.get(open.at) else { return };
        for (i, (field, was)) in open.cells.iter().zip(&mut open.was).enumerate() {
            let now = row.cells.get(i).cloned().unwrap_or_default();
            if now != *was && field.read(cx).value().trim() == was.trim() {
                *was = now.clone();
                field.update(cx, |field, cx| field.set_value(now, window, cx));
            }
        }
    }

    /// Takes over what the person wrote into an answer. An empty one, or one that does not fit, goes back to what it was.
    fn many_correct(&mut self, id: u64, at: usize, column: usize, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.parts.many.table.row.as_ref().filter(|o| o.at == at && self.parts.many.open == Some(id));
        let Some((was, field)) = open.and_then(|o| Some((o.was.get(column)?.clone(), o.cells.get(column)?.clone()))) else { return };
        if text.trim() == was.trim() {
            return;
        }
        let now = match self.many_with(id, window, cx, |list| list.correct(at, column, &text)) {
            Some(Ok(())) => {
                self.many_keep(id, &[at], window, cx);
                self.parts.many.list(id).and_then(|l| l.rows.get(at)?.cells.get(column).cloned()).unwrap_or_default()
            }
            Some(Err(why)) => {
                self.fail(why, window, cx);
                was
            }
            None => return,
        };
        if let Some(old) = self.parts.many.table.row.as_mut().and_then(|o| o.was.get_mut(column)) {
            old.clone_from(&now);
        }
        if now != text {
            field.update(cx, |field, cx| field.set_value(now, window, cx));
        }
    }

    /// How wide the row beside the table is.
    fn many_side(&self) -> f32 {
        if Room::now().page <= 900. { 280. } else { 360. }
    }

    fn many_read(&self, list: &List, open: &Open, alone: bool, cx: &mut Context<Self>) -> AnyElement {
        let (id, at) = (list.id, open.at);
        let Some(r) = list.rows.get(at) else { return div().into_any_element() };
        let (word, color) = state(r.state);
        let icon = if alone { IconName::ArrowLeft } else { IconName::Close };
        let away = Button::new("many-close").ghost().small().icon(icon).tooltip("Back to the table").accessibility_label("Back to the table").on_click(cx.listener(|this, _, window, cx| this.many_close(window, cx)));
        let title = div().flex_1().min_w_0().line_clamp(3).font_weight(FontWeight::MEDIUM).child(r.label().to_string());
        let head = row().flex_none().items_start().gap_2().px_3().py(px(8.)).border_b_1().border_color(rgb(LINE)).map(|d| if alone { d.child(away).child(title.pt(px(3.))) } else { d.child(title.pt(px(3.))).child(away) });
        let fields = (list.spec.names.len() > 1).then(|| {
            col().flex_none().gap(px(3.)).children(list.spec.names.iter().zip(&r.given).skip(1).filter(|(_, text)| !text.is_empty()).map(|(name, text)| row().items_start().gap_2().child(small().flex_none().w(px(84.)).truncate().child(name.clone())).child(div().flex_1().min_w_0().text_size(px(12.)).text_color(rgb(SOFT)).child(text.clone()))))
        });
        let by = if r.by.is_empty() { String::new() } else { format!(" by {}", self.many_model(&r.by)) };
        let took = if r.tokens > 0 { format!(" · {} tokens", count(r.tokens)) } else { String::new() };
        let stands = row().flex_none().gap(px(5.)).text_size(px(12.)).child(div().flex_none().text_color(rgb(color)).child(format!("{}{}", word[..1].to_uppercase(), &word[1..]))).child(small().min_w_0().truncate().child(format!("{by}{took}").trim_start().to_string()));
        let busy = r.state == State::Works;
        let answers = list.spec.columns.iter().enumerate().zip(&open.cells).filter(|_| !busy).map(|((i, column), state)| {
            let hand = r.by_hand(i).then(|| row().gap(px(5.)).child(div().size(px(5.)).rounded_full().bg(rgb(LIGHT))).child(small().child("by you")));
            let label = row().justify_between().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(SOFT)).child(div().min_w_0().truncate().child(column.name.clone())).children(hand);
            col().flex_none().gap(px(5.)).child(label).child(Textarea::new(state).bg(rgb(INSET)))
        });
        let note = (!r.note.is_empty()).then(|| col().flex_none().gap(px(5.)).child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(SOFT)).child("Note")).child(div().text_size(px(12.5)).child(r.note.clone())));
        let body = col().id(("many-read", at)).flex_1().min_h_0().overflow_y_scroll().px_3().py_3().gap_3().child(stands).children(fields).children(answers).children(note);
        let chat = (!r.chat.is_empty()).then(|| button("many-chat", "Open the chat").ghost().on_click(cx.listener(move |this, _, window, cx| this.many_chat(id, at, window, cx))));
        let again = r.can_again().then(|| self.many_again_button(list, at, r, cx));
        let show = self.goto_button("many-goto", self.goto_row(id, &r.chat, r.given.iter().chain(&r.cells)), &r.chat, cx).map(|b| b.ghost());
        let foot = (show.is_some() || chat.is_some() || again.is_some()).then(|| row().flex_none().flex_wrap().gap_1().px_2().py(px(8.)).border_t_1().border_color(rgb(LINE)).children(show).children(chat).child(div().flex_1()).children(again));
        let side = col().h_full().bg(rgb(BODY)).child(head).child(body).children(foot);
        if alone { side.w_full() } else { side.flex_none().w(px(self.many_side())).border_l_1().border_color(rgb(LINE)) }.into_any_element()
    }

    /// Does one row again, with the same model or another one.
    fn many_again_button(&self, list: &List, at: usize, r: &Row, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (view, id) = (cx.entity(), list.id);
        let by = if r.by.is_empty() { &list.spec.model } else { &r.by };
        let others: Vec<_> = self.part_models(by).into_iter().take(6).map(|(m, _)| (format!("With {}", self.many_model(&m)), Some(m))).collect();
        let all: Vec<_> = std::iter::once((format!("With {}", self.many_model(by)), Some(by.clone()))).chain(others).collect();
        button("many-again", "Again").outline().dropdown_caret(true).dropdown_menu_with_anchor(Anchor::BottomRight, move |menu: PopupMenu, _, _| {
            all.iter().fold(menu, |menu, (name, model)| {
                let (view, model) = (view.clone(), model.clone());
                menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| {
                        this.many_close(window, cx);
                        this.many_again(id, &[at], model.as_deref(), window, cx);
                    })
                }))
            })
        })
    }

    /// Asks which answers make up a finding.
    fn many_findings(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.list(id) else { return };
        let (name, claim, address) = guessed(&list.spec);
        let mut line = |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let (program, build, base) = (line("game.exe"), line("1.0.3 3f2a9c01b7de"), line("0x140000000"));
        program.update(cx, |input, cx| input.focus(window, cx));
        self.parts.many.dialog = Some(Dialog::Findings(Match { list: id, kind: "function", name, claim, address, program, build, base, wrong: None }));
        cx.notify();
    }

    pub(super) fn many_match(&self, m: &Match, cx: &mut Context<Self>) -> AnyElement {
        let Some(list) = self.parts.many.list(m.list) else { return div().into_any_element() };
        let (view, given) = (cx.entity(), list.spec.names.len().max(1));
        let pick = |id: &'static str, now: Option<usize>, none: Option<&'static str>, set: fn(&mut Match, Option<usize>)| {
            let names = fields(&list.spec);
            // What was found out is an answer, never something that was given.
            let first = if none.is_none() { given } else { 0 };
            let label = now.and_then(|i| names.get(i).cloned()).or(none.map(Into::into)).unwrap_or_else(|| "Pick an answer".into());
            let view = view.clone();
            button(id, label).outline().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _, _| {
                let all = none.map(|n| (None, n.to_string())).into_iter().chain(names.iter().cloned().enumerate().skip(first).map(|(i, n)| (Some(i), n)));
                all.fold(menu, |menu, (value, name)| {
                    let view = view.clone();
                    menu.item(PopupMenuItem::new(name).checked(value == now).on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| {
                            if let Some(Dialog::Findings(m)) = &mut this.parts.many.dialog {
                                set(m, value);
                            }
                            cx.notify();
                        })
                    }))
                })
            })
        };
        let kinds = FOUND.iter().map(|kind| {
            chip(SharedString::from(format!("many-found-{kind}")), *kind, m.kind == *kind).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Dialog::Findings(m)) = &mut this.parts.many.dialog {
                    m.kind = kind;
                }
                cx.notify();
            }))
        });
        let line = |state: &Entity<InputState>| Input::new(state).bg(rgb(INSET)).font_family(MONO);
        let grid = || div().flex_none().grid().grid_cols(if Room::now().window <= 560. { 1 } else { 3 }).gap_3();
        let body = body("many-match")
            .child(field("Kind", chips().children(kinds)))
            .child(grid().child(field("Name", row().child(pick("many-as-name", m.name, Some("The item itself"), |m, i| m.name = i)))).child(field("What was found out", row().child(pick("many-as-claim", m.claim, None, |m, i| m.claim = i)))).child(field("Address", row().child(pick("many-as-address", m.address, Some("None"), |m, i| m.address = i)))))
            .child(grid().child(field("Program", line(&m.program))).child(field("Build", line(&m.build))).child(field("Image base", line(&m.base))));
        let n = list.counts().done;
        let save = button("many-found", format!("Save {n}")).primary().on_click(cx.listener(|this, _, window, cx| this.many_save_findings(window, cx)));
        let wrong = m.wrong.clone().map(|why| small().text_color(rgb(BAD)).child(why));
        let foot = foot().child(div().flex_1().min_w_0().children(wrong)).child(self.cancel("Cancel", cx)).child(save);
        self.modal(600., "Save as findings", "Each row that is done becomes a guess in the book, with its note as what shows it.", body, foot, cx)
    }

    fn many_save_findings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Findings(m)) = &mut self.parts.many.dialog else { return };
        let read = |state: &Entity<InputState>| state.read(cx).value().trim().to_string();
        let (program, build, base) = (read(&m.program), read(&m.build), read(&m.base));
        let Some(claim) = m.claim else {
            m.wrong = Some("Pick the answer that says what was found out.".into());
            return cx.notify();
        };
        if program.is_empty() {
            m.wrong = Some("Write which program this is about.".into());
            return cx.notify();
        }
        let (id, kind, name, address) = (m.list, m.kind, m.name, m.address);
        let Some(list) = self.parts.many.list(id) else { return };
        let given = list.spec.names.len().max(1);
        let asks: Vec<_> = list.rows.iter().filter(|r| r.state == State::Done).map(|r| {
            let own = name.map_or(r.label(), |at| in_field(r, given, at));
            let by = if r.by_hand(claim - given) { "you" } else if r.by.is_empty() { &list.spec.model } else { &r.by };
            json!({ "op": "finding_keep", "cwd": list.folder, "kind": kind, "name": own, "claim": in_field(r, given, claim), "program": program, "build": build, "address": address.map_or("", |at| in_field(r, given, at)), "image_base": base, "proof": if r.note.is_empty() { format!("A row of the list \"{}\".", list.title) } else { r.note.clone() }, "chat": r.chat, "by": by })
        }).collect();
        let told: Vec<_> = asks.iter().map(|ask| json!({ "name": ask["name"], "claim": ask["claim"] })).collect();
        let ask = json!({ "op": "many_known", "cwd": list.folder, "program": program, "rows": told });
        self.parts.many.dialog = None;
        self.ask_many(ask, window, cx, move |this, said, window, cx| match said {
            Ok(said) => {
                let known: HashSet<u64> = said["known"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
                let new = asks.into_iter().zip(0..).filter(|(_, at)| !known.contains(at)).map(|(ask, _)| ask).collect();
                this.many_keep_findings(new, known.len(), window, cx);
            }
            Err(why) => this.fail(why, window, cx),
        });
        cx.notify();
    }

    fn many_keep_findings(&mut self, asks: Vec<Value>, known: usize, window: &mut Window, cx: &mut Context<Self>) {
        let all: Vec<_> = asks.into_iter().filter_map(|ask| self.history.ask(ask)).collect();
        cx.spawn_in(window, async move |this, cx| {
            let there = if known > 0 { format!(" {} there already.", if known == 1 { "1 was".into() } else { format!("{} were", whole(known)) }) } else { String::new() };
            let (mut kept, mut wrong) = (0, None);
            for answer in all {
                match answer.await {
                    Ok(a) if a["ok"] == true => kept += 1,
                    Ok(a) => wrong = wrong.or_else(|| a["error"].as_str().map(str::to_string)),
                    Err(_) => {}
                }
            }
            let _ = this.update_in(cx, |this, window, cx| match wrong {
                Some(why) => this.fail(format!("{} saved.{there} Others could not be: {why}", many(kept, "finding")), window, cx),
                None if kept == 0 => this.say("Nothing new: all of them were there already.", window, cx),
                None => this.say(format!("{} saved as guesses.{there}", many(kept, "finding")), window, cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, List, Row, far, fields, guessed, in_field, lasts, tried, widths};
    use crate::many::rules::{Column, Phase, Spec, Stand, State, Trial};

    #[test]
    fn a_finding_takes_its_address_from_the_table_that_was_given() {
        let columns = [("What it does", Kind::Text), ("Name", Kind::Text)].map(|(name, kind)| Column { name: name.into(), kind, ..Default::default() }).to_vec();
        let spec = Spec { names: vec!["Function".into(), "Address".into()], columns, ..Default::default() };
        assert_eq!((guessed(&spec), fields(&spec).len()), ((Some(3), Some(2), Some(1)), 4));
        let r = Row { given: vec!["sub_1".into(), "0x140".into()], cells: vec!["Adds.".into(), "Add".into()], ..Default::default() };
        assert_eq!([3, 2, 1, 9].map(|at| in_field(&r, 2, at)), ["Add", "Adds.", "0x140", ""]);
        // Lines have no address, and an answer that says one goes before the item.
        let spec = Spec { names: vec!["item".into()], columns: vec![Column { name: "Answer".into(), ..Default::default() }], ..Default::default() };
        assert_eq!(guessed(&spec), (None, Some(1), None));
    }

    fn list(trials: Vec<Trial>) -> List {
        let mut rows = vec![Row { given: vec!["a".into()], ..Default::default() }; 100];
        rows.iter_mut().take(3).for_each(|r| (r.state, r.tokens) = (State::Done, 1000));
        List::new(1, "D:/x".into(), "T".into(), Spec::default(), rows, Stand { phase: Phase::Tried, upto: 3, trials, ..Default::default() })
    }

    #[test]
    fn a_trial_is_told_in_plain_words() {
        let one = Trial { agents: 1, items: 3, ms: 36_000, tokens: 3000 };
        assert_eq!(tried(&list(vec![one]), 0), "3 items took 12 s and 1.0k tokens each. The other 97 take about 97.0k tokens and 3 min.");
        let slow = Trial { agents: 4, items: 12, ms: 140_000, tokens: 12_000 };
        assert!(tried(&list(vec![one, slow]), 0).starts_with("With 4 at once an item took 12 s, with one 12 s. More agents are no faster here, so one will do."));
        let fast = Trial { agents: 4, items: 12, ms: 40_000, tokens: 12_000 };
        assert!(tried(&list(vec![one, fast]), 0).contains("an item took 3 s, with one 12 s. More agents are faster here."));
        assert_eq!(tried(&list(vec![]), 0), "97 are left.");
        assert_eq!(far(&list(vec![one]), 0), "3 of 100 · 3.0k tokens");
    }

    #[test]
    fn times_are_short() {
        assert_eq!([0, 4_400, 89_000, 90_000, 5_400_000].map(lasts), ["1 s", "4 s", "89 s", "2 min", "1 h 30 min"]);
    }

    #[test]
    fn only_columns_that_fit_are_shown() {
        let kinds = [Kind::Text, Kind::Number, Kind::YesNo, Kind::Text];
        assert_eq!([300., 420., 480., 700.].map(|page| widths(&kinds, page).len()), [2, 3, 4, 5]);
    }
}
