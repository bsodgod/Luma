//! Writing a finding down by hand, putting one right, and keeping one from an answer.

use super::{Finding, KINDS, Luma, writer};
use crate::dialog::put_back;
use crate::look::*;
use crate::saved::Known;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};

/// The dialog a finding is written in.
pub struct Form {
    /// The one it changes.
    id: Option<u64>,
    /// What saving it would have asked for when it was opened.
    was: Value,
    cwd: Option<String>,
    /// The answer it comes from: its chat, its model, and which message it was.
    from: Value,
    kind: String,
    name: Entity<InputState>,
    claim: Entity<TextareaState>,
    program: Entity<InputState>,
    build: Entity<InputState>,
    address: Entity<InputState>,
    base: Entity<InputState>,
    proof: Entity<TextareaState>,
    saving: bool,
    wrong: Option<String>,
}

impl Form {
    fn ask(&self, cx: &App) -> Value {
        let line = |state: &Entity<InputState>| state.read(cx).value().to_string();
        let page = |state: &Entity<TextareaState>| state.read(cx).value().to_string();
        let mut ask = json!({
            "op": "finding_keep", "typed": true, "cwd": self.cwd, "finding": self.id, "kind": self.kind, "name": line(&self.name), "claim": page(&self.claim), "program": line(&self.program),
            "build": line(&self.build), "address": line(&self.address), "image_base": line(&self.base), "proof": page(&self.proof),
        });
        if let (Some(ask), Some(from)) = (ask.as_object_mut(), self.from.as_object()) {
            ask.extend(from.clone());
        }
        ask
    }

    pub fn typed(&self, cx: &App) -> bool {
        self.ask(cx) != self.was
    }

    /// Whether it changes this finding.
    pub fn about(&self, id: u64) -> bool {
        self.id == Some(id)
    }

    /// Whether it is about the same thing as the other.
    fn same(&self, other: &Form) -> bool {
        (self.id, &self.from, &self.cwd) == (other.id, &other.from, &other.cwd)
    }

    /// It opens again in place of one that was just made from the finding as it is now.
    fn instead_of(mut self, new: Form) -> Form {
        if self.id.is_some() && self.was != new.was {
            (self.was, self.wrong) = (new.was, Some("This finding was changed since you typed this. Saving replaces it.".into()));
        }
        self
    }

    /// Tells this form from every other one, whatever is typed in it.
    fn number(&self) -> EntityId {
        self.name.entity_id()
    }
}

/// What a finding is made of, as it stands in the form.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    kind: String,
    name: String,
    claim: String,
    program: String,
    build: String,
    address: String,
    proof: String,
}

/// The first address in a text. Short numbers are sizes and offsets more often than places.
fn address_in(text: &str) -> Option<&str> {
    let at = |from: usize| text[from..].find("0x").map(|at| from + at);
    let mut from = at(0)?;
    loop {
        let end = text[from + 2..].find(|c: char| !c.is_ascii_hexdigit()).map_or(text.len(), |n| from + 2 + n);
        if (5..=16).contains(&(end - from - 2)) {
            return Some(&text[from..end]);
        }
        from = at(end)?;
    }
}

/// The first name in a text that looks like one from a program: in backticks, or with a sign that prose does not have.
fn name_in(text: &str) -> Option<&str> {
    let named = |w: &&str| w.len() > 2 && w.len() < 80 && w.starts_with(|c: char| c.is_alphabetic() || c == '_') && w.chars().all(|c| c.is_alphanumeric() || "_:.<>~".contains(c)) && !w.starts_with("0x");
    let quoted = text.split('`').skip(1).step_by(2).map(|w| w.trim_end_matches("()")).find(named);
    let inner = |w: &&str| w.contains("::") || w.contains('_') || w.chars().skip(1).zip(w.chars()).any(|(b, a)| a.is_lowercase() && b.is_uppercase());
    quoted.or_else(|| text.split(|c: char| c.is_whitespace() || ",;()".contains(c)).map(|w| w.trim_matches(|c: char| ".:'\"*".contains(c))).filter(named).find(inner))
}

/// What an answer says about one thing: the part with the first address, or else its first part.
fn drafted(reply: &str) -> Draft {
    let parts: Vec<_> = reply.split("\n\n").map(str::trim).filter(|p| !p.is_empty() && !p.starts_with(['#', '|']) && !p.starts_with("```")).collect();
    let part = parts.iter().find(|p| address_in(p).is_some()).or(parts.first()).copied().unwrap_or_default();
    let name = name_in(part).unwrap_or_default();
    let kind = if address_in(part).is_some() || name.starts_with("sub_") { "function" } else { "behavior" };
    Draft { kind: kind.into(), name: name.into(), claim: part.chars().take(1500).collect(), address: address_in(part).unwrap_or_default().into(), ..Default::default() }
}

