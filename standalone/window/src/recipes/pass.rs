//! Recipes as a text for somebody else, and what somebody else's text brings: all of it is shown before it is added.

use super::recipe::{Brought, export, import};
use super::view::{blank_lines, kind_line, text};
use super::{Form, Recipe};
use crate::Luma;
use crate::look::*;
use crate::share::scrub;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::{Path, PathBuf};

pub const ABOUT: &str = "Paste or open what a friend sent you. You see all of it before it is added.";
/// A file that is longer has something else in it.
const LONGEST: u64 = 512 * 1024;

pub enum Pass {
    Out { text: Entity<TextareaState>, many: usize },
    In { text: Entity<TextareaState>, read: Option<Result<Vec<Brought>, String>>, _typing: Subscription },
}

/// The words of a file that the person picked.
fn words(file: &Path) -> Result<String, String> {
    let long = std::fs::metadata(file).map_err(|e| format!("The file cannot be read: {e}"))?.len();
    if long > LONGEST {
        return Err("The file is over 512 KB, so these are no recipes.".into());
    }
    std::fs::read_to_string(file).map_err(|_| "This is no text file.".into())
}

fn many(n: usize) -> String {
    if n == 1 { "1 recipe".into() } else { format!("{n} recipes") }
}

impl Luma {
    pub fn recipes_export(&mut self, all: &[Recipe], window: &mut Window, cx: &mut Context<Self>) {
        let mut file = export(all);
        scrub(&mut file["recipes"]);
        let Ok(words) = serde_json::to_string_pretty(&file) else { return };
        self.parts.recipes.put_aside();
        self.parts.recipes.form = Some(Form::Pass(Pass::Out { text: cx.new(|cx| TextareaState::new(window, cx).default_value(words)), many: all.len() }));
        cx.notify();
    }

    pub fn recipes_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.recipes.put_aside();
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("Paste the text here").auto_grow(3, 10));
        let _typing = cx.subscribe(&text, |this, text, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let words = text.read(cx).value();
                let found = (!words.trim().is_empty()).then(|| import(&words, this.parts.recipes.all()));
                if let Some(Form::Pass(Pass::In { read, .. })) = &mut this.parts.recipes.form {
                    *read = found;
                }
                cx.notify();
            }
        });
        text.update(cx, |state, cx| state.focus(window, cx));
        self.parts.recipes.form = Some(Form::Pass(Pass::In { text, read: None, _typing }));
        cx.notify();
    }

    /// Takes the text of a file into the dialog.
    fn recipes_open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Open".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let found = cx.background_spawn(async move { words(&path) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(Form::Pass(Pass::In { text, read, .. })) = &mut this.parts.recipes.form else { return };
                match found {
                    Ok(words) => text.clone().update(cx, |state, cx| state.set_value(words, window, cx)),
                    Err(why) => *read = Some(Err(why)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn recipes_save_file(&mut self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.saved.project.as_ref().map(PathBuf::from).unwrap_or_else(crate::hub::user);
        let picked = cx.prompt_for_new_path(&start, Some("luma-recipes.json"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let done = cx.background_spawn(async move { std::fs::write(&path, words).map_err(|e| format!("The file cannot be written: {e}")) }).await;
            let _ = this.update_in(cx, |this, window, cx| match done {
                Ok(()) => {
                    this.parts.recipes.form.take_if(|form| matches!(form, Form::Pass(_)));
                    this.say("Saved.", window, cx);
                }
                Err(why) => this.fail(why, window, cx),
            });
        })
        .detach();
    }

    fn recipes_take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Pass(Pass::In { read: Some(Ok(all)), .. })) = &self.parts.recipes.form else { return };
        let new: Vec<_> = all.iter().map(|b| b.recipe.clone()).collect();
        let (n, first) = (new.len(), new.first().map(|r| r.name.clone()));
        if let Err(why) = self.parts.recipes.change(|own| own.extend(new)) {
            return self.fail(why, window, cx);
        }
        (self.parts.recipes.form, self.parts.recipes.picked) = (None, first);
        self.show_recipes(window, cx);
        self.say(format!("{} added.", many(n)), window, cx);
    }

    pub(super) fn pass_dialog(&self, form: &Pass, cx: &mut Context<Self>) -> AnyElement {
        match form {
            Pass::Out { text, many: n } => {
                let body = crate::dialog::body("recipes-out").child(Textarea::new(text).readonly(true).aria_label("The recipes as text").h(px(320.)).font_family(MONO).text_size(px(11.5)).bg(rgb(INSET)));
                let words = |this: &Self, cx: &App| if let Some(Form::Pass(Pass::Out { text, .. })) = &this.parts.recipes.form { text.read(cx).value().to_string() } else { String::new() };
                let save = button("save-recipes", "Save as a file…").outline().on_click(cx.listener(move |this, _, window, cx| this.recipes_save_file(words(this, cx), window, cx)));
                let copy = button("copy-recipes", "Copy the text").primary().on_click(cx.listener(move |this, _, window, cx| this.copy(words(this, cx), window, cx)));
                let foot = crate::dialog::foot().child(div().flex_1()).child(self.cancel("Close", cx)).child(save).child(copy);
                self.modal(620., format!("Export {}", many(*n)), "Known forms of keys, emails and paths are blanked. Look it over before you send it.", body, foot, cx)
            }
            Pass::In { text, read, .. } => self.recipes_in(text, read.as_ref(), cx),
        }
    }

    fn recipes_in(&self, input: &Entity<TextareaState>, read: Option<&Result<Vec<Brought>, String>>, cx: &mut Context<Self>) -> AnyElement {
        let one = |b: &Brought| {
            let r = &b.recipe;
            col()
                .flex_none()
                .gap_2()
                .pt(px(12.))
                .border_t_1()
                .border_color(rgb(LINE))
                .child(row().gap_2().child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(r.name.clone())).child(small().flex_none().child(kind_line(r))))
                .children((!r.about.is_empty()).then(|| div().text_color(rgb(SOFT)).child(r.about.clone())))
                .children(b.beware.iter().map(|why| small().text_color(rgb(WAIT)).child(why.clone())))
                .children(b.news.iter().map(|why| small().text_color(rgb(SOFT)).child(why.clone())))
                .child(div().rounded(px(8.)).bg(rgb(RAIL)).px_3().py_2().child(text(r)))
                .when(!r.blanks.is_empty(), |d| d.child(blank_lines(r)))
        };
        let found = match read {
            Some(Ok(all)) => all.iter().map(one).collect(),
            Some(Err(why)) => vec![div().flex_none().text_color(rgb(BAD)).child(why.clone())],
            None => vec![],
        };
        let n = read.and_then(|r| r.as_ref().ok()).map_or(0, Vec::len);
        let open = button("open-recipes", "Open a file…").outline().on_click(cx.listener(|this, _, window, cx| this.recipes_open_file(window, cx)));
        let body = crate::dialog::body("recipes-in").child(Textarea::new(input).aria_label("The recipes as text").font_family(MONO).text_size(px(11.5)).bg(rgb(INSET))).children(found);
        let add = button("add-recipes", if n > 0 { format!("Add {}", many(n)) } else { "Add".into() }).primary().disabled(n == 0).on_click(cx.listener(|this, _, window, cx| this.recipes_take(window, cx)));
        let foot = crate::dialog::foot().child(open).child(div().flex_1()).child(self.cancel("Cancel", cx)).child(add);
        self.modal(620., "Import recipes", ABOUT, body, foot, cx)
    }
}
