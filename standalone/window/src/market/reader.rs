//! The reader. It is also the question whether to add a thing: what a dialog would ask stands on the page beside the button,
//! and all that a model would read can be read here first.

mod add;

pub(super) use add::Busy;

use super::find::{Loaded, plain_line, spoken};
use super::plain::{self, Mark};
use super::{File, Kind, License, Load, Look, Odd, Opened, Pack, Part, Pick, Source, Stuff, Tab, Via, Want, What, lines, names, picks, read, servers};
use crate::Luma;
use crate::bringin::size;
use crate::chat::pictures::to_see;
use crate::look::*;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::BTreeSet;
use std::sync::Arc;

/// So many lines of a group stand there before the person asks for all.
const SHOWN: usize = 12;

/// What is open in it.
pub struct Seen {
    want: Want,
    title: String,
    line: String,
    number: u64,
    pub(super) load: Loaded<Whole>,
    /// What was opened inside of it, the last one on top, and how far down stood what lies under it.
    trail: Vec<(View, Point<Pixels>)>,
    mark: Option<Mark>,
    /// The long texts of which all is shown, and the groups.
    whole: BTreeSet<String>,
    scroll: ScrollHandle,
    /// What it became just now. Once the person chose something for it, it is not the same any more.
    added: Option<Pack>,
    failed: String,
    /// It came from Yours, so the way back leads there.
    yours: bool,
}

/// What of a thing is shown when it is not the thing itself.
#[derive(Clone, Debug, PartialEq)]
enum View {
    Files,
    /// A part of a plugin, by its key.
    Part(String),
    Text(String),
}

/// Luma's own pick that this is. Nobody at Luma read any other version, so one of those counts as a stranger's.
fn picked(load: &Load) -> Option<&'static Pick> {
    picks::pick(&load.from).filter(|pick| pick.commit == load.commit)
}

/// A picture of a thing, to look at.
pub(super) fn drawn(file: &File) -> Option<Arc<Image>> {
    (file.text().is_none() && names::stuff(&file.path, &file.bytes) == Stuff::Picture).then(|| to_see(&file.bytes))?
}

/// The same as it stands on a page.
pub(super) fn picture(picture: Arc<Image>) -> AnyElement {
    div().flex().flex_none().child(img(picture).max_w_full().max_h(px(480.)).object_fit(ObjectFit::ScaleDown)).into_any_element()
}

/// Whether a model comes to a text of a thing by itself. The card of a plugin, and what people read about a thing, it only
/// opens if one of the texts names it.
fn comes_to(load: &Load, look: &Look, path: &str) -> bool {
    const ABOUT: [&str; 8] = ["readme", "license", "licence", "notice", "copying", "changelog", "contributing", "authors"];
    let name = names::last(path).to_lowercase();
    let about = path == ".claude-plugin/plugin.json" || ABOUT.contains(&name.split('.').next().unwrap_or_default());
    let texts = look.parts.iter().filter(|p| p.file != path && matches!(p.kind, Kind::Skill | Kind::Command | Kind::Agent { .. }));
    !about || texts.filter_map(|p| load.file(&p.file)?.text()).any(|text| text.to_lowercase().contains(&name))
}

/// A loaded thing with all that is said about it. It is worked out once, for the bytes of each file are looked at.
pub struct Whole {
    load: Arc<Load>,
    look: Arc<Look>,
    facts: Vec<(&'static str, String, bool)>,
    files: Vec<Held>,
}

/// One file of it.
struct Held {
    path: String,
    /// What stands beside its name.
    about: String,
    /// It can be shown here.
    opens: bool,
    /// A model can read it as it is, and comes to it.
    text: bool,
    packed: bool,
    picture: Option<Arc<Image>>,
}

impl Whole {
    fn new(load: Load) -> Self {
        let look = read::look(&load);
        let held = load.files.iter().map(|file| {
            let packed = look.packed.contains(&file.path);
            // A drawing consists of letters as well.
            let text = file.text().filter(|_| !packed);
            let about = match text {
                _ if packed => "Packed".into(),
                Some(text) => lines::some(text.chars().count(), "letter"),
                None => size(file.bytes.len() as u64),
            };
            let picture = drawn(file);
            Held { path: file.path.clone(), about, opens: file.text().is_some() || picture.is_some(), text: text.is_some() && comes_to(&load, &look, &file.path), packed, picture }
        });
        let left = load.left.iter().map(|(path, _)| Held { path: path.clone(), about: "Not loaded".into(), opens: false, text: false, packed: false, picture: None });
        Self { files: held.chain(left).collect(), facts: lines::facts(&load, &look), load: load.into(), look: look.into() }
    }

    fn part(&self, key: &str) -> Option<&Part> {
        self.look.parts.iter().find(|p| p.key == key)
    }

    /// The part that is all there is. A plugin has none.
    fn only(&self) -> Option<&Part> {
        self.look.parts.first().filter(|_| self.load.what == What::Skill)
    }

    fn held(&self, path: &str) -> Option<&Held> {
        self.files.iter().find(|f| f.path == path)
    }

