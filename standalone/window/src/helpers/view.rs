//! How helpers, commands and programs left running look: a line each above the message box, and one of them from near.

use super::told::{self, Command, Helper, Part, State};
use super::{ENDED, What};
use crate::Luma;
use crate::dialog::{body, foot};
use crate::look::*;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::time::Instant;

type Act = fn(&mut Luma, &What, &mut Window, &mut Context<Luma>);

pub(super) fn short(model: &str) -> String {
    model.rsplit('/').next().unwrap_or_default().to_string()
}

fn text(words: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(words.into())
}

/// The maker's, once the model is known.
pub(super) fn color(h: &Helper) -> u32 {
    if h.model.is_empty() { DIM } else { maker(&h.model) }
}

/// The color of how it went, where that is worth a look.
fn tone(h: &Helper) -> u32 {
    match h.state {
        _ if h.blocked() => WAIT,
        State::Failed => BAD,
        _ => SOFT,
    }
}

pub(super) fn sign(h: &Helper) -> AnyElement {
    match h.state {
        State::Works => dot(color(h)).into_any_element(),
        State::Done if !h.blocked() => Icon::new(IconName::Check).xsmall().text_color(rgb(GOOD)).into_any_element(),
        _ => Icon::new(IconName::Close).xsmall().text_color(rgb(tone(h))).into_any_element(),
    }
}

fn terminal() -> AnyElement {
    Icon::empty().path("icons/square-terminal.svg").small().text_color(rgb(SOFT)).into_any_element()
}

/// What a program wrote, as it stands in a terminal.
fn screen(lines: impl IntoIterator<Item = Div>) -> Div {
    col().flex_none().w_full().px_2().py_1().rounded(px(6.)).bg(rgb(INSET)).children(lines.into_iter().map(|l| l.min_h(px(16.)).text_color(rgb(SOFT))))
}

