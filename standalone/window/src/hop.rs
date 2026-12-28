//! Ctrl+Tab goes to one of the last chats and swarms, and Ctrl+J to the next one that needs the person. Both know all folders.

use crate::board::{first_line, now, place};
use crate::dialog::once;
use crate::features::{ALL, BARE, Feature};
use crate::history::ago;
use crate::keys::{SHORTCUTS, key_of};
use crate::look::*;
use crate::swarm::View;
use crate::work::{self, Group, Row, lasted};
use crate::{Page, Luma};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::time::{Duration, Instant};

pub const FEATURE: Feature = Feature {
    id: "hop",
    deeds: &[("hop", "Go to one of the last chats", "ctrl-tab", Luma::hop_open), ("hop_next", "Next one that needs you", "ctrl-j", Luma::hop_next)],
    dialog: Some((Luma::hop_card, |this| this.parts.hop.card = None)),
    beat: Some(Luma::hop_beat),
    ..BARE
};

/// Lines of the card. All of them are in sight at 700x560.
const LINES: usize = 8;
/// So many of the last ones are remembered.
const SEEN: usize = 40;
/// Who lets go of Ctrl sooner than this sees no card.
const TAP: Duration = Duration::from_millis(120);
/// Windows repeats a key that is held down at least this often, so one that comes later was pressed anew.
const REPEATS: Duration = Duration::from_millis(1100);

pub struct Hop {
    /// Chats and swarms by their ID, the one visited last first.
    seen: Vec<String>,
    /// What was on screen in the last picture.
    here: Vec<String>,
    /// Where Ctrl+J went in this round, as it stood there then.
    passed: Vec<Row>,
    /// Luma asks about what is not saved before the last step of Ctrl+J.
    asked: bool,
    /// The key pressed last, until it is let go.
    down: Option<Down>,
    card: Option<Card>,
    _left: Subscription,
}

/// The chat in the message box, the page, and whether a dialog and the card lie over them.
type Place = (String, Page, bool, bool);

/// A key that is down.
struct Down {
    key: String,
    /// When it came last. Windows repeats a key that is held down.
    at: Instant,
    held: bool,
    /// What was on screen when it was pressed.
    place: Place,
}

struct Card {
    ids: Vec<String>,
    /// The marked line.
    at: usize,
    /// The keys that keep it open. Without any it stays until one is chosen.
    held: Modifiers,
    /// The key that opened it, which also goes on in it.
    again: String,
    drawn: bool,
    scroll: ScrollHandle,
    _shows: Task<()>,
}

/// What a key means while the card is there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    On,
    Back,
    Take,
    Close,
    Nothing,
}

impl Hop {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        // Another window hears that the key is let go. When this one comes back, that must not open anything.
        let _left = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && this.parts.hop.card.take().is_some() {
                cx.notify();
            }
        });
        Self { seen: vec![], here: vec![], passed: vec![], asked: false, down: None, card: None, _left }
    }
}

/// The swarm of an agent's chat, or the chat or swarm itself.
fn home(id: &str) -> &str {
    place(id).map_or(id, |(swarm, _)| swarm)
}

/// The chat that a feature's own row is about, such as the one whose plan waits, or the row's own ID.
fn about(row: &Row) -> &str {
    let chat = row.id.strip_prefix(&row.of).and_then(|rest| rest.strip_prefix('-'));
    chat.filter(|_| row.own).unwrap_or(&row.id)
}

/// Puts what is on screen before what was visited earlier. What the page itself shows stands first in both.
fn visit(seen: &mut Vec<String>, here: &[String]) {
    for id in here.iter().rev().map(|id| home(id)) {
        seen.retain(|s| s != id);
        seen.insert(0, id.into());
    }
    seen.truncate(SEEN);
}

/// The lines of the card: those visited last, then the others, as long as they are still there.
fn order(seen: &[String], more: impl IntoIterator<Item = String>, there: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in seen.iter().cloned().chain(more) {
        if out.len() < LINES && !out.contains(&id) && there(&id) {
            out.push(id);
        }
    }
    out
}

