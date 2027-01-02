//! Show in IDA: addresses and known names in answers, findings, IDA changes and lists lead to their place in the window of
//! IDA that has that program open, and `@ida` in a message is the place where the cursor stands there. `spots.rs` knows what
//! is a place, `open.rs` finds the window and talks to it, and `known.mjs` has the names. Nothing here starts IDA.

mod open;
mod spots;

#[cfg(test)]
pub use open::alive;
pub use open::{Files, Here, folder, read_of};
pub use spots::{Place, hex, program, same_file, unnamed};

use crate::chat::End;
use crate::chat::pictures::Words;
use crate::dialog::{body, foot, once};
use crate::doors::ida::{There, there};
use crate::features::{BARE, Event, Feature};
use crate::history::said;
use crate::idalog::database;
use crate::keep::Kept;
use crate::look::*;
use crate::omp::plain;
use crate::recipes::records;
use crate::{Page, Luma};
use futures::channel::oneshot;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::*;
use open::{ANSWER, By, Choice, Not, PATIENCE, Pick, Why, answered, choose, within};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use spots::{Known, Prog, linked, meant};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

pub const FEATURE: Feature = Feature {
    id: "goto",
    beat: Some(Luma::goto_beat),
    news: Some(Luma::goto_news),
    over_box: Some(Luma::goto_named),
    dialog: Some((Luma::goto_dialog, |this| this.parts.goto.pick = None)),
    ..BARE
};

/// How many programs and chats are remembered, and programs for one chat.
const SEEN: usize = 30;
const CHATS: usize = 300;
const EACH: usize = 8;
/// Calls to IDA whose database is not known yet.
const LATER: usize = 50;

const CLOSED: &str = "@ida means the place where the cursor stands in IDA, and no program is open there.";
const BUSY: &str = "IDA does not answer now. It may be working on something. Click again when it is done.";

/// What is kept in `goto.json`, the newest last.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    /// What was open in IDA.
    seen: Vec<Prog>,
    picks: Vec<Pick>,
    chats: Vec<About>,
}

/// The programs that a chat is about.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct About {
    chat: String,
    /// Only a part of Luma shows this chat, such as a list.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    helper: bool,
    progs: Vec<Prog>,
}

impl Memory {
    /// Whether more than one build was seen at a path, so that the path does not tell which one is meant.
    fn renewed(&self, database: &str) -> bool {
        let mut all = self.seen.iter().filter(|s| !s.sum.is_empty() && same_file(&s.database, database));
        all.next().is_some_and(|one| all.any(|s| s.sum != one.sum))
    }

    /// A program with what was seen of it in IDA.
    fn full(&self, mut prog: Prog) -> Prog {
        if let Some(seen) = self.seen.iter().rev().find(|s| s.same(&prog)).filter(|_| !prog.sum.is_empty() || !self.renewed(&prog.database)) {
            prog.learn(seen);
        }
        prog
    }
}

/// What `known.mjs` gives.
#[derive(Default, PartialEq, Deserialize)]
#[serde(default)]
struct Heard {
    findings: Vec<Found>,
    changes: Vec<Set>,
    chats: Vec<Worked>,
}

#[derive(Default, PartialEq, Deserialize)]
#[serde(default)]
struct Found {
    name: String,
    program: String,
    build: String,
    /// Without its 0x.
    rva: String,
    base_known: u8,
}

/// A name that was set in IDA.
#[derive(Default, PartialEq, Deserialize)]
#[serde(default)]
struct Set {
    name: String,
    ea: String,
    file: String,
    base: String,
}

/// A database that a chat changed.
#[derive(Default, PartialEq, Deserialize)]
#[serde(default)]
struct Worked {
    chat: String,
    file: String,
    base: String,
}

/// An answer with its links.
struct Read {
    source: SharedString,
    epoch: usize,
    text: SharedString,
    places: Arc<[Vec<Place>]>,
}

/// A place whose window the person has to pick.
struct Ask {
    places: Vec<Place>,
    progs: Vec<Prog>,
    why: Why,
}

pub struct Goto {
    kept: Kept<Memory>,
    /// More is known than the file says.
    unsaved: bool,
    /// What is open in IDA, the one that was used last first.
    open: Vec<Here>,
    heard: Heard,
    /// What is known in every text. Its programs are those of the chat, so they are put in when one is looked through.
    known: Known,
    /// Counts what became known, so that the answers on screen are looked through again.
    epoch: usize,
    stale: bool,
    asked: usize,
    /// The chat whose answers were looked through.
    reads: String,
    read: HashMap<usize, Read>,
    pick: Option<Ask>,
    /// What `@ida` in the last message of a chat meant.
    sent: HashMap<String, SharedString>,
    /// What is on its way to IDA, and what was clicked meanwhile, with the programs of its text.
    going: Option<Vec<Place>>,
    then: Option<(Vec<Place>, Vec<Prog>)>,
    /// The files are being read.
    reading: bool,
    later: Vec<(String, String)>,
}

impl Goto {
    pub fn new() -> Self {
        Self::with(Kept::load("goto"), open::read(&open::folder(), &[]))
    }

    fn with(kept: Kept<Memory>, open: Vec<Here>) -> Self {
        let mut goto = Self {
            kept,
            unsaved: false,
            open,
            heard: Heard::default(),
            known: Known::default(),
            epoch: 0,
            stale: true,
            asked: 0,
            reads: String::new(),
            read: HashMap::new(),
            pick: None,
            sent: HashMap::new(),
            going: None,
            then: None,
            reading: false,
            later: vec![],
        };
        goto.name_programs();
        goto
    }

    fn name_programs(&mut self) {
        let all = self.kept.now.seen.iter().map(|p| &p.program).chain(self.heard.findings.iter().map(|f| &f.program));
        let mut names: Vec<_> = all.filter(|name| !name.is_empty()).cloned().collect();
        names.sort_unstable();
        names.dedup();
        self.known.programs = Rc::new(names);
    }

    /// The programs that a chat is about: those it worked with here, and those that it changed as the history has it.
    fn progs(&self, chat: &str) -> Vec<Prog> {
        let now = &self.kept.now;
        let mut all = now.chats.iter().find(|c| c.chat == chat).map_or(vec![], |c| c.progs.clone());
        for prog in self.heard.chats.iter().filter(|c| c.chat == chat).map(|c| now.full(Prog::named(&c.file, hex(&c.base)))) {
            match all.iter_mut().find(|p| p.same(&prog)) {
                Some(own) => _ = own.learn(&prog),
                None => all.push(prog),
            }
        }
        all
    }