    /// Whether this file can be opened here.
    fn opens(&self, path: &str) -> bool {
        self.held(path).is_some_and(|f| f.opens)
    }

    /// The other texts in the folder of this one. Its text can send the model to them. What Luma laid beside a thing itself,
    /// such as the license of the whole repository, no chat gets.
    fn beside(&self, file: &str) -> Vec<&Held> {
        let inside = file.rfind('/').map_or("", |at| &file[..=at]);
        self.files.iter().filter(|f| f.text && f.path != file && f.path.starts_with(inside) && !f.path.starts_with("../")).collect()
    }

    /// The texts of a plugin that are none of its parts. Those in the folder of a skill stand on the page of that one.
    fn loose(&self) -> Vec<&Held> {
        let of = |part: &Part, path: &str| path == part.file || part.kind == Kind::Skill && part.file.rfind('/').is_some_and(|at| path.starts_with(&part.file[..=at]));
        self.files.iter().filter(|f| f.text && !f.path.starts_with("../") && !self.look.parts.iter().any(|part| of(part, &f.path))).collect()
    }

    /// What is odd and does not stand under From already.
    fn odd(&self) -> impl Iterator<Item = &Odd> {
        let from = self.facts.iter().find(|(name, ..)| *name == "From").map_or("", |(_, words, _)| words);
        self.look.odd.iter().filter(move |odd| !odd.file.is_empty() || !from.ends_with(&odd.words))
    }

    /// What it does, and whether these are Luma's own words.
    fn about(&self, row: &str) -> (String, bool) {
        if let Some(pick) = picked(&self.load) {
            return (pick.about.clone(), true);
        }
        let card = || serde_json::from_str::<serde_json::Value>(self.load.file(".claude-plugin/plugin.json")?.text()?).ok();
        let said = |v: &serde_json::Value| v["description"].as_str().map(String::from);
        let line = match self.only() {
            Some(part) => part.line.clone(),
            None => self.load.entry.as_ref().and_then(said).or_else(|| said(&card()?)).unwrap_or_else(|| row.into()),
        };
        (line, false)
    }