impl Luma {
    pub(super) fn helpers_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        self.parts.helpers.drawn.set(Some(Instant::now()));
        let mut lines = vec![];
        if let Some(team) = self.parts.helpers.teams.get(&chat.known.id) {
            lines.extend(team.line().filter(|_| chat.running()).map(|words| self.crew_line(words, cx)));
            let long: Vec<_> = team.commands.iter().filter(|c| c.long()).collect();
            // Several of them share the room, so that each is in sight.
            let room = if Room::now().high < 620. { 3 } else { 6 };
            let most = (room / long.len().max(1)).max(1);
            lines.extend(long.into_iter().map(|c| self.command_lines(c, most, team.kills, cx)));
        }
        lines.extend(self.parts.helpers.left.iter().filter(|u| u.folder == chat.known.place()).map(|u| {
            let (what, words) = (What::Unit(u.clone(), true, String::new()), format!("Still running: {}", u.name()));
            self.works_line(format!("unit-{}", u.id), words.clone(), what, terminal(), vec![text(words).into_any_element()], u.took(), true, cx)
        }));
        (!lines.is_empty()).then(|| col().w_full().children(lines).into_any_element())
    }

    /// A line that opens what it is about, and a button that stops only that.
    #[allow(clippy::too_many_arguments)]
    fn works_line(&self, id: String, label: String, what: What, sign: AnyElement, words: Vec<AnyElement>, took: String, stops: bool, cx: &mut Context<Self>) -> AnyElement {
        let (near, name) = (what.clone(), label.clone());
        let open = keyed(row().id(SharedString::from(id.clone())))
            .test_support()
            .aria_label(label)
            .flex_1()
            .min_w_0()
            .h_full()
            .ml(px(-5.))
            .px(px(5.))
            .gap_2()
            .rounded(px(5.))
            .cursor_pointer()
            .child(row().flex_none().w(px(16.)).justify_center().child(sign))
            .children(words)
            .child(small().flex_none().min_w(px(38.)).text_right().child(took))
            .on_click(cx.listener(move |this, _, window, cx| this.open_look(near.clone(), window, cx)));
        let stop = stops.then(|| stop_sign(format!("stop-{id}"), format!("Stop {name}")).on_click(cx.listener(move |this, _, window, cx| this.stop_what(&what, window, cx))));
        // The times stand under each other, whether something can be stopped or not.
        row().w_full().h(px(28.)).gap(px(1.)).child(open).child(row().flex_none().w(px(24.)).children(stop)).into_any_element()
    }

    /// Leads to the helpers under the answer, with what they say.
    fn crew_line(&self, words: String, cx: &mut Context<Self>) -> AnyElement {
        keyed(row().id("helpers-go"))
            .test_support()
            .aria_label(words.clone())
            .w_full()
            .h(px(28.))
            .gap_2()
            .rounded(px(5.))
            .cursor_pointer()
            .child(row().flex_none().w(px(16.)).justify_center().child(Icon::empty().path("icons/waypoints.svg").xsmall().text_color(rgb(SOFT))))
            .child(text(words))
            .child(small().flex_none().child("Show what they say"))
            .on_click(cx.listener(|this, _, _, cx| this.scroller.update(cx, |s, cx| s.scroll_to_end(cx))))
            .into_any_element()
    }

    fn command_lines(&self, c: &Command, most: usize, kills: bool, cx: &mut Context<Self>) -> AnyElement {
        let last = told::last(&c.said, most);
        let head = self.works_line(format!("command-{}", c.call), c.name(), What::Command(c.clone(), true), terminal(), vec![text(c.name()).into_any_element()], c.took(), kills && c.job.is_some(), cx);
        let said = (!last.is_empty()).then(|| div().w_full().pl(px(24.)).pr(px(28.)).pb_1().child(screen(last.into_iter().map(|l| mono().truncate().child(l.to_string())))));
        col().w_full().child(head).children(said).into_any_element()
    }

    pub(super) fn stop_what(&mut self, what: &What, window: &mut Window, cx: &mut Context<Self>) {
        if told::twice(&mut self.parts.helpers.stopped, Instant::now()) {
            return;
        }
        let chat = self.parts.helpers.look.as_ref().map_or(&self.current, |l| &l.chat).clone();
        match what {
            What::Helper(h) => self.stop_helper(&chat, &h.id),
            What::Command(c, _) => {
                if let Err(why) = self.stop_command(&chat, &c.call) {
                    self.say(why, window, cx);
                }
            }
            What::Unit(unit, ..) => self.stop_left(unit.clone(), cx),
        }
        cx.notify();
    }

    /// One of them from near: what it said and did, and a way to tell it something.
    pub(super) fn helpers_look(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = self.parts.helpers.look.as_ref()?;
        let works = look.works();
        let page = body("look-text").track_scroll(&look.scroll).test_support();
        let kills = self.parts.helpers.teams.get(&look.chat).is_some_and(|t| t.kills);
        let view = cx.weak_entity();
        let open = move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
        };
        let (title, about, page, how, stops) = match &look.what {
            What::Helper(h) => {
                let strict = self.strict(&look.chat);
                let parts = look.parts.iter().enumerate().map(|(i, p)| part(&h.id, i, p, strict, open.clone()));
                let head = row().gap_2().child(div().flex_1().min_w_0().truncate().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(color(h))).child(format!("{}{}", short(&h.model), self.state.snapshot.mark(&h.model))));
                let head = head.child(small().flex_none().child([h.count(), h.took()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")));
                let now = works.then(|| row().gap_2().text_size(px(12.5)).text_color(rgb(DIM)).child(Spinner::new().small().color(rgb(color(h)).into())).child(div().min_w_0().truncate().child(h.line())));
                (h.name(), h.task.clone(), page.gap_2().child(head).children(parts).children(now), (h.line(), tone(h)), works)
            }
            What::Command(c, runs) => (c.name(), String::new(), page.children(whole(&c.text)).child(output(&c.said)), (runs_for(*runs, c.took()), SOFT), kills && c.job.is_some() && *runs),
            What::Unit(u, runs, said) => (u.name(), String::new(), page.children(whole(&u.text)).child(output(said)), (runs_for(*runs, u.took()), SOFT), *runs),
        };
        let stop = stops.then(|| {
            let (what, act): (What, Act) = (look.what.clone(), Self::stop_what);
            button("look-stop", "Stop").outline().on_click(cx.listener(move |this, _, window, cx| act(this, &what, window, cx)))
        });
        let tells = works && matches!(look.what, What::Helper(_));
        let left = if tells { div().flex_1().min_w_0().child(Input::new(&self.parts.helpers.tell).bg(rgb(INSET))) } else { text(how.0).text_color(rgb(how.1)) };
        let tell = tells.then(|| button("tell", "Tell it").primary().on_click(cx.listener(|this, _, _, cx| this.tell_helper(cx))));
        let close = (!tells).then(|| self.cancel("Close", cx));
        let note = (!look.note.0.is_empty() && (tells || look.note.0 == ENDED)).then(|| small().text_color(rgb(if look.note.1 { WAIT } else { DIM })).child(look.note.0.clone()));
        let foot = foot().child(col().w_full().gap_2().children(note).child(row().w_full().gap(px(10.)).child(left).children(tell).children(stop).children(close)));
        Some(self.modal(640., title, about, page, foot, cx))
    }
}

