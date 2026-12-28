//! Asks what a new list is about: its items, what to do with each, and what comes back.

use super::items::{self, Items, sift};
use super::rules::{AT_ONCE, COLUMNS, Column, Kind, Spec, Stand};
use super::{ID, many, provider, whole, words};
use crate::board::wait::by_key;
use crate::dialog::{body, foot, put_back};
use crate::cyber::{badge, offered};
use crate::look::*;
use crate::omp::Mode;
use crate::{Page, Luma};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

/// A file with items may be so large, in bytes.
const LARGEST: u64 = 20 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Lines,
    Table,
    Files,
}

const SOURCES: [(Source, &str); 3] = [(Source::Lines, "Lines"), (Source::Table, "Table"), (Source::Files, "Files")];
const KINDS: [(Kind, &str); 4] = [(Kind::Text, "Text"), (Kind::Number, "Number"), (Kind::YesNo, "Yes or no"), (Kind::Choice, "One of")];

/// What stands in the place of typed items.
enum Held {
    /// The text of a file.
    Text(SharedString),
    /// Those of the list that is being changed.
    Items(Items),
}

/// An answer that every item gets, as it is being written.
struct Answer {
    name: Entity<InputState>,
    kind: Kind,
    choices: Entity<InputState>,
}

pub enum Dialog {
    New(Box<Form>),
    /// Rows go into the book of findings, each answer as a part of one.
    Findings(super::view::Match),
}

pub struct Form {
    folder: String,
    /// The list that it is made of.
    from: Option<u64>,
    /// All that stood in it when it opened.
    was: Value,
    source: Source,
    text: Entity<TextareaState>,
    /// A file with items by its name, or those there were.
    file: Option<(String, Held)>,
    pattern: Entity<InputState>,
    /// What the text, the file or the pattern gives, or why that is nothing.
    items: Result<Items, String>,
    /// Counts the searches for files, for a late one is of no use.
    asked: usize,
    looking: bool,
    job: Entity<TextareaState>,
    answers: Vec<Answer>,
    /// The route, or "", and the model.
    model: (String, String),
    mode: Mode,
    each: usize,
    at_once: usize,
    most: u8,
    /// Searches for a model.
    find: Option<Entity<InputState>>,
    saving: bool,
    wrong: Option<String>,
}

impl Form {
    pub(super) fn typed(&self, cx: &App) -> bool {
        self.all(cx) != self.was
    }

    /// All that stands in it, but not what its items came to.
    fn all(&self, cx: &App) -> Value {
        let answers: Vec<_> = self.answers.iter().map(|a| json!([a.name.read(cx).value().to_string(), a.kind, a.choices.read(cx).value().to_string()])).collect();
        let texts = [self.text.read(cx).value(), self.job.read(cx).value(), self.pattern.read(cx).value()].map(|text| text.to_string());
        json!([self.source as u8, texts, self.file.as_ref().map(|f| &f.0), answers, self.model, self.mode, self.each, self.at_once, self.most])
    }

    /// What the person asks for, or what is missing.
    fn spec(&self, cx: &App) -> Result<(Spec, Vec<Vec<String>>), String> {
        let items = self.items.clone()?;
        if items.all.is_empty() {
            return Err("There is nothing in the list yet.".into());
        }
        let text = self.job.read(cx).value().trim().to_string();
        if text.is_empty() {
            return Err("Say what to do with each item.".into());
        }
        let mut columns: Vec<Column> = vec![];
        for answer in &self.answers {
            let name = answer.name.read(cx).value().trim().to_string();
            let mut choices: Vec<String> = vec![];
            for choice in answer.choices.read(cx).value().split(',').map(str::trim).filter(|c| !c.is_empty()) {
                if !choices.iter().any(|c| c.to_lowercase() == choice.to_lowercase()) {
                    choices.push(choice.into());
                }
            }
            if name.is_empty() {
                return Err("Give each answer a name.".into());
            }
            if columns.iter().any(|c| c.name.to_lowercase() == name.to_lowercase()) {
                return Err(format!("There are two answers called \"{name}\"."));
            }
            if answer.kind == Kind::Choice && choices.len() < 2 {
                return Err(format!("Write what \"{name}\" can be, with commas between."));
            }
            columns.push(Column { name, kind: answer.kind, choices: if answer.kind == Kind::Choice { choices } else { vec![] } });
        }
        if let Some(place) = words::places(&text).into_iter().find(|p| !items.names.iter().any(|n| n == p) && !(items.names.len() == 1 && *p == "item")) {
            return Err(format!("There is no field called \"{place}\". There is {}.", items.names.join(", ")));
        }
        if self.model.1.is_empty() {
            return Err("Pick a model.".into());
        }
        let files = self.source == Source::Files;
        let pattern = if files { self.pattern.read(cx).value().trim().to_string() } else { String::new() };
        let (route, model) = self.model.clone();
        Ok((Spec { text, names: items.names, files, pattern, columns, route, model, mode: self.mode, each: self.each, at_once: self.at_once, most: self.most }, items.all))
    }
}

