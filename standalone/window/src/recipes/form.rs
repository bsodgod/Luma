//! The two dialogs of a recipe: the one that fills it in and sends it, and the one it is written in.

use super::list::room;
use super::named::{holds_keys, near};
use super::recipe::{Blank, Kind, Recipe, Values, What, fill, keys};
use super::view::{access_color, preview, with_skills};
use super::Form;
use crate::Luma;
use crate::chat::pictures::Words;
use crate::look::*;
use crate::omp::Mode;
use crate::squad::SIZES;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::Path;

/// Where the text goes: into the box that is open, or into a new chat.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Here,
    New,
}

/// What a blank is filled in with.
enum Field {
    Line(Entity<InputState>),
    Page(Entity<TextareaState>),
    Pick(String),
}

impl Field {
    fn value(&self, cx: &App) -> String {
        match self {
            Field::Line(state) => state.read(cx).value().trim().into(),
            Field::Page(state) => state.read(cx).value().trim().into(),
            Field::Pick(value) => value.clone(),
        }
    }
}

pub struct Use {
    pub recipe: Recipe,
    place: Place,
    fields: Vec<Field>,
    wrong: Option<String>,
    _typing: Vec<Subscription>,
}

impl Use {
    pub fn typed(&self, cx: &App) -> bool {
        self.values(cx) != self.recipe.first()
    }

    fn values(&self, cx: &App) -> Values {
        self.recipe.blanks.iter().zip(&self.fields).map(|(b, field)| (b.key.clone(), field.value(cx))).collect()
    }
}

/// The first value that must not go along.
pub fn barred(recipe: &Recipe, values: &Values) -> Option<String> {
    let files = recipe.blanks.iter().filter(|b| matches!(b.kind, Kind::File | Kind::Folder));
    let name = files.filter_map(|b| values.get(&b.key)).find(|v| holds_keys(v))?;
    Some(format!("{} may hold keys, so it cannot be given to a model.", folder(name)))
}

/// A blank as it is written.
struct Row {
    key: String,
    kind: Kind,
    must: bool,
    label: Entity<InputState>,
    /// What it says at first: in a line, or in more for a longer text.
    line: Entity<InputState>,
    page: Entity<TextareaState>,
    options: Entity<TextareaState>,
}

impl Row {
    fn first(&self, cx: &App) -> String {
        if self.kind == Kind::Long { self.page.read(cx).value().trim_end().into() } else { self.line.read(cx).value().trim().into() }
    }

    /// Fills in what it says at first, in the field that its kind has.
    fn start(&self, first: String, window: &mut Window, cx: &mut Context<Luma>) {
        match self.kind {
            Kind::Long => self.page.update(cx, |input, cx| input.set_value(first, window, cx)),
            _ => self.line.update(cx, |input, cx| input.set_value(one_line(&first), window, cx)),
        }
    }
}

pub struct Edit {
    /// The name of the one that is changed.
    pub old: Option<String>,
    /// What it was opened with, and what the fields made of that.
    given: Recipe,
    was: Recipe,
    name: Entity<InputState>,
    about: Entity<InputState>,
    text: Entity<TextareaState>,
    kind: What,
    size: usize,
    access: Mode,
    skills: Vec<String>,
    rows: Vec<Row>,
    wrong: Option<String>,
    _typing: Subscription,
}

impl Edit {
    fn recipe(&self, cx: &App) -> Recipe {
        let line = |state: &Entity<InputState>| one_line(&state.read(cx).value());
        let blank = |row: &Row| {
            let mut options: Vec<String> = row.options.read(cx).value().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            let mut default = row.first(cx);
            match row.kind {
                Kind::Choice if !options.contains(&default) => default.clear(),
                Kind::Choice => {}
                _ => options.clear(),
            }
            Blank { key: row.key.clone(), label: Some(line(&row.label)).filter(|l| !l.is_empty()).unwrap_or_else(|| Blank::new(&row.key).label), kind: row.kind, options, default, must: row.must }
        };
        let swarm = self.kind == What::Swarm;
        Recipe {
            name: line(&self.name),
            about: line(&self.about),
            kind: self.kind,
            text: self.text.read(cx).value().trim().into(),
            blanks: self.rows.iter().map(blank).collect(),
            size: swarm.then_some(self.size),
            access: swarm.then_some(self.access),
            skills: if swarm { self.skills.clone() } else { vec![] },
        }
    }

