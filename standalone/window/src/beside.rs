//! The chat next to a page, with a divider to drag. On the Swarm page the chat of an agent stands there, on the right.

use crate::look::*;
use crate::saved::Known;
use crate::{Page, Luma};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::prelude::*;
use gpui_kit::*;

const LEAST: f32 = 340.;
/// With less than this left for the page, there is only room for one of them.
const PAGE: f32 = 300.;

/// How wide the chat is: what was asked for, as long as the page keeps its share.
fn wide(asked: f32, room: Room) -> f32 {
    asked.min(room.window - room.rail() - 420.).max(LEAST)
}

/// How wide the chat of an agent is, for its share of the page. Both sides keep room.
fn half(share: f32, room: Room) -> f32 {
    let all = room.window - room.rail();
    let share = if share > 0. { share } else { 0.5 };
    (all * share).min(all - PAGE).max(LEAST)
}

/// The chat of an agent beside the swarm, and the one that was on screen before.
pub struct Side {
    chat: String,
    before: String,
}

pub fn fits(room: Room) -> bool {
    room.window - room.rail() - LEAST >= PAGE
}

impl Luma {
    /// The chat is shown next to the page.
    pub fn beside(&self) -> bool {
        self.agent_side() || self.saved.beside && self.page != Page::Chat && fits(Room::now())
    }

    /// The chat of an agent is shown next to the swarm.
    pub fn agent_side(&self) -> bool {
        self.page == Page::Swarm && self.swarm.side.as_ref().is_some_and(|s| s.chat == self.current) && fits(Room::now())
    }

    /// Shows a chat beside the swarm, or in place of it if there is no room for both.
    pub fn side_open(&mut self, known: Known, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent_side() && self.current == known.id {
            return;
        }
        let before = self.swarm.side.take().filter(|s| s.chat == self.current).map_or(self.current.clone(), |s| s.before);
        self.swarm.side = Some(Side { chat: known.id.clone(), before });
        self.open_chat(known, window, cx);
    }

    /// Goes back to the chat that was there before.
    pub fn side_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.swarm.side.take().filter(|s| s.chat == self.current) else { return };
        let page = self.page;
        match self.chat_mut(&side.before).map(|c| c.known.clone()).or_else(|| self.saved.chats.iter().find(|k| k.id == side.before).cloned()) {
            Some(known) => self.open_chat(known, window, cx),
            None => self.new_chat(window, cx),
        }
        self.page = page;
        cx.notify();
    }

    fn side_wide(&self) -> f32 {
        if self.agent_side() { half(self.saved.agent_wide, Room::now()) } else { wide(self.saved.beside_wide, Room::now()) }
    }

    /// What the chat takes from the page.
    pub fn beside_wide(&self) -> f32 {
        if self.beside() { self.side_wide() + 5. } else { 0. }
    }

    pub fn toggle_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.saved.beside = !self.saved.beside;
        self.save(window, cx);
        cx.notify();
    }

    /// The chat's side, and the divider.
    pub fn chat_side(&mut self, cx: &mut Context<Self>) -> Option<Vec<AnyElement>> {
        if !self.beside() {
            return None;
        }
        let agent = self.agent_side();
        let title = self.chat().map(|c| c.known.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| "New chat".into());
        let head = row()
            .flex_none()
            .h(px(44.))
            .px(px(14.))
            .gap(px(6.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(div().flex_none().max_w(relative(0.6)).truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title))
            .child(small().flex_1().min_w_0().truncate().children(self.agent_line()))
            .children(self.trail_button(cx))
            .map(|d| match agent {
                true => d.child(button("side-full", "Open in Chat").ghost().on_click(cx.listener(|this, _, window, cx| {
                    this.swarm.side = None;
                    this.go(Page::Chat, window, cx);
                }))),
                false => d.child(button("beside-new", "New").ghost().on_click(cx.listener(|this, _, window, cx| this.new_chat(window, cx)))),
            })
            .child(button("beside-close", "Close").ghost().on_click(cx.listener(|this, _, window, cx| if this.agent_side() { this.side_close(window, cx) } else { this.toggle_beside(window, cx) })));
        // The page beside it has a menu of its own.
        let view = cx.entity();
        let chat = div().id("beside-chat").flex_1().min_h_0().capture_any_mouse_down(cx.listener(|this, _, _, _| this.aim = None)).child(self.chat_page(cx)).context_menu(move |menu, _, cx| Self::row_menu(&view, menu, cx));
        let side = col().flex_none().w(px(self.side_wide())).h_full().child(head).child(chat);
        let divider = div()
            .id("divider")
            .test_support()
            .flex_none()
            .w(px(5.))
            .h_full()
            .border_l_1()
            .border_color(rgb(if self.pulling { LIGHT } else { LINE }))
            .cursor_col_resize()
            .hover(|d| d.bg(rgb(HOVER)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.pulling = true;
                cx.stop_propagation();
                cx.notify();
            }));
        let mut both = vec![side.into_any_element(), divider.into_any_element()];
        if agent {
            both.reverse();
        }
        Some(both)
    }

    pub fn pull(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pulling {
            return;
        }
        if e.pressed_button == Some(MouseButton::Left) {
            let (room, x) = (Room::now(), f32::from(e.position.x));
            if self.agent_side() {
                let all = room.window - room.rail();
                self.saved.agent_wide = half((room.window - x) / all, room) / all;
            } else {
                self.saved.beside_wide = wide(x - room.rail(), room);
            }
        } else {
            self.pulling = false;
            self.save(window, cx);
        }
        cx.notify();
    }

    pub fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.pulling) {
            self.save(window, cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fits, half, wide};
    use crate::look::Room;

    #[test]
    fn both_sides_keep_room() {
        let room = |window| Room { window, high: 700., page: 0. };
        assert_eq!([wide(0., room(1180.)), wide(500., room(1180.)), wide(2000., room(1180.)), wide(500., room(900.))], [340., 500., 552., 340.]);
        // An agent gets half of what is beside the sidebar, or what it was given.
        let all = 1180. - room(1180.).rail();
        assert_eq!([half(0., room(1180.)), half(0.4, room(1180.)), half(0.99, room(1180.)), half(0.01, room(1180.))], [all / 2., all * 0.4, all - 300., 340.]);
        assert_eq!([1180., 960., 700., 480.].map(|w| fits(room(w))), [true, true, false, false]);
    }
}
