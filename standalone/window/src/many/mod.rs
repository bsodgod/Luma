//! One job over a long list: a table that fills itself in while many agents work through it. `items.rs` reads what is to
//! be worked on, `rules.rs` says what happens next, `words.rs` what the agents are told and what they may answer, `form.rs`
//! asks what to do, `view.rs` shows it, `told.rs` tells a phone, and `many.mjs` keeps it with the history.

mod form;
mod items;
mod rules;
mod told;
mod view;
mod words;

use crate::board::wait::{by_key, full, seller};
use crate::board::now;
use crate::chat::Chat;
use crate::chat::start::Start;
use crate::features::{BARE, Call, Event, Feature, HostTool, Phone, Sheet, losses};
use crate::notice::{News, wanted};
use crate::omp::{Ask, Effort, Kind as Asks, Mode};
use crate::saved::Known;
use crate::squad::{Fault, Outcome, State as Ended};
use crate::{Page, Luma};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rules::{How, List, Next, Pause, Phase, Row, Spec, Stand, State, Why, Work};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

pub const ID: &str = "many";

pub const FEATURE: Feature = Feature {
    id: ID,
    page: Some(Sheet {
        name: "Long list",
        title: "Long list",
        about: "One job, done for every item of a list by many agents.",
        icon: "table-2",
        project: true,
        key: "",
        draw: Luma::many_page,
        actions: Some(Luma::many_actions),
        badge: Some(Luma::many_badge),
        menu: Some(|_, rows| rows.add("New list", |this, window, cx| this.many_new(None, window, cx))),
        opened: Some(Luma::many_look),
    }),
    start: Some(Luma::many_start),
    beat: Some(Luma::many_beat),
    news: Some(Luma::many_news),
    dialog: Some((Luma::many_dialog, |this| this.parts.many.close())),
    phone: Some(Phone { told: Luma::told_many, act: Luma::many_from_phone }),
    pressed: Some(|this, tag, _, window, cx| {
        if let Some(id) = tag.strip_prefix("many-").and_then(|id| id.parse().ok()) {
            this.many_show(id, window, cx);
        }
    }),
    rows: Some(Luma::many_waits),
    on_page: Some(|this, row| this.parts.many.open.is_some_and(|id| row == format!("{ID}-{id}"))),
    loses: Some(|this, cx| this.parts.many.loses(cx)),
    // What is at work is not written down as such, so it waits the next time.
    closes: Some(|this, window, cx| {
        this.many_written(window, cx);
        this.parts.many.lists.clear();
    }),
    tools: &[HostTool {
        name: "result",
        label: "Hand in",
        about: "Hand in the answers for items of the list, one row for each item.",
        takes: || COLUMNS.with_borrow(|columns| words::takes(columns)),
        looks: true,
        whose: is_mine,
        run: |this, call, args, window, cx| this.many_result(&call, args, window, cx),
    }],
    asked: Some(Luma::many_asked),
    ..BARE
};

/// An agent whose rows did not fit so often for the same items is let go.
const WRONG: u8 = 6;
/// An agent that says nothing for so long is stopped, in milliseconds.
const SILENT: u64 = 15 * 60_000;
/// Rows that could not be written down are tried again this often, in milliseconds.
const AGAIN: u64 = 30_000;

/// The notice that something of a list could not be saved. It stays until that is over.
struct NotSaved;
/// Programs of agents that began so lately have not taken all of their memory yet.
const YOUNG: u64 = 20_000;
/// So many begin at once. The others follow, when it shows what these take.
const TOGETHER: usize = 2;
/// Tokens a model can take in if nobody knows.
const WINDOW: u64 = 100_000;

thread_local! {
    /// The columns of the list whose agent starts next. A tool is told to a chat while that starts, and nowhere else.
    static COLUMNS: RefCell<Vec<rules::Column>> = const { RefCell::new(vec![]) };
}

fn is_mine(chat: &Known) -> bool {
    chat.hidden && chat.origin == ID
}

/// A list that is kept, without its rows.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Brief {
    id: u64,
    title: String,
    state: Stand,
    counts: BTreeMap<String, usize>,
}

