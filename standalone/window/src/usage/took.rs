//! What the chats and swarms took: how much, when, and which model, account, folder, chat or swarm the most.
//! `usage.mjs` adds it up from the history.

use super::told::name;
use crate::history::Said;
use crate::look::*;
use crate::{Page, Luma, features};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Span {
    Today,
    #[default]
    Week,
    Month,
    All,
}

pub const SPANS: [(Span, &str); 4] = [(Span::Today, "Today"), (Span::Week, "7 days"), (Span::Month, "30 days"), (Span::All, "All")];

/// What the answers are counted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    #[default]
    Model,
    Account,
    Folder,
    Chat,
    Swarm,
}

pub const BYS: [(By, &str); 5] = [(By::Model, "Model"), (By::Account, "Account"), (By::Folder, "Folder"), (By::Chat, "Chat"), (By::Swarm, "Swarm")];

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Sum {
    pub answers: u64,
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    /// New and written tokens of each model.
    by: BTreeMap<String, u64>,
}

impl Sum {
    pub fn weight(&self) -> u64 {
        self.input + self.output
    }

    /// How much is by which maker, by color, the most first.
    pub fn colors(&self) -> Vec<(u32, u64)> {
        let mut all: Vec<(u32, u64)> = vec![];
        for (model, n) in &self.by {
            match all.iter_mut().find(|(color, _)| *color == maker(model)) {
                Some((_, sum)) => *sum += n,
                None => all.push((maker(model), *n)),
            }
        }
        all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        all
    }

    /// The same in the order of `total`, so that each maker has its place in every column of the chart: the largest at the foot.
    pub fn upward(&self, total: &Sum) -> Vec<(u32, u64)> {
        let (order, mut all) = (total.colors(), self.colors());
        all.retain(|(_, n)| *n > 0);
        all.sort_by_key(|(color, _)| std::cmp::Reverse(order.iter().position(|(c, _)| c == color)));
        all
    }

