//! The window over the page of an added thing. It shows what a newer version changes, before that is taken, and which programs
//! there are, before chats get them. All of it can be read there.

mod ahead;
mod allow;
mod compare;
mod take;

pub(super) use ahead::{ages, ahead};
pub(super) use allow::{lack_line, lacks};
pub(super) use take::{doubts, how_much};

use super::find::plain_line;
use super::kept::CHANGED;
use super::plain::{self, Mark, commas};
use super::plugin::{called, from_where};
use super::{Kind, Load, Look, Newest, Odd, Pack, Reply, Stuff, Trouble, Via, lines, local, make, names, read};
use crate::Luma;
use crate::dialog::{body, foot};
use crate::look::*;
use ahead::Ahead;
use allow::Allow;
use compare::{Compared, compare};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{Diff, DiffFile, DiffHunkSeparator, DiffParseOptions, DiffState};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use take::Step;

/// So many texts stand there side by side, and so many lines of a list, before the person asks for all.
const SHOWN: usize = 12;
pub(super) const NEWEST: &str = "It is the newest.";
/// Nobody can tell the two apart later.
pub(super) const LOST: &str = "It is not on GitHub any more, or its address belongs to somebody else now. Yours still works.";
pub(super) const MISSING: &str = "This is not there any more.";
const NO_FOLDER: &str = "Its folder is not there any more. Yours still works.";

pub struct Change {
    open: Option<Open>,
    /// The number of the last window. Whatever comes for another one comes too late.
    number: u64,
    /// What was given to a model last, and the thing it is a newer version of. That goes on after the window is closed.
    reads: Option<(String, Arc<Load>)>,
}

struct Open {
    /// The id of the thing.
    pack: String,
    number: u64,
    stage: Stage,
    /// What was opened in it, and how far down stood what lies under it.
    inside: Option<(Inside, Point<Pixels>)>,
    mark: Option<Mark>,
    /// The long texts of which all is shown, and the lists.
    whole: BTreeSet<String>,
    scroll: ScrollHandle,
}

#[derive(Clone, Debug, PartialEq)]
enum Inside {
    /// A text as it is now, by its path.
    Text(String),
    /// What changed in it.
    Lines(String),
}

enum Stage {
    Loads,
    Failed(String, Again),
    New(Box<New>),
    Allow(Box<Allow>),
}

/// What a press on Try again opens, if that can help.
enum Again {
    No,
    Newer,
    /// The programs, for whoever wrote a message with this name.
    Programs(Option<String>),
}

/// A newer version with all that is said about it. It is worked out once, away from the window.
struct New {
    load: Arc<Load>,
    look: Arc<Look>,
    /// Why Luma does not take it. No model gets it then.
    never: Option<String>,
    ahead: Ahead,
    files: BTreeMap<String, Differs>,
    step: Step,
    /// Take it was pressed in this window, so it goes on by itself once a model has read it.
    pressed: bool,
    /// Counts the readings, so that the answer to one that was stopped is known as such.
    turn: u64,
    failed: String,
}

/// What became of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    New,
    Gone,
    Text,
    /// It stays packed, so it is named and its lines are a press away.
    Program,
    Other,
}

struct Differs {
    fate: Fate,
    /// It can be read here.
    opens: bool,
    lines: Lines,
}

enum Lines {
    /// Nothing to compare, and why, if that needs words.
    None(&'static str),
    /// With how long each line is.
    Ready(Vec<DiffFile>, Vec<usize>, Rest),
    Drawn(Entity<DiffState>, Vec<usize>, Rest),
}

/// What follows the lines that are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rest {
    Nothing,
    /// More, for whoever asks for it.
    More,
    /// Too much to draw it at all.
    TooMuch,
}

/// Compares two texts in the form in which they are drawn.
fn compared(old: &str, new: &str, whole: bool) -> Lines {
    match compare(old, new, whole) {
        Compared::Same => Lines::None("Only how its lines end is different."),
        Compared::Alike => Lines::None("Some letters are other ones now, but look the same here."),
        Compared::TooLong => Lines::None("This text is too long to compare."),
        Compared::Patch(patch, long, left) => match DiffFile::parse_with(&patch, DiffParseOptions::new()) {
            Ok(files) => Lines::Ready(files, long, if !left { Rest::Nothing } else if whole { Rest::TooMuch } else { Rest::More }),
            Err(_) => Lines::None("Luma could not compare these."),
        },
    }
}