    /// Where a place can be shown: what to open for it. None: on the page of the thing itself.
    fn place(&self, file: &str) -> Option<View> {
        match self.look.parts.iter().find(|p| p.file == file && matches!(p.kind, Kind::Skill | Kind::Command | Kind::Agent { .. })) {
            _ if !self.opens(file) => Some(View::Files),
            Some(_) if self.load.what == What::Skill => None,
            Some(part) => Some(View::Part(part.key.clone())),
            None => Some(View::Text(file.into())),
        }
    }
}

/// A line of a group of a plugin's parts.
struct Inside {
    title: String,
    line: String,
    end: String,
    opens: Option<View>,
}

/// With a big letter at its start.
fn upper(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The parts of a plugin in groups, each with its lines, or with a sentence in place of them.
fn groups(whole: &Whole) -> Vec<(&'static str, Result<Vec<Inside>, String>)> {
    let of = |which: fn(&Kind) -> bool| whole.look.parts.iter().filter(move |p| which(&p.kind));
    let text = |p: &Part| Inside { title: p.name.clone(), line: p.line.clone(), end: String::new(), opens: Some(View::Part(p.key.clone())) };
    let to = |file: &str| whole.opens(file).then(|| View::Text(file.into()));
    let packed = whole.look.packed.iter().map(|path| Inside { title: path.clone(), line: String::new(), end: "Packed".into(), opens: to(path) });
    let server = |p: &Part| {
        let line = match &p.kind {
            Kind::Server(server) => server.wrong.clone().unwrap_or_else(|| match &server.reach {
                super::Reach::Web { url, .. } => url.clone(),
                super::Reach::Here { command, .. } => format!("Runs {command} on this PC"),
            }),
            _ => String::new(),
        };
        Inside { title: p.name.clone(), line, end: String::new(), opens: to(&p.file) }
    };
    // Its own name says nothing to somebody who writes no plugins.
    let unused = |p: &Part| Inside { title: if let Kind::Unused(what) = p.kind { upper(what) } else { p.name.clone() }, line: p.file.clone(), end: String::new(), opens: to(&p.file) };
    let of_servers = |k: &Kind| matches!(k, Kind::Server(_));
    let servers = if servers::ON { Ok(of(of_servers).map(server).collect()) } else { Err(format!("{}, not used in Luma yet", lines::some(of(of_servers).count(), "server"))) };
    let all = [
        ("Skills", Ok(of(|k| matches!(k, Kind::Skill)).map(text).collect::<Vec<_>>())),
        ("Commands", Ok(of(|k| matches!(k, Kind::Command)).map(text).collect())),
        ("Helpers", Ok(of(|k| matches!(k, Kind::Agent { .. })).map(text).collect())),
        ("Programs", Ok(packed.collect())),
        ("Servers", servers),
        ("Not used", Ok(of(|k| matches!(k, Kind::Unused(_))).map(unused).collect())),
    ];
    let there = |(name, lines): &(&str, Result<Vec<Inside>, String>)| if *name == "Servers" { of(of_servers).next().is_some() } else { lines.as_ref().is_ok_and(|l| !l.is_empty()) };
    all.into_iter().filter(there).collect()
}

/// A name that cannot change where an address leads.
fn plain_part(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".." && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// The page of `owner/name` at a site, if it is made of plain names.
fn at_site(site: &str, repo: &str) -> Option<String> {
    let (owner, name) = repo.split_once('/')?;
    (plain_part(owner) && plain_part(name)).then(|| format!("https://{site}/{owner}/{name}"))
}

/// Where the thing lies at GitHub, in the version that was loaded. The parts of its path are a stranger's.
fn on_github(from: &Source, commit: &str) -> Option<String> {
    let page = at_site("github.com", &from.repo)?;
    let parts: Vec<_> = from.path.split('/').filter(|p| !p.is_empty()).collect();
    match () {
        _ if !plain_part(commit) => Some(page),
        // A browser would fold these away, and lead to another place.
        _ if parts.is_empty() || parts.iter().any(|p| matches!(*p, "." | "..")) => Some(format!("{page}/tree/{commit}")),
        _ => Some(format!("{page}/tree/{commit}/{}", parts.into_iter().map(written).collect::<Vec<_>>().join("/"))),
    }
}

/// Its page at skills.sh.
fn on_skills_sh(repo: &str, skill: &str) -> Option<String> {
    at_site("skills.sh", repo).filter(|_| plain_part(skill)).map(|page| format!("{page}/{skill}"))
}

/// A part of an address as it is written there.
fn written(part: &str) -> String {
    part.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// An example as somebody would read it. One that ends with `@` leads to the list of files.
fn shown(example: &str) -> String {
    example.strip_suffix('@').map_or_else(|| example.into(), |start| format!("{}…", start.trim_end()))
}

impl Seen {
    fn new(want: Want, title: String, line: String, number: u64) -> Self {
        Self { want, title, line, number, load: Loaded::Loads, trail: vec![], mark: None, whole: BTreeSet::new(), scroll: ScrollHandle::new(), added: None, failed: String::new(), yours: false }
    }

    /// Whether this row led to it.
    pub(super) fn shows(&self, want: &Want) -> bool {
        (&self.want.repo, &self.want.path, &self.want.skill) == (&want.repo, &want.path, &want.skill)
    }

    /// Whether the answer to the wish of this number is still waited for.
    fn waits(&self, number: u64) -> bool {
        self.number == number && self.load.loads()
    }

    fn open(&mut self, view: View) {
        self.trail.push((view, self.scroll.offset()));
        self.mark = None;
        self.scroll.set_offset(Point::default());
    }

    /// Closes what was opened last inside of it, and says whether there was something.
    fn back(&mut self) -> bool {
        let Some((_, at)) = self.trail.pop() else { return false };
        self.mark = None;
        self.scroll.set_offset(at);
        true
    }

    /// Opens the place that somebody points at. Line 0 is the whole file.
    fn point(&mut self, file: &str, line: usize) {
        let Some(whole) = self.load.there() else { return };
        let view = whole.place(file);
        self.trail.clear();
        // On the page of the thing itself its text stands far below.
        let line = if view.is_none() { line.max(1) } else { line };
        view.into_iter().for_each(|view| self.open(view));
        self.mark = (line > 0).then(|| Mark::new(line, &self.scroll));
    }
}

fn title(words: impl Into<SharedString>) -> Div {
    small().flex_none().pt_2().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(words.into())
}

/// A line of what is said about a thing: what it is about, and the words.
fn fact(name: &'static str, words: impl IntoElement) -> Div {
    div().flex().flex_none().gap_3().child(small().flex_none().w(px(76.)).pt(px(1.)).child(name)).child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgb(SOFT)).child(words))
}

impl Luma {
    /// Loads what lies there and shows it. Its title and line stand there at once.
    pub(super) fn market_look_at(&mut self, want: Want, title: String, line: String, window: &mut Window, cx: &mut Context<Self>) {
        let find = &mut self.parts.market.find;
        let number = find.number();
        find.seen = Some(Seen::new(want.clone(), title, line, number));
        let opened = self.market_open(&want, cx);
        cx.spawn_in(window, async move |this, cx| {
            let found = match opened.await {
                Ok(Opened::One(load)) => Ok(cx.background_spawn(async move { Whole::new(*load) }).await),
                Ok(Opened::Many(rows)) => {
                    let _ = this.update_in(cx, |this, window, cx| if this.parts.market.find.seen.as_ref().is_some_and(|s| s.waits(number)) { this.market_several(want.repo, rows, window, cx) });
                    return;
                }
                Err(why) => Err(why),
            };
            let _ = this.update(cx, |this, cx| this.reader_loaded(number, found.map_or_else(Loaded::Failed, Loaded::There), cx));
        })
        .detach();
        cx.notify();
    }

    /// The same for something of this PC, which is there already.
    pub(super) fn market_look_here(&mut self, load: Load, cx: &mut Context<Self>) {
        let find = &mut self.parts.market.find;
        let number = find.number();
        let want = Want { path: Some(load.from.path.clone()), what: Some(load.what), via: Via::Pc, title: load.title.clone(), ..Default::default() };
        find.seen = Some(Seen { yours: true, ..Seen::new(want, load.title.clone(), String::new(), number) });
        let whole = cx.background_spawn(async move { Whole::new(load) });
        cx.spawn(async move |this, cx| {
            let whole = whole.await;
            let _ = this.update(cx, |this, cx| this.reader_loaded(number, Loaded::There(whole), cx));
        })
        .detach();
        cx.notify();
    }

    fn reader_loaded(&mut self, number: u64, load: Loaded<Whole>, cx: &mut Context<Self>) {
        if let Some(seen) = self.parts.market.find.seen.as_mut().filter(|s| s.waits(number)) {
            seen.load = load;
            cx.notify();
        }
    }

    /// Changes what the reader shows.
    fn reader_turn(&mut self, change: impl FnOnce(&mut Seen), cx: &mut Context<Self>) {
        if let Some(seen) = &mut self.parts.market.find.seen {
            change(seen);
            cx.notify();
        }
    }

    /// Escape goes back too where the reader has taken the place of the list. Says whether there was something to leave.
    pub fn market_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let covers = self.market_finds() && self.parts.market.find.seen.is_some() && Room::now().stacked();
        if covers {
            self.reader_back_out(window, cx);
        }
        covers
    }

    /// One step back: to what lies under it, to Yours, or to the list.
    fn reader_back_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(seen) = &mut self.parts.market.find.seen else { return };
        if !seen.back() {
            let (yours, loads) = (seen.yours, seen.load.loads());
            if loads {
                self.market_lets_go();
            }
            self.parts.market.find.seen = None;
            if yours {
                self.market_go(Tab::Yours, window, cx);
            }
        }
        cx.notify();
    }

