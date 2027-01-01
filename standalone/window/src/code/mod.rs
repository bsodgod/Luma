//! The page Code: reads a program with the person's IDA, which runs without its window. `ida.py` has IDA and answers
//! questions, `seat.rs` gives it a file of its own, `names.rs` has all functions, `view.rs` draws it, and `ask.rs` asks a
//! model about it. It only reads.

mod ask;
mod names;
mod seat;
mod view;

use crate::features::{BARE, Feature, Sheet};
use crate::link::Link;
use crate::look::*;
use crate::{Luma, Page};
use futures::StreamExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
pub use ask::{only_looks, without_screen};
use names::{Names, Wanted};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const ID: &str = "code";

pub const FEATURE: Feature = Feature {
    id: ID,
    page: Some(Sheet {
        name: "Code",
        title: "Code",
        about: "Read a program or an IDA database. IDA works in the background, and nothing is changed.",
        icon: "binary",
        project: true,
        key: "",
        draw: Luma::code_page,
        actions: Some(Luma::code_actions),
        badge: Some(|this| (String::new(), this.parts.code.open.as_ref().filter(|o| o.about.is_none()).map(|_| WAIT))),
        menu: Some(Luma::code_menu),
        opened: Some(|this, window, cx| {
            if let Some(open) = &this.parts.code.open {
                window.focus(&open.keys, cx);
            }
        }),
    }),
    start: Some(|this, window, cx| {
        this.drop_helpers(ID, window, cx);
        cx.background_spawn(async { seat::sweep() }).detach();
        // What IDA unpacked can be many GB, and would lie there until Luma starts again.
        cx.on_app_quit(|this, _| {
            if let Some(open) = this.parts.code.open.take() {
                open.link.map(Link::end);
                seat::leave();
            }
            async {}
        })
        .detach();
    }),
    news: Some(Luma::talk_news),
    brings: Some(Luma::talk_brings),
    tools: ask::TOOLS,
    ..BARE
};

/// How many places "back" remembers.
const PAST: usize = 200;

/// A part of a line: the text, what it is, and the address it stands for or 0.
#[derive(Clone, Deserialize)]
struct Piece(SharedString, String, u64);

/// A function as IDA shows it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Text {
    ea: u64,
    /// "c" or "asm".
    how: String,
    /// Why it is assembly though the other was asked for.
    why: String,
    lines: Vec<Vec<Piece>>,
    /// So many lines of notes stand at the top.
    notes: usize,
    /// The first line that only declares a variable, and how many do.
    vars: (usize, usize),
    /// The line that was asked for.
    at: Option<usize>,
    /// So many lines are left out.
    more: usize,
}

/// All uses of a place, by the function they are in.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Uses {
    ea: u64,
    name: String,
    total: usize,
    code: usize,
    groups: Vec<Group>,
}

/// One function, or a part of the program that is in none: then `ea` is 0.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Group {
    ea: u64,
    name: String,
    /// Where, and whether it is code.
    uses: Vec<(u64, bool)>,
}

#[derive(Clone, Deserialize)]
struct Segment {
    name: String,
    start: u64,
    end: u64,
}

/// What IDA says about a program once it is open.
#[derive(Clone, Deserialize)]
struct About {
    base: u64,
    decompiler: bool,
    segments: Vec<Segment>,
}

/// A line of the text as it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Line(usize),
    Notes,
    Vars,
}

/// A line of the list of uses.
#[derive(Clone, Copy, Debug, PartialEq)]
enum UseRow {
    Group(usize),
    Use(usize, usize),
}

/// Something to look at, which "back" returns to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Code(u64),
    Uses(u64),
}

enum View {
    Nothing,
    Waits(Instant),
    Text(Arc<Text>),
    Uses(Arc<Uses>),
    Failed(String),
}

