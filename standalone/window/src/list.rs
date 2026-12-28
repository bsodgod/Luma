//! The list of chats: which ones it shows, their names, and which stay on top.

use crate::Luma;
use crate::dialog::{body, foot};
use crate::look::*;
use crate::saved::Known;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

pub struct Naming {
    id: String,
    input: Entity<InputState>,
    _typing: Subscription,
}

/// The chats of a folder that are listed: the ones kept on top, then the latest. The one on screen is always there.
fn listed(all: &[Known], project: Option<&String>, current: &str, room: usize, hidden: impl Fn(&Known) -> bool) -> Vec<Known> {
    let here = || all.iter().filter(|c| c.own() && Some(&c.project) == project && (c.id == current || !hidden(c)));
    let (top, rest): (Vec<_>, Vec<_>) = here().partition(|c| c.pinned);
    let space = room.saturating_sub(top.len()).max(3);
    let far = rest.iter().skip(space).copied().find(|c| c.id == current);
    let near = rest.iter().take(if far.is_some() { space - 1 } else { space }).copied();
    top.iter().copied().chain(near).chain(far).cloned().collect()
}

impl Luma {
    pub fn listed_chats(&self, room: usize) -> Vec<Known> {
        listed(&self.saved.chats, self.saved.project.as_ref(), &self.current, room, |k| self.later_hides(k))
    }

    pub fn chats_here(&self) -> usize {
        self.saved.chats.iter().filter(|c| c.own() && Some(&c.project) == self.saved.project.as_ref()).count()
    }

    /// Changes what is remembered about a chat, open or not.
    pub fn alter(&mut self, id: &str, change: impl Fn(&mut Known), window: &mut Window, cx: &mut Context<Self>) {
        self.saved.chats.iter_mut().chain(self.chats.iter_mut().map(|c| &mut c.known)).filter(|k| k.id == id).for_each(change);
        self.save(window, cx);
        cx.notify();
    }

    pub fn pin_chat(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.alter(id, |k| k.pinned = on, window, cx);
    }

    pub fn name_chat(&mut self, known: &Known, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(known.title.clone()));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let _typing = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| if let InputEvent::PressEnter { .. } = event { this.named(window, cx) });
        self.naming = Some(Naming { id: known.id.clone(), input, _typing });
        cx.notify();
    }

    fn named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = &self.naming else { return };
        let (id, name) = (naming.id.clone(), naming.input.read(cx).value().trim().chars().take(60).collect::<String>());
        if !name.is_empty() {
            self.naming = None;
            self.alter(&id, |k| k.title = name.clone(), window, cx);
        }
    }

    pub fn naming_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let naming = self.naming.as_ref()?;
        let save = button("name-save", "Rename").primary().on_click(cx.listener(|this, _, window, cx| this.named(window, cx)));
        Some(self.modal(420., "Rename the chat", "", body("naming").child(Input::new(&naming.input)), foot().justify_end().child(self.cancel("Cancel", cx)).child(save), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::listed;
    use crate::saved::Known;

    #[test]
    fn the_kept_ones_come_first_and_the_open_one_is_there() {
        let all: Vec<_> = (0..9).map(|i| Known { id: i.to_string(), project: if i == 1 { "b" } else { "a" }.into(), pinned: i == 5, ..Known::default() }).collect();
        let ids = |project: &str, current: &str, room| listed(&all, Some(&project.to_string()), current, room, |k| k.id == "7").iter().map(|k| k.id.clone()).collect::<Vec<_>>().join("");
        assert_eq!(ids("a", "0", 4), "5023");
        assert_eq!(ids("a", "8", 4), "5028");
        assert_eq!(ids("b", "0", 4), "1");
        assert_eq!(ids("a", "0", 1), "5023");
        // One that was set aside is there only while it is on screen.
        assert_eq!([ids("a", "0", 9), ids("a", "7", 9)], ["5023468", "50234678"]);
    }
}