impl Brief {
    /// How many rows are through, and how many there are.
    fn stands(&self) -> (usize, usize) {
        let all = self.counts.values().sum();
        (all - self.counts.get("waits").copied().unwrap_or(0), all)
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Whole {
    id: u64,
    title: String,
    folder: String,
    spec: Spec,
    state: Stand,
    rows: Vec<Row>,
}

pub struct Many {
    /// Those of the open folder, the newest first.
    briefs: Vec<Brief>,
    /// Those in memory: the one on the page, and all that work, go on by themselves or wait for the person, in whichever
    /// folder.
    lists: Vec<List>,
    /// The one on the page.
    open: Option<u64>,
    /// The history could not say yet which there are.
    stale: bool,
    /// There is no memory for even one agent.
    short: bool,
    /// When it looked after the agents last.
    beat: u64,
    /// Lists of which an agent asks the person something. They were told.
    asking: Vec<u64>,
    table: view::Table,
    dialog: Option<form::Dialog>,
    /// What was typed before a click beside the dialog, one for each list.
    left: Vec<form::Form>,
}

impl Many {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search the table…"));
        cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }).detach();
        Self { briefs: vec![], lists: vec![], open: None, stale: true, short: false, beat: 0, asking: vec![], table: view::Table::new(find), dialog: None, left: vec![] }
    }

    fn list(&self, id: u64) -> Option<&List> {
        self.lists.iter().find(|l| l.id == id)
    }

    fn list_mut(&mut self, id: u64) -> Option<&mut List> {
        self.lists.iter_mut().find(|l| l.id == id)
    }

    /// The one on the page.
    fn shown(&self) -> Option<&List> {
        self.list(self.open?)
    }

    /// The list that a chat works for.
    fn of(&self, chat: &str) -> Option<u64> {
        self.lists.iter().find(|l| l.agents.iter().any(|a| a.chat == chat)).map(|l| l.id)
    }

    /// Whether one of them goes on by itself later.
    pub fn waits_alone(&self) -> bool {
        self.lists.iter().any(List::waits_alone)
    }

    /// When the lists go on that do so by themselves.
    pub fn go_on_at(&self) -> impl Iterator<Item = u64> {
        self.lists.iter().filter_map(|l| l.stand.pause.as_ref().filter(|p| p.alone)?.until)
    }

    /// What is lost if Luma ends now.
    fn loses(&self, cx: &App) -> Option<String> {
        let open = match &self.dialog {
            Some(form::Dialog::New(form)) => Some(&**form),
            _ => None,
        };
        let writes = open.into_iter().chain(&self.left).any(|form| form.typed(cx)).then(|| "The long list you are writing is not saved. Closing throws it away.".into());
        let owes = self.lists.iter().find(|l| l.unwritten()).map(|l| format!("What was done last in the list {} could not be saved. Closing throws it away.", l.title));
        let waits = self.waits_alone().then(|| "A long list is set to go on by itself later. It cannot while Luma is closed.".into());
        losses([writes, owes, waits])
    }

    /// Lets go of lists that nobody looks at and that have nothing to do, nor wait for the person or the disk.
    fn tidy(&mut self) {
        let open = self.open;
        self.lists.retain(|l| stays(l, open));
    }

    /// Takes in a list that was read, unless it is here by now.
    fn put(&mut self, w: Whole) {
        if self.list(w.id).is_none() {
            self.lists.push(List::new(w.id, w.folder, w.title, w.spec, w.rows, w.state));
        }
    }
}

fn stays(list: &List, open: Option<u64>) -> bool {
    Some(list.id) == open || list.works() || list.waits_alone() || list.stand.needs_person() || list.owes()
}

/// Memory that is free, in megabytes.
fn free_memory() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the structure is plain numbers, for which zeros are fine.
    let mut now: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    now.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: it gets a structure of its own kind that says how large it is, and writes nothing else.
    if unsafe { GlobalMemoryStatusEx(&mut now) } == 0 { 0 } else { now.ullAvailPhys / (1024 * 1024) }
}

fn effort(route: &str) -> Effort {
    match route {
        "" => Effort::Auto,
        "fast" | "low" => Effort::Quick,
        "deep" | "high" => Effort::Careful,
        _ => Effort::Normal,
    }
}

fn provider(model: &str) -> &str {
    model.split('/').next().unwrap_or_default()
}

/// The model's own name.
fn short(model: &str) -> &str {
    model.rsplit('/').next().unwrap_or(model)
}

/// The tokens that the last answer of a chat took so far.
fn used(chats: &[Chat], chat: &str) -> u64 {
    chats.iter().find(|c| c.known.id == chat).and_then(Chat::outcome).map_or(0, |o| o.tokens.0 + o.tokens.1 + o.tokens.2)
}

fn many(n: usize, one: &str) -> String {
    format!("{} {one}{}", whole(n), if n == 1 { "" } else { "s" })
}

/// 5000 as "5,000".
fn whole(n: usize) -> String {
    let digits = n.to_string();
    let comma = |i: usize| i > 0 && (digits.len() - i) % 3 == 0;
    digits.char_indices().flat_map(|(i, c)| comma(i).then_some(',').into_iter().chain([c])).collect()
}

