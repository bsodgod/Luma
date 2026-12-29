//! Old chats from Claude Code, Codex and DeepSeek Harness: finding them, taking them in, and going on with one.
//! `outside.mjs` reads their files and `brought.mjs` keeps what was said, as a part of the history.

mod view;

use crate::chat::mild;
use crate::features::{BARE, Feature, Phone};
use crate::history::{Said, remains, undeleted};
use crate::look::maker;
use crate::phone::Back;
use crate::saved::Known;
use crate::{Luma, refusals};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};

pub const FEATURE: Feature = Feature {
    id: "bringin",
    start: Some(Luma::count_old),
    deeds: &[("bringin", "Old chats from other programs", "", Luma::list_old)],
    over_box: Some(Luma::goes_on),
    dialog: Some((Luma::old_dialog, |this| this.parts.bringin.open = None)),
    phone: Some(Phone { told: |_, _| json!({ "gone": true }), act: Luma::old_for_phone }),
    ..BARE
};

/// So many messages of an old chat are read at once.
const PAGE: usize = 20;
/// And so many for a phone.
const AT_ONCE: usize = 10;
const LOST: &str = "The saved messages cannot be read now. Close Luma on the PC and open it again.";

/// What is here, and what may be done with it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Here {
    chats: usize,
    folders: usize,
    turns: u64,
    models: bool,
    refusals: bool,
}

/// A chat that another program has.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Outside {
    source: String,
    file: String,
    title: String,
    folder: String,
    gone: bool,
    first: f64,
    last: f64,
    size: u64,
    /// "all" if it is here as it is, "part" if there is more of it.
    here: String,
}

/// A chat that was brought in.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Old {
    chat: String,
    source: String,
    title: String,
    folder: String,
    gone: bool,
    first: f64,
    last: f64,
    turns: usize,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Turn {
    id: u64,
    model: String,
    prompt: String,
    reply: String,
    tools: String,
    status: String,
}

/// A part of one that is being read.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Reading {
    #[serde(flatten)]
    chat: Old,
    from: usize,
    messages: Vec<Turn>,
}

enum Open {
    /// What is outside, to be ticked. While it is brought in, how far that is.
    Look,
    List,
    Read(Box<Reading>),
}

/// A line of what is outside: a folder with the chats in it that are shown, or one of these.
#[derive(Debug, PartialEq)]
enum Line {
    Folder(Vec<usize>),
    Chat(usize),
}

/// What is being brought in.
#[derive(Default)]
struct Work {
    queue: VecDeque<Outside>,
    all: usize,
    failed: usize,
    stopping: bool,
    /// Why it does not go on by itself.
    halted: Option<&'static str>,
}

/// What this feature remembers.
pub struct Bringin {
    here: Here,
    open: Option<Open>,
    find: Entity<InputState>,
    looking: bool,
    /// All that is outside, or why that is not known. Nothing until it was looked for.
    outside: Option<Result<Vec<Outside>, String>>,
    lines: Vec<Line>,
    /// How many lines there are if every folder is open.
    most: usize,
    source: &'static str,
    unfolded: HashSet<String>,
    picked: HashSet<usize>,
    work: Option<Work>,
    seek: Entity<InputState>,
    /// The answer to an older question does not count.
    asked: u64,
    list: Option<Vec<Old>>,
    /// Where the one is that is being read.
    scroll: ScrollHandle,
    _typing: [Subscription; 2],
}

