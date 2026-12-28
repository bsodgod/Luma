//! What stands under an answer about its check, and the dialogs of that.

use super::told::{self, Line, Verdict};
use super::{Found, Other, Paid, State, differ, other_maker, paid, provider, usable};
use crate::Luma;
use crate::dialog::{body, foot};
use crate::history::ago;
use crate::cyber::{badge, with};
use crate::look::*;
use crate::menu::Rows;
use crate::providers::own_words;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::json;

pub const BROKE: &str = "The check ended before it was finished.";
pub const ASKED: &str = "It asked something back instead of checking, so there is no result.";
pub const CLOSED: &str = "This answer cannot be given to another model.";
pub const NOBODY: &str = "There is no model of another maker. Sign in to one on the Providers page.";
const LOOK: &str = "icons/scan-search.svg";
const ALONE: &str = "Check answers that changed files";

pub enum Dialog {
    /// May this model's provider get answers of others?
    Agree { model: String, then: Then },
    /// Every model that can check.
    Pick { then: Then, find: Entity<InputState>, _typing: Subscription },
    /// A check in full.
    Read(Box<Read>),
}

/// What a model is picked for.
#[derive(Clone)]
pub enum Then {
    /// To check the answer with this number.
    Check(u64),
    /// To check what this chat's answers change, by itself.
    Alone(String),
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Read {
    model: String,
    ts: u64,
    lines: Vec<Line>,
    steps: String,
    reply: String,
    sent: String,
    /// What it was sent shows too.
    #[serde(skip)]
    all: bool,
}

/// A model's own name.
pub fn name(model: &str) -> &str {
    model.rsplit('/').next().unwrap_or(model)
}

pub fn label(model: &str, paid: Paid) -> String {
    format!("{}{}", name(model), if paid == Paid::ByUse { " (API key)" } else { "" })
}

/// What stands behind the checker's name before its verdicts.
fn said(state: State, long: bool, lines: usize) -> &'static str {
    match state {
        State::Refused => " refused to check this",
        State::Text => " checked: not sorted",
        State::Sorted if lines == 0 => " found nothing to check",
        State::Sorted if long => " checked a part:",
        State::Sorted => " checked:",
    }
}

fn count(lines: &[Line], verdict: Verdict) -> usize {
    lines.iter().filter(|l| l.verdict == verdict).count()
}

/// "1 wrong, 2 not shown, 6 hold", each with its color.
fn summary(lines: &[Line]) -> Vec<(String, u32)> {
    let (wrong, open, holds) = (count(lines, Verdict::Wrong), count(lines, Verdict::Open), count(lines, Verdict::Holds));
    let all = [(wrong, "wrong", BAD), (open, "not shown", WAIT), (holds, if holds == 1 { "holds" } else { "hold" }, GOOD)];
    all.into_iter().filter(|a| a.0 > 0).map(|(n, word, color)| (format!("{n} {word}"), color)).collect()
}

fn word(verdict: Verdict) -> (&'static str, u32) {
    match verdict {
        Verdict::Wrong => ("Wrong", BAD),
        Verdict::Open => ("Not shown", WAIT),
        Verdict::Holds => ("Holds", GOOD),
    }
}

/// A claim with what the checker says about it. Why something holds is of use only to those who look closer.
fn claim(line: &Line, closer: bool) -> Div {
    let (word, color) = word(line.verdict);
    let holds = line.verdict == Verdict::Holds;
    let why = [&line.why, &line.place].into_iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join("  ·  ");
    let words = col().flex_1().min_w_0().child(div().when(holds, |d| d.text_color(rgb(SOFT))).child(line.claim.clone())).children((!why.is_empty() && (closer || !holds)).then(|| small().text_size(px(12.)).child(why)));
    row().items_start().gap_2().child(div().flex_none().w(px(62.)).pt(px(1.)).text_size(px(12.)).text_color(rgb(color)).child(word)).child(words)
}