impl Luma {
    /// Asks the history's file something about lists.
    fn ask_many(&mut self, ask: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static) {
        let Some(answer) = self.history.ask(ask) else { return then(self, Err("The lists are kept with the history, and that is not running.".into()), window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let said = match answer.await {
                Ok(mut answer) if answer["ok"] == true => Ok(answer["data"].take()),
                Ok(answer) => Err(answer["error"].as_str().unwrap_or("That did not work.").to_string()),
                Err(_) => Err("The history ended before it answered.".into()),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                then(this, said, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Agents do not go on after a start, so what they left in the list of chats goes.
    fn many_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.saved.chats.len();
        self.saved.chats.retain(|c| !is_mine(c));
        if self.saved.chats.len() < before {
            self.save(window, cx);
        }
        self.many_look(window, cx);
    }

    /// Reads one list.
    fn many_fetch(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Whole, String>, &mut Window, &mut Context<Self>) + 'static) {
        self.ask_many(json!({ "op": "many_read", "job": id }), window, cx, |this, said, window, cx| then(this, said.and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())), window, cx));
    }

    /// Reads those that wait for the person, whichever folder they are in. One that was at work when Luma was closed does,
    /// too.
    fn many_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_many(json!({ "op": "many_stands" }), window, cx, |this, said, window, cx| {
            let all: Vec<(u64, Stand)> = said.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            for (id, _) in all.iter().filter(|(_, s)| s.needs_person() || s.phase == Phase::Works) {
                this.many_fetch(*id, window, cx, |this, said, _, _| said.into_iter().for_each(|w| this.parts.many.put(w)));
            }
        });
    }

