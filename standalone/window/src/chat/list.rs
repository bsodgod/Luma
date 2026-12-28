//! What the person can do with the list that a model works through: pause it, go on, end it, or take it away.

use super::{Chat, End};
use crate::Luma;
use crate::look::*;
use crate::omp::{Step, Task};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::time::Duration;

pub(super) const ABOUT: &str = "The model wrote this list for your task and ticks off what is done, like a goal with steps. Pause stops it here, and Resume goes on. Stop ends it and crosses off what is left. Delete takes the list away.";
const DELETE: &str = "What the model did so far stays. If it is at work, it stops.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    Pause,
    Resume,
    Stop,
    Delete,
}

impl Act {
    pub fn named(name: &str) -> Option<Self> {
        [Act::Pause, Act::Resume, Act::Stop, Act::Delete].into_iter().find(|a| a.name().eq_ignore_ascii_case(name))
    }

    pub fn name(self) -> &'static str {
        ["Pause", "Resume", "Stop", "Delete"][self as usize]
    }

    fn icon(self) -> &'static str {
        ["icons/pause.svg", "icons/play.svg", "icons/square.svg", "icons/trash.svg"][self as usize]
    }

    fn about(self) -> &'static str {
        ["The model stops here. The list stays, and you can go on later.", "The model goes on with what is left on the list.", "The model stops for good, and what is left is crossed off.", "The list goes. If the model is at work, it stops."][self as usize]
    }
}

fn left(list: &[Task]) -> impl Iterator<Item = &Task> {
    list.iter().filter(|t| matches!(t.step, Step::Now | Step::Open))
}

/// What there is to do with a list now.
fn can(list: &[Task], running: bool) -> Vec<Act> {
    match (left(list).next().is_some(), running) {
        (true, true) => vec![Act::Pause, Act::Stop, Act::Delete],
        (true, false) => vec![Act::Resume, Act::Stop, Act::Delete],
        (false, true) => vec![],
        (false, false) => vec![Act::Delete],
    }
}

/// OMP's parts of the list, with what is left crossed off.
fn ended(phases: &Value) -> Value {
    let mut phases = phases.clone();
    for task in phases.as_array_mut().into_iter().flatten().flat_map(|p| p["tasks"].as_array_mut().into_iter().flatten()) {
        if !matches!(task["status"].as_str(), Some("completed" | "abandoned")) {
            task["status"] = "abandoned".into();
        }
    }
    if phases.is_array() { phases } else { json!([]) }
}

/// What the person hears when a model begins a list.
pub(super) fn begun(before: &[Task], now: &[Task]) -> Option<String> {
    let count = now.iter().filter(|t| t.step != Step::Dropped).count();
    (before.is_empty() && count > 0).then(|| format!("The model set itself a list of {count} step{} for this. It shows over the message box, where you can pause, stop or delete it.", if count == 1 { "" } else { "s" }))
}

impl Luma {
    pub(super) fn list_can(&self, chat: &Chat) -> Vec<Act> {
        if self.in_swarm(chat) || chat.loading || chat.shortening { vec![] } else { can(&chat.todo, chat.running()) }
    }

    pub(super) fn list_act(&mut self, id: &str, act: Act, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let chat = self.shown_chat(id)?;
        if !self.list_can(chat).contains(&act) {
            return Err("The list has changed. Look at it again.".into());
        }
        match act {
            Act::Pause => self.stop(id.into(), window, cx),
            Act::Resume => {
                self.can_answer(chat)?;
                let cut = chat.messages.last().is_some_and(|m| matches!(m.end, End::Stopped | End::CutOff) && !m.repeats());
                if cut {
                    self.go_on_with(id, window, cx)?;
                } else {
                    let next = left(&chat.todo).next().map(|t| t.text.clone()).unwrap_or_default();
                    self.post(id, super::Words { text: format!("Go on with what is left on your task list. Next is: {next}"), ..Default::default() }, window, cx)?;
                }
            }
            Act::Stop | Act::Delete => {
                self.stop(id.into(), window, cx);
                self.list_ends(id, act, window, cx)?;
            }
        }
        cx.notify();
        Ok(())
    }