/// The first line that is not on screen.
fn first(ids: &[String], here: &[String]) -> Option<usize> {
    ids.iter().position(|id| !here.iter().any(|h| home(h) == id))
}

/// The next line or the one before, round and round.
fn turn(at: usize, n: usize, back: bool) -> usize {
    (at + if back { n - 1 } else { 1 }) % n
}

fn way(key: &Keystroke, chord: &str, again: &str, os: OperatingSystem) -> Way {
    // The same key with Shift goes back.
    let back = || Keystroke::parse_with_os(again, os).is_ok_and(|a| a.key == key.key && key.modifiers == Modifiers { shift: true, ..a.modifiers });
    match key.key.as_str() {
        "tab" if key.modifiers.shift => Way::Back,
        "tab" | "down" => Way::On,
        "up" => Way::Back,
        "enter" => Way::Take,
        "escape" => Way::Close,
        _ if chord == again => Way::On,
        _ if back() => Way::Back,
        _ => Way::Nothing,
    }
}

/// Whether one of the keys that keep the card open is not held any more. Those that came to them do not matter.
fn let_go(held: Modifiers, now: Modifiers) -> bool {
    held.modified() && !held.is_subset_of(&now)
}

/// How a chat or swarm stands. `waits` is why a swarm waits by itself. If one of its agents asks, its line has only the count or
/// what another one does, and that does not say it.
fn says(row: &Row, waits: Option<&str>) -> String {
    let asks = row.group == Group::Asks && !row.own && waits != Some(&row.line);
    if !row.line.is_empty() && !asks {
        return row.line.clone();
    }
    match row.group {
        Group::Asks => "Needs your answer",
        Group::Works => "Working",
        Group::Done => "Done",
        Group::Failed => "Failed",
        Group::Mine => "Not done yet",
        Group::Aside => "Set aside",
    }
    .into()
}

/// Whether this is the question of a hidden chat that its feature does not show. The page "Needs you" has it.
fn listed(row: &Row) -> bool {
    !row.of.is_empty() && !row.own && ALL.iter().find(|f| f.id == row.of).is_none_or(|f| f.shows.is_none())
}

/// Whether this row, or the chat that it is about, is on screen.
fn on_screen(row: &Row, here: &[String]) -> bool {
    here.iter().any(|h| *h == row.id || h == about(row))
}

/// Whether one that Ctrl+J went to still stands as it did. One that went on may stop once more, and then it counts anew.
fn stands(passed: &Row, rows: &[Row]) -> bool {
    rows.iter().any(|r| r.id == passed.id && r.group == passed.group)
}

/// Whether Ctrl+J was there in this round. A new question in the same chat counts anew, but a list that waits gives another
/// time each time it is asked.
fn been(row: &Row, passed: &[Row]) -> bool {
    passed.iter().any(|p| p.id == row.id && p.group == row.group && (row.own || p.at == row.at))
}

/// A step of Ctrl+J: to what asks, then to what is done, then to what failed. After the last one it starts over.
fn step(rows: &[Row], shown: impl Fn(&Row) -> bool, passed: &mut Vec<Row>) -> Option<Row> {
    passed.retain(|p| stands(p, rows));
    let stops = || rows.iter().filter(|r| matches!(r.group, Group::Asks | Group::Done | Group::Failed) && !shown(r));
    let to = match stops().find(|r| !been(r, passed)) {
        Some(row) => row,
        None => {
            passed.clear();
            stops().next()?
        }
    };
    // The page "Needs you" has all of its questions at once.
    passed.extend(rows.iter().filter(|r| r.id == to.id || listed(r) && listed(to)).cloned());
    Some(to.clone())
}

/// A key came. It is only held down if it is the one from before and nobody let go of it.
fn press(before: Option<Down>, key: &str, place: Place, now: Instant) -> Down {
    match before.filter(|d| d.key == key && now.duration_since(d.at) < REPEATS) {
        Some(d) => Down { at: now, held: true, ..d },
        None => Down { key: key.into(), at: now, held: false, place },
    }
}

