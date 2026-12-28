//! Recipes: good prompts and swarms, kept as texts with blanks that are filled in anew each time. And what a message
//! names with `@` while it is typed. The rules for both are in `recipe` and `named`, the dialogs in `form` and `pass`.
//!
//! Recipes have no page of their own: they are the last part of the one that has the skills and plugins.

mod form;
mod list;
mod named;
mod pass;
mod recipe;
mod told;
mod view;

pub use list::{line, room as list_room, share_out};
pub use named::{holds_keys, hushed, records, safe, shown};
pub use recipe::Recipe;

use crate::features::{BARE, Bring, Feature, Phone, losses};
use crate::keep::Kept;
use crate::market::Tab;
use crate::menu::Rows;
use crate::saved::Known;
use crate::{Page, Luma};
use form::{Edit, Use};
use futures::FutureExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use list::Near;
use pass::Pass;
use recipe::What;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const FEATURE: Feature = Feature {
    id: "recipes",
    start: Some(Luma::recipes_start),
    deeds: &[
        ("recipes", "Recipes", "", Luma::show_recipes),
        ("new-recipe", "Write a recipe", "", |this, window, cx| this.recipes_edit(None, Recipe::default(), window, cx)),
    ],
    answer_menu: Some(|this, at, rows| match this.chat().and_then(|c| c.messages.get(at)).map(|m| crate::chat::quote::own(&m.prompt)).filter(|text| !text.is_empty()) {
        Some(text) => rows.add("Save your message as a recipe…", move |this, window, cx| this.recipes_edit(None, Recipe { text: text.clone(), ..Default::default() }, window, cx)),
        None => rows,
    }),
    over_box: Some(Luma::recipes_named),
    dialog: Some((Luma::recipes_dialog, |this| this.parts.recipes.put_aside())),
    on_swarm: Some(|_, squad, cx| {
        if squad.alone.is_some() {
            return None;
        }
        let (text, size, access, skills) = (squad.goal.clone(), squad.size, squad.mode, squad.with.clone());
        let keep = crate::look::button("recipe-of-swarm", "Save as a recipe…").ghost().on_click(cx.listener(move |this, _, window, cx| {
            this.recipes_edit(None, Recipe { kind: What::Swarm, text: text.clone(), size: Some(size), access: Some(access), skills: skills.clone(), ..Default::default() }, window, cx);
        }));
        Some(div().flex().ml(px(-10.)).child(keep).into_any_element())
    }),
    loses: Some(|this, cx| this.parts.recipes.loses(cx)),
    phone: Some(Phone { told: Luma::recipes_told, act: Luma::recipes_act }),
    brings: Some(Luma::recipes_bring),
    ..BARE
};

/// What is kept in `recipes.json`.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Shelf {
    recipes: Vec<Recipe>,
}

impl Default for Shelf {
    fn default() -> Self {
        let mut recipes = recipe::starters();
        recipes.sort_by_key(|r| r.name.to_lowercase());
        Self { recipes }
    }
}

enum Form {
    Use(Use),
    Edit(Edit),
    Pass(Pass),
}

pub struct Recipes {
    kept: Kept<Shelf>,
    find: Entity<InputState>,
    picked: Option<String>,
    form: Option<Form>,
    /// What was being written or filled in when its dialog was closed.
    left: Vec<Form>,
    near: Near,
    _heard: Vec<Subscription>,
}

impl Recipes {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search recipes…"));
        let _heard = vec![cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() })];
        Self { kept: Kept::load("recipes"), find, picked: None, form: None, left: vec![], near: Near::default(), _heard }
    }

    pub fn all(&self) -> &[Recipe] {
        &self.kept.now.recipes
    }

    fn named(&self, name: &str) -> Option<&Recipe> {
        self.all().iter().find(|r| r.name == name)
    }

    fn edits(&self) -> impl Iterator<Item = &Edit> {
        self.form.iter().chain(&self.left).filter_map(|form| if let Form::Edit(edit) = form { Some(edit) } else { None })
    }

    /// What is lost if Luma ends now.
    fn loses(&self, cx: &App) -> Option<String> {
        let writes = self.edits().any(|edit| edit.typed(cx)).then(|| "The recipe you are writing is not saved. Closing throws it away.".into());
        let filled = self.form.iter().chain(&self.left).any(|form| matches!(form, Form::Use(form) if form.typed(cx)));
        losses([writes, filled.then(|| "What you filled in to a recipe is not saved. Closing throws it away.".into())])
    }

    /// A click beside the dialog closes it, and must not cost what was written there.
    fn put_aside(&mut self) {
        self.left.extend(self.form.take().filter(|form| !matches!(form, Form::Pass(_))));
    }

    /// Opens again what was put aside, if there is one like it with something written in it.
    fn reopen(&mut self, same: impl Fn(&Form) -> bool, cx: &App) -> bool {
        self.put_aside();
        self.left.retain(|form| match form {
            Form::Use(form) => form.typed(cx),
            Form::Edit(form) => form.typed(cx),
            Form::Pass(_) => false,
        });
        self.form = self.left.iter().position(same).map(|i| self.left.remove(i));
        self.form.is_some()
    }

    /// The recipe of this name is another one now, or gone, and so is what was put aside of it.
    fn forget(&mut self, name: &str) {
        self.left.retain(|form| match form {
            Form::Use(form) => form.recipe.name != name,
            Form::Edit(form) => form.old.as_deref() != Some(name),
            Form::Pass(_) => false,
        });
    }

    /// Changes what is kept, or leaves it as it was if it cannot be saved.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Recipe>)) -> Result<(), String> {
        let before = self.kept.now.recipes.clone();
        change(&mut self.kept.now.recipes);
        self.kept.now.recipes.sort_by_key(|r| r.name.to_lowercase());
        self.kept.save().inspect_err(|_| self.kept.now.recipes = before)
    }
}

