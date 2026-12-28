//! The part Find: a field, a list, and beside it the reader. Nothing goes to the internet before the person presses a row
//! or Enter, and what is typed only looks through what is here already.

mod list;

pub(super) use list::{Loaded, mine, plain_line, spoken};

use super::reader::{Busy, Seen};
use super::{Load, PAGE, Row, Rows, Tab, What, picks, wire};
use crate::look::*;
use crate::{CloseDialog, Luma};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use list::{FIRST, Found, Go, Line, MORE, Place, Shown, Sign, lines_for, lists_of, only_yours, searched};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub struct Find {
    find: Entity<InputState>,
    what: What,
    place: Place,
    lists: BTreeMap<&'static str, Loaded<Rows>>,
    found: Option<Found>,
    /// What skills.sh answered, by the words in small letters, as long as Luma runs.
    before: HashMap<String, Rows>,
    unfolded: BTreeSet<String>,
    most: usize,
    at: ScrollHandle,
    /// Where the first page stood when it was left.
    left: Point<Pixels>,
    pub(super) seen: Option<Seen>,
    pub(super) busy: Option<Busy>,
    /// The number of the last wish. Each has its own, so an answer to an older one is known as such.
    asked: u64,
    _typing: Subscription,
}

impl Find {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("What do you want to do?"));
        let _typing = cx.subscribe_in(&find, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.find_typed(cx),
            InputEvent::PressEnter { .. } => this.find_entered(window, cx),
            _ => {}
        });
        Self { find, what: What::Skill, place: Place::First, lists: BTreeMap::new(), found: None, before: HashMap::new(), unfolded: BTreeSet::new(), most: FIRST, at: ScrollHandle::new(), left: Point::default(), seen: None, busy: None, asked: 0, _typing }
    }

    pub(super) fn number(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    fn words(&self, cx: &App) -> String {
        self.find.read(cx).value().trim().to_string()
    }

    /// Another place in the list, seen from its start. The first page is seen where it was left.
    fn turn(&mut self, place: Place) {
        if self.place == Place::First && place != Place::First {
            self.left = self.at.offset();
        }
        let to = if place == Place::First { std::mem::take(&mut self.left) } else { Point::default() };
        (self.place, self.most) = (place, FIRST);
        self.at.set_offset(to);
    }

    /// The other side, which has a first page of its own.
    fn side(&mut self, what: What) {
        (self.what, self.left) = (what, Point::default());
    }

    /// Forgets what is on its way, for the person went on to something else.
    fn let_go(&mut self) {
        self.found.take_if(|found| found.rows.loads());
        self.seen.take_if(|seen| seen.load.loads());
    }
}

impl Luma {
    pub fn market_find(&self, cx: &mut Context<Self>) -> AnyElement {
        let find = &self.parts.market.find;
        let (words, picks) = (find.words(cx), picks::rows(find.what));
        let shown = Shown { words: &words, what: find.what, place: &find.place, lists: &find.lists, found: find.found.as_ref(), unfolded: &find.unfolded, most: find.most, busy: find.busy.as_ref().filter(|b| b.reads()).map(|b| &*b.load) };
        let lines: Vec<_> = lines_for(&shown, &picks, &self.parts.market.kept.now.packs).into_iter().enumerate().map(|(i, line)| self.find_line(i, line, cx)).collect();
        let side = |(id, name, what): (&'static str, &'static str, What)| {
            keyed(part(id, name, find.what == what)).on_click(cx.listener(move |this, _, _, cx| {
                if this.parts.market.find.what != what {
                    this.parts.market.find.side(what);
                    this.find_leave(Place::First, cx);
                }
            }))
        };
        let sides = row().flex_none().px(px(9.)).pt(px(8.)).child(segment().children([("find-skills", "Skills", What::Skill), ("find-plugins", "Plugins", What::Plugin)].map(side)));
        let list = aside(&find.find).on_action(cx.listener(Self::find_escape)).child(sides).child(col().id("find-list").track_scroll(&find.at).flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(lines));
        // A narrow page has room for one of them.
        let (narrow, picked) = (Room::now().stacked(), find.seen.is_some());
        let list = list.when(narrow, |d| d.h_full().max_h_full().border_b_0());
        split().children((!narrow || !picked).then_some(list)).children((!narrow || picked).then(|| self.market_read(cx))).into_any_element()
    }

