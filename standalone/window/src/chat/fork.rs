//! A fork: a new chat that begins with what was said in another one up to some message. That one stays as it is.
//!
//! OMP copies the whole conversation and forgets across a restart where the copy goes on from. So Luma notes the first
//! message that is left out (`Known::cut`), until the copy has a message of its own.

use super::again::{Place, back};
use super::start::{Source, at_place};
use super::{Chat, Message};
use crate::features::{BARE, Feature};
use crate::menu::Rows;
use crate::saved::Known;
use crate::Luma;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::Icon;
use gpui_kit::*;

pub const FEATURE: Feature = Feature {
    id: "fork",
    deeds: &[("fork", "Fork this chat", "", Luma::fork_here)],
    answer_menu: Some(Luma::fork_rows),
    ..BARE
};

const ABOUT: &str = "Fork: go on from here in a new chat. This one stays as it is.";
const NOT_NOW: &str = "This chat cannot be forked now. It needs an answer first, and has to be at rest.";
const LOST: &str = "OMP's copy of the chat does not have the message to fork from.";
const NAMED: &str = "Fork: ";

/// The name of a fork. That of a fork's fork does not grow.
fn name(of: &str) -> String {
    let of = of.trim_start_matches(NAMED);
    format!("{NAMED}{}", if of.is_empty() { "New chat" } else { of }).chars().take(60).collect()
}

/// What a fork takes over: all that the person chose, but not what belongs to the one chat alone. Using the computer is
/// allowed anew for each.
fn child(of: &Known) -> Known {
    Known { id: uuid::Uuid::new_v4().to_string(), title: name(&of.title), pinned: false, foreign: false, agent: String::new(), origin: String::new(), computer: false, cut: String::new(), ..of.clone() }
}

impl Chat {
    /// Leaves out of what OMP `said` what a fork goes on without, and notes that for its first message. Says whether the
    /// chat is a fork that was just made.
    pub(super) fn trim(&mut self, said: &mut Vec<Message>) -> Result<bool, String> {
        let before = match &self.source {
            Some(source) => source.before.clone(),
            None => Some(Place::Entry(self.known.cut.clone())).filter(|_| !self.known.cut.is_empty()),
        };
        let at = before.as_ref().and_then(|place| at_place(said, place));
        // It would silently go on with all that was to be left out.
        if at.is_none() && matches!(before, Some(Place::Said(..))) {
            return Err(LOST.into());
        }
        self.known.cut = at.map(|i| said[i].entry.clone()).unwrap_or_default();
        if let Some(i) = at {
            self.back = Some(Place::Entry(self.known.cut.clone()));
            said.truncate(i);
        }
        Ok(self.source.take().is_some())
    }

    /// Whether a fork can begin with the first `keep` messages: OMP has something of them, and writes nothing now.
    fn forks_at(&self, keep: usize) -> bool {
        !self.running() && keep <= self.messages.len() && self.messages.iter().take(keep).any(Message::heard)
    }
}

impl Luma {
    fn forks(&self, chat: &Chat, keep: usize) -> bool {
        let known = &chat.known;
        known.own() && !known.bare && known.origin != crate::chief::FEATURE.id && chat.agent.is_none() && !chat.loading && !chat.shortening && !self.in_swarm(chat) && chat.forks_at(keep)
    }

    /// Opens a new chat with the first `keep` messages of the one on screen. With `edit` the box gets the one after them.
    fn fork(&mut self, keep: usize, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat().filter(|c| self.forks(c, keep)) else { return self.say(NOT_NOW, window, cx) };
        let known = child(&chat.known);
        let draft = chat.messages.get(keep).filter(|_| edit).map(|m| back(m, Default::default())).unwrap_or_default();
        let source = Some(Source { chat: chat.known.id.clone(), before: chat.place(keep) });
        self.settle_quote(window, cx);
        self.keep(Chat { known: known.clone(), source, draft, loading: true, ..Default::default() });
        self.turn_to(known.id.clone(), window, cx);
        self.load(known, window, cx);
        self.show_chat(window, cx);
    }

    /// With all of it.
    pub(super) fn fork_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keep = self.chat().map_or(0, |c| c.messages.len());
        self.fork(keep, false, window, cx);
    }

    /// The fork is there: now it is one of the person's chats, also after a restart.
    pub(super) fn forked(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(known) = self.chat_mut(id).map(|c| c.known.clone()) else { return };
        let words = format!("“{}” is a copy up to here. The other chat stays as it is.", known.title);
        self.saved.touch(known);
        self.save(window, cx);
        self.say(words, window, cx);
    }

    fn fork_rows(&self, at: usize, rows: Rows) -> Rows {
        if !self.chat().is_some_and(|c| self.forks(c, at + 1)) {
            return rows;
        }
        rows.add("Fork from here", move |this, window, cx| this.fork(at + 1, false, window, cx))
    }

    /// The button at an answer.
    pub(super) fn fork_button(&self, i: usize, cx: &mut Context<Self>) -> Option<Button> {
        self.chat().filter(|c| self.forks(c, i + 1))?;
        let icon = Icon::empty().path("icons/git-fork.svg");
        Some(Button::new(("fork", i)).ghost().xsmall().icon(icon).tooltip(ABOUT).accessibility_label("Fork from here").on_click(cx.listener(move |this, click: &ClickEvent, window, cx| if click.click_count() < 2 { this.fork(i + 1, false, window, cx) })))
    }

    /// The button at one of the person's messages, which the fork goes on with in other words.
    pub(super) fn fork_asked(&self, i: usize, cx: &mut Context<Self>) -> Option<Button> {
        self.chat().filter(|c| self.forks(c, i) && c.messages[i].heard())?;
        Some(Button::new(("fork-asked", i)).ghost().small().label("Fork").tooltip("Say something else here in a new chat. This one stays as it is.").on_click(cx.listener(move |this, click: &ClickEvent, window, cx| if click.click_count() < 2 { this.fork(i, true, window, cx) })))
    }
}