    /// Opens the page of an added thing.
    pub(super) fn market_in_yours(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.market.open = Some(id);
        self.market_go(Tab::Yours, window, cx);
    }

    pub(super) fn market_read(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(seen) = &self.parts.market.find.seen else {
            return reader().items_center().justify_center().p_6().child(small().text_center().max_w(px(420.)).child("Pick something on the left. You can read all of it before you add it.")).into_any_element();
        };
        let view = seen.trail.last().map(|(view, _)| view);
        let (parts, foot): (Vec<AnyElement>, _) = match &seen.load {
            Loaded::Loads => {
                let far = self.market_step().map_or("Loading…".into(), |(at, of)| format!("Loading file {at} of {of}"));
                let line = (!seen.line.is_empty()).then(|| div().flex_none().text_color(rgb(SOFT)).child(plain_line(&seen.line, 600)).into_any_element());
                (line.into_iter().chain([small().child(far).into_any_element()]).collect(), None)
            }
            Loaded::Failed(why) => {
                let (want, title, line) = (seen.want.clone(), seen.title.clone(), seen.line.clone());
                let again = why.again().then(|| button("find-reload", "Try again").outline().on_click(cx.listener(move |this, _, window, cx| this.market_look_at(want.clone(), title.clone(), line.clone(), window, cx))));
                let from = Source { repo: seen.want.repo.clone(), path: seen.want.path.clone().unwrap_or_default() };
                let github = on_github(&from, seen.want.commit.as_deref().unwrap_or_default()).filter(|_| !why.again());
                let github = github.map(|url| button("find-failed-github", "Open on GitHub").ghost().on_click(cx.listener(move |this, _, window, cx| this.open_link(&url, window, cx))));
                (vec![div().flex_none().text_color(rgb(SOFT)).child(why.told()).into_any_element(), div().flex().flex_none().children(again).children(github).into_any_element()], None)
            }
            Loaded::There(whole) => {
                let parts = match view {
                    None => self.reader_page(seen, whole, cx),
                    Some(View::Files) => vec![self.reader_files(seen, whole, cx)],
                    Some(View::Part(key)) => self.reader_part(seen, whole, key, cx),
                    Some(View::Text(file)) => self.reader_text(seen, whole, file, cx),
                };
                (parts, Some(self.reader_foot(seen, whole, cx)))
            }
        };
        let page = col().id("find-text").track_scroll(&seen.scroll).flex_1().min_h_0().overflow_y_scroll().px_4().py_3().gap_2().children(parts);
        reader().child(self.reader_head(seen, view, cx)).child(page).children(foot).into_any_element()
    }

