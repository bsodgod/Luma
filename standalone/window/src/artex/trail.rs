//! What a test did: a map of what it tried, the requests that it sent, and Artex's own log.

use super::live::{Side, Tab};
use super::target::Target;
use super::site::{escaped, number, some};
use super::after::{Packed, moving};
use super::paper::{Ask, Came, Paper};
use super::past::Past;
use super::{ID, Open, Site, Told, Why, files};
use crate::dialog::{body, foot, once};
use crate::look::*;
use crate::net::{Kind, short};
use crate::{Luma, Page};
use gpui_kit::base::SelectableText;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How often what is on screen is read again while the test runs, and else.
const SOON: Duration = Duration::from_secs(6);
const LATER: Duration = Duration::from_secs(30);
/// So many boxes of a map are drawn, the newest.
const BOXES: usize = 240;
/// So many requests and lines of the log are asked for at once.
const MANY: usize = 200;
const LINES: usize = 500;
const REQUESTS: [Column; 4] = [(0., 66.), (1., 220.), (0., 54.), (0., 66.)];
const LOG: [Column; 3] = [(0., 66.), (0., 92.), (1., 260.)];
/// The mouse may move so far in a click.
const STILL: f32 = 5.;
/// A box of the map, and the room between two.
const BOX: (f32, f32) = (172., 62.);
const GAP: (f32, f32) = (34., 12.);

/// A thing that a test has, tried, learned or found.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Node {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    payload: String,
    state: String,
    origin: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Edge {
    src: String,
    dst: String,
    rel: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Map {
    #[serde(deserialize_with = "some")]
    nodes: Vec<Node>,
    #[serde(deserialize_with = "some")]
    edges: Vec<Edge>,
}

/// A request that a test sent, and what came of it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Exchange {
    id: String,
    ts: String,
    method: String,
    url: String,
    status: u32,
    resp_len: u64,
    /// A rule of Settings > Artex > Traffic changed it on its way.
    rewritten: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Traffic {
    /// Artex writes requests down.
    enabled: Option<bool>,
    total: u64,
    #[serde(deserialize_with = "some")]
    exchanges: Vec<Exchange>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Entry {
    seq: u64,
    ts: String,
    level: String,
    tag: String,
    text: String,
}

/// Which requests are shown.
#[derive(Clone, Copy, PartialEq)]
enum Only {
    All,
    Proof,
    Refused,
    Broken,
}

impl Only {
    fn part(self) -> &'static str {
        match self {
            Only::Refused => "&status=4xx",
            Only::Broken => "&status=5xx",
            _ => "",
        }
    }
}

pub struct Trail {
    find: Entity<InputState>,
    search: Entity<InputState>,
    only: Only,
    /// The least that a line of the log must be: 0 all, 1 warnings, 2 errors.
    least: usize,
    /// What was asked for last, and when.
    asked: Option<(String, Instant)>,
    /// What came, and what it answers.
    map: Option<(String, Map)>,
    /// Where the map is, and where the mouse was and how far it went while it drags the map.
    scroll: ScrollHandle,
    drag: Option<(Point<Pixels>, f32)>,
    traffic: Option<(String, Traffic)>,
    log: Option<Vec<Entry>>,
    target: Option<(String, Target)>,
    /// The folder on screen within the one of a test, and what was in the one that was read last.
    folder: (String, String),
    files: Option<(String, Vec<files::Entry>)>,
    past: Option<(String, Vec<Past>)>,
    /// Only what was allowed, or refused.
    pub answer: Option<bool>,
    packed: Option<Vec<Packed>>,
    /// What "Always allow" would mean for a question.
    always: Option<(u64, String)>,
    wrong: Option<String>,
    _heard: [Subscription; 2],
}

impl Trail {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search addresses…"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search the log…"));
        let _heard = [&find, &search].map(|field| cx.subscribe(field, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }));
        Self { find, search, only: Only::All, least: 0, asked: None, map: None, scroll: ScrollHandle::new(), drag: None, traffic: None, log: None, target: None, folder: Default::default(), files: None, past: None, answer: None, packed: None, always: None, wrong: None, _heard }
    }

    /// What is on screen is asked for anew.
    pub fn again(&mut self) {
        self.asked = None;
    }

    pub fn leave(&mut self) {
        (self.asked, self.map, self.traffic, self.log, self.target, self.wrong) = (None, None, None, None, None, None);
        (self.files, self.past, self.packed, self.always) = (None, None, None, None);
    }

    pub fn packed(&self) -> Option<&[Packed]> {
        self.packed.as_deref()
    }

    pub fn past(&self, test: &str) -> Option<&[Past]> {
        self.past.as_ref().filter(|(k, _)| *k == format!("past {test}")).map(|(_, all)| all.as_slice())
    }

    /// The folder of a test, and the one within it that is on screen.
    pub fn folder(&self, test: &str) -> (String, String) {
        (format!("tasks/{test}"), if self.folder.0 == test { self.folder.1.clone() } else { String::new() })
    }

    pub fn enter(&mut self, test: String, sub: String) {
        self.folder = (test, sub);
    }

    pub fn files(&self, root: &str, sub: &str) -> Option<&[files::Entry]> {
        self.files.as_ref().filter(|(k, _)| *k == format!("files {root}/{sub}")).map(|(_, all)| all.as_slice())
    }

    pub fn always(&self, id: u64) -> Option<&str> {
        self.always.as_ref().filter(|a| a.0 == id).map(|a| a.1.as_str())
    }
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.1} KB", bytes as f64 / 1e3),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