impl Luma {
    /// Under an answer: the offer to have it checked, the check at work, or what came of it.
    pub(super) fn check_row(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let m = chat.messages.get(at)?;
        let c = &self.parts.check;
        let turn = c.seen(&chat.known.id, at, m)?.turn;
        if let Some(run) = c.now.as_ref().filter(|run| run.job.turn == turn) {
            let doing = self.chats.iter().find(|c| c.known.id == run.chat).map(|c| c.activity()).filter(|a| !a.is_empty() && a != "Thinking");
            return Some(self.check_wait(turn, &run.job.model, true, if doing.is_some() { "is checking:" } else { "is checking" }, doing, cx));
        }
        if let Some(job) = c.next.iter().find(|job| job.turn == turn) {
            return Some(self.check_wait(turn, &job.model, false, "waits for another check", None, cx));
        }
        if let Some(found) = c.seen(&chat.known.id, at, m).and_then(|s| s.check.as_ref()) {
            return Some(self.check_found(at, turn, found, cx));
        }
        self.checkable(at)?;
        let why = c.why.get(&turn);
        // Older answers have it in their menu, so that a long chat stays quiet.
        if at + 1 < chat.messages.len() && why.is_none() {
            return None;
        }
        let who = self.checker_of(at);
        let line = match &who {
            Some(who) => {
                let (words, model) = (format!("Check with {}", with(label(&who.model, who.paid), &who.model)), who.model.clone());
                let link = keyed_link(("check", at), words.clone()).child(Icon::empty().path(LOOK).size(px(14.)).flex_none().text_color(rgb(DIM))).child(div().min_w_0().truncate().child(words));
                let more = Button::new(("check-more", at)).ghost().xsmall().icon(IconName::ChevronDown).tooltip("Another model").accessibility_label("Check with another model");
                row().min_w_0().gap_2().child(link.on_click(cx.listener(move |this, _, window, cx| this.check_answer(turn, model.clone(), window, cx)))).child(div().flex_none().child(self.checkers(at, turn, more, cx)))
            }
            None => row().ml(px(-9.)).child(button(("check", at), "Check").ghost().icon(Icon::empty().path(LOOK)).disabled(true).tooltip(NOBODY)),
        };
        Some(col().pt_3().child(line).children(why.map(|why| small().pt_1().child(why.clone()))).into_any_element())
    }

    /// A long name or a long step leaves room for what is going on.
    fn check_wait(&self, turn: u64, model: &str, working: bool, how: &'static str, doing: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let sign = working.then(|| Spinner::new().small().color(rgb(maker(model)).into()));
        let stop = button(("check-stop", turn as usize), "Stop").ghost().accessibility_label("Stop the check").on_click(cx.listener(move |this, _, window, cx| this.stop_check(turn, window, cx)));
        let part = |text: String| div().min_w_0().truncate().child(text);
        let words = row().min_w_0().gap_1().text_size(px(12.)).text_color(rgb(SOFT)).child(part(label(model, self.how_paid(model)))).child(div().flex_none().child(how)).children(doing.map(part));
        row().min_w_0().gap_2().pt_3().children(sign).child(words).child(div().flex_none().child(stop)).into_any_element()
    }

    fn check_found(&self, at: usize, turn: u64, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let id = found.chat.clone();
        let open = self.parts.check.folds.get(&id).copied().unwrap_or(found.state == State::Text || count(&found.lines, Verdict::Wrong) > 0);
        let who = div().min_w_0().truncate().child(name(&found.model).to_string());
        let (said, parts) = (said(found.state, found.long, found.lines.len()), summary(&found.lines));
        let words = format!("{}{said} {}", name(&found.model), parts.iter().map(|p| p.0.clone()).collect::<Vec<_>>().join(", "));
        let folds = found.state != State::Refused;
        let sign = match folds {
            true => Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(rgb(DIM)),
            false => Icon::empty().path("icons/shield-ban.svg").size(px(13.)).text_color(rgb(WAIT)),
        };
        let numbers = row().gap_x_2().flex_wrap().children(parts.into_iter().map(|(text, color)| div().flex_none().text_color(rgb(color)).child(text)));
        let head = row().min_w_0().gap_2().child(sign).child(dot(maker(&found.model))).child(row().min_w_0().flex_wrap().gap_x_2().child(row().min_w_0().child(who).child(div().flex_none().child(said))).child(numbers));
        let toggle = cx.listener(move |this, event: &ClickEvent, window, cx| {
            this.parts.check.folds.insert(id.clone(), !open);
            // Or the next words typed would go nowhere, and Enter would fold this again.
            if matches!(event, ClickEvent::Mouse(_)) {
                this.input.update(cx, |input, cx| input.focus(window, cx));
            }
            this.checks_changed(cx);
        });
        let head = if folds { keyed_link(("checked", at), words).child(head).on_click(toggle).into_any_element() } else { head.text_size(px(12.)).text_color(rgb(SOFT)).into_any_element() };
        let bad = found.lines.iter().any(|l| l.verdict != Verdict::Holds);
        let (by, lines) = (found.model.clone(), found.lines.clone());
        let give = bad.then(|| button(("check-give", at), "Give it to the chat").outline().on_click(cx.listener(move |this, _, window, cx| this.give_check(&by, &lines, window, cx))));
        let chat = found.chat.clone();
        let read = button(("check-read", at), "Open the check").ghost().on_click(cx.listener(move |this, _, window, cx| this.read_check(&chat, window, cx)));
        let again = self.checkable(at).map(|_| self.checkers(at, turn, button(("check-again", at), "Check again with").ghost().dropdown_caret(true), cx));
        let text = (found.state == State::Text).then(|| div().text_color(rgb(SOFT)).child(found.text.clone()));
        let long = (found.long && folds).then(|| small().text_size(px(12.)).child("This was too long to send whole. The model saw the start and the end of it."));
        let inside = (open || !folds).then(|| {
            // Without its own edge the first button would stand further in than the words above.
            let buttons = row().flex_wrap().gap_1().pt_1().when(give.is_none(), |d| d.ml(px(-9.))).children(give).child(read).children(again);
            col().gap_2().pt_2().pl(px(20.)).children(found.lines.iter().map(|l| claim(l, false))).children(text).children(long).child(buttons)
        });
        let why = self.parts.check.why.get(&turn).map(|why| small().pt_1().pl(px(20.)).child(why.clone()));
        col().pt_3().child(row().child(head)).children(inside).children(why).into_any_element()
    }

