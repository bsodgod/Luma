//! The Skills page: what models know how to do besides their own tools, and when they may. A skill is a folder with a
//! SKILL.md, and OMP finds them. Luma only tells each chat which of them count, and leaves the person's OMP as it is.
//! What was added from others stands above them, and `market` has the record of it.

pub mod added;
mod files;
mod form;
mod known;
mod list;
mod slash;
mod told;

pub use {files::{Inside, Paper, fit, slug, to_bin}, form::Mine, list::{From, Skill, When, tokens}};
pub use slash::AROUND;

use crate::board::wait::clock;
use crate::features::{BARE, Event, Feature, Phone, Sheet};
use crate::hub;
use crate::keep::Kept;
use crate::look::*;
use crate::market::local::as_it_is;
use crate::market::{self, Pack, Tab};
use crate::menu::Rows;
use crate::{Page, Luma};
use files::Extra;
use form::{Draft, Form, Kind};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use list::{Lists, Shelf, Wishes};
use serde_json::Value;
use std::path::{Path, PathBuf};

const ID: &str = "skills";
/// More letters of a skill's text than this are not laid out on the page, because scrolling would stutter.
const SHOWN: usize = 20_000;
/// The part of OMP that finds what Luma gives its chats, as the person's settings name it.
const PLUGINS: &str = "claude-plugins";
const ASKING: &str = "Asking OMP for your skills…";

pub const FEATURE: Feature = Feature {
    id: ID,
    page: Some(Sheet {
        // The recipes are a part of it: both are found with / in the message box, and few people have many.
        name: "Skills, plugins",
        title: "Skills and plugins",
        about: "Things a model can learn, ready to add.",
        icon: "book-open",
        project: false,
        key: "",
        draw: Luma::skills_page,
        actions: Some(Luma::skills_actions),
        badge: None,
        menu: Some(Luma::skills_menu),
        opened: Some(|this, window, cx| {
            this.list_skills(window, cx);
            if this.parts.market.tab == Tab::Yours {
                this.market_look_newer(window, cx);
            }
        }),
    }),
    start: Some(Luma::start_skills),
    beat: Some(Luma::skills_beat),
    news: Some(Luma::skills_news),
    deeds: &[("new-skill", "Write a skill", "", |this, window, cx| this.write_skill(Kind::New, Paper::default(), window, cx))],
    under_answer: Some(Luma::used_skills),
    chat_menu: Some(|_, chat, rows| {
        let chat = chat.to_string();
        rows.add("Make a skill of it…", move |this, window, cx| this.skill_of_chat(&chat, window, cx))
    }),
    over_box: Some(Luma::slash_list),
    dialog: Some((Luma::skill_form, |this| this.parts.skills.put_aside())),
    // The button that closes the window only closes the dialog first, so what was put aside counts too.
    loses: Some(|this, cx| this.parts.skills.form.iter().chain(&this.parts.skills.left).any(|f| f.typed(cx)).then(|| "The skill you are writing is not saved. Closing throws it away.".into())),
    phone: Some(Phone { told: Luma::told_skills, act: Luma::skills_from_phone }),
    omp: Some(settings),
    worded: Some(Luma::with_skill),
    ..BARE
};

/// What a chat's OMP is told about skills. Without the person's own lists no chat starts, so an error does no harm here.
fn settings(_: &Path) -> Option<Value> {
    let lists = hub::omp().and_then(|omp| Lists::read(&omp).ok()).unwrap_or_default();
    Some(list::overlay(&Kept::<Wishes>::load(ID).now, &lists))
}

/// The least a skill can be set to. The second one of a name goes with what is said about the first.
fn least(wishes: &Wishes, skill: &Skill) -> When {
    skill.least.max(skill.bare().and_then(|bare| wishes.get(bare)).copied().unwrap_or_default())
}

/// When a skill is used.
fn now(wishes: &Wishes, skill: &Skill) -> When {
    wishes.get(&skill.name).copied().unwrap_or(skill.usual).max(least(wishes, skill))
}

/// The start of a text up to the end of a line, if it is too long to be shown whole.
fn start_of(text: &str) -> Option<&str> {
    let end = text.char_indices().nth(SHOWN)?.0;
    Some(text[..end].rsplit_once('\n').map_or(&text[..end], |(start, _)| start))
}

/// The skill in the reader.
struct Open {
    file: PathBuf,
    /// All of it, as it was read.
    text: String,
    /// The person wants more than the start of it.
    whole: bool,
    paper: Paper,
    inside: Inside,
    wrong: String,
}

