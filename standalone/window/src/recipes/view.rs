//! The part of the page "Skills and plugins" that has the recipes, and how a text with blanks looks.

use super::recipe::{Bit, Blank, Kind, Recipe, Values, What, bits, fill, tidy};
use super::{form::Place, pass};
use crate::settings::{entry_line, entry_more};
use crate::Luma;
use crate::look::*;
use crate::omp::Mode;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::ops::Range;

/// Letters around what fills a blank while the text is made, by which its place is found again. Nobody types them.
const FULL: [char; 2] = ['\u{e000}', '\u{e001}'];
const OPEN: [char; 2] = ['\u{e002}', '\u{e003}'];

/// The text without those letters, and the places they stood around.
fn unmark(text: &str) -> (String, Vec<(Range<usize>, bool)>) {
    let (mut out, mut marks, mut from) = (String::with_capacity(text.len()), vec![], None);
    for c in text.chars() {
        match c {
            _ if c == FULL[0] || c == OPEN[0] => from = Some(out.len()),
            // A text can have these letters of its own, and then too places must not lie in each other.
            _ if c == FULL[1] || c == OPEN[1] => marks.extend(from.take().map(|from| (from..out.len(), c == FULL[1]))),
            _ => out.push(c),
        }
    }
    (out, marks)
}

/// The text with what is filled in so far. The names of what is missing stand in it.
fn so_far(recipe: &Recipe, values: &Values) -> (String, Vec<(Range<usize>, bool)>) {
    let shown = recipe.blanks.iter().filter_map(|b| {
        let value = values.get(&b.key).map_or("", |v| tidy(v));
        let around = |[a, z]: [char; 2], words: &str| Some((b.key.clone(), format!("{a}{words}{z}")));
        match () {
            _ if !value.is_empty() => around(FULL, value),
            _ if b.must => around(OPEN, &b.label),
            _ => None,
        }
    });
    unmark(&fill(&recipe.text, &shown.collect()))
}

/// The text of a recipe, with its blanks by their names.
fn template(recipe: &Recipe) -> (String, Vec<(Range<usize>, bool)>) {
    let label = |key: &str| recipe.blanks.iter().find(|b| b.key == key).map_or(key, |b| &b.label).to_string();
    unmark(&bits(&recipe.text).iter().fold(String::new(), |all, bit| match bit {
        Bit::Words(words) => all + words,
        Bit::Blank(key) => format!("{all}{}{}{}", OPEN[0], label(key), OPEN[1]),
    }))
}

/// A text in which one sees at once what is a blank, and what the person filled in.
fn drawn((text, marks): (String, Vec<(Range<usize>, bool)>)) -> Div {
    let full = HighlightStyle { color: Some(rgb(TEXT).into()), font_weight: Some(FontWeight::MEDIUM), ..Default::default() };
    let open = HighlightStyle { color: Some(rgb(TEXT).into()), background_color: Some(rgb(EDGE).into()), ..Default::default() };
    let marks = marks.into_iter().filter(|(at, _)| !at.is_empty()).map(|(at, is_full)| (at, if is_full { full } else { open }));
    div().text_color(rgb(SOFT)).line_height(relative(1.55)).child(StyledText::new(text).with_highlights(marks))
}

pub fn preview(recipe: &Recipe, values: &Values) -> Div {
    drawn(so_far(recipe, values))
}

pub fn text(recipe: &Recipe) -> Div {
    drawn(template(recipe))
}

/// "A swarm with up to 4 agents, Ask"
pub fn kind_line(recipe: &Recipe) -> String {
    match recipe.kind {
        What::Message => "A message".into(),
        What::Swarm => {
            let skills = if recipe.skills.is_empty() { String::new() } else { format!(" · {}", with_skills(&recipe.skills)) };
            format!("A swarm with up to {} agents · {}{skills}", recipe.size(), recipe.access.unwrap_or_default().name())
        }
    }
}

/// "With the skills minutes, letters"
pub fn with_skills(names: &[String]) -> String {
    format!("With the skill{} {}", if names.len() == 1 { "" } else { "s" }, names.join(", "))
}

/// What a blank wants, in a few words.
fn wants(b: &Blank) -> String {
    let what = if b.kind == Kind::Choice { b.options.join(" / ") } else { b.kind.name().into() };
    let first = if b.kind != Kind::Choice && !b.default.is_empty() { format!(", at first “{}”", b.default) } else { String::new() };
    format!("{what}{first}{}", if b.must { "" } else { ", may stay empty" })
}