    pub fn words(&self) -> String {
        format!("{} · {} new · {} cached · {} written", many(self.answers, "answer"), count(self.input), count(self.cached), count(self.output))
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub name: String,
    /// What stands under it.
    pub short: String,
    #[serde(flatten)]
    pub sum: Sum,
}

/// One model, account, folder, chat or swarm.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct One {
    pub key: String,
    pub name: String,
    /// The last message of a chat, for one that is no longer listed.
    #[serde(rename = "ref")]
    last: String,
    project: String,
    #[serde(flatten)]
    pub sum: Sum,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Group {
    pub list: Vec<One>,
    /// How many are not in the list, and what they took together.
    pub more: u64,
    pub rest: Sum,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Took {
    step: String,
    pub bars: Vec<Bar>,
    pub total: Sum,
    pub refused: u64,
    pub deleted: bool,
    pub groups: BTreeMap<String, Group>,
}

impl Took {
    pub fn group(&self, by: By) -> Group {
        let key = BYS.iter().find(|(one, _)| *one == by).map(|(_, name)| name.to_lowercase()).unwrap_or_default();
        self.groups.get(&key).cloned().unwrap_or_default()
    }
}

/// Only what one model or one account took.
#[derive(Clone, PartialEq, Serialize)]
pub struct Only {
    by: By,
    key: String,
    #[serde(skip)]
    name: String,
}

pub fn many(n: u64, one: &str) -> String {
    format!("{} {one}{}", count(n), if n == 1 { "" } else { "s" })
}

pub fn share(part: u64, all: u64) -> String {
    match all {
        0 => String::new(),
        _ if part > 0 && part * 200 < all => "<1%".into(),
        _ => format!("{}%", (part * 100 + all / 2) / all),
    }
}

/// What the kinds are called when there is more than one.
pub fn kinds(by: By, n: u64) -> String {
    many(n, match by {
        By::Model => "more model",
        By::Account => "more account",
        By::Folder => "more folder",
        By::Chat => "more chat",
        By::Swarm => "more swarm",
    })
}

/// A bar whose parts are as long as each maker's share of it.
fn stacked(sum: &Sum, most: u64) -> Div {
    let whole = sum.weight() as f32 / most.max(1) as f32;
    let parts = sum.colors().into_iter().filter(|(_, n)| *n > 0).map(|(color, n)| div().h_full().flex_basis(px(0.)).flex_grow(n as f32).bg(rgb(color)));
    let filled = row().h_full().rounded_full().overflow_hidden().w(relative(whole.clamp(0., 1.))).when(whole > 0., |d| d.min_w(px(6.))).children(parts);
    div().h(px(6.)).w_full().rounded_full().overflow_hidden().bg(rgb(HOVER)).child(filled)
}

/// The days, or the hours of one: how much was read anew and written in each.
fn chart(took: &Took) -> Div {
    let room = Room::now();
    let most = took.bars.iter().map(|b| b.sum.weight()).max().unwrap_or_default().max(1);
    let wide = (room.page - if room.tight() { 20. } else { 44. }) / took.bars.len().max(1) as f32;
    // As many have a name under them as fit.
    let every = (44. / wide).ceil().max(1.) as usize;
    let bars = took.bars.iter().enumerate().map(|(i, b)| {
        let tip = if b.sum.answers == 0 { format!("{}: nothing", b.name) } else { format!("{}: {}", b.name, b.sum.words()) };
        let parts = b.sum.upward(&took.total).into_iter().map(|(color, n)| div().w_full().flex_basis(px(0.)).flex_grow(n as f32).bg(rgb(color)));
        let filled = col().w_full().rounded_t(px(2.)).overflow_hidden().h(relative(b.sum.weight() as f32 / most as f32)).when(b.sum.weight() > 0, |d| d.min_h(px(2.))).children(parts);
        let gap = if wide < 12. { 1. } else { 3. };
        col().id(("used-bar", i)).flex_1().min_w_0().h_full().justify_end().px(px(gap)).hover(|d| d.bg(rgb(RAISED))).tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)).child(col().w_full().max_w(px(44.)).mx_auto().h_full().justify_end().child(filled))
    });
    let names = took.bars.iter().enumerate().map(|(i, b)| {
        let fits = i % every == 0 && (i as f32 * wide + 40. < wide * took.bars.len() as f32 || every == 1);
        let name = fits.then(|| small().text_size(px(11.)).whitespace_nowrap().child(b.short.clone()));
        div().flex_1().min_w_0().h(px(16.)).when(every == 1, |d| d.flex().justify_center()).children(name)
    });
    let step = match took.step.as_str() {
        "hour" => "New and written tokens by hour",
        "week" => "New and written tokens by week",
        "month" => "New and written tokens by month",
        _ => "New and written tokens by day",
    };
    let about = row().justify_between().gap_2().child(small().truncate().child(step)).child(small().flex_none().child(format!("most: {}", count(most))));
    col().flex_none().gap(px(4.)).pt(px(6.)).child(about).child(row().h(px(if room.tight() { 72. } else { 96. })).border_b_1().border_color(rgb(LINE)).children(bars)).child(row().children(names))
}

