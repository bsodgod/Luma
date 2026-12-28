//! What the person set aside until a time, or until they are at the PC, and what they are not done with. Set aside, a chat or a
//! swarm leaves the lists and says nothing. It comes back by itself, with one notice, and stays until it is ticked off. A new
//! question or a failure brings it back early. Nothing here asks a model.

use super::{How, Over, PAGE, now};
use crate::board::wait::clock;
use crate::board::{first_line, place};
use crate::dialog::{body, foot, once};
use crate::jobs::rules::{HOUR, MINUTE, SECOND, Wall, moment, today};
use crate::jobs::wall;
use crate::look::*;
use crate::menu::Rows;
use crate::notice::{News, wanted};
use crate::saved::Known;
use crate::{Page, Luma};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The notice about several at once.
pub const DUE: &str = "work-due";
/// Without a key or the mouse for this long nobody is at the PC, in milliseconds, and so soon after one somebody is.
const LEFT: u64 = 2 * MINUTE;
const HERE: u64 = 10 * SECOND;
const NONE: &str = "Open a chat or a swarm first.";
const PASSED: &str = "That time is over. Open this again.";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Later {
    /// When it was set aside, or came back.
    pub at: u64,
    /// Without it, it is on the list until it is ticked off.
    pub until: Option<Until>,
    /// It came back, and nobody has looked at it since.
    pub new: bool,
    /// What it asked already when it was set aside. That does not bring it back.
    pub seen: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Until {
    /// A moment, in milliseconds since 1970.
    At(u64),
    /// The person is at the PC.
    Pc,
}

/// Why something comes back.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wake {
    Due,
    Asks,
    Failed,
}

/// One of the lines to choose from.
#[derive(Debug, PartialEq)]
struct Choice {
    pick: &'static str,
    name: &'static str,
    until: Option<Until>,
}

/// What can be chosen now. The last line goes by what was chosen before.
fn choices(now: u64, wall: Wall, phone: bool, had: Option<&Later>) -> Vec<Choice> {
    let (day, at) = (today(now, wall), |pick, name, until| Choice { pick, name, until });
    let (night, evening) = (now < moment(day, 5 * 60, wall), now < moment(day, 19 * 60, wall));
    let mut all = vec![at("hour", "In 1 hour", Some(Until::At(now + HOUR)))];
    if !night && evening {
        all.push(at("evening", "This evening", Some(Until::At(moment(day, 20 * 60, wall)))));
    }
    all.push(at("morning", "In the morning", Some(Until::At(moment(day + i64::from(!night), 9 * 60, wall)))));
    all.push(at("pc", if phone { "When I am at the PC" } else { "When I am back at the PC" }, Some(Until::Pc)));
    all.push(match had {
        Some(Later { until: Some(_), .. }) => at("back", "Bring it back now", None),
        Some(_) => at("done", "Done with this", None),
        None => at("keep", "Not done with this", None),
    });
    all
}

pub fn until(until: &Until, now: u64) -> String {
    match until {
        Until::At(at) => format!("until {}", clock(*at, now)),
        Until::Pc => "until you are at the PC".into(),
    }
}

/// Whether it comes back now. `asks` names all that is asked there, and `here` says that the person is at the PC again.
fn wake(l: &Later, asks: &[String], over: Option<&Over>, now: u64, here: bool) -> Option<Wake> {
    let until = l.until.as_ref()?;
    match until {
        _ if asks.iter().any(|a| !l.seen.contains(a)) => Some(Wake::Asks),
        _ if over.is_some_and(|o| o.how != How::Done && o.at > l.at) => Some(Wake::Failed),
        Until::At(at) => (*at <= now).then_some(Wake::Due),
        Until::Pc => here.then_some(Wake::Due),
    }
}

/// The last moment at which nobody was at the PC. If the last look was long ago, the PC slept.
fn left(was: u64, last: u64, idle: u64, now: u64) -> u64 {
    if idle >= LEFT || now.saturating_sub(last) >= LEFT { now } else { was }
}

/// Whether the person came to the PC after something was set aside.
fn here(left: u64, set: u64, idle: u64) -> bool {
    left >= set && idle < HERE
}

