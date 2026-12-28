//! How the page looks.

use super::{Group, Row, lasted, now};
use crate::chat::Chat;
use crate::features;
use crate::history::ago;
use crate::look::*;
use crate::omp::{Ask, Mode};
use crate::settings::entry_line;
use crate::squad::{Phase, Squad, State};
use crate::Luma;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Textarea;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

const WIDTH: f32 = 860.;
/// Models to pick from below the page. The box of a chat has them all.
const MODELS: usize = 12;
/// Lines of a part that is over. More of them make the page slow, so they show when they are asked for.
const LATEST: usize = 50;

/// From the edge of a row to its words, or to the bar that marks it where there is no room for more.
fn indent() -> f32 {
    if Room::now().stacked() { 8. } else { 27. }
}

fn edge() -> f32 {
    if Room::now().tight() { 10. } else { 22. }
}

/// Whether a question can be read without scrolling in it, where it has this much room. `ask_card` measures the same way.
fn whole(ask: &Ask, wide: f32, cx: &App) -> bool {
    let most = ((Room::now().high - 240.) * 0.45).clamp(48., 260.);
    let mut wrap = cx.text_system().line_wrapper(font(MONO), px(12.));
    let lines: usize = ask.text.lines().map(|line| wrap.wrap_line(&[LineFragment::text(line)], px((wide - 70.).max(70.)), IndentAdjustment::NoIndent).count() + 1).sum();
    lines as f32 * 19. + 16. <= most
}

/// Quiet buttons, for a line of a list.
fn quiet(id: SharedString, label: impl Into<SharedString>) -> Button {
    button(id, label).ghost().text_color(rgb(SOFT))
}

/// For a button that is gone once it was clicked. The second half of a double click would hit the line that comes up in its
/// place, and without the focus the keys of the page would be dead.
fn once(cx: &mut Context<Luma>, act: impl Fn(&mut Luma, &mut Window, &mut Context<Luma>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, click: &ClickEvent, window, cx| {
        if click.click_count() < 2 {
            window.focus(&this.focus, cx);
            act(this, window, cx);
        }
    })
}

/// What a list under a button offers: how a line looks, whether it is the one in use, and what is set by it.
type Offer = (Box<dyn Fn() -> Div>, bool, Box<dyn Fn(&mut super::Work)>);

fn offers(id: &'static str, label: impl IntoElement, name: String, view: Entity<Luma>, all: impl Fn() -> Vec<Offer> + 'static) -> impl IntoElement {
    let label = row().gap(px(6.)).min_w_0().child(label).child(Icon::new(IconName::ChevronDown).xsmall().text_color(rgb(DIM)));
    Button::new(id).ghost().small().h(px(24.)).px_2().text_color(rgb(SOFT)).accessibility_label(name).child(label).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
        all().into_iter().fold(menu.scrollable(true).max_h(px(360.)), |menu, (draw, on, set)| {
            let view = view.clone();
            menu.item(PopupMenuItem::element(move |_, _| draw()).checked(on).on_click(move |_, _, cx| view.update(cx, |this, cx| {
                set(&mut this.parts.work);
                cx.notify();
            })))
        })
    })
}