impl Bringin {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search titles and folders…"));
        let seek = cx.new(|cx| InputState::new(window, cx).placeholder("Search titles and what was said…"));
        let _typing = [
            cx.subscribe_in(&find, window, |this, _, event: &InputEvent, _, cx| if matches!(event, InputEvent::Change) { this.sift(cx) }),
            cx.subscribe_in(&seek, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Change) { this.find_old(window, cx) }),
        ];
        Self { here: Here::default(), open: None, find, looking: false, outside: None, lines: vec![], most: 0, source: "", unfolded: HashSet::new(), picked: HashSet::new(), work: None, seek, asked: 0, list: None, scroll: ScrollHandle::new(), _typing }
    }

    fn all(&self) -> &[Outside] {
        self.outside.as_ref().and_then(|o| o.as_ref().ok()).map_or(&[], Vec::as_slice)
    }

    /// Ticks these, or none of them. What is here as it is does not need to come again.
    fn tick(&mut self, which: &[usize], on: bool) {
        let which: Vec<_> = which.iter().copied().filter(|i| self.all().get(*i).is_some_and(|c| c.here != "all")).collect();
        for i in which {
            if on { self.picked.insert(i) } else { self.picked.remove(&i) };
        }
    }
}

/// The lines that fit the words and the program, folder by folder, the one used last first.
fn sort(all: &[Outside], source: &str, query: &str, unfolded: &HashSet<String>) -> Vec<Line> {
    let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut folders: Vec<(String, Vec<usize>)> = vec![];
    let mut places = HashMap::new();
    for (i, chat) in all.iter().enumerate() {
        let text = format!("{} {}", chat.title, chat.folder).to_lowercase();
        if (!source.is_empty() && chat.source != source) || !words.iter().all(|w| text.contains(w)) {
            continue;
        }
        let key = chat.folder.to_lowercase();
        let at = *places.entry(key.clone()).or_insert_with(|| {
            folders.push((key, vec![]));
            folders.len() - 1
        });
        folders[at].1.push(i);
    }
    folders.into_iter().flat_map(|(key, chats)| {
        let inside = if words.is_empty() && !unfolded.contains(&key) { vec![] } else { chats.iter().map(|i| Line::Chat(*i)).collect() };
        std::iter::once(Line::Folder(chats)).chain(inside)
    }).collect()
}

/// The day here, such as "5 Jan 2026".
fn day(ms: f64) -> String {
    let date = refusals::date(crate::jobs::wall(ms.max(0.) as u64).max(0) as u64 * 1000);
    let mut parts = date[..10].split('-');
    let (year, month, day) = (parts.next().unwrap_or_default(), parts.next().and_then(|m| m.parse::<usize>().ok()).unwrap_or(1), parts.next().unwrap_or_default());
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].get(month.wrapping_sub(1)).unwrap_or(&"");
    format!("{} {month} {year}", day.trim_start_matches('0'))
}