impl Luma {
    fn recipes_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_placeholder("Message the model, / for recipes and skills, @ for files", window, cx));
        let (view, own) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == own && view.update(cx, |this, cx| this.recipes_key(&event.keystroke, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let typing = cx.subscribe_in(&self.input.clone(), window, |this, _, event: &InputEvent, _, cx| if matches!(event, InputEvent::Change) { this.recipes_typed(cx) });
        self.parts.recipes._heard.extend([keys, typing]);
    }

    pub fn show_recipes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.market.tab = Tab::Recipes;
        self.go(Page::More("skills"), window, cx);
    }

    /// Keeps a recipe in the place of the one with the name `old`, or as a new one.
    fn recipes_keep(&mut self, old: Option<&str>, recipe: Recipe) -> Result<(), String> {
        let (r, name) = (&mut self.parts.recipes, recipe.name.clone());
        r.change(|all| {
            all.retain(|r| Some(&*r.name) != old);
            all.push(recipe);
        })?;
        old.into_iter().for_each(|old| r.forget(old));
        r.picked = Some(name);
        Ok(())
    }

    fn recipes_drop(&mut self, name: &str, cx: &mut Context<Self>) {
        let own = name.to_string();
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            match this.parts.recipes.change(|all| all.retain(|r| r.name != own)) {
                Ok(()) => this.parts.recipes.forget(&own),
                Err(why) => this.fail(why, window, cx),
            }
        };
        self.confirm("Delete this recipe?", format!("“{name}” is gone for good. Messages that were sent with it stay."), "Delete", act, cx);
    }

    /// A second one like it, to change.
    fn recipes_copy(&mut self, recipe: &Recipe, window: &mut Window, cx: &mut Context<Self>) {
        let name = recipe::free(self.parts.recipes.all(), &recipe.name);
        if let Err(why) = self.recipes_keep(None, Recipe { name, ..recipe.clone() }) {
            self.fail(why, window, cx);
        }
        cx.notify();
    }

    pub fn recipes_menu(&self, rows: Rows) -> Rows {
        rows.add("New recipe", |this, window, cx| this.recipes_edit(None, Recipe::default(), window, cx)).add("Import recipes…", |this, window, cx| this.recipes_import(window, cx)).add("Export all recipes…", |this, window, cx| {
            let all = this.parts.recipes.all().to_vec();
            this.recipes_export(&all, window, cx);
        })
    }

    /// Makes a recipe of a message in the history.
    pub fn recipe_of_turn(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(answer) = self.history.ask(json!({ "op": "turn", "ref": id, "cwd": self.saved.project })) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            let text = crate::chat::quote::own(answer["data"]["prompt"].as_str().unwrap_or_default());
            let _ = this.update_in(cx, |this, window, cx| this.recipes_edit(None, Recipe { text, ..Default::default() }, window, cx));
        })
        .detach();
    }

    /// The notes, findings and answers that a message names, as they go along under it.
    fn recipes_bring(&self, chat: &Known, text: &str) -> Option<Bring> {
        let names = records(text);
        if names.is_empty() {
            return None;
        }
        let folder = &chat.project;
        let open = self.saved.project.as_ref() == Some(folder);
        let notes = self.vault_here().filter(|_| open).map(|v| &v.path);
        let few = names.len() <= named::NAMED;
        let away = names.iter().find(|name| notes.is_none() && name.starts_with("note:")).cloned();
        let asked: Vec<_> = names.into_iter().filter(|_| few).map(|name| (if crate::goto::word(&name) { self.goto_record(&chat.id) } else { self.history.ask(json!({ "op": "named", "cwd": folder, "ref": name, "notes": notes })) }, name)).collect();
        let all = async move {
            if !few {
                return Err(format!("A message can name {} notes, findings and answers. Take some out of the message.", named::NAMED));
            }
            if let Some(name) = away.as_ref().filter(|_| open) {
                return Err(format!("Luma is still reading this folder, so {name} cannot go along yet. Send it again in a moment."));
            }
            if let Some(name) = away {
                return Err(format!("{name} is a note of a folder that is not open now. Open the folder, or take the note out of the message."));
            }
            let mut all = vec![];
            for (answer, name) in asked {
                let Some(Ok(answer)) = futures::future::OptionFuture::from(answer).await else { return Err(format!("{name} could not be read, because the history does not run now. Take it out of the message.")) };
                let text = answer["data"].as_str().ok_or_else(|| answer["why"].as_str().map_or_else(|| format!("There is nothing here called {name}. Take it out of the message, or name another one."), String::from))?;
                all.push((name, text.to_string()));
            }
            Ok(named::block(&all))
        };
        Some(all.boxed_local())
    }
}
