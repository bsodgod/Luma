//! What an answer changed in the folder: the line under it, the list of files with what is new in each, and Undo.

mod bring;

use super::told::mild;
use super::{Chat, End, Message, Words, way};
use crate::Luma;
use crate::dialog::{body, foot};
use crate::look::*;
use crate::omp::{self, Mode};
use crate::phone::Back;
use crate::saved::Known;
use crate::undo::{self, Answer, Change, Copy, Now, Shelf};
use crate::{folders, hub};
use futures::future::{Either, select};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::diff::{Diff, DiffFile, DiffHunkSeparator, DiffParseOptions, DiffState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::Arc;
use std::time::Duration;

/// A message waits this long for the copy of its folder, and then goes out without one.
const PATIENCE: Duration = Duration::from_secs(10);
const HIGH: f32 = 30.;
/// How many files are named in a message.
const NAMED: usize = 12;
/// How many files that stay are named after an undo.
const LEFT: usize = 5;
/// Letters of one file's change that a phone gets.
const SHOWN: usize = 200_000;

/// Without Git there is no Undo, and a chat says so once.
const NO_GIT: &str = "Git is not installed on this PC, so changes to files are not listed here and cannot be undone. You get it from git-scm.com.";

/// What is known of the files an answer changed.
#[derive(Default)]
pub(super) enum State {
    #[default]
    None,
    /// The folder as it was before the answer, and whether a part of it that is on screen by itself used a tool.
    Before(Copy, bool),
    /// The answer ended, and the folder is being compared, by a number of its own.
    Comparing(u64),
    Made(Arc<Answer>),
    /// Why nothing can be said.
    Not(SharedString),
}

/// The open dialog.
#[derive(Default)]
pub struct Changes {
    open: Option<Open>,
    count: u64,
    /// Files are being put back, here or for a phone. Until that is written down nobody else may begin, and Luma waits
    /// with its end.
    pub busy: bool,
}

/// What the dialog is about.
pub struct Open {
    /// The chat's, or the swarm's.
    id: String,
    whose: Whose,
    folder: String,
    answers: Vec<Arc<Answer>>,
    /// All that they changed and that was not put back.
    files: Vec<Change>,
    by: By,
    /// The folder that they can go into, if they are in a separate copy of it.
    into: Option<String>,
    view: View,
}

/// Whose changes the dialog is about.
#[derive(Clone, Copy, PartialEq)]
enum Whose {
    /// One message's.
    At(usize),
    /// Those of all messages that were left out by going back.
    Left,
    Swarm,
}

/// Who changed a file while a swarm worked.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    pub text: SharedString,
    /// These are names of its agents.
    pub named: bool,
    /// It goes back unless the person says otherwise.
    pub back: bool,
}

/// That of each file of a swarm's, by its path.
pub type By = HashMap<String, Who>;

/// How many files nobody can be named for, though they go back.
pub fn unclear(by: &By) -> usize {
    by.values().filter(|who| who.back && !who.named).count()
}

enum View {
    List,
    File { change: Change, text: Text },
    Undo { again: bool, picks: Option<Picks>, busy: bool },
    Bring { picks: Option<bring::Picks>, busy: bool },
}

enum Text {
    Loading,
    /// With how many lines there are.
    Lines(Entity<DiffState>, usize),
    /// Why there are none.
    None(SharedString),
}

struct Picks {
    /// The folder as the person sees it here.
    now: Arc<Copy>,
    files: Vec<(Change, Now, bool)>,
}

pub fn files(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

/// "3 files changed, 1 new"
pub fn summary(all: &[Change]) -> String {
    let count = |like: fn(&Change) -> bool, word: &str| Some(all.iter().filter(|c| like(c)).count()).filter(|n| *n > 0).map(|n| format!(", {n} {word}")).unwrap_or_default();
    format!("{} changed{}{}", files(all.len()), count(|c| c.old.is_empty(), "new"), count(|c| c.new.is_empty(), "deleted"))
}

/// What was not put back, short enough for a message.
fn not_back(left: &[String]) -> Vec<String> {
    let more = left.len().saturating_sub(LEFT);
    left.iter().take(LEFT).map(|one| omp::plain(one)).chain((more > 0).then(|| format!("and {more} more"))).collect()
}

/// The first names of a list, and how many more there are.
pub fn names<'a>(all: impl ExactSizeIterator<Item = &'a String>) -> String {
    let more = all.len().saturating_sub(NAMED);
    let first = all.take(NAMED).map(|p| omp::plain(p)).collect::<Vec<_>>().join(", ");
    if more > 0 { format!("{first} and {more} more") } else { first }
}

/// What a model has to know about files that were put back under it.
fn news(all: &[String]) -> String {
    if all.is_empty() {
        return String::new();
    }
    format!("<files_put_back>\nThe person used Undo, so these files are not as you left them: {}. Read them again before you use or change them.\n</files_put_back>\n\n", names(all.iter()))
}

/// OMP's name for the last message of the person.
fn last_entry(answer: &Value) -> Option<String> {
    let way = way(answer["data"]["entries"].as_array()?, &answer["data"]["leafId"]);
    let entry = way.iter().rfind(|e| e["type"] == "message" && e["message"]["role"] == "user")?;
    entry["id"].as_str().map(Into::into)
}

/// Lines added, or taken away, in all of them.
pub fn sum(all: &[Change], side: fn((u64, u64)) -> u64) -> u64 {
    all.iter().filter_map(|c| c.lines).map(side).sum()
}

/// Why a file is not put back unless the person says so.
fn stays(change: &Change, now: Now, by: &By) -> Option<SharedString> {
    match now {
        Now::Back => Some("is already as it was".into()),
        Now::Uncovered => Some("stays, there is no copy of it as it is now".into()),
        Now::Changed => Some("was changed again since".into()),
        Now::Same if change.moved => Some("was moved here, may be the only copy".into()),
        Now::Same => by.get(&change.path).filter(|who| !who.back).map(|who| who.text.clone()),
    }
}