/// The items in a text.
fn typed(text: &str, table: bool, folder: &str) -> Result<Items, String> {
    let read = if table && !text.trim().is_empty() { items::table(text) } else { Ok(items::lines(text)) };
    read.map(|all| sift(all, folder))
}

/// A name for a list: what is done, in a few words.
fn title(job: &str) -> String {
    let line = job.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("List").replace("{{item}}", "it").replace("{{file}}", "it").replace("{{", "").replace("}}", "");
    let end = line.find(['.', '?', '!', ':']).filter(|end| *end > 8).unwrap_or(line.len());
    let line = line[..end].trim();
    if line.chars().count() <= 60 { line.into() } else { format!("{}…", line.chars().take(59).collect::<String>().trim_end()) }
}

/// How many items there are, and what became of the others.
fn said(items: &Items) -> (String, Vec<String>) {
    let some = |all: &[String]| {
        let first: Vec<_> = all.iter().take(3).map(|i| if i.chars().count() > 40 { format!("{}…", i.chars().take(39).collect::<String>()) } else { i.clone() }).collect();
        format!("{}{}", first.join(", "), if all.len() > 3 { " and more" } else { "" })
    };
    let mut more = vec![];
    if !items.twice.is_empty() {
        more.push(format!("{} there more than once and done once: {}", if items.twice.len() == 1 { "1 is".into() } else { format!("{} are", items.twice.len()) }, some(&items.twice)));
    }
    if !items.outside.is_empty() {
        more.push(format!("{} left out, for it lies outside of this folder: {}", items.outside.len(), some(&items.outside)));
    }
    if items.long > 0 {
        more.push(format!("{} left out, for an item has {} letters at most", items.long, items::LONGEST));
    }
    if items.over > 0 {
        more.push(format!("{} left out, for a list has {} items at most", whole(items.over), whole(items::MOST)));
    }
    (many(items.all.len(), "item"), more)
}

impl super::Many {
    fn form(&mut self) -> Option<&mut Form> {
        match &mut self.dialog {
            Some(Dialog::New(form)) => Some(form),
            _ => None,
        }
    }

    /// What was typed stays for the next time.
    pub fn close(&mut self) {
        if let Some(Dialog::New(form)) = self.dialog.take() && !form.saving {
            self.left.push(*form);
        }
    }

    /// The list is gone, and so is what was put aside about it.
    pub fn forget(&mut self, id: u64) {
        self.lists.retain(|l| l.id != id);
        self.left.retain(|form| form.from != Some(id));
    }
}