    fn reader_head(&self, seen: &Seen, view: Option<&View>, cx: &mut Context<Self>) -> Div {
        let whole = seen.load.there();
        let name = plain_line(whole.map_or(&seen.title, |w| &w.load.title), 80);
        let (main, more) = match view {
            Some(View::Files) => ("Its files".into(), name),
            Some(View::Part(key)) => (whole.and_then(|w| w.part(key)).map(|p| plain_line(&p.name, 80)).unwrap_or_default(), name),
            Some(View::Text(file)) => (plain_line(file, 120), name),
            // The same words twice say less than where it is from.
            None => {
                let own = whole.map(|w| &w.load.name).filter(|own| plain_line(own, 80) != name);
                let more = plain_line(own.unwrap_or(&seen.want.repo), 80);
                (name, more)
            }
        };
        let back = (Room::now().stacked() || view.is_some() || seen.yours).then(|| {
            let words = match () {
                _ if view.is_some() => "Back",
                _ if seen.yours => "Back to Yours",
                _ => "Back to the list",
            };
            Button::new("find-close").ghost().small().icon(IconName::ArrowLeft).tooltip(words).accessibility_label(words).on_click(cx.listener(|this, _, window, cx| this.reader_back_out(window, cx)))
        });
        row().flex_none().gap_2().px_4().py(px(10.)).border_b_1().border_color(rgb(LINE)).children(back).child(div().flex_1().min_w_0().child(pair(main, more)))
    }

    /// The thing itself: what is said about it, what is odd, and its text or its parts. The facts are always the second one of
    /// these, for the line in the foot leads there, and who made it can be odd too.
    fn reader_page(&self, seen: &Seen, whole: &Whole, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (about, ours) = whole.about(&seen.line);
        let about = plain_line(&about, 1_200);
        let about = (!about.is_empty()).then(|| div().flex_none().pb_1().text_color(rgb(SOFT)).child(if ours { about } else { format!("Its maker says: {about}") }));
        let example = picked(&whole.load).map(|p| shown(&p.example)).filter(|e| !e.is_empty()).map(|e| fact("Try it with", div().child(e)));
        let facts = whole.facts.iter().map(|(name, words, amber)| {
            let opens = match (*name, &whole.load.license) {
                ("Comes with", _) => Some(View::Files),
                ("License", License::Own(path)) if whole.opens(path) => Some(View::Text(path.clone())),
                _ => None,
            };
            let color = rgb(if *amber { WAIT } else { SOFT });
            let said = plain_line(words, 600);
            fact(name, match opens {
                None => div().text_color(color).child(said).into_any_element(),
                Some(view) => div().flex().child(keyed(row().id(SharedString::from(format!("find-fact-{name}"))))
                    .test_support()
                    .aria_label(format!("{name}: {said}"))
                    .min_w_0()
                    .gap_1()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_color(color)
                    .hover(|d| d.text_color(rgb(TEXT)))
                    .child(div().min_w_0().child(said))
                    .child(Icon::new(IconName::ChevronRight).xsmall().text_color(rgb(DIM)))
                    .on_click(cx.listener(move |this, _, _, cx| this.reader_turn(|seen| seen.open(view.clone()), cx)))).into_any_element(),
            })
        });
        let top = col().flex_none().gap_2().children(about).children(example);
        let facts = col().flex_none().gap_2().children(facts);
        let odd: Vec<_> = whole.odd().map(|odd| self.reader_odd(odd, cx)).collect();
        // The rules found nothing, but a model may have. What it said waits behind Add.
        let clean = (whole.look.odd.is_empty() && !self.market_judged(&whole.load).is_some_and(add::doubts)).then(|| small().child("Nothing suspicious found. That is no proof."));
        let mut all = vec![top.into_any_element(), facts.into_any_element(), col().flex_none().gap_1().children(odd).children(clean).into_any_element()];
        match whole.only() {
            Some(part) => all.extend(self.reader_text(seen, whole, &part.file, cx)),
            None => {
                all.extend(groups(whole).into_iter().map(|(name, lines)| self.reader_group(seen, name, lines, cx)));
                all.extend(self.reader_more(seen, "loose", whole.loose(), cx));
            }
        }
        all
    }

    fn reader_odd(&self, odd: &Odd, cx: &mut Context<Self>) -> Div {
        let (file, line) = (odd.file.clone(), odd.line);
        let odd = Odd { words: plain_line(&odd.words, 400), ..odd.clone() };
        lines::odd_line(&odd, move |this, _, cx| this.reader_turn(|seen| seen.point(&file, line), cx), cx)
    }

    /// A part of a plugin.
    fn reader_part(&self, seen: &Seen, whole: &Whole, key: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(part) = whole.part(key) else { return vec![] };
        let line = plain_line(&part.line, 1_200);
        let about = (!line.is_empty()).then(|| div().flex_none().text_color(rgb(SOFT)).child(format!("Its maker says: {line}")).into_any_element());
        let helpers: Vec<_> = part.needs.iter().map(|key| plain_line(whole.part(key).map_or(key, |p| &p.name), 80)).collect();
        let needs = (!helpers.is_empty()).then(|| small().flex_none().child(format!("Needs the helper{} {}", if helpers.len() == 1 { "" } else { "s" }, helpers.join(", "))).into_any_element());
        about.into_iter().chain(needs).chain(self.reader_text(seen, whole, &part.file, cx)).collect()
    }

