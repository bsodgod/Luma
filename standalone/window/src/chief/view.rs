//! How a chief looks: the sign in its box, and the list of what it started, beside its chat or above it.

use super::{CHIEF, State, Work, latest, rights, spent, told, tokens};
use crate::Luma;
use crate::board::now;
use crate::chat::{Chat, End};
use crate::look::*;
use crate::omp::Mode;
use crate::squad::Squad;
use crate::work::{lasted, tally};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// A page of this width has room for the list beside the chat.
const ROOM: f32 = 960.;
const WIDE: f32 = 264.;
/// How high a row is.
const HIGH: f32 = 46.;

/// Nothing was written in it yet.
pub(super) fn fresh(chat: &Chat) -> bool {
    let k = &chat.known;
    chat.messages.is_empty() && !chat.loading() && k.title.is_empty() && k.swarm.is_empty() && !k.hidden && [CHIEF, ""].contains(&k.origin.as_str())
}

fn line(words: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(words.into())
}

/// How one of them stands, in a few words, and the color of that where it is worth a look.
struct Now {
    model: String,
    words: String,
    tone: u32,
    works: bool,
}

/// What stands over the list: how many wait for the person, and how the others are.
struct Head {
    asks: Option<String>,
    rest: String,
}

impl Head {
    fn words(&self) -> String {
        self.asks.iter().chain([&self.rest]).filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join(", ")
    }

    /// In one line, or `whole` in as many as it takes.
    fn line(self, whole: bool) -> Div {
        let rest = div().min_w_0().child(self.rest);
        small().flex().gap_x_2().when(whole, |d| d.flex_wrap()).children(self.asks.map(|asks| div().flex_none().text_color(rgb(WAIT)).child(asks))).child(if whole { rest } else { rest.truncate() })
    }
}

impl Luma {
    fn chief_beside_wide(&self) -> f32 {
        if self.beside_wide() > 0. { self.beside_wide() } else { Room::now().page }
    }

    pub(super) fn chief_switch(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat().filter(|c| fresh(c))?;
        let on = chat.known.origin == CHIEF;
        let turn = Button::new("chief").small().icon(Icon::empty().path("icons/workflow.svg")).tooltip(if on { "A usual chat" } else { "Chief: a chat that starts others and brings you their results" });
        let turn = turn.accessibility_label("Chief").on_click(cx.listener(move |this, _, window, cx| {
            this.chief_turn(!on, cx);
            this.input.update(cx, |input, cx| input.focus(window, cx));
        }));
        Some(if on { turn.outline().label("Chief") } else { turn.ghost() }.into_any_element())
    }

    fn chief_stands(&self, w: &Work) -> Now {
        let squad = self.board.find(&w.id);
        let chat = self.chats.iter().find(|c| c.known.id == w.id);
        let model = squad.map(|s| s.lead.model.clone()).or(chat.map(|c| c.known.model.clone())).unwrap_or(w.model.clone());
        let (words, tone) = match w.state {
            _ if self.chief_asks_person(&w.id) => ("Needs your answer".to_string(), WAIT),
            State::Working => (squad.map(tally).or(chat.map(|c| self.line_of(c))).filter(|l| !l.is_empty()).unwrap_or("Starting".into()), SOFT),
            State::Done if w.partly => ("Done, maybe refused in part".into(), DIM),
            State::Done => ("Done".into(), DIM),
            State::Failed => ("Failed".into(), BAD),
            State::Refused => ("Refused".into(), BAD),
            State::Stopped => ("Stopped".into(), DIM),
        };
        Now { model, words, tone, works: w.works() }
    }