impl Luma {
    pub(super) fn work_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (rows, w) = (self.rows(), &self.parts.work);
        let mut lines: Vec<AnyElement> = self.meanwhile_line(cx).into_iter().collect();
        let (before, mut drawn) = (w.drawn.take(), vec![]);
        for (group, name) in Group::ALL {
            let these: Vec<&Row> = rows.iter().filter(|r| r.group == group).collect();
            if these.is_empty() {
                continue;
            }
            lines.push(self.work_head(group, name, these.len(), cx));
            let most = if group.over() && !w.all { LATEST } else { these.len() };
            for row in these.iter().take(most) {
                let asks: Vec<Ask> = self.asks_of(row).into_iter().map(|(_, ask)| ask.clone()).collect();
                let wide = Room::now().page.min(WIDTH + 2. * edge()) - 2. * edge() - indent();
                drawn.push(self.drawn_row(lines.len(), row, asks.first(), asks.first().is_some_and(|ask| whole(ask, wide, cx)), &before));
                lines.push(self.list_line(row, &asks, wide, cx));
            }
            if these.len() > most {
                let more = quiet(format!("more-{name}").into(), format!("Show {} older", these.len() - most)).on_click(cx.listener(|this, _, window, cx| {
                    this.parts.work.all = true;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }));
                lines.push(row().flex_none().pl(px(18.)).py(px(6.)).child(more).into_any_element());
            }
        }
        w.drawn.replace(drawn);
        let list = if rows.is_empty() && lines.is_empty() {
            let words = col().max_w(px(420.)).gap_2().text_center().child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child("Nothing is running")).child(say("What works, waits for your answer or ended while you were away is listed here, whichever folder it is in."));
            div().flex_1().min_h_0().flex().items_center().justify_center().px_6().child(words).into_any_element()
        } else {
            let hint = (!Room::now().tight() && !rows.is_empty()).then(|| small().flex_none().pt(px(22.)).px(px(10.)).child("J and K go through the list, Enter opens, Y and N answer, S sets aside."));
            let list = col().id("work").flex_1().min_h_0().overflow_y_scroll().track_scroll(&w.scroll).px(px(edge())).pt(px(6.)).pb(px(16.));
            list.children(lines).children(hint).into_any_element()
        };
        col().size_full().child(list).child(self.new_box(cx)).into_any_element()
    }

    fn meanwhile_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, text) = self.parts.work.meanwhile.clone()?;
        let close = Button::new("work-back").ghost().xsmall().icon(IconName::Close).tooltip("Close").accessibility_label("Close").on_click(cx.listener(|this, _, _, cx| {
            this.parts.work.meanwhile = None;
            cx.notify();
        }));
        Some(row().flex_none().max_w(px(WIDTH)).mt(px(10.)).pl(px(12.)).pr(px(8.)).py(px(7.)).gap_2().rounded(px(8.)).bg(rgb(RAISED)).child(div().flex_1().min_w_0().child(text)).child(close).into_any_element())
    }

    fn work_head(&self, group: Group, name: &'static str, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let all = (group.ended() && n > 1).then(|| quiet(format!("seen-{name}").into(), "Mark all as seen").on_click(once(cx, move |this, window, cx| this.seen_all(group, window, cx))));
        let title = row().gap_2().child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(name)).child(div().text_color(rgb(DIM)).child(n.to_string()));
        row().flex_none().max_w(px(WIDTH)).min_h(px(24.)).pt(px(16.)).pb(px(4.)).pl(px(10.)).justify_between().child(title).children(all).into_any_element()
    }

    fn list_line(&self, r: &Row, asks: &[Ask], wide: f32, cx: &mut Context<Self>) -> AnyElement {
        let w = &self.parts.work;
        let (marked, open) = (w.marked.as_ref() == Some(&r.id), w.open.contains(&r.id));
        let time = if r.group.over() { ago(r.at) } else { lasted(now().saturating_sub(r.at)) };
        let about = small()
            .flex()
            .min_w_0()
            .gap(px(10.))
            .child(div().flex_none().max_w(relative(0.4)).truncate().child(folder(&r.project)))
            .children(r.swarm.then_some("Swarm").or_else(|| features::sheet(&r.of).filter(|_| r.own).map(|s| s.name)).map(|what| div().flex_none().child(what)))
            .child(div().flex_1().min_w_0().truncate().when(r.group == Group::Works, |d| d.text_color(rgb(SOFT))).when(r.group == Group::Failed, |d| d.text_color(rgb(BAD))).child(r.line.clone()));
        let title = row().min_w_0().gap_1().child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(r.title.clone())).when(r.swarm, |d| {
            d.child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(rgb(DIM)))
        });
        let (at, swarm) = (r.id.clone(), r.swarm);
        // The buttons stand beside it, for a click in them must not count here too.
        let words = keyed(row().id(SharedString::from(format!("work-{}", r.id))))
            .test_support()
            .aria_label(r.title.clone())
            .when(swarm, |d| d.aria_expanded(open))
            .flex_1()
            .min_w_0()
            .gap(px(10.))
            .min_h(px(44.))
            .px(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .child(dot(maker(&r.model)))
            .child(col().flex_1().min_w_0().child(title).child(about))
            .children((r.group != Group::Aside).then(|| small().flex_none().child(time)))
            .on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                if !swarm {
                    return this.open_work(&at, window, cx);
                }
                if !this.parts.work.open.remove(&at) {
                    this.parts.work.open.insert(at.clone());
                }
                // So that the keys of the page go on working.
                if !click.is_keyboard() {
                    window.focus(&this.focus, cx);
                }
                cx.notify();
            }));
        let head = row().pr(px(10.)).rounded(px(8.)).when(marked, |d| d.bg(rgb(HOVER))).hover(|d| d.bg(rgb(HOVER))).child(words).child(self.work_buttons(r, cx));
        let squad = self.board.find(&r.id);
        let who = squad.zip(asks.first()).and_then(|(s, ask)| Some((s, s.members().position(|m| m.chat == ask.chat)?)));
        let who = who.map(|(s, who)| small().pt(px(4.)).child(if who == 0 { "The lead asks".into() } else { format!("{} asks", s.member(who).map_or("", |m| &m.title)) }));
        let cards = (!asks.is_empty()).then(|| col().pl(px(indent())).pb(px(6.)).children(who).children(self.first_ask(asks, wide, cx)));
        let agents = squad.filter(|_| open).map(|s| col().pl(px(17.)).pb(px(6.)).children((0..=s.agents.len()).filter_map(|who| self.work_agent(s, who, cx)).collect::<Vec<_>>()));
        let bar = marked.then(|| div().absolute().left_0().top(px(2.)).bottom(px(2.)).w(px(2.)).rounded_full().bg(rgb(LIGHT)));
        col().flex_none().relative().max_w(px(WIDTH)).child(head).children(cards).children(agents).children(bar).into_any_element()
    }

    fn work_buttons(&self, r: &Row, cx: &mut Context<Self>) -> Div {
        let id = |what: &str| SharedString::from(format!("{what}-{}", r.id));
        // A hidden chat has no page of its own, so its feature's opens.
        let opens = (r.of.is_empty() || features::sheet(&r.of).is_some()).then(|| {
            let at = r.id.clone();
            quiet(id("open"), "Open").on_click(cx.listener(move |this, _, window, cx| this.open_work(&at, window, cx)))
        });
        let at = r.id.clone();
        // What becomes of a swarm that waits is said on its board.
        let waits = self.board.find(&r.id).is_some_and(|s| s.phase == Phase::Paused);
        let end = if r.group.over() {
            let mine = r.group == Group::Mine;
            let (tip, label) = if mine { ("Done with this", format!("Done with {}", r.title)) } else { ("Mark as seen", format!("Mark {} as seen", r.title)) };
            let seen = Button::new(id("seen")).ghost().small().icon(IconName::Check).tooltip(tip).accessibility_label(label);
            seen.on_click(once(cx, move |this, window, cx| if mine { this.later_done(&at, window, cx) } else { this.seen_work(&at, window, cx) }))
        } else if r.group == Group::Aside {
            quiet(id("back"), "Bring back").on_click(once(cx, move |this, window, cx| this.later_back(&at, window, cx)))
        } else {
            quiet(id("stop"), "Stop").on_click(once(cx, move |this, window, cx| this.stop_row(&at, window, cx)))
        };
        let at = r.id.clone();
        let aside = (r.of.is_empty() && !r.own && r.group != Group::Aside).then(|| {
            let icon = Icon::empty().path("clock.svg").size(px(14.));
            Button::new(id("later")).ghost().small().icon(icon).tooltip("Set aside").accessibility_label(format!("Set {} aside", r.title)).on_click(once(cx, move |this, window, cx| this.later_ask(&at, window, cx)))
        });
        row().flex_none().children(opens).children(aside).children((!waits && !r.own || r.group.over() || r.group == Group::Aside).then_some(end))
    }

    /// One of a swarm's agents, under it. A click opens its chat.
    fn work_agent(&self, s: &Squad, who: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (m, state) = (s.member(who)?, s.state(who)?);
        let chat = self.chats.iter().find(|c| !m.chat.is_empty() && c.known.id == m.chat);
        let refused = self.last_of(&m.chat).and_then(|m| m.refused.as_ref()).is_some_and(|r| r.sure);
        let (line, color) = match state {
            _ if chat.is_some_and(Chat::asking) => ("Needs your answer".into(), WAIT),
            _ if refused => ("Refused".into(), BAD),
            State::Running => (chat.map(|c| self.line_of(c)).unwrap_or_default(), SOFT),
            State::Waiting => ("Waiting".into(), DIM),
            State::Done => ("Done".into(), DIM),
            State::Failed => ("Failed".into(), BAD),
            State::Cancelled => ("Stopped".into(), DIM),
            State::Skipped => ("Skipped".into(), DIM),
        };
        let time = (m.started > 0).then(|| lasted(if m.ended > m.started { m.ended - m.started } else { now().saturating_sub(m.started) })).filter(|_| who > 0 || state != State::Waiting);
        let title = if who == 0 { "Lead".to_string() } else { m.title.clone() };
        let (place, begun) = (format!("{}/{who}", s.id), !m.chat.is_empty());
        let line = row()
            .id(SharedString::from(format!("work-agent-{place}")))
            .gap(px(10.))
            .min_h(px(28.))
            .px(px(10.))
            .rounded(px(6.))
            .when(!begun, |d| d.opacity(0.6))
            .child(dot(maker(&m.model)))
            .child(div().flex_none().max_w(relative(0.45)).truncate().child(title.clone()))
            .child(small().flex_1().min_w_0().truncate().text_color(rgb(color)).child(line))
            .children(time.map(|t| small().flex_none().child(t)));
        if !begun {
            return Some(line.into_any_element());
        }
        Some(keyed(line).test_support().aria_label(format!("Open {title}")).cursor_pointer().hover(|d| d.bg(rgb(HOVER))).on_click(cx.listener(move |this, _, window, cx| this.open_agent(&place, window, cx))).into_any_element())
    }

    /// The model the next chat gets.
    pub(super) fn new_model(&self) -> Option<String> {
        let models = self.new_models();
        self.parts.work.model.clone().filter(|m| models.contains(m)).or(models.into_iter().next())
    }

    /// The models to start with: the usual one, those of the latest chats, and one of each account.
    fn new_models(&self) -> Vec<String> {
        let snapshot = &self.state.snapshot;
        let there = snapshot.choices();
        let late = self.saved.chats.iter().map(|c| c.model.clone());
        let firsts = snapshot.accounts_by_use().into_iter().map(|a| format!("{}/{}", a.provider, a.first_model));
        let mut out: Vec<String> = vec![];
        for model in self.model_of(None).into_iter().chain(late).chain(firsts) {
            if out.len() < MODELS && there.contains(&model) && !out.contains(&model) {
                out.push(model);
            }
        }
        out
    }

    /// The box at the end of the page. What it starts shows up above it.
    fn new_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let w = &self.parts.work;
        let view = cx.entity();
        let (project, projects) = (self.new_folder(), self.saved.projects.clone());
        let name = project.as_deref().map(folder).unwrap_or_default();
        let folders = project.is_some().then(|| offers("new-folder", div().max_w(px(150.)).truncate().child(name.clone()), format!("Folder: {name}"), view.clone(), move || {
            projects.iter().map(|p| {
                let (shown, set) = (p.clone(), p.clone());
                let draw = move || col().max_w(px(380.)).child(folder(&shown)).child(small().truncate().child(shown.clone()));
                (Box::new(draw) as Box<dyn Fn() -> Div>, project.as_ref() == Some(p), Box::new(move |w: &mut super::Work| w.folder = Some(set.clone())) as Box<dyn Fn(&mut super::Work)>)
            }).collect()
        }));
        let pick = self.new_folder().is_none().then(|| button("pick-folder", "Open folder").ghost().on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx))));
        // The name alone would not tell that this costs extra, and a long one must not hide it.
        let mark = |model: &str| self.state.snapshot.mark(model);
        let models: Vec<_> = self.new_models().into_iter().map(|m| (mark(&m), m)).collect();
        let called = |model: &str| model.split_once('/').map_or(model, |m| m.1).to_string();
        let priced = |mark: &'static str| div().flex_none().ml(px(-3.)).child(mark.trim_start());
        let now = self.new_model();
        let model = now.clone().map(|now| {
            let (name, by, paid) = (called(&now), now.clone(), mark(&now));
            offers("new-model", row().min_w_0().gap(px(6.)).child(dot(maker(&by))).child(div().max_w(px(190.)).truncate().child(name.clone())).child(priced(paid)).children(crate::cyber::word(&by).map(tag)), format!("Model: {name}{paid}"), view.clone(), move || {
                models.iter().map(|(paid, model)| {
                    let (by, name, paid, set) = (model.clone(), called(model), *paid, model.clone());
                    let account = by.split('/').next().unwrap_or_default().to_string();
                    let draw = move || row().gap_2().max_w(px(380.)).child(dot(maker(&by))).child(div().min_w_0().truncate().child(name.clone())).child(priced(paid)).children(crate::cyber::badge(&by)).child(small().flex_none().child(account.clone()));
                    (Box::new(draw) as Box<dyn Fn() -> Div>, *model == now, Box::new(move |w: &mut super::Work| w.model = Some(set.clone())) as Box<dyn Fn(&mut super::Work)>)
                }).collect()
            })
        });
        let missing = now.is_none().then(|| small().px_2().child(self.no_model()));
        let mode = w.mode;
        let modes = offers("new-mode", div().when(mode == Mode::Full, |d| d.text_color(rgb(WAIT))).child(mode.name()), format!("Access: {}", mode.name()), view, move || {
            Mode::ALL.into_iter().map(|m| {
                let draw = move || col().w(px(300.)).py_1().child(m.name()).child(small().child(m.about()));
                (Box::new(draw) as Box<dyn Fn() -> Div>, m == mode, Box::new(move |w: &mut super::Work| w.mode = m) as Box<dyn Fn(&mut super::Work)>)
            }).collect()
        });
        let ready = now.is_some() && self.new_folder().is_some() && !w.text.read(cx).value().trim().is_empty();
        let start = button("new-start", "Start").primary().disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.start_new(window, cx)));
        let choices = row().flex_1().min_w_0().flex_wrap().gap_1().children(folders).children(pick).children(model).child(modes).children(missing);
        let inside = col()
            .w_full()
            .max_w(px(WIDTH))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(EDGE))
            .bg(rgb(RAISED))
            .p_2()
            .child(Textarea::new(&w.text).appearance(false))
            .child(row().items_end().gap_1().pt_1().child(choices).child(start));
        div().flex_none().px(px(edge())).pt(px(10.)).pb(px(if Room::now().tight() { 10. } else { 16. })).child(inside).into_any_element()
    }

    /// A line for the part of Settings that is about notices.
    pub(super) fn notice_text(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let on = Switch::new("notice-text").checked(self.parts.work.shows_text()).on_click(cx.listener(|this, on: &bool, window, cx| {
            this.parts.work.kept.now.show_text = *on;
            this.keep_work(window, cx);
        }));
        Some(entry_line("Show what is asked in the notice", "The notice then has the question in it, and a short command can be allowed or denied right there. Anyone who sees your screen can read it.", on).into_any_element())
    }
}