impl Site {
    fn map(&self, task: &str) -> Told<Map> {
        self.get(&format!("/api/exploration/graph?task={task}"))
    }

    fn traffic(&self, task: &str, words: &str, only: Only) -> Told<Traffic> {
        self.get(&format!("/api/traffic?task_id={task}&size={MANY}&q={}{}", escaped(words), only.part()))
    }

    /// The requests that stand as proof with these findings.
    fn proof(&self, findings: &[String]) -> Told<Traffic> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Shot {
            source_traffic_id: String,
            captured_at: i64,
            method: String,
            url: String,
            status: u32,
            resp_len: u64,
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Binding {
            snapshot: Shot,
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct All {
            #[serde(deserialize_with = "some")]
            bindings: Vec<Binding>,
        }
        let mut exchanges: Vec<Exchange> = vec![];
        for id in findings {
            for Binding { snapshot: s } in self.get::<All>(&format!("/api/exploration/findings/{id}/traffic"))?.bindings {
                if exchanges.iter().all(|e| e.id != s.source_traffic_id) {
                    exchanges.push(Exchange { rewritten: false, id: s.source_traffic_id, ts: s.captured_at.to_string(), method: s.method, url: s.url, status: s.status, resp_len: s.resp_len });
                }
            }
        }
        Ok(Traffic { enabled: Some(true), total: exchanges.len() as u64, exchanges })
    }

    /// The request and the answer.
    fn exchange(&self, id: &str) -> Told<[String; 2]> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Whole {
            req: String,
            resp: String,
        }
        self.get::<Whole>(&format!("/api/traffic/exchange?id={}", escaped(id))).map(|w| [w.req, w.resp])
    }

    fn log(&self) -> Told<Vec<Entry>> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct All {
            #[serde(deserialize_with = "some")]
            items: Vec<Entry>,
        }
        self.get::<All>(&format!("/api/logs?limit={LINES}")).map(|l| l.items)
    }
}

impl Node {
    /// Its words. What Artex keeps for itself has none.
    fn text(&self) -> String {
        match serde_json::from_str::<Value>(&self.payload) {
            Ok(Value::Object(all)) => ["name", "summary", "text", "title", "description"].iter().filter_map(|k| all.get(*k)?.as_str()).find(|t| !t.trim().is_empty()).unwrap_or_default().trim().into(),
            Ok(Value::String(text)) => text.trim().into(),
            _ => self.payload.trim().into(),
        }
    }

    fn field(&self, name: &str) -> String {
        serde_json::from_str::<Value>(&self.payload).ok().and_then(|v| v[name].as_str().map(str::to_string)).unwrap_or_default()
    }

    /// What it is for the person, and its color. Nothing for what Artex has for itself.
    fn said(&self) -> Option<(String, u32)> {
        Some(match (self.kind.as_str(), self.state.as_str()) {
            (_, "deleted") => return None,
            ("goal", "met") => ("Goal, reached".into(), GOOD),
            ("goal", "abandoned") => ("Goal, given up".into(), DIM),
            ("goal", _) => ("Goal".into(), LIGHT),
            ("intent", "running") => ("Working on it".into(), GOOD),
            ("intent", "done") => ("Tried, done".into(), SOFT),
            ("intent", "open") => ("Will try".into(), DIM),
            ("intent", "paused") => ("Paused".into(), WAIT),
            ("intent", _) => ("Tried, stopped".into(), WAIT),
            ("fact", _) => ("Learned".into(), SOFT),
            ("finding", _) => {
                let severity = self.field("severity");
                (if severity.is_empty() { "Found".into() } else { format!("Found, {severity}") }, super::view::grade(&severity))
            }
            ("hint", _) if self.origin == "human" => ("You said".into(), LIGHT),
            _ => return None,
        })
    }
}

