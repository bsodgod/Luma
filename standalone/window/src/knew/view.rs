//! The line under an answer about what it knew from before, the dialog of that, and the same for a phone.

use super::told::{self, Record};
use super::{LONGEST, Sheet, Thing};
use crate::check::{keyed_link, name};
use crate::chat::{End, mild};
use crate::dialog::{body, foot, once, wrong};
use crate::look::*;
use crate::menu::Rows;
use crate::board::now;
use crate::{Page, Luma};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::Icon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};

const TITLE: &str = "What it knew from before";
/// So much of a text shows at first.
const LINES: usize = 6;
const LETTERS: usize = 420;

/// The beginning of a text, if there is more of it.
fn start(text: &str) -> Option<String> {
    let few: String = text.lines().take(LINES).collect::<Vec<_>>().join("\n").chars().take(LETTERS).collect();
    (few.len() < text.trim_end().len()).then(|| format!("{} …", few.trim_end()))
}

/// Its name: as the history has it, or as the model got it.
fn title(r: &Record, t: Option<&Thing>) -> String {
    let had = t.map(|t| t.title.as_str()).filter(|t| !t.is_empty()).unwrap_or(&r.head);
    if had.is_empty() { r.id.clone() } else { had.lines().next().unwrap_or_default().to_string() }
}

/// What the person should know about one, under it.
fn aside(t: &Thing, chat: bool, agent: bool) -> Option<&'static str> {
    match &t.struck {
        _ if t.gone && t.kind == "note" => Some("This note is not in the Vault any more."),
        _ if t.gone => Some("It is not in the history any more."),
        Some(s) if chat && !agent && !s.heard => Some("This chat hears it with your next message."),
        Some(s) if t.kind == "note" && s.now.is_empty() => Some("The note itself stays in the Vault."),
        None if t.warned && chat => Some("This chat was told not to rely on it. If it may again, say so in your next message."),
        _ => None,
    }
}

/// One for a phone, with what can be done with it there.
pub(super) fn told(r: &Record, t: &Thing, own: bool, agent: bool) -> Value {
    let now = now();
    let (kind, model, day) = t.about(now);
    let about = [Some(kind), model.map(|m| name(&m).to_string()), Some(day), r.found.then(|| "looked up by itself".into())].into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ");
    let struck = t.struck.as_ref();
    json!({
        "ref": r.id, "own": own, "title": mild(&title(r, Some(t))), "about": mild(&about), "text": mild(&r.text), "became": t.became(now), "now": struck.map(|s| mild(&s.now)),
        "struck": struck.is_some(), "never": struck.is_none() && t.kind != "finding", "note": aside(t, true, agent), "gone": t.gone,
    })
}

impl Luma {
    pub(super) fn knew_line(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let m = chat.messages.get(at).filter(|m| m.end != End::Running)?;
        let n = told::count(m, !chat.known.swarm.is_empty());
        if n == 0 {
            return None;
        }
        let words = told::line(n);
        let icon = Icon::empty().path("icons/book-open.svg").size(px(14.)).flex_none().text_color(rgb(DIM));
        let link = keyed_link(("knew", at), words.clone()).child(icon).child(div().min_w_0().truncate().child(words)).on_click(cx.listener(move |this, _, window, cx| this.knew_open(at, window, cx)));
        Some(col().items_start().pt_2().child(link).into_any_element())
    }

    pub(super) fn knew_rows(&self, at: usize, rows: Rows) -> Rows {
        let any = self.chat().is_some_and(|c| c.messages.iter().take(at + 1).any(|m| told::count(m, !c.known.swarm.is_empty()) > 0));
        if any { rows.add(format!("{TITLE}…"), move |this, window, cx| this.knew_open(at, window, cx)) } else { rows }
    }