    /// A text letter for letter, and the names of those that lie beside it.
    fn reader_text(&self, seen: &Seen, whole: &Whole, file: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(there) = whole.held(file).and_then(|f| f.picture.clone()) {
            return vec![picture(there)];
        }
        let part = whole.look.parts.iter().find(|p| p.file == file && !matches!(p.kind, Kind::Server(_) | Kind::Unused(_)));
        let words = whole.load.file(file).and_then(|f| f.text()).unwrap_or_default();
        let name = file.to_string();
        let more = move |this: &mut Luma, _: &mut Window, cx: &mut Context<Luma>| this.reader_turn(|seen| { seen.whole.insert(name.clone()); }, cx);
        let out = part.map(|p| p.dropped.as_slice()).unwrap_or_default();
        let text = plain::text(&format!("find-text-{file}"), words, out, seen.mark.as_ref(), seen.whole.contains(file), more, cx);
        let packed = whole.held(file).is_some_and(|f| f.packed).then(|| small().flex_none().child("It is packed. No chat gets it before you allow it.").into_any_element());
        let none = words.trim().is_empty().then(|| small().flex_none().child("It has no text.").into_any_element());
        let mut all: Vec<_> = part.map(|_| title("What it says to the model").into_any_element()).into_iter().chain(packed).chain(none).chain([div().flex_none().child(text).into_any_element()]).collect();
        let beside = if part.is_some_and(|p| p.kind == Kind::Skill) { whole.beside(file) } else { vec![] };
        all.extend(self.reader_more(seen, "beside", beside, cx));
        all
    }

    /// The other texts that a chat can come to.
    fn reader_more(&self, seen: &Seen, key: &str, texts: Vec<&Held>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let title = title(format!("It can send the model to {}", lines::some(texts.len(), "more text")));
        (!texts.is_empty()).then(|| col().flex_none().gap_1().child(title).child(self.reader_files_of(seen, key, texts, cx)).into_any_element())
    }

    fn reader_files(&self, seen: &Seen, whole: &Whole, cx: &mut Context<Self>) -> AnyElement {
        self.reader_files_of(seen, "files", whole.files.iter().collect(), cx)
    }

    fn reader_files_of(&self, seen: &Seen, key: &str, files: Vec<&Held>, cx: &mut Context<Self>) -> AnyElement {
        let line = |f: &Held| Inside { title: f.path.clone(), line: String::new(), end: f.about.clone(), opens: f.opens.then(|| View::Text(f.path.clone())) };
        self.reader_lines(seen, key, files.into_iter().map(line).collect(), cx)
    }

    fn reader_group(&self, seen: &Seen, name: &'static str, lines: Result<Vec<Inside>, String>, cx: &mut Context<Self>) -> AnyElement {
        let lines = lines.map_or_else(|words| small().child(words).into_any_element(), |lines| self.reader_lines(seen, name, lines, cx));
        col().flex_none().gap_1().child(title(name)).child(lines).into_any_element()
    }

    /// Lines of which those that can be read open on a press.
    fn reader_lines(&self, seen: &Seen, key: &str, lines: Vec<Inside>, cx: &mut Context<Self>) -> AnyElement {
        let (all, over) = (lines.len(), lines.len() > SHOWN && !seen.whole.contains(key));
        let one = |(at, line): (usize, Inside)| {
            let (name, about) = (plain_line(&line.title, 200), plain_line(&line.line, 300));
            let aloud = spoken(&[&name, &about, &line.end]);
            let words = if about.is_empty() { div().truncate().text_size(px(12.5)).text_color(rgb(SOFT)).child(name.clone()) } else { pair(name.clone(), about) };
            let inside = row().gap_2().child(div().flex_1().min_w_0().child(words)).children((!line.end.is_empty()).then(|| small().flex_none().child(line.end)));
            match line.opens {
                None => div().flex_none().px(px(9.)).py(px(5.)).child(inside).into_any_element(),
                Some(view) => keyed(entry(SharedString::from(format!("find-in-{key}-{at}")), false))
                    .aria_label(aloud)
                    .py(px(5.))
                    .child(inside.child(Icon::new(IconName::ChevronRight).xsmall().text_color(rgb(DIM))))
                    .on_click(cx.listener(move |this, _, _, cx| this.reader_turn(|seen| seen.open(view.clone()), cx)))
                    .into_any_element(),
            }
        };
        let rows: Vec<_> = lines.into_iter().take(if over { SHOWN } else { all }).enumerate().map(one).collect();
        let name = key.to_string();
        let rest = over.then(|| div().flex().px(px(9.)).pt_1().child(button(SharedString::from(format!("find-all-{key}")), format!("Show all {}", plain::commas(all))).outline().on_click(cx.listener(move |this, _, _, cx| this.reader_turn(|seen| { seen.whole.insert(name.clone()); }, cx)))));
        // The words of a line stand under those above it.
        col().flex_none().mx(px(-9.)).children(rows).children(rest).into_any_element()
    }