/// The program that is open.
struct Open {
    file: PathBuf,
    size: u64,
    link: Option<Link>,
    since: Instant,
    /// Nothing until IDA is ready.
    about: Option<About>,
    names: Arc<Names>,
    wanted: Wanted,
    shown: Arc<Vec<u32>>,
    hidden: usize,
    /// Counts the searches and the questions, so that a late answer to an old one is dropped.
    searches: usize,
    asked: usize,
    /// The parts of the program that have functions: a name, and where.
    parts: Vec<(SharedString, Range<u64>)>,
    asm: bool,
    notes: bool,
    vars: bool,
    view: View,
    rows: Arc<Vec<Row>>,
    /// The longest line, by which the text is as wide as it has to be.
    widest: usize,
    past: Vec<Place>,
    at: usize,
    /// What the pointer was on last.
    pointed: Option<u64>,
    /// The groups of uses that are unfolded, the first word that is picked, and the lines that this leaves.
    unfolded: HashSet<usize>,
    word: Option<String>,
    use_rows: Arc<Vec<UseRow>>,
    list: UniformListScrollHandle,
    text: UniformListScrollHandle,
    uses: UniformListScrollHandle,
    sideways: ScrollHandle,
    keys: FocusHandle,
}

pub struct Code {
    path: Entity<InputState>,
    find: Entity<InputState>,
    filter: Entity<InputState>,
    open: Option<Open>,
    /// Counts the programs opened, so that the end of an old one is not taken for the new one's.
    run: usize,
    /// Why the last one could not be opened.
    failed: Option<String>,
    talk: ask::Talk,
    _typing: [Subscription; 3],
}

impl Code {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let field = |hint: &'static str, window: &mut Window, cx: &mut Context<Luma>| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let path = field("Paste a path to an .i64, .exe or .dll", window, cx);
        let find = field("Name, address or offset", window, cx);
        let filter = field("Filter by function", window, cx);
        let _typing = [
            cx.subscribe_in(&path, window, |this, field, event: &InputEvent, window, cx| if let InputEvent::PressEnter { .. } = event {
                let path = field.read(cx).value().trim().trim_matches('"').to_string();
                this.open_code(&path, window, cx);
            }),
            cx.subscribe_in(&find, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.search_code(window, cx),
                InputEvent::PressEnter { .. } => this.enter_code(window, cx),
                _ => {}
            }),
            cx.subscribe_in(&filter, window, |this, _, event: &InputEvent, _, cx| if let InputEvent::Change = event {
                this.sort_uses(cx);
            }),
        ];
        Self { path, find, filter, open: None, run: 0, failed: None, talk: ask::Talk::new(window, cx), _typing }
    }
}

/// The lines to draw: notes and variables are one line each until they are unfolded.
fn rows(text: &Text, notes: bool, vars: bool) -> Vec<Row> {
    let (first, many) = text.vars;
    let mut all = Vec::with_capacity(text.lines.len() + 2);
    if text.notes > 0 {
        all.push(Row::Notes);
    }
    for i in 0..text.lines.len() {
        if many > 0 && i == first {
            all.push(Row::Vars);
        }
        if (i < text.notes && !notes) || (i >= first && i < first + many && !vars) {
            continue;
        }
        all.push(Row::Line(i));
    }
    all
}

/// The lines of the uses: those of functions whose name fits, with the uses under those that are unfolded.
fn use_rows(uses: &Uses, filter: &str, word: Option<&str>, unfolded: &HashSet<usize>) -> Vec<UseRow> {
    let filter = filter.trim().to_lowercase();
    let fits = |g: &Group| word.is_none_or(|w| g.ea != 0 && names::first_word(&g.name) == w) && filter.split_whitespace().all(|part| g.name.to_lowercase().contains(part));
    let all = uses.groups.iter().enumerate().filter(|(_, g)| fits(g));
    all.flat_map(|(i, g)| [UseRow::Group(i)].into_iter().chain((0..if unfolded.contains(&i) { g.uses.len() } else { 0 }).map(move |u| UseRow::Use(i, u)))).collect()
}

