//! The page of an added thing in Yours. A skill and a plugin have the same one, for a skill is a plugin with one part. What
//! gives it a name, its switches and Remove come from the record alone, so a thing whose files are broken can still go.

mod acts;
mod newer;
mod wanted;

pub(super) use acts::from_where;
pub use wanted::news;

use super::change::{LOST, doubts, how_much, lack_line, lacks};
use super::find::{plain_line, spoken};
use super::judge::{BUSY, refused};
use super::kept::CHANGED;
use super::plain::{self, Mark, commas};
use super::reader::{drawn, picture};
use super::wire::{is_commit, is_repo};
use super::{Kind, Load, Look, Maker, Odd, Pack, Part, Point as Said, Reach, Source, Stuff, Verdict, Via, What, Word, lines, names, now, picks, servers};
use crate::board::wait::clock;
use crate::bringin::size;
use crate::check::name;
use crate::look::*;
use crate::skills::When;
use crate::{Luma, hub};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// So many lines of a group stand there before the person asks for all.
const SHOWN: usize = 12;
/// By these names a maker leaves the folder of a thing open. Luma fills it in.
const FOLDERS: [&str; 4] = ["CLAUDE_PLUGIN_ROOT", "OMP_PLUGIN_ROOT", "PLUGIN_ROOT", "CLAUDE_SKILL_DIR"];

pub struct View {
    /// Nobody says when another thing is opened, so drawing finds it out.
    page: RefCell<Page>,
    /// What was read last of the thing whose page is open.
    pub(super) shown: Option<Shown>,
    looks: newer::Looks,
    packed: wanted::Packed,
    /// What was given to a model last, for only one thing is read at a time.
    reads: Option<Arc<Load>>,
    /// That a choice counts from the next chat on was said since Luma started.
    told: bool,
}

/// What the page shows, and of which version of which thing.
#[derive(Default)]
struct Page {
    id: String,
    commit: String,
    off: String,
    /// The folder of its copy, and whether that is there.
    made: (String, bool),
    /// What was opened inside of it, the last one on top, and how far down stood what lies under it.
    trail: Vec<(Place, Point<Pixels>)>,
    mark: Option<Mark>,
    /// The long texts of which all is shown, and the groups.
    whole: BTreeSet<String>,
    scroll: ScrollHandle,
    /// Why its original cannot be read.
    broken: String,
    busy: &'static str,
    failed: String,
}

/// An added thing with all that is said about it. It is worked out once, for the bytes of each file are looked at.
pub(super) struct Shown {
    pub id: String,
    pub commit: String,
    pub load: Arc<Load>,
    pub look: Arc<Look>,
    files: Vec<Held>,
    /// What its programs need and this PC does not have.
    lacks: Vec<&'static str>,
}

struct Held {
    path: String,
    /// What stands beside its name.
    about: String,
    /// It can be read here.
    opens: bool,
    picture: Option<Arc<Image>>,
}

/// What of a thing is shown when it is not the thing itself.
#[derive(Clone, Debug, PartialEq)]
enum Place {
    /// By its key.
    Part(String),
    Text(String),
    Packed,
    Servers,
    Unused,
    Files,
}

/// A line of a group.
struct Line {
    title: String,
    about: String,
    end: String,
    opens: Option<Place>,
}

type Act = Rc<dyn Fn(&mut Luma, &mut Window, &mut Context<Luma>)>;

impl View {
    /// Another model reads from now on, so nobody has to know why the one before could not.
    pub fn reader_picked(&mut self) {
        self.page.get_mut().failed.clear();
    }

    pub fn new(_: &mut Window, _: &mut Context<Luma>) -> Self {
        Self { page: RefCell::default(), shown: None, looks: newer::Looks::default(), packed: wanted::Packed::default(), reads: None, told: false }
    }
}

impl Page {
    fn of(pack: &Pack) -> Self {
        Self { id: pack.id.clone(), commit: pack.commit.clone(), off: pack.off.clone(), ..Default::default() }
    }

    fn open(&mut self, place: Place) {
        self.trail.push((place, self.scroll.offset()));
        self.mark = None;
        self.scroll.set_offset(Point::default());
    }

    fn back(&mut self) -> bool {
        let Some((_, at)) = self.trail.pop() else { return false };
        self.mark = None;
        self.scroll.set_offset(at);
        true
    }
}

impl Shown {
    fn new(id: String, commit: String, load: Arc<Load>, look: Arc<Look>) -> Self {
        let files = load.files.iter().map(|file| {
            let picture = drawn(file);
            Held { path: file.path.clone(), about: size(file.bytes.len() as u64), opens: file.text().is_some() || picture.is_some(), picture }
        });
        let left = load.left.iter().map(|(path, _)| Held { path: path.clone(), about: "Not loaded".into(), opens: false, picture: None });
        Self { files: files.chain(left).collect(), lacks: lacks(&look), id, commit, load, look }
    }

    fn part(&self, key: &str) -> Option<&Part> {
        self.look.parts.iter().find(|p| p.key == key)
    }

    /// The part that is all there is. A plugin has none.
    fn only(&self) -> Option<&Part> {
        self.look.parts.first().filter(|_| self.load.what == What::Skill)
    }

    fn opens(&self, path: &str) -> bool {
        self.files.iter().any(|f| f.path == path && f.opens)
    }

    /// The place that shows a file. None: the page of the thing itself.
    fn place(&self, file: &str) -> Option<Place> {
        match self.look.parts.iter().find(|p| p.file == file && matches!(p.kind, Kind::Skill | Kind::Command | Kind::Agent { .. })) {
            Some(_) if self.load.what == What::Skill => None,
            Some(part) => Some(Place::Part(part.key.clone())),
            None => Some(Place::Text(file.into())),
        }
    }

    /// The other files in the folder of a text, but for those that Luma laid beside the thing itself.
    fn beside(&self, file: &str) -> Vec<&Held> {
        let inside = file.rfind('/').map_or("", |at| &file[..=at]);
        self.files.iter().filter(|f| f.path != file && f.path.starts_with(inside) && !f.path.starts_with("../")).collect()
    }
}

/// Whether this is Luma's own pick in the version that somebody at Luma read.
fn picked(pack: &Pack) -> bool {
    picks::pick(&pack.from).is_some_and(|pick| pick.commit == pack.commit)
}

/// The name of a thing inside of a sentence of Luma's. One that a stranger gave it stands in marks, for it can be a sentence
/// too.
pub(super) fn called(pack: &Pack) -> String {
    marked(pack, 60)
}

/// The same with so many letters of it.
pub(super) fn marked(pack: &Pack, most: usize) -> String {
    let name = plain_line(&pack.title, most);
    if picked(pack) { name } else { format!("\"{name}\"") }
}