    /// One of them. `stops` says that there is a button beside some, so that the times stand under each other.
    fn chief_row(&self, w: &Work, stops: bool, cx: &mut Context<Self>) -> AnyElement {
        let (at, stands, there) = (w.id.clone(), self.chief_stands(w), self.chief_name(&w.id).is_some());
        // One that Luma was closed over ended at no known time.
        let took = Some(if stands.works { now() } else { w.ended }).filter(|end| *end >= w.at).map(|end| lasted(end - w.at));
        let elsewhere = self.chat().is_some_and(|c| c.known.project != w.folder).then(|| div().flex_none().max_w(relative(0.45)).truncate().child(folder(&w.folder)));
        let about = small().flex().min_w_0().gap_2().children(elsewhere).child(div().flex_1().min_w_0().truncate().text_color(rgb(stands.tone)).child(stands.words.clone()));
        let words = row()
            .id(SharedString::from(format!("chief-work-{}", w.id)))
            .test_support()
            .aria_label(format!("{}: {}", w.title, stands.words))
            .flex_1()
            .min_w_0()
            .gap(px(10.))
            .h(px(HIGH))
            .px(px(10.))
            .rounded(px(8.))
            .child(dot(maker(&stands.model)))
            .child(col().flex_1().min_w_0().child(row().min_w_0().gap_2().child(line(w.title.clone()).font_weight(FontWeight::MEDIUM)).children(took.map(|took| small().flex_none().child(took)))).child(about));
        let words = if there {
            keyed(words).cursor_pointer().hover(|d| d.bg(rgb(HOVER))).on_click(cx.listener(move |this, _, window, cx| this.open_work(&at, window, cx))).into_any_element()
        } else {
            words.opacity(0.6).into_any_element()
        };
        let id = w.id.clone();
        let stop = stands.works.then(|| {
            let sign = Button::new(SharedString::from(format!("chief-stop-{id}"))).ghost().small().tooltip("Stop only this").accessibility_label(format!("Stop {}", w.title)).child(div().size(px(8.)).rounded(px(1.5)).bg(rgb(SOFT)));
            sign.on_click(cx.listener(move |this, _, window, cx| this.chief_stop(&id, window, cx)))
        });
        row().w_full().h(px(HIGH)).gap(px(1.)).child(words).children(stops.then(|| row().flex_none().w(px(24.)).children(stop))).into_any_element()
    }

    /// How it stands with what the chat on screen started.
    fn chief_head(&self) -> Option<Head> {
        let all = self.parts.chief.started(&self.current);
        if all.is_empty() {
            return None;
        }
        let live = |w: &&Work| w.works();
        let now: u64 = all.iter().filter(live).filter_map(|w| self.last_of(&w.id).filter(|m| m.end == End::Running).map(tokens)).sum();
        let squads: u64 = all.iter().filter(live).filter_map(|w| self.board.find(&w.id)).flat_map(Squad::members).map(|m| m.tokens.0 + m.tokens.1 + m.tokens.2).sum();
        let asks = all.iter().filter(live).filter(|w| self.chief_asks_person(&w.id)).count();
        Some(Head { asks: (asks > 0).then(|| if asks == 1 { "1 needs your answer".into() } else { format!("{asks} need your answer") }), rest: told::tally(all, asks, all.iter().map(|w| w.tokens).sum::<u64>() + now + squads) })
    }