impl Map {
    /// Where each thing stands, by column and place in it: what came of something stands at its right.
    fn places(&self) -> Vec<(&Node, usize, usize)> {
        let all: Vec<&Node> = self.nodes.iter().filter(|n| n.said().is_some() && !n.text().is_empty()).collect();
        // Artex gives the oldest first or last, and numbers them as they come.
        let mut all: Vec<(u64, &Node)> = all.into_iter().map(|n| (n.id.parse().unwrap_or(0), n)).collect();
        all.sort_by_key(|(at, _)| *at);
        let all: Vec<&Node> = all.iter().skip(all.len().saturating_sub(BOXES)).map(|(_, n)| *n).collect();
        let at: HashMap<&str, usize> = all.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
        // What proves a goal came after it, but the goal stays where it is.
        let links: Vec<(usize, usize)> = self.edges.iter().filter(|e| !["proves", "covers"].contains(&e.rel.as_str())).filter_map(|e| Some((*at.get(e.src.as_str())?, *at.get(e.dst.as_str())?))).collect();
        // Those without anything before them stand where their kind belongs.
        let mut column: Vec<usize> = all.iter().map(|n| match n.kind.as_str() { "goal" | "hint" => 0, "intent" => 1, _ => 2 }).collect();
        // A ring must not go on for ever.
        for _ in 0..all.len().min(40) {
            let mut moved = false;
            for (from, to) in &links {
                if column[*to] <= column[*from] && all[*to].kind != "goal" {
                    column[*to] = column[*from] + 1;
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        // No column stays empty.
        let mut used: Vec<usize> = column.clone();
        used.sort_unstable();
        used.dedup();
        let mut places: Vec<(&Node, usize, usize)> = vec![];
        let mut rows = vec![0.; all.len()];
        for (x, was) in used.iter().enumerate() {
            let mut here: Vec<usize> = (0..all.len()).filter(|i| column[*i] == *was).collect();
            let before = |i: usize| {
                let from: Vec<f32> = links.iter().filter(|(a, b)| *b == i && column[*a] < *was).map(|(a, _)| rows[*a]).collect();
                if from.is_empty() { f32::MAX } else { from.iter().sum::<f32>() / from.len() as f32 }
            };
            let sorted: Vec<f32> = (0..all.len()).map(before).collect();
            here.sort_by(|a, b| sorted[*a].total_cmp(&sorted[*b]));
            for (y, i) in here.into_iter().enumerate() {
                rows[i] = y as f32;
                places.push((all[i], x, y));
            }
        }
        places
    }
}

impl Luma {
    /// Reads what is on screen of the map, the requests and the log, when it is time.
    pub(super) fn artex_trace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let a = &self.parts.artex;
        let Some(site) = a.site.clone().filter(|_| self.page == Page::More(ID)) else { return };
        let away = a.live.side == Side::Away;
        // Those that were put away belong to no test that is there.
        let Some(id) = a.live.test.clone().filter(|id| number(id) && a.live.side == Side::Test).or(away.then(String::new)) else { return };
        let (tab, t) = (a.live.tab, &a.trail);
        let (root, sub) = t.folder(&id);
        let (words, only) = (t.find.read(cx).value().trim().to_string(), t.only);
        let key = match tab {
            _ if away => "away".into(),
            Tab::Files => format!("files {root}/{sub}"),
            Tab::Past => format!("past {id}"),
            Tab::Map => format!("map {id}"),
            Tab::Traffic => format!("traffic {id} {} {words}", only as u8),
            Tab::Log => "log".into(),
            Tab::Target => format!("target {id}"),
            _ => return,
        };
        let runs = a.seen.iter().flat_map(|s| &s.tasks).any(|t| t.id == id && t.running());
        let wait = if runs || (away && t.packed().is_some_and(moving)) { SOON } else { LATER };
        if t.asked.as_ref().is_some_and(|(was, at)| *was == key && at.elapsed() < wait) {
            return;
        }
        let findings: Vec<String> = a.live.watch.findings.iter().map(|f| f.key().to_string()).filter(|id| number(id)).take(40).collect();
        let t = &mut self.parts.artex.trail;
        if t.asked.as_ref().is_none_or(|(was, _)| *was != key) {
            t.wrong = None;
        }
        t.asked = Some((key.clone(), Instant::now()));
        enum Came {
            Map(Map),
            Traffic(Traffic),
            Log(Vec<Entry>),
            Target(Target),
            Files(Vec<files::Entry>),
            Past(Vec<Past>),
            Away(Vec<Packed>),
        }
        let ask = move || match tab {
            _ if away => site.packed().map(Came::Away),
            Tab::Files => site.folder(format!("{root}/{sub}").trim_end_matches('/')).map(Came::Files),
            Tab::Past => site.past(&id).map(Came::Past),
            Tab::Map => site.map(&id).map(Came::Map),
            Tab::Log => site.log().map(Came::Log),
            Tab::Target => site.target(&id).map(Came::Target),
            _ if only == Only::Proof => site.proof(&findings).map(Came::Traffic),
            _ => site.traffic(&id, &words, only).map(Came::Traffic),
        };
        self.artex_ask(ask, window, cx, move |this, came, window, cx| {
            let t = &mut this.parts.artex.trail;
            // An answer to something else that is on screen by now.
            if t.asked.as_ref().is_none_or(|(now, _)| *now != key) {
                return;
            }
            t.wrong = None;
            match came {
                Ok(Came::Map(map)) => t.map = Some((key, map)),
                Ok(Came::Traffic(traffic)) => t.traffic = Some((key, traffic)),
                Ok(Came::Log(log)) => t.log = Some(log),
                Ok(Came::Target(target)) => t.target = Some((key, target)),
                Ok(Came::Files(files)) => t.files = Some((key, files)),
                Ok(Came::Past(past)) => t.past = Some((key, past)),
                Ok(Came::Away(all)) => {
                    // One that came back, or went, is in the list of tests now or no longer.
                    let changed = t.packed.as_ref().is_some_and(|was| moving(was) && !moving(&all));
                    t.packed = Some(all);
                    if changed {
                        this.artex_look(window, cx);
                    }
                }
                Err(why) => t.wrong = Some(why.words()),
            }
        });
    }

    /// What went wrong with reading it again, above what is from before.
    pub(super) fn artex_trail_wrong(&self) -> Option<Div> {
        self.parts.artex.trail.wrong.clone().map(|why| small().pb_2().text_color(rgb(WAIT)).child(why))
    }

    /// Reads what "Always allow" would mean for a question.
    pub(super) fn artex_ask_always(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.parts.artex.site.clone() else { return };
        self.parts.artex.trail.always = None;
        self.artex_ask(move || site.always(id), window, cx, move |this, came, _, _| {
            // Without an answer there is just no such button.
            if let Ok(Some(what)) = came {
                this.parts.artex.trail.always = Some((id, what));
            }
        });
    }

    pub(super) fn artex_wait(&self) -> AnyElement {
        match &self.parts.artex.trail.wrong {
            Some(why) => small().p_4().text_color(rgb(WAIT)).child(why.clone()).into_any_element(),
            None => row().p_4().gap_2().child(Spinner::new().small()).child(small().child("Asking Artex…")).into_any_element(),
        }
    }

    pub(super) fn artex_aim(&self, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.parts.artex;
        let key = format!("target {}", a.live.test.as_deref().unwrap_or_default());
        match a.trail.target.as_ref().filter(|(k, _)| *k == key) {
            Some((_, target)) => self.artex_target(target, cx),
            None => self.artex_wait(),
        }
    }

    pub(super) fn artex_map(&self, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.parts.artex;
        let key = format!("map {}", a.live.test.as_deref().unwrap_or_default());
        let Some((_, map)) = a.trail.map.as_ref().filter(|(k, _)| *k == key) else { return self.artex_wait() };
        let places = map.places();
        if places.is_empty() {
            return div().p_4().child(empty("Nothing yet. What the agents try and learn comes here.")).into_any_element();
        }
        let spot = |x: usize, y: usize| (16. + x as f32 * (BOX.0 + GAP.0), 16. + y as f32 * (BOX.1 + GAP.1));
        let most = |of: fn(&(&Node, usize, usize)) -> usize| places.iter().map(of).max().unwrap_or(0) + 1;
        let (wide, high) = spot(most(|p| p.1), most(|p| p.2));
        let by: HashMap<&str, (usize, usize)> = places.iter().map(|(n, x, y)| (n.id.as_str(), (*x, *y))).collect();
        let lines: Vec<[(f32, f32); 2]> = map.edges.iter().filter_map(|e| Some((by.get(e.src.as_str())?, by.get(e.dst.as_str())?))).filter(|(from, to)| from.0 < to.0).map(|(from, to)| {
            let (a, b) = (spot(from.0, from.1), spot(to.0, to.1));
            [(a.0 + BOX.0, a.1 + BOX.1 / 2.), (b.0, b.1 + BOX.1 / 2.)]
        }).collect();
        let ink = canvas(|_, _, _| {}, move |bounds, _, window, _| {
            for [from, to] in &lines {
                let at = |(x, y): (f32, f32)| bounds.origin + point(px(x), px(y));
                let bend = ((to.0 - from.0) / 2.).min(60.);
                let mut path = PathBuilder::stroke(px(1.3));
                path.move_to(at(*from));
                path.cubic_bezier_to(at(*to), at((from.0 + bend, from.1)), at((to.0 - bend, to.1)));
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(0x55555f));
                }
            }
        });
        let boxes: Vec<_> = places.iter().filter_map(|(n, x, y)| {
            let ((left, top), (word, color), text) = (spot(*x, *y), n.said()?, n.text());
            let node = (*n).clone();
            let one = div()
                .id(SharedString::from(format!("artex-node-{}", n.id)))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("{word}: {text}"))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(BOX.0))
                .h(px(BOX.1))
                .px(px(10.))
                .py(px(6.))
                .overflow_hidden()
                .rounded(px(8.))
                .border_1()
                .border_color(rgba(color << 8 | if n.kind == "finding" || n.state == "running" { 0x90 } else { 0x40 }))
                .bg(rgb(RAISED))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(HOVER)))
                .child(div().text_size(px(11.)).text_color(rgb(color)).child(word))
                .child(div().text_size(px(12.)).line_height(px(16.)).line_clamp(2).text_ellipsis().child(short(&text, 120)));
            Some(keyed(one).on_click(cx.listener(move |this, _, window, cx| this.artex_node(node.clone(), window, cx))))
        }).collect();
        let hidden = map.nodes.iter().filter(|n| n.said().is_some()).count().saturating_sub(places.len());
        let note = if hidden > 0 { format!("What Artex tried, from left to right. {hidden} older things are not shown.") } else { "What Artex tried, from left to right. Drag to move it. Click something to see more of it.".into() };
        let field = div().relative().w(px(wide)).h(px(high)).child(ink.absolute().size_full()).children(boxes);
        let id = SharedString::from(format!("artex-{key}"));
        let stage = div()
            .id(id)
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .track_scroll(&a.trail.scroll)
            .map(|d| if a.trail.drag.is_some_and(|d| d.1 > STILL) { d.cursor_grabbing() } else { d.cursor_grab() })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, _| this.parts.artex.trail.drag = Some((e.position, 0.))))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                let t = &mut this.parts.artex.trail;
                let Some((was, far)) = t.drag.filter(|_| e.pressed_button == Some(MouseButton::Left)) else { return };
                let by = e.position - was;
                let (at, end) = (t.scroll.offset() + by, t.scroll.max_offset());
                t.scroll.set_offset(point(at.x.clamp(-end.x, px(0.)), at.y.clamp(-end.y, px(0.))));
                t.drag = Some((e.position, far + f32::from(by.x).abs() + f32::from(by.y).abs()));
                cx.notify();
            }))
            .child(field);
        col().size_full().bg(rgb(INSET)).child(stage).child(small().flex_none().px_3().py_2().border_t_1().border_color(rgb(LINE)).child(note)).into_any_element()
    }

    /// Shows what stands behind a box of the map.
    fn artex_node(&mut self, n: Node, window: &mut Window, cx: &mut Context<Self>) {
        // It was only dragged along.
        if self.parts.artex.trail.drag.take().is_some_and(|(_, far)| far > STILL) {
            return cx.notify();
        }
        let watch = &self.parts.artex.live.watch;
        if n.kind == "intent" && watch.aims.iter().any(|a| a.id == n.id) {
            self.artex_tab(Tab::Live, window, cx);
            return self.artex_pick(Some((Kind::Run, n.id)), window, cx);
        }
        if let Some(key) = watch.findings.iter().find(|f| f.is_node(&n.id)).map(|f| f.key().to_string()) {
            return self.artex_read(key, window, cx);
        }
        let word = n.said().map(|s| s.0).unwrap_or_default();
        self.parts.artex.open = Some(Open::Text(word, n.text()));
        cx.notify();
    }

    pub(super) fn artex_traffic(&self, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.parts.artex;
        let t = &a.trail;
        let pick = |id: &'static str, name: &'static str, only: Only, cx: &mut Context<Self>| {
            chip(id, name, t.only == only).on_click(cx.listener(move |this, _, window, cx| {
                this.parts.artex.trail.only = only;
                this.artex_trace(window, cx);
                cx.notify();
            }))
        };
        let picks = chips().child(pick("artex-t-all", "All", Only::All, cx)).child(pick("artex-t-proof", "Used as proof", Only::Proof, cx)).child(pick("artex-t-4", "Refused (4xx)", Only::Refused, cx)).child(pick("artex-t-5", "Server errors (5xx)", Only::Broken, cx));
        // The proof comes as one short list, and is not searched.
        let find = (t.only != Only::Proof).then(|| div().flex_1().min_w(px(160.)).child(Input::new(&t.find).bg(rgb(INSET))));
        let words = t.find.read(cx).value().trim().to_string();
        let from = format!("/api/traffic/export/har?task_id={}&q={}{}", a.live.test.as_deref().filter(|id| number(id)).unwrap_or("0"), escaped(&words), t.only.part());
        let save = (t.only != Only::Proof).then(|| button("artex-t-save", "Save…").ghost().tooltip("All that is shown here as a HAR file, which browsers and other tools read.").on_click(once(cx, move |this, window, cx| {
            this.artex_fetch_to(from.clone(), "artex-traffic.har".into(), "Saved. Passwords and cookies of the test may stand in it, so mind who gets it.", window, cx);
        })));
        let bar = row().flex_none().flex_wrap().gap_2().p_3().border_b_1().border_color(rgb(LINE)).children(find).child(picks).children(save);
        // While it is searched, what was there before stays.
        let of = format!("traffic {} {} ", a.live.test.as_deref().unwrap_or_default(), t.only as u8);
        let Some((_, all)) = t.traffic.as_ref().filter(|(k, _)| k.starts_with(&of)) else { return col().size_full().child(bar).child(self.artex_wait()).into_any_element() };
        let rows: Vec<_> = all.exchanges.iter().map(|e| {
            let (one, color) = (e.clone(), match e.status { 500.. => BAD, 400.. => WAIT, 0 => DIM, _ => SOFT });
            keyed(line(SharedString::from(format!("artex-sent-{}", e.id))))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("{} {}", e.method, e.url))
                .cursor_pointer()
                .child(cell(REQUESTS[0]).font_family(MONO).text_size(px(11.)).text_color(rgb(DIM)).child(clock(&e.ts)))
                .child(cell(REQUESTS[1]).flex().items_center().gap_2().child(div().min_w_0().truncate().font_family(MONO).text_size(px(12.)).child(format!("{} {}", e.method, e.url))).children(e.rewritten.then(|| small().flex_none().child("changed"))))
                .child(cell(REQUESTS[2]).text_color(rgb(color)).child(if e.status == 0 { "None".to_string() } else { e.status.to_string() }))
                .child(cell(REQUESTS[3]).text_right().text_color(rgb(DIM)).child(size(e.resp_len)))
                .on_click(cx.listener(move |this, _, window, cx| this.artex_sent(one.clone(), window, cx)))
                .into_any_element()
        }).collect();
        let none = match t.only {
            _ if all.enabled == Some(false) => "Artex does not write requests down now. Switch that on in Settings > Artex.",
            Only::Proof => "No finding has a request as its proof yet.",
            Only::All if t.find.read(cx).value().trim().is_empty() => "No request yet.",
            _ => "No request fits.",
        };
        let more = (all.total > all.exchanges.len() as u64).then(|| small().pt_2().child(format!("The newest {} of {}. Search to find older ones.", all.exchanges.len(), all.total)));
        let wrong = t.wrong.clone().map(|why| small().pb_2().text_color(rgb(WAIT)).child(why));
        let list = div().id("artex-sent").flex_1().min_h_0().overflow_y_scroll().child(col().p_3().children(wrong).child(numbers(&REQUESTS, &["Time", "Request", "Answer", "Size"], &[3], rows, none)).children(more));
        col().size_full().child(bar).child(list).into_any_element()
    }

    /// Opens a request with what came back.
    fn artex_sent(&mut self, e: Exchange, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.parts.artex.site.clone() else { return };
        let id = e.id.clone();
        self.parts.artex.open = Some(Open::Sent(e, None));
        let asked = id.clone();
        self.artex_ask(move || site.exchange(&asked), window, cx, move |this, whole, window, cx| {
            let Some(Open::Sent(_, all)) = this.parts.artex.open.as_mut().filter(|o| matches!(o, Open::Sent(e, _) if e.id == id)) else { return };
            match whole {
                Ok(whole) => *all = Some(whole),
                Err(why) => {
                    *all = Some(Default::default());
                    this.fail(why.words(), window, cx);
                }
            }
        });
    }

    pub(super) fn artex_sent_form(&self, e: &Exchange, all: Option<&[String; 2]>, cx: &mut Context<Self>) -> AnyElement {
        let part = |id: &'static str, name: &'static str, text: &str| {
            let (text, more) = first_part(text.trim(), LENGTHY);
            let words = div().p_3().bg(rgb(INSET)).rounded(px(6.)).font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(SelectableText::new(id, if text.is_empty() { "Nothing.".to_string() } else { text.to_string() }));
            col().gap_2().child(small().child(name)).child(words).children(rest_of(more).map(|t| small().child(t)))
        };
        let parts = all.map(|[sent, came]| col().gap_3().child(part("artex-sent-req", "What was sent", sent)).child(part("artex-sent-resp", "What came back", came)));
        let wait = all.is_none().then(|| row().gap_2().child(Spinner::new().small()).child(small().child("Reading it…")));
        // Only within what may be tested still.
        let may = self.parts.artex.seen.as_ref().is_some_and(|s| s.about.apart() && s.tasks.iter().any(|t| Some(&t.id) == self.parts.artex.live.test.as_ref() && t.place(&s.places).is_some()));
        let again = all.filter(|a| !a[0].trim().is_empty() && origin(&e.url).is_some()).map(|[sent, _]| {
            let (e, sent) = (e.clone(), sent.clone());
            button("artex-resend", "Send again…").outline().disabled(!may).on_click(once(cx, move |this, window, cx| this.artex_resend(&e, &sent, window, cx)))
        });
        let body = body("artex-sent-form").children(parts).children(wait);
        self.modal(720., format!("{} {}", e.method, short(&e.url, 80)), format!("{}, {}", if e.status == 0 { "No answer".into() } else { format!("Answer {}", e.status) }, size(e.resp_len)) + if e.rewritten { ". Artex changed it on its way. This is how it was before." } else { "" }, body, foot().justify_end().children(again).child(self.cancel("Close", cx)), cx)
    }

    /// The form to send a request once more, also changed. It goes to the same server, whatever is changed.
    fn artex_resend(&mut self, e: &Exchange, sent: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = origin(&e.url) else { return };
        let (heads, text) = request(sent);
        let asks = vec![
            Ask::line("method", "Method", &e.method, window, cx).must().code(),
            Ask::line("url", "Address", &e.url, window, cx).must().code().about("The path may be changed, the server may not."),
            Ask::text("headers", "Headers, one on each line", &heads, (3, 10), window, cx).code(),
            Ask::text("body", "Body", &text, (1, 10), window, cx).code(),
        ];
        let came = Came::default();
        let shown = came.clone();
        let paper = Paper::new("Send it again", "Artex sends it right away. Neither your rules nor your changes of traffic count for it.", "Send", asks, move |site, v| {
            let of = |key: &str| v[key].as_str().unwrap_or_default();
            if origin(of("url")).as_ref() != Some(&first) {
                return Err(Why::Said(format!("It can only go to {first}.")));
            }
            let headers: Vec<Value> = of("headers").lines().filter_map(|l| l.split_once(':')).map(|(name, value)| json!({ "name": name.trim(), "value": value.trim() })).collect();
            let said = site.ask("POST", "/api/traffic/replay", Some(&json!({ "method": of("method"), "url": of("url"), "headers": headers, "body": of("body") })))?;
            *shown.lock().unwrap() = Some((format!("Answer {}", said["status"]), said["raw"].as_str().unwrap_or_default().to_string()));
            Ok(())
        });
        self.parts.artex.open = Some(Open::Paper(paper.came(came)));
        cx.notify();
    }

    pub(super) fn artex_text_form(&self, title: &str, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let (text, more) = first_part(text, LENGTHY);
        let body = body("artex-text").child(div().text_color(rgb(SOFT)).child(SelectableText::new("artex-text-all", text.to_string()))).children(rest_of(more).map(|t| small().child(t)));
        self.modal(560., title.to_string(), "", body, foot().justify_end().child(self.cancel("Close", cx)), cx)
    }

    pub(super) fn artex_log(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.parts.artex.trail;
        let pick = |id: &'static str, name: &'static str, least: usize, cx: &mut Context<Self>| {
            chip(id, name, t.least == least).on_click(cx.listener(move |this, _, _, cx| {
                this.parts.artex.trail.least = least;
                cx.notify();
            }))
        };
        let picks = chips().child(pick("artex-l-all", "All", 0, cx)).child(pick("artex-l-warn", "Warnings", 1, cx)).child(pick("artex-l-bad", "Errors", 2, cx));
        let bar = row().flex_none().flex_wrap().gap_2().p_3().border_b_1().border_color(rgb(LINE)).child(div().flex_1().min_w(px(160.)).child(Input::new(&t.search).bg(rgb(INSET)))).child(picks);
        let Some(log) = &t.log else { return col().size_full().child(bar).child(self.artex_wait()).into_any_element() };
        let find = t.search.read(cx).value().trim().to_lowercase();
        let grade = |e: &Entry| match e.level.as_str() { "error" => 2, "warn" => 1, _ => 0 };
        let fits = |e: &&Entry| grade(e) >= t.least && (find.is_empty() || format!("{} {}", e.tag, e.text).to_lowercase().contains(&find));
        let rows: Vec<_> = log.iter().rev().filter(fits).map(|e| {
            line(("artex-log", e.seq))
                .items_start()
                .py(px(5.))
                .font_family(MONO)
                .text_size(px(11.5))
                .text_color(rgb([SOFT, WAIT, BAD][grade(e)]))
                .child(cell(LOG[0]).text_color(rgb(DIM)).child(clock(&e.ts)))
                .child(cell(LOG[1]).text_color(rgb(DIM)).child(div().truncate().child(e.tag.clone())))
                .child(cell(LOG[2]).child(SelectableText::new(("artex-log-text", e.seq), first_part(&e.text, 1_000).0.to_string())))
                .into_any_element()
        }).collect();
        let wrong = t.wrong.clone().map(|why| small().pb_2().text_color(rgb(WAIT)).child(why));
        let none = if t.least == 0 && find.is_empty() { "The log is empty." } else { "No line fits." };
        let list = col().p_3().children(wrong).child(numbers(&LOG, &["Time", "From", "What"], &[], rows, none)).child(small().pt_2().child("The newest lines of Artex's own log. It has those of all tests."));
        col().size_full().child(bar).child(div().id("artex-log").flex_1().min_h_0().overflow_y_scroll().child(list)).into_any_element()
    }
}

