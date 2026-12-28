//! The box a message is written in, and what belongs to the next one.

use super::{Chat, MODEL_GONE, WIDTH};
use crate::{Page, Luma, work};
use crate::look::*;
use crate::omp::Mode;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Textarea;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

impl Luma {
    pub(super) fn composer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model();
        let running = self.chat().is_some_and(Chat::running);
        // The agents of a swarm and those of a chat take a message too, while they can hear one.
        let member = self.chat().filter(|c| self.in_swarm(c));
        let hears = member.is_some_and(|c| self.watch_hears(c));
        let agent = self.chat().filter(|c| c.agent.is_some());
        let deaf = agent.and_then(|c| self.agent_deaf(c));
        let swarm = member.filter(|_| !hears).map(|c| self.watch_where(c)).or(deaf.map(Into::into));
        // The strip above says why.
        let barred = self.loaded && self.apikeys_could() && self.state.snapshot.choices().is_empty() && !self.state.snapshot.unlisted();
        let missing = swarm.or_else(|| model.is_none().then(|| if barred { "No model may answer." } else { self.no_model() }.into()));
        // It is in the way now, not only good to know.
        let holds = missing.is_some() && !self.boxed(cx).is_empty();
        let works = agent.is_some_and(|c| c.agent.as_ref().is_some_and(|a| a.works));
        let ready = hears || (works || model.is_some()) && deaf.is_none() && self.chat().is_some_and(|c| !c.loading && !self.in_swarm(c));
        let busy = running && !hears || self.chat().is_some_and(|c| c.shortening);
        let halt = agent.filter(|c| self.agent_stops(c)).map(|_| button("stop", "Stop").outline().on_click(cx.listener(|this, _, window, cx| this.agent_stop(window, cx))));
        let stop = halt.or_else(|| (busy || running).then(|| button("stop", "Stop").outline().on_click(cx.listener(|this, _, window, cx| this.stop(this.current.clone(), window, cx)))));
        // While an answer runs, Stop is what one looks for first.
        let when = match busy {
            true if running => "Waits for the end of this answer. Ctrl+Enter puts it into the answer at once.",
            true => "Waits until the chat has room again.",
            false if works || hears => "The agent reads this before its next step.",
            false => "Enter",
        };
        let send = button("send", if busy { "Send next" } else { "Send" }).map(|b| if busy { b.ghost() } else { b.primary() }).disabled(!ready).tooltip(when).on_click(cx.listener(|this, _, window, cx| this.send(false, window, cx)));
        let send = (!busy || ready).then_some(send);
        let attach = Button::new("attach").ghost().small().icon(Icon::empty().path("icons/paperclip.svg")).tooltip("Add a picture or a file").accessibility_label("Add a picture or a file").disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.pick_files(window, cx)));
        let view = cx.weak_entity();
        let paste = move |item: &ClipboardItem, window: &mut Window, cx: &mut App| view.update(cx, |this, cx| this.paste(item, window, cx)).unwrap_or(false);
        let lines: Vec<_> = self.todo_lines(cx).into_iter().chain(self.aside_lines(cx)).chain(self.shortening_line()).chain(self.left_line(cx)).chain(self.waiting_lines(cx)).chain(self.drawn(|f| f.over_box, cx)).collect();
        let lines = if lines.is_empty() { self.market_offer(cx).into_iter().collect() } else { lines };
        let strip = (!lines.is_empty()).then(|| col().id("strip").w_full().max_w(WIDTH - px(24.)).max_h(px(Room::now().high * 0.4)).overflow_y_scroll().px_3().py_1().rounded_t(px(10.)).border_1().border_b_0().border_color(rgb(LINE)).bg(rgb(RAIL)).children(lines));
        // Not over what is said there.
        let sits = self.wisp_sits().filter(|_| strip.is_none());
        let choices = row().flex_1().min_w_0().flex_wrap().gap_1().children(self.picker()).children(self.effort_picker(cx)).children(self.fast_button(cx)).children(self.mode_picker(cx)).children(self.fill_ring(cx)).children(missing.map(|text| small().min_w_0().px_2().when(holds, |d| d.text_color(rgb(WAIT))).child(text)));
        col().items_center().px_6().pb_4().pt_3().children(strip).child(
            col()
                .relative()
                .w_full()
                .max_w(WIDTH)
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(EDGE))
                .bg(rgb(RAISED))
                .p_2()
                .children(sits)
                .children(self.voice_strip(cx))
                .children(self.quote_rows(cx))
                .children(self.drafted_pictures(cx))
                .child(Textarea::new(&self.input).appearance(false).on_paste(paste))
                .child(row().items_end().gap_1().pt_1().child(choices).child(row().flex_none().gap_1().children(self.aside_button(cx)).children(self.drawn(|f| f.in_box, cx)).child(attach).child(self.mic(cx)).children(stop).children(send))),
        )
    }

    /// A letter typed after a click on the messages goes into the box. What is highlighted there can still be copied, and
    /// Enter alone sends nothing.
    pub fn type_on(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let free = self.focus.is_focused(window) || window.focused(cx).is_none() || window.context_stack().iter().any(|c| c.contains("TextView"));
        // The page of what waits has letters of its own.
        let here = (self.page == Page::Chat || self.beside() && self.page != work::PAGE) && !self.dialog_open && self.palette.is_none() && !self.quoting_reply(cx);
        let Some(letter) = typed(key).filter(|_| free && here && self.chat().is_some()) else { return };
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.insert(letter, window, cx);
        });
        cx.stop_propagation();
    }

    /// Why there is no model to write to.
    pub fn no_model(&self) -> &'static str {
        match self.loaded {
            true if !self.state.snapshot.omp.installed => "OMP is not installed. START.txt in the Luma folder has the line that gets it, or see omp.sh. Then press Refresh catalog on the Providers page.",
            true if !self.state.snapshot.choices().is_empty() => MODEL_GONE,
            true if self.apikeys_could() || self.state.snapshot.unlisted() => self.apikeys_none(),
            true => "No models yet. Sign in to a provider on the Providers page.",
            false if self.hub.is_none() => "Luma cannot answer yet. The line at the top says why.",
            false => "Asking OMP for your models…",
        }
    }

    fn mode_picker(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let chat = self.chat()?;
        let (now, view, busy) = (chat.known.mode, cx.entity(), chat.running() || chat.loading || chat.shortening || self.in_swarm(chat));
        let list = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            Mode::ALL.into_iter().fold(menu, |menu, mode| {
                let view = view.clone();
                let line = PopupMenuItem::element(move |_, _| col().w(px(300.)).py_1().child(mode.name()).child(small().child(mode.about())));
                menu.item(line.checked(mode == now).on_click(move |_, window, cx| view.update(cx, |this, cx| {
                    let id = this.current.clone();
                    this.choose_mode(&id, mode, window, cx);
                })))
            })
        };
        let color = if now == Mode::Full { WAIT } else { SOFT };
        let name = if chat.known.plans { format!("Plan first, then {}", now.name()) } else { now.name().into() };
        Some(button("mode", name).ghost().text_color(rgb(color)).dropdown_caret(true).disabled(busy).dropdown_menu(list))
    }
}

/// What a key writes, if it writes something. AltGr, which some keyboards need for an @, counts as Ctrl and Alt.
fn typed(key: &Keystroke) -> Option<String> {
    let m = &key.modifiers;
    key.key_char.clone().filter(|c| m.control == m.alt && !m.platform && !c.chars().any(char::is_control))
}

#[cfg(test)]
mod tests {
    use super::typed;
    use gpui_kit::{Keystroke, Modifiers};

    #[test]
    fn only_letters_go_on_in_the_box() {
        let key = |key: &str, letter: Option<&str>, modifiers| typed(&Keystroke { key: key.into(), key_char: letter.map(Into::into), modifiers, ..Default::default() });
        let shift = Modifiers { shift: true, ..Default::default() };
        assert_eq!((key("a", Some("A"), shift), key("space", Some(" "), Modifiers::default())), (Some("A".into()), Some(" ".into())));
        assert!(key("c", Some("c"), Modifiers { control: true, ..Default::default() }).is_none());
        assert_eq!(key("q", Some("@"), Modifiers { control: true, alt: true, ..Default::default() }), Some("@".into()));
        assert!(key("enter", Some("\n"), Modifiers::default()).is_none() && key("left", None, Modifiers::default()).is_none());
    }
}