    pub fn typed(&self, cx: &App) -> bool {
        self.recipe(cx) != self.was
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Which row each blank of the text goes on with. One that has just got another name keeps all else it had.
fn follow(old: &[&str], new: &[&str]) -> Vec<Option<usize>> {
    let gone: Vec<_> = (0..old.len()).filter(|i| !new.contains(&old[*i])).collect();
    let come: Vec<_> = new.iter().filter(|key| !old.contains(key)).collect();
    let renamed = if let ([gone], [_]) = (&gone[..], &come[..]) { Some(*gone) } else { None };
    new.iter().map(|key| old.iter().position(|o| o == key).or(renamed)).collect()
}

/// Whether a later word of a name starts with what is typed, or the name itself. More than a word has to be its start,
/// for else it is a message.
fn inside(name: &str, typed: &str) -> Option<bool> {
    let (name, typed) = (name.to_lowercase(), typed.to_lowercase());
    match () {
        _ if name.starts_with(&typed) => Some(false),
        _ if !typed.contains(char::is_whitespace) && name.split_whitespace().any(|word| word.starts_with(&typed)) => Some(true),
        _ => None,
    }
}

/// Goes on writing in a field, behind what is there.
fn at_end(state: &Entity<InputState>, window: &mut Window, cx: &mut Context<Luma>) {
    state.update(cx, |input, cx| {
        let end = input.value().len();
        input.set_selected_range(end..end, cx);
        input.focus(window, cx);
    });
}

/// A name for a new blank that is not in the text yet.
fn unused(text: &str) -> String {
    let there = keys(text);
    std::iter::once("blank".to_string()).chain((2..).map(|n| format!("blank {n}"))).find(|key| !there.contains(&&**key)).unwrap_or_default()
}

/// A button with a list to pick from. `set` gets the place of what was picked.
fn choice(id: impl Into<ElementId>, label: String, all: Vec<String>, now: usize, view: Entity<Luma>, set: impl Fn(&mut Luma, usize, &mut Window, &mut Context<Luma>) + Clone + 'static) -> impl IntoElement {
    button(id, label).outline().max_w_full().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
        all.iter().enumerate().fold(menu.scrollable(true).max_h(px(320.)), |menu, (i, name)| {
            let (view, set) = (view.clone(), set.clone());
            menu.item(PopupMenuItem::new(name.clone()).checked(i == now).on_click(move |_, window, cx| view.update(cx, |this, cx| {
                set(this, i, window, cx);
                cx.notify();
            })))
        })
    })
}

impl Luma {
    fn recipes_using(&mut self) -> Option<&mut Use> {
        if let Some(Form::Use(form)) = &mut self.parts.recipes.form { Some(form) } else { None }
    }

    fn recipes_editing(&mut self) -> Option<&mut Edit> {
        if let Some(Form::Edit(form)) = &mut self.parts.recipes.form { Some(form) } else { None }
    }

