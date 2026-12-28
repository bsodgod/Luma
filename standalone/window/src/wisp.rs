//! Wisp, the face of Luma: on a new chat, beside an answer that is being written, and on the message box when one is done. On a
//! new chat the person's light goes in, and one ray for each signed-in maker comes out. A click on a ray picks that maker's model.

pub mod shape;

use crate::chat::Chat;
use crate::features::{BARE, Event, Feature};
use crate::graph::ink;
use crate::hub::Account;
use crate::look::*;
use crate::{Luma, Page, desk};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use shape::{SIDE, State, Step};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

pub const FEATURE: Feature = Feature { id: "wisp", news: Some(Luma::wisp_news), ..BARE };

/// More would stand too close to each other.
const RAYS: usize = 7;
/// The light that goes in.
const BEAM: u32 = 0xdfe5fd;
/// With nobody at the PC for so long it sleeps.
const SLEEPS: Duration = Duration::from_secs(5 * 60);
/// Fast enough to look smooth. The screen itself would ask for two to five times as many pictures.
const FRAME: Duration = Duration::from_millis(33);

/// What the window remembers of it.
#[derive(Default)]
pub struct Wisp {
    /// The chat whose answer is done, and since when.
    done: Option<(String, Instant)>,
}

thread_local! {
    /// The views that are drawn again in a moment, so that each is asked for once.
    static SOON: RefCell<HashSet<EntityId>> = RefCell::default();
}
static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

fn again(view: EntityId, wait: Duration, cx: &mut App) {
    if !SOON.with_borrow_mut(|all| all.insert(view)) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        SOON.with_borrow_mut(|all| all.remove(&view));
        let _ = cx.update(|cx| cx.notify(view));
    })
    .detach();
}