    /// The checksum of a program that a chat works on in IDA and that is open there. A model calls it by its name, which others
    /// have too: if it could be more than one, or its image base is another, nobody knows.
    fn sum_of(&self, chat: &str, program: &str, base: Option<u64>) -> Option<&str> {
        let named = |name: &str| !name.is_empty() && name.eq_ignore_ascii_case(program);
        let own: Vec<_> = self.progs(chat).into_iter().filter(|p| named(&p.program) || self.open.iter().any(|h| named(&h.program) && h.fits(p))).collect();
        let sum = &self.open.iter().find(|h| named(&h.program) && !h.sum.is_empty() && own.iter().any(|p| h.fits(p)))?.sum;
        let one = own.iter().all(|p| p.sum == *sum) && self.open.iter().any(|h| h.sum == *sum && base.is_none_or(|b| b == h.base));
        one.then_some(sum)
    }

    /// What is known for the texts of a chat. One that says nothing of its programs can be about each that was open.
    fn known_in(&self, chat: &str) -> Known {
        let own: Vec<_> = self.progs(chat).into_iter().filter(|p| p.end > 0).collect();
        Known { progs: if own.is_empty() { self.kept.now.seen.clone() } else { own }, ..self.known.clone() }
    }

    /// Takes in what is open now, and says whether that was anything new.
    fn saw(&mut self) -> bool {
        let (mut new, now) = (false, &mut self.kept.now);
        for prog in self.open.iter().rev().map(Here::prog) {
            match now.seen.iter().position(|s| s.sum == prog.sum && s.database == prog.database) {
                Some(at) if now.seen[at] == prog => {}
                at => {
                    at.map(|at| now.seen.remove(at));
                    now.seen.push(prog.clone());
                    new = true;
                }
            }
            let renewed = now.renewed(&prog.database);
            for own in now.chats.iter_mut().flat_map(|c| &mut c.progs).filter(|p| p.same(&prog) && !(renewed && p.sum.is_empty())) {
                new |= own.learn(&prog);
            }
        }
        now.seen.drain(..now.seen.len().saturating_sub(SEEN));
        for here in &mut self.open {
            here.anew = now.renewed(&here.database);
        }
        self.unsaved |= new;
        new
    }

    /// Remembers that a chat is about a program, and says whether that is new.
    fn learn(&mut self, chat: &str, helper: bool, prog: Prog) -> bool {
        let now = &mut self.kept.now;
        let prog = now.full(prog);
        // The one that was used last stands at the end.
        let mut about = now.chats.iter().position(|c| c.chat == chat).map_or_else(|| About { chat: chat.into(), helper, progs: vec![] }, |at| now.chats.remove(at));
        let new = match about.progs.iter_mut().find(|p| p.same(&prog)) {
            Some(own) => own.learn(&prog),
            None => {
                about.progs.push(prog);
                about.progs.drain(..about.progs.len().saturating_sub(EACH));
                true
            }
        };
        // Helpers have room of their own, for a long list has more of them than the person has chats.
        let alike = |c: &About| c.helper == about.helper;
        if now.chats.iter().filter(|c| alike(c)).count() >= CHATS && let Some(at) = now.chats.iter().position(alike) {
            now.chats.remove(at);
        }
        now.chats.push(about);
        self.unsaved |= new;
        new
    }

    /// The place of a change in IDA. `file`: the database, if that is known.
    fn changed(&self, title: &str, ea: &str, offset: &str, file: &str, chat: &str) -> Vec<Place> {
        let base = hex(ea).zip(hex(offset)).and_then(|(ea, far)| ea.checked_sub(far));
        match Place::change(title, ea, base, file) {
            Some(place) if file.contains(['/', '\\']) => vec![place],
            // Nobody said which file that is, so only the chat tells.
            Some(place) => vec![Place { said: place.said, at: place.at, ..Place::from(format!("chat:{chat}")) }],
            // A name can be known in other programs too.
            None => {
                let (now, names) = (&self.kept.now, self.known.names.get(ea));
                let own = now.full(Prog::named(file, None));
                names.into_iter().flatten().filter(|p| now.full(p.prog()).same(&own)).cloned().collect()
            }
        }
    }

    fn hear(&mut self, heard: Heard) {
        let (mut names, mut points) = (HashMap::<String, Vec<Place>>::new(), HashSet::new());
        let found = heard.findings.iter().filter_map(|f| {
            let at = format!("0x{}", f.rva);
            let (rva, seen) = if f.base_known == 1 { (&*at, "") } else { ("", &*at) };
            let place = Place::finding(&f.name, &f.program, &f.build, rva, seen)?;
            Some((place, if f.base_known == 1 { f.program.to_lowercase() } else { String::new() }))
        });
        let set = heard.changes.iter().filter_map(|c| Some((Place::change(&c.name, &c.ea, hex(&c.base), &c.file)?, String::new())));
        for (place, program) in found.chain(set) {
            points.insert((program, place.number()));
            if !place.said.contains(char::is_whitespace) {
                names.entry(place.said.clone()).or_default().push(place);
            }
        }
        (self.known.names, self.known.points) = (Rc::new(names), Rc::new(points));
        self.heard = heard;
        self.name_programs();
    }
}

/// Whether this name after an `@` means the cursor in IDA.
pub fn word(name: &str) -> bool {
    name.eq_ignore_ascii_case("ida")
}

/// Whether a tool is one of an IDA server's, by the name that OMP gives it.
fn of_ida(tool: &str) -> bool {
    tool.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with("ida") || w == "idb")
}

fn asks(text: &str) -> bool {
    records(text).iter().any(|name| word(name))
}

/// What pointing at a link says.
fn hint(places: &[Place]) -> String {
    let what = places.first().filter(|p| !p.loose() && !p.program.is_empty()).map(|p| if places.iter().all(|o| o.program == p.program) { format!("{} in {}. ", p.said, p.program) } else { format!("{}. ", p.said) });
    format!("{}Click to show it in IDA.", what.map(|w| plain(&w)).unwrap_or_default())
}

/// Where the cursor stands, in a few words.
fn stands(here: &Here) -> String {
    match (here.ea, &*here.name) {
        (u64::MAX, _) => here.program.clone(),
        (ea, "") => format!("0x{ea:X} in {}", here.program),
        (ea, name) => format!("{name}, 0x{ea:X} in {}", here.program),
    }
}