#[cfg(test)]
mod tests {
    use super::{Chat, Known, Message, Place, Source, child, name};
    use crate::chat::End;
    use crate::omp::Mode;

    fn said(all: &[(&str, &str)]) -> Vec<Message> {
        all.iter().map(|(entry, prompt)| Message { prompt: prompt.to_string().into(), taken: Some(prompt.to_string().into()), entry: entry.to_string(), end: End::Done, ..Default::default() }).collect()
    }

    fn all() -> Vec<Message> {
        said(&[("a", "one"), ("b", "go on"), ("c", "go on"), ("d", "two")])
    }

    fn forked(before: Option<Place>) -> Chat {
        Chat { source: Some(Source { chat: "old".into(), before }), ..Default::default() }
    }

    #[test]
    fn a_fork_has_what_was_said_up_to_there() {
        let old = Chat { messages: all(), ..Default::default() };
        for (keep, cut) in [(1, "b"), (2, "c"), (3, "d")] {
            let (mut fork, mut copy) = (forked(old.place(keep)), all());
            assert_eq!((fork.trim(&mut copy), copy.len(), fork.known.cut.as_str()), (Ok(true), keep, cut));
            assert!(fork.back == Some(Place::Entry(cut.into())) && fork.source.is_none());
        }
        // All of it: OMP has nowhere to go back to.
        let (mut fork, mut copy) = (forked(old.place(4)), all());
        assert_eq!((fork.trim(&mut copy), copy.len(), fork.known.cut.as_str(), fork.back.is_none()), (Ok(true), 4, "", true));
    }

    #[test]
    fn a_fork_without_a_message_is_the_same_after_a_restart() {
        let again = || Chat { known: Known { cut: "c".into(), ..Default::default() }, ..Default::default() };
        let (mut fork, mut copy) = (again(), all());
        assert_eq!((fork.trim(&mut copy), copy.len()), (Ok(false), 2));
        assert!(fork.back == Some(Place::Entry("c".into())));
        // It went on, so that message is not on its way any more.
        let (mut fork, mut copy) = (again(), said(&[("a", "one"), ("b", "go on"), ("e", "other")]));
        assert_eq!((fork.trim(&mut copy), copy.len(), fork.known.cut.as_str(), fork.back.is_none()), (Ok(false), 3, "", true));
        // Any other chat is left alone.
        let (mut plain, mut copy) = (Chat::default(), all());
        assert_eq!((plain.trim(&mut copy), copy.len(), plain.back.is_none()), (Ok(false), 4, true));
    }

    #[test]
    fn what_cannot_be_found_is_not_passed_over() {
        let (mut fork, mut copy) = (forked(Some(Place::Said("gone".into(), 0))), all());
        assert!(fork.trim(&mut copy).is_err() && copy.len() == 4 && fork.source.is_some());
    }

    #[test]
    fn only_a_chat_at_rest_can_be_forked() {
        let mut chat = Chat { messages: all(), ..Default::default() };
        assert_eq!([0, 1, 4, 5].map(|keep| chat.forks_at(keep)), [false, true, true, false]);
        chat.prompt = Some("1".into());
        assert!(!chat.forks_at(1));
        chat.prompt = None;
        chat.messages.iter_mut().for_each(|m| m.taken = None);
        assert!(!chat.forks_at(3));
    }

    #[test]
    fn a_fork_takes_over_what_the_person_chose() {
        let old = Known { id: "old".into(), title: "Parser".into(), project: "p".into(), model: "a/b".into(), mode: Mode::Full, pinned: true, computer: true, origin: "doors".into(), cut: "x".into(), ..Default::default() };
        let new = child(&old);
        assert_eq!((new.title.as_str(), new.project.as_str(), new.model.as_str(), new.mode), ("Fork: Parser", "p", "a/b", Mode::Full));
        assert!(new.id != old.id && !new.pinned && !new.computer && new.origin.is_empty() && new.cut.is_empty());
        assert_eq!((name("Fork: Parser"), name(""), name(&"é".repeat(99)).chars().count()), ("Fork: Parser".into(), "Fork: New chat".into(), 60));
    }
}
