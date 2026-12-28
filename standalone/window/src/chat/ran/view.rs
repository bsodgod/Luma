//! How it looks: the line under an answer, the list of its commands, the last try, and the dialog for the command.

use super::run::Try;
use super::told::{Did, How, Line, Piece, Step, brief, ended};
use super::{Message, Whose};
use crate::board::{now, wait::clock};
use crate::dialog::{body, foot, once};
use crate::look::*;
use crate::omp;
use crate::squad::Squad;
use crate::Luma;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// So many commands are listed, the last ones.
const LISTED: usize = 30;
/// Letters of a command in the list. More than that fills no line anybody reads.
const LONG: usize = 1000;
const ABOUT: &str = "Luma runs this in the folder, as if you typed it at the command prompt: with your rights, and without asking again. That includes whatever a model wrote into the files it uses. What it starts ends with Luma, or when you press Try it again. The command is saved as plain text, so leave passwords out.";

/// The dialog for the command of a folder.
pub struct Form {
    folder: String,
    input: Entity<InputState>,
    _typing: Subscription,
}

/// One line of text in which some parts look different.
#[derive(Default)]
struct Words {
    text: String,
    marks: Vec<(std::ops::Range<usize>, u32)>,
    code: Vec<std::ops::Range<usize>>,
}

impl Words {
    fn add(mut self, text: &str) -> Self {
        self.text += text;
        self
    }

    fn colored(mut self, text: &str, color: u32) -> Self {
        let from = self.text.len();
        self.text += text;
        self.marks.push((from..self.text.len(), color));
        self
    }

    fn command(self, text: &str) -> Self {
        let from = self.text.len();
        let mut new = self.colored(text, TEXT);
        new.code.push(from..new.text.len());
        new
    }

    fn from(line: &Line) -> Self {
        let warn = line.warn.iter().fold(Self::default(), |all, warn| all.colored(warn, WAIT));
        let gap = if line.warn.is_some() && !line.rest.is_empty() { " " } else { "" };
        line.rest.iter().fold(warn.add(gap), |all, piece| match piece {
            Piece::Text(text) => all.add(text),
            Piece::Command(text) => all.command(text),
            Piece::Failed(text) => all.colored(text, BAD),
        })
    }

    fn draw(self) -> Div {
        let marks = self.marks.into_iter().map(|(at, color)| (at, HighlightStyle { color: Some(rgb(color).into()), ..Default::default() }));
        let text = StyledText::new(self.text).with_highlights(marks).with_font_family_overrides(self.code.into_iter().map(|at| (at, MONO.into())));
        div().min_w_0().text_size(px(12.)).text_color(rgb(SOFT)).child(text)
    }
}

/// The last lines of what a program wrote.
fn screen(lines: &str) -> Option<Div> {
    (!lines.is_empty()).then(|| mono().w_full().px_2().py_1().rounded(px(6.)).bg(rgb(INSET)).text_color(rgb(SOFT)).child(lines.to_string()))
}

fn sign() -> Div {
    div().flex_none().pt(px(2.)).child(Icon::empty().path("icons/square-terminal.svg").size(px(14.)).text_color(rgb(DIM)))
}

/// The commands of an answer: what each was, how it ended, whether that is bad, and its last lines.
fn commands(all: &[Message]) -> Vec<(String, String, bool, String)> {
    let steps = all.iter().flat_map(|m| &m.tools).map(|t| &t.step);
    let one = |step: &Step| {
        let Did::Ran { how, .. } = step.did else { return None };
        let (text, more) = crate::chat::changes::cut(omp::plain(&step.command), LONG);
        Some((if more { text + "…" } else { text }, ended(how, step.took), how.bad(), step.tail.clone()))
    };
    steps.filter_map(one).collect()
}

