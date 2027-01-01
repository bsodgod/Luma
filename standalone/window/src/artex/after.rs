//! What can be done with a test that is there: change its goals and its time, put it away, or delete it.

use super::live::Side;
use super::paper::{Ask, Paper};
use super::site::{Task, number, some};
use super::trail::{day, size};
use super::{Open, Site, Told, Why};
use crate::Luma;
use crate::dialog::once;
use crate::look::*;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::json;

const GOALS: [Column; 3] = [(1.6, 200.), (0., 90.), (0., 150.)];
const AWAY: [Column; 4] = [(1.4, 180.), (0., 92.), (0., 76.), (0., 190.)];

/// What a test is to show.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Goal {
    id: String,
    text: String,
    state: String,
    /// What kind of flaw it is about, for Artex itself.
    vulnclass: String,
}

/// A test that was put away. Artex packs it into a file, and it can come back.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Packed {
    id: u64,
    state: String,
    error: String,
    compressed_size: u64,
    task_name: String,
    task_goal: String,
    archived_at: Option<String>,
}

impl Packed {
    /// Artex is at it right now.
    pub fn busy(&self) -> bool {
        ["archive_queued", "archiving", "restore_queued", "restoring", "delete_queued", "deleting"].contains(&self.state.as_str())
    }

    fn title(&self) -> &str {
        [self.task_name.trim(), self.task_goal.trim()].into_iter().find(|t| !t.is_empty()).unwrap_or("Without a name")
    }

    fn said(&self) -> String {
        match self.state.as_str() {
            "archive_queued" | "archiving" => "Being put away…".into(),
            "restore_queued" | "restoring" => "Coming back…".into(),
            "delete_queued" | "deleting" => "Being deleted…".into(),
            "ready" => String::new(),
            _ => format!("That did not work: {}", if self.error.is_empty() { "Artex gives no reason." } else { &self.error }),
        }
    }
}

impl Site {
    pub(super) fn goals(&self, task: &str) -> Told<Vec<Goal>> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct All {
            #[serde(deserialize_with = "some")]
            goals: Vec<Goal>,
        }
        self.get::<All>(&format!("/api/tasks/{task}/goals")).map(|a| a.goals)
    }

    pub(super) fn packed(&self) -> Told<Vec<Packed>> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct All {
            #[serde(deserialize_with = "some")]
            items: Vec<Packed>,
        }
        self.get::<All>("/api/task-archives?size=100").map(|a| a.items)
    }

    fn longer(&self, task: &str) -> Told<()> {
        match self.ask("POST", &format!("/api/tasks/{task}/extend"), Some(&json!({ "seconds": 3600 }))) {
            // It says so in words for programmers.
            Err(Why::Said(text)) if text.contains("unbounded") => Err(Why::Said("This test has no time limit, so it needs no more time.".into())),
            other => other.map(drop),
        }
    }
}

impl Luma {
    /// Does something at Artex, and says so.
    pub(super) fn artex_do(&mut self, act: impl FnOnce(&Site) -> Told<()> + Send + 'static, said: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.parts.artex.site.clone() else { return };
        self.artex_ask(move || act(&site), window, cx, move |this, done, window, cx| {
            match done {
                Ok(()) => this.say(said, window, cx),
                Err(why) => this.fail(why.words(), window, cx),
            }
            this.artex_look(window, cx);
            this.artex_anew(window, cx);
        });
    }