impl Luma {
    fn later(&self, id: &str) -> Option<&Later> {
        self.parts.work.kept.now.later.get(id)
    }

    /// It is set aside now, so nothing is said of it and nothing counts it.
    pub fn later_aside(&self, id: &str) -> bool {
        self.later(id).is_some_and(|l| l.until.is_some())
    }

    /// The same of a chat, which is also set aside with its swarm.
    pub fn later_hides(&self, known: &Known) -> bool {
        self.later_aside(place(&known.swarm).map_or(known.id.as_str(), |(swarm, _)| swarm))
    }

    /// Until when it is set aside, in words.
    pub fn later_until(&self, id: &str) -> Option<String> {
        Some(until(self.later(id)?.until.as_ref()?, now()))
    }

    /// It came back, and nobody looked at it since.
    pub fn later_new(&self, id: &str) -> bool {
        self.later(id).is_some_and(|l| l.new)
    }

    /// The name of a chat of the person's own or of a swarm. Nothing else can be set aside.
    fn later_named(&self, id: &str) -> Option<String> {
        let chat = self.saved.chats.iter().find(|k| k.id == id && k.own()).map(|k| if k.title.is_empty() { "New chat".into() } else { k.title.clone() });
        chat.or_else(|| self.board.find(id).map(|s| first_line(&s.goal)))
    }

    /// The names of all that is asked in a chat or swarm now. Only a question of a model has a / in its name.
    fn later_asks(&self, id: &str) -> Vec<String> {
        let of = |k: &Known| place(&k.swarm).map_or(k.id.as_str(), |(swarm, _)| swarm) == id;
        let asks = self.chats.iter().filter(|c| of(&c.known)).flat_map(|c| c.asks().iter().map(|a| format!("{}/{}", a.chat, a.id)));
        let waits = self.board.find(id).filter(|s| self.waits(s).is_some_and(|w| w.0)).and_then(|s| s.pause.as_ref()).map(|p| format!("waits {:?}", p.why));
        asks.chain(waits).chain(self.ahead_waits(id).then(|| "plan".into())).collect()
    }

    fn later_choices(&self, id: &str, phone: bool) -> Vec<Choice> {
        choices(now(), &wall, phone, self.later(id))
    }

    /// Does what was chosen, and gives what to say then.
    fn later_pick(&mut self, id: &str, pick: &str, phone: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        self.later_named(id).ok_or("This is no longer in the list.")?;
        let Some(choice) = self.later_choices(id, phone).into_iter().find(|c| c.pick == pick) else { return Err(PASSED.into()) };
        let said = match (&choice.until, pick) {
            (Some(at), _) => format!("Set aside {}.", until(at, now())),
            (_, "keep") => "It stays on Needs you until you tick it off.".into(),
            _ => String::new(),
        };
        if pick == "done" {
            self.later_done(id, window, cx);
            return Ok(said);
        }
        let seen = self.later_asks(id).into_iter().collect();
        self.parts.work.kept.now.later.insert(id.into(), Later { at: now(), until: choice.until, new: false, seen });
        if pick != "back" {
            // What was said of it so far is over.
            if let Some(c) = self.chat_mut(id) {
                c.news = None;
            }
            self.drop_notice(id, cx);
        }
        if pick == "keep" {
            self.seen_work(id, window, cx);
        }
        self.keep_work(window, cx);
        self.tell_asks(window, cx);
        Ok(said)
    }

    pub(super) fn later_back(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.later_pick(id, "back", false, window, cx) {
            self.fail(why, window, cx);
        }
    }

    /// The person is done with it.
    pub(super) fn later_done(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.seen_work(id, window, cx);
        if self.parts.work.kept.now.later.remove(id).is_some() {
            self.keep_work(window, cx);
        }
    }

    /// The person wrote in it. Then it is not set aside any more.
    pub(super) fn later_sent(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // What Luma sends by itself is no sign of them.
        let own = self.last_of(id).is_some_and(|m| !m.foreign) && (self.looks_at(id, window) || self.phone.on_screen().iter().any(|at| at == id));
        if own && self.later_aside(id) {
            self.parts.work.kept.now.later.remove(id);
            self.keep_work(window, cx);
        }
    }