/// The first words that many of the functions have, the most frequent first.
fn words(uses: &Uses, most: usize) -> Vec<(String, usize)> {
    let mut all = BTreeMap::<&str, usize>::new();
    for group in uses.groups.iter().filter(|g| g.ea != 0) {
        *all.entry(names::first_word(&group.name)).or_default() += 1;
    }
    let mut all: Vec<_> = all.into_iter().filter(|(word, n)| !word.is_empty() && *n > 1).map(|(word, n)| (word.to_string(), n)).collect();
    all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    all.truncate(most);
    all
}

/// The parts of a program that have functions. Two can have the same name.
fn parts(segments: &[Segment], names: &Names) -> Vec<(SharedString, Range<u64>)> {
    let mut all: Vec<(SharedString, Range<u64>)> = vec![];
    for s in segments {
        let has = names.find(&Wanted { words: String::new(), within: Some(s.start..s.end), tiny: true }).items.len();
        if has > 0 {
            let same = all.iter().filter(|(name, _)| name.split(' ').next() == Some(&s.name)).count();
            all.push((if same > 0 { format!("{} {}", s.name, same + 1) } else { s.name.clone() }.into(), s.start..s.end));
        }
    }
    if all.len() > 1 { all } else { vec![] }
}

impl Open {
    fn ready(&self) -> bool {
        self.about.is_some()
    }

    /// An address as an offset from the image base, which stays the same when the program is loaded elsewhere.
    fn offset(&self, ea: u64) -> String {
        match self.about.as_ref().and_then(|a| ea.checked_sub(a.base)) {
            Some(offset) => format!("+0x{offset:X}"),
            None => format!("0x{ea:X}"),
        }
    }

    /// The name of the program itself, without what IDA adds.
    fn program(&self) -> String {
        let name = self.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        let end = [".i64", ".idb"].iter().find(|end| lower.ends_with(**end)).map_or(name.len(), |end| name.len() - end.len());
        name[..end].to_string()
    }

    fn called(&self, ea: u64) -> String {
        match (self.names.at(ea), &self.view) {
            (Some(i), _) => self.names.name(i).into(),
            (None, View::Uses(uses)) if uses.ea == ea => uses.name.clone(),
            _ => self.offset(ea),
        }
    }

    fn now(&self) -> Option<Place> {
        self.past.get(self.at).copied()
    }

    /// The function or the thing on screen.
    fn here(&self) -> Option<u64> {
        match (&self.view, self.now()?) {
            (View::Text(text), _) => Some(text.ea),
            (_, Place::Code(ea) | Place::Uses(ea)) => Some(ea),
        }
    }

    fn fold(&mut self) {
        if let View::Text(text) = &self.view {
            self.rows = Arc::new(rows(text, self.notes, self.vars));
        }
    }

    /// Brings a line into the middle, or the first one to the top.
    fn show_line(&self) {
        let View::Text(text) = &self.view else { return };
        match text.at.and_then(|at| self.rows.iter().position(|row| *row == Row::Line(at))) {
            Some(row) => self.text.scroll_to_item_strict(row, ScrollStrategy::Center),
            None => self.text.scroll_to_item_strict(0, ScrollStrategy::Top),
        }
        self.sideways.set_offset(point(px(0.), px(0.)));
    }
}

