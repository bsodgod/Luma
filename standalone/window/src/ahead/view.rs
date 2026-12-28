//! The switch at the message box, and the plan under the answer that brought it.

use super::told::{AFTER, Change, Line, Plan, count};
use super::{Open, Part, Luma, can};
use crate::CloseDialog;
use crate::dialog::once;
use crate::look::*;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Textarea;
use gpui_kit::component::{Disableable as _, Icon, Selectable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// How wide the number of a step is, with which all else is in line.
const NUMBER: f32 = 22.;

#[derive(Clone, Copy)]
struct Field {
    /// What it is open for in this chat.
    open: Option<Open>,
    /// Nothing of the plan can be changed now: a yes must not pass over "What should be different?", or a model refused.
    shut: bool,
}

fn sign(id: impl Into<ElementId>, icon: &'static str, label: String, off: bool) -> Button {
    Button::new(id).ghost().small().size(px(24.)).icon(Icon::empty().path(icon).xsmall().text_color(rgb(if off { EDGE } else { DIM }))).tooltip(label.clone()).accessibility_label(label).disabled(off)
}

fn opens(id: &str, what: Open, cx: &mut Context<Luma>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let id = id.to_string();
    cx.listener(move |this, _, window, cx| this.ahead_open(&id, what, window, cx))
}

fn strikes(id: &str, at: usize, off: bool, cx: &mut Context<Luma>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let id = id.to_string();
    once(cx, move |this, window, cx| {
        if let Err(why) = this.ahead_change(&id, None, (Part::Step, at), Change::Off(off), window, cx) {
            this.fail(why, window, cx);
        }
    })
}

impl Luma {
    pub(super) fn ahead_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat().filter(|c| can(&c.known) && !c.running())?;
        let on = chat.known.plans;
        let turn = Button::new("ahead").small().icon(Icon::empty().path("icons/list-todo.svg")).accessibility_label("Plan first").selected(on).disabled(chat.loading() || chat.shortening());
        let turn = turn.tooltip(if on { "Plan first is on. Press to switch it off" } else { "Plan first: see a plan before anything is changed" }).on_click(cx.listener(|this, _, window, cx| this.ahead_turn(window, cx)));
        Some(if on { turn.outline() } else { turn.ghost() }.into_any_element())
    }

    /// The plan stands under the last answer, as long as it waits for the person.
    pub(super) fn ahead_view(&self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat().filter(|c| c.messages.len() == i + 1)?;
        let id = chat.known.id.clone();
        let plan = self.ahead_there(&id)?;
        let waits = self.ahead_waits(&id);
        let open = self.parts.ahead.open.as_ref().filter(|open| open.0 == id && waits).map(|open| open.1);
        let field = Field { open, shut: !waits || open == Some(Open::Again) };
        let after = plan.after.then(|| small().child(AFTER));
        let head = row().flex_wrap().gap_x_2().pb(px(4.)).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("The plan")).child(small().child(count(plan)));
        let steps = plan.steps.iter().enumerate().map(|(at, step)| self.ahead_step(&id, at, step, field, cx)).collect::<Vec<_>>();
        let doubts = plan.unsure.iter().enumerate().map(|(at, doubt)| self.ahead_doubt(&id, at, doubt, field, cx)).collect::<Vec<_>>();
        let unsure = (!doubts.is_empty()).then(|| col().pt_2().gap(px(6.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(12.5)).child("Not sure about")).children(doubts));
        let foot = self.ahead_foot(&id, plan, open, cx);
        let shut = cx.listener(|this, _: &CloseDialog, window, cx| if this.dialog_open || this.parts.ahead.open.is_none() { cx.propagate() } else { this.ahead_shut(window, cx) });
        Some(col().id("ahead-plan").on_action(shut).w_full().mt_3().pt_3().border_t_1().border_color(rgb(LINE)).gap(px(8.)).child(head).children(after).children(steps).children(unsure).child(foot).into_any_element())
    }

    fn ahead_step(&self, id: &str, at: usize, step: &Line, field: Field, cx: &mut Context<Self>) -> Div {
        let (n, shut) = (at + 1, field.shut);
        let text = if field.open == Some(Open::Text(at)) {
            self.ahead_field("What it should do", cx).into_any_element()
        } else {
            let words = div().id(("ahead-text", at)).min_w_0().line_height(relative(1.45)).text_color(rgb(if step.off { DIM } else { TEXT })).child(step.text.clone());
            if step.off { words.line_through().into_any_element() } else { words.when(!shut, |d| d.cursor_text().on_click(opens(id, Open::Text(at), cx))).into_any_element() }
        };
        let own = (!step.was.is_empty() && !step.off).then(|| small().italic().child("Changed by you"));
        let files = (!step.files.is_empty()).then(|| div().flex().flex_wrap().gap_x_3().children(step.files.iter().map(|f| mono().min_w_0().child(f.clone()))));
        let words = col().flex_1().min_w_0().gap(px(2.)).child(text).children(own).children(files).children(self.ahead_note(&step.note, Part::Step, at, field, cx));
        let signs = if step.off {
            row().flex_none().child(button(("ahead-back", at), "Put it back").ghost().accessibility_label(format!("Put step {n} back")).disabled(shut).on_click(strikes(id, at, false, cx)))
        } else {
            row().flex_none()
                .child(sign(("ahead-pen", at), "icons/pencil.svg", format!("Change step {n}"), shut).on_click(opens(id, Open::Text(at), cx)))
                .child(sign(("ahead-say", at), "icons/message-square.svg", format!("Comment on step {n}"), shut).on_click(opens(id, Open::Note(Part::Step, at), cx)))
                .child(sign(("ahead-off", at), "icons/close.svg", format!("Leave step {n} out"), shut).on_click(strikes(id, at, true, cx)))
        };
        let number = div().flex_none().w(px(NUMBER)).line_height(relative(1.45)).text_color(rgb(if step.off { DIM } else { TEXT })).child(n.to_string());
        div().flex().items_start().w_full().child(number).child(words).child(signs.ml_2())
    }

    fn ahead_doubt(&self, id: &str, at: usize, doubt: &Line, field: Field, cx: &mut Context<Self>) -> Div {
        // They have no number, so each is named by its words.
        let say = sign(("ahead-answer", at), "icons/message-square.svg", "Comment on this".into(), field.shut).accessibility_label(format!("Comment on this: {}", doubt.text));
        let say = say.on_click(opens(id, Open::Note(Part::Doubt, at), cx));
        let words = col().flex_1().min_w_0().gap(px(2.)).child(div().line_height(relative(1.45)).child(doubt.text.clone())).children(self.ahead_note(&doubt.note, Part::Doubt, at, field, cx));
        div().flex().items_start().w_full().pl(px(NUMBER)).child(words).child(row().flex_none().ml_2().child(say))
    }

    /// What the person said to a step or a doubt, or the field for it.
    fn ahead_note(&self, note: &str, part: Part, at: usize, field: Field, cx: &mut Context<Self>) -> Option<AnyElement> {
        if field.open == Some(Open::Note(part, at)) {
            return Some(self.ahead_field(if part == Part::Step { "Your comment" } else { "Your answer" }, cx).into_any_element());
        }
        (!note.is_empty()).then(|| div().text_size(px(12.5)).line_height(relative(1.45)).text_color(rgb(SOFT)).child(format!("You: {note}")).into_any_element())
    }

    fn ahead_box(&self, label: &'static str) -> impl IntoElement + use<> {
        div().id("ahead-field").test_support().aria_label(label).w_full().px_2().py(px(3.)).rounded(px(7.)).border_1().border_color(rgb(EDGE)).bg(rgb(INSET)).child(Textarea::new(&self.parts.ahead.field).appearance(false))
    }

    fn ahead_field(&self, label: &'static str, cx: &mut Context<Self>) -> Div {
        let save = button("ahead-save", "Save").on_click(cx.listener(|this, _, window, cx| this.ahead_enter(window, cx)));
        let cancel = button("ahead-cancel", "Cancel").ghost().on_click(cx.listener(|this, _, window, cx| this.ahead_shut(window, cx)));
        col().w_full().gap(px(5.)).py(px(3.)).child(self.ahead_box(label)).child(row().gap_1().child(save).child(cancel))
    }

    fn ahead_foot(&self, id: &str, plan: &Plan, open: Option<Open>, cx: &mut Context<Self>) -> Div {
        let (here, all) = (id.to_string(), col().w_full().pt_1().gap(px(6.)));
        if open == Some(Open::Again) {
            let send = button("ahead-again", "Think again").primary().on_click(once(cx, |this, window, cx| this.ahead_enter(window, cx)));
            let cancel = button("ahead-cancel", "Cancel").ghost().on_click(cx.listener(|this, _, window, cx| this.ahead_shut(window, cx)));
            return all.child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(12.5)).child("What should be different?")).child(self.ahead_box("What should be different?")).child(row().gap_1().child(send).child(cancel));
        }
        let (no, none) = (self.ahead_why(id, false), self.ahead_why(id, true));
        let (line, loud) = no.as_deref().map_or_else(|| self.chat().map_or(("", false), |c| Self::ahead_line(&c.known)), |why| (why, false));
        let line = small().when(loud, |d| d.text_color(rgb(WAIT))).child(line.to_string());
        // What was refused goes nowhere from here.
        if !self.ahead_waits(id) {
            return all.child(line);
        }
        let go = plan.but.is_empty().then(|| {
            let id = here.clone();
            button("ahead-go", "Do it").primary().disabled(no.is_some()).on_click(once(cx, move |this, window, cx| if let Err(why) = this.ahead_go(&id, None, window, cx) { this.fail(why, window, cx) }))
        });
        let again = button("ahead-again", "Think again").ghost().disabled(none.is_some()).on_click(once(cx, move |this, window, cx| this.ahead_open(&here, Open::Again, window, cx)));
        all.child(row().flex_wrap().gap_1().children(go).child(again)).child(line)
    }
}