impl Luma {
    /// The line under an answer, and what unfolds below it.
    pub(in crate::chat) fn ran_row(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let tries = Self::ran_place(chat) == Some(at);
        let said = self.ran_line(chat, at, tries);
        if said.is_none() && !tries {
            return None;
        }
        let folder = chat.known.place().to_string();
        let of = (chat.known.id.clone(), at);
        let messages = chat.answered(at)?;
        let (all, last) = (commands(messages), Self::ran_tally(messages, &folder).mark());
        let own = self.parts.ran.command(&folder).filter(|_| tries).map(str::to_string);
        let open = self.parts.ran.open.contains(&of);
        let folds = said.is_some() && (!all.is_empty() || own.is_some());
        let head = said.map(|line| {
            let words = Words::from(&line);
            let head = div().flex().items_start().gap_2().mx(px(-4.)).px_1().child(sign()).child(words.draw());
            let plain = line.plain();
            if !folds {
                return head.id(("ran", at)).test_support().aria_label(plain).into_any_element();
            }
            let chevron = Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(rgb(DIM));
            let act = cx.listener(move |this, _: &ClickEvent, _, cx| {
                let open = &mut this.parts.ran.open;
                if !open.remove(&of) {
                    open.insert(of.clone());
                }
                this.scroller.update(cx, |s, cx| s.remeasure_items(at..at + 1, cx));
                cx.notify();
            });
            keyed(head.id(("ran", at))).test_support().aria_label(format!("{plain} {} the commands", if open { "Hide" } else { "Show" })).rounded(px(6.)).cursor_pointer().hover(|d| d.bg(rgb(HOVER))).child(div().flex_none().pt(px(3.)).child(chevron)).on_click(act).into_any_element()
        });
        let agent = Self::ran_whose(chat) == Whose::Agent;
        let list = (folds && open).then(|| {
            let hidden = all.len().saturating_sub(LISTED);
            let more = (hidden > 0).then(|| small().child(format!("{hidden} earlier {} under the steps above.", if hidden == 1 { "one is" } else { "ones are" })));
            let mark = |here: usize| (!agent && last == Some(here)).then(|| small().child("The last change to a file was here."));
            let count = all.len();
            let rows = all.into_iter().enumerate().skip(hidden).map(|(i, (command, state, bad, tail))| {
                let state = small().flex_none().when(bad, |d| d.text_color(rgb(BAD))).child(state);
                let command = mono().min_w_0().text_color(rgb(TEXT)).line_clamp(3).text_ellipsis().child(command);
                let head = if Room::now().icons() { col().gap(px(2.)).child(command).child(state) } else { div().flex().items_start().gap_3().child(command.flex_1()).child(state) };
                col().gap_1().children(mark(i)).child(head).children(screen(&tail))
            });
            let rows: Vec<_> = rows.collect();
            let own = own.map(|command| div().flex().flex_wrap().items_center().gap_x_2().gap_y_1().child(Words::default().add("Try it runs ").command(&brief(&command)).add(".").draw()).child(self.ran_change(("ran-change", at), &folder, cx)));
            col().pt_1().pl(px(22.)).gap(px(10.)).children(more).children(rows).children(mark(count).filter(|_| count > 0)).children(own)
        });
        let mut button = tries.then(|| self.ran_button(("try-it", at), &folder, !folds, cx)).flatten();
        // Without a line it goes with the buttons under what was tried.
        let again = if head.is_none() && self.parts.ran.tried(&folder).is_some_and(|t| !t.runs()) { button.take() } else { None };
        let block = tries.then(|| self.ran_try(&folder, true, again, cx)).flatten();
        Some(Self::ran_frame(head, button).children(list).children(block).into_any_element())
    }

    /// The line and the button beside it, or below it where there is little room.
    fn ran_frame(head: Option<AnyElement>, button: Option<AnyElement>) -> Div {
        let small = Room::now().icons();
        let button = button.map(|b| div().flex().flex_none().map(|d| if small && head.is_some() { d.pl(px(22.)) } else { d.mt(px(-3.)) }).child(b));
        let head = head.map(|h| div().min_w_0().when(!small, |d| d.flex_1()).child(h));
        let line = if small { col().gap_1() } else { div().flex().items_start().gap_2() };
        col().mt_1().gap_2().children((head.is_some() || button.is_some()).then(|| line.children(head).children(button)))
    }

    /// "Try it", or nothing while it runs: then its end and Stop are what matters. `alone` says that there is no list with
    /// "Change command" in it.
    fn ran_button(&self, id: impl Into<ElementId>, folder: &str, alone: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let last = self.parts.ran.tried(folder);
        if last.is_some_and(Try::runs) {
            return None;
        }
        let (off, command) = (self.ran_waits(folder), self.parts.ran.command(folder).map(omp::plain));
        let about = off.map(Into::into).or(command).unwrap_or_else(|| "Runs a command of yours in this folder".into());
        let of = folder.to_string();
        let act = cx.listener(move |this, _, window, cx| this.ran_press(&of, window, cx));
        let change = (alone && last.is_none() && self.parts.ran.command(folder).is_some()).then(|| self.ran_change("ran-change-alone", folder, cx));
        let button = button(id, "Try it").outline().disabled(off.is_some()).tooltip(about).on_click(act);
        Some(row().gap_1().child(button).children(change).into_any_element())
    }

    fn ran_change(&self, id: impl Into<ElementId>, folder: &str, cx: &mut Context<Self>) -> AnyElement {
        let of = folder.to_string();
        button(id, "Change command").ghost().on_click(cx.listener(move |this, _, window, cx| this.ran_ask(&of, window, cx))).into_any_element()
    }

