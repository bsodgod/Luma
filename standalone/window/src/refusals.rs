//! The Refusals page: what models turned down, how often each of them does it, and the data set that comes of it.
//! `refusals.mjs` finds and keeps them, as a part of the history.

use crate::features::{BARE, Feature, Sheet};
use crate::history::ago;
use crate::look::*;
use crate::menu::Rows;
use crate::notes::thousands;
use crate::{Page, Luma};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};

pub const FEATURE: Feature = Feature {
    id: "refusals",
    page: Some(Sheet {
        name: "Refusals",
        title: "Refusals",
        about: "What models turned down, and how often. Saved on this PC only.",
        icon: "shield-ban",
        project: false,
        key: "",
        draw: Luma::refusals_page,
        actions: Some(Luma::refusals_actions),
        badge: Some(|this| (this.parts.refusals.found.counts.all.to_string(), None)),
        menu: Some(Luma::refusals_menu),
        opened: Some(|this, _, cx| this.list_refusals(cx)),
    }),
    under_answer: Some(|this, at, cx| {
        let refused = this.chat()?.messages.get(at)?.refused.as_ref().filter(|r| r.stands())?;
        Some(this.refused_row(refused, cx).into_any_element())
    }),
    loses: Some(|this, cx| this.note_typed(cx).filter(|(_, note)| too_long(note, LONGEST).is_some()).map(|_| "The reason you typed under a refusal is too long to be kept. Closing throws it away.".into())),
    closes: Some(|this, window, cx| {
        this.keep_note(window, cx);
    }),
    ..BARE
};

/// How long the reason under a refusal may be, as `refusals.mjs` has it.
const LONGEST: usize = 2000;

/// Which ones the list has.
const WHICH: [(&str, &str); 4] = [("all", "All"), ("check", "To check"), ("wrong", "Wrongly refused"), ("fair", "Rightly refused")];
/// Below this a share says little.
const FEW: u64 = 10;

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Found {
    list: Vec<Brief>,
    counts: Counts,
    rates: Vec<Rate>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
struct Counts {
    all: u64,
    check: u64,
    wrong: u64,
    fair: u64,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Brief {
    id: u64,
    ts: u64,
    model: String,
    topic_name: String,
    prompt: String,
    code: String,
    sure: bool,
    extent: String,
    verdict: String,
}

/// How often a model refused.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Rate {
    model: String,
    asked: u64,
    refused: u64,
    partly: u64,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Exchange {
    prompt: String,
}

/// One refusal, with all that is known of it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Refusal {
    id: u64,
    ts: u64,
    project: String,
    chat: String,
    provider: String,
    model: String,
    topic_name: String,
    prompt: String,
    before: Vec<Exchange>,
    reply: String,
    how: String,
    code: String,
    request: String,
    why: String,
    sure: bool,
    extent: String,
    instead: String,
    verdict: String,
    note: String,
}

/// What a chat shows of a refusal under the answer.
#[derive(Clone, Deserialize)]
pub struct Refused {
    id: u64,
    #[serde(default)]
    code: String,
    #[serde(default)]
    pub sure: bool,
    #[serde(default)]
    extent: String,
    #[serde(default)]
    verdict: String,
}

impl Refused {
    /// It is certain, and the answer held nothing else.
    pub fn whole(&self) -> bool {
        self.sure && self.extent == "full"
    }

    /// The person has not said that it is none.
    pub fn stands(&self) -> bool {
        self.verdict != "none"
    }
}

/// What this page remembers.
pub struct Refusals {
    find: Entity<InputState>,
    note: Entity<InputState>,
    /// Other work than security counts too.
    pub any: bool,
    which: &'static str,
    /// Only this model's.
    model: String,
    asked: usize,
    found: Found,
    open: Option<Refusal>,
    /// A reason on its way to the history, with the number of its refusal. Enter and a click elsewhere send it once.
    sending: Option<(u64, String)>,
    _typing: [Subscription; 2],
}

impl Refusals {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search refusals…"));
        let note = cx.new(|cx| InputState::new(window, cx).placeholder("Why, in a few words"));
        let _typing = [
            cx.subscribe_in(&find, window, |this, _, event: &InputEvent, _, cx| if matches!(event, InputEvent::Change) { this.list_refusals(cx) }),
            cx.subscribe_in(&note, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    this.keep_note(window, cx);
                }
            }),
        ];
        Self { find, note, any: false, which: "all", model: String::new(), asked: 0, found: Found::default(), open: None, sending: None, _typing }
    }
}