/// From when to when, without saying the same year twice.
fn span(first: f64, last: f64) -> String {
    let (from, to) = (day(first), day(last));
    match (from.rsplit_once(' '), to.rsplit_once(' ')) {
        _ if from == to => to,
        (Some((start, one)), Some((_, two))) if one == two => format!("{start} – {to}"),
        _ => format!("{from} – {to}"),
    }
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{} MB", bytes / 1_000_000),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

fn many(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn program(source: &str) -> &'static str {
    match source {
        "codex" => "Codex",
        "deepseek-harness" => "DeepSeek Harness",
        _ => "Claude Code",
    }
}

/// A title as chats have them.
fn short(title: &str) -> String {
    match title.char_indices().nth(60) {
        Some((end, _)) => format!("{}…", title[..end].trim_end()),
        None => title.into(),
    }
}

/// Whether two paths lead to the same folder. Windows does not care how they are written.
fn same(a: &str, b: &str) -> bool {
    let plain = |path: &str| path.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    plain(a) == plain(b)
}

impl Luma {
    /// Asks the history something about old chats.
    fn ask_old(&self, ask: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static) {
        let answer = self.history.ask(ask);
        cx.spawn_in(window, async move |this, cx| {
            let answer = match answer {
                Some(answer) => answer.await.ok(),
                None => None,
            };
            let said = answer.map_or(Err(LOST.into()), |mut a| if a["ok"] == true { Ok(a["data"].take()) } else { Err(a["error"].as_str().unwrap_or(LOST).to_string()) });
            let _ = this.update_in(cx, |this, window, cx| {
                then(this, said, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn count_old(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_old(json!({ "op": "brought" }), window, cx, |this, said, _, _| this.keep_here(said));
    }

    fn keep_here(&mut self, said: Result<Value, String>) {
        if let Some(here) = said.ok().and_then(|v| serde_json::from_value(v).ok()) {
            self.parts.bringin.here = here;
        }
    }

    /// Looks which chats the other programs have. Until then nothing of them is read.
    fn look_outside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.parts.bringin;
        b.open = Some(Open::Look);
        cx.notify();
        if b.work.is_some() || b.looking {
            return;
        }
        (b.looking, b.outside) = (true, None);
        b.find.update(cx, |find, cx| find.set_value("", window, cx));
        self.ask_old(json!({ "op": "brought_look" }), window, cx, |this, said, window, cx| {
            let b = &mut this.parts.bringin;
            b.looking = false;
            b.outside = Some(said.map(|v| serde_json::from_value(v).unwrap_or_default()));
            b.picked.clear();
            b.unfolded.clear();
            b.most = b.all().len() + sort(b.all(), "", "", &b.unfolded).len();
            // The dialog may be closed by now, and the person is writing elsewhere.
            if b.most > 0 && matches!(b.open, Some(Open::Look)) {
                b.find.update(cx, |find, cx| find.focus(window, cx));
            }
            this.sift(cx);
        });
    }

    /// Makes the lines anew.
    fn sift(&mut self, cx: &mut Context<Self>) {
        let b = &mut self.parts.bringin;
        b.lines = sort(b.all(), b.source, &b.find.read(cx).value(), &b.unfolded);
        cx.notify();
    }

    fn bring_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.parts.bringin;
        if b.work.is_some() {
            return;
        }
        let queue: VecDeque<_> = b.all().iter().enumerate().filter(|(i, _)| b.picked.contains(i)).map(|(_, c)| c.clone()).collect();
        b.work = Some(Work { all: queue.len(), queue, ..Default::default() });
        self.bring_next(window, cx);
    }

    /// Brings in the next one of those that were picked, one after the other.
    fn bring_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(work) = &mut self.parts.bringin.work else { return };
        if std::mem::take(&mut work.stopping) {
            work.halted = Some("What is here stays. The rest can follow now or later.");
            return;
        }
        let Some(next) = work.queue.front() else { return self.brought_in(window, cx) };
        let ask = json!({ "op": "brought_add", "source": next.source, "file": next.file });
        self.ask_old(ask, window, cx, |this, said, window, cx| {
            this.count_old(window, cx);
            let Some(work) = &mut this.parts.bringin.work else { return };
            match said {
                Ok(said) if said["stopped"] == "full" => work.halted = Some("Less than 3 GB of the disk are free. Make room, then go on."),
                Ok(said) if said["stopped"] == "asked" => work.stopping = true,
                Err(why) if why == LOST => work.halted = Some(LOST),
                said => {
                    work.failed += usize::from(said.is_err());
                    work.queue.pop_front();
                }
            }
            if work.halted.is_none() {
                this.bring_next(window, cx);
            }
        });
    }

    fn brought_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.parts.bringin;
        let Some(work) = b.work.take() else { return };
        if matches!(b.open, Some(Open::Look)) {
            self.list_old(window, cx);
        } else if work.all > work.failed {
            self.say(format!("{} brought in. Ctrl+K finds what was said there.", many(work.all - work.failed, "chat")), window, cx);
        }
        if work.failed > 0 {
            self.fail(format!("{} could not be read. Look for chats again to see if it is still there.", many(work.failed, "chat")), window, cx);
        }
        if self.parts.bringin.here.refusals {
            self.list_refusals(cx);
        }
    }

    fn stop_bringing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(work) = &mut self.parts.bringin.work {
            work.stopping = true;
            self.ask_old(json!({ "op": "brought_stop" }), window, cx, |_, _, _, _| {});
        }
        cx.notify();
    }

    fn go_on_bringing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Pressed twice, it still goes on only once.
        if self.parts.bringin.work.as_mut().is_some_and(|work| work.halted.take().is_some()) {
            self.bring_next(window, cx);
        }
    }

    /// Shows all old chats that are here.
    fn list_old(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.bringin.seek.update(cx, |seek, cx| seek.set_value("", window, cx));
        self.back_to_old(window, cx);
    }

    /// Shows the list as it was left, with what was searched for.
    fn back_to_old(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.bringin.open = Some(Open::List);
        if self.parts.bringin.here.chats > 0 {
            self.parts.bringin.seek.update(cx, |seek, cx| seek.focus(window, cx));
        }
        self.find_old(window, cx);
    }

    fn find_old(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.parts.bringin;
        b.asked += 1;
        let (asked, query) = (b.asked, b.seek.read(cx).value().to_string());
        self.ask_old(json!({ "op": "brought_list", "query": query }), window, cx, move |this, said, _, _| {
            let b = &mut this.parts.bringin;
            if b.asked == asked {
                b.list = Some(said.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default());
            }
        });
        cx.notify();
    }

    /// Reads a part of an old chat, from the message at a place or the last ones. With `end` it shows the end of that part.
    fn read_old(&mut self, chat: &str, from: Option<usize>, end: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.show_old(json!({ "op": "brought_read", "chat": chat, "from": from, "most": PAGE }), end, window, cx);
    }

    /// Opens an old chat where something was found in it.
    pub fn open_brought(&mut self, said: &Said, window: &mut Window, cx: &mut Context<Self>) {
        let turn = said.id.strip_prefix("brought:").and_then(|id| id.parse::<u64>().ok());
        self.show_old(json!({ "op": "brought_read", "chat": said.chat, "turn": turn, "most": PAGE }), false, window, cx);
    }

    fn show_old(&mut self, ask: Value, end: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_old(ask, window, cx, move |this, said, window, cx| match said.map(serde_json::from_value::<Reading>) {
            Ok(Ok(reading)) => {
                let b = &mut this.parts.bringin;
                b.open = Some(Open::Read(Box::new(reading)));
                if end { b.scroll.scroll_to_bottom() } else { b.scroll.set_offset(Point::default()) }
            }
            Ok(Err(_)) => this.fail("This chat is no longer among the old ones.".into(), window, cx),
            Err(why) => this.fail(why, window, cx),
        });
    }

    /// A part of an old chat for a phone: around what was found in it, or from the message at a place.
    fn old_for_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, turn, from) = (with["chat"].as_str(), with["turn"].as_u64(), with["from"].as_u64());
        let ("read", Some(chat)) = (what, chat) else { return back.no("Luma does not know this. Load the page again.") };
        self.ask_old(json!({ "op": "brought_read", "chat": chat, "turn": turn, "from": from, "most": AT_ONCE }), window, cx, |_, said, _, _| {
            back.give(said.and_then(|v| serde_json::from_value::<Reading>(v).map(|r| told(&r)).map_err(|_| "This chat is no longer among the old ones.".into())));
        });
    }

    fn set_old(&mut self, rule: &'static str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = &mut self.parts.bringin.here;
        *if rule == "models" { &mut here.models } else { &mut here.refusals } = on;
        self.ask_old(json!({ "op": "brought_rule", "name": rule, "on": on }), window, cx, move |this, said, window, cx| {
            if let Err(why) = &said {
                let here = &mut this.parts.bringin.here;
                *if rule == "models" { &mut here.models } else { &mut here.refusals } = !on;
                this.fail(why.clone(), window, cx);
            }
            this.keep_here(said);
            this.list_refusals(cx);
        });
        cx.notify();
    }

    /// Takes one old chat out again, or all of them.
    fn drop_old(&mut self, one: Option<Old>, cx: &mut Context<Self>) {
        let (title, text, yes) = match &one {
            Some(old) => ("Delete this old chat?", format!("\u{201c}{}\u{201d} is taken out of Luma, and search no longer finds it. The file of {} stays as it is.", short(&old.title), program(&old.source)), "Delete"),
            None => ("Delete all old chats?", format!("{} are taken out of Luma, also from search and from the Refusals page. The files of the other programs stay as they are.", many(self.parts.bringin.here.chats, "chat")), "Delete all"),
        };
        let chat = one.map(|old| old.chat);
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if chat.is_none() {
                this.parts.bringin.work = None;
            }
            let gone = chat.clone();
            this.ask_old(json!({ "op": "brought_drop", "chat": chat }), window, cx, move |this, said, window, cx| {
                match &said {
                    Ok(done) => {
                        // Nothing goes on with it any more.
                        this.leave_old(|known| gone.as_ref().is_none_or(|old| known.follows == *old), window, cx);
                        let left = remains(done);
                        if !left.is_empty() {
                            this.say(format!("The old chats are deleted.{left}"), window, cx);
                        }
                    }
                    Err(why) => this.fail(undeleted(why), window, cx),
                }
                this.keep_here(said);
                this.list_refusals(cx);
                if matches!(this.parts.bringin.open, Some(Open::Read(_) | Open::List)) {
                    this.back_to_old(window, cx);
                }
            });
        };
        self.confirm(title, text, yes, act, cx);
    }

    /// Lets the person say which folder here an old chat belongs to. All from the same one go along.
    fn place_old(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        let chat = chat.to_string();
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(folder) = paths.first().map(|p| p.display().to_string()) else { return };
            let _ = this.update_in(cx, |this, window, cx| this.placed_old(chat, &folder, window, cx));
        })
        .detach();
    }

    fn placed_old(&mut self, chat: String, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_old(json!({ "op": "brought_place", "chat": chat, "folder": folder }), window, cx, move |this, said, window, cx| match said {
            Ok(_) => {
                this.count_old(window, cx);
                this.list_refusals(cx);
                // The dialog may be closed by now, or show another one.
                if matches!(&this.parts.bringin.open, Some(Open::Read(reading)) if reading.chat.chat == chat) {
                    this.read_old(&chat, None, true, window, cx);
                }
            }
            Err(why) => this.fail(why, window, cx),
        });
    }

    /// Starts a chat in the same folder that goes on with this one.
    fn go_on_here(&mut self, old: &Old, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.bringin.open = None;
        if !self.saved.project.as_ref().is_some_and(|p| same(p, &old.folder)) {
            if self.vault.unsaved(cx) {
                let old = old.clone();
                return self.leaving_doc(window, cx, move |this, window, cx| this.go_on_here(&old, window, cx));
            }
            let known = self.saved.projects.iter().find(|p| same(p, &old.folder)).unwrap_or(&old.folder).clone();
            self.open_project(&known, window, cx);
            // It is gone by now, and that was said.
            if self.saved.project.as_ref() != Some(&known) {
                return;
            }
        }
        self.new_chat(window, cx);
        let id = self.current.clone();
        if let Some(chat) = self.chat_mut(&id) {
            (chat.known.title, chat.known.follows) = (short(&old.title), old.chat.clone());
        }
        cx.notify();
    }

    /// These chats go on with nothing. One in which nothing was said has no title of its own yet.
    fn leave_old(&mut self, which: impl Fn(&Known) -> bool, window: &mut Window, cx: &mut Context<Self>) {
        for chat in self.chats.iter_mut().filter(|c| !c.known.follows.is_empty() && which(&c.known)) {
            chat.known.follows.clear();
            if chat.messages.is_empty() {
                chat.known.title.clear();
            }
        }
        self.saved.chats.iter_mut().filter(|known| which(known)).for_each(|known| known.follows.clear());
        self.save(window, cx);
    }
}