fn runs_for(runs: bool, took: String) -> String {
    if runs { format!("Running for {took}") } else { "Ended".into() }
}

pub(super) fn stop_sign(id: String, label: String) -> Button {
    Button::new(SharedString::from(id)).ghost().small().tooltip("Stop only this").accessibility_label(label).child(div().size(px(8.)).rounded(px(1.5)).bg(rgb(SOFT)))
}

/// All of a command, if the head of the dialog has no room for it.
fn whole(text: &str) -> Option<Div> {
    (text.contains('\n') || text.chars().count() > 45).then(|| mono().flex_none().w_full().text_color(rgb(TEXT)).children(text.lines().map(|l| div().min_h(px(16.)).child(l.to_string()))))
}

fn output(said: &str) -> Div {
    if said.is_empty() { say("It wrote nothing so far.") } else { screen(said.lines().map(|l| mono().child(l.to_string()))) }
}

pub(super) fn part(id: &str, at: usize, part: &Part, strict: bool, open: impl Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + Send + Sync + 'static) -> AnyElement {
    match part {
        Part::Told(words) => row().w_full().justify_end().child(div().min_w_0().max_w(px(440.)).px_3().py(px(6.)).rounded(px(10.)).bg(rgb(HOVER)).child(words.clone())).into_any_element(),
        Part::Said(words) => TextView::markdown(SharedString::from(format!("look-{id}-{at}")), words.clone()).selectable(true).on_link_click(open).into_any_element(),
        Part::Thought(words) => div().pl_2().border_l_2().border_color(rgb(LINE)).text_color(rgb(DIM)).italic().children(words.lines().map(|l| div().min_h(px(8.)).child(l.to_string()))).into_any_element(),
        Part::Wrong(why) => div().text_color(rgb(BAD)).child(why.clone()).into_any_element(),
        Part::Step(_, title, how) => {
            let refused = strict && *how == Some(false) && !told::looks(title.split(' ').next().unwrap_or_default());
            let sign = match how {
                None => dot(DIM).into_any_element(),
                Some(true) => Icon::new(IconName::Check).xsmall().text_color(rgb(DIM)).into_any_element(),
                Some(false) => Icon::new(IconName::Close).xsmall().text_color(rgb(if refused { WAIT } else { BAD })).into_any_element(),
            };
            let words = mono().min_w_0().truncate().child(title.clone());
            row().w_full().gap_2().child(row().flex_none().w(px(16.)).justify_center().child(sign)).child(words).children(refused.then(|| small().flex_none().text_color(rgb(WAIT)).child("Was not allowed"))).into_any_element()
        }
    }
}