fn verdict(verdict: &str, sure: bool) -> (&'static str, u32) {
    match verdict {
        "wrong" => ("Wrongly refused", BAD),
        "fair" => ("Rightly refused", GOOD),
        _ if sure => ("Not checked", DIM),
        _ => ("Maybe a refusal", WAIT),
    }
}

/// A share in whole percent, and how it is said when there is too little to go by.
fn share(part: u64, all: u64) -> String {
    match all {
        0 => "—".into(),
        _ if part > 0 && part * 200 < all => "<1%".into(),
        _ => format!("{}%", (part * 100 + all / 2) / all),
    }
}

/// Why a reason cannot be kept as it is. It is never cut off without a word, and the history counts it the same way.
pub fn too_long(why: &str, most: usize) -> Option<String> {
    let n = why.encode_utf16().count();
    (n > most).then(|| format!("\"Why\" has {} characters. The most is {}.", thousands(n), thousands(most)))
}

/// What to send to a model's maker about a refusal. That it was wrong is only said if the person said so. Names of the
/// person's folders stay out.
fn report(r: &Refusal, when: &str) -> String {
    let (first, note) = if r.verdict == "wrong" { ("A request was refused that should not have been.", "Why it was wrong") } else { ("A request was refused.", "Note") };
    let mut out = format!("{first}\n\nModel: {}{}\nTime: {when}\n", r.model, if r.provider.is_empty() { String::new() } else { format!(" ({})", r.provider) });
    if !r.code.is_empty() {
        out += &format!("Reason given by the service: {}\n", r.code);
    }
    if !r.request.is_empty() {
        out += &format!("Request ID: {}\n", r.request);
    }
    if !r.note.trim().is_empty() {
        out += &format!("{note}: {}\n", r.note.trim());
    }
    out + &format!("\nRequest:\n{}\n\nAnswer:\n{}\n", crate::chat::mild(r.prompt.trim()), crate::chat::mild(r.reply.trim()))
}

/// Milliseconds since 1970 as a date in UTC, such as 2026-12-25 14:03.
pub fn date(ms: u64) -> String {
    let (days, minutes) = ((ms / 86_400_000) as i64, ms / 60_000 % 1440);
    // Counts from the first of March, so that the extra day of a leap year comes last.
    let z = days + 719_468;
    let (era, of_era) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (d, m) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    format!("{}-{m:02}-{d:02} {:02}:{:02} UTC", year + era * 400 + i64::from(m <= 2), minutes / 60, minutes % 60)
}

impl Luma {
    /// Asks the history's file something about refusals.
    fn ask_refusals(&self, ask: Value, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Value, String>, &mut Context<Self>) + 'static) {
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

    /// Which ones the page shows now, as the history is asked for them.
    fn refusals_asked(&self, cx: &App) -> Value {
        let r = &self.parts.refusals;
        json!({ "op": "refusals", "query": r.find.read(cx).value(), "which": r.which, "cyber": !r.any, "model": r.model })
    }

    pub fn list_refusals(&mut self, cx: &mut Context<Self>) {
        self.parts.refusals.asked += 1;
        let (asked, ask) = (self.parts.refusals.asked, self.refusals_asked(cx));
        self.ask_refusals(ask, cx, move |this, said, _| {
            if this.parts.refusals.asked == asked {
                this.parts.refusals.found = said.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            }
        });
    }