    /// Brings back what is due, what asks something new, and what failed.
    pub(super) fn later_beat(&mut self, idle: u64, window: &mut Window, cx: &mut Context<Self>) {
        let (now, w) = (now(), &mut self.parts.work);
        let gone_at = left(w.left, w.beat, idle, now);
        (w.left, w.beat) = (gone_at, now);
        if w.kept.now.later.is_empty() {
            return;
        }
        let there = |id: &String| self.board.find(id).is_some() || self.saved.chats.iter().any(|c| c.id == *id);
        let over = super::gone(self.parts.work.kept.now.later.keys(), self.saved.whole(), there);
        let mut changed = !over.is_empty();
        over.iter().for_each(|id| _ = self.parts.work.kept.now.later.remove(id));
        let aside: Vec<_> = self.parts.work.kept.now.later.iter().filter(|(_, l)| l.until.is_some()).map(|(id, _)| id.clone()).collect();
        let mut due = vec![];
        for id in aside {
            let (asks, kept) = (self.later_asks(&id), &mut self.parts.work.kept.now);
            let Some(l) = kept.later.get_mut(&id) else { continue };
            // The same limit can be reached once more, and then that is new.
            let had = l.seen.len();
            l.seen.retain(|a| asks.contains(a));
            changed |= l.seen.len() < had;
            let Some(why) = wake(l, &asks, kept.ended.get(&id), now, here(gone_at, l.at, idle)) else { continue };
            changed = true;
            *l = Later { at: now, ..Default::default() };
            let Some(title) = self.later_named(&id) else { continue };
            let seen = self.looks_at(&id, window) || self.sees_swarm(&id, window);
            if let Some(known) = self.saved.chats.iter().find(|k| k.id == id).cloned() {
                self.saved.touch(known);
                self.save(window, cx);
            }
            // The question itself is told right after this, on both.
            asks.iter().for_each(|a| _ = self.parts.work.told.remove(a));
            let question = asks.iter().find_map(|a| Some(a.split_once('/')?.0.to_string()));
            let at = if self.board.find(&id).is_some() { format!("team/{id}") } else { format!("chat/{id}") };
            let own = if at.starts_with("chat/") { id.as_str() } else { "" };
            match why {
                Wake::Asks => {
                    if question.is_none() {
                        self.tell_windows(&id, &title, News::Asks, seen, cx);
                    }
                    self.ring(at, question.as_deref().unwrap_or(own), &title, News::Asks, window, cx);
                }
                Wake::Failed => {
                    self.tell_windows(&id, &title, News::Failed, seen, cx);
                    self.ring(at, own, &title, News::Failed, window, cx);
                }
                Wake::Due if !seen => {
                    if let Some(l) = self.parts.work.kept.now.later.get_mut(&id) {
                        l.new = true;
                    }
                    let c = self.chat_mut(&id);
                    let works = c.as_ref().is_some_and(|c| c.running()) || self.board.find(&id).is_some_and(|s| s.active());
                    if let Some(c) = self.chat_mut(&id) {
                        c.news = Some(News::Back);
                    }
                    due.push((id, title, at, works, question.is_some()));
                }
                Wake::Due => {}
            }
        }
        self.later_tell(due, idle, window, cx);
        if changed {
            self.keep_work(window, cx);
        }
    }

    /// One notice for all that is back now, on the PC and on phones.
    fn later_tell(&mut self, due: Vec<(String, String, String, bool, bool)>, idle: u64, window: &mut Window, cx: &mut Context<Self>) {
        // Whoever just came to the PC needs no phone for it.
        let phones = idle >= HERE;
        match due.as_slice() {
            [] => {}
            [(id, title, at, works, asks)] => {
                if !asks {
                    self.tell_windows(id, title, News::Back, self.sees_list(window), cx);
                }
                if phones {
                    // A phone forgets what is said of a chat that is at work.
                    let (at, own) = if *works && !asks { ("work".to_string(), String::new()) } else { (at.clone(), if at.starts_with("chat/") { id.clone() } else { String::new() }) };
                    self.ring(at, &own, title, if *asks { News::Asks } else { News::Back }, window, cx);
                }
            }
            all => {
                let title = format!("{} chats and swarms are back", all.len());
                if wanted(News::Back, self.sees_list(window), self.saved.notices) {
                    self.notice(DUE, &title, News::Back.text(), vec![], cx);
                }
                if phones {
                    self.ring("work".into(), "", &title, News::Back, window, cx);
                }
            }
        }
    }