impl Luma {
    /// Adds up again what is on the page. An answer to what was asked before that is left out.
    pub(super) fn add_up(&mut self, cx: &mut Context<Self>) {
        self.usage.asked += 1;
        let asked = self.usage.asked;
        let ask = json!({ "op": "usage", "span": self.usage.kept.now.span, "only": self.usage.only });
        self.ask_usage(ask, cx, move |this, said, _| {
            if this.usage.asked == asked {
                match said.and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())) {
                    Ok(took) => (this.usage.took, this.usage.failed) = (Some(took), None),
                    Err(why) => this.usage.failed = Some(why),
                }
            }
        });
    }

    pub(super) fn ask_usage(&self, ask: Value, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Value, String>, &mut Context<Self>) + 'static) {
        let Some(answer) = self.history.ask(ask) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(mut answer) = answer.await else { return };
            let said = if answer["ok"] == true { Ok(answer["data"].take()) } else { Err(answer["error"].as_str().unwrap_or("That did not work.").to_string()) };
            let _ = this.update(cx, |this, cx| {
                then(this, said, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn set_span(&mut self, span: Span, window: &mut Window, cx: &mut Context<Self>) {
        self.usage.kept.now.span = span;
        if let Err(why) = self.usage.kept.save() {
            self.fail(why, window, cx);
        }
        self.add_up(cx);
        cx.notify();
    }

    fn narrow(&mut self, only: Option<Only>, cx: &mut Context<Self>) {
        self.usage.by = match (&only, &self.usage.only) {
            // One model alone says nothing about models, so this shows where it was used.
            (Some(_), _) => By::Folder,
            (None, Some(old)) => old.by,
            _ => self.usage.by,
        };
        self.usage.only = only;
        self.add_up(cx);
        cx.notify();
    }

    /// The part of the page about what chats and swarms took.
    pub(super) fn took(&self, cx: &mut Context<Self>) -> Div {
        let u = &self.usage;
        let spans = SPANS.map(|(span, label)| keyed(part(SharedString::from(format!("used-{label}")), label, u.kept.now.span == span)).on_click(cx.listener(move |this, _, window, cx| this.set_span(span, window, cx))));
        let page = col().child(section("Chats and swarms", segment().children(spans)).pt_0());
        if let Some(why) = self.history.stopped.clone().or_else(|| u.failed.clone().map(Into::into)) {
            return page.child(empty(why));
        }
        let Some(took) = &u.took else { return page.child(empty("Adding up…")) };
        if took.total.answers == 0 && u.only.is_none() {
            let none = match u.kept.now.span {
                Span::Today => "No answers today. What chats and swarms use shows here.",
                Span::Week => "No answers in the last 7 days.",
                Span::Month => "No answers in the last 30 days.",
                Span::All => "No answers yet. What chats and swarms use shows here.",
            };
            return page.child(empty(none));
        }
        let sum = &took.total;
        let figure = |n: u64, label: &'static str| (count(n), label.into(), TEXT);
        let figures = figures(vec![figure(sum.answers, "Answers"), figure(sum.input, "New tokens"), figure(sum.cached, "Cached tokens"), figure(sum.output, "Written tokens"), figure(took.refused, "Refused")]);
        let bys = BYS.map(|(by, label)| {
            keyed(part(SharedString::from(format!("used-by-{label}")), label, u.by == by)).on_click(cx.listener(move |this, _, _, cx| {
                this.usage.by = by;
                cx.notify();
            }))
        });
        let only = u.only.as_ref().map(|only| {
            let every = button("used-only", format!("Only {}", only.name)).icon(IconName::Close).accessibility_label(format!("Show all again, not only {}", only.name)).outline();
            every.on_click(cx.listener(|this, _, _, cx| this.narrow(None, cx)))
        });
        let choice = div().flex().flex_wrap().items_center().gap_2().pt(px(16.)).pb(px(10.)).child(segment().children(bys)).children(only);
        let deleted = (took.deleted && u.kept.now.span == Span::All).then(|| small().child("Without what you deleted from the history."));
        let refused = (took.refused > 0).then(|| {
            button("used-refused", "See what was refused").ghost().on_click(cx.listener(|this, _, window, cx| {
                // All that were counted, and not only those about security.
                this.parts.refusals.any = true;
                this.go(Page::More("refusals"), window, cx);
            }))
        });
        let foot = (deleted.is_some() || refused.is_some()).then(|| row().flex_wrap().justify_between().gap_2().pt(px(6.)).child(div().children(deleted)).children(refused));
        page.child(figures).child(chart(took)).child(choice).child(self.took_most(took, cx)).children(foot)
    }

    /// Who took the most, in one panel.
    fn took_most(&self, took: &Took, cx: &mut Context<Self>) -> Div {
        let (by, all) = (self.usage.by, took.total.weight());
        let group = took.group(by);
        if group.list.is_empty() {
            return empty(match by {
                By::Swarm => "No swarm worked in this time.",
                By::Chat => "No chat worked in this time.",
                _ => "Nothing to show.",
            });
        }
        let most = group.list.first().map_or(0, |one| one.sum.weight()).max(group.rest.weight());
        let mut rows: Vec<_> = group.list.iter().enumerate().map(|(i, one)| self.took_line(i, by, one, (most, all), cx)).collect();
        if group.more > 0 {
            rows.push(took_row(kinds(by, group.more), &group.rest, (most, all), None).into_any_element());
        }
        // Down first and then across, so that the order reads like a list.
        let half = if Room::now().page <= 780. { rows.len() } else { rows.len().div_ceil(2) };
        let right = rows.split_off(half);
        let column = |rows: Vec<AnyElement>| col().flex_1().flex_basis(px(0.)).min_w_0().gap(px(2.)).children(rows);
        panel().min_w_0().px(px(6.)).py(px(6.)).child(div().flex().items_start().gap(px(8.)).child(column(rows)).when(!right.is_empty(), |d| d.child(column(right))))
    }

    fn took_line(&self, i: usize, by: By, one: &One, of: (u64, u64), cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.snapshot;
        let title = self.took_name(by, one);
        let more = (by == By::Account).then(|| {
            let (paid, left) = (s.paid(&one.key), s.left(&one.key));
            let between = if paid.is_empty() || left.is_none() { "" } else { " · " };
            row().flex_none().child(small().child(format!("{paid}{between}"))).children(left.map(|left| small().text_color(rgb(left.color())).child(left.short())))
        });
        let row = took_row(title.clone(), &one.sum, of, more);
        let Some(act) = self.took_act(by, one, &title) else { return row.into_any_element() };
        let says = format!("{title}: {}", one.sum.words());
        keyed(row.id(("used-by", i)))
            .test_support().aria_label(says).cursor_pointer().hover(|d| d.bg(rgb(HOVER)))
            .on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                // The second half of a double click lands on what stands there next.
                if click.click_count() < 2 {
                    act(this, window, cx);
                }
            }))
            .into_any_element()
    }

    /// What the person calls it.
    pub(super) fn took_name(&self, by: By, one: &One) -> String {
        let named = match by {
            By::Model => one.key.clone(),
            By::Account if one.key.is_empty() => "Older answers, account not noted".into(),
            By::Account => name(&self.state.snapshot, &one.key).to_string(),
            By::Folder => folder(&one.name),
            By::Chat => match one.key.strip_prefix('.') {
                Some(id) => format!("{}, in the background", features::sheet(id).map_or_else(|| first_large(id), |sheet| sheet.name.to_string())),
                None => self.saved.chats.iter().find(|c| c.id == one.key).map_or_else(|| one.name.clone(), |c| c.title.clone()),
            },
            By::Swarm => self.board.find(&one.key).map_or_else(|| one.name.clone(), |s| s.goal.clone()),
        };
        let line = named.trim().lines().next().unwrap_or_default().to_string();
        if line.is_empty() { "Without a name".into() } else { line }
    }

    /// What a click on it does, if there is something to open.
    fn took_act(&self, by: By, one: &One, title: &str) -> Option<Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>> {
        let key = one.key.clone();
        match by {
            By::Model | By::Account if self.usage.only.as_ref().is_some_and(|only| only.by == by) => None,
            By::Model | By::Account => {
                let only = Only { by, key, name: title.into() };
                Some(Box::new(move |this, _, cx| this.narrow(Some(only.clone()), cx)))
            }
            By::Folder => {
                let path = self.as_opened(&one.name);
                std::path::Path::new(&path).is_absolute().then(|| Box::new(move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| this.open_used(&path, window, cx)) as _)
            }
            By::Chat if key.starts_with('.') => features::ALL.iter().find(|f| f.id == &key[1..] && f.page.is_some()).map(|f| Box::new(move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| this.go(Page::More(f.id), window, cx)) as _),
            By::Chat if self.saved.chats.iter().any(|c| c.id == key) => Some(Box::new(move |this, window, cx| this.open_work(&key, window, cx))),
            By::Chat => {
                let (last, project) = (one.last.clone(), self.as_opened(&one.project));
                Some(Box::new(move |this, window, cx| {
                    if this.saved.project.as_ref() != Some(&project) {
                        this.open_project(&project, window, cx);
                    }
                    // Its folder is gone too, and that was said.
                    if this.saved.project.as_ref() != Some(&project) {
                        return;
                    }
                    this.open_said(Said { id: last.clone(), chat: key.clone(), ..Default::default() }, window, cx);
                }))
            }
            By::Swarm => self.board.find(&key).is_some().then(|| Box::new(move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| this.open_work(&key, window, cx)) as _),
        }
    }

    /// A folder of the history as the person opened it: with their spelling, or a folder in it.
    fn as_opened(&self, path: &str) -> String {
        let (whole, inside) = (path.to_lowercase(), format!("{}\\", path.to_lowercase()));
        let known = |same: &dyn Fn(&str) -> bool| self.saved.projects.iter().find(|p| same(&p.to_lowercase())).cloned();
        known(&|p| p == whole).or_else(|| known(&|p| p.starts_with(&inside))).unwrap_or_else(|| path.into())
    }

    fn open_used(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        // In the folder that is open already, the chat on screen stays.
        if self.saved.project.as_deref() != Some(path) {
            self.open_project(path, window, cx);
        }
        if self.saved.project.as_deref() == Some(path) {
            self.go(Page::Chat, window, cx);
        }
    }
}