/// Who had the repository, and who has it now, if that is somebody else. Its number stays the same then.
pub(super) fn other_owner<'a>(was: &'a str, now: &'a str) -> Option<(&'a str, &'a str)> {
    let owner = |repo: &'a str| repo.split_once('/').map(|(owner, _)| owner);
    let (was, now) = (owner(was)?, owner(now)?);
    (!was.eq_ignore_ascii_case(now)).then_some((was, now))
}

/// "3 programs", or "3 files" if not all of them can be run.
pub(super) fn programs(look: &Look) -> String {
    lines::some(look.packed.len(), if look.packed.iter().all(|path| names::runs(path)) { "program" } else { "file" })
}

/// The folder of the copy that chats read.
fn copy_at(pack: &Pack) -> Option<PathBuf> {
    let plain = !pack.made.is_empty() && pack.made.chars().all(|c| c.is_ascii_alphanumeric());
    plain.then(|| hub::home().join("market").join("made").join(&pack.made))
}

/// Where a thing lies at GitHub, in the version that is there. The parts of its path are a stranger's, so each is written as a
/// part of an address, and one that a browser would fold away ends it before.
pub(super) fn on_github(from: &Source, commit: &str) -> Option<String> {
    let written = |part: &str| part.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let page = format!("https://github.com/{}", Some(&from.repo).filter(|repo| is_repo(repo))?);
    let parts: Vec<_> = from.path.split('/').filter(|p| !p.is_empty()).collect();
    match () {
        _ if !is_commit(commit) => Some(page),
        _ if parts.is_empty() || parts.iter().any(|p| matches!(*p, "." | "..")) => Some(format!("{page}/tree/{commit}")),
        _ => Some(format!("{page}/tree/{commit}/{}", parts.into_iter().map(written).collect::<Vec<_>>().join("/"))),
    }
}

/// What a choice means for a skill that is called so in chats.
fn stands(when: When, name: &str, tokens: u64) -> String {
    match when {
        When::Fits if tokens > 0 => format!("Its line stands in every new chat, about {} tokens.", count(tokens)),
        When::Fits => "Its line stands in every new chat.".into(),
        When::Asked => format!("Nothing in your chats until you type /{name}."),
        When::Off => format!("Off. /{name} does not work either."),
    }
}

/// The same for all skills of a plugin.
fn all_stand(pack: &Pack, look: &Look) -> String {
    let on: Vec<_> = look.parts.iter().filter(|p| p.kind == Kind::Skill && pack.when.get(&p.key) == Some(&When::Fits)).map(|p| p.size.0).collect();
    match on.len() {
        0 if pack.when.values().all(|w| *w == When::Off) => "Off. Their names do not work either.".into(),
        0 if pack.helpers && look.parts.iter().any(|p| matches!(p.kind, Kind::Agent { .. })) => "Only its helpers stand in your chats until you type one of the names.".into(),
        0 => "Nothing in your chats until you type one of the names.".into(),
        1 => format!("The line of one stands in every new chat, about {} tokens.", count(on[0])),
        n => format!("The lines of {n} stand in every new chat, about {} tokens.", count(on.iter().sum())),
    }
}

/// What holds for a skill, or for all of them without a key. None: not the same for each. Those that only a person may start
/// do not count then, for they never get further than that.
fn now_is(pack: &Pack, look: Option<&Look>, key: &str) -> Option<When> {
    let of = |key: &String| pack.when.get(key).copied().unwrap_or(When::Asked);
    if !key.is_empty() {
        return Some(of(&key.to_string()));
    }
    let quiet = |key: &String| look.is_some_and(|l| l.parts.iter().any(|p| p.key == *key && p.quiet));
    let all: BTreeSet<_> = pack.when.keys().filter(|key| !quiet(key)).map(of).collect();
    let first = all.first().copied().or_else(|| pack.when.keys().map(of).next());
    first.filter(|_| all.len() < 2)
}

/// "on 25 Dec", "today"
fn day(at: u64, now: u64) -> String {
    clock(at * 1000, now * 1000).split_once(',').map_or("today".into(), |(day, _)| format!("on {day}"))
}

/// When a model read it, and what came of that.
/// `odd`: Luma's own rules found something, so "nothing odd" would take that back.
pub(super) fn was_read(verdict: &Verdict, odd: bool, now: u64) -> String {
    let (name, day) = (plain_line(&verdict.name, 40), day(verdict.at.max(0) as u64, now));
    match verdict.word {
        Word::Bad => format!("{name} read it {day} and advises against it."),
        Word::Fine if doubts(verdict) => format!("{name} read it {day} and found nothing {}, but not all of it was read.", if odd { "more" } else { "odd" }),
        Word::Careful => format!("{name} read it {day} and has something to say."),
        _ => format!("{name} read {} {day} and found nothing {}. That is no proof.", how_much(verdict), if odd { "more" } else { "odd" }),
    }
}

/// What Luma does not use of it, with how often.
fn unused(what: &str, n: usize) -> String {
    match (what, n) {
        (lines::BY_ITSELF, 1) => "1 program that would run by itself".into(),
        (lines::BY_ITSELF, n) => format!("{} programs that would run by themselves", commas(n)),
        (what, 1) => upper(what),
        (what, n) => format!("{} ({})", upper(what), commas(n)),
    }
}

/// With a big letter at its start.
fn upper(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Whether a text leaves the folder of the thing open, so that a chat gets it with another word in that place.
fn leaves_open(text: &str) -> bool {
    text.match_indices('$').any(|(at, _)| FOLDERS.iter().any(|name| text[at + 1..].trim_start_matches('{').starts_with(name)))
}

/// One of several, of which one holds. It says so aloud too, and what it is `about`.
fn choice(id: String, name: &'static str, on: bool, about: String) -> impl StatefulInteractiveElement + IntoElement {
    keyed(part(SharedString::from(id), name, on)).role(Role::RadioButton).aria_toggled(if on { Toggled::True } else { Toggled::False }).aria_description(about)
}

fn title(words: impl Into<SharedString>) -> Div {
    small().flex_none().pt_2().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(words.into())
}

/// The name of a group, with what belongs to all of it at its right.
fn group(name: &'static str, rest: Vec<AnyElement>) -> Div {
    row().flex_none().flex_wrap().gap_x_3().gap_y_1().min_h(px(26.)).child(div().flex_none().w(px(84.)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(name)).children(rest)
}

fn quiet(words: impl Into<SharedString>) -> Div {
    small().min_w_0().max_w_full().child(words.into())
}

fn amber(words: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_start().gap_2().child(dot(WAIT).mt(px(6.))).child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgb(WAIT)).child(words.into()))
}