/// Whether a key settles something: Enter sends, and Esc gives up.
fn settles(key: &str) -> bool {
    matches!(key, "enter" | "escape")
}

/// Whether such a key is still down from a place that is gone. An Enter that opened a chat must not send what is written there.
fn strays(down: &Down, place: &Place) -> bool {
    down.held && settles(&down.key) && down.place != *place
}

fn nothing(works: usize) -> String {
    match works {
        0 => "Nothing else needs you.".into(),
        1 => "Nothing else needs you. 1 is still at work.".into(),
        n => format!("Nothing else needs you. {n} are still at work."),
    }
}

impl Luma {
    /// The chats and swarms on screen, that of the page first. An agent's chat is "team-1a2b/3".
    fn hop_here(&self) -> Vec<String> {
        let board = self.page == Page::Swarm && self.swarm.view == View::Board;
        // The board keeps the last one also while another folder is open, and shows it only in its own.
        let swarm = self.board.shown.as_ref().filter(|_| board).and_then(|id| self.board.find(id)).filter(|s| Some(&s.project) == self.saved.project.as_ref());
        let chat = self.chat().filter(|_| self.page == Page::Chat || self.beside());
        swarm.map(|s| s.id.clone()).into_iter().chain(chat.map(|c| c.known.called().to_string())).collect()
    }

    /// Whether this row is on screen. A question of a hidden chat is, wherever it can be answered.
    fn hop_shows(&self, row: &Row, here: &[String]) -> bool {
        let page = |f: &&&Feature| f.id == row.of && self.page == Page::More(f.id);
        on_screen(row, here) || listed(row) && self.page == work::PAGE || ALL.iter().find(page).and_then(|f| f.on_page).is_some_and(|shows| shows(self, &row.id))
    }

    /// Notes what is on screen, whichever way it came there.
    pub fn hop_saw(&mut self) {
        let here = self.hop_here();
        // After a no to the question about what is not saved, that stop is still to come.
        if self.confirm.is_none() && std::mem::take(&mut self.parts.hop.asked) && self.parts.hop.passed.last().is_some_and(|row| !self.hop_shows(row, &here)) {
            self.parts.hop.passed.pop();
        }
        let hop = &mut self.parts.hop;
        if hop.here != here {
            visit(&mut hop.seen, &here);
            hop.here = here;
        }
    }

    /// Lets go of stops that went on, so that they count anew if they wait again. Nothing else says so for a swarm.
    fn hop_beat(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if !self.parts.hop.passed.is_empty() {
            let rows = self.rows();
            self.parts.hop.passed.retain(|p| stands(p, &rows));
        }
    }

    /// The title and the folder of one of the person's chats, or of a swarm, and whether it is one.
    fn hop_named(&self, id: &str) -> Option<(String, &str, bool)> {
        if let Some(c) = self.saved.chats.iter().find(|c| c.own() && c.id == id) {
            return Some((if c.title.is_empty() { "New chat".into() } else { c.title.clone() }, &c.project, false));
        }
        self.board.find(id).map(|s| (first_line(s.goal.trim()).chars().take(200).collect(), &*s.project, true))
    }

    /// Another one with the same words takes the place of the first.
    fn hop_say(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        window.push_notification(Notification::success(text).id::<Hop>(), cx);
    }