    /// What the chat on screen started. There can be hundreds, so only those in sight are drawn.
    fn chief_rows(&self, cx: &mut Context<Self>) -> UniformList {
        let count = self.parts.chief.started(&self.current).len();
        uniform_list("chief-list", count, cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
            let all = latest(this.parts.chief.started(&this.current));
            let stops = all.iter().any(|w| w.works());
            all.get(range).into_iter().flatten().map(|w| this.chief_row(w, stops, cx)).collect::<Vec<_>>()
        }))
        .min_h_0()
        .px(px(8.))
    }

    pub(super) fn chief_column(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.chief_beside_wide() < ROOM {
            return None;
        }
        let head = self.chief_head()?.line(true).flex_none().px(px(18.)).pt(px(14.)).pb(px(6.));
        Some(col().flex_none().w(px(WIDE)).h_full().border_l_1().border_color(rgb(LINE)).child(head).child(self.chief_rows(cx).flex_1()).into_any_element())
    }

    /// Above a chat that a chief started: whose it is, and the way to it. And above a chief its list, where there is no
    /// room beside it.
    pub(super) fn chief_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = || row().flex_none().w_full().px(px(22.)).border_b_1().border_color(rgb(LINE));
        if let Some((from, _)) = self.parts.chief.of(&self.current) {
            return Some(bar().py_2().child(self.chief_from(from, cx)?).into_any_element());
        }
        if self.chief_beside_wide() >= ROOM {
            return None;
        }
        let (head, open) = (self.chief_head()?, self.parts.chief.unfolded);
        let fold = keyed(row().id("chief-fold")).test_support().aria_label(head.words()).aria_expanded(open).w_full().h(px(34.)).px(px(22.)).gap_2().cursor_pointer().hover(|d| d.bg(rgb(RAISED)));
        let fold = fold.child(head.line(false).flex_1().min_w_0()).child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(rgb(DIM)));
        let fold = fold.on_click(cx.listener(|this, _, _, cx| {
            this.parts.chief.unfolded = !this.parts.chief.unfolded;
            cx.notify();
        }));
        let high = self.parts.chief.started(&self.current).len() as f32 * HIGH;
        let list = open.then(|| self.chief_rows(cx).w_full().h(px(high.min((Room::now().high * 0.4).max(100.)))).mb_2());
        Some(col().flex_none().w_full().border_b_1().border_color(rgb(LINE)).child(fold).children(list).into_any_element())
    }

    /// "Started by Tidy up both folders", and the way there.
    fn chief_from(&self, chief: &str, cx: &mut Context<Self>) -> Option<Div> {
        let (id, title) = (chief.to_string(), self.chief_known(chief)?.title.clone());
        let open = button("chief-open", "Open").ghost().accessibility_label("Open the chat that started this").on_click(cx.listener(move |this, _, window, cx| this.open_work(&id, window, cx)));
        Some(row().w_full().gap_3().child(small().flex_none().child("Started by")).child(line(title)).child(open))
    }

    pub(super) fn chief_of_swarm(&self, squad: &Squad, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (chief, _) = self.parts.chief.of(&squad.id)?;
        Some(self.chief_from(chief, cx)?.into_any_element())
    }

    /// Above the box of a new chief: what it can do. And of one at rest: what it left at work when it was stopped, and
    /// results that nothing brings it by itself.
    pub(super) fn chief_lines(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(new) = self.chat().filter(|c| c.known.origin == CHIEF && fresh(c)) {
            let asks = if new.known.mode == Mode::Full { "With full access it asks you first only in a new folder." } else { "It asks you before each one." };
            return Some(small().w_full().py_1().child(format!("A chief starts other chats in your folders and brings you their results. {asks}")).into_any_element());
        }
        let chat = self.chat().filter(|c| c.known.origin == CHIEF && !c.running() && !c.loading() && !c.messages.is_empty())?;
        let id = chat.known.id.clone();
        if self.chief_gets_results(&id) {
            return None;
        }
        let full = spent(&self.state.snapshot, &chat.known.model, now()).is_some();
        let (works, new) = (self.parts.chief.started(&id).iter().filter(|w| w.works()).count(), self.chief_news_for(&id).iter().filter(|w| w.state != State::Stopped).count());
        let (stops, brings) = (id.clone(), id);
        let strip = |words: String| row().w_full().min_h(px(28.)).gap_2().child(line(words));
        let works = (works > 0).then(|| {
            strip(if works == 1 { "One that it started is still at work".into() } else { format!("{works} that it started are still at work") }).child(button("chief-stop-all", if works == 1 { "Stop it too" } else { "Stop them too" }).ghost().on_click(cx.listener(move |this, _, window, cx| {
                let all: Vec<_> = this.parts.chief.started(&stops).iter().filter(|w| w.works()).map(|w| w.id.clone()).collect();
                all.iter().for_each(|id| this.chief_stop(id, window, cx));
            })))
        });
        let new = (new > 0).then(|| {
            let words = if new == 1 { "One result waits".to_string() } else { format!("{new} results wait") };
            strip(if full { format!("{words}, because {} % of the plan is used", rights::PLAN) } else { format!("{words} for the chief") }).child(button("chief-bring", "Hand over").ghost().tooltip("The chief gets them and answers").on_click(cx.listener(move |this, _, window, cx| {
                let new = this.chief_news_for(&brings);
                this.chief_bring(&brings, &new, window, cx);
            })))
        });
        (works.is_some() || new.is_some()).then(|| col().w_full().children(works).children(new).into_any_element())
    }
}
