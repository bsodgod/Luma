//! What the model has on its mind: its own to-do list, and how hard it thinks.

use super::Chat;
use crate::look::*;
use crate::omp::{Effort, Step, Task};
use crate::Luma;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};

/// How far the list is, in a line.
pub fn progress(list: &[Task], running: bool) -> Option<String> {
    let (count, done) = (list.iter().filter(|t| t.step != Step::Dropped).count(), list.iter().filter(|t| t.step == Step::Done).count());
    let now = list.iter().find(|t| t.step == Step::Now).or(list.iter().find(|t| t.step == Step::Open));
    Some(match now {
        _ if count == 0 => return None,
        None if done < list.len() => format!("Task list: ended, {done} done and {} left out", list.len() - done),
        None => format!("Task list: all {count} done"),
        Some(now) if running => format!("Task list, {done} of {count} done: {}", now.text),
        Some(_) => format!("Task list: paused at {done} of {count}"),
    })
}

impl Chat {
    /// "3/7", while there is something left to do.
    pub fn steps(&self) -> Option<String> {
        let (count, done) = (self.todo.iter().filter(|t| t.step != Step::Dropped).count(), self.todo.iter().filter(|t| t.step == Step::Done).count());
        (self.running() && done < count).then(|| format!("{done}/{count}"))
    }
}

