//! Luma next to the clock: it stays there when its window is closed, and says how much is at work.

mod draw;
pub mod sign;

use crate::work::Group;
use crate::{Luma, desk};
use futures::StreamExt as _;
use gpui_kit::{Context, Window};
use sign::{Look, Wish};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Chat,
    Swarm,
    List,
}

/// A chat, a swarm or a list that works or waits for an answer.
struct Work {
    id: String,
    title: String,
    kind: Kind,
    asks: bool,
}

/// How the sign looks for all this.
fn look(on: bool, mut work: Vec<Work>) -> Look {
    let some = |n: usize, one: &str, more: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { more }));
    let count = |kind: Kind| work.iter().filter(|w| !w.asks && w.kind == kind).count();
    let asks = work.iter().filter(|w| w.asks).count();
    let busy: Vec<_> = [some(count(Kind::Chat), "chat", "chats"), some(count(Kind::Swarm), "swarm", "swarms"), some(count(Kind::List), "list", "lists")].into_iter().flatten().collect();
    let busy = busy.split_last().map(|(last, first)| if first.is_empty() { format!("{last} at work") } else { format!("{} and {last} at work", first.join(", ")) });
    let said: Vec<_> = [busy, some(asks, "needs your answer", "need your answer")].into_iter().flatten().collect();
    let words = if said.is_empty() { "Luma".into() } else { format!("Luma: {}", said.join(", ")) };
    let count = work.len();
    work.sort_by_key(|w| !w.asks);
    let line = |w: Work| {
        let title = if w.title.is_empty() { "New chat" } else { &w.title };
        let short: String = title.chars().take(40).collect();
        let more = if short.len() < title.len() { "…" } else { "" };
        // What follows the tab stands in a column of its own.
        (w.id, format!("{}{short}{more}\t{}", match w.kind { Kind::Chat => "", Kind::Swarm => "Swarm: ", Kind::List => "List: " }, if w.asks { "needs your answer" } else { "at work" }))
    };
    Look { on, count, asks: asks > 0, words, work: work.into_iter().take(5).map(line).collect() }
}

impl Luma {
    pub fn start_sign(&self, window: &Window, cx: &mut Context<Self>) {
        let mut wishes = sign::start();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(wish) = wishes.next().await {
                if this.update_in(cx, |this, window, cx| this.sign_clicked(wish, window, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        self.show_sign();
    }

    /// Brings the sign up to date.
    pub fn show_sign(&self) {
        let work = self.rows().into_iter().filter(|r| matches!(r.group, Group::Asks | Group::Works));
        let work = work.map(|r| Work { id: r.id, title: r.title, kind: if r.own { Kind::List } else if r.swarm { Kind::Swarm } else { Kind::Chat }, asks: r.group == Group::Asks });
        sign::show(look(self.saved.tray, work.collect()));
    }

    fn sign_clicked(&mut self, wish: Wish, window: &mut Window, cx: &mut Context<Self>) {
        match wish {
            Wish::Open => {}
            // A dialog belongs to the folder and the page it was opened on.
            Wish::New | Wish::Show(_) if self.dialog_open => self.say("Close the dialog first.", window, cx),
            Wish::New => self.new_chat(window, cx),
            Wish::Show(id) => self.open_work(&id, window, cx),
            Wish::Quit => return self.quit(window, cx),
        }
        desk::come_back(window, cx);
        cx.notify();
    }

    /// Ends Luma. If something would be stopped or lost it asks first, and the question has to be seen.
    pub fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(window, cx) {
            window.remove_window();
        } else {
            desk::come_back(window, cx);
        }
    }

    /// The window was closed. Says whether Luma ends with it.
    pub fn closed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.saved.tray {
            return self.may_close(window, cx);
        }
        self.voice.out_of_sight();
        if !sign::there() {
            // Without the sign there would be no way back.
            window.minimize_window();
            return false;
        }
        desk::hide(cx);
        if !std::mem::replace(&mut self.saved.tray_told, true) {
            let body = "It is next to the clock, perhaps behind the small arrow. A click brings it back, and a right click lets you quit it.";
            self.notice("tray", "Luma is still running", body, vec![], cx);
            self.save(window, cx);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Work, look};

    fn work(id: &str, swarm: bool, asks: bool) -> Work {
        Work { id: id.into(), title: format!("Title {id}"), kind: if swarm { Kind::Swarm } else { Kind::Chat }, asks }
    }

    #[test]
    fn the_sign_says_what_goes_on() {
        let said = |all: Vec<Work>| { let look = look(true, all); (look.count, look.asks, look.words) };
        assert_eq!(said(vec![]), (0, false, "Luma".into()));
        assert_eq!(said(vec![work("a", false, false)]), (1, false, "Luma: 1 chat at work".into()));
        assert_eq!(said(vec![work("a", false, false), work("b", false, false), work("c", true, false)]), (3, false, "Luma: 2 chats and 1 swarm at work".into()));
        assert_eq!(said(vec![work("a", false, true), work("b", true, false)]), (2, true, "Luma: 1 swarm at work, 1 needs your answer".into()));
        assert_eq!(said(vec![work("a", false, true), work("b", true, true)]), (2, true, "Luma: 2 need your answer".into()));
    }

    #[test]
    fn a_list_is_no_chat() {
        let list = || Work { kind: Kind::List, ..work("l", false, false) };
        let look = look(true, vec![list()]);
        assert_eq!((look.words.as_str(), look.work[0].1.as_str()), ("Luma: 1 list at work", "List: Title l\tat work"));
        assert_eq!(super::look(true, vec![list(), work("a", false, false)]).words, "Luma: 1 chat and 1 list at work");
        assert_eq!(super::look(true, vec![list(), work("a", false, false), work("b", true, false)]).words, "Luma: 1 chat, 1 swarm and 1 list at work");
    }

    #[test]
    fn what_waits_comes_first_in_a_short_menu() {
        let all = vec![work("a", false, false), work("b", true, false), work("c", false, true), work("d", false, false), work("e", false, false), work("f", true, true)];
        let menu = look(true, all).work;
        assert_eq!(menu.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), ["c", "f", "a", "b", "d"]);
        assert_eq!([&menu[1].1, &menu[2].1], ["Swarm: Title f\tneeds your answer", "Title a\tat work"]);
        let long = look(true, vec![Work { title: "ä".repeat(60), ..work("g", false, false) }]).work;
        assert_eq!(long[0].1, format!("{}…\tat work", "ä".repeat(40)));
    }
}