    fn hop_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        let chats = self.saved.chats.iter().filter(|c| c.own()).map(|c| &c.id);
        let more = rows.iter().map(about).chain(chats.chain(self.board.all.iter().map(|s| &s.id)).map(String::as_str)).map(String::from);
        let ids = order(&self.parts.hop.seen, more, |id| self.hop_named(id).is_some());
        let Some(at) = first(&ids, &self.hop_here()) else { return self.hop_say("There is no other chat yet.", window, cx) };
        // It would lie over the card.
        window.remove_notification::<Hop>(cx);
        // Only what has the focus hears that a key is let go, and that may be gone from the screen.
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        let held = Modifiers { shift: false, ..window.modifiers() };
        let again = SHORTCUTS.iter().find(|s| s.0 == FEATURE.id).map(|s| key_of(&self.saved.keys, s).to_string()).unwrap_or_default();
        let _shows = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TAP).await;
            let _ = this.update(cx, |this, cx| {
                this.parts.hop.card.iter_mut().for_each(|card| card.drawn = true);
                cx.notify();
            });
        });
        self.parts.hop.card = Some(Card { ids, at, held, again, drawn: !held.modified(), scroll: ScrollHandle::new(), _shows });
        cx.notify();
    }

    /// True while the card is there: then every key is for it, but the one with which Windows closes a program. Also true for a
    /// key that was meant for what was on screen before.
    pub fn hop_key(&mut self, key: &Keystroke, chord: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let place = (self.current.clone(), self.page, self.dialog_open, self.parts.hop.card.is_some());
        let down = self.parts.hop.down.take();
        let down = self.parts.hop.down.insert(press(down, &key.key, place.clone(), Instant::now()));
        if strays(down, &place) {
            return true;
        }
        let Some(card) = self.parts.hop.card.as_mut().filter(|_| chord != "alt-f4") else { return false };
        match way(key, chord, &card.again, cx.platform_info().os) {
            to @ (Way::On | Way::Back) => {
                card.at = turn(card.at, card.ids.len(), to == Way::Back);
                card.scroll.scroll_to_item(card.at);
            }
            Way::Take => {
                let at = card.at;
                self.hop_take(at, window, cx);
            }
            Way::Close => self.parts.hop.card = None,
            Way::Nothing => {}
        }
        cx.notify();
        true
    }

    /// A key was let go. One that settles something may still be down when another one comes up.
    pub fn hop_key_up(&mut self, key: &str) {
        self.parts.hop.down.take_if(|down| down.key == key || !settles(&down.key));
    }

    /// The keys that are held now. Without those that keep the card open, its marked line opens.
    pub fn hop_let_go(&mut self, now: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.parts.hop.card.as_ref().filter(|card| let_go(card.held, now)).map(|card| card.at) {
            self.hop_take(at, window, cx);
        }
    }

    fn hop_take(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.parts.hop.card.take().and_then(|card| card.ids.into_iter().nth(at));
        if let Some(id) = id.filter(|id| !self.hop_here().iter().any(|h| home(h) == id)) {
            self.hop_to(&id, window, cx);
        }
        cx.notify();
    }

    fn hop_to(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_work(id, window, cx);
        // What was typed into must not stay focused once it is out of sight. While Luma asks about it, it still is there.
        if self.page != Page::Chat && !self.beside() && self.confirm.is_none() {
            window.focus(&self.focus, cx);
        }
    }

    fn hop_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Each step may start another OMP, so a key that is held down goes one step.
        if self.parts.hop.down.as_ref().is_some_and(|down| down.held) {
            return;
        }
        let (rows, here) = (self.rows(), self.hop_here());
        let mut passed = std::mem::take(&mut self.parts.hop.passed);
        let to = step(&rows, |row| self.hop_shows(row, &here), &mut passed);
        self.parts.hop.passed = passed;
        let Some(row) = to else {
            return self.hop_say(nothing(rows.iter().filter(|r| r.group == Group::Works).count()), window, cx);
        };
        // That nothing is left is not true any more.
        window.remove_notification::<Hop>(cx);
        if listed(&row) {
            return self.go(work::PAGE, window, cx);
        }
        self.hop_to(&row.id, window, cx);
        self.parts.hop.asked = self.confirm.is_some();
    }

    fn hop_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.parts.hop.card.as_ref().filter(|card| card.drawn)?;
        let rows = self.rows();
        let lines = card.ids.iter().enumerate().filter_map(|(i, id)| Some(self.hop_line(i, i == card.at, id, rows.iter().find(|r| about(r) == id), cx)?.into_any_element()));
        let list = panel()
            .w_full()
            .overflow_hidden()
            .border_color(rgb(EDGE))
            .shadow_xl()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(col().id("hop-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&card.scroll).p_1().gap(px(1.)).children(lines));
        // In a low window the card ends above its edge, so that the last lines stay in sight.
        let list = col().w_full().h_full().max_w(px(580.)).max_h(px(480.)).child(list);
        let scrim = div().id("hop-scrim").absolute().inset_0().flex().justify_center().items_start().px_6().pt(px(72.)).pb_6().bg(rgba(0x00000066)).occlude();
        let close = cx.listener(|this, event: &MouseDownEvent, _, cx| {
            // The second click of two that opened it is not meant for it.
            if event.click_count == 1 {
                this.parts.hop.card = None;
                cx.notify();
            }
        });
        Some(scrim.on_mouse_down(MouseButton::Left, close).child(list).into_any_element())
    }

    /// A chat or swarm in the card. One that rests has no `row`, and only says where it is.
    fn hop_line(&self, i: usize, on: bool, id: &str, row_of: Option<&Row>, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (title, project, swarm) = self.hop_named(id)?;
        let place = folder(project);
        let state = row_of.map(|r| {
            let time = match r.group {
                Group::Aside => String::new(),
                group if group.over() => ago(r.at),
                _ => lasted(now().saturating_sub(r.at)),
            };
            let (mark, ink) = match r.group {
                Group::Asks => (WAIT, WAIT),
                Group::Works => (maker(&r.model), SOFT),
                Group::Done => (GOOD, DIM),
                Group::Failed => (BAD, BAD),
                Group::Mine => (LIGHT, DIM),
                Group::Aside => (DIM, DIM),
            };
            let waits = self.board.find(id).and_then(|s| self.waits(s));
            (mark, ink, says(r, waits.as_ref().map(|(_, why)| why.as_str())), time)
        });
        let what = swarm.then(|| "Swarm".to_string());
        let label = [Some(title.clone()), Some(place.clone()), what.clone(), state.as_ref().map(|s| s.2.clone())].into_iter().flatten().collect::<Vec<_>>().join(", ");
        let (mark, time) = (state.as_ref().map(|s| s.0), state.as_ref().map(|s| s.3.clone()));
        let under = small()
            .flex()
            .min_w_0()
            .gap(px(10.))
            .child(div().flex_none().max_w(relative(0.4)).truncate().child(place))
            .children(what.map(|what| div().flex_none().child(what)))
            .children(state.map(|(_, ink, words, _)| div().flex_1().min_w_0().truncate().text_color(rgb(ink)).child(words)));
        let line = row()
            .gap(px(10.))
            // The place of the dot stays free, so that all titles begin at the same line.
            .child(mark.map_or_else(|| div().flex_none().size(px(7.)), dot))
            .child(col().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(title)).child(under))
            .children(time.map(|time| small().flex_none().child(time)));
        Some(entry(("hop", i), on).aria_label(label).child(line).on_click(once(cx, move |this, window, cx| this.hop_take(i, window, cx))))
    }
}