/// Where an answer is, as the history finds it again: an agent of a swarm goes by its place there. `before` counts the
/// times that the same was asked in the chat before.
fn said_in(chat: &Known, model: &str, prompt: &str, before: usize) -> Value {
    json!({ "chat": chat.called(), "by": writer(&chat.model, model), "prompt": prompt, "before": before })
}

impl Luma {
    /// Opens the dialog, for a new one or for the one given.
    pub(super) fn write_finding(&mut self, old: Option<Finding>, window: &mut Window, cx: &mut Context<Self>) {
        if self.saved.project.is_none() {
            return self.fail("Open a folder first. Findings belong to one.".into(), window, cx);
        }
        let id = old.as_ref().map(|f| f.id);
        let draft = match old {
            Some(f) => Draft { address: if f.rva.is_empty() { f.seen } else { format!("+{}", f.rva) }, kind: f.kind, name: f.name, claim: f.claim, program: f.program, build: f.build, proof: f.proof },
            None => self.with_program(Draft { kind: "function".into(), ..Default::default() }, ""),
        };
        self.fill_finding(id, Value::Null, draft, window, cx);
    }

    /// Opens it with what an answer says.
    pub(super) fn keep_answer(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat() else { return };
        let Some(m) = chat.messages.get(at) else { return };
        let draft = self.with_program(drafted(&m.reply), &m.reply);
        let before = chat.messages[..at].iter().filter(|o| o.prompt == m.prompt).count();
        let from = said_in(&chat.known, &m.model, &m.prompt, before);
        self.fill_finding(None, from, draft, window, cx);
    }

    /// Fills in the program and its newest build, if the folder has only one or the text names it.
    fn with_program(&self, draft: Draft, text: &str) -> Draft {
        let (found, text) = (&self.parts.findings.found, text.to_lowercase());
        match found.list.iter().find(|b| !b.old && !b.build.is_empty() && (found.programs.len() == 1 || text.contains(&b.program.to_lowercase()))) {
            Some(b) => Draft { program: b.program.clone(), build: b.build.clone(), ..draft },
            None => draft,
        }
    }

    fn fill_finding(&mut self, id: Option<u64>, from: Value, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        let mut line = |hint: &'static str, value: String| cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value));
        let name = line("PlayerList, or what was tried", draft.name);
        let program = line("game.exe", draft.program);
        let build = line("1.0.3 3f2a9c01b7de", draft.build);
        let address = line("0x1401A2B30", draft.address);
        let base = line("0x140000000", String::new());
        let mut page = |hint: &'static str, value: String, most: usize| cx.new(|cx| TextareaState::new(window, cx).placeholder(hint).auto_grow(2, most).default_value(value));
        let claim = page("What it is and what it does", draft.claim, 6);
        let proof = page("The instructions, strings or callers that show it", draft.proof, 6);
        let cwd = self.saved.project.clone();
        let mut form = Form { id, was: Value::Null, cwd, from, kind: draft.kind, name, claim, program, build, address, base, proof, saving: false, wrong: None };
        form.was = form.ask(cx);
        // What was typed before a click beside it is still there.
        self.parts.findings.put_aside();
        if let Some(left) = put_back(&mut self.parts.findings.left, |left| left.typed(cx), |left| left.same(&form)) {
            form = left.instead_of(form);
        }
        form.name.update(cx, |input, cx| input.focus(window, cx));
        self.parts.findings.form = Some(form);
        cx.notify();
    }