/// The server of an address, such as "https://shop.example.com:8443". None for one that programs read in more than one way.
fn origin(url: &str) -> Option<String> {
    let (kind, rest) = url.trim().split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._:[]".contains(&b));
    let kind = kind.to_ascii_lowercase();
    (plain && ["http", "https"].contains(&kind.as_str())).then(|| format!("{kind}://{}", host.to_ascii_lowercase()))
}

/// The headers and the body of a request as Artex kept it. What belongs to its way there is made anew.
fn request(sent: &str) -> (String, String) {
    let sent = sent.replace("\r\n", "\n");
    let (head, body) = sent.split_once("\n\n").unwrap_or((&sent, ""));
    let own = |l: &&str| l.split_once(':').is_some_and(|(name, _)| !["host", "content-length", "connection", "transfer-encoding"].contains(&name.trim().to_ascii_lowercase().as_str()));
    (head.lines().skip(1).filter(own).collect::<Vec<_>>().join("\n"), body.to_string())
}

/// "2026-12-23T20:19:40Z" as "2026-12-23".
pub fn day(at: &str) -> String {
    at.chars().take(10).collect()
}

/// The time of day, also of seconds since 1970.
fn clock(at: &str) -> String {
    match at.parse::<i64>().ok().and_then(|s| time(s)) {
        Some(at) => crate::swarm::clock(&at),
        None => crate::swarm::clock(at),
    }
}

