//! Dialogs: what lies over a page until it is answered.

use crate::Luma;
use crate::features;
use crate::look::*;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;

type Act = Rc<dyn Fn(&mut Luma, &mut Window, &mut Context<Luma>)>;

/// "Are you sure?"
pub struct Confirm {
    title: SharedString,
    text: SharedString,
    yes: SharedString,
    act: Act,
}

/// A form that was put aside, by a click beside it or by Escape, and is about the same as the one that opens now. Those in
/// which nothing was changed are forgotten.
pub fn put_back<F>(left: &mut Vec<F>, changed: impl Fn(&F) -> bool, same: impl Fn(&F) -> bool) -> Option<F> {
    left.retain(changed);
    left.iter().position(same).map(|at| left.remove(at))
}

/// Lets a form go, on screen or put aside. Another one that is open meanwhile stays.
pub fn drop_form<F>(open: &mut Option<F>, left: &mut Vec<F>, which: impl Fn(&F) -> bool) {
    open.take_if(|f| which(f));
    left.retain(|f| !which(f));
}

impl Luma {
    /// Asks before something that cannot be taken back.
    pub fn confirm(&mut self, title: impl Into<SharedString>, text: impl Into<SharedString>, yes: impl Into<SharedString>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        self.confirm = Some(Confirm { title: title.into(), text: text.into(), yes: yes.into(), act: Rc::new(act) });
        cx.notify();
    }

    pub fn close_dialogs(&mut self, cx: &mut Context<Self>) {
        // One lies over the other, so only the upper one goes.
        if self.confirm.take().is_none() && !self.phone.close_form() {
            self.palette = None;
            self.naming = None;
            self.routing.put_aside(cx);
            self.providers.models = None;
            self.vault.close_form();
            self.swarm.close_form();
            self.notes.close_form();
            self.mcps.close_form(cx);
            self.usage.close_form();
            self.settings.close_form();
            self.share.close_form();
            self.disasm.close_form();
            self.changes.close_form();
            self.voice.close_form();
            for (_, close) in features::ALL.iter().filter_map(|f| f.dialog) {
                close(self);
            }
        }
        cx.notify();
    }

    /// Whether something lies over the page. The page may still have the keyboard for a moment, and Enter is not meant for it.
    pub fn covered(&self) -> bool {
        self.dialog_open || self.confirm.is_some() || self.palette.is_some()
    }

    /// The open dialogs in their layers, the upper one last, and which layers there are.
    pub fn dialogs(&self, cx: &mut Context<Self>) -> ([bool; 4], Vec<AnyElement>) {
        let sure = self.confirm.as_ref().map(|c| {
            let act = c.act.clone();
            let yes = button("confirm", c.yes.clone()).danger().on_click(once(cx, move |this, window, cx| {
                this.confirm = None;
                act(this, window, cx);
                cx.notify();
            }));
            let foot = foot().justify_end().child(self.cancel("Cancel", cx)).child(yes);
            self.modal(420., c.title.clone(), "", body("confirm-text").text_color(rgb(SOFT)).child(c.text.clone()), foot, cx)
        });
        let pages = [self.swarm_form(cx), self.notes_form(cx), self.mcps_form(cx), self.usage_form(cx), self.settings_form(cx), self.share_form(cx), self.disasm_form(cx), self.changes_form(cx), self.voice_form(cx)];
        let forms = [self.naming_form(cx), self.route_form(cx), self.models_dialog(cx), self.vault_form(cx)].into_iter().chain(pages).flatten().chain(self.drawn(|f| f.dialog.map(|d| d.0), cx));
        let forms = forms.collect();
        self.layered([forms, self.phone_form(cx).into_iter().collect(), self.palette_view(cx).into_iter().collect(), sure.into_iter().collect()])
    }

    pub fn cancel(&self, label: &'static str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        button("close-dialog", label).outline().on_click(once(cx, |this, _, cx| this.close_dialogs(cx)))
    }

    /// Cancel in a dialog that keeps what was written in it when it is only closed. Here the person throws that away.
    pub fn throw_away(&self, forget: fn(&mut Self), cx: &mut Context<Self>) -> impl IntoElement + use<> {
        button("close-dialog", "Cancel").outline().on_click(once(cx, move |this, _, cx| {
            forget(this);
            this.close_dialogs(cx);
        }))
    }

    /// A card over the dimmed window. A click beside it closes it, but not the second one of a double click that opened it.
    pub fn modal(&self, width: f32, title: impl Into<SharedString>, about: impl Into<SharedString>, body: impl IntoElement, foot: impl IntoElement, cx: &mut Context<Self>) -> AnyElement {
        let about = about.into();
        let head = col()
            .flex_none()
            .px(px(18.))
            .py(px(14.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(div().truncate().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
            .when(!about.is_empty(), |d| d.child(small().line_clamp(2).text_ellipsis().text_size(px(12.)).child(about)));
        let card = panel().w_full().max_w(px(width)).max_h_full().overflow_hidden().border_color(rgb(EDGE)).shadow_xl().occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        div()
            .id("scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(if Room::now().tight() { 10. } else { 24. }))
            .bg(rgba(0x0000008c))
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| if event.click_count == 1 { this.close_dialogs(cx) }))
            .child(card.child(head).child(body).child(foot))
            .into_any_element()
    }
}

/// What a button in a dialog does. The second click of two on what opened the dialog lands on such a button, or that of two
/// on the button on what is under it, and neither is meant.
pub fn once(cx: &Context<Luma>, act: impl Fn(&mut Luma, &mut Window, &mut Context<Luma>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, click: &ClickEvent, window, cx| {
        if click.click_count() < 2 {
            act(this, window, cx);
        }
    })
}

/// The part of a dialog that scrolls.
pub fn body(id: &'static str) -> Stateful<Div> {
    col().id(id).flex_1().min_h_0().overflow_y_scroll().px(px(18.)).py_4().gap_3()
}

/// What is wrong with a form, over the buttons in its `foot`, which has to wrap for it.
pub fn wrong(why: Option<String>) -> Option<Div> {
    why.map(|why| small().w_full().text_color(rgb(BAD)).child(why))
}

/// The line of buttons under a dialog.
pub fn foot() -> Div {
    row().flex_none().gap(px(10.)).px(px(18.)).py_3().border_t_1().border_color(rgb(LINE))
}

#[cfg(test)]
mod tests {
    use super::{drop_form, put_back};

    #[test]
    fn another_form_in_between_does_not_cost_what_was_written() {
        // About what each is, and what was written into it.
        let mut left = vec![("new", "a draft")];
        let open = |left: &mut Vec<_>, about: &str| put_back(left, |f: &(&str, &str)| !f.1.is_empty(), |f| f.0 == about);
        assert_eq!(open(&mut left, "one"), None);
        // It is closed again as it was.
        left.push(("one", ""));
        assert_eq!(open(&mut left, "one"), None);
        left.push(("one", "changed"));
        assert_eq!((open(&mut left, "new"), open(&mut left, "new"), open(&mut left, "one")), (Some(("new", "a draft")), None, Some(("one", "changed"))));
    }

    #[test]
    fn a_late_answer_closes_only_its_own_form() {
        // The one that is saved was put aside, and another one is open. Then the other way round.
        let (mut open, mut left) = (Some(2), vec![1, 3]);
        drop_form(&mut open, &mut left, |f| *f == 1);
        assert_eq!((open, &left), (Some(2), &vec![3]));
        drop_form(&mut open, &mut left, |f| *f == 2);
        assert_eq!((open, left), (None, vec![3]));
    }
}
