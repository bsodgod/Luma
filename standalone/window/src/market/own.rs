//! Making a plugin of one's own: a folder with skills and recipes of the person's, in the form that Luma, Claude Code and
//! others read. Luma writes it where the person says, and sends it nowhere.

mod folder;

use super::Ask;
use crate::Luma;
use crate::dialog::{body, foot, once};
use crate::look::*;
use crate::skills::{From, added::one_line, slug};
use folder::{Made, Part, Wish};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;

struct Form {
    name: Entity<InputState>,
    line: Entity<InputState>,
    by: Entity<InputState>,
    /// What can go in, as it was when the dialog was opened.
    parts: Vec<Part>,
    picked: BTreeSet<usize>,
    /// Others may use and change it.
    free: bool,
    trouble: String,
}

#[derive(Default)]
pub struct Own {
    /// It stays when the dialog is closed, so nothing that was typed is lost.
    form: Option<Form>,
    open: bool,
    /// The files are read or written.
    busy: bool,
}

impl Own {
    /// Closes the dialog, and says whether it was open.
    pub fn close(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }
}

impl Luma {
    /// Opens the dialog, with what stood in it before.
    pub fn plugin_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let skills = self.skills_to_give().into_iter().map(|s| Part::Skill { name: s.name.clone(), line: one_line(&s.line), file: s.file.clone(), shared: s.from != From::Own });
        let recipes = self.parts.recipes.all().iter().filter_map(|r| Some(Part::Command { name: r.name.clone(), line: one_line(&r.about), text: r.command()? }));
        let parts: Vec<_> = skills.chain(recipes).collect();
        let own = &mut self.parts.market.own;
        match &mut own.form {
            // Something can have come or gone since.
            Some(form) if form.parts != parts => {
                form.picked = parts.iter().enumerate().filter(|(_, part)| form.picked.iter().any(|at| form.parts[*at].same(part))).map(|(at, _)| at).collect();
                form.parts = parts;
            }
            Some(_) => {}
            None => {
                let mut input = |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
                own.form = Some(Form { name: input("my-plugin"), line: input("What it helps with, in one line"), by: input("Anyone who gets it can read this. It can stay empty"), parts, picked: BTreeSet::new(), free: false, trouble: String::new() });
            }
        }
        own.open = true;
        if let Some(form) = &own.form {
            form.name.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn plugin_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let own = &self.parts.market.own;
        let form = own.form.as_ref().filter(|_| own.open)?;
        let tick = |at: usize, part: &Part, cx: &mut Context<Self>| {
            let on = form.picked.contains(&at);
            let (name, about) = part.shown();
            Checkbox::new(SharedString::from(format!("plugin-part-{at}"))).w_full().py(px(4.)).checked(on).accessibility_label(name.clone()).child(div().flex_1().min_w_0().child(pair(name, about))).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = &mut this.parts.market.own.form
                    && !form.picked.remove(&at)
                {
                    form.picked.insert(at);
                }
                cx.notify();
            }))
        };
        let ticks: Vec<_> = form.parts.iter().enumerate().map(|(at, part)| tick(at, part, cx).into_any_element()).collect();
        let none = ticks.is_empty().then(|| small().child("You have no skills or recipes of your own yet. Write one with New skill, or under Recipes."));
        let free = Checkbox::new("plugin-free").checked(form.free).accessibility_label("Others may use and change it").child("Others may use and change it (MIT license)").on_click(cx.listener(|this, _, _, cx| {
            if let Some(form) = &mut this.parts.market.own.form {
                form.free = !form.free;
            }
            cx.notify();
        }));
        let page = body("plugin-form")
            .child(field("Name", Input::new(&form.name).bg(rgb(INSET))))
            .child(field("What it is for", Input::new(&form.line).bg(rgb(INSET))))
            .child(field("Your name", Input::new(&form.by).bg(rgb(INSET))))
            .child(field("What goes in", col().children(ticks).children(none)))
            .child(free);
        let sum = small().flex_1().min_w_0().when(!form.trouble.is_empty(), |d| d.text_color(rgb(WAIT))).child(match form.picked.len() {
            _ if !form.trouble.is_empty() => form.trouble.clone(),
            0 => String::new(),
            1 => "1 part".into(),
            n => format!("{n} parts"),
        });
        let make = button("plugin-make", if own.busy { "Making it…" } else { "Make it…" }).primary().disabled(own.busy || form.picked.is_empty()).on_click(once(cx, |this, window, cx| this.plugin_make(window, cx)));
        Some(self.modal(560., "Make a plugin", "A folder with skills and recipes of yours, to give to others or to put on GitHub. Luma sends it nowhere.", page, foot().child(sum).child(self.cancel("Cancel", cx)).child(make), cx))
    }

    fn plugin_wrong(&mut self, why: String, cx: &mut Context<Self>) {
        let own = &mut self.parts.market.own;
        own.busy = false;
        if let Some(form) = &mut own.form {
            form.trouble = why;
        }
        cx.notify();
    }

    /// Reads all of it, and asks if something in it should not be given away.
    fn plugin_make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = &mut self.parts.market.own;
        let Some(form) = own.form.as_mut().filter(|_| !own.busy) else { return };
        let said = |input: &Entity<InputState>| one_line(input.read(cx).value().trim());
        let wish = Wish { name: said(&form.name), line: said(&form.line), by: said(&form.by), free: form.free, parts: form.picked.iter().filter_map(|at| form.parts.get(*at).cloned()).collect() };
        if let Err(why) = wish.fits() {
            return self.plugin_wrong(why, cx);
        }
        form.trouble.clear();
        own.busy = true;
        let year = crate::refusals::date(super::now() * 1000).get(..4).unwrap_or_default().to_string();
        let work = cx.background_spawn(async move { folder::make(&wish, &year, std::env::var("USERPROFILE").ok().as_deref()) });
        cx.spawn_in(window, async move |this, cx| {
            let made = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.market.own.busy = false;
                match made {
                    Err(why) => this.plugin_wrong(why, cx),
                    Ok(made) if made.doubts.is_empty() => this.plugin_where(Rc::new(made), window, cx),
                    Ok(made) => {
                        let made = Rc::new(made);
                        let ask = Ask { title: "Look at this first".into(), text: "Whoever gets the plugin can read all of it.".into(), amber: made.doubts.clone(), said: None, after: String::new(), yes: "Make it anyway", act: Rc::new(move |this, window, cx| this.plugin_where(made.clone(), window, cx)) };
                        this.market_ask(ask, cx);
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn plugin_where(&mut self, made: Rc<Made>, window: &mut Window, cx: &mut Context<Self>) {
        // A test of the window cannot use the dialog of Windows.
        #[cfg(feature = "driver")]
        if let Some(place) = std::env::var_os("LUMA_TEST_PLACE") {
            return self.plugin_write(&made, Path::new(&place), window, cx);
        }
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Put it here".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(place) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.plugin_write(&made, &place, window, cx));
        })
        .detach();
    }

    fn plugin_write(&mut self, made: &Made, place: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.market.own.busy = true;
        let (made, place) = (made.clone(), place.to_path_buf());
        let work = cx.background_spawn(async move { folder::write(&made, &place).map(|to| (to, made.left)) });
        cx.spawn_in(window, async move |this, cx| {
            let done = work.await;
            let _ = this.update_in(cx, |this, _, cx| match done {
                Err(why) => this.plugin_wrong(why, cx),
                Ok((to, left)) => {
                    this.parts.market.own = Own::default();
                    let ask = Ask {
                        title: "Your plugin is ready".into(),
                        text: format!("It lies in {}.", to.display()),
                        amber: left,
                        said: None,
                        after: "Give the folder to somebody, who adds it with \"Add from this PC…\". Or put what is in it on GitHub. Then others paste its address, such as owner/name, under Find.".into(),
                        yes: "Open the folder",
                        act: Rc::new(move |_, _, cx| crate::shelf::outside(&to, false, cx)),
                    };
                    this.market_ask(ask, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }
}

/// The name of a folder in it: free, and one that Windows and others can have.
fn free_name(name: &str, taken: &BTreeSet<String>) -> String {
    let base = Some(slug(name)).filter(|s| !s.is_empty()).unwrap_or_else(|| "part".into());
    std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(|name| !taken.contains(name)).unwrap_or_default()
}