/// What differs between the files of two versions, by their paths.
fn differs(old: &Load, new: &Load) -> BTreeMap<String, Differs> {
    let paths: BTreeSet<_> = old.files.iter().chain(&new.files).map(|f| &f.path).collect();
    let one = |path: &String| {
        let (was, now) = (old.file(path), new.file(path));
        if was.map(|f| &f.bytes) == now.map(|f| &f.bytes) {
            return None;
        }
        let texts = was.and_then(|f| f.text()).zip(now.and_then(|f| f.text()));
        let fate = match (was, now) {
            (None, _) => Fate::New,
            (_, None) => Fate::Gone,
            (_, Some(file)) if names::stuff(path, &file.bytes) == Stuff::Other => Fate::Program,
            _ if texts.is_some() => Fate::Text,
            _ => Fate::Other,
        };
        let lines = texts.map_or(Lines::None(""), |(was, now)| compared(was, now, false));
        Some((path.clone(), Differs { fate, opens: now.is_some_and(|f| f.text().is_some()), lines }))
    };
    paths.into_iter().filter_map(one).collect()
}

/// Why Luma takes nothing of this version.
fn never(load: &Load, look: &Look) -> Option<String> {
    let stops: Vec<_> = look.odd.iter().filter(|o| o.stop).map(|o| plain_line(&o.words, 400)).collect();
    let why = if stops.is_empty() { make::fits(load).map_err(|why| plain_line(&why.words(), 400)).and_then(|()| lines::usable(look)).err()? } else { stops.join(" ") };
    Some(format!("Luma does not take this version. {why}"))
}

impl New {
    /// Takes long: it looks at each letter of both versions.
    fn of(pack: &Pack, (old, had): (Arc<Load>, Arc<Look>), load: Load) -> Self {
        let look = read::look(&load);
        let ahead = ahead(pack, (&old, &had), (&load, &look));
        Self { never: never(&load, &look), files: differs(&old, &load), ahead, load: load.into(), look: look.into(), step: Step::Ready, pressed: false, turn: 0, failed: String::new() }
    }

    fn of_fate(&self, fate: Fate) -> Vec<(&String, &Differs)> {
        self.files.iter().filter(|(_, d)| d.fate == fate).collect()
    }

    /// Makes what is about to be drawn ready for it. Of many changed texts only the first are, until all are asked for.
    fn draw(&mut self, all: bool, cx: &mut Context<Luma>) {
        let texts = self.files.values_mut().filter(|d| d.fate == Fate::Text).take(if all { usize::MAX } else { SHOWN });
        texts.for_each(|differs| differs.lines.draw(cx));
    }
}

impl Lines {
    fn draw(&mut self, cx: &mut Context<Luma>) {
        if let Self::Ready(files, long, left) = self {
            let state = cx.new(|cx| DiffState::new(std::mem::take(files), cx));
            *self = Self::Drawn(state, std::mem::take(long), *left);
        }
    }
}

/// Why there is no newer version to show.
enum Nothing {
    /// There is none, which is said while the window closes.
    None(&'static str),
    Failed(Trouble),
}

impl Stage {
    /// It is done in a moment, and whoever closes the window would not stop it.
    fn works(&self) -> bool {
        match self {
            Self::New(new) => new.step == Step::Takes,
            Self::Allow(allow) => allow.busy,
            _ => false,
        }
    }
}

impl Change {
    pub fn new(_: &mut Window, _: &mut Context<Luma>) -> Self {
        Self { open: None, number: 0, reads: None }
    }

    /// Another model reads from now on, or none. What the one before could not do is over.
    pub fn reader_picked(&mut self) {
        if let Some(Open { stage: Stage::New(new), .. }) = &mut self.open && matches!(new.step, take::Step::Unread(..) | take::Step::Waits) {
            new.step = take::Step::Ready;
        }
    }

    /// Whether it was open. What was opened in it lies over it, so that goes first.
    pub fn close(&mut self) -> bool {
        match &mut self.open {
            Some(open) if open.inside.is_some() => open.back(),
            Some(open) if open.stage.works() => {}
            _ => return self.open.take().is_some(),
        }
        true
    }