#[cfg(test)]
mod tests {
    use super::{Down, Place, REPEATS, SEEN, Way, about, first, let_go, listed, nothing, on_screen, order, press, says, step, strays, turn, visit, way};
    use crate::Page;
    use crate::work::{Group, Row};
    use gpui_kit::{Keystroke, Modifiers, OperatingSystem};
    use std::time::{Duration, Instant};

    fn ids(all: &str) -> Vec<String> {
        all.split_whitespace().map(String::from).collect()
    }

    fn row(id: &str, group: Group, at: u64) -> Row {
        Row { id: id.into(), title: "T".into(), project: "F".into(), model: "m".into(), swarm: false, group, at, line: String::new(), of: String::new(), own: false }
    }

    fn own(id: &str, of: &str, at: u64) -> Row {
        Row { of: of.into(), own: true, ..row(id, Group::Asks, at) }
    }

    /// A step of Ctrl+J with these chats and swarms on screen.
    fn go(rows: &[Row], here: &str, passed: &mut Vec<Row>) -> String {
        step(rows, |r| on_screen(r, &ids(here)), passed).map_or("-".into(), |r| r.id)
    }

    /// Where Ctrl+J goes, one press after the other, while the one that is open leaves the list only if it is `over`.
    fn walk(rows: &mut Vec<Row>, over: bool, presses: usize) -> String {
        let (mut here, mut passed, mut out) = ("-".to_string(), vec![], vec![]);
        for _ in 0..presses {
            here = go(rows, &here, &mut passed);
            rows.retain(|r| !over || r.id != here || r.group == Group::Asks);
            out.push(here.clone());
        }
        out.join(" ")
    }