pub struct Skills {
    kept: Kept<Wishes>,
    find: Entity<InputState>,
    shelf: Shelf,
    /// The person's own lists in OMP, as they were when it was asked last.
    lists: Lists,
    /// OMP has answered, well or not.
    read: bool,
    /// It has said at least once what there is, so a name that is not on the shelf is free.
    listed: bool,
    /// Why it could not.
    wrong: Option<String>,
    /// The person's OMP settings leave out what was added.
    plugins_off: bool,
    /// Which of the person's own the person or Luma knows.
    seen: Kept<known::Seen>,
    asked: usize,
    picked: Option<PathBuf>,
    open: Option<Open>,
    /// What is read for the page just now, in words for it, and how many times that was done. Only the last time counts.
    reading: Option<String>,
    readings: usize,
    form: Option<Form>,
    /// Dialogs that were closed without a word on what was typed in them.
    left: Vec<Form>,
    draft: Option<Draft>,
    /// Hidden chats that are not needed any more.
    over: Vec<String>,
    slash: slash::Slash,
    /// The person knows that open chats go on as they are.
    said: bool,
    _heard: Vec<Subscription>,
}

impl Luma {
    /// The skills that the person may have written, in the order of the list.
    pub fn skills_to_give(&self) -> Vec<&Skill> {
        self.parts.skills.shelf.all.iter().filter(|s| matches!(s.from, From::Own | From::Shared | From::Learned)).collect()
    }
}

impl Skills {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search yours…"));
        let _heard = vec![cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() })];
        Self { kept: Kept::load(ID), find, shelf: Shelf::default(), lists: Lists::default(), read: false, listed: false, wrong: None, plugins_off: false, seen: known::load(), asked: 0, picked: None, open: None, reading: None, readings: 0, form: None, left: vec![], draft: None, over: vec![], slash: Default::default(), said: false, _heard }
    }

    /// All but what only lies in the open folder.
    fn own(&self) -> impl Iterator<Item = &Skill> {
        self.shelf.all.iter().filter(|s| s.from != From::Here)
    }

    /// The one a name stands for. One that OMP left out can have the same name as one that works.
    fn named(&self, name: &str) -> Option<&Skill> {
        self.own().filter(|s| s.name == name).min_by_key(|s| s.least == When::Off)
    }

    fn put_aside(&mut self) {
        self.stop_draft();
        if let Some(form) = self.form.take() {
            self.left.push(form);
        }
    }

    /// Nobody waits for it any more, or it is done.
    fn stop_draft(&mut self) {
        self.over.extend(self.draft.take().map(|d| d.chat));
    }
}

/// Whether a line of the person's lists means this name. OMP reads them as patterns.
fn meant(line: &[char], name: &[char]) -> bool {
    match (line, name) {
        ([], _) => name.is_empty(),
        (['*', more @ ..], _) => (0..=name.len()).any(|i| meant(more, &name[i..])),
        (['?', more @ ..], [_, rest @ ..]) => meant(more, rest),
        ([one, more @ ..], [other, rest @ ..]) => one == other && meant(more, rest),
        _ => false,
    }
}

/// Since when something is there, for a line of the list.
fn since(at: u64, now: u64) -> String {
    let when = clock(at * 1000, now * 1000);
    format!("New since {}, not from Luma", when.split_once(", ").map_or("today", |(day, _)| day))
}

/// Whether the person's list of what stays out holds the provider of OMP that reads Luma's copies.
fn left_out(list: &[Value]) -> bool {
    list.iter().any(|said| said == PLUGINS)
}

/// A line of the list for somebody who hears it.
fn spoken(parts: &[&str]) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(", ")
}