    /// The addresses of a thing. They are put together here, and none comes out of its texts.
    fn reader_places(&self, seen: &Seen, load: &Load, cx: &mut Context<Self>) -> Div {
        let github = on_github(&load.from, &load.commit).map(|url| button("find-github", "Open on GitHub").ghost().on_click(cx.listener(move |this, _, window, cx| this.open_link(&url, window, cx))));
        let skill = seen.want.skill.as_ref().unwrap_or(&load.name);
        let page = on_skills_sh(&load.from.repo, skill).filter(|_| load.via == Via::Search).map(|url| {
            let view = cx.entity();
            Button::new("find-more").ghost().small().icon(IconName::Ellipsis).tooltip("More").accessibility_label("More for this").dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                let (view, url) = (view.clone(), url.clone());
                menu.item(PopupMenuItem::new("Open its page on skills.sh").on_click(move |_, window, cx| view.update(cx, |this, cx| this.open_link(&url, window, cx))))
            })
        });
        row().flex_none().gap_1().children(github).children(page)
    }
}

#[cfg(test)]
mod tests {
    use super::{Seen, View, Whole, groups, on_github, on_skills_sh, picked, shown};
    use crate::market::find::Loaded;
    use crate::market::{File, Load, Odd, Source, Trouble, Want, sample, servers};

    #[test]
    fn an_address_leads_where_it_says() {
        let at = |repo: &str, path: &str, commit: &str| on_github(&Source { repo: repo.into(), path: path.into() }, commit);
        let commit = "d05ac6c115e601df6818160e1926130efe66681a";
        assert_eq!(at("owner/name", "skills/my notes #1/Übung", commit).unwrap(), format!("https://github.com/owner/name/tree/{commit}/skills/my%20notes%20%231/%C3%9Cbung"));
        assert_eq!(at("owner/name", "", commit).unwrap(), format!("https://github.com/owner/name/tree/{commit}"));
        assert_eq!(at("owner/name", "a//b?c=%2e", commit).unwrap(), format!("https://github.com/owner/name/tree/{commit}/a/b%3Fc%3D%252e"));
        // A browser would go up from there, and out of the repository.
        assert_eq!(at("owner/name", "a/../../../other/thing", commit).unwrap(), format!("https://github.com/owner/name/tree/{commit}"));
        assert_eq!(at("owner/name", "a", "").unwrap(), "https://github.com/owner/name");
        assert_eq!([at("", "D:\\work", ""), at("owner", "a", commit), at("own er/name", "a", commit), at("../name", "a", commit), at("owner/na/me", "a", commit)], [None, None, None, None, None]);
        assert_eq!(on_skills_sh("owner/name", "my-skill_1.2").unwrap(), "https://skills.sh/owner/name/my-skill_1.2");
        for (repo, skill) in [("owner/name", ".."), ("owner/name", "a/b"), ("owner/name", "a b"), ("owner/name", "a#b"), ("owner/name", "übung"), ("owner/name", ""), ("owner/..", "a"), ("smithery.ai", "a")] {
            assert_eq!(on_skills_sh(repo, skill), None, "{repo} {skill}");
        }
    }

    #[test]
    fn an_older_answer_does_not_count() {
        let mut seen = Seen::new(Want::default(), String::new(), String::new(), 7);
        assert!(seen.waits(7) && !seen.waits(6));
        seen.load = Loaded::Failed(Trouble::Gone);
        assert!(!seen.waits(7));
    }

    #[test]
    fn what_people_read_about_a_thing_is_for_people() {
        let of = |text: &str| {
            let file = |path: &str, text: &str| File { path: path.into(), bytes: text.as_bytes().into() };
            let load = Load { files: vec![file("SKILL.md", text), file("LICENSE.txt", "MIT"), file("README.md", "See LICENSE.txt"), file("notes/a.md", "x")], ..sample::load("minutes") };
            Whole::new(load).beside("SKILL.md").into_iter().map(|f| f.path.clone()).collect::<Vec<_>>()
        };
        assert_eq!(of("Shorten it."), ["notes/a.md"]);
        assert_eq!(of("Read license.txt and the readme.md first."), ["LICENSE.txt", "README.md", "notes/a.md"]);
    }

