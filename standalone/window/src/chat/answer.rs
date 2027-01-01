//! One message on screen: what the person said, and the answer to it.

use super::again::meaning;
use super::pictures::thumbs;
use super::{End, Tool, ToolState, WIDTH};
use crate::Luma;
use crate::features;
use crate::graph::ink;
use crate::look::*;
use crate::menu::{Aim, aimed};
use crate::steps::quoted;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

impl Luma {
    pub(super) fn message(&mut self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let words = self.goto_words(i, cx);
        let marked = self.trail_view(i, &words, cx);
        let Some(m) = self.chat().and_then(|c| c.messages.get(i)) else { return div().into_any_element() };
        let running = m.end == End::Running;
        // What an agent did cannot be changed from its chat.
        let own = self.chat().is_some_and(|c| c.agent.is_none());
        let (new, cached, out) = m.tokens;
        let color = maker(&m.model);
        let head = row()
            .gap_2()
            .pb_1()
            .min_h(px(24.))
            .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(color)).child(m.model.rsplit('/').next().unwrap_or_default().to_string()))
            .child(div().flex_1())
            .when(new + cached + out > 0, |d| d.child(small().text_size(px(11.)).child(format!("{} in, {} cached, {} out", count(new), count(cached), count(out)))))
            .when(!m.reply.is_empty() && !running, |d| d.child(Clipboard::new(("copy", i)).value(m.reply.clone()).tooltip("Copy reply")))
            .children(self.fork_button(i, cx))
            .when(!running && features::ALL.iter().any(|f| f.answer_menu.is_some()), |d| {
                let view = cx.entity();
                let more = Button::new(("more", i)).ghost().xsmall().icon(IconName::Ellipsis).tooltip("More").accessibility_label("More for this answer");
                d.child(more.dropdown_menu(move |menu, _, cx| Self::answer_menu(&view, i, menu, cx)))
            });

        let tools = (!m.tools.is_empty()).then(|| {
            let line = |t: &Tool| {
                let failed = t.state == ToolState::Failed;
                let head = |d: Div, text: &str| d.when(failed, |d| d.text_color(rgb(BAD))).child(if failed { format!("{text} (failed)") } else { text.into() });
                // What it really was stands under what the model says of it.
                let title = if t.says.is_empty() { head(mono(), &t.whole()) } else { col().child(head(div().text_size(px(13.)).text_color(rgb(SOFT)), &quoted(&t.says))).child(mono().child(t.whole())) };
                let said = (!t.said.is_empty()).then(|| mono().px_2().py_1().rounded(px(6.)).bg(rgb(INSET)).text_color(rgb(SOFT)).child(t.said.clone()));
                col().gap_1().child(title).children(said)
            };
            col()
                .pb_2()
                .child(
                    keyed(small().id(("tools", i)))
                        .test_support()
                        .aria_label(m.steps())
                        .aria_expanded(m.open)
                        // Who clicks it goes on typing in the box.
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .hover(|d| d.text_color(rgb(TEXT)))
                        .child(Icon::new(if m.open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall())
                        .child(div().truncate().child(m.steps()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = this.current.clone();
                            let Some(m) = this.chat_mut(&id).and_then(|c| c.messages.get_mut(i)) else { return };
                            m.open = !m.open;
                            this.scroller.update(cx, |s, cx| s.remeasure_items(i..i + 1, cx));
                            cx.notify();
                        })),
                )
                .when(m.open, |d| d.child(col().pt_1().pl_5().gap_1().children(m.tools.iter().map(line))))
        });
        // What it means comes first; what the service said is for those who want to look it up.
        let failed_so = m.error.clone().map(|e| {
            let said = small().when(m.end == End::Failed, |d| d.child(e.clone()));
            col().pt_1().gap_1().child(div().text_color(rgb(BAD)).child(if m.end == End::Failed { meaning(m.code, &e).into() } else { e })).child(said)
        });
        let key: SharedString = format!("{}-{i}", self.current).into();
        let wide = if self.beside_wide() > 0. { self.beside_wide() } else { Room::now().page };
        let asks = self.first_ask(&m.asks, wide.min(WIDTH.into()), cx);
        let waiting = !asks.is_empty();
        let view = cx.weak_entity();
        let open = move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.goto_click(i, url, window, cx));
        };
        let answer = col()
            .mt_3()
            .pl_4()
            .border_l_2()
            .border_color(ink(color, if running { 1. } else { 0.45 }))
            .child(head)
            .children(m.notes.iter().map(|n| small().pb_1().child(n.clone())))
            .children(self.thoughts_view(i, m, cx))
            .children(tools)
            .when(!words.is_empty(), |d| d.child(marked.map_or_else(|| TextView::markdown(key.clone(), words), |state| TextView::new(&state)).selectable(true).on_link_click(open).link_tooltip(self.goto_hint(i))))
            .children(self.shelf_under(i, cx))
            .children(asks)
            .when(running && !waiting, |d| d.child(row().gap_2().pt_1().text_color(rgb(DIM)).children(self.wisp_works()).child("Working")))
            .children(failed_so)
            .children(m.ending().map(|e| small().pt_1().child(e)))
            .children(features::ALL.iter().filter_map(|f| f.under_answer).filter_map(|draw| draw(self, i, cx)))
            .when(own, |d| d.children(self.changes_row(i, cx)).children(self.ran_row(i, cx)).children(self.ways_on(i, cx)));
        let free = own && self.chat().is_some_and(|c| !c.running() && !c.loading && !c.shortening && !self.in_swarm(c));
        let edit = free.then(|| div().flex_none().invisible().group_hover("asked", |d| d.visible()).child(Button::new(("edit", i)).ghost().small().label("Edit").tooltip("Go back to here and say something else").on_click(cx.listener(move |this, _, window, cx| this.edit_message(i, window, cx)))));
        let fork = self.fork_asked(i, cx).map(|b| div().flex_none().invisible().group_hover("asked", |d| d.visible()).child(b));
        let (start, more) = first_part(&m.prompt, LENGTHY);
        let rest = rest_of(more).map(|rest| {
            let copy = button("copy-asked", "Copy all").ghost().on_click(cx.listener(move |this, _, window, cx| {
                if let Some(text) = this.chat().and_then(|c| c.messages.get(i)).map(|m| m.prompt.to_string()) {
                    this.copy(text, window, cx);
                }
            }));
            row().flex_wrap().gap_2().pt_2().child(small().child(rest)).child(copy)
        });
        let words = (!m.prompt.is_empty()).then(|| div().min_w_0().max_w(px(580.)).px_4().py_2().rounded(px(10.)).bg(rgb(HOVER)).child(self.own_words(i, &key, start)).children(rest));
        let pictures = (!m.pictures.is_empty()).then(|| row().flex_wrap().justify_end().gap_2().pb_1().children(thumbs(&m.pictures, 120.)));
        let asked = col().group("asked").items_end().children(pictures).child(row().w_full().justify_end().gap_2().children(fork).children(edit).children(words));
        // The one that was looked for.
        let found = self.found.as_ref().is_some_and(|(chat, at)| *at == i && *chat == self.current);
        row()
            .justify_center()
            .px_6()
            .when(found, |d| d.bg(ink(LIGHT, 0.05)))
            .child(col().w_full().max_w(WIDTH).pt_5().child(asked).child(aimed(answer, Aim::Answer(i), cx)))
            .into_any_element()
    }
}