    /// Reads which lists this folder has, and opens the newest if none is open.
    fn many_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.parts.many.stale) {
            self.many_find(window, cx);
        }
        let Some(folder) = self.saved.project.clone() else { return self.parts.many.briefs.clear() };
        self.ask_many(json!({ "op": "many_list", "cwd": folder }), window, cx, move |this, said, window, cx| {
            if this.saved.project.as_ref() != Some(&folder) {
                return;
            }
            // The history may not have started yet, so it is asked again.
            this.parts.many.stale = said.is_err();
            this.parts.many.briefs = said.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            let m = &this.parts.many;
            if m.open.is_none_or(|open| !m.briefs.iter().any(|b| b.id == open)) {
                let first = m.briefs.first().map(|b| b.id);
                this.many_open(first, window, cx);
            }
        });
    }

    /// Puts a list on the page.
    fn many_open(&mut self, id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.many.open != id {
            self.many_written(window, cx);
            self.parts.many.open = id;
            self.parts.many.table.reset(window, cx);
        }
        let m = &mut self.parts.many;
        m.tidy();
        cx.notify();
        let Some(id) = id.filter(|id| m.list(*id).is_none()) else { return };
        self.many_fetch(id, window, cx, move |this, whole, window, cx| {
            let m = &mut this.parts.many;
            // Another one may be open by now.
            if m.open != Some(id) {
                return;
            }
            match whole {
                Ok(w) => m.put(w),
                Err(why) => {
                    m.open = None;
                    this.fail(format!("This list could not be read: {why}"), window, cx);
                }
            }
        });
    }

    /// Goes to a list from somewhere else, such as a notice.
    fn many_show(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.parts.many.list(id).map(|l| l.folder.clone()) else {
            // It is over, and nobody looked at it. It is read once more in its own folder.
            return self.many_fetch(id, window, cx, move |this, said, window, cx| match said {
                Ok(w) => this.many_go_to(id, &w.folder, window, cx),
                Err(why) => this.fail(why, window, cx),
            });
        };
        self.many_go_to(id, &folder, window, cx);
    }

    fn many_go_to(&mut self, id: u64, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.in_folder(folder, window, cx, move |this, window, cx| {
            this.go(Page::More(ID), window, cx);
            this.many_open(Some(id), window, cx);
        });
    }

    /// Changes a list, writes down how it stands, and tells the person when it needs them.
    fn many_with<T>(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>, act: impl FnOnce(&mut List) -> T) -> Option<T> {
        let list = self.parts.many.list_mut(id)?;
        let before = list.stand.clone();
        let done = act(list);
        let stand = list.stand.clone();
        if stand != before {
            self.many_noted(id, window, cx);
        }
        if stand.phase != before.phase {
            self.many_turned(id, window, cx);
        }
        self.many_refill(window, cx);
        cx.notify();
        Some(done)
    }

    /// It ended, or waits. Whoever is not looking at it hears of that.
    fn many_turned(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.list(id) else { return };
        let news = match list.stand.phase {
            Phase::Done => News::Done,
            _ if list.stand.needs_person() => News::Asks,
            _ => return self.drop_notice(&format!("many-{id}"), cx),
        };
        let bar = self.many_bar(list).map(|b| b.text).unwrap_or_else(|| format!("{} of {} done.", list.counts().done, list.rows.len()));
        let title = list.title.clone();
        if wanted(news, self.many_seen(id, window), self.saved.notices) {
            self.notice(&format!("many-{id}"), &title, &bar, vec![(format!("{ID}:open"), "Open")], cx);
        }
        self.ring_with(ID.into(), "", &title, news, &bar, window, cx);
    }

    /// How many lists wait for the person.
    pub fn many_asking(&self) -> usize {
        self.parts.many.lists.iter().filter(|l| l.stand.needs_person()).count()
    }

    /// Writes rows down, with those that could not be before. The history looks at reasons for a failure, for some of them
    /// are refusals.
    fn many_keep(&mut self, id: u64, rows: &[usize], window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.list_mut(id) else { return };
        let mut numbers = list.unsaved.clone();
        numbers.extend(rows.iter().filter(|at| !list.unsaved.contains(at)));
        let row = |at: &usize| {
            let r = list.rows.get(*at)?;
            let state = if r.state == State::Works { State::Waits } else { r.state };
            Some(json!({ "n": at, "state": state, "cells": r.cells, "hand": r.hand, "note": r.note, "chat": r.chat, "by": r.by, "tokens": r.tokens }))
        };
        let rows: Vec<_> = numbers.iter().filter_map(row).collect();
        if rows.is_empty() {
            return;
        }
        (list.saving, list.tried) = (list.saving + 1, now());
        self.ask_many(json!({ "op": "many_rows", "job": id, "rows": rows }), window, cx, move |this, said, window, cx| {
            let Some(list) = this.parts.many.list_mut(id) else { return };
            list.saving = list.saving.saturating_sub(1);
            let owed = list.unsaved.len();
            list.unsaved.retain(|at| !numbers.contains(at));
            match said {
                Ok(said) => {
                    let whole = owed > 0 && !list.unwritten();
                    let refused: Vec<usize> = serde_json::from_value(said["refused"].clone()).unwrap_or_default();
                    // The last thing it waited for may have been the disk.
                    if !refused.is_empty() || owed > 0 {
                        this.many_with(id, window, cx, |list| {
                            list.refused(&refused);
                            list.settle(now());
                        });
                    }
                    if whole {
                        this.many_saved(window, cx);
                    }
                }
                Err(why) => {
                    // What cannot be written down would be lost with Luma, so nothing more is started, and it is tried again.
                    list.unsaved.extend(numbers);
                    let works = list.stand.phase == Phase::Works;
                    this.many_not_saved(&why, window, cx);
                    if works {
                        this.many_with(id, window, cx, |list| list.wait(Pause { why: Why::Fails, said: format!("The table could not be saved: {why}"), ..Default::default() }));
                    }
                }
            }
        });
    }

    /// Writes down how a list stands and what it goes by, or it would be as before after a restart. What could not be
    /// written is tried again, like its rows.
    fn many_noted(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.list_mut(id) else { return };
        (list.saving, list.tried) = (list.saving + 1, now());
        let ask = json!({ "op": "many_state", "job": id, "state": list.stand, "spec": list.spec });
        self.ask_many(ask, window, cx, move |this, said, window, cx| {
            let Some(list) = this.parts.many.list_mut(id) else { return };
            list.saving = list.saving.saturating_sub(1);
            let owed = std::mem::replace(&mut list.loose, said.is_err());
            match said {
                Ok(_) if owed && !list.unwritten() => this.many_saved(window, cx),
                Ok(_) => {}
                Err(why) => this.many_not_saved(&why, window, cx),
            }
        });
    }

    fn many_not_saved(&mut self, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        let words = format!("The table could not be saved: {}. Luma tries again every 30 seconds while it is open.", why.trim_end_matches('.'));
        window.push_notification(Notification::error(words).autohide(false).id::<NotSaved>(), cx);
    }

    fn many_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.parts.many.lists.iter().any(List::unwritten) {
            window.remove_notification::<NotSaved>(cx);
        }
        self.say("What could not be saved is saved now.", window, cx);
    }

    fn many_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.many.stale {
            self.many_look(window, cx);
        }
        let now = now();
        let back: Vec<_> = self.parts.many.lists.iter().filter(|l| l.waits_alone() && l.stand.pause.as_ref().and_then(|p| p.until).is_some_and(|until| until <= now)).map(|l| l.id).collect();
        for id in back {
            self.many_with(id, window, cx, |list| list.go_on(now));
        }
        let owed: Vec<_> = self.parts.many.lists.iter().filter(|l| l.saving == 0 && l.unwritten() && crate::old(l.tried, now, AGAIN)).map(|l| (l.id, l.loose)).collect();
        for (id, loose) in owed {
            self.many_keep(id, &[], window, cx);
            if loose {
                self.many_noted(id, window, cx);
            }
        }
        self.many_watch(window, cx);
        self.many_go(window, cx);
    }

    /// Ends agents that say nothing more, or whose end nobody heard of.
    fn many_watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = now();
        let slept = rules::slept(std::mem::replace(&mut self.parts.many.beat, now), now);
        let asks: HashSet<String> = self.questions().map(|(known, _)| known.id.clone()).collect();
        let agents: Vec<_> = self.parts.many.lists.iter_mut().flat_map(|l| &mut l.agents).filter(|a| !a.judged).map(|a| (a.chat.clone(), a.quiet(asks.contains(&a.chat), slept, now))).collect();
        for (id, quiet) in agents {
            let chat = self.chats.iter().find(|c| c.known.id == id);
            match chat.map(|c| (c.running(), c.asking())) {
                None => self.many_cut(&id, "Its chat is gone.", window, cx),
                Some((true, false)) if quiet > SILENT => self.many_cut(&id, "It said nothing for a quarter of an hour, so it was stopped.", window, cx),
                Some((false, _)) if quiet > 5_000 => self.many_ended(&id, None, window, cx),
                _ => {}
            }
        }
        self.many_answered(cx);
    }

    /// An agent asks the person something. For all that a list asks at the same time, they are told once.
    fn many_asks(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.list(id).filter(|l| !self.parts.many.asking.contains(&l.id)) else { return };
        let title = list.title.clone();
        let seen = self.sees_list(window) || self.many_seen(id, window);
        if wanted(News::Asks, seen, self.saved.notices) {
            self.notice(&format!("many-{id}"), &title, "An agent asks you something.", vec![(format!("{ID}:open"), "Open")], cx);
        }
        self.parts.many.asking.push(id);
        // On a phone, the questions of all lists stand there.
        self.ring("work".into(), "", &title, News::Asks, window, cx);
    }

    /// Takes away what was told about questions that are answered. What else a list waits for by now stays.
    fn many_answered(&mut self, cx: &mut Context<Self>) {
        let m = &self.parts.many;
        let asks = |id: &u64| m.list(*id).is_some_and(|l| l.agents.iter().any(|a| self.chats.iter().any(|c| c.known.id == a.chat && c.asking())));
        let (asking, over): (Vec<_>, Vec<_>) = m.asking.iter().copied().partition(asks);
        over.iter().filter(|id| m.list(**id).is_none_or(|l| l.stand.phase == Phase::Works)).for_each(|id| self.drop_notice(&format!("many-{id}"), cx));
        self.parts.many.asking = asking;
    }

    /// The person looks at this list right now.
    fn many_seen(&self, id: u64, window: &Window) -> bool {
        self.page == Page::More(ID) && self.parts.many.open == Some(id) && window.is_window_active()
    }

    /// Starts agents, as many as there may be and as fit.
    fn many_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = now();
        let due: Vec<_> = self.parts.many.lists.iter().filter(|l| l.stand.phase == Phase::Works && l.agents.len() < l.wanted()).map(|l| (l.id, l.spec.model.clone(), l.spec.most)).collect();
        for (id, model, most) in due {
            // How much of the plan is used has to be known, as this list may only use a part of it.
            if most < 100 && !self.figures(now, window, cx) {
                continue;
            }
            if let Some(until) = self.many_share(&model, most) {
                self.many_with(id, window, cx, |list| list.wait(Pause { why: Why::Share, until, ..Default::default() }));
                continue;
            }
            let agents = || self.parts.many.lists.iter().flat_map(|l| &l.agents);
            let room = rules::room(free_memory(), agents().count(), agents().filter(|a| now.saturating_sub(a.began) < YOUNG).count());
            self.parts.many.short = room == 0 && agents().next().is_none();
            let all = self.many_with(id, window, cx, |list| {
                list.settle(now);
                list.due(room.min(TOGETHER))
            });
            for work in all.into_iter().flatten() {
                self.many_hire(id, work, window, cx);
            }
        }
    }

    /// Whether so much of the model's plan is used as a list may use, and when it is back.
    fn many_share(&self, model: &str, most: u8) -> Option<Option<u64>> {
        if most >= 100 { None } else { full(&self.state.snapshot.omp.quotas, model, most.into(), now()) }
    }

    fn many_hire(&mut self, id: u64, work: Work, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.list(id) else { return };
        let spec = &list.spec;
        let route = self.state.snapshot.categories.get(&spec.route);
        let first = work.items.first().map_or(0, |at| at + 1);
        COLUMNS.set(spec.columns.clone());
        let start = Start {
            folder: list.folder.clone(),
            model: Some(work.model.clone()),
            mode: spec.mode,
            effort: effort(route.and_then(|r| r.effort.as_deref()).unwrap_or_default()),
            text: words::first(spec, &list.given(&work.items)),
            title: format!("{}, from {first} on", list.title),
            origin: ID,
            hidden: true,
            unpaid: true,
            ..Default::default()
        };
        match self.start_chat(start, window, cx) {
            Ok(chat) => {
                self.many_with(id, window, cx, |list| list.hire(chat, work, now()));
            }
            Err(why) => {
                self.many_with(id, window, cx, |list| list.give_back(&work, why));
            }
        }
    }

    fn many_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } => {
                let Some(agent) = self.parts.many.lists.iter_mut().flat_map(|l| &mut l.agents).find(|a| a.chat == *chat) else { return };
                agent.heard = now();
                agent.retries(raw, now());
                if raw["type"] == "message_end" && raw["message"]["role"] == "assistant" {
                    let n = |key: &str| raw["message"]["usage"][key].as_u64().unwrap_or(0);
                    agent.mind = n("input") + n("cacheRead") + n("cacheWrite") + n("output");
                }
                // OMP turns down a call that does not fit before the list sees it, and a model may try that for ever.
                if raw["type"] == "tool_execution_end" && raw["toolName"] == "result" && raw["isError"] == true {
                    agent.wrong += 1;
                    if agent.wrong >= WRONG && !agent.judged {
                        self.many_cut(chat, "What it handed in never fitted the answers that were asked for.", window, cx);
                    }
                }
            }
            Event::Ended { chat, turn, .. } if self.parts.many.of(chat).is_some() => self.many_ended(chat, Some(*turn).filter(|turn| *turn > 0), window, cx),
            // One that only looks was told to ask nothing, so it gets no answer.
            Event::Asks { chat } if let Some(id) = self.parts.many.of(chat) => {
                let asks: Vec<_> = self.questions().filter(|(known, _)| known.id == *chat && known.mode == Mode::Read).map(|(_, ask)| ask.clone()).collect();
                asks.iter().for_each(|ask| self.answer(ask, None, cx));
                if self.questions().any(|(known, _)| known.id == *chat) {
                    self.many_asks(id, window, cx);
                }
            }
            Event::Folder => {
                self.parts.many.briefs.clear();
                self.many_open(None, window, cx);
                self.many_look(window, cx);
            }
            _ => {}
        }
    }

    /// A list never changes what stands in IDA, also not if the person would allow it.
    fn many_asked(&mut self, chat: &str, ask: &Ask) -> Option<String> {
        let chat = self.chats.iter().find(|c| c.known.id == chat).filter(|c| is_mine(&c.known) && ask.kind == Asks::Approval)?;
        let tool = chat.call_of(ask)?.title.split(' ').next().unwrap_or_default();
        rules::changes_ida(tool).then(|| ask.options.iter().find(|o| *o == "Deny" || *o == "No").cloned()).flatten()
    }

    /// Takes rows from an agent.
    fn many_result(&mut self, call: &Call, args: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.parts.many.of(&call.chat) else { return self.answer_call(call, Err("This list is not at work any more.".into())) };
        let Some((kept, said)) = self.many_with(id, window, cx, |list| list.hand_in(&call.chat, &args["rows"])) else { return };
        self.many_keep(id, &kept, window, cx);
        self.answer_call(call, said);
    }

    /// An agent's answer ended. With all of its rows there it gets more at once, while its program still runs. Otherwise
    /// the history says first whether it refused.
    fn many_ended(&mut self, chat: &str, turn: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.parts.many.of(chat) else { return };
        let Some(out) = self.chats.iter().find(|c| c.known.id == chat).and_then(Chat::outcome) else { return };
        let open = self.parts.many.list(id).map_or(0, |l| l.open(chat).len());
        if out.state == Ended::Done && open == 0 {
            return self.many_judge(chat, out, Some(false), window, cx);
        }
        if let Some(agent) = self.parts.many.list_mut(id).and_then(|l| l.agents.iter_mut().find(|a| a.chat == chat)) {
            agent.judged = true;
        }
        let Some(turn) = turn else { return self.many_judge(chat, out, None, window, cx) };
        let chat = chat.to_string();
        self.ask_many(json!({ "op": "many_over", "turn": turn }), window, cx, move |this, said, window, cx| {
            this.many_judge(&chat, out, said.ok().and_then(|v| v["refused"].as_bool()), window, cx);
        });
    }

    fn many_judge(&mut self, chat: &str, out: Outcome, refused: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let error = || out.error.clone().filter(|e| !e.trim().is_empty()).unwrap_or_else(|| "The answer broke off.".into());
        let how = match (out.state, out.fault) {
            _ if refused == Some(true) => How::Refused,
            (_, Fault::Refused) => How::Refused,
            (Ended::Done, _) if refused.is_none() => How::Failed("Luma cannot tell whether the model refused this, so it did not ask again.".into()),
            (Ended::Done, _) => How::Done,
            (Ended::Cancelled, _) => How::Stopped,
            (_, Fault::Limit) => How::Limit(out.until, error()),
            _ => How::Failed(error()),
        };
        self.many_over(chat, how, out.tokens.0 + out.tokens.1 + out.tokens.2, window, cx);
    }

    /// The person says that this answer of a chat was no refusal. If it worked on a list, "Do again" takes its items now.
    pub fn rows_not_refused(&mut self, chat: &str, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        const NOTE: &str = "You said that this was no refusal.";
        let of = chat.to_string();
        self.ask_many(json!({ "op": "many_free", "chat": chat, "turn": turn, "was": rules::REFUSED, "note": NOTE }), window, cx, move |this, said, window, cx| {
            if said.is_ok_and(|said| said["freed"].as_u64() > Some(0)) {
                this.parts.many.lists.iter_mut().for_each(|list| list.no_refusal(&of, NOTE));
                // How many there are of each kind stands in the overview.
                this.many_look(window, cx);
            }
        });
    }

    /// Ends an agent in the middle of its work. What it used so far counts.
    fn many_cut(&mut self, chat: &str, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.many_over(chat, How::Failed(why.into()), used(&self.chats, chat), window, cx);
    }

    /// Settles what became of an agent's items, and gives it more, asks it again or lets it go.
    fn many_over(&mut self, chat: &str, how: How, tokens: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.parts.many.of(chat) else { return };
        let Some(list) = self.parts.many.list(id) else { return };
        let Some(agent) = list.agents.iter().find(|a| a.chat == chat) else { return };
        let (items, model) = (agent.items.clone(), agent.model.clone());
        if list.stand.phase == Phase::Works && let Some(until) = self.many_share(&model, list.spec.most) {
            self.many_with(id, window, cx, |list| list.wait(Pause { why: Why::Share, until, ..Default::default() }));
        }
        let room = self.many_window(&model);
        let Some(next) = self.many_with(id, window, cx, |list| list.over(chat, how, tokens, room, now())) else { return };
        self.many_keep(id, &items, window, cx);
        let Some(list) = self.parts.many.list(id) else { return };
        let more = match &next {
            Next::Go(items) => words::next(&list.spec, &list.given(items)),
            Next::Ask(items) => words::missing(items),
            Next::Rest => {
                self.drop_chat(chat, window, cx);
                return self.many_go(window, cx);
            }
        };
        COLUMNS.set(list.spec.columns.clone());
        if let Err(why) = self.send_to(chat, more, window, cx) {
            self.many_over(chat, How::Failed(why), 0, window, cx);
        }
    }

    /// How much a model can take in, in tokens.
    fn many_window(&self, model: &str) -> u64 {
        let (seller, name) = model.split_once('/').unwrap_or_default();
        let profiles = self.state.snapshot.providers.get(seller).map(|p| &p.profiles);
        let window = profiles.into_iter().flatten().flat_map(|p| self.state.snapshot.models(seller, &p.name)).find(|m| m.id == name).map_or(0, |m| m.context_window);
        if window > 0 { window } else { WINDOW }
    }

    /// Stops the agents too. What they used so far counts.
    fn many_stop(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let took: HashMap<String, u64> = self.parts.many.list(id).into_iter().flat_map(|l| &l.agents).map(|a| (a.chat.clone(), used(&self.chats, &a.chat))).collect();
        let agents = self.many_with(id, window, cx, |list| list.stop(|chat| took[chat])).unwrap_or_default();
        self.many_keep(id, &agents.iter().flat_map(|a| a.items.clone()).collect::<Vec<_>>(), window, cx);
        agents.iter().for_each(|a| self.drop_chat(&a.chat, window, cx));
    }

    fn many_try(&mut self, id: u64, agents: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.many_with(id, window, cx, |list| list.try_some(agents, now()));
        self.many_go(window, cx);
    }

    /// Does all that is left.
    fn many_rest(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.many_with(id, window, cx, |list| list.run(now()));
        self.many_go(window, cx);
    }

    /// Goes on with what it was at. The rest after a trial still needs its own yes.
    fn many_run(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.many_with(id, window, cx, |list| if list.stand.upto > 0 { list.go_on(now()) } else { list.run(now()) });
        self.many_go(window, cx);
    }

    /// Gives all that waits to another model, and goes on.
    fn many_other(&mut self, id: u64, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.many_with(id, window, cx, |list| list.use_other(model));
        self.many_noted(id, window, cx);
        self.many_run(id, window, cx);
    }

    /// Does some rows again. What was refused stays refused.
    fn many_again(&mut self, id: u64, rows: &[usize], model: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if self.many_with(id, window, cx, |list| list.again(rows, model, now())).unwrap_or(0) > 0 {
            self.many_keep(id, rows, window, cx);
            self.many_go(window, cx);
        }
    }

    fn many_drop(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.many_stop(id, window, cx);
        self.drop_notice(&format!("many-{id}"), cx);
        let m = &mut self.parts.many;
        m.forget(id);
        m.briefs.retain(|b| b.id != id);
        self.ask_many(json!({ "op": "many_drop", "job": id }), window, cx, |this, said, window, cx| match said {
            Ok(_) => this.many_look(window, cx),
            Err(why) => this.fail(why, window, cx),
        });
    }

    /// How the person knows a model, with a word about it if it costs money.
    fn many_model(&self, model: &str) -> String {
        let s = &self.state.snapshot;
        format!("{}{}", short(model), if by_key(s, provider(model)) { " (API key)" } else { "" })
    }

    fn many_seller(&self, model: &str) -> String {
        seller(&self.state.snapshot, model)
    }

    fn many_export(&mut self, form: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.shown() else { return };
        let (id, folder) = (list.id, list.folder.clone());
        let rows = self.parts.many.table.order(list, cx);
        let name: String = list.title.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join("-").chars().take(60).collect();
        let picked = cx.prompt_for_new_path(Path::new(&folder), Some(&format!("{name}.{form}")));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let ask = json!({ "op": "many_export", "job": id, "file": path.display().to_string(), "form": form, "rows": &*rows });
            let _ = this.update_in(cx, |this, window, cx| {
                this.ask_many(ask, window, cx, move |this, said, window, cx| match said.map(|v| v["saved"].as_u64().unwrap_or(0)) {
                    Ok(n) => {
                        this.say(format!("{} saved.", many(n as usize, "row")), window, cx);
                        cx.reveal_path(&path);
                    }
                    Err(why) => this.fail(format!("The table could not be saved: {why}"), window, cx),
                });
            });
        })
        .detach();
    }

    /// Writes the table into the Vault as a note of its own.
    fn many_to_vault(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let into = match self.vault_id() {
            Ok(into) => into,
            Err(why) => return self.fail(why, window, cx),
        };
        self.ask_many(json!({ "op": "many_page", "job": id }), window, cx, move |this, said, window, cx| {
            let said = match said {
                Ok(said) => said,
                Err(why) => return this.fail(why, window, cx),
            };
            let name: String = said["title"].as_str().unwrap_or_default().chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join("-").chars().take(60).collect();
            let path = format!("02-Notes/list-{id}-{}.md", name.trim_matches('-'));
            let args = json!({ "project": into, "path": path, "content": said["text"], "overwrite": true });
            this.request(json!({ "tool": "vault_write", "args": args }), window, cx, move |this, answer, window, cx| match answer {
                Ok(_) => {
                    this.say(format!("Saved to the Vault as {path}."), window, cx);
                    this.refresh(window, cx);
                }
                Err(why) => this.fail(why, window, cx),
            });
        });
    }

    /// Puts the table into the message box of a new chat. The person says what they want to know.
    fn many_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.shown() else { return };
        let text = format!("About the table \"{}\" (read it with history_read, ref list:{}): ", list.title, list.id);
        self.new_chat(window, cx);
        self.input.update(cx, |input, cx| {
            // What was being written stays.
            let before = input.value().trim_end().to_string();
            input.set_value(if before.is_empty() { text } else { format!("{before}\n\n{text}") }, window, cx);
            input.focus(window, cx);
        });
    }

    /// Opens the chat a row was done in.
    fn many_chat(&mut self, id: u64, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.parts.many.list(id) else { return };
        let Some(r) = list.rows.get(row).filter(|r| !r.chat.is_empty()) else { return };
        let model = if r.by.is_empty() { &list.spec.model } else { &r.by };
        let known = Known { id: r.chat.clone(), title: format!("{}, item {}", list.title, row + 1), project: list.folder.clone(), model: model.clone(), mode: list.spec.mode, origin: ID.into(), hidden: true, unpaid: true, ..Default::default() };
        self.open_anywhere(known, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Whole, free_memory, stays, whole};
    use crate::many::rules::{List, Phase, Stand, State};
    use serde_json::json;

    #[test]
    fn what_the_history_keeps_is_read_again() {
        let kept = json!({ "id": 4, "ts": 1, "title": "Names", "folder": "D:/work", "spec": { "text": "Name it", "columns": [{ "name": "Name", "kind": "choice", "choices": ["a"] }], "mode": "read", "each": 3 }, "state": { "phase": "tried", "upto": 3 },
            "rows": [{ "given": ["x"], "state": "refused", "cells": [], "hand": 0, "note": "No.", "chat": "c", "by": "maker/one", "tokens": 5 }] });
        let list: Whole = serde_json::from_value(kept).unwrap();
        assert_eq!((list.state.phase, list.rows[0].state, list.spec.each, list.spec.at_once), (Phase::Tried, State::Refused, 3, 6));
    }

    #[test]
    fn a_list_stays_until_its_rows_are_on_the_disk() {
        let list = |saving, unsaved: &[usize]| {
            let mut list = List::new(1, "D:/work".into(), "Test".into(), Default::default(), vec![], Stand { phase: Phase::Done, ..Default::default() });
            (list.saving, list.unsaved) = (saving, unsaved.to_vec());
            list
        };
        assert!(stays(&list(1, &[]), None) && stays(&list(0, &[3]), None) && stays(&list(0, &[]), Some(1)));
        let mut loose = list(0, &[]);
        loose.loose = true;
        assert!(stays(&loose, None));
        assert!(!stays(&list(0, &[]), None));
    }

    #[test]
    fn big_numbers_have_commas() {
        assert_eq!([0, 999, 5000, 1_234_567].map(whole), ["0", "999", "5,000", "1,234,567"]);
    }

    #[test]
    fn free_memory_is_known() {
        assert!((100..4_000_000).contains(&free_memory()));
    }
}