impl Luma {
    /// Asks OMP how full the chat is, what the model has on its list, and how hard it can think.
    pub(super) fn ask_mind(&self, id: &str, cx: &mut Context<Self>) {
        let Some(link) = self.chats.iter().find(|c| c.known.id == id).and_then(|c| c.link.as_ref()) else { return };
        let (answer, id) = (link.call(json!({ "type": "get_state" })).1, id.to_string());
        cx.spawn(async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            let _ = this.update(cx, |this, cx| this.mind_is(&id, &answer, cx));
        })
        .detach();
    }

    /// Takes in what OMP answered to that. Gives how full the chat is, in percent, if it said so.
    pub(super) fn mind_is(&mut self, id: &str, answer: &Value, cx: &mut Context<Self>) -> Option<f32> {
        let chat = self.chat_mut(id).filter(|_| answer["success"] == true)?;
        let state = &answer["data"];
        chat.full = state["contextUsage"]["percent"].as_f64().map(|p| (p as f32).min(100.));
        chat.levels = state["thinkingLevels"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).map(Into::into).collect();
        chat.heard = super::fast::Heard::read(state);
        chat.todo = crate::omp::tasks(&state["todoPhases"]);
        cx.notify();
        chat.full
    }

    fn choose_effort(&mut self, effort: Effort, window: &mut Window, cx: &mut Context<Self>) {
        // New chats start with what was picked last at this computer.
        self.saved.effort = effort;
        let id = self.current.clone();
        if !self.set_effort(&id, effort, window, cx) {
            self.save(window, cx);
        }
    }

    /// Says whether that was written down.
    pub(super) fn set_effort(&mut self, id: &str, effort: Effort, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(chat) = self.chat_mut(id) else { return false };
        chat.known.effort = effort;
        // The next message brings the others along; this one is what OMP does by itself.
        if let Some(link) = chat.link.as_ref().filter(|_| effort == Effort::Auto && chat.levels.iter().any(|l| l == "auto")) {
            link.send(&json!({ "id": "think", "type": "set_thinking_level", "level": "auto" }));
        }
        cx.notify();
        self.note(id, window, cx)
    }

    /// How hard a chat's model can think, if there is more than one way.
    pub(super) fn efforts(&self, chat: &Chat) -> Vec<Effort> {
        Some(Effort::choices(&chat.levels)).filter(|all| all.len() > 2 && !self.in_swarm(chat)).unwrap_or_default()
    }

    /// How hard the model thinks, unless it has no choice.
    pub(super) fn effort_picker(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let chat = self.chat()?;
        let choices = self.efforts(chat);
        if choices.is_empty() {
            return None;
        }
        let (now, view) = (chat.known.effort, cx.entity());
        let list = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            choices.iter().fold(menu, |menu, effort| {
                let (view, effort) = (view.clone(), *effort);
                let line = PopupMenuItem::element(move |_, _| col().w(px(280.)).py_1().child(effort.name()).child(small().child(effort.about())));
                menu.item(line.checked(effort == now).on_click(move |_, window, cx| view.update(cx, |this, cx| this.choose_effort(effort, window, cx))))
            })
        };
        let name = if now == Effort::Auto { "Effort" } else { now.name() };
        Some(button("effort", name).ghost().text_color(rgb(if now == Effort::Auto { DIM } else { SOFT })).dropdown_caret(true).dropdown_menu(list))
    }

    /// The model's own list, above the box: where it is, and all of it after a click.
    pub(super) fn todo_lines(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let line = progress(&chat.todo, chat.running()).filter(|_| !chat.apart())?;
        let caret = if chat.todo_open { IconName::ChevronDown } else { IconName::ChevronRight };
        let head = row()
            .id("todo")
            .test_support()
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .gap_2()
            .cursor_pointer()
            .child(Icon::empty().path("icons/list-checks.svg").small().text_color(rgb(SOFT)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(line))
            .child(Icon::new(caret).xsmall().text_color(rgb(DIM)))
            .on_click(cx.listener(|this, _, _, cx| {
                let id = this.current.clone();
                if let Some(chat) = this.chat_mut(&id) {
                    chat.todo_open = !chat.todo_open;
                }
                cx.notify();
            }));
        let item = |t: &Task| {
            let (mark, color) = match t.step {
                Step::Done => (Icon::new(IconName::Check).xsmall().text_color(rgb(GOOD)).into_any_element(), DIM),
                Step::Now => (dot(LIGHT).into_any_element(), TEXT),
                Step::Open => (div().size(px(7.)).rounded_full().border_1().border_color(rgb(DIM)).into_any_element(), SOFT),
                Step::Dropped => (small().child("–").into_any_element(), DIM),
            };
            let text = div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgb(color)).when(t.step == Step::Dropped, |d| d.line_through()).child(t.text.clone());
            div().flex().w_full().gap_2().py(px(3.)).child(div().flex_none().w(px(14.)).h(px(18.)).flex().items_center().justify_center().child(mark)).child(text)
        };
        let list = chat.todo_open.then(|| col().id("todo-list").max_h(px((Room::now().high * 0.3).min(240.))).overflow_y_scroll().pb_2().children(chat.todo.iter().map(item)));
        let about = chat.todo_open.then(|| small().pb_1().child(super::list::ABOUT));
        Some(col().w_full().child(row().w_full().gap_1().child(head).children(self.list_buttons(cx))).children(about).children(list).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::progress;
    use crate::omp::{Step, Task};

    #[test]
    fn the_list_reads_as_a_line() {
        let list = |steps: &[Step]| steps.iter().enumerate().map(|(i, step)| Task { text: format!("t{i}"), step: *step }).collect::<Vec<_>>();
        assert_eq!(progress(&[], true), None);
        assert_eq!(progress(&list(&[Step::Dropped]), true), None);
        assert_eq!(progress(&list(&[Step::Done, Step::Now, Step::Open]), true).as_deref(), Some("Task list, 1 of 3 done: t1"));
        assert_eq!(progress(&list(&[Step::Done, Step::Dropped, Step::Open]), true).as_deref(), Some("Task list, 1 of 2 done: t2"));
        assert_eq!(progress(&list(&[Step::Done, Step::Open]), false).as_deref(), Some("Task list: paused at 1 of 2"));
        assert_eq!(progress(&list(&[Step::Done, Step::Dropped]), true).as_deref(), Some("Task list: ended, 1 done and 1 left out"));
        assert_eq!(progress(&list(&[Step::Done, Step::Done]), false).as_deref(), Some("Task list: all 2 done"));
    }
}