    /// A new one for this thing in the place of one that is there.
    fn begin(&mut self, pack: &str) -> u64 {
        self.number += 1;
        self.open = Some(Open { pack: pack.into(), number: self.number, stage: Stage::Loads, inside: None, mark: None, whole: BTreeSet::new(), scroll: ScrollHandle::new() });
        self.number
    }

    /// That of this number, if it is still there.
    fn now(&mut self, number: u64) -> Option<&mut Open> {
        self.open.as_mut().filter(|open| open.number == number)
    }

    /// The last thing it gave to a model, with the id of the one that is there.
    pub(super) fn reads(&self) -> Option<(&str, &Arc<Load>)> {
        self.reads.as_ref().map(|(id, load)| (id.as_str(), load))
    }
}

impl Open {
    fn enter(&mut self, inside: Inside, line: usize) {
        let under = self.inside.take().map_or(self.scroll.offset(), |(_, at)| at);
        self.inside = Some((inside, under));
        self.scroll.set_offset(Point::default());
        self.mark = (line > 0).then(|| Mark::new(line, &self.scroll));
    }

    fn back(&mut self) {
        if let Some((_, at)) = self.inside.take() {
            self.scroll.set_offset(at);
        }
        self.mark = None;
    }
}

impl Luma {
    /// Changes what the open window shows.
    fn change_turn(&mut self, change: impl FnOnce(&mut Open), cx: &mut Context<Self>) {
        if let Some(open) = &mut self.parts.market.change.open {
            change(open);
            cx.notify();
        }
    }

    /// Opens something inside of the window. The lines of a program are made ready only now, for few look at them.
    fn change_enters(&mut self, inside: Inside, line: usize, cx: &mut Context<Self>) {
        let Some(open) = &mut self.parts.market.change.open else { return };
        if let (Inside::Lines(path), Stage::New(new)) = (&inside, &mut open.stage) && let Some(differs) = new.files.get_mut(path) {
            differs.lines.draw(cx);
        }
        open.enter(inside, line);
        cx.notify();
    }

    /// Opens it for an added thing: what its maker gives out now, or what lies in its folder on this PC.
    pub fn market_change(&mut self, pack: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pack) = self.market_pack(pack).cloned() else { return };
        let number = self.parts.market.change.begin(&pack.id);
        // What was found yesterday need not be the newest any more, and an older one would pass for a stranger's.
        let newest = (pack.via != Via::Pc).then(|| self.market_newest(vec![pack.clone()], cx));
        cx.spawn_in(window, async move |this, cx| {
            let found = Self::change_load(&this, pack, newest, cx).await;
            let _ = this.update_in(cx, |this, window, cx| this.change_loaded(number, found, window, cx));
        })
        .detach();
        cx.notify();
    }

    async fn change_load(this: &WeakEntity<Self>, pack: Pack, newest: Option<Reply<Vec<(String, Newest)>>>, cx: &mut AsyncWindowContext) -> Result<New, Nothing> {
        let failed = |why: &str| Nothing::Failed(Trouble::No(why.into()));
        let ended = |_| Nothing::Failed(Trouble::Ended);
        let old = this.update(cx, |this, cx| this.market_original(&pack.id, false, cx)).map_err(ended)?;
        let old = old.await.map_err(|why| Nothing::Failed(if why == CHANGED { Trouble::No(why) } else { Trouble::Other(why) }))?;
        let load = match newest {
            None => {
                let path = std::path::PathBuf::from(&pack.from.path);
                let load = cx.background_spawn(async move { local::load(&path) }).await.map_err(|why| if why == Trouble::Gone { failed(NO_FOLDER) } else { Nothing::Failed(why) })?;
                if load.commit == pack.commit {
                    return Err(Nothing::None("Nothing changed in its folder."));
                }
                load
            }
            Some(newest) => {
                let said = newest.await;
                let want = this.update(cx, |this, cx| {
                    this.newer_heard_of(&pack.id, said, cx).map_err(Nothing::Failed)?;
                    let pack = this.market_pack(&pack.id).ok_or_else(|| failed(MISSING))?;
                    match () {
                        _ if pack.gone => Err(failed(LOST)),
                        _ if pack.newer.is_empty() => Err(Nothing::None(NEWEST)),
                        _ => Ok(this.newer_want(pack)),
                    }
                });
                Self::newer_load(this, want.map_err(ended)??, old.0.entry.is_some(), cx).await.map_err(Nothing::Failed)?
            }
        };
        // What was chosen meanwhile counts too.
        let pack = this.update(cx, |this, _| this.market_pack(&pack.id).cloned()).ok().flatten().ok_or_else(|| failed(MISSING))?;
        Ok(cx.background_spawn(async move { New::of(&pack, old, load) }).await)
    }