impl Luma {
    pub fn market_pack_view(&self, pack: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(pack) = self.market_pack(pack) else {
            let back = button("market-back", "Back to the list").outline().on_click(cx.listener(|this, _, _, cx| this.pack_leaves(cx)));
            return reader().items_center().justify_center().gap_3().p_6().child(small().text_center().child("This is not there any more.")).child(back).into_any_element();
        };
        self.pack_begin(pack, cx);
        let page = self.parts.market.view.page.borrow();
        let shown = self.pack_shown(pack);
        let place = page.trail.last().map(|(place, _)| place).filter(|_| shown.is_some());
        let inside = match (place, shown) {
            (Some(place), Some(shown)) => self.pack_inside(pack, shown, &page, place, cx),
            _ => self.pack_whole(pack, shown, &page, cx),
        };
        let part = match place {
            None => None,
            Some(Place::Part(key)) => shown.and_then(|s| s.part(key)),
            Some(_) => None,
        };
        let text = col().id("market-text").track_scroll(&page.scroll).flex_1().min_h_0().overflow_y_scroll().px_4().py_3().gap_2().children(inside);
        reader().child(self.pack_head(pack, shown, &page, place, part, cx)).child(text).child(self.pack_foot(pack, shown, &page, place, part, cx)).into_any_element()
    }

    /// Reads what is kept of the thing on the page, once for each version of it. That takes long, so it goes on in the
    /// background and is drawn when it is there.
    fn pack_begin(&self, pack: &Pack, cx: &mut Context<Self>) {
        let mut page = self.parts.market.view.page.borrow_mut();
        let same = page.id == pack.id && page.commit == pack.commit;
        if page.off != pack.off {
            // Its copy went or came with that, under the same name.
            page.made.0.clear();
        }
        if page.made.0 != pack.made && let Some(place) = copy_at(pack) {
            page.made = (pack.made.clone(), false);
            let made = pack.made.clone();
            let there = cx.background_spawn(async move { place.is_dir() });
            cx.spawn(async move |this, cx| {
                let there = there.await;
                let _ = this.update(cx, |this, cx| {
                    let page = this.parts.market.view.page.get_mut();
                    page.made.1 |= there && page.made.0 == made;
                    cx.notify();
                });
            })
            .detach();
        }
        if same && page.off == pack.off {
            return;
        }
        if same {
            (page.off, page.broken) = (pack.off.clone(), String::new());
        } else {
            *page = Page { made: std::mem::take(&mut page.made), ..Page::of(pack) };
        }
        drop(page);
        let (id, commit) = (pack.id.clone(), pack.commit.clone());
        let read = self.market_original(&pack.id, false, cx);
        cx.spawn(async move |this, cx| {
            let read = match read.await {
                Ok((load, look)) => {
                    let (id, commit) = (id.clone(), commit.clone());
                    Ok(cx.background_spawn(async move { Shown::new(id, commit, load, look) }).await)
                }
                Err(why) => Err(why),
            };
            let _ = this.update(cx, |this, cx| {
                let view = &mut this.parts.market.view;
                let page = view.page.get_mut();
                // The person can have gone on to another one.
                if page.id == id && page.commit == commit {
                    match read {
                        Ok(shown) => view.shown = Some(shown),
                        Err(why) => page.broken = why,
                    }
                }
                // It can have been switched off just now.
                cx.notify();
            });
        })
        .detach();
    }

    /// What was read of this very version.
    fn pack_shown(&self, pack: &Pack) -> Option<&Shown> {
        self.parts.market.view.shown.as_ref().filter(|s| s.id == pack.id && s.commit == pack.commit)
    }

    fn pack_turn(&mut self, change: impl FnOnce(&mut Page), cx: &mut Context<Self>) {
        change(self.parts.market.view.page.get_mut());
        cx.notify();
    }

    /// Reads it once more, because it could not be read.
    fn pack_reads_files(&mut self, cx: &mut Context<Self>) {
        self.pack_turn(|page| *page = Page::default(), cx);
    }

    /// Back to the list, which has all of a narrow page then.
    fn pack_leaves(&mut self, cx: &mut Context<Self>) {
        self.close_skill(cx);
        if !self.parts.market.view.page.get_mut().broken.is_empty() {
            self.pack_reads_files(cx);
        }
    }

    /// Opens the place that a model pointed at. Line 0 is the whole file.
    fn pack_points(&mut self, file: &str, line: usize, cx: &mut Context<Self>) {
        let view = &mut self.parts.market.view;
        let (page, Some(shown)) = (view.page.get_mut(), &view.shown) else { return };
        let place = shown.place(file);
        page.trail.clear();
        // On the page of the thing itself its text stands far below.
        let line = if place.is_none() { line.max(1) } else { line };
        place.into_iter().for_each(|place| page.open(place));
        page.mark = (line > 0).then(|| Mark::new(line, &page.scroll));
        cx.notify();
    }

    fn pack_head(&self, pack: &Pack, shown: Option<&Shown>, page: &Page, place: Option<&Place>, part: Option<&Part>, cx: &mut Context<Self>) -> Div {
        let own = plain_line(&pack.title, 80);
        let (main, more) = match place {
            None => {
                // The same words twice say less than where it is from.
                let name = Some(plain_line(&pack.name, 80)).filter(|name| *name != own);
                (own, name.into_iter().chain([from_where(pack)]).chain(Some(plain_line(&pack.license, 40)).filter(|l| !l.is_empty())).collect::<Vec<_>>().join(" · "))
            }
            Some(Place::Part(key)) => (plain_line(part.map_or(key, |p| &p.name), 80), own),
            Some(Place::Text(file)) => (plain_line(file.trim_start_matches("../"), 120), own),
            Some(Place::Packed) => ("Its programs".into(), own),
            Some(Place::Servers) => ("Its servers".into(), own),
            Some(Place::Unused) => ("What Luma does not use".into(), own),
            Some(Place::Files) => ("Its files".into(), own),
        };
        let back = (Room::now().stacked() || place.is_some()).then(|| {
            let words = if place.is_some() { "Back" } else { "Back to the list" };
            Button::new("market-back").ghost().small().icon(IconName::ArrowLeft).tooltip(words).accessibility_label(words).on_click(cx.listener(|this, _, _, cx| if this.parts.market.view.page.get_mut().back() { cx.notify() } else { this.pack_leaves(cx) }))
        });
        let id = pack.id.clone();
        let newer = (place.is_none() && pack.off.is_empty() && !pack.gone && !pack.newer.is_empty()).then(|| button("market-newer", "Newer version…").outline().on_click(cx.listener(move |this, _, window, cx| this.market_change(&id, window, cx))));
        let first = row().flex_none().gap_2().children(back).child(div().flex_1().min_w_0().child(pair(main, more))).children(newer);

        // A skill has its switch here, one of a plugin on its own page.
        let key = match part {
            Some(part) => Some(&part.key).filter(|_| part.kind == Kind::Skill),
            None => pack.when.keys().next().filter(|_| pack.what == What::Skill && place.is_none()),
        };
        let switch = key.filter(|_| pack.off.is_empty()).map(|key| {
            let part = shown.and_then(|s| s.part(key));
            let when = now_is(pack, None, key).unwrap_or(When::Asked);
            let quiet_one = part.is_some_and(|p| p.quiet);
            let name = plain_line(&pack.names.get(key).map_or(pack.name.clone(), |name| self.added_after(pack, key, name)), 60);
            let alone = quiet_one.then(|| quiet("Its maker lets only you start it."));
            // Why it cannot be started now, such as that its copy could not be made.
            let problem = self.market_ready().iter().find(|r| r.pack == pack.id && r.key == *key && !r.problem.is_empty()).map(|r| amber(plain_line(&r.problem, 300)));
            col().flex_none().gap(px(6.)).child(div().flex().child(self.pack_switch(pack, key, Some(when), quiet_one, cx))).children(alone).child(quiet(stands(when, &name, part.map_or(0, |p| p.size.0)))).children(problem)
        });
        let off = (!pack.off.is_empty() && place.is_none()).then(|| {
            let ran = (!pack.yes.is_empty()).then(|| amber("Its programs were allowed, so they may have run. Let Windows Security check this PC."));
            col().flex_none().gap(px(4.)).child(amber(format!("Switched off. {}", plain_line(&pack.off, 400)))).children(ran)
        });
        col().flex_none().gap(px(8.)).px_4().py(px(10.)).border_b_1().border_color(rgb(LINE)).child(first).children(switch).children(off).when(!page.busy.is_empty(), |d| d.child(quiet(page.busy)))
    }