    /// Who a click on "Check" asks: the one used last if it fits, or else the first.
    fn checker_of(&self, at: usize) -> Option<Other> {
        let (chat, m, _) = self.checkable(at)?;
        let (made, s) = (super::by(chat, m), &self.state.snapshot);
        usable(s, &self.parts.check.kept.now.by, &made).or_else(|| other_maker(s, &made).into_iter().next())
    }

    /// Hangs the list of other makers' models on a button.
    fn checkers(&self, at: usize, turn: u64, button: Button, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let made = self.checkable(at).map(|(chat, m, _)| super::by(chat, m)).unwrap_or_default();
        let others: Vec<_> = other_maker(&self.state.snapshot, &made).into_iter().take(8).collect();
        let (view, chat) = (cx.entity(), self.current.clone());
        let on = self.checks_alone(&chat);
        button.dropdown_menu(move |menu: PopupMenu, _, _| {
            let menu = others.iter().fold(menu.min_w(px(200.)), |menu, other| {
                let (view, model, words) = (view.clone(), other.model.clone(), with(label(&other.model, other.paid), &other.model));
                let line = PopupMenuItem::element(move |_, _| made_line(&model, &words));
                let model = other.model.clone();
                menu.item(line.on_click(move |_, window, cx| view.update(cx, |this, cx| this.check_answer(turn, model.clone(), window, cx))))
            });
            let (pick, toggle, chat) = (view.clone(), view.clone(), chat.clone());
            menu.item(PopupMenuItem::new("Another model…").on_click(move |_, window, cx| pick.update(cx, |this, cx| this.pick_checker(Then::Check(turn), window, cx))))
                .separator()
                .item(PopupMenuItem::new(ALONE).checked(on).on_click(move |_, window, cx| toggle.update(cx, |this, cx| this.toggle_alone(chat.clone(), window, cx))))
        })
    }

    /// The menu of an answer that nobody checked yet.
    pub(super) fn check_rows(&self, at: usize, rows: Rows) -> Rows {
        let Some((_, _, seen)) = self.checkable(at).filter(|(_, _, seen)| seen.check.is_none() && !self.parts.check.busy(seen.turn)) else { return rows };
        let Some(who) = self.checker_of(at) else { return rows };
        let turn = seen.turn;
        rows.add(format!("Check with {}", with(label(&who.model, who.paid), &who.model)), move |this, window, cx| this.check_answer(turn, who.model.clone(), window, cx))
            .add("Check with another model…", move |this, window, cx| this.pick_checker(Then::Check(turn), window, cx))
    }

    pub(super) fn check_chat_rows(&self, chat: &str, rows: Rows) -> Rows {
        let id = chat.to_string();
        let words = if self.checks_alone(chat) { "Stop checking answers by itself" } else { ALONE };
        rows.add(words, move |this, window, cx| this.toggle_alone(id.clone(), window, cx))
    }

    /// Puts what does not hold into the message box. The person sends it, or not.
    fn give_check(&mut self, by: &str, lines: &[Line], window: &mut Window, cx: &mut Context<Self>) {
        let before = self.input.read(cx).value().to_string();
        self.write(with_check(&before, &told::to_chat(name(by), lines)), window, cx);
        cx.notify();
    }