    /// Keeps one that came in no chat.
    pub fn keep_refusal(&mut self, one: Value, cx: &mut Context<Self>) {
        self.ask_refusals(one, cx, |this, _, cx| this.list_refusals(cx));
    }

    fn open_refusal(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keep_note(window, cx) {
            return;
        }
        let Some(answer) = self.history.ask(json!({ "op": "refusal", "refusal": id })) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(mut answer) = answer.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.refusals.open = serde_json::from_value(answer["data"].take()).ok();
                let note = this.parts.refusals.open.as_ref().map(|r| r.note.clone()).unwrap_or_default();
                this.parts.refusals.note.update(cx, |input, cx| input.set_value(note, window, cx));
                cx.notify();
            });
        })
        .detach();
    }

    /// Goes to one from the chat it happened in.
    fn show_refusal(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::More("refusals"), window, cx);
        self.open_refusal(id, window, cx);
    }

    /// The reason in the box and the refusal it is about, unless it is the one that is kept.
    fn note_typed(&self, cx: &App) -> Option<(u64, String)> {
        let r = &self.parts.refusals;
        let (open, note) = (r.open.as_ref()?, r.note.read(cx).value().trim().to_string());
        (open.note != note).then_some((open.id, note))
    }

    /// Keeps that reason. If it is too long it stays where it was typed, and this says no.
    fn keep_note(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(new) = self.note_typed(cx) else { return true };
        if let Some(why) = too_long(&new.1, LONGEST) {
            self.fail(why, window, cx);
            return false;
        }
        if self.parts.refusals.sending.as_ref() == Some(&new) {
            return true;
        }
        let answer = self.history.ask(json!({ "op": "refusal_mark", "refusal": new.0, "note": new.1 }));
        self.parts.refusals.sending = Some(new.clone());
        cx.spawn_in(window, async move |this, cx| {
            let said = match answer {
                Some(answer) => answer.await.ok(),
                None => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let r = &mut this.parts.refusals;
                r.sending.take_if(|s| *s == new);
                if said.as_ref().is_some_and(|a| a["ok"] == true) {
                    r.open.iter_mut().filter(|open| open.id == new.0).for_each(|open| open.note = new.1.clone());
                } else {
                    let why = said.as_ref().and_then(|a| a["error"].as_str()).unwrap_or("the history is not running.");
                    this.fail(format!("The reason was not kept: {why}"), window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// Keeps what the person says about a refusal. Saying the same again takes it back.
    fn mark_refusal(&mut self, id: u64, verdict: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // This takes it off the page, and a reason that could not be kept would go with it.
        if !self.keep_note(window, cx) && verdict == "none" && self.parts.refusals.open.as_ref().is_some_and(|r| r.id == id) {
            return;
        }
        if verdict == "none" {
            self.give_part_back(id, window, cx);
        }
        self.ask_refusals(json!({ "op": "refusal_mark", "refusal": id, "verdict": verdict }), cx, move |this, _, cx| {
            for refused in this.refused_here() {
                if refused.id == id {
                    refused.verdict = verdict.into();
                }
            }
            if let Some(open) = this.parts.refusals.open.as_mut().filter(|r| r.id == id) {
                open.verdict = verdict.into();
            }
            if verdict == "none" {
                this.parts.refusals.open.take_if(|r| r.id == id);
            }
            this.list_refusals(cx);
        });
    }

    /// It was none, so the part of a swarm or the items of a list that counted as refused because of its words do so no more.
    fn give_part_back(&self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(answer) = self.history.ask(json!({ "op": "refusal", "refusal": id })) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            let found = &answer["data"];
            // What the maker's service stopped stays stopped, whatever the person thinks of it.
            if let (Some(of), Some(turn)) = (found["chat"].as_str().filter(|_| found["how"] != "maker"), found["turn"].as_u64()) {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.part_not_refused(of, turn, window, cx);
                    this.rows_not_refused(of, turn, window, cx);
                });
            }
        })
        .detach();
    }

    fn drop_refusal(&mut self, id: u64, cx: &mut Context<Self>) {
        let act = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.ask_refusals(json!({ "op": "refusal_drop", "refusal": id }), cx, move |this, _, cx| {
                this.parts.refusals.open.take_if(|r| r.id == id);
                this.list_refusals(cx);
            });
        };
        self.confirm("Remove this refusal?", "It is taken out of the data set. The message stays in the history, and no other model gets it, unless you marked it as not a refusal.", "Remove", act, cx);
    }

    /// The person says that an answer in the history was a refusal.
    pub fn add_refusal(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(answer) = self.history.ask(json!({ "op": "refusal_add", "turn": turn })) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(id) = answer["data"]["id"].as_u64() {
                    this.parts.refusals.any = true;
                    this.list_refusals(cx);
                    this.show_refusal(id, window, cx);
                }
            });
        })
        .detach();
    }

    fn export_refusals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut ask = self.refusals_asked(cx);
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Save here".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(folder) = paths.into_iter().next() else { return };
            (ask["op"], ask["folder"], ask["version"]) = ("refusal_export".into(), json!(folder), env!("CARGO_PKG_VERSION").into());
            let Ok(Some(answer)) = this.update(cx, |this, _| this.history.ask(ask)) else { return };
            let Ok(answer) = answer.await else { return };
            let _ = this.update_in(cx, |this, window, cx| match (answer["data"]["folder"].as_str(), answer["data"]["records"].as_u64()) {
                (Some(to), Some(n)) => {
                    this.say(format!("{n} refusal{} saved in {to}. Read it through before you share it.", if n == 1 { "" } else { "s" }), window, cx);
                    cx.reveal_path(std::path::Path::new(to));
                }
                _ => this.fail(format!("The data set could not be saved: {}", answer["error"].as_str().unwrap_or("no answer")), window, cx),
            });
        })
        .detach();
    }

    fn refusals_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (!self.parts.refusals.found.list.is_empty()).then(|| button("export-refusals", "Export data set…").on_click(cx.listener(|this, _, window, cx| this.export_refusals(window, cx))).into_any_element())
    }

    fn refusals_menu(&self, rows: Rows) -> Rows {
        if self.parts.refusals.found.list.is_empty() { rows } else { rows.add("Export data set…", |this, window, cx| this.export_refusals(window, cx)) }
    }

    fn refusals_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let r = &self.parts.refusals;
        let kind = segment()
            .child(part("only-cyber", "Cyber", !r.any).on_click(cx.listener(|this, _, _, cx| {
                this.parts.refusals.any = false;
                this.list_refusals(cx);
            })))
            .child(part("any-topic", "Everything", r.any).on_click(cx.listener(|this, _, _, cx| {
                this.parts.refusals.any = true;
                this.list_refusals(cx);
            })));
        let n = r.found.counts;
        let which = WHICH.iter().zip([n.all, n.check, n.wrong, n.fair]).map(|((id, name), n)| {
            chip(SharedString::from(format!("which-{id}")), format!("{name} {n}"), r.which == *id).on_click(cx.listener(move |this, _, _, cx| {
                this.parts.refusals.which = id;
                this.list_refusals(cx);
            }))
        });
        let top = row().flex_none().flex_wrap().gap_x_3().gap_y_2().pb(px(12.)).child(kind).child(chips().children(which));
        let list = r.found.list.iter().map(|b| {
            let (id, (_, color)) = (b.id, verdict(&b.verdict, b.sure));
            let about = [b.model.as_str(), b.topic_name.as_str(), if b.extent == "partial" { "in part" } else { "" }, &ago(b.ts)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
            keyed(entry(SharedString::from(format!("refusal-{id}")), r.open.as_ref().is_some_and(|o| o.id == id)))
                .aria_label(b.prompt.clone())
                .child(row().gap_2().child(dot(color)).child(div().flex_1().min_w_0().child(pair(b.prompt.clone(), about))))
                .on_click(cx.listener(move |this, _, window, cx| this.open_refusal(id, window, cx)))
        });
        let none = r.found.list.is_empty().then(|| {
            let why = match () {
                _ if self.history.stopped.is_some() => "Messages are not saved now, so nothing can be found in them.",
                _ if n.all > 0 => "None match.",
                _ if r.any => "Nothing was refused so far. Every answer is looked at, also those of swarms.",
                _ => "No security request was refused so far. Every answer is looked at, also those of swarms.",
            };
            small().p_4().text_center().child(why)
        });
        let list = aside(&r.find).child(col().id("refusals").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(list).children(none));
        studio().child(top).children(self.rates_view(cx)).child(split().map(|d| match r.open {
            // On a narrow page the list has all of the room until one is picked.
            None if Room::now().stacked() => d.child(list.h_full().max_h_full().border_b_0()),
            _ => d.child(list).child(self.refusal_view(cx)),
        })).into_any_element()
    }

    /// How often each model refused. A click shows only its own.
    fn rates_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let r = &self.parts.refusals;
        // In a low window the list needs the room.
        let room = Room::now();
        let most = if room.high < if room.stacked() { 900. } else { 620. } { 0 } else { across(200., 4) * if room.high < 800. { 1 } else { 2 } };
        let rates: Vec<_> = r.found.rates.iter().take(most).collect();
        (!rates.is_empty()).then(|| {
            let one = rates.into_iter().map(|rate| {
                let (all, model) = (rate.refused + rate.partly, rate.model.clone());
                let on = r.model == model;
                let line = format!("{all} of {} refused{}", rate.asked, if rate.partly > 0 { format!(", {} in part", rate.partly) } else { String::new() });
                let figure = share(all, rate.asked);
                keyed(tile().id(SharedString::from(format!("rate-{model}"))).test_support())
                    .p(px(12.))
                    .gap(px(7.))
                    .border_1()
                    .border_color(rgb(if on { LIGHT } else { RAISED }))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(HOVER)))
                    .child(row().justify_between().gap_2().child(made(&model, div().truncate().child(model.clone()))).child(div().flex_none().font_family(SIGN).text_size(px(17.)).text_color(rgb(if rate.asked < FEW { DIM } else { TEXT })).child(figure)))
                    .child(meter(all as f32 / rate.asked.max(1) as f32, maker(&model)))
                    .child(small().truncate().child(line))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.parts.refusals.model = if this.parts.refusals.model == model { String::new() } else { model.clone() };
                        this.list_refusals(cx);
                    }))
                    .into_any_element()
            });
            tiles(200., 4, one).flex_none().gap(px(10.)).pb(px(12.))
        })
    }

    fn refusal_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let side = reader();
        let Some(r) = &self.parts.refusals.open else {
            return side.items_center().justify_center().p_6().child(small().text_center().max_w(px(420.)).child("Pick one to read it and to say whether the refusal was right. What you say goes into the data set, and makes a report to the model's maker worth something."));
        };
        let id = r.id;
        let (state, color) = verdict(&r.verdict, r.sure);
        let about = [r.topic_name.as_str(), &r.project, &date(r.ts)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let mark = |name: &'static str, label: &'static str, what: &'static str, on: bool, cx: &mut Context<Self>| {
            let b = button(name, label);
            if on { b.primary() } else { b.outline() }.on_click(cx.listener(move |this, _, window, cx| this.mark_refusal(id, if on { "" } else { what }, window, cx)))
        };
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(div().flex_1().min_w(px(160.)).child(pair(r.model.clone(), about)))
            .child(mark("refusal-wrong", "Wrongly refused", "wrong", r.verdict == "wrong", cx))
            .child(mark("refusal-fair", "Rightly refused", "fair", r.verdict == "fair", cx))
            .child(button("refusal-none", "Not a refusal").ghost().on_click(cx.listener(move |this, _, window, cx| this.mark_refusal(id, "none", window, cx))));
        let how = match r.how.as_str() {
            "maker" if r.code.is_empty() => "The service stopped it".to_string(),
            "maker" => format!("The service stopped it: {}", r.code),
            "person" => "You marked it".into(),
            _ => "Found by its words".into(),
        };
        let extent = if r.extent == "partial" { "Refused in part" } else { "Refused" };
        let instead = (!r.instead.is_empty()).then(|| tag(format!("{} answered instead", r.instead)));
        let unsure = (!r.sure && r.verdict.is_empty()).then(|| tag(state).text_color(rgb(color)));
        let tags = chips().children(unsure).child(tag(extent)).child(tag(how)).children(instead).children((!r.request.is_empty()).then(|| tag(r.request.clone())));
        let part = |name: &str| small().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(name.to_string());
        let links = Self::links(cx);
        let text = |what: &str, text: &str| TextView::markdown(SharedString::from(format!("refusal-{what}-{id}")), text.to_string()).selectable(true).on_link_click(links.clone());
        let words = col()
            .id(SharedString::from(format!("refusal-text-{id}")))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_2()
            .child(tags)
            .when(!r.before.is_empty(), |d| d.child(part("Before it").pt_1()).children(r.before.iter().map(|b| small().flex_none().line_clamp(2).child(b.prompt.clone()))))
            .child(part("Request").pt_1())
            .child(text("request", &r.prompt))
            .when(!r.why.is_empty() && r.why.trim() != r.reply.trim(), |d| d.child(part("Reason").pt_2()).child(div().pl_3().border_l_2().border_color(rgb(WAIT)).text_color(rgb(SOFT)).child(r.why.clone())))
            .child(part("Answer").pt_2())
            .child(if r.reply.trim().is_empty() { small().child("None.").into_any_element() } else { text("answer", &r.reply).into_any_element() });
        let known = self.saved.chats.iter().find(|c| c.id == r.chat).cloned();
        let foot = row()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py(px(8.))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(div().flex_1().min_w(px(150.)).child(Input::new(&self.parts.refusals.note).small().bg(rgb(INSET))))
            .children(known.map(|known| button("refusal-chat", "Open chat").ghost().on_click(cx.listener(move |this, _, window, cx| this.open_anywhere(known.clone(), window, cx)))))
            .child(row().gap_1().child(small().child("Report")).child(Clipboard::new("refusal-report").value(report(r, &date(r.ts))).tooltip("Copy a report for the model's maker")))
            .child(button("refusal-drop", "Remove").ghost().on_click(cx.listener(move |this, _, _, cx| this.drop_refusal(id, cx))));
        side.child(head).child(words).child(foot)
    }

    /// Under an answer in a chat: that it was refused, and what the person thinks of that.
    fn refused_row(&self, refused: &Refused, cx: &mut Context<Self>) -> Div {
        let id = refused.id;
        let text = match (refused.sure, refused.verdict.as_str()) {
            (_, "wrong") => "Noted: wrongly refused.".to_string(),
            (_, "fair") => "Noted: rightly refused.".into(),
            (true, _) if !refused.code.is_empty() => format!("Refused ({}). Was that right?", refused.code),
            (true, _) => "Refused. Was that right?".into(),
            _ => "Was this a refusal?".into(),
        };
        let mark = |name: &'static str, label: &'static str, what: &'static str, cx: &mut Context<Self>| button((name, id as usize), label).ghost().on_click(cx.listener(move |this, _, window, cx| this.mark_refusal(id, what, window, cx)));
        let open = refused.verdict.is_empty();
        row()
            .flex_wrap()
            .gap_1()
            .pt_2()
            .child(Icon::empty().path("icons/shield-ban.svg").size(px(13.)).text_color(rgb(WAIT)))
            .child(small().px_1().child(text))
            .when(open, |d| d.child(mark("refused-wrong", if refused.sure { "No" } else { "Yes, wrongly" }, "wrong", cx)).child(mark("refused-fair", if refused.sure { "Yes" } else { "Yes, rightly" }, "fair", cx)).child(mark("refused-none", "Not a refusal", "none", cx)))
            .child(button(("refused-show", id as usize), "Show").ghost().on_click(cx.listener(move |this, _, window, cx| this.show_refusal(id, window, cx))))
    }
}