    /// Changes the list in OMP, once the answer that worked on it has ended.
    fn list_ends(&mut self, id: &str, act: Act, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let model = self.model_of(self.chats.iter().find(|c| c.known.id == id)).ok_or(self.no_model())?;
        // An OMP that was put away comes back for it, and reads the list again.
        self.connect(id, &model, window, cx)?;
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..50 {
                if !this.update(cx, |this, _| this.chat_mut(&id).is_some_and(|c| c.running())).unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(200)).await;
            }
            let mut ask = |what: Value| this.update(cx, |this, _| Some(this.chat_mut(&id)?.link.as_ref()?.call(what).1)).ok().flatten();
            let phases = match act {
                Act::Stop => match ask(json!({ "type": "get_state" })) {
                    Some(answer) => answer.await.ok().filter(|a| a["success"] == true).map(|a| ended(&a["data"]["todoPhases"])),
                    None => None,
                },
                _ => Some(json!([])),
            };
            let done = match phases.and_then(|phases| ask(json!({ "type": "set_todos", "phases": phases }))) {
                Some(answer) => answer.await.ok(),
                None => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                match done.filter(|d| d["success"] == true) {
                    Some(done) => {
                        if let Some(chat) = this.chat_mut(&id) {
                            chat.todo = crate::omp::tasks(&done["data"]["todoPhases"]);
                            chat.todo_open &= !chat.todo.is_empty();
                        }
                    }
                    None => this.fail("OMP did not change the list. Try again.".into(), window, cx),
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    pub(super) fn list_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(chat) = self.chat() else { return vec![] };
        let one = |act: Act| {
            let press = cx.listener(move |this, _, window, cx| {
                let go = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    let id = this.current.clone();
                    if let Err(why) = this.list_act(&id, act, window, cx) {
                        this.fail(why, window, cx);
                    }
                };
                let open = this.chat().is_some_and(|c| left(&c.todo).next().is_some());
                if act == Act::Delete && open { this.confirm("Delete this list?", DELETE, "Delete", go, cx) } else { go(this, window, cx) }
            });
            let color = if act == Act::Resume { GOOD } else { SOFT };
            Button::new(SharedString::from(format!("list-{}", act.name().to_lowercase())))
                .ghost()
                .small()
                .size(px(24.))
                .icon(Icon::empty().path(act.icon()).text_color(rgb(color)))
                .tooltip(format!("{}: {}", act.name(), act.about()))
                .accessibility_label(act.name())
                .on_click(press)
                .into_any_element()
        };
        self.list_can(chat).into_iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, begun, can, ended};
    use crate::omp::{Step, Task, tasks};
    use serde_json::json;

    fn list(steps: &[Step]) -> Vec<Task> {
        steps.iter().map(|step| Task { text: "t".into(), step: *step }).collect()
    }

    #[test]
    fn a_list_offers_what_fits_it() {
        let open = list(&[Step::Done, Step::Now, Step::Open]);
        assert_eq!(can(&open, true), [Act::Pause, Act::Stop, Act::Delete]);
        assert_eq!(can(&open, false), [Act::Resume, Act::Stop, Act::Delete]);
        assert_eq!((can(&list(&[Step::Done]), true), can(&list(&[Step::Done, Step::Dropped]), false)), (vec![], vec![Act::Delete]));
        assert!([Act::Pause, Act::Resume, Act::Stop, Act::Delete].iter().all(|a| crate::has_icon(a.icon().trim_start_matches("icons/").trim_end_matches(".svg"))));
        assert_eq!((Act::named("pause"), Act::named("Delete"), Act::named("x")), (Some(Act::Pause), Some(Act::Delete), None));
    }

    #[test]
    fn what_is_left_is_crossed_off_and_the_rest_stays() {
        let phases = json!([{ "name": "Work", "tasks": [{ "content": "a", "status": "completed", "notes": ["x"] }, { "content": "b", "status": "in_progress" }] }, { "name": "Then", "tasks": [{ "content": "c", "status": "pending" }] }]);
        let now = ended(&phases);
        assert_eq!(tasks(&now).iter().map(|t| t.step).collect::<Vec<_>>(), [Step::Done, Step::Dropped, Step::Dropped]);
        assert_eq!((&now[0]["tasks"][0], &now[1]["name"], ended(&json!(null))), (&phases[0]["tasks"][0], &json!("Then"), json!([])));
    }

    #[test]
    fn the_person_hears_of_a_new_list_once() {
        let new = list(&[Step::Now, Step::Open]);
        assert!(begun(&[], &new).unwrap().starts_with("The model set itself a list of 2 steps"));
        assert!(begun(&new, &new).is_none() && begun(&[], &[]).is_none());
    }
}
