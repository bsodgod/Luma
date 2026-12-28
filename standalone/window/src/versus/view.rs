//! The answers side by side, and the list of earlier questions.

use super::told::{called, lasted, letter};
use super::{Brief, Col, Group, ID, LISTED};
use crate::Luma;
use crate::chat::Message;
use crate::check::{keyed_link, name};
use crate::history::ago;
use crate::look::*;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Icon, IconName, Selectable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// The least a column needs to be read.
const LEAST: f32 = 230.;
/// Letters of a question that show before it is unfolded.
const LONG: usize = 260;

/// Whether this many answers fit side by side. If not, one shows at a time, behind tabs.
fn beside(window: f32, page: f32, count: usize) -> bool {
    window >= 900. && page / count.max(1) as f32 >= LEAST
}

/// The color of an answer's maker. Without names all of them look the same.
fn color(g: &Group, c: &Col) -> u32 {
    if g.secret { DIM } else { maker(&c.model) }
}

/// What stands under an answer's name: how long it took and what it used.
fn facts(c: &Col) -> String {
    let used = (c.input + c.output > 0).then(|| format!("{} in, {} out", count(c.input), count(c.output)));
    [(c.ms > 0).then(|| lasted(c.ms)), used].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Why an answer cannot be chosen, and the color of that.
fn state(c: &Col) -> Option<(String, u32)> {
    let why = |or: &str| if c.why.is_empty() { or.to_string() } else { c.why.clone() };
    match c.status.as_str() {
        _ if c.gone => Some((why("This answer is not in the history any more."), if c.why.is_empty() { DIM } else { BAD })),
        "failed" => Some((why("There is no answer."), BAD)),
        "stopped" => Some(("Stopped.".into(), DIM)),
        "done" if !c.stands && !c.refused => Some(("It ended without an answer.".into(), DIM)),
        _ => None,
    }
}

impl Luma {
    pub(super) fn versus_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.parts.versus;
        match &v.open {
            Some(g) => self.versus_group(g, cx),
            // It is on its way.
            None if !v.at.is_empty() => div().into_any_element(),
            None => self.versus_earlier(cx),
        }
    }

    pub(super) fn versus_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = &self.parts.versus;
        let stop = v.works(&v.at).then(|| button("versus-stop", "Stop all").outline().on_click(cx.listener(|this, _, window, cx| this.versus_stop(window, cx))));
        let earlier = (!v.at.is_empty()).then(|| button("versus-earlier", "Earlier questions").ghost().on_click(cx.listener(|this, _, window, cx| this.versus_open("", window, cx))));
        let new = v.at.is_empty().then(|| button("versus-new", "Ask several…").outline().on_click(cx.listener(|this, _, window, cx| this.versus_ask(window, cx))));
        Some(row().gap(px(6.)).children(earlier).children(stop).children(new).into_any_element())
    }

    fn versus_group(&self, g: &Group, cx: &mut Context<Self>) -> AnyElement {
        let (v, room) = (&self.parts.versus, Room::now());
        let judging = v.judging.iter().find(|j| j.0 == g.grp).map(|j| j.2.as_str());
        let (sides, compares) = (beside(room.window, room.page, g.cols.len()), judging.is_some() || g.judge.is_some());
        // The one who compares them calls them by letters, also when their names show.
        let lettered = compares && !g.secret;
        let long = g.question.chars().count() > LONG || g.question.lines().count() > 2;
        let words = div().min_w_0().text_size(px(14.)).child(g.question.clone());
        let words = if v.unfolded { div().id("versus-question").max_h(px(180.)).overflow_y_scroll().child(words).into_any_element() } else { words.line_clamp(2).text_ellipsis().into_any_element() };
        let fold = long.then(|| button("versus-unfold", if v.unfolded { "Less" } else { "All of it" }).ghost().on_click(cx.listener(|this, _, _, cx| {
            this.parts.versus.unfolded = !this.parts.versus.unfolded;
            cx.notify();
        })));
        let head = row().flex_none().items_start().gap_2().pb(px(if room.tight() { 8. } else { 12. })).child(div().flex_1().min_w_0().child(words)).children(fold);
        let frame = || div().flex().flex_1().min_h_0().overflow_hidden().rounded(px(9.)).border_1().border_color(rgb(LINE));
        let page = studio().child(head);
        if sides {
            let all = g.cols.iter().enumerate().map(|(i, c)| self.versus_col(g, c, lettered, true, cx).flex_1().when(i > 0, |d| d.border_l_1().border_color(rgb(LINE)))).collect::<Vec<_>>();
            let said = compares.then(|| self.versus_said(g, judging, true, cx));
            return page.child(frame().children(all)).children(said).child(self.versus_bar(g, cx)).into_any_element();
        }
        let tab = v.tab.min(g.cols.len() - usize::from(!compares));
        let tabs = g.cols.iter().map(|c| {
            let (on, place) = (tab == c.place, c.place);
            let label = called(g, place);
            let done = g.vote.as_ref().is_some_and(|v| v.best == c.model && !c.model.is_empty());
            let sign = if done { Icon::new(IconName::Check).xsmall().text_color(rgb(GOOD)).into_any_element() } else if self.versus_waits(g, c) { Spinner::new().xsmall().color(rgb(color(g, c)).into()).into_any_element() } else { dot(color(g, c)).into_any_element() };
            keyed(entry(SharedString::from(format!("versus-tab-{place}")), false)).aria_label(label.clone()).flex_shrink_1().min_w_0().max_w(px(190.)).when(on, |d| d.bg(rgb(HOVER))).child(row().min_w_0().gap(px(6.)).children(lettered.then(|| div().flex_none().text_color(rgb(DIM)).child(letter(place)))).child(sign).child(div().min_w_0().truncate().text_color(rgb(if on { TEXT } else { DIM })).child(label))).on_click(cx.listener(move |this, _, _, cx| {
                this.parts.versus.tab = place;
                cx.notify();
            }))
        });
        let last = g.cols.len();
        let more = compares.then(|| keyed(entry("versus-tab-said", false)).aria_label("Differences").flex_none().when(tab == last, |d| d.bg(rgb(HOVER))).child(div().text_color(rgb(if tab == last { TEXT } else { DIM })).child("Differences")).on_click(cx.listener(move |this, _, _, cx| {
            this.parts.versus.tab = last;
            cx.notify();
        })));
        let tabs = row().flex_none().min_w_0().gap(px(2.)).p(px(4.)).border_b_1().border_color(rgb(LINE)).bg(rgb(RAIL)).children(tabs).children(more);
        let one = match g.cols.get(tab) {
            Some(c) => self.versus_col(g, c, lettered, false, cx).w_full().flex_1(),
            None => self.versus_said(g, judging, false, cx),
        };
        page.child(frame().flex_col().child(tabs).child(one)).child(self.versus_bar(g, cx)).into_any_element()
    }

    /// The answer is still being written.
    fn versus_waits(&self, g: &Group, c: &Col) -> bool {
        self.parts.versus.live(&g.grp).is_some_and(|l| l.waits.contains(&c.chat))
    }

    /// One answer. Until it is there, it comes from its chat.
    fn versus_col(&self, g: &Group, c: &Col, lettered: bool, sides: bool, cx: &mut Context<Self>) -> Div {
        let (place, title) = (c.place, called(g, c.place));
        let live = self.chats.iter().find(|chat| chat.known.id == c.chat).filter(|_| self.versus_waits(g, c));
        let m: Option<&Message> = live.and_then(|chat| chat.messages.last());
        let best = g.vote.as_ref().is_some_and(|v| v.verdict == "best" && v.best == c.model);
        let mark = if g.secret { None } else { Some(dot(color(g, c))) };
        let sign = lettered.then(|| div().flex_none().text_color(rgb(DIM)).child(letter(place)));
        let paid = c.model.split_once('/').filter(|_| !g.secret).is_some_and(|(p, _)| self.state.snapshot.paid(p) == "API key");
        let key = || paid.then(|| small().flex_none().child("(API key)"));
        // The tab says the name already, unless it had to be cut.
        let cut = title.chars().count() as f32 * 7.5 + if lettered { 50. } else { 36. } > ((Room::now().page - 20.) / (g.cols.len() + usize::from(lettered)) as f32).min(190.);
        let named = (sides || cut).then(|| row().min_w_0().gap_2().children(sign).children(mark).child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(title.clone())).children(key()).children(best.then(|| Icon::new(IconName::Check).xsmall().flex_none().text_color(rgb(GOOD)))));
        let alone = if named.is_none() { key() } else { None };
        let doing = live.map(|chat| {
            let time = self.parts.versus.live(&g.grp).map_or(0, |l| l.began.elapsed().as_secs());
            // Once there are words, they say themselves that something comes.
            let doing = Some(chat.activity()).filter(|a| a != "Thinking" || m.is_none_or(|m| m.reply.is_empty())).filter(|a| !a.is_empty()).map(|a| format!(" · {a}")).unwrap_or_default();
            row().min_w_0().gap(px(6.)).child(Spinner::new().xsmall().color(rgb(color(g, c)).into())).child(small().min_w_0().truncate().child(format!("{time} s{doing}")))
        });
        let about = match doing {
            Some(doing) => doing,
            None if c.own => row().child(small().truncate().child(["Was there before", facts(c).as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "))),
            None => row().child(small().truncate().child(facts(c))),
        };
        let head = col().flex_none().min_w_0().gap(px(2.)).px_3().py(px(9.)).border_b_1().border_color(rgb(LINE)).children(named).child(about.gap_2().min_h(px(16.)).children(alone));
        let reply = m.map_or(c.reply.trim(), |m| m.reply.trim());
        let state = live.is_none().then(|| state(c)).flatten();
        // With a failure this is what the service said, after what there was of an answer.
        let quiet = c.status == "failed" && live.is_none();
        let steps = (live.is_none() && !c.tools.is_empty()).then(|| c.tools.lines().count()).map(|n| small().child(format!("Looked at {n} thing{} on the way.", if n == 1 { "" } else { "s" })));
        let refused = c.refused.then(|| row().gap(px(6.)).text_color(rgb(WAIT)).child(Icon::empty().path("icons/shield-ban.svg").size(px(14.)).flex_none()).child("Refused"));
        let view = cx.weak_entity();
        let open = move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
        };
        let text = (!reply.is_empty()).then(|| match quiet {
            true => small().child(reply.to_string()).into_any_element(),
            false => div().when(c.refused, |d| d.text_color(rgb(SOFT))).child(TextView::markdown(SharedString::from(format!("versus-{}-{place}", g.grp)), reply.to_string()).selectable(true).on_link_click(open)).into_any_element(),
        });
        let wide = if sides { Room::now().page / g.cols.len() as f32 - 40. } else { Room::now().page - 50. };
        let asks = live.map(|chat| self.first_ask(chat.asks(), wide, cx)).unwrap_or_default();
        let body = col().id(SharedString::from(format!("versus-text-{place}"))).flex_1().min_h_0().overflow_y_scroll().px_3().py_3().gap_2().children(refused).children(state.map(|(why, color)| div().text_color(rgb(color)).child(why))).children(text).children(asks).children(steps);
        let foot = (c.stands && live.is_none()).then(|| self.versus_foot(g, c, best, &title, cx));
        col().min_w_0().min_h_0().child(head).child(body).children(foot)
    }

    /// What can be done with an answer that stands. It wins against others, so there have to be some.
    fn versus_foot(&self, g: &Group, c: &Col, best: bool, title: &str, cx: &mut Context<Self>) -> Div {
        let place = c.place;
        let ready = !self.parts.versus.live(&g.grp).is_some_and(|l| !l.waits.is_empty()) && g.cols.iter().filter(|c| c.stands).count() > 1;
        let vote = ready.then(|| button(("versus-best", place), "Best").map(|b| if best { b.primary() } else { b.outline() }).accessibility_label(format!("{title} is the best answer")).on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
            // The second click of two fast ones would take it back.
            if click.click_count() < 2 {
                this.versus_vote("best", Some(place), window, cx)
            }
        })));
        let go = button(("versus-go", place), if c.own { "Back to its chat" } else { "Go on with this one" }).ghost().when(!ready, |b| b.ml(px(-9.))).accessibility_label(format!("Go on with {title}")).on_click(cx.listener(move |this, _, window, cx| this.versus_go_on(place, window, cx)));
        row().flex_none().flex_wrap().gap(px(4.)).px_3().py(px(8.)).border_t_1().border_color(rgb(LINE)).children(vote).child(go)
    }

    /// Under all answers: what holds for them together.
    fn versus_bar(&self, g: &Group, cx: &mut Context<Self>) -> Div {
        let v = &self.parts.versus;
        let stand = g.cols.iter().filter(|c| c.stands).count();
        let bar = row().flex_none().flex_wrap().gap_x(px(6.)).gap_y(px(6.)).pt(px(10.)).min_h(px(34.));
        if v.works(&g.grp) {
            return bar;
        }
        let verdict = |id: &'static str, label: &'static str, what: &'static str, cx: &mut Context<Self>| {
            let on = g.vote.as_ref().is_some_and(|v| v.verdict == what);
            button(id, label).outline().selected(on).on_click(cx.listener(move |this, click: &ClickEvent, window, cx| if click.click_count() < 2 { this.versus_vote(what, None, window, cx) }))
        };
        let votes = (stand > 1).then(|| row().gap(px(6.)).child(verdict("versus-same", "About the same", "same", cx)).child(verdict("versus-bad", "All bad", "bad", cx)));
        let kind = (stand > 1).then(|| self.versus_kinds(g, cx));
        let compare = self.versus_compares(g).then(|| button("versus-compare", "Where do they disagree?").ghost().on_click(cx.listener(|this, _, window, cx| this.versus_compare(false, window, cx))));
        let again = self.versus_repeats(g).then(|| button("versus-again", "Ask all again").ghost().on_click(cx.listener(|this, _, window, cx| this.versus_again(window, cx))));
        let closed = g.closed.then(|| small().child("A model refused this, so it goes to nobody else."));
        bar.children(votes).children(kind).child(div().flex_1()).child(row().gap(px(6.)).children(closed).children(compare).children(again))
    }

    /// The kind of work a vote counts for: a route.
    fn versus_kinds(&self, g: &Group, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let routes: Vec<_> = self.state.snapshot.categories.iter().map(|(id, r)| (id.clone(), if r.label.is_empty() { id.clone() } else { r.label.clone() })).chain([(String::new(), "No kind of work".into())]).collect();
        let now = routes.iter().find(|(id, _)| *id == g.kind).map_or("No kind of work".to_string(), |(_, name)| name.clone());
        let (view, grp, kind) = (cx.entity(), g.grp.clone(), g.kind.clone());
        button("versus-kind", format!("Counts for: {now}")).ghost().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            routes.iter().fold(menu.scrollable(true).max_h(px(320.)), |menu, (id, name)| {
                let (view, grp, id) = (view.clone(), grp.clone(), id.clone());
                menu.item(PopupMenuItem::new(name.clone()).checked(id == kind).on_click(move |_, window, cx| view.update(cx, |this, cx| {
                    this.versus_change(serde_json::json!({ "op": "versus_kind", "grp": grp, "kind": id }), window, cx);
                    this.versus_rank(window, cx);
                })))
            })
        })
    }

    /// Where the answers disagree, in the words of another model.
    fn versus_said(&self, g: &Group, judging: Option<&str>, sides: bool, cx: &mut Context<Self>) -> Div {
        let v = &self.parts.versus;
        let by = judging.or(g.judge.as_ref().map(|j| j.model.as_str())).unwrap_or_default();
        let who = row().min_w_0().gap_2().child(dot(maker(by))).child(small().min_w_0().truncate().child(name(by).to_string()));
        let body = match (&g.judge, judging) {
            (_, Some(_)) => row().gap_2().text_color(rgb(DIM)).child(Spinner::new().small().color(rgb(maker(by)).into())).child("Comparing the answers").into_any_element(),
            (Some(j), _) if j.refused => div().text_color(rgb(SOFT)).child("It refused to compare them.").into_any_element(),
            (Some(j), _) if j.said() => TextView::markdown(SharedString::from(format!("versus-said-{}", j.chat)), j.reply.trim().to_string()).selectable(true).into_any_element(),
            _ => div().text_color(rgb(SOFT)).child("The comparison did not come to an end.").into_any_element(),
        };
        let text = div().id("versus-said").flex_1().min_h_0().overflow_y_scroll().px_3().py_3().child(body);
        if !sides {
            return col().w_full().flex_1().min_h_0().child(div().flex_none().px_3().py(px(9.)).border_b_1().border_color(rgb(LINE)).child(who)).child(text);
        }
        let fold = Icon::new(if v.compared { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(rgb(DIM));
        let head = keyed(div().id("versus-fold").test_support()).aria_label("Where they disagree").flex_none().cursor_pointer().px_3().py(px(8.)).hover(|d| d.bg(rgb(HOVER))).child(row().gap_2().child(fold).child(div().font_weight(FontWeight::MEDIUM).child("Where they disagree")).child(who)).on_click(cx.listener(|this, _, _, cx| {
            this.parts.versus.compared = !this.parts.versus.compared;
            cx.notify();
        }));
        let open = v.compared;
        col().flex_none().mt(px(10.)).max_h(relative(0.38)).overflow_hidden().rounded(px(9.)).border_1().border_color(rgb(LINE)).child(head).children(open.then(|| text.border_t_1().border_color(rgb(LINE))))
    }

    /// The questions of the last two weeks.
    fn versus_earlier(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(why) = self.history.stopped.clone() {
            return scrolled(ID, empty(why));
        }
        let Some(list) = &self.parts.versus.list else { return div().into_any_element() };
        if list.is_empty() {
            return scrolled(ID, empty("Nothing here yet. Click the model under the message box and pick \u{201c}Ask several…\u{201d}. The answers to a question stay here for 14 days."));
        }
        let rows = list.iter().map(|b| self.versus_line(b, cx)).collect::<Vec<_>>();
        let all = (rows.len() >= LISTED).then(|| small().px_3().py_2().child(format!("The last {LISTED} questions. Older ones are not listed.")));
        scrolled(ID, col().max_w(px(860.)).gap(px(2.)).children(rows).children(all))
    }

    fn versus_line(&self, b: &Brief, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let secret = b.models.iter().any(String::is_empty);
        let works = self.parts.versus.works(&b.grp);
        let who = match secret {
            true => vec![small().child(format!("{} models, names hidden", b.models.len())).into_any_element()],
            false => b.models.iter().map(|m| row().min_w_0().gap(px(5.)).child(dot(maker(m))).child(small().min_w_0().truncate().child(name(m).to_string())).into_any_element()).collect(),
        };
        let vote = b.vote.as_ref().map(|v| match v.verdict.as_str() {
            "best" => format!("Best: {}", name(&v.best)),
            "same" => "About the same".into(),
            _ => "All bad".into(),
        });
        let end = if works { row().flex_none().child(Spinner::new().xsmall()) } else { small().flex_none().max_w(px(200.)).truncate().children(vote) };
        let grp = b.grp.clone();
        let words = col().flex_1().min_w_0().gap(px(3.)).child(div().truncate().child(b.question.replace('\n', " "))).child(row().min_w_0().flex_wrap().gap_x_3().children(who).child(small().flex_none().child(format!("{} · {}", folder(&b.folder), ago(b.ts)))));
        keyed(entry(SharedString::from(format!("versus-{}", b.grp)), false)).aria_label(b.question.clone()).child(row().gap_3().child(words).child(end)).on_click(cx.listener(move |this, _, window, cx| this.versus_open(&grp, window, cx)))
    }

    /// Above the message box: answers that are on their way, or that nobody looked at yet.
    pub(super) fn versus_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = (self.page == super::PAGE).then_some(&self.parts.versus.at);
        let live = self.parts.versus.live.iter().rev().find(|l| !l.seen && shown != Some(&l.grp))?;
        let waits = live.waits.len();
        let asks = self.chats.iter().any(|c| live.waits.contains(&c.known.id) && c.asking());
        let (text, color) = match waits {
            _ if asks => ("A model you asked needs your answer.".to_string(), WAIT),
            0 => (format!("All {} models are done.", live.count), GOOD),
            1 => (format!("1 of {} models still answers.", live.count), DIM),
            n => (format!("{n} models answer your question."), DIM),
        };
        let sign = if waits > 0 && !asks { Spinner::new().xsmall().into_any_element() } else { dot(color).into_any_element() };
        let grp = live.grp.clone();
        let open = button("versus-look", if waits > 0 { "Open" } else { "Compare" }).ghost().accessibility_label("Open the answers side by side").on_click(cx.listener(move |this, _, window, cx| this.versus_open(&grp, window, cx)));
        Some(row().w_full().h(px(28.)).gap_2().child(sign).child(div().flex_1().min_w_0().truncate().child(small().child(text))).child(open).into_any_element())
    }

    /// Under an answer that others were asked for too.
    pub(super) fn versus_link(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let m = chat.messages.get(at)?;
        let (id, of) = &self.parts.versus.of;
        let asked = if m.prompt.is_empty() { "[picture]" } else { m.prompt.as_ref() };
        let of = of.iter().find(|of| *id == chat.known.id && of.question == asked)?;
        // The same words may stand in the chat twice.
        if chat.messages[at + 1..].iter().any(|later| later.prompt == m.prompt) {
            return None;
        }
        let (grp, label) = (of.grp.clone(), if of.count == 1 { "The other answer".to_string() } else { format!("The {} other answers", of.count) });
        let icon = Icon::empty().path("icons/columns-3.svg").size(px(14.)).flex_none().text_color(rgb(DIM));
        let link = keyed_link(("versus-others", at), label.clone()).child(icon).child(div().min_w_0().truncate().child(label));
        Some(row().pt_2().child(link.on_click(cx.listener(move |this, _, window, cx| this.versus_open(&grp, window, cx)))).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{Col, Group, beside, color, facts, state};
    use crate::look::{BAD, DIM};

    #[test]
    fn columns_are_wide_enough_to_read() {
        // The sizes that are looked at, with their sidebars.
        assert!([2, 3, 4].iter().all(|n| beside(1920., 1712., *n) && beside(1240., 1032., *n)));
        assert!([2, 3, 4].iter().all(|n| !beside(700., 552., *n) && !beside(480., 434., *n)));
        // Next to the chat the page is narrow in a wide window too.
        assert!(beside(1240., 520., 2) && !beside(1240., 520., 3));
    }

    #[test]
    fn a_hidden_model_has_no_color_of_its_own() {
        let (claude, kimi) = (Col { model: "a/claude-x".into(), ..Default::default() }, Col { model: "b/kimi".into(), ..Default::default() });
        let hidden = Group { secret: true, ..Default::default() };
        assert_eq!((color(&hidden, &claude), color(&hidden, &kimi)), (DIM, DIM));
        assert_ne!(color(&Group::default(), &claude), color(&Group::default(), &kimi));
    }

    #[test]
    fn what_is_no_answer_says_why() {
        let col = |status: &str, why: &str| Col { status: status.into(), why: why.into(), ..Default::default() };
        assert_eq!(state(&col("failed", "Your limit for this model is used up for now.")), Some(("Your limit for this model is used up for now.".into(), BAD)));
        assert_eq!(state(&Col { stands: true, ..col("done", "") }), None);
        // The refusal itself says why.
        assert_eq!((state(&Col { refused: true, ..col("done", "") }), state(&col("done", "")).is_some()), (None, true));
        assert!(state(&Col { gone: true, ..Default::default() }).is_some() && state(&col("running", "")).is_none());
        assert_eq!(facts(&Col { ms: 1234, input: 1200, output: 30, ..Default::default() }), "1.2 s · 1.2k in, 30 out");
    }
}