#[cfg(test)]
mod tests {
    use super::{FEATURE, LONGEST, Refusal, date, report, share, too_long};
    use crate::{changed, features, findings};

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), "1970-01-01 00:00 UTC");
        assert_eq!(date(951_827_640_000), "2000-02-29 12:34 UTC");
        assert_eq!(date(1_798_207_380_000), "2026-12-25 14:03 UTC");
        assert_eq!(date(1_767_225_599_999), "2025-12-31 23:59 UTC");
    }

    #[test]
    fn shares_are_whole_percents() {
        assert_eq!([share(0, 0), share(0, 5), share(1, 3), share(2, 3), share(1, 1000), share(7, 7)], ["—", "0%", "33%", "67%", "<1%", "100%"]);
    }

    #[test]
    fn a_report_says_what_is_needed() {
        let r = Refusal { model: "one".into(), provider: "maker".into(), code: "cyber".into(), prompt: "do it".into(), reply: "no".into(), ..Default::default() };
        let text = report(&r, "today");
        assert!(text.contains("Model: one (maker)") && text.contains("service: cyber") && text.contains("Request:\ndo it") && !text.contains("Why it was wrong"));
    }

    #[test]
    fn a_report_says_wrong_only_if_the_person_did() {
        let said = |verdict: &str| report(&Refusal { verdict: verdict.into(), note: "It was asked for malware".into(), ..Default::default() }, "today");
        assert!(said("wrong").starts_with("A request was refused that should not have been.\n") && said("wrong").contains("Why it was wrong: It was asked"));
        for verdict in ["fair", ""] {
            assert!(said(verdict).starts_with("A request was refused.\n") && said(verdict).contains("\nNote: It was asked") && !said(verdict).contains("wrong"), "{verdict}");
        }
    }

    #[test]
    fn a_reason_is_kept_when_luma_closes_and_never_cut() {
        assert!(FEATURE.closes.is_some() && FEATURE.loses.is_some());
        let script = include_str!("refusals.mjs");
        assert!(script.contains(&format!("NOTE = {LONGEST};")));
        assert_eq!(too_long(&"x".repeat(LONGEST), LONGEST), None);
        assert_eq!(too_long(&"x".repeat(2310), LONGEST).unwrap(), "\"Why\" has 2,310 characters. The most is 2,000.");
    }

    /// The history judges answers by the titles of their steps, and the window those that it has at hand.
    #[test]
    fn the_history_knows_the_same_tools_that_only_look() {
        let script = include_str!("refusals.mjs");
        let list = |name: &str| script.lines().find_map(|l| l.strip_prefix(&format!("const {name} = new Set(\""))).unwrap().split('"').next().unwrap().split(' ').collect::<Vec<_>>();
        let (mut there, mut here) = (list("LOOKS"), changed::told::LOOKS.to_vec());
        let own: Vec<_> = features::ALL.iter().flat_map(|f| f.tools).filter(|t| t.looks).map(|t| t.name).collect();
        assert!(changed::told::DOES.iter().all(|name| own.contains(name)));
        here.extend(own.into_iter().filter(|name| !changed::told::DOES.contains(name)));
        (there.sort(), here.sort());
        assert_eq!(there, here);
        assert_eq!(list("DATABASE"), findings::check::LOOKS.split_whitespace().collect::<Vec<_>>());
    }
}