impl Luma {
    /// Opens a program or a database for reading.
    pub fn open_code(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let path = &path.replace('/', "\\");
        let file = PathBuf::from(path);
        if !crate::disasm::for_ida(path) {
            self.parts.code.failed = Some(if path.is_empty() { "Pick a file first.".into() } else { "Luma reads programs (.exe, .dll, .sys, .so, .elf) and IDA databases (.i64, .idb) here.".into() });
            return cx.notify();
        }
        if let Some(why) = crate::disasm::not_there(&file) {
            self.parts.code.failed = Some(why);
            return cx.notify();
        }
        self.close_code(window, cx);
        self.drop_talk(window, cx);
        self.remember(path, window, cx);
        let size = file.metadata().map_or(0, |m| m.len());
        let code = &mut self.parts.code;
        code.failed = None;
        code.run += 1;
        let run = code.run;
        let keys = cx.focus_handle().tab_index(0).tab_stop(true);
        window.focus(&keys, cx);
        code.open = Some(Open {
            file: file.clone(), size, link: None, since: Instant::now(), about: None, names: Default::default(), wanted: Default::default(), shown: Default::default(), hidden: 0,
            searches: 0, asked: 0, parts: vec![], asm: false, notes: false, vars: false, view: View::Nothing, rows: Default::default(), widest: 0, past: vec![], at: 0, pointed: None,
            unfolded: Default::default(), word: None, use_rows: Default::default(), list: UniformListScrollHandle::new(), text: UniformListScrollHandle::new(), uses: UniformListScrollHandle::new(),
            sideways: ScrollHandle::new(), keys,
        });
        code.find.update(cx, |find, cx| find.set_value("", window, cx));
        cx.notify();
        let started = cx.background_spawn(async move {
            let seat = seat::take(&file)?;
            let (link, events) = Link::start(seat::command(&seat)?, &seat::log(), true).map_err(|e| format!("IDA could not be started: {e}"))?;
            Ok::<_, String>((seat, link, events))
        });
        cx.spawn_in(window, async move |this, cx| {
            let (seat, mut events) = match started.await {
                Ok((seat, link, events)) => {
                    // If it was closed meanwhile, the link goes here, and IDA with it.
                    let kept = this.update(cx, |this, _| match this.parts.code.of(run) {
                        Some(open) => open.link.replace(link).is_none(),
                        None => false,
                    });
                    if !kept.unwrap_or(false) {
                        return;
                    }
                    (seat, events)
                }
                Err(why) => {
                    let _ = this.update_in(cx, |this, _, cx| this.code_failed(run, why, cx));
                    return;
                }
            };
            while let Some(event) = events.next().await {
                match event["type"].as_str() {
                    Some("ready") => {
                        let (list, about) = (seat.names.clone(), serde_json::from_value::<About>(event));
                        let read = cx.background_spawn(async move {
                            let about = about.map_err(|e| e.to_string())?;
                            let names = Names::read(std::fs::read_to_string(&list).map_err(|e| e.to_string())?);
                            let parts = parts(&about.segments, &names);
                            Ok::<_, String>((about, names, parts))
                        });
                        let read = read.await;
                        let _ = this.update_in(cx, |this, window, cx| match read {
                            Ok(read) => this.code_ready(run, read, window, cx),
                            Err(why) => this.code_failed(run, format!("The list of functions could not be read: {why}"), cx),
                        });
                    }
                    Some("failed") => {
                        let why = event["why"].as_str().unwrap_or("IDA gave no reason.").to_string();
                        let _ = this.update_in(cx, |this, _, cx| this.code_failed(run, why, cx));
                    }
                    _ => {}
                }
            }
            let _ = this.update_in(cx, |this, _, cx| this.code_failed(run, ended(&seat::log()), cx));
        })
        .detach();
    }

    fn code_ready(&mut self, run: usize, (about, names, parts): (About, Names, Vec<(SharedString, Range<u64>)>), window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.parts.code.of(run) else { return };
        (open.about, open.names, open.parts) = (Some(about), Arc::new(names), parts);
        self.search_code(window, cx);
        if self.page == Page::More(ID) {
            self.parts.code.find.update(cx, |find, cx| find.focus(window, cx));
        }
        cx.notify();
    }

    fn code_failed(&mut self, run: usize, why: String, cx: &mut Context<Self>) {
        let code = &mut self.parts.code;
        if code.of(run).is_none() {
            return;
        }
        (code.open, code.failed) = (None, Some(why));
        Self::sweep_later(cx);
        cx.notify();
    }