/// What a phone gets of an old chat. The path of its folder stays here.
fn told(reading: &Reading) -> Value {
    let one = |m: &Turn| json!({ "me": mild(&view::shown(&m.prompt)), "model": m.model, "color": format!("#{:06x}", maker(&m.model)), "steps": view::steps(&m.tools).map(|s| mild(&s)), "reply": mild(&view::shown(&m.reply)), "end": view::ending(m) });
    let old = &reading.chat;
    json!({ "title": mild(&old.title), "about": view::about(old), "from": reading.from, "all": old.turns, "messages": reading.messages.iter().map(one).collect::<Vec<_>>() })
}

#[cfg(test)]
mod tests {
    use super::{Line, Old, Outside, Reading, Turn, day, many, same, short, size, sort, span, told};
    use std::collections::HashSet;

    fn chat(source: &str, title: &str, folder: &str) -> Outside {
        Outside { source: source.into(), title: title.into(), folder: folder.into(), ..Default::default() }
    }

    #[test]
    fn chats_are_sorted_into_their_folders() {
        let all = [chat("codex", "Fix the parser", "D:\\one"), chat("claude-code", "Tests", "D:\\two"), chat("claude-code", "Fix the build", "d:\\One")];
        let none = HashSet::new();
        assert_eq!(sort(&all, "", "", &none), [Line::Folder(vec![0, 2]), Line::Folder(vec![1])]);
        assert_eq!(sort(&all, "", "", &HashSet::from(["d:\\one".to_string()])), [Line::Folder(vec![0, 2]), Line::Chat(0), Line::Chat(2), Line::Folder(vec![1])]);
        assert_eq!(sort(&all, "claude-code", "", &none), [Line::Folder(vec![1]), Line::Folder(vec![2])]);
        assert_eq!(sort(&all, "", "FIX one", &none), [Line::Folder(vec![0, 2]), Line::Chat(0), Line::Chat(2)]);
        assert_eq!(sort(&all, "codex", "tests", &none), []);
    }