    /// What the last try in a folder does, or how it ended. `quote` says that a message box is below it, and
    /// `again` is the button if it has no other place.
    fn ran_try(&self, folder: &str, quote: bool, again: Option<AnyElement>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.parts.ran.tried(folder)?;
        let (command, of) = (brief(&t.command), folder.to_string());
        let line = || div().flex().flex_wrap().items_center().gap_x_2().gap_y_1();
        let Some((code, took)) = t.ended else {
            let stop = button("ran-stop", "Stop").outline().on_click(cx.listener(move |this, _, _, cx| this.ran_stop(&of, cx)));
            let words = Words::default().add("Running ").command(&command).add(&format!(", {}", crate::helpers::told::time(t.began.elapsed())));
            let head = line().child(Spinner::new().small().color(rgb(LIGHT).into())).child(words.draw()).when(!t.stopped, |d| d.child(stop));
            return Some(col().gap_1().child(head).children(screen(&t.lines())).into_any_element());
        };
        if t.stopped {
            let words = Words::default().add("You stopped ").command(&command).add(".");
            return Some(line().child(words.draw()).children(again).child(self.ran_change("ran-change-last", folder, cx)).into_any_element());
        }
        let how = if code == Some(0) { How::Worked } else { How::Failed(code) };
        let state = ended(how, took);
        let words = Words::default().add("After that you ran ").command(&command).add(&format!(", at {}. It ", clock(t.at, now())));
        let words = match state.strip_prefix("failed") {
            Some(rest) => words.colored("failed", BAD).add(rest),
            None => words.add(&state),
        };
        let lines = t.lines();
        let quoted = format!("{command}: {state}\n{lines}");
        let quote = (quote && how.bad() && !lines.is_empty()).then(|| button("ran-quote", "Quote it").outline().tooltip("Puts these lines into your next message").on_click(cx.listener(move |this, _, window, cx| this.quote(quoted.clone(), window, cx))));
        Some(col().gap_1().child(words.add(".").draw()).children(screen(&lines)).child(row().gap_1().children(again).children(quote).child(self.ran_change("ran-change-last", folder, cx))).into_any_element())
    }

    /// The same for all that a swarm did, on its page.
    pub(super) fn ran_swarm(&self, s: &Squad, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.ran_swarm_line(s)?;
        let head = div().id("ran-swarm").test_support().aria_label(line.plain()).flex().items_start().gap_2().child(sign()).child(Words::from(&line).draw()).into_any_element();
        let button = self.ran_button("try-it-swarm", s.place(), true, cx);
        Some(Self::ran_frame(Some(head), button).max_w(px(780.)).children(self.ran_try(s.place(), false, None, cx)).into_any_element())
    }

    /// Opens the dialog for the command of a folder.
    pub(super) fn ran_ask(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.parts.ran.command(folder).unwrap_or_default().to_string();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("cargo test").default_value(old));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let _typing = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| if let InputEvent::PressEnter { .. } = event { this.ran_set(true, window, cx) });
        self.parts.ran.form = Some(Form { folder: folder.into(), input, _typing });
        cx.notify();
    }

    /// Keeps what is in the dialog, and runs it at once if `run` says so. Nothing in it takes the command away.
    fn ran_set(&mut self, run: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.parts.ran.form.take_if(|form| !run || !form.input.read(cx).value().trim().is_empty()) else { return };
        let command = form.input.read(cx).value().trim().to_string();
        let of = super::key(&form.folder);
        let all = &mut self.parts.ran.notes.now.folders;
        let given = !command.is_empty();
        if given { all.insert(of, command) } else { all.remove(&of) };
        if let Err(why) = self.parts.ran.save() {
            self.fail(why, window, cx);
        }
        self.ran_measure(false, cx);
        if run {
            self.ran_anew(&form.folder, window, cx);
        }
        cx.notify();
    }

    pub(super) fn ran_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.parts.ran.form.as_ref()?;
        let empty = form.input.read(cx).value().trim().is_empty();
        let field = Input::new(&form.input).font_family(MONO).aria_label("Command");
        let save = button("ran-save", "Save").outline().on_click(once(cx, |this, window, cx| this.ran_set(false, window, cx)));
        let run = button("ran-save-run", "Save and run").primary().disabled(empty).on_click(once(cx, |this, window, cx| this.ran_set(true, window, cx)));
        let foot = foot().flex_wrap().justify_end().child(self.cancel("Cancel", cx)).child(save).child(run);
        Some(self.modal(480., "What Try it runs", folder(&form.folder), body("ran-form").child(field).child(small().line_height(relative(1.5)).child(ABOUT)), foot, cx))
    }
}