    fn close_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.parts.code.open.take() else { return };
        self.parts.code.run += 1;
        self.drop_talk(window, cx);
        window.focus(&self.focus, cx);
        drop(open);
        Self::sweep_later(cx);
        cx.notify();
    }

    /// IDA removes what it unpacked when its input ends. What it leaves goes a little later.
    fn sweep_later(cx: &mut Context<Self>) {
        let later = cx.background_executor().timer(std::time::Duration::from_secs(5));
        cx.background_spawn(async move {
            later.await;
            seat::sweep();
        })
        .detach();
    }

    fn pick_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Read".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.open_code(&path.display().to_string(), window, cx));
        })
        .detach();
    }

    /// Looks for what is typed. In a large program that takes a moment, so the window goes on meanwhile.
    fn search_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.parts.code.find.read(cx).value().trim().to_string();
        let run = self.parts.code.run;
        let Some(open) = self.parts.code.open.as_mut().filter(|o| o.ready()) else { return };
        open.wanted.words = words;
        open.searches += 1;
        let (names, wanted, searches) = (open.names.clone(), open.wanted.clone(), open.searches);
        let base = open.about.as_ref().map_or(0, |a| a.base);
        let found = cx.background_spawn(async move {
            // An address shows the function it is in.
            match names::place(&wanted.words, base).and_then(|ea| names.around(ea)) {
                Some(i) => names::Matches { items: vec![i as u32], tiny: 0 },
                None => names.find(&wanted),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                let Some(open) = this.parts.code.of(run).filter(|o| o.searches == searches) else { return };
                (open.shown, open.hidden) = (Arc::new(found.items), found.tiny);
                open.list.scroll_to_item_strict(0, ScrollStrategy::Top);
                cx.notify();
            });
        })
        .detach();
    }

    /// Enter: goes to the address that is typed, or to the best match.
    fn enter_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.parts.code.find.read(cx).value().trim().to_string();
        let run = self.parts.code.run;
        let Some(open) = self.parts.code.open.as_ref().filter(|o| o.ready() && !words.is_empty()) else { return };
        if let Some(ea) = names::place(&words, open.about.as_ref().map_or(0, |a| a.base)) {
            return self.jump(ea, window, cx);
        }
        // The list may still be that of the letters before.
        let (names, wanted) = (open.names.clone(), Wanted { words: words.clone(), ..open.wanted.clone() });
        let found = cx.background_spawn(async move { names.find(&wanted).items.first().map(|i| names.ea(*i as usize)) });
        let asked = open.link.as_ref().map(|link| link.call(json!({ "op": "named", "name": words })).1);
        cx.spawn_in(window, async move |this, cx| {
            let ea = match found.await {
                Some(ea) => Some(ea),
                // It may be the name of something that is no function.
                None => match asked {
                    Some(asked) => asked.await.ok().and_then(|said| said["data"]["ea"].as_u64()),
                    None => None,
                },
            };
            let _ = this.update_in(cx, |this, window, cx| if let Some(ea) = ea.filter(|_| this.parts.code.of(run).is_some()) {
                this.jump(ea, window, cx);
            });
        })
        .detach();
    }

    /// Goes to a place: a function is shown, and of anything else its uses.
    fn jump(&mut self, ea: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.parts.code.open else { return };
        let place = if open.names.around(ea).is_some() { Place::Code(ea) } else { Place::Uses(ea) };
        self.visit(place, window, cx);
    }

    fn visit(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.parts.code.open.as_mut().filter(|o| o.ready()) else { return };
        if open.now() != Some(place) {
            open.past.truncate(open.at + 1);
            open.past.push(place);
            if open.past.len() > PAST {
                open.past.remove(0);
            }
            open.at = open.past.len() - 1;
        }
        self.look_at(window, cx);
    }

    /// One place back or forward.
    fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.parts.code.open else { return };
        let to = if back { open.at.checked_sub(1) } else { Some(open.at + 1).filter(|at| *at < open.past.len()) };
        if let Some(to) = to {
            open.at = to;
            self.look_at(window, cx);
        }
    }

    /// Asks IDA for the place that "back" is at now, and shows it.
    fn look_at(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.parts.code.run;
        let Some(open) = &mut self.parts.code.open else { return };
        let (Some(place), Some(link)) = (open.now(), &open.link) else { return };
        open.asked += 1;
        open.pointed = None;
        let asked = open.asked;
        let ask = match place {
            Place::Code(ea) => json!({ "op": "code", "ea": ea, "how": if open.asm { "asm" } else { "c" } }),
            Place::Uses(ea) => json!({ "op": "uses", "ea": ea }),
        };
        let answer = link.call(ask).1;
        open.view = View::Waits(Instant::now());
        window.focus(&open.keys, cx);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            // If IDA ended, that is said elsewhere.
            let Ok(said) = answer.await else { return };
            let view = cx.background_spawn(async move { read(place, said) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(open) = this.parts.code.of(run).filter(|o| o.asked == asked) else { return };
                open.widest = match &view {
                    View::Text(text) => text.lines.iter().map(|line| line.iter().map(|p| p.0.chars().count()).sum()).max().unwrap_or(0),
                    _ => 0,
                };
                open.view = view;
                open.fold();
                open.show_line();
                if matches!(open.view, View::Uses(_)) {
                    (open.word, open.unfolded) = (None, HashSet::new());
                    this.parts.code.filter.update(cx, |filter, cx| filter.set_value("", window, cx));
                    this.sort_uses(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sort_uses(&mut self, cx: &mut Context<Self>) {
        let filter = self.parts.code.filter.read(cx).value().to_string();
        let Some(open) = &mut self.parts.code.open else { return };
        let View::Uses(uses) = &open.view else { return };
        open.use_rows = Arc::new(use_rows(uses, &filter, open.word.as_deref(), &open.unfolded));
        cx.notify();
    }

    /// Escape goes back. With nothing to go back to, or while a dialog is open, it does what it does elsewhere.
    fn code_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dialog_open && self.leave_talk(window, cx) {
            return;
        }
        let own = !self.dialog_open && self.parts.code.open.as_ref().is_some_and(|o| o.at > 0 && o.keys.is_focused(window));
        if own { self.step(true, window, cx) } else { cx.propagate() }
    }

    /// The keys that IDA has for it too: X for uses, G to go somewhere. A is for assembly and back, Q for a question.
    fn code_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, held) = (event.keystroke.key.as_str(), &event.keystroke.modifiers);
        let Some(open) = self.parts.code.open.as_ref().filter(|o| o.ready()) else { return };
        match key {
            "left" if held.alt => self.step(true, window, cx),
            "right" if held.alt => self.step(false, window, cx),
            _ if held.modified() => return,
            "x" => if let Some(ea) = open.pointed.or(open.here()) { self.visit(Place::Uses(ea), window, cx) },
            "q" => self.show_talk(true, window, cx),
            "g" => self.parts.code.find.update(cx, |find, cx| {
                find.focus(window, cx);
                find.select_all(window, cx);
            }),
            "a" if open.about.as_ref().is_some_and(|a| a.decompiler) && matches!(open.now(), Some(Place::Code(_))) => self.other_code(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Pseudocode or assembly.
    fn other_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.parts.code.open {
            open.asm = !open.asm;
            self.look_at(window, cx);
        }
    }

    /// The function on screen as text.
    fn copy_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Open { view: View::Text(text), .. }) = &self.parts.code.open {
            let all: Vec<String> = text.lines.iter().map(|line| line.iter().map(|p| p.0.as_ref()).collect()).collect();
            self.copy(all.join("\n"), window, cx);
        }
    }
}

impl Code {
    /// The open program, if it is still the one of this run.
    fn of(&mut self, run: usize) -> Option<&mut Open> {
        self.open.as_mut().filter(|_| self.run == run)
    }
}

/// What an answer of IDA shows.
fn read(place: Place, mut said: Value) -> View {
    if said["ok"] != true {
        return View::Failed(said["error"].as_str().unwrap_or("IDA gave no answer.").into());
    }
    let data = said["data"].take();
    let read = match place {
        Place::Code(_) => serde_json::from_value(data).map(|text| View::Text(Arc::new(text))),
        Place::Uses(_) => serde_json::from_value(data).map(|uses| View::Uses(Arc::new(uses))),
    };
    read.unwrap_or_else(|error| View::Failed(format!("The answer of IDA could not be read: {error}")))
}

/// Why IDA ended by itself, as far as its last words tell.
fn ended(log: &Path) -> String {
    let text = std::fs::read(log).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
    let last = text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    let last: String = last.chars().take(200).collect();
    format!("IDA ended by itself.{} All it said stands in {}.", if last.is_empty() { String::new() } else { format!(" Its last words: {last}") }, log.display())
}

#[cfg(test)]
mod tests {
    use super::{Group, Names, Piece, Place, Row, Segment, Text, UseRow, Uses, View, parts, read, rows, use_rows, words};
    use serde_json::json;

    fn text(lines: &[&str], notes: usize, vars: (usize, usize)) -> Text {
        Text { lines: lines.iter().map(|l| vec![Piece(l.to_string().into(), String::new(), 0)]).collect(), notes, vars, ..Default::default() }
    }

    #[test]
    fn notes_and_variables_are_folded() {
        use Row::*;
        let it = text(&["// a", "// b", "int f()", "{", "int v1;", "int v2;", "", "}"], 2, (4, 2));
        assert_eq!(rows(&it, false, false), [Notes, Line(2), Line(3), Vars, Line(6), Line(7)]);
        assert_eq!(rows(&it, true, true), [Notes, Line(0), Line(1), Line(2), Line(3), Vars, Line(4), Line(5), Line(6), Line(7)]);
        assert_eq!(rows(&text(&["mov", "ret"], 0, (0, 0)), false, false), [Line(0), Line(1)]);
    }

    #[test]
    fn uses_are_filtered_by_name_and_first_word() {
        let group = |ea, name: &str, n: usize| Group { ea, name: name.into(), uses: vec![(ea, true); n] };
        let uses = Uses { groups: vec![group(1, "update_reader", 2), group(2, "tick_reader", 1), group(0, ".rdata", 1), group(3, "update_camera", 1)], ..Default::default() };
        let all = |filter: &str, word: Option<&str>, open: &[usize]| use_rows(&uses, filter, word, &open.iter().copied().collect());
        use UseRow::{Group as G, Use as U};
        assert_eq!(all("", None, &[0]), [G(0), U(0, 0), U(0, 1), G(1), G(2), G(3)]);
        assert_eq!(all("READER", None, &[]), [G(0), G(1)]);
        assert_eq!(all("", Some("update"), &[]), [G(0), G(3)]);
        assert_eq!(all("camera", Some("tick"), &[]), []);
        assert_eq!(words(&uses, 8), [("update".to_string(), 2)]);
    }

    #[test]
    fn answers_of_ida_are_read() {
        let said = json!({ "id": "w1", "ok": true, "data": { "ea": 4096, "how": "c", "why": "", "lines": [[["int ", "t", 0], ["f", "f", 4096]]], "notes": 0, "vars": [2, 1], "at": null, "more": 0 } });
        let View::Text(text) = read(Place::Code(4096), said) else { panic!() };
        assert_eq!((text.lines[0][1].2, text.vars, text.at), (4096, (2, 1), None));
        let said = json!({ "ok": true, "data": { "ea": 1, "name": "f", "total": 1, "code": 1, "groups": [{ "ea": 5, "name": "g", "uses": [[6, true]] }] } });
        let View::Uses(uses) = read(Place::Uses(1), said) else { panic!() };
        assert_eq!(uses.groups[0].uses, [(6, true)]);
        assert!(matches!(read(Place::Uses(1), json!({ "ok": false, "error": "no" })), View::Failed(why) if why == "no"));
    }

    #[test]
    fn parts_with_the_same_name_are_told_apart() {
        let names = Names::read("1000\t40\ta\n3000\t40\tb\n".into());
        let part = |name: &str, start, end| Segment { name: name.into(), start, end };
        let all = parts(&[part(".text", 0x1000, 0x2000), part(".data", 0x2000, 0x3000), part(".text", 0x3000, 0x4000)], &names);
        assert_eq!(all.iter().map(|p| p.0.as_ref()).collect::<Vec<_>>(), [".text", ".text 2"]);
        assert!(parts(&[part(".text", 0x1000, 0x4000)], &names).is_empty());
    }
}