/// Puts back what the dialog would have ticked. Says how many files that were, and which stay and why.
fn put_back_all(shelf: &Shelf, answers: &mut [Answer], again: bool, changes: Vec<Change>, by: &By) -> Result<(usize, Vec<String>), String> {
    let now = shelf.around(&changes)?;
    let (mut picked, mut left) = (vec![], vec![]);
    for change in changes {
        match stays(&change, shelf.state(&now, &change), by) {
            Some(why) => left.push(format!("{} ({why})", omp::plain(&change.path))),
            None => picked.push(change),
        }
    }
    let (count, more) = if picked.is_empty() { (0, vec![]) } else { shelf.undo(answers, again, &picked, &now)? };
    left.extend(more);
    Ok((count, not_back(&left)))
}

/// What a phone wants to have put back.
pub struct Away {
    pub folder: String,
    pub answers: Vec<Answer>,
    pub again: bool,
    pub changes: Vec<Change>,
    pub by: By,
}

/// Why the change of a file shows no lines.
fn no_lines(change: &Change) -> &'static str {
    if change.lines.is_some() { "The file is empty." } else { "This is not a text, so there are no lines to show." }
}

fn not_shown(why: &str) -> String {
    if why.is_empty() { "Git or the folder is missing, so this cannot be shown.".into() } else { format!("This cannot be shown. {why}") }
}

/// Stands for exactly these changes, so that a phone can only ask for something about those it showed. It is made often,
/// so it has to be quick.
pub fn seal(entry: &str, files: &[Change]) -> String {
    let mut all = DefaultHasher::new();
    entry.hash(&mut all);
    files.iter().for_each(|c| (&c.path, &c.old, &c.new).hash(&mut all));
    format!("{:016x}", all.finish())
}

/// The first letters of a text, and whether there are more.
pub fn cut(mut text: String, most: usize) -> (String, bool) {
    let end = text.char_indices().nth(most).map(|(at, _)| at);
    text.truncate(end.unwrap_or(text.len()));
    (text, end.is_some())
}

/// Lines added and taken away, in their colors.
pub fn lines(plus: u64, minus: u64) -> Div {
    let part = |sign: &str, n: u64, color: u32| (n > 0).then(|| mono().text_color(rgb(color)).child(format!("{sign}{n}")));
    row().flex_none().gap(px(6.)).children(part("+", plus, GOOD)).children(part("-", minus, BAD))
}

pub fn wait(text: &'static str) -> Div {
    row().gap_2().py_4().justify_center().child(Spinner::new().small().color(rgb(LIGHT).into())).child(small().child(text))
}

/// A line for one changed file: its name, who did it if that is known, and its lines.
pub fn file_line(id: (&'static str, usize), change: &Change, by: &By) -> impl StatefulInteractiveElement + IntoElement + use<> {
    let (plus, minus) = change.lines.unwrap_or_default();
    let (word, color) = if change.old.is_empty() { ("new", GOOD) } else if change.new.is_empty() { ("deleted", BAD) } else { ("", DIM) };
    let who = by.get(&change.path).map(|who| small().flex_shrink(1.).min_w_0().max_w(relative(0.4)).truncate().child(who.text.clone()));
    keyed(row().id(id))
        .test_support()
        .aria_label(change.path.clone())
        .w_full()
        .h(px(HIGH))
        .gap_2()
        .px_2()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(HOVER)))
        .child(mono().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(rgb(TEXT)).child(omp::plain(&change.path)))
        .children(who)
        .children((!word.is_empty()).then(|| small().flex_none().text_color(rgb(color)).child(word)))
        .child(lines(plus, minus))
}

/// One changed file, for a phone.
pub fn told_file(c: &Change, back: bool) -> Value {
    let state = if c.old.is_empty() { "new" } else if c.new.is_empty() { "deleted" } else { "" };
    json!({ "path": omp::plain(&c.path), "plus": c.lines.map(|l| l.0), "minus": c.lines.map(|l| l.1), "state": state, "back": back })
}

/// The lines of one file, for a phone.
pub fn told_lines(folder: &str, change: &Change) -> Value {
    let (text, not) = match Shelf::open(&hub::home(), folder).and_then(|shelf| shelf.patch(change)) {
        Ok(text) if text.is_empty() => (text, no_lines(change).to_string()),
        Ok(text) => (text, String::new()),
        Err(why) => (String::new(), mild(&not_shown(&why))),
    };
    let (text, cut) = cut(text, SHOWN);
    json!({ "text": text, "cut": cut, "not": not })
}

impl Open {
    /// What a swarm changed.
    pub fn swarm(id: &str, folder: &str, into: Option<String>, answers: &[Arc<Answer>], files: Vec<Change>, by: By) -> Self {
        Self { id: id.into(), whose: Whose::Swarm, folder: folder.into(), into, answers: answers.to_vec(), files, by, view: View::List }
    }
}

impl State {
    /// What a phone is told of it, in a few numbers.
    pub(super) fn told(&self) -> Option<Value> {
        let none = Answer::default();
        let (answer, key, not) = match self {
            State::Made(answer) => (&**answer, seal(&answer.entry, &answer.files), String::new()),
            State::Not(why) => (&none, String::new(), mild(why)),
            _ => return None,
        };
        let count = |like: fn(&Change) -> bool| answer.files.iter().filter(|c| like(c)).count();
        Some(json!({
            "key": key, "n": answer.files.len(), "plus": sum(&answer.files, |l| l.0), "minus": sum(&answer.files, |l| l.1),
            "new": count(|c| c.old.is_empty()), "deleted": count(|c| c.new.is_empty()), "back": answer.back.len(), "can_undo": answer.left().next().is_some(), "not": not,
        }))
    }
}

