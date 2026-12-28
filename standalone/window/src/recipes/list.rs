//! What is offered over the message box after an `@`, and how a line of such a list looks.

use super::named::{self, File, holds_keys};
use crate::Luma;
use crate::hub;
use crate::look::*;
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// So long the names that were read count as those that are there.
const FRESH: Duration = Duration::from_secs(20);
/// How high a line is.
const HIGH: f32 = 28.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sort {
    File,
    Note,
    Finding,
    Answer,
}

impl Sort {
    const ALL: [Sort; 4] = [Sort::File, Sort::Note, Sort::Finding, Sort::Answer];

    fn name(self) -> &'static str {
        ["File", "Note", "Finding", "Answer"][self as usize]
    }

    fn icon(self) -> &'static str {
        ["file", "library", "crosshair", "message-square"][self as usize]
    }
}

/// Something that can be named.
#[derive(Clone, Debug, PartialEq)]
struct Offer {
    sort: Sort,
    /// What stands after the `@`.
    name: String,
    title: String,
    more: String,
}

/// What there is to name in a folder.
#[derive(Default)]
pub struct Near {
    folder: String,
    read: Option<Instant>,
    asked: usize,
    files: Vec<File>,
    /// Not all files are among them.
    over: bool,
    /// Findings and answers.
    records: Vec<Offer>,
    /// What fits the name that is being typed.
    found: Vec<Offer>,
    wanted: String,
    at: usize,
    /// The list was closed while the box said this.
    away: String,
}

/// How many of each sort are shown where there is not room for all: by turns, so that none hides another.
pub fn share_out<const N: usize>(have: [usize; N], mut room: usize) -> [usize; N] {
    let mut shown = [0; N];
    while room > 0 && shown != have {
        for i in 0..N {
            if shown[i] < have[i] && room > 0 {
                (shown[i], room) = (shown[i] + 1, room - 1);
            }
        }
    }
    shown
}

/// The lines that fit above the box, and leave the name of the page free.
pub fn room() -> usize {
    if Room::now().high < 700. { 6 } else { 8 }
}

/// One line: what it is called, a word about it, and at the end what sort of thing it is.
pub fn line(id: String, icon: &str, name: String, more: String, sort: &'static str, on: bool) -> impl StatefulInteractiveElement + IntoElement + use<> {
    row()
        .id(SharedString::from(id))
        .test_support()
        .aria_label(format!("{sort}: {name}"))
        .flex_none()
        .gap_2()
        .h(px(HIGH))
        .px_2()
        .rounded(px(6.))
        .cursor_pointer()
        .when(on, |d| d.bg(rgb(HOVER)))
        .hover(|d| d.bg(rgb(HOVER)))
        .child(Icon::empty().path(format!("icons/{icon}.svg")).size(px(14.)).flex_none().text_color(rgb(if on { SOFT } else { DIM })))
        .child(div().flex_none().max_w(relative(0.6)).truncate().child(name))
        .child(small().flex_1().min_w_0().truncate().child(more))
        .child(small().flex_none().child(sort))
}