    /// When models may use a skill, or all of a plugin without a key.
    fn pack_switch(&self, pack: &Pack, key: &str, now: Option<When>, quiet: bool, cx: &mut Context<Self>) -> Div {
        segment().children(When::ALL.into_iter().filter(|w| !quiet || *w != When::Fits).map(|when| {
            let (id, of) = (pack.id.clone(), key.to_string());
            let about = if key.is_empty() { format!("When models may use the skills of {}", called(pack)) } else { format!("When models may use {}", plain_line(pack.names.get(key).unwrap_or(&pack.name), 60)) };
            choice(format!("market-when-{key}-{}", when.id()), when.name(), now == Some(when), about).on_click(cx.listener(move |this, _, window, cx| this.pack_choose(id.clone(), of.clone(), when, window, cx)))
        }))
    }

    /// The thing itself.
    fn pack_whole(&self, pack: &Pack, shown: Option<&Shown>, page: &Page, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut all: Vec<AnyElement> = vec![];
        // Nobody has to wait any more once the other one is read.
        if !page.failed.is_empty() && (page.failed != BUSY || self.market_reads()) {
            let other = (page.failed == BUSY).then(|| button("market-stop-other", "Stop the other one").outline().on_click(cx.listener(|this, _, window, cx| {
                this.parts.market.view.page.get_mut().failed.clear();
                this.market_stop_other(window, cx);
            })));
            let color = if other.is_some() { SOFT } else { BAD };
            all.push(row().flex_none().flex_wrap().gap_2().child(div().min_w_0().max_w_full().text_size(px(12.5)).text_color(rgb(color)).child(page.failed.clone())).children(other).into_any_element());
        }
        if pack.gone && pack.off.is_empty() {
            // Nobody knows who took it away: its maker, or GitHub because of what it does.
            let stranger = shown.is_none_or(|s| s.look.maker == Maker::Unknown);
            all.push(if stranger { amber(format!("{LOST} Read it again before you use it.")).into_any_element() } else { quiet(LOST).into_any_element() });
        }
        if let Some((was, now)) = shown.and_then(|s| other_owner(&s.load.from.repo, &pack.from.repo)) {
            all.push(amber(format!("Its repository belongs to {now} now, and not to {was} any more. Look closely before you take a newer version.")).into_any_element());
        }
        let Some(shown) = shown else {
            let words = match page.broken.as_str() {
                "" => Some(quiet("Reading it…")),
                // The head says it already.
                why if why == pack.off => None,
                why => Some(amber(plain_line(why, 400))),
            };
            all.extend(words.map(IntoElement::into_any_element));
            if !["", CHANGED].contains(&page.broken.as_str()) {
                let again = button("market-reload", "Try again").outline().on_click(cx.listener(|this, _, _, cx| this.pack_reads_files(cx)));
                all.push(div().flex().flex_none().child(again).into_any_element());
            }
            return all;
        };
        all.extend(lines::odd_lines(&shown.load, &shown.look, !pack.yes.is_empty(), |this, file, line, cx| this.pack_points(file, line, cx), cx).map(IntoElement::into_any_element));
        all.extend(self.pack_was_read(pack, shown, cx));
        match shown.only() {
            Some(part) => {
                all.extend(acts::example(pack).map(|words| row().flex_none().items_start().gap_3().child(small().flex_none().w(px(84.)).child("Try it with")).child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgb(SOFT)).child(words)).into_any_element()));
                all.extend(self.pack_programs(pack, shown, page, cx));
                all.extend(self.pack_text(pack, shown, page, &part.file, cx));
                let others: Vec<_> = shown.files.iter().filter(|f| f.path != part.file && !shown.look.packed.contains(&f.path)).collect();
                all.extend(self.pack_files(page, "Other files", others, cx));
            }
            None => all.extend(self.pack_groups(pack, shown, page, cx)),
        }
        all
    }

    /// That a model reads it now, or the newer version of it, and what one said of it.
    fn pack_was_read(&self, pack: &Pack, shown: &Shown, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let newer = || self.parts.market.change.reads().is_some_and(|(id, load)| id == pack.id && self.market_judging(load));
        let what = if self.market_judging(&shown.load) { Some("it") } else { newer().then_some("the newer version") };
        let reads = what.map(|what| {
            let model = self.market_reader().unwrap_or_default();
            let stop = button("market-stop", "Stop").outline().on_click(cx.listener(|this, _, window, cx| this.market_judge_stop(window, cx)));
            row().flex_none().flex_wrap().gap_3().child(made(&model, div().text_size(px(12.5)).child(format!("{} is reading {what}…", name(&model))))).child(stop).into_any_element()
        });
        let point = |this: &mut Self, file: &str, line: usize, cx: &mut Context<Self>| this.pack_points(file, line, cx);
        let word = self.market_judged(&shown.load);
        let refused = self.market_refused(&shown.load).map(|by| made(by, div().text_size(px(12.5)).text_color(rgb(WAIT)).child(refused(by))).into_any_element());
        let unread = (reads.is_none() && word.is_none() && refused.is_none() && pack.off.is_empty()).then(|| {
            let id = pack.id.clone();
            let have = self.market_reader().map(|_| button("market-read", "Have it read").outline().on_click(cx.listener(move |this, _, window, cx| this.pack_reads(id.clone(), window, cx))));
            row().flex_none().flex_wrap().gap_3().child(quiet("No model has read it.")).children(have).into_any_element()
        });
        let said = word.map(|word| self.pack_said(word, &shown.load, !shown.look.odd.is_empty(), point, cx));
        reads.into_iter().chain(refused).chain(unread).chain(said).collect()
    }

    /// The word of a model, with the places that it points at. `odd`: Luma's own rules found something too.
    pub(super) fn pack_said(&self, verdict: &Verdict, load: &Load, odd: bool, show: impl Fn(&mut Self, &str, usize, &mut Context<Self>) + Copy + 'static, cx: &mut Context<Self>) -> AnyElement {
        let words = made(&verdict.model, div().text_size(px(12.5)).text_color(rgb(if doubts(verdict) { WAIT } else { SOFT })).child(was_read(verdict, odd, now())));
        let point = |said: &Said| {
            let (file, line) = (said.file.clone(), said.line.unwrap_or_default());
            let opens = load.file(&file).is_some_and(|f| f.text().is_some() || names::stuff(&f.path, &f.bytes) == Stuff::Picture);
            let odd = Odd { stop: false, words: plain_line(&said.what, 400), file: if opens { file.clone() } else { String::new() }, line };
            lines::odd_line(&odd, move |this, _, cx| show(this, &file, line, cx), cx)
        };
        let points: Vec<_> = verdict.points.iter().map(point).collect();
        col().flex_none().child(words).children(points).into_any_element()
    }

    /// Its programs, whether chats have them, and what they lack here.
    fn pack_programs(&self, pack: &Pack, shown: &Shown, page: &Page, cx: &mut Context<Self>) -> Option<AnyElement> {
        let n = shown.look.packed.len();
        if n == 0 {
            return None;
        }
        let allowed = !pack.yes.is_empty();
        let words = format!("{}, {}", programs(&shown.look), if allowed { "allowed" } else { "packed" });
        let id = pack.id.clone();
        // While another version comes, these are the wrong ones.
        let change = (pack.off.is_empty() && page.busy.is_empty()).then(|| match allowed {
            true => button("market-pack", "Pack again").outline().on_click(cx.listener(move |this, _, window, cx| this.pack_packs(id.clone(), window, cx))),
            false => button("market-allow", "Allow…").outline().on_click(cx.listener(move |this, _, window, cx| this.market_change_allow(&id, None, window, cx))),
        });
        let lack = lack_line(&shown.lacks, n).map(amber);
        let rest = vec![self.pack_link("programs", words, Place::Packed, cx)].into_iter().chain(change.map(IntoElement::into_any_element)).collect();
        Some(col().flex_none().gap_1().child(group("Programs", rest)).children(lack).into_any_element())
    }

    /// Words that open something.
    fn pack_link(&self, id: &str, words: String, place: Place, cx: &mut Context<Self>) -> AnyElement {
        keyed(row().id(SharedString::from(format!("market-open-{id}"))))
            .test_support()
            .aria_label(words.clone())
            .min_w_0()
            .gap_1()
            .rounded(px(4.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(rgb(SOFT))
            .hover(|d| d.text_color(rgb(TEXT)))
            .child(div().min_w_0().child(words))
            .child(Icon::new(IconName::ChevronRight).xsmall().text_color(rgb(DIM)))
            .on_click(cx.listener(move |this, _, _, cx| this.pack_turn(|page| page.open(place.clone()), cx)))
            .into_any_element()
    }

    /// The parts of a plugin.
    fn pack_groups(&self, pack: &Pack, shown: &Shown, page: &Page, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = &shown.look;
        let of = |which: fn(&Kind) -> bool| look.parts.iter().filter(move |p| which(&p.kind)).collect::<Vec<_>>();
        let (on, mut all) = (pack.off.is_empty(), vec![]);
        let typed = |part: &Part| format!("/{}", plain_line(&pack.names.get(&part.key).map_or(part.name.clone(), |name| self.added_after(pack, &part.key, name)), 80));
        let line = |part: &Part, title: String, end: &str| Line { title, about: plain_line(&part.line, 300), end: end.into(), opens: Some(Place::Part(part.key.clone())) };

        let skills = of(|k| *k == Kind::Skill);
        if !skills.is_empty() {
            let switch = on.then(|| self.pack_switch(pack, "", now_is(pack, Some(look), ""), skills.iter().all(|p| p.quiet), cx).into_any_element());
            let words = on.then(|| quiet(all_stand(pack, look)));
            let end = |part: &Part| match now_is(pack, None, &part.key) {
                _ if !on => "",
                Some(When::Fits) => "When it fits",
                Some(When::Off) => "Off",
                _ => "When asked",
            };
            let rows = skills.into_iter().map(|p| line(p, typed(p), end(p))).collect();
            all.push(col().flex_none().gap_1().child(group("Skills", switch.into_iter().collect())).children(words).child(self.pack_lines(page, "Skills", rows, cx)));
        }
        let commands = of(|k| *k == Kind::Command);
        if !commands.is_empty() {
            let waits = on && !pack.helpers && commands.iter().any(|p| !p.needs.is_empty());
            let end = |part: &Part| if waits && !part.needs.is_empty() { "Needs its helpers" } else { "" };
            let id = pack.id.clone();
            let turn = waits.then(|| button("market-helpers-turn", "Turn on its helpers…").outline().on_click(cx.listener(move |this, _, window, cx| this.pack_helpers(id.clone(), true, window, cx))).into_any_element());
            let rows = commands.iter().map(|p| line(p, typed(p), end(p))).collect();
            let rest = [quiet("Only you start them").into_any_element()].into_iter().chain(turn).collect();
            all.push(col().flex_none().gap_1().child(group("Commands", rest)).child(self.pack_lines(page, "Commands", rows, cx)));
        }
        let helpers = of(|k| matches!(k, Kind::Agent { .. }));
        if !helpers.is_empty() {
            let switch = on.then(|| {
                let two = [("on", "On", true), ("off", "Off", false)].map(|(name, words, to)| {
                    let id = pack.id.clone();
                    let about = format!("Whether models may start the helpers of {}", called(pack));
                    choice(format!("market-helpers-{name}"), words, pack.helpers == to, about).on_click(cx.listener(move |this, _, window, cx| this.pack_helpers(id.clone(), to, window, cx)))
                });
                segment().children(two).into_any_element()
            });
            let rows = helpers.into_iter().map(|p| line(p, plain_line(&p.name, 80), "")).collect();
            all.push(col().flex_none().gap_1().child(group("Helpers", switch.into_iter().collect())).child(quiet("They do not work in chats that only read.")).child(self.pack_lines(page, "Helpers", rows, cx)));
        }
        let mut all: Vec<_> = all.into_iter().map(IntoElement::into_any_element).collect();
        all.extend(self.pack_programs(pack, shown, page, cx));
        let servers = of(|k| matches!(k, Kind::Server(_))).len();
        if servers > 0 {
            all.push(match self.market_server_rows(pack, cx).filter(|_| servers::ON && on) {
                Some(rows) => col().flex_none().gap_1().child(group("Servers", vec![])).child(rows).into_any_element(),
                None => group("Servers", vec![self.pack_link("servers", format!("{}, off with the plugin", lines::some(servers, "server")), Place::Servers, cx)]).into_any_element(),
            });
        }
        let mut left: Vec<(&str, usize)> = vec![];
        for part in &look.parts {
            let Kind::Unused(what) = part.kind else { continue };
            match left.iter_mut().find(|(name, _)| *name == what) {
                Some((_, n)) => *n += 1,
                None => left.push((what, 1)),
            }
        }
        if !left.is_empty() {
            let words = left.into_iter().map(|(what, n)| unused(what, n)).collect::<Vec<_>>().join(", ");
            all.push(group("Not used", vec![self.pack_link("unused", words, Place::Unused, cx)]).into_any_element());
        }
        all.push(group("Files", vec![self.pack_link("files", lines::some(shown.files.len(), "file"), Place::Files, cx)]).into_any_element());
        all
    }

    /// What was opened inside of the thing.
    fn pack_inside(&self, pack: &Pack, shown: &Shown, page: &Page, place: &Place, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = &shown.look;
        match place {
            Place::Part(key) => {
                let Some(part) = shown.part(key) else { return vec![] };
                let line = plain_line(&part.line, 1_200);
                let about = (!line.is_empty()).then(|| div().flex_none().text_color(rgb(SOFT)).child(format!("Its maker says: {line}")).into_any_element());
                let helpers: Vec<_> = part.needs.iter().map(|key| plain_line(shown.part(key).map_or(key, |p| &p.name), 80)).collect();
                let needs = (!helpers.is_empty()).then(|| quiet(format!("Needs the helper{} {}", if helpers.len() == 1 { "" } else { "s" }, helpers.join(", "))).into_any_element());
                let more = if part.kind == Kind::Skill { shown.beside(&part.file) } else { vec![] };
                let mut all: Vec<_> = about.into_iter().chain(needs).collect();
                all.extend(self.pack_text(pack, shown, page, &part.file, cx));
                all.extend(self.pack_files(page, "In its folder", more, cx));
                all
            }
            Place::Text(file) => self.pack_text(pack, shown, page, file, cx),
            Place::Files => vec![self.pack_lines(page, "files", shown.files.iter().map(Self::pack_file).collect(), cx)],
            Place::Packed => {
                let rows = look.packed.iter().filter_map(|path| shown.files.iter().find(|f| f.path == *path)).map(Self::pack_file).collect();
                let words = if pack.yes.is_empty() { "No chat gets them before you allow them." } else { "You allowed them. Chats have them beside the text." };
                vec![quiet(words).into_any_element(), self.pack_lines(page, "packed", rows, cx)]
            }
            Place::Servers => {
                let rows = look.parts.iter().filter_map(|part| {
                    let Kind::Server(server) = &part.kind else { return None };
                    let at = match &server.reach {
                        Reach::Web { url, .. } => plain_line(url, 300),
                        Reach::Here { command, args, .. } => format!("Runs on this PC: {}", plain_line(&[command.as_str()].into_iter().chain(args.iter().map(String::as_str)).collect::<Vec<_>>().join(" "), 300)),
                    };
                    let about = [Some(at).filter(|at| !at.is_empty()), server.wrong.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                    Some(Line { title: plain_line(&part.name, 80), about, end: String::new(), opens: None })
                });
                vec![quiet("The plugin is off, so nothing of this is asked or started.").into_any_element(), self.pack_lines(page, "servers", rows.collect(), cx)]
            }
            Place::Unused => {
                let rows = look.parts.iter().filter_map(|part| {
                    let Kind::Unused(what) = part.kind else { return None };
                    Some(Line { title: upper(what), about: plain_line(&part.file, 200), end: String::new(), opens: shown.opens(&part.file).then(|| Place::Text(part.file.clone())) })
                });
                vec![quiet("It came along, and no chat gets anything of it.").into_any_element(), self.pack_lines(page, "unused", rows.collect(), cx)]
            }
        }
    }

    /// A text letter for letter, as its maker wrote it.
    fn pack_text(&self, pack: &Pack, shown: &Shown, page: &Page, file: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(there) = shown.files.iter().find(|f| f.path == file).and_then(|f| f.picture.clone()) {
            return vec![picture(there)];
        }
        let part = shown.look.parts.iter().find(|p| p.file == file && !matches!(p.kind, Kind::Server(_) | Kind::Unused(_)));
        let words = shown.load.file(file).and_then(|f| f.text()).unwrap_or_default();
        let name = file.to_string();
        let more = move |this: &mut Luma, _: &mut Window, cx: &mut Context<Luma>| this.pack_turn(|page| { page.whole.insert(name.clone()); }, cx);
        let out = part.map(|p| p.dropped.as_slice()).unwrap_or_default();
        let text = plain::text(&format!("market-text-{file}"), words, out, page.mark.as_ref(), page.whole.contains(file), more, cx);
        let head = part.map(|p| {
            let size = format!("{} tokens when it is read", count(p.size.1));
            row().flex_none().flex_wrap().gap_x_3().pt_2().child(title("What it says to the model").pt_0()).child(quiet(size)).into_any_element()
        });
        let packed = (pack.yes.is_empty() && shown.look.packed.iter().any(|p| p == file)).then(|| quiet("It is packed. No chat gets it before you allow it.").into_any_element());
        let filled = leaves_open(words).then(|| quiet("Luma fills in its folder here.").into_any_element());
        let none = words.trim().is_empty().then(|| quiet("It has no text.").into_any_element());
        head.into_iter().chain(packed).chain(filled).chain(none).chain([div().flex_none().child(text).into_any_element()]).collect()
    }

    fn pack_file(file: &Held) -> Line {
        Line { title: plain_line(file.path.trim_start_matches("../"), 200), about: String::new(), end: file.about.clone(), opens: file.opens.then(|| Place::Text(file.path.clone())) }
    }

    fn pack_files(&self, page: &Page, name: &'static str, files: Vec<&Held>, cx: &mut Context<Self>) -> Option<AnyElement> {
        (!files.is_empty()).then(|| col().flex_none().gap_1().child(title(name)).child(self.pack_lines(page, name, files.into_iter().map(Self::pack_file).collect(), cx)).into_any_element())
    }

    /// Lines of which those that can be read open on a press.
    fn pack_lines(&self, page: &Page, key: &str, lines: Vec<Line>, cx: &mut Context<Self>) -> AnyElement {
        let (all, over) = (lines.len(), lines.len() > SHOWN && !page.whole.contains(key));
        let one = |(at, line): (usize, Line)| {
            let aloud = spoken(&[&line.title, &line.about, &line.end]);
            let words = if line.about.is_empty() { div().truncate().text_size(px(12.5)).text_color(rgb(SOFT)).child(line.title) } else { pair(line.title, line.about) };
            let inside = row().gap_2().child(div().flex_1().min_w_0().child(words)).children((!line.end.is_empty()).then(|| small().flex_none().child(line.end)));
            match line.opens {
                None => div().flex_none().px(px(9.)).py(px(5.)).child(inside).into_any_element(),
                Some(place) => keyed(entry(SharedString::from(format!("market-in-{key}-{at}")), false))
                    .aria_label(aloud)
                    .py(px(5.))
                    .child(inside.child(Icon::new(IconName::ChevronRight).xsmall().text_color(rgb(DIM))))
                    .on_click(cx.listener(move |this, _, _, cx| this.pack_turn(|page| page.open(place.clone()), cx)))
                    .into_any_element(),
            }
        };
        let rows: Vec<_> = lines.into_iter().take(if over { SHOWN } else { all }).enumerate().map(one).collect();
        let name = key.to_string();
        let rest = over.then(|| div().flex().px(px(9.)).pt_1().child(button(SharedString::from(format!("market-all-{key}")), format!("Show all {}", commas(all))).outline().on_click(cx.listener(move |this, _, _, cx| this.pack_turn(|page| { page.whole.insert(name.clone()); }, cx)))));
        // The words of a line stand under those above it.
        col().flex_none().mx(px(-9.)).children(rows).children(rest).into_any_element()
    }

    /// Below the text, always in sight.
    fn pack_foot(&self, pack: &Pack, shown: Option<&Shown>, page: &Page, place: Option<&Place>, part: Option<&Part>, cx: &mut Context<Self>) -> Div {
        let bar = div().flex().flex_none().flex_wrap().items_center().gap_x_2().gap_y_1().px_4().py(px(10.)).border_t_1().border_color(rgb(LINE));
        let id = pack.id.clone();
        let menu = div().ml_auto().child(self.pack_menu(pack, shown, cx));
        if !pack.off.is_empty() {
            let again = (pack.off == CHANGED && !pack.gone).then(|| {
                let id = id.clone();
                button("market-again", "Add it again").primary().on_click(cx.listener(move |this, _, window, cx| if this.parts.market.view.page.get_mut().busy.is_empty() { this.pack_again(id.clone(), window, cx) }))
            });
            let remove = button("market-remove", "Remove").outline().on_click(cx.listener(move |this, _, _, cx| this.pack_remove(id.clone(), cx)));
            return bar.children(again).child(remove).child(menu);
        }
        // On the page of a part it is about that one.
        let key = part.filter(|p| matches!(p.kind, Kind::Skill | Kind::Command)).map(|p| p.key.clone()).unwrap_or_default();
        let ready = place.is_none() || !key.is_empty();
        let ready = ready && self.market_ready().iter().any(|r| r.pack == pack.id && r.when != When::Off && (key.is_empty() || r.key == key));
        let tries = ready.then(|| {
            let (id, key) = (id.clone(), key.clone());
            button("market-try", "Try it").primary().on_click(cx.listener(move |this, _, window, cx| this.market_try(&id, &key, window, cx)))
        });
        let own = match part {
            Some(part) => (part.kind == Kind::Skill).then(|| part.key.clone()),
            None => (pack.what == What::Skill && place.is_none()).then(|| pack.when.keys().next().cloned().unwrap_or_default()),
        };
        let mine = own.map(|key| {
            let id = id.clone();
            button("market-mine", "Make it mine").ghost().on_click(cx.listener(move |this, _, window, cx| this.market_mine(&id, &key, window, cx)))
        });
        let folder = (page.made.1 && page.made.0 == pack.made).then(|| button("market-folder", "Open folder").ghost().on_click(cx.listener(move |this, _, window, cx| this.pack_folder(&id, window, cx))));
        bar.children(tries).children(mine).children(folder).child(menu)
    }

    /// What is rare.
    fn pack_menu(&self, pack: &Pack, shown: Option<&Shown>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, on) = (pack.id.clone(), pack.off.is_empty());
        let mut all: Vec<(&'static str, Act)> = vec![];
        // Luma leads nobody to a maker that it blocks.
        if pack.via != Via::Pc && (on || pack.off == CHANGED) && let Some(url) = on_github(&pack.from, &pack.commit) {
            all.push(("Open on GitHub", Rc::new(move |this, window, cx| this.open_link(&url, window, cx))));
        }
        if on {
            let of = id.clone();
            all.push(match pack.via {
                Via::Pc => ("Read its folder again", Rc::new(move |this: &mut Luma, window: &mut Window, cx: &mut Context<Luma>| this.market_change(&of, window, cx)) as Act),
                _ => ("Look for a newer version", Rc::new(move |this, window, cx| this.newer_look(of.clone(), window, cx))),
            });
            if self.market_reader().is_some() && let Some(shown) = shown && !self.market_judging(&shown.load) && self.market_refused(&shown.load).is_none() {
                let (of, words) = (id.clone(), if self.market_judged(&shown.load).is_some() { "Have it read again" } else { "Have a model read it" });
                all.push((words, Rc::new(move |this, window, cx| this.pack_reads(of.clone(), window, cx))));
            }
        }
        // Also if the files of the one that is there were changed. What Luma would not add stays away.
        if !pack.before.is_empty() && (on || pack.off == CHANGED) {
            let of = id.clone();
            all.push(("Put the old one back", Rc::new(move |this, window, cx| this.pack_back(of.clone(), window, cx))));
        }
        all.push(("Remove", Rc::new(move |this, _, cx| this.pack_remove(id.clone(), cx))));
        let view = cx.entity();
        Button::new("market-more").ghost().small().icon(IconName::Ellipsis).tooltip("More").accessibility_label("More for this").dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            all.iter().fold(menu, |menu, (name, act)| {
                let (view, act) = (view.clone(), act.clone());
                menu.item(PopupMenuItem::new(*name).on_click(move |_, window, cx| view.update(cx, |this, cx| act(this, window, cx))))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, Shown, all_stand, called, copy_at, leaves_open, marked, now_is, on_github, other_owner, programs, stands, unused, was_read};
    use crate::market::{Pack, Point as Said, Source, Verdict, Word, lines, sample};
    use crate::skills::When;

    const COMMIT: &str = "d05ac6c115e601df6818160e1926130efe66681a";

    fn pack(name: &str) -> Pack {
        sample::pack("x", &sample::load(name), &sample::look(name))
    }

    #[test]
    fn an_address_leads_to_github_only() {
        let at = |repo: &str, path: &str, commit: &str| on_github(&Source { repo: repo.into(), path: path.into() }, commit);
        let page = |rest: &str| Some(format!("https://github.com/owner/name{rest}"));
        assert_eq!(at("owner/name", "skills/minutes", COMMIT), page(&format!("/tree/{COMMIT}/skills/minutes")));
        assert_eq!(at("owner/name", "my skills/a#b?c/\u{fc}ber", COMMIT), page(&format!("/tree/{COMMIT}/my%20skills/a%23b%3Fc/%C3%BCber")));
        assert_eq!(at("owner/name", "", COMMIT), page(&format!("/tree/{COMMIT}")));
        assert_eq!(at("owner/name", "a/../../b", COMMIT), page(&format!("/tree/{COMMIT}")));
        assert_eq!((at("owner/name", "a", "main"), at("owner/name", "a", "../x")), (page(""), page("")));
        assert!(["", "owner", "owner/name/more", "owner/..", "evil.example/x@y", "owner/na me", "../name"].iter().all(|repo| at(repo, "a", COMMIT).is_none()));
    }

    #[test]
    fn each_choice_says_what_it_means() {
        assert_eq!(stands(When::Asked, "minutes", 60), "Nothing in your chats until you type /minutes.");
        assert_eq!(stands(When::Fits, "minutes", 60), "Its line stands in every new chat, about 60 tokens.");
        assert_eq!(stands(When::Off, "minutes", 60), "Off. /minutes does not work either.");
        assert_eq!(stands(When::Fits, "minutes", 0), "Its line stands in every new chat.");
        let (mut kit, look) = (pack("writing-kit"), sample::look("writing-kit"));
        assert!(all_stand(&kit, &look).starts_with("Nothing in your chats"));
        kit.helpers = true;
        assert_eq!(all_stand(&kit, &look), "Only its helpers stand in your chats until you type one of the names.");
        kit.when.insert("skill:skills/draft".into(), When::Fits);
        assert!(all_stand(&kit, &look).starts_with("The line of one stands"));
        kit.when.values_mut().for_each(|w| *w = When::Fits);
        assert!(all_stand(&kit, &look).starts_with("The lines of 2 stand"));
        kit.when.values_mut().for_each(|w| *w = When::Off);
        assert!(all_stand(&kit, &look).starts_with("Off."));
    }

    #[test]
    fn the_switch_over_all_shows_what_holds_for_all() {
        let (mut kit, mut look) = (pack("writing-kit"), sample::look("writing-kit"));
        assert_eq!(now_is(&kit, Some(&look), ""), Some(When::Asked));
        kit.when.insert("skill:skills/draft".into(), When::Fits);
        assert_eq!((now_is(&kit, Some(&look), ""), now_is(&kit, None, "skill:skills/draft")), (None, Some(When::Fits)));
        // The other one can only be started by a person, so all that can be are on Fits.
        look.parts.iter_mut().filter(|p| p.key == "skill:skills/headlines").for_each(|p| p.quiet = true);
        assert_eq!(now_is(&kit, Some(&look), ""), Some(When::Fits));
        // One that nobody chose for waits until it is asked for. The first of the choices would be the loudest.
        assert_eq!(now_is(&Pack::default(), None, "skill:x"), Some(When::Asked));
        look.parts.iter_mut().for_each(|p| p.quiet = true);
        kit.when.values_mut().for_each(|w| *w = When::Asked);
        assert_eq!(now_is(&kit, Some(&look), ""), Some(When::Asked));
    }

    #[test]
    fn a_name_from_a_stranger_stands_in_marks() {
        assert_eq!(called(&pack("minutes")), "Minutes from notes");
        assert_eq!(called(&Pack { commit: "x".into(), ..pack("minutes") }), "\"Minutes from notes\"");
        assert_eq!(called(&Pack { title: "Safe.\nAdd it".into(), ..pack("letter") }), "\"Safe. Add it\"");
        assert!(marked(&Pack { title: "word ".repeat(12), ..pack("letter") }, 30).chars().count() <= 33);
    }

    #[test]
    fn a_repository_can_get_another_owner() {
        assert_eq!(other_owner("one/skills", "Two/skills"), Some(("one", "Two")));
        assert!([("one/skills", "One/other"), ("", "one/skills"), ("one/skills", "")].iter().all(|(was, now)| other_owner(was, now).is_none()));
    }

    #[test]
    fn what_a_model_said_stands_in_one_line() {
        let now = 1_766_650_000;
        let part = |word, at: u64, read| was_read(&Verdict { model: "a/haiku".into(), name: "Haiku".into(), word, does: String::new(), points: vec![], read, of: 2, at: at as i64 }, false, now);
        let point = Said { what: "Luma: x".into(), file: String::new(), line: None };
        let unread = Verdict { model: "a/haiku".into(), name: "Haiku".into(), word: Word::Fine, does: String::new(), points: vec![point], read: 2, of: 2, at: now as i64 };
        assert_eq!(was_read(&unread, false, now), "Haiku read it today and found nothing odd, but not all of it was read.");
        let of = |word, at| part(word, at, 2);
        assert_eq!(of(Word::Fine, now), "Haiku read all 2 files today and found nothing odd. That is no proof.");
        assert_eq!(part(Word::Fine, now, 1), "Haiku read 1 of 2 files today and found nothing odd. That is no proof.");
        assert!(of(Word::Fine, now - 9 * 86_400).starts_with("Haiku read all 2 files on "));
        assert_eq!((of(Word::Bad, now).as_str(), of(Word::Careful, now).as_str()), ("Haiku read it today and advises against it.", "Haiku read it today and has something to say."));
    }

    #[test]
    fn a_file_is_shown_where_it_belongs() {
        let shown = |name: &str| Shown::new("x".into(), String::new(), sample::load(name).into(), sample::look(name).into());
        let (one, kit) = (shown("flow-chart"), shown("writing-kit"));
        assert_eq!((one.place("SKILL.md"), one.place("scripts/add.py")), (None, Some(Place::Text("scripts/add.py".into()))));
        assert_eq!(kit.place("skills/draft/SKILL.md"), Some(Place::Part("skill:skills/draft".into())));
        assert!(kit.beside("skills/draft/SKILL.md").iter().all(|f| f.path.starts_with("skills/draft/")) && kit.only().is_none() && one.only().is_some());
        assert_eq!(programs(&one.look), "1 program");
    }

    #[test]
    fn small_words() {
        assert_eq!([unused(lines::BY_ITSELF, 1), unused(lines::BY_ITSELF, 3), unused("a language server", 1), unused("rules for every chat", 2)], ["1 program that would run by itself", "3 programs that would run by themselves", "A language server", "Rules for every chat (2)"]);
        assert!(leaves_open("node ${CLAUDE_PLUGIN_ROOT}/x.js") && leaves_open("$CLAUDE_SKILL_DIR/x") && !leaves_open("costs $5, ${HOME}/x") && !leaves_open("CLAUDE_PLUGIN_ROOT"));
        // Only what Luma itself could have called so is a folder of it.
        assert!(copy_at(&Pack { made: "9f3c0a5e77b1d204".into(), ..Default::default() }).is_some_and(|p| p.ends_with("9f3c0a5e77b1d204")));
        assert!([String::new(), "..".into(), ["..", "x"].join("\\")].into_iter().all(|made| copy_at(&Pack { made, ..Default::default() }).is_none()));
    }
}