    #[test]
    fn the_last_two_change_places() {
        let mut seen = vec![];
        ["c", "b", "a"].iter().for_each(|id| visit(&mut seen, &ids(id)));
        let mut tap = |here: &str| {
            let lines = order(&seen, [], |_| true);
            let to = lines[first(&lines, &ids(here)).unwrap()].clone();
            visit(&mut seen, &ids(&to));
            to
        };
        assert_eq!([tap("a"), tap("b"), tap("a")], ["b", "a", "b"]);
        assert_eq!(seen, ids("b a c"));
    }

    #[test]
    fn the_page_stands_before_the_chat_beside_it() {
        let mut seen = ids("a b");
        visit(&mut seen, &ids("team-1 b"));
        assert_eq!(seen, ids("team-1 b a"));
        assert_eq!(first(&seen, &ids("team-1 b")), Some(2));
        (0..99).for_each(|n| visit(&mut seen, &[n.to_string()]));
        assert_eq!((seen.len(), &*seen[0]), (SEEN, "98"));
    }

    #[test]
    fn the_list_is_filled_up_and_what_is_gone_falls_out() {
        let there = |id: &str| id != "gone" && id != "unsent";
        assert_eq!(order(&ids("a gone b unsent"), ids("b c a d"), there), ids("a b c d"));
        assert_eq!(order(&ids("1 2 3 4 5"), ids("6 7 8 9 10"), there), ids("1 2 3 4 5 6 7 8"));
    }

    #[test]
    fn a_page_without_a_chat_goes_to_the_last_one() {
        assert_eq!(first(&ids("a b"), &[]), Some(0));
    }

    #[test]
    fn alone_there_is_nowhere_to_go() {
        assert_eq!((first(&[], &[]), first(&ids("a"), &ids("a"))), (None, None));
    }

    #[test]
    fn an_agents_chat_counts_as_its_swarm_in_the_card_only() {
        let mut seen = ids("a");
        visit(&mut seen, &ids("team-1a/3"));
        assert_eq!((first(&seen, &ids("team-1a/3")), seen), (Some(1), ids("team-1a a")));
        // Another of its agents may ask, and that shows on the board.
        let swarm = [Row { swarm: true, ..row("team-1a", Group::Asks, 1) }];
        assert_eq!([go(&swarm, "team-1a/3", &mut vec![]), go(&swarm, "team-1a", &mut vec![])], ["team-1a", "-"]);
    }

    #[test]
    fn tab_goes_round_both_ways() {
        assert_eq!([turn(0, 3, false), turn(2, 3, false), turn(0, 3, true), turn(2, 3, true), turn(0, 1, true)], [1, 0, 2, 1, 0]);
        let os = OperatingSystem::Windows;
        let way = |chord: &str, again: &str| way(&Keystroke::parse_with_os(chord, os).unwrap(), chord, again, os);
        let all = ["ctrl-tab", "ctrl-shift-tab", "shift-tab", "ctrl-enter", "escape", "ctrl-down", "up"];
        assert_eq!(all.map(|key| way(key, "ctrl-tab")), [Way::On, Way::Back, Way::Back, Way::Take, Way::Close, Way::On, Way::Back]);
        assert_eq!(["alt-m", "alt-shift-m", "ctrl-k", "m"].map(|key| way(key, "alt-m")), [Way::On, Way::Back, Way::Nothing, Way::Nothing]);
        // Without a key of its own it was opened by Ctrl+K.
        assert_eq!([way("tab", ""), way("ctrl-k", "")], [Way::On, Way::Nothing]);
    }