    /// Opens a recipe to be filled in. A message without blanks goes into the box at once.
    pub fn recipes_use(&mut self, name: &str, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recipe) = self.parts.recipes.named(name).cloned() else { return };
        if recipe.kind == What::Message && recipe.blanks.is_empty() {
            return self.recipes_put(fill(&recipe.text, &Values::new()), place, false, window, cx);
        }
        if self.parts.recipes.reopen(|form| matches!(form, Form::Use(form) if form.recipe == recipe), cx) {
            self.recipes_using().into_iter().for_each(|form| form.place = place);
            self.recipes_focus(window, cx);
            return cx.notify();
        }
        let (mut fields, mut _typing) = (vec![], vec![]);
        for b in &recipe.blanks {
            let first = b.first().to_string();
            fields.push(match b.kind {
                Kind::Choice => Field::Pick(first),
                Kind::Long => {
                    let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8).default_value(first));
                    _typing.push(cx.subscribe(&state, |this, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { this.recipes_filled(cx) }));
                    Field::Page(state)
                }
                _ => {
                    let state = cx.new(|cx| InputState::new(window, cx).default_value(first));
                    _typing.push(cx.subscribe_in(&state, window, |this, _, event: &InputEvent, window, cx| match event {
                        InputEvent::Change => this.recipes_filled(cx),
                        InputEvent::PressEnter { .. } => this.recipes_go(true, window, cx),
                        _ => {}
                    }));
                    Field::Line(state)
                }
            });
        }
        self.parts.recipes.form = Some(Form::Use(Use { recipe, place, fields, wrong: None, _typing }));
        self.recipes_focus(window, cx);
        cx.notify();
    }

    /// Puts the cursor into the first field one writes in.
    fn recipes_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.recipes_using().and_then(|form| form.fields.iter().find(|f| !matches!(f, Field::Pick(_)))) {
            Some(Field::Line(state)) => at_end(&state.clone(), window, cx),
            Some(Field::Page(state)) => state.clone().update(cx, |input, cx| {
                let end = input.value().len();
                input.set_selected_range(end..end, cx);
                input.focus(window, cx);
            }),
            _ => {}
        }
    }

    fn recipes_filled(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = self.recipes_using() {
            form.wrong = None;
        }
        cx.notify();
    }

    /// Sends what is filled in, puts it into the box, or starts the swarm.
    fn recipes_go(&mut self, send: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Use(form)) = &self.parts.recipes.form else { return };
        let (recipe, values, place) = (form.recipe.clone(), form.values(cx), form.place);
        let wrong = recipe.misses(&values).map(|b| format!("Fill in “{}” first.", b.label)).or_else(|| barred(&recipe, &values));
        let wrong = wrong.or_else(|| self.recipes_folder().is_none().then(|| "Open a folder first. Models work in one.".into()));
        let text = fill(&recipe.text, &values);
        let done = match wrong {
            Some(why) => Err(why),
            // OMP would run it as a command, and nobody has seen it in the box yet.
            None if text.starts_with('/') && send && !(recipe.kind == What::Swarm && self.starts_with_skill(&text)) => Err("It starts with /, like a command. Put it into the box and look at it there.".into()),
            None if recipe.kind == What::Swarm => self.recipes_swarm(&recipe, text, window, cx),
            None => {
                self.parts.recipes.form = None;
                self.recipes_put(text, place, send, window, cx);
                Ok(())
            }
        };
        if let (Err(why), Some(form)) = (done, self.recipes_using()) {
            form.wrong = Some(why);
        }
        cx.notify();
    }

    fn recipes_swarm(&mut self, recipe: &Recipe, goal: String, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let folder = self.saved.project.clone().ok_or("Open a folder first. Models work in one.")?;
        let first = self.board.plan.first(recipe.size());
        if let Some(why) = self.key_instead(None, first) {
            return Err(format!("{why} {}", crate::board::ELSEWHERE));
        }
        let id = self.start_swarm_said(&folder, goal, recipe.skills.clone(), recipe.access.unwrap_or_default(), recipe.size(), first, None, window, cx)?;
        self.parts.recipes.form = None;
        self.show_squad(Some(id), window, cx);
        Ok(())
    }

    /// Takes what is filled in to the form of a new job, where the person says when it runs.
    fn recipes_job(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Use(form)) = &self.parts.recipes.form else { return };
        let (recipe, values) = (form.recipe.clone(), form.values(cx));
        let wrong = recipe.misses(&values).map(|b| format!("Fill in “{}” first.", b.label)).or_else(|| barred(&recipe, &values));
        match (wrong, self.recipes_folder()) {
            (None, Some(_)) => {
                self.parts.recipes.form = None;
                let swarm = (recipe.kind == What::Swarm).then(|| recipe.size());
                self.jobs_of(&recipe.name, fill(&recipe.text, &values), swarm, recipe.access, window, cx);
            }
            (wrong, _) => if let Some(form) = self.recipes_using() {
                form.wrong = Some(wrong.unwrap_or_else(|| "Open a folder first. Models work in one.".into()));
            }
        }
        cx.notify();
    }

    /// Writes a text into the box. What was being written in a new chat stays there, under it or for the next message.
    fn recipes_put(&mut self, text: String, place: Place, send: bool, window: &mut Window, cx: &mut Context<Self>) {
        if place == Place::New {
            self.new_chat(window, cx);
        }
        let (recipe, mine) = (Words { text, ..Default::default() }, self.boxed(cx));
        if !(send && place == Place::New) {
            self.set_box(recipe.above(mine), window, cx);
            return if send { self.send(false, window, cx) };
        }
        self.set_box(recipe, window, cx);
        self.send(false, window, cx);
        // Where nothing went out, the recipe still stands there.
        let left = self.boxed(cx).above(mine);
        self.set_box(left, window, cx);
    }

    /// Lets the person pick a file or a folder for a blank.
    fn recipes_browse(&mut self, at: usize, dir: bool, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: !dir, directories: dir, multiple: false, prompt: Some("Choose".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let folder = this.recipes_folder().unwrap_or_default();
                let (Some(path), Some(form)) = (paths.first(), this.recipes_using()) else { return };
                if let Some(Field::Line(state)) = form.fields.get(at) {
                    let name = near(path, Path::new(&folder));
                    state.clone().update(cx, |input, cx| input.set_value(name, window, cx));
                }
                this.recipes_filled(cx);
            });
        })
        .detach();
    }

    pub(super) fn recipes_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.parts.recipes.form.as_ref()? {
            Form::Use(form) => self.use_dialog(form, cx),
            Form::Edit(form) => self.edit_dialog(form, cx),
            Form::Pass(form) => self.pass_dialog(form, cx),
        })
    }

    fn use_dialog(&self, form: &Use, cx: &mut Context<Self>) -> AnyElement {
        let (recipe, values, view) = (&form.recipe, form.values(cx), cx.entity());
        let swarm = recipe.kind == What::Swarm;
        let one = |(i, (b, f)): (usize, (&Blank, &Field))| {
            let label = if b.must { b.label.clone() } else { format!("{} (may stay empty)", b.label) };
            let dir = b.kind == Kind::Folder;
            field(label.clone(), match f {
                Field::Page(state) => Textarea::new(state).aria_label(label).bg(rgb(INSET)).into_any_element(),
                Field::Pick(now) => {
                    let options = b.options.clone();
                    let set = move |this: &mut Self, at: usize, _: &mut Window, cx: &mut Context<Self>| {
                        if let Some(Field::Pick(now)) = this.recipes_using().and_then(|form| form.fields.get_mut(i)) {
                            *now = options[at].clone();
                        }
                        this.recipes_filled(cx);
                    };
                    row().child(choice(("recipe-choice", i), now.clone(), b.options.clone(), b.options.iter().position(|o| o == now).unwrap_or(0), view.clone(), set)).into_any_element()
                }
                Field::Line(state) if matches!(b.kind, Kind::File | Kind::Folder) => {
                    let browse = button(("recipe-browse", i), "Choose…").outline().accessibility_label(format!("Choose for {}", b.label)).on_click(cx.listener(move |this, _, window, cx| this.recipes_browse(i, dir, window, cx)));
                    row().gap_2().child(div().flex_1().min_w_0().child(Input::new(state).aria_label(label).bg(rgb(INSET)))).child(browse).into_any_element()
                }
                Field::Line(state) => Input::new(state).aria_label(label).bg(rgb(INSET)).into_any_element(),
            })
        };
        let fields = col().gap_3().children(recipe.blanks.iter().zip(&form.fields).enumerate().map(one));
        let wide = Room::now().window > 820.;
        let shown = div().id("recipe-preview").overflow_y_scroll().rounded(px(8.)).bg(rgb(RAIL)).px_4().py_3().child(preview(recipe, &values));
        let shown = if wide { shown.max_h(px(Room::now().high * 0.55)) } else { shown };
        let body = crate::dialog::body("recipe-use-form").child(if wide && !recipe.blanks.is_empty() {
            div().flex().items_start().gap_5().child(fields.w(px(300.)).flex_none()).child(shown.flex_1().min_w_0())
        } else {
            col().gap_4().child(fields).child(shown)
        });
        let sign = match &form.wrong {
            Some(why) => Some(small().text_color(rgb(BAD)).line_clamp(3).child(why.clone())),
            None if swarm => Some(small().text_color(rgb(if recipe.access == Some(Mode::Full) { WAIT } else { DIM })).child(super::view::kind_line(recipe).replacen("A swarm with up", "Up", 1))),
            None => None,
        };
        let ready = recipe.misses(&values).is_none();
        let go = button("recipe-go", if swarm { "Start the swarm" } else { "Send" }).primary().disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.recipes_go(true, window, cx)));
        let put = (!swarm).then(|| button("recipe-put", "Put into the box").outline().disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.recipes_go(false, window, cx))));
        let job = button("recipe-job", "As a job…").ghost().tooltip("It runs at a set time, at night or on a change").disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.recipes_job(window, cx)));
        let foot = crate::dialog::foot().child(div().flex_1().min_w_0().children(sign)).child(self.recipes_cancel(cx)).child(job).children(put).child(go);
        self.modal(if wide && !recipe.blanks.is_empty() { 860. } else { 560. }, recipe.name.clone(), recipe.about.clone(), body, foot, cx)
    }

    /// Opens the dialog in which a recipe is written. `old` is the name of the one that is changed.
    pub fn recipes_edit(&mut self, old: Option<String>, given: Recipe, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.recipes.reopen(|form| matches!(form, Form::Edit(form) if form.old == old && form.given == given), cx) {
            if let Some(edit) = self.recipes_editing() {
                at_end(&edit.name.clone(), window, cx);
            }
            return cx.notify();
        }
        let was = given.clone();
        let mut line = |hint: &'static str, value: &str| cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value.to_string()));
        let (name, about) = (line("Explain this function", &was.name), line("What it does, step by step", &was.about));
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("Explain the function {{function}} in {{file}}.").auto_grow(5, 14).default_value(was.text.clone()));
        let _typing = cx.subscribe_in(&text, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Change) { this.recipes_sort_rows(window, cx) });
        at_end(&name, window, cx);
        let rows = was.blanks.iter().map(|b| Self::recipes_row(b, window, cx)).collect();
        let (kind, size, access, skills) = (was.kind, was.size(), was.access.unwrap_or_default(), was.skills.clone());
        let mut edit = Edit { old, given, was, name, about, text, kind, size, access, skills, rows, wrong: None, _typing };
        // A text that comes from elsewhere has no blanks of its own yet, and what the fields make of it is no change.
        let text = edit.text.read(cx).value().to_string();
        for key in keys(&text).into_iter().filter(|key| edit.rows.iter().all(|r| r.key != *key)).collect::<Vec<_>>() {
            edit.rows.push(Self::recipes_row(&Blank::new(key), window, cx));
        }
        edit.was = Recipe { name: edit.was.name.clone(), ..edit.recipe(cx) };
        self.parts.recipes.form = Some(Form::Edit(edit));
        cx.notify();
    }

    fn recipes_row(b: &Blank, window: &mut Window, cx: &mut Context<Self>) -> Row {
        let label = cx.new(|cx| InputState::new(window, cx).placeholder("What to ask for").default_value(b.label.clone()));
        let line = cx.new(|cx| InputState::new(window, cx).placeholder("Filled in at first"));
        let page = cx.new(|cx| TextareaState::new(window, cx).placeholder("Filled in at first").auto_grow(2, 6));
        let options = cx.new(|cx| TextareaState::new(window, cx).placeholder("One choice a line").auto_grow(2, 6).default_value(b.options.join("\n")));
        let row = Row { key: b.key.clone(), kind: b.kind, must: b.must, label, line, page, options };
        row.start(b.default.clone(), window, cx);
        row
    }

    /// The text was changed, so there may be another blank, or one less.
    fn recipes_sort_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.recipes_editing() else { return };
        edit.wrong = None;
        let text = edit.text.read(cx).value().to_string();
        let new = keys(&text);
        if edit.rows.iter().map(|r| &*r.key).eq(new.iter().copied()) {
            return cx.notify();
        }
        let old: Vec<_> = edit.rows.iter().map(|r| r.key.clone()).collect();
        let from = follow(&old.iter().map(String::as_str).collect::<Vec<_>>(), &new);
        let mut rows: Vec<_> = std::mem::take(&mut edit.rows).into_iter().map(Some).collect();
        let mut sorted = vec![];
        for (key, from) in new.iter().zip(from) {
            sorted.push(match from.and_then(|i| rows[i].take()) {
                Some(mut row) => {
                    // The label goes with the name, until the person gives it one of its own.
                    if row.key != *key && row.label.read(cx).value() == Blank::new(&row.key).label {
                        row.label.update(cx, |input, cx| input.set_value(Blank::new(key).label, window, cx));
                    }
                    row.key = key.to_string();
                    row
                }
                None => Self::recipes_row(&Blank::new(key), window, cx),
            });
        }
        if let Some(edit) = self.recipes_editing() {
            edit.rows = sorted;
        }
        cx.notify();
    }

    /// Makes a blank of the words that are marked, or puts one where the cursor is.
    fn recipes_blank(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.recipes_editing() else { return };
        let text = edit.text.clone();
        let key = unused(&text.read(cx).value());
        let all = text.read(cx).selected_value().to_string();
        let marked = all.trim().to_string();
        // The spaces around the words stay where they are.
        let (before, after) = all.split_once(&marked).filter(|_| !marked.is_empty()).unwrap_or((&all, ""));
        text.update(cx, |state, cx| {
            state.replace(format!("{before}{{{{{key}}}}}{after}"), window, cx);
            // Its name is what one writes next.
            let end = state.cursor() - after.len() - 2;
            state.set_selected_range(end - key.len()..end, cx);
            state.focus(window, cx);
        });
        self.recipes_sort_rows(window, cx);
        if let Some(row) = self.recipes_editing().and_then(|edit| edit.rows.iter_mut().find(|r| r.key == key)) {
            if marked.contains('\n') {
                row.kind = Kind::Long;
            }
            row.start(marked, window, cx);
        }
    }

    fn recipes_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.recipes_editing() else { return };
        let (recipe, old) = (edit.recipe(cx), edit.old.clone());
        let others = self.parts.recipes.all().iter().filter(|r| Some(&r.name) != old.as_ref());
        let key = || crate::quick::secret(&recipe.text) || recipe.blanks.iter().any(|b| crate::quick::secret(&b.default));
        let wrong = recipe.wrong(others).or_else(|| key().then(|| "The text looks like it has a key in it. Take it out, or make it a blank.".into()));
        match wrong.map_or(Ok(()), Err).and_then(|()| self.recipes_keep(old.as_deref(), recipe)) {
            Ok(()) => {
                self.parts.recipes.form = None;
                self.show_recipes(window, cx);
            }
            Err(why) => {
                if let Some(edit) = self.recipes_editing() {
                    edit.wrong = Some(why);
                }
                cx.notify();
            }
        }
    }

    fn edit_dialog(&self, edit: &Edit, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.entity();
        let swarm = edit.kind == What::Swarm;
        let turn = |kind: What| cx.listener(move |this, _: &ClickEvent, _, cx| {
            if let Some(edit) = this.recipes_editing() {
                edit.kind = kind;
            }
            cx.notify();
        });
        let kinds = segment().child(keyed(part("recipe-message", "Message", !swarm)).on_click(turn(What::Message))).child(keyed(part("recipe-swarm", "Swarm", swarm)).on_click(turn(What::Swarm)));
        let sizes = swarm.then(|| {
            choice("recipe-size", format!("Up to {} agents", edit.size), SIZES.iter().map(|n| format!("Up to {n} agents")).collect(), SIZES.iter().position(|n| *n == edit.size).unwrap_or(0), view.clone(), |this, at, _, _| {
                if let Some(edit) = this.recipes_editing() {
                    edit.size = SIZES[at];
                }
            })
        });
        let access = swarm.then(|| {
            let pick = choice("recipe-access", edit.access.name().into(), Mode::ALL.iter().map(|m| m.name().to_string()).collect(), edit.access as usize, view.clone(), |this, at, _, _| {
                if let Some(edit) = this.recipes_editing() {
                    edit.access = Mode::ALL[at];
                }
            });
            div().text_color(rgb(access_color(edit.access))).child(pick)
        });
        let skills = (swarm && !edit.skills.is_empty()).then(|| {
            let out = Button::new("recipe-no-skills").ghost().small().label("Leave them out").on_click(cx.listener(|this, _, _, cx| {
                if let Some(edit) = this.recipes_editing() {
                    edit.skills.clear();
                }
                cx.notify();
            }));
            row().flex_none().flex_wrap().gap_2().child(small().child(with_skills(&edit.skills))).child(out)
        });
        let blank = Button::new("recipe-blank").ghost().small().label("Make a blank").tooltip("Mark the words that differ each time, then press this").on_click(cx.listener(|this, _, window, cx| this.recipes_blank(window, cx)));
        let about_text = row().gap_2().child(small().flex_1().min_w_0().child("Write {{name}} where something is to be filled in.")).child(blank);
        let lines = edit.rows.iter().enumerate().map(|(i, row)| self.recipes_blank_row(i, row, view.clone(), cx));
        let body = crate::dialog::body("recipe-edit-form")
            .child(row().flex_none().flex_wrap().gap_2().child(kinds).children(sizes).children(access))
            .children(skills)
            .child(field("Name", Input::new(&edit.name).aria_label("Name").bg(rgb(INSET))))
            .child(field("What it is good for", Input::new(&edit.about).aria_label("What it is good for").bg(rgb(INSET))))
            .child(field(if swarm { "What the swarm is to do" } else { "The message" }, col().gap(px(4.)).child(Textarea::new(&edit.text).aria_label("The text").bg(rgb(INSET))).child(about_text)))
            .when(!edit.rows.is_empty(), |d| d.child(field("Blanks", col().children(lines))));
        let sign = edit.wrong.clone().map(|why| small().text_color(rgb(BAD)).line_clamp(3).child(why));
        let save = button("recipe-save", "Save").primary().on_click(cx.listener(|this, _, window, cx| this.recipes_save(window, cx)));
        let foot = crate::dialog::foot().child(div().flex_1().min_w_0().children(sign)).child(self.recipes_cancel(cx)).child(save);
        self.modal(620., if edit.old.is_some() { "Edit the recipe" } else { "New recipe" }, "", body, foot, cx)
    }

    /// Closes the dialog and keeps nothing of what was written there.
    fn recipes_cancel(&self, cx: &mut Context<Self>) -> Button {
        button("recipe-cancel", "Cancel").outline().on_click(cx.listener(|this, _, _, cx| {
            this.parts.recipes.form = None;
            cx.notify();
        }))
    }

    /// What is asked for a blank, and how.
    fn recipes_blank_row(&self, i: usize, row_: &Row, view: Entity<Self>, cx: &mut Context<Self>) -> Div {
        let kinds = choice(("blank-kind", i), row_.kind.name().into(), Kind::ALL.iter().map(|k| k.name().to_string()).collect(), row_.kind as usize, view, move |this, at, window, cx| {
            if let Some(row) = this.recipes_editing().and_then(|edit| edit.rows.get_mut(i)) {
                let first = row.first(cx);
                row.kind = Kind::ALL[at];
                row.start(first, window, cx);
            }
        });
        let must = |label: &'static str, must: bool| {
            keyed(part((label, i), label, row_.must == must)).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(row) = this.recipes_editing().and_then(|edit| edit.rows.get_mut(i)) {
                    row.must = must;
                }
                cx.notify();
            }))
        };
        let needed = segment().child(must("Needed", true)).child(must("May stay empty", false));
        let choices = row_.kind == Kind::Choice;
        let below = match row_.kind {
            Kind::Choice => Some((&row_.options, format!("Choices of {}", row_.key))),
            Kind::Long => Some((&row_.page, format!("At first in {}", row_.key))),
            _ => None,
        };
        let half = |input: Input| div().flex_1().min_w(px(150.)).child(input.bg(rgb(INSET)));
        let words = row().flex_wrap().gap_2().child(half(Input::new(&row_.label).aria_label(format!("What to ask for {}", row_.key)))).when(below.is_none(), |d| d.child(half(Input::new(&row_.line).aria_label(format!("At first in {}", row_.key)))));
        col()
            .gap_2()
            .py(px(10.))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(row().flex_wrap().gap_2().child(tag(row_.key.clone())).child(kinds).child(div().flex_1()).children((!choices).then_some(needed)))
            .child(words)
            .children(below.map(|(state, label)| Textarea::new(state).aria_label(label).bg(rgb(INSET))))
    }

    /// The recipes that fit what stands after the / in the box, best first.
    pub fn recipes_fitting(&self, typed: &str) -> Vec<&Recipe> {
        let mut all: Vec<_> = self.parts.recipes.all().iter().filter_map(|r| Some((inside(&r.name, typed)?, r))).collect();
        all.sort_by_key(|(inside, _)| *inside);
        all.into_iter().map(|(_, r)| r).take(room()).collect()
    }

    /// The person chose one from that list.
    pub fn recipes_pick(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.write(String::new(), window, cx);
        self.recipes_use(name, Place::Here, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Recipe, barred, follow, inside, unused};

    #[test]
    fn a_renamed_blank_keeps_what_it_had() {
        assert_eq!(follow(&["a", "b"], &["b", "a"]), [Some(1), Some(0)]);
        assert_eq!(follow(&["a", "blan"], &["a", "blank"]), [Some(0), Some(1)]);
        assert_eq!(follow(&["a"], &["a", "b"]), [Some(0), None]);
        assert_eq!(follow(&["a", "b"], &["c", "d"]), [None, None]);
        assert_eq!((follow(&["a", "b"], &["a"]), follow(&[], &["x"])), (vec![Some(0)], vec![None]));
    }

    #[test]
    fn a_recipe_is_found_by_the_words_of_its_name() {
        let of = |typed| inside("Look for bugs", typed);
        assert_eq!([of(""), of("LOOK F"), of("bug"), of("ook"), of("for bugs"), of("look for bugs now")], [Some(false), Some(false), Some(true), None, None, None]);
    }

    #[test]
    fn a_new_blank_has_a_name_of_its_own() {
        assert_eq!([unused("a"), unused("{{blank}}"), unused("{{blank}} {{blank 2}}")], ["blank", "blank 2", "blank 3"]);
    }

    #[test]
    fn a_file_with_keys_fills_no_blank() {
        let mut r = Recipe { text: "{{file}} {{word}}".into(), ..Default::default() };
        r.sort_blanks();
        for kind in [Kind::File, Kind::Folder] {
            r.blanks[0].kind = kind;
            let of = |file: &str| barred(&r, &[("file".to_string(), file.to_string()), ("word".to_string(), ".env".to_string())].into());
            assert_eq!((of("src/main.rs"), of("a\\.env").is_some(), of(".ssh").is_some()), (None, true, true));
        }
    }
}