/// The same for a model.
fn record(here: &Here) -> String {
    let file = here.database.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut all = vec![match (here.ea, &*here.name) {
        (u64::MAX, _) => "The cursor in IDA stands at no address now.".to_string(),
        (ea, "") => format!("The cursor in IDA stands at 0x{ea:X}, outside of any function."),
        (ea, name) => format!("The cursor in IDA stands at 0x{ea:X}, in {name}, which starts at 0x{:X}.", here.start),
    }];
    all.push(format!("- Program: {}", here.program));
    if !here.sum.is_empty() {
        all.push(format!("- SHA-256 of the program begins with: {}", here.sum));
    }
    let from = here.ea.checked_sub(here.base).filter(|_| here.ea != u64::MAX).map(|far| format!(", so it is 0x{far:X} from there")).unwrap_or_default();
    all.push(format!("- Image base: 0x{:X}{from}", here.base));
    all.push(format!("- Database: {}", plain(file)));
    if !here.line.is_empty() {
        all.push(format!("- The line there: {}", here.line));
    }
    all.join("\n")
}

/// What to do if no program is open in IDA, and whether that is done under Settings, Other programs. `ever`: one was open before.
fn closed(there: There, name: &str, ever: bool) -> (String, bool) {
    let doors = |what: &str| (format!("Luma cannot reach IDA yet. Press {what} next to IDA under Settings, Other programs, then start IDA again."), true);
    match there {
        There::No => doors("Install"),
        There::Old => doors("Update"),
        There::Nowhere => ("IDA was not started on this PC yet. Start it once, then press Install next to IDA under Settings, Other programs.".into(), false),
        There::Yes => {
            let again = if ever { "" } else { " If IDA is open already, start it again once: only then is Luma's plugin in it." };
            (format!("No program is open in IDA. Open {} there, then click again.{again}", if name.is_empty() { "yours" } else { name }), false)
        }
    }
}

/// The title of the question which window it is, and the line under it.
fn question(why: &Why, place: &Place, places: usize) -> (&'static str, String) {
    let kind = place.about.split(':').next().unwrap_or_default();
    let for_this = match kind {
        "chat" => "It remembers your answer for this chat.",
        "list" => "It remembers your answer for this list.",
        _ => "It remembers your answer.",
    };
    match why {
        Why::Program => ("Which program is this?", format!("Luma does not know which program {} is from. {for_this}", place.said)),
        Why::Build(name) if kind == "build" && place.build.is_empty() => ("Which build is this?", format!("The finding does not say which build of {name} is meant. Luma remembers your answer.")),
        Why::Build(name) if kind == "build" => ("Which build is this?", format!("The finding is from {name}, but has no checksum to know that one by. Luma remembers your answer.")),
        // The place has the name of the program in it.
        Why::Build(name) if place.loose() => ("Which build is this?", format!("Luma does not know which {name} is meant. {for_this}")),
        Why::Build(name) => ("Which build is this?", format!("Luma does not know which {name} {} is from. {for_this}", place.said)),
        Why::Closed(name) => ("That build is not open in IDA", format!("This is from {name}. Open it in IDA, or pick one of these.")),
        Why::Several if places > 1 => ("Which of them is this?", format!("{} is known in more than one of these.", place.said)),
        Why::Several => ("Which of them is this?", format!("This {} is about more than one {}.", if kind == "list" { "list" } else { "chat" }, if place.program.is_empty() { "program" } else { &place.program })),
    }
}

/// What the person knows a program by that is open in IDA.
fn build(here: &Here) -> String {
    format!("{} {}", here.program, here.sum).trim_end().into()
}

/// A notice with a button, in the place of the last one.
fn offer(notice: Notification, label: &'static str, cx: &Context<Luma>, act: impl Fn(&mut Luma, &mut Window, &mut Context<Luma>) + 'static) -> Notification {
    let (view, act) = (cx.weak_entity(), Rc::new(act));
    notice.id::<Goto>().action(move |_, _, cx| {
        let (view, act) = (view.clone(), act.clone());
        Button::new("goto-offer").label(label).on_click(cx.listener(move |notice, _, window, cx| {
            notice.dismiss(window, cx);
            let _ = view.update(cx, |this, cx| act(this, window, cx));
        }))
    })
}