impl Message {
    /// The files its answer changed, once that is known.
    pub fn changed(&self) -> Option<&[Change]> {
        match &self.changes {
            State::Before(..) | State::Comparing(_) => None,
            State::Made(answer) => Some(&answer.files),
            State::None | State::Not(_) => Some(&[]),
        }
    }

    /// Gives the copy from before the answer to the message that now goes on with it.
    pub(super) fn hand_on(&mut self) -> State {
        match std::mem::take(&mut self.changes) {
            State::Before(copy, worked) => State::Before(copy, worked || !self.tools.is_empty()),
            other => {
                self.changes = other;
                State::None
            }
        }
    }
}

impl Chat {
    /// Notes the copy made before the answer to a message. The same reason why there is none is given only once.
    pub(super) fn copied(&mut self, at: usize, state: State) {
        let known = |text: &SharedString| self.messages.iter().any(|m| matches!(&m.changes, State::Not(old) if old == text));
        let state = if matches!(&state, State::Not(text) if known(text)) { State::None } else { state };
        // Tried again without a copy, it still has what the first try did.
        if let Some(m) = self.messages.get_mut(at).filter(|m| matches!(state, State::Before(..)) || !matches!(m.changes, State::Made(_))) {
            m.changes = state;
        }
    }

    fn made(&self, whose: Whose) -> Vec<Arc<Answer>> {
        let all = if whose == Whose::Left { self.left.as_ref().map_or(&[][..], |l| &l.messages) } else { &self.messages };
        let wanted = |i: &usize| whose == Whose::Left || whose == Whose::At(*i);
        all.iter().enumerate().filter(|(i, _)| wanted(i)).filter_map(|(_, m)| if let State::Made(a) = &m.changes { Some(a.clone()) } else { None }).collect()
    }

    /// Its messages, and those left out by going back.
    fn all(&mut self) -> impl Iterator<Item = &mut Message> {
        self.messages.iter_mut().chain(self.left.iter_mut().flat_map(|l| &mut l.messages))
    }

    /// Takes over how the files of an answer are now. By now its message may have another place, or be among those left out.
    fn put_back(&mut self, key: &str, answer: Answer) {
        let mine = |m: &&mut Message| matches!(&m.changes, State::Made(old) if seal(&old.entry, &old.files) == key);
        if let Some(m) = self.all().find(mine) {
            m.changes = State::Made(Arc::new(answer));
        }
    }
}

/// What a chat says of a folder that could not be copied. `undo.rs` gives no reason if the folder is gone, which shows by
/// itself, or if there is no Git.
fn without(why: String, there: bool) -> State {
    match why {
        why if !why.is_empty() => State::Not(why.into()),
        _ if there => State::Not(NO_GIT.into()),
        _ => State::None,
    }
}

impl Luma {
    /// Whether what an answer or a swarm changed is still being looked at.
    pub fn comparing(&self) -> bool {
        self.changes.busy || self.parts.changed.comparing() || self.chats.iter().flat_map(|c| &c.messages).any(|m| matches!(m.changes, State::Comparing(_)))
    }

    /// Copies the folder before a message goes out, for as long as that may take.
    pub(super) fn copy_before(&self, known: &Known, cx: &mut Context<Self>) -> impl Future<Output = State> + use<> {
        // A swarm's members all work in the folder at the same time.
        let copy = (known.swarm.is_empty() && known.may() != Mode::Read).then(|| cx.background_spawn(undo::before(&known.project)));
        let folder = known.project.clone();
        let late = cx.background_executor().timer(PATIENCE);
        async move {
            let Some(copy) = copy else { return State::None };
            match select(copy, late).await {
                Either::Left((Ok(copy), _)) => State::Before(copy, false),
                Either::Left((Err(why), _)) => without(why, folders::there(folder)),
                Either::Right((_, copy)) => {
                    // What it has read by its end makes the next one fast, and if the folder is too big that is known then.
                    copy.detach();
                    State::Not("Copying this folder took too long, so changes to files are not listed here and cannot be undone. The next message may do better.".into())
                }
            }
        }
    }

    /// Looks at what the answers that just ended changed.
    pub(super) fn compare(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut count = self.changes.count;
        let Some(chat) = self.chat_mut(id) else { return };
        let (mut ended, mut tried) = (vec![], false);
        for m in chat.messages.iter_mut().filter(|m| m.end != End::Running) {
            match m.hand_on() {
                // Without a tool a model changes nothing.
                State::Before(copy, true) => {
                    count += 1;
                    m.changes = State::Comparing(count);
                    ended.push((count, copy));
                }
                State::Before(..) => tried |= !m.entry.is_empty(),
                _ => {}
            }
        }
        self.changes.count = count;
        if tried {
            self.recall(id, cx);
        }
        for (number, before) in ended {
            // Asked for now, so that the last message is still the one that was answered.
            let entries = self.chat_mut(id).and_then(|c| c.link.as_ref()).map(|l| l.call(json!({ "type": "get_entries" })).1);
            let Some(folder) = self.chat_mut(id).map(|c| c.known.project.clone()) else { return };
            let found = cx.background_spawn(undo::with(&folder, move |shelf| {
                let after = shelf.take()?;
                let files = shelf.compare(&before, &after)?;
                Ok((before, after, files))
            }));
            let id = id.to_string();
            cx.spawn(async move |this, cx| {
                let entry = match entries {
                    Some(entries) => entries.await.ok().as_ref().and_then(last_entry).unwrap_or_default(),
                    None => String::new(),
                };
                let state = match found.await {
                    Ok((before, after, files)) => {
                        let (chat, entry) = (id.clone(), entry.clone());
                        let answer = cx.background_spawn(undo::with(&folder, move |shelf| Ok(shelf.answer(&chat, entry, &before, &after, files)))).await;
                        answer.ok().filter(|a| !a.files.is_empty()).map_or(State::None, |a| State::Made(Arc::new(a)))
                    }
                    Err(why) if why.is_empty() => State::None,
                    Err(why) => State::Not(why.into()),
                };
                let _ = this.update(cx, |this, cx| {
                    // By now the person may have gone back to before it.
                    let Some(m) = this.chat_mut(&id).and_then(|c| c.all().find(|m| matches!(m.changes, State::Comparing(n) if n == number))) else { return };
                    let first = !entry.is_empty() && !matches!(state, State::Made(_));
                    (m.entry, m.changes) = (entry, state);
                    if first {
                        // An earlier try of the same message may have changed something.
                        this.recall(&id, cx);
                    }
                    this.show_state(&id, cx);
                });
            })
            .detach();
        }
    }