fn first_large(word: &str) -> String {
    let mut all = word.chars();
    all.next().map(|c| c.to_uppercase().chain(all).collect()).unwrap_or_default()
}

/// One line: its name, how much of all that is, and the bar.
fn took_row(title: String, sum: &Sum, (most, all): (u64, u64), more: Option<Div>) -> Div {
    let amount = [count(sum.weight()), share(sum.weight(), all)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
    col()
        .px(px(8.))
        .py(px(7.))
        .gap(px(5.))
        .rounded(px(6.))
        .child(row().justify_between().gap_2().text_size(px(12.)).child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(title)).child(small().flex_none().text_color(rgb(SOFT)).child(amount)))
        .child(stacked(sum, most))
        .child(row().justify_between().gap_2().child(small().min_w_0().truncate().child(sum.words())).children(more))
}

#[cfg(test)]
mod tests {
    use super::{By, Only, Span, Sum, Took, first_large, kinds, many, share};
    use crate::look::maker;
    use serde_json::json;

    #[test]
    fn shares_and_counts_read_well() {
        assert_eq!([share(1, 1000), share(0, 10), share(1, 3), share(5, 0)], ["<1%", "0%", "33%", ""]);
        assert_eq!([many(1, "answer"), many(0, "answer"), kinds(By::Chat, 12)], ["1 answer", "0 answers", "12 more chats"]);
        assert_eq!(first_large("many"), "Many");
    }