/// Seconds since 1970 as "2026-12-23T20:19:40Z".
pub fn time(seconds: i64) -> Option<String> {
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // The days of a year that begins in March, so that the leap day is its last.
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (date, month) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    let year = year + era * 400 + i64::from(month <= 2);
    (seconds > 0).then(|| format!("{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}Z", rest / 3_600, rest / 60 % 60, rest % 60))
}

#[cfg(test)]
mod tests {
    use super::{Map, origin, request, size, time};
    use crate::artex::site::escaped;
    use serde_json::json;

    fn map(nodes: serde_json::Value, edges: serde_json::Value) -> Map {
        serde_json::from_value(json!({ "nodes": nodes, "edges": edges })).unwrap()
    }

    #[test]
    fn what_came_of_something_stands_at_its_right() {
        let node = |id: &str, kind: &str, text: &str| json!({ "id": id, "type": kind, "state": "open", "payload": json!({ "summary": text }).to_string() });
        let map = map(
            json!([node("1", "begin", "root"), node("2", "goal", "G"), node("3", "intent", "A"), node("4", "fact", "F"), node("5", "intent", "B"), node("6", "finding", "X"), node("7", "fact", "")]),
            json!([{ "src": "1", "dst": "2", "rel": "spawns" }, { "src": "3", "dst": "4", "rel": "yields" }, { "src": "4", "dst": "5", "rel": "derived_from" }, { "src": "5", "dst": "6", "rel": "yields" }, { "src": "6", "dst": "2", "rel": "proves" }]),
        );
        let places: Vec<_> = map.places().into_iter().map(|(n, x, y)| (n.text(), x, y)).collect();
        assert_eq!(places, [("G".into(), 0, 0), ("A".into(), 1, 0), ("F".into(), 2, 0), ("B".into(), 3, 0), ("X".into(), 4, 0)]);
    }