    /// Something new is known about the files of answers, so they may need more room.
    fn show_state(&mut self, id: &str, cx: &mut Context<Self>) {
        let count = self.chat().map_or(0, |c| c.messages.len());
        if self.current == id && count > 0 {
            self.scroller.update(cx, |s, cx| s.remeasure_items(0..count, cx));
        }
        cx.notify();
    }

    /// Finds what the answers of a chat that was opened again had changed.
    pub(super) fn recall(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id) else { return };
        let (id, folder) = (id.to_string(), chat.known.project.clone());
        let known = cx.background_spawn({
            let id = id.clone();
            async move { undo::recall(&hub::home(), &folder, &id) }
        });
        cx.spawn(async move |this, cx| {
            let known = known.await;
            let _ = this.update(cx, |this, cx| {
                let Some(chat) = this.chat_mut(&id) else { return };
                for answer in known {
                    if let Some(m) = chat.messages.iter_mut().find(|m| m.entry == answer.entry && matches!(m.changes, State::None | State::Not(_))) {
                        m.changes = State::Made(Arc::new(answer));
                    }
                }
                this.show_state(&id, cx);
            });
        })
        .detach();
    }

    /// What goes in front of a message because files were put back since the last one.
    pub(super) fn put_back_news(&mut self, id: &str, text: &str, cx: &mut Context<Self>) -> String {
        // OMP's own commands have to come first in a message.
        let Some(chat) = self.chat_mut(id).filter(|_| !text.starts_with('/')) else { return String::new() };
        let (folder, mut all, mut told) = (chat.known.project.clone(), std::mem::take(&mut chat.untold), vec![]);
        for m in &mut chat.messages {
            if let State::Made(answer) = &mut m.changes && !answer.news.is_empty() {
                let answer = Arc::make_mut(answer);
                all.extend(std::mem::take(&mut answer.news));
                told.push(answer.clone());
            }
        }
        all.sort();
        all.dedup();
        chat.untold = all.clone();
        if !told.is_empty() {
            cx.background_spawn(undo::with(&folder, move |shelf| Ok(told.iter().for_each(|a| shelf.keep(a))))).detach();
        }
        news(&all)
    }

    /// The line under an answer that changed files.
    pub(super) fn changes_row(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let answer = match &chat.messages.get(at)?.changes {
            State::Made(answer) => answer,
            State::Not(why) => return Some(small().pt_1().child(why.clone()).into_any_element()),
            _ => return None,
        };
        let link = row()
            .id(("changes", at))
            .test_support()
            .gap_2()
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(rgb(SOFT))
            .hover(|d| d.text_color(rgb(TEXT)))
            .child(Icon::empty().path("icons/file-diff.svg").size(px(14.)).text_color(rgb(DIM)))
            .child(summary(&answer.files))
            .child(lines(sum(&answer.files, |l| l.0), sum(&answer.files, |l| l.1)))
            .on_click(cx.listener(move |this, _, _, cx| this.show_changes(at, cx)));
        let undo = |again: bool, label: &'static str| button((if again { "undo-that" } else { "undo" }, at), label).ghost().on_click(cx.listener(move |this, _, window, cx| this.ask_undo(Whose::At(at), again, window, cx)));
        let explain = button(("explain", at), "Explain in plain words").ghost().disabled(!self.free()).on_click(cx.listener(move |this, _, window, cx| this.explain(this.chat().and_then(|c| c.made(Whose::At(at)).pop()), window, cx)));
        let line = || row().flex_wrap().gap_x_2().gap_y_1();
        let first = line().child(link).when(answer.left().next().is_some(), |d| d.child(undo(false, "Undo"))).child(explain);
        let back = (!answer.back.is_empty()).then(|| line().child(small().text_size(px(12.)).child(format!("{} put back", files(answer.back.len())))).child(undo(true, "Undo that")));
        Some(col().mt_2().pt_1().border_t_1().border_color(rgb(LINE)).child(first).children(back).into_any_element())
    }

    fn show_changes(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(open) = self.made(Whose::At(at)) {
            self.list_changes(open, cx);
        }
    }

    pub fn list_changes(&mut self, open: Open, cx: &mut Context<Self>) {
        self.changes.open = Some(open);
        cx.notify();
    }

    /// What messages of the chat on screen changed.
    fn made(&self, whose: Whose) -> Option<Open> {
        let chat = self.chat()?;
        let answers = Some(chat.made(whose)).filter(|a| !a.is_empty())?;
        let files = if let Whose::At(_) = whose { answers[0].files.clone() } else { undo::together(&answers.iter().map(|a| &**a).collect::<Vec<_>>()) };
        Some(Open { id: chat.known.id.clone(), whose, folder: chat.known.project.clone(), answers, files, by: By::new(), into: None, view: View::List })
    }

    /// The way to the files of the messages that were left out by going back.
    pub(super) fn left_files(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let all = self.made(Whose::Left)?.files.len();
        (all > 0).then(|| button("left-files", format!("Put {} back too", files(all))).ghost().on_click(cx.listener(|this, _, window, cx| this.ask_undo(Whose::Left, false, window, cx))))
    }

    /// Why files in a folder cannot be put back now.
    pub fn at_work(&self, folder: &str) -> Option<&'static str> {
        let runs = self.state.snapshot.runs_summary.active_count > 0;
        if self.chats.iter().any(|c| c.running() && undo::overlap(c.known.place(), folder)) {
            Some("A chat is still answering in this folder. Wait for its end or stop it, first.")
        } else if self.board.at_work(folder) {
            Some("A swarm is still at work in this folder. Wait for its end or stop it, first.")
        } else if runs && self.saved.project.as_ref().is_some_and(|p| undo::overlap(p, folder)) {
            Some("An agent is still at work in this folder. Wait for its end or stop it, first.")
        } else if self.parts.ran.runs_in(folder) {
            Some("Your command still runs in this folder. Wait for its end or stop it, first.")
        } else if self.changes.busy {
            Some("Files are being put back right now. Try again in a moment.")
        } else {
            None
        }
    }

    fn ask_undo(&mut self, whose: Whose, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.made(whose) {
            self.pick_undo(open, again, window, cx);
        }
    }

    /// Looks at how the files are now, and lets the person pick which go back.
    pub fn pick_undo(&mut self, mut open: Open, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = self.at_work(&open.folder) {
            return self.fail(why.into(), window, cx);
        }
        let changes = match open.whose {
            Whose::At(_) => open.answers[0].open(again),
            _ if again => undo::put_back(&open.answers.iter().map(|a| &**a).collect::<Vec<_>>()),
            _ => open.files.clone(),
        };
        // Undoing an undo is about the person's own wish, so all of it is ticked.
        let by = if again { By::new() } else { open.by.clone() };
        let folder = open.folder.clone();
        open.view = View::Undo { again, picks: None, busy: false };
        self.changes.open = Some(open);
        let looked = cx.background_spawn(undo::with(&folder, move |shelf| {
            let now = shelf.around(&changes)?;
            let files = changes.into_iter().map(|c| (shelf.state(&now, &c), c)).map(|(state, c)| { let on = stays(&c, state, &by).is_none(); (c, state, on) }).collect();
            Ok(Picks { now: Arc::new(now), files })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let looked = looked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(Open { view: View::Undo { picks: picks @ None, .. }, .. }) = &mut this.changes.open else { return };
                match looked {
                    Ok(found) => *picks = Some(found),
                    Err(why) => {
                        this.changes.open = None;
                        this.fail(if why.is_empty() { "Git or the folder is missing, so nothing can be put back.".into() } else { why }, window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn put_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.changes.open else { return };
        let View::Undo { again, picks: Some(picks), busy: false } = &open.view else { return };
        let folder = open.folder.clone();
        if let Some(why) = self.at_work(&folder) {
            return self.fail(why.into(), window, cx);
        }
        let (id, whose, again, now) = (open.id.clone(), open.whose, *again, picks.now.clone());
        let picked: Vec<Change> = picks.files.iter().filter(|f| f.2).map(|f| f.0.clone()).collect();
        let (keys, mut answers): (Vec<_>, Vec<_>) = open.answers.iter().map(|a| (seal(&a.entry, &a.files), (**a).clone())).unzip();
        if let Some(Open { view: View::Undo { busy, .. }, .. }) = &mut self.changes.open {
            *busy = true;
        }
        self.changes.busy = true;
        let done = cx.background_spawn(undo::with(&folder, move |shelf| {
            let result = shelf.undo(&mut answers, again, &picked, &now)?;
            Ok((answers, result))
        }));
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changes.busy = false;
                this.parts.ran.stale(&folder);
                // The person may have closed it and opened another meanwhile.
                this.changes.open.take_if(|open| matches!(open.view, View::Undo { busy: true, .. }));
                match done {
                    Ok((answers, (count, left))) => {
                        if whose == Whose::Swarm {
                            this.swarm_put_back(&id, answers, cx);
                        } else if let Some(chat) = this.chat_mut(&id) {
                            keys.iter().zip(answers).for_each(|(key, answer)| chat.put_back(key, answer));
                        }
                        this.show_state(&id, cx);
                        if count > 0 {
                            this.say(format!("Put back {}", files(count)), window, cx);
                        }
                        if !left.is_empty() {
                            this.fail(format!("Not put back: {}", not_back(&left).join(", ")), window, cx);
                        }
                    }
                    Err(why) => this.fail(if why.is_empty() { "Git or the folder is missing, so nothing was changed.".into() } else { why }, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Asks the model, in the chat, what it did there.
    fn explain(&mut self, answer: Option<Arc<Answer>>, window: &mut Window, cx: &mut Context<Self>) {
        self.changes.open = None;
        let Some(answer) = answer.filter(|_| self.free()) else { return };
        let id = self.current.clone();
        if let Err(error) = self.ask_why(&id, &answer, window, cx) {
            self.fail(error, window, cx);
        }
    }

    fn ask_why(&mut self, id: &str, answer: &Answer, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let text = format!("Explain in plain words, for someone who does not write code, what changed in these files and why: {}. Do not change anything.", names(answer.files.iter().map(|c| &c.path)));
        self.post(id, Words { text, foreign: true, ..Default::default() }, window, cx)
    }

    /// The changes a phone means and their folder, if they still are the ones it showed.
    fn meant(&self, id: &str, at: usize, key: &str) -> Result<(String, Arc<Answer>), String> {
        let chat = self.shown_chat(id)?;
        match chat.messages.get(at).map(|m| &m.changes) {
            Some(State::Made(answer)) if seal(&answer.entry, &answer.files) == key => Ok((chat.known.project.clone(), answer.clone())),
            _ => Err("These changes are not the latest. Close them and open them again.".into()),
        }
    }

    pub(super) fn files_for_phone(&self, id: &str, at: usize, key: &str) -> Result<Value, String> {
        let (_, answer) = self.meant(id, at, key)?;
        let back: HashSet<&str> = answer.back.iter().map(|c| c.path.as_str()).collect();
        Ok(json!({ "files": answer.files.iter().map(|c| told_file(c, back.contains(c.path.as_str()))).collect::<Vec<_>>() }))
    }

    /// The lines of one file, for a phone.
    pub(super) fn diff_for_phone(&self, id: &str, at: usize, key: &str, path: &str, back: Back, cx: &mut Context<Self>) {
        let (folder, answer) = match self.meant(id, at, key) {
            Ok(meant) => meant,
            Err(why) => return back.no(why),
        };
        let Some(change) = answer.files.iter().find(|c| omp::plain(&c.path) == path).cloned() else { return back.no("This file is not in the list.") };
        cx.background_spawn(async move { back.give(Ok(told_lines(&folder, &change))) }).detach();
    }

    /// Puts files back for a phone, those that the dialog here would have ticked. Says which ones stay, and why.
    pub(super) fn undo_from_phone(&mut self, id: &str, at: usize, key: &str, again: bool, back: Back, cx: &mut Context<Self>) {
        let (folder, answer) = match self.meant(id, at, key) {
            Ok(meant) => meant,
            Err(why) => return back.no(why),
        };
        let (id, key) = (id.to_string(), key.to_string());
        let these = Away { folder, answers: vec![(*answer).clone()], again, changes: answer.open(again), by: By::new() };
        self.put_back_away(these, back, cx, move |this, mut answers, cx| {
            if let Some((chat, answer)) = this.chat_mut(&id).zip(answers.pop()) {
                chat.put_back(&key, answer);
            }
            this.show_state(&id, cx);
        });
    }

    /// Puts files back for a phone, whoever changed them. `then` gets the answers if any file was touched.
    pub fn put_back_away(&mut self, these: Away, back: Back, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Vec<Answer>, &mut Context<Self>) + 'static) {
        let Away { folder, mut answers, again, changes, by } = these;
        if let Some(why) = self.at_work(&folder) {
            return back.no(why);
        }
        if self.changes.open.is_some() {
            return back.no("The PC shows a list of changed files right now. Close it there, then try again.");
        }
        if changes.is_empty() {
            return back.no("There is nothing left to put back.");
        }
        self.changes.busy = true;
        let done = cx.background_spawn(undo::with(&folder, move |shelf| {
            let (count, left) = put_back_all(shelf, &mut answers, again, changes, &by)?;
            Ok((answers, count, left))
        }));
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.changes.busy = false;
                this.parts.ran.stale(&folder);
                back.give(match done {
                    Ok((answers, count, left)) => {
                        if count > 0 {
                            then(this, answers, cx);
                        }
                        Ok(json!({ "back": count, "left": left }))
                    }
                    Err(why) if why.is_empty() => Err("Git or the folder is missing, so nothing was changed.".into()),
                    Err(why) => Err(mild(&why)),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn explain_from_phone(&mut self, id: &str, at: usize, key: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let (_, answer) = self.meant(id, at, key)?;
        self.ask_why(id, &answer, window, cx)
    }

    /// Whether the chat on screen can take a message.
    fn free(&self) -> bool {
        self.model().is_some() && self.chat().is_some_and(|c| !c.running() && !c.loading && !c.shortening && !self.in_swarm(c))
    }

    /// The lines of one file in the open list.
    pub fn show_file(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(open) = &mut self.changes.open else { return };
        let Some(change) = open.files.get(i).cloned() else { return };
        let folder = open.folder.clone();
        open.view = View::File { change: change.clone(), text: Text::Loading };
        let shown = change.clone();
        let text = cx.background_spawn(async move {
            let text = Shelf::open(&hub::home(), &folder)?.patch(&change)?;
            DiffFile::parse_with(&text, DiffParseOptions::new().truncated_hunks(true)).map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let found = text.await;
            let _ = this.update(cx, |this, cx| {
                let Some(Open { view: View::File { change, text }, .. }) = &mut this.changes.open else { return };
                if *change != shown {
                    return;
                }
                *text = match found {
                    Ok(files) if !files.is_empty() => {
                        let count = files.iter().map(|f| f.source_lines().count()).sum();
                        Text::Lines(cx.new(|cx| DiffState::new(files, cx)), count)
                    }
                    Ok(_) => Text::None(no_lines(&shown).into()),
                    Err(why) => Text::None(not_shown(&why).into()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn changes_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.changes.open.as_ref()?;
        Some(match &open.view {
            View::List => self.changes_list(open, cx),
            View::File { change, text } => self.changed_file(change, open.by.get(&change.path), text, cx),
            View::Bring { picks, busy } => self.bring_form(picks.as_ref(), *busy, cx),
            View::Undo { again, picks, busy } => self.undo_form(open.whose, *again, picks.as_ref(), *busy, cx),
        })
    }

    fn changes_list(&self, open: &Open, cx: &mut Context<Self>) -> AnyElement {
        let count = open.files.len();
        let list = uniform_list("changed-files", count, cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
            let Some(open) = &this.changes.open else { return vec![] };
            let line = |i: usize| Some(file_line(("changed", i), open.files.get(i)?, &open.by).on_click(cx.listener(move |this, _, _, cx| this.show_file(i, cx))));
            range.filter_map(line).collect::<Vec<_>>()
        }))
        .h(px(HIGH * count.min(12) as f32))
        .min_h_0();
        let swarm = open.whose == Whose::Swarm;
        let (left, off) = if swarm { (count > 0, self.at_work(&open.folder).is_some()) } else { (open.answers.iter().any(|a| a.left().next().is_some()), false) };
        let (left, bring) = (left && open.into.is_none(), left && open.into.is_some());
        let off = off || open.into.as_ref().is_some_and(|into| self.at_work(into).is_some());
        let bring = bring.then(|| button("bring-listed", "Apply").outline().disabled(off).on_click(cx.listener(|this, _, window, cx| {
            if let Some(open) = this.changes.open.take() {
                this.pick_bring(open, window, cx);
            }
        })));
        let undo = left.then(|| button("undo-listed", "Undo").outline().disabled(off).on_click(cx.listener(|this, _, window, cx| {
            if let Some(open) = this.changes.open.take() {
                this.pick_undo(open, false, window, cx);
            }
        })));
        let explain = button("explain", "Explain in plain words").outline().disabled(!swarm && !self.free()).on_click(cx.listener(|this, _, window, cx| match this.changes.open.as_ref().map(|o| (o.whose, o.id.clone())) {
            Some((Whose::At(_), _)) => this.explain(this.changes.open.as_ref().and_then(|o| o.answers.last().cloned()), window, cx),
            Some((Whose::Swarm, id)) => this.explain_swarm(&id, window, cx),
            _ => {}
        }));
        let foot = foot().flex_wrap().justify_end().child(explain).children(undo).children(bring).child(self.cancel("Close", cx));
        let about = format!("Everything that changed in the {} while {}, also by commands or by you. Click a file to see its lines.", if open.into.is_some() { "copy" } else { "folder" }, if swarm { "the swarm worked" } else { "this answer ran" });
        self.modal(640., summary(&open.files), about, body("changes-list").child(list), foot, cx)
    }

    fn changed_file(&self, change: &Change, who: Option<&Who>, text: &Text, cx: &mut Context<Self>) -> AnyElement {
        let what = match text {
            Text::Loading => wait("Reading the change").into_any_element(),
            Text::None(why) => small().py_4().text_center().child(why.clone()).into_any_element(),
            Text::Lines(state, count) => {
                // A dialog has the height of what is in it, and this has none of its own.
                let high = (Room::now().high - 230.).clamp(140., 560.).min(34. + 17. * *count as f32);
                let diff = Diff::new(state).header_visible(false).hunk_separator(DiffHunkSeparator::Simple).soft_wrap(true).size_full();
                div().h(px(high)).flex_none().rounded(px(6.)).overflow_hidden().border_1().border_color(rgb(LINE)).bg(rgb(INSET)).child(diff).into_any_element()
            }
        };
        let about = match (change.old.is_empty(), change.new.is_empty()) {
            (true, _) => "This file is new.",
            (_, true) => "This file was deleted. Red is what was in it.",
            _ => "Red was taken away, green was added.",
        };
        let about = match who {
            Some(who) if who.named => format!("By {}. {about}", who.text),
            Some(who) if who.back => format!("By a command, or by you. {about}"),
            Some(who) => format!("{}{}. {about}", who.text[..1].to_uppercase(), &who.text[1..]),
            None => about.into(),
        };
        let back = button("changes-back", "All files").outline().on_click(cx.listener(|this, _, _, cx| {
            if let Some(open) = &mut this.changes.open {
                open.view = View::List;
            }
            cx.notify();
        }));
        self.modal(900., omp::plain(&change.path), about, body("change-text").child(what), foot().justify_end().child(back).child(self.cancel("Close", cx)), cx)
    }

    fn undo_form(&self, whose: Whose, again: bool, picks: Option<&Picks>, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let count = picks.map_or(0, |p| p.files.iter().filter(|f| f.2).count());
        let list = match picks {
            None => wait("Looking at the files").into_any_element(),
            Some(_) if busy => wait("Putting the files back").into_any_element(),
            Some(picks) => uniform_list("undo-files", picks.files.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let Some(Open { view: View::Undo { picks: Some(picks), again, .. }, by, .. }) = &this.changes.open else { return vec![] };
                let none = By::new();
                let by = if *again { &none } else { by };
                range.filter_map(|i| Some((i, picks.files.get(i)?))).map(|(i, (c, now, on))| {
                    let what = if c.old.is_empty() { "will be deleted" } else if c.new.is_empty() { "comes back" } else { "goes back to how it was" };
                    let what = stays(c, *now, by).unwrap_or_else(|| by.get(&c.path).map_or(what.into(), |who| format!("{}, {what}", who.text).into()));
                    let tick = cx.listener(move |this: &mut Self, on: &bool, _, cx| {
                        if let Some(Open { view: View::Undo { picks: Some(picks), .. }, .. }) = &mut this.changes.open && let Some(file) = picks.files.get_mut(i) {
                            file.2 = *on;
                        }
                        cx.notify();
                    });
                    let check = Checkbox::new(("undo-file", i)).checked(*on).disabled(!matches!(now, Now::Same | Now::Changed)).accessibility_label(c.path.clone()).on_click(tick);
                    row().w_full().h(px(HIGH)).gap_2().px_2().child(check).child(mono().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(rgb(TEXT)).child(omp::plain(&c.path))).child(small().flex_none().max_w(relative(0.5)).truncate().child(what))
                }).collect::<Vec<_>>()
            }))
            .h(px(HIGH * picks.files.len().min(10) as f32))
            .min_h_0()
            .into_any_element(),
        };
        let rest = "Only the ticked files are touched. Files that Git ignores, folders with their own Git, files over 20 MB, and what commands did elsewhere stay as they are.";
        let content = body("undo-body").child(list).child(small().child(rest));
        let yes = button("put-back", if count == 0 { "Put back".into() } else { format!("Put back {}", files(count)) }).primary().disabled(count == 0 || busy).on_click(cx.listener(|this, _, window, cx| this.put_back(window, cx)));
        let (title, about) = match (whose, again) {
            (Whose::Left, _) => ("Put the files back too?", "The files get what they had before the messages you left out. If you return to those, you can undo this."),
            (_, true) => ("Undo that?", "The files get what they had before you put them back."),
            (Whose::Swarm, _) => ("Undo what the swarm changed?", "The files get what they had before the swarm. You can undo this too."),
            _ => ("Undo the file changes?", "The files get what they had before this answer. You can undo this too."),
        };
        let about = if !again && self.changes.open.as_ref().is_some_and(|open| unclear(&open.by) > 0) { format!("{about} Those marked unclear were changed by a command, or by you.") } else { about.into() };
        self.modal(640., title, about, content, foot().justify_end().child(self.cancel(if busy { "Close" } else { "Cancel" }, cx)).child(yes), cx)
    }
}

impl Changes {
    pub fn close_form(&mut self) {
        self.open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{By, NO_GIT, State, Who, Whose, cut, last_entry, names, news, not_back, seal, stays, summary, without};
    use crate::chat::{Chat, Message};
    use crate::history::said;
    use crate::undo::{Answer, Change, Now};
    use serde_json::json;

    #[test]
    fn a_chat_says_that_there_is_no_git() {
        let said = |why: &str, there: bool| if let State::Not(why) = without(why.into(), there) { why.to_string() } else { String::new() };
        assert_eq!([said("", true), said("", false), said("The disk is full.", true)], [NO_GIT, "", "The disk is full."]);
    }

    #[test]
    fn a_line_says_how_many() {
        let change = |old: &str, new: &str| Change { old: old.into(), new: new.into(), ..Default::default() };
        assert_eq!(summary(&[change("a", "b"), change("", "b"), change("a", "")]), "3 files changed, 1 new, 1 deleted");
        assert_eq!(summary(&[change("a", "b")]), "1 file changed");
    }

    #[test]
    fn a_phone_gets_the_numbers_and_a_key_for_exactly_these_files() {
        let change = |path: &str, old: &str, new: &str, lines| Change { path: path.into(), old: old.into(), new: new.into(), lines, ..Default::default() };
        let mut answer = Answer::default();
        answer.files = vec![change("a", "1", "2", Some((3, 1))), change("b", "", "3", None), change("c", "4", "", Some((0, 5)))];
        let key = seal("", &answer.files);
        let told = State::Made(answer.clone().into()).told().unwrap();
        assert_eq!(told, json!({ "key": key, "n": 3, "plus": 3, "minus": 6, "new": 1, "deleted": 1, "back": 0, "can_undo": true, "not": "" }));
        // Putting files back does not make them others.
        answer.back = answer.files.clone();
        let told = State::Made(answer.clone().into()).told().unwrap();
        assert!(told["key"] == key.as_str() && told["back"] == 3 && told["can_undo"] == false);
        answer.files[0].new = "9".into();
        assert!(seal("", &answer.files) != key && key.len() == 16);
        assert!(State::None.told().is_none() && State::Not("Too large.".into()).told().is_some_and(|t| t["not"] == "Too large." && t["n"] == 0));
    }

    #[test]
    fn put_back_files_are_noted_at_their_own_answer() {
        let answer = |entry: &str| {
            let mut answer = Answer::default();
            (answer.entry, answer.files) = (entry.into(), vec![Change { path: "a".into(), new: "2".into(), ..Default::default() }]);
            answer
        };
        let said = |entry: &str| Message { changes: State::Made(answer(entry).into()), ..Default::default() };
        let mut chat = Chat { messages: vec![said("one")], ..Default::default() };
        let mut now = answer("one");
        let key = seal(&now.entry, &now.files);
        now.back = now.files.clone();
        // While the dialog was open, earlier messages came in front, and they changed files too.
        chat.messages.insert(0, said("before"));
        chat.put_back(&key, now);
        let back = |i: usize| chat.made(Whose::At(i))[0].back.len();
        assert_eq!((back(0), back(1)), (0, 1));
    }

    #[test]
    fn only_what_nobody_touched_goes_back_by_itself() {
        let (plain, moved) = (Change::default(), Change { moved: true, ..Default::default() });
        let none = By::new();
        assert!(stays(&plain, Now::Same, &none).is_none() && stays(&moved, Now::Same, &none).is_some());
        assert!([Now::Changed, Now::Back, Now::Uncovered].iter().all(|now| stays(&plain, *now, &none).is_some()));
        // Of a swarm's folder, what the swarm did.
        let by = |back: bool| By::from([(String::new(), Who { text: "unclear".into(), named: false, back })]);
        assert!(stays(&plain, Now::Same, &by(true)).is_none() && stays(&plain, Now::Same, &by(false)).is_some_and(|why| why == "unclear"));
    }

    #[test]
    fn a_long_text_is_cut_between_letters() {
        assert_eq!(cut("äöü".into(), 2), ("äö".to_string(), true));
        assert_eq!(cut("äöü".into(), 3), ("äöü".to_string(), false));
        assert_eq!(cut(String::new(), 3), (String::new(), false));
    }

    #[test]
    fn a_long_list_of_names_is_cut() {
        let all: Vec<String> = (0..14).map(|i| i.to_string()).collect();
        assert!(names(all.iter()).ends_with("10, 11 and 2 more"));
        assert_eq!(names(all[..2].iter()), "0, 1");
        // Thousands of files may stay, and that has to fit into a message.
        assert_eq!(not_back(&all), ["0", "1", "2", "3", "4", "and 9 more"]);
        assert_eq!(not_back(&all[..2]), ["0", "1"]);
    }

    #[test]
    fn the_model_hears_of_files_put_back_and_the_person_does_not_see_it() {
        assert_eq!(news(&[]), "");
        let text = news(&["a.txt".into()]) + "go on";
        assert!(text.contains("a.txt"));
        assert_eq!(said(&text), "go on");
        assert_eq!(said(&format!("<past_records>\na\n</past_records>\n\n{text}")), "go on");
    }

    #[test]
    fn the_last_message_of_the_person_is_the_one_answered() {
        let entry = |id: &str, parent: &str, role: &str| json!({ "type": "message", "id": id, "parentId": parent, "message": { "role": role } });
        let entries = [entry("a", "", "user"), entry("b", "a", "user"), entry("c", "b", "assistant"), json!({ "type": "label", "id": "d", "parentId": "c" }), entry("e", "a", "user")];
        assert_eq!(last_entry(&json!({ "data": { "entries": entries, "leafId": "d" } })), Some("b".into()));
        assert_eq!(last_entry(&json!({ "success": false })), None);
    }
}