/// How big a file is.
fn weight(size: u64) -> String {
    match size {
        0..1024 => format!("{size} B"),
        1024..1_048_576 => format!("{} KB", size.div_ceil(1024)),
        _ => format!("{:.1} MB", size as f64 / 1_048_576.),
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// What has to be known before a skill with programs is taken.
fn warned(inside: &Inside) -> Option<Div> {
    let n = inside.programs();
    let words = format!("Brings {}. A model may run {}, and asks you first unless it has Full access.", plural(n, "program"), if n == 1 { "it" } else { "them" });
    (n > 0).then(|| div().flex_none().pl_3().border_l_2().border_color(rgb(WAIT)).text_size(px(12.5)).text_color(rgb(WAIT)).child(words))
}

/// The files that come with a skill, a line for each.
fn file_lines(inside: &Inside) -> Div {
    let one = |file: &Extra| row().gap_2().child(mono().flex_1().min_w_0().truncate().text_color(rgb(if file.runs() { WAIT } else { SOFT })).child(file.name())).child(small().flex_none().child(weight(file.size)));
    let left = [(inside.links > 0).then(|| format!("{} left out", plural(inside.links, "link"))), inside.over.then(|| "There are more files than these".into())];
    col().flex_none().gap(px(3.)).children(inside.files.iter().map(one)).children(left.into_iter().flatten().map(|words| small().child(words)))
}

impl Luma {
    fn start_skills(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What a hidden chat was to write does not go on after a restart.
        self.drop_helpers(ID, window, cx);
        let (view, own) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == own && view.update(cx, |this, cx| this.slash_key(&event.keystroke, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let typing = cx.subscribe_in(&self.input.clone(), window, |this, input, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                // Another program may have added one since.
                if input.read(cx).value().as_ref() == "/" {
                    this.list_skills(window, cx);
                }
                cx.notify();
            }
        });
        self.parts.skills._heard.extend([keys, typing]);
        self.list_skills(window, cx);
    }

    fn skills_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for chat in std::mem::take(&mut self.parts.skills.over) {
            self.drop_chat(&chat, window, cx);
        }
        self.mind_draft(cx);
    }

    fn skills_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Folder => {
                let s = &mut self.parts.skills;
                s.shelf.all.retain(|skill| skill.from != From::Here);
                if !s.shelf.all.iter().any(|skill| Some(&skill.file) == s.picked.as_ref()) {
                    (s.picked, s.open) = (None, None);
                }
                self.list_skills(window, cx);
            }
            Event::Frame { raw, .. } if raw["type"] == "available_commands_update" => {
                let slash = &mut self.parts.skills.slash;
                (slash.taken, slash.files) = slash::known(raw);
            }
            _ => self.draft_news(event, window, cx),
        }
    }

    /// Asks OMP what there is. Until it says so, the page shows what there was.
    fn list_skills(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.parts.skills;
        s.asked += 1;
        let (asked, project) = (s.asked, self.saved.project.clone());
        let work = cx.background_spawn(async move {
            let (found, omp) = (list::read(project.as_deref().map(Path::new)), hub::omp());
            let off = omp.as_deref().and_then(|omp| hub::switched_off(omp).ok()).unwrap_or_default();
            (found, omp.and_then(|omp| Lists::read(&omp).ok()), left_out(&off))
        });
        cx.spawn_in(window, async move |this, cx| {
            let (found, lists, off) = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let s = &mut this.parts.skills;
                if s.asked != asked {
                    return;
                }
                s.read = true;
                s.lists = lists.unwrap_or(std::mem::take(&mut s.lists));
                s.plugins_off = off;
                let mut unsaved = None;
                match found {
                    Ok(shelf) => {
                        (s.shelf, s.wrong, s.listed) = (shelf, None, true);
                        unsaved = s.seen.now.look(&s.shelf.all, market::now()).then(|| s.seen.save().err()).flatten();
                    }
                    Err(why) => s.wrong = Some(why),
                }
                match s.picked.clone() {
                    // The page of something added stays open.
                    Some(file) if s.shelf.all.iter().any(|skill| skill.file == file) => {
                        if this.parts.market.open.is_none() {
                            this.pick_skill(file, window, cx);
                        }
                    }
                    _ => (s.picked, s.open) = (None, None),
                }
                if let Some(why) = unsaved {
                    this.fail(why, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads a skill with all that belongs to it.
    fn pick_skill(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.skills.picked = Some(file.clone());
        self.parts.market.open = None;
        let work = cx.background_spawn(async move {
            let inside = Inside::seen(&file);
            let (text, wrong) = files::text(&file).map_or_else(|wrong| (String::new(), wrong), |text| (text, String::new()));
            Open { paper: Paper::read(&text), whole: false, text, inside, wrong, file }
        });
        cx.spawn_in(window, async move |this, cx| {
            let mut open = work.await;
            let _ = this.update(cx, |this, cx| {
                let s = &mut this.parts.skills;
                if s.picked.as_ref() == Some(&open.file) {
                    open.whole = s.open.as_ref().is_some_and(|old| old.whole && old.file == open.file);
                    s.open = Some(open);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Leaves what is open, whether it is one of the person's own or something that was added.
    pub fn close_skill(&mut self, cx: &mut Context<Self>) {
        (self.parts.skills.picked, self.parts.skills.open, self.parts.market.open) = (None, None, None);
        cx.notify();
    }

    /// Opens the page of something that was added.
    fn show_pack(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_skill(cx);
        self.parts.market.open = Some(id.into());
        if self.page != Page::More(ID) || self.parts.market.tab != Tab::Yours {
            self.market_go(Tab::Yours, window, cx);
        }
    }

    /// The one whose page is open. Another part may have opened it, and it may be gone since.
    fn opened_pack(&self) -> Option<&Pack> {
        self.market_pack(self.parts.market.open.as_deref()?)
    }

    /// What was added out of the folder of this skill, which only lies in the open folder.
    fn taken_from(&self, skill: &Skill) -> Option<&Pack> {
        let dir = skill.file.parent().filter(|_| skill.from == From::Here)?;
        added::from_here(&self.parts.market.kept.now.packs, dir)
    }

    /// Keeps when a skill may be used.
    fn set_skill(&mut self, name: &str, when: When, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let s = &mut self.parts.skills;
        let skill = s.named(name).cloned().ok_or("This skill is gone.")?;
        if when < least(&s.kept.now, &skill) {
            return Err(format!("{name} cannot be used that way."));
        }
        // What holds without a word is not written down.
        self.keep_when(name, (when != skill.usual).then_some(when))?;
        self.switched_on(window, cx);
        let open = self.chats.iter().any(|c| c.known.own() && !c.messages.is_empty());
        if open && !std::mem::replace(&mut self.parts.skills.said, true) {
            self.say("New chats go by this at once. Chats that are open keep the skills they began with until Luma starts again.", window, cx);
        }
        cx.notify();
        Ok(())
    }

    /// Writes down what was chosen for a name, or that nothing was, and gives back what stood there. If it cannot be saved, all
    /// is as it was.
    fn keep_when(&mut self, name: &str, when: Option<When>) -> Result<Option<When>, String> {
        let kept = &mut self.parts.skills.kept;
        let before = kept.now.clone();
        let had = match when {
            Some(when) => kept.now.insert(name.into(), when),
            None => kept.now.remove(name),
        };
        if let Err(why) = kept.save() {
            kept.now = before;
            return Err(why);
        }
        Ok(had)
    }

    fn choose_when(&mut self, name: &str, when: When, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.set_skill(name, when, window, cx) {
            self.fail(why, window, cx);
        }
    }

    fn drop_skill(&mut self, skill: Skill, cx: &mut Context<Self>) {
        let act = move |_: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let (file, gone, name) = (skill.file.clone(), skill.file.clone(), skill.name.clone());
            let work = cx.background_spawn(async move { files::recycle(&list::own(), &file) });
            cx.spawn_in(window, async move |this, cx| {
                let done = work.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    match done {
                        Ok(()) => {
                            this.close_skill(cx);
                            // A new one of this name starts as any other. But what was chosen holds for all of a name.
                            let more = this.parts.skills.own().any(|s| s.file != gone && (s.name == name || s.bare() == Some(&name)));
                            if !more && this.parts.skills.kept.now.contains_key(&name) && let Err(why) = this.keep_when(&name, None) {
                                this.fail(why, window, cx);
                            }
                        }
                        Err(why) => this.fail(why, window, cx),
                    }
                    this.list_skills(window, cx);
                });
            })
            .detach();
        };
        self.confirm("Remove this skill?", "Its folder goes to the Windows recycle bin, so you can get it back from there.", "Remove", act, cx);
    }

    /// Whether something new of this name would be mixed up with what there is, whatever its letters' size.
    pub fn skill_taken(&self, name: &str) -> bool {
        let (s, name) = (&self.parts.skills, name.to_lowercase());
        let letters: Vec<_> = name.chars().collect();
        let known = s.own().flat_map(|skill| std::iter::once(skill.name.as_str()).chain(skill.bare())).chain(s.kept.now.keys().map(String::as_str)).chain(["skill"]);
        let lists = || s.lists.ignored.iter().chain(&s.lists.manual).map(|line| line.to_lowercase().chars().collect::<Vec<_>>());
        known.into_iter().any(|one| one.to_lowercase() == name) || s.slash.reserved(&name) || s.slash.files.contains(&name) || lists().any(|line| meant(&line, &letters))
    }

    /// The person's own skills that chats can use.
    pub fn skills_on(&self) -> Vec<&Skill> {
        let s = &self.parts.skills;
        s.own().filter(|skill| now(&s.kept.now, skill) != When::Off).collect()
    }

    fn skills_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.parts.market.tab {
            Tab::Find => return None,
            Tab::Yours => {}
            Tab::Recipes => return Some(self.recipes_actions(cx)),
        }
        let tight = Room::now().tight();
        let view = cx.entity();
        let add = button("add-skill", if tight { "Add…" } else { "Add from this PC…" }).ghost().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            [("A folder…", true), ("A single text…", false)].into_iter().fold(menu, |menu, (name, folder)| {
                let view = view.clone();
                menu.item(PopupMenuItem::new(name).on_click(move |_, window, cx| view.update(cx, |this, cx| this.fetch_skill(folder, window, cx))))
            })
        });
        let new = button("new-skill", if tight { "+ New" } else { "+ New skill" }).on_click(cx.listener(|this, _, window, cx| this.write_skill(Kind::New, Paper::default(), window, cx)));
        // In a narrow window it stands in the menu of the page.
        let plugin = (!tight).then(|| button("new-plugin", "Make a plugin…").ghost().on_click(cx.listener(|this, _, window, cx| this.plugin_new(window, cx))));
        Some(row().gap(px(6.)).child(add).children(plugin).child(new).into_any_element())
    }

    fn skills_menu(&self, rows: Rows) -> Rows {
        match self.parts.market.tab {
            Tab::Find => return rows,
            Tab::Yours => {}
            Tab::Recipes => return self.recipes_menu(rows),
        }
        rows.add("New skill", |this, window, cx| this.write_skill(Kind::New, Paper::default(), window, cx)).add("Make a plugin…", |this, window, cx| this.plugin_new(window, cx)).add("Add a folder from this PC…", |this, window, cx| this.fetch_skill(true, window, cx)).add("Add a text from this PC…", |this, window, cx| this.fetch_skill(false, window, cx)).add("Open the folder of your skills", |this, window, cx| {
            let own = list::own();
            match std::fs::create_dir_all(&own) {
                Ok(()) => cx.reveal_path(&own),
                Err(e) => this.fail(format!("{} cannot be made: {e}", own.display()), window, cx),
            }
        })
    }

    fn skills_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let part = match self.parts.market.tab {
            Tab::Find => self.market_find(cx),
            Tab::Yours => self.skills_part(cx),
            Tab::Recipes => self.recipes_part(cx),
        };
        let reading = self.parts.skills.reading.clone().map(|words| row().flex_1().min_w_0().gap_2().child(Spinner::new().small()).child(small().min_w_0().truncate().child(words)));
        studio().child(self.market_tabs(cx).gap_3().children(reading)).child(part).into_any_element()
    }

    fn skills_part(&self, cx: &mut Context<Self>) -> AnyElement {
        let (s, packs, ready) = (&self.parts.skills, &self.parts.market.kept.now.packs, self.market_ready());
        let lost = self.parts.market.lost.then(|| button("market-forget", "I have what I need").outline().on_click(cx.listener(|this, _, window, cx| this.market_forget(window, cx))));
        let trouble = Some(self.parts.market.trouble.clone()).filter(|why| !why.is_empty()).map(|why| row().flex_none().flex_wrap().gap_x_3().gap_y_1().pb_2().child(small().min_w_0().max_w_full().text_color(rgb(WAIT)).child(why)).children(lost));
        let asking = (!s.read).then_some(ASKING);
        if s.shelf.all.is_empty() && packs.is_empty() {
            let words = s.wrong.as_deref().or(asking).unwrap_or("Nothing here yet. Pick something under Find, or write your own with New skill.");
            return col().flex_1().min_h_0().gap_2().children(trouble).child(empty(words.to_string())).children(self.unused_line()).into_any_element();
        }
        let opened = self.opened_pack().map(|pack| pack.id.clone());
        let words = s.find.read(cx).value().trim().to_lowercase();
        let group = |name: &'static str, first: bool| small().flex_none().px(px(9.)).pb(px(2.)).when(!first, |d| d.pt(px(12.))).child(name).into_any_element();
        let mut lines = vec![];
        for line in added::lines(packs, ready, &words, &|name| self.skill_before(name)) {
            if lines.is_empty() {
                lines.push(group("Added", true));
            }
            lines.push(self.pack_line(line, opened.as_deref(), cx).into_any_element());
        }
        let mut from = None;
        for skill in s.shelf.all.iter().filter(|skill| words.split_whitespace().all(|w| skill.name.to_lowercase().contains(w) || skill.line.to_lowercase().contains(w))) {
            if from.replace(skill.from) != Some(skill.from) {
                lines.push(group(skill.from.name(), lines.is_empty()));
            }
            lines.push(self.skill_line(skill, opened.is_some(), cx).into_any_element());
        }
        let none = lines.is_empty().then(|| {
            let look = button("skills-to-find", "Look under Find").outline().on_click(cx.listener(|this, _, window, cx| {
                let words = this.parts.skills.find.read(cx).value().to_string();
                this.market_find_these(words, window, cx);
            }));
            col().p_4().gap_2().items_center().child(small().child("You have nothing like it.")).child(look)
        });
        let cost = if s.plugins_off { 0 } else { added::cost(ready) } + s.own().filter(|skill| now(&s.kept.now, skill) == When::Fits).map(|skill| skill.size.0).sum::<u64>();
        let sum = (cost > 0).then(|| small().child(format!("Their names and lines take {} tokens in every chat.", count(cost))));
        let off = (s.plugins_off && packs.iter().any(added::by_itself)).then(|| small().text_color(rgb(WAIT)).child(format!("Your OMP settings leave plugins out (disabledProviders: {PLUGINS}), so of what you added only /name works.")));
        let all = [sum, off, self.unused_line()].into_iter().flatten().filter(|_| words.is_empty());
        let ends = col().flex_none().px(px(9.)).pt(px(14.)).pb_2().gap_2().children(s.wrong.clone().map(|why| small().text_color(rgb(BAD)).child(why))).children(asking.filter(|_| s.wrong.is_none()).map(|words| small().child(words))).children(all);
        let list = aside(&s.find).child(col().id("skill-list").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(lines).children(none).child(ends));
        // A narrow page has room for one of them.
        let (narrow, picked) = (Room::now().stacked(), opened.is_some() || s.open.is_some());
        let list = list.when(narrow, |d| d.h_full().max_h_full().border_b_0());
        let view = (!narrow || picked).then(|| match &opened {
            Some(id) => self.market_pack_view(id, cx),
            None => self.skill_view(cx).into_any_element(),
        });
        col().flex_1().min_h_0().children(trouble).child(split().children((!narrow || !picked).then_some(list)).children(view)).into_any_element()
    }

    fn pack_line(&self, line: added::Line, opened: Option<&str>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let sign = (!line.sign.is_empty()).then(|| small().flex_none().when(line.waits, |d| d.text_color(rgb(WAIT))).child(line.sign));
        keyed(entry(SharedString::from(format!("pack-{}", line.id)), opened == Some(line.id.as_str())))
            .aria_label(spoken(&[&line.title, &line.about, line.sign]))
            .child(row().gap_2().child(div().flex_1().min_w_0().when(line.rests, |d| d.text_color(rgb(DIM))).child(pair(line.title, line.about))).children(sign))
            .on_click(cx.listener(move |this, _, window, cx| this.show_pack(&line.id, window, cx)))
    }

    fn unused_line(&self) -> Option<Div> {
        let n = self.parts.skills.shelf.unused;
        (n > 0).then(|| small().child(format!("{} of your OMP {} used here. {} without asking.", plural(n, "extension"), if n == 1 { "is not" } else { "are not" }, if n == 1 { "It is a program that would run" } else { "They are programs that would run" })))
    }

    fn skill_line(&self, skill: &Skill, under: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (s, file, taken) = (&self.parts.skills, skill.file.clone(), self.taken_from(skill).map(|pack| pack.id.clone()));
        let when = now(&s.kept.now, skill);
        let broken = skill.from != From::Here && skill.least == When::Off;
        let said = match when {
            _ if skill.from == From::Here => if taken.is_some() { "Added" } else { "" },
            _ if broken => "Cannot be used yet",
            When::Fits => "",
            When::Asked => "When asked",
            When::Off => "Off",
        };
        let sign = match said {
            "" => None,
            _ if broken => Some(dot(WAIT).into_any_element()),
            said => Some(small().flex_none().child(said).into_any_element()),
        };
        let new = s.seen.now.new_since(&skill.file);
        let line = match new {
            // Its page says since when. Here is no room for that.
            Some(_) => "New, not from Luma",
            None if skill.line.is_empty() => "Does not say when to use it",
            None => skill.line.as_str(),
        };
        let about = col().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(skill.name.clone())).child(small().truncate().when(new.is_some(), |d| d.text_color(rgb(WAIT))).child(line.to_string()));
        keyed(entry(SharedString::from(format!("skill-{}", skill.file.display())), !under && s.picked.as_ref() == Some(&skill.file)))
            .aria_label(spoken(&[&skill.name, line, said]))
            .child(row().gap_2().child(div().flex_1().min_w_0().when(when == When::Off, |d| d.text_color(rgb(DIM))).child(about)).children(sign))
            .on_click(cx.listener(move |this, _, window, cx| match &taken {
                Some(id) => this.show_pack(id, window, cx),
                None => this.pick_skill(file.clone(), window, cx),
            }))
    }

    fn skill_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (side, s) = (reader(), &self.parts.skills);
        let Some((open, skill)) = s.open.as_ref().and_then(|open| Some((open, s.shelf.all.iter().find(|skill| skill.file == open.file)?))) else {
            let words = match &s.picked {
                None => "Pick one to read it and to say when it may be used. Type / in a message to start with one.",
                Some(file) if s.shelf.all.iter().any(|skill| skill.file == *file) => "",
                // It was just saved.
                Some(_) => ASKING,
            };
            return side.items_center().justify_center().p_6().child(small().text_center().max_w(px(420.)).child(words));
        };
        let here = skill.from == From::Here;
        let (when, least) = (now(&s.kept.now, skill), least(&s.kept.now, skill));
        let about = match skill.from {
            From::Here => format!("In {}, not used", files_at(&skill.file)),
            _ if skill.least == When::Off => skill.from.name().into(),
            // Only what a model may pick by itself is told to every chat.
            from if when == When::Fits => format!("{} · {} tokens in every chat, {} when it is read", from.name(), count(skill.size.0), count(skill.size.1)),
            from => format!("{} · {} tokens when it is read", from.name(), count(skill.size.1)),
        };
        // The list has all of a narrow page again once this one is closed.
        let back = Room::now().stacked().then(|| Button::new("skill-close").ghost().small().icon(IconName::ArrowLeft).tooltip("Back to the list").accessibility_label("Back to the list").on_click(cx.listener(|this, _, _, cx| this.close_skill(cx))));
        let choice = (!here && skill.least != When::Off).then(|| {
            segment().children(When::ALL.into_iter().filter(|w| *w >= least).map(|w| {
                let name = skill.name.clone();
                keyed(part(SharedString::from(format!("skill-{}", w.id())), w.name(), w == when)).on_click(cx.listener(move |this, _, window, cx| this.choose_when(&name, w, window, cx)))
            }))
        });
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .children(back)
            .child(div().flex_1().min_w(px(170.)).child(pair(skill.name.clone(), about)))
            .children(choice);
        side.child(head).child(self.skill_text(open, skill, least, cx)).child(self.skill_foot(skill, cx))
    }

    fn skill_text(&self, open: &Open, skill: &Skill, least: When, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let part = |name: &str| small().flex_none().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(name.to_string());
        let new = self.parts.skills.seen.now.new_since(&skill.file);
        let start = start_of(&open.paper.body).filter(|_| new.is_none());
        let body = TextView::markdown(SharedString::from(format!("skill-body-{}", open.file.display())), start.unwrap_or(&open.paper.body).to_string()).selectable(true).on_link_click(move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
        });
        let note = |words: String, color: u32| div().flex_none().pl_3().border_l_2().border_color(rgb(color)).text_size(px(12.5)).text_color(rgb(if color == WAIT { WAIT } else { SOFT })).child(words);
        let problem = (!skill.problem.is_empty()).then(|| note(skill.problem.clone(), if skill.least == When::Off { WAIT } else { EDGE }));
        let tied = match skill.bare() {
            Some(bare) if least > skill.least => Some(note(format!("What you choose for {bare} holds for this one too."), EDGE)),
            _ if skill.least == When::Asked => Some(note(format!("{}, so it works only when you say so.", if open.paper.quiet() { "It says itself that models may not pick it" } else { "Your OMP settings keep it from models" }), EDGE)),
            _ => None,
        };
        let strange = new.map(|at| {
            let known = button("skill-known", "I know it").outline().on_click(cx.listener(|this, _, window, cx| this.know_open(window, cx)));
            row().flex_none().flex_wrap().gap_2().child(note(format!("{}. Read it through: models do what it says.", since(at, market::now())), WAIT).flex_1().min_w(px(200.))).child(known)
        });
        let line = (new.is_none() && !skill.line.is_empty()).then(|| div().flex_none().text_color(rgb(SOFT)).child(skill.line.clone()));
        col()
            .id(SharedString::from(format!("skill-text-{}", open.file.display())))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_2()
            .children(strange)
            .children(problem)
            .children(tied)
            .children(warned(&open.inside))
            .when(line.is_some(), |d| d.child(part("When to use it").pt_1()).children(line))
            .child(part(if new.is_some() { "All that it says" } else { "What to do" }).pt_2())
            .child(match () {
                _ if !open.wrong.is_empty() => small().text_color(rgb(BAD)).child(open.wrong.clone()).into_any_element(),
                // Whoever has to judge it sees every letter: a comment is not drawn as Markdown, and a model reads it all the same.
                _ if new.is_some() => as_it_is("skill-as-it-is", &open.text, &[], None, open.whole, |this, _, cx| {
                    this.parts.skills.open.iter_mut().for_each(|open| open.whole = true);
                    cx.notify();
                }, cx),
                _ if open.paper.body.trim().is_empty() => small().child("It has no text.").into_any_element(),
                _ => body.into_any_element(),
            })
            .children(start.map(|_| note("This is only the start, because the text is long. Open folder leads to all of it.".into(), WAIT)))
            .when(open.inside.some(), |d| d.child(part("Other files").pt_2()).child(file_lines(&open.inside)))
    }

    fn skill_foot(&self, skill: &Skill, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (file, name) = (skill.file.clone(), skill.name.clone());
        let mine = skill.from == From::Own && files::on(&list::own(), &skill.file);
        let (usable, here) = (now(&self.parts.skills.kept.now, skill) != When::Off && !name.contains(char::is_whitespace), skill.from == From::Here);
        let (shown, edited, old) = (file.clone(), file.clone(), skill.clone());
        row()
            .flex_none()
            .flex_wrap()
            .gap_1()
            .px_3()
            .py(px(8.))
            .border_t_1()
            .border_color(rgb(LINE))
            .when(usable, |d| d.child(button("skill-use", "Use in a new chat").ghost().on_click(cx.listener(move |this, _, window, cx| this.use_skill(&name, window, cx)))))
            .child(button("skill-folder", "Open folder").ghost().on_click(move |_, _, cx| cx.reveal_path(&shown)))
            .child(div().flex_1())
            .when(here, |d| {
                let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
                match self.taken_from(skill).map(|pack| pack.id.clone()) {
                    Some(id) => d.child(button("skill-added", "Added").ghost().on_click(cx.listener(move |this, _, window, cx| this.show_pack(&id, window, cx)))),
                    None => d.child(button("skill-take", "Take over…").primary().on_click(cx.listener(move |this, _, window, cx| this.take_skill(dir.clone(), window, cx)))),
                }
            })
            .when(mine, |d| d.child(button("skill-edit", "Edit").ghost().on_click(cx.listener(move |this, _, window, cx| this.edit_skill(edited.clone(), window, cx)))).child(button("skill-drop", "Remove").ghost().on_click(cx.listener(move |this, _, _, cx| this.drop_skill(old.clone(), cx)))))
    }
}