    fn find_line(&self, at: usize, line: Line, cx: &mut Context<Self>) -> AnyElement {
        let words = || div().min_w_0().text_size(px(12.5)).text_color(rgb(SOFT));
        match line {
            Line::Head(title) => small().flex_none().px(px(9.)).pb(px(2.)).when(at > 0, |d| d.pt(px(12.))).child(title).into_any_element(),
            Line::Note(text) => small().flex_none().px(px(9.)).py(px(7.)).child(text).into_any_element(),
            Line::Failed(why, again) => {
                let again = again.map(|go| button("find-again", "Try again").outline().on_click(cx.listener(move |this, _, window, cx| this.find_goes(go.clone(), window, cx))));
                col().flex_none().items_start().px(px(9.)).py(px(7.)).gap_2().child(words().child(why)).children(again).into_any_element()
            }
            Line::Thing(thing, sign) => self.find_row(thing.into_owned(), sign, cx).into_any_element(),
            Line::Fold(title, about, go, open) => {
                let icon = Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(rgb(DIM));
                keyed(entry(SharedString::from(format!("find-fold-{title}")), false))
                    .aria_label(spoken(&[&title, &about]))
                    .aria_expanded(open)
                    .mt(px(8.))
                    .child(row().gap_2().child(words().flex_1().child(title)).child(icon))
                    .children((!about.is_empty()).then(|| small().child(about)))
                    .on_click(cx.listener(move |this, _, window, cx| this.find_goes(go.clone(), window, cx)))
                    .into_any_element()
            }
            Line::Go(title, about, go) => keyed(entry(SharedString::from(format!("find-go-{at}")), false))
                .aria_label(spoken(&[&title, &about]))
                .child(words().child(title))
                .children((!about.is_empty()).then(|| small().child(about)))
                .on_click(cx.listener(move |this, _, window, cx| this.find_goes(go.clone(), window, cx)))
                .into_any_element(),
        }
    }

    /// A row of the list. Its words come from strangers.
    fn find_row(&self, thing: Row, sign: Sign, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (title, line) = (plain_line(&thing.title, 80), plain_line(&thing.line, 200));
        let place = thing.want.path.as_ref().or(thing.want.skill.as_ref()).unwrap_or(&thing.name);
        let end = (sign != Sign::None).then(|| small().flex_none().when(sign == Sign::Off, |d| d.text_color(rgb(WAIT))).child(sign.words()));
        let on = self.parts.market.find.seen.as_ref().is_some_and(|seen| seen.shows(&thing.want));
        keyed(entry(SharedString::from(format!("find-{}/{place}", thing.want.repo)), on))
            .aria_label(spoken(&[&title, &line, sign.words()]))
            .child(row().gap_2().child(div().flex_1().min_w_0().child(pair(title, line))).children(end))
            .on_click(cx.listener(move |this, _, window, cx| this.find_picks(&thing, window, cx)))
    }

    /// Opens a row in the reader, or its page in Yours if it stands here only because the person has it.
    fn find_picks(&mut self, thing: &Row, window: &mut Window, cx: &mut Context<Self>) {
        match mine(&thing.want, &self.parts.market.kept.now.packs).filter(|_| only_yours(&thing.want)).map(|p| p.id.clone()) {
            Some(id) => self.market_in_yours(id, window, cx),
            None => self.market_look_at(thing.want.clone(), thing.title.clone(), thing.line.clone(), window, cx),
        }
    }

    fn find_typed(&mut self, cx: &mut Context<Self>) {
        let find = &mut self.parts.market.find;
        find.most = FIRST;
        find.at.set_offset(Point::default());
        if find.words(cx).is_empty() {
            self.market_lets_go();
        }
        cx.notify();
    }

    /// The window takes Escape for what lies over a page, so the field itself never hears of it.
    fn find_escape(&mut self, _: &CloseDialog, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.parts.market.find.find.clone();
        if self.dialog_open || field.read(cx).value().is_empty() || !field.focus_handle(cx).is_focused(window) {
            return cx.propagate();
        }
        field.update(cx, |input, cx| input.set_value("", window, cx));
        self.find_typed(cx);
    }