    #[test]
    fn letting_go_of_the_key_that_holds_it_takes_the_line() {
        let (ctrl, none) = (Modifiers::control(), Modifiers::none());
        // Shift comes and goes with Shift+Tab.
        let shift = Modifiers { shift: true, ..ctrl };
        assert_eq!([let_go(ctrl, none), let_go(ctrl, Modifiers::shift()), let_go(ctrl, ctrl), let_go(ctrl, shift)], [true, true, false, false]);
        assert_eq!([let_go(Modifiers { alt: true, ..ctrl }, ctrl), let_go(none, none), let_go(none, ctrl)], [true, false, false]);
    }

    #[test]
    fn what_asks_comes_first_and_each_comes_once_in_a_round() {
        let all = [row("ask1", Group::Asks, 1), row("ask2", Group::Asks, 2), row("works", Group::Works, 3), row("done", Group::Done, 4), row("failed", Group::Failed, 5)];
        assert_eq!(walk(&mut all.to_vec(), true, 6), "ask1 ask2 done failed ask1 ask2");
        // A swarm that ended stays in the list for a moment.
        assert_eq!(walk(&mut all.to_vec(), false, 5), "ask1 ask2 done failed ask1");
        assert_eq!(walk(&mut all[2..3].to_vec(), true, 1), "-");
        // The only one is on screen.
        assert_eq!(walk(&mut all[..1].to_vec(), true, 2), "ask1 -");
    }

    #[test]
    fn a_new_question_of_one_that_was_passed_counts() {
        let all = |at| [row("b", Group::Asks, at), row("c", Group::Done, 3)];
        let mut passed = vec![row("b", Group::Asks, 2)];
        assert_eq!(go(&all(2), "", &mut passed.clone()), "c");
        assert_eq!(go(&all(9), "", &mut passed), "b");
    }

    #[test]
    fn a_swarm_that_went_on_and_waits_again_counts() {
        // It says since when it is there, and not since when it waits.
        let all = |group| [row("team-1", group, 1), row("done", Group::Done, 4)];
        let mut passed = vec![];
        assert_eq!([go(&all(Group::Asks), "", &mut passed), go(&all(Group::Asks), "", &mut passed.clone())], ["team-1", "done"]);
        // It works for a while, and the beat sees that.
        passed.retain(|p| super::stands(p, &all(Group::Works)));
        assert_eq!(go(&all(Group::Asks), "", &mut passed), "team-1");
    }

    #[test]
    fn a_long_list_that_waits_does_not_hold_it_up() {
        // Its time is now, whenever it is asked.
        let all = |at| [own("many-3", "many", at), row("done", Group::Done, 4)];
        let mut passed = vec![];
        assert_eq!([go(&all(5), "", &mut passed), go(&all(9), "", &mut passed)], ["many-3", "done"]);
    }

    #[test]
    fn a_plan_that_waits_is_a_stop_and_its_chat_shows_it() {
        let plan = [own("ahead-c1", "ahead", 1)];
        assert_eq!((about(&plan[0]), listed(&plan[0])), ("c1", false));
        assert_eq!([go(&plan, "c2", &mut vec![]), go(&plan, "c1", &mut vec![])], ["ahead-c1", "-"]);
    }