    fn change_loaded(&mut self, number: u64, found: Result<New, Nothing>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.parts.market.change.now(number) else { return };
        match found {
            Ok(mut new) => {
                new.draw(false, cx);
                let load = new.load.clone();
                open.stage = Stage::New(Box::new(new));
                // A model can be at it since the window was open before.
                if self.market_judging(&load) {
                    let model = self.market_reader().unwrap_or_default();
                    self.change_reads_first(number, model, window, cx);
                }
            }
            Err(Nothing::Failed(why)) => open.stage = Stage::Failed(why.words(), if why.again() { Again::Newer } else { Again::No }),
            Err(Nothing::None(words)) => {
                self.parts.market.change.open = None;
                self.say(words, window, cx);
            }
        }
        cx.notify();
    }

    /// Keeps the version that is there, and does not offer this one again.
    fn change_keeps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open { pack, stage: Stage::New(new), .. }) = &self.parts.market.change.open else { return };
        let (id, commit) = (pack.clone(), new.load.commit.clone());
        let kept = self.market_keep(|record| {
            if let Some(pack) = record.packs.iter_mut().find(|p| p.id == id) {
                pack.newer.clear();
                pack.skipped = commit;
            }
        });
        match kept {
            Ok(()) => self.parts.market.change.open = None,
            Err(why) => self.fail(why, window, cx),
        }
        cx.notify();
    }

    /// Shows all changes of a text that was cut.
    fn change_all_lines(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.parts.market.change.open else { return };
        let (id, number) = (open.pack.clone(), open.number);
        let Stage::New(new) = &open.stage else { return };
        let load = new.load.clone();
        let old = self.market_original(&id, false, cx);
        cx.spawn_in(window, async move |this, cx| {
            let file = path.clone();
            let lines = match old.await {
                Err(why) => Err(why),
                Ok((old, _)) => Ok(cx.background_spawn(async move {
                    let text = |load: &Load| load.file(&file).and_then(|f| f.text()).unwrap_or_default().to_string();
                    compared(&text(&old), &text(&load), true)
                }).await),
            };
            let _ = this.update(cx, |this, cx| {
                let Some(Open { stage: Stage::New(new), .. }) = this.parts.market.change.now(number) else { return };
                match (lines, new.files.get_mut(&path)) {
                    (Ok(lines), Some(differs)) => {
                        differs.lines = lines;
                        differs.lines.draw(cx);
                    }
                    (Err(why), _) => new.failed = why,
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn market_change_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.parts.market.change.open.as_ref()?;
        let pack = self.market_pack(&open.pack)?;
        let load = match &open.stage {
            Stage::New(new) => Some((&new.load, &new.look)),
            Stage::Allow(allow) => Some((&allow.load, &allow.look)),
            _ => None,
        };
        if let (Some((inside, _)), Some((load, look))) = (&open.inside, load) {
            return Some(self.change_inside(pack, open, inside, load, look, cx));
        }
        let title = format!("Newer version of {}", called(pack));
        Some(match &open.stage {
            Stage::Loads => {
                let far = self.market_step().map_or("Loading…".into(), |(at, of)| format!("Loading file {at} of {of}"));
                self.modal(760., title, from_where(pack), body("change-body").child(small().child(far)), foot().justify_end().child(self.cancel("Cancel", cx)), cx)
            }
            Stage::Failed(why, again) => {
                let try_again = || button("change-reload", "Try again").primary();
                let id = pack.id.clone();
                let again = match again {
                    Again::No => None,
                    Again::Newer => Some(try_again().on_click(cx.listener(move |this, _, window, cx| this.market_change(&id, window, cx)))),
                    Again::Programs(name) => {
                        let name = name.clone();
                        Some(try_again().on_click(cx.listener(move |this, _, window, cx| this.market_change_allow(&id, name.clone(), window, cx))))
                    }
                };
                let words = div().text_color(rgb(SOFT)).child(plain_line(why, 600));
                self.modal(760., plain_line(&pack.title, 80), from_where(pack), body("change-body").child(words), foot().justify_end().child(self.cancel("Close", cx)).children(again), cx)
            }
            Stage::New(new) => {
                let lines = body("change-body").track_scroll(&open.scroll).children(self.change_page(open, new, cx));
                self.modal(760., title, from_where(pack), lines, self.change_foot(new, cx), cx)
            }
            Stage::Allow(allow) => self.change_allow_form(pack, open, allow, cx),
        })
    }

    /// One text of it, or what changed in one.
    fn change_inside(&self, pack: &Pack, open: &Open, inside: &Inside, load: &Load, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let (path, shown) = match (inside, &open.stage) {
            (Inside::Lines(path), Stage::New(new)) => (path, new.files.get(path).map(|differs| self.change_lines(path, differs, cx))),
            (Inside::Text(path) | Inside::Lines(path), _) => {
                let out = look.parts.iter().find(|p| p.file == *path && !matches!(p.kind, Kind::Server(_) | Kind::Unused(_))).map(|p| p.dropped.as_slice()).unwrap_or_default();
                let words = load.file(path).and_then(|f| f.text()).unwrap_or_default();
                let name = path.clone();
                let more = move |this: &mut Luma, _: &mut Window, cx: &mut Context<Luma>| this.change_turn(|open| { open.whole.insert(name.clone()); }, cx);
                let text = plain::text("change-text", words, out, open.mark.as_ref(), open.whole.contains(path), more, cx);
                (path, Some(div().flex_none().child(text).into_any_element()))
            }
        };
        let back = Button::new("change-back").outline().small().icon(IconName::ArrowLeft).label("Back").on_click(cx.listener(|this, _, _, cx| this.change_turn(Open::back, cx)));
        self.modal(760., plain_line(path, 120), plain_line(&pack.title, 80), body("change-inside").track_scroll(&open.scroll).children(shown), foot().child(back), cx)
    }

    /// First what gets less and what is new, then the texts, and at the end what is only named.
    fn change_page(&self, open: &Open, new: &New, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let show = |odd: &Odd, cx: &mut Context<Self>| {
            let (file, line) = (odd.file.clone(), odd.line);
            // Nothing opens that is no text.
            let odd = Odd { file: if new.load.file(&file).is_some_and(|f| f.text().is_some()) { file.clone() } else { String::new() }, ..odd.clone() };
            lines::odd_line(&odd, move |this, _, cx| this.change_enters(Inside::Text(file.clone()), line, cx), cx)
        };
        let first: Vec<_> = match &new.never {
            Some(why) => {
                let place = new.look.odd.iter().find(|o| o.stop).cloned().unwrap_or_default();
                vec![show(&Odd { stop: true, words: why.clone(), ..place }, cx)]
            }
            None => new.ahead.lines.iter().map(|odd| show(odd, cx)).collect(),
        };
        let mut all = vec![];
        if !first.is_empty() {
            all.push(col().flex_none().gap_1().children(first).into_any_element());
        }
        let texts = new.of_fate(Fate::Text);
        let most = if open.whole.contains("texts") { texts.len() } else { SHOWN };
        all.extend(texts.iter().take(most).map(|(path, differs)| {
            col().flex_none().gap_1().child(small().truncate().font_weight(FontWeight::SEMIBOLD).child(plain_line(path.trim_start_matches("../"), 200))).child(self.change_lines(path, differs, cx)).into_any_element()
        }));
        if texts.len() > most {
            let name = format!("Show all {} changed texts", commas(texts.len()));
            all.push(div().flex().child(button("change-all-texts", name).outline().on_click(cx.listener(|this, _, _, cx| this.change_turn_all(cx)))).into_any_element());
        }
        let kinds = [(Fate::New, "New files"), (Fate::Program, "Changed programs"), (Fate::Other, "Other files that changed"), (Fate::Gone, "Gone")];
        all.extend(kinds.into_iter().filter_map(|(fate, title)| self.change_group(open, title, new.of_fate(fate), cx)));
        if new.files.is_empty() {
            all.push(small().child("None of its files is different.").into_any_element());
        }
        all
    }

    fn change_turn_all(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.parts.market.change.open {
            open.whole.insert("texts".into());
            if let Stage::New(new) = &mut open.stage {
                new.draw(true, cx);
            }
            cx.notify();
        }
    }

    /// Files that stand there by their names, those that can be read with a way to do so.
    fn change_group(&self, open: &Open, title: &'static str, files: Vec<(&String, &Differs)>, cx: &mut Context<Self>) -> Option<AnyElement> {
        if files.is_empty() {
            return None;
        }
        let most = if open.whole.contains(title) { files.len() } else { SHOWN };
        let rows: Vec<_> = files.iter().take(most).map(|(path, differs)| {
            let opens = differs.opens.then(|| if differs.fate == Fate::Program { Inside::Lines(path.to_string()) } else { Inside::Text(path.to_string()) });
            self.change_line(title, path, String::new(), opens, cx)
        }).collect();
        let rest = (files.len() > most).then(|| {
            let all = move |this: &mut Luma, _: &ClickEvent, _: &mut Window, cx: &mut Context<Luma>| this.change_turn(|open| { open.whole.insert(title.into()); }, cx);
            div().flex().px(px(9.)).pt_1().child(button(SharedString::from(format!("change-all-{title}")), format!("Show all {}", commas(files.len()))).outline().on_click(cx.listener(all)))
        });
        let title = small().px(px(9.)).font_weight(FontWeight::SEMIBOLD).child(title);
        Some(col().flex_none().mx(px(-9.)).child(title).children(rows).children(rest).into_any_element())
    }

    /// The name of a file with what stands at its end. A press opens it, if there is something to read.
    fn change_line(&self, group: &str, path: &str, end: String, opens: Option<Inside>, cx: &mut Context<Self>) -> AnyElement {
        let name = plain_line(path.trim_start_matches("../"), 200);
        let inside = row().gap_2().child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(rgb(SOFT)).child(name.clone())).children((!end.is_empty()).then(|| small().flex_none().child(end.clone())));
        let Some(inside_it) = opens else { return div().flex_none().px(px(9.)).py(px(5.)).child(inside).into_any_element() };
        keyed(entry(SharedString::from(format!("change-{group}-{path}")), false))
            .aria_label(super::find::spoken(&[&name, &end]))
            .py(px(5.))
            .child(inside.child(Icon::new(IconName::ChevronRight).xsmall().text_color(rgb(DIM))))
            .on_click(cx.listener(move |this, _, _, cx| this.change_enters(inside_it.clone(), 0, cx)))
            .into_any_element()
    }

    /// The lines that went and came.
    fn change_lines(&self, path: &str, differs: &Differs, cx: &mut Context<Self>) -> AnyElement {
        let name = path.to_string();
        let read = |words: &'static str| {
            let to = name.clone();
            button(SharedString::from(format!("change-read-{path}")), words).outline().on_click(cx.listener(move |this, _, _, cx| this.change_enters(Inside::Text(to.clone()), 0, cx)))
        };
        match &differs.lines {
            Lines::Drawn(state, long, rest) => {
                let room = Room::now();
                // A line that is wider than the box takes several. In front of it stand its numbers.
                let wide = (((room.window - if room.tight() { 20. } else { 48. }).min(760.) - 115.) / 5.9).max(20.) as usize;
                let rows: usize = long.iter().map(|n| n.div_ceil(wide).max(1)).sum();
                let high = (18. + 16. * rows as f32).min((room.high - 260.).clamp(140., 420.));
                let diff = Diff::new(state).header_visible(false).hunk_separator(DiffHunkSeparator::Simple).soft_wrap(true).size_full();
                let path = path.to_string();
                let rest = match rest {
                    Rest::Nothing => None,
                    Rest::More => Some(button(SharedString::from(format!("change-rest-{path}")), "Show the rest").outline().on_click(cx.listener(move |this, _, window, cx| this.change_all_lines(path.clone(), window, cx))).into_any_element()),
                    Rest::TooMuch => Some(small().child("What follows is too long to be compared here.").into_any_element()),
                };
                let rest = rest.map(|rest| div().flex().pt_1().child(rest));
                col().flex_none().child(div().h(px(high)).flex_none().rounded(px(6.)).overflow_hidden().border_1().border_color(rgb(LINE)).bg(rgb(INSET)).child(diff)).children(rest).into_any_element()
            }
            Lines::None(why) => row().flex_none().flex_wrap().gap_2().child(small().child(*why)).children(differs.opens.then(|| read("Read it as it is now"))).into_any_element(),
            Lines::Ready(..) => div().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Fate, Lines, New, SHOWN, differs, never};
    use crate::market::{File, Load, Odd, read, sample};
    use std::sync::Arc;

    fn new(name: &str) -> New {
        let (old, new) = (sample::load(name), sample::newer(name));
        let had = read::look(&old);
        New::of(&sample::pack("x", &old, &had), (Arc::new(old), Arc::new(had)), new)
    }

    fn with(load: &Load, files: &[(&str, &[u8])]) -> Load {
        let mut load = load.clone();
        for (path, bytes) in files {
            load.files.retain(|f| f.path != *path);
            load.files.push(File { path: path.to_string(), bytes: bytes.to_vec().into() });
        }
        load
    }

    #[test]
    fn each_file_goes_where_it_belongs() {
        let picture = |dot: u8| [&b"\x89PNG\r\n\x1a\n\0\0\0\x01IDAT"[..], &[dot], b"\0\0\0\0\0\0\0\0IEND\0\0\0\0"].concat();
        let base = with(&Load::default(), &[("SKILL.md", b"a\n"), ("run.py", b"x = 1\n"), ("old.md", b"old"), ("same.md", b"same"), ("pic.png", &picture(1)), ("tool.exe", b"\xff\xfe\x00")]);
        let mut next = with(&base, &[("SKILL.md", b"b\n"), ("run.py", b"x = 2\n"), ("new.md", b"new"), ("pic.png", &picture(2)), ("tool.exe", b"\xff\xfe\x01")]);
        next.files.retain(|f| f.path != "old.md");
        let all = differs(&base, &next);
        let of = |path: &str| all.get(path).map(|d| (d.fate, d.opens, matches!(d.lines, Lines::Ready(..))));
        assert_eq!(of("SKILL.md"), Some((Fate::Text, true, true)));
        assert_eq!(of("run.py"), Some((Fate::Program, true, true)));
        assert_eq!(of("tool.exe"), Some((Fate::Program, false, false)));
        assert_eq!(of("pic.png"), Some((Fate::Other, false, false)));
        assert_eq!((of("new.md"), of("old.md")), (Some((Fate::New, true, false)), Some((Fate::Gone, false, false))));
        assert_eq!(of("same.md"), None);
        assert!(differs(&base, &base).is_empty());
    }

    #[test]
    fn a_stop_is_said_and_nothing_else_is_offered() {
        assert!(new("letter").never.is_none() && new("writing-kit").never.is_none());
        let load = sample::load("hidden");
        let look = read::look(&load);
        assert!(never(&load, &look).is_some_and(|why| why.starts_with("Luma does not take this version. ") && look.odd.iter().any(|o| o.stop && why.contains(&o.words))));
        // Nothing in it can be used, or Windows cannot have one of its names.
        let mut empty = read::look(&sample::load("minutes"));
        empty.parts.clear();
        assert!(never(&sample::load("minutes"), &empty).is_some());
        let bad = with(&sample::load("minutes"), &[("con.md", b"x")]);
        assert!(never(&bad, &read::look(&sample::load("minutes"))).is_some_and(|why| why.contains("con.md")));
        // Two stops are both named.
        let mut look = look;
        look.odd.push(Odd { stop: true, words: "Another one.".into(), ..Default::default() });
        assert!(never(&load, &look).is_some_and(|why| why.ends_with("Another one.")));
    }

    #[test]
    fn the_samples_show_what_changed() {
        let letter = new("letter");
        assert!(letter.of_fate(Fate::Text).iter().any(|(path, _)| *path == "SKILL.md") && letter.of_fate(Fate::Text).len() < SHOWN);
        assert_eq!(new("flow-chart").of_fate(Fate::Program).iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(), ["scripts/add.py"]);
    }
}