    fn read_check(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_checks(json!({ "op": "check_read", "chat": chat }), window, cx, |this, found, window, cx| match serde_json::from_value(found) {
            Ok(read) => {
                this.parts.check.dialog = Some(Dialog::Read(read));
                cx.notify();
            }
            Err(_) => this.fail("This check is not in the history any more.".into(), window, cx),
        });
    }

    fn pick_checker(&mut self, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search models…"));
        let _typing = cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        find.update(cx, |find, cx| find.focus(window, cx));
        self.parts.check.dialog = Some(Dialog::Pick { then, find, _typing });
        cx.notify();
    }

    fn picked_checker(&mut self, model: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Pick { then, .. }) = self.parts.check.dialog.take() else { return };
        match then {
            Then::Check(turn) => self.check_answer(turn, model, window, cx),
            then => self.parts.check.dialog = Some(Dialog::Agree { model, then }),
        }
        cx.notify();
    }

    /// What a provider is called.
    pub fn seller(&self, model: &str) -> String {
        let id = provider(model).unwrap_or(model);
        let shown = self.state.snapshot.providers.get(id).map(|p| p.display_name.as_str()).filter(|n| !n.is_empty()).unwrap_or(id);
        own_words(id, shown, "").0.into()
    }

    pub(super) fn check_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.parts.check.dialog.as_ref()? {
            Dialog::Agree { model, then } => self.agree_dialog(model, then, cx),
            Dialog::Pick { then, find, .. } => self.pick_dialog(&self.maker_of(then), find, cx),
            Dialog::Read(read) => self.read_dialog(read, cx),
        })
    }

    fn agree_dialog(&self, model: &str, then: &Then, cx: &mut Context<Self>) -> AnyElement {
        let (seller, alone) = (self.seller(model), matches!(then, Then::Alone(_)));
        let sends = if alone {
            format!("After each answer in this chat that changes files, this sends the question, the answer and the changed lines to {seller}.")
        } else {
            format!("This sends the question, the answer and the changed lines to {seller}.")
        };
        let paid = match self.how_paid(model) {
            Paid::Plan => None,
            Paid::Unknown => Some("Luma cannot tell how this account is paid, so it may cost money."),
            Paid::ByUse => Some("This account is paid by use (API key), so it costs money."),
        };
        let limit = alone.then(|| format!("At most {} answers a day, and none once {:.0} % of a plan's limit is used.", super::A_DAY, super::FULL));
        let more = "The model can also read the files of this folder and what was said about it before. It changes nothing.";
        let text = body("agree").text_color(rgb(SOFT)).child(row().child(pill(model, label(model, self.how_paid(model))))).child(sends).child(more).children(paid).children(limit);
        let next = then.clone();
        let other = button("agree-other", "Another model…").ghost().on_click(cx.listener(move |this, _, window, cx| this.pick_checker(next.clone(), window, cx)));
        let yes = button("agree-yes", if alone { "Turn on" } else { "Check" }).primary().on_click(cx.listener(|this, _, window, cx| this.agree(window, cx)));
        let foot = foot().child(other).child(div().flex_1()).child(self.cancel("Cancel", cx)).child(yes);
        self.modal(440., if alone { "Check answers that change files?" } else { "Have another model check this?" }, "", text, foot, cx)
    }

    fn pick_dialog(&self, of: &str, find: &Entity<InputState>, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.snapshot;
        let words = find.read(cx).value().trim().to_lowercase();
        let mut all: Vec<_> = s.accounts_by_use().into_iter().filter(|a| !s.beside_plan(&a.provider)).map(|a| (paid(s, &a.provider), a)).collect();
        all.sort_by_key(|a| a.0);
        let models = all.iter().flat_map(|(paid, a)| s.models(&a.provider, &a.profile).iter().map(|m| (*paid, format!("{}/{}", a.provider, m.id)))).filter(|(_, model)| differ(model, of));
        let shown: Vec<_> = models.map(|(paid, model)| (self.seller(&model), paid, model)).filter(|(seller, _, model)| format!("{seller} {model}").to_lowercase().contains(&words)).collect();
        let none = shown.is_empty().then(|| empty(if words.is_empty() { NOBODY } else { "No model like this." }));
        let rows = shown.into_iter().map(|(seller, paid, model)| {
            let line = row().gap_3().child(dot(maker(&model))).child(col().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(label(&model, paid))).child(small().truncate().child(seller))).children(badge(&model));
            crate::look::keyed(entry(SharedString::from(format!("checker-{model}")), false)).aria_label(name(&model).to_string()).child(line).on_click(cx.listener(move |this, _, window, cx| this.picked_checker(model.clone(), window, cx)))
        });
        let body = body("checkers").child(Input::new(find).bg(rgb(INSET))).child(col().children(rows)).children(none);
        self.modal(460., "Check with", "", body, foot().justify_end().child(self.cancel("Cancel", cx)), cx)
    }

    fn read_dialog(&self, read: &Read, cx: &mut Context<Self>) -> AnyElement {
        let part = |name: &'static str| small().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(SOFT)).child(name);
        let lines = |text: &str| col().gap_1().children(text.lines().map(|l| mono().child(l.to_string())).collect::<Vec<_>>());
        let claims = (!read.lines.is_empty()).then(|| col().gap_2().pb_2().children(read.lines.iter().map(|l| claim(l, true))));
        let view = cx.weak_entity();
        let open = move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
        };
        let wrote = told::words(&read.reply).to_string();
        let wrote = (!wrote.is_empty()).then(|| col().gap_1().child(part("What it wrote")).child(TextView::markdown("check-words", wrote).selectable(true).on_link_click(open)));
        let did = (!read.steps.is_empty()).then(|| col().gap_1().child(part("What it did")).child(lines(&read.steps)));
        let sent = keyed_link("check-sent", "What it was sent").child(Icon::new(if read.all { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall()).child("What it was sent").on_click(cx.listener(|this, _, _, cx| {
            if let Some(Dialog::Read(read)) = &mut this.parts.check.dialog {
                read.all = !read.all;
            }
            cx.notify();
        }));
        let all = read.all.then(|| col().p_2().rounded(px(6.)).bg(rgb(INSET)).child(lines(&read.sent)));
        let body = body("check-read").children(claims).children(wrote).children(did).child(row().child(sent)).children(all);
        self.modal(640., format!("Checked by {}", name(&read.model)), ago(read.ts), body, foot().justify_end().child(self.cancel("Close", cx)), cx)
    }
}