impl Luma {
    /// Opens the form, empty or with what another list has.
    pub(super) fn many_new(&mut self, from: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.saved.project.clone() else { return self.fail("Open a folder first. A list belongs to one.".into(), window, cx) };
        // What was typed before a click beside it is still there.
        self.parts.many.close();
        if let Some(mut left) = put_back(&mut self.parts.many.left, |left| left.typed(cx), |left| left.from == from && left.folder == folder) {
            left.wrong = None;
            self.parts.many.dialog = Some(Dialog::New(Box::new(left)));
            return cx.notify();
        }
        let old = from.and_then(|id| self.parts.many.list(id));
        let spec = old.map(|l| l.spec.clone()).unwrap_or_default();
        let source = if spec.files { Source::Files } else if spec.names.len() > 1 { Source::Table } else { Source::Lines };
        let given = old.map(|l| Items { names: spec.names.clone(), all: l.rows.iter().map(|r| r.given.clone()).collect(), ..Default::default() });
        let items = given.clone().unwrap_or_default();
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("One item in each line, such as a function, a file or a name").auto_grow(4, 8));
        cx.subscribe_in(&text, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Change) { this.many_read_items(window, cx) }).detach();
        let pattern = cx.new(|cx| InputState::new(window, cx).placeholder("src/**/*.cpp").default_value(spec.pattern.clone()));
        cx.subscribe_in(&pattern, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Change) { this.many_read_items(window, cx) }).detach();
        let job = cx.new(|cx| TextareaState::new(window, cx).placeholder("Say what {{item}} does and whether it writes to a file.").auto_grow(3, 8).default_value(spec.text.clone()));
        cx.subscribe(&job, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }).detach();
        let answers = spec.columns.iter().map(|c| answer(c, window, cx)).collect();
        let model = if spec.model.is_empty() { self.many_usual() } else { (spec.route.clone(), spec.model.clone()) };
        text.update(cx, |text, cx| text.focus(window, cx));
        let mut form = Form {
            folder,
            from,
            was: Value::Null,
            source,
            text,
            file: given.filter(|_| source != Source::Files).map(|given| ("The items of this list".into(), Held::Items(given))),
            pattern,
            items: Ok(items),
            asked: 0,
            looking: false,
            job,
            answers,
            model,
            mode: if spec.mode == Mode::Full { Mode::Ask } else { spec.mode },
            each: spec.each,
            at_once: spec.at_once,
            most: spec.most,
            find: None,
            saving: false,
            wrong: None,
        };
        form.was = form.all(cx);
        self.parts.many.dialog = Some(Dialog::New(Box::new(form)));
        cx.notify();
    }

    /// What new chats start with if a plan pays for it, or else the first that a plan pays for.
    fn many_usual(&self) -> (String, String) {
        let paid = |model: &String| by_key(&self.state.snapshot, provider(model));
        let own = self.model_of(None).filter(|m| !paid(m)).map(|m| (String::new(), m));
        own.or_else(|| self.many_routes().into_iter().find(|(_, _, model)| !paid(model)).map(|(id, _, model)| (id, model))).unwrap_or_default()
    }

    /// The route and model of the form. The models may only be known after it was opened.
    fn many_picked(&self, form: &Form) -> (String, String) {
        if form.model.1.is_empty() { self.many_usual() } else { form.model.clone() }
    }

    /// The routes that have a model now: id, name, model.
    fn many_routes(&self) -> Vec<(String, String, String)> {
        let s = &self.state.snapshot;
        let one = |(id, route): (&String, &crate::hub::Route)| {
            let step = route.resolved.chain.iter().find(|c| c.ready && s.has(&c.provider, &c.model))?;
            Some((id.clone(), if route.label.is_empty() { id.clone() } else { route.label.clone() }, format!("{}/{}", step.provider, step.model)))
        };
        s.categories.iter().filter_map(one).collect()
    }

    /// Reads the items anew after something about them changed.
    fn many_read_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.parts.many.form() else { return };
        form.asked += 1;
        (form.wrong, form.looking) = (None, false);
        let (asked, folder, table) = (form.asked, form.folder.clone(), form.source == Source::Table);
        let pattern = form.pattern.read(cx).value().trim().to_string();
        let files = form.source == Source::Files;
        let held = match &form.file {
            _ if files && !pattern.is_empty() => SharedString::default(),
            _ if files => {
                form.items = Ok(Items::default());
                return cx.notify();
            }
            Some((_, Held::Items(items))) => {
                form.items = Ok(items.clone());
                return cx.notify();
            }
            Some((_, Held::Text(text))) => text.clone(),
            None => {
                form.items = typed(&form.text.read(cx).value(), table, &folder);
                return cx.notify();
            }
        };
        form.looking = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            // A person who is still typing changes it again.
            cx.background_executor().timer(std::time::Duration::from_millis(if files { 350 } else { 0 })).await;
            if !this.update(cx, |this, _| this.parts.many.form().is_some_and(|f| f.asked == asked)).unwrap_or(false) {
                return;
            }
            let find = move || match files {
                true => items::files(Path::new(&folder), &pattern).map(|all| sift((vec!["file".into()], all.into_iter().map(|f| vec![f]).collect()), &folder)),
                false => typed(&held, table, &folder),
            };
            let found = cx.background_spawn(async move { find() }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(form) = this.parts.many.form().filter(|f| f.asked == asked) {
                    (form.items, form.looking) = (found, false);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes the items out of a file. That only reads its text, whatever kind of file it is.
    fn many_pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Open".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let read = cx.background_spawn(async move {
                if std::fs::metadata(&path).map_err(|e| e.to_string())?.len() > LARGEST {
                    return Err("It is larger than 20 MB.".to_string());
                }
                std::fs::read(&path).map(|bytes| SharedString::from(items::decoded(&bytes))).map_err(|e| e.to_string())
            });
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(form) = this.parts.many.form() else { return };
                match read {
                    Ok(text) => {
                        if [".csv", ".tsv"].iter().any(|end| name.to_lowercase().ends_with(end)) {
                            form.source = Source::Table;
                        }
                        form.file = Some((name, Held::Text(text)));
                        this.many_read_items(window, cx);
                    }
                    Err(why) => form.wrong = Some(format!("{name} could not be read: {why}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps the list and does the first few of it.
    fn many_begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let usual = self.many_usual();
        let form = self.parts.many.form().filter(|f| !f.saving && !f.looking).map(|f| {
            if f.model.1.is_empty() {
                f.model = usual;
            }
            f.spec(cx)
        });
        let spec = match form {
            Some(Ok(spec)) => spec,
            Some(Err(why)) => {
                self.parts.many.form().into_iter().for_each(|f| f.wrong = Some(why.clone()));
                return cx.notify();
            }
            None => return,
        };
        let Some(form) = self.parts.many.form() else { return };
        let ((spec, items), from, folder) = (spec, form.from, form.folder.clone());
        form.saving = true;
        cx.notify();
        let instead = self.many_instead(from);
        if let Some(from) = from {
            self.many_stop(from, window, cx);
        }
        let ask = json!({ "op": "many_new", "cwd": folder, "title": title(&spec.text), "spec": spec, "state": Stand::default(), "items": items, "from": from, "instead": instead });
        self.ask_many(ask, window, cx, move |this, said, window, cx| {
            let id = match said.map(|v| v["job"].as_u64().unwrap_or(0)) {
                Ok(id) => id,
                Err(why) => {
                    return match this.parts.many.form() {
                        Some(form) => (form.saving, form.wrong) = (false, Some(why)),
                        None => this.fail(why, window, cx),
                    };
                }
            };
            let m = &mut this.parts.many;
            // It may have been closed meanwhile, and another one be open.
            if m.form().is_some_and(|form| form.saving) {
                m.dialog = None;
            }
            from.filter(|_| instead).into_iter().for_each(|from| m.forget(from));
            this.many_first(id, folder, window, cx);
        });
    }

    /// Whether a new list takes the place of the one it is made of. One that was worked on stays.
    fn many_instead(&self, from: Option<u64>) -> bool {
        from.and_then(|id| self.parts.many.list(id)).is_some_and(super::List::only_tried)
    }

    /// Opens a new list, and has its first items done.
    fn many_first(&mut self, id: u64, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_many(json!({ "op": "many_read", "job": id }), window, cx, move |this, said, window, cx| {
            let Some(w) = said.ok().and_then(|v| serde_json::from_value::<super::Whole>(v).ok()) else { return this.many_look(window, cx) };
            this.parts.many.lists.retain(|l| l.id != id);
            this.parts.many.lists.push(super::List::new(w.id, w.folder, w.title, w.spec, w.rows, w.state));
            if this.saved.project.as_ref() == Some(&folder) {
                this.go(Page::More(ID), window, cx);
                this.many_open(Some(id), window, cx);
            }
            this.many_try(id, 1, window, cx);
            this.many_look(window, cx);
        });
    }

    pub(super) fn many_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.parts.many.dialog.as_ref()? {
            Dialog::New(form) if form.find.is_some() => self.many_models(form, cx),
            Dialog::New(form) => self.many_form(form, cx),
            Dialog::Findings(m) => self.many_match(m, cx),
        })
    }

    /// Changes something in the form.
    fn many_set(&mut self, cx: &mut Context<Self>, act: impl FnOnce(&mut Form)) {
        if let Some(form) = self.parts.many.form() {
            form.wrong = None;
            act(form);
        }
        cx.notify();
    }

    /// Back from the search for a model. The keyboard goes on in the form, and not in the page behind it.
    fn many_searched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.many_set(cx, |f| f.find = None);
        if let Some(form) = self.parts.many.form() {
            form.job.clone().update(cx, |job, cx| job.focus(window, cx));
        }
    }

    fn many_form(&self, form: &Form, cx: &mut Context<Self>) -> AnyElement {
        let narrow = Room::now().window <= 560.;
        let fits = form.items.as_ref().map_or(0, |i| i.all.len());
        let body = body("many-form").child(self.many_items(form, cx)).child(self.many_job(form, cx)).child(self.many_answers(form, narrow, cx)).child(self.many_how(form, narrow, cx));
        let label = match fits {
            _ if form.saving => "Starting…".into(),
            1..=3 => format!("Do {}", if fits == 1 { "it" } else { "them" }),
            _ => "Try the first 3".to_string(),
        };
        let go = button("many-begin", label).primary().disabled(form.saving || form.looking).on_click(cx.listener(|this, _, window, cx| this.many_begin(window, cx)));
        let costs = by_key(&self.state.snapshot, provider(&self.many_picked(form).1)).then(|| small().child("This account is paid by use (API key), so every item costs money."));
        let wrong = form.wrong.clone().map(|why| small().text_color(rgb(BAD)).child(why));
        let foot = foot().child(div().flex_1().min_w_0().children(wrong.or(costs))).child(self.cancel("Cancel", cx)).child(go);
        let (title, about) = match form.from {
            Some(_) if self.many_instead(form.from) => ("Change the job", "The list starts over with this. What a model refused stays refused."),
            Some(from) if self.parts.many.list(from).is_some_and(super::List::works) => ("Change the job", "This makes a new list. The old one stops, and what is done stays there. What a model refused stays refused."),
            Some(_) => ("Change the job", "This makes a new list, and the old one stays as it is. What a model refused stays refused."),
            None => ("New list", ""),
        };
        self.modal(660., title, about, body, foot, cx)
    }

    fn many_items(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let sources = SOURCES.iter().map(|(source, name)| {
            let source = *source;
            part(SharedString::from(format!("many-{name}")), *name, form.source == source).on_click(cx.listener(move |this, _, window, cx| {
                this.many_set(cx, |f| f.source = source);
                if let Some(form) = this.parts.many.form() {
                    match source {
                        Source::Files => form.pattern.update(cx, |input, cx| input.focus(window, cx)),
                        _ if form.file.is_none() => form.text.update(cx, |text, cx| text.focus(window, cx)),
                        _ => {}
                    }
                }
                this.many_read_items(window, cx);
            }))
        });
        let open = (form.source != Source::Files && form.file.is_none()).then(|| button("many-file", "Open a file…").ghost().on_click(cx.listener(|this, _, window, cx| this.many_pick_file(window, cx))));
        let head = row().justify_between().gap_2().child(segment().children(sources)).children(open);
        let place = match (&form.file, form.source) {
            (_, Source::Files) => Input::new(&form.pattern).bg(rgb(INSET)).font_family(MONO).into_any_element(),
            (Some((name, _)), _) => {
                let away = Button::new("many-file-away").ghost().xsmall().icon(IconName::Close).tooltip("Take it out").accessibility_label("Take the file out").on_click(cx.listener(|this, _, window, cx| {
                    this.many_set(cx, |f| f.file = None);
                    this.many_read_items(window, cx);
                }));
                row().h(px(34.)).px(px(10.)).gap_2().rounded(px(6.)).border_1().border_color(rgb(LINE)).bg(rgb(INSET)).child(div().flex_1().min_w_0().truncate().child(name.clone())).child(away).into_any_element()
            }
            _ => Textarea::new(&form.text).bg(rgb(INSET)).into_any_element(),
        };
        let words = match &form.items {
            _ if form.looking => (Some(small().child("Looking through the folder…")), vec![]),
            Err(why) => (Some(small().text_color(rgb(BAD)).child(why.clone())), vec![]),
            Ok(items) if items.all.is_empty() && items.outside.is_empty() && items.long == 0 => {
                let hint = match form.source {
                    Source::Lines => None,
                    Source::Table => Some("The first line has the names of the columns."),
                    Source::Files => Some("Which files of this folder. * stands for any letters, ** for any folders. Several with commas between."),
                };
                (hint.map(|hint| small().child(hint)), vec![])
            }
            Ok(items) => {
                let (n, more) = said(items);
                (Some(small().text_color(rgb(SOFT)).child(n)), more)
            }
        };
        field("Items", col().gap(px(6.)).child(head).child(place).children(words.0).children(words.1.into_iter().map(|w| small().child(w))))
    }

    fn many_job(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let names: Vec<String> = form.items.as_ref().map(|i| i.names.clone()).unwrap_or_default();
        // A click writes the place of a column where the cursor is.
        let places = (names.len() > 1).then(|| {
            chips().children(names.into_iter().take(12).map(|name| {
                let place = format!("{{{{{name}}}}}");
                chip(SharedString::from(format!("many-place-{name}")), place.clone(), false).on_click(cx.listener(move |this, _, window, cx| {
                    let place = place.clone();
                    if let Some(form) = this.parts.many.form() {
                        form.job.update(cx, |job, cx| {
                            job.insert(place, window, cx);
                            job.focus(window, cx);
                        });
                    }
                }))
            }))
        });
        field("What to do with each", col().gap(px(6.)).child(Textarea::new(&form.job).bg(rgb(INSET))).children(places))
    }

    fn many_answers(&self, form: &Form, narrow: bool, cx: &mut Context<Self>) -> Div {
        let alone = form.answers.len() == 1;
        let rows = form.answers.iter().enumerate().map(|(i, a)| {
            let view = cx.entity();
            let name = KINDS.iter().find(|k| k.0 == a.kind).map_or("", |k| k.1);
            let now = a.kind;
            let kind = button(("many-kind", i), name).outline().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _, _| {
                KINDS.iter().fold(menu, |menu, (kind, name)| {
                    let (view, kind) = (view.clone(), *kind);
                    menu.item(PopupMenuItem::new(*name).checked(kind == now).on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| this.many_set(cx, |f| f.answers.iter_mut().skip(i).take(1).for_each(|a| a.kind = kind)));
                    }))
                })
            });
            let away = (!alone).then(|| {
                Button::new(("many-answer-away", i)).ghost().small().icon(IconName::Close).tooltip("Remove").accessibility_label("Remove this answer").on_click(cx.listener(move |this, _, _, cx| {
                    this.many_set(cx, |f| if f.answers.len() > 1 && i < f.answers.len() { f.answers.remove(i); });
                }))
            });
            let choices = (a.kind == Kind::Choice).then(|| Input::new(&a.choices).bg(rgb(INSET)));
            let first = row().gap_2().child(div().flex_1().min_w_0().child(Input::new(&a.name).bg(rgb(INSET)))).child(div().flex_none().child(kind));
            if narrow {
                col().gap(px(5.)).child(first.children(away)).children(choices)
            } else {
                col().child(first.children(choices.map(|c| div().flex_1().min_w_0().child(c))).children(away))
            }
        });
        let more = (form.answers.len() < COLUMNS).then(|| {
            row().child(button("many-answer", "+ Another answer").ghost().ml(px(-9.)).on_click(cx.listener(|this, _, window, cx| {
                let new = answer(&Column::default(), window, cx);
                new.name.update(cx, |name, cx| name.focus(window, cx));
                this.many_set(cx, |f| f.answers.push(new));
            })))
        });
        field("What comes back for each", col().gap(px(6.)).children(rows).children(more))
    }

    fn many_how(&self, form: &Form, narrow: bool, cx: &mut Context<Self>) -> Div {
        let view = cx.entity();
        let modes = [(Mode::Read, "Look only"), (Mode::Ask, "Ask first")].map(|(mode, name)| part(SharedString::from(format!("many-{}", name.replace(' ', "-"))), name, form.mode == mode).on_click(cx.listener(move |this, _, _, cx| this.many_set(cx, |f| f.mode = mode))));
        let some = |id: &'static str, now: usize, all: &'static [usize], end: &'static str, set: fn(&mut Form, usize)| {
            let view = view.clone();
            button(id, format!("{now}{end}")).outline().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _, _| {
                all.iter().fold(menu, |menu, n| {
                    let (view, n) = (view.clone(), *n);
                    menu.item(PopupMenuItem::new(format!("{n}{end}")).checked(n == now).on_click(move |_, _, cx| view.update(cx, |this, cx| this.many_set(cx, |f| set(f, n)))))
                })
            })
        };
        let each = some("many-each", form.each, &[1, 2, 3, 5, 8, 10, 15, 20], "", |f, n| f.each = n);
        let at_once = some("many-at-once", form.at_once, &[1, 2, 3, 4, 6, 8, 12, AT_ONCE], "", |f, n| f.at_once = n);
        let most = some("many-most", form.most.into(), &[30, 50, 60, 70, 80, 90, 100], " %", |f, n| f.most = n as u8);
        let line = |all: Vec<Div>| div().grid().grid_cols(if narrow { 2 } else { 3 }).gap_3().children(all);
        let who = div().grid().grid_cols(if narrow { 1 } else { 2 }).gap_3().child(field("Model", row().child(self.many_model_button(form, cx)))).child(field("What they may do", row().child(segment().children(modes))));
        let plan = !by_key(&self.state.snapshot, provider(&self.many_picked(form).1));
        let mut numbers = vec![field("Items for one agent", row().child(each)), field("Agents at once, at most", row().child(at_once))];
        if plan {
            numbers.push(field("Of the plan, at most", row().child(most)));
        }
        col().gap_3().child(who).child(line(numbers))
    }

    fn many_model_button(&self, form: &Form, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = &self.state.snapshot;
        let (view, (route, model)) = (cx.entity(), self.many_picked(form));
        let label = match (model.is_empty(), self.state.snapshot.categories.get(&route)) {
            (true, _) => "Pick a model".to_string(),
            (_, Some(r)) if !route.is_empty() => format!("{}: {}", if r.label.is_empty() { &route } else { &r.label }, self.many_model(&model)),
            _ => self.many_model(&model),
        };
        let routes: Vec<_> = self.many_routes().into_iter().map(|(id, name, model)| (format!("{name}: {}", self.many_model(&model)), id, model)).collect();
        let mut firsts: Vec<_> = s.accounts_by_use().into_iter().filter(|a| !s.beside_plan(&a.provider)).map(|a| format!("{}/{}", a.provider, a.first_model)).filter(|m| s.choices().contains(m)).map(|m| (self.many_model(&m), String::new(), m)).collect();
        firsts.sort_by_key(|f| by_key(s, provider(&f.2)));
        button("many-model", label).outline().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _, _| {
            let add = |menu: PopupMenu, all: &[(String, String, String)]| {
                all.iter().fold(menu, |menu, (words, id, model)| {
                    let (view, words, pick, by) = (view.clone(), words.clone(), (id.clone(), model.clone()), model.clone());
                    let on = pick == (route.clone(), by.clone());
                    let line = PopupMenuItem::element(move |_, _| offered(&by, div().max_w(px(280.)).truncate().child(words.clone()))).checked(on);
                    menu.item(line.on_click(move |_, _, cx| view.update(cx, |this, cx| this.many_set(cx, |f| f.model = pick.clone()))))
                })
            };
            let menu = add(menu.min_w(px(220.)).max_h(px(320.)).scrollable(true), &routes);
            let menu = if routes.is_empty() || firsts.is_empty() { menu } else { menu.separator() };
            let view = view.clone();
            add(menu, &firsts).item(PopupMenuItem::new("Another model…").on_click(move |_, window, cx| {
                view.update(cx, |this, cx| {
                    let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search models…"));
                    cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }).detach();
                    find.update(cx, |find, cx| find.focus(window, cx));
                    this.many_set(cx, |f| f.find = Some(find));
                });
            }))
        })
    }

    /// Every model there is, to pick one for the form.
    fn many_models(&self, form: &Form, cx: &mut Context<Self>) -> AnyElement {
        let Some(find) = &form.find else { return div().into_any_element() };
        let s = &self.state.snapshot;
        let typed = find.read(cx).value().trim().to_lowercase();
        let mut all: Vec<_> = s.accounts_by_use().into_iter().filter(|a| !s.beside_plan(&a.provider)).flat_map(|a| s.models(&a.provider, &a.profile).iter().map(move |m| format!("{}/{}", a.provider, m.id)).collect::<Vec<_>>()).collect();
        all.sort_by_key(|m| by_key(s, provider(m)));
        // Two accounts of one provider have the same models.
        let mut seen = HashSet::new();
        all.retain(|m| seen.insert(m.clone()));
        let shown: Vec<_> = all.into_iter().map(|m| (self.many_seller(&m), m)).filter(|(seller, m)| format!("{seller} {m}").to_lowercase().contains(&typed)).collect();
        let none = shown.is_empty().then(|| empty("No model like this."));
        let rows = shown.into_iter().map(|(seller, model)| {
            let words = self.many_model(&model);
            let line = row().gap_3().child(dot(maker(&model))).child(col().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(words.clone())).child(small().truncate().child(seller))).children(badge(&model));
            keyed(entry(SharedString::from(format!("many-pick-{model}")), false)).aria_label(words).child(line).on_click(cx.listener(move |this, _, window, cx| {
                this.many_set(cx, |f| f.model = (String::new(), model.clone()));
                this.many_searched(window, cx);
            }))
        });
        let body = body("many-models").child(Input::new(find).bg(rgb(INSET))).child(col().children(rows)).children(none);
        let back = button("many-models-back", "Back").outline().on_click(cx.listener(|this, _, window, cx| this.many_searched(window, cx)));
        self.modal(460., "Pick a model", "", body, foot().justify_end().child(back), cx)
    }
}

fn answer(column: &Column, window: &mut Window, cx: &mut Context<Luma>) -> Answer {
    let mut line = |hint: &'static str, value: String| cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value));
    Answer { name: line("Its name, such as Purpose", column.name.clone()), kind: column.kind, choices: line("file, network, memory", column.choices.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::{Items, said, title};

    #[test]
    fn a_list_is_named_by_its_job() {
        assert_eq!(title("\nSay what {{item}} does. Then more."), "Say what it does");
        assert_eq!(title("A. b"), "A. b");
        assert_eq!(title(&"word ".repeat(40)).chars().count(), 60);
    }

    #[test]
    fn what_was_left_out_is_said() {
        let items = Items { all: vec![vec!["a".into()]; 2], twice: vec!["b".into()], outside: vec!["../x".into(); 5], over: 3, ..Default::default() };
        let (n, more) = said(&items);
        assert_eq!((n.as_str(), more.len()), ("2 items", 3));
        assert_eq!((more[0].as_str(), more[1].as_str()), ("1 is there more than once and done once: b", "5 left out, for it lies outside of this folder: ../x, ../x, ../x and more"));
    }
}