fn paint(state: State, t: f32, at: Bounds<Pixels>, window: &mut Window) {
    let by = f32::from(at.size.width) / SIDE;
    let to = |(x, y): shape::Spot| at.origin + point(px(x * by), px(y * by));
    for piece in shape::wisp(state, t) {
        let color = ink(piece.color, piece.solid);
        let mut path = piece.line.map_or_else(PathBuilder::fill, |wide| PathBuilder::stroke(px(wide * by)));
        let mut ends = vec![];
        for step in &piece.steps {
            match *step {
                Step::Move(spot) => { path.move_to(to(spot)); ends.push(spot) }
                Step::Curve(a, b, spot) => { path.cubic_bezier_to(to(spot), to(a), to(b)); ends.push(spot) }
                Step::Close => path.close(),
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
        // Lines are round at their ends and corners.
        if let Some(wide) = piece.line {
            let r = px(wide * by / 2.);
            for end in ends {
                window.paint_quad(fill(Bounds::centered_at(to(end), size(r * 2., r * 2.)), color).corner_radii(r));
            }
        }
    }
}

/// Wisp in this state, this large. It moves unless Windows was told that nothing should.
pub fn wisp(state: State, large: f32, since: Option<Instant>) -> impl IntoElement {
    let draw = move |at: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
        // An answer goes on behind another window. The rest waits until somebody is there.
        let moves = !cx.reduce_motion() && (window.is_window_active() || !matches!(state, State::Ready | State::Idle | State::Listening));
        let t = if cx.reduce_motion() { state.still() } else { since.unwrap_or(*BEGAN).elapsed().as_secs_f32() / state.long() % 1. };
        paint(state, t, at, window);
        if moves {
            again(window.current_view(), FRAME, cx);
        }
    };
    canvas(|_, _, _| {}, draw).flex_none().size(px(large))
}

/// Where everything stands in a drawing of this size.
struct Plan {
    /// Where the light comes out, behind Wisp's face, and Wisp's own square: its left, its top, its side.
    heart: (f32, f32),
    wisp: (f32, f32, f32),
    /// Where each ray ends.
    rays: Vec<(f32, f32)>,
}

fn along(a: (f32, f32), b: (f32, f32), part: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
}

fn plan(wide: f32, high: f32, names: f32, count: usize) -> Plan {
    let side = (high * 0.74).min((wide - names) * 0.46);
    let (x, y) = ((wide - names) * 0.46, high / 2.);
    let share = |i: usize| if count < 2 { 0.5 } else { i as f32 / (count - 1) as f32 };
    // A few rays stay close together, as light does.
    let fan = high * (0.16 * count as f32).min(0.84);
    let rays = (0..count).map(|i| (wide - names, y + fan * (share(i) - 0.5))).collect();
    Plan { heart: (x + side * 0.06, y), wisp: (x - side / 2., y - side * 0.53, side), rays }
}

fn stroke(window: &mut Window, from: Point<Pixels>, a: (f32, f32), b: (f32, f32), wide: f32, color: Hsla) {
    let mut path = PathBuilder::stroke(px(wide));
    path.move_to(from + point(px(a.0), px(a.1)));
    path.line_to(from + point(px(b.0), px(b.1)));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Draws the light as far as `part` of its way. Wisp comes over it.
fn draw(plan: &Plan, colors: &[(u32, bool)], part: f32, at: Bounds<Pixels>, window: &mut Window) {
    let from = at.origin;
    let (come, leave) = ((part / 0.4).min(1.), ((part - 0.4) / 0.6).clamp(0., 1.));
    // It ends where the tail parts, whichever way that moves.
    let enters = (plan.wisp.0 + plan.wisp.2 * 0.44, plan.heart.1);
    let start = (0., enters.1 + enters.0 * 0.145);
    for (wide, strong) in [(9., 0.08), (5., 0.12), (2.2, 1.)] {
        stroke(window, from, start, along(start, enters, come), wide, ink(BEAM, strong));
    }
    for (ray, &(color, on)) in plan.rays.iter().zip(colors) {
        let end = along(plan.heart, *ray, leave);
        if on {
            stroke(window, from, plan.heart, end, 9., ink(color, 0.12));
        }
        let (strong, wide) = if on { (1., 2.8) } else { (0.65, 1.65) };
        stroke(window, from, plan.heart, end, wide, ink(color, strong));
    }
}

/// What an answer that is being written looks like.
fn at_work(chat: &Chat, helpers: bool) -> State {
    let codes = |args: &serde_json::Value| ["command", "content", "edits", "code", "input", "diff"].iter().any(|name| !args[*name].is_null());
    match chat.messages.last().and_then(|m| m.at()) {
        _ if helpers => State::Agents,
        Some(tool) if codes(&tool.args) => State::Coding,
        _ => State::Thinking,
    }
}

/// The accounts with a ray, always with the one in use.
fn shown(accounts: Vec<Account>, provider: &str) -> Vec<Account> {
    let at = accounts.iter().position(|a| a.provider == provider).unwrap_or(0);
    accounts.into_iter().enumerate().filter(|(i, _)| if at < RAYS { *i < RAYS } else { *i < RAYS - 1 || *i == at }).map(|(_, a)| a).collect()
}

impl Luma {
    fn wisp_news(&mut self, event: &Event, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Ended { chat, status: "done", .. } if *chat == self.current => {
                self.parts.wisp.done = Some((chat.to_string(), Instant::now()));
                cx.notify();
            }
            Event::Sent { chat } if self.parts.wisp.done.as_ref().is_some_and(|d| d.0 == *chat) => self.parts.wisp.done = None,
            _ => {}
        }
    }

    /// Beside "Working", under an answer.
    pub fn wisp_works(&self) -> Option<impl IntoElement + use<>> {
        let chat = self.chat()?;
        Some(wisp(at_work(chat, !self.parts.helpers.running(&chat.known).is_empty()), 34., None))
    }

    /// On the edge of the message box: once when an answer is done, and while the person talks.
    pub fn wisp_sits(&self) -> Option<impl IntoElement + use<>> {
        let long = State::Completed.long();
        let done = self.parts.wisp.done.as_ref().filter(|d| d.0 == self.current && d.1.elapsed().as_secs_f32() < long).map(|d| d.1);
        let talks = self.voice.hears() && self.chat().is_some_and(|c| !c.messages.is_empty());
        let state = if talks { State::Listening } else { done.map(|_| State::Completed)? };
        Some(div().absolute().right(px(10.)).top(px(-50.)).child(wisp(state, 60., done.filter(|_| !talks))))
    }

    pub fn opening(&self, project: &str, about: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let room = Room::now();
        let page = if self.beside_wide() > 0. { self.beside_wide() } else { room.page };
        let (wide, high) = ((page - 48.).min(760.), (room.high - 400. - self.resume_high(cx)).min(330.));
        let title = div().font_family(SIGN).text_size(px(if room.tight() { 20. } else { 27. })).child(format!("New chat in {}", folder(project)));
        let words = col().items_center().gap_1().text_center().child(title).child(small().text_size(px(12.5)).child(about));
        let model = self.model().unwrap_or_default();
        let (provider, name) = model.split_once('/').unwrap_or_default();
        let accounts = shown(self.state.snapshot.accounts(), provider);
        let sign_in = (self.loaded && accounts.is_empty() && self.state.snapshot.omp.installed)
            .then(|| button("first-sign-in", "Sign in to a provider").primary().on_click(cx.listener(|this, _, window, cx| this.go(Page::Providers, window, cx))));
        let picture = (high >= 120.).then(|| {
            let names = if accounts.is_empty() { 0. } else if wide < 520. { 124. } else { 190. };
            // Without an account there is still a spectrum, but nothing to pick.
            let colors: Vec<_> = if accounts.is_empty() { [18., 45., 150., 214., 286.].iter().map(|h| (hue(*h), false)).collect() } else { accounts.iter().map(|a| (maker(&a.provider), a.provider == provider)).collect() };
            let plan = plan(wide, high, names, colors.len());
            let line = 38.;
            let (left, top, side) = plan.wisp;
            let state = if self.voice.hears() { State::Listening } else if desk::idle() > SLEEPS { State::Idle } else { State::Ready };
            let labels = accounts.iter().zip(&plan.rays).map(|(a, ray)| {
                let on = a.provider == provider;
                let (id, to) = (SharedString::from(format!("ray-{}-{}", a.provider, a.profile)), format!("{}/{}", a.provider, a.first_model));
                let label = a.label.rsplit_once(" (").map_or(a.label.as_str(), |l| l.0).to_string();
                let more = if on { name } else { a.first_model.as_str() }.rsplit('/').next().unwrap_or_default().to_string();
                let access = crate::cyber::word(&format!("{}/{more}", a.provider));
                let paid = self.state.snapshot.mark(&a.provider);
                col()
                    .id(id)
                    .test_support()
                    .aria_label(format!("{label}{paid}"))
                    .absolute()
                    .left(px(ray.0 + 4.))
                    .top(px(ray.1 - line / 2.))
                    .w(px(names - 4.))
                    .h(px(line))
                    .justify_center()
                    .px_2()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(HOVER)))
                    .child(div().truncate().text_size(px(12.5)).text_color(rgb(if on { TEXT } else { SOFT })).when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(label))
                    .child(row().min_w_0().gap_1().child(small().min_w_0().truncate().text_size(px(11.)).child(more)).child(small().flex_none().text_size(px(11.)).child(paid.trim_start())).children(access.map(|word| small().flex_none().text_size(px(11.)).text_color(rgb(SOFT)).child(word))))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_model(to.clone(), window, cx);
                        this.sync_picker(window, cx);
                        cx.notify();
                    }))
            });
            let labels: Vec<_> = labels.collect();
            let plan = std::rc::Rc::new(plan);
            let light = move |d: Div, part: f32| {
                let (plan, colors) = (plan.clone(), colors.clone());
                d.child(canvas(|_, _, _| {}, move |at, _, window, _| draw(&plan, &colors, part, at, window)).size_full())
            };
            let place = div().absolute().size_full();
            let id = SharedString::from(format!("light-{}", self.current));
            let light = if cx.reduce_motion() { light(place, 1.).into_any_element() } else { place.with_animation(id, Animation::new(Duration::from_millis(700)).with_easing(ease_in_out), light).into_any_element() };
            div().relative().flex_none().w(px(wide)).h(px(high)).child(light).child(div().absolute().left(px(left)).top(px(top)).child(wisp(state, side, None))).children(labels)
        });
        col().size_full().px_6().items_center().justify_center().gap_4().child(words).children(picture).children(sign_in).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{RAYS, plan, shown};
    use crate::hub::Account;

    #[test]
    fn the_account_in_use_always_has_a_ray() {
        let all = |n: usize| (0..n).map(|i| Account { provider: format!("p{i}"), ..Default::default() }).collect::<Vec<_>>();
        let names = |list: Vec<Account>| list.into_iter().map(|a| a.provider).collect::<Vec<_>>();
        assert_eq!(names(shown(all(3), "p1")), ["p0", "p1", "p2"]);
        let many = names(shown(all(12), "p10"));
        assert!(many.len() == RAYS && many.last().is_some_and(|p| p == "p10"));
    }

    #[test]
    fn rays_stay_in_the_picture_and_apart() {
        for count in 1..=RAYS {
            let plan = plan(760., 330., 190., count);
            let ends: Vec<_> = plan.rays.iter().map(|r| r.1).collect();
            assert!(ends.iter().all(|y| (19.0..=311.).contains(y)) && ends.windows(2).all(|w| w[1] - w[0] >= 38.), "{count}: {ends:?}");
        }
    }
}