    #[test]
    fn times_and_sizes_are_short() {
        let (january, march, before) = (1_767_607_200_000., 1_772_532_000_000., 1_735_900_000_000.);
        assert_eq!((day(january), day(-1.)), ("5 Jan 2026".into(), "1 Jan 1970".into()));
        assert_eq!([span(january, january + 60_000.), span(january, march), span(before, january)], ["5 Jan 2026", "5 Jan – 3 Mar 2026", "3 Jan 2025 – 5 Jan 2026"]);
        // The day is the one of this computer's clock, wherever it stands.
        for (ms, utc) in [(1_767_573_000_000., "2026-01-05T00:30:00.000Z"), (1_767_655_800_000., "2026-01-05T23:30:00.000Z")] {
            let [year, _, here, ..] = crate::swarm::here(utc).unwrap();
            assert_eq!(day(ms), format!("{here} Jan {year}"));
        }
        assert_eq!([size(0), size(1), size(34_500_000), size(1_250_000_000)], ["0 KB", "1 KB", "34 MB", "1.2 GB"]);
        assert_eq!([many(1, "chat"), many(2, "chat")], ["1 chat", "2 chats"]);
    }

    #[test]
    fn a_phone_gets_no_paths() {
        let folder = ["C:", "Users", "x", "map"].join("\\");
        let turn = Turn { prompt: "Why?".into(), model: "claude-one".into(), status: "failed".into(), ..Default::default() };
        let said = told(&Reading { chat: Old { chat: "codex:1".into(), folder: folder.clone(), turns: 3, ..Default::default() }, from: 2, messages: vec![turn] });
        assert!(!said.to_string().contains("Users"), "{said}");
        assert_eq!((said["from"].as_u64(), said["all"].as_u64(), said["messages"][0]["end"].as_str()), (Some(2), Some(3), Some("This message failed.")));
    }

    #[test]
    fn a_long_title_is_cut_between_letters() {
        assert_eq!(short("Fix it"), "Fix it");
        assert_eq!(short(&"ä".repeat(61)), format!("{}…", "ä".repeat(60)));
        assert_eq!(short(&format!("{} more", "ä".repeat(59))), format!("{}…", "ä".repeat(59)));
    }

    #[test]
    fn a_folder_is_the_same_however_it_is_written() {
        assert!(same("D:\\Work\\", "d:/work") && !same("D:\\work", "D:\\works"));
    }
}