/// Where in a project a skill lies: `.claude/skills`.
fn files_at(file: &Path) -> String {
    let above: Vec<_> = file.ancestors().skip(2).take(2).filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
    above.into_iter().rev().collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::{SHOWN, files_at, least, left_out, meant, now, plural, since, spoken, start_of, weight};
    use crate::skills::list::{From, Skill, When, Wishes};

    #[test]
    fn a_line_with_signs_means_all_that_fit_it() {
        let meant = |line: &str, name: &str| meant(&line.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>());
        assert!(meant("minutes", "minutes") && meant("min*", "minutes") && meant("*", "a") && meant("*-notes", "team-notes") && meant("note?", "notes"));
        assert!(!meant("minutes", "minutes-2") && !meant("min*", "admin") && !meant("note?", "note") && !meant("", "a"));
    }

    #[test]
    fn a_choice_holds_as_far_as_it_can() {
        let skill = |name: &str, usual, least| Skill { name: name.into(), line: String::new(), file: Default::default(), from: From::Own, usual, least, size: (0, 0), problem: String::new() };
        let wishes: Wishes = [("a", When::Asked), ("b", When::Off), ("shared/c", When::Off), ("quiet", When::Fits), ("listed", When::Fits)].map(|(n, w)| (n.to_string(), w)).into();
        let of = |name, usual, least| now(&wishes, &skill(name, usual, least));
        assert_eq!([of("a", When::Fits, When::Fits), of("b", When::Asked, When::Fits), of("new", When::Fits, When::Fits), of("new", When::Asked, When::Asked)], [When::Asked, When::Off, When::Fits, When::Asked]);
        // One that says itself that it is only for those who ask, one that the person's OMP lists as such, and one that OMP leaves out.
        assert_eq!([of("quiet", When::Asked, When::Asked), of("listed", When::Asked, When::Fits), of("broken", When::Off, When::Off)], [When::Asked, When::Fits, When::Off]);
        // The second one of a name goes with the first, but not the other way round.
        assert_eq!([of("agents/b", When::Fits, When::Fits), of("agents/a", When::Fits, When::Fits), of("c", When::Fits, When::Fits), of("shared/c", When::Fits, When::Fits)], [When::Off, When::Asked, When::Fits, When::Off]);
        assert_eq!(least(&wishes, &skill("agents/a", When::Fits, When::Fits)), When::Asked);
    }

    #[test]
    fn a_long_text_is_cut_at_the_end_of_a_line() {
        assert_eq!(start_of(&"é".repeat(SHOWN)), None);
        assert_eq!(start_of(&format!("one\n{}", "é".repeat(SHOWN))), Some("one"));
        assert_eq!(start_of(&"é".repeat(SHOWN + 1)).map(|t| t.chars().count()), Some(SHOWN));
    }

    #[test]
    fn places_and_sizes_are_plain_words() {
        assert_eq!(files_at(std::path::Path::new("D:\\work\\.claude\\skills\\x\\SKILL.md")), ".claude/skills");
        assert_eq!([weight(12), weight(1500), weight(3 << 20)], ["12 B", "2 KB", "3.0 MB"]);
        assert_eq!([plural(1, "link"), plural(2, "link")], ["1 link", "2 links"]);
    }

    #[test]
    fn a_new_one_says_the_day() {
        let day = 24 * 60 * 60;
        let at = 1_766_650_000;
        assert_eq!(since(at, at + 1), "New since today, not from Luma");
        let before = since(at, at + 3 * day);
        assert!(before.starts_with("New since 2") && before.ends_with(" Dec, not from Luma"), "{before}");
    }

    #[test]
    fn only_what_keeps_plugins_out_counts() {
        let list = |names: &[&str]| names.iter().map(|name| serde_json::json!(name)).collect::<Vec<_>>();
        assert!(left_out(&list(&["codex", "claude-plugins"])));
        // This one reads plugins of another kind.
        assert!(!left_out(&list(&["codex", "agent-plugins"])) && !left_out(&[serde_json::json!(3)]) && !left_out(&[]));
    }

    #[test]
    fn a_line_is_heard_whole() {
        assert_eq!(spoken(&["Minutes", "/minutes", "Newer version"]), "Minutes, /minutes, Newer version");
        assert_eq!(spoken(&["Minutes", "/minutes", ""]), "Minutes, /minutes");
    }
}