    #[test]
    fn a_hidden_question_is_no_further_away_than_the_others() {
        let hidden = |id: &str, of: &str, at| Row { of: of.into(), ..row(id, Group::Asks, at) };
        // Several models show their questions, and a long list sends the person to the page "Needs you".
        assert_eq!(["versus", "jobs", "done", "many"].map(|of| listed(&hidden("h", of, 1))), [false, false, true, true]);
        assert!(!listed(&row("a", Group::Asks, 1)) && !listed(&own("many-3", "many", 1)));
        assert_eq!(about(&hidden("h", "versus", 1)), "h");
        // One look at that page is enough for all that are on it.
        let all = [row("a", Group::Asks, 1), hidden("h1", "done", 2), row("b", Group::Asks, 3), hidden("h2", "done", 4)];
        assert_eq!(walk(&mut all.to_vec(), true, 7), "a h1 b a h1 b a");
    }

    #[test]
    fn a_line_says_that_somebody_asks() {
        let line = |group, line: &str| Row { line: line.into(), ..row("a", group, 1) };
        // A chat, a swarm with its count, and one that is over while another of its agents works.
        assert!(["", "1 of 4 done, 2 working", "Reading parser.cpp"].iter().all(|text| says(&line(Group::Asks, text), None) == "Needs your answer"));
        let why = "The plan is used up.";
        assert_eq!([says(&line(Group::Asks, why), Some(why)), says(&line(Group::Asks, "1 of 4 done"), Some(why))], [why, "Needs your answer"]);
        let plan = Row { line: "The plan is ready: 3 steps".into(), ..own("ahead-a", "ahead", 1) };
        assert_eq!([says(&plan, None), says(&line(Group::Works, "1 of 4 done"), None)], ["The plan is ready: 3 steps", "1 of 4 done"]);
        assert_eq!([Group::Works, Group::Done, Group::Failed].map(|g| says(&line(g, ""), None)), ["Working", "Done", "Failed"]);
    }

    fn at(chat: &str) -> Place {
        (chat.into(), Page::Chat, false, false)
    }

    #[test]
    fn a_key_held_down_goes_one_step() {
        let (begun, ms) = (Instant::now(), Duration::from_millis);
        let first = || press(None, "j", at("a"), begun);
        let again = |key: &str, after| press(Some(first()), key, at("b"), begun + after).held;
        assert!(!first().held);
        assert_eq!([again("j", ms(40)), again("j", ms(600)), again("j", REPEATS), again("k", ms(40))], [true, true, false, false]);
    }

    #[test]
    fn an_enter_that_opened_a_chat_does_not_send_there() {
        let (begun, ms) = (Instant::now(), Duration::from_millis);
        let hold = |key: &str, from: &str, to: &str| -> Vec<bool> {
            let mut down: Option<Down> = None;
            // The first press is where it was meant. Windows waits a moment and then repeats it.
            [(from, 0), (to, 500), (to, 530), (to, 560)].map(|(chat, after)| {
                let now = press(down.take(), key, at(chat), begun + ms(after));
                strays(down.insert(now), &at(chat))
            }).to_vec()
        };
        assert_eq!([hold("enter", "a", "b"), hold("escape", "a", "b")], [[false, true, true, true], [false, true, true, true]]);
        // Lines in a text, and letters.
        assert_eq!([hold("enter", "a", "a"), hold("x", "a", "b")], [[false; 4], [false; 4]]);
        // Let go and pressed anew.
        assert!(!strays(&press(None, "enter", at("b"), begun), &at("b")));
        // A list over the page went away, or the card came.
        let (over, card) = (("a".to_string(), Page::Chat, true, false), ("a".to_string(), Page::Chat, true, true));
        assert!(strays(&press(Some(press(None, "enter", over.clone(), begun)), "enter", at("a"), begun), &at("a")) && strays(&press(Some(press(None, "enter", over, begun)), "enter", card.clone(), begun), &card));
    }

    #[test]
    fn it_says_what_is_still_at_work() {
        assert_eq!([nothing(0), nothing(1), nothing(3)], ["Nothing else needs you.", "Nothing else needs you. 1 is still at work.", "Nothing else needs you. 3 are still at work."]);
    }
}