    pub(super) fn knew_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sheet = self.parts.knew.open.as_ref()?;
        let all = sheet.chat.is_empty();
        let part = |title: &'static str| div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(SOFT)).child(title);
        let both = !sheet.own.is_empty() && !sheet.earlier.is_empty();
        let mut list = body("knew-list").gap_0();
        if let Some((_, why)) = sheet.wrong.as_ref().filter(|w| w.0.is_empty()) {
            list = list.child(small().pb_2().text_color(rgb(BAD)).child(why.clone()));
        }
        let mut n = 0;
        for (records, name) in [(&sheet.own, "With this message"), (&sheet.earlier, "With earlier messages")] {
            // Of all in a folder one that is used again leaves the list with the next opening, so that it can be struck again.
            if both {
                list = list.child(part(name).when(n > 0, |d| d.pt_4()));
            }
            for (i, r) in records.iter().enumerate() {
                list = list.child(self.knew_thing(sheet, r, n, cx).when(i > 0, |d| d.border_t_1().border_color(rgb(LINE))));
                n += 1;
            }
        }
        if all && sheet.read && n == 0 && sheet.wrong.is_none() {
            list = list.child(small().child("Nothing here any more."));
        }
        if !all && self.saved.project.as_ref() == Some(&sheet.folder) && self.vault_here().is_some_and(|v| !v.notes.is_empty()) {
            let open = keyed_link("knew-vault", "Open the Vault").child("Open the Vault").on_click(once(cx, |this, window, cx| {
                this.close_dialogs(cx);
                this.go(Page::Vault, window, cx);
            }));
            list = list.child(col().items_start().pt_3().gap_1().child(small().child("A new chat also starts with some of the Vault's notes, such as the current state.")).child(open));
        }
        let title = if all { "Out of date or not used" } else { TITLE };
        Some(self.modal(560., title, "", list, foot().justify_end().child(self.cancel("Close", cx)), cx))
    }

    /// One thing: its name, who said it, what the model got, and what the person can do about it.
    fn knew_thing(&self, sheet: &Sheet, r: &Record, n: usize, cx: &mut Context<Self>) -> Div {
        let (t, now) = (sheet.things.get(&r.id), now());
        let title = title(r, t);
        let struck = t.and_then(|t| t.struck.as_ref());
        let about = t.filter(|t| !t.gone).map(|t| {
            let (kind, model, day) = t.about(now);
            let day = [day, if r.found { "looked up by itself".into() } else { String::new() }].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ");
            small().child(row().flex_wrap().gap_2().child(kind).children(model.map(|m| row().gap_1().child(dot(maker(&m))).child(div().text_color(rgb(maker(&m))).child(name(&m).to_string())))).child(day))
        });
        let id = |what: &str| SharedString::from(format!("knew-{what}-{n}"));
        // What stands in the message is what the model got, also if it is struck since.
        let text = match t.and_then(|t| t.became(now)) {
            Some(became) => {
                let words = struck.map(|s| s.now.clone()).filter(|w| !w.is_empty());
                Some(col().gap_1().pt_1().child(small().child(became)).children(words))
            }
            None if r.text.is_empty() => None,
            None => {
                let few = start(&r.text).filter(|_| !sheet.whole.contains(&r.id));
                let which = r.id.clone();
                let more = few.is_some().then(|| {
                    keyed_link(id("all"), "Show all").child("Show all").on_click(once(cx, move |this, _, cx| {
                        if let Some(sheet) = &mut this.parts.knew.open {
                            sheet.whole.insert(which.clone());
                        }
                        cx.notify();
                    }))
                });
                Some(col().items_start().gap_1().pt_1().text_color(rgb(SOFT)).child(div().w_full().child(few.unwrap_or_else(|| r.text.clone()))).children(more))
            }
        };
        let does = |what: &str, label: &'static str| button(id(what), label).ghost().accessibility_label(format!("{}: {title}", label.trim_end_matches('…')));
        let editing = sheet.edit.as_ref().filter(|e| e.id == r.id);
        let under = match (editing, t) {
            (Some(edit), Some(t)) => {
                let words = edit.input.read(cx).value().trim().chars().count();
                let ask = if t.kind == "finding" { "Why is it wrong? Models read this." } else { "What is true now? Models get this sentence instead." };
                let hint = (t.kind == "note").then(|| small().child("The note itself stays as it is. Correct it too."));
                let long = (words > LONGEST).then(|| small().text_color(rgb(BAD)).child(format!("That has {words} letters. The most is {LONGEST}.")));
                let save = button("knew-save", "Save").primary().disabled(words == 0 || words > LONGEST).on_click(once(cx, |this, window, cx| this.knew_save(window, cx)));
                let stop = button("knew-cancel", "Cancel").ghost().on_click(once(cx, |this, _, cx| {
                    if let Some(sheet) = &mut this.parts.knew.open {
                        (sheet.edit, sheet.wrong) = (None, None);
                    }
                    cx.notify();
                }));
                col().pt_2().gap_2().child(field(ask, Input::new(&edit.input))).children(hint).children(long).child(row().gap_2().child(save).child(stop))
            }
            (_, Some(t)) => {
                let act = |button: Button, to: Option<&'static str>, cx: &mut Context<Self>| {
                    let which = r.id.clone();
                    button.on_click(once(cx, move |this, window, cx| this.knew_strike(which.clone(), to.map(Into::into), window, cx)))
                };
                let (here, there) = (r.id.clone(), r.id.clone());
                let open = (!t.gone).then(|| does("open", "Open").on_click(once(cx, move |this, window, cx| this.knew_go(&there, window, cx))));
                let words = match struck {
                    Some(s) if !s.now.is_empty() => "Change…",
                    _ => "Out of date…",
                };
                let old = (!t.gone).then(|| does("old", words).on_click(once(cx, move |this, window, cx| this.knew_edit(here.clone(), window, cx))));
                let never = (!t.gone && struck.is_none() && t.kind != "finding").then(|| act(does("never", "Never use this again"), Some(""), cx));
                let back = struck.is_some().then(|| act(does("back", "Use it again"), None, cx));
                row().flex_wrap().gap_1().ml(px(-9.)).pt_1().children(open).children(old).children(never).children(back)
            }
            _ => div(),
        };
        let note = t.and_then(|t| aside(t, !sheet.chat.is_empty(), sheet.agent)).map(|words| small().pt_1().child(words));
        let failed = wrong(sheet.wrong.as_ref().filter(|w| w.0 == r.id).map(|w| w.1.clone()));
        col().py_3().child(div().truncate().font_weight(FontWeight::MEDIUM).child(title.clone())).children(about).children(text).children(note).child(under).children(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::{aside, start, told};
    use crate::knew::{Record, Struck, Thing};

    #[test]
    fn a_long_text_shows_its_beginning() {
        assert_eq!(start("one\ntwo"), None);
        assert_eq!(start("1\n2\n3\n4\n5\n6\n7").as_deref(), Some("1\n2\n3\n4\n5\n6 …"));
        assert!(start(&"é".repeat(500)).is_some_and(|t| t.chars().count() == 422));
    }

    #[test]
    fn a_phone_gets_what_it_can_do() {
        let r = Record { id: "turn:1".into(), head: "3 Dec asked: Where?".into(), text: "There.".into(), found: true };
        let mut t = Thing { id: "turn:1".into(), kind: "turn".into(), model: Some("a/one".into()), ..Default::default() };
        let row = told(&r, &t, true, false);
        assert_eq!((row["title"].as_str(), row["about"].as_str(), row["struck"].as_bool(), row["never"].as_bool()), (Some("3 Dec asked: Where?"), Some("Answer · one · looked up by itself"), Some(false), Some(true)));
        t.struck = Some(Struck::default());
        assert_eq!((aside(&t, true, false), aside(&t, true, true), aside(&t, false, false)), (Some("This chat hears it with your next message."), None, None));
        t.gone = true;
        assert_eq!(aside(&t, true, false), Some("It is not in the history any more."));
    }
}