    fn find_entered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.parts.market.find.words(cx);
        match wire::address(&words) {
            Some(Ok(want)) => self.find_goes(Go::Look(want), window, cx),
            // Its words stand in the list.
            Some(Err(_)) => {}
            None => self.find_goes(Go::Search, window, cx),
        }
    }

    /// What is on its way is not needed any more. Whoever loads stops all of it, so nothing here may wait on for a part.
    pub(super) fn market_lets_go(&mut self) {
        self.parts.market.find.let_go();
        self.market_stop();
    }

    /// Goes to another place in the list.
    fn find_leave(&mut self, place: Place, cx: &mut Context<Self>) {
        self.market_lets_go();
        self.parts.market.find.turn(place);
        cx.notify();
    }

    fn find_goes(&mut self, go: Go, window: &mut Window, cx: &mut Context<Self>) {
        let what = self.parts.market.find.what;
        if go.leaves() {
            self.parts.market.find.find.clone().update(cx, |input, cx| input.focus(window, cx));
        }
        match go {
            Go::Back => self.find_leave(Place::First, cx),
            Go::Group(group) => {
                self.find_leave(Place::Group(group), cx);
                self.find_load_list("community", cx);
            }
            Go::All => {
                self.find_leave(Place::All, cx);
                lists_of(what).iter().for_each(|id| self.find_load_list(id, cx));
            }
            Go::List(id) => self.find_load_list(id, cx),
            Go::Look(want) => {
                // A repository can be a skill itself, and then its folder has no name.
                let title = want.skill.clone().or(want.path.as_ref().map(|p| folder(p)).filter(|name| !name.is_empty())).unwrap_or(want.repo.clone());
                self.market_look_at(want, title, String::new(), window, cx);
            }
            Go::Search => self.find_asks(cx),
            Go::Wish => {
                let words = self.parts.market.find.words(cx);
                self.market_wish(&words, window, cx);
            }
            Go::Browse => self.open_link("https://skills.sh", window, cx),
            Go::More => self.parts.market.find.most += MORE,
            Go::Fold(name) => {
                let unfolded = &mut self.parts.market.find.unfolded;
                if !unfolded.remove(&name) {
                    unfolded.insert(name);
                }
            }
        }
        cx.notify();
    }

    /// Loads one of the lists, unless it is there or on its way.
    fn find_load_list(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if self.parts.market.find.lists.get(id).is_some_and(|l| !matches!(l, Loaded::Failed(_))) {
            return;
        }
        self.parts.market.find.lists.insert(id, Loaded::Loads);
        let list = self.market_list(id, cx);
        cx.spawn(async move |this, cx| {
            let list = list.await;
            let _ = this.update(cx, |this, cx| {
                this.parts.market.find.lists.insert(id, list.map_or_else(Loaded::Failed, Loaded::There));
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks skills.sh for the words in the field, once for the same ones.
    fn find_asks(&mut self, cx: &mut Context<Self>) {
        let find = &mut self.parts.market.find;
        let words = find.words(cx).to_lowercase();
        if searched(&words) != Some(true) || find.found.as_ref().is_some_and(|f| f.words == words && f.rows.loads()) {
            return;
        }
        let number = find.number();
        let known = find.before.get(&words).cloned();
        let rows = known.as_ref().map_or(Loaded::Loads, |rows| Loaded::There(rows.clone()));
        find.found = Some(Found { words: words.clone(), number, rows });
        if known.is_some() {
            return;
        }
        let answer = self.market_search(&words, cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                let find = &mut this.parts.market.find;
                let Some(found) = find.found.as_mut().filter(|f| f.number == number) else { return };
                if let Ok(rows) = &answer {
                    find.before.insert(words, rows.clone());
                }
                found.rows = answer.map_or_else(Loaded::Failed, Loaded::There);
                cx.notify();
            });
        })
        .detach();
    }

    /// Several things lie at an address, so the list has them.
    pub(super) fn market_several(&mut self, repo: String, rows: Vec<Row>, window: &mut Window, cx: &mut Context<Self>) {
        let find = &mut self.parts.market.find;
        find.seen = None;
        find.turn(Place::Repo(repo, rows));
        find.find.clone().update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// Opens Find with these words in its field. They are looked for among the skills.
    pub fn market_seek(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.market_go(Tab::Find, window, cx);
        self.parts.market.find.side(What::Skill);
        self.find_leave(Place::First, cx);
        let find = &mut self.parts.market.find;
        // On a narrow page the field would be out of sight behind it.
        find.seen = None;
        find.find.clone().update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.insert(words.to_string(), window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Shows something of this PC in the reader.
    pub fn market_show(&mut self, load: Load, window: &mut Window, cx: &mut Context<Self>) {
        self.market_go(Tab::Find, window, cx);
        self.market_look_here(load, cx);
    }

    /// Shows what Find has for these words.
    pub fn market_find_these(&mut self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.market.find.find.update(cx, |input, cx| input.set_value(words, window, cx));
        self.market_go(Tab::Find, window, cx);
    }

    /// Whether Find is what the person looks at now, with nothing over it.
    pub(super) fn market_finds(&self) -> bool {
        self.page == PAGE && self.parts.market.tab == Tab::Find && !self.dialog_open
    }
}