fn one_line(text: &str, most: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

/// The findings and the answers of a folder, as the history lists them.
fn records(findings: &Value, turns: &Value) -> Vec<Offer> {
    let text = |v: &Value| one_line(v.as_str().unwrap_or_default(), 160);
    let finding = |f: &Value| Offer { sort: Sort::Finding, name: format!("finding:{}", f["id"]), title: text(&f["name"]), more: text(&f["claim"]) };
    let answer = |t: &Value| Offer { sort: Sort::Answer, name: text(&t["ref"]), title: text(&t["title"]), more: text(&t["reply"]) };
    let findings = findings["list"].as_array().into_iter().flatten().filter(|f| f["status"] != "wrong").map(finding);
    let turns = turns["turns"].as_array().into_iter().flatten().filter(|t| t["origin"] == "chat" && t["status"] == "done" && !t["reply"].as_str().unwrap_or_default().is_empty()).map(answer);
    findings.chain(turns).filter(|o| !o.title.is_empty()).collect()
}

/// What fits, best first, with as many of each sort as there is room for. A sort can be asked for by name: `note:plan`.
fn fitting(files: &[File], rest: &[Offer], typed: &str, room: usize) -> Vec<Offer> {
    let low = typed.to_lowercase();
    let of = |sort: Sort, offers: &[Offer]| -> Vec<Offer> {
        let mut all: Vec<_> = offers.iter().filter(|o| o.sort == sort).filter_map(|o| Some((named::fits(&o.name.to_lowercase(), 0, &low).or_else(|| named::fits(&o.title.to_lowercase(), 0, &low))?, o))).collect();
        all.sort_by_key(|(fits, _)| *fits);
        all.into_iter().map(|(_, o)| o.clone()).take(room).collect()
    };
    let file = |f: &File| {
        let (dir, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
        Offer { sort: Sort::File, name: f.path.clone(), title: name.into(), more: dir.into() }
    };
    let all = Sort::ALL.map(|sort| if sort == Sort::File { named::find(files, typed, room).into_iter().map(file).collect() } else { of(sort, rest) });
    let shown = share_out([all[0].len(), all[1].len(), all[2].len(), all[3].len()], room);
    all.into_iter().zip(shown).flat_map(|(offers, n)| offers.into_iter().take(n)).collect()
}

impl Luma {
    /// The folder of the chat on screen.
    pub(super) fn recipes_folder(&self) -> Option<String> {
        self.chat().map(|c| c.known.project.clone()).filter(|p| !p.is_empty()).or_else(|| self.saved.project.clone())
    }

    /// The name that is being typed, if there is something to offer for it.
    fn recipes_naming(&self, cx: &App) -> Option<(std::ops::Range<usize>, String)> {
        let input = self.input.read(cx);
        let text = input.value();
        let (place, typed) = named::typed(&text, input.cursor()).filter(|(_, name)| !crate::goto::word(name))?;
        (self.parts.recipes.near.away != *text).then(|| (place, typed.to_string()))
    }

    /// The box says something else. Looks for what fits, and reads the names if that was long ago.
    pub(super) fn recipes_typed(&mut self, cx: &mut Context<Self>) {
        let Some((_, typed)) = self.recipes_naming(cx) else { return };
        let Some(folder) = self.recipes_folder() else { return };
        if self.parts.recipes.near.folder != folder {
            self.parts.recipes.near = Near { folder, asked: self.parts.recipes.near.asked, ..Default::default() };
        }
        self.parts.recipes.near.at = 0;
        self.recipes_look(typed);
        if self.parts.recipes.near.read.is_none_or(|read| read.elapsed() > FRESH) {
            self.recipes_read_names(cx);
        }
        cx.notify();
    }

    fn recipes_look(&mut self, typed: String) {
        let here = self.saved.project.as_deref() == Some(&*self.parts.recipes.near.folder);
        let notes = self.vault_here().filter(|_| here).into_iter().flat_map(|v| &v.notes).map(|n| Offer { sort: Sort::Note, name: format!("note:{}", n.path), title: n.title.clone(), more: n.path.rsplit_once('/').map_or(String::new(), |(dir, _)| dir.into()) });
        let rest: Vec<_> = notes.chain(self.parts.recipes.near.records.iter().cloned()).collect();
        let near = &mut self.parts.recipes.near;
        near.found = fitting(&near.files, &rest, &typed, room());
        near.wanted = typed;
    }

    fn recipes_read_names(&mut self, cx: &mut Context<Self>) {
        let near = &mut self.parts.recipes.near;
        (near.read, near.asked) = (Some(Instant::now()), near.asked + 1);
        let (asked, folder) = (near.asked, near.folder.clone());
        let findings = self.history.ask(json!({ "op": "findings", "cwd": folder }));
        let turns = self.history.ask(json!({ "op": "list", "cwd": folder }));
        let files = cx.background_spawn(async move { named::files(&hub::home(), &folder) });
        cx.spawn(async move |this, cx| {
            let data = async |answer: Option<futures::channel::oneshot::Receiver<Value>>| match answer {
                Some(answer) => answer.await.map(|mut a| a["data"].take()).unwrap_or_default(),
                None => Value::Null,
            };
            let ((files, over), findings, turns) = futures::join!(files, data(findings), data(turns));
            let _ = this.update(cx, |this, cx| {
                let near = &mut this.parts.recipes.near;
                if near.asked != asked {
                    return;
                }
                (near.files, near.over, near.records) = (files, over, records(&findings, &turns));
                if let Some((_, typed)) = this.recipes_naming(cx) {
                    this.recipes_look(typed);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What is on offer now.
    fn recipes_offered(&self, cx: &App) -> &[Offer] {
        let near = &self.parts.recipes.near;
        let open = self.recipes_naming(cx).is_some_and(|(_, typed)| typed == near.wanted) && self.recipes_folder().as_deref() == Some(&*near.folder);
        if open { &near.found } else { &[] }
    }

    /// The list is there.
    pub fn recipes_offers(&self, cx: &App) -> bool {
        !self.recipes_offered(cx).is_empty()
    }

    /// True when the key was meant for the list.
    pub(super) fn recipes_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog_open || key.modifiers.modified() || !self.input.focus_handle(cx).is_focused(window) {
            return false;
        }
        let long = self.recipes_offered(cx).len();
        if long == 0 {
            return false;
        }
        let text = self.input.read(cx).value().to_string();
        let near = &mut self.parts.recipes.near;
        let at = near.at.min(long - 1);
        match key.key.as_str() {
            "down" => near.at = (at + 1) % long,
            "up" => near.at = (at + long - 1) % long,
            "escape" => near.away = text,
            // It is there in full already, so the message is meant.
            "enter" if near.found[at].name == near.wanted => return false,
            "enter" | "tab" => self.recipes_name(at, window, cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Puts the name of something in the place of what was typed of it.
    fn recipes_name(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((place, _)), Some(offer)) = (self.recipes_naming(cx), self.recipes_offered(cx).get(at)) else { return };
        let mark = named::mark(&offer.name);
        self.input.update(cx, |input, cx| {
            input.set_selected_range(place, cx);
            input.replace(format!("{mark} "), window, cx);
            input.focus(window, cx);
        });
    }

    /// Over the box: what can be named, or that a file with keys was named.
    pub(super) fn recipes_named(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let offered = self.recipes_offered(cx);
        if offered.is_empty() {
            let name = named::barred(&self.input.read(cx).value()).filter(|name| holds_keys(name))?;
            return Some(row().h(px(HIGH)).child(small().truncate().text_color(rgb(WAIT)).child(format!("{} may hold keys, so its text does not go along.", folder(&name)))).into_any_element());
        }
        let on = self.parts.recipes.near.at.min(offered.len() - 1);
        let lines: Vec<_> = offered.iter().enumerate().map(|(i, o)| line(format!("name-{}", o.name), o.sort.icon(), o.title.clone(), o.more.clone(), o.sort.name(), i == on)).collect();
        let lines = lines.into_iter().enumerate().map(|(i, line)| line.on_click(cx.listener(move |this, _, window, cx| this.recipes_name(i, window, cx))));
        let over = self.parts.recipes.near.over.then(|| small().px_2().pb_1().child(format!("This folder has more than {} files. Type a path to name one of the others.", named::FILES)));
        Some(col().mx(px(-6.)).children(lines).children(over).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{File, fitting, records, share_out};
    use serde_json::{Value, json};

    #[test]
    fn no_sort_hides_another() {
        assert_eq!(share_out([9, 9, 1], 7), [3, 3, 1]);
        assert_eq!(share_out([1, 0, 9], 7), [1, 0, 6]);
        assert_eq!((share_out([2, 1], 9), share_out([0, 0], 9), share_out([5, 5], 0)), ([2, 1], [0, 0], [0, 0]));
        assert_eq!(share_out([5, 5, 5], 2), [1, 1, 0]);
    }

    #[test]
    fn what_fits_is_offered_by_sort() {
        let files: Vec<_> = ["src/plan.rs", "a.md", "plans/x.md"].map(|p| File::new(p.into())).into();
        let rest = records(
            &json!({ "list": [{ "id": 7, "name": "plan_step", "claim": "a\n b", "status": "guess" }, { "id": 8, "name": "plan_old", "claim": "", "status": "wrong" }] }),
            &json!({ "turns": [{ "ref": "turn:3", "title": "What is the plan?", "reply": "This.", "origin": "chat", "status": "done" }, { "ref": "turn:4", "title": "plan it", "reply": "", "origin": "chat", "status": "done" }, { "ref": "turn:6", "title": "plan", "reply": "x", "origin": "chat", "status": "failed" }, { "ref": "turn:5", "title": "plan", "reply": "x", "origin": "check", "status": "done" }] }),
        );
        assert_eq!(rest.iter().map(|o| (&*o.name, &*o.more)).collect::<Vec<_>>(), [("finding:7", "a b"), ("turn:3", "This.")]);
        let names = |typed| fitting(&files, &rest, typed, 9).into_iter().map(|o| o.name).collect::<Vec<_>>();
        assert_eq!(names("PLAN"), ["src/plan.rs", "plans/x.md", "finding:7", "turn:3"]);
        assert_eq!((names("turn:"), names("finding:7"), names("nothing")), (vec!["turn:3".to_string()], vec!["finding:7".to_string()], vec![]));
        assert_eq!(fitting(&files, &rest, "", 3).len(), 3);
        assert!(records(&Value::Null, &Value::Null).is_empty());
    }
}