/// All that there is to know of the blanks, a line for each.
pub fn blank_lines(recipe: &Recipe) -> Div {
    let line = |b: &Blank| div().flex().gap_3().child(div().flex_none().w(px(150.)).max_w(relative(0.4)).truncate().child(b.label.clone())).child(small().flex_1().min_w_0().pt(px(1.)).child(wants(b)));
    col().gap(px(5.)).children(recipe.blanks.iter().map(line))
}

impl Luma {
    pub fn recipes_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let tight = Room::now().tight();
        let import = button("import-recipes", "Import…").ghost().on_click(cx.listener(|this, _, window, cx| this.recipes_import(window, cx)));
        let new = button("new-recipe", if tight { "+ New" } else { "+ New recipe" }).on_click(cx.listener(|this, _, window, cx| this.recipes_edit(None, Recipe::default(), window, cx)));
        row().gap(px(6.)).child(import).child(new).into_any_element()
    }

    pub fn recipes_part(&self, cx: &mut Context<Self>) -> AnyElement {
        let r = &self.parts.recipes;
        if r.all().is_empty() {
            return empty("No recipes yet. A recipe is a message you send again and again, with blanks for what differs each time. Write one with New recipe, or right-click an answer and save your message as one.").into_any_element();
        }
        let words = r.find.read(cx).value().trim().to_lowercase();
        let found: Vec<_> = r.all().iter().filter(|one| words.split_whitespace().all(|w| [&one.name, &one.about, &one.text].iter().any(|t| t.to_lowercase().contains(w)))).collect();
        let lines: Vec<_> = found.iter().map(|one| self.recipe_line(one, cx).into_any_element()).collect();
        let none = found.is_empty().then(|| small().p_4().text_center().child("None match."));
        let list = aside(&r.find).child(col().id("recipe-list").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(lines).children(none));
        // A narrow page has room for one of them.
        let picked = r.picked.as_deref().and_then(|name| r.named(name));
        let narrow = Room::now().stacked();
        let list = list.when(narrow, |d| d.h_full().max_h_full().border_b_0());
        let lost = r.kept.aside.as_ref().map(|file| small().flex_none().pb_2().text_color(rgb(WAIT)).child(format!("Your own recipes could not be read when Luma started, so these are the ones it comes with. Yours are kept in {}.", file.display())));
        let page = split().children((!narrow || picked.is_none()).then_some(list)).children((!narrow || picked.is_some()).then(|| self.recipe_view(picked, cx)));
        // As high as the tabs above leave it, or a long recipe pushes its buttons out of the window.
        col().w_full().flex_1().min_h_0().children(lost).child(page).into_any_element()
    }

    fn recipe_line(&self, recipe: &Recipe, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = recipe.name.clone();
        let sign = (recipe.kind == What::Swarm).then(|| small().flex_none().child("Swarm"));
        keyed(entry(SharedString::from(format!("recipe-{name}")), self.parts.recipes.picked.as_ref() == Some(&name)))
            .aria_label(name.clone())
            .child(row().gap_2().child(div().flex_1().min_w_0().child(pair(name.clone(), recipe.gist()))).children(sign))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.parts.recipes.picked = Some(name.clone());
                cx.notify();
            }))
    }

    fn recipe_view(&self, recipe: Option<&Recipe>, cx: &mut Context<Self>) -> Div {
        let side = reader();
        let Some(recipe) = recipe else {
            return side.items_center().justify_center().p_6().child(small().text_center().max_w(px(420.)).child("Pick one to see its text. Type / in a message to use one there."));
        };
        let back = Room::now().stacked().then(|| Button::new("recipe-close").ghost().small().icon(IconName::ArrowLeft).tooltip("Back to the list").accessibility_label("Back to the list").on_click(cx.listener(|this, _, _, cx| {
            this.parts.recipes.picked = None;
            cx.notify();
        })));
        let head = row().flex_none().gap_2().px_4().py(px(10.)).border_b_1().border_color(rgb(LINE)).children(back).child(div().flex_1().min_w_0().child(pair(recipe.name.clone(), kind_line(recipe))));
        let part = |name: &str| small().flex_none().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(name.to_string());
        let body = col()
            .id(SharedString::from(format!("recipe-text-{}", recipe.name)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_2()
            .when(!recipe.about.is_empty(), |d| d.child(div().flex_none().text_color(rgb(SOFT)).child(recipe.about.clone())))
            .child(part("The text").pt_2())
            .child(text(recipe).flex_none())
            .when(!recipe.blanks.is_empty(), |d| d.child(part("The blanks").pt_3()).child(blank_lines(recipe).flex_none()));
        side.child(head).child(body).child(self.recipe_foot(recipe, cx))
    }

    fn recipe_foot(&self, recipe: &Recipe, cx: &mut Context<Self>) -> Div {
        let act = |id: &'static str, label: &'static str, recipe: &Recipe, act: fn(&mut Self, &Recipe, &mut Window, &mut Context<Self>)| {
            let recipe = recipe.clone();
            button(id, label).ghost().on_click(cx.listener(move |this, _, window, cx| act(this, &recipe, window, cx)))
        };
        row()
            .flex_none()
            .flex_wrap()
            .gap_1()
            .px_3()
            .py(px(8.))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(act("recipe-use", "Use", recipe, |this, r, window, cx| this.recipes_use(&r.name, Place::New, window, cx)).primary())
            .child(div().flex_1())
            .child(act("recipe-edit", "Edit", recipe, |this, r, window, cx| this.recipes_edit(Some(r.name.clone()), r.clone(), window, cx)))
            .child(act("recipe-copy", "Make a copy", recipe, |this, r, window, cx| this.recipes_copy(r, window, cx)))
            .child(act("recipe-export", "Export…", recipe, |this, r, window, cx| this.recipes_export(std::slice::from_ref(r), window, cx)))
            .child(act("recipe-drop", "Delete", recipe, |this, r, _, cx| this.recipes_drop(&r.name, cx)))
    }

    /// The part of "Import and share" that hands recipes on.
    pub fn recipes_shared(&self, cx: &mut Context<Self>) -> [Div; 2] {
        let export = button("share-recipes", "Export…").outline().on_click(cx.listener(|this, _, window, cx| {
            let all = this.parts.recipes.all().to_vec();
            this.recipes_export(&all, window, cx);
        }));
        let import = button("take-recipes", "Import…").outline().on_click(cx.listener(|this, _, window, cx| this.recipes_import(window, cx)));
        [
            entry_more("Share your recipes", "All of them, as one text or file.", "Known forms of keys, emails and paths are blanked. To share a single one, open it on its page.", export.disabled(self.parts.recipes.all().is_empty())),
            entry_line("Take in recipes", pass::ABOUT, import),
        ]
    }
}

/// What a swarm may do, in the color that says when it needs a thought.
pub fn access_color(mode: Mode) -> u32 {
    if mode == Mode::Full { WAIT } else { SOFT }
}

#[cfg(test)]
mod tests {
    use super::{Blank, Kind, Recipe, Values, What, fill, kind_line, so_far, template, wants};

    fn recipe() -> Recipe {
        let mut r = Recipe { text: "Explain {{what}} in {{where}}.\nLook at: {{focus}}".into(), ..Default::default() };
        r.sort_blanks();
        r.blanks[2].must = false;
        r
    }

    #[test]
    fn the_preview_is_the_text_that_goes_out() {
        let r = recipe();
        let values: Values = [("what", "it {{where}}"), ("where", "")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        let (text, marks) = so_far(&r, &values);
        assert_eq!(text, "Explain it {{where}} in Where.");
        assert_eq!(marks.iter().map(|(at, full)| (&text[at.clone()], *full)).collect::<Vec<_>>(), [("it {{where}}", true), ("Where", false)]);
        let whole: Values = ["what", "where", "focus"].map(|k| (k.to_string(), "é b".to_string())).into();
        assert_eq!(so_far(&r, &whole).0, fill(&r.text, &whole));
        assert_eq!(template(&r).0, "Explain What in Where.\nLook at: Focus");
    }

    #[test]
    fn letters_that_mark_places_do_no_harm_in_a_text() {
        let evil = "\u{e001}a\u{e000}b\u{e000}é\u{e003}\u{e001}c\u{e002}";
        let mut r = Recipe { text: format!("{evil} {{{{what}}}} {evil}"), ..Default::default() };
        r.sort_blanks();
        for (text, marks) in [template(&r), so_far(&r, &[("what".to_string(), evil.to_string())].into())] {
            assert!(marks.iter().all(|(at, _)| text.get(at.clone()).is_some()) && marks.windows(2).all(|m| m[0].0.end <= m[1].0.start), "{text} {marks:?}");
        }
    }

    #[test]
    fn a_blank_says_what_it_wants() {
        let r = recipe();
        assert_eq!([wants(&r.blanks[0]), wants(&r.blanks[2])], ["A few words", "A few words, may stay empty"]);
        assert_eq!(wants(&Blank { kind: Kind::Choice, options: vec!["a".into(), "b".into()], must: true, ..Default::default() }), "a / b");
        assert_eq!(kind_line(&Recipe { kind: What::Swarm, size: Some(4), ..Default::default() }), "A swarm with up to 4 agents · Ask");
        assert_eq!(kind_line(&Recipe { kind: What::Swarm, size: Some(4), skills: vec!["minutes".into(), "kit:draft".into()], ..Default::default() }), "A swarm with up to 4 agents · Ask · With the skills minutes, kit:draft");
    }
}