impl Luma {
    fn goto_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.goto.stale {
            self.goto_ask(cx);
        }
        // Not at once each time, for the many chats of a list learn something in the same moment.
        let g = &mut self.parts.goto;
        if std::mem::take(&mut g.unsaved) && let Err(why) = g.kept.save() {
            self.fail(why, window, cx);
        }
        for (chat, db) in std::mem::take(&mut self.parts.goto.later) {
            self.goto_tool(&chat, db, cx);
        }
        if std::mem::replace(&mut self.parts.goto.reading, true) {
            return;
        }
        let before = self.parts.goto.open.clone();
        cx.spawn(async move |this, cx| {
            let open = cx.background_spawn(async move { open::read(&open::folder(), &before) }).await;
            let _ = this.update(cx, |this, cx| {
                this.parts.goto.reading = false;
                this.goto_saw(open, cx);
            });
        })
        .detach();
    }

    fn goto_news(&mut self, event: &Event, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Folder => {
                self.parts.goto.stale = true;
                self.parts.goto.later.clear();
            }
            Event::Ended { .. } => self.parts.goto.stale = true,
            Event::Shown { chat } | Event::Sent { chat } => {
                self.parts.goto.stale = true;
                // What the menu in IDA wrote into a message says which program it is about.
                let own = self.chats.iter().find(|c| c.known.id == *chat);
                let progs: Vec<_> = own.into_iter().flat_map(|c| &c.messages).filter(|m| m.prompt.contains("- SHA-256 of the program: ")).flat_map(|m| spots::told(&m.prompt)).collect();
                self.goto_learn(chat, progs, cx);
            }
            Event::Frame { chat, raw } if raw["type"] == "tool_execution_start" && of_ida(raw["toolName"].as_str().unwrap_or_default()) => {
                let db = database(&raw["args"], "");
                if !db.starts_with("the open database") {
                    self.goto_tool(chat, db, cx);
                }
            }
            _ => {}
        }
    }

    /// Something was found or set, so the names are read again.
    pub fn goto_stale(&mut self) {
        self.parts.goto.stale = true;
    }

    /// A chat works with this database. Which file that is may only be known later, when the list of them was read.
    fn goto_tool(&mut self, chat: &str, db: String, cx: &mut Context<Self>) {
        let Some(file) = self.idalog_path(&db).map(String::from).or_else(|| db.contains('/').then(|| db.clone())) else {
            let (later, new) = (&mut self.parts.goto.later, (chat.to_string(), db));
            if !later.contains(&new) {
                later.push(new);
                later.drain(..later.len().saturating_sub(LATER));
            }
            return;
        };
        // What it works in now is what lies at that path now.
        let prog = self.parts.goto.open.iter().find(|h| same_file(&h.database, &file)).map_or_else(|| Prog::named(&file, None), Here::prog);
        self.goto_learn(chat, vec![prog], cx);
    }

    /// The checksum for a finding that a model saves without one, by the program and the image base that it names.
    pub fn goto_sum(&mut self, chat: &str, program: &str, base: &str, cx: &mut Context<Self>) -> Option<String> {
        // Which file its database is may have become known only now.
        for (chat, db) in std::mem::take(&mut self.parts.goto.later) {
            self.goto_tool(&chat, db, cx);
        }
        let digits = base.trim().trim_start_matches("0x").trim_start_matches("0X");
        let base = if digits.is_empty() { None } else { Some(hex(&format!("0x{digits}"))?) };
        self.parts.goto.sum_of(chat, &spots::program(program.trim()), base).map(String::from)
    }

    fn goto_learn(&mut self, chat: &str, progs: Vec<Prog>, cx: &mut Context<Self>) {
        let helper = self.chats.iter().any(|c| c.known.id == chat && c.known.hidden);
        let new = progs.into_iter().fold(false, |new, prog| self.parts.goto.learn(chat, helper, prog) || new);
        if new && chat == self.current {
            self.goto_new(cx);
        } else if new {
            cx.notify();
        }
    }

    /// More is known now, so the answers on screen are looked through again.
    fn goto_new(&mut self, cx: &mut Context<Self>) {
        self.parts.goto.epoch += 1;
        self.parts.goto.name_programs();
        let all = self.chat().map_or(0, |c| c.messages.len());
        self.scroller.update(cx, |s, cx| s.remeasure_items(0..all, cx));
        cx.notify();
    }

    fn goto_ask(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.saved.project.clone() else { return };
        let Some(answer) = self.history.ask(json!({ "op": "goto_known", "cwd": project })) else { return };
        let g = &mut self.parts.goto;
        (g.stale, g.asked) = (false, g.asked + 1);
        let asked = g.asked;
        cx.spawn(async move |this, cx| {
            let Ok(mut answer) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                let heard: Heard = serde_json::from_value(answer["data"].take()).unwrap_or_default();
                let g = &mut this.parts.goto;
                if g.asked != asked || g.heard == heard {
                    return;
                }
                g.hear(heard);
                this.goto_new(cx);
            });
        })
        .detach();
    }

    /// Takes over what is open in IDA now.
    fn goto_saw(&mut self, open: Vec<Here>, cx: &mut Context<Self>) {
        let g = &mut self.parts.goto;
        let names = |all: &[Here]| all.iter().map(|h| (h.pid, h.database.clone())).collect::<Vec<_>>();
        // To draw everything anew for each step of the cursor would be too much. Only what `@ida` is shows it.
        let moved = names(&g.open) != names(&open) || g.open.first().map(stands) != open.first().map(stands) && asks(&self.input.read(cx).value());
        g.open = open;
        if g.saw() {
            self.goto_new(cx);
        } else if moved {
            cx.notify();
        }
    }

    /// The words of an answer with its links: to files, and to places in IDA.
    pub fn goto_words(&mut self, i: usize, cx: &mut Context<Self>) -> SharedString {
        let words = self.shelf_words(i, cx);
        let ended = self.chat().and_then(|c| c.messages.get(i)).is_some_and(|m| m.end != End::Running);
        if !ended || words.is_empty() {
            return words;
        }
        let g = &mut self.parts.goto;
        if g.reads != self.current {
            g.read.clear();
            g.reads.clone_from(&self.current);
        }
        if let Some(read) = g.read.get(&i).filter(|r| r.epoch == g.epoch && r.source == words) {
            return read.text.clone();
        }
        let (text, places) = linked(&words, &g.known_in(&self.current), &Place::from(format!("chat:{}", self.current)));
        let text = SharedString::from(text);
        g.read.insert(i, Read { source: words, epoch: g.epoch, text: text.clone(), places: places.into() });
        text
    }

    fn goto_places(&self, i: usize) -> Arc<[Vec<Place>]> {
        let g = &self.parts.goto;
        g.read.get(&i).filter(|_| g.reads == self.current).map_or_else(|| Arc::from([]), |r| r.places.clone())
    }

    /// Says what a link in an answer leads to.
    pub fn goto_hint(&self, i: usize) -> impl Fn(&SharedString, &mut Window, &mut App) -> AnyView + Send + Sync + use<> {
        let (places, file) = (self.goto_places(i), self.shelf_hint(i));
        move |url, window, cx| match meant(&places, url) {
            Some(places) => Tooltip::new(hint(places)).build(window, cx),
            None => file(url, window, cx),
        }
    }

    /// A link in an answer was clicked.
    pub fn goto_click(&mut self, i: usize, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        match meant(&self.goto_places(i), url).map(<[Place]>::to_vec) {
            Some(places) => self.goto_show(places, self.parts.goto.progs(&self.current), window, cx),
            None => self.shelf_click(i, url, window, cx),
        }
    }

    /// The same for a text that is about one program, such as that of a finding.
    pub fn goto_linked(&self, text: &str, from: &Place) -> (String, Arc<[Vec<Place>]>) {
        let g = &self.parts.goto;
        let own = |p: &&Prog| if spots::sum(&from.build).is_empty() || p.sum.is_empty() { p.program.eq_ignore_ascii_case(&from.program) } else { p.sum == spots::sum(&from.build) };
        let (text, places) = linked(text, &Known { progs: g.kept.now.seen.iter().filter(own).cloned().collect(), ..g.known.clone() }, from);
        (text, places.into())
    }

    pub fn goto_told(places: Arc<[Vec<Place>]>) -> impl Fn(&SharedString, &mut Window, &mut App) -> AnyView + Send + Sync {
        move |url, window, cx| Tooltip::new(meant(&places, url).map_or_else(|| plain(&url.chars().take(300).collect::<String>()), hint)).build(window, cx)
    }

    pub fn goto_follow(&mut self, places: &[Vec<Place>], url: &str, from: &Place, window: &mut Window, cx: &mut Context<Self>) {
        match meant(places, url) {
            Some(places) => self.goto_show(places.to_vec(), vec![self.parts.goto.kept.now.full(from.prog())], window, cx),
            None => self.open_link(url, window, cx),
        }
    }

    /// "Show in IDA", for something that has a place. `chat` is where it was said, if only that tells which program it is from.
    pub fn goto_button(&self, id: &'static str, places: Vec<Place>, chat: &str, cx: &mut Context<Self>) -> Option<Button> {
        let progs = self.parts.goto.progs(chat);
        (!places.is_empty()).then(|| button(id, "Show in IDA").on_click(cx.listener(move |this, _, window, cx| this.goto_show(places.clone(), progs.clone(), window, cx))))
    }

    /// The place of a change in IDA. What the model gave for it can be an address or a name.
    pub fn goto_change(&self, title: &str, ea: &str, offset: &str, file: &str, chat: &str) -> Vec<Place> {
        self.parts.goto.changed(title, ea, offset, file, chat)
    }

    /// Which of these windows a place belongs to, or what it is from if that is known and not open.
    pub fn goto_among(&self, places: &[Place], chat: &str, open: &[Here]) -> Result<usize, Option<String>> {
        let g = &self.parts.goto;
        match choose(places, &g.progs(chat), &g.kept.now.picks, open) {
            Choice::Go { at, by: By::Itself | By::Answer { other: false }, .. } => Ok(at),
            Choice::Ask(Why::Closed(name)) => Err(Some(name)),
            _ => Err(None),
        }
    }

    /// The place that a line of a list is about: the first in what was given for it and in its answers.
    pub fn goto_row<'a>(&self, list: u64, chat: &str, texts: impl Iterator<Item = &'a String>) -> Vec<Place> {
        let (known, from) = (self.parts.goto.known_in(chat), Place::from(format!("list:{list}")));
        texts.flat_map(|text| spots::places(text, &known, &from)).next().unwrap_or_default()
    }

    /// Shows a place in the window of IDA that has its program open, or asks which one that is.
    fn goto_show(&mut self, places: Vec<Place>, progs: Vec<Prog>, window: &mut Window, cx: &mut Context<Self>) {
        let g = &mut self.parts.goto;
        if let Some(going) = &g.going {
            // The second click of a double one means the same. One on something else counts, as soon as this one is done.
            g.then = (*going != places).then_some((places, progs));
            return;
        }
        g.going = Some(places.clone());
        let before = g.open.clone();
        cx.spawn_in(window, async move |this, cx| {
            let open = cx.background_spawn(async move { open::read(&open::folder(), &before) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.goto_saw(open, cx);
                if this.goto_then(window, cx) {
                    return;
                }
                let g = &mut this.parts.goto;
                match choose(&places, &progs, &g.kept.now.picks, &g.open) {
                    Choice::Go { at, ea, by } => {
                        let here = g.open[at].clone();
                        this.goto_jump(places, progs, here, ea, by, window, cx);
                    }
                    Choice::Ask(why) => {
                        g.pick = Some(Ask { places, progs, why });
                        cx.notify();
                    }
                    Choice::Outside { at, ea } => {
                        let name = g.open[at].program.clone();
                        this.fail(format!("0x{ea:X} is not in {name}, which is open in IDA."), window, cx);
                    }
                    Choice::Nothing => this.goto_closed(&places, &progs, window, cx),
                }
            });
        })
        .detach();
    }

    /// Nothing is on its way any more. Whether the person clicked something else meanwhile, which is shown now.
    fn goto_then(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.parts.goto.going = None;
        let then = self.parts.goto.then.take();
        then.map(|(places, progs)| self.goto_show(places, progs, window, cx)).is_some()
    }

    fn goto_closed(&self, places: &[Place], progs: &[Prog], window: &mut Window, cx: &mut Context<Self>) {
        let of_chat = if let [one] = progs { &*one.program } else { "" };
        let name = places.first().map(|p| &*p.program).filter(|name| !name.is_empty()).unwrap_or(of_chat);
        let (text, doors) = closed(there(), &plain(name), !self.parts.goto.kept.now.seen.is_empty());
        let notice = Notification::error(text);
        let notice = if doors { offer(notice, "Open settings", cx, |this, window, cx| this.go(Page::More("doors"), window, cx)) } else { notice.id::<Goto>() };
        window.push_notification(notice.autohide(false), cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn goto_jump(&mut self, places: Vec<Place>, progs: Vec<Prog>, here: Here, ea: u64, by: By, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.goto.going = Some(places.clone());
        cx.spawn_in(window, async move |this, cx| {
            let to = here.clone();
            let went = cx.background_spawn(async move { open::go(&open::folder(), &to, ea, PATIENCE) }).await;
            let number = this.update_in(cx, |this, window, cx| {
                if this.goto_then(window, cx) {
                    return None;
                }
                match went {
                    Ok(number) => {
                        match by {
                            By::Itself => {}
                            By::Answer { other } => this.goto_picked(places, progs, &here, other, window, cx),
                            By::Name => {
                                let text = format!("Shown in {}, where {} is known. The text is about another program or build.", build(&here), plain(&places[0].said));
                                window.push_notification(Notification::success(text).id::<Goto>().autohide(true), cx);
                            }
                        }
                        return Some(number);
                    }
                    Err(Not::Busy) => this.fail(BUSY.into(), window, cx),
                    Err(_) => this.fail(format!("{} is not open in IDA any more.", here.program), window, cx),
                }
                None
            });
            let Ok(Some(number)) = number else { return };
            let came = cx.background_spawn(async move { open::came(&open::folder(), &here, &number, ANSWER) }).await;
            if came == Err(Not::Refused) {
                let _ = this.update_in(cx, |this, window, cx| this.fail(format!("IDA could not go to 0x{ea:X}."), window, cx));
            }
        })
        .detach();
    }

    /// Says that it went by an answer from before, so that nobody takes another build for the right one.
    fn goto_picked(&self, places: Vec<Place>, progs: Vec<Prog>, here: &Here, other: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = format!("Shown in {}, as you picked.{}", build(here), if other { " The address is from another program or build." } else { "" });
        let notice = offer(Notification::success(text), "Pick another", cx, move |this, _, cx| {
            // Without the answer it asks again.
            let why = match choose(&places, &progs, &[], &this.parts.goto.open) {
                Choice::Ask(why) => why,
                _ => Why::Program,
            };
            this.parts.goto.pick = Some(Ask { places: places.clone(), progs: progs.clone(), why });
            cx.notify();
        });
        window.push_notification(notice.autohide(true), cx);
    }

    /// The person said which one it is.
    fn goto_answered(&mut self, pid: u32, window: &mut Window, cx: &mut Context<Self>) {
        let g = &mut self.parts.goto;
        let Some(ask) = g.pick.take() else { return };
        cx.notify();
        let Some(here) = g.open.iter().find(|h| h.pid == pid).cloned() else { return };
        let Some((at, ea)) = within(&ask.places, &ask.progs, &here) else { return };
        answered(&mut g.kept.now.picks, &ask.places[at], &ask.progs, &here, &g.open);
        if let Err(why) = g.kept.save() {
            self.fail(why, window, cx);
        }
        self.goto_jump(ask.places, ask.progs, here, ea, By::Itself, window, cx);
    }

    fn goto_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let g = &self.parts.goto;
        let ask = g.pick.as_ref()?;
        let (title, about) = question(&ask.why, ask.places.first()?, ask.places.len());
        let lines = g.open.iter().map(|here| {
            let (pid, file) = (here.pid, here.database.rsplit(['/', '\\']).next().unwrap_or_default().to_string());
            let inside = within(&ask.places, &ask.progs, here).is_some();
            let cursor = match (here.ea, &*here.name) {
                (u64::MAX, _) => String::new(),
                (ea, "") => format!("cursor at 0x{ea:X}"),
                (_, name) => format!("cursor in {name}"),
            };
            let more = if inside { [file.clone(), here.sum.clone(), cursor].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ") } else { "The address is not in it".into() };
            let label = [here.program.clone(), file, here.sum.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
            let id = SharedString::from(format!("goto-{pid}"));
            if inside {
                keyed(entry(id, false)).aria_label(label).child(pair(here.program.clone(), more)).on_click(once(cx, move |this, window, cx| this.goto_answered(pid, window, cx))).into_any_element()
            } else {
                div().id(id).test_support().aria_label(format!("{label}, {more}")).flex_none().px(px(9.)).py(px(7.)).text_color(rgb(DIM)).child(pair(here.program.clone(), more)).into_any_element()
            }
        });
        let none = g.open.is_empty().then(|| small().child("No program is open in IDA any more. Open one there, then click again."));
        let warn = matches!(ask.why, Why::Closed(_)).then(|| small().px(px(9.)).pb(px(6.)).child("In another build something else may stand at that place."));
        let content = body("goto-which").px(px(9.)).gap(px(2.)).children(warn).children(lines).children(none);
        Some(self.modal(520., title, plain(&about), content, foot().justify_end().child(self.cancel("Cancel", cx)), cx))
    }

    /// What `@ida` in the message box means now.
    fn goto_named(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !asks(&self.input.read(cx).value()) {
            return None;
        }
        let line = small().min_w_0().line_clamp(2);
        let line = match self.parts.goto.open.first() {
            Some(here) => line.child(format!("@ida is {}", stands(here))),
            None => line.text_color(rgb(WAIT)).child(CLOSED),
        };
        Some(row().min_h(px(28.)).child(line).into_any_element())
    }

    /// Keeps in a message of the person's what `@ida` means now. It may have to wait, and the cursor goes on meanwhile.
    pub fn goto_pin(&mut self, id: &str, words: &mut Words, cx: &mut Context<Self>) -> Result<(), String> {
        if words.foreign || words.ida.is_some() || !asks(&said(&words.text)) {
            return Ok(());
        }
        let open = open::read(&open::folder(), &self.parts.goto.open);
        self.goto_saw(open, cx);
        let here = self.parts.goto.open.first().ok_or_else(|| format!("{CLOSED} Open one, or take @ida out."))?;
        words.ida = Some(record(here).into());
        let prog = here.prog();
        self.goto_learn(id, vec![prog], cx);
        Ok(())
    }

    /// The same for one that goes out now. Until the next one it is what `@ida` means in this chat.
    pub fn goto_sent(&mut self, id: &str, mut words: Words, cx: &mut Context<Self>) -> Result<Words, String> {
        self.goto_pin(id, &mut words, cx)?;
        let sent = &mut self.parts.goto.sent;
        match &words.ida {
            Some(ida) => sent.insert(id.into(), ida.clone()),
            None => sent.remove(id),
        };
        Ok(words)
    }

    /// What goes along under the last message of a chat that says `@ida`, in the form of an answer of the history.
    pub fn goto_record(&self, chat: &str) -> Option<oneshot::Receiver<Value>> {
        let g = &self.parts.goto;
        // Of one that was sent before Luma started, nobody knows any more what it meant.
        let now = || Some(record(open::read(&open::folder(), &g.open).first()?).into());
        let (tell, told) = oneshot::channel();
        let answer = match g.sent.get(chat).cloned().or_else(now) {
            Some(ida) => json!({ "data": ida.as_str() }),
            None => json!({ "why": format!("{CLOSED} Open one, or take @ida out of the message.") }),
        };
        let _ = tell.send(answer);
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::open::{Here, Why};
    use super::spots::{Place, Prog};
    use super::{CHATS, EACH, Goto, closed, hint, of_ida, question, record, stands};
    use crate::doors::ida::There;
    use crate::keep::Kept;
    use serde_json::json;
    use std::collections::HashSet;

    fn at(ea: u64) -> Here {
        Here { program: "demo.exe".into(), database: "D:\\work\\demo.exe.i64".into(), sum: "3f2a9c01b7de".into(), base: 0x140000000, end: 0x148000000, ea, name: "TakeAmount".into(), start: 0x1401A2B30, line: "mov eax, [rcx+1A0h]".into(), ..Default::default() }
    }

    #[test]
    fn a_model_is_told_where_the_cursor_stands() {
        let all = "The cursor in IDA stands at 0x1401A2B44, in TakeAmount, which starts at 0x1401A2B30.\n- Program: demo.exe\n- SHA-256 of the program begins with: 3f2a9c01b7de\n- Image base: 0x140000000, so it is 0x1A2B44 from there\n- Database: demo.exe.i64\n- The line there: mov eax, [rcx+1A0h]";
        assert_eq!(record(&at(0x1401A2B44)), all);
        let bare = Here { name: String::new(), sum: String::new(), line: String::new(), ..at(0x140000010) };
        assert_eq!(record(&bare), "The cursor in IDA stands at 0x140000010, outside of any function.\n- Program: demo.exe\n- Image base: 0x140000000, so it is 0x10 from there\n- Database: demo.exe.i64");
        assert_eq!([stands(&at(0x1401A2B44)), stands(&bare), stands(&at(u64::MAX))], ["TakeAmount, 0x1401A2B44 in demo.exe", "0x140000010 in demo.exe", "demo.exe"]);
        assert!(record(&at(u64::MAX)).starts_with("The cursor in IDA stands at no address now.\n- Program: demo.exe\n"));
    }

    /// Not one from the person's own folder.
    fn empty() -> Goto {
        Goto::with(Kept::load(&std::env::temp_dir().join(format!("goto-{}", uuid::Uuid::new_v4())).display().to_string()), vec![])
    }

    #[test]
    fn what_the_history_knows_becomes_names() {
        let mut goto = empty();
        goto.hear(serde_json::from_value(json!({
            "findings": [
                { "id": 1, "name": "TakeAmount", "program": "Demo.exe", "build": "1.0.3 3f2a9c01b7de", "rva": "00000000001a2b30", "base_known": 1 },
                { "id": 2, "name": "TakeAmount", "program": "Demo.exe", "build": "1.0.4", "rva": "00000001401a3000", "base_known": 0 },
                { "id": 3, "name": "Lowers the credit", "program": "tool.exe", "build": "", "rva": "0000000000002000", "base_known": 1 },
            ],
            "changes": [{ "name": "CReader::Fill", "ea": "sub_1401A4000", "file": "D:/work/demo.exe.i64", "base": "" }, { "name": "Bad", "ea": "x", "file": "", "base": "" }],
        })).unwrap());
        let names = &goto.known.names;
        assert_eq!((names.len(), names["TakeAmount"].len(), names["CReader::Fill"][0].program.as_str()), (2, 2, "demo.exe"));
        let points: HashSet<_> = [("demo.exe", 0x1A2B30), ("", 0x1401A3000), ("tool.exe", 0x2000), ("", 0x1401A4000)].map(|(p, n)| (p.to_string(), n)).into();
        assert_eq!((&*goto.known.points, &**goto.known.programs), (&points, &["Demo.exe".to_string(), "tool.exe".into()][..]));
        assert_eq!([hint(&names["TakeAmount"]), hint(&[Place::from("chat:x".into())])], ["TakeAmount in Demo.exe. Click to show it in IDA.", "Click to show it in IDA."]);
    }

    #[test]
    fn a_chat_learns_what_it_is_about() {
        let mut goto = empty();
        let learn = |goto: &mut Goto, chat: &str, file: &str| goto.learn(chat, false, Prog::named(file, None));
        assert!(learn(&mut goto, "one", "d:/work/DEMO.exe") && !learn(&mut goto, "one", "d:/work/DEMO.exe"));
        // Nothing says yet where its addresses lie.
        assert_eq!(goto.known_in("one").progs, []);
        goto.open = vec![at(0)];
        assert!(goto.saw() && !goto.saw());
        assert_eq!((&*goto.progs("one")[0].sum, goto.known_in("one").progs.len(), goto.known_in("two").progs.len()), ("3f2a9c01b7de", 1, 1));
        // A copy of the same program under another name is one more that was seen, and no other one for the chat.
        goto.open = vec![at(0), Here { database: "E:\\copy.i64".into(), ..at(0) }];
        assert!(goto.saw() && !goto.saw());
        assert_eq!((goto.kept.now.seen.len(), goto.progs("one").len()), (2, 1));
        // A name without its folder may be that one or another, so it counts by itself.
        assert!(learn(&mut goto, "one", "demo.exe.i64") && !learn(&mut goto, "one", "DEMO.exe.i64"));
        assert_eq!(goto.progs("one").len(), 2);
        assert!((0..40).all(|i| learn(&mut goto, "one", &format!("d:/{i}.exe"))));
        assert_eq!(goto.progs("one").len(), EACH);
        // The many helpers of a list do not push it out, but newer chats do. The one that is used again counts as new.
        assert!((0..400).all(|i| goto.learn(&format!("row {i}"), true, Prog::named("d:/a.exe", None))));
        assert_eq!((goto.kept.now.chats.len(), goto.progs("one").len(), goto.progs("row 0").len(), goto.progs("row 399").len()), (CHATS + 1, EACH, 0, 1));
        assert!((0..CHATS - 1).all(|i| learn(&mut goto, &format!("chat {i}"), "d:/a.exe")) && !learn(&mut goto, "one", "d:/39.exe"));
        assert!((0..5).all(|i| learn(&mut goto, &format!("new {i}"), "d:/a.exe")));
        assert_eq!((goto.kept.now.chats.len(), goto.progs("one").len(), goto.progs("chat 0").len(), goto.progs("new 4").len()), (2 * CHATS, EACH, 0, 1));
    }

    #[test]
    fn a_finding_gets_the_checksum_of_what_its_chat_works_on() {
        let mut goto = empty();
        let new = Here { sum: "9be1c07a52d3".into(), database: "D:\\new\\demo.exe.i64".into(), ..at(0) };
        goto.open = vec![new.clone(), at(0)];
        goto.saw();
        // Others may be open too, but this chat looked at none of them.
        assert_eq!(goto.sum_of("one", "demo.exe", None), None);
        goto.learn("one", false, at(0).prog());
        assert_eq!(["demo.exe", "DEMO.EXE", "tool.exe", ""].map(|name| goto.sum_of("one", name, Some(0x140000000))), [Some("3f2a9c01b7de"), Some("3f2a9c01b7de"), None, None]);
        // It read the address from another database.
        assert_eq!((goto.sum_of("one", "demo.exe", Some(0x400000)), goto.sum_of("one", "demo.exe", None)), (None, Some("3f2a9c01b7de")));
        // It works on two builds, so its name does not tell which one is meant.
        goto.learn("one", false, new.prog());
        assert_eq!(goto.sum_of("one", "demo.exe", Some(0x140000000)), None);
        // One that is not open any more could have been renewed.
        goto.learn("two", false, at(0).prog());
        goto.open = vec![new];
        assert_eq!(goto.sum_of("two", "demo.exe", None), None);
    }

    #[test]
    fn the_history_tells_more_of_a_chat() {
        let mut goto = empty();
        goto.open = vec![at(0)];
        goto.saw();
        goto.learn("one", false, Prog::named("d:/tool.exe.i64", None));
        goto.hear(serde_json::from_value(json!({ "chats": [{ "chat": "one", "file": "D:/work/demo.exe.i64", "base": "" }, { "chat": "one", "file": "D:/tool.exe.i64", "base": "0x400000" }] })).unwrap());
        let all = goto.progs("one");
        assert_eq!(all.iter().map(|p| (&*p.program, &*p.sum, p.base)).collect::<Vec<_>>(), [("tool.exe", "", 0x400000), ("demo.exe", "3f2a9c01b7de", 0x140000000)]);
    }

    #[test]
    fn a_program_that_was_renewed_at_its_path_is_another_one() {
        let (mut goto, new) = (empty(), Here { sum: "9be1c07a52d3".into(), ..at(0) });
        goto.learn("old", false, Prog::named("d:/work/demo.exe.i64", None));
        goto.open = vec![at(0)];
        assert!(goto.saw() && !goto.open[0].anew);
        goto.learn("before", false, Prog::named("d:/work/demo.exe.i64", None));
        goto.open = vec![new.clone()];
        assert!(goto.saw() && goto.open[0].anew && !goto.saw());
        // Those from before stay with the old one, and which one another means nobody knows.
        goto.learn("after", false, Prog::named("d:/work/demo.exe.i64", None));
        assert_eq!(["old", "before", "after"].map(|chat| goto.progs(chat)[0].sum.clone()), ["3f2a9c01b7de", "3f2a9c01b7de", ""]);
        // What a chat works with now is the one that is open.
        assert!(goto.learn("before", false, new.prog()));
        assert_eq!(goto.progs("before").len(), 2);
    }

    #[test]
    fn a_change_is_shown_in_its_own_program() {
        let mut goto = empty();
        goto.open = vec![at(0), Here { database: "D:\\tool.exe.i64".into(), program: "tool.exe".into(), sum: "9be1c07a52d3".into(), ..at(0) }];
        goto.saw();
        goto.hear(serde_json::from_value(json!({
            "findings": [{ "id": 1, "name": "TakeAmount", "program": "tool.exe", "build": "1.0 9be1c07a52d3", "rva": "1a2b30", "base_known": 1 }, { "id": 2, "name": "Fill", "program": "demo.exe", "build": "1.0.3 3f2a9c01b7de", "rva": "1a4000", "base_known": 1 }],
            "changes": [{ "name": "TakeAmount", "ea": "0x1401A3000", "file": "D:/work/demo.exe.i64", "base": "0x140000000" }],
        })).unwrap());
        let shown = |ea: &str, offset: &str, file: &str| goto.changed("title", ea, offset, file, "one").into_iter().map(|p| (p.program.clone(), p.number(), p.about)).collect::<Vec<_>>();
        let place = |program: &str, at: u64, about: &str| (program.to_string(), at, about.to_string());
        assert_eq!(shown("0x1401A2B30", "0x1A2B30", "d:/work/demo.exe.i64"), [place("demo.exe", 0x1401A2B30, "db:d:/work/demo.exe.i64")]);
        // A name stands for the place that it has in this one only, also if just a finding knows it.
        assert_eq!(shown("TakeAmount", "", "d:/work/demo.exe.i64"), [place("demo.exe", 0x1401A3000, "db:D:/work/demo.exe.i64")]);
        assert_eq!(shown("Fill", "", "d:/work/demo.exe.i64"), [place("demo.exe", 0x1A4000, "build:demo.exe 1.0.3 3f2a9c01b7de")]);
        assert_eq!([shown("Fill", "", "d:/tool.exe.i64"), shown("Fill", "", "d:/other.exe.i64"), shown("Fill", "", "the open database of ida"), shown("x", "", "")], [vec![], vec![], vec![], vec![]]);
        // Nobody knows which file it was.
        assert_eq!(shown("0x1401A2B30", "", "the open database of ida"), [place("", 0x1401A2B30, "chat:one")]);
    }

    #[test]
    fn only_tools_of_an_ida_server_say_what_a_chat_works_with() {
        assert_eq!(["mcp__ida_decompile", "mcp__ida_pro_mcp_rename", "mcp__my_idb_find"].map(of_ida), [true; 3]);
        assert_eq!(["bash", "mcp__shop_query", "mcp__validate_db", "mcp__avidays_db", ""].map(of_ida), [false; 5]);
    }

    #[test]
    fn each_question_says_why() {
        let (number, finding) = (Place { said: "0x1401A2B30".into(), ..Place::from("chat:x".into()) }, Place::finding("A", "demo.exe", "", "0x10", "").unwrap());
        assert_eq!(question(&Why::Program, &number, 1).1, "Luma does not know which program 0x1401A2B30 is from. It remembers your answer for this chat.");
        assert_eq!(question(&Why::Program, &Place { about: "list:3".into(), ..number.clone() }, 1).1, "Luma does not know which program 0x1401A2B30 is from. It remembers your answer for this list.");
        assert_eq!(question(&Why::Build("demo.exe".into()), &finding, 1), ("Which build is this?", "The finding does not say which build of demo.exe is meant. Luma remembers your answer.".into()));
        assert_eq!(question(&Why::Closed("demo.exe 1.0.3".into()), &finding, 1).0, "That build is not open in IDA");
        assert_eq!([question(&Why::Several, &number, 1).1, question(&Why::Several, &finding, 2).1], ["This chat is about more than one program.", "A is known in more than one of these."]);
        // The place says the name itself.
        let far = Place { said: "client.exe+0x10".into(), program: "client.exe".into(), about: "chat:x client.exe".into(), ..number };
        assert_eq!(question(&Why::Build("client.exe".into()), &far, 1).1, "Luma does not know which client.exe is meant. It remembers your answer for this chat.");
        assert_eq!(question(&Why::Several, &far, 1).1, "This chat is about more than one client.exe.");
    }

    #[test]
    fn it_says_what_to_do_if_nothing_is_open() {
        assert_eq!(closed(There::Yes, "demo.exe", true), ("No program is open in IDA. Open demo.exe there, then click again.".into(), false));
        assert_eq!(closed(There::Yes, "", false).0, "No program is open in IDA. Open yours there, then click again. If IDA is open already, start it again once: only then is Luma's plugin in it.");
        assert_eq!(closed(There::Old, "", false), ("Luma cannot reach IDA yet. Press Update next to IDA under Settings, Other programs, then start IDA again.".into(), true));
        assert!(closed(There::No, "", false).0.contains("Press Install") && !closed(There::Nowhere, "", false).1);
    }
}