    #[test]
    fn a_picture_can_be_looked_at() {
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbImage::new(3, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let file = |path: &str, bytes: &[u8]| File { path: path.into(), bytes: bytes.into() };
        let whole = Whole::new(Load { files: vec![file("SKILL.md", b"Look at a.png."), file("a.png", png.get_ref()), file("b.png", b"\x89PNG")], ..sample::load("minutes") });
        assert_eq!(["a.png", "b.png"].map(|path| whole.opens(path)), [true, false]);
        assert_eq!((whole.place("a.png"), whole.held("a.png").is_some_and(|f| f.picture.is_some() && !f.text)), (Some(View::Text("a.png".into())), true));
    }

    #[test]
    fn a_skill_names_the_other_texts() {
        let texts = |name: &str, file: &str| Whole::new(sample::load(name)).beside(file).into_iter().map(|f| (f.path.clone(), f.about.clone())).collect::<Vec<_>>();
        assert_eq!(texts("minutes", "SKILL.md"), []);
        // Its program is packed, so it is not among them.
        assert_eq!(texts("flow-chart", "SKILL.md"), [("more/skill.md".to_string(), "124 letters".to_string())]);
        // A skill of a plugin has its own folder, and what lies in none of them stands on the page of the plugin.
        assert_eq!(texts("writing-kit", "skills/draft/SKILL.md"), []);
        let mut load = sample::load("writing-kit");
        let file = load.files[0].clone();
        load.files.extend(["guides/tone.md", "skills/draft/more.md", "../LICENSE"].map(|path| crate::market::File { path: path.into(), bytes: b"Be kind."[..].into(), ..file.clone() }));
        let whole = Whole::new(load);
        assert_eq!(whole.loose().iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["guides/tone.md"]);
        assert_eq!(whole.beside("skills/draft/SKILL.md").len(), 1);
    }

    #[test]
    fn what_is_odd_goes_away_only_where_it_stands_already() {
        let odd = |words: &str, file: &str| Odd { words: words.into(), file: file.into(), ..Default::default() };
        let load = sample::load("letter");
        let maker = "Luma does not know this maker.";
        let look = crate::market::Look { odd: vec![odd(maker, ""), odd("Needs Word.", ""), odd("Needs Word.", "SKILL.md"), odd(maker, "SKILL.md")], ..Default::default() };
        let facts = vec![("Needs", "Python. Needs Word.".to_string(), false), ("From", format!("a/b · {maker}"), true)];
        let whole = Whole { load: load.into(), look: look.into(), facts, files: vec![] };
        assert_eq!(whole.odd().map(|o| (o.words.as_str(), o.file.as_str())).collect::<Vec<_>>(), [("Needs Word.", ""), ("Needs Word.", "SKILL.md"), (maker, "SKILL.md")]);
    }

    #[test]
    fn a_place_is_shown_where_its_text_stands() {
        let (skill, plugin) = (Whole::new(sample::load("letter")), Whole::new(sample::load("writing-kit")));
        assert_eq!([skill.place("SKILL.md"), skill.place("notes.md"), skill.place("scripts/fill.py"), skill.place("not-there.md")], [None, Some(View::Text("notes.md".into())), Some(View::Text("scripts/fill.py".into())), Some(View::Files)]);
        assert_eq!(plugin.place("commands/review.md"), Some(View::Part("command:commands/review.md".into())));
        assert_eq!(plugin.place(".mcp.json"), Some(View::Text(".mcp.json".into())));

        let mut seen = Seen::new(Want::default(), String::new(), String::new(), 1);
        seen.load = Loaded::There(skill);
        seen.open(View::Files);
        seen.point("SKILL.md", 0);
        assert!(seen.trail.is_empty() && seen.mark.is_some());
        seen.point("notes.md", 0);
        assert!(seen.trail.len() == 1 && seen.mark.is_none());
        assert!(seen.back() && !seen.back());
    }

    #[test]
    fn a_plugin_shows_what_is_in_it() {
        let all = groups(&Whole::new(sample::load("writing-kit")));
        let names = |at: usize| all[at].1.as_ref().unwrap().iter().map(|l| (l.title.as_str(), l.opens.is_some())).collect::<Vec<_>>();
        assert_eq!(all.iter().map(|g| g.0).collect::<Vec<_>>(), ["Skills", "Commands", "Helpers", "Programs", "Servers", "Not used"]);
        assert_eq!((names(0), names(1), names(2)), (vec![("draft", true), ("headlines", true)], vec![("review", true)], vec![("reader", true)]));
        assert_eq!(names(3), [("hooks/start.mjs", true), ("scripts/check.mjs", true)]);
        if !servers::ON {
            assert_eq!(all[4].1.as_ref().err().map(String::as_str), Some("3 servers, not used in Luma yet"));
        }
        assert_eq!((names(5), all[5].1.as_ref().unwrap()[0].line.as_str()), (vec![("A program that would run by itself", true)], "hooks/hooks.json"));
        assert!(groups(&Whole::new(sample::load("minutes"))).iter().all(|g| g.0 == "Skills"));
    }

    #[test]
    fn what_it_does_is_said_by_whoever_wrote_it() {
        let about = |name: &str| Whole::new(sample::load(name)).about("the words of the row");
        assert_eq!(about("minutes"), ("Turns notes into minutes: decisions, tasks, who does what.".into(), true));
        // Nobody at Luma read another version, whatever row it came from.
        let other = Whole::new(sample::newer("minutes"));
        assert!(picked(&sample::load("minutes")).is_some() && picked(&other.load).is_none() && !other.about("").1);
        assert_eq!(about("letter"), ("Writes letters, fills in forms and sends them. Use for anything that has to do with a letter.".into(), false));
        assert_eq!((shown("Make minutes:"), shown("What is in @")), ("Make minutes:".into(), "What is in…".into()));
        // A plugin that Luma did not pick: by the list, by its card, by its row.
        let mut load = sample::load("writing-kit");
        load.from.repo = "somebody/else".into();
        let said = |load: &crate::market::Load| Whole { look: sample::look("writing-kit").into(), facts: vec![], files: vec![], load: load.clone().into() }.about("the words of the row");
        let theirs = ("Drafts texts, finds headlines and has a helper read them with fresh eyes.".to_string(), false);
        assert_eq!(said(&load), theirs);
        load.entry = None;
        assert_eq!(said(&load), theirs);
        load.files.clear();
        assert_eq!(said(&load), ("the words of the row".into(), false));
    }
}