/// The message box with what a check found, once, however often that is asked for.
fn with_check(before: &str, found: &str) -> String {
    match before.trim_end() {
        "" => found.into(),
        text if text.contains(found) => before.into(),
        text => format!("{text}\n\n{found}"),
    }
}

/// Words to click, with a sign before them.
pub fn keyed_link(id: impl Into<ElementId>, words: impl Into<SharedString>) -> impl StatefulInteractiveElement + Styled + ParentElement + IntoElement {
    crate::look::keyed(row().id(id)).test_support().aria_label(words.into()).min_w_0().gap_2().px(px(4.)).mx(px(-4.)).rounded(px(4.)).cursor_pointer().text_size(px(12.)).text_color(rgb(SOFT)).hover(|d| d.text_color(rgb(TEXT)))
}

fn made_line(model: &str, words: &str) -> Div {
    made(model, div().max_w(px(260.)).truncate().child(words.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{Line, Paid, State, Verdict, label, said, summary, with_check};

    #[test]
    fn a_check_is_told_in_a_few_words() {
        let line = |verdict| Line { claim: "a".into(), verdict, why: String::new(), place: String::new() };
        let words = |all: &[Verdict]| summary(&all.iter().copied().map(line).collect::<Vec<_>>()).into_iter().map(|p| p.0).collect::<Vec<_>>().join(", ");
        assert_eq!(words(&[Verdict::Wrong, Verdict::Open, Verdict::Open, Verdict::Holds, Verdict::Holds]), "1 wrong, 2 not shown, 2 hold");
        assert_eq!(words(&[Verdict::Holds]), "1 holds");
        assert_eq!((label("a/b/c", Paid::ByUse), label("a/b", Paid::Plan)), ("c (API key)".into(), "b".into()));
        // That not all of it was looked at shows even while it is folded.
        assert_eq!((said(State::Sorted, true, 2), said(State::Sorted, false, 2), said(State::Sorted, false, 0)), (" checked a part:", " checked:", " found nothing to check"));
    }

    #[test]
    fn a_check_goes_into_the_message_box_once() {
        assert_eq!(with_check(" \n", "Wrong: a"), "Wrong: a");
        assert_eq!(with_check("My words \n", "Wrong: a"), "My words\n\nWrong: a");
        assert_eq!(with_check("My words\n\nWrong: a and more", "Wrong: a"), "My words\n\nWrong: a and more");
    }
}