    pub(super) fn later_ask(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.later_named(id).is_none() {
            return self.say(NONE, window, cx);
        }
        self.parts.work.asking = Some(id.into());
        cx.notify();
    }

    /// From Ctrl+K, about what is on screen. In the chat of a swarm's agent that is the swarm.
    pub(super) fn later_ask_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.board.shown.clone().filter(|_| self.page == Page::Swarm);
        let swarm = shown.or_else(|| self.chat().and_then(|c| place(&c.known.swarm)).map(|p| p.0.to_string()));
        let id = swarm.unwrap_or_else(|| self.current.clone());
        self.later_ask(&id, window, cx);
    }

    pub(super) fn later_rows(&self, chat: &str, rows: Rows) -> Rows {
        let id = chat.to_string();
        rows.add("Set aside…", move |this, window, cx| this.later_ask(&id, window, cx))
    }

    pub(super) fn later_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.parts.work.asking.clone()?;
        let title = self.later_named(&id)?;
        let now = now();
        let lines = self.later_choices(&id, false).into_iter().map(|c| {
            let (id, pick) = (id.clone(), c.pick);
            let when = match &c.until {
                Some(Until::At(at)) => clock(*at, now),
                _ => String::new(),
            };
            let about = (pick == "keep").then(|| small().child("It stays on Needs you until you tick it off."));
            let last = c.until.is_none();
            keyed(row().id(SharedString::from(format!("later-{pick}"))))
                .test_support()
                .aria_label(if when.is_empty() { c.name.to_string() } else { format!("{}, {when}", c.name) })
                .role(Role::Button)
                .min_h(px(36.))
                .px(px(10.))
                .py(px(6.))
                .gap_2()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(HOVER)))
                .when(last, |d| d.mt(px(8.)))
                .child(col().flex_1().min_w_0().child(c.name).children(about))
                .child(small().flex_none().child(when))
                .on_click(once(cx, move |this, window, cx| {
                    this.parts.work.asking = None;
                    // So that the keys of the page go on working.
                    if this.page == PAGE {
                        window.focus(&this.focus, cx);
                    }
                    match this.later_pick(&id, pick, false, window, cx) {
                        Ok(said) if said.is_empty() => {}
                        Ok(said) => this.say(said, window, cx),
                        Err(why) => this.fail(why, window, cx),
                    }
                    cx.notify();
                }))
        });
        let lines: Vec<_> = lines.collect();
        Some(self.modal(420., "Set aside", title, body("later").gap_0().children(lines), foot().justify_end().child(self.cancel("Cancel", cx)), cx))
    }

    /// For a phone: the lines to choose from.
    pub(super) fn later_told(&self, id: &str) -> Result<serde_json::Value, String> {
        self.later_named(id).ok_or("This is no longer in the list.")?;
        let now = now();
        let line = |c: Choice| {
            let about = match &c.until {
                Some(Until::At(at)) => clock(*at, now),
                _ if c.pick == "keep" => "It stays on Needs you until you tick it off".into(),
                _ => String::new(),
            };
            serde_json::json!({ "id": c.pick, "name": c.name, "about": about })
        };
        Ok(serde_json::json!({ "all": self.later_choices(id, true).into_iter().map(line).collect::<Vec<_>>() }))
    }

    pub(super) fn later_from_phone(&mut self, id: &str, pick: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<serde_json::Value, String> {
        let said = self.later_pick(id, pick, true, window, cx)?;
        Ok(serde_json::json!({ "said": said, "away": self.later_aside(id) }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Later, Until, Wake, choices, here, left, wake};
    use crate::jobs::rules::{HOUR, MINUTE};
    use crate::work::{How, Over};
    use serde_json::json;

    const DAY: u64 = 24 * HOUR;

    /// A clock on the wall that is an hour ahead of the world's.
    fn wall(at: u64) -> i64 {
        (at / 1000) as i64 + 3600
    }

    /// The moment at which that clock shows this on the tenth day.
    fn at(hour: u64, minute: u64) -> u64 {
        10 * DAY + hour * HOUR + minute * MINUTE - HOUR
    }

    #[test]
    fn what_can_be_chosen_goes_by_the_clock() {
        let all = |now, had: Option<&Later>| choices(now, &wall, false, had).into_iter().map(|c| (c.pick, c.until)).collect::<Vec<_>>();
        let (evening, morning) = (Until::At(at(20, 0)), Until::At(at(33, 0)));
        assert_eq!(all(at(14, 0), None), [("hour", Some(Until::At(at(15, 0)))), ("evening", Some(evening)), ("morning", Some(morning)), ("pc", Some(Until::Pc)), ("keep", None)]);
        let picks = |now| all(now, None).iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!([picks(at(18, 59)).len(), picks(at(19, 0)).len(), picks(at(4, 59)).len(), picks(at(5, 0)).len()], [5, 4, 4, 5]);
        // Before the sun is up, the morning is that of the same day.
        assert_eq!((all(at(4, 59), None)[1].1.clone(), all(at(23, 30), None)[1].1.clone()), (Some(Until::At(at(9, 0))), Some(Until::At(at(33, 0)))));
        let had = |until| all(at(14, 0), Some(&Later { until, ..Default::default() })).last().unwrap().0;
        assert_eq!([had(Some(Until::Pc)), had(None)], ["back", "done"]);
    }

    #[test]
    fn it_comes_back_when_it_is_due_or_needs_the_person() {
        let l = Later { at: 100, until: Some(Until::At(500)), seen: ["c/1".to_string()].into(), ..Default::default() };
        let over = |how, at| Over { how, at, why: String::new(), said: String::new(), turn: 0 };
        let asks = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!([wake(&l, &[], None, 499, true), wake(&l, &[], None, 500, false)], [None, Some(Wake::Due)]);
        assert_eq!([wake(&l, &asks(&["c/1"]), None, 200, false), wake(&l, &asks(&["c/1", "c/2"]), None, 200, false)], [None, Some(Wake::Asks)]);
        // What was wrong before is no news.
        let ended = [over(How::Failed, 90), over(How::Done, 200), over(How::Failed, 200), over(How::Refused, 200)];
        assert_eq!(ended.each_ref().map(|o| wake(&l, &[], Some(o), 200, false)), [None, None, Some(Wake::Failed), Some(Wake::Failed)]);
        let pc = Later { until: Some(Until::Pc), ..l.clone() };
        assert_eq!([wake(&pc, &[], None, 9_000_000, false), wake(&pc, &[], None, 200, true)], [None, Some(Wake::Due)]);
        assert_eq!(wake(&Later { until: None, ..l }, &asks(&["c/2"]), None, 900, true), None);
    }

    #[test]
    fn at_the_pc_means_that_they_came_to_it() {
        // Set on a phone, with nobody at the PC for hours.
        assert!(here(left(5, HOUR - 2000, 8 * HOUR, HOUR), HOUR - 1000, 500));
        // Set at the PC, and they went on working there.
        assert!(!here(left(5, HOUR, 500, HOUR + 2000), HOUR - 1000, 500));
        // They went for three minutes. While they are gone it waits.
        let gone = left(5, HOUR, 3 * MINUTE, HOUR + 2000);
        assert_eq!([here(gone, HOUR, 3 * MINUTE), here(gone, HOUR, 0)], [false, true]);
        // The PC slept.
        assert!(here(left(5, HOUR, 0, 9 * HOUR), 2 * HOUR, 0));
    }

    #[test]
    fn what_is_kept_can_be_read_again() {
        let all = [Later { at: 5, until: Some(Until::At(9)), new: false, seen: ["waits Limit".to_string()].into() }, Later { until: Some(Until::Pc), ..Default::default() }, Later { new: true, ..Default::default() }];
        assert_eq!(serde_json::to_value(&all[0]).unwrap(), json!({ "at": 5, "until": { "at": 9 }, "new": false, "seen": ["waits Limit"] }));
        assert_eq!(serde_json::to_value(&all[1]).unwrap()["until"], "pc");
        assert!(all.iter().all(|l| serde_json::from_str::<Later>(&serde_json::to_string(l).unwrap()).unwrap() == *l));
    }
}