    fn save_finding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.parts.findings.form.as_mut().filter(|f| !f.saving) else { return };
        form.saving = true;
        let (ask, number) = (form.ask(cx), form.number());
        self.ask_findings(ask, window, cx, move |this, said, window, cx| match said {
            Ok(kept) => {
                // It can have been put aside meanwhile, and another one be open.
                this.parts.findings.form.take_if(|f| f.number() == number);
                this.parts.findings.left.retain(|f| f.number() != number);
                let id = kept["id"].as_u64();
                if this.page == crate::Page::More(super::ID) {
                    this.list_findings(window, cx);
                    return id.into_iter().for_each(|id| this.open_finding(id, window, cx));
                }
                this.parts.findings.stale = true;
                this.say("Kept. It is on the Findings page.", window, cx);
            }
            Err(why) => {
                let f = &mut this.parts.findings;
                f.form.iter_mut().chain(&mut f.left).filter(|f| f.number() == number).for_each(|f| (f.saving, f.wrong) = (false, Some(why.clone())));
                if f.form.as_ref().is_none_or(|f| f.number() != number) {
                    this.fail(why, window, cx);
                }
            }
        });
    }

    pub(super) fn finding_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.parts.findings.form.as_ref()?;
        let line = |state: &Entity<InputState>| Input::new(state).bg(rgb(INSET));
        let page = |state: &Entity<TextareaState>| Textarea::new(state).bg(rgb(INSET));
        let kinds = KINDS.iter().map(|kind| {
            chip(*kind, *kind, form.kind == *kind).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = &mut this.parts.findings.form {
                    form.kind = kind.to_string();
                }
                cx.notify();
            }))
        });
        let two = |a: Div, b: Div| div().flex_none().grid().grid_cols(if Room::now().window <= 560. { 1 } else { 2 }).gap_3().child(a).child(b);
        let body = crate::dialog::body("finding-form")
            .child(field("Kind", chips().children(kinds)))
            .child(field("Name", line(&form.name)))
            .child(field("What was found out", page(&form.claim)))
            .child(two(field("Program", line(&form.program).font_family(MONO)), field("Build", line(&form.build).font_family(MONO))))
            .child(two(field("Address (optional)", line(&form.address).font_family(MONO)), field("Image base of the same database", line(&form.base).font_family(MONO))))
            .child(small().flex_none().child("The place is kept as the distance from the image base, so it holds wherever the program is loaded. The build is its version, the first 12 characters of the file's SHA-256, or both."))
            .child(field("What shows it", page(&form.proof)));
        let save = button("save-finding", if form.saving { "Saving…" } else { "Save" }).primary().disabled(form.saving).on_click(cx.listener(|this, _, window, cx| this.save_finding(window, cx)));
        let cancel = button("finding-cancel", "Cancel").outline().on_click(cx.listener(|this, _, _, cx| {
            this.parts.findings.form = None;
            cx.notify();
        }));
        let wrong = form.wrong.clone().map(|why| small().text_color(rgb(BAD)).child(why));
        let foot = crate::dialog::foot().child(div().flex_1().min_w_0().children(wrong)).child(cancel).child(save);
        let (title, about) = match (&form.id, form.from.is_null()) {
            (Some(_), _) => ("Edit finding", ""),
            (None, false) => ("Keep as a finding", "Taken from the answer. Read it through: it is a guess until you say that you checked it."),
            _ => ("New finding", "It is a guess until you say that you checked it."),
        };
        Some(self.modal(620., title, about, body, foot, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{address_in, drafted, name_in, said_in};
    use crate::saved::Known;

    #[test]
    fn an_answer_is_found_again_by_the_name_the_history_has_for_its_chat() {
        let mut chat = Known { id: "one".into(), model: "maker/two".into(), ..Default::default() };
        assert_eq!(said_in(&chat, "two", "Go on", 1), serde_json::json!({ "chat": "one", "by": "maker/two", "prompt": "Go on", "before": 1 }));
        chat.swarm = "team-1a2b/3".into();
        assert_eq!(said_in(&chat, "two", "Go on", 0)["chat"], "team-1a2b/3");
    }

    #[test]
    fn a_draft_is_what_the_answer_says_about_one_place() {
        let d = drafted("# Result\n\nI looked at it.\n\nThe function `CPlayer::TakeDamage()` at 0x1401A2B30 lowers the health by 0x10.\n\nMore.");
        assert_eq!((d.kind.as_str(), d.name.as_str(), d.address.as_str()), ("function", "CPlayer::TakeDamage", "0x1401A2B30"));
        assert!(d.claim.starts_with("The function") && d.claim.ends_with("0x10."));
        let d = drafted("The loop waits for the server.\n\nThat is all.");
        assert_eq!((d.kind.as_str(), d.name.as_str(), d.address.as_str(), d.claim.as_str()), ("behavior", "", "", "The loop waits for the server."));
        assert_eq!(drafted("").claim, "");
    }

    #[test]
    fn names_and_addresses_are_told_from_prose() {
        assert_eq!(address_in("size 0x40, then 0xFFFFF8031C2D0010."), Some("0xFFFFF8031C2D0010"));
        assert_eq!([address_in("0x40"), address_in("0x"), address_in("none"), address_in("0x11111111111111111")], [None; 4]);
        assert_eq!([name_in("It is g_PlayerList, I think."), name_in("Here sub_1400A1000 starts."), name_in("See TakeDamage."), name_in("Nothing to see here.")], [Some("g_PlayerList"), Some("sub_1400A1000"), Some("TakeDamage"), None]);
    }
}