    #[test]
    fn a_maker_has_one_part_of_a_bar() {
        let sum: Sum = serde_json::from_value(json!({ "input": 60, "output": 40, "by": { "claude-opus-4-8": 30, "claude-haiku-5-5": 50, "gpt-5.5": 20 } })).unwrap();
        assert_eq!(sum.colors(), [(maker("claude"), 80), (maker("gpt"), 20)]);
        assert_eq!(sum.weight(), 100);
        let day: Sum = serde_json::from_value(json!({ "by": { "claude-opus-4-8": 1, "gpt-5.5": 9, "mock": 0 } })).unwrap();
        assert_eq!(day.upward(&sum), [(maker("gpt"), 9), (maker("claude"), 1)]);
    }

    #[test]
    fn what_the_history_says_is_read() {
        let took: Took = serde_json::from_value(json!({ "step": "day", "bars": [{ "name": "Fri, Dec 25", "short": "Fri", "answers": 2, "input": 5, "cached": 0, "output": 1, "by": {} }], "total": { "answers": 2 }, "refused": 1, "deleted": false, "groups": { "chat": { "list": [{ "key": "a", "name": "Fix it", "ref": "turn:9", "project": "x", "answers": 2 }], "more": 3, "rest": { "answers": 4 } } } })).unwrap();
        let chats = took.group(By::Chat);
        assert_eq!((took.bars[0].sum.input, chats.list[0].last.as_str(), chats.list[0].sum.answers, chats.more, chats.rest.answers), (5, "turn:9", 2, 3, 4));
        assert!(took.group(By::Swarm).list.is_empty());
        assert_eq!(serde_json::to_value(Only { by: By::Account, key: "anthropic".into(), name: "Claude".into() }).unwrap(), json!({ "by": "account", "key": "anthropic" }));
        assert_eq!(serde_json::to_value(Span::default()).unwrap(), "week");
    }
}