    #[test]
    fn a_request_goes_again_only_to_its_server() {
        let at = |url: &str| origin(url);
        assert_eq!(at("https://Shop.example.com:8443/a?b=http://x.com"), Some("https://shop.example.com:8443".into()));
        assert_ne!(at("http://shop.example.com/"), at("https://shop.example.com/"));
        assert_eq!([at("https://shop.example.com@evil.com/"), at("https://evil.com\\@shop.example.com/"), at("file:///c"), at("shop.example.com"), at("https:///x")], [None, None, None, None, None]);
        assert_eq!(request("POST /a HTTP/1.1\r\nHost: x\r\nCookie: a=b\r\nContent-Length: 3\r\n\r\nq=1\r\n\r\n2"), ("Cookie: a=b".into(), "q=1\n\n2".into()));
        assert_eq!(request("GET / HTTP/1.1"), (String::new(), String::new()));
    }

    #[test]
    fn a_ring_in_a_map_ends() {
        let node = |id: &str| json!({ "id": id, "type": "intent", "state": "done", "payload": "{\"summary\":\"A\"}" });
        let map = map(json!([node("1"), node("2")]), json!([{ "src": "1", "dst": "2" }, { "src": "2", "dst": "1" }, { "src": "1", "dst": "1" }, { "src": "1", "dst": "9" }]));
        assert_eq!(map.places().len(), 2);
        assert!(serde_json::from_value::<Map>(json!({ "nodes": null, "edges": null })).unwrap().places().is_empty());
    }

    #[test]
    fn words_times_and_sizes_are_written_right() {
        assert_eq!(escaped("a b&c=ü/"), "a%20b%26c%3D%C3%BC%2F");
        assert_eq!(time(1_798_761_600).as_deref(), Some("2027-01-01T00:00:00Z"));
        assert_eq!(time(951_782_400).as_deref(), Some("2000-02-29T00:00:00Z"));
        assert_eq!([size(612), size(4_100), size(2_500_000)], ["612 B", "4.1 KB", "2.5 MB"]);
    }
}