    /// The button with all that is done to a test less often.
    pub(super) fn artex_more(&self, t: &Task, cx: &mut Context<Self>) -> AnyElement {
        let (view, id) = (cx.entity(), t.id.clone());
        let (over, runs, may) = (t.over(), t.running(), self.artex_can());
        button("artex-more", "More").ghost().dropdown_caret(true).disabled(!number(&id)).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            let item = |name: &'static str, off: bool, act: fn(&mut Luma, String, &mut Window, &mut Context<Luma>)| {
                let (view, id) = (view.clone(), id.clone());
                PopupMenuItem::new(name).disabled(off).on_click(move |_, window, cx| view.update(cx, |this, cx| act(this, id.clone(), window, cx)))
            };
            let menu = menu.item(item("Add a goal…", !may, |this, _, window, cx| this.artex_goal(None, window, cx)));
            let menu = if over {
                menu
            } else {
                menu.item(item("Give it one more hour", false, |this, id, window, cx| this.artex_do(move |site| site.longer(&id), "It has one more hour.", window, cx)))
                    .item(item("Remove its time limit", false, |this, id, window, cx| this.artex_do(move |site| site.ask("DELETE", &format!("/api/tasks/{id}/timeout"), None).map(drop), "It has no time limit now.", window, cx)))
            };
            // Artex packs and deletes nothing that is at work.
            menu.separator()
                .item(item(if runs { "Archive (pause it first)" } else { "Archive" }, runs, |this, id, window, cx| this.artex_do(move |site| site.ask("POST", &format!("/api/tasks/{id}/archive"), None).map(drop), "Artex is packing it. It will be under Archived.", window, cx)))
                .item(item(if runs { "Delete (pause it first)" } else { "Delete…" }, runs, |this, id, window, cx| this.artex_drop(id, window, cx)))
        }).into_any_element()
    }

    fn artex_drop(&mut self, id: String, _: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.parts.artex.seen.iter().flat_map(|s| &s.tasks).find(|t| t.id == id).map(|t| t.title().to_string()) else { return };
        let asks = vec![
            Ask::on("delete_findings", "Its findings too", false).about("Off: they stay under All findings."),
            Ask::on("delete_files", "Its files too", true).about("What the agents wrote down and saved."),
            Ask::on("delete_llm_records", "What was said to the model", true).about("Artex keeps that to show what a test used."),
        ];
        let title = format!("Delete {}?", crate::net::short(&name, 60));
        let paper = Paper::new(title, "This cannot be undone. Archive it instead if you may want it again. Its requests stay in Artex as long as Settings > Artex says.", "Delete", asks, move |site, v| site.ask("DELETE", &format!("/api/tasks/{id}"), Some(v)).map(drop));
        self.parts.artex.open = Some(Open::Paper(paper));
        cx.notify();
    }

    /// The form for a goal of the test on screen: a new one, or one that is there.
    fn artex_goal(&mut self, old: Option<Goal>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.parts.artex.live.test.clone().filter(|id| number(id)) else { return };
        let old = old.filter(|g| number(&g.id));
        let text = old.as_ref().map(|g| g.text.clone()).unwrap_or_default();
        let asks = vec![Ask::text("text", "What should it show?", &text, (2, 8), window, cx).must()];
        let (title, go) = if old.is_some() { ("Goal", "Save") } else { ("New goal", "Add") };
        let at = old.map(|g| (g.id, g.vulnclass));
        let paper = Paper::new(title, "A test that is paused or over goes on with it, and uses your model again.", go, asks, move |site, v| match &at {
            // Artex empties the kind if it is not told again.
            Some((id, kind)) => site.ask("PATCH", &format!("/api/tasks/{task}/goals/{id}"), Some(&json!({ "text": v["text"], "vulnclass": kind }))).map(drop),
            None => site.ask("POST", &format!("/api/tasks/{task}/goals"), Some(v)).map(drop),
        });
        self.parts.artex.open = Some(Open::Paper(paper));
        cx.notify();
    }

    pub(super) fn artex_goals(&self, goals: &[Goal], cx: &mut Context<Self>) -> Div {
        let may = self.artex_can();
        let rows = goals.iter().map(|g| {
            let (word, color) = match g.state.as_str() { "met" => ("Reached", GOOD), "abandoned" => ("Given up", DIM), _ => ("Open", SOFT) };
            let (one, id, text) = (g.clone(), g.id.clone(), crate::net::short(&g.text, 60));
            // One that is settled says who settled it, and Artex keeps that.
            let edit = (g.state == "open").then(|| button(SharedString::from(format!("artex-goal-{id}")), "Edit").outline().disabled(!may).on_click(once(cx, move |this, window, cx| this.artex_goal(Some(one.clone()), window, cx))));
            let gone = button(SharedString::from(format!("artex-goal-gone-{id}")), "Remove").outline().on_click(once(cx, move |this, _, cx| {
                let Some(task) = this.parts.artex.live.test.clone().filter(|t| number(t) && number(&id)) else { return };
                let path = format!("/api/tasks/{task}/goals/{id}");
                this.confirm("Remove this goal?", text.clone(), "Remove", move |this, window, cx| {
                    let path = path.clone();
                    this.artex_do(move |site| site.ask("DELETE", &path, None).map(drop), "Removed.", window, cx);
                }, cx);
            }));
            line(SharedString::from(format!("artex-goal-line-{}", g.id)))
                .child(cell(GOALS[0]).child(g.text.clone()))
                .child(cell(GOALS[1]).text_color(rgb(color)).child(word))
                .child(cell(GOALS[2]).flex().justify_end().gap_2().children(edit).child(gone))
                .into_any_element()
        }).collect();
        let add = button("artex-goal-new", "Add").outline().disabled(!may).on_click(once(cx, |this, window, cx| this.artex_goal(None, window, cx)));
        col().child(section("Goals", add).pt_0()).child(numbers(&GOALS, &["Goal", "State", ""], &[2], rows, "None yet. Artex makes them from what you asked."))
    }

    /// The tests that were put away.
    pub(super) fn artex_away(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(all) = self.parts.artex.trail.packed() else { return self.artex_wait() };
        let rows = all.iter().map(|p| {
            let (id, busy) = (p.id, p.busy());
            let name = crate::net::short(p.title(), 60);
            let back = button(SharedString::from(format!("artex-back-{id}")), "Bring back").outline().disabled(busy || !["ready", "restore_failed"].contains(&p.state.as_str())).on_click(once(cx, move |this, window, cx| {
                this.artex_do(move |site| site.ask("POST", &format!("/api/task-archives/{id}/restore"), None).map(drop), "Artex is unpacking it. It will be in the list again.", window, cx);
            }));
            let gone = button(SharedString::from(format!("artex-pack-gone-{id}")), "Delete").outline().disabled(busy || !["ready", "delete_failed"].contains(&p.state.as_str())).on_click(once(cx, move |this, _, cx| {
                this.confirm(format!("Delete {name}?"), "The test and all that was put away with it are gone for good.", "Delete", move |this, window, cx| {
                    this.artex_do(move |site| site.ask("DELETE", &format!("/api/task-archives/{id}"), None).map(drop), "Artex deletes it.", window, cx);
                }, cx);
            }));
            line(("artex-pack", id as usize))
                .child(cell(AWAY[0]).child(pair(p.title().to_string(), p.said())))
                .child(cell(AWAY[1]).text_color(rgb(DIM)).child(p.archived_at.as_deref().map(day).unwrap_or_default()))
                .child(cell(AWAY[2]).text_right().text_color(rgb(DIM)).child(if p.compressed_size > 0 { size(p.compressed_size) } else { String::new() }))
                .child(cell(AWAY[3]).flex().justify_end().gap_2().child(back).child(gone))
                .into_any_element()
        }).collect();
        let page = col().p_4().child(section("Archived tests", div()).pt_0()).child(numbers(&AWAY, &["Test", "Since", "Size", ""], &[2, 3], rows, "None. Put a test away with More > Archive."));
        div().id("artex-away").size_full().overflow_y_scroll().child(page).into_any_element()
    }

    /// The line under the list of tests that leads there.
    pub(super) fn artex_away_line(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.parts.artex.live.side == Side::Away;
        let all = keyed(entry("artex-archived", on)).role(Role::Button).aria_label("Archived").child("Archived");
        all.on_click(cx.listener(|this, _, window, cx| {
            this.parts.artex.live.side = Side::Away;
            this.artex_trace(window, cx);
            cx.notify();
        })).into_any_element()
    }
}

/// Whether anything of it is still on its way.
pub fn moving(all: &[Packed]) -> bool {
    all.iter().any(Packed::busy)
}

#[cfg(test)]
mod tests {
    use super::{Packed, moving};
    use serde_json::{from_value, json};

    #[test]
    fn a_packed_test_says_how_it_stands() {
        let of = |state: &str| from_value::<Packed>(json!({ "id": 3, "state": state, "task_name": " ", "task_goal": "Find it", "archived_at": null })).unwrap();
        assert!(of("archiving").busy() && moving(&[of("ready"), of("deleting")]) && !moving(&[of("ready"), of("archive_failed")]));
        assert_eq!((of("ready").title(), of("ready").said()), ("Find it", String::new()));
        assert_eq!(of("archive_failed").said(), "That did not work: Artex gives no reason.");
    }
}
